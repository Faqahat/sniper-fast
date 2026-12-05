#!/usr/bin/env python3
"""dbc1 report: what the log-only DBC bot saw, and what that would have been worth.

  python3 -I ops/dbc1/dbc1_report.py --journal <bot out_dir> --tape /data/tapes/dbc/live/txs [more tape dirs] [--from T] [--to T]
          [--configs extra.jsonl] [--out report.txt]

--from / --to: PKT "YYYY-MM-DD HH:MM" (or Unix seconds). Times are printed in PKT (UTC+5), 12-hour clock; amounts in SOL.
Every table says what it is: MEASURED (read from the bot's journal or the recorder tape), MODELLED (the study's replay on the
recorder tape, or the reach model), INFERRED (reasoned).

Inputs: the bot's journal (dbc1_events_*.jsonl, dbc1_slots_*.tsv, dbc1_configs.jsonl) and the lead's recorder tape (every DBC
transaction in full). The study's reference code (./study: dbc.py, cfg.py, curve.py, feemodel.py, replay.py, unmodified copies)
does the decoding and the replay. Single-threaded, no network."""
import argparse, calendar, collections, glob, json, os, pickle, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import numpy as np
import pandas as pd
import dbc1_lib as L
from dbc1_lib import dbc, pkt, pkt_day
from replay import Tape, replay                      # the study's counterfactual replay

LAT_MS = [10, 20, 35, 50, 75, 100, 150, 200]
SIZES = [0.1, 0.3, 1.0]
COSTS = [0.008, 0.016]
HOLD = 75
FOL = 0.8
OUT = []


def P(s=""):
    OUT.append(s)
    print(s)


def table(rows, header, fmt=None):
    """plain-text table: rows of cells, right-aligned numbers"""
    rows = [[("" if c is None else (c if isinstance(c, str) else (fmt or "{}").format(c))) for c in r] for r in rows]
    w = [max(len(str(x)) for x in col) for col in zip(*([header] + rows))] if rows else [len(h) for h in header]
    P("  " + "  ".join(str(h).ljust(w[i]) if i == 0 else str(h).rjust(w[i]) for i, h in enumerate(header)))
    for r in rows:
        P("  " + "  ".join(str(c).ljust(w[i]) if i == 0 else str(c).rjust(w[i]) for i, c in enumerate(r)))


def q(a, p):
    a = np.asarray(a, dtype=float)
    return float(np.percentile(a, p)) if len(a) else float("nan")


def ms(x):
    return "-" if x != x else f"{x:,.1f}"


def pct(a, b):
    return "-" if not b else f"{100.0 * a / b:.1f}%"


def parse_t(s):
    if s is None:
        return None
    try:
        return float(s)
    except ValueError:
        return calendar.timegm(time.strptime(s, "%Y-%m-%d %H:%M")) - L.PKT


# ------------------------------------------------------------------------------------------------ journal

def load_journal(d, t_from, t_to):
    """events by kind. The bulky kinds the report does not read are skipped (pooltx_exec, track_end, cfg_rx); of `pooltx` only
    the first receive time per signature is kept (ev["_pooltx_t"])"""
    ev = collections.defaultdict(list)
    ptx = {}
    files = sorted(glob.glob(os.path.join(d, "dbc1_events_*.jsonl")))
    for f in files:
        for line in open(f):
            head = line[:26]
            if head.startswith('{"ev":"pooltx_exec"') or head.startswith('{"ev":"track_end"') or head.startswith('{"ev":"cfg_rx"'):
                continue
            try:
                e = json.loads(line)
            except Exception:
                continue
            t = e.get("t", 0) / 1e9
            if (t_from and t < t_from) or (t_to and t >= t_to):
                continue
            if e["ev"] == "pooltx":
                ptx.setdefault(e["sig"], e["t"])
                ev["pooltx_n"] = ev.get("pooltx_n", 0) + 1 if isinstance(ev.get("pooltx_n", 0), int) else 1
                continue
            ev[e["ev"]].append(e)
    ev["_pooltx_t"] = ptx
    return ev, files


def load_slots(d, t_from, t_to):
    """slot -> (first arrival, last arrival) in ns on the unexecuted feeds, leader. first = earliest data or first-shred status;
    last = latest data or 'completed' status"""
    first, last, leader, feeds = {}, {}, {}, []
    for f in sorted(glob.glob(os.path.join(d, "dbc1_slots_*.tsv"))):
        unexec = []
        for line in open(f):
            if line.startswith("#"):
                for part in line.rstrip("\n").split("\t"):
                    if part.startswith("feeds="):
                        feeds = [x.split(":") for x in part[6:].split(",")]
                        unexec = [i for i, x in enumerate(feeds) if len(x) > 1 and x[1] != "yellowstone-tx"]
                continue
            c = line.rstrip("\n").split("\t")
            try:
                slot = int(c[0])
            except ValueError:
                continue
            fi, la = [], []
            for i in unexec:
                if 2 + i >= len(c):
                    continue
                v = c[2 + i].split(",")
                a, b, n, fsr, comp = int(v[0]), int(v[1]), int(v[2]), int(v[3]), int(v[4])
                if n:
                    fi.append(a); la.append(b)
                if fsr:
                    fi.append(fsr)
                if comp:
                    la.append(comp)
            if not fi:
                continue
            if (t_from and min(fi) / 1e9 < t_from - 60) or (t_to and min(fi) / 1e9 >= t_to + 60):
                continue
            first[slot], last[slot], leader[slot] = min(fi), max(la) if la else max(fi), c[1]
    return first, last, leader, feeds


# ------------------------------------------------------------------------------------------------ tape

def load_tape(tape, t_from, t_to, cache):
    files = L.tape_files(tape, t_from - 600 if t_from else None, t_to + 3600 if t_to else None)
    key = [(f, os.path.getsize(f)) for f in files]
    if cache and os.path.exists(cache):
        try:
            c = pickle.load(open(cache, "rb"))
            if c["key"] == key:
                return c["data"], files
        except Exception:
            pass
    creations, swaps, slots_bt, n = [], collections.defaultdict(list), {}, 0
    cfg_born = {}
    for slot, idx, sig, t in L.read_tape(files):
        n += 1
        p = dbc.parse_tx(t)
        bt = t.get("blockTime") or 0
        slots_bt[slot] = bt
        if p["err"] is not None:
            continue
        cur = None
        for d in p["dbc"]:
            nm = d.get("ix")
            if nm and nm.startswith("initialize_virtual_pool"):
                a = d["accs"]
                evi = [x for x in p["dbc"] if x.get("ev") == "init" and x.get("pool") == a[5]]
                creations.append(dict(sig=sig, slot=slot, idx=idx, bt=bt, name=nm, depth=d["depth"], config=a[0], creator=a[2], mint=a[3], quote=a[4], pool=a[5],
                                      payer=p["payer"], activation=(evi[0]["activation_point"] if evi else slot)))
            elif nm and nm.startswith("create_config"):
                cfg_born.setdefault(d["accs"][0], (slot, idx, bt, sig))
            elif nm in ("swap", "swap2", "swap2_with_transfer_hook"):
                cur = d
            elif d.get("ev") == "swap2" and cur is not None:
                fees = d["trading_fee"] + d["protocol_fee"] + d["referral_fee"]
                swaps[d["pool"]].append((slot, idx, bt, sig, cur["user"], d["dir"], d["in_incl"], d["in_excl"], d["out"], fees, d["quote_reserve"], cur["depth"], p["payer"]))
                cur = None
    data = dict(creations=creations, swaps=dict(swaps), slots_bt=slots_bt, n=n, cfg_born=cfg_born)
    if cache:
        try:
            pickle.dump(dict(key=key, data=data), open(cache, "wb"))
        except Exception:
            pass
    return data, files


def tape_gaps(tape, files):
    """missing 5-minute buckets inside the tape's range, and the recorder's own gap list"""
    b = sorted(set(int(os.path.basename(f).split("_")[1].split(".")[0]) for f in files))
    missing = [x for x in range(b[0], b[-1] + 300, 300) if x not in set(b)] if b else []
    rec_gaps = 0
    for d in (tape if isinstance(tape, (list, tuple)) else [tape]):
        g = os.path.join(os.path.dirname(os.path.normpath(d)), "gaps.jsonl")
        if os.path.exists(g):
            rec_gaps += sum(1 for _ in open(g))
    return b, missing, rec_gaps


def make_tape(c, cfgs, swaps):
    """the study's Tape of one pool from the recorder's swap events. Quote amounts are what entered / left the CURVE (fee on
    the quote side excluded on buys, included on sells), base amounts what the trader received / sent"""
    cfg = cfgs[c["config"]]
    collect0 = cfg["collect_fee_mode"] == 0
    dec = cfg["token_decimal"]
    rows = []
    for (slot, idx, bt, sig, user, d, in_incl, in_excl, out, fees, qres, depth, payer) in swaps:
        if d == 1:                      # buy: quote in
            qn = in_excl if collect0 else in_incl
            rows.append((slot, idx, bt, True, qn / 1e9, out / 10 ** dec, user, True))
        else:                           # sell: base in, quote out (the fee is taken from the quote on its way out)
            rows.append((slot, idx, bt, False, (out + fees) / 1e9, in_incl / 10 ** dec, user, True))
    df = pd.DataFrame(rows, columns=["slot", "idx", "t", "buy", "native", "amount", "trader", "dbc"])
    if len(df):
        df = df.sort_values(["slot", "idx"]).reset_index(drop=True)
    else:
        df = df.astype({"slot": "int64", "idx": "int64", "t": "int64", "buy": bool, "native": float, "amount": float, "dbc": bool})
    return Tape(c["mint"], cfg, df, int(c["activation"]), int(cfg["activation_type"]))


# ------------------------------------------------------------------------------------------------ main

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--journal", required=True)
    ap.add_argument("--tape", nargs="+", required=True)
    ap.add_argument("--from", dest="t_from")
    ap.add_argument("--to", dest="t_to")
    ap.add_argument("--configs", nargs="*", default=[])
    ap.add_argument("--out")
    ap.add_argument("--cache")
    a = ap.parse_args()
    t_from, t_to = parse_t(a.t_from), parse_t(a.t_to)
    ev, jfiles = load_journal(a.journal, t_from, t_to)
    if not ev:
        sys.exit("no journal events in the range")
    ptx = ev.pop("_pooltx_t")
    ev.pop("pooltx_n", None)
    all_t = [e["t"] / 1e9 for k in ev for e in ev[k]] + [t / 1e9 for t in list(ptx.values())[:1]]
    j0, j1 = min(all_t), max(all_t)
    lo, hi = t_from or j0, t_to or j1
    first, last, leader, feeds = load_slots(a.journal, lo, hi)
    cache = a.cache or os.path.join(a.journal, "report_tape_cache.pkl")
    tape, tfiles = load_tape(a.tape, lo, hi, cache)
    cfgs = L.load_configs(os.path.join(a.journal, "dbc1_configs.jsonl"), *a.configs)
    start = ev["start"][0] if ev["start"] else {}
    replayed = bool(start.get("replay"))
    slot_list = sorted(first)
    slot_ms = float(np.median(np.diff([first[s] for s in slot_list if s - 1 in first or True][:200000])) / 1e6) if len(slot_list) > 2 else float("nan")
    # consecutive slots only
    d_cons = [(first[s + 1] - first[s]) / 1e6 for s in slot_list if s + 1 in first]
    slot_ms = float(np.median(d_cons)) if d_cons else float("nan")

    P("=" * 110)
    P("dbc1 REPORT: Meteora DBC, log-only bot")
    P(f"journal {a.journal}: {pkt(j0)} to {pkt(j1)} PKT ({(j1 - j0) / 3600:.2f} h), bot {start.get('version', '?')}" + (" [REPLAY of the tape: receive times are SYNTHETIC]" if replayed else ""))
    P(f"feeds: {', '.join(n + ' (' + k + ')' for n, k in ((x[0], x[1] if len(x) > 1 else '?') for x in feeds))}")
    P(f"tape: {len(tfiles)} recorder files, {tape['n']:,} transactions, {len(tape['creations'])} creations on tape; slot length from the journal's slot timeline: median {slot_ms:.1f} ms"
      f" ({len(slot_list):,} slots)")
    if replayed:
        P("NOTE: this journal comes from --replay. Every receive time in it was made from the tape's slot and block index, so the Sight,")
        P("      Rivals and Reach timings below test the PIPELINE, they are NOT measurements of our feeds. Paper and Checks are valid as modelled.")
    P("=" * 110)

    creates = {e["sig"]: e for e in ev["create"]}
    rx = collections.defaultdict(dict)
    for e in ev["create_rx"]:
        rx[e["sig"]].setdefault(e["feed"], (e["t"], e["exec"]))
    late = {e["sig"]: e for e in ev["late_decision"]}
    exec_ok = {e["sig"]: e for e in ev["create_exec"]}
    # the bot's up-time windows: from each start to the last record before the next start
    starts = sorted(e["t"] / 1e9 for e in ev["start"]) or [j0]
    # tape creations inside the journal window
    st_all = sorted(e["t"] / 1e9 for k in ("status", "start", "summary") for e in ev[k])
    down = [(x, y) for x, y in zip(st_all, st_all[1:]) if y - x > 150]
    in_window = [c for c in tape["creations"] if lo <= c["bt"] < hi + 1 and j0 - 1 <= c["bt"] <= j1 + 1]
    tc = [c for c in in_window if not any(x + 1 < c["bt"] < y - 1 for x, y in down)]
    n_down = len(in_window) - len(tc)
    seen = [c for c in tc if c["sig"] in creates]
    seen_unexec = [c for c in seen if creates[c["sig"]]["src"] == "unexec"]

    # ---------------------------------------------------------------- 1. Sight
    P()
    P("1. SIGHT (MEASURED: bot journal vs recorder tape)" + (" [receive times synthetic: replay]" if replayed else ""))
    P(f"  creations on the tape while the bot ran: {len(tc)}; in the bot's journal: {len(seen)} ({pct(len(seen), len(tc))}); seen on an unexecuted feed: {len(seen_unexec)}"
      f" ({pct(len(seen_unexec), len(tc))}); seen only executed (made by another program, CPI): {len(seen) - len(seen_unexec)}; missed: {len(tc) - len(seen)}")
    if n_down:
        P(f"  creations on the tape while the bot was DOWN (no status record for over 150 s; left out of every table): {n_down}")
    extra = [s for s in creates if s not in set(c["sig"] for c in tape["creations"])]
    failed = sum(1 for s in extra if s in exec_ok and exec_ok[s].get("ok") is False)
    P(f"  journal creations not on the tape as successful: {len(extra)} (of them {failed} failed on chain; the rest outside the tape's range)")
    # which feed first
    firsts, leads, lag = collections.Counter(), [], collections.defaultdict(list)
    for c in seen:
        r = {f: t for f, (t, ex) in rx.get(c["sig"], {}).items()}
        if not r:
            continue
        order = sorted(r.items(), key=lambda x: x[1])
        firsts[order[0][0]] += 1
        if len(order) > 1:
            leads.append((order[1][1] - order[0][1]) / 1e6)
        for f, t in order:
            lag[f].append((t - order[0][1]) / 1e6)
    P("  first feed per creation, and each feed's delay behind the first one (ms):")
    table([[f, firsts.get(f, 0), pct(firsts.get(f, 0), len(seen)), len(v), ms(q(v, 50)), ms(q(v, 90)), ms(q(v, 99))] for f, v in sorted(lag.items(), key=lambda x: -firsts.get(x[0], 0))],
          ["feed", "first", "share", "seen", "lag p50", "lag p90", "lag p99"])
    P(f"  lead of the first feed over the second: median {ms(q(leads, 50))} ms, p90 {ms(q(leads, 90))} ms (n {len(leads)})")
    # config known
    known = [c for c in seen if creates[c["sig"]]["cfg_known"]]
    P(f"  config already known at the creation: {len(known)} of {len(seen)} ({pct(len(known), len(seen))})")
    cfg_first_seen = {}
    for e in ev["cfg_tx"]:
        cfg_first_seen.setdefault(e["config"], e["t"])
    buckets = collections.Counter()
    for c in seen:
        e = creates[c["sig"]]
        t0 = cfg_first_seen.get(e["config"])
        if t0 is None:
            buckets["config older than the run (never seen created)", e["cfg_known"]] += 1
        else:
            dt = (e["t"] - t0) / 1e9
            b = "config created in the SAME transaction" if dt <= 0 and any(x["sig"] == e["sig"] for x in ev["cfg_tx"] if x["config"] == e["config"]) else (
                "config created < 1 s before its pool" if dt < 1 else ("config created 1 to 5 s before" if dt < 5 else "config created > 5 s before"))
            buckets[b, e["cfg_known"]] += 1
    rows = []
    for b in ["config older than the run (never seen created)", "config created > 5 s before", "config created 1 to 5 s before", "config created < 1 s before its pool",
              "config created in the SAME transaction"]:
        k, u = buckets.get((b, True), 0), buckets.get((b, False), 0)
        rows.append([b, k + u, k, u])
    table(rows, ["how old the config was", "creations", "known", "unknown"])
    fetch = [e for e in ev["cfg_fetch"] if e["why"] != "preload"]
    for why in ("seen_create", "miss", "refresh"):
        f = [e for e in fetch if e["why"] == why]
        if f:
            ok = [e for e in f if e["found"]]
            P(f"  config fetches ({why}): {len(f)}, found {len(ok)}; time to the answer: median {ms(q([e['ms'] for e in ok], 50))} ms, p90 {ms(q([e['ms'] for e in ok], 90))} ms;"
              f" tries: median {q([e['attempts'] for e in ok], 50):.0f}")
    ld = list(late.values())
    if ld:
        in_slot = sum(1 for e in ld if e["sig"] in creates and e["max_slot_seen"] <= creates[e["sig"]]["slot"])
        in_slot1 = sum(1 for e in ld if e["sig"] in creates and e["max_slot_seen"] <= creates[e["sig"]]["slot"] + 1)
        P(f"  creations decided late (config arrived after the creation): {len(ld)}; config arrived before the creation slot ended: {in_slot}, before the next slot ended: {in_slot1};"
          f" would have passed: {sum(1 for e in ld if e['pass_late'])}; delay after the creation: median {ms(q([e['ms_after_rx'] for e in ld], 50))} ms")
    # position inside the slot
    a1, a2 = [], []
    for c in seen_unexec:
        e = creates[c["sig"]]
        if e["slot"] in first:
            a1.append((e["t"] - first[e["slot"]]) / 1e6)
            a2.append((last[e["slot"]] - e["t"]) / 1e6)
    P("  where in its slot the creation arrives (our clock, ms):")
    table([["slot's first arrival -> creation", len(a1), ms(q(a1, 10)), ms(q(a1, 50)), ms(q(a1, 90))], ["creation -> slot's last arrival", len(a2), ms(q(a2, 10)), ms(q(a2, 50)), ms(q(a2, 90))]],
          ["", "n", "p10", "p50", "p90"])
    dd = [(e["t_decided"] - e["t"]) / 1e3 for e in creates.values() if e["src"] == "unexec"]
    dp = [(e["t_plan"] - e["t_decided"]) / 1e3 for e in creates.values() if e["src"] == "unexec" and e.get("plans")]
    P(f"  receipt -> decision: median {q(dd, 50):,.0f} us, p99 {q(dd, 99):,.0f} us; decision -> plans built (passing creations, {len(dp)}): median {q(dp, 50):,.0f} us, p99 {q(dp, 99):,.0f} us"
      + (" [measured on this host in replay]" if replayed else ""))

    # ---------------------------------------------------------------- 2. Rivals
    P()
    P("2. RIVALS (MEASURED: tape says who bought and where; the bot's journal says when we received it)" + (" [receive times synthetic: replay]" if replayed else ""))
    riv_rows, riv_wallets, n_launch, no_rx = collections.defaultdict(list), collections.Counter(), 0, 0
    riv_pass = collections.defaultdict(list)
    for c in seen_unexec:
        e = creates[c["sig"]]
        got = {}
        for s in tape["swaps"].get(c["pool"], []):
            slot, idx, bt, sig, user, d = s[0], s[1], s[2], s[3], s[4], s[5]
            off = slot - c["slot"]
            if d != 1 or sig == c["sig"] or off < 0 or off > 2 or user in (c["creator"], c["payer"]):
                continue
            if user not in got:
                got[user] = (off, sig)
        if got:
            n_launch += 1
        for w, (off, sig) in got.items():
            riv_wallets[w, off] += 1
            if sig in ptx:
                riv_rows[off].append((ptx[sig] - e["t"]) / 1e6)
                if e["pass"]:
                    riv_pass[off].append((ptx[sig] - e["t"]) / 1e6)
            else:
                no_rx += 1
    P(f"  launches where another wallet bought in the creation slot or the next 2: {n_launch} of {len(seen_unexec)}; rival buys without one of our receive times: {no_rx}")
    P("  time from OUR receipt of the creation to OUR receipt of their buy (ms), by the slot they landed in:")
    table([[f"creation slot +{o}", len(riv_rows[o]), ms(q(riv_rows[o], 10)), ms(q(riv_rows[o], 50)), ms(q(riv_rows[o], 90)), len(riv_pass[o]), ms(q(riv_pass[o], 50))] for o in (0, 1, 2)],
          ["landed in", "buys", "p10", "p50", "p90", "on passing launches", "p50"])
    tot = collections.Counter()
    for (w, off), n in riv_wallets.items():
        tot[w] += n
    P("  top rival wallets (first buy per launch, slots 0..2):")
    table([[w, n, riv_wallets.get((w, 0), 0), riv_wallets.get((w, 1), 0), riv_wallets.get((w, 2), 0)] for w, n in tot.most_common(12)], ["wallet", "launches", "slot +0", "slot +1", "slot +2"])

    # ---------------------------------------------------------------- 3. Reach
    P()
    P("3. REACH (MODELLED: a buy leaving at the decision would be seen at decision + L; the slot whose receive window holds that time is where it lands)"
      + (" [receive times synthetic: replay]" if replayed else ""))
    P("  one row per ASSUMED send-to-seen latency L; the stage-0 pass line is 70% in the creation slot or the next slot")
    if replayed:
        P("  REPLAY: the slot windows and receive times here are made up from the tape, so this table says NOTHING about our real reach")
    slots_sorted = np.array(slot_list, dtype=np.int64)
    last_arr = np.array([last[s] for s in slot_list], dtype=np.int64)

    def landing(e, lat_ms):
        """slot offset the buy lands in, None if the timeline does not cover it"""
        t = e["t_decided"] + lat_ms * 1_000_000
        i = int(np.searchsorted(slots_sorted, e["slot"]))
        while i < len(slots_sorted):
            if last_arr[i] >= t:
                return int(slots_sorted[i] - e["slot"])
            i += 1
        return None

    reach = {}
    for name, sel in (("all creations seen unexecuted", [creates[c["sig"]] for c in seen_unexec]), ("passing the filter", [creates[c["sig"]] for c in seen_unexec if creates[c["sig"]]["pass"]])):
        P(f"  {name} (n {len(sel)}):")
        rows = []
        for lat in LAT_MS:
            offs = [landing(e, lat) for e in sel]
            for e, o in zip(sel, offs):
                reach[e["sig"], lat] = o
            k = [o for o in offs if o is not None]
            n = len(k)
            c0, c1, c2 = sum(1 for o in k if o == 0), sum(1 for o in k if o == 1), sum(1 for o in k if o == 2)
            ok = (c0 + c1) / n if n else float("nan")
            rows.append([f"{lat} ms", n, pct(c0, n), pct(c1, n), pct(c2, n), pct(n - c0 - c1 - c2, n), pct(c0 + c1, n), "-" if n == 0 else ("synthetic" if replayed else ("PASS" if ok >= 0.70 else "below")), len(offs) - n])
        table(rows, ["latency L", "n", "creation slot", "+1", "+2", "later", "slot 0 or +1", "70% line", "no timeline"])

    # ---------------------------------------------------------------- 4. Paper
    P()
    P(f"4. PAPER (MODELLED: the study's replay on the recorder tape; others' later buys x{FOL}; sell at the END of slot +{HOLD}; own price impact; unsold = 0)")
    slot_s = (slot_ms / 1000.0) if slot_ms == slot_ms else 0.2145
    tape_last_slot = max(tape["slots_bt"]) if tape["slots_bt"] else 0
    b, missing, rec_gaps = tape_gaps(a.tape, tfiles)
    passing = [c for c in seen if creates[c["sig"]]["pass"]]
    usable, no_cfg, short = [], 0, 0
    for c in passing:
        if c["config"] not in cfgs:
            no_cfg += 1
        elif tape_last_slot < c["slot"] + HOLD + 1:
            short += 1
        else:
            usable.append(c)
    P(f"  passing launches: {len(passing)}; with a full tape (recorded through slot +{HOLD + 1}): {len(usable)}; tape ends too early: {short}; config not in the config files: {no_cfg}")
    P(f"  (the study's tables leave out launches that never trade; here they are IN: a launch nobody trades costs two fees and the trip cost)")
    rows_all = []
    LAND = [("same slot (10 txs behind)", 0), ("first in slot +1", 1), ("first in slot +2", 2), ("first in slot +5", 5)]
    for c in usable:
        tp = make_tape(c, cfgs, tape["swaps"].get(c["pool"], []))
        e = creates[c["sig"]]

        def run(off, x):
            if off == 0:
                k = tp.pos_after(c["slot"], c["idx"] + 10)
            else:
                k = tp.pos_slot_end(c["slot"] + off - 1)
            return replay(tp, k, x, hold_slots=HOLD, entry_slot=c["slot"] + off, entry_t=int(c["bt"] + off * slot_s), fol=FOL)
        for x in SIZES:
            memo = {}
            for nm, off in LAND:
                memo[off] = run(off, x)
                r = memo[off]
                if r is not None:
                    rows_all.append((c["sig"], pkt_day(c["bt"]), c["bt"], nm, x, r["pnl"], r["spent"], tp.n))
            for lat in LAT_MS:
                off = reach.get((c["sig"], lat))
                if off is None:
                    continue
                if off not in memo:
                    memo[off] = run(off, x)
                r = memo[off]
                if r is not None:
                    rows_all.append((c["sig"], pkt_day(c["bt"]), c["bt"], f"reach at L = {lat} ms", x, r["pnl"], r["spent"], tp.n))
    G = pd.DataFrame(rows_all, columns=["sig", "day", "bt", "land", "size", "pnl", "spent", "n_trades"])

    def wo5(v):
        v = np.sort(np.asarray(v))
        return float(v[:-5].sum()) if len(v) > 5 else float(min(v.sum(), 0.0))

    if len(G):
        days = [d for d, _ in sorted(G.groupby("day").bt.min().items(), key=lambda x: x[1])]
        order = [nm for nm, _ in LAND] + [f"reach at L = {lat} ms" for lat in LAT_MS]
        for cost in COSTS:
            for x in SIZES:
                g = G[G["size"] == x]
                P(f"  size {x} SOL, cost {cost} SOL per round trip: net SOL (and the same without each day's 5 best trades)")
                rows = []
                for nm in order:
                    s = g[g.land == nm]
                    if not len(s):
                        continue
                    net = s.pnl - cost
                    per = []
                    tot_wo = 0.0
                    for d in days:
                        v = net[s.day == d]
                        tot_wo += wo5(v.values) if len(v) else 0.0
                        per.append(f"{v.sum():+.3f} ({wo5(v.values):+.3f})" if len(v) else "-")
                    rows.append([nm, len(s), f"{(net > 0).mean() * 100:.0f}%"] + per + [f"{net.sum():+.3f}", f"{tot_wo:+.3f}"])
                table(rows, ["landing", "trades", "win"] + days + ["TOTAL", "w/o top 5 a day"])
        nt = G.drop_duplicates("sig")
        P(f"  launches replayed: {G.sig.nunique()}; of them with no trade by anyone else at all: {int((nt.n_trades == 0).sum())}; days are PKT days of the creation;"
          f" window {(hi - lo) / 3600:.1f} h, so 'per day' columns are partial days")
    else:
        P("  no passing launch with a full tape: nothing to replay")

    # ---------------------------------------------------------------- 5. Checks
    P()
    P("5. CHECKS (MEASURED)")
    pc = ev["plan_check"]
    okc = sum(1 for e in pc if e["match"])
    P(f"  plan self-check (our swap accounts vs the first real swap by someone else on the pool): {okc} match of {len(pc)} ({pct(okc, len(pc))}); mismatches: {len(pc) - okc}")
    for e in [e for e in pc if not e["match"]][:5]:
        P(f"    MISMATCH pool {e['pool']} sig {e['sig'][:20]}.. diffs {e['diffs']}")
    ata_in = sum(1 for e in pc if e.get("ata_in")); ata_out = sum(1 for e in pc if e.get("ata_out"))
    P(f"    their token accounts were plain ATAs (as our plan uses): input {ata_in}, output {ata_out} of {len(pc)}")
    nplans = sum(len(e.get("plans") or []) for e in creates.values())
    P(f"  plans built: {nplans} sizes over {sum(1 for e in creates.values() if e.get('plans'))} creations; orders handed to the lane ({start.get('lane', 'log')}): {sum(1 for e in creates.values() if e.get('disposition'))}")
    # filter pass rate, and the bot's decision against the Python reference (study rules)
    cls = collections.Counter(e["class"] for e in creates.values())
    npass = sum(1 for e in creates.values() if e["pass"])
    P(f"  creations in the journal: {len(creates)}; class A {cls.get('A', 0)}, B {cls.get('B', 0)}, C {cls.get('C', 0)}, unknown config {cls.get('?', 0)};"
      f" passing the filter at the creation: {npass} ({pct(npass, len(creates))}); passing late (config came after): {sum(1 for e in ld if e['pass_late'])}")
    why = collections.Counter(r for e in creates.values() for r in e["reasons"])
    P("  failing reasons (a creation can have several): " + ", ".join(f"{k} {v}" for k, v in why.most_common()))
    agree = dis = uni = 0
    for c in seen:
        e = creates[c["sig"]]
        if c["config"] not in cfgs:
            continue
        k, w = L.decide(cfgs[c["config"]], c["mint"])
        if not [x for x in w if x in ("class_A", "class_B", "quote_not_sol", "fee_not_flat", "fee_above_max")]:
            uni += 1
        if e["cfg_known"]:
            ours = set(e["reasons"]) - {"exec_only", "curve_full_at_creation", "dev_buy_fails", "dev_buy_exact_out", "plan_math"}
            if (k == e["class"]) and (set(w) == ours):
                agree += 1
            else:
                dis += 1
    py_pass = sum(1 for c in tc if c["config"] in cfgs and not L.decide(cfgs[c["config"]], c["mint"])[1])
    P(f"  the bot's class and filter reasons against the study's rules recomputed in Python from the config accounts: {agree} agree, {dis} differ")
    P(f"  on the tape while the bot ran: {len(tc)} creations, class C + SOL + flat fee <= 5% (the study's universe): {uni} ({pct(uni, len(seen))} of those seen);"
      f" universe + R5 by the Python rules: {py_pass} ({pct(py_pass, len(tc))}). The study's census: universe 10.7%, universe + R5 5.5% of all pools")
    # gaps
    st = sorted(e["t"] / 1e9 for e in ev["status"])
    gaps = [(x, y) for x, y in zip(st, st[1:]) if y - x > 150]
    P(f"  bot: {len(ev['start'])} start(s), {len(ev['fault'])} fault line(s), status records {len(st)}; gaps over 150 s between status records: {len(gaps)}")
    for x, y in gaps[:8]:
        P(f"    no status from {pkt(x)} to {pkt(y)} PKT ({(y - x) / 60:.1f} min)")
    if ev["summary"]:
        s = ev["summary"][-1]
        for f in s.get("feeds", []):
            P(f"    feed {f['name']}: {f['msgs']:,} messages, {f['dbc_txs']:,} DBC txs, {f['reconnects']} reconnects, {f['errors']} errors, {f['drops']} dropped")
        P(f"    tape lines {s.get('tape_lines', 0):,} (tape {'on' if s.get('tape_on') else 'OFF'}), slots written {s.get('slots', 0):,}, unresolved lookup-table instructions {s.get('unresolved', 0)}")
    P(f"  recorder tape: buckets {pkt(b[0]) if b else '-'} to {pkt(b[-1] + 300) if b else '-'} PKT, missing 5-minute buckets inside: {len(missing)}; lines in the recorder's gaps.jsonl: {rec_gaps}")
    for f in ev["fault"][:10]:
        P(f"    FAULT {pkt(f['t'] / 1e9)}: {f['text'][:160]}")
    if a.out:
        open(a.out, "w").write("\n".join(OUT) + "\n")


if __name__ == "__main__":
    main()
