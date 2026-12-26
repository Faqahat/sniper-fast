#!/usr/bin/env python3
"""Measured landing of our REAL pre-sent fills (engine records r72..r75 via the PLAN-1110 harness, read-only).

For every covered live fill: the dip trade it caught (= first trade of the run of curve states <= the try's limit that ends at the
fill, same rule as harness.dip_gap) and where our fill landed relative to it:
  dslot = fill slot - dip slot;  didx = fill idx - dip idx when dslot == 0, else the fill's absolute block idx.
Also the standing-arm cost inputs: per send slot, how many tries landed and failed (they pay their fee), and the fee/tip of a
filled try.  Output: /home/it/sniper-data/trap/landing_measured.json (read by core.MeasuredLanding).

Run:  python3 ops/trap/landing.py   (about 1 minute; needs the harness caches under ~/sniper-data/plan1110/harness)
"""
import sys, json, collections, os
import numpy as np
sys.path.insert(0, "/home/it/sniper-studies/sniper-plan1110/harness")
import harness as hz, sim  # noqa: E402

OUT = "/home/it/sniper-data/trap/landing_measured.json"
RUNS = ("r72", "r73", "r74", "r75")


def dip_pos(c, s, i, lim):
    _, k = sim.T_before(c, s, i)
    j = k - 1
    while j >= 0 and c["p"][j] <= lim * (1 + 1e-12):
        j -= 1
    if j + 1 >= k:
        return None
    return int(c["s"][j + 1]), int(c["i"][j + 1])


def main():
    pairs, per_slot, fill_cost = [], [], []
    for run in RUNS:
        R = hz.get_run(run)
        RT = R.RT
        for w in hz.load_windows(run, include=("live",)):
            if not w.covered:
                continue
            # standing cost: per send slot, landed tries that failed (fee paid) / all tries
            by_slot = collections.defaultdict(lambda: [0, 0, 0])
            for t in w.sends or []:
                L = t.get("land") or {}
                b = by_slot[t["slot"]]
                b[0] += 1
                if L.get("res") not in (None, "unseen", "ok"):
                    b[1] += 1
                    b[2] += L.get("fee") or 0
            for s, b in by_slot.items():
                per_slot.append(b)
            if not w.live["fill"] or not w.fill:
                continue
            f = w.fill
            ft = next((t for t in (w.sends or []) if t["sig"] == f.get("sig")), None)
            lim = f.get("lim") or (ft or {}).get("lim")
            if not lim or ft is None:
                continue
            L = ft.get("land") or {}
            fs, fi = L.get("slot") or f.get("slot"), L.get("idx") if L.get("idx") is not None else f.get("idx")
            if fs is None or fi is None:
                continue
            c = RT.mint(w.mint)
            if c is None:
                continue
            d = dip_pos(c, int(fs), int(fi), lim)
            if d is None:
                continue
            ds = int(fs) - d[0]
            pairs.append({"run": run, "kind": w.kind, "dslot": ds, "didx": int(fi) - d[1] if ds == 0 else int(fi), "fill_idx": int(fi),
                          "fee": L.get("fee"), "tip": ft.get("tip"), "cu_price": ft.get("cu_price"), "cu_limit": ft.get("cu_limit")})
            fill_cost.append(((L.get("fee") or 0) + (ft.get("tip") or 0)))
    ps = np.array(per_slot, dtype=float)
    ds = np.array([p["dslot"] for p in pairs]); dd = np.array([p["didx"] for p in pairs if p["dslot"] == 0])
    out = {
        "runs": RUNS, "n_fills": len(pairs), "pairs": [[p["dslot"], p["didx"]] for p in pairs],
        "detail": pairs,
        "share_same_slot": float((ds == 0).mean()) if len(ds) else None,
        "same_slot_didx_pct_10_25_50_75_90": np.percentile(dd, [10, 25, 50, 75, 90]).tolist() if len(dd) else None,
        "dslot_counts": dict(collections.Counter(int(x) for x in ds)),
        "send_slots": int(len(ps)), "tries_per_send_slot": float(ps[:, 0].mean()) if len(ps) else None,
        "landed_failed_per_send_slot": float(ps[:, 1].mean()) if len(ps) else None,
        "failed_fee_per_send_slot_lamports": float(ps[:, 2].mean()) if len(ps) else None,
        "failed_fee_per_failed_try_lamports": float(ps[:, 2].sum() / max(1, ps[:, 1].sum())) if len(ps) else None,
        "filled_try_fee_plus_tip_lamports_median": float(np.median(fill_cost)) if fill_cost else None,
    }
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    json.dump(out, open(OUT + ".tmp", "w"), indent=1); os.replace(OUT + ".tmp", OUT)
    print(json.dumps({k: v for k, v in out.items() if k not in ("pairs", "detail")}, indent=1))


if __name__ == "__main__":
    main()
