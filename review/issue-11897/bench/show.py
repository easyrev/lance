#!/usr/bin/env python3
"""Compact console view of unmodified Matrix results. Use summarize.py first for a complete audit."""
import argparse,json,statistics
from collections import defaultdict
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument("files",nargs="+",type=Path)
p.add_argument("--ops",default="write,scan")
p.add_argument("--shape",default="")
p.add_argument("--tag",default="")
p.add_argument("--ver",default="")
p.add_argument("--warmup",action="store_true")
p.add_argument("--paired",action="store_true")
a=p.parse_args()
rows=defaultdict(list)
def wanted(field,actual):return not field or actual in field.split(",")
for file in a.files:
    for line in file.read_text().splitlines():
        x = json.loads(line)
        if "error" in x:continue
        if not a.warmup and x["rep"]<1:continue
        if not wanted(a.ops,x["mode"]) or not wanted(a.shape,x["shape"]) or not wanted(a.tag,x["tag"]) or not wanted(a.ver,x["format"]):continue
        key=(x["tag"],x["format"],x["shape"],x["n"],x["extra"],x.get("page_mib"),x.get("budget_mib",0),x.get("limit_gib",0),x["mode"])
        rows[key+(x["origin"],x["variant"])].append(x)
def fields(group):
    mid=statistics.median
    times=[r["elapsed_s"]*1000 for r in group]
    mem=[r["peak_rss"]/(1<<20) for r in group]
    return [mid(mem),min(mem),max(mem),mid(times),min(times),max(times),
            mid(r["layout"]["pages"] for r in group),
            mid(r.get("read_iops",0) for r in group),
            mid(r.get("read_bytes",0) for r in group)/1e6,mid(r.get("first_s",0)*1000 for r in group),
            mid(r.get("cgroup",{}).get("memory.peak",0) for r in group)/2**20]
print("tag version shape rows siblings page budget cap mode file program N   RSS(MiB) lo hi   ms lo hi  pages requests MB first_ms cgMiB")
for dims,group in sorted(rows.items()):
    vals=fields(group)
    if a.paired:
        if dims[-2:]==("base","base"):continue
        base=rows[dims[:-2]+("base","base")]
        if not base:continue
        ref=fields(base)
        vals=[100*(x/b-1) if b else 0 for x,b in zip(vals,ref)]
    print(*dims,len(group),*(round(x,2) for x in vals))

