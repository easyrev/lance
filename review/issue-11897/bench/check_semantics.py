#!/usr/bin/env python3
"""Check the correctness-only cancellation, byte-pressure and overflow runs."""
import argparse,csv,json
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument("logs",type=Path)
p.add_argument("--out",type=Path,required=True)
p.add_argument("--shared",default="shared2")
p.add_argument("--adaptive",action="store_true",help="check final Linux job records in parent log directory")
p.add_argument("--leaf",action="store_true",help="check the leaf-restricted Linux build under logs/leaf")
p.add_argument("--mac",action="store_true")
a=p.parse_args()
a.out.mkdir(exist_ok=True,parents=True)
def read(name):
    return (a.logs/name).read_text()
def csv_file(name,rows):
    with (a.out/name).open("w",newline="") as f:
        w=csv.DictWriter(f,fieldnames=rows[0].keys())
        w.writeheader()
        w.writerows(rows)
pressure=[]
for rep in (1,2):
    for v in ("v1","v2"):
        for queue in ("standard","lite"):
            for ver in ("2.2","2.3"):
                name=f"pressure/rep{rep}-{v}-{queue}-{ver}.log"
                t=read(name)
                assert "panicked" not in t and "PRESSURE " in t
                line,=[s for s in t.splitlines() if s.startswith("PRESSURE ")]
                x=dict(y.split("=") for y in line.split()[1:])
                assert int(x["limit"])==8*2**20 and x["queue"]==queue
                assert x["sentinel"]=="blocked" and x["resumed"]=="4"
                assert (x["stalled"],x["seen"])==(("true","40") if v=="v1" else ("false","96"))
                pressure.append(dict(rep=rep,revision=v,format=ver,**x))
csv_file("pressure.csv",pressure)
print("pressure",len(pressure),"cases")
if not a.mac:
    name = a.shared
    jobs=("../guard-lifecycle", "../guard-ci", "../guard-jumbo", "../guard-extra") if a.adaptive else ("pressure", name,"jumbo-opt")
    if a.leaf:
        jobs=("../leaf-primary","../leaf-ci","../leaf-clients","../leaf-jumbo")
        for control in (a.logs/"pressure").glob("rep*-v1-*.log"):
            assert control.read_bytes()==(a.logs.parent/"adaptive/pressure"/control.name).read_bytes()
        assert len(list((a.logs/"pressure").glob("rep*-v1-*.log")))==8
    for label in jobs:
        assert read(label+".exit").strip()=="0",label
        assert "panicked" not in read(label+".job"),label
    fixtures={f["format"]:f for f in map(json.loads,read(name+"-fixtures.jsonl").splitlines())}
    assert len(fixtures)==2
    for f in fixtures.values():
        assert f["variant"]=="base" and f["sha256"]==read("base.sha256").split()[0]
        assert f["layout"]["pages"]==1
    configs=[(256,0),(2048,1),(256,3),(2048,4),(256,4),(8192,4),(8192,2)]
    todo={(v,cap,c) for v in fixtures for cap,c in configs}
    cases=[]
    for r in map(json.loads,read(name+".jsonl").splitlines()):
        todo.remove((r["format"],r["limit_mib"],r["cancel_id"]))
        assert r["sha"]==read("shared.sha256").split()[0]
        assert r["baseline_hash"]==fixtures[r["format"]]["hash"]
        assert r["shared"]==len(r["completed"])==4
        assert r["reserved"]==r["waiters"]==0
        assert r["budget_peak"]>0
        for i,(job,n,h) in enumerate(r["completed"]):
            assert job==i
            if job==r["cancel_id"]:
                assert 0<n<=4
            else:
                assert n==r["n"]==320 and h==r["baseline_hash"]
        cases.append(dict(format=r["format"],limit_mib=r["limit_mib"],cancel_id=r["cancel_id"],
                 full_scans=sum(x[1]==320 for x in r["completed"]),rows=" ".join(str(x[1]) for x in r["completed"]),
                 peak=r["budget_peak"],overdraw=r["overdraw"],wait_us=r["waited_us"],
                 immediate_reserved=r["immediate"][0],immediate_waiters=r["immediate"][1],
                 final_reserved=r["reserved"],final_waiters=r["waiters"]))
    assert not todo,todo
    print("shared session",len(cases),"cases",sum(x["full_scans"] for x in cases),"full scans")
    csv_file("shared.csv",cases)
    for f in ("extra-fsl","opt-test_jumbo_list","opt-test_jumbo_string"):
        assert "test result: ok. 1 passed" in read("ci/"+f+".log")
    print("overflow and FSL",3,"tests")
