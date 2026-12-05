// =====================================================================================================================
// dip55 MH1 LIVE: the Mayhem pre-send rule (src/mh1.rs, frozen Round 4; ps53_mh1.rs = its log-only arm kind) with a REAL trade
// path behind an interlock. Nothing here runs unless the engine is started with
//     --presend-live-mh1 on --presend-live-mh1-live-allow on
// Without the interlock flag `lv` is None: no hook below does anything and every record, line, try and filter-state hash is
// dip54's (dip55_tests.rs `dip55_off_is_dip54`). With it the run still STARTS IN LOG: live needs the hot key "mh1": "live"
// written DURING the run (a "live" found in the control file at the start is held at log, loudly).
//
// WHAT A LIVE WINDOW IS. The mh1 thread's rule opens a window on an agent trade at slot S (>= 10 agent trades, token seen >= 60
// slots, no window open on the token) and tells the main loop (a `Plan`: the armed slots S+lo..S+hi and the pool after that
// trade). The main loop arms a pre-send window on the EXISTING machinery (the sender thread, the routes, the rate caps, the
// deadline guard, the non-idempotent ATA create = the own-account-empty guard, the fill -> position -> sell path), with:
//   the accounts     from the mint alone (arbx::mh1_ix::launch_of: no creator account, no RPC, no create record needed)
//   the try          only while the sender's slot clock is in an armed slot; min tokens out for 0.70 x the price at the START of
//                    that slot (pl::limit_min_out on the reserves after the last trade before it); slot deadline = that slot
//                    (the plain Lighthouse deadline: no holder floors, no curve band: the agent's dump is what we buy behind)
//   the size         mh1_size (0.057 SOL) capped at 0.6 x the virtual SOL of the limit state, floor 0.01 SOL (mh1_ix::size_capped)
//   the tries        mh1_k per armed slot (3): the first when the slot starts on our clock, then evenly
//   the stop         an agent Buy, or Sell with b > 7000, seen BEFORE execution for the token: no more tries for that slot;
//                    an agent trade executed without crossing: the window ends; a cross: the window ends with that slot
//   the exit         no RPC: sell when an agent BUY in a later slot leaves the price >= tp x our entry (1.3; ALT 1.5), else the
//                    slot timer (23; ALT 40) with its own wall-clock backstop; the sell, its retries, UNSOLD / orphan handling
//                    and the run's end check are the engine's own (the token account is ours as for any token)
//
// MH1 NEVER STARVES THE OTHER KINDS (T2 / re-arm / PD7 routes, tips, fees and pacing are untouched):
//   * its due tries are handled LAST in every sender pass (ranked: fewest tries so far first, then the deeper pool)
//   * a try needs room ABOVE a reserve in the global bucket and in its lane's bucket (half of each burst stays for the others)
//     and a token of its own tries-per-second cap (mh1_tps); it never takes a lane's last tokens
//   * its positions do not set the one-position pause; its fills do not count to --presend-live-max-fills; its failed-try
//     fees do not enter the run's 24 h fee budget (they have their own budget below)
//   * its fills, closes and window ends never enter FP-NOBOT's / skip2's own-result history or the holder ledger
//   * what it does share is listed in ops/strategies/mh1/LIVE_CHECKLIST.md
//
// FLAGS (all need --presend-live-mh1-live-allow on; defaults = the first controlled run):
//   --presend-live-mh1-size-sol 0.057   -k 3   -max-windows 2   -max-positions 1   -max-per-sec 8
//   --presend-live-mh1-max-fills 100    -fee-budget-sol 0.3     -loss-cap-sol 0.5  -minutes 0 (none)
//   --presend-live-mh1-cu-limit / -cu-price-micro / -tip-lamports / -lanes a,b     the try's own fee values (default: the run's recipe)
//   --presend-live-mh1-sell-cu-price-micro N                                       its sells' CU price (default: the run's)
//   --presend-live-mh1-params v1|alt                                               the rule's exit set (1.3x / 23 or 1.5x / 40)
//
// CONTROLS (the ledger control file; every change = a presend_live_ledger_mode record + a line; a bad value is refused and
// the old value stays):
//   "mh1": "off" | "log" | "live"        absent = log
//   "mh1_size" SOL  "mh1_k" tries/slot  "mh1_max_windows"  "mh1_max_positions"  "mh1_tps" tries/s
//   "mh1_max_fills"  "mh1_fee_budget" SOL  "mh1_loss_cap" SOL  "mh1_minutes" (0 = none)      absent = the start flag's value
// BUDGETS: counted over the whole engine run (the time limit: since the last switch to live). When one is reached MH1 goes
// back to LOG by itself (presend_live_mh1_budget + presend_live_ledger_mode records, a line, an alert); open positions finish
// their exit. It stays at log until the key is written "log" (or "off") and then "live" again; a budget still exhausted trips
// again at once, so continuing means RAISING that budget's key first.
//
// RECORDS (kind "mh1" everywhere): presend_live_mh1_live_start, presend_live_mh1_arm, presend_attempt / presend_attempt_land
// (each with "mh1": the armed slot, the reference, where it landed against the crossing trade and who bought in between),
// presend_live_disarm, presend_live_fill, presend_live_exit, presend_live_sell_land, presend_live_close, presend_live_realized,
// presend_live_mh1_cmp (one per window that crossed or filled: the live story next to the paper record of the same window),
// presend_live_mh1_budget. The paper records (presend_live_mh1, presend_live_mh1_hour) keep running in every mode.
// =====================================================================================================================
use super::*;
use super::ps53_mh1 as p53;
use arbx::mh1 as m1;
use arbx::mh1_ix as mx;

pub const KEY: &str = "mh1";
/// the hot keys beside the mode, in the order of `Vals::get`
pub const KEYS: [&str; 9] = ["mh1_size", "mh1_k", "mh1_max_windows", "mh1_max_positions", "mh1_tps", "mh1_max_fills", "mh1_fee_budget", "mh1_loss_cap", "mh1_minutes"];
/// armed slots a window can carry (the rule: 2)
pub const NREF: usize = 4;
/// the size cap: this share of the limit state's virtual SOL; never under FLOOR lamports
pub const CAP_FRAC: f64 = 0.6;
pub const FLOOR: u64 = 10_000_000;
/// stop-on-shred: an agent Sell with b above this cannot reach the limit (its drop is ~ 1 - b / 10000 < 30%)
pub const SHRED_B: u16 = 7000;
/// live window ids kept (their stories; a late landing / a position after the window ended)
const IDS: usize = 8192;
/// a size above this is refused (SOL lamports): the rule was measured at 0.057
pub const SIZE_MAX: u64 = 1_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vals { pub size: u64, pub k: u64, pub max_windows: u64, pub max_positions: u64, pub tps: u64, pub max_fills: u64, pub fee_budget: u64, pub loss_cap: u64, pub minutes: u64 }
impl Vals {
    /// the first controlled run's values
    pub const FIRST: Vals = Vals { size: 57_000_000, k: 3, max_windows: 2, max_positions: 1, tps: 8, max_fills: 100, fee_budget: 300_000_000, loss_cap: 500_000_000, minutes: 0 };
    pub fn get(&self, i: usize) -> u64 { [self.size, self.k, self.max_windows, self.max_positions, self.tps, self.max_fills, self.fee_budget, self.loss_cap, self.minutes][i] }
    fn set(&mut self, i: usize, v: u64) { *[&mut self.size, &mut self.k, &mut self.max_windows, &mut self.max_positions, &mut self.tps, &mut self.max_fills, &mut self.fee_budget, &mut self.loss_cap, &mut self.minutes][i] = v; }
    /// a key's value as the control file / the records show it (SOL keys in SOL)
    pub fn show(i: usize, v: u64) -> serde_json::Value { if sol_key(i) { serde_json::json!(v as f64 / 1e9) } else { v.into() } }
    pub fn json(&self) -> serde_json::Value { serde_json::Value::Object(KEYS.iter().enumerate().map(|(i, k)| (k.to_string(), Vals::show(i, self.get(i)))).collect()) }
}
fn sol_key(i: usize) -> bool { matches!(i, 0 | 6 | 7) }

/// one key's value against its range (`cap` = --max-sol when the run sends, `gcap` = --presend-live-max-per-sec): Ok(internal units)
pub fn check_val(i: usize, x: &serde_json::Value, cap: u64, gcap: u64) -> std::result::Result<u64, String> {
    let k = KEYS[i];
    if sol_key(i) {
        let f = x.as_f64().filter(|f| f.is_finite()).ok_or_else(|| format!("\"{k}\": {x} (a number, SOL)"))?;
        let l = (f * 1e9).round();
        let (lo, hi) = if i == 0 { (FLOOR as f64, SIZE_MAX.min(cap.max(FLOOR)) as f64) } else { (1.0, 5e9) };
        if !(l >= lo && l <= hi) { return Err(format!("\"{k}\": {x} (SOL, {} .. {})", lo / 1e9, hi / 1e9)); }
        return Ok(l as u64);
    }
    let (lo, hi) = match i { 1 => (1, 10), 2 => (1, 64), 3 => (1, 16), 4 => (1, gcap.max(1)), 5 => (1, 100_000), _ => (0, 10_080) };
    x.as_u64().filter(|n| (lo..=hi).contains(n)).ok_or_else(|| format!("\"{k}\": {x} (an integer {lo}..{hi})"))
}

#[derive(Clone, Debug, PartialEq)]
pub struct LiveCfg {
    /// the interlock (--presend-live-mh1-live-allow on): without it nothing of this file runs
    pub allow: bool,
    pub v: Vals,
    /// the try's own fee values (None: the run's pre-send recipe: --presend-live-cu-limit / -cu-price-micro / the lane's tip)
    pub cu_limit: Option<u32>, pub cu_price: Option<u64>, pub tip: Option<u64>,
    /// the lanes its tries may use (None: every lane of the run's routes)
    pub lanes: Option<Vec<String>>,
    /// its sells' CU price (None: the run's --sell-cu-price-micro)
    pub sell_cu_price: Option<u64>,
    /// the rule's alternate exit (Params::ALT: 1.5x / 40 slots)
    pub alt: bool,
    /// --max-sol (0: the run does not send) and --presend-live-max-per-sec, for the hot keys' ranges
    pub cap: u64, pub gcap: u64,
}

impl LiveCfg {
    pub fn off() -> LiveCfg { LiveCfg { allow: false, v: Vals::FIRST, cu_limit: None, cu_price: None, tip: None, lanes: None, sell_cu_price: None, alt: false, cap: 0, gcap: 0 } }
    pub fn params(&self) -> m1::Params { if self.allow && self.alt { m1::Params::ALT } else { m1::Params::V1 } }

    /// `flags` = pslive's D55FLAGS (the names live there for the start-up flag check). `mh1_on` = --presend-live-mh1 on,
    /// `cap` = --max-sol, `live` = the run sends, `gcap` = --presend-live-max-per-sec
    pub fn from_argv(argv: &[String], flags: &[&str; 16], mh1_on: bool, cap: u64, live: bool, gcap: u64) -> Result<LiveCfg> {
        let has = |f: &str| argv.iter().skip(1).any(|x| x == f);
        let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
        for f in flags.iter() { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        let [f_allow, f_size, f_k, f_win, f_pos, f_tps, f_fills, f_fee, f_loss, f_min, f_cul, f_cup, f_tip, f_lanes, f_params, f_scup] = *flags;
        let allow = match arg(f_allow).as_deref() { None | Some("off") => false, Some("on") => true, Some(x) => bail!("{f_allow} {x}: on | off") };
        if !allow {
            if let Some(f) = flags[1..].iter().find(|f| has(f)) { bail!("{f} needs {f_allow} on"); }
            return Ok(LiveCfg::off());
        }
        if !mh1_on { bail!("{f_allow} on needs --presend-live-mh1 on"); }
        let cap_l = if live { cap } else { SIZE_MAX };
        let mut v = Vals::FIRST;
        // without a flag the tries-per-second cap is the first run's 8, never above the global cap
        v.tps = v.tps.min(gcap.max(1));
        for (i, f) in [f_size, f_k, f_win, f_pos, f_tps, f_fills, f_fee, f_loss, f_min].iter().enumerate() {
            let Some(s) = arg(f) else { continue };
            let x: serde_json::Value = serde_json::from_str(&s).map_err(|_| anyhow::anyhow!("{f} {s}: not a number"))?;
            v.set(i, check_val(i, &x, cap_l, gcap).map_err(|e| anyhow::anyhow!("{f} {s}: refused ({e})"))?);
        }
        if live && v.size > cap { bail!("REFUSED: {f_size} {:.3} exceeds --max-sol (the per-buy cap)", v.size as f64 / 1e9); }
        let num = |f: &str, lo: u64, hi: u64| -> Result<Option<u64>> { match arg(f) { None => Ok(None), Some(s) => Ok(Some(s.parse::<u64>().ok().filter(|n| (lo..=hi).contains(n)).with_context(|| format!("{f} {s}: an integer {lo}..{hi}"))?)) } };
        // MEASURED 11-20 (mh1_sim.py): the try (no tip) used 83,689 .. 95,996 CU on live Mayhem curves
        let cu_limit = num(f_cul, 100_000, 400_000)?.map(|n| n as u32);
        // a failed try pays base + CU limit x CU price: the run's 1,000 gives ~5,120 lamports; the Mayhem bots' ~2,400,000 would be ~290,000
        let cu_price = num(f_cup, 0, 3_000_000)?;
        let sell_cu_price = num(f_scup, 0, 10_000_000)?;
        let tip = num(f_tip, 1_000, 5_000_000)?;
        let lanes = match arg(f_lanes) { None => None, Some(s) => { let l: Vec<String> = s.split([',', '+']).map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect(); if l.is_empty() { bail!("{f_lanes} needs a lane name"); } Some(l) } };
        let alt = match arg(f_params).as_deref() { None | Some("v1") => false, Some("alt") => true, Some(x) => bail!("{f_params} {x}: v1 | alt") };
        Ok(LiveCfg { allow, v, cu_limit, cu_price, tip, lanes, sell_cu_price, alt, cap: cap_l, gcap })
    }

    /// the start's check against the run's routes: `lanes` = (name, Some(its kind's minimum tip) for a tipped lane) of every route path
    pub fn check_routes(&self, lanes: &[(String, Option<u64>)]) -> Result<()> {
        if !self.allow { return Ok(()); }
        if let Some(ls) = &self.lanes { for l in ls { if !lanes.iter().any(|x| x.0 == *l) { bail!("--presend-live-mh1-lanes: {l} is not a lane of --presend-live-routes"); } } }
        if let Some(t) = self.tip {
            for (name, min) in lanes.iter().filter(|x| self.lanes.as_ref().is_none_or(|ls| ls.contains(&x.0))) {
                if let Some(m) = min { if t < *m { bail!("--presend-live-mh1-tip-lamports {t}: below lane {name}'s minimum tip {m} (name the lanes MH1 may use with --presend-live-mh1-lanes)"); } }
            }
        }
        Ok(())
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"allow": self.allow, "start": self.v.json(), "cu_limit": self.cu_limit, "cu_price": self.cu_price, "tip": self.tip, "lanes": self.lanes, "sell_cu_price": self.sell_cu_price, "params": self.params().tag(),
            "cap_frac": CAP_FRAC, "floor": FLOOR, "shred_b": SHRED_B})
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum M3 { Off, Log, Live }
impl M3 {
    pub fn s(self) -> &'static str { match self { M3::Off => "off", M3::Log => "log", M3::Live => "live" } }
    pub fn parse(s: &str) -> Option<M3> { match s { "off" => Some(M3::Off), "log" => Some(M3::Log), "live" => Some(M3::Live), _ => None } }
}

/// one key of the control file: absent (the start value), bad (refused: the old value stays), a value
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kv<T> { Absent, Bad, Val(T) }

#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Kv<M3>, pub kv: [Kv<u64>; 9], pub errs: Vec<(&'static str, String)> }

/// the control file's MH1 keys (pure: unit-tested). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8], cap: u64, gcap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut c = Ctl { mode: Kv::Absent, kv: [Kv::Absent; 9], errs: Vec::new() };
    match o.get(KEY) {
        None | Some(serde_json::Value::Null) => {}
        Some(x) => match x.as_str().and_then(M3::parse) { Some(m) => c.mode = Kv::Val(m), None => { c.mode = Kv::Bad; c.errs.push((KEY, format!("\"{KEY}\": {x} (off | log | live)"))); } },
    }
    for (i, k) in KEYS.iter().enumerate() {
        match o.get(*k) {
            None | Some(serde_json::Value::Null) => {}
            Some(x) => match check_val(i, x, cap, gcap) { Ok(n) => c.kv[i] = Kv::Val(n), Err(e) => { c.kv[i] = Kv::Bad; c.errs.push((k, e)); } },
        }
    }
    Ok(c)
}

// ---------------------------------------------------------------------------------------------------------------- the sender's side

/// what the sender and the main loop share for MH1 (the sender only reads / counts)
pub struct Mh1Sh {
    /// the mode is live now (the mh1 thread sends plans, the sender sends tries)
    pub live: AtomicBool,
    pub open_pos: AtomicU64, pub max_pos: AtomicU64,
    /// MH1's own tries-per-second cap (inside the global cap)
    pub tps: Mutex<send::TokenBucket>,
    pub sent: AtomicU64, pub dry: AtomicU64,
    pub skips: Mutex<FxHashMap<&'static str, u64>>,
    pub cu_limit: Option<u32>, pub cu_price: Option<u64>, pub tip: Option<u64>, pub lanes: Option<Vec<String>>,
    /// dip64 THE RESERVE GUARD (hot key "mh_reserve_min", bps of real / virtual token reserve; default 3000; 0 = off): no try when the
    /// slot-start pool is under it
    pub reserve_bps: AtomicU64,
}
/// dip64: the reserve guard's hot key (shared by the Mayhem arms MH1 and MH2) and its default in bps
pub const K_RESERVE: &str = "mh_reserve_min";
pub const RESERVE_BPS: u64 = 3_000;
/// the control file's "mh_reserve_min" (pure): a number 0..0.95 (0 = off) -> bps
pub fn reserve_parse(b: &[u8]) -> Kv<u64> {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(b) else { return Kv::Bad };
    match v.get(K_RESERVE) {
        None | Some(serde_json::Value::Null) => Kv::Absent,
        Some(x) => match x.as_f64().filter(|f| f.is_finite() && *f >= 0.0 && *f <= 0.95) { Some(f) => Kv::Val((f * 1e4).round() as u64), None => Kv::Bad },
    }
}
impl Mh1Sh {
    pub fn new(c: &LiveCfg) -> Mh1Sh {
        Mh1Sh { live: AtomicBool::new(false), open_pos: AtomicU64::new(0), max_pos: AtomicU64::new(c.v.max_positions), tps: Mutex::new(bucket(c.v.tps)), sent: AtomicU64::new(0), dry: AtomicU64::new(0),
            skips: Mutex::new(FxHashMap::default()), cu_limit: c.cu_limit, cu_price: c.cu_price, tip: c.tip, lanes: c.lanes.clone(), reserve_bps: AtomicU64::new(RESERVE_BPS) }
    }
    pub fn skip(&self, why: &'static str) { *self.skips.lock().unwrap().entry(why).or_default() += 1; }
    pub fn lane_ok(&self, name: &str) -> bool { self.lanes.as_ref().is_none_or(|l| l.iter().any(|x| x == name)) }
    /// a try's (CU limit, CU price, tip): MH1's own values over the run's pre-send recipe (the lane's tip account always)
    pub fn fee(&self, cu_limit: u32, cu_price: u64, run_tip: Option<u64>, path_tip: Option<(Pk, u64)>) -> (u32, u64, Option<(Pk, u64)>) {
        (self.cu_limit.unwrap_or(cu_limit), self.cu_price.unwrap_or(cu_price), path_tip.map(|(a, l)| (a, self.tip.unwrap_or(run_tip.unwrap_or(l)))))
    }
}
/// dip64: a window's id shared by its paper record (presend_live_mh1) and its live records (arm, fill, exit, realized, cmp)
pub fn wkey(mint: &Pk, ag_slot: u64, ag_idx: u32) -> String { format!("{ag_slot}:{ag_idx}:{}", b58(mint)) }
/// the tries-per-second bucket (a burst of a quarter second, as the global one)
pub fn bucket(tps: u64) -> send::TokenBucket { send::TokenBucket::new(tps as f64, (tps as u32 / 4).max(1)) }

/// a live MH1 window as the SENDER sees it (in its SWin; kept by the main loop under the windows' lock)
#[derive(Clone)]
pub struct Mh1W {
    /// the armed slots lo ..= hi
    pub lo: u64, pub hi: u64,
    /// per armed slot (lo + i): the pool (virtual SOL, virtual tokens) after the last trade BEFORE that slot = its slot-start state
    pub refs: [(u64, u64); NREF],
    /// stop-on-shred: no try while the sender's slot <= this
    pub stop_slot: u64,
    pub size: u64, pub limit: f64, pub v_lo: u64, pub v_hi: u64,
    pub sh: Arc<Mh1Sh>,
}

/// THE SENDER'S DECISION for a due MH1 try at the sender's slot `slot` (pure but for the shared loads; `now` mono ns):
/// Ok((spend, min tokens out, the limit price, the limit state's virtual SOL)); Err = not sent, why (MH1's own not-sent counts)
pub fn att_plan(m: &Mh1W, slot: u64, fr: f64, now: u64) -> std::result::Result<(u64, u64, f64, u64), &'static str> {
    if !m.sh.live.load(Ordering::Relaxed) { return Err("mh1_not_live"); }
    if slot < m.lo || slot > m.hi || (slot - m.lo) as usize >= NREF { return Err("window_over"); }
    if slot <= m.stop_slot { return Err("mh1_shred_stop"); }
    if m.sh.open_pos.load(Ordering::Relaxed) >= m.sh.max_pos.load(Ordering::Relaxed) { return Err("mh1_cap_positions"); }
    let (v, k) = m.refs[(slot - m.lo) as usize];
    // the rule arms a slot only inside the band at its start
    if v < m.v_lo || v > m.v_hi || k == 0 { return Err("mh1_band"); }
    // dip64 THE RESERVE GUARD: no buy while the pool's real / virtual token reserve is under the minimum (one agent buy can complete
    // such a curve: r122's -0.34 SOL bag was bought at 5.7%)
    let rb = m.sh.reserve_bps.load(Ordering::Relaxed);
    if rb > 0 && m1::reserve_ratio(k as f64) * 1e4 < rb as f64 { return Err("mh1_reserve"); }
    let spend = mx::size_capped(m.size, v as f64, m.limit, CAP_FRAC, FLOOR);
    let Some((min_out, lim, vl)) = pl::limit_min_out(v, k, spend, fr, 1.0 - m.limit) else { return Err("untradeable") };
    if !m.sh.tps.lock().unwrap().peek(now) { return Err("mh1_cap_tps"); }
    Ok((spend, min_out, lim, vl))
}

/// the reserve MH1 leaves in a bucket of `burst` tokens for the other kinds (half of it; a 1-token bucket has none to leave)
pub fn reserve(burst: u32) -> u32 { burst / 2 }

/// THE RATE RULE of an MH1 try (pure: unit-tested): room ABOVE the reserve in its lane's bucket and in the global one (nothing taken)
pub fn rate_ok(global: &send::TokenBucket, lane: &send::TokenBucket, now: u64) -> std::result::Result<(), &'static str> {
    if !lane.peek_n(now, 1 + reserve(lane.burst())) { return Err("mh1_reserve_lane"); }
    if !global.peek_n(now, 1 + reserve(global.burst())) { return Err("mh1_reserve_global"); }
    Ok(())
}

/// the lane of an MH1 try: the planned one, else the class's next lanes in route order (a lane MH1 may not use / without room is
/// passed over); the global cap's refusal ends the search. `take(j)` = the lane's whole check (a refused check takes no token)
pub fn pick(n: usize, ri0: usize, mut take: impl FnMut(usize) -> std::result::Result<(), &'static str>) -> std::result::Result<usize, &'static str> {
    let mut last = "no_route";
    for k in 0..n {
        let j = (ri0 + k) % n;
        match take(j) { Ok(()) => return Ok(j), Err(e) if e == "rate_global" || e == "mh1_reserve_global" => return Err(e), Err(e) => last = e }
    }
    Err(last)
}

/// THE ORDER of a sender pass's due tries: every other kind first, in their order; MH1's last, the window with the fewest tries so
/// far first, then the deeper pool (nothing moves when no MH1 window is due)
pub fn order_due<T>(due: &mut [T], key: impl Fn(&T) -> Option<(u32, u64)>) {
    if !due.iter().any(|w| key(w).is_some()) { return; }
    due.sort_by_key(|w| match key(w) { None => (0u8, 0u32, 0u64), Some((n, v)) => (1, n, u64::MAX - v) });
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side

/// the mh1 thread -> the main loop
pub enum Up {
    /// an agent trade opened a window (sent only while live)
    Plan(Plan),
    /// a window's paper record (every window that armed a slot; the main loop keeps those of its live windows)
    Paper(Box<m1::Rec>),
}
#[derive(Clone, Copy, Debug)]
pub struct Plan { pub mint: Pk, pub ag_slot: u64, pub ag_idx: u32, pub ag_buy: bool, pub lo: u64, pub hi: u64, pub v: f64, pub k: f64 }

#[derive(Clone, Copy, Default)]
struct TokSeen { fr: f32, pos: (u64, u32), v: u64, k: u64, ag: (u64, u32) }

/// an armed live window (the main loop's)
struct LiveW { mint: Pk, lo: u64, hi: u64, refs: [(u64, u64); NREF], limit: f64,
    /// the arming agent trade's place in the chain: only trades AFTER it move the window (the plan can reach the main loop while that
    /// very tx is still being handled)
    ag: (u64, u32) }

/// a live window's story (for its comparison record)
struct Story {
    mint: Pk, ag_slot: u64, ag_idx: u32, ag_buy: bool, lo: u64, hi: u64, size: u64, k: u64, t_arm: u64,
    sent: u32, lands: Vec<serde_json::Value>, results: std::collections::BTreeMap<String, u32>,
    /// the crossing trade as the executed feed showed it: (slot, idx, by the agent, limit price it crossed)
    cross: Option<(u64, u32, bool, f64)>,
    /// an agent tx seen before execution while armed: (slot, sell, b, stopped the slot's tries)
    shred: Option<(u64, bool, u16, bool)>,
    end: Option<&'static str>, ended: Option<Instant>,
    fill: Option<serde_json::Value>, exit: Option<serde_json::Value>, close: Option<serde_json::Value>, closed: Option<Instant>, realized: Option<i64>,
    paper: Option<Box<m1::Rec>>,
}

#[derive(Default)]
struct Stats {
    plans: u64, armed: u64, skips: FxHashMap<&'static str, u64>, ends: FxHashMap<&'static str, u64>, crossed: u64, crossed_nofill: u64,
    shreds: u64, shred_stops: u64,
    landed: std::collections::BTreeMap<String, u64>, per_path: std::collections::BTreeMap<String, [u64; 3]>,
    fills: u64, late_fills: u64, fee_failed: u64, fee_fills: u64, tips: u64, exits: FxHashMap<&'static str, u64>, closed: u64, unsold: u64,
    realized: i64, realized_n: u64, est: i64, wins: u64, cmp: u64, trips: u64, ctl_changes: u64, ctl_errors: u64,
    /// dip64 THE WALLET LEDGER (the loss cap's source; FINDINGS D.i.4): `realized` above is each closed position's wallet deltas (its
    /// buy and every sell of its sell loop, failed ones included: tx_payer); `fee_failed` the landed failed tries' fees; here the
    /// rest: `w_extra` = wallet deltas outside the position's own loop (the closes' rent back, the background UNSOLD retry's sells),
    /// `pend` = a closed position's placeholder until its wallet deltas are read (sold: the feed's estimate; UNSOLD: its whole cost)
    w_extra: i64, w_extra_n: u64, pend: FxHashMap<u64, i64>,
    /// dip64 the reserve guard: exits it forced
    reserve_exits: u64,
}

/// the probe's MH1 LIVE state (None without the interlock flag)
pub struct Live {
    pub cfg: LiveCfg,
    pub v: Vals,
    pub live: bool,
    /// a budget tripped / "live" was in the file at the start: held at log until the key is seen not live
    pub latch: Option<&'static str>,
    live_since: Option<Instant>,
    /// tests: minutes of live time added (the time limit without waiting)
    pub test_live_min: u64,
    pub sh: Arc<Mh1Sh>,
    rx: crossbeam_channel::Receiver<Up>,
    wins: FxHashMap<u64, LiveW>, by_mint: FxHashMap<Pk, u64>,
    ids: FxHashMap<u64, Story>, ids_q: VecDeque<u64>, by_key: FxHashMap<(Pk, u64), u64>,
    pend: VecDeque<u64>,
    /// the Mayhem tokens as the main loop last saw them trade: the fee rate, that trade's place and the pool after it, the newest
    /// AGENT trade's place (a plan reaches the main loop a moment after its trade: what happened in between is taken from here)
    tok: FxHashMap<Pk, TokSeen>,
    rz_tx: crossbeam_channel::Sender<(u64, i64)>, rz_rx: crossbeam_channel::Receiver<(u64, i64)>,
    agent_user: Pk, fmn: Pk, q8: Pk, bots: FxHashSet<Pk>,
    st: Stats,
    started: bool,
    /// dip64: the mints MH1 filled (the wallet ledger takes their closes / late sells)
    fill_mints: FxHashSet<Pk>,
}

impl Live {
    pub fn new(cfg: &LiveCfg) -> (Live, crossbeam_channel::Sender<Up>) {
        let (tx, rx) = crossbeam_channel::unbounded::<Up>();
        let (rz_tx, rz_rx) = crossbeam_channel::unbounded();
        let k = |s: &str| m1::pk(s).expect("a constant key");
        (Live { cfg: cfg.clone(), v: cfg.v, live: false, latch: None, live_since: None, test_live_min: 0, sh: Arc::new(Mh1Sh::new(cfg)), rx, wins: FxHashMap::default(), by_mint: FxHashMap::default(),
            ids: FxHashMap::default(), ids_q: VecDeque::new(), by_key: FxHashMap::default(), pend: VecDeque::new(), tok: FxHashMap::default(), rz_tx, rz_rx,
            agent_user: k(m1::AGENT_USER), fmn: k(m1::BOT_FMN), q8: k(m1::BOT_8QT), bots: m1::BOTS_OTHER.iter().filter_map(|s| m1::pk(s)).collect(), st: Stats::default(), started: false, fill_mints: FxHashSet::default() }, tx)
    }
    pub fn is_win(&self, w: u64) -> bool { self.ids.contains_key(&w) }
    pub fn mode(&self, m53: p53::Mode) -> M3 { if self.live { M3::Live } else if m53 == p53::Mode::Off { M3::Off } else { M3::Log } }
    pub fn armed_now(&self) -> usize { self.wins.len() }
    pub fn fills(&self) -> u64 { self.st.fills }
    pub fn fee_failed(&self) -> u64 { self.st.fee_failed }
    pub fn realized(&self) -> (i64, i64, u64) { (self.st.realized, self.st.est, self.st.realized_n) }
    pub fn trips(&self) -> u64 { self.st.trips }
    /// dip64 THE WALLET LEDGER's net (lamports): the closed positions' wallet deltas + the closes / late sells - the failed tries' fees
    /// + the placeholders of the positions whose deltas are not read yet
    pub fn wallet_net(&self) -> i64 { self.st.realized + self.st.w_extra - self.st.fee_failed as i64 + self.st.pend.values().sum::<i64>() }
    pub fn wallet_parts(&self) -> (i64, i64, u64, i64) { (self.st.realized, self.st.w_extra, self.st.fee_failed, self.st.pend.values().sum::<i64>()) }
    pub fn reserve_exits(&self) -> u64 { self.st.reserve_exits }
    pub fn skips(&self) -> &FxHashMap<&'static str, u64> { &self.st.skips }
    pub fn ends(&self) -> &FxHashMap<&'static str, u64> { &self.st.ends }
    /// the realized task's handle: (window, pnl) back to the main loop
    pub fn rz(&self) -> crossbeam_channel::Sender<(u64, i64)> { self.rz_tx.clone() }
    /// the budget reached now, if any (pure on the state: unit-tested through the probe)
    pub fn budget_hit(&self) -> Option<(&'static str, String)> {
        let v = &self.v;
        if self.st.fills >= v.max_fills { return Some(("max_fills", format!("{} fills >= {}", self.st.fills, v.max_fills))); }
        if self.st.fee_failed >= v.fee_budget { return Some(("fee_budget", format!("failed-try fees {:.6} SOL >= {:.6}", self.st.fee_failed as f64 / 1e9, v.fee_budget as f64 / 1e9))); }
        // dip64: the loss cap reads the WALLET LEDGER (buys, sells, rent, failed tries, failed sells), not the journal estimate
        // (r122: the journal booked -0.088 for a position that cost the wallet -0.342)
        let (rz, extra, ff, pend) = self.wallet_parts();
        let loss = -self.wallet_net();
        if loss >= v.loss_cap as i64 { return Some(("loss_cap", format!("wallet deltas {:+.6} SOL (positions {:+.6}, closes / late sells {:+.6}, failed tries -{:.6}, awaiting their read {:+.6}) <= -{:.6}",
            -loss as f64 / 1e9, rz as f64 / 1e9, extra as f64 / 1e9, ff as f64 / 1e9, pend as f64 / 1e9, v.loss_cap as f64 / 1e9))); }
        if v.minutes > 0 { if let Some(t) = self.live_since { if t.elapsed().as_secs() / 60 + self.test_live_min >= v.minutes { return Some(("time_limit", format!("{} min live >= {}", t.elapsed().as_secs() / 60 + self.test_live_min, v.minutes))); } } }
        None
    }
}

fn sorted(m: &FxHashMap<&'static str, u64>) -> String {
    let mut v: Vec<(&&str, &u64)> = m.iter().collect();
    v.sort();
    v.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")
}
fn map_json(m: &FxHashMap<&'static str, u64>) -> serde_json::Value { serde_json::Value::Object(m.iter().map(|(k, v)| (k.to_string(), serde_json::json!(v))).collect()) }

impl PsLive {
    #[inline]
    fn lv(&self) -> Option<&Live> { self.mh1.as_ref().and_then(|d| d.lv.as_ref()) }
    #[inline]
    fn lv_mut(&mut self) -> Option<&mut Live> { self.mh1.as_mut().and_then(|d| d.lv.as_mut()) }
    /// the interlock was given
    #[inline]
    pub(super) fn mh1_lv(&self) -> bool { self.lv().is_some() }
    /// window `w` is a live MH1 window (armed, ended, or its position open)
    #[inline]
    pub(super) fn mh1_w(&self, w: u64) -> bool { self.lv().is_some_and(|l| l.is_win(w)) }
    /// what an orphan of window `w` is valued at, if it is an MH1 window
    pub(super) fn mh1_spend(&self, w: u64) -> Option<u64> { self.lv().and_then(|l| l.ids.get(&w)).map(|s| s.size) }
    /// an MH1 position's exit: (slot timer, no ms timer) and its wall-clock backstop (ms); None: not an MH1 window
    pub(super) fn mh1_exit(&self, w: u64) -> Option<(u64, u64)> { self.lv().filter(|l| l.is_win(w)).map(|l| (l.cfg.params().timer, 0)) }
    pub(super) fn mh1_wall(&self, w: u64) -> Option<u64> { self.lv().filter(|l| l.is_win(w)).map(|l| l.cfg.params().timer * 400 + 3_000) }
    /// an MH1 position's sell options: its own CU price when --presend-live-mh1-sell-cu-price-micro is given (None: the run's sell)
    pub(super) fn mh1_sell_x(&self) -> Option<SellX> { self.lv().and_then(|l| l.cfg.sell_cu_price).map(|p| SellX { keep: 0, cu_price: Some(p), lot: 0 }) }
    /// the realized record's tag of an MH1 window
    pub(super) fn mh1_tag(&self, w: u64) -> Option<serde_json::Value> {
        let s = self.lv()?.ids.get(&w)?;
        Some(serde_json::json!({"ag_slot": s.ag_slot, "ag_idx": s.ag_idx, "armed": [s.lo, s.hi], "wkey": wkey(&s.mint, s.ag_slot, s.ag_idx)}))
    }
    /// the realized task's handle for window `w` (None: not an MH1 window)
    pub(super) fn mh1_rz(&self, w: u64) -> Option<crossbeam_channel::Sender<(u64, i64)>> { self.lv().filter(|l| l.is_win(w)).map(|l| l.rz()) }
    /// positions open that are NOT MH1's (the one-position pause's count)
    /// dip57: nor BT's (with neither kind live: any open position, dip54)
    pub(super) fn mh1_other_pos_open(&self) -> bool {
        // dip62: nor WF1's (without its interlock: dip61's line below)
        if self.wf1l.is_some() { return self.pos.values().any(|p| !self.mh1_w(p.w) && !self.bt_w(p.w) && !self.wf1l_w(p.w) && !self.pf1_w(p.w)); }
        // dip63 part 3: nor PF1's (no PF1 window ever: dip62s's line below)
        if self.pf1_any() { return self.pos.values().any(|p| !self.mh1_w(p.w) && !self.bt_w(p.w) && !self.pf1_w(p.w)); }
        match (self.lv(), self.bt.as_ref()) { (None, None) => !self.pos.is_empty(), (l, b) => self.pos.values().any(|p| !l.is_some_and(|l| l.is_win(p.w)) && !b.is_some_and(|b| b.is_win(p.w))) } }
    /// MH1's tries sent so far (the log mode's free-budget sample counts them)
    pub(super) fn mh1_sent(&self) -> u64 { self.lv().map_or(0, |l| l.sh.sent.load(Ordering::Relaxed)) }

    /// the start: the record and the lines (nothing without the interlock)
    pub(super) fn mh1_live_start(&mut self) {
        let fail = self.mh1_fail_fee();
        let (run_cu, run_price, run_tip) = (self.cfg.cu_limit, self.cfg.cu_price, self.cfg.tip);
        let dry = self.cfg.dry;
        let Some(l) = self.lv_mut() else { return };
        if l.started { return; }
        l.started = true;
        let p = l.cfg.params();
        let r = serde_json::json!({"ev": "presend_live_mh1_live_start", "kind": "mh1", "cfg": l.cfg.json(), "mode": "log", "params": p, "fail_fee": fail, "run": {"cu_limit": run_cu, "cu_price": run_price, "tip": run_tip, "dry": dry},
            "t": arbx::feeds::clock::now_ns()});
        let line = format!("DIP55 MH1 LIVE is ALLOWED for this run (--presend-live-mh1-live-allow on) and STARTS AT LOG: write \"{KEY}\": \"live\" to the control file to send | size {:.3} SOL (cap {CAP_FRAC} x the limit pool, floor {:.2}), {} tries per armed slot, slots +{}..+{}, limit {:.2}x the slot-start price, exit TP {}x on an agent buy / {} slots ({}) | windows <= {}, positions <= {}, tries <= {}/s | budgets: {} fills, failed-try fees {:.3} SOL, loss {:.3} SOL, {} | fees: CU limit {}, CU price {}, tip {}, lanes {}, sell CU price {} | failed try ~{fail} lamports",
            l.v.size as f64 / 1e9, FLOOR as f64 / 1e9, l.v.k, p.lo, p.hi, p.limit, p.tp, p.timer, p.tag(), l.v.max_windows, l.v.max_positions, l.v.tps, l.v.max_fills, l.v.fee_budget as f64 / 1e9, l.v.loss_cap as f64 / 1e9,
            if l.v.minutes > 0 { format!("{} min", l.v.minutes) } else { "no time limit".into() }, l.cfg.cu_limit.map_or(format!("{run_cu} (the run's)"), |x| x.to_string()), l.cfg.cu_price.map_or(format!("{run_price} (the run's)"), |x| x.to_string()),
            l.cfg.tip.map_or("the lane's (the run's)".to_string(), |x| format!("{x} lamports")), l.cfg.lanes.as_ref().map_or("all of the run's routes".to_string(), |x| x.join("+")),
            l.cfg.sell_cu_price.map_or("the run's".to_string(), |x| x.to_string()));
        let eff_cu = l.cfg.cu_limit.unwrap_or(run_cu);
        self.rec(r);
        self.line(line);
        // MEASURED 11-20 (mh1_sim.py, three live Mayhem curves): the try used 83,689 .. 95,996 CU before the tip transfer
        if eff_cu < 105_000 { self.line(format!("DIP55 MH1 LIVE WARNING: the try's CU limit is {eff_cu}; a Mayhem buy try was measured at up to 95,996 CU (+ the tip transfer): give --presend-live-mh1-cu-limit 120000")); }
    }

    /// what one failed MH1 try costs when the feed does not show its fee (5,000 + CU limit x CU price)
    pub(super) fn mh1_fail_fee(&self) -> u64 {
        let (cl, cp) = self.lv().map_or((None, None), |l| (l.cfg.cu_limit, l.cfg.cu_price));
        psfeeab::fail_fee(cl.unwrap_or(self.cfg.cu_limit), cp.unwrap_or(self.cfg.cu_price))
    }

    // ---- the control keys ----------------------------------------------------------------------------------------------

    /// the control file with the interlock on (ps53's reader hands it over; `first` = the start's read)
    pub(super) fn mh1_ctl55(&mut self, got: std::result::Result<Ctl, String>, path: &str, first: bool) {
        let now = arbx::feeds::clock::now_ns();
        let c = match got {
            Err(e) => {
                if let Some(l) = self.lv_mut() { l.st.ctl_errors += 1; }
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY, "err": e, "path": path, "dip55": true, "t": now}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip55: the control file REFUSED ({e}): nothing changes"));
                return;
            }
            Ok(c) => c,
        };
        for (k, e) in &c.errs {
            if let Some(l) = self.lv_mut() { l.st.ctl_errors += 1; }
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip55": true, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip55: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        // the values (absent = the start flag's value; bad = the old value)
        for (i, k) in KEYS.iter().enumerate() {
            let Some(l) = self.lv_mut() else { return };
            let (was, want) = (l.v.get(i), match c.kv[i] { Kv::Absent => l.cfg.v.get(i), Kv::Bad => l.v.get(i), Kv::Val(n) => n });
            if want == was { continue; }
            l.v.set(i, want); l.st.ctl_changes += 1;
            match i { 3 => l.sh.max_pos.store(want, Ordering::Relaxed), 4 => *l.sh.tps.lock().unwrap() = bucket(want), _ => {} }
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip55": {*k: Vals::show(i, want)}, "was": {"dip55": {*k: Vals::show(i, was)}}, "path": path, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip55: {k} {} -> {} ({path})", Vals::show(i, was), Vals::show(i, want)));
        }
        // the mode
        let Some(d) = self.mh1.as_ref() else { return };
        let Some(l) = d.lv.as_ref() else { return };
        let was = l.mode(d.mode);
        let asked = match c.mode { Kv::Absent => M3::Log, Kv::Bad => return, Kv::Val(m) => m };
        let mut want = asked;
        let mut held: Option<&'static str> = None;
        if asked == M3::Live {
            if first { held = Some("start"); }
            else if let Some(why) = l.latch { held = Some(why); }
            if held.is_some() { want = if was == M3::Live { M3::Log } else { was }; }
        }
        if let Some(l) = self.lv_mut() { if asked != M3::Live { l.latch = None; } else if first { l.latch = Some("start"); } }
        if let Some(why) = held {
            if first || was != want {
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY, "err": format!("live held ({why})"), "kept": want.s(), "path": path, "dip55": true, "t": now}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip55: \"{KEY}\": \"live\" is HELD at {} ({}): write \"log\", then \"live\" again to go live", want.s(),
                    if why == "start" { "it was in the control file when the run started".to_string() } else { format!("the {why} budget tripped") }));
            }
        }
        if want == was { return; }
        self.mh1_set_mode(want, was, path, None);
        // a budget already exhausted trips again at once (the record says which)
        if want == M3::Live { self.mh1_budget_check(); }
    }

    /// dip64: the control file's "mh_reserve_min" (absent = 0.30; a bad value: the old one stays), for the sender and the hold rule
    pub(super) fn mh1_reserve_ctl(&mut self, got: Kv<u64>, path: &str) {
        let Some(l) = self.lv() else { return };
        let was = l.sh.reserve_bps.load(Ordering::Relaxed);
        let now = arbx::feeds::clock::now_ns();
        let want = match got {
            Kv::Absent => RESERVE_BPS,
            Kv::Val(n) => n,
            Kv::Bad => {
                if let Some(l) = self.lv_mut() { l.st.ctl_errors += 1; }
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_RESERVE, "err": "a number 0..0.95 (0 = off)", "kept": was as f64 / 1e4, "path": path, "dip64": true, "t": now}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip64: \"{K_RESERVE}\" REFUSED (a number 0..0.95; 0 = off): stays {:.2}", was as f64 / 1e4));
                return;
            }
        };
        if want == was { return; }
        if let Some(l) = self.lv_mut() { l.sh.reserve_bps.store(want, Ordering::Relaxed); l.st.ctl_changes += 1; }
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip64": {K_RESERVE: want as f64 / 1e4}, "was": {"dip64": {K_RESERVE: was as f64 / 1e4}}, "path": path, "t": now}));
        self.line(format!("  PRESEND LIVE LEDGER MODES dip64: {K_RESERVE} {:.2} -> {:.2} ({path}) | MH1: no try while the pool's real / virtual token reserve is under it; a held MH1 position is sold at once when a trade leaves it under{}",
            was as f64 / 1e4, want as f64 / 1e4, if want == 0 { " | 0 = THE GUARD IS OFF" } else { "" }));
    }

    /// the mode now (`by`: a budget's name when MH1 switched itself back)
    fn mh1_set_mode(&mut self, want: M3, was: M3, path: &str, by: Option<&'static str>) {
        let now = arbx::feeds::clock::now_ns();
        let Some(d) = self.mh1.as_mut() else { return };
        d.mode = if want == M3::Off { p53::Mode::Off } else { p53::Mode::Log };
        let Some(l) = d.lv.as_mut() else { return };
        l.live = want == M3::Live;
        l.live_since = l.live.then(Instant::now);
        l.sh.live.store(l.live, Ordering::SeqCst);
        l.st.ctl_changes += 1;
        let ids: Vec<u64> = if l.live { Vec::new() } else { l.wins.keys().copied().collect() };
        let mut r = serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip55": {KEY: want.s()}, "was": {"dip55": {KEY: was.s()}}, "path": path, "t": now});
        if let Some(b) = by { r["by"] = "budget".into(); r["budget"] = b.into(); }
        self.rec(r);
        self.line(format!("  PRESEND LIVE LEDGER MODES dip55: {KEY} {} -> {} ({}){}", was.s(), want.s(), by.map_or(path.to_string(), |b| format!("by itself: the {b} budget")),
            if want == M3::Live { " | LIVE: real MH1 tries are sent now" } else if was == M3::Live { " | nothing more is sent for MH1; open MH1 positions finish their exit" } else { "" }));
        // leaving live: the armed windows end (their tries in flight resolve as any; open positions exit as usual)
        for id in ids { self.disarm(id, "mh1_mode"); }
    }

    /// the budgets (tick, after a fill / a failed try / a realized result): reached -> back to LOG by itself
    pub(super) fn mh1_budget_check(&mut self) {
        let Some(l) = self.lv() else { return };
        if !l.live { return; }
        let Some((why, what)) = l.budget_hit() else { return };
        let v = l.v;
        let (fills, fee, rz, est) = (l.st.fills, l.st.fee_failed, l.st.realized, l.st.est);
        let (wnet, wparts) = (l.wallet_net(), l.wallet_parts());
        if let Some(l) = self.lv_mut() { l.latch = Some(why); l.st.trips += 1; }
        self.rec(serde_json::json!({"ev": "presend_live_mh1_budget", "kind": "mh1", "budget": why, "what": what, "fills": fills, "fee_failed": fee, "realized": rz, "realized_est": est, "limits": v.json(),
            "wallet_net": wnet, "wallet": {"positions": wparts.0, "extra": wparts.1, "failed_tries": wparts.2, "awaiting": wparts.3}, "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  PRESEND LIVE MH1 BUDGET REACHED ({why}: {what}): MH1 goes back to LOG by itself; open MH1 positions finish their exit. To continue: raise that budget's key, write \"{KEY}\": \"log\", then \"live\""));
        self.mh1_set_mode(M3::Log, M3::Live, "budget", Some(why));
        self.alert(arbx::alerts::Level::Warning, "dip_mh1_budget", why, "⏸️", "MH1 back to LOG: a budget was reached", arbx::alerts::format::Body::new().kv("budget", why.to_string()).kv("what", what)
            .kv("fills", fills.to_string()).kv("failed-try fees", format!("{:.4} SOL", fee as f64 / 1e9)).kv("realized", format!("{:+.4} SOL", rz as f64 / 1e9)));
    }

    // ---- the feed ------------------------------------------------------------------------------------------------------

    /// an agent tx seen BEFORE execution (ps53's mh1_arrival found its instruction): stop-on-shred for an armed token
    pub(super) fn mh1_shred(&mut self, slot: u64, x: &m1::AgentIx) {
        let Some(mint) = x.mint else { return };
        let Some(l) = self.lv_mut() else { return };
        let Some(&id) = l.by_mint.get(&mint) else { return };
        l.st.shreds += 1;
        // a Buy, or a Sell that cannot reach the limit: this slot's tries are over (its execution ends the window)
        let stop = !x.sell || x.b > SHRED_B;
        if stop { l.st.shred_stops += 1; }
        if let Some(s) = l.ids.get_mut(&id) { if s.shred.is_none() { s.shred = Some((slot, x.sell, x.b, stop)); } }
        if !stop { return; }
        let mut g = self.sh.wins.lock().unwrap();
        if let Some(m) = g.iter_mut().find(|s| s.id == id).and_then(|s| s.mh1.as_mut()) { m.stop_slot = m.stop_slot.max(slot); }
    }

    /// ONE EXECUTED TX, after the mh1 thread was fed (ps53's mh1_exec): the plans, the armed windows' references / crosses / ends,
    /// the positions' take-profit
    pub(super) fn mh1_live_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, reactive_open: &dyn Fn(&Pk) -> bool) {
        if !self.mh1_lv() { return; }
        // this tx's trades FIRST (an agent trade ends the window armed before it), then the plans (the window that trade opens)
        if x.ok && !x.trades.is_empty() { self.mh1_trades(a, x); }
        self.mh1_ups(reactive_open);
    }

    fn mh1_trades(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo) {
        let user = self.user;
        let agent_signer = a.tx.keys.first().copied();
        for e in x.trades.iter().filter(|e| e.tok != 0) {
            let Some(d) = self.mh1.as_mut() else { return };
            let by_agent = agent_signer == Some(d.agent_signer());
            let mayhem = d.is_mayhem(&e.mint);
            let Some(l) = d.lv.as_mut() else { return };
            let agent = by_agent || e.user == l.agent_user;
            // the tokens the mh1 thread is fed, as this loop sees them (the next arm's fee rate; what a late plan missed)
            if agent || mayhem {
                if l.tok.len() > 50_000 { l.tok.clear(); }
                let t = l.tok.entry(e.mint).or_default();
                t.fr = arbx::presend::fee_rate(e.fbps, e.cbps) as f32; t.pos = (a.slot, x.index as u32); t.v = e.vsol; t.k = e.vtok;
                if agent { t.ag = t.pos; }
            }
            // an armed window on this token
            if let Some(&id) = l.by_mint.get(&e.mint) {
                let mut end: Option<&'static str> = None;
                let mut cut: Option<u64> = None;
                if let Some(w) = l.wins.get_mut(&id).filter(|w| (a.slot, x.index as u32) > w.ag) {
                    // the trade's slot is over for every LATER armed slot's start: their reference is the pool after it
                    let mut ch = false;
                    for i in 0..NREF { if a.slot < w.lo + i as u64 && w.refs[i] != (e.vsol, e.vtok) { w.refs[i] = (e.vsol, e.vtok); ch = true; } }
                    if ch { if let Some(m) = self.sh.wins.lock().unwrap().iter_mut().find(|s| s.id == id).and_then(|s| s.mh1.as_mut()) { m.refs = w.refs; } }
                    if e.user != user {
                        // a cross: a trade IN an armed slot (inside the band at its start) that leaves the price at or under the limit
                        let i = a.slot.wrapping_sub(w.lo) as usize;
                        let crossed = a.slot >= w.lo && a.slot <= w.hi && i < NREF && {
                            let (v, k) = w.refs[i];
                            let (p, v_ok) = self::band(l.cfg.params(), v);
                            let _ = p;
                            v_ok && k > 0 && (e.vsol as f64 / (e.vtok as f64).max(1.0)) <= w.limit * (v as f64 / k as f64)
                        };
                        if crossed {
                            if let Some(s) = l.ids.get_mut(&id) { if s.cross.is_none() { let (v, k) = w.refs[i]; s.cross = Some((a.slot, x.index as u32, agent, w.limit * (v as f64 / k as f64))); l.st.crossed += 1; } }
                            // the rule's window ends with the crossing slot (the tries signed for it decide)
                            if w.hi > a.slot { w.hi = a.slot; cut = Some(a.slot); }
                        } else if agent { end = Some("mh1_agent_traded"); }
                    }
                }
                if let Some(c) = cut {
                    if let Some(w) = self.wins.get_mut(&id) { w.en_slot = w.en_slot.min(c); }
                    if let Some(s) = self.sh.wins.lock().unwrap().iter_mut().find(|s| s.id == id) { s.en_slot = s.en_slot.min(c); if let Some(m) = s.mh1.as_mut() { m.hi = m.hi.min(c); } }
                }
                if let Some(why) = end { self.disarm(id, why); }
            }
            // THE TAKE-PROFIT: an agent BUY in a later slot than our fill that leaves the price >= tp x our entry -> sell now (no RPC)
            if agent && e.buy {
                let tp = self.lv().map_or(f64::INFINITY, |l| l.cfg.params().tp);
                let hit = self.pos.get(&e.mint).filter(|p| p.exit.is_none() && p.tokens > 0 && a.slot > p.land.0 && self.mh1_w(p.w)).and_then(|p| {
                    let entry = p.sol_in() as f64 / (p.tokens_all() as f64).max(1.0);
                    let x = (e.vsol as f64 / (e.vtok as f64).max(1.0)) / entry;
                    (entry > 0.0 && x >= tp).then_some(x)
                });
                if let Some(xv) = hit { let m = e.mint; self.exit(&m, "mh1-tp", a.slot, xv, a.t_rx); }
            }
            // dip64 THE RESERVE GUARD while we hold: a trade that leaves real / virtual token reserve under the minimum -> sell now
            // (no RPC; one agent buy can complete such a curve, and a completed curve cannot be sold)
            let rb = self.lv().map_or(0, |l| l.sh.reserve_bps.load(Ordering::Relaxed));
            if rb > 0 {
                let ratio = m1::reserve_ratio(e.vtok as f64);
                if ratio * 1e4 < rb as f64 && self.pos.get(&e.mint).is_some_and(|p| p.exit.is_none() && p.tokens > 0 && self.mh1_w(p.w)) {
                    let m = e.mint;
                    if let Some(l) = self.lv_mut() { l.st.reserve_exits += 1; }
                    self.exit(&m, "mh1-reserve", a.slot, ratio, a.t_rx);
                }
            }
        }
    }

    /// the mh1 thread's messages: plans (a live arm each, when nothing blocks it), paper records (kept for our windows)
    pub(super) fn mh1_ups(&mut self, reactive_open: &dyn Fn(&Pk) -> bool) {
        loop {
            let Some(l) = self.lv_mut() else { return };
            let Ok(u) = l.rx.try_recv() else { return };
            match u {
                Up::Plan(p) => {
                    l.st.plans += 1;
                    match self.mh1_block(&p, reactive_open) {
                        Some(why) => { if let Some(l) = self.lv_mut() { *l.st.skips.entry(why).or_default() += 1; } }
                        None => self.mh1_arm(p),
                    }
                }
                Up::Paper(r) => {
                    let Some(&id) = l.by_key.get(&(r.mint, r.ag_slot)) else { continue };
                    if let Some(s) = l.ids.get_mut(&id) { if s.ag_idx == r.ag_idx { s.paper = Some(r); } }
                }
            }
        }
    }

    /// what keeps a plan from arming now (None: it arms)
    fn mh1_block(&mut self, p: &Plan, reactive_open: &dyn Fn(&Pk) -> bool) -> Option<&'static str> {
        let l = self.lv()?;
        if !l.live { return Some("mh1_not_live"); }
        if (p.hi.saturating_sub(p.lo)) as usize >= NREF || p.hi < p.lo { return Some("mh1_bad_plan"); }
        // the agent traded the token again before the plan got here: the rule's window is over already
        if l.tok.get(&p.mint).is_some_and(|t| t.ag > (p.ag_slot, p.ag_idx)) { return Some("mh1_stale_plan"); }
        if l.wins.len() as u64 >= l.v.max_windows { return Some("mh1_cap_windows"); }
        if l.sh.open_pos.load(Ordering::Relaxed) >= l.v.max_positions { return Some("mh1_cap_positions"); }
        if self.sh.cur_slot() > p.hi { return Some("mh1_late"); }
        if self.paused47_peek() { return Some("pause_window"); }
        if self.stopped.is_some() || DIP_NO_FIRE.load(Ordering::Relaxed) { return Some("stopped"); }
        if breaker_paused(&self.sh) { return Some("breaker"); }
        let mint = &p.mint;
        if self.armed.contains_key(mint) { return Some("blocked_armed"); }
        if self.pos.contains_key(mint) || self.free_at.get(mint).is_some_and(|f| Instant::now() < *f) { return Some("blocked_position"); }
        if self.atas.contains_key(mint) { return Some("blocked_ata_open"); }
        // a try of an earlier window of this token can still land at or after this window's first armed slot (an MH1 try's deadline is
        // its own armed slot, so the window an agent trade just ended never reaches the one that trade opens two slots later)
        if self.quiet.get(mint).is_some_and(|&q| q >= p.lo) { return Some("blocked_inflight"); }
        if reactive_open(mint) { return Some("reactive_position"); }
        None
    }

    /// ARM a live MH1 window now: the sender's window (silent until its first armed slot), the probe's window, its record
    fn mh1_arm(&mut self, p: Plan) {
        self.wid += 1;
        let id = self.wid;
        let st_ns = arbx::fast::mono_ns();
        let slot_ns = arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000;
        let now = arbx::feeds::clock::now_ns();
        let slot = self.sh.cur_slot();
        let Some(l) = self.lv_mut() else { return };
        let (par, v) = (l.cfg.params(), l.v);
        let mut rf = ((p.v.max(0.0)) as u64, (p.k.max(0.0)) as u64);
        let seen = l.tok.get(&p.mint).copied();
        // a trade of another wallet between the arming trade and now (the plan came a moment late): the pool as it stands
        if let Some(t) = seen.filter(|t| t.pos > (p.ag_slot, p.ag_idx) && t.pos.0 < p.lo && t.k > 0) { rf = (t.v, t.k); }
        let refs = [rf; NREF];
        let fr = seen.filter(|t| t.fr > 0.0).map_or(m1::FEE, |t| t.fr as f64);
        let launch = mx::launch_of(p.mint);
        let w = Mh1W { lo: p.lo, hi: p.hi, refs, stop_slot: 0, size: v.size, limit: par.limit, v_lo: par.v_lo as u64, v_hi: par.v_hi as u64, sh: l.sh.clone() };
        l.wins.insert(id, LiveW { mint: p.mint, lo: p.lo, hi: p.hi, refs, limit: par.limit, ag: (p.ag_slot, p.ag_idx) });
        l.by_mint.insert(p.mint, id);
        l.by_key.insert((p.mint, p.ag_slot), id);
        l.ids.insert(id, Story { mint: p.mint, ag_slot: p.ag_slot, ag_idx: p.ag_idx, ag_buy: p.ag_buy, lo: p.lo, hi: p.hi, size: v.size, k: v.k, t_arm: now, sent: 0, lands: Vec::new(), results: Default::default(), cross: None,
            shred: None, end: None, ended: None, fill: None, exit: None, close: None, closed: None, realized: None, paper: None });
        l.ids_q.push_back(id);
        while l.ids_q.len() > IDS { if let Some(o) = l.ids_q.pop_front() { if let Some(s) = l.ids.remove(&o) { if l.by_key.get(&(s.mint, s.ag_slot)) == Some(&o) { l.by_key.remove(&(s.mint, s.ag_slot)); } } } }
        l.st.armed += 1;
        self.launches.insert(p.mint, launch.clone());
        // no T2 / re-arm filter state on this window: no FP-NOBOT cell, no fee arm, no blocklist cell, no bot depth copy, no holder
        // floors, no fleet / rival snapshot. The global rules stay (send_gate, the caps, the deadline, the ATA guard)
        self.sh.wins.lock().unwrap().push(SWin { id, mint: p.mint, launch, st_ns, stop_ns: u64::MAX, en_slot: p.hi, vsol: rf.0, vtok: rf.1, fr, pos: (p.ag_slot, p.ag_idx, 0), pace: pl::Pace::new(st_ns, v.k, slot_ns), n: 0, done: false,
            spend: v.size, rearm: false, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk: None, bd: None, g43: Default::default(), p46: None, rfl: Default::default(), rg: Default::default(), pd7: None, mh1: Some(w), bt: None, wf1: None });
        self.armed.insert(p.mint, id);
        self.f47_arm(id);
        self.tapes.entry(p.mint).or_insert_with(|| (VecDeque::new(), 0));
        let agent = self.lv().map(|l| l.agent_user).unwrap_or_default();
        self.wins.insert(id, Win { id, mint: p.mint, whale: agent, trig_slot: p.ag_slot, en_slot: p.hi, armed_at: Instant::now(), stop_at: None, sent: 0, resolved: 0, unseen: 0,
            last_deadline: 0, disarmed: None, filled: false, checked: false, quiet: 0, qj: None, qkey: None, q_others: None, dl: None, excl: Vec::new() });
        self.rec(serde_json::json!({"ev": "presend_live_mh1_arm", "kind": "mh1", "w": id, "mint": b58(&p.mint), "ag_slot": p.ag_slot, "ag_idx": p.ag_idx, "ag_buy": p.ag_buy, "armed": [p.lo, p.hi], "slot": slot,
            "ref": {"vsol": rf.0, "vtok": rf.1}, "limit": par.limit, "size": v.size, "k": v.k, "fr": fr, "wkey": wkey(&p.mint, p.ag_slot, p.ag_idx), "t": now}));
    }

    /// a T2 / wide trigger arms on `mint`, or a re-arm check runs on it: an armed MH1 window gives the token up ("superseded")
    pub(super) fn mh1_take_over(&mut self, mint: &Pk) {
        if !self.mh1_lv() { return; }
        if let Some(&id) = self.armed.get(mint) { if self.lv().is_some_and(|l| l.wins.contains_key(&id)) { self.disarm(id, "superseded"); } }
    }

    /// disarm(): an MH1 window ended: its record's part (None: not one)
    pub(super) fn mh1_end(&mut self, id: u64, why: &'static str) -> Option<serde_json::Value> {
        let l = self.lv_mut()?;
        let w = l.wins.remove(&id)?;
        if l.by_mint.get(&w.mint) == Some(&id) { l.by_mint.remove(&w.mint); }
        let s = l.ids.get_mut(&id)?;
        let why2 = if why == "expired" && s.cross.is_some() { "crossed_nofill" } else { why };
        s.end = Some(why2); s.ended = Some(Instant::now());
        *l.st.ends.entry(why2).or_default() += 1;
        if why2 == "crossed_nofill" { l.st.crossed_nofill += 1; }
        let j = serde_json::json!({"ag_slot": s.ag_slot, "ag_idx": s.ag_idx, "armed": [w.lo, w.hi], "end": why2, "cross": s.cross.map(|c| serde_json::json!({"slot": c.0, "idx": c.1, "agent": c.2})),
            "shred": s.shred.map(|x| serde_json::json!({"slot": x.0, "sell": x.1, "b": x.2, "stopped": x.3}))});
        l.pend.push_back(id);
        Some(j)
    }

    // ---- the tries -----------------------------------------------------------------------------------------------------

    /// drain_atts: a registered MH1 try (its own counts; the T2 per-path / per-client counts never see it)
    pub(super) fn mh1_att(&mut self, a: &Att) {
        let Some(l) = self.lv_mut() else { return };
        l.st.per_path.entry(a.path.clone()).or_default()[0] += 1;
        if let Some(s) = l.ids.get_mut(&a.w) { s.sent += 1; }
    }

    /// resolve(): an MH1 try's result (its own counts)
    pub(super) fn mh1_resolved(&mut self, att: &Att, res: &str) {
        let Some(l) = self.lv_mut() else { return };
        *l.st.landed.entry(res.to_string()).or_default() += 1;
        let c = l.st.per_path.entry(att.path.clone()).or_default();
        if res == "ok" { c[1] += 1; } else if res != "unseen" { c[2] += 1; }
        if let Some(s) = l.ids.get_mut(&att.w) { *s.results.entry(res.to_string()).or_default() += 1; }
    }

    /// on_arrival: a landed FAILED MH1 try's fee (MH1's own budget; never the run's 24 h fee budget)
    pub(super) fn mh1_failed(&mut self, fee: u64) {
        if let Some(l) = self.lv_mut() { l.st.fee_failed += fee; }
        self.mh1_budget_check();
    }

    /// who bought on the token between the crossing trade and our tx (the tape): the record's "behind"
    fn mh1_behind(&self, mint: &Pk, cross: (u64, u32), ours: (u64, u32)) -> serde_json::Value {
        let Some(l) = self.lv() else { return serde_json::Value::Null };
        let Some((tp, _)) = self.tapes.get(mint) else { return serde_json::Value::Null };
        let (mut n, mut fmn, mut q8, mut bot, mut first): (u32, Option<u32>, Option<u32>, Option<(u32, String)>, Vec<serde_json::Value>) = (0, None, None, None, Vec::new());
        let mut seen: FxHashSet<(u64, u32, i32)> = FxHashSet::default();
        let mut v: Vec<&pl::Trade> = tp.iter().filter(|t| (t.s, t.i) > cross && (t.s, t.i) < ours && t.buy && t.user != l.agent_user && t.user != self.user).collect();
        v.sort_by_key(|t| t.pos());
        for t in v {
            if !seen.insert(t.pos()) { continue; }
            n += 1;
            if t.user == l.fmn { fmn.get_or_insert(t.i); } else if t.user == l.q8 { q8.get_or_insert(t.i); } else if l.bots.contains(&t.user) && bot.is_none() { bot = Some((t.i, b58(&t.user)[..8].to_string())); }
            if first.len() < 6 { first.push(serde_json::json!({"slot": t.s, "idx": t.i, "user": b58(&t.user)[..8].to_string(), "sol": t.sol})); }
        }
        serde_json::json!({"n": n, "fmn_idx": fmn, "q8_idx": q8, "bot_idx": bot.as_ref().map(|b| b.0), "bot": bot.map(|b| b.1), "first": first})
    }

    /// tick: an MH1 try's landing record: its kind, the armed slot it was signed for, where it landed against the crossing trade
    pub(super) fn mh1_land_rec(&mut self, r: &mut serde_json::Value, l: &Land) {
        if !self.mh1_w(l.att.w) { return; }
        r["kind"] = "mh1".into();
        let Some(s) = self.lv().and_then(|x| x.ids.get(&l.att.w)) else { return };
        let mut j = serde_json::json!({"armed_slot": l.att.deadline, "spend": l.att.x46.spend});
        if let (Some(c), Some(idx), true) = (s.cross, l.idx, l.res != "unseen") {
            j["cross"] = serde_json::json!({"slot": c.0, "idx": c.1, "agent": c.2});
            j["slots_after_cross"] = (l.slot as i64 - c.0 as i64).into();
            if l.slot == c.0 { j["pos_after_cross"] = (idx as i64 - c.1 as i64).into(); }
            if (l.slot, idx as u32) > (c.0, c.1) { j["behind"] = self.mh1_behind(&l.att.mint, (c.0, c.1), (l.slot, idx as u32)); }
        }
        r["mh1"] = j.clone();
        let (n, res, slot, idx, path) = (l.att.n, l.res.clone(), l.slot, l.idx, l.att.path.clone());
        if let Some(s) = self.lv_mut().and_then(|x| x.ids.get_mut(&l.att.w)) {
            if s.lands.len() < 12 { j["n"] = n.into(); j["res"] = res.into(); j["slot"] = slot.into(); j["idx"] = idx.into(); j["path"] = path.into(); s.lands.push(j); }
        }
    }

    // ---- the position --------------------------------------------------------------------------------------------------

    /// fill_inner: an MH1 try filled (its own counts; the story's fill)
    pub(super) fn mh1_fill(&mut self, att: &Att, t: &pl::Trade, fee: u64, window_open: bool) -> Option<serde_json::Value> {
        if !self.mh1_w(att.w) { return None; }
        let cross = self.lv().and_then(|l| l.ids.get(&att.w)).and_then(|s| s.cross);
        let behind = cross.filter(|c| (t.s, t.i) > (c.0, c.1)).map(|c| self.mh1_behind(&t.mint, (c.0, c.1), (t.s, t.i)));
        let l = self.lv_mut()?;
        l.st.fills += 1; l.st.fee_fills += fee; l.st.tips += att.tip;
        // dip64: this mint's later wallet deltas (its account's close, a background UNSOLD retry) go to MH1's wallet ledger
        if l.fill_mints.len() > 20_000 { l.fill_mints.clear(); }
        if l.fill_mints.insert(t.mint) { mayhem_wallet_watch(t.mint); }
        if !window_open { l.st.late_fills += 1; }
        let s = l.ids.get_mut(&att.w)?;
        let entry = t.sol as f64 / (t.tok as f64).max(1.0);
        let mut j = serde_json::json!({"ag_slot": s.ag_slot, "ag_idx": s.ag_idx, "armed": [s.lo, s.hi], "armed_slot": att.deadline, "slot": t.s, "idx": t.i, "tokens": t.tok, "sol_in": t.sol, "p_entry": entry,
            "p_pre": t.p_pre(), "limit_p": att.lim, "p_vs_limit": if att.lim > 0.0 { t.p_pre() / att.lim } else { 0.0 }, "path": att.path, "tip": att.tip, "fee": fee});
        if let Some(c) = cross {
            j["cross"] = serde_json::json!({"slot": c.0, "idx": c.1, "agent": c.2});
            j["slots_after_cross"] = (t.s as i64 - c.0 as i64).into();
            if t.s == c.0 { j["pos_after_cross"] = (t.i as i64 - c.1 as i64).into(); }
        }
        if let Some(b) = behind { j["behind"] = b; }
        s.fill = Some(j.clone());
        Some(j)
    }

    /// the cap's count for the sender (after a fill / a close)
    pub(super) fn mh1_pos_sync(&mut self) {
        let Some(l) = self.lv() else { return };
        let n = self.pos.values().filter(|p| l.is_win(p.w)).count() as u64;
        l.sh.open_pos.store(n, Ordering::Relaxed);
    }

    /// exit(): an MH1 position's exit decision
    pub(super) fn mh1_exit_note(&mut self, w: u64, why: &'static str, slot: u64, val: f64, held: i64) {
        let Some(l) = self.lv_mut() else { return };
        if !l.is_win(w) { return; }
        *l.st.exits.entry(why).or_default() += 1;
        if let Some(s) = l.ids.get_mut(&w) { if s.exit.is_none() { s.exit = Some(serde_json::json!({"why": why, "slot": slot, "slots_held": held, "value": if val.is_nan() { serde_json::Value::Null } else { serde_json::json!(val) }})); } }
    }

    /// close_pos: an MH1 position is done: its own counts, the fast loss estimate (the feed's curve P&L less the buys' fees and tips)
    pub(super) fn mh1_close(&mut self, p: &PPos, sold: bool) {
        if !self.mh1_w(p.w) { return; }
        let est = p.curve_pnl().map(|c| c - p.fees() as i64 - p.tips() as i64);
        let j = serde_json::json!({"result": if sold { "sold" } else { "UNSOLD" }, "curve_pnl": p.curve_pnl(), "sol_in": p.sol_in(), "sol_out": (!p.sell_lands.is_empty()).then(|| p.sol_out()), "sell_land": p.sell_lands.last(),
            "rounds": p.round, "sells": p.sells.len(), "held_s": p.opened.elapsed().as_secs_f64(), "fees": p.fees(), "tips": p.tips()});
        if let Some(l) = self.lv_mut() {
            l.st.closed += 1;
            if !sold { l.st.unsold += 1; }
            // an UNSOLD position counts at its whole cost until its realized result is in
            l.st.est += est.unwrap_or(-(p.sol_in() as i64));
            // dip64 the wallet ledger: this position's placeholder until its wallet deltas are read (UNSOLD: its whole cost)
            let whole = -((p.sol_in() + p.fees() + p.tips()) as i64);
            l.st.pend.insert(p.w, if sold { est.unwrap_or(whole) } else { whole });
            if let Some(s) = l.ids.get_mut(&p.w) { s.close = Some(j); s.closed = Some(Instant::now()); }
        }
        self.mh1_pos_sync();
        self.mh1_budget_check();
    }

    // ---- tick / status / finish ----------------------------------------------------------------------------------------

    /// tick: the realized results, the budgets, the comparison records that are complete
    pub(super) fn mh1_live_tick(&mut self) {
        if !self.mh1_lv() { return; }
        self.mh1_ups(&|_| false);
        let mut got = false;
        if let Some(l) = self.lv_mut() {
            while let Ok((w, pnl)) = l.rz_rx.try_recv() {
                got = true;
                l.st.realized += pnl; l.st.realized_n += 1;
                // dip64: the position's wallet deltas are in: its placeholder goes
                l.st.pend.remove(&w);
                if pnl > 0 { l.st.wins += 1; }
                if let Some(s) = l.ids.get_mut(&w) { s.realized = Some(s.realized.unwrap_or(0) + pnl); }
            }
        }
        // dip64: the wallet deltas outside the positions' own sell loops (closes, background UNSOLD retries) of MH1's mints
        let mut extra: Vec<serde_json::Value> = Vec::new();
        if let Some(l) = self.lv_mut() {
            if !l.fill_mints.is_empty() {
                for (m, d, what) in mayhem_wallet_take(|m| l.fill_mints.contains(m)) {
                    l.st.w_extra += d; l.st.w_extra_n += 1;
                    extra.push(serde_json::json!({"ev": "presend_live_mh1_wallet", "kind": "mh1", "mint": b58(&m), "what": what, "delta": d, "extra_total": l.st.w_extra, "wallet_net": l.wallet_net(), "t": arbx::feeds::clock::now_ns()}));
                }
            }
        }
        for r in extra { self.rec(r); }
        self.mh1_pos_sync();
        let _ = got;
        self.mh1_budget_check();
        self.mh1_cmp(false);
    }

    /// the comparison records of the ended windows whose story is complete (`all`: the run's end)
    fn mh1_cmp(&mut self, all: bool) {
        let mut out: Vec<serde_json::Value> = Vec::new();
        if let Some(l) = self.lv_mut() {
            let mut keep = VecDeque::new();
            while let Some(id) = l.pend.pop_front() {
                let Some(s) = l.ids.get(&id) else { continue };
                let filled = s.fill.is_some();
                let old = |t: Option<Instant>, secs: u64| t.is_some_and(|t| t.elapsed() >= Duration::from_secs(secs));
                let ready = all || if filled { (s.realized.is_some() && s.paper.is_some()) || old(s.closed, 60) } else { s.paper.is_some() || old(s.ended, 30) };
                if !ready { keep.push_back(id); continue; }
                // only windows with something to compare: a cross (ours or the paper's) or a fill
                let pc = s.paper.as_ref().is_some_and(|r| r.end == "cross" || r.end == "cross_nofill");
                if !(filled || s.cross.is_some() || pc) { continue; }
                let paper = s.paper.as_ref().map(|r| serde_json::json!({"end": r.end, "arm_slot": r.arm_slot, "armed_slots": r.armed_slots, "x_slot": r.x_slot, "x_idx": r.x_idx, "x_agent": r.x_agent, "x_b": r.x_b,
                    "drop_real": r.drop_real, "buy1_idx": r.buy1_idx, "fmn_idx": r.fmn_idx, "q8_idx": r.q8_idx, "bot_idx": r.bot_idx, "bot": r.bot,
                    "rows": r.rows.iter().map(|x| serde_json::json!({"row": x.row, "fill": x.fill, "p_vs_limit": x.p_vs_limit, "exit": x.exit, "exit_slot": x.exit_slot, "exit_x": x.exit_x, "pnl": x.pnl, "pnl_c": x.pnl_c})).collect::<Vec<_>>()}));
                // the paper row our fill is nearest to: the first row at least as far behind the cross as we landed (the end of the slot else)
                let near = match (&s.fill, s.paper.as_ref()) {
                    (Some(f), Some(r)) => {
                        let pos = f["pos_after_cross"].as_i64();
                        let j = match pos { Some(p) if p >= 0 => m1::ROWS.iter().position(|row| *row >= 0 && *row as i64 >= p).unwrap_or(m1::NR - 1), _ => m1::NR - 1 };
                        let x = &r.rows[j];
                        Some(serde_json::json!({"row": x.row, "fill": x.fill, "exit": x.exit, "pnl": x.pnl, "pnl_c": x.pnl_c}))
                    }
                    _ => None,
                };
                out.push(serde_json::json!({"ev": "presend_live_mh1_cmp", "kind": "mh1", "w": id, "wkey": wkey(&s.mint, s.ag_slot, s.ag_idx), "mint": b58(&s.mint), "ag_slot": s.ag_slot, "ag_idx": s.ag_idx, "ag_buy": s.ag_buy, "armed": [s.lo, s.hi], "size": s.size, "k": s.k,
                    "t_arm": s.t_arm, "end": s.end, "tries": {"sent": s.sent, "results": s.results, "lands": s.lands},
                    "cross": s.cross.map(|c| serde_json::json!({"slot": c.0, "idx": c.1, "agent": c.2, "limit_p": c.3})), "shred": s.shred.map(|x| serde_json::json!({"slot": x.0, "sell": x.1, "b": x.2, "stopped": x.3})),
                    "fill": s.fill, "exit": s.exit, "close": s.close, "realized": s.realized, "realized_sol": s.realized.map(|x| x as f64 / 1e9), "paper": paper, "paper_near": near, "t": arbx::feeds::clock::now_ns()}));
                l.st.cmp += 1;
            }
            l.pend = keep;
        }
        for r in out { self.rec(r); }
    }

    /// the 60 s status line's part ("" without the interlock)
    pub(super) fn mh1_live_status(&self) -> String {
        let Some(d) = self.mh1.as_ref() else { return String::new() };
        let Some(l) = d.lv.as_ref() else { return String::new() };
        let (s, v) = (&l.st, &l.v);
        format!(" | MH1 LIVE {}{}: size {:.3} SOL k {} | plans {} armed {} (now {}/{}) not-armed {{{}}} ends {{{}}} crossed {} | tries sent {} dry {} not-sent {{{}}} results {:?} | fills {}/{} positions now {}/{} exits {{{}}} closed {} unsold {} | failed-try fees {:.6}/{:.6} SOL, fill fees {:.6}, tips {:.6} | realized {:+.6} SOL over {} ({} wins; estimate {:+.6}), loss cap {:.3}{} | shred stops {}/{} | budget trips {}{}",
            l.mode(d.mode).s().to_uppercase(), l.latch.map(|w| format!(" (held: {w})")).unwrap_or_default(), v.size as f64 / 1e9, v.k, s.plans, s.armed, l.wins.len(), v.max_windows, sorted(&s.skips), sorted(&s.ends), s.crossed,
            l.sh.sent.load(Ordering::Relaxed), l.sh.dry.load(Ordering::Relaxed), sorted(&l.sh.skips.lock().unwrap()), s.landed, s.fills, v.max_fills, l.sh.open_pos.load(Ordering::Relaxed), v.max_positions, sorted(&s.exits), s.closed, s.unsold,
            s.fee_failed as f64 / 1e9, v.fee_budget as f64 / 1e9, s.fee_fills as f64 / 1e9, s.tips as f64 / 1e9, s.realized as f64 / 1e9, s.realized_n, s.wins, s.est as f64 / 1e9, v.loss_cap as f64 / 1e9,
            if v.minutes > 0 { format!(", time limit {} min", v.minutes) } else { String::new() }, s.shred_stops, s.shreds, s.trips, if s.ctl_errors > 0 { format!(" (control errors {})", s.ctl_errors) } else { String::new() })
            // dip64: the wallet ledger (the loss cap's source) and the reserve guard, after everything dip63 printed
            + &format!(" | wallet ledger {:+.6} SOL (closes / late sells {:+.6}, awaiting {:+.6}) | reserve guard {:.2}: not-sent {} exits {}", l.wallet_net() as f64 / 1e9, s.w_extra as f64 / 1e9,
                s.pend.values().sum::<i64>() as f64 / 1e9, l.sh.reserve_bps.load(Ordering::Relaxed) as f64 / 1e4, l.sh.skips.lock().unwrap().get("mh1_reserve").copied().unwrap_or(0), s.reserve_exits)
    }

    /// run_end's MH1 live totals (None without the interlock)
    pub(super) fn mh1_live_finish(&mut self) -> Option<serde_json::Value> {
        if !self.mh1_lv() { return None; }
        self.mh1_live_tick();
        self.mh1_cmp(true);
        let d = self.mh1.as_ref()?;
        let l = d.lv.as_ref()?;
        let (s, v) = (&l.st, &l.v);
        Some(serde_json::json!({"kind": "mh1", "cfg": l.cfg.json(), "mode": l.mode(d.mode).s(), "held": l.latch, "values": v.json(), "plans": s.plans, "armed": s.armed, "not_armed": map_json(&s.skips), "ends": map_json(&s.ends),
            "crossed": s.crossed, "crossed_nofill": s.crossed_nofill, "tries": {"sent": l.sh.sent.load(Ordering::Relaxed), "dry": l.sh.dry.load(Ordering::Relaxed), "not_sent": map_json(&l.sh.skips.lock().unwrap()), "results": s.landed,
                "per_path_sent_ok_failed": s.per_path}, "fills": s.fills, "late_fills": s.late_fills, "exits": map_json(&s.exits), "closed": s.closed, "unsold": s.unsold,
            "fee_failed": s.fee_failed, "fee_fills": s.fee_fills, "tips": s.tips, "realized": s.realized, "realized_sol": s.realized as f64 / 1e9, "realized_n": s.realized_n, "wins": s.wins, "realized_est": s.est,
            "shreds": s.shreds, "shred_stops": s.shred_stops, "cmp_records": s.cmp, "budget_trips": s.trips, "ctl_changes": s.ctl_changes, "ctl_errors": s.ctl_errors,
            "wallet_net": l.wallet_net(), "wallet": {"positions": s.realized, "extra": s.w_extra, "extra_n": s.w_extra_n, "failed_tries": s.fee_failed, "awaiting": s.pend.values().sum::<i64>()},
            "reserve_min": l.sh.reserve_bps.load(Ordering::Relaxed) as f64 / 1e4, "reserve_exits": s.reserve_exits}))
    }

    /// the filter state's MH1 live part (only with the interlock)
    pub(super) fn mh1_fs(&self) -> Option<(M3, serde_json::Value)> {
        let d = self.mh1.as_ref()?;
        let l = d.lv.as_ref()?;
        Some((l.mode(d.mode), l.v.json()))
    }
}

/// the rule's band at a slot start: (the limit, inside the band)
fn band(p: m1::Params, v: u64) -> (f64, bool) { (p.limit, v as f64 >= p.v_lo && v as f64 <= p.v_hi) }
