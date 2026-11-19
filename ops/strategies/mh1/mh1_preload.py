#!/usr/bin/env python3
"""dip53 MH1 preload builder [read-only on its inputs]: the engine's book state for the Mayhem tokens that are alive at a start, so the
arm rule is not blind for the first minutes (it needs the agent's trade count >= 10, the token seen >= 60 slots and the real SOL reserve).

Per Mayhem token (a token the agent has traded) seen in the last --keep-slots slots of the given collector runs:
  [first_slot, last_slot, agent trades, last agent trade slot, virtual SOL, virtual tokens, real SOL]   (the state after its newest trade)
OUTPUT: {"mh1_books": 1, "slot": newest slot, "books": {mint: [...]}, "src": ...}   -> src/mh1.rs preload_json()

usage: mh1_preload.py --out /root/dip/mh1_preload_rNN.json --runs /data/tapes/collect/run_20261118_1745 [more runs] [--last-chunks 40] [--keep-slots 100000] [--nw 4]
  Build it right before the start from the newest run; --last-chunks 40 (about 3.3 hours) is enough for the trade counts of live tokens
  (40 agent trades per token at the median) and takes ~20 s with 4 workers."""
import argparse, base64, glob, gzip, json, os, struct, time
from multiprocessing import Pool
B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
DISC = bytes.fromhex("bddb7fd34ee661ee"); AGENT_SIGNER = "Gygj9QQby4j2jryqyqBHvLP7ctv2SaANgh4sCb69BUpA"
def b58(b):
    n = int.from_bytes(b, "big"); s = ""
    while n: n, r = divmod(n, 58); s = B58[r] + s
    return "1" * (len(b) - len(b.lstrip(b"\0"))) + s
AGENT_USER = None
def one(path):
    """-> {mint bytes: [first (s, i), last (s, i), agn, last_ag_slot, v, k, r]} of one chunk (chain order inside the chunk)"""
    d = {}
    try:
        with gzip.open(path, "rb") as f:
            for line in f:
                if b'"ev":null' in line or b'"ev": null' in line: continue
                try: r = json.loads(line)
                except Exception: continue
                if r.get("err") is not None or not r.get("ev"): continue
                ag = (r.get("signers") or [""])[0] == AGENT_SIGNER
                for e in r["ev"]:
                    try: raw = base64.b64decode(e)
                    except Exception: continue
                    if raw[:8] != DISC or len(raw) < 121: continue
                    tok, = struct.unpack_from("<Q", raw, 48)
                    if raw[56] not in (0, 1) or tok == 0: continue
                    vs, vt, rs = struct.unpack_from("<QQQ", raw, 97)
                    if vs == 0: continue
                    pos = (r["s"], r["i"]); x = d.get(raw[8:40])
                    if x is None: x = d[raw[8:40]] = [pos, pos, 0, 0, vs, vt, rs]
                    if pos < x[0]: x[0] = pos
                    if pos >= x[1]: x[1] = pos; x[4] = vs; x[5] = vt; x[6] = rs
                    if ag: x[2] += 1; x[3] = max(x[3], r["s"])
    except (EOFError, OSError): pass
    return d
if __name__ == "__main__":
    ap = argparse.ArgumentParser(); ap.add_argument("--out", required=True); ap.add_argument("--runs", nargs="+", required=True); ap.add_argument("--last-chunks", type=int, default=40)
    ap.add_argument("--keep-slots", type=int, default=100000); ap.add_argument("--nw", type=int, default=4); a = ap.parse_args()
    fs = []
    for rd in a.runs: fs += [f for f in sorted(glob.glob(rd + "/txs/txs_*.jsonl.gz")) if os.path.getmtime(f) < time.time() - 30]
    fs = sorted(fs, key=lambda p: int(os.path.basename(p).split("_")[1].split(".")[0]))[-a.last_chunks:]
    with Pool(a.nw) as p: parts = p.map(one, fs)
    B = {}
    for d in parts:
        for m, x in d.items():
            y = B.get(m)
            if y is None: B[m] = x; continue
            if x[0] < y[0]: y[0] = x[0]
            if x[1] >= y[1]: y[1] = x[1]; y[4:7] = x[4:7]
            y[2] += x[2]; y[3] = max(y[3], x[3])
    top = max((x[1][0] for x in B.values()), default=0)
    books = {b58(m): [x[0][0], x[1][0], x[2], x[3], x[4], x[5], x[6]] for m, x in B.items() if x[2] > 0 and x[1][0] + a.keep_slots >= top}
    json.dump({"mh1_books": 1, "slot": top, "books": books, "src": {"runs": a.runs, "chunks": len(fs), "built": time.time()}}, open(a.out + ".new", "w"), separators=(",", ":")); os.replace(a.out + ".new", a.out)
    print(f"chunks {len(fs)} tokens seen {len(B):,} Mayhem books written {len(books):,} newest slot {top} -> {a.out} ({os.path.getsize(a.out):,} bytes)")
