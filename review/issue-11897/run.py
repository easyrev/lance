"""Run with python3 run.py /path/to/main-bin /path/to/branch-bin /tmp/fixture-dir. macOS."""
import csv
import hashlib
import os
from pathlib import Path
import re
import subprocess
import sys

root = Path(__file__).resolve().parent
main, branch, data = map(lambda p: Path(p).resolve(), sys.argv[1:])
data.mkdir(parents=True, exist_ok=True)
digests = root / "digests"
digests.mkdir(exist_ok=True)
env = dict(os.environ, LANCE_CPU_THREADS="4", LC_ALL="C")
cases = [(v, s) for v in ("2.1","2.2","2.3") for s in ("dense","nullable")]
cases.extend([("2.3","sparse"), ("2.3","forced")])
columns = "build,trial,version,shape,mode,layout,pages,data_bytes,rows,batches,read_bytes,read_iops,maxrss_bytes,row_hashes_sha256".split(",")
with (root / "measurements.csv").open("w") as log:
    writer = csv.writer(log)
    writer.writerow(columns)
    for ver, shape in cases:
        key = ver+"-"+shape
        expected = digests / (key+".source")
        subprocess.run([main,data,ver,shape,"write",expected],env=env,check=True)
        source = expected.read_bytes()
        assert len(source)==6400*8
        for mode in ["first","full"]:
            for trial in range(1, 2 if ver=="2.1" else 4):
                builds = [("main",main),("branch",branch)]
                for name,exe in builds if trial%2 else reversed(builds):
                    out=digests / f"{key}.{name}.{mode}"
                    res=subprocess.run(["/usr/bin/time","-l",exe,data,ver,shape,mode,out],env=env,capture_output=True,text=True)
                    if res.returncode:
                        raise RuntimeError(res.stderr)
                    rss = int(re.search(r"(\d+)\s+maximum resident set size",res.stderr)[1])
                    row=res.stdout.strip().split(",")
                    assert len(row)==10, res.stdout
                    count=int(row[6])
                    actual=out.read_bytes()
                    assert actual == source[:8*count], (key,name,mode,count)
                    assert (count==6400 if mode=="full" else 0<count<=64), (key,name,mode,count)
                    rec=[name,trial,*row,rss,hashlib.sha256(actual).hexdigest()]
                    writer.writerow(rec)
                    log.flush()
                    print(*rec[:-1],flush=True)
        for mode in ["first","full"]:
            assert (digests / f"{key}.main.{mode}").read_bytes()==(digests / f"{key}.branch.{mode}").read_bytes()
for shape in ("dense","nullable"):
    assert len({(digests/f"{v}-{shape}.source").read_bytes() for v in ("2.1","2.2","2.3")})==1
assert (digests/"2.3-sparse.source").read_bytes()==(digests/"2.3-nullable.source").read_bytes()
with (root / "matrix.log").open("w") as log:
    for ver in ("2.1","2.2","2.3"):
        for shape in ("f16","struct","nested","struct-outer","nested-outer"):
            subprocess.run([branch,data,ver,shape,"matrix","unused"],env=env,check=True,stdout=log)
