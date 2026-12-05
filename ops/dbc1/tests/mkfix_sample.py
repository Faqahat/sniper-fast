"""The committed test sample (src/bin/dbc_bot/testdata) cut from the full fixtures (mkfix_cfg.py, then mkfix.py), plus the
sample tape slice and its creations in both directories.
Usage: python3 -I mkfix_sample.py FULL_DIR SAMPLE_DIR [tape dir ...]"""
import sys, os, json, gzip, random, shutil, base64, collections, glob
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
import dbc1_lib as L
dbc = L.dbc
FULL, OUT = sys.argv[1], sys.argv[2]
tapes = sys.argv[3:] or ["/data/tapes/dbc/backfill/txs", "/data/tapes/dbc/live/txs"]
os.makedirs(OUT, exist_ok=True)
random.seed(7)
rd = lambda n: [json.loads(l) for l in open(f"{FULL}/{n}")]
CFG = L.load_configs(f"{FULL}/configs_raw.jsonl")
need = set()
# ---- the tape slice: the smallest bucket with at least 3 creations, one of them passing the filter, and a dev buy
best = None
for f in L.tape_files(tapes):
    sz = os.path.getsize(f)
    if sz > 420_000 or sz < 60_000:
        continue
    cr = []
    for slot, idx, sig, t in L.read_tape([f]):
        p = dbc.parse_tx(t)
        if p["err"] is not None:
            continue
        for d in p["dbc"]:
            if d.get("ix", "").startswith("initialize_virtual_pool"):
                a = d["accs"]
                c = CFG.get(a[0])
                cr.append(dict(sig=sig, slot=slot, idx=idx, name=d["ix"], depth=d["depth"], config=a[0], creator=a[2], base_mint=a[3], quote_mint=a[4], pool=a[5],
                               payer=(a[10] if d["ix"].endswith("spl_token") else a[8]), passes=(c is not None and not L.decide(c, a[3])[1]),
                               dev_buy=any(x.get("ix") in ("swap", "swap2") for x in p["dbc"])))
    npass = sum(1 for c in cr if c["passes"])
    if len(cr) >= 3 and npass >= 1 and any(c["dev_buy"] for c in cr):
        score = (npass >= 2, -sz)
        if best is None or score > best[0]:
            best = (score, f, cr)
_, tape, cr = best
print("tape slice", tape, os.path.getsize(tape), "creations", len(cr), "passing", sum(1 for c in cr if c["passes"]))
for d in (FULL, OUT):
    shutil.copy(tape, f"{d}/tape_sample.jsonl.gz")
    with open(f"{d}/creations.jsonl", "w") as fh:
        for c in cr:
            fh.write(json.dumps(c) + "\n")
# every config the slice touches (creations, swaps) must be in the sample
for slot, idx, sig, t in L.read_tape([tape]):
    for d in dbc.parse_tx(t)["dbc"]:
        if d.get("config"): need.add(d["config"])
        if d.get("ix", "").startswith("initialize_virtual_pool") or d.get("ix", "").startswith("create_config"): need.add(d["accs"][0])
# ---- swaps: the rare kinds in full, the rest at random
S = rd("swaps.jsonl")
def take(rows, n): return random.sample(rows, min(n, len(rows)))
sched = [r for r in S if (CFG[r["config"]]["second_factor"] != 0 and CFG[r["config"]]["base_fee_mode"] < 2)]
pick = {}
for grp, n in (([r for r in S if r["mode"] != 0], 80), ([r for r in S if r["elig"]], 80), ([r for r in S if r["dyn"]], 40), (sched, 150), ([r for r in S if r["ref"]], 40),
               ([r for r in S if r["dir"] == 0], 150), (S, 300)):
    for r in take(grp, n): pick[r["sig"] + r["pool"]] = r
with open(f"{OUT}/swaps.jsonl", "w") as fh:
    for r in pick.values():
        fh.write(json.dumps(r) + "\n"); need.add(r["config"])
print("swaps", len(pick))
# ---- instructions
I = rd("ixs.jsonl")
pick = {}
T22 = "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb"
for grp, n in (([r for r in I if r["version"] == "1"], 50), ([r for r in I if r["accs"][10][0] == T22], 60), ([r for r in I if len(r["accs"]) > 15], 40), ([r for r in I if r["ix"] == "swap"], 50),
               ([r for r in I if r["accs"][12][0] != dbc.DBC], 30), ([r for r in I if not r["ok"]], 30), (I, 120)):
    for r in take(grp, n): pick[r["sig"] + r["data"]] = r
with open(f"{OUT}/ixs.jsonl", "w") as fh:
    for r in pick.values(): fh.write(json.dumps(r) + "\n")
print("ixs", len(pick))
# ---- class and filter references
C = rd("class_ref.jsonl")
by = collections.defaultdict(list)
for r in C: by[r["cls"]].append(r)
with open(f"{OUT}/class_ref.jsonl", "w") as fh:
    for k in "ABC":
        for r in take(by[k], 80):
            fh.write(json.dumps(r) + "\n"); need.add(r["config"])
F = rd("filter_ref.jsonl")
with open(f"{OUT}/filter_ref.jsonl", "w") as fh:
    for grp, n in (([r for r in F if r["passes"]], 80), ([r for r in F if not r["universe"]], 60), ([r for r in F if r["universe"] and not r["r5"]], 80)):
        for r in take(grp, n):
            fh.write(json.dumps(r) + "\n"); need.add(r["config"])
# ---- the configs all of the above name
n = 0
with open(f"{OUT}/configs_raw.jsonl", "w") as fa:
    for l in open(f"{FULL}/configs_raw.jsonl"):
        if json.loads(l)["k"] in need: fa.write(l); n += 1
with open(f"{OUT}/configs_ref.jsonl", "w") as fb:
    for l in open(f"{FULL}/configs_ref.jsonl"):
        if json.loads(l)["k"] in need: fb.write(l)
print("configs", n, "of", len(need), "named")
os.system(f"du -sh {OUT}; ls -la {OUT}")
