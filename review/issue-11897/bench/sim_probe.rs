// Standalone simulated cloud-store reader benchmark (50 ms RTT, 100 MB/s per-IOP, 1.25 GB/s aggregate).
use arrow_array::{
    Array, ArrayRef, Int16Array, ListArray, RecordBatch, cast::AsArray, types::Int16Type,
};
use arrow_buffer::OffsetBuffer;
use arrow_schema::{DataType, Field};
use bytes::Bytes;
use futures::{TryStreamExt, future::BoxFuture};
use lance_core::{cache::LanceCache, datatypes::Schema, deepsize};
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
    traits::Reader,
    utils::CachedFileSize,
};
use object_store::path::Path;
use std::{
    env,
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, oneshot};

const LATENCY: Duration = Duration::from_millis(50);
const RATE: f64 = 100_000_000.0;
const AGGREGATE: f64 = 1_250_000_000.0;
type Ticket = (f64, oneshot::Sender<()>);

fn peak_rss_bytes() -> u64 {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    let usage = unsafe {
        assert_eq!(libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()), 0);
        usage.assume_init()
    };
    usage.ru_maxrss as u64 * if cfg!(target_os = "macos") { 1 } else { 1024 }
}

fn sample(i: usize) -> i16 {
    let mut x = (i as u64)
        .wrapping_add(1827)
        .wrapping_mul(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    (x ^ (x >> 31)) as i16
}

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
                peak.fetch_max(pending.len() as u64, Relaxed);
                let rate = RATE.min(AGGREGATE / pending.len() as f64);
                let secs = pending
                    .iter()
                    .map(|t| t.0 / rate)
                    .fold(f64::INFINITY, f64::min);
                let t = Instant::now();
                let msg = tokio::select! {
                    msg = rx.recv() => if msg.is_none() { break; } else { msg },
                    _ = tokio::time::sleep(Duration::from_secs_f64(secs)) => None,
                };
                let sent = t.elapsed().as_secs_f64() * rate;
                let mut j = 0;
                while j < pending.len() {
                    pending[j].0 -= sent;
                    if pending[j].0 <= 0.0 || pending[j].1.is_closed() {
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

#[derive(Debug)]
struct SlowReader {
    raw: Arc<dyn Reader>,
    link: Arc<Link>,
}

impl deepsize::DeepSizeOf for SlowReader {
    fn deep_size_of_children(&self, _: &mut deepsize::Context) -> usize {
        0
    }
}

impl Reader for SlowReader {
    fn path(&self) -> &Path {
        self.raw.path()
    }
    fn block_size(&self) -> usize {
        65536
    }
    fn io_parallelism(&self) -> usize {
        64
    }
    fn size(&self) -> BoxFuture<'_, object_store::Result<usize>> {
        Box::pin(async move { Ok(self.raw.size_u64().await? as usize) })
    }
    fn get_range(&self, range: Range<usize>) -> BoxFuture<'static, object_store::Result<Bytes>> {
        self.get_range_u64(range.start as u64..range.end as u64)
    }
    fn get_range_u64(&self, range: Range<u64>) -> BoxFuture<'static, object_store::Result<Bytes>> {
        let link = self.link.clone();
        let raw = self.raw.clone();
        Box::pin(async move {
            link.transfer(range.end - range.start).await;
            raw.get_range_u64(range).await
        })
    }
    fn get_all(&self) -> BoxFuture<'_, object_store::Result<Bytes>> {
        panic!("unexpected full-object read")
    }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().collect();
    let mode = args[1].as_str();
    let file_path = Path::from_absolute_path(&args[2]).unwrap();
    let n: usize = 1000;
    let width: usize = 400_000;

    if mode == "write" {
        let store = Arc::new(ObjectStore::local());
        let values = Int16Array::from_iter_values((0..n * width).map(sample));
        let arr = ListArray::new(
            Arc::new(Field::new("item", DataType::Int16, true)),
            OffsetBuffer::from_lengths(vec![width; n]),
            Arc::new(values),
            None,
        );
        let batch = RecordBatch::try_from_iter([("series", Arc::new(arr) as ArrayRef)]).unwrap();
        let mut w = versions::create_writer(
            ConcreteFileVersion::V2_2,
            store.create(&file_path).await.unwrap(),
            Schema::try_from(batch.schema().as_ref()).unwrap(),
            FileWriterOptions::default(),
        )
        .unwrap();
        w.prepare_for_flush();
        w.write_batch(&batch).await.unwrap();
        w.finish().await.unwrap();
        return;
    }

    let variant = &args[3];
    let profile = args[4].as_str(); // "batch4" or "default"
    let stop_first = mode == "first";

    let store = Arc::new(
        ObjectStore::local()
            .with_io_parallelism(64)
            .unwrap()
            .with_block_size(65536),
    );
    let scheduler = ScanScheduler::new(store.clone(), SchedulerConfig::max_bandwidth(&store));
    let raw_file = scheduler
        .open_file(&file_path, &CachedFileSize::unknown())
        .await
        .unwrap();
    let link = Link::new();
    let slow_file = scheduler.open_reader(Arc::new(SlowReader {
        raw: raw_file.reader().clone(),
        link: link.clone(),
    }));
    let (batch_size, batch_readahead, options) = match profile {
        "batch4" => (4_u32, 1_u32, FileReaderOptions::default()),
        "default" => (
            8192_u32,
            16_u32,
            FileReaderOptions {
                batch_size_bytes: Some(16 * 1024 * 1024),
                ..FileReaderOptions::default()
            },
        ),
        _ => panic!("unknown profile {profile}"),
    };
    let reader = FileReader::try_open(
        slow_file,
        None,
        Arc::<DecoderPlugins>::default(),
        &LanceCache::no_cache(),
        options,
    )
    .await
    .unwrap();

    link.reset();
    let started = Instant::now();
    let mut first_batch_secs = 0.0;
    let mut first_batch_rows = 0_usize;
    let mut batches = 0_usize;
    let mut stream = reader
        .read_stream(
            ReadBatchParams::RangeFull,
            batch_size,
            batch_readahead,
            FilterExpression::no_filter(),
        )
        .await
        .unwrap();

    let mut row_idx = 0_usize;
    while let Some(b) = stream.try_next().await.unwrap() {
        if batches == 0 {
            first_batch_secs = started.elapsed().as_secs_f64();
            first_batch_rows = b.num_rows();
        }
        batches += 1;
        let lists = b.column(0).as_list::<i32>();
        for j in 0..lists.len() {
            assert!(!lists.is_null(j));
            let c = lists.value(j);
            let vals = c.as_primitive::<Int16Type>().values();
            assert_eq!(vals.len(), width);
            // Spot-check start, mid, end values during timed sim so CPU loop does not dominate 50ms link model,
            // while still checking full integrity on boundaries.
            let base = row_idx * width;
            for &off in &[0, 1, width / 2, width - 2, width - 1] {
                assert_eq!(vals[off], sample(base + off));
            }
            row_idx += 1;
        }
        if stop_first {
            break;
        }
    }
    drop(stream);
    let elapsed = started.elapsed().as_secs_f64();
    if !stop_first {
        assert_eq!(row_idx, n);
    }
    println!(
        "{{\"variant\":\"{variant}\",\"profile\":\"{profile}\",\"mode\":\"{mode}\",\"rows\":{row_idx},\"first_rows\":{first_batch_rows},\"batches\":{batches},\"elapsed_ms\":{:.2},\"first_ms\":{:.2},\"rss_mib\":{:.2},\"calls\":{},\"bytes_mb\":{:.2},\"max_active\":{}}}",
        elapsed * 1000.0,
        first_batch_secs * 1000.0,
        peak_rss_bytes() as f64 / (1024.0 * 1024.0),
        link.calls.load(Relaxed),
        link.bytes.load(Relaxed) as f64 / 1_000_000.0,
        link.max_active.load(Relaxed),
    );
}
