// Diagnostic Reader for the two large-page experiments. No network access.
// Simulated bandwidth is shared fairly, with a separate per-request cap.
// Actual local reads, checks and OS timer granularity add overhead to the model.
use bytes::Bytes;
use futures::future::BoxFuture;
use lance_io::traits::Reader;
use std::{ops::Range, sync::atomic::{AtomicU64, Ordering::Relaxed}, time::{Instant, Duration}};
use tokio::sync::{mpsc,oneshot};

const LATENCY: Duration = Duration::from_millis(50);
const RATE: f64 = 100_000_000.;
const AGGREGATE: f64 = 1_250_000_000.;
type Ticket = (f64,oneshot::Sender<()>);

#[derive(Debug)]
struct Link {
    tx:mpsc::UnboundedSender<Ticket>,
    bytes:AtomicU64,
    calls:AtomicU64,
    max_active:Arc<AtomicU64>,
}
impl Link {
    fn new() -> Arc<Self> {
        let (tx, mut rx)=mpsc::unbounded_channel::<Ticket>();
        let max_active=Arc::new(AtomicU64::new(0));
        let peak=max_active.clone();
        tokio::spawn(async move {
            let mut pending:Vec<Ticket>=Vec::new();
            loop {
                if pending.is_empty() {
                    let Some(msg)=rx.recv().await else { break; };
                    pending.push(msg);
                }
                // Each arrival or completion changes the fair share. Apply
                // the previous service rate only to already-active transfers.
                peak.fetch_max(pending.len() as u64,Relaxed);
                let rate=RATE.min(AGGREGATE/pending.len() as f64);
                let secs=pending.iter().map(|t| t.0/rate).fold(f64::INFINITY,f64::min);
                let t=Instant::now();
                let msg=tokio::select! {
                    msg=rx.recv() => if msg.is_none() {break;} else {msg},
                    _=tokio::time::sleep(Duration::from_secs_f64(secs)) => None,
                };
                let sent=t.elapsed().as_secs_f64()*rate;
                let mut j=0;
                while j<pending.len(){
                    pending[j].0-=sent;
                    if pending[j].0<=0. || pending[j].1.is_closed() {
                        let (_,done)=pending.swap_remove(j);
                        let _=done.send(());
                    } else {j+=1;}
                }
                if let Some(req)=msg {pending.push(req);}
            }
        });
        Arc::new(Self{tx,bytes:0.into(),calls:0.into(),max_active})
    }
    async fn transfer(&self,len:u64){
        self.bytes.fetch_add(len,Relaxed);
        self.calls.fetch_add(1,Relaxed);
        tokio::time::sleep(LATENCY).await;
        let (tx,rx)=oneshot::channel();
        self.tx.send((len as f64,tx)).unwrap();
        rx.await.unwrap();
    }
    fn reset(&self){
        self.calls.store(0,Relaxed);
        self.bytes.store(0,Relaxed);
        self.max_active.store(0,Relaxed);
    }
}
async fn calibrate(){
    for n in [1,8,32]{
        let link=Link::new();
        let t=Instant::now();
        let bytes=20_000_000;
        futures::future::join_all((0..n).map(|_|link.transfer(bytes))).await;
        let actual=t.elapsed().as_secs_f64();
        let expect=LATENCY.as_secs_f64()+(bytes as f64/RATE).max((n*bytes) as f64/AGGREGATE);
        println!("CALIBRATE {n} {bytes} {expect:.6} {actual:.6}");
        assert_eq!(link.calls.load(Relaxed),n);
        assert_eq!(link.max_active.load(Relaxed),n);
        assert!(actual>=expect*0.98 && actual<=expect*1.1);
    }
}
#[derive(Debug)]
struct SlowReader{raw:Arc<dyn Reader>,link:Arc<Link>}
impl lance_core::deepsize::DeepSizeOf for SlowReader {
   fn deep_size_of_children(&self,_:&mut lance_core::deepsize::Context)->usize{0}
}
impl Reader for SlowReader{
    fn path(&self)->&Path {self.raw.path()}
    fn block_size(&self)->usize {65536}
    fn io_parallelism(&self)->usize {64}
    fn size(&self)->BoxFuture<'_,object_store::Result<usize>>{
        Box::pin(async move {Ok(self.raw.size_u64().await? as usize)})
    }
    fn get_range(&self,range:Range<usize>)->BoxFuture<'static,object_store::Result<Bytes>>{
       self.get_range_u64(range.start as u64..range.end as u64)
    }
    fn get_range_u64(&self,range:Range<u64>)->BoxFuture<'static,object_store::Result<Bytes>>{
        let link=self.link.clone();
        let raw=self.raw.clone();
        Box::pin(async move{
            link.transfer(range.end-range.start).await;
            raw.get_range_u64(range).await
        })
    }
    fn get_all(&self)->BoxFuture<'_,object_store::Result<Bytes>>{
        panic!("unexpected full-object read")
    }
}
