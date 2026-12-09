"""a6_precision.py: the PICK SHARE of the engine's probes (precision) at tighter operating points (owner 9 Dec ~9:40 PM PKT "picks-direct": recall
does not matter for a landing test, precision does). Engine gates: wallet-table score >= x, buy >= min_buy, vSOL < max_vsol, age >= 3, not
creator, never 100 vSOL, <= 6 h, one per token per 3 slots among the filtered. Per point: precision, LWR3 picks / day caught, triggers / day,
recall, and whether the caught picks look like all picks (LWR3 score, vSOL, age, trigger SOL medians; share age >= 100). 12-07, 12-08 full;
12-09 partial (scaled to 24 h). MODELLED picks on MEASURED events. Output: out/a6_precision.txt"""
import sys, os, numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import lwx as X
OUT = '/home/it/sniper-studies/sniper-dip72-probe/out/'
E = dict(np.load(X.DATA + 'a2_eval.npz'))
KEEP = 6 * 3600 * 1000 // 212
o = np.lexsort((E['s'], E['tokg'])); TG_O = E['tokg'][o].astype(np.int64); S_O = E['s'][o].astype(np.int64)
hours = {d: (X.unix_of(E['s'][E['day'] == d].max()) - X.unix_of(E['s'][E['day'] == d].min())) / 3600.0 for d in [0, 1, 2]}
lines = []
def P(s=''): print(s, flush=True); lines.append(s)
def desc(m):
    return 'sc %.4f vsol %4.1f age %5.0f sol %4.2f age100 %3.0f%%' % (np.median(E['sc'][m]), np.median(E['vsol'][m]), np.median(E['age'][m]), np.median(E['sol'][m]), 100 * (E['age'][m] >= 100).mean())
allp = E['pick'] & (E['day'] <= 1)
P('ALL LWR3 picks 12-07/08 (n %d): %s' % (allp.sum(), desc(allp)))
P('%-28s | %-34s | %-34s | %-34s | caught picks look like' % ('score / min_buy / max_vsol', '12-07 prec picks/d trig/d recall', '12-08', '12-09 (24 h scaled)'))
res = []
for vmx in [82, 60, 50]:
    for mb in [0.5, 1.0, 2.0]:
        for th in [0.0125, 0.03, 0.05, 0.1, 0.15, 0.2, 0.3, 0.4]:
            sel = (E['age'] >= 3) & ~E['iscr'] & (E['vsol'] < vmx) & (E['vmax'] < 100.0) & (E['age'] <= KEEP) & (E['sol'] >= mb) & (E['lw'] >= th)
            acc = np.zeros(len(sel), bool); acc[o] = X._dedupe(TG_O, S_O, sel[o], 3)
            cells = []; pr = []
            for d in [0, 1, 2]:
                m = E['day'] == d; f = 24.0 / hours[d]
                hit = (acc & E['pick'] & m).sum(); tr = acc[m].sum(); npk = (E['pick'] & m).sum()
                cells.append('%4.0f%% %5.0f %6.0f %4.0f%%' % (100 * hit / max(tr, 1), hit * f, tr * f, 100 * hit / max(npk, 1)))
                pr.append((hit / max(tr, 1), hit * f, tr * f, hit / max(npk, 1)))
            cp = acc & E['pick'] & (E['day'] <= 1)
            res.append((th, mb, vmx, pr))
            P('%6.4f / %3.1f / %2d            | %-34s | %-34s | %-34s | %s' % (th, mb, vmx, *cells, desc(cp) if cp.sum() > 20 else '-'))
np.save(X.DATA + 'a6_res.npy', np.array(res, dtype=object), allow_pickle=True)
open(OUT + 'a6_precision.txt', 'w').write('\n'.join(lines) + '\n')
