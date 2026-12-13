#!/usr/bin/env python3
"""Run a shared-session correctness check, deliberately separate from performance samples."""
from pathlib import Path
from types import SimpleNamespace
from matrix import Matrix, digest
import json,subprocess,tempfile,sys
tag=sys.argv[1] if len(sys.argv)>1 else "shared"
m=Matrix(SimpleNamespace(bin="bin",work="tmp",out="logs/"+tag+"-fixtures.jsonl",seed=11897))
with open("logs/"+tag+".jsonl","x") as out:
    for v in ("2.2","2.3"):
        with tempfile.TemporaryDirectory(dir=m.dir,prefix="shared_") as tmp:
            file=Path(tmp)/"old"
            n=320
            extra=1
            w=m.run(tag,0,"base","write",file,v,"list",n,400000,extra)
            assert w["layout"]["pages"]==1
            for cap,cancel in [(256,0),(2048,1),(256,3),(2048,4),(256,4),(8192,4),(8192,2)]:
                cmd=["bin/shared","shared",str(file),str(n),str(extra),str(cap),w["hash"],str(cancel)]
                try:
                    pr=subprocess.run(cmd,timeout=210,text=True,capture_output=True)
                except subprocess.TimeoutExpired:
                    print("TIMEOUT",v,cap,cancel,flush=True)
                    raise
                if pr.returncode!=0:
                    print(pr.stderr[-2400:],file=sys.stderr)
                    raise SystemExit(pr.returncode)
                if pr.stderr.strip(): print(pr.stderr[-1600:],file=sys.stderr,flush=True)
                assert "panicked" not in pr.stderr
                r=json.loads(pr.stdout.strip().splitlines()[-1])
                assert r["reserved"]==r["waiters"]==0
                assert r["shared"]==4 and r["limit_mib"]==cap
                for i,(job,rows,h) in enumerate(r["completed"]):
                    assert i==job
                    assert (1<=rows<=4 if i==cancel else rows==n)
                    if i!=cancel: assert h==w["hash"]
                r.update(format=v,sha=digest("bin/shared"),baseline_hash=w["hash"],extra=extra,n=n)
                print(json.dumps(r),file=out,flush=True)
                print(v,cap,cancel,"completed",sum(x[1]==n for x in r["completed"]),
                      "budget",r["budget_peak"],"waiting_us",r["waited_us"],
                      "at_end",r["immediate"],"rows",[k[1] for k in r["completed"]],flush=True)
