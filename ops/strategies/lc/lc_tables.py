#!/usr/bin/env python3
"""lc_tables.py: the LEADCOPY (LC1, dip71) tables builder. Read-only on the recorder tapes; no RPC.

THE TABLES FILE (the engine's "lc_tables", default /root/dip/lc_tables.json; atomic write OUT.new + rename):
  {"leaders": [wallet, ...], "precursors": {wallet: {"n", "hits", "prec", "value"}}, "built": UTC, "days": [run, ...], "rule": {...},
   "leaders_source": "...", "leaders_evidence": {...}, "rows_sha256": "...", "version": "lc_tables v1"}

THE PRECURSORS (the study's learn(), ~/sniper-studies/sniper-3qwx-1208/src/r1_arm.py, copied verbatim in `learn` below) over EVERY cached
  day from 25 Nov 2026 (the study's first training day; expanding window, as its walk-forward):
  per day (one closed recorder run): FB = the first buy of every (mint, wallet) on a SOL-quoted curve (vsol > 0, < 500 SOL, vtok > 0; the
  study's dayarr.Day.first_buys) and L4 = every wallet's first buy >= 1.4 SOL at token age 2..900 slots on a non-Mayhem launch of the run
  with >= 5 trades, back-run P&L of a 1 SOL buy 27 tx behind it sold 25 slots later (the study's l4_leaders.py + sim.backrun).
  precursor = >= PN (5) first buys, >= PP (15 %) of them followed by a LEADER's L4 event within W (20) slots, value (the sum of those events'
  P&L - first buys x W x 12 tries x 10,500 lamports) > 0; the copier family's wallets (W3) never.

THE LEADERS: the wallets 3qWXsJYX's own on-chain check waits for. The collector tape does NOT record a transaction's account list (only
  signers, mints, programs, events, token balances, SOL deltas: /data/tapes/collect/collect.py), so the check's accounts cannot be read from
  it. The list comes from LEADERS_FILE (lc_leaders.json: the six read on chain from 3qWX's tries on 8 Dec 2026, the study's rpc_checkaccts.py)
  and the tape gives a DAILY CHECK of it from 3qWX's own outcomes (the study's s12 signature, MEASURED per day): per wallet, the family's
  FILLS right after its buy (same slot, earlier index) vs the family's 412 FAILURES right after its buy. A leader shows fills > 0; a wallet
  with fills but not in the list is a candidate (the list may have changed: read it again on chain). The evidence is written to the file's
  "leaders_evidence" and to the acceptance line; the list itself changes only through LEADERS_FILE.

USAGE
  lc_tables.py day RUN [--collect DIR] [--work DIR]      one closed run -> WORK/day/RUN/{fb.parquet, l4.parquet, lead.json}
  lc_tables.py build --out FILE [--work DIR] [--leaders FILE] [--runs R1,R2,..]
  lc_tables.py auto --out FILE [...]                      every CLOSED run from FIRST_RUN not cached yet -> day; then build (the daily refresh)
  lc_tables.py check-study RUN                           the cached RUN's FB / L4 vs the study's (builder parity)
The last line of build / auto is "LC TABLES OK: ..." (the refresh script's acceptance) or "LC TABLES FAILED: ..." (the old file stays).
"""
import sys, os, json, time, argparse, hashlib, subprocess, shutil, datetime, glob, collections
import numpy as np
import pandas as pd

HERE = os.path.dirname(os.path.abspath(__file__))
COLLECT = '/data/tapes/collect'
WORK = '/home/it/sniper-studies/sniper-dip71-build/data/lc_work'
FIRST_RUN = 'run_20261125_0015'
STUDY = '/home/it/sniper-studies/sniper-3qwx-1208/'
# the study's rule (r2_walk defaults + chain7: FIXLEAD, W 20, PN 5, PP 0.15, EXK k27_t25)
W, PN, PP, EXK = 20, 5, 0.15, 'k27_t25'
BILL_SLOT = 12 * 10500 / 1e9
# the copier family's wallets the study's learner excludes (r1_arm.W3)
W3 = {'3qWXsJYX4VgmQ5GiQbc3EM3U9w5ar5hn3Y8z6oN9MoS1', '23BBDUJd25VthyEk6W2xAuikzexzixKXBHQmc3TyzrJk', '2AQ28gGQGThEGaKyFQhvrkq8EFiZkgCBbHj1C3KYYnKY'}
# 3qWX's two program builds (the family's check): their tries' outcomes are the leader evidence
FAMP = ['En9SFybcgHZMyi4CDAtaJLRizDEJL8v5YyTKmc9RThEK', '6zfaLUqVwd5nrnKeMpVEw4ifhHVwWRYWnXRycAMN3rNS']
FEE = 0.0125
MIN_PREC = 20          # acceptance: a table with fewer precursors is refused (the study learned 65..133)
EVID_DAYS = 3          # the leader check reads the newest N days
A58 = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
TD = np.dtype([('s', '<u4'), ('i', '<u4'), ('bt', '<u4'), ('mint', '<u8'), ('user', '<u8'), ('payer', '<u8'), ('sol', '<u8'), ('tok', '<u8'), ('x', '<u8'),
               ('y', '<u8'), ('qa', '<u8'), ('fee', '<u4'), ('cup', '<u4'), ('tip', '<u4'), ('sdp', '<i8'), ('j', 'u1'), ('buy', 'u1'), ('venue', 'u1'), ('flags', 'u1')])


def log(*a): print(*a, file=sys.stderr, flush=True)


def b58enc(b):
    n = int.from_bytes(b, 'big'); r = []
    while n:
        n, k = divmod(n, 58); r.append(A58[k])
    return '1' * (len(b) - len(b.lstrip(b'\0'))) + ''.join(reversed(r))


# ------------------------------------------------------------------------------------------------ runs
def run_closed(collect, r, min_idle_s=900):
    """a recorder run is closed: status.json has an end_slot and its newest txs chunk and launches.jsonl are >= 15 min old (sch_ledger.py's)"""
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


def launches(collect, r):
    """the run's launches: mint -> (create slot, Mayhem) (the study's dayload.launches for ONE run, as chain7's per-run L4)"""
    L = {}
    for l in open(f'{collect}/{r}/launches.jsonl', 'rb'):
        try: x = json.loads(l)
        except Exception: continue
        if x.get('mint'): L[x['mint']] = (x.get('slot'), 'InitializeMayhemState' in (x.get('ixn') or []))
    return L


# ------------------------------------------------------------------------------------------------ the study's back-run (sim.py)
class Mint:
    def __init__(self, s, i, k, vs, vt):
        self.key = s.astype(np.int64) * 100000 + i.astype(np.int64) * 10 + k.astype(np.int64)
        self.vs = vs.astype(np.float64) / 1e9; self.vt = vt.astype(np.float64) / 1e6

    def state_before(self, s, i):
        p = np.searchsorted(self.key, int(s) * 100000 + int(i) * 10) - 1
        if p < 0: return 30.0, 1073000000.0
        return self.vs[p], self.vt[p]

    def state_end_of_slot(self, s):
        p = np.searchsorted(self.key, (int(s) + 1) * 100000) - 1
        if p < 0: return 30.0, 1073000000.0
        return self.vs[p], self.vt[p]


def backrun(M, s, i, k, spend, timer, cost=0.0015):
    fs, fi = s, i + k
    vs, vt = M.state_before(fs, fi)
    sol_in = spend / (1 + FEE)
    tok = vt - vs * vt / (vs + sol_in)
    vse, vte = M.state_end_of_slot(fs + timer)
    kc = vse * vte; vs2 = vse + sol_in; vt2 = kc / vs2
    return (vs2 - vs2 * vt2 / (vt2 + tok)) * (1 - FEE) - spend - cost


# ------------------------------------------------------------------------------------------------ one day
def extract(collect, r, tdir):
    os.makedirs(tdir, exist_ok=True)
    rc = subprocess.run([f'{HERE}/extract2', f'{collect}/{r}', tdir], stdout=open(f'{tdir}/extract.log', 'w'), stderr=subprocess.STDOUT).returncode
    if rc != 0: raise RuntimeError(f'extract2 {r} rc {rc} (see {tdir}/extract.log)')
    keys = np.fromfile(f'{tdir}/keys.bin', dtype=np.uint8).reshape(-1, 32)
    kh = keys[:, :8].copy().view('<u8').ravel()
    T = np.fromfile(f'{tdir}/trades.bin', dtype=TD)
    return T, kh, keys


def fam_lines(collect, r, out):
    """the family's txs of the run (its two programs; failed tries and fills): gzip -dc | grep -F, two chunks at a time"""
    pats = f'{out}.pat'
    open(pats, 'w').write('\n'.join(FAMP) + '\n')
    files = sorted(glob.glob(f'{collect}/{r}/txs/txs_*.jsonl.gz'))
    with open(out, 'wb') as fo:
        p = subprocess.Popen(['xargs', '-P', '2', '-I{}', 'sh', '-c', f'gzip -dc {{}} 2>/dev/null | grep -F -f {pats}'], stdin=subprocess.PIPE, stdout=fo)
        p.communicate(('\n'.join(files) + '\n').encode())
    os.remove(pats)


def day(r, collect, work, evidence=True, keep=False):
    t0 = time.time()
    od = f'{work}/day/{r}'
    os.makedirs(od, exist_ok=True)
    tdir = f'{work}/tmp_{r}'
    T, kh, keys = extract(collect, r, tdir)
    ko = np.argsort(kh, kind='stable'); khs = kh[ko]
    name = {}
    def names_of(hs):
        u = np.unique(hs)
        u = u[~np.isin(u, np.fromiter(name.keys(), dtype=np.uint64, count=len(name)))] if name else u
        j = np.searchsorted(khs, u)
        for h, q in zip(u.tolist(), j.tolist()): name[h] = b58enc(keys[ko[q]].tobytes())
    def nm(h):
        x = name.get(int(h))
        if x is None: names_of(np.array([h], dtype=np.uint64)); x = name[int(h)]
        return x
    # the study's SOL-curve trades: venue 0, vsol > 0, < 500 SOL, vtok > 0; one row per (s, i, event)
    C = T[(T['venue'] == 0) & (T['x'] > 0) & (T['x'] < 500_000_000_000) & (T['y'] > 0)]
    o = np.lexsort((C['j'], C['i'], C['s'], C['mint']))
    C = C[o]
    key = C['s'].astype(np.int64) * 100000 + C['i'].astype(np.int64) * 16 + C['j'].astype(np.int64)
    _, first = np.unique(key, return_index=True)
    keepm = np.zeros(len(C), bool); keepm[first] = True
    C = C[keepm]
    # FB: the first buy of every (mint, user)
    b = np.flatnonzero(C['buy'] == 1)
    pair = np.stack([C['mint'][b], C['user'][b]], axis=1)
    _, fi = np.unique(pair, axis=0, return_index=True)
    fbj = b[np.sort(fi)]
    names_of(np.concatenate([C['mint'][fbj], C['user'][fbj]]))
    FB = pd.DataFrame({'mint': [nm(h) for h in C['mint'][fbj]], 'user': [nm(h) for h in C['user'][fbj]], 's': C['s'][fbj].astype(np.int64)})
    FB.to_parquet(f'{od}/fb.parquet')
    # L4: every wallet's first buy >= 1.4 SOL at age 2..900 on a non-Mayhem launch of this run with >= 5 trades (the family's own trades kept)
    L0 = launches(collect, r)
    rows = []
    chg = np.flatnonzero(np.diff(C['mint'])) + 1
    st = np.concatenate([[0], chg]); en = np.concatenate([chg, [len(C)]])
    for a, z in zip(st, en):
        if z - a < 5: continue
        m = nm(C['mint'][a])
        ls = L0.get(m)
        if ls is None or ls[0] is None or ls[1]: continue
        g = C[a:z]
        age = g['s'].astype(np.int64) - int(ls[0])
        cand = np.flatnonzero((g['buy'] == 1) & (g['sol'] >= 1_400_000_000) & (age <= 900) & (age >= 2))
        if not len(cand): continue
        M = None; seen = set()
        for j in cand:
            u = nm(g['user'][j])
            if u in seen or u in W3: continue
            seen.add(u)
            if M is None: M = Mint(g['s'], g['i'], g['j'], g['x'], g['y'])
            s_, i_ = int(g['s'][j]), int(g['i'][j])
            row = dict(run=r, mint=m, user=u, s=s_, i=i_, lsol=g['sol'][j] / 1e9, lv=g['x'][j] / 1e9, age=s_ - int(ls[0]), mayhem=False)
            for kk in (9, 27):
                for tn, tm in (('t10', 10), ('t25', 25)):
                    row['k%d_%s' % (kk, tn)] = backrun(M, s_, i_, kk, 1.0, tm)
            rows.append(row)
    L4 = pd.DataFrame(rows)
    L4.to_parquet(f'{od}/l4.parquet')
    # the leader evidence: the family's outcomes vs the buyers just before them (same slot, earlier index), MEASURED
    lead = {'run': r, 'fills': 0, 'fails': 0, 'wallets': {}}
    if evidence:
        fl = f'{tdir}/fam.jsonl'
        fam_lines(collect, r, fl)
        ev = collections.defaultdict(list); fam = set()
        for l in open(fl, 'rb'):
            try: x = json.loads(l)
            except Exception: continue
            ms = x.get('mints') or []
            if not ms or not isinstance(x.get('s'), int) or not isinstance(x.get('i'), int) or not isinstance(ms[0], str) or not any(p in (x.get('progs') or []) for p in FAMP): continue
            e = x.get('err'); sg = (x.get('signers') or [''])[0]
            if e is None: ev[ms[0]].append((x['s'], x['i'], 1)); fam.add(sg); lead['fills'] += 1
            elif '"Custom": 412}' in json.dumps(e): ev[ms[0]].append((x['s'], x['i'], 0)); lead['fails'] += 1
        A = T[(T['venue'] == 0) & (T['buy'] == 1)]
        evm = {}
        for m in ev:
            # mint name -> hash (the first 8 bytes, little endian: extract2's id)
            n = 0
            for c in m:
                if c not in A58: n = -1; break
                n = n * 58 + A58.index(c)
            if not (0 <= n < 2 ** 256): continue
            evm[int.from_bytes(n.to_bytes(32, 'big')[:8], 'little')] = m
        A = A[np.isin(A['mint'], np.array(list(evm), dtype=np.uint64))]
        fi_c = collections.Counter(); fa_c = collections.Counter()
        o = np.lexsort((A['i'], A['s'], A['mint']))
        A = A[o]
        chg = np.flatnonzero(np.diff(A['mint'])) + 1
        for a, z in zip(np.concatenate([[0], chg]), np.concatenate([chg, [len(A)]])):
            if z <= a: continue
            m = evm[int(A['mint'][a])]
            S = A['s'][a:z].astype(np.int64); I = A['i'][a:z].astype(np.int64); U = A['user'][a:z]
            for s, i, ok in ev[m]:
                lo, hi = int(np.searchsorted(S, int(s))), int(np.searchsorted(S, int(s), side='right'))
                us = {nm(int(U[q])) for q in range(lo, hi) if int(I[q]) < int(i)}
                for u in us - fam: (fi_c if ok else fa_c)[u] += 1
        lead['wallets'] = {u: [fi_c[u], fa_c[u]] for u in set(fi_c) | set(fa_c) if fi_c[u] > 0 or fa_c[u] >= 20}
    json.dump(lead, open(f'{od}/lead.json', 'w'))
    open(f'{od}/DONE', 'w').write(json.dumps({'trades': int(len(T)), 'sol_rows': int(len(C)), 'fb': int(len(FB)), 'l4': int(len(L4)), 'secs': round(time.time() - t0, 1)}) + '\n')
    if not keep: shutil.rmtree(tdir, ignore_errors=True)
    log(f'{r}: trades {len(T)} sol rows {len(C)} first buys {len(FB)} L4 {len(L4)} family fills {lead["fills"]} fails {lead["fails"]} ({time.time() - t0:.0f} s)')


# ------------------------------------------------------------------------------------------------ the study's learner (r1_arm.learn, FIXLEAD)
def learn(train, leaders, W=W, PN=PN, PP=PP, EXK=EXK):
    hits, tot, val = {}, {}, {}
    for t in train:
        fb = t['FB']; le = t['L4']
        vc = fb.user.value_counts()
        for u, n in vc[vc > 0].items():
            tot[u] = tot.get(u, 0) + int(n)
        if not len(le): continue
        le = le[le.user.isin(leaders)]
        if not len(le): continue
        lm = {m: g_[['s', EXK]].values for m, g_ in le.sort_values('s').groupby('mint', observed=True)}
        fbl = fb[fb.mint.isin(lm.keys())]
        for m, u, s in zip(fbl.mint.values, fbl.user.values, fbl.s.values):
            arr = lm[m]
            k = (arr[:, 0] > s) & (arr[:, 0] <= s + W)
            if k.any():
                hits[u] = hits.get(u, 0) + 1
                val[u] = val.get(u, 0.0) + float(arr[k][0, 1])
    P = {}
    for u, h in hits.items():
        n = tot.get(u, 0)
        if n < PN or u in W3: continue
        prec = h / n
        v = val[u] - n * W * BILL_SLOT
        if prec >= PP and v > 0: P[u] = (n, h, prec, v)
    return P


def load_day(work, r):
    od = f'{work}/day/{r}'
    FB = pd.read_parquet(f'{od}/fb.parquet'); L4 = pd.read_parquet(f'{od}/l4.parquet')
    if len(L4): L4 = L4[(L4.age >= 2) & ~L4.mayhem]
    return dict(FB=FB, L4=L4, lead=json.load(open(f'{od}/lead.json')))


def is_pk(s):
    try:
        n = 0
        for c in s: n = n * 58 + A58.index(c)
        return 0 < n < 2 ** 256
    except ValueError:
        return False


def build(work, out, leaders_file, runs=None):
    lf = json.load(open(leaders_file))
    leaders = lf['leaders'] if isinstance(lf, dict) else lf
    if not (1 <= len(leaders) <= 8) or len(set(leaders)) != len(leaders) or not all(is_pk(x) for x in leaders):
        raise SystemExit(f'LC TABLES FAILED: {leaders_file}: 1..8 distinct wallets wanted, got {leaders}')
    days = sorted(runs or [d for d in os.listdir(f'{work}/day') if os.path.exists(f'{work}/day/{d}/DONE')])
    days = [d for d in days if d >= FIRST_RUN]
    if not days: raise SystemExit('LC TABLES FAILED: no cached day')
    train = [load_day(work, d) for d in days]
    P = learn(train, set(leaders))
    if len(P) < MIN_PREC: raise SystemExit(f'LC TABLES FAILED: {len(P)} precursors < {MIN_PREC}')
    # the leader check over the newest EVID_DAYS days (MEASURED: the family's fills / 412 failures right after each wallet's buy)
    ev = collections.defaultdict(lambda: [0, 0]); fills = fails = 0
    for t in train[-EVID_DAYS:]:
        fills += t['lead']['fills']; fails += t['lead']['fails']
        for u, (a, b) in t['lead']['wallets'].items(): ev[u][0] += a; ev[u][1] += b
    lev = {u: {'fills_after': ev[u][0], 'fails_after': ev[u][1]} for u in leaders}
    cands = sorted(((v[0], v[1], u) for u, v in ev.items() if u not in leaders and v[0] >= 3 and v[0] >= v[1]), reverse=True)[:10]
    silent = [u for u in leaders if ev[u][0] == 0]
    evid = {'days': days[-EVID_DAYS:], 'family_fills': fills, 'family_fails_412': fails, 'leaders': lev,
            'candidates': [{'wallet': u, 'fills_after': a, 'fails_after': b} for a, b, u in cands], 'leaders_without_fills': silent,
            'note': 'MEASURED on the tape: the family fills / 412 failures right after a wallet\'s buy (same slot, earlier index). The list changes only through the leaders file (read on chain)'}
    rows = {u: {'n': int(n), 'hits': int(h), 'prec': float(p), 'value': float(v)} for u, (n, h, p, v) in sorted(P.items())}
    sha = hashlib.sha256(json.dumps({'leaders': leaders, 'precursors': rows}, sort_keys=True).encode()).hexdigest()
    doc = {'version': 'lc_tables v1', 'built': datetime.datetime.now(datetime.timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ'), 'days': days, 'leaders': leaders,
           'precursors': rows, 'rule': {'W': W, 'PN': PN, 'PP': PP, 'EXK': EXK, 'bill_slot_sol': BILL_SLOT, 'exclude': sorted(W3)},
           'leaders_source': lf.get('source', leaders_file) if isinstance(lf, dict) else leaders_file, 'leaders_evidence': evid, 'rows_sha256': sha}
    # the engine's own checks (src/lc.rs Tables::from_json) before the write
    assert all(is_pk(u) for u in rows) and all(1 <= r['n'] and r['hits'] <= r['n'] and 0 <= r['prec'] <= 1 for r in rows.values())
    tmp = out + '.new'
    with open(tmp, 'w') as f: json.dump(doc, f, indent=1, sort_keys=True)
    json.load(open(tmp))
    os.replace(tmp, out)
    warn = (f' | LEADER CHECK: {len(cands)} candidate(s) with fills after their buys not in the list ({", ".join(c["wallet"][:8] for c in evid["candidates"][:3])})' if cands else '') + \
           (f' | {len(silent)} listed leader(s) without a fill after their buys in {len(evid["days"])} days ({", ".join(u[:8] for u in silent)})' if silent else '')
    print(f'LC TABLES OK: {len(leaders)} leaders, {len(rows)} precursors, {len(days)} days ({days[0]} .. {days[-1]}), sha {sha[:12]} -> {out}{warn}')


def check_study(work, r):
    """the cached day vs the study's own tables of the same run (FB from its Day, L4 from data/l4_*)"""
    sys.path.insert(0, STUDY + 'src')
    from dayarr import Day
    me = load_day(work, r)
    d = Day(r)
    sf = d.first_buys(); sf['mint'] = sf.mint.astype(str); sf['user'] = sf.user.astype(str)
    a = set(zip(me['FB'].mint, me['FB'].user, me['FB'].s)); b = set(zip(sf.mint, sf.user, sf.s.astype(np.int64)))
    print(r, 'FB builder', len(a), 'study', len(b), 'both', len(a & b))
    p = STUDY + f'data/l4_tt_{r}.parquet'
    if not os.path.exists(p): p = STUDY + f'data/l4_x1_{r}.parquet'
    sl = pd.read_parquet(p); sl = sl[(sl.age >= 2) & ~sl.mayhem]
    ml = me['L4']
    ka = {(m, u, s): v for m, u, s, v in zip(ml.mint, ml.user, ml.s, ml[EXK])}; kb = {(m, u, s): v for m, u, s, v in zip(sl.mint, sl.user, sl.s, sl[EXK])}
    both = set(ka) & set(kb)
    eq = sum(1 for k in both if abs(ka[k] - kb[k]) < 1e-9)
    print(r, 'L4 builder', len(ka), 'study', len(kb), 'both', len(both), 'pnl equal (1e-9)', eq)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('cmd', choices=['day', 'build', 'auto', 'check-study'])
    ap.add_argument('run', nargs='?')
    ap.add_argument('--collect', default=COLLECT); ap.add_argument('--work', default=WORK); ap.add_argument('--out')
    ap.add_argument('--leaders', default=f'{HERE}/lc_leaders.json'); ap.add_argument('--runs'); ap.add_argument('--max-new', type=int, default=3)
    ap.add_argument('--keep', action='store_true'); ap.add_argument('--no-evidence', action='store_true')
    a = ap.parse_args()
    if a.cmd == 'day':
        if not run_closed(a.collect, a.run): log(f'{a.run}: not closed (status.json end_slot / idle 15 min): refused'); sys.exit(2)
        day(a.run, a.collect, a.work, not a.no_evidence, a.keep); return
    if a.cmd == 'check-study': check_study(a.work, a.run); return
    if not a.out: ap.error('--out')
    try:
        if a.cmd == 'auto':
            new = [r for r in all_runs(a.collect) if not os.path.exists(f'{a.work}/day/{r}/DONE') and run_closed(a.collect, r)][:a.max_new]
            for r in new: day(r, a.collect, a.work, not a.no_evidence, a.keep)
        build(a.work, a.out, a.leaders, a.runs.split(',') if a.runs else None)
    except SystemExit:
        raise
    except Exception as e:
        print(f'LC TABLES FAILED: {type(e).__name__}: {e}'); sys.exit(1)


if __name__ == '__main__':
    main()
