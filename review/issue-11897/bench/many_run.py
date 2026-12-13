#!/usr/bin/env python3
"""Three wide list columns plus one Int32 id. Compare writers and validate all values."""
import argparse, json, random, subprocess, tempfile
from pathlib import Path
from matrix import digest,swap_stats

p = argparse.ArgumentParser()
p.add_argument("--tag",default="cross")
p.add_argument("--seeds",default="11,439,7821")
p.add_argument("--formats",default="2.2,2.3")
p.add_argument("--reps",type=int,default=5)
p.add_argument("--writers",default="base,write-fast")
p.add_argument("--readers",default="base,read-safe")
a = p.parse_args()
writers=a.writers.split(",")
readers=a.readers.split(",")
root=Path("logs/many")
sha={k:digest("bin/many-"+k) for k in sorted(set(writers+readers))}
for k,h in sha.items():
    assert h==(root/(k+".sha256")).read_text().split()[0]
assert len(sha)==len(set(sha.values()))
rng=random.Random(11897)
step=0

def run(program,op,batch,queue):
    global step
    step+=1
    argv=["bin/many-"+program,op,str(path),v,str(seed),str(batch),queue]
    swap=swap_stats()
    res=subprocess.run(argv,timeout=120,capture_output=True,text=True)
    text=res.stdout
    if res.stderr.strip() or res.returncode:
        print("step",step,argv,res.stderr[-1000:],flush=True)
    res.check_returncode()
    assert swap==swap_stats()
    def group(name):
        (s,)=(s[len(name)+1:] for s in text.splitlines() if s.startswith(name+" "))
        return s
    pages=json.loads(group("PAGES"))
    buffers=json.loads(group("BUFFERS"))
    assert len(pages)==4 and pages[1]==1
    if writer=="base":
        assert pages[0]==pages[2]==1 and min(buffers[0],buffers[2])>64*2**20
    else:
        assert min(pages[0],pages[2],pages[3])>1
    event=dict(step=step,format=v,seed=seed,rep=rep,writer=writer,program=program,mode=op,
               batch=batch,queue=queue,sha256=sha[program],pages=pages,buffers=buffers)
    if op=="write":
        elapsed,rss=group("WRITE").split()
        event.update(elapsed_s=float(elapsed),peak_rss=int(rss),file_size=path.stat().st_size)
        assert float(elapsed)>0 and int(rss)>0
    else:
        n=1007 if op=="scan" else sum(hi-lo for lo,hi in [(1,187),(188,313),(367,702),(731,902),(922,1000),(1004,1007)])
        assert int(group("CHECKED"))==n,(n,text)
        event.update(checked=n)
    print(json.dumps(event),file=out,flush=True)
    print(step,v,seed,rep,writer,program,op,batch,queue,pages,event.get("checked",event.get("elapsed_s")),flush=True)
    return event

with (root/(a.tag+".jsonl")).open("x") as out:
    for v in a.formats.split(","):
        for seed in map(int,a.seeds.split(",")):
            for rep in range(a.reps+1):
                order=writers[:]
                rng.shuffle(order)
                for writer in order:
                    with tempfile.TemporaryDirectory(dir="tmp",prefix="many-") as d:
                        path=(Path(d)/"input.lance").resolve()
                        w=run(writer,"write",3,"standard")
                        jobs=[("base","scan",7,"standard")]
                        if rep==0:
                            jobs.extend((r,op,batch,q) for r in readers
                                        for op,batch,q in (("ranges",31,"standard"),("scan",8192,"lite"),
                                                           ("ranges",3,"lite"),("scan",7,"standard"))
                                        if not (op=="scan" and batch==7 and r=="base"))
                        rng.shuffle(jobs)
                        for args in jobs:
                            r=run(*args)
                            assert r["pages"]==w["pages"] and r["buffers"]==w["buffers"]
print("verified",step,"operations",flush=True)
