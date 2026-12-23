// Local file bench. Arguments: fixture-dir version shape write|first|full digest-path.
use arrow_array::{
    Array, ArrayRef, FixedSizeListArray, Float32Array, ListArray, RecordBatch, cast::AsArray,
    types::Float32Type,
};
use arrow_buffer::{NullBuffer, OffsetBuffer};
use arrow_schema::{Field, Schema};
use futures::StreamExt;
use lance_encoding::{
    decoder::{DecoderPlugins, FilterExpression, PageEncoding},
    format::metadata::page_layout::Layout,
};
use lance_file::{
    reader::{FileReader, FileReaderOptions},
    testing::test_cache,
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
use std::{
    hash::{DefaultHasher, Hasher},
    io::Write,
    sync::Arc,
};

fn digest(batch: &RecordBatch, out: &mut Vec<u8>) {
    let lists = batch["v"].as_list::<i32>();
    let vectors = lists.values().as_fixed_size_list();
    assert_eq!(vectors.value_length(), 3);
    let scalars = vectors.values().as_primitive::<Float32Type>();
    assert_eq!(vectors.null_count(), 0);
    assert_eq!(scalars.null_count(), 0);
    for (i, w) in lists.value_offsets().windows(2).enumerate() {
        let mut hash = DefaultHasher::new();
        hash.write_u8(lists.is_valid(i) as u8);
        hash.write_i32(w[1] - w[0]);
        for &x in &scalars.values()[3 * w[0] as usize..3 * w[1] as usize] {
            hash.write_u32(x.to_bits());
        }
        out.extend(hash.finish().to_le_bytes());
    }
}

#[tokio::main(worker_threads = 2)]
async fn main() {
    let args: Vec<_> = std::env::args().collect();
    let (dir, ver, shape, mode, out) = (&args[1], &args[2], &args[3], &args[4], &args[5]);
    if mode == "matrix" {
        matrix(dir, ver, shape).await;
        return;
    }
    let version = ConcreteFileVersion::from_manifest_string(ver).unwrap();
    let (store, base) = ObjectStore::from_uri(dir).await.unwrap();
    let path = base.join(format!("{ver}-{shape}.lance"));
    let mut hashes = Vec::new();
    if mode == "write" {
        let n = 6400;
        let nullable = shape != "dense";
        let offsets = OffsetBuffer::from_lengths((0..n).map(|i| {
            if nullable && i % 100 < 2 {
                0
            } else {
                4096 + (i % 2) * 34 - 17
            }
        }));
        let mut state = 123456789u32;
        let scalars: ArrayRef = Arc::new(Float32Array::from_iter_values(
            (0..3 * *offsets.last().unwrap() as usize).map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                f32::from_bits((state & 0x807fffff) | (1 + (state >> 23) % 254) << 23)
            }),
        ));
        let vectors: ArrayRef = Arc::new(FixedSizeListArray::new(
            Arc::new(Field::new_list_field(scalars.data_type().clone(), false)),
            3,
            scalars,
            None,
        ));
        let lists: ArrayRef = Arc::new(ListArray::new(
            Arc::new(Field::new_list_field(vectors.data_type().clone(), false)),
            offsets,
            vectors,
            nullable.then(|| NullBuffer::from_iter((0..n).map(|i| i % 100 != 0))),
        ));
        let mut field = Field::new("v", lists.data_type().clone(), nullable);
        if shape == "sparse" || shape == "forced" {
            field.metadata_mut().insert(
                "lance-encoding:structural-encoding".into(),
                if shape == "sparse" {
                    "sparse"
                } else {
                    "miniblock"
                }
                .into(),
            );
        }
        let data = RecordBatch::try_new(Arc::new(Schema::new(vec![field])), vec![lists]).unwrap();
        digest(&data, &mut hashes);
        let mut writer = versions::create_writer(
            version,
            store.create(&path).await.unwrap(),
            data.schema().as_ref().try_into().unwrap(),
            FileWriterOptions {
                data_cache_bytes: Some(512 << 20),
                max_page_bytes: Some(512 << 20),
                keep_original_array: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        writer.write_batch(&data).await.unwrap();
        writer.finish().await.unwrap();
    } else {
        let sched = ScanScheduler::new(store.clone(), SchedulerConfig::new(64 << 20));
        let file = sched
            .open_file(&path, &CachedFileSize::unknown())
            .await
            .unwrap();
        let reader = FileReader::try_open(
            file,
            None,
            Arc::<DecoderPlugins>::default(),
            &test_cache(),
            FileReaderOptions {
                batch_size_bytes: Some(8 << 20),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let meta = reader.metadata();
        assert_eq!(meta.version, version);
        let pages = meta
            .column_infos
            .iter()
            .flat_map(|c| c.page_infos.iter())
            .collect::<Vec<_>>();
        let layout = match &pages[0].encoding {
            PageEncoding::Planar(p) if p.sparse().is_some() => "Sparse",
            PageEncoding::Planar(p) => match p.dense_execution_layout().unwrap().layout {
                Some(Layout::MiniBlockLayout(_)) => "DenseMiniBlock",
                _ => "OtherPlanar",
            },
            PageEncoding::Structural(p) => match &p.layout {
                Some(Layout::MiniBlockLayout(_)) => "MiniBlock",
                _ => "OtherStructural",
            },
            _ => unreachable!(),
        };
        store.io_stats_incremental();
        let mut stream = reader
            .read_tasks(
                ReadBatchParams::RangeFull,
                64,
                None,
                FilterExpression::no_filter(),
            )
            .await
            .unwrap();
        let mut rows = 0;
        let mut batches = 0;
        while let Some(task) = stream.next().await {
            let batch = task.task.await.unwrap();
            rows += batch.num_rows();
            batches += 1;
            digest(&batch, &mut hashes);
            if mode == "first" {
                break;
            }
        }
        let stats = store.io_stats_incremental();
        assert!(rows > 0);
        if mode == "full" {
            assert_eq!(rows, 6400);
        }
        println!(
            "{ver},{shape},{mode},{layout},{},{},{rows},{batches},{},{}",
            pages.len(),
            meta.num_data_bytes,
            stats.read_bytes,
            stats.read_iops
        );
    }
    std::fs::File::create(out)
        .unwrap()
        .write_all(&hashes)
        .unwrap();
}
// Compare full and disjoint reads of real files directly with their input Arrow arrays.
use arrow_array::{Int32Array, StructArray};
use arrow_schema::DataType;
async fn matrix(dir: &str, ver: &str, shape: &str) {
    let version = ConcreteFileVersion::from_manifest_string(ver).unwrap();
    let (store, base) = ObjectStore::from_uri(dir).await.unwrap();
    let path = base.join(format!("matrix-{ver}-{shape}.lance"));
    let (ty, dims, per_row, nullable, wrapped) = match shape {
        "f16" => (DataType::Float16, vec![64], 641, false, false),
        "struct" | "struct-outer" => (DataType::Float32, vec![3], 6841, true, true),
        "nested" | "nested-outer" => (DataType::Int32, vec![2, 3], 3421, true, false),
        _ => unreachable!(),
    };
    let rows = 1024;
    let outer_nulls = shape.ends_with("-outer");
    let offsets = OffsetBuffer::from_lengths((0..rows).map(|i| {
        if outer_nulls && i % 100 < 2 {
            0
        } else {
            per_row + i % 3
        }
    }));
    let width = dims.iter().product::<i32>() as usize;
    let count = *offsets.last().unwrap() as usize;
    let mut state = 123456789u32;
    let scalars = Int32Array::from_iter_values((0..count * width).map(|_| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        if ty == DataType::Float16 {
            (state % 60000) as i32 - 30000
        } else {
            state as i32
        }
    }));
    let mut array = arrow_cast::cast(&scalars, &ty).unwrap();
    drop(scalars);
    for &dim in dims.iter().rev() {
        let nulls = (nullable && array.len() == count * dim as usize)
            .then(|| NullBuffer::from_iter((0..count).map(|i| i % 29 != 3)));
        array = Arc::new(FixedSizeListArray::new(
            Arc::new(Field::new_list_field(array.data_type().clone(), true)),
            dim,
            array,
            nulls,
        ));
    }
    array = Arc::new(ListArray::new(
        Arc::new(Field::new_list_field(array.data_type().clone(), nullable)),
        offsets,
        array,
        outer_nulls.then(|| NullBuffer::from_iter((0..rows).map(|i| i % 100 != 0))),
    ));
    if wrapped {
        array = Arc::new(StructArray::new(
            vec![Field::new("series", array.data_type().clone(), true)].into(),
            vec![array],
            None,
        ));
    }
    let mut field = Field::new("v", array.data_type().clone(), nullable);
    field.metadata_mut().insert(
        "lance-encoding:structural-encoding".into(),
        "miniblock".into(),
    );
    let data = RecordBatch::try_new(Arc::new(Schema::new(vec![field])), vec![array]).unwrap();
    let mut writer = versions::create_writer(
        version,
        store.create(&path).await.unwrap(),
        data.schema().as_ref().try_into().unwrap(),
        FileWriterOptions {
            data_cache_bytes: Some(512 << 20),
            max_page_bytes: Some(512 << 20),
            keep_original_array: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    writer.write_batch(&data).await.unwrap();
    writer.finish().await.unwrap();
    drop(writer);
    let sched = ScanScheduler::new(store.clone(), SchedulerConfig::new(64 << 20));
    let file = sched
        .open_file(&path, &CachedFileSize::unknown())
        .await
        .unwrap();
    let reader = FileReader::try_open(
        file,
        None,
        Arc::<DecoderPlugins>::default(),
        &test_cache(),
        FileReaderOptions {
            batch_size_bytes: Some(8 << 20),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let meta = reader.metadata();
    let pages = meta
        .column_infos
        .iter()
        .flat_map(|c| c.page_infos.iter())
        .collect::<Vec<_>>();
    for page in &pages {
        let layout = match &page.encoding {
            PageEncoding::Planar(p) => p.dense_execution_layout().unwrap(),
            PageEncoding::Structural(p) => p.as_ref().clone(),
            _ => unreachable!(),
        };
        assert!(matches!(layout.layout, Some(Layout::MiniBlockLayout(_))));
    }
    let chunk_bytes = pages
        .iter()
        .map(|p| p.buffer_offsets_and_sizes[1].1)
        .max()
        .unwrap();
    let page_count = pages.len();
    for ranges in [vec![0..1024u64], vec![0..71, 89..551, 800..1024]] {
        let mut stream = reader
            .read_tasks(
                ReadBatchParams::Ranges(ranges.clone().into()),
                37,
                None,
                FilterExpression::no_filter(),
            )
            .await
            .unwrap();
        let expected = arrow_select::concat::concat_batches(
            &data.schema(),
            ranges
                .iter()
                .map(|r| data.slice(r.start as usize, (r.end - r.start) as usize))
                .collect::<Vec<_>>()
                .iter(),
        )
        .unwrap();
        let mut total = 0;
        while let Some(task) = stream.next().await {
            let batch = task.task.await.unwrap();
            let part = expected.slice(total, batch.num_rows());
            let expected_col = arrow_cast::cast(&part["v"], batch["v"].data_type()).unwrap();
            assert!(
                expected_col.to_data() == batch["v"].to_data(),
                "mismatch at {total}"
            );
            total += batch.num_rows();
        }
        assert_eq!(total, expected.num_rows());
        println!("{ver},{shape},{page_count},{chunk_bytes},{ranges:?},{total},OK");
    }
}
