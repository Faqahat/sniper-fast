#!/usr/bin/env python3
"""Funding-chain resolver: a line-for-line port of the engine's dip38 resolver (src/bin/snipe_engine/psfund.rs), so the
post-loss script and the engine agree on what a wallet "descends from".
  wallet -> its first FIRST_K (4) successful txs (its history start reached within PAGES (2) pages of 1,000, else "deep")
  -> every incoming SOL transfer >= 0.05 SOL (system transfer / transferWithSeed to it, createAccount(WithSeed) of it, outer + inner)
  -> each funder walked: kind from its first page (<= 5 txs "oneshot", >= 1,000 txs in < 2 days "hub", else "normal");
     a oneshot pass-through is followed (its first PASS_K (3) txs, first funder >= 0.05) up to HOPS (3) hops.
  Chain = every address walked [addr, kind, hop] (hubs kept).
AS-OF mode (the backtest: "what the engine would have seen at arm time"): `before` = a signature of the wallet at that moment (its
create / trigger / dump tx) -> the wallet's history is read before it; funder kinds are computed from the funder's signatures with
slot <= at_slot (pages walked back up to KIND_PAGES; beyond: the kind of today, flagged approx).
WIDE mode (--wide; the forensic script and the proposed engine fix): funding also via an SPL closeAccount to the wallet (the
WSOL create -> close trick the Gt5x ring used) and a payer-signed balance rise; the engine today = strict (wide off).
Usage: python3 fund.py WALLET [--before SIG --slot SLOT] [--wide]"""
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import frpc

FIRST_K, PASS_K, ONESHOT, HOPS, MIN, PAGES, HUB_SPAN_S = 4, 3, 5, 3, 50_000_000, 2, 2 * 86400
KIND_PAGES = 4


def hist(a, pages, before=None):
    """up to `pages` pages of a's signatures (newest first) before `before`; -> (sigs, start_reached)"""
    out = []
    b = before
    for _ in range(pages):
        p = frpc.sigs(a, before=b)
        out += p
        if len(p) < 1000:
            return out, True
        b = p[-1]["signature"]
    return out, False


def kind_of(page):
    if len(page) <= ONESHOT:
        return "oneshot"
    bt0, bt1 = page[0].get("blockTime"), page[-1].get("blockTime")
    span = (bt0 - bt1) if (len(page) > 1 and bt0 and bt1) else None
    return "hub" if (len(page) >= 1000 and span is not None and span < HUB_SPAN_S) else "normal"


_KC = {}


def kind_asof(a, at_slot=None):
    """-> (kind, first page as of at_slot (newest first, <= 1000), approx flag)"""
    k = (a, at_slot)
    if k in _KC:
        return _KC[k]
    p = frpc.sigs(a)
    if at_slot is None:
        r = (kind_of(p), p, False)
    else:
        sub = [s for s in p if s["slot"] <= at_slot]
        full = len(p) >= 1000
        b = p[-1]["signature"] if p else None
        n = 1
        while full and len(sub) < 1000 and n < KIND_PAGES:
            q = frpc.sigs(a, before=b)
            n += 1
            sub += [s for s in q if s["slot"] <= at_slot]
            full = len(q) >= 1000
            b = q[-1]["signature"] if q else None
        if full and len(sub) == 0:
            r = (kind_of(p), p, True)      # too busy to reach the arm time: today's kind
        else:
            r = (kind_of(sub[:1000]), sub[:1000], False)
    _KC[k] = r
    return r


def first_in(a, h, k, wide=False):
    """incoming SOL of a's oldest k successful txs of h (newest first): [(src, lamports, sig, slot)]"""
    out = []
    f = frpc.sol_in_wide if wide else frpc.sol_in
    for s in [x for x in reversed(h) if x.get("err") is None][:k]:
        t = frpc.tx(s["signature"], s["slot"], strict=True)
        out += [(src, lam, s["signature"], s["slot"]) for src, lam in f(t, a) if src != a]
    return out


def resolve(w, before=None, at_slot=None, wide=False):
    """the wallet's chain: {st: ok|deep|fail, n, chain: [[addr, kind, hop, via_sig, sol]], approx}"""
    try:
        h, done = hist(w, PAGES, before)
        if not done:
            return {"st": "deep", "n": len(h), "chain": []}
        links, approx = [], False
        for src, lam, sig, sl in first_in(w, h, FIRST_K, wide):
            if lam < MIN:
                continue
            cur, hops, via, amt = src, 0, sig, lam
            while True:
                kd, page, ap = kind_asof(cur, at_slot)
                approx |= ap
                links.append([cur, kd, hops, via, round(amt / 1e9, 4)])
                if kd != "oneshot" or hops >= HOPS:
                    break
                ff = [x for x in first_in(cur, page, PASS_K, wide) if x[1] >= MIN]
                if not ff:
                    break
                nx = ff[0]
                if nx[0] == w or nx[0] == cur:
                    break
                cur, via, amt = nx[0], nx[2], nx[1]
                hops += 1
        return {"st": "ok", "n": len(h), "chain": links, "approx": approx}
    except Exception as e:
        return {"st": "fail", "n": 0, "chain": [], "err": str(e)[:200]}


def roots(ch):
    """the walk ends (the last link of each hop-0 walk): [(addr, kind, hop)]"""
    out, cur = [], None
    for a, kd, hop, *_ in ch.get("chain") or []:
        if hop == 0 and cur is not None:
            out.append(cur)
        cur = (a, kd, hop)
    if cur is not None:
        out.append(cur)
    return out


def addrs(ch):
    return [l[0] for l in ch.get("chain") or []]


if __name__ == "__main__":
    import json
    a = sys.argv[1]
    before = sys.argv[sys.argv.index("--before") + 1] if "--before" in sys.argv else None
    sl = int(sys.argv[sys.argv.index("--slot") + 1]) if "--slot" in sys.argv else None
    print(json.dumps(resolve(a, before, sl, wide="--wide" in sys.argv), indent=1))
    print(frpc.STATS, file=sys.stderr)
