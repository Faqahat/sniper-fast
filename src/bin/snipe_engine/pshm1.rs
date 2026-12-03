// =====================================================================================================================
// dip62n (owner 12-01; study ~/sniper-studies/sniper-premodel-1201/HOLDER_MODEL.md, out/FROZEN.txt; the independent check
// ~/sniper-studies/sniper-premodel-1201-verify/FINDINGS.md): ONE MORE ARM KIND ON THE PD7 MACHINERY, "hm1" (HM1, the HOLDER MODEL).
// The rule, the features, the trees and the paper are src/hm1.rs (pure). It starts in LOG (the shadow: decide and record
// everything, send nothing) and goes LIVE by its hot key only, exactly as SPLIT / DEVX (ps62m.rs).
//   --presend-live-hm1-preload FILE     the trained model (JSON, hm1_preload.py); the history tables are FILE + ".hist". Both are
//                                       re-read when their mtime changes (a bad file keeps the old one: presend_live_hm1_preload
//                                       {ok: false}). Without this flag the arm does not exist: every record, line, try and
//                                       filter-state hash is dip62m's.
//   --presend-live-hm1-size-sol X       the paper's size and a LIVE window's size at the start (default 0.20; (0, 2], <= --max-sol)
//   --presend-live-hm1-k N              tries per armed slot (default 4; 1..50)
//   needs --presend-live-predl7 on (the machinery is PD7's; the arm runs only while the "predl7" key is not off).
// WHERE IT RUNS. Its own thread: the executed gRPC feed hands it every pump tx (arbx::feeds::Hm1Tx: events, balances before /
//   after, tips, the other payers' failed pre-send tries); the thread keeps every followed token's holders and flow, builds the 83
//   inputs after each slot, scores them and plans the next slot. The main loop only takes its plans (one try_recv per executed tx):
//   nothing of the scoring is on the path of the other arms' sends. The scoring time of every decision is in its records ("us").
// HOT KEYS (the ledger control file, read with the "predl7" key; absent = the START value; a bad value: the old one stays +
//   presend_live_ledger_mode {ok: false, key, dip62n: true}; a change: one record and one line):
//     "hm1": off | log | live        absent = log. A "live" in the file at the run's FIRST read is HELD at log until the key reads
//                                    something else (write "log", then "live"). After a budget below was reached the same holds.
//     "hm1_size": SOL                the live size, and the size the EV is scaled to (absent = the start's; (0, 2], <= --max-sol)
//     "hm1_exit_slots": N            a live position's slot timer (1..40; absent = 1)
//     "hm1_version": "A" | "B"       the frozen EV cuts: A 0.0002 SOL (takes more trades), B 0.0006 (pickier). Absent = A
//     "hm1_cut": SOL                 the EV cut itself (0..0.05); when given it overrides the version's
//     "hm1_curve_min" / "hm1_curve_max": SOL   the curve band of a state (31 / 100; inside 31..100: the model knows no other)
//     "hm1_bag_curve": X             the holder's bag must be big enough to take the curve to <= X times (0.97 = price about -6%;
//                                    0.5..0.97: only bigger bags than the model was trained on, never smaller)
//     "hm1_holders": N               holders offered per token state, biggest first (4; 1..4)
//     "hm1_sold": F                  a try may fill only when the holder is at or under (1 - F) of its bag (0.5; 0.5..0.99)
//     "hm1_levels": [..]             the price levels the model may choose: the curve at the fill <= level x the curve at the decision
//                                    ([0.97, 0.94, 0.90] = price about -6 / -12 / -19%; any non-empty subset)
//     "hm1_windows": [..]            the windows it may choose (slots; [2, 8]; any non-empty subset)
//     "hm1_k": N                     tries per armed slot (absent = the start flag; 1..50)
//     "hm1_max_pos": N               paper positions open at a time (1; 1..4). LIVE is always one position (PD7's own cap)
//     "hm1_max_tok": N               tokens that send per slot, the best EV first (3; 1..10)
//     "hm1_verify": "snapshot" | "off"   THE LIVE INTERLOCK (absent = "snapshot"). The feeds carry no plain token transfers: a holder
//                                    that moved its tokens away outside a pump tx still looks whole here, and its EMPTY token
//                                    account passes the holder check at once (the try is then a plain dip buy: the study's
//                                    "no holder condition" control, which loses under stress). "snapshot": a live window arms only
//                                    when the true-balance book holds an RPC snapshot of the token (dip35's fam read, today taken
//                                    at T2 / re-arm arms) not older than 150 slots at the deciding state, showing the holder with
//                                    >= 90% of the bag; otherwise live_skip "hm1_unverified" (the shadow is unaffected). "off":
//                                    no such proof is asked (the owner's explicit choice).
//     "hm1_max_fills": N             its own budgets: live fills (30) ...
//     "hm1_fee_budget": SOL          ... failed-try fees of its live windows (0.30) ...
//     "hm1_loss_cap": SOL            ... realized loss of its live positions (0.30). A budget reached -> HM1 goes back to LOG by
//                                    itself (presend_live_hm1_budget); to continue: raise that key, write "log", then "live".
//   A decision keeps the numbers it was made with; hm1_max_tok / hm1_max_pos / the budgets act from the next slot / check.
//   dip62q (ps62q.rs; every one absent = off = dip62p): "hm1_missing": block | pass, "hm1_acct_fallback": off | on, "hm1_tier": off | log |
//     live with "hm1_tier_spec" / "hm1_tier_max" / "hm1_tier_ab" (the value-tiered size).
// log:  presend_live_hm1_arm when a chain begins (consecutive decisions on one token and holder = one chain = one window),
//       presend_live_hm1_result when it ends: every decision [state slot, level, window, EV, p2, p8, ns, v, scoring us, ...], every
//       armed slot [slot, tries, why withheld, the deciding state], the holder's sale ("dump": the slot gap from the deciding state,
//       the ms from the decision's hand-over to the sale's arrival, were tries in flight: "new" / "old" / "race" / "none"), the
//       paper fills at PD7's position rows behind the sale with a 1-slot ("fills") and a 5-slot ("fills_x5") exit at followers
//       x1.0 / 0.8 / 0.6, and the known bots that bought behind the sale ahead of each row ("rivals_ahead", "behind").
// live: log, plus a real PD7-style window per chain (presend_live_hm1_go {w | live_skip}): the same sender, routes, rate caps,
//       fee budget, deadline guard, breaker, pause window, kill switch, profit lock, toolmark filter, the blocklist (a listed
//       holder: no live window, the records say "bl": true), one position at a time across PD7 and all its kinds. Each try carries
//       the holder check (its token account <= (1 - sold) x bag, or closed) and pump's min-out for the price level: it can not fill
//       before the holder sold. Never in an unguarded run, never without the holder's real token account (--presend-live-tbal on).
// =====================================================================================================================
use super::*;
use super::ps52_predl7::{LiveW, Mode, Pd7W};
use super::ps55_mh1::Kv;
use arbx::hm1 as h1;

pub const KEY: &str = "hm1";
pub const KEY_SIZE: &str = "hm1_size";
pub const KEY_EXIT: &str = "hm1_exit_slots";
pub const KEY_VERSION: &str = "hm1_version";
pub const KEY_LEVELS: &str = "hm1_levels";
pub const KEY_WINDOWS: &str = "hm1_windows";
pub const KEY_VERIFY: &str = "hm1_verify";
/// the LIVE interlock: the true-balance book's RPC snapshot of the token must be at most this many slots older than the deciding state
pub const SNAP_SLOTS: u64 = 150;
pub const SIZE_DEF: u64 = 200_000_000;
pub const SIZE_MAX: u64 = 2_000_000_000;
pub const K_DEF: u32 = 4;
pub const EXIT_DEF: u64 = 1;
pub const EXIT_MAX: u64 = 40;
/// the worker looks at its two files' mtime this often
pub const FILE_CHECK: Duration = Duration::from_secs(10);

/// a numeric hot key: its name, range, whether it is an integer
pub struct PKey { pub name: &'static str, pub lo: f64, pub hi: f64, pub int: bool }
pub const NP: usize = 16;
pub const PKEYS: [PKey; NP] = [
    PKey { name: "hm1_cut", lo: 0.0, hi: 0.05, int: false }, PKey { name: "hm1_curve_min", lo: 31.0, hi: 100.0, int: false }, PKey { name: "hm1_curve_max", lo: 31.0, hi: 100.0, int: false },
    PKey { name: "hm1_bag_curve", lo: 0.5, hi: 0.97, int: false }, PKey { name: "hm1_holders", lo: 1.0, hi: 4.0, int: true }, PKey { name: "hm1_sold", lo: 0.5, hi: 0.99, int: false },
    PKey { name: "hm1_k", lo: 1.0, hi: 50.0, int: true }, PKey { name: "hm1_max_pos", lo: 1.0, hi: 4.0, int: true }, PKey { name: "hm1_max_tok", lo: 1.0, hi: 10.0, int: true },
    PKey { name: "hm1_max_fills", lo: 1.0, hi: 100_000.0, int: true }, PKey { name: "hm1_fee_budget", lo: 0.001, hi: 10.0, int: false }, PKey { name: "hm1_loss_cap", lo: 0.001, hi: 10.0, int: false },
    // dip62o: the holder read's knobs
    PKey { name: "hm1_snap_slots", lo: 1.0, hi: 3000.0, int: true }, PKey { name: "hm1_bag_share", lo: 0.5, hi: 1.0, int: false }, PKey { name: "hm1_read_ms", lo: 20.0, hi: 5000.0, int: true }, PKey { name: "hm1_read_rps", lo: 0.1, hi: 20.0, int: false },
];
pub const P_SNAP: usize = 12;
pub const P_SHARE: usize = 13;
pub const P_RMS: usize = 14;
pub const P_RPS: usize = 15;
/// "hm1_verify"
pub const V_OFF: u8 = 0;
pub const V_SNAP: u8 = 1;
pub const V_READ: u8 = 2;
/// an HM1 read is not started while this many largest-accounts reads are under way (the T2 / re-arm arms keep the rest of ps43::LARGEST_MAX)
pub const READ_INFLIGHT: u64 = 4;
pub const P_CUT: usize = 0;
pub const P_K: usize = 6;
pub const P_FILLS: usize = 9;
pub const P_FEE: usize = 10;
pub const P_LOSS: usize = 11;

/// every rule number now (PKEYS order), the version, the allowed levels / windows
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vals { pub num: [f64; NP], pub version: u8, pub levels: [bool; 3], pub windows: [bool; 2], /* the live interlock (V_OFF / V_SNAP / V_READ) */ pub verify: u8 }
impl Vals {
    /// the frozen setting (out/FROZEN.txt, primary "A") with `k` tries per slot
    pub fn start(k: u32) -> Vals { Vals { num: [h1::CUT_A, 31.0, 100.0, 0.97, 4.0, 0.5, k as f64, 1.0, 3.0, 30.0, 0.30, 0.30, SNAP_SLOTS as f64, 0.90, 400.0, 1.0], version: b'A', levels: [true; 3], windows: [true; 2], verify: V_READ } }
    pub fn cut_of(version: u8) -> f64 { if version == b'B' { h1::CUT_B } else { h1::CUT_A } }
    /// the rule's parameters at live size `size` (lamports) and the run's failed-try fee (lamports)
    pub fn params(&self, size: u64, fail_fee: u64) -> h1::Params {
        let n = &self.num;
        h1::Params { cand: h1::CandP { vs_lo: n[1], vs_hi: n[2], bag_curve: n[3], holders: n[4] as u32 }, cut: n[0], levels: self.levels, windows: self.windows, k: n[6] as u32, sold: n[5], max_tok: n[8] as u32, max_pos: n[7] as u32,
            size: size as f64 / 1e9, fail_fee: fail_fee as f64 / 1e9 }
    }
    pub fn pjson(i: usize, v: f64) -> serde_json::Value { if PKEYS[i].int { (v as i64).into() } else { v.into() } }
    pub fn levels_json(&self) -> serde_json::Value { h1::LEVELS.iter().zip(self.levels).filter(|x| x.1).map(|x| *x.0).collect::<Vec<f64>>().into() }
    pub fn verify_s(&self) -> &'static str { ["off", "snapshot", "read"][self.verify as usize] }
    pub fn windows_json(&self) -> serde_json::Value { h1::WINDOWS.iter().zip(self.windows).filter(|x| x.1).map(|x| *x.0).collect::<Vec<u64>>().into() }
    pub fn json(&self) -> serde_json::Value {
        let mut j = serde_json::Map::new();
        for (i, k) in PKEYS.iter().enumerate() { j.insert(k.name.into(), Self::pjson(i, self.num[i])); }
        j.insert(KEY_VERSION.into(), (self.version as char).to_string().into());
        j.insert(KEY_LEVELS.into(), self.levels_json()); j.insert(KEY_WINDOWS.into(), self.windows_json());
        j.insert(KEY_VERIFY.into(), self.verify_s().into());
        j.into()
    }
}
/// one numeric key's value in the control file (pure)
pub fn pparse(i: usize, x: &serde_json::Value) -> std::result::Result<f64, String> {
    let k = &PKEYS[i];
    x.as_f64().filter(|f| f.is_finite() && *f >= k.lo && *f <= k.hi && (!k.int || f.fract() == 0.0)).ok_or_else(|| format!("\"{}\": {x} ({} {}..{})", k.name, if k.int { "an integer" } else { "a number" }, k.lo, k.hi))
}
/// "hm1_levels" / "hm1_windows": a non-empty list of the allowed values, each once
fn set_parse<const N: usize>(name: &str, x: &serde_json::Value, allowed: &[f64; N]) -> std::result::Result<[bool; N], String> {
    let bad = || format!("\"{name}\": {x} (a non-empty list out of {allowed:?})");
    let a = x.as_array().filter(|a| !a.is_empty()).ok_or_else(bad)?;
    let mut out = [false; N];
    for v in a {
        let f = v.as_f64().ok_or_else(bad)?;
        let i = allowed.iter().position(|q| (q - f).abs() < 1e-9).ok_or_else(bad)?;
        if out[i] { return Err(bad()); }
        out[i] = true;
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq)]
pub struct HCfg { pub preload: Option<String>, pub size: u64, pub k: u32 }
impl Default for HCfg { fn default() -> HCfg { HCfg { preload: None, size: SIZE_DEF, k: K_DEF } } }
impl HCfg {
    pub fn on(&self) -> bool { self.preload.is_some() }
    /// the history tables' file: the preload's name + ".hist"
    pub fn hist_path(&self) -> Option<String> { self.preload.as_ref().map(|p| format!("{p}.hist")) }
    /// `flags` = pslive's D62NFLAGS (preload, size, k); `pd7_on` = --presend-live-predl7 on; `cap` = --max-sol, `live` = the run sends
    pub fn from_argv(argv: &[String], flags: &[&str; 3], pd7_on: bool, cap: u64, live: bool) -> Result<HCfg> {
        let has = |f: &str| argv.iter().skip(1).any(|x| x == f);
        let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
        for f in flags.iter() { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        let [f_pre, f_size, f_k] = *flags;
        let mut c = HCfg::default();
        let Some(pre) = arg(f_pre) else {
            if let Some(f) = [f_size, f_k].iter().find(|f| has(f)) { bail!("{f} needs {f_pre} FILE"); }
            return Ok(c);
        };
        if !pd7_on { bail!("{f_pre} needs --presend-live-predl7 on (the arm runs on PD7's machinery)"); }
        if let Some(v) = arg(f_size) {
            let x: f64 = v.parse().ok().filter(|x: &f64| x.is_finite()).with_context(|| format!("{f_size} {v}: not a number (SOL)"))?;
            c.size = (x * 1e9).round() as u64;
        }
        if c.size == 0 || c.size > SIZE_MAX { bail!("{f_size} must be in (0, 2] SOL"); }
        if live && c.size > cap { bail!("REFUSED: {f_size} {:.3} exceeds --max-sol (the per-buy cap)", c.size as f64 / 1e9); }
        if let Some(v) = arg(f_k) { c.k = v.parse::<u32>().ok().filter(|k| (1..=50).contains(k)).with_context(|| format!("{f_k} {v}: tries per armed slot, 1..50"))?; }
        c.preload = Some(pre);
        Ok(c)
    }
    pub fn json(&self) -> serde_json::Value { serde_json::json!({"preload": self.preload, "hist": self.hist_path(), "size": self.size, "k": self.k}) }
}

/// the control file's keys (pure). Err: not a JSON object (nothing changes)
#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Kv<Mode>, pub size: Kv<u64>, pub exit: Kv<u64>, pub par: [Kv<f64>; NP], pub version: Kv<u8>, pub levels: Kv<[bool; 3]>, pub windows: Kv<[bool; 2]>, pub verify: Kv<u8>, pub errs: Vec<(&'static str, String)> }
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut c = Ctl { mode: Kv::Absent, size: Kv::Absent, exit: Kv::Absent, par: [Kv::Absent; NP], version: Kv::Absent, levels: Kv::Absent, windows: Kv::Absent, verify: Kv::Absent, errs: Vec::new() };
    let get = |k: &str| o.get(k).filter(|x| !x.is_null());
    for (i, k) in PKEYS.iter().enumerate() {
        if let Some(x) = get(k.name) { c.par[i] = match pparse(i, x) { Ok(v) => Kv::Val(v), Err(e) => { c.errs.push((k.name, e)); Kv::Bad } }; }
    }
    if let Some(x) = get(KEY) { c.mode = match x.as_str().and_then(Mode::parse) { Some(m) => Kv::Val(m), None => { c.errs.push((KEY, format!("\"{KEY}\": {x} (off | log | live)"))); Kv::Bad } }; }
    let hi = SIZE_MAX.min(cap);
    if let Some(x) = get(KEY_SIZE) {
        c.size = match x.as_f64().filter(|f| f.is_finite()).map(|f| (f * 1e9).round()).filter(|l| *l >= 1.0 && *l <= hi as f64) {
            Some(l) => Kv::Val(l as u64),
            None => { c.errs.push((KEY_SIZE, format!("\"{KEY_SIZE}\": {x} (SOL, above 0 and <= {}{})", hi as f64 / 1e9, if hi < SIZE_MAX { " = --max-sol" } else { "" }))); Kv::Bad }
        };
    }
    if let Some(x) = get(KEY_EXIT) { c.exit = match x.as_u64().filter(|n| (1..=EXIT_MAX).contains(n)) { Some(n) => Kv::Val(n), None => { c.errs.push((KEY_EXIT, format!("\"{KEY_EXIT}\": {x} (an integer 1..{EXIT_MAX})"))); Kv::Bad } }; }
    if let Some(x) = get(KEY_VERSION) { c.version = match x.as_str() { Some("A") => Kv::Val(b'A'), Some("B") => Kv::Val(b'B'), _ => { c.errs.push((KEY_VERSION, format!("\"{KEY_VERSION}\": {x} (\"A\" | \"B\")"))); Kv::Bad } }; }
    if let Some(x) = get(KEY_LEVELS) { c.levels = match set_parse(KEY_LEVELS, x, &h1::LEVELS) { Ok(v) => Kv::Val(v), Err(e) => { c.errs.push((KEY_LEVELS, e)); Kv::Bad } }; }
    if let Some(x) = get(KEY_VERIFY) { c.verify = match x.as_str() { Some("snapshot") => Kv::Val(V_SNAP), Some("read") => Kv::Val(V_READ), Some("off") => Kv::Val(V_OFF), _ => { c.errs.push((KEY_VERIFY, format!("\"{KEY_VERIFY}\": {x} (\"read\" | \"snapshot\" | \"off\")"))); Kv::Bad } }; }
    if let Some(x) = get(KEY_WINDOWS) { c.windows = match set_parse(KEY_WINDOWS, x, &[2.0, 8.0]) { Ok(v) => Kv::Val(v), Err(e) => { c.errs.push((KEY_WINDOWS, e)); Kv::Bad } }; }
    Ok(c)
}

/// a live HM1 window as the SENDER sees it (inside its Pd7W): the price limit (the curve before our buy, lamports) and why this
/// slot's tries are withheld (set by the main loop with each plan; None: send)
#[derive(Clone, Debug, PartialEq)]
pub struct HW { pub lim: f64, pub wh: Option<&'static str> }
/// THE SENDER'S LIMIT of an HM1 try (after PD7's cap / group checks): Err = no try now, why
#[inline]
pub fn att_limit(w: &Pd7W, h: &HW, vsol: u64, vtok: u64, spend: u64, fr: f64) -> std::result::Result<(u64, f64, u64), &'static str> {
    if let Some(why) = h.wh { return Err(why); }
    // never a try without the on-chain holder check (it is the rule's condition)
    if w.hold.is_none() { return Err("hm1_no_check"); }
    h1::try_limit(h.lim, vsol as f64 * vtok as f64, spend, fr)
}

/// the sender's last test of a built HM1 try: it carries a Lighthouse instruction on the holder's token account `acct`
pub fn has_check(ixs: &[build::Ix], acct: Option<Pk>) -> bool {
    acct.is_some_and(|a| ixs.iter().any(|ix| ix.program == *LIGHTHOUSE && ix.accounts.first().is_some_and(|m| m.key == a)))
}

/// the worker's orders and answers
pub enum Msg { Params(Box<h1::Params>), On(bool), Stop(crossbeam_channel::Sender<()>) }
pub enum WOut {
    Plan(Box<h1::Plan>, Vec<h1::Res>),
    /// a file was read again: (what, ok, its meta or the error)
    Load(&'static str, bool, serde_json::Value),
    Stats(Box<(h1::Stats, usize, usize, usize)>),
}
enum Run { Thread { msg: crossbeam_channel::Sender<Msg>, out: crossbeam_channel::Receiver<WOut> }, Inline(Box<h1::Engine>) }

/// a preload file read again (`what`: "model" | "hist"): Ok(its meta) = it replaced the old one; Err(why) = the old one stays
pub fn reload(eng: &mut h1::Engine, what: &str, b: &[u8]) -> std::result::Result<serde_json::Value, serde_json::Value> {
    if what == "model" { h1::Model::from_bytes(b).map(|m| { let j = m.meta.clone(); eng.model = m; j }).map_err(serde_json::Value::from) }
    else { h1::Hist::from_bytes(b).map(|h| { let j = h.meta.clone(); eng.feat.hist = h; j }).map_err(serde_json::Value::from) }
}

/// the worker thread: the tap's transactions in, plans / results out; the two files re-read on their mtime every ~10 s
fn worker(mut eng: h1::Engine, tap: crossbeam_channel::Receiver<arbx::feeds::Hm1Tx>, msg: crossbeam_channel::Receiver<Msg>, out: crossbeam_channel::Sender<WOut>, paths: (String, String), check: Duration) {
    let mt = |p: &str| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let (mut m_mt, mut h_mt) = (mt(&paths.0), mt(&paths.1));
    let (mut checked, mut said) = (Instant::now(), Instant::now());
    loop {
        crossbeam_channel::select! {
            recv(tap) -> x => {
                let Ok(x) = x else { return };
                if let Some(plan) = eng.tx(x, &arbx::feeds::clock::now_ns) { let res = eng.take_res(); if out.send(WOut::Plan(Box::new(plan), res)).is_err() { return; } }
            }
            recv(msg) -> m => match m {
                Ok(Msg::Params(p)) => eng.p = *p,
                Ok(Msg::On(on)) => { eng.on = on; if !on { eng.book.clear(); } }
                Ok(Msg::Stop(ack)) => {
                    eng.book.finish(eng.slot(), eng.p.max_pos);
                    let res = eng.take_res();
                    let _ = out.send(WOut::Plan(Box::new(h1::Plan { slot: eng.slot() + 1, ..Default::default() }), res));
                    let _ = ack.send(());
                    return;
                }
                Err(_) => return,
            },
            default(Duration::from_millis(250).min(check)) => {}
        }
        if checked.elapsed() >= check {
            checked = Instant::now();
            let (a, b) = (mt(&paths.0), mt(&paths.1));
            for (i, (now, was, what)) in [(a, &mut m_mt, "model"), (b, &mut h_mt, "hist")].into_iter().enumerate() {
                if now == *was { continue; }
                *was = now;
                let got = std::fs::read(if i == 0 { &paths.0 } else { &paths.1 }).map_err(|e| serde_json::Value::from(e.to_string())).and_then(|b| reload(&mut eng, what, &b));
                let _ = match got { Ok(j) => out.send(WOut::Load(what, true, j)), Err(e) => out.send(WOut::Load(what, false, e)) };
            }
        }
        if said.elapsed() >= Duration::from_secs(5) { said = Instant::now(); let _ = out.send(WOut::Stats(Box::new((eng.st, eng.feat.tokens(), eng.feat.holders(), eng.book.armed_now())))); }
    }
}

/// what an armed chain remembers for its records
/// the holder proof of a chain: asked (a read is under way), or its answer
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Proof { Wait, Whole, No(&'static str) }
struct PendRead { cid: u64, holder: Pk, bag: f64, first_slot: u64, t_req: u64, at: Instant }

struct HNote { /* dip62q: the read's class, the holder's largest account in the read's own list (account, amount), the fallback account was used, the first decision's tier */
    class: &'static str, racct: Option<(Pk, u64)>, fb: bool, tier: Option<(super::ps62q::TierV, Option<&'static str>, bool)>,
    proof: Proof, read: serde_json::Value, last: Option<h1::Item>, mode: Mode, mint: Pk, holder: Pk, went: bool, live_w: Option<u64>, live_skip: Option<&'static str>, other: Option<&'static str>, pos_other: Option<&'static str>, bl: bool, size_live: u64 }

#[derive(Default)]
pub struct HStats {
    pub chains: u64, pub decs: u64, pub results: FxHashMap<&'static str, u64>, pub tries: u64, pub sent_slots: u64, pub slots: u64, pub withheld: FxHashMap<&'static str, u64>,
    /// the holders' sales: all, in a sent slot; by "in flight" class (new / old / race / none)
    pub sales: u64, pub sales_sent: u64, pub flight: FxHashMap<&'static str, u64>,
    /// the paper at row 10 per exit (1 slot, 5 slots): fills and SOL at followers x1.0 / x0.8; the same without the fresh-arm sales
    /// (in flight "race" / "none"); the row-10 fills with a known bot ahead of our place
    pub paper_n: [u64; 2], pub paper: [[f64; 2]; 2], pub nofresh_n: [u64; 2], pub nofresh: [[f64; 2]; 2], pub riv_fills: u64,
    pub other: FxHashMap<&'static str, u64>, pub pos_other: u64, pub bl: u64,
    pub live_windows: u64, pub live_skips: FxHashMap<&'static str, u64>, pub live_ends: FxHashMap<&'static str, u64>, pub live_fills: u64,
    /// the decisions' scoring time (microseconds): sum, max, count
    pub us_sum: u64, pub us_max: u32, pub us_n: u64,
    pub plans: u64, pub plans_dropped: u64,
}

/// the arm's state (inside the PD7 state; no preload flag = off: nothing below is ever read)
pub struct H1 {
    pub cfg: HCfg,
    pub mode: Mode,
    /// a "live" found at the run's first read, or after a budget was reached: held at log until the key reads something else
    pub held: bool,
    first_done: bool,
    pub size: u64, pub exit: u64,
    pub v: Vals, pub v0: Vals,
    run: Option<Run>,
    notes: FxHashMap<u64, HNote>,
    /// the chain (and its live window, 0: none) of a token
    by_mint: FxHashMap<Pk, (u64, u64)>,
    pub st: HStats,
    pub meta: [serde_json::Value; 2], pub reloads: [u64; 2], pub load_errs: [u64; 2], pub loaded: bool,
    pub ctl_changes: u64, pub ctl_errors: u64, pub key_changes: FxHashMap<&'static str, u64>, pub key_refused: FxHashMap<&'static str, u64>,
    /// its own budgets' counters: live fills, failed-try fees (lamports), realized P&L (lamports); the budget that sent it to log
    pub fills: u64, pub fee_failed: u64, pub realized: i64, pub latch: Option<&'static str>, pub trips: u64,
    /// the worker's last counters: (its stats, tokens, holders, armed chains)
    pub wst: (h1::Stats, usize, usize, usize),
    last_drain: Instant,
    /// dip62o: the holder reads under way (by token), the chains whose proof just came (their live window may arm at the next executed tx),
    /// the rate cap's bucket, the counters: by result, answered reads, their latency (ms) sum / max
    reads: FxHashMap<Pk, PendRead>, ready: Vec<u64>, bucket: (f64, Instant),
    pub rd: FxHashMap<&'static str, u64>, pub rd_n: u64, pub rd_ms: f64, pub rd_max: f64, pub rd_lost: u64,
    /// dip62q: "hm1_missing" / "hm1_acct_fallback" / "hm1_tier" and their counters (ps62q.rs; nothing until a key is in the control file)
    pub q: super::ps62q::QH,
}
impl H1 {
    pub fn new(cfg: &HCfg) -> H1 {
        H1 { cfg: cfg.clone(), mode: if cfg.on() { Mode::Log } else { Mode::Off }, held: false, first_done: false, size: cfg.size, exit: EXIT_DEF, v: Vals::start(cfg.k), v0: Vals::start(cfg.k), run: None, notes: FxHashMap::default(),
            by_mint: FxHashMap::default(), st: HStats::default(), meta: [serde_json::Value::Null, serde_json::Value::Null], reloads: [0; 2], load_errs: [0; 2], loaded: false, ctl_changes: 0, ctl_errors: 0,
            key_changes: FxHashMap::default(), key_refused: FxHashMap::default(), fills: 0, fee_failed: 0, realized: 0, latch: None, trips: 0, wst: Default::default(), last_drain: Instant::now(), reads: FxHashMap::default(), ready: Vec::new(), bucket: (1e9, Instant::now()), rd: FxHashMap::default(), rd_n: 0, rd_ms: 0.0, rd_max: 0.0, rd_lost: 0, q: Default::default() }
    }
    pub fn on(&self) -> bool { self.cfg.on() }
    /// the preload was read and the worker runs
    pub fn running(&self) -> bool { self.run.is_some() }
    /// the budget reached now, if any
    pub fn budget_hit(&self) -> Option<(&'static str, String)> {
        let n = &self.v.num;
        if self.fills >= n[P_FILLS] as u64 { return Some(("max_fills", format!("{} fills >= {}", self.fills, n[P_FILLS] as u64))); }
        if self.fee_failed as f64 >= n[P_FEE] * 1e9 { return Some(("fee_budget", format!("failed-try fees {:.6} SOL >= {:.6}", self.fee_failed as f64 / 1e9, n[P_FEE]))); }
        if -(self.realized as f64) >= n[P_LOSS] * 1e9 { return Some(("loss_cap", format!("realized {:+.6} SOL <= -{:.6}", self.realized as f64 / 1e9, n[P_LOSS]))); }
        None
    }
    fn send(&self, m: Msg) { if let Some(Run::Thread { msg, .. }) = &self.run { let _ = msg.send(m); } }
    /// disarm(): a live HM1 window ended: its counters, its record's part
    pub(super) fn end(&mut self, id: u64, w: &LiveW, why: &'static str) -> serde_json::Value {
        if let Some(x) = self.by_mint.get_mut(&w.mint) { if x.1 == id { x.1 = 0; } }
        *self.st.live_ends.entry(why).or_default() += 1;
        if why == "filled" { self.st.live_fills += 1; }
        serde_json::json!({"holder": b58(&w.holder), "arm_slot": w.arm_slot, "en_slot": w.en_slot, "stop": w.stop, "holder_before": w.bp, "holder_acct": w.acct.map(|a| b58(&a)), "variant": KEY})
    }
}

fn sorted(m: &FxHashMap<&'static str, u64>) -> String {
    let mut v: Vec<(&&str, &u64)> = m.iter().collect();
    v.sort();
    v.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")
}
fn map_json(m: &FxHashMap<&'static str, u64>) -> serde_json::Value { serde_json::Value::Object(m.iter().map(|(k, v)| (k.to_string(), serde_json::json!(v))).collect()) }
fn sol(l: u64) -> f64 { l as f64 / 1e9 }
fn sol6(x: f64) -> f64 { (x / 1e9 * 1e6).round() / 1e6 }

impl PsLive {
    /// the preload flag is given
    pub(super) fn hm1_on(&self) -> bool { self.pd7.as_ref().is_some_and(|d| d.h.on()) }

    /// the tests: swap the inline engine for THE REAL WORKER THREAD on a private tap (a run's own path); -> the tap's sender
    #[cfg(test)]
    pub(super) fn hm1_test_thread(&mut self, check: Duration) -> Option<crossbeam_channel::Sender<arbx::feeds::Hm1Tx>> {
        let d = self.pd7.as_mut()?;
        let Some(Run::Inline(eng)) = d.h.run.take() else { return None };
        let (ttx, trx) = crossbeam_channel::unbounded();
        let (mtx, mrx) = crossbeam_channel::unbounded();
        let (otx, orx) = crossbeam_channel::unbounded();
        let paths = (d.h.cfg.preload.clone()?, d.h.cfg.hist_path()?);
        std::thread::spawn(move || worker(*eng, trx, mrx, otx, paths, check));
        d.h.run = Some(Run::Thread { msg: mtx, out: orx });
        Some(ttx)
    }
    /// the tests: the inline engine's parameters now
    #[cfg(test)]
    pub(super) fn hm1_params_test(&self) -> Option<h1::Params> { match self.pd7.as_ref()?.h.run.as_ref()? { Run::Inline(e) => Some(e.p), _ => None } }

    /// the start (inside pd7_start, before the control file's first read): the model and the history, the worker, the start record
    pub(super) fn hm1_start(&mut self) {
        if !self.hm1_on() { return; }
        let (cfg, fail_fee, user) = { let d = self.pd7.as_ref().expect("on"); (d.h.cfg.clone(), self.cfg.fail_fee(), self.user) };
        let (mp, hp) = (cfg.preload.clone().unwrap_or_default(), cfg.hist_path().unwrap_or_default());
        let now = arbx::feeds::clock::now_ns();
        let model = std::fs::read(&mp).map_err(|e| format!("read {mp}: {e}")).and_then(|b| h1::Model::from_bytes(&b));
        let hist = std::fs::read(&hp).map_err(|e| format!("read {hp}: {e}")).and_then(|b| h1::Hist::from_bytes(&b));
        for (i, (what, path, got)) in [("model", &mp, model.as_ref().map(|m| m.meta.clone()).map_err(|e| e.clone())), ("hist", &hp, hist.as_ref().map(|h| h.meta.clone()).map_err(|e| e.clone()))].into_iter().enumerate() {
            match got {
                Ok(meta) => { if let Some(d) = self.pd7.as_mut() { d.h.meta[i] = meta.clone(); } self.rec(serde_json::json!({"ev": "presend_live_hm1_preload", "ok": true, "what": what, "path": path, "meta": meta, "start": true, "t": now})); }
                Err(e) => {
                    if let Some(d) = self.pd7.as_mut() { d.h.load_errs[i] += 1; }
                    self.rec(serde_json::json!({"ev": "presend_live_hm1_preload", "ok": false, "what": what, "path": path, "err": e, "start": true, "t": now}));
                    self.line(format!("DIP62N HM1: the {what} file did NOT load ({e}): HM1 does not run (no decision, no record) in this run"));
                }
            }
        }
        let p0 = Vals::start(cfg.k).params(cfg.size, fail_fee);
        let (tap, tbal, ung) = (!cfg!(test), self.cfg.c43.tbal, self.cfg.pd7.unguarded);
        if let (Ok(model), Ok(hist)) = (model, hist) {
            let eng = h1::Engine::new(model, hist, p0, cfg.size as f64 / 1e9, user);
            let run = if tap {
                match arbx::feeds::hm1_tap_on() {
                    Some(rx) => {
                        let (mtx, mrx) = crossbeam_channel::unbounded();
                        let (otx, orx) = crossbeam_channel::unbounded();
                        let paths = (mp.clone(), hp.clone());
                        match std::thread::Builder::new().name("hm1".into()).spawn(move || worker(eng, rx, mrx, otx, paths, FILE_CHECK)) { Ok(_) => Some(Run::Thread { msg: mtx, out: orx }), Err(e) => { self.line(format!("DIP62N HM1: its thread did not start ({e}): HM1 does not run")); None } }
                    }
                    None => { self.line("DIP62N HM1: the feed tap was already taken: HM1 does not run".to_string()); None }
                }
            } else { Some(Run::Inline(Box::new(eng))) };
            if let Some(d) = self.pd7.as_mut() { d.h.loaded = run.is_some(); d.h.run = run; }
        }
        let Some(d) = self.pd7.as_ref() else { return };
        let (v, meta, running) = (d.h.v, d.h.meta.clone(), d.h.running());
        self.rec(serde_json::json!({"ev": "presend_live_hm1_start", "cfg": {"size": cfg.size, "k": cfg.k, "size_live": cfg.size, "exit": EXIT_DEF, "exits_paper": h1::EXITS, "preload": mp, "hist": hp, "p": v.json()}, "mode": "log", "fail_fee": fail_fee,
            "model": meta[0], "history": meta[1], "running": running, "t": now}));
        let live_note = if ung { " | this run is UNGUARDED: HM1 can NOT go live (its holder check is its condition)" } else if !tbal { " | --presend-live-tbal is OFF: NO live window can arm (log is unaffected)" } else { "" };
        self.line(format!("DIP62N HM1 (arm kind \"hm1\", the HOLDER MODEL): model {mp} ({}), history {hp} ({}) | after every slot a token traded in (curve {}-{} SOL), its up to {} biggest holders whose bag would take the curve to <= {} x are scored; armed when p x value x size / 0.5 - {} tries x fee x slots > {} SOL (version {}) | sends in the next 2 or 8 slots or until the token trades again, best {} tokens per slot | fill: the holder at <= {} of its bag AND the curve <= 0.97 / 0.94 / 0.90 x the curve at the decision | paper {:.3} SOL, exits 1 and 5 slots | LOG at the start (hot keys \"hm1\": off | log | live, \"hm1_size\", \"hm1_exit_slots\", \"hm1_version\", \"hm1_cut\", \"hm1_curve_min\" ... \"hm1_loss_cap\"){}{live_note}",
            meta[0]["built_utc"], meta[1]["wallets"], v.num[1], v.num[2], v.num[4] as u32, v.num[3], v.num[P_K] as u32, v.num[P_CUT], v.version as char, v.num[8] as u32, 1.0 - v.num[5], sol(cfg.size), if running { "" } else { " | NOT RUNNING (a preload file did not load)" }));
    }

    /// the control file's keys (read with the "predl7" key; nothing without the preload flag)
    pub(super) fn hm1_ctl_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        if !self.hm1_on() { return; }
        let Ok(c) = got else { return };
        let now = arbx::feeds::clock::now_ns();
        let fail_fee = self.cfg.fail_fee();
        let (first, was, was_size, was_exit, size0, v0, was_v) = { let h = &mut self.pd7.as_mut().expect("on").h; let f = !h.first_done; h.first_done = true; (f, h.mode, h.size, h.exit, h.cfg.size, h.v0, h.v) };
        let mut nv = was_v;
        let mut errs: Vec<(&'static str, String)> = c.errs.clone();
        nv.version = match c.version { Kv::Absent => v0.version, Kv::Val(x) => x, Kv::Bad => was_v.version };
        for i in 0..NP { nv.num[i] = match c.par[i] { Kv::Absent => if i == P_CUT { Vals::cut_of(nv.version) } else { v0.num[i] }, Kv::Val(x) => x, Kv::Bad => was_v.num[i] }; }
        nv.levels = match c.levels { Kv::Absent => v0.levels, Kv::Val(x) => x, Kv::Bad => was_v.levels };
        nv.windows = match c.windows { Kv::Absent => v0.windows, Kv::Val(x) => x, Kv::Bad => was_v.windows };
        nv.verify = match c.verify { Kv::Absent => v0.verify, Kv::Val(x) => x, Kv::Bad => was_v.verify };
        // the cross rule: the curve band's low edge below its high edge (a pair that breaks it: both stay)
        if !(nv.num[1] < nv.num[2]) {
            for i in [1, 2] { if c.par[i] != Kv::Absent { errs.push((PKEYS[i].name, format!("\"hm1_curve_min\" {} must be below \"hm1_curve_max\" {}", nv.num[1], nv.num[2]))); } }
            nv.num[1] = was_v.num[1]; nv.num[2] = was_v.num[2];
        }
        for (k, e) in &errs {
            if let Some(d) = self.pd7.as_mut() { d.h.ctl_errors += 1; *d.h.key_refused.entry(*k).or_default() += 1; }
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip62n": true, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip62n: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let mut want = match c.mode { Kv::Absent => Mode::Log, Kv::Val(m) => m, Kv::Bad => was };
        {
            let h = &mut self.pd7.as_mut().expect("on").h;
            if c.mode == Kv::Val(Mode::Live) {
                if first { h.held = true; }
                if h.held { want = Mode::Log; }
            } else if c.mode != Kv::Bad { h.held = false; h.latch = None; }
        }
        if first && c.mode == Kv::Val(Mode::Live) {
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY, "err": "held", "kept": "log", "path": path, "dip62n": true, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip62n: \"{KEY}\": \"live\" HELD at log: it was in the control file when the run started (write \"log\", then \"live\")"));
        }
        let size = match c.size { Kv::Absent => size0, Kv::Val(n) => n, Kv::Bad => was_size };
        let exit = match c.exit { Kv::Absent => EXIT_DEF, Kv::Val(n) => n, Kv::Bad => was_exit };
        if want == was && size == was_size && exit == was_exit && nv == was_v { return; }
        self.hm1_set(want, size, exit, nv, Some(path), None);
        let _ = fail_fee;
    }

    /// apply a mode / size / exit / parameter set (the control file's, or a budget's "log"): the worker's orders, the record, the line
    fn hm1_set(&mut self, want: Mode, size: u64, exit: u64, nv: Vals, path: Option<&str>, budget: Option<&'static str>) {
        let now = arbx::feeds::clock::now_ns();
        let fail_fee = self.cfg.fail_fee();
        let Some(d) = self.pd7.as_mut() else { return };
        let (was, was_size, was_exit, was_v) = (d.h.mode, d.h.size, d.h.exit, d.h.v);
        let ends: Vec<u64> = if was == Mode::Live && want != Mode::Live { d.live_ids_of(h1::KIND) } else { Vec::new() };
        d.h.mode = want; d.h.size = size; d.h.exit = exit; d.h.v = nv; d.h.ctl_changes += 1;
        let mut ch: Vec<(&'static str, serde_json::Value, serde_json::Value)> = Vec::new();
        if want != was { ch.push((KEY, was.s().into(), want.s().into())); }
        if size != was_size { ch.push((KEY_SIZE, sol(was_size).into(), sol(size).into())); }
        if exit != was_exit { ch.push((KEY_EXIT, was_exit.into(), exit.into())); }
        for i in 0..NP { if nv.num[i] != was_v.num[i] { ch.push((PKEYS[i].name, Vals::pjson(i, was_v.num[i]), Vals::pjson(i, nv.num[i]))); } }
        if nv.version != was_v.version { ch.push((KEY_VERSION, (was_v.version as char).to_string().into(), (nv.version as char).to_string().into())); }
        if nv.levels != was_v.levels { ch.push((KEY_LEVELS, was_v.levels_json(), nv.levels_json())); }
        if nv.windows != was_v.windows { ch.push((KEY_WINDOWS, was_v.windows_json(), nv.windows_json())); }
        if nv.verify != was_v.verify { ch.push((KEY_VERIFY, was_v.verify_s().into(), nv.verify_s().into())); }
        for (k, _, _) in &ch { *d.h.key_changes.entry(*k).or_default() += 1; }
        // the worker: the rule's numbers (decisions from now on), on / off (off: its chains go without a record)
        let p = nv.params(size, fail_fee);
        if want == Mode::Off && was != Mode::Off { d.h.notes.clear(); d.h.by_mint.clear(); }
        match d.h.run.as_mut() {
            Some(Run::Inline(e)) => { e.p = p; e.on = want != Mode::Off; if want == Mode::Off { e.book.clear(); } }
            Some(Run::Thread { .. }) => { d.h.send(Msg::Params(Box::new(p))); if (want == Mode::Off) != (was == Mode::Off) { d.h.send(Msg::On(want != Mode::Off)); } }
            None => {}
        }
        for id in ends { self.disarm(id, "predl7_mode"); }
        let obj = |new: bool| serde_json::Value::Object(ch.iter().map(|(k, a, b)| (k.to_string(), if new { b.clone() } else { a.clone() })).collect());
        let mut r = serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62n": obj(true), "was": {"dip62n": obj(false)}, "path": path, "t": now});
        if let Some(b) = budget { r["budget"] = b.into(); }
        self.rec(r);
        self.line(format!("  PRESEND LIVE LEDGER MODES dip62n: {}{}{}{}", ch.iter().map(|(k, a, b)| format!("{k} {a} -> {b}")).collect::<Vec<_>>().join(", "), path.map(|p| format!(" ({p})")).unwrap_or_default(),
            if want == Mode::Live && was != Mode::Live { if nv.verify != V_OFF { " | LIVE: real PD7-style windows for HM1's decisions, each try with the on-chain holder check and the price limit; ONLY for a holder that chain data shows whole (\"hm1_verify\": read = a read at the arm, snapshot = one the book happens to hold)" } else { " | LIVE: real PD7-style windows for HM1's decisions, each try with the on-chain holder check and the price limit | \"hm1_verify\" is OFF: a holder that moved its tokens away outside a pump tx is NOT detected (its try is a plain dip buy)" } } else { "" },
            if ch.iter().any(|c| c.0 != KEY && c.0 != KEY_EXIT) { " | the rule's numbers hold for decisions made FROM NOW ON" } else { "" }));
    }

    /// the "predl7" key went off: every live HM1 window ends; the chains go without a record
    pub(super) fn hm1_pd7_off(&mut self) {
        let Some(d) = self.pd7.as_mut().filter(|d| d.h.on()) else { return };
        let ids = d.live_ids_of(h1::KIND);
        d.h.notes.clear(); d.h.by_mint.clear();
        if let Some(Run::Inline(e)) = d.h.run.as_mut() { e.book.clear(); }
        for id in ids { self.disarm(id, "predl7_mode"); }
    }

    /// ONE EXECUTED TX on the main loop (before PD7's own rule): the worker's plans and results; a live window's holder selling
    pub(super) fn hm1_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let Some(d) = self.pd7.as_mut() else { return };
        if !d.h.running() { return; }
        // the tests' run: the engine is fed here, from the same tx (a run: the feed's tap feeds the worker thread)
        if matches!(d.h.run, Some(Run::Inline(_))) && x.ok {
            let payer = a.tx.keys.first().copied().unwrap_or_default();
            self.hm1_test_feed(arbx::feeds::Hm1Tx { slot: a.slot, idx: x.index as u32, t_rx: a.t_rx, ok: true, payer, cup: None, trades: x.trades.clone(), creates: x.creates.clone(), mayhem: x.mayhem, ..Default::default() });
        }
        self.hm1_drain(Some((launch_of, reactive_open)));
        // dip62o: the holder reads past their time; the chains whose proof just came: their live window arms now (the slots left)
        self.hm1_read_sweep();
        let ready = self.pd7.as_mut().map(|d| std::mem::take(&mut d.h.ready)).unwrap_or_default();
        for cid in ready {
            let Some(d) = self.pd7.as_ref() else { break };
            let Some(n) = d.h.notes.get(&cid) else { continue };
            if n.went || d.h.mode != Mode::Live || n.mode != Mode::Live || d.h.by_mint.get(&n.mint).is_none_or(|x| x.0 != cid) { continue; }
            let Some(it) = n.last.clone() else { continue };
            let slot = a.slot.max(it.dec.s + 1);
            if slot > it.dec.last() { continue; }
            self.hm1_go(&it, slot, launch_of, reactive_open);
        }
        // a live window's holder sells: the tries built so far decide; the sender stops 30 ms later (PD7's "holder down" stop). The
        // next state's decision arms again if the model still wants the token
        if !x.ok { return; }
        let Some(d) = self.pd7.as_mut() else { return };
        if d.h.by_mint.is_empty() && d.h.q.lw_mint.is_empty() { return; }
        for e in x.trades.iter().filter(|e| !e.buy && e.tok != 0) {
            // dip62q: the holder of a live window (armed now or ended) sells: the feed's place of its sale (a fill before it = "spurious")
            if let Some(i) = d.h.q.lw_mint.get(&e.mint).copied().and_then(|wid| d.h.q.lw.get_mut(&wid)) { if i.holder == e.user && i.sale.is_none() { i.sale = Some((a.slot, x.index as u32)); } }
            let Some(&(_, id)) = d.h.by_mint.get(&e.mint) else { continue };
            let Some(w) = d.wins.get_mut(&id).filter(|w| w.holder == e.user) else { continue };
            if w.stop.is_none() { w.stop = Some("holder_sold"); }
            if let Some(w) = self.wins.get_mut(&id) { if w.stop_at.is_none() { w.stop_at = Some(Instant::now() + Duration::from_millis(WHALE_SELL_MS)); } }
            let stop_ns = arbx::fast::mono_ns() + WHALE_SELL_MS * 1_000_000;
            if let Some(s) = self.sh.wins.lock().unwrap().iter_mut().find(|s| s.id == id) { s.stop_ns = s.stop_ns.min(stop_ns); }
        }
    }

    /// the tests' feed (and hm1_exec's in a test run): one tap record into the inline engine; its plan waits for the next drain
    pub(super) fn hm1_test_feed(&mut self, x: arbx::feeds::Hm1Tx) {
        let Some(Run::Inline(e)) = self.pd7.as_mut().and_then(|d| d.h.run.as_mut()) else { return };
        if let Some(plan) = e.tx(x, &arbx::feeds::clock::now_ns) { let res = e.take_res(); self.hm1_q.push(WOut::Plan(Box::new(plan), res)); }
    }

    /// take the worker's answers. `live`: the main loop's closures (None: from the tick: nothing can arm live)
    #[allow(clippy::type_complexity)]
    pub(super) fn hm1_drain(&mut self, live: Option<(&dyn Fn(&Pk) -> Option<Launch>, &dyn Fn(&Pk) -> bool)>) {
        let mut outs: Vec<WOut> = std::mem::take(&mut self.hm1_q);
        {
            let Some(d) = self.pd7.as_mut() else { return };
            d.h.last_drain = Instant::now();
            if let Some(Run::Thread { out, .. }) = &d.h.run { while let Ok(o) = out.try_recv() { outs.push(o); if outs.len() >= 4096 { break; } } }
        }
        for o in outs {
            match o {
                WOut::Plan(plan, res) => {
                    let off = self.pd7.as_ref().is_none_or(|d| d.mode == Mode::Off || d.h.mode == Mode::Off);
                    if off { if let Some(d) = self.pd7.as_mut() { d.h.st.plans_dropped += 1; } continue; }
                    if let Some(d) = self.pd7.as_mut() { d.h.st.plans += 1; }
                    self.hm1_plan(*plan, live);
                    for r in res { self.hm1_result(r); }
                }
                WOut::Load(what, ok, meta) => {
                    let i = if what == "model" { 0 } else { 1 };
                    let now = arbx::feeds::clock::now_ns();
                    let path = self.pd7.as_ref().map(|d| if i == 0 { d.h.cfg.preload.clone() } else { d.h.cfg.hist_path() }).unwrap_or_default();
                    if let Some(d) = self.pd7.as_mut() { if ok { d.h.reloads[i] += 1; d.h.meta[i] = meta.clone(); } else { d.h.load_errs[i] += 1; } }
                    if ok {
                        self.rec(serde_json::json!({"ev": "presend_live_hm1_preload", "ok": true, "what": what, "path": path, "meta": meta, "start": false, "t": now}));
                        self.line(format!("  PRESEND LIVE HM1 PRELOAD reloaded: the {what} file ({meta})"));
                    } else {
                        self.rec(serde_json::json!({"ev": "presend_live_hm1_preload", "ok": false, "what": what, "path": path, "err": meta, "kept": true, "start": false, "t": now}));
                        self.line(format!("  PRESEND LIVE HM1 PRELOAD NOT loaded: the {what} file ({meta}): the old one stays"));
                    }
                }
                WOut::Stats(s) => { if let Some(d) = self.pd7.as_mut() { d.h.wst = *s; } }
            }
        }
    }

    /// ONE SLOT'S PLAN: the chains that ended (their live windows go), the new chains' arm records, each armed chain's verdict for
    /// this slot (a live window: its reference, ceiling, limit, withheld or not)
    #[allow(clippy::type_complexity)]
    fn hm1_plan(&mut self, plan: h1::Plan, live: Option<(&dyn Fn(&Pk) -> Option<Launch>, &dyn Fn(&Pk) -> bool)>) {
        for (id, mint, why) in &plan.ended {
            let Some(d) = self.pd7.as_mut() else { return };
            let Some(&(cid, wid)) = d.h.by_mint.get(mint) else { continue };
            if cid != *id { continue; }
            d.h.by_mint.remove(mint);
            if wid != 0 && d.wins.contains_key(&wid) { self.disarm(wid, match *why { "expired" => "expired", "sale" => "holder_sold", _ => "hm1_state" }); }
        }
        for it in &plan.items {
            if it.new_chain { self.hm1_arm(it, plan.slot, plan.close_us, live.map(|l| l.0)); }
            let Some(d) = self.pd7.as_mut() else { return };
            if it.new_dec { d.h.st.decs += 1; d.h.st.us_sum += it.dec.us as u64; d.h.st.us_n += 1; d.h.st.us_max = d.h.st.us_max.max(it.dec.us); }
            let Some(n) = d.h.notes.get(&it.id) else { continue };
            if d.h.mode != Mode::Live || n.mode != Mode::Live { continue; }
            let wid = d.h.by_mint.get(&it.dec.mint).filter(|x| x.0 == it.id).map_or(0, |x| x.1);
            if wid != 0 && d.wins.contains_key(&wid) {
                // the armed window follows the chain's newest decision: its reference, ceiling, limit, last slot; this slot's verdict
                let en = it.dec.last();
                if let Some(w) = d.wins.get_mut(&wid) { w.en_slot = en; }
                if let Some(w) = self.wins.get_mut(&wid) { w.en_slot = en; }
                if let Some(s) = self.sh.wins.lock().unwrap().iter_mut().find(|s| s.id == wid) {
                    s.en_slot = en;
                    if let Some(p) = s.pd7.as_mut() {
                        p.ref_vsol = it.dec.vref; p.bal = it.dec.bag;
                        if let Some(h) = p.hold.as_mut() { h.1 = it.dec.ceiling(); }
                        if let Some(h) = p.h.as_mut() { h.lim = it.dec.limit(); h.wh = it.why.map(|_| "hm1_max_tok"); }
                    }
                }
            } else if !n.went {
                if n.proof == Proof::Wait { if let Some(n) = d.h.notes.get_mut(&it.id) { n.last = Some(it.clone()); } }
                else if let Some((launch_of, reactive_open)) = live { self.hm1_go(it, plan.slot, launch_of, reactive_open); }
            }
        }
    }

    /// A CHAIN BEGINS: its record and line
    fn hm1_arm(&mut self, it: &h1::Item, slot: u64, close_us: u32, launch_of: Option<&dyn Fn(&Pk) -> Option<Launch>>) {
        let dec = &it.dec;
        let Some(d) = self.pd7.as_ref() else { return };
        let (mode, size, size_live) = (d.h.mode, d.h.cfg.size, d.h.size);
        if mode == Mode::Off { return; }
        let label = |me: &PsLive, id: u64| if me.rearm_w(id) { "rearm" } else if me.pd7_w(id) { me.pd7_kind(id) } else if me.wd_win(id).is_some() { "wide" } else { "t2" };
        let other = self.armed.get(&dec.mint).map(|id| label(self, *id));
        let pos_other = self.pos.get(&dec.mint).map(|p| label(self, p.w));
        let launch = launch_of.and_then(|f| f(&dec.mint));
        let bl = self.bl_listed(&dec.holder);
        let mut r = serde_json::json!({"ev": "presend_live_hm1_arm", "mode": mode.s(), "kind": KEY, "id": it.id, "mint": b58(&dec.mint), "wallet": b58(&dec.holder), "holder": b58(&dec.holder), "slot": dec.s, "t": arbx::feeds::clock::now_ns(),
            "curve": sol6(dec.vref), "bag": dec.bag, "bag_pct": (dec.bag / pl::SUPPLY * 1e4).round() / 100.0, "rank": dec.rank, "ceiling": dec.ceiling(), "level": h1::LEVELS[dec.r], "limit": sol6(dec.limit()),
            "window": {"first_slot": dec.s + 1, "last_slot": dec.last(), "slots": dec.n}, "k": dec.k, "size": size,
            "score": {"ev": dec.ev, "p2": dec.sc.p2, "p8": dec.sc.p8, "ns": dec.sc.ns, "v": dec.sc.v, "us": dec.us, "cands": dec.ncand},
            "launch": psrearm::launch_refusal(launch.as_ref(), self.allow_holder), "armed_other": other, "pos_other": pos_other, "send_slot": slot, "close_us": close_us});
        if bl { r["bl"] = true.into(); }
        if size_live != size { r["size_live"] = size_live.into(); }
        // dip62q: the first decision's value tier (None while "hm1_tier" is off): log and live alike, the would-size / would-skip
        let (q_used, tier) = (d.h.q.used, d.h.q.tier_for(dec, size_live, d.size_cap));
        let tier_mode = d.h.q.tier;
        if let Some((t, arm, acts)) = &tier { r["tier"] = t.json(tier_mode, *arm); if !*acts { r["tier"]["acts"] = false.into(); } }
        if let Some(d) = self.pd7.as_mut() {
            if let Some((t, _, acts)) = &tier { d.h.q.note_tier(t, *acts); }
            let s = &mut d.h.st;
            s.chains += 1;
            if let Some(o) = other { *s.other.entry(o).or_default() += 1; }
            if pos_other.is_some() { s.pos_other += 1; }
            if bl { s.bl += 1; }
            if d.h.notes.len() > 8192 { d.h.notes.clear(); }
            d.h.notes.insert(it.id, HNote { class: "pending", racct: None, fb: false, tier, proof: Proof::Wait, read: serde_json::Value::Null, last: None, mode, mint: dec.mint, holder: dec.holder, went: false, live_w: None, live_skip: None, other, pos_other, bl, size_live });
            d.h.by_mint.insert(dec.mint, (it.id, 0));
        }
        self.hm1_proof_start(it);
        // dip62q: the read's class as far as the arm knows it (a read under way: "pending"; its answer is in the go / result records)
        if q_used { r["read_class"] = self.pd7.as_ref().and_then(|d| d.h.notes.get(&it.id)).map_or("pending", |n| n.class).into(); }
        self.rec(r);
        self.line(format!("  PRESEND LIVE HM1 WOULD-ARM {} wallet {} holds {:.2}% of supply | curve {:.2} SOL | EV {:+.5} SOL (p2 {:.3} p8 {:.3} v {:+.4}) -> level {} window {} slots (send slots {}..{}) | {} tries/slot, {:.3} SOL | scored in {} us{}{}",
            b58(&dec.mint), &b58(&dec.holder)[..8], dec.bag / pl::SUPPLY * 100.0, dec.vref / 1e9, dec.ev, dec.sc.p2, dec.sc.p8, dec.sc.v[dec.r], h1::LEVELS[dec.r], dec.n, dec.s + 1, dec.last(), dec.k, sol(size_live), dec.us,
            if bl { " | the wallet is on the blocklist (no live window)" } else { "" }, if mode == Mode::Live { " | live" } else { " | log: nothing sent" }));
    }

    /// dip62o THE HOLDER PROOF of a new chain (log and live alike: the shadow measures the reads). "off": none asked. "snapshot":
    /// only a snapshot the true-balance book happens to hold (not older than hm1_snap_slots). "read": a largest-accounts read now,
    /// through the T2 / re-arm arm's own reader (ps43 Cmd::Largest: --presend-live-tbal on, --presend-live-tbal-src largest), asynchronous:
    /// its answer comes back to the main loop as any other (hm1_read_done). Rate cap hm1_read_rps (its own bucket) and never while
    /// READ_INFLIGHT reads are under way: a capped read = no proof
    fn hm1_proof_start(&mut self, it: &h1::Item) {
        let dec = &it.dec;
        let now = arbx::feeds::clock::now_ns();
        let Some(d) = self.pd7.as_ref() else { return };
        let (v, mode) = (d.h.v, d.h.mode);
        let (max_age, share) = (v.num[P_SNAP] as u64, v.num[P_SHARE]);
        let done = |me: &mut PsLive, proof: Proof, res: &'static str, src: &'static str| {
            if let Some(d) = me.pd7.as_mut() {
                *d.h.rd.entry(res).or_default() += 1;
                if let Some(n) = d.h.notes.get_mut(&it.id) { n.proof = proof; n.class = res; n.read = serde_json::json!({"verify": v.verify_s(), "result": res, "src": src, "req_t": now, "slots_lost": 0}); }
            }
        };
        if v.verify == V_OFF { if let Some(n) = self.pd7.as_mut().and_then(|d| d.h.notes.get_mut(&it.id)) { n.proof = Proof::Whole; n.class = "none"; } return; }
        if v.verify == V_SNAP {
            let fresh = self.tbook().is_some_and(|b| b.snap(&dec.mint).is_some_and(|s| s.0 + max_age >= dec.s));
            let whole = fresh && self.tbook().is_some_and(|b| b.true_balance(&dec.mint, &dec.holder).is_some_and(|x| x as f64 >= share * dec.bag));
            return if whole { done(self, Proof::Whole, "whole", "book") } else if fresh { done(self, Proof::No("hm1_moved"), "moved", "book") } else { done(self, Proof::No("hm1_unverified"), "none", "book") };
        }
        // "read"
        if !self.cfg.c43.tbal_largest || self.d43.book.is_none() { return done(self, Proof::No("hm1_read_unavailable"), "unavailable", "read"); }
        let d = self.pd7.as_mut().expect("on");
        let rps = v.num[P_RPS];
        let cap = rps.max(1.0);
        d.h.bucket.0 = (d.h.bucket.0 + d.h.bucket.1.elapsed().as_secs_f64() * rps).min(cap);
        d.h.bucket.1 = Instant::now();
        if d.h.reads.contains_key(&dec.mint) || d.h.bucket.0 < 1.0 || ps43::LARGEST_INFLIGHT.load(Ordering::SeqCst) >= READ_INFLIGHT { return done(self, Proof::No("hm1_read_capped"), "capped", "read"); }
        d.h.bucket.0 -= 1.0;
        d.h.reads.insert(dec.mint, PendRead { cid: it.id, holder: dec.holder, bag: dec.bag, first_slot: dec.s + 1, t_req: now, at: Instant::now() });
        if let Some(n) = d.h.notes.get_mut(&it.id) { n.last = Some(it.clone()); n.read = serde_json::json!({"verify": "read", "result": "pending", "src": "read", "req_t": now}); }
        let _ = mode;
        let curve = self.launches.get(&dec.mint).map_or([0u8; 32], |l| l.bonding_curve);
        self.exec(Cmd::Largest(Box::new(ps43::LargestReq { w: 0, mint: dec.mint, curve, at: Instant::now() })));
    }

    /// a holder read ended (`res`): its record, the chain's proof, the counters; a "whole" chain arms live at the next executed tx
    fn hm1_read_end(&mut self, mint: &Pk, res: &'static str, got: Option<u64>, ms: f64, answered: bool, racct: Option<(Pk, u64)>) {
        let now = arbx::feeds::clock::now_ns();
        // dip62q "hm1_missing": "pass": a read that does not list the holder proves it whole ONLY when the book knows its real account
        // holding the bag (PD7's own account rule); nothing of this while the key is "block"
        let miss_ok = (res == "missing" && self.pd7.as_ref().is_some_and(|d| d.h.q.missing_pass)).then(|| self.pd7.as_ref().and_then(|d| d.h.reads.get(mint)).is_some_and(|p| self.pd7_acct(mint, &p.holder, p.bag).is_some()));
        let Some(d) = self.pd7.as_mut() else { return };
        let Some(p) = d.h.reads.remove(mint) else { return };
        let lost = d.clock.saturating_sub(p.first_slot);
        *d.h.rd.entry(res).or_default() += 1;
        if answered { d.h.rd_n += 1; d.h.rd_ms += ms; d.h.rd_max = d.h.rd_max.max(ms); }
        let proof = if res == "whole" { Proof::Whole } else { match miss_ok {
            Some(true) => { d.h.q.n_missing_pass += 1; Proof::Whole }
            Some(false) => { d.h.q.n_missing_noacct += 1; Proof::No("hm1_missing_no_acct") }
            None => Proof::No(match res { "moved" => "hm1_moved", "missing" => "hm1_moved", "timeout" => "hm1_read_timeout", _ => "hm1_read_error" }) } };
        let mut info = serde_json::json!({"verify": "read", "result": res, "src": "read", "req_t": p.t_req, "ans_t": now, "ms": (ms * 10.0).round() / 10.0, "slots_lost": lost,
            "holder_now": got, "share": got.map(|g| (g as f64 / p.bag.max(1.0) * 1e4).round() / 1e4)});
        if let Some(ok) = miss_ok { info["missing_pass"] = ok.into(); }
        let alive = d.h.notes.get_mut(&p.cid).map(|n| { n.proof = proof; n.class = res; n.racct = racct; n.read = info.clone(); n.mode });
        if alive.is_some() { d.h.rd_lost += lost; d.h.ready.push(p.cid); }
        let mut r = info;
        r["ev"] = "presend_live_hm1_read".into(); r["id"] = p.cid.into(); r["mint"] = b58(mint).into(); r["holder"] = b58(&p.holder).into(); r["bag"] = p.bag.into();
        r["mode"] = alive.map(|m| m.s()).into(); r["chain_ended"] = alive.is_none().into(); r["t"] = now.into();
        self.rec(r);
        if res != "whole" && miss_ok == Some(true) { self.line(format!("  PRESEND LIVE HM1 READ {} wallet {}: missing ({ms:.0} ms): PASSED (hm1_missing pass: the book holds its account with the bag)", b58(mint), &b58(&p.holder)[..8])); }
        else if res != "whole" { self.line(format!("  PRESEND LIVE HM1 READ {} wallet {}: {res}{} ({ms:.0} ms): no live window", b58(mint), &b58(&p.holder)[..8], got.map(|g| format!(" (it holds {:.0}% of the bag)", g as f64 / p.bag.max(1.0) * 100.0)).unwrap_or_default())); }
    }
    /// the largest-accounts read's answer (ps43 largest_done; nothing unless HM1 asked for this token): the holder's accounts IN THE
    /// READ'S OWN LIST decide (a holder not among the token's largest accounts no longer holds a bag of this size)
    pub(super) fn hm1_read_done(&mut self, r: &ps43::LargestRes) {
        let Some(d) = self.pd7.as_ref() else { return };
        let Some(p) = d.h.reads.get(&r.req.mint) else { return };
        let share = d.h.v.num[P_SHARE];
        match &r.read {
            Err(_) => self.hm1_read_end(&r.req.mint, "error", None, r.ms, true, None),
            Ok((_, hold)) => {
                let (have, sum) = hold.iter().filter(|h| h.0 == p.holder).fold((false, 0u64), |a, h| (true, a.1 + h.2));
                let res = if !have { "missing" } else if sum as f64 >= share * p.bag { "whole" } else { "moved" };
                // dip62q: the holder's largest account in the read's own list (the account fallback's source)
                let racct = hold.iter().filter(|h| h.0 == p.holder && h.1 != [0u8; 32]).max_by_key(|h| h.2).map(|h| (h.1, h.2));
                self.hm1_read_end(&r.req.mint, res, have.then_some(sum), r.ms, true, racct);
            }
        }
    }
    /// the reads older than hm1_read_ms: "timeout" (a later answer still goes into the book, never into a live window)
    fn hm1_read_sweep(&mut self) {
        let Some(d) = self.pd7.as_ref().filter(|d| !d.h.reads.is_empty()) else { return };
        let ms = d.h.v.num[P_RMS];
        let late: Vec<(Pk, f64)> = d.h.reads.iter().filter(|(_, p)| p.at.elapsed().as_secs_f64() * 1e3 >= ms).map(|(m, p)| (*m, p.at.elapsed().as_secs_f64() * 1e3)).collect();
        for (m, el) in late { self.hm1_read_end(&m, "timeout", None, el, false, None); }
    }
    /// the tests: make every read under way `ms` older
    #[cfg(test)]
    pub(super) fn hm1_test_age_reads(&mut self, ms: u64) { if let Some(d) = self.pd7.as_mut() { for p in d.h.reads.values_mut() { p.at -= Duration::from_millis(ms); } } }

    /// THE FIRST SEND SLOT of a chain in live mode: a real window when no global rule blocks it
    fn hm1_go(&mut self, it: &h1::Item, slot: u64, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let dec = &it.dec;
        let launch = launch_of(&dec.mint);
        // THE LIVE INTERLOCK ("hm1_verify"): the feeds carry no plain transfers, so only chain data proves that the holder still holds
        // its bag: the chain's proof (hm1_proof_start: a read at the arm, a snapshot in the book, or none asked)
        let proof = self.pd7.as_ref().and_then(|d| d.h.notes.get(&it.id)).map_or(Proof::No("hm1_unverified"), |n| n.proof);
        let proven = proof == Proof::Whole;
        let why_not = match proof { Proof::No(w) => w, _ => "hm1_unverified" };
        // dip62q (each nothing while its key is off): THE VALUE TIER of this decision (live: its size, or no window); THE ACCOUNT FALLBACK
        // (every rule passed, only the book has no account of the holder: the read's own, when it holds >= 90% of the bag)
        let (q_used, q_tier, q_fb, size_flat, cap, racct, class) = self.pd7.as_ref().map_or((false, None, false, 0, 0, None, "pending"), |d| { let n = d.h.notes.get(&it.id);
            (d.h.q.used, d.h.q.tier_for(dec, d.h.size, d.size_cap), d.h.q.acct_fb, d.h.size, d.size_cap, n.and_then(|n| n.racct), n.map_or("pending", |n| n.class)) });
        let tier_live = self.pd7.as_ref().is_some_and(|d| d.h.q.tier == Mode::Live);
        let tier_acts = q_tier.filter(|t| tier_live && t.2).map(|t| t.0);
        let spend = tier_acts.map_or(size_flat, |t| t.size.min(cap.max(1)));
        let mut fb_acct: Option<Pk> = None;
        let blk = if !proven { Some(why_not) } else if let Some(w) = tier_acts.and_then(|t| t.skip) { if let Some(d) = self.pd7.as_mut() { d.h.q.tier_skips += 1; } Some(w) } else {
            match self.pd7_live_block_k(&dec.mint, &dec.holder, dec.bag, launch.as_ref(), reactive_open, h1::KIND) {
                Some("predl7_no_account") if q_fb => match racct.filter(|a| a.1 > 0 && a.1 as f64 >= 0.9 * dec.bag) { Some(a) => { fb_acct = Some(a.0); None } None => Some("predl7_no_account") },
                b => b,
            }
        };
        let (live_w, live_skip) = match blk {
            Some(why) => (None, Some(why)),
            None => (Some(self.hm1_arm_live(it, launch.expect("checked: a launch refusal otherwise"), spend, fb_acct, super::ps62q::LwInfo { cid: it.id, mint: dec.mint, holder: dec.holder, class, fb: fb_acct.is_some(), size: spend,
                tier: tier_acts, tier_arm: q_tier.and_then(|t| t.1).filter(|_| tier_live), sale: None, fill: None })), None),
        };
        let mut bl = false;
        if let Some(d) = self.pd7.as_mut() {
            if let Some(w) = live_skip { *d.h.st.live_skips.entry(w).or_default() += 1; }
            if fb_acct.is_some() { d.h.q.n_fb += 1; }
            if let Some(n) = d.h.notes.get_mut(&it.id) { n.went = true; n.live_w = live_w; n.live_skip = live_skip; n.fb = fb_acct.is_some(); if q_tier.is_some() { n.tier = q_tier; } bl = n.bl; }
        }
        let mut r = serde_json::json!({"ev": "presend_live_hm1_go", "kind": KEY, "id": it.id, "mint": b58(&dec.mint), "wallet": b58(&dec.holder), "arm_slot": dec.s, "slot": slot, "ref": sol6(dec.vref), "holder_bal": dec.bag,
            "ceiling": dec.ceiling(), "limit": sol6(dec.limit()), "level": h1::LEVELS[dec.r], "t": arbx::feeds::clock::now_ns()});
        if let Some(w) = live_w { r["w"] = w.into(); }
        if let Some(w) = live_skip { r["live_skip"] = w.into(); }
        if bl { r["bl"] = true.into(); }
        if let Some(x) = self.pd7.as_ref().and_then(|d| d.h.notes.get(&it.id)).map(|n| n.read.clone()).filter(|x| !x.is_null()) { r["read"] = x; }
        r["slots_lost"] = slot.saturating_sub(dec.s + 1).into();
        if q_used {
            r["read_class"] = class.into(); r["acct_fb"] = fb_acct.is_some().into();
            if let Some((t, arm, acts)) = &q_tier { r["tier"] = t.json(self.pd7.as_ref().map_or(Mode::Off, |d| d.h.q.tier), *arm); if !*acts { r["tier"]["acts"] = false.into(); } }
            if live_w.is_some() { r["size"] = spend.into(); }
        }
        self.rec(r);
        self.line(match (live_w, live_skip) {
            (Some(w), _) => format!("  PRESEND LIVE HM1 ARM w{w} {} wallet {} | ceiling {} raw | limit {:.3} SOL | until slot {}{}{}", b58(&dec.mint), &b58(&dec.holder)[..8], dec.ceiling(), dec.limit() / 1e9, dec.last(),
                if let Some(t) = tier_acts { format!(" | value tier {}: {:.3} SOL (V {:.4}, corrected EV {:+.5})", t.tier.unwrap_or(0), spend as f64 / 1e9, t.v, t.evc) } else { String::new() },
                if fb_acct.is_some() { " | the holder's account is the READ's (hm1_acct_fallback)" } else { "" }),
            (_, why) => format!("  PRESEND LIVE HM1 NOT armed live {} wallet {}: {}", b58(&dec.mint), &b58(&dec.holder)[..8], why.unwrap_or("?")),
        });
    }

    /// ARM a live HM1 window now (as m62_arm_live: a PD7 window on the sender, with the arm's own limit, size, k and ceiling)
    fn hm1_arm_live(&mut self, it: &h1::Item, launch: Launch, spend: u64, fb_acct: Option<Pk>, info: super::ps62q::LwInfo) -> u64 {
        let dec = &it.dec;
        let (mint, wallet) = (dec.mint, dec.holder);
        self.bt_take_over(&mint);
        self.wf1l_take_over(&mint);
        self.wid += 1;
        let id = self.wid;
        let st_ns = arbx::fast::mono_ns();
        let slot_ns = arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000;
        // dip62q: the read's account when the book has none ("hm1_acct_fallback"; None otherwise: the book's, as before)
        let acct = self.pd7_acct(&mint, &wallet, dec.bag).or(fb_acct);
        let blk = self.bl_send_hit(&mint);
        let g43 = self.g43_set(&mint);
        let d = self.pd7.as_mut().expect("live arm with the rule on");
        // dip62q: `spend` is "hm1_size" (dip62p) unless the value tier is live for this mint
        let (k, cap) = (dec.k as u64, d.cap.clone());
        d.h.q.lw_put(id, info);
        let hold = acct.map(|x| (x, dec.ceiling()));
        let en_slot = dec.last();
        d.wins.insert(id, LiveW { mint, holder: wallet, arm_slot: dec.s, en_slot, stop: None, bp: None, acct: hold.map(|h| h.0), var: h1::KIND });
        d.h.by_mint.insert(mint, (it.id, id));
        d.note_id(id, wallet, dec.s, spend, h1::KIND);
        d.h.st.live_windows += 1;
        self.launches.insert(mint, launch.clone());
        self.sh.wins.lock().unwrap().push(SWin { id, mint, launch, st_ns, stop_ns: u64::MAX, en_slot, vsol: dec.vref as u64, vtok: dec.vt_raw, fr: dec.fr, pos: (dec.s, dec.idx, 0), pace: pl::Pace::with_front(st_ns, k, slot_ns, None), n: 0, done: false,
            spend, rearm: false, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk, bd: None, g43, p46: None, rfl: Default::default(), rg: Default::default(),
            pd7: Some(Pd7W { ref_vsol: dec.vref, bal: dec.bag, cap, hold, grp: Default::default(), rv: Default::default(), var: h1::KIND, m: None, h: Some(HW { lim: dec.limit(), wh: it.why.map(|_| "hm1_max_tok") }) }), mh1: None, bt: None, wf1: None });
        self.armed.insert(mint, id);
        self.f47_arm(id);
        self.tapes.entry(mint).or_insert_with(|| (VecDeque::new(), 0));
        self.wins.insert(id, Win { id, mint, whale: wallet, trig_slot: dec.s, en_slot, armed_at: Instant::now(), stop_at: None, sent: 0, resolved: 0, unseen: 0,
            last_deadline: 0, disarmed: None, filled: false, checked: false, quiet: 0, qj: None, qkey: None, q_others: None, dl: None, excl: Vec::new() });
        id
    }

    /// a chain ended: its result record (the decisions, the slots, the sale, the paper, the bots behind the sale), the counters
    fn hm1_result(&mut self, r: h1::Res) {
        let fail_fee = self.cfg.fail_fee();
        // (b) the engine's own rival list: the payers the T2 rival gate's tap holds for this token (--presend-live-rival-gate; none without it)
        let mint0 = r.decs[0].mint;
        let rg: FxHashSet<u64> = self.rg49.as_ref().and_then(|g| g.mints.get(&mint0)).map(|x| x.e[..x.n as usize].iter().map(|p| p.p).collect()).unwrap_or_default();
        let Some(d) = self.pd7.as_mut() else { return };
        // a chain that began while the arm was off left no note: nothing
        let Some(note) = d.h.notes.remove(&r.id) else { return };
        if d.h.by_mint.get(&note.mint).is_some_and(|x| x.0 == r.id && (x.1 == 0 || !d.wins.contains_key(&x.1))) { d.h.by_mint.remove(&note.mint); }
        let size = d.h.cfg.size;
        let tries = r.tries();
        let s = &mut d.h.st;
        *s.results.entry(r.result).or_default() += 1;
        s.tries += tries; s.sent_slots += r.sent_slots(); s.slots += r.slots.len() as u64;
        for x in r.slots.iter().filter(|x| x.tries == 0) { *s.withheld.entry(x.why.unwrap_or("?")).or_default() += 1; }
        let flight = r.sale.as_ref().map(|d| d.in_flight());
        if let Some(sale) = &r.sale {
            s.sales += 1;
            if sale.why.is_none() { s.sales_sent += 1; }
            *s.flight.entry(sale.in_flight()).or_default() += 1;
        }
        let nobots = |k: &Pk| rg.contains(&h1::h64(k));
        for xi in 0..2 {
            if let Some(c) = r.cell(xi, 10).filter(|c| c.fill) {
                s.paper_n[xi] += 1; s.paper[xi][0] += c.pnl[0]; s.paper[xi][1] += c.pnl[1];
                if matches!(flight, Some("new") | Some("old")) { s.nofresh_n[xi] += 1; s.nofresh[xi][0] += c.pnl[0]; s.nofresh[xi][1] += c.pnl[1]; }
                if xi == 0 && r.rivals_ahead(10, &nobots).0 > 0 { s.riv_fills += 1; }
            }
        }
        let mut j = r.json(&nobots);
        j["ev"] = "presend_live_hm1_result".into();
        j["mode"] = note.mode.s().into();
        j["k"] = r.decs.last().map(|d| d.k).into(); j["size"] = size.into();
        if note.size_live != size { j["size_live"] = note.size_live.into(); }
        j["tries"] = tries.into(); j["try_fee"] = fail_fee.into(); j["try_cost"] = (tries as f64 * fail_fee as f64 / 1e9).into();
        j["t"] = arbx::feeds::clock::now_ns().into();
        if let Some(w) = note.live_w { j["w"] = w.into(); }
        if let Some(w) = note.live_skip { j["live_skip"] = w.into(); }
        if let Some(o) = note.other { j["armed_other"] = o.into(); }
        if let Some(o) = note.pos_other { j["pos_other"] = o.into(); }
        if note.bl { j["bl"] = true.into(); }
        if !note.read.is_null() { j["read"] = note.read.clone(); }
        // dip62q (only once a key was in the control file): the read's class, the fallback account, the tier, the live fill against the sale
        if d.h.q.used {
            j["read_class"] = note.class.into(); j["acct_fb"] = note.fb.into();
            if let Some((t, arm, acts)) = &note.tier { j["tier"] = t.json(d.h.q.tier, *arm); if !*acts { j["tier"]["acts"] = false.into(); } }
            if let Some(i) = note.live_w.and_then(|w| d.h.q.lw.get(&w)) {
                if let Some(f) = i.fill { j["live_fill"] = serde_json::json!({"slot": f.0, "idx": f.1, "size": i.size, "sale_seen": f.2, "sale_before_fill": r.sale.as_ref().map(|s| (s.s, s.i) <= (f.0, f.1))}); }
            }
        }
        let (c1, c5) = (r.cell(0, 10).cloned(), r.cell(1, 10).cloned());
        let d1 = r.decs.last().expect("a chain has a decision");
        let l = format!("  PRESEND LIVE HM1 RESULT {} wallet {} {}: {} decision(s), {} sent slot(s) of {}, {tries} tries | score EV {:+.5} level {} window {} ({} us){}", b58(&note.mint), &b58(&note.holder)[..8], r.result, r.decs.len(),
            r.sent_slots(), r.slots.len(), d1.ev, h1::LEVELS[d1.r], d1.n, d1.us,
            match (&r.sale, &c1) {
                (Some(sale), Some(c)) if c.fill => format!(" | sale slot {} (gap {} slot(s), lead {:.0} ms, tries in flight: {}) | paper row 10: fill place {} {:+.4} SOL (x0.8 {:+.4}), 5-slot exit {} | known bots ahead: {}", sale.s, sale.gap, sale.lead_ms, sale.in_flight(),
                    c.place, c.pnl[0], c.pnl[1], c5.as_ref().filter(|c| c.fill).map_or("no fill".to_string(), |c| format!("{:+.4}", c.pnl[0])), r.rivals_ahead(10, &nobots).0),
                (Some(sale), Some(c)) => format!(" | sale slot {} (gap {} slot(s), lead {:.0} ms, tries in flight: {}) | paper row 10: no fill ({})", sale.s, sale.gap, sale.lead_ms, sale.in_flight(), c.why),
                (Some(sale), None) => format!(" | sale slot {}", sale.s),
                _ => String::new() });
        self.rec(j);
        self.line(l);
    }

    /// its own budgets (after a fill / a failed try / a realized result): reached while live -> back to LOG by itself
    fn hm1_budget_check(&mut self) {
        let Some(d) = self.pd7.as_ref().filter(|d| d.h.on() && d.h.mode == Mode::Live) else { return };
        let Some((why, what)) = d.h.budget_hit() else { return };
        let (fills, fee, rz, size, exit, v) = (d.h.fills, d.h.fee_failed, d.h.realized, d.h.size, d.h.exit, d.h.v);
        if let Some(d) = self.pd7.as_mut() { d.h.latch = Some(why); d.h.trips += 1; d.h.held = true; }
        self.rec(serde_json::json!({"ev": "presend_live_hm1_budget", "kind": KEY, "budget": why, "what": what, "fills": fills, "fee_failed": fee, "realized": rz,
            "limits": {"hm1_max_fills": v.num[P_FILLS] as u64, "hm1_fee_budget": v.num[P_FEE], "hm1_loss_cap": v.num[P_LOSS]}, "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  PRESEND LIVE HM1 BUDGET REACHED ({why}: {what}): HM1 goes back to LOG by itself; an open HM1 position finishes its exit. To continue: raise that budget's key, write \"{KEY}\": \"log\", then \"live\""));
        self.hm1_set(Mode::Log, size, exit, v, None, Some(why));
        self.alert(arbx::alerts::Level::Warning, "dip_hm1_budget", why, "⏸️", "HM1 back to LOG: a budget was reached", arbx::alerts::format::Body::new().kv("budget", why.to_string()).kv("what", what)
            .kv("fills", fills.to_string()).kv("failed-try fees", format!("{:.4} SOL", fee as f64 / 1e9)).kv("realized", format!("{:+.4} SOL", rz as f64 / 1e9)));
    }
    /// window `w` is (was) a live HM1 window
    pub(super) fn hm1_w(&self, w: u64) -> bool { self.pd7.as_ref().is_some_and(|d| d.h.on() && d.var_of(w) == h1::KIND) }
    /// a failed try of a live HM1 window: its fee into HM1's own budget (the run's own accounting is untouched)
    pub(super) fn hm1_failed(&mut self, w: u64, fee: u64) {
        if !self.hm1_w(w) { return; }
        if let Some(d) = self.pd7.as_mut() { d.h.fee_failed += fee; }
        self.hm1_budget_check();
    }
    /// a fill of a live HM1 window
    /// dip62q: -> the fill record's "hm1" part (None until a dip62q key was in the control file): the read's class, the fallback
    /// account, the tier, was the holder's sale on the feed before this fill
    pub(super) fn hm1_fill(&mut self, w: u64, slot: u64, idx: u32) -> Option<serde_json::Value> {
        if !self.hm1_w(w) { return None; }
        let mut tag = None;
        if let Some(d) = self.pd7.as_mut() {
            d.h.fills += 1;
            let q = &mut d.h.q;
            if let Some(i) = q.lw.get_mut(&w) {
                let seen = i.sale.is_some_and(|s| (s.0, s.1) <= (slot, idx));
                if i.fill.is_none() { i.fill = Some((slot, idx, seen)); let c = q.fills.entry(i.class).or_default(); c.0 += 1; if seen { c.1 += 1; } }
                if q.used { tag = Some(i.json()); }
            }
        }
        self.hm1_budget_check();
        tag
    }
    /// dip62q: the realized record's "hm1" part of live window `w` (None until a dip62q key was in the control file)
    pub(super) fn hm1_q_tag(&self, w: u64) -> Option<serde_json::Value> { self.pd7.as_ref().filter(|d| d.h.q.used).and_then(|d| d.h.q.lw.get(&w)).map(|i| i.json()) }
    /// a realized record of an HM1 position (`pnl`: lamports)
    pub(super) fn hm1_realized(&mut self, pnl: i64) {
        if !self.hm1_on() { return; }
        if let Some(d) = self.pd7.as_mut() { d.h.realized += pnl; }
        self.hm1_budget_check();
    }

    /// tick: a stalled feed must not let the worker's answers pile up (nothing can arm live from here)
    pub(super) fn hm1_tick(&mut self) {
        let Some(d) = self.pd7.as_ref().filter(|d| d.h.running()) else { return };
        if d.h.last_drain.elapsed() >= Duration::from_secs(2) { self.hm1_drain(None); }
        self.hm1_read_sweep();
    }

    /// the run's end: the worker closes its chains and papers; their records
    pub(super) fn hm1_flush_end(&mut self) {
        let Some(d) = self.pd7.as_mut().filter(|d| d.h.running()) else { return };
        match d.h.run.as_mut() {
            Some(Run::Inline(e)) => { let s = e.slot(); let mp = e.p.max_pos; e.book.finish(s, mp); let res = e.take_res(); self.hm1_q.push(WOut::Plan(Box::new(h1::Plan { slot: s + 1, ..Default::default() }), res)); }
            Some(Run::Thread { msg, .. }) => { let (atx, arx) = crossbeam_channel::bounded(1); let _ = msg.send(Msg::Stop(atx)); let _ = arx.recv_timeout(Duration::from_secs(5)); }
            None => {}
        }
        self.hm1_drain(None);
    }

    /// the filter state's part (empty without the preload flag: dip62m's state, its hash unchanged)
    pub(super) fn hm1_fs(&self) -> Vec<(&'static str, serde_json::Value)> {
        let Some(d) = self.pd7.as_ref().filter(|d| d.h.on()) else { return Vec::new() };
        let h = &d.h;
        let mut v: Vec<(&'static str, serde_json::Value)> = vec![(KEY, h.mode.s().into()), (KEY_SIZE, sol(h.size).into()), (KEY_EXIT, h.exit.into()), (KEY_VERSION, (h.v.version as char).to_string().into()), (KEY_LEVELS, h.v.levels_json()), (KEY_WINDOWS, h.v.windows_json()), (KEY_VERIFY, h.v.verify_s().into())];
        for (i, k) in PKEYS.iter().enumerate() { v.push((k.name, Vals::pjson(i, h.v.num[i]))); }
        v
    }
    /// the 60 s status line's part ("" without the preload flag)
    pub(super) fn hm1_status(&self) -> String {
        let Some(d) = self.pd7.as_ref().filter(|d| d.h.on()) else { return String::new() };
        let (h, s) = (&d.h, &d.h.st);
        let fee = self.cfg.fail_fee() as f64 / 1e9;
        let w = &h.wst;
        format!(" | DIP62N HM1 {}{}{}: version {} cut {} | worker: slots {} txs {} (late {}, tap dropped {}) tokens {} holders {} states {} candidates {} | chains {} (armed now {}) decisions {} results {{{}}} | scoring per decision: mean {} us, max {} us; a slot's whole close in the worker: mean {} us, max {} us | would-send {} tries over {} of {} slots ({:.4} SOL) withheld {{{}}} | sales {} (in a sent slot {}; tries in flight {{{}}}) | paper row 10: 1-slot {} fills {:+.4} (x0.8 {:+.4}), without fresh-arm sales {} fills {:+.4} (x0.8 {:+.4}), 5-slot {} fills {:+.4} (x0.8 {:+.4}); a known bot ahead in {} of the 1-slot fills | overlap at the arm: windows {{{}}} positions {}{} | live windows {} fills {} skips {{{}}} ends {{{}}} | holder proof \"{}\": {{{}}}, reads answered {} (mean {:.0} ms, max {:.0} ms), send slots lost waiting {} | budgets: fills {}/{}, failed fees {:.4}/{} SOL, realized {:+.4} (cap -{}){}{}",
            h.mode.s().to_uppercase(), if h.held { " (live HELD)" } else { "" }, if h.running() { "" } else { " NOT RUNNING" }, h.v.version as char, h.v.num[P_CUT],
            w.0.slots, w.0.txs, w.0.late, arbx::feeds::HM1_TAP_DROPPED.load(Ordering::Relaxed), w.1, w.2, w.0.states, w.0.cands, s.chains, w.3, s.decs, sorted(&s.results),
            if s.us_n > 0 { s.us_sum / s.us_n } else { 0 }, s.us_max, if w.0.slots > 0 { w.0.close_us / w.0.slots } else { 0 }, w.0.close_max, s.tries, s.sent_slots, s.slots, s.tries as f64 * fee, sorted(&s.withheld), s.sales, s.sales_sent, sorted(&s.flight),
            s.paper_n[0], s.paper[0][0], s.paper[0][1], s.nofresh_n[0], s.nofresh[0][0], s.nofresh[0][1], s.paper_n[1], s.paper[1][0], s.paper[1][1], s.riv_fills, sorted(&s.other), s.pos_other,
            if s.bl > 0 { format!(", wallet on the blocklist {}", s.bl) } else { String::new() }, s.live_windows, s.live_fills, sorted(&s.live_skips), sorted(&s.live_ends),
            h.v.verify_s(), sorted(&h.rd), h.rd_n, if h.rd_n > 0 { h.rd_ms / h.rd_n as f64 } else { 0.0 }, h.rd_max, h.rd_lost,
            h.fills, h.v.num[P_FILLS] as u64, h.fee_failed as f64 / 1e9, h.v.num[P_FEE], h.realized as f64 / 1e9, h.v.num[P_LOSS], h.latch.map(|l| format!(" | BUDGET REACHED: {l}")).unwrap_or_default(),
            if h.ctl_errors > 0 { format!(" (control errors {})", h.ctl_errors) } else { String::new() })
    }
    /// run_end's part (None without the preload flag)
    pub(super) fn hm1_finish(&self) -> Option<serde_json::Value> {
        let d = self.pd7.as_ref().filter(|d| d.h.on())?;
        let (h, s) = (&d.h, &d.h.st);
        let fee = self.cfg.fail_fee();
        let w = &h.wst;
        let mut j = serde_json::json!({"cfg": h.cfg.json(), "running": h.running(), "mode": h.mode.s(), "held": h.held, "size": h.size, "exit_slots": h.exit, "params": h.v.json(), "model": h.meta[0], "history": h.meta[1],
            "reloads": {"model": h.reloads[0], "hist": h.reloads[1]}, "load_errs": {"model": h.load_errs[0], "hist": h.load_errs[1]}, "ctl_changes": h.ctl_changes, "ctl_errors": h.ctl_errors,
            "key_changes": map_json(&h.key_changes), "key_refused": map_json(&h.key_refused)});
        j["worker"] = serde_json::json!({"slots": w.0.slots, "txs": w.0.txs, "late": w.0.late, "dup": w.0.dup, "trades": w.0.trades, "transfers": w.0.xfers, "transfers_small_skipped": w.0.xfers_small, "fails": w.0.fails, "mayhem_launches_skipped": w.0.mayhem, "states": w.0.states, "candidates": w.0.cands, "score_us_total": w.0.scored_us,
            "state_us_max": w.0.us_max, "slot_close_us_mean": if w.0.slots > 0 { w.0.close_us / w.0.slots } else { 0 }, "slot_close_us_max": w.0.close_max, "tokens": w.1, "holders": w.2, "tap_sent": arbx::feeds::HM1_TAP_SENT.load(Ordering::Relaxed), "tap_dropped": arbx::feeds::HM1_TAP_DROPPED.load(Ordering::Relaxed)});
        j["shadow"] = serde_json::json!({"plans": s.plans, "plans_dropped": s.plans_dropped, "chains": s.chains, "decisions": s.decs, "results": map_json(&s.results), "tries": s.tries, "sent_slots": s.sent_slots, "slots": s.slots, "withheld": map_json(&s.withheld),
            "try_fee": fee, "try_cost": s.tries as f64 * fee as f64 / 1e9, "score_us": {"mean": if s.us_n > 0 { s.us_sum / s.us_n } else { 0 }, "max": s.us_max, "n": s.us_n},
            "sales": s.sales, "sales_sent": s.sales_sent, "in_flight": map_json(&s.flight)});
        j["paper_row10"] = serde_json::json!({"size": h.cfg.size, "exit1": {"fills": s.paper_n[0], "x1.0": s.paper[0][0], "x0.8": s.paper[0][1]}, "exit5": {"fills": s.paper_n[1], "x1.0": s.paper[1][0], "x0.8": s.paper[1][1]},
            "exit1_no_fresh": {"fills": s.nofresh_n[0], "x1.0": s.nofresh[0][0], "x0.8": s.nofresh[0][1]}, "exit5_no_fresh": {"fills": s.nofresh_n[1], "x1.0": s.nofresh[1][0], "x0.8": s.nofresh[1][1]}, "exit1_fills_bot_ahead": s.riv_fills});
        j["live"] = serde_json::json!({"overlap": {"armed_other": map_json(&s.other), "pos_other": s.pos_other, "blocklisted_wallet": s.bl},
            "windows": s.live_windows, "fills": s.live_fills, "skips": map_json(&s.live_skips), "ends": map_json(&s.live_ends),
            "budget": {"fills": h.fills, "fee_failed": h.fee_failed, "realized": h.realized, "latch": h.latch, "trips": h.trips}});
        j["holder_proof"] = serde_json::json!({"verify": h.v.verify_s(), "results": map_json(&h.rd), "reads_answered": h.rd_n, "ms_mean": if h.rd_n > 0 { h.rd_ms / h.rd_n as f64 } else { 0.0 }, "ms_max": h.rd_max, "slots_lost": h.rd_lost, "pending": h.reads.len()});
        Some(j)
    }
}
