#!/usr/bin/env python3
"""Summarize verified simulated-link runs independently of main performance measurements."""
import csv,json,statistics,sys
from collections import defaultdict
from pathlib import Path
source=Path(sys.argv[1])
dest=source.with_suffix(".csv")
data=[json.loads(s) for s in source.read_text().splitlines()]
assert source.with_suffix(".log").read_text().splitlines()[-1]==f"verified {len(data)} operations"
sets=defaultdict(list)
sha={}
files={}
for i,r in enumerate(data,1):
    assert i==r["step"] and sha.setdefault(r["variant"],r["sha256"])==r["sha256"]
    assert files.setdefault(r["format"],r["file_sha256"])==r["file_sha256"]
    assert 0<r["first_s"]<=r["elapsed_s"]
    if not r["rep"]:continue
    sets[(r["format"],r["mode"],r["variant"])].append(r)
assert len(sha)==len(set(sha.values()))
rows=[]
for (ver,mode,v),items in sorted(sets.items()):
    assert sorted(t["rep"] for t in items)==list(range(1,len(items)+1))
    row=dict(version=ver,mode=mode,variant=v,reps=len(items))
    for metric in ("first_s","elapsed_s","peak_rss","read_bytes","read_iops","active","max_iop"):
        ts=[t[metric] for t in items]
        row.update({metric+"_min":min(ts),metric+"_median":statistics.median(ts),metric+"_max":max(ts)})
    rows.append(row)
    print(ver,mode,v,row["reps"],*(round(row[k+"_median"],3) for k in ("first_s","elapsed_s","read_bytes","read_iops","active")))
with dest.open("w",newline="") as f:
    w=csv.DictWriter(f,fieldnames=rows[0].keys())
    w.writeheader()
    w.writerows(rows)
