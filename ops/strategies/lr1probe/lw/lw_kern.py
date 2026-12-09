"""lw_kern.py: numba kernels. Rows are token-major sorted arrays (b1_rows). PAPER.
 - row_state: per-row causal cumulative state (inclusive of the row)
 - feat_events: launch-state features per event row (backward window scan, all causal: only rows <= event row in (s,i,j) order)
 - fwd_ret: forward price move proxy (labels only, never a feature)
 - sim: exact flow replay of our buy + patch exit policy (port of DUMPX-A lib_x.replay with absolute slots, generic step policy)
 - label_all: replay at landing rows x sizes x modes for every event (exit H1)
"""
import numpy as np, numba as nb
SELL_POS = 150; LAGX = 120; KO = 0.10
FEE = 0.0125; RATE = 1e-9
BUY_TX = 0.0015; SELL_TX = 0.0015; FAILC = 0.0005
P0 = 30e9 / 1.073e15       # initial curve price (lamports per raw token unit)

# ------------------------------------------------------------------ per-row cumulative state
@nb.njit(cache=True)
def row_state(st, en, s, i, buy, sol, price, flags, ubal, fee, tip, pbs, cs, ci, sig_fee, sig_tip):
    n = len(s)
    C = np.zeros((n, 14), np.float32)
    # 0 nbuy 1 nsell 2 ub (unique buyers) 3 sbuy 4 ssell 5 peak price 6 creator buy SOL 7 creator sell SOL 8 creator ubal first 9 creator ubal last
    # 10 cs_nb 11 cs_sol 12 cs_tip_n 13 cs_samesig
    for t in range(len(st)):
        nb_ = 0.0; ns_ = 0.0; ub = 0.0; sb = 0.0; ss = 0.0; pk = P0; cb = 0.0; csl = 0.0; cu0 = -1.0; cu1 = -1.0
        c_nb = 0.0; c_sol = 0.0; c_tip = 0.0; c_same = 0.0
        for r in range(st[t], en[t]):
            if buy[r]:
                nb_ += 1; sb += sol[r]
                if pbs[r] < 0: ub += 1
            else:
                ns_ += 1; ss += sol[r]
            if price[r] > pk: pk = price[r]
            if (flags[r] & 2) > 0:
                if buy[r]: cb += sol[r]
                else: csl += sol[r]
                if cu0 < 0 and buy[r]: cu0 = ubal[r]
                cu1 = ubal[r]
            if s[r] == cs[t] and buy[r]:
                c_nb += 1; c_sol += sol[r]
                if tip[r] > 0: c_tip += 1
                if sig_fee[t] >= 0 and fee[r] == sig_fee[t] and tip[r] == sig_tip[t]: c_same += 1
            C[r, 0] = nb_; C[r, 1] = ns_; C[r, 2] = ub; C[r, 3] = sb; C[r, 4] = ss; C[r, 5] = pk; C[r, 6] = cb; C[r, 7] = csl; C[r, 8] = cu0; C[r, 9] = cu1
            C[r, 10] = c_nb; C[r, 11] = c_sol; C[r, 12] = c_tip; C[r, 13] = c_same
    return C

NF = 68
FN = ['sol', 'age', 'ntr', 'vsol', 'fill', 'mv_launch', 'mv1', 'mv3', 'mv10', 'mv30', 'dd_peak', 'prev_gap', 'i_pos', 'logfee', 'tip', 'logcup', 'nev',
      'nb_tot', 'ns_tot', 'ub_tot', 'sb_tot', 'ss_tot', 'cr_dev', 'cr_sold', 'cr_hold', 'cs_nb', 'cs_sol', 'cs_tip', 'cs_same', 'is_cr', 'unused30',
      'nb1', 'sb1', 'ns1', 'ss1', 'nb2', 'sb2', 'ns2', 'nb4', 'sb4', 'ns4', 'ss4', 'ub4', 'new4', 'nb8', 'sb8', 'ns8', 'ub8', 'new8', 'nb16', 'sb16', 'ns16', 'ub16', 'new16',
      'nb32', 'sb32', 'ub32', 'nb4p', 'nb8p', 'nb16p', 'sb4p', 'sb8p', 'sb16p', 'mx16', 'big16', 'dust16', 'tipsh16', 'heavysh16']
assert len(FN) == NF

@nb.njit(cache=True)
def feat_events(ev, tk, st, en, s, i, buy, sol, price, qres, flags, fee, cup, tip, nev, pbs, C, cs):
    ne = len(ev); F = np.zeros((ne, NF), np.float32)
    for e in range(ne):
        r = ev[e]; t = tk[e]; a0 = st[t]; sr = s[r]
        F[e, 0] = sol[r]; F[e, 1] = sr - cs[t]; F[e, 2] = r - a0 + 1; F[e, 3] = qres[r] / 1e9; F[e, 4] = (qres[r] / 1e9 - 30.0) / 55.0
        F[e, 5] = price[r] / P0 - 1.0
        F[e, 10] = price[r] / C[r, 5] - 1.0
        F[e, 11] = (sr - s[r - 1]) if r > a0 else 99999.0
        F[e, 12] = min(i[r], 4095); F[e, 13] = np.log10(fee[r] + 1.0); F[e, 14] = 1.0 if tip[r] > 0 else 0.0
        F[e, 15] = np.log10(min(cup[r], 4000000000) + 1.0); F[e, 16] = nev[r]
        F[e, 17] = C[r, 0]; F[e, 18] = C[r, 1]; F[e, 19] = C[r, 2]; F[e, 20] = C[r, 3]; F[e, 21] = C[r, 4]
        F[e, 22] = C[r, 6]; F[e, 23] = C[r, 7]
        F[e, 24] = (C[r, 9] / C[r, 8]) if C[r, 8] > 0 else -1.0
        F[e, 25] = C[r, 10]; F[e, 26] = C[r, 11]; F[e, 27] = C[r, 12]; F[e, 28] = C[r, 13]
        F[e, 29] = 1.0 if (flags[r] & 2) > 0 else 0.0
        # windows
        w_nb = np.zeros(6); w_sb = np.zeros(6); w_ns = np.zeros(6); w_ss = np.zeros(6); w_ub = np.zeros(6); w_new = np.zeros(6)
        W = np.array([1, 2, 4, 8, 16, 32])
        pw_nb = np.zeros(3); pw_sb = np.zeros(3)   # previous windows for 4,8,16
        mx = 0.0; big = 0.0; dust = 0.0; tp = 0.0; hv = 0.0; nb16 = 0.0
        got1 = False; got3 = False; got10 = False; got30 = False; crb = 0.0
        q = r; cnt = 0
        while q >= a0 and cnt < 8000:
            d = sr - s[q]
            if d >= 64: break
            if not got1 and d >= 1: F[e, 6] = price[r] / price[q] - 1.0; got1 = True
            if not got3 and d >= 3: F[e, 7] = price[r] / price[q] - 1.0; got3 = True
            if not got10 and d >= 10: F[e, 8] = price[r] / price[q] - 1.0; got10 = True
            if not got30 and d >= 30: F[e, 9] = price[r] / price[q] - 1.0; got30 = True
            for k in range(6):
                if d < W[k]:
                    if buy[q]:
                        w_nb[k] += 1; w_sb[k] += sol[q]
                        if pbs[q] < sr - W[k] + 1: w_ub[k] += 1
                        if pbs[q] < 0: w_new[k] += 1
                    else:
                        w_ns[k] += 1; w_ss[k] += sol[q]
            if buy[q]:
                if d < 16:
                    nb16 += 1
                    if sol[q] > mx: mx = sol[q]
                    if sol[q] >= 0.5: big += 1
                    if sol[q] < 0.1: dust += 1
                    if tip[q] > 0: tp += 1
                    if fee[q] >= 100000: hv += 1
                if d >= 4 and d < 8: pw_nb[0] += 1; pw_sb[0] += sol[q]
                if d >= 8 and d < 16: pw_nb[1] += 1; pw_sb[1] += sol[q]
                if d >= 16 and d < 32: pw_nb[2] += 1; pw_sb[2] += sol[q]
            q -= 1; cnt += 1
        if not got1: F[e, 6] = price[r] / P0 - 1.0
        if not got3: F[e, 7] = price[r] / P0 - 1.0
        if not got10: F[e, 8] = price[r] / P0 - 1.0
        if not got30: F[e, 9] = price[r] / P0 - 1.0
        F[e, 31] = w_nb[0]; F[e, 32] = w_sb[0]; F[e, 33] = w_ns[0]; F[e, 34] = w_ss[0]
        F[e, 35] = w_nb[1]; F[e, 36] = w_sb[1]; F[e, 37] = w_ns[1]
        F[e, 38] = w_nb[2]; F[e, 39] = w_sb[2]; F[e, 40] = w_ns[2]; F[e, 41] = w_ss[2]; F[e, 42] = w_ub[2]; F[e, 43] = w_new[2]
        F[e, 44] = w_nb[3]; F[e, 45] = w_sb[3]; F[e, 46] = w_ns[3]; F[e, 47] = w_ub[3]; F[e, 48] = w_new[3]
        F[e, 49] = w_nb[4]; F[e, 50] = w_sb[4]; F[e, 51] = w_ns[4]; F[e, 52] = w_ub[4]; F[e, 53] = w_new[4]
        F[e, 54] = w_nb[5]; F[e, 55] = w_sb[5]; F[e, 56] = w_ub[5]
        F[e, 57] = pw_nb[0]; F[e, 58] = pw_nb[1]; F[e, 59] = pw_nb[2]; F[e, 60] = pw_sb[0]; F[e, 61] = pw_sb[1]; F[e, 62] = pw_sb[2]
        F[e, 63] = mx; F[e, 64] = big; F[e, 65] = dust
        F[e, 66] = tp / max(nb16, 1.0); F[e, 67] = hv / max(nb16, 1.0)
    return F

@nb.njit(cache=True)
def fwd_ret(ev, tk, en, s, price, h):
    """price at the end of slot s+h (last row with slot <= s+h of the token) / price after the row - 1 (LABEL ONLY)"""
    out = np.zeros(len(ev), np.float32)
    for e in range(len(ev)):
        r = ev[e]; t = tk[e]; q = r
        tgt = s[r] + h
        while q + 1 < en[t] and s[q + 1] <= tgt: q += 1
        out[e] = price[q] / price[r] - 1.0
    return out

# ------------------------------------------------------------------ replay
@nb.njit(cache=True)
def locate(key, lo, hi, t):
    a = lo; b = hi
    while a < b:
        m = (a + b) // 2
        if key[m] <= t: a = m + 1
        else: b = m
    return a - 1

@nb.njit(cache=True)
def sim(key, s, buy, sol, qres, bres, base_, lo, hi, a, sa, size, fb, ko, resdelta,
        nst, st_f, st_x, st_d, sl, stall, ent_extra_ok):
    """our buy lands after row a (slot sa = landing slot). Step policy: step k sells fraction st_f[k] of the ORIGINAL quantity (st_f<0 = all remaining) when price >= entry*(1+st_x[k])
    (sell tx lands LAGX tx after the detecting row) or at its deadline slot sa+st_d[k] idx SELL_POS, whichever first. sl: all out when price <= entry*(1-sl) (sl>0);
    stall: all out when no outside buy (>= 0.01 SOL) for `stall` slots (stall>0). Returns net SOL (before tx costs), n sell txs, exit key."""
    X = qres[a]; Y = bres[a]
    dx = size / RATE / (1.0 + FEE); q = Y * dx / (X + dx)
    p0 = X / Y; X += dx; Y -= q
    pe = X / Y; lift = pe / p0 - 1.0; pko = min(1.0, lift / KO) if ko else 0.0
    qleft = q; cash = 0.0; nsell = 0
    BIG = np.int64(1) << 62
    pend = np.full(nst, BIG, np.int64); sdone = np.zeros(nst, np.bool_)
    for k in range(nst):
        if st_d[k] < 100000: pend[k] = ((sa + np.int64(st_d[k])) << 12) + SELL_POS
    pall = BIG
    last_buy = sa; exit_key = (sa << 12)
    r = a + 1; done = False
    while r < hi:
        kr = key[r]
        # execute pending sells whose landing key is before this row
        while True:
            kmin = BIG; kk = -1
            for k in range(nst):
                if (not sdone[k]) and pend[k] < kmin: kmin = pend[k]; kk = k
            if pall < kmin: kmin = pall; kk = nst
            if kk < 0 or kr <= kmin: break
            if kk == nst:
                frac = qleft
                for k in range(nst): sdone[k] = True
            else:
                frac = qleft if st_f[kk] < 0 else min(qleft, st_f[kk] * q)
                sdone[kk] = True
            if frac > 0:
                o = X * frac / (Y + frac); out = o * (1.0 - FEE)
                X -= o; Y += frac; cash += out * RATE; qleft -= frac; nsell += 1; exit_key = kmin
            if kk == nst: pall = BIG
            alld = True
            for k in range(nst):
                if not sdone[k]: alld = False
            if qleft <= q * 1e-6 or alld or kk == nst:
                done = True; break
        if done: break
        # apply row r
        if not resdelta:
            if buy[r]:
                dX = sol[r] / RATE / (1.0 + FEE)
                if dX > 0:
                    lam = fb
                    if ko and s[r] == sa: lam = fb * (1.0 - pko)
                    Xn = X + lam * dX; Y = Y * X / Xn; X = Xn
            else:
                dY = base_[r]
                if dY > 0:
                    Yn = Y + dY; X = X * Y / Yn; Y = Yn
        else:
            if buy[r]:
                dX = qres[r] - qres[r - 1]
                if dX > 0:
                    lam = fb
                    if ko and s[r] == sa: lam = fb * (1.0 - pko)
                    Xn = X + lam * dX; Y = Y * X / Xn; X = Xn
            else:
                dY = bres[r] - bres[r - 1]
                if dY > 0:
                    Yn = Y + dY; X = X * Y / Yn; Y = Yn
        p = X / Y
        lagk = kr + LAGX
        if (lagk >> 12) != s[r]: lagk = (s[r] << 12) + 4095
        for k in range(nst):
            if (not sdone[k]) and st_x[k] < 1e8 and p >= pe * (1.0 + st_x[k]) and lagk < pend[k]: pend[k] = lagk
        if sl > 0 and p <= pe * (1.0 - sl) and lagk < pall: pall = lagk
        if buy[r] and sol[r] >= 0.01: last_buy = s[r]
        if stall > 0 and s[r] - last_buy >= stall and lagk < pall: pall = lagk
        r += 1
    if not done and qleft > q * 1e-6:
        o = X * qleft / (Y + qleft); cash += o * (1.0 - FEE) * RATE; nsell += 1; exit_key = key[hi - 1] if hi > a + 1 else exit_key
    return cash - size, nsell, exit_key

@nb.njit(cache=True)
def entry_row(key, buy, sol, lo, hi, trig, tkey):
    a = locate(key, lo, hi, tkey)
    if a < trig: a = trig
    c = 0
    for r in range(trig + 1, a + 1):
        if buy[r] and sol[r] >= 0.01: c += 1
    return a, c

@nb.njit(cache=True)
def fillp(c):
    return 1.0 if c == 0 else 0.78 if c == 1 else 0.29 if c <= 3 else 0.15

NR = 5; NSZ = 2; NMD = 3   # rows S10 S30 S60 L40 L70 ; sizes 0.5 1.0 ; modes plain, fol(0.8+ko), plain-resdelta

@nb.njit(cache=True, parallel=True)
def label_all(ev, tk, st, en, key, s, i, buy, sol, qres, bres, base_, LP, sizes, nst, st_f, st_x, st_d, sl, stall):
    """H1-type (or any step policy) replay for every event: V[e,row,size,mode] = sum_w w*fill*(net - tx costs); FL[e,row] = sum_w w*fill ; EX[e,row] = exit slot offset (plain, first point)"""
    ne = len(ev)
    V = np.zeros((ne, NR, NSZ, NMD), np.float32); FL = np.zeros((ne, NR), np.float32); C = np.zeros((ne, NR, NSZ), np.float32)
    for e in nb.prange(ne):
        r = ev[e]; t = tk[e]; lo = st[t]; hi = en[t]
        ib = i[r]; band = 0
        if ib >= 700: band = 3
        elif ib >= 400: band = 2
        elif ib >= 200: band = 1
        for row in range(NR):
            npt = 5 if row >= 3 else 1
            for pt in range(npt):
                if row == 0: lag = 0; pos = 10
                elif row == 1: lag = 0; pos = 30
                elif row == 2: lag = 0; pos = 60
                elif row == 3: lag = LP[0, band, pt, 0]; pos = LP[0, band, pt, 1]
                else: lag = LP[1, band, pt, 0]; pos = LP[1, band, pt, 1]
                w = 0.2 if row >= 3 else 1.0
                if lag == 0: tkey = (s[r] << 12) + min(np.int64(ib) + pos, 4095); sa = s[r]
                else: tkey = ((s[r] + lag) << 12) + min(pos, 4095); sa = s[r] + lag
                a, c = entry_row(key, buy, sol, lo, hi, r, tkey)
                fp = fillp(c)
                FL[e, row] += w * fp
                for z in range(NSZ):
                    ns0 = 1
                    for md in range(NMD):
                        fb = 1.0 if md != 1 else 0.8
                        net, ns, xk = sim(key, s, buy, sol, qres, bres, base_, lo, hi, a, sa, sizes[z], fb, md == 1, md == 2, nst, st_f, st_x, st_d, sl, stall, True)
                        V[e, row, z, md] += w * fp * (net - BUY_TX - ns * SELL_TX)
                        if md == 0: ns0 = ns
                    C[e, row, z] += w * fp * (BUY_TX + ns0 * SELL_TX)
    return V, FL, C

@nb.njit(cache=True)
def smart(ev, tk, st, s, buy, good, wmean_row):
    ne = len(ev); G = np.zeros((ne, 10), np.float32)
    for e in range(ne):
        r = ev[e]; a0 = st[tk[e]]; sr = s[r]
        q = r; cnt = 0
        n4 = 0.0; n16 = 0.0; n64 = 0.0; mx = -1.0; nbad = 0.0
        while q >= a0 and cnt < 6000:
            d = sr - s[q]
            if d >= 64: break
            if buy[q] and good[q] > 0:
                if d < 4: n4 += 1
                if d < 16:
                    n16 += 1
                    if wmean_row[q] > mx: mx = wmean_row[q]
                n64 += 1
            if buy[q] and good[q] < 0 and d < 16: nbad += 1
            q -= 1; cnt += 1
        G[e, 0] = n4; G[e, 1] = n16; G[e, 2] = n64; G[e, 3] = mx; G[e, 4] = nbad
    return G

NPS = 3
@nb.njit(cache=True, parallel=True)
def label_presend(dec, tk, st, en, key, s, buy, sol, price, qres, bres, base_, poss, sizes, lim, nst, st_f, st_x, st_d, sl, stall):
    """pre-send arm: decision after the last row `dec` of slot u; our buy lands in slot u+1 after the rows with idx <= pos (pos in poss), only if entry price <= price[dec]*(1+lim).
    V[e,p,size,mode] net of tx costs (fill-weighted DV8), FL fill prob (0 if guard rejects), C tx cost"""
    ne = len(dec)
    V = np.zeros((ne, NPS, NSZ, 2), np.float32); FL = np.zeros((ne, NPS), np.float32); C = np.zeros((ne, NPS, NSZ), np.float32)
    for e in nb.prange(ne):
        r = dec[e]; t = tk[e]; lo = st[t]; hi = en[t]
        for p in range(NPS):
            tkey = ((s[r] + 1) << 12) + poss[p]
            a, c = entry_row(key, buy, sol, lo, hi, r, tkey)
            if price[a] > price[r] * (1.0 + lim): continue
            if qres[a] / 1e9 > 83.0: continue
            fp = fillp(c)
            FL[e, p] = fp
            for z in range(NSZ):
                ns0 = 1
                for md in range(2):
                    fb = 1.0 if md == 0 else 0.8
                    net, ns, xk = sim(key, s, buy, sol, qres, bres, base_, lo, hi, a, s[r] + 1, sizes[z], fb, md == 1, False, nst, st_f, st_x, st_d, sl, stall, True)
                    V[e, p, z, md] = fp * (net - BUY_TX - ns * SELL_TX)
                    if md == 0: ns0 = ns
                C[e, p, z] = fp * (BUY_TX + ns0 * SELL_TX)
    return V, FL, C

@nb.njit(cache=True)
def fwd_maxv(ev, tk, en, s, qres, h):
    """max vSOL (qres/1e9) over rows of the token with slot in (s_r, s_r+h] (LABEL/diagnostic only)"""
    out = np.zeros(len(ev), np.float32)
    for e in range(len(ev)):
        r = ev[e]; t = tk[e]; q = r + 1; mx = qres[r] / 1e9
        while q < en[t] and s[q] <= s[r] + h:
            if qres[q] / 1e9 > mx: mx = qres[q] / 1e9
            q += 1
        out[e] = mx
    return out
