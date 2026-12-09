"""a2_scores.py: candidate per-wallet scores for the engine's wallet table, all CAUSAL (each event sees its wallet's record from prior PKT days only).
Saves DATA/a2_eval.npz (days 12-06 .. newest) for a3_frontier.py and the wallet-only classifier DATA/wallet_clf.pkl.
Scores: v1 record mean (wmean, wn), v2 decayed mean (e_mean, e_n), the PRIOR LWR3 pick rate of the wallet (MODELLED picks of earlier days: score
>= .010 at age >= 3), and a wallet-only classifier of "LWR3 picks this event" (fit on 11-25 .. 12-06 only) over those records."""
import sys, os, numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import lwx as X
from sklearn.ensemble import HistGradientBoostingClassifier
runs = X.all_runs()
LO = -12                       # keep full rows from 11-25 on (training 11-25 .. 12-06, evaluation 12-06 .. newest)
P1 = {k: [] for k in ['user', 'day', 'a3', 'raw']}
P2 = {k: [] for k in ['user', 'day', 's', 'tokg', 'sol', 'age', 'vsol', 'sc', 'wn', 'wmean', 'wwin', 'wsd', 'F2', 'iscr', 'vmax', 'pick']}
for q, r in enumerate(runs):
    Z = np.load(X.dpath(r, 'ev'))
    F = Z['F']; age = F[:, 1].copy(); vsol = F[:, 3].copy(); iscr = (Z['is_creator'] if 'is_creator' in Z.files else F[:, 29] > 0).copy(); del F
    sc = np.load(X.dpath(r, 'sc_r30v2')); day = Z['day']; user = Z['user']; s = Z['s']; tok = Z['tok']
    raw = (sc >= 0.010) & (age >= 3)
    P1['user'].append(user); P1['day'].append(day); P1['a3'].append(age >= 3); P1['raw'].append(raw)
    m = day >= LO
    if not m.any(): continue
    # LWR3 picks (one per token per 3 slots) on this run's events
    o = np.lexsort((s, tok)); pk = np.zeros(len(sc), bool)
    pk[o] = X.dedupe(tok[o].astype(np.int64), s[o], raw[o], 3)
    W = np.load(X.dpath(r, 'wf')); W2 = np.load(X.dpath(r, 'wf2'))
    for k, v in [('user', user), ('day', day), ('s', s), ('tokg', (np.int64(q) << 24) + tok.astype(np.int64)), ('sol', Z['sol']), ('age', age), ('vsol', vsol), ('sc', sc),
                 ('wn', W['wn']), ('wmean', W['wmean']), ('wwin', W['wwin']), ('wsd', W['wsd']), ('F2', W2['F2']), ('iscr', iscr),
                 ('vmax', Z['vmax'] if 'vmax' in Z.files else np.zeros(len(sc), np.float32)), ('pick', pk)]:
        P2[k].append(v[m])
A = {k: np.concatenate(v) for k, v in P1.items()}
D = {k: np.concatenate(v) for k, v in P2.items()}
print('events all', len(A['day']), 'kept', len(D['day']), flush=True)
# the wallet's PRIOR pick rate (walk-forward by PKT day over every run)
uw, uid = np.unique(A['user'], return_inverse=True)
EN = np.zeros(len(uw)); PN = np.zeros(len(uw))
dd = np.unique(A['day'])
key_day = {}
for d in dd:
    m = np.flatnonzero(A['day'] == d); u = uid[m]
    if d >= LO: key_day[int(d)] = (EN.copy(), PN.copy())
    np.add.at(EN, u, A['a3'][m].astype(float)); np.add.at(PN, u, A['raw'][m].astype(float))
np.savez(X.DATA + 'prior_picks_end.npz', uw=uw, EN=EN, PN=PN, last_day=int(dd.max()))
pos = np.searchsorted(uw, D['user'])
pe = np.zeros(len(D['day']), np.float32); pp = np.zeros(len(D['day']), np.float32)
for d, (en, pn) in key_day.items():
    m = D['day'] == d
    pe[m] = en[pos[m]]; pp[m] = pn[pos[m]]
del A, P1
prate = pp / (pe + 2.0)
WF = np.c_[D['wn'], D['wmean'], D['wwin'], D['wsd'], D['F2'], pe, pp, prate].astype(np.float32)
WFN = ['wn', 'wmean', 'wwin', 'wsd', 'e_mean', 'e_n', 'y1_mean', 'y1_n', 'big_mean', 'big_n', 'vsum', 'prior_ev', 'prior_picks', 'prate']
tr = np.flatnonzero((D['day'] <= -1) & (D['age'] >= 3))
rng = np.random.default_rng(3); tr = tr[rng.random(len(tr)) < 0.35]
clf = HistGradientBoostingClassifier(max_iter=200, learning_rate=0.08, max_leaf_nodes=31, min_samples_leaf=200, random_state=0)
clf.fit(WF[tr], D['pick'][tr])
print('clf fit on', len(tr), 'events, picks', int(D['pick'][tr].sum()), flush=True)
te = D['day'] >= -1
lw = clf.predict_proba(WF[te])[:, 1].astype(np.float32)
import pickle
pickle.dump((clf, WFN), open(X.DATA + 'wallet_clf.pkl', 'wb'))
np.savez(X.DATA + 'a2_eval.npz', **{k: D[k][te] for k in ['day', 's', 'tokg', 'age', 'sol', 'vsol', 'iscr', 'vmax', 'wn', 'wmean', 'user', 'pick', 'sc']},
         em=D['F2'][te, 0], en=D['F2'][te, 1], prate=prate[te], ppick=pp[te], pev=pe[te], lw=lw)
print('saved', int(te.sum()), flush=True)
