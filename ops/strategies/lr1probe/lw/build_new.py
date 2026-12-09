"""build_new.py [--no-extract]: bring the LWR3 pipeline up to the newest tape (re-runnable; previous days only feed any wallet record):
  1. every NEW recorder run (run_20261207_2310 on; the study's copy of it was a partial slice): the study's xa decoder + pack (when the tape grew)
  2. rows (b1) and events + causal features (b2, no labels) for them
  3. the walk-forward wallet record (b3 / b3v2, LAG 0) over ALL runs (the study's 30 old runs from its DATA + the new ones), per-day snapshots
     of every wallet's record after each day (DATA/wsnap_<day>.npz: what a table built "after day D" uses)
  4. wf / wf2 (record + smart-money windows) and the FROZEN model's score (m_r30v2) for the new runs
Run under: systemd-run --user --scope -q -p MemoryMax=4G nice -n 10 python3 build_new.py"""
import sys, os, time, numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import lwx as X

t0 = time.time()
def log(m): print('[%5.0fs] %s' % (time.time() - t0, m), flush=True)

new = X.new_runs()
log('new runs: %s' % new)
for r in new:
    if '--no-extract' not in sys.argv:
        X.extract(r, log)
    rows_p = X.dpath(r, 'rows'); xp = X.xpath(r)
    if not os.path.exists(rows_p) or os.path.getmtime(rows_p) < os.path.getmtime(xp):
        n, nt = X.build_rows(r); log('%s rows %d tokens %d' % (r, n, nt))
        ne = X.build_events(r); log('%s events %d' % (r, ne))
runs = X.all_runs()
snap_days = [int(x) for x in os.environ.get("SNAP_DAYS", "-1,0,1,2").split(",")]
wv = X.wallet_walk(runs, snap_days=snap_days, log=log)
log('walk done')
for d, sn in wv['snaps'].items():
    np.savez(X.DATA + 'wsnap_%d.npz' % d, uw=wv['uw'], **sn)
log('snapshots saved: %s' % sorted(wv['snaps']))
for r in new:
    X.write_wf(r, wv); log('%s wf/wf2' % r)
    sc = X.score_run(r); log('%s scored %d (>= .010: %d)' % (r, len(sc), int((sc >= 0.010).sum())))
log('done')
