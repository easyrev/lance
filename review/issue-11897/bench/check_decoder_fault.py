#!/usr/bin/env python3
"""Validate the separate MiniBlock error-propagation tests plus a full re-read."""
import argparse, csv, hashlib, re
from pathlib import Path

p = argparse.ArgumentParser()
p.add_argument("tests", type=Path)
p.add_argument("--out", type=Path, required=True)
a = p.parse_args()
run = (a.tests / "decode-fault-run.log").read_text()
for name in ("decoder_fault.rs", "decoder_fault.sh"):
    assert hashlib.sha256(Path(__file__).with_name(name).read_bytes()).hexdigest() in run
assert "ab6398ae9a705566fd743e4ea4bb5886df240591dd4f591464fe3555c4f2a3e0" in run
assert run.count("c760afc24631d45996169b4bd530382c76da6fcb8e3f12e1236c8ad672d9a660  Cargo.lock")==2
for name,distinct in [("lance-file/src/reader.rs",1),
                      ("lance-encoding/src/encodings/logical/primitive/miniblock_decode.rs",2)]:
    hashes=re.findall(r"([0-9a-f]{64})  rust/"+re.escape(name),run)
    assert len(hashes)==2 and len(set(hashes))==distinct
rows=[]
for variant in ("base","read"):
    log=(a.tests/"decode-fault"/(variant+".log")).read_text()
    assert "3 tests run: 3 passed" in log and "panicked" not in log
    expected={"V2_1","V2_2","V2_3"}
    chunks=re.findall(r'FAULT_CHUNK (\d+)',log)
    assert chunks==["9000"]*3
    for line in log.splitlines():
        if not line.strip().startswith("DECODE_FAULT "):
            continue
        _,version,*metrics=line.split()
        expected.remove(version)
        size,before,errors,retried=map(int,metrics)
        assert size>64*1024**2 and retried==20*1024**2
        assert 0<before<retried and errors==1
        rows.append(dict(version=version,program=variant,page_bytes=size,chunk=9000,
                         delivered=before,errors=errors,rows_on_restart=retried))
    assert not expected
rows.sort(key=lambda r:(r["version"],r["program"]))
assert len(rows)==6
for x,y in zip(rows[::2],rows[1::2]):
    assert x["version"]==y["version"] and x["page_bytes"]==y["page_bytes"]
a.out.parent.mkdir(exist_ok=True,parents=True)
with a.out.open("w",newline="") as f:
    w=csv.DictWriter(f,fieldnames=rows[0].keys())
    w.writeheader()
    w.writerows(rows)
print("Injected decoding errors",len(rows),"prefix",sorted(set(r["delivered"] for r in rows)),
      "full re-reads",sum(r["rows_on_restart"] for r in rows))
