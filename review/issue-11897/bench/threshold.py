#!/usr/bin/env python3
"""Black-box correctness at the exact average-width and page-size cutoffs."""
import argparse
from matrix import Matrix
import tempfile
from pathlib import Path

p=argparse.ArgumentParser()
p.add_argument("--bin",default="bin")
p.add_argument("--work",default="tmp")
p.add_argument("--out",default="results/threshold.jsonl")
p.add_argument("--seed",type=int,default=11897)
a=p.parse_args()
m=Matrix(a)
for ver in ("2.2","2.3"):
    for shape in ("list","large"):
        for n,w in ((2048,16383),(2048,16384),(2048,16385),(511,32768),(512,32768),(513,32768)):
            data=ver,shape,n,w,1
            split=n*w*2>32*2**20 and w*2>32768
            with tempfile.TemporaryDirectory(dir=m.dir,prefix="threshold_") as t:
                files={v:Path(t)/v for v in ("base","write")}
                rows={}
                for v in m.shuffle(files):
                    r=m.run("threshold",0,v,"write",files[v],*data)
                    rows[v]=r
                    assert r["batches"]==1 and r["layout"]["other_pages"]==[1]
                    assert (r["layout"]["pages"]>1)==(v=="write" and split)
                assert rows["write"]["hash"]==rows["base"]["hash"]
                if not split:assert rows["write"]["layout"]==rows["base"]["layout"]
                for mode in ("scan","sparse"):
                    seen=None
                    for origin,v in m.shuffle([("base","base"),("base","read"),("write","base"),("write","read")]):
                        r=m.run("threshold",0,v,mode,files[origin],*data,origin=origin)
                        if seen is not None:assert seen==r["hash"]
                        seen=r["hash"]
                        assert r["layout"]==rows[origin]["layout"]
print("verified",m.k,"operations",flush=True)
