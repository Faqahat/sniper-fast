#!/usr/bin/env python3
"""dip80: the paper helper's rules on a synthetic journal (python3 -I ops/rtwin/test_rtwin_ahead.py): the own twin and the test wallet are never
counted; the trigger and everything before it are not counted; same slot -> the index decides; landed beats unseen; both unseen -> dropped;
a missing index in the twin's slot is counted apart; an external tape's failed rival buys are counted apart."""
import json, os, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
W = 'TestWallet1111111111111111111111111111111111'


def pair(pid, cell, a, b, trig=(1000, 40)):
    def side(name, x, other):
        res, slot, idx, sig = x
        return {'side': name, 'recipe': {'recipe': 'A' if name == 'A' else {'L': 'B-lanes', 'F': 'B-fee', 'P': 'A'}[cell]}, 'result': res,
                'landed': None if res == 'unseen' else {'slot': slot, 'idx': idx, 't_rx': 1_000_000_000 + slot * 400_000_000 + (idx or 0) * 1000},
                'sig': None if res == 'unseen' else sig, 'own_twin_sig': None if other[0] == 'unseen' else other[3], 'spill': None if res == 'unseen' else slot > trig[0],
                'lanes': ['nozomi'], 'winning_lanes': None if res == 'unseen' else ['nozomi'], 'written_first': name == 'A', 'tip_paid': 0, 'fee_paid': 0}
    return {'ev': 'rtwin_pair', 'pair': pid, 'cell': cell, 'mint': f'M{pid}', 'trigger': {'sig': 'T', 'slot': trig[0], 'idx': trig[1]}, 'leader': 'L', 'client': 'JitoLabs',
            'written_first': 'A', 'sides': [side('A', a, b), side('B', b, a)], 'round_trip': {'pnl': -1000}, 'budget': {'wallet': W}}


def tape(pid, rows):
    return [{'ev': 'rtwin_tape', 'pair': pid, 'mint': f'M{pid}', 'sig': s, 'slot': sl, 'idx': i, 'j': 0, 'user': u, 'buy': b, 'sol': 1, 'tok': 1, 'own': u == W}
            for (sl, i, u, b, s) in rows]


def main():
    recs = []
    # pair 1 (L): A at (1000, 50), B at (1001, 5). Rivals: (1000, 30) before the trigger: never; (1000, 40) = the trigger's index: never;
    # (1000, 45) buy: ahead of both; (1000, 60) sell: ahead of B only; (1001, 3) buy: ahead of B; the own twins / our sells never
    recs.append(pair(1, 'L', ('landed', 1000, 50, 'SA1'), ('landed', 1001, 5, 'SB1')))
    recs += tape(1, [(1000, 30, 'R1', True, 'x1'), (1000, 40, 'R0', True, 'T'), (1000, 45, 'R2', True, 'x2'), (1000, 50, W, True, 'SA1'), (1000, 60, 'R3', False, 'x3'),
                     (1001, 3, 'R4', True, 'x4'), (1001, 5, W, True, 'SB1'), (1001, 9, W, False, 'sell1'), (1001, 11, 'R5', True, 'x5')])
    # pair 2 (F): both in slot 1000: B (idx 44) before A (idx 70)
    recs.append(pair(2, 'F', ('landed', 1000, 70, 'SA2'), ('landed', 1000, 44, 'SB2')))
    recs += tape(2, [(1000, 42, 'R1', True, 'y1'), (1000, 44, W, True, 'SB2'), (1000, 50, 'R2', True, 'y2'), (1000, 70, W, True, 'SA2')])
    # pair 3 (P): both unseen -> dropped; pair 4 (P): A unseen, B landed -> B first; pair 5 (L): same slot, A's index unknown -> unordered
    recs.append(pair(3, 'P', ('unseen', 0, None, None), ('unseen', 0, None, None)))
    recs.append(pair(4, 'P', ('unseen', 0, None, None), ('landed', 1002, 7, 'SB4')))
    recs += tape(4, [(1001, 1, 'R1', True, 'z1'), (1002, 6, 'R2', True, 'z2')])
    recs.append(pair(5, 'L', ('landed', 1000, None, 'SA5'), ('landed', 1000, 66, 'SB5')))
    recs += tape(5, [(1000, 41, 'R1', True, 'w1'), (1000, 80, 'R2', True, 'w2')])
    d = tempfile.mkdtemp()
    j = os.path.join(d, 'dip.jsonl')
    with open(j, 'w') as f:
        for r in recs:
            f.write(json.dumps(r) + '\n')
    out = subprocess.run([sys.executable, '-I', os.path.join(HERE, 'rtwin_ahead.py'), j, '--out', d], capture_output=True, text=True, check=True).stdout
    import csv
    tw = {(int(r['pair']), r['side']): r for r in csv.DictReader(open(os.path.join(d, 'rtwin_twins.csv')))}
    pr = {int(r['pair']): r for r in csv.DictReader(open(os.path.join(d, 'rtwin_pairs.csv')))}
    def ah(p, s, k='ahead_buys'):
        v = tw[(p, s)][k]
        return None if v == '' else int(v)
    assert (ah(1, 'A'), ah(1, 'A', 'ahead_sells')) == (1, 0), tw[(1, 'A')]
    assert (ah(1, 'B'), ah(1, 'B', 'ahead_sells')) == (2, 1), tw[(1, 'B')]
    assert pr[1]['first'] == 'A' and pr[1]['d_ahead_buys'] == '1'
    assert pr[2]['first'] == 'B' and ah(2, 'B') == 1 and ah(2, 'A') == 2, (pr[2], tw[(2, 'A')], tw[(2, 'B')])
    assert pr[3]['first'] == 'dropped' and ah(3, 'A') is None and ah(3, 'B') is None
    assert pr[4]['first'] == 'B' and ah(4, 'B') == 2 and ah(4, 'A') is None
    assert pr[5]['first'] == 'unordered' and ah(5, 'A') == 0 and ah(5, 'A', 'same_slot_unknown') == 2 and ah(5, 'B') == 1
    assert 'dropped (both unseen) 1' in out and 'P(B first) 1/1' in out, out
    # an external tape: a failed rival buy is counted apart; the test wallet given by --wallet is excluded as well
    import pandas as pd
    t = pd.DataFrame([dict(mint='M1', s=1000, i=46, signer0='R9', ok=False, buy=True, sig='f1'), dict(mint='M1', s=1000, i=45, signer0='R2', ok=True, buy=True, sig='x2'),
                      dict(mint='M1', s=1000, i=50, signer0=W, ok=True, buy=True, sig='SA1')])
    tp = os.path.join(d, 'tape.parquet')
    t.to_parquet(tp)
    subprocess.run([sys.executable, '-I', os.path.join(HERE, 'rtwin_ahead.py'), j, '--tape', tp, '--out', d, '--wallet', W], capture_output=True, text=True, check=True)
    tw = {(int(r['pair']), r['side']): r for r in csv.DictReader(open(os.path.join(d, 'rtwin_twins.csv')))}
    assert (tw[(1, 'A')]['ahead_buys'], tw[(1, 'A')]['ahead_failed']) == ('1', '1'), tw[(1, 'A')]
    print('test_rtwin_ahead: OK (5 pairs, the order rules, own twin / wallet excluded, failed rival buys apart)')


if __name__ == '__main__':
    main()
