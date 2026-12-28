// =====================================================================================================================
// dip100 SELLER (sl1): THE CORE, pure (no clock, no I/O, no feed type). A port of agent YOUNG's src/young.cpp (~/sniper-studies/
// sniper-onearm-1225/young; its frozen SPEC.md), the version WITHOUT rivals' tries: 118 inputs of the coin + 25 of the named holder.
//
// WHAT IT DOES  From the successful curve trades of all coins it keeps, per WALLET, what he did on young coins (`Ws`, 21 numbers, never
//   reset: the start file brings weeks of them) and, per COIN not older than 300 slots, its curve, its last 32 slots and every buyer's
//   bag. `close(t)` = the END of slot t: the slot's trades in chain order, the outcomes that are known by now, then for every live coin the
//   (up to) three largest bags not ours whose full sale moves the price >= 4%: the inputs and the model's score for LANDING SLOT t + 2.
// THE STUDY'S RULES KEPT  coins: standard curve (vsol x vtok = 3.219e25), not Mayhem, born on the tape (first trade starts from 30 SOL), landing
//   slot 3..300 after the create, 31.3 <= vsol < 114.9, last trade <= 20 slots old. Wallet = the first 8 bytes of its address. A wallet's record grows
//   only from coins inside those 300 slots. f32 / f64 are used exactly where the C++ uses float / double (the golden test compares inputs).
// WHAT IS KNOWN LATE  follow-up of a buy: 10 slots; of a dump >= 8%: 1 and 10 slots; a creator's coin: its top 100 slots after the create;
//   what buying behind a holder's sale paid at our landing place (u_r1, u_r10, u_rn): 30 slots after the decision slot.
// DIFFERENCES to the C++ that a live stream forces (all counted): a curve that breaks the invariant is dropped from that trade on (the study
//   leaves such a coin out as a whole, which needs the future); a trade that arrives after its slot was closed counts in the next slot; one that
//   is older than a trade already taken is left out.
// =====================================================================================================================
use crate::seller_model::{Model, Pv, NC, NF, NH};
use crate::tx::Pk;
use rustc_hash::{FxHashMap, FxHashSet};

pub const KC: f64 = 30e9 * 1.073e15;
const SPEND: f64 = 0.49e9;
pub(crate) const NQ: usize = 13;
/// our landing places behind the sale: >= 0 the same slot, that many txs behind; < 0 the next slot, at that index
pub(crate) const QQ: [i32; NQ] = [3, 7, 12, 18, 26, 40, 60, 85, 130, 220, 350, -60, -200];
/// how often each (by the sale's fee: <= 80k, <= 400k, more), as measured; scaled to 1 in `h4()`
const H4: [[f64; NQ]; 3] = [[0.021, 0.083, 0.08, 0.107, 0.11, 0.126, 0.078, 0.043, 0.063, 0.086, 0.05, 0.099, 0.055],
    [0.02, 0.06, 0.074, 0.108, 0.148, 0.151, 0.075, 0.05, 0.061, 0.058, 0.046, 0.093, 0.056], [0.023, 0.048, 0.05, 0.087, 0.145, 0.17, 0.107, 0.069, 0.044, 0.056, 0.047, 0.081, 0.073]];
/// a coin's last scored landing slot after its create, the curve band, the quiet limit, the top holders looked at
pub const AGE_MAX: u32 = 300;
pub const AGE_MIN: u32 = 3;
pub const V_LO: f64 = 31.3e9;
pub const V_HI: f64 = 114.9e9;
pub const QUIET: u32 = 20;
pub const XD_MIN: f64 = 0.04;
const BAG_MIN: f64 = 5e11;
/// slots until a holder's sale has its value (the longest hold 25 + the landing), and until a coin can leave the memory
const D6: u32 = 30;
const RINGN: usize = 256;
/// more slots than this without one trade of any coin, or a jump of the clock: the coins are forgotten (their bags would be wrong)
pub const GAP_MAX: u32 = 300;

#[inline]
pub fn id8(p: &Pk) -> u64 { let k = u64::from_le_bytes(p[..8].try_into().unwrap()); if k == 0 { 1 } else { k } }
fn h4() -> [[f64; NQ]; 3] { let mut h = H4; for r in &mut h { let t: f64 = r.iter().fold(0.0, |a, b| a + b); for x in r.iter_mut() { *x /= t; } } h }

/// the 143 inputs' names, in the model's order
pub fn input_names() -> Vec<&'static str> {
    const C: [&str; 62] = ["age", "v", "ret1", "ret2", "ret3", "ret5", "ret10", "ret30", "dd", "pkage", "ltage", "pk", "b1", "b3", "b10", "b30", "s1", "s3", "s10", "s30", "nb1", "nb3", "nb10", "nb30", "ns1", "ns3", "ns10", "ns30",
        "nw3", "nw10", "nw30", "bq3", "bq10", "bq30", "mxb", "mxba", "nbt", "nst", "nh", "htot", "hhi", "top10", "bun", "bun0", "nbun", "cre", "cresold", "due", "inp", "avmu", "kb1", "kw", "good", "ngood", "badh", "cr_n", "cr_mx",
        "cr_b1", "cr_nd", "cr_hold", "cr_mult", "cr_pnl"];
    const H: [&str; 51] = ["h1_sh", "h1_xd", "h1_mu", "h1_held", "h1_ns", "h1_mh", "h1_hr", "h1_mm", "h1_mr", "h1_nd", "h1_b1", "h1_b10", "h1_pnl", "h1_bun", "h1_cre", "h1_lb", "h1_sold", "h2_sh", "h2_xd", "h2_mu", "h2_held", "h2_ns",
        "h2_mh", "h2_hr", "h2_mm", "h2_mr", "h2_nd", "h2_b1", "h2_b10", "h2_pnl", "h2_bun", "h2_cre", "h2_lb", "h2_sold", "h3_sh", "h3_xd", "h3_mu", "h3_held", "h3_ns", "h3_mh", "h3_hr", "h3_mm", "h3_mr", "h3_nd", "h3_b1",
        "h3_b10", "h3_pnl", "h3_bun", "h3_cre", "h3_lb", "h3_sold"];
    const D: [&str; 5] = ["nd", "db1", "lda", "lds", "ldr"];
    const U: [&str; NH] = ["u_rank", "u_sh", "u_xd", "u_mu", "u_held", "u_ns", "u_mh", "u_hr", "u_mm", "u_mr", "u_nd", "u_b1", "u_b10", "u_pnl", "u_bun", "u_cre", "u_lb", "u_sold", "u_nu", "u_r1", "u_r10", "u_rn", "u_fr", "u_nbuyc", "u_fol"];
    C.iter().chain(&H).chain(&D).chain(&U).copied().collect()
}

#[path = "seller_golden.rs"]
pub mod golden;
/// dip111: SELLER2's inputs on top of this core (the others' tries, the second score)
#[path = "seller2.rs"]
pub mod two;

// ---------------------------------------------------------------------------------------------------------------- the wallets' records
/// what a wallet did on young coins (the C++'s WS without the tries; `nfr` there is always `nsold`)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Ws {
    pub nbuyc: f32, pub nsold: f32, pub shold: f32, pub smult: f32, pub pnl: f32, pub nclose: f32, pub nfol: f32, pub sfol: f32, pub nd: f32, pub sb1: f32, pub sb10: f32, pub nb1: f32, pub nb10: f32, pub ncre: f32,
    pub scremax: f32, pub ncremax: f32, pub usf: f32, pub us1: f32, pub us10: f32, pub usn: f32, pub nu: f32, pub sfr: f32,
}
pub const WSN: usize = 22;
impl Ws {
    pub fn to_arr(&self) -> [f32; WSN] {
        [self.nbuyc, self.nsold, self.shold, self.smult, self.pnl, self.nclose, self.nfol, self.sfol, self.nd, self.sb1, self.sb10, self.nb1, self.nb10, self.ncre, self.scremax, self.ncremax, self.usf, self.us1, self.us10, self.usn, self.nu, self.sfr]
    }
    pub fn from_arr(a: &[f32; WSN]) -> Ws {
        Ws { nbuyc: a[0], nsold: a[1], shold: a[2], smult: a[3], pnl: a[4], nclose: a[5], nfol: a[6], sfol: a[7], nd: a[8], sb1: a[9], sb10: a[10], nb1: a[11], nb10: a[12], ncre: a[13], scremax: a[14], ncremax: a[15], usf: a[16],
            us1: a[17], us10: a[18], usn: a[19], nu: a[20], sfr: a[21] }
    }
    pub fn is_empty(&self) -> bool { *self == Ws::default() }
}
const CH: usize = 1 << 15;
/// wallet key -> a fixed number -> its record. Records sit in blocks (a grown table never copies them); the index table is made big enough at load
#[derive(Clone)]
pub struct Wallets { tab: Vec<u32>, mask: usize, keys: Vec<Vec<u64>>, w: Vec<Vec<Ws>>, n: usize, pub grown: u32 }
impl Wallets {
    /// room for `n` wallets without growing the index
    pub fn new(n: usize) -> Wallets {
        let c = (n.max(1024) * 3 / 2).next_power_of_two();
        let mut s = Wallets { tab: vec![0; c], mask: c - 1, keys: Vec::new(), w: Vec::new(), n: 0, grown: 0 };
        s.push(0); // number 0 = nobody
        s
    }
    fn push(&mut self, k: u64) -> u32 {
        if self.n % CH == 0 { self.keys.push(Vec::with_capacity(CH)); self.w.push(Vec::with_capacity(CH)); }
        self.keys.last_mut().unwrap().push(k); self.w.last_mut().unwrap().push(Ws::default());
        self.n += 1;
        (self.n - 1) as u32
    }
    #[inline]
    fn at(&self, k: u64) -> usize { ((k.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 20) as usize) & self.mask }
    #[inline]
    pub fn key(&self, g: u32) -> u64 { let g = g as usize; self.keys[g / CH][g % CH] }
    #[inline]
    pub fn get(&self, g: u32) -> &Ws { let g = g as usize; &self.w[g / CH][g % CH] }
    #[inline]
    pub fn mt(&mut self, g: u32) -> &mut Ws { let g = g as usize; &mut self.w[g / CH][g % CH] }
    pub fn find(&self, k: u64) -> Option<u32> {
        let mut p = self.at(k);
        loop { let g = self.tab[p]; if g == 0 { return None; } if self.key(g) == k { return Some(g); } p = (p + 1) & self.mask; }
    }
    pub fn id(&mut self, k: u64) -> u32 {
        let k = if k == 0 { 1 } else { k };
        let mut p = self.at(k);
        loop { let g = self.tab[p]; if g == 0 { break; } if self.key(g) == k { return g; } p = (p + 1) & self.mask; }
        if (self.n + 1) * 10 > self.tab.len() * 8 { self.grow(); p = self.at(k); while self.tab[p] != 0 { p = (p + 1) & self.mask; } }
        let g = self.push(k);
        self.tab[p] = g;
        g
    }
    fn grow(&mut self) {
        let c = self.tab.len() * 2;
        self.tab = vec![0; c]; self.mask = c - 1; self.grown += 1;
        for g in 1..self.n as u32 { let mut p = self.at(self.key(g)); while self.tab[p] != 0 { p = (p + 1) & self.mask; } self.tab[p] = g; }
    }
    /// wallets known (number 0 left out)
    pub fn len(&self) -> usize { self.n - 1 }
    pub fn is_empty(&self) -> bool { self.n <= 1 }
    pub fn bytes(&self) -> usize { self.tab.capacity() * 4 + self.w.len() * CH * (8 + std::mem::size_of::<Ws>()) }
    pub fn iter(&self) -> impl Iterator<Item = (u64, &Ws)> { (1..self.n as u32).map(|g| (self.key(g), self.get(g))) }
}

// ---------------------------------------------------------------------------------------------------------------- the coins
/// one buyer of a coin
#[derive(Clone, Copy, Debug)]
struct Hd { g: u32, fs: u32, lb: u32, bun: bool, cre: bool, sold: bool, tok: f64, btok: f64, cost: f64, real: f64 }
/// one trade tx of a coin: the curve after it, what it moved
#[derive(Clone, Copy, Debug)]
pub struct Tx { pub s: u32, pub i: u32, pub g: u32, pub fee: u32, pub own: bool, pub va: f64, pub ds: f64, pub dt: f64 }
/// one tx on one coin as the feed gives it (`user`, `vsol`, `vtok`: its LAST trade event on the coin; `pre`: vsol before its first one)
#[derive(Clone, Copy, Debug)]
pub struct Row { pub slot: u32, pub idx: u32, pub mint: Pk, pub user: Pk, pub fee: u32, pub vsol: u64, pub vtok: u64, pub pre: f64, pub std: bool }
/// the curve invariant of one trade event
#[inline]
pub fn std_curve(vsol: u64, vtok: u64) -> bool { (vsol as f64 * vtok as f64 / KC - 1.0).abs() <= 1e-6 }
/// one trade event as the feed decodes it
#[derive(Clone, Copy, Debug)]
pub struct T1 { pub mint: Pk, pub user: Pk, pub sol: u64, pub tok: u64, pub vsol: u64, pub vtok: u64, pub buy: bool }
/// one tx's trade events -> one `Row` for each coin in it: wallet and curve of its LAST event there, `pre` from its first one, standard only
/// if every event is
pub fn rows_of(slot: u32, idx: u32, fee: u32, ev: impl Iterator<Item = T1>, out: &mut impl FnMut(Row)) {
    // (almost every tx has one event)
    let mut m: [Option<Row>; 8] = [None; 8];
    for e in ev {
        let std = std_curve(e.vsol, e.vtok);
        let Some(z) = m.iter().position(|r| r.is_none_or(|r| r.mint == e.mint)) else { continue };
        match &mut m[z] {
            Some(r) => { r.user = e.user; r.vsol = e.vsol; r.vtok = e.vtok; r.std &= std; }
            None => { let pre = if e.buy { e.vsol as f64 - e.sol as f64 } else { e.vsol as f64 + e.sol as f64 }; m[z] = Some(Row { slot, idx, mint: e.mint, user: e.user, fee, vsol: e.vsol, vtok: e.vtok, pre, std }); }
        }
    }
    for r in m.into_iter().flatten() { out(r); }
}

struct Coin {
    mint: Pk, cs: u32, act: bool, creg: u32, v: f64, lt: u32, pk: f64, pks: u32,
    rs: [u32; 32], rv: [f32; 32], rb: [f32; 32], rsl: [f32; 32], rq: [f32; 32], rmax: [f32; 32], rnb: [u16; 32], rns: [u16; 32], rnw: [u16; 32],
    nbt: i32, nst: i32, h: Vec<Hd>, hx: FxHashMap<u32, u32>, nd: i32, sb1: f32, nb1: i32, ld: u32, lds: f32, ldv: f64, bun0: f64, nbun: i32, cresold: f64,
    a: Vec<Tx>, /// the buyers' full addresses, as `h`
    keys: Vec<Pk>, /// a trade is missing in memory
    broken: bool, /// dip111: the slot whose end stopped it (0: it is followed)
    stop: u32,
}
#[derive(Clone, Copy, Debug)]
struct Pend { ty: u8, c: u32, g: u32, v: f64 }
/// a holder named at the end of slot s - 2: what buying behind his sale in slot s paid is worked out 30 slots later
#[derive(Clone, Copy)]
struct Pend6 { c: u32, s: u32, g: u32, tok: f64 }

/// a create the feed told
#[derive(Clone, Copy, Debug)]
struct Born { slot: u32, user: u64, mayhem: bool }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cnt {
    pub rows: u64, pub coins: u64, pub slots: u64, pub coin_slots: u64, pub scored: u64, pub creates: u64,
    /// trades of coins this run did not see born / Mayhem / off the standard curve (coins dropped at that trade) / already over
    pub unborn: u64, pub mayhem: u64, pub nonstd: u64,
    /// trades that came after their slot was closed (counted one slot late) / older than one already taken (left out)
    pub late: u64, pub stale: u64,
    /// trades whose curve before them is not the one in memory: a trade between them is missing
    pub breaks: u64,
    /// forgets of all coins (a hole in the stream)
    pub gaps: u64, pub holder_sales: u64,
}

/// one holder's score for one landing slot
#[derive(Clone, Debug)]
pub struct Named {
    pub mint: Pk, pub slot: u32, pub rank: u8, pub holder: u64, pub holder_pk: Pk,
    pub bag: f64, pub xd: f64, pub v: f64, pub age: u32, pub pv: Pv,
    /// a trade of the coin is missing in memory: the bags may be wrong
    pub broken: bool,
}
impl Named { pub fn ev(&self) -> f32 { self.pv.ev() } }

/// A SCORER of the end of a slot. `Core` is agent YOUNG's; the second model (agent N89) is a second implementation next to it: same feed,
/// same clock, its own records; the arm then asks both.
pub trait Scorer: Send {
    fn name(&self) -> &'static str;
    fn create(&mut self, mint: &Pk, slot: u32, user: &Pk, mayhem: bool);
    fn trade(&mut self, r: &Row);
    /// slot `t` is over: the scores for landing slot t + 2 into `out`
    fn close(&mut self, t: u32, out: &mut Vec<Named>);
}

pub struct Core {
    pub model: Option<Model>, pub w: Wallets, own: Vec<u64>, own_g: Vec<u32>, h4: [[f64; NQ]; 3],
    /// only coins whose create this run saw (live); false: the tape tool's (the first trade then says creator and slot, as the C++)
    pub need_create: bool,
    coins: Vec<Option<Box<Coin>>>, free: Vec<u32>, by: FxHashMap<Pk, u32>, /// dip111: the same by the coin's first 8 bytes (what the try tap gives)
    by8: FxHashMap<u64, u32>, done: FxHashSet<u64>, born: FxHashMap<Pk, Born>, born_q: std::collections::VecDeque<(u32, Pk)>,
    act: Vec<u32>, ring: Vec<Vec<Pend>>, ring6: Vec<Vec<Pend6>>, over: Vec<Vec<u32>>, buf: Vec<Row>,
    /// outcomes worked out before the state was written (the golden files only): due slot, wallet, (chance filled, after 1 slot, after 10), no-buy exit
    known6: Vec<(u32, u32, [f32; 3], f64)>,
    /// the last closed slot (0: none yet)
    pub clock: u32,
    /// the study's end-of-tape rule: no rows for landing slots after this (the tape tool sets it)
    pub last_slot: u32,
    pub n: Cnt,
    /// the tools: every scored holder's inputs
    pub keep_x: Option<Vec<[f32; NF]>>,
}
#[inline]
fn na(c: bool, x: f64) -> f64 { if c { x } else { f64::NAN } }
#[inline]
fn div(a: f32, b: f32) -> f64 { (a / b) as f64 }
#[inline]
pub(crate) fn addf64(a: &mut f64, x: f64) { *a += x; }
#[inline]
fn addf(a: &mut f32, x: f64) { *a = (*a as f64 + x) as f32; }

impl Core {
    pub fn new(model: Option<Model>, w: Wallets, own: &[Pk], need_create: bool) -> Core {
        let mut c = Core { model, w, own: own.iter().map(id8).collect(), own_g: Vec::new(), h4: h4(), need_create, coins: Vec::new(), free: Vec::new(), by: FxHashMap::default(), by8: FxHashMap::default(), done: FxHashSet::default(), born: FxHashMap::default(),
            born_q: Default::default(), act: Vec::new(), ring: vec![Vec::new(); RINGN], ring6: vec![Vec::new(); 64], over: vec![Vec::new(); RINGN], buf: Vec::new(), known6: Vec::new(), clock: 0, last_slot: u32::MAX, n: Cnt::default(), keep_x: None };
        for k in c.own.clone() { let g = c.w.id(k); c.own_g.push(g); }
        c
    }
    pub fn live_coins(&self) -> usize { self.act.len() }
    /// what a try behind the holder `holder` in landing slot `s` would have paid (src/seller_paper.rs); asked once slot s + 26 is closed. None: the
    /// coin left the memory
    pub fn paper(&self, mint: &Pk, q: &crate::seller_paper::Ask) -> Option<crate::seller_paper::Paper> {
        let co = self.coins[*self.by.get(mint)? as usize].as_ref()?;
        Some(crate::seller_paper::eval(&co.a, q, &self.h4))
    }
    /// dip111: the same try, one slot later (`seller_paper::next`)
    pub fn paper_next(&self, mint: &Pk, q: &crate::seller_paper::Ask) -> Option<(bool, u32, crate::seller_paper::Fill)> { crate::seller_paper::next(&self.coins[*self.by.get(mint)? as usize].as_ref()?.a, q) }
    /// dip113: a coin's trades (seller2_vers.rs)
    pub fn trades_of(&self, mint: &Pk) -> Option<&[Tx]> { Some(&self.coins[*self.by.get(mint)? as usize].as_ref()?.a) }
    /// dip112: his sale in s-1 that opened the check (`seller_paper::opened`)
    pub fn paper_opened(&self, mint: &Pk, q: &crate::seller_paper::Ask) -> Option<u32> { crate::seller_paper::opened(&self.coins[*self.by.get(mint)? as usize].as_ref()?.a, q) }
    /// the number of a wallet, a holder's bag now
    pub fn wallet(&self, k: u64) -> Option<u32> { self.w.find(k) }
    pub fn bag(&self, mint: &Pk, g: u32) -> Option<(f64, f64)> { let co = self.coins[*self.by.get(mint)? as usize].as_ref()?; Some((co.h[*co.hx.get(&g)? as usize].tok, co.v)) }
    pub fn mem_coins(&self) -> usize { self.by.len() }
    pub fn knows(&self, mint: &Pk) -> bool { self.by.contains_key(mint) }
    /// forget every coin and every open outcome (a hole in the stream, a new tape); the wallets' records stay
    pub fn forget(&mut self) {
        self.coins.clear(); self.free.clear(); self.by.clear(); self.by8.clear(); self.act.clear(); self.buf.clear();
        for r in &mut self.ring { r.clear(); }
        for r in &mut self.ring6 { r.clear(); }
        for r in &mut self.over { r.clear(); }
    }
    /// a new tape: the coins of the one before are not known any more either (the C++ starts each tape empty)
    pub fn new_tape(&mut self) { self.forget(); self.done.clear(); self.born.clear(); self.born_q.clear(); self.clock = 0; self.last_slot = u32::MAX; }

    pub fn create(&mut self, mint: &Pk, slot: u32, user: &Pk, mayhem: bool) {
        self.n.creates += 1;
        let k = u64::from_le_bytes(user[..8].try_into().unwrap());
        self.born.insert(*mint, Born { slot, user: k, mayhem });
        if self.need_create { self.born_q.push_back((slot, *mint)); while self.born_q.len() > 20_000 { if let Some((s, m)) = self.born_q.pop_front() { if self.born.get(&m).is_some_and(|b| b.slot == s) { self.born.remove(&m); } } } }
    }
    pub fn trade(&mut self, r: &Row) {
        self.n.rows += 1;
        if r.slot <= self.clock && self.clock > 0 { self.n.late += 1; }
        self.buf.push(*r);
    }

    /// one trade tx on a coin, in chain order, inside `close(t)`
    fn apply(&mut self, x: &Row, t: u32) {
        let c = match self.by.get(&x.mint) {
            Some(&c) => c,
            None => {
                let mk = id8(&x.mint);
                if self.done.contains(&mk) { return; }
                let b = self.born.get(&x.mint).copied();
                if b.is_some_and(|b| b.mayhem) { self.n.mayhem += 1; self.done.insert(mk); return; }
                if (self.need_create && b.is_none()) || (x.pre - 30e9).abs() >= 2e6 { self.n.unborn += 1; self.done.insert(mk); return; }
                if !x.std { self.n.nonstd += 1; self.done.insert(mk); return; }
                // (the C++'s `lcs ? min(lcs, first trade) : first trade`, `lcr ? lcr : the first buyer`)
                let cs = b.map_or(x.slot, |b| if b.slot > 0 { b.slot.min(x.slot) } else { x.slot });
                let g = self.w.id(b.map_or_else(|| id8(&x.user), |b| if b.user == 0 { 1 } else { b.user }));
                self.w.mt(g).ncre += 1.0;
                let co = Box::new(Coin { mint: x.mint, cs, act: true, creg: g, v: 30e9, lt: 0, pk: 30e9, pks: 0, rs: [0; 32], rv: [0.0; 32], rb: [0.0; 32], rsl: [0.0; 32], rq: [0.0; 32], rmax: [0.0; 32], rnb: [0; 32], rns: [0; 32],
                    rnw: [0; 32], nbt: 0, nst: 0, h: Vec::with_capacity(32), hx: FxHashMap::default(), nd: 0, sb1: 0.0, nb1: 0, ld: 0, lds: 0.0, ldv: 0.0, bun0: 0.0, nbun: 0, cresold: 0.0, a: Vec::with_capacity(64), keys: Vec::new(), broken: false, stop: 0 });
                let c = match self.free.pop() { Some(c) => { self.coins[c as usize] = Some(co); c } None => { self.coins.push(Some(co)); (self.coins.len() - 1) as u32 } };
                self.by.insert(x.mint, c); self.by8.insert(mk, c);
                self.act.push(c);
                self.n.coins += 1;
                if cs + 100 < self.last_slot && cs + 100 > t { self.ring[(cs + 100) as usize & (RINGN - 1)].push(Pend { ty: 5, c, g, v: 0.0 }); }
                c
            }
        };
        let own = self.own.contains(&id8(&x.user));
        let co = self.coins[c as usize].as_mut().unwrap();
        // (live only: the tape tool leaves such coins out as a whole)
        if !x.std { self.n.nonstd += 1; self.drop_coin(c, t); return; }
        let (pv, pt) = match co.a.last() { Some(l) => (l.va, KC / l.va), None => (30e9, 1.073e15) };
        if let Some(l) = co.a.last() { if (x.slot, x.idx) <= (l.s, l.i) { self.n.stale += 1; return; } }
        if (x.pre - pv).abs() >= 2e6 { self.n.breaks += 1; co.broken = true; }
        let g = self.w.id(id8(&x.user));
        let (va, ds, dt) = (x.vsol as f64, x.vsol as f64 - pv, x.vtok as f64 - pt);
        co.a.push(Tx { s: x.slot, i: x.idx, g, fee: x.fee, own, va, ds, dt });
        if !co.act { return; }
        let k = (t & 31) as usize;
        if co.rs[k] != t { co.rs[k] = t; co.rv[k] = (co.v / 1e9) as f32; co.rb[k] = 0.0; co.rsl[k] = 0.0; co.rq[k] = 0.0; co.rmax[k] = 0.0; co.rnb[k] = 0; co.rns[k] = 0; co.rnw[k] = 0; }
        let pv = co.v;
        co.v = va; co.lt = t;
        let w = self.w.mt(g);
        let slot = |d: u32| (t + d) as usize & (RINGN - 1);
        if ds > 0.0 {
            let d = ds;
            co.nbt += 1; addf(&mut co.rb[k], d / 1e9); co.rnb[k] = co.rnb[k].wrapping_add(1); co.rq[k] += w.sfol / (w.nfol + 5.0);
            if d / 1e9 > co.rmax[k] as f64 { co.rmax[k] = (d / 1e9) as f32; }
            let y = match co.hx.get(&g) {
                Some(&y) => y,
                None => {
                    let h = Hd { g, fs: t, lb: t, bun: t <= co.cs, cre: g == co.creg, sold: false, tok: 0.0, btok: 0.0, cost: 0.0, real: 0.0 };
                    let y = co.h.len() as u32;
                    co.hx.insert(g, y); co.h.push(h); co.keys.push(x.user);
                    co.rnw[k] = co.rnw[k].wrapping_add(1); w.nbuyc += 1.0;
                    if h.bun { co.nbun += 1; }
                    y
                }
            };
            let h = &mut co.h[y as usize];
            let tk = (-dt).max(0.0);
            h.tok += tk; h.btok += tk; h.cost += d; h.lb = t;
            if h.bun && t <= co.cs { co.bun0 += tk; }
            self.ring[slot(10)].push(Pend { ty: 1, c, g, v: co.v });
            if co.v > co.pk { co.pk = co.v; co.pks = t; }
        } else if dt > 0.0 {
            co.nst += 1; addf(&mut co.rsl[k], -ds / 1e9); co.rns[k] = co.rns[k].wrapping_add(1);
            if let Some(&y) = co.hx.get(&g) {
                let h = &mut co.h[y as usize];
                let f = if h.tok > 0.0 { (dt / h.tok).min(1.0) } else { 0.0 };
                if !h.sold { addf(&mut w.sfr, f); }
                let ab = if h.btok > 0.0 { h.cost / h.btok } else { 0.0 };
                let mult = if ab > 0.0 { (-ds) / dt / ab } else { 1.0 };
                if !h.sold { h.sold = true; w.nsold += 1.0; addf(&mut w.shold, ((t - h.fs) as f64).ln_1p()); addf(&mut w.smult, mult.max(0.02).ln()); }
                h.real += -ds * 0.9875 - ab * dt * 1.0125;
                h.tok = (h.tok - dt).max(0.0);
                if h.tok < 0.05 * h.btok && f > 0.0 { let r = (h.real / 1e9).clamp(-3.0, 3.0) as f32; w.pnl += r; w.nclose += 1.0; }
                if h.cre { co.cresold += dt; }
            }
            let dr = 1.0 - (co.v / pv) * (co.v / pv);
            if dr >= 0.08 {
                w.nd += 1.0;
                self.ring[slot(1)].push(Pend { ty: 2, c, g, v: co.v }); self.ring[slot(10)].push(Pend { ty: 3, c, g, v: co.v });
                co.nd += 1; co.ld = t; co.lds = dr as f32; co.ldv = co.v;
            }
        }
    }
    /// a coin stops being followed at slot t (too old, too high, off the curve); it leaves the memory once nothing waits for it
    fn stop_coin(&mut self, c: u32, t: u32) {
        let co = self.coins[c as usize].as_mut().unwrap();
        co.act = false; co.stop = t; co.h = Vec::new(); co.keys = Vec::new(); co.hx = FxHashMap::default();
        let e = (t + D6 + 1).max(co.cs + 101).min(t + RINGN as u32 - 1);
        self.over[e as usize & (RINGN - 1)].push(c);
    }
    fn drop_coin(&mut self, c: u32, t: u32) {
        if self.coins[c as usize].as_ref().unwrap().act { if let Some(p) = self.act.iter().position(|x| *x == c) { self.act.swap_remove(p); } self.stop_coin(c, t); }
    }

    /// THE END OF SLOT t: trades (slot <= t) in chain order, then what is known by now, then the scores for landing slot t + 2
    pub fn close(&mut self, t: u32, out: &mut Vec<Named>) {
        if self.clock > 0 && t <= self.clock { return; }
        // slots in which nothing was told: closed one by one (the outcomes hang on slot numbers); a long hole: everything is forgotten
        if self.clock > 0 && t > self.clock + 1 {
            if t - self.clock > GAP_MAX { self.n.gaps += 1; let b = std::mem::take(&mut self.buf); self.forget(); self.buf = b; }
            else { for s in self.clock + 1..t { let l = out.len(); self.close1(s, out); out.truncate(l); if let Some(k) = self.keep_x.as_mut() { k.truncate(l); } } }
        }
        self.close1(t, out);
    }
    fn close1(&mut self, t: u32, out: &mut Vec<Named>) {
        self.clock = t;
        self.n.slots += 1;
        if !self.buf.is_empty() {
            let mut b = std::mem::take(&mut self.buf);
            let mut late = Vec::new();
            b.retain(|r| if r.slot <= t { true } else { late.push(*r); false });
            b.sort_by_key(|r| (r.slot, r.idx));
            for r in &b { self.apply(r, t); }
            b.clear();
            self.buf = if late.is_empty() { b } else { late };
        }
        self.known(t);
        self.rows(t, out);
    }
    /// what is known by the end of slot t
    fn known(&mut self, t: u32) {
        if !self.known6.is_empty() {
            for (_, g, a, v) in self.known6.iter().filter(|x| x.0 == t) { let w = self.w.mt(*g); w.nu += 1.0; w.usf += a[0]; w.us1 += a[1]; w.us10 += a[2]; addf(&mut w.usn, *v); }
            self.known6.retain(|x| x.0 > t);
        }
        let k6 = t as usize & 63;
        if !self.ring6[k6].is_empty() {
            let mut r = std::mem::take(&mut self.ring6[k6]);
            for p in &r {
                let Some(co) = self.coins[p.c as usize].as_ref() else { continue };
                if let Some((d, a, b, v)) = holder_value(&co.a, p, &self.h4) {
                    self.n.holder_sales += 1;
                    let w = self.w.mt(p.g);
                    w.nu += 1.0; w.usf += d; w.us1 += a; w.us10 += b; addf(&mut w.usn, v);
                }
            }
            r.clear();
            self.ring6[k6] = r;
        }
        let k = t as usize & (RINGN - 1);
        if !self.ring[k].is_empty() {
            let mut r = std::mem::take(&mut self.ring[k]);
            for p in &r {
                let Some(co) = self.coins[p.c as usize].as_mut() else { continue };
                let w = self.w.mt(p.g);
                if p.ty == 5 { w.ncremax += 1.0; addf(&mut w.scremax, (co.pk / 30e9).ln()); continue; }
                let r = (2.0 * (co.v / p.v).ln()).clamp(-1.0, 1.0) as f32;
                match p.ty { 1 => { w.nfol += 1.0; w.sfol += r; } 2 => { w.sb1 += r; w.nb1 += 1.0; co.sb1 += r; co.nb1 += 1; } _ => { w.sb10 += r; w.nb10 += 1.0; } }
            }
            r.clear();
            self.ring[k] = r;
        }
        if !self.over[k].is_empty() {
            for c in std::mem::take(&mut self.over[k]) { if let Some(co) = self.coins[c as usize].take() { self.by.remove(&co.mint); self.by8.remove(&id8(&co.mint)); self.born.remove(&co.mint); self.done.insert(id8(&co.mint)); self.free.push(c); } }
        }
    }
    fn rows(&mut self, t: u32, out: &mut Vec<Named>) {
        let s = t + 2;
        let mut z = 0usize;
        while z < self.act.len() {
            let c = self.act[z];
            let co = self.coins[c as usize].as_ref().unwrap();
            if s > co.cs + AGE_MAX || co.v >= V_HI { self.act.swap_remove(z); self.stop_coin(c, t); continue; }
            z += 1;
            if s < co.cs + AGE_MIN { continue; }
            if co.v < V_LO || t - co.lt > QUIET || s as u64 + 40 > self.last_slot as u64 { continue; }
            self.n.coin_slots += 1;
            // three largest bags, not ours
            let (mut ux, mut ut) = ([usize::MAX; 3], [0f64; 3]);
            for (y, h) in co.h.iter().enumerate() {
                let k = h.tok;
                if k < BAG_MIN || self.own_g.contains(&h.g) { continue; }
                if k > ut[2] { let mut p = 2; while p > 0 && k > ut[p - 1] { ut[p] = ut[p - 1]; ux[p] = ux[p - 1]; p -= 1; } ut[p] = k; ux[p] = y; }
            }
            let mut x = [0f32; NF];
            let mut made = false;
            for (k, &y) in ux.iter().enumerate() {
                if y == usize::MAX { continue; }
                let h = &co.h[y];
                let vv0 = KC / (KC / co.v + h.tok);
                let xd = 1.0 - (vv0 / co.v) * (vv0 / co.v);
                if xd < XD_MIN { continue; }
                self.ring6[(t + D6) as usize & 63].push(Pend6 { c, s, g: h.g, tok: h.tok });
                if self.model.is_none() && self.keep_x.is_none() { continue; }
                if !made { coin_inputs(co, &self.w, t, &mut x); made = true; }
                holder_inputs(co, h, &self.w, t, k, xd, &mut x);
                let pv = self.model.as_ref().map_or(Pv::default(), |m| m.eval(&x));
                self.n.scored += 1;
                if let Some(kx) = self.keep_x.as_mut() { kx.push(x); }
                out.push(Named { mint: co.mint, slot: s, rank: k as u8, holder: self.w.key(h.g), holder_pk: co.keys[y], bag: h.tok, xd, v: co.v, age: s - co.cs, pv, broken: co.broken });
            }
        }
    }
}
impl Scorer for Core {
    fn name(&self) -> &'static str { "YOUNG" }
    fn create(&mut self, mint: &Pk, slot: u32, user: &Pk, mayhem: bool) { Core::create(self, mint, slot, user, mayhem) }
    fn trade(&mut self, r: &Row) { Core::trade(self, r) }
    fn close(&mut self, t: u32, out: &mut Vec<Named>) { Core::close(self, t, out) }
}

/// the 118 inputs of the coin at the end of slot t
fn coin_inputs(c: &Coin, ws: &Wallets, t: u32, x: &mut [f32; NF]) {
    let mut n = 0usize;
    let mut p = |v: f64| { x[n] = v as f32; n += 1; };
    let v = c.v / 1e9;
    let vat = |back: u32| -> f64 { let mut r = v; for b in 0..back.min(31) { let k = (t - b) as usize & 31; if c.rs[k] == t - b { r = c.rv[k] as f64; } } r };
    let (mut bs, mut ss, mut q, mut mx) = (0f64, 0f64, 0f64, 0f64);
    let (mut nb, mut ns, mut nw) = (0i32, 0i32, 0i32);
    let mut mxa = 99i32;
    let (mut b_, mut s_, mut nb_, mut ns_, mut nw_, mut qf) = ([0f64; 4], [0f64; 4], [0f64; 4], [0f64; 4], [0f64; 4], [0f64; 4]);
    let mut wi = 0;
    for b in 0..30u32 {
        let k = (t - b) as usize & 31;
        if c.rs[k] == t - b {
            bs += c.rb[k] as f64; ss += c.rsl[k] as f64; nb += c.rnb[k] as i32; ns += c.rns[k] as i32; nw += c.rnw[k] as i32; q += c.rq[k] as f64;
            if b < 10 && c.rmax[k] as f64 > mx { mx = c.rmax[k] as f64; mxa = b as i32; }
        }
        if matches!(b, 0 | 2 | 9 | 29) { b_[wi] = bs; s_[wi] = ss; nb_[wi] = nb as f64; ns_[wi] = ns as f64; nw_[wi] = nw as f64; qf[wi] = if nb > 0 { q / nb as f64 } else { 0.0 }; wi += 1; }
    }
    p((t + 2 - c.cs) as f64); p(v);
    for b in [1, 2, 3, 5, 10, 30] { p((v / vat(b)).ln()); }
    p((c.v / c.pk).ln()); p(t.wrapping_sub(c.pks) as f64); p((t - c.lt) as f64); p(c.pk / 1e9);
    for y in b_ { p(y); }
    for y in s_ { p(y); }
    for y in nb_ { p(y); }
    for y in ns_ { p(y); }
    p(nw_[1]); p(nw_[2]); p(nw_[3]); p(qf[1]); p(qf[2]); p(qf[3]); p(mx); p(mxa as f64); p(c.nbt as f64); p(c.nst as f64);
    // the holders
    let (mut top, mut ix, mut top10) = ([0f64; 3], [usize::MAX; 3], [0f64; 10]);
    let (mut tot, mut hh, mut bun, mut cre, mut due, mut inp, mut sm, mut kb1, mut kw, mut good, mut ngood, mut bad) = (0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64);
    let mut nh = 0i32;
    for (y, h) in c.h.iter().enumerate() {
        let sh = h.tok / 1e15;
        if sh < 0.0005 { continue; }
        nh += 1; tot += sh; hh += sh * sh;
        if h.bun { bun += sh; }
        if h.cre { cre = sh; }
        let w = ws.get(h.g);
        let mh = if w.nsold >= 3.0 { (w.shold / w.nsold).exp_m1() as f64 } else { -1.0 };
        let mu = if h.cost > 0.0 { (c.v * c.v / KC) / (h.cost / h.btok) } else { 1.0 };
        if mh >= 0.0 && (t - h.fs) as f64 >= mh { due += sh; }
        if mu > 1.3 { inp += sh; }
        sm += sh * mu.max(0.05).ln();
        if w.nb1 >= 2.0 { kb1 += sh * w.sb1 as f64 / w.nb1 as f64; kw += sh; }
        if w.nclose >= 10.0 { let pp = w.pnl / w.nclose; if pp > 0.0 { good += sh; ngood += 1.0; } else { bad += sh; } }
        if sh > top[2] { let mut p = 2; while p > 0 && sh > top[p - 1] { top[p] = top[p - 1]; ix[p] = ix[p - 1]; p -= 1; } top[p] = sh; ix[p] = y; }
        if sh > top10[9] { let mut p = 9; while p > 0 && sh > top10[p - 1] { top10[p] = top10[p - 1]; p -= 1; } top10[p] = sh; }
    }
    let t10: f64 = top10.iter().fold(0.0, |a, b| a + b);
    let has = tot > 0.0;
    let z = |v: f64| if has { v } else { 0.0 };
    p(nh as f64); p(tot); p(z(hh / tot / tot)); p(t10); p(bun); p(c.bun0 / 1e15); p(c.nbun as f64); p(cre); p(c.cresold / 1e15); p(z(due / tot)); p(z(inp / tot)); p(z(sm / tot)); p(na(kw > 0.0, kb1 / kw)); p(kw); p(good); p(ngood); p(bad);
    let w = ws.get(c.creg);
    p(w.ncre as f64); p(na(w.ncremax != 0.0, div(w.scremax, w.ncremax))); p(na(w.nb1 != 0.0, div(w.sb1, w.nb1))); p(w.nd as f64); p(na(w.nsold != 0.0, div(w.shold, w.nsold))); p(na(w.nsold != 0.0, div(w.smult, w.nsold)));
    p(na(w.nclose != 0.0, div(w.pnl, w.nclose)));
    for y in ix {
        if y == usize::MAX { p(0.0); p(0.0); for _ in 2..17 { p(f64::NAN); } continue; }
        let h = &c.h[y];
        let vv = KC / (KC / c.v + h.tok);
        p(h.tok / 1e15); p(1.0 - (vv / c.v) * (vv / c.v));
        for v in person(c, h, ws, t) { p(v); }
    }
    p(c.nd as f64); p(na(c.nb1 != 0, c.sb1 as f64 / c.nb1 as f64)); p(if c.nd != 0 { (t - c.ld) as f64 } else { 999.0 }); p(c.lds as f64); p(na(c.nd != 0, 2.0 * (c.v / c.ldv).ln()));
    debug_assert_eq!(n, NC);
}
/// the 15 inputs that the top-3 block and the named holder share (after share and full-sale drop): mu held ns mh hr mm mr nd b1 b10 pnl bun cre lb sold
#[inline]
fn person(c: &Coin, h: &Hd, ws: &Wallets, t: u32) -> [f64; 15] {
    let w = ws.get(h.g);
    let mu = ((c.v * c.v / KC) / (h.cost / h.btok)).max(0.05).ln();
    let held = ((t - h.fs) as f64).ln_1p();
    let (mh, mm) = (na(w.nsold != 0.0, div(w.shold, w.nsold)), na(w.nsold != 0.0, div(w.smult, w.nsold)));
    [mu, held, w.nsold as f64, mh, held - mh, mm, mu - mm, w.nd as f64, na(w.nb1 != 0.0, div(w.sb1, w.nb1)), na(w.nb10 != 0.0, div(w.sb10, w.nb10)), na(w.nclose != 0.0, div(w.pnl, w.nclose)), h.bun as u8 as f64, h.cre as u8 as f64,
        (t - h.lb) as f64, if h.btok > 0.0 { 1.0 - h.tok / h.btok } else { 0.0 }]
}
/// the 25 inputs of the named holder (rank k)
fn holder_inputs(c: &Coin, h: &Hd, ws: &Wallets, t: u32, k: usize, xd: f64, x: &mut [f32; NF]) {
    let w = ws.get(h.g);
    let mut n = NC;
    let mut p = |v: f64| { x[n] = v as f32; n += 1; };
    p(k as f64); p(h.tok / 1e15); p(xd);
    for v in person(c, h, ws, t) { p(v); }
    p(w.nu as f64); p((w.us1 / (w.usf + 1.0) * 1000.0) as f64); p((w.us10 / (w.usf + 1.0) * 1000.0) as f64); p((w.usn / (w.usf + 1.0) * 1000.0) as f64); p(na(w.nsold != 0.0, div(w.sfr, w.nsold))); p(w.nbuyc as f64); p((w.sfol / (w.nfol + 5.0)) as f64);
    debug_assert_eq!(n, NF);
}

/// did the named holder sell >= 1% of his bag in slot s with the price 5% down after it, and what a 0.49 buy at our landing places behind it then
/// paid: (chance filled, sold after 1 slot, after 10, after 2 slots without a buy; each less 2.8 mSOL a fill). None: no such sale
fn holder_value(a: &[Tx], p: &Pend6, h4: &[[f64; NQ]; 3]) -> Option<(f32, f32, f32, f64)> {
    let pp = a.partition_point(|x| x.s < p.s);
    let mut pe = pp;
    while pe < a.len() && a[pe].s == p.s { pe += 1; }
    if pe == pp || pp == 0 { return None; }
    let mut bal = p.tok;
    let mut z = pp;
    while z > 0 && a[z - 1].s == p.s - 1 { z -= 1; if a[z].g == p.g { bal -= a[z].dt; } }
    if bal <= 1e11 { return None; }
    let rf = a[pp - 1].va;
    let mut cum = 0f64;
    let mut d = None;
    for (z, x) in a.iter().enumerate().take(pe).skip(pp) {
        if x.g == p.g { cum += x.dt; }
        if cum / bal < 0.01 { continue; }
        if 1.0 - (x.va / rf) * (x.va / rf) >= 0.05 { d = Some(z); break; }
    }
    let d = d?;
    let cl = if a[d].fee > 400_000 { 2 } else if a[d].fee > 80_000 { 1 } else { 0 };
    let (mut cur, mut v) = (d, a[d].va);
    let (mut f, mut y1, mut y10, mut yn) = (0f32, 0f32, 0f32, 0f32);
    for q in 0..NQ {
        let (sl, iq) = if QQ[q] >= 0 { (p.s, a[d].i + QQ[q] as u32) } else { (p.s + 1, (-QQ[q]) as u32) };
        let (mut e, mut vv) = (cur, v);
        while e + 1 < a.len() && (a[e + 1].s < sl || (a[e + 1].s == sl && a[e + 1].i <= iq)) {
            e += 1;
            if a[e].own { continue; }
            if a[e].ds > 0.0 { vv += a[e].ds; } else if a[e].dt > 0.0 { vv = KC / (KC / vv + a[e].dt); }
        }
        if QQ[q] >= 0 && QQ[q] < 350 { cur = e; v = vv; }
        if 1.0 - (vv / rf) * (vv / rf) < 0.05 - 1e-9 { continue; }
        let g = walk(a, e, vv, sl, iq);
        let wq = h4[cl][q];
        addf(&mut f, wq); addf(&mut y1, wq * g[0]); addf(&mut y10, wq * g[1]); addf(&mut yn, wq * g[2]);
    }
    let c1 = 0.0028 * f as f64;
    let cl2 = |x: f64| x.clamp(-0.2, 0.3);
    Some((f, cl2(y1 as f64 - c1) as f32, cl2(y10 as f64 - c1) as f32, cl2(yn as f64 - c1)))
}
/// buy 0.49 right after trade e (state v, landing slot sl at index iq); the others trade on as they did. SOL made when sold after 1 slot, after
/// 10, and after 2 slots without a buy (at most 25)
fn walk(a: &[Tx], e: usize, v: f64, sl: u32, iq: u32) -> [f64; 3] {
    let xin = SPEND / 1.0125;
    let v1 = v + xin;
    let q = KC / v - KC / v1;
    let mut cur = v1;
    let g_of = |x: f64| x - KC / (KC / x + q);
    let tt = |s: u32, i: u32| s as f64 * 1e6 + i as f64;
    let last = tt(sl + 25, iq);
    let mut te = [tt(sl + 1, iq), tt(sl + 10, iq), tt(sl + 3, iq)];
    let (mut dn, mut left, mut g) = ([false; 3], 3, [0f64; 3]);
    for x in &a[(e + 1).min(a.len())..] {
        let t = tt(x.s, x.i);
        for k in 0..3 { if !dn[k] && te[k] <= t { g[k] = g_of(cur); dn[k] = true; left -= 1; } }
        if t >= last || left == 0 { break; }
        if x.own { continue; }
        if x.ds > 0.0 { cur += x.ds; te[2] = tt(x.s + 3, iq).min(last); } else if x.dt > 0.0 { cur = KC / (KC / cur + x.dt); }
    }
    for k in 0..3 { if !dn[k] { g[k] = g_of(cur); } g[k] = (g[k] * 0.9875 - SPEND) / 1e9; }
    g
}
