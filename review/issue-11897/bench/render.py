#!/usr/bin/env python3
from pathlib import Path
import csv, json, argparse

def main():
    p=argparse.ArgumentParser()
    p.add_argument("csv",type=Path)
    p.add_argument("output",type=Path)
    p.add_argument("--tag",default="main")
    p.add_argument("--writer",default="write")
    args=p.parse_args()
    data=list(csv.DictReader(args.csv.open()))
    output={}
    root=args.csv.parent
    defaults=root/"summaries/defaults/summary.csv"
    if defaults.is_file():
        data.extend(r for r in csv.DictReader(defaults.open()) if r["block_kib"]=="64")
    extra=[]
    if defaults.is_file():
        extra.extend([("auto","默认扫描 · 旧文件全扫"),("autofirst","默认扫描 · 取自然首批"),
                      ("head4","默认扫描 · 预设只取 4 行"),("autolayout","默认扫描 · 两种布局")])
    sims={}
    for prefix in ("wire","quick"):
        files=[root/(prefix+"-"+mode+".csv") for mode in ("sim","mixed","layout")]
        if all(f.is_file() for f in files):
            sims[prefix]=[[r for path in fs for r in csv.DictReader(path.open())] for fs in (files[:2],files[2:])]
            kind="逐值" if prefix=="wire" else "抽验"
            extra.extend([(prefix,"模拟网络 · 读旧文件 · "+kind),
                          (prefix+"layout","模拟网络 · 两种布局 · "+kind)])
    for ver in ["2.2","2.3"]:
        output[ver]={}
        for shape in ("list","mixed"):
            def select(tag,mode,origin="base",variant="base"):
                rows=[r for r in data if r["tag"]==tag and r["format"]==ver and r["shape"]==shape and
                      r["mode"]==mode and r["origin"]==origin and r["variant"]==variant and
                      r["extra"]=="0" and r["n"]=="1000" and r["width"]=="400000" and r["budget_mib"]=="0"]
                assert len(rows)==1,(ver,shape,mode,tag,origin,variant)
                row=rows[0]
                assert int(row["reps"])>=5,(tag,ver,shape,mode)
                return {k:float(y) for k,y in row.items() if y and (k=="reps" or any(k.endswith("_"+z) for z in ("min","median","max")))}
            gen=args.tag
            sweeps=gen+"-query"
            same=gen+"-same-file"
            writer=args.writer
            output[ver][shape]=dict(
                write=[select(gen,"write"),select(gen,"write",writer,writer)],
                group=[select(gen,"write","group"),select(gen,"write",writer,writer)],
                oldtake=[select(sweeps,"take"),select(sweeps,"take",variant="read")],
                oldsparse=[select(sweeps,"sparse"),select(sweeps,"sparse",variant="read")],
                newtake=[select(sweeps,"take"),select(sweeps,"take",writer)],
                read=[select(same,"scan"),select(same,"scan",variant="read")],
                first=[select(sweeps,"first"),select(sweeps,"first",variant="read")],
                layout=[select(gen,"scan"),select(gen,"scan",writer)],
                sparse=[select(sweeps,"sparse"),select(sweeps,"sparse",writer)])
            options=output[ver][shape]
            if defaults.is_file():
                for key,mode in (("auto","scan"),("autofirst","first"),("head4","head4")):
                    options[key]=[select("default",mode),select("default",mode,variant="read")]
                options["autolayout"]=[select("default","scan"),select("default","scan",writer)]
            for prefix,(old,new) in sims.items():
                def access(records,strategy):
                    hit,=[row for row in records if row["format"]==ver and row["shape"]==shape
                          and row["mode"]=="scan" and row["policy"]==strategy]
                    assert int(hit["reps"])==5
                    result=dict(reps=5)
                    for key,src,scale in (("rss_mib","peak_rss",1/2**20),("first_ms","first_s",1000),
                                          ("elapsed_ms","elapsed_s",1000),("read_iops","read_iops",1),
                                          ("read_bytes","read_bytes",1),("active","active",1)):
                        for q in ("min","median","max"):
                            result[key+"_"+q]=float(hit[src+"_"+q])*scale
                    return result
                options[prefix]=[access(old,"base"),access(old,"read-safe")]
                options[prefix+"layout"]=[access(new,"base"),access(new,"write")]
    tpl=Path(__file__).with_name("compare.html.in").read_text()
    out=tpl.replace("__RESULTS__",json.dumps(output,ensure_ascii=False,separators=(",",":")))
    out=out.replace("__EXTRA__","".join(f'<option value="{k}">{v}</option>' for k,v in extra))
    assert "__RESULTS__" not in out and "__EXTRA__" not in out
    args.output.write_text(out)
    print("wrote",args.output)
if __name__=="__main__":main()
