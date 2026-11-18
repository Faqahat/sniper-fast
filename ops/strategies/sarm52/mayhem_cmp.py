#!/usr/bin/env python3
"""dip52-sarm step 4: Mayhem-only comparison of arm rules on the replayed window (PAPER on the MEASURED tape; sarm_re.py's
win_<policy>.parquet + the Mayhem flags). Per rule and landing delay: windows, armed slots, would-fills, net SOL at 0.8 SOL
(per-fill cap +300 mSOL as the shadow's hourly line), mSOL per fill, win rate, net without the 5 best fills, tries per fill at K
tries per armed slot, and the net after failed-try fees at 5,110 and 10,500 lamports. Then who the crossing sellers are.
usage: mayhem_cmp.py [K=5]   -> prints markdown (also engine_port/out/mayhem_cmp.md)"""
import sys, json, os
import numpy as np, pandas as pd
O = '/home/it/sniper-studies/sniper-sarm-shadow/engine_port/out/'; K = int(sys.argv[1]) if len(sys.argv) > 1 else 5
flag = json.load(open('/home/it/sniper-data/mayhem/cont_flags.json')); flag.update({k: v for k, v in json.load(open(O + 'flags_extra.json')).items() if flag.get(k) is None})
meta = json.load(open(O + 'parity_meta.json'))
L = []
def P(*a): L.append(' '.join(str(x) for x in a))
def load(pol):
    W = pd.read_parquet(O + f'win_{pol}.parquet'); W['may'] = W.mint.map(flag); return W
T30 = load('th30'); hrs = (T30.arm_time.max() - T30.arm_time.min()) / 3600
P(f'# S-ARM arm rules on Mayhem tokens only (PAPER, 0.8 SOL, {hrs:.1f} h of the cont shadow window, slots {meta["S_lo"]}..{meta["S_hi"]})')
P(f'Tries: K = {K} per armed slot (the shadow\'s assumption). Fee per failed try: 5,110 lamports (engine, measured) and 10,500. Mayhem = bonding-curve byte 81 == 1.')
P('')
RULES = [('th30', 'frozen th30'), ('th20', 'th20'), ('th10', 'th10'), ('th0', 'th0'), ('th40', 'th40'), ('always', 'always (top holder >= 3% + dump <= 20 slots, no model)'),
         ('always_h12', 'no model: top holder >= 12%'), ('always_gap5', 'no model: dump <= 5 slots ago'), ('always_h12_gap5', 'no model: holder >= 12% and dump <= 5 slots'), ('always_gap2', 'no model: dump <= 2 slots ago'),
         ('th30_tau05', 'th30 with a mid-slot clock (engine-like)'), ('th30_noledger', 'th30 with an empty ledger (cold start)')]
def stats(W, ms):
    y = np.minimum(W[f'net{ms}'][W[f'fill{ms}']].values, 300.0); k = len(y); slots = int(W.armed_slots.sum()); tries = K * slots
    if k == 0: return dict(windows=len(W), slots=slots, fills=0)
    net = y.sum() / 1000
    return dict(windows=len(W), slots=slots, fills=k, net=net, per=y.mean(), win=(y > 0).mean(), wo5=(y.sum() - np.sort(y)[-5:].sum()) / 1000, tpf=tries / k,
                c5110=tries * 5110e-9, c10500=tries * 10500e-9)
OUT = {}
for seg, name in ((True, 'MAYHEM'), (False, 'NORMAL')):
    P(f'## {name} tokens'); P('')
    P('| rule | landing | windows | armed slots | fills | net SOL | mSOL/fill | win % | net w/o top 5 | tries/fill | net after 5,110 | net after 10,500 | per day after 5,110 |'); P('|---|---|---|---|---|---|---|---|---|---|---|---|---|')
    for pol, label in RULES:
        if not os.path.exists(O + f'win_{pol}.parquet'): continue
        W = load(pol); W = W[W.may == seg]
        for ms in (25, 50, 90):
            s = stats(W, ms); OUT[(name, pol, ms)] = s
            if not s['fills']: P(f'| {label} | {ms} ms | {s["windows"]} | {s["slots"]} | 0 | | | | | | | | |'); continue
            P(f'| {label} | {ms} ms | {s["windows"]:,} | {s["slots"]:,} | {s["fills"]:,} | {s["net"]:+.1f} | {s["per"]:+.1f} | {100*s["win"]:.0f} | {s["wo5"]:+.1f} | {s["tpf"]:.0f} | {s["net"]-s["c5110"]:+.1f} | {s["net"]-s["c10500"]:+.1f} | {(s["net"]-s["c5110"])/hrs*24:+.1f} |')
    P('')
# hourly sign stability of the main rules on Mayhem (25 ms / 50 ms): share of clock hours with a positive net after 5,110 fees
P('## Hour-by-hour (Mayhem, net after 5,110-lamport tries): positive hours / hours'); P('')
P('| rule | 25 ms | 50 ms | 90 ms |'); P('|---|---|---|---|')
for pol, label in RULES[:10]:
    W = load(pol); W = W[W.may == True].copy(); W['h'] = (W.arm_time // 3600).astype(int); row = []
    for ms in (25, 50, 90):
        y = np.where(W[f'fill{ms}'], np.minimum(W[f'net{ms}'].fillna(0), 300.0), 0.0) / 1000 - W.armed_slots * K * 5110e-9
        g = pd.Series(y).groupby(W.h.values).sum(); row.append(f'{int((g > 0).sum())}/{len(g)}')
    P(f'| {label} | ' + ' | '.join(row) + ' |')
P('')
# ---- who dumps on Mayhem fills (th30, 25 ms row)
M = T30[(T30.may == True)]; F = M[M.fill25]
P('## Who the crossing sellers are on Mayhem would-fills (frozen th30, 25 ms fills)'); P('')
P(f'- Mayhem th30 windows {len(M):,} on {M.mint.nunique():,} mints; crossed {int(M.cross.sum()):,}; would-fills at 25 ms {len(F):,}.')
P(f'- scored top holder: {M.holder_w.nunique()} distinct wallets; median holding {M.holder_pct.median():.1f}% of 1e15 (p10 {M.holder_pct.quantile(.1):.1f}, p90 {M.holder_pct.quantile(.9):.1f}); holders >= 3% per token median {M.n_holders3.median():.0f}.')
hm = M.groupby('holder_w').mint.nunique().sort_values(ascending=False)
P(f'- top holders are spread: the 5 most frequent scored holders are top on {", ".join(str(int(v)) for v in hm.head(5).values)} mints each; {int((hm == 1).sum())} of {len(hm)} holders are top on one mint only.')
P(f'- the crossing seller IS the scored top holder on {100*F.x_seller_is_holder.mean():.1f}% of fills ({int(F.x_seller_is_holder.sum())}/{len(F)}).')
sc = F.groupby('x_seller_w').agg(n=('mint', 'size'), mints=('mint', 'nunique'), net=('net25', lambda v: np.minimum(v, 300).sum() / 1000), sol=('x_sol', 'median')).sort_values('n', ascending=False)
P(f'- distinct crossing sellers {len(sc):,}; sellers that never bought on the curve before the sell (tokens not from a curve buy): {int((F.x_nbuys_before == 0).sum())} fills ({100*(F.x_nbuys_before == 0).mean():.1f}%); seller\'s on-curve balance before the sell: median {F.x_bal_before.median():.1f}% (p10 {F.x_bal_before.quantile(.1):.1f}, p90 {F.x_bal_before.quantile(.9):.1f}); crossing sell size median {F.x_sol.median():.2f} SOL; single-trade drop median {F.x_drop_trade_pct.median():.1f}%.')
P(''); P('| crossing seller (top 12 by fills) | fills | mints | net SOL at 25 ms | median sell SOL | share of fills |'); P('|---|---|---|---|---|---|')
for w, r in sc.head(12).iterrows(): P(f'| {w[:8]} | {int(r.n)} | {int(r.mints)} | {r.net:+.2f} | {r.sol:.2f} | {100*r.n/len(F):.1f}% |')
top1 = sc.index[0]; multi = sc[sc.mints >= 20]
P(''); P(f'- sellers crossing on >= 20 different Mayhem mints (agent-like, one wallet over many tokens): {len(multi)} wallets, {int(multi.n.sum())} fills ({100*multi.n.sum()/len(F):.1f}%), net {multi.net.sum():+.1f} SOL of {np.minimum(F.net25, 300).sum()/1000:+.1f}.')
single = sc[sc.mints < 20]
P(f'- all other sellers: {len(single):,} wallets, {int(single.n.sum())} fills, net {single.net.sum():+.1f} SOL.')
lb = F.later_buy_sol
P(f'- later buyers (3 slots after the crossing sell, tape): buy SOL median {lb.median():.3f}, mean {lb.mean():.2f}, share with any buy {100*(lb > 0).mean():.0f}%, share >= 0.5 SOL {100*(lb >= 0.5).mean():.0f}%; distinct buyers median {F.later_buyers.median():.0f}.')
Nn = T30[(T30.may == False) & T30.fill25]
P(f'- for comparison, NORMAL th30 fills ({len(Nn)}): later buy SOL median {Nn.later_buy_sol.median():.3f}, mean {Nn.later_buy_sol.mean():.2f}; seller is the scored holder {100*Nn.x_seller_is_holder.mean():.1f}%.')
# the agent-like sellers' share for the profit split
F2 = F.assign(agent=F.x_seller_w.isin(multi.index))
for a, g in F2.groupby('agent'):
    y = np.minimum(g.net25, 300); P(f'- fills where the seller is {"agent-like (>= 20 mints)" if a else "any other wallet"}: {len(g)}, mSOL/fill {y.mean():+.1f}, win {100*(y > 0).mean():.0f}%, later buy SOL median {g.later_buy_sol.median():.3f}.')
open(O + 'mayhem_cmp.md', 'w').write('\n'.join(L) + '\n'); print('\n'.join(L))
json.dump({f'{a}|{b}|{c}': {k: float(v) for k, v in d.items()} for (a, b, c), d in OUT.items()}, open(O + 'mayhem_cmp.json', 'w'))
