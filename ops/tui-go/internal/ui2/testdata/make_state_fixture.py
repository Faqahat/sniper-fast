#!/usr/bin/env python3
"""The dipmon v2 fixtures of the arms that report their own state (mon2/statearms.go): REAL records, cut down, every kept line as the
engine wrote it (only the failed tries of a window are thinned).
  arms_r147.jsonl  the first 5 minutes of r147 (25 Dec 2026, engine dip101): SELLER in log (its start files loaded, 5 sl1_status, 48
                   coin-slots both models armed, one paper buy), BOTH log -> live after 5 minutes with no fill, RECON / MC3 / BOUNCER in
                   log, the paper status, the tries' windows of the live arms (no fill)
  both_r146.jsonl  r146 (24-25 Dec, dip96): BOTH log -> live (the filter state's sixth record), its 4 live fills (kind "sr1"), one T2 and
                   one RA fill, BOTH's paper windows, the paper status
  seller_live.jsonl  SYNTHETIC (no run has SELLER live yet): both_r146 with two of BOTH's four fills (windows 928, 988) as SELLER's (kind
                   "sl1", its exit names: the shape dip102 writes), SELLER live in the filter state, BOTH's own paper status without
                   those two, then r147's SELLER records and one sl1_live_status
    python3 make_state_fixture.py R147.jsonl R146.jsonl [DIR]"""
import json
import os
import sys

STATUS = ("sr1_both_status", "sr1_status", "rec1_status", "mc3_status", "bn1_status")
LIVE = ("presend_live_arm", "presend_attempt", "presend_attempt_land", "presend_live_fill", "presend_live_exit", "presend_live_close",
        "presend_live_realized", "presend_live_ata_close", "presend_live_disarm", "presend_live_flow", "paper_pair")
WS = {751, 779, 928, 988, 26, 12}  # BOTH's four, a T2 and an RA fill


def write(path, lines):
    with open(path, "w") as f:
        f.writelines(lines)
    print(path, len(lines), "lines", os.path.getsize(path), "bytes")


def r147(src):
    keep = ("run_start", "paper_model", "paper_status", "paper_window", "presend_live_filter_state", "sr1_model_state", "sl1_status", "sl1_file", "sl1_would_fill",
            "presend_live_arm", "presend_live_disarm") + STATUS
    out, one = [], 0
    for l in open(src):
        o = json.loads(l)
        if o["ev"] in keep:
            out.append(l)
        elif o["ev"] == "sl1_arm":
            one += not o["agree"]
            if o["agree"] or one <= 5:
                out.append(l)
    return out


def r146(src):
    out, fails, st, mints, last = [], {}, [], set(), {}
    for i, l in enumerate(open(src)):
        ev = l[l.index('"ev":"') + 6:]
        ev = ev[:ev.index('"')]
        if ev in ("run_start", "paper_model", "presend_live_filter_state", "sr1_model_state"):
            out.append((i, l))
        elif ev == "paper_window" and '"arm":"both"' in l:
            out.append((i, l))
        elif ev == "paper_status":
            st.append((i, l))
        elif ev in STATUS:
            last[ev] = (i, l)
        elif ev in LIVE:
            o = json.loads(l)
            w, m = o.get("w"), o.get("mint")
            if w not in WS and not (ev == "presend_live_ata_close" and m in mints):
                continue
            if ev == "presend_attempt" or (ev == "presend_attempt_land" and o.get("res") != "ok"):
                k = (ev, w)
                fails[k] = fails.get(k, 0) + 1
                if fails[k] > 3:
                    continue
            if ev == "presend_live_fill":
                mints.add(m)
            out.append((i, l))
    out += [st[0], st[len(st) // 4], st[len(st) * 3 // 4], st[-1]] + list(last.values())
    return [l for _, l in sorted(out)]


def seller_live(both, arms):
    sl, out = {928: "sl1-cap", 988: "sl1-quiet"}, []
    pnl = {}
    for l in both:
        o = json.loads(l)
        if o["ev"] == "presend_live_realized" and o.get("kind") == "sr1":
            pnl[o["w"]] = o["pnl"]
    for l in both:
        o = json.loads(l)
        if o["ev"] == "presend_live_filter_state":
            o["state"]["dip100_seller"] = {"sl1": "live", "sl1_size": 0.25, "sl1_k": 8, "sl1_max_fills": 60, "sl1_fee_cap": 0.3, "sl1_loss_cap": 0.5}
        elif o.get("w") in sl and o.get("kind") == "sr1":
            o["kind"] = "sl1"
            for k in ("why", "exit_why"):
                if o.get(k) == "time-ms":
                    o[k] = sl[o["w"]]
        elif o["ev"] == "paper_pair" and o.get("w") in sl:
            continue
        elif o["ev"] == "paper_status":
            for a in o["arms"]:
                if a["kind"] == "both" and a["mode"] == "live":
                    for d in (a, a["bar"] or {}):
                        if d.get("fills") == 4:
                            d["fills"], d["live_sol"] = 2, round(sum(v for w, v in pnl.items() if w not in sl) / 1e9, 9)
        out.append(json.dumps(o, separators=(",", ":")) + "\n")
    out += [l for l in arms if '"ev":"sl1_' in l]
    out.append('{"ev":"sl1_live_status","on":true,"dry":false,"budget":null,"picks":60,"slots":53,"caps":{"fills":2,"fees":1428000,'
               '"realized":62625000,"open":0,"orphan":0,"starts":1},"t":1798196070000000000}\n')
    return out


if __name__ == "__main__":
    d = sys.argv[3] if len(sys.argv) > 3 else os.path.dirname(os.path.abspath(__file__))
    arms, both = r147(sys.argv[1]), r146(sys.argv[2])
    write(os.path.join(d, "arms_r147.jsonl"), arms)
    write(os.path.join(d, "both_r146.jsonl"), both)
    write(os.path.join(d, "seller_live.jsonl"), seller_live(both, arms))
