"""a4_curve.py: the operating curve of the chosen table rule (the wallet-only classifier's score) per day: recall of LWR3's S30 picks, engine
triggers per day, precision, at each lr1_mid_min_score; 12-07 / 12-08 full, 12-09 partial (to the newest tape) as a later check.
MODELLED picks on MEASURED events. Output: out/a4_curve.txt"""
import sys, os, numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import lwx as X
OUT = '/home/it/sniper-studies/sniper-dip72-probe/out/'
E = dict(np.load(X.DATA + 'a2_eval.npz'))
KEEP = 6 * 3600 * 1000 // 212
base = (E['age'] >= 3) & ~E['iscr'] & (E['vsol'] < 82.0) & (E['vmax'] < 100.0) & (E['age'] <= KEEP)
o = np.lexsort((E['s'], E['tokg']))
TG_O = E['tokg'][o].astype(np.int64); S_O = E['s'][o].astype(np.int64)
lines = []
def P(s=''): print(s, flush=True); lines.append(s)
hours = {}
for d in [0, 1, 2]:
    m = E['day'] == d
    hours[d] = (X.unix_of(E['s'][m].max()) - X.unix_of(E['s'][m].min())) / 3600.0
P('LWR3 S30 picks (MODELLED): ' + ', '.join('%s %d (%.1f h of tape)' % (X.day_name(d), int((E['pick'] & (E['day'] == d)).sum()), hours[d]) for d in [0, 1, 2]))
sc = E['lw']
for mb in [0.3, 0.5]:
    for gap in [1, 3]:
        P(); P('== min_buy %.1f SOL, gap %d slots: per day recall / triggers per 24 h / precision (12-09 scaled to 24 h)' % (mb, gap))
        P('%9s | %-28s | %-28s | %-28s' % ('min_score', '12-07', '12-08', '12-09 (partial)'))
        for th in [0.003, 0.005, 0.0075, 0.01, 0.0125, 0.015, 0.02, 0.025, 0.03, 0.04, 0.05, 0.07, 0.1]:
            sel = base & (E['sol'] >= mb) & (sc >= th)
            acc = np.zeros(len(sel), bool); acc[o] = X._dedupe(TG_O, S_O, sel[o], int(gap))
            cells = []
            for d in [0, 1, 2]:
                m = E['day'] == d
                npk = (E['pick'] & m).sum(); hit = (acc & E['pick'] & m).sum(); tr = acc[m].sum() * 24.0 / hours[d]
                cells.append('%5.1f%% %6.0f/d %5.1f%%' % (100 * hit / max(npk, 1), tr, 100 * hit / max(acc[m].sum(), 1)))
            P('%9.4f | %-28s | %-28s | %-28s' % (th, *cells))
open(OUT + 'a4_curve.txt', 'w').write('\n'.join(lines) + '\n')
