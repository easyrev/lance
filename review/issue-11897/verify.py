"""Validate saved measurements/digests and regenerate the report table."""
import csv
from collections import defaultdict
from hashlib import sha256
from pathlib import Path
from statistics import median

root = Path(__file__).resolve().parent
group = defaultdict(list)
sources = defaultdict(set)
with (root/"measurements.csv").open() as f:
    for row in csv.DictReader(f):
        ver, shape, build, mode = (row[k] for k in ("version","shape","build","mode"))
        key = f"{ver}-{shape}"
        expected = (root / "digests" / f"{key}.source").read_bytes()
        actual = (root / "digests" / f"{key}.{build}.{mode}").read_bytes()
        assert len(expected) == 6400*8 and len(actual) == int(row["rows"])*8
        assert actual == (expected if mode=="full" else expected[:len(actual)])
        assert sha256(actual).hexdigest()==row["row_hashes_sha256"]
        sources[shape=="dense"].add(expected)
        group[ver,shape,build,mode].append(row)
assert all(len(s)==1 for s in sources.values())
assert len(group)==32 and sum(map(len,group.values()))==80
assert len((root/"matrix.log").read_text().splitlines())==30
assert all(line.endswith(",OK") for line in (root/"matrix.log").read_text().splitlines())
print("| Version and fixture | Layout | Pages | First rows | First bytes | First reads | Full bytes | Full reads | Full peak RSS (MiB) |")
print("|---|---|---:|---:|---:|---:|---:|---:|---:|")
for ver,shape in dict.fromkeys((k[0],k[1]) for k in group):
    def pair(mode,col):
        a,b = (group[ver,shape,build,mode] for build in ("main","branch"))
        assert len(a)==len(b)==(1 if ver=="2.1" else 3)
        assert len({x["row_hashes_sha256"] for x in a+b})==1
        def render(records):
            values=[int(x[col]) for x in records]
            if col=="maxrss_bytes": return f"{median(values)/2**20:.1f}"
            return "–".join(f"{v:,}" for v in sorted({min(values),max(values)}))
        return f"{render(a)} → {render(b)}"
    r=group[ver,shape,"branch","first"][0]
    print("|", " | ".join([ver+" "+shape,r["layout"],r["pages"],r["rows"],pair("first","read_bytes"),pair("first","read_iops"),pair("full","read_bytes"),pair("full","read_iops"),pair("full","maxrss_bytes")]),"|")
