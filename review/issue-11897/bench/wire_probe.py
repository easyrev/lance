#!/usr/bin/env python3
"""Generate a standalone, uninstrumented FileReader client with a simulated link."""
import sys
from pathlib import Path
root=Path(__file__).resolve().parent
s=(root/"trace_probe.rs").read_text()
def replace(a,b):
    global s
    assert s.count(a)==1,a
    s=s.replace(a,b)
replace("let store = Arc::new(ObjectStore::local());",'''if a[1]=="calibrate"{ calibrate().await;return; }
    let store=Arc::new(ObjectStore::local().with_io_parallelism(64).unwrap().with_block_size(65536));''')
replace("let reader = FileReader::try_open(",'''let link=Link::new();
        let file=scheduler.open_reader(Arc::new(SlowReader {raw:file.reader().clone(),link:link.clone()}));
        let reader = FileReader::try_open(''')
replace("let mut stream = reader",'''link.reset();
        let time=Instant::now();
        let mut first=0.;
        let mut stream = reader''')
replace("let lists = b.column(0)",'''if i==0 {first=time.elapsed().as_secs_f64();}
            let lists = b.column(0)''')
replace("drop(stream);",'''drop(stream);
        let elapsed=time.elapsed().as_secs_f64();
        println!("SIM {} {} {} {} {} {} {} {} {}",i,elapsed,first,peak(),link.calls.load(Relaxed),link.bytes.load(Relaxed),link.max_active.load(Relaxed),store.max_iop_size(),pos);''')
w=(root/"wide_probe.rs").read_text()
peak=w[w.index("fn peak()"):w.index("fn setting(")]
Path(sys.argv[1]).write_text(s+"\n"+peak+"\n"+(root/"wire.rs").read_text())
