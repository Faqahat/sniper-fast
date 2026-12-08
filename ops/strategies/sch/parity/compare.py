"""compare.py REF.jsonl ENGINE.sch.jsonl --cut SLOT --smax SLOT [--out FILE]: the study's frozen-rule verdicts (ref_sch.py) vs the engine's
log-mode records (presend_sch_would_arm / presend_sch_skip / presend_sch_window_end), keyed by (mint, wallet, cross slot), crossings after
the cut whose window ends >= 25 slots before the tape end (replay_oos's own filter)."""
import sys, json, argparse, collections
ap = argparse.ArgumentParser(); ap.add_argument('ref'); ap.add_argument('eng'); ap.add_argument('--cut', type=int, default=0); ap.add_argument('--smax', type=int, required=True)
ap.add_argument('--out')
a = ap.parse_args()
ref = {}
for l in open(a.ref):
    x = json.loads(l)
    if x['cs'] <= a.cut or x['e'] + 25 > a.smax: continue
    ref[(x['mint'], x['wallet'], x['cs'])] = x
eng = {}; wend = {}
for l in open(a.eng):
    x = json.loads(l)
    ev = x['ev']
    if ev in ('presend_sch_would_arm', 'presend_sch_skip'):
        k = (x['mint'], x['wallet'], x['cross']['slot'])
        if k[2] <= a.cut or x['e'] + 25 > a.smax: continue
        x['v'] = 'armed' if ev == 'presend_sch_would_arm' else x['why']
        eng[k] = x
    elif ev == 'presend_sch_window_end':
        wend[(x['mint'], x['wallet'], x['cross_slot'])] = x
V = lambda v: 'armed' if v == 'armed' else v
pairs = collections.Counter(); both = set(ref) & set(eng)
for k in both: pairs[(ref[k]['v'], eng[k]['v'])] += 1
only_ref = collections.Counter(ref[k]['v'] for k in set(ref) - set(eng)); only_eng = collections.Counter(eng[k]['v'] for k in set(eng) - set(ref))
L = []
L.append(f"crossings after the cut (ledger pass, window inside the tape): study {len(ref)} engine {len(eng)} both {len(both)} | study only {dict(only_ref)} | engine only {dict(only_eng)}")
same = sum(n for (r, e), n in pairs.items() if r == e)
L.append(f"verdict equal on {same} of {len(both)} common ({same / max(len(both), 1) * 100:.2f}%); of all study rows {same / max(len(ref), 1) * 100:.2f}%")
ra = [k for k in ref if ref[k]['v'] == 'armed']; ea = [k for k in eng if eng[k]['v'] == 'armed']
ab = set(ra) & set(ea)
L.append(f"WOULD-ARMS (the study's kept windows vs the engine's): study {len(ra)} engine {len(ea)} both {len(ab)} = {len(ab) / max(len(ra), 1) * 100:.1f}% of the study's, "
         f"{len(ab) / max(len(ea), 1) * 100:.1f}% of the engine's")
L.append("verdict pairs (study -> engine):")
for (r, e), n in sorted(pairs.items(), key=lambda x: -x[1]): L.append(f"  {r:16s} -> {e:22s} {n}")
# windows: same [a, e]? W's >= 50% sell in the window agree?
same_ae = sum(1 for k in ab if (ref[k]['a'], ref[k]['e']) == (eng[k]['a'], eng[k]['e']))
d50 = collections.Counter()
for k in ab:
    r = ref[k]; w = wend.get(k)
    if w is None: d50['no window_end'] += 1; continue
    rin = r['d50'] >= 0 and r['a'] - r['cs'] <= r['d50'] <= r['e'] - r['cs']
    d50[(rin, bool(w['w_d50_in_window']))] += 1
L.append(f"common would-arms with the same window [a, e]: {same_ae} of {len(ab)}; W's >= 50% sell in the window (study label, engine record): {dict(d50)}")
# gate values on the common rows (where both sides computed them)
diffs = collections.Counter()
for k in both:
    r, e = ref[k], eng[k]
    g = e.get('gates') or {}
    if 'bots' in r and g.get('bots') is not None and r['bots'] != g['bots']: diffs['bots'] += 1
    if 'buyers' in r and g.get('buyers') is not None:
        if r['buyers'] != g['buyers']: diffs['buyers'] += 1
        if r.get('buyers_mint') is not None and r['buyers_mint'] != g['buyers']: diffs['buyers (this mint only)'] += 1
    if 'vs' in r and g.get('vsol') is not None and abs(r['vs'] - g['vsol']) > 0.01: diffs['vsol'] += 1
L.append(f"gate value differences on common rows: {dict(diffs)}")
txt = '\n'.join(L)
print(txt)
if a.out:
    open(a.out, 'w').write(txt + '\n')
    ex = {'study_only': [ref[k] for k in list(set(ref) - set(eng))[:200]], 'engine_only': [eng[k] for k in list(set(eng) - set(ref))[:200]],
          'diff': [{'ref': ref[k], 'eng': eng[k]} for k in both if ref[k]['v'] != eng[k]['v']][:400]}
    json.dump(ex, open(a.out + '.examples.json', 'w'), default=str)
