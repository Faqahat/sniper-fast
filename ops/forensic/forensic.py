#!/usr/bin/env python3
"""POST-LOSS FORENSIC: one losing fill -> was it a coordinated attack, and who are the ORIGIN wallets?  (read-only; JSON verdict)

usage: python3 forensic.py RUN MINT [--w W] [--out FILE] [--no-fund]
       RUN = r79 | 79 ; MINT = the token. The fill is read from the engine records (records.py); the token's txs from the collector
       tape when it covers the window (/data/tapes/collect), else from RPC; funding / token transfers always from RPC (frpc.py:
       cached, <= FORENSIC_RPS calls/s per endpoint; FORENSIC_RPC=ck|pub).

Steps
 1. the fill: arm (T2 whale / re-arm dumper, creator), our buy (slot, idx), our sell (slot, idx), NET.
 2. the token's txs: create (launcher = fee payer), create-slot bundle, every tx from the trigger to sell+HOLD_AFTER slots.
 3. key wallets: launcher, creator, trigger wallet, bundle buyers, the wallets that SOLD INTO OUR HOLD (after our buy, up to and
    incl. our sell slot) ranked by SOL, the holders the engine listed at signing.
 4. evidence (each with signatures):
    cosign     a tx signed by >= 2 of the token's wallets (one key holder), e.g. Gt5x ring, 5aK4 exits
    transfer   token transfers moving bags into a seller before / in the dump slot (3gCQQ: 13 holders -> Bh42)
    sweep      the dump proceeds sent on to another wallet within SWEEP_SLOTS (where the money goes)
    funder     key wallets whose funding chains (fund.py = the engine's dip38 resolver) meet at one non-public address
    fee_fp     identical (CU price, CU limit, tip) on >= 2 distinct sellers / bundle buyers (weak)
    bundle     the create slot carries buys of other wallets (weak alone)
 5. verdict: coordinated = cosign or transfer or funder link touching a hold seller (or the trigger) with >= MIN_SOL dumped
    into our hold; possible = only weak evidence; no = none.
 6. ORIGINS: the funding roots (walk ends, plus every hub / normal address walked) of the attack wallets, the cosign fee payers,
    and the sweep destinations; each classified by services.py: "public" (never blacklisted) or "operator" (blacklist candidate)."""
import sys, os, json, time, collections
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import frpc, fund, tapeio, services, records

HOLD_AFTER = 3        # slots after our sell still read (the rest of a dump, the consolidation)
SWEEP_SLOTS = 40      # slots after the dump in which a seller's SOL out counts as a sweep
MIN_SOL = 0.3         # SOL a linked group must dump into our hold for "coordinated"
MAX_SELLERS = 6
MAX_RPC_TX = 60
FP_RARE = 20          # a fingerprint used by >= 20 distinct wallets in the tape sample (fp_common.json) is an app preset, not evidence
FPG_ADJ = 3           # ... unless the group's txs sit back to back (index gap <= 3) in the slot
_FPC = None


def fp_pop(cup, cul, tip):
    global _FPC
    if _FPC is None:
        try:
            _FPC = json.load(open("/home/it/sniper-data/plan1110/forensic/fp_common.json"))
        except Exception:
            _FPC = {}
    return _FPC.get(f"{cup}|{cul}|{tip}", 0)


FPG_SOL = 0.5         # fp_group: each wallet's trade at least this
MAX_FUND = 11          # key wallets resolved (launcher, creator, trigger, sellers first)
PUMP = "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P"
TIP = {a for a, l in services.KNOWN.items() if l == "Jito tip"}


def load_fill(run, mint, w=None):
    rn = int(str(run).lstrip("r"))
    rows = [r for r in records.one(rn) if r["mint"] == mint and (w is None or r["w"] == w)]
    if not rows:
        raise SystemExit(f"no fill of {mint} in r{rn}")
    return min(rows, key=lambda r: r["net"])


# ---- the token's txs ------------------------------------------------------------------------------------------------
def norm_rpc_tx(t, sig, mint):
    """a jsonParsed RPC tx -> the tape's shape (+ token deltas for the mint)"""
    m = t.get("meta") or {}
    ks = frpc.keys(t)
    cup, cul = frpc.cu_price(t)
    tips = [(d, l) for s, d, l in frpc.sol_flows(t) if d in TIP]
    sd = {ks[i]: m["postBalances"][i] - m["preBalances"][i] for i in range(len(ks)) if m["postBalances"][i] != m["preBalances"][i]}
    tm = frpc.token_moves(t, mint)
    trades = []
    logs = " ".join(m.get("logMessages") or [])
    pump = PUMP in ks
    for (own, _), dt in tm.items():
        if pump and own and dt != 0 and own in sd:
            trades.append((own, dt > 0, abs(sd.get(own, 0)), abs(dt)))
    return {"s": t["slot"], "i": None, "bt": t.get("blockTime"), "sig": sig, "err": m.get("err"), "fee": m.get("fee"), "cup": cup, "cul": cul,
            "signers": frpc.signers(t), "tips": tips, "trades": trades, "sd": sd, "tm": {o: d for (o, _), d in tm.items()}, "pump": pump,
            "create": ("Instruction: Create" in logs) or ("Instruction: CreateV2" in logs)}


def rpc_mint_window(mint, f, s_lo, s_hi):
    """mint signatures around our trade: pages before our buy back to the create (<= 8), the hold (between our buy and our sell:
    one page before our sell until our buy), pages from now down to our sell (<= 2; a busy token may not reach it).
    -> (sigs with "ord" = a global time order: getSignaturesForAddress lists are newest first, in block order within a slot),
       the create's signature entry (None when not reached)"""
    pre, b, start = [], f["buy_sig"], False
    for _ in range(8):
        p = frpc.sigs(mint, before=b)
        pre += p
        if len(p) < 1000:
            start = True; break
        b = p[-1]["signature"]
    hold = frpc.sigs(mint, before=f["sell_sig"], until=f["buy_sig"]) if f.get("sell_sig") else []
    post, b = [], None
    for _ in range(2):
        p = frpc.sigs(mint, before=b, until=f.get("sell_sig") or f["buy_sig"])
        post += p
        if len(p) < 1000 or (p and p[-1]["slot"] <= s_hi):
            break
        b = p[-1]["signature"]
    seq = post + ([{"signature": f["sell_sig"], "slot": f["sell_slot"], "err": None, "anchor": "sell"}] if f.get("sell_sig") else []) \
        + hold + [{"signature": f["buy_sig"], "slot": f["land_slot"], "err": None, "anchor": "buy"}] + pre
    out, seen = [], set()
    for k, x in enumerate(seq):
        if x["signature"] in seen:
            continue
        seen.add(x["signature"])
        out.append(dict(x, ord=len(seq) - k))
    create = pre[-1] if (start and pre) else None
    return out, create


def token_txs(f, launch):
    """-> (txs in [trigger-2, sell+HOLD_AFTER] + the create slot, launch dict, source); every tx has "pos" (a sortable time key)"""
    s_lo = (f["trig_slot"] or f["land_slot"]) - 2
    s_hi = (f["sell_slot"] or f["land_slot"] + 30) + HOLD_AFTER
    bt = (f["t"] or 0) // 10**9
    if tapeio.covered(bt) and launch and launch.get("src") == "tape":
        a = tapeio.mint_txs(f["mint"], launch["bt"] - 2, launch["bt"] + 8)
        b = tapeio.mint_txs(f["mint"], bt - int((f["land_slot"] - s_lo) * 0.4) - 20, bt + int((s_hi - f["land_slot"]) * 0.4) + 20)
        seen, out = set(), []
        for x in a + b:
            if x["sig"] in seen:
                continue
            seen.add(x["sig"])
            if x["s"] == launch["slot"] or s_lo <= x["s"] <= s_hi:
                x["tm"] = {}
                x["create"] = "CreateV2" in x["ixn"] or "Create" in x["ixn"]
                x["pos"] = (x["s"], x["i"])
                out.append(x)
        f["_pos_buy"] = (f["land_slot"], f.get("land_idx") or 0)
        f["_pos_sell"] = (f["sell_slot"] or f["land_slot"], f.get("sell_idx") if f.get("sell_idx") is not None else 10**6)
        return out, launch, "tape"
    sigs, create = rpc_mint_window(f["mint"], f, s_lo, s_hi)
    od = {x["signature"]: x["ord"] for x in sigs}
    f["_pos_buy"] = (f["land_slot"], od.get(f["buy_sig"], 0))
    f["_pos_sell"] = (f["sell_slot"] or f["land_slot"], od.get(f.get("sell_sig"), 10**9))
    want = [x for x in sigs if s_lo <= x["slot"] <= s_hi and x.get("err") is None and not x.get("anchor")]
    want.sort(key=lambda x: (0 if f["land_slot"] <= x["slot"] <= (f["sell_slot"] or 0) else 1, abs(x["slot"] - f["land_slot"])))
    want = want[:MAX_RPC_TX]
    if create:
        cs = [x for x in sigs if x["slot"] == create["slot"] and x.get("err") is None and not x.get("anchor")][:8]
        want = cs + [x for x in want if x["slot"] != create["slot"]]
    out = []
    for x in want:
        t = frpc.tx(x["signature"], x["slot"])
        if t:
            n = norm_rpc_tx(t, x["signature"], f["mint"])
            n["pos"] = (n["s"], x["ord"])
            out.append(n)
    if not launch and create:
        ct = next((x for x in out if x["sig"] == create["signature"]), None)
        if ct:
            launch = {"mint": f["mint"], "slot": ct["s"], "sig": ct["sig"], "bt": ct["bt"], "payer": ct["signers"][0], "creator": f.get("creator"), "src": "rpc"}
    out.sort(key=lambda x: x["pos"])
    return out, launch, "rpc"


def launch_of(f):
    L = tapeio.launch(f["mint"])
    if L:
        return L
    return None


# ---- the seller's own txs: token transfers in, SOL out -----------------------------------------------------------------
def wallet_window(w, mint, s_lo, s_hi):
    """the wallet's non-trade txs in [s_lo, s_hi + SWEEP_SLOTS]: token transfers of the mint into it, SOL sent out"""
    p = frpc.sigs(w, limit=200)
    xs = [x for x in p if s_lo <= x["slot"] <= s_hi + SWEEP_SLOTS and x.get("err") is None][-12:]
    xin, xout = [], []
    for x in xs:
        t = frpc.tx(x["signature"], x["slot"])
        if not t:
            continue
        ks = frpc.keys(t)
        tm = frpc.token_moves(t, mint)
        sg = frpc.signers(t)
        mine = tm.get((w, mint), 0)
        if PUMP not in ks and mine > 0:
            src = [o for (o, _), d in tm.items() if d < 0]
            xin.append({"sig": x["signature"], "slot": x["slot"], "from": src, "tok": mine, "signers": sg})
        for s, d, l in frpc.sol_flows(t):
            if s == w and l >= 50_000_000 and d not in TIP:
                xout.append({"sig": x["signature"], "slot": x["slot"], "to": d, "sol": round(l / 1e9, 4), "signers": sg})
    return xin, xout


VICTIMS = {"2maW7x2X4shMK3bNc3bGNvRpweindJXzujgdszgp3Zfb"}   # follower snipers that lose on the same tokens (antibait 11-05; r80 re-checked)
SIG_SOL = 0.1         # a wallet that sold at least this much into our hold is "significant" (or it is the launcher / creator / trigger)
_CLS = {}


def cls(a):
    if a not in _CLS:
        _CLS[a] = services.classify(a)
    return _CLS[a]


def decide(v):
    """the verdict and the origins from a verdict's raw evidence + chains (pure apart from the cached public-service check);
    re-runnable on saved verdicts (backtest)"""
    key, ev, chains = v["key_wallets"], v["evidence"], v["chains"]
    sells = v.get("sells_hold")
    if sells is None:      # older verdict files: the top sellers from the roles
        sells = {a: float(r.split()[1]) for a, rs in key.items() for r in rs if r.startswith("hold_seller")}
    trig = v["fill"]["trig"]
    sig = {a for a, x in sells.items() if x >= SIG_SOL} | {a for a, rs in key.items() if set(rs) & {"launcher", "creator", "trigger"}}
    pre = {a for a, rs in key.items() if any(r.startswith("pre_seller") for r in rs)}
    core = {a for a, rs in key.items() if set(rs) & {"launcher", "creator", "trigger"}}
    linked, strong_items = set(), []
    for c in ev["cosign"]:
        if set(c["signers"]) & sig:
            linked |= set(c["signers"]); strong_items.append("cosign")
    for r in ev["transfer"]:
        if r["to"] in sig:
            linked |= set(r["from"]) | {r["to"]}
            linked |= {x for x in r["signers"] if x in key or x in sells}
            strong_items.append("transfer")
    for g in ev.get("fp_group") or []:
        ix = g.get("idx") or []
        adjacent = len(ix) >= 2 and min(b - a for a, b in zip(ix, ix[1:])) <= FPG_ADJ      # back-to-back in one slot: a bundle
        rare = g.get("pop", fp_pop(g["cup"], g["cul"], g["tip"])) < FP_RARE
        # 22 Dec (r140 FSion5A3): no CU price, no CU limit, no tip = the DEFAULT, not a fingerprint (fp_pop knows no such row -> it looked "rare").
        # Such a group links only the wallets of ONE back-to-back run of >= 3 txs that holds a core wallet.
        if g["cup"] is None and g["cul"] is None and not g["tip"]:
            rare = False; adjacent = False
            wi = sorted(zip(ix, g["widx"])) if g.get("widx") and len(g["widx"]) == len(ix) else []
            run, best = [], []
            for a in wi:
                run = run + [a] if run and a[0] - run[-1][0] <= 1 else [a]
                if len({x[1] for x in run}) >= 3 and {x[1] for x in run} & core and len(run) > len(best): best = run
            if best:
                adjacent = True; g["wallets_all"] = g["wallets"]; g["wallets"] = sorted({x[1] for x in best})
        # only with the token's launcher / creator / trigger inside: a preset shared by sellers alone is usually one rival BOT family
        # (5ZtzVYRu / 5tztZwcg, CU 740740/135000), not a ring
        g["strong"] = bool(set(g["wallets"]) & core) and (rare or adjacent)
        if g["strong"]:
            linked |= set(g["wallets"]); strong_items.append("fp_group")
    # shared funders (recomputed: an address in the chains of >= 2 key wallets, or a key wallet inside another's chain)
    seen = collections.defaultdict(set)
    for a, c in chains.items():
        for l in c.get("chain") or []:
            seen[l[0]].add(a)
    for a in key:
        for b, c in chains.items():
            if b != a and a in [l[0] for l in c.get("chain") or []]:
                seen[a] |= {a, b}
    ev["funder"] = []
    for a, ws in seen.items():
        if len(ws) >= 2:
            c = cls(a)
            strong = c[0] == "operator" and bool(ws & sig)
            ev["funder"].append({"addr": a, "class": c[0], "why": c[1], "wallets": sorted(ws), "strong": strong,
                                 "paths": {w: [l[:3] for l in chains[w]["chain"]] for w in ws if w in chains}})
            if strong:
                linked |= ws; strong_items.append("funder")
    hold_linked = sum(x for u, x in sells.items() if u in linked)
    trig_linked = trig in linked
    if strong_items and (hold_linked >= MIN_SOL or trig_linked):
        verdict = "coordinated"
    elif strong_items or ev["fee_fp"] or ev["bundle"]:
        verdict = "possible"
    else:
        verdict = "no"
    orig = collections.defaultdict(lambda: {"why": set(), "paths": []})
    mesh = []
    for a in linked:
        c = chains.get(a)
        if not c:
            continue
        h0 = [l[4] for l in c.get("chain") or [] if l[2] == 0 and len(l) > 4 and l[4]]
        if len(h0) >= 3 and max(h0) - min(h0) <= 0.02 * max(h0):
            mesh.append(a)          # funded by >= 3 equal pieces from different wallets: a mixing mesh, its roots are not origins
            continue
        if c.get("st") == "deep":       # a long-lived wallet (> 2,000 txs) inside the ring: it is itself the reusable key
            orig[a]["why"].add("linked wallet with a deep history (long-lived, reusable)")
        for r in fund.roots(c):
            if r[1] == "oneshot":   # the trail ends in a one-shot pass-through: not cracked, nothing reusable to list
                continue
            orig[r[0]]["why"].add(f"funding root of {a[:8]} (hop {r[2]}, {r[1]})")
            orig[r[0]]["paths"].append([a] + [l[0] for l in c["chain"]][:4])
    for r in ev["funder"]:
        if r["strong"]:
            orig[r["addr"]]["why"].add(f"shared funder of {len(r['wallets'])} key wallets")
    for c in ev["cosign"]:
        if set(c["signers"]) & sig and c["in_hold"] and not c.get("payer_traded", c["fee_payer"] in key or c["fee_payer"] in sells):
            orig[c["fee_payer"]]["why"].add("third-party fee payer of a co-signed dump")
    for r in ev["sweep"]:
        if r["frm"] in linked and r["to"] not in linked and r.get("to_kind", "normal") != "oneshot":
            orig[r["to"]]["why"].add(f"received {r['sol']} SOL from {r['frm'][:8]} after the dump")
    origins = []
    for a, o in orig.items():
        c = cls(a)
        origins.append({"addr": a, "class": c[0], "class_why": c[1], "why": sorted(o["why"]), "paths": o["paths"][:3]})
    origins.sort(key=lambda o: (o["class"] != "operator", -len(o["why"])))
    bw = {}
    if verdict == "coordinated":
        for a in sorted(linked):
            if a in services.KNOWN or a in VICTIMS:
                continue
            roles = list(key.get(a, []))
            if a in sells:
                roles.append(f"sold {sells[a]:.2f} SOL into our hold")
            if not roles:
                roles = ["linked (" + ",".join(sorted(set(strong_items))) + ")"]
            bw[a] = f"{v['run']} {v['mint'][:8]}: " + "; ".join(dict.fromkeys(roles))
        for o in origins:
            if o["class"] == "operator":
                bw.setdefault(o["addr"], f"{v['run']} {v['mint'][:8]} origin: " + "; ".join(o["why"])[:160])
    v.update(verdict=verdict, strong=sorted(set(strong_items)), linked=sorted(linked), mesh_funded=sorted(mesh), blocklist_wallets=bw, linked_sold_into_hold_sol=round(hold_linked, 3),
             trigger_linked=trig_linked, origins=origins,
             blacklist_candidates=[o["addr"] for o in origins if o["class"] == "operator"] if verdict == "coordinated" else [])
    return v



# ---- the verdict --------------------------------------------------------------------------------------------------------
def analyse(f, do_fund=True, log=print):
    t0 = time.time()
    c0 = frpc.STATS["calls"]
    mint = f["mint"]
    launch = launch_of(f)
    txs, launch, src = token_txs(f, launch)
    launcher = (launch or {}).get("payer")
    creator = f.get("creator") or (launch or {}).get("creator")
    trig = f.get("trig_wallet")
    land, li, sell, si = f["land_slot"], f.get("land_idx") or 0, f["sell_slot"] or f["land_slot"], f.get("sell_idx") or 10**6
    me_sig = {f.get("buy_sig"), f.get("sell_sig")}
    me_w = {u for x in txs if x["sig"] in me_sig for (u, b_, s_, t_) in x["trades"]}
    # trades by wallet
    sells_hold, bundle, trades = collections.defaultdict(float), [], []
    for x in txs:
        if x.get("err") is not None or x["sig"] in me_sig:
            continue
        for (u, isb, sol, tok) in x["trades"]:
            trades.append((x["s"], x["i"], u, isb, sol / 1e9, x))
            if not isb and f["_pos_buy"] < x["pos"] < f["_pos_sell"]:
                sells_hold[u] += sol / 1e9
            if isb and launch and x["s"] == launch["slot"] and u != launcher:
                bundle.append(u)
    sellers = sorted(sells_hold.items(), key=lambda kv: -kv[1])[:MAX_SELLERS]
    hold_sol = sum(sells_hold.values())
    # same slot as our sell, tape order unknown on RPC: sells in sell slot counted above only when idx known; RPC: whole slot counted
    key = {}
    for a, role in [(launcher, "launcher"), (creator, "creator"), (trig, "trigger")]:
        if a:
            key.setdefault(a, []).append(role)
    for u, sol in sellers:
        key.setdefault(u, []).append(f"hold_seller {sol:.2f}")
    for u in bundle[:4]:
        key.setdefault(u, []).append("bundle")
    ev = {"cosign": [], "transfer": [], "sweep": [], "funder": [], "fee_fp": [], "bundle": []}
    # cosign: >= 2 signers in a token tx (the create's mint keypair excluded)
    traders = {u for _, _, u, _, _, _ in trades} | set(key)
    groups = []
    for x in txs:
        sg = [s for s in x["signers"] if s != mint]
        if len(sg) >= 2 and x.get("err") is None:
            sold = sum(sol for (u, isb, sol, tok) in x["trades"] if not isb) / 1e9
            ev["cosign"].append({"sig": x["sig"], "slot": x["s"], "signers": sg, "fee_payer": sg[0], "sold_sol": round(sold, 3),
                                 "in_hold": (land <= x["s"] <= sell)})
            groups.append(set(sg))
    # union of cosign groups
    ring = set()
    for g in groups:
        ring |= g
    for u in list(ring)[:12]:
        if u not in key and u in traders:
            key.setdefault(u, []).append("cosigner")
    # transfers into / sweeps out of the top sellers (and the launcher)
    lo = launch["slot"] if launch else land - 200
    for u in [s for s, _ in sellers[:3]] + ([launcher] if launcher and launcher not in dict(sellers[:3]) else []):
        xin, xout = wallet_window(u, mint, lo, sell + HOLD_AFTER)
        for r in xin:
            ev["transfer"].append(dict(r, to=u))
        for r in xout:
            if r["slot"] >= land:
                ev["sweep"].append(dict(r, frm=u))
    if launch and bundle:
        ev["bundle"].append({"slot": launch["slot"], "buyers": bundle[:8], "sig": launch.get("sig")})
    # fee fingerprints of sellers into our hold / bundle buyers
    fp = collections.defaultdict(set)
    for (s, i, u, isb, sol, x) in trades:
        if (u in sells_hold and not isb) or (u in bundle and isb):
            if x.get("cup"):
                tip = sum(l for _, l in x["tips"]) if x["tips"] else 0
                fp[(x["cup"], x.get("cul"), tip)].add(u)
    ev["fee_fp"] = [{"cup": k[0], "cul": k[1], "tip": k[2], "wallets": sorted(v)} for k, v in fp.items() if len(v) >= 2]
    # fp_group: >= 2 distinct wallets trading the same side in ONE slot with an identical (CU price, CU limit, tip), >= FPG_SOL each,
    # from the create slot to our sell (r80: the cup-500 whale trio, the launcher's exit trio, the creator's create bundle)
    grp = collections.defaultdict(list)
    for (s_, i_, u, isb, sol, x) in trades:
        if sol >= FPG_SOL and u not in me_w:
            tip = sum(l for _, l in x["tips"]) if x["tips"] else 0
            grp[(x["s"], isb, x.get("cup"), x.get("cul"), tip)].append((u, round(sol, 3), x["sig"], x["pos"][1]))
    ev["fp_group"] = [{"slot": k[0], "side": "buy" if k[1] else "sell", "cup": k[2], "cul": k[3], "tip": k[4], "wallets": sorted({e[0] for e in v}),
                       "sol": round(sum(e[1] for e in v), 3), "sigs": [e[2] for e in v][:6], "idx": sorted(e[3] for e in v), "widx": [e[0] for e in sorted(v, key=lambda e: e[3])],
                       "pop": fp_pop(k[2], k[3], k[4])}
                      for k, v in grp.items() if len({e[0] for e in v}) >= 2]
    # pre-landing sellers (sold between the trigger and our landing): key wallets too
    for (s_, i_, u, isb, sol, x) in trades:
        if not isb and sol >= 0.3 and f.get("trig_slot") and f["trig_slot"] <= x["s"] and x["pos"] < f["_pos_buy"] and u not in key:
            key.setdefault(u, []).append(f"pre_seller {sol:.2f}")
    # funding chains
    chains, strict = {}, {}
    if do_fund:
        for a in list(key)[:MAX_FUND]:
            chains[a] = fund.resolve(a, wide=True)        # forensic view: + closeAccount / payer-funded rises
            strict[a] = fund.resolve(a)                   # the engine's view today (same cached txs)
    tradersig = {x["sig"]: {u for (u, isb, sol, tok) in x["trades"]} for x in txs}
    for c in ev["cosign"]:
        c["payer_traded"] = c["fee_payer"] in tradersig.get(c["sig"], set())
    for r in ev["sweep"]:
        r["to_kind"] = fund.kind_asof(r["to"])[0]
    v = {"run": f["run"], "mint": mint, "w": f["w"], "kind": f["kind"], "net": round(f["net"], 4), "spend": f["spend"],
         "ret": round(f["net"] / f["spend"], 3) if f["spend"] else None,
         "fill": {"land": [land, f.get("land_idx")], "sell": [f["sell_slot"], f.get("sell_idx")], "buy_sig": f.get("buy_sig"), "sell_sig": f.get("sell_sig"),
                  "trig": trig, "trig_sig": f.get("trig_sig"), "trig_slot": f.get("trig_slot"), "exit": f.get("exit_why"), "t": f.get("t")},
         "launch": launch, "source": src, "n_txs": len(txs), "key_wallets": key, "sells_hold": {u: round(x, 4) for u, x in sells_hold.items()},
         "sold_into_hold_sol": round(hold_sol, 3), "evidence": ev, "chains": chains, "chains_engine": strict}
    decide(v)
    v["rpc_calls"] = frpc.STATS["calls"] - c0
    v["secs"] = round(time.time() - t0, 1)
    out = v
    return out


if __name__ == "__main__":
    a = sys.argv[1:]
    w = int(a[a.index("--w") + 1]) if "--w" in a else None
    outp = a[a.index("--out") + 1] if "--out" in a else None
    f = load_fill(a[0], a[1], w)
    r = analyse(f, do_fund="--no-fund" not in a)
    s = json.dumps(r, indent=1, default=list)
    if outp:
        open(outp, "w").write(s)
    print(json.dumps({k: r[k] for k in ("run", "mint", "net", "verdict", "blacklist_candidates", "rpc_calls", "secs")}, default=list))
    if not outp:
        print(s)
