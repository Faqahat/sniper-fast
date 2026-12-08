"""ref_sch.py: THE STUDY'S FROZEN SCH RULE on one compact tape day (replay_oos.py's funnel, its exact code paths: xhold.run_k crossings,
evalsch.arm_state gates, the frozen thresholds, one window per mint W = 12), WITHOUT the window model / journals. Read-only on the study.
  ref_sch.py RUN TAPE_DIR --cut SLOT --ledger-exclude R1[,R2] --out FILE [--blocklist on|off] [--fix-crossmint]
Ledger = the study's xhold_sol days (hist, exactly replay_oos), minus the excluded runs. Output JSONL, one row per crossing after the cut whose
wallet passes the ledger rule: names (base58 from the tape's keys.bin), cross slot / idx, a, e, stats, the gate values and the verdict
(skip reason | 'armed' | 'dedupe'). --fix-crossmint: the buyers count without the other-mint rows (the engine's definition) as a second field."""
import sys, os, json, argparse, collections, numpy as np, numba as nb
ST = '/home/it/sniper-studies/sniper-newarm-1207/'
sys.path.insert(0, ST + 'src')
from common import DAYS, load_day, mayhem_mints, h64            # noqa: E402  (the study's own helpers, read-only)
from scan import weird_mints                                     # noqa: E402
from xhold import run_k                                          # noqa: E402
A58 = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
def b58(b):
    n = int.from_bytes(b, 'big'); s = ''
    while n: n, r = divmod(n, 58); s = A58[r] + s
    return '1' * (len(b) - len(b.lstrip(b'\0'))) + s


@nb.njit(cache=True)
def arm_state(S, user, buy, tok, ubal, qr, br, amt, venue, t0, hi, u, a, isbot, lo):
    """evalsch.arm_state, verbatim (+ nb2: the buyers count of rows of THIS mint only, rows >= lo)"""
    last = t0; bal = ubal[t0] + tok[t0]
    for k in range(t0, hi):
        if S[k] > a - 1: break
        last = k
        if user[k] == u: bal = ubal[k] + tok[k] if buy[k] else ubal[k] - tok[k]
    b5 = 0.0; b20 = 0.0; nb_ = 0; ns = 0; nb2 = 0
    for k in range(last, t0 - 300 if t0 > 300 else 0, -1):
        if k < 0 or S[k] < a - 21: break
        if venue[k] != 0: continue
        if buy[k]:
            b20 += amt[k]
            if S[k] >= a - 6: b5 += amt[k]
            dup = False
            for k2 in range(k + 1, last + 1):
                if buy[k2] and user[k2] == user[k]: dup = True; break
            if not dup:
                nb_ += 1
                if k >= lo: nb2 += 1
        elif tok[k] >= 1e7 and user[k] != u: ns += 1
    bots = np.zeros(64, np.uint64); nbt = 0
    for k in range(last, lo - 1, -1):
        if S[k] < a - 101: break
        if isbot[k]:
            f = False
            for q in range(nbt):
                if bots[q] == user[k]: f = True; break
            if not f and nbt < 64: bots[nbt] = user[k]; nbt += 1
    return last, bal, b5, b20, nb_, ns, nbt, nb2


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('run'); ap.add_argument('tape'); ap.add_argument('--cut', type=int, default=0); ap.add_argument('--ledger-exclude', default='')
    ap.add_argument('--out', required=True); ap.add_argument('--blocklist', default='off')
    a_ = ap.parse_args()
    R = a_.run; excl = set(x for x in a_.ledger_exclude.split(',') if x) | {R}
    hist = collections.defaultdict(list)
    for r, p in DAYS:
        if r in excl: continue
        z = np.load(ST + f'data/xhold_sol/{r}.npz')
        for u, v in zip(z['user'], z['F'][:, 7]): hist[int(u)].append(float(v))
    def stats(u):
        h = hist.get(u)
        if not h: return None
        h = np.array(h); v = h[h >= 0]
        return (len(h), *(np.percentile(v, [25, 50, 75]) if len(v) else (0.0, 0.0, 0.0)), float((h < 0).mean()))
    BOTS = np.array(sorted(h64(w) for w in json.load(open('/home/it/sniper-studies/sniper-dx1opt-1203/in/botdepth_wallets_r83.json'))), np.uint64)
    BLW = set(int(x) for x in np.load(ST + 'data/blocklist_wallets.npy')) if a_.blocklist == 'on' else set()
    BLM = set(int(x) for x in np.load(ST + 'data/blocklist_mints.npy')) if a_.blocklist == 'on' else set()
    d = load_day(a_.tape)
    S = d['s'].astype(np.int64)
    um, ust = np.unique(d['mint'], return_index=True); uen = np.append(ust[1:], len(S))
    def mint_range(m):
        k = np.searchsorted(um, np.uint64(m))
        if k >= len(um) or um[k] != np.uint64(m): return None
        return int(ust[k]), int(uen[k])
    skip = np.isin(d['mint'], mayhem_mints(R)) | weird_mints(d['mint'], d['venue'], d['qr'].astype(np.float64), d['br'].astype(np.float64))
    oi, ou, of = run_k(d['mint'], d['user'], S, d['i'].astype(np.int64), d['buy'], d['venue'], d['amt'], d['tok'], d['qr'].astype(np.float64), d['br'].astype(np.float64),
                       d['age'], d['iscr'], d['ubal'], d['ufs'].astype(np.int64), skip)
    SMAX = int(S.max())
    isbot = np.isin(d['user'], BOTS)
    keys = np.fromfile(a_.tape + '/keys.bin', dtype=np.uint8).reshape(-1, 32); kh = keys[:, :8].copy().view('<u8').ravel()
    korder = np.argsort(kh); khs = kh[korder]
    def name(h):
        j = np.searchsorted(khs, np.uint64(h))
        if j < len(korder) and khs[j] == np.uint64(h): return b58(keys[korder[j]].tobytes())
        return f'{h:016x}'
    rows = []; cnt = collections.Counter()
    for j in range(len(oi)):
        cs = int(oi[j, 0])
        if cs <= a_.cut: continue
        cnt['crossings'] += 1
        u = int(ou[j, 1]); m = int(ou[j, 0]); t = int(oi[j, 3])
        st = stats(u)
        if st is None: continue
        n, q25, q50, q75, fnever = st
        if not (n >= 2 and q50 >= 2 and (q75 - q25) <= 20 and fnever < 0.3): continue
        cnt['ledger pass'] += 1
        a = cs + max(1, int(round(q25)) - 2); en = cs + int(round(q75)) + 2
        x = dict(mint=name(m), wallet=name(u), cs=cs, ci=int(oi[j, 1]), status=int(oi[j, 2]), a=a, e=en, n=n, q25=float(q25), q50=float(q50), q75=float(q75), never=fnever,
                 d50=float(of[j, 7]), pct=float(of[j, 0]), tail=en + 25 > SMAX)
        if en <= a: x['v'] = 'empty'; rows.append(x); continue
        rg = mint_range(m)
        last, bal, b5, b20, nbv, nsv, nbt, nb2 = arm_state(S, d['user'], d['buy'], d['tok'], d['ubal'], d['qr'], d['br'], d['amt'], d['venue'], t, rg[1], np.uint64(u), a, isbot, rg[0])
        cbal = float(d['ubal'][t] + d['tok'][t]); vs = float(d['qr'][last])
        x.update(bal=float(bal), cbal=cbal, vs=vs, bots=int(nbt), buyers=int(nbv), buyers_mint=int(nb2))
        if bal < 0.5 * cbal or bal < 1e7: v = 'sch_bag'
        elif vs < 40 or vs >= 100: v = 'sch_curve'
        elif nbt < 3: v = 'sch_bots'
        elif nbv < 3: v = 'sch_buyers'
        elif u in BLW or m in BLM: v = 'sch_blocklist'
        else: v = 'armed'
        x['v'] = v; cnt[v] += 1
        rows.append(x)
    # one window per mint (W = 12), in (mint, a) order, over the armed ones (replay_oos)
    armed = sorted([x for x in rows if x['v'] == 'armed'], key=lambda x: (h64(x['mint']) if len(x['mint']) > 20 else 0, x['a']))
    lm_ = None; la = -10**9
    for x in armed:
        if x['mint'] == lm_ and x['a'] <= la + 12: x['v'] = 'sch_dedupe'; cnt['dedupe'] += 1; continue
        lm_ = x['mint']; la = x['a']
    with open(a_.out, 'w') as f:
        for x in rows: f.write(json.dumps(x) + '\n')
    print(R, 'cut', a_.cut, 'SMAX', SMAX, dict(cnt), 'kept', sum(1 for x in rows if x['v'] == 'armed'), flush=True)


if __name__ == '__main__':
    main()
