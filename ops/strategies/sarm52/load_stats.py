#!/usr/bin/env python3
"""dip52-sarm: per-slot scoring load and the degraded-input sensitivities, Mayhem only (from sarm_re.py's cand_preds.npz)."""
import numpy as np, json
O = '/home/it/sniper-studies/sniper-sarm-shadow/engine_port/out/'
z = np.load(O + 'cand_preds.npz'); mints = json.load(open(O + 'mints.json'))['mints']
fl = json.load(open('/home/it/sniper-data/mayhem/cont_flags.json')); fl.update({k: v for k, v in json.load(open(O + 'flags_extra.json')).items() if fl.get(k) is None})
mf = np.array([fl.get(m) is True for m in mints]); may = mf[z['om']]; unk = np.array([fl.get(m) is None for m in mints])[z['om']]
s = z['os']; n = int(s.max() - s.min() + 1)
print('candidate token-slots', len(s), 'mayhem', int(may.sum()), 'unknown flag', int(unk.sum()), 'slots', n)
for nm, mask in (('all tokens', np.ones(len(s), bool)), ('mayhem', may)):
    c = np.bincount(s[mask] - s.min(), minlength=n); print(nm, 'candidates per slot: mean', round(float(c.mean()), 2), 'p50', np.percentile(c, 50), 'p99', np.percentile(c, 99), 'max', int(c.max()))
a = z['gate'] & (z['pred'] >= 30)
c = np.bincount(s[may & a] - s.min(), minlength=n); print('mayhem armed token-slots per slot: mean', round(float(c.mean()), 3), 'p99', np.percentile(c, 99), 'max', int(c.max()), '| distinct mayhem candidate mints', len(np.unique(z['om'][may])))
a3 = z['gate'] & (z['pred_noledger'] >= 30); a2 = z['gate'] & (z['pred_tau05'] >= 30)
print('MAYHEM armed slots: exact', int((a & may).sum()), '| empty ledger', int((a3 & may).sum()), 'both', int((a & a3 & may).sum()), '| mid-slot clock', int((a2 & may).sum()), 'agreement', round(float((a == a2)[may].mean()), 5))
print('ALL armed slots: exact', int(a.sum()), '| empty ledger', int(a3.sum()), '| mid-slot clock', int(a2.sum()), 'agreement', round(float((a == a2).mean()), 5))
