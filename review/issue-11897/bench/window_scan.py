#!/usr/bin/env python3
"""Vary the scanner I/O setting only. Full coverage and first consumer on one old equal-list file."""
import argparse, os, tempfile
from pathlib import Path
from matrix import Matrix

p=argparse.ArgumentParser()
p.add_argument("--reps",type=int,default=5)
p.add_argument("--bin",default="bin")
p.add_argument("--work",default="tmp")
p.add_argument("--out",default="results/windows.jsonl")
p.add_argument("--seed",type=int,default=11897)
p.add_argument("--formats",default="2.2,2.3")
p.add_argument("--choices",default="unset,0,8,32,64,128,256")
a=p.parse_args()
m=Matrix(a)
setting="LANCE_DEFAULT_IO_BUFFER_SIZE"
for var in (setting,"LANCE_IO_BUFFER_SIZE","LANCE_DEFAULT_BATCH_SIZE","LANCE_DEFAULT_FRAGMENT_READAHEAD","LANCE_DEFAULT_BATCH_READAHEAD"):
    assert var not in os.environ,var
    print("unset",var,flush=True)
for ver in a.formats.split(","):
    facts=(ver,"list",1000,400000,0)
    with tempfile.TemporaryDirectory(dir=m.dir,prefix="windows_") as d:
        path=Path(d)/"old"
        os.environ.pop(setting,None)
        old=m.run("windows-input",0,"base","write",path,*facts,batch=0)
        assert old["layout"]["pages"]==1
        for rep in range(a.reps+1):
            for mib in m.shuffle(a.choices.split(",")):
                if mib=="unset":os.environ.pop(setting,None)
                else:os.environ[setting]=str(int(mib)<<20)
                print("configuration",ver,rep,setting,os.environ.get(setting,"unset"),flush=True)
                for mode in m.shuffle(("first","scan")):
                    for reader in m.shuffle(("base","read")):
                        r=m.run("window-"+mib,rep,reader,mode,path,*facts,origin="base",batch=0)
                        assert r["layout"]==old["layout"]
                        assert 0<r["first_rows"]==r["row_counts"][0]
                        assert r["steps"]==len(r["row_counts"])
                        assert sum(r["row_counts"])==r["produced_rows"]
                        if mode=="first":assert r["steps"]==1
                        else:assert r["hash"]==old["hash"] and r["produced_rows"]==1000
print("verified",m.k,"operations",flush=True)
