#!/usr/bin/env python3
"""WF1 (wallet follow 1) preload builder [read-only on its inputs]: the engine's wallet list for the next run.

A wallet is ON when buying right behind its buys has paid on the recordings (SPEC.md section 5):
  score of a trigger buy = SOL result of our 0.5 SOL buy 15 positions behind it, sold 2 slots later (0 when the curve there is outside the band)
  ON  : >= 5 scored buys in the history with mean > 0 and t-stat >= 1.0, AND >= 4 scored buys in the last 120 h with mean >= +0.01 SOL,
        AND the mean of its last 10 scores >= 0, AND a scored buy in the last 72 h
  LIST: the N ON wallets with the highest t-stat (rank 1 = highest); N = --n (default 80; dip62 runs: 120, the engine takes up to 240)
Times are counted back from the last slot covered (slot time from the chunk file names).

INPUT (any mix):
  --runs DIR [DIR ...]   collector runs /data/tapes/collect/run_YYYYMMDD_HHMM (launches.jsonl + txs/txs_<unix>.jsonl.gz). Only tokens launched
                         inside a run are followed. Give the runs that are not yet inside the --seed file (normally the last 1-2).
  --seed FILE [...]      an earlier wf1 preload (its "hist" block: every wallet's scored buys of the last 14 days). Buys already in a seed are
                         kept once, so overlapping inputs are safe.
  --apz-seed FILE        optional one-time seed list (csv with a `wallet` column, or one address per line). Only used while the history spans
                         less than 120 h: seed wallets with >= 2 scored buys and mean > 0 fill the list behind the wallets that are ON.
OUTPUT  wf1_preload_<run>.json:
  {"wf1_list": 1, "rule": {...}, "built_unix", "built_pkt", "slot": last slot covered, "hist_hours", "on": [ {wallet, rank, t, mean, n, n_120h,
   mean_120h, last10, last_slot, last_age_h, seed, why}, ... ], "off": [ {wallet, why, ...} wallets that were on the seed preload's list and are
   not any more ], "ata": how the engine derives the watched account, "hist": {wallet: [[slot, unix, score, mint tag, block idx], ...]}, "src": [...]}

usage: wf1_preload.py --out /root/dip/wf1_preload_rNN.json --runs /data/tapes/collect/run_20261119_1740 --seed OLD.json [--apz-seed apz_watchlist.csv]
                      [--from UNIX] [--to UNIX] [--nw 1] [--n 80]
Prints one acceptance line: WF1 PRELOAD OK | wallets on N | new M | dropped D | last slot S | history H h | scored buys B"""
import argparse, glob, json, math, os, resource, sys, time, collections
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import wf1lib

RULE = dict(name="WF1 list v1", min_n=5, min_t=1.0, win_h=120, win_n=4, win_mean=0.01, last_k=10, last_mean=0.0, idle_h=72, size=80, hist_days=14, keep=200,
            seed_min_n=2, score="0.5 SOL at +15 positions, sold 2 slots later, followers x1.0, 0 when outside the band")


def run_events(run, t0, t1, nw, H, seen):
    """stream one collector run -> scored trigger buys appended to H[wallet] = [[slot, unix, score], ...]"""
    launch = wf1lib.read_launches(run); S = wf1lib.Stream(launch)
    fs = [f for f in sorted(glob.glob(run + "/txs/txs_*.jsonl.gz")) if t0 <= int(os.path.basename(f)[4:14]) < t1]
    if fs and time.time() - os.path.getmtime(fs[-1]) < 400:
        fs = fs[:-1]                                                  # the chunk still being written
    slot_unix = []                                                    # (first slot of chunk, chunk unix) for slot -> time
    def feed(rows, f):
        if rows:
            slot_unix.append((rows[0][0], int(os.path.basename(f)[4:14])))
        for (s, i, en, mint, user, isbuy, sol, tok, vs, vt) in rows:
            S.trade(s, i, mint, user, isbuy, sol, tok, vs, vt)
        if rows:
            S.sweep(rows[-1][0])
    if nw > 1:
        from multiprocessing import Pool
        with Pool(nw) as p:
            for f, rows in zip(fs, p.imap(wf1lib.read_chunk, fs, chunksize=1)):
                feed(rows, f)
    else:
        for f in fs:
            feed(wf1lib.read_chunk(f), f)
    S.sweep(S.last, final=True)
    slot_unix.sort(); import bisect
    ss = [x[0] for x in slot_unix]
    def unix_of(slot):
        k = max(0, bisect.bisect_right(ss, slot) - 1)
        return slot_unix[k][1] + int((slot - slot_unix[k][0]) * 0.2145) if slot_unix else 0
    n = 0
    for (s, user, sc, mint, i) in S.out:
        if (user, s, mint[:8], i) in seen:
            continue
        seen.add((user, s, mint[:8], i)); H[user].append([int(s), unix_of(s), round(sc, 6), mint[:8], int(i)]); n += 1
    return S.last, (unix_of(S.last) if S.last else 0), n, len(fs)


def tstat(v):
    n = len(v); m = sum(v) / n
    if n < 2:
        return m, 0.0
    sd = math.sqrt(sum((x - m) ** 2 for x in v) / (n - 1))
    return m, (m / (sd / math.sqrt(n)) if sd > 0 else 0.0)


def build_list(H, now_unix, seed_wallets, R=None):
    """-> (on list, per-wallet verdict dict)"""
    R = R or RULE
    t_hist = now_unix - R["hist_days"] * 86400; verdict = {}; first = now_unix
    for w, ev in H.items():
        ev = sorted(e for e in ev if e[1] >= t_hist)[-R["keep"]:]; H[w] = ev
        if not ev:
            continue
        first = min(first, ev[0][1])
        sc = [e[2] for e in ev]; n = len(sc); m, t = tstat(sc)
        w5 = [e[2] for e in ev if e[1] >= now_unix - R["win_h"] * 3600]; last = sc[-R["last_k"]:]
        v = dict(wallet=w, n=n, mean=round(m, 5), t=round(t, 3), n_120h=len(w5), mean_120h=round(sum(w5) / len(w5), 5) if w5 else 0.0, last10=round(sum(last) / len(last), 5),
                 last_slot=ev[-1][0], last_age_h=round((now_unix - ev[-1][1]) / 3600, 1), seed=int(w in seed_wallets))
        why = None
        if n < R["min_n"]: why = "fewer than %d scored buys" % R["min_n"]
        elif m <= 0: why = "mean score not positive"
        elif t < R["min_t"]: why = "t-stat below %.1f" % R["min_t"]
        elif len(w5) < R["win_n"]: why = "fewer than %d scored buys in the last %d h" % (R["win_n"], R["win_h"])
        elif v["mean_120h"] < R["win_mean"]: why = "mean of the last %d h below %+.2f SOL" % (R["win_h"], R["win_mean"])
        elif v["last10"] < R["last_mean"]: why = "mean of its last %d scores negative" % R["last_k"]
        elif v["last_age_h"] > R["idle_h"]: why = "no scored buy in the last %d h" % R["idle_h"]
        v["why"] = why or "on"; verdict[w] = v
    on = sorted((v for v in verdict.values() if v["why"] == "on"), key=lambda v: -v["t"])
    for v in on[R["size"]:]:
        v["why"] = "on but below rank %d" % R["size"]
    on = on[:R["size"]]
    hist_h = (now_unix - first) / 3600.0
    if hist_h < R["win_h"] and len(on) < R["size"]:                   # young history: the one-time seed fills the list
        extra = sorted((v for v in verdict.values() if v["seed"] and v["why"] != "on" and v["n"] >= R["seed_min_n"] and v["mean"] > 0), key=lambda v: -v["t"])
        for v in extra[:R["size"] - len(on)]:
            v["why"] = "on (seed, history shorter than %d h)" % R["win_h"]; on.append(v)
    for k, v in enumerate(on):
        v["rank"] = k + 1
    return on, verdict, hist_h


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", required=True); ap.add_argument("--runs", nargs="*", default=[]); ap.add_argument("--seed", nargs="*", default=[])
    ap.add_argument("--apz-seed"); ap.add_argument("--from", dest="t0", type=int, default=0); ap.add_argument("--to", dest="t1", type=int, default=1 << 62)
    ap.add_argument("--nw", type=int, default=1)
    ap.add_argument("--n", type=int, default=RULE["size"], help="list size (default 80 = every run up to r107; dip62: 120; 20..240)")
    a = ap.parse_args()
    if not (a.runs or a.seed):
        ap.error("give --runs and / or --seed")
    if not 20 <= a.n <= 240:
        ap.error("--n must be 20..240 (the engine takes at most 240 wallets)")
    rule = dict(RULE, size=a.n)
    H = collections.defaultdict(list); seen = set(); last = 0; last_unix = 0; src = []; prev_on = set()
    for p in a.seed:
        j = json.load(open(p))
        assert j.get("wf1_list") == 1, p + ": not a wf1 preload"
        for w, ev in j["hist"].items():
            for e in ev:
                if a.t0 <= e[1] < a.t1 and (w, e[0], e[3], e[4]) not in seen:
                    seen.add((w, e[0], e[3], e[4])); H[w].append([int(e[0]), int(e[1]), float(e[2]), e[3], int(e[4])])
        if int(j.get("slot") or 0) > last and j.get("slot_unix", 0) < a.t1:
            last = int(j["slot"]); last_unix = int(j.get("slot_unix") or 0)
        prev_on |= {x["wallet"] for x in j.get("on", [])}; src.append("seed %s (%d wallets)" % (os.path.basename(p), len(j["hist"])))
    for run in a.runs:
        l, lu, n, nf = run_events(run.rstrip("/"), a.t0, a.t1, a.nw, H, seen)
        if l > last:
            last = l; last_unix = lu
        src.append("%s: %d chunks, %d new scored buys, last slot %d" % (os.path.basename(run.rstrip("/")), nf, n, l))
    seedw = set()
    if a.apz_seed:
        txt = open(a.apz_seed).read().splitlines()
        if txt and "," in txt[0]:
            col = txt[0].split(",").index("wallet"); seedw = {l.split(",")[col] for l in txt[1:] if l.strip()}
        else:
            seedw = {l.strip() for l in txt if l.strip()}
    if a.t1 < (1 << 61):                                              # an "as of" build: the clock is the --to time
        last_unix = a.t1; last = max((e[0] for ev in H.values() for e in ev), default=last)
    on, verdict, hist_h = build_list(H, last_unix, seedw, rule)
    onset = {v["wallet"] for v in on}
    off = [dict(verdict[w]) if w in verdict else dict(wallet=w, why="no scored buy in the history window") for w in sorted(prev_on - onset)]
    new = len(onset - prev_on) if prev_on else len(onset)
    out = dict(wf1_list=1, rule=rule, new=new, built_unix=int(time.time()), built_pkt=time.strftime("%m-%d %I:%M:%S %p PKT", time.gmtime(time.time() + 18000)), slot=last, slot_unix=last_unix,
               hist_hours=round(hist_h, 1), on=on, off=off,
               ata="the engine derives the watched account per mint: associated token account of (wallet, Token-2022 program TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb, mint)",
               hist={w: ev for w, ev in H.items() if ev}, src=src)
    tmp = a.out + ".tmp"; json.dump(out, open(tmp, "w"), separators=(",", ":")); os.replace(tmp, a.out)
    nb = sum(len(v) for v in H.values())
    for s in src:
        print("  " + s)
    print("WF1 PRELOAD OK | wallets on %d | new %d | dropped %d | last slot %d (%s) | history %.0f h | scored buys %d from %d wallets | peak RSS %d MB" % (
        len(on), new, len(off), last, time.strftime("%m-%d %I:%M %p PKT", time.gmtime(last_unix + 18000)), hist_h, nb, len(out["hist"]), resource.getrusage(resource.RUSAGE_SELF).ru_maxrss // 1024))
    if len(on) < 20:
        print("WF1 PRELOAD WARNING: fewer than 20 wallets on; check the inputs cover the last 120 h")


if __name__ == "__main__":
    main()
