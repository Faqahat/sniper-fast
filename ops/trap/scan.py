#!/usr/bin/env python3
"""Replay input: extract the rows the trap engine needs from the raw collector tape (read-only), cached per chunk.

Pass A (per chunk): rows with a create ix or a known hub address  -> scan/A/<run>__<chunk>.jsonl (+ slot range in scan/A/<..>.meta)
Pass B (per chunk): rows that mention any candidate mint           -> scan/B/<run>__<chunk>.jsonl
Candidates = mints whose create buy is exactly 0.98765432 SOL (loose fingerprint) + mints touched by a hub-signed tx.
The engine itself decides what to track (same prefilter as the shadow); this only makes the replay fast.

Run:  python3 ops/trap/scan.py [--procs 3]      (about 10 min for ~900 chunks the first time; then incremental)
"""
import os, sys, glob, json, subprocess, hashlib, argparse
from multiprocessing import Pool

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import core  # noqa: E402

COLLECT = "/data/tapes/collect"
D = "/home/it/sniper-data/trap/scan"
ROOTS = ("run_*", "backfill_*")


def chunks():
    fs = []
    for pat in ROOTS:
        for rd in sorted(glob.glob(f"{COLLECT}/{pat}")):
            if not os.path.isdir(rd + "/txs"):
                continue
            fs += sorted(glob.glob(rd + "/txs/txs_*.jsonl.gz"))
    return fs


def name(f):
    return os.path.basename(os.path.dirname(os.path.dirname(f))) + "__" + os.path.basename(f).replace(".jsonl.gz", "")


def closed(f, all_in_dir):
    """a chunk is complete when a newer chunk exists in the same run dir (the newest one is still being written)."""
    return f != all_in_dir[-1]


def pass_a(f):
    o = f"{D}/A/{name(f)}.jsonl"
    if os.path.exists(o) and os.path.getmtime(o) >= os.path.getmtime(f):
        return o
    pats = ["-e", '"CreateV2"', "-e", '"Create"'] + sum((["-e", h] for h in core.HUBS), [])
    cmd = f"zcat {f} 2>/dev/null | grep -F " + " ".join("'" + p + "'" if p != "-e" else p for p in pats)
    out = subprocess.run(["bash", "-c", cmd], capture_output=True, text=True).stdout
    smin, smax = None, None
    for l in out.splitlines():
        try:
            s = int(l[5:l.index(",")])
        except ValueError:
            continue
        smin = s if smin is None or s < smin else smin
        smax = s if smax is None or s > smax else smax
    os.makedirs(os.path.dirname(o), exist_ok=True)
    open(o + ".tmp", "w").write(out); os.replace(o + ".tmp", o)
    json.dump({"smin": smin, "smax": smax, "chunk": f}, open(o.replace(".jsonl", ".meta"), "w"))
    return o


def pass_b(args):
    f, pat_file, tag = args
    o = f"{D}/B/{name(f)}.jsonl"
    stamp = o.replace(".jsonl", ".tag")
    if os.path.exists(o) and os.path.exists(stamp) and open(stamp).read() == tag and os.path.getmtime(o) >= os.path.getmtime(f):
        return o
    cmd = f"zcat {f} 2>/dev/null | grep -F -f {pat_file}"
    out = subprocess.run(["bash", "-c", cmd], capture_output=True, text=True).stdout
    os.makedirs(os.path.dirname(o), exist_ok=True)
    open(o + ".tmp", "w").write(out); os.replace(o + ".tmp", o)
    open(stamp, "w").write(tag)
    return o


def candidates(a_files):
    cand = set()
    for p in a_files:
        for l in open(p):
            r = core.parse_line(l)
            if not r or r.get("err") is not None:
                continue
            cr = core.create_of(r)
            if cr and cr.get("buy_lam") == core.FP_CREATE_BUY_LAM:
                cand.add(cr["mint"])
            if core.hub_of(r.get("signers")):
                for t in r.get("tb") or []:
                    if t[0].endswith("pump"):
                        cand.add(t[0])
    return cand


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--procs", type=int, default=3)
    a = ap.parse_args()
    fs = chunks()
    bydir = {}
    for f in fs:
        bydir.setdefault(os.path.dirname(f), []).append(f)
    fs = [f for f in fs if closed(f, bydir[os.path.dirname(f)])]
    with Pool(a.procs) as p:
        A = p.map(pass_a, fs)
    cand = candidates(A)
    pat = f"{D}/cand.txt"
    txt = "\n".join(sorted(cand)) + "\n"
    open(pat, "w").write(txt)
    tag = hashlib.sha1(txt.encode()).hexdigest()
    with Pool(a.procs) as p:
        p.map(pass_b, [(f, pat, tag) for f in fs])
    print("chunks", len(fs), "candidates", len(cand))


if __name__ == "__main__":
    main()
