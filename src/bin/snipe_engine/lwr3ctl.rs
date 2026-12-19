// ===================================================================================================================
// dip77 LWR3 (owner 11 Dec 2026 ~11 PM PKT: "build the EXACT LWR3 strategy as a live-ready engine arm"; NOT LR1's "mid" wallet-table
// superset): the study ~/sniper-studies/sniper-launchwatch-1208 (frozen_LWR3.json: config 52b81be4.., model m_r30v2.pkl ea401287..,
// score files 1bc100ac..; SUMMARY.txt 2.2). The pure parts (the rows / events / 93 inputs, the wallet ledger, the trees, the rule) are
// src/lwr3.rs; the parity (bit-exact on run 12-09_2300 incl. the PKT-midnight ledger roll; = the study's frozen score file on 12-07_2310):
// ~/sniper-handoff/dip77 (START_dip77.md, lwr3_parity.py).
// THE ARM: a trigger = an executed OK SOL-curve BUY of a non-Mayhem token CREATED WHILE LWR3 WATCHES (first create), f32 SOL >= 0.1,
//   vSOL <= 82, token age >= 3 slots; score = the frozen model on the 93 inputs (the wallet records from the preload file + the engine's
//   own resolved events since its cutoff, rolled at PKT midnight); a PICK = float32(score) >= float32(lwr3_theta) and the token's last pick
//   >= lwr3_gap_slots before (the study's dedupe: a pick counts whether or not it filled); a pick goes through the live checks; exit H1 =
//   lwr3_exit slots after the landing (the regular time exit).
// EVERY SETTING IS A HOT KEY of the ledger control file (--presend-live-ledger-control; re-read every ~10 s on its mtime). NO "lwr3*" KEY
// IN THE FILE = dip76 byte for byte (nothing of LWR3 runs: no feed tap, no book, no record, no line). Absent key = its default. A bad
// value: the old value stays + presend_live_ledger_mode {ok: false, key, err, dip77: true} + a "REFUSED" line. A change: one
// presend_live_ledger_mode {ok: true, dip77: {..new}, was: {dip77: {..old}}} + one line.
//   "lwr3": "off" | "log" | "probe" | "live"    absent = off.
//        log:   the book follows every create / trade from now (the feed's LWR3 tap on); every PICK -> lwr3_decision (score, theta, the 93
//               inputs, would_fire, why_not: the live checks on the real state, nothing sent); counters for every candidate
//        probe: as log, and every would-fire sends the buy through the regular live buy path at lwr3_size with min_out = u64::MAX (can
//               never fill: pump fails it on chain; only its fee is paid) -> lwr3_probe (landed slot / index / position after the trigger)
//        live:  as log, and every would-fire sends the real buy (min_out = the post-trigger curve's tokens / lwr3_guard) at lwr3_size; exit
//               lwr3_exit slots after the landing through the same sell loop as LR1 / the regular buy
//        A "probe" / "live" in the file at the run's FIRST read is HELD at log until the key reads something else (write "log", then
//        "probe" / "live"); the same after a budget sent it back. probe / live are refused in a run that does not send (no --live).
//   "lwr3_theta": x            -1..1; absent 0.010 (the S30 row's frozen theta; S10 0.006, S60 0.010, L40 0.015)
//   "lwr3_size": SOL           (0, 1] and <= --max-sol; absent 0.2
//   "lwr3_guard": x            1.0..2.0; absent 1.05 (live min_out)
//   "lwr3_exit": N | "hold N"  1..40 slots after the landing; absent 1 (H1)
//   "lwr3_max_fills": N        1..100000; absent 30 (lifetime, live fills)
//   "lwr3_loss_cap": SOL       0.001..10; absent 0.15 (lifetime realized loss of the live LWR3 positions)
//   "lwr3_fee_cap": SOL        0.001..10; absent 0.10 (lifetime fees of failed live LWR3 buys)
//   "lwr3_probe_fee_cap": SOL  0.001..10; absent = lwr3_fee_cap
//   "lwr3_cu_price": micro-lamports 0..100000000; absent = --cu-price-micro
//   "lwr3_min_buy": SOL        0.1..100; absent 0.1      (the trigger only; the study's event set stays >= 0.1)
//   "lwr3_max_vsol": SOL       30..82; absent 82          (the trigger only; the event set stays <= 82)
//   "lwr3_min_age": slots      0..1000000; absent 3
//   "lwr3_gap_slots": slots    1..100000; absent 3
//   "lwr3_model": FILE         absent /root/dip/lwr3_model.json (lwr3_model_export.py; its self test must pass bit for bit); re-read on mtime
//   "lwr3_wallets": FILE       absent /root/dip/lwr3_wallets.bin (lwr3_wallets.py --live, built the same day); loaded on its own thread,
//                              re-read on path / mtime; a bad file keeps the old one. NO model or NO wallets = no pick (fail closed)
//   A budget reached -> LWR3 goes back to LOG by itself (lwr3_budget + a ledger-mode record + a line + Telegram); an open position finishes.
// dip83 PATH0 (owner 19 Dec 2026; every key ABSENT = dip82c byte for byte; their changes / refusals: presend_live_ledger_mode "dip83"):
//   "lwr3_slip_mode": "guard" | "gate"   absent "guard" (= today: live min_out = the post-trigger quote / lwr3_guard)
//        gate: live min_out = rtwinctl::gate_min_out (the POSITION GATE: what the buy gets if lwr3_gate_buys buys of lwr3_gate_buy_sol land
//              between the trigger and us, x (1 - lwr3_gate_tol)); probe: min_out stays u64::MAX (never fills), the decision record says
//              the gate's min_out ("gate_min_out") so the landed probe's position can be scored against it
//   "lwr3_gate_buys": 0..5 (absent 1)   "lwr3_gate_buy_sol": SOL 0.01..20 (absent 0.5)   "lwr3_gate_tol": 0..0.2 (absent 0.005)
//   NOT BUILT: an LWR3 deadline slack. The LWR3 buy's Lighthouse deadline is set inside the SHARED live buy path (dipmode fire_exec ->
//   prepare -> buy_deadline: trigger slot + --buy-max-slot-delta); changing it there would touch the code T2 / RA / LR1 use (owner rule 19 Dec:
//   no shared send-path change). LWR3 keeps today's deadline (trigger + N).
// SAFETY: one position per token across every arm: an LWR3 position is in the regular book `open` (T2 / RA's reactive_open and LR1's
//   open_on_token see it); LWR3 checks open_on_token, the pre-send arms' blocks_reactive / reg_blocks_more and the blocklist's arm rule
//   (trigger buyer / listed holder / listed launcher), --max-inflight, the kill switch / profit lock, the balance. LR1 never fires on a
//   trade LWR3 picked in that tx (lwr3 on: "lr1" skip "lwr3_won"). LWR3 fills are not counted by --max-buys (LWR3_LANDED).
//   An LWR3 buy is an Lr1Pos with an id >= LW_ID_BASE (2^40): its records say "kind": "lwr3" / "lwr3probe", its probe "lwr3_probe"; it
//   uses LR1's send profile ("send_lr1") and LR1's fire / exit / land code unchanged. lr1_pair (dip76) does NOT pair LWR3 probes.
// ===================================================================================================================
use super::pslive::ps55_mh1::Kv;
use super::*;
use arbx::lwr3;
use std::collections::{BTreeMap, VecDeque};

pub const K_MODE: &str = "lwr3";
pub const K_THETA: &str = "lwr3_theta";
pub const K_SIZE: &str = "lwr3_size";
pub const K_GUARD: &str = "lwr3_guard";
pub const K_EXIT: &str = "lwr3_exit";
pub const K_FILLS: &str = "lwr3_max_fills";
pub const K_LOSS: &str = "lwr3_loss_cap";
pub const K_FEE: &str = "lwr3_fee_cap";
pub const K_PFEE: &str = "lwr3_probe_fee_cap";
pub const K_CU: &str = "lwr3_cu_price";
pub const K_MINBUY: &str = "lwr3_min_buy";
pub const K_MAXVSOL: &str = "lwr3_max_vsol";
pub const K_MINAGE: &str = "lwr3_min_age";
pub const K_GAP: &str = "lwr3_gap_slots";
pub const K_MODEL: &str = "lwr3_model";
pub const K_WAL: &str = "lwr3_wallets";
pub const K_SLIPM: &str = "lwr3_slip_mode";
pub const K_GBUYS: &str = "lwr3_gate_buys";
pub const K_GSOL: &str = "lwr3_gate_buy_sol";
pub const K_GTOL: &str = "lwr3_gate_tol";
pub const KEYS83: [&str; 4] = [K_SLIPM, K_GBUYS, K_GSOL, K_GTOL];
pub const KEYS: [&str; 16] = [K_MODE, K_THETA, K_SIZE, K_GUARD, K_EXIT, K_FILLS, K_LOSS, K_FEE, K_PFEE, K_CU, K_MINBUY, K_MAXVSOL, K_MINAGE, K_GAP, K_MODEL, K_WAL];
pub const THETA_DEF: f64 = 0.010;
pub const SIZE_DEF: u64 = 200_000_000;
pub const SIZE_MAX: u64 = 1_000_000_000;
pub const GUARD_DEF: f64 = 1.05;
pub const EXIT_DEF: u64 = 1;
pub const FILLS_DEF: u64 = 30;
pub const LOSS_DEF: u64 = 150_000_000;
pub const FEE_DEF: u64 = 100_000_000;
pub const MODEL_DEF: &str = "/root/dip/lwr3_model.json";
pub const WAL_DEF: &str = "/root/dip/lwr3_wallets.bin";
/// an LWR3 buy's id (its Lr1Pos id, its notes' key): >= 2^40, never an LR1 id
pub const LW_ID_BASE: u64 = 1 << 40;
#[inline]
pub fn is_lw(id: u64) -> bool { id >= LW_ID_BASE }
const HIST: usize = 20;

pub use super::lr1ctl::Mode;

#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    pub rule: lwr3::Rule, pub size: u64, pub guard: f64, pub exit: u64, pub max_fills: u64, pub loss_cap: u64, pub fee_cap: u64, pub probe_fee_cap: Option<u64>,
    pub cu: Option<u64>, pub model: String, pub wal: String,
    /// dip83: the position gate (None: guard = today), its buy size (lamports) and cushion
    pub gate: Option<u32>, pub gate_buys: u32, pub gate_sol: u64, pub gate_tol: f64,
}
impl Keys {
    pub fn defaults(cap: u64) -> Keys {
        Keys { rule: lwr3::Rule::default(), size: SIZE_DEF.min(cap), guard: GUARD_DEF, exit: EXIT_DEF, max_fills: FILLS_DEF, loss_cap: LOSS_DEF, fee_cap: FEE_DEF, probe_fee_cap: None,
            cu: None, model: MODEL_DEF.into(), wal: WAL_DEF.into(), gate: None, gate_buys: super::rtwinctl::GBUYS_DEF, gate_sol: super::rtwinctl::GSOL_DEF,
            gate_tol: super::rtwinctl::GTOL_DEF }
    }
    pub fn probe_cap(&self) -> u64 { self.probe_fee_cap.unwrap_or(self.fee_cap) }
    /// dip83: the dip83 keys' state (their own records)
    pub fn state83(&self) -> Vec<(&'static str, serde_json::Value)> {
        vec![(K_SLIPM, if self.gate.is_some() { "gate" } else { "guard" }.into()), (K_GBUYS, self.gate_buys.into()), (K_GSOL, sol(self.gate_sol).into()), (K_GTOL, self.gate_tol.into())]
    }
}
/// dip83: an LWR3 buy's min_out: probe = u64::MAX (as today); live with the gate = gate_min_out; else lr1ctl::min_out (today)
#[allow(clippy::too_many_arguments)]
pub fn lw_min_out(probe: bool, k: &Keys, size: u64, vsol: u64, vtok: u64, fbps: u64, cbps: u64) -> u64 {
    match (probe, k.gate) {
        (false, Some(n)) => super::rtwinctl::gate_min_out(size, vsol, vtok, fbps, cbps, n, k.gate_sol, k.gate_tol).1,
        _ => super::lr1ctl::min_out(probe, size, vsol, vtok, fbps, cbps, k.guard),
    }
}
fn sol(l: u64) -> f64 { l as f64 / 1e9 }

#[derive(Debug, PartialEq)]
pub struct Ctl {
    pub mode: Kv<Mode>, pub theta: Kv<f64>, pub size: Kv<u64>, pub guard: Kv<f64>, pub exit: Kv<u64>, pub fills: Kv<u64>, pub loss: Kv<u64>, pub fee: Kv<u64>, pub pfee: Kv<u64>,
    pub cu: Kv<u64>, pub minbuy: Kv<f64>, pub maxvsol: Kv<f64>, pub minage: Kv<u64>, pub gap: Kv<u64>, pub model: Kv<String>, pub wal: Kv<String>,
    pub slipm: Kv<bool>, pub gbuys: Kv<u32>, pub gsol: Kv<u64>, pub gtol: Kv<f64>,
    pub errs: Vec<(&'static str, String)>, pub any: bool,
}
type O<'a> = &'a serde_json::Map<String, serde_json::Value>;
fn get<'a>(o: O<'a>, k: &str) -> Option<&'a serde_json::Value> { o.get(k).filter(|x| !x.is_null()) }
fn kv<T>(o: O, k: &'static str, errs: &mut Vec<(&'static str, String)>, want: &str, f: impl Fn(&serde_json::Value) -> Option<T>) -> Kv<T> {
    match get(o, k) { None => Kv::Absent, Some(x) => match f(x) { Some(v) => Kv::Val(v), None => { errs.push((k, format!("\"{k}\": {x} ({want})"))); Kv::Bad } } }
}
fn num_in(x: &serde_json::Value, lo: f64, hi: f64) -> Option<f64> { x.as_f64().filter(|f| f.is_finite() && *f >= lo && *f <= hi) }
fn sol_in(x: &serde_json::Value, lo: f64, hi: f64) -> Option<u64> { num_in(x, lo, hi).map(|f| (f * 1e9).round() as u64) }
fn exit_of(x: &serde_json::Value) -> Option<u64> {
    let n = match x { serde_json::Value::Number(_) => x.as_u64(), serde_json::Value::String(s) => s.trim().strip_prefix("hold").unwrap_or(s.trim()).trim().parse::<u64>().ok(), _ => None };
    n.filter(|n| (1..=40).contains(n))
}
fn path_of(x: &serde_json::Value) -> Option<String> { x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from) }

/// the control file's LWR3 keys (pure). `cap`: --max-sol (lamports) when the run sends, else u64::MAX. Err: not a JSON object
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut e = Vec::new();
    let hi = SIZE_MAX.min(cap);
    let size_want = format!("SOL, above 0 and <= {}{}", hi as f64 / 1e9, if hi < SIZE_MAX { " = --max-sol" } else { "" });
    let c = Ctl {
        mode: kv(o, K_MODE, &mut e, "off | log | probe | live", |x| x.as_str().and_then(Mode::parse)),
        theta: kv(o, K_THETA, &mut e, "a score, -1..1", |x| num_in(x, -1.0, 1.0)),
        size: kv(o, K_SIZE, &mut e, &size_want, |x| x.as_f64().filter(|f| f.is_finite() && *f > 0.0).map(|f| (f * 1e9).round()).filter(|l| *l >= 1.0 && *l <= hi as f64).map(|l| l as u64)),
        guard: kv(o, K_GUARD, &mut e, "a multiple, 1.0..2.0", |x| num_in(x, 1.0, 2.0)),
        exit: kv(o, K_EXIT, &mut e, "slots after the landing: N or \"hold N\", 1..40", exit_of),
        fills: kv(o, K_FILLS, &mut e, "an integer 1..100000", |x| x.as_u64().filter(|n| (1..=100_000).contains(n))),
        loss: kv(o, K_LOSS, &mut e, "SOL, 0.001..10", |x| sol_in(x, 0.001, 10.0)),
        fee: kv(o, K_FEE, &mut e, "SOL, 0.001..10", |x| sol_in(x, 0.001, 10.0)),
        pfee: kv(o, K_PFEE, &mut e, "SOL, 0.001..10", |x| sol_in(x, 0.001, 10.0)),
        cu: kv(o, K_CU, &mut e, "micro-lamports per CU, an integer 0..100000000", |x| x.as_u64().filter(|n| *n <= 100_000_000)),
        minbuy: kv(o, K_MINBUY, &mut e, "SOL, 0.1..100 (the study's events are >= 0.1)", |x| num_in(x, 0.1, 100.0)),
        maxvsol: kv(o, K_MAXVSOL, &mut e, "SOL of virtual reserve, 30..82 (the study's events are <= 82)", |x| num_in(x, 30.0, 82.0)),
        minage: kv(o, K_MINAGE, &mut e, "slots, an integer 0..1000000", |x| x.as_u64().filter(|n| *n <= 1_000_000)),
        gap: kv(o, K_GAP, &mut e, "slots, an integer 1..100000", |x| x.as_u64().filter(|n| (1..=100_000).contains(n))),
        model: kv(o, K_MODEL, &mut e, "a file path", path_of),
        wal: kv(o, K_WAL, &mut e, "a file path", path_of),
        slipm: kv(o, K_SLIPM, &mut e, "guard | gate", |x| match x.as_str() { Some("guard") => Some(false), Some("gate") => Some(true), _ => None }),
        gbuys: kv(o, K_GBUYS, &mut e, "buys ahead, an integer 0..5", |x| x.as_u64().filter(|n| *n <= 5).map(|n| n as u32)),
        gsol: kv(o, K_GSOL, &mut e, "SOL, 0.01..20", |x| sol_in(x, 0.01, 20.0)),
        gtol: kv(o, K_GTOL, &mut e, "a share, 0..0.2", |x| num_in(x, 0.0, 0.2)),
        errs: Vec::new(), any: KEYS.iter().chain(KEYS83.iter()).any(|k| get(o, k).is_some()),
    };
    Ok(Ctl { errs: e, ..c })
}

#[derive(Debug, Clone)]
pub struct Out { pub rec: serde_json::Value, pub line: String, pub alert: Option<(&'static str, String)> }

type WalSlot = Arc<std::sync::Mutex<Option<(String, std::result::Result<lwr3::Ledger, String>, f64)>>>;

/// the arm's state (dipmode's; nothing happens while no LWR3 key was ever in the control file)
pub struct Lwr3 {
    pub can_send: bool, pub cap: u64, pub mode: Mode, pub held: bool, first_done: bool, pub k: Keys, pub used: bool,
    /// budgets: live fills, failed live-buy fees, probe fees, realized P&L and its count; the budget that sent it back
    pub fills: u64, pub fee_failed: u64, pub fee_probe: u64, pub realized: i64, pub rz_n: u64, pub latch: Option<&'static str>, pub trips: u64,
    /// counters: candidates scored, below theta, picks (selected), gap skips, would-fires, no model / no wallets; sends
    pub n_cand: u64, pub n_below: u64, pub n_sel: u64, pub n_gap: u64, pub n_would: u64, pub n_nomodel: u64, pub n_nowal: u64,
    pub sent: u64, pub failed: u64, pub not_landed: u64, pub p_sent: u64, pub p_landed: u64, pub p_not_landed: u64, pub p_impossible: u64,
    pub p_pos: Vec<i64>, pub p_next: u64,
    pub skips: BTreeMap<&'static str, u64>,
    pub ctl_changes: u64, pub ctl_errors: u64,
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub model: Option<lwr3::Model>, model_at: Option<(String, Option<std::time::SystemTime>)>, pub model_err: Option<String>,
    wal_at: Option<(String, Option<std::time::SystemTime>)>, wal_loading: bool, wal_rx: WalSlot, pub wal_err: Option<String>, pub wal_meta: Option<serde_json::Value>,
    /// the book (rows / events / ledger) and the launches of its tokens (the buy's accounts after the dip book forgot the token)
    pub book: lwr3::Book, pub launches: HashMap<Pk, Launch>,
    next_id: u64, pub hist: VecDeque<String>,
    /// feature + score ns of the last candidates (the status' p50 / p99), the tx-level time
    lat: VecDeque<u64>, pub lat_max: u64,
    /// the tap was turned on (the feed's per-tx extras); txs taken / missing their extras
    pub tap: bool, pub tx_taken: u64, pub tx_missing: u64,
    pub trigs: Vec<lwr3::Trig>,
}

impl Lwr3 {
    pub fn new(can_send: bool, cap: u64, ctl: Option<String>) -> Lwr3 {
        Lwr3 { can_send, cap, mode: Mode::Off, held: false, first_done: false, k: Keys::defaults(cap), used: false, fills: 0, fee_failed: 0, fee_probe: 0, realized: 0, rz_n: 0,
            latch: None, trips: 0, n_cand: 0, n_below: 0, n_sel: 0, n_gap: 0, n_would: 0, n_nomodel: 0, n_nowal: 0, sent: 0, failed: 0, not_landed: 0, p_sent: 0, p_landed: 0,
            p_not_landed: 0, p_impossible: 0, p_pos: Vec::new(), p_next: 0, skips: BTreeMap::new(), ctl_changes: 0, ctl_errors: 0, ctl: ctl.map(|p| (p, None, Instant::now())),
            model: None, model_at: None, model_err: None, wal_at: None, wal_loading: false, wal_rx: Arc::new(std::sync::Mutex::new(None)), wal_err: None, wal_meta: None,
            book: lwr3::Book::new(), launches: HashMap::new(), next_id: LW_ID_BASE, hist: VecDeque::new(), lat: VecDeque::new(), lat_max: 0, tap: false, tx_taken: 0, tx_missing: 0,
            trigs: Vec::new() }
    }
    #[inline]
    pub fn on(&self) -> bool { self.mode != Mode::Off }
    pub fn live(&self) -> bool { self.mode == Mode::Live }
    pub fn probe(&self) -> bool { self.mode == Mode::Probe }
    pub fn next_id(&mut self) -> u64 { self.next_id += 1; self.next_id }
    pub fn skip(&mut self, why: &'static str) { *self.skips.entry(why).or_default() += 1; }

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

    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let k = &self.k;
        vec![(K_MODE, self.mode.s().into()), (K_THETA, k.rule.theta.into()), (K_SIZE, sol(k.size).into()), (K_GUARD, k.guard.into()), (K_EXIT, k.exit.into()),
            (K_FILLS, k.max_fills.into()), (K_LOSS, sol(k.loss_cap).into()), (K_FEE, sol(k.fee_cap).into()), (K_PFEE, k.probe_fee_cap.map(sol).into()), (K_CU, k.cu.into()),
            (K_MINBUY, k.rule.min_buy.into()), (K_MAXVSOL, k.rule.max_vsol.into()), (K_MINAGE, k.rule.min_age.into()), (K_GAP, k.rule.gap.into()),
            (K_MODEL, k.model.clone().into()), (K_WAL, k.wal.clone().into())]
    }

    /// the control file's LWR3 keys (`got`: ctl_parse of the file; a missing file = "{}")
    pub fn apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) -> Vec<Out> {
        let mut out = Vec::new();
        let Ok(c) = got else { return out };
        let first = !self.first_done;
        self.first_done = true;
        let now = arbx::feeds::clock::now_ns();
        if c.any { self.used = true; }
        for (k, e) in &c.errs {
            self.ctl_errors += 1;
            let tag = if KEYS83.contains(k) { "dip83" } else { "dip77" };
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, tag: true, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES {tag}: \"{k}\" REFUSED ({e}): the old value stays"), alert: None });
        }
        let was = self.state();
        let was83 = self.k.state83();
        let was_mode = self.mode;
        let mut want = match c.mode { Kv::Absent => Mode::Off, Kv::Val(m) => m, Kv::Bad => self.mode };
        match c.mode {
            Kv::Val(m) if m.sends() => { if first { self.held = true; } if self.held { want = Mode::Log; } }
            Kv::Bad => {}
            _ => self.held = false,
        }
        if first && matches!(c.mode, Kv::Val(m) if m.sends()) {
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_MODE, "err": "held", "kept": "log", "path": path, "dip77": true, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip77: \"{K_MODE}\": {} HELD at log: it was in the control file when the run started (write \"log\", then \"probe\" / \"live\")",
                    match c.mode { Kv::Val(m) => format!("\"{}\"", m.s()), _ => String::new() }), alert: None });
        }
        if want.sends() && !self.can_send {
            self.ctl_errors += 1;
            let e = "the run does not send (started without --live / the FAST path): probe and live are refused";
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_MODE, "err": e, "kept": "log", "path": path, "dip77": true, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip77: \"{K_MODE}\": \"{}\" REFUSED ({e}): log", want.s()), alert: None });
            want = Mode::Log;
        }
        self.mode = want;
        let d = Keys::defaults(self.cap);
        fn pick<T: Clone>(v: &Kv<T>, def: T, old: T) -> T { match v { Kv::Absent => def, Kv::Val(x) => x.clone(), Kv::Bad => old } }
        let k = self.k.clone();
        self.k = Keys {
            rule: lwr3::Rule { theta: pick(&c.theta, d.rule.theta, k.rule.theta), min_buy: pick(&c.minbuy, d.rule.min_buy, k.rule.min_buy), max_vsol: pick(&c.maxvsol, d.rule.max_vsol, k.rule.max_vsol),
                min_age: pick(&c.minage, d.rule.min_age, k.rule.min_age), gap: pick(&c.gap, d.rule.gap, k.rule.gap) },
            size: pick(&c.size, d.size, k.size), guard: pick(&c.guard, d.guard, k.guard), exit: pick(&c.exit, d.exit, k.exit),
            max_fills: pick(&c.fills, d.max_fills, k.max_fills), loss_cap: pick(&c.loss, d.loss_cap, k.loss_cap), fee_cap: pick(&c.fee, d.fee_cap, k.fee_cap),
            probe_fee_cap: match &c.pfee { Kv::Absent => None, Kv::Val(x) => Some(*x), Kv::Bad => k.probe_fee_cap },
            cu: match &c.cu { Kv::Absent => None, Kv::Val(x) => Some(*x), Kv::Bad => k.cu },
            model: pick(&c.model, d.model.clone(), k.model.clone()), wal: pick(&c.wal, d.wal.clone(), k.wal.clone()),
            gate_buys: pick(&c.gbuys, d.gate_buys, k.gate_buys), gate_sol: pick(&c.gsol, d.gate_sol, k.gate_sol), gate_tol: pick(&c.gtol, d.gate_tol, k.gate_tol),
            gate: None,
        };
        let on = match &c.slipm { Kv::Absent => false, Kv::Val(g) => *g, Kv::Bad => k.gate.is_some() };
        self.k.gate = on.then_some(self.k.gate_buys);
        // dip83: its keys' change: its own record (the dip77 record stays dip82c's)
        let now83 = self.k.state83();
        let ch83: Vec<usize> = (0..now83.len()).filter(|i| was83[*i].1 != now83[*i].1).collect();
        if !ch83.is_empty() {
            self.ctl_changes += 1;
            let obj = |s: &[(&'static str, serde_json::Value)]| serde_json::Value::Object(ch83.iter().map(|i| (s[*i].0.to_string(), s[*i].1.clone())).collect());
            let what = ch83.iter().map(|i| format!("{} {} -> {}", was83[*i].0, was83[*i].1, now83[*i].1)).collect::<Vec<_>>().join(", ");
            self.note_hist(&what);
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip83": obj(&now83), "was": {"dip83": obj(&was83)}, "path": path, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip83: {what} ({path})"), alert: None });
        }
        // off: the book and the launches go (a later log starts from the next create); the ledger is kept with the book's state
        if self.mode == Mode::Off && was_mode != Mode::Off { let led = self.book.led.take(); self.book = lwr3::Book::new(); if let Some(l) = led { self.book.set_ledger(l); } self.launches.clear(); }
        let now_s = self.state();
        let ch: Vec<usize> = (0..now_s.len()).filter(|i| was[*i].1 != now_s[*i].1).collect();
        if !ch.is_empty() {
            self.ctl_changes += 1;
            let obj = |s: &[(&'static str, serde_json::Value)]| serde_json::Value::Object(ch.iter().map(|i| (s[*i].0.to_string(), s[*i].1.clone())).collect());
            let what = ch.iter().map(|i| format!("{} {} -> {}", was[*i].0, was[*i].1, now_s[*i].1)).collect::<Vec<_>>().join(", ");
            self.note_hist(&what);
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip77": obj(&now_s), "was": {"dip77": obj(&was)}, "path": path, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip77: {what} ({path}){}", match (was_mode, self.mode) {
                    (a, b) if a == b => String::new(),
                    (_, Mode::Live) => format!(" | LWR3 LIVE: every pick that passes the live checks is SENT through the regular live buy path at {:.3} SOL, guard x{}, exit {} slot(s) after landing; budgets: fills {}/{}, failed-buy fees {:.4}/{:.4} SOL, realized {:+.4} (cap -{:.4})",
                        sol(self.k.size), self.k.guard, self.k.exit, self.fills, self.k.max_fills, sol(self.fee_failed), sol(self.k.fee_cap), self.realized as f64 / 1e9, sol(self.k.loss_cap)),
                    (_, Mode::Probe) => format!(" | LWR3 PROBE: every would-fire sends a can-never-fill buy (min_out u64::MAX) through the regular live buy path at {:.3} SOL; probe fees {:.4}/{:.4} SOL",
                        sol(self.k.size), sol(self.fee_probe), sol(self.k.probe_cap())),
                    (_, Mode::Log) => " | LWR3 LOG: the book follows every create from now; picks and decisions recorded; nothing sent".to_string(),
                    (_, Mode::Off) => " | LWR3 OFF: nothing of LWR3 runs (an open LWR3 position finishes its exit)".to_string(),
                }), alert: None });
        }
        if self.mode.sends() && !was_mode.sends() { self.latch = None; }
        out.extend(self.budget_check());
        out
    }

    fn note_hist(&mut self, what: &str) {
        let s = arbx::feeds::clock::now_ns() / 1_000_000_000;
        self.hist.push_back(format!("{:02}:{:02}:{:02}Z {what}", (s / 3600) % 24, (s / 60) % 60, s % 60));
        while self.hist.len() > HIST { self.hist.pop_front(); }
    }

    pub fn budget_check(&mut self) -> Vec<Out> {
        let Some((why, what)) = self.budget_hit() else { return Vec::new() };
        let from = self.mode;
        self.latch = Some(why); self.trips += 1; self.held = true; self.mode = Mode::Log; self.ctl_changes += 1;
        self.note_hist(&format!("lwr3 \"{}\" -> \"log\" (budget {why})", from.s()));
        let now = arbx::feeds::clock::now_ns();
        vec![
            Out { rec: serde_json::json!({"ev": "lwr3_budget", "budget": why, "what": what, "mode": from.s(), "fills": self.fills, "fee_failed": self.fee_failed, "fee_probe": self.fee_probe,
                    "realized": self.realized, "limits": {K_FILLS: self.k.max_fills, K_FEE: sol(self.k.fee_cap), K_PFEE: sol(self.k.probe_cap()), K_LOSS: sol(self.k.loss_cap)}, "t": now}),
                  line: format!("  LWR3 BUDGET REACHED ({why}: {what}): LWR3 goes back to LOG by itself; an open LWR3 position finishes its exit. To continue: raise that budget's key, write \"{K_MODE}\": \"log\", then \"{}\"", from.s()),
                  alert: Some((why, what)) },
            Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip77": {K_MODE: "log"}, "was": {"dip77": {K_MODE: from.s()}}, "budget": why, "path": serde_json::Value::Null, "t": now}),
                  line: format!("  PRESEND LIVE LEDGER MODES dip77: {K_MODE} \"{}\" -> \"log\" (budget {why})", from.s()), alert: None },
        ]
    }
    pub fn on_fill(&mut self) -> Vec<Out> { self.fills += 1; self.budget_check() }
    pub fn on_failed(&mut self, fee: u64) -> Vec<Out> { self.failed += 1; self.fee_failed += fee; self.budget_check() }
    pub fn on_probe_land(&mut self, fee: u64, pos: Option<i64>, later_slot: bool) -> Vec<Out> {
        self.p_landed += 1; self.fee_probe += fee;
        if later_slot { self.p_next += 1; } else if let Some(p) = pos { self.p_pos.push(p); }
        self.budget_check()
    }
    pub fn on_realized(&mut self, pnl: i64) -> Vec<Out> { self.realized += pnl; self.rz_n += 1; self.budget_check() }

    /// the control file (every ~10 s on its mtime; `force`: now) and, while LWR3 is on, the model / wallet files (on their mtimes)
    pub fn check(&mut self, force: bool) -> Vec<Out> {
        let Some((path, mt0, at)) = self.ctl.clone() else { return Vec::new() };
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

    /// the model (read here: ~1 MB) and the wallet preload (its own loader thread: ~90 MB) when their path or mtime changed
    pub fn files(&mut self) -> Vec<Out> {
        let mut out = Vec::new();
        let now = arbx::feeds::clock::now_ns();
        let p = self.k.model.clone();
        let mt = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
        if !self.model_at.as_ref().is_some_and(|(q, m)| *q == p && *m == mt) {
            self.model_at = Some((p.clone(), mt));
            match std::fs::read(&p).map_err(|e| format!("read: {e}")).and_then(|b| lwr3::Model::from_bytes(&b)) {
                Ok(m) => {
                    let meta = m.meta.clone();
                    self.model = Some(m); self.model_err = None;
                    out.push(Out { rec: serde_json::json!({"ev": "lwr3_model", "ok": true, "path": p, "meta": meta, "err": null, "t": now}), line: format!("  LWR3 MODEL loaded: {p} ({meta})"), alert: None });
                }
                Err(e) => {
                    self.model_err = Some(e.clone());
                    let kept = self.model.as_ref().map(|m| m.id.clone());
                    out.push(Out { rec: serde_json::json!({"ev": "lwr3_model", "ok": false, "path": p, "meta": null, "err": e, "in_use": kept, "t": now}),
                        line: format!("  LWR3 MODEL NOT loaded ({p}: {e}): {}", match &kept { Some(id) => format!("the old one stays ({id})"), None => "NONE in use: no pick (why_not no_model)".into() }), alert: None });
                }
            }
        }
        out.extend(self.wal_files());
        out
    }
    fn wal_files(&mut self) -> Vec<Out> {
        let mut out = if self.wal_loading { self.wal_take() } else { Vec::new() };
        if self.wal_loading { return out; }
        let p = self.k.wal.clone();
        let mt = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
        if self.wal_at.as_ref().is_some_and(|(q, m)| *q == p && *m == mt) { return out; }
        self.wal_at = Some((p.clone(), mt));
        self.wal_loading = true;
        let slot = self.wal_rx.clone();
        let spawned = std::thread::Builder::new().name("lwr3-wallets".into()).spawn(move || {
            let t0 = Instant::now();
            let r = std::fs::read(&p).map_err(|e| format!("read: {e}")).and_then(|b| lwr3::Ledger::from_bytes(&b));
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((p, r, t0.elapsed().as_secs_f64()));
        });
        if spawned.is_err() { self.wal_loading = false; self.wal_at = None; }
        out.extend(if self.wal_loading { self.wal_take() } else { Vec::new() });
        out
    }
    pub fn wal_loading_now(&self) -> bool { self.wal_loading }
    /// a finished preload load: into the book (our resolved events it does not hold are kept), the tip accounts to the feed's tap
    pub fn wal_take(&mut self) -> Vec<Out> {
        let Some((path, r, secs)) = self.wal_rx.lock().unwrap_or_else(|e| e.into_inner()).take() else { return Vec::new() };
        self.wal_loading = false;
        let now = arbx::feeds::clock::now_ns();
        if self.k.wal != path { self.wal_at = None; return Vec::new(); }
        match r {
            Ok(l) => {
                let meta = l.meta.clone();
                let today = lwr3::pday(now as f64 / 1e9);
                let stale = today - l.day;
                // the feed's LWR3 tap (once per process: the tip accounts of the first preload)
                if !self.tap { arbx::feeds::lw3_on(l.tips.clone()); self.tap = true; }
                // the old table (~130 MB) is freed on its own thread, never in the event loop
                if let Some(old) = self.book.set_ledger(l) { let _ = std::thread::Builder::new().name("lwr3-free".into()).spawn(move || drop(old)); }
                self.wal_err = None; self.wal_meta = Some(meta.clone());
                vec![Out { rec: serde_json::json!({"ev": "lwr3_wallets", "ok": true, "path": path, "meta": meta, "load_s": secs, "days_old": stale, "err": null, "t": now}),
                    line: format!("  LWR3 WALLET PRELOAD loaded: {path} ({meta}) in {secs:.1} s{}", if stale > 0 { format!(" | WARNING: built for a day {stale} day(s) before today (PKT): rebuild it") } else { String::new() }), alert: None }]
            }
            Err(e) => {
                self.wal_err = Some(e.clone());
                let kept = self.book.led.as_ref().map(|l| l.id.clone());
                vec![Out { rec: serde_json::json!({"ev": "lwr3_wallets", "ok": false, "path": path, "meta": null, "err": e, "in_use": kept, "t": now}),
                    line: format!("  LWR3 WALLET PRELOAD NOT loaded ({path}: {e}): {}", match &kept { Some(id) => format!("the old one stays ({id})"), None => "NONE in use: no pick (why_not no_wallets)".into() }), alert: None }]
            }
        }
    }

    /// the tap turned on without a preload (the book then takes the creates; the tips come with the first preload)
    pub fn ensure_tap(&mut self) { if !self.tap && self.on() { arbx::feeds::lw3_on(Vec::new()); self.tap = true; } }

    pub fn note_lat(&mut self, ns: u64) {
        if self.lat.len() >= 4096 { self.lat.pop_front(); }
        self.lat.push_back(ns);
        self.lat_max = self.lat_max.max(ns);
    }
    pub fn lat_q(&self) -> Option<(u64, u64)> {
        if self.lat.is_empty() { return None; }
        let mut v: Vec<u64> = self.lat.iter().copied().collect(); v.sort_unstable();
        let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
        Some((at(0.5), at(0.99)))
    }
    pub fn probe_q(&self) -> Option<(i64, i64, i64)> {
        if self.p_pos.is_empty() { return None; }
        let mut v = self.p_pos.clone(); v.sort_unstable();
        let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
        Some((at(0.25), at(0.5), at(0.75)))
    }

    /// the 60 s status line's part ("" until an LWR3 key was in the control file)
    pub fn line(&self) -> String {
        if !self.used { return String::new(); }
        let k = &self.k;
        let l = self.book.led.as_ref();
        format!(" | LWR3 {}{}: tokens {} candidates {} below {} picks {} gap {} would-fire {} (no model {} no wallets {}) | probes sent {} landed {} not landed {} pos p25/p50/p75 {} next slot {} | live sent {} fills {} failed {} not landed {} | budgets: fills {}/{}, failed-buy fees {:.4}/{:.4}, probe fees {:.4}/{:.4} SOL, realized {:+.4} (cap -{:.4}, {} results){} | feat+score us p50/p99/max {} | keys theta {} size {:.3} guard {} exit {} buy>={} vsol<={} age>={} gap {} cu {} | model {} wallets {}{}{}",
            self.mode.s().to_uppercase(), if self.held && !self.mode.sends() { " (probe/live HELD)" } else { "" }, self.book.len(), self.n_cand, self.n_below, self.n_sel, self.n_gap, self.n_would,
            self.n_nomodel, self.n_nowal, self.p_sent, self.p_landed, self.p_not_landed, self.probe_q().map_or("-".to_string(), |(a, b, c)| format!("+{a}/+{b}/+{c}")), self.p_next,
            self.sent, self.fills, self.failed, self.not_landed, self.fills, k.max_fills, sol(self.fee_failed), sol(k.fee_cap), sol(self.fee_probe), sol(k.probe_cap()), self.realized as f64 / 1e9,
            sol(k.loss_cap), self.rz_n, self.latch.map(|l| format!(" | BUDGET REACHED: {l}")).unwrap_or_default(),
            self.lat_q().map_or("-".to_string(), |(a, b)| format!("{:.1}/{:.1}/{:.1}", a as f64 / 1e3, b as f64 / 1e3, self.lat_max as f64 / 1e3)),
            k.rule.theta, sol(k.size), k.guard, k.exit, k.rule.min_buy, k.rule.max_vsol, k.rule.min_age, k.rule.gap, k.cu.map_or("-".to_string(), |c| c.to_string()),
            self.model.as_ref().map_or("NONE".to_string(), |m| m.id.clone()),
            l.map_or("NONE".to_string(), |l| format!("{} (day {}, {}w, rolls {}, own {}, late {})", l.id, l.day, l.map.len(), l.rolls, l.own.len(), l.late)),
            if self.tx_missing > 0 { format!(" | tap txs {} missing {}", self.tx_taken, self.tx_missing) } else { String::new() },
            if self.skips.is_empty() { String::new() } else { format!(" | skips {{{}}}", self.skips.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")) })
    }

    /// run_end's part "dip77_lwr3" (None until an LWR3 key was in the control file)
    pub fn json(&self) -> Option<serde_json::Value> {
        let l = self.book.led.as_ref();
        self.used.then(|| serde_json::json!({"mode": self.mode.s(), "held": self.held, "keys": serde_json::Value::Object(self.state().into_iter().map(|(k, v)| (k.to_string(), v)).collect()),
            "candidates": self.n_cand, "below_theta": self.n_below, "picks": self.n_sel, "gap": self.n_gap, "would_fire": self.n_would, "no_model": self.n_nomodel, "no_wallets": self.n_nowal,
            "skips": self.skips, "book": format!("{:?}", self.book.st), "tokens": self.book.len(),
            "probe": {"sent": self.p_sent, "landed": self.p_landed, "not_landed": self.p_not_landed, "impossible_fills": self.p_impossible, "next_slot": self.p_next, "pos_q": self.probe_q(), "fees": self.fee_probe},
            "live": {"sent": self.sent, "fills": self.fills, "failed": self.failed, "not_landed": self.not_landed, "fee_failed": self.fee_failed, "realized": self.realized, "realized_n": self.rz_n},
            "latch": self.latch, "trips": self.trips, "ctl_changes": self.ctl_changes, "ctl_errors": self.ctl_errors, "hist": self.hist,
            "feat_score_ns": {"p50_p99": self.lat_q(), "max": self.lat_max}, "tap": {"on": self.tap, "taken": self.tx_taken, "missing": self.tx_missing},
            "model": self.model.as_ref().map(|m| m.meta.clone()), "model_err": self.model_err, "wallets": self.wal_meta, "wallets_err": self.wal_err,
            "ledger": l.map(|l| serde_json::json!({"day": l.day, "rolls": l.rolls, "rolled_events": l.rolled_events, "late": l.late, "own": l.own.len(), "wallets": l.map.len()}))}))
    }
}

// ---- the run's --max-buys: LWR3 fills are not counted ----------------------------------------------------------------------------
pub static LWR3_LANDED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

// ---- the realized P&L of the LWR3 positions (spawn_realized_x's chain read reports here) -----------------------------------------
static RZ_ON: AtomicBool = AtomicBool::new(false);
#[allow(clippy::type_complexity)]
static RZ: std::sync::Mutex<(Vec<Pk>, Vec<(Pk, i64, &'static str)>)> = std::sync::Mutex::new((Vec::new(), Vec::new()));
pub fn rz_watch(mint: Pk) { RZ_ON.store(true, Ordering::SeqCst); RZ.lock().unwrap().0.push(mint); }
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

/// LR1's why_not names in LWR3's records
pub fn why_name(w: &'static str) -> &'static str {
    match w { "lr1_blocklist" => "lwr3_blocklist", "lr1_fills_pending" => "lwr3_fills_pending", "lr1_size_cap" => "lwr3_size_cap", x => x }
}
fn f32v(v: f32) -> serde_json::Value { lwr3_f32j(v) }
fn lwr3_f32j(v: f32) -> serde_json::Value { if v.is_finite() { v.to_string().parse::<f64>().map(serde_json::Value::from).unwrap_or(serde_json::Value::Null) } else { serde_json::Value::Null } }

/// ONE EXECUTED OK TX into the book (its creates first: the caller), its picks -> the live checks / the send / the records. Returns the
/// mints LWR3 would fire on in this tx (LR1 never fires on them in this tx)
/// dip80: `rt` = the reactive twin test (rtwin.rs): after LWR3's own decision on a pick, its twins (nothing while the test is off)
pub(super) fn on_tx(l: &mut Lwr3, lw: &lwr3::LwTx, cx: &super::lr1ctl::TrigCx, open: &mut HashMap<Pk, LivePos>, pend: &mut Vec<Pend>, log: &DipLog, rt: &mut super::rtwin::Rtwin) -> Vec<Pk> {
    let mut trigs = std::mem::take(&mut l.trigs);
    trigs.clear();
    let t = cx.a.t_rx as f64 / 1e9;
    l.book.on_tx(cx.a.slot, cx.idx, t, lw, l.model.as_ref(), &l.k.rule, false, &mut trigs);
    let mut won = Vec::new();
    for tr in &trigs {
        l.n_cand += 1;
        l.note_lat(tr.ns);
        match tr.why {
            Some("no_model") => { l.n_nomodel += 1; continue; }
            Some("no_wallets") => { l.n_nowal += 1; continue; }
            Some("below_theta") => { l.n_below += 1; continue; }
            _ => {}
        }
        l.n_sel += 1;
        if !tr.accepted { l.n_gap += 1; }
        if on_pick(l, tr, cx, open, pend, log, rt) { won.push(tr.mint); }
    }
    l.trigs = trigs;
    won
}

/// one PICK (score >= theta; `accepted` false = within the gap): the live checks on the real state, the send (probe / live), the record.
/// true: a would-fire (LR1 stands down on this trade)
fn on_pick(l: &mut Lwr3, tr: &lwr3::Trig, cx: &super::lr1ctl::TrigCx, open: &mut HashMap<Pk, LivePos>, pend: &mut Vec<Pend>, log: &DipLog, rt: &mut super::rtwin::Rtwin) -> bool {
    use super::lr1ctl::{live_why, min_out, send_kind, Chk};
    let t_d0 = arbx::feeds::clock::now_ns();
    let tid = l.next_id();
    let mint = tr.mint;
    let (fan, meta) = lat::buy_paths(cx.path, ALSO_PATH.get(), Some(cx.a.slot));
    let size = l.k.size;
    // dip83: the position gate when lwr3_slip_mode is "gate" (absent: min_out exactly as before)
    let mo = if l.k.gate.is_some() { lw_min_out(l.probe(), &l.k, size, tr.vsol, tr.vtok, tr.fbps, tr.cbps) } else { min_out(l.probe(), size, tr.vsol, tr.vtok, tr.fbps, tr.cbps, l.k.guard) };
    let launch = cx.toks.get(&mint).and_then(|tk| tk.launch.clone()).or_else(|| l.launches.get(&mint).cloned());
    let lw_inflight = open.values().filter(|p| p.lr1.is_some_and(|x| is_lw(x.id) && !x.probe) && p.land.is_none()).count() as u64;
    let chk = Chk { verdict: (!tr.accepted).then_some("gap"), taken: false,
        launch: launch.as_ref().map(|x| (x.is_create_v2, x.is_vanilla() || (cx.allow_holder && x.is_holder_reward && !x.is_mayhem && !x.is_cashback && x.creator_fee_bps == 0))),
        near_on: false, near: true, skip_client: cx.skip_clients.is_some_and(|c| shredfire::client_in(c, &meta.client)), no_fire: DIP_NO_FIRE.load(Ordering::Relaxed),
        open_on_token: open.contains_key(&mint), open_n: open.len(), max_inflight: cx.max_inflight,
        blocks: cx.pslive.and_then(|p| p.blocks_reactive(&mint)), more: cx.pslive.and_then(|p| p.reg_blocks_more(&mint)),
        blocklisted: cx.pslive.is_some_and(|p| p.reg_blocklisted(&mint, &tr.user)), paused: KS_PAUSE.load(Ordering::Relaxed) || FIRE_PAUSE.load(Ordering::Relaxed),
        bal: ACCT.bal.load(Ordering::SeqCst), reserved: ACCT.reserved.load(Ordering::SeqCst), size, live: l.live(), fills: l.fills, inflight: lw_inflight, max_fills: l.k.max_fills,
        cap: l.cap, sends: l.mode.sends(), can_fire: cx.env.is_some() };
    let why = live_why(&chk).map(why_name);
    let would = why.is_none();
    if would { l.n_would += 1; } else if tr.accepted { l.skip(why.unwrap_or("?")); }
    let mut sent: Option<&'static str> = None;
    let mut fire_err = false;
    if let (Some(probe), Some(env), Some(launch)) = (send_kind(would, l.mode), cx.env, launch.clone()) {
        let lp = Lr1Pos { probe, id: tid, hold: l.k.exit, cu: l.k.cu, logged: false, land: None, mid: None };
        let rq = FireReq { a: cx.a, idx: cx.idx, mint, launch, sig: cx.sig, min_out: mo, spend: size, fan: fan.clone(), meta: meta.clone(), keys: cx.toks.get(&mint).and_then(|tk| tk.keys),
            lat: [cx.t_loop, t_d0.saturating_sub(tr.ns), t_d0], score: tr.score.unwrap_or(f64::NAN), vsol: tr.vsol, vtok: tr.vtok, dev: false, reg: false, lr1: Some(lp),
            line: FireLine::Lwr3 { score: tr.score.unwrap_or(f64::NAN), sol: tr.sol, age: tr.age, probe }, twin: None };
        match fire_exec(env, rq, open, pend) {
            Ok(_) => { if probe { l.p_sent += 1; sent = Some("probe"); } else { l.sent += 1; sent = Some("live"); } }
            Err(()) => { fire_err = true; l.skip("prepare_failed"); super::lr1ctl::note_drop(tid); }
        }
    }
    let now = arbx::feeds::clock::now_ns();
    log.w(serde_json::json!({"ev": "lwr3_decision", "id": tid, "mint": b58(&mint), "sig": cx.sig, "slot": cx.a.slot, "idx": cx.idx, "j": tr.j, "t": cx.a.t_rx, "user": b58(&tr.user),
        "sol": tr.sol, "qa": tr.qa, "vsol": tr.vsol, "vtok": tr.vtok, "age": tr.age, "ntr": tr.ntr, "score": tr.score, "theta": l.k.rule.theta, "accepted": tr.accepted,
        "mode": l.mode.s(), "would_fire": would, "why_not": if fire_err { Some("prepare_failed") } else { why }, "sent": sent, "size": size,
        "min_out": if l.mode.sends() || l.mode == Mode::Log { Some(mo) } else { None }, "leader": meta.leader, "client": meta.client, "route": meta.route,
        "feat_score_us": tr.ns as f64 / 1e3, "dec_us": (now as i64 - cx.a.t_rx as i64) as f64 / 1e3, "model": l.model.as_ref().map(|m| m.id.clone()),
        "wallets": l.book.led.as_ref().map(|w| w.id.clone()), "ledger_day": l.book.led.as_ref().map(|w| w.day), "x": tr.x.iter().map(|v| f32v(*v)).collect::<Vec<_>>()}));
    // dip83: with the gate on, its min_out (also in probe / log: the landed probe's position is scored against it); nothing without the key
    if let Some(n) = l.k.gate {
        let g = super::rtwinctl::gate_min_out(size, tr.vsol, tr.vtok, tr.fbps, tr.cbps, n, l.k.gate_sol, l.k.gate_tol);
        log.w(serde_json::json!({"ev": "lwr3_gate", "id": tid, "mint": b58(&mint), "slot": cx.a.slot, "idx": cx.idx, "mode": l.mode.s(), "gate_buys": n,
            "gate_buy_sol": l.k.gate_sol as f64 / 1e9, "gate_tol": l.k.gate_tol, "quote_gate": g.0, "gate_min_out": g.1, "min_out_sent": if sent.is_some() { Some(mo) } else { None }, "t": now}));
    }
    // dip80: the reactive twin test on this pick (its own wallet, gate and records; nothing while it is off). The trading wallet's state on
    // the token (a position LWR3 just opened, a pre-send arm's) keeps the twins off it
    if rt.on() {
        let base = super::rtwinctl::Gate { accepted: tr.accepted, launch: chk.launch, skip_client: chk.skip_client, no_fire: chk.no_fire, paused: chk.paused,
            blocklisted: chk.blocklisted, main_on_token: if open.contains_key(&mint) { Some("main_open") } else { chk.blocks.or(chk.more) }, can_fire: cx.env.is_some(),
            ..Default::default() };
        super::rtwin::on_pick(rt, super::rtwin::PickCx { lwr3_id: tid, mint, launch, trig_user: tr.user, trig_sol: tr.sol, vsol: tr.vsol, vtok: tr.vtok, fbps: tr.fbps,
            cbps: tr.cbps, base, cx }, pend, log);
    }
    would
}
