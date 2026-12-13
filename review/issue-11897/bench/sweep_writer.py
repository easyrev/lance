#!/usr/bin/env python3
"""Screen grouped encodes without changing the input batch, page target, or bytes."""
import argparse, os, tempfile
from pathlib import Path
from matrix import Matrix

p=argparse.ArgumentParser()
p.add_argument("--reps",type=int,default=3)
p.add_argument("--bin",default="bin")
p.add_argument("--work",default="tmp")
p.add_argument("--out",default="results/tune.jsonl")
p.add_argument("--seed",type=int,default=11897)
p.add_argument("--formats",default="2.2,2.3")
p.add_argument("--shapes",default="list,mixed")
p.add_argument("--policies",default="base,write,batch2,batch4,eager2,eager4")
p.add_argument("--rows",type=int,default=1000)
p.add_argument("--extra",type=int,default=1)
args=p.parse_args()
m=Matrix(args)
for ver in args.formats.split(","):
    for shape in args.shapes.split(","):
        facts=(ver,shape,args.rows,400000,args.extra)
        reference=None
        for rep in range(args.reps+1):
            for policy in m.shuffle(args.policies.split(",")):
                with tempfile.TemporaryDirectory(dir=m.dir,prefix="sweep_") as tmp:
                    path=Path(tmp)/policy
                    program=policy if policy in ("base","write") else "tune"
                    os.environ["BENCH_SLICE_GROUPS"]=policy[-1] if program=="tune" else "1"
                    os.environ["BENCH_EAGER"]=str(int(policy.startswith("eager")))
                    result=m.run("tune",rep,program,"write",path,*facts,origin=policy)
                    assert result["batches"]==1
                    if policy!="base":
                        layout=result["layout"]
                        signature=tuple(layout[k] for k in ("rows","pages","first_rows","other_pages","types"))
                        if reference is None: reference=signature
                        assert signature==reference,(signature,reference)
                    read=m.run("tune",rep,"base","scan",path,*facts,origin=policy)
                    assert read["hash"]==result["hash"]
print(f"verified {m.k} operations",flush=True)
