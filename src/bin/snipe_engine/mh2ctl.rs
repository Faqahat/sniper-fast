// ===================================================================================================================
// dip64 MH2-R ("Mayhem reactive"; owner OK 5 Dec 2026 "Yes, build it"): the HOT KEYS, the HELD rule and the budgets' latch of the
// reactive Mayhem arm. The rule is src/mh2.rs (pure), the engine side src/bin/snipe_engine/mh2arm.rs; the spec and why:
// ~/sniper-studies/sniper-mh2plan-1205/FINDINGS.md D.ii; every key, default and range: ~/sniper-handoff/dip64/KEYS.md.
// EVERY SETTING IS A HOT KEY of the ledger control file (--presend-live-ledger-control, or --mh2-control in an --mh2-only run;
// re-read every ~10 s on its mtime). NO MH2 KEY IN THE FILE = dip63: nothing of MH2 runs (no record, no line, no state, no send).
// Absent key = its default (the study's frozen value). A bad value: the old value stays + presend_live_ledger_mode {ok: false,
// key, err, dip64: true} + "PRESEND LIVE LEDGER MODES dip64: "<key>" REFUSED". A change: one presend_live_ledger_mode {ok: true,
// dip64: {..new}, was: {dip64: {..old}}} + one line.
//   "mh2": "off" | "log" | "probe" | "live"       absent = off
//        log:   every trigger (an agent sell seen before execution whose predicted drop from the slot-start price is >= mh2_drop) ->
//               mh2_trigger (its facts, would_fire, why not) and, for a would-fire, mh2_paper (the outcome per landing row with the
//               exact Mayhem curve, our own impact and the recipe's real costs). Nothing is sent.
//        probe: as log, and every would-fire FIRES at mh2_probe_size (real buys: they can fill) with its own fee cap.
//        live:  as log, and every would-fire FIRES at the band's size.
//        A "probe" / "live" in the file at the run's FIRST read is HELD at log until the key reads something else (write "log", then
//        "probe" / "live"); the same after a budget sent it back. probe / live are refused in a run that does not send.
//   "mh2_send": NAME                the REACTIVE send profile (the profile file of "send_profiles": src/sendprof.rs) whose lanes, CU
//                                   limit, CU price, lane tips and deadline_slots the fires use: one separately signed copy per lane
//                                   (CU price + the copy's index: every copy a distinct transaction; the non-idempotent token-account
//                                   create in each is the double-fill guard). Absent: probe / live cannot fire (not sent: no_profile)
//   "mh2_copies": N                 the first N lanes of the profile whose tip is <= mh2_tip_max (1..8; absent 3)
//   "mh2_tip_max": SOL              a lane with a higher tip is never used (0..0.01; absent 0.0001 = 0.1 mSOL)
//   the rule: mh2_drop, mh2_b_max, mh2_limit, mh2_pool [v_lo, b1, b2, v_hi], mh2_size [s1, s2, s3], mh2_act_min, mh2_act_slots,
//             mh_reserve_min (shared with MH1), mh2_min_age, mh2_min_agn, mh2_exit_slots, mh2_tp, mh2_exit_shred
//   the caps: mh2_max_pos (12), mh2_fps (6 fires per second); one position per token always
//   the sell: mh2_sell_fee (lamports, the sell tx's whole fee; absent 50000), mh2_sell_tip (lamports: the sell lanes' tips lowered to
//             it on the first send, never under a lane's minimum; absent = the run's --sell-tip-lamports / the lanes' own)
//   budgets (each sends MH2 back to LOG by itself: mh2_budget + a ledger-mode record + a line + Telegram; open positions finish):
//             mh2_max_fills (300, the run's fills), mh2_loss_cap_day (0.5 SOL of WALLET DELTAS per UTC day), mh2_fee_cap_day (0.3 SOL of
//             failed-transaction fees per UTC day), mh2_probe_fee_cap (0.3 SOL, the probe mode's own), mh2_sell_fail_max (3 failed
//             sells on one position). To continue: raise that budget's key, write "mh2": "log", then "probe" / "live".
//   "mh2_preload": FILE             Mayhem books at the start (mh1_preload.py's format); read when MH2 first leaves off
//   "mh2_lane_probe": {...}         the LANE PROBE (FINDINGS D.iii.2; mh2arm.rs): guard-failing tries per lane x CU price. HELD when it
//                                   is in the file at the first read (remove it, then write it again)
// ===================================================================================================================
use super::pslive::ps55_mh1::{Kv, K_RESERVE};
use super::*;
use arbx::mh2;
use std::collections::VecDeque;

pub const K_MODE: &str = "mh2";
pub const K_SEND: &str = "mh2_send";
pub const K_COPIES: &str = "mh2_copies";
pub const K_TIPMAX: &str = "mh2_tip_max";
pub const K_DROP: &str = "mh2_drop";
pub const K_BMAX: &str = "mh2_b_max";
pub const K_LIMIT: &str = "mh2_limit";
pub const K_POOL: &str = "mh2_pool";
pub const K_SIZE: &str = "mh2_size";
pub const K_ACTMIN: &str = "mh2_act_min";
pub const K_ACTSLOTS: &str = "mh2_act_slots";
pub const K_AGE: &str = "mh2_min_age";
pub const K_AGN: &str = "mh2_min_agn";
pub const K_EXIT: &str = "mh2_exit_slots";
pub const K_TP: &str = "mh2_tp";
pub const K_XSHRED: &str = "mh2_exit_shred";
pub const K_MAXPOS: &str = "mh2_max_pos";
pub const K_FPS: &str = "mh2_fps";
pub const K_PSIZE: &str = "mh2_probe_size";
pub const K_SELLFEE: &str = "mh2_sell_fee";
pub const K_SELLTIP: &str = "mh2_sell_tip";
pub const K_FILLS: &str = "mh2_max_fills";
pub const K_LOSS: &str = "mh2_loss_cap_day";
pub const K_FEE: &str = "mh2_fee_cap_day";
pub const K_PFEE: &str = "mh2_probe_fee_cap";
pub const K_SFAIL: &str = "mh2_sell_fail_max";
pub const K_PRELOAD: &str = "mh2_preload";
pub const K_LANEPROBE: &str = "mh2_lane_probe";
/// every key the arm reads (K_RESERVE is the Mayhem arms' shared one: it alone does not turn MH2 on)
pub const KEYS: [&str; 28] = [K_MODE, K_SEND, K_COPIES, K_TIPMAX, K_DROP, K_BMAX, K_LIMIT, K_POOL, K_SIZE, K_ACTMIN, K_ACTSLOTS, K_AGE, K_AGN, K_EXIT, K_TP, K_XSHRED, K_MAXPOS, K_FPS, K_PSIZE,
    K_SELLFEE, K_SELLTIP, K_FILLS, K_LOSS, K_FEE, K_PFEE, K_SFAIL, K_PRELOAD, K_LANEPROBE];
pub const COPIES_DEF: u32 = 3;
pub const TIPMAX_DEF: u64 = 100_000;
pub const MAXPOS_DEF: u32 = 12;
pub const FPS_DEF: u32 = 6;
pub const PSIZE_DEF: u64 = 5_000_000;
pub const SELLFEE_DEF: u64 = 50_000;
/// a size above this is refused (SOL lamports): the rule was measured at 0.02 .. 0.10
pub const SIZE_MAX: u64 = 1_000_000_000;
const HIST: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Off, Log, Probe, Live }
impl Mode {
    pub fn s(self) -> &'static str { match self { Mode::Off => "off", Mode::Log => "log", Mode::Probe => "probe", Mode::Live => "live" } }
    pub fn parse(s: &str) -> Option<Mode> { match s { "off" => Some(Mode::Off), "log" => Some(Mode::Log), "probe" => Some(Mode::Probe), "live" => Some(Mode::Live), _ => None } }
    pub fn sends(self) -> bool { matches!(self, Mode::Probe | Mode::Live) }
}

/// the lane probe's request ("mh2_lane_probe"): `n` guard-failing tries per (lane, CU price) cell
#[derive(Clone, Debug, PartialEq)]
pub struct LaneProbe { pub n: u32, pub lanes: Vec<String>, pub cu_prices: Vec<u64>, pub cu_limit: u32, pub gap_ms: u64, pub fee_cap: u64 }
impl LaneProbe {
    pub fn json(&self) -> serde_json::Value { serde_json::json!({"n": self.n, "lanes": self.lanes, "cu_prices": self.cu_prices, "cu_limit": self.cu_limit, "gap_ms": self.gap_ms, "fee_cap": self.fee_cap as f64 / 1e9}) }
    /// the fees of the whole plan if every try lands (lamports): a failed try pays base + CU limit x CU price
    pub fn bill(&self) -> u64 { self.cu_prices.iter().map(|p| (5_000 + self.cu_limit as u64 * p / 1_000_000) * self.n as u64 * self.lanes.len() as u64).sum() }
}

/// every setting (the keys' values in force)
#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    pub p: mh2::Params, pub bud: mh2::Budgets,
    pub send: Option<String>, pub copies: u32, pub tip_max: u64,
    pub exit_shred: bool, pub max_pos: u32, pub fps: u32, pub probe_size: u64,
    pub sell_fee: u64, pub sell_tip: Option<u64>,
    pub preload: Option<String>, pub lane_probe: Option<LaneProbe>,
}
impl Keys {
    pub fn defaults(cap: u64) -> Keys {
        let mut p = mh2::Params::V1;
        for s in p.size.iter_mut() { *s = (*s).min(cap); }
        Keys { p, bud: mh2::Budgets::V1, send: None, copies: COPIES_DEF, tip_max: TIPMAX_DEF, exit_shred: true, max_pos: MAXPOS_DEF, fps: FPS_DEF, probe_size: PSIZE_DEF.min(cap), sell_fee: SELLFEE_DEF, sell_tip: None,
            preload: None, lane_probe: None }
    }
}
fn sol(l: u64) -> f64 { l as f64 / 1e9 }
fn onoff(b: bool) -> &'static str { if b { "on" } else { "off" } }

/// the control file's MH2 keys (pure)
#[derive(Debug, PartialEq)]
pub struct Ctl {
    pub mode: Kv<Mode>, pub send: Kv<String>, pub copies: Kv<u32>, pub tip_max: Kv<u64>, pub drop: Kv<f64>, pub b_max: Kv<u16>, pub limit: Kv<f64>, pub pool: Kv<[f64; 4]>, pub size: Kv<[u64; 3]>,
    pub act_min: Kv<u32>, pub act_slots: Kv<u64>, pub reserve: Kv<f64>, pub age: Kv<u64>, pub agn: Kv<u32>, pub exit: Kv<u64>, pub tp: Kv<f64>, pub xshred: Kv<bool>, pub max_pos: Kv<u32>, pub fps: Kv<u32>,
    pub psize: Kv<u64>, pub sell_fee: Kv<u64>, pub sell_tip: Kv<u64>, pub fills: Kv<u64>, pub loss: Kv<u64>, pub fee: Kv<u64>, pub pfee: Kv<u64>, pub sfail: Kv<u32>, pub preload: Kv<String>,
    pub lane_probe: Kv<LaneProbe>, pub errs: Vec<(&'static str, String)>, pub any: bool,
}

type O<'a> = &'a serde_json::Map<String, serde_json::Value>;
fn get<'a>(o: O<'a>, k: &str) -> Option<&'a serde_json::Value> { o.get(k).filter(|x| !x.is_null()) }
fn kv<T>(o: O, k: &'static str, errs: &mut Vec<(&'static str, String)>, want: &str, f: impl Fn(&serde_json::Value) -> Option<T>) -> Kv<T> {
    match get(o, k) { None => Kv::Absent, Some(x) => match f(x) { Some(v) => Kv::Val(v), None => { errs.push((k, format!("\"{k}\": {x} ({want})"))); Kv::Bad } } }
}
fn num_in(x: &serde_json::Value, lo: f64, hi: f64) -> Option<f64> { x.as_f64().filter(|f| f.is_finite() && *f >= lo && *f <= hi) }
fn sol_in(x: &serde_json::Value, lo: f64, hi: f64) -> Option<u64> { num_in(x, lo, hi).map(|f| (f * 1e9).round() as u64) }
fn int_in(x: &serde_json::Value, lo: u64, hi: u64) -> Option<u64> { x.as_u64().filter(|n| (lo..=hi).contains(n)) }
fn sw(x: &serde_json::Value) -> Option<bool> { match x { serde_json::Value::Bool(b) => Some(*b), serde_json::Value::String(s) if s == "on" => Some(true), serde_json::Value::String(s) if s == "off" => Some(false), _ => None } }
fn path_of(x: &serde_json::Value) -> Option<String> { x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from) }
/// "mh2_pool": [v_lo, b1, b2, v_hi] in SOL of virtual reserve after the sell, strictly rising, 0.01..100
fn pool_of(x: &serde_json::Value) -> Option<[f64; 4]> {
    let a = x.as_array().filter(|a| a.len() == 4)?;
    let v: Vec<f64> = a.iter().map(|e| num_in(e, 0.01, 100.0)).collect::<Option<_>>()?;
    (v[0] < v[1] && v[1] < v[2] && v[2] < v[3]).then(|| [v[0] * 1e9, v[1] * 1e9, v[2] * 1e9, v[3] * 1e9])
}
/// "mh2_size": [s1, s2, s3] SOL per band, each 0.001..1 and <= --max-sol
fn size_of(x: &serde_json::Value, cap: u64) -> Option<[u64; 3]> {
    let a = x.as_array().filter(|a| a.len() == 3)?;
    let v: Vec<u64> = a.iter().map(|e| sol_in(e, 0.001, 1.0).filter(|l| *l <= cap.min(SIZE_MAX))).collect::<Option<_>>()?;
    Some([v[0], v[1], v[2]])
}
/// "mh2_lane_probe": {"n": 300, "lanes": [...], "cu_prices": [...], "cu_limit": 90000, "gap_ms": 250, "fee_cap": 0.5}
fn lane_probe_of(x: &serde_json::Value) -> Option<LaneProbe> {
    let o = x.as_object()?;
    if o.keys().any(|k| !["n", "lanes", "cu_prices", "cu_limit", "gap_ms", "fee_cap"].contains(&k.as_str())) { return None; }
    let n = int_in(o.get("n")?, 1, 5_000)? as u32;
    let lanes: Vec<String> = o.get("lanes")?.as_array()?.iter().map(|e| e.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)).collect::<Option<_>>()?;
    let cu_prices: Vec<u64> = o.get("cu_prices")?.as_array()?.iter().map(|e| int_in(e, 0, 100_000_000)).collect::<Option<_>>()?;
    if lanes.is_empty() || lanes.len() > 16 || cu_prices.is_empty() || cu_prices.len() > 8 || lanes.iter().enumerate().any(|(i, l)| lanes[..i].contains(l)) || cu_prices.iter().enumerate().any(|(i, p)| cu_prices[..i].contains(p)) { return None; }
    let cu_limit = match o.get("cu_limit") { None => 90_000, Some(v) => int_in(v, 20_000, 400_000)? as u32 };
    let gap_ms = match o.get("gap_ms") { None => 250, Some(v) => int_in(v, 20, 60_000)? };
    let fee_cap = sol_in(o.get("fee_cap")?, 0.001, 5.0)?;
    Some(LaneProbe { n, lanes, cu_prices, cu_limit, gap_ms, fee_cap })
}

/// `cap`: --max-sol (lamports) when the run sends, else u64::MAX
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut e = Vec::new();
    let hi = SIZE_MAX.min(cap);
    let size_want = format!("[s1, s2, s3] SOL per band, each 0.001..{}{}", hi as f64 / 1e9, if hi < SIZE_MAX { " = --max-sol" } else { "" });
    let c = Ctl {
        mode: kv(o, K_MODE, &mut e, "off | log | probe | live", |x| x.as_str().and_then(Mode::parse)),
        send: kv(o, K_SEND, &mut e, "a reactive send profile's name: [a-z0-9_], 1..24 characters", |x| x.as_str().map(str::trim).filter(|s| arbx::sendprof::name_ok(s)).map(String::from)),
        copies: kv(o, K_COPIES, &mut e, "an integer 1..8", |x| int_in(x, 1, 8).map(|n| n as u32)),
        tip_max: kv(o, K_TIPMAX, &mut e, "SOL, 0..0.01", |x| sol_in(x, 0.0, 0.01)),
        drop: kv(o, K_DROP, &mut e, "a share, 0.05..0.95", |x| num_in(x, 0.05, 0.95)),
        b_max: kv(o, K_BMAX, &mut e, "an integer 1000..10000 (10000 = no cap)", |x| int_in(x, 1_000, 10_000).map(|n| n as u16)),
        limit: kv(o, K_LIMIT, &mut e, "a multiple of the slot-start price, 0.05..1.0", |x| num_in(x, 0.05, 1.0)),
        pool: kv(o, K_POOL, &mut e, "[v_lo, b1, b2, v_hi] SOL of virtual reserve after the sell, rising, 0.01..100", pool_of),
        size: kv(o, K_SIZE, &mut e, &size_want, |x| size_of(x, cap)),
        act_min: kv(o, K_ACTMIN, &mut e, "an integer 0..100", |x| int_in(x, 0, 100).map(|n| n as u32)),
        act_slots: kv(o, K_ACTSLOTS, &mut e, "slots, 1..60", |x| int_in(x, 1, 60)),
        reserve: kv(o, K_RESERVE, &mut e, "a share 0..0.95 (0 = off)", |x| num_in(x, 0.0, 0.95)),
        age: kv(o, K_AGE, &mut e, "slots, 0..100000", |x| int_in(x, 0, 100_000)),
        agn: kv(o, K_AGN, &mut e, "an integer 0..10000", |x| int_in(x, 0, 10_000).map(|n| n as u32)),
        exit: kv(o, K_EXIT, &mut e, "slots after the fill, 1..200", |x| int_in(x, 1, 200)),
        tp: kv(o, K_TP, &mut e, "a multiple of the entry price, 0.5..5", |x| num_in(x, 0.5, 5.0)),
        xshred: kv(o, K_XSHRED, &mut e, "on | off", sw),
        max_pos: kv(o, K_MAXPOS, &mut e, "an integer 1..64", |x| int_in(x, 1, 64).map(|n| n as u32)),
        fps: kv(o, K_FPS, &mut e, "fires per second, 1..50", |x| int_in(x, 1, 50).map(|n| n as u32)),
        psize: kv(o, K_PSIZE, &mut e, &format!("SOL, 0.001..{}", (50_000_000u64.min(cap)) as f64 / 1e9), |x| sol_in(x, 0.001, 0.05).filter(|l| *l <= cap)),
        sell_fee: kv(o, K_SELLFEE, &mut e, "lamports (the sell tx's whole fee), 5000..5000000", |x| int_in(x, 5_000, 5_000_000)),
        sell_tip: kv(o, K_SELLTIP, &mut e, "lamports, 1000..1000000", |x| int_in(x, 1_000, 1_000_000)),
        fills: kv(o, K_FILLS, &mut e, "an integer 1..1000000", |x| int_in(x, 1, 1_000_000)),
        loss: kv(o, K_LOSS, &mut e, "SOL, 0.001..50", |x| sol_in(x, 0.001, 50.0)),
        fee: kv(o, K_FEE, &mut e, "SOL, 0.001..50", |x| sol_in(x, 0.001, 50.0)),
        pfee: kv(o, K_PFEE, &mut e, "SOL, 0.001..50", |x| sol_in(x, 0.001, 50.0)),
        sfail: kv(o, K_SFAIL, &mut e, "an integer 1..20", |x| int_in(x, 1, 20).map(|n| n as u32)),
        preload: kv(o, K_PRELOAD, &mut e, "a file path", path_of),
        lane_probe: kv(o, K_LANEPROBE, &mut e, "{\"n\": 1..5000, \"lanes\": [1..16 distinct names], \"cu_prices\": [1..8 distinct micro-lamport prices], \"cu_limit\"?: 20000..400000, \"gap_ms\"?: 20..60000, \"fee_cap\": SOL 0.001..5}", lane_probe_of),
        errs: Vec::new(), any: KEYS.iter().any(|k| get(o, k).is_some()),
    };
    Ok(Ctl { errs: e, ..c })
}

/// one output of the state: a record for the dip log, a line for the terminal, and (a budget reached) the Telegram alert's (why, what)
#[derive(Debug, Clone)]
pub struct Out { pub rec: serde_json::Value, pub line: String, pub alert: Option<(&'static str, String)> }

/// the keys' state (the arm's; nothing happens while no MH2 key was ever in the control file)
pub struct State {
    /// the run sends: probe / live / the lane probe possible
    pub can_send: bool,
    /// --max-sol when the run sends (u64::MAX otherwise)
    pub cap: u64,
    pub mode: Mode,
    /// a probe / live at the run's first read, or after a budget was reached: held at log until the key reads something else
    pub held: bool,
    /// the lane probe was in the file at the first read: held until the key is removed
    pub lp_held: bool,
    first_done: bool,
    pub k: Keys,
    /// a key was in the control file (from then on the status line / run_end carry the arm)
    pub used: bool,
    pub latch: Option<&'static str>, pub trips: u64,
    pub ctl_changes: u64, pub ctl_errors: u64,
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub hist: VecDeque<String>,
}

impl State {
    pub fn new(can_send: bool, cap: u64, ctl: Option<String>) -> State {
        State { can_send, cap, mode: Mode::Off, held: false, lp_held: false, first_done: false, k: Keys::defaults(cap), used: false, latch: None, trips: 0, ctl_changes: 0, ctl_errors: 0,
            ctl: ctl.map(|p| (p, None, Instant::now())), hist: VecDeque::new() }
    }
    #[inline]
    pub fn on(&self) -> bool { self.mode != Mode::Off }
    /// the size override of a fire in this mode (probe: its own small size)
    pub fn size_over(&self) -> Option<u64> { (self.mode == Mode::Probe).then_some(self.k.probe_size) }

    /// every key's value in force (the change records' and the status' order)
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let k = &self.k;
        vec![(K_MODE, self.mode.s().into()), (K_SEND, k.send.clone().into()), (K_COPIES, k.copies.into()), (K_TIPMAX, sol(k.tip_max).into()), (K_DROP, k.p.drop.into()), (K_BMAX, k.p.b_max.into()),
            (K_LIMIT, k.p.limit.into()), (K_POOL, serde_json::json!([k.p.v_lo / 1e9, k.p.b1 / 1e9, k.p.b2 / 1e9, k.p.v_hi / 1e9])), (K_SIZE, serde_json::json!([sol(k.p.size[0]), sol(k.p.size[1]), sol(k.p.size[2])])),
            (K_ACTMIN, k.p.act_min.into()), (K_ACTSLOTS, k.p.act_slots.into()), (K_RESERVE, k.p.reserve_min.into()), (K_AGE, k.p.min_age.into()), (K_AGN, k.p.min_agn.into()), (K_EXIT, k.p.exit_slots.into()),
            (K_TP, k.p.tp.into()), (K_XSHRED, onoff(k.exit_shred).into()), (K_MAXPOS, k.max_pos.into()), (K_FPS, k.fps.into()), (K_PSIZE, sol(k.probe_size).into()), (K_SELLFEE, k.sell_fee.into()),
            (K_SELLTIP, k.sell_tip.into()), (K_FILLS, k.bud.max_fills.into()), (K_LOSS, sol(k.bud.loss_cap_day).into()), (K_FEE, sol(k.bud.fee_cap_day).into()), (K_PFEE, sol(k.bud.probe_fee_cap).into()),
            (K_SFAIL, k.bud.sell_fail_max.into()), (K_PRELOAD, k.preload.clone().into()), (K_LANEPROBE, k.lane_probe.as_ref().map(|l| l.json()).into())]
    }
    pub fn keys_json(&self) -> serde_json::Value { serde_json::Value::Object(self.state().into_iter().map(|(k, v)| (k.to_string(), v)).collect()) }

    /// the control file's MH2 keys (`got`: ctl_parse of the file; a missing file = "{}")
    pub fn apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) -> Vec<Out> {
        let mut out = Vec::new();
        let Ok(c) = got else { return out };
        let first = !self.first_done;
        self.first_done = true;
        // nothing of MH2 exists until one of its keys is in the file ("mh_reserve_min" alone is MH1's business)
        if !c.any && !self.used { return out; }
        let now = arbx::feeds::clock::now_ns();
        self.used = true;
        for (k, e) in &c.errs {
            self.ctl_errors += 1;
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip64": true, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip64: \"{k}\" REFUSED ({e}): the old value stays"), alert: None });
        }
        let was = self.state();
        let was_mode = self.mode;
        let mut want = match c.mode { Kv::Absent => Mode::Off, Kv::Val(m) => m, Kv::Bad => self.mode };
        // THE HOLD: a sending mode at the first read / after a budget stays at log until the key reads something else (an absent key or
        // a non-sending mode releases it; a bad value does not)
        match c.mode {
            Kv::Val(m) if m.sends() => { if first { self.held = true; } if self.held { want = Mode::Log; } }
            Kv::Bad => {}
            _ => self.held = false,
        }
        if first && matches!(c.mode, Kv::Val(m) if m.sends()) {
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_MODE, "err": "held", "kept": "log", "path": path, "dip64": true, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip64: \"{K_MODE}\": {} is HELD at log (present at the first read): write \"log\", then \"probe\" / \"live\"",
                    match c.mode { Kv::Val(m) => format!("\"{}\"", m.s()), _ => String::new() }), alert: None });
        }
        if want.sends() && !self.can_send {
            self.ctl_errors += 1;
            let e = "the run does not send (started without --live, or without the on-chain slot guard --buy-max-slot-delta): probe and live are refused";
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_MODE, "err": e, "kept": "log", "path": path, "dip64": true, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip64: \"{K_MODE}\": \"{}\" REFUSED ({e}): log", want.s()), alert: None });
            want = Mode::Log;
        }
        self.mode = want;
        // the lane probe: HELD when present at the first read (until the key is removed), refused in a run that does not send
        let mut lp = match &c.lane_probe { Kv::Absent => None, Kv::Val(l) => Some(l.clone()), Kv::Bad => self.k.lane_probe.clone() };
        match &c.lane_probe {
            Kv::Val(_) if first => {
                self.lp_held = true;
                out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_LANEPROBE, "err": "held", "path": path, "dip64": true, "t": now}),
                    line: format!("  PRESEND LIVE LEDGER MODES dip64: \"{K_LANEPROBE}\" is HELD (present at the first read): remove the key, then write it again"), alert: None });
            }
            Kv::Absent => self.lp_held = false,
            _ => {}
        }
        if self.lp_held { lp = None; }
        if lp.is_some() && !self.can_send {
            if self.k.lane_probe.is_some() || first || matches!(c.lane_probe, Kv::Val(_)) {
                self.ctl_errors += 1;
                out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_LANEPROBE, "err": "the run does not send", "path": path, "dip64": true, "t": now}),
                    line: format!("  PRESEND LIVE LEDGER MODES dip64: \"{K_LANEPROBE}\" REFUSED (the run does not send)"), alert: None });
            }
            lp = None;
        }
        let d = Keys::defaults(self.cap);
        fn pick<T: Clone>(v: &Kv<T>, def: T, old: T) -> T { match v { Kv::Absent => def, Kv::Val(x) => x.clone(), Kv::Bad => old } }
        fn opt<T: Clone>(v: &Kv<T>, old: Option<T>) -> Option<T> { match v { Kv::Absent => None, Kv::Val(x) => Some(x.clone()), Kv::Bad => old } }
        let k = self.k.clone();
        let pool = pick(&c.pool, [d.p.v_lo, d.p.b1, d.p.b2, d.p.v_hi], [k.p.v_lo, k.p.b1, k.p.b2, k.p.v_hi]);
        self.k = Keys {
            p: mh2::Params { drop: pick(&c.drop, d.p.drop, k.p.drop), b_max: pick(&c.b_max, d.p.b_max, k.p.b_max), limit: pick(&c.limit, d.p.limit, k.p.limit), v_lo: pool[0], b1: pool[1], b2: pool[2], v_hi: pool[3],
                size: pick(&c.size, d.p.size, k.p.size), act_min: pick(&c.act_min, d.p.act_min, k.p.act_min), act_slots: pick(&c.act_slots, d.p.act_slots, k.p.act_slots),
                reserve_min: pick(&c.reserve, d.p.reserve_min, k.p.reserve_min), min_age: pick(&c.age, d.p.min_age, k.p.min_age), min_agn: pick(&c.agn, d.p.min_agn, k.p.min_agn),
                exit_slots: pick(&c.exit, d.p.exit_slots, k.p.exit_slots), tp: pick(&c.tp, d.p.tp, k.p.tp), cost_fill: k.p.cost_fill, cost_nofill: k.p.cost_nofill, idle_slots: d.p.idle_slots },
            bud: mh2::Budgets { max_fills: pick(&c.fills, d.bud.max_fills, k.bud.max_fills), loss_cap_day: pick(&c.loss, d.bud.loss_cap_day, k.bud.loss_cap_day), fee_cap_day: pick(&c.fee, d.bud.fee_cap_day, k.bud.fee_cap_day),
                probe_fee_cap: pick(&c.pfee, d.bud.probe_fee_cap, k.bud.probe_fee_cap), sell_fail_max: pick(&c.sfail, d.bud.sell_fail_max, k.bud.sell_fail_max) },
            send: opt(&c.send, k.send.clone()), copies: pick(&c.copies, d.copies, k.copies), tip_max: pick(&c.tip_max, d.tip_max, k.tip_max), exit_shred: pick(&c.xshred, d.exit_shred, k.exit_shred),
            max_pos: pick(&c.max_pos, d.max_pos, k.max_pos), fps: pick(&c.fps, d.fps, k.fps), probe_size: pick(&c.psize, d.probe_size, k.probe_size), sell_fee: pick(&c.sell_fee, d.sell_fee, k.sell_fee),
            sell_tip: opt(&c.sell_tip, k.sell_tip), preload: opt(&c.preload, k.preload.clone()), lane_probe: lp,
        };
        let now_s = self.state();
        let ch: Vec<usize> = (0..now_s.len()).filter(|i| was[*i].1 != now_s[*i].1).collect();
        if !ch.is_empty() {
            self.ctl_changes += 1;
            let obj = |s: &[(&'static str, serde_json::Value)]| serde_json::Value::Object(ch.iter().map(|i| (s[*i].0.to_string(), s[*i].1.clone())).collect());
            let what = ch.iter().map(|i| format!("{} {} -> {}", was[*i].0, was[*i].1, now_s[*i].1)).collect::<Vec<_>>().join(", ");
            self.note_hist(&what);
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip64": obj(&now_s), "was": {"dip64": obj(&was)}, "path": path, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip64: {what} ({path}){}", match (was_mode, self.mode) {
                    (a, b) if a == b => String::new(),
                    (_, Mode::Live) => format!(" | MH2 LIVE: every would-fire is SENT ({} copies through profile {}) at {:.3} / {:.3} / {:.3} SOL by pool band; exit: the agent's next buy at >= {}x entry, else {} slots, the reserve guard {:.2}",
                        self.k.copies, self.k.send.as_deref().unwrap_or("NONE: nothing can fire until mh2_send names a reactive profile"), sol(self.k.p.size[0]), sol(self.k.p.size[1]), sol(self.k.p.size[2]), self.k.p.tp, self.k.p.exit_slots, self.k.p.reserve_min),
                    (_, Mode::Probe) => format!(" | MH2 PROBE: every would-fire is SENT at {:.4} SOL (real buys: they can fill) through profile {}; probe fee cap {:.4} SOL",
                        sol(self.k.probe_size), self.k.send.as_deref().unwrap_or("NONE: nothing can fire until mh2_send names a reactive profile"), sol(self.k.bud.probe_fee_cap)),
                    (_, Mode::Log) => " | MH2 LOG: triggers and paper recorded; nothing sent".to_string(),
                    (_, Mode::Off) => " | MH2 OFF: nothing of MH2 runs (an open MH2 position finishes its exit)".to_string(),
                }), alert: None });
        }
        // back into a sending mode by the owner's hand: the last trip is history (a budget still exhausted trips again at once: the arm checks)
        if self.mode.sends() && !was_mode.sends() { self.latch = None; }
        out
    }

    fn note_hist(&mut self, what: &str) {
        let s = arbx::feeds::clock::now_ns() / 1_000_000_000;
        self.hist.push_back(format!("{:02}:{:02}:{:02}Z {what}", (s / 3600) % 24, (s / 60) % 60, s % 60));
        while self.hist.len() > HIST { self.hist.pop_front(); }
    }

    /// A BUDGET WAS REACHED (`why`, `what`; the arm's check): MH2 goes back to LOG by itself and is held there
    pub fn trip(&mut self, why: &'static str, what: String, facts: serde_json::Value) -> Vec<Out> {
        if !self.mode.sends() { return Vec::new(); }
        let from = self.mode;
        self.latch = Some(why); self.trips += 1; self.held = true; self.mode = Mode::Log; self.ctl_changes += 1;
        self.note_hist(&format!("mh2 \"{}\" -> \"log\" (budget {why})", from.s()));
        let now = arbx::feeds::clock::now_ns();
        vec![
            Out { rec: serde_json::json!({"ev": "mh2_budget", "kind": "mh2", "budget": why, "what": what, "mode": from.s(), "facts": facts,
                    "limits": {K_FILLS: self.k.bud.max_fills, K_LOSS: sol(self.k.bud.loss_cap_day), K_FEE: sol(self.k.bud.fee_cap_day), K_PFEE: sol(self.k.bud.probe_fee_cap), K_SFAIL: self.k.bud.sell_fail_max}, "t": now}),
                  line: format!("  MH2 BUDGET REACHED ({why}: {what}): MH2 goes back to LOG by itself; open MH2 positions finish their exit. To continue: raise that budget's key, write \"{K_MODE}\": \"log\", then \"{}\"", from.s()),
                  alert: Some((why, what)) },
            Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip64": {K_MODE: "log"}, "was": {"dip64": {K_MODE: from.s()}}, "budget": why, "path": serde_json::Value::Null, "t": now}),
                  line: format!("  PRESEND LIVE LEDGER MODES dip64: {K_MODE} \"{}\" -> \"log\" (budget {why})", from.s()), alert: None },
        ]
    }

    /// the control file is due for a look (no side effect: the event loop asks every pass)
    #[inline]
    pub fn due(&self) -> bool { self.ctl.as_ref().is_some_and(|c| c.2.elapsed() >= Duration::from_secs(10)) }
    /// the control file (every ~10 s on its mtime; `force`: now)
    pub fn check(&mut self, force: bool) -> Vec<Out> {
        let Some((path, mt0, at)) = self.ctl.clone() else { return Vec::new() };
        if !force && at.elapsed() < Duration::from_secs(10) { return Vec::new(); }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return Vec::new(); }
        if let Some(c) = self.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, self.cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", self.cap), Err(e) => Err(e.to_string()) };
        self.apply(got, &path)
    }
}
