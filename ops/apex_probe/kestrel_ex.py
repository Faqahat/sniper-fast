#!/usr/bin/env python3
"""KESTREL warm-start builder: a COPY of the launchbest-1217 study extraction (/home/it/sniper-data/launchbest-1217/mw/src/ex.py), paths from the
environment (KESTREL_TAPES, KESTREL_EX); the row logic is unchanged. Extract pump trades within W slots after create for recorded launches (same row logic as flash-select/extract.py and
shadowlib.scan_chunk). Read-only on /data/tapes. Chunks are read through a `gzip -dc` subprocess (a truncated live chunk
breaks Python's gzip). Output: scratch/ex/<run>/txs_<ts>.jsonl, rows =
[m,s,i,signer0,buy,sol,tok,cp,fee,nsigners,cu,tip,err,cr,sig10,cup,cul]  (first 15 = original layout).
usage: ex.py RUN [RUN ...]      env NW (workers, default 3)"""
import json, os, sys, glob, subprocess, time, gzip
import multiprocessing as mp
C = os.environ.get("KESTREL_TAPES", "/data/tapes/collect"); OUT = os.environ.get("KESTREL_EX", "/home/it/sniper-data/kestrel-1218/ex"); W = 45
LOG = os.environ.get("KESTREL_EX_LOG", OUT + "/ex.log"); H = os.environ.get("KESTREL_STUDY_MW", "/home/it/sniper-data/launchbest-1217/mw")
def log(*a):
    with open(LOG, "a") as f: f.write(time.strftime("%H:%M:%S", time.gmtime()) + " UTC " + " ".join(str(x) for x in a) + "\n")
def all_runs():
    return sorted(os.path.basename(p) for p in glob.glob(C + "/run_2026*") if os.path.isdir(p))
def load_L(run):
    """launch map from this run and its neighbours (a launch near a run edge can have trades in the next run's chunks)"""
    rs = all_runs(); i = rs.index(run); L = {}
    for r in rs[max(i - 1, 0):i + 2]:
        fn = f"{C}/{r}/launches.jsonl"
        if not os.path.exists(fn): continue
        for l in open(fn, "rb"):
            try: d = json.loads(l)
            except Exception: continue
            if d.get("err") is None and d["mint"] not in L: L[d["mint"].encode()] = (d["slot"], d["bonding_curve"])
    return L
LM = {}
def work(f):
    run = f.split("/")[-3]; out = f"{OUT}/{run}/" + os.path.basename(f)          # txs_<ts>.jsonl.gz (gzip: study folder disk limit)
    if os.path.exists(out) or os.path.exists(out[:-3]): return 0
    rows = []; get = LM.get
    p = subprocess.Popen(["gzip", "-dc", f], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, bufsize=1 << 20)
    for l in p.stdout:
        a = l.find(b'"mints":[')
        if a < 0: continue
        b = l.find(b']', a)
        seg = l[a + 9:b]
        if not seg: continue
        hit = False
        for m in seg.split(b','):
            if get(m[1:-1]) is not None: hit = True; break
        if not hit: continue
        try: r = json.loads(l)
        except Exception: continue
        for m in r.get("mints") or ():
            c = get(m.encode())
            if not c or not (0 <= r["s"] - c[0] <= W): continue
            bc = c[1]; ct = None
            for e in r.get("tb") or ():
                if e[0] != m: continue
                if e[1] == bc: ct = (e[2], e[3])
            sd = dict((x, v) for x, v in (r.get("sd") or ()))
            tip = sum(t[1] for t in (r.get("tips") or ()))
            cr = any(x.startswith("Create") for x in r["ixn"])
            if ct is None:
                if r.get("err") is None: continue
                rows.append([m, r["s"], r["i"], r["signers"][0], -1, 0, 0, 0, r.get("fee"), len(r["signers"]), r.get("cu"), tip, 1, 0, r["sig"][:10], r.get("cup"), r.get("cul")])
                continue
            cd = (ct[1] or 0) - (ct[0] or 0)
            if cd == 0 and not cr: continue
            rows.append([m, r["s"], r["i"], r["signers"][0], 1 if cd < 0 else 0, abs(sd.get(bc, 0)), abs(cd), ct[1], r.get("fee"), len(r["signers"]), r.get("cu"), tip, 0, 1 if cr else 0, r["sig"][:10], r.get("cup"), r.get("cul")])
    p.wait()
    os.makedirs(os.path.dirname(out), exist_ok=True)
    with gzip.open(out + ".tmp", "wt", compresslevel=1) as o:
        for x in rows: o.write(json.dumps(x) + "\n")
    os.rename(out + ".tmp", out)
    return len(rows)
BASE_RUNS = ["backfill_20261109", "backfill_20261109b", "run_20261108_1220", "run_20261109_1215", "run_20261110_0249", "run_20261111_0245"]
def load_L_base():
    """extract.py's map: every launch of the 6 base runs (first occurrence wins)"""
    L = {}
    for r in BASE_RUNS:
        for l in open(f"{C}/{r}/launches.jsonl", "rb"):
            try: d = json.loads(l)
            except Exception: continue
            if d.get("err") is None and d["mint"].encode() not in L: L[d["mint"].encode()] = (d["slot"], d["bonding_curve"])
    return L
if __name__ == "__main__":
    runs = sys.argv[1:]; NW = int(os.environ.get("NW", "3")); live = open(C + "/current_run").read().strip()
    base = runs and runs[0] == "--base"
    if base:
        # the original base extraction was partly deleted from flash-select/scratch/ex (66 of 1134 files gone), so the 5 base runs are
        # re-extracted here; backfill_20261109b only for the chunks that existed when the original base was built (scratch/bfb_base_ts.txt)
        runs = BASE_RUNS[:5]; bfb = set(open(H + "/cache/bfb_base_ts.txt").read().split())
    for run in runs:
        t0 = time.time(); LM.clear(); LM.update(load_L_base() if base else load_L(run))
        fs = sorted(glob.glob(f"{C}/{run}/txs/txs_*.jsonl.gz"))
        if base and run == "backfill_20261109b": fs = [f for f in fs if os.path.basename(f)[4:-9] in bfb]
        if run == live: fs = fs[:-1]            # newest chunk of the live run is still being written
        fs = [f for f in fs if not os.path.exists(f"{OUT}/{run}/" + os.path.basename(f)) and not os.path.exists(f"{OUT}/{run}/" + os.path.basename(f)[:-3])]
        log("run", run, "chunks to do", len(fs), "launches in map", len(LM))
        n = 0
        with mp.get_context("fork").Pool(NW) as p:                     # fork: workers inherit LM
            for i, k in enumerate(p.imap_unordered(work, fs)):
                n += k
                if i % 40 == 0: log("  ", run, i, "/", len(fs), "rows", n, "%.0fs" % (time.time() - t0))
        log("done", run, "rows", n, "%.0fs" % (time.time() - t0))
    log("ALL DONE")
