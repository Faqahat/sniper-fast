"""lr1_mid_wallets.py [--through MM-DD] [--floor P] [--out FILE] [--no-build] [--no-extract]
OFFLINE A of the dip72 Phase-2 landing probe: the engine's wallet table ("lr1_mid_wallets") so that the LR1 mid triggers it lets through are a
TIGHT SUPERSET of the strategy's (LWR3's) picks. PREVIOUS DAYS ONLY: a table built "through D" uses tape days up to and including D (PKT) and
is meant for day D+1. Re-runnable daily (default D = yesterday PKT).
  1. the LWR3 pipeline up to the newest tape (lw/build_new.py: the study's decoder, rows, events, the causal wallet record walk-forward)
  2. per wallet, its record after day D (v1 n / mean / win / sd, v2 decayed / yesterday / >= 1 SOL / size-weighted) and its PRIOR LWR3 picks
     (MODELLED: the frozen model's score >= .010 at age >= 3 on days <= D) and events
  3. the score = the FROZEN wallet-only classifier's probability that LWR3 picks a buy by this wallet (lw/a2_scores.py: HistGradientBoosting on
     those 14 record numbers, fit on 11-25 .. 12-06 only; sha256 in the meta); wallets with score >= --floor go in the table
  4. full keys from the newest 5 recorder runs (the study's decoder copy lw/xa_keys.cpp also writes the 32-byte keys; the decoded tape keeps
     an 8-byte hash); a wallet not seen in them is left out (counted; it has not traded for ~5 days)
  5. written atomically: {"lr1_mid_wallets": 1, "wallets": {"<b58>": score}, "meta": {...}}
The engine fires (lr1 mid, dip72) only on a listed buyer with score >= "lr1_mid_min_score" (set it in the control file; see out/a3_frontier.txt
for recall / triggers per day at each threshold). Run under: systemd-run --user --scope -q -p MemoryMax=4G nice -n 10 python3 lr1_mid_wallets.py"""
import sys, os, json, time, argparse, hashlib, pickle, subprocess, numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import lwx as X
import keymap

ap = argparse.ArgumentParser()
ap.add_argument('--through', default=None, help='last PKT day included, MM-DD (default: yesterday PKT)')
ap.add_argument('--floor', type=float, default=0.004, help='lowest score kept in the file (the engine threshold is lr1_mid_min_score)')
ap.add_argument('--out', default='/home/it/sniper-studies/sniper-dip72-probe/out/lr1_mid_wallets.json')
ap.add_argument('--no-build', action='store_true')
ap.add_argument('--no-extract', action='store_true')
a = ap.parse_args()
t0 = time.time()
def log(m): print('[%5.0fs] %s' % (time.time() - t0, m), flush=True)
HERE = os.path.dirname(os.path.abspath(__file__))
CLF = X.DATA + 'wallet_clf.pkl'
D = X.day_index(a.through) if a.through else int(np.floor((time.time() + 5 * 3600) / 86400) - X.D0) - 1
log('table through %s (day %d), for %s' % (X.day_name(D), D, X.day_name(D + 1)))
if not a.no_build:
    env = dict(os.environ, SNAP_DAYS=','.join(str(x) for x in sorted({D - 1, D, D + 1} | {-1, 0, 1, 2})))
    subprocess.run([sys.executable, HERE + '/build_new.py'] + (['--no-extract'] if a.no_extract else []), check=True, env=env)
fn = X.DATA + 'wsnap_%d.npz' % D
if not os.path.exists(fn): raise SystemExit('no snapshot after %s (%s): run build_new.py with SNAP_DAYS incl. %d' % (X.day_name(D), fn, D))
S = np.load(fn); uw = S['uw']
# the newest data day must be past D (else D is not complete on the tapes)
runs = X.all_runs()
last_day = max(int(np.load(X.dpath(r, 'ev'))['day'].max()) for r in runs[-2:])
if last_day <= D: log('WARNING: the tapes reach only %s: day %s may be incomplete' % (X.day_name(last_day), X.day_name(D)))
# prior LWR3 picks / events per wallet through day D (every run)
EN = np.zeros(len(uw)); PN = np.zeros(len(uw))
for r in runs:
    Z = np.load(X.dpath(r, 'ev')); sc = np.load(X.dpath(r, 'sc_r30v2'))
    F = Z['F']; age = F[:, 1].copy(); del F
    m = Z['day'] <= D
    if not m.any(): continue
    p = np.searchsorted(uw, Z['user'][m]); ok = uw[np.minimum(p, len(uw) - 1)] == Z['user'][m]
    np.add.at(EN, p[ok], (age[m][ok] >= 3).astype(float)); np.add.at(PN, p[ok], ((sc[m] >= 0.010) & (age[m] >= 3))[ok].astype(float))
# the record as an event on day D+1 sees it (lwx.wallet_walk: v2 decays 0.7 per day before the read)
N = S['N']; mean = S['S'] / np.maximum(N, 1); m32 = mean.astype(np.float32)
wn = N.astype(np.float32); wmean = m32; wwin = (S['W'] / np.maximum(N, 1)).astype(np.float32); wsd = np.sqrt(np.maximum(S['S2'] / np.maximum(N, 1) - m32 ** 2, 0)).astype(np.float32)
ES, ENv = S['ES'] * 0.7, S['EN'] * 0.7
F2 = np.c_[ES / np.maximum(ENv, 1e-9), ENv, S['Y1S'] / np.maximum(S['Y1N'], 1), S['Y1N'], S['BS'] / np.maximum(S['BN'], 1), S['BN'], np.clip(S['VS'], -5, 5)].astype(np.float32)
pe = EN.astype(np.float32); pp = PN.astype(np.float32); prate = pp / (pe + 2.0)
WF = np.c_[wn, wmean, wwin, wsd, F2, pe, pp, prate].astype(np.float32)
active = (N > 0) | (EN > 0)
cb = open(CLF, 'rb').read(); clf, WFN = pickle.loads(cb)
prob = np.zeros(len(uw), np.float32)
prob[active] = clf.predict_proba(WF[active])[:, 1]
keep = np.flatnonzero(active & (prob >= a.floor))
log('wallets with a record %d, score >= %.4f: %d' % (int(active.sum()), a.floor, len(keep)))
keys = keymap.resolve_full(uw[keep], runs[-5:], log)   # the trade user's full key (signer or not) from the newest 5 recorder runs
wal = {}
for q in keep:
    k = keys.get(int(uw[q]))
    if k: wal[k] = round(float(prob[q]), 6)
miss = len(keep) - len(wal)
# coverage on day D: the buys >= 0.5 SOL that day by wallets at the default engine threshold (0.0125): the share whose key is in the file
foundh = set(int(h) for h in keys)
hi = set(int(uw[q]) for q in keep if prob[q] >= 0.0125)
n_ev = n_cov = 0
for r in runs[-3:]:
    Z = np.load(X.dpath(r, 'ev')); m = (Z['day'] == D) & (Z['sol'] >= 0.5)
    us = [int(u) for u in Z['user'][m]]
    for u in us:
        if u in hi: n_ev += 1; n_cov += u in foundh
cov = n_cov / max(n_ev, 1)
log('day %s buys >= 0.5 SOL by wallets scoring >= 0.0125: %d, their key in the file: %.1f%%' % (X.day_name(D), n_ev, 100 * cov))
log('keys found %d, not found %d (left out)' % (len(wal), miss))
qs = np.quantile(prob[keep], [0.5, 0.9, 0.99]) if len(keep) else [0, 0, 0]
meta = {"built_utc": time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime()), "through_day_pkt": X.day_name(D), "for_day_pkt": X.day_name(D + 1),
        "rule": "score = P(LWR3 picks a buy by this wallet | its causal record through the day) from the frozen wallet-only classifier; table = score >= floor",
        "floor": a.floor, "n": len(wal), "keys_not_found": miss, "coverage_day_buys_at_0.0125": round(cov, 4), "score_q50_q90_q99": [round(float(x), 6) for x in qs],
        "clf_sha256": hashlib.sha256(cb).hexdigest(), "lwr3_model_sha256": X.MODEL_SHA, "theta_s30": 0.010,
        "runs": [runs[0], runs[-1]], "tape_last_day_pkt": X.day_name(last_day),
        "builder": "~/sniper-studies/sniper-dip72-probe/lw/lr1_mid_wallets.py"}
doc = {"lr1_mid_wallets": 1, "meta": meta, "wallets": wal}
tmp = a.out + '.tmp'
with open(tmp, 'w') as f: json.dump(doc, f, separators=(',', ':'))
os.replace(tmp, a.out)
log('wrote %s (%d wallets, %.1f MB) sha256 %s' % (a.out, len(wal), os.path.getsize(a.out) / 1e6, hashlib.sha256(open(a.out, 'rb').read()).hexdigest()[:16]))
