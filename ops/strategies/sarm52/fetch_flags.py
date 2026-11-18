#!/usr/bin/env python3
"""dip52-sarm step 2: Mayhem flag (bonding-curve account byte 81 == 1) for every mint of the replayed policy windows that the
shadow's own cache (~/sniper-data/mayhem/cont_flags.json, read-only) does not have. Same public read as the shadow's mayhem_split.py
(getMultipleAccounts, 1-byte data slice, 100 mints per call). Cache: engine_port/out/flags_extra.json (resumable).
run with the venv that has solders: ~/sniper-psnipe/.venv/bin/python fetch_flags.py"""
import json, time, urllib.request, base64, os, glob
import pandas as pd
from solders.pubkey import Pubkey
PUMP = Pubkey.from_string("6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P")
O = '/home/it/sniper-studies/sniper-sarm-shadow/engine_port/out/'; CF = O + 'flags_extra.json'
def rpc(p):
    b = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "getMultipleAccounts", "params": p}).encode()
    for k in range(8):
        try: return json.load(urllib.request.urlopen(urllib.request.Request("https://api.mainnet-beta.solana.com", b, {"content-type": "application/json", "user-agent": "curl/8"}), timeout=30))["result"]["value"]
        except Exception: time.sleep(2 + 2 * k)
base = json.load(open('/home/it/sniper-data/mayhem/cont_flags.json'))
flag = json.load(open(CF)) if os.path.exists(CF) else {}
mints = set()
for f in glob.glob(O + 'win_*.parquet'): mints |= set(pd.read_parquet(f, columns=['mint']).mint)
todo = sorted(m for m in mints if base.get(m) is None and flag.get(m) is None)
print('mints', len(mints), 'to read', len(todo), flush=True)
for i in range(0, len(todo), 100):
    ch = todo[i:i + 100]
    pd_ = [str(Pubkey.find_program_address([b"bonding-curve", bytes(Pubkey.from_string(m))], PUMP)[0]) for m in ch]
    v = rpc([pd_, {"encoding": "base64", "dataSlice": {"offset": 81, "length": 1}}])
    if v is None: print('read failed at', i, flush=True); continue
    for m, a in zip(ch, v):
        flag[m] = None if a is None else (base64.b64decode(a["data"][0])[:1] == b"\x01")
    if (i // 100) % 10 == 0:
        json.dump(flag, open(CF + ".tmp", "w")); os.replace(CF + ".tmp", CF); print(i, len(flag), flush=True)
    time.sleep(1.2)
json.dump(flag, open(CF + ".tmp", "w")); os.replace(CF + ".tmp", CF)
print('done', len(flag), 'true', sum(1 for v in flag.values() if v is True), 'none', sum(1 for v in flag.values() if v is None))
