#!/usr/bin/env python3
"""korrace_cmp.py OUT_FILE JOURNAL [MORE_FILES ...] [--hole-s 1.0] [--edge-s 2.0]

Compare the file of the measuring tool `korrace` (a new entries stream, e.g. "korona") with what the engine's own feeds saw, from the
engine's journal of the same hours. Both were stamped on the same machine with the same clock (CLOCK_REALTIME ns), so no clock is
corrected here. Nothing is sent anywhere; the files are read as streams (the journal may be gigabytes; a *.zst is read through `zstd -dc`).

What it reads from the engine's files (every record that carries a FEED'S OWN ARRIVAL TIME of a transaction; nothing else is used):
  react_watch            (journal)  a watched wallet's transaction: `sig`, `slot`, `feeds: [{feed, t}]` = every feed's arrival
  presend_attempt_land   (journal)  the trades around one of our tries (`d` = the dump that set it off, `between`, `after`) and the try
                                    itself: `sig8` (base58 of the signature's first 8 bytes) or `sig`, `slot`, `first_rx` = the first
                                    arrival on any feed, `t` = the arrival on the executed feed
  race_tx                (the engine's .obs.jsonl, if given as a further file)  `sig8` (hex of the first 8 bytes), `slot`, `t` = the
                                    first arrival, `first` = that feed, `lag_us` = every other feed's delay. The richest by count (the
                                    tagged transactions and 1 in 20 of the rest), so copy that file too when it exists
  sp1_slot               (journal)  `slot`, `client` = the client of that slot's leader (a leader holds 4 slots in a row)
All of these carry a signature, so the join is by signature (its first 8 bytes, which is what the tool writes). Slots are used for the
completeness questions (which slots came at all) and for the split by leader client, never to guess a time.

Sign of every difference: new stream minus ours, in ms. MINUS = THE NEW STREAM CAME FIRST.
"""
import sys, json, subprocess, datetime

B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
B58I = {c: i for i, c in enumerate(B58)}
PKT = datetime.timezone(datetime.timedelta(hours=5))
QS = (0.05, 0.25, 0.50, 0.75, 0.95)
SRC_NAMES = {
    "watch": "watched wallets (react_watch)",
    "dump": "the dumps our tries answered (landing records, d)",
    "near": "other trades around our tries (landing records)",
    "own": "our own tries (landing records)",
    "race": "the engine's feed race sample (race_tx)",
}


def key_of_sig(sig):
    """hex of the first 8 bytes of a base58 signature (64 bytes)"""
    n = 0
    for c in sig:
        n = n * 58 + B58I[c]
    return "%016x" % (n >> (56 * 8))


def key_of_sig8(s):
    """hex of a base58 string of the signature's first 8 bytes"""
    n = 0
    for c in s:
        n = n * 58 + B58I[c]
    return "%016x" % n


def pct(sorted_v, q):
    """the q-quantile of a sorted list, straight line between neighbours"""
    if not sorted_v:
        return None
    x = q * (len(sorted_v) - 1)
    lo = int(x)
    hi = min(lo + 1, len(sorted_v) - 1)
    return sorted_v[lo] + (sorted_v[hi] - sorted_v[lo]) * (x - lo)


def dist(v):
    v = sorted(v)
    n = len(v)
    first = sum(1 for x in v if x < 0)
    return {"n": n, "first": first, "share_first": (first / n if n else None), "q": [pct(v, q) for q in QS],
            "first_by_1ms": sum(1 for x in v if x <= -1.0), "first_by_5ms": sum(1 for x in v if x <= -5.0),
            "lead_med": pct([-x for x in v if x < 0][::-1], 0.5), "trail_med": pct([x for x in v if x >= 0], 0.5)}


def open_text(path):
    if path.endswith(".zst"):
        p = subprocess.Popen(["zstd", "-dc", path], stdout=subprocess.PIPE, text=True, errors="replace")
        return p.stdout
    return open(path, "r", errors="replace")


def tool_bounds(path):
    """the first and the last message time of the tool's file (its head and its tail only)"""
    def times(chunk):
        out = []
        for l in chunk.split("\n"):
            f = l.split(" ", 2)
            if len(f) == 3 and f[0].isdigit() and len(f[0]) >= 18 and f[1].isdigit():
                out.append(int(f[0]))
        return out
    with open(path, "rb") as f:
        head = f.read(1 << 20).decode("ascii", "replace")
        f.seek(0, 2)
        size = f.tell()
        f.seek(max(0, size - (4 << 20)))
        tail = f.read().decode("ascii", "replace")
    a, b = times(head), times(tail[tail.find("\n") + 1:] if size > (4 << 20) else tail)
    if not a or not b:
        return None
    return min(a), max(b)


class Engine:
    """what the engine's feeds saw: key -> [first_t, slot, {feed: t}, sources]"""

    def __init__(self):
        self.tx = {}
        self.client = {}          # slot // 4 -> client
        self.exec_feed = {}       # name -> count (react_watch feeds with executed = true)
        self.records = {"react_watch": 0, "presend_attempt_land": 0, "race_tx": 0, "sp1_slot": 0}
        self.bad = 0

    def put(self, key, first, slot, feeds, src):
        e = self.tx.get(key)
        if e is None:
            self.tx[key] = [first, slot, dict(feeds), {src}]
            return
        if first is not None and (e[0] is None or first < e[0]):
            e[0] = first
        if e[1] is None:
            e[1] = slot
        for f, t in feeds.items():
            if f not in e[2] or t < e[2][f]:
                e[2][f] = t
        e[3].add(src)

    def read(self, path, t_lo, t_hi):
        inwin = lambda t: t is not None and t_lo <= t <= t_hi
        with open_text(path) as fh:
            for l in fh:
                try:
                    if '"ev":"react_watch"' in l:
                        r = json.loads(l)
                        feeds = {f["feed"]: f["t"] for f in r.get("feeds") or [] if f.get("t")}
                        if not feeds:
                            continue
                        for f in r["feeds"]:
                            if f.get("executed") is True:
                                self.exec_feed[f["feed"]] = self.exec_feed.get(f["feed"], 0) + 1
                        first = min(feeds.values())
                        if inwin(first):
                            self.records["react_watch"] += 1
                            self.put(key_of_sig(r["sig"]), first, r.get("slot"), feeds, "watch")
                    elif '"ev":"presend_attempt_land"' in l:
                        r = json.loads(l)
                        self.records["presend_attempt_land"] += 1
                        rows = [("dump", r.get("d"))] + [("near", x) for x in (r.get("between") or [])] + [("near", x) for x in (r.get("after") or [])]
                        for src, x in rows:
                            if not x or not x.get("sig8"):
                                continue
                            first = x.get("first_rx") or None
                            ex = x.get("t") or None
                            t = first if first is not None else ex
                            if inwin(t):
                                self.put(key_of_sig8(x["sig8"]), t if first is None else first, x.get("slot"), {"\x00exec": ex} if ex else {}, src)
                        if r.get("sig") and r.get("first_rx") and r.get("slot") and inwin(r["first_rx"]):
                            self.put(key_of_sig(r["sig"]), r["first_rx"], r["slot"], {"\x00exec": r["t"]} if r.get("t") else {}, "own")
                    elif '"ev":"race_tx"' in l:
                        r = json.loads(l)
                        t = r.get("t")
                        if inwin(t) and r.get("sig8"):
                            self.records["race_tx"] += 1
                            feeds = {r["first"]: t}
                            for f, us in (r.get("lag_us") or {}).items():
                                feeds[f] = t + int(us * 1000)
                            self.put(r["sig8"].rjust(16, "0"), t, r.get("slot"), feeds, "race")
                    elif '"ev":"sp1_slot"' in l:
                        r = json.loads(l)
                        if isinstance(r.get("client"), str) and isinstance(r.get("slot"), int):
                            self.records["sp1_slot"] += 1
                            self.client[r["slot"] // 4] = r["client"]
                except (ValueError, KeyError, TypeError):
                    self.bad += 1

    def finish(self):
        """name the executed feed of the landing records (the feed react_watch marks `executed`), and fold it in"""
        name = max(self.exec_feed, key=self.exec_feed.get) if self.exec_feed else "executed feed"
        for e in self.tx.values():
            t = e[2].pop("\x00exec", None)
            if t is not None and (name not in e[2] or t < e[2][name]):
                e[2][name] = t
            if e[0] is None and e[2]:
                e[0] = min(e[2].values())
        return name


def read_tool(path, eng_keys, hole_ns):
    """one pass over the tool's file"""
    T = {"name": "?", "starts": 0, "msgs": 0, "txs": 0, "new_txs": 0, "bad_msgs": 0, "broken_lines": 0, "t0": None, "t1": None,
         "spans": [], "holes": [], "downs": [], "slots": {}, "seen": {}, "ended": None}
    seen, slots = T["seen"], T["slots"]
    span = None          # [t_connect, t_last] of the stream that is open
    prev = None          # the previous message's time in this stream
    ended = None         # (when the last stream was over, why), until the next one opens

    def close(t_end, why):
        nonlocal span, prev, ended
        if span is not None:
            t_end = span[1] if t_end is None else t_end
            if prev is not None and t_end - prev > hole_ns:
                T["holes"].append((prev, t_end))      # silent up to the stream's end
            T["spans"].append((span[0], t_end))
            ended = (t_end, why)
        span, prev = None, None

    with open_text(path) as fh:
        for l in fh:
            if l.startswith("#"):
                f = l.rstrip("\n").split(" ", 2)
                try:
                    if f[0] == "#korrace":
                        close(None, "the tool was killed and started again")
                        T["starts"] += 1
                        T["ended"] = None
                        for kv in l.split():
                            if kv.startswith("name="):
                                T["name"] = kv[5:]
                    elif f[0] == "#C":
                        t = int(f[1])
                        close(None, "?")
                        if ended is not None:
                            T["downs"].append((ended[0], t, ended[1]))
                        span = [t, t]
                        prev = t                              # silence after the stream opened counts as a hole too
                    elif f[0] == "#D":
                        close(int(f[1]), f[2] if len(f) > 2 else "?")
                    elif f[0] == "#B":
                        T["bad_msgs"] += 1
                    elif f[0] == "#E":
                        close(int(f[1]), "?")
                        if ended is not None:
                            ended = (ended[0], "the tool was not running")
                        T["ended"] = f[2] if len(f) > 2 else "?"
                except (ValueError, IndexError):
                    T["broken_lines"] += 1
                continue
            f = l.split(" ")
            if len(f) != 5 or not l.endswith("\n"):
                T["broken_lines"] += 1
                continue
            try:
                t, slot, ntx = int(f[0]), int(f[1]), int(f[3])
            except ValueError:
                T["broken_lines"] += 1
                continue
            T["msgs"] += 1
            T["txs"] += ntx
            if T["t0"] is None:
                T["t0"] = t
            T["t1"] = t
            if span is None:
                span = [t, t]       # a file without marks: one span
            span[1] = t
            if prev is not None and t - prev > hole_ns:
                T["holes"].append((prev, t))
            prev = t
            s = slots.get(slot)
            if s is None:
                slots[slot] = [t, 1, ntx]
            else:
                s[1] += 1
                s[2] += ntx
            sg = f[4]
            if sg[0] != "-":
                n = (len(sg) - 1) // 16
                T["new_txs"] += n
                for i in range(0, n * 16, 16):
                    k = sg[i:i + 16]
                    if k in eng_keys and k not in seen:
                        seen[k] = (t, slot)
    close(None, "?")
    return T


def compare(out_file, journals, hole_s=1.0, edge_s=2.0):
    b = tool_bounds(out_file)
    if b is None:
        raise SystemExit("no message line in %s" % out_file)
    eng = Engine()
    for j in journals:
        eng.read(j, b[0] - 10_000_000_000, b[1] + 10_000_000_000)
    exec_name = eng.finish()
    T = read_tool(out_file, eng.tx, int(hole_s * 1e9))
    edge = int(edge_s * 1e9)
    spans = [(a + edge, z - edge) for a, z in T["spans"] if z - a > 2 * edge]

    def eligible(t):
        return any(a <= t <= z for a, z in spans)

    res = {"name": T["name"], "exec_feed": exec_name, "tool": T, "engine_records": eng.records, "engine_bad_lines": eng.bad,
           "connected_min": sum(z - a for a, z in T["spans"]) / 6e10, "wall_min": (T["t1"] - T["t0"]) / 6e10 if T["t0"] else 0.0,
           "edge_s": edge_s, "hole_s": hole_s}
    n_eng = n_out = 0
    by_src_eng, by_src_both = {}, {}
    d_all, d_feed, d_client, d_src = [], {}, {}, {}
    first_feed = {}
    missed_slot_absent = missed_slot_present = 0
    missed = []
    eng_slots = set()
    client_known = 0
    for k, (first, slot, feeds, srcs) in eng.tx.items():
        if first is None:
            continue
        if not eligible(first):
            n_out += 1
            continue
        n_eng += 1
        if slot is not None:
            eng_slots.add(slot)
        for s in srcs:
            by_src_eng[s] = by_src_eng.get(s, 0) + 1
        hit = T["seen"].get(k)
        if hit is None:
            if slot is not None and slot in T["slots"]:
                missed_slot_present += 1
            else:
                missed_slot_absent += 1
            if len(missed) < 20:
                missed.append((k, slot, first))
            continue
        d = (hit[0] - first) / 1e6
        d_all.append(d)
        for s in srcs:
            by_src_both[s] = by_src_both.get(s, 0) + 1
            d_src.setdefault(s, []).append(d)
        for f, t in feeds.items():
            d_feed.setdefault(f, []).append((hit[0] - t) / 1e6)
        if len(feeds) >= 2:
            ff = min(feeds, key=feeds.get)
            first_feed[ff] = first_feed.get(ff, 0) + 1
        c = eng.client.get((slot if slot is not None else hit[1]) // 4)
        if c is not None:
            client_known += 1
            d_client.setdefault(c, []).append(d)
    res.update({
        "engine_txs": n_eng, "engine_txs_outside": n_out, "both": len(d_all), "coverage": (len(d_all) / n_eng if n_eng else None),
        "missed": n_eng - len(d_all), "missed_slot_absent": missed_slot_absent, "missed_slot_present": missed_slot_present, "missed_sample": missed,
        "by_src_engine": by_src_eng, "by_src_both": by_src_both,
        "vs_first": dist(d_all), "vs_feed": {f: dist(v) for f, v in d_feed.items()}, "by_client": {c: dist(v) for c, v in d_client.items()},
        "by_src": {s: dist(v) for s, v in d_src.items()}, "first_feed": first_feed, "client_known": client_known, "client_groups": len(eng.client),
    })
    # slots
    ts = T["slots"]
    res["engine_slots"] = len(eng_slots)
    res["engine_slots_missing"] = sorted(s for s in eng_slots if s not in ts)
    if ts:
        lo, hi = min(ts), max(ts)
        res["slot_range"] = (lo, hi, hi - lo + 1, len(ts))
    else:
        res["slot_range"] = (0, 0, 0, 0)
    res["holes"] = [(a, z) for a, z in T["holes"]]
    res["hole_s_total"] = sum(z - a for a, z in T["holes"]) / 1e9
    res["downs"] = T["downs"]
    res["down_s_total"] = sum(z - a for a, z, _ in T["downs"]) / 1e9
    return res


def clock(t_ns):
    return datetime.datetime.fromtimestamp(t_ns / 1e9, PKT).strftime("%-d %b %-I:%M:%S %p")


def ms(x):
    if x is None:
        return "     -"
    return "%+.2f" % x


def row(label, d, width=34):
    if not d["n"]:
        return "  %-*s %9s" % (width, label, "0")
    return "  %-*s %9s %8.1f %%   %8s %8s %8s %8s %8s" % (width, label, "{:,}".format(d["n"]), 100.0 * d["share_first"], *[ms(q) for q in d["q"]])


def head(width=34):
    return "  %-*s %9s %10s   %8s %8s %8s %8s %8s" % (width, "", "in both", "new first", "5 %", "25 %", "50 %", "75 %", "95 %")


def render(r, out_file="", journals=()):
    T = r["tool"]
    name = r["name"]
    L = []
    say = L.append
    say('KORRACE: the new stream "%s" against the feeds the engine has' % name)
    if out_file:
        say("  tool file: %s" % out_file)
    for j in journals:
        say("  engine file: %s" % j)
    if r.get("both"):
        say("IN SHORT: the new stream showed {:.1f} % of what our feeds saw ({:,} of {:,}); it was first on {:.1f} % of those; the middle difference was {} ms".format(
            100.0 * r["coverage"], r["both"], r["engine_txs"], 100.0 * r["vs_first"]["share_first"], ms(r["vs_first"]["q"][2])))
        say("          (new stream minus our first feed; minus = the new stream came first)")
    say("")
    say("1. TIME COVERED")
    if T["t0"] is None:
        say("  no message in the tool's file")
        return "\n".join(L)
    say("  %.1f minutes with the stream open (%s to %s PKT; %.1f minutes from the first message to the last)" % (r["connected_min"], clock(T["t0"]), clock(T["t1"]), r["wall_min"]))
    say("  the tool was started %d time%s, lost its stream %d time%s (%.1f s without a stream)%s" % (T["starts"], "" if T["starts"] == 1 else "s", len(r["downs"]),
        "" if len(r["downs"]) == 1 else "s", r["down_s_total"], "" if T["ended"] else "; THE FILE HAS NO END MARK (the tool was killed or still runs)"))
    say("  it read {:,} messages of {:,} slots with {:,} transactions ({:,} of them first sights)".format(T["msgs"], len(T["slots"]), T["txs"], T["new_txs"]))
    if T["bad_msgs"] or T["broken_lines"]:
        say("  {:,} messages it could not read as entries; {:,} broken lines in its file".format(T["bad_msgs"], T["broken_lines"]))
    say("")
    say("2. HOW COMPLETE (coverage)")
    say("  transactions the engine's feeds saw in that time, with a feed's own arrival time in the files given: {:,}".format(r["engine_txs"]))
    for s, label in SRC_NAMES.items():
        if r["by_src_engine"].get(s):
            say("      {:>9,}  {}".format(r["by_src_engine"][s], label))
    if not r["engine_txs"]:
        say("  NONE: the engine's file holds no timed record for these minutes (wrong journal, or the run had stopped)")
        return "\n".join(L)
    say("  the new stream also showed {:,} of them = {:.2f} %".format(r["both"], 100.0 * r["coverage"]))
    if r["missed"]:
        say("  not shown: {:,} ({:,} in slots the new stream delivered nothing of, {:,} in slots it delivered in part)".format(r["missed"], r["missed_slot_absent"], r["missed_slot_present"]))
    say("  left out of the count: {:,} the engine saw while the tool had no stream or within {:.0f} s of a stream's start or end".format(r["engine_txs_outside"], r["edge_s"]))
    say("  (the engine's records are a sample of its traffic: watched wallets, the trades around our tries, the race sample. The share holds for that sample)")
    say("")
    say("3. WHO WAS FIRST (the {:,} transactions in both). ms = new stream minus ours; MINUS = THE NEW STREAM CAME FIRST".format(r["both"]))
    d = r["vs_first"]
    if d["n"]:
        say("  against OUR FIRST FEED (whichever of our feeds had it first):")
        say("    the new stream was first on {:.1f} % ({:,} of {:,}); first by 1 ms or more on {:.1f} %, by 5 ms or more on {:.1f} %".format(
            100.0 * d["share_first"], d["first"], d["n"], 100.0 * d["first_by_1ms"] / d["n"], 100.0 * d["first_by_5ms"] / d["n"]))
        say("    difference:   5 %: " + ms(d["q"][0]) + "   25 %: " + ms(d["q"][1]) + "   50 %: " + ms(d["q"][2]) + "   75 %: " + ms(d["q"][3]) + "   95 %: " + ms(d["q"][4]) + "  ms")
        say("    when it was first it led by %s ms (median); when it was not, it trailed by %s ms (median)" % (
            "-" if d["lead_med"] is None else "%.2f" % d["lead_med"], "-" if d["trail_med"] is None else "%.2f" % d["trail_med"]))
        say("  by kind of transaction:")
        say(head(52))
        for s, label in SRC_NAMES.items():
            if s in r["by_src"]:
                say(row(label, r["by_src"][s], 52))
    say("")
    say("4. AGAINST EACH FEED WE HAVE (the transactions that feed and the new stream both showed)")
    say(head())
    for f in sorted(r["vs_feed"], key=lambda f: -r["vs_feed"][f]["n"]):
        say(row(f, r["vs_feed"][f]))
    if r["first_feed"]:
        tot = sum(r["first_feed"].values())
        say("  our first feed today, where the record names every feed: " + ", ".join("%s %.0f %%" % (f, 100.0 * n / tot) for f, n in sorted(r["first_feed"].items(), key=lambda x: -x[1])))
    if r["exec_feed"] in r["vs_feed"]:
        say('  ("%s" is the executed feed: it shows a transaction after it ran, so it is late by design)' % r["exec_feed"])
    say("")
    say("5. BY THE LEADER'S CLIENT (against our first feed)")
    if r["by_client"]:
        say("  the journal names the client only for leaders we sent a try to: {:,} of the {:,} transactions in both ({:,} leader turns)".format(r["client_known"], r["both"], r["client_groups"]))
        say(head())
        for c in sorted(r["by_client"], key=lambda c: -r["by_client"][c]["n"]):
            say(row(c, r["by_client"][c]))
    else:
        say("  the engine's file names no leader client for these minutes (no sp1_slot record): no split")
    say("")
    say("6. HOLES")
    h = r["holes"]
    if h:
        worst = max(h, key=lambda x: x[1] - x[0])
        say("  stretches of more than %.1f s with nothing from the new stream while its stream was open: %d, %.1f s in all; the longest %.1f s at %s PKT" % (
            r["hole_s"], len(h), r["hole_s_total"], (worst[1] - worst[0]) / 1e9, clock(worst[0])))
        for a, z in sorted(h, key=lambda x: x[0] - x[1])[:10]:
            say("      %6.1f s from %s PKT" % ((z - a) / 1e9, clock(a)))
    else:
        say("  no stretch of more than %.1f s with nothing while the stream was open" % r["hole_s"])
    for a, z, why in r["downs"][:10]:
        say("  no stream for %.1f s from %s PKT: %s" % ((z - a) / 1e9, clock(a), why[:120]))
    lo, hi, span, got = r["slot_range"]
    say("  slots: the engine's timed records name {:,} slots in that time; the new stream delivered {:,} of them".format(r["engine_slots"], r["engine_slots"] - len(r["engine_slots_missing"])))
    if r["engine_slots_missing"]:
        say("      missing: " + ", ".join(str(s) for s in r["engine_slots_missing"][:12]) + (" ..." if len(r["engine_slots_missing"]) > 12 else ""))
    if span:
        say("  slot numbers with nothing inside its own range: {:,} of {:,} ({:.1f} %; a slot its leader skipped looks the same, so this is a ceiling)".format(span - got, span, 100.0 * (span - got) / span))
    say("")
    say("7. WHAT THESE NUMBERS CAN AND CANNOT SAY")
    say("  CAN: both sides were stamped on the same machine with the same clock, so a difference is a real difference in arrival at")
    say("  this machine; no clock was lined up. CANNOT: (a) entries are transactions BEFORE they run: seeing one early does not say it")
    say("  succeeded, and a block can still be dropped; (b) every stamp is taken in user space after the gRPC decode (the tool as the")
    say("  engine's gRPC feeds), so it holds the process's own delay: the tool ran at the lowest priority and any wait for a core counts")
    say("  AGAINST the new stream (its own worst wake-up delay is in FILE.log, wake_late_max_ms); (c) the engine's records are a sample")
    say("  (watched wallets, trades near our tries), not all traffic; (d) being first to SEE is not landing first: that needs a live test.")
    return "\n".join(L)


def main(argv):
    args, hole_s, edge_s = [], 1.0, 2.0
    i = 0
    while i < len(argv):
        if argv[i] == "--hole-s":
            hole_s = float(argv[i + 1]); i += 2
        elif argv[i] == "--edge-s":
            edge_s = float(argv[i + 1]); i += 2
        elif argv[i] in ("-h", "--help"):
            print(__doc__); return 0
        else:
            args.append(argv[i]); i += 1
    if len(args) < 2:
        print(__doc__)
        return 1
    r = compare(args[0], args[1:], hole_s, edge_s)
    text = render(r, args[0], args[1:])
    try:
        lines = open(args[0] + ".log", errors="replace").read().split("\n")
        late = [float(x.split("wake_late_max_ms=")[1].split()[0]) for x in lines if "wake_late_max_ms=" in x]
        over = [int(x.split("wake_late_over_2ms=")[1].split()[0]) for x in lines if "wake_late_over_2ms=" in x]
        rss = [float(x.split("rss_mb=")[1].split()[0]) for x in lines if "rss_mb=" in x]
        if late:
            text += "\n  the tool itself (%s.log): worst wake-up delay %.2f ms, %d wake-ups more than 2 ms late, most memory %.1f MB" % (
                args[0].split("/")[-1], max(late), max(over) if over else 0, max(rss) if rss else 0.0)
    except OSError:
        pass
    print(text)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
