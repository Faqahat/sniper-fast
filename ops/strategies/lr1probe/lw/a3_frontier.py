"""a3_frontier.py: the engine's trigger set under a wallet-table rule vs LWR3's S30 picks, on 12-07 / 12-08 (full days) and 12-09 (partial).
The engine (dip72 lr1 mid) fires on a buy >= min_buy by a LISTED wallet (score >= x), age >= 3, not the creator / create payer, vSOL < 82,
a curve that never reached 100 vSOL before (the engine stops following it there), a token <= 6 h old (its book's horizon; the engine only
follows tokens it saw created: this is the tape's "created in the run" rule too), one trigger per token per GAP slots among those.
recall = LWR3 picks the engine fires on / LWR3 picks; precision = LWR3 picks / engine triggers. MODELLED (picks) on MEASURED events."""
import sys, os, numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import lwx as X
OUT = '/home/it/sniper-studies/sniper-dip72-probe/out/'
E = dict(np.load(X.DATA + 'a2_eval.npz'))
KEEP = 6 * 3600 * 1000 // 212
lines = []
def P(s=''): print(s, flush=True); lines.append(s)
base = (E['age'] >= 3) & ~E['iscr'] & (E['vsol'] < 82.0) & (E['vmax'] < 100.0) & (E['age'] <= KEEP)
o = np.lexsort((E['s'], E['tokg']))
TG_O = E['tokg'][o].astype(np.int64); S_O = E['s'][o].astype(np.int64)
def engine(sel, gap):
    acc = np.zeros(len(sel), bool)
    acc[o] = X._dedupe(TG_O, S_O, sel[o], int(gap))
    return acc
days = [0, 1, 2]
dmask = {d: E['day'] == d for d in days}
npk = {d: int((E['pick'] & dmask[d]).sum()) for d in days}
P('LWR3 S30 picks per day (MODELLED): ' + ', '.join('%s %d' % (X.day_name(d), npk[d]) for d in days) + ' (12-09 partial)')
P('engine-reachable share of picks (age<=6h, not creator, vSOL<82, never 100 vSOL): ' + ', '.join('%s %.1f%%' % (X.day_name(d), 100 * (E['pick'] & dmask[d] & base).sum() / max(npk[d], 1)) for d in days))
scores = {
    'wmean (v1, wn>=5)': np.where(E['wn'] >= 5, E['wmean'], -9),
    'wmean (v1, wn>=10)': np.where(E['wn'] >= 10, E['wmean'], -9),
    'e_mean (v2, e_n>=2)': np.where(E['en'] >= 2, E['em'], -9),
    'prior pick rate': np.where(E['pev'] >= 1, E['prate'], -9),
    'prior picks (count)': E['ppick'].astype(np.float32),
    'wallet clf (prob)': E['lw'],
}
res = []
GAPS = [1, 3]
for nm, sc in scores.items():
    qs = np.unique(np.quantile(sc[(E['day'] >= 0) & base & (sc > -9)], np.linspace(0.0, 0.995, 60)))
    for mb, gap in [(m_, g_) for m_ in [0.1, 0.5] for g_ in GAPS]:
        for th in qs:
            sel = base & (E['sol'] >= mb) & (sc >= th)
            acc = engine(sel, gap)
            r = []
            for d in [0, 1]:
                m = dmask[d]
                r.append(((acc & E['pick'] & m).sum() / max(npk[d], 1), acc[m].sum(), (acc & E['pick'] & m).sum()))
            rec = np.mean([x[0] for x in r]); trig = np.mean([x[1] for x in r]); hit = np.mean([x[2] for x in r])
            res.append((nm, (mb, gap), float(th), rec, trig, hit, hit / max(trig, 1)))
P(); P('Best (fewest triggers/day) per score, min_buy and gap at recall >= 75% / 80% / 85% (mean of 12-07, 12-08):')
P('%-22s %5s %3s %4s %10s %7s %10s %8s %9s' % ('score', 'mbuy', 'gap', 'rec', 'threshold', 'recall', 'trig/day', 'picks/d', 'precision'))
best = {}
for want in [0.70, 0.75, 0.80]:
    for nm in scores:
        for mb, gap in [(m_, g_) for m_ in [0.1, 0.5] for g_ in GAPS]:
            c = [x for x in res if x[0] == nm and x[1] == (mb, gap) and x[3] >= want]
            if not c: continue
            b = min(c, key=lambda x: x[4])
            best[(want, nm, mb, gap)] = b
            P('%-22s %5.2f %3d %4.2f %10.5f %6.1f%% %10.0f %8.0f %8.1f%%' % (nm, mb, gap, want, b[2], 100 * b[3], b[4], b[5], 100 * b[6]))
np.save(X.DATA + 'a3_res.npy', np.array(res, dtype=object), allow_pickle=True)
open(OUT + 'a3_frontier.txt', 'w').write('\n'.join(lines) + '\n')
