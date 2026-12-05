"""Test fixtures for dbc_bot from the recorder tape and the study tables (no network).
 swaps.jsonl     one line per successful DBC swap whose pre-swap state is known: inputs, the on-chain event (truth), the study's
                 Python reference (curve.py / feemodel.py) for the same swap
 ixs.jsonl       recorded top-level swap / swap2 instructions (data + account metas with the transaction's signer/writable flags)
 creations_all.jsonl every pool creation dbc.py finds on the tape
 class_ref.jsonl config -> class A/B/C as t04_census.py (pools2.parquet), with the study's fee0 / fee_end / flat
 filter_ref.jsonl launch -> universe + R5 as t22_snipe_select.py (launches.parquet)
 configs_ref.jsonl cfg.dec_config of every raw config
Usage: python3 -I mkfix.py OUT_DIR [tape files...]"""
import sys, os, gzip, json, glob, base64, collections, random, struct
STUDY = "/home/it/sniper-studies/sniper-meteora-dbc-1205"
sys.path.insert(0, STUDY + "/src")
import numpy as np, pandas as pd
import dbc
from curve import Curve
from feemodel import base_fee
sys.modules.setdefault("rpc", type(sys)("rpc")); sys.modules["rpc"].rpc = None
from cfg import dec_config
OUT = sys.argv[1]; os.makedirs(OUT, exist_ok=True)
files = sys.argv[2:] or (sorted(glob.glob("/data/tapes/dbc/backfill/txs/*.gz")) + sorted(glob.glob("/data/tapes/dbc/live/txs/*.gz")))
RAW = {}
for l in open("/home/it/sniper-handoff/dbc1/scratch/fixtures/configs_raw.jsonl"):
    j = json.loads(l); RAW[j["k"]] = base64.b64decode(j["d"])
CFG = {k: dec_config(v) for k, v in RAW.items()}
with open(f"{OUT}/configs_ref.jsonl", "w") as f:
    for k in sorted(CFG):
        c = dict(CFG[k]); c["curve"] = [[str(a), str(b)] for a, b in c["curve"]]
        for kk in ("mig_sqrt_price", "sqrt_start_price"): c[kk] = str(c[kk])
        c["k"] = k
        f.write(json.dumps(c) + "\n")
P = pd.read_parquet(f"{STUDY}/data/pools2.parquet")
ACT = dict(zip(P.pool, P.activation.astype("int64")))
# ---- class / filter references (study tables)
pc = P.drop_duplicates("config")
with open(f"{OUT}/class_ref.jsonl", "w") as f:
    for r in pc.itertuples():
        f.write(json.dumps(dict(config=r.config, cls=r.cls, fee0=float(r.fee0), fee_end=float(r.fee_end), flat5=bool((r.fee0 <= 0.05) and (r.fee0 == r.fee_end)), quote=r.quote)) + "\n")
L = pd.read_parquet(f"{STUDY}/data/launches.parquet")
WSOL = dbc.WSOL
L = L[(L.cls == "C") & (L.quote == WSOL)].merge(P.drop_duplicates("mint")[["mint", "tfee_bps"]], on="mint", how="left")
L["flat"] = (L.fee0 <= 0.05) & (L.fee0 == L.fee_end)
L["bags"] = L.mint.str.endswith("BAGS").astype(int)
L["r5"] = (L.bags == 0) & (L.tok_type == 0) & (L.dyn == 0) & (L.tfee_bps.fillna(0) == 0)
with open(f"{OUT}/filter_ref.jsonl", "w") as f:
    for r in L.itertuples():
        f.write(json.dumps(dict(mint=r.mint, config=r.config, universe=bool(r.flat), r5=bool(r.r5), passes=bool(r.flat and r.r5), tok_type=int(r.tok_type))) + "\n")
print("class_ref", len(pc), "filter_ref", len(L), "pass", int((L.flat & L.r5).sum()))
# ---- tape pass
rows = []
seen = set()
for fn in files:
    for line in gzip.open(fn, "rt"):
        r = json.loads(line)
        if r["sig"] in seen or r["tx"] is None: continue
        seen.add(r["sig"])
        rows.append((r["tx"]["slot"], r["tx"].get("transactionIndex") or 0, r))
rows.sort(key=lambda x: (x[0], x[1]))
print("tape txs", len(rows))
SYSVAR_IX = "Sysvar1nstructions1111111111111111111111111"
state = {}          # pool -> dict(s=sqrt price, act=activation point, has_swap, config)
fs = open(f"{OUT}/swaps.jsonl", "w"); fi = open(f"{OUT}/ixs.jsonl", "w"); fc = open(f"{OUT}/creations_all.jsonl", "w")
ns = ni = nc = 0
for slot, idx, r in rows:
    t = r["tx"]; msg = t["transaction"]["message"]; meta = t["meta"] or {}
    la = meta.get("loadedAddresses") or {}
    keys = msg["accountKeys"] + la.get("writable", []) + la.get("readonly", [])
    hdr = msg["header"]; nst = len(msg["accountKeys"]); nsig = hdr["numRequiredSignatures"]
    def flags(i):
        signer = i < nsig
        if i < nsig: w = i < nsig - hdr["numReadonlySignedAccounts"]
        elif i < nst: w = i < nst - hdr["numReadonlyUnsignedAccounts"]
        else: w = i < nst + len(la.get("writable", []))
        return signer, w
    ok = meta.get("err") is None
    p = dbc.parse_tx(t)
    # top-level instruction walk (for ix fixtures and the same-tx init test)
    init_pools_before = set()
    top = []
    for oi, ix in enumerate(msg["instructions"]):
        pid = keys[ix["programIdIndex"]]
        data = dbc.b58d(ix["data"]) if ix.get("data") else b""
        if pid != dbc.DBC: top.append(None); continue
        name = dbc.IX.get(data[:8])
        accs = [keys[a] for a in ix["accounts"]]
        top.append((name, accs, data, set(init_pools_before)))
        if name and name.startswith("initialize_virtual_pool") and len(accs) > 5:
            init_pools_before.add(accs[5])
            if ok:
                ev = [x for x in p["dbc"] if x.get("ev") == "init" and x.get("pool") == accs[5]]
                act = ev[0]["activation_point"] if ev else None
                c = CFG.get(accs[0])
                state[accs[5]] = dict(s=(c["sqrt_start_price"] if c else None), act=act, has_swap=False, config=accs[0], created=True)
                fc.write(json.dumps(dict(sig=r["sig"], slot=slot, idx=idx, bt=t.get("blockTime"), name=name, depth=1, config=accs[0], creator=accs[2], base_mint=accs[3], quote_mint=accs[4], pool=accs[5],
                                         base_vault=accs[6], quote_vault=accs[7], payer=(accs[10] if name.endswith("spl_token") else accs[8]), activation=act, version=str(t.get("version")),
                                         n_keys=len(keys))) + "\n"); nc += 1
        if name in ("swap", "swap2") and len(accs) >= 15:
            a = [[keys[j], *flags(j)] for j in ix["accounts"]]
            fi.write(json.dumps(dict(sig=r["sig"], slot=slot, ok=ok, version=str(t.get("version")), ix=name, data=data.hex(), accs=a, fee_payer=keys[0])) + "\n"); ni += 1
    # creations done by CPI (depth 2): dbc.py still finds them
    for d in p["dbc"]:
        if d.get("ix", "").startswith("initialize_virtual_pool") and d["depth"] > 1 and ok:
            accs = d["accs"]; ev = [x for x in p["dbc"] if x.get("ev") == "init" and x.get("pool") == accs[5]]
            act = ev[0]["activation_point"] if ev else None
            c = CFG.get(accs[0])
            state[accs[5]] = dict(s=(c["sqrt_start_price"] if c else None), act=act, has_swap=False, config=accs[0], created=True)
            fc.write(json.dumps(dict(sig=r["sig"], slot=slot, idx=idx, bt=t.get("blockTime"), name=d["ix"], depth=d["depth"], config=accs[0], creator=accs[2], base_mint=accs[3], quote_mint=accs[4], pool=accs[5],
                                     base_vault=accs[6], quote_vault=accs[7], payer=(accs[10] if d["ix"].endswith("spl_token") else accs[8]), activation=act, version=str(t.get("version")), n_keys=len(keys))) + "\n"); nc += 1
    if not ok: continue
    # swaps in execution order: pair each swap ix with the swap2 event that follows it
    cur = None
    for d in p["dbc"]:
        if d.get("ix") in ("swap", "swap2", "swap2_with_transfer_hook"):
            cur = d
        elif d.get("ev") == "swap2" and cur is not None:
            e = d; pool = e["pool"]; st = state.get(pool)
            c = CFG.get(e["config"])
            if st is None:
                st = state[pool] = dict(s=None, act=ACT.get(pool), has_swap=True, config=e["config"], created=False)
            if c is not None and st["s"] is not None and st["act"] is not None:
                act_type = c["activation_type"]
                point = slot if act_type == 0 else e["ts"]
                # first-swap-min-fee eligibility (process_swap.rs): flag on, first swap, top-level swap after the init ix of this pool in the same tx, no referral, sysvar passed
                tix = top[cur["outer"]] if cur["depth"] == 1 else None
                elig = bool(c["first_swap_min_fee"] == 1 and not st["has_swap"] and tix is not None and pool in tix[3] and not e["ref"] and SYSVAR_IX in tix[1][15:])
                s0 = int(st["s"])
                cv = Curve(c)
                fee_units = e["trading_fee"] + e["protocol_fee"] + e["referral_fee"]
                collect0 = c["collect_fee_mode"] == 0
                if e["dir"] == 1:
                    q_curve = e["in_excl"] if collect0 else e["in_incl"]
                    py_out, py_s, _ = cv.buy(float(s0), q_curve)
                    act_out = e["out"] if collect0 else e["out"] + fee_units
                    gross = e["in_incl"] if collect0 else e["out"] + fee_units
                else:
                    py_out, py_s = cv.sell(float(s0), e["in_incl"])
                    act_out = e["out"] + fee_units
                    gross = e["out"] + fee_units
                el = point - st["act"]
                fs.write(json.dumps(dict(sig=r["sig"], slot=slot, pool=pool, config=e["config"], dir=e["dir"], ref=int(e["ref"]), a0=e["a0"], a1=e["a1"], mode=e["mode"], elig=elig, s0=str(s0), act=st["act"], point=point,
                                         ix=cur["ix"], depth=cur["depth"], dyn=c["dyn_init"], created=st["created"],
                                         ev=dict(in_incl=e["in_incl"], in_excl=e["in_excl"], left=e["left"], out=e["out"], s1=str(e["sqrt_price"]), tfee=e["trading_fee"], pfee=e["protocol_fee"], rfee=e["referral_fee"], qres=e["quote_reserve"]),
                                         py=dict(out=py_out, s1=py_s, act_out=act_out, fee=base_fee(c, el), fee_act=(fee_units / gross if gross else None)))) + "\n"); ns += 1
            st["s"] = e["sqrt_price"]; st["has_swap"] = True
            cur = None
fs.close(); fi.close(); fc.close()
print("swaps", ns, "ixs", ni, "creations", nc)
