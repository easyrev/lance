#!/usr/bin/env python3
"""Supplemental value tests for the forced 512 B build.

Copy the two upstream fixtures into separate test functions, leaving all original
assertions and tests intact. Count every returned value including duplicates.
This supplements the small-page experiment and cannot supersede its failures.
"""
from pathlib import Path
f=Path("rust/lance-file/src/reader.rs")
s=f.read_text()
assert "fn test_tiny_group_values_" not in s
one="    #[tokio::test]\n    async fn test_read_batches_page_reads_into_one_request()"
a=s.index(one)
b=s.index("    /// Read \x60ranges\x60 of every column",a)
x=s[a:b].replace("test_read_batches_page_reads_into_one_request","test_tiny_group_values_int32")
x=x[:x.index("        let stats = fs.object_store.io_stats_incremental();")]+'''        let stats = fs.object_store.io_stats_incremental();
        let input = gen_batch().col("x", array::step::<Int32Type>())
            .into_reader_rows(RowCount::from(10_000), BatchCount::from(10))
            .collect::<std::result::Result<Vec<_>, _>>().unwrap();
        let reference=concat_batches(&input[0].schema(), &input).unwrap();
        let output=concat_batches(&batches[0].schema(), &batches).unwrap();
        assert_eq!(output.columns(), reference.columns());
        eprintln!("VALUES int32 rows={} pages={} calls={}",output.num_rows(),num_pages,stats.read_iops);
    }

'''
a2=s.index("    #[rstest]\n    #[case::small_budget(1024 * 1024, false)]",s.index("    async fn test_read_batches_page_reads_into_one_request()"))
b2=s.index("    #[tokio::test]\n    async fn test_reused_reader_keeps_decoded_byte_budget_for_zstd_miniblocks()",a2)
y=s[a2:b2].replace("test_byte_sized_read_plans_sparse_utf8_ranges","test_tiny_group_values_utf8")
start=y.index("        if grows_first_batch {")
end=y.index("        assert!(capacity <= target as usize);",start)
y=y[:start]+'''        eprintln!("VALUES utf8 target={} original_growth={} first_rows={} capacity={}",target,grows_first_batch,first.num_rows(),capacity);
'''+y[end:]
assert "assert_eq!(output.column(0).as_string::<i32>(), &expected);" in y
assert "input).unwrap();" in x
f.write_text(s[:a]+x+y+s[a:])
