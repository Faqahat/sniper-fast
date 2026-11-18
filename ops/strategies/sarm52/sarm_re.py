#!/usr/bin/env python3
"""dip52-sarm step 1 (READ-ONLY replay of the S-ARM cont shadow in a separate process; nothing of the shadow is touched).
Re-uses the shadow's own header code (exec of sarm_follow.py up to its reporting section), reads only already-decoded chunks,
and writes to ~/sniper-studies/sniper-sarm-shadow/engine_port/out/:
  parity_X.f32 / parity_pred.f64 / parity_meta.json : scored candidate rows (40 model inputs as float32, sklearn prediction)
  win_<policy>.parquet                               : windows of each policy on ALL mints (split by Mayhem later: mayhem_cmp.py)
  fixture_big.bin / fixture_small.bin                : tapes + queries + expected features for the Rust feature tests
  tausens.json                                       : decision agreement when an input family is degraded (clock, ledger, fleet fails)
usage: nice -n 10 python3 sarm_re.py     (~8 GB RAM, a few minutes)"""
import sys, os, json, time, struct, math
SH = '/home/it/sniper-studies/sniper-sarm-shadow'; OUT = SH + '/engine_port/out'
src = open(SH + '/sarm_follow.py').read()
cut = src.index('# ------------------------------------------------------------------ reporting')
sys.argv = ['sarm_follow.py', 'none']
G = {'__name__': 'sarm_hdr'}
exec(compile(src[:cut].replace('@nb.njit(cache=True)', '@nb.njit'), 'sarm_follow_header', 'exec'), G)   # exec'd text has no file for numba's cache
globals().update({k: v for k, v in G.items() if not k.startswith('__')})
import numpy as np, pandas as pd, numba as nb, glob
rng = np.random.default_rng(52)

def ingest_ro():
    n = 0
    for f in closed_chunks():
        run = os.path.basename(os.path.dirname(os.path.dirname(f)))
        base = os.path.join(SH, 'ext', run, os.path.basename(f).replace('.jsonl.gz', ''))
        if not (os.path.exists(base + '.f.parquet') and os.path.exists(base + '.t.parquet')): continue
        t = pq.read_table(base + '.t.parquet', columns=['s', 'i', 'bt', 'mint', 'user', 'buy', 'sol', 'tok', 'vtok']).to_pandas()
        t = t[t.s > BASE_SMAX]; t['mint'] = t['mint'].astype(str); t['user'] = t['user'].astype(str)
        NEWF[f] = t; n += 1
        try:
            ff = pq.read_table(base + '.f.parquet', columns=['s', 'signer', 'mint']).to_pandas(); ff['signer'] = ff['signer'].astype(str); ff = ff[ff.signer.isin(fleet_set) & (ff.s > BASE_SMAX)]
            if len(ff): ff['mint'] = ff['mint'].astype(str); FLEETF.append(ff)
        except Exception as ex: log('fleet read', ex)
    return n
log('chunks read', ingest_ro())
W1 = G['W1']
S_lo = time_slot(W1)
N, nours = build_new(); A = sub_tape(N, S_lo); data_hi = int(N['s'].max())
for rd in sorted(glob.glob('/data/tapes/collect/run_20261[12][0-9][0-9]_*')):
    fs = sorted(glob.glob(rd + '/txs/txs_*.jsonl.gz'))
    if not fs or time.time() - os.path.getmtime(fs[-1]) > 420: continue
    mine = [int(NEWF[f].s.max()) for f in fs if f in NEWF and len(NEWF[f])]
    fr = max(mine) if mine else BASE_SMAX
    if fr < data_hi: data_hi = fr
us = np.unique(np.r_[BASE_SMAX, N['s']]); gp = np.flatnonzero(np.diff(us) > 15)
if len(gp): data_hi = int(us[gp[0]]); log('HOLE after', data_hi)
S_lo = time_slot(W1); S_hi = data_hi - 30
log('window slots', S_lo, S_hi, 'hours', (float(slot_time(S_hi)) - W1) / 3600, 'sub rows', len(A['mc']))

@nb.njit(cache=False)
def balbefore_k(rows, rs_row, uc, buy, tok):
    out = np.zeros(len(rows)); nb_ = np.zeros(len(rows), np.int64)
    for e in range(len(rows)):
        r = rows[e]; u = uc[r]; b = 0.0; k = 0
        for q in range(rs_row[e], r):
            if uc[q] == u:
                if buy[q]: b += tok[q]; k += 1
                else: b -= tok[q]
        out[e] = b; nb_[e] = k
    return out, nb_

# ---------------------------------------------------------------- candidates + features + score (copy of compute(), kept open)
mc = A['mc']; s = A['s']; uc = A['uc'].astype(np.int64); buy = A['buy']; sol = A['sol']; tok = A['tok']; T = A['T']; tau = A['tau']; NR = len(mc)
nm = len(mints); nu = len(users)
rs = np.searchsorted(mc, np.arange(nm), 'left'); re = np.searchsorted(mc, np.arange(nm), 'right')
rsc = np.minimum(rs, NR - 1); first_slot_m = s[rsc]; creator = np.where(buy[rsc], uc[rsc], -1)
isbot = np.zeros(nu, np.uint8); isfleet = np.zeros(nu, np.uint8); ismega = np.zeros(nu, bool)
for st, arr in ((bot_set, isbot), (fleet_set, isfleet), (mega_set, ismega)):
    for w in st:
        k = user_ix.get(w)
        if k is not None: arr[k] = 1
ffkey = ffkey_b
if FLEETF:
    ff = pd.concat(FLEETF); km = ff.mint.map(mint_ix); ok = km.notna().values
    ffkey = np.sort(np.r_[ffkey_b, km.values[ok].astype(np.int64) * 4294967296 + ff.s.values[ok].astype(np.int64)])
args = (mc, s, uc, buy, tok, T, rs, re, nu, S_lo, S_hi, 29.0, 117.0, 3e13, 20)
d1 = np.zeros(1, np.int64); df_ = np.zeros(1)
n = arm_slots(*args, True, d1, d1, d1, d1, df_, d1, d1, d1)
om = np.zeros(n, np.int64); os_ = np.zeros(n, np.int64); ob0 = np.zeros(n, np.int64); ou = np.zeros(n, np.int64); obal = np.zeros(n); onh = np.zeros(n, np.int64); orx = np.zeros(n, np.int64); old_ = np.zeros(n, np.int64)
arm_slots(*args, False, om, os_, ob0, ou, obal, onh, orx, old_)
keep = ~ismega[ou]
om, os_, ob0, ou, obal, onh, orx, old_ = om[keep], os_[keep], ob0[keep], ou[keep], obal[keep], onh[keep], orx[keep], old_[keep]
st2 = np.zeros(nu, np.int64); st3 = np.zeros(nu, np.int64)
ucA = uc.astype(A['uc'].dtype)
FQ = feats_slot(om, os_, ob0, ou, mc, s, tau, ucA, buy, sol, tok, T, rs, isbot, isfleet, creator, first_slot_m, ffkey, st2, st3)
X = pd.DataFrame(FQ.astype(np.float32), columns=SLOT_NAMES)
ek = dict(EVB); new_ev = np.zeros(0, np.int64); yn = np.zeros(0); fl = np.zeros(0)
nr = np.flatnonzero(A['isnew'] & (~buy))
if len(nr):
    nr = nr[nr > rs[mc[nr]]]
    dr = 1.0 - (T[nr - 1] / T[nr]) ** 2; V = K / T[nr] / 1e9
    ev = nr[(dr >= 0.03) & (V < 110) & (V > 29)].astype(np.int64)
    rsr = rs[mc]; rer = re[mc]
    P, _ = outcomes2(ev, tau, buy, T, rsr, rer, np.array([12.0]), np.array([0], np.int64), np.array([5 * SMS]), 0.8e9, float(C0), LAG)
    yn = np.clip(P[:, 0, 0].astype(np.float64) * 1000, -300, 300); yn = np.where(np.isnan(yn), 0.0, yn)
    fl = fol3_k(ev, re[mc[ev]], tau, buy, sol); new_ev = ev
    ek = dict(mc=np.r_[EVB['mc'], mc[ev]], s0=np.r_[EVB['s0'], s[ev]], seller=np.r_[EVB['seller'], uc[ev]], creator=np.r_[EVB['creator'], creator[mc[ev]]], fol=np.r_[EVB['fol'], fl], y=np.r_[EVB['y'], yn])
allv = np.ones(len(ek['mc']), bool); cr = ek['creator']; crv = cr >= 0; crq = creator[om]
X['sel_ev'], X['sel_n'] = prior_query(ek['seller'], ek['s0'], ek['y'], allv, ou, os_)
X['tok_ev'], X['tok_n'] = prior_query(ek['mc'], ek['s0'], ek['y'], allv, om, os_)
X['cre_ev'], X['cre_n'] = prior_query(np.where(crv, cr, 0), ek['s0'], ek['y'], crv, np.where(crq >= 0, crq, -5), os_)
X['selfol_ev'], _ = prior_query(ek['seller'], ek['s0'], ek['fol'], allv, ou, os_)
X['crefol_ev'], _ = prior_query(np.where(crv, cr, 0), ek['s0'], ek['fol'], crv, np.where(crq >= 0, crq, -5), os_)
tsl = slot_time(os_)
X['hour'] = (((tsl + 5 * 3600) % 86400) // 3600).astype(np.float32)
XG = X[G4].values.astype(np.float32)
pred = MODEL.predict(XG)
gate = (X.bal_pct_s.values >= 3) & (X.dump_gap_s.values <= 20)
log('cand', len(om), 'armed30', int((gate & (pred >= 30)).sum()), 'gate share', gate.mean())

# ---------------------------------------------------------------- parity sample
ix = np.sort(rng.choice(len(om), size=min(250000, len(om)), replace=False))
XG[ix].tofile(OUT + '/parity_X.f32'); pred[ix].astype('<f8').tofile(OUT + '/parity_pred.f64'); gate[ix].astype(np.uint8).tofile(OUT + '/parity_gate.u8')
json.dump(dict(n=int(len(ix)), nf=40, names=list(G4), S_lo=int(S_lo), S_hi=int(S_hi), cand=int(len(om)), n_nan_rows=int(np.isnan(XG[ix]).any(1).sum())), open(OUT + '/parity_meta.json', 'w'))

# ---------------------------------------------------------------- sensitivities: tau := slot + 0.5 ; no ledger ; no fleet-fail counts
tau2 = s * SMS + 0.5 * SMS
FQ2 = feats_slot(om, os_, ob0, ou, mc, s, tau2, ucA, buy, sol, tok, T, rs, isbot, isfleet, creator, first_slot_m, ffkey, st2, st3)
X2 = X.copy()
for k_, nme in enumerate(SLOT_NAMES): X2[nme] = FQ2[:, k_].astype(np.float32)
pred2 = MODEL.predict(X2[G4].values.astype(np.float32)); gate2 = (X2.bal_pct_s.values >= 3) & (X2.dump_gap_s.values <= 20)
a1 = gate & (pred >= 30); a2 = gate2 & (pred2 >= 30)
X3 = X.copy()
for c in ('sel_ev', 'tok_ev', 'cre_ev', 'selfol_ev', 'crefol_ev'): X3[c] = np.float32(np.nan)
for c in ('sel_n', 'tok_n', 'cre_n'): X3[c] = np.float32(0)
pred3 = MODEL.predict(X3[G4].values.astype(np.float32)); a3 = gate & (pred3 >= 30)
X4 = X.copy(); X4['fl_fail2'] = np.float32(0); X4['fl_fail8'] = np.float32(0)
pred4 = MODEL.predict(X4[G4].values.astype(np.float32)); a4 = gate & (pred4 >= 30)
json.dump(dict(rows=int(len(om)), armed_exact=int(a1.sum()), armed_tau05=int(a2.sum()), agree_tau05=float((a1 == a2).mean()), maxabs_pred_tau05=float(np.abs(pred - pred2).max()), mean_abs_tau05=float(np.abs(pred - pred2).mean()),
               armed_noledger=int(a3.sum()), agree_noledger=float((a1 == a3).mean()), both_noledger=int((a1 & a3).sum()), meanabs_noledger=float(np.abs(pred - pred3).mean()),
               armed_noflfail=int(a4.sum()), agree_noflfail=float((a1 == a4).mean()), both_noflfail=int((a1 & a4).sum()), flfail_nonzero_share=float((X.fl_fail8.values > 0).mean())), open(OUT + '/tausens.json', 'w'))
log('sens', open(OUT + '/tausens.json').read())
np.savez(OUT + '/cand_preds.npz', om=om, os=os_, ou=ou, pred=pred, pred_noledger=pred3, pred_tau05=pred2, pred_noflfail=pred4, gate=gate, bal=X.bal_pct_s.values, gap=X.dump_gap_s.values, orx=orx)
json.dump(dict(mints=mints), open(OUT + '/mints.json', 'w'))

# ---------------------------------------------------------------- policies -> windows (all mints)
def windows(name, armed):
    ws, we, wx, wq = windows_k(om, os_, ob0, armed, s, buy, T, re)
    if len(ws) == 0: return None
    nsl = we - ws + 1
    W = pd.DataFrame(dict(policy=name, mc=om[ws], arm_slot=os_[ws], end_slot=os_[we], armed_slots=nsl, score=pred[ws], holder=ou[ws], holder_pct=X.bal_pct_s.values[ws], n_holders3=onh[ws], dump_age=X.dump_gap_s.values[ws], V_pre=X.V_pre.values[ws], age=X.age.values[ws]))
    W['arm_time'] = slot_time(W.arm_slot.values)
    c = wx >= 0; xx = np.maximum(wx, 1); q = wq >= 0
    W['q_dump'] = q; W['cross'] = c; W['x_seller'] = np.where(c, uc[xx], -1); W['x_seller_is_holder'] = np.where(c, uc[xx] == ou[ws], False); W['x_sol'] = np.where(c, sol[xx] / 1e9, np.nan)
    W['x_drop_trade_pct'] = np.where(c, (1.0 - (T[xx - 1] / T[xx]) ** 2) * 100, np.nan)
    Tlim = T[ob0[ws] - 1] / math.sqrt(0.88); ci = np.flatnonzero(c)
    for ms in ROWS: W[f'net{ms}'] = np.nan; W[f'fill{ms}'] = False
    W['later_buy_sol'] = np.nan; W['later_buyers'] = np.nan; W['x_bal_before'] = np.nan; W['x_nbuys_before'] = np.nan
    if len(ci):
        r_ = wx[ci].astype(np.int64); b_ = re[mc[r_]].astype(np.int64); rel = (T[r_] / Tlim[ci]) ** 2
        for ms in ROWS:
            tl = tau[r_] + ms; te = exit_times(r_, b_, tl, tau, buy, 0, 2 * SMS, LAG)
            y8, qv = sim_many(r_, b_, tl, te, np.full(len(r_), 0.8e9), 1.0, tau, buy, tok, T, float(C0))
            f = qv <= rel + 1e-9
            W.loc[ci, f'fill{ms}'] = f; W.loc[ci, f'net{ms}'] = np.where(f, y8, np.nan)
        lb, nbq = later_k(r_, b_, tau, buy, sol, uc)
        W.loc[ci, 'later_buy_sol'] = lb; W.loc[ci, 'later_buyers'] = nbq
        bb, nbb = balbefore_k(r_, rs[mc[r_]].astype(np.int64), uc, buy, tok)
        W.loc[ci, 'x_bal_before'] = bb / 1e13; W.loc[ci, 'x_nbuys_before'] = nbb
    W = W[W.end_slot + 12 <= S_hi].copy()
    W['mint'] = [mints[k] for k in W.mc.values]; W['holder_w'] = [users[k] for k in W.holder.values]; W['x_seller_w'] = [users[k] if k >= 0 else '' for k in W.x_seller.values]
    return W
bal = X.bal_pct_s.values; gap = X.dump_gap_s.values
POL = {'th30': gate & (pred >= 30), 'th20': gate & (pred >= 20), 'th10': gate & (pred >= 10), 'th0': gate & (pred >= 0), 'th40': gate & (pred >= 40), 'always': gate.copy(),
       'always_h12': gate & (bal >= 12), 'always_gap5': gate & (gap <= 5), 'always_gap2': gate & (gap <= 2), 'always_h12_gap5': gate & (bal >= 12) & (gap <= 5),
       'th30_noledger': gate & (pred3 >= 30), 'th30_tau05': gate2 & (pred2 >= 30), 'th30_noflfail': gate & (pred4 >= 30)}
for name, armed in POL.items():
    W = windows(name, armed)
    if W is None: continue
    W.to_parquet(f'{OUT}/win_{name}.parquet', index=False); log('policy', name, 'armed slots', int(armed.sum()), 'windows', len(W), 'fill25', int(W.fill25.sum()), 'net25 SOL', round(float(np.minimum(W.net25.dropna(), 300).sum()) / 1000, 2))

# ---------------------------------------------------------------- fixtures for the Rust feature tests
flags = json.load(open('/home/it/sniper-data/mayhem/cont_flags.json'))
cnt = np.bincount(om, minlength=nm); nrow = re - rs
def pick(nmay, nnorm, maxrows, minq):
    cand = np.flatnonzero((cnt >= minq) & (nrow <= maxrows) & (nrow >= 50))
    may = [m for m in cand if flags.get(mints[m]) is True]; nor = [m for m in cand if flags.get(mints[m]) is False]
    return sorted(list(rng.choice(may, min(nmay, len(may)), replace=False)) + list(rng.choice(nor, min(nnorm, len(nor)), replace=False)))
ev_by_m = {}
for k_, r in enumerate(new_ev): ev_by_m.setdefault(int(mc[r]), []).append(k_)
o_sel = np.argsort(ek['seller'], kind='stable'); sk = ek['seller'][o_sel]
o_tok = np.argsort(ek['mc'], kind='stable'); tk_ = ek['mc'][o_tok]
crk = np.where(crv, cr, -1); o_cre = np.argsort(crk, kind='stable'); ck_ = crk[o_cre]
def evlist(o, keys, key):
    lo = np.searchsorted(keys, key, 'left'); hi = np.searchsorted(keys, key, 'right'); idx = o[lo:hi]
    return ek['s0'][idx], ek['y'][idx], ek['fol'][idx]
def write_fixture(path, ms_, qcap):
    f = open(path, 'wb'); f.write(b'SARMFIX2'); f.write(struct.pack('<I', len(ms_)))
    U = set(); selk = set(); crek = set(); nq_tot = 0
    for m in ms_:
        m = int(m); a, b = int(rs[m]), int(re[m]); fm = flags.get(mints[m]); q = np.flatnonzero(om == m)
        if len(q) > qcap: q = np.sort(rng.choice(q, qcap, replace=False))
        f.write(struct.pack('<IqqBI', m, int(first_slot_m[m]), int(creator[m]), 1 if fm is True else (0 if fm is False else 2), b - a))
        rec = np.zeros(b - a, dtype=[('s', '<i8'), ('tau', '<f8'), ('uc', '<i8'), ('buy', 'u1'), ('sol', '<f8'), ('tok', '<f8'), ('T', '<f8'), ('i', '<i4')])
        rec['s'] = s[a:b]; rec['tau'] = tau[a:b]; rec['uc'] = uc[a:b]; rec['buy'] = buy[a:b]; rec['sol'] = sol[a:b]; rec['tok'] = tok[a:b]; rec['T'] = T[a:b]; rec['i'] = A['i'][a:b]
        f.write(rec.tobytes()); U.update(uc[a:b].tolist())
        lo = np.searchsorted(ffkey, m * 4294967296, 'left'); hi = np.searchsorted(ffkey, (m + 1) * 4294967296, 'left'); fs_ = (ffkey[lo:hi] - m * 4294967296).astype('<i8')
        f.write(struct.pack('<I', len(fs_))); f.write(fs_.tobytes())
        evs = ev_by_m.get(m, [])
        f.write(struct.pack('<I', len(evs)))
        for k_ in evs: f.write(struct.pack('<Idd', int(new_ev[k_] - a), float(yn[k_]), float(fl[k_])))
        f.write(struct.pack('<I', len(q)))
        for e in q:
            f.write(struct.pack('<qqdqdBd', int(os_[e]), int(ou[e]), float(obal[e]), int(onh[e]), float(tsl[e]), int(gate[e]), float(pred[e])))
            f.write(FQ[e].astype('<f8').tobytes()); f.write(XG[e].astype('<f4').tobytes())
            selk.add(int(ou[e]))
        if creator[m] >= 0: crek.add(int(creator[m]))
        nq_tot += len(q)
    for st_, arr in (('bot', isbot), ('fleet', isfleet), ('mega', ismega)):
        ids = np.array(sorted(u for u in U if arr[u]), '<i8'); f.write(struct.pack('<I', len(ids))); f.write(ids.tobytes())
    for o, keys, kset in ((o_sel, sk, sorted(selk)), (o_tok, tk_, [int(m) for m in ms_]), (o_cre, ck_, sorted(crek))):
        f.write(struct.pack('<I', len(kset)))
        for key in kset:
            s0e, ye, fe = evlist(o, keys, key); f.write(struct.pack('<qI', key, len(s0e)))
            rec = np.zeros(len(s0e), dtype=[('s', '<i8'), ('y', '<f8'), ('f', '<f8')]); rec['s'] = s0e; rec['y'] = ye; rec['f'] = fe; f.write(rec.tobytes())
    f.close(); log('fixture', path, 'mints', len(ms_), 'queries', nq_tot, 'bytes', os.path.getsize(path))
write_fixture(OUT + '/fixture_small.bin', pick(4, 3, 2500, 40), 120)
write_fixture(OUT + '/fixture_big.bin', pick(60, 60, 20000, 20), 400)
log('done')
