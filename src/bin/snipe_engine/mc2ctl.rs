// =====================================================================================================================
// dip78 MC2 ("E5-follow"; owner 13 Dec 2026 ~7:40 PM PKT: "build it production ready, probe, and log mode"; spec
// ~/sniper-handoff/dip78/SPEC_MC2.md + its 12 Dec E5-decode update): THE CONTROL READER of the arm ps78_mc2.rs (pure: parse, keys,
// the mode machine). Every key is a hot key of the ledger control file (--presend-live-ledger-control; re-read every ~10 s on its
// mtime). EVERY "mc2*" KEY ABSENT = dip77 byte for byte (golden). "mc2": "off" with any other mc2 key = the same (nothing is written).
// A bad value: the old value stays + presend_live_ledger_mode {ok: false, key, err, dip78: true} + a "REFUSED" line. An unknown
// "mc2_*" key is refused aloud. A change: one presend_live_ledger_mode {ok: true, dip78: {..new}, was: {dip78: {..old}}} + one line.
//   "mc2": "off" | "log" | "probe" | "live"            absent = off
//        A "probe" / "live" in the file at the run's FIRST read is HELD at log until the key reads something else (write "log",
//        then "probe" / "live"); the same after a budget sent it back. probe / live are refused in a dry run (log).
//   "mc2_sources": [[signer, program] | [signer, program, mint account index], ...]   1..8 rows; default E5Tpm4ad.. / 34YUq3nu.. on
//        F2USdvPt.. (mint = account 6), MCmCLWLu.. on 4LfgsxT5.. (mint = account 8)
//   "mc2_any_signer_on_program": true | false   default true (an unknown signer invoking a source program counts: the program is the
//        identity; its try's block index is known only when it buys, else our tries start in the next slot)
//   "mc2_types": [type bytes]   default [5, 6, 7, 8] (instruction data[1]: E5 05 / 07 / 08, MCmC 06)
//   "mc2_vsol": [31.5, 90] SOL   "mc2_min_age": 8 slots   "mc2_max_age": 3000 slots   "mc2_same_slot_idx": 150
//   "mc2_tail": 2   "mc2_cooldown": 2   "mc2_arm_max": 4 (a window never runs past the last source try + 4; a try seen > 4 slots late
//        opens nothing)   "mc2_gate": "t07" (the only gate in v1: "t07+t05" is refused, t05's f02 is not reproducible)
//   "mc2_size": 0.25 SOL (<= --max-sol)   "mc2_exit": 1 slot   "mc2_tries_jito": 24 (Jito / Agave leader)   "mc2_tries_batched": 8
//        (BAM / Harmonic / Firedancer / unknown leader)   "mc2_tail_rate": 0.5 from window slot "mc2_tail_from": 6
//   "mc2_max_tps": 30 tries/s (MC2's own cap, inside the global one, lowest priority)   "mc2_cu_limit": 95000   "mc2_max_open": 2
//   BUDGETS (each one -> back to LOG by itself, held, with a record): "mc2_max_fills" 150 (run, live), "mc2_loss_cap" 0.15 SOL (run
//        realized, live), "mc2_fee_cap" 0.10 SOL (failed live tries' fees in the last 24 h), "mc2_probe_fee_cap" 0.30 SOL (run, probes)
//   "mc2_probe_rate": 0.10 (share of windows probed: a deterministic hash of mint + first-try slot)
//   "mc2_slot_txs": 1080 (block txs per slot: the log's reference gap = slot_txs / the slot's tries)
//   "mc2_filters_live": [] (names: blocklist, botdepth, holder6, rearm_age, quiet, freshwhale; each listed one then BLOCKS a window's
//        probe / live part; empty = none blocks: every filter is a field only)
// =====================================================================================================================
use super::ps55_mh1::Kv;
use super::ps75_e5f::{known_ix, Src, E5_PROGRAM, E5_SIGNER, MC_PROGRAM, MC_SIGNER};
use super::*;

pub use super::super::lr1ctl::Mode;

pub const NAME: &str = "MC2";
pub const K_MODE: &str = "mc2";
pub const K_SRC: &str = "mc2_sources";
pub const K_ANY: &str = "mc2_any_signer_on_program";
pub const K_TYPES: &str = "mc2_types";
pub const K_VSOL: &str = "mc2_vsol";
pub const K_MINAGE: &str = "mc2_min_age";
pub const K_MAXAGE: &str = "mc2_max_age";
pub const K_SAME: &str = "mc2_same_slot_idx";
pub const K_TAIL: &str = "mc2_tail";
pub const K_COOL: &str = "mc2_cooldown";
pub const K_ARM: &str = "mc2_arm_max";
pub const K_GATE: &str = "mc2_gate";
pub const K_SIZE: &str = "mc2_size";
pub const K_EXIT: &str = "mc2_exit";
pub const K_TJ: &str = "mc2_tries_jito";
pub const K_TB: &str = "mc2_tries_batched";
pub const K_TAILR: &str = "mc2_tail_rate";
pub const K_TAILF: &str = "mc2_tail_from";
pub const K_TPS: &str = "mc2_max_tps";
pub const K_CU: &str = "mc2_cu_limit";
pub const K_OPEN: &str = "mc2_max_open";
pub const K_FILLS: &str = "mc2_max_fills";
pub const K_LOSS: &str = "mc2_loss_cap";
pub const K_FEE: &str = "mc2_fee_cap";
pub const K_PRATE: &str = "mc2_probe_rate";
pub const K_PFEE: &str = "mc2_probe_fee_cap";
pub const K_SLOTTX: &str = "mc2_slot_txs";
pub const K_FILT: &str = "mc2_filters_live";
pub const KEYS: [&str; 28] = [K_MODE, K_SRC, K_ANY, K_TYPES, K_VSOL, K_MINAGE, K_MAXAGE, K_SAME, K_TAIL, K_COOL, K_ARM, K_GATE, K_SIZE, K_EXIT, K_TJ, K_TB, K_TAILR, K_TAILF,
    K_TPS, K_CU, K_OPEN, K_FILLS, K_LOSS, K_FEE, K_PRATE, K_PFEE, K_SLOTTX, K_FILT];
/// the sibling of E5 (the 12 Dec decode: type 07 only, same program, same mint account)
pub const E5_SIBLING: &str = "34YUq3nug5tL9U16uthaZRkEG3oGNj38Z3D6Vw2zmXhh";
/// the filters a window can be blocked by (mc2_filters_live); crowdexit is a landing-time verdict: a field only in v1
pub const FILTERS: [&str; 6] = ["blocklist", "botdepth", "holder6", "rearm_age", "quiet", "freshwhale"];
pub const SRC_MAX: usize = arbx::feeds::E5F_SIGNERS;
pub const SIZE_MAX: u64 = 1_000_000_000;

pub fn default_sources() -> Vec<Src> {
    vec![Src { signer: arbx::tx::pk(E5_SIGNER), program: arbx::tx::pk(E5_PROGRAM), mint_ix: Some(6) },
         Src { signer: arbx::tx::pk(E5_SIBLING), program: arbx::tx::pk(E5_PROGRAM), mint_ix: Some(6) },
         Src { signer: arbx::tx::pk(MC_SIGNER), program: arbx::tx::pk(MC_PROGRAM), mint_ix: Some(8) }]
}

#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    pub src: Vec<Src>, pub any: bool, pub types: Vec<u8>, pub vsol: (u64, u64), pub min_age: u64, pub max_age: u64, pub same_idx: u64, pub tail: u64, pub cool: u64,
    pub arm_max: u64, pub size: u64, pub exit: u64, pub tries_jito: u32, pub tries_batched: u32, pub tail_rate: f64, pub tail_from: u64, pub max_tps: u32, pub cu_limit: u32,
    pub max_open: u64, pub max_fills: u64, pub loss_cap: u64, pub fee_cap: u64, pub probe_rate: f64, pub probe_fee_cap: u64, pub slot_txs: u64, pub filters: Vec<&'static str>,
}
impl Keys {
    pub fn defaults(cap: u64) -> Keys {
        Keys { src: default_sources(), any: true, types: vec![5, 6, 7, 8], vsol: (31_500_000_000, 90_000_000_000), min_age: 8, max_age: 3_000, same_idx: 150, tail: 2, cool: 2,
            arm_max: 4, size: 250_000_000u64.min(cap), exit: 1, tries_jito: 24, tries_batched: 8, tail_rate: 0.5, tail_from: 6, max_tps: 30, cu_limit: 95_000, max_open: 2,
            max_fills: 150, loss_cap: 150_000_000, fee_cap: 100_000_000, probe_rate: 0.10, probe_fee_cap: 300_000_000, slot_txs: 1_080, filters: Vec::new() }
    }
    /// the keys as their control-file values (the ledger-mode records' objects, run_end)
    pub fn json(&self) -> serde_json::Value {
        let sol = |l: u64| l as f64 / 1e9;
        serde_json::json!({K_SRC: self.src.iter().map(|s| serde_json::json!([b58(&s.signer), b58(&s.program), s.mint_ix])).collect::<Vec<_>>(), K_ANY: self.any, K_TYPES: self.types,
            K_VSOL: [sol(self.vsol.0), sol(self.vsol.1)], K_MINAGE: self.min_age, K_MAXAGE: self.max_age, K_SAME: self.same_idx, K_TAIL: self.tail, K_COOL: self.cool, K_ARM: self.arm_max,
            K_GATE: "t07", K_SIZE: sol(self.size), K_EXIT: self.exit, K_TJ: self.tries_jito, K_TB: self.tries_batched, K_TAILR: self.tail_rate, K_TAILF: self.tail_from, K_TPS: self.max_tps,
            K_CU: self.cu_limit, K_OPEN: self.max_open, K_FILLS: self.max_fills, K_LOSS: sol(self.loss_cap), K_FEE: sol(self.fee_cap), K_PRATE: self.probe_rate, K_PFEE: sol(self.probe_fee_cap),
            K_SLOTTX: self.slot_txs, K_FILT: self.filters})
    }
    /// the probe share as parts per million (the sampling rule's threshold)
    pub fn probe_ppm(&self) -> u64 { (self.probe_rate * 1e6).round() as u64 }
}

/// the control file's MC2 keys (pure): the mode, every other key validated (Val / Bad / Absent), the refusals, any mc2 key present
#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Kv<Mode>, pub vals: Vec<(&'static str, Kv<serde_json::Value>)>, pub errs: Vec<(&'static str, String)>, pub any: bool }

fn pk_of(x: &serde_json::Value) -> Option<Pk> { x.as_str().and_then(|s| bs58::decode(s).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()) }
/// the sources of a "mc2_sources" value (None: refused)
pub fn sources_of(x: &serde_json::Value) -> Option<Vec<Src>> {
    let a = x.as_array().filter(|a| !a.is_empty() && a.len() <= SRC_MAX)?;
    a.iter().map(|e| {
        let e = e.as_array().filter(|e| e.len() == 2 || e.len() == 3)?;
        let (signer, program) = (pk_of(&e[0])?, pk_of(&e[1])?);
        let mint_ix = match e.get(2).filter(|i| !i.is_null()) { None => known_ix(&program), Some(i) => Some(i.as_u64().filter(|n| *n < 64)? as u8) };
        Some(Src { signer, program, mint_ix })
    }).collect()
}
fn check(k: &str, x: &serde_json::Value, cap: u64) -> std::result::Result<(), String> {
    let f = |lo: f64, hi: f64| x.as_f64().filter(|v| v.is_finite() && *v >= lo && *v <= hi).map(|_| ()).ok_or_else(|| format!("a number {lo}..{hi}"));
    let i = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).map(|_| ()).ok_or_else(|| format!("an integer {lo}..{hi}"));
    match k {
        K_SRC => sources_of(x).map(|_| ()).ok_or_else(|| format!("a list of 1..{SRC_MAX} [signer, program] or [signer, program, mint account index 0..63]")),
        K_ANY => x.as_bool().map(|_| ()).ok_or_else(|| "true | false".into()),
        K_TYPES => x.as_array().filter(|a| !a.is_empty() && a.len() <= 16 && a.iter().all(|t| t.as_u64().is_some_and(|n| n <= 255))).map(|_| ()).ok_or_else(|| "a list of 1..16 type bytes 0..255".into()),
        K_VSOL => {
            let g = |j: usize| x.get(j).and_then(|y| y.as_f64()).filter(|y| y.is_finite() && *y >= 0.0 && *y <= 1_000.0);
            match (g(0), g(1), x.as_array().map(|a| a.len())) { (Some(lo), Some(hi), Some(2)) if lo < hi => Ok(()), _ => Err("[lo, hi] SOL, lo < hi".into()) }
        }
        K_MINAGE => i(0, 100_000), K_MAXAGE => i(1, 10_000_000), K_SAME => i(0, 100_000), K_TAIL => i(0, 64), K_COOL => i(0, 10_000), K_ARM => i(1, 64),
        K_GATE => match x.as_str() { Some("t07") => Ok(()), Some("t07+t05") => Err("t05 is not in v1 (its f02 is not reproducible: the 12 Dec decode); only \"t07\"".into()), _ => Err("\"t07\"".into()) },
        K_SIZE => {
            let hi = SIZE_MAX.min(cap);
            match x.as_f64().filter(|v| v.is_finite() && *v > 0.0).map(|v| (v * 1e9).round()) {
                Some(l) if l >= 1.0 && l <= hi as f64 => Ok(()),
                _ => Err(format!("SOL, above 0 and <= {}{}", hi as f64 / 1e9, if hi < SIZE_MAX { " = --max-sol" } else { "" })),
            }
        }
        K_EXIT => i(1, 40), K_TJ => i(1, 64), K_TB => i(1, 64), K_TAILR => f(0.05, 1.0), K_TAILF => i(0, 10_000), K_TPS => i(1, 1_000), K_CU => i(20_000, 1_400_000), K_OPEN => i(1, 8),
        K_FILLS => i(1, 100_000), K_LOSS => f(0.001, 10.0), K_FEE => f(0.001, 10.0), K_PRATE => f(0.0, 1.0), K_PFEE => f(0.001, 10.0), K_SLOTTX => i(10, 100_000),
        K_FILT => x.as_array().filter(|a| a.len() <= FILTERS.len() && a.iter().all(|n| n.as_str().is_some_and(|s| FILTERS.contains(&s)))).map(|_| ())
            .ok_or_else(|| format!("a list of filter names ({}; crowdexit is a field only in v1)", FILTERS.join(", "))),
        _ => Err("unknown".into()),
    }
}
/// THE PARSE (pure). `cap`: --max-sol (lamports) when the run sends, else u64::MAX. Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let mode = match o.get(K_MODE).filter(|x| !x.is_null()) { None => Kv::Absent, Some(x) => match x.as_str().and_then(Mode::parse) { Some(m) => Kv::Val(m), None => { errs.push((K_MODE, format!("\"{K_MODE}\": {x} (off | log | probe | live)"))); Kv::Bad } } };
    let mut vals = Vec::new();
    for k in KEYS.iter().skip(1) {
        let kv = match o.get(*k).filter(|x| !x.is_null()) { None => Kv::Absent, Some(x) => match check(k, x, cap) { Ok(()) => Kv::Val(x.clone()), Err(w) => { errs.push((*k, format!("\"{k}\": {x} ({w})"))); Kv::Bad } } };
        vals.push((*k, kv));
    }
    // a misspelled mc2_* key is refused aloud
    for k in o.keys() { if k.starts_with("mc2_") && !KEYS.contains(&k.as_str()) { errs.push(("mc2_?", format!("\"{k}\": unknown MC2 key"))); } }
    let any = o.keys().any(|k| k == K_MODE || k.starts_with("mc2_"));
    Ok(Ctl { mode, vals, errs, any })
}
fn apply_val(k: &mut Keys, key: &str, x: &serde_json::Value) {
    let sol = |x: &serde_json::Value| (x.as_f64().unwrap_or(0.0) * 1e9).round() as u64;
    let n = |x: &serde_json::Value| x.as_u64().unwrap_or(0);
    match key {
        K_SRC => if let Some(s) = sources_of(x) { k.src = s; },
        K_ANY => k.any = x.as_bool().unwrap_or(true),
        K_TYPES => k.types = x.as_array().map(|a| a.iter().filter_map(|t| t.as_u64()).map(|t| t as u8).collect()).unwrap_or_default(),
        K_VSOL => k.vsol = (sol(&x[0]), sol(&x[1])),
        K_MINAGE => k.min_age = n(x), K_MAXAGE => k.max_age = n(x), K_SAME => k.same_idx = n(x), K_TAIL => k.tail = n(x), K_COOL => k.cool = n(x), K_ARM => k.arm_max = n(x),
        K_GATE => {}
        K_SIZE => k.size = sol(x), K_EXIT => k.exit = n(x), K_TJ => k.tries_jito = n(x) as u32, K_TB => k.tries_batched = n(x) as u32, K_TAILR => k.tail_rate = x.as_f64().unwrap_or(0.5),
        K_TAILF => k.tail_from = n(x), K_TPS => k.max_tps = n(x) as u32, K_CU => k.cu_limit = n(x) as u32, K_OPEN => k.max_open = n(x), K_FILLS => k.max_fills = n(x),
        K_LOSS => k.loss_cap = sol(x), K_FEE => k.fee_cap = sol(x), K_PRATE => k.probe_rate = x.as_f64().unwrap_or(0.1), K_PFEE => k.probe_fee_cap = sol(x), K_SLOTTX => k.slot_txs = n(x),
        K_FILT => k.filters = x.as_array().map(|a| a.iter().filter_map(|n| n.as_str()).filter_map(|s| FILTERS.iter().find(|f| **f == s).copied()).collect()).unwrap_or_default(),
        _ => {}
    }
}
/// the keys after a parse (pure): absent = the default, a value = it, a refused value = the old one
pub fn keys_after(c: &Ctl, old: &Keys, cap: u64) -> Keys {
    let mut k = Keys::defaults(cap);
    let oldj = old.json();
    for (key, v) in &c.vals {
        match v {
            Kv::Val(j) => apply_val(&mut k, key, j),
            Kv::Bad => {
                // exact lamports / sources / filters kept from the old value
                match *key { K_SIZE => k.size = old.size, K_LOSS => k.loss_cap = old.loss_cap, K_FEE => k.fee_cap = old.fee_cap, K_PFEE => k.probe_fee_cap = old.probe_fee_cap,
                    K_VSOL => k.vsol = old.vsol, K_SRC => k.src = old.src.clone(), K_FILT => k.filters = old.filters.clone(), K_TYPES => k.types = old.types.clone(),
                    _ => apply_val(&mut k, key, &oldj[*key]) }
            }
            Kv::Absent => {}
        }
    }
    k
}

/// THE MODE MACHINE (pure): the mode in force after a read, whether the read HELD a probe / live (at the run's first read, or after a
/// budget latched it), and whether a dry run refused it. `latched` = a budget sent the arm back to log (held until the key reads
/// something else)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Modes { pub mode: Option<Mode>, pub held: bool, pub first_done: bool }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step { pub mode: Mode, pub held_now: bool, pub refused_dry: bool }
impl Modes {
    pub fn cur(&self) -> Mode { self.mode.unwrap_or(Mode::Off) }
    pub fn step(&mut self, c: &Kv<Mode>, dry: bool) -> Step {
        let first = !self.first_done;
        self.first_done = true;
        let mut want = match c { Kv::Absent => Mode::Off, Kv::Val(m) => *m, Kv::Bad => self.cur() };
        let mut held_now = false;
        match c {
            Kv::Val(m) if m.sends() => { if first { self.held = true; held_now = true; } if self.held { want = Mode::Log; } }
            Kv::Bad => {}
            _ => self.held = false,
        }
        let refused_dry = dry && want.sends();
        if refused_dry { want = Mode::Log; }
        self.mode = Some(want);
        Step { mode: want, held_now, refused_dry }
    }
    /// a budget: back to log, held
    pub fn latch(&mut self) { self.held = true; self.mode = Some(Mode::Log); }
}
