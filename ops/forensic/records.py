#!/usr/bin/env python3
"""Engine records -> one row per REAL fill (all fields the forensic script and the backtest need).
window NET = realized + ATA refund - failed-try fees (dipmon RUN P&L definition; same as plan1110/band42/o1_oldfills.py).
Record files: /home/it/sniper-data/runs/ams_rNN/dip_ams_rNN.jsonl (r49+) or /home/it/sniper-data/runs/ams/runs/dip_ams_rNN.jsonl (r9-r48).
Usage: python3 records.py [runs...]  -> /home/it/sniper-data/plan1110/forensic/fills.parquet"""
import json, collections, os, sys, subprocess
import pandas as pd

R = "/home/it/sniper-data/runs"
OUT = "/home/it/sniper-data/plan1110/forensic"
REFUND = 1508820.0
EVS = ("presend_live_arm", "presend_attempt_land", "presend_attempt", "presend_live_fill", "presend_live_realized", "presend_live_close", "run_start")


def path(n):
    p = f"{R}/ams/runs/dip_ams_r{n}.jsonl"
    return p if os.path.exists(p) else f"{R}/ams_r{n}/dip_ams_r{n}.jsonl"


def one(rn):
    fn = path(rn)
    if not os.path.exists(fn):
        return []
    pat = "|".join(f'"ev":"{e}"' for e in EVS)
    p = subprocess.Popen(["grep", "-E", pat, fn], stdout=subprocess.PIPE, text=True, errors="replace")
    ses = -1
    arms, tries, lands, fills, real, close = {}, collections.defaultdict(list), {}, {}, collections.defaultdict(list), {}
    for line in p.stdout:
        try:
            r = json.loads(line)
        except Exception:
            continue
        e = r.get("ev")
        if e == "run_start":
            ses += 1; continue
        if e == "presend_attempt_land":
            o = lands.get(r.get("sig"))
            if o is None or o.get("res") == "unseen":
                lands[r.get("sig")] = r
            continue
        k = (ses, r.get("w"), r.get("mint") or (r.get("trig") or {}).get("mint") or (r.get("dump") or {}).get("mint"))
        if e == "presend_live_arm": arms[k] = r
        elif e == "presend_attempt": tries[k].append(r.get("sig"))
        elif e == "presend_live_fill": fills.setdefault(k, r)
        elif e == "presend_live_realized": real[k].append(r)
        elif e == "presend_live_close": close[k] = r
    rows = []
    for k, f in fills.items():
        a = arms.get(k, {})
        ff = 0
        for s in tries.get(k, []):
            L = lands.get(s) or {}
            if L.get("res") not in (None, "unseen", "ok"):
                ff += L.get("fee") or 5120
        rz = real.get(k)
        pnl = sum(x.get("pnl") or 0 for x in rz) if rz else 0
        kind = "rearm" if a.get("kind") == "rearm" or "dump" in a else "t2"
        src = (a.get("trig") if kind == "t2" else a.get("dump")) or {}
        c = close.get(k) or {}
        land = c.get("land") or [f.get("slot"), None, f.get("t")]
        sl = c.get("sell_land") or [None, None, None]
        ss = c.get("sell_sigs") or []
        spend = a.get("spend") or f.get("spend") or c.get("spend")
        rows.append(dict(run=f"r{rn}", rn=rn, ses=k[0], w=k[1], mint=k[2], kind=kind, t=f.get("t"), spend=(spend or 0) / 1e9,
                         pnl=pnl / 1e9, net=(pnl + REFUND - ff) / 1e9, has_real=bool(rz),
                         trig_wallet=src.get("wallet") or src.get("seller"), trig_sig=src.get("sig"), trig_slot=src.get("slot"), trig_idx=src.get("idx"),
                         trig_pct=src.get("pct"), trig_sol=(src.get("sol") or 0) / 1e9, age=src.get("age_slots"),
                         arm_slot=a.get("arm_slot") or a.get("en_slot"), creator=(a.get("ann") or {}).get("creator"),
                         buy_sig=c.get("buy_sig") or f.get("sig"), land_slot=land[0], land_idx=land[1],
                         sell_slot=sl[0], sell_idx=sl[1], sell_sig=(ss[0][0] if ss and isinstance(ss[0], list) else None),
                         exit_why=c.get("exit_why"), held_s=c.get("held_s")))
    return rows


if __name__ == "__main__":
    from multiprocessing import Pool
    runs = [int(x) for x in sys.argv[1:]] or list(range(40, 80))
    with Pool(4) as P:
        res = P.map(one, runs)
    df = pd.DataFrame([r for x in res for r in x]).sort_values("t").reset_index(drop=True)
    df["ret"] = df.net / df.spend.where(df.spend > 0)
    os.makedirs(OUT, exist_ok=True)
    df.to_parquet(f"{OUT}/fills.parquet", index=False)
    print(df.groupby("run").agg(n=("net", "size"), net=("net", "sum"), spend=("spend", "median"), le20=("ret", lambda s: (s <= -0.2).sum())).round(3).to_string())
