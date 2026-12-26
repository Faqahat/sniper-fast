#!/usr/bin/env python3
"""TRAP replay: the core Engine over the recorded tape (scan.py output), then the tables.

  python3 replay.py prewarm   # resolve the funding root of every fingerprint create payer (RPC <= 1/s, cached)
  python3 replay.py run       # stream all scanned chunks through core.Engine (default FloorCfg, every landing model)
                              #   -> /home/it/sniper-data/trap/replay/events.jsonl + tapes.pkl (per tracked mint)
  python3 replay.py report    # tables: regression vs trap5ak, tagger precision/recall, landing models x sizes, FIT/hold-out,
                              #   variants (limit, volume filter, max age, tries per slot, stop-loss)  -> replay/report.txt
"""
import os, sys, glob, json, pickle, collections, argparse, datetime

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import numpy as np  # noqa: E402
import core  # noqa: E402
from core import FloorCfg, Engine, MintTape, simulate, exit_only, KBehind, EndOfSlot, NextSlot, Measured  # noqa: E402

SCAN = "/home/it/sniper-data/trap/scan"
OUT = "/home/it/sniper-data/trap/replay"
COLLECT = "/data/tapes/collect"
OURS = "EgxfYgEbruk94yjiWrMa9ex8fS3jeQFLwkrkHg3BtdtR"
MODELS = ["k1", "k2", "k5", "k10", "k50", "k100", "slot_end", "next_slot"]
SIZES = ("0.25", "0.5", "1.0")


def pkt(bt):
    return datetime.datetime.fromtimestamp(bt + 5 * 3600, datetime.UTC).strftime("%m-%d %H:%M")


# ----------------------------------------------------------------------------------------------------------------- inputs
def chunk_list():
    """[(smin, smax, t0, A path, B path)] sorted by smin."""
    out = []
    for meta in glob.glob(f"{SCAN}/A/*.meta"):
        m = json.load(open(meta))
        if m["smin"] is None:
            continue
        nm = os.path.basename(meta)[:-5]
        t0 = int(nm.split("txs_")[1])
        out.append((m["smin"], m["smax"], t0, f"{SCAN}/A/{nm}.jsonl", f"{SCAN}/B/{nm}.jsonl"))
    return sorted(out)


def load_gaps(ch):
    failed = []
    for g in glob.glob(f"{COLLECT}/*/gaps.jsonl"):
        for l in open(g):
            try:
                r = json.loads(l)
            except Exception:  # noqa: BLE001
                continue
            if r.get("why") != "skip" and r.get("slot"):
                failed.append(int(r["slot"]))
    iv = []
    for smin, smax, *_ in ch:
        if iv and smin <= iv[-1][1] + 60:
            iv[-1][1] = max(iv[-1][1], smax)
        else:
            iv.append([smin, smax])
    holes = [(iv[k][1] + 1, iv[k + 1][0] - 1) for k in range(len(iv) - 1)]
    return core.Gaps(failed, holes), iv


def covered_days(ch, t_lo, t_hi):
    iv = []
    for *_, t0, _a, _b in sorted(ch, key=lambda c: c[2]):
        a, b = max(t0, t_lo), min(t0 + 300, t_hi)
        if b <= a:
            continue
        if iv and a <= iv[-1][1]:
            iv[-1][1] = max(iv[-1][1], b)
        else:
            iv.append([a, b])
    return sum(b - a for a, b in iv) / 86400


def rows_of(path):
    if not os.path.exists(path):
        return []
    out = []
    for l in open(path):
        r = core.parse_line(l)
        if r:
            out.append(r)
    return out


# ----------------------------------------------------------------------------------------------------------------- prewarm
def prewarm():
    import funding
    res = funding.Resolver()
    payers = []
    for _, _, _, a, _ in chunk_list():
        for r in rows_of(a):
            cr = core.create_of(r)
            if core.fp_create(cr):
                payers.append(cr["payer"])
    todo = [p for p in dict.fromkeys(payers) if p not in res.c]
    print("fp payers", len(set(payers)), "to resolve", len(todo), flush=True)
    for n, p in enumerate(todo):
        r = res(p)
        if n % 20 == 0:
            print(n, p[:8], r.get("res"), r.get("hub"), flush=True)
    print("done; rpc lookups", res.n_rpc)


# ----------------------------------------------------------------------------------------------------------------- run
def run(cfg=None, offline=False):
    import funding
    os.makedirs(OUT, exist_ok=True)
    cfg = cfg or FloorCfg()
    ch = chunk_list()
    gaps, iv = load_gaps(ch)
    meas = core.load_measured()
    ev_f = open(f"{OUT}/events.jsonl.tmp", "w")
    tapes = {}

    def emit(r):
        ev_f.write(json.dumps(r) + "\n")

    def keep(m):
        if m.tag or m.fp:
            tapes[m.mint] = {"mint": m.mint, "create": m.create, "first_s": m.first_s, "fp": m.fp, "bundle": m.bundle, "fund": m.fund,
                             "tag": m.tag, "tag_hub": m.tag_hub, "tag_slot": m.tag_slot, "trades": list(m.trades)}

    eng = Engine(cfg, [core.model_by_name(n) for n in MODELS], funding.Resolver(offline=offline), emit, gaps=gaps, measured=meas, on_drop=keep)
    for k, (smin, smax, t0, a, b) in enumerate(ch):
        rows = {}
        for r in rows_of(a) + rows_of(b):
            rows[r["sig"]] = r
        for r in sorted(rows.values(), key=lambda r: (r["s"], r["i"])):
            eng.feed(r)
        nxt = ch[k + 1][0] if k + 1 < len(ch) else 1 << 62
        eng.advance(min(nxt, eng.max_slot) - 300)
        if k % 100 == 0:
            print(k, len(ch), pkt(t0), eng.stats, flush=True)
    eng.advance(1 << 62)
    for m in eng.M.values():
        if not m.done:
            keep(m)
    ev_f.close(); os.replace(f"{OUT}/events.jsonl.tmp", f"{OUT}/events.jsonl")
    pickle.dump({"tapes": tapes, "cfg": cfg.__dict__, "iv": iv, "gaps": (gaps.failed, gaps.holes), "chunks": ch,
                 "cand_hubs": eng.cand_hubs}, open(f"{OUT}/tapes.pkl", "wb"))
    print("done", eng.stats, "tapes", len(tapes))


# ----------------------------------------------------------------------------------------------------------------- report helpers
def load():
    return pickle.load(open(f"{OUT}/tapes.pkl", "rb"))


def our_touch(trades, s0, s1):
    return any(t.user == OURS and s0 <= t.s <= s1 for t in trades)


def eval_model(D, cfg, model, sel, measured=None):
    """per tagged mint: list of rows {mint, hub, bt, pnl{size}, fill, fail_cost, cause, ...} for one landing model.
    measured: list of worlds -> weighted mean per mint (pnl = expected value, p_fill)."""
    gaps = core.Gaps(*D["gaps"])
    rows = []
    for x in D["tapes"].values():
        if not x["tag"] or not sel(x):
            continue
        tape = MintTape(x["trades"])
        cs = x["create"]["s"] if x["create"] else x["first_s"]
        bt = (x["create"] or {}).get("bt") or 0
        worlds = measured if measured else [(None, None, 1.0)]
        acc = {s: 0.0 for s in SIZES}; pf = 0.0; fc = 0.0; W = 0.0; worst = {s: 0.0 for s in SIZES}; causes = collections.Counter(); ours = False; gap = False
        for d, j, w in worlds:
            mdl = Measured(d, j) if measured else model
            r = simulate(tape, cs, x["tag_slot"], cfg, mdl, 1 << 62, gaps)
            ps = [p for p in r["positions"]]
            if any(p["gap"] for p in ps):
                gap = True; continue
            if any(our_touch(x["trades"], p["fill_s"], p["sell_s"]) for p in ps):
                ours = True; continue
            W += w; fc += w * r["fail_cost"]
            if ps:
                pf += w
                for p in ps:
                    causes[p["cause"]] += w
                for s in SIZES:
                    v = sum(p["pnl"][s] for p in ps)
                    acc[s] += w * v; worst[s] = min(worst[s], v)
        if W == 0:
            rows.append({"mint": x["mint"], "hub": x["tag_hub"], "bt": bt, "skip": "gap" if gap else "ours"})
            continue
        rows.append({"mint": x["mint"], "hub": x["tag_hub"], "bt": bt, "tag": x["tag"], "p_fill": pf / W, "pnl": {s: acc[s] / W for s in SIZES},
                     "worst": worst, "fail_cost": fc / W, "causes": {k: v / W for k, v in causes.items()}})
    return rows


def table(rows, days, label):
    ok = [r for r in rows if "skip" not in r]
    fills = sum(r["p_fill"] for r in ok)
    out = [f"{label}: mints {len(ok)} (skipped {len(rows) - len(ok)}: gap/ours), fills {fills:.1f}, days {days:.2f}"]
    filled = [r for r in ok if r["p_fill"] > 0]
    fc = sum(r["fail_cost"] for r in ok)
    for s in SIZES:
        v = np.array([r["pnl"][s] for r in filled]) if filled else np.zeros(0)
        net = v.sum() - fc
        wo5 = np.sort(v)[:-5].sum() - fc if len(v) > 5 else float("nan")
        # win % per filled mint (expected value > 0)
        out.append(f"   x={s:>4}: fills P&L {v.sum():+.3f}, standing cost -{fc:.3f}, NET {net:+.3f} = {net / days:+.3f}/day | win {100 * (v > 0).mean() if len(v) else 0:.0f}% "
                   f"| worst {min([r['worst'][s] for r in filled], default=0):+.3f} | w/o top5 {wo5:+.3f}")
    c = collections.Counter()
    for r in ok:
        for k, v in r.get("causes", {}).items():
            c[k] += v
    out.append("   fill causes: " + ", ".join(f"{k} {v:.1f}" for k, v in c.most_common()))
    return "\n".join(out)


def summary_row(rows, days):
    ok = [r for r in rows if "skip" not in r]
    filled = [r for r in ok if r["p_fill"] > 0]
    fc = sum(r["fail_cost"] for r in ok)
    o = {"mints": len(ok), "fills": round(sum(r["p_fill"] for r in ok), 1), "fail_cost": round(fc, 3)}
    for s in SIZES:
        v = np.array([r["pnl"][s] for r in filled]) if filled else np.zeros(0)
        o[s] = {"net": round(v.sum() - fc, 3), "per_day": round((v.sum() - fc) / days, 3), "win": round(float((v > 0).mean()) if len(v) else 0, 2),
                "worst": round(min([r["worst"][s] for r in filled], default=0), 3), "wo5": round((np.sort(v)[:-5].sum() - fc) if len(v) > 5 else float("nan"), 3)}
    return o


def fmt_line(name, o):
    a = o["1.0"]; b = o["0.5"]; c = o["0.25"]
    return (f"| {name} | {o['mints']} | {o['fills']} | {100 * a['win']:.0f}% | {c['per_day']:+.2f} | {b['per_day']:+.2f} | {a['per_day']:+.2f} | "
            f"{a['worst']:+.3f} | {a['wo5']:+.2f} | {o['fail_cost']:.2f} |")


# ----------------------------------------------------------------------------------------------------------------- report
def report():
    D = load()
    T = D["tapes"]; ch = D["chunks"]
    lines = []
    P = lines.append
    tagged = [x for x in T.values() if x["tag"]]
    P(f"tracked mints {len(T)}; tagged {len(tagged)}: " + str(collections.Counter((x['tag'], x['tag_hub']) for x in tagged)))
    # ---------------- regression: trap5ak FLOOR, all hub1 tokens, 1.0 SOL, behind the exit
    P("\n== Regression vs trap5ak (exit-only abstraction, k=1 behind the first hub sell, lim 33, sell end of slot +6, txf 0.001) ==")
    cfg = FloorCfg(vol_min=0)
    for hubset, nm in ((("hub1",), "hub1"), (("hub2", "hub3"), "hub2+hub3")):
        X = [x for x in tagged if x["tag_hub"] in hubset]
        for entry in ("behind", "slot_end"):
            rr = []
            for x in X:
                r = exit_only(MintTape(x["trades"]), cfg, 1, entry, OURS)
                if r:
                    rr.append((x, r))
            bts = [((x["create"] or {}).get("bt") or 0) for x, _ in rr if x["create"]]
            span = (max(bts) - min(bts)) / 86400 if bts else 1
            for s in SIZES:
                v = np.array([r["pnl"][s] for _, r in rr])
                P(f"  {nm:9s} {entry:8s} x={s:>4} n={len(v)} total {v.sum():+.2f} = {v.sum() / span:+.2f}/day (span {span:.2f} d), mean {v.mean():+.4f}, "
                  f"win {100 * (v > 0).mean():.0f}%, worst {v.min():+.3f}, w/o top5 {np.sort(v)[:-5].sum():+.2f}")
    P("  trap5ak (REPORT): hub1 behind x=1.0 n=89 total +4.50 = +2.44/day, win 66%, worst -0.078; slot_end -0.51")
    # ---------------- tagger precision / recall
    P("\n== Tagger (create fingerprint + funding root) ==")
    P(tagger_stats(D))
    # ---------------- landing models, default cfg
    cfg = FloorCfg()
    meas = core.load_measured()
    fit = lambda x: x["tag_hub"] == "hub1"
    hold = lambda x: x["tag_hub"] in ("hub2", "hub3")
    bts_f = [((x["create"] or {}).get("bt")) for x in tagged if fit(x) and x["create"]]
    bts_h = [((x["create"] or {}).get("bt")) for x in tagged if hold(x) and x["create"]]
    d_f = covered_days(ch, min(bts_f), max(bts_f)) if bts_f else 1
    d_h = covered_days(ch, min(bts_h), max(bts_h)) if bts_h else 1
    P(f"\nFIT = hub1-tagged mints (create {pkt(min(bts_f))} .. {pkt(max(bts_f))}, tape-covered days {d_f:.2f}); "
      f"HOLD-OUT = hub2+hub3 (create {pkt(min(bts_h))} .. {pkt(max(bts_h))}, covered days {d_h:.2f})")
    res = {}
    for label, c in (("STANDING ARM, default (lim 33, vol>=60, age<=700, hold 6, hub-exit stop, 13 tries/slot measured cost)", cfg),
                     ("STANDING ARM, no volume filter", FloorCfg(vol_min=0))):
        P(f"\n== {label} ==")
        P("| landing | mints | fills | win (1.0) | /day 0.25 | /day 0.5 | /day 1.0 | worst 1.0 | w/o top5 1.0 (total) | standing cost (total) |")
        P("|---|---|---|---|---|---|---|---|---|---|")
        for split, sel, days in (("FIT hub1", fit, d_f), ("HOLD hub2+3", hold, d_h)):
            for mn in MODELS + ["measured"]:
                if mn == "measured":
                    rows = eval_model(D, c, None, sel, meas)
                else:
                    rows = eval_model(D, c, core.model_by_name(mn), sel)
                o = summary_row(rows, days)
                res[(label, split, mn)] = o
                P(fmt_line(f"{split} {mn}", o))
    # ---------------- variants on the measured landing
    P("\n== Variants (measured landing; FIT | HOLD-OUT; NET/day at 1.0 SOL incl. standing cost; fills) ==")
    variants = [
        ("default", FloorCfg()),
        ("lim 32", FloorCfg(lim_vsol=32.0)),
        ("lim 31.5", FloorCfg(lim_vsol=31.5)),
        ("lim 34", FloorCfg(lim_vsol=34.0)),
        ("vol>=30", FloorCfg(vol_min=30)),
        ("vol>=100", FloorCfg(vol_min=100)),
        ("age<=350", FloorCfg(max_age=350)),
        ("age<=1500", FloorCfg(max_age=1500)),
        ("1 try/slot cost (7,338 lam)", FloorCfg(fail_cost=7338 / 1e9)),
        ("hold 3", FloorCfg(hold=3)),
        ("hold 12", FloorCfg(hold=12)),
        ("sl 10%", FloorCfg(sl=0.10)),
        ("no hub-exit stop", FloorCfg(stop_on_hub_exit=False)),
        ("2 fills/mint", FloorCfg(max_fills=2)),
        ("tag delay 10 slots", FloorCfg(tag_delay=10)),
    ]
    for nm, c in variants:
        a = summary_row(eval_model(D, c, None, fit, meas), d_f)
        b = summary_row(eval_model(D, c, None, hold, meas), d_h)
        P(f"  {nm:28s} FIT {a['1.0']['per_day']:+.3f}/day ({a['fills']} fills, win {100 * a['1.0']['win']:.0f}%, cost {a['fail_cost']:.2f}) | "
          f"HOLD {b['1.0']['per_day']:+.3f}/day ({b['fills']} fills, win {100 * b['1.0']['win']:.0f}%, cost {b['fail_cost']:.2f})")
    # ---------------- by day (measured, default)
    P("\n== By day (measured landing, default cfg, 1.0 SOL; all tagged hubs) ==")
    rows = eval_model(D, FloorCfg(), None, lambda x: True, meas)
    byd = collections.defaultdict(list)
    for r in rows:
        if "skip" not in r and r["bt"]:
            byd[pkt(r["bt"])[:5]].append(r)
    for d in sorted(byd):
        R = byd[d]; v = np.array([r["pnl"]["1.0"] for r in R if r["p_fill"] > 0]); fc = sum(r["fail_cost"] for r in R)
        P(f"  {d}: mints {len(R)} hubs {dict(collections.Counter(r['hub'] for r in R))} fills {sum(r['p_fill'] for r in R):.1f} "
          f"NET {v.sum() - fc:+.3f} (fills {v.sum():+.3f}, cost {fc:.3f})")
    P("\n== Hub rotation watch (candidate hubs: multi-signer sells >= 10% on fingerprint mints paid by a non-hub, non-seller) ==")
    for w, n in sorted(D["cand_hubs"].items(), key=lambda kv: -kv[1])[:10]:
        P(f"  {w} {n}")
    txt = "\n".join(lines)
    open(f"{OUT}/report.txt", "w").write(txt)
    json.dump({"|".join(k): v for k, v in res.items()}, open(f"{OUT}/report.json", "w"), indent=1)
    print(txt)


def tagger_stats(D):
    """precision / recall of the tag levels vs truth = a hub-signed sell of the mint on tape (scan A has every hub row)."""
    truth = {}
    creates = {}
    for _, _, _, a, _ in D["chunks"]:
        for r in rows_of(a):
            if r.get("err") is not None:
                continue
            cr = core.create_of(r)
            if cr:
                creates[cr["mint"]] = cr
            h = core.hub_of(r.get("signers"))
            if h:
                for t in core.trades_of(r):
                    if not t.buy:
                        truth.setdefault(t.mint, h)
    T = D["tapes"]
    hub_cr = {m: creates[m] for m in truth if m in creates}
    out = [f"mints with a hub-signed sell on tape: {len(truth)} ({dict(collections.Counter(truth.values()))}); with their create on tape: {len(hub_cr)}"]
    fp = {m for m, cr in creates.items() if core.fp_create(cr)}
    l1_tp = len(fp & set(hub_cr)); out.append(f"L1 create fp (cup 250,000 + buy 0.98765432 + payer != fee acct): hits {len(fp)}, true {l1_tp} -> precision {l1_tp / max(1, len(fp)):.0%}, recall {l1_tp / max(1, len(hub_cr)):.0%}")
    fpb = {m for m in fp if (T.get(m) or {}).get("bundle") and T[m]["bundle"]["ok"]}
    l2 = len(fpb & set(hub_cr)); out.append(f"L2 + same-slot bundle (2/4 buys at cup 5,000,000, last tip 0.007): hits {len(fpb)}, true {l2} -> precision {l2 / max(1, len(fpb)):.0%}, recall {l2 / max(1, len(hub_cr)):.0%}")
    fund = {m for m in fp if (T.get(m) or {}).get("tag") == "fund"}
    l3 = len(fund & set(hub_cr)); out.append(f"L3 fp + funding root in hubs (the arm tag): hits {len(fund)}, true {l3} -> precision {l3 / max(1, len(fund)):.0%}, recall {l3 / max(1, len(hub_cr)):.0%}")
    fres = collections.Counter(((T.get(m) or {}).get("fund") or {}).get("res") for m in fp)
    out.append(f"   funding results on fp hits: {dict(fres)}")
    miss = [m for m in hub_cr if m not in fund]
    why = collections.Counter("no_fp" if m not in fp else ("fund:" + str(((T.get(m) or {}).get("fund") or {}).get("res"))) for m in miss)
    out.append(f"   hub-exit mints not tagged at create: {len(miss)} {dict(why)}")
    fpos = [m for m in fund if m not in hub_cr]
    out.append(f"   tagged but no hub sell on tape: {len(fpos)} (exit may fall in a tape hole / after the tape end)")
    unk = collections.Counter(((T.get(m) or {}).get("fund") or {}).get("root") for m in fp if ((T.get(m) or {}).get("fund") or {}).get("res") == "chain" and not ((T.get(m) or {}).get("fund") or {}).get("hub"))
    out.append(f"   rotation watch: fp creates funded by an UNKNOWN multi-signer root: {sum(unk.values())} roots {unk.most_common(5)}")
    return "\n".join(out)


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("cmd", choices=["prewarm", "run", "report"])
    ap.add_argument("--offline", action="store_true", help="no RPC: funding from cache only")
    a = ap.parse_args()
    if a.cmd == "prewarm":
        prewarm()
    elif a.cmd == "run":
        run(offline=a.offline)
    else:
        report()
