//! dip52 S-ARM: the standalone parity / unit-test binary of `snipe_engine/ps52_sarm.rs` (that module is NOT part of the engine
//! build yet: no existing engine file names it). Sends nothing, reads only the files given.
//!   sarm_parity parity <rows.bin>      model inference vs sklearn on recorded scored rows (ops/strategies/sarm52/make_testdata.py)
//!   sarm_parity feats <fixture.bin>    the Rust features / ledger priors / decisions vs the Python kernels on recorded tapes
//!   sarm_parity info                   the embedded model
//! tests: `cargo test --release --bin sarm_parity` (testdata/sarm52/*).
#![allow(dead_code)]
#[path = "snipe_engine/ps52_sarm.rs"]
pub mod ps52_sarm;
#[cfg(test)]
#[path = "snipe_engine/dip52_sarm_tests.rs"]
mod dip52_sarm_tests;

use ps52_sarm::{Book, DumpEvent, Env, Ledger, Model, Prior, STrade, NF, NSLOT};
use rustc_hash::FxHashSet;
use std::cell::Cell;
use std::time::Instant;

// ---------------------------------------------------------------------------------------------------------------- files

struct Cur<'a> { b: &'a [u8], o: usize }
impl<'a> Cur<'a> {
    fn take(&mut self, n: usize) -> &'a [u8] { let s = &self.b[self.o..self.o + n]; self.o += n; s }
    fn u8(&mut self) -> u8 { self.take(1)[0] }
    fn u32(&mut self) -> u32 { u32::from_le_bytes(self.take(4).try_into().unwrap()) }
    fn i32(&mut self) -> i32 { i32::from_le_bytes(self.take(4).try_into().unwrap()) }
    fn i64(&mut self) -> i64 { i64::from_le_bytes(self.take(8).try_into().unwrap()) }
    fn f64(&mut self) -> f64 { f64::from_le_bytes(self.take(8).try_into().unwrap()) }
    fn f32(&mut self) -> f32 { f32::from_le_bytes(self.take(4).try_into().unwrap()) }
}

/// a file's bytes; a zstd frame is unpacked
pub fn read_file(path: &str) -> Result<Vec<u8>, String> {
    let b = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    if b.len() >= 4 && b[..4] == [0x28, 0xB5, 0x2F, 0xFD] { return zstd::stream::decode_all(&b[..]).map_err(|e| format!("{path}: zstd: {e}")); }
    Ok(b)
}

/// recorded scored rows: "SARMROW1", u32 n, then n x (40 f32 inputs), n x f64 sklearn score, n x u8 gate
pub struct Rows { pub x: Vec<[f32; NF]>, pub pred: Vec<f64>, pub gate: Vec<bool> }
pub fn read_rows(b: &[u8]) -> Result<Rows, String> {
    if b.len() < 12 || &b[..8] != b"SARMROW1" { return Err("not a SARMROW1 file".into()); }
    let mut c = Cur { b, o: 8 };
    let n = c.u32() as usize;
    if b.len() != 12 + n * (NF * 4 + 9) { return Err("rows file size".into()); }
    let mut x = Vec::with_capacity(n);
    for _ in 0..n { let mut r = [0f32; NF]; for v in r.iter_mut() { *v = c.f32(); } x.push(r); }
    let pred = (0..n).map(|_| c.f64()).collect();
    let gate = (0..n).map(|_| c.u8() != 0).collect();
    Ok(Rows { x, pred, gate })
}

pub struct FxQ { pub s0: i64, pub u: i64, pub bal: f64, pub nh: i64, pub unix: f64, pub gate: bool, pub pred: f64, pub fq: [f64; NSLOT], pub x: [f32; NF] }
pub struct FxMint { pub m: i64, pub first_slot: i64, pub creator: i64, pub mayhem: u8, pub rows: Vec<STrade<i64>>, pub ff: Vec<i64>, pub evs: Vec<(u32, f64, f64)>, pub qs: Vec<FxQ> }
/// the recorded tapes of sarm_re.py ("SARMFIX2"): per mint its trades, failed fleet tries, the new dump events' outcomes, the scored
/// queries with the Python features; then the wallet lists and the three ledgers' events of every key the queries read
pub struct Fixture { pub mints: Vec<FxMint>, pub bot: FxHashSet<i64>, pub fleet: FxHashSet<i64>, pub mega: FxHashSet<i64>, pub sel: Ledger<i64>, pub tok: Ledger<i64>, pub cre: Ledger<i64> }

pub fn read_fixture(b: &[u8]) -> Result<Fixture, String> {
    if b.len() < 12 || &b[..8] != b"SARMFIX2" { return Err("not a SARMFIX2 file".into()); }
    let mut c = Cur { b, o: 8 };
    let nm = c.u32() as usize;
    let mut mints = Vec::with_capacity(nm);
    for _ in 0..nm {
        let (m, first_slot, creator, mayhem, nr) = (c.u32() as i64, c.i64(), c.i64(), c.u8(), c.u32() as usize);
        let mut rows = Vec::with_capacity(nr);
        for _ in 0..nr {
            let (slot, tau, user, buy, sol, tok, vtok, _i) = (c.i64(), c.f64(), c.i64(), c.u8() != 0, c.f64(), c.f64(), c.f64(), c.i32());
            rows.push(STrade { slot, tau, user, buy, sol, tok, vtok });
        }
        let nf = c.u32() as usize;
        let ff = (0..nf).map(|_| c.i64()).collect();
        let ne = c.u32() as usize;
        let evs = (0..ne).map(|_| (c.u32(), c.f64(), c.f64())).collect();
        let nq = c.u32() as usize;
        let mut qs = Vec::with_capacity(nq);
        for _ in 0..nq {
            let (s0, u, bal, nh, unix, gate, pred) = (c.i64(), c.i64(), c.f64(), c.i64(), c.f64(), c.u8() != 0, c.f64());
            let mut fq = [0f64; NSLOT]; for v in fq.iter_mut() { *v = c.f64(); }
            let mut x = [0f32; NF]; for v in x.iter_mut() { *v = c.f32(); }
            qs.push(FxQ { s0, u, bal, nh, unix, gate, pred, fq, x });
        }
        mints.push(FxMint { m, first_slot, creator, mayhem, rows, ff, evs, qs });
    }
    let set = |c: &mut Cur| -> FxHashSet<i64> { let n = c.u32() as usize; (0..n).map(|_| c.i64()).collect() };
    let (bot, fleet, mega) = (set(&mut c), set(&mut c), set(&mut c));
    let led = |c: &mut Cur| -> Ledger<i64> {
        let mut l = Ledger::default();
        let nk = c.u32() as usize;
        for _ in 0..nk {
            let (key, n) = (c.i64(), c.u32() as usize);
            let mut v: Vec<(i64, f64, f64)> = (0..n).map(|_| (c.i64(), c.f64(), c.f64())).collect();
            v.sort_by_key(|e| e.0);
            for (s, y, f) in v { l.add(key, s, y, f); }
        }
        l
    };
    let (sel, tok, cre) = (led(&mut c), led(&mut c), led(&mut c));
    if c.o != b.len() { return Err(format!("fixture: {} of {} bytes read", c.o, b.len())); }
    Ok(Fixture { mints, bot, fleet, mega, sel, tok, cre })
}

// ---------------------------------------------------------------------------------------------------------------- parity

#[derive(Debug, Default)]
pub struct ParityRep { pub rows: usize, pub max_abs: f64, pub exact: usize, pub agree30: usize, pub agree20: usize, pub armed_py: usize, pub armed_rs: usize, pub ns_per_row: f64 }
pub fn run_parity(m: &Model, r: &Rows) -> ParityRep {
    let mut p = ParityRep { rows: r.x.len(), ..Default::default() };
    let t0 = Instant::now();
    let sc: Vec<f64> = r.x.iter().map(|x| m.score(x)).collect();
    p.ns_per_row = t0.elapsed().as_nanos() as f64 / r.x.len().max(1) as f64;
    for (k, s) in sc.iter().enumerate() {
        let d = (s - r.pred[k]).abs();
        if d > p.max_abs { p.max_abs = d; }
        if d == 0.0 { p.exact += 1; }
        let (a, b) = (r.gate[k] && *s >= 30.0, r.gate[k] && r.pred[k] >= 30.0);
        if a == b { p.agree30 += 1; }
        if (r.gate[k] && *s >= 20.0) == (r.gate[k] && r.pred[k] >= 20.0) { p.agree20 += 1; }
        p.armed_py += b as usize; p.armed_rs += a as usize;
    }
    p
}

struct FixEnv<'a> { fx: &'a Fixture, m: &'a FxMint, unix: Cell<f64>, no_ledger: bool }
impl Env<i64> for FixEnv<'_> {
    fn is_bot(&self, w: &i64) -> bool { self.fx.bot.contains(w) }
    fn is_fleet(&self, w: &i64) -> bool { self.fx.fleet.contains(w) }
    fn fleet_fails(&self, lo: i64, hi: i64) -> u32 { (self.m.ff.partition_point(|&s| s <= hi) - self.m.ff.partition_point(|&s| s < lo)) as u32 }
    fn prior_seller(&self, w: &i64, slot: i64) -> Prior { if self.no_ledger { Prior::NONE } else { self.fx.sel.prior(w, slot) } }
    fn prior_token(&self, slot: i64) -> Prior { if self.no_ledger { Prior::NONE } else { self.fx.tok.prior(&self.m.m, slot) } }
    fn prior_creator(&self, slot: i64) -> Prior { if self.no_ledger || self.m.creator < 0 { Prior::NONE } else { self.fx.cre.prior(&self.m.creator, slot) } }
    fn hour_pkt(&self, _slot: i64) -> f32 { ps52_sarm::hour_pkt(self.unix.get()) }
}

#[derive(Debug)]
pub struct FeatRep {
    pub mints: usize, pub mayhem_mints: usize, pub rows: usize, pub queries: usize, pub no_cand: usize, pub top_diff: usize, pub bal_diff: usize, pub nh_diff: usize,
    pub slot_max: [f64; NSLOT], pub slot_nan: [usize; NSLOT], pub x_max: [f64; NF], pub x_nan: [usize; NF], pub x_neq: [usize; NF],
    pub score_max: f64, pub agree30: usize, pub gate_diff: usize, pub armed_py: usize, pub armed_rs: usize,
    pub evs: usize, pub ev_missing: usize, pub ev_y_max: f64, pub ev_fol_max: f64, pub ns_per_decide: f64, pub max_ring: usize, pub max_wallets: usize,
}

/// replay every recorded tape through `Book`, and at every recorded query (a candidate token-slot of the shadow) compare the
/// candidate, the 31 tape features, the 40 model inputs (ledger priors from the fixture's events, the hour), the score and the
/// th30 decision with the Python values; the new dump events' outcomes with the Python outcomes
pub fn run_feats(fx: &Fixture, model: &Model) -> FeatRep {
    let mut r = FeatRep { mints: fx.mints.len(), mayhem_mints: 0, rows: 0, queries: 0, no_cand: 0, top_diff: 0, bal_diff: 0, nh_diff: 0, slot_max: [0.0; NSLOT], slot_nan: [0; NSLOT],
        x_max: [0.0; NF], x_nan: [0; NF], x_neq: [0; NF], score_max: 0.0, agree30: 0, gate_diff: 0, armed_py: 0, armed_rs: 0, evs: 0, ev_missing: 0, ev_y_max: 0.0, ev_fol_max: 0.0,
        ns_per_decide: 0.0, max_ring: 0, max_wallets: 0 };
    let mut ns = 0u128;
    for m in &fx.mints {
        if m.mayhem == 1 { r.mayhem_mints += 1; }
        r.rows += m.rows.len();
        let env = FixEnv { fx, m, unix: Cell::new(0.0), no_ledger: false };
        let mut book: Book<i64> = Book::new((m.creator >= 0).then_some(m.creator));
        let mut evs: Vec<DumpEvent<i64>> = Vec::new();
        let mut qi = 0usize;
        let mut check = |book: &Book<i64>, q: &FxQ, r: &mut FeatRep| {
            r.queries += 1;
            env.unix.set(q.unix);
            let t0 = Instant::now();
            let v = ps52_sarm::decide(book, q.s0, model, ps52_sarm::THETA, |w| fx.mega.contains(w), &env);
            ns += t0.elapsed().as_nanos();
            let py_arm = q.gate && q.pred >= 30.0;
            r.armed_py += py_arm as usize;
            let Some(v) = v else { r.no_cand += 1; if !py_arm { r.agree30 += 1; } return };
            if v.cand.top != q.u { r.top_diff += 1; }
            if v.cand.bal != q.bal { r.bal_diff += 1; }
            if v.cand.n_holders as i64 != q.nh { r.nh_diff += 1; }
            // the features of the PYTHON holder (a different top holder is already counted): the feature code itself is what is compared
            let sf = book.slot_feats(q.s0, &q.u, &env);
            for k in 0..NSLOT {
                if sf[k].is_nan() != q.fq[k].is_nan() { r.slot_nan[k] += 1; } else if !sf[k].is_nan() { let d = (sf[k] - q.fq[k]).abs(); if d > r.slot_max[k] { r.slot_max[k] = d; } }
            }
            let x = ps52_sarm::assemble(&sf, &q.u, q.s0, &env);
            for k in 0..NF {
                if x[k].is_nan() != q.x[k].is_nan() { r.x_nan[k] += 1; } else if !x[k].is_nan() {
                    let d = (x[k] as f64 - q.x[k] as f64).abs();
                    if d > r.x_max[k] { r.x_max[k] = d; }
                    if x[k] != q.x[k] { r.x_neq[k] += 1; }
                }
            }
            let d = (v.score - q.pred).abs();
            if d > r.score_max { r.score_max = d; }
            if v.gate != q.gate { r.gate_diff += 1; }
            if v.arm == py_arm { r.agree30 += 1; }
            r.armed_rs += v.arm as usize;
        };
        for t in &m.rows {
            while qi < m.qs.len() && m.qs[qi].s0 <= t.slot { check(&book, &m.qs[qi], &mut r); qi += 1; }
            book.push(t, &mut evs);
            if book.ring_len() > r.max_ring { r.max_ring = book.ring_len(); }
        }
        while qi < m.qs.len() { check(&book, &m.qs[qi], &mut r); qi += 1; }
        if book.wallets() > r.max_wallets { r.max_wallets = book.wallets(); }
        book.flush_events(&mut evs);
        for &(row, y, fol) in &m.evs {
            r.evs += 1;
            match evs.iter().find(|e| e.row == row as u64) {
                None => r.ev_missing += 1,
                Some(e) => { r.ev_y_max = r.ev_y_max.max((e.y - y).abs()); r.ev_fol_max = r.ev_fol_max.max((e.fol - fol).abs()); }
            }
        }
    }
    r.ns_per_decide = ns as f64 / r.queries.max(1) as f64;
    r
}

pub fn print_feats(r: &FeatRep) {
    println!("fixture: {} mints ({} Mayhem), {} tape rows, {} queries; largest 100-slot ring {} rows, most wallets on a token {}", r.mints, r.mayhem_mints, r.rows, r.queries, r.max_ring, r.max_wallets);
    println!("candidate: not a candidate in Rust {} | top holder differs {} | balance differs {} | holders >= 3% count differs {}", r.no_cand, r.top_diff, r.bal_diff, r.nh_diff);
    println!("tape features (31), max |Rust - Python| (float64) and NaN mismatches:");
    for k in 0..NSLOT { println!("  {:<18} {:>12.3e}   nan-mismatch {}", ps52_sarm::SLOT_NAMES[k], r.slot_max[k], r.slot_nan[k]); }
    println!("model inputs (40, float32), max |Rust - Python|, rows not bit-equal, NaN mismatches:");
    for k in 0..NF { println!("  {:<18} {:>12.3e}   neq {:>6}   nan-mismatch {}", ps52_sarm::FEATURES[k], r.x_max[k], r.x_neq[k], r.x_nan[k]); }
    println!("score: max |Rust - sklearn| {:.3e} mSOL; gate differs {}; th30 decision agrees {}/{} ({:.4}%); armed Python {} Rust {}", r.score_max, r.gate_diff, r.agree30, r.queries,
        100.0 * r.agree30 as f64 / r.queries.max(1) as f64, r.armed_py, r.armed_rs);
    println!("ledger events (new rows): {} checked, {} not produced, max |y diff| {:.3e} mSOL, max |follow-up diff| {:.3e} SOL", r.evs, r.ev_missing, r.ev_y_max, r.ev_fol_max);
    println!("time: {:.0} ns per decide() (candidate + features + priors + score)", r.ns_per_decide);
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let model = Model::embedded();
    match a.get(1).map(|s| s.as_str()) {
        Some("info") => println!("S-ARM model A2_s2: {} trees, {} nodes, {} inputs, baseline {}, export sha256 {}", model.n_trees(), model.n_nodes(), model.n_features, model.baseline, ps52_sarm::MODEL_SHA256),
        Some("parity") if a.len() >= 3 => {
            let rows = read_rows(&read_file(&a[2]).unwrap()).unwrap();
            let p = run_parity(&model, &rows);
            println!("parity: {} rows; max |Rust - sklearn| {:.3e} mSOL; bit-exact {} ({:.4}%); th30 decision agrees {} ({:.4}%); th20 agrees {} ({:.4}%); armed th30 sklearn {} Rust {}; {:.0} ns per score",
                p.rows, p.max_abs, p.exact, 100.0 * p.exact as f64 / p.rows as f64, p.agree30, 100.0 * p.agree30 as f64 / p.rows as f64, p.agree20, 100.0 * p.agree20 as f64 / p.rows as f64,
                p.armed_py, p.armed_rs, p.ns_per_row);
        }
        Some("feats") if a.len() >= 3 => {
            let fx = read_fixture(&read_file(&a[2]).unwrap()).unwrap();
            print_feats(&run_feats(&fx, &model));
        }
        _ => eprintln!("usage: sarm_parity info | parity <rows.bin> | feats <fixture.bin | .binz>"),
    }
}
