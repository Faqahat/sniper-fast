#!/usr/bin/env python3
"""The dipmon v2 screen fixture: AMS r126 (dip67, 7 Dec 2026) thinned to ~1 MB gzipped. Every fill / close / realized /
tape / flow / arm / filter / paper-summary record is kept; the bulky per-try and per-window records are sampled (the
numbers differ from the run's, the parity between dipmon v1 and v2 does not depend on it).
    python3 make_fixture.py /home/it/sniper-data/runs/ams_r126/dip_ams_r126.jsonl r126s.jsonl.gz"""
import gzip
import json
import sys

DROP = {"react_watch", "lr1_trigger", "presend_wide_arm", "presend_wide_disarm", "presend_wide_fill", "presend_wide_exit",
        "presend_live_widedumper", "presend_live_qf2", "presend_live_fleet", "presend_live_tbal_snap"}
EVERY = {"presend_attempt": 12, "presend_attempt_land": 12, "presend_live_mh1": 20, "presend_live_bt_win": 20, "dump": 20,
         "lr1_decision": 10, "presend_live_skip": 3, "presend_live_fpnb": 10, "presend_live_hm1_result": 2,
         "presend_live_hm1_arm": 2, "presend_live_hm1_read": 4, "presend_live_split_arm": 2, "presend_live_split_result": 2,
         "presend_live_botdepth_withheld": 4, "presend_arm": 2, "presend_disarm": 2}


def main(src, dst):
    seen = {}
    n = kept = 0
    with open(src, "rb") as f, gzip.open(dst, "wb", compresslevel=9) as out:
        for line in f:
            n += 1
            try:
                ev = json.loads(line).get("ev", "")
            except ValueError:
                continue
            if ev in DROP:
                continue
            k = EVERY.get(ev)
            if k:
                seen[ev] = seen.get(ev, 0) + 1
                if seen[ev] % k and b'"res":"ok"' not in line:
                    continue
            out.write(line)
            kept += 1
    print(f"{kept} of {n} records -> {dst}")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
