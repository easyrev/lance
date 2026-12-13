#!/usr/bin/env python3
"""Copy experiment sources to a NEW directory. Never access the cloud."""
import argparse,hashlib,shutil,sys
from pathlib import Path
BASE=Path(__file__).resolve().parent
ROOT=BASE.parent
p=argparse.ArgumentParser()
p.add_argument("destination",type=Path)
p.add_argument("--diagnostics",action="store_true",help="include the pressure reproducer and diagnostic programs")
p.add_argument("--history",action="store_true",help="start with the two superseded probes and replay the revision sequence")
args=p.parse_args()
files={}
for line in (BASE/"inputs.sha256").read_text().splitlines():
    want,name=line.split()
    f=(ROOT/"patches" if name.endswith(".patch") else BASE)/name
    assert hashlib.sha256(f.read_bytes()).hexdigest()==want,name
    files[name]=f
for name in ("recheck_mac.sh","check_leaf_mac.sh","check_dataset.sh","check_final.sh","window_scan.py","large_text.sh","large_text.rs","large_scalar.sh","large_scalar.rs","decoder_fault.sh","decoder_fault.rs","list_depth.rs","list_depth.sh","mixed_repeat.py","repeat_mac.sh","point_build.sh","point_transport.py","point_run.sh","point_matrix.py","wire.rs","check_points.py","threshold.py","default-build.sh","default_probe.py","defaults_run.py","budget_sweep.py","build-mac.sh","shared-build.sh","shared_check.rs","shared_run.py","jumbo-linux.sh",
             "check_both.sh","reference.rs","reference.py","layout_queries.py","summarize.py","summarize_trace.py","check_semantics.py","show.py","mac-trace.sh"):
    files[name]=BASE/name
if args.diagnostics or args.history:
    for src in sorted(BASE.iterdir()):
        if src.is_file() and src.name not in ("inputs.sha256","restore.sh","prepare_replay.py"):
            files[src.name]=src
    files["read-before.patch"]=ROOT/"diagnostics/initial-reader/read-v1.patch"
    old=ROOT/"diagnostics/previous"
    files["write-before.patch"]=old/"write.patch"
    files["read-fixed.patch"]=old/"read.patch"
    files["read-adapt.patch"]=old/"read-adapt.patch"
    files["simvar.patch"]=old/"simvar.patch"
    files["write-fast.patch"]=ROOT/"patches/write.patch"
    files["read-safe.patch"]=ROOT/"patches/read.patch"
    files["read-leaf.patch"]=ROOT/"patches/read-leaf.patch"
    files["cancellation-test.patch"]=ROOT/"patches/cancellation-test.patch"
    if args.history:
        files["read-stable.patch"]=files["read-safe.patch"]
        files["read-safe.patch"]=ROOT/"patches/read-measured.patch"
        files["write-stable.patch"]=files["write-fast.patch"]
        files["write-fast.patch"]=ROOT/"patches/write-measured.patch"
        files["write.patch"]=files["write-before.patch"]
        files["read.patch"]=files["read-fixed.patch"]
        print("Preparing the historical first-stage benchmarks, NOT the final patch pair.",file=sys.stderr)
assert all(f.is_file() for f in files.values())
args.destination.mkdir(mode=0o700,parents=True,exist_ok=False)
for name,src in files.items():
    shutil.copyfile(src,args.destination/name)
    print(name,hashlib.sha256(src.read_bytes()).hexdigest())
