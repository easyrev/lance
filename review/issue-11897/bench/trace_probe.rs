// Separate instrumentation run, never used for the performance samples.
use arrow_array::{
    Array, ArrayRef, Int16Array, ListArray, RecordBatch, cast::AsArray, types::Int16Type,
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
use std::{env, sync::Arc};
fn sample(i: usize) -> i16 {
    let mut x = (i as u64)
        .wrapping_add(1827)
        .wrapping_mul(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    (x ^ (x >> 31)) as i16
}
#[tokio::main]
async fn main() {
    let a: Vec<_> = env::args().collect();
    let store = Arc::new(ObjectStore::local());
    let path = Path::from_absolute_path(&a[2]).unwrap();
    let version = match a[3].as_str() {
        "2.2" => ConcreteFileVersion::V2_2,
        "2.3" => ConcreteFileVersion::V2_3,
        _ => panic!(),
    };
    let mixed = a[4] == "mixed";
    let n: usize = a[5].parse().unwrap();
    let lengths: Vec<usize> = if mixed {
        include_str!("lengths.txt")
            .split_whitespace()
            .map(|s| s.parse().unwrap())
            .take(n)
            .collect()
    } else {
        vec![400000; n]
    };
    let count: usize = lengths.iter().sum();
    assert_eq!(lengths.len(), n);
    if a[1] == "write" {
        let values = Int16Array::from_iter_values((0..count).map(sample));
        let nulls =
            mixed.then(|| NullBuffer::from((0..n).map(|i| i % 43 != 0).collect::<Vec<_>>()));
        let arr = ListArray::new(
            Arc::new(Field::new("item", DataType::Int16, true)),
            OffsetBuffer::from_lengths(lengths),
            Arc::new(values),
            nulls,
        );
        let batch = RecordBatch::try_from_iter([("series", Arc::new(arr) as ArrayRef)]).unwrap();
        let mut w = versions::create_writer(
            version,
            store.create(&path).await.unwrap(),
            Schema::try_from(batch.schema().as_ref()).unwrap(),
            FileWriterOptions::default(),
        )
        .unwrap();
        w.prepare_for_flush();
        w.write_batch(&batch).await.unwrap();
        w.finish().await.unwrap();
    } else {
        let scheduler = ScanScheduler::new(store.clone(), SchedulerConfig::max_bandwidth(&store));
        let file = scheduler
            .open_file(&path, &CachedFileSize::unknown())
            .await
            .unwrap();
        let reader = FileReader::try_open(
            file,
            None,
            Arc::<DecoderPlugins>::default(),
            &LanceCache::no_cache(),
            FileReaderOptions::default(),
        )
        .await
        .unwrap();
        // A disjoint selection whose cumulative payload crosses several
        // load boundaries. Include isolated rows and long contiguous ranges.
        let (params, expected) = if a[1] == "ranges" {
            let mut ranges = Vec::new();
            assert!(n >= 160);
            for start in (0..n).step_by(149) {
                for (left, right) in [(1, 2), (5, 36), (39, 46), (48, 49), (77, 111), (127, 128)] {
                    if start + left < n {
                        ranges.push((start + left) as u64..n.min(start + right) as u64);
                    }
                }
            }
            let indices = ranges
                .iter()
                .cloned()
                .flatten()
                .map(|i| i as usize)
                .collect::<Vec<_>>();
            (ReadBatchParams::Ranges(ranges.into()), indices)
        } else {
            (ReadBatchParams::RangeFull, (0..n).collect::<Vec<_>>())
        };
        let mut offsets = vec![0];
        for len in &lengths {
            offsets.push(offsets.last().copied().unwrap() + len);
        }
        let mut stream = reader
            .read_stream(params, 4, 1, FilterExpression::no_filter())
            .await
            .unwrap();
        let mut pos = 0;
        let mut i = 0;
        while let Some(b) = stream.try_next().await.unwrap() {
            let lists = b.column(0).as_list::<i32>();
            for j in 0..lists.len() {
                let actual = expected[i];
                assert_eq!(lists.is_null(j), mixed && actual % 43 == 0);
                let c = lists.value(j);
                assert_eq!(c.len(), lengths[actual]);
                for (offset, v) in c.as_primitive::<Int16Type>().values().iter().enumerate() {
                    assert_eq!(*v, sample(offsets[actual] + offset));
                    pos += 1;
                }
                i += 1;
            }
            if a[1] == "first" {
                break;
            }
        }
        drop(stream);
        if a[1] == "first" {
            assert_eq!(i, n.min(4));
        } else {
            assert_eq!(i, expected.len());
        }
        assert_eq!(
            pos,
            expected[..i].iter().map(|r| lengths[*r]).sum::<usize>()
        );
        eprintln!("TRACE verified {i} {pos}");
    }
}
