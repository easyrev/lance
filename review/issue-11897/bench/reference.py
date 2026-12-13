#!/usr/bin/env python3
"""Recompute BLAKE3 for every verified wide_probe row, including first/take/range."""
import argparse, csv, json, subprocess
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument("--reference",type=Path,required=True)
p.add_argument("--out",type=Path,required=True)
p.add_argument("results",nargs="+",type=Path)
a=p.parse_args()
entries={}
for f in a.results:
    for i,s in enumerate(f.open(),1):
        x=json.loads(s)
        assert "error" not in x,(f,i)
        op=x["mode"]
        mode={"first":"head"+str(x.get("first_rows",x["batch"])),"head4":"head4","range":"range","sparse":"take","take":"take"}.get(op,"full")
        assert op in ("write","scan","series","limited","take","sparse","first","range","head4")
        key=(x["shape"],x["n"],x["width"],mode)
        entries.setdefault(key,[]).append((f.name,i,x["hash"],x["input_bytes"]))
src="".join(" ".join(map(str,k))+"\n" for k in sorted(entries))
result=subprocess.check_output([str(a.reference.resolve())],input=src,text=True)
summary=[]
for s in result.splitlines():
    shape,n,width,mode,amount,h=s.split()
    key=shape,int(n),int(width),mode
    runs=entries.pop(key)
    for f,i,actual,raw in runs:
        assert h==actual,(key,f,i,h,actual)
        if mode=="full":assert raw==int(amount)
    summary.append(dict(shape=shape,n=n,width=width,mode=mode,matches=len(runs),bytes=amount,blake3=h))
assert not entries
with a.out.open("w",newline="") as f:
    w=csv.DictWriter(f,fieldnames=summary[0])
    w.writeheader()
    w.writerows(summary)
print("BLAKE3",sum(x["matches"] for x in summary),"observations across",len(summary),"expected digests")
