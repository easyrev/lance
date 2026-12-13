#!/usr/bin/env python3
import json,os,subprocess,tempfile
from pathlib import Path
from types import SimpleNamespace
from matrix import Matrix,digest
m=Matrix(SimpleNamespace(bin="bin",work="tmp",out="logs/contention-fixtures.jsonl",seed=11897))
sha=digest("bin/contend")
with open("logs/contention.jsonl","x") as out:
    for ver in ("2.2","2.3"):
        with tempfile.TemporaryDirectory(dir=m.dir,prefix="contend_") as tmp:
            path=Path(tmp)/"fixture"
            n=320
            w=m.run("contention",0,"base","write",path,ver,"list",n,400000,1)
            assert w["layout"]["pages"]==1
            cap=2048
            cancel=1
            cmd=["sudo","-n","systemd-run","--quiet","--pipe","--wait","--collect",
                 "--uid="+str(os.getuid()),"--gid="+str(os.getgid()),"-p","MemoryMax=32G",
                 "-p","MemorySwapMax=0","-p","RuntimeMaxSec=360",
                 str(Path("bin/contend").resolve()),"shared",str(path),str(n),"1",str(cap),w["hash"],str(cancel)]
            p=subprocess.run(cmd,timeout=390,capture_output=True,text=True)
            if p.stderr.strip():print(p.stderr[-1400:],flush=True)
            assert p.returncode==0 and "panicked" not in p.stderr,p.returncode
            r=json.loads(p.stdout.strip().splitlines()[-1])
            assert r["shared"]==len(r["completed"])==24
            assert r["reserved"]==r["waiters"]==0
            for i,(job,rows,h) in enumerate(r["completed"]):
                assert job==i
                if i==cancel:assert 1<=rows<=4
                else: assert rows==n and h==w["hash"]
            r.update(format=ver,sha=sha,baseline_hash=w["hash"],extra=1,n=n,delay_ms=100)
            print(json.dumps(r),file=out,flush=True)
            print(ver,"24 scans, 23 complete, one cancelled, waited_us",r["waited_us"],
                  "peak_reserved",r["budget_peak"],"at_end",r["immediate"],flush=True)
