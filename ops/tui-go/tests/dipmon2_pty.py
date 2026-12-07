#!/usr/bin/env python3
"""dipmon v2 in a real pty: a run opens on NOW (NET, NEEDS YOU, ARMS, LAST TRADES), the tabs switch (1-6, tab), ARMS
shows T2's / RA's shadow paper next to live, selects an arm and enter opens its trades, TRADES
selects / opens a trade's DETAIL / sorts / filters / finds a mint, c writes the mint as OSC 52, LOG is v1's Log tab,
no mouse capture by default and M turns it on, ? shows the help, q quits (exit 0). Then the run list (--view): the list
appears, Enter opens the selected run in dipmon v2, q comes back, q quits.
    python3 tests/dipmon2_pty.py [--bin dipmon-v2] [--file RUN.jsonl] [--dir RUNS_DIR]"""
import argparse
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from ptygo import Pty  # noqa: E402


def until(p, pred, timeout=20.0):
    end = time.time() + timeout
    while time.time() < end:
        p.pump(0.1)
        if pred(p.text()):
            return True
    return False


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", default=os.environ.get("DIPMON2_BIN", "/home/it/sniper-studies/sniper-dipmon2-build/dipmon-v2"))
    ap.add_argument("--file", default=os.environ.get("DIPMON2_FILE", "/home/it/sniper-data/runs/ams_r126/dip_ams_r126.jsonl"))
    ap.add_argument("--dir", default=os.environ.get("DIPVIEW_DATA", "/home/it/sniper-data/runs/ams/runs"))
    ap.add_argument("--cache", default=os.environ.get("DIPMON2_CACHE", "off"))
    a = ap.parse_args()
    fails = []

    def check(ok, what):
        print(("PASS " if ok else "FAIL ") + what)
        if not ok:
            fails.append(what)

    env = {"TERM": "xterm-256color"}
    p = Pty(a.bin, ["--file", a.file, "--usd", "60", "--no-usd", "--load-duty", "0", "--cache", a.cache, "--sound", "off"], rows=45, cols=150, env=env)
    check(until(p, lambda s: "RUN P&L" in s and "ARMS" in s and "LAST TRADES" in s, 60), "NOW: v1's look (RUN P&L, ARMS, LAST TRADES)")
    s = p.text()
    check("THIS RUN" in s and "WALLET" in s and "NEEDS YOU" in s and "LANES" in s and "SAFETY" in s, "NOW: THIS RUN, RUN / WALLET, NEEDS YOU, LANES, SAFETY")
    check("split" in s and "per hour" in s and "regular" not in s, "NOW: the split is T2 / RA (no regular)")
    check("1 NOW" in s and "2 TRADES" in s and "3 ARMS" in s and "4 FILTERS" in s and "5 OTHER" in s and "6 LOG" in s, "six tabs")
    check(not any(x in s for x in ("Overview", "IMIT1", "Stats", "QUIET & PAPER")), "no v1 tabs / regular / config clutter")
    raw = bytes(p.raw_tail)
    check(not any(x in raw for x in (b"\x1b[?1000h", b"\x1b[?1002h", b"\x1b[?1003h")), "no mouse capture by default")
    p.send("2", 0.6)
    check(until(p, lambda s: "TRADES all" in s and "▸" in s), "2: TRADES (v1's table, a selected row)")
    check(until(p, lambda s: "DETAIL" in s and "setup" in s and "our buy" in s, 5), "TRADES: the DETAIL pane")
    p.raw_tail.clear()
    p.send("down", 0.3)
    p.send("enter", 0.6)
    check(until(p, lambda s: "mint     " in s and "gmgn" in s, 5), "enter: the trade's details")
    p.send("esc", 0.4)
    p.send("o", 0.4)
    check(until(p, lambda s: "sort " in s, 5), "o: v1's sort")
    p.send("f", 0.4)
    check(until(p, lambda s: "TRADES pre-send" in s, 5), "f: v1's filter")
    for _ in range(5):
        p.send("f", 0.2)
    p.raw_tail.clear()
    p.send("c", 0.5)
    check(b"\x1b]52;c;" in bytes(p.raw_tail), "c: OSC 52 clipboard write")
    p.send("/", 0.3)
    p.send("zzzz", 0.5)
    p.send("enter", 0.4)
    check(until(p, lambda s: "no trades" in s, 5), "/: v1's find (no match)")
    p.send("esc", 0.4)
    p.send("3", 0.6)
    check(until(p, lambda s: "ARMS" in s and "money" in s and "P&L over the run" in s and "LIVE" in s and "PAPER" in s), "3: ARMS (list + the T2 view)")
    rows = [l.split("│")[1] for l in p.text().split("\n") if l.startswith("│") and len(l.split("│")) > 1 and any(g in l.split("│")[1] for g in "●◐○▲")]
    check(rows and not any(c in r for r in rows for c in "▁▂▃▄▅▆▇█") and any(0x2800 < ord(c) <= 0x28ff for r in rows for c in r),
          "ARMS: braille money lines (no block bars)")
    p.send("s", 0.4)
    check(until(p, lambda s: "ARMS" in s and "paper  money" not in s, 5), "s: money lines off")
    p.send("s", 0.4)
    check(until(p, lambda s: "paper  money" in s, 5), "s: money lines on")
    check(until(p, lambda s: "PAPER · its shadow" in s and "armed live" in s and "live filled" in s and "live÷paper" in s, 5),
          "ARMS: T2's paper (its shadow, row c) next to live")
    p.send("down", 0.4)
    check(until(p, lambda s: "▸● RA" in s and ("no observatory file" in s or "live exit" in s), 5), "ARMS: RA's paper (the .obs.jsonl) or why not")
    p.send("down", 0.4)
    check(until(p, lambda s: "▸◐" in s and "PAPER" in s and "paper" in s, 5), "ARMS: down selects a log arm")
    p.send("home", 0.3)
    p.send("enter", 0.6)
    check(until(p, lambda s: "TRADES all" in s and "arm T2" in s, 5), "ARMS enter: TRADES with that arm")
    p.send("esc", 0.4)
    check(until(p, lambda s: "TRADES all" in s and "arm T2" not in s, 5), "esc clears the arm")
    p.send("4", 0.6)
    check(until(p, lambda s: "FILTERS" in s and "LIVE · blocking" in s and "LOG · would block" in s and "blocked" in s), "4: FILTERS (v1's table look, LIVE / LOG)")
    p.send("5", 0.6)
    check(until(p, lambda s: "LANES" in s and "tries" in s and "land" in s), "5: OTHER (LANES panel)")
    p.send("6", 0.6)
    check(until(p, lambda s: "LOG " in s and ("following" in s or "no log lines" in s)), "6: LOG (v1's tab)")
    p.send("tab", 0.5)
    check(until(p, lambda s: "ARMS" in s and "RUN P&L" in s), "tab wraps to NOW")
    p.send("?", 0.5)
    check(until(p, lambda s: "ICONS" in s and "HELP" in s), "?: help")
    p.send("x", 0.4)
    p.raw_tail.clear()
    p.send("M", 0.5)
    check(any(x in bytes(p.raw_tail) for x in (b"\x1b[?1002h", b"\x1b[?1003h", b"\x1b[?1000h")), "M: mouse capture on")
    p.send("q", 0.3)
    st = p.wait(10)
    check(st == 0, "q quits (exit %s)" % st)

    if os.path.isdir(a.dir):
        p = Pty(a.bin, ["--view", "--dir", a.dir, "--usd", "60", "--no-usd", "--load-duty", "0", "--cache", a.cache, "--sound", "off"], rows=40, cols=160, env=env)
        check(until(p, lambda s: "RUNS" in s and "start" in s, 30), "--view shows the run list")
        p.send("enter", 0.5)
        check(until(p, lambda s: "1 NOW" in s and "RUN P&L" in s, 60), "enter opens the run in dipmon v2")
        p.send("q", 0.5)
        check(until(p, lambda s: "RUNS" in s and "start" in s, 10), "q in dipmon v2 returns to the list")
        check(p.poll() is None, "the list still running")
        p.send("q", 0.3)
        st = p.wait(10)
        check(st == 0, "q quits the list (exit %s)" % st)
    print("ALL PASS" if not fails else "FAILED: " + "; ".join(fails))
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
