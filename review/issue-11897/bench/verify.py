#!/usr/bin/env python3
"""Read-only evidence check. All intermediate products are created in a temporary directory."""
import argparse, csv, hashlib, json, os, subprocess, sys, tempfile
from pathlib import Path
if not __debug__:
    raise SystemExit("Run Python without -O. The checks use assert.")
os.environ["PYTHONDONTWRITEBYTECODE"]="1"
sys.dont_write_bytecode=True
from summarize import audit

here=Path(__file__).resolve().parent
src=here.parent
parser=argparse.ArgumentParser()
parser.add_argument("--reference",type=Path,help="also recompute BLAKE3 with a locally built reference.rs")
parser.add_argument("--no-manifest",action="store_true",help="only when assembling a new evidence directory")
args=parser.parse_args()
def digest(path):
    h=hashlib.sha256()
    with path.open("rb") as f:
        for block in iter(lambda:f.read(1024**2),b""):h.update(block)
    return h.hexdigest()
def compare(a,b):
    assert a.is_file() and b.is_file(),(a,b)
    if a.suffix in (".csv",".md",".html"):
        assert a.read_text()==b.read_text(),str(b)
    elif a.suffix==".json":
        assert json.loads(a.read_text())==json.loads(b.read_text()),str(b)
    else:assert digest(a)==digest(b),str(b)
def run(script,*args):
    subprocess.run([sys.executable,"-B",str(here/script),*map(str,args)],check=True)
def expected(inventory,inputs):
    idx={}
    for r in csv.DictReader(inventory.open()):
        k=r["shape"],int(r["n"]),int(r["width"]),r["mode"]
        assert k not in idx
        idx[k]=[r["blake3"],int(r["matches"]),int(r["bytes"])]
    matches=0
    for f in inputs:
        for line in f.open():
            r=json.loads(line)
            op=r["mode"]
            selector={"first":f"head{r.get('first_rows',r['batch'])}","head4":"head4",
                      "range":"range","take":"take","sparse":"take"}.get(op,"full")
            val=idx[(r["shape"],r["n"],r["width"],selector)]
            assert r["hash"]==val[0],(f,r["step"])
            if selector=="full":assert r["input_bytes"]==val[2]
            val[1]-=1
            matches+=1
    assert all(v[1]==0 for v in idx.values())
    print(inventory.parent.name,"matches",matches,"against",len(idx),"recorded reference hashes")
if not args.no_manifest:
    names=set()
    for line in (src/"SHA256SUMS").read_text().splitlines():
        sha,n=line.split(None,1)
        assert not Path(n).is_absolute() and ".." not in Path(n).parts and n not in names,n
        f=src/n
        assert f.is_file() and not f.is_symlink() and digest(f)==sha,n
        names.add(n)
    assert "bench/verify.py" in names
    print("SHA256SUMS verified",len(names),"files")
with tempfile.TemporaryDirectory(prefix="lance-audit-") as scratch:
    tmp=Path(scratch)
    lin=src/"linux"
    mac=src/"mac"
    logs=lin/"logs"
    out=tmp/"linux"
    out.mkdir()
    def matrix(root,suffix="",dest=""):
        source=root/"results"/suffix
        inputs=sorted(source.glob("*.jsonl"))
        if root==lin and suffix=="leaf":
            interrupted=source/"stress.jsonl"
            assert interrupted.stat().st_size==0
            assert (logs/"time-stress.exit").read_text().strip()=="143"
            inputs.remove(interrupted)
        saved=root/dest
        target=tmp/root.name/dest
        audit(inputs,target,root/"logs"/suffix)
        for name in ("audit.json","summary.csv","comparisons.csv"):
            compare(target/name,saved/name)
        return inputs
    # Capture swap-out changes separately from swap-ins by unrelated applications.
    prior_time=""
    for tag in ("pilot","bounded","threshold","mixed-repeat"):
        quantities=[]
        for side in ("before","after"):
            snapshot=(mac/"logs"/(tag+"-"+side+".txt")).read_text().splitlines()
            assert snapshot[0]>=prior_time
            prior_time=snapshot[0]
            quantities.append(int(next(s for s in snapshot if s.startswith("Swapouts:")).split()[1].strip(".")))
        assert quantities[0]==quantities[1],(tag,quantities)
    m=matrix(mac)
    a=matrix(lin,"leaf")
    d=matrix(lin,"leaf/defaults","summaries/defaults")
    before=matrix(lin,"adaptive","summaries/adaptive")
    before_d=matrix(lin,"defaults","summaries/pre-leaf/defaults")
    previous_mac=src/"diagnostics/mac-pre-leaf"
    pm=matrix(previous_mac)
    expected(previous_mac/"reference.csv",pm)
    expected(lin/"summaries/pre-leaf/reference.csv",before+before_d)
    matrix(lin,"grouped","summaries/grouped")
    matrix(lin,"","summaries/root")
    # Reading a truncated summary cannot excuse a missing configuration.
    def counts(folder, expected):
        actual={path.name:sum(1 for _ in path.open()) for path in folder.glob("*.jsonl")}
        assert actual==expected,(folder,actual,expected)
    counts(mac/"results",{"pilot.jsonl":116,"threshold.jsonl":240,"bounded.jsonl":176,"mixed-repeat.jsonl":52})
    counts(lin/"results/leaf/defaults",{"default.jsonl":440})
    counts(lin/"results/leaf",{
        "pilot.jsonl":116,"check.jsonl":372,"main-leaf.jsonl":444,"mixed-repeat.jsonl":52,"groups-320.jsonl":120,
        "size.jsonl":164,"protect.jsonl":410,"cgroup.jsonl":120,"stress.jsonl":0})
    run("check_groups.py",lin,"--out",out/"short-groups.csv","--sizes",320)
    for folder in (mac,lin,lin/"summaries/defaults"):
        for row in csv.DictReader((folder/"summary.csv").open()):
            assert int(row["reps"])==(12 if row["tag"]=="mixed-repeat" else 3 if row["tag"] in ("budget","configs","cgroup","tight","tight16") else 5),row["tag"]
    for folder in (mac,lin):
        new=tmp/folder.name/"mixed-pairs.csv"
        run("check_repeat.py",folder,"--out",new)
        compare(new,folder/"mixed-pairs.csv")
    for f,paths in [(mac/"reference.csv",m),(lin/"reference.csv",a+d)]:
        expected(f,paths)
        if args.reference:
            new=tmp/(f.parent.name+"-reference.csv")
            run("reference.py","--reference",args.reference,"--out",new,*paths)
            compare(new,f)
    run("provenance.py",lin,"--hashes",lin/"sources.sha256","--ends",lin/"job-ends.txt","--out",out)
    prior=out/"summaries/pre-leaf"
    run("check_semantics.py",logs/"adaptive","--out",prior,"--adaptive")
    run("check_regressions.py",logs,"--out",prior)
    run("summarize_trace.py",logs/"adaptive","--out",prior/"trace.csv")
    run("check_extras.py",logs,"--out",prior,"--only","sim,layout")
    run("check_semantics.py",logs/"leaf","--out",out,"--leaf")
    run("check_regressions.py",logs/"leaf","--out",out,"--leaf")
    run("summarize_trace.py",logs/"leaf","--out",out/"trace.csv")
    # No completed FileReader transport measurements on the final reader.
    run("audit_ci.py",src,"--out",tmp/"tests")
    compare(tmp/"tests/ci.csv",src/"tests/ci.csv")
    run("check_scalar.py",src/"tests","--out",tmp/"tests/scalar.csv")
    compare(tmp/"tests/scalar.csv",src/"tests/scalar.csv")
    run("check_points.py",src/"tests/point",mac,"--out",tmp/"tests/point.csv")
    compare(tmp/"tests/point.csv",src/"tests/point.csv")
    run("check_depth.py",src/"tests","--out",tmp/"tests/list-depth.csv")
    compare(tmp/"tests/list-depth.csv",src/"tests/list-depth.csv")
    run("check_decoder_fault.py",src/"tests","--out",tmp/"tests/decode-fault.csv")
    compare(tmp/"tests/decode-fault.csv",src/"tests/decode-fault.csv")
    run("check_text.py",src/"tests","--out",tmp/"tests/text.csv")
    compare(tmp/"tests/text.csv",src/"tests/text.csv")
    run("check_text.py",src/"tests","--early","--out",tmp/"tests/text-early.csv")
    compare(tmp/"tests/text-early.csv",src/"tests/text-early.csv")
    for f in out.rglob("*"):
        if f.is_file():compare(f,lin/f.relative_to(out))
    run("tables.py",tmp)
    compare(tmp/"DETAILS.md",src/"DETAILS.md")
    if (src/"comparison.html").is_file():
        run("render.py",out/"summary.csv",tmp/"comparison.html")
        compare(tmp/"comparison.html",src/"comparison.html")
    print("Recomputed raw-data checks, summary tables and available chart agree.")
