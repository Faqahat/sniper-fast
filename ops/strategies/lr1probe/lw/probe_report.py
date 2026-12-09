"""probe_report.py JOURNAL [JOURNAL ...] [--theta 0.010] [--base-fee 505000] [--out FILE.txt] [--no-score]
OFFLINE B of the dip72 Phase-2 landing probe: where OUR reactive buy lands behind the trigger, on the triggers the strategy (LWR3) would take.
 1. reads the engine journal(s): lr1_probe (landing: slot, block index, position after the trigger, leader / client, the dip72 recipe / copies /
    w_score), lr1_trigger (the trigger: mint, slot, tx index, buyer, SOL), lr1_probe_fire (the writes per lane), lr1_decision (near leader)
 2. scores every probed trigger with the FROZEN LWR3 model (m_r30v2, sha256 ea401287...) on the recorder tape of that day, exactly as the
    study (lw_kern features from the token's rows before the trigger; the wallet record of the PREVIOUS days = the walk-forward snapshot after
    the day before; smart-money windows; hour / bundle / create-offset), on rows that run past a recorder run's 20-min tail into the next run's
    tape (the study's own rows stop there; a self-check compares every overlapping event with the study-path scores: must be identical)
 3. LWR3 picks = score >= theta (S30 .010) at age >= 3, one per token per 3 slots (among every selected event of the token, probed or not)
 4. reports per recipe and per leader client (all probes and strategy-picked ones): n, landed share, same-slot share, tx behind p25/p50/p75
    (same slot), share within 10 / 30 / 60 tx (a later slot / not landed = not within), the median with a later slot / not landed counted
    LATE, cost per probe (fee: the record's, else the recipe's fee basis, else --base-fee), and the gates (median <= S30, >= 45% within 10,
    extra cost per fill < 12 mSOL)
Labels: landing / fees MEASURED (journal; base fee MEASURED on r129: 50.5 mSOL / 100 probes); picks MODELLED (frozen model); extra cost per fill
MODELLED (fee basis + tips of a filled buy). Needs the tapes of the probe days extracted: run lw/build_new.py first (it also writes the snapshots).
Run under: systemd-run --user --scope -q -p MemoryMax=4G nice -n 10 python3 probe_report.py ..."""
import sys, os, json, argparse, collections, numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import lwx as X
import lw_kern as K
from ext import extended_events

ap = argparse.ArgumentParser()
ap.add_argument('journals', nargs='+')
ap.add_argument('--theta', type=float, default=0.010)
ap.add_argument('--base-fee', type=int, default=505_000, help='lamports per landed base probe when the record has no fee (r129 MEASURED: 505,000)')
ap.add_argument('--base-tip', type=float, default=None, help='mean tip (lamports) a filled base buy pays (default: the mean landed-variant tip of the base probes)')
ap.add_argument('--gate-pos', type=int, default=30)
ap.add_argument('--gate-within10', type=float, default=0.45)
ap.add_argument('--gate-extra', type=float, default=12e6, help='lamports per fill')
ap.add_argument('--out', default=None)
ap.add_argument('--no-score', action='store_true')
a = ap.parse_args()
lines = []
def P(s=''): print(s, flush=True); lines.append(s)

# ------------------------------------------------------------------ 1. the journal
probes = {}; trig = {}; fire = {}; dec = {}; timing = {}
keys = ('"ev":"lr1_probe"', '"ev":"lr1_trigger"', '"ev":"lr1_probe_fire"', '"ev":"lr1_decision"')
for jp in a.journals:
    with open(jp, 'rb') as f:
        for l in f:
            if b'"ev":"timing"' in l and b'"kind":"lr1_probe"' in l:
                try: j = json.loads(l)
                except Exception: continue
                if j.get('clock2'):
                    # keyed by every signature the buy had (the first-written variant and the one seen landed) and by (mint, trigger slot)
                    for sg in (j.get('buy_sig'), j.get('buy_sig_seen')):
                        if sg: timing[(jp, sg)] = j
                    timing[(jp, j.get('mint'), (j['clock2'] or {}).get('dump_slot'))] = j
                continue
            if b'"ev":"lr1_' not in l: continue
            s = l.decode('utf-8', 'replace')
            if not any(k in s for k in keys): continue
            try: j = json.loads(s)
            except Exception: continue
            ev = j.get('ev'); tag = (jp, j.get('id') if ev != 'lr1_probe_fire' else j.get('lr1_id'))
            if ev == 'lr1_probe': probes[tag] = j
            elif ev == 'lr1_trigger': trig[tag] = j
            elif ev == 'lr1_probe_fire': fire[tag] = j
            elif ev == 'lr1_decision': dec[tag] = j
P('PROBE REPORT  journals: %s' % ', '.join(os.path.basename(x) for x in a.journals))
P('probes %d (lr1_probe records), triggers %d, fires %d' % (len(probes), len(trig), len(fire)))
rows = []
for tag, p in probes.items():
    t = trig.get(tag, {}); fr = fire.get(tag, {}); d = dec.get(tag, {})
    tr = p.get('trigger') or {}
    landed = p.get('result') == 'landed_failed' and p.get('landed') is not None
    sa = p.get('slots_after')
    pos = p.get('pos_after_trigger')
    recipe = p.get('recipe') or fr.get('sp') or 'base'
    fee = p.get('fee')
    if fee is None and landed: fee = p.get('fee_basis') if p.get('fee_basis') is not None else (a.base_fee if recipe == 'base' else None)
    if not landed: fee = 0
    # the tip a FILLED buy of this recipe pays: a profile = every lane's tip in its one tx; base = the landed variant's tip (its record's "tips")
    if p.get('copies') is not None and recipe != 'base':
        tipfill = sum(int(c.get('tip') or 0) for c in p['copies'])
    else:
        tipfill = int(p.get('tips') or 0)
    c2 = (timing.get((tag[0], p.get('sig'))) or timing.get((tag[0], p.get('mint'), (p.get('trigger') or {}).get('slot'))) or {}).get('clock2') or {}
    rows.append(dict(c2=c2, tag=tag, recipe=recipe, client=p.get('client') or '?', leader=p.get('leader'), landed=landed, same=(landed and sa == 0), next=(landed and (sa or 0) > 0),
                     pos=pos if (landed and sa == 0) else None, ms=p.get('ms_after_trigger'), fee=fee, tipfill=tipfill, cu_price=p.get('cu_price'),
                     mint=p.get('mint'), tslot=tr.get('slot', t.get('slot')), tidx=tr.get('idx', t.get('idx')), tj=t.get('j'), user=t.get('user'), tsol=t.get('sol'), near=d.get('near'),
                     wscore=(p.get('mid') or {}).get('w_score'), family=p.get('family', 'create'), t=tr.get('t'), writes=fr.get('writes') or []))
P('probes with a trigger record: %d (family: %s)' % (sum(1 for r in rows if r['user']), dict(collections.Counter(r['family'] for r in rows))))

# ------------------------------------------------------------------ 2. score the probed triggers with the frozen LWR3 model
if not a.no_score:
    runs = X.all_runs()
    starts = np.array([X.run_info(r)[0] for r in runs], np.int64)
    sel = [r for r in rows if r['tslot'] is not None and r['mint']]
    need = collections.defaultdict(list)
    # a token belongs to the run in which it was created: try the run of the trigger slot and the one before it
    for r in sel:
        k = int(np.searchsorted(starts, r['tslot'], side='right') - 1)
        need[k].append(r); need[k - 1].append(r)
    found = {}
    for k in sorted(need):
        if k < 0 or k >= len(runs) or not X.is_new(runs[k]): continue
        run = runs[k]; nxt = runs[k + 1] if k + 1 < len(runs) else None
        if not os.path.exists(X.dpath(run, 'rows')): continue
        E = extended_events(run, nxt)
        # the study-path self check: events also in the run's own event file must score the same
        sc_std = np.load(X.dpath(run, 'sc_r30v2')); Z = np.load(X.dpath(run, 'ev'))
        ks = {(int(a_), int(b_), int(c_), int(d_)): float(v) for a_, b_, c_, d_, v in zip(Z['mint'], Z['s'], Z['i'], Z['j'], sc_std)}
        dif = [abs(ks[(int(a_), int(b_), int(c_), int(d_))] - float(v)) for a_, b_, c_, d_, v in zip(E['mint'], E['s'], E['i'], E['j'], E['sc']) if (int(a_), int(b_), int(c_), int(d_)) in ks]
        P('  %s (+%s rows): %d events scored; self-check vs the study path: %d shared events, max |score diff| %.2e' % (run, nxt, len(E['sc']), len(dif), max(dif) if dif else 0.0))
        # LWR3 picks among every event of the token (score >= theta, age >= 3, one per token per 3 slots)
        o = np.lexsort((E['i'], E['s'], E['tok']))
        selm = (E['sc'][o] >= a.theta) & (E['age'][o] >= 3)
        pk = np.zeros(len(o), bool); pk[o] = X.dedupe(E['tok'][o].astype(np.int64), E['s'][o], selm, 3)
        idx = collections.defaultdict(list)
        for q in range(len(E['s'])): idx[(int(E['mint'][q]), int(E['s'][q]), int(E['i'][q]))].append(q)   # several events of one tx: pick by buyer / j / SOL below
        for r in need[k]:
            if id(r) in found: continue
            mh = X.h64(r['mint'])
            qs = idx.get((mh, int(r['tslot']), int(r['tidx'])))
            if not qs: continue
            uh = X.h64(r['user']) if r['user'] else None
            q = min(qs, key=lambda q: (0 if uh is None or int(E['user'][q]) == uh else 1, 0 if r.get('tj') is None or int(E['j'][q]) == int(r['tj']) else 1, abs(float(E['sol'][q]) - float(r['tsol'] or 0))))
            r.update(scored=True, score=float(E['sc'][q]), pick=bool(pk[q]), sel=bool(E['sc'][q] >= a.theta and E['age'][q] >= 3), age=int(E['age'][q]), w_n=float(E['W'][q, 0]), w_mean=float(E['W'][q, 1]))
            found[id(r)] = True
    nsc = sum(1 for r in rows if r.get('scored'))
    P('scored on the tape: %d of %d probes (the rest: trigger not in the LWR3 universe (token not created in a recorded run / buy < 0.1 / vSOL > 82) or tape not extracted)' % (nsc, len(rows)))
    P('LWR3 picks among the probed triggers (MODELLED, theta %.3f): %d (score >= theta at age >= 3: %d)' % (a.theta, sum(1 for r in rows if r.get('pick')), sum(1 for r in rows if r.get('sel'))))

# ------------------------------------------------------------------ 2b. TOKEN txs ahead (owner 9 Dec ~9:30 PM PKT: "measure the txs from the dump to
# our buy from the token transactions, not from the block"): THIS token's landed trade txs (distinct (slot, index) on the decoded tape: the
# recorder's successful trade events) strictly between the trigger (slot, index) and our probe buy (slot, index), and the same at the
# replay's S10 / S30 / S60 / S93 spots (block index trigger + S in the trigger slot, spilled to the next slot past the block's last tx:
# sniper-validate-mom-1208 v1_lib.build_points; reference ~/sniper-studies/sniper-tokentx-1209/probe_tokentx_s.py). Positions = the
# engine's clock2 (it matches the tape where our failed tx is recorded); a probe without clock2 (not landed / not timed) has no real count.
SPOTS = (10, 30, 60, 93)
def raw_token_txs(rs):
    """the lead's definition (probe_tokentx_s.py): every LANDED tx (err null) of the raw recorder tape that lists the mint, in the slots from
    the trigger's to the buy's + 1. The chunks around the probes (+-200 s) are scanned in parallel with grep -F of the probed mints."""
    import subprocess, tempfile, glob as _g
    need = collections.defaultdict(set); tmin = {}
    for r in rs:
        c = r['c2']
        if not c or not r['mint'] or c.get('dump_slot') is None or c.get('buy_slot') is None: continue
        need[r['mint']].update(range(int(c['dump_slot']), int(c['buy_slot']) + 2))
        if r['t']: tmin.setdefault(r['mint'], []).append(int(r['t']) // 10 ** 9)
    if not need: return {}
    files = sorted((int(os.path.basename(fn)[4:-9]), fn) for run in X.new_runs() for fn in _g.glob(X.TAPE + run + '/txs/txs_*.jsonl.gz'))
    ts = sorted(t for v in tmin.values() for t in v)
    pick = []
    for k, (t0, fn) in enumerate(files):
        t1 = files[k + 1][0] if k + 1 < len(files) else t0 + 400
        lo = np.searchsorted(ts, t0 - 200); hi = np.searchsorted(ts, t1 + 200, side='right')
        if hi > lo: pick.append(fn)
    td = tempfile.mkdtemp(prefix='tokentx_', dir=X.DATA)
    mf = os.path.join(td, 'mints.txt'); open(mf, 'w').write('\n'.join(sorted(need)) + '\n')
    ff = os.path.join(td, 'files.txt'); open(ff, 'w').write('\n'.join(pick) + '\n')
    # one output file per chunk (parallel greps writing one pipe would interleave lines longer than PIPE_BUF)
    subprocess.run("xargs -a %s -P 6 -I{} sh -c 'zcat {} 2>/dev/null | grep -F -f %s > %s/$(basename {}).hit || true'" % (ff, mf, td), shell=True, check=True)
    out = []
    for hf in _g.glob(os.path.join(td, '*.hit')):
        out.extend(open(hf, 'rb').read().splitlines()); os.remove(hf)
    for f_ in (mf, ff): os.remove(f_)
    os.rmdir(td)
    tx = collections.defaultdict(set)
    for ln in out:
        try: j = json.loads(ln)
        except Exception: continue
        if j.get('err') is not None or not isinstance(j.get('s'), int) or not isinstance(j.get('i'), int): continue
        ms = j.get('mints') or []
        ms = [x for x in ms if isinstance(x, str)] + [y for x in ms if isinstance(x, list) for y in x if isinstance(y, str)]
        for m in ms:
            if m in need and j['s'] in need[m]: tx[m].add((int(j['s']), int(j['i'])))
    return tx
def token_tx_counts(rs):
    tx = raw_token_txs(rs)
    # the token's TRADES only (decoded tape: successful trade events), a second view
    want = {X.h64(r['mint']) for r in rs if r['c2'] and r['mint']}
    trd = collections.defaultdict(set)
    if want:
        wa = np.array(sorted(want), np.uint64)
        for run in X.new_runs():
            if not os.path.exists(X.xpath(run)): continue
            Z = np.load(X.xpath(run)); Kk = Z['keys']
            mk = Kk[Z['mint']]; m = np.isin(mk, wa)
            for h, s_, i_ in zip(mk[m], Z['s'][m], Z['i'][m]): trd[int(h)].add((int(s_), int(i_)))
    n = 0
    for r in rs:
        c = r['c2']
        if not c or c.get('dump_slot') is None or c.get('buy_slot') is None: continue
        a = (int(c['dump_slot']), int(c['dump_idx']))
        last = int(c.get('dump_slot_txs') or 0) - 1
        spots = {S: ((a[0], a[1] + S) if (last <= 0 or a[1] + S <= last) else (a[0] + 1, a[1] + S - last)) for S in SPOTS}
        for key, t in (('tok', sorted(tx.get(r['mint'], ()))), ('trd', sorted(trd.get(X.h64(r['mint']), ())))):
            def cnt(b): return sum(1 for x in t if a < x < b)
            r[key + '_real'] = cnt((int(c['buy_slot']), int(c['buy_idx'])))
            for S in SPOTS: r['%s_S%d' % (key, S)] = cnt(spots[S])
        n += 1
    return n
ntok = token_tx_counts(rows)
P('token-tx measure: %d of %d probes have the engine clock2 positions (the rest: not landed / no timing record)' % (ntok, len(rows)))

# ------------------------------------------------------------------ 3. the landing tables
def stats(rs):
    n = len(rs)
    if n == 0: return None
    landed = sum(r['landed'] for r in rs); same = [r for r in rs if r['same'] and r['pos'] is not None]
    pos = np.array([r['pos'] for r in same], float)
    allpos = np.array([r['pos'] if (r['same'] and r['pos'] is not None) else np.inf for r in rs], float)
    q = (lambda x: np.percentile(pos, x)) if len(pos) else (lambda x: np.nan)
    med_all = np.sort(allpos)[(n - 1) // 2]
    fees = [r['fee'] for r in rs if r['fee'] is not None]
    return dict(n=n, landed=landed / n, same=len(same) / n, nxt=sum(r['next'] for r in rs) / n, p25=q(25), p50=q(50), p75=q(75), w10=float((allpos <= 10).mean()),
                w30=float((allpos <= 30).mean()), w60=float((allpos <= 60).mean()), med_all=med_all, fee=np.mean(fees) if fees else np.nan,
                tip=np.mean([r['tipfill'] for r in rs]), ms=np.median([r['ms'] for r in rs if r['ms'] is not None]) if any(r['ms'] is not None for r in rs) else np.nan)
def fmt_med(x): return 'LATE' if not np.isfinite(x) else 'S%d' % x
HDR = '%-26s %5s %7s %6s %6s %17s %6s %6s %6s %9s %9s %8s' % ('', 'n', 'landed', 'same', 'next', 'tx behind p25/50/75', 'w10', 'w30', 'w60', 'med(late)', 'fee mSOL', 'ms p50')
def line(name, s):
    return '%-26s %5d %6.0f%% %5.0f%% %5.0f%% %5s/%5s/%5s %5.0f%% %5.0f%% %5.0f%% %9s %9.3f %8.1f' % (name, s['n'], 100 * s['landed'], 100 * s['same'], 100 * s['nxt'],
        *('%d' % v if np.isfinite(v) else '-' for v in (s['p25'], s['p50'], s['p75'])), 100 * s['w10'], 100 * s['w30'], 100 * s['w60'], fmt_med(s['med_all']), s['fee'] / 1e6, s['ms'])
base_rows = [r for r in rows if r['recipe'] == 'base']
base_fee = np.mean([r['fee'] for r in base_rows if r['landed'] and r['fee']]) if any(r['landed'] and r['fee'] for r in base_rows) else a.base_fee
base_tip = a.base_tip if a.base_tip is not None else (np.mean([r['tipfill'] for r in base_rows]) if base_rows else 1_000_000)
def block(title, rs):
    P(); P('=== %s (%d probes) ===' % (title, len(rs)))
    if not rs: P('  none'); return
    P(HDR)
    s = stats(rs); P(line('ALL', s))
    by = collections.defaultdict(list)
    for r in rs: by[r['recipe']].append(r)
    P('-- per recipe (gates: median <= S%d counting later slot / not landed as LATE, >= %.0f%% within 10, extra cost per fill < %.0f mSOL)' % (a.gate_pos, 100 * a.gate_within10, a.gate_extra / 1e6))
    for k in sorted(by):
        s = stats(by[k])
        # extra cost per FILL vs base (MODELLED): the priority fee of the landed tx + every tip a filled buy pays, minus base's
        fee_fill = (np.nanmean([r['fee'] for r in by[k] if r['landed'] and r['fee']]) if any(r['landed'] and r['fee'] for r in by[k]) else np.nan)
        extra = (fee_fill + s['tip']) - (base_fee + base_tip)
        g1 = np.isfinite(s['med_all']) and s['med_all'] <= a.gate_pos; g2 = s['w10'] >= a.gate_within10; g3 = np.isfinite(extra) and extra < a.gate_extra
        P(line(k, s) + '  | extra/fill %+.2f mSOL | gates %s/%s/%s -> %s' % (extra / 1e6 if np.isfinite(extra) else np.nan, 'ok' if g1 else 'NO', 'ok' if g2 else 'NO', 'ok' if g3 else 'NO',
            'PASS' if (g1 and g2 and g3) else 'FAIL'))
    by = collections.defaultdict(list)
    for r in rs: by[r['client']].append(r)
    P('-- per leader client')
    for k in sorted(by, key=lambda k: -len(by[k])): P(line(k, stats(by[k])))
    by = collections.defaultdict(list)
    for r in rs: by[(r['recipe'], r['client'])].append(r)
    P('-- per recipe x client (n >= 5)')
    for k in sorted(by):
        if len(by[k]) >= 5: P(line('%s / %s' % k, stats(by[k])))
    # THE TOKEN-TX MEASURE (primary): this token's landed txs ahead of our buy vs at the replay's S spots
    P('-- TOKEN TXS AHEAD of our buy (PRIMARY; this token\'s landed txs, err null, listing the mint, between the trigger and our buy; the replay spots S10/S30/S60/S93 likewise): p50 / mean, share real <= S30 | [token TRADES only: real / S30 mean]')
    def tline(name, g):
        g = [r for r in g if 'tok_real' in r]
        if not g: return
        def pm(k): v = np.array([r[k] for r in g], float); return '%3d / %5.2f' % (np.median(v), v.mean())
        P('%-26s n %4d | real %s | S10 %s | S30 %s | S60 %s | S93 %s | real <= S30 %4.0f%% | [trades %.2f / %.2f]' % (name, len(g), pm('tok_real'), pm('tok_S10'), pm('tok_S30'), pm('tok_S60'), pm('tok_S93'),
            100 * np.mean([r['tok_real'] <= r['tok_S30'] for r in g]), np.mean([r['trd_real'] for r in g]), np.mean([r['trd_S30'] for r in g])))
    tline('ALL', rs)
    for k in sorted(set(r['recipe'] for r in rs)): tline('recipe ' + k, [r for r in rs if r['recipe'] == k])
    for k in sorted(set(r['client'] for r in rs), key=lambda k: -sum(1 for r in rs if r['client'] == k)): tline('client ' + k, [r for r in rs if r['client'] == k])
    tline('same slot', [r for r in rs if r['same']]); tline('next slot', [r for r in rs if r['next']])
    nn = collections.defaultdict(list)
    for r in rs: nn['near' if r['near'] else ('far' if r['near'] is False else '?')].append(r)
    if len(nn) > 1:
        P('-- near / far leader (lr1_decision "near")')
        for k in sorted(nn): P(line(k, stats(nn[k])))
P(); P('LANDING (MEASURED). Position = our tx index - the trigger tx index in the same block; S30 = 30 tx behind. Baseline r129 (100 base mid probes, 9 Dec 3-11 AM PKT): same slot 76%, p25/50/75 55/78/116, median(late) S93, within 30: 3%.')
block('ALL PROBES', rows)
if not a.no_score:
    block('STRATEGY-PICKED PROBES (LWR3 picks, MODELLED)', [r for r in rows if r.get('pick')])
    block('PROBES LWR3 would NOT take (scored, not picked)', [r for r in rows if r.get('scored') and not r.get('pick')])
    ws = [r for r in rows if r.get('wscore') is not None]
    if ws:
        P(); P('wallet table scores of the probed buyers: n %d, picked %d (%.0f%% of the table-filtered probes are LWR3 picks)' % (len(ws), sum(1 for r in ws if r.get('pick')), 100 * sum(1 for r in ws if r.get('pick')) / len(ws)))
# lanes written (the fire records' writes: per lane, how often written)
wr = collections.Counter(); wrok = collections.Counter()
for r in rows:
    for w in r['writes']:
        wr[(r['recipe'], w.get('path'))] += 1; wrok[(r['recipe'], w.get('path'))] += 1 if w.get('st') in ('written', 'spawned') else 0
if wr:
    P(); P('-- writes per recipe / lane (st written or spawned (an async QUIC lane) / all)')
    for k in sorted(wr): P('   %-8s %-18s %4d / %4d' % (k[0], k[1], wrok[k], wr[k]))
if a.out:
    open(a.out, 'w').write('\n'.join(lines) + '\n')
    json.dump([{k: v for k, v in r.items() if k not in ('tag', 'writes')} for r in rows], open(os.path.splitext(a.out)[0] + '.json', 'w'), default=str)
