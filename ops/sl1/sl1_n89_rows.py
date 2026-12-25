#!/usr/bin/env python3
"""dip100 SELLER (sl1): agent N89's candidate rows (f4/s3_RUN.parquet) as flat files for `sl1_replay n89`, and its run list. Reads the study only.
  sl1_n89_rows.py OUTDIR RUN[,RUN...]     (the tapes whose rows are written; every tape is in the run list)
  sl1_n89_rows.py OUTDIR golden            (his golden folder: golden_rows.bin = the row below + f64 P, V, u32 armed, u32 0; golden_state.json)
A row: u64 coin, u64 holder (first 8 bytes), u32 landing slot, u32 0, 43 x f32 in the model's order."""
import sys, os, glob
import numpy as np, pandas as pd
D = '/data/tapes/program-1224/onearm/n89/'
GT = (D + 'store/gt/', '/home/it/sniper-data/rules146-1225/store/gt/', '/home/it/sniper-data/armhunt3-1224/gt/', '/data/tapes/program-1224/dailyjob/store/gt/')
FH = ('bag pdrop since lastbuy nsell pnl hold0 cost v age b1 b3 b10 b30 b100 s1 s3 s10 s30 s100 n1 n3 n10 n30 n100 rmax r10 r30 r100 big v0 '
      'recn recv recf try_t2 wal_t2 try_t3 wal_t3 try_t10 wal_t10 hk nh nr').split()
import json
out, want = sys.argv[1], sys.argv[2].split(',')
if want == ['golden']:
    A58 = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
    def h8(x):
        n = 0
        for c in x: n = n * 58 + A58.index(c)
        return int.from_bytes(n.to_bytes(32, 'big')[:8], 'little')
    G = D + 'golden/'; q = pd.read_parquet(G + 'rows/rows.parquet')
    a = np.zeros(len(q), np.dtype([('m', '<u8'), ('u', '<u8'), ('s', '<u4'), ('z', '<u4'), ('x', '<f4', 43), ('p', '<f8'), ('v', '<f8'), ('a', '<u4'), ('y', '<u4')])); a['m'] = [h8(x) for x in q.mint]; a['u'] = [h8(x) for x in q.holder]; assert (a['u'] == q.wallet.values).all()
    a['s'] = q.slot.values; a['x'] = q[FH].values.astype('f4'); a['p'] = q.P.values; a['v'] = q.V.values; a['a'] = q.armed.values; a.tofile(out + '/golden_rows.bin')
    W = {str(r[0]): dict(s=[float(x) for x in r[1:5]], n=int(r[5]), later=[], ring=[]) for r in pd.read_parquet(G + 'state/records.parquet').itertuples(index=False)}
    for w, s, v, f in pd.read_parquet(G + 'state/later_sales.parquet').sort_values('slot', kind='stable').itertuples(index=False): W[str(w)]['later'].append([int(s), float(v), float(f)])
    for x in pd.read_parquet(G + 'state/clock_events.parquet').sort_values('ev').itertuples(index=False): W.setdefault(str(x.wallet), dict(s=[0.] * 4, n=0, later=[], ring=[]))['ring'].append([int(x.buy), int(x.slot), int(x.next_slot), int(x.next_kind), int(x.coin_last_slot), int(x.r)])
    json.dump(W, open(out + '/golden_state.json', 'w')); print(len(a), 'rows', len(W), 'wallets'); sys.exit()
runs = sorted(os.path.basename(f)[:-8] for f in glob.glob(D + 'f4/run_*.parquet')); L = []; M = [json.load(open(D + 'c/' + r + '/meta.json')) for r in runs]
for k, r in enumerate(runs):
    pre = M[k]['pre']; gt = max([g + r + '.npy' for g in GT if os.path.exists(g + r + '.npy')], key=os.path.getsize); f = '-'
    if r in want:
        S = pd.read_parquet(D + 'f4/s3_' + r + '.parquet', columns=['mk', 'uk', 's'] + FH); f = out + '/s3_' + r + '.bin'
        a = np.zeros(len(S), np.dtype([('m', '<u8'), ('u', '<u8'), ('s', '<u4'), ('z', '<u4'), ('x', '<f4', 43)])); a['m'] = S.mk.values.astype('u8'); a['u'] = S.uk.values.astype('u8'); a['s'] = S.s.values; a['x'] = S[FH].values.astype('f4'); a.tofile(f)
    L.append(f'{r} {pre} {gt} {f} {M[k + 1]["s0"] if k + 1 < len(runs) else 0}'); print(L[-1])
open(out + '/runs_n89.txt', 'w').write('\n'.join(L) + '\n')
