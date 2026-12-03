// =====================================================================================================================
// dip62m (owner 12-01; studies ~/sniper-studies/sniper-newps-1201/SPLIT.md, sniper-splitcheck1201/FINDINGS.md 4c / 5 / 8,
// sniper-3k4h1201/FINDINGS.md 2 and 8 "B1"): TWO MORE ARM KINDS ON THE PD7 MACHINERY, "split" (SPLIT) and "devx" (DEVX).
// The rules are src/predl7m.rs (pure). Both start in LOG (the shadow: decide and record everything, send nothing) and go LIVE by
// their hot key only.
//   --presend-live-split-list FILE       SPLIT's wallet list: {"split_list": 1, "built_utc": "...", "last_slot": N, "wallets": [...]}
//   --presend-live-split-size-sol X      a LIVE SPLIT window's size at the start (default 0.20; (0, 2], <= --max-sol when the run sends)
//   --presend-live-split-k N             tries per sent slot (default 7; 1..50)
//   --presend-live-devx-list FILE        DEVX's dev list: {"devx_list": 1, "built_utc": "...", "devs": [{"w": "<wallet>", "delay": <slots>}, ...]}
//   --presend-live-devx-size-sol X       (default 0.20)            --presend-live-devx-k N   (default 8; 1..50)
//   Each list flag gives its kind; both need --presend-live-predl7 on (the machinery and the per-token balances are PD7's; the kinds
//   run only while the "predl7" key is not off). A list file is re-read when its mtime changes; a bad file keeps the old list
//   (presend_live_<kind>_list {ok: false}).
//   hot keys (the ledger control file, read with the "predl7" key):
//     "split" / "devx": off | log | live          absent = log. A "live" in the file at the run's FIRST read is HELD at log (said
//                                                 once) until the key reads something else: write "log", then "live".
//     "split_size" / "devx_size": SOL             the live size (absent = the start's; (0, 2], <= --max-sol when the run sends);
//                                                 windows armed from then on
//     "split_exit_slots" / "devx_exit_slots": N   a live position's slot timer (1..40; absent = 1)
// EVERY RULE PARAMETER IS A HOT KEY too (the same file, the same ~10 s reader; the numbers in the rule texts below are the
//   DEFAULTS). Absent = the START value (the compiled default; split_k / devx_k: the start flag). A bad value / a pair that breaks
//   a cross rule: the old value stays + presend_live_ledger_mode {ok: false, key, dip62m: true}. A change: one record ({"dip62m":
//   {...}, "was": {...}} with every changed parameter) and one line.
//     SPLIT  split_k 7 (1..50) | split_sold_lo 0.10 / split_sold_hi 0.70 (0.01..0.99, lo < hi) | split_rem_min_pct 4 (0.5..50) |
//            split_age_min 5 (0..400) | split_first 2 / split_last 20 (1..60, first <= last) | split_ref_lo 35 / split_ref_hi 110
//            (30..200, lo < hi) | split_stop 0.85 (0.5..1) | split_rivals_min 2 (0..15: send only with MORE rivals; "off" / -1 =
//            the gate off: sent with or without a tap) | split_rival_slots 20 (5..100) | split_f 0.4 (0.05..0.95) |
//            split_half 0.5 (0.05..0.95)
//     DEVX   devx_k 8 (1..50) | devx_bal_min_pct 2 (0.5..50) | devx_out 0.015 (0.001..0.5) | devx_window 150 (10..400) |
//            devx_minout 2/3 (0.1..1) | devx_f 0.4 (0.05..0.95; "off" / 0 = no price cap: LOG ONLY, a live DEVX window never
//            arms while it is off: live_skip "devx_cap_off") | devx_delay_add 0 (-10..50; delay + add is clamped to 1..window-1)
//   WHEN A CHANGE APPLIES: a window keeps the parameters of ITS ARM (its records' "p") for everything decided per window: k, the
//   arm conditions, the send slots, the cap factor, the holder-check fraction, all of DEVX's. Only SPLIT's per-slot send rules -
//   split_ref_lo / split_ref_hi, split_stop, split_rivals_min, split_rival_slots - are read NOW at each new slot's verdict of
//   every armed window. The paper and a live window use the same parameters and the same verdict (no tap = not sent in both).
// SPLIT: a LISTED wallet sells >= 10% and < 70% of its bag, still holds >= 4% of supply (rem), token age >= 5 slots -> armed at that
//   slot sa (cancelled when the wallet is at <= rem / 2 in sa or sa + 1). Send slots sa+2 ..= sa+20, k tries each, until its
//   qualifying sale (balance <= floor(rem / 2)). Per slot: ref = the curve at the end of the previous slot; no send outside
//   35..110 SOL ("band"); the window ends for good when ref < 0.85 x the curve right after the arming sale ("stop"); the RIVAL
//   GATE: no send unless MORE than 2 other payers had failed slippage buys on the mint in slots s-21 ..= s-2 (the rival tap's own
//   count, psrival49; without --presend-live-rival-gate there is no tap: the slot is NOT sent, "no_tap", in the paper and live alike,
//   unless the gate is off). A try fills only if the wallet's token account <= floor(rem / 2) or is closed (PD7's two Lighthouse variants,
//   odd / even tries) AND min tokens out such that the curve after our buy <= ref - 0.4 x (ref - floor), floor = K / (K / ref + rem).
// DEVX: a LISTED dev buys in the token's CREATE slot (creator or not) and then holds >= 2% of supply -> armed. First send slot =
//   create slot + its delay; k tries per slot until its full exit (balance <= floor(1.5% of what it bought)) or 150 slots after
//   the create. A try fills only if the dev's token account <= floor(0.015 x bought) or is closed (the same two variants) AND min
//   tokens out = the STRICTER of (a) 2/3 of what our size gets on the curve predicted after the dev sells everything it holds and
//   (b) THE PRICE CAP: the curve after our buy <= ref - 0.4 x (ref - floor), floor = that predicted post-exit curve (the 2/3 rule
//   alone passes at the pre-exit price for a big dev: the cap is what keeps a try from filling before the exit moved the price).
//   The blocklist does NOT block a DEVX window because the dev itself is listed (as a holder / as the launcher): its records say
//   "bl": true; any OTHER listed holder / launcher blocks and withholds as for every window.
// log:  presend_live_<kind>_arm at the arm, presend_live_<kind>_result at the window's end: per armed slot [slot, would-send
//       tries, rivals seen, why withheld, ref], the qualifying sale ("dump": slot, idx, % sold, did it CLOSE the token account, the
//       curve before / after, ref / floor / limit), the paper fills at PD7's position rows behind the sale with a 1-slot ("fills")
//       and a 5-slot ("fills_x5") exit, the tries' bill, and what OTHER arm of ours had a window / a position on the token at the
//       arm ("armed_other" / "pos_other"). Nothing is sent.
// live: log, plus at the first send slot a real PD7-style window (presend_live_<kind>_go {w | live_skip}): the same sender, routes,
//       rate caps, fee budget, deadline guard, breaker, pause window, kill switch, profit lock, toolmark filter, one position at a
//       time across PD7 and all its kinds; a T2 / wide trigger or a re-arm check takes the token over. Never in an unguarded run
//       (the holder check IS the condition) and never without the wallet's real token account (--presend-live-tbal on).
//       Tries / fill / exit / realized records carry "kind": "split" | "devx"; the REALIZED line ends " [split]" / " [devx]".
// dip62q (ps62q.rs; every one absent = off = dip62p): "devx_score": off | log | live with "devx_score_model": FILE (the DX1 scorer per send
//   slot, src/dx1.rs; live: a failing slot is withheld "devx_score"), "devx_keep_on_t2": off | on (a T2 / wide trigger does not arm on a
//   token with a live DEVX window).
// OFF (neither list flag) = every record, line, try and filter-state hash is dip62l's.
// =====================================================================================================================
use super::*;
use super::ps52_predl7::{LiveW, Mode, Pd7W};
use super::ps55_mh1::Kv;
use arbx::predl7 as p7;
use arbx::predl7m as pm;

pub const KEYS: [&str; 2] = ["split", "devx"];
pub const KEYS_SIZE: [&str; 2] = ["split_size", "devx_size"];
pub const KEYS_EXIT: [&str; 2] = ["split_exit_slots", "devx_exit_slots"];
pub const NAMES: [&str; 2] = ["SPLIT", "DEVX"];
pub const SIZE_DEF: u64 = 200_000_000;
pub const SIZE_MAX: u64 = 2_000_000_000;
pub const K_DEF: [u32; 2] = [7, 8];
pub const EXIT_DEF: u64 = 1;
pub const EXIT_MAX: u64 = 40;

/// A RULE PARAMETER'S HOT KEY: its name, kind (0 SPLIT, 1 DEVX), range, whether it is an integer, and the value "off" stands for
/// (split_rivals_min: -1 = the gate off; devx_f: 0 = the cap off, log only)
pub struct PKey { pub name: &'static str, pub kind: usize, pub lo: f64, pub hi: f64, pub int: bool, pub off: Option<f64> }
const fn pk(name: &'static str, kind: usize, lo: f64, hi: f64, int: bool) -> PKey { PKey { name, kind, lo, hi, int, off: None } }
pub const NP: usize = 27;
/// dip62p: DEVX's quiet gate keys / its own CU price
pub const KEY_DQ: &str = "devx_quiet";
pub const KEY_DQ_MODE: &str = "devx_quiet_mode";
pub const KEY_KEEP: &str = "devx_keep_window";
pub const P_CU: usize = 26;
/// dip62p: a DEVX try's own CU price for the sender (0: none; the value + 1 otherwise)
pub static DEVX_CU: AtomicU64 = AtomicU64::new(0);
/// THE SENDER: a DEVX try on a fee-tier leader is signed with "devx_cu_price" when it is set (not set / another window / a leader
/// outside the tier: the price it had)
pub fn devx_fee(devx: bool, tier_on: bool, price: u64, fa: Option<psfeeab::AttFee>) -> (u64, Option<psfeeab::AttFee>, bool) {
    if !devx || !tier_on { return (price, fa, false); }
    let c = DEVX_CU.load(Ordering::Relaxed);
    if c == 0 { return (price, fa, false); }
    let mut fa = fa;
    if let Some(f) = fa.as_mut() { f.cu_price = c - 1; }
    (c - 1, fa, true)
}
pub const PKEYS: [PKey; NP] = [
    pk("split_k", 0, 1.0, 50.0, true), pk("split_sold_lo", 0, 0.01, 0.99, false), pk("split_sold_hi", 0, 0.01, 0.99, false), pk("split_rem_min_pct", 0, 0.5, 50.0, false), pk("split_age_min", 0, 0.0, 400.0, true),
    pk("split_first", 0, 1.0, 60.0, true), pk("split_last", 0, 1.0, 60.0, true), pk("split_ref_lo", 0, 30.0, 200.0, false), pk("split_ref_hi", 0, 30.0, 200.0, false), pk("split_stop", 0, 0.5, 1.0, false),
    PKey { name: "split_rivals_min", kind: 0, lo: 0.0, hi: 15.0, int: true, off: Some(-1.0) }, pk("split_rival_slots", 0, 5.0, 100.0, true), pk("split_f", 0, 0.05, 0.95, false), pk("split_half", 0, 0.05, 0.95, false),
    pk("devx_k", 1, 1.0, 50.0, true), pk("devx_bal_min_pct", 1, 0.5, 50.0, false), pk("devx_out", 1, 0.001, 0.5, false), pk("devx_window", 1, 10.0, 400.0, true), pk("devx_minout", 1, 0.1, 1.0, false),
    PKey { name: "devx_f", kind: 1, lo: 0.05, hi: 0.95, int: false, off: Some(0.0) }, pk("devx_delay_add", 1, -10.0, 50.0, true),
    // dip62p
    pk("devx_quiet_n1", 1, 1.0, 150.0, true), pk("devx_quiet_t1", 1, 0.0, 50.0, true), pk("devx_quiet_n2", 1, 1.0, 100.0, true), pk("devx_quiet_t2", 1, 0.0, 16.0, true), pk("devx_quiet_t3", 1, 0.0, 500.0, true),
    pk("devx_cu_price", 1, 0.0, 1_000_000.0, true),
];
/// the cross rules: (the low key's index, the high key's, strictly below)
pub const PCROSS: [(usize, usize, bool); 3] = [(1, 2, true), (5, 6, false), (7, 8, true)];
/// the per-slot keys (the current value decides each new slot's verdict of every armed window); every other key is arm-time
pub const PSLOT: [usize; 5] = [7, 8, 9, 10, 11];
pub fn pget(p: &pm::MParams, i: usize) -> f64 {
    let (s, d) = (&p.split, &p.devx);
    match i { 0 => s.k as f64, 1 => s.sold_lo, 2 => s.sold_hi, 3 => s.rem_min_pct, 4 => s.age_min as f64, 5 => s.first as f64, 6 => s.last as f64, 7 => s.ref_lo, 8 => s.ref_hi, 9 => s.stop, 10 => s.rivals_min as f64,
        11 => s.rival_slots as f64, 12 => s.f, 13 => s.half, 14 => d.k as f64, 15 => d.bal_min_pct, 16 => d.out, 17 => d.window as f64, 18 => d.minout, 19 => d.f, 20 => d.delay_add as f64, 21 => d.qn1 as f64, 22 => d.qt1 as f64, 23 => d.qn2 as f64, 24 => d.qt2 as f64, 25 => d.qt3 as f64, _ => d.cu_price as f64 }
}
pub fn pset(p: &mut pm::MParams, i: usize, v: f64) {
    let (s, d) = (&mut p.split, &mut p.devx);
    match i { 0 => s.k = v as u32, 1 => s.sold_lo = v, 2 => s.sold_hi = v, 3 => s.rem_min_pct = v, 4 => s.age_min = v as i64, 5 => s.first = v as u64, 6 => s.last = v as u64, 7 => s.ref_lo = v, 8 => s.ref_hi = v, 9 => s.stop = v,
        10 => s.rivals_min = v as i32, 11 => s.rival_slots = v as u64, 12 => s.f = v, 13 => s.half = v, 14 => d.k = v as u32, 15 => d.bal_min_pct = v, 16 => d.out = v, 17 => d.window = v as u64, 18 => d.minout = v, 19 => d.f = v,
        20 => d.delay_add = v as i64, 21 => d.qn1 = v as u64, 22 => d.qt1 = v as u32, 23 => d.qn2 = v as u64, 24 => d.qt2 = v as u32, 25 => d.qt3 = v as u32, _ => d.cu_price = v as u64 }
}
/// a parameter's value in a record / the filter state ("off" for the off value)
pub fn pjson(i: usize, v: f64) -> serde_json::Value { let k = &PKEYS[i]; if k.off == Some(v) { "off".into() } else if k.int { (v as i64).into() } else { v.into() } }
/// one key's value in the control file (pure): Ok(value) / Err(why)
pub fn pparse(i: usize, x: &serde_json::Value) -> std::result::Result<f64, String> {
    let k = &PKEYS[i];
    if let Some(off) = k.off { if x.as_str() == Some("off") || x.as_f64() == Some(off) { return Ok(off); } }
    x.as_f64().filter(|f| f.is_finite() && *f >= k.lo && *f <= k.hi && (!k.int || f.fract() == 0.0)).ok_or_else(|| format!("\"{}\": {x} ({} {}..{}{})", k.name, if k.int { "an integer" } else { "a number" }, k.lo, k.hi,
        match k.off { Some(o) if k.name == "devx_f" => format!(", or \"off\" / {o} = no cap (log only)"), Some(o) => format!(", or \"off\" / {o} = the gate off"), None => String::new() }))
}

#[derive(Clone, Debug, PartialEq)]
pub struct MCfg { pub list: [Option<String>; 2], pub size: [u64; 2], pub k: [u32; 2] }
impl Default for MCfg { fn default() -> MCfg { MCfg { list: [None, None], size: [SIZE_DEF; 2], k: K_DEF } } }
impl MCfg {
    pub fn on(&self) -> bool { self.list.iter().any(|l| l.is_some()) }
    /// `flags` = pslive's D62MFLAGS (list, size, k per kind); `pd7_on` = --presend-live-predl7 on; `cap` = --max-sol, `live` = the run sends
    pub fn from_argv(argv: &[String], flags: &[&str; 6], pd7_on: bool, cap: u64, live: bool) -> Result<MCfg> {
        let has = |f: &str| argv.iter().skip(1).any(|x| x == f);
        let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
        for f in flags.iter() { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        let mut c = MCfg::default();
        for i in 0..2 {
            let (f_list, f_size, f_k) = (flags[3 * i], flags[3 * i + 1], flags[3 * i + 2]);
            let Some(list) = arg(f_list) else {
                if let Some(f) = [f_size, f_k].iter().find(|f| has(f)) { bail!("{f} needs {f_list} FILE"); }
                continue;
            };
            if !pd7_on { bail!("{f_list} needs --presend-live-predl7 on (the kind runs on PD7's machinery)"); }
            if let Some(v) = arg(f_size) {
                let x: f64 = v.parse().ok().filter(|x: &f64| x.is_finite()).with_context(|| format!("{f_size} {v}: not a number (SOL)"))?;
                c.size[i] = (x * 1e9).round() as u64;
            }
            if c.size[i] == 0 || c.size[i] > SIZE_MAX { bail!("{f_size} must be in (0, 2] SOL"); }
            if live && c.size[i] > cap { bail!("REFUSED: {f_size} {:.3} exceeds --max-sol (the per-buy cap)", c.size[i] as f64 / 1e9); }
            if let Some(v) = arg(f_k) { c.k[i] = v.parse::<u32>().ok().filter(|k| (1..=50).contains(k)).with_context(|| format!("{f_k} {v}: tries per sent slot, 1..50"))?; }
            c.list[i] = Some(list);
        }
        Ok(c)
    }
    pub fn json(&self) -> serde_json::Value {
        let mut j = serde_json::Map::new();
        for i in 0..2 { if self.list[i].is_some() { j.insert(KEYS[i].into(), serde_json::json!({"list": self.list[i], "size": self.size[i], "k": self.k[i]})); } }
        j.into()
    }
}

fn pk_of(x: &serde_json::Value) -> Option<Pk> { x.as_str().and_then(|t| bs58::decode(t).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()) }

/// SPLIT's list file (pure): -> (the wallets, {n, built_utc, last_slot})
pub fn split_list_parse(b: &[u8]) -> std::result::Result<(FxHashSet<Pk>, serde_json::Value), String> {
    let j: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    if j["split_list"] != 1 { return Err("not a SPLIT list (\"split_list\": 1)".into()); }
    let a = j["wallets"].as_array().ok_or("no \"wallets\" array")?;
    let mut s = FxHashSet::default();
    let mut bad = 0usize;
    for x in a { match pk_of(x) { Some(k) => { s.insert(k); } None => bad += 1 } }
    if bad > 0 { return Err(format!("{bad} of {} entries are not wallets", a.len())); }
    let n = s.len();
    Ok((s, serde_json::json!({"n": n, "built_utc": j["built_utc"], "last_slot": j["last_slot"]})))
}
/// DEVX's list file (pure): -> (dev -> delay slots, {n, built_utc}); a delay must be an integer 1..=150 (150 is taken as 149)
pub fn devx_list_parse(b: &[u8]) -> std::result::Result<(FxHashMap<Pk, u64>, serde_json::Value), String> {
    let j: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    if j["devx_list"] != 1 { return Err("not a DEVX list (\"devx_list\": 1)".into()); }
    let a = j["devs"].as_array().ok_or("no \"devs\" array")?;
    let mut m = FxHashMap::default();
    let mut bad = 0usize;
    for x in a {
        match (pk_of(&x["w"]), x["delay"].as_u64().filter(|d| (1..=pm::D_DELAY_MAX + 1).contains(d))) { (Some(k), Some(d)) => { m.insert(k, d.min(pm::D_DELAY_MAX)); } _ => bad += 1 }
    }
    if bad > 0 { return Err(format!("{bad} of {} entries are not {{\"w\": wallet, \"delay\": 1..{}}}", a.len(), pm::D_DELAY_MAX + 1)); }
    let n = m.len();
    Ok((m, serde_json::json!({"n": n, "built_utc": j["built_utc"], "last_slot": j["last_slot"]})))
}

/// the control file's keys (pure). Err: not a JSON object (nothing changes)
#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: [Kv<Mode>; 2], pub size: [Kv<u64>; 2], pub exit: [Kv<u64>; 2], /* the rule parameters, by PKEYS index */ pub par: [Kv<f64>; NP], pub errs: Vec<(&'static str, String)>,
    /// dip62p: "devx_quiet" off | log | live, "devx_quiet_mode" or | and | a | b (the DQ_LOGIC index), "devx_keep_window" off | on
    pub dq: Kv<Mode>, pub dq_logic: Kv<u8>, pub keep: Kv<bool> }
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut c = Ctl { mode: [Kv::Absent; 2], size: [Kv::Absent; 2], exit: [Kv::Absent; 2], par: [Kv::Absent; NP], errs: Vec::new(), dq: Kv::Absent, dq_logic: Kv::Absent, keep: Kv::Absent };
    if let Some(x) = o.get(KEY_DQ).filter(|x| !x.is_null()) { c.dq = match x.as_str().and_then(Mode::parse) { Some(m) => Kv::Val(m), None => { c.errs.push((KEY_DQ, format!("\"{KEY_DQ}\": {x} (off | log | live)"))); Kv::Bad } }; }
    if let Some(x) = o.get(KEY_DQ_MODE).filter(|x| !x.is_null()) { c.dq_logic = match x.as_str().and_then(|t| pm::DQ_LOGIC.iter().position(|q| *q == t)) { Some(i) => Kv::Val(i as u8), None => { c.errs.push((KEY_DQ_MODE, format!("\"{KEY_DQ_MODE}\": {x} (or | and | a | b)"))); Kv::Bad } }; }
    if let Some(x) = o.get(KEY_KEEP).filter(|x| !x.is_null()) { c.keep = match x.as_str() { Some("on") => Kv::Val(true), Some("off") => Kv::Val(false), _ => { c.errs.push((KEY_KEEP, format!("\"{KEY_KEEP}\": {x} (off | on)"))); Kv::Bad } }; }
    for (i, k) in PKEYS.iter().enumerate() {
        if let Some(x) = o.get(k.name).filter(|x| !x.is_null()) { c.par[i] = match pparse(i, x) { Ok(v) => Kv::Val(v), Err(e) => { c.errs.push((k.name, e)); Kv::Bad } }; }
    }
    let hi = SIZE_MAX.min(cap);
    for i in 0..2 {
        let (k, ks, kx) = (KEYS[i], KEYS_SIZE[i], KEYS_EXIT[i]);
        if let Some(x) = o.get(k).filter(|x| !x.is_null()) {
            c.mode[i] = match x.as_str().and_then(Mode::parse) { Some(m) => Kv::Val(m), None => { c.errs.push((k, format!("\"{k}\": {x} (off | log | live)"))); Kv::Bad } };
        }
        if let Some(x) = o.get(ks).filter(|x| !x.is_null()) {
            c.size[i] = match x.as_f64().filter(|f| f.is_finite()).map(|f| (f * 1e9).round()).filter(|l| *l >= 1.0 && *l <= hi as f64) {
                Some(l) => Kv::Val(l as u64),
                None => { c.errs.push((ks, format!("\"{ks}\": {x} (SOL, above 0 and <= {}{})", hi as f64 / 1e9, if hi < SIZE_MAX { " = --max-sol" } else { "" }))); Kv::Bad }
            };
        }
        if let Some(x) = o.get(kx).filter(|x| !x.is_null()) {
            c.exit[i] = match x.as_u64().filter(|n| (1..=EXIT_MAX).contains(n)) { Some(n) => Kv::Val(n), None => { c.errs.push((kx, format!("\"{kx}\": {x} (an integer 1..{EXIT_MAX})"))); Kv::Bad } };
        }
    }
    Ok(c)
}

/// a live SPLIT / DEVX window as the SENDER sees it (inside its Pd7W): the kind, SPLIT's rem (the floor's bag), and why this slot's
/// tries are withheld (set by the main loop at each new slot; None: send)
#[derive(Clone, Debug, PartialEq)]
pub struct MW { pub kind: u8, pub rem: f64, pub wh: Option<&'static str>, /* the parameters of the window's arm */ pub p: pm::MParams }

/// THE SENDER'S LIMIT of a SPLIT / DEVX try (after PD7's cap / group checks): Err = no try now, why
#[inline]
pub fn att_limit(w: &Pd7W, m: &MW, vsol: u64, vtok: u64, spend: u64, fr: f64) -> std::result::Result<(u64, f64, u64), &'static str> {
    if let Some(why) = m.wh { return Err(why); }
    // never a try without the on-chain holder check (it is the rule's condition)
    if w.hold.is_none() { return Err("m62_no_check"); }
    let k = vsol as f64 * vtok as f64;
    if m.kind == pm::DEVX {
        // never a live DEVX try without the price cap
        if !(m.p.devx.f > 0.0) { return Err("devx_cap_off"); }
        pm::devx_try_limit(w.ref_vsol, k, w.bal, spend, fr, &m.p.devx)
    } else { pm::split_try_limit(w.ref_vsol, k, m.rem, spend, fr, m.p.split.f) }
}
/// the sender's withheld reason of a slot's verdict (None: send). "cap" is the sender's own check (predl7_cap)
pub fn live_wh(why: Option<&'static str>) -> Option<&'static str> {
    match why { None | Some("cap") => None, Some("no_tap") => Some("split_no_tap"), Some("band") => Some("split_band"), Some("rival_gate") => Some("split_rival_withheld"), Some("devx_quiet") => Some("devx_quiet"), Some("devx_score") => Some("devx_score"), Some(_) => Some("m62_withheld") }
}

/// what an armed window remembers for its records
struct MNote { mode: Mode, live_w: Option<u64>, live_skip: Option<&'static str>, other: Option<&'static str>, pos_other: Option<&'static str>, bl: bool, size_live: u64 }

/// one kind's counters
#[derive(Default)]
pub struct MStats {
    pub arms: u64, pub went: u64, pub results: FxHashMap<&'static str, u64>, pub tries: u64, pub sent_slots: u64, pub slots: u64, pub withheld: FxHashMap<&'static str, u64>,
    /// qualifying sales: all, in a sent slot, that closed the token account / left it open / not known
    pub sales: u64, pub sales_sent: u64, pub closed: [u64; 3],
    /// the paper at row 10 per exit (1 slot, 5 slots): fills and gross SOL at followers x1.0 / x0.8
    pub paper_n: [u64; 2], pub paper: [[f64; 2]; 2],
    /// the overlap at the arm: another kind's window armed on the token (by kind) / a position of ours open on it
    pub other: FxHashMap<&'static str, u64>, pub pos_other: u64, pub bl: u64,
    pub live_windows: u64, pub live_skips: FxHashMap<&'static str, u64>, pub live_ends: FxHashMap<&'static str, u64>, pub live_fills: u64,
}

/// the kinds' state (inside the PD7 state; no list flag = off: nothing below is ever read)
pub struct M62 {
    pub cfg: MCfg,
    pub core: pm::Core,
    pub mode: [Mode; 2],
    /// a "live" found at the run's first read: held at log until the key reads something else
    pub held: [bool; 2],
    first_done: bool,
    /// a live window's size now (lamports), a live position's slot timer now
    pub size: [u64; 2], pub exit: [u64; 2],
    pub list_n: [usize; 2], pub list_meta: [serde_json::Value; 2], list_mt: [Option<std::time::SystemTime>; 2], list_at: Option<Instant>,
    pub reloads: [u64; 2], pub list_errs: [u64; 2],
    notes: FxHashMap<(Pk, u8), MNote>,
    /// the live window of an armed (mint, kind)
    pub(super) by_key: FxHashMap<(Pk, u8), u64>,
    pub st: [MStats; 2],
    pub ctl_changes: u64, pub ctl_errors: u64,
    /// the parameters at the start (the compiled defaults, k from the start flags): an absent key's value
    pub p0: pm::MParams,
    /// per key: its changes and refusals
    pub key_changes: FxHashMap<&'static str, u64>, pub key_refused: FxHashMap<&'static str, u64>,
    /// dip62p: the quiet gate's mode (the core has its copy), a held "live"; "devx_keep_window"; the DEVX windows a T2 / other arm took
    /// over while it was on (re-armed when the token is free again); the counters: windows judged, slots passed / failed, slots really
    /// withheld, tries saved, paper row 10 (fills, SOL) of sales in a passing / a failing exit slot, superseded / re-armed windows
    pub dq: Mode, pub dq_held: bool, pub keep: bool, sup: FxHashSet<Pk>,
    pub q_win: u64, pub q_pass: u64, pub q_fail: u64, pub q_wh: u64, pub q_saved: u64, pub q_paper: [(u64, f64); 2], pub q_sup: u64, pub q_rearm: u64,
    /// dip62q: "devx_score" / "devx_score_model" / "devx_keep_on_t2" and their counters (ps62q.rs; nothing until a key is in the control file)
    pub q: super::ps62q::QM,
}
impl M62 {
    pub fn new(cfg: &MCfg) -> M62 {
        let on = |i: usize| cfg.list[i].is_some();
        let mut p0 = pm::MParams::DEFAULT;
        p0.split.k = cfg.k[0]; p0.devx.k = cfg.k[1];
        let mut core = pm::Core::new(p0, [cfg.size[0] as f64 / 1e9, cfg.size[1] as f64 / 1e9]);
        core.on = [on(0), on(1)];
        M62 { cfg: cfg.clone(), core, mode: [if on(0) { Mode::Log } else { Mode::Off }, if on(1) { Mode::Log } else { Mode::Off }], held: [false; 2], first_done: false, size: cfg.size, exit: [EXIT_DEF; 2],
            list_n: [0; 2], list_meta: [serde_json::Value::Null, serde_json::Value::Null], list_mt: [None; 2], list_at: None, reloads: [0; 2], list_errs: [0; 2], notes: FxHashMap::default(), by_key: FxHashMap::default(),
            st: Default::default(), ctl_changes: 0, ctl_errors: 0, p0, key_changes: FxHashMap::default(), key_refused: FxHashMap::default(),
            dq: Mode::Log, dq_held: false, keep: false, sup: FxHashSet::default(), q_win: 0, q_pass: 0, q_fail: 0, q_wh: 0, q_saved: 0, q_paper: [(0, 0.0); 2], q_sup: 0, q_rearm: 0, q: Default::default() }
    }
    /// a kind is configured (its list flag)
    pub fn on(&self, i: usize) -> bool { self.cfg.list[i].is_some() }
    pub fn any(&self) -> bool { self.cfg.on() }
    /// the current parameters of kind `i` that are not the compiled defaults: "key value, ..." ("" = all default)
    pub fn non_default(&self, i: usize) -> String {
        PKEYS.iter().enumerate().filter(|(j, k)| k.kind == i && pget(&self.core.p, *j) != pget(&pm::MParams::DEFAULT, *j)).map(|(j, k)| format!("{} {}", k.name, pjson(j, pget(&self.core.p, j)))).collect::<Vec<_>>().join(", ")
    }
    /// every parameter of kind `i` now
    pub fn params_json(&self, i: usize) -> serde_json::Value {
        serde_json::Value::Object(PKEYS.iter().enumerate().filter(|(_, k)| k.kind == i).map(|(j, k)| (k.name.to_string(), pjson(j, pget(&self.core.p, j)))).collect())
    }
    /// disarm(): a live SPLIT / DEVX window ended: its counters, its record's part
    pub(super) fn end(&mut self, id: u64, w: &LiveW, why: &'static str) -> serde_json::Value {
        let i = pm::ix(w.var);
        if self.by_key.get(&(w.mint, w.var)) == Some(&id) { self.by_key.remove(&(w.mint, w.var)); }
        if w.var == pm::DEVX && why == "superseded" { self.q_sup += 1; if self.keep { self.sup.insert(w.mint); } }
        let s = &mut self.st[i];
        *s.live_ends.entry(why).or_default() += 1;
        if why == "filled" { s.live_fills += 1; }
        serde_json::json!({"holder": b58(&w.holder), "arm_slot": w.arm_slot, "en_slot": w.en_slot, "stop": w.stop, "holder_before": w.bp, "holder_acct": w.acct.map(|a| b58(&a)), "variant": KEYS[i]})
    }
}

fn sorted(m: &FxHashMap<&'static str, u64>) -> String {
    let mut v: Vec<(&&str, &u64)> = m.iter().collect();
    v.sort();
    v.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")
}
fn map_json(m: &FxHashMap<&'static str, u64>) -> serde_json::Value { serde_json::Value::Object(m.iter().map(|(k, v)| (k.to_string(), serde_json::json!(v))).collect()) }
fn sol(l: u64) -> f64 { l as f64 / 1e9 }
fn sol6(x: f64) -> f64 { (x / 1e9 * 1e6).round() / 1e6 }

impl PsLive {
    /// a SPLIT / DEVX list flag is given
    pub(super) fn m62_on(&self) -> bool { self.pd7.as_ref().is_some_and(|d| d.m.any()) }
    /// the dev of live DEVX window `id` (None: not one): the per-send blocklist does not count it
    pub(super) fn m62_dev_of(&self, id: u64) -> Option<Pk> { self.pd7.as_ref().and_then(|d| d.wins.get(&id)).filter(|w| w.var == pm::DEVX).map(|w| w.holder) }

    /// the start (inside pd7_start, before the control file's first read): the lists, the kinds' start records and lines
    pub(super) fn m62_start(&mut self) {
        if !self.m62_on() { return; }
        self.m62_list_check(true);
        let fail_fee = self.cfg.fail_fee();
        // the rival tap runs with --presend-live-rival-gate (it is opened after this start)
        let (tap, tbal, ung) = (self.cfg.rival_gate.is_some(), self.cfg.c43.tbal, self.cfg.pd7.unguarded);
        for i in 0..2 {
            let Some(d) = self.pd7.as_ref().filter(|d| d.m.on(i)) else { continue };
            let (k, size, n, meta, path) = (d.m.cfg.k[i], d.m.cfg.size[i], d.m.list_n[i], d.m.list_meta[i].clone(), d.m.cfg.list[i].clone().unwrap_or_default());
            let (p0, ps, pd) = (d.m.p0.json(pm::SPLIT + i as u8), d.m.p0.split, d.m.p0.devx);
            // the monitor's generic per-kind paper block reads <kind>_start: the paper's size and k, the failed-try fee
            self.rec(serde_json::json!({"ev": format!("presend_live_{}_start", KEYS[i]), "cfg": {"size": size, "k": k, "size_live": size, "exit": EXIT_DEF, "exits_paper": pm::EXITS, "list": path, "p": p0}, "mode": "log", "fail_fee": fail_fee,
                "wallets": n, "listed": n, "list": meta, "rival_tap": tap, "t": arbx::feeds::clock::now_ns()}));
            let live_note = if ung { " | this run is UNGUARDED: the kind can NOT go live (its holder check is its condition)" } else if !tbal { " | --presend-live-tbal is OFF: NO live window can arm (log is unaffected)" } else { "" };
            if i == 0 {
                self.line(format!("DIP62M SPLIT (arm kind \"split\"): list {n} wallets ({path}) | a listed wallet sells {:.0}-{:.0}% of its bag and keeps >= {}% of supply (token age >= {} slots) -> send slots +{}..+{}, {k} tries per slot, curve {}-{} SOL, stop under {} x the curve after the arming sale, rival gate > {} payers in {} slots{} | fill: its account <= {} of what it kept or closed, and the curve after our buy <= ref - {} x (ref - floor) | paper {:.3} SOL, exits 1 and 5 slots | LOG at the start (hot keys \"split\": off | log | live, \"split_size\", \"split_exit_slots\", and every number above: \"split_k\" ... \"split_half\"){live_note}",
                    ps.sold_lo * 100.0, ps.sold_hi * 100.0, ps.rem_min_pct, ps.age_min, ps.first, ps.last, ps.ref_lo, ps.ref_hi, ps.stop, ps.rivals_min, ps.rival_slots,
                    if tap { "" } else { " (NO rival tap: --presend-live-rival-gate is not given: NO slot is sent, in the paper and live, unless \"split_rivals_min\" is \"off\")" }, ps.half, ps.f, sol(size)));
            } else {
                self.line(format!("DIP62M DEVX (arm kind \"devx\"): list {n} devs ({path}) | a listed dev buys in the create slot and holds >= {}% of supply -> from create + its delay, {k} tries per slot until its full exit or {} slots | fill: its account <= {}% of what it bought or closed, min out = the stricter of {:.3} x the tokens on the predicted post-exit curve and THE PRICE CAP (the curve after our buy <= ref - {} x (ref - floor)) | paper {:.3} SOL, exits 1 and 5 slots | the dev itself on the blocklist does not block (\"bl\": true) | LOG at the start (hot keys \"devx\": off | log | live, \"devx_size\", \"devx_exit_slots\", and every number above: \"devx_k\" ... \"devx_delay_add\"; no live window while \"devx_f\" is off){live_note}",
                    pd.bal_min_pct, pd.window, pd.out * 100.0, pd.minout, pd.f, sol(size)));
            }
            if n == 0 { self.line(format!("DIP62M {}: the list is EMPTY: nothing can arm until the file has wallets", NAMES[i])); }
        }
    }

    /// the list files: re-read when their mtime changes (every ~10 s from the tick; `force`: now). A bad file: the old list stays
    pub(super) fn m62_list_check(&mut self, force: bool) {
        let Some(d) = self.pd7.as_mut().filter(|d| d.m.any()) else { return };
        if !force && d.m.list_at.is_some_and(|t| t.elapsed() < Duration::from_secs(10)) { return; }
        d.m.list_at = Some(Instant::now());
        for i in 0..2 {
            let Some(d) = self.pd7.as_mut() else { return };
            let Some(path) = d.m.cfg.list[i].clone() else { continue };
            let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            if !force && mt == d.m.list_mt[i] { continue; }
            d.m.list_mt[i] = mt;
            let bytes = std::fs::read(&path).map_err(|e| format!("read {path}: {e}"));
            let was = d.m.list_n[i];
            let got: std::result::Result<(usize, serde_json::Value), String> = bytes.and_then(|b| if i == 0 { split_list_parse(&b).map(|(s, m)| { let n = s.len(); d.m.core.slist = s; (n, m) }) }
                else { devx_list_parse(&b).map(|(s, m)| { let n = s.len(); d.m.core.dlist = s; (n, m) }) });
            let now = arbx::feeds::clock::now_ns();
            let ev = format!("presend_live_{}_list", KEYS[i]);
            match got {
                Ok((n, meta)) => {
                    d.m.list_n[i] = n; d.m.list_meta[i] = meta.clone();
                    if !force { d.m.reloads[i] += 1; }
                    self.rec(serde_json::json!({"ev": ev, "ok": true, "n": n, "was": was, "path": path, "list": meta, "start": force, "t": now}));
                    if !force { self.line(format!("  PRESEND LIVE {} LIST reloaded: {was} -> {n} wallets ({path})", NAMES[i])); }
                }
                Err(e) => {
                    d.m.list_errs[i] += 1;
                    self.rec(serde_json::json!({"ev": ev, "ok": false, "err": e, "kept": was, "path": path, "start": force, "t": now}));
                    self.line(format!("  PRESEND LIVE {} LIST NOT loaded ({e}): the list stays at {was} wallets", NAMES[i]));
                }
            }
        }
        // dip62q: the scorer's model file, the same way (nothing without "devx_score_model")
        if !force { self.m62q_model_check(); }
    }

    /// the control file's keys (read with the "predl7" key; nothing without a list flag; a key of a kind without its list is ignored)
    pub(super) fn m62_ctl_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        if !self.m62_on() { return; }
        // a file that is not JSON: the other readers of the same file say so; nothing changes here
        let Ok(c) = got else { return };
        let now = arbx::feeds::clock::now_ns();
        // dip62p: DEVX's quiet gate mode / logic and "devx_keep_window" (only with the DEVX list)
        if self.pd7.as_ref().is_some_and(|d| d.m.on(1)) {
            let d = self.pd7.as_mut().expect("on");
            let first = !d.m.first_done;
            let (was, was_l, was_k) = (d.m.dq, d.m.core.dq_logic, d.m.keep);
            let mut want = match c.dq { Kv::Absent => Mode::Log, Kv::Val(m) => m, Kv::Bad => was };
            if c.dq == Kv::Val(Mode::Live) { if first { d.m.dq_held = true; } if d.m.dq_held { want = Mode::Log; } } else if c.dq != Kv::Bad { d.m.dq_held = false; }
            let (logic, keep) = (match c.dq_logic { Kv::Absent => 0, Kv::Val(x) => x, Kv::Bad => was_l }, match c.keep { Kv::Absent => false, Kv::Val(x) => x, Kv::Bad => was_k });
            d.m.dq = want; d.m.keep = keep;
            d.m.core.dq_mode = match want { Mode::Off => 0, Mode::Log => 1, Mode::Live => 2 }; d.m.core.dq_logic = logic;
            if !keep { d.m.sup.clear(); }
            let held = first && c.dq == Kv::Val(Mode::Live);
            if held {
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY_DQ, "err": "held", "kept": "log", "path": path, "dip62p": true, "t": now}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip62p: \"{KEY_DQ}\": \"live\" HELD at log: it was in the control file when the run started (write \"log\", then \"live\")"));
            }
            if want != was || logic != was_l || keep != was_k {
                if let Some(d) = self.pd7.as_mut() { d.m.ctl_changes += 1; for (k, ch) in [(KEY_DQ, want != was), (KEY_DQ_MODE, logic != was_l), (KEY_KEEP, keep != was_k)] { if ch { *d.m.key_changes.entry(k).or_default() += 1; } } }
                let on_off = |b: bool| if b { "on" } else { "off" };
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62p": {KEY_DQ: want.s(), KEY_DQ_MODE: pm::DQ_LOGIC[logic as usize], KEY_KEEP: on_off(keep)},
                    "was": {"dip62p": {KEY_DQ: was.s(), KEY_DQ_MODE: pm::DQ_LOGIC[was_l as usize], KEY_KEEP: on_off(was_k)}}, "path": path, "t": now}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip62p: {KEY_DQ} {} -> {}, {KEY_DQ_MODE} {} -> {}, {KEY_KEEP} {} -> {} ({path}){}", was.s(), want.s(), pm::DQ_LOGIC[was_l as usize], pm::DQ_LOGIC[logic as usize], on_off(was_k), on_off(keep),
                    if want == Mode::Live && was != Mode::Live { " | LIVE: a DEVX slot without activity on the token is NOT sent (devx_quiet); from the next slot" } else { "" }));
            }
        }
        let (first, on, was, was_size, was_exit, size0, p0, was_p) = { let m = &mut self.pd7.as_mut().expect("on").m; let f = !m.first_done; m.first_done = true; (f, [m.on(0), m.on(1)], m.mode, m.size, m.exit, m.cfg.size, m.p0, m.core.p) };
        // the rule parameters: absent = the start value, bad = the old one; then the cross rules (a pair that breaks one: both stay)
        let mut np = was_p;
        for (i, k) in PKEYS.iter().enumerate() {
            if !on[k.kind] { continue; }
            pset(&mut np, i, match c.par[i] { Kv::Absent => pget(&p0, i), Kv::Val(v) => v, Kv::Bad => pget(&was_p, i) });
        }
        let mut errs: Vec<(&'static str, String)> = c.errs.clone();
        for (lo, hi, strict) in PCROSS {
            let (a, b) = (pget(&np, lo), pget(&np, hi));
            if !on[PKEYS[lo].kind] || (if strict { a < b } else { a <= b }) { continue; }
            // name the key that was written (both, when both were)
            for i in [lo, hi] { if c.par[i] != Kv::Absent || (c.par[lo] == Kv::Absent && c.par[hi] == Kv::Absent) { errs.push((PKEYS[i].name, format!("\"{}\" {} must be {} \"{}\" {}", PKEYS[lo].name, pjson(lo, a), if strict { "below" } else { "at or below" }, PKEYS[hi].name, pjson(hi, b)))); } }
            pset(&mut np, lo, pget(&was_p, lo)); pset(&mut np, hi, pget(&was_p, hi));
        }
        for (k, e) in &errs {
            let i = if k.starts_with("split") { 0 } else { 1 };
            if !on[i] { continue; }
            if let Some(d) = self.pd7.as_mut() { d.m.ctl_errors += 1; *d.m.key_refused.entry(*k).or_default() += 1; }
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip62m": true, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip62m: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let (mut want, mut size, mut exit) = (was, was_size, was_exit);
        for i in 0..2 {
            if !on[i] { continue; }
            let mut m = match c.mode[i] { Kv::Absent => Mode::Log, Kv::Val(m) => m, Kv::Bad => was[i] };
            let held = &mut self.pd7.as_mut().expect("on").m.held[i];
            if c.mode[i] == Kv::Val(Mode::Live) {
                if first { *held = true; }
                if *held { m = Mode::Log; }
            } else if c.mode[i] != Kv::Bad { *held = false; }
            if first && c.mode[i] == Kv::Val(Mode::Live) {
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEYS[i], "err": "held", "kept": "log", "path": path, "dip62m": true, "t": now}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip62m: \"{}\": \"live\" HELD at log: it was in the control file when the run started (write \"log\", then \"live\")", KEYS[i]));
            }
            want[i] = m;
            size[i] = match c.size[i] { Kv::Absent => size0[i], Kv::Val(n) => n, Kv::Bad => was_size[i] };
            exit[i] = match c.exit[i] { Kv::Absent => EXIT_DEF, Kv::Val(n) => n, Kv::Bad => was_exit[i] };
        }
        let pch: Vec<usize> = (0..NP).filter(|i| pget(&np, *i) != pget(&was_p, *i)).collect();
        let legacy = want != was || size != was_size || exit != was_exit;
        if !legacy && pch.is_empty() { return; }
        // a kind leaving live: its armed live windows end (open positions exit as usual); a kind going off: its rule's windows go
        let mut ends: Vec<u64> = Vec::new();
        {
            let d = self.pd7.as_mut().expect("on");
            for i in 0..2 {
                let kind = pm::SPLIT + i as u8;
                if was[i] == Mode::Live && want[i] != Mode::Live { ends.extend(d.live_ids_of(kind)); }
                if want[i] == Mode::Off && was[i] != Mode::Off { d.m.core.drop_kind(kind); d.m.notes.retain(|k, _| k.1 != kind); }
                d.m.core.on[i] = d.m.on(i) && want[i] != Mode::Off;
            }
            d.m.mode = want; d.m.size = size; d.m.exit = exit; d.m.ctl_changes += 1;
            // the parameters: a new arm takes them; the per-slot ones decide from the next slot's verdict
            d.m.core.p = np;
            // dip62p: DEVX's own CU price for the sender (0 = not set)
            if d.m.on(1) { DEVX_CU.store(if np.devx.cu_price > 0 { np.devx.cu_price + 1 } else { 0 }, Ordering::Relaxed); }
            for i in &pch { *d.m.key_changes.entry(PKEYS[*i].name).or_default() += 1; }
            for i in 0..2 {
                if want[i] != was[i] { *d.m.key_changes.entry(KEYS[i]).or_default() += 1; }
                if size[i] != was_size[i] { *d.m.key_changes.entry(KEYS_SIZE[i]).or_default() += 1; }
                if exit[i] != was_exit[i] { *d.m.key_changes.entry(KEYS_EXIT[i]).or_default() += 1; }
            }
        }
        for id in ends { self.disarm(id, "predl7_mode"); }
        // one record: the modes / sizes / exits of the configured kinds and every CHANGED parameter (new and old)
        let state = |m: &[Mode; 2], s: &[u64; 2], x: &[u64; 2], p: &pm::MParams| {
            let mut j = serde_json::Map::new();
            for i in 0..2 { if on[i] { j.insert(KEYS[i].into(), m[i].s().into()); j.insert(KEYS_SIZE[i].into(), sol(s[i]).into()); j.insert(KEYS_EXIT[i].into(), x[i].into()); } }
            for i in &pch { j.insert(PKEYS[*i].name.into(), pjson(*i, pget(p, *i))); }
            serde_json::Value::Object(j)
        };
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62m": state(&want, &size, &exit, &np), "was": {"dip62m": state(&was, &was_size, &was_exit, &was_p)}, "path": path, "t": now}));
        let part = |i: usize| format!("{} {} -> {}, {} {} -> {} SOL, {} {} -> {}", KEYS[i], was[i].s(), want[i].s(), KEYS_SIZE[i], sol(was_size[i]), sol(size[i]), KEYS_EXIT[i], was_exit[i], exit[i]);
        let mut parts: Vec<String> = if legacy { (0..2).filter(|i| on[*i]).map(part).collect() } else { Vec::new() };
        if !pch.is_empty() {
            parts.push(format!("parameters: {} | arm-time ones hold for windows ARMED FROM NOW ON (an armed window keeps the parameters of its arm){}", pch.iter().map(|i| format!("{} {} -> {}", PKEYS[*i].name, pjson(*i, pget(&was_p, *i)), pjson(*i, pget(&np, *i)))).collect::<Vec<_>>().join(", "),
                if pch.iter().any(|i| PSLOT.contains(i)) { "; the ref band / stop / rival gate from the next slot's verdict of every armed window" } else { "" }));
        }
        if pch.contains(&P_CU) { self.line(format!("  PRESEND LIVE LEDGER MODES dip62p: *** devx_cu_price {} -> {} micro-lamports per CU: DEVX tries on FEE-TIER leaders are signed with it from now on (0 = the run's price; other leaders and other arms: unchanged) ***", was_p.devx.cu_price, np.devx.cu_price)); }
        self.line(format!("  PRESEND LIVE LEDGER MODES dip62m: {} ({path}){}{}", parts.join(" | "),
            if (0..2).any(|i| want[i] == Mode::Live && was[i] != Mode::Live) { " | LIVE: real PD7-style windows for the live kind(s), with the kind's price limit and the on-chain holder check" } else { "" },
            if on[1] && want[1] == Mode::Live && !(np.devx.f > 0.0) { " | \"devx_f\" is OFF while devx is live: NO live DEVX window arms (live_skip devx_cap_off) until the cap is on" } else { "" }));
    }

    /// the "predl7" key went off: the rule's feed stops, so every SPLIT / DEVX window goes (live ones end "predl7_mode")
    pub(super) fn m62_pd7_off(&mut self) {
        let Some(d) = self.pd7.as_mut().filter(|d| d.m.any()) else { return };
        let mut ids = d.live_ids_of(pm::SPLIT); ids.extend(d.live_ids_of(pm::DEVX));
        d.m.core.drop_kind(pm::SPLIT); d.m.core.drop_kind(pm::DEVX);
        d.m.core.ev.clear();
        d.m.notes.clear();
        for id in ids { self.disarm(id, "predl7_mode"); }
    }

    /// A NEW SLOT on the executed feed (before its first trade reaches the rules): every armed window's verdict for it
    pub(super) fn m62_clock(&mut self, slot: u64, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let evs = {
            let rg = self.rg49.as_ref();
            let Some(d) = self.pd7.as_mut() else { return };
            // the cap: a position of the PD7 family is open (no try of any of its kinds)
            let cap_open = self.pos.values().any(|p| d.is_win(p.w));
            let rs = d.m.core.p.split.rival_slots;
            // dip62p: the quiet gate's B: the rival payers with failed buys in slots s - qn2 ..= s - 1 (None: no tap)
            if d.m.core.dq_mode != 0 { let n2 = d.m.core.p.devx.qn2; let v: Vec<(Pk, Option<u32>)> = d.m.core.devx_mints().into_iter().map(|m| (m, rg.map(|r| r.mints.get(&m).map_or(0, |x| x.rivals(slot, n2))))).collect(); d.m.core.dq_b = v.into_iter().collect(); }
            d.m.core.clock(slot, cap_open, &|m: &Pk, s: u64| rg.map(|r| r.mints.get(m).map_or(0, |x| x.rivals(s.saturating_sub(1), rs))));
            d.m.core.take()
        };
        for ev in evs { self.m62_event(ev, arbx::feeds::clock::now_ns(), launch_of, reactive_open); }
        // dip62p "devx_keep_window": a live DEVX window that a T2 / other arm took over is armed again once the token is free (no window,
        // no position of ours on it) while its rule's window is still open; every rule of a first arm applies again (m62_go)
        let sup: Vec<Pk> = self.pd7.as_ref().map(|d| d.m.sup.iter().copied().collect()).unwrap_or_default();
        for mint in sup {
            let Some(d) = self.pd7.as_mut() else { return };
            if d.m.core.window(&mint, pm::DEVX).is_none() || d.m.mode[1] != Mode::Live { d.m.sup.remove(&mint); continue; }
            if self.armed.contains_key(&mint) || self.pos.contains_key(&mint) || self.quiet.get(&mint).is_some_and(|&q| q >= self.sh.cur_slot()) { continue; }
            self.m62_go(mint, pm::DEVX, launch_of, reactive_open);
            if let Some(d) = self.pd7.as_mut() { if d.m.by_key.get(&(mint, pm::DEVX)).is_some_and(|id| d.wins.contains_key(id)) { d.m.sup.remove(&mint); d.m.q_rearm += 1; } }
        }
    }

    /// ONE TRADE (after PD7's own rule took it: the balances are its book's)
    pub(super) fn m62_trade(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, e: &arbx::dip::TradeEvent, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let evs = {
            let Some(d) = self.pd7.as_mut() else { return };
            if !d.m.any() { return; }
            let Some(launch) = d.core.launch_of(&e.mint) else { return };
            if a.slot as i64 - launch.0 as i64 > p7::TRACK_AGE { return; }
            let Some((_, b1)) = d.core.latest(&e.mint, &e.user) else { return };
            let b0 = if e.buy { b1 - e.tok as f64 } else { b1 + e.tok as f64 };
            // did this tx close the seller's token account: its post balances carry no entry of the wallet on this mint
            let closed = if !e.buy && d.m.core.watching(&e.mint, &e.user) { self.tb62.as_ref().map(|v| !v.iter().any(|t| t.mint == e.mint && t.owner == e.user)) } else { None };
            let armed = d.core.holder_armed(&e.mint, &e.user);
            d.m.core.trade(&p7::Tr { s: a.slot, i: x.index as u32, bt: a.t_rx / 1_000_000_000, mint: e.mint, user: e.user, buy: e.buy, sol: e.sol as f64, tok: e.tok as f64, vsol: e.vsol as f64, plain: false, sig: p7::Sig::Raw(&a.tx.sig) },
                e.vtok, arbx::presend::fee_rate(e.fbps, e.cbps), b0, b1, launch, armed, closed);
            if d.m.core.ev.is_empty() { return; }
            d.m.core.take()
        };
        for ev in evs { self.m62_event(ev, a.t_rx, launch_of, reactive_open); }
    }

    fn m62_event(&mut self, ev: pm::MEv, t: u64, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        match ev {
            pm::MEv::Arm(a) => self.m62_arm(*a, t, launch_of),
            pm::MEv::Go { mint, kind } => self.m62_go(mint, kind, launch_of, reactive_open),
            pm::MEv::Slot { mint, kind, reference, bal, why, stop, .. } => {
                let Some(d) = self.pd7.as_ref() else { return };
                let Some(&id) = d.m.by_key.get(&(mint, kind)) else { return };
                if !d.wins.contains_key(&id) { return; }
                // the stop rule: the window ends for good
                if stop { self.disarm(id, "split_stop"); return; }
                if let Some(p) = self.sh.wins.lock().unwrap().iter_mut().find(|s| s.id == id).and_then(|s| s.pd7.as_mut()) {
                    p.ref_vsol = reference; p.bal = bal;
                    if let Some(m) = p.m.as_mut() { m.wh = live_wh(why); }
                }
            }
            pm::MEv::Bought { mint, kind, bought } => {
                let Some(&id) = self.pd7.as_ref().and_then(|d| d.m.by_key.get(&(mint, kind))) else { return };
                if let Some(p) = self.sh.wins.lock().unwrap().iter_mut().find(|s| s.id == id).and_then(|s| s.pd7.as_mut()) {
                    // the ceiling's fraction is the window's own (its arm's devx_out)
                    let out = p.m.as_ref().map_or(pm::DParams::DEFAULT.out, |m| m.p.devx.out);
                    if let Some(h) = p.hold.as_mut() { h.1 = pm::devx_ceiling(bought, out); }
                }
            }
            pm::MEv::Sale { mint, kind, .. } => {
                // the wallet's qualifying sale: the tries built so far decide; the sender stops 30 ms later (PD7's "holder down to
                // half" stop), the tick ends the window then
                let Some(d) = self.pd7.as_mut() else { return };
                let Some(&id) = d.m.by_key.get(&(mint, kind)) else { return };
                if let Some(w) = d.wins.get_mut(&id) { if w.stop.is_none() { w.stop = Some("holder_dumped"); } }
                if let Some(w) = self.wins.get_mut(&id) { if w.stop_at.is_none() { w.stop_at = Some(Instant::now() + Duration::from_millis(WHALE_SELL_MS)); } }
                let stop_ns = arbx::fast::mono_ns() + WHALE_SELL_MS * 1_000_000;
                if let Some(s) = self.sh.wins.lock().unwrap().iter_mut().find(|s| s.id == id) { s.stop_ns = s.stop_ns.min(stop_ns); }
            }
            pm::MEv::Result(r) => self.m62_result(*r),
        }
    }

    /// AN ARM of a rule: its record (the live window, if any, arms at the first send slot: m62_go)
    fn m62_arm(&mut self, a: pm::MArm, t: u64, launch_of: &dyn Fn(&Pk) -> Option<Launch>) {
        let i = pm::ix(a.kind);
        let Some(d) = self.pd7.as_ref() else { return };
        let (mode, k, size, size_live) = (d.m.mode[i], a.k(), d.m.cfg.size[i], d.m.size[i]);
        if mode == Mode::Off { return; }
        // the overlap: the window another arm kind holds on this token now, a position of ours open on it
        let label = |me: &PsLive, id: u64| if me.rearm_w(id) { "rearm" } else if me.pd7_w(id) { me.pd7_kind(id) } else if me.wd_win(id).is_some() { "wide" } else { "t2" };
        let other = self.armed.get(&a.mint).map(|id| label(self, *id));
        let pos_other = self.pos.get(&a.mint).map(|p| label(self, p.w));
        let launch = launch_of(&a.mint);
        let bl = self.bl_listed(&a.wallet);
        let rivals = self.rg49.as_ref().map(|r| r.mints.get(&a.mint).map_or(0, |x| x.rivals(a.sa + 1, a.p.split.rival_slots)));
        let pct = |x: f64| (x / pl::SUPPLY * 1e4).round() / 100.0;
        let mut r = serde_json::json!({"ev": format!("presend_live_{}_arm", KEYS[i]), "mode": mode.s(), "kind": KEYS[i], "mint": b58(&a.mint), "wallet": b58(&a.wallet), "holder": b58(&a.wallet), "slot": a.sa, "idx": a.idx, "t": t,
            "age": a.age, "curve_before": sol6(a.vs_pre), "curve": sol6(a.vs), "ceiling": a.ceiling(), "window": {"first_slot": a.first, "last_slot": a.last}, "k": k, "size": size,
            "launch": psrearm::launch_refusal(launch.as_ref(), self.allow_holder), "armed_other": other, "pos_other": pos_other, "rivals": rivals, "creator": a.creator, "p": a.p.json(a.kind)});
        if a.kind == pm::SPLIT {
            let floor = pm::split_floor(a.vs, a.rem, p7::K);
            r["holder_before"] = a.b0.into(); r["rem"] = a.rem.into(); r["rem_pct"] = pct(a.rem).into(); r["sold"] = ((a.sold() * 1e4).round() / 1e4).into();
            r["stop_curve"] = sol6(a.p.split.stop * a.vs).into(); r["ref"] = sol6(a.vs).into(); r["floor"] = sol6(floor).into(); r["limit"] = sol6(pm::split_limit(a.vs, floor, a.p.split.f)).into();
        } else {
            let vpost = p7::floor_of(a.vs, a.rem);
            r["create_slot"] = a.sa.into(); r["bought"] = a.rem.into(); r["bought_pct"] = pct(a.rem).into(); r["delay"] = a.delay.into();
            // the two bounds on the curve now (indicative: the tries sign on each slot's own reference): the cap's limit and which binds
            r["ref"] = sol6(a.vs).into(); r["floor"] = sol6(vpost).into();
            Self::m62_bounds(&mut r, a.vs, p7::K, a.rem, size, p7::FEE, &a.p.devx);
        }
        if bl { r["bl"] = true.into(); }
        if size_live != size { r["size_live"] = size_live.into(); }
        self.rec(r);
        if let Some(d) = self.pd7.as_mut() {
            let s = &mut d.m.st[i];
            s.arms += 1;
            if let Some(o) = other { *s.other.entry(o).or_default() += 1; }
            if pos_other.is_some() { s.pos_other += 1; }
            if bl { s.bl += 1; }
            if d.m.notes.len() > 4096 { d.m.notes.clear(); }
            d.m.notes.insert((a.mint, a.kind), MNote { mode, live_w: None, live_skip: None, other, pos_other, bl, size_live });
        }
        let what = if a.kind == pm::SPLIT { format!("sold {:.1}% of its bag, keeps {:.2}% of supply", a.sold() * 100.0, a.rem / pl::SUPPLY * 100.0) }
            else { format!("bought {:.2}% of supply in the create slot{}, delay {} slot(s)", a.rem / pl::SUPPLY * 100.0, if a.creator { " (the creator)" } else { "" }, a.delay) };
        self.line(format!("  PRESEND LIVE {} WOULD-ARM {} wallet {} {what} | age {} | curve {:.2} SOL | send slots {}..{} | {k} tries/slot, {:.3} SOL{}{}", NAMES[i], b58(&a.mint), &b58(&a.wallet)[..8], a.age, a.vs / 1e9, a.first, a.last, sol(size_live),
            if bl { " | the wallet is on the blocklist" } else { "" }, if mode == Mode::Live { " | live: the window arms at its first send slot" } else { " | log: nothing sent" }));
    }

    /// THE FIRST SEND SLOT of an armed window: in live mode a real window when no global rule blocks it
    fn m62_go(&mut self, mint: Pk, kind: u8, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let i = pm::ix(kind);
        let Some(d) = self.pd7.as_mut() else { return };
        d.m.st[i].went += 1;
        // live only when the kind was live at the arm and still is
        if d.m.mode[i] != Mode::Live || d.m.notes.get(&(mint, kind)).is_none_or(|n| n.mode != Mode::Live) { return; }
        let Some((arm, reference, bal, cur)) = d.m.core.window(&mint, kind).map(|(a, r, b, c)| (a.clone(), r, b, c)) else { return };
        let launch = launch_of(&mint);
        // DEVX: never a live window without the price cap (its window was armed while "devx_f" was off)
        let cap_off = kind == pm::DEVX && !(arm.p.devx.f > 0.0);
        let (live_w, live_skip) = match if cap_off { Some("devx_cap_off") } else { self.pd7_live_block_k(&mint, &arm.wallet, bal, launch.as_ref(), reactive_open, kind) } {
            Some(why) => (None, Some(why)),
            None => (Some(self.m62_arm_live(&arm, reference, bal, cur, launch.expect("checked: a launch refusal otherwise"))), None),
        };
        let slot = self.pd7.as_ref().map_or(0, |d| d.m.core.cur);
        let mut bl = false;
        if let Some(d) = self.pd7.as_mut() {
            if let Some(w) = live_skip { *d.m.st[i].live_skips.entry(w).or_default() += 1; }
            if let Some(n) = d.m.notes.get_mut(&(mint, kind)) { n.live_w = live_w; n.live_skip = live_skip; bl = n.bl; }
        }
        let mut r = serde_json::json!({"ev": format!("presend_live_{}_go", KEYS[i]), "kind": KEYS[i], "mint": b58(&mint), "wallet": b58(&arm.wallet), "arm_slot": arm.sa, "slot": slot, "ref": sol6(reference), "holder_bal": bal,
            "ceiling": arm.ceiling(), "t": arbx::feeds::clock::now_ns()});
        if let Some(w) = live_w { r["w"] = w.into(); }
        if let Some(w) = live_skip { r["live_skip"] = w.into(); }
        if bl { r["bl"] = true.into(); }
        // the limit the first tries sign on: SPLIT's cap; DEVX's two bounds (the cap's limit state, which binds)
        let (kk, spend) = (cur.0 as f64 * cur.1 as f64, self.pd7.as_ref().map_or(0, |d| d.m.size[i]));
        if kind == pm::SPLIT { let floor = pm::split_floor(reference, arm.rem, kk); r["floor"] = sol6(floor).into(); r["limit"] = sol6(pm::split_limit(reference, floor, arm.p.split.f)).into(); }
        else { r["floor"] = sol6(kk / (kk / reference + bal)).into(); Self::m62_bounds(&mut r, reference, kk, bal, spend, cur.2, &arm.p.devx); }
        r["p"] = arm.p.json(kind);
        self.rec(r);
        self.line(match (live_w, live_skip) {
            (Some(w), _) => format!("  PRESEND LIVE {} ARM w{w} {} wallet {} | ceiling {} raw | until slot {}{}", NAMES[i], b58(&mint), &b58(&arm.wallet)[..8], arm.ceiling(), arm.last, if bl { " | the wallet is on the blocklist (not a block for this kind)" } else { "" }),
            (_, why) => format!("  PRESEND LIVE {} NOT armed live {} wallet {}: {}", NAMES[i], b58(&mint), &b58(&arm.wallet)[..8], why.unwrap_or("?")),
        });
    }

    /// a record's DEVX bounds: "limit" (the cap: the curve our buy may end at; null = off), "limit_state" (the curve before our buy
    /// there), "min_out", "min_out_minout" (the minout rule's alone), "binding" ("cap" | "minout")
    fn m62_bounds(r: &mut serde_json::Value, reference: f64, k: f64, bal: f64, spend: u64, fr: f64, p: &pm::DParams) {
        match pm::devx_bounds(reference, k, bal, spend, fr, p) {
            Ok(b) => { r["limit"] = b.cap.map(|c| sol6(c.0)).into(); r["limit_state"] = b.cap.map(|c| sol6(c.1)).into(); r["min_out"] = b.q.into(); r["min_out_minout"] = b.q_minout.into(); r["binding"] = b.binding.into(); }
            Err(e) => { r["limit"] = serde_json::Value::Null; r["binding"] = e.into(); }
        }
    }

    /// ARM a live SPLIT / DEVX window now (as pd7_arm_live: a PD7 window on the sender, with the kind's own limit, size, k and ceiling)
    fn m62_arm_live(&mut self, arm: &pm::MArm, reference: f64, bal: f64, cur: (u64, u64, f64, u64, u32), launch: Launch) -> u64 {
        let (mint, wallet, kind) = (arm.mint, arm.wallet, arm.kind);
        let i = pm::ix(kind);
        // an armed BT / WF1 window on the token ends "superseded" (nothing without their flags), as for any PD7 arm
        self.bt_take_over(&mint);
        self.wf1l_take_over(&mint);
        self.wid += 1;
        let id = self.wid;
        let st_ns = arbx::fast::mono_ns();
        let slot_ns = arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000;
        let acct = self.pd7_acct(&mint, &wallet, bal);
        // the per-send blocklist: a DEVX window's dev is not counted
        let blk = if kind == pm::DEVX { self.bl_send_hit_except(&mint, &wallet) } else { self.bl_send_hit(&mint) };
        let g43 = self.g43_set(&mint);
        let d = self.pd7.as_mut().expect("live arm with the rule on");
        let (k, spend, cap) = (arm.k() as u64, d.m.size[i], d.cap.clone());
        let hold = acct.map(|x| (x, arm.ceiling()));
        let en_slot = arm.last;
        d.wins.insert(id, LiveW { mint, holder: wallet, arm_slot: arm.sa, en_slot, stop: None, bp: None, acct: hold.map(|h| h.0), var: kind });
        d.m.by_key.insert((mint, kind), id);
        d.note_id(id, wallet, arm.sa, spend, kind);
        d.m.st[i].live_windows += 1;
        self.launches.insert(mint, launch.clone());
        // no T2 / re-arm filter state, no PD7 group gate, no PD7 rival gate copy (SPLIT's own rival rule is the main loop's verdict
        // per slot: MW.wh); the window starts WITHHELD until its first slot's verdict is set (the Slot event right after this)
        self.sh.wins.lock().unwrap().push(SWin { id, mint, launch, st_ns, stop_ns: u64::MAX, en_slot, vsol: cur.0, vtok: cur.1, fr: cur.2, pos: (cur.3, cur.4, 0), pace: pl::Pace::with_front(st_ns, k, slot_ns, None), n: 0, done: false,
            spend, rearm: false, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk, bd: None, g43, p46: None, rfl: Default::default(), rg: Default::default(),
            pd7: Some(Pd7W { ref_vsol: reference, bal, cap, hold, grp: Default::default(), rv: Default::default(), var: kind, m: Some(MW { kind, rem: arm.rem, wh: Some("m62_wait"), p: arm.p }), h: None }), mh1: None, bt: None, wf1: None });
        self.armed.insert(mint, id);
        self.f47_arm(id);
        self.tapes.entry(mint).or_insert_with(|| (VecDeque::new(), 0));
        self.wins.insert(id, Win { id, mint, whale: wallet, trig_slot: arm.sa, en_slot, armed_at: Instant::now(), stop_at: None, sent: 0, resolved: 0, unseen: 0,
            last_deadline: 0, disarmed: None, filled: false, checked: false, quiet: 0, qj: None, qkey: None, q_others: None, dl: None, excl: Vec::new() });
        id
    }

    /// a window of a rule ended: its result record (the slots, the sale, the paper), the counters
    fn m62_result(&mut self, r: pm::MRes) {
        let fail_fee = self.cfg.fail_fee();
        let (kind, i) = (r.arm.kind, pm::ix(r.arm.kind));
        let Some(d) = self.pd7.as_mut() else { return };
        // an arm made while the kind was off left no note: nothing
        let Some(note) = d.m.notes.remove(&(r.arm.mint, kind)) else { return };
        // a live window still armed for it ends here (the rule's stop / the window's last slot; a sale's own stop is the 30 ms one)
        let live = d.m.by_key.get(&(r.arm.mint, kind)).copied().filter(|id| d.wins.contains_key(id)).filter(|_| r.result != "sale");
        let (k, size) = (r.arm.k(), d.m.cfg.size[i]);
        let tries = r.tries();
        let s = &mut d.m.st[i];
        *s.results.entry(r.result).or_default() += 1;
        s.tries += tries; s.sent_slots += r.sent_slots(); s.slots += r.slots.len() as u64;
        for x in r.slots.iter().filter(|x| x.tries == 0) { *s.withheld.entry(x.why.unwrap_or("?")).or_default() += 1; }
        if let Some(sale) = &r.sale {
            s.sales += 1;
            if sale.why.is_none() { s.sales_sent += 1; }
            s.closed[match sale.closed { Some(true) => 0, Some(false) => 1, None => 2 }] += 1;
        }
        for xi in 0..2 { if let Some(c) = r.cell(xi, 10).filter(|c| c.fill) { s.paper_n[xi] += 1; s.paper[xi][0] += c.pnl[0]; s.paper[xi][1] += c.pnl[1]; } }
        if kind == pm::DEVX && r.dq_mode != 0 {
            let m = &mut d.m;
            m.q_win += 1;
            let (pass, fail) = (r.dq.iter().filter(|q| q.1).count() as u64, r.dq.iter().filter(|q| !q.1).count() as u64);
            m.q_pass += pass; m.q_fail += fail; m.q_saved += fail * k as u64;
            m.q_wh += r.slots.iter().filter(|x| x.why == Some("devx_quiet")).count() as u64;
            if let (Some(sale), Some(c)) = (&r.sale, r.cell(0, 10).filter(|c| c.fill)) { if let Some(q) = r.dq.iter().find(|q| q.0 == sale.s) { let b = &mut m.q_paper[if q.1 { 0 } else { 1 }]; b.0 += 1; b.1 += c.pnl[0]; } }
        }
        // dip62q: the scorer's counters; its record part names the model (nothing while "devx_score" is off)
        if kind == pm::DEVX { d.m.q.on_result(&r); }
        let sc_model = (kind == pm::DEVX && r.sc_mode != 0).then(|| (d.m.q.model_meta["id"].clone(), d.m.q.model_meta["theta"].clone()));
        let s = &mut d.m.st[i];
        let mut j = r.json();
        if let Some((id, theta)) = sc_model { j["score"]["model"] = id; j["score"]["theta"] = theta; }
        j["ev"] = format!("presend_live_{}_result", KEYS[i]).into();
        j["mode"] = note.mode.s().into();
        j["k"] = k.into(); j["size"] = size.into();
        if note.size_live != size { j["size_live"] = note.size_live.into(); }
        // the tries the window sends at k per sent slot, and what they cost when every one lands and fails
        j["tries"] = tries.into(); j["try_fee"] = fail_fee.into(); j["try_cost"] = (tries as f64 * fail_fee as f64 / 1e9).into();
        j["t"] = arbx::feeds::clock::now_ns().into();
        if let Some(w) = note.live_w { j["w"] = w.into(); }
        if let Some(w) = note.live_skip { j["live_skip"] = w.into(); }
        if let Some(o) = note.other { j["armed_other"] = o.into(); }
        if let Some(o) = note.pos_other { j["pos_other"] = o.into(); }
        if note.bl { j["bl"] = true.into(); }
        let c10 = [r.cell(0, 10).cloned(), r.cell(1, 10).cloned()];
        let l = format!("  PRESEND LIVE {} RESULT {} wallet {} {}: {} sent slot(s) of {}, {tries} tries{}", NAMES[i], b58(&r.arm.mint), &b58(&r.arm.wallet)[..8], r.result, r.sent_slots(), r.slots.len(),
            match (&r.sale, &c10[0], &c10[1]) {
                (Some(sale), Some(c), c5) if c.fill => format!(" | sale slot {} ({}) | paper row 10: fill place {} {:+.4} SOL (x0.8 {:+.4}), 5-slot exit {}", sale.s, match sale.closed { Some(true) => "account closed", Some(false) => "account open", None => "close not known" },
                    c.place, c.pnl[0], c.pnl[1], c5.as_ref().filter(|c| c.fill).map_or("no fill".to_string(), |c| format!("{:+.4}", c.pnl[0]))),
                (Some(sale), Some(c), _) => format!(" | sale slot {} ({}) | paper row 10: no fill ({})", sale.s, match sale.closed { Some(true) => "account closed", Some(false) => "account open", None => "close not known" }, c.why),
                (Some(sale), None, _) => format!(" | sale slot {}", sale.s),
                _ => String::new() });
        self.rec(j);
        self.line(l);
        if let Some(id) = live { self.disarm(id, if r.result == "stop" { "split_stop" } else { "expired" }); }
        if let Some(d) = self.pd7.as_mut() { if d.m.by_key.get(&(r.arm.mint, kind)).is_some_and(|id| !d.wins.contains_key(id)) { d.m.by_key.remove(&(r.arm.mint, kind)); } }
    }

    /// the run's end: the windows still open and the papers still waiting get their records (nothing without a list flag)
    pub(super) fn m62_flush_end(&mut self) {
        let Some(d) = self.pd7.as_mut().filter(|d| d.m.any()) else { return };
        d.m.core.finish();
        for ev in d.m.core.take() { if let pm::MEv::Result(r) = ev { self.m62_result(*r); } }
    }

    /// the filter state's part (empty without a list flag: dip62l's state, its hash unchanged)
    pub(super) fn m62_fs(&self) -> Vec<(&'static str, serde_json::Value)> {
        let Some(d) = self.pd7.as_ref().filter(|d| d.m.any()) else { return Vec::new() };
        let mut v = Vec::new();
        for i in 0..2 { if d.m.on(i) { v.push((KEYS[i], d.m.mode[i].s().into())); v.push((KEYS_SIZE[i], sol(d.m.size[i]).into())); v.push((KEYS_EXIT[i], d.m.exit[i].into())); } }
        // every rule parameter of a configured kind
        for (j, k) in PKEYS.iter().enumerate() { if d.m.on(k.kind) { v.push((k.name, pjson(j, pget(&d.m.core.p, j)))); } }
        // dip62p
        if d.m.on(1) { v.push((KEY_DQ, d.m.dq.s().into())); v.push((KEY_DQ_MODE, pm::DQ_LOGIC[d.m.core.dq_logic as usize].into())); v.push((KEY_KEEP, (if d.m.keep { "on" } else { "off" }).into())); }
        v
    }
    /// the 60 s status line's part ("" without a list flag)
    pub(super) fn m62_status(&self) -> String {
        let Some(d) = self.pd7.as_ref().filter(|d| d.m.any()) else { return String::new() };
        let m = &d.m;
        let fee = self.cfg.fail_fee() as f64 / 1e9;
        let one = |i: usize| { let s = &m.st[i]; format!("{} {}{}: list {} (reloads {}{}), size {:.3} SOL, exit {} | arms {} (armed now {}, went {}) results {{{}}} | would-send {} tries over {} of {} slots ({:.4} SOL) withheld {{{}}} | sales {} (in a sent slot {}; closed {} / open {} / ? {}) | paper row 10: 1-slot {} fills {:+.4} (x0.8 {:+.4}), 5-slot {} fills {:+.4} (x0.8 {:+.4}) | overlap at the arm: windows {{{}}} positions {}{} | live windows {} fills {} skips {{{}}} ends {{{}}}{}",
            NAMES[i], m.mode[i].s().to_uppercase(), if m.held[i] { " (live HELD)" } else { "" }, m.list_n[i], m.reloads[i], if m.list_errs[i] > 0 { format!(", list errors {}", m.list_errs[i]) } else { String::new() }, sol(m.size[i]), m.exit[i],
            s.arms, m.core.armed_now(pm::SPLIT + i as u8), s.went, sorted(&s.results), s.tries, s.sent_slots, s.slots, s.tries as f64 * fee, sorted(&s.withheld), s.sales, s.sales_sent, s.closed[0], s.closed[1], s.closed[2],
            s.paper_n[0], s.paper[0][0], s.paper[0][1], s.paper_n[1], s.paper[1][0], s.paper[1][1], sorted(&s.other), s.pos_other, if s.bl > 0 { format!(", wallet on the blocklist {}", s.bl) } else { String::new() },
            s.live_windows, s.live_fills, sorted(&s.live_skips), sorted(&s.live_ends), { let nd = m.non_default(i); if nd.is_empty() { String::new() } else { format!(" | parameters not default: {nd}") } }) };
        let q = if m.on(1) { format!(" | DX QUIET {}{} ({}: A >= {} in {} slots, B >= {} in {} slots{}): windows {}, slots passed {} / failed {} (withheld {}), tries saved {}, paper row 10 exit slot passing {} fills {:+.4} / failing {} fills {:+.4} | keep_window {} (superseded {}, re-armed {}){}",
            m.dq.s().to_uppercase(), if m.dq_held { " (live HELD)" } else { "" }, pm::DQ_LOGIC[m.core.dq_logic as usize], m.core.p.devx.qt1, m.core.p.devx.qn1, m.core.p.devx.qt2, m.core.p.devx.qn2, if m.core.p.devx.qt3 > 0 { format!(", C >= {}", m.core.p.devx.qt3) } else { String::new() },
            m.q_win, m.q_pass, m.q_fail, m.q_wh, m.q_saved, m.q_paper[0].0, m.q_paper[0].1, m.q_paper[1].0, m.q_paper[1].1, if m.keep { "on" } else { "off" }, m.q_sup, m.q_rearm,
            if m.core.p.devx.cu_price > 0 { format!(" | devx_cu_price {}", m.core.p.devx.cu_price) } else { String::new() }) } else { String::new() };
        format!(" | DIP62M {}{}{q}", (0..2).filter(|i| m.on(*i)).map(one).collect::<Vec<_>>().join(" | "), if m.ctl_errors > 0 { format!(" (control errors {})", m.ctl_errors) } else { String::new() })
    }
    /// run_end's part (None without a list flag)
    pub(super) fn m62_finish(&self) -> Option<serde_json::Value> {
        let d = self.pd7.as_ref().filter(|d| d.m.any())?;
        let m = &d.m;
        let fee = self.cfg.fail_fee();
        let mut j = serde_json::json!({"cfg": m.cfg.json(), "rival_tap": self.rg49.is_some(), "ctl_changes": m.ctl_changes, "ctl_errors": m.ctl_errors, "split_refused": map_json(&m.core.refused), "key_changes": map_json(&m.key_changes), "key_refused": map_json(&m.key_refused)});
        for i in 0..2 {
            if !m.on(i) { continue; }
            let s = &m.st[i];
            j[KEYS[i]] = serde_json::json!({"params": m.params_json(i), "mode": m.mode[i].s(), "held": m.held[i], "size": m.size[i], "exit_slots": m.exit[i], "list_n": m.list_n[i], "list": m.list_meta[i], "reloads": m.reloads[i], "list_errs": m.list_errs[i],
                "arms": s.arms, "went": s.went, "results": map_json(&s.results), "tries": s.tries, "sent_slots": s.sent_slots, "slots": s.slots, "withheld": map_json(&s.withheld), "try_fee": fee, "try_cost": s.tries as f64 * fee as f64 / 1e9,
                "sales": s.sales, "sales_sent": s.sales_sent, "sale_closed": {"closed": s.closed[0], "open": s.closed[1], "unknown": s.closed[2]},
                "paper_row10": {"size": m.cfg.size[i], "exit1": {"fills": s.paper_n[0], "x1.0": s.paper[0][0], "x0.8": s.paper[0][1]}, "exit5": {"fills": s.paper_n[1], "x1.0": s.paper[1][0], "x0.8": s.paper[1][1]}},
                "overlap": {"armed_other": map_json(&s.other), "pos_other": s.pos_other, "blocklisted_wallet": s.bl},
                "live_windows": s.live_windows, "live_fills": s.live_fills, "live_skips": map_json(&s.live_skips), "live_ends": map_json(&s.live_ends)});
        }
        if m.on(1) { j["devx_quiet"] = serde_json::json!({"mode": m.dq.s(), "held": m.dq_held, "logic": pm::DQ_LOGIC[m.core.dq_logic as usize], "windows": m.q_win, "slots_pass": m.q_pass, "slots_fail": m.q_fail, "slots_withheld": m.q_wh, "tries_saved": m.q_saved,
            "paper_row10_pass": {"fills": m.q_paper[0].0, "x1.0": m.q_paper[0].1}, "paper_row10_fail": {"fills": m.q_paper[1].0, "x1.0": m.q_paper[1].1}, "keep_window": m.keep, "superseded": m.q_sup, "rearmed": m.q_rearm, "cu_price": m.core.p.devx.cu_price}); }
        Some(j)
    }
}
