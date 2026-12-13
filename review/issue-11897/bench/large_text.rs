    // Supplemental check for disjoint UTF-8 ranges with production thresholds.
    #[rstest]
    #[case::v2_2(ConcreteFileVersion::V2_2)]
    #[case::v2_3(ConcreteFileVersion::V2_3)]
    #[tokio::test]
    async fn test_large_text_disjoint_ranges_at_default_cutoff(#[case] version: ConcreteFileVersion) {
        const ROWS: usize = 16384;
        const WIDTH: usize = 8 * 1024;
        let fs = FsFixture::default();
        // Printable synthetic input. No live dataset or network access.
        let body = StringArray::from_iter_values((0..ROWS).map(|row| {
            let mut bytes = vec![0u8; WIDTH];
            let mut x = (row as u64 + 11).wrapping_mul(0x9e3779b97f4a7c15);
            for dst in bytes.chunks_exact_mut(8) {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                dst.copy_from_slice(&((x & 0x3f3f3f3f3f3f3f3f) | 0x4040404040404040).to_le_bytes());
            }
            String::from_utf8(bytes).unwrap()
        }));
        let field = Field::new("text", DataType::Utf8, false).with_metadata(HashMap::from([(
            STRUCTURAL_ENCODING_META_KEY.to_string(),
            STRUCTURAL_ENCODING_MINIBLOCK.to_string(),
        )]));
        let schema = Arc::new(ArrowSchema::new(vec![field]));
        let input = RecordBatch::try_new(schema.clone(), vec![Arc::new(body.clone())]).unwrap();
        write_lance_file(
            RecordBatchIterator::new([Ok(input)], schema), &fs, version,
            FileWriterOptions { max_page_bytes: Some(256 << 20), ..Default::default() },
        ).await;
        for limit in [1_u64, 4, 16] {
            let target = limit << 20;
            let reader = FileReader::try_open(
                fs.scheduler.open_file(&fs.tmp_path, &CachedFileSize::unknown()).await.unwrap(),
                None, Arc::<DecoderPlugins>::default(), &test_cache(),
                FileReaderOptions { batch_size_bytes: Some(target), ..Default::default() },
            ).await.unwrap();
            let pages = &reader.metadata().column_infos[0].page_infos;
            let largest = pages.iter().flat_map(|p| p.buffer_offsets_and_sizes.iter().map(|(_, n)|*n)).max().unwrap();
            eprintln!("SHAPE {version:?} pages={} max_buffer={largest}", pages.len());
            assert_eq!(pages.len(),1);
            assert!(largest>64<<20);
            // Match structural mini-blocks as well as 2.3 planar chunked values.
            let _ = chunked_file_value_compression(&pages[0].encoding);
            if let PageEncoding::Planar(layout) = &pages[0].encoding {
                assert!(layout.sparse().is_none());
            }
            for stride in [1_usize,2] {
                let params=if stride==1 { ReadBatchParams::RangeFull } else {
                    let ranges=(0..ROWS as u64).step_by(stride).map(|row|row..row+1).collect::<Vec<_>>();
                    ReadBatchParams::Ranges(ranges.into())
                };
                fs.object_store.io_stats_incremental();
                let mut stream=reader.read_stream(params,8192,4,FilterExpression::no_filter()).await.unwrap();
                let mut n=0;
                let mut steps=0;
                let mut first=0;
                let mut peak=0;
                let mut large=0;
                while let Some(batch)=stream.try_next().await.unwrap() {
                    if steps==0 {first=batch.num_rows();}
                    let s=batch.column(0).as_string::<i32>();
                    let bytes=s.get_buffer_memory_size();
                    peak=peak.max(bytes);
                    if bytes>target as usize {large+=1;}
                    assert_eq!(s.null_count(),0);
                    for i in 0..batch.num_rows() {
                        assert_eq!(s.value(i).as_bytes(),body.value(n*stride).as_bytes());
                        n+=1;
                    }
                    steps+=1;
                }
                drop(stream);
                assert_eq!(n,ROWS/stride);
                let stats=fs.object_store.io_stats_incremental();
                eprintln!("TEXT {version:?} {limit} {stride} {n} {steps} {first} {peak} {large} {} {} {largest}",stats.read_iops,stats.read_bytes);
                assert!(first>0 && steps>0);
            }
        }
    }
