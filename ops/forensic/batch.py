#!/usr/bin/env python3
"""Run forensic.py on many losing fills (the backtest's loss list, or a live watcher's queue).
usage: python3 batch.py [--min-loss 0.2] [--runs 62-79] [--part K/N] [--order priority|time]
  reads /home/it/sniper-data/plan1110/forensic/fills.parquet (records.py), writes one verdict per fill to
  /home/it/sniper-data/plan1110/forensic/verdicts/<run>_<w>_<mint8>.json (skips existing). --part K/N: this worker's share."""
import sys, os, json, math, time, traceback
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pandas as pd
import forensic, frpc

D = "/home/it/sniper-data/plan1110/forensic"
PRIO = ["9Vcvew2M", "Gt5xJCmX", "3gCQQZag", "2TnA382v", "8C8Yn9ap", "9yV66yPP", "EVhNMiwu", "3xAbzgNG", "G2Y4ru2X"]


def row2fill(r):
    f = {k: (None if (isinstance(v, float) and math.isnan(v)) else v) for k, v in r.items()}
    for k in ("land_slot", "land_idx", "sell_slot", "sell_idx", "trig_slot", "w", "t"):
        if f.get(k) is not None:
            f[k] = int(f[k])
    return f


def main():
    a = sys.argv[1:]
    mn = float(a[a.index("--min-loss") + 1]) if "--min-loss" in a else 0.2
    d = pd.read_parquet(f"{D}/fills.parquet")
    d = d[d.ret <= -mn]
    if "--runs" in a:
        lo, hi = map(int, a[a.index("--runs") + 1].split("-"))
        d = d[(d.rn >= lo) & (d.rn <= hi)]
    d = d.assign(p=d.mint.str[:8].map(lambda m: PRIO.index(m) if m in PRIO else 99))
    d = d.sort_values(["p", "rn"], ascending=[True, False]) if "--order" not in a or a[a.index("--order") + 1] == "priority" else d.sort_values("t")
    if "--part" in a:
        k, n = map(int, a[a.index("--part") + 1].split("/"))
        d = d.iloc[k::n]
    os.makedirs(f"{D}/verdicts", exist_ok=True)
    for _, r in d.iterrows():
        f = row2fill(r.to_dict())
        out = f"{D}/verdicts/{f['run']}_{f['w']}_{f['mint'][:8]}.json"
        if os.path.exists(out):
            continue
        try:
            v = forensic.analyse(f)
        except Exception as e:
            v = {"run": f["run"], "mint": f["mint"], "w": f["w"], "verdict": "error", "err": traceback.format_exc()[-800:]}
        json.dump(v, open(out + ".tmp", "w"), default=list)
        os.replace(out + ".tmp", out)
        print(time.strftime("%H:%M:%S"), f["run"], f["mint"][:8], f"{f['net']:+.3f}", v.get("verdict"), len(v.get("blacklist_candidates") or []),
              v.get("rpc_calls"), v.get("secs"), flush=True)


if __name__ == "__main__":
    main()
