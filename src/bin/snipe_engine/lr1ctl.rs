// ===================================================================================================================
// dip62s LR1 ("launch reaction"; owner OK 4 Dec 2026, "build it production (live ready) with hot switches for everything"): a REACTIVE
// buy inside a token's CREATE slot right after an executed sniper buy, selected by the study's frozen model (or the L1 rule), sold 1
// slot after landing. Study ~/sniper-studies/sniper-reactbest-1204; the pure parts (trigger, the 35 inputs, the model's evaluator, the
// rule, the paper) are src/lr1.rs; the parity with the study: ~/sniper-handoff/dip62s/BUILD.md.
// EVERY SETTING IS A HOT KEY of the ledger control file (--presend-live-ledger-control; re-read every ~10 s on its mtime). NO KEY IN THE
// FILE = dip62r: nothing of LR1 runs (no record, no line, no state). Absent key = its default (the study's frozen value). A bad value:
// the old value stays + presend_live_ledger_mode {ok: false, key, err, dip62s: true} + "PRESEND LIVE LEDGER MODES dip62s: "<key>"
// REFUSED". A change: one presend_live_ledger_mode {ok: true, dip62s: {..new}, was: {dip62s: {..old}}} + one line.
//   "lr1": "off" | "log" | "probe" | "live"     absent = off.
//        log:   every trigger -> lr1_trigger + lr1_decision (prediction, the selector's verdict, would_fire, why_not: the live checks
//               evaluated on the real state, nothing sent), the token's first pass -> lr1_paper (the study's landing mix and costs)
//        probe: as log, and every would-fire sends the buy through the regular live buy path built exactly as a live buy at lr1_size
//               but with min_out = u64::MAX (can never fill: pump fails it on chain; only its fee is paid) -> lr1_probe (landed slot,
//               index, position after the trigger, ms after the trigger, leader / client, route)
//        live:  as log, and every would-fire sends the real buy through the regular live buy path (dipmode fire_exec: the
//               --dip-regular live / dip62r "regular" code) at lr1_size, min_out = tokens on the post-trigger curve / lr1_guard; exit
//               lr1_exit slots after the landing through the same sell loop (time exit -> trigger_exit -> sell_until_zero)
//        A "probe" / "live" in the file at the run's FIRST read is HELD at log until the key reads something else (write "log", then
//        "probe" / "live"); the same after a budget sent it back. probe / live are refused in a run that does not send (no --live).
//   "lr1_size": SOL                 (0, 1] and <= --max-sol; absent 0.2 (the probe's and the paper's size too)
//   "lr1_selector": "model" | "rule"     absent model (RB-lchnoi, fire when float32(prediction) > float32(lr1_tau / 1000))
//   "lr1_tau": mSOL                 -1000..1000; absent 1.0 (the study's tau1)
//   "lr1_rule_min_buy": SOL         the L1 rule's trigger buy >= this; 0.5..100; absent 2.0
//   "lr1_rule_ntr": [lo, hi]        the trigger is the lo..hi-th trade of the token; 1 <= lo <= hi <= 10000; absent [5, 12]
//   "lr1_rule_no_sell": "on" | "off"     no sell before it in 25 slots; absent on
//   "lr1_rule_curve_max": SOL       virtual SOL reserve after the trigger <= this; 30..1000; absent 45
//   "lr1_guard": x                  1.0..2.0; absent 1.05 (live min_out; the paper's fill test)
//   "lr1_exit": N | "hold N"        the sell lands N slots after the landing slot (1..40); absent 1 (the study's t1)
//   "lr1_near": "on" | "off"        on: only when the slot's leader is a near leader (the regular path's far_leader rule); absent on
//   "lr1_model": FILE               absent /root/dip/lr1_model.json; re-read when its mtime changes; a bad file: the old model stays
//   "lr1_freq": FILE                absent /root/dip/lr1_freq.json (lr1_freq_build.py: the prior day's >= 300-trade wallets); as the model
//   "lr1_max_fills": N              lifetime budget, live LR1 fills (landed buys); 1..100000; absent 30
//   "lr1_loss_cap": SOL             lifetime budget, realized loss of the live LR1 positions; 0.001..10; absent 0.15
//   "lr1_fee_cap": SOL              lifetime budget, fees of failed live LR1 buys; 0.001..10; absent 0.10
//   "lr1_probe_fee_cap": SOL        lifetime budget, fees of the probes; 0.001..10; absent = lr1_fee_cap's value
//   "lr1_cu_price": micro-lamports  the LR1 buys' (and probes') CU price; 0..100000000; absent = the regular path's --cu-price-micro
//   dip71 (owner 8 Dec ~7 PM PKT; ~/sniper-studies/sniper-validate-mom-1208/FINDINGS.md 9): THE MID FAMILY, to MEASURE a reactive buy's
//   landing behind a MID-LIFE trigger (MOM / LF-B); no model, no paper. Absent = "create" = dip62s byte for byte.
//   "lr1_family": "create" | "mid"  mid: a trigger = an executed BUY >= lr1_mid_min_buy at token age >= 3 slots by neither the creator nor the
//                                   create signer, the curve after it < 80 vSOL, at most one per token per 70 slots, sampled at lr1_mid_rate
//                                   under lr1_mid_max_per_hour (src/lr1.rs Book::trade_mid); its selector = the rule "mid" (passes); the
//                                   live checks / the send (probe: min_out u64::MAX at the usual CU price) / lr1_probe are dip62s's; the
//                                   records add family + the trigger's buy and its slot's buys so far
//   "lr1_mid_min_buy": SOL 0.1..100 (1.0)   "lr1_mid_rate": 0..1 (0.3)   "lr1_mid_max_per_hour": 1..100000 (60)
//   dip72 (owner 9 Dec ~8 PM PKT: the Phase-2 landing probe on the strategy's (LWR3's) triggers; ~/sniper-studies/sniper-dip72-probe):
//   "lr1_mid_wallets": FILE         a mid trigger also needs its BUYER in this wallet table ({"lr1_mid_wallets": 1, "wallets": {"<b58>":
//                                   score}, "meta"}; lr1_mid_wallets.py builds it from the previous days' tapes); read on a loader thread,
//                                   re-read on its path / mtime (a stat every ~10 s); a bad file keeps the old one (lr1_mid_wallets {ok:
//                                   false} + "LR1 MID WALLET TABLE NOT loaded"); the key set and no table loaded = no mid trigger (fail
//                                   closed, counted "no table"). Absent: no wallet filter (dip71)
//   "lr1_mid_min_score": x          -1e6..1e6: the buyer's table score >= x (absent: every listed wallet)
//   "lr1_mid_max_vsol": SOL         10..100: the curve after the trigger < this (absent 80 = dip71)
//   "lr1_mid_gap_slots": N          1..100000: one trigger per token per N slots, counted between triggers that passed the table (absent 70)
//   The lr1_trigger / lr1_probe records add the buyer's "w_score" (mid object) with a table in force; an lr1_probe of a buy sent with a send
//   profile / A/B cell ("send_lr1" / "send_lr1_ab") or with a table in force adds "recipe" (the profile actually used, "base" = the arm's
//   own path), "recipe_cell", "cu_limit", "cu_price" and "copies" (one per signed tx: lanes, signature, tip(s), CU price / limit, landed
//   {slot, idx} or null, err). Every dip72 key absent = dip71 byte for byte.
//   A budget reached -> LR1 goes back to LOG by itself (lr1_budget + a ledger-mode record with "budget" + a line + Telegram); an
//   open LR1 position finishes its exit. To continue: raise that budget's key, write "lr1": "log", then "probe" / "live".
// SAFETY: one LR1 buy per token; one position per token across every arm (an LR1 position is in the regular book `open`: the pre-send
//   arms' reactive_open / pause rule sees it; LR1 checks open, blocks_reactive and reg_blocks_more like the regular hot buy); the
//   blocklist's arm rule (trigger buyer, listed holder, listed launcher); --max-inflight; the kill switch and the profit lock (balance).
//   LR1 fills never count toward --max-buys (LR1_LANDED is taken off ACCT.landed_buys for its check).
// ===================================================================================================================
use super::pslive::ps55_mh1::Kv;
use super::*;
use arbx::lr1;
use std::collections::{BTreeMap, VecDeque};

pub const K_MODE: &str = "lr1";
pub const K_SIZE: &str = "lr1_size";
pub const K_SEL: &str = "lr1_selector";
pub const K_TAU: &str = "lr1_tau";
pub const K_RMIN: &str = "lr1_rule_min_buy";
pub const K_RNTR: &str = "lr1_rule_ntr";
pub const K_RNOSELL: &str = "lr1_rule_no_sell";
pub const K_RCURVE: &str = "lr1_rule_curve_max";
pub const K_GUARD: &str = "lr1_guard";
pub const K_EXIT: &str = "lr1_exit";
pub const K_NEAR: &str = "lr1_near";
pub const K_MODEL: &str = "lr1_model";
pub const K_FREQ: &str = "lr1_freq";
pub const K_FILLS: &str = "lr1_max_fills";
pub const K_LOSS: &str = "lr1_loss_cap";
pub const K_FEE: &str = "lr1_fee_cap";
pub const K_PFEE: &str = "lr1_probe_fee_cap";
pub const K_CU: &str = "lr1_cu_price";
/// dip71: the trigger family and the mid family's settings
pub const K_FAM: &str = "lr1_family";
pub const K_MMIN: &str = "lr1_mid_min_buy";
pub const K_MRATE: &str = "lr1_mid_rate";
pub const K_MCAP: &str = "lr1_mid_max_per_hour";
/// dip72: the mid family's wallet table, its min score, the vSOL ceiling, the gap
pub const K_MWAL: &str = "lr1_mid_wallets";
pub const K_MSCORE: &str = "lr1_mid_min_score";
pub const K_MVSOL: &str = "lr1_mid_max_vsol";
pub const K_MGAP: &str = "lr1_mid_gap_slots";
pub const KEYS: [&str; 26] = [K_MODE, K_SIZE, K_SEL, K_TAU, K_RMIN, K_RNTR, K_RNOSELL, K_RCURVE, K_GUARD, K_EXIT, K_NEAR, K_MODEL, K_FREQ, K_FILLS, K_LOSS, K_FEE, K_PFEE, K_CU,
    K_FAM, K_MMIN, K_MRATE, K_MCAP, K_MWAL, K_MSCORE, K_MVSOL, K_MGAP];
/// dip76: the PAIRED probe test (owner OK 11 Dec 2026): "off" | "v1" | "aa". Its own key, outside KEYS (dip62s's 26): absent / "off" =
/// dip75 byte for byte; shown in the run_end only when on
pub const K_PAIR: &str = "lr1_pair";
/// dip72: the keys shown in the run_end only when one left its default
const K72: [&str; 4] = [K_MWAL, K_MSCORE, K_MVSOL, K_MGAP];
pub const SIZE_DEF: u64 = 200_000_000;
pub const SIZE_MAX: u64 = 1_000_000_000;
pub const TAU_DEF: f64 = 1.0;
pub const GUARD_DEF: f64 = 1.05;
pub const EXIT_DEF: u64 = 1;
pub const FILLS_DEF: u64 = 30;
pub const LOSS_DEF: u64 = 150_000_000;
pub const FEE_DEF: u64 = 100_000_000;
pub const MODEL_DEF: &str = "/root/dip/lr1_model.json";
pub const FREQ_DEF: &str = "/root/dip/lr1_freq.json";
/// the change history kept for the status / run_end
const HIST: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Off, Log, Probe, Live }
impl Mode {
    pub fn s(self) -> &'static str { match self { Mode::Off => "off", Mode::Log => "log", Mode::Probe => "probe", Mode::Live => "live" } }
    pub fn parse(s: &str) -> Option<Mode> { match s { "off" => Some(Mode::Off), "log" => Some(Mode::Log), "probe" => Some(Mode::Probe), "live" => Some(Mode::Live), _ => None } }
    pub fn sends(self) -> bool { matches!(self, Mode::Probe | Mode::Live) }
}
/// dip76: the paired probe test. V1: every LR1 probe (lr1 "probe") gets a TWIN sent at the same moment through the same lanes on its own
/// durable nonce, built as a v1 transaction (SIMD-0385: the same instructions and accounts, the CU limit / price / loaded-data limit in the
/// header instead of ComputeBudget instructions); Aa: the twin is a second v0 probe (the A/A control: the pair's own noise and the
/// first-write order's bias). Both can never fill (min_out u64::MAX); both are journaled as lr1_probe with recipe "base" / "v1" / "aa" and
/// one pair id
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pair { Off, V1, Aa }
impl Pair {
    pub fn s(self) -> &'static str { match self { Pair::Off => "off", Pair::V1 => "v1", Pair::Aa => "aa" } }
    pub fn parse(s: &str) -> Option<Pair> { match s { "off" => Some(Pair::Off), "v1" => Some(Pair::V1), "aa" => Some(Pair::Aa), _ => None } }
    /// the twin's recipe name in its records
    pub fn recipe(self) -> &'static str { match self { Pair::Off => "base", Pair::V1 => "v1", Pair::Aa => "aa" } }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sel { Model, Rule }
impl Sel {
    pub fn s(self) -> &'static str { match self { Sel::Model => "model", Sel::Rule => "rule" } }
    pub fn parse(s: &str) -> Option<Sel> { match s { "model" => Some(Sel::Model), "rule" => Some(Sel::Rule), _ => None } }
}

/// every setting (the keys' values in force)
#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    pub size: u64, pub sel: Sel, pub tau: f64, pub rule: lr1::Rule, pub guard: f64, pub exit: u64, pub near: bool, pub model: String, pub freq: String,
    pub max_fills: u64, pub loss_cap: u64, pub fee_cap: u64, pub probe_fee_cap: Option<u64>, pub cu: Option<u64>,
    /// dip71: the trigger family, the mid family's settings
    pub fam: lr1::Family, pub mid: lr1::MidCfg,
    /// dip72: the mid family's wallet filter / vSOL ceiling / gap, the wallet table's path
    pub mx: lr1::MidExt, pub mwal: Option<String>,
    /// dip76: the paired probe test (Off = dip75)
    pub pair: Pair,
}
impl Keys {
    pub fn defaults(cap: u64) -> Keys {
        Keys { size: SIZE_DEF.min(cap), sel: Sel::Model, tau: TAU_DEF, rule: lr1::Rule::L1, guard: GUARD_DEF, exit: EXIT_DEF, near: true, model: MODEL_DEF.into(), freq: FREQ_DEF.into(),
            max_fills: FILLS_DEF, loss_cap: LOSS_DEF, fee_cap: FEE_DEF, probe_fee_cap: None, cu: None, fam: lr1::Family::Create, mid: lr1::MidCfg::default(),
            mx: lr1::MidExt::default(), mwal: None, pair: Pair::Off }
    }
    /// the probes' fee budget in force
    pub fn probe_cap(&self) -> u64 { self.probe_fee_cap.unwrap_or(self.fee_cap) }
    /// dip72: a dip72 key left its default (then the run_end / status carry them)
    pub fn x72(&self) -> bool { self.mx != lr1::MidExt::default() || self.mwal.is_some() }
}
fn sol(l: u64) -> f64 { l as f64 / 1e9 }
fn onoff(b: bool) -> &'static str { if b { "on" } else { "off" } }

/// the control file's LR1 keys (pure). Err: not a JSON object (nothing changes)
#[derive(Debug, PartialEq)]
pub struct Ctl {
    pub mode: Kv<Mode>, pub size: Kv<u64>, pub sel: Kv<Sel>, pub tau: Kv<f64>, pub rmin: Kv<f64>, pub rntr: Kv<(u32, u32)>, pub rnosell: Kv<bool>, pub rcurve: Kv<f64>,
    pub guard: Kv<f64>, pub exit: Kv<u64>, pub near: Kv<bool>, pub model: Kv<String>, pub freq: Kv<String>, pub fills: Kv<u64>, pub loss: Kv<u64>, pub fee: Kv<u64>,
    pub pfee: Kv<u64>, pub cu: Kv<u64>, pub fam: Kv<lr1::Family>, pub mmin: Kv<u64>, pub mrate: Kv<f64>, pub mcap: Kv<u32>,
    /// dip72
    pub mwal: Kv<String>, pub mscore: Kv<f64>, pub mvsol: Kv<u64>, pub mgap: Kv<u64>,
    /// dip76
    pub pair: Kv<Pair>,
    pub errs: Vec<(&'static str, String)>, pub any: bool,
}

type O<'a> = &'a serde_json::Map<String, serde_json::Value>;
fn get<'a>(o: O<'a>, k: &str) -> Option<&'a serde_json::Value> { o.get(k).filter(|x| !x.is_null()) }
fn kv<T>(o: O, k: &'static str, errs: &mut Vec<(&'static str, String)>, want: &str, f: impl Fn(&serde_json::Value) -> Option<T>) -> Kv<T> {
    match get(o, k) { None => Kv::Absent, Some(x) => match f(x) { Some(v) => Kv::Val(v), None => { errs.push((k, format!("\"{k}\": {x} ({want})"))); Kv::Bad } } }
}
fn num_in(x: &serde_json::Value, lo: f64, hi: f64) -> Option<f64> { x.as_f64().filter(|f| f.is_finite() && *f >= lo && *f <= hi) }
fn sol_in(x: &serde_json::Value, lo: f64, hi: f64) -> Option<u64> { num_in(x, lo, hi).map(|f| (f * 1e9).round() as u64) }
fn sw(x: &serde_json::Value) -> Option<bool> { match x { serde_json::Value::Bool(b) => Some(*b), serde_json::Value::String(s) if s == "on" => Some(true), serde_json::Value::String(s) if s == "off" => Some(false), _ => None } }
/// "lr1_exit": N | "N" | "hold N" (1..40)
fn exit_of(x: &serde_json::Value) -> Option<u64> {
    let n = match x { serde_json::Value::Number(_) => x.as_u64(), serde_json::Value::String(s) => s.trim().strip_prefix("hold").unwrap_or(s.trim()).trim().parse::<u64>().ok(), _ => None };
    n.filter(|n| (1..=40).contains(n))
}
/// "lr1_rule_ntr": [lo, hi] | "lo-hi" (1 <= lo <= hi <= 10000)
fn ntr_of(x: &serde_json::Value) -> Option<(u32, u32)> {
    let (a, b) = match x {
        serde_json::Value::Array(v) if v.len() == 2 => (v[0].as_u64()?, v[1].as_u64()?),
        serde_json::Value::String(s) => { let (a, b) = s.split_once('-')?; (a.trim().parse().ok()?, b.trim().parse().ok()?) }
        _ => return None,
    };
    (a >= 1 && a <= b && b <= 10_000).then_some((a as u32, b as u32))
}

/// `cap`: --max-sol (lamports) when the run sends, else u64::MAX
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut e = Vec::new();
    let hi = SIZE_MAX.min(cap);
    let size_want = format!("SOL, above 0 and <= {}{}", hi as f64 / 1e9, if hi < SIZE_MAX { " = --max-sol" } else { "" });
    let c = Ctl {
        mode: kv(o, K_MODE, &mut e, "off | log | probe | live", |x| x.as_str().and_then(Mode::parse)),
        size: kv(o, K_SIZE, &mut e, &size_want, |x| x.as_f64().filter(|f| f.is_finite() && *f > 0.0).map(|f| (f * 1e9).round()).filter(|l| *l >= 1.0 && *l <= hi as f64).map(|l| l as u64)),
        sel: kv(o, K_SEL, &mut e, "model | rule", |x| x.as_str().and_then(Sel::parse)),
        tau: kv(o, K_TAU, &mut e, "mSOL, -1000..1000", |x| num_in(x, -1000.0, 1000.0)),
        rmin: kv(o, K_RMIN, &mut e, "SOL, 0.5..100", |x| num_in(x, 0.5, 100.0)),
        rntr: kv(o, K_RNTR, &mut e, "[lo, hi], 1 <= lo <= hi <= 10000", ntr_of),
        rnosell: kv(o, K_RNOSELL, &mut e, "on | off", sw),
        rcurve: kv(o, K_RCURVE, &mut e, "SOL of virtual reserve, 30..1000", |x| num_in(x, 30.0, 1000.0)),
        guard: kv(o, K_GUARD, &mut e, "a multiple, 1.0..2.0", |x| num_in(x, 1.0, 2.0)),
        exit: kv(o, K_EXIT, &mut e, "slots after the landing: N or \"hold N\", 1..40", exit_of),
        near: kv(o, K_NEAR, &mut e, "on | off", sw),
        model: kv(o, K_MODEL, &mut e, "a file path", |x| x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)),
        freq: kv(o, K_FREQ, &mut e, "a file path", |x| x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)),
        fills: kv(o, K_FILLS, &mut e, "an integer 1..100000", |x| x.as_u64().filter(|n| (1..=100_000).contains(n))),
        loss: kv(o, K_LOSS, &mut e, "SOL, 0.001..10", |x| sol_in(x, 0.001, 10.0)),
        fee: kv(o, K_FEE, &mut e, "SOL, 0.001..10", |x| sol_in(x, 0.001, 10.0)),
        pfee: kv(o, K_PFEE, &mut e, "SOL, 0.001..10", |x| sol_in(x, 0.001, 10.0)),
        cu: kv(o, K_CU, &mut e, "micro-lamports per CU, an integer 0..100000000", |x| x.as_u64().filter(|n| *n <= 100_000_000)),
        fam: kv(o, K_FAM, &mut e, "create | mid", |x| x.as_str().and_then(lr1::Family::parse)),
        mmin: kv(o, K_MMIN, &mut e, "SOL, 0.1..100", |x| sol_in(x, 0.1, 100.0)),
        mrate: kv(o, K_MRATE, &mut e, "a share 0..1", |x| num_in(x, 0.0, 1.0)),
        mcap: kv(o, K_MCAP, &mut e, "an integer 1..100000", |x| x.as_u64().filter(|n| (1..=100_000).contains(n)).map(|n| n as u32)),
        mwal: kv(o, K_MWAL, &mut e, "a file path", |x| x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)),
        mscore: kv(o, K_MSCORE, &mut e, "a score, -1000000..1000000", |x| num_in(x, -1e6, 1e6)),
        mvsol: kv(o, K_MVSOL, &mut e, "SOL of virtual reserve, 10..100", |x| sol_in(x, 10.0, 100.0)),
        mgap: kv(o, K_MGAP, &mut e, "slots, an integer 1..100000", |x| x.as_u64().filter(|n| (1..=100_000).contains(n))),
        pair: kv(o, K_PAIR, &mut e, "off | v1 | aa", |x| x.as_str().and_then(Pair::parse)),
        errs: Vec::new(), any: KEYS.iter().any(|k| get(o, k).is_some()) || get(o, K_PAIR).is_some(),
    };
    Ok(Ctl { errs: e, ..c })
}

/// one output of the state: a record for the dip log, a line for the terminal, and (a budget reached) the Telegram alert's (why, what)
#[derive(Debug, Clone)]
pub struct Out { pub rec: serde_json::Value, pub line: String, pub alert: Option<(&'static str, String)> }

/// the arm's state (dipmode's; nothing happens while no key was ever in the control file)
pub struct Lr1 {
    /// the run sends (--live with the FAST path): probe / live possible
    pub can_send: bool,
    /// --max-sol when the run sends (u64::MAX otherwise)
    pub cap: u64,
    pub mode: Mode,
    /// a probe / live at the run's first read, or after a budget was reached: held at log until the key reads something else
    pub held: bool,
    first_done: bool,
    pub k: Keys,
    /// a key was in the control file (from then on the status line / run_end carry the arm)
    pub used: bool,
    /// budgets: live fills, failed live-buy fees, probe fees (lamports), realized P&L (lamports) and its count; the budget that sent it back
    pub fills: u64, pub fee_failed: u64, pub fee_probe: u64, pub realized: i64, pub rz_n: u64, pub latch: Option<&'static str>, pub trips: u64,
    /// counters: triggers, selector passes, would-fires; live buys sent / failed / not landed; probes sent / landed / not landed
    pub n_trig: u64, pub n_pass: u64, pub n_would: u64, pub sent: u64, pub failed: u64, pub not_landed: u64,
    pub p_sent: u64, pub p_landed: u64, pub p_not_landed: u64, pub p_impossible: u64,
    /// the probes' landing positions after the trigger (same slot) and how many landed in a later slot
    pub p_pos: Vec<i64>, pub p_next: u64,
    /// why a would-be fire did not fire / a pass was not a would-fire
    pub skips: BTreeMap<&'static str, u64>,
    pub ctl_changes: u64, pub ctl_errors: u64,
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    /// the files (model, frequent wallets): loaded, the path + mtime read, the last error
    pub model: Option<lr1::Model>, model_at: Option<(String, Option<std::time::SystemTime>)>, pub model_err: Option<String>,
    pub freq: Option<lr1::Freq>, freq_at: Option<(String, Option<std::time::SystemTime>)>, pub freq_err: Option<String>,
    /// the create-slot book, the paper, ids
    pub book: lr1::Book, pub paper: lr1::Paper, next_id: u64,
    /// the study's engine-like greedy (one position, 2 slots busy): the last accepted paper slot of all / near-leader passes
    g_all: Option<u64>, g_near: Option<u64>,
    /// the finished paper (M0: plain, fol8, strict, cal; SOL): greedy-accepted all / near-leader; counts
    pub pap_n: u64, pub pap_all: [f64; 4], pub pap_all_n: u64, pub pap_near: [f64; 4], pub pap_near_n: u64,
    /// the key changes (newest last)
    pub hist: VecDeque<String>,
    /// dip72: the mid wallet table's loader (the path + mtime read, loading, its result slot, the last error)
    wal_at: Option<(String, Option<std::time::SystemTime>)>, wal_loading: bool, wal_rx: Arc<std::sync::Mutex<Option<(String, std::result::Result<lr1::MidWallets, String>)>>>,
    pub wal_err: Option<String>,
    /// dip76: the paired probe test's twins in flight and its counts (empty / zero with lr1_pair off)
    pub pairs: super::lr1pair::Pairs,
}

impl Lr1 {
    pub fn new(can_send: bool, cap: u64, user: Pk, ctl: Option<String>) -> Lr1 {
        Lr1 { can_send, cap, mode: Mode::Off, held: false, first_done: false, k: Keys::defaults(cap), used: false, fills: 0, fee_failed: 0, fee_probe: 0, realized: 0, rz_n: 0,
            latch: None, trips: 0, n_trig: 0, n_pass: 0, n_would: 0, sent: 0, failed: 0, not_landed: 0, p_sent: 0, p_landed: 0, p_not_landed: 0, p_impossible: 0,
            p_pos: Vec::new(), p_next: 0, skips: BTreeMap::new(), ctl_changes: 0, ctl_errors: 0, ctl: ctl.map(|p| (p, None, Instant::now())),
            model: None, model_at: None, model_err: None, freq: None, freq_at: None, freq_err: None, book: lr1::Book::new(&[user]), paper: lr1::Paper::default(), next_id: 0,
            g_all: None, g_near: None, pap_n: 0, pap_all: [0.0; 4], pap_all_n: 0, pap_near: [0.0; 4], pap_near_n: 0, hist: VecDeque::new(),
            wal_at: None, wal_loading: false, wal_rx: Arc::new(std::sync::Mutex::new(None)), wal_err: None, pairs: Default::default() }
    }
    /// LR1 follows the tape (log, probe, live)
    #[inline]
    pub fn on(&self) -> bool { self.mode != Mode::Off }
    pub fn live(&self) -> bool { self.mode == Mode::Live }
    pub fn probe(&self) -> bool { self.mode == Mode::Probe }
    pub fn next_id(&mut self) -> u64 { self.next_id += 1; self.next_id }
    pub fn skip(&mut self, why: &'static str) { *self.skips.entry(why).or_default() += 1; }

    /// the budget reached now (in the mode that spends it), if any
    pub fn budget_hit(&self) -> Option<(&'static str, String)> {
        match self.mode {
            Mode::Live => {
                if self.fills >= self.k.max_fills { return Some(("max_fills", format!("{} fills >= {}", self.fills, self.k.max_fills))); }
                if self.fee_failed >= self.k.fee_cap { return Some(("fee_cap", format!("failed-buy fees {:.6} SOL >= {:.6}", sol(self.fee_failed), sol(self.k.fee_cap)))); }
                if -self.realized >= self.k.loss_cap as i64 { return Some(("loss_cap", format!("realized {:+.6} SOL <= -{:.6}", self.realized as f64 / 1e9, sol(self.k.loss_cap)))); }
                None
            }
            Mode::Probe => (self.fee_probe >= self.k.probe_cap()).then(|| ("probe_fee_cap", format!("probe fees {:.6} SOL >= {:.6}", sol(self.fee_probe), sol(self.k.probe_cap())))),
            _ => None,
        }
    }

    /// every key's value in force (the change records' and the status' order)
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let k = &self.k;
        vec![(K_MODE, self.mode.s().into()), (K_SIZE, sol(k.size).into()), (K_SEL, k.sel.s().into()), (K_TAU, k.tau.into()), (K_RMIN, k.rule.min_buy.into()),
            (K_RNTR, serde_json::json!([k.rule.ntr_lo, k.rule.ntr_hi])), (K_RNOSELL, onoff(k.rule.no_sell).into()), (K_RCURVE, k.rule.curve_max.into()), (K_GUARD, k.guard.into()),
            (K_EXIT, k.exit.into()), (K_NEAR, onoff(k.near).into()), (K_MODEL, k.model.clone().into()), (K_FREQ, k.freq.clone().into()), (K_FILLS, k.max_fills.into()),
            (K_LOSS, sol(k.loss_cap).into()), (K_FEE, sol(k.fee_cap).into()), (K_PFEE, k.probe_fee_cap.map(sol).into()), (K_CU, k.cu.into()),
            (K_FAM, k.fam.s().into()), (K_MMIN, sol(k.mid.min_buy).into()), (K_MRATE, k.mid.rate.into()), (K_MCAP, k.mid.max_per_hour.into()),
            (K_MWAL, k.mwal.clone().into()), (K_MSCORE, k.mx.min_score.into()), (K_MVSOL, sol(k.mx.max_vsol).into()), (K_MGAP, k.mx.gap.into()),
            (K_PAIR, k.pair.s().into())]
    }

    /// the control file's LR1 keys (`got`: ctl_parse of the file; a missing file = "{}")
    pub fn apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) -> Vec<Out> {
        let mut out = Vec::new();
        let Ok(c) = got else { return out };
        let first = !self.first_done;
        self.first_done = true;
        let now = arbx::feeds::clock::now_ns();
        if c.any { self.used = true; }
        for (k, e) in &c.errs {
            self.ctl_errors += 1;
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip62s": true, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip62s: \"{k}\" REFUSED ({e}): the old value stays"), alert: None });
        }
        let was = self.state();
        let was_mode = self.mode;
        let mut want = match c.mode { Kv::Absent => Mode::Off, Kv::Val(m) => m, Kv::Bad => self.mode };
        // the hold (as dip62r's): a sending mode at the first read / after a budget stays at log until the key reads something else (an absent
        // key or a non-sending mode releases it; a bad value does not)
        match c.mode {
            Kv::Val(m) if m.sends() => { if first { self.held = true; } if self.held { want = Mode::Log; } }
            Kv::Bad => {}
            _ => self.held = false,
        }
        if first && matches!(c.mode, Kv::Val(m) if m.sends()) {
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_MODE, "err": "held", "kept": "log", "path": path, "dip62s": true, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip62s: \"{K_MODE}\": {} HELD at log: it was in the control file when the run started (write \"log\", then \"probe\" / \"live\")",
                    match c.mode { Kv::Val(m) => format!("\"{}\"", m.s()), _ => String::new() }), alert: None });
        }
        if want.sends() && !self.can_send {
            self.ctl_errors += 1;
            let e = "the run does not send (started without --live / the FAST path): probe and live are refused";
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_MODE, "err": e, "kept": "log", "path": path, "dip62s": true, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip62s: \"{K_MODE}\": \"{}\" REFUSED ({e}): log", want.s()), alert: None });
            want = Mode::Log;
        }
        self.mode = want;
        let d = Keys::defaults(self.cap);
        fn pick<T: Clone>(v: &Kv<T>, def: T, old: T) -> T { match v { Kv::Absent => def, Kv::Val(x) => x.clone(), Kv::Bad => old } }
        let k = self.k.clone();
        let (lo, hi) = pick(&c.rntr, (d.rule.ntr_lo, d.rule.ntr_hi), (k.rule.ntr_lo, k.rule.ntr_hi));
        self.k = Keys {
            size: pick(&c.size, d.size, k.size), sel: pick(&c.sel, d.sel, k.sel), tau: pick(&c.tau, d.tau, k.tau),
            rule: lr1::Rule { min_buy: pick(&c.rmin, d.rule.min_buy, k.rule.min_buy), ntr_lo: lo, ntr_hi: hi, no_sell: pick(&c.rnosell, d.rule.no_sell, k.rule.no_sell),
                curve_max: pick(&c.rcurve, d.rule.curve_max, k.rule.curve_max) },
            guard: pick(&c.guard, d.guard, k.guard), exit: pick(&c.exit, d.exit, k.exit), near: pick(&c.near, d.near, k.near),
            model: pick(&c.model, d.model.clone(), k.model.clone()), freq: pick(&c.freq, d.freq.clone(), k.freq.clone()),
            max_fills: pick(&c.fills, d.max_fills, k.max_fills), loss_cap: pick(&c.loss, d.loss_cap, k.loss_cap), fee_cap: pick(&c.fee, d.fee_cap, k.fee_cap),
            probe_fee_cap: match &c.pfee { Kv::Absent => None, Kv::Val(x) => Some(*x), Kv::Bad => k.probe_fee_cap },
            cu: match &c.cu { Kv::Absent => None, Kv::Val(x) => Some(*x), Kv::Bad => k.cu },
            fam: pick(&c.fam, d.fam, k.fam),
            mid: lr1::MidCfg { min_buy: pick(&c.mmin, d.mid.min_buy, k.mid.min_buy), rate: pick(&c.mrate, d.mid.rate, k.mid.rate), max_per_hour: pick(&c.mcap, d.mid.max_per_hour, k.mid.max_per_hour) },
            mx: d.mx, mwal: match &c.mwal { Kv::Absent => None, Kv::Val(x) => Some(x.clone()), Kv::Bad => k.mwal.clone() },
            pair: pick(&c.pair, d.pair, k.pair),
        };
        // dip72: the wallet filter follows its path key; the min score / vSOL ceiling / gap
        self.k.mx = lr1::MidExt { wallets: self.k.mwal.is_some(), min_score: match &c.mscore { Kv::Absent => None, Kv::Val(x) => Some(*x), Kv::Bad => k.mx.min_score },
            max_vsol: pick(&c.mvsol, d.mx.max_vsol, k.mx.max_vsol), gap: pick(&c.mgap, d.mx.gap, k.mx.gap) };
        // dip71: the book follows the family in force (a change empties it); create = dip62s's book
        self.book.set_family(self.k.fam, self.k.mid);
        // dip72: the wallet filter / vSOL ceiling / gap; a new table path loads at the next files() (the old table stays until it did)
        self.book.set_mid_ext(self.k.mx);
        if self.k.mwal.is_none() { self.wal_at = None; self.wal_err = None; }
        // LR1 off: its book and paper go (a later log starts from the next create)
        if self.mode == Mode::Off && was_mode != Mode::Off { self.book.clear(); self.paper.clear(); self.g_all = None; self.g_near = None; }
        let now_s = self.state();
        let ch: Vec<usize> = (0..now_s.len()).filter(|i| was[*i].1 != now_s[*i].1).collect();
        if !ch.is_empty() {
            self.ctl_changes += 1;
            let obj = |s: &[(&'static str, serde_json::Value)]| serde_json::Value::Object(ch.iter().map(|i| (s[*i].0.to_string(), s[*i].1.clone())).collect());
            let what = ch.iter().map(|i| format!("{} {} -> {}", was[*i].0, was[*i].1, now_s[*i].1)).collect::<Vec<_>>().join(", ");
            self.note_hist(&what);
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62s": obj(&now_s), "was": {"dip62s": obj(&was)}, "path": path, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip62s: {what} ({path}){}", match (was_mode, self.mode) {
                    (a, b) if a == b => String::new(),
                    (_, Mode::Live) => format!(" | LR1 LIVE: every would-fire is SENT through the regular live buy path at {:.3} SOL, guard x{}, exit {} slot(s) after landing; budgets: fills {}/{}, failed-buy fees {:.4}/{:.4} SOL, realized {:+.4} (cap -{:.4})",
                        sol(self.k.size), self.k.guard, self.k.exit, self.fills, self.k.max_fills, sol(self.fee_failed), sol(self.k.fee_cap), self.realized as f64 / 1e9, sol(self.k.loss_cap)),
                    (_, Mode::Probe) => format!(" | LR1 PROBE: every would-fire sends a can-never-fill buy (min_out u64::MAX) through the regular live buy path at {:.3} SOL; probe fees {:.4}/{:.4} SOL",
                        sol(self.k.size), sol(self.fee_probe), sol(self.k.probe_cap())),
                    (_, Mode::Log) => " | LR1 LOG: triggers, decisions and paper recorded; nothing sent".to_string(),
                    (_, Mode::Off) => " | LR1 OFF: nothing of LR1 runs (an open LR1 position finishes its exit)".to_string(),
                }), alert: None });
        }
        // going (or staying) in a sending mode with a budget already reached: straight back to log
        if self.mode.sends() && !was_mode.sends() { self.latch = None; }
        out.extend(self.budget_check());
        out
    }

    fn note_hist(&mut self, what: &str) {
        let t = chrono_hms();
        self.hist.push_back(format!("{t} {what}"));
        while self.hist.len() > HIST { self.hist.pop_front(); }
    }

    /// its own budgets (after a fill / a failed buy / a probe's fee / a realized result / a key change): reached -> back to LOG by itself
    pub fn budget_check(&mut self) -> Vec<Out> {
        let Some((why, what)) = self.budget_hit() else { return Vec::new() };
        let from = self.mode;
        self.latch = Some(why); self.trips += 1; self.held = true; self.mode = Mode::Log; self.ctl_changes += 1;
        self.note_hist(&format!("lr1 \"{}\" -> \"log\" (budget {why})", from.s()));
        let now = arbx::feeds::clock::now_ns();
        vec![
            Out { rec: serde_json::json!({"ev": "lr1_budget", "budget": why, "what": what, "mode": from.s(), "fills": self.fills, "fee_failed": self.fee_failed, "fee_probe": self.fee_probe,
                    "realized": self.realized, "limits": {K_FILLS: self.k.max_fills, K_FEE: sol(self.k.fee_cap), K_PFEE: sol(self.k.probe_cap()), K_LOSS: sol(self.k.loss_cap)}, "t": now}),
                  line: format!("  LR1 BUDGET REACHED ({why}: {what}): LR1 goes back to LOG by itself; an open LR1 position finishes its exit. To continue: raise that budget's key, write \"{K_MODE}\": \"log\", then \"{}\"", from.s()),
                  alert: Some((why, what)) },
            Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62s": {K_MODE: "log"}, "was": {"dip62s": {K_MODE: from.s()}}, "budget": why, "path": serde_json::Value::Null, "t": now}),
                  line: format!("  PRESEND LIVE LEDGER MODES dip62s: {K_MODE} \"{}\" -> \"log\" (budget {why})", from.s()), alert: None },
        ]
    }

    /// a live LR1 buy landed (a fill)
    pub fn on_fill(&mut self) -> Vec<Out> { self.fills += 1; self.budget_check() }
    /// a live LR1 buy failed on chain: its fee
    pub fn on_failed(&mut self, fee: u64) -> Vec<Out> { self.failed += 1; self.fee_failed += fee; self.budget_check() }
    /// a probe landed (it always fails): its fee; its position after the trigger (same slot) or a later slot
    pub fn on_probe_land(&mut self, fee: u64, pos: Option<i64>, later_slot: bool) -> Vec<Out> {
        self.p_landed += 1; self.fee_probe += fee;
        if later_slot { self.p_next += 1; } else if let Some(p) = pos { self.p_pos.push(p); }
        self.budget_check()
    }
    /// a live LR1 position's realized P&L (lamports)
    pub fn on_realized(&mut self, pnl: i64) -> Vec<Out> { self.realized += pnl; self.rz_n += 1; self.budget_check() }
    /// dip76: a paired twin's landed fee (it always fails): the probes' fee budget (two probes per pick count double); its position is
    /// the pair's (lr1pair), never in the probes' own counts above
    pub fn on_twin_fee(&mut self, fee: u64) -> Vec<Out> { self.fee_probe += fee; self.budget_check() }

    /// the control file (every ~10 s on its mtime; `force`: now) and, while LR1 is on, the model / frequent-wallet files (on their mtime)
    pub fn check(&mut self, force: bool) -> Vec<Out> {
        let Some((path, mt0, at)) = self.ctl.clone() else { return Vec::new() };
        // dip72: a finished wallet-table load is taken at once (one flag test while none is loading)
        let pre = if self.wal_loading { self.wal_take() } else { Vec::new() };
        if !force && at.elapsed() < Duration::from_secs(10) { return pre; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.ctl.as_mut() { c.2 = Instant::now(); }
        let mut out = pre;
        if force || mt != mt0 {
            if let Some(c) = self.ctl.as_mut() { c.1 = mt; }
            let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, self.cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", self.cap), Err(e) => Err(e.to_string()) };
            out.extend(self.apply(got, &path));
        }
        if self.on() { out.extend(self.files()); }
        out
    }

    /// the model and the frequent-wallet set: (re)read when the path or the file's mtime changed; a bad file: the old one stays
    pub fn files(&mut self) -> Vec<Out> {
        let mut out = Vec::new();
        let now = arbx::feeds::clock::now_ns();
        for which in [K_MODEL, K_FREQ] {
            let p = if which == K_MODEL { self.k.model.clone() } else { self.k.freq.clone() };
            let mt = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
            let at = if which == K_MODEL { &self.model_at } else { &self.freq_at };
            if at.as_ref().is_some_and(|(q, m)| *q == p && *m == mt) { continue; }
            if which == K_MODEL { self.model_at = Some((p.clone(), mt)); } else { self.freq_at = Some((p.clone(), mt)); }
            let got = std::fs::read(&p).map_err(|e| format!("read: {e}"));
            let (ok, meta, err) = if which == K_MODEL {
                match got.and_then(|b| lr1::Model::from_bytes(&b)) {
                    Ok(m) => { let meta = m.meta.clone(); self.model = Some(m); self.model_err = None; (true, meta, None) }
                    Err(e) => { self.model_err = Some(e.clone()); (false, serde_json::Value::Null, Some(e)) }
                }
            } else {
                match got.and_then(|b| lr1::Freq::from_bytes(&b)) {
                    Ok(f) => { let meta = f.meta.clone(); self.freq = Some(f); self.freq_err = None; (true, meta, None) }
                    Err(e) => { self.freq_err = Some(e.clone()); (false, serde_json::Value::Null, Some(e)) }
                }
            };
            let kept = if which == K_MODEL { self.model.as_ref().map(|m| m.id.clone()) } else { self.freq.as_ref().map(|f| f.id.clone()) };
            out.push(Out { rec: serde_json::json!({"ev": if which == K_MODEL { "lr1_model" } else { "lr1_freq" }, "ok": ok, "path": p, "meta": meta, "err": err, "in_use": kept, "t": now}),
                line: match (ok, &err) {
                    (true, _) => format!("  LR1 {} loaded: {p} ({meta})", if which == K_MODEL { "MODEL" } else { "FREQUENT-WALLET SET" }),
                    (false, e) => format!("  LR1 {} NOT loaded ({p}: {}): {}", if which == K_MODEL { "MODEL" } else { "FREQUENT-WALLET SET" }, e.clone().unwrap_or_default(),
                        match &kept { Some(id) => format!("the old one stays ({id})"), None => "NONE in use: the model selector cannot fire (why_not no_model / no_freq)".into() }),
                }, alert: None });
        }
        // dip72: the mid wallet table (its own loader thread)
        out.extend(self.wal_files());
        out
    }

    /// dip72: the mid wallet table: (re)load on a loader thread when its path or mtime changed (nothing without "lr1_mid_wallets")
    pub fn wal_files(&mut self) -> Vec<Out> {
        let mut out = if self.wal_loading { self.wal_take() } else { Vec::new() };
        let Some(p) = self.k.mwal.clone() else { return out };
        if self.wal_loading { return out; }
        let mt = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
        if self.wal_at.as_ref().is_some_and(|(q, m)| *q == p && *m == mt) { return out; }
        self.wal_at = Some((p.clone(), mt));
        self.wal_loading = true;
        let slot = self.wal_rx.clone();
        let spawned = std::thread::Builder::new().name("lr1-wallets".into()).spawn(move || {
            let r = std::fs::read(&p).map_err(|e| format!("read: {e}")).and_then(|b| lr1::MidWallets::from_bytes(&b));
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((p, r));
        });
        if spawned.is_err() { self.wal_loading = false; self.wal_at = None; }
        out.extend(if self.wal_loading { self.wal_take() } else { Vec::new() });
        out
    }
    /// dip72: a table load is running (tests)
    pub fn wal_loading_now(&self) -> bool { self.wal_loading }
    /// dip72: a finished load (None yet: nothing): the table into the book, or the error said aloud (the old table stays)
    pub fn wal_take(&mut self) -> Vec<Out> {
        let Some((path, r)) = self.wal_rx.lock().unwrap_or_else(|e| e.into_inner()).take() else { return Vec::new() };
        self.wal_loading = false;
        let now = arbx::feeds::clock::now_ns();
        // the key moved on (another path / removed) while it loaded: drop it, the next stat loads the path in force
        if self.k.mwal.as_deref() != Some(path.as_str()) { self.wal_at = None; return Vec::new(); }
        match r {
            Ok(w) => {
                let meta = w.meta.clone();
                let (n, id) = (w.len(), w.id.clone());
                self.book.wal = Some(Arc::new(w));
                self.wal_err = None;
                vec![Out { rec: serde_json::json!({"ev": "lr1_mid_wallets", "ok": true, "path": path, "meta": meta, "err": null, "in_use": id, "t": now}),
                    line: format!("  LR1 MID WALLET TABLE loaded: {path} ({n} wallets, id {id}, {})", meta["meta"]), alert: None }]
            }
            Err(e) => {
                self.wal_err = Some(e.clone());
                let kept = self.book.wal.as_ref().map(|w| w.id.clone());
                vec![Out { rec: serde_json::json!({"ev": "lr1_mid_wallets", "ok": false, "path": path, "meta": null, "err": e, "in_use": kept, "t": now}),
                    line: format!("  LR1 MID WALLET TABLE NOT loaded ({path}: {e}): {}", match &kept { Some(id) => format!("the old one stays ({id})"),
                        None => "NONE in use: no mid trigger until a table loads (fail closed)".into() }), alert: None }]
            }
        }
    }

    /// the study's per-token / one-position greedy for a paper pass at `slot` (all and near-leader chains) -> (accepted all, accepted near)
    pub fn greedy(&mut self, slot: u64, near: bool) -> (bool, bool) {
        let ok_all = self.g_all.is_none_or(|p| p + 2 < slot);
        if ok_all { self.g_all = Some(slot); }
        let ok_near = near && self.g_near.is_none_or(|p| p + 2 < slot);
        if ok_near { self.g_near = Some(slot); }
        (ok_all, ok_near)
    }
    /// a finished paper result into the sums (greedy-accepted)
    pub fn paper_done(&mut self, m0: [f64; 4], g_all: bool, g_near: bool) {
        self.pap_n += 1;
        if g_all { self.pap_all_n += 1; for k in 0..4 { self.pap_all[k] += m0[k]; } }
        if g_near { self.pap_near_n += 1; for k in 0..4 { self.pap_near[k] += m0[k]; } }
    }

    /// the probes' same-slot positions p25 / p50 / p75 (None: none yet)
    pub fn probe_q(&self) -> Option<(i64, i64, i64)> {
        if self.p_pos.is_empty() { return None; }
        let mut v = self.p_pos.clone(); v.sort_unstable();
        let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
        Some((at(0.25), at(0.5), at(0.75)))
    }

    /// the 60 s status line's part ("" until an LR1 key was in the control file)
    pub fn line(&self) -> String {
        if !self.used { return String::new(); }
        let k = &self.k;
        let pq = self.probe_q().map_or("-".to_string(), |(a, b, c)| format!("+{a}/+{b}/+{c}"));
        let land = self.p_landed.max(1) as f64;
        format!(" | LR1 {}{}: triggers {} passes {} would-fire {} | paper {} done: M0 fol8 {:+.4} cal {:+.4} SOL ({} greedy), near fol8 {:+.4} cal {:+.4} SOL ({} greedy) | probes sent {} landed {} not landed {} pos p25/p50/p75 {} next slot {:.0}% | live sent {} fills {} failed {} not landed {} | budgets: fills {}/{}, failed-buy fees {:.4}/{:.4}, probe fees {:.4}/{:.4} SOL, realized {:+.4} (cap -{:.4}, {} results){} | keys size {:.3} sel {} tau {} rule {}/{}-{}/{}/{} guard {} exit {} near {} cu {} | model {} freq {}{}",
            self.mode.s().to_uppercase(), if self.held && !self.mode.sends() { " (probe/live HELD)" } else { "" }, self.n_trig, self.n_pass, self.n_would,
            self.pap_n, self.pap_all[1], self.pap_all[3], self.pap_all_n, self.pap_near[1], self.pap_near[3], self.pap_near_n,
            self.p_sent, self.p_landed, self.p_not_landed, pq, self.p_next as f64 / land * 100.0,
            self.sent, self.fills, self.failed, self.not_landed,
            self.fills, k.max_fills, sol(self.fee_failed), sol(k.fee_cap), sol(self.fee_probe), sol(k.probe_cap()), self.realized as f64 / 1e9, sol(k.loss_cap), self.rz_n,
            self.latch.map(|l| format!(" | BUDGET REACHED: {l}")).unwrap_or_default(),
            sol(k.size), k.sel.s(), k.tau, k.rule.min_buy, k.rule.ntr_lo, k.rule.ntr_hi, if k.rule.no_sell { "nosell" } else { "sell-ok" }, k.rule.curve_max, k.guard, k.exit, onoff(k.near),
            k.cu.map_or("-".to_string(), |c| c.to_string()),
            self.model.as_ref().map_or("none".to_string(), |m| m.id.clone()), self.freq.as_ref().map_or("none".to_string(), |f| format!("{}w", f.set.len())),
            if self.skips.is_empty() { String::new() } else { format!(" | skips {{{}}}", self.skips.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")) })
            + &self.mid_line() + &self.pairs.line(self.k.pair)
    }
    /// dip71: the mid family's part of the status line ("" with the create family)
    pub fn mid_line(&self) -> String {
        if !self.book.is_mid() { return String::new(); }
        let m = &self.book.mst;
        let (late, n) = self.probe_late();
        format!(" | family MID (buy >= {:.2} SOL, rate {}, cap {}/h): creates {} trades {} eligible {} spaced {} sampled out {} capped {} triggers {} | probes: median {} late (next slot + not landed) {:.0}% of {}",
            sol(self.k.mid.min_buy), self.k.mid.rate, self.k.mid.max_per_hour, m.creates, m.trades, m.eligible, m.spaced, m.sampled_out, m.capped, m.triggers,
            self.probe_med_all().map_or("-".to_string(), |x| if x == i64::MAX { "late".to_string() } else { format!("+{x}") }), late * 100.0, n) + &self.mid72_line()
    }
    /// dip72: the wallet table / vSOL ceiling / gap part ("" with every dip72 key absent: dip71's line)
    pub fn mid72_line(&self) -> String {
        if !self.k.x72() { return String::new(); }
        let (x, w) = (&self.k.mx, &self.book.wst);
        let table = if x.wallets {
            format!(" | wallet table {}{}: no table {} not listed {} below {} listed {}", self.book.wal.as_ref().map_or("NONE (fail closed)".to_string(), |t| format!("{} ({}w)", t.id, t.len())),
                x.min_score.map_or(String::new(), |m| format!(" score >= {m}")), w.no_table, w.not_listed, w.below, w.listed)
        } else { String::new() };
        format!("{table} | vSOL < {:.0}, gap {} slots", sol(x.max_vsol), x.gap)
    }
    /// dip71: the probes' median position with a later slot and a not-landed probe counted as LATE (i64::MAX)
    pub fn probe_med_all(&self) -> Option<i64> {
        let n = self.p_pos.len() + (self.p_next + self.p_not_landed) as usize;
        if n == 0 { return None; }
        let mut v = self.p_pos.clone(); v.sort_unstable();
        let k = (n - 1) / 2;
        Some(if k < v.len() { v[k] } else { i64::MAX })
    }
    /// dip71: the late share (next slot + not landed) over every resolved probe, and that count
    pub fn probe_late(&self) -> (f64, u64) {
        let n = self.p_landed + self.p_not_landed;
        (if n > 0 { (self.p_next + self.p_not_landed) as f64 / n as f64 } else { 0.0 }, n)
    }
    /// run_end's part (None until an LR1 key was in the control file)
    pub fn json(&self) -> Option<serde_json::Value> {
        // dip71: the mid keys appear only once one left its default (the create family's run_end is dip62s's)
        let mid_shown = self.k.fam != lr1::Family::Create || self.k.mid != lr1::MidCfg::default();
        let x72 = self.k.x72();
        self.used.then(|| serde_json::json!({"mode": self.mode.s(), "held": self.held, "keys": serde_json::Value::Object(self.state().into_iter()
            .filter(|(k, _)| mid_shown || ![K_FAM, K_MMIN, K_MRATE, K_MCAP].contains(k)).filter(|(k, _)| x72 || !K72.contains(k))
            .filter(|(k, _)| *k != K_PAIR || self.pairs.shown(self.k.pair)).map(|(k, v)| (k.to_string(), v)).collect()),
            "triggers": self.n_trig, "passes": self.n_pass, "would_fire": self.n_would, "skips": self.skips,
            "paper": {"done": self.pap_n, "m0_greedy": self.pap_all, "n_greedy": self.pap_all_n, "m0_near": self.pap_near, "n_near": self.pap_near_n, "open_at_end": self.paper.open.len()},
            "probe": {"sent": self.p_sent, "landed": self.p_landed, "not_landed": self.p_not_landed, "impossible_fills": self.p_impossible, "next_slot": self.p_next, "pos_q": self.probe_q(), "fees": self.fee_probe},
            "live": {"sent": self.sent, "fills": self.fills, "failed": self.failed, "not_landed": self.not_landed, "fee_failed": self.fee_failed, "realized": self.realized, "realized_n": self.rz_n},
            "latch": self.latch, "trips": self.trips, "ctl_changes": self.ctl_changes, "ctl_errors": self.ctl_errors, "hist": self.hist,
            "model": self.model.as_ref().map(|m| m.meta.clone()), "model_err": self.model_err, "freq": self.freq.as_ref().map(|f| f.meta.clone()), "freq_err": self.freq_err,
            "book": format!("{:?}", self.book.st)})).map(|mut j| {
            // dip71: the mid family's numbers (only with it in force: the create family's run_end is dip62s's)
            // dip76: the paired test's counts (only once it was on)
            if self.pairs.shown(self.k.pair) { j["pair"] = self.pairs.json(); }
            if self.book.is_mid() { j["family"] = "mid".into(); j["mid"] = serde_json::json!({"stats": format!("{:?}", self.book.mst), "median_all": self.probe_med_all(),
                "late_share": self.probe_late().0, "resolved": self.probe_late().1});
                // dip72: the wallet filter's counts and its table (only with a dip72 key off its default)
                if x72 { j["mid"]["x72"] = serde_json::json!({"wallets": format!("{:?}", self.book.wst), "table": self.book.wal.as_ref().map(|w| w.meta.clone()), "table_err": self.wal_err,
                    "max_vsol": sol(self.k.mx.max_vsol), "gap": self.k.mx.gap, "min_score": self.k.mx.min_score}); }
            }
            j
        })
    }
}

/// HH:MM:SS UTC of now (the change history)
fn chrono_hms() -> String {
    let s = arbx::feeds::clock::now_ns() / 1_000_000_000;
    format!("{:02}:{:02}:{:02}Z", (s / 3600) % 24, (s / 60) % 60, s % 60)
}

// ---- the run's --max-buys: LR1 fills are not counted -----------------------------------------------------------------------------
/// LR1 buys that landed (live, or an impossible probe fill): taken off ACCT.landed_buys for the --max-buys check
pub static LR1_LANDED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

// ---- the realized P&L of the LR1 positions (spawn_realized_x's chain read reports here) ------------------------------------------
static RZ_ON: AtomicBool = AtomicBool::new(false);
#[allow(clippy::type_complexity)]
static RZ: std::sync::Mutex<(Vec<Pk>, Vec<(Pk, i64, &'static str)>)> = std::sync::Mutex::new((Vec::new(), Vec::new()));
pub fn rz_watch(mint: Pk) { RZ_ON.store(true, Ordering::SeqCst); RZ.lock().unwrap().0.push(mint); }
/// spawn_realized_x: true (and queued for the main loop) when `mint` is a watched LR1 position; nothing ever watched = one load
pub fn rz_hook(mint: &Pk, pnl: i64, src: &'static str) -> bool {
    if !RZ_ON.load(Ordering::Relaxed) { return false; }
    let mut g = RZ.lock().unwrap();
    let Some(i) = g.0.iter().position(|m| m == mint) else { return false };
    g.0.swap_remove(i);
    g.1.push((*mint, pnl, src));
    true
}
pub fn rz_drain() -> Vec<(Pk, i64, &'static str)> {
    if !RZ_ON.load(Ordering::Relaxed) { return Vec::new(); }
    std::mem::take(&mut RZ.lock().unwrap().1)
}

// ---- dip72: what an LR1 buy's records add, by its LR1 id (nothing is ever noted while no table / profile is in force) ---------------
/// the buyer's wallet-table score; the send as fired (recipe, CU limit / price, copies); a profile buy's failed-tx fee (its own CU limit x
/// price + 5,000: the land poll's fee instead of --cu-limit x --cu-price-micro)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note { pub wscore: Option<f32>, pub send: Option<serde_json::Value>, pub fee: Option<u64>,
    /// dip76: the paired probe test: this probe's pair ({id, side, recipe, tx_version, first, ...}; None: not paired = dip75's record)
    pub pair: Option<serde_json::Value> }
static NOTES_ON: AtomicBool = AtomicBool::new(false);
static NOTES: std::sync::LazyLock<std::sync::Mutex<HashMap<u64, Note>>> = std::sync::LazyLock::new(Default::default);
fn notes() -> std::sync::MutexGuard<'static, HashMap<u64, Note>> { NOTES.lock().unwrap_or_else(|e| e.into_inner()) }
pub fn note_wscore(id: u64, w: f32) {
    NOTES_ON.store(true, Ordering::SeqCst);
    let mut g = notes();
    if g.len() > 4_096 { g.clear(); }
    g.entry(id).or_default().wscore = Some(w);
}
pub fn note_has(id: u64) -> bool { NOTES_ON.load(Ordering::Relaxed) && notes().contains_key(&id) }
pub fn note_send(id: u64, send: serde_json::Value, fee: Option<u64>) {
    NOTES_ON.store(true, Ordering::SeqCst);
    let mut g = notes();
    if g.len() > 4_096 { g.clear(); }
    let n = g.entry(id).or_default();
    n.send = Some(send); n.fee = fee;
}
/// dip76: a paired probe's pair fields (its lr1_probe record carries them as "pair")
pub fn note_pair(id: u64, pair: serde_json::Value) {
    NOTES_ON.store(true, Ordering::SeqCst);
    let mut g = notes();
    if g.len() > 4_096 { g.clear(); }
    g.entry(id).or_default().pair = Some(pair);
}
pub fn note_get(id: u64) -> Option<Note> { if !NOTES_ON.load(Ordering::Relaxed) { return None; } notes().get(&id).cloned() }
pub fn note_fee(id: u64) -> Option<u64> { note_get(id).and_then(|n| n.fee) }
pub fn note_drop(id: u64) { if NOTES_ON.load(Ordering::Relaxed) { notes().remove(&id); } }
/// the send as fired (pure): the recipe ("base" = the arm's own path), its A/B cell, the CU limit / price every copy was signed with, the
/// copies (one per signed tx: its lanes, signature, tip(s))
pub fn send_desc(recipe: &str, cell: Option<usize>, cu_limit: u64, cu_price: u64, copies: Vec<serde_json::Value>) -> serde_json::Value {
    serde_json::json!({"recipe": recipe, "recipe_cell": cell, "cu_limit": cu_limit, "cu_price": cu_price, "fee_basis": 5_000 + cu_limit * cu_price / 1_000_000, "copies": copies})
}
/// a probe record's dip72 fields from its note (pure): w_score into its mid object; the send with each copy's landing (the copy whose
/// signature landed: {slot, idx} and the error; the others null: one nonce / one signature, at most one copy can land)
pub fn probe_note_fields(o: &mut serde_json::Map<String, serde_json::Value>, n: &Note, landed_sig: &str, slot: Option<u64>, idx: Option<u64>, err: &Option<String>) {
    if let (Some(w), Some(m)) = (n.wscore, o.get_mut("mid").and_then(|m| m.as_object_mut())) { m.insert("w_score".into(), lr1::f32j(w)); }
    // dip76: a paired probe's pair (id, side, recipe, tx version, which was written first)
    if let Some(p) = &n.pair { o.insert("pair".into(), p.clone()); }
    let Some(sd) = n.send.as_ref() else { return };
    for k in ["recipe", "recipe_cell", "cu_limit", "cu_price", "fee_basis"] { o.insert(k.into(), sd[k].clone()); }
    let copies: Vec<serde_json::Value> = sd["copies"].as_array().map(|a| a.iter().map(|c| {
        let mut c = c.clone();
        let hit = slot.is_some() && c["sig"].as_str() == Some(landed_sig);
        c["landed"] = if hit { serde_json::json!({"slot": slot, "idx": idx}) } else { serde_json::Value::Null };
        c["err"] = if hit { serde_json::json!(err) } else { serde_json::Value::Null };
        c
    }).collect()).unwrap_or_default();
    o.insert("copies".into(), copies.into());
}

// ---- the trigger (the engine side: the live checks, the send, the records) ------------------------------------------------------

/// what a trigger's checks need of the event loop
pub(super) struct TrigCx<'a> {
    pub a: &'a arbx::feeds::Arrival, pub idx: u64, pub j: usize, pub sig: &'a str, pub fbps: u64, pub cbps: u64,
    pub toks: &'a HashMap<Pk, Tok>, pub near: Option<&'a HashSet<String>>, pub skip_clients: Option<&'a [String]>, pub max_inflight: usize,
    pub pslive: Option<&'a pslive::PsLive>, pub allow_holder: bool, pub path: &'a Arc<send::Path>, pub t_loop: u64,
    /// the FAST path's fire (None: the run does not send)
    pub env: Option<&'a FireEnv<'a>>,
}

/// the live checks of one trigger, in the regular hot buy's order (pure: the tests drive it). None: a would-fire
#[derive(Clone, Debug, Default)]
pub struct Chk {
    /// the selector's verdict (None: it passes), the arm took the token already
    pub verdict: Option<&'static str>, pub taken: bool,
    /// the launch's accounts: (create_v2, a kind our buy takes: vanilla / holder-reward with --dip-allow-holder); None: not held
    pub launch: Option<(bool, bool)>,
    /// lr1_near on, the slot's leader is near; its client is skipped (--dip-skip-clients)
    pub near_on: bool, pub near: bool, pub skip_client: bool,
    /// no new buys (kill switch / profit lock / end); a position open on the token; positions open, --max-inflight
    pub no_fire: bool, pub open_on_token: bool, pub open_n: usize, pub max_inflight: usize,
    /// pre-send blocks_reactive / reg_blocks_more, the blocklist's arm rule
    pub blocks: Option<&'static str>, pub more: Option<&'static str>, pub blocklisted: bool,
    /// paused (kill switch / fire pause); balance, reserved, the size
    pub paused: bool, pub bal: u64, pub reserved: u64, pub size: u64,
    /// live: fills + live buys in flight vs lr1_max_fills; --max-sol; the mode sends; the run can fire
    pub live: bool, pub fills: u64, pub inflight: u64, pub max_fills: u64, pub cap: u64, pub sends: bool, pub can_fire: bool,
}
pub fn live_why(c: &Chk) -> Option<&'static str> {
    if let Some(v) = c.verdict { return Some(v); }
    if c.taken { return Some("token_taken"); }
    let Some((v2, kind_ok)) = c.launch else { return Some("no_launch_accounts") };
    if !v2 { return Some("legacy_create"); }
    if !kind_ok { return Some("non_vanilla"); }
    if c.near_on && !c.near { return Some("far_leader"); }
    if c.skip_client { return Some("skip_client"); }
    if c.no_fire { return Some("no_new_buys"); }
    if c.open_on_token { return Some("open_on_token"); }
    if c.open_n >= c.max_inflight { return Some("max_open"); }
    if let Some(w) = c.blocks { return Some(w); }
    if let Some(w) = c.more { return Some(w); }
    if c.blocklisted { return Some("lr1_blocklist"); }
    if c.paused { return Some("paused"); }
    if c.bal > 0 && c.bal < c.size + 30_000_000 + c.reserved { return Some("balance"); }
    if c.live && c.fills + c.inflight >= c.max_fills { return Some("lr1_fills_pending"); }
    if c.size > c.cap { return Some("lr1_size_cap"); }
    if c.sends && !c.can_fire { return Some("run_not_live"); }
    None
}

/// the buy's min_out: a probe u64::MAX (pump fails it on chain: it can never fill); live the regular hot buy's guard: the tokens `size`
/// buys on the post-trigger curve (pump's fee rate of the trigger) divided by the guard
pub fn min_out(probe: bool, size: u64, vsol: u64, vtok: u64, fbps: u64, cbps: u64, guard: f64) -> u64 {
    if probe { return u64::MAX; }
    let fr = (fbps + cbps).max(1) as f64 / 1e4;
    let xin = (size as f64 / (1.0 + fr)) as u128;
    let q = (vtok as u128 * xin / (vsol as u128 + xin)) as f64;
    ((q / guard).floor() as u64).max(1)
}

/// dip71: what a trigger sends (pure; every family): None = nothing (not a would-fire, or log / off); Some(true) = a probe (min_out
/// u64::MAX: it can never fill); Some(false) = a live buy
pub fn send_kind(would: bool, mode: Mode) -> Option<bool> {
    if !would { return None; }
    match mode { Mode::Probe => Some(true), Mode::Live => Some(false), Mode::Log | Mode::Off => None }
}

/// a short float (the shortest f32 text, as the study's float32 inputs)
fn f32v(v: f32) -> serde_json::Value { if v.is_finite() { v.to_string().parse::<f64>().map(serde_json::Value::from).unwrap_or(serde_json::Value::Null) } else { serde_json::Value::Null } }

/// one LR1 trigger: the selector, the live checks on the real state, the send (probe / live), the paper, the records (after any send)
pub(super) fn on_trigger(l: &mut Lr1, t: lr1::Trig, cx: &TrigCx, open: &mut HashMap<Pk, LivePos>, pend: &mut Vec<Pend>, log: &DipLog) {
    let t_d0 = arbx::feeds::clock::now_ns();
    l.n_trig += 1;
    let tid = l.next_id();
    let mint = t.mint;
    // the prediction (the model and the frequent-wallet set loaded) and the selector's verdict
    let pred = match (&l.model, &l.freq) { (Some(m), Some(_)) => Some(m.gbt.predict(&t.x)), _ => None };
    let rule = l.k.rule.check(&t.x);
    let t_d1 = arbx::feeds::clock::now_ns();
    // dip71: a mid trigger passed the mid rule in the book (no model, no L1 rule)
    let verdict: Option<&'static str> = if t.mid.is_some() { None } else { match l.k.sel {
        Sel::Model => match (pred, &l.model, &l.freq) {
            (Some(p), _, _) => (!lr1::model_fires(p, l.k.tau)).then_some("below_tau"),
            (None, None, _) => Some("no_model"),
            _ => Some("no_freq"),
        },
        Sel::Rule => rule,
    } };
    let pass = verdict.is_none();
    if pass { l.n_pass += 1; }
    // the live checks (every mode: log records what probe / live would have done)
    let (fan, meta) = lat::buy_paths(cx.path, ALSO_PATH.get(), Some(cx.a.slot));
    let near = cx.near.is_none_or(|n| n.contains(&meta.leader));
    let size = l.k.size;
    let min_out = min_out(l.probe(), size, t.vsol, t.vtok, cx.fbps, cx.cbps, l.k.guard);
    let launch = cx.toks.get(&mint).and_then(|tk| tk.launch.clone());
    let lr1_inflight = open.values().filter(|p| p.lr1.is_some_and(|x| !x.probe) && p.land.is_none()).count() as u64;
    let chk = Chk { verdict, taken: t.taken,
        launch: launch.as_ref().map(|x| (x.is_create_v2, x.is_vanilla() || (cx.allow_holder && x.is_holder_reward && !x.is_mayhem && !x.is_cashback && x.creator_fee_bps == 0))),
        near_on: l.k.near, near, skip_client: cx.skip_clients.is_some_and(|c| shredfire::client_in(c, &meta.client)), no_fire: DIP_NO_FIRE.load(Ordering::Relaxed),
        open_on_token: open.contains_key(&mint), open_n: open.len(), max_inflight: cx.max_inflight,
        blocks: cx.pslive.and_then(|p| p.blocks_reactive(&mint)), more: cx.pslive.and_then(|p| p.reg_blocks_more(&mint)),
        blocklisted: cx.pslive.is_some_and(|p| p.reg_blocklisted(&mint, &t.row.user)), paused: KS_PAUSE.load(Ordering::Relaxed) || FIRE_PAUSE.load(Ordering::Relaxed),
        bal: ACCT.bal.load(Ordering::SeqCst), reserved: ACCT.reserved.load(Ordering::SeqCst), size, live: l.live(), fills: l.fills, inflight: lr1_inflight, max_fills: l.k.max_fills,
        cap: l.cap, sends: l.mode.sends(), can_fire: cx.env.is_some() };
    let why = live_why(&chk);
    let would = why.is_none();
    if would { l.n_would += 1; l.book.take(&mint); } else if pass { l.skip(why.unwrap_or("?")); }
    // the send (probe / live) through the regular live buy path
    let mut sent: Option<&'static str> = None;
    let mut fire_err = false;
    if let (Some(probe), Some(env), Some(launch)) = (send_kind(would, l.mode), cx.env, launch.clone()) {
        let lp = Lr1Pos { probe, id: tid, hold: l.k.exit, cu: l.k.cu, logged: false, land: None, mid: t.mid.map(|m| (t.sol, m.slot_buys, m.slot_buy_sol, m.age)) };
        // dip72: the buyer's table score for this buy's records (a table in force only)
        if let Some(w) = t.mid.and_then(|m| m.wscore) { note_wscore(tid, w); }
        // dip76: a PROBE's paired twin (lr1_pair "v1" / "aa"; off = dip75): its own LR1 id
        let twin = (probe && l.k.pair != Pair::Off).then(|| (l.next_id(), l.k.pair));
        let rq = FireReq { a: cx.a, idx: cx.idx, mint, launch, sig: cx.sig, min_out, spend: size, fan: fan.clone(), meta: meta.clone(), keys: cx.toks.get(&mint).and_then(|tk| tk.keys),
            lat: [cx.t_loop, t_d0, t_d1], score: pred.unwrap_or(f64::NAN), vsol: t.vsol, vtok: t.vtok, dev: false, reg: false, lr1: Some(lp),
            line: FireLine::Lr1 { pred: pred.map_or(f64::NAN, |p| p * 1e3), sol: t.row.amt as f64, ntr: t.x[11], probe }, twin };
        match fire_exec(env, rq, open, pend) {
            Ok(tw) => {
                if probe { l.p_sent += 1; sent = Some("probe"); } else { l.sent += 1; sent = Some("live"); }
                // dip76: the twin is watched until its land poll closes it; a skip is counted
                match tw { Some(super::lr1pair::TwinOut::Sent(x)) => l.pairs.add(*x), Some(super::lr1pair::TwinOut::Skipped(why)) => l.pairs.skip(why), None => {} }
            }
            Err(()) => { fire_err = true; l.skip("prepare_failed"); note_drop(tid); if let Some((x, _)) = twin { note_drop(x); } }
        }
    }
    // the paper: the token's first pass (the study's per-token gap), the study's one-position greedy as flags
    let mut paper_id = None;
    let (mut g_all, mut g_near) = (false, false);
    if pass && !t.paper {
        let pid = l.next_id();
        paper_id = Some(pid);
        (g_all, g_near) = l.greedy(t.row.s, near);
        l.book.paper_take(&mint);
        let tag = serde_json::json!({"tid": tid, "near": near, "would_fire": would, "greedy_ok": g_all, "greedy_near_ok": g_near, "sent": sent, "selector": l.k.sel.s(),
            "pred": pred.map(|p| p * 1e3), "mode": l.mode.s()});
        l.paper.open(pid, &t, sol(size), l.k.guard, l.k.exit, tag);
    }
    // the records (after any send)
    let now = arbx::feeds::clock::now_ns();
    let mut tr = serde_json::json!({"ev": "lr1_trigger", "id": tid, "mint": b58(&mint), "sig": cx.sig, "slot": cx.a.slot, "idx": cx.idx, "j": cx.j, "t": cx.a.t_rx, "user": b58(&t.row.user),
        "buy": t.row.buy, "sol": f32v(t.row.amt), "vsol": t.vsol, "vtok": t.vtok, "nth": t.nth, "prior": t.prior, "x": t.x.iter().map(|v| f32v(*v)).collect::<Vec<_>>()});
    // dip71: a mid trigger says so (its age, its slot's buys so far, the sample's draw, the hour's count; no inputs: no model)
    if let Some(m) = t.mid { tr["family"] = "mid".into(); tr["mid"] = m.json(); tr["sol_lamports"] = t.sol.into(); if let Some(o) = tr.as_object_mut() { o.remove("x"); } }
    log.w(tr);
    log.w(serde_json::json!({"ev": "lr1_decision", "id": tid, "mint": b58(&mint), "mode": l.mode.s(), "selector": l.k.sel.s(), "pred": pred.map(|p| p * 1e3), "tau": l.k.tau,
        "rule": rule.unwrap_or("pass"), "pass": pass, "would_fire": would, "why_not": if fire_err { Some("prepare_failed") } else { why }, "sent": sent, "near": near,
        "leader": meta.leader, "client": meta.client, "route": meta.route, "size": size, "min_out": if l.mode.sends() || l.mode == Mode::Log { Some(min_out) } else { None },
        "paper": paper_id, "greedy_ok": g_all, "greedy_near_ok": g_near, "feat_model_us": (t_d1 as i64 - t_d0 as i64) as f64 / 1e3, "dec_us": (now as i64 - cx.a.t_rx as i64) as f64 / 1e3,
        "model": l.model.as_ref().map(|m| m.id.clone()), "freq": l.freq.as_ref().map(|f| f.id.clone()), "t": now}));
    // (dip71: a mid trigger's decision carries "family": "mid" through its id = its lr1_trigger's; dip62s's record is unchanged)
}
