"""DBC curve math in floats (verified against on-chain swap events by src/t06_curve_check.py -> out/curve_check.txt).
The curve is up to 16 constant-liquidity segments (Uniswap-v3 style):  dq = L*(s_b - s_a) / 2^128,  db = L*(s_b - s_a)/(s_a*s_b)
with s = sqrt price in Q64.64 (quote raw per base raw).  Here s is kept as a float of the Q64 integer; L as float."""
Q128 = 2.0 ** 128


class Curve:
    def __init__(self, cfg):
        self.s0 = float(int(cfg["sqrt_start_price"]))
        self.segs = []          # (s_lo, s_hi, L)
        lo = self.s0
        for sp, liq in cfg["curve"]:
            sp, liq = float(int(sp)), float(int(liq))
            if sp > lo and liq > 0:
                self.segs.append((lo, sp, liq))
                lo = sp
        self.smax = float(int(cfg["mig_sqrt_price"]))
        self.thr = float(cfg["mig_quote_thr"])

    def q_at(self, s):
        """quote raw needed to move the price from s0 to s"""
        q = 0.0
        for lo, hi, L in self.segs:
            if s <= lo:
                break
            q += L * (min(s, hi) - lo) / Q128
        return q

    def s_at(self, q):
        """sqrt price after q quote raw has entered the curve from the start"""
        for lo, hi, L in self.segs:
            cap = L * (hi - lo) / Q128
            if q <= cap:
                return lo + q * Q128 / L
            q -= cap
        return self.segs[-1][1]

    def buy(self, s, q_in):
        """q_in quote raw (after fee) from sqrt price s -> (tokens out raw, new s, quote left over if the curve ends)"""
        out = 0.0
        for lo, hi, L in self.segs:
            if s >= hi or q_in <= 0:
                continue
            a = max(s, lo)
            cap = L * (hi - a) / Q128
            use = min(q_in, cap)
            b = a + use * Q128 / L
            out += L * (b - a) / (a * b)
            q_in -= use
            s = b
        return out, s, q_in

    def sell(self, s, b_in):
        """b_in base raw from sqrt price s -> (quote out raw before fee, new s)"""
        out = 0.0
        for lo, hi, L in reversed(self.segs):
            if s <= lo or b_in <= 0:
                continue
            a = min(s, hi)
            cap = L * (a - lo) / (a * lo)
            use = min(b_in, cap)
            b = L * a / (L + use * a)          # new (lower) sqrt price
            out += L * (a - b) / Q128
            b_in -= use
            s = b
        return out, s

    def price(self, s):
        return (s / 2.0 ** 64) ** 2
