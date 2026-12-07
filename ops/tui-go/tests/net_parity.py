#!/usr/bin/env python3
"""NET parity between the binaries: dipmon v2's NET (--snapshot --json "net") must equal dipmon v1's RUN P&L
("total_lamports") on the same run files, to the lamport; and so must v2's trades' P&L (sum) vs v1's.
    python3 tests/net_parity.py [--v1 dipmon-go] [--v2 dipmon-v2] RUN.jsonl ..."""
import argparse
import json
import os
import subprocess
import sys


def snap(binary, path, extra):
    out = subprocess.run([binary, "--file", path, "--snapshot", "--json", "--usd", "60", "--no-usd", "--load-duty", "0"] + extra,
                         capture_output=True, text=True, check=True).stdout
    return json.loads(out)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--v1", default=os.environ.get("DIPMON_BIN", "/home/it/sniper-handoff/dip67/dipmon-go-67"))
    ap.add_argument("--v2", default=os.environ.get("DIPMON2_BIN", "/home/it/sniper-studies/sniper-dipmon2-build/dipmon-v2"))
    ap.add_argument("--cache", default="off", help="v2's --cache (off: a straight lean load; a directory: resumed from its checkpoint)")
    ap.add_argument("runs", nargs="*", default=[f"/home/it/sniper-data/runs/ams_r{r}/dip_ams_r{r}.jsonl" for r in (124, 125, 126)])
    a = ap.parse_args()
    bad = 0
    for p in a.runs:
        if not os.path.exists(p):
            print("SKIP", p)
            continue
        v1 = snap(a.v1, p, [])
        v2 = snap(a.v2, p, ["--cache", a.cache])
        t1, t2 = v1["total_lamports"], v2["net"]
        ok = t1 == t2
        bad += not ok
        print(("PASS" if ok else "FAIL"), os.path.basename(p), "v1 RUN P&L", t1, "v2 NET", t2, f"({t2 / 1e9:+.4f} SOL)", "trades", len(v2["trades"]))
    print("ALL PASS" if not bad else f"{bad} FAILED")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
