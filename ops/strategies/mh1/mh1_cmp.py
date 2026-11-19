#!/usr/bin/env python3
"""MH1 parity: mh1_replay (Rust) vs mh1_ref.py (Python) records, window for window (key: mint + arming agent trade slot).
Every field is compared: integers / strings / booleans exactly, floats to 1e-9 relative. Then the paper totals of the tape.
usage: mh1_cmp.py RUST.jsonl PY.jsonl"""
import sys, json, math
def load(p):
    d = {}
    for ln in open(p):
        r = json.loads(ln); d[(r['mint'], r['ag_slot'])] = r
    return d
A, B = load(sys.argv[1]), load(sys.argv[2])
def same(x, y, path, bad):
    if isinstance(x, dict) and isinstance(y, dict):
        for k in set(x) | set(y):
            if k not in x or k not in y: bad.append(path + k + ':missing'); continue
            same(x[k], y[k], path + k + '.', bad)
    elif isinstance(x, list) and isinstance(y, list):
        if len(x) != len(y): bad.append(path + 'len'); return
        for n, (u, v) in enumerate(zip(x, y)): same(u, v, f'{path}{n}.', bad)
    elif isinstance(x, bool) or isinstance(y, bool) or isinstance(x, str) or isinstance(y, str) or x is None or y is None:
        if x != y: bad.append(path.rstrip('.'))
    else:
        if not (x == y or abs(x - y) <= 1e-9 * max(abs(x), abs(y), 1e-12)): bad.append(path.rstrip('.'))
only_a = set(A) - set(B); only_b = set(B) - set(A); nbad = 0; fields = {}; cells = 0; cellbad = 0
for k in set(A) & set(B):
    bad = []; same(A[k], B[k], '', bad)
    cells += 6
    if bad:
        nbad += 1
        for f in bad: fields[f] = fields.get(f, 0) + 1
print(f'windows: rust {len(A):,}, python {len(B):,}, in both {len(set(A)&set(B)):,}, only rust {len(only_a)}, only python {len(only_b)}; windows with any differing field {nbad}', fields if fields else '')
ends = {}
for r in A.values(): ends[r['end']] = ends.get(r['end'], 0) + 1
print('ends:', ends, '| armed slots', sum(r['armed_slots'] for r in A.values()), '| crossing trade is the agent', sum(1 for r in A.values() if r['x_slot'] and r['x_agent']), 'of', sum(1 for r in A.values() if r['x_slot']))
dp = [abs(r['drop_pred'] - r['drop_real']) for r in A.values() if r['x_slot'] and r['x_agent'] and r['drop_pred'] is not None]
if dp: dp.sort(); print(f'agent crossings: predicted (from the implied b) vs realised drop |diff| q50 {dp[len(dp)//2]:.5f} q99 {dp[int(len(dp)*.99)]:.5f} max {dp[-1]:.4f} (n {len(dp)})')
print('| row | paper fills (rust / python) | net SOL, tokens out of the pool (rust / python) | cautious (rust / python) | win | TP exits |'); print('|---|---|---|---|---|---|')
for j, row in enumerate([5, 10, 20, 40, 80, 'next']):
    def tot(D):
        f = [r['rows'][j] for r in D.values() if r['rows'][j]['fill']]; return len(f), sum(x['pnl'] for x in f), sum(x['pnl_c'] for x in f), sum(1 for x in f if x['pnl'] > 0), sum(1 for x in f if x['exit'] == 'tp')
    a = tot(A); b = tot(B)
    print(f'| {row} | {a[0]:,} / {b[0]:,} | {a[1]:+.4f} / {b[1]:+.4f} | {a[2]:+.4f} / {b[2]:+.4f} | {100*a[3]/max(1,a[0]):.0f}% | {100*a[4]/max(1,a[0]):.0f}% |')
t3 = sum(r['tries'][0] for r in A.values()); t5 = sum(r['tries'][1] for r in A.values())
print(f'tries a pre-send would send: {t3:,} at 3 / slot, {t5:,} at 5 / slot; bill at 5,110: {t3*5110e-9:.2f} / {t5*5110e-9:.2f} SOL; at 10,500: {t3*10500e-9:.2f} / {t5*10500e-9:.2f} SOL')
fm = sum(1 for r in A.values() if r['fmn_idx'] is not None); q8 = sum(1 for r in A.values() if r['q8_idx'] is not None); ob = sum(1 for r in A.values() if r['bot_idx'] is not None); nx = sum(1 for r in A.values() if r['x_slot'])
print(f'crossings {nx:,}: FMN bought behind in the slot {fm:,}, 8qt {q8:,}, another listed bot {ob:,}, anyone {sum(1 for r in A.values() if r["buy1_idx"] is not None):,}')
sys.exit(0 if (not only_a and not only_b and nbad == 0) else 1)
