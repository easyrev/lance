#!/usr/bin/env python3
"""Check the scaled adjacent-page experiment at the production threshold."""
import argparse,csv,re,hashlib,itertools
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument("tests",type=Path)
p.add_argument("--out",type=Path,required=True)
a=p.parse_args()
run=(a.tests/"scalar-run.log").read_text()
assert "ab6398ae9a705566fd743e4ea4bb5886df240591dd4f591464fe3555c4f2a3e0" in run
assert hashlib.sha256(Path(__file__).with_name("large_scalar.rs").read_bytes()).hexdigest() in run
source_hashes=re.findall(r"([0-9a-f]{64})  rust/lance-file/src/reader.rs",run)
assert len(source_hashes)==2 and len(set(source_hashes))==1
observations=[]
total=3*20*1024*1024
for program in ("base","read"):
    log=(a.tests/"scalar"/(program+".log")).read_text()
    assert "3 tests run: 3 passed" in log
    expected=set(itertools.product(("V2_1","V2_2","V2_3"),(1,256),("all","intervals","first")))
    for line in log.splitlines():
        if not line.strip().startswith("SCALAR "):continue
        k,fmt,cap,mode,*metrics=line.split()
        expected.remove((fmt,int(cap),mode))
        rows,steps,first,peak,calls,nbytes,largest=map(int,metrics)
        assert 0<first<=rows<=total and steps>=1
        if mode=="all":assert rows==total
        if mode=="intervals":assert 2*rows==total
        if mode=="first":assert first==rows and steps==1
        assert min(calls,nbytes,peak)>0 and largest>64<<20
        observations.append(dict(format=fmt,cap_mib=int(cap),mode=mode,program=program,
            rows=rows,batches=steps,first_rows=first,peak_batch_capacity=peak,requests=calls,bytes=nbytes,
            first_page_max_buffer=largest))
    assert not expected,expected
observations.sort(key=lambda z:(z["format"],z["cap_mib"],z["mode"],z["program"]))
assert len(observations)==36
for x,y in zip(observations[::2],observations[1::2]):
    for k in ("format","cap_mib","mode","first_page_max_buffer"):assert x[k]==y[k]
    for k in ("rows","batches","first_rows","peak_batch_capacity"):assert x[k]==y[k]
    if x["mode"]!="first" or x["cap_mib"]==256:assert x["bytes"]==y["bytes"]
    if x["mode"]=="all":assert x["requests"]==y["requests"]==18
    if x["mode"]=="intervals":assert (x["requests"],y["requests"])==(480,483)
    if x["mode"]=="first" and x["cap_mib"]==1:assert y["bytes"]<x["bytes"]
a.out.parent.mkdir(exist_ok=True,parents=True)
with a.out.open("w",newline="") as f:
    w=csv.DictWriter(f,fieldnames=observations[0].keys())
    w.writeheader()
    w.writerows(observations)
print("Int32",len(observations),"observations,",sum(row["rows"] for row in observations),"values")
