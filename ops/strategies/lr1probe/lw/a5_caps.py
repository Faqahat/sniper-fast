"""a5_caps.py: the chosen rule (wallet-table score >= 0.0125, buy >= 0.5 SOL, gap 3, vSOL < 82) per UTC hour and under the engine's hourly cap
(the first N triggers of each clock hour): triggers / LWR3 picks kept per day. MODELLED picks on MEASURED events; 12-07, 12-08 (full)."""
import sys, os, numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import lwx as X
E = dict(np.load(X.DATA + 'a2_eval.npz'))
KEEP = 6 * 3600 * 1000 // 212
TH, MB, GAP = float(sys.argv[1]) if len(sys.argv) > 1 else 0.0125, 0.5, 3
base = (E['age'] >= 3) & ~E['iscr'] & (E['vsol'] < 82.0) & (E['vmax'] < 100.0) & (E['age'] <= KEEP)
o = np.lexsort((E['s'], E['tokg']))
TG_O = E['tokg'][o].astype(np.int64); S_O = E['s'][o].astype(np.int64)
sel = base & (E['sol'] >= MB) & (E['lw'] >= TH)
acc = np.zeros(len(sel), bool); acc[o] = X._dedupe(TG_O, S_O, sel[o], GAP)
t = X.unix_of(E['s'].astype(np.float64))
hr = np.floor(t / 3600).astype(np.int64)
for d in [0, 1]:
    m = acc & (E['day'] == d)
    idx = np.flatnonzero(m); idx = idx[np.argsort(t[idx], kind='stable')]
    h = hr[idx]; uh, cnt = np.unique(h, return_counts=True)
    print('%s: triggers %d, picks among them %d; per hour min / median / max %d / %d / %d' % (X.day_name(d), len(idx), int(E['pick'][idx].sum()), cnt.min(), np.median(cnt), cnt.max()))
    for cap in [150, 200, 300, 400, 600]:
        keep = np.zeros(len(idx), bool)
        for u in uh:
            w = np.flatnonzero(h == u)[:cap]; keep[w] = True
        print('   cap %4d/h: triggers %5d  picks %4d (%.0f%% of the day\'s LWR3 picks)' % (cap, keep.sum(), int(E['pick'][idx][keep].sum()), 100 * E['pick'][idx][keep].sum() / max((E['pick'] & (E['day'] == d)).sum(), 1)))
