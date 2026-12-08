#!/usr/bin/env python3
"""NET parity between the binaries: dipmon v2's NET (--snapshot --json "net") must equal dipmon v1's RUN P&L
("total_lamports") on the same run files, to the lamport; and so must v2's trades' P&L (sum) vs v1's.
    python3 tests/net_parity.py [--v1 dipmon-go] [--v2 dipmon-v2] [--no-fixtures] RUN.jsonl ...
Besides the runs, the repo's dip69 SCH fixtures (internal/ui2/testdata/sch_log.jsonl / sch_live.jsonl, SYNTHETIC: SCH in log, then
live with 3 fills tagged "kind": "sch" next to a T2 fill) are checked from a copy in a temporary directory: an SCH fill counts in
NET like every other pre-send kind; v2's SCH trades and its P&L BY ARM KIND row "sch" are checked against the fixture's own sums.
And dip70's PAPER fixtures (paper_live.jsonl / paper_log.jsonl, SYNTHETIC: T2 + RA live with paper_model / _window / _pair / _status /
_drift records; log arms): the paper records change no NET number: v1 = v2 on the fixture and on a copy without its paper_* records,
NET with = NET without = the fixture's own money (realized + rent back - the failed tries' fees), the trades' P&L the same.
paper_switch.jsonl (arms switched from log to live: MC1 "kind": "mc1", PF1 / PF2 live records "kind": "pf1") also: one PF2 row (no
PF1 row), its live = the kind "pf1" money, every PF1 trade tagged PF2."""
import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
FIXTURES = [os.path.join(HERE, "..", "internal", "ui2", "testdata", f) for f in ("sch_log.jsonl", "sch_live.jsonl")]
PAPER_FIXTURES = [os.path.join(HERE, "..", "internal", "ui2", "testdata", f) for f in ("paper_live.jsonl", "paper_log.jsonl", "paper_switch.jsonl")]


def own_money(path):
    """a journal's live money of every kind: realized + rent back - the failed tries' fees (lamports)"""
    s = 0
    for line in open(path):
        o = json.loads(line)
        ev = o.get("ev")
        if ev == "presend_attempt_land" and o.get("res") != "ok":
            s -= o.get("fee") or 0
        elif ev == "presend_live_realized":
            s += o["pnl"]
        elif ev == "presend_live_ata_close" and o.get("ok"):
            s += o.get("delta") or 0
    return s


def fixture_sums(path):
    """the fixture's own live money: SCH (kind "sch") and T2 realized + rent back - failed tries' fees (lamports)"""
    kind_of_w, kind_of_mint = {}, {}
    sums = {"sch": 0, "t2": 0}
    n = {"sch": 0, "t2": 0}
    for line in open(path):
        o = json.loads(line)
        ev, k = o.get("ev"), o.get("kind") or "t2"
        if ev == "presend_live_arm":
            kind_of_w[o["w"]], kind_of_mint[o["mint"]] = k, k
        elif ev == "presend_attempt_land" and o.get("res") != "ok":
            sums[kind_of_w.get(o.get("w"), "t2")] -= o.get("fee") or 0
        elif ev == "presend_live_realized":
            sums[k] += o["pnl"]
            n[k] += 1
        elif ev == "presend_live_ata_close" and o.get("ok"):
            sums[kind_of_mint.get(o["mint"], "t2")] += o.get("delta") or 0
    return sums, n


def snap(binary, path, extra):
    out = subprocess.run([binary, "--file", path, "--snapshot", "--json", "--usd", "60", "--no-usd", "--load-duty", "0"] + extra,
                         capture_output=True, text=True, check=True).stdout
    return json.loads(out)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--v1", default=os.environ.get("DIPMON_BIN", "/home/it/sniper-handoff/dip67/dipmon-go-67"))
    ap.add_argument("--v2", default=os.environ.get("DIPMON2_BIN", "/home/it/sniper-studies/sniper-dipmon2-build/dipmon-v2"))
    ap.add_argument("--cache", default="off", help="v2's --cache (off: a straight lean load; a directory: resumed from its checkpoint)")
    ap.add_argument("--no-fixtures", action="store_true", help="only the runs given (not the SCH fixtures)")
    ap.add_argument("runs", nargs="*", default=[f"/home/it/sniper-data/runs/ams_r{r}/dip_ams_r{r}.jsonl" for r in (124, 125, 126)])
    a = ap.parse_args()
    tmp = None
    runs = list(a.runs)
    fx = {}
    pfx = []
    if not a.no_fixtures:
        tmp = tempfile.mkdtemp(prefix="net_parity_sch_")
        for i, f in enumerate(FIXTURES):
            if os.path.exists(f):
                d = os.path.join(tmp, f"dip_ams_r{127 + i}.jsonl")
                shutil.copyfile(f, d)
                fx[d] = f
                runs.append(d)
        for i, f in enumerate(PAPER_FIXTURES):
            if os.path.exists(f):
                d = os.path.join(tmp, f"dip_ams_r{130 + i}.jsonl")
                n = os.path.join(tmp, f"dip_ams_r{140 + i}.jsonl")  # the same journal without its paper records
                shutil.copyfile(f, d)
                with open(f) as src, open(n, "w") as dst:
                    dst.writelines(l for l in src if '"ev":"paper_' not in l)
                runs += [d, n]
                pfx.append((f, d, n))
    try:
        bad = check(a, runs, fx)
        bad += check_paper(a, pfx)
    finally:
        if tmp:
            shutil.rmtree(tmp, ignore_errors=True)
    print("ALL PASS" if not bad else f"{bad} FAILED")
    return 1 if bad else 0


def check(a, runs, fx):
    bad = 0
    for p in runs:
        if not os.path.exists(p):
            print("SKIP", p)
            continue
        v1 = snap(a.v1, p, [])
        v2 = snap(a.v2, p, ["--cache", a.cache])
        t1, t2 = v1["total_lamports"], v2["net"]
        ok = t1 == t2
        bad += not ok
        print(("PASS" if ok else "FAIL"), os.path.basename(p), "v1 RUN P&L", t1, "v2 NET", t2, f"({t2 / 1e9:+.4f} SOL)", "trades", len(v2["trades"] or []))
        if p in fx:  # an SCH fixture: NET = its own sums; SCH's trades are SCH's (never T2's)
            sums, n = fixture_sums(p)
            sch_tr = [x for x in v2["trades"] or [] if x["arm"] == "sch"]
            sch_row = [x for x in v2["arms"] or [] if x["key"] == "sch"]
            ok2 = (t2 == sums["sch"] + sums["t2"] and len(sch_tr) == n["sch"] and all(x["kind"] == "SCH" for x in sch_tr)
                   and sum(x["pnl"] for x in sch_tr) == sum(int(json.loads(l)["pnl"]) for l in open(p) if '"presend_live_realized"' in l and '"kind":"sch"' in l)
                   and len(sch_row) == 1 and (n["sch"] == 0 or sch_row[0]["live"] == sums["sch"]))
            bad += not ok2
            print(("PASS" if ok2 else "FAIL"), os.path.basename(fx[p]), "fixture: SCH", sums["sch"], f"({n['sch']} fills)", "T2", sums["t2"], f"({n['t2']} fills)",
                  "v2 SCH row", sch_row[0]["live"] if sch_row else None, "mode", sch_row[0]["mode"] if sch_row else None)
    return bad


def check_paper(a, pfx):
    """dip70: NET with the paper records = without them = the fixture's own money; the trades' P&L the same; v2's board has the paper"""
    bad = 0
    for f, d, n in pfx:
        w, wo = snap(a.v2, d, ["--cache", a.cache]), snap(a.v2, n, ["--cache", a.cache])
        own = own_money(d)
        tw = sorted((x["mint"], x["pnl"]) for x in w["trades"] or [])
        to = sorted((x["mint"], x["pnl"]) for x in wo["trades"] or [])
        p70 = w.get("paper70") or {}
        ok = w["net"] == wo["net"] == own and tw == to and p70.get("model") == "v2" and not wo.get("paper70")
        bad += not ok
        print(("PASS" if ok else "FAIL"), os.path.basename(f), "fixture: NET with paper", w["net"], "without", wo["net"], "own money", own,
              "trades", len(tw), "paper model", p70.get("model"), p70.get("sha"))
        if "paper_switch" in f:  # PF1 / PF2: one row PF2, its live = the kind "pf1" money, its trades PF2
            pf_own = kind_money(d, "pf1")
            for x, name in ((w, "with paper"), (wo, "without")):
                rows = {r["key"]: r for r in x["arms"] or []}
                tr = [t for t in x["trades"] or [] if t["arm"] in ("pf1", "pf2")]
                ok2 = ("pf1" not in rows and "pf2" in rows and rows["pf2"]["name"] == "PF2" and rows["pf2"]["live"] == pf_own and len(tr) > 0
                       and all(t["arm"] == "pf2" and t["kind"] == "PF2" for t in tr))
                bad += not ok2
                print(("PASS" if ok2 else "FAIL"), os.path.basename(f), f"PF2 one row ({name}): live", rows.get("pf2", {}).get("live"), "kind pf1 money", pf_own,
                      "trades", len(tr), "rows", sorted(rows))
    return bad


def kind_money(path, kind):
    """one arm kind's live money in a journal: realized + rent back - the failed tries' fees (lamports; the windows' kind)"""
    kind_of_w, kind_of_mint = {}, {}
    s = 0
    for line in open(path):
        o = json.loads(line)
        ev, k = o.get("ev"), o.get("kind") or "t2"
        if ev == "presend_live_arm":
            kind_of_w[o["w"]], kind_of_mint[o["mint"]] = k, k
        elif ev == "presend_attempt_land" and o.get("res") != "ok" and kind_of_w.get(o.get("w")) == kind:
            s -= o.get("fee") or 0
        elif ev == "presend_live_realized" and k == kind:
            s += o["pnl"]
        elif ev == "presend_live_ata_close" and o.get("ok") and kind_of_mint.get(o["mint"]) == kind:
            s += o.get("delta") or 0
    return s


if __name__ == "__main__":
    sys.exit(main())
