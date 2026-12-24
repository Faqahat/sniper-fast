// =====================================================================================================================
// dip91: THE RECORD TAP, THE PURE CORE (no clock, no I/O, no feed type). "Trade only where a rival with a good recent record is
// trying." Engine glue: src/bin/snipe_engine/ps91_rec.rs (keys, verdicts, records) and src/feeds (rec_tap_check / rec_tap_note: the
// feed thread's side); offline tool: src/bin/rec_replay.rs. All of them run THIS code.
// Research (frozen 24 Dec 2026): ~/sniper-studies/sniper-program-1224/keepskip, out/SPEC_FROZEN_A/B/C.md; the numbers its thresholds
// were measured on are rivald.py's d1 / d2 / d5 over the extractor sniper-tryfollow-1223/src/gx.cpp. THIS FILE IS THAT DEFINITION:
//
// A RIVAL'S TRY (`counted`), from the tx's result and its "Program log: Instruction: <name>" lines (the first 16, as the tape keeps):
//   no named instruction at all   a successful tx = a DO-NOTHING try (Noop); a failed one = it failed before any pump instruction (Early)
//   a named instruction           a FAILED tx with an instruction whose name starts with "Buy" = a failed pump buy (Buy); any other
//                                 (a success that did something, a failed sell) is not a try
//   Any number of signers, any error, any programs: the shape does not matter (unlike dip90's gate tap), only the PAYER's record does.
// THE TOKEN: the tx names it (an account key, or the mint of one of its token balances); a tx naming more than MAX_MINTS (2) tokens is
//   not counted, one naming 2 counts on both.
// THE LIST: wallet -> record q > 0 (`parse_list`: make_list.py's daily JSON). Only listed payers count; our own wallets never do.
// REC(token, slots a..b) = the sum over the slots of the sum of q over the DISTINCT listed wallets with a try on the token IN THAT SLOT.
//   A wallet that tries in 3 of the slots counts 3 times: rivald.py adds one row per (slot, token, wallet). (DESIGN.md's sentence says
//   "the DISTINCT wallets in slots a..b"; the thresholds were measured on the per-slot sum, so that is what is built. `Tok::distinct`
//   gives the other reading, for the offline comparison only.)
// LATE TRIES: a try is put into ITS slot's cell whenever it arrives (inside the ring), so a read is always "what is known now".
// =====================================================================================================================
use crate::tx::Pk;
use rustc_hash::FxHashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// slots covered per token (REC reads at most 6 slots back; a late try is still placed)
pub const RING: usize = 16;
/// the tape's rule: a tx naming more tracked tokens than this is not counted
pub const MAX_MINTS: usize = 2;
/// instruction names looked at (the tape's line keeps 16)
pub const MAX_NAMES: usize = 16;
pub const MAX_TOKENS: usize = 50_000;
/// a listed record that make_list.py's rounding (7 decimals) turned into 0.0 is still a listed rival (q > 0 before the rounding)
pub const Q_MIN: f64 = 1e-8;
/// a token whose newest listed try is older than this many slots leaves the book
pub const KEEP_SLOTS: u64 = 600;

/// a wallet's / a token's 8-byte head (as the research keys them)
#[inline]
pub fn head(p: &Pk) -> u64 { u64::from_le_bytes(p[..8].try_into().unwrap()) }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind { /// a successful tx in which no pump instruction ran
    Noop, /// a failed tx in which no named instruction ran
    Early, /// a failed pump buy
    Buy }
impl Kind { pub fn name(self) -> &'static str { match self { Kind::Noop => "noop", Kind::Early => "early", Kind::Buy => "buy" } } }

/// is this tx a rival's try? `names`: its instruction-log names in order
#[inline]
pub fn counted<'a>(ok: bool, names: impl Iterator<Item = &'a str>) -> Option<Kind> {
    let mut any = false;
    for n in names.take(MAX_NAMES) {
        if ok { return None; }
        any = true;
        if n.starts_with("Buy") { return Some(Kind::Buy); }
    }
    if any { return None; }
    Some(if ok { Kind::Noop } else { Kind::Early })
}
/// the instruction names of a tx's log lines, as the collector takes them
#[inline]
pub fn names(logs: &[String]) -> impl Iterator<Item = &str> { logs.iter().filter_map(|l| l.strip_prefix("Program log: Instruction: ")) }

// ---- the list ---------------------------------------------------------------------------------------------------------------------

/// the daily list: wallet head -> record
#[derive(Clone, Debug, Default, PartialEq)]
pub struct List { pub m: FxHashMap<u64, f64>, /// when make_list.py made it (unix seconds)
    pub made: u64, /// the last slot its records cover
    pub to_slot: u64 }
/// make_list.py's JSON {"made", "to_slot", "back_slots", "rule", "wallets": [{"w": full key, "q": record, "n": tries}]}. Err: the file is
/// refused as a whole (the list in force stays)
pub fn parse_list(b: &[u8]) -> Result<List, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let (Some(made), Some(to_slot)) = (v["made"].as_u64(), v["to_slot"].as_u64()) else { return Err("no \"made\" / \"to_slot\"".into()) };
    let Some(ws) = v["wallets"].as_array() else { return Err("no \"wallets\"".into()) };
    if ws.is_empty() { return Err("no wallet on the list".into()); }
    let mut m = FxHashMap::default();
    for x in ws {
        let w = x["w"].as_str().unwrap_or("");
        let Some(k) = bs58::decode(w).into_vec().ok().and_then(|v| <Pk>::try_from(v.as_slice()).ok()) else { return Err(format!("bad wallet {w:?}")) };
        let Some(q) = x["q"].as_f64().filter(|q| q.is_finite() && *q >= 0.0 && *q <= 1.0) else { return Err(format!("{w}: \"q\" {} (0..1)", x["q"])) };
        m.insert(head(&k), q.max(Q_MIN));
    }
    Ok(List { m, made, to_slot })
}
impl List {
    /// the list's age in hours: the older of "since it was made" and "since the last slot its records cover"
    pub fn age_h(&self, now_s: u64, slot_now: u64, slot_us: u64) -> f64 {
        let a = now_s.saturating_sub(self.made) as f64 / 3600.0;
        let b = slot_now.saturating_sub(self.to_slot) as f64 * slot_us as f64 / 3.6e9;
        a.max(b)
    }
}

// ---- the per-token sums -------------------------------------------------------------------------------------------------------------

/// record sums in the readers' cells are fixed-point: units of 1e-10 (the list's records have 7 decimals: exact), 40 bits (up to 109)
pub const UNIT: f64 = 1e10;
/// THE READERS' COPY (the sender's): one atomic per slot of the ring = the slot's low 24 bits and the slot's record sum. The main loop
/// writes, any thread reads: no lock, no wait, never half-written
#[derive(Debug, Default)]
pub struct Cells { c: [AtomicU64; RING] }
impl Cells {
    #[inline]
    fn put(&self, slot: u64, sum: f64) {
        let u = ((sum * UNIT).round() as u64).min((1 << 40) - 1);
        self.c[(slot % RING as u64) as usize].store((slot & 0xFF_FFFF) << 40 | u, Ordering::Release);
    }
    #[inline]
    fn u(&self, slot: u64) -> u64 {
        let x = self.c[(slot % RING as u64) as usize].load(Ordering::Acquire);
        if x >> 40 == slot & 0xFF_FFFF && slot != 0 { x & ((1 << 40) - 1) } else { 0 }
    }
    /// the record sum of the listed wallets that tried in `slot` (0: none known)
    #[inline]
    pub fn at(&self, slot: u64) -> f64 { self.u(slot) as f64 / UNIT }
    /// REC(token, a..=b)
    #[inline]
    pub fn sum(&self, a: u64, b: u64) -> f64 { let mut t = 0u64; let mut s = a; while s <= b { t += self.u(s); s += 1; } t as f64 / UNIT }
    /// the reads at a send slot s
    #[inline]
    pub fn read(&self, s: u64) -> Rec { Rec { r1: self.at(s.wrapping_sub(1)), r2: self.at(s.wrapping_sub(2)), r5: self.sum(s.saturating_sub(6), s.saturating_sub(2)) } }
}
/// REC at a send slot s: r1 = slot s-1, r2 = slot s-2, r5 = slots s-6..s-2 (rivald.py's d1, d2, d5)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rec { pub r1: f64, pub r2: f64, pub r5: f64 }

#[derive(Clone, Debug, Default)]
struct SlotW { slot: u64, sum: f64, tries: u32, w: Vec<u64> }
/// one token's listed tries
#[derive(Debug, Default)]
pub struct Tok { ring: Vec<SlotW>, /// the newest slot with a try (a token a window reads: at least the slot it asked at)
    pub newest: u64, pub cells: Arc<Cells> }
impl Tok {
    fn new() -> Tok { Tok { ring: vec![SlotW::default(); RING], newest: 0, cells: Arc::new(Cells::default()) } }
    /// distinct listed wallets / their tries in `slot`
    pub fn at(&self, slot: u64) -> (usize, u32) { let c = &self.ring[(slot % RING as u64) as usize]; if c.slot == slot { (c.w.len(), c.tries) } else { (0, 0) } }
    /// (offline) DESIGN.md's literal reading: each wallet once over the whole range, at its record `q(wallet)`
    pub fn distinct(&self, a: u64, b: u64, q: &FxHashMap<u64, f64>) -> f64 {
        let mut seen: Vec<u64> = Vec::new();
        for c in &self.ring { if c.slot >= a && c.slot <= b && c.slot != 0 { for w in &c.w { if !seen.contains(w) { seen.push(*w); } } } }
        seen.iter().map(|w| q.get(w).copied().unwrap_or(0.0)).sum()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Add { /// a new (wallet, slot) on the token: the slot's sum moved
    New, /// the wallet was counted in that slot already
    Same, /// older than the ring holds
    Late }

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cnt {
    /// tries counted on followed tokens, by kind
    pub noop: u64, pub early: u64, pub buy: u64,
    /// ... of them a new (wallet, slot): what moves a sum
    pub new: u64,
    pub own: u64, pub unlisted: u64, pub no_tok: u64, pub multi: u64, pub late: u64, pub tok_ovf: u64,
    /// the most distinct listed wallets seen on a token in one slot
    pub max_w: u64,
}

/// THE BOOK (the main loop's side)
#[derive(Debug, Default)]
pub struct Book { pub list: Arc<List>, t: FxHashMap<Pk, Tok>, own: Vec<u64>, pub n: Cnt, /// the newest slot with a counted try
    pub newest: u64, /// the tokens that got a listed try, by slot (the newest TOUCH slots): what the REC arm looks at
    touch: Vec<(u64, Vec<Pk>)> }
/// slots of `Book::touched`
pub const TOUCH: usize = 8;
impl Book {
    pub fn new(list: Arc<List>, own: &[Pk]) -> Book { Book { list, own: own.iter().map(head).collect(), touch: vec![(0, Vec::new()); TOUCH], ..Book::default() } }
    pub fn len(&self) -> usize { self.t.len() }
    pub fn is_empty(&self) -> bool { self.t.is_empty() }
    pub fn tok(&self, m: &Pk) -> Option<&Tok> { self.t.get(m) }
    pub fn cells(&self, m: &Pk) -> Option<Arc<Cells>> { self.t.get(m).map(|x| x.cells.clone()) }
    /// the token's cells, made now when it has no listed try yet (an armed window reads them from its first slot on)
    pub fn ensure(&mut self, m: &Pk, slot: u64) -> Arc<Cells> {
        let x = self.t.entry(*m).or_insert_with(Tok::new);
        if x.newest == 0 { x.newest = slot; }
        x.cells.clone()
    }
    /// one try of `payer` naming the followed tokens `mints` (distinct) and `named` known tokens in all (the ones we do not follow too:
    /// the tape's "more than 2" rule counts them). -> the tokens whose sum moved
    pub fn add(&mut self, slot: u64, payer: u64, mints: &[Pk], named: usize, kind: Kind) -> usize {
        if self.own.contains(&payer) { self.n.own += 1; return 0; }
        let Some(&q) = self.list.m.get(&payer) else { self.n.unlisted += 1; return 0 };
        if mints.is_empty() { self.n.no_tok += 1; return 0; }
        if named.max(mints.len()) > MAX_MINTS { self.n.multi += 1; return 0; }
        let mut moved = 0;
        for m in mints {
            if !self.t.contains_key(m) {
                if self.t.len() >= MAX_TOKENS { self.n.tok_ovf += 1; continue; }
                self.t.insert(*m, Tok::new());
            }
            let x = self.t.get_mut(m).unwrap();
            match Self::put(x, slot, payer, q) {
                (Add::Late, _) => { self.n.late += 1; continue; }
                (a, nw) => { if a == Add::New { self.n.new += 1; moved += 1; self.n.max_w = self.n.max_w.max(nw as u64);
                    if nw == 1 { if let Some(x) = self.touch.get_mut((slot % TOUCH as u64) as usize) { if x.0 < slot { x.0 = slot; x.1.clear(); } if x.0 == slot { x.1.push(*m); } } } } }
            }
            match kind { Kind::Noop => self.n.noop += 1, Kind::Early => self.n.early += 1, Kind::Buy => self.n.buy += 1 }
            self.newest = self.newest.max(slot);
        }
        moved
    }
    fn put(x: &mut Tok, slot: u64, payer: u64, q: f64) -> (Add, usize) {
        if slot == 0 || slot + RING as u64 <= x.newest { return (Add::Late, 0); }
        let c = &mut x.ring[(slot % RING as u64) as usize];
        if c.slot != slot { if c.slot > slot { return (Add::Late, 0); } c.slot = slot; c.sum = 0.0; c.tries = 0; c.w.clear(); }
        c.tries += 1;
        if c.w.contains(&payer) { x.newest = x.newest.max(slot); return (Add::Same, c.w.len()); }
        c.w.push(payer);
        c.sum += q;
        x.cells.put(slot, c.sum);
        x.newest = x.newest.max(slot);
        (Add::New, c.w.len())
    }
    /// the tokens with a listed try in `slot` (empty when the slot is older than the memory)
    pub fn touched(&self, slot: u64) -> &[Pk] { self.touch.get((slot % TOUCH as u64) as usize).filter(|x| x.0 == slot && slot != 0).map_or(&[], |x| &x.1) }
    /// REC at a send slot (all 0 for a token without a listed try)
    pub fn read(&self, m: &Pk, slot: u64) -> Rec { self.t.get(m).map_or(Rec::default(), |x| x.cells.read(slot)) }
    /// the tokens that got no listed try for KEEP_SLOTS leave, never one whose cells a window still holds. -> how many
    pub fn prune(&mut self, slot: u64) -> usize {
        let n = self.t.len();
        self.t.retain(|_, x| x.newest + KEEP_SLOTS >= slot || Arc::strong_count(&x.cells) > 1);
        n - self.t.len()
    }
    /// a new list: the sums in the ring stay on the old records until their slots pass (at most RING slots)
    pub fn set_list(&mut self, l: Arc<List>) { self.list = l; }
    pub fn distinct(&self, m: &Pk, a: u64, b: u64) -> f64 { self.t.get(m).map_or(0.0, |x| x.distinct(a, b, &self.list.m)) }
}

// ---- the rules (pure: the sender judges each try of a T2 / RE-ARM window with them; the offline tool judges the journal's slots) ----

/// the frozen numbers (SPEC_FROZEN_A / _B)
pub const WH_MIN: u32 = 2;
pub const NOB_X: f64 = 1.005;
pub const REL_MIN: f64 = 0.008;
pub const RA_SLOTS: u64 = 2;

/// a window as the rules see it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WinIn { /// a RE-ARM window (false: a T2 window)
    pub ra: bool, /// T2: the whale has at least N positions in the whale ledger; RA: true
    pub wh_ok: bool, /// RA: the dumper has a dump history (not FRESHWHALE's); T2: true
    pub hist_ok: bool }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules { /// the RA gate reads slots s-ra_slots..s-1
    pub ra_slots: u64, pub nob_x: f64, pub rel_min: f64 }
impl Default for Rules { fn default() -> Rules { Rules { ra_slots: RA_SLOTS, nob_x: NOB_X, rel_min: REL_MIN } } }

/// what the rules say about one send slot (whatever their mode)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V { pub r: Rec, /// REC over the RA gate's slots
    pub rg: f64, /// curve SOL at the end of the slot before / its value right after the arming dump (RA) / the trigger's buy (T2)
    pub vr: f64, /// "ra_rec_gate" would send nothing: no listed rival tried in the last slots (never without a usable list / tap)
    pub gate: bool, /// "ra_nobounce" would send nothing
    pub nob: bool, /// "rec_release" would send a held slot
    pub rel: bool, /// the record rules had no usable list / tap: they fail open (no withhold, no release, no bigger size)
    pub open: bool }

/// THE RULES at send slot `s`. `cells` None = no listed try on the token is known (every REC 0). `open`: no list, a list that is too old or
/// a silent tap: a 0 then means "unknown"
#[inline]
pub fn judge(k: &Rules, w: &WinIn, cells: Option<&Cells>, s: u64, vr: f64, open: bool) -> V {
    let r = cells.map_or(Rec::default(), |c| c.read(s));
    let rg = if k.ra_slots == 2 { r.r1 + r.r2 } else { cells.map_or(0.0, |c| c.sum(s.saturating_sub(k.ra_slots), s.saturating_sub(1))) };
    let nob = w.ra && vr <= k.nob_x;
    let gate = w.ra && !open && rg <= 0.0;
    // SPEC_FROZEN_B: REC5 > min AND the slot passes stack A (T2: a known whale; RA: a dumper with a history, a listed rival in s-1 / s-2,
    // bounced > 0.5%)
    let rel = !open && r.r5 > k.rel_min && if w.ra { w.hist_ok && r.r1 + r.r2 > 0.0 && !nob } else { w.wh_ok };
    V { r, rg, vr, gate, nob, rel, open }
}

/// the curve's SOL after the last trade BEFORE a slot (the research's pf_vlast: trades with slot < s only), from the trades as they come
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VHist { cur: (u64, u64), prev: (u64, u64) }
impl VHist {
    pub fn new(slot: u64, v: u64) -> VHist { VHist { cur: (slot, v), prev: (0, 0) } }
    pub fn push(&mut self, slot: u64, v: u64) { if slot > self.cur.0 { self.prev = self.cur; self.cur = (slot, v); } else if slot == self.cur.0 { self.cur.1 = v; } }
    /// the value a try of slot `s` is judged on
    #[inline]
    pub fn before(&self, s: u64) -> u64 { if self.cur.0 < s || self.prev.0 == 0 { self.cur.1 } else { self.prev.1 } }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pk(b: u8) -> Pk { [b; 32] }
    fn list(v: &[(u8, f64)]) -> Arc<List> { Arc::new(List { m: v.iter().map(|(b, q)| (head(&pk(*b)), *q)).collect(), made: 1000, to_slot: 50 }) }

    #[test]
    fn rectap_counted_is_the_tapes_rule() {
        let c = |ok: bool, n: &[&str]| counted(ok, n.iter().copied());
        assert_eq!(c(true, &[]), Some(Kind::Noop));
        assert_eq!(c(false, &[]), Some(Kind::Early));
        assert_eq!(c(false, &["Buy"]), Some(Kind::Buy));
        assert_eq!(c(false, &["CreateIdempotent", "GetAccountDataSize", "BuyExactSolIn"]), Some(Kind::Buy));
        // a success that did something, a failed sell, a failed tx that only made an account: not tries
        assert_eq!(c(true, &["Buy"]), None);
        assert_eq!(c(false, &["Sell"]), None);
        assert_eq!(c(false, &["CreateIdempotent"]), None);
        // a mixed failed tx (sell, then buy) counts, as the extractor's
        assert_eq!(c(false, &["Sell", "Buy"]), Some(Kind::Buy));
        // the 17th name is not on the tape's line
        let mut v = vec!["Transfer"; 16]; v.push("Buy");
        assert_eq!(c(false, &v), None);
        v.remove(0);
        assert_eq!(c(false, &v), Some(Kind::Buy));
        let logs = vec!["Program ComputeBudget111111111111111111111111111111 invoke [1]".to_string(), "Program log: Instruction: Buy".to_string(), "Program log: Instruction:Sell".to_string()];
        assert_eq!(names(&logs).collect::<Vec<_>>(), vec!["Buy"]);
    }

    #[test]
    fn rectap_sum_is_per_slot_and_distinct_inside_a_slot() {
        let mut b = Book::new(list(&[(1, 0.004), (2, 0.001), (9, 0.5)]), &[pk(9)]);
        let m = pk(77);
        let cells = b.ensure(&m, 99);
        let add = |b: &mut Book, s: u64, w: u8| b.add(s, head(&pk(w)), &[m], 1, Kind::Early);
        // wallet 1 twice in slot 100: once; wallet 2 in the same slot; wallet 1 again in slot 101: again
        assert_eq!((add(&mut b, 100, 1), add(&mut b, 100, 1), add(&mut b, 100, 2), add(&mut b, 101, 1)), (1, 0, 1, 1));
        // unlisted, ours (listed or not): never
        assert_eq!((add(&mut b, 101, 3), add(&mut b, 101, 9)), (0, 0));
        let r = b.read(&m, 102);
        assert!((r.r1 - 0.004).abs() < 1e-8 && (r.r2 - 0.005).abs() < 1e-8 && (r.r5 - 0.005).abs() < 1e-8, "{r:?}");
        let r = b.read(&m, 103);
        assert!(r.r1 == 0.0 && (r.r2 - 0.004).abs() < 1e-8 && (r.r5 - 0.009).abs() < 1e-8, "wallet 1 counts in both slots: {r:?}");
        assert!((b.distinct(&m, 97, 101) - 0.005).abs() < 1e-12);
        // the readers' cells (taken before the first try) are the book's
        assert_eq!(cells.read(103), r);
        assert_eq!((b.n.early, b.n.new, b.n.own, b.n.unlisted, b.n.max_w), (4, 3, 1, 1, 2));
        // the tokens touched by slot: once each; a late try reaches its slot; an old slot's list is gone
        assert_eq!((b.touched(100), b.touched(101), b.touched(99), b.touched(109)), (&[m][..], &[m][..], &[][..], &[][..]));
        b.add(100, head(&pk(2)), &[pk(78)], 1, Kind::Noop);
        b.add(109, head(&pk(2)), &[pk(78)], 1, Kind::Noop);
        assert_eq!((b.touched(100), b.touched(101), b.touched(109)), (&[m, pk(78)][..], &[][..], &[pk(78)][..]));
        assert_eq!(b.tok(&m).unwrap().at(100), (2, 3));
    }

    #[test]
    fn rectap_late_ring_mints_prune() {
        let mut b = Book::new(list(&[(1, 0.004)]), &[]);
        let (m, m2, m3) = (pk(77), pk(78), pk(79));
        let w = head(&pk(1));
        b.add(200, w, &[m], 1, Kind::Noop);
        // a late try goes into its own slot while the ring holds it; older than the ring: dropped, counted
        b.add(195, w, &[m], 1, Kind::Noop);
        assert!((b.read(&m, 201).r5 - 0.004).abs() < 1e-8);
        assert_eq!(b.add(184, w, &[m], 1, Kind::Noop), 0);
        assert_eq!(b.n.late, 1);
        // the cell of slot 200 is reused by slot 216: slot 200 reads 0, never another slot's sum
        b.add(216, w, &[m], 1, Kind::Noop);
        assert_eq!(b.tok(&m).unwrap().cells.at(200), 0.0);
        // two tokens: both; three: none
        assert_eq!(b.add(300, w, &[m2, m3], 2, Kind::Buy), 2);
        assert_eq!(b.add(300, w, &[m, m2, m3], 3, Kind::Buy), 0);
        // ... also when we follow only one of the three
        assert_eq!(b.add(300, w, &[m], 3, Kind::Buy), 0);
        assert_eq!(b.n.multi, 2);
        // a token whose cells a window holds is never pruned
        let held = b.cells(&m).unwrap();
        assert_eq!((b.prune(217 + KEEP_SLOTS), b.len()), (0, 3));
        drop(held);
        assert_eq!((b.prune(217 + KEEP_SLOTS), b.len(), b.tok(&m).is_none()), (1, 2, true));
    }

    #[test]
    fn rectap_list_file() {
        let w = bs58::encode(pk(5)).into_string();
        let j = format!(r#"{{"made": 1798083553, "to_slot": 485251296, "back_slots": 648000, "rule": "x", "wallets": [{{"w": "{w}", "q": 0.0039836, "n": 122}}, {{"w": "{}", "q": 0.0, "n": 9}}]}}"#, bs58::encode(pk(6)).into_string());
        let l = parse_list(j.as_bytes()).unwrap();
        assert_eq!((l.made, l.to_slot, l.m.len(), l.m[&head(&pk(5))], l.m[&head(&pk(6))]), (1798083553, 485251296, 2, 0.0039836, Q_MIN));
        // its age: the older of the two clocks (12 h since it was made; 36,000 slots x 0.4 s = 4 h)
        assert!((l.age_h(1798083553 + 43_200, 485251296 + 36_000, 400_000) - 12.0).abs() < 1e-9);
        // made just now from old tapes: the slot clock says so
        assert!((l.age_h(1798083553, 485251296 + 360_000, 400_000) - 40.0).abs() < 1e-9);
        for bad in ["", "[]", r#"{"made":1,"to_slot":2,"wallets":[]}"#, r#"{"made":1,"to_slot":2}"#, r#"{"made":1,"to_slot":2,"wallets":[{"w":"xx","q":0.1}]}"#,
            &j.replace("0.0039836", "-1"), &j.replace("\"q\": 0.0039836", "\"q\": \"a\"")] { assert!(parse_list(bad.as_bytes()).is_err(), "{bad}"); }
    }

    #[test]
    fn rectap_rules_are_the_frozen_specs() {
        let k = Rules::default();
        assert_eq!((k.ra_slots, k.nob_x, k.rel_min, WH_MIN), (2, 1.005, 0.008, 2));
        let c = Cells::default();
        let ra = WinIn { ra: true, wh_ok: true, hist_ok: true };
        let t2 = WinIn { ra: false, wh_ok: true, hist_ok: true };
        // no listed rival anywhere: the RA gate would hold, T2 is not its business; no bounce (<= 0.5%) holds RA only
        let v = judge(&k, &ra, Some(&c), 100, 1.02, false);
        assert_eq!((v.gate, v.nob, v.rel), (true, false, false));
        assert_eq!(judge(&k, &ra, None, 100, 1.02, false), v, "no cells = no try known");
        assert_eq!((judge(&k, &t2, None, 100, 1.0, false).gate, judge(&k, &t2, None, 100, 1.0, false).nob), (false, false));
        assert_eq!((judge(&k, &ra, None, 100, 1.005, false).nob, judge(&k, &ra, None, 100, 1.0051, false).nob), (true, false));
        // a listed try in s-1 or s-2 opens the gate; one in s-3 does not
        c.put(97, 0.004);
        assert!(judge(&k, &ra, Some(&c), 100, 1.02, false).gate);
        assert!(!judge(&k, &ra, Some(&c), 99, 1.02, false).gate && !judge(&k, &ra, Some(&c), 98, 1.02, false).gate);
        assert!(!judge(&Rules { ra_slots: 3, ..k }, &ra, Some(&c), 100, 1.02, false).gate, "ra_rec_slots 3");
        // the release: REC5 (s-6..s-2) must be ABOVE 0.008, and stack A passes
        c.put(96, 0.004);
        assert!(!judge(&k, &t2, Some(&c), 100, 1.0, false).rel, "0.008 exactly is not above");
        c.put(94, 0.001);
        let v = judge(&k, &t2, Some(&c), 100, 1.0, false);
        assert!(v.rel && (v.r.r5 - 0.009).abs() < 1e-8);
        assert!(!judge(&k, &WinIn { wh_ok: false, ..t2 }, Some(&c), 100, 1.0, false).rel, "a new whale is never released");
        assert!(!judge(&k, &ra, Some(&c), 100, 1.02, false).rel, "RA: nobody listed in s-1 / s-2");
        c.put(99, 0.0001);
        assert!(judge(&k, &ra, Some(&c), 100, 1.02, false).rel);
        assert!(!judge(&k, &WinIn { hist_ok: false, ..ra }, Some(&c), 100, 1.02, false).rel, "a dumper with no history");
        assert!(!judge(&k, &ra, Some(&c), 100, 1.004, false).rel, "no bounce");
        // no list / a silent tap: the record rules fail open, the bounce rule does not need them
        let v = judge(&k, &ra, None, 100, 1.0, true);
        assert_eq!((v.gate, v.nob, v.rel, v.open), (false, true, false, true));
        assert!(!judge(&k, &t2, Some(&c), 100, 1.0, true).rel);
    }

    #[test]
    fn rectap_vhist_is_pf_vlast() {
        let mut h = VHist::new(100, 50);
        assert_eq!((h.before(100), h.before(103)), (50, 50));
        h.push(103, 51); h.push(103, 52);
        assert_eq!((h.before(103), h.before(104)), (50, 52), "a try of slot 103 is judged on the trades before slot 103");
        h.push(105, 60);
        assert_eq!((h.before(104), h.before(105), h.before(106)), (52, 52, 60));
        h.push(104, 99);
        assert_eq!(h.before(106), 60, "an older slot's trade that comes late does not move it");
    }
}
