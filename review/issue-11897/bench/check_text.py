#!/usr/bin/env python3
"""Validate high-volume UTF-8 regression recordings and collect batch observations."""
from pathlib import Path
import argparse, csv, itertools, re
p=argparse.ArgumentParser()
p.add_argument("tests",type=Path)
p.add_argument("--out",type=Path,required=True)
p.add_argument("--early",action="store_true")
a=p.parse_args()
failed=(a.tests/"text/base.log").read_text()
assert 'assertion failed: format!("{:?}",pages[0].encoding).contains("MiniBlock")' in failed
assert "1 passed, 1 failed" in failed
source="text-v2" if a.early else "text-fixed"
runner=(a.tests/(source+"-run.log")).read_text()
if not a.early:
    assert "ab6398ae9a705566fd743e4ea4bb5886df240591dd4f591464fe3555c4f2a3e0" in runner
    assert "b7ce528caec15062c252b56ff568a054efe358ea3c0d03687793fa74dbaea687" in (a.tests/"text-v2-run.log").read_text()
inputs=re.findall(r"([0-9a-f]{64})  rust/lance-file/src/reader.rs",runner)
assert len(inputs)==2 and len(set(inputs))==1
events=[]
for role in ("base","read"):
    body=(a.tests/source/(role+".log")).read_text()
    assert "2 tests run: 2 passed" in body
    seen=set(itertools.product(["V2_2","V2_3"],[1,4,16],[1,2]))
    for line in body.splitlines():
        if not line.strip().startswith("TEXT "):continue
        _,ver,*args=line.split()
        limit,stride,rows,batches,first,capacity,above,calls,nbytes,big=map(int,args)
        seen.remove((ver,limit,stride))
        assert rows*stride==16384 and 1<=batches<=rows and 0<first<=rows
        assert capacity>0 and 0<=above<=batches and big>64<<20 and calls>0 and nbytes>=big
        events.append(dict(program=role,format=ver,target_mib=limit,stride=stride,rows=rows,batches=batches,
                           first_rows=first,peak_batch_capacity=capacity,batches_above_target=above,
                           requests=calls,bytes=nbytes,largest_page_buffer=big))
    assert not seen,seen
assert len(events)==24
events.sort(key=lambda e:(e["format"],e["stride"],e["target_mib"],e["program"]))
for first,second in zip(events[::2],events[1::2]):
    for k in ("format","target_mib","stride","rows","largest_page_buffer"):assert first[k]==second[k]
    if not a.early:
        for k in first:
            if k!="program":assert first[k]==second[k],(first,second)
    elif first["target_mib"]==4 and first["stride"]==2:
        assert first["peak_batch_capacity"]==4174048 and second["peak_batch_capacity"]==6651504
a.out.parent.mkdir(parents=True,exist_ok=True)
with a.out.open("w",newline="") as f:
    w=csv.DictWriter(f,fieldnames=events[0].keys())
    w.writeheader()
    w.writerows(events)
print("UTF-8 production thresholds",len(events),"cases",sum(r["rows"] for r in events),"rows")
