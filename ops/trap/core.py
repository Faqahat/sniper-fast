"""TRAP core: the ONE decision module used identically by replay, shadow and (later) live.

  * row parsing of the raw collector tape (one JSON line per tx: s, i, sig, err, cup, signers, mints, ixn, ev, tb, sd, tips)
  * tagger: create fingerprint (fast pre-filter) + funding-root confirm (via a resolver callback) + hub-tx tag + hub rotation watch
  * floor: standing guarded buy with an ABSOLUTE curve limit (vsol <= lim), landing models, exit (+hold slots, hub-exit stop,
    optional stop-loss), P&L with pump fee each way + tx costs, standing-arm cost per armed slot
  * Engine: stream of rows in (slot, idx) order (near-sorted is fine) -> event records (tag, arm, exit, fill per landing model, ...)

No keys, no sends, no network here (the funding resolver is injected).  SOL amounts are floats in SOL unless named *_lam.
"""
from __future__ import annotations

import base64
import bisect
import json
import math
import struct
from dataclasses import dataclass, field

# ----------------------------------------------------------------------------------------------------------------- constants
HUBS = {
    "5aK4YKjsfpAKtQUawVWCQorARqYjHNT5dNDCuuxiMuwQ": "hub1",
    "5DqGiPZRnRNKRgy3zhCY12KC14nNRdiUmwCEr23tDDh3": "hub2",
    "9sQ93Ysush6mXCi6DEuVbPCnoBmEoBYGQDQet8SXyYxx": "hub3",
}
TRADE_DISC = bytes.fromhex("bddb7fd34ee661ee")
CREATE_DISC = bytes.fromhex("1b72a94ddeeb6376")
SUPPLY = 1_000_000_000_000_000            # 1e9 tokens x 1e6
TOK_OFF = 73_000_000_000_000              # virtual token reserve = curve token balance + this
K_CURVE = 30_000_000_000 * 1_073_000_000_000_000   # vsol_lam * vtok of a fresh curve
PUMP_FEE = 0.0125                         # per side (harness calib)
LAMP = 1e9

# create fingerprint (exact values from trap5ak c987_fp / create987 data)
FP_CREATE_CUP = 250_000
FP_CREATE_BUY_LAM = 987_654_320
FP_BUNDLE_CUP = 5_000_000
FP_BUNDLE_TIP_LAM = 7_000_000
FP_BUNDLE_N = (2, 4)
EXIT_MIN_PCT = 10.0                       # a hub exit = hub-paid sell of >= 10 % of supply (event/log definition)

B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"


def b58(b: bytes) -> str:
    n = int.from_bytes(b, "big"); s = ""
    while n:
        n, r = divmod(n, 58); s = B58[r] + s
    return "1" * (len(b) - len(b.lstrip(b"\0"))) + s


def vsol_limit_to_curve_band(lim_vsol: float, lo_vsol: float = 30.0):
    """absolute floor limit (vsol <= lim) as the snipe-guard CURVE band on the curve's token balance: lo <= bal <= hi.
    vsol <= lim  <=>  vtok >= K/lim  <=>  bal >= K/lim - OFF.  The upper bound is the full curve (vsol >= lo_vsol)."""
    lo_bal = int(math.ceil(K_CURVE / (lim_vsol * LAMP))) - TOK_OFF
    hi_bal = int(K_CURVE // int(lo_vsol * LAMP)) - TOK_OFF
    return lo_bal, hi_bal


# ----------------------------------------------------------------------------------------------------------------- parsing
@dataclass
class Trade:
    s: int
    i: int
    k: int                 # event order inside the tx
    mint: str
    buy: bool
    sol: float             # SOL in/out of the curve (event amount)
    tok: int
    user: str
    vsol: float            # virtual SOL reserve AFTER the trade (SOL)
    vtok: int              # virtual token reserve AFTER the trade
    payer: str             # tx fee payer (signers[0])
    nsig: int
    hub: str | None        # hub name if a known hub signed the tx
    cup: int | None
    tip: int               # Jito tip lamports in the tx
    sig: str

    @property
    def pct(self):
        return 100.0 * self.tok / SUPPLY

    @property
    def key(self):
        return (self.s, self.i, self.k)


def parse_line(line: str):
    try:
        return json.loads(line)
    except Exception:
        return None


def hub_of(signers, hubs=HUBS):
    for w in signers or ():
        if w in hubs:
            return hubs[w]
    return None


def trades_of(row, hubs=HUBS):
    """pump trade events of a successful tx row."""
    if row.get("err") is not None:
        return []
    out = []
    signers = row.get("signers") or []
    hub = hub_of(signers, hubs)
    tip = sum(t[1] for t in row.get("tips") or [])
    for k, e in enumerate(row.get("ev") or ()):
        try:
            raw = base64.b64decode(e)
        except Exception:
            continue
        if raw[:8] != TRADE_DISC or len(raw) < 113:
            continue
        sol, tok = struct.unpack_from("<QQ", raw, 40)
        isb = raw[56]
        if isb not in (0, 1) or tok == 0:
            continue
        vsol, vtok = struct.unpack_from("<QQ", raw, 97)
        out.append(Trade(row["s"], row["i"], k, b58(raw[8:40]), bool(isb), sol / LAMP, tok, b58(raw[57:89]), vsol / LAMP, vtok,
                         signers[0] if signers else "", len(signers), hub, row.get("cup"), tip, row.get("sig", "")))
    return out


def create_of(row):
    """create record of a successful create tx row, or None: mint, user (payer), creator (fee account), cup, create-buy lamports."""
    if row.get("err") is not None:
        return None
    ixn = row.get("ixn") or ()
    if "CreateV2" not in ixn and "Create" not in ixn:
        return None
    cr = None
    for e in row.get("ev") or ():
        try:
            raw = base64.b64decode(e)
        except Exception:
            continue
        if raw[:8] != CREATE_DISC:
            continue
        try:
            o = 8
            for _ in range(3):
                n = struct.unpack_from("<I", raw, o)[0]; o += 4 + n
            mint, curve, user, creator = (b58(raw[o + 32 * q:o + 32 * q + 32]) for q in range(4))
        except Exception:
            continue
        cr = {"mint": mint, "user": user, "creator": creator}
        break
    if cr is None:
        return None
    buy = [t for t in trades_of(row) if t.mint == cr["mint"] and t.buy]
    cr.update(s=row["s"], i=row["i"], bt=row.get("bt"), sig=row.get("sig"), payer=(row.get("signers") or [""])[0], cup=row.get("cup"),
              buy_lam=int(round(buy[0].sol * LAMP)) if buy else 0, vsol=buy[-1].vsol if buy else 30.0, vtok=buy[-1].vtok if buy else None)
    return cr


def fp_create(cr) -> bool:
    """fast pre-filter at the create tx (available at the create slot): CU price 250,000 + create buy exactly 0.98765432 SOL +
    payer != fee account."""
    return cr is not None and cr.get("cup") == FP_CREATE_CUP and cr.get("buy_lam") == FP_CREATE_BUY_LAM and cr["user"] != cr["creator"]


def fp_bundle(cr, slot_rows) -> dict:
    """same-slot bundle check: buys at idx create+1, +2, ... with CU price 5,000,000; count 2 or 4; last with a 0.007 SOL tip."""
    by_i = {}
    for r in slot_rows:
        if r.get("s") == cr["s"] and r.get("err") is None:
            by_i[r["i"]] = r
    n = 0; last_tip = None; q = cr["i"] + 1
    while q in by_i:
        r = by_i[q]
        if r.get("cup") != FP_BUNDLE_CUP or not any(t.buy and t.mint == cr["mint"] for t in trades_of(r)):
            break
        n += 1; last_tip = sum(t[1] for t in r.get("tips") or []); q += 1
    return {"n": n, "last_tip": last_tip, "ok": n in FP_BUNDLE_N and last_tip == FP_BUNDLE_TIP_LAM}


# ----------------------------------------------------------------------------------------------------------------- curve / P&L
def buy_tokens(vsol, vtok, x):
    """tokens out for x SOL into the curve at state (vsol SOL, vtok)."""
    kk = vsol * vtok
    return vtok - kk / (vsol + x)


def pnl_round_trip(fill_vsol, fill_vtok, sell_vsol, sell_vtok, x, fee=PUMP_FEE, buy_cost=0.0, sell_cost=0.0):
    """trap5ak P&L model: buy x SOL at the fill state; the market after us is the real tape shifted by our x SOL (SOL-preserving);
    sell all at the sell state. Pump fee on both legs; tx costs in SOL."""
    q = buy_tokens(fill_vsol, fill_vtok, x)
    S1 = sell_vsol + x
    kk1 = sell_vsol * sell_vtok
    T1 = kk1 / S1
    out = S1 - kk1 / (T1 + q)
    return out * (1 - fee) - x * (1 + fee) - buy_cost - sell_cost


def min_out_at_limit(lim_vsol, x):
    """min_out computed at the limit state (as the engine does): tokens the buy would get at exactly vsol = lim."""
    vtok_lim = K_CURVE / (lim_vsol * LAMP)
    return buy_tokens(lim_vsol, vtok_lim, x)


def fills(state_vsol, state_vtok, lim_vsol, x, use_min_out=True):
    """fill rule of one landed try: the curve at its execution position is at/below the absolute limit and min_out holds."""
    if state_vsol > lim_vsol * (1 + 1e-12):
        return False
    if use_min_out:
        return buy_tokens(state_vsol, state_vtok, x) >= min_out_at_limit(lim_vsol, x) * (1 - 1e-9)
    return True


# ----------------------------------------------------------------------------------------------------------------- landing models
INF = float("inf")


class Landing:
    """where our try of a slot executes. pos(slot, cross_i, start_low) -> block idx (our tx sits after every trade with
    idx < pos; -inf = before all, +inf = end of slot) or None = no landed try in that slot (no fee)."""
    name = "?"

    def reset(self):
        pass

    def pos(self, slot, cross_i, start_low):
        raise NotImplementedError


class KBehind(Landing):
    """k positions behind the trade that crossed the limit (same slot); a slot that starts below the limit: we sit first."""
    def __init__(self, k):
        self.k = k; self.name = f"k{k}"

    def pos(self, slot, cross_i, start_low):
        if cross_i is None:
            return -INF
        return cross_i + self.k


class EndOfSlot(Landing):
    name = "slot_end"

    def pos(self, slot, cross_i, start_low):
        return INF


class NextSlot(Landing):
    """our try of the crossing slot lands BEFORE the crossing trade (fails); later slots: end of slot (trap5ak next_slot_end)."""
    name = "next_slot"

    def pos(self, slot, cross_i, start_low):
        if cross_i is not None and not start_low:
            return -INF
        return INF


class Measured(Landing):
    """one world of the measured distribution of our real pre-sent fills: (dslot, didx).
    dslot 0: we land didx positions behind the crossing trade.  dslot d>=1: the crossing-slot try lands before the crossing (fails),
    the next d-1 slots have no landed try, slot +d lands at absolute idx didx."""
    def __init__(self, dslot, didx):
        self.d, self.j = int(dslot), int(didx); self.name = f"meas({dslot},{didx})"; self.pending = None

    def reset(self):
        self.pending = None

    def pos(self, slot, cross_i, start_low):
        if self.pending is not None:
            tgt = self.pending
            if slot < tgt:
                return None
            self.pending = None
            if slot == tgt:
                return self.j
        if cross_i is not None and not start_low:
            if self.d == 0:
                return cross_i + self.j
            self.pending = slot + self.d
            return -INF
        if start_low:
            return -INF if self.d == 0 else self.j
        return -INF   # nothing to catch: the try lands somewhere above the limit and fails


def model_by_name(name):
    if name.startswith("k"):
        return KBehind(int(name[1:]))
    if name == "slot_end":
        return EndOfSlot()
    if name == "next_slot":
        return NextSlot()
    raise ValueError(name)


# ----------------------------------------------------------------------------------------------------------------- config
@dataclass
class FloorCfg:
    lim_vsol: float = 33.0              # absolute limit: fill only when the curve is at vsol <= lim
    vol_min: float = 60.0               # armed only once traded volume before the slot >= this (SOL); 0 = off
    max_age: int = 700                  # slots after create the arm stays up
    hold: int = 6                       # sell this many slots after the fill
    exit_pos: float = INF               # block position of our sell in its slot (INF = end of slot, as trap5ak)
    stop_on_hub_exit: bool = True       # a hub-paid sell during the hold: sell at the end of the next slot
    sl: float | None = None             # stop-loss on end-of-slot value (fraction), sell at the end of the next slot
    max_fills: int = 1                  # positions per mint
    tag_delay: int = 3                  # slots from the create to the tag (RPC funding check latency)
    fail_cost: float = 95_706 / LAMP    # SOL per armed slot without a fill (measured: 13.0 landed failed tries x 7,338 lamports)
    buy_cost: float = 111_000 / LAMP    # filled try fee + tip (measured median)
    sell_cost: float = (1_805_001 + 5_020) / LAMP   # sell fee + tip + ATA rent not refunded (harness cost identity)
    sizes: tuple = (0.25, 0.5, 1.0)
    use_min_out: bool = True


# ----------------------------------------------------------------------------------------------------------------- floor sim
class Gaps:
    """tape coverage: failed block fetches (slots) + holes between recorder runs (slot intervals)."""
    def __init__(self, failed=(), holes=()):
        self.failed = sorted(set(failed)); self.holes = sorted(holes)

    def hit(self, s0, s1):
        k = bisect.bisect_left(self.failed, s0)
        if k < len(self.failed) and self.failed[k] <= s1:
            return True
        for a, b in self.holes:
            if a <= s1 and s0 <= b:
                return True
        return False

    def __bool__(self):
        return True


def load_measured(path="/home/it/sniper-data/trap/landing_measured.json"):
    """measured landing worlds as [(dslot, didx, weight)] (unique pairs, weight = count)."""
    import collections
    d = json.load(open(path))
    c = collections.Counter((int(a), int(b)) for a, b in d["pairs"])
    return [(a, b, float(n)) for (a, b), n in sorted(c.items())]


class MintTape:
    """sorted trades of one mint with per-slot grouping and state lookups."""
    def __init__(self, trades):
        self.T = sorted(trades, key=lambda t: t.key)
        self.keys = [t.key for t in self.T]

    def state_before(self, s, pos):
        """(vsol, vtok) after every trade before (s, pos). pos = -inf/+inf allowed. None if no trade before."""
        if pos == INF:
            q = bisect.bisect_right(self.keys, (s, 1 << 30, 0))
        elif pos == -INF:
            q = bisect.bisect_left(self.keys, (s, -1, 0))
        else:
            q = bisect.bisect_left(self.keys, (s, int(math.ceil(pos)), 0))
        if q == 0:
            return None
        t = self.T[q - 1]
        return t.vsol, t.vtok

    def slot_trades(self, s):
        a = bisect.bisect_left(self.keys, (s, -1, 0)); b = bisect.bisect_right(self.keys, (s, 1 << 30, 0))
        return self.T[a:b]

    def trade_slots(self, s0, s1):
        a = bisect.bisect_left(self.keys, (s0, -1, 0)); b = bisect.bisect_right(self.keys, (s1, 1 << 30, 0))
        return sorted({t.s for t in self.T[a:b]})

    def volume_before(self, s):
        q = bisect.bisect_left(self.keys, (s, -1, 0))
        return sum(t.sol for t in self.T[:q])


def vol_arm_slot(tape: "MintTape", vol_min):
    """first slot at which the traded volume of EARLIER slots is >= vol_min (None if never on this tape)."""
    if vol_min <= 0:
        return -1
    c = 0.0
    for t in tape.T:
        c += t.sol
        if c >= vol_min:
            return t.s + 1
    return None


def simulate(tape: MintTape, create_s, arm_s, cfg: FloorCfg, model: Landing, horizon, gaps=None):
    """walk the armed slots of one mint with one standing try per slot. Returns dict(positions, armed_slots, fail_cost, done).
    Each position: fill slot/pos/state/cause, sell slot/state/why, pnl per size, final (sell slot settled on the tape).
    Causal: the vol filter uses trades of earlier slots; stops use what was on chain at the end of the slot before the sell."""
    model.reset()
    T = tape
    pos_out = []
    armed = 0
    last_slot = min(create_s + cfg.max_age, horizon)
    va = vol_arm_slot(T, cfg.vol_min)
    if va is None:
        return {"positions": [], "armed_slots": 0, "fail_cost": 0.0, "done": horizon > create_s + cfg.max_age, "arm_slot": None}
    s = max(arm_s, create_s, va)
    arm_slot = s
    lim = cfg.lim_vsol * (1 + 1e-12)
    trade_slot_list = T.trade_slots(s, last_slot + cfg.hold + 2)
    n_fills = 0
    while s <= last_slot and n_fills < cfg.max_fills:
        st0 = T.state_before(s, -INF)
        if st0 is None:
            s += 1; continue
        start_low = st0[0] <= lim
        ts = T.slot_trades(s)
        if not ts and not start_low and getattr(model, "pending", None) is None:
            # empty slots above the limit: every landed try fails; jump to the next trade slot in bulk
            k = bisect.bisect_left(trade_slot_list, s)
            nxt = trade_slot_list[k] if k < len(trade_slot_list) else last_slot + 1
            nxt = max(s + 1, min(nxt, last_slot + 1))
            armed += nxt - s
            s = nxt; continue
        cross = None
        if not start_low:
            for t in ts:
                if t.vsol <= lim:
                    cross = t; break
        p = model.pos(s, cross.i if cross is not None else None, start_low)
        if p is None:
            s += 1; continue
        st = T.state_before(s, p) or st0
        if not fills(st[0], st[1], cfg.lim_vsol, max(cfg.sizes), cfg.use_min_out):
            armed += 1
            s += 1; continue
        # ---- filled at (s, p)
        cause = "already_low" if cross is None else ("hub_exit" if (cross.hub and not cross.buy) else ("sell" if not cross.buy else "buy"))
        sell_s = s + cfg.hold; why = "timer"; sell_p = cfg.exit_pos
        for t_s in range(s, s + cfg.hold):
            stop = False
            if cfg.stop_on_hub_exit:
                for t in T.slot_trades(t_s):
                    after_us = t_s > s or (p != INF and (p == -INF or t.i >= p))
                    if t.hub and not t.buy and after_us and t.pct >= 1.0:
                        stop = True; why = "hub_exit_stop"; break
            if not stop and cfg.sl is not None:
                e = T.state_before(t_s, INF)
                if e and pnl_round_trip(st[0], st[1], e[0], e[1], 1.0) <= -cfg.sl:
                    stop = True; why = "stop_loss"
            if stop:
                if t_s + 1 < sell_s:
                    sell_s = t_s + 1; sell_p = INF
                break
        es = T.state_before(sell_s, sell_p) or st
        gap = bool(gaps.hit(s - 1, sell_s)) if gaps is not None else False
        pnl = {str(x): pnl_round_trip(st[0], st[1], es[0], es[1], x, buy_cost=cfg.buy_cost, sell_cost=cfg.sell_cost) for x in cfg.sizes}
        pos_out.append({"fill_s": s, "fill_age": s - create_s, "fill_pos": (None if p in (INF, -INF) else p),
                        "fill_pos_kind": ("end" if p == INF else "start" if p == -INF else "idx"),
                        "fill_vsol": round(st[0], 6), "cause": cause, "cross_i": cross.i if cross is not None else None,
                        "cross_payer": cross.payer if cross is not None else None, "cross_pct": round(cross.pct, 3) if cross is not None else None,
                        "sell_s": sell_s, "sell_vsol": round(es[0], 6), "why": why, "pnl": pnl, "final": sell_s + 2 <= horizon, "gap": gap})
        n_fills += 1
        s = sell_s + 1
    done = (s > create_s + cfg.max_age or n_fills >= cfg.max_fills) and all(q["final"] for q in pos_out)
    return {"positions": pos_out, "armed_slots": armed, "fail_cost": armed * cfg.fail_cost, "done": done, "arm_slot": arm_slot}


def exit_only(tape: MintTape, cfg: FloorCfg, k=1, entry="behind", our_wallet=None, txf=0.001):
    """trap5ak's FLOOR abstraction (for the regression check): no standing arm; only the first hub-signed sell counts (if its vsol >
    lim, the first later hub sell with vsol <= lim); state k positions behind it ('behind' = right behind = k 1) or at the end of
    its slot ('slot_end'); sell at the end of slot +hold; tx cost txf on the buy. Tokens where our_wallet bought within 10 slots
    after the exit are skipped (as trap5ak)."""
    ex = [t for t in tape.T if t.hub and not t.buy]
    if not ex:
        return None
    e = ex[0]
    if our_wallet and any(t.user == our_wallet and t.buy and e.s <= t.s <= e.s + 10 for t in tape.T):
        return None
    if e.vsol > cfg.lim_vsol:
        c = [t for t in ex if t.vsol <= cfg.lim_vsol]
        if not c:
            return None
        e = c[0]
    if entry == "behind":
        st = tape.state_before(e.s, e.i + k)
        s0 = e.s
    elif entry == "slot_end":
        st = tape.state_before(e.s, INF); s0 = e.s
    else:
        raise ValueError(entry)
    es = tape.state_before(s0 + cfg.hold, INF)
    return {"exit_s": e.s, "exit_i": e.i, "exit_vsol": e.vsol, "fill_vsol": st[0],
            "pnl": {str(x): pnl_round_trip(st[0], st[1], es[0], es[1], x, buy_cost=txf, sell_cost=0.0) for x in cfg.sizes}}


def exits_of(tape: MintTape, min_pct=EXIT_MIN_PCT):
    """hub-paid sells (a known hub signed the tx) of >= min_pct of supply."""
    return [t for t in tape.T if t.hub and not t.buy and t.pct >= min_pct]


# ----------------------------------------------------------------------------------------------------------------- engine
@dataclass
class MintState:
    mint: str
    create: dict | None = None
    first_s: int = 0
    trades: list = field(default_factory=list)
    sigs: set = field(default_factory=set)
    slot_rows: list = field(default_factory=list)      # create-slot rows (for the bundle check)
    fp: bool = False
    bundle: dict | None = None
    fund: dict | None = None
    tag: str | None = None          # 'fund' | 'hub_tx'
    tag_hub: str | None = None
    tag_slot: int | None = None
    emitted: set = field(default_factory=set)
    exits_seen: set = field(default_factory=set)
    unknown_root: str | None = None
    done: bool = False
    dirty: bool = True


class Engine:
    """stream engine. feed(row) rows of the raw tape; advance(watermark) evaluates what the tape fully covers.
    resolver(payer, slot) -> {'res': 'chain'|'other'|'busy'|'empty'|'err', 'root': wallet, 'signers': [...], 'hub': name|None}
    emit(record) receives every event record (dict with 'ev')."""

    def __init__(self, cfg: FloorCfg, models: list, resolver, emit, tag_mode="fund", hubs=None, settle=4, gaps=None,
                 measured=None, track_loose=True, on_drop=None):
        self.cfg = cfg; self.models = models; self.resolver = resolver; self.emit = emit; self.tag_mode = tag_mode
        self.hubs = dict(hubs or HUBS); self.settle = settle; self.gaps = gaps
        self.on_drop = on_drop; self.create_sigs = set()
        self.measured = measured or []          # list of (dslot, didx, weight)
        self.M: dict[str, MintState] = {}
        self.max_slot = 0
        self.cand_hubs = {}
        self.track_loose = track_loose
        self.stats = {"rows": 0, "creates": 0, "fp": 0, "tags": 0}

    # -- row intake
    def feed(self, row):
        if row is None:
            return
        self.stats["rows"] += 1
        s = row.get("s", 0)
        if s > self.max_slot:
            self.max_slot = s
        cr = create_of(row)
        if cr is not None and cr["sig"] in self.create_sigs:
            cr = None
        if cr is not None:
            self.create_sigs.add(cr["sig"])
            self.stats["creates"] += 1
            fp = fp_create(cr)
            loose = cr.get("buy_lam") == FP_CREATE_BUY_LAM
            if fp or (loose and self.track_loose):
                m = self.M.get(cr["mint"]) or MintState(cr["mint"], first_s=cr["s"])
                m.create = cr; m.fp = fp; m.first_s = cr["s"]; self.M[cr["mint"]] = m
                self.emit({"ev": "create", "mint": cr["mint"], "s": cr["s"], "i": cr["i"], "bt": cr.get("bt"), "payer": cr["payer"],
                           "creator": cr["creator"], "cup": cr["cup"], "buy_lam": cr["buy_lam"], "fp_create": fp})
                if fp:
                    self.stats["fp"] += 1
                    self._resolve(m)
        signers = row.get("signers") or []
        hub = hub_of(signers, self.hubs)
        if hub and row.get("err") is None:
            tmints = {t[0] for t in row.get("tb") or []} | {t.mint for t in trades_of(row, self.hubs)}
            for mt in tmints:
                if not mt.endswith("pump") and mt not in self.M:
                    continue
                m = self.M.get(mt)
                if m is None:
                    m = MintState(mt, first_s=s); self.M[mt] = m
                if m.tag is None:
                    m.tag = "hub_tx"; m.tag_hub = hub; m.tag_slot = s + 1
                    self.stats["tags"] += 1
                    self.emit({"ev": "tag", "mint": mt, "how": "hub_tx", "hub": hub, "s": s, "tag_slot": m.tag_slot, "sig": row.get("sig"),
                               "late": m.create is None})
        for mt in row.get("mints") or ():
            m = self.M.get(mt)
            if m is None or m.done:
                continue
            sig = row.get("sig")
            if sig in m.sigs:
                continue
            m.sigs.add(sig)
            if m.create and s == m.create["s"]:
                m.slot_rows.append(row)
            for t in trades_of(row, self.hubs):
                if t.mint == mt:
                    m.trades.append(t)
                    m.dirty = True
                    self._watch(m, t, row)

    def _resolve(self, m):
        cr = m.create
        try:
            f = self.resolver(cr["payer"], cr["s"]) if self.resolver else None
        except Exception as e:  # noqa: BLE001
            f = {"res": "err", "e": str(e)[:80]}
        m.fund = f or {"res": "none"}
        root_hub = (f or {}).get("hub")
        if root_hub and m.tag is None:
            m.tag = "fund"; m.tag_hub = root_hub; m.tag_slot = cr["s"] + self.cfg.tag_delay
            self.stats["tags"] += 1
            self.emit({"ev": "tag", "mint": m.mint, "how": "fp+fund", "hub": root_hub, "s": cr["s"], "tag_slot": m.tag_slot,
                       "payer": cr["payer"], "root": f.get("root")})
        elif f and f.get("res") == "chain" and not root_hub:
            m.unknown_root = f.get("root")
            self.emit({"ev": "rotation_watch", "what": "fp_create_unknown_root", "mint": m.mint, "s": cr["s"], "payer": cr["payer"],
                       "root": f.get("root"), "signers": f.get("signers")})
        else:
            self.emit({"ev": "fund_miss", "mint": m.mint, "s": cr["s"], "payer": cr["payer"], "res": (f or {}).get("res")})

    def _watch(self, m, t, row):
        """exit + hub rotation watch on a trade of a tracked mint."""
        if t.buy or t.pct < EXIT_MIN_PCT:
            return
        if t.hub:
            k = (t.s, t.i)
            if k not in m.exits_seen:
                m.exits_seen.add(k)
                self.emit({"ev": "exit", "mint": m.mint, "s": t.s, "i": t.i, "hub": t.hub, "seller": t.user, "pct": round(t.pct, 2),
                           "sol": round(t.sol, 4), "vsol_after": round(t.vsol, 4), "age": t.s - (m.create or {}).get("s", m.first_s),
                           "tag": m.tag, "fp": m.fp, "sig": t.sig})
            return
        # multi-signer sell paid by a wallet that is not the seller, on a fingerprint mint -> candidate hub (log only)
        if m.fp and t.nsig >= 2 and t.payer != t.user and t.payer not in self.hubs:
            n = self.cand_hubs.setdefault(t.payer, 0) + 1
            self.cand_hubs[t.payer] = n
            self.emit({"ev": "rotation_watch", "what": "candidate_hub", "wallet": t.payer, "mint": m.mint, "s": t.s, "pct": round(t.pct, 2),
                       "sol": round(t.sol, 4), "nsig": t.nsig, "root_match": t.payer == m.unknown_root, "seen": n})

    # -- evaluation
    def advance(self, watermark):
        """evaluate every tagged mint up to the watermark slot (all rows of slots <= watermark are in)."""
        horizon = watermark - self.settle
        for m in list(self.M.values()):
            if m.done:
                continue
            if m.bundle is None and m.create and horizon > m.create["s"]:
                m.bundle = fp_bundle(m.create, m.slot_rows)
                self.emit({"ev": "bundle", "mint": m.mint, "n": m.bundle["n"], "last_tip": m.bundle["last_tip"], "ok": m.bundle["ok"],
                           "fp_create": m.fp, "tag": m.tag})
            if m.tag is None:
                if horizon > (m.create or {}).get("s", m.first_s) + self.cfg.max_age + self.cfg.hold + 10:
                    m.done = True; self._drop(m)
                continue
            if not m.dirty and horizon < (m.create or {}).get("s", m.first_s) + self.cfg.max_age + self.cfg.hold + 10:
                continue
            self._eval(m, horizon)

    def _eval(self, m, horizon):
        create_s = m.create["s"] if m.create else m.first_s
        tape = MintTape(m.trades)
        all_done = True
        if "arm" not in m.emitted:
            va = vol_arm_slot(tape, self.cfg.vol_min)
            arm_s = None if va is None else max(m.tag_slot, va, create_s)
            if arm_s is not None and arm_s <= min(horizon, create_s + self.cfg.max_age):
                m.emitted.add("arm")
                self.emit({"ev": "arm", "mint": m.mint, "slot": arm_s, "age": arm_s - create_s, "tag": m.tag, "hub": m.tag_hub,
                           "lim_vsol": self.cfg.lim_vsol, "vol_min": self.cfg.vol_min, "vol": round(tape.volume_before(arm_s), 3)})
        for model in self.models:
            r = simulate(tape, create_s, m.tag_slot, self.cfg, model, horizon, self.gaps)
            all_done &= r["done"]
            for p in r["positions"]:
                key = (model.name, p["fill_s"])
                if p["final"] and key not in m.emitted:
                    m.emitted.add(key)
                    self.emit(dict(ev="fill", model=model.name, mint=m.mint, tag=m.tag, hub=m.tag_hub, create_s=create_s, **p))
            if r["done"] and ("arm_end", model.name) not in m.emitted:
                m.emitted.add(("arm_end", model.name))
                self.emit({"ev": "arm_end", "model": model.name, "mint": m.mint, "armed_slots": r["armed_slots"], "fail_cost": r["fail_cost"],
                           "fills": len(r["positions"])})
        if self.measured:
            agg = self._eval_measured(tape, create_s, m, horizon)
            all_done &= agg is not None
        m.dirty = False
        if all_done and horizon > create_s + self.cfg.max_age + self.cfg.hold + 2:
            m.done = True; self._drop(m)

    def _eval_measured(self, tape, create_s, m, horizon):
        """expected result over the measured landing worlds (deterministic weighted mean). Emitted once, when every world is done."""
        if ("measured",) in m.emitted:
            return True
        tot_w = 0.0; acc = {str(x): 0.0 for x in self.cfg.sizes}; pf = 0.0; fc = 0.0; causes = {}; worst = {str(x): 0.0 for x in self.cfg.sizes}
        fills_list = []
        for d, j, w in self.measured:
            r = simulate(tape, create_s, m.tag_slot, self.cfg, Measured(d, j), horizon, self.gaps)
            if not r["done"]:
                return None
            tot_w += w; fc += w * r["fail_cost"]
            if r["positions"]:
                p = r["positions"][0]
                if p["gap"]:
                    continue
                pf += w
                causes[p["cause"]] = causes.get(p["cause"], 0) + w
                for x in acc:
                    acc[x] += w * sum(q["pnl"][x] for q in r["positions"])
                    worst[x] = min(worst[x], p["pnl"][x])
                fills_list.append((p["fill_s"], p["fill_vsol"]))
        if tot_w == 0:
            return True
        m.emitted.add(("measured",))
        self.emit({"ev": "fill_measured", "mint": m.mint, "tag": m.tag, "hub": m.tag_hub, "create_s": create_s,
                   "p_fill": round(pf / tot_w, 4), "exp_pnl": {x: v / tot_w for x, v in acc.items()}, "worst": worst,
                   "exp_fail_cost": fc / tot_w, "causes": {k: round(v / tot_w, 4) for k, v in causes.items()},
                   "fill_s_first": min(fills_list)[0] if fills_list else None})
        return True

    def _drop(self, m):
        if self.on_drop:
            self.on_drop(m)
        m.trades = []; m.sigs = set(); m.slot_rows = []
