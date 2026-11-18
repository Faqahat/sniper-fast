#!/usr/bin/env python3
"""dip52 PRE-DL7 preload builder [read-only on its inputs]: the engine's --presend-live-predl7-preload FILE, so the wallet list
(fast full-dumpers: PRE-DL7 v1's LIST rule) is not blind at a fresh start.

The file holds, per wallet, its last plain buys >= 2 SOL in tokens <= 300 slots old (not the token's creator) and how many slots
later the wallet was >= 90% out of each (null: never while the token was followed, 400 slots). The engine applies the frozen rule
to it (last 20 closed buys, >= 70% out within 10 slots, >= 2 buys) and keeps it current from the trades it sees
(--presend-live-predl7-state FILE is its own saved copy; both are merged at a start).

INPUT (any mix; later inputs add to earlier ones, a wallet's buy at the same slot is kept once):
  --runs DIR [DIR ...]   collector runs: /data/tapes/collect/run_YYYYMMDD_HHMM (their launches.jsonl + txs/txs_<unix>.jsonl.gz, the 24/7
                         raw recording). Each run follows only the tokens launched inside it, as the study's shadow. Build right before
                         the start from the runs covering the last days (2 days = ~3 min with 4 workers).
  --seed FILE [...]      an earlier preload / an engine state file (same format)
  --study-buys PARQUET --study-codes PKL   the study's own table (sniper-predl7/data/buys.parquet + bot-bybit-GYVy/p2_codes.pkl:
                         11-08 .. 11-17 10:50 PM PKT), exactly the Python shadow's bootstrap

OUTPUT: {"predl7_hist": 1, "rule": "PRE-DL7 v1", "slot": last slot, "wallets": {wallet: [[slot, lamports, out | null, mint tag], ...]}, "src": ...}
(the last 40 buys of each wallet).

usage: predl7_preload.py --out /root/dip/predl7_preload_rNN.json --runs /data/tapes/collect/run_20261117_1750 /data/tapes/collect/run_20261118_1745
                         [--seed OLD.json] [--from UNIX] [--to UNIX] [--nw 4]"""
import argparse, base64, glob, gzip, json, os, struct, sys, collections
from multiprocessing import Pool

B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
DISC = bytes.fromhex("bddb7fd34ee661ee")
MINBUY, WATCH, LIST_AGE, TRACK_AGE, KEEP = 2.0e9, 1.5e9, 300, 400, 40


def b58(b):
    n = int.from_bytes(b, "big"); s = ""
    while n:
        n, r = divmod(n, 58); s = B58[r] + s
    return "1" * (len(b) - len(b.lstrip(b"\0"))) + s


def unb58(s):
    n = 0
    for c in s:
        n = n * 58 + B58.index(c)
    return n.to_bytes(32, 'big')


def job(path):
    """one chunk -> its landed trades [(s, mint, user, isbuy, sol, tok, plain)] in file order"""
    out = []
    try:
        with gzip.open(path, 'rt', errors='replace') as fh:
            for line in fh:
                if '"ev":["' not in line or '"err":null' not in line:
                    continue
                try:
                    r = json.loads(line)
                except Exception:
                    continue
                if r.get('err') is not None:
                    continue
                sg = r['signers'][0] if r.get('signers') else None
                evs = []
                for e in r['ev']:
                    try:
                        raw = base64.b64decode(e)
                    except Exception:
                        continue
                    if raw[:8] == DISC and len(raw) >= 113 and raw[56] in (0, 1):
                        evs.append(raw)
                cr = any(x.startswith('Create') for x in r.get('ixn') or [])
                for raw in evs:
                    sol, tok = struct.unpack_from('<QQ', raw, 40)
                    if tok == 0:
                        continue
                    user = raw[57:89]
                    out.append((r['s'], raw[8:40], user, raw[56] == 1, sol, tok, sg is not None and len(evs) == 1 and not cr and b58(user) == sg))
    except (EOFError, OSError) as ex:
        sys.stderr.write('read problem %s %s\n' % (os.path.basename(path), type(ex).__name__))
    return out


def run_history(run, t0, t1, nw, WH):
    """the shadow's wallet-history part over one collector run (predl7_shadow.py trade(): the WH / open lines)"""
    launch = {}
    with open(os.path.join(run, 'launches.jsonl')) as f:
        for l in f:
            if not l.endswith('\n'):
                break
            try:
                x = json.loads(l)
            except Exception:
                continue
            if x.get('err') is None and x['mint'] not in launch:
                launch[x['mint']] = (x['slot'], x.get('creator'))
    L = {}
    fs = [f for f in sorted(glob.glob(run + '/txs/txs_*.jsonl.gz')) if t0 <= int(os.path.basename(f)[4:14]) < t1]
    bal = collections.defaultdict(float); opn = collections.defaultdict(list)
    last = 0; n = 0
    with Pool(nw) as p:
        for rows in p.imap(job, fs, chunksize=1):
            for s, mint, user, isbuy, sol, tok, plain in rows:
                ls = L.get(mint)
                if ls is None:
                    m58 = b58(mint); ls = launch.get(m58)
                    if ls is None:
                        continue
                    ls = L[mint] = (ls[0], ls[1])
                age = s - ls[0]
                if age > TRACK_AGE:
                    continue
                last = max(last, s)
                k = (mint, user)
                b1 = bal[k] = bal[k] + (tok if isbuy else -tok)
                if isbuy:
                    if sol >= WATCH and age <= LIST_AGE and plain and sol >= MINBUY and b58(user) != ls[1]:
                        rec = [s, sol, None, mint[:8].hex()]; WH[b58(user)].append(rec); opn[k].append((rec, b1)); n += 1
                elif opn.get(k):
                    keep = []
                    for rec, ba in opn[k]:
                        if b1 <= 0.1 * ba:
                            rec[2] = s - rec[0]
                        else:
                            keep.append((rec, ba))
                    opn[k] = keep
    return last, n, len(fs)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--out', required=True)
    ap.add_argument('--runs', nargs='*', default=[]); ap.add_argument('--seed', nargs='*', default=[])
    ap.add_argument('--study-buys'); ap.add_argument('--study-codes')
    ap.add_argument('--from', dest='t0', type=int, default=0); ap.add_argument('--to', dest='t1', type=int, default=1 << 62)
    ap.add_argument('--nw', type=int, default=4)
    a = ap.parse_args()
    if not (a.runs or a.seed or a.study_buys):
        ap.error('give --runs, --seed and / or --study-buys')
    WH = collections.defaultdict(list); last = 0; src = []
    if a.study_buys:
        import pandas as pd, pickle
        b = pd.read_parquet(a.study_buys)
        b = b[b['self'] & (b.nev == 1) & (~b.create) & (b.sol >= MINBUY)].sort_values('s')
        md, ud = pickle.load(open(a.study_codes, 'rb'))
        um = {v: k for k, v in ud.items()}; mm = {v: k for k, v in md.items()}
        for u, s, sol, o, mi in zip(b.user.values, b.s.values, b.sol.values, b.out.values, b.mint.values):
            WH[um[int(u)]].append([int(s), float(sol), int(o) if int(o) < 9999 else None, unb58(mm[int(mi)])[:8].hex()])
        last = max(last, int(b.s.max())); src.append('study-buys rows %d' % len(b))
    for p in a.seed:
        j = json.load(open(p))
        assert j.get('predl7_hist') == 1, p + ': not a predl7 history file'
        for w, v in j['wallets'].items():
            WH[w].extend([int(x[0]), float(x[1]), x[2], x[3] if len(x) > 3 else '0' * 16] for x in v)
        last = max(last, int(j.get('slot') or 0)); src.append('seed ' + os.path.basename(p))
    for run in a.runs:
        l, n, nf = run_history(run.rstrip('/'), a.t0, a.t1, a.nw, WH)
        last = max(last, l); src.append('%s files %d buys %d' % (os.path.basename(run.rstrip('/')), nf, n))
        print('run', run, 'files', nf, 'buys', n, 'last slot', l, flush=True)
    out = {}
    for w, v in WH.items():
        seen = {}
        for x in sorted(v, key=lambda x: x[0]):          # stable; a buy of the same slot, token and lamports is kept once (as the engine's merge)
            seen.setdefault((x[0], x[3], int(x[1])), x)
        out[w] = [[x[0], int(x[1]), x[2], x[3]] for x in list(seen.values())[-KEEP:]]
    K, N, MINN, RATE = 10, 20, 2, 0.7
    listed = 0
    for v in out.values():
        h = [x for x in v if x[0] < last - K][-N:]
        if len(h) >= MINN and sum(1 for x in h if x[2] is not None and x[2] <= K) / len(h) >= RATE:
            listed += 1
    tmp = a.out + '.tmp'
    json.dump({'predl7_hist': 1, 'rule': 'PRE-DL7 v1', 'slot': last, 'wallets': out, 'src': src}, open(tmp, 'w'), separators=(',', ':'))
    os.replace(tmp, a.out)
    print('wrote', a.out, '| wallets', len(out), 'buys', sum(len(v) for v in out.values()), 'last slot', last, '| listed now', listed, flush=True)


if __name__ == '__main__':
    main()
