"""parity3.py: the ENGINE's MH3 code (snipe_engine --mh2-only-replay ... {"mh3": "log"}, one jsonl per tape run) against the STUDY's
MH3-O tables (~/sniper-studies/sniper-mh3-1207/data/c3_<tag>_main.npz, read-only) for the design "MH3-O at test size 0.02":
trigger O35, band gates, one position per token (the chain on grid point n50), limit P02, exit (1.0, None, None, 12), one copy at
CU 1k (fill 55,100 / no fill 5,100 lamports), landing = probe_1k. Per run tag and per PKT day: passes, chained would-fires, the
probe-weighted expectation (fills, PAPER net, CAL), the match on (mint, slot, block index) and every mismatch's class.
Usage: parity3.py OUT.txt tag=engine.jsonl[:files] ...   (memory: one tag at a time)"""
import sys, json, pickle, datetime, collections
import numpy as np
MY = '/home/it/sniper-studies/sniper-mh3-1207/data/'
MT = '/home/it/sniper-studies/sniper-mayhemtoday-1206/data/'
PROBE_1K = np.array([0.014388489208633094, 0.039568345323741004, 0.17086330935251798, 0.1366906474820144, 0.10431654676258993, 0.09172661870503597,
                     0.025179856115107913, 0.12949640287769784, 0.09892086330935251, 0.10071942446043165, 0.05575539568345324, 0.03237410071942446])
A, B, KF = 0.5493088218766978, 1.1271873205049798, 0.7715541425098186
FC, NC = 55_100e-9, 5_100e-9
W95 = (1796496282, 1796573286); W96 = (1796577780, 1796602779)
def day(bt): return datetime.datetime.utcfromtimestamp(int(bt) + 5 * 3600).strftime('%m-%d')
def keys_path(tag): return (MY if tag in ('r1205tail', 'r1206') else MT) + tag + '_keys.pkl'

def study(tag):
    z = np.load(MY + 'c3_%s_main.npz' % tag)
    mk = pickle.load(open(keys_path(tag), 'rb'))['mk']
    rules = list(z['RULES']); ri = rules.index('(1.0, None, None, 12)')
    sizes = [str(s) for s in z['SIZES']]; zi = sizes.index('0.02')
    grid = list(z['GRID']); rep = grid.index('n50')
    typ, d1 = z['typ'], z['drop1']
    v1, rtv, age, agn = z['v1'], z['rtv1'], z['age'], z['agn']
    trig = (typ == 1) & (d1 >= 0.35)
    gate = (rtv >= 0.30) & (age >= 60) & (agn >= 10) & (v1 >= 0.25) & (v1 < 2.4)
    sel = np.flatnonzero(trig & gate)
    s = z['s']; m = z['m']; i = z['i']; bt = z['bt']
    hold = z['HOLD'][ri, zi, rep, :].astype(np.int64) + 1
    # the chain (ev3lib.chain): per token, take a trigger only when its slot is after the previous taken one's slot + hold
    o = sel[np.lexsort((s[sel], m[sel]))]
    keep = []; last = None; free = -1
    for q in o:
        if m[q] != last: last = m[q]; free = -1
        if s[q] > free: keep.append(q); free = s[q] + hold[q]
    keep = np.array(sorted(keep), dtype=np.int64)
    fl = (z['BR_POST'][:, keep] <= 1.02)
    p = z['PNL'][0, ri, zi][:, keep].astype(np.float64)
    w = PROBE_1K[:, None]
    f = (w * fl).sum(0); g = (w * fl * p).sum(0)
    net = g - f * FC - (1 - f) * NC
    cal = A * np.maximum(g, 0) + B * np.minimum(g, 0) - KF * f * FC - (1 - KF * f) * NC
    rows = {}
    for q in sel: rows[(mk[m[q]], int(s[q]), int(i[q]))] = dict(bt=int(bt[q]), kept=False, drop=float(d1[q]), v1=float(v1[q]))
    for j, q in enumerate(keep):
        r = rows[(mk[m[q]], int(s[q]), int(i[q]))]; r.update(kept=True, f=float(f[j]), g=float(g[j]), net=float(net[j]), cal=float(cal[j]))
    # all O35 triggers of the table (the study's candidate set is pre-filtered: v 0.15..5, rtv >= 0.28, age >= 30, agn >= 8)
    o35 = int(trig.sum())
    smin, smax = int(s.min()), int(s.max())
    mints = set(mk[x] for x in np.unique(m))
    del z
    return rows, o35, (smin, smax), mints

def engine(path, srange=None):
    T = {}; P = {}; n_trig = 0
    for l in open(path):
        if '"mh3_trigger"' in l:
            r = json.loads(l)
            if srange and not (srange[0] <= r['slot'] <= srange[1]): continue
            n_trig += 1
            if r['pass']: T[(r['mint'], r['slot'], r['idx'])] = dict(bt=r['t'] // 1_000_000_000, would=r['would_fire'], why=r['why'], drop=r['drop1'], v1=r['v_after'], age=r['age'], agn=r['agn'], id=r['id'])
        elif '"mh3_paper"' in l:
            r = json.loads(l)
            P[r['id']] = r
    for k, t in T.items():
        p = P.get(t['id'])
        if p: t.update(f=p['exp']['f'], g=p['exp']['curve'], net=p['exp']['net'], cal=p['exp']['cal'])
    return T, n_trig

def main():
    out = open(sys.argv[1], 'w')
    def o(*a):
        s = ' '.join(str(x) for x in a); print(s, flush=True); out.write(s + '\n')
    o('MH3 PARITY: the engine (snipe_engine --mh2-only-replay, {"mh3": "log"}: mh3::decide_o + the engine arm + mh3::Paper) vs the study (c3_<tag>_main.npz, design "MH3-O at test size 0.02")')
    o('match key (mint, slot, block index); PAPER / CAL = the probe-weighted expectation (probe_1k), SOL; engine paper on would-fires, study on its chained picks')
    byday_s = collections.defaultdict(lambda: np.zeros(6)); byday_e = collections.defaultdict(lambda: np.zeros(6))
    win_s = {k: np.zeros(4) for k in ('W95', 'W96')}; win_e = {k: np.zeros(4) for k in ('W95', 'W96')}
    for arg in sys.argv[2:]:
        tag, path = arg.split('=', 1)
        tags = tag.split('+')
        S = {}; o35 = 0; rng = [10**12, 0]; mints = set()
        for tg in tags:
            r, n, (a, b), mm = study(tg)
            S.update(r); o35 += n; rng = [min(rng[0], a), max(rng[1], b)]; mints |= mm
        E, n_trig = engine(path, rng)
        sk, ek = set(S), set(E)
        both = sk & ek
        o('\n== %s (tape run file %s; slots %d..%d)' % (tag, path.split('/')[-1], rng[0], rng[1]))
        o('  engine triggers (drop >= 35%%, any pool) %d | study O35 candidates (pre-filtered) %d' % (n_trig, o35))
        o('  PASS (O35 + band gates): study %d engine %d both %d -> match %.2f%% of the union' % (len(sk), len(ek), len(both), 100 * len(both) / max(len(sk | ek), 1)))
        so = sk - ek; eo = ek - sk
        cls = collections.Counter()
        for k in eo: cls['engine only: mint not in the study\'s table (launched before this run)' if k[0] not in mints else 'engine only: in the study\'s table, not passing there'] += 1
        for k in so: cls['study only'] += 1
        for c, n in cls.most_common(): o('    %-70s %d' % (c, n))
        # the gate values on the common passes
        if both:
            dd = max(abs(S[k]['drop'] - E[k]['drop']) for k in both); dv = max(abs(S[k]['v1'] - E[k]['v1']) / S[k]['v1'] for k in both)
            o('  on the common passes: drop1 max |diff| %.2e, v_after max rel diff %.2e' % (dd, dv))
        sw = {k for k in sk if S[k]['kept']}; ew = {k for k in ek if E[k]['would']}
        bw = sw & ew
        o('  CHAINED would-fires: study %d engine %d both %d -> match %.2f%%' % (len(sw), len(ew), len(bw), 100 * len(bw) / max(len(sw | ew), 1)))
        ws = collections.Counter(E[k]['why'] for k in (sw - ew) if k in E)
        if ws: o('    study picks the engine did not fire, the engine\'s why: %s' % dict(ws))
        miss_paper = sum(1 for k in ew if 'f' not in E[k])
        def sums(D, keys):
            a = np.zeros(4)
            for k in keys:
                if 'f' in D[k]: a += [D[k]['f'], D[k]['net'], D[k]['cal'], KF * D[k]['f']]
            return a
        a_s, a_e, a_b_s, a_b_e = sums(S, sw), sums(E, ew), sums(S, bw), sums(E, bw)
        o('  expectation      fills    PAPER net   CAL net  (SOL; all picks)  | on the common picks: fills  PAPER  CAL')
        o('    study  %10.1f %+11.3f %+9.3f                      | %10.1f %+8.3f %+8.3f' % (a_s[0], a_s[1], a_s[2], a_b_s[0], a_b_s[1], a_b_s[2]))
        o('    engine %10.1f %+11.3f %+9.3f                      | %10.1f %+8.3f %+8.3f%s' % (a_e[0], a_e[1], a_e[2], a_b_e[0], a_b_e[1], a_b_e[2], '' if not miss_paper else '  (%d would-fires without a paper record)' % miss_paper))
        if bw:
            df = np.array([E[k]['f'] - S[k]['f'] for k in bw if 'f' in E[k]]); dn = np.array([E[k]['net'] - S[k]['net'] for k in bw if 'f' in E[k]])
            o('    per common pick: fill-probability diff mean %+.4f |abs| p50 %.4f p90 %.4f; PAPER net diff mean %+.3e |abs| p90 %.3e SOL' % (df.mean(), np.median(np.abs(df)), np.percentile(np.abs(df), 90), dn.mean(), np.percentile(np.abs(dn), 90)))
        for D, keys, acc, w in ((S, sw, byday_s, win_s), (E, ew, byday_e, win_e)):
            for k in keys:
                x = D[k]
                if 'f' not in x: continue
                acc[day(x['bt'])] += [1, x['f'], x['net'], x['cal'], KF * x['f'], 0]
                for wn, (t0, t1) in (('W95', W95), ('W96', W96)):
                    if t0 <= x['bt'] < t1: w[wn] += [x['f'], x['net'], x['cal'], 1]
    o('\n== PER PKT DAY (sums over the runs above; a day split across two runs counts both parts)')
    o('  day     study: fires   fills   PAPER     CAL    CAL/fill mSOL | engine: fires   fills   PAPER     CAL    CAL/fill mSOL')
    for d in sorted(set(byday_s) | set(byday_e)):
        s, e = byday_s[d], byday_e[d]
        o('  %s %12.0f %7.1f %+8.3f %+8.3f %+8.3f        | %12.0f %7.1f %+8.3f %+8.3f %+8.3f' % (d, s[0], s[1], s[2], s[3], 1e3 * s[3] / max(s[4], 1e-9), e[0], e[1], e[2], e[3], 1e3 * e[3] / max(e[4], 1e-9)))
    o('\n== THE FRANKFURT WINDOWS (run 95 log 12-05 11:44 PM .. 12-06 9:08 PM PKT; run 96 log after stage 1 12-06 10:23 PM .. 12-07 5:19 AM)')
    for wn in ('W95', 'W96'):
        s, e = win_s[wn], win_e[wn]
        o('  %s  study: fires %d fills %.1f PAPER %+.3f CAL %+.3f | engine: fires %d fills %.1f PAPER %+.3f CAL %+.3f' % (wn, s[3], s[0], s[1], s[2], e[3], e[0], e[1], e[2]))
    out.close()

if __name__ == '__main__':
    main()
