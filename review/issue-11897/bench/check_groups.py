#!/usr/bin/env python3
"""Control the concurrency effect on lists with few page-sized segments."""
from pathlib import Path
from collections import Counter,defaultdict
from itertools import product
import argparse,hashlib,json
from summarize import write_csv,stats

p=argparse.ArgumentParser()
p.add_argument("linux",type=Path)
p.add_argument("--out",type=Path,required=True)
p.add_argument("--sizes",type=int,nargs="+",default=[320])
a=p.parse_args()
src=a.linux
logs=src/"logs"/"leaf"
binary=(logs/"tune.sha256").read_text().split()[0]
assert binary==(src/"logs/tune.sha256").read_text().split()[0]
script=(logs/"sweep.sha256").read_text().split()[0]
assert script==hashlib.sha256(Path(__file__).with_name("sweep_writer.py").read_bytes()).hexdigest()
assert "BENCH_SLICE_GROUPS" in Path(__file__).with_name("tune_writer.py").read_text()
stats_rows=[]
policies=["base","batch1","batch2","batch4","write"]
for n in a.sizes:
    data=[json.loads(s) for s in (src/"results"/"leaf"/f"groups-{n}.jsonl").read_text().splitlines()]
    assert len(data)==120 and (logs/f"groups-{n}.log").read_text().splitlines()[-1]=="verified 120 operations"
    command=(src/"logs"/f"time-leaf-groups-{n}.cmd").read_text()
    assert f"--rows {n} --reps 5 --policies base,batch1,batch2,batch4,write --shapes list" in command
    expected=set(product(("2.2","2.3"),range(6),policies,("write","scan")))
    layouts={}
    groups=defaultdict(list)
    assert len({x["hash"] for x in data})==1
    for x in data:
        ver,r,policy,op=x["format"],x["rep"],x["origin"],x["mode"]
        expected.remove((ver,r,policy,op))
        assert (x["page_mib"],x["n"],x["shape"],x["extra"],x["width"])==(32,n,"list",1,400000)
        assert x["layout"]["other_pages"]==[1] and x["input_bytes"]==800000*n
        assert x["tag"]=="tune" and x["seed"]==11897
        key=ver,policy=="base"
        assert layouts.setdefault(key,x["layout"])==x["layout"]
        role="base" if op=="scan" or policy=="base" else "write" if policy=="write" else "tune"
        assert role==x["variant"]
        if role=="tune":assert x["sha256"]==binary
        if r and op=="write":groups[ver,policy].append(x)
    assert not expected
    for ver in ("2.2","2.3"):
        for policy in policies:
            obs=groups[ver,policy]
            assert len(obs)==5
            record=dict(format=ver,rows=n,policy=policy,reps=len(obs),pages=obs[0]["layout"]["pages"])
            for metric,scale in [("peak_rss",2**20),("elapsed_s",.001)]:
                k={"peak_rss":"rss_mib","elapsed_s":"elapsed_ms"}[metric]
                record.update({k+"_"+label:val for label,val in stats([r[metric]/scale for r in obs]).items()})
            stats_rows.append(record)
            print(ver,n,policy,round(record["rss_mib_median"],1),round(record["elapsed_ms_median"],1))
write_csv(a.out,stats_rows)
