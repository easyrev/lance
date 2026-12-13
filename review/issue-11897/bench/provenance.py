#!/usr/bin/env python3
"""Compare staged raw Linux data and commands with a remote hash inventory."""
import argparse, hashlib, json
from datetime import datetime, timezone
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument("directory",type=Path)
p.add_argument("--hashes",type=Path)
p.add_argument("--list",action="store_true")
p.add_argument("--out",type=Path,help="write jobs.json to this directory")
p.add_argument("--ends",type=Path,help="epoch and exit marker for each remote job")
args=p.parse_args()
root=args.directory
if args.hashes:
    inventory=set()
    for line in args.hashes.read_text().splitlines():
        h,name=line.split(None,1)
        assert not Path(name).is_absolute() and ".." not in Path(name).parts
        assert name.startswith(("logs/","results/"))
        f=root/name
        assert f.is_file() and not f.is_symlink(), name
        assert hashlib.sha256(f.read_bytes()).hexdigest()==h,name
        assert name not in inventory,name
        inventory.add(name)
    actual={str(f.relative_to(root)) for sub in ("logs","results") for f in (root/sub).rglob("*") if f.is_file()}
    assert actual==inventory,sorted(actual^inventory)[:4]
    print("matched",len(inventory),"files against remote SHA-256")
logs=root/"logs"
markers={}
if args.ends:
    for line in args.ends.read_text().splitlines():
        epoch,name=line.split(None,1)
        assert name.startswith("logs/") and name.endswith(".exit")
        k=Path(name).stem
        assert k not in markers
        markers[k]=datetime.fromtimestamp(int(epoch),timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
jobs=[]
for f in logs.glob("*.cmd"):
    label=f.stem
    log=(logs/(label+".job")).read_text()
    first=log.splitlines()[0]
    status=logs/(label+".exit")
    rc=int(status.read_text().strip()) if status.exists() else None
    if rc==0:
        last=log.splitlines()[-1]
        assert first.endswith("Z") and last.endswith("Z"),label
    else:
        last=None
    stamp=markers.pop(label) if args.ends else None
    if stamp:
        assert stamp >= first and (not last or last<=stamp),label
    jobs.append(dict(name=label,started=first,ended=last,exit_recorded=stamp,code=rc,command=f.read_text().strip()))
assert not markers,markers
jobs.sort(key=lambda v:(v["started"],v["name"]))
if args.list:
    print(*[(j["started"],j["name"],j["code"]) for j in jobs],sep="\n")
else:
    assert jobs and not any(j["code"] is None for j in jobs)
    runs=[j for j in jobs if j["name"].startswith("time-")]
    for r in runs:
        if r["name"]=="time-stress":
            assert r["code"]==143 and not r["ended"]
            assert (root/"results/leaf/stress.jsonl").stat().st_size==0
            continue
        assert r["code"]==0 and r["ended"]>=r["started"],r["name"]
        for job in jobs:
            ended=job["exit_recorded"] or job["ended"]
            if job==r or (not args.ends and not ended):continue
            assert ended<=r["started"] or job["started"]>=r["ended"],(r["name"],job["name"])
    ((args.out or root)/"jobs.json").write_text(json.dumps(jobs,indent=2)+"\n")
    print("Jobs:",len(jobs),"timed complete:",sum(r["code"]==0 for r in runs),"nonzero:",[(j["name"],j["code"]) for j in jobs if j["code"]])
