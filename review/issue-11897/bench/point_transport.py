#!/usr/bin/env python3
"""Build a Dataset::take client with a transparent or timed object store test double.
Run from the pinned, detached stock checkout. Only writes the new Rust example.
"""
import sys
from pathlib import Path
root=Path(__file__).resolve().parent
s=(root/"wide_probe.rs").read_text()
w=(root/"wire.rs").read_text()
# Reuse the pre-existing forwarding methods from the checkout's own test wrapper.
u=Path("rust/lance/src/dataset/tests/dataset_zone_map_seed_reuse.rs").read_text()
wrapper=u[u.index("#[derive(Debug)]\nstruct SlowReads {"):u.index("/// Seeds are harvested a bounded number")].strip()
assert wrapper.count("self.watch.enter()")==2
wrapper=wrapper.replace("let _read = self.watch.enter().await;\n        self.target.get_opts(location, options).await",'''
        let start=self.watch.epoch.elapsed().as_micros() as u64;
        let head=options.head;
        let result=self.target.get_opts(location, options).await?;
        if !head && self.watch.armed.load(Relaxed) {
            let range=result.range.clone();
            assert!(range.end>range.start);
            if self.watch.slow {
                self.watch.link.transfer(range.end-range.start).await;
            }
            let stop=self.watch.epoch.elapsed().as_micros() as u64;
            self.watch.ranges.lock().unwrap().push((location.as_ref().ends_with(".lance"),range.start,range.end,start,stop));
        }
        Ok(result)''')
wrapper=wrapper.replace("let _read = self.watch.enter().await;",'assert!(!self.watch.armed.load(Relaxed),"unexpected multi-range path");')
assert "self.watch.enter()" not in wrapper
link=w[w.index("const LATENCY:"):w.index("#[derive(Debug)]\nstruct SlowReader")]
client='''
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use tokio::sync::{mpsc,oneshot};
#[derive(Debug)]
struct ReadWatch {
    epoch: Instant,
    armed: AtomicBool,
    slow: bool,
    link: Arc<Link>,
    ranges: std::sync::Mutex<Vec<(bool,u64,u64,u64,u64)>>,
}
'''
def change(old,new):
    global s
    assert s.count(old)==1,old
    s=s.replace(old,new)
change('let a: Vec<String> = env::args().collect();','''let a: Vec<String> = env::args().collect();
    if a[1]=="calibrate" {calibrate().await;return;}''')
change('let mut builder = DatasetBuilder::from_uri(uri).with_session(Arc::new(sess));','''
        let watch=Arc::new(ReadWatch{epoch:Instant::now(),armed:AtomicBool::new(false),
            slow:setting("SLOW",0)==1,link:Link::new(),ranges:Default::default()});
        let options=lance_io::object_store::ObjectStoreParams{
            object_store_wrapper:Some(Arc::new(SlowReadsWrapper(watch.clone()))),
            ..Default::default()
        };
        let mut builder = DatasetBuilder::from_uri(uri).with_store_params(options).with_session(Arc::new(sess));''')
change('row["peak_open"] = json!(peak());','''row["peak_open"] = json!(peak());
        watch.link.reset();
        watch.armed.store(true,Relaxed);''')
change('let stats = store.io_stats_incremental();','''watch.armed.store(false,Relaxed);
        let stats = store.io_stats_incremental();
        let observed=watch.ranges.lock().unwrap().clone();
        row["slow"]=json!(watch.slow);
        row["transfers"]=json!(observed);
        row["max_active"]=json!(watch.link.max_active.load(Relaxed));
        row["modeled_bytes"]=json!(watch.link.bytes.load(Relaxed));
        row["modeled_calls"]=json!(watch.link.calls.load(Relaxed));''')
change('json!({"file_bytes":meta.file_size_bytes,','''let offsets:Vec<_>=col.page_infos.iter().map(|p| {
        p.buffer_offsets_and_sizes.iter().map(|&(x,y)|[x,y]).collect::<Vec<_>>()
    }).collect();
    json!({"buffers":offsets, "file_bytes":meta.file_size_bytes,''')
Path(sys.argv[1]).write_text(s+"\n"+client+"\n"+link+"\n"+wrapper+"\n")
