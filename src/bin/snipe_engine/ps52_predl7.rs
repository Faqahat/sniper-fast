// =====================================================================================================================
// dip52 PRE-DL7: the frozen holder-dump arm rule (src/predl7.rs = the rule; testdata/predl7_rule.json) as a third
// pre-send arm kind "predl7" beside T2 and re-arm. OFF unless --presend-live-predl7 on: then `pd7` is None, no hook below does
// anything and every record, line and try is dip51b's (the golden tests; dip52_tests.rs `dip52_off_is_dip51b`).
//
//   --presend-live-predl7 on                  the rule runs; its mode is the hot control key "predl7" (below), LOG at the start
//   --presend-live-predl7-size-sol X          a predl7 try's size (default: --presend-live-size-sol; (0, 2], <= --max-sol)
//   --presend-live-predl7-k N                 tries per armed slot (default 11, the rule's cost model; 1..50)
//   --presend-live-predl7-state PATH          the wallet list's saved copy: read at the start, written every ~10 min and at the end
//   --presend-live-predl7-preload PATH        a history built offline (ops/strategies/predl7/predl7_preload.py), merged at the start
//   --presend-live-predl7-unguarded on        live tries WITHOUT the on-chain holder check (the price limit only; default off)
//
// HOT KEY (the ledger control file, --presend-live-ledger-control; re-read every ~10 s on its mtime): "predl7": "off" | "log" | "live".
// Absent = "log". A bad value: the mode stays + presend_live_ledger_mode {ok: false}. Every change: a presend_live_ledger_mode
// record and a "PRESEND LIVE LEDGER MODES dip52" line; the filter state carries "predl7" (only with the flag given).
//   off   nothing of the rule runs (no list upkeep, no record); armed live windows end "predl7_mode"; the list is saved
//   log   the rule runs on the executed feed and SENDS NOTHING: every would-arm is a presend_live_predl7_arm record (holder, its
//         balance and %, reference / floor / limit, the window), every window ends in a presend_live_predl7_result record: the
//         dump (did it cross the limit), the paper fill per position row behind the dump (slot, price), the paper exit one slot
//         later, paper P&L at followers x1.0 / 0.8 / 0.6, and the tries that would have been sent with their cost
//   live  log, plus a real pre-send window per arm on the EXISTING machinery: the sender thread, the routes, the global / per-lane
//         rate caps, the fee budget, the one-position pauses, the breaker, the pause window, the blocklist (arm and per send), the
//         deadline guard, the dip19 account guard, the fill -> position -> sell path. What is its own: the try's limit (min tokens
//         out so that the price AFTER our buy is at or under the rule's limit, on the curve at the start of the slot), its size, its
//         k, its window (12 slots after the position stops qualifying / 20 after the arm / 30 ms after the holder is down to half),
//         its exit (the slot timer at 1 slot; no TP / SL / dump-exit / ms timer), its cap (no try while a predl7 position is open).
//         T2 and re-arm keep the token: a predl7 window never arms on a token with a window armed, and a T2 / wide trigger or a
//         re-arm check takes the token over (the predl7 window ends "superseded").
//
// THE HOLDER CHECK (dip52b). The rule buys when the HOLDER is at <= 0.5 x its pre-dump balance AND the price is at the limit. A live
// try carries both: pump's min-out for the price, and one Lighthouse instruction (right after the slot deadline) for the holder, on
// the holder's REAL token account as the true-balance book knows it (--presend-live-tbal on; no account known = no live window):
//   odd tries   AssertTokenAccount Amount <= floor(0.5 x bp + 1)   (the rule's own test; bp = its balance before its first sell)
//   even tries  AssertAccountInfo Lamports == 0                     (the account is CLOSED: the holder sold everything and closed it)
// Two variants because Lighthouse fails the amount test on a closed account (custom 6009; simulated 11-19) and 37% of the rule's
// dumps close the account in the dump tx itself; one transaction cannot say "<= X or closed". A failed check costs what any failed
// try costs. Landing results: "predl7_holder" (6001: the holder still holds / the account is still open), "predl7_no_account"
// (6009: the amount variant met a closed account). --presend-live-predl7-unguarded on sends without the instruction (never by default).
// Human-facing name: PD7 (lines, status); the records' kind and the control key stay "predl7".
//
// dip62f HOT KEY "predl7_size" (SOL): the size of a LIVE PD7 window. (0, 2] SOL and never above --max-sol when the run sends (the
// flag's own check). Absent = the start value (--presend-live-predl7-size-sol, else --presend-live-size-sol); a bad value is refused
// with a presend_live_ledger_mode {ok:false} record and the old one stays; a change = a record {"dip62f": {"predl7_size": new}}
// and a line. It applies to PD7 windows ARMED AFTER the change: a window keeps the size of its arm (its tries, its fill's cost, its
// position). THE PAPER KEEPS THE START SIZE (the rule's cells are priced at the start size and the reference size, fixed when the
// rule opens): "size" on the arm / result / start / run_end records stays the paper's; a live size that is not the start's is
// "size_live" on the arm and result records and "predl7_size" in the filter state (absent while it is the start's: dip62e's records).
// =====================================================================================================================
use super::*;
use arbx::predl7 as p7;

/// the control key
pub const KEY: &str = "predl7";
/// dip54 hot key: a LIVE predl7 position's slot timer (1..=40 slots; absent = the start value: --presend-live-predl7-exit-slots, else the rule's 1)
pub const KEY_EXIT: &str = "predl7_exit_slots";
pub const EXIT_MAX: u64 = 40;
/// dip62f hot key: a LIVE predl7 window's size (SOL, (0, 2], <= --max-sol; absent = the start value)
pub const KEY_SIZE: &str = "predl7_size";
pub const SIZE_MAX: u64 = 2_000_000_000;
/// the state is written every this many slots (~10 min)
const SAVE_SLOTS: u64 = 1500;
/// window ids kept for a late fill / an open position
const IDS: usize = 65_536;

#[derive(Clone, Debug, PartialEq)]
pub struct Pd7Cfg {
    pub on: bool,
    /// lamports
    pub size: u64,
    pub k: u64,
    pub state: Option<String>,
    pub preload: Option<String>,
    pub unguarded: bool,
    /// dip54: a live predl7 position's slot timer at the start (None: the rule's 1 slot). Paper records keep the rule's exit.
    pub exit_slots: Option<u64>,
}

impl Pd7Cfg {
    pub fn off() -> Pd7Cfg { Pd7Cfg { on: false, size: 0, k: 11, state: None, preload: None, unguarded: false, exit_slots: None } }

    /// the flags (`flags` = pslive's D52FLAGS: the names live there for the start-up flag check). `spend` = --presend-live-size-sol,
    /// `cap` = --max-sol, `live` = the run sends
    pub fn from_argv(argv: &[String], flags: &[&str; 7], spend: u64, cap: u64, live: bool) -> Result<Pd7Cfg> {
        let has = |f: &str| argv.iter().skip(1).any(|x| x == f);
        let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
        let [f_on, f_size, f_state, f_preload, f_k, f_ung, f_exit] = *flags;
        for f in flags.iter() { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        let on = match arg(f_on).as_deref() { None | Some("off") => false, Some("on") => true, Some(x) => bail!("{f_on} {x}: on | off") };
        if !on {
            if let Some(f) = flags[1..].iter().find(|f| has(f)) { bail!("{f} needs {f_on} on"); }
            return Ok(Pd7Cfg::off());
        }
        let size = match arg(f_size) {
            None => spend,
            Some(v) => { let x: f64 = v.parse().ok().filter(|x: &f64| x.is_finite()).with_context(|| format!("{f_size} {v}: not a number (SOL)"))?; (x * 1e9).round() as u64 }
        };
        if size == 0 || size > 2_000_000_000 { bail!("{f_size} must be in (0, 2] SOL"); }
        if live && size > cap { bail!("REFUSED: {f_size} {:.3} exceeds --max-sol (the per-buy cap)", size as f64 / 1e9); }
        let k = match arg(f_k) { None => 11, Some(v) => v.parse::<u64>().ok().filter(|k| (1..=50).contains(k)).with_context(|| format!("{f_k} {v}: tries per armed slot, 1..50"))? };
        let unguarded = match arg(f_ung).as_deref() { None | Some("off") => false, Some("on") => true, Some(x) => bail!("{f_ung} {x}: on | off") };
        let exit_slots = match arg(f_exit) { None => None, Some(v) => Some(v.parse::<u64>().ok().filter(|n| (1..=EXIT_MAX).contains(n)).with_context(|| format!("{f_exit} {v}: slots, 1..{EXIT_MAX}"))?) };
        Ok(Pd7Cfg { on, size, k, state: arg(f_state), preload: arg(f_preload), unguarded, exit_slots })
    }

    pub fn json(&self) -> serde_json::Value {
        let mut j = serde_json::json!({"size": self.size, "k": self.k, "state": self.state, "preload": self.preload, "unguarded": self.unguarded, "rule": p7::Params::V1.json()});
        if let Some(n) = self.exit_slots { j["exit_slots"] = n.into(); }      // dip54: only with the flag (without it: dip53's record)
        j
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Off, Log, Live }
impl Mode {
    pub fn s(self) -> &'static str { match self { Mode::Off => "off", Mode::Log => "log", Mode::Live => "live" } }
    pub fn parse(s: &str) -> Option<Mode> { match s { "off" => Some(Mode::Off), "log" => Some(Mode::Log), "live" => Some(Mode::Live), _ => None } }
}

/// the control file's "predl7": Ok(None) absent, Ok(Some(mode)), Err(why) (pure: unit-tested)
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Option<Mode>, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    match o.get(KEY) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(x) => x.as_str().and_then(Mode::parse).map(Some).ok_or_else(|| format!("\"{KEY}\": {x} (off | log | live)")),
    }
}

/// dip54: the control file's "predl7_exit_slots": Ok(None) absent, Ok(Some(n)) an integer 1..=EXIT_MAX, Err(why) (pure: unit-tested)
pub fn ctl_parse_exit(b: &[u8]) -> std::result::Result<Option<u64>, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    match o.get(KEY_EXIT) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(x) => x.as_u64().filter(|n| (1..=EXIT_MAX).contains(n)).map(Some).ok_or_else(|| format!("\"{KEY_EXIT}\": {x} (an integer 1..{EXIT_MAX})")),
    }
}

/// dip62f: the control file's "predl7_size": Ok(None) absent, Ok(Some(lamports)) a number of SOL in (0, 2] and <= `cap` (--max-sol when
/// the run sends; else 2 SOL), Err(why) (pure: unit-tested)
pub fn ctl_parse_size(b: &[u8], cap: u64) -> std::result::Result<Option<u64>, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let hi = SIZE_MAX.min(cap);
    match o.get(KEY_SIZE) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(x) => x.as_f64().filter(|f| f.is_finite()).map(|f| (f * 1e9).round()).filter(|l| *l >= 1.0 && *l <= hi as f64).map(|l| Some(l as u64))
            .ok_or_else(|| format!("\"{KEY_SIZE}\": {x} (SOL, above 0 and <= {}{})", hi as f64 / 1e9, if hi < SIZE_MAX { " = --max-sol" } else { "" })),
    }
}

/// the mode a control-file value gives. dip52b: live tries carry the holder check, so "live" is always taken (dip52a refused it
/// without --presend-live-predl7-unguarded on; that flag now only removes the check)
pub fn mode_allowed(want: Mode, _unguarded: bool) -> std::result::Result<Mode, &'static str> {
    Ok(want)
}
#[allow(dead_code)]
fn mode_allowed_52a(want: Mode, unguarded: bool) -> std::result::Result<Mode, &'static str> {
    if want == Mode::Live && !unguarded { Err("live refused: a live try carries the price limit but no holder-balance check (no such on-chain check in this build); start with --presend-live-predl7-unguarded on to allow it") } else { Ok(want) }
}

/// a live predl7 window as the SENDER sees it (in its SWin): the rule's reference for this slot, set by the main loop at each new slot
#[derive(Clone)]
pub struct Pd7W {
    /// the curve (lamports) at the start of the slot and the holder's balance (raw tokens) then
    pub ref_vsol: f64, pub bal: f64,
    /// a predl7 position is open (the cap: no try)
    pub cap: Arc<AtomicBool>,
    /// the holder check: (the holder's real token account, the ceiling = floor(r x bp + 1) raw tokens); None = sent without it
    /// (--presend-live-predl7-unguarded on)
    pub hold: Option<(Pk, u64)>,
    /// dip58: the PD7 group-risk gate withholds this window's tries now (set by the main loop at the arm and each armed slot; always
    /// false with --presend-live-pd7-grp off / log)
    pub grp: Arc<AtomicBool>,
    /// dip62i: the mint's rival payers for the PD7 rival gate, taken at the arm and kept by the main loop (`on` false: the gate off at the arm)
    pub rv: psrival49::RgSnap,
    /// dip62k: the variant that armed this window (0 = PD7 v1, 1 = pd7v6, 2 = pd7v4)
    /// dip62m: 3 = split, 4 = devx
    pub var: u8,
    /// dip62m: Some = a SPLIT / DEVX window: its own limit and its slot's withheld reason, kept by the main loop (None: PD7 / a variant)
    pub m: Option<super::ps62m::MW>,
    /// dip62n: Some = an HM1 window (kind 5): its own price limit and its slot's withheld reason, kept by the main loop
    pub h: Option<super::pshm1::HW>,
}

/// dip56: a predl7 position's wall-clock backstop (pure): max(the run's, its own hold's)
pub fn pd7_wall_ms(run_wall: u64, hold_slots: u64, deadman_live: bool) -> u64 { run_wall.max(ps43::st::wall_ms(hold_slots, deadman_live)) }

/// a human-facing line of a position / window of arm kind `kind` ends with " [kind]" (as a re-arm's " [rearm]"); None (T2): unchanged
pub fn kind_line(line: String, kind: Option<&str>) -> String { match kind { Some(k) => format!("{line} [{k}]"), None => line } }

/// which holder check try number `n` of a window carries: odd = the amount ceiling, even = "the account is closed"
#[inline]
pub fn check_of(n: u32) -> &'static str { if n % 2 == 1 { "amount" } else { "closed" } }

/// THE SENDER'S HOLDER CHECK: for a predl7 window with a known holder account, one Lighthouse instruction right after the guard (the
/// roles after it move by one); every other window (`w` None, or sent unguarded): nothing is touched
#[inline]
pub fn add_holder(w: Option<&Pd7W>, n: u32, ixs: &mut Vec<build::Ix>, roles: &mut pl::Roles) {
    let Some(ix) = holder_ix(w, n) else { return };
    let Some(g) = roles.guard else { return };
    ixs.insert(g as usize + 1, ix);
    for r in [&mut roles.ata, &mut roles.buy, &mut roles.tip] { if let Some(i) = r.as_mut() { if *i > g { *i += 1; } } }
}

/// dip63: the holder check instruction try `n` of a predl7-family window carries (add_holder's; the lean shape places it itself,
/// presend_lean::lean_attempt_ixs's `hold`); None: not such a window / sent unguarded
pub fn holder_ix(w: Option<&Pd7W>, n: u32) -> Option<build::Ix> {
    let (acct, ceiling) = w.and_then(|x| x.hold)?;
    let data = if check_of(n) == "amount" { p7::lh_token_amount_le(ceiling).to_vec() } else { p7::lh_account_closed().to_vec() };
    Some(build::Ix { program: *LIGHTHOUSE, accounts: vec![build::Meta { key: acct, signer: false, writable: false }], data })
}

/// a landed predl7 try that failed at its holder check (the instruction after the guard): its result. None: not that
pub fn holder_result(err: &str, roles: &pl::Roles) -> Option<&'static str> {
    let g = roles.guard?;
    if roles.ata != Some(g + 2) { return None; }
    let rest = err.strip_prefix(&format!("ix{}:", g + 1))?;
    Some(match rest.strip_prefix("custom:0x").and_then(|h| u32::from_str_radix(h, 16).ok()) {
        Some(p7::LH_ERR_ASSERT) => "predl7_holder",
        Some(p7::LH_ERR_ACCOUNT) => "predl7_no_account",
        _ => "predl7_check_other",
    })
}

/// THE SENDER'S LIMIT of a predl7 window's try (pure but for the cap's load): -> (min tokens out, the limit as a pre-buy price, the
/// limit state's virtual SOL); Err = no try now, why (counted as the sender's other not-sent reasons)
#[inline]
pub fn att_limit(w: &Pd7W, vsol: u64, vtok: u64, spend: u64, fr: f64) -> std::result::Result<(u64, f64, u64), &'static str> {
    if w.cap.load(Ordering::Relaxed) { return Err("predl7_cap"); }
    if w.grp.load(Ordering::Relaxed) { return Err("pd7_grp_withheld"); }
    // dip62m: a SPLIT / DEVX window's own limit (never PD7's)
    if let Some(m) = &w.m { return super::ps62m::att_limit(w, m, vsol, vtok, spend, fr); }
    // dip62n: an HM1 window's own limit (never PD7's)
    if let Some(h) = &w.h { return super::pshm1::att_limit(w, h, vsol, vtok, spend, fr); }
    p7::try_limit(w.ref_vsol, vsol as f64 * vtok as f64, w.bal, spend, fr, p7::Params::of_var(w.var))
}

/// a live window's own state (the probe's Win / SWin hold the rest)
pub(super) struct LiveW { pub(super) mint: Pk, pub(super) holder: Pk, pub(super) arm_slot: u64, pub(super) en_slot: u64, pub(super) stop: Option<&'static str>, pub(super) bp: Option<f64>, pub(super) acct: Option<Pk>, /* dip62k: the variant (0 = v1); dip62m: 3 split, 4 devx */ pub(super) var: u8 }

/// what an armed rule window remembers for its result record
struct Note { mode: Mode, live_w: Option<u64>, live_skip: Option<&'static str>, other: Option<&'static str>, k: u64, size: u64, /* dip62f: the live size at the arm */ size_live: u64, /* dip62k */ var: u8 }

#[derive(Default)]
struct Stats {
    arms: u64, results: FxHashMap<&'static str, u64>, tries: u64, armed_slots: u64,
    /// paper at the first size: fills and gross SOL at rows 10 / 20 (followers x1.0, x0.8)
    paper_n: [u64; 2], paper: [[f64; 2]; 2], xcross: u64,
    /// the above-half class at row 10, the first size: its early-buy paper fills and gross (x1.0, x0.8)
    x_n: u64, x_paper: [f64; 2],
    live_windows: u64, live_skips: FxHashMap<&'static str, u64>, live_ends: FxHashMap<&'static str, u64>, live_fills: u64, superseded: u64,
    saves: u64, save_errs: u64, ctl_changes: u64, ctl_errors: u64,
}

enum SaveMsg { J(p7::Jr), Save(u64), Stop(crossbeam_channel::Sender<std::result::Result<usize, String>>) }

/// the probe's PRE-DL7 state
pub struct Pd7 {
    pub cfg: Pd7Cfg,
    pub mode: Mode,
    pub core: p7::Core,
    pub(super) wins: FxHashMap<u64, LiveW>,
    by_key: FxHashMap<(Pk, Pk), u64>,
    /// every predl7 window id (bounded): its holder and arm slot (a fill / a position after the window ended)
    /// dip62f: + the window's size (the live size at its arm)
    /// dip62k: + the window's variant (0 = v1)
    ids: FxHashMap<u64, (Pk, u64, u64, u8)>, ids_q: VecDeque<u64>,
    notes: FxHashMap<(Pk, Pk), Note>,
    pub(super) cap: Arc<AtomicBool>,
    /// the executed feed's slot clock; the feed's first slot (the list's gap to it)
    pub(super) clock: u64, first_slot: u64,
    ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    saved: u64,
    saver: Option<crossbeam_channel::Sender<SaveMsg>>,
    st: Stats,
    /// dip54: a live predl7 position's slot timer now (the hot key, else the start flag, else the rule's 1)
    pub exit_live: u64,
    /// dip62f: a live predl7 window's size now (the hot key "predl7_size", else the start's) and the key's ceiling (--max-sol when the run sends)
    pub size_live: u64, pub size_cap: u64,
    /// the start's load (state / preload: wallets, records added, last slot / the error)
    loaded: Vec<serde_json::Value>,
    hist_last: u64,
    /// dip58 the group-risk gate (None: --presend-live-pd7-grp off; set at the start)
    pub grp: Option<super::ps58_pd7grp::G58>,
    /// dip62k: the value-list variants (off without --presend-live-pd7v-list)
    pub v: super::ps62k::V62,
    /// dip62m: the SPLIT / DEVX kinds (off without their list flags)
    pub m: super::ps62m::M62,
    /// dip62n: the HM1 kind (off without its preload flag)
    pub h: super::pshm1::H1,
}

impl Pd7 {
    pub fn is_win(&self, w: u64) -> bool { self.ids.contains_key(&w) }
    /// dip62k: a live position's slot timer: PD7's own (`exit_live`), a variant's fixed one
    /// dip62m: a SPLIT / DEVX position's own hot key
    /// dip63: a pd7v6 / pd7v4 position's "pd7v6_exit_slots" / "pd7v4_exit_slots" (absent = the fixed p7::V_EXIT 1 / 2)
    pub fn exit_of(&self, w: u64) -> u64 { match self.var_of(w) { 0 => self.exit_live, v @ (1 | 2) => self.v.exit[v as usize - 1], arbx::hm1::KIND => self.h.exit, v => self.m.exit[arbx::predl7m::ix(v)] } }
    /// dip62k: window `w`'s variant (0 = v1 / not a PD7 window)
    pub fn var_of(&self, w: u64) -> u8 { self.ids.get(&w).map_or(0, |x| x.3) }
    /// dip62k: the armed live windows of variant `var`
    pub fn live_ids_of(&self, var: u8) -> Vec<u64> { self.wins.iter().filter(|(_, w)| w.var == var).map(|(id, _)| *id).collect() }
    pub(super) fn note_id(&mut self, id: u64, holder: Pk, arm_slot: u64, size: u64, var: u8) {
        self.ids.insert(id, (holder, arm_slot, size, var)); self.ids_q.push_back(id);
        while self.ids_q.len() > IDS { if let Some(o) = self.ids_q.pop_front() { self.ids.remove(&o); } }
    }

    /// the rule's state at a start: the saved list and the preload merged (a missing state file is a fresh start; a bad file is named
    /// and left out: the rule then starts with what it has). `thread`: the saver thread (a run); false: the tests save inline
    pub fn open(cfg: &Pd7Cfg, thread: bool) -> Pd7 { Pd7::open_v(cfg, thread, &super::ps62k::VCfg::default()) }
    /// dip62k: with the value-list variants' flags
    pub fn open_v(cfg: &Pd7Cfg, thread: bool, vcfg: &super::ps62k::VCfg) -> Pd7 {
        let mut core = p7::Core::new(p7::Params::V1, { let s = cfg.size as f64 / 1e9; if (s - p7::REF_SIZE).abs() < 1e-9 { vec![s] } else { vec![s, p7::REF_SIZE] } });
        let mut loaded = Vec::new();
        for (what, path) in [("state", cfg.state.as_deref()), ("preload", cfg.preload.as_deref())] {
            let Some(p) = path else { continue };
            if what == "state" && !std::path::Path::new(p).exists() { loaded.push(serde_json::json!({"file": what, "path": p, "ok": true, "new": true})); continue; }
            match core.hist.load(p) {
                Ok((w, n, slot)) => loaded.push(serde_json::json!({"file": what, "path": p, "ok": true, "wallets": w, "added": n, "slot": slot})),
                Err(e) => { eprintln!("DIP52 PD7: {what} file NOT loaded ({e}): the list starts without it"); loaded.push(serde_json::json!({"file": what, "path": p, "ok": false, "err": e})); }
            }
        }
        let hist_last = core.hist.last_slot();
        let saver = match (&cfg.state, thread) {
            (Some(path), true) => {
                core.hist.jr = Some(Vec::new());
                let (tx, rx) = crossbeam_channel::unbounded::<SaveMsg>();
                let (mut copy, path) = (core.hist.copy(), path.clone());
                std::thread::Builder::new().name("pd7-save".into()).spawn(move || {
                    while let Ok(m) = rx.recv() {
                        match m {
                            SaveMsg::J(j) => copy.apply(j),
                            SaveMsg::Save(slot) => { if let Err(e) = p7::Hist::save(&copy.to_json(slot), &path) { eprintln!("DIP52 PD7: list NOT saved: {e}"); } }
                            SaveMsg::Stop(ack) => { let _ = ack.send(p7::Hist::save(&copy.to_json(copy.last_slot()), &path).map(|_| copy.wallets())); break; }
                        }
                    }
                }).expect("pd7-save thread");
                Some(tx)
            }
            _ => None,
        };
        Pd7 { cfg: cfg.clone(), mode: Mode::Log, core, wins: FxHashMap::default(), by_key: FxHashMap::default(), ids: FxHashMap::default(), ids_q: VecDeque::new(), notes: FxHashMap::default(),
            cap: Arc::new(AtomicBool::new(false)), clock: 0, first_slot: 0, ctl: None, saved: 0, saver, st: Stats::default(), exit_live: cfg.exit_slots.unwrap_or(p7::Params::V1.exit), size_live: cfg.size, size_cap: SIZE_MAX, loaded, hist_last, grp: None, v: super::ps62k::V62::new(vcfg, cfg.size), m: super::ps62m::M62::new(&super::ps62m::MCfg::default()), h: super::pshm1::H1::new(&super::pshm1::HCfg::default()) }
    }

    fn save(&mut self, slot: u64) {
        let Some(path) = self.cfg.state.clone() else { return };
        self.st.saves += 1;
        match &self.saver {
            Some(tx) => { let _ = tx.send(SaveMsg::Save(slot)); }
            None => { if let Err(e) = p7::Hist::save(&self.core.hist.to_json(slot), &path) { self.st.save_errs += 1; eprintln!("DIP52 PD7: list NOT saved: {e}"); } }
        }
    }
}

impl Pd7 {
    /// disarm(): a predl7 window ended: its record's part (None: not one)
    pub(super) fn end(&mut self, id: u64, why: &'static str) -> Option<serde_json::Value> {
        let w = self.wins.remove(&id)?;
        if self.by_key.get(&(w.mint, w.holder)) == Some(&id) { self.by_key.remove(&(w.mint, w.holder)); }
        // dip62m: a SPLIT / DEVX window's end goes to its kind's counters; its record names the kind
        // dip62n: an HM1 window's end goes to its own counters
        if w.var == arbx::hm1::KIND { return Some(self.h.end(id, &w, why)); }
        if w.var >= arbx::predl7m::SPLIT { return Some(self.m.end(id, &w, why)); }
        // dip62k: a variant window's end goes to its own counters; its record names the variant
        if w.var != 0 {
            let s = &mut self.v.st[w.var as usize - 1];
            *s.live_ends.entry(why).or_default() += 1;
            if why == "filled" { s.live_fills += 1; }
            return Some(serde_json::json!({"holder": b58(&w.holder), "arm_slot": w.arm_slot, "en_slot": w.en_slot, "stop": w.stop, "holder_before": w.bp, "holder_acct": w.acct.map(|a| b58(&a)), "variant": p7::KINDS[w.var as usize]}));
        }
        *self.st.live_ends.entry(why).or_default() += 1;
        if why == "filled" { self.st.live_fills += 1; }
        if why == "superseded" { self.st.superseded += 1; }
        Some(serde_json::json!({"holder": b58(&w.holder), "arm_slot": w.arm_slot, "en_slot": w.en_slot, "stop": w.stop, "holder_before": w.bp, "holder_acct": w.acct.map(|a| b58(&a))}))
    }
}

fn sorted(m: &FxHashMap<&'static str, u64>) -> String {
    let mut v: Vec<(&&str, &u64)> = m.iter().collect();
    v.sort();
    v.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")
}
fn map_json(m: &FxHashMap<&'static str, u64>) -> serde_json::Value {
    serde_json::Value::Object(m.iter().map(|(k, v)| (k.to_string(), serde_json::json!(v))).collect())
}

impl PsLive {
    /// window `w` is a predl7 window (armed, ended, or its position open)
    #[inline]
    pub(super) fn pd7_w(&self, w: u64) -> bool { self.pd7.as_ref().is_some_and(|d| d.is_win(w)) }
    /// what a try of window `w` spends, if it is a predl7 window
    pub(super) fn pd7_spend(&self, w: u64) -> Option<u64> { self.pd7.as_ref().and_then(|d| d.ids.get(&w)).map(|x| x.2) }
    /// a predl7 position's exit: (slot timer, ms timer) = (dip54: `exit_live`, the rule's 1 slot unless the flag / hot key says more; none); None: not a predl7 window
    pub(super) fn pd7_exit(&self, w: u64) -> Option<(u64, u64)> { self.pd7.as_ref().filter(|d| d.is_win(w)).map(|d| (d.exit_of(w), 0)) }
    /// dip62k: the record kind of PD7 window `w`: "predl7", or its variant's ("pd7v6" / "pd7v4")
    pub(super) fn pd7_kind(&self, w: u64) -> &'static str { p7::KINDS[self.pd7.as_ref().map_or(0, |d| d.var_of(w)) as usize] }
    /// dip56: a live predl7 position's wall-clock backstop (ms): the run's own (dip55), and never under what its OWN hold needs (hold
    /// slots x 400 + 3000 ms; x 215 + 600 while the dead-man is live), so a hold longer than the run's exit slots is not sold early
    /// by the clock. A hold not longer than the run's exit slots: exactly dip55's limit. None: not a predl7 window
    pub(super) fn pd7_wall(&self, w: u64) -> Option<u64> {
        let d = self.pd7.as_ref().filter(|d| d.is_win(w))?;
        Some(pd7_wall_ms(self.wall43(), d.exit_of(w), self.d43.deadman_live))
    }
    /// dip56: the line that names a live PD7 position's exits as they are now (the start; a change of the hold)
    pub(super) fn pd7_exit_line(&self) {
        let Some(d) = self.pd7.as_ref() else { return };
        let (run, eff) = (self.wall43(), pd7_wall_ms(self.wall43(), d.exit_live, self.d43.deadman_live));
        self.line(format!("DIP56 PD7 exits (a LIVE position): slot timer {} slot(s) after the fill | wall-clock backstop {eff} ms ({}) | the run's ms timer ({} ms) and the exact-exit wake-up do not apply to it",
            d.exit_live, if eff > run { format!("its own hold's: the run's {run} ms would sell a {}-slot hold early", d.exit_live) } else { "the run's own".to_string() }, self.cfg.exit_ms));
    }
    /// an armed predl7 window's 30 ms stop reason
    pub(super) fn pd7_stop_why(&self, id: u64) -> Option<&'static str> { self.pd7.as_ref().and_then(|d| d.wins.get(&id)).and_then(|w| w.stop) }
    /// the fill / realized records' tag of a predl7 window
    pub(super) fn pd7_tag(&self, w: u64) -> Option<serde_json::Value> {
        let (holder, arm_slot, _, var) = self.pd7.as_ref().and_then(|d| d.ids.get(&w))?;
        let mut j = serde_json::json!({"holder": b58(holder), "arm_slot": arm_slot});
        if *var != 0 { j["variant"] = p7::KINDS[*var as usize].into(); }
        Some(j)
    }

    /// the start: the mode (the control file's key, else log), the start record and lines (nothing without the flag)
    pub(super) fn pd7_start(&mut self) {
        if self.pd7.is_none() { return; }
        // dip58: the group-risk gate's state (nothing with its flag off) before the control file's first read
        self.g58_start();
        // dip62k: the value list and the variants' start records (nothing without the list flag)
        self.v62_start();
        // dip62m: the SPLIT / DEVX lists and start records (nothing without their list flags)
        self.m62_start();
        // dip62n: the HM1 model / history and its start record (nothing without its preload flag)
        self.hm1_start();
        let Some(d) = self.pd7.as_mut() else { return };
        d.ctl = self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now()));
        d.size_cap = self.cfg.size_cap;
        let (wallets, recs, listed) = (d.core.hist.wallets(), d.core.hist.recs(), d.core.hist.listed_now(&d.core.p));
        let r = serde_json::json!({"ev": "presend_live_predl7_start", "cfg": d.cfg.json(), "mode": d.mode.s(), "fail_fee": self.cfg.fail_fee(), "loaded": d.loaded, "wallets": wallets, "records": recs,
            "listed": listed, "list_last_slot": d.hist_last, "t": arbx::feeds::clock::now_ns()});
        let l = format!("DIP52 PD7 (PRE-DL7 v1, frozen rule 8c3fd1f0): holder-dump arm kind \"predl7\" | size {:.3} SOL, {} tries per armed slot, window {} slots after the arm / {} after the position stops qualifying, buy at holder <= {:.0}% and price <= floor + {:.1} x (reference - floor), exit {} slot, cap {} | list: {wallets} wallets, {recs} buys, {listed} listed now (state {}, preload {}) | control key \"{KEY}\": off | log | live (start: log){}",
            d.cfg.size as f64 / 1e9, d.cfg.k, d.core.p.wmax, d.core.p.grace, d.core.p.r * 100.0, d.core.p.f, d.exit_live, d.core.p.cap, d.cfg.state.as_deref().unwrap_or("none"), d.cfg.preload.as_deref().unwrap_or("none"),
            if d.cfg.unguarded { " | UNGUARDED: live tries carry the price limit only, NO on-chain holder check (--presend-live-predl7-unguarded on)" }
            else if self.cfg.c43.tbal { " | live tries carry the holder check (Lighthouse: amount <= half / account closed, alternating) on the holder's real token account" }
            else { " | live tries need the holder's real token account: --presend-live-tbal is OFF, so NO live window can arm (log is unaffected)" });
        self.rec(r);
        self.line(l);
        if wallets == 0 { self.line("DIP52 PD7: the wallet list is EMPTY (no state, no preload): nothing can arm until wallets build a history (>= 2 closed buys each)".into()); }
        self.pd7_ctl_check(true);
        // dip56: the effective exit limits, after the control file's hold was read
        self.pd7_exit_line();
    }

    /// the control file's "predl7" (every ~10 s from tick, on its mtime; `force`: now)
    pub(super) fn pd7_ctl_check(&mut self, force: bool) {
        let Some(d) = self.pd7.as_mut() else { return };
        let Some((path, mt0, at)) = d.ctl.clone() else { return };
        if !force && at.elapsed() < Duration::from_secs(10) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = d.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = d.ctl.as_mut() { c.1 = mt; }
        // a missing file: every reader's default (log)
        let bytes = std::fs::read(&path);
        let got = match &bytes { Ok(b) => ctl_parse(b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None), Err(e) => Err(e.to_string()) };
        let gx = match &bytes { Ok(b) => ctl_parse_exit(b), Err(_) => Ok(None) };
        self.pd7_ctl_apply(got, &path);
        self.pd7_exit_apply(gx, &path);
        // dip62f: "predl7_size" (nothing while the key is absent and the size is the start's)
        let cap = self.pd7.as_ref().map_or(SIZE_MAX, |d| d.size_cap);
        let gs = match &bytes { Ok(b) => ctl_parse_size(b, cap), Err(_) => Ok(None) };
        self.pd7_size_apply(gs, &path);
        // dip58: "pd7_grp" (only with its flag: g58_ctl_apply does nothing otherwise)
        if self.pd7.as_ref().is_some_and(|d| d.grp.is_some()) {
            let gg = match &bytes { Ok(b) => super::ps58_pd7grp::ctl_parse(b), Err(_) => Ok(None) };
            self.g58_ctl_apply(gg, &path);
        }
        // dip62k: "pd7v6" / "pd7v4" / "pd7v_size" (only with the list flag; a missing file = no keys)
        if self.v62_on() {
            let cap = self.pd7.as_ref().map_or(SIZE_MAX, |d| d.size_cap);
            let gv = match &bytes { Ok(b) => super::ps62k::ctl_parse(b, cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => super::ps62k::ctl_parse(b"{}", cap), Err(e) => Err(e.to_string()) };
            self.v62_ctl_apply(gv, &path);
        }
        // dip62m: "split" / "devx" and their size / exit keys (only with a list flag; a missing file = no keys)
        if self.m62_on() {
            let cap = self.pd7.as_ref().map_or(SIZE_MAX, |d| d.size_cap);
            let gm = match &bytes { Ok(b) => super::ps62m::ctl_parse(b, cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => super::ps62m::ctl_parse(b"{}", cap), Err(e) => Err(e.to_string()) };
            self.m62_ctl_apply(gm, &path);
            // dip62q: "devx_score" / "devx_score_model" / "devx_keep_on_t2" (absent = off: dip62p)
            let gq = match &bytes { Ok(b) => super::ps62q::dctl_parse(b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => super::ps62q::dctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
            self.m62q_ctl_apply(gq, &path);
        }
        // dip62n: "hm1" and its keys (only with the preload flag; a missing file = no keys)
        if self.hm1_on() {
            let cap = self.pd7.as_ref().map_or(SIZE_MAX, |d| d.size_cap);
            let gh = match &bytes { Ok(b) => super::pshm1::ctl_parse(b, cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => super::pshm1::ctl_parse(b"{}", cap), Err(e) => Err(e.to_string()) };
            self.hm1_ctl_apply(gh, &path);
            // dip62q: "hm1_missing" / "hm1_acct_fallback" / "hm1_tier" ... (absent = off: dip62p)
            let gq = match &bytes { Ok(b) => super::ps62q::hctl_parse(b, cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => super::ps62q::hctl_parse(b"{}", cap), Err(e) => Err(e.to_string()) };
            self.hm1q_ctl_apply(gq, &path);
        }
        // dip62i: "pd7_rival" / "pd7_rival_max" (only with its flag: rv62_ctl_apply does nothing otherwise; a missing file = no keys)
        if self.d62i.cfg.on {
            let gr = match &bytes { Ok(b) => super::ps62i::ctl_parse(b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => super::ps62i::ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
            self.rv62_ctl_apply(gr, &path);
        }
    }

    /// dip54: apply the control file's "predl7_exit_slots" (absent: back to the start value). Open positions follow at the next tick.
    pub(super) fn pd7_exit_apply(&mut self, got: std::result::Result<Option<u64>, String>, path: &str) {
        let Some(d) = self.pd7.as_mut() else { return };
        let was = d.exit_live;
        match got {
            Err(e) => {
                d.st.ctl_errors += 1;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY_EXIT, "err": e, "kept": was, "path": path, "dip54": true, "t": arbx::feeds::clock::now_ns()}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip54: \"{KEY_EXIT}\" REFUSED ({e}): stays {was}"));
            }
            Ok(n) => {
                let n = n.or(d.cfg.exit_slots).unwrap_or(d.core.p.exit);
                if n == was { return; }
                d.exit_live = n; d.st.ctl_changes += 1;
                let rule = d.core.p.exit;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip54": {KEY_EXIT: n}, "was": {"dip54": {KEY_EXIT: was}}, "path": path, "t": arbx::feeds::clock::now_ns()}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip54: {KEY_EXIT} {was} -> {n} slots ({path}) | a LIVE PD7 position now sells {n} slot(s) after its fill (paper records keep the rule's {rule} slot)"));
                self.pd7_exit_line();
            }
        }
    }

    /// dip62f: apply the control file's "predl7_size" (absent: back to the start size). Windows armed from now on take it
    pub(super) fn pd7_size_apply(&mut self, got: std::result::Result<Option<u64>, String>, path: &str) {
        let Some(d) = self.pd7.as_mut() else { return };
        let was = d.size_live;
        let sol = |l: u64| l as f64 / 1e9;
        match got {
            Err(e) => {
                d.st.ctl_errors += 1;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY_SIZE, "err": e, "kept": sol(was), "path": path, "dip62f": true, "t": arbx::feeds::clock::now_ns()}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip62f: \"{KEY_SIZE}\" REFUSED ({e}): stays {}", sol(was)));
            }
            Ok(n) => {
                let n = n.unwrap_or(d.cfg.size);
                if n == was { return; }
                d.size_live = n; d.st.ctl_changes += 1;
                let paper = d.cfg.size;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62f": {KEY_SIZE: sol(n)}, "was": {"dip62f": {KEY_SIZE: sol(was)}}, "path": path, "t": arbx::feeds::clock::now_ns()}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip62f: {KEY_SIZE} {} -> {} SOL ({path}) | LIVE PD7 windows armed from now on; an armed window / open position keeps its size (paper records keep {} SOL)", sol(was), sol(n), sol(paper)));
            }
        }
    }

    /// apply a parsed control value (the tests call it directly)
    pub(super) fn pd7_ctl_apply(&mut self, got: std::result::Result<Option<Mode>, String>, path: &str) {
        let Some(d) = self.pd7.as_mut() else { return };
        let was = d.mode;
        let unguarded = d.cfg.unguarded;
        let want = got.and_then(|m| mode_allowed(m.unwrap_or(Mode::Log), d.cfg.unguarded).map_err(|e| e.to_string()));
        match want {
            Err(e) => {
                d.st.ctl_errors += 1;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY, "err": e, "kept": was.s(), "path": path, "dip52": true, "t": arbx::feeds::clock::now_ns()}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip52: \"{KEY}\" REFUSED ({e}): stays {}", was.s()));
            }
            Ok(m) if m == was => {}
            Ok(m) => {
                d.st.ctl_changes += 1;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip52": {KEY: m.s()}, "was": {"dip52": {KEY: was.s()}}, "path": path, "t": arbx::feeds::clock::now_ns()}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip52: {KEY} {} -> {} ({path}){}", was.s(), m.s(),
                    if m == Mode::Live { if unguarded { " | LIVE UNGUARDED: real tries with the price limit only (no on-chain holder check)" } else { " | LIVE: real tries on the T2 machinery with the price limit and the on-chain holder check" } } else { "" }));
                self.pd7_set_mode(m);
            }
        }
    }

    /// the mode now: leaving live ends the armed live windows ("predl7_mode"; open positions exit as usual); off saves the list
    pub(super) fn pd7_set_mode(&mut self, m: Mode) {
        let Some(d) = self.pd7.as_mut() else { return };
        let was = d.mode;
        d.mode = m;
        if was == Mode::Live && m != Mode::Live {
            // dip62k: PD7's own windows (a variant's follow its own key)
            let ids: Vec<u64> = d.live_ids_of(0);
            for id in ids { self.disarm(id, "predl7_mode"); }
        }
        // dip62m: the rule's feed stops with "off": the SPLIT / DEVX windows go with it (nothing without their flags)
        if m == Mode::Off { self.m62_pd7_off(); }
        // dip62n: the same for HM1's windows (nothing without its flag)
        if m == Mode::Off { self.hm1_pd7_off(); }
        if m == Mode::Off { if let Some(d) = self.pd7.as_mut() { let s = d.clock; d.save(s); } }
    }

    /// ONE EXECUTED TX (on_exec, after T2 / re-arm decided on its trades): the rule's clock, creates and trades; its events
    pub(super) fn pd7_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let user = self.user;
        // dip62n: the HM1 worker's plans and results (nothing without its preload flag; while "predl7" is off they are dropped)
        if self.pd7.as_ref().is_some_and(|d| d.h.on()) { self.hm1_exec(a, x, launch_of, reactive_open); }
        let Some(d) = self.pd7.as_mut() else { return };
        if d.mode == Mode::Off { return; }
        if d.first_slot == 0 { d.first_slot = a.slot; }
        // a new slot on the executed feed: the live windows' reference (the curve and the holder's balance as the slot starts), then the
        // rule's own clock
        let new_slot = a.slot > d.clock;
        if new_slot {
            d.clock = a.slot;
            if !d.wins.is_empty() {
                let mut g = self.sh.wins.lock().unwrap();
                for (id, w) in d.wins.iter() {
                    // dip62m: a SPLIT / DEVX window's reference and ceiling are its own rule's (m62_clock below)
                    if w.var >= arbx::predl7m::SPLIT { continue; }
                    let Some((vs, bal)) = d.core.latest(&w.mint, &w.holder) else { continue };
                    if let Some(p) = g.iter_mut().find(|s| s.id == *id).and_then(|s| s.pd7.as_mut()) {
                        p.ref_vsol = vs; p.bal = bal;
                        // the holder check's ceiling: half of its balance before its first sell (not sold yet: of its balance now)
                        if let Some(h) = p.hold.as_mut() { h.1 = p7::holder_ceiling(w.bp.unwrap_or(bal), &d.core.p); }
                    }
                }
            }
        }
        d.core.clock(a.slot);
        // dip62m: a new slot: the SPLIT / DEVX windows' verdicts, first sends, ends and papers (nothing without their flags)
        if new_slot && d.m.any() { self.m62_clock(a.slot, launch_of, reactive_open); }
        let Some(d) = self.pd7.as_mut() else { return };
        // dip58: a new slot: the group-risk gate's verdict of every armed live window again (nothing with its flag off)
        if new_slot && d.grp.is_some() { self.g58_slot(a.slot); }
        let Some(d) = self.pd7.as_mut() else { return };
        // a failed tx carries no pump event (the clock above is all it gives)
        if !x.ok { return self.pd7_flush(); }
        for c in &x.creates { d.core.create(c.mint, a.slot, c.creator); }
        let payer = a.tx.keys.first().copied();
        let single = x.trades.len() == 1 && x.creates.is_empty();
        for (j, e) in x.trades.iter().enumerate().filter(|(_, e)| e.tok != 0) {
            let evs = {
                let Some(d) = self.pd7.as_mut() else { return };
                // our own buys and sells move the curve; the rule learns nothing else from them
                if e.user == user {
                    d.core.curve_only(&e.mint, a.slot, e.vsol as f64);
                    // dip62m: the same for its windows (nothing without their flags)
                    if d.m.any() { d.m.core.curve(&e.mint, e.vsol as f64, e.vtok, arbx::presend::fee_rate(e.fbps, e.cbps), a.slot, x.index as u32); }
                    continue;
                }
                d.core.trade(&p7::Tr { s: a.slot, i: x.index as u32, bt: a.t_rx / 1_000_000_000, mint: e.mint, user: e.user, buy: e.buy, sol: e.sol as f64, tok: e.tok as f64, vsol: e.vsol as f64,
                    plain: single && payer == Some(e.user), sig: p7::Sig::Raw(&a.tx.sig) });
                // dip62m: with its kinds on the trade goes on to them below (off: dip62l's `continue`)
                if d.core.ev.is_empty() { if d.m.any() { Vec::new() } else { continue; } } else { d.core.take() }
            };
            let cur = (e.vsol, e.vtok, arbx::presend::fee_rate(e.fbps, e.cbps), (a.slot, x.index as u32, j as i32), a.t_rx);
            for ev in evs { self.pd7_event(ev, cur, launch_of, reactive_open); }
            // dip62m: the SPLIT / DEVX rules on this trade, after PD7 and its variants decided on it (nothing without their flags)
            self.m62_trade(a, x, e, launch_of, reactive_open);
        }
        self.pd7_flush();
    }

    /// after a tx: the clock's own events (windows the sweep closed, dumps whose paper is due), the list's changes to the saver
    fn pd7_flush(&mut self) {
        let Some(d) = self.pd7.as_mut() else { return };
        if let (Some(tx), Some(j)) = (&d.saver, d.core.hist.jr.as_mut()) { for m in j.drain(..) { let _ = tx.send(SaveMsg::J(m)); } }
        if d.core.ev.is_empty() { return; }
        let evs = d.core.take();
        for ev in evs { if let p7::Ev::Result(r) = ev { self.pd7_result(*r); } }
    }

    /// one event of the rule. `cur` = the trade that produced it: (vsol, vtok, fee rate, chain position, t_rx)
    fn pd7_event(&mut self, ev: p7::Ev, cur: (u64, u64, f64, (u64, u32, i32), u64), launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        match ev {
            p7::Ev::Arm { mint, holder, a } => self.pd7_arm(mint, holder, a, cur, launch_of, reactive_open),
            p7::Ev::Window { mint, holder, close } => {
                // the position stopped qualifying: the live window's last slot moves in (the tick ends it "expired" past it)
                let Some(d) = self.pd7.as_mut() else { return };
                let Some(&id) = d.by_key.get(&(mint, holder)) else { return };
                if let Some(w) = d.wins.get_mut(&id) { w.en_slot = w.en_slot.min(close); }
                if let Some(w) = self.wins.get_mut(&id) { w.en_slot = w.en_slot.min(close); }
                if let Some(s) = self.sh.wins.lock().unwrap().iter_mut().find(|s| s.id == id) { s.en_slot = s.en_slot.min(close); }
            }
            p7::Ev::FirstSell { mint, holder, bp } => {
                let Some(d) = self.pd7.as_mut() else { return };
                let Some(&id) = d.by_key.get(&(mint, holder)) else { return };
                if let Some(w) = d.wins.get_mut(&id) { w.bp = Some(bp); }
                // its first sell fixes the ceiling (the tries from now on)
                let c = p7::holder_ceiling(bp, &d.core.p);
                if let Some(h) = self.sh.wins.lock().unwrap().iter_mut().find(|s| s.id == id).and_then(|s| s.pd7.as_mut()).and_then(|p| p.hold.as_mut()) { h.1 = c; }
            }
            p7::Ev::Dumped { mint, holder, ok, .. } => {
                // the holder is down to half: the tries built so far decide; the sender stops 30 ms later (as a T2 whale's sell), the
                // tick ends the window then
                let Some(d) = self.pd7.as_mut() else { return };
                let Some(&id) = d.by_key.get(&(mint, holder)) else { return };
                if let Some(w) = d.wins.get_mut(&id) { if w.stop.is_none() { w.stop = Some(if ok { "holder_dumped" } else { "dump_too_small" }); } }
                if let Some(w) = self.wins.get_mut(&id) { if w.stop_at.is_none() { w.stop_at = Some(Instant::now() + Duration::from_millis(WHALE_SELL_MS)); } }
                let stop_ns = arbx::fast::mono_ns() + WHALE_SELL_MS * 1_000_000;
                if let Some(s) = self.sh.wins.lock().unwrap().iter_mut().find(|s| s.id == id) { s.stop_ns = s.stop_ns.min(stop_ns); }
            }
            p7::Ev::Result(r) => self.pd7_result(*r),
        }
    }

    /// what keeps a LIVE predl7 window from arming now (each a global rule of the probe; None: it may arm)
    fn pd7_live_block(&mut self, mint: &Pk, holder: &Pk, bal: f64, launch: Option<&Launch>, reactive_open: &dyn Fn(&Pk) -> bool) -> Option<&'static str> {
        self.pd7_live_block_k(mint, holder, bal, launch, reactive_open, 0)
    }
    /// dip62m: the same rules for a window of kind `kind` (0..2: PD7 and its variants, exactly as before; 3 split / 4 devx: never
    /// without the on-chain holder check, and DEVX's blocklist rule does not count the dev wallet itself)
    pub(super) fn pd7_live_block_k(&mut self, mint: &Pk, holder: &Pk, bal: f64, launch: Option<&Launch>, reactive_open: &dyn Fn(&Pk) -> bool, kind: u8) -> Option<&'static str> {
        let m62 = kind >= arbx::predl7m::SPLIT;
        // dip62m: a SPLIT / DEVX try's holder check IS its condition: never a live window in an unguarded run
        if m62 && self.pd7.as_ref().is_some_and(|d| d.cfg.unguarded) { return Some("m62_unguarded"); }
        // the pause window / manual pause (counted "pause_window" as every arm kind)
        if self.paused47() { return Some("pause_window"); }
        if self.stopped.is_some() || DIP_NO_FIRE.load(Ordering::Relaxed) { return Some("stopped"); }
        if breaker_paused(&self.sh) { return Some("breaker"); }
        // dip62l TOOLMARK: live = no PD7 window (v1 or a variant) on a marked token; log = counted
        if self.tm62_block(mint, "predl7") { return Some("toolmark"); }
        // one window per token: T2 / re-arm / wide keep theirs
        // dip57: an armed BT window never blocks a PD7 arm (it gives the token up when PD7 arms: pd7_arm_live)
        if self.armed.get(mint).is_some_and(|id| !self.bt_w(*id)) { return Some("blocked_armed"); }
        if self.pos.contains_key(mint) || self.free_at.get(mint).is_some_and(|f| Instant::now() < *f) { return Some("blocked_position"); }
        if self.atas.contains_key(mint) { return Some("blocked_ata_open"); }
        if self.quiet.get(mint).is_some_and(|&q| q >= self.sh.cur_slot()) { return Some("blocked_inflight"); }
        if reactive_open(mint) { return Some("reactive_position"); }
        if let Some(w) = psrearm::launch_refusal(launch, self.allow_holder) { return Some(w); }
        // the cap: one predl7 position
        if self.pd7.as_ref().is_some_and(|d| self.pos.values().any(|p| d.is_win(p.w))) { return Some("predl7_cap"); }
        // the wallet blocklist (its arm-time rule in "live": the holder or a listed holder >= the threshold, the launcher)
        // dip62m: a DEVX window is not blocked because the DEV ITSELF is listed (as the holder / as the launcher); anything else listed blocks
        if kind == arbx::predl7m::DEVX { if self.bl.is_some() && self.d43.g.blocklist_arm && self.bl_hit_except(mint, holder).is_some() { return Some("blocklist"); } }
        else if self.bl.is_some() && self.d43.g.blocklist_arm && self.bl_hit(mint, holder, "whale", Some(bal as i64)).is_some() { return Some("blocklist"); }
        // the holder check needs the holder's real token account, holding the position the rule sees (>= 90% of it)
        if (m62 || !self.pd7.as_ref().is_some_and(|d| d.cfg.unguarded)) && self.pd7_acct(mint, holder, bal).is_none() { return Some("predl7_no_account"); }
        None
    }

    /// the holder's real token account for the check: the true-balance book's largest account of the holder on this token, when it
    /// holds at least 90% of the balance the rule tracks (None: no book (--presend-live-tbal off), not seen, or the position is elsewhere)
    pub(super) fn pd7_acct(&self, mint: &Pk, holder: &Pk, bal: f64) -> Option<Pk> {
        let (acct, amt) = self.tbook()?.acct_amount_of(mint, holder)?;
        (amt > 0 && amt as f64 >= 0.9 * bal).then_some(acct)
    }

    /// AN ARM of the rule: its record; in live mode a real window when no global rule blocks it
    fn pd7_arm(&mut self, mint: Pk, holder: Pk, a: p7::ArmInfo, cur: (u64, u64, f64, (u64, u32, i32), u64), launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let Some(d) = self.pd7.as_ref() else { return };
        // dip62k: a variant's arm goes by its own mode and live size (the paper keeps PD7's size); off meanwhile: nothing
        let var = a.var;
        let (mode, k, size, size_live) = if var == 0 { (d.mode, d.cfg.k, d.cfg.size, d.size_live) } else { (d.v.mode_of(var), d.cfg.k, d.cfg.size, d.v.size) };
        if mode == Mode::Off { return; }
        let (kind, name) = (p7::KINDS[var as usize], super::ps62k::NAMES[var as usize]);
        // the window another arm kind holds on this token now (log: the overlap with T2 / re-arm)
        let other = self.armed.get(&mint).map(|id| if self.rearm_w(*id) { "rearm" } else if self.pd7_w(*id) { self.pd7_kind(*id) } else if self.wd_win(*id).is_some() { "wide" } else { "t2" });
        let launch = launch_of(&mint);
        let mut live_w: Option<u64> = None;
        let mut live_skip: Option<&'static str> = None;
        if mode == Mode::Live {
            match self.pd7_live_block(&mint, &holder, a.bal, launch.as_ref(), reactive_open) {
                Some(why) => live_skip = Some(why),
                None => live_w = Some(self.pd7_arm_live(mint, holder, &a, cur, launch.clone().expect("checked: a launch refusal otherwise"))),
            }
        }
        let p = &p7::Params::V1;
        let (ref_p, floor_p) = (a.vsol * a.vsol / p7::K, a.floor * a.floor / p7::K);
        let sol = |x: f64| (x / 1e9 * 1e6).round() / 1e6;
        let mut r = serde_json::json!({"ev": format!("presend_live_{kind}_arm"), "mode": mode.s(), "mint": b58(&mint), "holder": b58(&holder), "slot": a.arm_s, "idx": a.arm_i, "t": cur.4, "age": a.age,
            "holder_bal": a.bal, "holder_pct": (a.bal / pl::SUPPLY * 1e4).round() / 100.0, "curve": sol(a.vsol), "floor": sol(a.floor), "limit_curve": a.lim,
            // prices in SOL per whole token: the reference (the curve now), the floor (after its full dump), the limit = floor + f x (reference - floor)
            "ref_p": ref_p / 1e3, "floor_p": floor_p / 1e3, "limit_p": (floor_p + p.f * (ref_p - floor_p)) / 1e3,
            "exp_drop": (a.drop * 1e4).round() / 1e4, "dump_value": (a.val * 1e3).round() / 1e3, "list": {"n": a.n, "rate": a.rate, "K": p.k, "minrate": p.minrate},
            "buy": {"slot": a.lb.0, "sol": (a.lb.1 / 1e9 * 1e3).round() / 1e3}, "window": {"last_slot": a.close, "wmax": p.wmax, "grace": p.grace, "buy_at_holder": p.r},
            "k": k, "size": size, "launch": psrearm::launch_refusal(launch.as_ref(), self.allow_holder), "armed_other": other});
        if let Some(w) = live_w { r["w"] = w.into(); }
        if let Some(w) = live_skip { r["live_skip"] = w.into(); }
        // dip62f: the live size, only when it is not the start's ("size" stays the paper's)
        if size_live != size { r["size_live"] = size_live.into(); }
        // dip62i: the PD7 rival gate's count at the arm (paper or live; only with the gate on)
        if let Some(j) = self.rv62_arm(&mint, a.arm_s) { r["pd7_rival"] = j; }
        self.rec(r);
        // dip58: a paper arm's (log mode / not armed live) group-risk verdict (a live window's was recorded at its arm)
        if live_w.is_none() { self.g58_arm(&mint, &holder, a.arm_s, None); }
        if let Some(d) = self.pd7.as_mut() {
            // dip62k: a variant's arm into its own counters
            if var == 0 {
                d.st.arms += 1;
                if let Some(w) = live_skip { *d.st.live_skips.entry(w).or_default() += 1; }
            } else {
                let s = &mut d.v.st[var as usize - 1];
                s.arms += 1;
                if let Some(w) = live_skip { *s.live_skips.entry(w).or_default() += 1; }
            }
            if d.notes.len() > 4096 { d.notes.clear(); }
            d.notes.insert((mint, holder), Note { mode, live_w, live_skip, other, k, size, size_live, var });
        }
        self.line(format!("  PRESEND LIVE {name} {} {} holder {} {:.1}% (dump {:.2} SOL, -{:.1}%) age {} | {} | until slot {} | {k} tries/slot, {:.3} SOL{}{}", match live_w { Some(w) => format!("ARM w{w}"), None => "WOULD-ARM".to_string() },
            b58(&mint), &b58(&holder)[..8], a.bal / pl::SUPPLY * 100.0, a.val, a.drop * 100.0, a.age,
            if var == 0 { format!("list {}/{} out fast", a.rate.map_or(0.0, |r| (r * a.n as f64).round()), a.n) } else { "value list".to_string() }, a.close, size as f64 / 1e9, if size_live != size { format!(" (live size {:.3} SOL)", size_live as f64 / 1e9) } else { String::new() },
            match (mode, live_skip) { (Mode::Live, Some(w)) => format!(" | NOT armed live: {w}"), (Mode::Log, _) => " | log: nothing sent".to_string(), _ => String::new() }));
    }

    /// ARM a live predl7 window now (as the re-arm's: at once, no +50 ms): the sender's window with the rule's reference, the probe's window
    fn pd7_arm_live(&mut self, mint: Pk, holder: Pk, a: &p7::ArmInfo, cur: (u64, u64, f64, (u64, u32, i32), u64), launch: Launch) -> u64 {
        // dip57: an armed BT window on the token ends "superseded" (nothing without its flags)
        self.bt_take_over(&mint);
        self.wf1l_take_over(&mint);
        self.wid += 1;
        let id = self.wid;
        let (vsol, vtok, fr, pos, _) = cur;
        let st_ns = arbx::fast::mono_ns();
        let slot_ns = arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000;
        let acct = self.pd7_acct(&mint, &holder, a.bal);
        // dip62i: the PD7 rival gate's copy of the mint's rival payers now (off: an empty copy the sender never judges)
        let rv = self.rv62_snap(&mint);
        // dip58: the group-risk gate's verdict at the arm and the window's sender flag (false with the flag off / log)
        let grp = self.g58_arm(&mint, &holder, a.arm_s, Some(id)).unwrap_or_default();
        let d = self.pd7.as_mut().expect("live arm with the rule on");
        // dip62f: the live size now ("predl7_size"; else the start's)
        // dip62k: a variant window's own live size
        let (k, spend, cap) = (d.cfg.k, if a.var == 0 { d.size_live } else { d.v.size }, d.cap.clone());
        let hold = if d.cfg.unguarded { None } else { acct.map(|x| (x, p7::holder_ceiling(a.bal, &d.core.p))) };
        let en_slot = a.close;
        d.wins.insert(id, LiveW { mint, holder, arm_slot: a.arm_s, en_slot, stop: None, bp: None, acct: hold.map(|h| h.0), var: a.var });
        d.by_key.insert((mint, holder), id);
        d.note_id(id, holder, a.arm_s, spend, a.var);
        if a.var == 0 { d.st.live_windows += 1; } else { d.v.st[a.var as usize - 1].live_windows += 1; }
        self.launches.insert(mint, launch.clone());
        // no T2 / re-arm filter state on this window (no FP-NOBOT cell, no fee arm, no bot depth copy, no fleet / rival snapshot): the
        // global rules stay (send_gate, the per-send blocklist, the caps, the deadline, the run's guard set)
        self.sh.wins.lock().unwrap().push(SWin { id, mint, launch, st_ns, stop_ns: u64::MAX, en_slot, vsol, vtok, fr, pos, pace: pl::Pace::with_front(st_ns, k, slot_ns, None), n: 0, done: false,
            spend, rearm: false, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk: self.bl_send_hit(&mint), bd: None, g43: self.g43_set(&mint), p46: None, rfl: Default::default(), rg: Default::default(),
            pd7: Some(Pd7W { ref_vsol: a.vsol, bal: a.bal, cap, hold, grp, rv, var: a.var, m: None, h: None }), mh1: None, bt: None, wf1: None });
        self.armed.insert(mint, id);
        self.f47_arm(id);
        self.tapes.entry(mint).or_insert_with(|| (VecDeque::new(), 0));
        self.wins.insert(id, Win { id, mint, whale: holder, trig_slot: a.arm_s, en_slot, armed_at: Instant::now(), stop_at: None, sent: 0, resolved: 0, unseen: 0,
            last_deadline: 0, disarmed: None, filled: false, checked: false, quiet: 0, qj: None, qkey: None, q_others: None, dl: None, excl: Vec::new() });
        id
    }

    /// a window of the rule ended: its result record (the paper), the counters
    fn pd7_result(&mut self, r: p7::Res) {
        let fail_fee = self.cfg.fail_fee();
        let Some(d) = self.pd7.as_mut() else { return };
        let note = d.notes.remove(&(r.mint, r.holder));
        d.by_key.remove(&(r.mint, r.holder));
        // dip62k: a variant's window: its own mode, record name and counters (an arm made while its key was off left no note: nothing)
        let var = r.arm.var;
        if var != 0 && note.is_none() { return; }
        let (mode, k, size) = note.as_ref().map_or((d.mode, d.cfg.k, d.cfg.size), |n| (n.mode, n.k, n.size));
        let size_sol = size as f64 / 1e9;
        let mut j = r.engine_json(size_sol, d.core.p.f);
        let tries = k * r.armed_slots();
        if var == 0 {
            *d.st.results.entry(r.result).or_default() += 1;
            d.st.tries += tries; d.st.armed_slots += r.armed_slots();
            if r.xcross.is_some() {
                d.st.xcross += 1;
                if let Some(c) = r.xcells.iter().find(|c| c.row == 10 && (c.size - size_sol).abs() < 1e-9 && c.fill) { d.st.x_n += 1; d.st.x_paper[0] += c.pnl[0]; d.st.x_paper[1] += c.pnl[1]; }
            }
            for (i, row) in [10, 20].iter().enumerate() {
                if let Some(c) = r.cells.iter().find(|c| c.row == *row && (c.size - size_sol).abs() < 1e-9 && c.fill) { d.st.paper_n[i] += 1; d.st.paper[i][0] += c.pnl[0]; d.st.paper[i][1] += c.pnl[1]; }
            }
        } else {
            let s = &mut d.v.st[var as usize - 1];
            *s.results.entry(r.result).or_default() += 1;
            s.tries += tries; s.armed_slots += r.armed_slots();
            if let Some(c) = r.cells.iter().find(|c| c.row == 10 && (c.size - size_sol).abs() < 1e-9 && c.fill) { s.paper_n += 1; s.paper[0] += c.pnl[0]; s.paper[1] += c.pnl[1]; }
        }
        j["ev"] = format!("presend_live_{}_result", p7::KINDS[var as usize]).into();
        j["mode"] = mode.s().into();
        j["holder"] = j["watched"].clone();
        j["k"] = k.into(); j["size"] = size.into();
        if let Some(n) = note.as_ref().filter(|n| n.size_live != n.size) { j["size_live"] = n.size_live.into(); }
        // the tries a window of these slots sends at k per slot, and what they cost when every one lands and fails
        j["tries"] = tries.into(); j["try_fee"] = fail_fee.into(); j["try_cost"] = (tries as f64 * fail_fee as f64 / 1e9).into();
        j["t"] = arbx::feeds::clock::now_ns().into();
        if let Some(n) = &note { if let Some(w) = n.live_w { j["w"] = w.into(); } if let Some(w) = n.live_skip { j["live_skip"] = w.into(); } if let Some(o) = n.other { j["armed_other"] = o.into(); } }
        let c10 = r.cells.iter().find(|c| c.row == 10 && (c.size - size_sol).abs() < 1e-9).cloned();
        let l = format!("  PRESEND LIVE {} RESULT {} holder {} {}: armed {} slot(s), {tries} tries{}", super::ps62k::NAMES[var as usize], b58(&r.mint), &b58(&r.holder)[..8], r.result, r.armed_slots(),
            match (&r.dump, c10) { (Some(dm), Some(c)) if c.fill => format!(" | dump slot {} | paper row 10: fill place {} {:+.4} SOL (x0.8 {:+.4})", dm.sd, c.place, c.pnl[0], c.pnl[1]),
                (Some(dm), Some(c)) => format!(" | dump slot {} | paper row 10: no fill ({})", dm.sd, c.why), _ => String::new() });
        self.rec(j);
        self.line(l);
    }

    /// a T2 / wide trigger arms on `mint`, or a re-arm check runs on it: an armed predl7 window gives the token up ("superseded")
    pub(super) fn pd7_take_over(&mut self, mint: &Pk) {
        if self.pd7.is_none() { return; }
        if let Some(&id) = self.armed.get(mint) { if self.pd7.as_ref().is_some_and(|d| d.wins.contains_key(&id)) { self.disarm(id, "superseded"); } }
    }

    /// tick: the control key, the cap's flag for the sender, the list's save (nothing without the flag)
    pub(super) fn pd7_tick(&mut self, slot_now: u64) {
        if self.pd7.is_none() { return; }
        self.pd7_ctl_check(false);
        // dip62k: the value list file (re-read when it changes; nothing without the flag)
        self.v62_list_check(false);
        // dip62m: the SPLIT / DEVX list files (the same; nothing without their flags)
        self.m62_list_check(false);
        // dip62n: the HM1 worker's answers when the feed stalls (nothing without its flag)
        self.hm1_tick();
        let Some(d) = self.pd7.as_mut() else { return };
        let open = self.pos.values().any(|p| d.ids.contains_key(&p.w));
        if d.cap.load(Ordering::Relaxed) != open { d.cap.store(open, Ordering::Relaxed); }
        if d.mode == Mode::Off { return; }
        if slot_now >= d.saved + SAVE_SLOTS {
            if d.saved > 0 { d.save(slot_now); }
            d.saved = slot_now;
        }
    }

    /// the 60 s status line's part ("" without the flag)
    pub(super) fn pd7_status(&self) -> String {
        let Some(d) = self.pd7.as_ref() else { return String::new() };
        let s = &d.st;
        format!(" | PD7 {}: list {} wallets | arms {} (armed now {}) results {{{}}} | would-send {} tries over {} armed slots ({:.4} SOL at {} lamports) | paper {:.2} SOL row 10: {} fills {:+.4} (x0.8 {:+.4}), row 20: {} fills {:+.4} (x0.8 {:+.4}) | limit met with the holder above half: {} (an unchecked buy there: {} fills {:+.4}, x0.8 {:+.4}) | live windows {} (now {}) fills {} skips {{{}}} ends {{{}}}{}",
            d.mode.s().to_uppercase(), d.core.hist.wallets(), s.arms, d.core.armed_now(), sorted(&s.results), s.tries, s.armed_slots, s.tries as f64 * self.cfg.fail_fee() as f64 / 1e9, self.cfg.fail_fee(),
            d.cfg.size as f64 / 1e9, s.paper_n[0], s.paper[0][0], s.paper[0][1], s.paper_n[1], s.paper[1][0], s.paper[1][1], s.xcross, s.x_n, s.x_paper[0], s.x_paper[1], s.live_windows, d.wins.len(), s.live_fills, sorted(&s.live_skips), sorted(&s.live_ends),
            if s.ctl_errors > 0 { format!(" (control errors {})", s.ctl_errors) } else { String::new() })
    }


    /// run_end's totals; the windows still open get their records, the list its last save (None without the flag)
    pub(super) fn pd7_finish(&mut self) -> Option<serde_json::Value> {
        self.pd7.as_ref()?;
        if self.pd7.as_ref().is_some_and(|d| d.mode != Mode::Off) {
            if let Some(d) = self.pd7.as_mut() { d.core.finish(); }
            self.pd7_flush();
            // dip62m: its windows' and papers' records (nothing without their flags)
            self.m62_flush_end();
            // dip62n: HM1's chains and papers (nothing without its flag)
            self.hm1_flush_end();
        }
        let fail_fee = self.cfg.fail_fee();
        // dip58: the group-risk gate's counters (None with its flag off: dip57's end record)
        let g58 = self.g58_finish();
        let d = self.pd7.as_mut()?;
        let saved = match (d.cfg.state.clone(), d.saver.take()) {
            (Some(_), Some(tx)) => {
                let (atx, arx) = crossbeam_channel::bounded(1);
                let _ = tx.send(SaveMsg::Stop(atx));
                match arx.recv_timeout(Duration::from_secs(5)) { Ok(Ok(n)) => serde_json::json!({"ok": true, "wallets": n}), Ok(Err(e)) => serde_json::json!({"ok": false, "err": e}), Err(_) => serde_json::json!({"ok": false, "err": "saver timed out"}) }
            }
            (Some(p), None) => match p7::Hist::save(&d.core.hist.to_json(d.clock), &p) { Ok(()) => serde_json::json!({"ok": true, "wallets": d.core.hist.wallets()}), Err(e) => serde_json::json!({"ok": false, "err": e}) },
            _ => serde_json::Value::Null,
        };
        let s = &d.st;
        let mut j = serde_json::json!({"cfg": d.cfg.json(), "mode": d.mode.s(), "wallets": d.core.hist.wallets(), "records": d.core.hist.recs(), "listed": d.core.hist.listed_now(&d.core.p),
            "list_last_slot_at_start": d.hist_last, "first_slot": d.first_slot, "trades": d.core.n_trades, "trades_unknown_launch": d.core.n_unknown, "refused": d.core.n_refused,
            "arms": s.arms, "results": map_json(&s.results), "tries": s.tries, "armed_slots": s.armed_slots, "try_fee": fail_fee, "try_cost": s.tries as f64 * fail_fee as f64 / 1e9,
            "paper": {"size": d.cfg.size, "row10": {"fills": s.paper_n[0], "x1.0": s.paper[0][0], "x0.8": s.paper[0][1]}, "row20": {"fills": s.paper_n[1], "x1.0": s.paper[1][0], "x0.8": s.paper[1][1]}},
            "xcross": {"windows": s.xcross, "row10_fills": s.x_n, "x1.0": s.x_paper[0], "x0.8": s.x_paper[1]}, "live": {"windows": s.live_windows, "fills": s.live_fills, "superseded": s.superseded, "skips": map_json(&s.live_skips), "ends": map_json(&s.live_ends)},
            "saves": s.saves, "save_errors": s.save_errs, "saved": saved, "ctl_changes": s.ctl_changes, "ctl_errors": s.ctl_errors});
        if let Some(g) = g58 { j["pd7_grp"] = g; }
        // dip62f: only when the live size is not the start's
        if d.size_live != d.cfg.size { j["size_live"] = d.size_live.into(); }
        Some(j)
    }
}
