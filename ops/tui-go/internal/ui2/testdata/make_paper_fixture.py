#!/usr/bin/env python3
"""The dipmon v2 dip70 PAPER fixtures (the engine's new paper per arm; SYNTHETIC: no journal has its records yet). Record shapes
from sniper-dip70/ops/paper/PAPER_RECORDS.md (paper_model, paper_window, paper_pair, paper_status with THE COMMON PER-ARM SHAPE,
paper_drift), the owner's bar as sniper-dip70 src/paper_win.rs bar() computes it; the numbers made up (seeded, the same every time):
  paper_live.jsonl  2 h of T2 and RA live (T2 every 100 s: 72 windows, RA every 300 s: 24, about half filled; the live records as
                    the engine writes them, so v1's NET counts them) with the T2 shadow's row c records (the OLD paper), every window's
                    paper_window when it settles, a paper_pair once its live outcome is final, paper_status every 60 s (the sums of the
                    windows / pairs before it, the bar once 10 windows had a crossing), and ONE drift excursion of T2: live falls behind
                    the paper (windows 24-41) until the bar fails (paper_drift alarm on, T2 trust "drift"), then catches up (alarm off)
  paper_log.jsonl   1 h: T2 live (6 windows, 2 fills: its bar not judged yet), the log arms MH1 (borrowed landing, with its OLD
                    presend_live_mh1 paper records too), HM1 (rough, 3 blocked windows), ZZ9 (kind "zz9": an arm no monitor has code
                    for), LR1 (unsupported; its OLD lr1_decision / lr1_paper records too) and GD (unsupported, 2 windows); dropped 2 from
                    +30 min; a refused paper_model (v3, sha mismatch) at +40 min (v2 stays in use)
  paper_switch.jsonl 100 min, arms switched from log to live mid-run (the owner's r128 case, 8 Dec): T2 live all along (a window every
                    10 min: its numbers stay the engine's); MC1 in LOG 0-40 min (80 would-windows, a big paper) then LIVE 40-100 min
                    (live records "kind": "mc1", 60 windows: live close to their paper); PF1 / PF2 = ONE arm: PF1 log 0-30 min (kind
                    "pf1"), live on the lean profile 30-55 (dip70a names those windows "pf2"; the live records' kind stays "pf1"),
                    back to log 55-70 (kind "pf1"), live again 70-100 (two live segments). paper_status as the engine writes it
                    (src/paper_online.rs status(): ONE paper_sol over the log AND the live windows, live_sol and the bar over the
                    paired live windows only, the mode sticks at live, PF2's trust "unverified")
    python3 make_paper_fixture.py [DIR]      (--timeline: print T2's bar per status)"""
import json
import math
import os
import random
import sys

T0 = 1796720400 * 10**9  # 8 Dec 2026 2:10 PM PKT
SLOT0 = 478750000
FAIL_FEE = 5110
RENT = 2_039_280
BILL = 12 * 2 * FAIL_FEE  # the paper's failed-try bill of a window (lamports)
SHA = "e3b351de2cad"
SHA_FULL = "e3b351de2cad4f0e9b8a7c6d5e4f3a2b1c0d9e8f7a6b5c4d3e2f1a0b9c8d7e6f"
B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
WHY_LR1 = ("reactive arm (sends after the trigger): LM-v2 has no reactive landing set (our landing after a trigger we react to was "
           "never measured)")
WHY_GD = ("buys on the PumpSwap pool after graduation: the paper replays the bonding curve only (no PumpSwap pool curve in the tape "
          "replay yet)")


def slot_of(t):
    return SLOT0 + (t - T0) // 400_000_000


class Gen:
    def __init__(self, seed):
        self.rnd = random.Random(seed)
        self.ev = []

    def b58(self, n=44, suffix=""):
        return "".join(self.rnd.choice(B58) for _ in range(n - len(suffix))) + suffix

    def rec(self, o, t=None):
        self.ev.append((o["t"] if t is None else t, len(self.ev), json.dumps(o, separators=(",", ":"))))

    def write(self, path):
        self.ev.sort(key=lambda x: (x[0], x[1]))
        with open(path, "w") as f:
            f.write("\n".join(x[2] for x in self.ev) + "\n")


def run_start(g, rearm):
    pl = {"drop": 0.12, "dry": False, "exit_ms": 125, "exit_slots": 5, "fail_fee": FAIL_FEE, "fee_budget": 2000000000, "k": 12,
          "size": 850000000, "spend": 850000000, "tp": 0.2, "sl": 0.2}
    if rearm:
        pl["rearm"] = {"on": True, "spend": 750000000, "gap": 20, "wait_slots": 3, "quiet_stop": "5:2"}
    g.rec({"ev": "run_start", "t": T0, "live": True, "loss_cap": 500000000,
           "limits": {"kill_switch": 500000000, "per_buy_cap": 1050000000, "presend_fee_budget_24h": 2000000000, "profit_lock": {"frac": 0.3, "min_sol": 1.0}},
           "presend": {"drop": 0.12, "exit_slots": 5, "size_sol": 0.85, "sl": 0.2, "tp": 0.2, "whale_pct": 6.0, "window_slots": 10},
           "presend_live": pl})


def model_ok(g, t):
    g.rec({"ev": "paper_model", "ok": True, "path": "/root/dip/paper_model_v2.json", "version": "v2", "sha256": SHA_FULL, "scheme": ["rb", "flb"],
           "offset_mode": "ratio", "fit_runs": ["r%d" % r for r in range(117, 127)], "kinds": ["rearm", "t2"], "cells": 23, "sell_sets": 17,
           "dead_lanes": True, "sell_by_buy_idx": True, "sell_by_slot_pos": True, "tpsl": {"tp": 0.2, "sl": 0.2}, "t": t})


# ------------------------------------------------------------------------------------------------------------- live windows

class Win:
    """one window: the paper's numbers (lamports) and live's outcome"""

    def __init__(self, arm, name, mode, w, mint, t):
        self.arm, self.name, self.mode, self.w, self.mint, self.t = arm, name, mode, w, mint, t
        self.has_c, self.f, self.cond, self.e_net, self.sigma, self.sgn = False, 0.0, None, 0.0, 0.0, None
        self.filled, self.live, self.tx = False, 0, None
        self.settle_t = t + 10 * 10**9
        self.pair_t = t + 12 * 10**9
        self.weight, self.why = 1.0, None
        self.unsupported = None


def live_records(g, W, kind, nfail, spend, sol_in, pid, path, client):
    """the engine's live records of a window (T2: no kind, RA: "rearm"); live net = realized + rent back - the failed tries' fees"""
    k = {"kind": kind} if kind else {}
    t, slot = W.t, slot_of(W.t)
    sig = g.b58(88)
    arm = dict(k, ev="presend_live_arm", w=W.w, mint=W.mint, en_slot=slot + 10, k=12, spend=spend, drop=0.12, dry=False, t=t)
    if kind == "rearm":
        arm["dump"] = {"sig": sig, "seller": g.b58(), "pct": 7.1, "sol": 2_400_000_000, "slot": slot - 3, "t": t - 1_200_000_000, "drop_pct": 15.2,
                       "idx": 300, "j": 0}
        arm["gap"] = 20
    else:
        arm["trig"] = {"mint": W.mint, "wallet": g.b58(), "pct": 7.4, "sol": 3_100_000_000, "vsol": 52_000_000_000, "slot": slot, "idx": 120, "sig": sig}
    g.rec(arm)
    for j in range(nfail):
        s = "%sF%d_%d" % ((kind or "t2").upper(), W.w, j)
        g.rec(dict(k, ev="presend_attempt", w=W.w, mint=W.mint, path=path, sig=s, slot=slot + j // 12, deadline=slot + j // 12 + 1, spend=spend,
                   tip=1000000, dry=False, t=t + 2_000_000 + j * 30_000_000))
        g.rec(dict(k, ev="presend_attempt_land", w=W.w, sig=s, path=path, res="6042", fee=FAIL_FEE, ack=200, t=t + 400_000_000 + j * 30_000_000,
                   t_send=t + 2_000_000 + j * 30_000_000))
    if not W.filled:
        g.rec(dict(k, ev="presend_live_disarm", w=W.w, mint=W.mint, why="expired", t=t + 4_500_000_000))
        W.live = -nfail * FAIL_FEE
        return sig
    fs = "%sOK%d" % ((kind or "t2").upper(), W.w)
    g.rec(dict(k, ev="presend_attempt", w=W.w, mint=W.mint, path=path, sig=fs, slot=slot + 1, deadline=slot + 2, spend=spend, tip=1000000, dry=False,
               t=t + 400_000_000))
    g.rec(dict(k, ev="presend_attempt_land", w=W.w, sig=fs, path=path, res="ok", fee=0, ack=200, t=t + 800_000_000, t_send=t + 400_000_000))
    g.rec(dict(k, ev="presend_live_fill", w=W.w, n=nfail + 1, mint=W.mint, sig=g.b58(88), slot=slot + 1, idx=210, t=t + 800_000_000,
               tokens=15_000_000_000_000, sol_in=sol_in, fee=10_500, tip=1_000_000, path=path, client=client, spend=spend, tx_behind=W.tx,
               slots_after_trigger=1, slots_after_send=0))
    g.rec(dict(k, ev="presend_live_disarm", w=W.w, mint=W.mint, why="filled", t=t + 900_000_000))
    g.rec(dict(k, ev="presend_live_exit", w=W.w, mint=W.mint, pid=pid, round=1, why="time-ms", t=t + 2_000_000_000))
    pnl = W.live - RENT + nfail * FAIL_FEE
    out = sol_in + pnl
    g.rec(dict(k, ev="presend_live_close", w=W.w, mint=W.mint, pid=pid, result="sold", exit_why="time-ms", spend=spend, sol_in_curve=sol_in,
               sol_out_curve=out, sell_land=[slot + 7, 30, t + 2_400_000_000, out], t=t + 2_400_000_000))
    g.rec(dict(k, ev="presend_live_realized", w=W.w, mint=W.mint, pid=pid, pnl=pnl, src="tx", t=t + 3_000_000_000))
    g.rec({"ev": "presend_live_ata_close", "mint": W.mint, "ok": True, "delta": RENT, "fee": 5020, "t": t + 3_500_000_000})
    return sig


def shadow_records(g, W, sw, sig):
    """the T2 shadow on the same trigger (the OLD paper: row c's exit after the tip + 2 tx, its armed slots)"""
    g.rec({"ev": "presend_arm", "w": sw, "mint": W.mint, "sig": sig, "slot": slot_of(W.t), "rows": {"a": "armed", "b": "armed", "c": "armed"},
           "t": W.t + 5_000_000})
    filled = W.f >= 0.5 and W.cond is not None
    if filled:
        g.rec({"ev": "presend_fill", "w": sw, "mint": W.mint, "row": "c", "entry": {"sol_in": 839506172.0}, "s_in": slot_of(W.t) + 1}, W.t + 900_000_000)
        net = W.cond / 1e9
        g.rec({"ev": "presend_exit", "w": sw, "mint": W.mint, "row": "c", "net_cheap": round(net - 0.0006, 9), "pnl": round(net + 0.0004, 9), "why": "time"},
              W.t + 2_100_000_000)
    g.rec({"ev": "presend_disarm", "w": sw, "mint": W.mint, "rows": {"c": {"armed": True, "filled": filled, "slots": 2}}, "why": "filled" if filled else "expired"},
          W.t + 4_600_000_000)


def paper_window(g, W):
    o = {"ev": "paper_window", "arm": W.arm, "name": W.name, "mode": W.mode, "w": W.w, "mint": W.mint, "model": "v2", "sha": SHA}
    if W.unsupported:
        o.update({"paper": "unsupported", "why": W.unsupported, "t": W.settle_t})
        g.rec(o)
        return
    sl = slot_of(W.t)
    o.update({"paper": "ok", "crossings": [[sl + 1, 212]] if W.has_c else [], "tries": 24, "tries_dead": 0, "f": round(W.f, 4),
              "e_net": round(W.e_net, 1), "cond_net": None if W.cond is None else round(W.cond, 1), "bill": float(BILL), "sigma": round(W.sigma, 1),
              "cell": "%s|r2|f1" % W.arm, "landing": "own" if W.arm in ("t2", "rearm", "hm1", "zz9") else "borrowed:*|*|*",
              "sells": "own" if W.arm in ("t2", "rearm") else "borrowed", "exit": {"kind": "time-ms", "ms": 125}, "tpsl": [0.2, 0.2],
              "asserts": ["holder_floors", "own_balance", "slot"], "caps": {"weight": W.weight, "why": W.why},
              "src": "tries" if W.mode == "live" else "dry_sender", "t": W.settle_t})
    g.rec(o)


def paper_pair(g, W):
    g.rec({"ev": "paper_pair", "arm": W.arm, "name": W.name, "w": W.w, "mint": W.mint,
           "live": {"filled": W.filled, "net": W.live, "tx_behind": W.tx if W.filled else None},
           "paper": {"f": round(W.f, 4), "cond_net": None if W.cond is None else round(W.cond, 1), "e_net": round(W.e_net, 1), "sigma": round(W.sigma, 1)},
           "t": W.pair_t})


def make_live_win(g, arm, name, w, t, i, drift_fn):
    """a live window: crossing, the paper's f / cond / e_net / sigma, and live's fill and net (drift_fn(i): live's offset)"""
    r = g.rnd
    W = Win(arm, name, "live", w, g.b58(44, "pump"), t)
    W.has_c = i % 6 != 5
    W.sigma = 8e6 + 6e6 * r.random()
    if not W.has_c:  # no crossing: neither the paper nor live can fill
        W.f, W.cond, W.e_net, W.filled = 0.0, None, -float(BILL), False
        return W
    fill = i % 2 == 0
    if i % 9 == 4:  # the paper and live disagree now and then (live fills a window the paper gave < 0.5, or misses one > 0.5)
        fill = not fill
        W.f = r.uniform(0.30, 0.45) if fill else r.uniform(0.55, 0.70)
    else:
        W.f = r.uniform(0.80, 0.97) if fill else r.uniform(0.03, 0.25)
    W.cond = r.gauss(22e6, 30e6) if fill else r.gauss(4e6, 6e6)
    W.e_net = W.f * W.cond - (1 - W.f) * BILL
    W.sgn = 0.86 + 0.07 * r.random()
    W.filled = fill
    if fill:  # live's net = the paper's expectation of the window, kept sign (drift_fn scales it: a stale landing model shows as a
        # shortfall, not a coin flip)
        W.live = int(W.cond * W.f * max(0.02, r.gauss(1.0, 0.08)) * drift_fn(i, W.cond))
        W.tx = r.randint(12, 60)
    return W


# ------------------------------------------------------------------------------------------------------------- the bar

def np_sign(x):
    return (x > 0) - (x < 0)


def bar_of(ws):
    """sniper-dip70 src/paper_win.rs bar() over the paired windows (the status's keys + the arm's numbers it judged)"""
    n = len(ws)
    n_c = sum(1 for w in ws if w.has_c)
    live_fills = sum(1 for w in ws if w.filled)
    paper_fills = sum(w.f for w in ws)
    live = sum(w.live for w in ws) / 1e9
    paper = sum(w.e_net for w in ws) / 1e9
    diff = paper - live
    tol = max(0.15, 0.2 * abs(live))
    total = abs(diff) <= tol
    sigma = math.sqrt(sum(w.sigma ** 2 for w in ws)) / 1e9
    z = diff / sigma if sigma > 0 else None
    both = [w for w in ws if w.filled and w.f >= 0.5 and w.cond is not None]
    same = sum(1 for w in both if np_sign(w.live) == np_sign(w.cond)) / len(both) if both else None
    sign_impl = sum(w.sgn for w in both) / len(both) if both else None
    hc = [w for w in ws if w.has_c]
    agree = sum(1 for w in hc if w.filled == (w.f >= 0.5)) / len(hc) if hc else None
    agree_impl = sum(max(w.f, 1 - w.f) for w in hc) / len(hc) if hc else None
    rl, rp = live_fills / n, paper_fills / n
    rate_rel = rp / rl - 1 if rl > 0 else None
    rate = None if rate_rel is None else abs(rate_rel) <= 0.15
    sign2 = None if same is None else same >= sign_impl - 0.05
    agree2 = None if agree is None else agree >= agree_impl - 0.05
    owner_total = total or abs(diff) <= 2 * sigma
    owner_ok = owner_total and sign2 is not False and agree2 is not False and rate is not False

    def r4(x):
        return None if x is None else round(x, 4)
    b = {"n": n, "total_ok": owner_total, "sign_ok": sign2, "agree_ok": agree2, "rate_ok": rate, "owner_ok": owner_ok, "z": r4(z),
         "same_sign": r4(same), "sign_ideal": r4(sign_impl), "agree": r4(agree), "agree_ideal": r4(agree_impl), "rate_rel": r4(rate_rel)}
    return b, n_c, {"live": live, "paper": paper, "diff": diff, "sigma": sigma, "z": z, "fills": live_fills}


def status_arm_live(name, kind, wins, pairs, landing="own"):
    """a live arm's paper_status entry: the settled live windows' paper, the paired windows' live, the bar (>= 10 with a crossing)"""
    paper = sum(w.e_net for w in wins) / 1e9
    sigma = math.sqrt(sum(w.sigma ** 2 for w in wins)) / 1e9
    a = {"name": name, "kind": kind, "mode": "live", "windows": len(wins), "would_fills": 0, "fills": sum(1 for w in pairs if w.filled),
         "paper_sol": round(paper, 6), "sigma_sol": round(sigma, 6), "live_sol": round(sum(w.live for w in pairs) / 1e9, 6),
         "paper_fills": round(sum(w.f for w in wins), 4), "blocked": 0, "saved_sol": None, "trust": "ok", "landing": landing, "bar": None, "drift": False}
    bar, n_c, nums = bar_of(pairs) if pairs else (None, 0, None)
    if bar is not None and n_c >= 10:
        a["bar"] = bar
        if not bar["owner_ok"]:
            a["trust"], a["drift"] = "drift", True
    return a, nums


def status_arm_log(name, kind, wins, trust, landing, blocked=0, saved=None):
    paper = sum(w.e_net * w.weight for w in wins) / 1e9
    sigma = math.sqrt(sum((w.sigma * w.weight) ** 2 for w in wins)) / 1e9
    return {"name": name, "kind": kind, "mode": "log", "windows": len(wins), "would_fills": round(sum(w.f * w.weight for w in wins), 4), "fills": 0,
            "paper_sol": round(paper, 6), "sigma_sol": round(sigma, 6), "live_sol": None, "paper_fills": 0, "blocked": blocked, "saved_sol": saved,
            "trust": trust, "landing": landing, "bar": None, "drift": False}


def unsupported(name, kind, n, why):
    return {"name": name, "kind": kind, "mode": "log", "windows": n, "trust": "unsupported", "why": why}


def status(g, t, arms, queue, dropped=0):
    g.rec({"ev": "paper_status", "model": "v2", "sha": SHA, "queue": queue, "dropped": dropped, "arms": arms, "t": t})


# ------------------------------------------------------------------------------------------------------------- paper_live.jsonl

def live_fixture(d, timeline):
    g = Gen(70)
    run_start(g, True)
    model_ok(g, T0 + 2 * 10**9)
    def drift_fn(i, cond):  # windows 24-41: live keeps a tenth of a winner and loses 2.5x on a loser; 44-66: it wins more than the paper
        if 24 <= i <= 41:
            return 0.1 if cond > 0 else 2.5
        if 44 <= i <= 66:
            return 1.8 if cond > 0 else 0.6
        return 1.0
    wins = []
    sw = 0
    for i in range(72):  # T2 every 100 s
        t = T0 + 20 * 10**9 + i * 100 * 10**9
        W = make_live_win(g, "t2", "T2", 1 + i, t, i, drift_fn)
        sig = live_records(g, W, None, 5 + i % 4, 850000000, 839_506_172, 100 + i, "speedlanding-ps", "HarmonicAgave")
        sw += 1
        shadow_records(g, W, sw, sig)
        paper_window(g, W)
        paper_pair(g, W)
        wins.append(W)
    for i in range(24):  # RA every 300 s
        t = T0 + 70 * 10**9 + i * 300 * 10**9
        W = make_live_win(g, "rearm", "RA", 500 + i, t, i + 1, lambda i, c: 1.0)
        live_records(g, W, "rearm", 4 + i % 3, 750000000, 740_740_740, 600 + i, "flashblock-ps", "AgaveBam")
        paper_window(g, W)
        paper_pair(g, W)
        wins.append(W)
    # paper_status every 60 s; a paper_drift when T2's bar flips (on, then off)
    drift_on = False
    for m in range(1, 121):
        t = T0 + m * 60 * 10**9
        arms = []
        for kind, name in (("t2", "T2"), ("rearm", "RA")):
            settled = [w for w in wins if w.arm == kind and w.settle_t <= t]
            paired = [w for w in wins if w.arm == kind and w.pair_t <= t]
            a, nums = status_arm_live(name, kind, settled, paired)
            arms.append(a)
            if kind == "t2" and a["bar"] is not None and a["drift"] != drift_on:
                drift_on = a["drift"]
                g.rec({"ev": "paper_drift", "arm": "t2", "name": "T2", "scope": "run", "alarm": drift_on, "n": a["bar"]["n"], "fills": nums["fills"],
                       "live_sol": round(nums["live"], 6), "paper_sol": round(nums["paper"], 6), "diff_sol": round(nums["diff"], 6),
                       "sigma_sol": round(nums["sigma"], 6), "z": round(nums["z"], 4), "bar": a["bar"], "t": t - 10**9})
            if kind == "t2" and timeline:
                b = a["bar"] or {}
                print("%3d min  n %3s  live %+.4f paper %+.4f  z %s  total %s sign %s agree %s rate %s  owner %s" % (
                    m, b.get("n"), a["live_sol"], a["paper_sol"], b.get("z"), b.get("total_ok"), b.get("sign_ok"), b.get("agree_ok"), b.get("rate_ok"),
                    b.get("owner_ok")))
        status(g, t, arms, queue=(m * 7) % 13)
    g.write(os.path.join(d, "paper_live.jsonl"))


# ------------------------------------------------------------------------------------------------------------- paper_log.jsonl

def log_win(g, arm, name, t, f_hi, mean, sd, weight=1.0, why=None):
    r = g.rnd
    W = Win(arm, name, "log", None, g.b58(44, "pump"), t)
    W.has_c = r.random() < 0.7
    W.f = r.uniform(0.0, f_hi) if W.has_c else 0.0
    W.cond = r.gauss(mean, sd) if W.has_c else None
    W.e_net = (W.f * W.cond if W.cond is not None else 0.0) - (1 - W.f) * BILL / 4
    W.sigma = 1.5e6 + 2e6 * r.random()
    W.weight, W.why = weight, why
    W.settle_t = t + 6 * 10**9
    return W


def log_fixture(d):
    g = Gen(71)
    run_start(g, False)
    model_ok(g, T0 + 2 * 10**9)
    t2 = []
    for i in range(6):  # T2: 6 windows, 2 fills (its bar needs 10 windows with a crossing)
        t = T0 + 60 * 10**9 + i * 540 * 10**9
        W = make_live_win(g, "t2", "T2", 1 + i, t, i * 2 + (i == 3), lambda i, c: 1.0)
        live_records(g, W, None, 6, 850000000, 839_506_172, 100 + i, "speedlanding-ps", "HarmonicAgave")
        paper_window(g, W)
        paper_pair(g, W)
        t2.append(W)
    logs = {"mh1": [], "hm1": [], "zz9": [], "gd": []}
    for i in range(240):  # MH1: a would-window every 15 s; every 6th also its OLD paper record
        t = T0 + 5 * 10**9 + i * 15 * 10**9
        W = log_win(g, "mh1", "MH1", t, 0.15, -1.2e6, 6e6, weight=0.8 if i % 10 == 3 else 1.0, why="max_positions" if i % 10 == 3 else None)
        paper_window(g, W)
        logs["mh1"].append(W)
        if i % 6 == 0:
            fill = W.cond is not None and W.f > 0.05
            pnl = round((W.cond or 0) / 1e9 * 2.4, 9)
            g.rec({"ev": "presend_live_mh1", "kind": "mh1", "mint": W.mint, "end": "cross" if fill else "no_cross", "params": "v1",
                   "rows": [{"row": 5, "fill": fill, "pnl": pnl}, {"row": 10, "fill": fill, "pnl": pnl, "pnl_c": round(pnl * 0.9, 9), "exit": "tp"}],
                   "try_bill": [[31500.0], [63000.0]], "t": t + 4 * 10**9})
    for i in range(40):  # HM1: rough (its own landing)
        t = T0 + 40 * 10**9 + i * 88 * 10**9
        W = log_win(g, "hm1", "HM1", t, 0.6, 2.5e6, 5e6)
        paper_window(g, W)
        logs["hm1"].append(W)
    for i in range(25):  # ZZ9: a kind no monitor has code for
        t = T0 + 55 * 10**9 + i * 140 * 10**9
        W = log_win(g, "zz9", "ZZ9", t, 0.5, 3.0e6, 4e6)
        paper_window(g, W)
        logs["zz9"].append(W)
    for i in range(2):  # GD: unsupported (no number in its records either)
        W = Win("gd", "GD", "log", None, g.b58(44, "pump"), T0 + 600 * 10**9 + i * 1500 * 10**9)
        W.unsupported = WHY_GD
        paper_window(g, W)
        logs["gd"].append(W)
    for i in range(12):  # LR1's OLD records (its decisions, the S30 calibrated paper)
        t = T0 + 90 * 10**9 + i * 290 * 10**9
        g.rec({"ev": "lr1_decision", "mode": "log", "would_fire": i % 3 == 0, "mint": g.b58(44, "pump"), "t": t})
        if i % 3 == 0:
            g.rec({"ev": "lr1_paper", "mint": g.b58(44, "pump"), "groups": {"S30": {"cal": round(g.rnd.gauss(0.004, 0.01), 6), "fill": 1}}, "t": t + 20 * 10**9})
    g.rec({"ev": "paper_model", "ok": False, "path": "/root/dip/paper_model_v3.json", "err": "sha256 mismatch: the file is 9f1c07aa53d2, the manifest says 7c44e0b1a9e3",
           "in_use": "v2", "t": T0 + 2400 * 10**9})
    for m in range(1, 61):
        t = T0 + m * 60 * 10**9
        arms = []
        a, _ = status_arm_live("T2", "t2", [w for w in t2 if w.settle_t <= t], [w for w in t2 if w.pair_t <= t])
        arms.append(a)
        st = {k: [w for w in v if w.settle_t <= t] for k, v in logs.items()}
        arms.append(status_arm_log("MH1", "mh1", st["mh1"], "borrowed", "borrowed:*|*|*"))
        nb = min(3, m // 15)
        arms.append(status_arm_log("HM1", "hm1", st["hm1"], "rough", "own", blocked=nb, saved=round(0.0014 * nb, 6) if nb else None))
        arms.append(status_arm_log("ZZ9", "zz9", st["zz9"], "rough", "own"))
        arms.append(unsupported("LR1", "lr1", 0, WHY_LR1))
        arms.append(unsupported("GD", "gd", len(st["gd"]), WHY_GD))
        status(g, t, arms, queue=(m * 5) % 9, dropped=2 if m >= 30 else 0)
    g.write(os.path.join(d, "paper_log.jsonl"))


# ------------------------------------------------------------------------------------------------------------- paper_switch.jsonl

def status_arm_engine(name, kind, wins, pairs, log_trust, live_trust=None):
    """an arm's paper_status entry as src/paper_online.rs status() writes it: windows / paper_sol / sigma over BOTH its log and live
    windows, would_fills = the log windows' f, paper_fills = the live windows' f, live_sol / fills / the bar over the paired live
    windows (the bar once 10 of them had a crossing); the mode sticks at live once a live window settled"""
    live_w = [w for w in wins if w.mode == "live"]
    log_w = [w for w in wins if w.mode == "log"]
    live = bool(live_w)
    paper = sum(w.e_net for w in wins) / 1e9
    sigma = math.sqrt(sum(w.sigma ** 2 for w in wins)) / 1e9
    a = {"name": name, "kind": kind, "mode": "live" if live else "log", "windows": len(wins), "would_fills": round(sum(w.f for w in log_w), 4),
         "fills": sum(1 for w in pairs if w.filled), "paper_fills": round(sum(w.f for w in live_w), 4), "paper_sol": round(paper, 6),
         "sigma_sol": round(sigma, 6), "live_sol": round(sum(w.live for w in pairs) / 1e9, 6) if live else None, "paired": len(pairs),
         "blocked": None, "saved_sol": None, "capped": 0, "landing": "borrowed:*", "bar": None, "drift": False}
    if not live:
        a["trust"] = log_trust
        return a
    bar, n_c, _ = bar_of(pairs) if pairs else (None, 0, None)
    if bar is not None and n_c >= 10:
        a["bar"] = bar
    a["trust"] = "wait" if a["bar"] is None else ("ok" if a["bar"]["owner_ok"] else "out")
    if live_trust:
        a["trust"] = live_trust
    return a


def switch_fixture(d):
    g = Gen(72)
    run_start(g, False)
    model_ok(g, T0 + 2 * 10**9)
    wins = []
    for i in range(10):  # T2: live all along, a window every 10 min
        t = T0 + 30 * 10**9 + i * 600 * 10**9
        W = make_live_win(g, "t2", "T2", 1 + i, t, i * 2, lambda i, c: 1.0)
        live_records(g, W, None, 6, 850000000, 839_506_172, 100 + i, "speedlanding-ps", "HarmonicAgave")
        wins.append(W)
    for i in range(80):  # MC1 log 0-40 min: a would-window every 30 s, a big paper
        W = log_win(g, "mc1", "MC1", T0 + 10 * 10**9 + i * 30 * 10**9, 0.4, 30e6, 12e6)
        wins.append(W)
    for i in range(60):  # MC1 live 40-100 min: a window a minute, live close to its paper
        t = T0 + 2400 * 10**9 + 20 * 10**9 + i * 60 * 10**9
        W = make_live_win(g, "mc1", "MC1", 1000 + i, t, i, lambda i, c: 1.0)
        W.cond = None if W.cond is None else W.cond * 0.25  # MC1's live windows: a quarter of T2's money per fill
        if W.cond is not None:
            W.e_net = W.f * W.cond - (1 - W.f) * BILL
            if W.filled:
                W.live = int(W.cond * W.f * max(0.02, g.rnd.gauss(1.0, 0.08)))
        live_records(g, W, "mc1", 3, 250000000, 246_913_580, 300 + i, "speedlanding-ps", "HarmonicAgave")
        wins.append(W)
    seg = [(0, 1800, "log"), (1800, 3300, "live"), (3300, 4200, "log"), (4200, 6000, "live")]  # PF1 log, PF2 live, PF1 log, PF2 live
    n = 0
    for lo, hi, mode in seg:
        for t in range(lo + 15, hi, 45 if mode == "log" else 75):
            tt = T0 + t * 10**9
            if mode == "log":
                W = log_win(g, "pf1", "PF1", tt, 0.3, 18e6, 10e6)
            else:
                W = make_live_win(g, "pf2", "PF2", 2000 + n, tt, n, lambda i, c: 1.0)
                live_records(g, W, "pf1", 2, 50000000, 49_382_716, 500 + n, "speedlanding-ps", "HarmonicAgave")  # the live records' kind: "pf1"
                n += 1
            wins.append(W)
    for W in wins:
        paper_window(g, W)
        if W.mode == "live":
            paper_pair(g, W)
    for m in range(1, 101):
        t = T0 + m * 60 * 10**9
        arms = []
        for kind, name, lt, vt in (("t2", "T2", "rough", None), ("mc1", "MC1", "borrowed", None), ("pf1", "PF1", "borrowed", None), ("pf2", "PF2", "borrowed", "unverified")):
            st = [w for w in wins if w.arm == kind and w.settle_t <= t]
            if not st:
                continue
            pr = [w for w in wins if w.arm == kind and w.mode == "live" and w.pair_t <= t]
            arms.append(status_arm_engine(name, kind, st, pr, lt, vt))
        status(g, t, arms, queue=(m * 3) % 7)
    g.write(os.path.join(d, "paper_switch.jsonl"))


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    d = args[0] if args else os.path.dirname(os.path.abspath(__file__))
    live_fixture(d, "--timeline" in sys.argv)
    log_fixture(d)
    switch_fixture(d)


if __name__ == "__main__":
    main()
