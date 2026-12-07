// ===================================================================================================================
// dip66 MH3-O (owner OK 7 Dec 2026 ~8 AM PKT: "you can build mh3-0 make sure its ready to test when im down"): the HOT KEYS, the HELD
// rule and the budgets' latch of the MH3-O arm (it lives inside the MH2-R arm: mh3arm.rs; the rule src/mh3.rs; the spec
// ~/sniper-studies/sniper-mh3-1207/MH3_SPEC.md; every key, default and range: ~/sniper-handoff/dip66/BUILD.md).
// The same control file as MH2 (--mh2-control in an --mh2-only run, --presend-live-ledger-control in a --dip run), re-read every
// ~10 s on its mtime. MH3 IS SILENT (no record, no line, no state, no send) UNTIL ITS MODE FIRST LEAVES "off": "mh3" absent or "off"
// = dip64d byte for byte (testdata/dip66/golden_mh2.json). Absent key = its default. A bad value: the old value stays +
// presend_live_ledger_mode {ok: false, key, err, dip66: true} + "PRESEND LIVE LEDGER MODES dip66: "<key>" REFUSED". A change: one
// presend_live_ledger_mode {ok: true, dip66: {..new}, was: {dip66: {..old}}} + one line.
//   "mh3": "off" | "log" | "probe" | "live"    absent = off
//        log:   every trigger (another wallet's executed SELL with a single-trade drop >= mh3_drop on a Mayhem book) -> mh3_trigger;
//               every passing trigger whose token's paper chain is free -> mh3_paper (landing rows + the probe-weighted expectation).
//        probe: as log, and every would-fire FIRES (real buys) at mh3_size capped at 0.02 SOL (PROBE_SIZE_MAX).
//        live:  as log, and every would-fire FIRES at mh3_size (<= 0.10 SOL and <= --max-sol).
//        probe / live in the file at the run's FIRST read are HELD at log until the key reads something else (write "log", then
//        "probe" / "live"); the same after a budget sent it back. Refused in a run that does not send.
//   "mh3_send": NAME        the REACTIVE send profile (the profile file) of the fires; absent: probe / live cannot fire (no_profile)
//   "mh3_copies" (1), "mh3_tip_max" (0.0001 SOL)
//   the rule: mh3_drop (0.35), mh3_limit_post (1.02), mh3_size (0.02), mh3_pool [0.25, 2.4], mh3_reserve_min (0.30), mh3_min_age (60),
//             mh3_min_agn (10), mh3_exit_slots (12), mh3_tp (1.0), mh3_exit_shred (on)
//   the caps: mh3_max_pos (12), mh3_fps (6); one position per token always (either arm)
//   the sell: mh3_sell_fee (50000 lamports, the sell tx's whole fee), mh3_sell_tip (absent = the run's / the lanes')
//   budgets (RUN totals of MH3's own wallet ledger; each sends MH3 back to LOG by itself: mh3_budget + a ledger-mode record + a line +
//             Telegram): mh3_max_fills (300), mh3_loss_cap (0.1 SOL of wallet deltas), mh3_fee_cap (0.1 SOL of failed-transaction
//             fees), mh3_sell_fail_max (3 failed sells on one position)
// ===================================================================================================================
use super::pslive::ps55_mh1::Kv;
use super::*;
use arbx::mh3;
use std::collections::VecDeque;

pub const K_MODE: &str = "mh3";
pub const K_SEND: &str = "mh3_send";
pub const K_COPIES: &str = "mh3_copies";
pub const K_TIPMAX: &str = "mh3_tip_max";
pub const K_DROP: &str = "mh3_drop";
pub const K_LIMIT: &str = "mh3_limit_post";
pub const K_SIZE: &str = "mh3_size";
pub const K_POOL: &str = "mh3_pool";
pub const K_RESERVE: &str = "mh3_reserve_min";
pub const K_AGE: &str = "mh3_min_age";
pub const K_AGN: &str = "mh3_min_agn";
pub const K_EXIT: &str = "mh3_exit_slots";
pub const K_TP: &str = "mh3_tp";
pub const K_XSHRED: &str = "mh3_exit_shred";
pub const K_MAXPOS: &str = "mh3_max_pos";
pub const K_FPS: &str = "mh3_fps";
pub const K_SELLFEE: &str = "mh3_sell_fee";
pub const K_SELLTIP: &str = "mh3_sell_tip";
pub const K_FILLS: &str = "mh3_max_fills";
pub const K_LOSS: &str = "mh3_loss_cap";
pub const K_FEE: &str = "mh3_fee_cap";
pub const K_SFAIL: &str = "mh3_sell_fail_max";
pub const KEYS: [&str; 22] = [K_MODE, K_SEND, K_COPIES, K_TIPMAX, K_DROP, K_LIMIT, K_SIZE, K_POOL, K_RESERVE, K_AGE, K_AGN, K_EXIT, K_TP, K_XSHRED, K_MAXPOS, K_FPS, K_SELLFEE, K_SELLTIP,
    K_FILLS, K_LOSS, K_FEE, K_SFAIL];
pub const COPIES_DEF: u32 = 1;
pub const TIPMAX_DEF: u64 = 100_000;
pub const MAXPOS_DEF: u32 = 12;
pub const FPS_DEF: u32 = 6;
pub const SELLFEE_DEF: u64 = 50_000;
/// the largest size (lamports): the study measured 0.01 .. 0.05 SOL
pub const SIZE_MAX: u64 = 100_000_000;
/// probe mode never buys more than this (lamports)
pub const PROBE_SIZE_MAX: u64 = 20_000_000;
const HIST: usize = 20;

pub use super::mh2ctl::Mode;

/// every setting (the keys' values in force)
#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    pub p: mh3::Params, pub bud: mh3::Budgets,
    pub send: Option<String>, pub copies: u32, pub tip_max: u64,
    pub exit_shred: bool, pub max_pos: u32, pub fps: u32, pub sell_fee: u64, pub sell_tip: Option<u64>,
}
impl Keys {
    pub fn defaults(cap: u64) -> Keys {
        let mut p = mh3::Params::O;
        p.size = p.size.min(cap);
        Keys { p, bud: mh3::Budgets::PROBE, send: None, copies: COPIES_DEF, tip_max: TIPMAX_DEF, exit_shred: true, max_pos: MAXPOS_DEF, fps: FPS_DEF, sell_fee: SELLFEE_DEF, sell_tip: None }
    }
}
fn sol(l: u64) -> f64 { l as f64 / 1e9 }
fn onoff(b: bool) -> &'static str { if b { "on" } else { "off" } }

/// the control file's MH3 keys (pure)
#[derive(Debug, PartialEq)]
pub struct Ctl {
    pub mode: Kv<Mode>, pub send: Kv<String>, pub copies: Kv<u32>, pub tip_max: Kv<u64>, pub drop: Kv<f64>, pub limit: Kv<f64>, pub size: Kv<u64>, pub pool: Kv<[f64; 2]>, pub reserve: Kv<f64>,
    pub age: Kv<u64>, pub agn: Kv<u32>, pub exit: Kv<u64>, pub tp: Kv<f64>, pub xshred: Kv<bool>, pub max_pos: Kv<u32>, pub fps: Kv<u32>, pub sell_fee: Kv<u64>, pub sell_tip: Kv<u64>,
    pub fills: Kv<u64>, pub loss: Kv<u64>, pub fee: Kv<u64>, pub sfail: Kv<u32>, pub errs: Vec<(&'static str, String)>,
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
/// "mh3_pool": [v_lo, v_hi] SOL of virtual reserve after the dump, rising, 0.01..100
fn pool_of(x: &serde_json::Value) -> Option<[f64; 2]> {
    let a = x.as_array().filter(|a| a.len() == 2)?;
    let (lo, hi) = (num_in(&a[0], 0.01, 100.0)?, num_in(&a[1], 0.01, 100.0)?);
    (lo < hi).then(|| [lo * 1e9, hi * 1e9])
}

/// `cap`: --max-sol (lamports) when the run sends, else u64::MAX
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut e = Vec::new();
    // a misspelled MH3 key ("mh3_max_fill") is said aloud, never silently ignored
    for k in o.keys() { if (k == K_MODE || k.starts_with("mh3_")) && !KEYS.contains(&k.as_str()) { e.push(("mh3_unknown_key", format!("\"{k}\" is not an MH3 key (known: {})", KEYS.join(", ")))); } }
    let hi = SIZE_MAX.min(cap);
    let size_want = format!("SOL, 0.001..{}{}", hi as f64 / 1e9, if hi < SIZE_MAX { " = --max-sol" } else { "" });
    let c = Ctl {
        mode: kv(o, K_MODE, &mut e, "off | log | probe | live", |x| x.as_str().and_then(Mode::parse)),
        send: kv(o, K_SEND, &mut e, "a reactive send profile's name: [a-z0-9_], 1..24 characters", |x| x.as_str().map(str::trim).filter(|s| arbx::sendprof::name_ok(s)).map(String::from)),
        copies: kv(o, K_COPIES, &mut e, "an integer 1..8", |x| int_in(x, 1, 8).map(|n| n as u32)),
        tip_max: kv(o, K_TIPMAX, &mut e, "SOL, 0..0.01", |x| sol_in(x, 0.0, 0.01)),
        drop: kv(o, K_DROP, &mut e, "a share, 0.05..0.95", |x| num_in(x, 0.05, 0.95)),
        limit: kv(o, K_LIMIT, &mut e, "a multiple of the post-dump price, 0.80..1.50", |x| num_in(x, 0.80, 1.50)),
        size: kv(o, K_SIZE, &mut e, &size_want, |x| sol_in(x, 0.001, 0.1).filter(|l| *l <= hi)),
        pool: kv(o, K_POOL, &mut e, "[v_lo, v_hi] SOL of virtual reserve after the dump, rising, 0.01..100", pool_of),
        reserve: kv(o, K_RESERVE, &mut e, "a share 0..0.95 (0 = off)", |x| num_in(x, 0.0, 0.95)),
        age: kv(o, K_AGE, &mut e, "slots, 0..100000", |x| int_in(x, 0, 100_000)),
        agn: kv(o, K_AGN, &mut e, "an integer 0..10000", |x| int_in(x, 0, 10_000).map(|n| n as u32)),
        exit: kv(o, K_EXIT, &mut e, "slots after the fill, 1..200", |x| int_in(x, 1, 200)),
        tp: kv(o, K_TP, &mut e, "a multiple of the entry price, 0.5..5", |x| num_in(x, 0.5, 5.0)),
        xshred: kv(o, K_XSHRED, &mut e, "on | off", sw),
        max_pos: kv(o, K_MAXPOS, &mut e, "an integer 1..64", |x| int_in(x, 1, 64).map(|n| n as u32)),
        fps: kv(o, K_FPS, &mut e, "fires per second, 1..50", |x| int_in(x, 1, 50).map(|n| n as u32)),
        sell_fee: kv(o, K_SELLFEE, &mut e, "lamports (the sell tx's whole fee), 5000..5000000", |x| int_in(x, 5_000, 5_000_000)),
        sell_tip: kv(o, K_SELLTIP, &mut e, "lamports, 1000..1000000", |x| int_in(x, 1_000, 1_000_000)),
        fills: kv(o, K_FILLS, &mut e, "an integer 1..1000000", |x| int_in(x, 1, 1_000_000)),
        loss: kv(o, K_LOSS, &mut e, "SOL, 0.001..50", |x| sol_in(x, 0.001, 50.0)),
        fee: kv(o, K_FEE, &mut e, "SOL, 0.001..50", |x| sol_in(x, 0.001, 50.0)),
        sfail: kv(o, K_SFAIL, &mut e, "an integer 1..20", |x| int_in(x, 1, 20).map(|n| n as u32)),
        errs: Vec::new(),
    };
    Ok(Ctl { errs: e, ..c })
}

pub use super::mh2ctl::Out;

/// the keys' state (silent until the mode first leaves "off")
pub struct State {
    pub can_send: bool,
    pub cap: u64,
    pub mode: Mode,
    pub held: bool,
    first_done: bool,
    pub k: Keys,
    /// the mode left "off" once: from then on MH3 records, prints and runs
    pub used: bool,
    pub latch: Option<&'static str>, pub trips: u64,
    pub ctl_changes: u64, pub ctl_errors: u64,
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub hist: VecDeque<String>,
}

impl State {
    pub fn new(can_send: bool, cap: u64, ctl: Option<String>) -> State {
        State { can_send, cap, mode: Mode::Off, held: false, first_done: false, k: Keys::defaults(cap), used: false, latch: None, trips: 0, ctl_changes: 0, ctl_errors: 0,
            ctl: ctl.map(|p| (p, None, Instant::now())), hist: VecDeque::new() }
    }
    #[inline]
    pub fn on(&self) -> bool { self.mode != Mode::Off }
    /// the size of a fire in this mode (probe: capped at PROBE_SIZE_MAX)
    pub fn size_over(&self) -> Option<u64> { (self.mode == Mode::Probe).then_some(self.k.p.size.min(PROBE_SIZE_MAX)) }

    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let k = &self.k;
        vec![(K_MODE, self.mode.s().into()), (K_SEND, k.send.clone().into()), (K_COPIES, k.copies.into()), (K_TIPMAX, sol(k.tip_max).into()), (K_DROP, k.p.drop.into()), (K_LIMIT, k.p.limit_post.into()),
            (K_SIZE, sol(k.p.size).into()), (K_POOL, serde_json::json!([k.p.v_lo / 1e9, k.p.v_hi / 1e9])), (K_RESERVE, k.p.reserve_min.into()), (K_AGE, k.p.min_age.into()), (K_AGN, k.p.min_agn.into()),
            (K_EXIT, k.p.exit_slots.into()), (K_TP, k.p.tp.into()), (K_XSHRED, onoff(k.exit_shred).into()), (K_MAXPOS, k.max_pos.into()), (K_FPS, k.fps.into()), (K_SELLFEE, k.sell_fee.into()),
            (K_SELLTIP, k.sell_tip.into()), (K_FILLS, k.bud.max_fills.into()), (K_LOSS, sol(k.bud.loss_cap).into()), (K_FEE, sol(k.bud.fee_cap).into()), (K_SFAIL, k.bud.sell_fail_max.into())]
    }
    pub fn keys_json(&self) -> serde_json::Value { serde_json::Value::Object(self.state().into_iter().map(|(k, v)| (k.to_string(), v)).collect()) }

    /// the control file's MH3 keys (`got`: ctl_parse of the file; a missing file = "{}")
    pub fn apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) -> Vec<Out> {
        let mut out = Vec::new();
        let Ok(c) = got else { return out };
        let first = !self.first_done;
        self.first_done = true;
        // SILENT until the mode first leaves "off" (absent / "off" = dip64d byte for byte); a sending mode at the first read counts
        // (it is held at log, said aloud)
        let leaving = matches!(c.mode, Kv::Val(m) if m != Mode::Off);
        if !self.used && !leaving { return out; }
        let now = arbx::feeds::clock::now_ns();
        self.used = true;
        for (k, e) in &c.errs {
            self.ctl_errors += 1;
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip66": true, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip66: \"{k}\" REFUSED ({e}): the old value stays"), alert: None });
        }
        let was = self.state();
        let was_mode = self.mode;
        let mut want = match c.mode { Kv::Absent => Mode::Off, Kv::Val(m) => m, Kv::Bad => self.mode };
        match c.mode {
            Kv::Val(m) if m.sends() => { if first { self.held = true; } if self.held { want = Mode::Log; } }
            Kv::Bad => {}
            _ => self.held = false,
        }
        if first && matches!(c.mode, Kv::Val(m) if m.sends()) {
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_MODE, "err": "held", "kept": "log", "path": path, "dip66": true, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip66: \"{K_MODE}\": {} is HELD at log (present at the first read): write \"log\", then \"probe\" / \"live\"",
                    match c.mode { Kv::Val(m) => format!("\"{}\"", m.s()), _ => String::new() }), alert: None });
        }
        if want.sends() && !self.can_send {
            self.ctl_errors += 1;
            let e = "the run does not send (started without --live, or without the on-chain slot guard --buy-max-slot-delta): probe and live are refused";
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_MODE, "err": e, "kept": "log", "path": path, "dip66": true, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip66: \"{K_MODE}\": \"{}\" REFUSED ({e}): log", want.s()), alert: None });
            want = Mode::Log;
        }
        self.mode = want;
        let d = Keys::defaults(self.cap);
        fn pick<T: Clone>(v: &Kv<T>, def: T, old: T) -> T { match v { Kv::Absent => def, Kv::Val(x) => x.clone(), Kv::Bad => old } }
        fn opt<T: Clone>(v: &Kv<T>, old: Option<T>) -> Option<T> { match v { Kv::Absent => None, Kv::Val(x) => Some(x.clone()), Kv::Bad => old } }
        let k = self.k.clone();
        let pool = pick(&c.pool, [d.p.v_lo, d.p.v_hi], [k.p.v_lo, k.p.v_hi]);
        self.k = Keys {
            p: mh3::Params { drop: pick(&c.drop, d.p.drop, k.p.drop), limit_post: pick(&c.limit, d.p.limit_post, k.p.limit_post), size: pick(&c.size, d.p.size, k.p.size), v_lo: pool[0], v_hi: pool[1],
                reserve_min: pick(&c.reserve, d.p.reserve_min, k.p.reserve_min), min_age: pick(&c.age, d.p.min_age, k.p.min_age), min_agn: pick(&c.agn, d.p.min_agn, k.p.min_agn),
                exit_slots: pick(&c.exit, d.p.exit_slots, k.p.exit_slots), tp: pick(&c.tp, d.p.tp, k.p.tp), cost_fill: k.p.cost_fill, cost_nofill: k.p.cost_nofill },
            bud: mh3::Budgets { max_fills: pick(&c.fills, d.bud.max_fills, k.bud.max_fills), loss_cap: pick(&c.loss, d.bud.loss_cap, k.bud.loss_cap), fee_cap: pick(&c.fee, d.bud.fee_cap, k.bud.fee_cap),
                sell_fail_max: pick(&c.sfail, d.bud.sell_fail_max, k.bud.sell_fail_max) },
            send: opt(&c.send, k.send.clone()), copies: pick(&c.copies, d.copies, k.copies), tip_max: pick(&c.tip_max, d.tip_max, k.tip_max), exit_shred: pick(&c.xshred, d.exit_shred, k.exit_shred),
            max_pos: pick(&c.max_pos, d.max_pos, k.max_pos), fps: pick(&c.fps, d.fps, k.fps), sell_fee: pick(&c.sell_fee, d.sell_fee, k.sell_fee), sell_tip: opt(&c.sell_tip, k.sell_tip),
        };
        let now_s = self.state();
        let ch: Vec<usize> = (0..now_s.len()).filter(|i| was[*i].1 != now_s[*i].1).collect();
        if !ch.is_empty() {
            self.ctl_changes += 1;
            let obj = |s: &[(&'static str, serde_json::Value)]| serde_json::Value::Object(ch.iter().map(|i| (s[*i].0.to_string(), s[*i].1.clone())).collect());
            let what = ch.iter().map(|i| format!("{} {} -> {}", was[*i].0, was[*i].1, now_s[*i].1)).collect::<Vec<_>>().join(", ");
            self.note_hist(&what);
            let send_txt = self.k.send.as_deref().unwrap_or("NONE: nothing can fire until mh3_send names a reactive profile").to_string();
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip66": obj(&now_s), "was": {"dip66": obj(&was)}, "path": path, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip66: {what} ({path}){}", match (was_mode, self.mode) {
                    (a, b) if a == b => String::new(),
                    (_, Mode::Live) => format!(" | MH3 LIVE: every would-fire is SENT ({} copy(ies) through profile {send_txt}) at {:.4} SOL; exit: the agent's next buy at >= {}x entry, else {} slots, the reserve guard {:.2}",
                        self.k.copies, sol(self.k.p.size), self.k.p.tp, self.k.p.exit_slots, self.k.p.reserve_min),
                    (_, Mode::Probe) => format!(" | MH3 PROBE: every would-fire is SENT at {:.4} SOL (real buys: they can fill) through profile {send_txt}; budgets: {} fills, loss {:.3} SOL, fees {:.3} SOL",
                        sol(self.k.p.size.min(PROBE_SIZE_MAX)), self.k.bud.max_fills, sol(self.k.bud.loss_cap), sol(self.k.bud.fee_cap)),
                    (_, Mode::Log) => " | MH3 LOG: triggers and paper recorded; nothing sent".to_string(),
                    (_, Mode::Off) => " | MH3 OFF: no new trigger (an open MH3 position finishes its exit)".to_string(),
                }), alert: None });
        }
        if self.mode.sends() && !was_mode.sends() { self.latch = None; }
        out
    }

    fn note_hist(&mut self, what: &str) {
        let s = arbx::feeds::clock::now_ns() / 1_000_000_000;
        self.hist.push_back(format!("{:02}:{:02}:{:02}Z {what}", (s / 3600) % 24, (s / 60) % 60, s % 60));
        while self.hist.len() > HIST { self.hist.pop_front(); }
    }

    /// A BUDGET WAS REACHED: MH3 goes back to LOG by itself and is held there
    pub fn trip(&mut self, why: &'static str, what: String, facts: serde_json::Value) -> Vec<Out> {
        if !self.mode.sends() { return Vec::new(); }
        let from = self.mode;
        self.latch = Some(why); self.trips += 1; self.held = true; self.mode = Mode::Log; self.ctl_changes += 1;
        self.note_hist(&format!("mh3 \"{}\" -> \"log\" (budget {why})", from.s()));
        let now = arbx::feeds::clock::now_ns();
        vec![
            Out { rec: serde_json::json!({"ev": "mh3_budget", "kind": "mh3", "budget": why, "what": what, "mode": from.s(), "facts": facts,
                    "limits": {K_FILLS: self.k.bud.max_fills, K_LOSS: sol(self.k.bud.loss_cap), K_FEE: sol(self.k.bud.fee_cap), K_SFAIL: self.k.bud.sell_fail_max}, "t": now}),
                  line: format!("  MH3 BUDGET REACHED ({why}: {what}): MH3 goes back to LOG by itself; open MH3 positions finish their exit. To continue: raise that budget's key, write \"{K_MODE}\": \"log\", then \"{}\"", from.s()),
                  alert: Some((why, what)) },
            Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip66": {K_MODE: "log"}, "was": {"dip66": {K_MODE: from.s()}}, "budget": why, "path": serde_json::Value::Null, "t": now}),
                  line: format!("  PRESEND LIVE LEDGER MODES dip66: {K_MODE} \"{}\" -> \"log\" (budget {why})", from.s()), alert: None },
        ]
    }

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
