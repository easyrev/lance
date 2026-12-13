#!/usr/bin/env python3
"""Audit the supplemental stock Dataset::take runs and classify object-store byte ranges.
A class describes overlap with the file's large or ancillary page buffers, not disk IOPS.
"""
import argparse, csv, hashlib, itertools, json, re
from collections import Counter,defaultdict
from pathlib import Path
from summarize import BASE,stats,write_csv

p=argparse.ArgumentParser()
p.add_argument("folder",type=Path,help="folder containing {pilot,point}.{log,jsonl}")
p.add_argument("mac",type=Path)
p.add_argument("--out",type=Path,required=True)
p.add_argument("--pilot",action="store_true")
a=p.parse_args()
root=a.folder
src=Path(__file__).resolve().parent
def digest(f):
    return hashlib.sha256(f.read_bytes()).hexdigest()
def union_size(spans):
    total=end=0
    for low,high in sorted(spans):
        assert high>low>=0
        total+=max(0,high-max(end,low))
        end=max(end,high)
    return total
def intersect(span,buf):
    off,size=buf
    lo,hi=span
    return min(off+size,hi)>max(lo,off)
def classify(x):
    layout=x["layout"]
    spans=[]
    kinds=Counter()
    marked=set()
    matches=Counter()
    by_page=layout["buffers"]
    assert len(by_page)==layout["pages"]
    for isfile,lo,hi,start,end in x["transfers"]:
        assert isfile and 0<=lo<hi<=layout["file_bytes"] and 0<=start<=end
        if x["slow"]:assert end-start>=48500
        span=lo,hi
        spans.append(span)
        touches=[]
        page_indices=[]
        for j,page in enumerate(by_page):
            assert page and all(u>=0 and n>=0 and u+n<=layout["file_bytes"] for u,n in page)
            largest=max(page,key=lambda b:b[1])
            if x["format"]=="2.2" and x["shape"]=="list":
                assert "MiniBlock" in layout["types"] and len(page)==3 and largest==page[1]
            for bid,buf in enumerate(page):
                if intersect(span,buf):
                    touches.append(buf==largest)
                    marked.add(j)
                    page_indices.append(bid)
        matches[tuple(page_indices)]+=1
        if not touches:kinds["outside"]+=1
        elif all(touches):kinds["largest_only"]+=1
        elif any(touches):kinds["both"]+=1
        else:kinds["other_only"]+=1
    if x["format"]=="2.2" and x["shape"]=="list":
        assert matches[(1,)]==(19 if x["mode"]=="sparse" else 20)
        assert matches[()]==1
        assert set(matches)<= {(),(0,),(1,),(2,),(2,0)}
    transferred=sum(hi-lo for lo,hi in spans)
    uniq=union_size(spans)
    assert len(spans)==x["read_iops"] and transferred==x["read_bytes"],(x["step"],len(spans),x["read_iops"],transferred,x["read_bytes"])
    assert x["modeled_calls"]==(len(spans) if x["slow"] else 0)
    assert x["modeled_bytes"]==(transferred if x["slow"] else 0)
    assert (x["max_active"]>0)==x["slow"]
    return dict(only0=matches[(0,)],only2=matches[(2,)],adjacent20=matches[(2,0)],covered_pages=len(marked),unique_bytes=uniq,repeated_bytes=transferred-uniq,
                **{key:kinds[key] for key in ("largest_only","other_only","both","outside")})

desired={(r["shape"],r["mode"]):r["blake3"] for r in csv.DictReader((a.mac/"reference.csv").open())
         if (r["n"],r["width"])==("1000","400000")}
hashes={v:(a.mac/"logs"/(v+".sha256")).read_text().split()[0] for v in ("base","write")}
hashes["point"]=(root/"point.sha256").read_text().split()[0]
assert len(set(hashes.values()))==3
for f in ["sources.sha256","pilot-inputs.sha256"]+([] if a.pilot else ["point-inputs.sha256"]):
    for line in (root/f).read_text().splitlines():
        sha,name=line.split()
        assert digest(src/name)==sha,(sha,name)
build=(root/"driver.log").read_text() if (root/"driver.log").exists() else ""
if not a.pilot:
    assert BASE in build and "rustc 1.98.1" in build
    assert "c760afc24631d45996169b4bd530382c76da6fcb8e3f12e1236c8ad672d9a660  Cargo.lock" in build
    assert digest(root/"point_transport.rs")+"  rust/lance/examples/point_transport.rs" in build
    assert "Finished" in (root/"build.log").read_text()
groups=defaultdict(list)
for name,reps in [("pilot",1)]+([] if a.pilot else [("point",6)]):
    log=(root/(name+".log")).read_text()
    lines=(root/(name+".jsonl")).read_text().splitlines()
    assert log.splitlines()[-1]==f"verified {len(lines)} operations"
    assert json.loads(log.splitlines()[0][7:])==hashes
    calibration=re.findall(r"CALIBRATE (\d+) (\d+) ([\d.]+) ([\d.]+)",log)
    assert [int(k) for k,*_ in calibration]==[1,8,32]
    for k,sz,want,got in calibration:
        assert float(want)=={1:.25,8:.25,32:.562}[int(k)]
        assert int(sz)==20_000_000 and .98*float(want)<=float(got)<=1.1*float(want)
    snapshots=[(root/f"{name}-{z}.txt").read_text() for z in ["before","after"]]
    swap=[int(re.search(r"Swapouts:\s+(\d+)",s)[1]) for s in snapshots]
    if name=="point":assert swap[0]==swap[1]
    assert snapshots[0].splitlines()[0]<snapshots[1].splitlines()[0]
    fixtures={}
    cases=list(itertools.product(("2.2","2.3"),("list","mixed"),("base","write")))
    need=set(itertools.product(cases,("take","sparse"),("stock","plain","slow"),range(reps)))
    assert len(lines)==8+len(need)
    for step,s in enumerate(lines,1):
        x=json.loads(s)
        ver,shape,writer=ident=x["format"],x["shape"],x["writer"]
        op,rep,profile=x["mode"],x["rep"],x["transport"]
        assert x["base"]==BASE and x["step"]==step
        assert x["sha256"]==hashes[x["program"]]
        assert x["hash"]==desired[shape,"full" if op=="write" else "take"]
        assert (x["n"],x["width"],x["extra"],x["page_mib"])==(1000,400000,0,32)
        assert re.fullmatch("[a-f0-9]{64}",x["file_sha256"])
        lay=dict(x["layout"])
        lay.pop("buffers",None)
        if op=="write":
            assert ident not in fixtures and x["program"]==writer and rep==0
            assert x["batches"]==1 and profile=="generate"
            fixtures[ident]=(lay,x["file_sha256"])
            continue
        need.remove((ident,op,profile,rep))
        assert fixtures[ident]==(lay,x["file_sha256"]) and x["store_block"]==65536
        assert len(x["details"])==x["steps"]==(20 if op=="take" else 1)
        assert 0<x["first_s"]<=x["elapsed_s"]
        assert (x["program"]=="base")== (profile=="stock")
        assert sum(d[1] for d in x["details"])==x["read_iops"]
        assert sum(d[2] for d in x["details"])==x["read_bytes"]
        item=dict(elapsed_ms=x["elapsed_s"]*1000,take_ms=sum(d[3] for d in x["details"])/1000,
                  read_iops=x["read_iops"],read_bytes=x["read_bytes"],pages=lay["pages"])
        if profile!="stock":
            assert x["slow"]==(profile=="slow")
            item.update(classify(x),max_active=x["max_active"])
        if rep>0:
            groups[ver,shape,op,profile,writer].append(item)
    assert not need and sorted(fixtures)==sorted(cases)
    print(name,len(lines),"operations, verified all values and byte ranges, system swap-outs",swap)
if not a.pilot:
    output=[]
    assert len(groups)==48
    for (ver,shape,op,profile,writer),points in sorted(groups.items()):
        assert len(points)==5
        r=dict(format=ver,shape=shape,mode=op,transport=profile,writer=writer,reps=5)
        for metric in points[0]:
            r.update({metric+"_"+key:value for key,value in stats([x[metric] for x in points]).items()})
        output.append(r)
    write_csv(a.out,output)
    print("point comparisons",len(output))
