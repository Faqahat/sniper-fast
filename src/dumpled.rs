// =====================================================================================================================
// dip90: THE 7-DAY DUMP LEDGER (pure: no clock, no I/O but the file's bytes). BOUNCER's ledger (src/bouncer.rs; engine glue
// src/bin/snipe_engine/ps90_bn1.rs), built to be read by SEER too. Research: ARMHUNT round 1, arm "DL"
// (~/sniper-studies/sniper-armhunt-1222/out/FROZEN_RULES.json, src/scan1.py, ledger2.py, ledger3.py, scan3.py).
//
//   EVENT     one sell TX (all the pump trade events of one transaction on one token: reserves before its first event -> after its
//             last) that drops the token's price >= 12% and moves tokens INTO the curve, on a token followed from its create whose
//             reserve chain is unbroken. It belongs to the USER of the tx's last event (the seller).
//   RESOLVED  when the slot clock reaches dump slot + 2 (a lookup at slot q counts the events with dump slot <= q - 2).
//   BOUNCED   reserve (vsol) after the token's last tx at slot <= dump slot + 1, over the reserve right after the dump tx, minus 1,
//             >= 0.02. Computed AS THE RESEARCH DID: the ratio in f64, the difference stored as f32, compared with 0.02 as f32
//             (it differs from a plain ">= 1.02 x" only within ~1e-8 of the line).
//   KEEP      per wallet the events of the last 2,820,000 slots (7 days); a lookup at slot q counts [q - 2,820,000, q - 2].
//   STATUS    of a wallet at slot q = (n, bounced / n) as the research stored it: n as f32, the share (f64 division) as f32.
//             GOOD = n >= 3 and share >= 0.65, the f32 share compared as f64: A SHARE OF EXACTLY 0.65 (13 / 20, 26 / 40) IS NOT GOOD
//             (0.65 as f32 = 0.64999998), exactly as in the research's tables that the frozen numbers were measured on.
//   Besides the bounce each event keeps what SEER's ledgers need (glued, seat-26, one-shot, the hold); BOUNCER reads only bit O0.
//
// THE FILE (design section 2; `to_json` / `from_json`):
//   {"v":1,"kind":"bn1_ledger","t":<ns>,"slot":<newest slot>,"rule":{"drop":12.0,"bounce":1.02,"resolve_slots":2,
//    "look_back_slots":2820000,"n_min":3,"good":0.65},"w":{"<wallet b58>":[[slot,0|1],...oldest first]}}
//   A file whose rule differs from these values is refused.
// BOUNDS: MAX_WALLETS wallets (a new wallet past it is not taken: counted), MAX_EV events per wallet (the oldest goes: counted).
// The design planned 256 per wallet; the test week has 21-22 wallets above 256 events in 7 days (the largest 1,645-1,881), so a cap
// of 256 would change the status of the busiest dumpers: the cap is 8,192.
// =====================================================================================================================
use crate::tx::Pk;
use rustc_hash::FxHashMap;
use std::collections::VecDeque;

/// the event's price drop (a fraction; compared as f32, the research's stored column)
pub const DROP: f64 = 0.12;
/// bounced: the f32 bounce >= this as f32
pub const BOUNCE: f64 = 0.02;
/// resolved at dump slot + this
pub const RESOLVE: u64 = 2;
/// 7 days of slots
pub const LOOK_BACK: u64 = 2_820_000;
pub const N_MIN: u32 = 3;
pub const GOOD: f64 = 0.65;
pub const MAX_WALLETS: usize = 200_000;
pub const MAX_EV: usize = 8_192;
/// events older than this many slots before the newest leave the memory (a little more than the look-back: SEER's day tables)
pub const KEEP: u64 = 3_300_000;
/// seat-26: our buy's place behind the dump (block indexes)
pub const SEAT: u32 = 26;

/// outcome bits of a resolved event
pub const O0: u8 = 1;      // bounced
pub const GLUED: u8 = 2;   // another tx of the token at the dump's block index + 1
pub const F3: u8 = 4;      // fillable: 26 indexes behind the dump the price is still <= 0.88 x the pre-dump price
pub const O3: u8 = 8;      // seat-26: fillable and the reserve at the end of slot + 1 >= 1.02 x the seat's
pub const ONE: u8 = 16;    // one-shot: the tx sold >= 90% of the seller's bag

/// one resolved event of a wallet
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ev { pub slot: u64, pub fl: u8, pub b32: f32, pub hold: i32 }

/// a dump as its tx gives it
#[derive(Clone, Copy, Debug)]
pub struct Dump {
    pub mint: Pk, pub seller: Pk, pub slot: u64, pub idx: u32,
    /// reserves after the dump tx's last event
    pub va: u64, pub ta: u64,
    /// the price before the dump tx
    pub pb: f64,
    /// the seller's balance before the tx and the tx's net token flow, % of supply as f32 (the research's columns)
    pub bal32: f32, pub sold32: f32,
    /// slots since the seller's last BUY of this token before the tx (-1: it never bought it)
    pub hold: i32,
}

/// an event waiting for slot + 2
#[derive(Clone, Copy, Debug)]
pub struct Pend { pub d: Dump, pub vend: u64, pub glued: bool, pub v26: u64, pub t26: u64 }

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats { pub events: u64, pub resolved: u64, pub bounced: u64, pub ovf_wallets: u64, pub ovf_events: u64, pub dropped_pending: u64, pub pruned: u64 }

/// a wallet's status as the research stored it at a buy: (n as f32, share as f32)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Status { pub n: f32, pub sh: f32 }
impl Status {
    /// good (the research's good_B): n >= 3 and share >= 0.65 (the f32 share as f64)
    #[inline]
    pub fn good(&self) -> bool { self.n >= N_MIN as f32 && (self.sh as f64) >= GOOD }
    /// the exact counts back (n, bounced): for the records
    pub fn counts(&self) -> (u32, u32) { (self.n as u32, (self.sh as f64 * self.n as f64).round() as u32) }
}

#[derive(Debug, Default)]
pub struct Ledger {
    w: FxHashMap<Pk, Vec<Ev>>,
    pub pend: VecDeque<Pend>,
    /// the newest dump slot seen
    pub newest: u64,
    pub st: Stats,
    /// the offline tools: every resolved event with its dump (None: not kept; the engine never keeps it)
    pub log: Option<Vec<(Pend, u8, f32)>>,
}

/// the outcome bits and the f32 bounce of a pending event (pure: the research's arithmetic, section 5.1 of the SEER spec)
pub fn outcome(p: &Pend) -> (u8, f32) {
    let d = &p.d;
    let b32 = (p.vend as f64 / (d.va.max(1)) as f64 - 1.0) as f32;
    let mut fl = 0u8;
    let o0 = b32 >= BOUNCE as f32;
    if o0 { fl |= O0; }
    if p.glued { fl |= GLUED; }
    let r26 = if p.t26 > 0 && d.pb > 0.0 { (p.v26 as f64 / p.t26 as f64) / d.pb } else { f64::INFINITY };
    let f3 = r26 <= 0.88 + 1e-9;
    if f3 { fl |= F3; }
    if f3 && (p.vend as f64) >= 1.02 * p.v26 as f64 { fl |= O3; }
    if d.sold32 >= 0.9f32 * d.bal32 && d.bal32 > 0.0 { fl |= ONE; }
    (fl, b32)
}

impl Ledger {
    pub fn wallets(&self) -> usize { self.w.len() }
    pub fn events(&self) -> usize { self.w.values().map(|v| v.len()).sum() }
    /// the wallets that are good at slot `q` (the status line; a walk over the whole ledger: not for the hot path)
    pub fn n_good(&self, q: u64) -> usize { self.w.keys().filter(|k| self.status(k, q).good()).count() }

    /// A NEW EVENT (pending until slot + 2)
    pub fn dump(&mut self, d: Dump) {
        self.st.events += 1;
        self.newest = self.newest.max(d.slot);
        self.pend.push_back(Pend { d, vend: d.va, glued: false, v26: d.va, t26: d.ta });
    }
    /// A LATER TX OF `mint` at (slot, idx) left the reserves (va, ta): the pending events of the token take it (the reserve at the end
    /// of slot + 1; the glued tx; the seat 26 indexes behind the dump). Call it for every tx of a token AFTER a dump of this tx was
    /// registered with `skip_last` = true (the tx's own dump is not its own "later tx").
    pub fn tx_after(&mut self, mint: &Pk, slot: u64, idx: u32, va: u64, ta: u64, skip_last: bool) {
        let n = self.pend.len();
        for (i, p) in self.pend.iter_mut().enumerate() {
            if skip_last && i + 1 == n { break; }
            if p.d.mint != *mint { continue; }
            if slot == p.d.slot && idx <= p.d.idx { continue; }   // not later (arrival order is not always block order)
            if slot <= p.d.slot + 1 && slot >= p.d.slot { p.vend = va; }
            if slot == p.d.slot {
                if idx == p.d.idx + 1 { p.glued = true; }
                if idx <= p.d.idx + SEAT { p.v26 = va; p.t26 = ta; }
            }
        }
    }
    /// the token left the feed (not followed any more): its pending events go (counted)
    pub fn drop_mint(&mut self, mint: &Pk) {
        let n0 = self.pend.len();
        self.pend.retain(|p| p.d.mint != *mint);
        self.st.dropped_pending += (n0 - self.pend.len()) as u64;
    }
    /// THE CLOCK reached `clock`: the pending events with dump slot + 2 <= clock are resolved into their seller's history
    pub fn advance(&mut self, clock: u64) {
        while self.pend.front().is_some_and(|p| p.d.slot + RESOLVE <= clock) {
            let p = self.pend.pop_front().unwrap();
            let (fl, b32) = outcome(&p);
            if let Some(l) = self.log.as_mut() { l.push((p, fl, b32)); }
            self.push(p.d.seller, Ev { slot: p.d.slot, fl, b32, hold: p.d.hold });
        }
        // an event behind a not-yet-due one (arrival order): resolved when its own slot is due
        if self.pend.iter().any(|p| p.d.slot + RESOLVE <= clock) {
            let mut keep = VecDeque::with_capacity(self.pend.len());
            let all: Vec<Pend> = self.pend.drain(..).collect();
            for p in all {
                if p.d.slot + RESOLVE <= clock { let (fl, b32) = outcome(&p); if let Some(l) = self.log.as_mut() { l.push((p, fl, b32)); } self.push(p.d.seller, Ev { slot: p.d.slot, fl, b32, hold: p.d.hold }); } else { keep.push_back(p); }
            }
            self.pend = keep;
        }
    }
    /// a resolved event into its wallet's history (kept sorted by slot; bounded)
    pub fn push(&mut self, w: Pk, e: Ev) {
        self.newest = self.newest.max(e.slot);
        if !self.w.contains_key(&w) && self.w.len() >= MAX_WALLETS { self.st.ovf_wallets += 1; return; }
        let v = self.w.entry(w).or_default();
        match v.last() { Some(l) if l.slot > e.slot => { let i = v.partition_point(|x| x.slot <= e.slot); v.insert(i, e); } _ => v.push(e) }
        if v.len() > MAX_EV { v.remove(0); self.st.ovf_events += 1; }
        self.st.resolved += 1;
        if e.fl & O0 != 0 { self.st.bounced += 1; }
    }
    /// the wallet's events with dump slot in [q - LOOK_BACK, q - 2]
    #[inline]
    pub fn range(&self, w: &Pk, q: u64) -> &[Ev] {
        let Some(v) = self.w.get(w) else { return &[] };
        if q < RESOLVE { return &[]; }
        let (lo, hi) = (q.saturating_sub(LOOK_BACK), q - RESOLVE);
        let a = v.partition_point(|x| x.slot < lo);
        let b = v.partition_point(|x| x.slot <= hi);
        if a >= b { &[] } else { &v[a..b] }
    }
    /// (n, events with every bit of `mask` set) among the wallet's events of `need` (0 = all) in the look-back of slot `q`
    #[inline]
    pub fn look(&self, w: &Pk, q: u64, need: u8, mask: u8) -> (u32, u32) {
        let r = self.range(w, q);
        let (mut n, mut g) = (0u32, 0u32);
        for e in r { if e.fl & need == need { n += 1; if e.fl & mask == mask { g += 1; } } }
        (n, g)
    }
    /// BOUNCER's lookup: (n, bounced) at slot `q`
    #[inline]
    pub fn look0(&self, w: &Pk, q: u64) -> (u32, u32) { self.look(w, q, 0, O0) }
    /// the status as the research stored it at a buy in slot `q`
    #[inline]
    pub fn status(&self, w: &Pk, q: u64) -> Status {
        let (n, b) = self.look0(w, q);
        Status { n: n as f32, sh: if n > 0 { (b as f64 / n as f64) as f32 } else { 0.0 } }
    }
    /// events older than KEEP before `clock` leave; empty wallets leave
    pub fn prune(&mut self, clock: u64) {
        let lo = clock.saturating_sub(KEEP);
        let mut gone = 0u64;
        self.w.retain(|_, v| { let a = v.partition_point(|x| x.slot < lo); if a > 0 { gone += a as u64; v.drain(..a); } !v.is_empty() });
        self.st.pruned += gone;
    }
    /// every wallet's events (the seed tool, the tests)
    pub fn iter(&self) -> impl Iterator<Item = (&Pk, &Vec<Ev>)> { self.w.iter() }
    pub fn get(&self, w: &Pk) -> Option<&Vec<Ev>> { self.w.get(w) }

    /// the rule object of the file
    pub fn rule_json() -> serde_json::Value {
        serde_json::json!({"drop": DROP * 100.0, "bounce": 1.0 + BOUNCE, "resolve_slots": RESOLVE, "look_back_slots": LOOK_BACK, "n_min": N_MIN, "good": GOOD})
    }
    /// THE FILE's bytes (the wallets in base58 order, each wallet's events oldest first; only the events inside the look-back of the
    /// newest slot). Pending (unresolved) events are not in it.
    pub fn to_json(&self, t_ns: u64) -> String {
        let lo = self.newest.saturating_sub(LOOK_BACK);
        let mut ws: Vec<(String, &Vec<Ev>)> = self.w.iter().filter(|(_, v)| v.iter().any(|e| e.slot >= lo)).map(|(k, v)| (bs58::encode(k).into_string(), v)).collect();
        ws.sort_by(|a, b| a.0.cmp(&b.0));
        let mut s = String::with_capacity(64 + ws.len() * 80);
        s.push_str(&format!("{{\"v\":1,\"kind\":\"bn1_ledger\",\"t\":{t_ns},\"slot\":{},\"rule\":{},\"w\":{{", self.newest, Self::rule_json()));
        let mut first = true;
        for (k, v) in ws {
            if !first { s.push(','); }
            first = false;
            s.push('"'); s.push_str(&k); s.push_str("\":[");
            let mut f2 = true;
            for e in v.iter().filter(|e| e.slot >= lo) {
                if !f2 { s.push(','); }
                f2 = false;
                s.push_str(&format!("[{},{}]", e.slot, (e.fl & O0 != 0) as u8));
            }
            s.push(']');
        }
        s.push_str("}}");
        s
    }
    /// a ledger from THE FILE's bytes. Err: not this format / another rule / a bad wallet or event (nothing is taken)
    pub fn from_json(b: &[u8]) -> Result<Ledger, String> {
        let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
        if v["v"].as_u64() != Some(1) || v["kind"].as_str() != Some("bn1_ledger") { return Err("not a bn1_ledger v1 file".into()); }
        let want = Self::rule_json();
        let r = &v["rule"];
        for k in ["drop", "bounce", "good"] {
            let (a, b) = (r[k].as_f64(), want[k].as_f64());
            if a.is_none() || (a.unwrap() - b.unwrap()).abs() > 1e-9 { return Err(format!("rule.{k} is {} (this engine: {})", r[k], want[k])); }
        }
        for k in ["resolve_slots", "look_back_slots", "n_min"] { if r[k].as_u64() != want[k].as_u64() { return Err(format!("rule.{k} is {} (this engine: {})", r[k], want[k])); } }
        let w = v["w"].as_object().ok_or("no \"w\" object")?;
        let mut l = Ledger::default();
        for (k, evs) in w {
            let pk: Pk = bs58::decode(k).into_vec().ok().and_then(|x| x.try_into().ok()).ok_or_else(|| format!("bad wallet {k}"))?;
            let a = evs.as_array().ok_or_else(|| format!("wallet {k}: not a list"))?;
            let mut out: Vec<Ev> = Vec::with_capacity(a.len());
            for e in a {
                let (s, b) = (e[0].as_u64(), e[1].as_u64());
                let (Some(s), Some(b)) = (s, b) else { return Err(format!("wallet {k}: bad event {e}")) };
                if b > 1 { return Err(format!("wallet {k}: bad event {e}")); }
                out.push(Ev { slot: s, fl: if b == 1 { O0 } else { 0 }, b32: if b == 1 { BOUNCE as f32 } else { 0.0 }, hold: -1 });
            }
            out.sort_by_key(|e| e.slot);
            if out.len() > MAX_EV { l.st.ovf_events += (out.len() - MAX_EV) as u64; out.drain(..out.len() - MAX_EV); }
            if l.w.len() >= MAX_WALLETS { l.st.ovf_wallets += 1; continue; }
            l.newest = l.newest.max(out.last().map_or(0, |e| e.slot));
            l.st.resolved += out.len() as u64;
            l.st.bounced += out.iter().filter(|e| e.fl & O0 != 0).count() as u64;
            if !out.is_empty() { l.w.insert(pk, out); }
        }
        l.newest = l.newest.max(v["slot"].as_u64().unwrap_or(0));
        Ok(l)
    }
    /// another ledger's resolved events into this one (the preload into a running ledger: an event already here, same wallet and
    /// slot, is not doubled)
    pub fn merge(&mut self, o: &Ledger) -> usize {
        let mut n = 0;
        for (k, v) in o.w.iter() {
            for e in v {
                if self.w.get(k).is_some_and(|x| x.iter().any(|y| y.slot == e.slot)) { continue; }
                let r0 = self.st.resolved;
                self.push(*k, *e);
                if self.st.resolved > r0 { n += 1; }
            }
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pk(b: u8) -> Pk { [b; 32] }
    fn dump(l: &mut Ledger, mint: u8, seller: u8, slot: u64, idx: u32, va: u64) {
        l.dump(Dump { mint: pk(mint), seller: pk(seller), slot, idx, va, ta: 1_000_000, pb: 1.0, bal32: 5.0, sold32: 5.0, hold: 3 });
    }

    /// an event is counted from slot + 2; the reserve at the END of slot + 1 decides; a token with no trade in slot + 1 keeps the
    /// reserve after its last trade at or before it
    #[test]
    fn bn1_ledger_resolution_and_bounce() {
        let mut l = Ledger::default();
        // bounced: +2% by the end of slot 101
        dump(&mut l, 1, 9, 100, 5, 1_000_000);
        l.tx_after(&pk(1), 100, 6, 1_010_000, 1, false);
        l.tx_after(&pk(1), 101, 0, 1_020_000, 1, false);
        l.tx_after(&pk(1), 102, 0, 900_000, 1, false);             // slot + 2: too late to matter
        // not bounced: no trade at all after it (the reserve stays the dump's)
        dump(&mut l, 2, 9, 100, 7, 1_000_000);
        // not bounced: up in the dump slot, back down in slot + 1
        dump(&mut l, 3, 9, 100, 9, 1_000_000);
        l.tx_after(&pk(3), 100, 10, 1_100_000, 1, false);
        l.tx_after(&pk(3), 101, 3, 1_019_000, 1, false);
        l.advance(101);
        assert_eq!(l.look0(&pk(9), 101), (0, 0), "nothing is resolved before slot + 2");
        assert_eq!(l.pend.len(), 3);
        l.advance(102);
        assert_eq!(l.pend.len(), 0);
        assert_eq!(l.look0(&pk(9), 102), (3, 1));
        assert_eq!(l.look0(&pk(9), 101), (0, 0), "a lookup at slot q counts dump slots <= q - 2 only");
        // the first event carries the glued bit (a tx at its index + 1) and its seat is the tx inside 26 indexes
        let e = l.get(&pk(9)).unwrap();
        assert_eq!(e.iter().map(|x| x.fl & (O0 | GLUED)).collect::<Vec<_>>(), vec![O0 | GLUED, 0, GLUED]);
    }

    /// the 7-day edge: an event at exactly q - 2,820,000 counts, one slot older does not
    #[test]
    fn bn1_ledger_seven_day_edge() {
        let mut l = Ledger::default();
        for (s, b) in [(1_000u64, true), (1_001, true), (2_000, false)] { l.push(pk(7), Ev { slot: s, fl: if b { O0 } else { 0 }, b32: 0.0, hold: -1 }); }
        assert_eq!(l.look0(&pk(7), 1_000 + LOOK_BACK), (3, 2));
        assert_eq!(l.look0(&pk(7), 1_001 + LOOK_BACK), (2, 1));
        assert_eq!(l.look0(&pk(7), 2_001 + LOOK_BACK), (0, 0));
        assert_eq!(l.look0(&pk(7), 2_001), (2, 2), "the newest is not resolved for a lookup one slot after it");
        assert_eq!(l.look0(&pk(7), 2_002), (3, 2));
        l.prune(2_000 + KEEP + 1);
        assert_eq!(l.wallets(), 0);
    }

    /// good = n >= 3 and share >= 0.65 with the share stored as f32: exactly 65% is not good
    #[test]
    fn bn1_ledger_good_rule() {
        let st = |n: u32, b: u32| Status { n: n as f32, sh: (b as f64 / n as f64) as f32 };
        assert!(!st(2, 2).good(), "n < 3");
        assert!(st(3, 2).good(), "2 / 3 = 0.667");
        assert!(!st(3, 1).good());
        assert!(st(100, 66).good());
        assert!(!st(100, 64).good());
        assert!(!st(20, 13).good(), "13 / 20 = 0.65 exactly: stored as f32 it is 0.64999998 (the research's tables)");
        assert!(!st(100, 65).good());
        assert!(st(23, 15).good(), "15 / 23 = 0.652");
        assert_eq!(st(79, 55).counts(), (79, 55));
    }

    /// the bounce as the research computed it: f32((vend / va) - 1) >= 0.02f32
    #[test]
    fn bn1_ledger_bounce_f32() {
        let p = |va: u64, vend: u64| Pend { d: Dump { mint: pk(1), seller: pk(2), slot: 1, idx: 0, va, ta: 1, pb: 1.0, bal32: 0.0, sold32: 0.0, hold: -1 }, vend, glued: false, v26: va, t26: 1 };
        assert_eq!(outcome(&p(30_000_000_000, 30_600_000_000)).0 & O0, O0, "exactly +2%");
        assert_eq!(outcome(&p(30_000_000_000, 30_599_000_000)).0 & O0, 0);
        assert_eq!(outcome(&p(30_000_000_000, 33_000_000_000)).0 & O0, O0);
        assert_eq!(outcome(&p(30_000_000_000, 29_000_000_000)).0 & O0, 0);
    }

    #[test]
    fn bn1_ledger_file_round_trip_and_refusals() {
        let mut l = Ledger::default();
        for s in [10u64, 20, 30] { l.push(pk(1), Ev { slot: s, fl: O0, b32: 0.03, hold: 2 }); }
        l.push(pk(2), Ev { slot: 25, fl: 0, b32: -0.1, hold: -1 });
        let j = l.to_json(123);
        let v: serde_json::Value = serde_json::from_str(&j).unwrap();
        assert_eq!((v["v"].as_u64(), v["kind"].as_str(), v["t"].as_u64(), v["slot"].as_u64()), (Some(1), Some("bn1_ledger"), Some(123), Some(30)));
        assert_eq!(v["rule"], serde_json::json!({"drop": 12.0, "bounce": 1.02, "resolve_slots": 2, "look_back_slots": 2820000, "n_min": 3, "good": 0.65}));
        let m = Ledger::from_json(j.as_bytes()).unwrap();
        assert_eq!((m.wallets(), m.events(), m.newest), (2, 4, 30));
        assert_eq!(m.look0(&pk(1), 100), (3, 3));
        assert_eq!(m.look0(&pk(2), 100), (1, 0));
        assert_eq!(m.to_json(123), j, "the same bytes back");
        // another rule, another kind, a bad event: refused
        for (a, b) in [("\"drop\":12.0", "\"drop\":10.0"), ("\"look_back_slots\":2820000", "\"look_back_slots\":100"), ("bn1_ledger", "sch_ledger"), ("[10,1]", "[10,2]"), ("\"good\":0.65", "\"good\":0.5")] {
            assert!(Ledger::from_json(j.replace(a, b).as_bytes()).is_err(), "{b} must be refused");
        }
        assert!(Ledger::from_json(b"{").is_err());
        assert!(Ledger::from_json(b"[]").is_err());
        // a merge does not double an event
        let mut n = Ledger::default();
        n.push(pk(1), Ev { slot: 20, fl: O0, b32: 0.0, hold: -1 });
        assert_eq!(n.merge(&m), 3);
        assert_eq!(n.look0(&pk(1), 100), (3, 3));
    }

    #[test]
    fn bn1_ledger_bounds() {
        let mut l = Ledger::default();
        for s in 0..(MAX_EV as u64 + 5) { l.push(pk(1), Ev { slot: s, fl: 0, b32: 0.0, hold: -1 }); }
        assert_eq!((l.get(&pk(1)).unwrap().len(), l.st.ovf_events), (MAX_EV, 5));
        assert_eq!(l.get(&pk(1)).unwrap()[0].slot, 5, "the oldest go");
        // out-of-order events stay sorted
        let mut m = Ledger::default();
        for s in [5u64, 3, 9, 4] { m.push(pk(1), Ev { slot: s, fl: 0, b32: 0.0, hold: -1 }); }
        assert_eq!(m.get(&pk(1)).unwrap().iter().map(|e| e.slot).collect::<Vec<_>>(), vec![3, 4, 5, 9]);
        // an event behind a later one in the queue is resolved when its own slot is due
        let mut q = Ledger::default();
        dump(&mut q, 1, 1, 50, 0, 100);
        dump(&mut q, 2, 1, 40, 0, 100);
        q.advance(43);
        assert_eq!((q.pend.len(), q.look0(&pk(1), 43)), (1, (1, 0)));
        q.drop_mint(&pk(1));
        assert_eq!((q.pend.len(), q.st.dropped_pending), (0, 1));
    }
}
