from pathlib import Path
import json, hashlib, re
from statistics import median
from itertools import product

def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

rows=[json.loads(x) for x in Path('measurements.jsonl').read_text().splitlines()]
assert len(rows)==len({x['group'] for x in rows})==144
arms=['main','win8','win16']
workloads=[('W2','2.2'),('W1','2.2'),('W1','2.3')]
summary=[]
idx=0
for n,(w,v) in product([64,4,8],workloads):
    count=10 if n==64 else 3
    series={a:[] for a in arms}
    for r in range(count):
        group=rows[idx:idx+3]
        idx+=3
        assert [x['arm'] for x in group]==arms[r%3:]+arms[:r%3]
        ref=next(x for x in group if x['arm']=='main')
        for x in group:
            a=x['arm']
            assert (x['cpus'],x['workload'],x['version'],x['round'])==(n,w,v,r+1)
            assert x['override']=={'main':None,'win8':8,'win16':16}[a]
            assert x['returncode']==0 and not x['events']['oom_kill']
            assert x['raw_bytes']==(25000*180*1024 if w=='W2' else 16384*128*1024)
            assert re.fullmatch('[0-9a-f]{64}',x['sha256'])
            for k in ['file_bytes','sha256','pageinfo_sha256','pages']:
                assert x[k]==ref[k],(n,w,v,r,a,k)
            meta=Path('meta')/(x['pageinfo_sha256']+'.tsv')
            assert sha(meta)==x['pageinfo_sha256']
            pages=meta.read_text().splitlines()
            assert len(pages)==x['pages'] and sum(int(p.split('\t')[1]) for p in pages)==(25000 if w=='W2' else 16384)
            series[a].append(x)
    for a,data in series.items():
        pooled=sum(x['raw_bytes'] for x in data)/1048576/sum(x['wall_s'] for x in data)
        delta=[100*(b['wall_s']/x['wall_s']-1) for x,b in zip(data,series['main'])]
        item=dict(cpus=n,workload=w,version=v,arm=a,N=count,pooled_mib_s=pooled,
            pooled_pct=100*(sum(x['wall_s'] for x in series['main'])/sum(x['wall_s'] for x in data)-1),
            median_paired_pct=median(delta),wins=sum(d>0 for d in delta),
            max_hwm_mib=max(x['hwm_mib'] for x in data))
        for k in ['mib_s','hwm_mib','peak_mib','wall_s']:
            item['median_'+k]=median(x[k] for x in data)
        summary.append(item)
        print(n,w,v,a,*[round(item[k],2) for k in ['pooled_mib_s','pooled_pct','median_paired_pct','median_mib_s','median_hwm_mib','max_hwm_mib','median_peak_mib','wins']])
print('Verified 144 runs, 96 same-round comparisons including decoded PageInfo and file SHA-256.')
Path('summary.json').write_text(json.dumps(summary,indent=2)+'\n')
