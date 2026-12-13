#!/usr/bin/env python3
"""Generate a second Dataset client: no batch/readahead overrides when BATCH=0."""
from pathlib import Path
import sys
s=Path(__file__).with_name("wide_probe.rs").read_text()
def edit(before,after):
    global s
    assert s.count(before)==1,before
    s=s.replace(before,after)
edit("scanner.batch_size(batch_size).scan_in_order(true);",
     """if batch_size>0 {
                scanner.batch_size(batch_size).scan_in_order(true);
            }
            if mode=="head4" {
                scanner.limit(Some(4),None).unwrap();
            }""")
edit('if mode == "limited" || mode == "first" {','if batch_size>0 && (mode == "limited" || mode == "first") {')
edit('mode == "range" || mode == "first",','matches!(mode,"range"|"first"|"head4"),')
edit('let mut details = vec![];', 'let mut details = vec![];\n        let mut counts=Vec::new();')
edit("let lo = count + if", "counts.push(b.num_rows());\n                let lo = count + if")
edit('if mode == "first" {\n                assert!(count > 0);',
     '''if mode == "first" {
                assert!(count > 0 && count<=n);
            } else if mode=="head4" {
                assert_eq!(count,4);''')
edit('row["steps"] = json!(steps);','''row["steps"] = json!(steps);
        row["produced_rows"]=json!(count);
        row["first_rows"]=json!(counts.first());
        row["row_counts"]=json!(counts);''')
Path(sys.argv[1]).write_text(s)
