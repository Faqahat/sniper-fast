// =====================================================================================================================
// dip73 part 4: RA SKIP SHADOW (owner 10 Dec 2026 ~10:30 PM PKT, through the lead): the monitor shows "-" for FRESHHOLD (fresh_holders),
// FLEETSHIELD (rearm_fleet_fp: rule A's A1 / A2) and the other re-arm (RA) skip reasons, because a skipped RA window gets no paper. This
// writes, LOG-ONLY, the would-window of every skipped RA candidate (sampled where the skips are many) as a record the dip70 paper turns
// into a paper_window of its own arm "rearm_skip" (RA-SKIP; src "rearm_skip_shadow", the skip reason in "skip", the sampling rate in
// "sample"): the live RA window's rules: dump slot + 3 .. + 3 + the re-arm gap (20: + 23), the limit (1 - drop) x the latest price
// (0.88x), size_rearm (the re-arm spend in force), the re-arm's k tries per slot, deadline + 1, RA's exit (125 ms after the fill + TP / SL
// 20 %); RA's landing library. NOT modelled (the paper's dry sender has no such rule): the live window's own stops (the next >= 6 % dump,
// no holder left, QUIET 6:2, superseded) and the holder floors on its tries: the shadow is an upper bound of what the window could fill.
// NEVER sends anything, never changes a live decision: it only writes a record AFTER the skip record (the skip itself is unchanged).
//
// HOT KEYS (the ledger control file, re-read every ~10 s on its mtime; absent = off = dip72 byte for byte: no record, no line, no field):
//   "rearm_skip_shadow": "off" | "log"
//   "rearm_skip_shadow_rate": 0..1        absent 0.1: the share of the HIGH-VOLUME rule skips written (SAMPLED below: rearm_age,
//                                         rearm_no_holder, rearm_untradeable, rearm_blocked_*); a deterministic draw on the dump's signature
//                                         (FNV-1a): the same dump is in or out on every replay
//   "rearm_skip_shadow_per_min": 1..600   absent 30: records per minute at most (every reason; the rest dropped and counted)
// FULL (every skip written): every FILTER skip: fresh_holders, rearm_fleet_fp (FLEETSHIELD A1 / A2), rearm_nohist (dip74: FRESHWHALE
// live), rearm_bundlebait / rearm_bundlebait_b (dip89: BUNDLEBAIT live), rearm_blocklist, rearm_holder_loss, rearm_r5, rearm_wh_loss, rearm_m2_unseen, rearm_cap, rearm_cr_*, rearm_s1_*, rearm_toolmark, ... (any reason not SAMPLED).
// RECORD presend_live_rearm_skip_shadow {why, mint, dump {slot, idx, sig, seller, pct}, lo, hi, drop, k, size, sample, t}; status part
// " | RA SKIP SHADOW ..."; run_end "dip73_rss". The paper reads the record only with "paper": "on" (no paper: the records only).
// =====================================================================================================================
use super::*;
use super::psrearm::RDump;

pub const K_MODE: &str = "rearm_skip_shadow";
pub const K_RATE: &str = "rearm_skip_shadow_rate";
pub const K_CAP: &str = "rearm_skip_shadow_per_min";
pub const RATE_DEF: f64 = 0.1;
pub const CAP_DEF: u64 = 30;
/// the high-volume RULE skips (sampled at the rate); every other reason (the filters) is written in full
pub const SAMPLED: [&str; 3] = ["rearm_age", "rearm_no_holder", "rearm_untradeable"];
pub const SAMPLED_PREFIX: &str = "rearm_blocked_";
/// the filter skips the owner named (always full; also covered by the rule above)
/// dip74: + "rearm_nohist" (FRESHWHALE live, rule C): its skipped windows are written in full, so the paper scores what it skips
/// dip89: + "rearm_bundlebait" / "rearm_bundlebait_b" (BUNDLEBAIT rule A / rule B live): the same
pub const FULL: [&str; 8] = ["fresh_holders", "rearm_fleet_fp", "rearm_blocklist", "rearm_holder_loss", "rearm_r5", "rearm_nohist", "rearm_bundlebait", "rearm_bundlebait_b"];
const CTL_EVERY: Duration = Duration::from_secs(10);

/// the control file's keys (pure: unit-tested). `mode`: Some(true) log, Some(false) off; each Err = refused (the old value stays)
#[derive(Debug, PartialEq, Clone)]
pub struct Ctl { pub mode: Option<std::result::Result<bool, String>>, pub rate: Option<std::result::Result<f64, String>>, pub cap: Option<std::result::Result<u64, String>>, pub any: bool }
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let get = |k: &str| o.get(k).filter(|x| !x.is_null());
    let mode = get(K_MODE).map(|x| match x.as_str() { Some("log") => Ok(true), Some("off") => Ok(false), _ => Err(format!("\"{K_MODE}\": {x} (off | log)")) });
    let rate = get(K_RATE).map(|x| x.as_f64().filter(|r| r.is_finite() && (0.0..=1.0).contains(r)).ok_or_else(|| format!("\"{K_RATE}\": {x} (a share 0..1)")));
    let cap = get(K_CAP).map(|x| x.as_u64().filter(|n| (1..=600).contains(n)).ok_or_else(|| format!("\"{K_CAP}\": {x} (records per minute, 1..600)")));
    Ok(Ctl { any: mode.is_some() || rate.is_some() || cap.is_some(), mode, rate, cap })
}

/// the share of skips of reason `why` written at `rate` (pure)
pub fn rate_of(why: &str, rate: f64) -> f64 { if SAMPLED.contains(&why) || why.starts_with(SAMPLED_PREFIX) { rate } else { 1.0 } }
/// the deterministic draw (pure): is this dump (its signature) in the sample at `rate`
pub fn drawn(sig: &[u8], rate: f64) -> bool {
    if rate >= 1.0 { return true; }
    if rate <= 0.0 { return false; }
    let h = arbx::sendprof::mix64(arbx::sendprof::fnv1a64(sig));
    (h as f64 / u64::MAX as f64) < rate
}

#[derive(Default, Clone, Debug)]
pub struct Cnt { pub written: u64, pub full: u64, pub sampled: u64, pub out_rate: u64, pub out_cap: u64, pub by_why: std::collections::BTreeMap<String, u64> }

#[derive(Default)]
pub struct Rss73 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub used: bool,
    pub on: bool,
    /// None: RATE_DEF / CAP_DEF
    pub rate: Option<f64>,
    pub cap: Option<u64>,
    /// the current minute (its start) and records written in it
    minute: Option<(Instant, u64)>,
    pub n: Cnt,
    pub ctl_changes: u64, pub ctl_errors: u64,
}
impl Rss73 {
    pub fn rate(&self) -> f64 { self.rate.unwrap_or(RATE_DEF) }
    pub fn cap(&self) -> u64 { self.cap.unwrap_or(CAP_DEF) }
    fn state(&self) -> serde_json::Value { serde_json::json!({K_MODE: if self.on { "log" } else { "off" }, K_RATE: self.rate(), K_CAP: self.cap()}) }
}

impl PsLive {
    pub(super) fn rss73_start(&mut self) {
        self.rss73 = Rss73 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.rss73_ctl_check(true);
    }
    pub(super) fn rss73_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.rss73.ctl.clone() else { return };
        if !force && at.elapsed() < CTL_EVERY { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.rss73.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.rss73.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
        self.rss73_apply(got, &path);
    }
    /// apply the parsed keys (the tests call it directly)
    pub(super) fn rss73_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        if !c.any && !self.rss73.used { return; }
        self.rss73.used = true;
        let was = self.rss73.state();
        let now_ns = arbx::feeds::clock::now_ns();
        let mut errs: Vec<(&str, String)> = Vec::new();
        match c.mode { None => self.rss73.on = false, Some(Ok(b)) => self.rss73.on = b, Some(Err(e)) => errs.push((K_MODE, e)) }
        match c.rate { None => self.rss73.rate = None, Some(Ok(r)) => self.rss73.rate = Some(r), Some(Err(e)) => errs.push((K_RATE, e)) }
        match c.cap { None => self.rss73.cap = None, Some(Ok(n)) => self.rss73.cap = Some(n), Some(Err(e)) => errs.push((K_CAP, e)) }
        for (k, e) in errs {
            self.rss73.ctl_errors += 1;
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip73": true, "t": now_ns}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip73: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let now = self.rss73.state();
        if now != was {
            self.rss73.ctl_changes += 1;
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip73": now, "was": {"dip73": was}, "path": path, "t": now_ns}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip73: RA SKIP SHADOW {} (the filter skips in full, {} / {}* at rate {}, at most {} a minute; LOG ONLY: no send, no decision changed) ({path})",
                if self.rss73.on { "LOG" } else { "off" }, SAMPLED.join(" / "), SAMPLED_PREFIX, self.rss73.rate(), self.rss73.cap()));
        }
    }

    /// psrearm::rearm_skip, AFTER its skip record: the skipped window's shadow record (nothing with the key off / absent)
    pub(super) fn rss73_skip(&mut self, why: &'static str, mint: &Pk, dump: &RDump) {
        if !self.rss73.on { return; }
        let Some((gap, size)) = self.rm.as_ref().map(|rm| (rm.cfg.gap, rm.cfg.spend)) else { return };
        let rate = rate_of(why, self.rss73.rate());
        if !drawn(&dump.tr.sig, rate) { self.rss73.n.out_rate += 1; return; }
        let cap = self.rss73.cap();
        let now = Instant::now();
        let x = &mut self.rss73;
        match x.minute { Some((t, _)) if now.duration_since(t) < Duration::from_secs(60) => {} _ => x.minute = Some((now, 0)) }
        if let Some((_, n)) = x.minute.as_mut() { if *n >= cap { x.n.out_cap += 1; return; } *n += 1; }
        x.n.written += 1;
        if rate >= 1.0 { x.n.full += 1; } else { x.n.sampled += 1; }
        *x.n.by_why.entry(why.to_string()).or_default() += 1;
        let (k, drop) = (self.d61_rearm_k(), self.cfg.drop);
        let t = &dump.tr;
        self.rec(serde_json::json!({"ev": "presend_live_rearm_skip_shadow", "why": why, "mint": b58(mint),
            "dump": {"slot": t.s, "idx": t.i, "sig": bs58::encode(&t.sig).into_string(), "seller": b58(&t.user), "pct": t.tok as f64 / pl::SUPPLY * 100.0, "age_slots": dump.age},
            "lo": t.s + super::psrearm::RE_WAIT, "hi": t.s + super::psrearm::RE_WAIT + gap, "drop": drop, "k": k, "size": size, "sample": rate, "t": arbx::feeds::clock::now_ns()}));
    }

    pub(super) fn rss73_status(&self) -> String {
        let x = &self.rss73;
        if !x.used { return String::new(); }
        format!(" | RA SKIP SHADOW {}: written {} (full {}, sampled {} at {}), out by rate {}, over the cap {}", if x.on { "LOG" } else { "off" }, x.n.written, x.n.full, x.n.sampled, x.rate(), x.n.out_rate, x.n.out_cap)
    }
    pub(super) fn rss73_finish(&self) -> Option<serde_json::Value> {
        let x = &self.rss73;
        if !x.used { return None; }
        Some(serde_json::json!({"state": x.state(), "written": x.n.written, "full": x.n.full, "sampled": x.n.sampled, "out_rate": x.n.out_rate, "out_cap": x.n.out_cap,
            "by_why": x.n.by_why, "ctl_changes": x.ctl_changes, "ctl_errors": x.ctl_errors}))
    }
}
