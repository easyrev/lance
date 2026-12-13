#!/usr/bin/env python3
"""Same-file direct FileReader comparison for nested fixed-size-list parents."""
from pathlib import Path
from matrix import digest
import argparse, json, subprocess
p=argparse.ArgumentParser()
p.add_argument("--tag",default="nested")
p.add_argument("--dims",default="3,5")
p.add_argument("--formats",default="2.2,2.3")
p.add_argument("--policies",default="base,read,read-safe")
p.add_argument("--batch",default="131072,4096")
p.add_argument("--starts",default="0,3")
a=p.parse_args()
root=Path("logs/nested")
names=a.policies.split(",")
shas={v:digest(f"bin/nested-{v}") for v in names}
assert len(set(shas.values()))==len(shas)
for v,h in shas.items():assert h==(root/(v+".sha256")).read_text().split()[0]
with (root/(a.tag+".jsonl")).open("x") as out:
    for ver in a.formats.split(","):
        for d in map(int,a.dims.split(",")):
            n=330000//d
            path=Path("tmp",f"{a.tag}-{ver}-{d}.lance").resolve()
            assert not path.exists()
            args=[str(path),ver,str(d),str(n)]
            subprocess.run(["bin/nested-base","write",*args],timeout=100,check=True)
            h=digest(path)
            for batch in map(int,a.batch.split(",")):
                for start in map(int,a.starts.split(",")):
                    for v in names:
                        log=root/f"{a.tag}-{ver}-{d}-{v}-{batch}-{start}.log"
                        pr=subprocess.run([f"bin/nested-{v}","read",*args,str(batch),str(start)],
                                          timeout=120,capture_output=True,text=True)
                        log.write_text(pr.stderr+pr.stdout)
                        ok=pr.returncode==0 and f"NESTED verified rows={n-start}" in pr.stdout
                        info=dict(version=ver,d=d,n=n,batch=batch,start=start,reader=v,file_sha=h,sha=shas[v],
                                  rc=pr.returncode,ok=ok,log=log.name)
                        print(json.dumps(info),file=out,flush=True)
                        print(ver,d,batch,start,v,pr.returncode,ok,flush=True)
                        if v!="read":assert ok,(info,pr.stderr[-450:])
            assert digest(path)==h
