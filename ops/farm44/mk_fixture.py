#!/usr/bin/env python3
"""dip44 FARM shadow: the offline replay fixture. For a few farm tokens of the playbook study (feat.parquet: create slot, exit slot) every
raw collector tape line (/data/tapes/collect/{run_*,backfill_*}/txs/txs_*.jsonl.gz) that touches the mint, from its create slot to exit + 80
slots, reduced to what the engine sees on its executed feed: s, i, t (unix s), sig, signers, cup, tips, ev (pump Trade/Create events only).
Read-only on the tape. Usage: mk_fixture.py OUT.jsonl MINT [MINT ...]"""
import sys, os, glob, gzip, json, base64
import pandas as pd
D = "/home/it/sniper-data/plan1110/playbook"
TD = bytes.fromhex("bddb7fd34ee661ee"); CD = bytes([27, 114, 169, 77, 222, 235, 99, 118])
out, mints = sys.argv[1], sys.argv[2:]


def b64(e):
    try:
        return base64.b64decode(e + "=" * (-len(e) % 4))
    except Exception:
        return b""

F = pd.read_parquet(D + "/feat.parquet").set_index("mint").loc[mints]
roots = sorted(glob.glob("/data/tapes/collect/run_*") + glob.glob("/data/tapes/collect/backfill_*"))
files = sorted({p for rd in roots for p in glob.glob(rd + "/txs/txs_*.jsonl.gz")})
want = {}
for m, f in F.iterrows():
    t0 = int(f.bt0); t1 = t0 + int((f.x_age + 90) * 0.4) + 20 + 3 * 3600   # the collector can lag the chain by over an hour (file names = its clock)
    want[m] = (int(f.s0), int(f.x_s) + 80, t0, t1)
seen = set(); rows = []
for p in files:
    st = int(os.path.basename(p)[4:14])
    ms = [m for m, (_, _, t0, t1) in want.items() if st + 330 >= t0 - 5 and st <= t1]
    if not ms:
        continue
    try:
        with gzip.open(p, "rt") as fh:
            for line in fh:
                hit = [m for m in ms if m in line]
                if not hit or '"ev":["' not in line:
                    continue
                r = json.loads(line)
                if r.get("err") is not None:
                    continue
                s0, s1, _, _ = want[hit[0]]
                if not (s0 <= r["s"] <= s1) or (r["s"], r["i"]) in seen:
                    continue
                ev = [e for e in r["ev"] if b64(e)[:8] in (TD, CD)]
                if not ev:
                    continue
                seen.add((r["s"], r["i"]))
                rows.append(dict(s=r["s"], i=r["i"], t=r.get("bt") or 0, sig=r["sig"], signers=r.get("signers") or [], cup=r.get("cup"), tips=r.get("tips") or [], ev=ev))
    except EOFError:
        pass
rows.sort(key=lambda r: (r["s"], r["i"]))
with open(out, "w") as fh:
    for r in rows:
        fh.write(json.dumps(r, separators=(",", ":")) + "\n")
print("lines", len(rows), "mints", len(mints))
