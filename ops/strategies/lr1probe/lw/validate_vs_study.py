"""validate_vs_study.py: my rebuilt run_20261207_2310 vs the study's partial copy of it (same events up to ~12-08 15:35 PKT):
features F, wallet record wf / wf2 and the frozen model's score must agree (the record of day 1 uses days <= 0 only)."""
import sys, os, numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import lwx as X
r = 'run_20261207_2310'
A = np.load(X.DATA_OLD + 'ev_%s.npz' % r); B = np.load(X.DATA + 'ev_%s.npz' % r)
def key(Z): return Z['mint'].astype(np.uint64) ^ (Z['s'].astype(np.uint64) << np.uint64(20)) ^ Z['i'].astype(np.uint64) ^ (Z['user'].astype(np.uint64) >> np.uint64(7))
ka, kb = key(A), key(B)
ua, ia = np.unique(ka, return_index=True); ub, ib = np.unique(kb, return_index=True)
common, xa, xb = np.intersect1d(ua, ub, return_indices=True)
a = ia[xa]; b = ib[xb]
print('study events', len(ka), 'mine', len(kb), 'matched', len(common), 'study unmatched', len(ka) - len(common))
sm = A['s'].max(); print('study last slot', sm, 'mine with s <= that:', int((B['s'] <= sm).sum()))
FA, FB = A['F'][a], B['F'][b]
d = np.abs(FA - FB); bad = (d > 1e-4 * (1 + np.abs(FA))).any(1)
print('F rows differing', int(bad.sum()), 'of', len(a))
if bad.any():
    cols = np.flatnonzero((d > 1e-4 * (1 + np.abs(FA))).any(0)); print('  cols', cols[:20])
for kk in ['y3', 'sol', 'day', 'bund', 'ioff']:
    x, y = A[kk][a], B[kk][b]
    print(kk, 'differ', int((np.abs(x.astype(float) - y.astype(float)) > 1e-6).sum()))
WA = np.load(X.DATA_OLD + 'wf_%s.npz' % r); WB = np.load(X.DATA + 'wf_%s.npz' % r)
for kk in ['wn', 'wmean', 'wwin', 'wsd']:
    print('wf', kk, 'max|diff|', float(np.abs(WA[kk][a] - WB[kk][b]).max()))
print('wf G max|diff|', float(np.abs(WA['G'][a] - WB['G'][b]).max()))
W2A = np.load(X.DATA_OLD + 'wf2_%s.npz' % r); W2B = np.load(X.DATA + 'wf2_%s.npz' % r)
print('wf2 F2 max|diff|', float(np.abs(W2A['F2'][a] - W2B['F2'][b]).max()), 'G2 max|diff|', float(np.abs(W2A['G2'][a] - W2B['G2'][b]).max()))
SA = np.load(X.DATA_OLD + 'sc_r30v2_%s.npy' % r)[a]; SB = np.load(X.DATA + 'sc_r30v2_%s.npy' % r)[b]
print('score max|diff|', float(np.abs(SA - SB).max()), 'picks(.010) study', int((SA >= .01).sum()), 'mine', int((SB >= .01).sum()), 'disagree', int(((SA >= .01) != (SB >= .01)).sum()))
