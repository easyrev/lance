#!/usr/bin/env python3
"""Check nested List<List<Int32>> behavior, retaining invalid forced-layout controls."""
import argparse, csv, hashlib, itertools, re
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument("tests",type=Path)
p.add_argument("--out",type=Path,required=True)
a=p.parse_args()
script=Path(__file__).resolve().parent
def d(p):
    return hashlib.sha256((script/p).read_bytes()).hexdigest()
for suffix,source,levels in [("-initial","_initial",84541),("-capped","_capped",33541),("","",None)]:
    folder=a.tests/("list-depth"+suffix)
    driver=(a.tests/(folder.name+"-run.log")).read_text()
    assert d("list_depth.sh") in driver and d("list_depth"+source+".rs") in driver
    assert "ab6398ae9a705566fd743e4ea4bb5886df240591dd4f591464fe3555c4f2a3e0" in driver
    if levels:
        assert not (folder/"read.log").exists()
        log=(folder/"base.log").read_text()
        assert "6 tests run: 3 passed, 3 failed" in log
        assert log.count(f"Mini-block cannot encode {levels} rep/def levels in one top-level row")==3
        assert {s.split()[1] for s in log.splitlines() if s.strip().startswith("DEPTH_LAYOUT ")}=={"V2_1","V2_2","V2_3"}
        print("Rejected forced layouts:",levels,"levels in one row, before changes")
    else:
        assert driver.count("c760afc24631d45996169b4bd530382c76da6fcb8e3f12e1236c8ad672d9a660  Cargo.lock")==2
        for name,n in [("lance-file/src/reader.rs",1),("lance-encoding/src/encodings/logical/primitive/miniblock_decode.rs",2)]:
            hashes=re.findall(r"([0-9a-f]{64})  rust/"+re.escape(name),driver)
            assert len(hashes)==2 and len(set(hashes))==n
rows=[]
for variant in ("base","read"):
    log=(folder/(variant+".log")).read_text()
    assert "6 tests run: 6 passed" in log and "panicked" not in log
    expected=set(itertools.product(("V2_1","V2_2","V2_3"),("true","false"),("all","ranges","full_batch","one","first")))
    layouts={}
    for s in log.splitlines():
        if s.strip().startswith("DEPTH_LAYOUT "):
            _,ver,na,pages,largest,sparse=s.split()
            assert (ver,na) not in layouts
            assert int(pages)>0 and int(largest)>0
            if na=="false":
                assert int(pages)==1 and int(largest)>64*2**20 and sparse=="false"
            layouts[ver,na]=(int(pages),int(largest),sparse)
        if s.strip().startswith("LIST_DEPTH "):
            _,ver,na,op,*metrics=s.split()
            pages,size,sparse=layouts[ver,na]
            expected.remove((ver,na,op))
            n,batches,iops,read=map(int,metrics)
            total=2603 if na=="true" else 263
            assert 0<batches<=n and read>0 and iops>0
            if op=="first":
                assert batches==1 and 0<n<=3
            else:
                assert n=={"all":total,"ranges":total-38,"full_batch":total,"one":13}[op]
            rows.append(dict(version=ver,nullable=na,mode=op,program=variant,pages=pages,max_buffer=size,sparse=sparse,
                             rows=n,batches=batches,requests=iops,read_bytes=read))
    assert not expected and len(layouts)==6
rows.sort(key=lambda r:tuple(r[k] for k in ("version","nullable","mode","program")))
assert len(rows)==60
for x,y in zip(rows[::2],rows[1::2]):
    for key in ("version","nullable","mode","pages","max_buffer","sparse","rows"):
        assert x[key]==y[key],(key,x,y)
    if x["mode"]=="first" and x["nullable"]=="false":assert y["read_bytes"]<x["read_bytes"]
a.out.parent.mkdir(exist_ok=True,parents=True)
with a.out.open("w",newline="") as f:
    w=csv.DictWriter(f,fieldnames=rows[0].keys())
    w.writeheader()
    w.writerows(rows)
print("Depth-two lists",len(rows),"observations,",sum(r["rows"] for r in rows),"rows compared")
