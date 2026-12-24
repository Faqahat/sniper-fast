#!/usr/bin/env python3
# make_pp1_list.py --run <the tape day to trade> --out pp1_list.json [--base /data/tapes/program-1224/pools]
# THE POOL ARM'S DAILY LIST (P32), exactly the study's: the rivals whose tries on pools were followed by a paying dip on the PREVIOUS tape day
# (rl/<prev>.npz of recp.py: score = value / (tries + 40), kept when > 0), twice: "main" (limit 12 %, sold 4 slots after the normal sale)
# and "b" (limit 8 %, 20 slots), and the 40 "expert" pool traders of the last 5 tape days (led/*.npz of led.py, as feat.ledgers + main).
# --run latest: the list for the day after the newest finished rl/ file. Wallet ids = the study's: little-endian u64 of key bytes 8..16.
# The engine takes the list's age from "tape_end" (the newest tape second it was made from), never from this file's date. Read-only sources.
import argparse, glob, hashlib, json, os, struct, time
import numpy as np
a = argparse.ArgumentParser(); a.add_argument('--run', required=True); a.add_argument('--out', required=True); a.add_argument('--base', default='/data/tapes/program-1224/pools'); a = a.parse_args()
B = a.base.rstrip('/') + '/'
RL = sorted(os.path.basename(f)[:-4] for f in glob.glob(B + 'rl/2026*.npz') + glob.glob(B + 'rl/2027*.npz'))
LED = sorted(os.path.basename(f)[:-4] for f in glob.glob(B + 'led/20*.npz'))
if a.run == 'latest': prev = RL[-1:]; led = [x for x in LED if x <= RL[-1]][-5:]
else: prev = [x for x in RL if x < a.run][-1:]; led = [x for x in LED if x < a.run][-5:]
if not prev or not led: raise SystemExit('no earlier rl / led file')
bits = lambda x: struct.unpack('<Q', struct.pack('<d', float(x)))[0]
sha = lambda p: hashlib.sha256(open(p, 'rb').read()).hexdigest()
DI = {5: 0, 8: 1, 12: 2}; HI = {0: 0, 4: 1, 20: 2, 70: 3}
def lst(d, h):
    U = []; N = []; Y = []
    for r in prev: z = np.load(B + f'rl/{r}.npz'); U.append(z['u']); N.append(z['n']); Y.append(z['Y'][:, DI[d] * 4 + HI[h]])
    uq, iv = np.unique(np.concatenate(U), return_inverse=True); n = np.bincount(iv, np.concatenate(N)); y = np.bincount(iv, np.concatenate(Y)); q = y / (n + 40); g = q > 0
    return dict(limit=d / 100, hold=h, n=int(g.sum()), w=[[int(u), float(x), bits(x)] for u, x in zip(uq[g], q[g])])
def experts():
    U = []; X = []
    for x in led: z = np.load(B + f'led/{x}.npz'); U.append(z['u']); X.append(z['X'])
    uq, iv = np.unique(np.concatenate(U), return_inverse=True); X = np.concatenate(X); S = np.stack([np.bincount(iv, X[:, c]) for c in range(X.shape[1])], 1)
    nb, sb, ns, ss, ntr, pn, sp, npl = S.T; smart = (ntr >= 40) & (npl >= 8) & (pn > 3) & (pn / np.maximum(sp, 1) > .01); q = np.flatnonzero(smart); q = q[np.argsort(-pn[q])[:40]]; return [int(x) for x in uq[q]]
fl = [l.split() for l in open(B + f'pt/run_{prev[-1]}.files.txt')]; end = max((int(x[4]), int(x[3])) for x in fl if int(x[3]) > 0)
j = dict(pp1_list=1, made=int(time.time()), run=prev[-1], tape_end=end[0], tape_end_slot=end[1], main=lst(12, 4), b=lst(8, 20), experts=dict(runs=led, ids=experts()),
         src={os.path.basename(p): sha(p) for p in [B + f'rl/{x}.npz' for x in prev]} | {'led_' + x: sha(B + f'led/{x}.npz') for x in led})
b = json.dumps(j, separators=(',', ':')).encode(); tmp = a.out + '.tmp'; open(tmp, 'wb').write(b); os.replace(tmp, a.out)
print(a.out, 'from', prev, '| main', j['main']['n'], '| b', j['b']['n'], '| experts', len(j['experts']['ids']), 'of', led, '| tape end', time.strftime('%d %b %I:%M %p PKT', time.gmtime(end[0] + 18000)), '| sha256', hashlib.sha256(b).hexdigest()[:16])
