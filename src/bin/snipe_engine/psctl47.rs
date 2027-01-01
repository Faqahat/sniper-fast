// =====================================================================================================================
// dip47 HOT CONTROL KEYS + FILTER STATE (owner 11-11).
//
// A) NEW HOT KEYS, read from the ledger control file (--presend-live-ledger-control; every ~10 s, on its mtime, like ctl43). An ABSENT key =
//    the start flag's value; a BAD value = the old value stays + a presend_live_ledger_mode {ok:false, key, err} record; never a crash.
//    Every change: presend_live_ledger_mode {"dip47": {key: new}, "was": {"dip47": {key: old}}} + "PRESEND LIVE LEDGER MODES dip47: ..." line.
//      floors          off | t2 | all   holder floors on snipe-guard tries (needs --presend-live-guard holders; else ignored + record).
//                                       off: every window's floor set is empty (deadline + band only); t2: re-arm windows none; all: both.
//      wh_kinds        t2 | rearm | all which arms the whale ledger's live rule may block (--presend-live-wh-kinds)
//      size_t2         SOL, (0, 2]      T2 window size (--presend-live-size-sol); windows armed after the change
//      size_rearm      SOL, (0, 2]      re-arm window size (--presend-live-rearm-size-sol); needs the re-arm on
//                                       dip62f: both UP and DOWN (dip47..dip62e: (0, the start size] only): (0, 2] SOL and never above --max-sol
//                                       when the run sends. An armed window / an open position keeps its size: the window's size is fixed at
//                                       its arm (its tries, min_out, the balance gate) and a T2 window whose size is not the start's is kept
//                                       per window (F47::ws), so its fill's cost / value ratios / orphan checks use the size it was armed with
//                                       (its fill record then says "spend")
//      mint_ledger_sol 0.01..1.0        the mint ledger's loss (--presend-live-mint-ledger; needs it at start)
//      wh_loss         "N:SOL"          N 1..50, SOL (0, 5] (--presend-live-wh-loss; needs it at start)
//      holder_loss     "PCT:SOL:WIN"    (--presend-live-holder-loss format; needs it at start)
//      botdepth        "N:SLOTS"        the list gate's MIN 1..BD_K and SLOTS 1..BD_SLOTS_MAX (--presend-live-botdepth; list gate at start)
//      curve_deep_pct  0.05..0.95       the CURVE band's D (--presend-live-guard-curve-deep; needs it at start)
//      min_age_slots   0..50            the young-age gate (--presend-live-min-age-slots)
//      exit_ms         50..10000        the ms timer exit; positions opened after the change (needs --presend-live-exit-ms > 0 at start)
//      tp, sl          0.02..0.9        take-profit / stop-loss; positions opened after the change
//      grp_t2          log | live       dip47 GRPSIGN as an ARM-TIME T2 skip (never re-arm / wide); needs --presend-live-grpsign-log on
//      grp_t2_pct      1..20 (3.0)      its threshold (% of supply)
//      grp_t2_whale    out | in (out)   the trigger whale counted in the group (r82: the whale is a member in 48 of 105 T2 fills; "in" skips ~55% of T2)
//      dip62g:
//      lanes_off       ["lane", ...]    send lanes switched OFF for every pre-send kind's tries (T2, re-arm, PD7, MH1, BT, WF1 and its lane
//                                       probe); a string "a,b" works too; "" / [] / absent = none off (= dip62f). The pick runs over the
//                                       route's lanes that are on (route order, same rotation, same rate caps). Refused: an unknown lane
//                                       (the refusal lists the run's lanes), every lane of a route class off, every lane of a kind's own
//                                       -lanes list off. Sells unchanged. Its own reader (ps62g.rs): presend_live_ledger_mode {"dip62g": ...}
// B) FILTER STATE: one versioned object of every hot key (old and new), the decisive start-only settings; `fv` bumps on every change,
//    `fh` = its hash. presend_live_filter_state {fv, fh, state, changed: {key: [old, new]}, src} at start (fv 0) and on every change, with a
//    "PRESEND LIVE FILTER STATE fv=N: ..." line. Records stamped: see stamp() below.
// =====================================================================================================================
use super::*;
use std::collections::BTreeMap;

pub const KEYS: [&str; 26] = ["rival_gate", "rival_gate_spec", "fresh_skip_ra_def", "fresh_skip", "fresh_skip_spec", "rearm_fleet", "rearm_fleet_spec", "rearm_max_per_mint", "pause_window", "pause_now", "floors", "wh_kinds", "size_t2", "size_rearm", "mint_ledger_sol", "wh_loss", "holder_loss", "botdepth", "curve_deep_pct",
    "min_age_slots", "exit_ms", "tp", "sl", "grp_t2", "grp_t2_pct", "grp_t2_whale"];

/// dip62m: MORE HOT KEYS OF THE OLDER ARMS (the same reader, the same rules: absent = the start flag, bad = refused and the old value
/// stays, a change = a record and a line). They are NOT in the start banner and enter the filter state only while a value is not
/// the start's, so a run without them writes dip62l's records and state hash. When a change applies:
///   t2_k (1..20), t2_window_slots (1..60)          T2 windows armed from now on (re-arm windows without "rearm_k" pace at t2_k too)
///   t2_drop (0.03..0.5), t2_deep_drop (0 | 0.03..0.5)  EVERY T2 and re-arm try from the sender's next pass, armed windows included
///                                                   (the limit is not stamped into a window); a window armed while the deep limit
///                                                   was off never uses it
///   whale_pct (2..50), lone_whale_slots (0..400)    triggers from now on (the detector and the wide-dumper band together); armed
///                                                   windows are kept
///   t2_exit_slots (1..64)                           positions OPENED from now on (T2 / wide, and re-arm ones without a re-arm exit key)
///   fee_budget_sol ((0, 100]), max_fills (0 = unlimited), rival_gate_slots (5..100)   at once
///   rearm_gap (1..60)                               re-arm windows armed from now on; rearm_quiet_stop "N:M": from the next check
///   predl7_k (1..50)                                PD7 / pd7v6 / pd7v4 windows armed from now on (not split / devx: their own keys)
/// NOT a hot key (left START-only on purpose): deadline_slots (the sender's deadline and the main loop's disarm / ATA-close
/// bookkeeping must agree try by try).
pub const KEYS2: [&str; 13] = ["t2_k", "t2_drop", "t2_deep_drop", "whale_pct", "t2_window_slots", "t2_exit_slots", "fee_budget_sol", "max_fills", "rearm_gap", "rearm_quiet_stop", "predl7_k", "lone_whale_slots", "rival_gate_slots"];
/// what the change line says about when the dip62m keys apply
pub const KEYS2_WHEN: &str = "t2_k / t2_window_slots / rearm_gap / predl7_k: windows armed from now on; t2_exit_slots: positions opened from now on; t2_drop / t2_deep_drop: every T2 and re-arm try from now on (armed windows too); whale_pct / lone_whale_slots: triggers from now on; rearm_quiet_stop: from the next check; fee_budget_sol / max_fills / rival_gate_slots: at once";

/// the new keys' values (Copy; the start value of each = its flag)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vals {
    /// None: the guard is not in holders mode (the key is ignored); 0 off, 1 t2, 2 all
    pub floors: Option<u8>,
    pub wh_kinds: u8,
    pub size_t2: u64,
    pub size_rearm: Option<u64>,
    /// dip62f: the size keys' ceiling (not a key): --max-sol when the run sends, never above 2 SOL
    pub size_cap: u64,
    pub ml: Option<i64>,
    pub wh_loss: (u32, i64),
    pub hl: (f64, i64, i64),
    pub bd: Option<(u32, u64)>,
    pub curve: Option<f64>,
    pub min_age: u64,
    pub exit_ms: u64,
    pub tp: f64,
    pub sl: f64,
    pub grp_live: bool,
    pub grp_pct: f64,
    /// the trigger whale in the group (false = out, the default: the wallet whose dump the window waits for)
    pub grp_whale_in: bool,
    /// --presend-live-grpsign-log on (grp_t2 "live" needs it; not a key)
    pub grp_avail: bool,
    /// re-arm FILLS per mint before no new re-arm window arms on it (0 = no cap)
    pub rearm_cap: u32,
    /// the pause windows (PKT minutes of the day, start..end; end < start crosses midnight), how many
    pub pause: [(u16, u16); 4],
    pub pause_n: u8,
    /// the manual pause (control key only; off at start)
    pub pause_now: bool,
    /// the re-arm fleet rule's spec (None: the flag not given: the keys are ignored) and mode
    pub rf: Option<(u32, u64)>,
    pub rf_live: bool,
    /// dip48 fresh-holders skip: (T2 %, re-arm %; 0 = off for the lane), live; None = the flag not given (the keys are ignored)
    pub fresh: Option<(f64, f64)>,
    pub fresh_live: bool,
    /// dip49 the T2 rival gate (None: the flag not given: the keys ignored), live, its slots; the re-arm fresh definition (true = f1)
    pub rg: Option<(u32, u32, f64)>,
    pub rg_live: bool,
    pub rg_slots: u64,
    pub fresh_ra_f1: bool,
    /// dip62m (KEYS2): T2's tries per slot, drop, deep drop, whale %, window slots, exit slots; the fee budget (lamports), max fills;
    /// the re-arm gap and quiet stop (None: re-arm off); PD7's tries per slot (None: PD7 off); the lone-whale slots
    pub t2_k: u64, pub drop: f64, pub deep_drop: f64, pub whale_pct: f64, pub window_slots: u64, pub exit_slots: u64, pub fee_budget: u64, pub max_fills: u64,
    pub rearm_gap: Option<u64>, pub rearm_stop: Option<(u64, u32)>, pub pd7_k: Option<u64>, pub lone: u64,
}

/// "T2:RA" (each 0 = off, or 5..90 % of supply)
pub fn fresh_parse(s: &str) -> std::result::Result<(f64, f64), String> {
    let bad = || format!("'{s}': T2PCT:RAPCT (each 0 = off, or 5..90 % of supply), e.g. 35:20");
    let (a, b) = s.split_once(':').ok_or_else(bad)?;
    let (a, b): (f64, f64) = (a.trim().parse().map_err(|_| bad())?, b.trim().parse().map_err(|_| bad())?);
    let ok = |x: f64| x == 0.0 || (5.0..=90.0).contains(&x);
    if !ok(a) || !ok(b) || (a == 0.0 && b == 0.0) { return Err(bad()); }
    Ok((a, b))
}
/// (fresh %, n, the lane's threshold, skip now)
pub type Fr = (f64, usize, f64, bool);
pub fn fresh_json(x: &Fr) -> serde_json::Value { serde_json::json!({"pct": x.0, "n": x.1, "thr": x.2, "would_skip": x.0 >= x.2}) }

/// "HH:MM-HH:MM[,HH:MM-HH:MM]" (PKT, at most 4; "" = none)
pub fn pause_parse(s: &str) -> std::result::Result<([(u16, u16); 4], u8), String> {
    let mut v = [(0u16, 0u16); 4];
    let mut n = 0usize;
    let hm = |x: &str| -> std::result::Result<u16, String> {
        let (h, m) = x.trim().split_once(':').ok_or_else(|| format!("'{x}' is not HH:MM"))?;
        let (h, m): (u16, u16) = (h.parse().map_err(|_| format!("'{x}' is not HH:MM"))?, m.parse().map_err(|_| format!("'{x}' is not HH:MM"))?);
        if h > 23 || m > 59 { return Err(format!("'{x}' out of range (00:00..23:59)")); }
        Ok(h * 60 + m)
    };
    for w in s.split(',').map(str::trim).filter(|w| !w.is_empty()) {
        if n == 4 { return Err("at most 4 windows".into()); }
        let (a, b) = w.split_once('-').ok_or_else(|| format!("'{w}' is not HH:MM-HH:MM"))?;
        let (a, b) = (hm(a)?, hm(b)?);
        if a == b { return Err(format!("'{w}': start = end")); }
        v[n] = (a, b); n += 1;
    }
    Ok((v, n as u8))
}
pub fn pause_str(v: &[(u16, u16)]) -> String { v.iter().map(|(a, b)| format!("{:02}:{:02}-{:02}:{:02}", a / 60, a % 60, b / 60, b % 60)).collect::<Vec<_>>().join(",") }
/// the window containing PKT minute `m` (crossing midnight when end < start)
pub fn pause_hit(v: &[(u16, u16)], m: u16) -> Option<(u16, u16)> { v.iter().copied().find(|&(a, b)| if a < b { m >= a && m < b } else { m >= a || m < b }) }
/// PKT (UTC+5) minute of the day of a UTC unix time in ns
pub fn pkt_min(ns: u64) -> u16 { (((ns / 1_000_000_000 + 5 * 3600) / 60) % 1440) as u16 }

pub fn floors_s(f: Option<u8>) -> &'static str { match f { None => "n/a", Some(0) => "off", Some(1) => "t2", _ => "all" } }
pub fn kinds_s(k: u8) -> &'static str { match k { 1 => "t2", 2 => "rearm", _ => "all" } }
fn sol(l: i64) -> f64 { l as f64 / 1e9 }

impl Vals {
    pub fn from_cfg(c: &Cfg) -> Vals {
        Vals {
            floors: c.g43.as_ref().filter(|g| g.mode == ps43_guard::Mode::Holders).map(|g| if g.floor_rearm { 2 } else { 1 }),
            wh_kinds: c.wh_kinds,
            size_t2: c.spend,
            size_rearm: c.rearm.on.then_some(c.rearm.spend),
            size_cap: c.size_cap,
            ml: c.c43.ml,
            wh_loss: (c.wh_loss_n, c.wh_loss),
            hl: (c.hl_pct, c.hl_loss, c.hl_win),
            bd: match c.bd { Some(psbd::Gate::List { min, slots }) => Some((min, slots)), _ => None },
            curve: c.g43.as_ref().and_then(|g| g.curve_deep),
            min_age: c.min_age_slots,
            exit_ms: c.exit_ms,
            tp: c.tp,
            sl: c.sl,
            grp_live: false,
            grp_pct: psgrp47::T2_PCT,
            grp_whale_in: false,
            grp_avail: c.grpsign,
            rearm_cap: c.rearm_cap47,
            pause: c.pause47.0,
            pause_n: c.pause47.1,
            pause_now: false,
            rf: c.rearm_fleet,
            rf_live: c.rearm_fleet_live,
            fresh: c.fresh_skip,
            fresh_live: c.fresh_live,
            rg: c.rival_gate,
            rg_live: c.rival_live,
            rg_slots: c.rival_slots,
            fresh_ra_f1: c.fresh_ra_f1,
            t2_k: c.k, drop: c.drop, deep_drop: c.deep_drop, whale_pct: c.whale_pct, window_slots: c.window_slots, exit_slots: c.exit_slots, fee_budget: c.fee_budget, max_fills: c.max_fills,
            rearm_gap: c.rearm.on.then_some(c.rearm.gap), rearm_stop: c.rearm.on.then_some((c.rearm.stop.n, c.rearm.stop.m)), pd7_k: c.pd7.on.then_some(c.pd7.k), lone: c.lone_whale_slots,
        }
    }
    /// each key's value as the records show it
    pub fn get(&self, k: &str) -> serde_json::Value {
        use serde_json::json;
        match k {
            "floors" => floors_s(self.floors).into(),
            "wh_kinds" => kinds_s(self.wh_kinds).into(),
            "size_t2" => json!(self.size_t2 as f64 / 1e9),
            "size_rearm" => self.size_rearm.map_or(serde_json::Value::Null, |s| json!(s as f64 / 1e9)),
            "mint_ledger_sol" => self.ml.map_or(serde_json::Value::Null, |l| json!(sol(l))),
            "wh_loss" => if self.wh_loss.0 == 0 { serde_json::Value::Null } else { format!("{}:{}", self.wh_loss.0, sol(self.wh_loss.1)).into() },
            "holder_loss" => if self.hl.0 == 0.0 { serde_json::Value::Null } else { format!("{}:{}:{}", self.hl.0, sol(self.hl.1), sol(self.hl.2)).into() },
            "botdepth" => self.bd.map_or(serde_json::Value::Null, |(m, s)| format!("{m}:{s}").into()),
            "curve_deep_pct" => self.curve.map_or(serde_json::Value::Null, |d| json!(d)),
            "min_age_slots" => json!(self.min_age),
            "exit_ms" => json!(self.exit_ms),
            "tp" => json!(self.tp),
            "sl" => json!(self.sl),
            "grp_t2" => (if self.grp_live { "live" } else { "log" }).into(),
            "grp_t2_pct" => json!(self.grp_pct),
            "grp_t2_whale" => (if self.grp_whale_in { "in" } else { "out" }).into(),
            "rearm_max_per_mint" => json!(self.rearm_cap),
            "pause_window" => pause_str(&self.pause[..self.pause_n as usize]).into(),
            "pause_now" => (if self.pause_now { "on" } else { "off" }).into(),
            "rearm_fleet" => if self.rf.is_none() { "off".into() } else { (if self.rf_live { "live" } else { "log" }).into() },
            "rearm_fleet_spec" => self.rf.map_or(serde_json::Value::Null, |(n, k)| format!("{n}:{k}").into()),
            "rival_gate" => if self.rg.is_none() { "off".into() } else { (if self.rg_live { "live" } else { "log" }).into() },
            "rival_gate_spec" => self.rg.map_or(serde_json::Value::Null, |(a, b, c)| format!("{a}:{b}:{c}").into()),
            "fresh_skip_ra_def" => if self.fresh.is_none() { serde_json::Value::Null } else { (if self.fresh_ra_f1 { "f1" } else { "f3" }).into() },
            "fresh_skip" => if self.fresh.is_none() { "off".into() } else { (if self.fresh_live { "live" } else { "log" }).into() },
            "fresh_skip_spec" => self.fresh.map_or(serde_json::Value::Null, |(a, b)| format!("{a}:{b}").into()),
            "t2_k" => json!(self.t2_k), "t2_drop" => json!(self.drop), "t2_deep_drop" => json!(self.deep_drop), "whale_pct" => json!(self.whale_pct), "t2_window_slots" => json!(self.window_slots),
            "t2_exit_slots" => json!(self.exit_slots), "fee_budget_sol" => json!(self.fee_budget as f64 / 1e9), "max_fills" => json!(self.max_fills),
            "rearm_gap" => self.rearm_gap.map_or(serde_json::Value::Null, |g| json!(g)), "rearm_quiet_stop" => self.rearm_stop.map_or(serde_json::Value::Null, |(n, m)| format!("{n}:{m}").into()),
            "predl7_k" => self.pd7_k.map_or(serde_json::Value::Null, |k| json!(k)), "lone_whale_slots" => json!(self.lone), "rival_gate_slots" => json!(self.rg_slots),
            _ => serde_json::Value::Null,
        }
    }
}

/// the control file's new keys: per key Ok(Some(value text)) / Ok(None) absent / Err(why)
pub type Raw = BTreeMap<&'static str, std::result::Result<serde_json::Value, String>>;

/// the file's new keys (an unreadable / non-object file: Err, everything stays)
pub fn ctl47_parse(b: &[u8]) -> std::result::Result<Raw, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut r = Raw::new();
    for k in KEYS.iter().chain(KEYS2.iter()) {
        if let Some(x) = o.get(*k).filter(|x| !x.is_null()) { r.insert(k, Ok(x.clone())); }
    }
    Ok(r)
}

fn num(x: &serde_json::Value, lo: f64, hi: f64, what: &str) -> std::result::Result<f64, String> {
    let f = x.as_f64().or_else(|| x.as_str().and_then(|s| s.trim().parse().ok())).ok_or_else(|| format!("'{x}' is not a number ({what})"))?;
    if !(f.is_finite() && f >= lo && f <= hi) { return Err(format!("{f} out of bounds [{lo}, {hi}] ({what})")); }
    Ok(f)
}
/// dip62m: a whole number in lo..=hi
fn whole(x: &serde_json::Value, lo: f64, hi: f64, what: &str) -> std::result::Result<u64, String> {
    let f = num(x, lo, hi, what)?;
    if f.fract() != 0.0 { return Err(format!("{f}: a whole number ({what})")); }
    Ok(f as u64)
}
/// dip62f: the size keys' range as a refusal says it
const SIZE_WHAT: &str = "SOL in (0, 2] and <= --max-sol";
fn text(x: &serde_json::Value) -> std::result::Result<&str, String> { x.as_str().ok_or_else(|| format!("'{x}' is not a string")) }

/// one key's new value from its raw value (`start`: the start values; `cur`: the values now). Err: refused (the old value stays)
pub fn key_apply(k: &str, x: &serde_json::Value, start: &Vals, v: &mut Vals) -> std::result::Result<(), String> {
    match k {
        "floors" => {
            if start.floors.is_none() { return Err("ignored: needs --presend-live-guard holders at start".into()); }
            v.floors = Some(match text(x)? { "off" => 0, "t2" => 1, "all" => 2, s => return Err(format!("'{s}' (off | t2 | all)")) });
        }
        "wh_kinds" => v.wh_kinds = match text(x)? { "t2" => 1, "rearm" => 2, "all" => 3, s => return Err(format!("'{s}' (t2 | rearm | all)")) },
        "size_t2" => {
            // dip62f: up and down: (0, 2] SOL, never above --max-sol (dip62e: (0, the start size])
            let s = num(x, f64::MIN_POSITIVE, start.size_cap as f64 / 1e9, SIZE_WHAT)?;
            v.size_t2 = ((s * 1e9).round() as u64).min(start.size_cap).max(1);
        }
        "size_rearm" => {
            if start.size_rearm.is_none() { return Err("ignored: needs --presend-live-rearm on".into()); }
            let s = num(x, f64::MIN_POSITIVE, start.size_cap as f64 / 1e9, SIZE_WHAT)?;
            v.size_rearm = Some(((s * 1e9).round() as u64).min(start.size_cap).max(1));
        }
        "mint_ledger_sol" => {
            if start.ml.is_none() { return Err("ignored: needs --presend-live-mint-ledger at start".into()); }
            v.ml = Some((num(x, 0.01, 1.0, "SOL 0.01..1.0")? * 1e9).round() as i64);
        }
        "wh_loss" => {
            if start.wh_loss.0 == 0 { return Err("ignored: needs --presend-live-wh-loss at start".into()); }
            v.wh_loss = pswh::wh_loss_parse(text(x)?).map_err(|e| e.to_string())?;
        }
        "holder_loss" => {
            if start.hl.0 == 0.0 { return Err("ignored: needs --presend-live-holder-loss at start".into()); }
            v.hl = pshl::hl_parse(text(x)?).map_err(|e| e.to_string())?;
        }
        // dip62m: "botdepth": "live" | "log" is the MODE's old spelling (the ledger reader's; now also "botdepth_mode"): not a spec,
        // nothing to refuse here (the spec stays the start's, as with the key absent)
        "botdepth" if matches!(x.as_str(), Some("live" | "log")) => {}
        "botdepth" => {
            if start.bd.is_none() { return Err("ignored: needs --presend-live-botdepth MIN:SLOTS (the list gate) at start".into()); }
            v.bd = Some(psbd::spec_parse(text(x)?).map_err(|e| e.to_string())?);
        }
        "curve_deep_pct" => {
            if start.curve.is_none() { return Err("ignored: needs --presend-live-guard-curve-deep at start".into()); }
            v.curve = Some(num(x, 0.05, 0.95, "D 0.05..0.95")?);
        }
        "min_age_slots" => v.min_age = num(x, 0.0, 50.0, "slots 0..50")?.round() as u64,
        "exit_ms" => {
            if start.exit_ms == 0 { return Err("ignored: needs --presend-live-exit-ms > 0 at start".into()); }
            v.exit_ms = num(x, 50.0, 10_000.0, "ms 50..10000")?.round() as u64;
        }
        "tp" => v.tp = num(x, 0.02, 0.9, "0.02..0.9")?,
        "sl" => v.sl = num(x, 0.02, 0.9, "0.02..0.9")?,
        "grp_t2" => {
            let live = match text(x)? { "log" => false, "live" => true, s => return Err(format!("'{s}' (log | live)")) };
            if live && !start.grp_avail { return Err("ignored: needs --presend-live-grpsign-log on".into()); }
            v.grp_live = live;
        }
        "grp_t2_pct" => v.grp_pct = num(x, 1.0, 20.0, "% of supply 1..20")?,
        "rearm_max_per_mint" => {
            let f = num(x, 0.0, 10.0, "re-arm fills per mint 0..10 (0 = no cap)")?;
            if f.fract() != 0.0 { return Err(format!("{f}: a whole number 0..10")); }
            v.rearm_cap = f as u32;
        }
        "pause_window" => { (v.pause, v.pause_n) = pause_parse(text(x)?)?; }
        "rival_gate" => {
            if start.rg.is_none() { return Err("ignored: needs --presend-live-rival-gate R0:R2:AGE_H at start".into()); }
            v.rg_live = match text(x)? { "log" => false, "live" => true, s => return Err(format!("'{s}' (log | live)")) };
        }
        "rival_gate_spec" => {
            if start.rg.is_none() { return Err("ignored: needs --presend-live-rival-gate R0:R2:AGE_H at start".into()); }
            v.rg = Some(psrival49::spec_parse(text(x)?)?);
        }
        "fresh_skip_ra_def" => {
            if start.fresh.is_none() { return Err("ignored: needs --presend-live-fresh-skip T2PCT:RAPCT at start".into()); }
            v.fresh_ra_f1 = match text(x)? { "f1" => true, "f3" => false, s => return Err(format!("'{s}' (f1 | f3)")) };
        }
        "fresh_skip" => {
            if start.fresh.is_none() { return Err("ignored: needs --presend-live-fresh-skip T2PCT:RAPCT at start".into()); }
            v.fresh_live = match text(x)? { "log" => false, "live" => true, s => return Err(format!("'{s}' (log | live)")) };
        }
        "fresh_skip_spec" => {
            if start.fresh.is_none() { return Err("ignored: needs --presend-live-fresh-skip T2PCT:RAPCT at start".into()); }
            v.fresh = Some(fresh_parse(text(x)?)?);
        }
        "rearm_fleet" => {
            if start.rf.is_none() { return Err("ignored: needs --presend-live-rearm-fleet N:SLOTS at start".into()); }
            v.rf_live = match text(x)? { "log" => false, "live" => true, s => return Err(format!("'{s}' (log | live)")) };
        }
        "rearm_fleet_spec" => {
            if start.rf.is_none() { return Err("ignored: needs --presend-live-rearm-fleet N:SLOTS at start".into()); }
            v.rf = Some(psrfleet47::spec_parse(text(x)?)?);
        }
        "pause_now" => v.pause_now = match text(x)? { "on" => true, "off" => false, s => return Err(format!("'{s}' (on | off)")) },
        "grp_t2_whale" => v.grp_whale_in = match text(x)? { "out" => false, "in" => true, s => return Err(format!("'{s}' (out | in)")) },
        // dip62m (KEYS2)
        "t2_k" => v.t2_k = whole(x, 1.0, 20.0, "tries per slot 1..20")?,
        "t2_drop" => v.drop = num(x, 0.03, 0.5, "drop 0.03..0.5 (the limit is 1 - drop)")?,
        "t2_deep_drop" => { let d = num(x, 0.0, 0.5, "0 = off, or drop 0.03..0.5")?; if d != 0.0 && d < 0.03 { return Err(format!("{d}: 0 = off, or 0.03..0.5")); } v.deep_drop = d; }
        "whale_pct" => v.whale_pct = num(x, 2.0, 50.0, "% of supply 2..50")?,
        "t2_window_slots" => v.window_slots = whole(x, 1.0, 60.0, "slots 1..60")?,
        "t2_exit_slots" => v.exit_slots = whole(x, 1.0, 64.0, "slots 1..64")?,
        "fee_budget_sol" => v.fee_budget = ((num(x, f64::MIN_POSITIVE, 100.0, "SOL in (0, 100]")? * 1e9).round() as u64).max(1),
        "max_fills" => v.max_fills = whole(x, 0.0, 1e9, "fills, 0 = unlimited")?,
        "rearm_gap" => { if start.rearm_gap.is_none() { return Err("ignored: needs --presend-live-rearm on".into()); } v.rearm_gap = Some(whole(x, 1.0, 60.0, "slots 1..60")?); }
        "rearm_quiet_stop" => {
            if start.rearm_stop.is_none() { return Err("ignored: needs --presend-live-rearm on".into()); }
            let s = pq::QStop::parse(text(x)?).map_err(|e| e.to_string())?;
            v.rearm_stop = Some((s.n, s.m));
        }
        "predl7_k" => { if start.pd7_k.is_none() { return Err("ignored: needs --presend-live-predl7 on".into()); } v.pd7_k = Some(whole(x, 1.0, 50.0, "tries per armed slot 1..50")?); }
        "lone_whale_slots" => v.lone = whole(x, 0.0, 400.0, "slots 0..400 (0 = off)")?,
        "rival_gate_slots" => v.rg_slots = whole(x, 5.0, 100.0, "slots 5..100")?,
        _ => return Err("unknown key".into()),
    }
    Ok(())
}

/// the new keys' values from a parsed file: absent = start, bad = the old value stays (its error returned)
pub fn resolve(raw: &Raw, start: &Vals, cur: &Vals) -> (Vals, Vec<(&'static str, String)>) {
    let mut v = *start;
    let mut errs = Vec::new();
    for k in KEYS.iter().chain(KEYS2.iter()) {
        let Some(x) = raw.get(k) else { continue };
        let x = x.as_ref().expect("parse gives Ok");
        let mut t = v;
        match key_apply(k, x, start, &mut t) {
            Ok(()) => v = t,
            Err(e) => {
                // the old value stays
                let mut keep = v;
                copy_key(k, cur, &mut keep);
                v = keep;
                errs.push((*k, e));
            }
        }
    }
    (v, errs)
}
fn copy_key(k: &str, from: &Vals, to: &mut Vals) {
    match k {
        "floors" => to.floors = from.floors, "wh_kinds" => to.wh_kinds = from.wh_kinds, "size_t2" => to.size_t2 = from.size_t2,
        "size_rearm" => to.size_rearm = from.size_rearm, "mint_ledger_sol" => to.ml = from.ml, "wh_loss" => to.wh_loss = from.wh_loss,
        "holder_loss" => to.hl = from.hl, "botdepth" => to.bd = from.bd, "curve_deep_pct" => to.curve = from.curve, "min_age_slots" => to.min_age = from.min_age,
        "exit_ms" => to.exit_ms = from.exit_ms, "tp" => to.tp = from.tp, "sl" => to.sl = from.sl, "grp_t2" => to.grp_live = from.grp_live,
        "grp_t2_pct" => to.grp_pct = from.grp_pct, "grp_t2_whale" => to.grp_whale_in = from.grp_whale_in,
        "rearm_max_per_mint" => to.rearm_cap = from.rearm_cap, "pause_window" => { to.pause = from.pause; to.pause_n = from.pause_n; } "pause_now" => to.pause_now = from.pause_now,
        "rearm_fleet" => to.rf_live = from.rf_live, "fresh_skip" => to.fresh_live = from.fresh_live,
        "rival_gate" => to.rg_live = from.rg_live, "rival_gate_spec" => to.rg = from.rg, "fresh_skip_ra_def" => to.fresh_ra_f1 = from.fresh_ra_f1, "fresh_skip_spec" => to.fresh = from.fresh, "rearm_fleet_spec" => to.rf = from.rf,
        "t2_k" => to.t2_k = from.t2_k, "t2_drop" => to.drop = from.drop, "t2_deep_drop" => to.deep_drop = from.deep_drop, "whale_pct" => to.whale_pct = from.whale_pct, "t2_window_slots" => to.window_slots = from.window_slots,
        "t2_exit_slots" => to.exit_slots = from.exit_slots, "fee_budget_sol" => to.fee_budget = from.fee_budget, "max_fills" => to.max_fills = from.max_fills, "rearm_gap" => to.rearm_gap = from.rearm_gap,
        "rearm_quiet_stop" => to.rearm_stop = from.rearm_stop, "predl7_k" => to.pd7_k = from.pd7_k, "lone_whale_slots" => to.lone = from.lone, "rival_gate_slots" => to.rg_slots = from.rg_slots, _ => {}
    }
}

/// the sender's view of the new keys (it applies them to its own Cfg copy when `ver` moves: one relaxed load per loop otherwise)
#[derive(Default)]
pub struct Sh47 { pub ver: AtomicU64, pub ov: Mutex<Option<(Option<psbd::Gate>, Option<f64>, bool)>>,
    /// dip61: the re-arm tries' CU price + 1 (0 = not set: the run's / the tier's), read by the sender at every re-arm try
    pub rearm_cu: AtomicU64,
    /// dip62g: the lanes switched off ("lanes_off"; ps62g::mask bits; 0 = none: the sender's pick is dip62f's), read at every try
    pub lanes_off: AtomicU64,
    /// dip62g: tries whose planned lane was off (moved to a lane that is on)
    pub lanes_moved: AtomicU64,
    /// dip62m: the drop and the deep drop once a hot key moved one ("t2_drop" / "t2_deep_drop"; None: the start flags')
    pub drops: Mutex<Option<(f64, f64)>>,
    /// dip110 "blocklist_send_ra": the per-order blocklist's mode for RE-ARM's own windows: 0 = absent (as "blocklist_send" says), 1 = log, 2 = live
    pub bl_send_ra: std::sync::atomic::AtomicU8,
    /// dip90 part 3: the GATE TAP's sender <-> main loop part (ps90_gate.rs; idle with the tap off: one relaxed load per attempt record)
    pub gate: super::ps90_gate::GateSh,
    /// dip91: the RECORD rules' sender <-> main loop part (ps91_rec.rs; idle with every rec key absent: one relaxed load per try)
    pub rec: super::ps91_rec::RecSh,
    /// dip92 RECON: the slots the main loop approved for its live windows (empty while it has none)
    pub rec1: super::ps92_rec1::Rec1Sh,
    /// dip94: the SEND PLAN's sender <-> main loop part (ps94_sp1.rs; idle without its keys: one load per pass)
    pub sp1: super::ps94_sp1::Sp1Sh,
    /// dip105 GBX: the sender's and the helpers' part (ps105_gbx.rs; idle without its keys: one relaxed load per sent try)
    pub gbx: super::ps105_gbx::GbxSh,
    /// dip93: SEER's approved slots with their numbers, the state arms' ended windows (ps93_both.rs)
    pub both: super::ps93_both::BothSh,
    /// dip98 SIZE BY FLAGS: the open windows' flags per slot, the sizes (ps98_fsz.rs; one load per due try without its keys)
    pub fs98: super::ps98_fsz::Fs98Sh,
    /// dip102 SELLER: its live window's coin-slots (ps101_sl1live.rs; empty while it has none: one relaxed load per window per pass)
    pub sl1: super::ps101_sl1live::ShS,
    /// dip111 SELLER2: its live window's coin-slots, as SELLER's; its keys the sender reads (ps112_sl2live.rs)
    pub sl2: super::ps101_sl1live::ShS, pub sw2: super::ps112_sl2live::Sw2,
    /// dip112 SWEEP: the same two (ps114_sw1live.rs)
    pub sw1: super::ps101_sl1live::ShS, pub sww: super::ps114_sw1live::SwW,
    /// dip113: more tries by the kind of leader, for SELLER and for SELLER2 (ps116_more.rs)
    pub more1: super::ps116_more::More, pub more2: super::ps116_more::More,
    /// dip114 SELLER 3: its live windows' coin-slots, SELLER2's sending keys copied for it, its tries over 8 counted (ps119_sl3live.rs)
    pub sl3: super::ps101_sl1live::ShS, pub sw3: super::ps112_sl2live::Sw2, pub more3: super::ps116_more::More,
    /// dip115 MARKHOR 2's curve part: the same three of its own (ps124_mk2live.rs)
    pub mk2: super::ps101_sl1live::ShS, pub swm: super::ps112_sl2live::Sw2, pub morem: super::ps116_more::More, /// dip119 SELLER 3's sending plan 2: its keys for the sender (ps125_sl3plan2.rs)
    pub p2: super::ps125_sl3plan2::Sh2 }

impl Sh47 {
    #[inline]
    pub fn more(&self, arm: usize) -> Option<&super::ps116_more::More> { match arm { super::ps90_x::SL1 => Some(&self.more1), super::ps90_x::SL2 => Some(&self.more2), super::ps90_x::SL3 => Some(&self.more3), super::ps90_x::MK2 => Some(&self.morem), _ => None } }
    /// dip110 "blocklist_send_ra" (None: absent, RE-ARM follows "blocklist_send")
    #[inline]
    pub fn bl_send_ra(&self) -> Option<bool> { match self.bl_send_ra.load(Ordering::Relaxed) { 0 => None, x => Some(x == 2) } }
}

/// the sender's check, at the top of its loop: the botdepth gate, the CURVE band's D, floors on re-arm windows
pub fn sender_sync(sh: &Sh47, seen: &mut u64, cfg: &mut Cfg) {
    let v = sh.ver.load(Ordering::Acquire);
    if v == *seen { return; }
    *seen = v;
    if let Some((bd, curve, fr)) = *sh.ov.lock().unwrap() {
        cfg.bd = bd;
        if let Some(g) = cfg.g43.as_mut() { g.curve_deep = curve; g.floor_rearm = fr; }
    }
    // dip62m: the limits' drops (nothing until a key moved one)
    if let Some((d, dd)) = *sh.drops.lock().unwrap() { cfg.drop = d; cfg.deep_drop = dd; }
}

/// the published filter state (fv, fh, the compact object)
#[derive(Clone, Debug)]
pub struct Fs { pub fv: u64, pub fh: String, pub obj: Arc<serde_json::Value> }

/// the writer thread's stamp for records built off the main loop (the sender's probe / withheld records): the state now
pub static FV_NOW: AtomicU64 = AtomicU64::new(0);
pub static FH_NOW: Mutex<String> = Mutex::new(String::new());

/// records that carry fv / fh (+ "filters" for fill / realized: the window's ARM state)
pub fn stamped(ev: &str) -> bool {
    matches!(ev, "presend_live_arm" | "presend_live_skip" | "presend_live_fill" | "presend_live_realized" | "presend_live_exit" | "presend_live_filter_ab"
        | "presend_live_dump_exit" | "presend_live_close") || ev.starts_with("presend_live_probe")
}
/// the writer's stamp of a record built off the main loop (no fv yet)
pub fn writer_stamp(v: &mut serde_json::Value) {
    let Some(ev) = v["ev"].as_str() else { return };
    // the sender's tries: fv only (they are many)
    if ev == "presend_attempt" { if v.get("fv").is_none() { v["fv"] = FV_NOW.load(Ordering::Relaxed).into(); } return; }
    if !(ev.starts_with("presend_live_probe") || ev == "presend_live_filter_ab" || ev == "presend_live_rearm_fleet") || v.get("fv").is_some() { return; }
    v["fv"] = FV_NOW.load(Ordering::Relaxed).into();
    v["fh"] = FH_NOW.lock().unwrap().clone().into();
}

/// dip47's main-loop state (PsLive::f47)
#[derive(Default)]
pub struct F47 {
    pub start: Option<Vals>,
    pub cur: Option<Vals>,
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub ctl_changes: u64, pub ctl_errors: u64,
    /// the filter state: the last published, its map (the diff base), the other readers' change counters seen, the last auto check
    pub fs: Option<Fs>,
    pub map: BTreeMap<String, serde_json::Value>,
    pub seen: u64,
    pub auto_at: Option<Instant>,
    /// per window: its ARM state; per position (pid): its exit values (exit_ms, tp, sl) when they differ from the start's
    pub wfs: FxHashMap<u64, Fs>,
    pub wq: VecDeque<u64>,
    pub px: BTreeMap<u64, (u64, f64, f64)>,
    /// dip62m: per position (pid) its slot timer when "t2_exit_slots" was not the start's at its opening
    pub pxs: BTreeMap<u64, u64>,
    /// dip62f: per T2 window armed at a size that is not the start's (the "size_t2" key): its size (bounded; else: cfg.spend)
    pub ws: FxHashMap<u64, u64>,
    pub ws_q: VecDeque<u64>,
    pub grp_skips: u64,
    /// dip48 fresh-holders skip: per armed window its verdict at the arm (the fill record's "fresh_skip"; only with the flag)
    pub fresh_w: FxHashMap<u64, serde_json::Value>,
    /// re-arm FILLS per mint this run (the re-arm cap's count)
    pub rfills: FxHashMap<Pk, u32>,
    /// the pause under way (its text: "23:00-02:00" / "manual"), arms skipped in pauses, the test clock (UTC ns)
    pub pause_on: Option<String>,
    pub pause_skips: u64,
    pub pause_cur: u64,
    pub clock_ns: Option<u64>,
    /// the time the stamping took (ns, main loop) and how many records
    pub stamp_ns: std::cell::Cell<u64>, pub stamp_n: std::cell::Cell<u64>,
}

pub fn fh_of(obj: &serde_json::Value) -> String {
    use sha2::Digest;
    let h = sha2::Sha256::digest(obj.to_string().as_bytes());
    h[..4].iter().map(|b| format!("{b:02x}")).collect()
}

impl PsLive {
    /// the re-arm cap hit on `mint`: (its re-arm fills, the cap); None: no cap / below it
    pub(super) fn rearm_cap47(&self, mint: &Pk) -> Option<(u32, u32)> {
        let cap = self.f47.cur.map_or(self.cfg.rearm_cap47, |v| v.rearm_cap);
        if cap == 0 { return None; }
        let n = self.f47.rfills.get(mint).copied().unwrap_or(0);
        (n >= cap).then_some((n, cap))
    }
    /// the pause now (the window's text / "manual"); None: not paused
    fn pause_now47(&self) -> Option<String> {
        let v = self.f47.cur?;
        if v.pause_now { return Some("manual".into()); }
        if v.pause_n == 0 { return None; }
        let m = pkt_min(self.f47.clock_ns.unwrap_or_else(arbx::feeds::clock::real_ns));
        pause_hit(&v.pause[..v.pause_n as usize], m).map(|w| pause_str(&[w]))
    }
    /// the pause's entry / exit: one mode record + one line each (from tick and before every arm)
    pub(super) fn pause47_tick(&mut self) {
        let now = self.pause_now47();
        if now == self.f47.pause_on { return; }
        let t = arbx::feeds::clock::now_ns();
        let was = self.f47.pause_on.clone();
        match (&was, &now) {
            (_, Some(w)) => {
                self.f47.pause_cur = 0;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "pause_window": "on", "window": w, "tz": "PKT", "t": t}));
                self.line(format!("  PRESEND LIVE PAUSE WINDOW ON {w} PKT: no new arms (open positions exit as usual)"));
            }
            (Some(w), None) => {
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "pause_window": "off", "window": w, "tz": "PKT", "skipped": self.f47.pause_cur, "t": t}));
                self.line(format!("  PRESEND LIVE PAUSE WINDOW OFF {w} PKT: {} arms skipped", self.f47.pause_cur));
            }
            (None, None) => {}
        }
        self.f47.pause_on = now;
    }
    /// an arm (T2 / wide / re-arm) asked during a pause: counted ("pause_window", no record per trigger) -> true = do not arm
    pub(super) fn paused47(&mut self) -> bool {
        if self.f47.cur.is_none_or(|v| v.pause_n == 0 && !v.pause_now) { return false; }
        self.pause47_tick();
        if self.f47.pause_on.is_none() { return false; }
        self.f47.pause_skips += 1;
        self.f47.pause_cur += 1;
        *self.st.skips.entry("pause_window").or_default() += 1;
        true
    }

    /// dip55: the pause is on now, asked WITHOUT counting (an MH1 plan never enters the T2 skip counts / the pause period's skipped arms)
    pub(super) fn paused47_peek(&mut self) -> bool {
        if self.f47.cur.is_none_or(|v| v.pause_n == 0 && !v.pause_now) { return false; }
        self.pause47_tick();
        self.f47.pause_on.is_some()
    }

    /// dip48 the fresh-holders verdict of a lane (`rearm`) at its arm: None = the flag off / the lane off; .3 = skip now (live and >= thr)
    pub(super) fn fresh48(&mut self, rearm: bool, pct: f64, n: usize) -> Option<Fr> {
        let v = self.f47.cur?;
        let (a, b) = v.fresh?;
        let thr = if rearm { b } else { a };
        if thr <= 0.0 { return None; }
        if self.f47.fresh_w.len() > 8192 { self.f47.fresh_w.clear(); }
        Some((pct, n, thr, v.fresh_live && pct >= thr))
    }

    fn v47(&self) -> Vals { self.f47.cur.unwrap_or_else(|| Vals::from_cfg(&self.cfg)) }
    /// the T2 window size now (the start's without a size_t2 key)
    pub(super) fn size_t2_47(&self) -> u64 { self.f47.cur.map_or(self.cfg.spend, |v| v.size_t2) }
    /// dip62f: a T2 window armed at `spend`: kept when it is not the start size (its fill / orphan / value ratios read it: w_spend)
    pub(super) fn f47_t2_size(&mut self, w: u64, spend: u64) {
        if spend == self.cfg.spend { return; }
        self.f47.ws.insert(w, spend);
        self.f47.ws_q.push_back(w);
        while self.f47.ws_q.len() > 8192 { if let Some(o) = self.f47.ws_q.pop_front() { self.f47.ws.remove(&o); } }
    }
    /// floors on this window's tries? (false: an empty floor set; the start flag's when no key)
    pub(super) fn floors_off_47(&self) -> bool { self.f47.cur.and_then(|v| v.floors) == Some(0) }
    /// grp_t2 live and its threshold
    pub(super) fn grp_t2_47(&self) -> Option<(f64, bool)> { self.f47.cur.filter(|v| v.grp_live).map(|v| (v.grp_pct, v.grp_whale_in)) }
    /// a position's exit values (exit_ms, tp, sl): the ones at its opening
    pub(super) fn exit47(&self, pid: u64) -> (u64, f64, f64) { self.f47.px.get(&pid).copied().unwrap_or((self.cfg.exit_ms, self.cfg.tp, self.cfg.sl)) }

    /// start: the start values, the control file's first read, the filter state fv 0, the banner
    pub(super) fn f47_start(&mut self) {
        let s = Vals::from_cfg(&self.cfg);
        self.f47.start = Some(s);
        self.f47.cur = Some(s);
        self.sh.rf.set(s.rf, s.rf_live);
        self.sh.rg.set(s.rg, s.rg_slots, s.rg_live);
        if let Some(p) = self.cfg.ledger_ctl.clone() {
            // dip52: with --presend-live-predl7 on the line names its key too (without the flag: dip51b's line)
            self.line(format!("DIP47 CONTROL KEYS ({p}): {}{} (absent = the start flag; bad = the old value stays)", KEYS.iter().copied().collect::<Vec<_>>().join(", "),
                format!("{}{}", if self.pd7.is_some() { if self.g58_fs().is_some() { ", predl7 (dip52: off | log | live; absent = log), pd7_grp (dip58: log | live; absent = the start flag)" } else { ", predl7 (dip52: off | log | live; absent = log)" } } else { "" }, if self.mh1_lv() { ", mh1 (dip55: off | log | live; absent = log), mh1_size, mh1_k, mh1_max_windows, mh1_max_positions, mh1_tps, mh1_max_fills, mh1_fee_budget, mh1_loss_cap, mh1_minutes (absent = the start flag)" } else if self.mh1.is_some() { ", mh1 (dip53: off | log; absent = log)" } else { "" }) + if self.ss55.as_ref().is_some_and(|x| x.cfg.tip.is_some()) { ", sell_tip (dip55: off | ab | on; absent = the start mode)" } else { "" }
                + if self.wf1.is_some() { if self.wf1l_on() { ", wf1 (dip62: off | log | live; absent = log) + wf1_size / wf1_k / ... (its budgets)" } else { ", wf1 (dip56: off | log; absent = log; live refused)" } } else { "" }
                + if self.bt.is_some() { ", bt1, bt2 (dip57: off | log | live; absent = log; live needs --presend-live-bt-live-allow on), bt_size, bt_k, bt_exit_slots, bt_cut, bt_max_windows, bt_max_positions, bt_tps, bt_max_fills, bt_fee_budget, bt_loss_cap, bt_minutes, bt_night (absent = the start value)" } else { "" }
                + if self.bt.as_ref().is_some_and(|d| d.show_lim) { ", bt1_limit, bt2_limit (dip59: curve fraction of the close 0.85..0.99; absent = the start flag)" } else { "" }
                + if self.bt.as_ref().is_some_and(|d| d.show_x) { ", bt1_exit, bt2_exit (dip59: timer | quiet), bt1_quiet_slots, bt2_quiet_slots, bt1_min_hold, bt2_min_hold, bt1_exit_cap, bt2_exit_cap (absent = the start flag)" } else { "" }
                + if self.bt.as_ref().is_some_and(|d| d.show_h) { ", bt1_max_holder_pct, bt1_max_bundle_pct, bt1_min_age_slots, bt1_min_fpnb_bots, bt1_cr_loss, bt2_max_holder_pct, bt2_max_bundle_pct, bt2_min_age_slots, bt2_min_fpnb_bots, bt2_cr_loss, bt_fpnb_slots (dip60: % of the supply / slots / bots / N:SOL, 0 = off; absent = the start flag)" } else { "" }
                + if self.d61.show { ", bt_gap_ms, bt_lead_ms, bt_deadline_slots, bt1_k, bt2_k, bt_cu_price, rearm_k, rearm_cu_price (dip61: BT try timing / deadline, per-kind tries and CU price; absent = the start flag)" } else { "" }
                // dip62g
                + &format!(", lanes_off (dip62g: a list of send lanes no pre-send try of any kind may use, of {}; \"\" / [] / absent = none off)", self.d62g.names.join(", "))
                // dip62h: only with --presend-live-bt-crexit (else dip62g's line)
                + if self.bt.as_ref().is_some_and(|d| d.cfg.crx.is_some()) { ", bt_crexit (dip62h: off | log, the BT creator-exit annotation; log only; absent = the start flag)" } else { "" }
                // dip62i: only with --presend-live-pd7-rival (else dip62h's line)
                + if self.d62i.cfg.on { ", pd7_rival (dip62i: off | log | live, the PD7 rival gate; absent = log), pd7_rival_max (0..15 rivals; absent = the start flag)" } else { "" }
                // dip62j: only with --presend-live-breaker (else dip62i's line)
                + if self.cfg.breaker.on() { ", breaker_spec (dip62j: the circuit breaker's rule N:L:W:P, L in SOL or a percent of the position's cost with %, e.g. \"2:14%:30:45\"; absent = the start flag)" } else { "" }));
            self.f47.ctl = Some((p, None, Instant::now()));
            self.ctl47_check(true);
        }
        self.fs_refresh("start");
    }

    /// the control file's new keys (every ~10 s from tick; `force`: now)
    pub(super) fn ctl47_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.f47.ctl.clone() else { return };
        if !force && at.elapsed() < Duration::from_secs(10) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.f47.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.f47.ctl.as_mut() { c.1 = mt; }
        match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| ctl47_parse(&b)) {
            Ok(raw) => self.ctl47_apply(&raw, &path),
            Err(e) => {
                self.f47.ctl_errors += 1;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "err": e, "path": path, "dip47": true, "t": arbx::feeds::clock::now_ns()}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip47: control file {path} NOT read ({e}): the values stay"));
            }
        }
    }

    /// apply a parsed file (tests call it directly)
    pub(super) fn ctl47_apply(&mut self, raw: &Raw, path: &str) {
        let (Some(start), Some(cur)) = (self.f47.start, self.f47.cur) else { return };
        let (new, errs) = resolve(raw, &start, &cur);
        for (k, e) in &errs {
            self.f47.ctl_errors += 1;
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "value": raw.get(k).and_then(|x| x.as_ref().ok()).cloned(), "kept": cur.get(k), "path": path, "dip47": true, "t": arbx::feeds::clock::now_ns()}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip47: \"{k}\" REFUSED ({e}): stays {}", cur.get(k)));
        }
        let ch: Vec<(&str, serde_json::Value, serde_json::Value)> = KEYS.iter().chain(KEYS2.iter()).filter_map(|k| { let (o, n) = (cur.get(k), new.get(k)); (o != n).then_some((*k, o, n)) }).collect();
        if ch.is_empty() { return; }
        self.f47_set(new);
        self.f47.ctl_changes += 1;
        let mut now = serde_json::Map::new();
        let mut was = serde_json::Map::new();
        for (k, o, n) in &ch { now.insert(k.to_string(), n.clone()); was.insert(k.to_string(), o.clone()); }
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip47": now, "was": {"dip47": was}, "path": path, "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  PRESEND LIVE LEDGER MODES dip47: {} ({path}){}", ch.iter().map(|(k, o, n)| format!("{k} {o} -> {n}")).collect::<Vec<_>>().join(", "),
            if ch.iter().any(|(k, _, _)| KEYS2.contains(k)) { format!(" | {KEYS2_WHEN}") } else { String::new() }));
        self.fs_refresh("control");
    }

    /// the values into the engine: the main loop's Cfg, the re-arm's size, the sender's copy
    pub(super) fn f47_set(&mut self, v: Vals) {
        let old = self.f47.cur;
        self.f47.cur = Some(v);
        self.cfg.wh_kinds = v.wh_kinds;
        self.cfg.c43.ml = v.ml;
        (self.cfg.wh_loss_n, self.cfg.wh_loss) = v.wh_loss;
        (self.cfg.hl_pct, self.cfg.hl_loss, self.cfg.hl_win) = v.hl;
        self.cfg.min_age_slots = v.min_age;
        if let (Some(rm), Some(s)) = (self.rm.as_mut(), v.size_rearm) { rm.cfg.spend = s; }
        if let Some((min, slots)) = v.bd { self.cfg.bd = Some(psbd::Gate::List { min, slots }); }
        if let Some(g) = self.cfg.g43.as_mut() {
            g.curve_deep = v.curve;
            if let Some(f) = v.floors { g.floor_rearm = f == 2; }
        }
        // dip62m (KEYS2): only a value a key MOVED is written (no key: nothing here touches the run's Cfg)
        if let Some(o) = old {
            if o.t2_k != v.t2_k { self.cfg.k = v.t2_k; }
            if o.window_slots != v.window_slots { self.cfg.window_slots = v.window_slots; }
            if o.fee_budget != v.fee_budget { self.cfg.fee_budget = v.fee_budget; }
            if o.max_fills != v.max_fills { self.cfg.max_fills = v.max_fills; }
            if o.lone != v.lone { self.cfg.lone_whale_slots = v.lone; }
            // the detector's trigger and the wide-dumper band's top together
            if o.whale_pct != v.whale_pct { self.cfg.whale_pct = v.whale_pct; self.det.whale_pct = v.whale_pct; }
            if let Some(rm) = self.rm.as_mut() {
                if let (true, Some(g)) = (o.rearm_gap != v.rearm_gap, v.rearm_gap) { rm.cfg.gap = g; }
                if let (true, Some((n, m))) = (o.rearm_stop != v.rearm_stop, v.rearm_stop) { rm.cfg.stop = pq::QStop { n, m }; }
            }
            if let (true, Some(d), Some(k)) = (o.pd7_k != v.pd7_k, self.pd7.as_mut(), v.pd7_k) { d.cfg.k = k; }
            if o.rg_slots != v.rg_slots {
                self.cfg.rival_slots = v.rg_slots;
                // the PD7 rival gate counts over the same slots
                if self.d62i.cfg.on { self.sh.rv7.set(self.d62i.mode, self.d62i.max, v.rg_slots); }
            }
            if (o.drop, o.deep_drop) != (v.drop, v.deep_drop) {
                self.cfg.drop = v.drop; self.cfg.deep_drop = v.deep_drop;
                *self.sh.f47.drops.lock().unwrap() = Some((v.drop, v.deep_drop));
                self.sh.f47.ver.fetch_add(1, Ordering::Release);
            }
        }
        // the re-arm fleet rule: the sender reads these atomics
        self.sh.rf.set(v.rf, v.rf_live);
        self.sh.rg.set(v.rg, v.rg_slots, v.rg_live);
        let fr = self.cfg.g43.as_ref().is_some_and(|g| g.floor_rearm);
        let sender = (self.cfg.bd, self.cfg.g43.as_ref().and_then(|g| g.curve_deep), fr);
        let was = old.map(|o| (o.bd, o.curve, o.floors));
        if was != Some((v.bd, v.curve, v.floors)) {
            *self.sh.f47.ov.lock().unwrap() = Some(sender);
            self.sh.f47.ver.fetch_add(1, Ordering::Release);
            // floors off / back on: the armed windows take their sets again
            if old.and_then(|o| o.floors) != v.floors {
                let ms: Vec<Pk> = self.armed.keys().copied().collect();
                for m in ms { self.g43_refresh(&m); }
            }
        }
    }

    /// a position opened (pid): its exit values, when they differ from the start's
    pub(super) fn f47_pos_open(&mut self, pid: u64) {
        let v = self.v47();
        let x = (v.exit_ms, v.tp, v.sl);
        if x != (self.cfg.exit_ms, self.cfg.tp, self.cfg.sl) { self.f47.px.insert(pid, x); }
        while self.f47.px.len() > 4096 { let k = *self.f47.px.keys().next().unwrap(); self.f47.px.remove(&k); }
        // dip62m: its slot timer, when "t2_exit_slots" is not the start's now
        if v.exit_slots != self.cfg.exit_slots { self.f47.pxs.insert(pid, v.exit_slots); }
        while self.f47.pxs.len() > 4096 { let k = *self.f47.pxs.keys().next().unwrap(); self.f47.pxs.remove(&k); }
        // dip62f: a re-arm position's own exit (nothing while none is set)
        self.rx62_pos_open(pid);
    }

    // ---- filter state ---------------------------------------------------------------------------------------------------

    /// every hot key's mode / value now, and the start-only settings that decide
    pub(super) fn fs_map(&self) -> BTreeMap<String, serde_json::Value> {
        use serde_json::Value as V;
        let s = |x: bool| V::from(if x { "live" } else { "log" });
        let mut m: BTreeMap<String, V> = BTreeMap::new();
        let mut put = |k: &str, v: V| { m.insert(k.to_string(), v); };
        let off = || V::from("off");
        // dip37 ledgers
        put("whale", if self.cfg.wh_on() { s(self.hls.live[0]) } else { off() });
        put("holder", if self.cfg.hl_on() { s(self.hls.live[1]) } else { off() });
        put("mint_ledger", if self.cfg.c43.ml.is_some() { s(self.cfg.c43.ml_live) } else { off() });
        put("blocklist_send", if self.cfg.blocklist_send { s(self.sh.bl_send_live.load(Ordering::Relaxed)) } else { off() });
        // dip110: RE-ARM's own mode of it, only once "blocklist_send_ra" was set
        if let (true, Some(x)) = (self.cfg.blocklist_send, self.sh.f47.bl_send_ra()) { put("blocklist_send_ra", s(x)); }
        // dip62m: the bot depth gate's MODE under its own name (before: written as "botdepth" here and overwritten by the spec below,
        // so the mode never showed); only with the gate on
        if self.cfg.bd.is_some() { put("botdepth_mode", s(self.sh.bd.live.load(Ordering::Relaxed))); }
        // dip75: the re-arm lane's own bot-depth mode, only once "botdepth_rearm" was set
        if let (true, Some(x)) = (self.cfg.bd.is_some(), self.sh.bd.rearm_mode()) { put("botdepth_rearm", s(x)); }
        // dip78: the re-arm check's blocklist rule ("RA blocklist"), only once "blocklist_rearm" was set and with the blocklist on (absent = live, dip77)
        if let (true, Some(x)) = (self.bl.is_some(), self.hls.bl_rearm) { put("blocklist_rearm", s(x)); }
        // dip43 A9 arm-time gates
        for (i, k) in ps43::G43::KEYS.iter().enumerate() {
            let g = self.d43.g;
            let v = [g.quiet, g.quiet3a, g.create_slot, g.young_age, g.lone_whale, g.cr_loss, g.blocklist_arm, g.rearm, g.rearm_r5, g.breaker][i];
            put(k, s(v));
        }
        // FP-NOBOT / skip2 / s1
        match self.fp.as_ref() {
            Some(f) => {
                let md = f.gs.mode.load(Ordering::Relaxed);
                put("fpnb_t2", s(md & 1 != 0)); put("fpnb_rearm", s(md & 2 != 0));
                put("fpnb_strict", if self.cfg.c43.fp_strict.is_some() { s(f.gs.strict_live.load(Ordering::Relaxed)) } else { off() });
                put("skip2", if self.cfg.skip2_log { pslog36::mode_str(f.gs.s2_mode.load(Ordering::Relaxed)).into() } else { off() });
            }
            None => { for k in ["fpnb_t2", "fpnb_rearm", "fpnb_strict", "skip2"] { put(k, off()); } }
        }
        put("s1", if self.cfg.s1_log { pslog36::mode_str(self.s1.mode).into() } else { off() });
        match self.wd.as_ref() {
            Some(w) => {
                put("widedumper", s(w.wide.live));
                put("qf2", w.qf.as_ref().map_or(off(), |q| s(q.live)));
                if w.qf.is_some() { put("qf2_size", serde_json::json!(w.qf_size.unwrap_or(w.size) as f64 / 1e9)); put("qf2_min_age", w.filt.age_min.into()); }
            }
            None => { put("widedumper", off()); put("qf2", off()); }
        }
        put("stall", s(self.d43.stall_live));
        put("deadman", s(self.d43.deadman_live));
        put("fanout", if self.cfg.c43.fanout.is_some() { s(self.cfg.c43.fanout_live) } else { off() });
        put("curve_deep", if self.cfg.g43.as_ref().and_then(|g| g.curve_deep).is_some() { s(!self.sh.g43.curve_log.load(Ordering::Relaxed)) } else { off() });
        put("dump_exit", if self.cfg.dump_exit.is_some() { s(self.d43.dx_live) } else { off() });
        put("exit_lots", if self.cfg.b43.lots.is_some() { self.b43_mode().s().into() } else { off() });
        put("probe46", (if self.sh.p46.probe.load(Ordering::Relaxed) { "on" } else { "off" }).into());
        put("ab46", psprobe46::ab_names(self.sh.p46.ab.load(Ordering::Relaxed)).into());
        // dip47 new keys
        let v = self.v47();
        for k in KEYS.iter() { put(k, v.get(k)); }
        // dip62m (KEYS2): only a value that is not the start's (none: dip62l's state, its hash unchanged)
        if let Some(st) = self.f47.start { for k in KEYS2.iter() { if v.get(k) != st.get(k) { put(k, v.get(k)); } } }
        // dip62m: the kill switch's / profit lock's values once a key moved one
        for (k, x) in self.r62_fs() { put(k, x); }
        put("grpsign_log", self.cfg.grpsign.into());
        put("fleet_log", self.cfg.fleet.is_some().into());
        put("funder_log", self.cfg.funder_log.into());
        // dip48: only when on (off: dip47's state, its hash unchanged)
        if self.cfg.flow_log { put("flow_log", true.into()); }
        // dip52: only with the flag (without it: dip51b's state, its hash unchanged)
        if let Some(d) = self.pd7.as_ref() {
            put(ps52_predl7::KEY, d.mode.s().into());
            if d.exit_live != d.core.p.exit { put(ps52_predl7::KEY_EXIT, d.exit_live.into()); }      // dip54: only when it differs from the rule's (else dip53's state, its hash unchanged)
            // dip62f: the live PD7 size, only when it is not the start's (else dip62e's state, its hash unchanged)
            if d.size_live != d.cfg.size { put(ps52_predl7::KEY_SIZE, serde_json::json!(d.size_live as f64 / 1e9)); }
        }
        // dip58: only with --presend-live-pd7-grp log | live (without it: dip57's state, its hash unchanged)
        if let Some(m) = self.g58_fs() { put(ps58_pd7grp::KEY, m.into()); }
        // dip53: only with the flag
        if let Some(d) = self.mh1.as_ref() {
            // dip55: with the live interlock the mode can be "live" and the state carries MH1's values (without it: dip54's state, its hash unchanged)
            match self.mh1_fs() { Some((m, v)) => { put(ps53_mh1::KEY, m.s().into()); put("mh1_live", v); } None => put(ps53_mh1::KEY, d.mode.s().into()) }
        }
        // dip56: only with --presend-live-wf1 on (without it: dip55's state, its hash unchanged)
        // dip62: with the interlock the mode is off | log | live and the state carries WF1's live values (without it: dip61's line)
        match self.wf1l_fs() { Some((m, v)) => { put(ps56_wf1::KEY, m.s().into()); put("wf1_live", v); } None => { if let Some(d) = self.wf1.as_ref() { put(ps56_wf1::KEY, d.mode.s().into()); } } }
        // dip57: only with --presend-live-bt1 / -bt2 on (without them: dip56's state, its hash unchanged)
        if let Some(j) = self.bt_fs() { put("bt", j); }
        // dip61: only once one of its values is or was set (else dip60's state, its hash unchanged)
        if let Some(j) = self.d61_fs() { put("dip61", j); }
        // dip62f: the re-arm exit, only once one of its values is or was set (else dip62e's state, its hash unchanged)
        if let Some(j) = self.rx62_fs() { put("dip62f", j); }
        // dip62g: the lanes switched off, only once "lanes_off" is or was set (else dip62f's state, its hash unchanged)
        if let Some(j) = self.lo62_fs() { put(ps62g::KEY, j); }
        // dip62h: the BT creator-exit annotation, only once it is or was on (else dip62g's state, its hash unchanged)
        if let Some(j) = self.cx62_fs() { put(ps62h::KEY, j); }
        // dip62i: the PD7 rival gate, only with its flag (else dip62h's state, its hash unchanged)
        if let Some(j) = self.rv62_fs() { put(ps62i::KEY, j); }
        // dip62j: the breaker's rule, only once the hot key changed it (else dip62i's state, its hash unchanged)
        if let Some(j) = self.bk62_fs() { put(ps62j::KEY, j); }
        // dip62k: the value-list arms' modes and live size, only with the list flag (else dip62j's state, its hash unchanged)
        if let Some(kv) = self.v62_fs() { for (k, v) in kv { put(k, v); } }
        // dip62l: the TOOLMARK filter's mode, only with its flag (else dip62k's state, its hash unchanged)
        if let Some(j) = self.tm62_fs() { put(ps62l::KEY, j); }
        // dip65: the rug guard's keys, only once one was in the control file (else dip63's state, its hash unchanged)
        if let Some(j) = self.rg65_fs() { put("dip65", j); }
        // dip89: BUNDLEBAIT's keys, only once a mode key read log / live (else dip88's state, its hash unchanged)
        if let Some(j) = self.bb89_fs() { put("dip89_bundlebait", j); }
        if let Some(j) = self.cx68_fs() { put("dip68_crowdexit", j); }
        // dip79: CROWDEXIT2's keys and the buy table's, only once one was in the control file (else dip78's state, its hash unchanged)
        if let Some(j) = self.cx2_fs() { put("dip79_crowdexit2", j); }
        if let Some(j) = self.alt79_fs() { put("dip79_buy_alt", j); }
        if let Some(j) = self.mc68_fs() { put("dip68_mc1", j); }
        if let Some(j) = self.mc3_fs() { put("dip87_mc3", j); }
        if let Some(j) = self.bn1_fs() { put("dip90_bouncer", j); }
        if let Some(j) = self.sr1_fs() { put("dip90_seer", j); }
        if let Some(j) = self.bh90_fs() { put("dip90_behind", j); }
        if let Some(j) = self.gate90_fs() { put("dip90_gate", j); }
        if let Some(j) = self.rec91_fs() { put("dip91_rec", j); }
        if let Some(j) = self.rec1_fs() { put("dip92_recon", j); }
        if let Some(j) = self.sp1_fs() { put("dip94_sp1", j); }
        if let Some(j) = self.fs98_fs() { put("dip98_flag_size", j); }
        if let Some(j) = self.sz1_fs() { put("dip104_sizer", j); }
        if let Some(j) = self.fd94_fs() { put("dip94_fd_sell", j); }
        if let Some(j) = self.pp1_fs() { put("dip95_pool", j); }
        if let Some(j) = self.sl1_fs() { put("dip100_seller", j); }
        if let Some(j) = self.sl2_fs() { put("dip111_seller2", j); }
        if let Some(j) = self.sw1_fs() { put("dip112_sweep", j); }
        if let Some(j) = self.mk2_fs() { put("dip115_markhor2", j); }
        if let Some(j) = self.crew_fs() { put("dip118_crew", j); }
        if let Some(j) = self.cv_fs() { put("dip121_cv", j); }
        if let Some(j) = self.mk2p_fs() { put("dip115_markhor2_pools", j); }
        // dip69: the SCH keys, only once one was in the control file (else dip68's state, its hash unchanged)
        if let Some(j) = self.sch69_fs() { put("dip69_sch", j); }
        // dip71: the LEADCOPY keys, only once one was in the control file (else dip70's state, its hash unchanged)
        if let Some(j) = self.lc71_fs() { put("dip71_lc", j); }
        // dip62m: the SPLIT / DEVX kinds' modes, live sizes and exits, only with their list flags (else dip62l's state, its hash unchanged)
        for (k, v) in self.m62_fs() { put(k, v); }
        // dip62n: the HM1 kind's mode, size, exit and every rule number, only with its preload flag (else dip62m's state, its hash unchanged)
        for (k, v) in self.hm1_fs() { put(k, v); }
        // dip62q: its keys, only once one was in the control file (else dip62p's state, its hash unchanged)
        for (k, v) in self.q62_fs() { put(k, v); }
        // dip55: only with --sell-tip-lamports (without it: dip54's state, its hash unchanged)
        if let Some(x) = self.ss55.as_ref().filter(|x| x.cfg.tip.is_some()) { put(ps55_sell::KEY, serde_json::json!({"mode": x.mode.s(), "lamports": x.cfg.tip})); }
        // start-only settings that decide
        put("guard", self.cfg.g43.as_ref().map_or(off(), |g| serde_json::json!({"mode": if g.mode == ps43_guard::Mode::Holders { "holders" } else { "deadline" },
            "holders": format!("{}:{}:{}:{}", g.n, g.theta, g.max_leavers, g.min_pct), "ab": g.ab})));
        put("fee_tier", self.cfg.b43.tier.as_ref().map_or(off(), |t| serde_json::json!({"n": t.n, "cu_price": t.cu_price})));
        put("routes", serde_json::json!({"spec_hash": fh_of(&V::from(self.cfg.routes.clone())), "classes": self.cfg.routes.split(';').filter_map(|c| c.split('=').next()).collect::<Vec<_>>()}));
        put("limits", self.cfg.limits47.clone());
        put("drop", serde_json::json!(self.cfg.drop));
        put("k", serde_json::json!(self.cfg.k));
        m
    }

    /// the filter state again; a change -> fv + 1, its record and line. `src`: start | control | auto
    pub(super) fn fs_refresh(&mut self, src: &str) {
        let m = self.fs_map();
        if self.f47.fs.is_some() && m == self.f47.map { return; }
        let fv = self.f47.fs.as_ref().map_or(0, |f| f.fv + 1);
        let changed: BTreeMap<String, serde_json::Value> = if fv == 0 { BTreeMap::new() } else {
            let keys: std::collections::BTreeSet<&String> = m.keys().chain(self.f47.map.keys()).collect();
            keys.into_iter().filter_map(|k| { let (o, n) = (self.f47.map.get(k), m.get(k)); (o != n).then(|| (k.clone(), serde_json::json!([o, n]))) }).collect()
        };
        let obj = serde_json::Value::Object(m.iter().map(|(k, v)| (k.clone(), v.clone())).collect());
        let fh = fh_of(&obj);
        let fs = Fs { fv, fh: fh.clone(), obj: Arc::new(obj.clone()) };
        FV_NOW.store(fv, Ordering::Relaxed);
        *FH_NOW.lock().unwrap() = fh.clone();
        self.f47.fs = Some(fs);
        self.f47.map = m;
        self.rec(serde_json::json!({"ev": "presend_live_filter_state", "fv": fv, "fh": fh, "src": src, "state": obj, "changed": changed, "t": arbx::feeds::clock::now_ns()}));
        if fv > 0 {
            self.line(format!("  PRESEND LIVE FILTER STATE fv={fv}: {} ({src})", changed.iter().map(|(k, v)| format!("{k} {}->{}", v[0], v[1])).collect::<Vec<_>>().join(", ")));
        }
    }

    /// the other readers' change counters (a control file change of any of them -> a refresh now); every ~1 s an auto check (FP thread's
    /// control file, anything else)
    pub(super) fn fs_tick(&mut self) {
        let seen = self.d43.ctl_changes + self.hls.ctl_changes + self.p46.ctl_changes + self.b43.n.ctl_changes + self.s1.ctl_changes + self.f47.ctl_changes;
        if seen != self.f47.seen { self.f47.seen = seen; self.fs_refresh("control"); self.f47.auto_at = Some(Instant::now()); return; }
        if self.f47.auto_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) { self.f47.auto_at = Some(Instant::now()); self.fs_refresh("auto"); }
    }

    /// a window armed: its ARM state (its records carry it)
    pub(super) fn f47_arm(&mut self, w: u64) {
        let Some(fs) = self.f47.fs.clone() else { return };
        self.f47.wfs.insert(w, fs);
        self.f47.wq.push_back(w);
        while self.f47.wq.len() > 4096 { if let Some(o) = self.f47.wq.pop_front() { self.f47.wfs.remove(&o); } }
    }

    /// stamp a main-loop record (rec()): fv / fh; fill / realized also "filters" (the window's ARM state) and fv_fill when it moved since
    pub(super) fn stamp47(&self, v: &mut serde_json::Value) {
        let Some(cur) = self.f47.fs.as_ref() else { return };
        let Some(ev) = v["ev"].as_str() else { return };
        if !stamped(ev) { return; }
        let t0 = arbx::fast::mono_ns();
        let full = ev == "presend_live_fill" || ev == "presend_live_realized";
        let arm = v["w"].as_u64().and_then(|w| self.f47.wfs.get(&w)).filter(|_| ev != "presend_live_skip");
        let fs = arm.unwrap_or(cur);
        v["fv"] = fs.fv.into();
        v["fh"] = fs.fh.clone().into();
        if arm.is_some() && fs.fv != cur.fv { v["fv_fill"] = cur.fv.into(); }
        if full { v["filters"] = (*fs.obj).clone(); }
        self.f47.stamp_ns.set(self.f47.stamp_ns.get() + arbx::fast::mono_ns().saturating_sub(t0));
        self.f47.stamp_n.set(self.f47.stamp_n.get() + 1);
    }
}
