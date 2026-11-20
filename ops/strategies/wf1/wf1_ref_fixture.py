#!/usr/bin/env python3
"""dip56 WF1: testdata/wf1/ref_synth.json = a deterministic pseudo-random stream of 40 pump-like tokens run through the study's
REFERENCE implementation (wf1lib.py, imported from the study folder, unchanged). src/wf1.rs must give the same armed slots,
candidates, triggers and paper results (test `agrees_with_wf1lib_on_the_synthetic_stream`). Same layout as the golden vectors, with
many tokens in one file: "tokens" {mint: [create slot, creator]}, a 9th trade field = the mint, "armed_slots" [[mint, slot], ...],
a "mint" key on every fill.
usage: wf1_ref_fixture.py OUT.json   [WF1LIB_DIR=/home/it/sniper-studies/sniper-presend-rivals/wf1]"""
import json, os, random, sys
sys.path.insert(0, os.environ.get("WF1LIB_DIR", "/home/it/sniper-studies/sniper-presend-rivals/wf1"))
import wf1lib
R = random.Random(56)
key = lambda: wf1lib.b58(bytes(R.getrandbits(8) for _ in range(32)))
ARM = dict(age_lo=3, age_hi=130, vs_lo=35e9, vs_hi=65e9, buy100=10e9, dt=3, sb15=30)
LIST = [key() for _ in range(12)]; OTHERS = [key() for _ in range(60)]
S0 = 5000; toks = {}; order = []
for n in range(40):
    m = key(); cr = LIST[n % 12] if n % 9 == 0 else key()          # some tokens are created by a listed wallet (the creator rule)
    toks[m] = dict(s0=S0 + n * 9 + R.randrange(4), creator=cr, v=30 * 10**9, k=1073 * 10**12, hold={}, heat=R.choice([0.25, 0.5, 0.8, 0.95]))
    order.append(m)
T = {m: wf1lib.Token(t["s0"], t["creator"]) for m, t in toks.items()}
trades = []; cands = []
for s in range(S0, S0 + 40 * 9 + 440):
    idx = 0
    live = [m for m in order if toks[m]["s0"] <= s <= toks[m]["s0"] + 425]      # a few slots past the tracking age on purpose
    R.shuffle(live)
    for m in live:
        t = toks[m]
        if R.random() > t["heat"]:
            continue
        for _ in range(R.choice([1, 1, 2, 3, 6])):
            idx += R.choice([1, 1, 2, 5, 9, 20, 40])
            if idx > 180 and R.random() < 0.5:
                break
            u = R.choice(LIST) if R.random() < 0.3 else (t["creator"] if R.random() < 0.05 else R.choice(OTHERS))
            held = t["hold"].get(u, 0); K = t["v"] * t["k"]
            if held > 0 and R.random() < 0.35:                                   # sell all or half
                q = held if R.random() < 0.6 else held // 2
                nk = t["k"] + q; nv = K // nk; sol = t["v"] - nv
                if q == 0 or sol <= 0: continue
                t["hold"][u] = held - q; t["v"], t["k"] = nv, nk; row = [s, idx, 0, sol, q, nv, nk, u, m]
            else:
                sol = int(R.choice([0.05, 0.2, 0.5, 0.88, 0.9, 0.95, 1.0, 1.2, 1.5, 2.0, 3.0, 5.0]) * 1e9) + R.randrange(1000)
                if t["v"] + sol > 84 * 10**9: continue
                nv = t["v"] + sol; nk = K // nv; q = t["k"] - nk
                t["hold"][u] = held + q; t["v"], t["k"] = nv, nk; row = [s, idx, 1, sol, q, nv, nk, u, m]
            trades.append(row)
            if s - T[m].s0 > wf1lib.TRACK_AGE:
                continue                                                         # the reference stops following the token here
            rec = T[m].add(s, idx, bool(row[2]), row[3], row[4], row[5], row[6], u)
            if rec is not None:
                cands.append((m, rec))
LS = set(LIST); armed = []; aset = set()
for m in order:
    t = T[m]
    if not t.S: continue
    last = min(t.S[-1] + 10, t.s0 + wf1lib.AGE_MAX)
    for s in range(max(t.S[0] + 1, t.s0 + 3), last + 1):
        if wf1lib.armed(t.state(s), ARM): armed.append([m, s]); aset.add((m, s))
ec = []; ef = []
for m, rec in cands:
    t = T[m]; Bv = rec["ref"] + wf1lib.RISE; price = Bv * Bv / wf1lib.K0
    c = dict(mint=m, slot=rec["s"], idx=rec["i"], wallet=rec["user"], sol_lamports=rec["sol"], curve_slot_start=int(rec["ref"]), B=int(Bv), T_tokens=int(wf1lib.T_SOL / price),
             held_before_tokens=int(round(rec["held_before"] / price)), held_after_tokens=int(round(rec["held_after"] / price)), is_creator=rec["creator"], listed=int(rec["user"] in LS),
             token_armed=int((m, rec["s"]) in aset), first_crossing=int(rec["held_before"] < wf1lib.T_SOL <= rec["held_after"]))
    c["trigger"] = int(c["listed"] and not c["is_creator"] and c["first_crossing"]); ec.append(c)
    if c["trigger"]:
        for row in wf1lib.ROWS:
            f = dict(mint=m, slot=rec["s"], idx=rec["i"], row=("next" if row < 0 else row))
            for size in (0.35, 0.5):
                ok, vs_in, p = t.paper(rec["k"], row, size * 1e9, 2)
                f["curve_at_row"] = int(vs_in); f["fillable"] = int(ok); f[f"result_lamports_{size}"] = (int(round(p)) if ok else None)
                ok8, _, p8 = t.paper(rec["k"], row, size * 1e9, 2, 0.8); f[f"result_lamports_{size}_followers08"] = (int(round(p8)) if ok8 else None)
            ef.append(f)
out = dict(note="synthetic stream through wf1lib.py (ops/strategies/wf1/wf1_ref_fixture.py, seed 56)", tokens={m: [toks[m]["s0"], toks[m]["creator"]] for m in order}, list=LIST, arm_rule=ARM,
           trades=trades, expected=dict(armed_slots=armed, candidates=ec, fills=ef))
json.dump(out, open(sys.argv[1], "w"), separators=(",", ":"))
print("trades", len(trades), "candidates", len(ec), "listed", sum(c["listed"] for c in ec), "triggers", sum(c["trigger"] for c in ec), "armed token-slots", len(armed),
      "triggers on armed", sum(c["trigger"] and c["token_armed"] for c in ec), "fillable at +15", sum(f["fillable"] for f in ef if f["row"] == 15), "creator cands", sum(c["is_creator"] for c in ec))
