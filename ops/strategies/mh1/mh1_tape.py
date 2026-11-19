#!/usr/bin/env python3
"""MH1: flatten the decoded Mayhem recording (sniper-mayhem-bots/out/r3_may.parquet, built from the collector's raw chunks by r3_decode.py +
r3_build.py) into the replay tape of src/bin/mh1_replay.rs and mh1_ref.py: one JSON row per executed trade in chain order
  [slot, idx, mint, user, agent 0|1, buy 0|1, sol, tok, vsol, vtok, rsol]
usage: mh1_tape.py OUT.jsonl --day 11-18 [--mints N]      (--day = one PKT day + 400 slots of tail; --mints N: only the N busiest tokens, for a fixture)"""
import sys, json, argparse, numpy as np, pandas as pd
ap = argparse.ArgumentParser(); ap.add_argument('out'); ap.add_argument('--day', default='11-18'); ap.add_argument('--mints', type=int, default=0); ap.add_argument('--slots', type=int, default=0); a = ap.parse_args()
O = '/home/it/sniper-studies/sniper-mayhem-bots/out/'
T = pd.read_parquet(O + 'r3_may.parquet'); T = T[T.vsol > 0]
d = pd.to_datetime((T.bt + 18000), unit='s').dt.strftime('%m-%d')
s0, s1 = int(T.s[d == a.day].min()), int(T.s[d == a.day].max()) + 400
if a.slots: s1 = s0 + a.slots
T = T[(T.s >= s0) & (T.s <= s1)]
if a.mints:
    top = T[T.ag].groupby('m').size().sort_values(ascending=False); pick = top.index[20:20 + a.mints]; T = T[T.m.isin(pick)]
T = T.sort_values(['s', 'i', 'k', 'm'], kind='stable')
M = json.load(open(O + 'r3_mints.json')); U = json.load(open(O + 'r3_users.json'))
with open(a.out, 'w') as f:
    for r in T.itertuples(index=False):
        f.write(json.dumps([int(r.s), int(r.i), M[str(r.m)], U[str(r.u)], int(r.ag), int(r.buy), int(r.sol), int(r.tok), int(r.vsol), int(r.vtok), int(r.rsol)], separators=(',', ':')) + '\n')
print('rows', len(T), 'slots', s0, s1, 'mints', T.m.nunique(), 'agent rows', int(T.ag.sum()))
