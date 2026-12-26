#!/usr/bin/env python3
"""Tape access for the forensic script (read-only on /data/tapes/collect).
  launch(mint)        -> the create tx from the collector's launches.jsonl (payer = fee payer = "launcher", creator, slot, idx, bt, sig)
  covered(bt)         -> True when a collector txs file covers that unix second
  mint_txs(mint, bt0, bt1) -> the mint's pump txs on the tape (failed ones included): s, i, bt, sig, err, fee, cup, cul, signers, tips,
                         trades [(user, buy, sol, tok)], sd {wallet: lamports delta}, tb (raw)
Launch index cached at /home/it/sniper-data/plan1110/forensic/launch_index.parquet (rebuilt when a launches.jsonl is newer)."""
import os, glob, json, gzip, base64, struct, subprocess, time
import pandas as pd

ROOT = "/data/tapes/collect"
DATA = "/home/it/sniper-data/plan1110/forensic"
IDX = f"{DATA}/launch_index.parquet"
DISC = bytes.fromhex("bddb7fd34ee661ee")
B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"


def b58(b):
    n = int.from_bytes(b, "big"); s = ""
    while n:
        n, r = divmod(n, 58); s = B58[r] + s
    return "1" * (len(b) - len(b.lstrip(b"\0"))) + s


def _launch_files():
    return sorted(glob.glob(f"{ROOT}/run_*/launches.jsonl") + glob.glob(f"{ROOT}/backfill_*/launches.jsonl"))


_L = None


def launches():
    global _L
    if _L is not None:
        return _L
    fs = _launch_files()
    if os.path.exists(IDX) and all(os.path.getmtime(f) <= os.path.getmtime(IDX) for f in fs):
        _L = pd.read_parquet(IDX)
        return _L
    rows = []
    for f in fs:
        for line in open(f, errors="replace"):
            try:
                r = json.loads(line)
            except Exception:
                continue
            rows.append((r.get("mint"), r.get("slot"), r.get("idx"), r.get("bt"), r.get("sig"), r.get("payer"), r.get("creator"), r.get("user"), r.get("err") is not None))
    d = pd.DataFrame(rows, columns=["mint", "slot", "idx", "bt", "sig", "payer", "creator", "user", "err"]).sort_values(["mint", "err", "slot"])
    d = d.drop_duplicates("mint", keep="first")
    os.makedirs(DATA, exist_ok=True)
    tmp = f"{IDX}.tmp{os.getpid()}"
    d.to_parquet(tmp, index=False); os.replace(tmp, IDX)
    _L = d
    return d


_LM = None


def launch(mint):
    global _LM
    if _LM is None:
        _LM = launches().set_index("mint")
    if mint in _LM.index:
        r = _LM.loc[mint]
        return {"mint": mint, "slot": int(r.slot), "idx": int(r.idx), "bt": int(r.bt), "sig": r.sig, "payer": r.payer, "creator": r.creator, "user": r.user, "src": "tape"}
    return None


_F = None
FIDX = f"{DATA}/tape_files.json"


def _first_bt(p):
    """the data time of a txs file's first record (the file name is its WRITE time: the collector can lag by many minutes)"""
    try:
        with gzip.open(p, "rt", errors="replace") as f:
            for line in f:
                r = json.loads(line)
                if r.get("bt"):
                    return int(r["bt"]), int(r["s"])
    except Exception:
        pass
    return None


def files():
    """[(data_bt0, data_bt1, path)]: each file covers [its first record's bt, the next file's first bt) within its run dir"""
    global _F
    if _F is not None:
        return _F
    idx = json.load(open(FIDX)) if os.path.exists(FIDX) else {}
    dirs = sorted(glob.glob(f"{ROOT}/run_*/txs") + glob.glob(f"{ROOT}/backfill_*/txs"))
    out, changed = [], False
    for d in dirs:
        ps = sorted(glob.glob(f"{d}/txs_*.jsonl.gz"))
        firsts = []
        for i, p in enumerate(ps):
            k = f"{p}:{os.path.getsize(p)}"
            if k not in idx or idx[k] is None:
                if i == len(ps) - 1 and time.time() - os.path.getmtime(p) < 600:
                    v = _first_bt(p)   # the file being written: not cached
                else:
                    v = _first_bt(p); idx[k] = v; changed = True
            else:
                v = idx[k]
            firsts.append((v, p))
        for i, (v, p) in enumerate(firsts):
            if not v:
                continue
            nxt = next((firsts[j][0][0] for j in range(i + 1, len(firsts)) if firsts[j][0]), None)
            out.append((v[0], (nxt if nxt else v[0] + 900), p))
    if changed:
        os.makedirs(DATA, exist_ok=True)
        tmp = f"{FIDX}.tmp{os.getpid()}"
        json.dump(idx, open(tmp, "w")); os.replace(tmp, FIDX)
    _F = sorted(out)
    return _F


def covered(bt):
    return any(a <= bt <= b for a, b, _ in files())


def _decode(r):
    tr = []
    for e in r.get("ev") or []:
        try:
            raw = base64.b64decode(e)
        except Exception:
            continue
        if raw[:8] != DISC or len(raw) < 113:
            continue
        mint = b58(raw[8:40]); sol, tok = struct.unpack_from("<QQ", raw, 40); isb = raw[56]
        if isb not in (0, 1) or tok == 0:
            continue
        tr.append((mint, b58(raw[57:89]), bool(isb), sol, tok))
    return tr


def mint_txs(mint, bt0, bt1):
    fs = [p for a, b, p in files() if b >= bt0 and a <= bt1]
    out, seen = [], set()
    for p in fs:
        try:
            res = subprocess.run(["zgrep", "-F", mint, p], capture_output=True, text=True, errors="replace", timeout=300)
        except subprocess.TimeoutExpired:
            continue
        for line in res.stdout.splitlines():
            try:
                r = json.loads(line)
            except Exception:
                continue
            if r.get("sig") in seen:
                continue
            seen.add(r.get("sig"))
            trades = [(u, b, s, t) for m, u, b, s, t in _decode(r) if m == mint]
            out.append({"s": r["s"], "i": r["i"], "bt": r.get("bt"), "sig": r.get("sig"), "err": r.get("err"), "fee": r.get("fee"),
                        "cup": r.get("cup"), "cul": r.get("cul"), "signers": r.get("signers") or [], "tips": r.get("tips") or [],
                        "ixn": r.get("ixn") or [], "trades": trades, "sd": dict((a, v) for a, v in r.get("sd") or []), "tb": r.get("tb") or []})
    out.sort(key=lambda x: (x["s"], x["i"]))
    return out


if __name__ == "__main__":
    import sys
    d = launches()
    print(len(d), "launches indexed; bt", d.bt.min(), d.bt.max())
    if len(sys.argv) > 1:
        print(launch(sys.argv[1]))
