#!/usr/bin/env python3
"""WF1 reference implementation (pure Python, no numpy): the exact definitions of SPEC.md, used by wf1_preload.py and by the golden vectors.

Stream of landed curve trades (slot, block idx, mint, user, is_buy, sol lamports moved on the curve, tokens raw, curve virtual SOL and virtual
tokens AFTER the trade) -> per token state -> trigger detections -> paper fills. All amounts are integers / floats in lamports and raw tokens."""
import base64, gzip, json, os, struct, sys

B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
DISC = bytes.fromhex("bddb7fd34ee661ee")
# ---- frozen parameters (SPEC.md section numbers in brackets) ----
K0 = 30 * 10 ** 9 * 1073 * 10 ** 12   # curve constant: virtual SOL x virtual tokens
FEE = 0.0125                          # pump fee per side
MIN_BUY = 0.9e9                       # [2] a candidate is a single buy that moves >= 0.9 SOL on the curve
T_SOL = 0.989e9                       # [2] holding threshold, lamports worth at level B
RISE = 1.0e9                          # [2] B = curve at the start of the slot + 1 SOL
CAP = 1.135                           # [4] entry band: curve at our position within [B, B x 1.135]
AGE_MIN, AGE_MAX = 3, 400             # [2] token age in slots (slot - creation slot)
REF_MIN = 33e9                        # [2] curve at the start of the slot >= 33 SOL
W_VS = (33e9, 80e9)                   # [5] scoring state (wide): curve band at slot start
W_BUY100 = 5e9                        # [5] SOL bought in the 100 slots before the slot
W_DT = 10                             # [5] slots since the token's last trade
SCORE_ROW, SCORE_SIZE, SCORE_HOLD = 15, 0.5e9, 2     # [5] the score: our 0.5 SOL at +15 positions, sold 2 slots later
ROWS = (5, 15, 30, 60, -1)            # landing rows; -1 = next slot (after block idx 14)
SELL_IDX = 100                        # our sell executes after the trades with block idx < 100 of the exit slot
TRACK_AGE = AGE_MAX + 12              # trades are kept this long so that every exit up to 10 slots can be replayed


def b58(b):
    n = int.from_bytes(b, "big"); s = ""
    while n:
        n, r = divmod(n, 58); s = B58[r] + s
    return "1" * (len(b) - len(b.lstrip(b"\0"))) + s


def read_chunk(path):
    """one collector chunk -> landed curve trades [(slot, idx, event no, mint58, user58, is_buy, sol, tok, vsol_after, vtok_after)] in file order"""
    out = []
    try:
        with gzip.open(path, "rt", errors="replace") as fh:
            for line in fh:
                if '"ev":["' not in line or '"err":null' not in line:
                    continue
                try:
                    r = json.loads(line)
                except Exception:
                    continue
                if r.get("err") is not None:
                    continue
                en = 0
                for e in r.get("ev") or []:
                    if not e.startswith("vdt/007mYe"):
                        continue
                    try:
                        raw = base64.b64decode(e)
                    except Exception:
                        continue
                    if raw[:8] != DISC or len(raw) < 113 or raw[56] not in (0, 1):
                        continue
                    sol, tok = struct.unpack_from("<QQ", raw, 40)
                    vsol, vtok = struct.unpack_from("<QQ", raw, 97)
                    if tok == 0 or sol == 0 or vsol == 0:
                        continue
                    out.append((r["s"], r["i"], en, b58(raw[8:40]), b58(raw[57:89]), raw[56] == 1, sol, tok, vsol, vtok)); en += 1
    except (EOFError, OSError) as ex:
        sys.stderr.write("read problem %s %s\n" % (os.path.basename(path), type(ex).__name__))
    return out


def read_launches(run):
    """collector run folder -> {mint: (creation slot, creator)}"""
    launch = {}
    try:
        with open(os.path.join(run, "launches.jsonl")) as f:
            for l in f:
                if not l.endswith("\n"):
                    break
                try:
                    x = json.loads(l)
                except Exception:
                    continue
                if x.get("err") is None and x["mint"] not in launch:
                    launch[x["mint"]] = (x["slot"], x.get("creator") or x.get("user"))
    except OSError:
        pass
    return launch


class Token:
    """trades of one token while it is young; lists are parallel and in block order"""
    __slots__ = ("s0", "creator", "S", "I", "B", "SOL", "TOK", "VS", "VT", "U", "bal", "pending", "done")

    def __init__(self, s0, creator):
        self.s0 = s0; self.creator = creator
        self.S = []; self.I = []; self.B = []; self.SOL = []; self.TOK = []; self.VS = []; self.VT = []; self.U = []
        self.bal = {}; self.pending = []; self.done = 0

    def add(self, s, i, isbuy, sol, tok, vs, vt, user):
        """append one trade; returns the candidate record (dict) when the trade is a candidate buy, else None"""
        k = len(self.S)
        held = self.bal.get(user, 0)
        self.bal[user] = held + (tok if isbuy else -tok)
        self.S.append(s); self.I.append(i); self.B.append(isbuy); self.SOL.append(sol); self.TOK.append(tok); self.VS.append(vs); self.VT.append(vt); self.U.append(user)
        age = s - self.s0
        if not isbuy or sol < MIN_BUY or age < AGE_MIN or age > AGE_MAX:
            return None
        k0 = k
        while k0 > 0 and self.S[k0 - 1] == s:
            k0 -= 1                                  # first trade of this slot
        ref = self.VS[k0 - 1] if k0 > 0 else 30e9    # curve at the start of the slot
        if ref < REF_MIN:
            return None
        b100 = 0; j = k0 - 1
        while j >= 0 and self.S[j] >= s - 100:
            if self.B[j]:
                b100 += self.SOL[j]
            j -= 1
        dt = s - self.S[k0 - 1] if k0 > 0 else 9999
        B = ref + RISE; price = B * B / K0           # lamports per raw token at level B
        rec = dict(k=k, s=s, i=i, user=user, sol=sol, ref=ref, age=age, buy100=b100, dt=dt, creator=int(user == self.creator),
                   held_before=held * price, held_after=(held + tok) * price)
        rec["trigger"] = bool(rec["creator"] == 0 and rec["held_before"] < T_SOL and rec["held_after"] >= T_SOL)
        rec["wide"] = bool(W_VS[0] <= ref <= W_VS[1] and b100 >= W_BUY100 and dt <= W_DT)
        return rec

    def state(self, slot):
        """token state at the START of `slot` (from the trades of earlier slots): what the arm rule reads. None before the first trade."""
        import bisect
        k0 = bisect.bisect_left(self.S, slot)
        if k0 == 0:
            return None
        b100 = 0; sb15 = 9999; j = k0 - 1
        while j >= 0:
            if self.B[j]:
                if self.S[j] >= slot - 100:
                    b100 += self.SOL[j]
                if self.SOL[j] >= 1.5e9 and sb15 == 9999:
                    sb15 = slot - self.S[j]
            if self.S[j] < slot - 100 and sb15 != 9999:
                break
            j -= 1
        return dict(age=slot - self.s0, curve=self.VS[k0 - 1], dt=slot - self.S[k0 - 1], buy100=b100, sb15=sb15)

    # ---- paper ----
    def kin(self, k, row):
        """index of the first trade that executes AFTER our buy for a trigger at trade index k and a landing row"""
        s = self.S[k]; n = len(self.S); j = k + 1
        if row >= 0:
            lim = self.I[k] + row
            while j < n and self.S[j] == s and self.I[j] <= lim:
                j += 1
        else:
            while j < n and (self.S[j] == s or (self.S[j] == s + 1 and self.I[j] <= 14)):
                j += 1
        return j

    def paper(self, k, row, size, hold, fol=1.0):
        """our buy of `size` lamports (fee inside) at landing `row` behind trade k, sold `hold` slots after the fill slot.
        -> (fillable, curve at our position, result lamports or None). Other wallets' later buys are scaled by `fol`."""
        s = self.S[k]; ref_k0 = k
        while ref_k0 > 0 and self.S[ref_k0 - 1] == s:
            ref_k0 -= 1
        ref = self.VS[ref_k0 - 1] if ref_k0 > 0 else 30e9
        B = ref + RISE; j = self.kin(k, row); vs = float(self.VS[j - 1]); vt = float(self.VT[j - 1])
        if vs < B or vs > B * CAP:
            return False, vs, None
        fs = s if row >= 0 else s + 1; xs = fs + hold; n = len(self.S)
        kk = vs * vt; net = size / (1.0 + FEE); nvs = vs + net; mine = vt - kk / nvs; vs = nvs; vt = kk / nvs
        while j < n and (self.S[j] < xs or (self.S[j] == xs and self.I[j] < SELL_IDX)):
            if self.B[j]:
                vs = vs + self.SOL[j] * fol; vt = kk / vs
            else:
                vt = vt + self.TOK[j]; vs = kk / vt
            j += 1
        return True, float(self.VS[self.kin(k, row) - 1]), (vs - kk / (vt + mine)) * (1.0 - FEE) - size

    def score(self, k):
        """the list score of a trigger buy: SOL result of 0.5 SOL at +15 sold 2 slots later; 0 when not fillable"""
        ok, _, p = self.paper(k, SCORE_ROW, SCORE_SIZE, SCORE_HOLD)
        return p / 1e9 if ok else 0.0


class Stream:
    """feed trades in block order; emits scored trigger events [(slot, wallet, score, mint, block idx)] once their 2-slot outcome is on the tape"""

    def __init__(self, launch):
        self.launch = launch; self.tok = {}; self.out = []; self.last = 0; self.ntrig = 0

    def trade(self, s, i, mint, user, isbuy, sol, tok, vs, vt):
        t = self.tok.get(mint)
        if t is None:
            ls = self.launch.get(mint)
            if ls is None:
                return
            t = self.tok[mint] = Token(ls[0], ls[1])
        if s - t.s0 > TRACK_AGE:
            return
        if s > self.last:
            self.last = s
        if t.pending and s > t.pending[0][0] + SCORE_HOLD:
            self._settle(t, mint, s)
        rec = t.add(s, i, isbuy, sol, tok, vs, vt, user)
        if rec is not None and rec["trigger"] and rec["wide"]:
            t.pending.append((s, rec["k"], user, i)); self.ntrig += 1

    def _settle(self, t, mint, now):
        keep = []
        for (s, k, user, i) in t.pending:
            if now > s + SCORE_HOLD:
                self.out.append((s, user, t.score(k), mint, i))
            else:
                keep.append((s, k, user, i))
        t.pending = keep

    def sweep(self, now, final=False):
        """settle what can be settled and forget tokens that are too old to trade"""
        dead = []
        for mint, t in self.tok.items():
            if t.pending and (final or now > t.pending[0][0] + SCORE_HOLD):
                self._settle(t, mint, now if not final else 1 << 62)
            if final or now - t.s0 > TRACK_AGE + 50:
                dead.append(mint)
        for m in dead:
            del self.tok[m]


def armed(st, arm):
    """arm rule of SPEC.md section 3 on a Token.state() dict; arm = dict(age_lo, age_hi, vs_lo, vs_hi, buy100, dt, sb15) in slots / lamports"""
    return bool(st is not None and arm["age_lo"] <= st["age"] <= arm["age_hi"] and arm["vs_lo"] <= st["curve"] <= arm["vs_hi"] and st["buy100"] >= arm["buy100"]
                and st["dt"] <= arm["dt"] and st["sb15"] <= arm["sb15"])
