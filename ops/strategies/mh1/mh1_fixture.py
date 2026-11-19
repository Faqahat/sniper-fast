#!/usr/bin/env python3
"""MH1: the small committed fixture for the engine tests (testdata/mh1/): a tape of a few tokens (tape.mh1, the replay format) and
the Python reference's windows on it, compact (expect_v1.mh1 / expect_alt.mh1): one JSON array per window
  [mint, ag_slot, ag_idx, ag_n, ag_b, end, arm_slot, armed_slots, x_slot, x_idx, x_agent, x_b, drop_pred, drop_real, buy1_idx, fmn_idx, q8_idx, bot_idx,
   [[fill, exit, exit_slot, pnl, pnl_c] x 6 rows], tries3, tries5]
usage: mh1_fixture.py   (needs out/r3_may.parquet; runs mh1_tape.py + mh1_ref.py)"""
import os, sys, json, subprocess
H = os.path.dirname(os.path.abspath(__file__)); TD = os.path.join(H, '..', '..', '..', 'testdata', 'mh1'); os.makedirs(TD, exist_ok=True)
S = '/home/it/sniper-studies/sniper-mayhem-bots/out/mh1/'; os.makedirs(S, exist_ok=True)
subprocess.check_call([sys.executable, H + '/mh1_tape.py', TD + '/tape.mh1', '--day', '11-18', '--mints', '14', '--slots', '9000'])
for tag in ('v1', 'alt'):
    subprocess.check_call([sys.executable, H + '/mh1_ref.py', TD + '/tape.mh1', S + f'fix_{tag}.jsonl'] + (['alt'] if tag == 'alt' else []))
    n = 0; nx = 0
    with open(TD + f'/expect_{tag}.mh1', 'w') as f:
        for ln in open(S + f'fix_{tag}.jsonl'):
            r = json.loads(ln); n += 1; nx += r['x_slot'] > 0
            f.write(json.dumps([r['mint'], r['ag_slot'], r['ag_idx'], r['ag_n'], r['ag_b'], r['end'], r['arm_slot'], r['armed_slots'], r['x_slot'], r['x_idx'], r['x_agent'], r['x_b'], r['drop_pred'], r['drop_real'],
                                r['buy1_idx'], r['fmn_idx'], r['q8_idx'], r['bot_idx'], [[x['fill'], x['exit'], x['exit_slot'], x['pnl'], x['pnl_c']] for x in r['rows']], r['tries'][0], r['tries'][1]], separators=(',', ':')) + '\n')
    print(tag, 'windows', n, 'crossings', nx, 'bytes', os.path.getsize(TD + f'/expect_{tag}.mh1'))
print('tape bytes', os.path.getsize(TD + '/tape.mh1'))
