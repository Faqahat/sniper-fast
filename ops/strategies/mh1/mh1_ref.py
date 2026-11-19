#!/usr/bin/env python3
"""MH1 Python reference: the frozen rule of src/mh1.rs written a second time, independently, over the same flattened tape
(mh1_tape.py). One JSON record per window, the same fields; mh1_cmp.py compares it with mh1_replay's output window for window.
usage: mh1_ref.py TAPE.jsonl OUT.jsonl [alt]"""
import sys, json, math
AGENT_USER = 'BwWK17cbHxwWBKZkUYvzxLcNQ1YVyaFezduWbtm2de6s'; FMN = 'FMN9nz2fs1X9XEVLi58VtQoJfsX75pySEsmvDQaTu25X'; Q8 = '8qtTJ6UPTw2gWwxrJtCjxFU8drkPRDeENZ6e9Af9QxXT'
BOTS = {'ED955oi2oV3627hjsybxxpnA2QUV4QWsBHSc36hLVNre', '4LLrpASiWyGfxhFPexKjXzGdCdC7yA4STC3BCCVpCNDy', '29osZx6o2d3CQMpzajE8cyvB9EdYeGhmaFda13CMLoCL', 'PirpGaKqx46rbCTGmsUeEYGjNmagVVoQmbXBUfXpkGM',
        'GRDBKj4zpGNJsYa9gMALKBXeepD1f1YxPgxVw7Fhwdg9', '3n2zw7DonkUMbbtCgreXdT4Zii6ZxtRBrSerUs2zP7FX'}
P = dict(lo=2, hi=3, limit=0.7, v_lo=0.15e9, v_hi=7.0e9, min_agn=10, min_age=60, size=0.057, tp=1.3, timer=23, trip_fee=0.65e-3, fail_fee=[5110e-9, 10500e-9], tries=[3, 5])
alt = len(sys.argv) > 3 and sys.argv[3] == 'alt'
if alt: P.update(tp=1.5, timer=40)
ROWS = [5, 10, 20, 40, 80, -1]; FEE = 0.0125
books = {}; wins = {}; out = []; cur = [0, 0]; stats = dict(trades=0, agent=0, windows=0, unarmed=0, ignored=0)
def predict(v, k, r, buy, b):
    if not (r > 0 and v > 0 and k > 0): return None
    sol = math.floor(r * (10000 - b) / 10000.0)
    if buy: tok = k * sol / (v + sol); r1 = r + sol; k1 = k - tok
    else:
        if sol >= v: return None
        tok = k * sol / (v - sol); r1 = r - sol; k1 = k + tok
    s1 = (v - r) * (r1 / r) * (k1 / k); v1 = r1 + s1
    return (v1 / k1) / (v / k) - 1.0
def close(m):
    w = wins.pop(m)
    rec = w['rec']
    if rec['armed_slots'] == 0: stats['unarmed'] += 1; return
    rec['tries'] = [rec['armed_slots'] * t for t in P['tries']]; rec['try_bill'] = [[rec['tries'][a] * P['fail_fee'][f] for a in range(2)] for f in range(2)]
    stats['windows'] += 1; out.append(rec)
def roll(m, upto):
    b = books.get(m)
    if b is None: return
    w = wins[m]; rec = w['rec']; v, k, r = b['v'], b['k'], b['r']; x = P['size'] * 1e9
    while True:
        st, t = w['st']
        if st == 'armed' and t <= upto: w['next'] = t + 1; w['st'] = ('waiting', 0)
        elif st == 'crossed' and t <= upto:
            anyf = False
            for j, row in enumerate(w['rows']):
                if ROWS[j] < 0: row['v'] = v; row['k'] = k
                pr = row['v'] / row['k']; rr = rec['rows'][j]; rr['row'] = ROWS[j]; rr['p_vs_limit'] = pr / w['lim']
                if pr <= w['lim']:
                    row['fill'] = True; row['tok'] = row['k'] * x / (row['v'] + x); row['pe'] = x / row['tok']; anyf = True; rr['fill'] = True; rr['tok'] = row['tok']
                else: row['done'] = True
            if anyf: w['st'] = ('holding', t); rec['end'] = 'cross'
            else: rec['end'] = 'cross_nofill'; close(m); return
        elif st == 'holding':
            opn = False
            for j, row in enumerate(w['rows']):
                if row['done']: continue
                due_tp = row['exit_at'] != 0 and row['exit_at'] <= upto; due_tm = upto >= t + P['timer']
                if due_tp or due_tm:
                    o = v * row['tok'] / (k - row['tok']) * (1 - FEE) if k > row['tok'] * 1.02 else 0.0; oc = v * row['tok'] / (k + row['tok']) * (1 - FEE)
                    rr = rec['rows'][j]; rr['exit'] = 'tp' if due_tp else 'timer'; rr['exit_slot'] = row['exit_at'] if due_tp else t + P['timer']; rr['exit_x'] = (v / k) / row['pe']
                    rr['pnl'] = (o - x * (1 + FEE)) / 1e9 - P['trip_fee']; rr['pnl_c'] = (oc - x * (1 + FEE)) / 1e9 - P['trip_fee']; row['done'] = True
                else: opn = True
            if not opn: close(m)
            return
        elif st == 'waiting':
            if w['next'] > w['hi']: rec['end'] = 'expired'; close(m); return
            if w['next'] > upto + 1: return
            if P['v_lo'] <= v <= P['v_hi']:
                pr = v / k; w['lim'] = P['limit'] * pr
                if rec['armed_slots'] == 0: rec.update(arm_slot=w['next'], arm_v=v, arm_k=k, arm_r=r, p_ref=pr * 1e9, limit=w['lim'] * 1e9)
                rec['armed_slots'] += 1; w['st'] = ('armed', w['next'])
            else: rec['band_skips'] += 1; w['next'] += 1
        else: return
def clock(slot):
    if slot <= cur[0]: return
    upto = slot - 1; cur[0] = slot
    for m in list(wins.keys()): roll(m, upto)
    if slot >= cur[1] + 5000:
        cur[1] = slot
        for k_ in [k_ for k_, b_ in books.items() if b_['last'] + 100000 < slot and k_ not in wins]: del books[k_]
def trade(s, i, mint, user, ag, buy, sol, tok, vsol, vtok, rsol):
    clock(s); stats['trades'] += 1
    agent = bool(ag) or user == AGENT_USER; sol = float(sol); pv = float(vsol); pk = float(vtok)
    b = books.get(mint)
    if b is None:
        v0, k0 = (pv - sol, pk + float(tok)) if buy else (pv + sol, pk - float(tok))
        r0 = float(rsol) - sol if buy else float(rsol) + sol
        b = books[mint] = dict(v=v0, k=k0, r=r0, first=s, agn=0, last=s)
    v0, k0, r0 = b['v'], b['k'], b['r']; pre_known = r0 > 0
    b['v'] = pv; b['k'] = pk; b['r'] = float(rsol); b['last'] = s
    if agent: b['agn'] += 1; stats['agent'] += 1
    b_use = None
    if agent and pre_known: b_use = int(min(10000.0, max(0.0, round_half_away(10000.0 * (1.0 - sol / r0)))))
    p1 = pv / pk; ended = False
    w = wins.get(mint)
    if w is not None:
        st, t = w['st']; rec = w['rec']
        if st == 'armed' and t == s:
            if p1 <= w['lim']:
                rec.update(x_slot=s, x_idx=i, x_agent=agent, x_sol=sol / 1e9, x_b=b_use, x_b_fed=False, drop_real=1.0 - p1 / (v0 / k0), x_v0=v0, x_k0=k0, x_r0=r0, x_v1=pv, x_k1=pk, x_r1=float(rsol))
                mv = predict(v0, k0, r0, bool(buy), b_use) if (agent and b_use is not None) else None
                rec['drop_pred'] = None if mv is None else -mv
                for row in w['rows']: row['v'] = pv; row['k'] = pk
                w['st'] = ('crossed', t)
            elif agent: rec['end'] = 'agent_traded'; ended = True
        elif st == 'crossed' and t == s:
            for j, row in enumerate(w['rows']):
                if ROWS[j] >= 0 and i <= rec['x_idx'] + ROWS[j]: row['v'] = pv; row['k'] = pk
            if buy and not agent:
                if rec['buy1_idx'] is None: rec['buy1_idx'] = i
                if user == FMN:
                    if rec['fmn_idx'] is None: rec['fmn_idx'] = i
                elif user == Q8:
                    if rec['q8_idx'] is None: rec['q8_idx'] = i
                elif rec['bot_idx'] is None and user in BOTS: rec['bot_idx'] = i; rec['bot'] = user[:8]
        elif st == 'holding':
            if agent and buy and s > t:
                for row in w['rows']:
                    if not row['done'] and row['exit_at'] == 0 and p1 / row['pe'] >= P['tp']: row['exit_at'] = s
        elif st == 'waiting':
            if agent: rec['end'] = 'agent_traded'; ended = True
    if ended: close(mint)
    if agent:
        if mint in wins: stats['ignored'] += 1
        elif b['agn'] >= P['min_agn'] and s >= b['first'] + P['min_age']:
            rec = dict(kind='mh1', params='alt' if alt else 'v1', mint=mint, ag_slot=s, ag_idx=i, ag_buy=bool(buy), ag_n=b['agn'], ag_b=b_use, arm_slot=0, armed_slots=0, band_skips=0, arm_v=0.0, arm_k=0.0, arm_r=0.0, p_ref=0.0, limit=0.0,
                       end='end', x_slot=0, x_idx=0, x_agent=False, x_sol=0.0, x_b=None, x_b_fed=False, drop_pred=None, drop_real=0.0, x_v0=0.0, x_k0=0.0, x_r0=0.0, x_v1=0.0, x_k1=0.0, x_r1=0.0,
                       buy1_idx=None, fmn_idx=None, q8_idx=None, bot_idx=None, bot=None, rows=[dict(row=0, fill=False, p_vs_limit=0.0, tok=0.0, exit='', exit_slot=0, exit_x=0.0, pnl=0.0, pnl_c=0.0) for _ in ROWS],
                       tries=[0, 0], try_bill=[[0.0, 0.0], [0.0, 0.0]], size=P['size'], trip_fee=P['trip_fee'])
            wins[mint] = dict(st=('waiting', 0), next=s + P['lo'], hi=s + P['hi'], lim=0.0, rec=rec, rows=[dict(v=0.0, k=0.0, fill=False, tok=0.0, pe=0.0, exit_at=0, done=False) for _ in ROWS])
def round_half_away(x): return math.floor(x + 0.5) if x >= 0 else -math.floor(-x + 0.5)
for ln in open(sys.argv[1]):
    a = json.loads(ln); trade(*a)
clock(cur[0] + P['timer'] + P['hi'] + 2)
for m in list(wins.keys()): close(m)
with open(sys.argv[2], 'w') as f:
    for r in out: f.write(json.dumps(r) + '\n')
print(stats, 'records', len(out))
