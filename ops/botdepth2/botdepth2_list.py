#!/usr/bin/env python3
# botdepth2_list.py: the day's list for the engine's SECOND bot-depth list (dip100, "botdepth2"). By hand, once a day, after dailyjob/src/daily.sh
# has made the closed tape's trade extract. It reads local files and writes ONE local file; it talks to no server and installs nothing.
#   botdepth2_list.py [--out FILE] [--days 14] [--own FILE] [--dry]
# WHO IS ON IT (the study's rule, the old bot registry's LOOSE bar): on any of the last 14 closed tape days a wallet with
#   >= 10 dip buys (a buy <= 2 slots after another wallet's sell of >= 1 SOL, or of >= 2 % of the supply for >= 0.3 SOL), >= 15 closed round trips
#   and dip buys >= 20 % of its buys.
# NEVER on it: our own wallets (OWN below, and one address per line in --own). Nothing else is taken out: bwamJzzt may be on it.
# REFUSED (exit 1, the old file stays): fewer than 2,500 or more than 9,000 wallets; haqq missing; fewer than 12 full tape days or a day with fewer than
#   300 wallets among the last three; the newest closed tape has no extract; less than half of the last list still on it; one of ours on it.
import sys, os, json, glob, time, argparse, numpy as np
STORES = ('/data/tapes/program-1224/dailyjob/store/tr/', '/home/it/sniper-data/dipcount-1222/tr/', '/home/it/sniper-data/lc1month-1219/tr/')
TAPES = '/data/tapes/collect/'; CACHE = '/home/it/sniper-data/gatelist-1225/loose_daily/'; OUT = '/home/it/sniper-data/gatelist-1225/botdepth2_wallets.json'
OWN = ('G27GWaRgSQ8z2VbHDyPxCNaoM4zdXCnJGEC9vV9vc1Pn', '8dhWiET8JZY57gnUNcpfdQJGHHRxvtKteTP2LJR2VCEA', 'EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x', 'EgxfYgEbruk94yjiWrMa9ex8fS3jeQFLwkrkHg3BtdtR')
HAQQ = 'haqq6qnVBCZt97amh9VUFZRFCkD6NJxoYifacCuqqqq'      # the wallet that trades (haqqiUUX.. and haqqqMGN.. do not: checked on the tapes of 13-24 Dec)
N_LO, N_HI, DAYS_MIN, DAY_MIN, KEEP_MIN, FULL = 2500, 9000, 12, 300, 0.5, 350_000   # FULL: slots of a full tape day (about 405,000)
T = np.dtype([('s', '<u4'), ('i', '<u2'), ('j', 'u1'), ('flags', 'u1'), ('mint', '<u4'), ('user', '<u4'), ('signer', '<u4'), ('sol', '<u8'), ('tok', '<u8'), ('vsol', '<u8'), ('vtok', '<u8'), ('sdp', '<i8'), ('fee', '<u4'), ('tip', '<u4'), ('fbp', '<u2'), ('nev', '<u2')])
AL = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
def dec(s):
    n = 0
    for c in s: n = n * 58 + AL.index(c)
    return n.to_bytes(32, 'big')
def enc(b):
    n = int.from_bytes(b, 'big'); s = ''
    while n: n, r = divmod(n, 58); s = AL[r] + s
    return '1' * (len(b) - len(b.lstrip(b'\0'))) + s
def loose(a, n):
    """rows of one tape day (any order) and its number of keys -> the wallets (key numbers) that pass the bar"""
    a = a[np.lexsort((a['j'], a['i'], a['s'], a['mint']))]
    m, s, u = (a[k].astype(np.int64) for k in ('mint', 's', 'user')); sol, tok = (a[k].astype(np.float64) for k in ('sol', 'tok')); buy = (a['flags'] & 1) == 1
    dump = ~buy & ((sol >= 1e9) | ((tok >= 2e13) & (sol >= 0.3e9)))
    last = np.r_[-1, np.maximum.accumulate(np.where(dump, np.arange(len(a)), -1))[:-1]]; ok = last >= 0; li = np.where(ok, last, 0)
    dip = buy & ok & (m[li] == m) & (s - s[li] <= 2) & (u[li] != u)
    nb, nd = np.bincount(u[buy], minlength=n), np.bincount(u[dip], minlength=n)
    up, inv = np.unique(u * (1 << 32) + m, return_inverse=True); bt = np.bincount(inv, weights=np.where(buy, tok, 0.)); st = np.bincount(inv, weights=np.where(buy, 0., tok))
    trips = np.bincount((up >> 32)[(bt > 0) & (st >= .99 * bt)], minlength=n); days = max((int(s.max()) - int(s.min())) / 400000., .2)
    return np.flatnonzero((nd >= 10) & (trips >= 15 * min(days, 1.)) & (nd >= .20 * np.maximum(nb, 1)))
def day(p, cache):
    """-> (the day's wallets, first slot, last slot); kept per extract size"""
    f = cache + os.path.basename(p) + '.npz'; sz = os.path.getsize(p + '.tr.bin')
    if os.path.exists(f):
        z = np.load(f)
        if int(z['sz']) == sz: return set(bytes(x) for x in z['keys']), int(z['s0']), int(z['s1'])
    a = np.fromfile(p + '.tr.bin', dtype=T); kb = np.fromfile(p + '.keys.bin', dtype=np.uint8).reshape(-1, 32); k = kb[loose(a, len(kb))]; s0, s1 = int(a['s'].min()), int(a['s'].max())
    os.makedirs(cache, exist_ok=True); np.savez_compressed(f, keys=k, s0=s0, s1=s1, sz=sz); return set(bytes(x) for x in k), s0, s1
def check(ws, days, prev, own, newest_ok):
    """why the list must not be used ([]: good). days: [(name, wallets, slots)] oldest first"""
    bad = []
    if not N_LO <= len(ws) <= N_HI: bad.append(f'{len(ws)} wallets (allowed {N_LO}..{N_HI})')
    if dec(HAQQ) not in ws: bad.append('haqq is not on it')
    full = [d for d in days if d[2] >= FULL]
    if len(full) < DAYS_MIN: bad.append(f'only {len(full)} full tape days (needs {DAYS_MIN})')
    for n, w, _ in days[-3:]:
        if w < DAY_MIN: bad.append(f'{n}: only {w} wallets pass the bar (needs {DAY_MIN})')
    if not newest_ok: bad.append('the newest closed tape has no trade extract yet: run dailyjob/src/daily.sh first')
    if prev and len(ws & prev) < KEEP_MIN * len(prev): bad.append(f'only {len(ws & prev)} of the last list\'s {len(prev)} wallets are still on it')
    if ws & own: bad.append(f'{len(ws & own)} of OUR OWN wallets on it')
    return bad
def main():
    ap = argparse.ArgumentParser(); ap.add_argument('--out', default=OUT); ap.add_argument('--days', type=int, default=14); ap.add_argument('--own'); ap.add_argument('--dry', action='store_true')
    ap.add_argument('--tapes', default=TAPES); ap.add_argument('--stores', default=','.join(STORES)); ap.add_argument('--cache', default=CACHE); o = ap.parse_args()
    own = set(dec(w) for w in OWN) | (set(dec(l.strip()) for l in open(o.own) if l.strip()) if o.own else set())
    ex = {}
    for d in o.stores.split(','):
        for f in glob.glob(d + 'run_*.tr.bin'):
            p = f[:-7]; r = os.path.basename(p)
            if os.path.exists(p + '.keys.bin') and os.path.getsize(p + '.keys.bin') and os.path.getsize(f) > (os.path.getsize(ex[r] + '.tr.bin') if r in ex else 0): ex[r] = p
    tapes = sorted(os.path.basename(f) for f in glob.glob(o.tapes + 'run_*') if os.path.isdir(f)); open_ = tapes[-1] if tapes else 'run_9'    # the newest tape is still being written
    closed = [r for r in sorted(ex) if r < open_][-o.days:]
    if not closed: print('REFUSED: no closed tape day'); return 1
    ws, days, s0, s1 = set(), [], None, 0
    for r in closed:
        k, a, b = day(ex[r], o.cache); ws |= k; days.append((r, len(k), b - a)); s0 = a if s0 is None else min(s0, a); s1 = max(s1, b); print(f'{r}: {len(k)} wallets, {b - a} slots', flush=True)
    ours = ws & own; ws -= own; prev = set()
    if os.path.exists(o.out): prev = set(dec(w) for w in json.load(open(o.out))['wallets'])
    last_closed = tapes[-2] if len(tapes) > 1 else None
    bad = check(ws, days, prev, own, last_closed is None or last_closed <= closed[-1])
    print(f'{len(ws)} wallets from {len(closed)} tape days, slots {s0}..{s1}; {len(ours)} of our own taken out; last list {len(prev)}, still on it {len(ws & prev)}')
    if bad: print('REFUSED, the old file stays:'); [print('  -', b) for b in bad]; return 1
    if o.dry: print('good (dry: nothing written)'); return 0
    j = dict(made=int(time.time()), to_slot=s1, from_slot=s0, days=closed, bar='LOOSE: >= 10 dip buys, >= 15 closed trips, dip buys >= 20 % on one tape day', wallets=sorted(enc(w) for w in ws))
    os.makedirs(os.path.dirname(o.out) or '.', exist_ok=True); json.dump(j, open(o.out + '.tmp', 'w')); os.replace(o.out + '.tmp', o.out); print('written', o.out); return 0
if __name__ == '__main__': sys.exit(main())
