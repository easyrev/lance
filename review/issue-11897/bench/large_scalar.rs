    // Scale up the contiguous request test at the real production threshold.
    #[rstest]
    #[case::v2_1(ConcreteFileVersion::V2_1)]
    #[case::v2_2(ConcreteFileVersion::V2_2)]
    #[case::v2_3(ConcreteFileVersion::V2_3)]
    #[tokio::test]
    async fn test_large_scalar_adjacent_pages_at_default_cutoff(#[case] version: ConcreteFileVersion) {
        const ROWS: usize = 20 * 1024 * 1024;
        const PAGES: usize = 3;
        const BLOCK: usize = 64 * 1024;
        fn sample(row: usize) -> i32 {
            let mut x=(row as u32).wrapping_add(1827);
            x=(x ^ (x>>16)).wrapping_mul(0x7feb352d);
            x=(x ^ (x>>15)).wrapping_mul(0x846ca68b);
            (x ^ (x>>16)) as i32
        }
        let fs=FsFixture::default();
        let field = Field::new("scalar", DataType::Int32, false).with_metadata(HashMap::from([(
            STRUCTURAL_ENCODING_META_KEY.to_string(), STRUCTURAL_ENCODING_MINIBLOCK.to_string(),
        )]));
        let schema=Arc::new(ArrowSchema::new(vec![field]));
        let for_batch=schema.clone();
        let input=(0..PAGES).map(move |page| {
            let data = arrow_array::Int32Array::from_iter_values((page*ROWS..(page+1)*ROWS).map(sample));
            RecordBatch::try_new(for_batch.clone(),vec![Arc::new(data)])
        });
        write_lance_file(
            RecordBatchIterator::new(input, schema), &fs, version,
            FileWriterOptions {data_cache_bytes:Some(64<<20),max_page_bytes:Some(256<<20),..Default::default()},
        ).await;
        for limit in [1_u64,256] {
            let target=limit<<20;
            let reader=FileReader::try_open(
                fs.scheduler.open_file(&fs.tmp_path, &CachedFileSize::unknown()).await.unwrap(),
                None, Arc::<DecoderPlugins>::default(), &test_cache(),
                FileReaderOptions {batch_size_bytes:Some(target),..Default::default()},
            ).await.unwrap();
            let pages=&reader.metadata().column_infos[0].page_infos;
            let mut buffers=Vec::new();
            for page in pages.iter(){
                buffers.push(page.buffer_offsets_and_sizes.iter().map(|(_, n)|*n).max().unwrap());
                let _=chunked_file_value_compression(&page.encoding);
                if let PageEncoding::Planar(layout)=&page.encoding {assert!(layout.sparse().is_none());}
            }
            eprintln!("SHAPE {version:?} {buffers:?}");
            assert_eq!(buffers.len(),PAGES);
            assert!(buffers.iter().all(|size| *size>64<<20));
            // First invocation initializes the metadata. Reset counters before each observation.
            for op in ["warm","all","intervals","first"] {
                let params = if op=="intervals" {
                    let ranges=(0..PAGES*ROWS).step_by(2*BLOCK).map(|i| i as u64..(i+BLOCK) as u64).collect::<Vec<_>>();
                    ReadBatchParams::Ranges(ranges.into())
                }else{ReadBatchParams::RangeFull};
                fs.object_store.io_stats_incremental();
                let mut stream=reader.read_stream(params,(PAGES*ROWS) as u32,1,FilterExpression::no_filter()).await.unwrap();
                let mut n=0_usize;
                let mut steps=0;
                let mut first=0;
                let mut peak=0;
                while let Some(batch)=stream.try_next().await.unwrap(){
                    if steps==0 {first=batch.num_rows();}
                    let col=batch.column(0).as_primitive::<Int32Type>();
                    assert_eq!(col.null_count(),0);
                    peak=peak.max(col.get_buffer_memory_size());
                    assert!(!col.is_empty());
                    for v in col.values().iter() {
                        let index=if op=="intervals"{(n/BLOCK)*2*BLOCK+n%BLOCK}else{n};
                        assert_eq!(*v, sample(index),"bad value at {index}");
                        n+=1;
                    }
                    steps+=1;
                    if op=="first" {break;}
                }
                drop(stream);
                assert!(n>0 && n<=PAGES*ROWS && first>0 && first<=n);
                if op!="first" {assert_eq!(n, if op=="intervals"{PAGES*ROWS/2}else{PAGES*ROWS});}
                let stats=fs.object_store.io_stats_incremental();
                if op!="warm" {
                    eprintln!("SCALAR {version:?} {limit} {op} {n} {steps} {first} {peak} {} {} {}",stats.read_iops,stats.read_bytes,buffers[0]);
                }
            }
        }
    }

