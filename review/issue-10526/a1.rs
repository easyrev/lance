use arrow_array::{
    ArrayRef, Int32Array, LargeBinaryArray, LargeStringArray, RecordBatch, StringArray,
};
use arrow_buffer::{Buffer, OffsetBuffer};
use arrow_schema::{Field, Schema};
use lance_encoding::constants::COMPRESSION_META_KEY;
use lance_file::{
    reader::FileReader, version::ConcreteFileVersion, versions::create_writer,
    writer::FileWriterOptions,
};
use lance_io::{
    object_store::ObjectStore,
    scheduler::{ScanScheduler, SchedulerConfig},
    utils::CachedFileSize,
};
use std::{collections::HashMap, io::Write, sync::Arc, time::Instant};
fn random(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}
fn make(w: &str) -> (RecordBatch, usize, usize) {
    let (rows, width) = match w {
        "W1" => (16384, 128 * 1024),
        "W2" => (25000, 180 * 1024),
        "W3" => (10000, 128 * 1024),
        _ => panic!(),
    };
    let mut seed = 0x12abcdef567891u64;
    let mut bytes = vec![0u8; rows * width];
    let offsets = OffsetBuffer::new(
        (0..=rows)
            .map(|i| (i * width) as i64)
            .collect::<Vec<_>>()
            .into(),
    );
    let mut cols: Vec<ArrayRef> = Vec::new();
    if w == "W2" {
        let alpha = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut template = [b' '; 512];
        let pre=br#"{"timestamp":"2026-12-23T08:00:00Z","service":"ingest","region":"us-central1","version":17,"status":"ok","method":"POST","path":"/v1/collections/media/ingest","message":"completed request for metadata extraction","content_type":"application/json","source":"event_log","elapsed_ms":41,"retries":0,"trace_payload":""#;
        template[..pre.len()].copy_from_slice(pre);
        template[509..].copy_from_slice(b"\"}\n");
        for rec in bytes.chunks_exact_mut(512) {
            rec.copy_from_slice(&template);
            for chunk in rec[349..509].chunks_exact_mut(8) {
                let v = random(&mut seed);
                for i in 0..8 {
                    chunk[i] = alpha[((v >> (i * 8)) & 63) as usize];
                }
            }
        }
        cols.push(Arc::new(LargeStringArray::new(
            offsets,
            Buffer::from_vec(bytes),
            None,
        )));
    } else {
        for chunk in bytes.chunks_exact_mut(8) {
            chunk.copy_from_slice(&random(&mut seed).to_le_bytes());
        }
        cols.push(Arc::new(LargeBinaryArray::new(
            offsets,
            Buffer::from_vec(bytes),
            None,
        )));
    }
    let mut raw = rows * width;
    if w == "W3" {
        for j in 0..12 {
            cols.push(Arc::new(Int32Array::from(
                (0..rows).map(|i| (i + j) as i32).collect::<Vec<_>>(),
            )));
            let tags: Vec<_> = (0..32)
                .map(|i| format!("ingest-class-{j:02}-{i:02}"))
                .collect();
            let strings = StringArray::from_iter_values((0..rows).map(|i| &tags[(i + j) % 32]));
            raw += 4 * rows + strings.value_data().len();
            cols.push(Arc::new(strings));
        }
    }
    let fields: Vec<_> = cols
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let f = Field::new(format!("c{i}"), c.data_type().clone(), false);
            if w == "W2" {
                f.with_metadata(HashMap::from([(
                    COMPRESSION_META_KEY.to_string(),
                    "zstd".to_owned(),
                )]))
            } else {
                f
            }
        })
        .collect();
    (
        RecordBatch::try_new(Arc::new(Schema::new(fields)), cols).unwrap(),
        raw,
        width,
    )
}
fn rss(field: &str) -> usize {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find(|l| l.starts_with(field))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}
#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (batch, raw, width) = make(&args[1]);
    let (store, base) = ObjectStore::from_uri(&args[4]).await.unwrap();
    let path = base.join("out.lance");
    let ver = match args[2].as_str() {
        "2.2" => ConcreteFileVersion::V2_2,
        "2.3" => ConcreteFileVersion::V2_3,
        _ => panic!(),
    };
    let mut writer = create_writer(
        ver,
        store.create(&path).await.unwrap(),
        batch.schema().as_ref().try_into().unwrap(),
        FileWriterOptions::default(),
    )
    .unwrap();
    let cpus = lance_core::utils::tokio::get_num_compute_intensive_cpus();
    let before = rss("VmRSS:");
    let start = Instant::now();
    if args[3] == "slice" {
        let n = 128 * 1024 * 1024 / width;
        for i in (0..batch.num_rows()).step_by(n) {
            writer
                .write_batch(&batch.slice(i, n.min(batch.num_rows() - i)))
                .await
                .unwrap();
        }
    } else {
        writer.write_batch(&batch).await.unwrap();
    }
    writer.finish().await.unwrap();
    let wall = start.elapsed().as_secs_f64();
    let peak = rss("VmHWM:");
    let config = SchedulerConfig::max_bandwidth(&store);
    let scheduler = ScanScheduler::new(store, config);
    let fs = scheduler
        .open_file(&path, &CachedFileSize::unknown())
        .await
        .unwrap();
    let meta = FileReader::read_all_metadata(&fs).await.unwrap();
    assert_eq!(meta.num_rows, batch.num_rows() as u64);
    let mut file = std::io::BufWriter::new(std::fs::File::create("pages.tsv").unwrap());
    for c in &meta.column_infos {
        for p in c.page_infos.iter() {
            writeln!(
                file,
                "{}\t{}\t{}\t{:?}\t{:?}",
                c.index, p.num_rows, p.priority, p.buffer_offsets_and_sizes, p.encoding
            )
            .unwrap();
        }
    }
    println!("{cpus} {raw} {before} {peak} {wall} {}", rss("VmHWM:"));
}
