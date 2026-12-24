#!/usr/bin/env python3
# check_log_day.py <run journal .jsonl> <pp1_replay dump of the same day> [--cut S]
# THE FIRST CHECK OF A LIVE LOG RUN: did the arm's own stream show it what the recorded tape shows? The ON slots of the journal's windows
# (pp1_window_end) against the ON slots pp1_replay makes from that day's tape with the SAME list and model. Only slots the run could decide:
# pools it followed (pp1_pool), between its first and last status; slots inside a gap / silence it reported are counted apart. A low share
# of the tape's ON slots = tries the subscription does not carry (see "pp1_include") or that came late. Read-only.
import sys, json, numpy as np
def b58id(s):
    A = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'; n = 0
    for c in s: n = n * 58 + A.index(c)
    return int.from_bytes(n.to_bytes(32, 'big')[8:16], 'little')
jf, df = sys.argv[1], sys.argv[2]
on, pools, st, modes, gaps = set(), {}, [], set(), 0
for l in open(jf, 'rb'):
    if b'"pp1_' not in l[:400] and b'"ev":"pp1_' not in l: continue
    try: v = json.loads(l)
    except ValueError: continue
    e = v.get('ev')
    if e == 'pp1_pool': pools[b58id(v['mint'])] = v['slot']
    elif e == 'pp1_window_end':
        m = b58id(v['mint']); modes.add(v.get('mode')); gaps += v.get('why') in ('gap', 'stale')
        on |= {(m, s) for s in range(v['lo'], v['hi'] + 1)}
    elif e == 'pp1_status': st.append(v)
if not st: sys.exit('no pp1_status in the journal: the arm was not on')
lo, hi = st[0]['feed']['closed'], st[-1]['feed']['closed']
E = np.fromfile(df, np.dtype([('m', '<u8'), ('ca', '<u8'), ('sc', '<f8'), ('s5', '<f8'), ('on', '<u8'), ('x', '<f4', 32)]))
E = E[(E['ca'] >= lo) & (E['ca'] <= hi)]
tp = {(int(a), int(b)) for a, b, o in zip(E['m'], E['ca'], E['on']) if o and int(a) in pools}
other = sum(1 for a, o in zip(E['m'], E['on']) if o and int(a) not in pools)
j = {x for x in on if lo <= x[1] <= hi}
both = tp & j; z = st[-1]
print(f'slots {lo}..{hi}: pools followed {len(pools)} | ON slots: tape {len(tp)} journal {len(j)} both {len(both)} = {100*len(both)/max(len(tp),1):.1f} % of the tape\'s, {100*len(both)/max(len(j),1):.1f} % of the journal\'s')
print(f'  only on the tape {len(tp-j)} | only in the journal {len(j-tp)} | the tape\'s ON slots on pools the run did not follow (opened before it started / not seen): {other}')
print(f'  the run: listed tries {z["listed"]}, ON slots not used {z["not_used"]}, windows ended by a gap {gaps}, late {z["late"]}, feed drops {z["feed"]["drop"]}, new connections {z["feed"].get("new_connections")}')
print(f'  timing ms p50 / p99: decided before its slot {z["ms"]["before_decided_slot"]}, txs after their slot\'s end {z["ms"]["after_slot_end"]}')
