#!/usr/bin/env python3
"""The comparer on a made-up piece of journal and a made-up tool file with known answers.  python3 tools/test_korrace_cmp.py"""
import json as _json, os, sys, tempfile, unittest



class json:
    """records as the engine writes them: no spaces"""
    @staticmethod
    def dumps(x):
        return _json.dumps(x, separators=(",", ":"))


HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import korrace_cmp as K

T0 = 1_800_000_000_000_000_000
MS = 1_000_000


def b58(b):
    n = int.from_bytes(b, "big")
    s = ""
    while n:
        n, r = divmod(n, 58)
        s = K.B58[r] + s
    return "1" * (len(b) - len(b.lstrip(b"\x00"))) + s


def sig(i):
    """a 64-byte signature whose first 8 bytes are known"""
    return bytes([0xA0 + (i >> 8), i & 0xFF, 1, 2, 3, 4, 5, 6]) + bytes([i & 0xFF]) * 56


def key(i):
    return sig(i)[:8].hex()


def slot_at(ms):
    return 1000 + int(ms) // 400


class Case(unittest.TestCase):
    def build(self, d, killed=False):
        """the tool's file and the engine's two files; returns their paths"""
        # the new stream's sight of the transactions of the test: key -> ms
        kor = {}
        watch_d = [-4, -3, -2, -1, -0.5, 0.5, 1, 2, 3, 10]
        journal = [json.dumps({"ev": "run_start", "clock2": True})]
        for i, dd in enumerate(watch_d):
            e = 5000 + 1000 * i
            kor[key(i)] = e + dd
            journal.append(json.dumps({"ev": "react_watch", "sig": b58(sig(i)), "slot": slot_at(e), "first_feed": "kaldera", "feeds": [
                {"feed": "kaldera", "t": T0 + e * MS, "executed": None}, {"feed": "turbo-kaldera", "t": T0 + e * MS + 200_000, "executed": None},
                {"feed": "kaldera-tx", "t": T0 + e * MS + MS, "executed": True}, {"feed": "erpc", "t": T0 + e * MS + 2 * MS, "executed": None}]}))
        # watched transactions that must not count: in the gap between two streams, 0.5 s after the start, 0.5 s before the end
        for i, e in ((50, 61000), (51, 500), (52, 119500)):
            if i != 50:
                kor[key(i)] = e + 1       # (the tool has no stream at 61 s: it cannot hold that one)
            journal.append(json.dumps({"ev": "react_watch", "sig": b58(sig(i)), "slot": slot_at(e), "feeds": [{"feed": "kaldera", "t": T0 + e * MS}, {"feed": "erpc", "t": T0 + e * MS + 5}]}))
        tr = lambda i, first, t: {"sig8": b58(sig(i)[:8]), "slot": slot_at(first), "first_rx": T0 + int(first * MS), "t": T0 + int(t * MS), "idx": 5, "buy": False}
        kor[key(20)] = 29998          # the dump: 2 ms before our first feed
        kor[key(21)] = 30015          # a trade between: 5 ms after
        kor[key(24)] = 30049.5        # our own try
        journal.append(json.dumps({"ev": "presend_attempt_land", "sig": b58(sig(24)), "slot": slot_at(30050), "first_rx": T0 + 30050 * MS, "t": T0 + 30052 * MS, "client": "X",
                                   "d": tr(20, 30000, 30001), "between": [tr(21, 30010, 30012), tr(22, 30020, 30021)], "after": [tr(23, 16100, 16101)]}))
        journal.append(json.dumps({"ev": "sp1_slot", "slot": 1075, "client": "JitoLabs"}))
        journal.append(json.dumps({"ev": "sp1_slot", "slot": 1012, "client": "AgaveBam"}))
        journal.append('{"ev":"react_watch","sig":"2Hf')       # a cut line
        kor[key(30)] = 69999
        obs = [json.dumps({"ev": "race_tx", "sig8": key(30), "slot": slot_at(70000), "t": T0 + 70000 * MS, "first": "turbo-kaldera", "lag_us": {"kaldera": 300.0, "erpc": 1500.0}, "tag": 2, "sampled": False}),
               json.dumps({"ev": "race_tx", "sig8": key(31), "slot": 5, "t": T0 - 3600 * 1000 * MS, "first": "erpc", "lag_us": {"kaldera": 1.0}})]   # an hour before: not read
        # the tool's file: a message every 100 ms with one filler transaction; nothing of slot 1040, nothing for 3.6 s after 19.9 s,
        # no stream from 60 s to 62 s
        msgs = []
        n = 0
        for ms in range(100, 120001, 100):
            if slot_at(ms) == 1040 or 19900 < ms < 23500 or 60000 < ms < 62100:
                continue
            n += 1
            msgs.append((float(ms), "%016x" % (0xF000000000000000 + n)))
        for k, ms in kor.items():
            msgs.append((ms, k))
        msgs.sort()
        lines = ["#korrace 1 name=kor start=%d minutes=2" % T0, "#C %d" % T0]
        down = False
        for ms, k in msgs:
            if ms > 60000 and not down:
                lines.append("#D %d stream error: made up" % (T0 + 60000 * MS))
                lines.append("#C %d" % (T0 + 62000 * MS))
                down = True
            lines.append("%d %d 2 1 %s" % (T0 + int(ms * MS), slot_at(ms), k))
        text = "\n".join(lines) + "\n"
        text += "1800000000" if killed else "#E %d minutes\n" % (T0 + 120000 * MS)
        def p(name, body):
            with open(os.path.join(d, name), "w") as f:
                f.write(body)
            return os.path.join(d, name)
        return p("k.txt", text), p("journal.jsonl", "\n".join(journal) + "\n"), p("obs.jsonl", "\n".join(obs) + "\n")

    def test_known_answers(self):
        with tempfile.TemporaryDirectory(dir=HERE) as d:
            out, journal, obs = self.build(d)
            r = K.compare(out, [journal, obs])
            text = K.render(r, out, [journal, obs])
        near = lambda a, b: self.assertAlmostEqual(a, b, places=6)
        self.assertEqual(r["name"], "kor")
        near(r["connected_min"], 118.0 / 60)
        self.assertEqual((r["tool"]["starts"], r["tool"]["ended"], len(r["downs"])), (1, "minutes", 1))
        near(r["down_s_total"], 2.0)
        self.assertIn("stream error: made up", r["downs"][0][2])
        # coverage: 10 watched + dump + 3 near + own + race = 16; the new stream has 14 of them
        self.assertEqual((r["engine_txs"], r["both"], r["missed"], r["missed_slot_absent"], r["missed_slot_present"]), (16, 14, 2, 1, 1))
        near(r["coverage"], 14 / 16)
        self.assertEqual(r["engine_txs_outside"], 3)
        self.assertEqual(r["by_src_engine"], {"watch": 10, "dump": 1, "near": 3, "own": 1, "race": 1})
        self.assertEqual(r["by_src_both"], {"watch": 10, "dump": 1, "near": 1, "own": 1, "race": 1})
        # who was first: the 14 differences are -4 -3 -2 -2 -1 -1 -0.5 -0.5 0.5 1 2 3 5 10
        v = r["vs_first"]
        self.assertEqual((v["n"], v["first"], v["first_by_1ms"], v["first_by_5ms"]), (14, 8, 6, 0))
        for got, want in zip(v["q"], (-3.35, -1.75, -0.5, 1.75, 6.75)):
            near(got, want)
        near(v["lead_med"], 1.5)
        near(v["trail_med"], 2.5)
        # each feed
        f = r["vs_feed"]
        self.assertEqual(r["exec_feed"], "kaldera-tx")
        self.assertEqual({k: (x["n"], x["first"]) for k, x in f.items()}, {"kaldera": (11, 6), "turbo-kaldera": (11, 6), "erpc": (11, 8), "kaldera-tx": (13, 8)})
        near(f["kaldera"]["q"][2], -0.5)          # -4 -3 -2 -1.3 -1 -0.5 0.5 1 2 3 10
        near(f["erpc"]["q"][2], -2.5)             # -6 -5 -4 -3 -2.5 -2.5 -1.5 -1 0 1 8
        near(f["kaldera-tx"]["q"][2], -1.5)       # -5 -4 -3 -3 -2.5 -2 -1.5 -0.5 0 1 2 3 9
        self.assertEqual(r["first_feed"], {"kaldera": 10, "turbo-kaldera": 1})
        # leader client: slots 1012..1015 AgaveBam (the watched ones at 5 s and 6 s), 1072..1075 JitoLabs (dump, between, own)
        c = r["by_client"]
        self.assertEqual({k: (x["n"], x["first"]) for k, x in c.items()}, {"AgaveBam": (2, 2), "JitoLabs": (3, 2)})
        near(c["JitoLabs"]["q"][2], -0.5)
        near(c["AgaveBam"]["q"][2], -3.5)
        self.assertEqual(r["client_known"], 5)
        # by kind
        self.assertEqual({k: (x["n"], x["first"]) for k, x in r["by_src"].items()}, {"watch": (10, 5), "dump": (1, 1), "near": (1, 0), "own": (1, 1), "race": (1, 1)})
        # holes and slots
        self.assertEqual(len(r["holes"]), 1)
        near(r["hole_s_total"], 3.6)
        self.assertEqual(r["holes"][0][0], T0 + 19900 * MS)
        self.assertEqual((r["engine_slots"], r["engine_slots_missing"]), (13, [1040]))
        lo, hi, span, got = r["slot_range"]
        self.assertEqual((lo, hi, span - got), (1000, 1300, 1 + 8 + 4))   # slot 1040, the hole (1050..1057), the gap (1151..1154)
        self.assertEqual(r["engine_bad_lines"], 1)
        self.assertEqual(r["engine_records"], {"react_watch": 13, "presend_attempt_land": 1, "race_tx": 1, "sp1_slot": 2})
        # the words
        for want in ("IN SHORT: the new stream showed 87.5 % of what our feeds saw (14 of 16); it was first on 57.1 % of those; the middle difference was -0.50 ms",
                     "the new stream also showed 14 of them = 87.50 %", "the new stream was first on 57.1 % (8 of 14)", "5 %: -3.35   25 %: -1.75   50 %: -0.50   75 %: +1.75   95 %: +6.75",
                     "MINUS = THE NEW STREAM CAME FIRST", "stretches of more than 1.0 s with nothing from the new stream while its stream was open: 1, 3.6 s in all",
                     "no stream for 2.0 s", "missing: 1040", "not shown: 2 (1 in slots the new stream delivered nothing of, 1 in slots it delivered in part)",
                     "JitoLabs", "entries are transactions BEFORE they run", "2.0 minutes with the stream open"):
            self.assertIn(want, text)

    def test_a_killed_tool_and_no_engine_records(self):
        with tempfile.TemporaryDirectory(dir=HERE) as d:
            out, journal, obs = self.build(d, killed=True)
            r = K.compare(out, [journal, obs])
            self.assertEqual((r["tool"]["ended"], r["tool"]["broken_lines"], r["both"]), (None, 1, 14))
            self.assertIn("THE FILE HAS NO END MARK", K.render(r))
            empty = os.path.join(d, "empty.jsonl")
            with open(empty, "w") as f:
                f.write(json.dumps({"ev": "run_start"}) + "\n")
            r = K.compare(out, [empty])
            self.assertEqual((r["engine_txs"], r["coverage"]), (0, None))
            self.assertIn("NONE: the engine's file holds no timed record", K.render(r))

    def test_keys(self):
        s = sig(7)
        self.assertEqual(K.key_of_sig(b58(s)), s[:8].hex())
        self.assertEqual(K.key_of_sig8(b58(s[:8])), s[:8].hex())
        z = bytes([0, 0, 9, 1, 2, 3, 4, 5])
        self.assertEqual(K.key_of_sig8(b58(z)), z.hex())
        self.assertEqual(K.key_of_sig(b58(z + bytes(56))), z.hex())
        # a real signature of run ams_r154 (the same value as korrace's own test prints for it: src/bin/korrace/tests.rs)
        self.assertEqual(K.key_of_sig("2HfFWuEDqnucD31twh53DG17VTYnJ2m2oh9rrKD3t9fe8ovJWi7SEq8uLHVpQ73sFEPevMQTrH8kXU5ZRJCm3vdu"), "40622d9331ffbcff")
        self.assertEqual(K.pct([1.0, 2.0, 3.0, 4.0], 0.5), 2.5)
        self.assertEqual(K.pct([], 0.5), None)


if __name__ == "__main__":
    unittest.main(verbosity=2)
