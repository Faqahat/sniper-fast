//! KESTREL-Lite LIVE (apex_probe --select kestrel --mode live): the start refusals, size by score, the legs rule, the
//! guard at the create-slot fee for the pick's own size, the budgets / auto-stops, the exit timing and the lane DNS check.
//! All pure (tests: kestrel_trade_tests.rs); main.rs wires them in. Nothing here runs unless --select kestrel AND --mode live:
//! the shadow (and the watchlist selection) never reach this module's decisions.
use super::logic::{Caps, Gate, LaneSpec, Ledger};
use std::collections::{BTreeMap, HashMap};

/// the value --kestrel-live-ack must have: live KESTREL buys never start by accident
pub const ACK: &str = "I-UNDERSTAND";
/// the hard size cap of a KESTREL pick (the other probe modes keep logic::MAX_SIZE_SOL = 0.25)
pub const KESTREL_MAX_SIZE_SOL: f64 = 1.0;
/// --kestrel-size-table: at most this many bands
pub const BANDS_MAX: usize = 8;
const LAMPORTS: f64 = 1e9;

// ==================================================================================================================
// start refusals
// ==================================================================================================================

/// what the live-KESTREL refusal looks at (main fills it from the parsed args + clap's value sources)
#[derive(Clone, Debug)]
pub struct LiveReq<'a> {
    pub live: bool,
    pub kestrel: bool,
    pub kill_below: Option<f64>,
    /// --max-runtime-min (the wrapper's --minutes)
    pub minutes: Option<f64>,
    /// --max-spend-sol / --max-buys given on the command line (their defaults are the watchlist probe's, not a KESTREL budget)
    pub max_spend_given: bool,
    pub max_buys_given: bool,
    pub ack: Option<&'a str>,
    pub first_or_revert: bool,
    pub max_slot_delta: u64,
    pub slot_guard: bool,
}

/// None = allowed (or not live KESTREL at all); Some(why) = REFUSED
pub fn live_refusal(r: &LiveReq) -> Option<String> {
    if !(r.live && r.kestrel) { return None; }
    if r.ack != Some(ACK) {
        return Some(format!("--select kestrel --mode live needs --kestrel-live-ack {ACK} (got {})", r.ack.map(|s| format!("{s:?}")).unwrap_or("none".into())));
    }
    if r.kill_below.is_none() { return Some("--select kestrel --mode live needs --kill-below SOL".into()); }
    if r.minutes.is_none() { return Some("--select kestrel --mode live needs --max-runtime-min N (the wrapper's --minutes)".into()); }
    if !r.max_spend_given { return Some("--select kestrel --mode live needs --max-spend-sol SOL given explicitly (the worst-case open exposure)".into()); }
    if !r.max_buys_given { return Some("--select kestrel --mode live needs --max-buys N given explicitly".into()); }
    if !r.first_or_revert { return Some("--select kestrel --mode live needs FIRST-OR-REVERT (drop --no-first-or-revert)".into()); }
    if r.max_slot_delta != 1 { return Some(format!("--select kestrel --mode live needs --max-slot-delta 1 (deadline = create + 1), got {}", r.max_slot_delta)); }
    if !r.slot_guard { return Some("--select kestrel --mode live needs the slot guard (drop --no-slot-guard)".into()); }
    None
}

/// the warm-start state's age (minutes, from its last launch's block time) against --kestrel-state-max-age-min. Live only:
/// None = fine; Some(why) = REFUSED. An unknown age is refused (the state's meta has no last_launch_bt).
pub fn state_age_refusal(live: bool, age_min: Option<f64>, max_min: f64) -> Option<String> {
    if !live { return None; }
    match age_min {
        None => Some("KESTREL state: its age is unknown (no last_launch_bt in the meta): rebuild it right before the start".into()),
        Some(a) if !a.is_finite() || a > max_min => Some(format!("KESTREL state is {a:.1} min old (its last launch), above --kestrel-state-max-age-min {max_min}: rebuild it right before the start")),
        Some(_) => None,
    }
}

/// the state file's meta (the JSON after the magic) without loading the 240 MB body: the age check before the passphrase
pub fn peek_state_meta(path: &str) -> Result<serde_json::Value, String> {
    use std::io::Read as _;
    let mut f = std::fs::File::open(path).map_err(|e| format!("--kestrel-state {path}: {e}"))?;
    let mut h = [0u8; 16];
    f.read_exact(&mut h).map_err(|e| format!("--kestrel-state {path}: {e}"))?;
    if &h[..8] != super::kestrel::SNAP_MAGIC { return Err(format!("--kestrel-state {path}: not a KESTREL snapshot (magic)")); }
    let n = u64::from_le_bytes(h[8..16].try_into().unwrap()) as usize;
    if n > 16 << 20 { return Err(format!("--kestrel-state {path}: meta length {n}")); }
    let mut b = vec![0u8; n];
    f.read_exact(&mut b).map_err(|e| format!("--kestrel-state {path}: meta: {e}"))?;
    serde_json::from_slice(&b).map_err(|e| format!("--kestrel-state {path}: meta: {e}"))
}

/// minutes since the meta's last launch (block time); None = not in the meta
pub fn state_age_min(meta: &serde_json::Value, now_unix: i64) -> Option<f64> { meta["last_launch_bt"].as_i64().map(|b| (now_unix - b) as f64 / 60.0) }

// ==================================================================================================================
// size by score (--kestrel-size-table; the dip82b rule)
// ==================================================================================================================

/// one band chosen for a pick: its index, its min score, its size (lamports)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band { pub i: usize, pub min: f64, pub size: u64 }
impl Band {
    pub fn label(&self) -> String { format!("b{} >={} {}", self.i, self.min, self.size as f64 / LAMPORTS) }
    pub fn json(&self) -> serde_json::Value { serde_json::json!({ "i": self.i, "min_score": self.min, "size": self.size as f64 / LAMPORTS, "label": self.label() }) }
}

/// the band of `score`: the highest band whose min_score <= score; below the lowest (or a NaN score) = the lowest band
pub fn band_of(t: &[(f64, u64)], score: f64) -> Option<Band> {
    if t.is_empty() { return None; }
    let i = t.iter().rposition(|b| b.0 <= score).unwrap_or(0);
    Some(Band { i, min: t[i].0, size: t[i].1 })
}

/// --kestrel-size-table '[[min_score, size_sol], ...]': 1..8 bands, min_score strictly rising (-100..100), sizes 0.01..cap SOL
pub fn parse_table(s: &str, cap_sol: f64) -> Result<Vec<(f64, u64)>, String> {
    let k = "--kestrel-size-table";
    let x: serde_json::Value = serde_json::from_str(s).map_err(|e| format!("{k} {s:?}: not JSON ({e})"))?;
    let a = x.as_array().ok_or_else(|| format!("{k} {s}: a list of [min_score, size_sol] bands"))?;
    if a.is_empty() || a.len() > BANDS_MAX { return Err(format!("{k}: {} bands (1..{BANDS_MAX})", a.len())); }
    let mut v: Vec<(f64, u64)> = Vec::with_capacity(a.len());
    for (i, b) in a.iter().enumerate() {
        let p = b.as_array().filter(|p| p.len() == 2).ok_or_else(|| format!("{k}: band {i} {b} (a pair [min_score, size_sol])"))?;
        let m = p[0].as_f64().filter(|f| f.is_finite() && (-100.0..=100.0).contains(f)).ok_or_else(|| format!("{k}: band {i} min_score {} (a number -100 .. 100)", p[0]))?;
        let sz = p[1].as_f64().filter(|f| f.is_finite() && *f >= 0.01 && *f <= cap_sol + 1e-12).ok_or_else(|| format!("{k}: band {i} size {} (SOL, 0.01 .. {cap_sol})", p[1]))?;
        if let Some(l) = v.last() { if m <= l.0 { return Err(format!("{k}: band {i} min_score {m} not above band {} ({}): sort the bands by min_score, rising", i - 1, l.0)); } }
        v.push((m, (sz * LAMPORTS).round() as u64));
    }
    Ok(v)
}

/// a pick's size: its band's (table set) or the flat --size-sol
pub fn size_for(table: Option<&[(f64, u64)]>, flat: u64, score: f64) -> (u64, Option<Band>) {
    match table.and_then(|t| band_of(t, score)) { Some(b) => (b.size, Some(b)), None => (flat, None) }
}

/// the table as one short text ("-1:0.25 0:0.5 3:1")
pub fn table_s(t: &[(f64, u64)]) -> String { t.iter().map(|b| format!("{}:{}", b.0, b.1 as f64 / LAMPORTS)).collect::<Vec<_>>().join(" ") }

// ==================================================================================================================
// the legs rule + the guard
// ==================================================================================================================

/// --kestrel-legs-unknown: what a pick whose bundle legs are not known does
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lu { Skip, Wait, Buy }
impl Lu {
    pub fn parse(s: &str) -> Result<Lu, String> { match s { "skip" => Ok(Lu::Skip), "wait" => Ok(Lu::Wait), "buy" => Ok(Lu::Buy), x => Err(format!("--kestrel-legs-unknown {x}: skip|wait|buy")) } }
    pub fn s(self) -> &'static str { match self { Lu::Skip => "skip", Lu::Wait => "wait", Lu::Buy => "buy" } }
}

/// the bundle window's EXTRA wait (µs) on top of --bundle-wait-us: `wait` doubles the window (it still ends at once when the
/// create's feed moves past the create); skip / buy add nothing (the shadow's window)
pub fn extra_wait_us(lu: Lu, base_us: u64) -> u64 { if lu == Lu::Wait { base_us } else { 0 } }

/// the decision on the legs. `legs_known` = the shadow's `kestrel_guard.legs_known` (the create's legs readable, every bundle
/// tx a plain buy, every leg priced); `priced` = a guard could be computed (for `buy`: on the readable legs / the dev-buy
/// estimate). Ok(exact) = buy; Err(reason) = skip
pub fn legs_decide(lu: Lu, legs_known: bool, priced: bool) -> Result<bool, &'static str> {
    if legs_known && priced { return Ok(true); }
    match lu {
        Lu::Skip | Lu::Wait => Err("legs_unknown"),
        Lu::Buy => if priced { Ok(false) } else { Err("legs_unpriceable") },
    }
}

/// FIRST-OR-REVERT of a pick at its own size: the curve after the create's legs (their own fees; an unreadable create = its dev
/// buy as one creator leg) and the window's bundle legs at the create-slot fee, then min_out of `size` at the create-slot fee
/// (`fee_bps`, MEASURED 225) less `tol`. -> (vq after the legs, expected tokens, min_out); None = a leg would fail
pub fn guard(create: Option<&[(bool, u64, u64, u64)]>, dev_est: u64, bundle: &[(bool, u64, u64)], fee_bps: u64, size: u64, tol: f64) -> Option<(u64, u64, u64)> {
    let est: Vec<(bool, u64, u64, u64)> = if dev_est > 0 { vec![(true, dev_est, 0, arbx::kestrel::live::PROTO_FEE_CREATOR_BPS)] } else { Vec::new() };
    arbx::kestrel::live::kestrel_guard(create.unwrap_or(&est), bundle, fee_bps, size, tol)
}

// ==================================================================================================================
// budgets / auto-stops
// ==================================================================================================================

/// the live KESTREL limits (lamports)
#[derive(Clone, Debug, PartialEq)]
pub struct Limits {
    pub max_buys: u32,
    /// worst-case OPEN exposure (the open positions' worst case + this pick's)
    pub max_spend: u64,
    pub max_open: usize,
    /// realized loss cap
    pub loss_cap: u64,
    /// failed (reverted) buys' fees
    pub revert_budget: u64,
    /// realized P&L <= 0 after this many fills = stop
    pub stop_after_fills: u64,
    pub kill_below: u64,
}

/// one band's (or the run's) tally
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Tally { pub tries: u64, pub fills: u64, pub reverts: u64, pub not_landed: u64, pub pnl: i64, pub revert_fees: u64, pub unsold: u64 }

/// what live KESTREL did so far (beside the probe's Ledger, which keeps buys / open / open_worst / realized)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Book {
    pub all: Tally,
    /// by band label ("flat" without a table)
    pub band: BTreeMap<String, Tally>,
    /// picks not bought, by reason
    pub skips: BTreeMap<String, u64>,
    pub stopped: Option<String>,
}

/// how one KESTREL buy ended
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome { Filled, Reverted, NotLanded }
impl Outcome { pub fn s(self) -> &'static str { match self { Outcome::Filled => "filled", Outcome::Reverted => "reverted", Outcome::NotLanded => "not_landed" } } }

impl Book {
    pub fn tried(&mut self, band: &str) { self.all.tries += 1; self.band.entry(band.to_string()).or_default().tries += 1; }
    pub fn skipped(&mut self, why: &str) { *self.skips.entry(why.to_string()).or_default() += 1; }
    /// a closed KESTREL buy: its outcome and its P&L from the balance changes (a revert's P&L = minus its fees)
    pub fn closed(&mut self, band: &str, o: Outcome, pnl: i64, sold: bool) {
        for t in [&mut self.all, self.band.entry(band.to_string()).or_default()] {
            t.pnl += pnl;
            match o {
                Outcome::Filled => { t.fills += 1; if !sold { t.unsold += 1; } }
                Outcome::Reverted => { t.reverts += 1; t.revert_fees += (-pnl).max(0) as u64; }
                Outcome::NotLanded => t.not_landed += 1,
            }
        }
    }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({ "all": self.all, "by_band": self.band, "skips": self.skips, "stopped": self.stopped })
    }
}

/// the auto-stops that follow a CLOSED buy (or hold at a decision): realized loss cap, revert-fee budget, realized P&L <= 0
/// after N fills. `realized` = the ledger's realized P&L (every closed KESTREL buy, reverts' fees included)
pub fn auto_stop(lim: &Limits, realized: i64, b: &Book) -> Option<&'static str> {
    if realized <= -(lim.loss_cap as i64) { return Some("loss_cap"); }
    if b.all.revert_fees >= lim.revert_budget { return Some("revert_budget"); }
    if b.all.fills >= lim.stop_after_fills && realized <= 0 { return Some("no_profit_after_fills"); }
    None
}

/// the per-pick gate of live KESTREL (no I/O; the balance is the poller's last value). Stop = no pick can pass again in this
/// run; Skip = this pick only. `worst` = THIS pick's worst case (its own size)
#[allow(clippy::too_many_arguments)]
pub fn gate(c: &Caps, lim: &Limits, l: &Ledger, b: &Book, worst: u64, balance: Option<u64>, runtime_s: u64, stopping: bool) -> Gate {
    if stopping { return Gate::Skip("stopping"); }
    if c.max_runtime_s.is_some_and(|m| runtime_s >= m) { return Gate::Stop("max_runtime"); }
    if l.buys_fired >= lim.max_buys { return Gate::Stop("max_buys"); }
    if let Some(w) = auto_stop(lim, l.realized, b) { return Gate::Stop(w); }
    if l.open_worst.saturating_add(worst) > lim.max_spend { return Gate::Skip(if l.open == 0 { "max_spend_pick" } else { "max_spend_open" }); }
    if l.open >= lim.max_open { return Gate::Skip("max_open"); }
    let Some(bal) = balance else { return Gate::Skip("balance_unknown") };
    if bal < lim.kill_below { return Gate::Stop("kill_below"); }
    if bal < lim.kill_below.saturating_add(worst) { return Gate::Skip("would_cross_kill_below"); }
    Gate::Go
}

/// one buy per mint: a mint is taken when its buy passes the gate, given back only when nothing was sent for it
#[derive(Clone, Debug, Default)]
pub struct OncePerMint(std::collections::HashSet<arbx::tx::Pk>);
impl OncePerMint {
    pub fn taken(&self, m: &arbx::tx::Pk) -> bool { self.0.contains(m) }
    /// true = it is ours now (no buy was fired for it before)
    pub fn take(&mut self, m: arbx::tx::Pk) -> bool { self.0.insert(m) }
    pub fn give_back(&mut self, m: &arbx::tx::Pk) { self.0.remove(m); }
    pub fn len(&self) -> usize { self.0.len() }
}

// ==================================================================================================================
// the exit
// ==================================================================================================================

/// sell now? the newest slot seen has reached the landing slot + --kestrel-exit-slots
pub fn exit_due(land_slot: u64, exit_slots: u64, max_slot: u64) -> bool { max_slot >= land_slot + exit_slots }
/// the wall-clock fallback when the slot clock stalls (no feed item): (exit slots + 3) x 400 ms after the fill was known
pub fn exit_fallback_ms(exit_slots: u64) -> u64 { (exit_slots + 3) * 400 }

// ==================================================================================================================
// lanes: drop a lane whose host does not resolve
// ==================================================================================================================

/// the host of a send URL ("https://user@host:443/path" -> "host"; "host:port" -> "host"; "[v6]:p" -> "v6")
pub fn url_host(url: &str) -> Option<String> {
    let rest = url.split_once("://").map_or(url, |x| x.1);
    let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
    let hp = auth.rsplit_once('@').map_or(auth, |x| x.1);
    let h = if let Some(v6) = hp.strip_prefix('[') { v6.split(']').next().unwrap_or("") } else { hp.split(':').next().unwrap_or("") };
    (!h.is_empty()).then(|| h.to_string())
}

/// does `host` resolve (the system resolver; an IP literal always does)
pub fn resolves(host: &str) -> bool {
    use std::net::ToSocketAddrs as _;
    (host, 443).to_socket_addrs().map(|mut a| a.next().is_some()).unwrap_or(false)
}

/// drop every lane whose path's host does not resolve. `hosts` = path name -> its URL host (None = unknown: kept).
/// Returns the dropped (path, host) pairs; a class left without lanes is removed (its leaders fall to `default`).
/// Err = `default` lost every lane (nothing could be sent)
pub fn drop_unresolved(spec: &mut HashMap<String, Vec<LaneSpec>>, hosts: &HashMap<String, Option<String>>, ok: impl Fn(&str) -> bool) -> Result<Vec<(String, String)>, String> {
    let mut names: Vec<String> = spec.values().flatten().map(|l| l.path.clone()).collect();
    names.sort(); names.dedup();
    let mut bad: Vec<(String, String)> = Vec::new();
    for n in names {
        if let Some(Some(h)) = hosts.get(&n) { if !ok(h) { bad.push((n, h.clone())); } }
    }
    if bad.is_empty() { return Ok(bad); }
    for v in spec.values_mut() { v.retain(|l| !bad.iter().any(|b| b.0 == l.path)); }
    let had_default = spec.contains_key("default");
    spec.retain(|_, v| !v.is_empty());
    if had_default && !spec.contains_key("default") { return Err(format!("every default lane's host fails to resolve ({})", bad.iter().map(|b| format!("{} -> {}", b.0, b.1)).collect::<Vec<_>>().join(", "))); }
    Ok(bad)
}
