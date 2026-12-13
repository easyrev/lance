    // Nested list row boundaries, long continuations, offsets and gapped reads.
    #[rstest]
    #[case::stable21(ConcreteFileVersion::V2_1, false)]
    #[case::stable22(ConcreteFileVersion::V2_2, false)]
    #[case::planar(ConcreteFileVersion::V2_3, false)]
    #[case::nulls21(ConcreteFileVersion::V2_1, true)]
    #[case::nulls22(ConcreteFileVersion::V2_2, true)]
    #[case::nulls23(ConcreteFileVersion::V2_3, true)]
    #[tokio::test]
    async fn test_list_depth_real_threshold(
        #[case] version: ConcreteFileVersion,
        #[case] nullable: bool,
    ) {
        let nrows: usize = if nullable {2603}else{263};
        const BIG: usize = 9 * 1024 * 1024 + 3;
        let metadata = HashMap::from([
            (STRUCTURAL_ENCODING_META_KEY.to_owned(),STRUCTURAL_ENCODING_MINIBLOCK.to_owned()),
            ("lance-encoding:compression".to_owned(),"none".to_owned()),
        ]);
        fn mix(x: usize) -> i32 {
            let mut n=(x as u32).wrapping_add(44039);
            n=(n ^ (n>>16)).wrapping_mul(0x7feb352d);
            n=(n ^ (n>>15)).wrapping_mul(0x846ca68b);
            (n ^ (n>>16)) as i32
        }
        let mut lengths=vec![];
        let mut children=vec![];
        let mut valid=vec![];
        let mut child_valid=vec![];
        for r in 0..nrows+8 {
            let allowed=!nullable || r%31!=9;
            let count=if !allowed || nullable && r%29==8 {0}else{1+(mix(r) as u32%5) as usize};
            lengths.push(count);
            valid.push(allowed);
            for j in 0..count {
                let key=7*r+j;
                let ok=!nullable || key%19!=3;
                let n=if !ok || nullable && key%11==2 {0}
                      else if nullable {2_400+(mix(key+900) as u32%1_200) as usize}
                      else if r==134 && j==0 {BIG}
                      else {22_000+(mix(key+900) as u32%13_000) as usize};
                children.push(n);
                child_valid.push(ok);
            }
        }
        assert_eq!(children.contains(&BIG),!nullable);
        if nullable {assert!(children.iter().copied().max().unwrap()*5 < 18_000);}
        let count=children.iter().sum::<usize>();
        let values=if nullable{
            Int32Array::from_iter((0..count).map(|i|(i%911!=25).then(||mix(i))))
        }else{
            Int32Array::from_iter_values((0..count).map(mix))
        };
        let inner=ListArray::new(
            Arc::new(Field::new("item",DataType::Int32,true).with_metadata(metadata.clone())),
            OffsetBuffer::from_lengths(children),Arc::new(values),nullable.then(||NullBuffer::from(child_valid)),
        );
        let lists=ListArray::new(
            Arc::new(Field::new("item",inner.data_type().clone(),true)),
            OffsetBuffer::from_lengths(lengths),Arc::new(inner),nullable.then(||NullBuffer::from(valid)),
        );
        let schema=Arc::new(ArrowSchema::new(vec![
            Field::new("lists",lists.data_type().clone(),true).with_metadata(metadata),
        ]));
        let input=RecordBatch::try_new(schema.clone(),vec![Arc::new(lists)]).unwrap().slice(4,nrows);
        let fs=FsFixture::default();
        write_lance_file(
            RecordBatchIterator::new([Ok(input.clone())],schema),&fs,version,
            FileWriterOptions {data_cache_bytes:Some(256<<20),max_page_bytes:Some(256<<20),..Default::default()},
        ).await;
        let reader=FileReader::try_open(
            fs.scheduler.open_file(&fs.tmp_path,&CachedFileSize::unknown()).await.unwrap(),
            None,Arc::<DecoderPlugins>::default(),&test_cache(),
            FileReaderOptions {batch_size_bytes:Some(256<<20),..Default::default()},
        ).await.unwrap();
        let pages=&reader.metadata().column_infos[0].page_infos;
        let size=pages.iter().flat_map(|p|p.buffer_offsets_and_sizes.iter().map(|(_,n)|*n)).max().unwrap();
        let sparse=pages.iter().any(|p| matches!(&p.encoding,PageEncoding::Planar(planar) if planar.sparse().is_some()));
        eprintln!("DEPTH_LAYOUT {version:?} {nullable} {} {size} {sparse}",pages.len());
        if !nullable {
            assert!(size>64<<20);
            assert_eq!(pages.len(),1);
            let _=chunked_file_value_compression(&pages[0].encoding);
            assert!(!sparse);
        }
        for (name,batch) in [("all",11),("ranges",17),("full_batch",512),("one",1),("first",3)]{
            let ranges=match name {
                "ranges"=>vec![2_u64..42,44..45,48..98,114..131,132..142,151..171,173..nrows as u64-4,nrows as u64-1..nrows as u64],
                "one"=>vec![126..134,nrows as u64-5..nrows as u64],
                _=>vec![0..nrows as u64],
            };
            let indices=ranges.iter().cloned().flatten().map(|i|i as usize).collect::<Vec<_>>();
            let params=if ranges.len()==1{ReadBatchParams::RangeFull}else{ReadBatchParams::Ranges(ranges.into())};
            fs.object_store.io_stats_incremental();
            let mut stream=reader.read_stream(params,batch,1,FilterExpression::no_filter()).await.unwrap();
            let mut n=0;
            let mut batches=0;
            while let Some(output)=stream.try_next().await.unwrap(){
                assert_eq!(output.num_columns(),1);
                assert!(output.num_rows()>0 && output.num_rows()<=batch as usize);
                for idx in 0..output.num_rows() {
                    let row=indices[n];
                    let actual=output.column(0).slice(idx,1);
                    let expected=input.column(0).slice(row,1);
                    assert!(actual.as_ref()==expected.as_ref(),"mismatch at row {row}, mode={name}");
                    n+=1;
                }
                batches+=1;
                if name=="first"{break}
            }
            drop(stream);
            if name=="first"{assert!(n>0 && n<=3 && batches==1)}else{assert_eq!(indices.len(),n)}
            let stats=fs.object_store.io_stats_incremental();
            eprintln!("LIST_DEPTH {version:?} {nullable} {name} {n} {batches} {} {}",stats.read_iops,stats.read_bytes);
        }
    }
