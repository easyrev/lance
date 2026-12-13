#!/usr/bin/env python3
"""Experiment only. Keep the 32 MiB first load and vary later groups."""
import sys
from pathlib import Path
src=Path(sys.argv[1])
s=src.read_text()
key="    let mut loads = Vec::new();"
assert s.count(key)==1
s=s.replace(key,"""    let follow = std::env::var("BENCH_FOLLOW_MIB").ok()
        .map_or(target, |t| t.parse::<u64>().unwrap() << 20);
"""+key)
key="        if bytes > target\n"
assert s.count(key)==1
s=s.replace(key,"""        let goal = if loads.is_empty() { target } else { follow };
        if bytes > goal
""")
src.write_text(s)
