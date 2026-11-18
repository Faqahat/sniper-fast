#!/usr/bin/env python3
"""dip52-sarm step 5: CHECK of the shadow's price model on Mayhem tokens, and a re-pricing of its Mayhem would-fills.

The shadow (and presend10) price every token from the virtual TOKEN reserves alone, on pump's standard constant product
(price ~ 1 / vtok^2, reserve SOL = K / vtok, K = 30e9 x 1.073e15). The decoded tape also carries the trade events' virtual SOL
reserves (vsol). This script:
  A. measures how often vsol x vtok = K holds, Mayhem vs normal, and how the REAL price (vsol / vtok) moves on the trades the
     shadow calls dumps;
  B. re-prices the frozen th30 Mayhem windows (engine_port/out/win_th30.parquet) with the REAL reserves of the tape:
       B1 same would-fills as the shadow (its token-reserve crossing), bought and sold at the real reserves
       B2 the crossing itself taken on the REAL price (first trade of the window at <= 0.88 x the real arm price)
     buy = spend / 1.0125 into (vsol, vtok) at the landing time; sell 2 slots + 70 ms later into the tape's reserves then, with our
     own tokens taken out of the pool (the shadow's own-impact convention), 1.25% fee each way, 2.02 mSOL fixed cost.
     The T-only model is recomputed here too and compared with the shadow's own numbers (the check of this script).
Read-only on the shadow's decoded chunks. PAPER. usage: mayhem_reprice.py"""
import json, glob, os, math
import numpy as np, pandas as pd
SH = '/home/it/sniper-studies/sniper-sarm-shadow'; O = SH + '/engine_port/out/'
K = 30e9 * 1.073e15; SMS = 214.0; C0 = 2_020_521.0; LAG = 70.0
flag = json.load(open('/home/it/sniper-data/mayhem/cont_flags.json')); flag.update({k: v for k, v in json.load(open(O + 'flags_extra.json')).items() if flag.get(k) is None})
meta = json.load(open(O + 'parity_meta.json')); S_lo, S_hi = meta['S_lo'], meta['S_hi']
L = []
def P(*a): L.append(' '.join(str(x) for x in a)); print(L[-1], flush=True)
fr = []
for f in sorted(glob.glob(SH + '/ext/run_2026111[6-9]_*/*.t.parquet')):
    e = int(os.path.basename(f).split('_')[1].split('.')[0])
    if e <= 1794936063: continue
    t = pd.read_parquet(f, columns=['s', 'i', 'k', 'mint', 'user', 'buy', 'sol', 'tok', 'vsol', 'vtok'])
    t = t[(t.s >= S_lo - 400) & (t.s <= S_hi + 40)]
    if len(t): t['mint'] = t.mint.astype(str); t['user'] = t.user.astype(str); fr.append(t)
T = pd.concat(fr, ignore_index=True).drop_duplicates(subset=['mint', 's', 'i', 'user', 'sol', 'tok']).sort_values(['mint', 's', 'i', 'k'], kind='stable').reset_index(drop=True)
mx = T.groupby('s').i.max(); T['tau'] = T.s * SMS + (T.i + 0.5) / (T.s.map(mx) + 1.0) * SMS
T['may'] = T.mint.map(flag); T['kr'] = T.vsol.astype(float) * T.vtok.astype(float) / K
P(f'# Mayhem price-model check (tape slots {S_lo}..{S_hi}, {len(T):,} trade rows; PAPER on the MEASURED tape)'); P('')
P('## A. Does the standard curve hold?  (vsol x vtok / K, per trade row)'); P('')
P('| tokens | rows | mints | rows with vsol = 0 | rows on the standard K (+-0.5%) | K ratio p10 / p50 / p90 | vsol SOL p10 / p50 / p90 |'); P('|---|---|---|---|---|---|---|')
for seg, nm in ((True, 'Mayhem'), (False, 'normal'), (None, 'unflagged')):
    x = T[T.may.isna()] if seg is None else T[T.may == seg]
    if len(x) == 0: continue
    q = x.kr.quantile([.1, .5, .9]).values; v = (x.vsol / 1e9).quantile([.1, .5, .9]).values
    P(f'| {nm} | {len(x):,} | {x.mint.nunique():,} | {100*(x.vsol == 0).mean():.1f}% | {100*((x.kr - 1).abs() < 0.005).mean():.1f}% | {q[0]:.4f} / {q[1]:.4f} / {q[2]:.4f} | {v[0]:.2f} / {v[1]:.2f} / {v[2]:.2f} |')
M = T[T.may == True].copy(); same = M.mint.eq(M.mint.shift())
M['p'] = M.vsol / M.vtok; M['true_drop'] = np.where(same, 1 - M.p / M.p.shift(), np.nan); M['t_drop'] = np.where(same, 1 - (M.vtok.shift() / M.vtok) ** 2, np.nan)
M['dv_extra'] = np.where(same, (M.vsol - M.vsol.shift()) - np.where(M.buy, M.sol, -M.sol), np.nan)      # reserve change not explained by the trade's own SOL
ag = M.user.value_counts(); top = ag.index[0]
P(''); P(f'- Mayhem rows by the most active wallet {top[:8]}: {100*ag.iloc[0]/len(M):.1f}% of Mayhem trade rows, on {M[M.user == top].mint.nunique():,} of {M.mint.nunique():,} Mayhem mints (the agent).')
s_ = M[(~M.buy) & same & (M.vsol > 0)]
for nm, x in (('agent', s_[s_.user == top]), ('other wallets', s_[s_.user != top])):
    P(f'- Mayhem sells by {nm}: {len(x):,}; SOL received median {x.sol.median()/1e9:.3f}; price drop on the token reserves alone (the shadow\'s) median {100*x.t_drop.median():.2f}%; REAL price drop (vsol / vtok) median {100*x.true_drop.median():.2f}%; reserve SOL change beyond the trade\'s own SOL: median {x.dv_extra.median()/1e9:+.3f} SOL.')
d3 = s_[s_.t_drop >= 0.03]
P(f'- the shadow\'s ">= 3% dumps" on Mayhem ({len(d3):,} sells): real price drop median {100*d3.true_drop.median():.1f}% (p10 {100*d3.true_drop.quantile(.1):.1f}%, p90 {100*d3.true_drop.quantile(.9):.1f}%); agent share {100*(d3.user == top).mean():.0f}%.')
b_ = M[M.buy & same & (M.vsol > 0)]
P(f'- Mayhem buys by the agent ({int((b_.user == top).sum()):,}): REAL price rise median {-100*b_[b_.user == top].true_drop.median():.1f}%; by others ({int((b_.user != top).sum()):,}): {-100*b_[b_.user != top].true_drop.median():.2f}%.')
# is every trade itself priced on the previous row's reported reserves? (constant product at the pre-trade reserves)
pv, pt = M.vsol.shift(), M.vtok.shift(); okb = same & M.buy & (pv > 0) & (M.sol > 0)
exp = pv[okb] * M.tok[okb] / (pt[okb] - M.tok[okb]); P(f'- a buy\'s SOL vs the constant-product cost on the PREVIOUS row\'s reported reserves: median ratio {np.median(M.sol[okb] / exp):.4f} (1.0 = the reported reserves are the ones trades are priced on).')

# ---------------------------------------------------------------- B. re-price the th30 Mayhem windows
grp = {m: g for m, g in M.groupby('mint', sort=False)}
ROWS = (25, 50, 90); SP = (0.8e9, 0.2e9, 0.05e9)
def last_le(tau, lo, x):
    return max(lo, int(np.searchsorted(tau, x, 'right')) - 1)
def reprice(W):
    res = []
    for w in W.itertuples(index=False):
        g = grp.get(w.mint)
        if g is None: continue
        s = g.s.values; tau = g.tau.values; vt = g.vtok.values.astype(float); vs = g.vsol.values.astype(float); buy = g.buy.values
        a0 = int(np.searchsorted(s, w.arm_slot, 'left'))
        if a0 == 0: continue
        Tpre = vt[a0 - 1]; Vpre = vs[a0 - 1]; Tlim = Tpre / math.sqrt(0.88); p_arm = Vpre / Tpre if Vpre > 0 else np.nan
        e1 = int(np.searchsorted(s, w.end_slot, 'right'))
        rec = dict(mint=w.mint, arm_slot=w.arm_slot, shadow_cross=bool(w.cross), shadow_net25=w.net25, shadow_fill25=bool(w.fill25), kr_arm=Vpre * Tpre / K, vsol_arm=Vpre / 1e9)
        # the shadow's crossing: first SELL of the window's last slot at vtok >= Tlim
        rx = -1
        q0 = int(np.searchsorted(s, w.end_slot, 'left'))
        for q in range(q0, e1):
            if (not buy[q]) and vt[q] >= Tlim: rx = q; break
        # the real-price crossing: first trade of the window at real price <= 0.88 x the real arm price
        rr = -1
        if p_arm == p_arm:
            for q in range(a0, e1):
                if vs[q] > 0 and vs[q] / vt[q] <= 0.88 * p_arm: rr = q; break
        rec['rx'] = rx >= 0; rec['rr'] = rr >= 0; rec['rr_is_sell'] = bool(rr >= 0 and not buy[rr]); rec['rr_user_agent'] = bool(rr >= 0 and g.user.values[rr] == top)
        for tag, r in (('x', rx), ('r', rr)):
            if r < 0: continue
            for ms in ROWS:
                tl = tau[r] + ms; kk = last_le(tau, r, tl); te = tl + 2 * SMS + LAG; ke = last_le(tau, r, te)
                Tl, Vl, Te, Ve = vt[kk], vs[kk], vt[ke], vs[ke]
                # T-only model (the shadow's), fill = the price on the token reserves still at / under the limit at the landing
                if tag == 'x':
                    x = 0.8e9 / 1.0125; tok = Tl * x / (K / Tl + x); pr = K * tok / ((Te - tok) * Te) * 0.9875 if Te > tok * 1.01 else 0.0
                    rec[f'tonly_fill{ms}'] = Tl >= Tlim * (1 - 1e-12); rec[f'tonly_net{ms}'] = (pr - 0.8e9 - C0) / 1e6
                if Vl <= 0 or Ve <= 0: rec[f'{tag}_fill{ms}'] = False; continue
                # real reserves: fill = the real price at the landing at / under 0.88 x the real arm price
                fill = (Vl / Tl) <= 0.88 * p_arm * (1 + 1e-12) if tag == 'r' else (Tl >= Tlim * (1 - 1e-12))
                rec[f'{tag}_fill{ms}'] = bool(fill); rec[f'{tag}_pmove{ms}'] = (Ve / Te) / (Vl / Tl) - 1
                for sp in SP:
                    x = sp / 1.0125; tok = Tl * x / (Vl + x); pr = Ve * tok / (Te - tok) * 0.9875 if Te > tok * 1.01 else 0.0
                    rec[f'{tag}_net{ms}_{sp/1e9:g}'] = (pr - sp - C0) / 1e6
        res.append(rec)
    return pd.DataFrame(res)
def loadw(pol):
    W = pd.read_parquet(O + f'win_{pol}.parquet'); W['may'] = W.mint.map(flag); return W[W.may == True].reset_index(drop=True)
W = loadw('th30')
R = reprice(W); R.to_parquet(O + 'mayhem_reprice.parquet', index=False)
hrs = (W.arm_time.max() - W.arm_time.min()) / 3600
P(''); P(f'## B. The frozen th30 Mayhem windows re-priced ({len(R):,} windows, {hrs:.1f} h)'); P('')
P(f'- curve at the arm: vsol x vtok / K median {R.kr_arm.median():.4f} (p10 {R.kr_arm.quantile(.1):.4f}, p90 {R.kr_arm.quantile(.9):.4f}); REAL reserve SOL median {R.vsol_arm.median():.2f} (p10 {R.vsol_arm.quantile(.1):.2f}, p90 {R.vsol_arm.quantile(.9):.2f}) - the shadow assumed 29..117 SOL. Windows armed on a standard-K curve (+-0.5%): {100*((R.kr_arm - 1).abs() < 0.005).mean():.1f}%.')
c = R[R.shadow_fill25 & R.get('tonly_fill25', False)]
P(f'- check of this script: the shadow\'s crossing found again on {int(R.rx.sum()):,} of {int(R.shadow_cross.sum()):,} crossed windows; T-only net at 25 ms recomputed {np.minimum(R.tonly_net25[R.tonly_fill25 == True], 300).sum()/1000:+.1f} SOL on {int((R.tonly_fill25 == True).sum()):,} fills vs the shadow\'s {np.minimum(R.shadow_net25[R.shadow_fill25], 300).sum()/1000:+.1f} on {int(R.shadow_fill25.sum()):,}; per-fill |difference| median {(c.tonly_net25 - c.shadow_net25).abs().median():.3f} mSOL.')
P('')
P('| what | landing | fills | spend | net SOL | mSOL/fill | median mSOL | win % | net w/o top 5 | net w/o top 1% | real price move landing->exit, median |'); P('|---|---|---|---|---|---|---|---|---|---|---|')
def line(label, f, y, ms, sp, pm):
    y = y[f].dropna().values; k = len(y)
    if k == 0: P(f'| {label} | {ms} ms | 0 | {sp} | | | | | | | |'); return
    ys = np.sort(y); n1 = max(1, k // 100)
    P(f'| {label} | {ms} ms | {k:,} | {sp} | {y.sum()/1000:+.1f} | {y.mean():+.1f} | {np.median(y):+.1f} | {100*(y > 0).mean():.0f} | {(y.sum()-ys[-5:].sum())/1000:+.1f} | {(y.sum()-ys[-n1:].sum())/1000:+.1f} | {pm} |')
for ms in ROWS:
    f = R[f'tonly_fill{ms}'] == True
    line('shadow model (token reserves only, standard K), cap +300', f, np.minimum(R[f'tonly_net{ms}'], 300), ms, '0.8', '')
for tag, label in (('x', 'B1 same would-fills, REAL reserves'), ('r', 'B2 crossing + fill on the REAL price')):
    for ms in ROWS:
        f = R[f'{tag}_fill{ms}'] == True
        pm = f'{100*R[f"{tag}_pmove{ms}"][f].median():+.1f}%'
        for sp in SP:
            line(label, f, R[f'{tag}_net{ms}_{sp/1e9:g}'], ms, f'{sp/1e9:g}', pm)
P('')
P(f'- B2: windows with a real-price crossing {int(R.rr.sum()):,} of {len(R):,}; the crossing trade is a sell on {100*R.rr_is_sell[R.rr].mean():.0f}%, by the agent on {100*R.rr_user_agent[R.rr].mean():.0f}%.')
st = R[(R.kr_arm - 1).abs() < 0.005]
if len(st):
    f = st.x_fill25 == True; y = st['x_net25_0.8'][f].dropna()
    P(f'- only the windows armed on a standard-K curve ({len(st):,}): B1 fills at 25 ms {len(y)}, net {y.sum()/1000:+.2f} SOL, mSOL/fill {y.mean() if len(y) else float("nan"):+.1f}.')
# ---------------------------------------------------------------- C. the rules compared on REAL reserves (small size)
P(''); P('## C. Arm rules on Mayhem, re-priced on the REAL reserves (B2: crossing and fill on the real price; 5 tries per armed slot)'); P('')
P('| rule | landing | spend | windows | armed slots | fills | net SOL | mSOL/fill | median | win % | net w/o top 1% | tries/fill | net after 5,110 | net after 10,500 | w/o top 1% after 5,110 |'); P('|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|')
for pol, label in (('th30', 'frozen th30'), ('th20', 'th20'), ('th0', 'th0'), ('always', 'always (no model)'), ('always_h12_gap5', 'no model: holder >= 12%, dump <= 5 slots'), ('always_gap5', 'no model: dump <= 5 slots')):
    Wp = loadw(pol); Rp = R if pol == 'th30' else reprice(Wp); slots = int(Wp.armed_slots.sum()); tries = 5 * slots
    for ms in ROWS:
        f = Rp[f'r_fill{ms}'] == True
        for sp in (0.05e9, 0.2e9):
            y = Rp[f'r_net{ms}_{sp/1e9:g}'][f].dropna().values; k = len(y)
            if k == 0: continue
            ys = np.sort(y); n1 = max(1, k // 100); net = y.sum() / 1000; w1 = (y.sum() - ys[-n1:].sum()) / 1000
            P(f'| {label} | {ms} ms | {sp/1e9:g} | {len(Wp):,} | {slots:,} | {k:,} | {net:+.1f} | {y.mean():+.1f} | {np.median(y):+.1f} | {100*(y > 0).mean():.0f} | {w1:+.1f} | {tries/k:.0f} | {net-tries*5110e-9:+.1f} | {net-tries*10500e-9:+.1f} | {w1-tries*5110e-9:+.1f} |')
open(O + 'mayhem_reprice.md', 'w').write('\n'.join(L) + '\n')
