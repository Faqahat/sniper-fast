"""builder_vs_study.py: the ledger builder's per-day crossings (data/ledger_work/xhold, built from the raw tapes) vs the study's own
xhold_sol files, and the ledger both give (the frozen rule) over the same 22 days."""
import numpy as np, json, collections, sys
ST = '/home/it/sniper-studies/sniper-newarm-1207/data/xhold_sol/'; W = '/home/it/sniper-studies/sniper-dip69-build/data/ledger_work/xhold/'
runs = sorted(f[:-4] for f in __import__('os').listdir(W) if f.endswith('.npz'))
tot = collections.Counter(); ha = collections.defaultdict(list); hb = collections.defaultdict(list)
for r in runs:
    a = np.load(W + r + '.npz'); b = np.load(ST + r + '.npz')
    ka = set(zip(a['mint'].tolist(), a['user'].tolist(), a['s'].tolist(), a['F'][:, 7].tolist()))
    kb = set(zip(b['mint'].tolist(), b['user'].tolist(), b['s'].tolist(), b['F'][:, 7].tolist()))
    tot['builder'] += len(ka); tot['study'] += len(kb); tot['same'] += len(ka & kb)
    print(f'{r}: builder {len(ka)} study {len(kb)} same {len(ka & kb)} builder-only {len(ka - kb)} study-only {len(kb - ka)}')
    for u, v in zip(a['user'].tolist(), a['F'][:, 7].tolist()): ha[u].append(v)
    for u, v in zip(b['user'].tolist(), b['F'][:, 7].tolist()): hb[u].append(v)
def led(h):
    out = {}
    for u, x in h.items():
        x = np.array(x); v = x[x >= 0]
        q = np.percentile(v, [25, 50, 75]) if len(v) else (0.0, 0.0, 0.0)
        st = (len(x), float(q[0]), float(q[1]), float(q[2]), float((x < 0).mean()))
        if st[0] >= 2 and st[2] >= 2 and st[3] - st[1] <= 20 and st[4] < 0.3: out[u] = st
    return out
la, lb = led(ha), led(hb)
print('TOTAL', dict(tot), f"{tot['same']/max(tot['study'],1)*100:.3f}% of the study's crossings identical")
print('ledger (frozen rule): builder', len(la), 'study', len(lb), 'same wallets', len(set(la) & set(lb)), 'identical rows', sum(1 for u in la if lb.get(u) == la[u]))
