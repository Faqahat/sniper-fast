#!/usr/bin/env python3
"""fetch raw create txs (getTransaction json, base64 wire + meta logs) of recorded SOL non-mayhem launches from the PUBLIC
mainnet RPC (no keys), for the KESTREL own-tx feature check. usage: fetch_creates.py RUN N OUT"""
import sys, json, random, time, urllib.request
run, N, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
L = []
for l in open(f"/data/tapes/collect/{run}/launches.jsonl"):
    try: d = json.loads(l)
    except Exception: continue
    if d.get("err") is None and "InitializeMayhemState" not in (d.get("ixn") or []): L.append(d)
random.Random(11).shuffle(L)
done = set()
try:
    for l in open(out): done.add(json.loads(l)["mint"])
except FileNotFoundError: pass
o = open(out, "a"); n = len(done)
for d in L:
    if n >= N: break
    if d["mint"] in done: continue
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "getTransaction", "params": [d["sig"], {"encoding": "base64", "maxSupportedTransactionVersion": 0, "commitment": "confirmed"}]}).encode()
    for k in range(4):
        try:
            r = json.loads(urllib.request.urlopen(urllib.request.Request("https://api.mainnet-beta.solana.com", body, {"Content-Type": "application/json", "User-Agent": "kestrel-check"}), timeout=20).read())
            break
        except Exception as e:
            r = {"error": str(e)}; time.sleep(2 + 3 * k)
    res = r.get("result")
    if not res: time.sleep(0.5); continue
    o.write(json.dumps({"mint": d["mint"], "rec": d, "tx": res["transaction"][0], "logs": res["meta"].get("logMessages"), "fee": res["meta"].get("fee"),
                        "loaded": res["meta"].get("loadedAddresses"), "slot": res.get("slot"), "bt": res.get("blockTime")}) + "\n"); o.flush()
    n += 1; time.sleep(0.35)
print("fetched", n)
