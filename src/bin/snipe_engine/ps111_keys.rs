// =====================================================================================================================
// dip111 SELLER2 ("sl2"): THE KEYS of the ledger control file (pure: a file's bytes and the values in force -> the new values and what was refused). What each one means:
// ps111_sl2.rs (scoring, the log), ps112_sl2live.rs (`L2Keys`: sending). All of them are read every 10 s in a running engine, on log as well as live.
// =====================================================================================================================
use super::ps55_mh1::{Kv, M3};
use super::*;
use arbx::seller::two::book::Rules;
use arbx::seller::two::load::{GW_FALSE, GW_TRUE};
use arbx::seller_live::{CapKeys, OFF};
use std::collections::BTreeMap;

pub const K_MODE: &str = "sl2";
pub const KEYS: [&str; 27] = ["sl2_model", "sl2_model_sha256", "sl2_table", "sl2_table_sha256", "sl2_state", "sl2_state_sha256", "sl2_state_y", "sl2_state_y_sha256", "sl2_max_age_h", "sl2_model_age_h", "sl2_save", "sl2_save_min", "sl2_grace_ms", "sl2_grace2_ms", "sl2_ours",
    "sl2_bar", "sl2_limit", "sl2_share", "sl2_size", "sl2_size_max", "sl2_own", "sl2_order", "sl2_place", "sl2_log_bar", "sl2_log_share", "sl2_log_mb", "sl2_state_from"];

/// dip113: these stand in the state only while they are there
pub const KEYS3: [&str; 2] = ["sl2_cut", "sl2_versions"];

/// a file: where, its sha256 (each as the control file says it)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fl { pub path: Option<String>, pub sha: Option<String> }
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OwnM { Leave, Take, Off }
impl OwnM { pub fn s(self) -> &'static str { match self { OwnM::Leave => "leave", OwnM::Take => "take", OwnM::Off => "off" } } }
#[derive(Clone, Debug, PartialEq)]
pub struct Keys2 {
    pub model: Fl, pub table: Fl, pub state: Fl, pub state_y: Fl, pub age_h: f64, pub model_age_h: f64, pub save: Option<String>, pub save_min: u64, pub grace_ms: u64, pub grace2_ms: u64, pub ours: Vec<Pk>,
    pub bar: Option<f64>, pub limit: Option<f64>, pub share: Option<f64>, pub size: Option<f64>, pub size_max: f64, pub own: OwnM, /// SELLER's own picks stand where their row's score puts them, not first
    pub by_score: bool, pub place: u32, pub log_bar: f64, pub log_share: f64, /// MB of inputs a day in the journal at most
    pub log_mb: f64, /// true: the arm's own save is a start file too, if it is the newest
    pub own_save: bool, pub l: L2Keys,
    /// dip113: bought only when the score is over this too (None: no cut); the versions side by side in the notes (seller2_vers.rs)
    pub cut: Option<f64>, pub vers: bool, /// dip113: the buyer forecast (ps117_fcst.rs)
    pub fc: super::ps117_fcst::FKeys, /// dip114: SELLER 3's notes (ps118_sl3.rs)
    pub s3: super::ps118_sl3::Keys3,
}
impl Default for Keys2 {
    fn default() -> Keys2 {
        Keys2 { model: Fl::default(), table: Fl::default(), state: Fl::default(), state_y: Fl::default(), age_h: 24.0, model_age_h: 0.0, save: None, save_min: 30, grace_ms: 10, grace2_ms: 25, ours: Vec::new(),
            bar: None, limit: None, share: None, size: None, size_max: 0.49, own: OwnM::Leave, by_score: false, place: 40, log_bar: 0.010, log_share: 0.0625, log_mb: 120.0, own_save: true, l: L2Keys::default(), cut: None, vers: false, fc: Default::default(), s3: Default::default() }
    }
}
impl Keys2 {
    pub fn rules(&self) -> Rules { Rules { cut: self.cut, bar: self.bar, limit: self.limit, share: self.share, size: self.size, size_max: self.size_max, place: self.place, own: self.own != OwnM::Off, by_score: self.by_score } }
    /// every key's value in force
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let t = |x: Option<f64>| x.map_or_else(|| "table".into(), serde_json::Value::from);
        let f = |x: &Fl| [x.path.clone().into(), x.sha.clone().into()];
        let [a, b] = f(&self.model); let [c, d] = f(&self.table); let [e, g] = f(&self.state); let [h, i] = f(&self.state_y);
        KEYS.into_iter().zip([a, b, c, d, e, g, h, i, self.age_h.into(), self.model_age_h.into(), self.save.clone().into(), self.save_min.into(), self.grace_ms.into(), self.grace2_ms.into(), serde_json::json!(self.ours.iter().map(b58).collect::<Vec<_>>()),
            t(self.bar), t(self.limit), t(self.share), t(self.size), self.size_max.into(), self.own.s().into(), if self.by_score { "score" } else { "seller" }.into(), self.place.into(), self.log_bar.into(), self.log_share.into(), self.log_mb.into(), if self.own_save { "newest" } else { "files" }.into()]).chain([self.cut.map(|c| (KEYS3[0], c.into())), self.vers.then(|| (KEYS3[1], "log".into()))].into_iter().flatten()).chain(self.fc.state()).chain(self.s3.state()).chain(self.l.state()).collect()
    }
}
fn int(x: &serde_json::Value, lo: u64, hi: u64) -> Result<u64, String> { x.as_u64().filter(|v| (lo..=hi).contains(v)).ok_or_else(|| format!("an integer {lo}..{hi}")) }
fn flt(x: &serde_json::Value, lo: f64, hi: f64) -> Result<f64, String> { x.as_f64().filter(|v| *v >= lo && *v <= hi).ok_or_else(|| format!("a number {lo}..{hi}")) }
fn tab(x: &serde_json::Value, lo: f64, hi: f64) -> Result<Option<f64>, String> { if x.as_str() == Some("table") { Ok(None) } else { flt(x, lo, hi).map(Some).map_err(|e| format!("{e}, or \"table\"")) } }
fn txt(x: &serde_json::Value) -> Result<String, String> { x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from).ok_or_else(|| "a text".into()) }
fn lam(x: f64) -> u64 { (x * 1e9).round() as u64 }
fn sha(x: &serde_json::Value) -> Result<String, String> { txt(x)?.to_ascii_lowercase().parse::<String>().ok().filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).ok_or_else(|| "64 hex digits".into()) }
/// one key into `k` (Err: refused, `k` unchanged). `cap`: the run's per-buy cap (lamports)
fn set_key(k: &mut Keys2, key: &str, x: &serde_json::Value, cap: u64) -> Result<(), String> {
    let top = cap as f64 / 1e9;
    match key {
        "sl2_model" => k.model.path = Some(txt(x)?), "sl2_model_sha256" => k.model.sha = Some(sha(x)?), "sl2_table" => k.table.path = Some(txt(x)?), "sl2_table_sha256" => k.table.sha = Some(sha(x)?),
        "sl2_state" => k.state.path = Some(txt(x)?), "sl2_state_sha256" => k.state.sha = Some(sha(x)?), "sl2_state_y" => k.state_y.path = Some(txt(x)?), "sl2_state_y_sha256" => k.state_y.sha = Some(sha(x)?),
        "sl2_max_age_h" => k.age_h = flt(x, 0.1, 240.0)?, "sl2_model_age_h" => k.model_age_h = flt(x, 0.0, 2_400.0)?,
        "sl2_save" => k.save = Some(txt(x)?), "sl2_save_min" => k.save_min = int(x, 1, 1_440)?, "sl2_grace_ms" => k.grace_ms = int(x, 0, 200)?, "sl2_grace2_ms" => k.grace2_ms = int(x, 0, 200)?,
        "sl2_ours" => {
            const W: &str = "a list of up to 32 base58 addresses";
            k.ours = x.as_array().filter(|a| a.len() <= 32).ok_or(W)?.iter().map(|s| s.as_str().and_then(|s| bs58::decode(s.trim()).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()).ok_or_else(|| W.to_string())).collect::<Result<_, _>>()?
        }
        "sl2_bar" => k.bar = tab(x, 0.0, 1.0)?, "sl2_limit" => k.limit = tab(x, 0.01, 0.9)?, "sl2_share" => k.share = tab(x, 0.01, 0.99)?, "sl2_size" => k.size = tab(x, 0.001, top)?, "sl2_size_max" => k.size_max = flt(x, 0.001, top)?,
        "sl2_forecast" => k.fc.mode = match x.as_str() { Some("off") => super::ps117_fcst::FMode::Off, Some("log") => super::ps117_fcst::FMode::Log, Some("on") => super::ps117_fcst::FMode::On, _ => return Err("off | log | on".into()) },
        "sl2_forecast_over" => k.fc.over = flt(x, -50.0, 100.0)?, "sl2_buyers_model" => k.fc.model.path = Some(txt(x)?), "sl2_buyers_model_sha256" => k.fc.model.sha = Some(sha(x)?), "sl2_buyers_state" => k.fc.state.path = Some(txt(x)?), "sl2_buyers_state_sha256" => k.fc.state.sha = Some(sha(x)?),
        "sl2_buyers_age_h" => k.fc.age_h = flt(x, 0.1, 240.0)?, "sl2_buyers_save" => k.fc.save = Some(txt(x)?),
        "sl3_mode" => k.s3.on = match x.as_str() { Some("off") => { k.s3.live = false; false } Some("log") => { k.s3.live = false; true } Some("live") => { super::ps119_sl3live::opened().then_some(()).ok_or(super::ps119_sl3live::NO_LIVE)?; k.s3.live = true; true } _ => return Err("off | log | live".into()) },
        "sl3_model" => k.s3.model.path = Some(txt(x)?), "sl3_model_sha256" => k.s3.model.sha = Some(sha(x)?), "sl3_state" => k.s3.state.path = Some(txt(x)?), "sl3_state_sha256" => k.s3.state.sha = Some(sha(x)?),
        "sl3_age_h" => k.s3.age_h = flt(x, 0.1, 240.0)?, "sl3_save" => k.s3.save = Some(txt(x)?),
        // (its limits for "live": no word for "none", no default)
        "sl3_size_cap" => k.s3.size_cap = Some(lam(flt(x, 0.001, top.min(super::ps119_sl3live::SIZE_TOP))?)), "sl3_fee_cap" => k.s3.fee_cap = Some(lam(flt(x, 0.001, 10.0)?)), "sl3_loss_cap" => k.s3.loss_cap = Some(lam(flt(x, 0.001, 5.0)?)), "sl3_buys_day" => k.s3.buys_day = Some(int(x, 1, 5_000)?),
        "sl3_next_slot" => k.s3.next = match x.as_str() { Some("off") => false, Some("on") => true, _ => return Err("off | on".into()) },
        // dip116: SOL the curve pays him before the fee; 0 = as without the key
        "sl3_min_sold" => k.s3.min_sold = if x.as_f64() == Some(0.0) { 0 } else { lam(flt(x, 0.1, 10.0).map_err(|e| format!("{e}, or 0"))?) }, "sl3_min_sold_small" => k.s3.small_skip = match x.as_str() { Some("all") => false, Some("skip") => true, _ => return Err("all | skip".into()) },
        // dip123: the factor on V3's limit for the price SELLER 3 pays at most; in all slots or in half of them
        "sl3_limit_x" => k.s3.limit_x = flt(x, arbx::seller3::LIMIT_X_MIN, arbx::seller3::LIMIT_X)?, "sl3_limit_split" => k.s3.limit_half = match x.as_str() { Some("off") => false, Some("half") => true, _ => return Err("off | half".into()) },
        "sl2_cut" => k.cut = Some(flt(x, 0.0, 1.0)?), "sl2_versions" => k.vers = match x.as_str() { Some("off") => false, Some("log") => true, _ => return Err("off | log".into()) },
        "sl2_own" => k.own = match x.as_str() { Some("leave") => OwnM::Leave, Some("take") => OwnM::Take, Some("off") => OwnM::Off, _ => return Err("leave | take | off".into()) },
        "sl2_order" => k.by_score = match x.as_str() { Some("seller") => false, Some("score") => true, _ => return Err("seller | score".into()) },
        "sl2_state_from" => k.own_save = match x.as_str() { Some("newest") => true, Some("files") => false, _ => return Err("newest | files".into()) },
        "sl2_place" => k.place = int(x, 0, 2_000)? as u32, "sl2_log_bar" => k.log_bar = flt(x, 0.0, 1.0)?, "sl2_log_share" => k.log_share = flt(x, 0.0, 1.0)?, "sl2_log_mb" => k.log_mb = flt(x, 0.0, 2_000.0)?,
        // dip119: SELLER 3's sending plan 2
        _ if super::ps125_sl3plan2::KEYS.contains(&key) => k.s3.p2.set(key, x)?,
        _ => return k.l.set(key, x),
    }
    Ok(())
}
#[derive(Debug, PartialEq)]
pub struct Ctl2 { pub mode: Kv<M3>, pub k: Keys2, pub errs: Vec<(String, String)>, pub any: bool, /// of the money keys: not written in this file (or refused)
    pub unset: Vec<&'static str> }
/// the control file's sl2 keys (pure): absent = the default, refused = the value in force (`cur`'s). Err: not a JSON object: nothing changes
pub fn ctl_parse(b: &[u8], cur: &Keys2, cap: u64) -> std::result::Result<Ctl2, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let mode = match o.get(K_MODE).filter(|x| !x.is_null()) { None => Kv::Absent, Some(x) => match x.as_str().and_then(M3::parse) { Some(m) => Kv::Val(m), None => { errs.push((K_MODE.to_string(), format!("\"{K_MODE}\": {x} (off | log | live)"))); Kv::Bad } } };
    let mut k = Keys2::default();
    if k.size_max * 1e9 > cap as f64 { k.size_max = cap as f64 / 1e9; }
    let was: BTreeMap<&str, serde_json::Value> = cur.state().into_iter().collect();
    for key in KEYS.into_iter().chain(KEYS3).chain(super::ps117_fcst::KEYS4).chain(super::ps118_sl3::KEYS5).chain(super::ps125_sl3plan2::KEYS).chain(LKEYS2).chain(LKEYS3) {
        let Some(x) = o.get(key).filter(|x| !x.is_null()) else { continue };
        if let Err(w) = set_key(&mut k, key, x, cap) {
            errs.push((key.to_string(), format!("\"{key}\": {x} ({w})")));
            if let Some(v) = was.get(key).filter(|v| !v.is_null()) { let _ = set_key(&mut k, key, v, cap); }
        }
    }
    // dip113: a named number above "sl2_max_tries" would be cut without a word: refused, what is in force stays
    if let Some(n) = k.l.by.iter().max().filter(|n| **n as u32 > k.l.max_tries) {
        errs.push((LKEYS3[0].to_string(), format!("\"{}\": {n} tries are more than \"sl2_max_tries\" allows ({})", LKEYS3[0], k.l.max_tries)));
        k.l.by = if cur.l.by.iter().all(|b| *b as u32 <= k.l.max_tries) { cur.l.by } else { [0; 3] };
    }
    // the forecast was taught with the limit and the score of bar 0: with another bar it would be asked with other numbers. "on" is refused (never "log" in its place: the old value stays, and if that
    // is "on" too, it stays closed: its thread knows no such offers)
    if k.fc.mode == super::ps117_fcst::FMode::On && k.bar != Some(0.0) { errs.push(("sl2_forecast".into(), "\"sl2_forecast\": \"on\" needs \"sl2_bar\": 0 (the cut is \"sl2_cut\")".into())); if cur.fc.mode == super::ps117_fcst::FMode::On { k.bar = cur.bar; k.cut = cur.cut; } else { k.fc.mode = cur.fc.mode; } }
    for key in o.keys() { if key.starts_with("sl2") && key != K_MODE && !KEYS.contains(&key.as_str()) && !KEYS3.contains(&key.as_str()) && !super::ps117_fcst::KEYS4.contains(&key.as_str()) && !LKEYS2.contains(&key.as_str()) && !LKEYS3.contains(&key.as_str()) { errs.push((key.clone(), format!("\"{key}\": unknown sl2 key"))); } }
    // dip114: SELLER 3's notes are made in SELLER2's thread's wake, from its V3 scores
    for key in o.keys() { if key.starts_with("sl3") && !super::ps118_sl3::KEYS5.contains(&key.as_str()) && !super::ps125_sl3plan2::KEYS.contains(&key.as_str()) { errs.push((key.clone(), format!("\"{key}\": unknown sl3 key"))); } }
    if k.s3.on && !matches!(mode, Kv::Val(M3::Log | M3::Live) | Kv::Bad) { errs.push(("sl3_mode".into(), "\"sl3_mode\": \"log\" and \"live\" need SELLER2 (\"sl2\": \"log\" or \"live\"): SELLER 3's list is V3's".into())); k.s3.on = false; k.s3.live = false; }
    let any = o.keys().any(|k| k.starts_with("sl2") || k.starts_with("sl3"));
    let unset = MONEY2.into_iter().filter(|m| o.get(*m).is_none_or(|x| x.is_null()) || errs.iter().any(|e| e.0 == *m)).collect();
    Ok(Ctl2 { mode, k, errs, any, unset })
}

// ---------------------------------------------------------------------------------------------------------------- sending
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct L2Keys { /// dip113 (ps116_more.rs): tries by the kind of leader, the extra tries' own lanes
    pub by: [u8; 3], pub xl: u64, pub k: u32, pub max_tries: u32, pub start_ms: u64, pub gap_ms: u64, pub dl: u64, pub quiet: u64, pub hold: u64, pub fills: u64, pub fees: u64, pub loss: u64, pub peak: bool, pub cu_price: u64, pub ra_try: bool, pub yield_ra: bool, pub free: bool, pub give_way: u32, /// 0 auto, 1 "sl1", 2 off
    pub cell: u8, pub bl_live: bool }
impl Default for L2Keys { fn default() -> L2Keys { let c = CapKeys::default(); L2Keys { by: [0; 3], xl: 0, k: 8, max_tries: 20, start_ms: 160, gap_ms: 0, dl: 0, quiet: 2, hold: 25, fills: c.fills, fees: c.fees, loss: c.loss, peak: false, cu_price: 0, ra_try: false, yield_ra: true, free: true, give_way: GW_TRUE, cell: 0, bl_live: true } } }
/// NO DEFAULTS FOR MONEY
pub const MONEY2: [&str; 3] = ["sl2_size", "sl2_loss_cap", "sl2_fee_cap"];
pub const LKEYS2: [&str; 18] = ["sl2_k", "sl2_max_tries", "sl2_start_ms", "sl2_gap_ms", "sl2_deadline_slots", "sl2_quiet", "sl2_hold", "sl2_max_fills", "sl2_fee_cap", "sl2_loss_cap", "sl2_loss_from", "sl2_cu_price", "sl2_ra_look", "sl2_yield", "sl2_inflight", "sl2_give_way", "sl2_plan_cell", "sl2_blocklist"];
/// dip113: these stand in the state and the records only while they are there
pub const LKEYS3: [&str; 2] = ["sl2_tries_by", "sl2_extra_lanes"];
const CELLS: [&str; 3] = ["auto", "sl1", "off"];
fn cap_said(x: u64, n: impl FnOnce(u64) -> serde_json::Value) -> serde_json::Value { if x == OFF { "off".into() } else { n(x) } }
impl L2Keys {
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let sol = |x: u64| cap_said(x, |x| (x as f64 / 1e9).into());
        LKEYS2.into_iter().zip([self.k.into(), self.max_tries.into(), self.start_ms.into(), self.gap_ms.into(), self.dl.into(), self.quiet.into(), self.hold.into(), cap_said(self.fills, |x| x.into()), sol(self.fees), sol(self.loss), if self.peak { "peak" } else { "sum" }.into(), self.cu_price.into(),
            if self.ra_try { "try" } else { "skip" }.into(), if self.yield_ra { "ra" } else { "own" }.into(), if self.free { "free" } else { "wait" }.into(), match self.give_way { GW_FALSE => false.into(), GW_TRUE => true.into(), n => n.into() }, CELLS[self.cell as usize].into(), if self.bl_live { "live" } else { "log" }.into()])
            .chain([(self.by != [0; 3]).then(|| (LKEYS3[0], super::ps116_more::said_by(&self.by))), (self.xl != 0).then(|| (LKEYS3[1], super::ps116_more::said_lanes(self.xl)))].into_iter().flatten()).collect()
    }
    /// one key (Err: refused, unchanged)
    pub fn set(&mut self, key: &str, x: &serde_json::Value) -> std::result::Result<(), String> {
        let i = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).ok_or_else(|| format!("an integer {lo}..{hi}"));
        let f = |lo: f64, hi: f64| x.as_f64().filter(|v| *v >= lo && *v <= hi).map(|v| (v * 1e9).round() as u64).ok_or_else(|| format!("a number {lo}..{hi}"));
        let cap = |n: std::result::Result<u64, String>| if x.as_str() == Some("off") { Ok(OFF) } else { n.map_err(|e| format!("{e}, or \"off\"")) };
        let one = |a: &[&str]| x.as_str().and_then(|s| a.iter().position(|y| *y == s)).ok_or_else(|| a.join(" | "));
        match key {
            "sl2_k" => self.k = i(1, 64)? as u32, "sl2_max_tries" => self.max_tries = i(1, 48)? as u32, "sl2_start_ms" => self.start_ms = i(0, 400)?, "sl2_gap_ms" => self.gap_ms = i(0, 200)?, "sl2_deadline_slots" => self.dl = i(0, 1)?,
            "sl2_quiet" => self.quiet = i(1, 25)?, "sl2_hold" => self.hold = i(1, 60)?, "sl2_max_fills" => self.fills = cap(i(1, 5_000))?, "sl2_fee_cap" => self.fees = cap(f(0.001, 10.0))?, "sl2_loss_cap" => self.loss = cap(f(0.001, 5.0))?,
            "sl2_loss_from" => self.peak = one(&["sum", "peak"])? == 1, "sl2_cu_price" => self.cu_price = i(0, 500_000)?, "sl2_ra_look" => self.ra_try = one(&["skip", "try"])? == 1, "sl2_yield" => self.yield_ra = one(&["own", "ra"])? == 1,
            "sl2_inflight" => self.free = one(&["wait", "free"])? == 1, "sl2_give_way" => self.give_way = match x.as_bool() { Some(b) => if b { GW_TRUE } else { GW_FALSE }, None => i(0, 13).map_err(|e| format!("true | false | {e}"))? as u32 }, "sl2_plan_cell" => self.cell = one(&CELLS)? as u8, "sl2_blocklist" => self.bl_live = one(&["log", "live"])? == 1,
            "sl2_tries_by" => self.by = super::ps116_more::parse_by(x)?, "sl2_extra_lanes" => self.xl = super::ps116_more::parse_lanes(x, super::ps116_more::opened())?,
            _ => return Err("unknown sl2 key".into()),
        }
        Ok(())
    }
    pub fn caps(&self) -> CapKeys { CapKeys { fills: self.fills, fees: self.fees, loss: self.loss, peak: self.peak } }
    pub fn caps_said(&self) -> String {
        if [self.fills, self.fees, self.loss] == [OFF; 3] { return "none: only the run's own limits stop it (kill switch, profit lock, breaker, fee budget)".into(); }
        let or = |x: u64, none: &str, s: String| if x == OFF { none.to_string() } else { s };
        format!("{} / {} / {}", or(self.fills, "no fill cap", format!("{} fills", self.fills)), or(self.fees, "no fee cap", format!("{:.3} SOL fees", self.fees as f64 / 1e9)), or(self.loss, "no loss cap", format!("{:.3} SOL loss{}", self.loss as f64 / 1e9, if self.peak { " from the run's best point" } else { "" })))
    }
}
