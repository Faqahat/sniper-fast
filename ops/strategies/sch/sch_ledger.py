"""sch_ledger.py: the SCH ("scheduled dumper") ledger builder (dip69). Read-only on the recorder tapes.

THE LEDGER (the study's exact logic: ~/sniper-studies/sniper-newarm-1207/src/xhold.py run_k + evalsch.py / replay_oos.py stats):
  per closed collector run (one "day"): the compact tape (extract2 + the study's prep: prep_day.py = moneymap prep_b.py), Mayhem launches
  and non-constant-product curves dropped, then every wallet's FIRST crossing of 3% of supply on each token (balance before < 3e7 whole
  tokens <= balance after, net-trade balances inside the run, any role) with d50 = the slots from the crossing to its first sell of >= 50%
  of its bag then (forward search on the same token inside the run, <= ~3000 slots; -1 = never).
  per wallet over every cached day: n = crossings, q25 / q50 / q75 = numpy percentiles (linear) of the d50 values >= 0, never = share of -1.
  PUBLISHED: wallets with n >= N_MIN, q50 >= Q50_MIN, q75 - q25 <= IQR_MAX, never < NEVER_MAX (default 2 / 2 / 20 / 0.3 = the frozen rule).

FILE (atomic write: OUT.new + rename): {"<wallet base58>": [n, q25, q50, q75, never], ..., "_meta": {...}}. Keys starting with "_" are
  not wallets (the engine skips them). _meta: version, built (UTC), days (runs used), rule (publish thresholds), counts, sha of the rows.

USAGE
  sch_ledger.py day RUN [--collect DIR] [--work DIR]   one closed run -> WORK/xhold/RUN.npz (+ RUN.keys.json: hash -> base58 of its wallets)
  sch_ledger.py build --out FILE [--work DIR] [--runs R1,R2,..] [--exclude R] [--n-min 2 --q50-min 2 --iqr-max 20 --never-max 0.3]
  sch_ledger.py auto --out FILE [...]                  every CLOSED run not cached yet -> day; then build (the daily refresh)
  sch_ledger.py seed-study [--study DIR]               import the study's own xhold_sol days (verification only; tagged "study")
  sch_ledger.py compare RUN                             the cached RUN vs the study's xhold_sol/RUN.npz (builder parity)
The last line of build / auto is "SCH LEDGER OK: ..." (the refresh script's acceptance) or "SCH LEDGER FAILED: ..." (old file kept).
"""
import sys, os, json, time, argparse, hashlib, subprocess, shutil, datetime
import numpy as np
import numba as nb

HERE = os.path.dirname(os.path.abspath(__file__))
COLLECT = '/data/tapes/collect'
WORK = '/home/it/sniper-studies/sniper-dip69-build/data/ledger_work'
STUDY = '/home/it/sniper-studies/sniper-newarm-1207/'
# the study's first ledger day (14 Nov 2026): earlier recorder runs exist only as smoke tests
FIRST_RUN = 'run_20261114_1805'
A58 = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
TD = np.dtype([('s', '<u4'), ('i', '<u4'), ('bt', '<u4'), ('mint', '<u8'), ('user', '<u8'), ('payer', '<u8'), ('sol', '<u8'), ('tok', '<u8'), ('x', '<u8'),
               ('y', '<u8'), ('qa', '<u8'), ('fee', '<u4'), ('cup', '<u4'), ('tip', '<u4'), ('sdp', '<i8'), ('j', 'u1'), ('buy', 'u1'), ('venue', 'u1'),
               ('flags', 'u1')])


def h64(a):
    n = 0
    for c in a: n = n * 58 + A58.index(c)
    return int.from_bytes(n.to_bytes(32, 'big')[:8], 'little')


def b58(b):
    n = int.from_bytes(b, 'big'); s = ''
    while n: n, r = divmod(n, 58); s = A58[r] + s
    return '1' * (len(b) - len(b.lstrip(b'\0'))) + s


def log(*a): print(*a, file=sys.stderr, flush=True)


# ------------------------------------------------------------------------------------------------ the compact tape (study prep, unchanged)
def launches(collect, r):
    m = []; s = []; c = []; u = []
    for l in open(f'{collect}/{r}/launches.jsonl'):
        try: d = json.loads(l)
        except Exception: continue
        m.append(h64(d['mint'])); s.append(d['slot']); c.append(h64(d['creator'] or d['user'])); u.append(h64(d['user']))
    m = np.array(m, '<u8'); o = np.argsort(m)
    return m[o], np.array(s, 'i8')[o], np.array(c, '<u8')[o], np.array(u, '<u8')[o]


def mayhem_mints(collect, r):
    mh = set()
    for l in open(f'{collect}/{r}/launches.jsonl'):
        try: x = json.loads(l)
        except Exception: continue
        if 'InitializeMayhemState' in (x.get('ixn') or []): mh.add(h64(x['mint']))
    return np.array(sorted(mh), np.uint64)


@nb.njit(cache=True)
def ustate_k(m, u, s, tok, buy):
    """prep_day.ustate_k without the cash columns (xhold uses ubal / ufs only): balance before the row, the wallet's first slot"""
    n = len(m); bal = np.zeros(n, np.float32); fs = np.zeros(n, np.int32)
    b = 0.0; f = 0
    for k in range(n):
        if k == 0 or m[k] != m[k - 1] or u[k] != u[k - 1]:
            b = 0.0; f = s[k]
        bal[k] = b; fs[k] = f
        if buy[k]: b += tok[k]
        else: b -= tok[k]
    return bal, fs


def prep(collect, r, trades_bin):
    """the study's prep_day.run (= moneymap prep_b.py) on trades.bin -> the columns xhold needs (in memory)"""
    T = np.fromfile(trades_bin, dtype=TD)
    ok = ((T['venue'] == 0) & (T['flags'] & 1 == 0) & (T['x'] > 0)) | ((T['venue'] == 1) & (T['flags'] & 2 > 0) & (T['x'] > 0) & (T['y'] > 0))
    T = T[ok]
    fake = (T['venue'] == 0) & (T['buy'] == 1) & (T['sol'] > 20e9) & ((T['x'].astype(np.int64) - T['sol'].astype(np.int64)) < 35e9)
    fm = np.unique(T['mint'][fake]); T = T[~np.isin(T['mint'], fm)]
    o = np.lexsort((T['j'], T['i'], T['s'], T['mint'])); T = T[o]; del o
    d = {}
    d['mint'] = T['mint'].copy(); d['user'] = T['user'].copy()
    d['s'] = T['s'].astype(np.int32); d['i'] = T['i'].astype(np.int32)
    buy = T['buy'].astype(np.bool_); venue = T['venue'].copy()
    d['buy'] = buy; d['venue'] = venue
    x = T['x'] / 1e9; y = T['y'] / 1e6; tok = T['tok'] / 1e6; raw = T['qa'] / 1e9; sol = T['sol'] / 1e9
    qr = np.where(venue == 1, np.where(buy, x + raw, np.maximum(x - raw, 1e-9)), x)
    br = np.where(venue == 1, np.where(buy, np.maximum(y - tok, 1.0), y + tok), y)
    amt = np.where(venue == 1, raw, sol)
    d['qr'] = qr.astype(np.float32); d['br'] = br.astype(np.float32); d['amt'] = amt.astype(np.float32); d['tok'] = tok.astype(np.float32)
    del x, y, raw, qr, br, sol, amt
    tok64 = tok   # the study's ustate_k takes the float64 tokens (the saved column is float32)
    mint = d['mint']; user = d['user']; s = T['s'].astype(np.int64); i = T['i'].astype(np.int64)
    del T
    lm, ls, lc, lu = launches(collect, r)
    k = np.searchsorted(lm, mint); k[k >= len(lm)] = 0; hit = lm[k] == mint
    d['age'] = np.where(hit, s - ls[k], -1).astype(np.float32); d['iscr'] = hit & ((user == lc[k]) | (user == lu[k]))
    del k, hit
    ou = np.lexsort((i, s, user, mint))
    bal, fs = ustate_k(mint[ou], user[ou], s[ou], tok64[ou], buy[ou])
    del tok64
    ubal = np.empty(len(mint), np.float32); ufs = np.empty(len(mint), np.int32)
    ubal[ou] = bal; ufs[ou] = fs
    d['ubal'] = ubal; d['ufs'] = ufs
    return d


def weird_mints(mint, venue, qr, br):
    """scan.weird_mints (study), unchanged logic: a > 0.5% jump in qr*br between consecutive curve rows marks the whole mint"""
    return _weird(mint, venue, qr, br)


@nb.njit(cache=True)
def _weird(mint, venue, qr, br):
    n = len(mint); bad = np.zeros(n, np.bool_)
    st = 0; flag = False
    for k in range(n + 1):
        if k == n or (k > 0 and mint[k] != mint[k - 1]):
            if flag:
                for t in range(st, k): bad[t] = True
            if k == n: break
            st = k; flag = False
        if k > st and venue[k] == 0 and venue[k - 1] == 0:
            a = qr[k] * br[k]; b = qr[k - 1] * br[k - 1]
            if abs(a / b - 1.0) > 0.005: flag = True
    return bad


# ------------------------------------------------------------------------------------------------ xhold.run_k (study), verbatim logic
@nb.njit(cache=True)
def run_k(mint, user, S, I, buy, venue, amt, tok, qr, br, age, iscr, ubal, ufs, skip):
    n = len(mint); MAXE = 400000
    oi = np.zeros((MAXE, 4), np.int64); ou = np.zeros((MAXE, 2), np.uint64); of = np.zeros((MAXE, 12), np.float32)
    ne = 0
    seen = np.zeros(4096, np.uint64)
    k = 0
    while k < n:
        e = k
        while e < n and mint[e] == mint[k]: e += 1
        if skip[k] or age[k] < 0:
            k = e; continue
        ls = S[k] - int(age[k]); nseen = 0; prevp = 0.0
        for t in range(k, e):
            if venue[t] != 0: continue
            p = qr[t] / br[t]
            if not buy[t]:
                prevp = p; continue
            b1 = ubal[t] + tok[t]
            if ubal[t] < 3e7 and b1 >= 3e7:
                u = user[t]; first = True
                for q in range(nseen):
                    if seen[q] == u: first = False; break
                if not first:
                    prevp = p; continue
                if nseen < 4096: seen[nseen] = u; nseen += 1
                if ne >= MAXE: break
                status = 3 if iscr[t] else (2 if ufs[t] == ls else 0)
                d1 = -1; f1 = 0.0; dr1 = 0.0; d50 = -1; bal = b1; pp = p; nb5 = 0
                for t2 in range(t + 1, e):
                    if venue[t2] != 0: continue
                    p2 = qr[t2] / br[t2]
                    if user[t2] == u:
                        if buy[t2]: bal += tok[t2]
                        else:
                            if d1 < 0:
                                d1 = S[t2] - S[t]; f1 = tok[t2] / max(bal, 1.0); dr1 = p2 / pp - 1.0
                            if tok[t2] >= 0.5 * bal and d50 < 0:
                                d50 = S[t2] - S[t]
                            bal -= tok[t2]
                    if S[t2] - S[t] <= 5 and buy[t2] and user[t2] != u: nb5 += 1
                    pp = p2
                    if d50 >= 0 and d1 >= 0: break
                    if S[t2] - S[t] > 3000: break
                oi[ne, 0] = S[t]; oi[ne, 1] = I[t]; oi[ne, 2] = status; oi[ne, 3] = t
                ou[ne, 0] = mint[t]; ou[ne, 1] = u
                f = of[ne]
                f[0] = b1 / 1e7; f[1] = qr[t]; f[2] = age[t]; f[3] = amt[t]; f[4] = d1; f[5] = f1; f[6] = dr1; f[7] = d50; f[8] = nb5; f[9] = qr[t] - 30.0
                ne += 1
            prevp = p
        k = e
    return oi[:ne], ou[:ne], of[:ne]


def crossings_of(d, mh):
    skip = np.isin(d['mint'], mh) | weird_mints(d['mint'], d['venue'], d['qr'].astype(np.float64), d['br'].astype(np.float64))
    return run_k(d['mint'], d['user'], d['s'].astype(np.int64), d['i'].astype(np.int64), d['buy'], d['venue'], d['amt'], d['tok'],
                 d['qr'].astype(np.float64), d['br'].astype(np.float64), d['age'], d['iscr'], d['ubal'], d['ufs'].astype(np.int64), skip)


# ------------------------------------------------------------------------------------------------ runs
def run_closed(collect, r, min_idle_s=900):
    """a recorder run is closed: status.json has an end_slot (the window ended) and its newest txs chunk is >= min_idle_s old (the "final" /
    enrichment phases keep rewriting status.json / final.jsonl / enrich.jsonl for hours; the ledger reads only txs and launches.jsonl)"""
    try:
        st = json.load(open(f'{collect}/{r}/status.json'))
        if st.get('end_slot') is None: return False
        d = f'{collect}/{r}/txs'
        newest = max((os.path.getmtime(f'{d}/{f}') for f in os.listdir(d)), default=0)
        return newest > 0 and time.time() - newest >= min_idle_s and time.time() - os.path.getmtime(f'{collect}/{r}/launches.jsonl') >= min_idle_s
    except Exception:
        return False


def all_runs(collect):
    return sorted(x for x in os.listdir(collect) if x.startswith('run_') and os.path.isdir(f'{collect}/{x}') and x >= FIRST_RUN)


def day(r, collect, work, keep_tape=False):
    """one closed run -> work/xhold/<r>.npz + <r>.keys.json"""
    t0 = time.time()
    os.makedirs(f'{work}/xhold', exist_ok=True)
    out = f'{work}/xhold/{r}.npz'
    tdir = f'{work}/tape/{r}'
    os.makedirs(tdir, exist_ok=True)
    tb = f'{tdir}/trades.bin'
    if not os.path.exists(f'{tdir}/EXT_DONE'):
        rc = subprocess.run([f'{HERE}/extract2', f'{collect}/{r}', tdir], stdout=open(f'{tdir}/extract.log', 'w'), stderr=subprocess.STDOUT).returncode
        if rc != 0: raise RuntimeError(f'extract2 {r} rc {rc} (see {tdir}/extract.log)')
        open(f'{tdir}/EXT_DONE', 'w').write(open(f'{tdir}/extract.log').read())
    t1 = time.time()
    d = prep(collect, r, tb)
    mh = mayhem_mints(collect, r)
    oi, ou, of = crossings_of(d, mh)
    t2 = time.time()
    # the crossing wallets' names (hash -> base58) from extract2's keys.bin
    keys = np.fromfile(f'{tdir}/keys.bin', dtype=np.uint8).reshape(-1, 32)
    kh = keys[:, :8].copy().view('<u8').ravel()
    want = np.unique(ou[:, 1])
    korder = np.argsort(kh); khs = kh[korder]
    j = np.searchsorted(khs, want); j[j >= len(khs)] = 0
    ok = khs[j] == want
    names = {str(int(h)): b58(keys[korder[q]].tobytes()) for h, q, g in zip(want, j, ok) if g}
    tmp = out + '.tmp.npz'
    np.savez(tmp, s=oi[:, 0], i=oi[:, 1], status=oi[:, 2], row=oi[:, 3], mint=ou[:, 0], user=ou[:, 1], F=of)
    json.dump({'run': r, 'names': names, 'n_cross': int(len(oi)), 'n_rows': int(len(d['s'])), 'src': 'raw', 'built': time.time(),
               'secs': {'extract': round(t1 - t0, 1), 'prep_xhold': round(t2 - t1, 1)}}, open(out[:-4] + '.keys.json.tmp', 'w'))
    os.replace(out[:-4] + '.keys.json.tmp', out[:-4] + '.keys.json')
    os.replace(tmp, out)
    missing = int((~ok).sum())
    if not keep_tape:
        for f in os.listdir(tdir):
            if f not in ('EXT_DONE', 'extract.log'): os.remove(f'{tdir}/{f}')
    log(f'{r}: rows {len(d["s"])} crossings {len(oi)} wallets {len(want)} (names missing {missing}) extract {t1-t0:.0f}s prep+xhold {t2-t1:.0f}s')
    return out


def seed_study(work, study):
    """the study's own xhold_sol days into the cache (src 'study'), names from each day's compact-tape keys.bin (verification aid)"""
    sys.path.insert(0, study + 'src')
    os.makedirs(f'{work}/xhold', exist_ok=True)
    from common import DAYS   # noqa: the study's own day list (paths of its compact tapes)
    for r, path in DAYS:
        z = np.load(f'{study}data/xhold_sol/{r}.npz')
        keys = np.fromfile(f'{path}/keys.bin', dtype=np.uint8).reshape(-1, 32)
        kh = keys[:, :8].copy().view('<u8').ravel(); korder = np.argsort(kh); khs = kh[korder]
        want = np.unique(z['user']); j = np.searchsorted(khs, want); j[j >= len(khs)] = 0; ok = khs[j] == want
        names = {str(int(h)): b58(keys[korder[q]].tobytes()) for h, q, g in zip(want, j, ok) if g}
        dst = f'{work}/xhold_study/{r}.npz'
        os.makedirs(f'{work}/xhold_study', exist_ok=True)
        shutil.copyfile(f'{study}data/xhold_sol/{r}.npz', dst)
        json.dump({'run': r, 'names': names, 'n_cross': int(len(z['user'])), 'src': 'study', 'path': path}, open(dst[:-4] + '.keys.json', 'w'))
        log(f'{r}: study crossings {len(z["user"])} wallets {len(want)} names missing {int((~ok).sum())}')


def compare(r, work, study):
    a = np.load(f'{work}/xhold/{r}.npz'); b = np.load(f'{study}data/xhold_sol/{r}.npz')
    ka = set(zip(a['mint'].tolist(), a['user'].tolist(), a['s'].tolist(), a['F'][:, 7].tolist()))
    kb = set(zip(b['mint'].tolist(), b['user'].tolist(), b['s'].tolist(), b['F'][:, 7].tolist()))
    print(f'{r}: builder {len(ka)} study {len(kb)} same {len(ka & kb)} builder-only {len(ka - kb)} study-only {len(kb - ka)}')
    return len(ka ^ kb) == 0


# ------------------------------------------------------------------------------------------------ the ledger
def stats_of(hist):
    """evalsch / replay_oos stats(u): (n, q25, q50, q75, never)"""
    h = np.array(hist); v = h[h >= 0]
    q = np.percentile(v, [25, 50, 75]) if len(v) else (0.0, 0.0, 0.0)
    return (len(h), float(q[0]), float(q[1]), float(q[2]), float((h < 0).mean()))


def passes(st, rule):
    n, q25, q50, q75, nv = st
    return n >= rule['n_min'] and q50 >= rule['q50_min'] and (q75 - q25) <= rule['iqr_max'] and nv < rule['never_max']


def build(work, out, runs, rule, src='xhold'):
    """aggregate the cached days (in run order, as the study) -> the ledger file; returns the acceptance line"""
    hist = {}; names = {}; used = []
    for r in runs:
        p = f'{work}/{src}/{r}.npz'
        z = np.load(p); kj = json.load(open(p[:-4] + '.keys.json'))
        for u, v in zip(z['user'].tolist(), z['F'][:, 7].tolist()):
            hist.setdefault(u, []).append(float(v))
        names.update(kj['names'])
        used.append(r)
    led = {}; nomiss = 0
    for u, h in hist.items():
        st = stats_of(h)
        if not passes(st, rule): continue
        nm = names.get(str(u))
        if nm is None: nomiss += 1; continue
        led[nm] = [st[0], st[1], st[2], st[3], st[4]]
    rows = json.dumps(sorted(led.items()), separators=(',', ':')).encode()
    meta = {'v': 1, 'kind': 'sch_ledger', 'built': datetime.datetime.now(datetime.UTC).strftime('%Y-%m-%dT%H:%M:%SZ'), 'days': used,
            'rule': rule, 'wallets': len(led), 'crossing_wallets': len(hist), 'crossings': int(sum(len(h) for h in hist.values())),
            'names_missing': nomiss, 'rows_sha256': hashlib.sha256(rows).hexdigest(), 'src': src,
            'format': '{wallet: [n crossings, q25, q50, q75 (slots from the first 3% crossing to the first >= 50%-of-bag sell), never share]}'}
    doc = dict(sorted(led.items())); doc['_meta'] = meta
    return led, meta, doc


def validate(led, meta, rule, prev=None):
    """acceptance: plausible size, every row passes the rule, numbers sane; vs the previous file: not < 50% of its wallets"""
    errs = []
    if len(led) < 1000: errs.append(f'only {len(led)} wallets (< 1000)')
    for w, v in led.items():
        if not (isinstance(v, list) and len(v) == 5): errs.append(f'{w}: bad row'); break
        n, q25, q50, q75, nv = v
        if not passes((n, q25, q50, q75, nv), rule) or not (0 <= q25 <= q50 <= q75 <= 100000) or not (0 <= nv < 1): errs.append(f'{w}: row {v} fails'); break
        if len(w) < 32 or len(w) > 44: errs.append(f'{w}: not a wallet'); break
    if prev is not None and len(prev) > 0 and len(led) < 0.5 * len(prev): errs.append(f'{len(led)} wallets < 50% of the previous file ({len(prev)})')
    if len(meta['days']) < 3: errs.append(f'only {len(meta["days"])} days')
    return errs


def write_atomic(doc, out):
    tmp = out + '.new'
    with open(tmp, 'w') as f: json.dump(doc, f, separators=(',', ':'))
    json.load(open(tmp))
    os.replace(tmp, out)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('cmd', choices=['day', 'build', 'auto', 'seed-study', 'compare'])
    ap.add_argument('run', nargs='?')
    ap.add_argument('--collect', default=COLLECT); ap.add_argument('--work', default=WORK); ap.add_argument('--study', default=STUDY)
    ap.add_argument('--out'); ap.add_argument('--runs'); ap.add_argument('--exclude', default='')
    ap.add_argument('--src', default='xhold', help='cache folder: xhold (built from the raw tapes) | xhold_study (the study files)')
    ap.add_argument('--n-min', type=int, default=2); ap.add_argument('--q50-min', type=float, default=2.0)
    ap.add_argument('--iqr-max', type=float, default=20.0); ap.add_argument('--never-max', type=float, default=0.3)
    ap.add_argument('--max-new', type=int, default=3, help='auto: at most this many new runs per pass')
    ap.add_argument('--keep-tape', action='store_true')
    a = ap.parse_args()
    rule = {'n_min': a.n_min, 'q50_min': a.q50_min, 'iqr_max': a.iqr_max, 'never_max': a.never_max}
    if a.cmd == 'day':
        if not run_closed(a.collect, a.run): log(f'{a.run}: not closed (status.json end_slot / idle 15 min): refused'); sys.exit(2)
        day(a.run, a.collect, a.work, a.keep_tape); return
    if a.cmd == 'seed-study': seed_study(a.work, a.study); return
    if a.cmd == 'compare': sys.exit(0 if compare(a.run, a.work, a.study) else 1)
    try:
        excl = set(x for x in a.exclude.split(',') if x)
        if a.cmd == 'auto':
            todo = [r for r in all_runs(a.collect) if r not in excl and run_closed(a.collect, r) and not os.path.exists(f'{a.work}/xhold/{r}.npz')]
            for r in todo[:a.max_new]: day(r, a.collect, a.work, a.keep_tape)
        if a.runs: runs = [r for r in a.runs.split(',') if r]
        else: runs = sorted(f[:-4] for f in os.listdir(f'{a.work}/{a.src}') if f.endswith('.npz') and not f.endswith('.tmp.npz'))
        runs = [r for r in runs if r not in excl]
        led, meta, doc = build(a.work, a.out, runs, rule, a.src)
        prev = None
        if a.out and os.path.exists(a.out):
            try: prev = {k: v for k, v in json.load(open(a.out)).items() if not k.startswith('_')}
            except Exception: prev = None
        errs = validate(led, meta, rule, prev)
        if errs:
            print(f'SCH LEDGER FAILED: {"; ".join(errs[:5])} (old file kept)'); sys.exit(1)
        if a.out: write_atomic(doc, a.out)
        print(f'SCH LEDGER OK: {meta["wallets"]} wallets from {meta["crossings"]} crossings of {meta["crossing_wallets"]} wallets, {len(meta["days"])} days '
              f'({meta["days"][0]} .. {meta["days"][-1]}), rule n>={rule["n_min"]} q50>={rule["q50_min"]} iqr<={rule["iqr_max"]} never<{rule["never_max"]}, '
              f'rows sha {meta["rows_sha256"][:16]} -> {a.out}')
    except Exception as e:
        print(f'SCH LEDGER FAILED: {type(e).__name__}: {e} (old file kept)'); sys.exit(1)


if __name__ == '__main__':
    main()
