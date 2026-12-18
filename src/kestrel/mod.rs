//! KESTREL-Lite (shadow): the 122 first-shred launch features of the launchbest-1217 study and its frozen LightGBM model
//! (model_B_EVh_1217.txt, "pick if prediction >= 0"). PURE: no I/O but the snapshot codec; the probe's glue is in
//! kestrel_live.rs, the tape replay (warm-start builder + parity) in kestrel_tape.rs.
//!
//! The CONTRACT is the study's Python (bit-level where it matters):
//!   * stream features    sniper-flashhonest-1207/code/shadowlib.py Stream.add / resolve (KEEP_STREAM of feats_honest.py)
//!   * honest additions   sniper-flashwatch-1216/src/feats_honest.py (strict counters, py_*, crb_*, wt_*, ix_*, c_cul/c_cup, e_*)
//!   * launch rows        pipe.py build_from + shadowlib.labels on the ex.py rows (ok rows, one per (mint, slot, idx))
//! Every feature uses only launches / rows of EARLIER slots (resolved outcomes only after the 46-slot lag) plus the create
//! tx itself. Wallet / creator / user / uri / symbol keys are pandas' H64 (siphash-2-4 "0123456789123456" + splitmix
//! finaliser), the same int64 the study used. Float sums follow numpy's pairwise summation; KEEP_STREAM values and the
//! model input are float32 as in the study (feats_honest stored them as float32; freeze_B fed .astype(np.float32)).
use rustc_hash::{FxHashMap, FxHashSet};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

// ==================================================================================================================
// the frozen inputs (B_model_spec.json "features" without the 12 sh_*; model column k = FEATS[k])
// ==================================================================================================================
pub const NF: usize = 122;
pub const FEATS: [&str; NF] = ["dev_sol", "dev_bought", "c_fee", "c_tip", "c_ns", "c_jito", "c_prio", "name_len", "sym_len", "sym_up", "name_nonascii",
    "name_dollar", "name_digit", "name_words", "name_eq_sym", "uri_len", "uri_host", "hour", "hour_s", "hour_c", "prev5_creates", "cr_n_res", "cr_mean_out",
    "cr_max_out", "cr_last_out", "cr_hit1", "cr_hit0", "cr_mean_n", "cr_mean_px", "cr_last3_out", "cr_follow_wallets", "cr_repeat_wallets", "cr_bot_wallets",
    "sym_hot_n", "sym_hot_mean", "sym_hot_max", "uri_hot_n", "uri_hot_mean", "crl_gap", "crl_nw", "crl_bots", "crl_sol1", "crl_max", "cr_mean3", "cr_hit3",
    "cr_med3", "cr_nbuy3", "cr_mean10", "cr_hit10", "cr_med10", "cr_nbuy10", "cr_ewm", "cr_trend", "cr_std10", "cr_since_hit", "cr_hits_all",
    "cr_first_out_slot", "cr_big_n10", "mk_n_5m", "mk_sol_5m", "mk_hit1_5m", "mk_n_30m", "mk_sol_30m", "mk_hit1_30m", "mk_n_2h", "mk_sol_2h", "mk_hit1_2h",
    "fol_exp_sol", "fol_bots", "fol_rep", "fol_hitrate", "cr_n_seen_s", "cr_idle_slots_s", "cr_rate_1h_s", "cr_gap_med_s", "cr_gap_cv_s", "uri_reuse_s",
    "uri_reuse_5m_s", "sym_reuse_s", "sym_reuse_5m_s", "sym_reuse_1h_s", "e_heat_trend", "e_heat30_2h", "e_logn5", "e_cr_vs_mk", "e_dev_x_hit", "e_idle_log_s",
    "c_cul", "c_cup", "e_fee_per_cul", "ix_n", "ix_first", "ix_buy", "ix_extend", "ix_split", "ix_feeshare", "ix_migcre", "ix_getfees", "ix_xfer", "ix_setauth",
    "py_n_seen", "py_idle", "py_ncre", "py_n_res", "py_mean_out", "py_hit1", "py_max_out", "py_ne_cre", "wt_n", "wt_buys", "wt_sells", "wt_age", "wt_idle",
    "crb_prev_n", "crb_prev_sol", "crb_prev_wn", "crb_prev_max", "crb_frac", "crb_w_rep_mean", "crb_w_rep_max", "crb_w_hit_mean", "crb_w_known"];
/// the frozen model's sha256 (B_model_spec.json model_EVh_sha256)
pub const MODEL_SHA256: &str = "28a2377fa07e08943d361fee8c03eef082d09ef61071892281723764d80a8775";
pub const MODEL_DEFAULT: &str = "/root/apex/kestrel/model_B_EVh_1217.txt";

pub fn fi(name: &str) -> usize { FEATS.iter().position(|f| *f == name).unwrap_or_else(|| panic!("kestrel: unknown feature {name}")) }

/// the curve constant of the study (shadowlib K = 30e9 * 1.073e15)
pub const K: f64 = 30e9 * 1.073e15;
/// the 46-slot resolution lag (outcomes of a launch are known 46 slots after its create)
pub const LAG: u64 = 46;
/// rows of a launch: slots create .. create + 45 (ex.py W)
pub const W: u64 = 45;

// ==================================================================================================================
// pandas H64 (pd.util.hash_array(object strings, categorize=False).view(int64))
// ==================================================================================================================
pub fn h64(s: &[u8]) -> i64 {
    #[inline] fn rotl(x: u64, b: u32) -> u64 { x.rotate_left(b) }
    let k0 = u64::from_le_bytes(*b"01234567");
    let k1 = u64::from_le_bytes(*b"89123456");
    let (mut v0, mut v1, mut v2, mut v3) = (k0 ^ 0x736f6d6570736575, k1 ^ 0x646f72616e646f6d, k0 ^ 0x6c7967656e657261, k1 ^ 0x7465646279746573);
    macro_rules! rnd { () => {
        v0 = v0.wrapping_add(v1); v1 = rotl(v1, 13); v1 ^= v0; v0 = rotl(v0, 32);
        v2 = v2.wrapping_add(v3); v3 = rotl(v3, 16); v3 ^= v2;
        v0 = v0.wrapping_add(v3); v3 = rotl(v3, 21); v3 ^= v0;
        v2 = v2.wrapping_add(v1); v1 = rotl(v1, 17); v1 ^= v2; v2 = rotl(v2, 32);
    } }
    let n = s.len();
    let end = n - n % 8;
    let mut i = 0;
    while i < end {
        let m = u64::from_le_bytes(s[i..i + 8].try_into().unwrap());
        v3 ^= m; rnd!(); rnd!(); v0 ^= m;
        i += 8;
    }
    let mut b: u64 = ((n as u64) & 0xff) << 56;
    for (j, c) in s[end..].iter().enumerate() { b |= (*c as u64) << (8 * j); }
    v3 ^= b; rnd!(); rnd!(); v0 ^= b; v2 ^= 0xff;
    rnd!(); rnd!(); rnd!(); rnd!();
    let mut v = v0 ^ v1 ^ v2 ^ v3;
    v ^= v >> 30; v = v.wrapping_mul(0xBF58476D1CE4E5B9); v ^= v >> 27; v = v.wrapping_mul(0x94D049BB133111EB); v ^= v >> 31;
    v as i64
}
pub fn h64s(s: &str) -> i64 { h64(s.as_bytes()) }
/// a pubkey's H64 (of its base58 string, as the study keyed wallets)
pub fn h64pk(k: &[u8; 32]) -> i64 { h64(bs58::encode(k).into_string().as_bytes()) }

// ==================================================================================================================
// numpy-equal float helpers (pairwise summation of add.reduce, mean, median, std)
// ==================================================================================================================
fn pw(a: &[f64]) -> f64 {
    let n = a.len();
    if n < 8 {
        let mut r = 0.0f64; // numpy: res = 0.; res += a[i]  (-0. edge: not reached by our sums)
        for x in a { r += *x; }
        r
    } else if n <= 128 {
        let mut r = [a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7]];
        let mut i = 8;
        while i < n - (n % 8) {
            for j in 0..8 { r[j] += a[i + j]; }
            i += 8;
        }
        let mut res = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
        while i < n { res += a[i]; i += 1; }
        res
    } else {
        let mut n2 = n / 2;
        n2 -= n2 % 8;
        pw(&a[..n2]) + pw(&a[n2..])
    }
}
/// np.sum / ndarray.sum of a contiguous float64 array (initial 0.0 + pairwise)
pub fn np_sum(a: &[f64]) -> f64 { 0.0 + pw(a) }
pub fn np_mean(a: &[f64]) -> f64 { if a.is_empty() { f64::NAN } else { np_sum(a) / a.len() as f64 } }
pub fn np_median(a: &[f64]) -> f64 {
    if a.is_empty() { return f64::NAN; }
    let mut v = a.to_vec();
    v.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { np_mean(&[v[n / 2 - 1], v[n / 2]]) }
}
pub fn np_std(a: &[f64]) -> f64 {
    let n = a.len() as f64;
    let m = np_sum(a) / n;
    let d: Vec<f64> = a.iter().map(|x| { let y = x - m; y * y }).collect();
    (np_sum(&d) / n).sqrt()
}
#[inline] pub fn f32r(x: f64) -> f64 { x as f32 as f64 }

// ==================================================================================================================
// Python str predicates (tables generated from the study's Python 3.14: kestrel_unitab.rs)
// ==================================================================================================================

#[allow(clippy::all)]
mod unitab;
/// the live adapter (own-tx fields, legs, guard, executed-feed rows, the scorer)
pub mod live;
fn in_ranges(t: &[(u32, u32)], c: u32) -> bool {
    match t.binary_search_by(|&(a, b)| if c < a { std::cmp::Ordering::Greater } else if c > b { std::cmp::Ordering::Less } else { std::cmp::Ordering::Equal }) { Ok(_) => true, Err(_) => false }
}
pub fn py_isdigit_c(c: char) -> bool { in_ranges(&unitab::PY_DIGIT, c as u32) }
pub fn py_isspace_c(c: char) -> bool { in_ranges(&unitab::PY_SPACE, c as u32) }
fn py_cased_lower(c: char) -> bool { in_ranges(&unitab::PY_LOWER_OR_TITLE, c as u32) }
fn py_upper_c(c: char) -> bool { in_ranges(&unitab::PY_UPPER, c as u32) }
/// str.isupper(): at least one cased char and no lowercase / titlecase char
pub fn py_isupper(s: &str) -> bool {
    let mut cased = false;
    for c in s.chars() {
        if py_cased_lower(c) { return false; }
        if py_upper_c(c) { cased = true; }
    }
    cased
}
/// str.lower() (full case mapping; Final_Sigma as CPython: preceded by a cased letter and not followed by one)
pub fn py_lower(s: &str) -> String {
    let cs: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let cased = |c: char| py_cased_lower(c) || py_upper_c(c);
    for (i, &c) in cs.iter().enumerate() {
        if c.is_ascii() { out.push(c.to_ascii_lowercase()); continue; }
        if c == '\u{3A3}' {
            let before = cs[..i].iter().rev().find(|x| !is_case_ignorable(**x)).is_some_and(|x| cased(*x));
            let after = cs[i + 1..].iter().find(|x| !is_case_ignorable(**x)).is_some_and(|x| cased(*x));
            out.push(if before && !after { '\u{3C2}' } else { '\u{3C3}' });
            continue;
        }
        let u = c as u32;
        match unitab::PY_LOWER_MAP.binary_search_by_key(&u, |e| e.0) {
            Ok(k) => for &x in unitab::PY_LOWER_MAP[k].1.iter() { if x != 0 { if let Some(ch) = char::from_u32(x) { out.push(ch); } } },
            Err(_) => out.push(c),
        }
    }
    out
}
fn is_case_ignorable(c: char) -> bool { matches!(c, '\'' | '.' | ':' | '^' | '`' | '\u{AD}' | '\u{B7}' | '\u{2019}') || (c as u32 >= 0x300 && c as u32 <= 0x36F) }
/// len(str.split()) (Python whitespace)
pub fn py_nwords(s: &str) -> usize {
    let mut n = 0;
    let mut inw = false;
    for c in s.chars() {
        if py_isspace_c(c) { inw = false; } else if !inw { inw = true; n += 1; }
    }
    n
}

// ==================================================================================================================
// rows and launches
// ==================================================================================================================
/// one ok row of a launch (ex.py): slot, block index, signer[0] H64, curve-token side (buy = the curve's token balance fell),
/// |token delta| and the curve's token balance after the tx (cp)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row { pub s: u64, pub i: u32, pub uid: i64, pub buy: bool, pub tok: f64, pub cp: f64 }

/// the create tx's own fields (everything a feature reads from the launch itself)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Own {
    pub name: String, pub sym: String, pub uri: String,
    /// block time (s): the tape's bt / live: wall clock at the first shred
    pub bt: i64,
    /// the tx fee (lamports), the tips (lamports), the signer count, as the collector recorded them (read as float32 by load_group)
    pub fee: f64, pub tip: f64, pub ns: f64,
    /// ComputeBudget limit / price (None = not set: NaN)
    pub cul: Option<f64>, pub cup: Option<f64>,
    /// the first 12 "Program log: Instruction: X" names (launches.jsonl ixn)
    pub ixn: Vec<String>,
    /// the curve's token balance after the create tx (dev_sol)
    pub cp0: f64,
}

/// a launch in the state: its keys, its create position, its rows (sorted by (slot, idx), first = the create)
#[derive(Clone, Debug, Default)]
pub struct LRec {
    pub id: u64,
    pub creator: i64, pub user: i64, pub sym: i64, pub uri: i64,
    pub cs: u64, pub ci: u32,
    /// heap order keys: the Stream's (cs, ks) and feats_honest's (cs, kf)
    pub ks: u64, pub kf: u64,
    /// base group of the study: insiders = creator + every signer of the create slot's idx <= ci + 4
    pub region: bool,
    pub rows: Vec<Row>,
    pub lab: Option<Lab>,
    pub res_s: bool, pub res_f: bool,
}

/// what a launch's 46 slots taught (labels universe A + the stream's per-launch sets)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lab {
    pub out_sol1: f64, pub out_sol3: f64, pub out_n3: u32, pub out_max3: f64, pub maxpx: f64,
    pub ws: Vec<i64>, pub fo: i64, pub seen: Vec<(i64, f64)>,
    pub ok: bool,
}

/// the launch's own creator bundle (create slot, ci < idx <= ci + 4, buys): bund_n, bund_sol, bund_wn, bund_max (float32 as
/// feats_honest's F) and the sorted unique buyer H64s (rebuild.py ub)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bund { pub n: f64, pub sol: f64, pub wn: f64, pub max: f64, pub ub: Vec<i64> }

/// build_from (pipe.py) on the sorted, de-duplicated ok rows: per-row slot offset, buy, SOL (lamports), VS, OUT. None = not built
pub struct Built { pub s: Vec<u64>, pub i: Vec<u32>, pub buy: Vec<bool>, pub sol: Vec<f64>, pub vs: Vec<f64>, pub out: Vec<bool>, pub uid: Vec<i64> }

pub fn build(rows: &[Row], cs: u64, ci: u32, creator: i64, region: bool) -> Result<Built, &'static str> {
    if rows.is_empty() { return Err("notx"); }
    if rows[0].s != cs || rows[0].i != ci { return Err("nocreate"); }
    if rows.iter().any(|r| r.cp > 1e15) { return Err("cp"); }
    let n = rows.len();
    let mut b = Built { s: Vec::with_capacity(n), i: Vec::with_capacity(n), buy: Vec::with_capacity(n), sol: Vec::with_capacity(n), vs: Vec::with_capacity(n), out: Vec::with_capacity(n), uid: Vec::with_capacity(n) };
    let reg: FxHashSet<i64> = if region { rows.iter().filter(|r| r.s == cs && r.i as u64 <= ci as u64 + 4).map(|r| r.uid).collect() } else { FxHashSet::default() };
    for (j, r) in rows.iter().enumerate() {
        let (buy, tok) = if j == 0 { (true, 1e15 - r.cp) } else { (r.buy, r.tok) };
        let vt = r.cp + 73e12;
        let vs = K / vt;
        let pre_vt = vt + if buy { tok } else { -tok };
        let pre_vs = K / pre_vt;
        if j == 0 && (pre_vs - 30e9).abs() > 1e6 { return Err("start"); }
        let insid = r.uid == creator || (region && reg.contains(&r.uid));
        b.s.push(r.s - cs); b.i.push(r.i); b.buy.push(buy); b.sol.push((vs - pre_vs).abs()); b.vs.push(vs); b.out.push(buy && !insid); b.uid.push(r.uid);
    }
    Ok(b)
}

/// shadowlib.labels (universe A, ins = ins_first = the first row after the bundle region) + the stream's ws / fo / seen
pub fn labels(b: &Built, ci: u32) -> Lab {
    let n = b.s.len();
    let mut nb0 = 0;
    while nb0 < n && b.s[nb0] == 0 { nb0 += 1; }
    let mut ins = 1usize;
    while ins < nb0 && b.i[ins] as u64 <= ci as u64 + 4 { ins += 1; }
    let sl: Vec<f64> = b.sol.iter().map(|x| x / 1e9).collect();
    let mut lab = Lab { ok: true, ..Default::default() };
    for kk in [1u64, 3] {
        let v: Vec<f64> = (0..n).filter(|&j| b.out[j] && b.s[j] <= kk && j >= ins).map(|j| sl[j]).collect();
        let s = np_sum(&v);
        if kk == 1 { lab.out_sol1 = s; } else {
            lab.out_sol3 = s;
            let mut u: Vec<i64> = (0..n).filter(|&j| b.out[j] && b.s[j] <= 3 && j >= ins).map(|j| b.uid[j]).collect();
            u.sort_unstable(); u.dedup(); lab.out_n3 = u.len() as u32;
            lab.out_max3 = v.iter().cloned().fold(f64::NAN, |a, x| if a.is_nan() || x > a { x } else { a });
            if v.is_empty() { lab.out_max3 = 0.0; }
        }
    }
    let mut mx = f64::NAN;
    for j in 0..n { if b.s[j] <= 45 && (mx.is_nan() || b.vs[j] > mx) { mx = b.vs[j]; } }
    lab.maxpx = mx / b.vs[ins.max(1) - 1];
    // em = OUT & s <= 3 (no ins restriction): ws, fo, seen (insertion = row order)
    let mut fo = -1i64;
    let mut idx: FxHashMap<i64, usize> = FxHashMap::default();
    for j in 0..n {
        if !(b.out[j] && b.s[j] <= 3) { continue; }
        if fo < 0 || (b.s[j] as i64) < fo { fo = b.s[j] as i64; }
        match idx.get(&b.uid[j]) {
            Some(&k) => lab.seen[k].1 += sl[j],
            None => { idx.insert(b.uid[j], lab.seen.len()); lab.seen.push((b.uid[j], 0.0 + sl[j])); }
        }
    }
    lab.fo = fo;
    lab.ws = lab.seen.iter().map(|x| x.0).collect();
    lab
}

pub fn bund_of(b: &Built, ci: u32) -> Bund {
    let mut sol = Vec::new();
    let mut ub: Vec<i64> = Vec::new();
    for j in 0..b.s.len() {
        if b.s[j] == 0 && b.i[j] > ci && b.i[j] as u64 <= ci as u64 + 4 && b.buy[j] { sol.push(b.sol[j] / 1e9); ub.push(b.uid[j]); }
    }
    ub.sort_unstable(); ub.dedup();
    let mx = sol.iter().cloned().fold(0.0f64, |a, x| if x > a { x } else { a });
    Bund { n: sol.len() as f64, sol: f32r(np_sum(&sol)), wn: ub.len() as f64, max: f32r(if sol.is_empty() { 0.0 } else { mx }), ub }
}

// ==================================================================================================================
// the state
// ==================================================================================================================
#[derive(Clone, Debug, Default)]
pub struct Hist { pub cs: u64, pub out3: f64, pub n3: u32, pub maxpx: f64, pub fo: i64 }

#[derive(Clone, Debug, Default)]
pub struct Cre {
    /// resolved launches in resolution order (cre_hist + chist)
    pub hist: Vec<Hist>,
    /// cre_last: (cs, len(ws), bots, out_sol1, out_max3)
    pub last: Option<(u64, u32, u32, f64, f64)>,
    /// cre_early / cwal: early outsider wallets in first-seen order with their launch counts
    pub ew: Vec<(i64, u32)>,
    pub ew_ix: Option<FxHashMap<i64, u32>>,
    /// feats_honest ca: create slots (count + the last 60)
    pub ca_n: u64, pub ca: VecDeque<u64>,
}
impl Cre {
    fn ew_add(&mut self, w: i64) {
        if self.ew_ix.is_none() && self.ew.len() >= 24 {
            self.ew_ix = Some(self.ew.iter().enumerate().map(|(k, e)| (e.0, k as u32)).collect());
        }
        if let Some(ix) = &mut self.ew_ix {
            match ix.get(&w) { Some(&k) => self.ew[k as usize].1 += 1, None => { ix.insert(w, self.ew.len() as u32); self.ew.push((w, 1)); } }
        } else {
            match self.ew.iter_mut().find(|e| e.0 == w) { Some(e) => e.1 += 1, None => self.ew.push((w, 1)) }
        }
    }
}

/// a wallet's early-outsider record (wal_early == wn, whit, wsol)
#[derive(Clone, Copy, Debug, Default)]
pub struct Wal { pub n: u32, pub hit: u32, pub sol: f64 }
/// a bundle wallet's record (feats_honest bw_n, bw_hit, bw_out)
#[derive(Clone, Copy, Debug, Default)]
pub struct Bw { pub n: u32, pub hit: u32, pub out: f64 }
/// a wallet's own tape rows (wt_*)
#[derive(Clone, Copy, Debug, Default)]
pub struct Wt { pub n: u32, pub b: u32, pub s: u32, pub first: u64, pub last: u64 }

#[derive(Clone, Debug, Default)]
pub struct User {
    pub n: u64, pub last_cs: u64, pub last_id: u64,
    pub last_b: Option<Bund>,
    /// the last 20 launches: (id, bund_n > 0)
    pub flags: VecDeque<(u64, bool)>,
    pub cres: Vec<i64>,
    /// resolved outcomes (out_sol3) in resolution order
    pub pres: Vec<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct Recent { pub n: u64, pub q: VecDeque<u64> }

#[derive(Default)]
pub struct KState {
    pub cr: FxHashMap<i64, Cre>,
    pub wal: FxHashMap<i64, Wal>,
    pub sym_res: FxHashMap<i64, VecDeque<(u64, f64)>>,
    pub uri_res: FxHashMap<i64, VecDeque<(u64, f64)>>,
    /// resolved launches (cs, out_sol3, hit, cum out_sol3 after, cum hit after) inside the 2 h window + the cum values before the front
    pub mk: VecDeque<(u64, f64, f64, f64, f64)>,
    pub mk_before: (f64, f64),
    /// how many resolved launches were pruned from the front (absolute index of mk[0] in the study's list)
    pub mk_off: u64,
    pub slot_creates: VecDeque<(u64, u32)>,
    pub us: FxHashMap<i64, Recent>,
    pub ss: FxHashMap<i64, Recent>,
    pub pl: FxHashMap<i64, User>,
    pub bw: FxHashMap<i64, Bw>,
    pub wt: FxHashMap<i64, Wt>,
    pub launches: FxHashMap<u64, LRec>,
    pend_s: BinaryHeap<Reverse<(u64, u64, u64)>>,
    pend_f: BinaryHeap<Reverse<(u64, u64, u64)>>,
    /// launches waiting for registration (their slot is not closed): (cs, ci, kf, id)
    reg_buf: Vec<(u64, u32, u64, u64)>,
    /// rows waiting for the wt commit, by slot
    row_buf: std::collections::BTreeMap<u64, Vec<(i64, bool)>>,
    /// every slot < cur is committed
    pub cur: u64,
    pub next_id: u64,
    pub stats: KStats,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct KStats { pub registered: u64, pub resolved: u64, pub unbuilt: u64, pub rows: u64, pub late_rows: u64, pub late_creates: u64 }

impl KState {
    pub fn new() -> KState { KState { next_id: 1, ..Default::default() } }

    /// a new stream launch (create at (cs, ci)); rows follow with add_row / add_launch_row. Returns its id.
    #[allow(clippy::too_many_arguments)]
    pub fn add_launch(&mut self, creator: i64, user: i64, sym: i64, uri: i64, cs: u64, ci: u32, ks: u64, kf: u64, region: bool, rows: Vec<Row>) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        if cs < self.cur { self.stats.late_creates += 1; }
        self.launches.insert(id, LRec { id, creator, user, sym, uri, cs, ci, ks, kf, region, rows, ..Default::default() });
        self.reg_buf.push((cs, ci, kf, id));
        id
    }
    /// a row of a tracked stream launch (live: from the executed feed)
    pub fn launch_row(&mut self, id: u64, r: Row) {
        if let Some(l) = self.launches.get_mut(&id) {
            if l.res_s || l.res_f { return; }
            match l.rows.binary_search_by(|x| (x.s, x.i).cmp(&(r.s, r.i))) { Ok(_) => {}, Err(p) => l.rows.insert(p, r) }
        }
    }
    /// a wallet row for wt (every ok row of every tracked launch, mayhem included)
    pub fn wt_row(&mut self, s: u64, uid: i64, buy: bool) {
        self.stats.rows += 1;
        if s < self.cur { self.stats.late_rows += 1; self.commit_wt(s, uid, buy); return; }
        self.row_buf.entry(s).or_default().push((uid, buy));
    }
    fn commit_wt(&mut self, s: u64, uid: i64, buy: bool) {
        let e = self.wt.entry(uid).or_insert(Wt { n: 0, b: 0, s: 0, first: s, last: s });
        e.n += 1;
        if buy { e.b += 1; } else { e.s += 1; }
        if s < e.first { e.first = s; }
        if s > e.last { e.last = s; }
    }

    /// close every slot < s: register buffered launches, commit buffered rows, resolve launches with cs + 46 < s
    pub fn advance(&mut self, s: u64) {
        if s <= self.cur { return; }
        // rows
        let keep = self.row_buf.split_off(&s);
        let done = std::mem::replace(&mut self.row_buf, keep);
        for (sl, v) in done { for (u, b) in v { self.commit_wt(sl, u, b); } }
        // registrations (slot order, then ci, then kf)
        let mut regs: Vec<(u64, u32, u64, u64)> = Vec::new();
        self.reg_buf.retain(|x| if x.0 < s { regs.push(*x); false } else { true });
        regs.sort_unstable();
        for (cs, ci, _, id) in regs { self.register(cs, ci, id); }
        // resolutions
        self.resolve_until(s);
        // window pruning
        // keep 2000 slots more than the 2 h window needs (a late / out-of-order query still finds its window)
        let lo = s.saturating_sub(LAG + 18000 + 2 + 2000);
        while self.mk.front().is_some_and(|x| x.0 < lo) { let x = self.mk.pop_front().unwrap(); self.mk_before = (x.3, x.4); self.mk_off += 1; }
        while self.slot_creates.front().is_some_and(|x| x.0 + 6 < s) { self.slot_creates.pop_front(); }
        self.cur = s;
    }

    fn register(&mut self, cs: u64, ci: u32, id: u64) {
        let _ = ci;
        let (creator, user, sym, uri, ks, kf) = { let l = &self.launches[&id]; (l.creator, l.user, l.sym, l.uri, l.ks, l.kf) };
        // Stream: slot_creates + pend
        match self.slot_creates.back_mut() { Some(x) if x.0 == cs => x.1 += 1, _ => self.slot_creates.push_back((cs, 1)) }
        self.pend_s.push(Reverse((cs, ks, id)));
        // feats_honest: ca, us, ss, pl, pcre, pend
        let c = self.cr.entry(creator).or_default();
        c.ca_n += 1; c.ca.push_back(cs); if c.ca.len() > 60 { c.ca.pop_front(); }
        let u = self.us.entry(uri).or_default();
        u.n += 1; u.q.push_back(cs); while u.q.front().is_some_and(|x| *x + 750 <= cs) { u.q.pop_front(); }
        let y = self.ss.entry(sym).or_default();
        y.n += 1; y.q.push_back(cs); if y.q.len() > 200 { y.q.pop_front(); }
        let b = self.launches.get(&id).and_then(|l| build(&l.rows, l.cs, l.ci, l.creator, l.region).ok()).map(|bb| bund_of(&bb, ci)).unwrap_or_default();
        let p = self.pl.entry(user).or_default();
        p.n += 1; p.last_cs = cs; p.last_id = id; p.flags.push_back((id, b.n > 0.0)); if p.flags.len() > 20 { p.flags.pop_front(); }
        p.last_b = Some(b);
        if !p.cres.contains(&creator) { p.cres.push(creator); }
        self.pend_f.push(Reverse((cs, kf, id)));
        self.stats.registered += 1;
    }

    fn lab_of(&mut self, id: u64) -> Lab {
        let l = self.launches.get_mut(&id).unwrap();
        if let Some(x) = &l.lab { return x.clone(); }
        let lab = match build(&l.rows, l.cs, l.ci, l.creator, l.region) { Ok(b) => labels(&b, l.ci), Err(_) => { self.stats.unbuilt += 1; Lab::default() } };
        l.lab = Some(lab.clone());
        lab
    }

    fn resolve_until(&mut self, s: u64) {
        // the Stream (shadowlib.resolve), heap order (cs, ks)
        while let Some(Reverse((cs, _, id))) = self.pend_s.peek().copied() {
            if cs + LAG >= s { break; }
            self.pend_s.pop();
            let lab = self.lab_of(id);
            let (creator, sym, uri) = { let l = &self.launches[&id]; (l.creator, l.sym, l.uri) };
            if lab.ok { self.resolve_stream(creator, sym, uri, cs, &lab); }
            let l = self.launches.get_mut(&id).unwrap(); l.res_s = true;
            if l.res_f { self.drop_launch(id); }
        }
        // feats_honest pres / bw, heap order (cs, kf)
        while let Some(Reverse((cs, _, id))) = self.pend_f.peek().copied() {
            if cs + LAG >= s { break; }
            self.pend_f.pop();
            let lab = self.lab_of(id);
            let (user, ci) = { let l = &self.launches[&id]; (l.user, l.ci) };
            let b = { let l = &self.launches[&id]; build(&l.rows, l.cs, l.ci, l.creator, l.region).ok().map(|bb| bund_of(&bb, ci)).unwrap_or_default() };
            if lab.ok {
                let hit = (lab.out_sol3 >= 1.0) as u32;
                for w in &b.ub { let e = self.bw.entry(*w).or_default(); e.n += 1; e.out += lab.out_sol3; e.hit += hit; }
                self.pl.entry(user).or_default().pres.push(lab.out_sol3);
            }
            // the user's bundle record from the complete rows
            if let Some(p) = self.pl.get_mut(&user) {
                if let Some(f) = p.flags.iter_mut().find(|f| f.0 == id) { f.1 = b.n > 0.0; }
                if p.last_id == id { p.last_b = Some(b); }
            }
            self.stats.resolved += 1;
            let l = self.launches.get_mut(&id).unwrap(); l.res_f = true;
            if l.res_s { self.drop_launch(id); }
        }
    }
    fn drop_launch(&mut self, id: u64) { self.launches.remove(&id); }

    fn resolve_stream(&mut self, c: i64, sym: i64, uri: i64, cs: u64, r: &Lab) {
        let bots = r.ws.iter().filter(|w| self.wal.get(w).map_or(0, |x| x.n) >= 20).count() as u32;
        let hit = (r.out_sol3 >= 1.0) as u32;
        {
            let e = self.cr.entry(c).or_default();
            e.hist.push(Hist { cs, out3: r.out_sol3, n3: r.out_n3, maxpx: r.maxpx, fo: r.fo });
            e.last = Some((cs, r.ws.len() as u32, bots, r.out_sol1, r.out_max3));
            for (w, _) in &r.seen { e.ew_add(*w); }
        }
        let q = self.sym_res.entry(sym).or_default(); q.push_back((cs, r.out_sol3)); if q.len() > 30 { q.pop_front(); }
        let q = self.uri_res.entry(uri).or_default(); q.push_back((cs, r.out_sol3)); if q.len() > 30 { q.pop_front(); }
        // appended in resolution order (the study's mk_cs list; a launch resolved after a later one stays where it lands)
        let hit1 = if r.out_sol3 >= 1.0 { 1.0 } else { 0.0 };
        let (cs0, ch0) = self.mk.back().map_or(self.mk_before, |x| (x.3, x.4));
        self.mk.push_back((cs, r.out_sol3, hit1, cs0 + r.out_sol3, ch0 + hit1));
        for (w, x) in &r.seen { let e = self.wal.entry(*w).or_default(); e.n += 1; e.sol += x; e.hit += hit; }
    }

    // --------------------------------------------------------------------------------------------------------------
    // the features of a launch at (cs, ci): the state must be advanced to cs (every slot < cs closed)
    // --------------------------------------------------------------------------------------------------------------
    pub fn features(&self, creator: i64, user: i64, sym_l: &str, uri: &str, cs: u64, own: &Own) -> [f64; NF] {
        let mut x = [f64::NAN; NF];
        let nan = f64::NAN;
        let mut set = |k: &str, v: f64| x[fi(k)] = v;
        let stream = |v: f64| f32r(v);
        // ---- own tx
        let vt0 = own.cp0 + 73e12;
        let dev = (K / vt0 - K / (vt0 + (1e15 - own.cp0))).abs() / 1e9;
        set("dev_sol", stream(dev));
        set("dev_bought", (dev > 0.001) as u8 as f64);
        let cfee = (own.fee as f32) as i64;
        let ctip = (own.tip as f32) as i64;
        let cns = (own.ns as f32) as i64;
        set("c_fee", stream(cfee as f64));
        set("c_tip", stream(ctip as f64 / 1e6));
        set("c_ns", cns as f64);
        set("c_jito", (ctip > 0) as u8 as f64);
        set("c_prio", stream((cfee - 5000 * cns).max(0) as f64 / 1e6));
        let (nm, sy, ur) = (own.name.as_str(), own.sym.as_str(), own.uri.as_str());
        let nsy = format!("{nm}{sy}");
        set("name_len", nm.chars().count() as f64);
        set("sym_len", sy.chars().count() as f64);
        set("sym_up", py_isupper(sy) as u8 as f64);
        set("name_nonascii", nsy.chars().filter(|c| !c.is_ascii()).count() as f64);
        set("name_dollar", (nm.starts_with('$') || sy.starts_with('$')) as u8 as f64);
        set("name_digit", nsy.chars().filter(|c| py_isdigit_c(*c)).count() as f64);
        set("name_words", py_nwords(nm) as f64);
        set("name_eq_sym", (py_lower(nm) == py_lower(sy)) as u8 as f64);
        set("uri_len", ur.chars().count() as f64);
        set("uri_host", if ur.contains("ipfs.io") { 1.0 } else if ur.contains("pinata") { 2.0 } else if ur.contains("arweave") { 3.0 } else if ur.contains("http") { 4.0 } else { 0.0 });
        let t = (own.bt + 5 * 3600).rem_euclid(86400) as f64 / 3600.0;
        set("hour", stream(t));
        set("hour_s", stream((2.0 * std::f64::consts::PI * t / 24.0).sin()));
        set("hour_c", stream((2.0 * std::f64::consts::PI * t / 24.0).cos()));
        // ---- Stream history
        let prev5: u32 = self.slot_creates.iter().filter(|x| x.0 + 5 >= cs && x.0 < cs).map(|x| x.1).sum();
        set("prev5_creates", prev5 as f64);
        let empty = Cre::default();
        let c = self.cr.get(&creator).unwrap_or(&empty);
        let h = &c.hist;
        let n = h.len();
        set("cr_n_res", n as f64);
        let so: Vec<f64> = h.iter().map(|e| e.out3).collect();
        if n > 0 {
            set("cr_mean_out", stream(np_mean(&so)));
            set("cr_max_out", stream(so.iter().cloned().fold(f64::NEG_INFINITY, f64::max)));
            set("cr_last_out", stream(so[n - 1]));
            set("cr_hit1", stream(so.iter().filter(|v| **v >= 1.0).count() as f64 / n as f64));
            set("cr_hit0", stream(so.iter().filter(|v| **v > 0.0).count() as f64 / n as f64));
            set("cr_mean_n", stream(np_mean(&h.iter().map(|e| e.n3 as f64).collect::<Vec<_>>())));
            set("cr_mean_px", stream(np_mean(&h.iter().map(|e| if e.maxpx < 20.0 { e.maxpx } else { 20.0 }).collect::<Vec<_>>())));
            set("cr_last3_out", stream(np_mean(&so[n.saturating_sub(3)..])));
        }
        let nw = c.ew.len();
        let wal_n = |w: &i64| self.wal.get(w).map_or(0, |e| e.n);
        set("cr_follow_wallets", nw as f64);
        set("cr_repeat_wallets", c.ew.iter().filter(|e| e.1 >= 2).count() as f64);
        set("cr_bot_wallets", c.ew.iter().filter(|e| wal_n(&e.0) >= 20).count() as f64);
        let hs = h64s(sym_l);
        let sr: Vec<f64> = match self.sym_res.get(&hs) { Some(q) => q.iter().filter(|e| (cs as i64 - e.0 as i64) < 27000).map(|e| e.1).collect(), None => vec![] };
        set("sym_hot_n", sr.len() as f64);
        set("sym_hot_mean", if sr.is_empty() { nan } else { stream(np_mean(&sr)) });
        set("sym_hot_max", if sr.is_empty() { nan } else { stream(sr.iter().cloned().fold(f64::NEG_INFINITY, f64::max)) });
        let hu = h64s(uri);
        let ur_: Vec<f64> = match self.uri_res.get(&hu) { Some(q) => q.iter().map(|e| e.1).collect(), None => vec![] };
        set("uri_hot_n", ur_.len() as f64);
        set("uri_hot_mean", if ur_.is_empty() { nan } else { stream(np_mean(&ur_)) });
        if let Some((lcs, lnw, lb, s1, mx3)) = c.last {
            set("crl_gap", (cs - lcs) as f64); set("crl_nw", lnw as f64); set("crl_bots", lb as f64); set("crl_sol1", stream(s1)); set("crl_max", stream(mx3));
        }
        // mk_* (2 h / 30 m / 5 m of resolved launches, resolved by cs - 46)
        let mut mkv = [nan; 9];
        for (k, wn) in [750u64, 4500, 18000].iter().enumerate() {
            let thr = cs as i64 - LAG as i64 - *wn as i64;
            let lo = self.bisect_left(thr);
            let hi = self.mk.len();
            let cnt = hi - lo;
            let before = |j: usize| -> (f64, f64) { if j == 0 { self.mk_before } else { let e = self.mk[j - 1]; (e.3, e.4) } };
            let (a1, a2) = before(lo);
            let (b1, b2) = before(hi);
            mkv[k * 3] = cnt as f64;
            if cnt > 0 { mkv[k * 3 + 1] = (b1 - a1) / cnt as f64; mkv[k * 3 + 2] = (b2 - a2) / cnt as f64; }
        }
        for (k, tag) in ["5m", "30m", "2h"].iter().enumerate() {
            set(&format!("mk_n_{tag}"), stream(mkv[k * 3])); set(&format!("mk_sol_{tag}"), stream(mkv[k * 3 + 1])); set(&format!("mk_hit1_{tag}"), stream(mkv[k * 3 + 2]));
        }
        // features2
        for ln in [3usize, 10] {
            if n > 0 {
                let z = &so[n.saturating_sub(ln)..];
                let hh = &h[n.saturating_sub(ln)..];
                set(&format!("cr_mean{ln}"), stream(np_mean(z)));
                set(&format!("cr_hit{ln}"), stream(np_mean(&hh.iter().map(|e| if e.out3 >= 1.0 { 1.0 } else { 0.0 }).collect::<Vec<_>>())));
                set(&format!("cr_med{ln}"), stream(np_median(z)));
                set(&format!("cr_nbuy{ln}"), stream(np_mean(&hh.iter().map(|e| e.n3 as f64).collect::<Vec<_>>())));
            }
        }
        if n > 0 {
            let mut num = 0.0f64;
            let mut p = 1.0f64;
            for v in so.iter().rev() { num += p * v; p *= 0.5; }
            let mut den = 0.0f64;
            let mut p = 1.0f64;
            for _ in 0..n { den += p; p *= 0.5; }
            set("cr_ewm", stream(num / den));
        }
        if n >= 6 { set("cr_trend", stream(np_mean(&so[n - 3..]) - np_mean(&so[n - 6..n - 3]))); }
        if n >= 3 { set("cr_std10", stream(np_std(&so[n.saturating_sub(10)..]))); }
        let hits: Vec<&Hist> = h.iter().filter(|e| e.out3 >= 1.0).collect();
        if let Some(l) = hits.last() { set("cr_since_hit", stream((cs - l.cs) as f64)); }
        set("cr_hits_all", hits.len() as f64);
        let fs: Vec<f64> = h[n.saturating_sub(10)..].iter().filter(|e| e.fo >= 0).map(|e| e.fo as f64).collect();
        if !fs.is_empty() { set("cr_first_out_slot", stream(np_mean(&fs))); }
        set("cr_big_n10", h[n.saturating_sub(10)..].iter().filter(|e| e.n3 >= 3).count() as f64);
        if nw > 0 && n > 0 {
            let (mut exp, mut nb, mut nrep) = (0.0f64, 0u32, 0u32);
            let mut hr: Vec<f64> = Vec::new();
            for (w, cn) in &c.ew {
                let e = self.wal.get(w).copied().unwrap_or_default();
                if e.n >= 3 { exp += *cn as f64 / n as f64 * (e.sol / e.n as f64); nb += 1; hr.push(e.hit as f64 / e.n as f64); }
                if *cn >= 2 { nrep += 1; }
            }
            set("fol_exp_sol", stream(exp)); set("fol_bots", nb as f64); set("fol_rep", nrep as f64);
            set("fol_hitrate", if nb > 0 { stream(np_mean(&hr)) } else { nan });
        }
        // ---- honest: strict counters (only launches of earlier slots: the state holds exactly those)
        let a = &c.ca;
        set("cr_n_seen_s", c.ca_n as f64);
        set("cr_idle_slots_s", match a.back() { Some(l) => (cs - l) as f64, None => 1e6 });
        set("cr_rate_1h_s", a.iter().filter(|v| cs - **v < 9000).count() as f64);
        if c.ca_n + 1 >= 4 {
            let mut b: Vec<f64> = a.iter().skip(a.len().saturating_sub(5)).map(|v| *v as f64).collect();
            b.push(cs as f64);
            let gp: Vec<f64> = b.windows(2).map(|w| w[1] - w[0]).collect();
            set("cr_gap_med_s", np_median(&gp));
            let m = np_mean(&gp);
            set("cr_gap_cv_s", np_std(&gp) / (m + 1.0));
        }
        let uq = self.us.get(&hu);
        set("uri_reuse_s", uq.map_or(0, |u| u.n) as f64);
        set("uri_reuse_5m_s", uq.map_or(0, |u| u.q.iter().filter(|v| cs - **v < 750).count()) as f64);
        let sq = self.ss.get(&hs);
        set("sym_reuse_s", sq.map_or(0, |u| u.n) as f64);
        set("sym_reuse_5m_s", sq.map_or(0, |u| u.q.iter().skip(u.q.len().saturating_sub(50)).filter(|v| cs - **v < 750).count()) as f64);
        set("sym_reuse_1h_s", sq.map_or(0, |u| u.q.iter().skip(u.q.len().saturating_sub(200)).filter(|v| cs - **v < 9000).count()) as f64);
        // ---- derived (feats_honest: float32 arithmetic on the float32 F columns)
        let g = |xx: &[f64; NF], k: &str| xx[fi(k)] as f32;
        let xx = x;
        let e_heat = (g(&xx, "mk_hit1_5m") - g(&xx, "mk_hit1_2h")) as f64;
        let e_h30 = (g(&xx, "mk_hit1_30m") - g(&xx, "mk_hit1_2h")) as f64;
        let e_logn5 = (g(&xx, "mk_n_5m").ln_1p() - (g(&xx, "mk_n_2h") / 24.0f32).ln_1p()) as f64;
        let e_crmk = (g(&xx, "cr_mean_out") - g(&xx, "mk_sol_2h") / (g(&xx, "mk_n_2h") + 1.0f32)) as f64;
        let e_devhit = (g(&xx, "dev_sol") * g(&xx, "cr_hit1")) as f64;
        let idle = xx[fi("cr_idle_slots_s")];
        let mut set2 = |k: &str, v: f64| x[fi(k)] = v;
        set2("e_heat_trend", e_heat); set2("e_heat30_2h", e_h30); set2("e_logn5", e_logn5); set2("e_cr_vs_mk", e_crmk); set2("e_dev_x_hit", e_devhit);
        set2("e_idle_log_s", (if idle < 0.0 { 0.0 } else { idle }).ln_1p());
        let ccul = own.cul.map_or(nan, |v| (v as f32) as f64);
        let ccup = own.cup.map_or(nan, |v| (v as f32) as f64);
        set2("c_cul", ccul / 1e3);
        set2("c_cup", ccup);
        set2("e_fee_per_cul", (cfee as f64 as f32) as f64 / (ccul / 1e3 + 1.0));
        // ---- ix_* (launches.jsonl ixn: the first 12 "Instruction:" log names)
        let ix = ix_feats(&own.ixn);
        for (k, v) in IX_NAMES.iter().zip(ix.iter()) { set2(k, *v); }
        // ---- signer (CreateEvent user) history
        let p = self.pl.get(&user);
        set2("py_n_seen", p.map_or(0, |p| p.n) as f64);
        set2("py_idle", match p { Some(p) if p.n > 0 => (cs - p.last_cs) as f64, _ => 1e6 });
        set2("py_ncre", p.map_or(0, |p| p.cres.len()) as f64);
        let r = p.map(|p| p.pres.as_slice()).unwrap_or(&[]);
        set2("py_n_res", r.len() as f64);
        if !r.is_empty() {
            set2("py_mean_out", np_mean(r));
            set2("py_hit1", r.iter().filter(|v| **v >= 1.0).count() as f64 / r.len() as f64);
            set2("py_max_out", r.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
        }
        set2("py_ne_cre", (user != creator) as u8 as f64);
        // ---- wt_* (the signer's own rows of earlier slots)
        let w = self.wt.get(&user);
        match w {
            Some(w) if w.n > 0 => {
                set2("wt_n", w.n as f64); set2("wt_buys", w.b as f64); set2("wt_sells", w.s as f64);
                set2("wt_age", (cs - w.first) as f64); set2("wt_idle", (cs - w.last) as f64);
            }
            _ => { set2("wt_n", 0.0); set2("wt_buys", 0.0); set2("wt_sells", 0.0); }
        }
        // ---- crb_* (the signer's previous launch's creator bundle)
        if let Some(p) = p.filter(|p| p.n > 0) {
            let b = self.cur_bund(p);
            set2("crb_prev_n", b.n); set2("crb_prev_sol", b.sol); set2("crb_prev_wn", b.wn); set2("crb_prev_max", b.max);
            let fl: Vec<bool> = p.flags.iter().map(|f| self.flag_now(f)).collect();
            set2("crb_frac", fl.iter().filter(|v| **v).count() as f64 / fl.len() as f64);
            let mut rep = Vec::new();
            let mut hr = Vec::new();
            for w in &b.ub {
                if let Some(e) = self.bw.get(w) { if e.n >= 2 { rep.push(e.out / e.n as f64); hr.push(e.hit as f64 / e.n as f64); } }
            }
            set2("crb_w_known", rep.len() as f64);
            if !rep.is_empty() {
                set2("crb_w_rep_mean", np_mean(&rep)); set2("crb_w_rep_max", rep.iter().cloned().fold(f64::NEG_INFINITY, f64::max)); set2("crb_w_hit_mean", np_mean(&hr));
            }
        }
        // the model reads float32
        for v in x.iter_mut() { *v = f32r(*v); }
        x
    }
    /// Python's bisect.bisect_left(mk_cs, x, 0, len) over the study's whole (never pruned) list, emulated: pruned entries
    /// (older than every window) compare below x. Returns the index into `mk` (0 if it lands in the pruned part).
    fn bisect_left(&self, x: i64) -> usize {
        let off = self.mk_off;
        let (mut lo, mut hi) = (0u64, off + self.mk.len() as u64);
        while lo < hi {
            let mid = (lo + hi) / 2;
            let v = if mid < off { i64::MIN } else { self.mk[(mid - off) as usize].0 as i64 };
            if v < x { lo = mid + 1; } else { hi = mid; }
        }
        lo.saturating_sub(off) as usize
    }
    /// the user's last launch bundle: from its live rows while it is still tracked, else the record
    fn cur_bund(&self, p: &User) -> Bund {
        if let Some(l) = self.launches.get(&p.last_id) {
            if !l.res_f { if let Ok(b) = build(&l.rows, l.cs, l.ci, l.creator, l.region) { return bund_of(&b, l.ci); } }
        }
        p.last_b.clone().unwrap_or_default()
    }
    fn flag_now(&self, f: &(u64, bool)) -> bool {
        if let Some(l) = self.launches.get(&f.0) {
            if !l.res_f { if let Ok(b) = build(&l.rows, l.cs, l.ci, l.creator, l.region) { return bund_of(&b, l.ci).n > 0.0; } }
        }
        f.1
    }
    pub fn summary(&self) -> serde_json::Value {
        serde_json::json!({ "creators": self.cr.len(), "early_wallets": self.wal.len(), "users": self.pl.len(), "bundle_wallets": self.bw.len(), "wt_wallets": self.wt.len(),
            "uris": self.us.len(), "syms": self.ss.len(), "pending": self.launches.len(), "cur_slot": self.cur, "mk_window": self.mk.len(), "stats": self.stats })
    }
}

// ==================================================================================================================
// ix_* (feats_honest)
// ==================================================================================================================
pub const IX_NAMES: [&str; 10] = ["ix_n", "ix_first", "ix_buy", "ix_extend", "ix_split", "ix_feeshare", "ix_migcre", "ix_getfees", "ix_xfer", "ix_setauth"];
const IX_BUYS: [&str; 8] = ["Buy", "BuyV2", "BuyV3", "BuyExactSolIn", "BuyExactQuoteInV2", "BuyExactQuoteInV3", "Trade", "BuyPumpQuote"];
const IX_FLAGS: [&str; 7] = ["ExtendAccount", "SplitSupply", "CreateFeeSharingConfig", "MigrateBondingCurveCreator", "GetFeesWithQuoteMint", "TransferChecked", "SetAuthority"];
pub fn ix_feats(x: &[String]) -> [f64; 10] {
    let first = |s: &str| -> f64 { match s { "CreateV2" => 0.0, "Create" => 1.0, "CreateCoinAndBuyBondingCurveV3" => 2.0, "CreateCoinAndBuyJupiterBondingCurve" => 3.0,
        "Route" | "RouteV2" => 4.0, "SwapV2" | "Swap" | "Swap2" => 5.0, "GetAccountDataSize" => 6.0, _ => 7.0 } };
    let has = |n: &str| x.iter().any(|y| y == n);
    let mut o = [0.0; 10];
    o[0] = x.len() as f64;
    o[1] = x.first().map_or(8.0, |s| first(s));
    o[2] = IX_BUYS.iter().position(|b| has(b)).map_or(0.0, |k| (k + 1) as f64);
    for (k, f) in IX_FLAGS.iter().enumerate() { o[3 + k] = has(f) as u8 as f64; }
    o
}

// ==================================================================================================================
// the model (LightGBM text, regression, 122 inputs; sha256-checked) — the evaluator of src/fpnb.rs
// ==================================================================================================================
pub struct KModel { pub m: crate::fpnb::Model, pub sha256: String }
impl KModel {
    pub fn load(path: &str) -> Result<KModel, String> {
        use sha2::Digest;
        let txt = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        let sha = sha2::Sha256::digest(txt.as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>();
        if sha != MODEL_SHA256 { return Err(format!("{path}: sha256 {sha} is not the frozen KESTREL-Lite model {MODEL_SHA256}")); }
        let m = crate::fpnb::Model::parse_with(&txt, NF, "objective=regression")?;
        if m.trees.len() != 300 { return Err(format!("{path}: {} trees, the frozen model has 300", m.trees.len())); }
        Ok(KModel { m, sha256: sha })
    }
    /// the prediction (mSOL): sum of the trees on the float32 inputs
    pub fn score(&self, x: &[f64; NF]) -> f64 { self.m.raw(x) }
}

// ==================================================================================================================
// snapshot (warm start): one file, little-endian, versioned
// ==================================================================================================================
pub const SNAP_MAGIC: &[u8; 8] = b"KSTRL001";
pub struct Wr { pub b: Vec<u8> }
impl Wr {
    fn u8(&mut self, v: u8) { self.b.push(v); }
    fn u32(&mut self, v: u32) { self.b.extend(v.to_le_bytes()); }
    fn u64(&mut self, v: u64) { self.b.extend(v.to_le_bytes()); }
    fn i64(&mut self, v: i64) { self.b.extend(v.to_le_bytes()); }
    fn f64(&mut self, v: f64) { self.b.extend(v.to_bits().to_le_bytes()); }
    fn len(&mut self, n: usize) { self.u64(n as u64); }
}
pub struct Rd<'a> { b: &'a [u8], p: usize }
impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> { let s = self.b.get(self.p..self.p + n).ok_or("snapshot truncated")?; self.p += n; Ok(s) }
    fn u8(&mut self) -> Result<u8, String> { Ok(self.take(1)?[0]) }
    fn u32(&mut self) -> Result<u32, String> { Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap())) }
    fn u64(&mut self) -> Result<u64, String> { Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap())) }
    fn i64(&mut self) -> Result<i64, String> { Ok(i64::from_le_bytes(self.take(8)?.try_into().unwrap())) }
    fn f64(&mut self) -> Result<f64, String> { Ok(f64::from_bits(self.u64()?)) }
    fn len(&mut self) -> Result<usize, String> { let n = self.u64()? as usize; if n > self.b.len() { return Err("snapshot: bad length".into()); } Ok(n) }
}

impl KState {
    pub fn save(&self, meta: &serde_json::Value) -> Vec<u8> {
        let mut w = Wr { b: Vec::with_capacity(256 << 20) };
        w.b.extend(SNAP_MAGIC);
        let m = meta.to_string();
        w.len(m.len()); w.b.extend(m.as_bytes());
        w.u64(self.cur); w.u64(self.next_id);
        // creators
        w.len(self.cr.len());
        for (k, c) in &self.cr {
            w.i64(*k);
            w.len(c.hist.len());
            for h in &c.hist { w.u64(h.cs); w.f64(h.out3); w.u32(h.n3); w.f64(h.maxpx); w.i64(h.fo); }
            match c.last { Some((a, b, cc, d, e)) => { w.u8(1); w.u64(a); w.u32(b); w.u32(cc); w.f64(d); w.f64(e); } None => w.u8(0) }
            w.len(c.ew.len());
            for (x, n) in &c.ew { w.i64(*x); w.u32(*n); }
            w.u64(c.ca_n); w.len(c.ca.len()); for v in &c.ca { w.u64(*v); }
        }
        w.len(self.wal.len());
        for (k, v) in &self.wal { w.i64(*k); w.u32(v.n); w.u32(v.hit); w.f64(v.sol); }
        for m in [&self.sym_res, &self.uri_res] {
            w.len(m.len());
            for (k, q) in m { w.i64(*k); w.len(q.len()); for (a, b) in q { w.u64(*a); w.f64(*b); } }
        }
        w.len(self.mk.len()); for (a, b, c, d, e) in &self.mk { w.u64(*a); w.f64(*b); w.f64(*c); w.f64(*d); w.f64(*e); }
        w.f64(self.mk_before.0); w.f64(self.mk_before.1); w.u64(self.mk_off);
        w.len(self.slot_creates.len()); for (a, b) in &self.slot_creates { w.u64(*a); w.u32(*b); }
        for m in [&self.us, &self.ss] {
            w.len(m.len());
            for (k, r) in m { w.i64(*k); w.u64(r.n); w.len(r.q.len()); for v in &r.q { w.u64(*v); } }
        }
        w.len(self.pl.len());
        for (k, p) in &self.pl {
            w.i64(*k); w.u64(p.n); w.u64(p.last_cs); w.u64(p.last_id);
            match &p.last_b { Some(b) => { w.u8(1); put_bund(&mut w, b); } None => w.u8(0) }
            w.len(p.flags.len()); for (a, b) in &p.flags { w.u64(*a); w.u8(*b as u8); }
            w.len(p.cres.len()); for c in &p.cres { w.i64(*c); }
            w.len(p.pres.len()); for v in &p.pres { w.f64(*v); }
        }
        w.len(self.bw.len()); for (k, v) in &self.bw { w.i64(*k); w.u32(v.n); w.u32(v.hit); w.f64(v.out); }
        w.len(self.wt.len()); for (k, v) in &self.wt { w.i64(*k); w.u32(v.n); w.u32(v.b); w.u32(v.s); w.u64(v.first); w.u64(v.last); }
        // pending launches (rows complete in the builder)
        w.len(self.launches.len());
        for l in self.launches.values() {
            w.u64(l.id); w.i64(l.creator); w.i64(l.user); w.i64(l.sym); w.i64(l.uri); w.u64(l.cs); w.u32(l.ci); w.u64(l.ks); w.u64(l.kf); w.u8(l.region as u8);
            w.u8(l.res_s as u8); w.u8(l.res_f as u8);
            w.len(l.rows.len());
            for r in &l.rows { w.u64(r.s); w.u32(r.i); w.i64(r.uid); w.u8(r.buy as u8); w.f64(r.tok); w.f64(r.cp); }
        }
        let heap = |w: &mut Wr, h: &BinaryHeap<Reverse<(u64, u64, u64)>>| { w.len(h.len()); for Reverse((a, b, c)) in h.iter() { w.u64(*a); w.u64(*b); w.u64(*c); } };
        heap(&mut w, &self.pend_s); heap(&mut w, &self.pend_f);
        w.len(self.reg_buf.len()); for (a, b, c, d) in &self.reg_buf { w.u64(*a); w.u32(*b); w.u64(*c); w.u64(*d); }
        let nb: usize = self.row_buf.values().map(|v| v.len()).sum();
        w.len(nb); for (s, v) in &self.row_buf { for (u, b) in v { w.u64(*s); w.i64(*u); w.u8(*b as u8); } }
        w.b.extend(b"KSTRLEND");
        w.b
    }
    pub fn load(b: &[u8]) -> Result<(KState, serde_json::Value), String> {
        if b.len() < 16 || &b[..8] != SNAP_MAGIC { return Err("not a KESTREL snapshot (magic)".into()); }
        if &b[b.len() - 8..] != b"KSTRLEND" { return Err("snapshot truncated (no end mark)".into()); }
        let mut r = Rd { b, p: 8 };
        let n = r.len()?;
        let meta: serde_json::Value = serde_json::from_slice(r.take(n)?).map_err(|e| format!("snapshot meta: {e}"))?;
        let mut s = KState::new();
        s.cur = r.u64()?; s.next_id = r.u64()?;
        let n = r.len()?;
        s.cr.reserve(n);
        for _ in 0..n {
            let k = r.i64()?;
            let mut c = Cre::default();
            let nh = r.len()?;
            c.hist.reserve(nh);
            for _ in 0..nh { c.hist.push(Hist { cs: r.u64()?, out3: r.f64()?, n3: r.u32()?, maxpx: r.f64()?, fo: r.i64()? }); }
            if r.u8()? == 1 { c.last = Some((r.u64()?, r.u32()?, r.u32()?, r.f64()?, r.f64()?)); }
            let ne = r.len()?;
            c.ew.reserve(ne);
            for _ in 0..ne { c.ew.push((r.i64()?, r.u32()?)); }
            if c.ew.len() >= 24 { c.ew_ix = Some(c.ew.iter().enumerate().map(|(k, e)| (e.0, k as u32)).collect()); }
            c.ca_n = r.u64()?;
            let na = r.len()?; for _ in 0..na { c.ca.push_back(r.u64()?); }
            s.cr.insert(k, c);
        }
        let n = r.len()?; s.wal.reserve(n);
        for _ in 0..n { let k = r.i64()?; s.wal.insert(k, Wal { n: r.u32()?, hit: r.u32()?, sol: r.f64()? }); }
        for which in 0..2 {
            let n = r.len()?;
            let mut m: FxHashMap<i64, VecDeque<(u64, f64)>> = FxHashMap::default();
            m.reserve(n);
            for _ in 0..n { let k = r.i64()?; let nq = r.len()?; let mut q = VecDeque::with_capacity(nq); for _ in 0..nq { q.push_back((r.u64()?, r.f64()?)); } m.insert(k, q); }
            if which == 0 { s.sym_res = m; } else { s.uri_res = m; }
        }
        let n = r.len()?; for _ in 0..n { s.mk.push_back((r.u64()?, r.f64()?, r.f64()?, r.f64()?, r.f64()?)); }
        s.mk_before = (r.f64()?, r.f64()?); s.mk_off = r.u64()?;
        let n = r.len()?; for _ in 0..n { s.slot_creates.push_back((r.u64()?, r.u32()?)); }
        for which in 0..2 {
            let n = r.len()?;
            let mut m: FxHashMap<i64, Recent> = FxHashMap::default();
            m.reserve(n);
            for _ in 0..n { let k = r.i64()?; let nn = r.u64()?; let nq = r.len()?; let mut q = VecDeque::with_capacity(nq); for _ in 0..nq { q.push_back(r.u64()?); } m.insert(k, Recent { n: nn, q }); }
            if which == 0 { s.us = m; } else { s.ss = m; }
        }
        let n = r.len()?; s.pl.reserve(n);
        for _ in 0..n {
            let k = r.i64()?;
            let mut p = User { n: r.u64()?, last_cs: r.u64()?, last_id: r.u64()?, ..Default::default() };
            if r.u8()? == 1 { p.last_b = Some(get_bund(&mut r)?); }
            let nf = r.len()?; for _ in 0..nf { p.flags.push_back((r.u64()?, r.u8()? == 1)); }
            let nc = r.len()?; for _ in 0..nc { p.cres.push(r.i64()?); }
            let np = r.len()?; p.pres.reserve(np); for _ in 0..np { p.pres.push(r.f64()?); }
            s.pl.insert(k, p);
        }
        let n = r.len()?; s.bw.reserve(n);
        for _ in 0..n { let k = r.i64()?; s.bw.insert(k, Bw { n: r.u32()?, hit: r.u32()?, out: r.f64()? }); }
        let n = r.len()?; s.wt.reserve(n);
        for _ in 0..n { let k = r.i64()?; s.wt.insert(k, Wt { n: r.u32()?, b: r.u32()?, s: r.u32()?, first: r.u64()?, last: r.u64()? }); }
        let n = r.len()?;
        for _ in 0..n {
            let mut l = LRec { id: r.u64()?, creator: r.i64()?, user: r.i64()?, sym: r.i64()?, uri: r.i64()?, cs: r.u64()?, ci: r.u32()?, ks: r.u64()?, kf: r.u64()?, region: r.u8()? == 1, ..Default::default() };
            l.res_s = r.u8()? == 1; l.res_f = r.u8()? == 1;
            let nr = r.len()?;
            l.rows.reserve(nr);
            for _ in 0..nr { l.rows.push(Row { s: r.u64()?, i: r.u32()?, uid: r.i64()?, buy: r.u8()? == 1, tok: r.f64()?, cp: r.f64()? }); }
            s.launches.insert(l.id, l);
        }
        for which in 0..2 {
            let n = r.len()?;
            let mut h = BinaryHeap::with_capacity(n);
            for _ in 0..n { h.push(Reverse((r.u64()?, r.u64()?, r.u64()?))); }
            if which == 0 { s.pend_s = h; } else { s.pend_f = h; }
        }
        let n = r.len()?; for _ in 0..n { s.reg_buf.push((r.u64()?, r.u32()?, r.u64()?, r.u64()?)); }
        let n = r.len()?; for _ in 0..n { let sl = r.u64()?; let u = r.i64()?; let b = r.u8()? == 1; s.row_buf.entry(sl).or_default().push((u, b)); }
        if r.p + 8 != b.len() { return Err(format!("snapshot: {} trailing bytes", b.len() - r.p - 8)); }
        Ok((s, meta))
    }
}
fn put_bund(w: &mut Wr, b: &Bund) { w.f64(b.n); w.f64(b.sol); w.f64(b.wn); w.f64(b.max); w.len(b.ub.len()); for u in &b.ub { w.i64(*u); } }
fn get_bund(r: &mut Rd) -> Result<Bund, String> {
    let mut b = Bund { n: r.f64()?, sol: r.f64()?, wn: r.f64()?, max: r.f64()?, ub: Vec::new() };
    let n = r.len()?; for _ in 0..n { b.ub.push(r.i64()?); }
    Ok(b)
}
