// Exercise a real complex FixedSizeList with its child values in one dense
// mini-block page. The three readers run on byte-for-byte identical files.
use arrow_array::{
    Array, ArrayRef, FixedSizeListArray, Int32Array, RecordBatch, StructArray, cast::AsArray,
    types::Int32Type,
};
use arrow_buffer::NullBuffer;
use arrow_schema::{DataType, Field, Fields, Schema as ArrowSchema};
use futures::TryStreamExt;
use lance_core::{cache::LanceCache, datatypes::Schema};
use lance_encoding::{
    constants::{
        COMPRESSION_META_KEY, DICT_DIVISOR_META_KEY, PACKED_STRUCT_META_KEY,
        STRUCTURAL_ENCODING_META_KEY, STRUCTURAL_ENCODING_MINIBLOCK,
    },
    decoder::{DecoderPlugins, FilterExpression},
};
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

const COLS: usize = 64;
fn sample(i: usize, k: usize) -> i32 {
    let x = (i as u64)
        .wrapping_mul(0x9e3779b97f4a7c15)
        .wrapping_add(k as u64 * 17);
    ((x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9) >> 32) as i32
}
fn input(n: usize, d: usize) -> RecordBatch {
    let mut validity = Vec::new();
    let fields: Fields = (0..COLS)
        .map(|i| Field::new(format!("v{i}"), DataType::Int32, false))
        .collect();
    let cols = (0..COLS)
        .map(|k| {
            Arc::new(Int32Array::from_iter_values(
                (0..n * d).map(|i| sample(i, k)),
            )) as ArrayRef
        })
        .collect();
    let values = StructArray::new(fields.clone(), cols, None);
    let mut inner = Field::new("packed", DataType::Struct(fields), false);
    for (key, val) in [
        (COMPRESSION_META_KEY, "none".to_owned()),
        (DICT_DIVISOR_META_KEY, u32::MAX.to_string()),
        (PACKED_STRUCT_META_KEY, "true".into()),
    ] {
        inner.metadata_mut().insert(key.to_owned(), val);
    }
    validity.extend((0..n).map(|i| i % 11 != 0));
    let lists = FixedSizeListArray::new(
        Arc::new(inner),
        d as i32,
        Arc::new(values),
        Some(NullBuffer::from(validity)),
    );
    let mut outer = Field::new("lists", lists.data_type().clone(), true);
    outer.metadata_mut().insert(
        STRUCTURAL_ENCODING_META_KEY.into(),
        STRUCTURAL_ENCODING_MINIBLOCK.into(),
    );
    RecordBatch::try_new(
        Arc::new(ArrowSchema::new(vec![outer])),
        vec![Arc::new(lists)],
    )
    .unwrap()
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
    let d: usize = a[4].parse().unwrap();
    let n: usize = a[5].parse().unwrap();
    if a[1] == "write" {
        let batch = input(n, d);
        let options = FileWriterOptions {
            max_page_bytes: Some(160 << 20),
            ..Default::default()
        };
        let mut w = versions::create_writer(
            version,
            store.create(&path).await.unwrap(),
            Schema::try_from(batch.schema().as_ref()).unwrap(),
            options,
        )
        .unwrap();
        w.prepare_for_flush();
        w.write_batch(&batch).await.unwrap();
        w.finish().await.unwrap();
    }
    let sc = ScanScheduler::new(store.clone(), SchedulerConfig::max_bandwidth(&store));
    let f = sc
        .open_file(&path, &CachedFileSize::unknown())
        .await
        .unwrap();
    let rd = FileReader::try_open(
        f,
        None,
        Arc::<DecoderPlugins>::default(),
        &LanceCache::no_cache(),
        FileReaderOptions::default(),
    )
    .await
    .unwrap();
    let page = &rd.metadata().column_infos[0].page_infos;
    let max_value = page
        .iter()
        .flat_map(|p| p.buffer_offsets_and_sizes.iter().map(|(_, s)| *s))
        .max()
        .unwrap();
    let enc = format!("{:?}", page[0].encoding);
    eprintln!(
        "NESTED d={d} n={n} pages={} max_buffer={max_value} encoding={}",
        page.len(),
        &enc[..enc.len().min(160)]
    );
    assert_eq!(page.len(), 1);
    assert!(max_value > 64 << 20);
    if a[1] == "write" {
        return;
    }
    let b: u32 = a[6].parse().unwrap();
    let start: usize = a[7].parse().unwrap();
    let mut st = rd
        .read_stream(
            ReadBatchParams::Range(start..n),
            b,
            1,
            FilterExpression::no_filter(),
        )
        .await
        .unwrap();
    let mut pos = start;
    while let Some(batch) = st.try_next().await.unwrap() {
        let v = batch.column(0).as_fixed_size_list();
        assert_eq!(v.value_length(), d as i32);
        let child = v.values().as_struct();
        assert_eq!(child.num_columns(), COLS);
        for i in 0..v.len() {
            assert_eq!(v.is_valid(i), (pos + i) % 11 != 0);
        }
        for k in 0..COLS {
            let values = child.column(k).as_primitive::<Int32Type>();
            for i in 0..v.len() {
                if (pos + i) % 11 == 0 {
                    continue;
                }
                for j in 0..d {
                    let idx = v.value_offset(i) as usize + j;
                    assert_eq!(values.value(idx), sample((pos + i) * d + j, k));
                }
            }
        }
        pos += v.len();
    }
    assert_eq!(pos, n);
    println!(
        "NESTED verified rows={} d={d} cols={COLS} batch={b} start={start}",
        n - start
    );
}
