// =====================================================================================================================
// dip112 SWEEP ("sw1"): THE KEYS of the ledger control file (pure: a file's bytes and the values in force -> the new values and what was refused). What the arm does:
// ps113_sw1.rs (names, paper, the log), ps114_sw1live.rs (sending). Every key is read every 10 s in a running engine, on log as well as live, each on its own; a value
// that is refused leaves the one in force; an absent key = its default.
//   sw1                 off | log | live   absent = off
//   WHAT IT NAMES       sw1_model + sw1_model_sha256 (SW1M: the forests, the landing patterns, the study's rule) · sw1_state + sw1_state_sha256 (SW1S: the sellers' records) ·
//                       sw1_state_from newest | files (its own save may be the start file if it is newer) · sw1_max_age_h 24 · sw1_save (a path prefix) · sw1_save_min 30 ·
//                       sw1_grace_ms 10 · sw1_ours [more wallets of ours]
//   THE RULE            sw1_chance and sw1_worth (the two bars; worth in 0.001 SOL) · sw1_late 0 | 1 (a coin-slot's tries are good for so many slots more) · sw1_quiet ·
//                       sw1_cap (sold after so many slots without a buy of others, so many slots after ours at the latest): each a number, or "model" (the default: what the
//                       model file says: 0.02 / 5 / 1 / 1 / 6) · sw1_limit 0.08 (the price this much lower than at the end of s-2) · sw1_share 0.501 (his account at most
//                       this part of what it was)
//   MONEY               sw1_size (SOL a buy) · sw1_loss (SOL) · sw1_fees (SOL of failed tries) · sw1_buys: all four must be WRITTEN for "live"; the last three may be "off"
//                       · sw1_loss_from sum | peak
//   ITS TRIES           sw1_tries 8 (a coin-slot's, never more whatever a send plan says) · sw1_start_ms 160 · sw1_gap_ms 0 · sw1_cu_price 0 (the run's) · sw1_gbx 0 | 1 | 2 (so
//                       many copies a slot through GBX, only while GBX itself runs) · sw1_plan_cell auto | sl1 | off · sw1_blocklist live | log
//   ITS PLACE           sw1_wait_ms 60 (a coin-slot waits at most this long for SELLER's word, while SELLER is live) · sw1_ra_look skip | try · sw1_yield ra | own ·
//                       sw1_inflight free | wait · sw1_give_way true | false | 0..13
// =====================================================================================================================
use super::ps111_keys::Fl;
use super::ps55_mh1::{Kv, M3};
use super::*;
use arbx::seller::two::load::{GW_FALSE, GW_TRUE};
use arbx::seller_live::{CapKeys, OFF};
use arbx::sweep::{book::Set, model::Rule};
use std::collections::BTreeMap;

pub const K_MODE: &str = "sw1";
pub const KEYS: [&str; 34] = ["sw1_model", "sw1_model_sha256", "sw1_state", "sw1_state_sha256", "sw1_state_from", "sw1_max_age_h", "sw1_save", "sw1_save_min", "sw1_grace_ms", "sw1_ours", "sw1_chance", "sw1_worth", "sw1_late", "sw1_quiet", "sw1_cap", "sw1_limit", "sw1_share",
    "sw1_size", "sw1_loss", "sw1_fees", "sw1_buys", "sw1_loss_from", "sw1_tries", "sw1_start_ms", "sw1_gap_ms", "sw1_cu_price", "sw1_gbx", "sw1_plan_cell", "sw1_blocklist", "sw1_wait_ms", "sw1_ra_look", "sw1_yield", "sw1_inflight", "sw1_give_way"];
/// NO DEFAULTS FOR MONEY: "live" is refused until the control file itself says all four
pub const MONEY: [&str; 4] = ["sw1_size", "sw1_loss", "sw1_fees", "sw1_buys"];
const CELLS: [&str; 3] = ["auto", "sl1", "off"];

#[derive(Clone, Debug, PartialEq)]
pub struct KeysW {
    pub model: Fl, pub state: Fl, /// true: the arm's own save is a start file too, if it is the newest
    pub own_save: bool, pub age_h: f64, pub save: Option<String>, pub save_min: u64, pub grace_ms: u64, pub ours: Vec<Pk>, /// None: the model file's
    pub chance: Option<f64>, pub worth: Option<f64>, pub late: Option<u64>, pub quiet: Option<u64>, pub cap: Option<u64>, pub limit: f64, pub share: f64, pub size: f64, pub l: LKeysW }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LKeysW { pub loss: u64, pub fees: u64, pub buys: u64, pub peak: bool, pub tries: u32, pub start_ms: u64, pub gap_ms: u64, pub cu_price: u64, pub gbx: u32, /// 0 auto, 1 "sl1", 2 off
    pub cell: u8, pub bl_live: bool, pub wait_ms: u64, pub ra_try: bool, pub yield_ra: bool, pub free: bool, pub give_way: u32 }
impl Default for LKeysW { fn default() -> LKeysW { let c = CapKeys::default(); LKeysW { loss: c.loss, fees: c.fees, buys: c.fills, peak: false, tries: 8, start_ms: 160, gap_ms: 0, cu_price: 0, gbx: 0, cell: 0, bl_live: true, wait_ms: 60, ra_try: false, yield_ra: true, free: true, give_way: GW_TRUE } } }
impl Default for KeysW {
    fn default() -> KeysW { KeysW { model: Fl::default(), state: Fl::default(), own_save: true, age_h: 24.0, save: None, save_min: 30, grace_ms: 10, ours: Vec::new(), chance: None, worth: None, late: None, quiet: None, cap: None, limit: 0.08, share: 0.501, size: 0.49, l: LKeysW::default() } }
}
fn cap_said(x: u64, n: impl FnOnce(u64) -> serde_json::Value) -> serde_json::Value { if x == OFF { "off".into() } else { n(x) } }
fn sol(x: u64) -> serde_json::Value { (x as f64 / 1e9).into() }
impl KeysW {
    /// the values a coin-slot is named with now (the model file's rule where the file says nothing); `top`: the run's per-buy cap (lamports)
    pub fn set(&self, r: &Rule, top: u64) -> Set {
        Set { h: self.chance.unwrap_or(r.h) as f32, v: self.worth.unwrap_or(r.v) as f32, size: ((self.size * 1e9).round() as u64).min(top), drop: self.limit, share: self.share, late: self.late.unwrap_or(r.late).min(1) as u32, quiet: self.quiet.unwrap_or(r.quiet) as u32, cap: self.cap.unwrap_or(r.cap) as u32 }
    }
    /// every key's value in force
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let l = &self.l;
        let m = |x: Option<f64>| x.map_or_else(|| "model".into(), serde_json::Value::from);
        let u = |x: Option<u64>| x.map_or_else(|| "model".into(), serde_json::Value::from);
        KEYS.into_iter().zip([self.model.path.clone().into(), self.model.sha.clone().into(), self.state.path.clone().into(), self.state.sha.clone().into(), if self.own_save { "newest" } else { "files" }.into(), self.age_h.into(), self.save.clone().into(), self.save_min.into(), self.grace_ms.into(),
            serde_json::json!(self.ours.iter().map(b58).collect::<Vec<_>>()), m(self.chance), m(self.worth), u(self.late), u(self.quiet), u(self.cap), self.limit.into(), self.share.into(), self.size.into(), cap_said(l.loss, sol), cap_said(l.fees, sol), cap_said(l.buys, |x| x.into()), if l.peak { "peak" } else { "sum" }.into(),
            l.tries.into(), l.start_ms.into(), l.gap_ms.into(), l.cu_price.into(), l.gbx.into(), CELLS[l.cell as usize].into(), if l.bl_live { "live" } else { "log" }.into(), l.wait_ms.into(), if l.ra_try { "try" } else { "skip" }.into(), if l.yield_ra { "ra" } else { "own" }.into(), if l.free { "free" } else { "wait" }.into(),
            match l.give_way { GW_FALSE => false.into(), GW_TRUE => true.into(), n => n.into() }]).collect()
    }
}
impl LKeysW {
    pub fn caps(&self) -> CapKeys { CapKeys { fills: self.buys, fees: self.fees, loss: self.loss, peak: self.peak } }
    pub fn caps_said(&self) -> String {
        if [self.buys, self.fees, self.loss] == [OFF; 3] { return "none: only the run's own limits stop it (kill switch, profit lock, breaker, fee budget)".into(); }
        let or = |x: u64, none: &str, s: String| if x == OFF { none.to_string() } else { s };
        format!("{} / {} / {}", or(self.buys, "any number of buys", format!("{} buys", self.buys)), or(self.fees, "no fee limit", format!("{:.3} SOL fees", self.fees as f64 / 1e9)), or(self.loss, "no loss limit", format!("{:.3} SOL loss{}", self.loss as f64 / 1e9, if self.peak { " from the run's best point" } else { "" })))
    }
}
/// one key into `k` (Err: refused, `k` unchanged). `cap`: the run's per-buy cap (lamports)
fn set_key(k: &mut KeysW, key: &str, x: &serde_json::Value, cap: u64) -> Result<(), String> {
    let i = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).ok_or_else(|| format!("an integer {lo}..{hi}"));
    let f = |lo: f64, hi: f64| x.as_f64().filter(|v| *v >= lo && *v <= hi).ok_or_else(|| format!("a number {lo}..{hi}"));
    let word = |w: &str| x.as_str() == Some(w);
    let mf = |lo: f64, hi: f64| if word("model") { Ok(None) } else { f(lo, hi).map(Some).map_err(|e| format!("{e}, or \"model\"")) };
    let mi = |lo: u64, hi: u64| if word("model") { Ok(None) } else { i(lo, hi).map(Some).map_err(|e| format!("{e}, or \"model\"")) };
    let off = |n: Result<u64, String>| if word("off") { Ok(OFF) } else { n.map_err(|e| format!("{e}, or \"off\"")) };
    let lam = |lo: f64, hi: f64| f(lo, hi).map(|v| (v * 1e9).round() as u64);
    let one = |a: &[&str]| x.as_str().and_then(|s| a.iter().position(|y| *y == s)).ok_or_else(|| a.join(" | "));
    let txt = || x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from).ok_or_else(|| "a text".to_string());
    let sha = || txt().and_then(|s| { let s = s.to_ascii_lowercase(); if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) { Ok(s) } else { Err("64 hex digits".into()) } });
    let l = &mut k.l;
    match key {
        "sw1_model" => k.model.path = Some(txt()?), "sw1_model_sha256" => k.model.sha = Some(sha()?), "sw1_state" => k.state.path = Some(txt()?), "sw1_state_sha256" => k.state.sha = Some(sha()?),
        "sw1_state_from" => k.own_save = one(&["files", "newest"])? == 1, "sw1_max_age_h" => k.age_h = f(0.1, 240.0)?, "sw1_save" => k.save = Some(txt()?), "sw1_save_min" => k.save_min = i(1, 1_440)?, "sw1_grace_ms" => k.grace_ms = i(0, 200)?,
        "sw1_ours" => {
            const W: &str = "a list of up to 32 base58 addresses";
            k.ours = x.as_array().filter(|a| a.len() <= 32).ok_or(W)?.iter().map(|s| s.as_str().and_then(|s| bs58::decode(s.trim()).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()).ok_or_else(|| W.to_string())).collect::<Result<_, _>>()?
        }
        "sw1_chance" => k.chance = mf(0.001, 1.0)?, "sw1_worth" => k.worth = mf(-300.0, 300.0)?, "sw1_late" => k.late = mi(0, 1)?, "sw1_quiet" => k.quiet = mi(1, 25)?, "sw1_cap" => k.cap = mi(1, 60)?, "sw1_limit" => k.limit = f(0.01, 0.9)?, "sw1_share" => k.share = f(0.01, 0.99)?,
        "sw1_size" => k.size = f(0.001, cap as f64 / 1e9)?, "sw1_loss" => l.loss = off(lam(0.001, 5.0))?, "sw1_fees" => l.fees = off(lam(0.001, 10.0))?, "sw1_buys" => l.buys = off(i(1, 5_000))?, "sw1_loss_from" => l.peak = one(&["sum", "peak"])? == 1,
        "sw1_tries" => l.tries = i(1, 48)? as u32, "sw1_start_ms" => l.start_ms = i(0, 400)?, "sw1_gap_ms" => l.gap_ms = i(0, 200)?, "sw1_cu_price" => l.cu_price = i(0, 500_000)?, "sw1_gbx" => l.gbx = i(0, 2)? as u32, "sw1_plan_cell" => l.cell = one(&CELLS)? as u8,
        "sw1_blocklist" => l.bl_live = one(&["log", "live"])? == 1, "sw1_wait_ms" => l.wait_ms = i(0, 200)?, "sw1_ra_look" => l.ra_try = one(&["skip", "try"])? == 1, "sw1_yield" => l.yield_ra = one(&["own", "ra"])? == 1, "sw1_inflight" => l.free = one(&["wait", "free"])? == 1,
        "sw1_give_way" => l.give_way = match x.as_bool() { Some(b) => if b { GW_TRUE } else { GW_FALSE }, None => i(0, 13).map_err(|e| format!("true | false | {e}"))? as u32 },
        _ => return Err("unknown sw1 key".into()),
    }
    Ok(())
}
#[derive(Debug, PartialEq)]
pub struct CtlW { pub mode: Kv<M3>, pub k: KeysW, pub errs: Vec<(String, String)>, pub any: bool, /// of the money keys: not written in this file (or refused)
    pub unset: Vec<&'static str> }
/// the control file's sw1 keys (pure): absent = the default, refused = the value in force (`cur`'s). Err: not a JSON object: nothing changes
pub fn ctl_parse(b: &[u8], cur: &KeysW, cap: u64) -> Result<CtlW, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let mode = match o.get(K_MODE).filter(|x| !x.is_null()) { None => Kv::Absent, Some(x) => match x.as_str().and_then(M3::parse) { Some(m) => Kv::Val(m), None => { errs.push((K_MODE.to_string(), format!("\"{K_MODE}\": {x} (off | log | live)"))); Kv::Bad } } };
    let mut k = KeysW::default();
    if k.size * 1e9 > cap as f64 { k.size = cap as f64 / 1e9; }
    let was: BTreeMap<&str, serde_json::Value> = cur.state().into_iter().collect();
    for key in KEYS {
        let Some(x) = o.get(key).filter(|x| !x.is_null()) else { continue };
        if let Err(w) = set_key(&mut k, key, x, cap) {
            errs.push((key.to_string(), format!("\"{key}\": {x} ({w})")));
            if let Some(v) = was.get(key).filter(|v| !v.is_null()) { let _ = set_key(&mut k, key, v, cap); }
        }
    }
    for key in o.keys() { if key.starts_with("sw1") && key != K_MODE && !KEYS.contains(&key.as_str()) { errs.push((key.clone(), format!("\"{key}\": unknown sw1 key"))); } }
    let any = o.keys().any(|k| k.starts_with("sw1"));
    let unset = MONEY.into_iter().filter(|m| o.get(*m).is_none_or(|x| x.is_null()) || errs.iter().any(|e| e.0 == *m)).collect();
    Ok(CtlW { mode, k, errs, any, unset })
}
