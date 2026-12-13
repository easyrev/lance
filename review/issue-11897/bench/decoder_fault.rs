    // Only used with a one-shot error injected into DecodeMiniBlockTask.
    #[rstest]
    #[case::v2_1(ConcreteFileVersion::V2_1)]
    #[case::v2_2(ConcreteFileVersion::V2_2)]
    #[case::v2_3(ConcreteFileVersion::V2_3)]
    #[tokio::test]
    async fn test_injected_miniblock_decode_fault_and_retry(#[case] version: ConcreteFileVersion) {
        const ROWS: usize = 20 * 1024 * 1024;
        const PAGES: usize = 1;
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
        let reader=FileReader::try_open(
            fs.scheduler.open_file(&fs.tmp_path, &CachedFileSize::unknown()).await.unwrap(),
            None, Arc::<DecoderPlugins>::default(), &test_cache(),
            FileReaderOptions {batch_size_bytes:Some(1<<20),..Default::default()},
        ).await.unwrap();
        let pages=&reader.metadata().column_infos[0].page_infos;
        assert_eq!(pages.len(),1);
        let page=&pages[0];
        let size=page.buffer_offsets_and_sizes.iter().map(|(_,n)|*n).max().unwrap();
        assert!(size>64<<20);
        let _=chunked_file_value_compression(&page.encoding);
        if let PageEncoding::Planar(layout)=&page.encoding {assert!(layout.sparse().is_none());}
        let mut before=0;
        let mut errors=0;
        for attempt in 0..2 {
            let mut stream=reader.read_stream(
                ReadBatchParams::RangeFull,262144,1,FilterExpression::no_filter()
            ).await.unwrap();
            let mut rows=0;
            loop {
                match stream.try_next().await {
                    Ok(Some(batch))=>{
                        let col=batch.column(0).as_primitive::<Int32Type>();
                        assert_eq!(col.null_count(),0);
                        assert!(!col.is_empty());
                        for value in col.values().iter(){
                            assert_eq!(*value,sample(rows),"bad value at {rows}");
                            rows+=1;
                        }
                    }
                    Ok(None)=>{
                        assert_eq!(attempt,1,"missing injected error");
                        assert_eq!(rows,ROWS);
                        break;
                    }
                    Err(e)=>{
                        assert_eq!(attempt,0);
                        assert!(e.to_string().contains("injected test MiniBlock decoding failure"),"{e}");
                        assert!(rows>0 && rows<ROWS);
                        before=rows;
                        errors+=1;
                        break;
                    }
                }
            }
            drop(stream);
        }
        assert_eq!(errors,1);
        eprintln!("DECODE_FAULT {version:?} {size} {before} {errors} {ROWS}");
    }
