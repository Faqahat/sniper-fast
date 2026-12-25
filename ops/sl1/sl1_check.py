#!/usr/bin/env python3
"""The SELLER arm's log: is it healthy, and does it say what the daily tool says for the same hours? Reads files only.

  sl1_check.py health  JOURNAL                 the run's own journal (dip_ams_rNNN.jsonl or a copy, or just its "sl1_" lines) -> each limit, one verdict
  sl1_check.py compare JOURNAL [--tape run_X] [--state DIR]   the engine's picks and paper money against the daily tool, one line of verdict
        --state: the folder with the four files the run was started with (default: the start kit's out/); checked against the journal
        --from-files PREFIX TRIES.npy LAUNCHES.jsonl   an extract that is there already, instead of reading the tape
  Exit code 0 = healthy / same, 1 = look at it, 2 = not healthy / different."""
import argparse, json, os, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import startkit as kit

HOUR = 16667


def records(path):
    """the arm's records of the LAST start of the arm in this journal"""
    g = subprocess.Popen(['grep', '-a', '-e', '"ev":"sl1_', '-e', '"dip100"', '-e', '"ev":"run_start"', path], stdout=subprocess.PIPE, text=True, errors='replace')
    r = []
    for l in g.stdout:
        try:
            r.append(json.loads(l))
        except ValueError:
            continue  # a half line at the end of a growing file
    # a new start of the arm: its "closed" counter begins again
    cut, last = 0, -1
    for i, x in enumerate(r):
        if x.get('ev') == 'sl1_status':
            if x['closed'] < last:
                cut = max(j for j in range(i) if r[j].get('ev') == 'sl1_status') + 1
            last = x['closed']
    return r[cut:]


def shared(path, r):
    """the agreed picks and paper fills on a coin where T2 / RA / BOTH had a window in slot s-1 or s: a live SELLER would not try those"""
    g = subprocess.Popen(['grep', '-a', '-e', '"ev":"presend_live_arm"', '-e', '"ev":"presend_live_disarm"', path], stdout=subprocess.PIPE, text=True, errors='replace')
    w, of = {}, {}
    for l in g.stdout:
        try:
            x = json.loads(l)
        except ValueError:
            continue
        if x['ev'] == 'presend_live_arm':
            t = x.get('trig') or {}
            z = [x.get('arm_slot') or t.get('slot') or 0, x['en_slot']]
            w[x['w']] = z
            of.setdefault(x.get('mint') or t.get('mint'), []).append(z)
        elif x.get('slot') and x['w'] in w:
            w[x['w']][1] = min(w[x['w']][1], x['slot'])
    hit = lambda x: any(a <= x['slot'] and b >= x['slot'] - 1 for a, b in of.get(x['mint'], ()))
    n = [[0, 0, 0.0, 0.0], [0, 0, 0.0, 0.0]]  # free, shared: agreed picks, fills, plain, cautious
    for x in r:
        if x['ev'] == 'sl1_arm' and x.get('agree') and not x.get('late'):
            n[hit(x)][0] += 1
        elif x['ev'] == 'sl1_would_fill' and x.get('counted') and (x['chain'] or {}).get('at'):
            k = n[hit(x)]
            k[1] += 1; k[2] += x['chain']['at']['plain']; k[3] += x['chain']['at']['cautious']
    return n


def pct(a, b):
    return 100.0 * a / b if b else 0.0


def health(path):
    r = records(path)
    st = [x for x in r if x['ev'] == 'sl1_status']
    if not st:
        print('NOT HEALTHY: no sl1_status record in this journal' + (' (the arm wrote: ' + '; '.join(str(x.get('err') or x.get('what')) for x in r if x['ev'] == 'sl1_file')[:300] + ')' if r else ''))
        return 2
    s = st[-1]
    f = [x for x in r if x['ev'] == 'sl1_file']
    y, n, a, t, us = s.get('young') or {}, s.get('n89') or {}, s.get('arms') or {}, s.get('tries') or {}, s['us']
    cl, h = max(s['closed'], 1), s['closed'] / HOUR
    R, look, bad = [], [], []

    def row(name, val, ok, limit, soft=False):
        R.append((name, val, 'ok' if ok else ('LOOK' if soft else 'BAD'), limit))
        if not ok:
            (look if soft else bad).append(name)

    row('both models and tables loaded', f'{y.get("wallets", 0):,} / {n.get("wallets", 0):,} wallets', bool(y) and bool(n), 'both there')
    g = [x['gap_h'] for x in f if x.get('ok') and x.get('gap_h') is not None]
    if g:
        row('age of the start files at the load', f'{max(g):.1f} h', max(g) <= 24, '<= 24 h')
    row('files refused since', str(sum(1 for x in f if not x['ok'] and x['what'] not in ('hole', 'saved'))) + (' (loaded later)' if y and n else ''), bool(y) and bool(n), 'none open')
    row('slots scored behind our clock', s['clock'] - s['slot'], s['clock'] - s['slot'] <= 3, '<= 3')
    row('slots closed by our own clock', f'{s["forced"]:,} of {cl:,} ({pct(s["forced"], cl):.2f} %)', pct(s['forced'], cl) <= 2, '<= 2 %', True)
    row('txs dropped at the main loop\'s tap', s['tap_drop'], s['tap_drop'] == 0, '0')
    row('tries dropped at the feed\'s tap', t['feed_dropped'], t['feed_dropped'] == 0, '0')
    row('holes in the stream', s['holes'], s['holes'] == 0, '0', s['holes'] <= 1)
    row('tries without log lines', f'{pct(t["feed_nologs"], t["feed_seen"]):.2f} %', pct(t['feed_nologs'], t['feed_seen']) < 1, '< 1 %')
    row('slots ahead of our clock', s['bad_slot'], s['bad_slot'] == 0, '0', True)
    row('trades a slot', f'{s["trades"] / cl:.1f}', 5 <= s['trades'] / cl <= 36, '5 .. 36 (tapes 9.8 .. 17.8)')
    if h >= 0.5:  # the arm counts them only on coins it saw being born: the first minutes are low
        lo, hi = kit.LIM['tries of others a slot']
        row('tries of others on its coins a slot', f'{t["counted"] / cl:.1f}', lo <= t['counted'] / cl <= hi, f'{lo} .. {hi} (tapes 32 .. 113)')
    row('a slot is over: ms after the next began', f'{s["ms_after_slot"][0]:.0f} / {s["ms_after_slot"][1]:.0f}', s['ms_after_slot'][0] <= 30 and s['ms_after_slot'][1] <= 100, 'p50 <= 30, p99 <= 100', True)
    row('both models a slot, us', f'{us["slot"][0]:.0f} / {us["slot"][1]:.0f}, longest {us["slot_max"]:.0f}', us['slot'][1] <= 3000, 'p99 <= 3,000', True)
    if a:
        row('picks written too late', f'{a["late"]} ({pct(a["late"], a["young"] + a["n89"]):.2f} %)', pct(a['late'], a['young'] + a['n89']) <= 2, '<= 2 %', True)
        if a['agree'] >= 20:
            nb = a.get('no_balance_both', 0)
            u = pct(nb, a['agree'])
            row('balance of the holder unknown', f'{nb} of {a["agree"]} agreed picks ({u:.1f} %)', u <= 5, '<= 5 % (over 20 %: BAD)', u <= 20)
        if h >= 0.5:
            for k, v in (('coin-slots a slot', a['coin_slots'] / cl), ('YOUNG arms an hour', a['young'] / h), ('N89 arms an hour', a['n89'] / h), ('both an hour', a['agree'] / h)):
                lo, hi = kit.LIM[k]
                row(k, f'{v:,.1f}', lo <= v <= hi, f'{lo} .. {hi}')
    for x in R:
        print(f'  {x[2]:4s} {x[0]:42s} {x[1]!s:32s} {x[3]}')
    p = s.get('paper') or {}
    print(f'  {h:.2f} h of slots, up to {s["slot"]}; real balance other than the sum of his trades: {a.get("bal_diff", 0)}; paper {p.get("slots", 0)} slots tried, {p.get("fills", 0)} fills, net {p.get("net", 0):+.4f} / {p.get("net_cautious", 0):+.4f} (one hour says nothing about money)')
    a0, a1 = shared(path, r)
    if a0[0] + a1[0]:
        print(f'  where T2 / RA / BOTH had a window on the coin (a live SELLER would not try there): {a1[0]} of {a0[0] + a1[0]} agreed picks, {a1[1]} fills, {a1[2]:+.4f} / {a1[3]:+.4f}; elsewhere {a0[1]} fills, {a0[2]:+.4f} / {a0[3]:+.4f} (fills only, without the fees of failed tries)')
    more = '' if h >= 1 else f' (only {h:.2f} h so far: ask again after one hour)'
    if bad:
        print('NOT HEALTHY: ' + '; '.join(bad + look) + more)
        return 2
    if look:
        print('LOOK AT: ' + '; '.join(look) + more)
        return 1
    print(f'HEALTHY: {len(R)} of {len(R)} checks' + more)
    return 0


def compare(o):
    r = records(o.journal)
    st = [x for x in r if x['ev'] == 'sl1_status']
    if len(st) < 2 or not st[-1].get('n89'):
        print('NO COMPARISON: the arm has no two status records with both models loaded')
        return 2
    ld = {x['what']: x for x in r if x['ev'] == 'sl1_file' and x.get('ok') and x['what'] in ('young', 'n89')}
    s0 = st[0]['slot'] - st[0]['closed'] + 1
    s1 = st[-1]['slot']
    keys = {}
    for x in r:
        if x['ev'] == 'presend_live_ledger_mode' and x.get('ok') and isinstance(x.get('dip100'), dict):
            keys.update(x['dip100'])
    d = o.state or kit.KIT + 'out'
    if o.from_files:
        p, g, la = o.from_files
        run = 'the given extract'
    else:
        ts = sorted(x for x in os.listdir(kit.TAPES) if x.startswith('run_'))
        run = o.tape or [x for x in ts if (kit.status(x).get('start_slot') or 1 << 40) <= max(s0, s1 - HOUR)][-1]
        p, g = kit.extract(run, not kit.closed(run), 3)
        la = f'{kit.TAPES}{run}/launches.jsonl'
        a0 = kit.status(run)['start_slot']
        if a0 > s0:
            print(f'  (the run is older than {run}: only its hours from slot {a0} on; the first ~20 minutes of a tape do not know the coins born before it)')
        nx = [kit.status(x).get('start_slot') for x in ts if x > run]
        s1 = min([s1, kit.files_last(p) - 60] + [x for x in nx[:1] if x])
        first = max(s0, a0)
    if o.from_files:
        s1 = min(s1, kit.files_last(p) if os.path.exists(p + '.files.txt') else s1)
        first = s0
    # both sides end where one status record of the engine ends: a pick's paper money is booked 26 slots after its slot
    zs = [x for x in st if x['slot'] <= s1]
    if len(zs) < 2 or zs[-1]['slot'] <= first + 60:
        print('NO COMPARISON: the tape and the journal have too few slots in common')
        return 2
    s1 = zs[-1]['slot']
    w = kit.KIT + 'work/'
    os.makedirs(w, exist_ok=True)
    c = [kit.BIN + 'sl1_replay', 'both', '-', '-', '--tr', p, '--gt', g, '--launches', la, '--model-y', d + '/sl1_young.sl1m', '--model-n', d + '/sl1_n89.sl1m', '--in-y', d + '/sl1_young.sl1s', '--in-n', d + '/sl1_n89.sl1n',
         '--start', str(first), '--stop', str(s1), '--picks', w + 'cmp_picks.tsv', '--arms', w + 'cmp_arms.tsv']
    for k, v in (('sl1_size', '--size'), ('sl1_limit', '--drop'), ('sl1_b_share', '--b'), ('sl1_place', '--place'), ('sl1_k', '--tries'), ('sl1_try_fee', '--try-fee'), ('sl1_max_open', '--max-open'), ('sl1_thr', '--thr'), ('sl1_thr2', '--thr2'), ('sl1_cost', '--cost')):
        x = keys.get(k, {'sl1_size': 0.25}.get(k))
        if x is not None:
            c += [v, repr(float(x)) if isinstance(x, float) else str(x)]
    if keys.get('sl1_ours'):
        c += ['--ours', ','.join(keys['sl1_ours'])]
    if o.extra:
        c += o.extra.split()
    q = subprocess.run(c, capture_output=True, text=True)
    if q.returncode:
        print('NO COMPARISON: the daily tool failed: ' + q.stderr[-300:])
        return 2
    for what, k in (('young', 'YOUNG state'), ('n89', 'N89 state')):
        l = [x for x in q.stdout.splitlines() if x.startswith(k)][0]
        if what in ld and (f': {ld[what]["wallets"]} wallets, slot {ld[what]["state_slot"]}' not in l):
            print(f'NO COMPARISON: the run was started with other files: the engine says {ld[what]["wallets"]} wallets up to slot {ld[what]["state_slot"]}, here {l}')
            return 2
    # the coin-slots of both, only where both watched: from the load of the files on
    lo, hi = first + 3, s1 - 26
    E = {(x['slot'], x['mint']): x for x in r if x['ev'] == 'sl1_arm' and lo <= x['slot'] <= hi}
    A = {}
    for l in open(w + 'cmp_arms.tsv').read().splitlines()[1:]:
        z = l.split('\t')
        if lo <= int(z[0]) <= hi:
            A[int(z[0]), z[1]] = z
    H = max((hi - lo + 1) / HOUR, 1e-9)
    print(f'  slots {lo} .. {hi}, {H:.2f} h, of {run}; start files up to slot {ld["young"]["state_slot"] if "young" in ld else "?"}')
    share = {}
    for name, e, t in (('YOUNG', lambda x: x['young'], 2), ('N89', lambda x: x['n89'], 3), ('BOTH', lambda x: x['agree'], None)):
        a = {k for k, x in E.items() if e(x)}
        b = {k for k, z in A.items() if (z[2] == '1' and z[3] == '1' if t is None else z[t] == '1')}
        m = a & b
        same = sum(1 for k in m if (t == 3 or (E[k]['y'] or {}).get('holder') == A[k][6]) and (t == 2 or (E[k]['n'] or {}).get('holder') == A[k][7]))
        share[name] = (len(a), len(b), len(m))
        print(f'  {name:5s} engine {len(a):6,}  daily tool {len(b):6,}  the same coin-slot {len(m):6,} = {pct(len(m), len(b)):5.1f} % of the tool\'s, {pct(len(m), len(a)):5.1f} % of the engine\'s; same holder {pct(same, len(m)):5.1f} %')
    # paper money of these slots
    P = [l.split('\t') for l in open(w + 'cmp_picks.tsv').read().splitlines()[1:]]
    P = [z for z in P if lo <= int(z[0]) <= hi]
    tn = [z for z in P if z[12] == '-']
    tf = {(int(z[0]), z[1]): (float(z[15]), float(z[16])) for z in tn if z[14] == '1'}
    t_net = [sum(v[i] for v in tf.values()) - sum(float(z[13]) for z in tn) for i in (0, 1)]
    W = [x for x in r if x['ev'] == 'sl1_would_fill' and x['agree'] and lo <= x['slot'] <= hi]
    ef = {(x['slot'], x['mint']): (x['plain'], x['cautious']) for x in W if x['counted'] and x['chain']['at']}
    z0 = zs[-1]['paper']
    e_net = (z0['net'], z0['net_cautious'])
    nb = sum(1 for x in E.values() if x['agree'] and x['real'] is None)
    print(f'  paper  engine {z0["slots"]:,} slots tried, {len(ef)} fills, net {e_net[0]:+.4f} / {e_net[1]:+.4f}   daily tool {len(tn):,} tried, {len(tf)} fills, net {t_net[0]:+.4f} / {t_net[1]:+.4f}   the same fills {len(set(ef) & set(tf))}; engine without a try because his balance is unknown {nb}')
    for k in sorted(set(ef) ^ set(tf))[:12]:
        print(f'    only {"the engine" if k in ef else "the tool"}: slot {k[0]} {k[1][:8]} {(ef.get(k) or tf.get(k))[0]:+.4f}')
    a, b, m = share['BOTH']
    x, y = pct(m, b), pct(m, a)
    txt = f'{x:.1f} % of the tool\'s {b} agreed picks are in the engine\'s log and {y:.1f} % of the engine\'s {a} in the tool\'s; paper net {e_net[0]:+.3f} v {t_net[0]:+.3f} ◎ on {len(ef)} v {len(tf)} fills, {H:.1f} h'
    if min(a, b) < 40:
        print('TOO FEW PICKS FOR A VERDICT: ' + txt)
        return 1
    v = min(x, y)
    print(('SAME: ' if v >= 95 else 'LOOK AT IT: ' if v >= 88 else 'DIFFERENT: ') + txt)
    return 0 if v >= 95 else 1 if v >= 88 else 2


if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    ap.add_argument('what', choices=['health', 'compare'])
    ap.add_argument('journal')
    ap.add_argument('--tape')
    ap.add_argument('--state')
    ap.add_argument('--from-files', nargs=3)
    ap.add_argument('--extra', help='more options for the daily tool (tests)')
    o = ap.parse_args()
    sys.exit(health(o.journal) if o.what == 'health' else compare(o))
