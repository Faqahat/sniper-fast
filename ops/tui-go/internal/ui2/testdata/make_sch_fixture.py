#!/usr/bin/env python3
"""The dipmon v2 SCH fixtures (dip69's scheduled-dumper arm; SYNTHETIC: no SCH journal exists yet). Record shapes from the engine
(sniper-dip69 src/bin/snipe_engine/ps69_sch.rs, dip69_sch_tests.rs; sniper-dip69-build/SCH_RECORDS.md), the numbers made up
(seeded, the same every time):
  sch_log.jsonl    3 h of SCH in LOG: the key change (log), the ledger, 42 would-arms (336 / day) with their window ends and paper,
                   gate skips, the engine's minute status every 10 min (the last one = the records' counts; a detector dump record
                   before each: core's clock), no live record
  sch_live.jsonl   the same 3 h, the first read said "live" (HELD at log), then log -> live at +3 h: 6 would-arms live (4 armed:
                   tries, failed tries' fees, 3 fills tagged "kind": "sch" with their exits / closes / realized / rent back; 2 not
                   armed), a T2 fill (untagged) between them, the live status at +4 h
    python3 make_sch_fixture.py [DIR]"""
import json
import os
import random
import sys

T0 = 1796700000 * 10**9  # 8 Dec 2026 8:30 AM PKT
SLOT0 = 478700000
FEE = (5000.0 + 60_000.0 * 1_000.0 / 1e6) / 1e9  # arbx::presend::FEE_CHEAP
TIP = 0.001
B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"


def r6(x):
    return round(x, 6)


class Gen:
    def __init__(self, seed):
        self.rnd = random.Random(seed)
        self.out = []
        self.sid = 0

    def b58(self, n=44, suffix=""):
        return "".join(self.rnd.choice(B58) for _ in range(n - len(suffix))) + suffix

    def rec(self, o):
        self.out.append(json.dumps(o, separators=(",", ":")))


def state(mode, size=0.1):
    return {"sch": mode, "sch_ledger": "/root/dip/sch_ledger.json", "sch_size": size, "sch_k": 12, "sch_n_min": 2, "sch_q50_min": 2,
            "sch_iqr_max": 20, "sch_never_max": 0.3, "sch_pre": 2, "sch_post": 2, "sch_min_vsol": 40.0, "sch_min_bots": 3, "sch_min_buyers": 3,
            "sch_keep_bag": 0.5, "sch_min_pct": 1.0, "sch_max_fills": 150, "sch_fee_cap": 0.3, "sch_loss_cap": 0.15, "sch_stop_mean": -2.0,
            "sch_stop_after": 60, "sch_stop_tx": 110, "sch_stop_hours": 2.0}


def keys():
    k = state("log")
    del k["sch"]
    return k


LEDGER = {"ok": True, "path": "/root/dip/sch_ledger.json", "wallets": 812, "pass_rule": 640, "built": "2026-12-07T21:04:00Z", "days": 3,
          "first_day": "12-04", "last_day": "12-06", "rule": {"n_min": 2, "q50_min": 2, "iqr_max": 20, "never_max": 0.3},
          "rows_sha256": "5c0e9d2b1f4a7c3e8d6b0a9f1e2d3c4b5a69788f7e6d5c4b3a2918f7e6d5c4b3"}


def run_start(g, t):
    g.rec({"ev": "run_start", "t": t, "live": True, "loss_cap": 500000000,
           "limits": {"kill_switch": 500000000, "per_buy_cap": 1050000000, "presend_fee_budget_24h": 2000000000, "profit_lock": {"frac": 0.3, "min_sol": 1.0}},
           "presend": {"drop": 0.12, "exit_slots": 5, "size_sol": 0.85, "sl": 0.2, "tp": 0.2, "whale_pct": 6.0, "window_slots": 10},
           "presend_live": {"drop": 0.12, "dry": False, "exit_ms": 125, "exit_slots": 5, "fail_fee": 5110, "fee_budget": 2000000000, "k": 12,
                            "ledger_control": "/root/dip/ledger_control_r127.json", "size": 850000000, "spend": 850000000, "tp": 0.2, "sl": 0.2}})


ROLES = ["normal"] * 6 + ["insider"] * 3 + ["creator"]
SKIPS = ["sch_bag"] * 5 + ["sch_curve"] * 4 + ["sch_bots"] * 3 + ["sch_buyers"] * 3 + ["sch_blocklist", "sch_dedupe", "sch_blocked_armed"]


class Sch:
    """the engine's SCH counters (one session) as the records go out"""

    def __init__(self):
        self.would = 0
        self.role = {}
        self.skips = {}
        self.ended = 0
        self.ends = {}
        self.d50 = 0
        self.wsold = 0
        self.fills = 0
        self.paper = [0.0, 0.0]
        self.pn = [0, 0]
        self.days = {}
        self.blocked = {}
        self.live = {"arms": 0, "open": 0, "not_armed": {}, "tries": 0, "lands": 0, "failed": 0, "fee_failed": 0, "fee_today": 0, "fills": 0,
                     "exits": {}, "closed": 0, "unsold": 0, "realized": 0, "realized_n": 0, "superseded": 0}
        self.t_on = None


def cand(g, slot):
    w = g.b58()
    n = g.rnd.randint(2, 9)
    q25 = g.rnd.randint(3, 30)
    q50 = q25 + g.rnd.randint(1, 8)
    q75 = q50 + g.rnd.randint(1, 10)
    led = [n, float(q25), float(q50), float(q75), round(g.rnd.choice([0.0, 0.0, 0.1, 0.2]), 2)]
    a = slot + max(1, q25 - 2)
    e = slot + q75 + 2
    sig = g.b58(88)
    return {"mint": g.b58(44, "pump"), "wallet": w, "role": g.rnd.choice(ROLES), "cross": {"slot": slot, "idx": g.rnd.randint(1, 600), "j": 0,
            "bag_pct": round(g.rnd.uniform(3.0, 9.0), 4), "sig": sig}, "ledger": led, "a": a, "e": e}


def gates(g):
    return {"bag_pct": round(g.rnd.uniform(1.5, 8.0), 4), "bag_kept": round(g.rnd.uniform(0.6, 1.0), 4), "vsol": r6(g.rnd.uniform(41, 95)),
            "bots": g.rnd.randint(3, 9), "buyers": g.rnd.randint(3, 14), "blocklist": None}


def t2_gates(g):
    return {"young_age": False, "age": g.rnd.randint(20, 900), "lone_whale": False, "buyers_lw": g.rnd.randint(2, 12), "cr": None, "wh_loss": None,
            "holder_loss": None, "mint_ledger": None, "fresh": 0.0, "fresh_n": 0, "fresh_skip": None, "breaker": False, "reactive_or_position": False}


def would_arm(g, S, t, slot, mode, w=None, not_armed=None):
    c = cand(g, slot - g.rnd.randint(4, 20))
    c["a"] = slot
    S.would += 1
    S.role[c["role"]] = S.role.get(c["role"], 0) + 1
    g.sid += 1
    sid = g.sid
    o = {"ev": "presend_sch_would_arm", "name": "SCH", "mode": mode, "sid": sid, "mint": c["mint"], "wallet": c["wallet"], "role": c["role"],
         "cross": c["cross"], "ledger": c["ledger"], "a": c["a"], "e": c["e"], "check_slot": slot, "arm_slot": slot, "gates": gates(g),
         "t2_gates": t2_gates(g), "w": w, "not_armed": not_armed, "lim0": 4.1e-8, "t": t}
    g.rec(o)
    return sid, c


def window_end(g, S, t, sid, c, mode, w=None, live_end=None, live_fill=None, fill=None, d50=None, msol=None):
    """the would-window's end: W's sells, the would-fill and its paper at 0.1 SOL and the T2 size (0.85)"""
    rnd = g.rnd
    fill = rnd.random() < 0.55 if fill is None else fill
    d50 = rnd.random() < 0.62 if d50 is None else d50
    a, e = c["a"], c["e"]
    ws = a + rnd.randint(0, max(0, e - a)) if d50 else e + rnd.randint(1, 30)
    sell = {"slot": ws, "idx": rnd.randint(1, 500), "tok": rnd.randint(10**13, 6 * 10**13), "pct_supply": round(rnd.uniform(1, 6), 4),
            "pct_bag": round(rnd.uniform(52, 100), 4), "sol": round(rnd.uniform(1, 9), 6), "slots_after_cross": ws - c["cross"]["slot"], "in_window": a <= ws <= e}
    end_why = "w_sold" if d50 else rnd.choice(["quiet", "expired", "expired", "superseded"])
    end_slot = ws if d50 else (e if end_why == "expired" else a + rnd.randint(5, max(5, e - a)))
    k = 12
    if fill:
        fs = a + rnd.randint(0, max(0, min(ws, e) - a))
        slots = fs - a + 1
        pct = (msol if msol is not None else rnd.gauss(2.6, 7.0)) / 100.0  # the exit's move on the fill
        why = "tp" if pct >= 0.2 else ("sl" if pct <= -0.2 else "timer")
        papers = []
        for size in (0.1, 0.85):
            gross = size * pct
            bill = TIP + 2 * FEE + (k * slots - 1) * FEE
            papers.append({"size": size, "gross": r6(gross), "net": r6(gross - bill), "bill": r6(bill), "slots": slots, "tries": k * slots,
                           "exit_slot": fs + 3, "hold": 3, "why": why, "pmin": round(1 + min(pct, 0) - 0.02, 4), "untradeable": False})
        wf = {"slot": fs, "idx": rnd.randint(1, 600), "j": 0, "p": 3.6e-8, "ref": 4.1e-8, "lim": 3.608e-8, "drop_pct": 12.2, "trader": g.b58(),
              "by_w": False, "buy": False, "sol": rnd.randint(10**9, 6 * 10**9), "tok": rnd.randint(10**13, 6 * 10**13), "vsol": rnd.randint(40 * 10**9, 90 * 10**9),
              "sig": g.b58(88)}
    else:
        slots = max(1, min(end_slot, e) - a + 1)
        papers = [{"size": s, "gross": 0.0, "net": r6(-k * slots * FEE), "bill": r6(k * slots * FEE), "slots": slots, "tries": k * slots, "exit_slot": None,
                   "hold": None, "why": None, "pmin": None, "untradeable": False} for s in (0.1, 0.85)]
        wf = None
    o = {"ev": "presend_sch_window_end", "name": "SCH", "mode": mode, "sid": sid, "w": w, "mint": c["mint"], "wallet": c["wallet"], "role": c["role"],
         "cross_slot": c["cross"]["slot"], "a": a, "e": e, "arm_slot": a, "ledger": c["ledger"], "end": {"why": end_why, "slot": end_slot}, "live_end": live_end,
         "others": rnd.randint(1, 20), "quiet_stop": end_why == "quiet", "w_sell": sell, "w_sold_in_window": sell["in_window"],
         "w_d50": sell if d50 else None, "w_d50_in_window": d50, "w_first_sell": sell, "would_fill": wf, "paper": papers[0], "paper_t2": papers[1],
         "overlap": None, "t2_gates": t2_gates(g), "gates": gates(g), "crowdexit": {"n": rnd.randint(0, 6), "at": "arm"}, "live_fill": live_fill, "t": t}
    g.rec(o)
    S.ended += 1
    S.ends[end_why] = S.ends.get(end_why, 0) + 1
    S.d50 += d50
    S.wsold += sell["slot"] <= e
    day = "12-08"
    d = S.days.setdefault(day, {"ended": 0, "fills": 0, "net": 0.0, "net_t2": 0.0})
    d["ended"] += 1
    if fill:
        S.fills += 1
        d["fills"] += 1
    for z in (0, 1):
        S.paper[z] += papers[z]["net"]
        S.pn[z] += 1 if fill else 0
    d["net"] = r6(d["net"] + papers[0]["net"])
    d["net_t2"] = r6(d["net_t2"] + papers[1]["net"])


def skip(g, S, t, slot):
    c = cand(g, slot - g.rnd.randint(4, 20))
    why = g.rnd.choice(SKIPS)
    S.skips[why] = S.skips.get(why, 0) + 1
    o = {"ev": "presend_sch_skip", "name": "SCH", "mint": c["mint"], "wallet": c["wallet"], "role": c["role"], "why": why, "cross": c["cross"],
         "ledger": c["ledger"], "a": slot, "e": c["e"], "check_slot": slot, "gates": gates(g), "t": t}
    if why == "sch_blocked_armed":
        o["armed"] = {"w": 900 + S.would, "kind": "t2"}
        S.blocked["t2"] = S.blocked.get("t2", 0) + 1
    g.rec(o)


def dump(g, t):
    """the detector's dump record (core's clock in a journal: every real run writes many)"""
    g.rec({"ev": "dump", "mint": g.b58(44, "pump"), "slot": SLOT0 + (t - T0) // 400_000_000, "idx": g.rnd.randint(1, 900), "drop_pct": round(g.rnd.uniform(6, 30), 2),
           "sell": round(g.rnd.uniform(1, 8), 3), "pass": False, "t": t})


def status(g, S, t, mode, held=False, budget=None, budget_what=None):
    dump(g, t - 1000)
    hours = (t - S.t_on) / 3.6e12
    per_day = S.would / hours * 24 if hours > 0.05 else 0.0
    inw = S.d50 / S.ended if S.ended else 0.0
    m = S.paper[1] / S.pn[1] * 1e3 if S.pn[1] else 0.0
    nf = S.pn[1]
    g.rec({"ev": "sch_status", "name": "SCH", "mode": mode, "held": held, "budget": budget, "budget_what": budget_what, "ledger": LEDGER,
           "crossings": S.would * 9 + 40, "ledger_crossings": S.would + sum(S.skips.values()), "cands": S.would + sum(S.skips.values()), "pending": 1,
           "would_arms": S.would, "would_role": S.role, "skips": S.skips, "blocked": S.blocked, "open": 1, "ended": S.ended, "ends": S.ends,
           "w_d50_in": S.d50, "w_sold_in": S.wsold, "would_fills": S.fills, "paper": {"net": r6(S.paper[0]), "n": S.pn[0], "size": 0.1},
           "paper_t2": {"net": r6(S.paper[1]), "n": S.pn[1]}, "days": S.days,
           "stage0": {"arms_per_day": round(per_day, 4), "arms_ok": 300 <= per_day <= 400, "w_in_window": round(inw, 4), "w_in_ok": inw >= 0.55,
                      "paper_msol_per_fill_t2": round(m, 4), "paper_ok": nf >= 150 and m >= 12.4 and S.paper[1] > 0, "would_fills": nf, "model_msol": 24.8},
           "live": dict(S.live), "keys": keys(), "t": t})


def log_phase(g, S, hold_first):
    """0 .. 3 h: SCH in log (would-arms every ~257 s = 336 / day), skips, the status every 10 min"""
    t = T0 + 4 * 10**9
    if hold_first:
        g.rec({"ev": "presend_live_ledger_mode", "ok": False, "key": "sch", "err": "held", "kept": "log", "dip69": True,
               "path": "/root/dip/ledger_control_r127.json", "t": t})
    g.rec({"ev": "presend_live_ledger_mode", "ok": True, "dip69": {"sch": state("log")}, "was": {"dip69": {"sch": state("off")}},
           "path": "/root/dip/ledger_control_r127.json", "t": t + 1000})
    g.rec(dict(LEDGER, ev="sch_ledger", t=t + 2 * 10**9))
    S.t_on = T0 + 5 * 10**9
    step = 257 * 10**9
    next_status = T0 + 600 * 10**9
    pending = []
    for i in range(42):
        ta = T0 + 30 * 10**9 + i * step
        slot = SLOT0 + (ta - T0) // 400_000_000
        while next_status <= ta:
            for x in [p for p in pending if p[0] <= next_status]:
                window_end(g, S, *x[1:])
                pending.remove(x)
            status(g, S, next_status, "log", held=hold_first)
            next_status += 600 * 10**9
        for x in [p for p in pending if p[0] <= ta]:
            window_end(g, S, *x[1:])
            pending.remove(x)
        if i % 3 == 1:
            skip(g, S, ta - 40 * 10**9, slot - 100)
        sid, c = would_arm(g, S, ta, slot, "log")
        pending.append((ta + 25 * 10**9, ta + 25 * 10**9, sid, c, "log"))
    for x in pending:
        window_end(g, S, *x[1:])
    end = T0 + 3 * 3600 * 10**9
    status(g, S, end, "log", held=hold_first)
    return end


def main(d):
    # ---- the log fixture
    g = Gen(69)
    S = Sch()
    run_start(g, T0)
    log_phase(g, S, False)
    with open(os.path.join(d, "sch_log.jsonl"), "w") as f:
        f.write("\n".join(g.out) + "\n")
    # ---- the live fixture: HELD at the first read, log -> live at +3 h
    g = Gen(69)
    S = Sch()
    run_start(g, T0)
    t = log_phase(g, S, True) + 30 * 10**9
    g.rec({"ev": "presend_live_ledger_mode", "ok": True, "dip69": {"sch": state("live")}, "was": {"dip69": {"sch": state("log")}},
           "path": "/root/dip/ledger_control_r127.json", "t": t})
    w = 40
    fee_failed = 0
    # (live, not armed, fill msol at the exit, realized lamports, rent back)
    plan = [("arm", None, 8.0, 7_412_000), ("arm", None, -14.0, -15_088_000), ("not", "blocked_position", None, None), ("t2", None, None, None),
            ("arm", None, None, None), ("arm", None, 23.0, 21_904_000), ("not", "breaker", None, None)]
    for j, (what, why, msol, pnl) in enumerate(plan):
        t += 300 * 10**9
        slot = SLOT0 + (t - T0) // 400_000_000
        if what == "t2":  # a T2 window (untagged) between them: its fill counts as T2's
            w += 1
            mint = g.b58(44, "pump")
            g.rec({"ev": "presend_live_arm", "w": w, "mint": mint, "en_slot": slot + 10, "k": 12, "spend": 850000000, "drop": 0.12, "dry": False,
                   "trig": {"mint": mint, "wallet": g.b58(), "pct": 7.4, "sol": 3100000000, "vsol": 52000000000, "slot": slot, "idx": 120, "sig": g.b58(88)}, "t": t})
            g.rec({"ev": "presend_attempt", "w": w, "mint": mint, "path": "speedlanding-ps", "sig": "T2A1", "slot": slot + 1, "deadline": slot + 2,
                   "spend": 850000000, "tip": 1000000, "dry": False, "t": t + 400_000_000})
            g.rec({"ev": "presend_attempt_land", "w": w, "sig": "T2A1", "path": "speedlanding-ps", "res": "ok", "fee": 0, "ack": 200,
                   "t": t + 800_000_000, "t_send": t + 400_000_000})
            g.rec({"ev": "presend_live_fill", "w": w, "n": 1, "mint": mint, "sig": g.b58(88), "slot": slot + 1, "idx": 210, "t": t + 800_000_000,
                   "tokens": 15_000_000_000_000, "sol_in": 839_506_172, "fee": 10_500, "tip": 1_000_000, "path": "speedlanding-ps", "client": "HarmonicAgave",
                   "spend": 850000000, "tx_behind": 24, "slots_after_trigger": 1, "slots_after_send": 0})
            g.rec({"ev": "presend_live_disarm", "w": w, "mint": mint, "why": "filled", "t": t + 900_000_000})
            g.rec({"ev": "presend_live_exit", "w": w, "mint": mint, "pid": 100 + j, "round": 1, "why": "time-ms", "t": t + 2_000_000_000})
            g.rec({"ev": "presend_live_close", "w": w, "mint": mint, "pid": 100 + j, "result": "sold", "exit_why": "time-ms", "spend": 850000000,
                   "sol_in_curve": 839_506_172, "sol_out_curve": 861_000_000, "sell_land": [slot + 7, 30, t + 2_400_000_000, 861_000_000], "t": t + 2_400_000_000})
            g.rec({"ev": "presend_live_realized", "w": w, "mint": mint, "pid": 100 + j, "pnl": 19_204_000, "src": "tx", "t": t + 3_000_000_000})
            g.rec({"ev": "presend_live_ata_close", "mint": mint, "ok": True, "delta": 2_039_280, "fee": 5020, "t": t + 3_500_000_000})
            continue
        if what == "not":
            S.live["not_armed"][why] = S.live["not_armed"].get(why, 0) + 1
            sid, c = would_arm(g, S, t, slot, "live", None, why)
            window_end(g, S, t + 25 * 10**9, sid, c, "live", fill=False)
            continue
        w += 1
        sid, c = would_arm(g, S, t, slot, "live", w, None)
        mint = c["mint"]
        S.live["arms"] += 1
        g.rec({"ev": "presend_live_arm", "kind": "sch", "w": w, "mint": mint, "en_slot": c["e"], "k": 12, "spend": 100000000, "drop": 0.12, "lim0": 3.6e-8,
               "dry": False, "sch": {"sid": sid, "wallet": c["wallet"], "role": c["role"], "cross_slot": c["cross"]["slot"], "a": c["a"], "e": c["e"],
                                     "ledger": c["ledger"]}, "t": t + 1000})
        n_fail = 5 + 3 * j
        for k in range(n_fail):  # failed tries: the limit not met (6042), each one's fee
            sig = "SCHF%d_%d" % (w, k)
            g.rec({"ev": "presend_attempt", "kind": "sch", "w": w, "mint": mint, "path": "speedlanding-ps", "sig": sig, "slot": slot + k // 12,
                   "deadline": slot + k // 12 + 1, "spend": 100000000, "tip": 200000, "dry": False, "t": t + 2_000_000 + k * 30_000_000})
            g.rec({"ev": "presend_attempt_land", "kind": "sch", "w": w, "sig": sig, "path": "speedlanding-ps", "res": "6042", "fee": 5110, "ack": 200,
                   "t": t + 400_000_000 + k * 30_000_000, "t_send": t + 2_000_000 + k * 30_000_000})
            fee_failed += 5110
        S.live["tries"] += n_fail
        S.live["lands"] += n_fail
        S.live["failed"] += n_fail
        if msol is None:  # W sold: no fill, the window ends
            g.rec({"ev": "presend_live_disarm", "kind": "sch", "w": w, "mint": mint, "why": "w_sold", "sch": {"sid": sid, "wallet": c["wallet"],
                   "cross_slot": c["cross"]["slot"], "a": c["a"], "e": c["e"], "others": 7}, "t": t + 1_500_000_000})
            window_end(g, S, t + 25 * 10**9, sid, c, "live", w=w, live_end="w_sold", fill=False, d50=True)
            continue
        fsig = "SCHFILL%d" % w
        g.rec({"ev": "presend_attempt", "kind": "sch", "w": w, "mint": mint, "path": "flashblock-ps", "sig": fsig, "slot": slot + 2, "deadline": slot + 3,
               "spend": 100000000, "tip": 200000, "dry": False, "t": t + 900_000_000})
        g.rec({"ev": "presend_attempt_land", "kind": "sch", "w": w, "sig": fsig, "path": "flashblock-ps", "res": "ok", "fee": 0, "ack": 200,
               "t": t + 1_200_000_000, "t_send": t + 900_000_000})
        S.live["tries"] += 1
        S.live["lands"] += 1
        tb = [31, 58, None, None, 77][j] if j < 5 else 44
        g.rec({"ev": "presend_live_fill", "kind": "sch", "w": w, "n": n_fail + 1, "mint": mint, "sig": g.b58(88), "slot": slot + 2, "idx": 140 + j,
               "t": t + 1_200_000_000, "tokens": 1_800_000_000_000, "sol_in": 98_765_432, "fee": 10_500, "tip": 200_000, "path": "flashblock-ps",
               "client": "AgaveBam", "spend": 100000000, "tx_behind": tb, "slots_after_trigger": 2, "slots_after_send": 0,
               "sch": {"name": "SCH", "sid": sid, "wallet": c["wallet"], "cross_slot": c["cross"]["slot"], "a": c["a"], "e": c["e"], "slots_into_window": 2,
                       "tx_behind": tb, "trig": {"slot": slot + 2, "idx": 100 + j, "src": "tape"}, "w_sold_before": False, "lim": 3.6e-8, "fee": 10_500,
                       "tip": 200_000, "path": "flashblock-ps", "spend": 100000000}})
        S.live["fills"] += 1
        g.rec({"ev": "presend_live_disarm", "kind": "sch", "w": w, "mint": mint, "why": "filled", "sch": {"sid": sid, "wallet": c["wallet"],
               "cross_slot": c["cross"]["slot"], "a": c["a"], "e": c["e"], "others": 4}, "t": t + 1_300_000_000})
        ew = "tp" if msol >= 20 else ("sl" if msol <= -12 else "time-ms")
        g.rec({"ev": "presend_live_exit", "kind": "sch", "w": w, "mint": mint, "pid": 200 + j, "round": 1, "why": ew, "t": t + 3_000_000_000})
        S.live["exits"][ew] = S.live["exits"].get(ew, 0) + 1
        out = int(98_765_432 * (1 + msol / 100))
        g.rec({"ev": "presend_live_sell_land", "kind": "sch", "w": w, "mint": mint, "pid": 200 + j, "round": 1, "sol": out, "fee": 605_000,
               "slot": slot + 9, "idx": 12, "t": t + 3_400_000_000})
        g.rec({"ev": "presend_live_close", "kind": "sch", "w": w, "mint": mint, "pid": 200 + j, "result": "sold", "exit_why": ew, "spend": 100000000,
               "sol_in_curve": 98_765_432, "sol_out_curve": out, "sell_land": [slot + 9, 12, t + 3_400_000_000, out], "t": t + 3_400_000_000})
        S.live["closed"] += 1
        g.rec({"ev": "presend_live_realized", "kind": "sch", "w": w, "mint": mint, "pid": 200 + j, "pnl": pnl, "src": "tx",
               "sch": {"sid": sid, "spend": 100000000}, "t": t + 4_000_000_000})
        S.live["realized"] += pnl
        S.live["realized_n"] += 1
        g.rec({"ev": "presend_live_ata_close", "mint": mint, "ok": True, "delta": 2_039_280, "fee": 5020, "t": t + 4_500_000_000})
        window_end(g, S, t + 25 * 10**9, sid, c, "live", w=w, live_end="filled", live_fill={"slot": slot + 2, "idx": 140 + j, "tx_behind": tb,
                   "tokens": 1_800_000_000_000, "sol_in": 98_765_432}, fill=True, d50=True, msol=msol)
    S.live["fee_failed"] = fee_failed
    S.live["fee_today"] = fee_failed
    status(g, S, T0 + 4 * 3600 * 10**9, "live")
    with open(os.path.join(d, "sch_live.jsonl"), "w") as f:
        f.write("\n".join(g.out) + "\n")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else os.path.dirname(os.path.abspath(__file__)))
