// =====================================================================================================================
// dip62k (owner 11-30; study ~/sniper-studies/sniper-newarms1130 FINDINGS.md §2): THE PD7 VALUE-LIST ARMS "pd7v6" / "pd7v4".
// The same holder-dump arm as PD7 (the same on-chain condition: the holder at <= half / its account closed, and the price cap),
// armed from a second wallet list built offline once a day: wallets whose past bag exits were quick AND worth buying at our seat.
//   --presend-live-pd7v-list FILE        the value list (pd7v_list.py's file: {"pd7v_list": 1, "strict": [wallets...]}); gives the
//                                        two arm kinds, both LOG at the start. Needs --presend-live-predl7 on. Re-read when it changes.
//   --presend-live-pd7v-size-sol X       a LIVE variant window's size (default: PD7's size; (0, 2], <= --max-sol when the run sends)
//   hot keys (the ledger control file, read with the "predl7" key):
//     "pd7v6": off | log | live          bags >= 6% of supply           (absent = log)
//     "pd7v4": off | log | live          bags >= 4% and < 6%            (absent = log)
//     "pd7v_size": SOL                   the live size (absent = the start's)
//     A "live" that is in the file at the run's FIRST read is HELD at log (said once) until the key reads something else.
// THE RULE (src/predl7.rs, `von` / `vlist`): a listed wallet (not the creator) arms at ITS OWN BUY when it then holds a bag in the
//   band, on a curve of 31..110 SOL. PD7 v1 goes first (a holder v1 arms is v1's); a holder arms once per token. Window: 20 slots
//   after the arm. Tries per slot: PD7's k. Exit: 1 slot (pd7v6) / 2 slots (pd7v4) after the fill. No "dump still worth" floor.
//   Everything else is PD7's machinery: one position at a time across PD7 and the variants (the cap), T2 / re-arm keep the token,
//   the blocklist, the pause window, the breaker, the PD7 group gate and the PD7 rival gate apply as to any PD7 window.
//   The variants run only while the "predl7" key is not off (the rule's state machine is PD7's).
// log:  every arm is a presend_live_<kind>_arm record and every window a presend_live_<kind>_result record with the paper fills (the
//       monitor's generic per-kind paper block reads them); nothing is sent.
// live: log, plus a real PD7-style window; its tries, fill, exit and realized records carry "kind": "pd7v6" | "pd7v4" (their own
//       P&L rows in the monitor), the REALIZED line ends with " [pd7v6]" / " [pd7v4]".
// OFF (no flag) = every record, line, try and filter-state hash is dip62j's.
// dip63 (owner 12-05: "a 1-slot hold on PD7V4"): hot keys "pd7v6_exit_slots" / "pd7v4_exit_slots" (1..=40) = a LIVE variant position's
//   slot timer; absent = the fixed exits above (pd7v6 1, pd7v4 2). The paper keeps the fixed exits. A bad value: refused, the old one
//   stays ("PRESEND LIVE LEDGER MODES dip63: ... REFUSED"); a change: a presend_live_ledger_mode {ok: true, dip63: {..}} record + a line.
// =====================================================================================================================
use super::*;
use super::ps52_predl7::Mode;
use super::ps55_mh1::Kv;
use arbx::predl7 as p7;

pub const KEYS: [&str; 2] = ["pd7v6", "pd7v4"];
pub const KEY_SIZE: &str = "pd7v_size";
/// the human-facing names by variant (0 = PD7 itself)
pub const NAMES: [&str; 3] = ["PD7", "PD7-V6", "PD7-V4"];
pub const SIZE_MAX: u64 = 2_000_000_000;
/// dip63: a LIVE variant position's slot timer, by variant (the order of KEYS: pd7v6, pd7v4); absent = p7::V_EXIT
pub const KEYS_EXIT: [&str; 2] = ["pd7v6_exit_slots", "pd7v4_exit_slots"];
pub const EXIT_MAX: u64 = 40;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct VCfg { pub list: Option<String>, pub size: Option<u64> }
impl VCfg {
    pub fn on(&self) -> bool { self.list.is_some() }
    /// `flags` = pslive's D62KFLAGS; `pd7_on` = --presend-live-predl7 on; `cap` = --max-sol, `live` = the run sends
    pub fn from_argv(argv: &[String], flags: &[&str; 2], pd7_on: bool, cap: u64, live: bool) -> Result<VCfg> {
        let has = |f: &str| argv.iter().skip(1).any(|x| x == f);
        let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
        let [f_list, f_size] = *flags;
        for f in flags.iter() { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        let Some(list) = arg(f_list) else {
            if has(f_size) { bail!("{f_size} needs {f_list} FILE"); }
            return Ok(VCfg::default());
        };
        if !pd7_on { bail!("{f_list} needs --presend-live-predl7 on (the arms are PD7's machinery)"); }
        let size = match arg(f_size) {
            None => None,
            Some(v) => {
                let x: f64 = v.parse().ok().filter(|x: &f64| x.is_finite()).with_context(|| format!("{f_size} {v}: not a number (SOL)"))?;
                let l = (x * 1e9).round() as u64;
                if l == 0 || l > SIZE_MAX { bail!("{f_size} must be in (0, 2] SOL"); }
                if live && l > cap { bail!("REFUSED: {f_size} {:.3} exceeds --max-sol (the per-buy cap)", l as f64 / 1e9); }
                Some(l)
            }
        };
        Ok(VCfg { list: Some(list), size })
    }
    pub fn json(&self) -> serde_json::Value { serde_json::json!({"list": self.list, "size": self.size}) }
}

/// the list file (pure: unit-tested): -> (the strict wallets, {built_utc, last_slot, n})
pub fn list_parse(b: &[u8]) -> std::result::Result<(FxHashSet<Pk>, serde_json::Value), String> {
    let j: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    if j["pd7v_list"] != 1 { return Err("not a value list (\"pd7v_list\": 1)".into()); }
    let a = j["strict"].as_array().ok_or("no \"strict\" array")?;
    let mut s = FxHashSet::default();
    let mut bad = 0usize;
    for x in a {
        match x.as_str().and_then(|t| bs58::decode(t).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()) { Some(k) => { s.insert(k); } None => bad += 1 }
    }
    if bad > 0 { return Err(format!("{bad} of {} entries are not wallets", a.len())); }
    let n = s.len();
    Ok((s, serde_json::json!({"n": n, "built_utc": j["built_utc"], "last_slot": j["last_slot"]})))
}

/// the control file's keys (pure: unit-tested). Err: not a JSON object (nothing changes)
#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: [Kv<Mode>; 2], pub size: Kv<u64>, pub errs: Vec<(&'static str, String)>,
    /// dip63: "pd7v6_exit_slots" / "pd7v4_exit_slots" and their refusals (said with the dip63 tag)
    pub exit: [Kv<u64>; 2], pub exit_errs: Vec<(&'static str, String)> }
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let mut mode = [Kv::Absent, Kv::Absent];
    for (i, k) in KEYS.iter().enumerate() {
        mode[i] = match o.get(*k).filter(|x| !x.is_null()) {
            None => Kv::Absent,
            Some(x) => match x.as_str().and_then(Mode::parse) { Some(m) => Kv::Val(m), None => { errs.push((*k, format!("\"{k}\": {x} (off | log | live)"))); Kv::Bad } },
        };
    }
    let hi = SIZE_MAX.min(cap);
    let size = match o.get(KEY_SIZE).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match x.as_f64().filter(|f| f.is_finite()).map(|f| (f * 1e9).round()).filter(|l| *l >= 1.0 && *l <= hi as f64) {
            Some(l) => Kv::Val(l as u64),
            None => { errs.push((KEY_SIZE, format!("\"{KEY_SIZE}\": {x} (SOL, above 0 and <= {})", hi as f64 / 1e9))); Kv::Bad }
        },
    };
    let mut exit = [Kv::Absent, Kv::Absent];
    let mut exit_errs = Vec::new();
    for (i, k) in KEYS_EXIT.iter().enumerate() {
        exit[i] = match o.get(*k).filter(|x| !x.is_null()) {
            None => Kv::Absent,
            Some(x) => match x.as_u64().filter(|n| (1..=EXIT_MAX).contains(n)) { Some(n) => Kv::Val(n), None => { exit_errs.push((*k, format!("\"{k}\": {x} (slots after the fill, an integer 1..{EXIT_MAX})"))); Kv::Bad } },
        };
    }
    Ok(Ctl { mode, size, errs, exit, exit_errs })
}

/// one variant's counters
#[derive(Default)]
pub struct VStats {
    pub arms: u64, pub results: FxHashMap<&'static str, u64>, pub tries: u64, pub armed_slots: u64,
    /// the paper at the first size, row 10: fills and gross SOL at followers x1.0 / x0.8
    pub paper_n: u64, pub paper: [f64; 2],
    pub live_windows: u64, pub live_skips: FxHashMap<&'static str, u64>, pub live_ends: FxHashMap<&'static str, u64>, pub live_fills: u64,
}

/// the variants' state (inside the PD7 state; `cfg.list` None = off: nothing below is ever read)
pub struct V62 {
    pub cfg: VCfg,
    pub mode: [Mode; 2],
    /// a "live" found at the run's first read: held at log until the key reads something else
    pub held: [bool; 2],
    first_done: bool,
    /// a live variant window's size now (lamports) and the start's
    pub size: u64, pub size0: u64,
    pub list_n: usize, pub list_meta: serde_json::Value, list_mt: Option<std::time::SystemTime>, list_at: Option<Instant>,
    pub reloads: u64, pub list_errs: u64,
    pub st: [VStats; 2],
    pub ctl_changes: u64, pub ctl_errors: u64,
    /// dip63: a LIVE variant position's slot timer now (by variant: pd7v6, pd7v4; the keys, else p7::V_EXIT)
    pub exit: [u64; 2],
}
impl V62 {
    pub fn new(cfg: &VCfg, pd7_size: u64) -> V62 {
        let size = cfg.size.unwrap_or(pd7_size);
        V62 { cfg: cfg.clone(), mode: if cfg.on() { [Mode::Log; 2] } else { [Mode::Off; 2] }, held: [false; 2], first_done: false, size, size0: size, list_n: 0, list_meta: serde_json::Value::Null,
            list_mt: None, list_at: None, reloads: 0, list_errs: 0, st: Default::default(), ctl_changes: 0, ctl_errors: 0, exit: p7::V_EXIT }
    }
    pub fn on(&self) -> bool { self.cfg.on() }
    /// the mode of variant `var` (1 | 2)
    pub fn mode_of(&self, var: u8) -> Mode { if var == 0 || !self.on() { Mode::Off } else { self.mode[var as usize - 1] } }
    pub fn von(&self) -> [bool; 2] { [self.on() && self.mode[0] != Mode::Off, self.on() && self.mode[1] != Mode::Off] }
}

fn sorted(m: &FxHashMap<&'static str, u64>) -> String {
    let mut v: Vec<(&&str, &u64)> = m.iter().collect();
    v.sort();
    v.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")
}
fn map_json(m: &FxHashMap<&'static str, u64>) -> serde_json::Value { serde_json::Value::Object(m.iter().map(|(k, v)| (k.to_string(), serde_json::json!(v))).collect()) }

impl PsLive {
    /// the variants are configured
    pub(super) fn v62_on(&self) -> bool { self.pd7.as_ref().is_some_and(|d| d.v.on()) }

    /// the start (inside pd7_start, before the control file's first read): the list, the kinds' start records and line
    pub(super) fn v62_start(&mut self) {
        if !self.v62_on() { return; }
        self.v62_list_check(true);
        let fail_fee = self.cfg.fail_fee();
        let Some(d) = self.pd7.as_mut() else { return };
        d.core.von = d.v.von();
        let (k, psize, n, meta, size) = (d.cfg.k, d.cfg.size, d.v.list_n, d.v.list_meta.clone(), d.v.size);
        let path = d.v.cfg.list.clone().unwrap_or_default();
        for (i, kind) in KEYS.iter().enumerate() {
            // the monitor's generic per-kind paper block reads <kind>_start: the paper's size and k, the failed-try fee
            self.rec(serde_json::json!({"ev": format!("presend_live_{kind}_start"), "cfg": {"size": psize, "k": k, "size_live": size, "exit": p7::V_EXIT[i], "list": path, "band": if i == 0 { ">= 6%" } else { "4-6%" }},
                "mode": "log", "fail_fee": fail_fee, "wallets": n, "listed": n, "list": meta, "t": arbx::feeds::clock::now_ns()}));
        }
        self.line(format!("DIP62K PD7 VALUE-LIST ARMS: list {n} wallets ({path}) | \"pd7v6\": a listed wallet's own buy to >= 6% of supply, exit 1 slot | \"pd7v4\": to 4-6%, exit 2 slots | curve 31-110 SOL, window 20 slots, {k} tries per armed slot, PD7's holder check and price cap | both LOG at the start (hot keys \"pd7v6\" / \"pd7v4\": off | log | live; \"{KEY_SIZE}\": live size, now {:.3} SOL) | the list file is re-read when it changes",
            size as f64 / 1e9));
        if n == 0 { self.line("DIP62K PD7 VALUE-LIST ARMS: the list is EMPTY: nothing can arm until the file has wallets".into()); }
    }

    /// the list file: re-read when its mtime changes (every ~10 s from the tick; `force`: now). A bad file: the old list stays
    pub(super) fn v62_list_check(&mut self, force: bool) {
        let Some(d) = self.pd7.as_mut() else { return };
        let Some(path) = d.v.cfg.list.clone() else { return };
        if !force && d.v.list_at.is_some_and(|t| t.elapsed() < Duration::from_secs(10)) { return; }
        d.v.list_at = Some(Instant::now());
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if !force && mt == d.v.list_mt { return; }
        d.v.list_mt = mt;
        let got = std::fs::read(&path).map_err(|e| format!("read {path}: {e}")).and_then(|b| list_parse(&b));
        let was = d.v.list_n;
        let now = arbx::feeds::clock::now_ns();
        match got {
            Ok((set, meta)) => {
                let n = set.len();
                d.core.vlist = set; d.v.list_n = n; d.v.list_meta = meta.clone();
                if !force { d.v.reloads += 1; }
                self.rec(serde_json::json!({"ev": "presend_live_pd7v_list", "ok": true, "n": n, "was": was, "path": path, "list": meta, "start": force, "t": now}));
                if !force { self.line(format!("  PRESEND LIVE PD7 VALUE LIST reloaded: {was} -> {n} wallets ({path})")); }
            }
            Err(e) => {
                d.v.list_errs += 1;
                self.rec(serde_json::json!({"ev": "presend_live_pd7v_list", "ok": false, "err": e, "kept": was, "path": path, "start": force, "t": now}));
                self.line(format!("  PRESEND LIVE PD7 VALUE LIST NOT loaded ({e}): the list stays at {was} wallets"));
            }
        }
    }

    /// the control file's keys (read with the "predl7" key; nothing without the list flag)
    pub(super) fn v62_ctl_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        if !self.v62_on() { return; }
        // a file that is not JSON: the other readers of the same file say so; nothing changes here
        let Ok(c) = got else { return };
        let now = arbx::feeds::clock::now_ns();
        let (first, was, was_size, size0) = { let v = &mut self.pd7.as_mut().expect("on").v; let f = !v.first_done; v.first_done = true; (f, v.mode, v.size, v.size0) };
        for (k, e) in &c.errs {
            if let Some(d) = self.pd7.as_mut() { d.v.ctl_errors += 1; }
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip62k": true, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip62k: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        // dip63: the variants' exit keys (their own record / line; nothing while absent)
        self.v62_exit_apply(&c, path, now);
        let mut want = was;
        for i in 0..2 {
            let mut m = match c.mode[i] { Kv::Absent => Mode::Log, Kv::Val(m) => m, Kv::Bad => was[i] };
            let held = &mut self.pd7.as_mut().expect("on").v.held[i];
            if c.mode[i] == Kv::Val(Mode::Live) {
                if first { *held = true; }
                if *held { m = Mode::Log; }
            } else if c.mode[i] != Kv::Bad { *held = false; }
            if first && c.mode[i] == Kv::Val(Mode::Live) {
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEYS[i], "err": "held", "kept": "log", "path": path, "dip62k": true, "t": now}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip62k: \"{}\": \"live\" HELD at log: it was in the control file when the run started (write \"log\", then \"live\")", KEYS[i]));
            }
            want[i] = m;
        }
        let size = match c.size { Kv::Absent => size0, Kv::Val(n) => n, Kv::Bad => was_size };
        if want == was && size == was_size { return; }
        // a variant leaving live: its armed live windows end (open positions exit as usual)
        let mut ends: Vec<u64> = Vec::new();
        {
            let d = self.pd7.as_mut().expect("on");
            for i in 0..2 { if was[i] == Mode::Live && want[i] != Mode::Live { ends.extend(d.live_ids_of(i as u8 + 1)); } }
            d.v.mode = want; d.v.size = size; d.v.ctl_changes += 1;
            d.core.von = d.v.von();
        }
        for id in ends { self.disarm(id, "predl7_mode"); }
        let sol = |l: u64| l as f64 / 1e9;
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62k": {KEYS[0]: want[0].s(), KEYS[1]: want[1].s(), KEY_SIZE: sol(size)},
            "was": {"dip62k": {KEYS[0]: was[0].s(), KEYS[1]: was[1].s(), KEY_SIZE: sol(was_size)}}, "path": path, "t": now}));
        self.line(format!("  PRESEND LIVE LEDGER MODES dip62k: pd7v6 {} -> {}, pd7v4 {} -> {}, {KEY_SIZE} {} -> {} SOL ({path}){}", was[0].s(), want[0].s(), was[1].s(), want[1].s(), sol(was_size), sol(size),
            if want.contains(&Mode::Live) { " | LIVE: real PD7-style windows for the live kind(s), with the price limit and the on-chain holder check" } else { "" }));
    }

    /// dip63: "pd7v6_exit_slots" / "pd7v4_exit_slots" (absent: the fixed V_EXIT). Open positions follow at once (exit_of is read each tick)
    fn v62_exit_apply(&mut self, c: &Ctl, path: &str, now: u64) {
        for (k, e) in &c.exit_errs {
            if let Some(d) = self.pd7.as_mut() { d.v.ctl_errors += 1; }
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip63": true, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip63: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let Some(d) = self.pd7.as_mut() else { return };
        let was = d.v.exit;
        let mut want = was;
        for i in 0..2 { want[i] = match c.exit[i] { Kv::Absent => p7::V_EXIT[i], Kv::Val(n) => n, Kv::Bad => was[i] }; }
        if want == was { return; }
        d.v.exit = want; d.v.ctl_changes += 1;
        let ch: Vec<usize> = (0..2).filter(|i| want[*i] != was[*i]).collect();
        let obj = |v: &[u64; 2]| serde_json::Value::Object(ch.iter().map(|i| (KEYS_EXIT[*i].to_string(), serde_json::json!(v[*i]))).collect());
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip63": obj(&want), "was": {"dip63": obj(&was)}, "path": path, "t": now}));
        let what = ch.iter().map(|i| format!("{} {} -> {} slots", KEYS_EXIT[*i], was[*i], want[*i])).collect::<Vec<_>>().join(", ");
        let means = ch.iter().map(|i| format!("a LIVE {} position now sells {} slot(s) after its fill (paper keeps the fixed {})", KEYS[*i], want[*i], p7::V_EXIT[*i])).collect::<Vec<_>>().join("; ");
        self.line(format!("  PRESEND LIVE LEDGER MODES dip63: {what} ({path}) | {means}"));
    }

    /// the filter state's part (None without the list flag: dip62j's state, its hash unchanged)
    pub(super) fn v62_fs(&self) -> Option<[(&'static str, serde_json::Value); 3]> {
        let d = self.pd7.as_ref().filter(|d| d.v.on())?;
        Some([(KEYS[0], d.v.mode[0].s().into()), (KEYS[1], d.v.mode[1].s().into()), (KEY_SIZE, (d.v.size as f64 / 1e9).into())])
    }
    /// the 60 s status line's part ("" without the list flag)
    pub(super) fn v62_status(&self) -> String {
        let Some(d) = self.pd7.as_ref().filter(|d| d.v.on()) else { return String::new() };
        let v = &d.v;
        let one = |i: usize| { let s = &v.st[i]; format!("{} {}{}: arms {} results {{{}}} | paper row 10: {} fills {:+.4} (x0.8 {:+.4}) | live windows {} fills {} skips {{{}}}", NAMES[i + 1], v.mode[i].s().to_uppercase(),
            if v.held[i] { " (live HELD)" } else { "" }, s.arms, sorted(&s.results), s.paper_n, s.paper[0], s.paper[1], s.live_windows, s.live_fills, sorted(&s.live_skips)) };
        format!(" | DIP62K list {} wallets (reloads {}{}), live size {:.3} SOL{} | {} | {}", v.list_n, v.reloads, if v.list_errs > 0 { format!(", list errors {}", v.list_errs) } else { String::new() }, v.size as f64 / 1e9,
            if v.exit != p7::V_EXIT { format!(", live exits pd7v6 {} / pd7v4 {} slots (dip63 keys)", v.exit[0], v.exit[1]) } else { String::new() }, one(0), one(1))
    }
    /// run_end's part (None without the list flag)
    pub(super) fn v62_finish(&self) -> Option<serde_json::Value> {
        let d = self.pd7.as_ref().filter(|d| d.v.on())?;
        let v = &d.v;
        let one = |i: usize| { let s = &v.st[i]; serde_json::json!({"mode": v.mode[i].s(), "arms": s.arms, "results": map_json(&s.results), "tries": s.tries, "armed_slots": s.armed_slots,
            "paper_row10": {"fills": s.paper_n, "x1.0": s.paper[0], "x0.8": s.paper[1]}, "live_windows": s.live_windows, "live_fills": s.live_fills, "live_skips": map_json(&s.live_skips), "live_ends": map_json(&s.live_ends)}) };
        let mut j = serde_json::json!({"cfg": v.cfg.json(), "list": v.list_meta, "list_n": v.list_n, "reloads": v.reloads, "list_errs": v.list_errs, "size": v.size, KEYS[0]: one(0), KEYS[1]: one(1),
            "ctl_changes": v.ctl_changes, "ctl_errors": v.ctl_errors});
        // dip63: the live exits, only when a key moved them (absent: dip62s's run_end)
        if v.exit != p7::V_EXIT { j["exit_slots"] = serde_json::json!({KEYS_EXIT[0]: v.exit[0], KEYS_EXIT[1]: v.exit[1]}); }
        Some(j)
    }
}
