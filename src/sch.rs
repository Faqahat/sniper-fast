// =====================================================================================================================
// dip69 SCH, the SCHEDULED-DUMPER arm (owner 8 Dec 2026 ~3:45 AM PKT: "build both log and live ready with hot switch"). Study and SPEC:
// ~/sniper-studies/sniper-newarm-1207/ (SPEC.md, FINDINGS.md section 4; the reference code src/xhold.py, src/evalsch.py, src/replay_oos.py).
// PURE (no I/O): the ledger file, the frozen rule, the schedule, the first-crossing book, the would-window's paper (the T2 shadow's
// Path via presend::PaperPath). The engine side (keys, gates, windows, records) is src/bin/snipe_engine/ps69_sch.rs; its tape replay
// src/bin/sch_replay.rs drives this file and the engine's own gate code the same way.
//   THE LEDGER    {wallet: [n, q25, q50, q75, never]} (sch_ledger.py: per wallet over every tape day, its FIRST crossings of 3% of the supply
//                 on a token, n = how many, q25 / q50 / q75 = numpy linear percentiles of the slots from the crossing to its first sell
//                 of >= 50% of its bag then, never = the share with no such sell); keys starting with "_" are not wallets ("_meta")
//   THE RULE      n >= n_min (2), q50 >= q50_min (2), q75 - q25 <= iqr_max (20), never < never_max (0.3)
//   THE SCHEDULE  a = cross + max(1, round(q25) - pre), e = cross + round(q75) + post (pre = post = 2; round = Python's: half to even)
// =====================================================================================================================
use crate::presend::PaperPath;
use crate::presend_live::Trade;
use crate::tx::Pk;
use rustc_hash::FxHashMap;
use std::collections::VecDeque;

/// 3% of the 1e15 raw supply: a crossing (the study's 3e7 whole tokens)
pub const CROSS_RAW: i64 = 30_000_000_000_000;
/// 1% of the supply (raw)
pub const PCT_RAW: f64 = 10_000_000_000_000.0;
/// one window per mint: a new would-arm within this many slots of the last kept one's first slot is dropped (replay_oos: W = 12)
pub const DEDUPE_SLOTS: u64 = 12;
/// the distinct-buyers count covers slots [a - BUYERS_SPAN, a - 1] (evalsch.arm_state: S >= a - 21)
pub const BUYERS_SPAN: u64 = 21;
/// the bot depth covers slots [a - 101, a - 1] (the engine's botdepth book: depth(a - 1, 100))
pub const BOTS_SLOTS: u64 = 100;
/// the window's QUIET stop N:M (the T2 window's 5:2): at the first slot >= the arm slot + N, fewer than M trades by others -> stop
pub const QUIET_N: u64 = 5;
pub const QUIET_M: u32 = 2;
/// the study's prep drops a "fake" token: a buy > 20 SOL while the curve before it was under 35 vSOL (lamports)
pub const FAKE_SOL: u64 = 20_000_000_000;
pub const FAKE_VSOL: u64 = 35_000_000_000;
/// the shadow's reference: the price 50 ms (block-position clock) before the crossing trade (presend's ref_ms)
pub const REF_MS: f64 = 50.0;

/// a ledger row
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row { pub n: u32, pub q25: f64, pub q50: f64, pub q75: f64, pub never: f64 }
impl Row {
    pub fn json(&self) -> serde_json::Value { serde_json::json!([self.n, self.q25, self.q50, self.q75, self.never]) }
}

/// the ledger file
#[derive(Clone, Debug, Default)]
pub struct Ledger { pub rows: FxHashMap<Pk, Row>, pub meta: serde_json::Value }

impl Ledger {
    /// parse + validate (Err: the file is refused; the engine keeps the old one). Every row [n >= 1, 0 <= q25 <= q50 <= q75, 0 <= never < 1]
    pub fn from_json(b: &[u8]) -> Result<Ledger, String> {
        let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
        let o = v.as_object().ok_or("not an object")?;
        let mut rows = FxHashMap::default();
        rows.reserve(o.len());
        let mut meta = serde_json::Value::Null;
        for (k, x) in o {
            if k.starts_with('_') { if k == "_meta" { meta = x.clone(); } continue; }
            let pk: Pk = bs58::decode(k).into_vec().ok().and_then(|v| <[u8; 32]>::try_from(v).ok()).ok_or_else(|| format!("\"{k}\": not a wallet"))?;
            let a = x.as_array().filter(|a| a.len() == 5).ok_or_else(|| format!("\"{k}\": not [n, q25, q50, q75, never]"))?;
            let f: Vec<f64> = a.iter().map(|y| y.as_f64().filter(|z| z.is_finite())).collect::<Option<Vec<f64>>>().ok_or_else(|| format!("\"{k}\": a value is not a number"))?;
            let r = Row { n: f[0] as u32, q25: f[1], q50: f[2], q75: f[3], never: f[4] };
            if f[0] < 1.0 || f[0].fract() != 0.0 || !(0.0 <= r.q25 && r.q25 <= r.q50 && r.q50 <= r.q75 && r.q75 <= 100_000.0) || !(0.0..1.0).contains(&r.never) {
                return Err(format!("\"{k}\": bad row {x}"));
            }
            rows.insert(pk, r);
        }
        if rows.is_empty() { return Err("no wallet in the file".into()); }
        Ok(Ledger { rows, meta })
    }
    pub fn get(&self, w: &Pk) -> Option<&Row> { self.rows.get(w) }
    pub fn len(&self) -> usize { self.rows.len() }
    pub fn is_empty(&self) -> bool { self.rows.is_empty() }
}

/// Python's round(): half to even (numpy float64 too)
pub fn rte(x: f64) -> i64 { x.round_ties_even() as i64 }

/// the frozen rule and the schedule's margins
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule { pub n_min: u32, pub q50_min: f64, pub iqr_max: f64, pub never_max: f64, pub pre: i64, pub post: i64 }
impl Default for Rule { fn default() -> Rule { Rule { n_min: 2, q50_min: 2.0, iqr_max: 20.0, never_max: 0.3, pre: 2, post: 2 } } }
impl Rule {
    pub fn pass(&self, r: &Row) -> bool { r.n >= self.n_min && r.q50 >= self.q50_min && (r.q75 - r.q25) <= self.iqr_max && r.never < self.never_max }
    /// the window [a, e] of a crossing in slot `cs` (None: empty)
    pub fn window(&self, cs: u64, r: &Row) -> Option<(u64, u64)> {
        let a = cs as i64 + (rte(r.q25) - self.pre).max(1);
        let e = cs as i64 + rte(r.q75) + self.post;
        (e > a && a > 0).then_some((a as u64, e as u64))
    }
}

/// the first-crossing book: per token the wallets that crossed 3% already (the study's `seen`: a wallet's FIRST crossing only)
#[derive(Debug, Default)]
pub struct Cross { m: FxHashMap<Pk, (Vec<Pk>, u64)> }
impl Cross {
    /// a buy took `user` from `before` to `after` raw tokens: true = its first crossing of 3% on this token
    pub fn buy(&mut self, mint: &Pk, user: &Pk, before: i64, after: i64, slot: u64) -> bool {
        if !(before < CROSS_RAW && after >= CROSS_RAW) { return false; }
        let e = self.m.entry(*mint).or_default();
        e.1 = e.1.max(slot);
        if e.0.contains(user) { return false; }
        e.0.push(*user);
        true
    }
    pub fn retain(&mut self, keep: impl Fn(&Pk, u64) -> bool) { self.m.retain(|k, v| keep(k, v.1)); }
    pub fn mints(&self) -> usize { self.m.len() }
}

/// a would-window's paper: the would-fill (the first trade after the arm at or under limit = (1 - drop) x the price REF_MS before it, the
/// T2 shadow's reference), the T2 shadow's path from there (two sizes: SCH's and the run's T2 size), TP / SL and the slot timer `c`
#[derive(Debug)]
pub struct Paper {
    pub drop: f64, pub sizes: [f64; 2], pub tp: f64, pub sl: f64, pub c: u64,
    /// (block-position clock ms, price) of the trades since the arm (newest last); the arm's price first
    ring: VecDeque<(f64, f64)>,
    pub fill: Option<Fill>,
    paths: [Option<PaperPath>; 2],
    pub exits: [Option<crate::presend::PaperExit>; 2],
    /// paths that could not open (untradeable)
    pub untradeable: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Fill { pub s: u64, pub i: u32, pub j: i32, pub p: f64, pub refp: f64, pub lim: f64, pub seller: Pk, pub buy: bool, pub sol: u64, pub tok: u64, pub vsol: u64, pub vtok: u64, pub sig: [u8; 64] }
impl Fill {
    pub fn json(&self, w: &Pk) -> serde_json::Value {
        serde_json::json!({"slot": self.s, "idx": self.i, "j": self.j, "p": self.p, "ref": self.refp, "lim": self.lim, "drop_pct": (1.0 - self.p / self.refp.max(1e-30)) * 100.0,
            "trader": bs58::encode(self.seller).into_string(), "by_w": self.seller == *w, "buy": self.buy, "sol": self.sol, "tok": self.tok, "vsol": self.vsol,
            "sig": bs58::encode(self.sig).into_string()})
    }
}

impl Paper {
    pub fn new(arm_a: f64, arm_p: f64, drop: f64, sizes: [f64; 2], tp: f64, sl: f64, c: u64) -> Paper {
        let mut ring = VecDeque::new();
        ring.push_back((arm_a, arm_p));
        Paper { drop, sizes, tp, sl, c: c.max(1), ring, fill: None, paths: [None, None], exits: [None, None], untradeable: false }
    }
    /// the reference a try signed REF_MS before `a` would have used
    fn refp(&self, a: f64) -> f64 {
        let lim = a - REF_MS;
        self.ring.iter().rev().find(|x| x.0 <= lim).or(self.ring.front()).map_or(0.0, |x| x.1)
    }
    /// one trade of the token (not ours); `open` = the would-window still takes a fill. -> true when this trade is the would-fill
    pub fn trade(&mut self, t: &Trade, open: bool) -> bool {
        let a = t.a();
        let mut filled = false;
        if self.fill.is_none() && open {
            let refp = self.refp(a);
            let lim = refp * (1.0 - self.drop);
            if refp > 0.0 && t.p() <= lim {
                self.fill = Some(Fill { s: t.s, i: t.i, j: t.j, p: t.p(), refp, lim, seller: t.user, buy: t.buy, sol: t.sol, tok: t.tok, vsol: t.vsol, vtok: t.vtok, sig: t.sig });
                for k in 0..2 { self.paths[k] = PaperPath::new(t.s, t.i, t.vsol, t.vtok, t.fr(), a, self.sizes[k], self.tp, self.sl); }
                if self.paths[0].is_none() { self.untradeable = true; }
                filled = true;
            }
        } else if self.fill.is_some() {
            for p in self.paths.iter_mut().flatten() { p.feed(t.s, t.i, t.buy, t.sol, t.tok, t.fr(), t.sig); }
        }
        self.ring.push_back((a, t.p()));
        while self.ring.len() > 256 { self.ring.pop_front(); }
        filled
    }
    /// the exits once final (`h`: every trade before this block-position clock is known); true when the paper is complete
    pub fn settle(&mut self, h: f64) -> bool {
        if self.fill.is_none() { return true; }
        for k in 0..2 {
            if self.exits[k].is_none() { if let Some(p) = &self.paths[k] { self.exits[k] = p.exit(self.c, h); } }
        }
        self.untradeable || (0..2).all(|k| self.exits[k].is_some() || self.paths[k].is_none())
    }
    /// gross (SOL) at size k (None: no fill / not settled)
    pub fn gross(&self, k: usize) -> Option<f64> { self.exits[k].as_ref().map(|e| e.val) }
}

/// the T2 shadow's cost formula (presend.rs: the exit's "net_cheap" and the status line's net): a fill pays the tip + 2 cheap tx, every
/// failed try one cheap tx; tries = k per armed slot from the first slot to the fill's slot (or the window's last active slot)
pub fn paper_net(gross: Option<f64>, k: u64, slots: u64) -> (f64, f64) {
    let filled = gross.is_some() as u64;
    let failed = (k * slots).saturating_sub(filled) as f64;
    let bill = filled as f64 * (crate::presend::TIP + 2.0 * crate::presend::FEE_CHEAP) + failed * crate::presend::FEE_CHEAP;
    (gross.unwrap_or(0.0) - bill, bill)
}
