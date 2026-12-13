// Standalone private experiment. Copy this file and lengths.txt to rust/lance/examples/.
use arrow_array::{
    Array, ArrayRef, BinaryArray, FixedSizeListArray, Int16Array, Int32Array, LargeListArray,
    ListArray, RecordBatch, RecordBatchIterator,
    cast::AsArray,
    types::{Int16Type, Int32Type},
};
use arrow_buffer::{Buffer, NullBuffer, OffsetBuffer};
use arrow_schema::{DataType, Field};
use blake3::Hasher;
use futures::TryStreamExt;
use lance::{
    Dataset,
    dataset::{WriteParams, builder::DatasetBuilder},
    session::Session,
};
use lance_file::{reader::FileReader, version::LanceFileVersion, writer::FileWriterOptions};
use lance_io::scheduler::{ScanScheduler, SchedulerConfig};
use serde_json::{Value, json};
use std::{
    env,
    sync::Arc,
    time::{Duration, Instant},
};

fn peak() -> u64 {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // getrusage initializes the entire output structure on success.
    let usage = unsafe {
        assert_eq!(libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()), 0);
        usage.assume_init()
    };
    usage.ru_maxrss as u64 * if cfg!(target_os = "macos") { 1 } else { 1024 }
}
fn setting(name: &str, default: usize) -> usize {
    env::var(name)
        .map(|v| v.parse().unwrap())
        .unwrap_or(default)
}
fn sample(i: usize) -> i16 {
    let mut x = (i as u64)
        .wrapping_add(1827)
        .wrapping_mul(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    (x ^ (x >> 31)) as i16
}
fn narrow(i: usize, col: usize) -> i32 {
    (i as i32).wrapping_mul(71).wrapping_add(col as i32)
}
fn raw(v: &[i16]) -> &[u8] {
    // All bit patterns in a fully initialized i16 slice are valid bytes.
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast(), std::mem::size_of_val(v)) }
}
struct Fixture {
    n: usize,
    shape: String,
    width: usize,
    extra: usize,
    offsets: Vec<usize>,
    valid: Vec<bool>,
}
impl Fixture {
    fn new(n: usize, shape: &str, width: usize, extra: usize) -> Self {
        let mut offsets = vec![0];
        let mut valid = vec![true; n];
        let mixed: Vec<usize> = include_str!("lengths.txt")
            .split_whitespace()
            .map(|s| s.parse().unwrap())
            .collect();
        for i in 0..n {
            let len = match shape {
                "mixed" => {
                    valid[i] = !(i % 1000).is_multiple_of(43);
                    mixed[i % 1000]
                }
                "tail" if i == n - 1 => 17 * 1024 * 1024,
                "single" if i == n / 2 => 40 * 1024 * 1024,
                "empty" => {
                    valid[i] = i % 2 == 0;
                    0
                }
                "list" | "large" | "fsl" | "binary" | "tail" | "single" => width,
                _ => panic!("unknown shape {shape}"),
            };
            offsets.push(offsets[i] + len);
        }
        Self {
            n,
            shape: shape.into(),
            width,
            extra,
            offsets,
            valid,
        }
    }
    fn input(&self) -> (RecordBatch, String) {
        let count = self.offsets[self.n];
        let data: Vec<i16> = (0..count).map(sample).collect();
        let h = blake3::hash(raw(&data)).to_string();
        let child = Arc::new(Field::new("item", DataType::Int16, true));
        let nulls = (!self.valid.iter().all(|v| *v)).then(|| NullBuffer::from(self.valid.clone()));
        let off32 = |factor: usize| {
            OffsetBuffer::new(
                self.offsets
                    .iter()
                    .map(|x| i32::try_from(*x * factor).unwrap())
                    .collect::<Vec<_>>()
                    .into(),
            )
        };
        let x: ArrayRef = match self.shape.as_str() {
            "binary" => Arc::new(BinaryArray::new(off32(2), Buffer::from_vec(data), nulls)),
            "fsl" => Arc::new(FixedSizeListArray::new(
                child,
                self.width as i32,
                Arc::new(Int16Array::from(data)),
                nulls,
            )),
            "large" => Arc::new(LargeListArray::new(
                child,
                OffsetBuffer::new(
                    self.offsets
                        .iter()
                        .map(|x| *x as i64)
                        .collect::<Vec<_>>()
                        .into(),
                ),
                Arc::new(Int16Array::from(data)),
                nulls,
            )),
            _ => Arc::new(ListArray::new(
                child,
                off32(1),
                Arc::new(Int16Array::from(data)),
                nulls,
            )),
        };
        let mut columns = vec![("series".to_owned(), x)];
        for c in 0..self.extra {
            columns.push((
                format!("id_{c}"),
                Arc::new(Int32Array::from_iter_values(
                    (0..self.n).map(|i| narrow(i, c)),
                )),
            ));
        }
        (RecordBatch::try_from_iter(columns).unwrap(), h)
    }
    fn groups(&self, target: usize) -> Vec<std::ops::Range<usize>> {
        let mut out = vec![];
        let mut start = 0;
        for i in 0..self.n {
            if target > 0 && i > start && 2 * (self.offsets[i + 1] - self.offsets[start]) > target {
                out.push(start..i);
                start = i;
            }
        }
        out.push(start..self.n);
        out
    }
    fn verify(
        &self,
        b: &RecordBatch,
        indices: impl IntoIterator<Item = usize>,
        hasher: &mut Hasher,
        exact: bool,
        only_series: bool,
    ) {
        let arr = b.column(0);
        assert_eq!(
            b.num_columns(),
            if only_series { 1 } else { self.extra + 1 }
        );
        let mut seen = 0;
        for (k, i) in indices.into_iter().enumerate() {
            seen += 1;
            assert_eq!(arr.is_valid(k), self.valid[i], "validity at {i}");
            for c in 1..b.num_columns() {
                let a = b.column(c).as_primitive::<Int32Type>();
                assert!(a.is_valid(k));
                assert_eq!(a.value(k), narrow(i, c - 1));
            }
            let len = self.offsets[i + 1] - self.offsets[i];
            if self.shape == "binary" {
                let v = arr.as_binary::<i32>().value(k);
                assert_eq!(v.len(), len * 2);
                hasher.update(v);
                if exact {
                    for (j, p) in v.chunks_exact(2).enumerate() {
                        assert_eq!(
                            i16::from_ne_bytes([p[0], p[1]]),
                            sample(self.offsets[i] + j)
                        );
                    }
                }
            } else {
                let child = match self.shape.as_str() {
                    "fsl" => arr.as_fixed_size_list().value(k),
                    "large" => arr.as_list::<i64>().value(k),
                    _ => arr.as_list::<i32>().value(k),
                };
                let child = child.as_primitive::<Int16Type>();
                assert_eq!(child.len(), len, "length at {i}");
                assert_eq!(child.null_count(), 0);
                hasher.update(raw(child.values()));
                if exact {
                    for (j, v) in child.values().iter().enumerate() {
                        assert_eq!(*v, sample(self.offsets[i] + j), "value at {i}/{j}");
                    }
                }
            }
        }
        assert_eq!(seen, b.num_rows());
    }
}
async fn layout(ds: &Dataset) -> Value {
    let store = ds.object_store(None).await.unwrap();
    let scheduler = ScanScheduler::new(store.clone(), SchedulerConfig::max_bandwidth(&store));
    assert_eq!(ds.fragments().len(), 1);
    let fragment = &ds.fragments()[0];
    assert_eq!(fragment.files.len(), 1);
    let file = &fragment.files[0];
    let path = ds.data_dir().join(file.path.as_str());
    let f = scheduler
        .open_file(&path, &file.file_size_bytes)
        .await
        .unwrap();
    let meta = FileReader::read_all_metadata(&f).await.unwrap();
    let col = &meta.column_infos[0];
    let sizes: Vec<u64> = col
        .page_infos
        .iter()
        .map(|p| p.buffer_offsets_and_sizes.iter().map(|(_, s)| *s).sum())
        .collect();
    let mut codecs = std::collections::BTreeSet::new();
    for p in col.page_infos.iter() {
        let text = format!("{:?}", p.encoding);
        for term in [
            "FullZip",
            "MiniBlock",
            "Planar",
            "ChunkedValues",
            "InterleavedValues",
            "ZippedValues",
            "AllNull",
        ] {
            if text.contains(term) {
                codecs.insert(term);
            }
        }
    }
    let rows: Vec<u64> = col.page_infos.iter().map(|p| p.num_rows).collect();
    json!({"file_bytes":meta.file_size_bytes,"pages":sizes.len(),"page_max":sizes.iter().max(),"page_min":sizes.iter().min(),
           "pages_gt32":sizes.iter().filter(|&&x|x>32<<20).count(),"types":codecs,"first_rows":&rows[..rows.len().min(8)],
           "other_pages":meta.column_infos.iter().skip(1).map(|c|c.page_infos.len()).collect::<Vec<_>>(),
           "rows":meta.num_rows, "version":format!("{:?}",meta.version)})
}
#[tokio::main]
async fn main() {
    let a: Vec<String> = env::args().collect();
    let (mode, dir, ver, shape) = (a[1].as_str(), a[2].as_str(), a[3].as_str(), a[4].as_str());
    let n: usize = a[5].parse().unwrap();
    let width: usize = a[6].parse().unwrap();
    let extra: usize = a[7].parse().unwrap();
    let page = setting("PAGE_MIB", 32);
    let group = setting("GROUP_MIB", 0);
    let batch_size = setting("BATCH", 4);
    let budget = setting("BUDGET_MIB", 0);
    let storage = match ver {
        "2.2" => LanceFileVersion::V2_2,
        "2.3" => LanceFileVersion::V2_3,
        _ => panic!("version"),
    };
    let fixture = Fixture::new(n, shape, width, extra);
    let input_bytes = 2 * fixture.offsets[n];
    let mut row = json!({"mode":mode,"format":ver,"shape":shape,"n":n,"width":width,"extra":extra,"input_bytes":input_bytes,"page_mib":page,"group_mib":group,"batch":batch_size,"budget_mib":budget,"peak_initial":peak()});
    let ds;
    if mode == "write" {
        let (batch, hash) = fixture.input();
        let groups = fixture.groups(group << 20);
        row["batches"] = json!(groups.len());
        let schema = batch.schema();
        let slices = groups
            .into_iter()
            .map(move |r| Ok(batch.slice(r.start, r.len())));
        let params = WriteParams {
            data_storage_version: Some(storage),
            max_rows_per_file: n.max(1024 * 1024),
            max_bytes_per_file: 16usize << 30,
            file_writer_options: Some(FileWriterOptions {
                max_page_bytes: Some((page as u64) << 20),
                ..Default::default()
            }),
            ..Default::default()
        };
        row["peak_input"] = json!(peak());
        let start = Instant::now();
        ds = Dataset::write(RecordBatchIterator::new(slices, schema), dir, Some(params))
            .await
            .unwrap();
        row["elapsed_s"] = json!(start.elapsed().as_secs_f64());
        row["hash"] = json!(hash);
    } else {
        let mut sess = Session::default();
        if budget != 0 {
            sess = sess.with_read_memory_limit((budget as u64) << 20);
        }
        let block = setting("BLOCK_KIB", 64);
        let uri = if block == 0 {
            dir.to_owned()
        } else {
            format!("file-object-store://{dir}")
        };
        let mut builder = DatasetBuilder::from_uri(uri).with_session(Arc::new(sess));
        if block > 0 {
            builder = builder.with_block_size(block << 10);
        }
        ds = builder.load().await.unwrap();
        let store = ds.object_store(None).await.unwrap();
        row["store_block"] = json!(store.block_size());
        store.io_stats_incremental();
        let mut hasher = Hasher::new();
        let mut count = 0;
        let mut verify = Duration::ZERO;
        let mut steps = 0;
        let mut first = 0.0;
        let mut details = vec![];
        let mut counts = Vec::new();
        row["peak_open"] = json!(peak());
        let start = Instant::now();
        if mode == "take" || mode == "sparse" {
            let mut indices: Vec<u64> = (0..16).map(|k| ((k * 47 + 3) % n) as u64).collect();
            indices.extend([0, (n / 2) as u64, n as u64 - 1, 0]);
            for group in indices.chunks(if mode == "take" { 1 } else { indices.len() }) {
                let old = store.io_stats_snapshot();
                let t = Instant::now();
                let b = ds.take(group, ds.schema().clone()).await.unwrap();
                let micros = t.elapsed().as_micros();
                if steps == 0 {
                    first = start.elapsed().as_secs_f64();
                }
                let after = store.io_stats_snapshot();
                details.push(json!([
                    group[0],
                    after.read_iops - old.read_iops,
                    after.read_bytes - old.read_bytes,
                    micros
                ]));
                let t = Instant::now();
                fixture.verify(
                    &b,
                    group.iter().map(|i| *i as usize),
                    &mut hasher,
                    true,
                    false,
                );
                count += b.num_rows();
                steps += 1;
                verify += t.elapsed();
            }
            assert_eq!(count, indices.len());
        } else {
            let mut scanner = ds.scan();
            if batch_size > 0 {
                scanner.batch_size(batch_size).scan_in_order(true);
            }
            if mode == "head4" {
                scanner.limit(Some(4), None).unwrap();
            }
            if mode == "series" {
                scanner.project(&["series"]).unwrap();
            }
            if batch_size > 0 && (mode == "limited" || mode == "first") {
                scanner.batch_readahead(1).fragment_readahead(1);
            }
            if mode == "range" {
                scanner
                    .limit(Some((n / 2) as i64), Some((n / 4) as i64))
                    .unwrap();
            }
            let mut stream = scanner.try_into_stream().await.unwrap();
            while let Some(b) = stream.try_next().await.unwrap() {
                if steps == 0 {
                    first = start.elapsed().as_secs_f64();
                }
                let t = Instant::now();
                counts.push(b.num_rows());
                let lo = count + if mode == "range" { n / 4 } else { 0 };
                fixture.verify(
                    &b,
                    lo..lo + b.num_rows(),
                    &mut hasher,
                    matches!(mode, "range" | "first" | "head4"),
                    mode == "series",
                );
                count += b.num_rows();
                steps += 1;
                verify += t.elapsed();
                if mode == "first" {
                    break;
                }
            }
            drop(stream);
            if mode == "first" {
                assert!(count > 0 && count <= n);
            } else if mode == "head4" {
                assert_eq!(count, 4);
            } else {
                assert_eq!(count, if mode == "range" { n / 2 } else { n });
            }
        }
        let duration = start.elapsed();
        let stats = store.io_stats_incremental();
        row["elapsed_s"] = json!(duration.as_secs_f64());
        row["first_s"] = json!(first);
        row["verify_s"] = json!(verify.as_secs_f64());
        row["read_iops"] = json!(stats.read_iops);
        row["read_bytes"] = json!(stats.read_bytes);
        row["steps"] = json!(steps);
        row["produced_rows"] = json!(count);
        row["first_rows"] = json!(counts.first());
        row["row_counts"] = json!(counts);
        row["details"] = json!(details);
        row["hash"] = json!(hasher.finalize().to_string());
    }
    row["peak_rss"] = json!(peak());
    if let Some(b) = ds.session().read_budget() {
        let stats = b.stats();
        row["read_budget"] = json!({"peak":stats.peak_reserved_bytes, "final":b.reserved_bytes(),
            "waiters":b.waiting_readers(), "grown":stats.grown_bytes, "overdrawn":stats.overdrawn_bytes,
            "waited_us":stats.waited.as_micros()});
    }
    row["layout"] = layout(&ds).await;
    assert_eq!(row["layout"]["rows"], n);
    println!("{row}");
}
