#!/usr/bin/env python3
# compare_pp1.py <run> <pp1_replay dump>: the engine's decisions on the recorded tape against the study's own table (rm/<run>_1.npz, the
# table the frozen model was scored on): candidate slots, every input, the score, the armed (ON) slots; every ON slot that differs is given
# a cause. Read-only on the study's files.
import sys, pickle, numpy as np
sys.path.insert(0, '/home/it/sniper-studies/sniper-program-1224/pools/src')
from pl import *
r, f = sys.argv[1], sys.argv[2]
FE = ["t_r2","t_r3","t_r4","t_r5","t_r6","t_c2","t_c3","t_c4","t_c5","t_c6","t_sum5","t_r20","t_q2","t_b","t_dsl","age","ncurve","lY","lmc","vol50","b10","s10","b2","s2","r5","r20","dd_max","ds_prev","side","imp","xhold","top5"]
E = np.fromfile(f, np.dtype([('m', '<u8'), ('ca', '<u8'), ('sc', '<f8'), ('s5', '<f8'), ('on', '<u8'), ('x', '<f4', 32)]))
c = cp(r); c = c[(c['wsol'] == 1) & (c['pool_quote'] > 50e9) & (c['pool_base'] > 1e14)]; c = c[np.lexsort((c['i'], c['s']))]; c = c[np.sort(np.unique(c['base'], return_index=True)[1])]
mint = h64(keys(r))[c['base']]
M, c_, th = pickle.load(open(D + 'mod/rm_s.pkl', 'rb'))
z = np.load(D + f'rm/{r}_1.npz'); ca = z['ca']; X = z['X'][:, c_]; s5 = z['r5']
sc = np.mean([m.predict(X) for m in M], 0); on = sc > th
km = mint[ca >> 34]; ks = (ca & ((1 << 34) - 1)).astype(np.uint64)
A = {(int(a), int(b)): i for i, (a, b) in enumerate(zip(km, ks))}
j = np.array([A.get((int(a), int(b)), -1) for a, b in zip(E['m'], E['ca'])]); ok = j >= 0
print(f'== {r}: candidates study {len(ca)} engine {len(E)} both {ok.sum()} ({100*ok.sum()/len(ca):.3f} % of the study\'s, {100*ok.sum()/len(E):.3f} % of the engine\'s) | pools study {len(np.unique(km))} engine {len(np.unique(E["m"]))}')
x, y = E['x'][ok], X[j[ok]]
nn = np.isnan(x) & np.isnan(y); d = np.abs(x.astype(float) - y.astype(float)); rel = d / np.maximum(np.abs(y.astype(float)), 1e-9)
same = nn | (x == y); near = same | (rel < 1e-5) | (d < 1e-6)
print('  inputs: bit-equal %.4f %%, within 1e-5 %.4f %% of all values' % (100 * same.mean(), 100 * near.mean()))
for k in range(32):
    if near[:, k].mean() < .9999 or not np.isfinite(d[:, k][~nn[:, k]]).all(): print(f'    {FE[k]:7s} within 1e-5 {100*near[:,k].mean():.3f} %  worst {np.nanmax(d[:,k]):.4g}  NaN only one side {int((np.isnan(x[:,k])!=np.isnan(y[:,k])).sum())}')
allnear = near.all(1); print('  rows with all 32 inputs equal (1e-5): %.3f %%' % (100 * allnear.mean()))
ds = np.abs(E['sc'][ok] - sc[j[ok]]); print('  score: bit-equal %.3f %%, |diff| < 1e-9 %.3f %%, worst %.3g' % (100 * (E['sc'][ok] == sc[j[ok]]).mean(), 100 * (ds < 1e-9).mean(), ds.max()))
S = {(int(a), int(b)) for a, b in zip(km[on], ks[on])}; N = {(int(a), int(b)) for a, b, o in zip(E['m'], E['ca'], E['on']) if o}
print(f'  ARMED slots: study {len(S)} engine {len(N)} both {len(S&N)} = {100*len(S&N)/max(len(S),1):.2f} % of the study\'s, {100*len(S&N)/max(len(N),1):.2f} % of the engine\'s; only study {len(S-N)}, only engine {len(N-S)}')
EI = {(int(a), int(b)): i for i, (a, b) in enumerate(zip(E['m'], E['ca']))}; pm = set(int(a) for a in mint); pe = set(int(a) for a in E['m']); why = {}
for side, st in (('only study', S - N), ('only engine', N - S)):
    for q in st:
        if q in A and q in EI:
            i, e = A[q], EI[q]; bad = [FE[k] for k in range(32) if not (np.isnan(X[i, k]) and np.isnan(E['x'][e, k])) and not (abs(float(X[i, k]) - float(E['x'][e, k])) < 1e-5 * max(abs(float(X[i, k])), 1e-3))]; w = 'inputs differ: ' + ','.join(bad) if bad else 'score rounding at the threshold'
        elif q not in A: w = 'not a candidate in the study' + ('' if q[0] in pm else ' (pool unknown there)')
        else: w = 'not a candidate in the engine' + ('' if q[0] in pe else ' (pool never a candidate there)')
        why[(side, w)] = why.get((side, w), 0) + 1
for k, v in sorted(why.items(), key=lambda t: -t[1])[:20]: print(f'    {v:5d}  {k[0]}: {k[1]}')
