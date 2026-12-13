// Diagnostic only. Use a legacy 320-row equal list file from trace_probe.
use arrow_array::{Array, cast::AsArray, types::Int16Type};
use futures::TryStreamExt;
use lance_core::cache::LanceCache;
use lance_encoding::decoder::{DecoderPlugins, FilterExpression};
use lance_file::reader::{FileReader, FileReaderOptions};
use lance_io::{
    ReadBatchParams,
    object_store::ObjectStore,
    scheduler::{ScanScheduler, SchedulerConfig},
    utils::CachedFileSize,
};
use object_store::path::Path;
use std::{env, sync::Arc, time::Duration};
use tokio::time::{Instant, timeout};
const LIMIT: u64 = 8 << 20;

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
    let args = env::args().collect::<Vec<_>>();
    let path = Path::from_absolute_path(&args[1]).unwrap();
    let lite = args[2] == "lite";
    let store = Arc::new(ObjectStore::local());
    let scheduler = ScanScheduler::new(
        store.clone(),
        SchedulerConfig {
            io_buffer_size_bytes: LIMIT,
            use_lite_scheduler: Some(lite),
        },
    );
    let file = scheduler
        .open_file_with_priority(&path, 1, &CachedFileSize::unknown())
        .await
        .unwrap();
    let earlier = file.with_priority(0);
    let later = file.with_priority(2);
    let reader = FileReader::try_open(
        file,
        None,
        Arc::<DecoderPlugins>::default(),
        &LanceCache::no_cache(),
        FileReaderOptions::default(),
    )
    .await
    .unwrap();
    let mut stream = reader
        .read_stream(
            ReadBatchParams::RangeFull,
            4,
            1,
            FilterExpression::no_filter(),
        )
        .await
        .unwrap();
    let first = stream.try_next().await.unwrap().unwrap();
    assert_eq!(first.num_rows(), 4);
    drop(first);
    // Leave a higher-priority response unconsumed. An ordinary lower-priority
    // sentinel must remain blocked both before and after our next row group.
    let blocker = earlier.submit_single(0..LIMIT, 0);
    let sentinel = later.submit_single(LIMIT..LIMIT + 4096, 0);
    tokio::pin!(sentinel);
    let before = timeout(Duration::from_millis(250), &mut sentinel).await;
    assert!(before.is_err(), "the control request was not blocked");
    let start = Instant::now();
    let mut seen = 4;
    let mut timed_out = false;
    while seen < 96 {
        let batch = match timeout(Duration::from_secs(3), stream.try_next()).await {
            Ok(v) => v.unwrap().unwrap(),
            Err(_) => {
                timed_out = true;
                break;
            }
        };
        let list = batch.column(0).as_list::<i32>();
        for j in 0..list.len() {
            assert!(!list.is_null(j));
            let child = list.value(j);
            let values = child.as_primitive::<Int16Type>().values();
            assert_eq!(values.len(), 400000);
            for pos in [0, 1, 15723, 199999, 399999] {
                assert_eq!(values[pos], sample(seen * 400000 + pos));
            }
            seen += 1;
        }
    }
    let elapsed = start.elapsed();
    assert!(
        timeout(Duration::from_millis(120), &mut sentinel)
            .await
            .is_err()
    );
    assert_eq!(
        timeout(Duration::from_secs(5), blocker)
            .await
            .unwrap()
            .unwrap()
            .len(),
        LIMIT as usize
    );
    assert_eq!(
        timeout(Duration::from_secs(5), &mut sentinel)
            .await
            .unwrap()
            .unwrap()
            .len(),
        4096
    );
    // An intentionally blocked old build must recover after releasing the sibling.
    let next = timeout(Duration::from_secs(5), stream.try_next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(next.num_rows() > 0);
    println!(
        "PRESSURE queue={} limit={} sentinel=blocked seen={} stalled={} elapsed_ms={} resumed={}",
        args[2],
        LIMIT,
        seen,
        timed_out,
        elapsed.as_millis(),
        next.num_rows()
    );
    if args.len() > 3 {
        assert_eq!(timed_out, args[3] == "stall");
    }
}
