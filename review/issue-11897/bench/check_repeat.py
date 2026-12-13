#!/usr/bin/env python3
"""Audit balanced writer ordering, one matching stock-reader scan for every layout."""
import argparse, collections, csv, hashlib, json, statistics
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument("root",type=Path)
p.add_argument("--out",type=Path,required=True)
a=p.parse_args()
source=a.root
logs=source/"logs"
results=source/"results"
if (logs/"leaf").exists():
    logs=logs/"leaf"
    results=results/"leaf"
raw=results/"mixed-repeat.jsonl"
for name in ("mixed_repeat.py","matrix.py"):
    digest=hashlib.sha256(Path(__file__).with_name(name).read_bytes()).hexdigest()
    assert digest+"  "+name in (logs/"repeat.sha256").read_text()
assert (logs/"mixed-repeat.log").read_text().splitlines()[-1]=="verified 52 operations"
rows=[json.loads(r) for r in raw.open()]
assert len(rows)==52 and len({r["hash"] for r in rows})==1
data=[]
for rep in range(13):
    chunk=rows[rep*4:rep*4+4]
    assert [r["mode"] for r in chunk]==["write","write","scan","scan"]
    for r in chunk:
        assert (r["rep"],r["seed"],r["format"],r["shape"],r["extra"],r["n"],r["width"])==(rep,21589,"2.2","mixed",0,1000,400000)
        assert r["tag"]=="mixed-repeat" and r["input_bytes"]==783_444_824
        assert r["page_mib"]==32 and not r.get("limit_gib",0) and not r["budget_mib"] and r["batch"]==4
    writers={r["origin"]:r for r in chunk[:2]}
    readers={r["origin"]:r for r in chunk[2:]}
    assert set(writers)==set(readers)=={"base","write"}
    for k,w in writers.items():
        assert w["variant"]==k and w["batches"]==1
        assert readers[k]["layout"]==w["layout"] and readers[k]["variant"]=="base"
    if not rep: continue
    b,w=writers["base"],writers["write"]
    data.append(dict(rep=rep,first=chunk[0]["origin"],base_s=b["elapsed_s"],write_s=w["elapsed_s"],
        change_pct=100*(w["elapsed_s"]/b["elapsed_s"]-1),
        base_mib=b["peak_rss"]/2**20,write_mib=w["peak_rss"]/2**20,
        rss_change_pct=100*(w["peak_rss"]/b["peak_rss"]-1)))
assert collections.Counter(r["first"] for r in data)=={"base":6,"write":6}
a.out.parent.mkdir(exist_ok=True,parents=True)
with a.out.open("w",newline="") as f:
    w=csv.DictWriter(f,fieldnames=data[0].keys())
    w.writeheader()
    w.writerows(data)
for first in ("all","base","write"):
    values=[r for r in data if first=="all" or r["first"]==first]
    print(source.name,first,"n",len(values),"candidate faster",sum(r["change_pct"]<0 for r in values),
          {k:round(statistics.median(r[k] for r in values),3) for k in ("base_s","write_s","change_pct","rss_change_pct")})
