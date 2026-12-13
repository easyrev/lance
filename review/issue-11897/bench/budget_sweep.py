#!/usr/bin/env python3
"""Read a fixed old file through genuine Dataset session limits, with and without siblings."""
import argparse
import tempfile
from pathlib import Path
from matrix import Matrix

parser=argparse.ArgumentParser()
parser.add_argument("--reps",type=int,default=3)
parser.add_argument("--bin",default="bin")
parser.add_argument("--work",default="tmp")
parser.add_argument("--out",default="results/budget.jsonl")
parser.add_argument("--seed",type=int,default=11897)
parser.add_argument("--formats",default="2.2,2.3")
parser.add_argument("--caps",default="0,128,256,512,2048")
parser.add_argument("--siblings",default="0,20")
args=parser.parse_args()
m=Matrix(args)
for ver in args.formats.split(","):
    for extra in map(int,args.siblings.split(",")):
        with tempfile.TemporaryDirectory(dir=m.dir,prefix="budget_") as tmp:
            file=Path(tmp)/"old"
            facts=(ver,"list",1000,400000,extra)
            w=m.run("budget",0,"base","write",file,*facts)
            assert w["layout"]["pages"]==1,w
            for rep in range(args.reps+1):
                for cap in m.shuffle(map(int,args.caps.split(","))):
                    for program in m.shuffle(["base","read"]):
                        r=m.run("budget",rep,program,"scan",file,*facts,origin="base",budget=cap)
                        assert r["hash"]==w["hash"]
                        if cap:
                            print("budget",cap,"MiB",r["read_budget"],flush=True)
print(f"verified {m.k} operations",flush=True)
