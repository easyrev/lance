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
    let offsets: Vec<_> = col
        .page_infos
        .iter()
        .map(|p| {
            p.buffer_offsets_and_sizes
                .iter()
                .map(|&(x, y)| [x, y])
                .collect::<Vec<_>>()
        })
        .collect();
    json!({"buffers":offsets, "file_bytes":meta.file_size_bytes,"pages":sizes.len(),"page_max":sizes.iter().max(),"page_min":sizes.iter().min(),
           "pages_gt32":sizes.iter().filter(|&&x|x>32<<20).count(),"types":codecs,"first_rows":&rows[..rows.len().min(8)],
           "other_pages":meta.column_infos.iter().skip(1).map(|c|c.page_infos.len()).collect::<Vec<_>>(),
           "rows":meta.num_rows, "version":format!("{:?}",meta.version)})
}
#[tokio::main]
async fn main() {
    let a: Vec<String> = env::args().collect();
    if a[1] == "calibrate" {
        calibrate().await;
        return;
    }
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

        let watch = Arc::new(ReadWatch {
            epoch: Instant::now(),
            armed: AtomicBool::new(false),
            slow: setting("SLOW", 0) == 1,
            link: Link::new(),
            ranges: Default::default(),
        });
        let options = lance_io::object_store::ObjectStoreParams {
            object_store_wrapper: Some(Arc::new(SlowReadsWrapper(watch.clone()))),
            ..Default::default()
        };
        let mut builder = DatasetBuilder::from_uri(uri)
            .with_store_params(options)
            .with_session(Arc::new(sess));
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
        row["peak_open"] = json!(peak());
        watch.link.reset();
        watch.armed.store(true, Relaxed);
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
            scanner.batch_size(batch_size).scan_in_order(true);
            if mode == "series" {
                scanner.project(&["series"]).unwrap();
            }
            if mode == "limited" || mode == "first" {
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
                let lo = count + if mode == "range" { n / 4 } else { 0 };
                fixture.verify(
                    &b,
                    lo..lo + b.num_rows(),
                    &mut hasher,
                    mode == "range" || mode == "first",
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
                assert!(count > 0);
            } else {
                assert_eq!(count, if mode == "range" { n / 2 } else { n });
            }
        }
        let duration = start.elapsed();
        watch.armed.store(false, Relaxed);
        let stats = store.io_stats_incremental();
        let observed = watch.ranges.lock().unwrap().clone();
        row["slow"] = json!(watch.slow);
        row["transfers"] = json!(observed);
        row["max_active"] = json!(watch.link.max_active.load(Relaxed));
        row["modeled_bytes"] = json!(watch.link.bytes.load(Relaxed));
        row["modeled_calls"] = json!(watch.link.calls.load(Relaxed));
        row["elapsed_s"] = json!(duration.as_secs_f64());
        row["first_s"] = json!(first);
        row["verify_s"] = json!(verify.as_secs_f64());
        row["read_iops"] = json!(stats.read_iops);
        row["read_bytes"] = json!(stats.read_bytes);
        row["steps"] = json!(steps);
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

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use tokio::sync::{mpsc, oneshot};
#[derive(Debug)]
struct ReadWatch {
    epoch: Instant,
    armed: AtomicBool,
    slow: bool,
    link: Arc<Link>,
    ranges: std::sync::Mutex<Vec<(bool, u64, u64, u64, u64)>>,
}

const LATENCY: Duration = Duration::from_millis(50);
const RATE: f64 = 100_000_000.;
const AGGREGATE: f64 = 1_250_000_000.;
type Ticket = (f64, oneshot::Sender<()>);

#[derive(Debug)]
struct Link {
    tx: mpsc::UnboundedSender<Ticket>,
    bytes: AtomicU64,
    calls: AtomicU64,
    max_active: Arc<AtomicU64>,
}
impl Link {
    fn new() -> Arc<Self> {
        let (tx, mut rx) = mpsc::unbounded_channel::<Ticket>();
        let max_active = Arc::new(AtomicU64::new(0));
        let peak = max_active.clone();
        tokio::spawn(async move {
            let mut pending: Vec<Ticket> = Vec::new();
            loop {
                if pending.is_empty() {
                    let Some(msg) = rx.recv().await else {
                        break;
                    };
                    pending.push(msg);
                }
                // Each arrival or completion changes the fair share. Apply
                // the previous service rate only to already-active transfers.
                peak.fetch_max(pending.len() as u64, Relaxed);
                let rate = RATE.min(AGGREGATE / pending.len() as f64);
                let secs = pending
                    .iter()
                    .map(|t| t.0 / rate)
                    .fold(f64::INFINITY, f64::min);
                let t = Instant::now();
                let msg = tokio::select! {
                    msg=rx.recv() => if msg.is_none() {break;} else {msg},
                    _=tokio::time::sleep(Duration::from_secs_f64(secs)) => None,
                };
                let sent = t.elapsed().as_secs_f64() * rate;
                let mut j = 0;
                while j < pending.len() {
                    pending[j].0 -= sent;
                    if pending[j].0 <= 0. || pending[j].1.is_closed() {
                        let (_, done) = pending.swap_remove(j);
                        let _ = done.send(());
                    } else {
                        j += 1;
                    }
                }
                if let Some(req) = msg {
                    pending.push(req);
                }
            }
        });
        Arc::new(Self {
            tx,
            bytes: 0.into(),
            calls: 0.into(),
            max_active,
        })
    }
    async fn transfer(&self, len: u64) {
        self.bytes.fetch_add(len, Relaxed);
        self.calls.fetch_add(1, Relaxed);
        tokio::time::sleep(LATENCY).await;
        let (tx, rx) = oneshot::channel();
        self.tx.send((len as f64, tx)).unwrap();
        rx.await.unwrap();
    }
    fn reset(&self) {
        self.calls.store(0, Relaxed);
        self.bytes.store(0, Relaxed);
        self.max_active.store(0, Relaxed);
    }
}
async fn calibrate() {
    for n in [1, 8, 32] {
        let link = Link::new();
        let t = Instant::now();
        let bytes = 20_000_000;
        futures::future::join_all((0..n).map(|_| link.transfer(bytes))).await;
        let actual = t.elapsed().as_secs_f64();
        let expect =
            LATENCY.as_secs_f64() + (bytes as f64 / RATE).max((n * bytes) as f64 / AGGREGATE);
        println!("CALIBRATE {n} {bytes} {expect:.6} {actual:.6}");
        assert_eq!(link.calls.load(Relaxed), n);
        assert_eq!(link.max_active.load(Relaxed), n);
        assert!(actual >= expect * 0.98 && actual <= expect * 1.1);
    }
}

#[derive(Debug)]
struct SlowReads {
    target: Arc<dyn object_store::ObjectStore>,
    watch: Arc<ReadWatch>,
}

impl std::fmt::Display for SlowReads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SlowReads({})", self.target)
    }
}

#[lance_derive::async_trait]
impl object_store::ObjectStore for SlowReads {
    async fn put_opts(
        &self,
        location: &object_store::path::Path,
        bytes: object_store::PutPayload,
        opts: object_store::PutOptions,
    ) -> object_store::Result<object_store::PutResult> {
        self.target.put_opts(location, bytes, opts).await
    }

    async fn put_multipart_opts(
        &self,
        location: &object_store::path::Path,
        opts: object_store::PutMultipartOptions,
    ) -> object_store::Result<Box<dyn object_store::MultipartUpload>> {
        self.target.put_multipart_opts(location, opts).await
    }

    async fn get_opts(
        &self,
        location: &object_store::path::Path,
        options: object_store::GetOptions,
    ) -> object_store::Result<object_store::GetResult> {
        let start = self.watch.epoch.elapsed().as_micros() as u64;
        let head = options.head;
        let result = self.target.get_opts(location, options).await?;
        if !head && self.watch.armed.load(Relaxed) {
            let range = result.range.clone();
            assert!(range.end > range.start);
            if self.watch.slow {
                self.watch.link.transfer(range.end - range.start).await;
            }
            let stop = self.watch.epoch.elapsed().as_micros() as u64;
            self.watch.ranges.lock().unwrap().push((
                location.as_ref().ends_with(".lance"),
                range.start,
                range.end,
                start,
                stop,
            ));
        }
        Ok(result)
    }

    async fn get_ranges(
        &self,
        location: &object_store::path::Path,
        ranges: &[std::ops::Range<u64>],
    ) -> object_store::Result<Vec<bytes::Bytes>> {
        assert!(
            !self.watch.armed.load(Relaxed),
            "unexpected multi-range path"
        );
        self.target.get_ranges(location, ranges).await
    }

    fn delete_stream(
        &self,
        locations: futures::stream::BoxStream<
            'static,
            object_store::Result<object_store::path::Path>,
        >,
    ) -> futures::stream::BoxStream<'static, object_store::Result<object_store::path::Path>> {
        self.target.delete_stream(locations)
    }

    fn list(
        &self,
        prefix: Option<&object_store::path::Path>,
    ) -> futures::stream::BoxStream<'static, object_store::Result<object_store::ObjectMeta>> {
        self.target.list(prefix)
    }

    async fn list_with_delimiter(
        &self,
        prefix: Option<&object_store::path::Path>,
    ) -> object_store::Result<object_store::ListResult> {
        self.target.list_with_delimiter(prefix).await
    }

    async fn copy_opts(
        &self,
        from: &object_store::path::Path,
        to: &object_store::path::Path,
        opts: object_store::CopyOptions,
    ) -> object_store::Result<()> {
        self.target.copy_opts(from, to, opts).await
    }

    async fn rename_opts(
        &self,
        from: &object_store::path::Path,
        to: &object_store::path::Path,
        opts: object_store::RenameOptions,
    ) -> object_store::Result<()> {
        self.target.rename_opts(from, to, opts).await
    }
}

#[derive(Debug)]
struct SlowReadsWrapper(Arc<ReadWatch>);

impl lance_io::object_store::WrappingObjectStore for SlowReadsWrapper {
    fn wrap(
        &self,
        _store_prefix: &str,
        target: Arc<dyn object_store::ObjectStore>,
    ) -> Arc<dyn object_store::ObjectStore> {
        Arc::new(SlowReads {
            target,
            watch: self.0.clone(),
        })
    }

    fn wrap_paginated(
        &self,
        _store_prefix: &str,
        original: Arc<dyn object_store::list::PaginatedListStore>,
    ) -> Option<Arc<dyn object_store::list::PaginatedListStore>> {
        Some(original)
    }
}
