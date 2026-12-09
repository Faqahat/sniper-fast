"""ext.py: the probe report's scoring of every event of a recorder run's tokens on rows that run past the run's 20-min tail (the next run's
tape), with the study's 93 inputs and the wallet record from the walk-forward snapshot of the day before each event (see probe_report.py)."""
import os, sys, numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import lwx as X
import lw_kern as K


def extended_events(run, nxt):
    """the run's owned tokens with their rows from this run's tape AND the next run's (past the 20-min tail); every event (buy >= 0.1, vSOL <= 82)
    with the study's 93 inputs; the wallet records from the walk-forward snapshot of the day before each event"""
    R, T, end_slot = X.load_rows(run)
    if nxt is not None and os.path.exists(X.xpath(nxt)):
        Z = np.load(X.xpath(nxt)); Kk = Z['keys']
        v0 = np.flatnonzero(Z['venue'] == 0); m64 = Kk[Z['mint'][v0]]
        o = np.argsort(T['mint']); tm = T['mint'][o]
        pos = np.minimum(np.searchsorted(tm, m64), len(tm) - 1); own = tm[pos] == m64
        v0 = v0[own]; tok = o[pos[own]].astype(np.int32)
        # rows of the next tape after this tape's last slot of each token (the overlap is in both tapes: keep the first copy)
        last = np.full(len(T['mint']), -1, np.int64); np.maximum.at(last, R['tok'], R['s'])
        keep = Z['s'][v0].astype(np.int64) > last[tok]
        v0 = v0[keep]; tok = tok[keep]
        add = dict(tok=tok, s=Z['s'][v0].astype(np.int64), i=Z['i'][v0].astype(np.int32), j=Z['j'][v0].astype(np.int16), flags=Z['flags'][v0], sol=(Z['qa'][v0] / 1e9).astype(np.float32),
                   base=Z['base'][v0], qres=Z['qres'][v0], bres=Z['bres'][v0], ubal=Z['ubal'][v0], user=Kk[Z['user'][v0]], fee=Z['fee'][v0], cup=Z['cup'][v0], tip=Z['tip'][v0], nev=Z['nev'][v0])
        R = {k: np.concatenate([R[k], add[k].astype(R[k].dtype)]) for k in R}
        o = np.lexsort((R['j'], R['i'], R['s'], R['tok'])); R = {k: v[o] for k, v in R.items()}
        end_slot = max(end_slot, int(Z['s'].max()))
    Pp = X.prep(R, T)
    cs = T['cs'].astype(np.int64); ci = T['ci'].astype(np.int64); sig = T['sig']
    C = K.row_state(Pp['st'], Pp['en'], Pp['s'], Pp['i'], Pp['buy'], Pp['sol'], Pp['price'], Pp['flags'], Pp['ubal'], Pp['fee'], Pp['tip'], Pp['pbs'], cs, ci, sig[:, 0], sig[:, 2])
    vsol = Pp['qres'] / 1e9
    day_row = X.day_of(Pp['s'])
    ev = np.flatnonzero(Pp['buy'] & (Pp['sol'] >= 0.1) & (vsol <= 82.0)).astype(np.int64); tk = Pp['tok'][ev]
    F = K.feat_events(ev, tk, Pp['st'], Pp['en'], Pp['s'], Pp['i'], Pp['buy'], Pp['sol'], Pp['price'], Pp['qres'], Pp['flags'], Pp['fee'], Pp['cup'], Pp['tip'], Pp['nev'], Pp['pbs'], C, cs)
    age = Pp['s'][ev] - cs[tk]
    isc = (Pp['flags'][ev] & 2) > 0
    sigm = (sig[tk, 0] >= 0) & (Pp['fee'][ev] == sig[tk, 0]) & (Pp['tip'][ev] == sig[tk, 2]) & (Pp['cup'][ev] == sig[tk, 1])
    near = (age == 0) & (np.abs(Pp['i'][ev] - ci[tk]) <= 8)
    tipm = (sig[tk, 2] > 0) & (Pp['tip'][ev] == sig[tk, 2])
    bund = np.where(isc, 1, np.where((age == 0) & (sigm | (near & tipm)), 2, 0)).astype(np.int8)
    ioff = np.where(age == 0, Pp['i'][ev] - ci[tk], 9999).astype(np.int32)
    # the wallet record of every event from the snapshot after its previous day
    dev = day_row[ev].astype(np.int64)
    W = np.zeros((len(ev), 4), np.float32); F2 = np.zeros((len(ev), 7), np.float32)
    users = R['user'][ev]
    for d in np.unique(dev):
        fn = X.DATA + 'wsnap_%d.npz' % (d - 1)
        if not os.path.exists(fn): raise SystemExit('no wallet snapshot for the day before %s (%s): run build_new.py with SNAP_DAYS incl. %d' % (X.day_name(d), fn, d - 1))
        S = np.load(fn); uw = S['uw']
        m = np.flatnonzero(dev == d)
        p = np.searchsorted(uw, users[m]); p = np.minimum(p, len(uw) - 1); hit = uw[p] == users[m]
        def g(k): v = np.zeros(len(m)); v[hit] = S[k][p[hit]]; return v
        N, Ss, Ww, S2 = g('N'), g('S'), g('W'), g('S2')
        mean = Ss / np.maximum(N, 1)
        W[m, 0] = N; W[m, 1] = mean; W[m, 2] = Ww / np.maximum(N, 1); m32 = mean.astype(np.float32); W[m, 3] = np.sqrt(np.maximum(S2 / np.maximum(N, 1) - m32 ** 2, 0))
        ES, EN, Y1S, Y1N, BS, BN, VS = g('ES') * 0.7, g('EN') * 0.7, g('Y1S'), g('Y1N'), g('BS'), g('BN'), g('VS')
        F2[m, 0] = ES / np.maximum(EN, 1e-9); F2[m, 1] = EN; F2[m, 2] = Y1S / np.maximum(Y1N, 1); F2[m, 3] = Y1N
        F2[m, 4] = BS / np.maximum(BN, 1); F2[m, 5] = BN; F2[m, 6] = np.clip(VS, -5, 5)
    # smart-money windows (b3 smart / b3v2 smart2) with every event row's record
    n = Pp['n']
    good = np.zeros(n, np.int8); wm_row = np.zeros(n); em = np.zeros(n); en_ = np.zeros(n)
    g1 = np.where((W[:, 0] >= 20) & (W[:, 1] >= 0.03) & (W[:, 2] >= 0.5), 1, np.where((W[:, 0] >= 20) & (W[:, 1] <= -0.03), -1, 0)).astype(np.int8)
    good[ev] = g1; wm_row[ev] = W[:, 1]; em[ev] = F2[:, 0]; en_[ev] = F2[:, 1]
    G = K.smart(ev, tk, Pp['st'], Pp['s'], Pp['buy'], good, wm_row)
    G2 = X._smart2(ev, tk, Pp['st'], Pp['s'], Pp['buy'], em, en_)
    hour = ((X.unix_of(Pp['s'][ev].astype(np.float64)) + 5 * 3600) % 86400) / 3600.0
    Xm = np.concatenate([F, np.c_[W, G[:, 0], G[:, 1], G[:, 2], G[:, 3], G[:, 4], hour, (bund > 0), np.clip(ioff, -50, 200)].astype(np.float32), F2, G2], 1).astype(np.float32)
    m, cols = X.model()
    sc = m.predict(Xm[:, cols]).astype(np.float32)
    return dict(X=Xm, j=R['j'][ev].astype(np.int64), ev=ev, mint=T['mint'][tk], tok=tk, s=Pp['s'][ev], i=Pp['i'][ev], user=R['user'][ev], sol=Pp['sol'][ev], age=age, sc=sc, day=day_row[ev], vsol=vsol[ev], W=W)

