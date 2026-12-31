#!/usr/bin/env python3
"""markhor_r153.jsonl: REAL records of the live run r153 (engine dip115), cut down, not changed: its start, the control changes of the pools,
every pools fill / position / exit, every 25th failed try of the pools (each carries the engine's running result "run_net"), the minute
records of MARKHOR POOLS / CURVE, SELLER2, SWEEP and SELLER 3 every 40th time and around every change (only the keys the monitor reads are kept
in those: they are 3 KB each), and SELLER 3's last three trades with one T2 trade.
    python3 make_markhor_fixture.py dip_ams_r153.jsonl > markhor_r153.jsonl"""
import json, sys

KEEP = {"mk2_fill", "mk2_position", "mk2_exit", "mk2_limit", "mk2_caps", "sl3_caps", "sl3_budget"}
STATUS = {"mk2_status", "sl2_status", "sw1_status", "sl3_live_status"}
STATE = {"dip111_seller2", "dip112_sweep", "dip115_markhor2", "dip115_markhor2_pools", "dip100_seller", "dip90_seer"}


def cut(o):
    e = o["ev"]
    if e == "mk2_status":
        m = o["money"]
        o = {k: o[k] for k in ("#", "ev", "part", "mode", "ready", "model", "picks", "live", "t") if k in o}
        if o.get("part") == "pools":
            o["money"] = {"pools": {k: m["pools"][k] for k in ("half_sol", "one_name_a_try") if k in m["pools"]}}
        else:
            o["money"] = {"curve": {"all_tries_leave": m["curve"]["all_tries_leave"]}}
    elif e == "sl2_status":
        p = o["paper"]
        o = {"#": o["#"], "ev": e, "mode": o["mode"], "ready": o["ready"], "model": o["model"], "t": o["t"], "paper": {"main": p["main"], "s": {"all": p["s"]["all"]}, "s1": {"all": p["s1"]["all"]}}}
    elif e == "sw1_status":
        o = {k: o[k] for k in ("#", "ev", "mode", "ready", "model", "paper", "t")}
    return o


src = [l for l in open(sys.argv[1], errors="replace") if l.startswith("{")]
want = ('"mk2_', '"sl3_', '"sl2_status"', '"sw1_status"', '"run_start"', '"presend_live_')
out, n, last, pend, fails = [], {}, {}, {}, 0
trades = {}
for l in src:
    if not any(w in l for w in want):
        continue
    o = json.loads(l)
    if o.get("ev") == "presend_live_realized":
        trades[(o["w"], o["mint"])] = o.get("kind")
sl3 = [k for k, v in trades.items() if v == "sl3"][-3:] + [k for k, v in trades.items() if v is None][-1:]
ws = {w for w, _ in sl3}
for at, l in enumerate(src):
    if not any(w in l for w in want):
        continue
    o = json.loads(l)
    o["#"] = at
    e = o.get("ev")
    if e == "run_start":
        out.append(o)
    elif e == "presend_live_filter_state":
        if n.setdefault(e, 0) in (0,):
            o["state"] = {k: v for k, v in o["state"].items() if k in STATE}
            out.append(o)
        n[e] += 1
    elif e == "presend_live_ledger_mode" and "dip115p" in o:
        out.append(o)
    elif e in KEEP and o.get("part") in (None, "pools"):
        out.append(o)
    elif e == "mk2_land" and o.get("part") == "pools":
        fails += 1
        if o["res"] == "ok" or fails % 25 == 0:
            out.append(o)
        pend["land"] = None if out[-1] is o else o
    elif e in STATUS:
        k = (e, o.get("part"))
        lv = o.get("live") if isinstance(o.get("live"), dict) else {}
        key = (o.get("mode"), lv.get("live"), lv.get("fills"), lv.get("limit"), o.get("on"), o.get("held"))
        n[k] = n.get(k, 0) + 1
        if key != last.get(k):
            if pend.get(k):
                out.append(cut(pend[k]))
            out.append(cut(o))
            pend[k] = None
        elif n[k] % 40 == 0:
            out.append(cut(o))
            pend[k] = None
        else:
            pend[k] = o
        last[k] = key
    elif e in ("presend_live_arm", "presend_live_fill", "presend_live_exit", "presend_live_close", "presend_live_realized") and o.get("w") in ws:
        out.append(o)
for k, o in pend.items():
    if o:
        out.append(o if k == "land" else cut(o))
out.sort(key=lambda o: o["#"])
for o in out:
    del o["#"]
    print(json.dumps(o, separators=(",", ":"), ensure_ascii=False))
