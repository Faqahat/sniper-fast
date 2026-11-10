#!/usr/bin/env python3
"""dip44 FARM shadow: the expected numbers for the offline replay test (src/bin/snipe_engine/dip44_tests.rs dip44_replay_matches_paper).
For each mint: the playbook's own model (playbook/floorsim.py, imported as is) on its trade list (cand.pkl) at the exit dump of feat.parquet:
  * "paper": per size, mode 'pre' = the mean over floorsim.DRAWS (limit vSOL <= 33), rules TP0.2 / H6 / H20; checked against the study's
    floor_x{size}.parquet rows (printed: they must be equal)
  * "models": per landing model (k1 k5 k20 k50 k100 = before (exit slot, exit idx + k); eos = end of the exit slot; ns = end of the next slot),
    per size: fill, tp, h6, h20 (floorsim.exits + pnl with the pre-sent buy fee)
Usage: paper_check.py OUT.json MINT [MINT ...]"""
import sys, json, pickle
import numpy as np, pandas as pd
sys.path.insert(0, "/home/it/sniper-studies/sniper-plan1110/playbook")
import floorsim as fsm
D = "/home/it/sniper-data/plan1110/playbook"
out, mints = sys.argv[1], sys.argv[2:]
F = pd.read_parquet(D + "/feat.parquet").set_index("mint").loc[mints]
C = pickle.load(open(D + "/cand.pkl", "rb"))
RULES = [("TP", 0.2), ("H", 6), ("H", 20)]
SIZES = (0.25, 0.5, 1.0)
P = {x: pd.read_parquet(f"{D}/floor_x{x}.parquet") for x in SIZES}


def one(tk, j, x):
    t = tk.T[j]
    if t["vsol"] > 33.0 + 1e-9:
        return dict(fill=False, tp=-fsm.PRE_TX, h6=-fsm.PRE_TX, h20=-fsm.PRE_TX)
    q = fsm.q_of(t, x)
    o = fsm.exits(tk, j, x, q, RULES)
    p = {r: fsm.pnl(g, inc, x, fsm.PRE_TX) for r, (g, inc, h) in o.items()}
    return dict(fill=True, tp=p[("TP", 0.2)], h6=p[("H", 6)], h20=p[("H", 20)])


res = {}; worst = 0.0
for m, f in F.iterrows():
    tk = fsm.Tok(C[m]); xs, xi = int(f.x_s), int(f.x_i)
    r = dict(x_s=xs, x_i=xi, paper={}, models={})
    for x in SIZES:
        acc = {"tp": [], "h6": [], "h20": []}; fills = 0
        for dr in fsm.DRAWS:
            o = one(tk, fsm.entry_idx(tk, xs, xi, "pre", dr), x)
            fills += o["fill"]
            for k in acc:
                acc[k].append(o[k])
        pp = dict(fill=fills / len(fsm.DRAWS), **{k: float(np.mean(v)) for k, v in acc.items()})
        r["paper"][str(x)] = pp
        q = P[x][(P[x].mint == m) & (P[x]["mode"] == "pre")].set_index("rule").pnl
        study = dict(tp=q.get("TP0.2"), h6=q.get("H6"), h20=q.get("H20"))
        d = max(abs(pp[k] - study[k]) for k in study if study[k] is not None)
        worst = max(worst, d)
        r["paper"][str(x)]["study"] = study
        for name, j in [(f"k{k}", tk.before(xs, xi + k)) for k in (1, 5, 20, 50, 100)] + [("eos", tk.end_of(xs)), ("ns", tk.end_of(xs + 1))]:
            r["models"].setdefault(name, {})[str(x)] = one(tk, j, x)
    res[m] = r
    print(m[:8], "paper 1.0 tp %+.5f (study %+.5f) fill %.2f | k20 %s" % (r["paper"]["1.0"]["tp"], r["paper"]["1.0"]["study"]["tp"], r["paper"]["1.0"]["fill"], r["models"]["k20"]["1.0"]))
json.dump(res, open(out, "w"), indent=1)
print("max |floorsim reproduction - floor_x parquet| =", worst)
