#!/usr/bin/env python3
"""Summarize and audit an independent lifecycle trace. Memory fields are bytes."""
import argparse, csv, json
from collections import defaultdict
from pathlib import Path

def traces(path):
    rows=defaultdict(list)
    for line in path.read_text().splitlines():
        if not line.startswith("TRACE "):
            continue
        _,op,*fields=line.split()
        rows[op].append(tuple(map(int,fields)))
    return rows

def peak(rows, index):
    return max((line[index] for line in rows),default=None)

def collect(root):
    out=[]
    for ver in ("2.2","2.3"):
        for shape in ("list","mixed"):
            by_action={}
            for action in ("base-write","base-scan","base-ranges","read-first","read-scan","read-ranges","write-write","base-scan-new"):
                fname="trace-"+action+"-"+ver+"-"+shape+".log"
                source=root/fname
                d=traces(source)
                row=dict(format=ver,shape=shape,action=action,log=fname)
                by_action[action]=row
                if action.endswith("-write"):
                    # Each task gets a start offset, row count, referenced dense
                    # level bytes, outstanding task count, outstanding dense bytes and RSS.
                    assert d["task"] and len(d["task"])==len(d["complete"])==len(d["sink"]),fname
                    assert sorted(x[0] for x in d["task"])==sorted(x[0] for x in d["complete"]),fname
                    assert any(x[1:3]==(0,0) for x in d["complete"]), fname
                    assert sum(x[1] for x in d["flush"])==sum(x[1] for x in d["sink"]),fname
                    row.update(rows=sum(x[1] for x in d["flush"]),values=sum(x[2] for x in d["flush"]),
                        flushes=len(d["flush"]),page_tasks=len(d["task"]),task_peak=peak(d["task"],3),
                        dense_level_max=max((x[2]+x[3] for x in d["serialized"]),default=None),
                        rep_max=peak(d["serialized"],2),def_max=peak(d["serialized"],3),
                        outstanding_level_max=peak(d["task"],4),sink_bytes=sum(x[2] for x in d["sink"]),
                        rss_after_levels_max=peak(d["serialized"],4) or None)
                else:
                    assert len(d["verified"])==1,fname
                    assert sorted((x[0],x[3]) for x in d["load"])==sorted((x[0],x[1]) for x in d["release"]),fname
                    if d["load"]:
                        assert any(x[2]==0 for x in d["release"]),fname
                    rows,values=d["verified"][0]
                    row.update(rows=rows,values=values,groups=len(d["load"]),
                        requested_chunks=sum(x[2] for x in d["load"]),group_bytes=sum(x[3] for x in d["load"]),
                        group_peak=peak(d["load"],3),outstanding_group_peak=peak(d["load"],4),
                        rss_at_delivery_max=peak(d["load"],5) or None)
                out.append(row)
            def equal(actions,keys):
                for k in keys:
                    assert len({by_action[a][k] for a in actions})==1,(ver,shape,actions,k)
            equal(["base-write","base-scan","read-scan","write-write","base-scan-new"],["rows","values"])
            equal(["base-scan","read-scan"],["requested_chunks","group_bytes"])
            equal(["base-ranges","read-ranges"],["rows","values","requested_chunks","group_bytes"])
            if shape=="list":
                assert by_action["base-scan"]["groups"]==1
                assert by_action["read-scan"]["groups"]>1
                assert by_action["read-first"]["groups"]<by_action["read-scan"]["groups"]
                assert by_action["write-write"]["flushes"]>1
    return out

if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("dir",type=Path)
    p.add_argument("--out",type=Path,required=True)
    ns=p.parse_args()
    rows=collect(ns.dir)
    with ns.out.open("w",newline="") as f:
        cw=csv.DictWriter(f,fieldnames=list(dict.fromkeys(k for r in rows for k in r)))
        cw.writeheader()
        cw.writerows(rows)
    print("checked",len(rows),"logs")
    for row in rows:
        if row["action"] in ("base-write","write-write","base-scan","read-scan"):
            print(*(row.get(k,"-") for k in ("format","shape","action","dense_level_max","outstanding_level_max","groups","outstanding_group_peak")))

