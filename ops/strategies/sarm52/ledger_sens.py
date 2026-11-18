#!/usr/bin/env python3
"""dip52-sarm: which ledger does the th30 decision need? On the 250k sampled scored rows (all tokens): blank one ledger family at
a time (as an engine with that ledger empty would see it) and count the armed rows kept."""
import json, numpy as np, pandas as pd
O = '/home/it/sniper-studies/sniper-sarm-shadow/engine_port/out/'
meta = json.load(open(O + 'parity_meta.json')); n = meta['n']; names = meta['names']
X = np.fromfile(O + 'parity_X.f32', '<f4').reshape(n, 40); p = np.fromfile(O + 'parity_pred.f64', '<f8'); g = np.fromfile(O + 'parity_gate.u8', np.uint8) > 0
M = pd.read_pickle('/home/it/sniper-studies/presend10/data/final_models.pkl')['models']['A2_s2']
ix = {k: i for i, k in enumerate(names)}; a = g & (p >= 30)
def run(label, nan_cols, zero_cols):
    Y = X.copy()
    for c in nan_cols: Y[:, ix[c]] = np.nan
    for c in zero_cols: Y[:, ix[c]] = 0
    b = g & (M.predict(Y) >= 30)
    print(f'{label:<46} armed {int(b.sum()):>6} of {int(a.sum())} exact; both {int((a & b).sum()):>6}; decision agreement {100*(a == b).mean():.2f}%')
print('rows', n, 'rows with any ledger prior present:', int((~np.isnan(X[:, ix["sel_ev"]]) | ~np.isnan(X[:, ix["tok_ev"]]) | ~np.isnan(X[:, ix["cre_ev"]])).sum()))
for c in ('sel_ev', 'tok_ev', 'cre_ev'): print(' ', c, 'present on', f'{100*(~np.isnan(X[:, ix[c]])).mean():.1f}% of rows; median', round(float(np.nanmedian(X[:, ix[c]])), 1), '; among armed rows median', round(float(np.nanmedian(X[a, ix[c]])), 1))
run('no seller ledger', ['sel_ev', 'selfol_ev'], ['sel_n'])
run('no token ledger', ['tok_ev'], ['tok_n'])
run('no creator ledger', ['cre_ev', 'crefol_ev'], ['cre_n'])
run('token ledger only', ['sel_ev', 'selfol_ev', 'cre_ev', 'crefol_ev'], ['sel_n', 'cre_n'])
run('seller ledger only', ['tok_ev', 'cre_ev', 'crefol_ev'], ['tok_n', 'cre_n'])
run('no ledger at all', ['sel_ev', 'selfol_ev', 'tok_ev', 'cre_ev', 'crefol_ev'], ['sel_n', 'tok_n', 'cre_n'])
run('no bot / fleet lists (0)', [], ['bots100_s', 'fleet100_s', 'fl_buy2_s', 'fl_fail2', 'fl_fail8'])
run('hour fixed at 12', [], [])
Y = X.copy(); Y[:, ix['hour']] = 12; b = g & (M.predict(Y) >= 30); print(f'{"hour := 12":<46} armed {int(b.sum()):>6}; agreement {100*(a == b).mean():.2f}%')
Y = X.copy(); Y[:, ix['nonbot_b20_s']] = X[:, ix['n20_s']] - X[:, ix['sells20_s']]; Y[:, ix['bots100_s']] = 0; b = g & (M.predict(Y) >= 30); print(f'{"no bot list (every buyer non-bot)":<46} armed {int(b.sum()):>6}; agreement {100*(a == b).mean():.2f}%')
