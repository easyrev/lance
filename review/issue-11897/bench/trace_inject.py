"""For copies of the repo only. Instrumented binaries must never be timed as main results."""
from pathlib import Path
root=Path("rust/lance-encoding/src")
d=root/"encodings/logical/primitive"
lib=root/"lib.rs"
assert "mod life_trace" not in lib.read_text()
with lib.open("a") as f:
    f.write(r'''
pub(crate) mod life_trace {
    use bytes::Bytes;
    use std::sync::{Arc,atomic::{AtomicU64,Ordering::SeqCst}};
    static TASKS:AtomicU64=AtomicU64::new(0);
    static LEVELS:AtomicU64=AtomicU64::new(0);
    static LIVE:AtomicU64=AtomicU64::new(0);
    static NEXT:AtomicU64=AtomicU64::new(0);
    pub fn rss() -> u64 {
        let stat=std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        stat.lines().find_map(|l|l.strip_prefix("VmRSS:")).and_then(|l|l.split_whitespace().next()).and_then(|v|v.parse::<u64>().ok()).unwrap_or(0)*1024
    }
    pub struct Task(u64,u64);
    impl Task {
        pub fn new(start:u64,rows:u64,levels:u64)->Self{
            let n=TASKS.fetch_add(1,SeqCst)+1;
            let outstanding=LEVELS.fetch_add(levels,SeqCst)+levels;
            eprintln!("TRACE task {start} {rows} {levels} {n} {outstanding} {}",rss());
            Self(start,levels)
        }
    }
    impl Drop for Task {
        fn drop(&mut self){
            let n=TASKS.fetch_sub(1,SeqCst)-1;
            let outstanding=LEVELS.fetch_sub(self.1,SeqCst)-self.1;
            eprintln!("TRACE complete {} {n} {outstanding} {}",self.0,rss());
        }
    }
    struct Group(u64,u64);
    impl Drop for Group {
        fn drop(&mut self){
            let live=LIVE.fetch_sub(self.1,SeqCst)-self.1;
            eprintln!("TRACE release {} {} {live} {}",self.0,self.1,rss());
        }
    }
    struct View {bytes:Bytes,_owner:Arc<Group>}
    impl AsRef<[u8]> for View{fn as_ref(&self)->&[u8]{&self.bytes}}
    pub fn track(chunks:Vec<Bytes>,rows:u64)->Vec<Bytes>{
        let id=NEXT.fetch_add(1,SeqCst);
        let bytes=chunks.iter().map(|c|c.len() as u64).sum::<u64>();
        let live=LIVE.fetch_add(bytes,SeqCst)+bytes;
        eprintln!("TRACE load {id} {rows} {} {bytes} {live} {}",chunks.len(),rss());
        let owner=Arc::new(Group(id,bytes));
        chunks.into_iter().map(|bytes|Bytes::from_owner(View{bytes,_owner:owner.clone()})).collect()
    }
}
''')
def replace(p,k,v):
    s=p.read_text()
    assert s.count(k)==1,(p,k,s.count(k))
    p.write_text(s.replace(k,v))
enc=d/"structural_encoder.rs"
key="        let normalized = RepDefBuilder::normalize(repdefs);"
replace(enc,key,'''        eprintln!("TRACE flush {row_number} {num_rows} {num_values} {}",crate::life_trace::rss());
'''+key)
key="        let mut tasks = Vec::with_capacity(pages.len());"
replace(enc,key,'''        eprintln!("TRACE planned {row_number} {num_rows} {num_values} {} {}",pages.len(),crate::life_trace::rss());
'''+key)
replace(enc,"            tasks.push(Self::encode_page_async(page_encodings, ctx, page));",'''            let level_bytes=match &page.structure {
                PrimitivePageStructure::Dense{repdef,..} => {
                    repdef.repetition_levels.as_ref().map_or(0,|v|v.len())+
                    repdef.definition_levels.as_ref().map_or(0,|v|v.len())
                }
                PrimitivePageStructure::Sparse{..}=>0
            };
            let task=crate::life_trace::Task::new(page.row_number,page.num_rows,level_bytes as u64*2);
            let encode=Self::encode_page_async(page_encodings, ctx, page);
            tasks.push(async move {let _life=task;encode.await}.boxed());''')
replace(d/"miniblock_decode.rs","            let loaded_chunk_data = loaded_chunk_data.await?;",
        "            let loaded_chunk_data = crate::life_trace::track(loaded_chunk_data.await?,num_rows);")
p=Path("rust/lance-file/src/writer/structural.rs")
replace(p,"        let buffers = encoded_page.data;",'''        eprintln!("TRACE sink {} {} {}",encoded_page.row_number,encoded_page.num_rows,encoded_page.data.iter().map(|b|b.len()).sum::<usize>());
        let buffers = encoded_page.data;''')

# Track transient dense levels even when Planar later chooses sparse encoding.
key="""        context.build_with_miniblock_repdef_budget(
            bits_per_level.map(max_levels_for_bits),
            num_rows,
            num_values,
        )"""
replace(root/"repdef.rs",key,'''        let (levels,budget)='''+key.strip()+'''?;
        let rep=levels.repetition_levels.as_ref().map_or(0,|v|v.len())*2;
        let def=levels.definition_levels.as_ref().map_or(0,|v|v.len())*2;
        eprintln!("TRACE serialized {num_rows} {num_values} {rep} {def} {}",crate::life_trace::rss());
        Ok((levels,budget))''')
