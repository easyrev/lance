// Simultaneous differently sized wide columns, one narrow sibling, non-zero
// array offsets and two layouts. These FileReader checks use real schedulers.
// All source values are deterministic synthetic data.
use arrow_array::{
    Array, ArrayRef, Int16Array, Int32Array, LargeListArray, ListArray, RecordBatch,
};
use arrow_buffer::{NullBuffer, OffsetBuffer};
use arrow_schema::{DataType, Field};
use futures::TryStreamExt;
use lance_core::{cache::LanceCache, datatypes::Schema};
use lance_encoding::decoder::{DecoderPlugins, FilterExpression};
use lance_file::{
    reader::{FileReader, FileReaderOptions},
    version::ConcreteFileVersion,
    versions,
    writer::FileWriterOptions,
};
use lance_io::{
    ReadBatchParams,
    object_store::ObjectStore,
    scheduler::{ScanScheduler, SchedulerConfig},
    utils::CachedFileSize,
};
use object_store::path::Path;
use std::{env, sync::Arc, time::Instant};

const N: usize = 1007;
fn mix(i: u64) -> u64 {
    let mut x = i.wrapping_mul(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
fn data(seed: u64) -> RecordBatch {
    let mut fields: Vec<(String, ArrayRef)> = vec![];
    let item = Arc::new(Field::new("item", DataType::Int16, true));
    for channel in 0..3 {
        if channel == 1 {
            fields.push((
                "id".into(),
                Arc::new(Int32Array::from_iter_values(
                    (0..(N + 4) as i32).map(|v| v * 23 + 11),
                )),
            ));
        }
        let salt = (seed << 32) + channel * 100000000;
        let mut lengths = vec![];
        let mut visible = vec![];
        for i in 0..N + 4 {
            let h = mix(salt + i as u64);
            let n = match channel {
                0 => 40000 + (h % 25000) as usize,
                1 => 20000 + (h % 90000) as usize,
                _ if i == N - 23 => 17 * 1024 * 1024,
                _ if h % 27 == 3 => 0,
                _ => 12000 + (h % 61000) as usize,
            };
            lengths.push(n);
            visible.push(channel != 2 || h % 37 != 13);
        }
        let total: usize = lengths.iter().sum();
        let v = 0..total;
        let child = if channel == 2 {
            Int16Array::from_iter(v.map(|i| (i % 811 != 5).then(|| mix(salt + i as u64) as i16)))
        } else {
            Int16Array::from_iter_values(v.map(|i| mix(salt + i as u64) as i16))
        };
        let nulls = (channel == 2).then(|| NullBuffer::from(visible));
        let ls: ArrayRef = if channel == 1 {
            Arc::new(LargeListArray::new(
                item.clone(),
                OffsetBuffer::from_lengths(lengths),
                Arc::new(child),
                nulls,
            ))
        } else {
            Arc::new(ListArray::new(
                item.clone(),
                OffsetBuffer::from_lengths(lengths),
                Arc::new(child),
                nulls,
            ))
        };
        fields.push((format!("channel_{channel}"), ls));
    }
    RecordBatch::try_from_iter(fields).unwrap().slice(3, N)
}
#[tokio::main]
async fn main() {
    let a: Vec<_> = env::args().collect();
    let op = &a[1];
    let path = Path::from_absolute_path(&a[2]).unwrap();
    let version = match a[3].as_str() {
        "2.2" => ConcreteFileVersion::V2_2,
        "2.3" => ConcreteFileVersion::V2_3,
        _ => panic!(),
    };
    let seed = a[4].parse().unwrap();
    let batch_size = a[5].parse().unwrap();
    let lite = a[6] == "lite";
    let b = data(seed);
    let store = Arc::new(ObjectStore::local().with_block_size(65536));
    if op == "write" {
        let now = Instant::now();
        let mut writer = versions::create_writer(
            version,
            store.create(&path).await.unwrap(),
            Schema::try_from(b.schema().as_ref()).unwrap(),
            FileWriterOptions::default(),
        )
        .unwrap();
        writer.prepare_for_flush();
        writer.write_batch(&b).await.unwrap();
        writer.finish().await.unwrap();
        println!("WRITE {} {}", now.elapsed().as_secs_f64(), peak());
    }
    let sc = ScanScheduler::new(
        store,
        SchedulerConfig {
            io_buffer_size_bytes: 8 << 20,
            use_lite_scheduler: Some(lite),
        },
    );
    let file = sc
        .open_file(&path, &CachedFileSize::unknown())
        .await
        .unwrap();
    let rd = FileReader::try_open(
        file,
        None,
        Arc::<DecoderPlugins>::default(),
        &LanceCache::no_cache(),
        FileReaderOptions::default(),
    )
    .await
    .unwrap();
    let sizes: Vec<_> = rd
        .metadata()
        .column_infos
        .iter()
        .map(|c| c.page_infos.len())
        .collect();
    let max_parts: Vec<_> = rd
        .metadata()
        .column_infos
        .iter()
        .map(|c| {
            c.page_infos
                .iter()
                .flat_map(|p| p.buffer_offsets_and_sizes.iter().map(|(_, s)| *s))
                .max()
                .unwrap()
        })
        .collect();
    assert_eq!(sizes.len(), 4);
    assert_eq!(sizes[1], 1);
    println!("PAGES {sizes:?}");
    println!("BUFFERS {max_parts:?}");
    if op == "write" {
        return;
    }
    let (params, indices) = if op == "ranges" {
        let ranges = vec![
            1_u64..187,
            188..313,
            367..702,
            731..902,
            922..1000,
            1004..1007,
        ];
        let keep = ranges
            .iter()
            .cloned()
            .flatten()
            .map(|i| i as usize)
            .collect::<Vec<_>>();
        (ReadBatchParams::Ranges(ranges.into()), keep)
    } else {
        (ReadBatchParams::RangeFull, (0..N).collect::<Vec<_>>())
    };
    let mut stream = rd
        .read_stream(params, batch_size, 2, FilterExpression::no_filter())
        .await
        .unwrap();
    let mut rows = 0;
    while let Some(out) = stream.try_next().await.unwrap() {
        assert_eq!(out.num_columns(), 4);
        for j in 0..out.num_rows() {
            let i = indices[rows];
            for k in 0..4 {
                let actual = out.column(k).slice(j, 1);
                let expected = b.column(k).slice(i, 1);
                assert!(
                    actual.as_ref() == expected.as_ref(),
                    "mismatch at row {i} column {k}"
                );
            }
            rows += 1;
        }
    }
    assert_eq!(rows, indices.len());
    println!("CHECKED {rows}");
}
fn peak() -> u64 {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // getrusage initializes the entire output structure on success.
    let usage = unsafe {
        assert_eq!(libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()), 0);
        usage.assume_init()
    };
    usage.ru_maxrss as u64 * if cfg!(target_os = "macos") { 1 } else { 1024 }
}
