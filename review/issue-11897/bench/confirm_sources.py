#!/usr/bin/env python3
"""Check the actual isolated source trees against the pinned commits before retiring build caches."""
import argparse,hashlib,json,subprocess
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument("run",type=Path)
p.add_argument("patches",type=Path)
a=p.parse_args()
root=a.run.resolve()
def git(c,*args):
    return subprocess.check_output(["git","-C",str(c),*args])
def sha(x):
    return hashlib.sha256(x).hexdigest()
def lines(c,*args):
    return git(c,*args).decode().splitlines()
def commit(k):
    return (a.patches/(k+".sha")).read_text().strip()
base=commit("base")
results=[]
for name,changes in [
    ("mac-grouped/repo", ["write-measured"]),
    ("mac-safe/repo", ["read-measured"]),
    ("mac-leaf/repo", ["read"]),
    ("leaf-ci/single", ["read"]),
    ("leaf-ci/combine/both", ["read","write"]),
]:
    repo=root/name
    assert git(repo,"rev-parse","HEAD").decode().strip()==base
    tracked=set(lines(repo,"diff","--name-only","HEAD"))
    uncached=set(lines(repo,"ls-files","--others","--exclude-standard"))
    expected={}
    for k in changes:
        rev=commit(k)
        for filename in lines(repo,"diff","--name-only",base,rev):
            assert filename not in expected
            expected[filename]=sha(git(repo,"show",rev+":"+filename))
    if name.endswith("/repo"):
        for f in ("lengths.txt","wide_probe.rs"):
            expected["rust/lance/examples/"+f]=sha((root/"bench"/f).read_bytes())
    assert set(expected)==tracked|uncached,(name,set(expected)^(tracked|uncached))
    for filename,h in expected.items():
        assert sha((repo/filename).read_bytes())==h,(name,filename)
    assert sha((repo/"Cargo.lock").read_bytes())=="c760afc24631d45996169b4bd530382c76da6fcb8e3f12e1236c8ad672d9a660"
    results.append(dict(tree=name,base=base,changes={k:commit(k) for k in changes},files=expected))
print(json.dumps(results,indent=2,sort_keys=True))
