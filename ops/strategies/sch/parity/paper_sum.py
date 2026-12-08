"""paper_sum.py ENGINE.sch.jsonl [--cut SLOT] [--hours H]: the engine's log-mode would-arms / window ends / paper, stage-0 style"""
import sys, json, argparse, collections
ap = argparse.ArgumentParser(); ap.add_argument('f'); ap.add_argument('--cut', type=int, default=0); ap.add_argument('--hours', type=float, default=24.0)
a = ap.parse_args()
wa = 0; ends = []; skips = collections.Counter()
for l in open(a.f):
    x = json.loads(l)
    if x['ev'] == 'presend_sch_would_arm' and x['cross']['slot'] > a.cut: wa += 1
    elif x['ev'] == 'presend_sch_skip' and x['cross']['slot'] > a.cut: skips[x['why']] += 1
    elif x['ev'] == 'presend_sch_window_end' and x['cross_slot'] > a.cut: ends.append(x)
fills = [x for x in ends if x['would_fill']]
d50 = sum(1 for x in ends if x['w_d50_in_window']); ws = sum(1 for x in ends if x['w_sold_in_window'])
net = sum(x['paper']['net'] or 0 for x in ends); net_t2 = sum(x['paper_t2']['net'] or 0 for x in ends)
gross_t2 = sum(x['paper_t2']['gross'] or 0 for x in fills); win = sum(1 for x in fills if (x['paper_t2']['gross'] or 0) > 0)
why = collections.Counter(x['end']['why'] for x in ends)
print(f"would-arms {wa} ({wa / a.hours * 24:.0f}/day over {a.hours:.2f} h) | skips {dict(skips)}")
print(f"window ends {len(ends)} by {dict(why)} | W's >= 50% sell in [a, e] {d50} ({d50 / max(len(ends), 1) * 100:.0f}%) | W sold after the arm in the window {ws} ({ws / max(len(ends), 1) * 100:.0f}%)")
print(f"would-fills {len(fills)} ({len(fills) / max(len(ends), 1) * 100:.0f}% of windows), win (T2 size gross > 0) {win / max(len(fills), 1) * 100:.0f}% | paper net at 0.1 SOL {net:+.4f} SOL | at T2 size {net_t2:+.4f} SOL "
      f"(gross {gross_t2:+.4f}) = {net_t2 / max(len(fills), 1) * 1e3:+.1f} mSOL per would-fill | /day at T2 size {net_t2 / a.hours * 24:+.2f} SOL")
