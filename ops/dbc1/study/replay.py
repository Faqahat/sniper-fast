"""Counterfactual replay on the validated trade tapes: bonding-curve phase (exact DBC math, src/curve.py) and, after graduation,
the migrated DAMM v2 pool as a full-range constant-product pool (verified against tape executions, out/damm_check.txt).
We insert OUR buy after tape position k, re-run every later trade on the shifted state, and sell by a rule.
 - our price impact: exact pool math; venue fee at that moment (curve: config schedule, src/feemodel.py; migrated pool: its base fee)
 - follower stress `fol`: every OTHER wallet's buy after our entry is cut to `fol` of its quote size (1.0 = as on tape, 0.8 = stress);
   a wallet's later sells are scaled by (tokens it holds in the replay / tokens it held on tape)
 - displacement `drop`: trades of these wallets after our entry are removed (we took their fill; their followers stay)
 - exit: `hold_slots` after entry; exit_at 'end' = our sell lands after every tape trade of the exit slot (conservative default),
   'start' = before them; exit_k = explicit tape index (self-check); optional take-profit / stop on the marginal price.
 - if the curve completes while we hold, trading continues on the migrated pool (tape trades there are replayed too)
Amounts: SOL for quote, raw token units internally. Returns dict or None (no room on the curve)."""
import numpy as np
from curve import Curve
from feemodel import base_fee

LAM = 1e9


class Tape:
    __slots__ = ("mint", "cfg", "cv", "slot", "idx", "t", "buy", "q", "b", "trader", "dbc", "n", "qcum", "dec", "collect0", "act", "act_type", "thr", "mfee", "q0m", "b0m", "n_dbc", "kind")

    def __init__(self, mint, cfg, df, activation, act_type):
        """df: ALL trades of one token sorted by (slot, idx): columns slot, idx, t, buy, native, amount, trader, dbc"""
        self.mint, self.cfg = mint, cfg
        self.cv = Curve(cfg)
        self.dec = cfg["token_decimal"]
        self.collect0 = cfg["collect_fee_mode"] == 0
        self.slot = df.slot.values.astype(np.int64); self.idx = df.idx.values.astype(np.int64); self.t = df.t.values.astype(np.int64)
        self.buy = df.buy.values.astype(bool)
        self.q = df.native.values.astype(float) * LAM
        self.b = df.amount.values.astype(float) * 10.0 ** self.dec
        self.trader = df.trader.values
        self.dbc = df.dbc.values.astype(bool)
        self.n = len(df)
        self.n_dbc = int(self.dbc.sum())
        self.qcum = np.cumsum(np.where(self.buy, self.q, -self.q) * self.dbc)
        self.act, self.act_type = activation, act_type
        self.thr = float(cfg["mig_quote_thr"])
        # kind: 0 curve trade, 1 migrated-pool trade (after the curve is full), 2 trade on some other pool of the same token (ignored by the replay)
        self.kind = np.where(self.dbc, 0, np.where(self.qcum >= self.thr * 0.999, 1, 2)).astype(np.int8)
        self.mfee = cfg.get("migrated_pool_fee_bps", 25) / 1e4
        # migrated pool at its opening: quote = threshold less the 0.2% protocol cut and the partner/creator migration fee, price = migration price
        self.q0m = self.thr * (1 - 0.002) * (1 - cfg.get("migration_fee_pct", 0) / 100.0)
        self.b0m = self.q0m / self.cv.price(self.cv.smax)

    def fee_at(self, slot, t):
        el = (slot - self.act) if self.act_type == 0 else (t - self.act)
        return base_fee(self.cfg, el)

    def pos_after(self, slot, idx):
        key = self.slot * 100000 + self.idx
        return int(np.searchsorted(key, slot * 100000 + idx, side="right")) - 1

    def pos_slot_end(self, slot):
        return int(np.searchsorted(self.slot, slot, side="right")) - 1


def replay(tp, k, x_sol, hold_slots=1, entry_slot=None, entry_t=None, fol=1.0, drop=(), tp_mult=None, sl_mult=None, exit_k=None, exit_at="end",
           trail=None, early_k=None, early_mult=None, react_lag=1):
    """Reactive exits (tp_mult / sl_mult / trail / early check) are seen at a tape trade and OUR sell lands `react_lag` slots later,
    after every tape trade of that slot (conservative).  trail = exit when the price falls this fraction below its high since entry.
    early_k / early_mult = at `early_k` slots after entry, exit unless the price is at least early_mult x our entry price."""
    cv = tp.cv
    on_curve = (k < 0) or tp.qcum[k] < tp.thr * 0.999
    if entry_slot is None:
        entry_slot = int(tp.slot[k]) if k >= 0 else int(tp.slot[0])
        entry_t = int(tp.t[k]) if k >= 0 else int(tp.t[0])
    x = x_sol * LAM
    Q = B = 0.0
    if on_curve:
        q0 = max(tp.qcum[k], 0.0) if k >= 0 else 0.0
        if q0 >= tp.thr * 0.999999:
            return None
        s = cv.s_at(q0)
        f_in = tp.fee_at(entry_slot, entry_t)
        room = tp.thr - q0
        q_c = x * (1 - f_in) if tp.collect0 else x
        if q_c > room:
            q_c = room
            x = q_c / (1 - f_in) if tp.collect0 else q_c
        tok, s, _ = cv.buy(s, q_c)
        if not tp.collect0:
            tok *= (1 - f_in)
        qc = q0 + q_c
        p_entry = cv.price(s)
        completed = qc >= tp.thr * 0.999999
    else:
        # entry on the migrated pool: rebuild its state from the tape
        Q, B = tp.q0m, tp.b0m
        for j in range(0, k + 1):
            if tp.kind[j] != 1:
                continue
            if tp.buy[j]:
                Q += tp.q[j]; B -= tp.b[j]
            else:
                Q -= tp.q[j]; B += tp.b[j]
        if Q <= 0 or B <= 0:
            return None
        f_in = tp.mfee
        q_c = x * (1 - f_in)
        tok = B * q_c / (Q + q_c)
        Q += q_c; B -= tok
        p_entry = Q / B
        qc = tp.thr
        completed = True
        s = cv.smax
    held_tape, held_rep = {}, {}
    for j in range(0, k + 1):
        w = tp.trader[j]
        held_tape[w] = held_tape.get(w, 0.0) + (tp.b[j] if tp.buy[j] else -tp.b[j])
    held_rep.update(held_tape)
    if on_curve and completed:
        Q, B = tp.q0m, tp.b0m
    reason, jx = "end", tp.n - 1
    target = entry_slot + hold_slots + (1 if exit_at == "end" else 0)
    triggered, trig_reason, pmax, early_done = False, None, 1.0, False
    if early_k and target > entry_slot + early_k + react_lag + 1:
        pass
    for j in range(k + 1, tp.n):
        if exit_k is not None:
            if j >= exit_k:
                reason, jx = "exact", j - 1
                break
        elif tp.slot[j] >= target:
            reason, jx = (trig_reason if triggered else "timer"), j - 1
            break
        if early_k and not early_done and not triggered and tp.slot[j] > entry_slot + early_k:
            # no trade happened exactly at the check slot: the price is whatever the last trade left
            early_done = True
            r0 = (cv.price(s) if not completed else (Q / B if B > 0 else 0.0)) / p_entry
            if r0 < early_mult:
                reason, jx = "early", j - 1
                break
        w = tp.trader[j]
        if w in drop:
            continue
        kd = tp.kind[j]
        if kd == 2 or (kd == 0 and completed):
            continue                      # other pool of the token / the curve is already full in the replay
        if kd == 1 and not completed:
            completed = True              # tape graduated here: open the migrated pool
            Q, B = tp.q0m, tp.b0m
        if not completed:
            if tp.buy[j]:
                qj = tp.q[j] * fol
                if qc + qj > tp.thr:
                    qj = max(tp.thr - qc, 0.0)
                got, s, _ = cv.buy(s, qj)
                qc += qj
                held_tape[w] = held_tape.get(w, 0.0) + tp.b[j]
                held_rep[w] = held_rep.get(w, 0.0) + got * (1 if tp.collect0 else (1 - tp.fee_at(tp.slot[j], tp.t[j])))
                if qc >= tp.thr * 0.999999:
                    completed = True
                    Q, B = tp.q0m, tp.b0m
            else:
                ht, hr = held_tape.get(w, 0.0), held_rep.get(w, 0.0)
                bj = max(tp.b[j] * (hr / ht if ht > 0 else 1.0), 0.0)
                qo, s = cv.sell(s, bj)
                qc -= qo
                held_tape[w] = ht - tp.b[j]; held_rep[w] = hr - bj
            px = cv.price(s)
        else:
            if tp.buy[j]:
                qj = tp.q[j] * fol
                got = B * qj / (Q + qj)
                Q += qj; B -= got
                held_tape[w] = held_tape.get(w, 0.0) + tp.b[j]
                held_rep[w] = held_rep.get(w, 0.0) + got
            else:
                ht, hr = held_tape.get(w, 0.0), held_rep.get(w, 0.0)
                bj = max(tp.b[j] * (hr / ht if ht > 0 else 1.0), 0.0)
                qo = Q * bj / (B + bj)
                Q -= qo; B += bj
                held_tape[w] = ht - tp.b[j]; held_rep[w] = hr - bj
            px = Q / B if B > 0 else 0.0
        if not triggered:
            r = px / p_entry
            if r > pmax:
                pmax = r
            hit = None
            if tp_mult and r >= tp_mult:
                hit = "tp"
            elif sl_mult and r <= sl_mult:
                hit = "sl"
            elif trail and r <= pmax * (1 - trail):
                hit = "trail"
            elif early_k and not early_done and tp.slot[j] >= entry_slot + early_k:
                early_done = True
                if r < early_mult:
                    hit = "early"
            if hit:
                triggered = True
                trig_reason = hit
                target = int(tp.slot[j]) + react_lag + 1      # our sell lands react_lag slots later, after that slot's trades
    xs, xt = (int(tp.slot[jx]), int(tp.t[jx])) if jx >= 0 else (entry_slot, entry_t)
    if reason == "end" and triggered:
        reason = trig_reason
    if reason == "end" and early_k and not early_done:
        reason = "early_or_end"
    if reason == "timer":
        xs, xt = entry_slot + hold_slots, entry_t + int(hold_slots * 0.4)
    if reason == "exact":
        xs, xt = int(tp.slot[exit_k]), int(tp.t[exit_k])
    if not completed:
        f_out = tp.fee_at(xs, xt)
        qo, s2 = cv.sell(s, tok)
        out = qo * (1 - f_out)
        venue = "curve"
    else:
        f_out = tp.mfee
        qo = Q * tok / (B + tok) if B > 0 else 0.0
        out = qo * (1 - f_out)
        venue = "damm"
    return dict(pnl=(out - x) / LAM, spent=x / LAM, out=out / LAM, entry_fee=f_in, exit_fee=f_out, reason=reason, exit_slot=xs, entry_slot=int(entry_slot),
                entry_venue="curve" if on_curve else "damm", exit_venue=venue)
