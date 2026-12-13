// Append to wide_probe.rs in a diagnostic copy, never in the production patch.
// Four scans share the very same Dataset and Session. Drop one after its first batch (the read budget may shorten a batch).
async fn shared_check(a: &[String]) {
    let dir = &a[2];
    let n: usize = a[3].parse().unwrap();
    let extra: usize = a[4].parse().unwrap();
    let budget_mib: u64 = a[5].parse().unwrap();
    let expected_hash = &a[6];
    let cancel: usize = a[7].parse().unwrap();
    let session = Session::default().with_read_memory_limit(budget_mib << 20);
    let dataset = Arc::new(
        DatasetBuilder::from_uri(format!("file-object-store://{dir}"))
            .with_session(Arc::new(session))
            .with_block_size(65536)
            .load()
            .await
            .unwrap(),
    );
    let budget = dataset.session().read_budget().unwrap().clone();
    let start = Arc::new(tokio::sync::Barrier::new(4));
    let mut jobs = tokio::task::JoinSet::new();
    for job in 0..4 {
        let ds = dataset.clone();
        let start = start.clone();
        jobs.spawn(async move {
            let fixture = Fixture::new(n, "list", 400000, extra);
            let mut h = Hasher::new();
            let mut rows = 0;
            let mut query = ds.scan();
            query
                .batch_size(4)
                .scan_in_order(true)
                .batch_readahead(1)
                .fragment_readahead(1);
            start.wait().await;
            let mut stream = query.try_into_stream().await.unwrap();
            while let Some(b) = stream.try_next().await.unwrap() {
                let end = rows + b.num_rows();
                fixture.verify(&b, rows..end, &mut h, job == cancel, false);
                rows = end;
                if job == cancel {
                    break;
                }
            }
            drop(stream);
            (job, rows, h.finalize().to_string())
        });
    }
    let mut completed = vec![];
    while let Some(r) = jobs.join_next().await {
        let (job, rows, hash) = r.unwrap();
        if job == cancel {
            assert!(
                (1..=4).contains(&rows),
                "cancelled scan returned {rows} rows"
            );
        } else {
            assert_eq!(rows, n);
            assert_eq!(&hash, expected_hash);
        }
        completed.push((job, rows, hash));
    }
    completed.sort();
    assert_eq!(completed.len(), 4);
    let before = (budget.reserved_bytes(), budget.waiting_readers());
    tokio::time::timeout(Duration::from_secs(5), async {
        while budget.reserved_bytes() != 0 || budget.waiting_readers() != 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("session did not release all reservations and waiters");
    let stat = budget.stats();
    println!(
        "{}",
        json!({"shared":4,"cancel_id":cancel,"completed":completed,"immediate":before,
        "limit_mib":budget_mib,"budget_peak":stat.peak_reserved_bytes,"overdraw":stat.overdrawn_bytes,
        "waited_us":stat.waited.as_micros(),"reserved":budget.reserved_bytes(),"waiters":budget.waiting_readers()})
    );
}
