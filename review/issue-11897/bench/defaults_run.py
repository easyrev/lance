#!/usr/bin/env python3
"""Compare unconfigured Dataset scans, consume-then-stop, and an explicit limit."""
import argparse,os,tempfile
from pathlib import Path
from matrix import Matrix

p=argparse.ArgumentParser()
p.add_argument("--reps",type=int,default=5)
p.add_argument("--bin",default="bin")
p.add_argument("--work",default="tmp")
p.add_argument("--out",default="results/default.jsonl")
p.add_argument("--seed",type=int,default=11897)
p.add_argument("--formats",default="2.2,2.3")
p.add_argument("--shapes",default="list,mixed")
p.add_argument("--blocks",default="64,0")
a=p.parse_args()
assert not any(k in os.environ for k in ("LANCE_DEFAULT_BATCH_SIZE","LANCE_IO_BUFFER_SIZE"))
m=Matrix(a)
for ver in a.formats.split(","):
    for shape in a.shapes.split(","):
        facts=(ver,shape,1000,400000,0)
        with tempfile.TemporaryDirectory(dir=m.dir,prefix="default_") as d:
            paths={v:Path(d)/v for v in ("base","write")}
            inputs={}
            for v in m.shuffle(paths):
                inputs[v]=m.run("default",0,v,"write",paths[v],*facts,batch=0)
            assert inputs["base"]["hash"]==inputs["write"]["hash"]
            for block in map(int,a.blocks.split(",")):
                for rep in range(a.reps+1):
                    for mode in m.shuffle(("scan","first","head4")):
                        for writer,reader in m.shuffle([("base","base"),("base","read"),("write","base")]):
                            r=m.run("default",rep,reader,mode,paths[writer],*facts,
                                    origin=writer,batch=0,block=block)
                            assert r["layout"]==inputs[writer]["layout"]
                            assert r["row_counts"] and len(r["row_counts"])==r["steps"]
                            assert r["first_rows"]==r["row_counts"][0]
                            assert sum(r["row_counts"])==r["produced_rows"]
                            if mode=="scan":
                                assert r["produced_rows"]==1000 and r["hash"]==inputs[writer]["hash"]
                            elif mode=="head4":
                                assert r["produced_rows"]==4
                            else:
                                assert len(r["row_counts"])==1 and 1<=r["produced_rows"]<=1000
print("verified",m.k,"operations",flush=True)
