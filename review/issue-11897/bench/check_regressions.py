#!/usr/bin/env python3
"""Cross-check the independently compiled controls against the raw Linux logs."""
import argparse, csv, itertools, json, re
from collections import Counter, defaultdict
from pathlib import Path

p = argparse.ArgumentParser()
p.add_argument("logs", type=Path, help="parent directory of adaptive, fault, nested and wire")
p.add_argument("--out", type=Path, required=True)
p.add_argument("--only", default="nested,ci,fault,contention")
p.add_argument("--leaf",action="store_true",help="use logs/leaf for the corrected reader")
a = p.parse_args()
a.out.mkdir(parents=True, exist_ok=True)
formats = ("2.2", "2.3")

def read(name):
    return (a.logs / (name.removeprefix("adaptive/") if a.leaf else name)).read_text()

def cases(name):
    return list(map(json.loads, read(name).splitlines()))

def done(*jobs):
    for job in jobs:
        if a.leaf:
            job="../"+{"nested-build":"leaf-clients","nested-final":"leaf-clients","fault-check":"leaf-clients","guard-contend":"leaf-ci","tiny-values":"leaf-values","guard-ci":"leaf-ci"}[job]
        assert read(job+".exit").strip() == "0", job

def save(name, data):
    with (a.out / (name+".csv")).open("w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=data[0].keys())
        w.writeheader()
        w.writerows(data)

if "nested" in a.only.split(","):
    done("nested-build", "nested-final")
    variants = ("base", "read", "read-safe")
    todo = set(itertools.product(formats, (3,5), (131072,4096), (0,3), variants))
    files, bins = defaultdict(set), defaultdict(set)
    records = cases("nested/final.jsonl")
    for r in records:
        ver,d,b,start,v = (r[i] for i in ("version","d","batch","start","reader"))
        todo.remove((ver,d,b,start,v))
        files[ver,d].add(r["file_sha"])
        bins[v].add(r["sha"])
        assert read(f"nested/{v}.sha256").split()[0] == r["sha"]
        log = read("nested/"+r["log"])
        assert "pages=1" in log and ("MiniBlockLayout" if ver=="2.2" else "Planar(PlanarLayout") in log
        assert int(re.search(r"max_buffer=(\d+)",log)[1]) > 64 * 2**20
        expect_err = v == "read" and d == 5
        if expect_err:
            assert not r["ok"] and r["rc"] != 0
            assert "Incorrect length of values buffer for FixedSizeListArray" in log
        else:
            assert r["ok"] and r["rc"] == 0
            assert f'NESTED verified rows={r["n"]-start} d={d} cols=64 batch={b} start={start}' in log
    assert not todo and all(len(v) == 1 for v in files.values())
    assert len(set.union(*bins.values())) == 3 == sum(map(len,bins.values()))
    save("nested",records)
    print("nested", Counter((r["reader"],r["ok"]) for r in records))

if "ci" in a.only.split(","):
    done("guard-ci","tiny-values")
    checks=[
        ("grouped/ci/nextest-write","1211 tests run: 1211 passed, 1 skipped"),
        ("adaptive/ci/nextest-read","10367 tests run: 10367 passed, 4 skipped"),
        ("ci/tiny","10365 tests run: 10297 passed, 68 failed, 4 skipped"),
        ("adaptive/ci/tiny-safe","10367 tests run: 10364 passed, 3 failed, 4 skipped"),
        ("adaptive/ci/tiny-values","4 tests run: 4 passed"),
    ]
    if a.leaf:
        checks=[("ci/nextest-read","10368 tests run: 10368 passed, 4 skipped"),
                ("ci/leaf-tiny","10368 tests run: 10367 passed, 1 failed, 4 skipped"),
                ("ci/tiny-values","4 tests run: 4 passed")]
        assert read("../leaf-tiny.exit").strip()=="1"
        assert "test_read_batches_page_reads_into_one_request" in read("ci/leaf-tiny.log")
    for name, result in checks:
        t = read(name+".log")
        assert result in t, (name,t[-380:])
    values = [line.strip() for line in t.splitlines() if "VALUES " in line]
    assert len(values)==4,values
    print("CI and diagnostic pass counts checked", *values,sep="\n")

if "fault" in a.only.split(","):
    done("fault-check")
    results=[]
    for ver, queue, v in itertools.product(formats, ("standard","lite"), ("base","read-safe")):
        log = read(f"fault/{ver}-{queue}-{v}.log")
        ((lo,hi),)=re.findall(r"INJECTED (\d+) (\d+)",log)
        assert int(lo) <= 100 * 2**20 < int(hi)
        (before,) = re.findall(rf"FAULT queue={queue} version={v} delivered=(\d+) retry=1000 injected=1",log)
        assert (4 if v=="read-safe" else 0) <= int(before) < 1000
        assert "panicked" not in log
        results.append(dict(format=ver,queue=queue,reader=v,delivered=int(before),retry=1000,start=lo,end=hi))
    save("fault",results)
    print("injected read errors",len(results),"retry rows",sum(r["retry"] for r in results))

if "contention" in a.only.split(","):
    done("guard-contend")
    fixtures = {r["format"]:r for r in cases("adaptive/contention-fixtures.jsonl")}
    results=[]
    todo=set(formats)
    for r in cases("adaptive/contention.jsonl"):
        ver = r["format"]
        todo.remove(ver)
        f=fixtures[ver]
        assert f["layout"]["pages"] == 1 and f["variant"] == "base"
        assert read("adaptive/base.sha256").split()[0] == f["sha256"]
        assert read("adaptive/contend.sha256").split()[0] == r["sha"]
        assert r["limit_mib"] == 2048 and r["shared"] == len(r["completed"]) == 24
        assert r["reserved"] == r["waiters"] == 0 and r["cancel_id"] == 1
        assert r["budget_peak"] > 0
        for i,(job,n,h) in enumerate(r["completed"]):
            assert i==job
            if job==1:
                assert 1<=n<=4
            else:
                assert n==r["n"]==320 and h==r["baseline_hash"]==f["hash"]
        results.append(dict(format=ver,full=23,cancelled_after=r["completed"][1][1],budget_mib=r["limit_mib"],
                           peak=r["budget_peak"],overdraw=r["overdraw"],waited_us=r["waited_us"],
                           end_reserved=r["immediate"][0],end_waiters=r["immediate"][1],
                           final_reserved=r["reserved"],final_waiters=r["waiters"]))
    assert not todo
    save("contention",results)
    print("contention",len(results),"cases, 46 completed", [r["waited_us"] for r in results])
