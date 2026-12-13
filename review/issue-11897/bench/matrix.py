#!/usr/bin/env python3
"""Run one optimized probe process per operation. Only synthetic datasets."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import random
import subprocess
import sys
import tempfile
import time

MIB = 1 << 20
BASE = "4b90340970d88fe350d812c5fc41d05cad321a51"

def cgroup_snapshot():
    if not Path("/proc/self/cgroup").exists():
        return {}
    label = next((r[3:] for r in Path("/proc/self/cgroup").read_text().splitlines()
                  if r.startswith("0::")), None)
    if not label:
        return {}
    root = Path("/sys/fs/cgroup") / label.lstrip("/")
    data = {}
    for key in ["memory.current", "memory.max", "memory.swap.max", "memory.peak", "memory.events", "memory.stat"]:
        if (root / key).exists():
            text = (root / key).read_text().strip()
            if key in ("memory.events", "memory.stat"):
                fields = dict(x.split() for x in text.splitlines())
                data[key] = {k:int(v) for k,v in fields.items() if key != "memory.stat" or k in ("file","anon","shmem","kernel","pgmajfault","file_dirty")}
            else:
                data[key] = int(text) if text.isdigit() else text
    return data

def limited():
    budget = int(sys.argv[2])
    before = cgroup_snapshot()
    if before.get("memory.max") != budget << 30 or before.get("memory.swap.max") != 0:
        raise RuntimeError(f"cgroup did not enforce {budget} GiB and no swap")
    r = subprocess.run(sys.argv[3:], stdout=subprocess.PIPE, text=True)
    after = cgroup_snapshot()
    if r.returncode:
        print(json.dumps(dict(failed=r.returncode,cgroup=after)),file=sys.stderr)
        sys.exit(1)
    row = json.loads(r.stdout.strip().splitlines()[-1])
    row.update(cgroup=after, limit_gib=budget)
    assert not (after["memory.events"]["oom_kill"] or after["memory.events"]["oom"])
    print(json.dumps(row))

def swap_stats():
    if Path("/proc/vmstat").is_file():
        return {k:int(v) for k,v in (line.split() for line in Path("/proc/vmstat").read_text().splitlines())
                if k in ("pswpin","pswpout")}
    return {}

def digest(path):
    h=hashlib.sha256()
    with open(path,"rb") as file:
        for buf in iter(lambda:file.read(MIB),b""):
            h.update(buf)
    return h.hexdigest()

class Matrix:
    def __init__(self,args):
        self.args=args
        self.bin_dir=Path(args.bin).resolve()
        self.dir=Path(args.work).resolve()
        self.dir.mkdir(parents=True,exist_ok=True)
        self.dest=Path(args.out)
        self.dest.parent.mkdir(parents=True,exist_ok=True)
        self.out=self.dest.open("x")
        self.rng=random.Random(args.seed)
        self.hashes={}
        self.binary={}
        self.k=0

    def run(self, tag, rep, variant, op, path, ver, shape, rows, width, extra, *, page=32, group=0, batch=4, block=64, budget=0, limit=0, origin=None):
        binary=self.bin_dir/variant
        if variant not in self.binary:
            self.binary[variant]=digest(binary)
        env=dict(PAGE_MIB=str(page),GROUP_MIB=str(group),BATCH=str(batch),BLOCK_KIB=str(block),BUDGET_MIB=str(budget))
        cmd=[str(binary),op,str(path),ver,shape,str(rows),str(width),str(extra)]
        if limit:
            assert sys.platform=="linux"
            cmd=["sudo","-n","systemd-run","--quiet","--pipe","--wait","--collect",
                 "--uid="+str(os.getuid()),"--gid="+str(os.getgid()),"-p","MemoryMax="+str(limit)+"G",
                 "-p","MemorySwapMax=0","-p","OOMPolicy=continue","-p","RuntimeMaxSec=420",
                 *["--setenv="+key+"="+value for key,value in env.items()],
                 sys.executable,str(Path(__file__).resolve()),"limited",str(limit),*cmd]
        t=time.time()
        swap=swap_stats()
        self.k+=1
        meta=dict(step=self.k,tag=tag,rep=rep,variant=variant,origin=origin or variant,
                  base=BASE,seed=self.args.seed,sha256=self.binary[variant],started=t,block_kib=block)
        r=subprocess.run(cmd,env={**os.environ,**env},capture_output=True,text=True,timeout=480)
        if r.returncode:
            err=dict(**meta,op=op,format=ver,shape=shape,n=rows,width=width,extra=extra,
                     error=r.returncode,stderr=r.stderr[-4000:],stdout=r.stdout[-800:])
            print(json.dumps(err),file=self.out,flush=True)
            print(json.dumps(err),file=sys.stderr,flush=True)
            raise RuntimeError(f"failed step {self.k}")
        row=json.loads(r.stdout.strip().splitlines()[-1])
        stop=swap_stats()
        row.update(**meta, wall_s=time.time()-t, swap={k:stop[k]-swap[k] for k in stop})
        if r.stderr.strip():
            with self.dest.with_suffix(".stderr").open("a") as err:
                print(self.k,r.stderr[-2000:],file=err)
        print(json.dumps(row,separators=(",",":")),file=self.out,flush=True)
        assert row["mode"]==op and row["format"]==ver and row["n"]==rows
        key=(shape,rows,width)
        if op in ("write","scan","limited","series"):
            assert self.hashes.setdefault(key,row["hash"])==row["hash"],("different values",key,row["hash"])
        if budget:
            assert row["read_budget"]["final"] == row["read_budget"]["waiters"] == 0, row
        layout=row["layout"]
        assert layout["rows"]==rows
        if extra and shape in ("list","large","mixed","tail","single") and width*2>32768:
            assert layout["other_pages"]==[1]*extra,("unexpected narrow page count",layout)
        if op!="write" and row["input_bytes"] and block:
            assert row["read_iops"]>0 and row["read_bytes"]>0,("unexpected empty I/O stats",row)
        if row["swap"].get("pswpout",0)>0:
            raise RuntimeError("saw system swap-out")
        print(f"{self.k:04d} {tag} {rep} {ver} {shape} n={rows}+{extra} {origin or variant}/{variant} {op} {layout['pages']}p {row['peak_rss']/MIB:.1f}MiB {row['elapsed_s']:.4f}s io={row.get('read_iops',0)}/{row.get('read_bytes',0)}",flush=True)
        return row

    def shuffle(self,items):
        items=list(items)
        self.rng.shuffle(items)
        return items

    def paired(self,tag,ver,shape="list",rows=1000,width=400000,extra=0,*,reps=None,
               variants=("base","write"),page=32,batch=4,limit=0,more=(),read_reps=0,extra_scan=True,block=64):
        args=(ver,shape,rows,width,extra)
        opt=dict(page=page,batch=batch,limit=limit,block=block)
        count=self.args.reps if reps is None else reps
        for rep in range(0,count+1):
            with tempfile.TemporaryDirectory(dir=self.dir,prefix="wide_") as tmp:
                paths={}
                for variant in self.shuffle(variants):
                    path=Path(tmp)/variant
                    paths[variant]=path
                    program="base" if variant=="group" else variant
                    write=self.run(tag,rep,program,"write",path,*args,group=page if variant=="group" else 0,origin=variant,**opt)
                    if tag in ("main","pilot","protect","size","configs","cgroup","stress","check") and shape in ("list","large") and width*2>32768 and write["input_bytes"]>page*MIB:
                        if variant=="write":
                            assert write["layout"]["pages"]>1
                        elif variant=="base":
                            assert write["layout"]["pages"]==1
                for variant in self.shuffle(variants):
                    path=paths[variant]
                    # The stock reader verifies every new layout. Compare both binaries only on old files.
                    readers=["base"]
                    if variant=="base" and extra_scan:
                        readers+=["read"]
                    for program in self.shuffle(readers):
                        self.run(tag,rep,program,"scan",path,*args,origin=variant,**opt)
                if rep==0:
                    for option in more:
                        mode,options=option if isinstance(option,tuple) else (option,{})
                        jobs=[("base",v) for v in variants if v!="group"]
                        if "base" in variants and extra_scan: jobs.append(("read","base"))
                        if "write" in variants and mode in ("sparse","limited","series") and extra_scan: jobs.append(("read","write"))
                        for program,v in self.shuffle(jobs):
                            self.run(tag,rep,program,mode,paths[v],*args,origin=v,**{**opt,**options})
                    if read_reps and "base" in variants:
                        for rr in range(1,read_reps+1):
                            for program in self.shuffle(["base","read"]):
                                self.run(tag+"-same-file",rr,program,"scan",paths["base"],*args,origin="base",**opt)
                            # Repeat first batch, point reads and sparse takes on fixed files.
                            for op in ("first","take","sparse"):
                                for program,src in self.shuffle([("base","base"),("read","base"),("base","write")]):
                                    self.run(tag+"-query",rr,program,op,paths[src],*args,origin=src,**opt)

    def execute(self):
        mode=self.args.suite
        for ver in self.args.formats.split(","):
            if mode=="smoke":
                self.paired(mode,ver,rows=128,extra=1,reps=0,variants=("base",),extra_scan=False,
                            more=("take","sparse","series","range","limited","first",("scan",dict(budget=256))))
            elif mode=="base":
                for kind in ["list","mixed"]:
                    self.paired("base",ver,shape=kind,reps=0,variants=("base","group"),extra_scan=False,more=("sparse","first"))
            elif mode=="writing":
                for shape in ("list","mixed"):
                    self.paired("writing",ver,shape,extra=1,reps=0,extra_scan=False,more=("sparse","series"))
            elif mode=="pilot":
                for kind in ["list","mixed"]:
                    self.paired(mode,ver,kind,rows=320 if kind=="list" else 1000,extra=1,reps=0,
                                more=("take","sparse","range","first","limited","series",("scan",dict(budget=256))))
            elif mode=="main":
                for shape in ("list","mixed"):
                    self.paired(mode,ver,shape,variants=("base","group","write"),more=("sparse","take","first","limited"),read_reps=self.args.reps)
            elif mode=="size":
                for n in (320,1250):
                    self.paired(mode,ver,rows=n,extra=1,more=("sparse","first","series"))
            elif mode=="bounded":
                for shape in ("list","mixed"):
                    self.paired(mode,ver,shape,extra=1,more=("sparse","first","take","series"))
            elif mode=="protect":
                for shape,n,w,b in (("list",1000,400000,4),("large",320,400000,4),("list",262144,128,4096),
                                    ("binary",320,400000,4),("fsl",320,400000,4)):
                    self.paired(mode,ver,shape,n,w,1,batch=b,more=("sparse","take","series"))
            elif mode=="check":
                for kind,n,w,e in [("list",13,50000,1),("list",257,399997,20),("empty",257,100,1),
                                   ("tail",121,400000,1),("single",121,400000,1),("mixed",1000,400000,1)]:
                    self.paired(mode,ver,kind,n,w,e,reps=0,
                               more=("sparse","range","first","series",("scan",dict(budget=128)),
                                     ("scan",dict(block=0)),("scan",dict(batch=1)),("scan",dict(batch=64))))
            elif mode=="configs":
                for page in [16,64]:
                    self.paired(mode,ver,page=page,more=("take","range"))
            elif mode=="cgroup":
                for cap in [8,16]:
                    self.paired(mode,ver,limit=cap,extra=1,more=("sparse","first",("scan",dict(budget=512))))
            elif mode=="stress":
                self.paired(mode,ver,rows=5000,extra=1,more=("take","sparse","first","limited"))
            elif mode=="tight16":
                self.paired(mode,ver,rows=5000,extra=1,variants=("write",),limit=16,more=("sparse","first"))
            elif mode=="tight":
                self.paired(mode,ver,rows=5000,extra=1,variants=("write",),limit=8,more=("sparse","first"))
            else:
                raise ValueError(mode)
        print(f"verified {self.k} operations",flush=True)

if __name__=="__main__":
    if sys.argv[1]=="limited":
        limited()
    else:
        p=argparse.ArgumentParser()
        p.add_argument("suite")
        p.add_argument("--bin",required=True)
        p.add_argument("--work",required=True)
        p.add_argument("--out",required=True)
        p.add_argument("--reps",type=int,default=5)
        p.add_argument("--seed",type=int,default=11897)
        p.add_argument("--formats",default="2.2,2.3")
        Matrix(p.parse_args()).execute()

