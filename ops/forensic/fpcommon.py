#!/usr/bin/env python3
"""Fee-fingerprint popularity from collector tape samples: (CU price, CU limit, tip) -> distinct trading wallets in the sample.
A fingerprint many unrelated wallets use (a trading app's preset, "no compute budget, no tip") is NOT evidence of one operator.
Out: /home/it/sniper-data/plan1110/forensic/fp_common.json {"cup|cul|tip": wallets}.  usage: fpcommon.py [N_FILES]"""
import sys, json, gzip, collections, random
sys.path.insert(0, "/home/it/sniper/ops/forensic")
import tapeio
n = int(sys.argv[1]) if len(sys.argv) > 1 else 6
fs = tapeio.files()
random.seed(1)
pick = random.sample(fs, n)
W = collections.defaultdict(set)
for a, b, p in pick:
    with gzip.open(p, "rt", errors="replace") as f:
        for line in f:
            if '"ev":["' not in line:
                continue
            try:
                r = json.loads(line)
            except Exception:
                continue
            if r.get("err") is not None:
                continue
            tip = sum(t[1] for t in r.get("tips") or [])
            for m, u, isb, sol, tok in tapeio._decode(r):
                if sol >= 1e8:
                    W[f"{r.get('cup')}|{r.get('cul')}|{tip}"].add(u)
out = {k: len(v) for k, v in W.items() if len(v) >= 3}
json.dump(out, open("/home/it/sniper-data/plan1110/forensic/fp_common.json", "w"))
print(len(W), "fingerprints;", sorted(out.items(), key=lambda kv: -kv[1])[:15])
