#!/usr/bin/env python3
"""Compare point and batched takes at fixed page targets. Each query starts a fresh process."""
import argparse, tempfile
from pathlib import Path
from matrix import Matrix

p=argparse.ArgumentParser()
p.add_argument("--bin",default="bin")
p.add_argument("--work",default="tmp")
p.add_argument("--out",default="results/layout-queries.jsonl")
p.add_argument("--reps",type=int,default=5)
p.add_argument("--formats",default="2.2,2.3")
p.add_argument("--shapes",default="list,mixed")
p.add_argument("--pages",default="16,32,64,128")
p.add_argument("--seed",type=int,default=11897)
args=p.parse_args()
m=Matrix(args)
for ver in args.formats.split(","):
    for shape in args.shapes.split(","):
        facts=(ver,shape,1000,400000,0)
        for page in m.shuffle(map(int,args.pages.split(","))):
            variants=("base","group","write")
            with tempfile.TemporaryDirectory(dir=m.dir,prefix="sensitivity_") as d:
                paths={v:Path(d)/v for v in variants}
                layouts={}
                for v in m.shuffle(variants):
                    r=m.run("layout-queries",0,"write" if v=="write" else "base","write",paths[v],*facts,
                            page=page,group=page if v=="group" else 0,origin=v)
                    layouts[v]=r["layout"]
                    assert r["batches"]>1 if v=="group" else r["batches"]==1
                    if shape=="list":
                        assert layouts[v]["pages"]==1 if v=="base" else layouts[v]["pages"]>1
                    check=m.run("layout-queries",0,"base","scan",paths[v],*facts,page=page,origin=v)
                    assert check["hash"]==r["hash"] and check["layout"]==layouts[v]
                for rep in range(args.reps+1):
                    for op in m.shuffle(("take","sparse","first")):
                        seen=None
                        for v in m.shuffle(variants):
                            r=m.run("layout-queries",rep,"base",op,paths[v],*facts,page=page,origin=v)
                            assert r["layout"]==layouts[v]
                            if op!="first":
                                if seen is not None:assert seen==r["hash"]
                                seen=r["hash"]
print("verified",m.k,"operations",flush=True)
