// ===================================================================================================================
// dip62r (owner 12-03): THE REGULAR (M2) BUYS LIVE AT A SMALL SIZE, BY HOT KEY, WITH THEIR OWN LIFETIME BUDGETS.
// Only in a run STARTED with --dip-regular paper (the paper tracker and the M2 scoring run); in a run started live / off the keys are
// refused (one presend_live_ledger_mode {ok: false, key, dip62r: true} per read of the file that names one).
// HOT KEYS (the ledger control file, --presend-live-ledger-control; re-read every ~10 s on its mtime; absent = the default below; a bad
//   value: the old one stays + presend_live_ledger_mode {ok: false, key, err, dip62r: true}; a change: one record + one line
//   "PRESEND LIVE LEDGER MODES dip62r: ..."):
//     "regular": "paper" | "live" | "off"   absent = paper (= dip62q). A "live" in the file at the run's FIRST read is HELD at paper
//                                          until the key reads something else (write "paper", then "live"). After a budget below
//                                          was reached the same holds.
//                                          live:  every regular pick the paper tracker takes is ALSO sent through the engine's
//                                                 regular live buy (the --dip-regular live path: the same FAST prepare / nonce
//                                                 fan-out / routes / tips / CU price / guard / land poll / TP-SL-time exit / sell
//                                                 loop) at "regular_size"; the paper records go on as before (compare per pick by
//                                                 dump_sig); the real records carry "kind": "reg".
//                                          off:   no regular pick (paper or real): pick_skip "regular_off" as --dip-regular off.
//     "regular_size": SOL                  the live buy's size, (0, 1] and <= --max-sol (absent = the start's --spend-lamports).
//                                          The paper keeps the start's size (its series stays comparable across switches).
//     "regular_max_fills": N               lifetime budget: live regular fills (landed buys), default 30 (1..100000)
//     "regular_loss_cap": SOL              lifetime budget: realized loss of the live regular positions, default 0.15 (0.001..10)
//     "regular_fee_cap": SOL               lifetime budget: fees of failed live regular buys, default 0.10 (0.001..10)
//   A budget reached while live -> "regular" goes back to PAPER by itself (regular_live_budget + a ledger-mode record with "budget");
//   an open regular position finishes its exit. To continue: raise that budget's key, write "regular": "paper", then "live".
// THE RUN'S --max-buys does not count these fills (REG_LANDED is taken off ACCT.landed_buys for its check).
// ===================================================================================================================
use super::pslive::ps55_mh1::Kv;
use super::*;

pub const K_MODE: &str = "regular";
pub const K_SIZE: &str = "regular_size";
pub const K_FILLS: &str = "regular_max_fills";
pub const K_LOSS: &str = "regular_loss_cap";
pub const K_FEE: &str = "regular_fee_cap";
pub const KEYS: [&str; 5] = [K_MODE, K_SIZE, K_FILLS, K_LOSS, K_FEE];
pub const SIZE_MAX: u64 = 1_000_000_000;
pub const FILLS_DEF: u64 = 30;
pub const LOSS_DEF: u64 = 150_000_000;
pub const FEE_DEF: u64 = 100_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RMode { Off, Paper, Live }
impl RMode {
    pub fn s(self) -> &'static str { match self { RMode::Off => "off", RMode::Paper => "paper", RMode::Live => "live" } }
    pub fn parse(s: &str) -> Option<RMode> { match s { "off" => Some(RMode::Off), "paper" => Some(RMode::Paper), "live" => Some(RMode::Live), _ => None } }
}

/// the control file's regular keys (pure). Err: not a JSON object (nothing changes)
#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Kv<RMode>, pub size: Kv<u64>, pub fills: Kv<u64>, pub loss: Kv<u64>, pub fee: Kv<u64>, pub errs: Vec<(&'static str, String)>, /* a key is in the file */ pub any: bool }

fn sol_kv(o: &serde_json::Map<String, serde_json::Value>, k: &'static str, lo: f64, hi: f64, errs: &mut Vec<(&'static str, String)>, note: &str) -> Kv<u64> {
    match o.get(k).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match x.as_f64().filter(|f| f.is_finite() && *f > 0.0).map(|f| (f * 1e9).round()).filter(|l| *l >= (lo * 1e9).round() && *l <= (hi * 1e9).round()) {
            Some(l) => Kv::Val(l as u64),
            None => { errs.push((k, format!("\"{k}\": {x} (SOL, {lo}..{hi}{note})"))); Kv::Bad }
        },
    }
}

/// `cap`: --max-sol (lamports) when the run sends, else u64::MAX
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let mode = match o.get(K_MODE).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match x.as_str().and_then(RMode::parse) { Some(m) => Kv::Val(m), None => { errs.push((K_MODE, format!("\"{K_MODE}\": {x} (paper | live | off)"))); Kv::Bad } },
    };
    let hi = SIZE_MAX.min(cap);
    let size = match o.get(K_SIZE).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match x.as_f64().filter(|f| f.is_finite() && *f > 0.0).map(|f| (f * 1e9).round()).filter(|l| *l >= 1.0 && *l <= hi as f64) {
            Some(l) => Kv::Val(l as u64),
            None => { errs.push((K_SIZE, format!("\"{K_SIZE}\": {x} (SOL, above 0 and <= {}{})", hi as f64 / 1e9, if hi < SIZE_MAX { " = --max-sol" } else { "" }))); Kv::Bad }
        },
    };
    let fills = match o.get(K_FILLS).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match x.as_u64().filter(|n| (1..=100_000).contains(n)) { Some(n) => Kv::Val(n), None => { errs.push((K_FILLS, format!("\"{K_FILLS}\": {x} (an integer 1..100000)"))); Kv::Bad } },
    };
    let loss = sol_kv(o, K_LOSS, 0.001, 10.0, &mut errs, "");
    let fee = sol_kv(o, K_FEE, 0.001, 10.0, &mut errs, "");
    let any = KEYS.iter().any(|k| o.get(*k).is_some_and(|x| !x.is_null()));
    Ok(Ctl { mode, size, fills, loss, fee, errs, any })
}

/// one output of the state: a record for the dip log, a line for the terminal, and (a budget reached) the Telegram alert's (why, what)
#[derive(Debug, Clone)]
pub struct Out { pub rec: serde_json::Value, pub line: String, pub alert: Option<(&'static str, String)> }

fn sol(l: u64) -> f64 { l as f64 / 1e9 }

/// the hot regular arm's state (dipmode's; nothing happens while no key was ever in the control file)
pub struct Reg {
    /// the run's --dip-regular ("paper": the keys act)
    pub start: &'static str,
    /// --max-sol when the run sends (u64::MAX otherwise)
    pub cap: u64,
    pub mode: RMode,
    /// a "live" at the run's first read, or after a budget was reached: held at paper until the key reads something else
    pub held: bool,
    first_done: bool,
    /// the live size now / at the start (--spend-lamports)
    pub size: u64, pub size0: u64,
    pub max_fills: u64, pub loss_cap: u64, pub fee_cap: u64,
    /// the budgets' counters: live fills, failed-buy fees (lamports), realized P&L (lamports) and its records; the budget that sent it to paper
    pub fills: u64, pub fee_failed: u64, pub realized: i64, pub rz_n: u64, pub latch: Option<&'static str>, pub trips: u64,
    /// a regular key was in the control file (from then on the status line / run_end carry the arm)
    pub used: bool,
    /// live buys sent, failed on chain, not landed; live skips by why
    pub sent: u64, pub failed: u64, pub not_landed: u64, pub skips: std::collections::BTreeMap<&'static str, u64>,
    pub ctl_changes: u64, pub ctl_errors: u64,
    /// the control file: (path, mtime, last check)
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
}

impl Reg {
    pub fn new(start: &'static str, size0: u64, cap: u64, ctl: Option<String>) -> Reg {
        let size0 = size0.min(cap).min(SIZE_MAX);
        Reg { start, cap, mode: RMode::Paper, held: false, first_done: false, size: size0, size0, max_fills: FILLS_DEF, loss_cap: LOSS_DEF, fee_cap: FEE_DEF,
            fills: 0, fee_failed: 0, realized: 0, rz_n: 0, latch: None, trips: 0, used: false, sent: 0, failed: 0, not_landed: 0, skips: Default::default(),
            ctl_changes: 0, ctl_errors: 0, ctl: ctl.map(|p| (p, None, Instant::now())) }
    }
    /// the keys act in this run (started with --dip-regular paper)
    pub fn run_paper(&self) -> bool { self.start == "paper" }
    pub fn live(&self) -> bool { self.run_paper() && self.mode == RMode::Live }
    pub fn off(&self) -> bool { self.run_paper() && self.mode == RMode::Off }

    /// the budget reached now, if any
    pub fn budget_hit(&self) -> Option<(&'static str, String)> {
        if self.fills >= self.max_fills { return Some(("max_fills", format!("{} fills >= {}", self.fills, self.max_fills))); }
        if self.fee_failed >= self.fee_cap { return Some(("fee_cap", format!("failed-buy fees {:.6} SOL >= {:.6}", sol(self.fee_failed), sol(self.fee_cap)))); }
        if -self.realized >= self.loss_cap as i64 { return Some(("loss_cap", format!("realized {:+.6} SOL <= -{:.6}", self.realized as f64 / 1e9, sol(self.loss_cap)))); }
        None
    }

    fn state(&self) -> [(&'static str, serde_json::Value); 5] {
        [(K_MODE, self.mode.s().into()), (K_SIZE, sol(self.size).into()), (K_FILLS, self.max_fills.into()), (K_LOSS, sol(self.loss_cap).into()), (K_FEE, sol(self.fee_cap).into())]
    }

    /// the control file's regular keys (`got`: ctl_parse of the file; a missing file = "{}")
    pub fn apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) -> Vec<Out> {
        let mut out = Vec::new();
        // a file that is not JSON: the other readers of the same file say so; nothing changes here
        let Ok(c) = got else { return out };
        let first = !self.first_done;
        self.first_done = true;
        let now = arbx::feeds::clock::now_ns();
        if c.any { self.used = true; }
        if !self.run_paper() {
            if c.any {
                self.ctl_errors += 1;
                let e = format!("the run started with --dip-regular {}: the regular keys act only in a run started with --dip-regular paper", self.start);
                out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_MODE, "err": e, "path": path, "dip62r": true, "t": now}),
                    line: format!("  PRESEND LIVE LEDGER MODES dip62r: \"{K_MODE}\" keys REFUSED ({e})"), alert: None });
            }
            return out;
        }
        for (k, e) in &c.errs {
            self.ctl_errors += 1;
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip62r": true, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip62r: \"{k}\" REFUSED ({e}): the old value stays"), alert: None });
        }
        let was = self.state();
        let was_mode = self.mode;
        let mut want = match c.mode { Kv::Absent => RMode::Paper, Kv::Val(m) => m, Kv::Bad => self.mode };
        if c.mode == Kv::Val(RMode::Live) {
            if first { self.held = true; }
            if self.held { want = RMode::Paper; }
        } else if c.mode != Kv::Bad { self.held = false; }
        if first && c.mode == Kv::Val(RMode::Live) {
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_MODE, "err": "held", "kept": "paper", "path": path, "dip62r": true, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip62r: \"{K_MODE}\": \"live\" HELD at paper: it was in the control file when the run started (write \"paper\", then \"live\")"), alert: None });
        }
        self.mode = want;
        self.size = match c.size { Kv::Absent => self.size0, Kv::Val(n) => n, Kv::Bad => self.size };
        self.max_fills = match c.fills { Kv::Absent => FILLS_DEF, Kv::Val(n) => n, Kv::Bad => self.max_fills };
        self.loss_cap = match c.loss { Kv::Absent => LOSS_DEF, Kv::Val(n) => n, Kv::Bad => self.loss_cap };
        self.fee_cap = match c.fee { Kv::Absent => FEE_DEF, Kv::Val(n) => n, Kv::Bad => self.fee_cap };
        let now_s = self.state();
        let ch: Vec<usize> = (0..5).filter(|i| was[*i].1 != now_s[*i].1).collect();
        if !ch.is_empty() {
            self.ctl_changes += 1;
            let obj = |s: &[(&'static str, serde_json::Value); 5]| serde_json::Value::Object(ch.iter().map(|i| (s[*i].0.to_string(), s[*i].1.clone())).collect());
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62r": obj(&now_s), "was": {"dip62r": obj(&was)}, "path": path, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip62r: {} ({path}){}", ch.iter().map(|i| format!("{} {} -> {}", was[*i].0, was[*i].1, now_s[*i].1)).collect::<Vec<_>>().join(", "),
                    match (was_mode, self.mode) {
                        (RMode::Live, RMode::Live) => String::new(),
                        (_, RMode::Live) => format!(" | LIVE: every regular pick the paper tracker takes is ALSO sent (the --dip-regular live buy path) at {:.3} SOL; budgets: fills {}/{}, failed-buy fees {:.4}/{:.4} SOL, realized {:+.4} (cap -{:.4})",
                            sol(self.size), self.fills, self.max_fills, sol(self.fee_failed), sol(self.fee_cap), self.realized as f64 / 1e9, sol(self.loss_cap)),
                        (RMode::Live, m) => format!(" | {}: no new real regular buy; an open regular position finishes its exit", m.s().to_uppercase()),
                        (_, RMode::Off) => " | OFF: no regular pick (paper or real)".to_string(),
                        _ => String::new(),
                    }), alert: None });
        }
        // going (or staying) live with a budget already reached: straight back to paper
        if self.mode == RMode::Live && was_mode != RMode::Live { self.latch = None; }
        out.extend(self.budget_check());
        out
    }

    /// its own budgets (after a fill / a failed buy / a realized result / a key change): reached while live -> back to PAPER by itself
    pub fn budget_check(&mut self) -> Vec<Out> {
        if !self.live() { return Vec::new(); }
        let Some((why, what)) = self.budget_hit() else { return Vec::new() };
        let was = self.state();
        self.latch = Some(why); self.trips += 1; self.held = true; self.mode = RMode::Paper; self.ctl_changes += 1;
        let now = arbx::feeds::clock::now_ns();
        vec![
            Out { rec: serde_json::json!({"ev": "regular_live_budget", "kind": K_MODE, "budget": why, "what": what, "fills": self.fills, "fee_failed": self.fee_failed, "realized": self.realized,
                    "limits": {K_FILLS: self.max_fills, K_FEE: sol(self.fee_cap), K_LOSS: sol(self.loss_cap)}, "t": now}),
                  line: format!("  REGULAR LIVE BUDGET REACHED ({why}: {what}): REGULAR goes back to PAPER by itself; an open regular position finishes its exit. To continue: raise that budget's key, write \"{K_MODE}\": \"paper\", then \"live\""),
                  alert: Some((why, what)) },
            Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62r": {K_MODE: "paper"}, "was": {"dip62r": {K_MODE: was[0].1}}, "budget": why, "path": serde_json::Value::Null, "t": now}),
                  line: format!("  PRESEND LIVE LEDGER MODES dip62r: {K_MODE} live -> paper (budget {why})"), alert: None },
        ]
    }

    /// a live regular buy landed (a fill)
    pub fn on_fill(&mut self) -> Vec<Out> { self.fills += 1; self.budget_check() }
    /// a live regular buy failed on chain: its fee
    pub fn on_failed(&mut self, fee: u64) -> Vec<Out> { self.failed += 1; self.fee_failed += fee; self.budget_check() }
    /// a live regular buy did not land (no fee)
    pub fn on_not_landed(&mut self) { self.not_landed += 1; }
    /// a live regular position's realized P&L (lamports)
    pub fn on_realized(&mut self, pnl: i64) -> Vec<Out> { self.realized += pnl; self.rz_n += 1; self.budget_check() }
    pub fn skip(&mut self, why: &'static str) { *self.skips.entry(why).or_default() += 1; }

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

    /// the 60 s status line's part ("" until a regular key was in the control file)
    pub fn line(&self) -> String {
        if !self.used { return String::new(); }
        format!(" | REGULAR KEY {}{}: size {:.3} SOL | live sent {} fills {} failed {} not landed {} | budgets: fills {}/{}, failed-buy fees {:.4}/{:.4} SOL, realized {:+.4} (cap -{:.4}, {} results){}{}",
            self.mode.s().to_uppercase(), if self.held && self.mode != RMode::Live { " (live HELD)" } else { "" }, sol(self.size), self.sent, self.fills, self.failed, self.not_landed,
            self.fills, self.max_fills, sol(self.fee_failed), sol(self.fee_cap), self.realized as f64 / 1e9, sol(self.loss_cap), self.rz_n,
            self.latch.map(|l| format!(" | BUDGET REACHED: {l}")).unwrap_or_default(),
            if self.skips.is_empty() { String::new() } else { format!(" | live skips {{{}}}", self.skips.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")) })
    }
    /// run_end's part (None until a regular key was in the control file)
    pub fn json(&self) -> Option<serde_json::Value> {
        self.used.then(|| serde_json::json!({K_MODE: self.mode.s(), "held": self.held, K_SIZE: self.size, "sent": self.sent, "fills": self.fills, "failed": self.failed, "not_landed": self.not_landed,
            "fee_failed": self.fee_failed, "realized": self.realized, "realized_n": self.rz_n, "latch": self.latch, "trips": self.trips,
            "limits": {K_FILLS: self.max_fills, K_FEE: self.fee_cap, K_LOSS: self.loss_cap}, "skips": self.skips, "ctl_changes": self.ctl_changes, "ctl_errors": self.ctl_errors}))
    }
}

// ---- the run's --max-buys: the hot regular fills are not counted ---------------------------------------------------------------
/// live regular buys (under the "regular" key) that landed: taken off ACCT.landed_buys for the --max-buys check
pub static REG_LANDED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// the landed buys --max-buys counts (pure)
pub fn buys_for_max(landed: u64, reg: u64) -> u64 { landed.saturating_sub(reg) }
/// the --max-buys stop (pure): max 0 = unlimited
pub fn max_buys_hit(max: u64, landed: u64, reg: u64) -> bool { max > 0 && buys_for_max(landed, reg) >= max }

// ---- the realized P&L of the live regular positions (spawn_realized_x's chain read reports here) ---------------------------------
static RZ_ON: AtomicBool = AtomicBool::new(false);
#[allow(clippy::type_complexity)]
static RZ: std::sync::Mutex<(Vec<Pk>, Vec<(Pk, i64, &'static str)>)> = std::sync::Mutex::new((Vec::new(), Vec::new()));
/// a live regular position's realized result is to come back here
pub fn rz_watch(mint: Pk) { RZ_ON.store(true, Ordering::SeqCst); RZ.lock().unwrap().0.push(mint); }
/// spawn_realized_x: true (and queued for the main loop) when `mint` is a watched live regular position; nothing ever watched = one load
pub fn rz_hook(mint: &Pk, pnl: i64, src: &'static str) -> bool {
    if !RZ_ON.load(Ordering::Relaxed) { return false; }
    let mut g = RZ.lock().unwrap();
    let Some(i) = g.0.iter().position(|m| m == mint) else { return false };
    g.0.swap_remove(i);
    g.1.push((*mint, pnl, src));
    true
}
/// the main loop: the results that came back
pub fn rz_drain() -> Vec<(Pk, i64, &'static str)> {
    if !RZ_ON.load(Ordering::Relaxed) { return Vec::new(); }
    std::mem::take(&mut RZ.lock().unwrap().1)
}
