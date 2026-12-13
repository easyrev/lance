#!/usr/bin/env python3
"""Generate the numerical appendix solely from the staged CSV files."""
import argparse,csv
from pathlib import Path

p=argparse.ArgumentParser()
p.add_argument("root",type=Path)
p.add_argument("--preview",action="store_true")
a=p.parse_args()
out=[]
def say(s=""):
    out.append(s)
def table(header, rows):
    say("| "+" | ".join(header)+" |")
    say("|"+"---|"*len(header))
    for r in rows:
        assert len(header)==len(r)
        say("| "+" | ".join(map(str,r))+" |")
    say()
def get(path):
    return list(csv.DictReader((a.root/path).open()))
def cell(r,k,scale=1,digits=1,whole=True):
    if not r.get(k+"_median",""):return "—"
    values=[float(r[k+"_"+end])/scale for end in ("median","min","max")]
    t=[f"{v:,.{digits}f}" for v in values]
    return f"{t[0]} [{t[1]}–{t[2]}]" if whole and values[1]!=values[2] else t[0]
def name(x):
    return {"list":"等长","mixed":"混合","large":"LargeList","binary":"Binary","fsl":"FixedSizeList"}.get(x,x)
def b(r):
    return {"base/base":"原版","base/read":"读候选","write/base":"原版读新文件",
            "write/write":"写候选","group/base":"预先切批","write/read":"读候选读新文件"}[r["origin"]+"/"+r["variant"]]
def matrix(rows,tag,modes,op=None,order=None):
    sel=[r for r in rows if r["tag"]==tag and r["mode"] in modes and (not op or op(r))]
    if not sel:
        assert a.preview,tag
        return []
    return sorted(sel,key=order or (lambda r:(r["format"],r["shape"],int(r["n"]),int(r["page_mib"]),int(r["limit_gib"]),int(r["extra"]),int(r["budget_mib"]),r["mode"],r["origin"],r["variant"])))
say("# 逐组对照")
say()
say("方括号内是各组实测最小值和最大值，中间数是中位数。没有方括号表示原始值一致。每组的 n 只计预热后的独立进程。显示时会四舍五入。内存用 MiB，文件和读取字节用十进制 MB，时间用毫秒。")
say()
say("原版为 4b90340，写入计时使用 544e463，交付的 4029fd9 只改了测试。读候选为 1a63a89。预先切批使用原版程序。读取同一份旧文件时，原版和读候选分别运行。原版读新文件用于隔离物理布局变化。")
say()
say("[Linux 汇总](linux/summary.csv) · [配对差异](linux/comparisons.csv) · [Linux 原始数据](linux/results/leaf/) · [Mac 汇总](mac/summary.csv) · [Mac 原始数据](mac/results/) · [测量口径](METHODS.md)")
say()
rows=get("linux/summary.csv")
mac=get("mac/summary.csv")
for title,source,tag,op in [
    ("Linux 整批写入与预先切批",rows,"main","write"),
    ("Linux 原版读取三种文件布局",rows,"main","scan"),
    ("Mac 单宽列加一列整数的写入",mac,"bounded","write"),
    ("Mac 单宽列加一列整数的读取",mac,"bounded","scan")]:
    rs=matrix(source,tag,[op],lambda r:tag!="main" or r["variant"]!="read")
    if not rs:continue
    say("## "+title);say()
    table(["格式","输入","程序或布局","n","RSS","总耗时","页","文件 MB" if op=="write" else "请求"],
          [[r["format"],name(r["shape"]),b(r),r["reps"],cell(r,"rss_mib"),cell(r,"elapsed_ms"),
            cell(r,"pages",1,0),cell(r,"file_bytes",1e6,3) if op=="write" else cell(r,"read_iops",1,0)] for r in rs])
if all((a.root/k/"mixed-pairs.csv").is_file() for k in ("mac","linux")):
    import statistics
    say("## 2.2 混合样本的独立交错复测");say()
    say("每台机器预热后做 12 对整批写入，各有 6 对由原版先运行。写出的每个文件再由原版读回校验。按每一对的候选值除以基线值减一，负数表示候选的数值更小。单列，未添加整数列。")
    say()
    data=[]
    for machine,label in (("linux","Linux"),("mac","Mac")):
        pairs=get(machine+"/mixed-pairs.csv")
        for order,desc in (("all","全部"),("base","原版先写"),("write","候选先写")):
            group=[r for r in pairs if order=="all" or r["first"]==order]
            def med(k):
                return statistics.median(float(x[k]) for x in group)
            data.append([label,desc,len(group),f'{med("base_s"):.4f}',f'{med("write_s"):.4f}',
              f'{med("change_pct"):+.2f}%',sum(float(x["change_pct"])<0 for x in group),
              f'{med("base_mib"):,.1f}',f'{med("write_mib"):,.1f}',f'{med("rss_change_pct"):+.2f}%'])
    table(["机器","顺序","对数","原版秒","候选秒","配对耗时变化","候选更快次数","原版 RSS","候选 RSS","配对峰值变化"],data)
    say("[Linux 配对](linux/mixed-pairs.csv) · [Mac 配对](mac/mixed-pairs.csv)。两列秒数是各自中位数，配对变化是每一对百分比的中位数。");say()
for title,tag,op in [
    ("Linux 同一个旧文件全扫","main-same-file","scan"),("Linux 只消费首批","main-query","first"),
    ("Linux 一次取 20 个索引","main-query","sparse"),("Linux 依次取 20 个索引","main-query","take")]:
    rs=matrix(rows,tag,[op])
    if not rs:continue
    say("## "+title);say()
    table(["格式","输入","程序或布局","n","RSS","首批延迟" if op=="first" else "总耗时","请求","读取 MB"],
          [[r["format"],name(r["shape"]),b(r),r["reps"],cell(r,"rss_mib"),
          cell(r,"first_ms" if op=="first" else "elapsed_ms"),cell(r,"read_iops",1,0),cell(r,"read_bytes",1e6,2)] for r in rs])
for tag,title in [("size","输入规模"),("protect","保护组及 LargeList"),("cgroup","受限进程")]:
    rs=matrix(rows,tag,["write","scan"])
    if not rs:continue
    say("## Linux "+title);say()
    say("普通 List 一栏给出行数和每行子项个数。目标以 MiB 表示。上限以 GiB 表示。列数只算附加的整数列。")
    say()
    table(["格式","输入","列数","目标","上限","操作","版本","n","RSS","总耗时","cgroup 峰值" if tag in ("cgroup","tight16","tight") else "页"],
          [[r["format"],name(r["shape"])+" "+r["n"]+"×"+r["width"],r["extra"],r["page_mib"],r["limit_gib"] if r["limit_gib"]!="0" else "—",
          r["mode"],b(r),r["reps"],cell(r,"rss_mib"),cell(r,"elapsed_ms"),
          cell(r,"cg_peak_mib") if tag in ("cgroup","tight16","tight") else cell(r,"pages",1,0)] for r in rs])
if (a.root/"linux/summaries/defaults/summary.csv").exists():
    defaults=get("linux/summaries/defaults/summary.csv")
    say("## Linux 默认扫描参数")
    say()
    say("默认扫描不设行数、字节数和预读。scan 消费整个流，first 只消费第一个自然批次，head4 在创建流前设定 4 行上限。两版首批行数可能不同。local 是普通本地路径，object 是文件对象存储路径。原始结果在 [defaults](linux/results/leaf/defaults/default.jsonl)。")
    say()
    table(["格式","输入","路径","操作","程序或布局","n","首批行数","首批耗时","总耗时","峰值 RSS","取回 MB","请求"],
        [[r["format"],name(r["shape"]),"local" if r["block_kib"]=="0" else "object",r["mode"],b(r),r["reps"],cell(r,"first_rows",1,0),
          cell(r,"first_ms"),cell(r,"elapsed_ms"),cell(r,"rss_mib"),cell(r,"read_bytes",1e6,2) if r["block_kib"]!="0" else "—",
          cell(r,"read_iops",1,0) if r["block_kib"]!="0" else "—"] for r in defaults if r["tag"]=="default"])
if (a.root/"linux/short-groups.csv").exists():
    points=get("linux/short-groups.csv")
    say("## Linux 较小输入的写入并行度");say()
    say("整批等长列表，每行 800,000 字节，附带一列整数，页目标 32 MiB。对照程序可在运行时指定同时处理的段数。三个对照只改变段数，都没有后台执行。固定四段交付版还会隔离超大行。这组不含超大行。同一规模的四种切分方案由原版读回，核对输出内容和布局。");say()
    labels={"base":"原版","batch1":"同时 1 段","batch2":"同时 2 段","batch3":"同时 3 段","batch4":"同时 4 段","write":"交付写入器"}
    table(["格式","输入 MB","写入器","n","页","RSS","写入 ms"],[[r["format"],int(r["rows"])*8//10,labels[r["policy"]],r["reps"],
            r["pages"],cell(r,"rss_mib"),cell(r,"elapsed_ms")] for r in points])
    say("[逐组数值](linux/short-groups.csv) · [写入并行度检查](bench/check_groups.py)");say()
if (a.root/"tests/point.csv").exists():
    point=get("tests/point.csv")
    assert len(point)==48
    say("## Mac 上原版 Dataset 的点查请求");say()
    say("同一个读取器，原版和写入候选两种文件布局。sparse 是一次调用取 20 个索引，take 是 20 次调用。表中请求按文件区间交集分类，详见[模拟说明](METHODS.md)。每类计数单独取中位数。加延迟和限速后的读操作总时间包含校验。未给真实云存储发送请求。")
    say()
    ordered=sorted((v for v in point if v["transport"]=="slow"),key=lambda r:(r["format"],r["shape"],r["mode"],r["writer"]))
    table(["格式","样本","方式","布局","n","耗时 ms","请求","仅最大缓冲","仅其他","两者都有","页缓冲外","取回 MB","重复 MB"],
        [[v["format"],name(v["shape"]),v["mode"],"原版" if v["writer"]=="base" else "分段",v["reps"],
          cell(v,"elapsed_ms"),cell(v,"read_iops",1,0),cell(v,"largest_only",1,0),cell(v,"other_only",1,0),cell(v,"both",1,0),
          cell(v,"outside",1,0),cell(v,"read_bytes",1e6,2),cell(v,"repeated_bytes",1e6,3)] for v in ordered])
    say("[无延迟、只记录和加延迟三组](tests/point.csv) · [逐请求区间](tests/point/point.jsonl)。重复量为同一数据文件全部读取区间的字节和减去并集大小，包含主动重复取行。");say()
if (a.root/"linux/trace.csv").exists():
    traces=get("linux/trace.csv")
    say("## 结构层和读取缓冲的持有量")
    say()
    say("跟踪在独立程序里完成，每个组合 1 次。数值为十进制 MB。层字节只含重复和定义层。组字节只覆盖 MiniBlock 返回的数据。某组只要还有一个引用存活，就按整组字节计。所有数字均与进程峰值分开。")
    say()
    def mb(row,key):
        return format(int(row[key])/1e6,",.2f") if row[key] else "—"
    table(["格式","输入","写入器","构造层最大值","同时持有的稠密层峰值","页任务总数","同时持有页任务峰值"],
          [[r["format"],name(r["shape"]),("原版" if r["action"]=="base-write" else "分段"),
            mb(r,"dense_level_max"),mb(r,"outstanding_level_max"),r["page_tasks"],r["task_peak"]]
           for r in traces if r["action"].endswith("-write")])
    labels={"base-scan":"原版全扫","read-scan":"按需全扫","read-first":"按需首批","base-scan-new":"原版全扫新布局"}
    table(["格式","输入","操作","组数","取回块数","组字节总和","单组最大","同时持有峰值"],
          [[r["format"],name(r["shape"]),labels[r["action"]],r["groups"],r["requested_chunks"],
            mb(r,"group_bytes"),mb(r,"group_peak"),mb(r,"outstanding_group_peak")]
           for r in traces if r["action"] in labels])
    say("输入最多同时处理 4 段。结构编码器还能在段内拆页，2.2 混合样本实际同时持有 22 个页任务。2.3 混合样本原版在选择稀疏布局前生成过稠密层，选定布局后页任务不再持有这些稠密层。")
    say()
if (a.root/"linux/shared.csv").exists() and (a.root/"linux/contention.csv").exists():
    say("## 共享预算和取消")
    say()
    say("每个配置运行一次，每个完整扫描核对 320 行。下表为会话预留计数，等待时间是各项累积毫秒。透支准入量是走透支分支时获准的总字节数，与最大同时超出的字节数分开。24 路固定取消编号 1 的一次扫描。4 路中编号 4 表示不取消。末列是全部完成并释放后检查的预留字节和等待者。")
    say()
    tables=[]
    for count,path in [(4,"linux/shared.csv"),(24,"linux/contention.csv")]:
        for r in get(path):
            tables.append([r["format"],count,r.get("limit_mib",r.get("budget_mib")),r.get("cancel_id","1"),
                    r.get("full_scans",r.get("full")),format(int(r["peak"])/2**20,".1f"),format(int(r["overdraw"])/2**20,".1f"),
                    format(int(r.get("wait_us",r.get("waited_us")))/1000,".2f"),r["final_reserved"]+" / "+r["final_waiters"]])
    table(["格式","并发扫描","预算 MiB","取消编号","完整扫描","峰值 MiB","透支准入量 MiB","等待合计","最终预留 / 等待"],tables)
history=a.root/"linux/summaries/root/summary.csv"
if history.exists():
    tune=[r for r in csv.DictReader(history.open()) if r["tag"]=="tune" and r["mode"]=="write"]
    if tune:
        say("## 写入并行度试验")
        say()
        say("此表保留方案选择过程。各版本接收相同的整批输入，其中有一列宽列表和一列整数。串行版为 e498e82，分组试验在它上面改变并行度和启动方式，见 [试验脚本](bench/tune_writer.py)。实验版本未加入交付版本的超大行隔离逻辑。此表与主矩阵独立计数。")
        say()
        names={"base":"原版","write":"串行","batch2":"每组两段","batch4":"每组四段","eager2":"后台两段","eager4":"后台四段"}
        assert len(tune)==24 and all(r["reps"]=="3" for r in tune)
        table(["格式","输入","策略","n","峰值 RSS","写入耗时","页"],
              [[r["format"],name(r["shape"]),names[r["origin"]],r["reps"],cell(r,"rss_mib"),cell(r,"elapsed_ms"),cell(r,"pages",1,0)]
               for r in sorted(tune,key=lambda r:(r["format"],r["shape"],list(names).index(r["origin"])))])
(a.root/"DETAILS.md").write_text("\n".join(out)+"\n")
print("tables",sum(s.startswith("## ") for s in out),"lines",len(out))
