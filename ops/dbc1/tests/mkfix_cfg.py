"""Raw PoolConfig accounts for tests: the study's cached getMultipleAccounts answers (no network) + configs seen on the
recorder tape that the study table lacks (one or two public-RPC getMultipleAccounts calls, cached under scratch/rpc)."""
import sys, os, json, zlib, sqlite3, hashlib, base64, pickle, time, urllib.request
STUDY = "/home/it/sniper-studies/sniper-meteora-dbc-1205"
sys.path.insert(0, STUDY + "/src")
import pandas as pd
OUT = "/home/it/sniper-handoff/dbc1/scratch/fixtures"; os.makedirs(OUT, exist_ok=True)
RPCD = "/home/it/sniper-handoff/dbc1/scratch/rpc"
P = pd.read_parquet(f"{STUDY}/data/pools.parquet")
keys = list(P.config.value_counts().index)
d = sqlite3.connect(f"file:{STUDY}/cache/rpc.sqlite?mode=ro", uri=True)
raw = {}
miss = 0
for i in range(0, len(keys), 100):
    ch = keys[i:i + 100]
    k = hashlib.sha1(json.dumps(["getMultipleAccounts", [ch, {"encoding": "base64", "commitment": "finalized"}]], sort_keys=True).encode()).hexdigest()
    row = d.execute("SELECT v FROM kv WHERE k=?", (k,)).fetchone()
    if not row: miss += 1; continue
    r = json.loads(zlib.decompress(row[0]))
    for kk, a in zip(ch, r["value"]):
        if a: raw[kk] = a["data"][0]
print("study cache: configs", len(raw), "missing chunks", miss)
D = pickle.load(open("/home/it/sniper-handoff/dbc1/scratch/explore2.pkl", "rb"))
want = sorted(set(c["accs"][0] for c in D["creations"]) | set(x["accs"][0] for x in D["cfg_creates"]))
need = [k for k in want if k not in raw]
print("tape configs", len(want), "not in study cache", len(need))
cache = f"{RPCD}/gma_tape_cfgs.json"
got = json.load(open(cache)) if os.path.exists(cache) else {}
todo = [k for k in need if k not in got]
for i in range(0, len(todo), 100):
    ch = todo[i:i + 100]
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "getMultipleAccounts", "params": [ch, {"encoding": "base64", "commitment": "finalized"}]}).encode()
    req = urllib.request.Request("https://api.mainnet-beta.solana.com", data=body, headers={"Content-Type": "application/json", "User-Agent": "Mozilla/5.0"})
    r = json.loads(urllib.request.urlopen(req, timeout=40).read())
    for kk, a in zip(ch, r["result"]["value"]):
        got[kk] = [a["data"][0], a["owner"], a["space"]] if a else None
    json.dump(got, open(cache, "w"))
    time.sleep(2.5)
n_add = 0
for k in need:
    a = got.get(k)
    if a and a[1] == "dbcij3LWUppWqq96dh6gJWwBifmcGfLSB5D4DuSMaqN":
        raw[k] = a[0]; n_add += 1
    else:
        print("  not a config account:", k, a and a[1:], )
print("added from public RPC", n_add, "total", len(raw))
import collections
print("sizes", collections.Counter(len(base64.b64decode(v)) for v in raw.values()))
with open(f"{OUT}/configs_raw.jsonl", "w") as f:
    for k in sorted(raw): f.write(json.dumps({"k": k, "d": raw[k]}) + "\n")
