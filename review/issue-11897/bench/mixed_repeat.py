#!/usr/bin/env python3
"""Balanced crossover for the 2.2 nullable wide-list writer, independent of the main runs."""
from argparse import Namespace
from collections import Counter
from pathlib import Path
from tempfile import TemporaryDirectory
from matrix import Matrix

args=Namespace(bin="bin",work="tmp",out="results/mixed-repeat.jsonl",seed=21589)
m=Matrix(args)
facts=("2.2","mixed",1000,400000,0)
orders=[("base","write"),("write","base")]
runs=m.shuffle(orders*6)
assert Counter(runs)==Counter({order:6 for order in orders})
for rep,seq in enumerate([orders[0]]+runs):
    with TemporaryDirectory(dir=m.dir,prefix="mixture_") as d:
        inputs={variant:Path(d)/variant for variant in seq}
        outputs={}
        for variant in seq:
            r=m.run("mixed-repeat",rep,variant,"write",inputs[variant],*facts,origin=variant)
            assert r["batches"]==1 and r["input_bytes"]==783_444_824
            outputs[variant]=r
        for variant in m.shuffle(seq):
            r=m.run("mixed-repeat",rep,"base","scan",inputs[variant],*facts,origin=variant)
            assert r["layout"]==outputs[variant]["layout"]
            assert r["hash"]==outputs[variant]["hash"]
assert m.k==52
print("verified",m.k,"operations",flush=True)
