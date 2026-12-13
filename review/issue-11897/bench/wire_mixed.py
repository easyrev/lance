#!/usr/bin/env python3
"""Same old mixed fixture as the layout test. Alternate the baseline and final reader."""
import argparse,json,random,subprocess
from pathlib import Path
from matrix import digest,swap_stats

p=argparse.ArgumentParser()
p.add_argument("--root",type=Path,default=Path("adaptive"))
p.add_argument("--tag",default="mixed")
p.add_argument("--reps",type=int,default=5)
p.add_argument("--seed",type=int,default=11897)
p.add_argument("--light",action="store_true")
a=p.parse_args()
folder="quick" if a.light else "wire"
log=Path("logs")/folder
programs={k:f"bin/{folder}-{k}" for k in ("base","read-safe")}
shas={v:digest(path) for v,path in programs.items()}
assert len(set(shas.values()))==2
for v,b in programs.items():
    assert (log/(v+".sha256")).read_text().split()[0]==shas[v]
    print(v,shas[v],subprocess.check_output([b,"calibrate"],text=True).strip(),flush=True)
rng=random.Random(a.seed)
lengths=list(map(int,Path("lengths.txt").read_text().split()))
op="sampled" if a.light else "verified"
seq=0
with (log/(a.tag+".jsonl")).open("x") as out:
    for ver in ("2.2","2.3"):
        path=(a.root/"tmp"/f"trace-{ver}-mixed.lance").resolve()
        checksum=digest(path)
        print(ver,path.name,checksum,flush=True)
        for rep in range(a.reps+1):
            modes=["scan","first"]
            rng.shuffle(modes)
            for mode in modes:
                order=list(programs)
                rng.shuffle(order)
                for name in order:
                    argv=[programs[name],mode,str(path),ver,"mixed","1000"]
                    before=swap_stats()
                    r=subprocess.run(argv,capture_output=True,text=True,timeout=120)
                    if r.returncode:print(argv,r.stderr[-900:],flush=True)
                    r.check_returncode()
                    assert before==swap_stats()
                    kind,n,t,first,rss,calls,nbytes,active,iop,values=r.stdout.strip().splitlines()[-1].split()
                    n=int(n)
                    assert kind=="SIM" and n==(4 if mode=="first" else 1000)
                    assert int(values)==sum(lengths[:n])
                    assert f"TRACE {op} {n} {values}" in r.stderr
                    assert 0<float(first)<=float(t) and min(int(rss),int(calls),int(active))>0
                    seq+=1
                    row=dict(step=seq,format=ver,shape="mixed",variant=name,writer="base",seed=a.seed,rep=rep,
                             mode=mode,rows=n,values=int(values),elapsed_s=float(t),first_s=float(first),
                             peak_rss=int(rss),read_iops=int(calls),read_bytes=int(nbytes),active=int(active),
                             max_iop=int(iop),file_sha256=checksum,sha256=shas[name])
                    print(json.dumps(row),file=out,flush=True)
                    print(seq,ver,rep,mode,name,round(float(first)*1000),round(float(t)*1000),calls,active,flush=True)
        assert checksum==digest(path)
print("verified",seq,"operations",flush=True)
