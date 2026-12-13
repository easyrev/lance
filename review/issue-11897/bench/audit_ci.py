#!/usr/bin/env python3
"""Check raw CI and negative controls in a staged evidence directory. No cloud or Git access."""
from pathlib import Path
import argparse,hashlib,re,csv,json

p=argparse.ArgumentParser()
p.add_argument("root",type=Path)
p.add_argument("--out",type=Path,required=True)
a=p.parse_args()
root=a.root
logs=root/"linux/logs"
mac=root/"tests"
patches=root/"patches"
want={
    "base":"4b90340970d88fe350d812c5fc41d05cad321a51",
    "write-measured":"544e46338a758d5519986b9d576deaf72ceabb9f",
    "write":"4029fd944d3fc563ced8fca4ce21cbb9a8a389b7",
    "read-measured":"e2a95c05f932de7f104c295842b6fb76b3ec2248",
    "read":"1a63a89babcb178d523858ea71b5e990df3ea1d7",
}
for k,v in want.items():
    assert (patches/(k+".sha")).read_text().strip()==v
def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()
def summary(path,num_failed=0,expected=None):
    body=path.read_text()
    results=re.findall(r"Summary\s+\[.*?\] (\d+) tests run: (\d+) passed, (?:(\d+) failed, )?(\d+) skipped",body)
    assert len(results)==1,(path.name,len(results))
    total,ok,failed,skipped=[int(k or 0) for k in results[0]]
    assert total==ok+failed and failed==num_failed
    assert (expected is None or expected==(ok,skipped)),(path.name,expected,ok,skipped)
    return total,ok,failed,skipped
def proof(machine,config,path,version,num_failed=0,expected=None):
    total,ok,failed,skipped=summary(path,num_failed,expected)
    if config!="dataset integration":
        test_list=path.read_text()
        for needle in ("test_wide_list_partial_write_cannot_finish::case_2_cancellation","test_wide_list_streaming::case_1","wide_list_limits_parallelism"):
            assert (needle in test_list)==(config not in ("reader","reader before leaf guard")),(path,needle)
        for needle in ("test_miniblock_follow_up_with_full_io_buffer","test_miniblock_keeps_fixed_size_list_children_together","test_miniblock_loads_follow_demand","test_miniblock_boundary_does_not_pin_the_previous_load"):
            assert (needle in test_list)==(config not in ("writer measurement","write final")),(path,needle)
        assert ("test_miniblock_keeps_variable_width_leaves_together" in test_list)==(want["read"] in version),path
    rows.append(dict(system=machine,setting=config,version=version,tests=total,
                     passed=ok,failed=failed,skipped=skipped,log=str(path.relative_to(root))))
def stages(which):
    return "+".join(want[i] for i in which.split("+"))
for source,measured in [(root/"bench/inputs.sha256",False),(logs/"adaptive/inputs.sha256",True)]:
    for line in source.read_text().splitlines():
        sha,f=line.split()
        if measured and f in ("write.patch","read.patch"):
            f=f.replace(".patch","-measured.patch")
        path=(patches if f.endswith(".patch") else root/"bench")/f
        assert digest(path)==sha,(source,f)
assert (root/"bench/inputs.sha256").read_bytes()==(logs/"leaf/inputs.sha256").read_bytes()
for source in (logs/"leaf/scripts.sha256",logs/"leaf/defaults/inputs.sha256",root/"mac/logs/inputs.sha256"):
    for line in source.read_text().splitlines():
        sha,name=line.split()
        if name=="read-before.patch":
            path=root/"diagnostics/initial-reader/read-v1.patch"
        elif name.endswith(".patch"):
            path=patches/{"read-safe.patch":"read.patch","write-fast.patch":"write.patch"}.get(name,name)
        elif name=="wide_probe.rs" and source.parent.name=="defaults":
            path=root/"bench/default_generated.rs"
        else:
            path=root/"bench"/name
        assert digest(path)==sha,(source,name)
for kind in ("base","write"):
    for original,rerun in [(logs/"adaptive",logs/"leaf"),(logs/"defaults",logs/"leaf/defaults"),
                           (root/"diagnostics/mac-pre-leaf/logs",root/"mac/logs")]:
        assert (original/(kind+".sha256")).read_text().split()[0]==(rerun/(kind+".sha256")).read_text().split()[0]
        assert (original/"read.sha256").read_text().split()[0]!=(rerun/"read.sha256").read_text().split()[0]
assert len((patches/"cancellation-test.patch").read_text().split("diff --git "))==2
assert not any("writer_tests.rs" not in s for s in (patches/"cancellation-test.patch").read_text().splitlines() if s.startswith("diff --git "))
trees=json.loads((mac/"verified-mac-trees.json").read_text())
assert len(trees)==5
for src in trees:
    assert src["base"]==want["base"]
    assert all(want[k]==v for k,v in src["changes"].items())
    if src["tree"].endswith("/repo"):
        for name in ("wide_probe.rs","lengths.txt"):
            assert digest(root/"bench"/name)==src["files"]["rust/lance/examples/"+name]
for k in ("base","write","read"):
    assert len({(folder/(k+".sha256")).read_text().split()[0] for folder in (logs/"leaf",root/"mac/logs")})==2
negative=root/"diagnostics/negative"
assert "8 tests run: 0 passed, 8 failed" in (negative/"write-negative.log").read_text()
reader_failure=(negative/"read-negative.log").read_text()
assert "1 test run: 0 passed, 1 failed" in reader_failure
assert "left: 1" in reader_failure and "right: 3" in reader_failure
for name in ("write","read"):
    assert not any(line.startswith("-") and not line.startswith("---") for line in (negative/(name+"-negative.patch")).read_text().splitlines()), name
rows=[]
for machine,folder,counts in (("Mac",mac,(1210,10314,10329,0,3)),("Linux",logs,(1211,10367,10382,1,4))):
    w,r,b,ws,rs=counts
    proof(machine,"writer measurement",folder/("write-v7-suite.log" if machine=="Mac" else "grouped/ci/nextest-write.log"),want["write-measured"],0,(w,ws))
    proof(machine,"reader before leaf guard",folder/("read-v5-suite.log" if machine=="Mac" else "adaptive/ci/nextest-read.log"),want["read-measured"],0,(r,rs))
    before=folder/("both-suite.log" if machine=="Mac" else "combined/both-suite.log")
    bad=int(machine=="Linux")
    proof(machine,"pair before test repair",before,stages("write-measured+read-measured"),bad,(b-bad,rs))
    if bad:assert 'expected pending I/O, got Err(IO' in before.read_text()
    d=folder/"final"
    run=(d/"run.log").read_text()
    for k in ("write","read-measured"):
        assert digest(patches/(k+".patch")) in run,k
    for name,exp in (("write",(w,ws)),("both",(b,rs))):
        commit=stages("write" if name=="write" else "write+read-measured")
        proof(machine,"write final" if name=="write" else "pair before leaf guard",d/(name+"-suite.log"),commit,0,exp)
        stress=(d/(name+"-stress.log")).read_text()
        assert "128/128 stress run iterations: 128 passed" in stress
        assert len(re.findall(r"iteration \d+/128: 2 tests run: 2 passed",stress))==128
        assert not any(s in (d/(name+"-format.log")).read_text() for s in ("Diff in ","error:"))
        assert "Finished " in (d/(name+"-clippy.log")).read_text()
        assert "error:" not in (d/(name+"-clippy.log")).read_text()
    d=folder/"leaf"
    single=d/("nextest-read.log" if machine=="Mac" else "ci/nextest-read.log")
    proof(machine,"reader",single,want["read"],0,(r+1,rs))
    run=(d/"final/run.log").read_text()
    for k in ("write","read"):
        assert digest(patches/(k+".patch")) in run,k
    proof(machine,"pair final",d/"final/both-suite.log",stages("write+read"),0,(b+1,rs))
    stress=(d/"final/both-stress.log").read_text()
    assert "128/128 stress run iterations: 128 passed" in stress
    assert len(re.findall(r"iteration \d+/128: 2 tests run: 2 passed",stress))==128
    for prefix in (["","final/both-"] if machine=="Mac" else ["final/both-"]):
        assert not any(s in (d/(prefix+"format.log")).read_text() for s in ("Diff in ","error:"))
        lint=(d/(prefix+"clippy.log")).read_text()
        assert "Finished " in lint and "error:" not in lint
    primary=(folder/("leaf-run.log" if machine=="Mac" else "leaf-ci.job")).read_text()
    assert digest(patches/"read.patch") in primary,machine
for case,expected in (("1_failure",0),("2_cancellation",15)):
    count=0
    for i in range(1,65):
        text=(logs/"repro-race"/f"{case}-{i}.log").read_text()
        if "1 passed" in text:continue
        assert "1 failed" in text and "expected pending I/O" in text and "injected write failure" in text
        count+=1
    assert count==expected
assert "no tests to run" in (mac/"overlap/both-stress.log").read_text()
assert "Starting 0 tests" in (mac/"overlap/both-stress.log").read_text()
assert "E0435" in (root/"diagnostics/previous/tests/write-v6-suite.log").read_text()
proof("Mac","dataset integration",mac/"integration/nextest.log",stages("write-measured+read-measured"),0,(222,14896))
proof("Mac","dataset integration",mac/"leaf/dataset/nextest.log",stages("write+read"),0,(222,14896))
for k in ("write","read"):
    assert digest(patches/(k+".patch")) in (mac/"leaf/integration-run.log").read_text()
for name in ("test_cancelled_budgeted_reads_release","test_paused_scan_does_not_block_other_reads","scan_scheduler_deadlock "):
    assert name in (mac/"integration/nextest.log").read_text()
    assert name in (mac/"leaf/dataset/nextest.log").read_text()
for r in rows:
    print(r["system"],r["setting"],r["passed"],r["failed"],r["skipped"])
a.out.mkdir(exist_ok=True,parents=True)
with (a.out/"ci.csv").open("w",newline="") as stream:
    w=csv.DictWriter(stream,fieldnames=rows[0].keys())
    w.writeheader()
    w.writerows(rows)
