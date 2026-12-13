#!/usr/bin/env python3
"""Generate a lower-overhead consumer of the same simulated Reader.

This run checks all offsets, nulls and lengths plus the first, middle and
last values of each non-empty row. The separate wire probes verify every
value in the same SHA-256-identified files.
"""
from pathlib import Path
import sys, subprocess
src=Path(__file__).resolve().parent
path=Path(sys.argv[1])
subprocess.run([sys.executable,str(src/"wire_probe.py"),str(path)],check=True)
s=path.read_text()
before="""                for (offset, v) in c.as_primitive::<Int16Type>().values().iter().enumerate() {
                    assert_eq!(*v, sample(offsets[actual] + offset));
                    pos += 1;
                }"""
after="""                let vals=c.as_primitive::<Int16Type>();
                assert_eq!(vals.null_count(),0);
                if !vals.is_empty(){
                    for q in [0, vals.len()/2, vals.len()-1] {
                        assert_eq!(vals.value(q),sample(offsets[actual]+q));
                    }
                }
                pos+=vals.len();"""
assert s.count(before)==1
assert s.count("TRACE verified")==1
path.write_text(s.replace(before,after).replace("TRACE verified","TRACE sampled"))
