import json, sys, numpy as np, pandas as pd
DATA="/home/it/sniper-data/launchbest-1217"; HON=DATA+"/mw/cache/hon"
spec=json.load(open(DATA+"/B_model_spec.json")); F=[f for f in spec["features"] if not f.startswith("sh_")]
X=pd.read_parquet(HON+"/feats_honest.parquet"); MT=pd.read_parquet(HON+"/meta_honest.parquet",columns=["mint","nonsol"])
X["mint"]=MT.mint.values; X["nonsol"]=MT.nonsol.values; X=X.drop_duplicates("mint").set_index("mint")
R=[json.loads(l) for l in open(sys.argv[1])]; R=[r for r in R if "err" not in r and r["mint"] in X.index and r["sol_quote"] and not r["mayhem"]]
print("raw creates in the study table (SOL, non-mayhem):", len(R))
L=["| own-tx feature | exact share (float32) | mismatches |","|---|---|---|"]
for k in R[0]["own_x"]:
    a=np.array([np.float32(np.nan if r["own_x"][k] is None else r["own_x"][k]) for r in R],np.float32); b=X.loc[[r["mint"] for r in R],k].values.astype(np.float32)
    eq=(a==b)|(np.isnan(a)&np.isnan(b))
    L.append(f"| {k} | {eq.mean():.4f} | {int((~eq).sum())} |")
    for i in np.where(~eq)[0][:2]: L.append(f"|  e.g. {R[i]['mint'][:8]} | probe {a[i]!r} | study {b[i]!r} |")
print("\n".join(L)); open(sys.argv[2],"w").write("\n".join(L)+"\n")
