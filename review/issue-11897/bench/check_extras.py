#!/usr/bin/env python3
"""Validate and summarize independent FileReader experiments from raw JSONL."""
import argparse, itertools, json
from collections import Counter, defaultdict
from pathlib import Path
from summarize import stats, write_csv

p=argparse.ArgumentParser()
p.add_argument("logs",type=Path)
p.add_argument("--out",type=Path,required=True)
p.add_argument("--only",default="cross,sim,layout,follow,mixed")
p.add_argument("--follow-reps",type=int,default=2)
p.add_argument("--quick",action="store_true",help="compare a light consumer with files from the full-value probe")
p.add_argument("--many-reps",type=int,default=5)
args=p.parse_args()
args.out.mkdir(parents=True,exist_ok=True)
both=("2.2","2.3")
writers=("base","write-fast")
readers=("base","read-safe")

def rows(tag,folder):
    root=args.logs/folder
    data=[json.loads(s) for s in (root/(tag+".jsonl")).read_text().splitlines()]
    assert (root/(tag+".log")).read_text().splitlines()[-1]==f"verified {len(data)} operations"
    fixtures=args.logs/"fixtures.sha256"
    reference={}
    if folder in ("wire","quick"):
        checks=[]
        for line in (root/(tag+".log")).read_text().splitlines():
            if "CALIBRATE " not in line:continue
            n,size,want,got=line.split("CALIBRATE ")[-1].split()
            assert int(size)==20_000_000
            assert float(want)=={1:0.25,8:0.25,32:0.562}[int(n)]
            assert 0.98*float(want)<=float(got)<=1.1*float(want)
            checks.append(int(n))
        assert checks==[1,8,32]*len(set(r["variant"] for r in data)),(folder,tag,checks)
        if fixtures.exists():
            reference={Path(x.split()[1]).name:x.split()[0] for x in fixtures.read_text().splitlines()}
            assert len(reference)==8
    for i,x in enumerate(data,1):
        if reference:
            role="trace-new" if x.get("writer","base")=="write" else "trace"
            assert x["file_sha256"]==reference[f"{role}-{x['format']}-{x.get('shape','list')}.lance"],(tag,i)
        assert x["step"]==i
        name=x["program" if tag=="cross" else "variant"]
        assert x["sha256"]==(root/(name+".sha256")).read_text().split()[0]
    return data

def aggregate(groups,reps,fields):
    out=[]
    for key, ts in sorted(groups.items()):
        assert sorted(x["rep"] for x in ts)==list(range(1,reps+1)), key
        v=dict(key)
        v["reps"]=reps
        for field in fields:
            xs=[x[field] for x in ts]
            v.update({field+"_"+q:n for q,n in stats(xs).items()})
        out.append(v)
    return out

if "cross" in args.only.split(",") and not args.quick:
    groups=defaultdict(list)
    all_rows=rows("cross","many")
    expected=set(itertools.product(both,(11,439,7821),range(args.many_reps+1),writers))
    checks=defaultdict(set)
    layouts={}
    for x in all_rows:
        ident=tuple(x[k] for k in ("format","seed","rep","writer"))
        pages=x["pages"]
        assert len(pages)==4 and pages[1]==1
        if x["writer"]=="base":
            assert pages[0]==pages[2]==1 and min(x["buffers"][0],x["buffers"][2])>64*2**20
        else:
            assert min(pages[i] for i in (0,2,3))>1
        if x["mode"]=="write":
            expected.remove(ident)
            assert x["writer"]==x["program"]
            layouts[ident]=(pages,x["buffers"])
            if x["rep"]>0:
                key=tuple((k,x[k]) for k in ("format","seed","writer"))
                groups[key].append(x)
        else:
            assert layouts[ident]==(pages,x["buffers"])
            assert x["checked"]==(898 if x["mode"]=="ranges" else 1007)
            chk=tuple(x[k] for k in ("program","mode","batch","queue"))
            assert chk not in checks[ident]
            checks[ident].add(chk)
    assert not expected and set(checks)==set(layouts)
    for i,ch in checks.items():
        want={("base","scan",7,"standard")}
        if i[2]==0:
            want={(r,m,b,q) for r in readers for m,b,q in [
                ("scan",7,"standard"),("ranges",31,"standard"),("scan",8192,"lite"),("ranges",3,"lite")]}
        assert ch==want
    assert len(groups)==12
    result=aggregate(groups,args.many_reps,("peak_rss","elapsed_s","file_size"))
    write_csv(args.out/"many.csv",result)
    print("multi-column",len(all_rows),Counter(x["mode"] for x in all_rows))

for tag in ("sim","layout","follow","mixed"):
    if tag not in args.only.split(","):
        continue
    if args.quick and tag=="follow":
        continue
    folder="quick" if args.quick else "wire"
    records=rows(tag,folder)
    groups=defaultdict(list)
    ident={}
    reps=args.follow_reps if tag=="follow" else 5
    if tag=="sim":
        expected=set(itertools.product(both, ("list",), ("scan","first"), readers if args.quick else ("base","read","read-safe"), range(reps+1)))
    elif tag=="mixed":
        expected=set(itertools.product(both,("mixed",),("scan","first"),readers,range(reps+1)))
    elif tag=="layout":
        expected=set(itertools.product(both, ("list","mixed"), ("scan","first"), ("base","write"), range(reps+1)))
    else:
        expected=set(itertools.product(("2.2",), ("list",), ("scan",), ("base","read","64","128","192","256"), range(reps+1)))
    for x in records:
        layout=x.get("writer","base")
        source=(x["format"],x.get("shape","list"),layout)
        assert ident.setdefault(source,x["file_sha256"])==x["file_sha256"]
        assert x["rows"]==(4 if x["mode"]=="first" else 1000)
        assert 0<x["first_s"]<=x["elapsed_s"] and x["read_iops"]>=x["active"]>0
        variant=x.get("policy",x["variant"]) if tag!="layout" else layout
        key=(x["format"],x.get("shape","list"),x["mode"],variant)
        expected.remove(key+(x["rep"],))
        if x["rep"]:
            groups[tuple(zip(("format","shape","mode","policy"),key))].append(x)
    assert not expected,sorted(expected)[:2]
    result=aggregate(groups,reps,("peak_rss","elapsed_s","first_s","read_bytes","read_iops","active","max_iop"))
    if tag=="mixed":
        layouts={(d["format"],d["shape"],d["writer"]):d["file_sha256"] for d in rows("layout",folder)}
        assert all(layouts[k]==v for k,v in ident.items())
    if args.quick:
        full=rows(tag,"wire")
        def file_key(r):return (r["format"],r.get("shape","list"),r.get("writer","base"))
        assert {(file_key(r),r["file_sha256"]) for r in full}==set(ident.items())
    write_csv(args.out/(folder+"-"+tag+".csv"),result)
    print("simulated transport",tag,len(records),len(result),"series")
