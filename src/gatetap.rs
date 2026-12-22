// =====================================================================================================================
// dip90 PART 3: THE GATE TAP, THE PURE CORE (no clock, no I/O, no feed type). The engine glue (the feed-side tap in src/feeds, the
// main loop's matching, the sender's copy, the hot keys and records) is the lead's; the offline tool is src/bin/gate_replay.rs
// (tape side: src/tape90g.rs). All of them run THIS code.
// Research: ~/sniper-studies/sniper-family-1222/FINDINGS.md sections 2, 4, 8.1, 9(b) (code src/build_fam.py, disc.py, replay9.py; the
// lead's check lead_check/verify.py). A rotating pre-send operation ("the family") sends 10-20 tries per slot on a token before a
// dump; each try is a tx of the wallet's OWN gate program that either does nothing (untipped: a successful no-op) or fails with a
// program error (tipped: the tip is never paid).
//
// A GATE TRY, BY SHAPE ONLY (never a wallet or program list). `Shape` holds exactly the fields that BOTH the collector tape line and
// the engine's executed feed carry (tape field | feed field):
//   signers   one signer                              (len(signers)            | header.num_required_signatures)
//   named_ix  NO "Program log: Instruction: " line    (ixn == []               | meta.log_messages): no pump / token instruction ran
//   progs     the programs of the top-level AND inner instructions, as a set (progs | message.instructions + meta.inner_instructions):
//             ComputeBudget, exactly ONE program that is none of the known ones (`KNOWN_B58`), optionally System (the tip transfer),
//             and nothing else
//   NOOP      succeeded, used <= noop_cu_max CU (4,000)  (err null, cu           | meta.err none, meta.compute_units_consumed)
//             (the rule's default also asks: no System instruction; the family's untipped tries carry none: 1,884,824 of 1,884,824)
//   FAIL      InstructionError(ix, Custom(code)), used <= fail_cu_max CU (4,000), ix >= 2 (behind the ComputeBudget instructions)
//                                                       (err.InstructionError    | meta.err bytes: feeds::custom_code + byte 4)
//   cu_limit  a SetComputeUnitLimit value inside [cul_min, cul_max] (the rule's band; 0 / u32::MAX = not asked)
//                                                       (cul                     | Tx::cu_limit)
//   one token exactly ONE followed token among the tx's account keys (a pump buy names one mint; a tx naming several is not a
//             single-token gate)                        (len(mints) == 1         | the main loop's match, `Book::add_keys`)
// What only ONE side has is NOT in the rule: the instruction order and each instruction's accounts (the engine has them, the tape has
// not), so "the gate instruction carries the token's bonding curve" is read as "the tx names the token": the tape keeps a tx only
// when the mint is among its account keys; the engine matches the followed mints among the tx's account keys (as the RIVAL TAP).
//
// PER FOLLOWED TOKEN (`Snap`, Copy, fixed size: the window's lock-free copy, as psrival49::RgSnap): the gate tries of its newest
// slots in a ring of RING (40) slots: (slot, noop, fail) per slot, and its NSIG (8) newest distinct signers.
//   n(slot, span)        = tries in the `span` slots BEFORE `slot`: [slot - span, slot - 1]. A try of `slot` itself or later is
//                          never counted, whatever the ring already holds (the count read at a slot does not see later slots).
//   signers(slot, span)  = distinct signers with a try in those slots (capped at NSIG).
// THE BOOK (`Book`, the main loop's side): token -> Snap, the status counters, bounds with overflow counts, and the per-slot counts
//   the SHADOW arm reads at the end of a slot (`clock`).
// THE SHADOW RULE (design section 17; the study's replay (b) "armed the slot after >= 3 of their tries, for 3 slots") on top of
//   src/slotarm.rs: ON for a token at the end of a slot with >= min gate tries in THAT slot; the window opens for the next slot and
//   stays `hold` slots after the last ON slot. A slot with fewer tries is NOT an "off" state: the window only lapses.
// =====================================================================================================================
use crate::slotarm::{self as sa, Step, Win};
use crate::tx::Pk;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::BTreeMap;
use std::sync::LazyLock;

pub const NAME_SHADOW: &str = "SHADOW";
pub const KIND_SHADOW: &str = "sh1";

pub const SYSTEM: Pk = [0u8; 32];
pub const COMPUTE_BUDGET: Pk = crate::tx::COMPUTE_BUDGET;
/// THE KNOWN PROGRAMS: a tx that invokes one of them (besides System / ComputeBudget) is not a gate try, and none of them is "the
/// one unknown program". pump.fun, PumpSwap, pump's fee program, Mayhem, pump's router, the token programs, the associated-token
/// program, Lighthouse, the memo programs, Jupiter v6, the address-lookup-table program. (Tips are System transfers to tip ACCOUNTS:
/// no tip service of our lanes runs a program of its own in the tx.)
pub const KNOWN_B58: [&str; 15] = [
    "11111111111111111111111111111111",
    "ComputeBudget111111111111111111111111111111",
    "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P",
    "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA",
    "pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ",
    "MAyhSmzXzV1pTf7LsNkrNwkWKTo4ougAJ1PPg47MD4e",
    "6Vo3245eszAb5wuqEMw8mGdbfRUdKbHhDHP5LcaGuTAB",
    "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA",
    "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb",
    "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL",
    "L2TExMFKdjpN9kozasaurPirfHy9P8sbXoAN1qA3S95",
    "MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr",
    "Memo1UhkJRfHyvLMcVucJwxXeuD728EqVDDwQDxFMNo",
    "JUP6LkbZbjS1jKKwapdHNy74zcZ3tLUZoi5QNyVTaV4",
    "AddressLookupTab1e1111111111111111111111111",
];
pub static KNOWN: LazyLock<Vec<Pk>> = LazyLock::new(|| KNOWN_B58.iter().map(|s| crate::tx::pk(s)).collect());
/// one of the known programs
#[inline]
pub fn known(p: &Pk) -> bool { KNOWN.iter().any(|k| k == p) }

/// the invoked programs of a tx (top-level and inner instructions) as the rule reads them: a SET (the same program twice is one)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Progs {
    pub cb: bool,
    pub sys: bool,
    /// known programs other than System / ComputeBudget (pump, token, ...)
    pub known_other: u8,
    /// programs that are none of the known ones (saturating; 2 or more = not a gate try)
    pub unknown: u8,
    /// the first unknown program (the gate program when `unknown` is 1)
    pub gate: Pk,
}
impl Progs {
    #[inline]
    pub fn add(&mut self, p: &Pk) {
        if *p == COMPUTE_BUDGET { self.cb = true; return; }
        if *p == SYSTEM { self.sys = true; return; }
        if known(p) { self.known_other = self.known_other.saturating_add(1); return; }
        if self.unknown == 0 { self.gate = *p; self.unknown = 1; } else if *p != self.gate { self.unknown = self.unknown.saturating_add(1); }
    }
    pub fn of<'a>(it: impl Iterator<Item = &'a Pk>) -> Progs { let mut x = Progs::default(); for p in it { x.add(p); } x }
}

/// THE SHAPE FIELDS of one executed tx (what both the tape line and the executed feed carry)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shape {
    pub signers: u8,
    pub ok: bool,
    /// a failed tx whose error is InstructionError(ix, Custom(code)): the code; `err_ix`: the failing instruction's index
    pub custom: Option<u32>,
    pub err_ix: u8,
    /// compute units used (u32::MAX: not known)
    pub cu: u32,
    /// the ComputeBudget limit / price instructions' values (None: no such instruction)
    pub cu_limit: Option<u32>,
    pub cu_price: Option<u64>,
    /// a "Program log: Instruction: <name>" line exists (the tape's ixn is not empty)
    pub named_ix: bool,
    pub progs: Progs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind { Noop, Fail }
impl Kind { pub fn name(self) -> &'static str { match self { Kind::Noop => "noop", Kind::Fail => "fail" } } }

/// THE RULE's numbers (the defaults = the rule fixed on the study's data: `Rule::default()`; `Rule::broad()` = the design's words
/// with no band: every gate-program bot)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    /// a no-op used at most this many CU
    pub noop_cu_max: u32,
    /// a failed try used at most this many CU (u32::MAX: not asked)
    pub fail_cu_max: u32,
    /// a no-op carries no System instruction (the family's untipped tries have none; a tipped try fails)
    pub noop_no_sys: bool,
    /// the failing instruction's index is at least this (the gate sits behind the ComputeBudget instructions) and at most this
    /// (255: not asked)
    pub fail_ix_min: u8,
    pub fail_ix_max: u8,
    /// a failed try carries a System instruction (the tip transfer behind the gate: "tipped tries fail so the tip is never paid")
    pub fail_sys: bool,
    /// both a ComputeBudget limit and a price instruction
    pub need_limit_price: bool,
    /// the ComputeBudget limit inside [cul_min, cul_max] (0 / u32::MAX: not asked)
    pub cul_min: u32,
    pub cul_max: u32,
}
impl Default for Rule {
    fn default() -> Rule { Rule { noop_cu_max: 4000, fail_cu_max: 4000, noop_no_sys: true, fail_ix_min: 2, fail_ix_max: 255, fail_sys: false, need_limit_price: true, cul_min: 57_000, cul_max: 92_000 } }
}
impl Rule {
    /// the design's sentence with nothing added: ComputeBudget + one unknown program (+ System), no named instruction; a success of
    /// <= 4k CU or any Custom error
    pub fn broad() -> Rule { Rule { noop_cu_max: 4000, fail_cu_max: u32::MAX, noop_no_sys: false, fail_ix_min: 0, fail_ix_max: 255, fail_sys: false, need_limit_price: false, cul_min: 0, cul_max: u32::MAX } }
    /// the default + a failed try is a TIPPED one failing at instruction 2 or 3 (line A / line B's gate index). MEASURED: it keeps
    /// 99.65-99.94% of the family's tries and sits closer to the study's wallet tables on our real fills (474 of 512 RE-ARM fills in
    /// the same band, against 463 for the default); it leans on two more of the family's present habits
    pub fn tipped() -> Rule { Rule { fail_ix_max: 3, fail_sys: true, ..Rule::default() } }
}

/// THE CLASSIFIER: None | Noop | Fail
#[inline]
pub fn classify(s: &Shape, r: &Rule) -> Option<Kind> {
    if s.signers != 1 || s.named_ix { return None; }
    let p = &s.progs;
    if !p.cb || p.unknown != 1 || p.known_other != 0 { return None; }
    if r.need_limit_price && (s.cu_limit.is_none() || s.cu_price.is_none()) { return None; }
    if r.cul_min > 0 || r.cul_max < u32::MAX {
        match s.cu_limit { Some(l) if l >= r.cul_min && l <= r.cul_max => {} _ => return None }
    }
    if s.ok {
        if s.cu > r.noop_cu_max || (r.noop_no_sys && p.sys) { return None; }
        return Some(Kind::Noop);
    }
    s.custom?;
    if s.cu > r.fail_cu_max { return None; }
    if s.err_ix < r.fail_ix_min || s.err_ix > r.fail_ix_max { return None; }
    if r.fail_sys && !p.sys { return None; }
    Some(Kind::Fail)
}

/// a failed tx's error as the feed delivers it (the bincode TransactionError bytes) -> (Custom code, the instruction's index); None:
/// another error. (= feeds::custom_code plus the index byte; kept here so the core has no feed type)
#[inline]
pub fn custom_err(b: &[u8]) -> Option<(u32, u8)> {
    let u32_at = |i: usize| b.get(i..i + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap()));
    if u32_at(0) != Some(8) || u32_at(5) != Some(25) { return None; }
    Some((u32_at(9)?, *b.get(4)?))
}

/// THE SHAPE of one executed tx from the pieces the feed thread holds (src/feeds/grpc.rs tx_stream_item: the message header, the
/// meta's error bytes / CU / log lines, the decoded Tx's ComputeBudget values, and the program of every top-level and inner
/// instruction). Cheapest tests first; None = cannot be a gate try (more than one signer, a named instruction), so nothing else is
/// read. `programs` is only walked for a one-signer tx with no named instruction.
#[inline]
pub fn shape_of<'a>(signers: u32, err: Option<&[u8]>, cu: Option<u64>, cu_limit: Option<u32>, cu_price: Option<u64>, logs: &[String],
    programs: impl Iterator<Item = &'a Pk>) -> Option<Shape> {
    if signers != 1 { return None; }
    let (ok, custom, err_ix) = match err { None => (true, None, 0), Some(b) => match custom_err(b) { Some((c, i)) => (false, Some(c), i), None => return None } };
    if logs.iter().any(|l| l.starts_with("Program log: Instruction: ")) { return None; }
    Some(Shape { signers: 1, ok, custom, err_ix, cu: cu.map_or(u32::MAX, |c| c.min(u32::MAX as u64) as u32), cu_limit, cu_price, named_ix: false, progs: Progs::of(programs) })
}

// ---- the per-token ring -----------------------------------------------------------------------------------------------------------

/// slots covered by a token's ring (>= 32; a span larger than this reads as this)
pub const RING: usize = 40;
/// distinct signers kept per token
pub const NSIG: usize = 8;
pub const MAX_TOKENS: usize = 50_000;
/// the status record's distinct signers (capped)
pub const MAX_WALLETS: usize = 4096;
/// slots a token may wait for its per-slot report (`Book::clock`)
pub const NPEND: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cell { pub slot: u64, pub noop: u16, pub fail: u16 }
/// a signer of the token: its newest slot with a try and the distinct slot before it
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sig { pub p: u64, pub last: u64, pub prev: u64 }

/// what a read gives (the "gate" object of the records: n20, n5, w)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Read { pub n20: u32, pub n5: u32, pub w: u32 }
impl Read { pub fn json(&self) -> serde_json::Value { serde_json::json!({"n20": self.n20, "n5": self.n5, "w": self.w}) } }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Add { Ok, /// older than the ring holds: not counted
    Late, /// the slot's counter is full (65,535): not counted
    Sat }

/// A TOKEN'S GATE TRIES: the ring + the signers. Copy and fixed-size: the book's entry and the window's copy for the sender
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    /// the tap is on for this copy (false: the default copy of a window armed with the tap off: every read is 0 and means "unknown")
    pub on: bool,
    /// the newest slot with a try (0: none)
    pub newest: u64,
    pub n_sig: u8,
    pub cells: [Cell; RING],
    pub sig: [Sig; NSIG],
}
impl Default for Snap { fn default() -> Snap { Snap { on: false, newest: 0, n_sig: 0, cells: [Cell::default(); RING], sig: [Sig::default(); NSIG] } } }
impl Snap {
    /// one try of `slot` by the signer `p` (its first 8 bytes). -> (counted?, a signer was pushed out of the full list)
    pub fn add(&mut self, slot: u64, kind: Kind, p: u64) -> (Add, bool) {
        if slot == 0 || slot + (RING as u64) <= self.newest { return (Add::Late, false); }
        let c = &mut self.cells[(slot % RING as u64) as usize];
        if c.slot != slot {
            // the cell holds another slot: an older one is replaced; a NEWER one means this try is older than the ring holds
            if c.slot > slot { return (Add::Late, false); }
            *c = Cell { slot, noop: 0, fail: 0 };
        }
        let f = match kind { Kind::Noop => &mut c.noop, Kind::Fail => &mut c.fail };
        if *f == u16::MAX { return (Add::Sat, false); }
        *f += 1;
        if slot > self.newest { self.newest = slot; }
        (Add::Ok, self.add_sig(p, slot))
    }
    fn add_sig(&mut self, p: u64, slot: u64) -> bool {
        let n = self.n_sig as usize;
        if let Some(x) = self.sig[..n].iter_mut().find(|x| x.p == p) {
            if slot > x.last { x.prev = x.last; x.last = slot; } else if slot < x.last && slot > x.prev { x.prev = slot; }
            return false;
        }
        let x = Sig { p, last: slot, prev: 0 };
        if n < NSIG { self.sig[n] = x; self.n_sig += 1; return false; }
        // full: the signer seen longest ago goes (when this try is newer than it)
        if let Some((i, _)) = self.sig.iter().enumerate().min_by_key(|(_, y)| y.last) { if self.sig[i].last < slot { self.sig[i] = x; return true; } }
        false
    }
    /// (noop, fail) tries in the `span` slots before `slot`: [slot - span, slot - 1]. No lock, no allocation
    #[inline]
    pub fn nk(&self, slot: u64, span: u64) -> (u32, u32) {
        let (mut a, mut b) = (0u32, 0u32);
        let span = span.min(RING as u64);
        let mut s = slot.saturating_sub(span);
        while s < slot {
            let c = &self.cells[(s % RING as u64) as usize];
            if c.slot == s && s != 0 { a += c.noop as u32; b += c.fail as u32; }
            s += 1;
        }
        (a, b)
    }
    /// all tries in the `span` slots before `slot`
    #[inline]
    pub fn n(&self, slot: u64, span: u64) -> u32 { let (a, b) = self.nk(slot, span); a + b }
    /// (noop, fail) tries IN `slot` (the SHADOW rule's count of a complete slot)
    #[inline]
    pub fn at(&self, slot: u64) -> (u32, u32) {
        let c = &self.cells[(slot % RING as u64) as usize];
        if c.slot == slot && slot != 0 { (c.noop as u32, c.fail as u32) } else { (0, 0) }
    }
    /// distinct signers with a try in [slot - span, slot - 1] (at most NSIG)
    #[inline]
    pub fn signers(&self, slot: u64, span: u64) -> u32 {
        let lo = slot.saturating_sub(span.min(RING as u64));
        self.sig[..self.n_sig as usize].iter().filter(|x| { let t = if x.last < slot { x.last } else { x.prev }; t != 0 && t >= lo && t < slot }).count() as u32
    }
    /// the records' "gate" object at `slot`: tries in the last 20 and 5 slots, distinct signers in the last 20
    #[inline]
    pub fn read(&self, slot: u64) -> Read { Read { n20: self.n(slot, 20), n5: self.n(slot, 5), w: self.signers(slot, 20) } }
}

// ---- the book (the main loop's side) ------------------------------------------------------------------------------------------------

/// the status record's counters (`gate_tap_status`)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cnt {
    /// gate tries counted on followed tokens, by kind
    pub noop: u64, pub fail: u64,
    /// our own txs (never counted)
    pub own: u64,
    /// classified txs that name no followed token / more than one (never counted)
    pub no_tok: u64, pub multi: u64,
    /// tries older than a token's ring (dropped)
    pub late: u64,
    /// tries on a slot whose counter was full (dropped)
    pub sat: u64,
    /// tries dropped because the book was full of tokens with newer tries
    pub tok_ovf: u64,
    /// distinct signers not counted any more (the wallet set is full)
    pub wal_ovf: u64,
    /// signers pushed out of a token's full list
    pub sig_ovf: u64,
    /// slots whose per-slot report was lost (more than NPEND slots of one token waiting)
    pub pend_ovf: u64,
    /// per-slot reports made / with a late try (the slot was reported again)
    pub slots: u64, pub slots_again: u64,
}

/// a token's tries in one complete slot (`Book::clock`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlotN { pub mint: Pk, pub slot: u64, pub noop: u32, pub fail: u32 }
impl SlotN { pub fn n(&self) -> u32 { self.noop + self.fail } }

struct Tok { snap: Snap, pend: [u64; NPEND], n_pend: u8, done: u64 }

pub struct Book {
    pub user: Pk,
    pub clock: u64,
    /// the newest slot a gate try was counted in, any token (0: none yet). The filter's fail-open test: no try anywhere for a while
    /// = the feed's tries are missing, every count would read 0 (as the RIVAL GATE's "stale")
    pub newest: u64,
    toks: FxHashMap<Pk, Tok>,
    dirty: Vec<Pk>,
    wallets: FxHashSet<u64>,
    pruned: u64,
    pub n: Cnt,
}
#[inline]
pub fn sig8(p: &Pk) -> u64 { u64::from_le_bytes(p[..8].try_into().unwrap()) }
impl Book {
    /// `user`: our wallet (its txs never count)
    pub fn new(user: Pk) -> Book { Book { user, clock: 0, newest: 0, toks: FxHashMap::default(), dirty: Vec::new(), wallets: FxHashSet::default(), pruned: 0, n: Cnt::default() } }
    pub fn tokens(&self) -> usize { self.toks.len() }
    /// tokens with a try in the last RING slots before `slot`
    pub fn tokens_live(&self, slot: u64) -> usize { self.toks.values().filter(|t| t.snap.newest + RING as u64 > slot).count() }
    pub fn wallets(&self) -> usize { self.wallets.len() }

    /// ONE GATE TRY on a followed token (the caller matched the mint among the tx's account keys). -> counted?
    pub fn add(&mut self, mint: &Pk, slot: u64, kind: Kind, signer: &Pk) -> bool {
        if *signer == self.user { self.n.own += 1; return false; }
        if !self.toks.contains_key(mint) && self.toks.len() >= MAX_TOKENS {
            self.prune(slot);
            if self.toks.len() >= MAX_TOKENS { self.n.tok_ovf += 1; return false; }
        }
        let p = sig8(signer);
        let t = self.toks.entry(*mint).or_insert_with(|| Tok { snap: Snap { on: true, ..Snap::default() }, pend: [0; NPEND], n_pend: 0, done: 0 });
        let (r, pushed) = t.snap.add(slot, kind, p);
        match r { Add::Late => { self.n.late += 1; return false; } Add::Sat => { self.n.sat += 1; return false; } Add::Ok => {} }
        if pushed { self.n.sig_ovf += 1; }
        if slot > self.newest { self.newest = slot; }
        match kind { Kind::Noop => self.n.noop += 1, Kind::Fail => self.n.fail += 1 }
        if !self.wallets.contains(&p) { if self.wallets.len() < MAX_WALLETS { self.wallets.insert(p); } else { self.n.wal_ovf += 1; } }
        // the slot waits for its report at the slot clock
        let np = t.n_pend as usize;
        if !t.pend[..np].contains(&slot) {
            if np < NPEND { t.pend[np] = slot; t.n_pend += 1; if np == 0 { self.dirty.push(*mint); } } else { self.n.pend_ovf += 1; }
        }
        true
    }
    /// ONE CLASSIFIED GATE TX with its account keys (static, then the loaded ones), as the feed's tap hands it over: counted on the
    /// ONE followed token among the keys. None: ours, no followed token, more than one (`multi`), or dropped by a bound.
    pub fn add_keys(&mut self, keys: &[Pk], followed: impl Fn(&Pk) -> bool, slot: u64, kind: Kind, signer: &Pk) -> Option<Pk> {
        if *signer == self.user { self.n.own += 1; return None; }
        let mut it = keys.iter().filter(|k| followed(k));
        let Some(m) = it.next().copied() else { self.n.no_tok += 1; return None };
        if it.any(|k| *k != m) { self.n.multi += 1; return None; }
        self.add(&m, slot, kind, signer).then_some(m)
    }
    /// the token's copy for a window / a read (`on` true: the tap is on; an empty copy when the token has no try on record)
    #[inline]
    pub fn snap(&self, mint: &Pk) -> Snap { self.toks.get(mint).map_or(Snap { on: true, ..Snap::default() }, |t| t.snap) }
    /// tries in the `span` slots before `slot`
    #[inline]
    pub fn n(&self, mint: &Pk, slot: u64, span: u64) -> u32 { self.toks.get(mint).map_or(0, |t| t.snap.n(slot, span)) }
    #[inline]
    pub fn nk(&self, mint: &Pk, slot: u64, span: u64) -> (u32, u32) { self.toks.get(mint).map_or((0, 0), |t| t.snap.nk(slot, span)) }
    #[inline]
    pub fn signers(&self, mint: &Pk, slot: u64, span: u64) -> u32 { self.toks.get(mint).map_or(0, |t| t.snap.signers(slot, span)) }
    #[inline]
    pub fn read(&self, mint: &Pk, slot: u64) -> Read { self.toks.get(mint).map_or(Read::default(), |t| t.snap.read(slot)) }

    /// THE SLOT CLOCK reached `slot` (the first executed tx of a newer slot; the tap's queue drained first): every slot before it is
    /// complete. Each token's tries of a complete slot not yet reported -> `out` (oldest slot first per token). A try that arrives
    /// after its slot was reported makes the slot come again with its new count (`slots_again`).
    pub fn clock(&mut self, slot: u64, out: &mut Vec<SlotN>) {
        if slot <= self.clock { return; }
        self.clock = slot;
        if self.dirty.is_empty() { return; }
        let dirty = std::mem::take(&mut self.dirty);
        for m in dirty {
            let Some(t) = self.toks.get_mut(&m) else { continue };
            let np = t.n_pend as usize;
            let mut p = t.pend; p[..np].sort_unstable();
            let mut keep = 0usize;
            for &s in &p[..np] {
                if s >= slot { t.pend[keep] = s; keep += 1; continue; }
                let (a, b) = t.snap.at(s);
                if a + b == 0 { continue; }
                self.n.slots += 1;
                if s <= t.done { self.n.slots_again += 1; } else { t.done = s; }
                out.push(SlotN { mint: m, slot: s, noop: a, fail: b });
            }
            t.n_pend = keep as u8;
            if keep > 0 { self.dirty.push(m); }
        }
    }
    /// forget the tokens with no try in the last 2 x RING slots (called by `add` when the book is full; the caller may call it too)
    pub fn prune(&mut self, slot: u64) {
        if slot < self.pruned + 16 && self.toks.len() < MAX_TOKENS { return; }
        self.pruned = slot;
        let lo = slot.saturating_sub(2 * RING as u64);
        self.toks.retain(|_, t| t.snap.newest >= lo || t.n_pend > 0);
    }
    /// forget the tokens the caller no longer follows
    pub fn retire(&mut self, keep: impl Fn(&Pk) -> bool) -> usize {
        let n = self.toks.len();
        self.toks.retain(|m, _| keep(m));
        if self.toks.len() != n { let toks = &self.toks; self.dirty.retain(|m| toks.contains_key(m)); }
        n - self.toks.len()
    }
    /// the status record's body: {"noop", "fail", "tokens" (with a try in the ring now), "wallets" (distinct signers, capped), the
    /// dropped / overflow counts}
    pub fn status(&self, slot: u64) -> serde_json::Value {
        let c = &self.n;
        serde_json::json!({"noop": c.noop, "fail": c.fail, "tokens": self.tokens_live(slot), "tokens_held": self.toks.len(), "wallets": self.wallets.len(), "wallets_cap": MAX_WALLETS,
            "own": c.own, "no_tok": c.no_tok, "multi": c.multi, "late": c.late, "sat": c.sat, "tok_ovf": c.tok_ovf, "wal_ovf": c.wal_ovf, "sig_ovf": c.sig_ovf, "pend_ovf": c.pend_ovf, "slots": c.slots, "slots_again": c.slots_again})
    }
}

// ---- the SHADOW rule (on src/slotarm.rs) ----------------------------------------------------------------------------------------------

/// SHADOW's values (the hot keys sh1_min 1..50, sh1_hold 1..20, sh1_limit 0.05..0.50, sh1_cooldown)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShParams { pub min: u32, pub hold: u64, pub limit: f64, pub cooldown: u64 }
impl Default for ShParams { fn default() -> ShParams { ShParams { min: 3, hold: 3, limit: 0.12, cooldown: 2 } } }
impl ShParams {
    /// the design's ranges
    pub fn valid(&self) -> Result<(), &'static str> {
        if !(1..=50).contains(&self.min) { return Err("sh1_min: 1..50"); }
        if !(1..=20).contains(&self.hold) { return Err("sh1_hold: 1..20"); }
        if !(self.limit.is_finite() && (0.05..=0.50).contains(&self.limit)) { return Err("sh1_limit: 0.05..0.50"); }
        Ok(())
    }
}

/// THE RULE: the token had `n` gate tries in the complete slot `l`. n >= min = an ON state of the slot-end window (slotarm::step:
/// Cand / Cool / Stay, or a lapse before it). Fewer tries are NOT an off state: the window stays (Step::Idle = nothing changed)
/// unless it already lapsed (`hold` slots after its last ON slot).
pub fn shadow_step<X>(win: &mut Option<Win<X>>, cool: u64, l: u64, n: u32, min: u32) -> Step<X> {
    if n >= min { return sa::step(win, cool, l, true); }
    if win.as_ref().is_some_and(|w| l > w.en_slot()) {
        let w = win.take().unwrap();
        let slot = w.en_slot();
        return Step::End { win: w, why: sa::END_LAPSED, slot, then_cand: false, then_cool: false };
    }
    Step::Idle
}
/// the slot clock reached `clock`: a window past its last slot lapsed -> (the window, its last slot)
pub fn shadow_lapse<X>(win: &mut Option<Win<X>>, clock: u64) -> Option<(Win<X>, u64)> {
    if win.as_ref().is_some_and(|w| clock > w.en_slot()) { let w = win.take().unwrap(); let s = w.en_slot(); Some((w, s)) } else { None }
}
/// a new window on the ON state of slot `l`, opened when the clock is `clock` (armed for the slots clock ..= l + hold)
pub fn shadow_open<X>(id: u64, l: u64, clock: u64, p: &ShParams, x: X) -> Win<X> { sa::open(id, l, 0, clock, p.hold, p.limit, x) }

/// SHADOW's state of a token: the complete slot and its tries
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShState { pub slot: u64, pub noop: u32, pub fail: u32 }
impl ShState { pub fn n(&self) -> u32 { self.noop + self.fail } }
/// the window's own part: the values it was opened with, the tries of its first and of its newest ON slot, all ON slots' tries
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShX { pub p: ShParams, pub n_open: u32, pub n_last: u32, pub n_sum: u32 }
pub type ShWin = Win<ShX>;

#[derive(Debug)]
pub enum ShOut {
    /// an ON state with no window: answer `open` or `deny`
    Cand { mint: Pk, st: ShState },
    /// an open window's token is ON again (its last slot moved)
    Stay { mint: Pk, id: u64, st: ShState, en_slot: u64 },
    End { mint: Pk, win: ShWin, why: &'static str, slot: u64 },
}
#[derive(Clone, Debug, Default)]
pub struct ShCnt { pub states: u64, pub on: u64, pub cands: u64, pub windows: u64, pub stays: u64, pub cool: u64, pub stale: u64, pub ends: BTreeMap<&'static str, u64> }

struct ShTok { win: Option<ShWin>, cool: u64, pend: Option<ShState> }

/// THE SHADOW ARM'S WINDOWS (pure; the caller owns the gate: a `Cand` is answered with `open` or `deny`, exactly as BOUNCER's core)
pub struct ShCore {
    pub p: ShParams,
    pub clock: u64,
    toks: FxHashMap<Pk, ShTok>,
    open: FxHashSet<Pk>,
    wid: u64,
    pub n: ShCnt,
}
impl ShCore {
    pub fn new(p: ShParams) -> ShCore { ShCore { p, clock: 0, toks: FxHashMap::default(), open: FxHashSet::default(), wid: 0, n: ShCnt::default() } }
    pub fn open_windows(&self) -> usize { self.open.len() }
    pub fn window(&self, mint: &Pk) -> Option<&ShWin> { self.toks.get(mint).and_then(|t| t.win.as_ref()) }
    /// THE SLOT CLOCK reached `slot`; `states` = the tokens' tries of the slots completed by it (`Book::clock`'s output, followed
    /// tokens only). FIRST the states (an ON state of a window's last slot keeps it), THEN the windows past their last slot lapse.
    pub fn clock(&mut self, slot: u64, states: &[SlotN], out: &mut Vec<ShOut>) {
        if slot <= self.clock { return; }
        self.clock = slot;
        for s in states { self.state(&s.mint, ShState { slot: s.slot, noop: s.noop, fail: s.fail }, out); }
        if self.open.is_empty() { return; }
        let mut lapsed: Vec<(u64, Pk)> = self.open.iter().filter_map(|m| self.toks.get(m).and_then(|t| t.win.as_ref()).filter(|w| slot > w.en_slot()).map(|w| (w.en_slot(), *m))).collect();
        lapsed.sort();
        for (en, m) in lapsed { self.end_at(&m, sa::END_LAPSED, en, out); }
    }
    /// a followed token's tries in the complete slot `s.slot` (one `SlotN` of `Book::clock`; `clock` calls it)
    pub fn state(&mut self, mint: &Pk, s: ShState, out: &mut Vec<ShOut>) {
        let (def, clock) = (self.p, self.clock);
        self.n.states += 1;
        let t = self.toks.entry(*mint).or_insert(ShTok { win: None, cool: 0, pend: None });
        let min = t.win.as_ref().map_or(def.min, |w| w.x.p.min);
        let hold = t.win.as_ref().map_or(def.hold, |w| w.cap);
        let on = s.n() >= min;
        if on { self.n.on += 1; }
        // an ON state older than the window could still be armed for (a late report): it cannot open or move a window
        if on && clock > s.slot + hold { self.n.stale += 1; return; }
        let mut cand = false;
        match shadow_step(&mut t.win, t.cool, s.slot, s.n(), min) {
            Step::Idle => {}
            Step::Cool => { self.n.cool += 1; t.pend = None; }
            Step::Cand => cand = true,
            Step::Stay => {
                let w = t.win.as_mut().unwrap();
                w.x.n_last = s.n(); w.x.n_sum += s.n();
                self.n.stays += 1;
                out.push(ShOut::Stay { mint: *mint, id: w.id, st: s, en_slot: w.en_slot() });
            }
            Step::End { win, why, slot, then_cand, then_cool } => {
                self.open.remove(mint);
                *self.n.ends.entry(why).or_default() += 1;
                t.pend = None;
                out.push(ShOut::End { mint: *mint, win, why, slot });
                if then_cool { self.n.cool += 1; }
                cand = then_cand;
            }
        }
        if cand { self.n.cands += 1; t.pend = Some(s); out.push(ShOut::Cand { mint: *mint, st: s }); }
    }
    /// the token's ON state that waits for the caller's answer (None: none, or a window opened now would be past its last slot)
    pub fn pending(&self, mint: &Pk) -> Option<ShState> {
        let t = self.toks.get(mint)?;
        if t.win.is_some() { return None; }
        t.pend.filter(|s| self.clock <= s.slot + self.p.hold)
    }
    /// OPEN a window on the token's waiting ON state (the values in force now): armed from the clock's slot to state slot + hold
    pub fn open(&mut self, mint: &Pk) -> Option<ShWin> {
        let (p, clock) = (self.p, self.clock);
        let t = self.toks.get_mut(mint)?;
        if t.win.is_some() { return None; }
        let s = t.pend.take()?;
        if clock > s.slot + p.hold { return None; }
        self.wid += 1;
        let w = shadow_open(self.wid, s.slot, clock, &p, ShX { p, n_open: s.n(), n_last: s.n(), n_sum: s.n() });
        t.win = Some(w);
        self.open.insert(*mint);
        self.n.windows += 1;
        t.win.clone()
    }
    /// NOT opened (the caller's gate said no): the state is dropped; the next ON state is a candidate again
    pub fn deny(&mut self, mint: &Pk) { if let Some(t) = self.toks.get_mut(mint) { t.pend = None; } }
    fn end_at(&mut self, mint: &Pk, why: &'static str, slot: u64, out: &mut Vec<ShOut>) -> bool {
        let Some(t) = self.toks.get_mut(mint) else { return false };
        let Some(win) = t.win.take() else { return false };
        self.open.remove(mint);
        *self.n.ends.entry(why).or_default() += 1;
        out.push(ShOut::End { mint: *mint, win, why, slot });
        true
    }
    /// the caller ends the token's window ("superseded", "stopped", ...) at the clock's slot
    pub fn end(&mut self, mint: &Pk, why: &'static str, out: &mut Vec<ShOut>) -> bool { let c = self.clock; self.end_at(mint, why, c, out) }
    /// a fill at `slot`: the window ends; no new window opens on a state at or before slot + cooldown
    pub fn filled(&mut self, mint: &Pk, slot: u64, out: &mut Vec<ShOut>) -> bool {
        let cd = self.p.cooldown;
        let r = self.end_at(mint, sa::END_FILLED, slot, out);
        if let Some(t) = self.toks.get_mut(mint) { t.cool = t.cool.max(slot + cd); t.pend = None; }
        r
    }
    pub fn end_all(&mut self, why: &'static str, out: &mut Vec<ShOut>) {
        let mut v: Vec<Pk> = self.open.iter().copied().collect();
        v.sort();
        for m in v { self.end(&m, why, out); }
    }
    /// the token left the detector
    pub fn drop_mint(&mut self, mint: &Pk, out: &mut Vec<ShOut>) { self.end(mint, sa::END_GONE, out); self.toks.remove(mint); }
    /// forget the tokens with no window, no waiting state and no cooldown left
    pub fn retire(&mut self) -> usize {
        let (n, clock) = (self.toks.len(), self.clock);
        self.toks.retain(|_, t| t.win.is_some() || t.pend.is_some() || t.cool >= clock);
        n - self.toks.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pk(b: u8) -> Pk { [b; 32] }
    const GATE: u8 = 0xA1;
    fn progs(sys: bool) -> Progs { let mut v = vec![COMPUTE_BUDGET, pk(GATE)]; if sys { v.push(SYSTEM); } Progs::of(v.iter()) }
    fn noop(cu: u32, cul: u32) -> Shape { Shape { signers: 1, ok: true, custom: None, err_ix: 0, cu, cu_limit: Some(cul), cu_price: Some(28_394), named_ix: false, progs: progs(false) } }
    fn fail(cu: u32, cul: u32, ix: u8, sys: bool) -> Shape { Shape { signers: 1, ok: false, custom: Some(6001), err_ix: ix, cu, cu_limit: Some(cul), cu_price: Some(1288), named_ix: false, progs: progs(sys) } }

    #[test]
    fn gatetap_known_programs_decode() {
        assert_eq!(KNOWN.len(), KNOWN_B58.len());
        assert_eq!(KNOWN[0], SYSTEM);
        assert_eq!(KNOWN[1], COMPUTE_BUDGET);
        assert!(known(&crate::tx::pk("6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P")) && !known(&pk(GATE)));
        // every entry is a distinct 32-byte key
        let mut v = KNOWN.clone(); v.sort(); v.dedup();
        assert_eq!(v.len(), KNOWN_B58.len());
    }

    #[test]
    fn gatetap_progs_is_a_set() {
        let pump = crate::tx::pk("6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P");
        let p = Progs::of([COMPUTE_BUDGET, COMPUTE_BUDGET, pk(GATE), pk(GATE), SYSTEM].iter());
        assert_eq!((p.cb, p.sys, p.known_other, p.unknown, p.gate), (true, true, 0, 1, pk(GATE)));
        let p = Progs::of([COMPUTE_BUDGET, pk(GATE), pk(0xA2)].iter());
        assert_eq!(p.unknown, 2);
        let p = Progs::of([COMPUTE_BUDGET, pk(GATE), pump].iter());
        assert_eq!((p.unknown, p.known_other), (1, 1));
    }

    #[test]
    fn gatetap_classify_family_shapes() {
        let r = Rule::default();
        // line A untipped no-op (767-1,422 CU), line B (888-3,933 CU): limit + price, the gate, nothing else
        assert_eq!(classify(&noop(919, 62_010), &r), Some(Kind::Noop));
        assert_eq!(classify(&noop(3933, 89_760), &r), Some(Kind::Noop));
        // tipped tries fail at the gate (index 2 line A, 3 line B) with a wallet-specific Custom code; the System transfer behind it
        assert_eq!(classify(&fail(926, 60_837, 2, true), &r), Some(Kind::Fail));
        assert_eq!(classify(&fail(3286, 64_878, 3, true), &r), Some(Kind::Fail));
        // an untipped try may fail too (0.4-1.4% of line B's fails carry no System instruction)
        assert_eq!(classify(&fail(907, 63_900, 3, false), &r), Some(Kind::Fail));
        assert_eq!(Kind::Noop.name(), "noop"); assert_eq!(Kind::Fail.name(), "fail");
    }

    #[test]
    fn gatetap_classify_rejects() {
        let r = Rule::default();
        let ok = noop(919, 62_010);
        assert_eq!(classify(&Shape { signers: 2, ..ok }, &r), None, "two signers");
        assert_eq!(classify(&Shape { named_ix: true, ..ok }, &r), None, "a named instruction ran (a pump buy / sell)");
        assert_eq!(classify(&Shape { cu: 4001, ..ok }, &r), None, "a success that did something");
        assert_eq!(classify(&Shape { cu: u32::MAX, ..ok }, &r), None, "CU not known");
        assert_eq!(classify(&Shape { progs: progs(true), ..ok }, &r), None, "a no-op with a System instruction is not the family's shape");
        assert_eq!(classify(&Shape { progs: progs(true), ..ok }, &Rule::broad()), Some(Kind::Noop), "the broad rule takes it");
        assert_eq!(classify(&Shape { cu_limit: None, ..ok }, &r), None, "no limit instruction");
        assert_eq!(classify(&Shape { cu_price: None, ..ok }, &r), None, "no price instruction");
        assert_eq!(classify(&Shape { cu_limit: Some(56_999), ..ok }, &r), None);
        assert_eq!(classify(&Shape { cu_limit: Some(92_001), ..ok }, &r), None);
        assert_eq!(classify(&Shape { cu_limit: Some(396_530), ..ok }, &Rule::broad()), Some(Kind::Noop));
        // the programs: no ComputeBudget, two unknown programs, a known program (pump as a top-level instruction: our own guard shape)
        let mut p = progs(false); p.cb = false;
        assert_eq!(classify(&Shape { progs: p, ..ok }, &Rule::broad()), None);
        let mut p = progs(false); p.unknown = 2;
        assert_eq!(classify(&Shape { progs: p, ..ok }, &Rule::broad()), None);
        let mut p = progs(false); p.known_other = 1;
        assert_eq!(classify(&Shape { progs: p, ..ok }, &Rule::broad()), None);
        let mut p = progs(false); p.unknown = 0;
        assert_eq!(classify(&Shape { progs: p, ..ok }, &Rule::broad()), None, "only known programs");
        // fails: not a Custom error, too much CU, failing in a ComputeBudget instruction
        let f = fail(3286, 64_878, 3, true);
        assert_eq!(classify(&Shape { custom: None, ..f }, &Rule::broad()), None, "a failure that is not a program's Custom error");
        assert_eq!(classify(&Shape { cu: 5316, ..f }, &r), None);
        assert_eq!(classify(&Shape { cu: 5316, ..f }, &Rule::broad()), Some(Kind::Fail));
        assert_eq!(classify(&Shape { err_ix: 1, ..f }, &r), None);
        assert_eq!(classify(&Shape { err_ix: 1, cu_price: None, ..f }, &Rule::broad()), Some(Kind::Fail));
        // the tipped variant: a failed try carries the tip transfer and fails at instruction 2 or 3; no-ops as the default
        let t = Rule::tipped();
        assert_eq!(classify(&f, &t), Some(Kind::Fail));
        assert_eq!(classify(&fail(926, 60_837, 2, true), &t), Some(Kind::Fail));
        assert_eq!(classify(&fail(907, 63_900, 3, false), &t), None, "an untipped failure");
        assert_eq!(classify(&fail(1300, 60_000, 4, true), &t), None, "failing at instruction 4");
        assert_eq!(classify(&fail(1300, 60_000, 4, true), &r), Some(Kind::Fail));
        assert_eq!(classify(&ok, &t), Some(Kind::Noop));
    }

    #[test]
    fn gatetap_custom_err_bytes() {
        // bincode TransactionError::InstructionError(3, InstructionError::Custom(6001))
        let mut b = Vec::new();
        b.extend_from_slice(&8u32.to_le_bytes()); b.push(3); b.extend_from_slice(&25u32.to_le_bytes()); b.extend_from_slice(&6001u32.to_le_bytes());
        assert_eq!(custom_err(&b), Some((6001, 3)));
        assert_eq!(custom_err(&b), crate::feeds::custom_code(&b).map(|c| (c, 3)), "the feed's own decoder agrees");
        // InstructionError(2, ProgramFailedToComplete) and another TransactionError: not Custom
        let mut c = Vec::new();
        c.extend_from_slice(&8u32.to_le_bytes()); c.push(2); c.extend_from_slice(&44u32.to_le_bytes());
        assert_eq!(custom_err(&c), None);
        assert_eq!(custom_err(&6u32.to_le_bytes()), None);
        assert_eq!(custom_err(&[]), None);
    }

    #[test]
    fn gatetap_shape_of_feed_pieces() {
        let logs = |v: &[&str]| -> Vec<String> { v.iter().map(|s| s.to_string()).collect() };
        let quiet = logs(&["Program ComputeBudget111111111111111111111111111111 invoke [1]", "Program ComputeBudget111111111111111111111111111111 success", "Program log: skip"]);
        let ps = [COMPUTE_BUDGET, COMPUTE_BUDGET, pk(GATE)];
        let s = shape_of(1, None, Some(919), Some(62_010), Some(26_250), &quiet, ps.iter()).unwrap();
        assert_eq!(classify(&s, &Rule::default()), Some(Kind::Noop));
        assert_eq!((s.cu, s.progs.unknown, s.progs.gate), (919, 1, pk(GATE)));
        // a failed try
        let mut e = Vec::new();
        e.extend_from_slice(&8u32.to_le_bytes()); e.push(2); e.extend_from_slice(&25u32.to_le_bytes()); e.extend_from_slice(&1_448_083_472u32.to_le_bytes());
        let pf = [COMPUTE_BUDGET, pk(GATE), SYSTEM];
        let f = shape_of(1, Some(&e), Some(926), Some(60_837), Some(1753), &quiet, pf.iter()).unwrap();
        assert_eq!((f.ok, f.custom, f.err_ix, f.progs.sys), (false, Some(1_448_083_472), 2, true));
        assert_eq!(classify(&f, &Rule::default()), Some(Kind::Fail));
        // early outs: two signers; a named instruction; a non-Custom error
        assert!(shape_of(2, None, Some(919), Some(62_010), Some(1), &quiet, ps.iter()).is_none());
        let named = logs(&["Program log: Instruction: Buy"]);
        assert!(shape_of(1, None, Some(919), Some(62_010), Some(1), &named, ps.iter()).is_none());
        assert!(shape_of(1, Some(&6u32.to_le_bytes()), Some(919), Some(62_010), Some(1), &quiet, ps.iter()).is_none());
        // CU not delivered: never a no-op
        let u = shape_of(1, None, None, Some(62_010), Some(1), &quiet, ps.iter()).unwrap();
        assert_eq!(classify(&u, &Rule::default()), None);
    }

    #[test]
    fn gatetap_snap_is_copy_and_small() {
        fn is_copy<T: Copy>() {}
        is_copy::<Snap>(); is_copy::<Read>(); is_copy::<Shape>();
        assert!(std::mem::size_of::<Snap>() <= 1024, "{}", std::mem::size_of::<Snap>());
        assert!(RING >= 32);
    }

    #[test]
    fn gatetap_ring_counts_only_earlier_slots() {
        let mut s = Snap::default();
        for _ in 0..7 { s.add(100, Kind::Noop, 1); }
        for _ in 0..3 { s.add(100, Kind::Fail, 1); }
        for _ in 0..5 { s.add(101, Kind::Fail, 2); }
        // the records' object, read when the clock is at 102 (the signers keep their two newest slots: a read is made in time)
        assert_eq!(s.read(102), Read { n20: 15, n5: 15, w: 2 });
        assert_eq!(s.read(102).json(), serde_json::json!({"n20": 15, "n5": 15, "w": 2}));
        s.add(119, Kind::Noop, 1);
        s.add(121, Kind::Noop, 1);
        assert_eq!(s.newest, 121);
        // a read AT a slot never includes that slot or later ones
        assert_eq!(s.n(100, 20), 0);
        assert_eq!(s.n(101, 20), 10);
        assert_eq!(s.nk(101, 20), (7, 3));
        assert_eq!(s.n(102, 20), 15);
        assert_eq!(s.n(120, 20), 16, "slots 100..119");
        assert_eq!(s.n(121, 20), 6, "slots 101..120: slot 100 fell out, 121 is not before 121");
        assert_eq!(s.n(122, 20), 2, "slots 102..121");
        assert_eq!(s.n(121, 5), 1);
        assert_eq!(s.n(102, 1), 5);
        assert_eq!(s.at(100), (7, 3)); assert_eq!(s.at(101), (0, 5)); assert_eq!(s.at(102), (0, 0));
        // an empty copy reads 0 everywhere (slot 0 cells are never a match)
        let e = Snap::default();
        assert_eq!((e.n(5, 20), e.n(1_000, 40), e.signers(1_000, 20), e.at(0)), (0, 0, 0, (0, 0)));
    }

    #[test]
    fn gatetap_ring_wraps_and_drops_late() {
        let mut s = Snap::default();
        assert_eq!(s.add(1000, Kind::Noop, 1).0, Add::Ok);
        // RING slots later the same cell is reused: the old slot is gone
        assert_eq!(s.add(1000 + RING as u64, Kind::Fail, 1).0, Add::Ok);
        assert_eq!(s.at(1000), (0, 0));
        assert_eq!(s.at(1000 + RING as u64), (0, 1));
        // a try older than the ring holds is dropped; one inside the ring but out of order is counted
        assert_eq!(s.add(1000, Kind::Noop, 1).0, Add::Late);
        assert_eq!(s.add(999, Kind::Noop, 1).0, Add::Late);
        assert_eq!(s.add(1000 + RING as u64 - 1, Kind::Noop, 1).0, Add::Ok);
        assert_eq!(s.add(1001, Kind::Noop, 1).0, Add::Ok, "the oldest slot the ring still holds");
        assert_eq!(s.n(1000 + RING as u64 + 1, RING as u64), 3);
        // a span above the ring reads as the ring
        assert_eq!(s.n(1000 + RING as u64 + 1, 500), 3);
        // the per-slot counter saturates (counted by the book as `sat`)
        let mut t = Snap::default();
        for _ in 0..u16::MAX { assert_eq!(t.add(7, Kind::Noop, 1).0, Add::Ok); }
        assert_eq!(t.add(7, Kind::Noop, 1).0, Add::Sat);
        assert_eq!(t.add(7, Kind::Fail, 1).0, Add::Ok);
        assert_eq!(t.n(8, 1), u16::MAX as u32 + 1);
        assert_eq!(t.add(0, Kind::Noop, 1).0, Add::Late, "slot 0 is never stored");
    }

    #[test]
    fn gatetap_signers_distinct_capped() {
        let mut s = Snap::default();
        s.add(100, Kind::Noop, 11); s.add(100, Kind::Noop, 11); s.add(101, Kind::Fail, 12); s.add(103, Kind::Fail, 11);
        assert_eq!(s.signers(104, 20), 2);
        assert_eq!(s.signers(103, 20), 2, "signer 11's try AT 103 is not before 103: its slot before (100) counts");
        assert_eq!(s.signers(101, 20), 1);
        assert_eq!(s.signers(100, 20), 0);
        assert_eq!(s.signers(124, 20), 0, "all older than the span");
        assert_eq!(s.signers(123, 20), 1);
        // the list is full at NSIG: the signer seen longest ago goes
        let mut t = Snap::default();
        for k in 0..NSIG as u64 { assert!(!t.add(200 + k, Kind::Noop, 50 + k).1); }
        assert_eq!(t.signers(200 + NSIG as u64, 500), NSIG as u32);
        assert!(t.add(220, Kind::Noop, 99).1, "pushed one out");
        assert_eq!(t.n_sig as usize, NSIG);
        assert!(t.sig.iter().any(|x| x.p == 99) && !t.sig.iter().any(|x| x.p == 50));
    }

    #[test]
    fn gatetap_book_counts_bounds_and_own() {
        let mut b = Book::new(pk(0xEE));
        let m = pk(1);
        assert!(b.add(&m, 100, Kind::Noop, &pk(7)));
        assert!(b.add(&m, 100, Kind::Fail, &pk(7)));
        assert!(b.add(&m, 101, Kind::Fail, &pk(8)));
        assert!(!b.add(&m, 101, Kind::Fail, &pk(0xEE)), "our own tx never counts");
        assert!(!b.add(&m, 50, Kind::Fail, &pk(8)), "older than the ring");
        assert_eq!((b.n.noop, b.n.fail, b.n.own, b.n.late, b.newest), (1, 2, 1, 1, 101));
        assert_eq!((b.n(&m, 102, 20), b.nk(&m, 102, 20), b.signers(&m, 102, 20)), (3, (1, 2), 2));
        assert_eq!(b.n(&m, 101, 20), 2);
        assert_eq!(b.read(&m, 102), Read { n20: 3, n5: 3, w: 2 });
        assert_eq!((b.n(&pk(2), 102, 20), b.read(&pk(2), 102)), (0, Read::default()), "a token with no try");
        assert!(b.snap(&m).on && b.snap(&pk(2)).on && !Snap::default().on);
        assert_eq!(b.snap(&m).n(102, 20), 3);
        assert_eq!((b.tokens(), b.tokens_live(102), b.tokens_live(101 + RING as u64), b.wallets()), (1, 1, 0, 2));
        let st = b.status(102);
        assert_eq!((st["noop"].as_u64(), st["fail"].as_u64(), st["tokens"].as_u64(), st["wallets"].as_u64(), st["own"].as_u64(), st["late"].as_u64()), (Some(1), Some(2), Some(1), Some(2), Some(1), Some(1)));
        // a classified tx with its keys: the ONE followed token among them; none / several are counted and dropped
        let keys = [pk(7), pk(0x51), m, pk(0x52), m];
        assert_eq!(b.add_keys(&keys, |k| *k == m, 101, Kind::Noop, &pk(7)), Some(m));
        assert_eq!(b.add_keys(&keys, |k| *k == pk(0x99), 101, Kind::Noop, &pk(7)), None);
        assert_eq!(b.add_keys(&keys, |k| *k == m || *k == pk(0x52), 101, Kind::Noop, &pk(7)), None);
        assert_eq!(b.add_keys(&keys, |k| *k == m, 101, Kind::Noop, &pk(0xEE)), None);
        assert_eq!((b.n.noop, b.n.no_tok, b.n.multi, b.n.own, b.n(&m, 102, 20)), (2, 1, 1, 2, 4));
        // retire: the caller's followed test
        assert_eq!(b.retire(|k| *k != m), 1);
        assert_eq!(b.tokens(), 0);
        // prune: tokens with no try in the last 2 x RING slots go
        let mut c = Book::new(pk(0xEE));
        c.add(&pk(1), 100, Kind::Noop, &pk(7)); c.add(&pk(2), 300, Kind::Noop, &pk(7));
        let mut o = Vec::new(); c.clock(301, &mut o);
        c.prune(300);
        assert_eq!(c.tokens(), 1);
        assert_eq!(c.n(&pk(2), 301, 20), 1);
    }

    #[test]
    fn gatetap_book_slot_clock_reports_complete_slots() {
        let mut b = Book::new(pk(0xEE));
        let (m1, m2) = (pk(1), pk(2));
        let mut out = Vec::new();
        for _ in 0..3 { b.add(&m1, 100, Kind::Noop, &pk(7)); }
        b.add(&m2, 100, Kind::Fail, &pk(7));
        // the clock still at 100: nothing is complete
        b.clock(100, &mut out);
        assert!(out.is_empty());
        b.add(&m1, 101, Kind::Fail, &pk(7));
        // the clock reaches 101: slot 100 is complete for both tokens; slot 101 waits
        b.clock(101, &mut out);
        out.sort_by_key(|x| (x.mint, x.slot));
        assert_eq!(out, vec![SlotN { mint: m1, slot: 100, noop: 3, fail: 0 }, SlotN { mint: m2, slot: 100, noop: 0, fail: 1 }]);
        assert_eq!(out[0].n(), 3);
        out.clear();
        b.clock(101, &mut out);
        assert!(out.is_empty(), "the same clock: nothing twice");
        // a jump of the clock: slot 101 comes out once
        b.clock(105, &mut out);
        assert_eq!(out, vec![SlotN { mint: m1, slot: 101, noop: 0, fail: 1 }]);
        out.clear();
        // a LATE try of an already reported slot: the slot comes again with its new count
        b.add(&m1, 101, Kind::Fail, &pk(7));
        b.clock(106, &mut out);
        assert_eq!(out, vec![SlotN { mint: m1, slot: 101, noop: 0, fail: 2 }]);
        assert_eq!((b.n.slots, b.n.slots_again), (4, 1));
        // more than NPEND slots of one token waiting: the overflow is counted, the tries themselves are all in the ring
        let mut c = Book::new(pk(0xEE));
        for s in 0..(NPEND as u64 + 2) { c.add(&m1, 200 + s, Kind::Noop, &pk(7)); }
        assert_eq!(c.n.pend_ovf, 2);
        assert_eq!(c.n(&m1, 200 + NPEND as u64 + 2, 500), NPEND as u32 + 2);
    }

    #[test]
    fn gatetap_shadow_rule_on_slotarm() {
        let p = ShParams::default();
        assert_eq!((p.min, p.hold), (3, 3));
        let mut w: Option<Win<()>> = None;
        // fewer than min tries: nothing; min tries: a candidate
        assert_eq!(shadow_step(&mut w, 0, 100, 2, p.min), Step::Idle);
        assert_eq!(shadow_step(&mut w, 0, 100, 3, p.min), Step::Cand);
        // opened when the clock is 101: armed for the next slot .. hold slots after the ON slot
        w = Some(shadow_open(1, 100, 101, &p, ()));
        assert_eq!((w.as_ref().unwrap().armed_slot, w.as_ref().unwrap().en_slot()), (101, 103));
        // a slot with fewer tries is NOT an off state: the window stays
        assert_eq!(shadow_step(&mut w, 0, 101, 1, p.min), Step::Idle);
        assert!(w.is_some());
        // an ON slot moves the last slot (hold slots after the LAST ON slot)
        assert_eq!(shadow_step(&mut w, 0, 102, 5, p.min), Step::Stay);
        assert_eq!(w.as_ref().unwrap().en_slot(), 105);
        // the clock: armed through 105, lapsed at 106
        assert!(shadow_lapse(&mut w, 105).is_none());
        let (old, en) = shadow_lapse(&mut w, 106).unwrap();
        assert_eq!((old.id, en, old.states), (1, 105, 2));
        assert!(w.is_none());
        // a state after the lapse (the clock did not run first): lapsed, then a candidate when ON / nothing when not
        let mut a = Some(shadow_open(2, 200, 201, &p, ()));
        match shadow_step(&mut a, 0, 210, 4, p.min) { Step::End { why, slot, then_cand, .. } => assert_eq!((why, slot, then_cand), (sa::END_LAPSED, 203, true)), x => panic!("{x:?}") }
        let mut c = Some(shadow_open(3, 200, 201, &p, ()));
        match shadow_step(&mut c, 0, 210, 1, p.min) { Step::End { why, slot, then_cand, .. } => assert_eq!((why, slot, then_cand), (sa::END_LAPSED, 203, false)), x => panic!("{x:?}") }
        // the cooldown after a fill
        let mut n: Option<Win<()>> = None;
        assert_eq!(shadow_step(&mut n, 300, 300, 9, p.min), Step::Cool);
        assert_eq!(shadow_step(&mut n, 300, 301, 9, p.min), Step::Cand);
        // the ranges of the keys
        assert!(ShParams::default().valid().is_ok());
        assert!(ShParams { min: 0, ..p }.valid().is_err() && ShParams { min: 51, ..p }.valid().is_err());
        assert!(ShParams { hold: 0, ..p }.valid().is_err() && ShParams { hold: 21, ..p }.valid().is_err());
        assert!(ShParams { limit: 0.04, ..p }.valid().is_err() && ShParams { limit: 0.51, ..p }.valid().is_err() && ShParams { limit: 0.085, ..p }.valid().is_ok());
    }

    #[test]
    fn gatetap_shadow_core_windows() {
        let m = pk(1);
        let st = |slot: u64, n: u32| ShState { slot, noop: n, fail: 0 };
        let sn = |slot: u64, n: u32| SlotN { mint: m, slot, noop: n, fail: 0 };
        let mut c = ShCore::new(ShParams::default());
        let mut o = Vec::new();
        // slot 100 had 2 tries: nothing. slot 101 had 3: a candidate at the clock 102, opened: armed 102..104
        c.clock(101, &[sn(100, 2)], &mut o);
        assert!(o.is_empty());
        c.clock(102, &[sn(101, 3)], &mut o);
        assert!(matches!(o[..], [ShOut::Cand { st: ShState { slot: 101, .. }, .. }]));
        assert_eq!(c.pending(&m), Some(st(101, 3)));
        let w = c.open(&m).unwrap();
        assert_eq!((w.open_slot, w.armed_slot, w.en_slot(), w.cap, w.x.n_open), (101, 102, 104, 3, 3));
        assert!(c.open(&m).is_none() && c.pending(&m).is_none());
        o.clear();
        // slot 102 had 1 try (no state change), slot 103 had 12: the window stays, its last slot moves to 106
        c.clock(103, &[sn(102, 1)], &mut o);
        assert!(o.is_empty());
        c.clock(104, &[sn(103, 12)], &mut o);
        assert!(matches!(o[..], [ShOut::Stay { en_slot: 106, .. }]));
        assert_eq!(c.window(&m).unwrap().x.n_sum, 15);
        o.clear();
        // no more ON slots: lapsed when the clock passes 106
        c.clock(106, &[], &mut o);
        assert!(o.is_empty());
        c.clock(107, &[], &mut o);
        match &o[..] { [ShOut::End { why, slot, win, .. }] => assert_eq!((*why, *slot, win.states, win.last_on), (sa::END_LAPSED, 106, 2, 103)), x => panic!("{x:?}") }
        assert_eq!((c.open_windows(), c.n.windows, c.n.ends.get(sa::END_LAPSED).copied()), (0, 1, Some(1)));
        o.clear();
        // a fill: the window ends, the cooldown (2 slots) holds the next ON state back, the one after is a candidate
        c.clock(111, &[sn(110, 5)], &mut o);
        c.open(&m).unwrap();
        o.clear();
        assert!(c.filled(&m, 111, &mut o));
        assert!(matches!(o[..], [ShOut::End { why: sa::END_FILLED, slot: 111, .. }]));
        o.clear();
        c.clock(114, &[sn(113, 5)], &mut o);
        assert!(o.is_empty() && c.n.cool == 1, "an ON state inside the cooldown");
        c.clock(115, &[sn(114, 5)], &mut o);
        assert!(matches!(o[..], [ShOut::Cand { .. }]));
        // denied: dropped; superseded / stopped by the caller; a late state cannot open a window that would be past its last slot
        c.deny(&m);
        assert!(c.pending(&m).is_none() && c.open(&m).is_none());
        o.clear();
        c.clock(121, &[sn(120, 4)], &mut o); c.open(&m).unwrap();
        o.clear();
        assert!(c.end(&m, sa::END_SUPERSEDED, &mut o));
        assert!(matches!(o[..], [ShOut::End { why: sa::END_SUPERSEDED, slot: 121, .. }]));
        o.clear();
        c.clock(200, &[sn(150, 9)], &mut o);
        assert!(o.is_empty() && c.n.stale == 1);
        // an ON state of the window's LAST armed slot keeps it (the states are read before the lapses)
        c.clock(251, &[sn(250, 3)], &mut o); c.open(&m).unwrap();
        o.clear();
        c.clock(254, &[sn(253, 3)], &mut o);
        assert!(matches!(o[..], [ShOut::Stay { en_slot: 256, .. }]), "253 = 250 + hold: still armed, renewed to 256");
        o.clear();
        c.clock(257, &[], &mut o);
        assert!(matches!(o[..], [ShOut::End { why: sa::END_LAPSED, slot: 256, .. }]));
        o.clear();
        // a window keeps the values it was opened with
        c.clock(301, &[sn(300, 3)], &mut o); c.open(&m).unwrap();
        c.p = ShParams { min: 10, hold: 1, ..ShParams::default() };
        o.clear();
        c.clock(302, &[sn(301, 3)], &mut o);
        assert!(matches!(o[..], [ShOut::Stay { en_slot: 304, .. }]), "min 3 and hold 3 of the open window, not the new 10 / 1");
        o.clear();
        c.drop_mint(&m, &mut o);
        assert!(matches!(o[..], [ShOut::End { why: sa::END_GONE, .. }]));
        assert_eq!(c.retire(), 0);
    }
}
