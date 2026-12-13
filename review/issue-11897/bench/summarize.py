#!/usr/bin/env python3
"""Audit complete probe result files. This program never creates input datasets."""
import argparse, collections, csv, hashlib, json, statistics
from pathlib import Path

BASE="4b90340970d88fe350d812c5fc41d05cad321a51"
MIB=1024**2
KEYS=("tag","format","shape","n","width","extra","page_mib","batch","budget_mib","limit_gib","block_kib","mode")
SERIES=("origin","variant")
METS=("rss_mib","elapsed_ms","verify_ms","first_ms","first_rows","produced_rows","throughput_mib_s","file_bytes","page_max","pages","read_iops","read_bytes","cg_peak_mib","peak_reserved","overdrawn","take_p50_us","take_p95_us")
def value(r,k):
    if k=="rss_mib": return r["peak_rss"]/MIB
    if k=="elapsed_ms": return r["elapsed_s"]*1000
    if k=="first_ms" and "first_s" in r: return r["first_s"]*1000
    if k=="verify_ms" and "verify_s" in r: return r["verify_s"]*1000
    if k=="throughput_mib_s" and r["mode"] in ("write","scan","series","limited") and r["input_bytes"]>0:
        return r["input_bytes"]/r["elapsed_s"]/MIB
    if k=="cg_peak_mib" and "cgroup" in r:
        return r["cgroup"]["memory.peak"]/MIB
    if k in ("peak_reserved","overdrawn") and "read_budget" in r:
        return r["read_budget"]["peak" if k=="peak_reserved" else k]
    if k in ("take_p50_us","take_p95_us") and r["mode"]=="take":
        ts=[v[-1] for v in r["details"]]
        if k=="take_p50_us": return statistics.median(ts)
        return statistics.quantiles(ts,n=20,method="inclusive")[18]
    if k in ("first_rows","produced_rows"):return r.get(k)
    if k in r["layout"]:return r["layout"][k]
    return r.get(k)

def stats(x):
    if not x:return {}
    q=statistics.quantiles(x,n=4,method="inclusive") if len(x)>1 else x*3
    return dict(min=min(x),p25=q[0],median=statistics.median(x),p75=q[2],max=max(x))

def write_csv(dest,rows):
    with dest.open("w",newline="") as f:
        keys=list(dict.fromkeys(k for row in rows for k in row))
        writer=csv.DictWriter(f,keys)
        writer.writeheader()
        writer.writerows(rows)

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def audit(paths, output, logs=None):
    output.mkdir(exist_ok=True,parents=True)
    per_kind=collections.Counter()
    digest_by_shape={}
    binaries={}
    pairs=collections.defaultdict(lambda:collections.defaultdict(dict))
    files={}
    budget_checks=cgroups=reads=total=0
    for path in paths:
        rows=[json.loads(line) for line in path.read_text().splitlines() if line.strip()]
        assert rows,path
        if logs:
            log=logs/(path.stem+".log")
            assert log.read_text().splitlines()[-1]=="verified "+str(len(rows))+" operations",log
        files[path.name]=dict(n=len(rows),sha256=digest(path))
        for i,r in enumerate(rows,1):
            src=(path.name,i)
            assert r["step"]==i and r["base"]==BASE and "error" not in r,src
            assert r["layout"]["rows"]==r["n"],src
            assert r["layout"]["version"]=="V"+r["format"].replace(".","_"),src
            assert r["elapsed_s"]>0 and r["peak_rss"]>0,src
            assert r.get("swap",{}).get("pswpout",0)==0,src
            assert binaries.setdefault(r["variant"],r["sha256"])==r["sha256"],src
            if r["mode"]!="write":
                reads+=1
                if r["input_bytes"] and r["block_kib"]:
                    assert r["read_bytes"]>0 and r["read_iops"]>0,src
                if r["mode"]=="take":assert len(r["details"])==20,src
            if r["mode"] in ("write","scan","series","limited"):
                key=(r["shape"],r["n"],r["width"])
                assert digest_by_shape.setdefault(key,r["hash"])==r["hash"],src
            if r["budget_mib"]:
                budget_checks+=1
                assert r["read_budget"]["final"]==r["read_budget"]["waiters"]==0,src
            if "cgroup" in r:
                cg=r["cgroup"]
                cgroups+=1
                assert cg["memory.max"]==r["limit_gib"]<<30 and cg["memory.swap.max"]==0,src
                assert cg["memory.events"]["oom"]==cg["memory.events"]["oom_kill"]==0,src
            if r["extra"] and r["shape"] in ("list","large","mixed","tail","single") and r["width"]*2>32768:
                assert r["layout"]["other_pages"]==[1]*r["extra"],src
            if r["mode"]=="write" and r["origin"]=="write" and r["shape"] in ("list","large") and r["width"]*2>32768 and r["input_bytes"]>r["page_mib"]*MIB:
                assert r["layout"]["pages"]>1 and r["batches"]==1,src
            total+=1
            per_kind[r["tag"]]+=1
            trial=tuple(r.get(k,0) for k in KEYS)
            method=tuple(r[k] for k in SERIES)
            assert r["rep"] not in pairs[trial][method],(src,trial,method)
            pairs[trial][method][r["rep"]]=r
    if logs:
        for v,h in binaries.items():
            assert (logs/(v+".sha256")).read_text().split()[0]==h,v
    assert len(set(binaries.values()))==len(binaries)
    # Compare by replication number. Rep 0 validates compatibility and warms a run.
    # Retain non-repeated probes for auditing, never mix them into timing statistics.
    aggregates=[]
    comparisons=[]
    for key,methods in sorted(pairs.items()):
        basepair=methods.get(("base","base"))
        for m,index in sorted(methods.items()):
            if basepair and m!=("base","base"):
                assert set(index)==set(basepair),(key,m,index.keys(),basepair.keys())
                for rep,r in index.items():
                    b=basepair[rep]
                    if r["mode"]!="first":
                        assert r["hash"]==b["hash"], (key,m,rep,"values")
                    if m==("base","read"):
                        assert r["layout"]==b["layout"],(key,m,rep,"old layout")
                    if r["shape"] in ("fsl","binary") or (r["shape"]=="list" and r["width"]<=128):
                        assert r["layout"]==b["layout"],(key,m,rep,"control layout")
            ids=sorted(j for j in index if j>0)
            if not ids:continue
            info={**dict(zip(KEYS,key)),**dict(zip(SERIES,m)),"reps":len(ids)}
            summary=info.copy()
            relative=info.copy()
            for metric in METS:
                xs=[value(index[j],metric) for j in ids]
                if any(x is None for x in xs):continue
                summary.update({metric+"_"+k:y for k,y in stats(xs).items()})
                if basepair and m!=("base","base"):
                    bs=[value(basepair[j],metric) for j in ids]
                    if all(x is not None and x>0 for x in bs):
                        relative[metric+"_pct"]=100*(statistics.median(xs)/statistics.median(bs)-1)
                        changes=[100*(x/b-1) for x,b in zip(xs,bs)]
                        relative.update({metric+"_paired_pct_"+k:y for k,y in stats(changes).items()})
            aggregates.append(summary)
            if len(relative)>len(info):comparisons.append(relative)
    write_csv(output/"summary.csv",aggregates)
    write_csv(output/"comparisons.csv",comparisons)
    doc=dict(rows=total,reads=reads,writes=total-reads,budget_checks=budget_checks,
             cgroup_checks=cgroups,binaries=binaries,per_kind=dict(per_kind),files=files,
             full_hashes=[dict(shape=k[0],rows=k[1],width=k[2],hash=v) for k,v in sorted(digest_by_shape.items())])
    (output/"audit.json").write_text(json.dumps(doc,indent=2)+"\n")
    print(total,"operations",reads,"reads",budget_checks,"read budgets",cgroups,"cgroups")
    print("scenarios",len(aggregates),"paired comparisons",len(comparisons))
    return doc
if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("inputs",nargs="+",type=Path)
    p.add_argument("--logs",type=Path)
    p.add_argument("--out",type=Path,required=True)
    a=p.parse_args()
    audit(a.inputs,a.out,a.logs)

