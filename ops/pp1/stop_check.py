#!/usr/bin/env python3
# stop_check.py <run ...>: what a stop-loss does to the pool arm's paper fills on the recorded tape. REPLAY, a simple model for comparing the
# stop levels with each other, not a forecast: in every ON slot (and the one after it) the first dump that takes the price 12 % under the
# price before the slot is bought `behind` places later at the pool's price there, 0.49 SOL with our own impact and the pool's fee; sold 5
# slots after the buy at the same block place; with a stop: sold one slot after the first trade that takes the price that far under the price
# after our buy, if that is earlier. One position per pool. Others do not react to us. Reads the files of pp1_replay (--out, --trades).
import sys, numpy as np
D = '/home/it/sniper-data/program-1224/dip95/out/'
SZ, STOPS = 0.49e9, [0, .2, .25, .3, .35, .4, .5]
E = np.dtype([('m', '<u8'), ('ca', '<u8'), ('sc', '<f8'), ('s5', '<f8'), ('on', '<u8'), ('x', '<f4', 32)])
T = np.dtype([('m', '<u8'), ('s', '<u8'), ('i', '<u8'), ('b', '<u8'), ('q', '<u8'), ('fee', '<u8')])
def run(day, behind):
    d = np.fromfile(D + f'dump_{day}.bin', E); d = d[d['on'] == 1]
    t = np.fromfile(D + f'trades_{day}.bin', T)
    o = np.argsort(t['m'], kind='stable'); t = t[o]
    um, a = np.unique(t['m'], return_index=True); a = np.append(a, len(t)); pos = {int(m): (a[k], a[k + 1]) for k, m in enumerate(um)}
    res = []
    for m in np.unique(d['m']):
        lo, hi = pos.get(int(m), (0, 0)); x = t[lo:hi]
        if not len(x): continue
        key = x['s'].astype(np.int64) * 10000 + (x['i'] // 2).astype(np.int64); p = x['q'] / x['b']
        free = 0
        for s in d['ca'][d['m'] == m]:
            s = int(s)
            if s < free: continue
            j0 = np.searchsorted(key, s * 10000) - 1
            if j0 < 0: continue
            j = j0 + 1
            e = np.searchsorted(key, (s + 2) * 10000)
            w = np.nonzero(p[j:e] <= .88 * p[j0])[0]
            if not len(w): continue
            k0 = key[j + w[0]] + behind
            k = np.searchsorted(key, k0, side='right') - 1            # the pool as our buy finds it
            if p[k] > .88 * p[j0]: continue                           # it came back above our limit
            f = x['fee'][k] / 1e4; q, b = float(x['q'][k]), float(x['b'][k])
            eff = SZ / (1 + f); out = b * eff / (q + eff); pe = (q + eff) / (b - out)
            def sell(kk):
                jj = np.searchsorted(key, kk, side='right') - 1
                # the pool then, with our buy still in it
                q2, b2 = float(x['q'][jj]) + eff, float(x['b'][jj]) - out
                return (q2 * out / (b2 + out)) * (1 - f)
            kx = k0 + 50000; r = []
            for st in STOPS:
                kk = kx
                if st:
                    z = np.nonzero(p[k + 1:np.searchsorted(key, kx)] < (1 - st) * pe)[0]
                    if len(z): kk = min(kx, key[k + 1 + z[0]] + 10000)
                r.append((sell(kk) - SZ) / 1e9)
            res.append(r); free = int(kx // 10000) + 1
    return np.array(res)
for b in (0, 35):
    A = []
    for day in sys.argv[1:]: A.append(run(day, b))
    v = np.concatenate(A)
    print(f'bought {b} places behind the dump: {len(v)} fills on {len(A)} days')
    for i, st in enumerate(STOPS):
        n = (v[:, i] != v[:, 0]).sum()
        print(f'  stop {"none" if not st else f"{st:.2f}"}: mean {1e3*v[:, i].mean():+6.1f} m a fill, worst {v[:, i].min():+.3f}, worst 5 % mean {np.sort(v[:, i])[:max(1, len(v)//20)].mean():+.3f} | changed {n} fills by {1e3*(v[:, i]-v[:, 0]).sum()/max(n,1):+.1f} m each | per day ' + ' '.join(f'{(a[:, i]-a[:, 0]).sum():+.3f}' for a in A))
