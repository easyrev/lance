from pathlib import Path
import sys,subprocess as sp,time,os,pwd,json,hashlib,ast,uuid
from concurrent.futures import ThreadPoolExecutor
M=1048576
files=[]
def flush():
    def finish(item):
        rec,f=item
        rec['sha256']=sha(f)
        f.unlink()
        return rec
    with ThreadPoolExecutor(16) as pool,open('measurements.jsonl','a') as out:
        for rec in pool.map(finish,files):
            print(json.dumps(rec),file=out)
    files.clear()

user=pwd.getpwnam(os.environ["SUDO_USER"])
def sha(p):
    with p.open('rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()
def run(w,v,n,arm,r,limit=0,folder="/mnt/a1",override=None,kind="matrix"):
    g=Path('/sys/fs/cgroup')/('a1-'+uuid.uuid4().hex)
    g.mkdir()
    f=Path(folder)/'out.lance'
    f.unlink(missing_ok=True)
    p=Path("pages.tsv")
    p.unlink(missing_ok=True)
    if limit:(g/'memory.max').write_text(str(limit*M))
    def setup():
        (g/'cgroup.procs').write_text(str(os.getpid()))
        os.setgroups([]);os.setgid(user.pw_gid);os.setuid(user.pw_uid)
    env=dict(os.environ,LANCE_CPU_THREADS=str(n))
    env.pop('A1_WINDOW',None)
    if override:env['A1_WINDOW']=str(override)
    binary='../../main' if arm=='main' else '../../window'
    rec=dict(kind=kind,workload=w,version=v,cpus=n,arm=arm,round=r,limit_mib=limit,folder=folder,group=g.name,override=override,ts=time.time())
    try:
        proc=sp.run(["taskset","-c",f"0-{n-1}",binary,w,v,arm,folder],capture_output=True,env=env,preexec_fn=setup,timeout=180,text=True)
        rec.update(returncode=proc.returncode,events=dict((k,int(val)) for k,val in (line.split() for line in (g/'memory.events').read_text().splitlines())),peak_mib=int((g/'memory.peak').read_text())/M,stderr=proc.stderr)
    finally:
        g.rmdir()
    if proc.returncode==0:
        c,raw,start,hwm,wall,final=map(float,proc.stdout.split())
        assert c==n
        rec.update(raw_bytes=int(raw),rss_before_mib=start/1024,hwm_mib=hwm/1024,hwm_final_mib=final/1024,wall_s=wall,mib_s=raw/M/wall,file_bytes=f.stat().st_size,sha256="" if kind=="matrix" else sha(f),pageinfo_sha256=sha(p))
        pages=p.read_text().splitlines()
        rec['pages']=len(pages)
        (Path('meta')/(rec['pageinfo_sha256']+'.tsv')).write_bytes(p.read_bytes())
    if kind=='matrix' and not proc.returncode:
        files.append((rec,f.rename(f.with_name(g.name))))
    else:
        with open('measurements.jsonl','a') as log:print(json.dumps(rec),file=log)
    print(kind,w,v,n,arm,r,override,proc.returncode,*(round(rec.get(k,0),2) for k in ('wall_s','mib_s','peak_mib','hwm_mib','pages')),rec.get('sha256','')[:10],proc.stderr[:250],flush=True)
    f.unlink(missing_ok=True)
    if proc.returncode:raise RuntimeError(proc.stderr)
    return rec

if __name__=='__main__':
    assert not Path('measurements.jsonl').exists()
    assert Path('/mnt/a1').is_mount()
    Path('meta').mkdir(exist_ok=True)
    arms=['main','win8','win16']
    for n in (64,4,8):
        for w,v in [('W2','2.2'),('W1','2.2'),('W1','2.3')]:
            for r in range(10 if n==64 else 3):
                for a in arms[r%3:]+arms[:r%3]:
                    run(w,v,n,a,r+1,override={'main':None,'win8':8,'win16':16}[a])
            flush()
    Path('pages.tsv').unlink()
