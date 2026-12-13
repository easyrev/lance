#!/usr/bin/env python3
"""Rewrite a disposable writer checkout for the concurrency experiment only."""
from pathlib import Path
import sys
source=Path("rust/lance-file/src/writer/structural.rs")
s=source.read_text()
a=s.index("        for range in slices {",s.index("    async fn write_list_slices("))
b=s.index("            // FuturesOrdered polls all submitted pages.",a)
c=s.index("        Ok(())",b)
body=s[s.index("\n",a)+1:b]
if len(sys.argv)>1:
    # Materialize a fixed-size non-eager version separately after screening.
    n=int(sys.argv[1])
    assert 2<=n<=4
    pre=f"""        // Keep up to {n} input slices in flight. Flush the group before
        // expanding any more repetition and definition levels.
        for group in slices.chunks({n}) {{
"""
    enqueue="pending.extend(tasks);"
else:
    pre="""        // Temporary sweep, never part of a production patch.
        let window = std::env::var("BENCH_SLICE_GROUPS").unwrap().parse::<usize>().unwrap();
        let eager = std::env::var("BENCH_EAGER").unwrap()=="1";
        for group in slices.chunks(window) {
"""
    enqueue="""if eager {pending.extend(tasks.into_iter().map(spawn_eagerly));} else {pending.extend(tasks);}"""
s=s[:a]+pre+"""            let mut pending = FuturesOrdered::new();
            for range in group {
"""+body+"""                """+enqueue+"""
            }
            sink.write_pages(pending).await?;
        }
"""+s[c:]
source.write_text(s)
