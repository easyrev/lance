#!/usr/bin/env python3
"""Sample three values per row under the same slow transport, not GCS or Dataset-level performance."""
import argparse, json, random, subprocess, sys
from pathlib import Path
from matrix import digest,swap_stats
p=argparse.ArgumentParser()
p.add_argument("--formats",default="2.2,2.3")
p.add_argument("--policies",default="base,read")
p.add_argument("--tag",default="sim")
p.add_argument("--reps",type=int,default=5)
p.add_argument("--rows",type=int,default=1000)
p.add_argument("--seed",type=int,default=11897)
p.add_argument("--prefix",default="trace")
p.add_argument("--modes",default="scan,first")
a=p.parse_args()
rng=random.Random(a.seed)
outdir=Path("logs/quick")
outdir.mkdir(parents=True,exist_ok=True)
policies=a.policies.split(",")
bins={v:"bin/quick-"+v for v in policies}
sha={v:digest(b) for v,b in bins.items()}
assert len(set(sha.values()))==len(bins)
def run(command):
    x=subprocess.run(command,capture_output=True,text=True,timeout=120)
    if x.returncode:
        print(command,x.stdout[-500:],x.stderr[-1500:],file=sys.stderr,flush=True)
        x.check_returncode()
    return x
with (outdir/(a.tag+".jsonl")).open("x") as out:
    for v,b in bins.items():
        assert (outdir/(v+".sha256")).read_text().split()[0]==sha[v]
        print(v,sha[v],run([b,"calibrate"]).stdout.strip(),flush=True)
    q=0
    for ver in a.formats.split(","):
        path=Path("tmp",f"{a.prefix}-{ver}-list.lance").resolve()
        h=digest(path)
        print(ver,h,path.name,flush=True)
        for rep in range(0,a.reps+1):
            for mode in a.modes.split(","):
                vs=policies[:]
                rng.shuffle(vs)
                for v in vs:
                    swap=swap_stats()
                    r=run([bins[v],mode,str(path),ver,"list",str(a.rows)])
                    assert not any(swap_stats()[k]!=x for k,x in swap.items())
                    msg,n,elapsed,first,rss,calls,nbytes,active,iop,values=r.stdout.strip().splitlines()[-1].split()
                    n=int(n)
                    assert msg=="SIM" and n==(4 if mode=="first" else a.rows)
                    assert int(values)==n*400000
                    assert f"TRACE sampled {n} {values}" in r.stderr
                    assert int(calls)>0 and int(nbytes)>=int(values)*2 and int(active)>0
                    q+=1
                    row=dict(step=q,tag=a.tag,rep=rep,seed=a.seed,variant=v,format=ver,mode=mode,rows=n,total=a.rows,
                             elapsed_s=float(elapsed),first_s=float(first),peak_rss=int(rss),read_iops=int(calls),
                             read_bytes=int(nbytes),active=int(active),max_iop=int(iop),sha256=sha[v],file_sha256=h)
                    print(json.dumps(row),file=out,flush=True)
                    print(q,ver,rep,mode,v,"ms",round(float(first)*1000),round(float(elapsed)*1000),"req",calls,"MB",round(int(nbytes)/1e6,2),"concurrency",active,flush=True)
    print(f"verified {q} operations",flush=True)
