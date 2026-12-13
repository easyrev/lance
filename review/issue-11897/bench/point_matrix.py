#!/usr/bin/env python3
"""Compare the original Dataset::take on two layouts, with/without a simulated transfer.
File generation, data hashes, calibration and metadata inspection are outside timings.
"""
import argparse, hashlib, json, os, random, subprocess, sys, tempfile
from pathlib import Path
from matrix import digest, swap_stats, BASE

p=argparse.ArgumentParser()
p.add_argument("--writers",type=Path, required=True,help="directory containing bin/{base,write} and logs/<variant>.sha256")
p.add_argument("--pilot",action="store_true")
a=p.parse_args()
a.writers=a.writers.resolve()
rng=random.Random(11897)
files={role:(a.writers/"bin"/role) for role in ("base","write")}
files["point"]=Path("bin/point").resolve()
hashes={k:digest(v) for k,v in files.items()}
assert len(set(hashes.values()))==3
for k,value in hashes.items():
    file=(Path(".") if k=="point" else a.writers)/"logs"/(k+".sha256")
    assert file.read_text().split()[0]==value,k
print("inputs",json.dumps(hashes),flush=True)
print(subprocess.check_output([files["point"],"calibrate"],text=True).strip(),flush=True)
tag="pilot" if a.pilot else "point"
cases=[("2.2","list"),("2.2","mixed"),("2.3","list"),("2.3","mixed")]
idx=0
def go(program,op,src,path,transport,rep):
    global idx
    idx+=1
    before=swap_stats()
    env={**os.environ,"SLOW":"1" if transport=="slow" else "0","PAGE_MIB":"32","GROUP_MIB":"0",
         "BATCH":"4","BLOCK_KIB":"64","BUDGET_MIB":"0"}
    proc=subprocess.run([files[program],op,path,ver,shape,"1000","400000","0"],
                        capture_output=True,text=True,timeout=100,env=env)
    if proc.returncode:
        print("failed",program,ver,shape,src,op,proc.stderr[-1900:],file=sys.stderr)
        proc.check_returncode()
    data=json.loads(proc.stdout.splitlines()[-1])
    after=swap_stats()
    assert after==before,(before,after)
    if op=="write":
        pathfile,=list((path/"data").glob("*.lance"))
        hashes_by_file[src]=digest(pathfile)
    data.update(step=idx,base=BASE,rep=rep,writer=src,program=program,transport=transport,
                sha256=hashes[program],file_sha256=hashes_by_file[src])
    print(json.dumps(data,separators=(",",":")),file=out,flush=True)
    print(idx,ver,shape,src,transport,op,rep,round(1000*data["elapsed_s"],2),
          data.get("read_iops"),len(data.get("transfers",[])),data.get("read_bytes"),
          sum(z[2]-z[1] for z in data.get("transfers",[])),flush=True)
    assert data["mode"]==op and data["shape"]==shape and data["format"]==ver
    layout=dict(data["layout"])
    layout.pop("buffers",None)
    if op=="write":
        assert data["batches"]==1
        layouts[src]=layout
    else:
        assert hashes_by_type.setdefault(op,data["hash"])==data["hash"]
        assert layout==layouts[src]
        assert data["steps"]==(1 if op=="sparse" else 20)
        if program=="point":
            assert len(data["transfers"])>0
            if transport=="slow":
                assert data["modeled_calls"]==len(data["transfers"]) and data["max_active"]>0
                assert data["modeled_bytes"]==sum(z[2]-z[1] for z in data["transfers"])
        assert data["store_block"]==64*1024
    return data

with (Path("logs")/(tag+".jsonl")).open("x") as out:
    for ver,shape in cases:
        with tempfile.TemporaryDirectory(dir=".",prefix="probe_") as d:
            paths={k:Path(d).resolve()/k for k in ("base","write")}
            layouts={}
            hashes_by_file={}
            hashes_by_type={}
            for k,path in paths.items():
                go(k,"write",k,path,"generate",0)
            assert len(set(hashes_by_file.values()))==2
            for rep in range(1 if a.pilot else 6):
                jobs=[(op,k,transport) for op in ("sparse","take") for k in paths for transport in ("stock","plain","slow")]
                rng.shuffle(jobs)
                for op,k,transport in jobs:
                    go("base" if transport=="stock" else "point",op,k,paths[k],transport,rep)
            assert len(set(hashes_by_type.values()))==1
            for k,path in paths.items():
                pathfile,=list((path/"data").glob("*.lance"))
                assert digest(pathfile)==hashes_by_file[k]
print("verified",idx,"operations",flush=True)
