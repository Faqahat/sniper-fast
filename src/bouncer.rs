// =====================================================================================================================
// dip90 BOUNCER (ticker / keys / journal kind bn1): THE PURE CORE (no clock, no I/O). The engine wrapper is
// src/bin/snipe_engine/ps90_bn1.rs (hot keys, records, the live window on the re-arm path); the offline parity replay and the ledger
// seed tool are src/bin/bn1_replay.rs. All run THIS code. Research: ARMHUNT round 1, arm "DL" (dumper ledger): DL-wide = the
// defaults, DL-core = hold 8.0 + bots_min 1 + cap 3 (~/sniper-studies/sniper-armhunt-1222/out/FROZEN_RULES.json, ARM_SPECS.txt
// sections COMMON, 1, 2; src/scan1.py, scan3.py, ledger3.py, winrep.py).
//
// Some wallets dump again and again and their dumps are bought back within a slot. BOUNCER keeps a 7-day ledger of every wallet's
// big dumps (src/dumpled.rs) and waits (pre-sent limit buys) behind a GOOD wallet that holds a bag big enough to make a >= 12% dump
// on a young token.
//
// THE TOKEN STATE (only tokens the caller follows from their create: `create`, then every tx's trade events in order: `tx`):
//   balances   trade-only (buys minus sells) per wallet, its first and last buy slot: exactly the detector's
//   the chain  the reserves after the token's previous tx. A tx whose own pre-trade token reserve is not the tracked one (> 2e6 raw
//              off: a trade the feed did not deliver) BREAKS the chain: from then on the token gives no ledger event and no state
//              (its balances cannot be trusted). So does a first trade that does not start at the initial curve (1.073e15).
//   a tx       all the events of one transaction on the token: price drop = 1 - (price after its last event) / (price before its
//              first), dtok = token reserve after - before. A LEDGER EVENT: drop (as f32) >= 0.12 and dtok > 0; the seller = the user
//              of the last event.
//   STATUS     read at each BUY of a wallet that leaves it >= 2% of supply (kept until its next such buy): its ledger (n, bounced
//              share) at that slot. A wallet at >= 2% is on the token's holders list (in the order it got there; 256 at most).
// THE DECISION: the end of every slot in which the token traded (`clock`, when the feed's slot clock moves on). ON when ALL hold
//   1 the LARGEST holder with a GOOD status (not ours) holds >= hold_pct % of supply (as f32, the research's column)
//   2 that wallet's FIRST buy of the token is <= first_slots slots before the state's slot
//   3 bots (the caller's count of listed bot wallets that traded the token in the last 100 slots) >= bots_min (0: not asked)
//   (the research's rule reads the largest good holder only: a second good holder with a younger first buy does not switch it ON)
// THE WINDOW: src/slotarm.rs.
// THE PAPER (`Out::Paper`; dip90 part 4): inside a window, a sell tx after which the price is <= (1 - limit) x the HIGHEST price a
//   try that can still land was signed at (the prices since the window armed / since its last paper, inside the tx's slot and the
//   slot before: a try's deadline is its slot + 1) = a would-fill of a live limit try, WHATEVER MADE THE DROP: `single` = this one tx
//   dropped the price >= limit (the research's dip); else a SLIDE (a run of smaller sells). Each carries the "behind" tag
//   (src/behind.rs). After a paper the reference starts again at that tx.
// The caller owns the gate: an ON state with no window comes out as `Out::Cand`; it answers `open` or `deny`.
// =====================================================================================================================
use crate::behind::{self, Ring, Tag, Tr};
use crate::dumpled::{self as dl, Ledger, Status};
use crate::slotarm::{self as sa, Step, Win};
use crate::tx::Pk;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::BTreeMap;

pub const NAME: &str = "BOUNCER";
pub const KIND: &str = "bn1";
/// pump.fun supply (raw) and 2% of it (the status read / the holders list)
pub const SUPPLY: f64 = 1e15;
pub const H2: i64 = 20_000_000_000_000;
/// the standard curve: initial virtual token reserve and the invariant
pub const T0: f64 = 1.073e15;
pub const K: f64 = 30e9 * 1.073e15;
/// a reserve-chain break (raw tokens), the initial-curve tolerance
pub const BREAK: f64 = 2e6;
pub const INIT_TOL: f64 = 1e6;
pub const HL_CAP: usize = 256;
pub const MAX_TOKENS: usize = 200_000;

/// the arm's values (the engine's hot keys)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params { pub hold_pct: f64, pub first_slots: u64, pub bots_min: u32, pub cap: u64, pub limit: f64, pub cooldown: u64 }
impl Default for Params { fn default() -> Params { Params { hold_pct: 6.0, first_slots: 60, bots_min: 0, cap: 10, limit: 0.12, cooldown: 2 } } }
impl Params {
    /// the research's "core" variant
    pub fn core() -> Params { Params { hold_pct: 8.0, bots_min: 1, cap: 3, ..Params::default() } }
}

/// one pump trade event of a tx (in the tx's order)
#[derive(Clone, Copy, Debug)]
pub struct Row { pub user: Pk, pub buy: bool, pub tok: u64, pub vsol: u64, pub vtok: u64,
    /// the event's fee bps (protocol, creator; 0 = not carried): only handed back on the state (a live window's first limit)
    pub fbps: u32, pub cbps: u32 }

#[derive(Clone, Copy, Debug, Default)]
struct W { bal: i64, fb: u64, lb: u64, st: Status, inl: bool }

/// an ON state of a token
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    /// the traded slot and the block index of its last tx
    pub slot: u64, pub idx: u32,
    /// the largest good holder, its share (% of supply, f32), its status as read at its last >= 2% buy, slots since its first buy,
    /// its last buy's slot (when the status was read)
    pub holder: Pk, pub pct: f32, pub st: Status, pub first: u64, pub read_slot: u64,
    /// good holders at >= hold_pct, the bot depth (None: not known)
    pub n_hold: u32, pub bots: Option<u32>,
    /// the curve after the slot's last tx, its last event's fee bps
    pub vsol: u64, pub vtok: u64, pub fbps: u32, pub cbps: u32,
}

/// a window's own part: the values it was opened with, its holder now, where its paper's reference starts (its arming / its last paper)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WX { pub p: Params, pub holder: Pk, pub pct: f32, pub reset: (u64, u32) }
pub type BWin = Win<WX>;

/// a would-fill inside a window: a sell tx that leaves the price >= limit under a live try's signing price
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paper {
    /// `drop`: this tx's own price drop; `cum_drop`: from the highest signing price of the tries that can still land; `single`: drop >= limit
    pub mint: Pk, pub w: u64, pub slot: u64, pub idx: u32, pub seller: Pk, pub drop: f64, pub cum_drop: f64, pub single: bool, pub sold_pct: f32,
    /// what a buy right behind this tx lands behind (part 4)
    pub behind: Tag,
    /// reserves (vsol) before / after the dump tx
    pub vpre: u64, pub vpost: u64,
    pub seller_is_holder: bool, pub holder: Pk,
    /// the seller's ledger at the dump's slot
    pub seller_n: u32, pub seller_b: u32,
    /// the window's decision slot, its newest ON state, the newest ON state at or before slot - 2, the research's lag-2 "caught"
    pub open_slot: u64, pub st1: u64, pub st2: Option<u64>, pub lag2: bool,
    /// the n-th dump of its window (1 = the first)
    pub nth: u32,
}

#[derive(Debug)]
pub enum Out {
    /// an ON state with no window: answer `open` or `deny`
    Cand { mint: Pk, st: State },
    /// an open window's state is ON again
    Stay { mint: Pk, id: u64, st: State, en_slot: u64 },
    End { mint: Pk, win: BWin, why: &'static str, slot: u64 },
    Paper(Paper),
}

struct Tok {
    vb: f64, tb: f64, ntx: u64, full: bool,
    last: u64, last_idx: u32, vsol: u64, vtok: u64, fee: (u32, u32), dirty: bool,
    wal: FxHashMap<Pk, W>, hl: Vec<Pk>,
    /// the trades of its newest slots (the paper's reference and its "behind" tag)
    ring: Ring,
    win: Option<BWin>, cool: u64, skip: Option<&'static str>, pend: Option<State>,
}

#[derive(Clone, Debug, Default)]
pub struct Cnt {
    pub creates: u64, pub txs: u64, pub rows: u64, pub events: u64, pub states: u64, pub on: u64, pub cands: u64, pub windows: u64, pub stays: u64,
    pub ends: BTreeMap<&'static str, u64>, pub papers: u64, pub papers_single: u64, pub papers_lag2: u64, pub cool: u64, pub breaks: u64, pub init_bad: u64, pub bots_unknown: u64,
    pub ovf_tokens: u64, pub ovf_hl: u64, pub late: u64, pub reads: u64, pub reads_good: u64, pub untracked: u64,
}

pub struct Core {
    pub p: Params,
    pub led: Ledger,
    pub user: Pk,
    pub clock: u64,
    toks: FxHashMap<Pk, Tok>,
    dirty: Vec<Pk>,
    open: FxHashSet<Pk>,
    wid: u64,
    pub n: Cnt,
}

impl Core {
    pub fn new(user: Pk, p: Params, led: Ledger) -> Core {
        Core { p, led, user, clock: 0, toks: FxHashMap::default(), dirty: Vec::new(), open: FxHashSet::default(), wid: 0, n: Cnt::default() }
    }
    pub fn tokens(&self) -> usize { self.toks.len() }
    pub fn open_windows(&self) -> usize { self.open.len() }
    pub fn tracked(&self, mint: &Pk) -> bool { self.toks.contains_key(mint) }
    pub fn window(&self, mint: &Pk) -> Option<&BWin> { self.toks.get(mint).and_then(|t| t.win.as_ref()) }
    /// a wallet's balance and first-buy slot on a token (the tests, the anchor checks)
    pub fn bal(&self, mint: &Pk, w: &Pk) -> (i64, u64) { self.toks.get(mint).and_then(|t| t.wal.get(w)).map_or((0, 0), |x| (x.bal, x.fb)) }
    /// the token's chain is unbroken from the initial curve
    pub fn full(&self, mint: &Pk) -> Option<bool> { self.toks.get(mint).map(|t| t.full) }

    /// the offline tools: a token's state in words (None: not tracked)
    pub fn dbg(&self, mint: &Pk) -> Option<String> {
        let t = self.toks.get(mint)?;
        let hl: Vec<String> = t.hl.iter().map(|h| { let w = &t.wal[h]; format!("{}:{:.4}%:n{}:sh{:.4}:fb{}:lb{}{}", &bs58::encode(h).into_string()[..8], w.bal as f64 / SUPPLY * 100.0, w.st.n, w.st.sh, w.fb, w.lb, if w.st.good() { ":GOOD" } else { "" }) }).collect();
        Some(format!("full {} ntx {} last {} win {:?} cool {} hl [{}]", t.full, t.ntx, t.last, t.win.as_ref().map(|w| (w.id, w.open_slot, w.last_on)), t.cool, hl.join(" ")))
    }
    /// A FOLLOWED TOKEN's create
    pub fn create(&mut self, mint: Pk) {
        if self.toks.contains_key(&mint) { return; }
        if self.toks.len() >= MAX_TOKENS { self.n.ovf_tokens += 1; return; }
        self.n.creates += 1;
        self.toks.insert(mint, Tok { vb: 0.0, tb: 0.0, ntx: 0, full: true, last: 0, last_idx: 0, vsol: 0, vtok: 0, fee: (0, 0), dirty: false, wal: FxHashMap::default(), hl: Vec::new(),
            ring: Ring::default(), win: None, cool: 0, skip: None, pend: None });
    }

    /// ONE TX's trade events on one token (`rows` in the tx's order), at (slot, block index)
    pub fn tx(&mut self, mint: &Pk, slot: u64, idx: u32, rows: &[Row], out: &mut Vec<Out>) {
        if rows.is_empty() { return; }
        let Core { toks, led, n, dirty, clock, user, .. } = self;
        let Some(t) = toks.get_mut(mint) else { n.untracked += 1; return };
        n.txs += 1; n.rows += rows.len() as u64;
        if slot < *clock { n.late += 1; }
        let (r0, re) = (&rows[0], &rows[rows.len() - 1]);
        let tb0 = if r0.buy { r0.vtok as f64 + r0.tok as f64 } else { r0.vtok as f64 - r0.tok as f64 };
        if t.ntx == 0 {
            t.tb = tb0; t.vb = K / tb0;
            t.full = (tb0 - T0).abs() < INIT_TOL;
            if !t.full { n.init_bad += 1; }
        } else if (tb0 - t.tb).abs() > BREAK {
            if t.full { n.breaks += 1; }
            t.full = false;
        }
        let (va, ta) = (re.vsol as f64, re.vtok as f64);
        let dtok = ta - t.tb;
        let drop = if ta > 0.0 && t.tb > 0.0 && t.vb > 0.0 { 1.0 - (va / ta) / (t.vb / t.tb) } else { 0.0 };
        let sell = t.full && dtok > 0.0;
        // a ledger event: the seller's state BEFORE the tx
        let is_dump = sell && (drop as f32) >= (dl::DROP as f32);
        if is_dump {
            let sw = t.wal.get(&re.user).copied().unwrap_or_default();
            n.events += 1;
            led.dump(dl::Dump { mint: *mint, seller: re.user, slot, idx, va: re.vsol, ta: re.vtok, pb: t.vb / t.tb, bal32: (sw.bal as f64 / SUPPLY * 100.0) as f32,
                sold32: (dtok / SUPPLY * 100.0) as f32, hold: if sw.lb > 0 { slot.saturating_sub(sw.lb).min(i32::MAX as u64) as i32 } else { -1 } });
        }
        // THE PAPER: the price this tx leaves against the highest price a try that can still land was signed at
        let (p_pre, p_post) = (if t.tb > 0.0 { t.vb / t.tb } else { 0.0 }, if ta > 0.0 { va / ta } else { 0.0 });
        let paper = match t.win.as_ref() {
            Some(w) if sell && p_pre > 0.0 => {
                let from = w.x.reset.max((w.armed_slot, 0));
                let hi = t.ring.max_since(from, slot, idx).map_or(p_pre, |h| h.max(p_pre));
                let cum = 1.0 - p_post / hi;
                (cum >= w.limit).then_some(cum)
            }
            _ => None,
        };
        // the tx's events into the token's ring (each event's own price step; the curve SOL it moved)
        let (mut pv, mut pt) = (t.vb, t.tb);
        for r in rows {
            let (v1, t1) = (r.vsol as f64, r.vtok as f64);
            if pt > 0.0 && t1 > 0.0 { t.ring.push(Tr { slot, idx, user: r.user, buy: r.buy, sol: (pv - v1).abs() as u64, p0: pv / pt, p1: v1 / t1 }); }
            pv = v1; pt = t1;
        }
        if let (Some(cum), Some(w)) = (paper, t.win.as_mut()) {
            w.papers += 1;
            w.x.reset = (slot, idx);
            let single = drop >= w.limit;
            let (st1, st2, lag2) = w.caught(slot);
            let (sn, sb) = led.look0(&re.user, slot);
            n.papers += 1; if single { n.papers_single += 1; if lag2 { n.papers_lag2 += 1; } }
            out.push(Out::Paper(Paper { mint: *mint, w: w.id, slot, idx, seller: re.user, drop, cum_drop: cum, single, sold_pct: (dtok / SUPPLY * 100.0) as f32,
                behind: t.ring.tag(slot, idx + 1, p_post, user), vpre: t.vb as u64, vpost: re.vsol,
                seller_is_holder: re.user == w.x.holder, holder: w.x.holder, seller_n: sn, seller_b: sb, open_slot: w.open_slot, st1, st2, lag2, nth: w.papers }));
        }
        for r in rows {
            let w = t.wal.entry(r.user).or_default();
            if r.buy {
                w.bal += r.tok as i64; w.lb = slot;
                if w.fb == 0 { w.fb = slot; }
                // the status as of this buy (>= 2% holders only)
                if w.bal >= H2 { w.st = led.status(&r.user, slot); n.reads += 1; if w.st.good() { n.reads_good += 1; } }
            } else { w.bal -= r.tok as i64; }
            if w.bal >= H2 && !w.inl { if t.hl.len() < HL_CAP { t.hl.push(r.user); w.inl = true; } else { n.ovf_hl += 1; } }
        }
        if !led.pend.is_empty() { led.tx_after(mint, slot, idx, re.vsol, re.vtok, is_dump); }
        t.vb = va; t.tb = ta; t.ntx += 1;
        if slot >= t.last { t.last = slot; t.last_idx = idx; t.vsol = re.vsol; t.vtok = re.vtok; t.fee = (re.fbps, re.cbps); }
        if !t.dirty { t.dirty = true; dirty.push(*mint); }
    }

    /// THE SLOT CLOCK reached `slot` (the first executed pump tx of a newer slot, BEFORE its own events are fed): the ledger's due
    /// events are resolved; every token that traded since the last call gets its state; the windows past their last slot lapse.
    /// `bots(mint, state slot)` = the bot depth (None: not known)
    pub fn clock(&mut self, slot: u64, bots: &mut dyn FnMut(&Pk, u64) -> Option<u32>, out: &mut Vec<Out>) {
        if slot <= self.clock { return; }
        self.clock = slot;
        self.led.advance(slot);
        let dirty = std::mem::take(&mut self.dirty);
        for m in &dirty { self.eval(m, bots, out); }
        if self.open.is_empty() { return; }
        let mut lapsed: Vec<(u64, Pk)> = self.open.iter().filter_map(|m| self.toks.get(m).and_then(|t| t.win.as_ref()).filter(|w| slot > w.en_slot()).map(|w| (w.en_slot(), *m))).collect();
        lapsed.sort();
        for (en, m) in lapsed { self.end_at(&m, sa::END_LAPSED, en, out); }
    }

    /// the state of a token at the end of its last traded slot, and what it means for its window
    fn eval(&mut self, m: &Pk, bots: &mut dyn FnMut(&Pk, u64) -> Option<u32>, out: &mut Vec<Out>) {
        let (user, clock, def) = (self.user, self.clock, self.p);
        let Some(t) = self.toks.get_mut(m) else { return };
        t.dirty = false;
        let l = t.last;
        let p = t.win.as_ref().map_or(def, |w| w.x.p);
        let mut st: Option<State> = None;
        if t.full {
            self.n.states += 1;
            // the holders list, compacted; the largest good holder
            let wal = &mut t.wal;
            t.hl.retain(|h| match wal.get_mut(h) { Some(w) if w.bal >= H2 => true, Some(w) => { w.inl = false; false } None => false });
            let (mut best, mut best32, mut n_hold) = (None, 0f32, 0u32);
            for h in &t.hl {
                if *h == user { continue; }
                let w = &wal[h];
                if !w.st.good() { continue; }
                let pc = w.bal as f64 / SUPPLY * 100.0;
                if pc >= p.hold_pct { n_hold += 1; }
                if pc > best32 as f64 { best32 = pc as f32; best = Some((*h, *w)); }
            }
            if let Some((h, w)) = best {
                let first = l.saturating_sub(w.fb);
                if (best32 as f64) >= p.hold_pct && first <= p.first_slots {
                    let b = bots(m, l);
                    if p.bots_min > 0 && b.is_none() { self.n.bots_unknown += 1; }
                    if p.bots_min == 0 || b.is_some_and(|x| x >= p.bots_min) {
                        st = Some(State { slot: l, idx: t.last_idx, holder: h, pct: best32, st: w.st, first, read_slot: w.lb, n_hold, bots: b, vsol: t.vsol, vtok: t.vtok, fbps: t.fee.0, cbps: t.fee.1 });
                    }
                }
            }
        }
        if st.is_some() { self.n.on += 1; }
        let step = sa::step(&mut t.win, t.cool, l, st.is_some());
        let mut cand = false;
        match step {
            Step::Idle => { t.skip = None; t.pend = None; }
            Step::Cool => { self.n.cool += 1; t.pend = None; }
            Step::Cand => cand = true,
            Step::Stay => {
                let (w, s) = (t.win.as_mut().unwrap(), st.unwrap());
                w.x.holder = s.holder; w.x.pct = s.pct;
                self.n.stays += 1;
                out.push(Out::Stay { mint: *m, id: w.id, st: s, en_slot: w.en_slot() });
            }
            Step::End { win, why, slot, then_cand, then_cool } => {
                self.open.remove(m);
                *self.n.ends.entry(why).or_default() += 1;
                t.skip = None; t.pend = None;
                out.push(Out::End { mint: *m, win, why, slot });
                if then_cool { self.n.cool += 1; }
                cand = then_cand;
            }
        }
        // a candidate only while a window opened now would still be armed
        if cand {
            let s = st.unwrap();
            if clock <= s.slot + p.cap { self.n.cands += 1; t.pend = Some(s); out.push(Out::Cand { mint: *m, st: s }); } else { t.pend = None; }
        }
    }

    /// the token's ON state that waits for the caller's answer (None: none, or a window opened now would be past its last slot)
    pub fn pending(&self, mint: &Pk) -> Option<State> {
        let t = self.toks.get(mint)?;
        if t.win.is_some() { return None; }
        t.pend.filter(|s| self.clock <= s.slot + self.p.cap)
    }
    /// OPEN a window on the token's waiting ON state (the values in force now)
    pub fn open(&mut self, mint: &Pk) -> Option<BWin> {
        let (p, clock) = (self.p, self.clock);
        let t = self.toks.get_mut(mint)?;
        if t.win.is_some() { return None; }
        let s = t.pend.take()?;
        if clock > s.slot + p.cap { return None; }
        self.wid += 1;
        let w = sa::open(self.wid, s.slot, s.idx, clock, p.cap, p.limit, WX { p, holder: s.holder, pct: s.pct, reset: (clock, 0) });
        t.win = Some(w.clone()); t.skip = None;
        self.open.insert(*mint);
        self.n.windows += 1;
        Some(w)
    }
    /// NOT opened, why. `keep`: the state keeps waiting (the caller asks again). -> true when this reason is new for the token's
    /// present run of ON states (one skip record per reason)
    pub fn deny(&mut self, mint: &Pk, why: &'static str, keep: bool) -> bool {
        let Some(t) = self.toks.get_mut(mint) else { return false };
        if !keep { t.pend = None; }
        if t.skip == Some(why) { return false; }
        t.skip = Some(why);
        true
    }
    fn end_at(&mut self, mint: &Pk, why: &'static str, slot: u64, out: &mut Vec<Out>) -> bool {
        let Some(t) = self.toks.get_mut(mint) else { return false };
        let Some(win) = t.win.take() else { return false };
        t.skip = None; t.pend = None;
        self.open.remove(mint);
        *self.n.ends.entry(why).or_default() += 1;
        out.push(Out::End { mint: *mint, win, why, slot });
        true
    }
    /// the caller ends the token's window now ("superseded", "stopped", ...)
    pub fn end(&mut self, mint: &Pk, why: &'static str, out: &mut Vec<Out>) -> bool { let c = self.clock; self.end_at(mint, why, c, out) }
    /// A FILL at `slot` ends the window; no new window on a state at or before slot + cooldown
    pub fn filled(&mut self, mint: &Pk, slot: u64, out: &mut Vec<Out>) -> bool {
        let cd = self.toks.get(mint).and_then(|t| t.win.as_ref()).map_or(self.p.cooldown, |w| w.x.p.cooldown);
        let r = self.end_at(mint, sa::END_FILLED, slot, out);
        if let Some(t) = self.toks.get_mut(mint) { t.cool = t.cool.max(slot + cd); }
        r
    }
    /// every open window ends (the stop, the mode leaving)
    pub fn end_all(&mut self, why: &'static str, out: &mut Vec<Out>) {
        let mut ms: Vec<Pk> = self.open.iter().copied().collect();
        ms.sort();
        for m in ms { self.end(&m, why, out); }
    }
    /// the token left the detector: its window ends "token_gone", its state and its pending ledger events go
    pub fn drop_mint(&mut self, mint: &Pk, out: &mut Vec<Out>) {
        if !self.toks.contains_key(mint) { return; }
        self.end(mint, sa::END_GONE, out);
        self.toks.remove(mint);
        self.led.drop_mint(mint);
    }
    /// forget the tokens the caller no longer follows (no window on them: a token with a window is kept)
    pub fn retire(&mut self, keep: impl Fn(&Pk) -> bool) -> usize {
        let n0 = self.toks.len();
        self.toks.retain(|m, t| t.win.is_some() || t.dirty || keep(m));
        n0 - self.toks.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dumpled::{Ev, O0};

    fn pk(b: u8) -> Pk { [b; 32] }
    const M: u8 = 200;
    /// a standard curve: buys / sells that keep vsol x vtok = K (integers, as the chain)
    struct Sim { v: u64, t: u64 }
    impl Sim {
        fn new() -> Sim { Sim { v: 30_000_000_000, t: 1_073_000_000_000_000 } }
        fn buy_tok(&mut self, user: u8, tok: u64) -> Row {
            let t1 = self.t - tok;
            let v1 = (K / t1 as f64).round() as u64;
            self.v = v1; self.t = t1;
            Row { user: pk(user), buy: true, tok, vsol: v1, vtok: t1, fbps: 95, cbps: 30 }
        }
        fn sell_tok(&mut self, user: u8, tok: u64) -> Row {
            let t1 = self.t + tok;
            let v1 = (K / t1 as f64).round() as u64;
            self.v = v1; self.t = t1;
            Row { user: pk(user), buy: false, tok, vsol: v1, vtok: t1, fbps: 95, cbps: 30 }
        }
    }
    fn pct(p: f64) -> u64 { (p / 100.0 * SUPPLY) as u64 }
    /// a ledger where wallet `w` has `n` resolved events, `b` of them bounced, at slots 10..
    fn led(ws: &[(u8, u32, u32)]) -> Ledger {
        let mut l = Ledger::default();
        for (w, n, b) in ws { for i in 0..*n { l.push(pk(*w), Ev { slot: 10 + i as u64, fl: if i < *b { O0 } else { 0 }, b32: 0.0, hold: -1 }); } }
        l
    }
    fn core(l: Ledger, p: Params) -> Core { let mut c = Core::new(pk(0xEE), p, l); c.create(pk(M)); c }
    fn clk(c: &mut Core, s: u64) -> Vec<Out> { let mut o = Vec::new(); c.clock(s, &mut |_, _| Some(0), &mut o); o }
    fn tx(c: &mut Core, s: u64, i: u32, rows: &[Row]) -> Vec<Out> { let mut o = Vec::new(); c.tx(&pk(M), s, i, rows, &mut o); o }
    fn cands(o: &[Out]) -> Vec<State> { o.iter().filter_map(|x| match x { Out::Cand { st, .. } => Some(*st), _ => None }).collect() }
    fn ends(o: &[Out]) -> Vec<(&'static str, u64)> { o.iter().filter_map(|x| match x { Out::End { why, slot, .. } => Some((*why, *slot)), _ => None }).collect() }
    fn papers(o: &[Out]) -> Vec<Paper> { o.iter().filter_map(|x| match x { Out::Paper(p) => Some(*p), _ => None }).collect() }

    /// THE EVENT: one sell tx with a price drop >= 12% and tokens into the curve; its seller = the user of the tx's last event; a tx is
    /// judged from before its first event to after its last
    #[test]
    fn bn1_event_is_a_sell_tx_of_12pct() {
        let mut c = core(Ledger::default(), Params::default());
        let mut s = Sim::new();
        clk(&mut c, 1000);
        tx(&mut c, 1000, 1, &[s.buy_tok(1, pct(20.0))]);
        // 20% of supply out of the curve: selling 5% of supply back drops the price ~11%: no event
        tx(&mut c, 1001, 0, &[s.sell_tok(1, pct(5.0))]);
        assert_eq!(c.n.events, 0);
        // one tx of two sells (2 wallets): ~13% together: ONE event, the last event's user
        let mut s2 = Sim { v: s.v, t: s.t };
        tx(&mut c, 1002, 3, &[s2.buy_tok(2, pct(1.0))]);
        tx(&mut c, 1003, 3, &[s2.sell_tok(1, pct(5.5)), s2.sell_tok(2, pct(1.0))]);
        assert_eq!(c.n.events, 1);
        assert_eq!((c.led.pend[0].d.seller, c.led.pend[0].d.slot, c.led.pend[0].d.idx), (pk(2), 1003, 3));
        // a tx that sells and buys back more (tokens leave the curve) is no event whatever the first leg did
        let mut c = core(Ledger::default(), Params::default());
        let mut s = Sim::new();
        tx(&mut c, 1000, 1, &[s.buy_tok(1, pct(30.0))]);
        tx(&mut c, 1001, 1, &[s.sell_tok(1, pct(20.0)), s.buy_tok(1, pct(21.0))]);
        assert_eq!(c.n.events, 0);
        // the seller's bag before the tx, the tokens sold and its hold are on the event (SEER's inputs)
        tx(&mut c, 1005, 1, &[s.sell_tok(1, pct(15.0))]);
        let d = c.led.pend[0].d;
        assert_eq!((d.seller, d.hold), (pk(1), 4));
        assert!((d.bal32 - 31.0).abs() < 1e-3 && (d.sold32 - 15.0).abs() < 1e-3);
    }

    /// the status is read at each BUY that leaves the wallet >= 2% and kept until its next such buy
    #[test]
    fn bn1_status_read_at_the_buy() {
        let mut c = core(led(&[(1, 4, 3)]), Params::default());
        let mut s = Sim::new();
        clk(&mut c, 1000);
        // 1.5%: no read; then + 1% = 2.5%: read (good: 3 of 4)
        tx(&mut c, 1000, 1, &[s.buy_tok(1, pct(1.5))]);
        assert_eq!(c.n.reads, 0);
        tx(&mut c, 1000, 2, &[s.buy_tok(1, pct(1.0))]);
        assert_eq!((c.n.reads, c.n.reads_good), (1, 1));
        // its ledger gets worse (3 of 7): the status is NOT re-read without a buy
        for i in 0..3 { c.led.push(pk(1), Ev { slot: 900 + i, fl: 0, b32: 0.0, hold: -1 }); }
        tx(&mut c, 1000, 3, &[s.buy_tok(1, pct(5.0))]);      // a buy: re-read -> 3 of 7: not good any more
        assert_eq!((c.n.reads, c.n.reads_good), (2, 1));
        assert!(cands(&clk(&mut c, 1001)).is_empty());
        // wallet 2: unknown at its buy; the events it gets later do not count until it buys again
        let mut c = core(Ledger::default(), Params::default());
        let mut s = Sim::new();
        clk(&mut c, 1000);
        tx(&mut c, 1000, 1, &[s.buy_tok(2, pct(7.0))]);
        for i in 0..3 { c.led.push(pk(2), Ev { slot: 500 + i, fl: O0, b32: 0.0, hold: -1 }); }
        assert!(cands(&clk(&mut c, 1001)).is_empty(), "the status at its buy (no event then) stays");
        tx(&mut c, 1001, 1, &[s.buy_tok(2, pct(0.1))]);
        let o = clk(&mut c, 1002);
        assert_eq!(cands(&o).len(), 1, "its next buy reads the new status");
        assert_eq!((cands(&o)[0].holder, cands(&o)[0].st.counts(), cands(&o)[0].first, cands(&o)[0].read_slot), (pk(2), (3, 3), 1, 1001));
    }

    /// ON: the largest good holder (not ours) at >= hold_pct, its first buy <= first_slots old, bots >= bots_min
    #[test]
    fn bn1_on_rule() {
        let l = || led(&[(1, 3, 3), (2, 20, 13), (3, 5, 5), (0xEE, 3, 3)]);
        // 5.9% is not enough, 6% is
        let mut c = core(l(), Params::default());
        let mut s = Sim::new();
        clk(&mut c, 1000);
        tx(&mut c, 1000, 1, &[s.buy_tok(1, pct(5.9))]);
        assert!(cands(&clk(&mut c, 1001)).is_empty());
        tx(&mut c, 1001, 1, &[s.buy_tok(1, pct(0.1))]);
        let o = clk(&mut c, 1002);
        assert_eq!(cands(&o).len(), 1);
        assert!((cands(&o)[0].pct - 6.0).abs() < 1e-6);
        // a share of exactly 65% (13 of 20) is not good; our own wallet never is the holder
        let mut c = core(l(), Params::default());
        let mut s = Sim::new();
        clk(&mut c, 1000);
        tx(&mut c, 1000, 1, &[s.buy_tok(2, pct(9.0)), s.buy_tok(0xEE, pct(9.0))]);
        assert!(cands(&clk(&mut c, 1001)).is_empty());
        // the first buy's age: 60 slots is ON, 61 is OFF (the holder still holds)
        let mut c = core(l(), Params::default());
        let mut s = Sim::new();
        clk(&mut c, 1000);
        tx(&mut c, 1000, 1, &[s.buy_tok(1, pct(7.0))]);
        tx(&mut c, 1060, 1, &[s.buy_tok(9, pct(0.1))]);
        assert_eq!(cands(&clk(&mut c, 1061)).len(), 1);
        let mut c2 = core(l(), Params::default());
        let mut s = Sim::new();
        clk(&mut c2, 1000);
        tx(&mut c2, 1000, 1, &[s.buy_tok(1, pct(7.0))]);
        tx(&mut c2, 1061, 1, &[s.buy_tok(9, pct(0.1))]);
        assert!(cands(&clk(&mut c2, 1062)).is_empty());
        // the LARGEST good holder decides: an older larger one hides a younger smaller one
        let mut c = core(l(), Params::default());
        let mut s = Sim::new();
        clk(&mut c, 1000);
        tx(&mut c, 1000, 1, &[s.buy_tok(1, pct(9.0))]);
        tx(&mut c, 1100, 1, &[s.buy_tok(3, pct(7.0))]);
        assert!(cands(&clk(&mut c, 1101)).is_empty());
        // the bot depth: bots_min 1 needs a known count >= 1
        let mut c = core(l(), Params { bots_min: 1, ..Params::default() });
        let mut s = Sim::new();
        clk(&mut c, 1000);
        tx(&mut c, 1000, 1, &[s.buy_tok(1, pct(7.0))]);
        let mut o = Vec::new();
        c.clock(1001, &mut |_, _| Some(0), &mut o);
        assert!(cands(&o).is_empty());
        tx(&mut c, 1001, 1, &[s.buy_tok(9, pct(0.1))]);
        c.clock(1002, &mut |_, _| None, &mut o);
        assert!(cands(&o).is_empty());
        assert_eq!(c.n.bots_unknown, 1);
        tx(&mut c, 1002, 1, &[s.buy_tok(9, pct(0.1))]);
        c.clock(1003, &mut |m, sl| { assert_eq!((*m, sl), (pk(M), 1002)); Some(1) }, &mut o);
        assert_eq!((cands(&o).len(), cands(&o)[0].bots), (1, Some(1)));
    }

    /// the window: opens at the first ON state, stays through the holder's partial sells while it holds >= hold_pct, and ends by
    /// each reason; the cooldown after a fill; a denied state keeps one skip per reason
    #[test]
    fn bn1_window_open_stay_and_every_end() {
        let l = || led(&[(1, 3, 3)]);
        let start = |p: Params| { let mut c = core(l(), p); let mut s = Sim::new(); clk(&mut c, 1000); tx(&mut c, 1000, 4, &[s.buy_tok(1, pct(10.0))]); (c, s) };
        // open
        let (mut c, mut s) = start(Params::default());
        let o = clk(&mut c, 1001);
        assert_eq!(cands(&o).len(), 1);
        assert_eq!(c.pending(&pk(M)).map(|x| x.slot), Some(1000));
        let w = c.open(&pk(M)).unwrap();
        assert_eq!((w.id, w.open_slot, w.open_idx, w.armed_slot, w.en_slot(), w.limit, w.x.holder), (1, 1000, 4, 1001, 1010, 0.12, pk(1)));
        assert!(c.open(&pk(M)).is_none(), "one window per token");
        // stays through a partial sell (10% -> 7%): the last slot moves
        tx(&mut c, 1003, 1, &[s.sell_tok(1, pct(3.0))]);
        let o = clk(&mut c, 1004);
        assert!(matches!(o[0], Out::Stay { id: 1, en_slot: 1013, .. }));
        // "off": the holder falls under hold_pct
        tx(&mut c, 1005, 1, &[s.sell_tok(1, pct(1.5))]);
        assert_eq!(ends(&clk(&mut c, 1006)), vec![("off", 1005)]);
        assert_eq!((c.open_windows(), c.window(&pk(M)).is_none()), (0, true));
        // "lapsed": cap slots without a trade
        let (mut c, _) = start(Params::default());
        clk(&mut c, 1001); c.open(&pk(M)).unwrap();
        assert!(ends(&clk(&mut c, 1010)).is_empty(), "armed through slot 1010");
        assert_eq!(ends(&clk(&mut c, 1011)), vec![("lapsed", 1010)]);
        // "filled" + the cooldown: no window on a state at or before fill + 2
        let (mut c, mut s) = start(Params::default());
        clk(&mut c, 1001); c.open(&pk(M)).unwrap();
        let mut o = Vec::new();
        assert!(c.filled(&pk(M), 1002, &mut o));
        assert_eq!(ends(&o), vec![("filled", 1002)]);
        tx(&mut c, 1004, 1, &[s.buy_tok(9, pct(0.1))]);
        assert!(cands(&clk(&mut c, 1005)).is_empty());
        assert_eq!(c.n.cool, 1);
        tx(&mut c, 1005, 1, &[s.buy_tok(9, pct(0.1))]);
        assert_eq!(cands(&clk(&mut c, 1006)).len(), 1, "the next ON state after the cooldown");
        // "superseded" / "stopped" (the caller) and "token_gone"
        for why in ["superseded", "stopped"] {
            let (mut c, _) = start(Params::default());
            clk(&mut c, 1001); c.open(&pk(M)).unwrap();
            let mut o = Vec::new();
            if why == "stopped" { c.end_all(why, &mut o); } else { c.end(&pk(M), why, &mut o); }
            assert_eq!(ends(&o), vec![(why, 1001)]);
        }
        let (mut c, _) = start(Params::default());
        clk(&mut c, 1001); c.open(&pk(M)).unwrap();
        let mut o = Vec::new();
        c.drop_mint(&pk(M), &mut o);
        assert_eq!((ends(&o), c.tracked(&pk(M))), (vec![("token_gone", 1001)], false));
        // a denied state: one skip per reason; kept waiting it can open later; an OFF state resets it
        let (mut c, mut s) = start(Params::default());
        clk(&mut c, 1001);
        assert!(c.deny(&pk(M), "blocked_position", true));
        assert!(!c.deny(&pk(M), "blocked_position", true));
        assert!(c.pending(&pk(M)).is_some());
        assert!(c.deny(&pk(M), "overlap_armed", false));
        assert!(c.pending(&pk(M)).is_none() && c.open(&pk(M)).is_none());
        tx(&mut c, 1002, 1, &[s.buy_tok(9, pct(0.1))]);
        assert_eq!(cands(&clk(&mut c, 1003)).len(), 1);
        assert!(!c.deny(&pk(M), "overlap_armed", false), "the same reason in the same run of ON states: no second record");
        // a window keeps the values it was opened with; a change applies to the next one
        let (mut c, _) = start(Params::default());
        clk(&mut c, 1001); c.open(&pk(M)).unwrap();
        c.p = Params { cap: 3, limit: 0.2, hold_pct: 50.0, ..Params::default() };
        assert!(ends(&clk(&mut c, 1005)).is_empty(), "the open window keeps cap 10");
        assert_eq!(c.window(&pk(M)).unwrap().limit, 0.12);
        // a candidate too old to be armed when the clock jumped is not offered
        let (mut c, _) = start(Params { cap: 3, ..Params::default() });
        assert!(cands(&clk(&mut c, 1010)).is_empty());
    }

    /// the limit is a PRICE drop: a dump tx inside a window is a paper dump when its price drop >= the window's limit
    #[test]
    fn bn1_paper_limit_is_a_price_drop() {
        let mut c = core(led(&[(1, 3, 3), (5, 4, 1)]), Params::default());
        let mut s = Sim::new();
        clk(&mut c, 1000);
        tx(&mut c, 1000, 1, &[s.buy_tok(1, pct(10.0)), s.buy_tok(5, pct(22.0))]);
        clk(&mut c, 1001); c.open(&pk(M)).unwrap();
        // 4.5% of supply sold: vSOL falls ~5.6%, the price ~11.0%: under the limit
        let v0 = s.v;
        let o = tx(&mut c, 1001, 7, &[s.sell_tok(5, pct(4.5))]);
        assert!(papers(&o).is_empty());
        assert!((1.0 - s.v as f64 / v0 as f64) < 0.06);
        // 5.5% more: price drop ~12.5% (vSOL ~6.4%): a paper dump by another seller than the holder; one slot after the state: not lag-2
        let v1 = s.v;
        let o = tx(&mut c, 1001, 9, &[s.sell_tok(5, pct(5.5))]);
        let p = papers(&o);
        assert_eq!(p.len(), 1);
        assert!(p[0].drop >= 0.12 && p[0].drop < 0.14 && (1.0 - s.v as f64 / v1 as f64) < 0.07);
        assert_eq!((p[0].w, p[0].slot, p[0].idx, p[0].seller, p[0].seller_is_holder, p[0].holder, p[0].seller_n, p[0].seller_b, p[0].vpre, p[0].vpost, p[0].nth),
            (1, 1001, 9, pk(5), false, pk(1), 4, 1, v1, s.v, 1));
        // it is a SINGLE dump (this tx alone >= the limit); a try signed before the 4.5% sell of the same slot sees the two together
        assert!(p[0].single && p[0].cum_drop > 0.21 && p[0].cum_drop < 0.23, "{}", p[0].cum_drop);
        assert_eq!((p[0].behind.sells2, p[0].behind.sellers2), (2, 1));
        assert!((p[0].behind.sell_drop - p[0].drop * 100.0).abs() < 1e-9 && (p[0].behind.cum_drop - p[0].cum_drop * 100.0).abs() < 1e-6);
        assert_eq!((p[0].open_slot, p[0].st1, p[0].st2, p[0].lag2), (1000, 1000, None, false));
        assert_eq!(c.n.events, 1, "it is a ledger event too");
        // the holder's own dump two slots after the state: lag-2 caught; the window then goes OFF at the slot's end
        let o = tx(&mut c, 1002, 2, &[s.sell_tok(1, pct(10.0))]);
        let p = papers(&o);
        assert_eq!((p.len(), p[0].seller_is_holder, p[0].st2, p[0].lag2, p[0].nth), (1, true, Some(1000), true, 2));
        assert_eq!(ends(&clk(&mut c, 1003)), vec![("off", 1002)]);
        assert_eq!((c.n.papers, c.n.papers_single, c.n.papers_lag2), (2, 2, 1));
        assert!((p[0].cum_drop - p[0].drop).abs() < 1e-12, "the reference starts again after a paper: this dump stands alone");
        // no window: no paper
        let o = tx(&mut c, 1003, 2, &[s.sell_tok(5, pct(8.0))]);
        assert!(papers(&o).is_empty());
        assert_eq!(c.n.events, 3, "a ledger event all the same");
    }

    /// A SLIDE (part 4): a run of sells, none of them >= the limit, that together leave the price >= 12% under what a try signed
    /// inside the two slots saw: a would-fill of a live limit try, tagged with what it landed behind; the reference starts again
    /// after it; a drop spread over more than the tries' two slots is no fill
    #[test]
    fn bn1_paper_slide_of_small_sells() {
        let mut c = core(led(&[(1, 3, 3)]), Params::default());
        let mut s = Sim::new();
        clk(&mut c, 1000);
        tx(&mut c, 1000, 1, &[s.buy_tok(1, pct(10.0)), s.buy_tok(5, pct(8.0)), s.buy_tok(6, pct(8.0)), s.buy_tok(7, pct(8.0))]);
        clk(&mut c, 1001); c.open(&pk(M)).unwrap();
        let p0 = s.v as f64 / s.t as f64;
        // three sells of ~2.4% of supply each by three wallets (each ~6% of price), slots 1001 and 1002: the third makes it >= 12%
        assert!(papers(&tx(&mut c, 1001, 5, &[s.sell_tok(5, pct(2.4))])).is_empty());
        assert!(papers(&tx(&mut c, 1002, 1, &[s.sell_tok(6, pct(2.4))])).is_empty());
        let o = tx(&mut c, 1002, 4, &[s.sell_tok(7, pct(2.4))]);
        let p = papers(&o);
        assert_eq!(p.len(), 1, "the slide is a would-fill");
        let cum = 1.0 - (s.v as f64 / s.t as f64) / p0;
        assert!(!p[0].single && p[0].drop < 0.08 && cum >= 0.12 && (p[0].cum_drop - cum).abs() < 1e-9, "drop {} cum {} ({cum})", p[0].drop, p[0].cum_drop);
        assert_eq!((p[0].behind.sells2, p[0].behind.sellers2, p[0].seller, p[0].nth), (3, 3, pk(7), 1));
        assert!((p[0].behind.sell_drop - p[0].drop * 100.0).abs() < 1e-9 && (p[0].behind.cum_drop - cum * 100.0).abs() < 1e-6);
        assert_eq!((c.n.papers, c.n.papers_single, c.n.events), (1, 0, 0), "a slide is no ledger event");
        // the reference starts again at the paper: the next small sell is no second paper
        assert!(papers(&tx(&mut c, 1002, 6, &[s.sell_tok(5, pct(2.4))])).is_empty());
        // the same three sells spread over slots 1010, 1012, 1014: a try lives its slot + 1: none sees >= 12%
        let mut c = core(led(&[(1, 3, 3)]), Params::default());
        let mut s = Sim::new();
        clk(&mut c, 1000);
        tx(&mut c, 1000, 1, &[s.buy_tok(1, pct(10.0)), s.buy_tok(5, pct(8.0)), s.buy_tok(6, pct(8.0)), s.buy_tok(7, pct(8.0))]);
        clk(&mut c, 1001); c.open(&pk(M)).unwrap();
        for (sl, w) in [(1003u64, 5u8), (1005, 6), (1007, 7)] { clk(&mut c, sl); assert!(papers(&tx(&mut c, sl, 1, &[s.sell_tok(w, pct(2.4))])).is_empty()); }
        // a window armed AFTER the first sells does not count them: its tries were not signed yet
        let mut c = core(led(&[(1, 3, 3)]), Params { hold_pct: 9.5, ..Params::default() });
        let mut s = Sim::new();
        clk(&mut c, 1000);
        tx(&mut c, 1000, 1, &[s.buy_tok(1, pct(9.0)), s.buy_tok(5, pct(8.0)), s.buy_tok(6, pct(8.0)), s.buy_tok(7, pct(8.0))]);
        clk(&mut c, 1001);
        tx(&mut c, 1001, 1, &[s.sell_tok(5, pct(2.4))]);
        tx(&mut c, 1001, 2, &[s.sell_tok(6, pct(2.4))]);
        tx(&mut c, 1001, 3, &[s.buy_tok(1, pct(1.0))]);               // the holder reaches 10%: ON at the end of slot 1001
        clk(&mut c, 1002); c.open(&pk(M)).unwrap();
        assert!(papers(&tx(&mut c, 1002, 1, &[s.sell_tok(7, pct(2.4))])).is_empty(), "the sells before the arming are not its tries' drop");
    }

    /// a broken reserve chain (a trade the feed did not deliver): no event, no state from then on; a first trade that does not
    /// start at the initial curve likewise; a token never created is not tracked
    #[test]
    fn bn1_chain_break_and_untracked() {
        let mut c = core(led(&[(1, 3, 3)]), Params::default());
        let mut s = Sim::new();
        clk(&mut c, 1000);
        tx(&mut c, 1000, 1, &[s.buy_tok(1, pct(10.0))]);
        assert_eq!(c.full(&pk(M)), Some(true));
        clk(&mut c, 1001); c.open(&pk(M)).unwrap();
        s.buy_tok(7, pct(1.0));                                   // a trade the core never sees
        tx(&mut c, 1001, 1, &[s.buy_tok(8, pct(1.0))]);
        assert_eq!((c.full(&pk(M)), c.n.breaks), (Some(false), 1));
        tx(&mut c, 1001, 2, &[s.sell_tok(1, pct(10.0))]);
        assert_eq!(c.n.events, 0, "no event on a broken chain");
        assert_eq!(ends(&clk(&mut c, 1002)), vec![("off", 1001)], "its window ends at the slot's end");
        tx(&mut c, 1002, 1, &[s.buy_tok(1, pct(10.0))]);
        assert!(cands(&clk(&mut c, 1003)).is_empty());
        // not from the initial curve
        let mut c = core(led(&[(1, 3, 3)]), Params::default());
        let mut s = Sim { v: 40_000_000_000, t: (K / 40e9) as u64 };
        tx(&mut c, 1000, 1, &[s.buy_tok(1, pct(10.0))]);
        assert_eq!((c.full(&pk(M)), c.n.init_bad), (Some(false), 1));
        // untracked
        let mut o = Vec::new();
        c.tx(&pk(9), 1000, 1, &[Sim::new().buy_tok(1, pct(1.0))], &mut o);
        assert_eq!(c.n.untracked, 1);
        // retire keeps a token with a window, drops the others the caller no longer follows
        let mut c = core(led(&[(1, 3, 3)]), Params::default());
        let mut s = Sim::new();
        c.create(pk(M + 1));
        clk(&mut c, 1000);
        tx(&mut c, 1000, 1, &[s.buy_tok(1, pct(10.0))]);
        clk(&mut c, 1001); c.open(&pk(M)).unwrap();
        assert_eq!((c.retire(|_| false), c.tokens()), (1, 1));
    }

    /// a ledger event of this run resolves two slots later and then counts for the seller's next buy (the whole loop)
    #[test]
    fn bn1_ledger_feeds_itself() {
        let mut c = Core::new(pk(0xEE), Params::default(), Ledger::default());
        // wallet 1 dumps three tokens; each dump is bought back by the end of the next slot
        for k in 0..3u8 {
            let m = pk(100 + k);
            c.create(m);
            let mut s = Sim::new();
            let s0 = 1000 + 10 * k as u64;
            let mut o = Vec::new();
            c.clock(s0, &mut |_, _| None, &mut o);
            c.tx(&m, s0, 1, &[s.buy_tok(1, pct(10.0))], &mut o);
            c.clock(s0 + 1, &mut |_, _| None, &mut o);
            c.tx(&m, s0 + 1, 1, &[s.sell_tok(1, pct(10.0))], &mut o);
            c.clock(s0 + 2, &mut |_, _| None, &mut o);
            c.tx(&m, s0 + 2, 1, &[s.buy_tok(9, pct(4.0))], &mut o);
            c.clock(s0 + 3, &mut |_, _| None, &mut o);
            assert!(cands(&o).is_empty(), "not good yet at token {k}");
        }
        assert_eq!(c.led.look0(&pk(1), 1100), (3, 3));
        // its 4th token: good at its buy
        c.create(pk(M));
        let mut s = Sim::new();
        tx(&mut c, 1100, 1, &[s.buy_tok(1, pct(6.5))]);
        let o = clk(&mut c, 1101);
        assert_eq!((cands(&o).len(), cands(&o)[0].st.counts()), (1, (3, 3)));
    }
}
