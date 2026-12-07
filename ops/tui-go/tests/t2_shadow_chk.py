#!/usr/bin/env python3
"""T2 shadow paper by an independent pass over a run journal (the ARMS card's numbers): windows, row c fills, wins, the paper
after the tip + 2 tx and the failed tries, the windows live armed, live filled.    python3 tests/t2_shadow_chk.py RUN.jsonl"""
import json, sys
p = sys.argv[1]
wins = []; cur = {}; sess = -1
live = {}  # sig -> filled?
arms = {}  # sess|w -> (sig, mint, kind)
fills = set()
for line in open(p, 'rb'):
    if b'"ev":"presend_' not in line and b'"ev":"run_start"' not in line:
        continue
    try: d = json.loads(line)
    except Exception: continue
    ev = d.get('ev')
    if ev == 'run_start':
        sess += 1; continue
    w = d.get('w')
    if ev == 'presend_arm':
        cur[(sess, w)] = len(wins); wins.append({'sig': d.get('sig'), 'exit': None, 'slots': None})
    elif ev == 'presend_exit' and d.get('row') == 'c':
        i = cur.get((sess, w))
        if i is not None:
            wins[i]['exit'] = d.get('net_cheap', d.get('pnl', 0.0))
    elif ev == 'presend_disarm':
        i = cur.get((sess, w)); c = (d.get('rows') or {}).get('c') or {}
        if i is not None and c.get('armed'):
            wins[i]['slots'] = int(c.get('slots', 0))
    elif ev == 'presend_live_arm':
        kind = d.get('kind') or 't2'
        trig = d.get('trig') or {}
        mint = d.get('mint') or trig.get('mint')
        sig = trig.get('sig') if kind == 't2' else (d.get('dump') or {}).get('sig')
        arms[(sess, w)] = (sig, mint, kind)
    elif ev == 'presend_live_fill':
        fills.add((sess, w, d.get('mint')))
t2 = {}
for (s, w), (sig, mint, kind) in arms.items():
    if kind == 't2' and sig:
        t2[sig] = t2.get(sig, False) or ((s, w, mint) in fills)
N = len(wins); F = 0; W = 0; tot = 0; aN = 0; aF = 0; aV = 0; m = 0
for x in wins:
    v, n = 0.0, 0
    if x['exit'] is not None:
        v, n = x['exit'], 1
    if x['slots'] is not None:
        v -= max(20 * x['slots'] - n, 0) * 5060 / 1e9
    tot += v
    if n:
        F += 1; W += v > 0
    if x['sig'] in t2:
        aN += 1; aV += v
        if n:
            aF += 1; m += t2[x['sig']]
print(f"windows {N} fills {F} wins {W} all {tot:+.4f} armed_windows {aN} armed_fills {aF} armed {aV:+.4f} live_filled {m}")
