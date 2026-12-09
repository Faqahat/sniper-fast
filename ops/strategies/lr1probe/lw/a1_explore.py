"""a1_explore.py: what LWR3's picks look like by the trigger wallet's PRIOR record (days 12-07, 12-08; MEASURED events, MODELLED picks)."""
import sys, os, numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import lwx as X
runs = ['run_20261205_2320', 'run_20261206_2315', 'run_20261207_2310', 'run_20261208_2305']
cols = {k: [] for k in ['day', 's', 'tok', 'age', 'sol', 'vsol', 'sc', 'user', 'wn', 'wmean', 'wwin', 'em', 'en', 'bn', 'bm', 'y1n', 'iscr', 'vmax']}
for q, r in enumerate(runs):
    Z = np.load(X.dpath(r, 'ev')); W = np.load(X.dpath(r, 'wf')); W2 = np.load(X.dpath(r, 'wf2')); sc = np.load(X.dpath(r, 'sc_r30v2'))
    cols['day'].append(Z['day']); cols['s'].append(Z['s']); cols['tok'].append((np.int64(q) << 24) + Z['tok']); cols['age'].append(Z['F'][:, 1]); cols['sol'].append(Z['sol'])
    cols['vsol'].append(Z['F'][:, 3]); cols['sc'].append(sc); cols['user'].append(Z['user']); cols['wn'].append(W['wn']); cols['wmean'].append(W['wmean']); cols['wwin'].append(W['wwin'])
    cols['em'].append(W2['F2'][:, 0]); cols['en'].append(W2['F2'][:, 1]); cols['bm'].append(W2['F2'][:, 4]); cols['bn'].append(W2['F2'][:, 5]); cols['y1n'].append(W2['F2'][:, 3])
    cols['iscr'].append(Z['is_creator'] if 'is_creator' in Z.files else Z['F'][:, 29] > 0)
    cols['vmax'].append(Z['vmax'] if 'vmax' in Z.files else np.zeros(len(sc), np.float32))
D = {k: np.concatenate(v) for k, v in cols.items()}
for dd in [0, 1, 2]:
    m = D['day'] == dd
    idx = np.flatnonzero(m)
    o = idx[np.lexsort((D['s'][idx], D['tok'][idx]))]
    pick = np.zeros(len(D['day']), bool)
    sel = (D['sc'][o] >= 0.010) & (D['age'][o] >= 3)
    pick[o] = X.dedupe(D['tok'][o], D['s'][o], sel, 3)
    P = pick & m
    print('==== day', X.day_name(dd), 'events', int(m.sum()), 'age>=3', int((m & (D['age'] >= 3)).sum()), 'LWR3 S30 picks', int(P.sum()))
    def sh(x): return '%.1f%%' % (100 * (x & P).sum() / max(P.sum(), 1))
    print('  picks by prior record: wn==0 %s | wn>=1 %s | wn>=5 %s | wn>=20 %s | en>=1 %s' % (sh(D['wn'] == 0), sh(D['wn'] >= 1), sh(D['wn'] >= 5), sh(D['wn'] >= 20), sh(D['en'] >= 1)))
    print('  picks: creator/payer %s | vmax>=100 %s | age>101886 %s | sol>=0.5 %s | sol>=1 %s | vsol>=80 %s' % (sh(D['iscr'] > 0), sh(D['vmax'] >= 100), sh(D['age'] > 101886), sh(D['sol'] >= 0.5), sh(D['sol'] >= 1), sh(D['vsol'] >= 80)))
    for th in [0.0, 0.01, 0.02, 0.03, 0.05]:
        print('   wmean >= %.2f & wn>=5: share of picks %s, events %d' % (th, sh((D['wmean'] >= th) & (D['wn'] >= 5)), int(((D['wmean'] >= th) & (D['wn'] >= 5) & m & (D['age'] >= 3)).sum())))
    np.savez(X.DATA + 'explore_day%d.npz' % dd, pick=P[m], **{k: v[m] for k, v in D.items()})
