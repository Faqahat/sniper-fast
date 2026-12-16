#!/usr/bin/env python3
"""dip80 reactive twin landing test: the PAPER side (spec ~/sniper-handoff/dip80/SPEC_reactive_twin.md, plan v2.1 sections 4-5).

Joins the engine's pairs (rtwin_pair records of the dip journal) with a TAPE of the pair's token and counts, per twin, the RIVAL trades
that landed AHEAD of it: after the trigger (a later slot, or the trigger's slot at a higher block index) and before the twin (an earlier
slot, or the twin's slot at a lower index). OUR OWN TWIN IS NEVER COUNTED (nor any trade of the test wallet: the other twin, our sells).

Landing order of a pair (the plan's rules): the earlier slot wins; the same slot -> the lower block index wins; landed beats unseen;
both unseen -> the pair is DROPPED (counted). A twin that landed FAILED (slippage / deadline) was in the block: it counts as landed for the
order and the count (flagged). A same-slot pair with a missing block index (a landing seen only by the RPC poll) is UNORDERED (counted).

The tape (one of):
  --tape FILE       parquet / csv / jsonl with columns mint, s (or slot), i (or idx), and any of signer0 (or user), ok, buy, sig.
                    Rows with ok == false (rival buys that failed: the analysis host's tape has them) are counted apart.
  (default)         the journal's own rtwin_tape records (every executed OK trade of a pair's token while the pair was open; the
                    executed feed carries no failed rival txs, so "failed ahead" is then empty)
The ms endpoint: the engine's timing records (kind "rtwin": land_ms_bmix / land_ms_pos with --clock2) per twin; d = B - A on same-slot
pairs. Without them the executed feed's arrival difference (t_rx) stands in (labelled).

usage: rtwin_ahead.py JOURNAL [JOURNAL ...] [--tape FILE] [--out DIR] [--wallet PUBKEY]
writes DIR/rtwin_twins.csv (one row per twin), DIR/rtwin_pairs.csv (one row per pair) and prints the summary per cell.
"""
import argparse, collections, json, math, os, sys


def load_journal(paths):
    pairs, tape, timing = [], collections.defaultdict(list), {}
    for p in paths:
        with open(p) as f:
            for line in f:
                if '"rtwin_' not in line and '"timing"' not in line:
                    continue
                try:
                    r = json.loads(line)
                except ValueError:
                    continue
                ev = r.get('ev')
                if ev == 'rtwin_pair':
                    pairs.append(r)
                elif ev == 'rtwin_tape':
                    tape[r['mint']].append(dict(s=r['slot'], i=r['idx'], user=r['user'], ok=True, buy=r['buy'], sig=r['sig'], own=r.get('own', False)))
                elif ev == 'timing' and r.get('kind') == 'rtwin':
                    timing[r['buy_sig']] = r
                    if r.get('buy_sig_seen'):
                        timing[r['buy_sig_seen']] = r
    return pairs, tape, timing


def load_tape(path):
    import pandas as pd
    if path.endswith('.parquet'):
        d = pd.read_parquet(path)
    elif path.endswith('.csv'):
        d = pd.read_csv(path)
    else:
        d = pd.read_json(path, lines=True)
    ren = {'slot': 's', 'idx': 'i', 'signer0': 'user'}
    d = d.rename(columns={k: v for k, v in ren.items() if k in d.columns and v not in d.columns})
    for c, dv in (('ok', True), ('buy', True), ('sig', None), ('user', None)):
        if c not in d.columns:
            d[c] = dv
    out = collections.defaultdict(list)
    for r in d[['mint', 's', 'i', 'user', 'ok', 'buy', 'sig']].itertuples(index=False):
        out[r.mint].append(dict(s=int(r.s), i=int(r.i), user=r.user, ok=bool(r.ok), buy=bool(r.buy), sig=r.sig, own=False))
    return out


def side_key(sd):
    """(slot, idx or None) of a twin that was in a block (landed or landed_failed); None = unseen"""
    l = sd.get('landed')
    if sd.get('result') == 'unseen' or not l:
        return None
    return (l['slot'], l.get('idx'))


def order(a, b):
    """'A' / 'B' / 'unordered' / 'dropped' by the plan's rules"""
    ka, kb = side_key(a), side_key(b)
    if ka is None and kb is None:
        return 'dropped'
    if kb is None:
        return 'A'
    if ka is None:
        return 'B'
    if ka[0] != kb[0]:
        return 'A' if ka[0] < kb[0] else 'B'
    if ka[1] is None or kb[1] is None:
        return 'unordered'
    return 'A' if ka[1] < kb[1] else 'B'


def ahead(rows, trig, sd, own_users, own_sigs):
    """rival trades between the trigger and the twin (own twin / test wallet excluded): dict of counts, None when the twin is unseen"""
    k = side_key(sd)
    if k is None:
        return None
    ts, ti = trig['slot'], trig.get('idx')
    ls, li = k
    c = collections.Counter()
    for r in rows:
        if r['own'] or (r['user'] is not None and r['user'] in own_users) or (r['sig'] is not None and r['sig'] in own_sigs):
            continue
        after = r['s'] > ts or (r['s'] == ts and ti is not None and r['i'] > ti)
        if not after:
            continue
        if r['s'] < ls:
            before = True
        elif r['s'] == ls:
            if li is None:
                c['same_slot_unknown'] += 1
                continue
            before = r['i'] < li
        else:
            before = False
        if not before:
            continue
        if not r['ok']:
            c['failed'] += 1
        elif r['buy']:
            c['buys'] += 1
        else:
            c['sells'] += 1
    c['all'] = c['buys'] + c['sells']
    return c


def ms_of(sd, timing):
    t = timing.get(sd.get('sig') or '')
    if t:
        for k in ('land_ms_bmix', 'land_ms_pos', 'land_ms_poh'):
            if t.get(k) is not None:
                return t[k], k
    l = sd.get('landed') or {}
    return (l.get('t_rx'), 't_rx') if l.get('t_rx') else (None, None)


def wilcoxon_hl(d):
    d = [x for x in d if x is not None]
    if not d:
        return None, None, None
    w = sorted((d[i] + d[j]) / 2 for i in range(len(d)) for j in range(i, len(d)))
    hl = w[len(w) // 2]
    p = None
    try:
        from scipy.stats import wilcoxon
        if any(x != 0 for x in d):
            p = float(wilcoxon(d, alternative='less').pvalue)
    except Exception:
        pass
    return len(d), hl, p


def binom_ci(k, n):
    if n == 0:
        return None
    p, z = k / n, 1.96
    den = 1 + z * z / n
    c = (p + z * z / (2 * n)) / den
    h = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / den
    return (round(c - h, 3), round(c + h, 3))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('journal', nargs='+')
    ap.add_argument('--tape')
    ap.add_argument('--out', default='.')
    ap.add_argument('--wallet', help='the test wallet (default: from the budget field of the records)')
    a = ap.parse_args()
    pairs, jtape, timing = load_journal(a.journal)
    tape = load_tape(a.tape) if a.tape else jtape
    src = 'external tape ' + a.tape if a.tape else 'the journal\'s rtwin_tape records (executed OK trades only)'
    own_users = set([a.wallet] if a.wallet else [])
    for p in pairs:
        w = (p.get('budget') or {}).get('wallet')
        if w:
            own_users.add(w)
    twins, prow = [], []
    dropped = collections.Counter()
    for p in pairs:
        A, B = p['sides']
        o = order(A, B)
        own_sigs = {x.get('sig') for x in (A, B) if x.get('sig')} | {x.get('own_twin_sig') for x in (A, B) if x.get('own_twin_sig')}
        rows = tape.get(p['mint'], [])
        cnt = [ahead(rows, p['trigger'], s, own_users, own_sigs) for s in (A, B)]
        ms = [ms_of(s, timing) for s in (A, B)]
        same = side_key(A) is not None and side_key(B) is not None and side_key(A)[0] == side_key(B)[0]
        d_ms = (ms[1][0] - ms[0][0]) if same and ms[0][0] is not None and ms[1][0] is not None and ms[0][1] == ms[1][1] else None
        if d_ms is not None and ms[0][1] == 't_rx':
            d_ms = d_ms / 1e6
        if o == 'dropped':
            dropped[p['cell']] += 1
        for s, c, m in zip((A, B), cnt, ms):
            twins.append(dict(pair=p['pair'], cell=p['cell'], side=s['side'], recipe=s['recipe']['recipe'], client=p['client'], leader=p['leader'], result=s['result'],
                              slot=(s.get('landed') or {}).get('slot'), idx=(s.get('landed') or {}).get('idx'), slots_after=s.get('slots_after'),
                              pos_after_trigger=s.get('pos_after_trigger'), spill=s.get('spill'), written_first=s.get('written_first'),
                              lanes='+'.join(s.get('lanes') or []), winning_lanes='+'.join(s.get('winning_lanes') or []), tip_paid=s.get('tip_paid'), fee_paid=s.get('fee_paid'),
                              ahead_buys=None if c is None else c['buys'], ahead_sells=None if c is None else c['sells'], ahead_failed=None if c is None else c['failed'],
                              ahead_all=None if c is None else c['all'], same_slot_unknown=None if c is None else c['same_slot_unknown'], ms=m[0], ms_clock=m[1]))
        prow.append(dict(pair=p['pair'], cell=p['cell'], client=p['client'], leader=p['leader'], first=o, written_first=p['written_first'], same_slot=same, d_ms=d_ms,
                         d_ahead_buys=None if None in cnt else cnt[1]['buys'] - cnt[0]['buys'], d_ahead_all=None if None in cnt else cnt[1]['all'] - cnt[0]['all'],
                         pnl=p['round_trip']['pnl'], spill_A=A.get('spill'), spill_B=B.get('spill')))
    os.makedirs(a.out, exist_ok=True)
    import csv
    for name, rows in (('rtwin_twins.csv', twins), ('rtwin_pairs.csv', prow)):
        with open(os.path.join(a.out, name), 'w', newline='') as f:
            if rows:
                w = csv.DictWriter(f, fieldnames=list(rows[0].keys()))
                w.writeheader()
                w.writerows(rows)
    print(f'rtwin_ahead: {len(pairs)} pairs from {len(a.journal)} journal(s); tape: {src}; own wallet(s) excluded: {sorted(own_users)}')
    for cell in ('L', 'F', 'P'):
        pc = [r for r in prow if r['cell'] == cell]
        if not pc:
            continue
        ordered = [r for r in pc if r['first'] in ('A', 'B')]
        kb = sum(1 for r in ordered if r['first'] == 'B')
        tw = [t for t in twins if t['cell'] == cell]
        mean = lambda xs: round(sum(xs) / len(xs), 3) if xs else None
        aA = [t['ahead_buys'] for t in tw if t['side'] == 'A' and t['ahead_buys'] is not None]
        aB = [t['ahead_buys'] for t in tw if t['side'] == 'B' and t['ahead_buys'] is not None]
        dd = [r['d_ahead_buys'] for r in pc if r['d_ahead_buys'] is not None]
        dms = [r['d_ms'] for r in pc if r['d_ms'] is not None]
        n1, hl1, p1 = wilcoxon_hl(dd)
        n2, hl2, p2 = wilcoxon_hl(dms)
        unseen = {s: sum(1 for t in tw if t['side'] == s and t['result'] == 'unseen') for s in 'AB'}
        spill = {s: sum(1 for t in tw if t['side'] == s and t['spill']) for s in 'AB'}
        print(f'\nCELL {cell} (B = {"B-lanes" if cell == "L" else "B-fee" if cell == "F" else "A (placebo)"}): {len(pc)} pairs, dropped (both unseen) {dropped[cell]}, '
              f'unordered (same slot, an index missing) {sum(1 for r in pc if r["first"] == "unordered")}')
        print(f'  P(B first) {kb}/{len(ordered)} = {round(kb / len(ordered), 3) if ordered else None} (95% CI {binom_ci(kb, len(ordered))})')
        print(f'  rival buys ahead: A mean {mean(aA)} (n {len(aA)}) | B mean {mean(aB)} (n {len(aB)}) | paired B-A: n {n1} HL {hl1} Wilcoxon one-sided p {p1}')
        print(f'  same-slot d_ms (B - A): n {n2} HL {hl2} Wilcoxon one-sided p {p2} (clock: {sorted({t["ms_clock"] for t in tw if t["ms_clock"]})})')
        print(f'  unseen A {unseen["A"]} B {unseen["B"]} | spill A {spill["A"]} B {spill["B"]} | round trip {sum(r["pnl"] for r in pc) / 1e9:+.4f} SOL')
    lanes_sent, lanes_won = collections.Counter(), collections.Counter()
    for t in twins:
        for l in filter(None, t['lanes'].split('+')):
            lanes_sent[l] += 1
        for l in filter(None, t['winning_lanes'].split('+')):
            lanes_won[l] += 1
    print('\nLANES (copies sent / in the landed variant): ' + ', '.join(f'{l} {lanes_sent[l]}/{lanes_won[l]}' for l in sorted(lanes_sent)))


if __name__ == '__main__':
    sys.exit(main())
