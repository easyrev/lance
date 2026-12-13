#!/usr/bin/env python3
"""Quick consumer, same unmodified FileReader binary, two writer layouts. Use after trace-run."""
import argparse, json, random, subprocess
from pathlib import Path
from matrix import digest,swap_stats

p=argparse.ArgumentParser()
p.add_argument("--root",type=Path,default=Path("adaptive"))
p.add_argument("--tag",default="layout")
p.add_argument("--formats",default="2.2,2.3")
p.add_argument("--shapes",default="list,mixed")
p.add_argument("--reps",type=int,default=5)
p.add_argument("--seed",type=int,default=11897)
a=p.parse_args()
rng=random.Random(a.seed)
root=Path("logs/quick")
program="bin/quick-base"
sha=digest(program)
assert (root/"base.sha256").read_text().split()[0]==sha
cal=subprocess.check_output([program,"calibrate"],text=True)
print(sha,cal.strip(),flush=True)
lengths=list(map(int,Path("lengths.txt").read_text().split()))
seq=0
with (root/(a.tag+".jsonl")).open("x") as out:
    for ver in a.formats.split(","):
        for shape in a.shapes.split(","):
            sources={}
            for writer,prefix in (("base","trace"),("write","trace-new")):
                path=(a.root/"tmp"/f"{prefix}-{ver}-{shape}.lance").resolve()
                sources[writer]=(path,digest(path))
            assert len(set(h for _,h in sources.values()))==2
            for rep in range(a.reps+1):
                for mode in ("scan","first"):
                    order=list(sources)
                    rng.shuffle(order)
                    for writer in order:
                        path,h=sources[writer]
                        argv=[program,mode,str(path),ver,shape,"1000"]
                        swap=swap_stats()
                        pr=subprocess.run(argv,capture_output=True,text=True,timeout=120)
                        assert swap==swap_stats()
                        if pr.returncode:
                            print(argv,pr.stderr[-600:],flush=True)
                        pr.check_returncode()
                        kind,n,t,first,rss,calls,nbytes,active,iop,values=pr.stdout.strip().splitlines()[-1].split()
                        n=int(n)
                        assert kind=="SIM" and n==(4 if mode=="first" else 1000)
                        assert int(values)==(400000*n if shape=="list" else sum(lengths[:n]))
                        assert f"TRACE sampled {n} {values}" in pr.stderr
                        assert 0<float(first)<=float(t) and min(int(rss),int(calls),int(active))>0
                        seq+=1
                        row=dict(step=seq,format=ver,shape=shape,variant="base",writer=writer,seed=a.seed,rep=rep,
                                 mode=mode,rows=n,values=int(values),elapsed_s=float(t),first_s=float(first),
                                 peak_rss=int(rss),read_iops=int(calls),read_bytes=int(nbytes),active=int(active),
                                 max_iop=int(iop),file_sha256=h,sha256=sha)
                        print(json.dumps(row),file=out,flush=True)
                        print(seq,ver,shape,rep,mode,writer,"ms",round(float(first)*1000),round(float(t)*1000),
                              "req",calls,"MB",round(int(nbytes)/1e6,2),"active",active,flush=True)
            for path,h in sources.values():assert h==digest(path)
print("verified",seq,"operations",flush=True)
