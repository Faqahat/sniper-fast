// =====================================================================================================================
// dip114 SELLER 3 (sl3), NOTES ONLY: the boosted SELLER2 of the study BOOST10 (28 Dec), its frozen main line "CAREFUL + S+1". This file is pure: it works out what it would buy and what that would
// have made. Nothing in it, and nothing that calls it (bin/snipe_engine/ps118_sl3.rs), can send: there is no path from here to a lane, a lock or an offer.
//   THE LIST      V3's holders of slot s, one a coin (the best score), the limit chosen with bar 0, score over 6 m a buy, not a refused launch. SELLER's own picks are not in it.
//   THE FORECAST  the money of a buy in % of it, cautious, at 0.49 and at 0.98 SOL. 83 inputs: buyers.rs' 78, V3's score, SELLER's score (always empty), the limit as V3 gives it, the share, the kind of
//                 leader. Six targets (median / mean at two sizes, two teaching speeds: c49a .. m98b), each the mean of two forests; over them, V3's score and dip113's own forecast (st1_V) a straight line.
//   THE CHOICE    max(0.49 x f49, 0.98 x f98) over 1 (% of a SOL = 0.01 SOL): bought, at 0.98 when that one is the larger, else at 0.49. In 32-bit numbers, as the study.
//   THE TRIES     13, share 99 %, the limit x 1.5 (dip123: or x the factor of "sl3_limit_x", 1.0 .. 1.5, `Lx`), good for slot s AND s+1. Places: src/sl3_tables/places.bin (tools/sl3_places.py), MODELLED from the places of our 8 real tries. Two sets: "all" (all 13
//                 leave, the study) and "left" (the tries that really left in a dry run of this engine).
//   THE BOOK      the study's (cb.py `simc`), not SELLER2's: highest score first; one position; busy up to and with the slot the position ends in; a coin again 3 slots after its sale. A buy that landed in s+1
//                 has the first offer of s+1 "in the air": its fee is paid, and if it fills it is a second position, at cautious money on both lines.
//   THE MONEY     2 quiet slots, 25 at most, counted from the slot of the buy; 100 SOL; 0.0023 SOL a trip; the failed tries' fee whether it fills or not. plain = every buyer behind him buys as he did,
//                 cautious = the first buyers behind him bring only what we did not.
// =====================================================================================================================
use crate::buyers::{self, Core, Forest, T, NAMES, NX};
use crate::seller::KC;
use rustc_hash::FxHashMap;
use std::collections::VecDeque;

pub const NIN3: usize = NX + 5;
pub const MORE3: [&str; 5] = ["sc", "ss", "limit", "share", "lead"];
pub const TARGETS: [&str; 6] = ["c49a", "c49b", "c98a", "c98b", "m98a", "m98b"];
pub const SIZES: [f64; 2] = [0.49, 0.98];
/// the end of a position is the latest of these four sizes' (the study's table holds one end for all)
const ENDS: [f64; 4] = [0.49, 0.98, 1.47, 1.96];
pub const SHARE: f64 = 0.99;
/// the factor on V3's limit for the price alone: today's, and the one without a key
pub const LIMIT_X: f64 = 1.5;
/// dip123: what "sl3_limit_x" may say
pub const LIMIT_X_MIN: f64 = 1.0;
/// dip123 "sl3_limit_split": "half": THE SPLIT. The slots stand in stretches of 2 x SPLIT_SLOTS (64 slots, about 14 seconds); in each stretch one half takes the key's factor and the other today's 1.5, and a fixed draw
/// of the stretch's number says which half comes first. By the landing slot alone: whoever knows the slot knows the side. Exactly half of all slots, whole turns of 4 of a leader; and because the order is
/// drawn, no rhythm of the windows' ids (the send plan's odd / even) can run in step with it, as it could with a plain "every second block"
/// (32: longer than a position, 25 slots at most; on the 16,313 coin-slots of r153 shorter blocks leave the two sides closer to half each than 128 or 256 did)
pub const SPLIT_SLOTS: u32 = 32;
/// does the landing slot `s` stand on the key's side of the split?
pub fn split_new(s: u32) -> bool {
    let b = s / SPLIT_SLOTS; let mut x = (b as u64 / 2 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 30; x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9); x ^= x >> 27; x = x.wrapping_mul(0x94D0_49BB_1331_11EB); x ^= x >> 31;
    (b as u64 & 1) == (x & 1)
}
/// dip123: THE ONE FACTOR OF A PICK, fixed when it is made: price sent, notes and paper result read it here. `side`: "new" | "old" (the two sides of the split), "all" (no split), None: no key, nothing is written
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lx { pub x: f64, pub side: Option<&'static str> }
impl Lx {
    /// `x`: "sl3_limit_x"; `half`: "sl3_limit_split" is "half"; `s`: the landing slot
    pub fn of(x: f64, half: bool, s: u32) -> Lx { if half { if split_new(s) { Lx { x, side: Some("new") } } else { Lx { x: LIMIT_X, side: Some("old") } } } else { Lx { x, side: (x != LIMIT_X).then_some("all") } } }
}
/// V3's score a coin needs, SOL a buy
pub const CUT: f32 = 0.006;
pub const TRIES: u8 = 13;
pub const PATS: usize = 240;
pub const COST: f64 = 0.0023;
/// slots a coin waits after its sale
pub const GAP: u32 = 3;
/// failed tries of a coin-slot, SOL, all 13 leaving, by kind of leader (the study's feek.py, "M")
pub const FEE: [f64; 4] = [8.148e-5 + 5.0 * 1.02e-5, 8.148e-5 + 5.0 * 5.1e-6, 3.9673e-5 + 5.0 * 5.1e-6, 8.148e-5 + 5.0 * 1.02e-5];
const XI: u32 = 120;
const TOP: f64 = 100e9;
const FULL: f64 = 115e9;
const BUNDLE: u32 = 2;

/// THE MODEL FILE: b"SL3M\1\0\0\0", the JSON head {name, inputs[83], targets[6], forests[12] {base, trees, nodes}, line {m[9], sd[9], c49[10], c98[10]}, st1_bytes, upto, slot}, the twelve forests (buyers.rs'
/// layout), then dip113's whole BFM1 file of the forecast st1_V. Written by tools/sl3_export.py
#[derive(Clone, Debug)]
pub struct Model3 { pub name: String, pub sha256: String, pub slot: u32, pub head: serde_json::Value, f: Vec<Forest>, m: [f64; 9], sd: [f64; 9], b: [[f64; 10]; 2], pub st1: buyers::Model }
/// what it says of one holder: dip113's forecast, its own two, and the size (index into `SIZES`) if it buys
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Say { pub st1: f32, pub f: [f32; 2], pub size: Option<u8> }
pub fn choose(f49: f32, f98: f32) -> Option<u8> { let (a, b) = (0.49f32 * f49, 0.98f32 * f98); if a.max(b) > 1.0 { Some((b > a) as u8) } else { None } }
impl Model3 {
    pub const MAGIC: [u8; 8] = *b"SL3M\x01\0\0\0";
    pub fn from_bytes(b: &[u8], want: Option<&str>) -> Result<Model3, String> {
        let (h, mut b, sha256) = buyers::head(b, &Self::MAGIC, want)?;
        let list = |k: &str| -> Vec<String> { h[k].as_array().map(|v| v.iter().map(|x| x.as_str().unwrap_or("?").to_string()).collect()).unwrap_or_default() };
        if !list("inputs").iter().map(String::as_str).eq(NAMES.into_iter().chain(MORE3)) { return Err(format!("{} inputs, not this engine's {NIN3} in their order", list("inputs").len())); }
        if list("targets") != TARGETS { return Err("not the six targets in their order".into()); }
        let j = h["forests"].as_array().filter(|v| v.len() == 12).ok_or("not twelve forests")?;
        let f: Vec<Forest> = j.iter().enumerate().map(|(i, x)| Forest::read(x, &format!("{} {}", TARGETS[i / 2], i % 2), &mut b, NIN3)).collect::<Result<_, _>>()?;
        if h["st1_bytes"].as_u64() != Some(b.len() as u64) { return Err(format!("{} bytes behind the forests, not the {} of st1_V", b.len(), h["st1_bytes"])); }
        let st1 = buyers::Model::from_bytes(b, h["st1_sha256"].as_str()).map_err(|e| format!("st1_V: {e}"))?;
        let l = |k: &str, n: usize| -> Result<Vec<f64>, String> { h["line"][k].as_array().map(|v| v.iter().filter_map(|x| x.as_f64()).collect::<Vec<_>>()).filter(|v| v.len() == n && v.iter().all(|x| x.is_finite())).ok_or(format!("line: no {n} numbers \"{k}\"")) };
        let (m, sd) = (l("m", 9)?, l("sd", 9)?); if sd.iter().any(|x| *x <= 0.0) { return Err("line: a spread of 0".into()); }
        let slot = h["slot"].as_u64().unwrap_or(0) as u32; if slot == 0 || st1.slot != slot { return Err(format!("taught up to slot {slot}, its st1_V up to {}", st1.slot)); }
        Ok(Model3 { name: h["name"].as_str().unwrap_or("?").into(), sha256, slot, f, m: m.try_into().unwrap(), sd: sd.try_into().unwrap(), b: [l("c49", 10)?.try_into().unwrap(), l("c98", 10)?.try_into().unwrap()], st1, head: h })
    }
    pub fn trees(&self) -> usize { self.f.iter().map(|f| f.trees()).sum::<usize>() + self.st1.trees() }
    /// `x`: the 78 of `Core::ask`; `sc` V3's score, SOL a buy; `limit` 0.05 .. 0.15 as V3 gives it (not x 1.5)
    pub fn say(&self, x: &[f32; NX], sc: f32, limit: f32, lead: u8) -> Say {
        let st1 = self.st1.say(x, sc, limit, lead);
        let mut w = [0.0f64; NIN3]; for (a, b) in w.iter_mut().zip(x) { *a = *b as f64; } w[NX] = sc as f64; w[NX + 1] = f64::NAN; w[NX + 2] = limit as f64; w[NX + 3] = SHARE as f32 as f64; w[NX + 4] = lead as f64;
        let s = sc as f64; let mut g = [0.0f64; 9]; g[0] = (s * 1000.0).min(120.0); g[1] = (s * 1000.0).max(0.5).ln(); g[2] = if st1.is_nan() { 0.0 } else { st1.clamp(-20.0, 40.0) as f64 };
        for k in 0..6 { g[3 + k] = ((self.f[2 * k].raw(&w) + self.f[2 * k + 1].raw(&w)) / 2.0) as f32 as f64; }
        let y = |b: &[f64; 10]| (b[0] + (0..9).map(|i| (g[i] - self.m[i]) / self.sd[i] * b[i + 1]).sum::<f64>()) as f32; let f = [y(&self.b[0]), y(&self.b[1])];
        Say { st1, f, size: choose(f[0], f[1]) }
    }
}

/// THE PLACES: set 0 "all", 1 "left"; slot s, s+1; kind of leader. `left`: the part of the tries that leaves, by kind of leader (the fees of set 1 are this part of `FEE`)
pub struct Places3 { pub sha256: String, pub head: serde_json::Value, pub left: [f64; 4], p: Vec<(Vec<f64>, Vec<u32>)> }
pub const SETS: [&str; 2] = ["all", "left"];
impl Places3 {
    pub fn from_bytes(b: &[u8]) -> Result<Places3, String> {
        let (head, b, sha256) = buyers::head(b, b"SL3P\x01\0\0\0", None)?; if head["patterns"] != PATS || head["tries"] != TRIES { return Err(format!("{} patterns of {} tries", head["patterns"], head["tries"])); }
        let left: Vec<f64> = head["left"].as_array().map(|v| v.iter().filter_map(|x| x.as_f64()).filter(|x| *x > 0.0 && *x <= 1.0).collect()).unwrap_or_default(); let left = left.try_into().map_err(|_| "no part that leaves for the four kinds of leader")?;
        let (mut p, mut k) = (Vec::new(), 0);
        for _ in 0..16 {
            let c = b.get(k..k + PATS).ok_or("cut short")?; k += PATS; if c.iter().any(|x| *x > 3 * TRIES) { return Err(format!("a pattern of more than {} places", 3 * TRIES)); }
            let m: usize = c.iter().map(|x| *x as usize).sum(); let f: Vec<f64> = b.get(k..k + 8 * m).ok_or("cut short")?.chunks_exact(8).map(|x| f64::from_le_bytes(x.try_into().unwrap())).collect(); k += 8 * m;
            if f.iter().any(|x| !(0.0..=1.0).contains(x)) { return Err("a place outside the block".into()); }
            let mut e = 0; p.push((f, c.iter().map(|x| { e += *x as u32; e }).collect()));
        }
        if k != b.len() { return Err(format!("{} bytes too many", b.len() - k)); } Ok(Places3 { sha256, head, left, p })
    }
    pub fn embedded() -> &'static Places3 { static P: std::sync::OnceLock<Places3> = std::sync::OnceLock::new(); P.get_or_init(|| Places3::from_bytes(include_bytes!("sl3_tables/places.bin")).expect("sl3_tables/places.bin")) }
    pub fn of(&self, set: usize, late: usize, lead: usize, z: usize) -> &[f64] { let (f, e) = &self.p[set * 8 + late * 4 + lead.min(3)]; &f[if z == 0 { 0 } else { e[z - 1] as usize }..e[z] as usize] }
    pub fn fee(&self, set: usize, lead: usize) -> f64 { FEE[lead.min(3)] * if set == 1 { self.left[lead.min(3)] } else { 1.0 } }
}

/// what a buy at one state of the coin makes, at the two sizes, after the trip's cost; `exit`: the slot it ends in; `late`: bought in s+1
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State3 { pub plain: [f64; 2], pub cautious: [f64; 2], pub exit: u32, pub late: bool }
/// `f1`: the part of slot s-1 at which he first sold in it (9: he did not); `to`: per set and pattern the state our first good try buys in (-1: none)
#[derive(Clone, Debug, Default)]
pub struct Priced3 { pub f1: f32, pub to: [Vec<i16>; 2], pub st: Vec<State3> }
impl Priced3 {
    pub fn at(&self, set: usize, z: usize) -> Option<&State3> { self.to[set].get(z).filter(|x| **x >= 0).map(|x| &self.st[*x as usize]) }
    pub fn opens(&self) -> bool { self.to[0].iter().any(|x| *x >= 0) }
    /// over the 240 patterns: (part that buys, part that buys in s+1, plain a buy, cautious a buy)
    pub fn mean(&self, set: usize, size: usize) -> [f64; 4] { let mut m = [0.0; 4]; for s in (0..PATS).filter_map(|z| self.at(set, z)) { m[0] += 1.0; m[1] += s.late as u8 as f64; m[2] += s.plain[size]; m[3] += s.cautious[size]; } let n = m[0].max(1.0); [m[0] / PATS as f64, m[1] / PATS as f64, m[2] / n, m[3] / n] }
}
#[inline]
fn step(x: &T, v: f64) -> f64 { if x.own { v } else if x.ds > 0.0 { v + x.ds } else if x.dt > 0.0 { KC / (KC / v + x.dt) } else { v } }
/// the study's `walk`, way out 2 / 2 / 25, the same as seller2_vers.rs' (its trades carry the wallet's number here)
fn walk(a: &[T], v: f64, sl: u32, spend: f64, absorb: bool) -> (f64, u32) {
    let xin = spend / 1.0125; let v1 = v + xin; let tok = KC / v - KC / v1; let (mut cur, mut bud) = (v1, if absorb { xin } else { 0.0 });
    let mut top = cur >= TOP; let mut xs = if top { sl + 1 } else { sl + 3 };
    for x in a {
        if x.s > xs || (x.s == xs && x.i >= XI) { break; }
        if x.va >= FULL || cur >= FULL { return (-spend / 1e9, x.s); }
        if x.own { continue; }
        if x.ds > 0.0 { let mut d = x.ds; if bud > 0.0 { let z = bud.min(d); bud -= z; d -= z; } cur += d; if !top && x.s != xs { xs = xs.max((x.s + 3).min(sl + 25)); } }
        else if x.dt > 0.0 { cur = KC / (KC / cur + x.dt); }
        if !top && x.va.max(cur) >= TOP { top = true; xs = (sl + 1).max(xs.min(x.s + 1)); }
    }
    if cur >= FULL { return (-spend / 1e9, xs); }
    (((cur - KC / (KC / cur + tok)) * 0.9875 - spend) / 1e9, xs)
}
/// slots after s that must be over before a coin-slot can be priced: a buy in s+1, 25 slots
pub const WAIT: u32 = 27;
/// THE PRICE of a coin-slot (late.py `opensL`, core.py `opens` for f1). `all`: the coin's trades, `g` the holder's number, `s` the landing slot, `limit` V3's, `lx` the pick's factor on it (1.5 without a key), `ntx`: how many txs s-1, s, s+1 had
pub(crate) fn price3(all: &[T], g: u32, s: u32, limit: f64, lx: f64, lead: usize, ntx: [u32; 3], pl: &Places3) -> Priced3 {
    let mut r = Priced3 { f1: 9.0, to: [vec![-1; PATS], vec![-1; PATS]], st: Vec::new() };
    let lo = all.partition_point(|x| x.s < s - 1); if lo == 0 { return r; }
    let mut bag = 0.0; for x in &all[..lo] { if x.u == g { bag -= x.dt; } } if bag <= 0.0 { return r; }
    // (trades of one slot at most `BUNDLE` places behind each other: one bundle, at the first one's place)
    let mut a: Vec<T> = all[lo..all.partition_point(|x| x.s <= s + 1 + WAIT)].to_vec();
    { let i0: Vec<u32> = a.iter().map(|x| x.i).collect(); for k in 1..a.len() { if a[k].s == a[k - 1].s && i0[k].saturating_sub(i0[k - 1]) <= BUNDLE { a[k].i = a[k - 1].i; } } }
    let (b, e1, e2) = (a.partition_point(|x| x.s < s), a.partition_point(|x| x.s <= s), a.partition_point(|x| x.s <= s + 1));
    let mut v = all[lo - 1].va; let lm = v * (1.0 - limit * lx).sqrt() * (1.0 + 1e-9); let (mut bal, bl) = (bag, (bag * SHARE).floor());
    // state k: behind the first k trades from the start of s-1 on
    let mut rows = Vec::with_capacity(e2 + 1); rows.push((v, false));
    for (k, x) in a[..e2].iter().enumerate() {
        v = step(x, v); if x.u == g { bal -= x.dt; if k < b && x.dt > 0.0 && r.f1 > 1.0 { r.f1 = (x.i as f64 / ntx[0].max(1) as f64) as f32; } }
        rows.push((v, v <= lm && bal <= bl));
    }
    if !rows[b..].iter().any(|x| x.1) { return r; }
    let mut st = [vec![-1i16; e2 + 1], vec![-1i16; e2 + 1]];
    for set in 0..2 { for z in 0..PATS { 'one: for late in 0..2 {
        let (from, to, n) = if late == 0 { (b, e1, ntx[1]) } else { (e1, e2, ntx[2]) };
        for f in pl.of(set, late, lead, z) {
            let ix = (f * n as f64) as u32; let k = from + a[from..to].partition_point(|x| x.i <= ix); if !rows[k].1 { continue; }
            if st[late][k] < 0 {
                let mut q = State3 { late: late == 1, ..Default::default() };
                for (w, z) in ENDS.iter().enumerate() { let (p, c) = (walk(&a[k..], rows[k].0, s + late as u32, z * 1e9, false), walk(&a[k..], rows[k].0, s + late as u32, z * 1e9, true)); q.exit = q.exit.max(p.1).max(c.1); if w < 2 { q.plain[w] = p.0 - COST; q.cautious[w] = c.0 - COST; } }
                st[late][k] = r.st.len() as i16; r.st.push(q);
            }
            r.to[set][z] = st[late][k]; break 'one;
        }
    } } }
    r
}

/// which of the 240 patterns draw `z` takes (the study's `hsh`)
pub fn draw(s: u32, m8: u64, z: usize) -> usize {
    let mut x = (s as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (m8 % (1 << 40)).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ (z as u64 + 1).wrapping_mul(0x1656_67B1_9E37_79F9);
    x ^= x >> 29; x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9); x ^= x >> 32; (x % PATS as u64) as usize
}
/// THE BOOK'S OFFER: a coin-slot it would try, priced
#[derive(Clone, Debug)]
pub struct Offer { pub s: u32, pub m8: u64, pub g8: u64, pub score: f32, pub lead: u8, pub size: u8, pub p: Priced3 }
/// one landing pattern's position and money
#[derive(Clone, Debug, Default)]
pub struct Line { pub tried: u64, pub fills: u64, pub won_n: u64, pub late: u64, pub air: u64, pub sol: f64, pub fees: f64, pub plain: f64, pub cautious: f64, busy: u32, pend: u32, last: VecDeque<(u64, u32)>, coins: FxHashMap<u64, (f64, f64)>, /// the sending part's bound on what is out at once (SOL, tries good for the next slot), only in the replay tool (0: the study's book), and the coins tried a moment ago: (coin, last slot a try can land in, SOL)
    pub most: (f64, bool), tried_at: VecDeque<(u64, u32, f64)> }
/// a buy of one draw
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Buy { pub at: usize, pub plain: f64, pub cautious: f64, pub exit: u32, pub late: bool, pub air: bool }
impl Line {
    /// one slot's offers in their order (the study's `simc` for one arm); `keep`: which stand (he had not sold early)
    fn slot(&mut self, sl: u32, q: &[Offer], keep: impl Fn(&Offer) -> bool, set: usize, z: usize, pl: &Places3) -> Option<[Option<Buy>; 2]> {
        let mut got = [None; 2]; let mut any = false; let mut open = self.busy >= sl && self.busy > 0;
        self.last.retain(|x| x.1 + GAP >= sl);
        for (at, o) in q.iter().enumerate().filter(|x| keep(x.1)) {
            let air = self.pend == sl; if air { self.pend = 0; } else if open { continue; } else if self.last.iter().any(|x| x.0 == o.m8 && sl <= x.1 + GAP) { continue; }
            let mut k = o.size as usize;
            if self.most.0 > 0.0 {
                if SIZES[k] > self.most.0 { k = 0; }
                self.tried_at.retain(|x| x.1 + 1 >= sl); let own = self.tried_at.iter().filter(|x| x.0 == o.m8).fold(SIZES[k], |a, x| a.max(x.2));
                if self.tried_at.iter().filter(|x| x.0 != o.m8).map(|x| x.2).sum::<f64>() + own > self.most.0 + 1e-9 { if air { self.pend = sl; } continue; }
                self.tried_at.retain(|x| x.0 != o.m8); self.tried_at.push_back((o.m8, sl + self.most.1 as u32, own));
            }
            if !air { open = true; }
            self.tried += 1; self.fees += pl.fee(set, o.lead as usize);
            // (the coin of the late buy itself: no second buy, its fee is gone)
            if air && self.last.iter().any(|x| x.0 == o.m8 && sl <= x.1) { continue; }
            let Some(s) = o.p.at(set, draw(sl, o.m8, z)) else { continue };
            if s.late && self.most.0 > 0.0 && !self.most.1 { continue; }
            let c = s.cautious[k]; let p = if air { c } else { s.plain[k] };
            self.fills += 1; self.won_n += (p > 0.0) as u64; self.late += s.late as u64; self.air += air as u64; self.sol += SIZES[k]; self.plain += p; self.cautious += c; let e = self.coins.entry(o.m8).or_default(); e.0 += p; e.1 += c;
            self.busy = self.busy.max(s.exit); self.last.push_back((o.m8, s.exit)); if s.late { self.pend = sl + 1; }
            let b = Some(Buy { at, plain: p, cautious: c, exit: s.exit, late: s.late, air }); if any { got[1] = b; } else { got[0] = b; } any = true;
        }
        any.then_some(got)
    }
    /// what the five best coins made (plain, cautious): the money without them = the sum less this
    fn best5(&self) -> (f64, f64) { let f = |i: usize| { let mut v: Vec<f64> = self.coins.values().map(|x| if i == 0 { x.0 } else { x.1 }).collect(); v.sort_by(|a, b| b.total_cmp(a)); v.truncate(5); v.iter().sum::<f64>() }; (f(0), f(1)) }
}
/// from which part of slot s-1 on his sale in it would not be seen in time: three guesses, the worst of the three is what is said
pub const KNOWN: [f32; 3] = [0.4, 0.6, 0.75];
/// money of a book, the mean over its draws, fees off; `n5`, `c5`: without the five best coins
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Money { pub tried: f64, pub fills: f64, pub won: f64, pub late: f64, pub air: f64, pub sol: f64, pub fees: f64, pub plain: f64, pub cautious: f64, pub n5: f64, pub c5: f64, pub known: f32, /// the draws' spread: the worst and the best cautious
    pub low: f64, pub high: f64 }
/// THE TWO BOOKS, each for the three guesses, each `draws` times
pub struct Books { draws: usize, l: Vec<Line>, pub slots: u64, pub offers: u64 }
impl Books {
    pub fn new(draws: usize) -> Books { Books { draws, l: vec![Line::default(); 2 * 3 * draws], slots: 0, offers: 0 } }
    /// the sending part's bound on what is out at once, for the replay tool
    pub fn most(mut self, sol: f64, next: bool) -> Books { for l in &mut self.l { l.most = (sol, next); } self }
    /// a slot's offers (any order). Returns for the two sets every buy of the draws at the guess 0.6: (offer, plain, cautious, late, air), for the records; `q` comes back in the book's order
    pub fn slot(&mut self, sl: u32, q: &mut Vec<Offer>, pl: &Places3) -> [Vec<Buy>; 2] {
        q.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.m8.cmp(&b.m8)).then(a.g8.cmp(&b.g8))); self.slots += 1; self.offers += q.len() as u64;
        let mut r = [Vec::new(), Vec::new()];
        for set in 0..2 { for (k, kn) in KNOWN.iter().enumerate() { for z in 0..self.draws {
            let g = self.l[(set * 3 + k) * self.draws + z].slot(sl, q, |o| o.p.f1 >= *kn, set, z, pl); if k == 1 { r[set].extend(g.into_iter().flatten().flatten()); }
        } } }
        r
    }
    /// a hole in the stream: what is open is not known any more; the money made stays
    pub fn forget(&mut self) { for l in &mut self.l { l.busy = 0; l.pend = 0; l.last.clear(); } }
    pub fn money_at(&self, set: usize, k: usize) -> Money {
        let l = &self.l[(set * 3 + k) * self.draws..][..self.draws]; let n = self.draws as f64; let mut m = Money { known: KNOWN[k], low: f64::MAX, high: f64::MIN, ..Default::default() };
        for x in l { let b = x.best5(); let (p, c) = (x.plain - x.fees, x.cautious - x.fees); m.tried += x.tried as f64 / n; m.fills += x.fills as f64 / n; m.won += x.won_n as f64 / x.fills.max(1) as f64 / n; m.late += x.late as f64 / n; m.air += x.air as f64 / n; m.sol += x.sol / n; m.fees += x.fees / n;
            m.plain += p / n; m.cautious += c / n; m.n5 += (p - b.0) / n; m.c5 += (c - b.1) / n; m.low = m.low.min(c); m.high = m.high.max(c); }
        m
    }
    /// the worst of the three guesses by cautious money
    pub fn money(&self, set: usize) -> Money { (0..3).map(|k| self.money_at(set, k)).min_by(|a, b| a.cautious.total_cmp(&b.cautious)).unwrap() }
}
/// a coin's trades of `Core` and the holder's number in them, priced; None: the coin is not known any more
pub fn price_of(c: &Core, m8: u64, g8: u64, s: u32, limit: f64, lx: f64, lead: usize, ntx: [u32; 3], pl: &Places3) -> Option<Priced3> { Some(price3(c.trades_of(m8)?, c.number(g8)?, s, limit, lx, lead, ntx, pl)) }

#[cfg(test)]
#[path = "seller3_tests.rs"]
mod tests;
