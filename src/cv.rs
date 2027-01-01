// =====================================================================================================================
// dip121 CV (Coin Value), the pure core. The study is sniper-cv-0101 (form frozen 1 Jan 2027, HANDOFF_CV_LOG.md); its code is the spec:
// look/src f1.py (the 117 inputs), state.py (the 20 of the good wallets), roll.py (their groups), core.py (the replay), funnel/src/pack.py (the rows).
// No clock, no thread, no send in here. Nothing of another arm comes in, nothing of this goes to one.
//   THE ROW      one transaction and coin: curve (pump trade events) or pool (PumpSwap buy / sell of the coin's first pool against SOL, opened since the day
//                began with more than 50 SOL and 1e14 token units). V, K after its last event, ds / dq the change of the reserves; made in 64 bits, kept in
//                32 as the study's table keeps them.
//   THE MOMENT   a row of .15 SOL or more in a standard coin, V 32 or more, pool or V at most 110; the coin 5 slots old; never a refused launch.
//   THE FORECAST 4 LightGBM models on 137 inputs; p = the largest. A curve coin without a known launch: p = -9.
//   THE BOOK     (paper) buy if p > .05 and no bag open in the coin, .5 SOL all in, at one of the measured landings; sale at the first later moment
//                behind the landing with p < -.031, at the latest 1,000 slots on; a full curve waits for the pool and 15 slots. The study compares the
//                forecast after it stored it in half precision: so does this (`half`).
//   THE DAY      everything but the wallet tables is forgotten at the day's turn, as each tape of the study starts anew.
// =====================================================================================================================
use crate::markhor_sleep::Sleep;
use rustc_hash::FxHashMap;
use std::collections::VecDeque;
use std::os::unix::fs::FileExt;

pub const NF: usize = 117;
pub const NX: usize = 137;
pub const TS: [f64; 6] = [1.5, 6.0, 25.0, 100.0, 400.0, 1600.0];
const DD: [f64; 3] = [6.0, 50.0, 400.0];
const LB: [i64; 7] = [1, 3, 10, 30, 100, 300, 1000];
pub const BAR_BUY: f64 = 0.05;
pub const BAR_SELL: f64 = -0.031;
pub const SIZE: f64 = 0.5;
pub const FEE: f64 = 0.0125;
pub const FIX: f64 = 0.003;
pub const TMAX: u32 = 1000;
/// the sale lands this part of a slot later than the draw
pub const SALE_LATE: f64 = 0.1;
pub const MIN_SOL: f64 = 0.15;
pub const V_MIN: f64 = 32.0;
pub const V_MAX: f64 = 110.0;
pub const V_FULL: f64 = 114.5;
pub const V_CAP: f64 = 114.9;
pub const YOUNG: u32 = 5;
pub const POOL_WAIT: u32 = 15;
const KC: f64 = 30e9 * 1.073e15;
pub const MIN_OPEN: u64 = 50_000_000_000;
pub const MIN_BASE: u64 = 100_000_000_000_000;
/// rows a transaction's tape keeps (the collector's first 12 "Program data" lines)
pub const EV_CAP: usize = 12;
/// the five wallets of ours the study drops before it makes rows (funnel/src/base.py OWN)
pub const OURS: [&str; 5] = ["G27GWaRgSQ8z2VbHDyPxCNaoM4zdXCnJGEC9vV9vc1Pn", "8dhWiET8JZY57gnUNcpfdQJGHHRxvtKteTP2LJR2VCEA", "EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x", "EgxfYgEbruk94yjiWrMa9ex8fS3jeQFLwkrkHg3BtdtR", "2g7rYv7yCQuNsxUfr5B61LBfkhYzHMhYTZkcZ6e2iTLE"];
pub const WRAPPER: &str = "8TH9XH5M";
pub const WRAPPER_IX: &str = "CreateCoinAndBuyBondingCurveV3";

/// the study's 64-bit key of a wallet / mint: its first 8 bytes
#[inline]
pub fn key(k: &[u8; 32]) -> u64 { u64::from_le_bytes(k[..8].try_into().unwrap()) }
/// a name as the launch table counts it (stripped, lower case), to one number
pub fn name_key(name: &[u8]) -> u64 { let s = String::from_utf8_lossy(name); let s = s.trim().to_lowercase(); let mut h = 0xcbf2_9ce4_8422_2325u64; for b in s.as_bytes() { h ^= *b as u64; h = h.wrapping_mul(0x0000_0100_0000_01b3); } h }
/// a number as numpy stores it in half precision (nearest, ties to even), back in 64 bits
pub fn half(x: f64) -> f64 {
    if !x.is_finite() || x == 0.0 { return x; }
    let a = x.abs(); let e = ((a.to_bits() >> 52) & 0x7ff) as i32 - 1023; let step = 2f64.powi(if e < -14 { -24 } else { e - 10 }); let r = (a / step).round_ties_even() * step;
    if r > 65504.0 { f64::INFINITY.copysign(x) } else { r.copysign(x) }
}

// ---------------------------------------------------------------------------------------------------------------- the models (LightGBM's text file)
#[derive(Clone, Copy)]
struct Node { thr: f64, feat: u16, left: i16, right: i16 }
pub struct Lgb { nodes: Vec<Node>, leaf: Vec<f64>, trees: Vec<(u32, u32, bool)>, pub nf: usize }
impl Lgb {
    /// the text as LightGBM's save_model writes it: numeric cuts "<=", no missing-value kind, plain sum (anything else is refused)
    pub fn parse(txt: &str) -> Result<Lgb, String> {
        let mut m = Lgb { nodes: vec![], leaf: vec![], trees: vec![], nf: 0 }; let mut cur: FxHashMap<&str, &str> = FxHashMap::default(); let mut in_tree = false; let mut ended = false;
        fn nums(s: &str) -> Result<Vec<f64>, String> { s.split_ascii_whitespace().map(|x| x.parse::<f64>().map_err(|_| format!("not a number: {x}"))).collect() }
        fn flush(cur: &mut FxHashMap<&str, &str>, m: &mut Lgb) -> Result<(), String> {
            let nl: usize = cur.get("num_leaves").and_then(|x| x.parse().ok()).ok_or("num_leaves")?; if cur.get("num_cat").is_some_and(|x| *x != "0") { return Err("a categorical cut".into()); } if !cur.contains_key("shrinkage") { return Err("shrinkage".into()); }
            let lv = nums(cur.get("leaf_value").ok_or("leaf_value")?)?; if lv.len() != nl || nl == 0 || nl > 16_000 { return Err("leaf_value".into()); } let (at, l0) = (m.nodes.len() as u32, m.leaf.len() as u32);
            if nl > 1 {
                let g = |k: &str| -> Result<Vec<f64>, String> { let v = nums(cur.get(k).ok_or_else(|| k.to_string())?)?; if v.len() != nl - 1 { return Err(format!("{k}: its length")); } Ok(v) };
                let (sf, th, dt, lc, rc) = (g("split_feature")?, g("threshold")?, g("decision_type")?, g("left_child")?, g("right_child")?);
                for k in 0..nl - 1 { if dt[k] != 2.0 { return Err(format!("decision_type {}", dt[k])); } let ok = |c: f64| (c >= 0.0 && (c as usize) < nl - 1) || (c < 0.0 && ((-c - 1.0) as usize) < nl); if !ok(lc[k]) || !ok(rc[k]) || sf[k] < 0.0 || !th[k].is_finite() { return Err("a node".into()); } m.nodes.push(Node { thr: th[k], feat: sf[k] as u16, left: lc[k] as i16, right: rc[k] as i16 }); }
            }
            m.leaf.extend(lv); m.trees.push((at, l0, nl > 1)); cur.clear(); Ok(())
        }
        for line in txt.lines() {
            if line.starts_with("Tree=") { if in_tree { flush(&mut cur, &mut m)?; } in_tree = true; continue; }
            if line.starts_with("end of trees") { if in_tree { flush(&mut cur, &mut m)?; } ended = true; break; }
            if let Some((k, v)) = line.split_once('=') { if in_tree { cur.insert(k, v); } else { match k { "max_feature_idx" => m.nf = v.parse::<usize>().map_err(|_| "max_feature_idx")? + 1, "objective" if v != "regression" => return Err(format!("objective {v}")), "num_class" | "num_tree_per_iteration" if v != "1" => return Err(format!("{k} {v}")), _ => {} } } } else if line == "average_output" { return Err("average_output".into()); }
        }
        if !ended || m.trees.is_empty() || m.nf == 0 { return Err("no trees".into()); } if m.nodes.iter().any(|n| n.feat as usize >= m.nf) { return Err("an input beyond max_feature_idx".into()); } Ok(m)
    }
    pub fn trees(&self) -> usize { self.trees.len() }
    pub fn nodes(&self) -> usize { self.nodes.len() }
    pub fn bytes(&self) -> usize { self.nodes.capacity() * 16 + self.leaf.capacity() * 8 + self.trees.capacity() * 12 }
    /// LightGBM's predict: the input as f64 (a NaN is 0), at or under the cut goes left; the sum of the leaves in tree order
    #[inline]
    pub fn predict(&self, x: &[f32]) -> f64 {
        let mut s = 0.0f64;
        for t in &self.trees {
            let mut k: i32 = if t.2 { 0 } else { -1 }; let nd = &self.nodes[t.0 as usize..];
            while k >= 0 { let n = &nd[k as usize]; let mut v = x[n.feat as usize] as f64; if v.is_nan() { v = 0.0; } k = if v <= n.thr { n.left } else { n.right } as i32; }
            s += self.leaf[t.1 as usize + (!k) as usize];
        }
        s
    }
}
pub const MODEL_MAGIC: &[u8; 8] = b"CVM\x01\0\0\0\0";
/// the four models of one teaching block (hold 10 / 30 / 100 / 300 slots), as the kit packs them: the text files as they are, their sha256, test rows
pub struct Models { pub m: Vec<Lgb>, pub head: serde_json::Value, pub sha: Vec<String>, pub tested: usize }
fn sha_hex(b: &[u8]) -> String { use sha2::Digest; sha2::Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect() }
impl Models {
    pub fn read(b: &[u8]) -> Result<Models, String> {
        if b.len() < 12 || &b[..8] != MODEL_MAGIC { return Err("not a CV model file".into()); } let n = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize; let head: serde_json::Value = serde_json::from_slice(b.get(12..12 + n).ok_or("its head")?).map_err(|e| format!("its head: {e}"))?;
        let files = head["files"].as_array().ok_or("no files in its head")?; if files.len() != 4 { return Err(format!("{} models, not 4", files.len())); } let (mut at, mut m, mut sha) = (12 + n, Vec::new(), Vec::new());
        for f in files { let l = f["len"].as_u64().ok_or("a length")? as usize; let t = b.get(at..at + l).ok_or("cut short")?; let h = sha_hex(t); if Some(h.as_str()) != f["sha256"].as_str() { return Err(format!("{}: sha256 {}.., its head says {}", f["name"], &h[..12], f["sha256"])); }
            let g = Lgb::parse(std::str::from_utf8(t).map_err(|_| "not text")?).map_err(|e| format!("{}: {e}", f["name"]))?; if g.nf != NX { return Err(format!("{}: {} inputs, not {NX}", f["name"], g.nf)); } m.push(g); sha.push(h); at += l; }
        // the test rows: inputs and LightGBM's own four answers as bits
        let t = head["test_rows"].as_u64().unwrap_or(0) as usize; let need = t * (NX * 4 + 32); let r = b.get(at..at + need).ok_or("its test rows")?; if at + need != b.len() { return Err("bytes behind its test rows".into()); } if t == 0 { return Err("no test rows".into()); }
        let mut x = [0f32; NX];
        for k in 0..t { let o = k * (NX * 4 + 32); for j in 0..NX { x[j] = f32::from_le_bytes(r[o + 4 * j..o + 4 * j + 4].try_into().unwrap()); } for h in 0..4 { let want = u64::from_le_bytes(r[o + NX * 4 + 8 * h..o + NX * 4 + 8 * h + 8].try_into().unwrap()); let got = m[h].predict(&x).to_bits(); if got != want { return Err(format!("test row {k}, model {h}: {} is not LightGBM's {}", f64::from_bits(got), f64::from_bits(want))); } } }
        Ok(Models { m, head, sha, tested: t })
    }
    #[inline]
    pub fn predict(&self, x: &[f32; NX]) -> [f64; 4] { [self.m[0].predict(x), self.m[1].predict(x), self.m[2].predict(x), self.m[3].predict(x)] }
    pub fn bytes(&self) -> usize { self.m.iter().map(|m| m.bytes()).sum() }
    /// a model file from the four texts (the tests; the kit's cv_pack.py writes the same bytes)
    pub fn pack(block: &str, texts: &[(&str, &str)], rows: &[([f32; NX], [f64; 4])]) -> Vec<u8> {
        let head = serde_json::json!({"block": block, "nx": NX, "test_rows": rows.len(), "files": texts.iter().map(|(n, t)| serde_json::json!({"name": n, "len": t.len(), "sha256": sha_hex(t.as_bytes())})).collect::<Vec<_>>()}); let h = serde_json::to_vec(&head).unwrap();
        let mut b = MODEL_MAGIC.to_vec(); b.extend((h.len() as u32).to_le_bytes()); b.extend(h); for (_, t) in texts { b.extend(t.as_bytes()); } for (x, p) in rows { for v in x { b.extend(v.to_le_bytes()); } for v in p { b.extend(v.to_le_bytes()); } } b
    }
}

// ---------------------------------------------------------------------------------------------------------------- the wallet tables (asleep in a file)
pub const TAB_MAGIC: &[u8; 8] = b"CVT\x01\0\0\0\0";
pub const REC: usize = 56;
/// the measured landings (out/land.json): trigger place, slots later, places later
#[derive(Default, Clone)]
pub struct Land { lt: Vec<i64>, lg: Vec<i64>, lo: Vec<i64> }
impl Land {
    pub fn len(&self) -> usize { self.lt.len() }
    pub fn is_empty(&self) -> bool { self.lt.is_empty() }
    /// core.py place(): one of the 60 tries whose trigger stood nearest in the block
    pub fn draw(&self, s: u32, i: u32, k: u64, seed: i64) -> (u32, i64) {
        let a = (self.lt.partition_point(|x| *x < i as i64) as i64 - 30).clamp(0, self.lt.len() as i64 - 60); let h = ((k as i64).wrapping_mul(2654435761).wrapping_add(s as i64 * 40503).wrapping_add(i as i64 * 97).wrapping_add(seed * 7919)).rem_euclid(60); let q = (a + h) as usize;
        ((s as i64 + self.lg[q]) as u32, self.lo[q] + if self.lg[q] == 0 { i as i64 } else { 0 })
    }
}
/// scores (f1.scores: 6 numbers) and group (roll.groups: 0 none, 1..4) of every wallet the earlier tapes know; the records sleep in a nameless copy
pub struct Table { pub head: serde_json::Value, asleep: Sleep<REC>, pub sick: bool, pub land: Land, pub ours: Vec<u64>, pub last_slot: u32, pub n: usize, /// the folder its files lie in
    pub dir: std::path::PathBuf }
impl Table {
    pub fn load(path: &str, dir: &std::path::Path) -> Result<Table, String> {
        use std::io::Read; let e = |x: std::io::Error| x.to_string(); let mut f = std::fs::File::open(path).map_err(e)?; let mut b = [0u8; 12]; f.read_exact(&mut b).map_err(e)?; if &b[..8] != TAB_MAGIC { return Err("not a CV table file".into()); }
        let hl = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize; if hl > 1 << 24 { return Err("its head".into()); } let mut h = vec![0u8; hl]; f.read_exact(&mut h).map_err(e)?; let head: serde_json::Value = serde_json::from_slice(&h).map_err(|x| format!("its head: {x}"))?;
        let n = head["n"].as_u64().ok_or("no n in its head")? as usize; let len = f.metadata().map_err(e)?.len(); if len != (12 + hl + n * (8 + REC)) as u64 { return Err(format!("{len} bytes, its head says {}", 12 + hl + n * (8 + REC))); }
        let mut kb = vec![0u8; n * 8]; f.read_exact(&mut kb).map_err(e)?; let keys: Vec<u64> = kb.chunks_exact(8).map(|x| u64::from_le_bytes(x.try_into().unwrap())).collect(); drop(kb); if keys.windows(2).any(|w| w[0] >= w[1]) { return Err("its wallets are not in order".into()); }
        let asleep = Sleep::<REC>::make(dir, &keys, &f, (12 + hl + n * 8) as u64, &mut |r| (0..6).all(|j| f64::from_le_bytes(r[8 * j..8 * j + 8].try_into().unwrap()).is_finite()) && r[48] <= 4).map_err(e)?;
        let mut land = Land::default(); for x in head["land"].as_array().ok_or("no landings in its head")? { land.lt.push(x[0].as_i64().ok_or("a landing")?); land.lg.push(x[1].as_i64().ok_or("a landing")?); land.lo.push(x[2].as_i64().ok_or("a landing")?); }
        if land.len() < 60 || land.lt.windows(2).any(|w| w[0] > w[1]) || land.lg.iter().any(|g| *g < 0) { return Err("its landings".into()); }
        let ours = head["ours"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64()).collect()).unwrap_or_default(); let last_slot = head["last_slot"].as_u64().ok_or("no last_slot in its head")? as u32;
        Ok(Table { head, asleep, sick: false, land, ours, last_slot, n, dir: dir.to_path_buf() })
    }
    /// the wallet's record. A read that fails makes the table sick: never "a wallet nobody knows"
    pub fn get(&mut self, k: u64) -> Option<([f64; 6], u8)> {
        match self.asleep.find(k) { Ok(Some(r)) => { let mut w = [0f64; 6]; for j in 0..6 { w[j] = f64::from_le_bytes(r[8 * j..8 * j + 8].try_into().unwrap()); } Some((w, r[48])) } Ok(None) => None, Err(_) => { self.sick = true; None } }
    }
    pub fn us(&self) -> (u64, f32, f32, f32) { self.asleep.us() }
    pub fn bytes(&self) -> usize { self.asleep.bytes() + self.land.len() * 24 }
    #[doc(hidden)]
    pub fn cut_for_test(&self, n: u64) { self.asleep.cut_for_test(n) }
    /// a table file (the tests; the kit's cv_pack.py writes the same layout)
    pub fn write(path: &str, mut head: serde_json::Value, rows: &[(u64, [f64; 6], u8)]) -> std::io::Result<()> {
        let mut r: Vec<&(u64, [f64; 6], u8)> = rows.iter().collect(); r.sort_by_key(|x| x.0); head["n"] = r.len().into(); let h = serde_json::to_vec(&head).unwrap(); let mut b = TAB_MAGIC.to_vec(); b.extend((h.len() as u32).to_le_bytes()); b.extend(h);
        for x in &r { b.extend(x.0.to_le_bytes()); } for x in &r { for v in x.1 { b.extend(v.to_le_bytes()); } b.push(x.2); b.extend([0u8; 7]); } std::fs::write(path, b)
    }
}

// ---------------------------------------------------------------------------------------------------------------- rows and what comes in
/// one row of the study's table
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Row { pub s: u32, pub i: u32, pub pool: bool, pub bad: bool, pub nev: u8, pub coin: u64, pub user: u64, pub fee: f32, pub v: f32, pub k: f32, pub ds: f32, pub dq: f32, /// the row's number in the study's table + 1 (a replay of it: the landing draw takes it); 0: the draw takes the moment's own running number
    pub kx: u64 }
/// a pump trade event: reserves right behind it
#[derive(Clone, Copy, Debug)]
pub struct CurveEv { pub coin: u64, pub user: u64, pub buy: bool, pub sol: u64, pub tok: u64, pub vsol: u64, pub vtok: u64 }
/// a PumpSwap event as pool::event reads it
#[derive(Clone, Copy, Debug)]
pub enum PoolEv { Trade { pool: u64, user: u64, buy: bool, base: u64, q: u64, y: u64, x: u64, virt: i64, lp_bps: u64 }, Create { pool: u64, coin: u64, wsol: bool, base: u64, quote: u64 }, Bad }
/// a launch as the study's table has it (failed and mayhem ones never come here)
#[derive(Clone, Copy, Debug, Default)]
pub struct LaunchIn { pub coin: u64, pub slot: u32, pub creator: u64, pub name: u64, /// the create transaction's fee in SOL, in 32 bits as the launch table keeps it
    pub cfee: f32, pub nix: u8, pub refused: bool, /// a replay of the study's table: false = its creator trades nowhere that day (the study then has no score for him)
    pub cre_in_day: bool }
#[derive(Clone, Copy, Default)]
struct Launch { cs: u32, cre: u64, cn: f64, cres: f64, same: f64, cfee: f64, nix: f64, refused: bool }

/// a forecast moment
#[derive(Clone, Debug)]
pub struct Mom { pub id: u64, pub row: Row, pub x: Box<[f32; NX]>, pub p: [f64; 4], /// the largest of the four as the book compares it (half precision; -9: a curve coin without a known launch, or outside the judged time)
    pub dec: f64, pub no: bool, pub age: f32, pub n: u32, /// the coin lived through a hole of the feed: its would-buy is not taken
    pub holed: bool }

// ---------------------------------------------------------------------------------------------------------------- the coin
#[derive(Clone, Copy)]
struct H { s: u32, ds: f32, lp: f64 }
/// the coin's holders: wallet number -> tokens (1e9 units), cost; one more bit: bought within 2 slots of the launch
#[derive(Default)]
struct Holders { k: Vec<u32>, v: Vec<[f64; 2]>, n: u32 }
impl Holders {
    #[inline]
    fn at(&self, id: u32) -> (usize, bool) { let m = self.k.len() - 1; let mut i = (id.wrapping_mul(0x9E37_79B1) >> 7) as usize & m; loop { let k = self.k[i]; if k == 0 { return (i, false); } if k & 0x7fff_ffff == id + 1 { return (i, true); } i = (i + 1) & m; } }
    /// the wallet's place; true: it was not here
    fn slot(&mut self, id: u32) -> (usize, bool) {
        if self.k.is_empty() { self.k = vec![0; 4]; self.v = vec![[0.0; 2]; 4]; }
        let (i, has) = self.at(id); if has { return (i, false); }
        if (self.n as usize + 1) * 4 > self.k.len() * 3 { let (ok, ov) = (std::mem::take(&mut self.k), std::mem::take(&mut self.v)); self.k = vec![0; ok.len() * 2]; self.v = vec![[0.0; 2]; ok.len() * 2]; for (k, v) in ok.into_iter().zip(ov) { if k != 0 { let (j, _) = self.at((k & 0x7fff_ffff) - 1); self.k[j] = k; self.v[j] = v; } } return self.slot(id); }
        self.k[i] = id + 1; self.n += 1; (i, true)
    }
    fn bytes(&self) -> usize { self.k.capacity() * 20 }
}
struct Grp { n: [f64; 5], lo: [f64; 5], lc: [f64; 5], so: [f64; 5], ex: [f64; 5], w: Vec<(u32, f64, f64)> }
pub struct Coin {
    a: [[f64; 4]; 6], em: [f64; 6], g: [[f64; 6]; 3], s2: f64, s1: f64, cb: f64, bb: f64, crs: f64, tc: f64, hr1: f64, hf: f64, mx: f64, ssb: f64, sss: f64, lp0: f64, vprev: f64, qprev: f64, la: Launch,
    cre: u32, s0: u32, tm: u32, ls: u32, lb5: i64, ls5: i64, n: u32, ssn: u32, hold: i32, last: (u32, u32), bad: bool, pool0: bool, in_pool: bool, has_prev: bool, holed: bool, hist: VecDeque<H>, holders: Holders, grp: Option<Box<Grp>>, book: Option<Box<Book>>,
}
const EM0: f64 = 30.0 * 30.0 / 32190000.0;
impl Coin {
    fn new() -> Coin { Coin { a: [[0.0; 4]; 6], em: [EM0.ln(); 6], g: [[0.0; 6]; 3], s2: 0.0, s1: 0.0, cb: 0.0, bb: 0.0, crs: 0.0, tc: 0.0, hr1: 0.0, hf: 0.0, mx: 0.0, ssb: 0.0, sss: 0.0, lp0: 0.0, vprev: 0.0, qprev: 0.0, la: Launch::default(), cre: u32::MAX, s0: 0, tm: 0, ls: 0, lb5: 0, ls5: 0, n: 0, ssn: 0, hold: 0, last: (0, 0), bad: false, pool0: false, in_pool: false, has_prev: false, holed: false, hist: VecDeque::new(), holders: Holders::default(), grp: None, book: None } }
    fn bytes(&self) -> usize { std::mem::size_of::<Coin>() + 16 + self.hist.capacity() * 16 + self.holders.bytes() + self.grp.as_ref().map_or(0, |g| 200 + g.w.capacity() * 24) + self.book.as_ref().map_or(0, |_| 600) }
    /// rows no later look can ask for: all before the last one that is 1,000 slots old
    fn prune(&mut self, now: u32) { while self.hist.len() >= 2 && self.hist[1].s as i64 <= now as i64 - 1000 { self.hist.pop_front(); } if self.hist.capacity() > 64 && self.hist.capacity() > 4 * self.hist.len() { self.hist.shrink_to(2 * self.hist.len()); } }
}

// ---------------------------------------------------------------------------------------------------------------- the quiet coins' bed (dip122)
/// a coin nobody traded for so many slots (11 minutes) lies in a file until its next trade, every number of it as it was, bit for bit. Of 46,000 coins of a day a few thousand are awake
pub const QUIET: u32 = 3_000;
/// THE BED: a nameless file beside the tables. A record: everything of `Coin` but its book (a coin with a book never sleeps)
#[derive(Default)]
pub struct Bed { dir: std::path::PathBuf, f: Option<std::fs::File>, end: u64, /// coin -> (where, how long, the holes there had been)
    at: FxHashMap<u64, (u64, u32, u32)>, buf: Vec<u8>, pub slept: u64, pub woke: u64, pub sick: bool, off: bool }
impl Bed {
    fn new(dir: &std::path::Path) -> Bed { Bed { dir: dir.to_path_buf(), ..Default::default() } }
    /// the day's turn: everything forgotten, the file given back
    fn clear(&mut self) { self.f = None; self.end = 0; self.at = FxHashMap::default(); self.buf = Vec::new(); }
    fn put(&mut self, coin: u64, c: &Coin, holes: u32) -> bool {
        if self.off { return false; } self.buf.clear(); c.write(&mut self.buf);
        let r = (|| -> std::io::Result<()> { if self.f.is_none() { static NR: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0); let p = self.dir.join(format!(".cv-bed-{}-{}.tmp", std::process::id(), NR.fetch_add(1, std::sync::atomic::Ordering::Relaxed))); let f = std::fs::File::options().read(true).write(true).create_new(true).open(&p)?; std::fs::remove_file(&p)?; self.f = Some(f); } self.f.as_ref().unwrap().write_all_at(&self.buf, self.end) })();
        // (no room, no file: nobody sleeps any more, the coins stay in memory)
        if r.is_err() { self.off = true; return false; } self.at.insert(coin, (self.end, self.buf.len() as u32, holes)); self.end += self.buf.len() as u64; self.slept += 1; true
    }
    /// the coin awake again. A record that cannot be read makes the core sick: never "a coin nobody knows"
    fn get(&mut self, coin: u64, holes: u32) -> Option<Box<Coin>> {
        let (o, l, h) = self.at.remove(&coin)?; self.buf.resize(l as usize, 0); let ok = self.f.as_ref().is_some_and(|f| f.read_exact_at(&mut self.buf, o).is_ok()); let c = if ok { Coin::read(&self.buf) } else { None };
        match c { Some(mut c) => { self.woke += 1; if h != holes { c.holed = true; } Some(Box::new(c)) } None => { self.sick = true; None } }
    }
    pub fn len(&self) -> usize { self.at.len() }
    pub fn is_empty(&self) -> bool { self.at.is_empty() }
    pub fn file_bytes(&self) -> u64 { self.end }
    fn bytes(&self) -> usize { self.at.capacity() * 25 + self.buf.capacity() }
    #[doc(hidden)]
    pub fn cut_for_test(&self) { if let Some(f) = &self.f { let _ = f.set_len(0); } }
}
/// what a record is made of: fixed numbers in this order, then the rows, the holders, the good wallets' part
impl Coin {
    fn write(&self, b: &mut Vec<u8>) {
        let f = |b: &mut Vec<u8>, v: f64| b.extend(v.to_le_bytes()); let u = |b: &mut Vec<u8>, v: u32| b.extend(v.to_le_bytes()); let l = |b: &mut Vec<u8>, v: u64| b.extend(v.to_le_bytes());
        for q in &self.a { for v in q { f(b, *v); } } for v in &self.em { f(b, *v); } for q in &self.g { for v in q { f(b, *v); } } for v in [self.s2, self.s1, self.cb, self.bb, self.crs, self.tc, self.hr1, self.hf, self.mx, self.ssb, self.sss, self.lp0, self.vprev, self.qprev] { f(b, v); }
        let a = &self.la; u(b, a.cs); l(b, a.cre); for v in [a.cn, a.cres, a.same, a.cfee, a.nix] { f(b, v); } for v in [self.cre, self.s0, self.tm, self.ls, self.n, self.ssn, self.hold as u32, self.last.0, self.last.1] { u(b, v); } l(b, self.lb5 as u64); l(b, self.ls5 as u64);
        b.push(self.bad as u8 | (self.pool0 as u8) << 1 | (self.in_pool as u8) << 2 | (self.has_prev as u8) << 3 | (self.holed as u8) << 4 | (a.refused as u8) << 5 | (self.grp.is_some() as u8) << 6);
        u(b, self.hist.len() as u32); for h in &self.hist { u(b, h.s); b.extend(h.ds.to_le_bytes()); f(b, h.lp); } u(b, self.holders.n); for (k, v) in self.holders.k.iter().zip(&self.holders.v) { if *k != 0 { u(b, *k); f(b, v[0]); f(b, v[1]); } }
        if let Some(g) = &self.grp { for q in [&g.n, &g.lo, &g.lc, &g.so, &g.ex] { for v in q { f(b, *v); } } u(b, g.w.len() as u32); for w in &g.w { u(b, w.0); f(b, w.1); f(b, w.2); } }
    }
    fn read(b: &[u8]) -> Option<Coin> {
        struct R<'a>(&'a [u8]); impl R<'_> { fn t<const N: usize>(&mut self) -> Option<[u8; N]> { let (a, z) = self.0.split_at_checked(N)?; self.0 = z; a.try_into().ok() } fn f(&mut self) -> Option<f64> { Some(f64::from_le_bytes(self.t()?)) } fn u(&mut self) -> Option<u32> { Some(u32::from_le_bytes(self.t()?)) } fn l(&mut self) -> Option<u64> { Some(u64::from_le_bytes(self.t()?)) } }
        let mut r = R(b); let mut c = Coin::new(); for q in c.a.iter_mut() { for v in q { *v = r.f()?; } } for v in c.em.iter_mut() { *v = r.f()?; } for q in c.g.iter_mut() { for v in q { *v = r.f()?; } }
        for v in [&mut c.s2, &mut c.s1, &mut c.cb, &mut c.bb, &mut c.crs, &mut c.tc, &mut c.hr1, &mut c.hf, &mut c.mx, &mut c.ssb, &mut c.sss, &mut c.lp0, &mut c.vprev, &mut c.qprev] { *v = r.f()?; }
        c.la.cs = r.u()?; c.la.cre = r.l()?; for v in [&mut c.la.cn, &mut c.la.cres, &mut c.la.same, &mut c.la.cfee, &mut c.la.nix] { *v = r.f()?; } for v in [&mut c.cre, &mut c.s0, &mut c.tm, &mut c.ls, &mut c.n, &mut c.ssn] { *v = r.u()?; } c.hold = r.u()? as i32; c.last = (r.u()?, r.u()?); c.lb5 = r.l()? as i64; c.ls5 = r.l()? as i64;
        let [x] = r.t::<1>()?; c.bad = x & 1 != 0; c.pool0 = x & 2 != 0; c.in_pool = x & 4 != 0; c.has_prev = x & 8 != 0; c.holed = x & 16 != 0; c.la.refused = x & 32 != 0;
        let n = r.u()? as usize; c.hist = VecDeque::with_capacity(n + 1); for _ in 0..n { c.hist.push_back(H { s: r.u()?, ds: f32::from_le_bytes(r.t()?), lp: r.f()? }); }
        let n = r.u()? as usize; if n > 0 { let m = ((n + 1) * 4 / 3 + 1).next_power_of_two().max(4); c.holders.k = vec![0; m]; c.holders.v = vec![[0.0; 2]; m]; for _ in 0..n { let k = r.u()?; let v = [r.f()?, r.f()?]; let (i, _) = c.holders.at((k & 0x7fff_ffff).checked_sub(1)?); c.holders.k[i] = k; c.holders.v[i] = v; } c.holders.n = n as u32; }
        if x & 64 != 0 { let mut g = Box::new(Grp { n: [0.0; 5], lo: [0.0; 5], lc: [0.0; 5], so: [0.0; 5], ex: [0.0; 5], w: Vec::new() }); for q in [&mut g.n, &mut g.lo, &mut g.lc, &mut g.so, &mut g.ex] { for v in q { *v = r.f()?; } } let n = r.u()? as usize; g.w.reserve_exact(n); for _ in 0..n { g.w.push((r.u()?, r.f()?, r.f()?)); } c.grp = Some(g); }
        r.0.is_empty().then_some(c)
    }
}

// ---------------------------------------------------------------------------------------------------------------- the paper book (core.py run, one coin)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RowL { pub s: u32, pub i: u32, pub kx: u64, pub v: f64, pub k: f64, pub pool: bool, pub bad: bool }
#[derive(Clone, Copy, Debug)]
struct RowM { r: RowL, /// a moment: its number and the forecast the book compares
    m: Option<(u64, f64)> }
/// a place in the chain that may hang on a slot's size (the sale's .1 slot)
#[derive(Clone, Copy, Debug)]
struct Place { s: u32, i: i64, late: bool, /// never at or before this place (the buy's landing): else the slot behind it
    floor: Option<(u32, i64)> }
#[derive(Clone, Copy, Debug)]
enum Val { Wait, Pool, Slots { until: u32, last: RowL }, Done { g: f64, at: RowL, never: bool } }
#[derive(Clone, Debug)]
pub struct Bag { pub id: u64, pub coin: u64, pub k: RowL, pub mom: u64, pub p: f64, pub land: (u32, i64), pub j: RowL, pub tok: f64, pub tok_trig: f64 }
struct Closing { fresh: bool, bag: Bag, why: &'static str, kq: Option<RowL>, place: Place, z: RowL, landed: bool, at: (u32, i64), land: Val, trig: Val, told_wait: bool, told_pool: bool }
enum St { Idle, Pending { bag: Bag, last: RowL, buf: Vec<RowM> }, Open { bag: Bag, last: RowL } }
/// what others did behind a would-buy's trigger
struct After { id: u64, s: u32, n: u32, buy: f64, sell: f64, marks: [Option<(f64, f64)>; 3], next: Option<(u32, f64, f64)> }
struct Book { st: St, fs: Option<Place>, closing: Vec<Closing>, after: Vec<After>, /// rows looked at again behind a lost buy: so deep
    depth: u32 }
/// what the book says (every number of money is paper: MODELLED)
#[derive(Clone, Debug)]
pub enum Out {
    /// a would-buy at its trigger
    Pick { id: u64, coin: u64, mom: u64, land: (u32, i64), open: u32 },
    /// the paper buy at its landing: bought behind row `j`, or lost there
    Land { id: u64, coin: u64, j: RowL, rows_front: u32, tok: f64, lost: Option<&'static str> },
    /// a would-sale decided (`mom`: the moment that said so; none: the 1,000 slots, the day's turn)
    Sell { id: u64, coin: u64, why: &'static str, mom: Option<u64>, p: f64, kq: Option<RowL> },
    /// the paper sale: SOL net at the landing and for the plain figure at the triggers (None: still waiting for the pool)
    Exit { id: u64, coin: u64, why: &'static str, bag: Bag, at: (u32, i64), z: RowL, sold_at: Option<RowL>, net: Option<f64>, trig_net: Option<f64>, kq: Option<RowL>, never: bool },
    /// the curve was full at our sale: waits for the pool; the pool's first trade; the paper sale there comes as Exit
    Grad { id: u64, coin: u64, what: &'static str, at: RowL },
    After { id: u64, coin: u64, marks: [Option<(f64, f64)>; 3], next_slot: (u32, f64, f64), rows: u32 },
}
#[inline]
fn tokens(r: &RowL, x: f64) -> f64 { r.k * 1e3 / r.v - r.k * 1e3 / (r.v + x) }
#[inline]
fn sol_out(r: &RowL, tok: f64, add: f64, vb: bool) -> f64 { let v = r.v + if r.pool == vb { add } else { 0.0 }; let q = r.k * 1e3 / v; v - v * q / (q + tok) }
impl Val {
    fn start(z: &RowL) -> Val { if !z.pool && z.v > V_FULL { Val::Pool } else { Val::Slots { until: 0, last: *z } } }
}

/// the sizes of the slots (for the sale's .1 slot): the tape's in a replay, else the highest place seen
#[derive(Default)]
pub struct Sizes { pub exact: Option<(u32, Vec<u32>)>, ring: Vec<(u32, u32)>, pub guessed: u64 }
impl Sizes {
    pub fn saw(&mut self, s: u32, i: u32) { if self.exact.is_some() { return; } if self.ring.is_empty() { self.ring = vec![(0, 0); 4096]; } let e = &mut self.ring[s as usize & 4095]; if e.0 != s { *e = (s, 0); } if i + 1 > e.1 { e.1 = i + 1; } }
    fn get(&mut self, s: u32) -> i64 { match &self.exact { Some((s0, v)) => v[(s as i64 - *s0 as i64).clamp(0, v.len() as i64 - 1) as usize].max(1) as i64, None => { self.guessed += 1; let e = self.ring.get(s as usize & 4095).copied().unwrap_or((0, 0)); (if e.0 == s { e.1 } else { 0 }).max(1) as i64 } } }
}
impl Place {
    /// core.py place(): late > 0, then the floor
    fn at(&self, z: &mut Sizes) -> (u32, i64) {
        let (mut s, mut i) = (self.s, self.i);
        if self.late { let n = z.get(s); let mut t = (i as f64 / n as f64).min(0.999) + SALE_LATE; let mut n = n; if t >= 1.0 { s += 1; t -= 1.0; n = z.get(s); } i = (t * n as f64) as i64; }
        if let Some(f) = self.floor { if s < f.0 || (s == f.0 && i <= f.1) { s = f.0 + 1; } }
        (s, i)
    }
}

// ---------------------------------------------------------------------------------------------------------------- the core
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts { pub rows: u64, pub rows_pool: u64, pub moments: u64, pub moments_pool: u64, pub no_launch: u64, pub forecasts: u64, pub picks: u64, pub lost: u64, pub bought: u64, pub sells: u64, pub exits: u64, pub never: u64, pub late: u64, pub curve_after_pool: u64, pub dropped: u64, pub ours: u64, pub pools: u64, pub pool_other: u64, pub launches: u64, pub refused: u64, pub launch_late: u64, pub turns: u64, pub capped: u64, pub holes: u64, pub holed_buys: u64 }
#[derive(Clone, Copy)]
struct Wal { ws: u32, g: u8 }
struct Day { wid: FxHashMap<u64, u32>, wal: Vec<Wal>, ws: Vec<[f64; 6]>, coins: FxHashMap<u64, Box<Coin>>, pools: FxHashMap<u64, u64>, pooled: FxHashMap<u64, u64>, launch: FxHashMap<u64, Launch>, ncre: FxHashMap<u64, u32>, nname: FxHashMap<u64, u32>, since: u32, late_start: bool, active: Vec<u64>, swept: u32 }
impl Day { fn new(since: u32, late_start: bool) -> Day { Day { wid: FxHashMap::default(), wal: Vec::new(), ws: Vec::new(), coins: FxHashMap::default(), pools: FxHashMap::default(), pooled: FxHashMap::default(), launch: FxHashMap::default(), ncre: FxHashMap::default(), nname: FxHashMap::default(), since, late_start, active: Vec::new(), swept: 0 } } }
const ZERO6: [f64; 6] = [0.0; 6];
pub struct Core {
    pub tab: Table, pub model: Option<Models>, pub bed: Bed, day: Day, pub out: Vec<Out>, pub moms: Vec<Mom>, pub n: Counts, pub sizes: Sizes, pub ours: Vec<u64>, ids: u64, mids: u64, pub top: u32,
    /// a replay for the parity: the inputs of every moment are made (also where no forecast is asked); moments before this slot are outside the judged time
    pub all_inputs: bool, pub ok_from: u32, /// the book is kept (off: forecasts only)
    pub book: bool, /// pool rows come in ("cv_pools"); off: curve only, a full curve never sells
    pub pools_on: bool, /// the study's creator score only for a creator who trades that day (its table's small look ahead); a run: the table's score at the launch
    pub open_bags: u32,
}
impl Core {
    pub fn new(tab: Table) -> Core { let ours = tab.ours.clone(); let bed = Bed::new(&tab.dir); Core { tab, model: None, bed, day: Day::new(0, true), out: Vec::new(), moms: Vec::new(), n: Counts::default(), sizes: Sizes::default(), ours, ids: 0, mids: 0, top: 0, all_inputs: false, ok_from: 0, book: true, pools_on: true, open_bags: 0 } }
    pub fn sick(&self) -> bool { self.tab.sick || self.bed.sick }
    pub fn since(&self) -> (u32, bool) { (self.day.since, self.day.late_start) }
    pub fn coins(&self) -> usize { self.day.coins.len() + self.bed.len() }
    pub fn awake(&self) -> usize { self.day.coins.len() }
    pub fn wallets(&self) -> (usize, usize) { (self.day.wal.len(), self.day.ws.len()) }
    pub fn pools(&self) -> usize { self.day.pools.len() }
    pub fn launches(&self) -> usize { self.day.launch.len() }
    pub fn positions(&self) -> u64 { self.day.coins.values().map(|c| c.holders.n as u64).sum() }
    pub fn bytes(&self) -> usize {
        let d = &self.day; d.coins.values().map(|c| c.bytes()).sum::<usize>() + d.coins.capacity() * 17 + d.wid.capacity() * 13 + d.wal.capacity() * 8 + d.ws.capacity() * 48 + (d.pools.capacity() + d.pooled.capacity()) * 17 + d.launch.capacity() * 73 + (d.ncre.capacity() + d.nname.capacity()) * 13 + self.tab.bytes() + self.bed.bytes() + self.model.as_ref().map_or(0, |m| m.bytes()) + 4096 * 8 + self.sizes.exact.as_ref().map_or(0, |e| e.1.capacity() * 4)
    }
    /// where the bytes lie: coins, their fixed part, rows kept (and room), holders (and room), the good wallets' parts
    pub fn parts(&self) -> serde_json::Value {
        let d = &self.day; let (mut h, mut hc, mut n, mut nc, mut g, mut z, mut q, mut qh) = (0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
        for c in d.coins.values() { h += c.hist.len(); hc += c.hist.capacity(); n += c.holders.n as usize; nc += c.holders.k.capacity(); g += c.grp.as_ref().map_or(0, |g| 200 + g.w.capacity() * 24); z += c.holders.v.iter().zip(&c.holders.k).filter(|(v, k)| **k != 0 && v[0] == 0.0 && v[1] == 0.0).count(); if c.ls + 3_000 < self.top { q += 1; qh += c.holders.n as usize; } }
        serde_json::json!({"coins": d.coins.len(), "coin_bytes": std::mem::size_of::<Coin>(), "rows": h, "rows_room": hc, "holders": n, "holders_room": nc, "holders_at_zero": z, "good_wallets_bytes": g, "quiet_coins": q, "quiet_holders": qh, "wallets": d.wal.len(), "wid_room": d.wid.capacity(), "scores": d.ws.len(), "launches": d.launch.len(), "table": self.tab.bytes(), "model": self.model.as_ref().map_or(0, |m| m.bytes()), "all": self.bytes()})
    }
    /// the day begins at `slot` (a tape's start, the day's turn): nothing from before is known
    pub fn day_start(&mut self, slot: u32, late: bool) { self.day = Day::new(slot, late); self.bed.clear(); }
    /// a quiet coin is awake again before anybody looks at it
    fn wake(&mut self, coin: u64) { if self.bed.at.contains_key(&coin) { if let Some(c) = self.bed.get(coin, self.n.holes as u32) { self.day.coins.insert(coin, c); } } }
    fn wid(&mut self, k: u64) -> u32 {
        if let Some(i) = self.day.wid.get(&k) { return *i; } let i = self.day.wal.len() as u32;
        let w = match self.tab.get(k) { Some((ws, g)) => { let j = if ws == ZERO6 { u32::MAX } else { self.day.ws.push(ws); self.day.ws.len() as u32 - 1 }; Wal { ws: j, g } } None => Wal { ws: u32::MAX, g: 0 } };
        self.day.wal.push(w); self.day.wid.insert(k, i); i
    }
    /// a launch (in the order of the chain): what the study's launch table knows of it
    pub fn launch(&mut self, l: &LaunchIn) {
        if self.day.since == 0 { self.day.since = l.slot; } if self.day.launch.contains_key(&l.coin) { return; } self.n.launches += 1; if l.refused { self.n.refused += 1; }
        let cn = { let e = self.day.ncre.entry(l.creator).or_insert(0); *e += 1; *e - 1 }; let same = { let e = self.day.nname.entry(l.name).or_insert(0); *e += 1; *e - 1 };
        let cres = if l.cre_in_day && !l.refused { self.tab.get(l.creator).map_or(0.0, |w| w.0[4]) } else { 0.0 };
        let la = Launch { cs: if l.refused { 0 } else { l.slot }, cre: l.creator, cn: cn as f64, cres, same: same as f64, cfee: l.cfee as f64, nix: l.nix as f64, refused: l.refused };
        self.wake(l.coin);
        // (a refused launch has no slot, creator or facts in the study's arrays: it is only never bought)
        let la = if l.refused { Launch { refused: true, ..Launch::default() } } else { la };
        self.day.launch.insert(l.coin, la);
        if self.day.coins.contains_key(&l.coin) { self.n.launch_late += 1; let cre = if la.refused { u32::MAX } else { self.wid(la.cre) }; let c = self.day.coins.get_mut(&l.coin).unwrap(); c.la = la; c.cre = cre; }
    }
    /// the highest place the feed has shown (a run: the sizes of the slots; the clock of the book)
    pub fn saw(&mut self, s: u32, i: u32) { self.sizes.saw(s, i); if s > self.top { self.top = s; } }

    /// one executed pump transaction: its trade events in order (`fee` = its fee and its tips, lamports). pack.py: one row a coin
    pub fn curve_tx(&mut self, s: u32, i: u32, fee: u64, payer: u64, evs: &[CurveEv]) {
        if self.ours.contains(&payer) { self.n.ours += evs.len() as u64; return; }
        for (a, e) in evs.iter().enumerate() {
            if evs[..a].iter().any(|x| x.coin == e.coin) { continue; }
            let (mut first, mut last, mut nev): (Option<&CurveEv>, Option<&CurveEv>, u32) = (None, None, 0);
            for x in &evs[a..] { if x.coin != e.coin { continue; } if self.ours.contains(&x.user) { self.n.ours += 1; continue; } if first.is_none() { first = Some(x); } last = Some(x); nev += 1; }
            let (Some(f), Some(l)) = (first, last) else { continue };
            self.wake(e.coin); let (v, q) = (l.vsol as f64, l.vtok as f64); let sg = if f.buy { 1.0 } else { -1.0 }; let (v0, q0) = (f.vsol as f64 - sg * f.sol as f64, f.vtok as f64 + sg * f.tok as f64);
            let c = self.day.coins.get(&e.coin); let (vb, qb) = match c { Some(c) if c.has_prev => (c.vprev, c.qprev), _ => (v0, q0) }; let was_bad = c.is_some_and(|c| c.bad);
            let bad = was_bad || (v * q / KC - 1.0).abs() > 1e-6 || (vb * qb / KC - 1.0).abs() > 1e-5;
            let r = Row { s, i, pool: false, bad, nev: nev.min(255) as u8, coin: e.coin, user: l.user, fee: (fee as f64 / 1e9) as f32, v: (v / 1e9) as f32, k: (v * q / 1e18) as f32, ds: ((v - vb) / 1e9) as f32, dq: ((q - qb) / 1e9) as f32, kx: 0 };
            let keep = r.k.is_finite() && r.v > 0.0 && r.k > 0.0;
            if keep { self.row(&r); } else { self.n.dropped += 1; }
            // (the chain of the reserves goes on through a row the table drops)
            let c = self.coin_mut(e.coin, s); c.vprev = v; c.qprev = q; c.has_prev = true; c.bad = bad;
        }
    }
    /// one executed PumpSwap transaction: its events in order. pack.py: the pools it follows, one row a pool
    pub fn pool_tx(&mut self, s: u32, i: u32, fee: u64, evs: &[PoolEv]) {
        for e in evs { if let PoolEv::Create { pool, coin, wsol, base, quote } = *e { if wsol && quote > MIN_OPEN && base > MIN_BASE && !self.day.pooled.contains_key(&coin) { self.day.pooled.insert(coin, pool); self.day.pools.insert(pool, coin); self.n.pools += 1; } else { self.n.pool_other += 1; } } }
        for (a, e) in evs.iter().enumerate() {
            let PoolEv::Trade { pool, .. } = *e else { continue }; if evs[..a].iter().any(|x| matches!(x, PoolEv::Trade { pool: p0, .. } if *p0 == pool)) { continue; } let Some(coin) = self.day.pools.get(&pool).copied() else { continue };
            let (mut y0f, mut yy0f, mut end, mut nev, mut user) = (0.0, 0.0, None, 0u32, 0u64);
            for x in &evs[a..] {
                let PoolEv::Trade { pool: p2, user: u, buy, base, q, y, x: xq, virt, lp_bps } = *x else { continue }; if p2 != pool { continue; } if self.ours.contains(&u) { self.n.ours += 1; continue; }
                let big = xq as f64 + virt as f64; if !(big > 1e9 && ((y as f64) > base as f64 * 1.0000001 || !buy)) { continue; }
                let lp = lp_bps as f64 / 1e4; let (qq, bb) = (q as f64, base as f64); let (y1, yy1) = if buy { (big + qq * (1.0 + lp), y as f64 - bb) } else { (big - qq * (1.0 - lp), y as f64 + bb) };
                if end.is_none() { y0f = big; yy0f = y as f64; } end = Some((y1, yy1)); nev += 1; user = u;
            }
            let Some((y1, yy1)) = end else { continue };
            let r = Row { s, i, pool: true, bad: false, nev: nev.min(255) as u8, coin, user, fee: (fee as f64 / 1e9) as f32, v: (y1 / 1e9) as f32, k: (y1 * yy1 / 1e18) as f32, ds: ((y1 - y0f) / 1e9) as f32, dq: ((yy1 - yy0f) / 1e9) as f32, kx: 0 };
            if r.k.is_finite() && r.v > 0.0 && r.k > 0.0 { self.row(&r); } else { self.n.dropped += 1; }
        }
    }
    fn coin_mut(&mut self, coin: u64, s: u32) -> &mut Coin {
        self.wake(coin);
        if !self.day.coins.contains_key(&coin) { let mut c = Box::new(Coin::new()); c.s0 = s; c.tm = s; c.ls = s; c.lb5 = s as i64 - 3000; c.ls5 = s as i64 - 3000; if let Some(l) = self.day.launch.get(&coin).copied() { c.la = l; if !l.refused { c.cre = self.wid(l.cre); } } self.day.coins.insert(coin, c); }
        self.day.coins.get_mut(&coin).unwrap()
    }

    /// ONE ROW: the coin's state, and at a moment the 137 inputs, the forecast and the book. f1.feats + state.state, line by line
    pub fn row(&mut self, r: &Row) -> Option<u64> {
        if self.day.since == 0 { self.day.since = r.s; } if r.s > self.top { self.top = r.s; }
        self.n.rows += 1; if r.pool { self.n.rows_pool += 1; }
        let y = self.wid(r.user); let w = self.day.wal[y as usize]; let ws = if w.ws == u32::MAX { ZERO6 } else { self.day.ws[w.ws as usize] };
        self.coin_mut(r.coin, r.s); if self.bed.sick { return None; } let all = self.all_inputs; let mid = self.mids;
        let c = self.day.coins.get_mut(&r.coin).unwrap();
        if (r.s, r.i) < c.last && c.n > 0 { self.n.late += 1; } if c.in_pool && !r.pool { self.n.curve_after_pool += 1; } if r.pool { c.in_pool = true; } c.last = (r.s, r.i);
        let (s, x, v, k) = (r.s as i64, r.ds as f64, r.v as f64, r.k as f64); let lp = (v * v / k).ln(); let dt = (s - c.ls as i64) as f64;
        if c.n == 0 { c.lp0 = lp; c.pool0 = r.pool; }
        if r.s != c.ls { c.ssb = 0.0; c.sss = 0.0; c.ssn = 0; }
        if dt > 0.0 {
            for q in 0..6 { let d = (-dt / TS[q]).exp(); for z in 0..4 { c.a[q][z] *= d; } }
            for q in 0..3 { let d = (-dt / DD[q]).exp(); for z in 0..6 { c.g[q][z] *= d; } }
        }
        let gap = dt; c.ls = r.s;
        let (hi, new) = c.holders.slot(y); let isb = c.holders.k[hi] >> 31 == 1; let [b0, c0] = c.holders.v[hi]; let price = v * v / k / 1e3;
        let nb1 = (b0 - r.dq as f64).max(0.0);
        let c1 = if x > 0.0 { c0 + x } else if b0 > 0.0 { c0 * (nb1 / b0) } else { 0.0 };
        c.tc += c1 - c0; c.s2 += nb1 * nb1 - b0 * b0; c.s1 += nb1 - b0;
        if b0 <= 1.0 && nb1 > 1.0 { c.hold += 1; }
        if b0 > 1.0 && nb1 <= 1.0 { c.hold -= 1; }
        c.hr1 += (nb1 - b0) * ws[4]; c.hf += (nb1 - b0) * ws[0]; c.holders.v[hi] = [nb1, c1];
        let is_cre = y == c.cre;
        if is_cre { c.cb = nb1; if x < 0.0 { c.crs -= x; } }
        let mut isb = isb; if c.la.cs > 0 && r.s <= c.la.cs + 2 && x > 0.0 && !isb { isb = true; c.holders.k[hi] |= 1 << 31; }
        if isb { c.bb += nb1 - b0; }
        for q in 0..6 { if x > 0.0 { c.a[q][0] += x; c.a[q][2] += 1.0; } else { c.a[q][1] -= x; c.a[q][3] += 1.0; } }
        let newf = if new { 1.0 } else { 0.0 };
        for q in 0..3 {
            if x > 0.0 { c.g[q][0] += ws[0]; c.g[q][4] += newf * x; c.g[q][3] += ws[4] * x; } else { c.g[q][1] += ws[2]; c.g[q][3] += ws[4] * x; }
            c.g[q][2] += if x > 0.0 { ws[1] } else { ws[3] };
            if x.abs() >= 1.0 { c.g[q][5] += x; }
        }
        if v * v / k > c.mx { c.mx = v * v / k; c.tm = r.s; }
        let (sb0, sss0, ssn0) = (c.ssb, c.sss, c.ssn);
        if x > 0.0 { c.ssb += x; } else { c.sss -= x; }
        c.ssn += 1;
        // the good wallets' open bags (state.py state)
        if w.g > 0 {
            let g = c.grp.get_or_insert_with(|| Box::new(Grp { n: [0.0; 5], lo: [-1e9; 5], lc: [-1e9; 5], so: [0.0; 5], ex: [0.0; 5], w: Vec::new() })); let gi = w.g as usize;
            let e = match g.w.iter().position(|e| e.0 == y) { Some(p) => p, None => { g.w.push((y, 0.0, 0.0)); g.w.len() - 1 } }; let (gb0, co) = (g.w[e].1, g.w[e].2); let gb1 = (gb0 - r.dq as f64).max(0.0); g.w[e].1 = gb1;
            if gb0 <= 1.0 && gb1 > 1.0 { g.n[gi] += 1.0; g.lo[gi] = s as f64; }
            if x > 0.0 { g.w[e].2 = co + x; g.so[gi] += x; } else { let rr = if gb0 > 0.0 { co * (1.0 - gb1 / gb0) } else { 0.0 }; g.w[e].2 = co - rr; g.so[gi] -= rr; }
            if gb0 > 1.0 && gb1 <= 1.0 { g.n[gi] -= 1.0; g.lc[gi] = s as f64; g.ex[gi] += 1.0; }
        }
        let prev = c.hist.back().copied(); c.hist.push_back(H { s: r.s, ds: r.ds, lp }); c.n += 1;
        // ---- the moment
        let refused = c.la.refused; let cs = c.la.cs;
        let moment = x.abs() >= MIN_SOL && !r.bad && v >= V_MIN && (r.pool || v <= V_MAX) && !refused && (cs == 0 || r.s - cs.min(r.s) >= YOUNG);
        let mut ret = None;
        if moment {
            self.n.moments += 1; if r.pool { self.n.moments_pool += 1; } let no = !r.pool && cs == 0; if no { self.n.no_launch += 1; }
            let ok = r.s >= self.ok_from; let want = self.model.is_some() && (!no || all);
            if want || all {
                let mut f = Box::new([0f32; NX]); let n = c.hist.len();
                f[0] = v as f32; f[1] = r.pool as u8 as f32; f[2] = if cs > 0 { (s - cs as i64) as f32 } else { 1e6 }; f[3] = c.n as f32; f[4] = (lp - c.mx.ln()) as f32; f[5] = (s - c.tm as i64) as f32; f[6] = gap as f32; f[7] = (s - c.lb5) as f32; f[8] = (s - c.ls5) as f32;
                f[9] = if x > 0.0 { 1.0 } else { -1.0 }; f[10] = x.abs() as f32; f[11] = (x / v) as f32; f[12] = r.fee; f[13] = (nb1 / c.s1.max(1.0)) as f32; f[14] = if x < 0.0 { ((b0 - nb1) / b0.max(1.0)) as f32 } else { 0.0 };
                f[15] = if b0 > 1.0 && c0 > 0.01 { ((b0 * price * 1.0 - c0) / c0.max(0.01)) as f32 } else { 0.0 }; f[16] = newf as f32; f[17] = is_cre as u8 as f32;
                f[19] = sb0 as f32; f[20] = sss0 as f32; f[21] = ssn0 as f32; if let Some(p) = prev { f[22] = if p.ds > 0.0 { 1.0 } else { -1.0 }; f[23] = p.ds.abs(); } f[24] = r.nev as f32; f[25] = (s - c.s0 as i64) as f32;
                let mut h = 26;
                for a in LB { let z = c.hist.partition_point(|e| e.s as i64 <= s - a); f[h] = (lp - if z > 0 { c.hist[z - 1].lp } else if !c.pool0 { EM0.ln() } else { c.lp0 }) as f32; h += 1; }
                for q in 0..6 { f[h] = c.a[q][0] as f32; f[h + 1] = c.a[q][1] as f32; f[h + 2] = ((c.a[q][0] - c.a[q][1]) / (c.a[q][0] + c.a[q][1] + 0.1)) as f32; f[h + 3] = c.a[q][2] as f32; f[h + 4] = c.a[q][3] as f32; f[h + 5] = (lp - c.em[q]) as f32; h += 6; }
                for q in 0..3 { for z in 0..6 { f[h] = c.g[q][z] as f32; h += 1; } }
                let val = c.s1.max(0.0) * price;
                f[h] = c.hold as f32; f[h + 1] = (c.s2 / (c.s1 * c.s1).max(1.0)) as f32; f[h + 2] = (c.cb / c.s1.max(1.0)) as f32; f[h + 3] = (c.bb / c.s1.max(1.0)) as f32; f[h + 4] = c.crs as f32; f[h + 5] = ((val - c.tc) / c.tc.max(0.1)) as f32; f[h + 6] = (c.hr1 / c.s1.max(1.0)) as f32; f[h + 7] = (c.hf / c.s1.max(1.0)) as f32; h += 8;
                let (mut hi3, mut lo3, mut hi5, mut lo5, mut v5, mut v3, mut lpz, mut big) = (lp, lp, lp, lp, 0.0f64, 0.0f64, lp, 0.0f64); let mut z = n;
                while z > 0 && s - (c.hist[z - 1].s as i64) < 300 && n - z < 600 {
                    let e = c.hist[z - 1]; let l = e.lp; let d = lpz - l; lpz = l; v3 += d * d;
                    if l > hi3 { hi3 = l; } if l < lo3 { lo3 = l; } if (e.ds as f64) < big { big = e.ds as f64; }
                    if s - (e.s as i64) < 50 { v5 += d * d; if l > hi5 { hi5 = l; } if l < lo5 { lo5 = l; } }
                    z -= 1;
                }
                f[h] = (big / v) as f32; f[h + 1] = (lp - lo3) as f32; f[h + 2] = (hi3 - lp) as f32; f[h + 3] = (lp - lo5) as f32; f[h + 4] = (hi5 - lp) as f32; f[h + 5] = v5.sqrt() as f32; f[h + 6] = v3.sqrt() as f32; h += 7;
                for q in 0..6 { f[h] = ws[q] as f32; h += 1; }
                f[h] = c.la.cn as f32; f[h + 1] = c.la.cres as f32; f[h + 2] = c.la.same as f32; f[h + 3] = c.la.cfee as f32; f[h + 4] = c.la.nix as f32; h += 5;
                h += 4; debug_assert_eq!(h, NF);
                match &c.grp { Some(g) => for q in 0..4 { f[h + q * 5] = g.n[q + 1] as f32; f[h + q * 5 + 1] = (s as f64 - g.lo[q + 1]).min(5000.0) as f32; f[h + q * 5 + 2] = (s as f64 - g.lc[q + 1]).min(5000.0) as f32; f[h + q * 5 + 3] = g.so[q + 1] as f32; f[h + q * 5 + 4] = g.ex[q + 1] as f32; }, None => for q in 0..4 { f[h + q * 5 + 1] = 5000.0; f[h + q * 5 + 2] = 5000.0; } }
                let p = match (&self.model, no) { (Some(m), false) => { self.n.forecasts += 1; m.predict(&f) } _ => [f64::NAN; 4] };
                let dec = if no || !ok { -9.0 } else { half(p[0].max(p[1]).max(p[2]).max(p[3])) };
                self.mids += 1; let holed = c.holed && dec > BAR_BUY; if holed { self.n.holed_buys += 1; }
                self.moms.push(Mom { id: mid, row: *r, x: f, p, dec, no, age: if cs > 0 { (s - cs as i64) as f32 } else { 1e6 }, n: c.n, holed }); ret = Some((mid, if holed { BAR_BUY } else { dec }));
            } else if no { self.mids += 1; ret = Some((mid, -9.0)); }
        }
        for q in 0..6 { c.em[q] += (lp - c.em[q]) * (1.0 - (-dt.max(1.0) / TS[q]).exp()); }
        if x >= 0.5 { c.lb5 = s; }
        if x <= -0.5 { c.ls5 = s; }
        c.prune(r.s);
        // ---- the book
        if self.book && self.model.is_some() && (c.book.is_some() || ret.is_some_and(|m| m.1 > BAR_BUY)) {
            let rl = RowL { s: r.s, i: r.i, kx: if r.kx != 0 { r.kx - 1 } else { mid }, v, k, pool: r.pool, bad: r.bad };
            let mut b = c.book.take().unwrap_or_else(|| { self.day.active.push(r.coin); Box::new(Book { st: St::Idle, fs: None, closing: Vec::new(), after: Vec::new(), depth: 0 }) });
            let mut cx = Cx { land: &self.tab.land, sizes: &mut self.sizes, out: &mut self.out, n: &mut self.n, ids: &mut self.ids, coin: r.coin, open: &mut self.open_bags };
            b.row(&mut cx, RowM { r: rl, m: ret }, x);
            if b.idle() { self.day.active.retain(|k| *k != r.coin); } else { c.book = Some(b); }
        }
        if r.s >= self.day.swept + 256 { self.sweep(r.s); }
        ret.map(|m| m.0)
    }
    /// the feed had a hole (trades lost, a stream that came back): the coins alive now miss rows; none of them gives a would-buy until the day's turn. Later coins do
    pub fn hole(&mut self) { self.n.holes += 1; for c in self.day.coins.values_mut() { c.holed = true; } }
    /// once in 256 slots: the quiet coins' old rows go
    fn sweep(&mut self, now: u32) { self.day.swept = now; for c in self.day.coins.values_mut() { if c.hist.len() > 1 { c.prune(now); } }
        // (dip122) the quiet ones go to bed
        let bed = &mut self.bed; let holes = self.n.holes as u32; self.day.coins.retain(|k, c| c.book.is_some() || c.ls.saturating_add(QUIET) >= now || !bed.put(*k, c, holes)); if self.day.coins.capacity() > 4 * self.day.coins.len().max(1_024) { let n = self.day.coins.len(); self.day.coins.shrink_to(2 * n); } }
    /// the feed stands at slot `s`: the book's places that lie two slots back are passed for every coin (its own next row says so sooner)
    pub fn clock(&mut self, s: u32) {
        if self.day.active.is_empty() { return; } let act = self.day.active.clone();
        for coin in act { let Some(c) = self.day.coins.get_mut(&coin) else { continue }; let Some(mut b) = c.book.take() else { continue };
            let mut cx = Cx { land: &self.tab.land, sizes: &mut self.sizes, out: &mut self.out, n: &mut self.n, ids: &mut self.ids, coin, open: &mut self.open_bags }; b.clock(&mut cx, s);
            if b.idle() { self.day.active.retain(|k| *k != coin); } else { c.book = Some(b); } }
    }
    /// the day's turn (a tape's end): open bags are valued at the coin's last row, as the study values them; then everything a tape does not know is forgotten
    pub fn turn(&mut self, slot: u32) { self.end_books("day_turn"); self.n.turns += 1; self.day = Day::new(slot, false); self.bed.clear(); }
    /// every bag and sale of the book to its end (a tape's end)
    pub fn end_books(&mut self, why: &'static str) {
        let act = std::mem::take(&mut self.day.active);
        for coin in act { let Some(c) = self.day.coins.get_mut(&coin) else { continue }; let Some(mut b) = c.book.take() else { continue };
            let mut cx = Cx { land: &self.tab.land, sizes: &mut self.sizes, out: &mut self.out, n: &mut self.n, ids: &mut self.ids, coin, open: &mut self.open_bags }; b.end(&mut cx, why); }
        self.open_bags = 0;
    }
}

struct Cx<'a> { land: &'a Land, sizes: &'a mut Sizes, out: &'a mut Vec<Out>, n: &'a mut Counts, ids: &'a mut u64, coin: u64, open: &'a mut u32 }
impl Book {
    fn idle(&self) -> bool { matches!(self.st, St::Idle) && self.closing.is_empty() && self.after.is_empty() }
    fn row(&mut self, cx: &mut Cx, m: RowM, ds: f64) {
        // what others did behind a would-buy
        let mut i = 0; while i < self.after.len() { let a = &mut self.after[i]; if m.r.s > a.s + 1 && a.next.is_none() { a.next = Some((a.n, a.buy, a.sell)); } a.n += 1; if ds > 0.0 { a.buy += ds; } else { a.sell -= ds; } for (j, k) in [1u32, 3, 10].into_iter().enumerate() { if a.n == k { a.marks[j] = Some((a.buy, a.sell)); } }
            if a.n >= 10 && a.next.is_some() { let a = self.after.swap_remove(i); cx.out.push(Out::After { id: a.id, coin: cx.coin, marks: a.marks, next_slot: a.next.unwrap(), rows: a.n }); } else { i += 1; } }
        self.step(cx, m);
    }
    fn step(&mut self, cx: &mut Cx, m: RowM) {
        let r = m.r; let at = (r.s, r.i as i64);
        // a pending buy whose place this row has reached
        while let St::Pending { bag, .. } = &self.st { if at >= bag.land { self.resolve(cx); } else { break; } }
        // an open bag whose 1,000 slots are over
        if let St::Open { bag, last } = &self.st { if r.s >= bag.land.0 + TMAX { let (bag, last) = (bag.clone(), *last); self.close(cx, bag, "1000_slots", None, None, f64::NAN, last); } }
        // the sales on their way
        // (a row looked at again moves only the sales decided in that second look: the others have seen it)
        let again = self.depth > 0;
        let mut i = 0; while i < self.closing.len() { let c = &mut self.closing[i]; if again && !c.fresh { i += 1; continue; } if !c.landed { let p = c.place.at(cx.sizes); if at < p { c.z = r; } else { c.landed = true; c.at = p; c.land = Val::start(&c.z); if c.kq.is_none() { c.kq = Some(c.z); c.trig = Val::start(&c.z); } } }
            Self::val(cx, c, Some(&r), 0); if Self::done(cx, c) { self.closing.swap_remove(i); } else { i += 1; } }
        match &mut self.st {
            St::Pending { last, buf, .. } => { *last = r; buf.push(m); }
            St::Open { bag, last } => {
                if at < (bag.land.0 + TMAX, bag.land.1) { *last = r; }
                if let Some((mid, p)) = m.m { if at > bag.land && p < BAR_SELL { let (bag, _) = (bag.clone(), ()); let d = cx.land.draw(r.s, r.i, r.kx, 1); self.close(cx, bag, "forecast", Some((r, mid)), Some(d), p, r); } }
            }
            St::Idle => if let Some((mid, p)) = m.m { if p > BAR_BUY && self.fs.is_none_or(|f| at > f.at(cx.sizes)) {
                let land = cx.land.draw(r.s, r.i, r.kx, 0); *cx.ids += 1; cx.n.picks += 1; *cx.open += 1;
                let bag = Bag { id: *cx.ids, coin: cx.coin, k: r, mom: mid, p, land, j: r, tok: 0.0, tok_trig: tokens(&r, SIZE / (1.0 + FEE)) };
                cx.out.push(Out::Pick { id: bag.id, coin: cx.coin, mom: mid, land, open: *cx.open }); self.after.push(After { id: bag.id, s: r.s, n: 0, buy: 0.0, sell: 0.0, marks: [None; 3], next: None });
                self.st = St::Pending { bag, last: r, buf: Vec::new() };
            } },
        }
    }
    /// the feed has passed the pending buy's place: bought behind the last row in front of it, or lost there (then the rows since its trigger are looked at again: the next would-buy)
    fn resolve(&mut self, cx: &mut Cx) {
        let St::Pending { mut bag, last, buf } = std::mem::replace(&mut self.st, St::Idle) else { return }; let j = last; let x = SIZE / (1.0 + FEE);
        let lost = if j.bad { Some("off_curve") } else if !j.pool && j.v + SIZE > V_CAP { Some("curve_full") } else { None };
        cx.out.push(Out::Land { id: bag.id, coin: cx.coin, j, rows_front: buf.len() as u32, tok: if lost.is_some() { 0.0 } else { tokens(&j, x) }, lost });
        if lost.is_some() { cx.n.lost += 1; *cx.open = cx.open.saturating_sub(1); self.depth += 1; for m in buf { self.step(cx, m); } self.depth -= 1; if self.depth == 0 { for c in self.closing.iter_mut() { c.fresh = false; } } }
        else { cx.n.bought += 1; bag.j = j; bag.tok = tokens(&j, x); self.st = St::Open { bag, last: j }; }
    }
    /// a would-sale: by the forecast at row `kq` (its place drawn, .1 slot later), or at the 1,000 slots
    fn close(&mut self, cx: &mut Cx, bag: Bag, why: &'static str, kq: Option<(RowL, u64)>, draw: Option<(u32, i64)>, p: f64, z: RowL) {
        let place = match draw { Some(d) => Place { s: d.0, i: d.1, late: true, floor: Some(bag.land) }, None => Place { s: bag.land.0 + TMAX, i: bag.land.1, late: false, floor: Some(bag.land) } };
        cx.n.sells += 1; cx.out.push(Out::Sell { id: bag.id, coin: cx.coin, why, mom: kq.map(|k| k.1), p, kq: kq.map(|k| k.0) });
        let trig = kq.map_or(Val::Wait, |k| Val::start(&k.0));
        self.closing.push(Closing { fresh: self.depth > 0, bag, why, kq: kq.map(|k| k.0), place, z, landed: false, at: (0, 0), land: Val::Wait, trig, told_wait: false, told_pool: false }); self.fs = Some(place); self.st = St::Idle;
    }
    /// one closing's two prices a row (or the clock, or the end) further
    fn val(cx: &mut Cx, c: &mut Closing, r: Option<&RowL>, end: u8) {
        let x = SIZE / (1.0 + FEE);
        for w in 0..2 { let (v, tok, vb) = if w == 0 { (&mut c.land, c.bag.tok, c.bag.j.pool) } else { (&mut c.trig, c.bag.tok_trig, c.bag.k.pool) };
            if let (Val::Pool, Some(r)) = (&*v, r) { if r.pool { *v = Val::Slots { until: r.s + POOL_WAIT, last: *r }; if w == 0 && !c.told_pool { c.told_pool = true; cx.out.push(Out::Grad { id: c.bag.id, coin: cx.coin, what: "pool_first_trade", at: *r }); } } }
            else if let (Val::Slots { until, last }, Some(r)) = (&mut *v, r) { if *until != 0 { if r.s <= *until { *last = *r; } else { let l = *last; *v = Val::Done { g: sol_out(&l, tok, x, vb), at: l, never: false }; } } }
            if let Val::Slots { until: 0, last } = &*v { let l = *last; *v = Val::Done { g: sol_out(&l, tok, x, vb), at: l, never: false }; }
            if end == 1 { if let Val::Slots { last, .. } = &*v { let l = *last; *v = Val::Done { g: sol_out(&l, tok, x, vb), at: l, never: false }; } if let Val::Pool = &*v { *v = Val::Done { g: 0.0, at: c.z, never: true }; } }
            if w == 0 && matches!(v, Val::Pool) && !c.told_wait { c.told_wait = true; cx.out.push(Out::Grad { id: c.bag.id, coin: cx.coin, what: "curve_full_waits_for_pool", at: c.z }); }
        }
    }
    fn done(cx: &mut Cx, c: &mut Closing) -> bool {
        let (Val::Done { g, at, never }, true) = (c.land, c.landed) else { return false }; let Val::Done { g: g2, .. } = c.trig else { return false };
        cx.n.exits += 1; if never { cx.n.never += 1; } *cx.open = cx.open.saturating_sub(1);
        cx.out.push(Out::Exit { id: c.bag.id, coin: cx.coin, why: c.why, bag: c.bag.clone(), at: c.at, z: c.z, sold_at: (!never).then_some(at), net: Some(g * (1.0 - FEE) - SIZE - FIX), trig_net: Some(g2 * (1.0 - FEE) - SIZE - FIX), kq: c.kq, never }); true
    }
    fn clock(&mut self, cx: &mut Cx, s: u32) {
        while let St::Pending { bag, .. } = &self.st { if bag.land.0 + 2 <= s { self.resolve(cx); } else { break; } }
        if let St::Open { bag, last } = &self.st { if bag.land.0 + TMAX + 2 <= s { let (bag, last) = (bag.clone(), *last); self.close(cx, bag, "1000_slots", None, None, f64::NAN, last); } }
        let mut i = 0; while i < self.closing.len() { let c = &mut self.closing[i]; if !c.landed { let p = c.place.at(cx.sizes); if p.0 + 2 <= s { c.landed = true; c.at = p; c.land = Val::start(&c.z); if c.kq.is_none() { c.kq = Some(c.z); c.trig = Val::start(&c.z); } } }
            for v in [&mut c.land, &mut c.trig] { if let Val::Slots { until, last } = v { if *until != 0 && *until + 2 <= s { *until = 0; let _ = last; } } }
            Self::val(cx, c, None, 0); if Self::done(cx, c) { self.closing.swap_remove(i); } else { i += 1; } }
        let mut i = 0; while i < self.after.len() { let a = &mut self.after[i]; if s > a.s + 3 && a.next.is_none() { a.next = Some((a.n, a.buy, a.sell)); } if s > a.s + 50 { let a = self.after.swap_remove(i); cx.out.push(Out::After { id: a.id, coin: cx.coin, marks: a.marks, next_slot: a.next.unwrap(), rows: a.n }); } else { i += 1; } }
    }
    /// the tape's end / the day's turn
    fn end(&mut self, cx: &mut Cx, why: &'static str) {
        while let St::Pending { .. } = &self.st { self.resolve(cx); }
        if let St::Open { bag, last } = &self.st { let (bag, last) = (bag.clone(), *last); self.close(cx, bag, why, None, None, f64::NAN, last); }
        for mut c in std::mem::take(&mut self.closing) { if !c.landed { c.landed = true; c.at = c.place.at(cx.sizes); c.land = Val::start(&c.z); if c.kq.is_none() { c.kq = Some(c.z); c.trig = Val::start(&c.z); } } Self::val(cx, &mut c, None, 1); Self::done(cx, &mut c); }
        for a in std::mem::take(&mut self.after) { cx.out.push(Out::After { id: a.id, coin: cx.coin, marks: a.marks, next_slot: a.next.unwrap_or((a.n, a.buy, a.sell)), rows: a.n }); }
    }
}

// ---------------------------------------------------------------------------------------------------------------- a replay's tape (tools/cv_tape.py)
pub const TAPE_MAGIC: &[u8; 8] = b"CVX\x01\0\0\0\0";
/// what a replay of recorded slots has no other way to know: the sizes of the slots, the launch table, the tips of the pump transactions, the PumpSwap pools
/// and their trades. Read forward as the replay goes (nothing of it lies in memory but the sizes)
pub struct Tape { pub head: serde_json::Value, pub sizes: (u32, Vec<u32>), la: Sec<40>, tip: Sec<12>, pl: Sec<48>, pt: Sec<80>, tip_slot: u32, tips: FxHashMap<u32, u32>, pub turn_at: Vec<u32> }
struct Sec<const N: usize> { f: std::io::BufReader<std::fs::File>, left: u64, next: Option<[u8; N]> }
impl<const N: usize> Sec<N> {
    fn open(p: &str, at: u64, n: u64) -> std::io::Result<Sec<N>> { use std::io::{Seek, SeekFrom}; let mut f = std::fs::File::open(p)?; f.seek(SeekFrom::Start(at))?; let mut s = Sec { f: std::io::BufReader::with_capacity(1 << 16, f), left: n, next: None }; s.read(); Ok(s) }
    fn read(&mut self) { use std::io::Read; self.next = None; if self.left > 0 { let mut b = [0u8; N]; if self.f.read_exact(&mut b).is_ok() { self.next = Some(b); self.left -= 1; } else { self.left = 0; } } }
    fn at(&self) -> Option<(u32, u32)> { self.next.as_ref().map(|b| (u32::from_le_bytes(b[0..4].try_into().unwrap()), u32::from_le_bytes(b[4..8].try_into().unwrap()))) }
}
impl Tape {
    pub fn open(p: &str) -> Result<Tape, String> {
        use std::io::Read; let e = |x: std::io::Error| format!("{p}: {x}"); let mut f = std::fs::File::open(p).map_err(e)?; let mut b = [0u8; 12]; f.read_exact(&mut b).map_err(e)?; if &b[..8] != TAPE_MAGIC { return Err(format!("{p}: not a CV tape file")); }
        let hl = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize; let mut h = vec![0u8; hl.min(1 << 20)]; f.read_exact(&mut h).map_err(e)?; let head: serde_json::Value = serde_json::from_slice(&h).map_err(|x| format!("{p}: its head: {x}"))?;
        let n = |k: &str| head["counts"][k].as_u64().ok_or_else(|| format!("{p}: no count of {k}")); let (nm, la, tip, pl, pt) = (n("nm")?, n("la")?, n("tip")?, n("pl")?, n("pt")?); let mut at = (12 + hl) as u64;
        let mut sb = vec![0u8; nm as usize * 4]; f.read_exact(&mut sb).map_err(e)?; let sizes = (head["s0"].as_u64().ok_or("no s0")? as u32, sb.chunks_exact(4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).collect()); at += nm * 4;
        let la_ = Sec::open(p, at, la).map_err(e)?; at += la * 40; let tip_ = Sec::open(p, at, tip).map_err(e)?; at += tip * 12; let pl_ = Sec::open(p, at, pl).map_err(e)?; at += pl * 48; let pt_ = Sec::open(p, at, pt).map_err(e)?; at += pt * 80;
        if f.metadata().map_err(e)?.len() != at { return Err(format!("{p}: its length is not what its head says")); }
        let turn_at = head["turn_at"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64().map(|x| x as u32)).collect()).unwrap_or_default();
        Ok(Tape { head, sizes, la: la_, tip: tip_, pl: pl_, pt: pt_, tip_slot: 0, tips: FxHashMap::default(), turn_at })
    }
    /// the launches up to slot `s`, in the order of the chain
    pub fn launches(&mut self, s: u32, f: &mut dyn FnMut(LaunchIn)) {
        while let Some(b) = self.la.next { let u = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap()); let cs = u32::from_le_bytes(b[24..28].try_into().unwrap()); if cs > s { break; }
            f(LaunchIn { coin: u(0), slot: cs, creator: u(8), name: u(16), cfee: f32::from_le_bytes(b[32..36].try_into().unwrap()), nix: b[36], refused: b[37] & 1 == 1, cre_in_day: b[37] & 2 == 2 }); self.la.read(); }
    }
    /// the tips (lamports) of the pump transaction at (s, i)
    pub fn tip(&mut self, s: u32, i: u32) -> u32 {
        if s != self.tip_slot { self.tip_slot = s; self.tips.clear(); while let Some((ts, ti)) = self.tip.at() { if ts > s { break; } if ts == s { self.tips.insert(ti, u32::from_le_bytes(self.tip.next.unwrap()[8..12].try_into().unwrap())); } self.tip.read(); } }
        self.tips.get(&i).copied().unwrap_or(0)
    }
    /// the PumpSwap transactions in front of place (s, i): slot, place, fee + tips, events (a pool's opening first)
    pub fn pools(&mut self, s: u32, i: u32, f: &mut dyn FnMut(u32, u32, u64, &[PoolEv])) {
        let mut evs: Vec<PoolEv> = Vec::new();
        loop {
            let at = match (self.pl.at(), self.pt.at()) { (Some(a), Some(b)) => a.min(b), (Some(a), None) | (None, Some(a)) => a, (None, None) => break }; if at >= (s, i) { break; } evs.clear(); let mut fee = 0u64;
            while self.pl.at() == Some(at) { let b = self.pl.next.unwrap(); let u = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap()); evs.push(PoolEv::Create { pool: u(8), coin: u(16), base: u(24), quote: u(32), wsol: b[40] == 1 }); self.pl.read(); }
            while self.pt.at() == Some(at) { let b = self.pt.next.unwrap(); let u = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap()); fee = u32::from_le_bytes(b[72..76].try_into().unwrap()) as u64;
                evs.push(PoolEv::Trade { pool: u(12), user: u(20), base: u(28), q: u(36), y: u(44), x: u(52), virt: u(60) as i64, lp_bps: u32::from_le_bytes(b[68..72].try_into().unwrap()) as u64, buy: b[9] == 1 }); self.pt.read(); }
            f(at.0, at.1, fee, &evs);
        }
    }
}

#[cfg(test)]
#[path = "cv_tests.rs"]
mod cv_tests;
