// =====================================================================================================================
// dip115 MARKHOR 2 (mk2), THE POOLS PART, the pure core: PumpSwap pools of pump coins in their first 300 slots; who of the holders will sell in slot s = t + 2, said at the end of slot t. The study is
// TENADAY (~/sniper-studies/sniper-tenaday-1228, frozen 29 Dec), its table maker goal15's pg_y.cpp. No clock, no file, no send in here.
//   THE POOLS     the first pool against SOL of every coin, opened with more than 50 SOL and 1e14 token units; followed until 3,000 slots without a trade or under 8 SOL.
//   THE FACTS     201 inputs of a (pool, holder): 147 of the pool, 54 of the holder; the wallets' records behind them are carried from day to day (`Recs`). A buyer's record of what others' sales were
//                 worth ("fv", "us", the triers' value) comes 20 / 68 / 72 slots later, when it is known: nothing of slot s goes into a row for s.
//   THE GATE      one small forest: kept when the chance of a sale is over 0.0005. Fixed. THE MODEL p1: 4 forests for the chance, 4 for the money of a buy, 4 for the share that fills. Taught every day.
//   THE CHOICE    w = chance x (money - 0.010 x share); the two holders of a pool with the most w; tried when both w together are over 7.5e-5. Limit: 10 % under the price at the end of slot t. 1.5 SOL.
//   THE BOOK      a try buys when one of the two has sold 90 % of his bag since the end of slot t and the price is under the limit; 4 positions, one a pool; sold after 2 slots without a buy, 25 at most.
// All in the study's arithmetic (32-bit where it had 32-bit). tools/mk2p_par.py compares.
// =====================================================================================================================
use crate::buyers;
use crate::markhor_sleep::Sleep;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;

pub const NP: usize = 147;
pub const NU: usize = 54;
pub const NX: usize = NP + NU;
/// rows are made for pools younger than this (slots)
pub const YOUNG: u32 = 300;
/// a pool is left alone after so many slots without a trade / under so many lamports
const IDLE: u32 = 3000;
const SMALL: f64 = 8e9;
const NTOP: usize = 48;
const NUM: usize = 40;
const N12: usize = 12;
const XMIN: f64 = 0.06;
const RN: usize = 128;
/// halving time of the triers' records: two days in slots
const HL: f64 = 2.0 * 86400.0 / 0.2163;
/// a sale of ours stands at this place of its slot
const XI: u32 = 120;
/// SOL of the record maker's try-set
const SP: f64 = 0.49e9;
/// a try whose place is not known
pub const NO_PLACE: u32 = u32::MAX;
pub const MIN_OPEN: u64 = 50_000_000_000;
pub const MIN_BASE: u64 = 100_000_000_000_000;
/// trades are kept for so many slots: the longest look back is a sale-out 27 slots behind a slot that is priced 30 slots later
const KEEP: u32 = 110;

#[rustfmt::skip]
const PN: [&str; NP] = ["age","cage","lmc","lY","ret1","ret2","ret3","ret5","ret10","ret30","ret100","rise","dd","pkage","ltage",
    "b1","s1","nb1","ns1","nw1","qf1","path1","nd1","b3","s3","nb3","ns3","nw3","qf3","path3","nd3","b10","s10","nb10","ns10","nw10","qf10","path10","nd10","b30","s30","nb30","ns30","nw30","qf30","path30","nd30","b100","s100","nb100","ns100","nw100","qf100","path100","nd100",
    "mxb","mxba","nbt","nst","npair","lpair","obuy","nh","htot","top3","top12","gleft","gsold","gtot","hdue","hinp","hkb","hgood","hbad","hbun","hcre","hgr","cr_nd","cr_b1","cr_hold","cr_pnl","clmax","clmaxn","dpn","dpfree","dpfq","dpload","dprec","fvn","fvm","fvl","fva","mk1","mk1n","mk2",
    "nbig","ndt","db1","lda","lds","ldr","t0w","t0r","t0m","t0n","t5w","t5r","t5m","t5n","t20w","t20r",
    "h1_xd","h1_mu","h1_held","h1_due","h1_ns","h1_nd","h1_b1","h1_us","h1_lb","h1_ls","h1_gr","h1_act","h2_xd","h2_mu","h2_held","h2_due","h2_ns","h2_nd","h2_b1","h2_us","h2_lb","h2_ls","h2_gr","h2_act","h3_xd","h3_mu","h3_held","h3_due","h3_ns","h3_nd","h3_b1","h3_us","h3_lb","h3_ls","h3_gr","h3_act"];
#[rustfmt::skip]
const UN: [&str; NU] = ["rk","sh","xd","mu","held","llb","lls","nb","ns","left","grad","cur","bun","cre","lfr","gap","gapz","real","cost","lbq",
    "w_ns","w_mh","w_due","w_dz","w_sd","w_mm","w_mr","w_fr","w_nd","w_b1","w_b10","w_usn","w_us1","w_us5","w_ncl","w_pnl","w_win","w_gsn","w_gm","w_gdue","w_gsd","w_gap","w_gapz","w_la","w_ls","w_act","cl_n","cl_ns","cl_top","cl_tok","cl_ls","cl_gapz","twin","w_fol"];
pub fn names() -> Vec<&'static str> { PN.iter().chain(&UN).copied().collect() }

// ---------------------------------------------------------------------------------------------------------------- the wallets' records
/// what most wallets have
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Ws { nsold: f32, shold: f32, shold2: f32, smult: f32, sfr: f32, nclose: f32, pnl: f32, nwin: f32, nfol: f32, sfol: f32, ngap: f32, sgap: f32, tn: f32, act: f32, la: u32, ls: u32, tslot: u32, aslot: u32, x: u32 }
/// what one in five has
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Xs { gsn: f32, gsm: f32, gs2: f32, nd: f32, sb1: f32, sb10: f32, usn: f32, us_f: f32, us1: f32, us5: f32, ndb: f32, sdb: f32, tv: f32 }
const CH: usize = 1 << 15;
/// a table that grows by whole pieces: no second copy of it while it grows
#[derive(Default)]
struct Chunks<T> { c: Vec<Box<[T]>>, n: usize }
impl<T: Clone + Default> Chunks<T> {
    fn push(&mut self, x: T) -> u32 { if self.n % CH == 0 { self.c.push(vec![T::default(); CH].into_boxed_slice()); } self.c[self.n / CH][self.n % CH] = x; self.n += 1; (self.n - 1) as u32 }
    #[inline] fn at(&self, i: u32) -> &T { &self.c[i as usize / CH][i as usize % CH] }
    #[inline] fn at_mut(&mut self, i: u32) -> &mut T { &mut self.c[i as usize / CH][i as usize % CH] }
    fn bytes(&self) -> usize { self.c.len() * CH * std::mem::size_of::<T>() }
}
/// THE RECORDS: wallet (the study's 64-bit id) -> what it did so far
pub struct Recs { t: Vec<u32>, k: Chunks<u64>, w: Chunks<Ws>, x: Chunks<Xs>, /// the start file's wallets that nobody has met yet (markhor_sleep.rs); how many of them were met
    base: Option<Sleep<REC_BYTES>>, woken: usize, /// a record that could not be read: the numbers are not the study's any more
    pub sick: Option<String> }
/// a wallet in the study's file: 27 numbers, 4 slots
pub const REC_F: usize = 27;
pub const REC_BYTES: usize = 124;
const ASLEEP: u32 = 1 << 31;
/// a list of wallets worth keeping (`Recs::kept`): the number in the table, or the row in the start file
pub struct Kept { pub has: Vec<u32>, pub keys: Vec<u64>, n0: u32, row: usize, t: u32 }
impl Default for Recs { fn default() -> Recs { Recs::new(1 << 12) } }
impl Recs {
    pub fn new(cap: usize) -> Recs {
        let mut r = Recs { t: vec![0; (cap * 3 / 2).next_power_of_two()], k: Chunks { c: Vec::new(), n: 0 }, w: Chunks { c: Vec::new(), n: 0 }, x: Chunks { c: Vec::new(), n: 0 }, base: None, woken: 0, sick: None };
        r.k.push(0); r.w.push(Ws::default()); r.x.push(Xs::default()); r
    }
    /// a table whose start file sleeps in `base`
    /// the looks into the sleeping file: how many, median, 99 %, longest (us)
    pub fn wake_us(&self) -> (u64, f32, f32, f32) { self.base.as_ref().map_or((0, 0.0, 0.0, 0.0), |b| b.us()) }
    pub fn asleep(base: Sleep<REC_BYTES>) -> Recs { let mut r = Recs::new(1 << 17); r.base = Some(base); r }
    /// wallets known / of them in memory
    pub fn len(&self) -> usize { self.k.n - 1 + self.base.as_ref().map_or(0, |b| b.len() - self.woken) }
    pub fn awake(&self) -> usize { self.k.n - 1 }
    pub fn is_empty(&self) -> bool { self.len() == 0 }
    pub fn bytes(&self) -> usize { self.t.len() * 4 + self.k.bytes() + self.w.bytes() + self.x.bytes() + self.base.as_ref().map_or(0, |b| b.bytes()) }
    fn spot(&self, h: u64) -> usize { (h.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 20) as usize & (self.t.len() - 1) }
    pub fn gid(&mut self, h: u64) -> u32 {
        let h = h.max(1);
        if self.k.n * 10 > self.t.len() * 7 { let n = self.t.len() * 2; self.t = vec![0; n]; for g in 1..self.k.n as u32 { let mut p = self.spot(*self.k.at(g)); while self.t[p] != 0 { p = (p + 1) & (n - 1); } self.t[p] = g; } }
        let mut p = self.spot(h); loop { let g = self.t[p]; if g == 0 { break; } if *self.k.at(g) == h { return g; } p = (p + 1) & (self.t.len() - 1); }
        let g = self.k.push(h); self.w.push(Ws::default()); self.t[p] = g;
        if let Some(b) = &self.base { match b.find(h) { Ok(Some(x)) => { self.woken += 1; self.fill(g, &x); } Ok(None) => {} Err(e) => if self.sick.is_none() { self.sick = Some(e.to_string()); } } }
        g
    }
    fn met(&self, h: u64) -> Option<u32> { let mut p = self.spot(h); loop { let g = self.t[p]; if g == 0 { return None; } if *self.k.at(g) == h { return Some(g); } p = (p + 1) & (self.t.len() - 1); } }
    #[inline] pub fn key(&self, g: u32) -> u64 { *self.k.at(g) }
    #[inline] fn w(&self, g: u32) -> &Ws { self.w.at(g) }
    #[inline] fn wm(&mut self, g: u32) -> &mut Ws { self.w.at_mut(g) }
    #[inline] fn x(&self, g: u32) -> &Xs { self.x.at(self.w.at(g).x) }
    #[inline] fn xm(&mut self, g: u32) -> &mut Xs { let i = self.w.at(g).x; let i = if i == 0 { let i = self.x.push(Xs::default()); self.w.at_mut(g).x = i; i } else { i }; self.x.at_mut(i) }
    /// one wallet out of the study's file
    pub fn put(&mut self, h: u64, b: &[u8]) { let g = self.gid(h); self.fill(g, b); }
    fn fill(&mut self, g: u32, b: &[u8]) {
        let (w, x) = Self::parts(b); let i = self.w(g).x; *self.wm(g) = Ws { x: i, ..w }; if x != Xs::default() { *self.xm(g) = x; }
    }
    fn parts(b: &[u8]) -> (Ws, Xs) {
        let f = |i: usize| f32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap()); let u = |i: usize| u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap());
        let x = Xs { gsn: f(5), gsm: f(6), gs2: f(7), nd: f(8), sb1: f(9), sb10: f(10), usn: f(11), us_f: f(12), us1: f(13), us5: f(14), ndb: f(20), sdb: f(21), tv: f(25) };
        (Ws { nsold: f(0), shold: f(1), shold2: f(2), smult: f(3), sfr: f(4), nclose: f(15), pnl: f(16), nwin: f(17), nfol: f(18), sfol: f(19), ngap: f(22), sgap: f(23), tn: f(24), act: f(26), la: u(27), ls: u(28), tslot: u(29), aslot: u(30), x: 0 }, x)
    }
    pub fn get(&self, g: u32) -> [u8; REC_BYTES] {
        let (w, x) = (self.w(g), self.x(g)); let mut b = [0u8; REC_BYTES];
        for (i, v) in [w.nsold, w.shold, w.shold2, w.smult, w.sfr, x.gsn, x.gsm, x.gs2, x.nd, x.sb1, x.sb10, x.usn, x.us_f, x.us1, x.us5, w.nclose, w.pnl, w.nwin, w.nfol, w.sfol, x.ndb, x.sdb, w.ngap, w.sgap, w.tn, x.tv, w.act].iter().enumerate() { b[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes()); }
        for (i, v) in [w.la, w.ls, w.tslot, w.aslot].iter().enumerate() { b[108 + 4 * i..112 + 4 * i].copy_from_slice(&v.to_le_bytes()); } b
    }
    /// the study keeps a wallet for the next day when it has a record worth keeping; `t`: the last slot
    pub fn keeps(&self, g: u32, t: u32) -> bool { Self::worth(self.w(g), self.x(g), t) }
    fn worth(w: &Ws, x: &Xs, t: u32) -> bool { x.nd > 0.0 || x.usn > 0.0 || w.tn > 0.5 || w.nsold >= 2.0 || (w.la != 0 && t.wrapping_sub(w.la) < 400_000 && w.nsold + w.nfol >= 2.0) }
    /// WHAT THE NEXT DAY KEEPS, for a file that is written a piece a slot: the wallets in memory first, then (`kept_more`, so many rows at once; true: all seen) those that sleep. One that wakes up meanwhile is not named twice
    pub fn kept(&self, t: u32) -> Kept { let has: Vec<u32> = (1..=self.awake() as u32).filter(|g| self.keeps(*g, t)).collect(); let keys = has.iter().map(|g| self.key(*g)).collect(); Kept { has, keys, n0: self.awake() as u32, row: 0, t } }
    pub fn kept_more(&self, z: &mut Kept, rows: usize) -> std::io::Result<bool> {
        let Some(b) = &self.base else { return Ok(true) }; let to = z.row.saturating_add(rows).min(b.len());
        while z.row < to { let c = (to - z.row).min(1 << 15); let (k, x) = b.rows(z.row, c)?;
        for (i, (h, x)) in k.iter().zip(x.chunks_exact(REC_BYTES)).enumerate() { if self.met(*h).is_some_and(|g| g <= z.n0) { continue; } let (w, x) = Self::parts(x); if Self::worth(&w, &x, z.t) { z.has.push(ASLEEP | (z.row + i) as u32); z.keys.push(*h); } }
        z.row += c; } Ok(z.row == b.len())
    }
    /// the records of the entries a .. b of that list, one behind the other
    pub fn kept_bytes(&self, z: &Kept, a: usize, b: usize) -> std::io::Result<Vec<u8>> {
        let mut o = Vec::with_capacity((b - a) * REC_BYTES); let m = a + z.has[a..b].partition_point(|g| g & ASLEEP == 0); for g in &z.has[a..m] { o.extend(self.get(*g)); }
        // (a wallet that woke up since the list was made stands as it is now)
        if let (Some(s), true) = (&self.base, m < b) { let r = |i: usize| (z.has[i] ^ ASLEEP) as usize; let (from, to) = (r(m), r(b - 1) + 1); let (_, x) = s.rows(from, to - from)?; for i in m..b { match self.met(z.keys[i]) { Some(g) => o.extend(self.get(g)), None => o.extend(&x[(r(i) - from) * REC_BYTES..][..REC_BYTES]) } } }
        Ok(o)
    }
    fn dec(&mut self, g: u32, t: u32) { let w = self.wm(g); if w.tslot != 0 && t > w.tslot { let f = (-((t - w.tslot) as f64) / HL).exp2() as f32; w.tn *= f; if w.x != 0 { self.xm(g).tv *= f; } } self.wm(g).tslot = t; }
    fn actv(&mut self, g: u32, t: u32) { let w = self.wm(g); if w.aslot != 0 && t > w.aslot { w.act = (w.act as f64 * (-((t - w.aslot) as f64) / 50.0).exp2()) as f32; } w.aslot = t; }
}

// ---------------------------------------------------------------------------------------------------------------- trades and prices
/// a trade on a pool. y: token units, yy: lamports with the virtual part, as the event names them (before the trade); g: the wallet's number
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ev { pub s: u32, pub i: u32, pub j: u8, pub buy: bool, pub own: bool, pub g: u32, pub lp: f32, pub b: f32, pub q: f32, pub ub: f32, pub y0: f64, pub yy0: f64 }
impl Ev {
    #[inline] pub fn yy1(&self) -> f64 { if self.buy { self.yy0 + self.q as f64 * (1.0 + self.lp as f64) } else { self.yy0 - self.q as f64 * (1.0 - self.lp as f64) } }
    #[inline] pub fn y1(&self) -> f64 { if self.buy { self.y0 - self.b as f64 } else { self.y0 + self.b as f64 } }
    #[inline] pub fn px(&self) -> f64 { self.yy1() / self.y1() }
}
const TE: [f64; 17] = [420., 1470., 2460., 3440., 4420., 9820., 14740., 19650., 24560., 29470., 34380., 39300., 44210., 49120., 54030., 58940., 98240.];
const TF: [f64; 18] = [0.0125, 0.0120, 0.0115, 0.0110, 0.0105, 0.0100, 0.0095, 0.0090, 0.0085, 0.0080, 0.0075, 0.0070, 0.0065, 0.0060, 0.0055, 0.00525, 0.0050, 0.0030];
/// the pool's fee by the coin's worth
pub fn fee_of(yy: f64, y: f64) -> f64 { let mc = yy / y * 1e15 / 1e9; TF[TE.iter().position(|e| mc < *e).unwrap_or(17)] }
/// a way out: after `quiet` slots without a buy of `mb` lamports or more (0: after `cap` slots), `cap` slots at most
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exit { pub quiet: u32, pub cap: u32, pub mb: f64 }
pub const QUIET2: Exit = Exit { quiet: 2, cap: 25, mb: 0.02e9 };
const FIVE: Exit = Exit { quiet: 0, cap: 5, mb: 0.0 };
/// A BUY of `sp` lamports right behind trade `e` in slot `sl` and its sale -> (SOL made, the slot of the sale). `caut`: our own buy takes the place of the next ones that others make
pub fn hold(v: &[Ev], e: usize, sl: u32, sp: f64, caut: bool, x: Exit) -> (f64, u32) {
    let (mut yy, mut y) = (v[e].yy1(), v[e].y1()); let qi = sp / (1.0 + fee_of(yy, y)); let t = y * qi / (yy + qi); yy += qi; y -= t; let mut left = if caut { qi } else { 0.0 };
    let mut xs = if x.quiet > 0 { (sl + x.quiet + 1).min(sl + x.cap) } else { sl + x.cap };
    for k in e + 1..v.len() {
        let r = &v[k]; if r.s > xs || (r.s == xs && r.i >= XI) { break; }
        let (ry, rb) = (r.yy0 / v[k - 1].yy1(), r.y0 / v[k - 1].y1()); if ry != 1.0 { yy *= ry; } if rb != 1.0 { y *= rb; }
        if r.own { yy *= r.yy1() / r.yy0; y *= r.y1() / r.y0; continue; }
        if r.buy {
            let mut z = r.q as f64; if left > 0.0 { let u = left.min(z); left -= u; z -= u; } let d = y * z / (yy + z); yy += z * (1.0 + r.lp as f64); y -= d;
            if x.quiet > 0 && r.q as f64 >= x.mb && r.s != xs { xs = xs.max((r.s + x.quiet + 1).min(sl + x.cap)); }
        } else { let b = r.b as f64; let d = yy * b / (y + b); y += b; yy -= d * (1.0 - r.lp as f64); }
    }
    (((yy * t / (y + t)) * (1.0 - fee_of(yy, y)) - sp) / 1e9, xs)
}

/// what the slots were: how many txs, what kind of leader (0 BAM, 1 Harmonic, 2 Jito, 3 the rest)
pub trait Slots { fn txs(&self, s: u32) -> u32; fn lead(&self, s: u32) -> u8; }
/// THE RECORD MAKER'S PLACES: 240 recorded sets of up to 8 tries by kind of leader, only their tries of the slot itself, in the order of the set (pat.npz "now", not thinned: the study's records were made with
/// them, the book's own are markhor.rs `Places`)
pub struct Pats { pub sha256: String, p: Vec<Vec<Vec<f64>>> }
impl Pats {
    pub fn from_bytes(b: &[u8]) -> Result<Pats, String> {
        let (h, b, sha256) = buyers::head(b, b"MK2N\x01\0\0\0", None)?; if h["patterns"] != 240 { return Err("patterns".into()); } let (mut k, mut p) = (0, Vec::new());
        for _ in 0..4 { let mut v = Vec::new(); for _ in 0..240 { let n = *b.get(k).ok_or("cut short")? as usize; k += 1; let x: Vec<f64> = b.get(k..k + 8 * n).ok_or("cut short")?.chunks_exact(8).map(|x| f64::from_le_bytes(x.try_into().unwrap())).collect(); k += 8 * n; v.push(x); } p.push(v); }
        if k != b.len() { return Err("bytes left over".into()); } Ok(Pats { sha256, p })
    }
    pub fn embedded() -> &'static Pats { static P: std::sync::OnceLock<Pats> = std::sync::OnceLock::new(); P.get_or_init(|| Pats::from_bytes(include_bytes!("mk2_tables/places_pool.bin")).expect("mk2_tables/places_pool.bin")) }
}

/// a check that opened in slot s: the trades behind which one of the 240 try-sets would have bought (the trade's number in the pool, how many sets)
#[derive(Clone, Debug, Default)]
struct Fills { e: Vec<(u64, u32)> }
impl Fills {
    fn share(&self) -> f32 { let mut f = 0f32; for x in &self.e { f = (f as f64 + x.1 as f64 / 240.0) as f32; } f }
}

// ---------------------------------------------------------------------------------------------------------------- the pools
#[derive(Clone, Debug, Default)]
struct Hd { g: u32, tok: f64, btok: f64, cost: f64, mx: f64, real: f64, grad: f64, fs: u32, lb: u32, ls: u32, nb: u32, ns: u32, gap: f32, lfr: f32, lbq: f32, bun: bool, cre: bool, cur: bool, sold: bool, dip: bool }
#[derive(Clone, Copy, Debug, Default)]
struct Cl { n: i32, ns: i32, ls: u32, gap: f32 }
#[derive(Clone, Copy, Debug, Default)]
struct Tr8 { s: u32, w: f32, r: f32, mx: f32, np: f32 }
/// what a slot had, of the last 128
#[derive(Clone, Copy, Debug, Default)]
struct Sl { s: u32, p: f32, b: f32, sl: f32, q: f32, mx: f32, a: f32, nb: u16, ns: u16, nw: u16, nd: u16 }
/// a fall in slot s nobody was named for: its two buys (limit 8 % and 12 %), what they made (told later)
#[derive(Clone, Debug, Default)]
struct Bv { s: u32, ev: u8, f8: Fills, f12: Fills, n8: f32, n12: f32, v8: f32, v12: [f32; 2] }
/// a holder whose sale opened a check, waiting for its money
#[derive(Clone, Debug)]
struct Us { s: u32, g: u32, f: Fills }
/// a holder as he stood at the end of slot t
#[derive(Clone, Copy, Debug)]
struct Snap { g: u32, bal: f64 }
#[derive(Default)]
struct Pool {
    m8: u64, on: bool, done: bool, cs: u32, launch: u32, creg: u32, cre: u64, px: f64, yy: f64, y: f64, pk: f64, p0: f64, lt: u32, pks: u32, r: Vec<Sl>, h: Vec<Hd>, hx: FxHashMap<u32, u32>, top: Vec<u32>, thr: f64, dirty: bool,
    htot: f64, gleft: f64, gtot: f64, nh: i32, nbt: i32, nst: i32, npair: i32, lpair: u32, obuy: f64, nd: i32, sb1: f64, nb1: i32, ld: u32, lds: f32, ldp: f64, tr: Vec<Tr8>, cl: FxHashMap<u32, Cl>, dip: Vec<u32>, nfv: f32, sfv: f32, lfv: f32, tfv: u32,
    ev: Vec<Ev>, /// trades taken out in front of `ev`
    base: u64, /// the last trade's place as it came
    li: u32, bv: VecDeque<Bv>, us: VecDeque<Us>, snap: VecDeque<(u32, f64, Vec<Snap>)>, curve: Vec<Cv>, /// not everything of this pool was seen: nothing may be said of it before this slot
    blind: u32, whole: bool, /// the others' tries of the last slots: slot, place
    at: VecDeque<(u32, u32)>, /// given up at this slot: the money of what opened before is still worked out
    end: u32,
}
/// a curve trade of a coin before its pool opened, as it came: slot, wallet, tokens, lamports
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cv { pub s: u32, pub i: u16, pub buy: bool, pub own: bool, pub u: u64, pub sol: f64, pub tok: f64 }
/// a pool opens
#[derive(Clone, Debug, Default)]
pub struct Open { pub s: u32, pub m8: u64, /// the coin's creator, the slot of its first trade on the curve
    pub cre: u64, pub launch: u32, pub curve: Vec<Cv>, /// its whole life was seen
    pub whole: bool }
/// a holder the pools' facts were made for
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Row { pub p: u32, pub s: u32, pub h: u64, pub rk: u8, pub age: u32, pub px: f64, pub yy: f64, pub xd: f32, pub bal: f64, /// `bal` in 1e15 units as the study keeps it
    pub sh: f32, pub ok: bool }
#[derive(Clone, Debug, Default)]
pub struct Counts { pub trades: u64, pub tries: u64, pub late: u64, pub unknown: u64, pub pool_slots: u64, pub rows: u64, pub gate: u64, pub sales: u64, pub falls: u64, pub done: u64 }
#[derive(Clone, Copy)]
struct Pend { ty: u8, p: u32, g: u32, v: f64, a: f32, b: f32, d: f32 }

/// THE COUNTERS
pub struct Core {
    pub w: Recs, pools: Vec<Pool>, act: Vec<u32>, /// pools given up less than 80 slots ago
    gone: Vec<u32>, ring: Vec<Vec<Pend>>, tq: Vec<Vec<(u32, u32)>>, mkn: [f64; 2], mks: [f64; 2], s0: u32, pub closed: u32, buf: Vec<(u32, Ev)>, tbuf: Vec<(u32, u64, u32, u32)>, /// 201 numbers for every row of the last `close` the gate was asked about
    pub x: Vec<f32>, pub n: Counts,
}
impl Core {
    pub fn new(w: Recs) -> Core { Core { w, pools: Vec::new(), act: Vec::new(), gone: Vec::new(), ring: vec![Vec::new(); 256], tq: vec![Vec::new(); 32], mkn: [0.0; 2], mks: [0.0; 2], s0: 0, closed: 0, buf: Vec::new(), tbuf: Vec::new(), x: Vec::new(), n: Counts::default() } }
    pub fn pools(&self) -> usize { self.pools.len() }
    pub fn followed(&self) -> usize { self.act.len() }
    pub fn holders(&self) -> usize { self.act.iter().map(|p| self.pools[*p as usize].h.len()).sum() }
    pub fn mint8(&self, p: u32) -> u64 { self.pools[p as usize].m8 }
    pub fn opened(&self, p: u32) -> u32 { self.pools[p as usize].cs }
    /// a pool's trades still in memory (sorted, their places as the book counts them)
    pub fn trades(&self, p: u32) -> &[Ev] { &self.pools[p as usize].ev }
    pub fn open(&mut self, o: Open) -> u32 { self.pools.push(Pool { m8: o.m8, cs: o.s, launch: o.launch, cre: o.cre, curve: o.curve, whole: o.whole, ..Default::default() }); (self.pools.len() - 1) as u32 }
    /// the curve's trades of a coin, before the slot of its pool's opening is closed (they come over another stream, some of them behind the opening itself)
    pub fn curve(&mut self, p: u32, launch: u32, whole: bool, mut v: Vec<Cv>) { v.sort_by_key(|x| (x.s, x.i)); let q = &mut self.pools[p as usize]; q.launch = launch; q.whole &= whole; q.curve = v; }
    /// the state of a pool: age is counted from `opened`
    pub fn alive(&self, p: u32) -> bool { self.pools[p as usize].on }
    /// its price limit's ground and its SOL as of the last trade of all closed slots
    pub fn price(&self, p: u32) -> (f64, f64) { let q = &self.pools[p as usize]; (q.px, q.yy) }
    /// a trade of the slot that is open (its wallet as an id); one that comes later than its slot is counted, and its pool is blind for a while
    pub fn trade(&mut self, p: u32, user: u64, mut e: Ev) {
        self.n.trades += 1; if self.closed != 0 && e.s <= self.closed { self.n.late += 1; self.pools[p as usize].blind = self.closed + 8; e.s = self.closed + 1; e.i = 0; }
        e.g = self.w.gid(user); self.buf.push((p, e));
    }
    /// a try of somebody on a pool's coin: once for each (wallet, pool, slot); `i`: its place (`NO_PLACE`: not known)
    pub fn try_(&mut self, p: u32, user: u64, i: u32, s: u32) { self.tbuf.push((p, user, i, s.max(self.closed + 1))); }
    /// the places of the others' tries on a pool in slot `s`
    pub fn tried(&self, p: u32, s: u32) -> Vec<u32> { let mut v: Vec<u32> = self.pools[p as usize].at.iter().filter(|x| x.0 == s).map(|x| x.1).collect(); v.sort_unstable(); v }
    /// something was not seen: nothing may be said of any pool that is open now (they are young for a minute only: the next ones count)
    pub fn hole(&mut self) { for q in &mut self.pools { q.whole = false; } }

    /// SLOT t IS OVER: the records, then the rows for slot t + 2. `keep(x)`: the gate; the numbers of a row it keeps stay in `self.x`. Order of everything: the study's
    pub fn close(&mut self, t: u32, sl: &dyn Slots, keep: &mut dyn FnMut(&[f32; NX]) -> bool, rows: &mut Vec<Row>) {
        rows.clear(); self.x.clear(); let mut v = std::mem::take(&mut self.buf); let mut tr = std::mem::take(&mut self.tbuf);
        // (live, a slot is closed a few ms into the next one: what has come of that one waits for its own turn)
        if v.iter().any(|x| x.1.s > t) { v.retain(|x| { let y = x.1.s <= t; if !y { self.buf.push(*x); } y }); } if tr.iter().any(|x| x.3 > t) { tr.retain(|x| { let y = x.3 <= t; if !y { self.tbuf.push(*x); } y }); }
        if self.s0 == 0 { if v.is_empty() { self.closed = t; return; } self.s0 = t; }
        // ---- the trades: by pool and place; what stands two places behind another of the pool counts as the same place; then all pools by place
        v.sort_by_key(|x| (x.0, x.1.i, x.1.j)); let mut z = 0;
        while z < v.len() { let p = v[z].0; let mut li = 0u32; let mut k = z; while k < v.len() && v[k].0 == p { let i0 = v[k].1.i; if k > z && i0 - li <= 2 { v[k].1.i = v[k - 1].1.i; } li = i0; k += 1; } z = k; }
        let mut had: Vec<u32> = Vec::new(); for x in &v { if had.last() != Some(&x.0) { had.push(x.0); } }
        for x in &v { let c = &mut self.pools[x.0 as usize]; if !c.done || t < c.end + 80 { c.ev.push(x.1); } } v.sort_by_key(|x| x.1.i); for (p, e) in &v { self.apply(*p, e, t); }
        // ---- the tries of others
        let q = (t & 31) as usize; self.tq[q].clear(); let mut one: FxHashSet<(u32, u64)> = FxHashSet::default(); tr.retain(|x| one.insert((x.0, x.1)));
        for (p, u, i, _) in &tr {
            if !self.pools[*p as usize].on { continue; } self.n.tries += 1; if *i != NO_PLACE { self.pools[*p as usize].at.push_back((t, *i)); } let g = self.w.gid(*u); self.tq[q].push((*p, g)); let v = self.w.x(g).tv / (self.w.w(g).tn + 40.0) * 1000.0;
            let r = &mut self.pools[*p as usize].tr[q]; if r.s != t { *r = Tr8 { s: t, ..Default::default() }; } r.w += 1.0; r.r += v; if v > r.mx { r.mx = v; } r.np += (v as f64 > 0.05) as u8 as f32;
        }
        // ---- what opened in this slot (its places are known, its money comes later), and the money that is known now
        for p in &had { self.checks(*p, t, sl); } self.money(t);
        if t >= self.s0 + 20 { let l = std::mem::take(&mut self.tq[((t - 20) & 31) as usize]); for (p, g) in &l {
            self.w.dec(*g, t); self.w.wm(*g).tn += 1.0; let mut a = 0f32; let b = &self.pools[*p as usize].bv;
            for d in 0..3 { if let Some(e) = b.iter().find(|e| e.s == t - 20 + d) { if e.ev & 4 != 0 { a += (-0.15f32).max(0.2f32.min((e.v12[0] + e.v12[1]) / 2.0 - 0.0029f32 * e.n12)); } } }
            if a != 0.0 { self.w.xm(*g).tv += a; }
        } self.tq[((t - 20) & 31) as usize] = l; }
        let l = std::mem::take(&mut self.ring[(t & 255) as usize]);
        for q in &l {
            if q.ty == 6 { let x = self.w.xm(q.g); x.usn += 1.0; x.us_f += q.d; x.us1 += q.a; x.us5 += q.b; continue; }
            let c = &mut self.pools[q.p as usize]; let r = (-1f64).max(1f64.min((c.px / q.v).ln())) as f32;
            match q.ty { 1 => { let w = self.w.wm(q.g); w.nfol += 1.0; w.sfol += r; } 4 => self.w.xm(q.g).sdb += r, 2 => { self.w.xm(q.g).sb1 += r; c.sb1 += r as f64; c.nb1 += 1; } _ => self.w.xm(q.g).sb10 += r }
        }
        let mut l = l; l.clear(); self.ring[(t & 255) as usize] = l;
        if t >= self.s0 + 75 {
            for a in &self.act { let c = &mut self.pools[*a as usize]; let Some(e) = c.bv.iter().find(|e| e.s == t - 72) else { continue }; if e.ev & 2 == 0 || !(e.n8 > 0.0) { continue; }
                let v = (-0.2f64).max(0.3f64.min(e.v8 as f64 / e.n8 as f64 - 0.0029)) as f32; c.nfv += 1.0; c.sfv += v; c.lfv = v; c.tfv = t; for z in 0..2 { self.mkn[z] += e.n8 as f64; self.mks[z] += (v * e.n8) as f64; } }
            for (z, h) in [1000.0, 10000.0f64].iter().enumerate() { let f = (-1.0 / h).exp2(); self.mkn[z] *= f; self.mks[z] *= f; }
        }
        // ---- the rows for slot t + 2
        let mut z = 0; while z < self.act.len() {
            let p = self.act[z]; let c = &mut self.pools[p as usize]; if t.wrapping_sub(c.lt) as i32 > IDLE as i32 || c.yy < SMALL { self.n.done += 1; c.on = false; c.done = true; let o = std::mem::take(c); *c = Pool { m8: o.m8, cs: o.cs, launch: o.launch, done: true, end: t, px: o.px, lt: o.lt, ev: o.ev, base: o.base, bv: o.bv, us: o.us, snap: o.snap, ..Default::default() }; self.gone.push(p); self.act.swap_remove(z); continue; } z += 1;
            let j = t as usize % RN; if c.r[j].s == t { c.r[j].p = c.px.ln() as f32; } self.rows_of(p, t, keep, rows);
            let c = &mut self.pools[p as usize]; let n = c.ev.partition_point(|e| e.s + KEEP < t).saturating_sub(1); if n > 64 { c.ev.drain(..n); c.base += n as u64; } while c.bv.front().is_some_and(|b| b.s + 80 < t) { c.bv.pop_front(); } while c.at.front().is_some_and(|b| b.0 + 40 < t) { c.at.pop_front(); }
        }
        if self.gone.iter().any(|p| self.pools[*p as usize].end + 80 < t) { let q = &mut self.pools; self.gone.retain(|p| { let c = &mut q[*p as usize]; let y = c.end + 80 >= t; if !y { *c = Pool { m8: c.m8, cs: c.cs, done: true, px: c.px, end: c.end, ..Default::default() }; } y }); }
        self.closed = t; if self.buf.is_empty() { v.clear(); self.buf = v; } if self.tbuf.is_empty() { tr.clear(); self.tbuf = tr; }
    }
    fn hd(c: &mut Pool, g: u32, t: u32) -> (usize, bool) { if let Some(i) = c.hx.get(&g) { return (*i as usize, false); } let i = c.h.len(); c.hx.insert(g, i as u32); c.h.push(Hd { g, fs: t, ..Default::default() }); c.cl.entry(t).or_default().n += 1; (i, true) }
    fn settop(c: &mut Pool, y: usize, old: f64) {
        let k = c.h[y].tok; let y = y as u32; if c.top.contains(&y) { if k < old && k < c.thr { c.dirty = true; } return; } if c.top.len() < NTOP { c.top.push(y); return; }
        let mut m = 0; for z in 1..NTOP { if c.h[c.top[z] as usize].tok < c.h[c.top[m] as usize].tok { m = z; } } let mk = c.h[c.top[m] as usize].tok; if k > mk { c.thr = c.thr.max(mk); c.top[m] = y; } else { c.thr = c.thr.max(k); }
    }
    fn fixtop(c: &mut Pool) {
        if !c.dirty { return; } c.dirty = false; let mut v: Vec<(f64, u32)> = c.h.iter().enumerate().filter(|h| h.1.tok > 1e11).map(|h| (-h.1.tok, h.0 as u32)).collect(); v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let n = v.len().min(NTOP); c.top.clear(); c.top.extend(v[..n].iter().map(|x| x.1)); c.thr = if v.len() > n { -v[n].0 } else { 0.0 };
    }
    /// the pool's first trade: the curve's trades of the coin become its holders and records
    fn first(&mut self, p: u32, x: &Ev, t: u32) {
        let creg = self.w.gid(self.pools[p as usize].cre); let c = &mut self.pools[p as usize]; c.on = true; self.act.push(p); c.r = vec![Sl::default(); RN]; c.tr = vec![Tr8::default(); 32]; c.px = x.yy0 / x.y0; c.p0 = c.px; c.pk = c.px; c.pks = t; c.creg = creg;
        for r in std::mem::take(&mut c.curve) {
            if r.s > t { break; } let g = self.w.gid(r.u); let (i, _) = Self::hd(c, g, r.s); let h = &mut c.h[i]; h.cur = true; h.cre |= g == creg;
            if r.buy { h.tok += r.tok; h.btok += r.tok; h.cost += r.sol * 1.0125; h.lb = r.s; h.nb += 1; if r.s <= c.launch + 1 { h.bun = true; } }
            else {
                let f = if h.tok > 0.0 { 1f64.min(r.tok / h.tok) } else { 1.0 }; let w = self.w.wm(g);
                if !h.sold { h.sold = true; w.nsold += 1.0; let lh = ((r.s - h.fs) as f64).ln_1p(); add(&mut w.shold, lh); add(&mut w.shold2, lh * lh); add(&mut w.smult, 0.02f64.max(if h.btok > 0.0 { (r.sol / r.tok) / (h.cost / h.btok) } else { 1.0 }).ln()); add(&mut w.sfr, f); }
                if h.ls != 0 && r.s > h.ls { w.ngap += 1.0; add(&mut w.sgap, ((r.s - h.ls) as f64).ln_1p()); }
                let q = c.cl.entry(h.fs).or_default(); if h.ns == 0 { q.ns += 1; } q.ls = r.s; h.ls = r.s; h.ns += 1; h.real += r.sol * 0.9875; h.tok = 0f64.max(h.tok - r.tok); h.lfr = f as f32;
            }
            h.mx = h.mx.max(h.tok); if !r.own { let w = self.w.wm(g); w.la = w.la.max(r.s); }
        }
        for y in 0..c.h.len() { let h = &mut c.h[y]; h.grad = h.tok; let k = h.tok; c.gtot += k; c.htot += k; if k > 1e12 { c.nh += 1; } Self::settop(c, y, 0.0); } c.gleft = c.gtot;
    }
    fn apply(&mut self, p: u32, x: &Ev, t: u32) {
        { let c = &self.pools[p as usize]; if !c.on { if c.done { return; } self.first(p, x, t); } }
        let c = &mut self.pools[p as usize]; let j = t as usize % RN; if c.r[j].s != t { c.r[j] = Sl { s: t, ..Default::default() }; }
        let (pv, q) = (c.px, x.q as f64 / 1e9); c.px = x.yy1() / x.y1(); c.yy = x.yy1(); c.y = x.y1(); c.lt = t; c.r[j].p = 0.0; add(&mut c.r[j].a, (c.px / pv).ln().abs()); if x.own { return; }
        let g = x.g; self.w.actv(g, t); self.w.wm(g).act += 1.0; let (hi, nw) = Self::hd(c, g, t); let r = &mut c.r[j]; let h = &mut c.h[hi]; h.cre |= g == c.creg; let (old, ub, b) = (h.tok, x.ub as f64, x.b as f64); let far = ((t + 10) & 255) as usize;
        if x.buy {
            c.nbt += 1; add(&mut r.b, q); r.nb += 1; { let w = self.w.w(g); r.q += w.sfol / (w.nfol + 5.0); } if q > r.mx as f64 { r.mx = q as f32; } if nw { r.nw += 1; }
            if c.nd != 0 && t - c.ld <= 1 && q >= 0.05 { self.w.xm(g).ndb += 1.0; self.ring[far].push(Pend { ty: 4, p, g, v: c.px, a: 0.0, b: 0.0, d: 0.0 }); }
            if !h.dip && self.w.x(g).ndb >= 5.0 { h.dip = true; c.dip.push(hi as u32); }
            if t <= c.cs + 1 && q > c.obuy { c.obuy = q; } h.tok = ub + b; h.btok += b; h.cost += x.q as f64 * 1.0125; h.lb = t; h.lbq = q as f32; h.nb += 1; self.ring[far].push(Pend { ty: 1, p, g, v: c.px, a: 0.0, b: 0.0, d: 0.0 });
            if c.px > c.pk { c.pk = c.px; c.pks = t; } if q >= 15.0 && r.sl >= 15.0 { c.npair += 1; c.lpair = t; }
        } else {
            c.nst += 1; add(&mut r.sl, q); r.ns += 1; let f = if ub > 0.0 { 1f64.min(b / ub) } else { 1.0 }; let ab = if h.btok > 0.0 { h.cost / h.btok } else { 0.0 }; let mult = if ab > 0.0 { (x.q / x.b) as f64 / ab } else { 1.0 };
            if !h.sold { h.sold = true; if !nw { let w = self.w.wm(g); w.nsold += 1.0; let lh = ((t - h.fs) as f64).ln_1p(); add(&mut w.shold, lh); add(&mut w.shold2, lh * lh); add(&mut w.smult, mult.max(0.02).ln()); add(&mut w.sfr, f); } }
            if h.grad > 5e11 && h.tok > 0.0 { let lg = ((t.wrapping_sub(c.cs)) as f64).ln_1p(); let w = self.w.xm(g); w.gsn += 1.0; add(&mut w.gsm, lg); add(&mut w.gs2, lg * lg); c.gleft -= h.grad.min(b); h.grad = -1.0; }
            if h.ls != 0 && t > h.ls { let lg = ((t - h.ls) as f32).ln_1p(); let w = self.w.wm(g); w.ngap += 1.0; w.sgap += lg; h.gap = if h.gap != 0.0 { h.gap.mul_add(0.6, 0.4 * lg) } else { lg }; }
            { let q = c.cl.entry(h.fs).or_default(); if h.ns == 0 { q.ns += 1; } if q.ls != 0 && t > q.ls { let d = (t - q.ls) as f32; q.gap = if q.gap != 0.0 { q.gap.mul_add(0.6, 0.4 * d) } else { d }; } q.ls = t; }
            h.ls = t; self.w.wm(g).ls = t; h.ns += 1; h.lfr = f as f32; h.real += x.q as f64 * 0.9875; h.tok = 0f64.max(ub - b);
            if h.tok < 0.05 * h.btok && h.btok > 0.0 { let r = (-3f64).max(3f64.min((h.real - h.cost) / 1e9)) as f32; let w = self.w.wm(g); w.pnl += r; w.nclose += 1.0; w.nwin += (r > 0.0) as u8 as f32; h.cost = 0.0; h.btok = h.tok; h.real = 0.0; }
            let dr = 1.0 - c.px / pv; if q >= 15.0 && r.mx >= 15.0 { c.npair += 1; c.lpair = t; }
            if dr >= 0.05 { self.w.xm(g).nd += 1.0; c.nd += 1; r.nd += 1; c.ld = t; c.lds = dr as f32; c.ldp = c.px; for (d, ty) in [(1, 2u8), (10, 3)] { self.ring[((t + d) & 255) as usize].push(Pend { ty, p, g, v: c.px, a: 0.0, b: 0.0, d: 0.0 }); } }
        }
        self.w.wm(g).la = t; let h = &mut c.h[hi]; h.mx = h.mx.max(h.tok); let k = h.tok; c.htot += k - old; if (old > 1e12) != (k > 1e12) { c.nh += if k > 1e12 { 1 } else { -1 }; } Self::settop(c, hi, old);
    }
    /// which of the 240 try-sets buy in slot s: behind the first trade at or before one of their places where the price is under `lim` and `cum` tokens are sold
    fn fire(v: &[Ev], base: u64, a: usize, s: u32, lim: f64, cum: Option<(&[f64], f64)>, sl: &dyn Slots) -> Fills {
        let mut o = Fills::default(); let n0 = sl.txs(s) as f64;
        for p in &Pats::embedded().p[sl.lead(s).min(3) as usize] { for f in p {
            let ix = (f * n0) as u32; let mut r = a; while r < v.len() && v[r].s == s && v[r].i <= ix { r += 1; } if r == a { continue; } let e = r - 1; if v[e].px() > lim { continue; } if let Some((c, need)) = cum { if c[e - a] < need { continue; } }
            let k = base + e as u64; match o.e.iter_mut().find(|q| q.0 == k) { Some(q) => q.1 += 1, None => o.e.push((k, 1)) } break;
        } } o
    }
    /// the checks that opened in slot s = t: a fall nobody was named for, and the sales of the big holders of the end of slot t - 2
    fn checks(&mut self, p: u32, t: u32, sl: &dyn Slots) {
        let c = &mut self.pools[p as usize]; if !c.on && !(c.done && t < c.end + 40) { return; } let a = c.ev.partition_point(|e| e.s < t); let v = &c.ev; if a == v.len() { return; }
        let r = v.partition_point(|e| e.s + 2 <= t);
        if r > 0 {
            let rf = v[r - 1].px(); let mn = v[a..].iter().map(|e| e.px()).fold(1e300, f64::min);
            if mn <= rf * (1.0 - 0.05) {
                let mut b = Bv { s: t, ..Default::default() };
                for (x, lm) in [0.05, 0.08, 0.12].into_iter().enumerate() { let lim = rf * (1.0 - lm); if mn > lim { continue; } if a > 0 && v[a - 1].px() <= lim { b.ev |= 16; continue; } b.ev |= 1 << x; if x == 1 { b.f8 = Self::fire(v, c.base, a, t, lim, None, sl); } if x == 2 { b.f12 = Self::fire(v, c.base, a, t, lim, None, sl); } }
                if b.ev != 0 { b.n8 = b.f8.share(); b.n12 = b.f12.share(); c.bv.push_back(b); self.n.falls += 1; }
            }
        }
        // the holders who stood there at the end of slot t - 2
        while c.snap.front().is_some_and(|x| x.0 + 2 < t) { c.snap.pop_front(); } let Some((_, rf, u)) = c.snap.front().filter(|x| x.0 + 2 == t) else { return };
        for h in u {
            let mut cum = 0.0; for e in v[..a].iter().rev().take_while(|e| e.s + 1 == t) { if e.g == h.g { cum += if e.buy { -(e.b as f64) } else { e.b as f64 }; } }
            let (c0, mut any, mut mx) = (cum, false, cum); let mut cu = Vec::new(); if !v[a..].iter().any(|e| e.g == h.g && !e.buy) { continue; }
            for e in &v[a..] { if e.g == h.g { cum += if e.buy { -(e.b as f64) } else { e.b as f64 }; any |= !e.buy; } cu.push(cum); mx = mx.max(cum); }
            if !any || !((mx / h.bal) as f32 as f64 >= 0.1) { continue; } let mut ev = false; let mut f = Fills::default();
            for (g, (need, lm)) in [(0.5, 0.08), (0.1, 0.05), (0.5, 0.12), (0.9, 0.05)].into_iter().enumerate() {
                let (nd, lim) = (need * h.bal, rf * (1.0 - lm)); if c0 >= nd && v[a - 1].px() <= lim { continue; } if !v[a..].iter().zip(&cu).any(|(e, c)| *c >= nd && e.px() <= lim) { continue; } ev = true; if g == 1 { f = Self::fire(v, c.base, a, t, lim, Some((&cu, nd)), sl); }
            }
            if ev { self.n.sales += 1; c.us.push_back(Us { s: t, g: h.g, f }); }
        }
    }
    /// the money of what opened: the 5-slot way out 17 slots later, the quiet one 30 slots later
    fn money(&mut self, t: u32) {
        for p in self.act.iter().chain(&self.gone) {
            let c = &mut self.pools[*p as usize]; let (v, base) = (&c.ev, c.base); let val = |f: &Fills, s: u32, caut: bool, x: Exit| { let mut o = 0f32; for (k, n) in &f.e { if *k < base { continue; } o = (o as f64 + *n as f64 / 240.0 * hold(v, (*k - base) as usize, s, SP, caut, x).0) as f32; } o };
            for b in c.bv.iter_mut() { if b.s + 17 == t && b.ev & 4 != 0 { b.v12 = [val(&b.f12, b.s, false, FIVE), val(&b.f12, b.s, true, FIVE)]; } if b.s + 30 == t && b.ev & 2 != 0 { b.v8 = val(&b.f8, b.s, false, QUIET2); } }
            while c.us.front().is_some_and(|u| u.s + 30 <= t) {
                let u = c.us.pop_front().unwrap(); let f = u.f.share(); let cl = |v: f32| (-0.2f64).max(0.3f64.min(v as f64 - 0.0029 * f as f64)) as f32;
                self.ring[((u.s + 68) & 255) as usize].push(Pend { ty: 6, p: *p, g: u.g, v: 0.0, a: cl(val(&u.f, u.s, false, QUIET2)), b: cl(val(&u.f, u.s, false, FIVE)), d: f });
            }
        }
    }
    fn rows_of(&mut self, p: u32, t: u32, keep: &mut dyn FnMut(&[f32; NX]) -> bool, rows: &mut Vec<Row>) {
        let s = t + 2; let c = &mut self.pools[p as usize]; if t - c.lt > 20 || s < c.cs + 2 { return; } self.n.pool_slots += 1; Self::fixtop(c);
        let mut tp = c.top.clone(); { let h = &c.h; tp.sort_by(|a, b| h[*b as usize].tok.total_cmp(&h[*a as usize].tok)); } let (y, yy) = (c.y, c.yy); let p2 = |x: f64| x * x;
        let mut u: Vec<(u32, f64)> = Vec::new(); for k in &tp { if u.len() >= NUM { break; } let xd = 1.0 - p2(y / (y + c.h[*k as usize].tok)); if xd < XMIN { break; } u.push((*k, xd)); }
        c.snap.push_back((t, c.px, u.iter().map(|x| Snap { g: c.h[x.0 as usize].g, bal: c.h[x.0 as usize].tok }).collect())); if s - c.cs >= YOUNG { return; }
        let na = f64::NAN; let w = &mut self.w; let l1 = |x: u32| (x as f64).ln_1p(); let mut f = [0f32; NX]; let mut n = 0; macro_rules! f { ($($v:expr),+ $(,)?) => { $(f[n] = ($v) as f32; n += 1;)+ } }
        let yn = yy / 1e9; let l0 = c.px.ln(); let lp = |back: u32| -> f64 { for d in back..RN as u32 - 1 { if t >= d { let r = &c.r[(t - d) as usize % RN]; if r.s == t - d { return r.p as f64; } } } c.p0.ln() };
        let (mut wb, mut wn) = ([[0f64; 4]; 5], [[0i32; 4]; 5]); { let (mut b, mut sl, mut q, mut a) = (0f64, 0f64, 0f64, 0f64); let mut k = [0i32; 4]; let mut wi = 0; let (mut m, mut mxa) = (0f64, 99);
            for d in 0..100u32 { let r = &c.r[t.wrapping_sub(d) as usize % RN]; if r.s == t.wrapping_sub(d) { b += r.b as f64; sl += r.sl as f64; q += r.q as f64; k[0] += r.nb as i32; k[1] += r.ns as i32; k[2] += r.nw as i32; k[3] += r.nd as i32; a += r.a as f64; if d < 10 && r.mx as f64 > m { m = r.mx as f64; mxa = d; } }
                if matches!(d, 0 | 2 | 9 | 29 | 99) { wb[wi] = [b / yn, sl / yn, if k[0] != 0 { q / k[0] as f64 } else { 0.0 }, a]; wn[wi] = k; wi += 1; } }
            f!(l1(s - c.cs), ((c.cs as i64 - c.launch as i64).max(0) as f64).ln_1p());
            f!((yy / y * 1e6).ln(), yn.ln(), l0 - lp(1), l0 - lp(2), l0 - lp(3), l0 - lp(5), l0 - lp(10), l0 - lp(30), l0 - lp(100), (c.px / c.p0).ln(), (c.px / c.pk).ln(), l1(t - c.pks), t - c.lt);
            for z in 0..5 { f!(wb[z][0], wb[z][1], wn[z][0], wn[z][1], wn[z][2], wb[z][2], wb[z][3], wn[z][3]); }
            f!(m / yn, mxa, (c.nbt as f64).ln_1p(), (c.nst as f64).ln_1p(), c.npair, if c.npair != 0 { l1(t - c.lpair) } else { na }, c.obuy);
        }
        let (mut t3, mut t12, mut due, mut inp, mut kb, mut kw, mut gd, mut bd, mut bun, mut cre, mut gr) = (0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64);
        for (k, i) in tp.iter().take(N12).enumerate() {
            let h = &c.h[*i as usize]; let sh = h.tok / y; if k < 3 { t3 += sh; } t12 += sh; let (r, x) = (w.w(h.g), w.x(h.g)); if h.bun { bun += sh; } if h.cre { cre += sh; } if h.grad > 0.0 { gr += sh; }
            if r.nsold >= 2.0 && l1(t - h.fs) >= (r.shold / r.nsold) as f64 { due += sh; } if h.btok > 0.0 && h.cost > 0.0 && c.px / (h.cost / h.btok) > 1.3 { inp += sh; } if x.nd >= 2.0 { kb += sh * x.sb1 as f64 / x.nd as f64; kw += sh; } if r.nclose >= 5.0 { if r.pnl > 0.0 { gd += sh; } else { bd += sh; } }
        }
        f!((c.nh.max(0) as f64).ln_1p(), c.htot / y, t3, t12, c.gleft / y, if c.gtot > 0.0 { 1.0 - c.gleft / c.gtot } else { 0.0 }, c.gtot / 1e15, due, inp, if kw > 0.0 { kb / kw } else { na }, gd, bd, bun, cre, gr);
        { let (r, x) = (w.w(c.creg), w.x(c.creg)); f!(x.nd, dv(x.sb1, x.nd), dv(r.shold, r.nsold), dv(r.pnl, r.nclose)); }
        { let (mut mt, mut mn) = (0f64, 0i32); for a in tp.iter().take(N12) { let fs = c.h[*a as usize].fs; let (mut k, mut n) = (0f64, 0); for z in &tp { let h = &c.h[*z as usize]; if h.fs == fs { k += h.tok; n += 1; } } if k > mt { mt = k; mn = n; } } f!(mt / y, mn); }
        { let (mut fr, mut fq, mut ld, mut re, mut nf) = (0f64, 0f64, 0f64, 0f64, 0i32); for i in &c.dip { let h = &c.h[*i as usize]; let x = w.x(h.g); let la = h.lb.max(h.ls); let q = (x.sdb / (x.ndb + 5.0)) as f64; if h.tok * c.px < 1e7 { if t.wrapping_sub(la) < 3000 { fr += 1.0; fq += q; nf += 1; } } else { ld += h.tok / y; } if t.wrapping_sub(la) <= 20 { re += 1.0; } }
            f!(c.dip.len(), fr, if nf != 0 { fq / nf as f64 } else { na }, ld, re); }
        let (ns, nn) = (self.mks, self.mkn); let fv = c.nfv != 0.0; f!(c.nfv, c.sfv / (c.nfv + 2.0), if fv { c.lfv as f64 } else { na }, if fv { l1(t - c.tfv + 70) } else { na }, if nn[0] > 0.0 { ns[0] / nn[0] } else { na }, nn[0], if nn[1] > 0.0 { ns[1] / nn[1] } else { na });
        let nd = c.nd != 0; f!(u.len(), c.nd, if c.nb1 != 0 { c.sb1 / c.nb1 as f64 } else { na }, if nd { l1(t - c.ld) } else { na }, c.lds, if nd { (c.px / c.ldp).ln() } else { na });
        { let (mut w5, mut r5, mut m5, mut n5, mut w20, mut r20) = (0f64, 0f64, 0f64, 0f64, 0f64, 0f64); let mut z0 = Tr8::default(); for d in 0..20u32 { let r = &c.tr[(t.wrapping_sub(d) & 31) as usize]; if r.s != t.wrapping_sub(d) || r.s == 0 { continue; } if d == 0 { z0 = *r; } if d < 5 { w5 += r.w as f64; r5 += r.r as f64; m5 = m5.max(r.mx as f64); n5 += r.np as f64; } w20 += r.w as f64; r20 += r.r as f64; }
            f!(z0.w, z0.r, z0.mx, z0.np, w5, r5, m5, n5, w20, r20); }
        for k in 0..3 {
            let Some(i) = tp.get(k) else { f!(0.0); for _ in 0..11 { f!(na); } continue }; let h = &c.h[*i as usize]; let (r, x) = (w.w(h.g), w.x(h.g)); let held = l1(t - h.fs);
            f!(1.0 - p2(y / (y + h.tok)), if h.btok > 0.0 && h.cost > 0.0 { 0.02f64.max(c.px / (h.cost / h.btok)).ln() } else { na }, held, if r.nsold != 0.0 { held - (r.shold / r.nsold) as f64 } else { na }, h.ns, x.nd, dv(x.sb1, x.nd), x.us1 / (x.us_f + 1.0) * 1000.0, if h.lb != 0 { l1(t - h.lb) } else { na }, if h.ls != 0 { l1(t - h.ls) } else { na }, (h.grad > 0.0) as u8, if r.la != 0 { l1(t - r.la) } else { na });
        }
        debug_assert_eq!(n, NP); let ok = c.whole && t >= c.blind;
        // ---- the holders: who came in with whom, who holds the same
        for (a, (i, xd)) in u.iter().enumerate() {
            let h = &c.h[*i as usize]; let q = c.cl.get(&h.fs).copied().unwrap_or_default(); let (mut tn, mut tk) = (0i32, 0f64); for z in &tp { let z = &c.h[*z as usize]; if z.fs == h.fs { tn += 1; tk += z.tok; } }
            let mut nm = 0i32; for b in (0..a).rev() { if c.h[tp[b] as usize].tok < h.tok * 1.03 { nm += 1; } else { break; } } for b in a + 1..tp.len() { if c.h[tp[b] as usize].tok > h.tok * 0.97 { nm += 1; } else { break; } }
            w.actv(h.g, t); let (r, x) = (w.w(h.g), w.x(h.g)); n = NP; let held = l1(t - h.fs); let ma = |a: f32, b: f32| if b != 0.0 { (a / b) as f64 } else { na }; let (mh, mm, gm) = (ma(r.shold, r.nsold), ma(r.smult, r.nsold), ma(x.gsm, x.gsn));
            let sd = if r.nsold >= 3.0 { 0.01f64.max(r.shold2 as f64 / r.nsold as f64 - mh * mh).sqrt() } else { na }; let mu = if h.btok > 0.0 && h.cost > 0.0 { 0.02f64.max(c.px / (h.cost / h.btok)).ln() } else { na }; let la = l1(s - c.cs); let lls = if h.ls != 0 { l1(t - h.ls) } else { na }; let b1 = |v: bool| v as u8;
            f!(a + 1, h.tok / 1e15, *xd, mu, held, if h.lb != 0 { l1(t - h.lb) } else { na }, lls, h.nb, h.ns, if h.mx > 0.0 { h.tok / h.mx } else { 1.0 }, b1(h.grad > 0.0), b1(h.cur), b1(h.bun), b1(h.cre), if h.ns != 0 { h.lfr as f64 } else { na }, if h.gap != 0.0 { h.gap as f64 } else { na }, if h.gap != 0.0 { lls - h.gap as f64 } else { na }, h.real / 1e9, h.cost / 1e9, if h.lb != 0 && t - h.lb <= 5 { h.lbq } else { 0.0 });
            f!(r.nsold, mh, held - mh, (held - mh) / sd, sd, mm, mu - mm, ma(r.sfr, r.nsold), x.nd, ma(x.sb1, x.nd), ma(x.sb10, x.nd), x.usn, x.us1 / (x.us_f + 1.0) * 1000.0, x.us5 / (x.us_f + 1.0) * 1000.0, r.nclose, ma(r.pnl, r.nclose), ma(r.nwin, r.nclose), x.gsn, gm, if h.grad > 0.0 { la - gm } else { na },
                if x.gsn >= 3.0 { 0f64.max(x.gs2 as f64 / x.gsn as f64 - gm * gm).sqrt() } else { na }, ma(r.sgap, r.ngap), if r.ngap != 0.0 { lls - (r.sgap / r.ngap) as f64 } else { na }, if r.la != 0 { l1(t.wrapping_sub(r.la)) } else { na }, if r.ls != 0 { l1(t.wrapping_sub(r.ls)) } else { na }, r.act,
                q.n, q.ns, tn, tk / y, if q.ls != 0 { l1(t - q.ls) } else { na }, if q.ls != 0 && q.gap != 0.0 { ((t + 2 - q.ls) as f32 / q.gap) as f64 } else { na }, nm, if r.nfol != 0.0 { (r.sfol / (r.nfol + 5.0)) as f64 } else { na });
            debug_assert_eq!(n, NX); self.n.rows += 1; if !keep(&f) { continue; } self.n.gate += 1; self.x.extend_from_slice(&f);
            rows.push(Row { p, s, h: w.key(h.g), rk: (a + 1) as u8, age: s - c.cs, px: c.px, yy, xd: *xd as f32, bal: h.tok, sh: (h.tok / 1e15) as f32, ok });
        }
    }
}
/// a 32-bit sum that takes a 64-bit number, as C++ does it
#[inline] fn add(a: &mut f32, b: f64) { *a = (*a as f64 + b) as f32; }
#[inline] fn dv(a: f32, b: f32) -> f64 { if b != 0.0 { (a / b) as f64 } else { f64::NAN } }
#[cfg(test)]
#[path = "markhor_sleep_tests.rs"]
mod sleep_tests;
