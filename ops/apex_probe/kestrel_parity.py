#!/usr/bin/env python3
"""KESTREL-Lite parity: the probe's tape replay (apex_probe --kestrel-parity OUT.bin) vs the study.
  features : /home/it/sniper-data/launchbest-1217/mw/cache/hon/feats_honest.parquet (+ meta_honest.parquet for mint / cs / nonsol)
  scores   : /home/it/sniper-data/launchbest-1217/test_scores_B.parquet  S_EVh (pick = S_EVh >= 0) on the test window
Compared on float32 (the model's input type; NaN == NaN). Per feature: exact-match share; per launch: score abs diff, pick agreement.
usage: kestrel_parity.py OUT.bin [--from-slot S] [--report FILE.md] [--examples N]"""
import sys, json, numpy as np, pandas as pd
a = sys.argv[1:]
def opt(k, d):
    if k in a: i = a.index(k); v = a[i + 1]; del a[i:i + 2]; return v
    return d
FROM = int(opt("--from-slot", "0")); REP = opt("--report", None); NEX = int(opt("--examples", "5"))
HON = "/home/it/sniper-data/launchbest-1217/mw/cache/hon"; DATA = "/home/it/sniper-data/launchbest-1217"
spec = json.load(open(DATA + "/B_model_spec.json")); F = [f for f in spec["features"] if not f.startswith("sh_")]
raw = open(a[0], "rb").read()
assert raw[:8] == b"KPAR0001"; nf = int(np.frombuffer(raw[8:12], np.uint32)[0]); assert nf == len(F) == 122
dt = np.dtype([("mint", "S44"), ("cs", "<u8"), ("ci", "<u4"), ("kf", "<u8"), ("score", "<f8"), ("x", "<f4", (nf,))])
R = np.frombuffer(raw[12:], dt)
print("probe records", len(R))
X = pd.read_parquet(HON + "/feats_honest.parquet"); MT = pd.read_parquet(HON + "/meta_honest.parquet", columns=["mint", "cs", "ci", "nonsol", "bt"])
X["mint"] = MT.mint.values; X["nonsol"] = MT.nonsol.values; X["bt"] = MT.bt.values; X["cs_py"] = MT.cs.values
X = X.drop_duplicates("mint").set_index("mint")
pm = np.array([m.rstrip(b"\0").decode() for m in R["mint"]])
P = pd.DataFrame(R["x"], columns=F); P["mint"] = pm; P["cs"] = R["cs"]; P["score"] = R["score"]
P = P.drop_duplicates("mint").set_index("mint")
both = P.index.intersection(X.index)
only_p = len(P.index.difference(X.index)); only_x = len(X.index.difference(P.index))
sel = both[(P.loc[both, "cs"].values >= FROM)]
print(f"launches: study {len(X)} probe {len(P)} common {len(both)} (only probe {only_p}, only study {only_x}); compared from slot {FROM}: {len(sel)}")
A = P.loc[sel, F].values.astype(np.float32); B = X.loc[sel, F].values.astype(np.float32)
eq = (A == B) | (np.isnan(A) & np.isnan(B))
L = []
L.append(f"# KESTREL-Lite parity (probe tape replay vs study feats_honest)\n\nlaunches compared: {len(sel)} (study {len(X)}, probe {len(P)}, only-probe {only_p}, only-study {only_x}); from slot {FROM}\n")
L.append("| feature | exact share | mismatches | example (probe vs study) |\n|---|---|---|---|")
worst = []
for j, f in enumerate(F):
    m = ~eq[:, j]; share = 1 - m.mean()
    ex = ""
    if m.any():
        k = np.where(m)[0][:1]
        ex = "; ".join(f"{sel[i][:8]} {A[i, j]!r} vs {B[i, j]!r}" for i in k)
    worst.append((share, f))
    L.append(f"| {f} | {share:.6f} | {int(m.sum())} | {ex} |")
allok = eq.all(1)
L.append(f"\nlaunches with ALL 122 features equal: {allok.mean():.6f} ({int(allok.sum())} of {len(sel)})\n")
# scores on the test window
S = pd.read_parquet(DATA + "/test_scores_B.parquet").drop_duplicates("mint").set_index("mint")
ts = S.index.intersection(P.index)
ps = P.loc[ts, "score"].values; ss = S.loc[ts, "S_EVh"].values
pick_p = ps >= 0; pick_s = ss >= 0
d = np.abs(ps - ss)
L.append(f"## Score / pick on the study's test set ({len(ts)} of {len(S)} test launches found in the replay)\n")
L.append(f"- pick decision match: {np.mean(pick_p == pick_s):.6f} ({int((pick_p == pick_s).sum())} of {len(ts)}); study picks {int(pick_s.sum())}, probe picks {int(pick_p.sum())}, both {int((pick_p & pick_s).sum())}")
L.append(f"- score |diff|: exact {np.mean(d == 0):.4f}, <1e-9 {np.mean(d < 1e-9):.4f}, <1e-6 {np.mean(d < 1e-6):.4f}, max {d.max():.6g}")
mis = np.where(pick_p != pick_s)[0]
for i in mis[:NEX]:
    m = ts[i]; jj = np.where(~(((P.loc[m, F].values.astype(np.float32) == X.loc[m, F].values.astype(np.float32)) | (np.isnan(P.loc[m, F].values.astype(np.float32)) & np.isnan(X.loc[m, F].values.astype(np.float32))))))[0]
    L.append(f"  - {m}: probe {ps[i]:+.4f} study {ss[i]:+.4f}; differing features: " + ", ".join(f"{F[k]} {P.loc[m, F[k]]!r}/{X.loc[m, F[k]]!r}" for k in jj[:6]))
# test set feature parity
tsel = ts
A2 = P.loc[tsel, F].values.astype(np.float32); B2 = X.loc[tsel, F].values.astype(np.float32)
eq2 = (A2 == B2) | (np.isnan(A2) & np.isnan(B2))
L.append(f"\ntest-set launches with all 122 features equal: {eq2.all(1).mean():.6f}; features below 99% on the test set: " +
         ", ".join(f"{F[j]} {eq2[:, j].mean():.4f}" for j in range(len(F)) if eq2[:, j].mean() < 0.99))
txt = "\n".join(L); print(txt)
if REP: open(REP, "w").write(txt + "\n")
