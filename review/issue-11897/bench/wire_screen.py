#!/usr/bin/env python3
"""Exploratory stream groups, distinct from the final binary and formal statistics."""
import argparse,json,os,random,subprocess,sys
from pathlib import Path
from matrix import digest,swap_stats
p=argparse.ArgumentParser()
p.add_argument("--tag",default="follow")
p.add_argument("--formats",default="2.2")
p.add_argument("--policies",default="base,read,64,128,192,256")
p.add_argument("--reps",type=int,default=2)
a=p.parse_args()
policies=a.policies.split(",")
root=Path("logs/wire")
rng=random.Random(11897)
sha={}
for v in ("base","read","simvar"):
    f="bin/wire-"+v
    sha[v]=digest(f)
    assert (root/(v+".sha256")).read_text().split()[0]==sha[v]
    print(v,sha[v],subprocess.check_output([f,"calibrate"],text=True).strip(),flush=True)
with (root/(a.tag+".jsonl")).open("x") as out:
    count=0
    for ver in a.formats.split(","):
        data=Path("tmp",f"trace-{ver}-list.lance").resolve()
        h=digest(data)
        for rep in range(a.reps+1):
            rng.shuffle(policies)
            for policy in policies:
                v="simvar" if policy.isdecimal() else policy
                env=dict(os.environ)
                if v=="simvar":env["BENCH_FOLLOW_MIB"]=policy
                start=swap_stats()
                b="bin/wire-"+v
                result=subprocess.run([b,"scan",str(data),ver,"list","1000"],env=env,capture_output=True,text=True,timeout=120)
                assert not result.returncode,(v,result.stderr[-1200:])
                assert start==swap_stats()
                msg,n,elapsed,first,rss,calls,nbytes,active,iop,values=result.stdout.strip().splitlines()[-1].split()
                assert msg=="SIM" and int(n)==1000 and int(values)==400000000
                assert f"TRACE verified {n} {values}" in result.stderr
                count+=1
                row=dict(step=count,tag=a.tag,rep=rep,seed=11897,variant=v,policy=policy,format=ver,mode="scan",
                         rows=int(n),elapsed_s=float(elapsed),first_s=float(first),peak_rss=int(rss),
                         read_iops=int(calls),read_bytes=int(nbytes),active=int(active),max_iop=int(iop),
                         sha256=sha[v],file_sha256=h)
                print(json.dumps(row),file=out,flush=True)
                print(count,ver,rep,policy,round(float(elapsed),3),round(int(rss)/2**20,1),"MiB",calls,"requests",active,"active",flush=True)
print(f"verified {count} operations",flush=True)
