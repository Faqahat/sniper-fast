// =====================================================================================================================
// dip63 PF1 CONTROL (the lr1ctl.rs pattern; DESIGN.md 7.4, INTERFACES.md 3 / 4): the hot keys of the ledger control file
// (--presend-live-ledger-control; re-read every ~10 s on its mtime), the model / payer table files (re-read on their mtimes, parsed on a
// loader thread: the main loop never parses them), the budgets. NO PF1 KEY IN THE FILE = dip63 part 2: nothing of PF1 runs (no record,
// no line, no state). Absent key = its default. A bad value: the old value stays + presend_live_ledger_mode {ok: false, key, err,
// dip63: true} + "PRESEND LIVE LEDGER MODES dip63: "<key>" REFUSED (<why>): the old value stays". A change: one presend_live_ledger_mode
// {ok: true, dip63: {..new}, was: {dip63: {..old}}} + one line "PRESEND LIVE LEDGER MODES dip63: <key> <old> -> <new>, ... (<path>) | <meaning>".
//   "pf1": "off" | "log" | "paper" | "live"    absent = off.
//        log:   every create on the executed feed scored -> pf1_decision (score, tau, would_arm / why not); nothing sent
//        paper: log + a PAPER window per would-arm that passes the live gates: the creator's first sell, the paper rows -> pf1_paper
//        live:  paper + a REAL window (the pre-send sender: send_pf1 base or a profile) per arm; budgets below.
//        A "live" in the file at the run's FIRST read is HELD at log (`"pf1" is HELD (present at the first read)`) until the key reads
//        something else (write "log" or "paper", then "live"); the same after a budget sent it back.
//   "pf1_size": SOL                  0.001 .. 2 and <= --max-sol when the run sends; absent 0.05
//   "pf1_k": N                       tries per armed slot when send_pf1 is base (1..64); absent 12
//   "pf1_model" / "pf1_payers": FILE absent /root/dip/pf1_model.json / /root/dip/pf1_payers.json
//   "pf1_tau": x                     -50..50; absent = the model file's tau (arm when raw >= tau)
//   "pf1_min_dev": SOL               0..100; absent 1.0 (the create tx's dev buy)
//   "pf1_max_windows": N             PF1 windows open at a time (paper / live; 1..16); absent 2
//   "pf1_after_sell": N              slots after the creator's first sell the window still tries (0..20); absent 2
//   "pf1_window_slots": N            a window's slots after the create, at most (1..200); absent 60
//   "pf1_drop": x                    the price limit's drop from the latest price (limit_min_out; 0.001..0.5); absent 0.075
//   "pf1_exit": N | "hold N"         the sell N slots after the landing slot (1..40); absent 1
//   "pf1_payers_max_age_s": N        no arm when now - built_unix or now - last_unix of the payer table exceeds it (30..86400); absent 600
//   "pf1_max_fills": N               lifetime budget, live PF1 fills (1..100000); absent 400
//   "pf1_loss_cap": SOL              lifetime budget, realized loss of the live PF1 positions (0.001..100); absent 0.25
//   "pf1_fee_cap_day": SOL           budget per UTC day, failed PF1 tries + setup / close txs (0.001..100); absent 0.80
//   "pf1_fee_cap": SOL               lifetime budget, the same fees (0.001..1000); absent 2.5
//   A budget reached (live only) -> PF1 goes back to LOG by itself: pf1_budget + a ledger-mode record with "budget" + the line
//   "PF1 BUDGET REACHED (<why>: <what>) ..." + Telegram; open PF1 positions finish their exit. To continue: raise that budget's key,
//   write "pf1": "log", then "live".
// FILES: record pf1_files {which: model | payers, ok, path, meta, err, in_use}; a bad file keeps the old one; the payer table's lines only
//   on its first load, a failure and a recovery (its records every load); the model's every time.
// =====================================================================================================================
use super::ps55_mh1::Kv;
use super::*;
use arbx::pf1;
use std::collections::VecDeque;

pub const K_MODE: &str = "pf1";
pub const K_SIZE: &str = "pf1_size";
pub const K_K: &str = "pf1_k";
pub const K_MODEL: &str = "pf1_model";
pub const K_PAYERS: &str = "pf1_payers";
pub const K_TAU: &str = "pf1_tau";
pub const K_MINDEV: &str = "pf1_min_dev";
pub const K_MAXW: &str = "pf1_max_windows";
pub const K_AFTER: &str = "pf1_after_sell";
pub const K_WIN: &str = "pf1_window_slots";
pub const K_DROP: &str = "pf1_drop";
pub const K_EXIT: &str = "pf1_exit";
pub const K_AGE: &str = "pf1_payers_max_age_s";
pub const K_FILLS: &str = "pf1_max_fills";
pub const K_LOSS: &str = "pf1_loss_cap";
pub const K_FEED: &str = "pf1_fee_cap_day";
pub const K_FEE: &str = "pf1_fee_cap";
pub const KEYS: [&str; 17] = [K_MODE, K_SIZE, K_K, K_MODEL, K_PAYERS, K_TAU, K_MINDEV, K_MAXW, K_AFTER, K_WIN, K_DROP, K_EXIT, K_AGE, K_FILLS, K_LOSS, K_FEED, K_FEE];
pub const SIZE_DEF: u64 = 50_000_000;
pub const SIZE_MIN: u64 = 1_000_000;
pub const SIZE_MAX: u64 = 2_000_000_000;
pub const MODEL_DEF: &str = "/root/dip/pf1_model.json";
pub const PAYERS_DEF: &str = "/root/dip/pf1_payers.json";
/// the control file's / the model's stat period, the payer table's (rebuilt every ~2 min)
pub const CTL_EVERY: Duration = Duration::from_secs(10);
pub const TABLE_EVERY: Duration = Duration::from_secs(2);
const HIST: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Off, Log, Paper, Live }
impl Mode {
    pub fn s(self) -> &'static str { match self { Mode::Off => "off", Mode::Log => "log", Mode::Paper => "paper", Mode::Live => "live" } }
    pub fn parse(s: &str) -> Option<Mode> { match s { "off" => Some(Mode::Off), "log" => Some(Mode::Log), "paper" => Some(Mode::Paper), "live" => Some(Mode::Live), _ => None } }
    /// paper windows (paper and live)
    pub fn paper(self) -> bool { matches!(self, Mode::Paper | Mode::Live) }
}

/// every setting in force
#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    pub size: u64, pub k: u32, pub model: String, pub payers: String, pub tau: Option<f64>, pub min_dev: f64, pub max_windows: u64, pub after_sell: u64, pub window_slots: u64,
    pub drop: f64, pub exit: u64, pub max_age_s: u64, pub max_fills: u64, pub loss_cap: u64, pub fee_cap_day: u64, pub fee_cap: u64,
}
impl Keys {
    pub fn defaults(cap: u64) -> Keys {
        Keys { size: SIZE_DEF.min(cap.max(SIZE_MIN)), k: 12, model: MODEL_DEF.into(), payers: PAYERS_DEF.into(), tau: None, min_dev: 1.0, max_windows: 2, after_sell: 2, window_slots: 60,
            drop: 0.075, exit: 1, max_age_s: 600, max_fills: 400, loss_cap: 250_000_000, fee_cap_day: 800_000_000, fee_cap: 2_500_000_000 }
    }
    pub fn rule(&self) -> pf1::WinRule { pf1::WinRule { window_slots: self.window_slots, after_sell: self.after_sell } }
}
fn sol(l: u64) -> f64 { l as f64 / 1e9 }

/// the control file's PF1 keys (pure). Err: not a JSON object (nothing changes)
#[derive(Debug, PartialEq)]
pub struct Ctl {
    pub mode: Kv<Mode>, pub size: Kv<u64>, pub k: Kv<u32>, pub model: Kv<String>, pub payers: Kv<String>, pub tau: Kv<f64>, pub min_dev: Kv<f64>, pub max_windows: Kv<u64>,
    pub after_sell: Kv<u64>, pub window_slots: Kv<u64>, pub drop: Kv<f64>, pub exit: Kv<u64>, pub max_age_s: Kv<u64>, pub fills: Kv<u64>, pub loss: Kv<u64>, pub fee_day: Kv<u64>,
    pub fee: Kv<u64>, pub errs: Vec<(&'static str, String)>, pub any: bool,
}
type O<'a> = &'a serde_json::Map<String, serde_json::Value>;
fn get<'a>(o: O<'a>, k: &str) -> Option<&'a serde_json::Value> { o.get(k).filter(|x| !x.is_null()) }
fn kv<T>(o: O, k: &'static str, errs: &mut Vec<(&'static str, String)>, want: &str, f: impl Fn(&serde_json::Value) -> Option<T>) -> Kv<T> {
    match get(o, k) { None => Kv::Absent, Some(x) => match f(x) { Some(v) => Kv::Val(v), None => { errs.push((k, format!("\"{k}\": {x} ({want})"))); Kv::Bad } } }
}
fn num_in(x: &serde_json::Value, lo: f64, hi: f64) -> Option<f64> { x.as_f64().filter(|f| f.is_finite() && *f >= lo && *f <= hi) }
fn int_in(x: &serde_json::Value, lo: u64, hi: u64) -> Option<u64> { x.as_u64().filter(|n| (lo..=hi).contains(n)) }
fn sol_in(x: &serde_json::Value, lo: f64, hi: f64) -> Option<u64> { num_in(x, lo, hi).map(|f| (f * 1e9).round() as u64) }
fn path_of(x: &serde_json::Value) -> Option<String> { x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from) }
/// "pf1_exit": N | "N" | "hold N" (1..40)
fn exit_of(x: &serde_json::Value) -> Option<u64> {
    let n = match x { serde_json::Value::Number(_) => x.as_u64(), serde_json::Value::String(s) => s.trim().strip_prefix("hold").unwrap_or(s.trim()).trim().parse::<u64>().ok(), _ => None };
    n.filter(|n| (1..=40).contains(n))
}

/// `cap`: --max-sol (lamports) when the run sends, else u64::MAX
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut e = Vec::new();
    let hi = SIZE_MAX.min(cap);
    let size_want = format!("SOL, {} .. {}{}", sol(SIZE_MIN), sol(hi), if hi < SIZE_MAX { " = --max-sol" } else { "" });
    let c = Ctl {
        mode: kv(o, K_MODE, &mut e, "off | log | paper | live", |x| x.as_str().and_then(Mode::parse)),
        size: kv(o, K_SIZE, &mut e, &size_want, |x| x.as_f64().filter(|f| f.is_finite()).map(|f| (f * 1e9).round()).filter(|l| *l >= SIZE_MIN as f64 && *l <= hi as f64).map(|l| l as u64)),
        k: kv(o, K_K, &mut e, "tries per armed slot, an integer 1..64", |x| int_in(x, 1, 64).map(|n| n as u32)),
        model: kv(o, K_MODEL, &mut e, "a file path", path_of),
        payers: kv(o, K_PAYERS, &mut e, "a file path", path_of),
        tau: kv(o, K_TAU, &mut e, "the raw score's threshold, -50..50", |x| num_in(x, -50.0, 50.0)),
        min_dev: kv(o, K_MINDEV, &mut e, "SOL, 0..100", |x| num_in(x, 0.0, 100.0)),
        max_windows: kv(o, K_MAXW, &mut e, "an integer 1..16", |x| int_in(x, 1, 16)),
        after_sell: kv(o, K_AFTER, &mut e, "slots, an integer 0..20", |x| int_in(x, 0, 20)),
        window_slots: kv(o, K_WIN, &mut e, "slots, an integer 1..200", |x| int_in(x, 1, 200)),
        drop: kv(o, K_DROP, &mut e, "the limit's drop from the latest price, 0.001..0.5", |x| num_in(x, 0.001, 0.5)),
        exit: kv(o, K_EXIT, &mut e, "slots after the landing: N or \"hold N\", 1..40", exit_of),
        max_age_s: kv(o, K_AGE, &mut e, "seconds, an integer 30..86400", |x| int_in(x, 30, 86_400)),
        fills: kv(o, K_FILLS, &mut e, "an integer 1..100000", |x| int_in(x, 1, 100_000)),
        loss: kv(o, K_LOSS, &mut e, "SOL, 0.001..100", |x| sol_in(x, 0.001, 100.0)),
        fee_day: kv(o, K_FEED, &mut e, "SOL, 0.001..100", |x| sol_in(x, 0.001, 100.0)),
        fee: kv(o, K_FEE, &mut e, "SOL, 0.001..1000", |x| sol_in(x, 0.001, 1000.0)),
        errs: Vec::new(), any: KEYS.iter().any(|k| get(o, k).is_some()),
    };
    Ok(Ctl { errs: e, ..c })
}

/// one output: a record, a line, and (a budget reached) the Telegram alert's (why, what)
#[derive(Debug, Clone)]
pub struct Out { pub rec: serde_json::Value, pub line: String, pub alert: Option<(&'static str, String)> }
impl Out {
    fn new(rec: serde_json::Value, line: String) -> Out { Out { rec, line, alert: None } }
    /// a record only (no line)
    fn rec(rec: serde_json::Value) -> Out { Out { rec, line: String::new(), alert: None } }
}

/// a file's state: the path + mtime last read, the last stat, a load under way
#[derive(Default)]
struct FileAt { at: Option<(String, Option<std::time::SystemTime>)>, stat: Option<Instant>, pending: bool, ok_once: bool, failing: bool }

type Loaded = (bool, String, std::result::Result<Loaded1, String>);
enum Loaded1 { Model(Arc<pf1::Model>), Table(Arc<pf1::Table>) }

/// the arm's control (PsLive's; nothing happens while no PF1 key was ever in the control file)
pub struct Pf1Ctl {
    /// --max-sol when the run sends (u64::MAX otherwise)
    pub cap: u64,
    pub mode: Mode,
    /// a live at the run's first read, or after a budget: held at log until the key reads something else
    pub held: bool,
    first_done: bool,
    pub k: Keys,
    /// a key was in the control file (from then on the status line / run_end carry PF1)
    pub used: bool,
    /// budgets (live): fills, realized P&L (lamports) and its count, failed-try / setup fees (lifetime, this UTC day), the budget that sent it back
    pub fills: u64, pub realized: i64, pub rz_n: u64, pub fee_total: u64, pub fee_day: (u64, u64), pub latch: Option<&'static str>, pub trips: u64,
    pub ctl_changes: u64, pub ctl_errors: u64,
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    /// the files: in use, the last error, the binding of the two
    pub model: Option<Arc<pf1::Model>>, pub model_err: Option<String>,
    pub table: Option<Arc<pf1::Table>>, pub table_err: Option<String>,
    pub bind: Option<std::result::Result<pf1::Bind, String>>,
    fm: FileAt, ft: FileAt,
    /// files parsed inline (tests) or on a loader thread (a run)
    pub sync: bool,
    ltx: crossbeam_channel::Sender<Loaded>, lrx: crossbeam_channel::Receiver<Loaded>,
    pub loads: [u64; 2], pub load_errs: [u64; 2],
    pub hist: VecDeque<String>,
}

impl Pf1Ctl {
    pub fn new(cap: u64, ctl: Option<String>, sync: bool) -> Pf1Ctl {
        let (ltx, lrx) = crossbeam_channel::unbounded();
        Pf1Ctl { cap, mode: Mode::Off, held: false, first_done: false, k: Keys::defaults(cap), used: false, fills: 0, realized: 0, rz_n: 0, fee_total: 0, fee_day: (0, 0), latch: None, trips: 0,
            ctl_changes: 0, ctl_errors: 0, ctl: ctl.map(|p| (p, None, Instant::now())), model: None, model_err: None, table: None, table_err: None, bind: None,
            fm: FileAt::default(), ft: FileAt::default(), sync, ltx, lrx, loads: [0; 2], load_errs: [0; 2], hist: VecDeque::new() }
    }
    #[inline]
    pub fn on(&self) -> bool { self.mode != Mode::Off }
    /// the tau in force: pf1_tau, else the model's
    pub fn tau(&self) -> Option<f64> { self.k.tau.or_else(|| self.model.as_ref().map(|m| m.tau)) }

    /// the budget reached now (live only), if any. `day` = the UTC day now (unix / 86400)
    pub fn budget_hit(&self, day: u64) -> Option<(&'static str, String)> {
        if self.mode != Mode::Live { return None; }
        let k = &self.k;
        if self.fills >= k.max_fills { return Some(("max_fills", format!("{} fills >= {}", self.fills, k.max_fills))); }
        if -self.realized >= k.loss_cap as i64 { return Some(("loss_cap", format!("realized {:+.6} SOL <= -{:.6}", self.realized as f64 / 1e9, sol(k.loss_cap)))); }
        let fd = if self.fee_day.0 == day { self.fee_day.1 } else { 0 };
        if fd >= k.fee_cap_day { return Some(("fee_cap_day", format!("failed-try / setup fees today (UTC) {:.6} SOL >= {:.6}", sol(fd), sol(k.fee_cap_day)))); }
        if self.fee_total >= k.fee_cap { return Some(("fee_cap", format!("failed-try / setup fees {:.6} SOL >= {:.6}", sol(self.fee_total), sol(k.fee_cap)))); }
        None
    }

    /// every key's value in force (the change records' and the status' order)
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let k = &self.k;
        vec![(K_MODE, self.mode.s().into()), (K_SIZE, sol(k.size).into()), (K_K, k.k.into()), (K_MODEL, k.model.clone().into()), (K_PAYERS, k.payers.clone().into()),
            (K_TAU, k.tau.into()), (K_MINDEV, k.min_dev.into()), (K_MAXW, k.max_windows.into()), (K_AFTER, k.after_sell.into()), (K_WIN, k.window_slots.into()), (K_DROP, k.drop.into()),
            (K_EXIT, k.exit.into()), (K_AGE, k.max_age_s.into()), (K_FILLS, k.max_fills.into()), (K_LOSS, sol(k.loss_cap).into()), (K_FEED, sol(k.fee_cap_day).into()), (K_FEE, sol(k.fee_cap).into())]
    }

    /// the control file's PF1 keys (`got`: ctl_parse of the file; a missing file = "{}"); `day` = the UTC day now
    pub fn apply(&mut self, got: std::result::Result<Ctl, String>, path: &str, day: u64) -> Vec<Out> {
        let mut out = Vec::new();
        let Ok(c) = got else { return out };
        let first = !self.first_done;
        self.first_done = true;
        let now = arbx::feeds::clock::now_ns();
        if c.any { self.used = true; }
        if !self.used { return out; }
        for (k, e) in &c.errs {
            self.ctl_errors += 1;
            out.push(Out::new(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip63": true, "t": now}),
                format!("  PRESEND LIVE LEDGER MODES dip63: \"{k}\" REFUSED ({e}): the old value stays")));
        }
        let was = self.state();
        let was_mode = self.mode;
        let mut want = match c.mode { Kv::Absent => Mode::Off, Kv::Val(m) => m, Kv::Bad => self.mode };
        // THE HOLD: a live at the first read / after a budget stays at log until the key reads something else (absent / off / log / paper
        // releases it; a bad value does not)
        match c.mode {
            Kv::Val(Mode::Live) => { if first { self.held = true; } if self.held { want = Mode::Log; } }
            Kv::Bad => {}
            _ => self.held = false,
        }
        if first && matches!(c.mode, Kv::Val(Mode::Live)) {
            out.push(Out::new(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_MODE, "err": "held", "kept": "log", "path": path, "dip63": true, "t": now}),
                format!("  PRESEND LIVE LEDGER MODES dip63: \"{K_MODE}\" is HELD (present at the first read): \"live\" stays at log until the key reads something else (write \"log\" or \"paper\", then \"live\")")));
        }
        self.mode = want;
        let d = Keys::defaults(self.cap);
        fn pick<T: Clone>(v: &Kv<T>, def: T, old: T) -> T { match v { Kv::Absent => def, Kv::Val(x) => x.clone(), Kv::Bad => old } }
        let k = self.k.clone();
        self.k = Keys {
            size: pick(&c.size, d.size, k.size), k: pick(&c.k, d.k, k.k), model: pick(&c.model, d.model, k.model.clone()), payers: pick(&c.payers, d.payers, k.payers.clone()),
            tau: match &c.tau { Kv::Absent => None, Kv::Val(x) => Some(*x), Kv::Bad => k.tau },
            min_dev: pick(&c.min_dev, d.min_dev, k.min_dev), max_windows: pick(&c.max_windows, d.max_windows, k.max_windows), after_sell: pick(&c.after_sell, d.after_sell, k.after_sell),
            window_slots: pick(&c.window_slots, d.window_slots, k.window_slots), drop: pick(&c.drop, d.drop, k.drop), exit: pick(&c.exit, d.exit, k.exit),
            max_age_s: pick(&c.max_age_s, d.max_age_s, k.max_age_s), max_fills: pick(&c.fills, d.max_fills, k.max_fills), loss_cap: pick(&c.loss, d.loss_cap, k.loss_cap),
            fee_cap_day: pick(&c.fee_day, d.fee_cap_day, k.fee_cap_day), fee_cap: pick(&c.fee, d.fee_cap, k.fee_cap),
        };
        let now_s = self.state();
        let ch: Vec<usize> = (0..now_s.len()).filter(|i| was[*i].1 != now_s[*i].1).collect();
        if !ch.is_empty() {
            self.ctl_changes += 1;
            let obj = |s: &[(&'static str, serde_json::Value)]| serde_json::Value::Object(ch.iter().map(|i| (s[*i].0.to_string(), s[*i].1.clone())).collect());
            let what = ch.iter().map(|i| format!("{} {} -> {}", was[*i].0, was[*i].1, now_s[*i].1)).collect::<Vec<_>>().join(", ");
            self.note_hist(&what);
            out.push(Out::new(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip63": obj(&now_s), "was": {"dip63": obj(&was)}, "path": path, "t": now}),
                format!("  PRESEND LIVE LEDGER MODES dip63: {what} ({path}) | {}", self.meaning(was_mode))));
        }
        // going live clears the latch of an earlier budget (a budget still reached trips again at once)
        if self.mode == Mode::Live && was_mode != Mode::Live { self.latch = None; }
        out.extend(self.budget_check(day));
        out
    }

    /// what the mode now means (a change line's end)
    fn meaning(&self, was: Mode) -> String {
        let k = &self.k;
        let base = match self.mode {
            Mode::Off => "PF1 OFF: nothing of PF1 runs (open PF1 positions finish their exit)".to_string(),
            Mode::Log => format!("PF1 LOG: every create scored (pf1_decision), nothing sent{}", if self.held { " [live HELD]" } else { "" }),
            Mode::Paper => format!("PF1 PAPER: scored + paper windows (the creator's first sell, rows 5/10/20/40/80/next at {:.3} SOL); nothing sent", sol(k.size)),
            Mode::Live => format!("PF1 LIVE: every arm opens a REAL window (send_pf1; base = {} tries/slot at the run's CU price), {:.3} SOL, limit -{:.1}%, exit {} slot(s) after landing, windows <= {}, one PF1 position at a time; budgets: fills {}/{}, realized {:+.4} (cap -{:.4}), fees today {:.4}/{:.4}, fees {:.4}/{:.4} SOL",
                k.k, sol(k.size), k.drop * 100.0, k.exit, k.max_windows, self.fills, k.max_fills, self.realized as f64 / 1e9, sol(k.loss_cap), sol(self.fee_day.1), sol(k.fee_cap_day), sol(self.fee_total), sol(k.fee_cap)),
        };
        if was == self.mode { format!("{base} (mode unchanged)") } else { base }
    }

    fn note_hist(&mut self, what: &str) {
        let s = arbx::feeds::clock::now_ns() / 1_000_000_000;
        self.hist.push_back(format!("{:02}:{:02}:{:02}Z {what}", (s / 3600) % 24, (s / 60) % 60, s % 60));
        while self.hist.len() > HIST { self.hist.pop_front(); }
    }

    /// its budgets (after a fill / a failed try / a realized result / a key change): reached -> back to LOG by itself
    pub fn budget_check(&mut self, day: u64) -> Vec<Out> {
        let Some((why, what)) = self.budget_hit(day) else { return Vec::new() };
        let from = self.mode;
        self.latch = Some(why); self.trips += 1; self.held = true; self.mode = Mode::Log; self.ctl_changes += 1;
        self.note_hist(&format!("pf1 \"{}\" -> \"log\" (budget {why})", from.s()));
        let now = arbx::feeds::clock::now_ns();
        let fd = if self.fee_day.0 == day { self.fee_day.1 } else { 0 };
        vec![
            Out { rec: serde_json::json!({"ev": "pf1_budget", "kind": "pf1", "budget": why, "what": what, "mode": from.s(), "fills": self.fills, "realized": self.realized, "fee_day": fd, "fee_total": self.fee_total,
                    "limits": {K_FILLS: self.k.max_fills, K_LOSS: sol(self.k.loss_cap), K_FEED: sol(self.k.fee_cap_day), K_FEE: sol(self.k.fee_cap)}, "t": now}),
                  line: format!("  PF1 BUDGET REACHED ({why}: {what}): PF1 goes back to LOG by itself; open PF1 positions finish their exit. To continue: raise that budget's key, write \"{K_MODE}\": \"log\", then \"{}\"", from.s()),
                  alert: Some((why, what)) },
            Out::new(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip63": {K_MODE: "log"}, "was": {"dip63": {K_MODE: from.s()}}, "budget": why, "path": serde_json::Value::Null, "t": now}),
                  format!("  PRESEND LIVE LEDGER MODES dip63: {K_MODE} \"{}\" -> \"log\" (budget {why})", from.s())),
        ]
    }

    /// a live PF1 try filled
    pub fn on_fill(&mut self, day: u64) -> Vec<Out> { self.fills += 1; self.budget_check(day) }
    /// a failed live PF1 try's fee / a setup's / a close's (`day`: the UTC day of the fee)
    pub fn on_fee(&mut self, fee: u64, day: u64) -> Vec<Out> {
        if self.fee_day.0 != day { self.fee_day = (day, 0); }
        self.fee_day.1 += fee; self.fee_total += fee;
        self.budget_check(day)
    }
    /// a live PF1 position's realized P&L (lamports)
    pub fn on_realized(&mut self, pnl: i64, day: u64) -> Vec<Out> { self.realized += pnl; self.rz_n += 1; self.budget_check(day) }

    /// the control file (every ~10 s on its mtime; `force`: now) and, while PF1 is on, the files (on their mtimes)
    pub fn check(&mut self, force: bool, day: u64) -> Vec<Out> {
        let mut out = Vec::new();
        if let Some((path, mt0, at)) = self.ctl.clone() {
            if force || at.elapsed() >= CTL_EVERY {
                let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                if let Some(c) = self.ctl.as_mut() { c.2 = Instant::now(); }
                if force || mt != mt0 {
                    if let Some(c) = self.ctl.as_mut() { c.1 = mt; }
                    let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, self.cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", self.cap), Err(e) => Err(e.to_string()) };
                    out = self.apply(got, &path, day);
                }
            }
        }
        if self.on() { out.extend(self.files(force)); }
        out
    }

    /// the model and the payer table: (re)read when the path or the file's mtime changed (the model's stat every 10 s, the table's every
    /// 2 s); parsed on a loader thread (`sync`: inline); a bad file: the old one stays
    pub fn files(&mut self, force: bool) -> Vec<Out> {
        let mut out = Vec::new();
        while let Ok(x) = self.lrx.try_recv() { out.extend(self.loaded(x)); }
        for which in [true, false] {
            let (p, every) = if which { (self.k.model.clone(), CTL_EVERY) } else { (self.k.payers.clone(), TABLE_EVERY) };
            let fa = if which { &mut self.fm } else { &mut self.ft };
            if fa.pending { continue; }
            let path_moved = fa.at.as_ref().is_none_or(|(q, _)| *q != p);
            if !force && !path_moved && fa.stat.is_some_and(|t| t.elapsed() < every) { continue; }
            fa.stat = Some(Instant::now());
            let mt = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
            if fa.at.as_ref().is_some_and(|(q, m)| *q == p && *m == mt) { continue; }
            fa.at = Some((p.clone(), mt));
            fa.pending = true;
            let tx = self.ltx.clone();
            let job = move || {
                let r = std::fs::read(&p).map_err(|e| format!("read: {e}")).and_then(|b| if which { pf1::Model::from_bytes(&b).map(|m| Loaded1::Model(Arc::new(m))) } else { pf1::Table::from_bytes(&b).map(|t| Loaded1::Table(Arc::new(t))) });
                let _ = tx.send((which, p, r));
            };
            if self.sync { job(); } else if std::thread::Builder::new().name("pf1-load".into()).spawn(job).is_err() { if which { self.fm.pending = false; } else { self.ft.pending = false; } }
        }
        while let Ok(x) = self.lrx.try_recv() { out.extend(self.loaded(x)); }
        out
    }

    /// a file read: in use (ok) or refused (the old one stays); the binding again
    fn loaded(&mut self, (which, p, r): Loaded) -> Vec<Out> {
        let now = arbx::feeds::clock::now_ns();
        let mut out = Vec::new();
        if which { self.fm.pending = false; } else { self.ft.pending = false; }
        let what = if which { "model" } else { "payers" };
        let i = (!which) as usize;
        let (ok, meta, err) = match r {
            Ok(Loaded1::Model(m)) => { let j = m.meta.clone(); self.model = Some(m); self.model_err = None; (true, j, None) }
            Ok(Loaded1::Table(t)) => { let j = t.meta(); self.table = Some(t); self.table_err = None; (true, j, None) }
            Err(e) => { if which { self.model_err = Some(e.clone()); } else { self.table_err = Some(e.clone()); } (false, serde_json::Value::Null, Some(e)) }
        };
        if ok { self.loads[i] += 1; } else { self.load_errs[i] += 1; }
        let kept = if which { self.model.as_ref().map(|m| m.id.clone()) } else { self.table.as_ref().map(|t| t.id.clone()) };
        let rec = serde_json::json!({"ev": "pf1_files", "which": what, "ok": ok, "path": p, "meta": meta, "err": err, "in_use": kept, "t": now});
        let fa = if which { &mut self.fm } else { &mut self.ft };
        let say = which || !ok || !fa.ok_once || fa.failing;
        let first_ok = ok && !fa.ok_once;
        if ok { fa.ok_once = true; fa.failing = false; } else { fa.failing = true; }
        let line = if !say { String::new() } else if ok {
            format!("  PF1 {} loaded{}: {p} ({})", if which { "MODEL" } else { "PAYER TABLE" }, if first_ok { "" } else { " again" }, meta)
        } else {
            format!("  PF1 {} NOT loaded ({p}: {}): {}", if which { "MODEL" } else { "PAYER TABLE" }, err.clone().unwrap_or_default(),
                match &kept { Some(id) => format!("the old one stays ({id})"), None => "NONE in use: PF1 arms nothing (why no_model / no_table)".into() })
        };
        out.push(Out { rec, line, alert: None });
        // the binding of the two (a table without a column the model reads: no arm)
        let was_ok = self.bind.as_ref().map(|b| b.is_ok());
        self.bind = match (&self.model, &self.table) { (Some(m), Some(t)) => Some(pf1::Bind::of(m, t)), _ => None };
        if let Some(Err(e)) = &self.bind {
            if was_ok != Some(false) { out.push(Out::new(serde_json::json!({"ev": "pf1_files", "which": "bind", "ok": false, "err": e, "t": now}), format!("  PF1 FILES DO NOT FIT: {e}: PF1 arms nothing (why table_mismatch)"))); }
        } else if was_ok == Some(false) && self.bind.as_ref().is_some_and(|b| b.is_ok()) {
            out.push(Out::rec(serde_json::json!({"ev": "pf1_files", "which": "bind", "ok": true, "t": now})));
        }
        out
    }

    /// the status line's key / budget part
    pub fn keys_line(&self, day: u64) -> String {
        let k = &self.k;
        let fd = if self.fee_day.0 == day { self.fee_day.1 } else { 0 };
        format!("budgets fills {}/{} realized {:+.4} (cap -{:.4}, {} results) fees today {:.4}/{:.4} fees {:.4}/{:.4} SOL{} | keys size {:.3} k {} tau {} min_dev {} windows {} after_sell {} window {} drop {} exit {} max_age {}s",
            self.fills, k.max_fills, self.realized as f64 / 1e9, sol(k.loss_cap), self.rz_n, sol(fd), sol(k.fee_cap_day), sol(self.fee_total), sol(k.fee_cap),
            self.latch.map(|l| format!(" BUDGET REACHED: {l}")).unwrap_or_default(),
            sol(k.size), k.k, self.tau().map_or("-".to_string(), |t| format!("{t:.5}{}", if k.tau.is_some() { " (key)" } else { "" })), k.min_dev, k.max_windows, k.after_sell, k.window_slots, k.drop, k.exit, k.max_age_s)
    }
    /// run_end's control part
    pub fn json(&self, day: u64) -> serde_json::Value {
        serde_json::json!({"mode": self.mode.s(), "held": self.held, "keys": serde_json::Value::Object(self.state().into_iter().map(|(k, v)| (k.to_string(), v)).collect()),
            "budgets": {"fills": self.fills, "realized": self.realized, "realized_n": self.rz_n, "fee_total": self.fee_total, "fee_day": if self.fee_day.0 == day { self.fee_day.1 } else { 0 },
                "latch": self.latch, "trips": self.trips},
            "ctl_changes": self.ctl_changes, "ctl_errors": self.ctl_errors, "hist": self.hist, "model": self.model.as_ref().map(|m| m.meta.clone()), "model_err": self.model_err,
            "payers": self.table.as_ref().map(|t| t.meta()), "payers_err": self.table_err, "loads": self.loads, "load_errors": self.load_errs,
            "bind": self.bind.as_ref().map(|b| match b { Ok(_) => serde_json::Value::Bool(true), Err(e) => e.clone().into() })})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctl(j: serde_json::Value) -> Ctl { ctl_parse(serde_json::to_string(&j).unwrap().as_bytes(), u64::MAX).unwrap() }
    fn lines(o: &[Out]) -> Vec<String> { o.iter().map(|x| x.line.clone()).collect() }

    #[test]
    fn pf1ctl_every_key_range_and_refusal() {
        let c = ctl(serde_json::json!({}));
        assert!(!c.any && c.errs.is_empty());
        let good = serde_json::json!({"pf1": "paper", "pf1_size": 0.1, "pf1_k": 64, "pf1_model": "/x/m.json", "pf1_payers": "/x/p.json", "pf1_tau": -0.5, "pf1_min_dev": 2.5,
            "pf1_max_windows": 16, "pf1_after_sell": 0, "pf1_window_slots": 200, "pf1_drop": 0.5, "pf1_exit": "hold 3", "pf1_payers_max_age_s": 30, "pf1_max_fills": 1,
            "pf1_loss_cap": 0.001, "pf1_fee_cap_day": 100, "pf1_fee_cap": 1000});
        let c = ctl(good);
        assert!(c.errs.is_empty(), "{:?}", c.errs);
        assert_eq!((c.mode, c.size, c.k, c.exit, c.fee), (Kv::Val(Mode::Paper), Kv::Val(100_000_000), Kv::Val(64), Kv::Val(3), Kv::Val(1_000_000_000_000)));
        // every key out of its range -> refused, named
        let bad = serde_json::json!({"pf1": "on", "pf1_size": 2.5, "pf1_k": 65, "pf1_model": "", "pf1_payers": 3, "pf1_tau": 51, "pf1_min_dev": -1, "pf1_max_windows": 0,
            "pf1_after_sell": 21, "pf1_window_slots": 0, "pf1_drop": 0.6, "pf1_exit": 41, "pf1_payers_max_age_s": 29, "pf1_max_fills": 0, "pf1_loss_cap": 0, "pf1_fee_cap_day": 101,
            "pf1_fee_cap": 1001});
        let c = ctl(bad);
        let keys: Vec<&str> = c.errs.iter().map(|e| e.0).collect();
        assert_eq!(keys, KEYS.to_vec(), "every key refused");
        assert!(matches!(c.size, Kv::Bad) && matches!(c.fee, Kv::Bad));
        // --max-sol caps the size
        let c = ctl_parse(br#"{"pf1_size": 0.2}"#, 100_000_000).unwrap();
        assert!(c.errs[0].1.contains("= --max-sol"));
        assert!(ctl_parse(b"[1]", u64::MAX).is_err());
        assert_eq!(ctl(serde_json::json!({"pf1_exit": 5})).exit, Kv::Val(5));
        assert_eq!(ctl(serde_json::json!({"pf1_tau": null})).tau, Kv::Absent);
    }

    #[test]
    fn pf1ctl_nothing_without_a_key_then_changes_and_held() {
        let mut p = Pf1Ctl::new(u64::MAX, None, true);
        // no PF1 key at the first read: nothing (no record, no line)
        assert!(p.apply(Ok(ctl(serde_json::json!({"t2_k": 4}))), "c.json", 1).is_empty());
        assert!(!p.used && !p.on());
        // "live" at the FIRST PF1 read of a fresh state: HELD at log
        let mut p = Pf1Ctl::new(u64::MAX, None, true);
        let o = p.apply(Ok(ctl(serde_json::json!({"pf1": "live"}))), "c.json", 1);
        let l = lines(&o);
        assert!(l.iter().any(|x| x.contains("\"pf1\" is HELD (present at the first read)")), "{l:?}");
        assert!(l.iter().any(|x| x.contains("pf1 \"off\" -> \"log\"")), "{l:?}");
        assert_eq!(o[0].rec["err"], "held");
        assert_eq!((p.mode, p.held), (Mode::Log, true));
        // still live in the file: stays held, nothing new
        assert!(p.apply(Ok(ctl(serde_json::json!({"pf1": "live"}))), "c.json", 1).is_empty());
        assert_eq!(p.mode, Mode::Log);
        // a bad value does not release it
        let o = p.apply(Ok(ctl(serde_json::json!({"pf1": "go"}))), "c.json", 1);
        assert!(lines(&o)[0].contains("\"pf1\" REFUSED"));
        assert_eq!((p.mode, p.held), (Mode::Log, true));
        // "paper" releases it; then "live" goes live
        p.apply(Ok(ctl(serde_json::json!({"pf1": "paper"}))), "c.json", 1);
        assert_eq!((p.mode, p.held), (Mode::Paper, false));
        let o = p.apply(Ok(ctl(serde_json::json!({"pf1": "live", "pf1_k": 6}))), "c.json", 1);
        assert_eq!(p.mode, Mode::Live);
        let l = lines(&o);
        assert!(l[0].starts_with("  PRESEND LIVE LEDGER MODES dip63: pf1 \"paper\" -> \"live\", pf1_k 12 -> 6 (c.json) | PF1 LIVE:"), "{l:?}");
        assert_eq!(o[0].rec["dip63"], serde_json::json!({"pf1": "live", "pf1_k": 6}));
        assert_eq!(o[0].rec["was"]["dip63"], serde_json::json!({"pf1": "paper", "pf1_k": 12}));
        // a key removed: its default again
        let o = p.apply(Ok(ctl(serde_json::json!({"pf1": "live"}))), "c.json", 1);
        assert!(lines(&o)[0].contains("pf1_k 6 -> 12"));
        // the whole file gone: off (a missing file reads as {})
        p.apply(Ok(ctl(serde_json::json!({}))), "c.json", 1);
        assert_eq!(p.mode, Mode::Off);
        // tau: the key over the model's
        assert_eq!(p.tau(), None);
        p.apply(Ok(ctl(serde_json::json!({"pf1": "log", "pf1_tau": 0.04}))), "c.json", 1);
        assert_eq!(p.tau(), Some(0.04));
    }

    #[test]
    fn pf1ctl_budgets_trip_to_log() {
        let day = 20_000;
        let go_live = |p: &mut Pf1Ctl, extra: serde_json::Value| {
            let mut j = serde_json::json!({"pf1": "log"}); if let (Some(a), Some(b)) = (j.as_object_mut(), extra.as_object()) { for (k, v) in b { a.insert(k.clone(), v.clone()); } }
            p.apply(Ok(ctl(j.clone())), "c", day);
            j["pf1"] = "live".into();
            p.apply(Ok(ctl(j)), "c", day)
        };
        // max_fills
        let mut p = Pf1Ctl::new(u64::MAX, None, true);
        go_live(&mut p, serde_json::json!({"pf1_max_fills": 2}));
        assert!(p.on_fill(day).is_empty());
        let o = p.on_fill(day);
        assert_eq!(p.mode, Mode::Log);
        assert!(o[0].line.starts_with("  PF1 BUDGET REACHED (max_fills: 2 fills >= 2)"), "{:?}", o[0].line);
        assert_eq!(o[0].rec["ev"], "pf1_budget");
        assert_eq!(o[0].alert.as_ref().unwrap().0, "max_fills");
        assert_eq!(o[1].rec["budget"], "max_fills");
        assert_eq!((p.latch, p.held, p.trips), (Some("max_fills"), true, 1));
        // held at log while the file still says live; the budget still reached trips again at once after log -> live
        assert!(p.apply(Ok(ctl(serde_json::json!({"pf1": "live", "pf1_max_fills": 2}))), "c", day).is_empty());
        let o = go_live(&mut p, serde_json::json!({"pf1_max_fills": 2}));
        assert!(o.iter().any(|x| x.line.contains("PF1 BUDGET REACHED (max_fills")));
        assert_eq!(p.mode, Mode::Log);
        // raised: live stays
        go_live(&mut p, serde_json::json!({"pf1_max_fills": 3}));
        assert_eq!(p.mode, Mode::Live);
        // loss_cap
        let mut p = Pf1Ctl::new(u64::MAX, None, true);
        go_live(&mut p, serde_json::json!({"pf1_loss_cap": 0.01}));
        assert!(p.on_realized(-9_000_000, day).is_empty());
        assert!(p.on_realized(-1_000_000, day)[0].line.contains("loss_cap"));
        assert_eq!(p.mode, Mode::Log);
        // fee_cap_day: a new UTC day starts at 0 (the latch holds until re-written)
        let mut p = Pf1Ctl::new(u64::MAX, None, true);
        go_live(&mut p, serde_json::json!({"pf1_fee_cap_day": 0.002, "pf1_fee_cap": 1.0}));
        assert!(p.on_fee(1_500_000, day).is_empty());
        assert!(p.on_fee(400_000, day + 1).is_empty(), "the day rolled over: 0.0004 today");
        assert!(p.on_fee(1_600_000, day + 1)[0].line.contains("fee_cap_day"));
        assert_eq!(p.fee_total, 3_500_000);
        // fee_cap (lifetime)
        let mut p = Pf1Ctl::new(u64::MAX, None, true);
        go_live(&mut p, serde_json::json!({"pf1_fee_cap": 0.003}));
        p.on_fee(1_000_000, day); p.on_fee(1_000_000, day + 1);
        let o = p.on_fee(1_000_000, day + 2);
        assert!(o[0].line.contains("(fee_cap: failed-try / setup fees 0.003000 SOL >= 0.003000)"), "{:?}", o[0].line);
        // budgets never trip in paper / log
        let mut p = Pf1Ctl::new(u64::MAX, None, true);
        p.apply(Ok(ctl(serde_json::json!({"pf1": "paper", "pf1_max_fills": 1}))), "c", day);
        assert!(p.on_fill(day).is_empty() && p.mode == Mode::Paper);
    }

    #[test]
    fn pf1ctl_files_reload_on_mtime_and_refuse_bad() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join(format!("pf1ctl_files_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (mp, tp) = (dir.join("m.json"), dir.join("p.json"));
        std::fs::write(&mp, include_bytes!("../../../testdata/pf1/pf1_model.json")).unwrap();
        let fx: serde_json::Value = serde_json::from_str(include_str!("../../../testdata/pf1/payers_fixture.json")).unwrap();
        std::fs::write(&tp, serde_json::to_vec(&fx["table"]).unwrap()).unwrap();
        let mut p = Pf1Ctl::new(u64::MAX, None, true);
        p.apply(Ok(ctl(serde_json::json!({"pf1": "log", "pf1_model": mp.to_str().unwrap(), "pf1_payers": tp.to_str().unwrap()}))), "c", 1);
        let o = p.files(true);
        assert_eq!(o.iter().filter(|x| x.rec["ev"] == "pf1_files").count(), 2);
        assert!(o.iter().any(|x| x.line.starts_with("  PF1 MODEL loaded:")));
        assert!(o.iter().any(|x| x.line.starts_with("  PF1 PAYER TABLE loaded:")));
        assert!(p.model.is_some() && p.table.is_some() && p.bind.as_ref().is_some_and(|b| b.is_ok()));
        let (mid, tid) = (p.model.as_ref().unwrap().id.clone(), p.table.as_ref().unwrap().id.clone());
        // nothing changed: nothing read
        assert!(p.files(true).is_empty());
        // a bad table: refused, the old one stays (a line)
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&tp, b"{\"pf1_payers\": 1}").unwrap();
        let o = p.files(true);
        assert_eq!(o.len(), 1);
        assert!(o[0].line.contains("PF1 PAYER TABLE NOT loaded") && o[0].line.contains(&format!("the old one stays ({tid})")), "{:?}", o[0].line);
        assert_eq!(o[0].rec["ok"], false);
        assert_eq!(p.table.as_ref().unwrap().id, tid);
        // a good table again (another build): a record and the recovery line; then a quiet reload (record only)
        std::thread::sleep(Duration::from_millis(20));
        let mut t2 = fx["table"].clone(); t2["built_unix"] = (t2["built_unix"].as_u64().unwrap() + 120).into();
        std::fs::write(&tp, serde_json::to_vec(&t2).unwrap()).unwrap();
        let o = p.files(true);
        assert!(o[0].line.contains("PF1 PAYER TABLE loaded again"), "{:?}", o[0].line);
        assert_ne!(p.table.as_ref().unwrap().id, tid);
        std::thread::sleep(Duration::from_millis(20));
        t2["built_unix"] = (t2["built_unix"].as_u64().unwrap() + 120).into();
        std::fs::write(&tp, serde_json::to_vec(&t2).unwrap()).unwrap();
        let o = p.files(true);
        assert_eq!(o.len(), 1);
        assert!(o[0].line.is_empty() && o[0].rec["ok"] == true, "a routine table reload: a record, no line");
        // a bad model: refused, the old stays
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&mp, b"{\"pf1_model\": 1}").unwrap();
        let o = p.files(true);
        assert!(o[0].line.contains("PF1 MODEL NOT loaded") && o[0].line.contains(&mid));
        // a table that lacks a column the model reads: the binding fails loudly
        std::thread::sleep(Duration::from_millis(20));
        let mut t3 = t2.clone(); t3["features"][4] = "zz".into();
        std::fs::write(&tp, serde_json::to_vec(&t3).unwrap()).unwrap();
        let o = p.files(true);
        assert!(o.iter().any(|x| x.line.contains("PF1 FILES DO NOT FIT")), "{:?}", lines(&o));
        assert!(p.bind.as_ref().unwrap().is_err());
        // the loader thread (a run): the same result, picked up on a later call
        let mut q = Pf1Ctl::new(u64::MAX, None, false);
        q.apply(Ok(ctl(serde_json::json!({"pf1": "log", "pf1_model": dir.join("none.json").to_str().unwrap(), "pf1_payers": tp.to_str().unwrap()}))), "c", 1);
        let mut o = q.files(true);
        for _ in 0..200 { if o.len() >= 2 { break; } std::thread::sleep(Duration::from_millis(10)); o.extend(q.files(false)); }
        assert!(o.iter().any(|x| x.line.contains("PF1 MODEL NOT loaded") && x.line.contains("NONE in use")), "{:?}", lines(&o));
        assert!(q.table.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
