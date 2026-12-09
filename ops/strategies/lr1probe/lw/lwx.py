"""lwx.py: the LWR3 (sniper-launchwatch-1208) pipeline, re-runnable on NEW tape days, for the dip72 Phase-2 landing probe.
READ-ONLY on the study folder / its data; writes only to DATA (= /home/it/sniper-data/dip72-probe/).
The kernels are the study's own lw_kern.py (copied byte for byte: sha256 c6f04688..., = frozen_LWR3.json sha256_code).
The steps reproduce b1_rows.py (rows), b2_events.py (events + causal features; NO labels: only the y3 outcome the wallet record needs),
b3_wallet.py / b3v2_wallet.py (the causal wallet record v1 / v2 + smart-money windows), lw_data.load (the 93 inputs) and the frozen model
m_r30v2.pkl (sha256 ea401287...). Old runs (11-08 .. 12-07 04:15 PKT start) are read from the study's DATA unchanged; the runs this
folder extracted again (complete 12-08 = run_20261207_2310, and every later run) come from DATA here.
Labels: MEASURED (tape) / MODELLED (the frozen model's score)."""
import os, sys, json, glob, time, numpy as np
os.environ.setdefault('NUMBA_CACHE_DIR', '/home/it/sniper-data/dip72-probe/numba')
os.environ.setdefault('OMP_NUM_THREADS', '1')
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import lw_kern as K

STUDY = '/home/it/sniper-studies/sniper-launchwatch-1208/'
DATA_OLD = '/home/it/sniper-data/launchwatch-1208/'
DATA = os.environ.get('DX_DATA', '/home/it/sniper-data/dip72-probe/')
XNEW = DATA + 'x/'
TAPE = '/data/tapes/collect/'
XA_OLD = '/home/it/sniper-data/dumpx-a/x/'
XL_OLD = '/home/it/sniper-data/lhc-1208/x/'
XA_BIN = '/home/it/sniper-studies/sniper-dumpx-1207/A/code/xa'
MODEL = DATA_OLD + 'm_r30v2.pkl'
MODEL_SHA = 'ea401287fa28960e0d1f8e7c0b08e866902d9e1eaa18606ca5586dc0d46dcaf1'
# the study's 31 runs; the ones up to run_20261206_2315 are complete in its DATA (run_20261207_2310 there is a partial slice: rebuilt here)
OLDRUNS = ['run_20261108_1220', 'run_20261109_1215', 'run_20261110_0249', 'run_20261111_0245', 'run_20261112_0307', 'run_20261112_1815',
           'run_20261113_1810', 'run_20261114_1805', 'run_20261115_1800', 'run_20261116_1755', 'run_20261117_1750', 'run_20261118_1745',
           'run_20261119_1740', 'run_20261120_1735', 'run_20261122_0030', 'run_20261123_0025', 'run_20261124_0020', 'run_20261125_0015',
           'run_20261126_0010', 'run_20261127_0005', 'run_20261128_0000', 'run_20261128_2355', 'run_20261129_2350', 'run_20261130_2345',
           'run_20261201_2340', 'run_20261202_2335', 'run_20261203_2330', 'run_20261204_2325', 'run_20261205_2320', 'run_20261206_2315']
FIRST_NEW = 'run_20261207_2310'
A58 = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'


def h64(a):
    n = 0
    for ch in a: n = n * 58 + A58.index(ch)
    return int.from_bytes(n.to_bytes(32, 'big')[:8], 'little')


def tape_runs():
    """every recorder run from the study's first on (name order = time order)"""
    out = []
    for d in sorted(glob.glob(TAPE + 'run_2026*')):
        r = os.path.basename(d)
        if os.path.isdir(d) and os.path.exists(d + '/run.json') and r >= OLDRUNS[0]: out.append(r)
    return out


def new_runs():
    return [r for r in tape_runs() if r >= FIRST_NEW]


def all_runs():
    return OLDRUNS + new_runs()


def is_new(run): return run >= FIRST_NEW


def run_info(r):
    j = json.load(open(TAPE + r + '/run.json')); return j['start_slot'], j['start_time'], j['window_end_time']


def xpath(run):
    if is_new(run): return XNEW + run + '.npz'
    return (XL_OLD if run == 'run_20261206_2315' else XA_OLD) + run + '.npz'


def dpath(run, kind):
    """kind: rows | ev | wf | wf2 | sc_r30v2 (.npy)"""
    ext = '.npy' if kind.startswith('sc_') else '.npz'
    return (DATA if is_new(run) else DATA_OLD) + '%s_%s%s' % (kind, run, ext)


# ---------------------------------------------------------------- slot -> unix time (PKT days)
_ST = None


def _slot_time():
    """the study's map (lhc-1208 slot_time2.npz, ends 12-08 ~15:35 PKT) + every later launch's (slot, block time) from the tapes' launches.jsonl"""
    global _ST
    if _ST is not None: return _ST
    z = np.load('/home/it/sniper-data/lhc-1208/slot_time2.npz'); s0, t0 = z['s'].astype(np.float64), z['t'].astype(np.float64)
    cache = DATA + 'slot_time_new.npz'
    runs = new_runs()
    key = ','.join('%s:%d' % (r, os.path.getsize(TAPE + r + '/launches.jsonl')) for r in runs)
    if os.path.exists(cache):
        c = np.load(cache, allow_pickle=True)
        if str(c['key']) == key: s1, t1 = c['s'], c['t']
        else: s1 = None
    else: s1 = None
    if s1 is None:
        S, T = [], []
        for r in runs:
            for l in open(TAPE + r + '/launches.jsonl'):
                try: x = json.loads(l)
                except Exception: continue
                if x.get('slot') and x.get('bt'): S.append(x['slot']); T.append(x['bt'])
        s1 = np.array(S, np.float64); t1 = np.array(T, np.float64)
        o = np.argsort(s1); s1, t1 = s1[o], t1[o]
        np.savez(cache, s=s1, t=t1, key=key)
    m = s1 > s0[-1]
    s = np.r_[s0, s1[m]]; t = np.r_[t0, t1[m]]
    # monotone block time (bt is whole seconds)
    t = np.maximum.accumulate(t)
    _ST = (s, t)
    return _ST


def unix_of(slots):
    s, t = _slot_time()
    return np.interp(np.asarray(slots, np.float64), s, t)


D0 = int(np.floor((1796598905 + 5 * 3600) / 86400))   # PKT day index 0 = 12-07 (the study's)


def day_of(slots):
    u = unix_of(slots)
    return (np.floor((u + 5 * 3600) / 86400) - D0).astype(np.int16)


def day_name(d):
    return time.strftime('%m-%d', time.gmtime((D0 + int(d)) * 86400))


def day_index(mmdd):
    """'12-08' -> 1"""
    for d in range(-40, 40):
        if day_name(d) == mmdd: return d
    raise ValueError(mmdd)


# ---------------------------------------------------------------- extraction (the study's xa decoder + x_pack), new runs only
def extract(run, log=print):
    """xa + pack for a NEW run into XNEW (re-extracts when the tape grew since). Caller caps memory (systemd-run)."""
    import subprocess
    os.makedirs(XNEW, exist_ok=True)
    out = XNEW + run + '.npz'; stamp = XNEW + run + '.chunks'
    chunks = len(glob.glob(TAPE + run + '/txs/*.jsonl.gz'))
    if os.path.exists(out) and os.path.exists(stamp) and open(stamp).read().strip() == str(chunks): return False
    if os.path.exists(out) and not os.path.exists(stamp):
        # extracted by hand earlier: keep it unless the tape grew past it (the stamp is written now)
        pass
    subprocess.run([XA_BIN, TAPE + run, XNEW + run], check=True, stdout=subprocess.DEVNULL)
    subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'x_pack.py'), run], check=True, env=dict(os.environ, XDIR=XNEW), stdout=subprocess.DEVNULL)
    open(stamp, 'w').write(str(chunks))
    log('%s extracted (%d chunks)' % (run, chunks))
    return True


# ---------------------------------------------------------------- b1_rows (owned tokens, Mayhem excluded)
def build_rows(run):
    st_slot, st_time, wend = run_info(run)
    runs = all_runs(); k = runs.index(run)
    nxt_time = run_info(runs[k + 1])[1] if k + 1 < len(runs) else 1e18
    end_time = min(wend, nxt_time)
    L = []
    for l in open(TAPE + run + '/launches.jsonl'):
        try: x = json.loads(l)
        except Exception: continue
        if x.get('err') is not None: continue
        if x['slot'] < st_slot or x['bt'] >= end_time: continue
        ixn = x.get('ixn') or []
        L.append((h64(x['mint']), x['slot'], x['idx'], h64(x['creator']), h64(x['payer']), x.get('fee') or 0, 1 if 'InitializeMayhemState' in ixn else 0))
    Lt = np.array(L, dtype=[('mint', 'u8'), ('cs', 'i8'), ('ci', 'i4'), ('creator', 'u8'), ('payer', 'u8'), ('cfee', 'i8'), ('mayhem', 'i1')])
    _, ui = np.unique(Lt['mint'], return_index=True); Lt = Lt[np.sort(ui)]
    mh_old = np.load('/home/it/sniper-data/dumpx-a/mayhem.npy')
    Lt['mayhem'] |= np.isin(Lt['mint'], mh_old).astype(np.int8)
    n_may = int(Lt['mayhem'].sum()); n_tok_all = len(Lt)
    Lt = Lt[Lt['mayhem'] == 0]
    o = np.argsort(Lt['mint']); Lt = Lt[o]
    Z = np.load(xpath(run)); Kk = Z['keys']
    v0 = np.flatnonzero(Z['venue'] == 0)
    m64 = Kk[Z['mint'][v0]]
    pos = np.searchsorted(Lt['mint'], m64); pos = np.minimum(pos, len(Lt) - 1)
    own = Lt['mint'][pos] == m64
    v0 = v0[own]; tok = pos[own].astype(np.int32)
    d = {'s': Z['s'][v0].astype(np.int64), 'i': Z['i'][v0].astype(np.int32), 'j': Z['j'][v0].astype(np.int16)}
    o = np.lexsort((d['j'], d['i'], d['s'], tok))
    idx = v0[o]
    R = dict(tok=tok[o], s=d['s'][o], i=d['i'][o], j=d['j'][o], flags=Z['flags'][idx], sol=(Z['qa'][idx] / 1e9).astype(np.float32), base=Z['base'][idx], qres=Z['qres'][idx],
             bres=Z['bres'][idx], ubal=Z['ubal'][idx], user=Kk[Z['user'][idx]], fee=Z['fee'][idx], cup=Z['cup'][idx], tip=Z['tip'][idx], nev=Z['nev'][idx])
    nt = len(Lt)
    sig = np.zeros((nt, 3), np.int64) - 1
    cr = ((R['flags'] & 2) > 0) & (R['s'] == Lt['cs'][R['tok']]) & (R['i'] == Lt['ci'][R['tok']])
    ci_ = np.flatnonzero(cr)
    sig[R['tok'][ci_], 0] = R['fee'][ci_]; sig[R['tok'][ci_], 1] = R['cup'][ci_]; sig[R['tok'][ci_], 2] = R['tip'][ci_]
    ntr = np.bincount(R['tok'], minlength=nt)
    np.savez(dpath(run, 'rows'), **{'r_' + k: v for k, v in R.items()}, t_mint=Lt['mint'], t_cs=Lt['cs'], t_ci=Lt['ci'], t_creator=Lt['creator'], t_payer=Lt['payer'],
             t_sig=sig, t_ntr=ntr, end_slot=int(Z['s'].max()), n_may=n_may, n_all=n_tok_all)
    return len(R['s']), nt


def load_rows(run):
    Z = np.load(dpath(run, 'rows'))
    R = {k[2:]: Z[k] for k in Z.files if k.startswith('r_')}
    T = {k[2:]: Z[k] for k in Z.files if k.startswith('t_')}
    return R, T, int(Z['end_slot'])


def prep(R, T):
    """b2_events.prep verbatim"""
    n = len(R['s']); tok = R['tok'].astype(np.int64)
    s = R['s'].astype(np.int64); i = R['i'].astype(np.int64)
    buy = (R['flags'] & 1) > 0
    key = (s << 12) | np.minimum(i, 4095)
    nt = len(T['mint'])
    ntr = np.bincount(tok, minlength=nt); en = np.cumsum(ntr).astype(np.int64); st = en - ntr
    qres = R['qres'].astype(np.float64); bres = R['bres'].astype(np.float64)
    price = qres / np.maximum(bres, 1.0)
    uid = np.unique(R['user'], return_inverse=True)[1].astype(np.int64)
    pbs = np.full(n, -1, np.int64)
    bi = np.flatnonzero(buy)
    o = np.lexsort((key[bi], uid[bi], tok[bi])); b2 = bi[o]
    same = (tok[b2][1:] == tok[b2][:-1]) & (uid[b2][1:] == uid[b2][:-1])
    pbs[b2[1:][same]] = s[b2[:-1][same]]
    return dict(n=n, tok=tok, s=s, i=i, buy=buy, key=key, st=st, en=en, qres=qres, bres=bres, price=price, uid=uid, pbs=pbs, sol=R['sol'].astype(np.float64),
                base=R['base'].astype(np.float64), flags=R['flags'], ubal=R['ubal'].astype(np.float64), fee=R['fee'].astype(np.int64), cup=R['cup'].astype(np.int64),
                tip=R['tip'].astype(np.int64), nev=R['nev'].astype(np.int64))


# ---------------------------------------------------------------- b2_events (features + y3; no replay labels)
def build_events(run, solmin=0.1, tail_cut=700):
    R, T, end_slot = load_rows(run)
    P = prep(R, T)
    cs = T['cs'].astype(np.int64); ci = T['ci'].astype(np.int64); sig = T['sig']
    C = K.row_state(P['st'], P['en'], P['s'], P['i'], P['buy'], P['sol'], P['price'], P['flags'], P['ubal'], P['fee'], P['tip'], P['pbs'], cs, ci, sig[:, 0], sig[:, 2])
    vsol = P['qres'] / 1e9
    day_row = day_of(P['s'])
    m = P['buy'] & (P['sol'] >= solmin) & (vsol <= 82.0) & (P['s'] <= end_slot - tail_cut) & (day_row >= -29)
    ev = np.flatnonzero(m).astype(np.int64); tk = P['tok'][ev]
    F = K.feat_events(ev, tk, P['st'], P['en'], P['s'], P['i'], P['buy'], P['sol'], P['price'], P['qres'], P['flags'], P['fee'], P['cup'], P['tip'], P['nev'], P['pbs'], C, cs)
    y3 = K.fwd_ret(ev, tk, P['en'], P['s'], P['price'], 3)
    t_ = tk; age = P['s'][ev] - cs[t_]
    isc = (P['flags'][ev] & 2) > 0
    sigm = (sig[t_, 0] >= 0) & (P['fee'][ev] == sig[t_, 0]) & (P['tip'][ev] == sig[t_, 2]) & (P['cup'][ev] == sig[t_, 1])
    near = (age == 0) & (np.abs(P['i'][ev] - ci[t_]) <= 8)
    tipm = (sig[t_, 2] > 0) & (P['tip'][ev] == sig[t_, 2])
    bund = np.where(isc, 1, np.where((age == 0) & (sigm | (near & tipm)), 2, 0)).astype(np.int8)
    ioff = np.where(age == 0, P['i'][ev] - ci[t_], 9999).astype(np.int32)
    # creator / create payer of the token (the engine's lr1 mid rule refuses both): kept for the recall measurement
    is_creator = (R['user'][ev] == T['creator'][tk]) | (R['user'][ev] == T['payer'][tk])
    out = dict(row=ev, tok=tk.astype(np.int32), s=P['s'][ev], i=P['i'][ev].astype(np.int16), j=R['j'][ev], user=R['user'][ev], sol=P['sol'][ev].astype(np.float32),
               day=day_of(P['s'][ev]), bund=bund, ioff=ioff, F=F, y3=y3, mint=T['mint'][tk], is_creator=is_creator, vmax=np.zeros(len(ev), np.float32))
    # the curve's highest vSOL before the event (the engine stops following a token once its curve reached 100 vSOL)
    out['vmax'] = _vmax_before(ev, tk, P['st'], P['qres']).astype(np.float32)
    np.savez(dpath(run, 'ev'), **out)
    return len(ev)


def _vmax_before(ev, tk, st, qres):
    import numba as nb

    @nb.njit(cache=False)
    def f(ev, tk, st, qres):
        out = np.zeros(len(ev))
        lastt = -1; mx = 0.0; lastr = -1
        for e in range(len(ev)):
            r = ev[e]; t = tk[e]
            if t != lastt:
                lastt = t; mx = 0.0; lastr = st[t] - 1
            for q in range(lastr + 1, r + 1):
                if qres[q] > mx: mx = qres[q]
            lastr = r
            out[e] = mx / 1e9
        return out
    return f(ev, tk, st, qres)


# ---------------------------------------------------------------- b3 / b3v2: the causal wallet record (walk-forward over PKT days)
def wallet_walk(runs, snap_days=(), log=print):
    """the study's walk-forward (LAG 0): per event the trigger wallet's record from PRIOR PKT days (v1: n, mean, win, sd; v2: decayed mean / n,
    yesterday's mean / n, >= 1 SOL mean / n, size-weighted sum). Returns (per-run slices, uw, snapshots{day: per-wallet stats AFTER that day})."""
    U = []; Dy = []; Y = []; So = []; cnt = []
    for r in runs:
        Z = np.load(dpath(r, 'ev'))
        U.append(Z['user']); Dy.append(Z['day']); Y.append(Z['y3']); So.append(Z['sol']); cnt.append(len(Z['user']))
    U = np.concatenate(U); Dy = np.concatenate(Dy).astype(np.int64); Y = np.concatenate(Y).astype(np.float64); So = np.concatenate(So).astype(np.float64)
    y1 = np.clip(Y, -0.5, 1.0) - 0.04
    uw, uid = np.unique(U, return_inverse=True); nW = len(uw)
    log('wallet walk: events %d wallets %d' % (len(U), nW))
    # v1
    S = np.zeros(nW); N = np.zeros(nW); W = np.zeros(nW); S2 = np.zeros(nW)
    wn = np.zeros(len(U), np.float32); wmean = np.zeros(len(U), np.float32); wwin = np.zeros(len(U), np.float32); wsd = np.zeros(len(U), np.float32)
    # v2
    ES = np.zeros(nW); EN = np.zeros(nW); Y1S = np.zeros(nW); Y1N = np.zeros(nW); BS = np.zeros(nW); BN = np.zeros(nW); VS = np.zeros(nW)
    F2 = np.zeros((len(U), 7), np.float32)
    snaps = {}
    days = np.unique(Dy); prev_day = None
    for d in days:
        if prev_day is not None:
            ES *= 0.7 ** (d - prev_day); EN *= 0.7 ** (d - prev_day)
            if d - prev_day != 1: Y1S[:] = 0; Y1N[:] = 0
        m = np.flatnonzero(Dy == d); u = uid[m]
        wn[m] = N[u]; wmean[m] = S[u] / np.maximum(N[u], 1); wwin[m] = W[u] / np.maximum(N[u], 1)
        wsd[m] = np.sqrt(np.maximum(S2[u] / np.maximum(N[u], 1) - wmean[m] ** 2, 0))
        F2[m, 0] = ES[u] / np.maximum(EN[u], 1e-9); F2[m, 1] = EN[u]; F2[m, 2] = Y1S[u] / np.maximum(Y1N[u], 1); F2[m, 3] = Y1N[u]
        F2[m, 4] = BS[u] / np.maximum(BN[u], 1); F2[m, 5] = BN[u]; F2[m, 6] = np.clip(VS[u], -5, 5)
        # day d's own events into the record (LAG 0: they count from day d+1 on)
        np.add.at(S, u, y1[m]); np.add.at(N, u, 1); np.add.at(W, u, (y1[m] > 0).astype(float)); np.add.at(S2, u, y1[m] ** 2)
        np.add.at(ES, u, y1[m]); np.add.at(EN, u, 1.0)
        Y1S[:] = 0; Y1N[:] = 0; np.add.at(Y1S, u, y1[m]); np.add.at(Y1N, u, 1.0)
        big = So[m] >= 1.0
        np.add.at(BS, u[big], y1[m][big]); np.add.at(BN, u[big], 1.0)
        np.add.at(VS, u, y1[m] * So[m])
        if int(d) in snap_days:
            snaps[int(d)] = dict(N=N.copy(), S=S.copy(), W=W.copy(), S2=S2.copy(), ES=ES.copy(), EN=EN.copy(), Y1S=Y1S.copy(), Y1N=Y1N.copy(), BS=BS.copy(), BN=BN.copy(), VS=VS.copy())
        prev_day = d
    sl = {}; pos = 0
    for r, c in zip(runs, cnt):
        sl[r] = slice(pos, pos + c); pos += c
    return dict(sl=sl, wn=wn, wmean=wmean, wwin=wwin, wsd=wsd, F2=F2, uw=uw, uid=uid, snaps=snaps)


def smart_feats(run, wv):
    """b3 smart (G, v1 good/bad wallets in 4/16/64-slot windows) + b3v2 smart2 (G2) for one run's events"""
    import numba as nb
    sl = wv['sl'][run]
    Z = np.load(dpath(run, 'ev')); R, T, end_slot = load_rows(run); P = prep(R, T)
    n = P['n']; ev = Z['row']
    wn, wmean, wwin = wv['wn'][sl], wv['wmean'][sl], wv['wwin'][sl]
    good = np.zeros(n, np.int8); wm_row = np.zeros(n, np.float64)
    g = np.where((wn >= 20) & (wmean >= 0.03) & (wwin >= 0.5), 1, np.where((wn >= 20) & (wmean <= -0.03), -1, 0)).astype(np.int8)
    good[ev] = g; wm_row[ev] = wmean
    G = K.smart(ev, P['tok'][ev], P['st'], P['s'], P['buy'], good, wm_row)
    em = np.zeros(n); en_ = np.zeros(n)
    em[ev] = wv['F2'][sl, 0]; en_[ev] = wv['F2'][sl, 1]
    G2 = _smart2(ev, P['tok'][ev], P['st'], P['s'], P['buy'], em, en_)
    return G, G2


def _smart2(ev, tk, st, s, buy, em, en_):
    """b3v2_wallet.smart2 verbatim"""
    import numba as nb

    @nb.njit(cache=False)
    def smart2(ev, tk, st, s, buy, em, en_):
        ne = len(ev); G = np.zeros((ne, 6), np.float32)
        for e in range(ne):
            r = ev[e]; a0 = st[tk[e]]; sr = s[r]; q = r; cnt = 0
            n4 = 0.0; n16 = 0.0; s4 = 0.0; s16 = 0.0; mx = -1.0; nneg = 0.0
            while q >= a0 and cnt < 6000:
                d = sr - s[q]
                if d >= 16: break
                if buy[q] and en_[q] >= 5:
                    if em[q] >= 0.04:
                        if d < 4: n4 += 1; s4 += em[q]
                        n16 += 1; s16 += em[q]
                        if em[q] > mx: mx = em[q]
                    elif em[q] <= -0.04: nneg += 1
                q -= 1; cnt += 1
            G[e, 0] = n4; G[e, 1] = n16; G[e, 2] = s4; G[e, 3] = s16; G[e, 4] = mx; G[e, 5] = nneg
        return G
    return smart2(ev, tk, st, s, buy, em, en_)


def write_wf(run, wv):
    sl = wv['sl'][run]
    G, G2 = smart_feats(run, wv)
    np.savez(dpath(run, 'wf'), wn=wv['wn'][sl], wmean=wv['wmean'][sl], wwin=wv['wwin'][sl], wsd=wv['wsd'][sl], G=G)
    np.savez(dpath(run, 'wf2'), F2=wv['F2'][sl], G2=G2)


# ---------------------------------------------------------------- lw_data.load (LW_V2=1) + the frozen model
def load_X(run):
    Z = np.load(dpath(run, 'ev')); W = np.load(dpath(run, 'wf')); W2 = np.load(dpath(run, 'wf2'))
    F = Z['F']; G = W['G']
    hour = ((unix_of(Z['s'].astype(np.float64)) + 5 * 3600) % 86400) / 3600.0
    ext = np.c_[W['wn'], W['wmean'], W['wwin'], W['wsd'], G[:, 0], G[:, 1], G[:, 2], G[:, 3], G[:, 4], hour, (Z['bund'] > 0), np.clip(Z['ioff'], -50, 200)].astype(np.float32)
    X = np.concatenate([F, ext], 1)
    X = np.concatenate([X, W2['F2'], W2['G2']], 1).astype(np.float32)
    return X, Z


_M = None


def model():
    global _M
    if _M is None:
        import pickle, hashlib
        b = open(MODEL, 'rb').read()
        if hashlib.sha256(b).hexdigest() != MODEL_SHA: raise SystemExit('the frozen model file changed: ' + MODEL)
        _M = pickle.loads(b)
    return _M


def score_run(run):
    m, cols = model()
    X, Z = load_X(run)
    sc = m.predict(X[:, cols]).astype(np.float32) if len(X) else np.zeros(0, np.float32)
    np.save(dpath(run, 'sc_r30v2'), sc)
    return sc


# ---------------------------------------------------------------- LWR3 picks (b20_final: score >= theta, age >= 3, one per token per 3 slots)
THETA = {'S10': 0.006, 'S30': 0.010, 'S60': 0.010, 'L40': 0.015}


import numba as _nb


@_nb.njit(cache=True)
def _dedupe(tokg, s, sel, gap):
    acc = np.zeros(len(sel), np.bool_); last_t = -1; last_s = -10 ** 9
    for k in range(len(sel)):
        if tokg[k] != last_t: last_t = tokg[k]; last_s = -10 ** 9
        if sel[k] and s[k] - last_s >= gap:
            acc[k] = True; last_s = s[k]
    return acc


def dedupe(tokg, s, sel, gap):
    """lw_eval.dedupe verbatim (events in token-major time order)"""
    return _dedupe(np.asarray(tokg, np.int64), np.asarray(s, np.int64), np.asarray(sel, np.bool_), int(gap))
