// ===================================================================================================================
// --dip: the dip-backrun engine (2026-10-24 PKT; ops/dip/ENGINE_IMIT1.md, ops/overnight/sel/SELECTION.md).
// Trade history and triggers come from an EXECUTED feed (yellowstone-tx, pump program, processed): every pump TradeEvent
// with the tx's index in its block (src/feeds ExecInfo). Each token created after the start is followed in a
// `dip_imit::TokenBook` (the study builder's exact rules and features, parity-tested against the Python). On a dump (a
// >= 1 SOL curve sell, first big sell of its slot) the frozen IMIT1 selector scores it; inside the watch envelope with a
// score >= the tier's threshold it is a PICK.
//   * shadow (no --live): every pick is logged with the route it would take; nothing is sent
//   * --live: a guarded buy (min tokens out = the post-dump curve's quote / --dip-guard, default 1.02; on-chain slot
//     deadline with --buy-max-slot-delta) through the FAST path, then a take-profit / stop-loss / time-limit exit
//     driven by the executed feed's prices; sold with the engine's sell loop (cached blockhash first send)
// Records: --dip-log JSONL (dump / pick / fire / buy_land / exit / sell_land / close / run), one line per event.
// Caps: --max-buys (landed buys per run), --max-inflight (open positions), --max-sol (per buy), --max-loss-sol (kill
// switch on the balance), --minutes. One position per token; a new pick on a token needs --dip-spacing-slots (5).
// ===================================================================================================================
use super::*;
use arbx::dip_imit::{self as di, Imit, LaunchInfo, TokenBook, T};
// PRE-SEND LIVE (--presend-live; ops/strategies/presend/LIVE.md): the capped live probe of pre-sent buys (off without the flag)
#[path = "pslive.rs"]
mod pslive;
/// dip49c: `--devage-selftest FILE`: the production dev-age lookup path standalone (no wallet, feed or send)
/// dip70: paper_replay's engine mode (see ps70_paper::replay_main)
/// dip84: the guard flags (named here so check_flags knows them; ps84_guardcfg parses them)
#[allow(dead_code)]
pub const GUARD_FLAGS84: [&str; 2] = ["--guard-program", "--guard-expect"];
pub fn paper_replay(argv: &[String]) -> Result<()> { pslive::ps70_paper::replay_main(argv) }
/// dip101 --sl1-replay (ps100_replay.rs): the SELLER arm in this binary over a recorded hour, no sender thread, no wallet, no RPC
pub fn sl1_replay(argv: &[String]) -> Result<()> { pslive::ps100_sl1::replay::replay_main(argv) }
pub fn devage_selftest(file: &str, url: Option<String>, rps: u32, fallback: bool) -> Result<()> { pslive::psrival49::selftest(file, url, rps, fallback) }
// SHRED FIRE (--dip-shred-fire; dip14; ops/dip/speed/fixes/FIXES.md): fire on the first shred sighting of a dump (off without the flag)
#[path = "shredfire.rs"]
mod shredfire;
// dip24 REGULAR MODE (--dip-regular live|paper|off; owner 10-29 02:05 PKT): the paper tracker of regular picks (off without --dip-regular paper)
#[path = "regpaper.rs"]
mod regpaper;
use regpaper::{Paper, Regular};
// dip62r: the regular arm's hot keys ("regular" paper | live | off, "regular_size", its budgets) in a run started with --dip-regular paper
#[path = "regctl.rs"]
mod regctl;
pub use regctl::rz_hook as reg_rz_hook;
// dip62s: the LR1 arm (launch reaction: a reactive buy in a token's create slot): hot keys, budgets, files, the trigger's checks / send /
// records (lr1ctl.rs; the pure parts: src/lr1.rs). Nothing of it runs while no LR1 key is in the ledger control file
#[path = "lr1ctl.rs"]
mod lr1ctl;
// dip76: the paired probe test (lr1_pair "v1" / "aa": a twin of every LR1 probe, v1 or v0, same trigger, lanes and moment)
#[path = "lr1pair.rs"]
mod lr1pair;
pub use lr1ctl::rz_hook as lr1_rz_hook;
// dip77 LWR3 (launchwatch reactive arm R3; owner 11 Dec 2026): the hot keys, budgets, the book's picks -> LR1's live buy path, records
// (lwr3ctl.rs; the pure parts: src/lwr3.rs). Nothing of it runs while no "lwr3*" key is in the ledger control file
#[path = "lwr3ctl.rs"]
mod lwr3ctl;
pub use lwr3ctl::rz_hook as lwr3_rz_hook;
// dip118: a CREW position's realized result (ps126_crewlive.rs; false and one load while no CREW position was ever sold)
pub use pslive::ps126_crewlive::rz_hook as crew_rz_hook;
// dip80 THE REACTIVE LWR3 TWIN LANDING TEST (owner OK 16 Dec 2026): its hot keys / pure rules (rtwinctl.rs) and its engine side (rtwin.rs: the
// test's own wallet, two real twins per accepted LWR3 pick, their landings and sells). Nothing of it runs while no "rtwin*" key is in the
// ledger control file
#[path = "rtwinctl.rs"]
mod rtwinctl;
#[path = "rtwin.rs"]
mod rtwin;
/// dip80 (--nonce-wallet FILE, the nonce tools for the twin test's wallet): the solana-keygen JSON keypair of a file only its owner can read
pub fn rtwin_keypair_file(path: &str) -> Result<SigningKey> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(path)?.permissions().mode();
    rtwin::parse_keypair(&std::fs::read(path)?, Some(mode)).map_err(|e| anyhow::anyhow!(e))
}
// dip63: the send profile keys ("send_profiles", "send_<arm>", "send_<arm>_ab") and the snapshot the senders will read (part 1: none does)
#[path = "sendctl.rs"]
pub mod sendctl;
use std::collections::{HashMap, HashSet};
use std::io::Write as _;

/// the JSONL recorder (one line per event; flushed per line so a crash keeps everything up to it)
struct DipLog(Option<std::sync::Mutex<std::io::BufWriter<std::fs::File>>>);
impl DipLog {
    fn open(p: Option<String>) -> Result<DipLog> {
        Ok(DipLog(match p { Some(p) => Some(std::sync::Mutex::new(std::io::BufWriter::new(std::fs::OpenOptions::new().create(true).append(true).open(&p).with_context(|| format!("--dip-log {p}"))?))), None => None }))
    }
    fn w(&self, v: serde_json::Value) {
        if let Some(f) = &self.0 { let mut g = f.lock().unwrap(); let _ = writeln!(g, "{v}"); let _ = g.flush(); }
    }
    /// PRE-SEND SHADOW: several records with one lock and one flush (the shadow writes a call's records together)
    fn w_all(&self, vs: impl IntoIterator<Item = serde_json::Value>) {
        if let Some(f) = &self.0 {
            let mut g = f.lock().unwrap();
            let mut any = false;
            for v in vs { let _ = writeln!(g, "{v}"); any = true; }
            if any { let _ = g.flush(); }
        }
    }
}

/// one followed token
/// `keys` (B2 --dip-defer, dip14): the buy's mint-dependent keys derived at the create (None: derived at the buy, as dip13)
struct Tok { book: TokenBook, launch: Option<Launch>, t_created: Instant, last_pick_slot: Option<u64>, dev: bool, keys: Option<arbx::fast::VarKeys> }

/// a fired buy and its position
struct LivePos {
    mint: Pk, launch: Launch, dump_sig: String, dump_slot: u64, dump_idx: u64, t_dump_rx: u64, dump_vsol: u64, dump_vtok: u64,
    score: f64, t_fire_ns: u64, buy_sig: String, buy_sig_b: [u8; 64], route: String, leader: String, client: String, tips: u64,
    spend: u64, min_out: u64, send_slot: u64,
    land: Option<(u64, u64, u64)>, tokens: u64, sol_in: u64, buy_ok: Option<bool>,
    exit: Option<(&'static str, u64, f64, u64)>, sell_land: Option<(u64, u64, u64, u64)>,
    pos: Option<Pos>, fired_at: Instant,
    /// NONCE (--nonce-fanout): the buy's sent variants (empty: today's one tx). Until one is seen landed `buy_sig` /
    /// `buy_sig_b` are the first-written one and `tips` the largest; then the landed one's (`adopt`)
    vars: Vec<Var>,
    /// dip62r: a live regular buy sent under the "regular" hot key (its records carry "kind": "reg"; its fill / fee / realized go to its budgets)
    reg: bool,
    /// dip62s: an LR1 buy (live, or a probe that can never fill): its records carry "kind": "lr1" / "lr1probe"; its own exit and CU price
    lr1: Option<Lr1Pos>,
}

/// dip62s: what an LR1 fire carries: a probe (min_out u64::MAX: it can never fill) or live, its trigger's decision id, its exit (the sell
/// lands this many slots after the landing), its CU price (None: --cu-price-micro), its landing record written
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lr1Pos { probe: bool, id: u64, hold: u64, cu: Option<u64>, logged: bool,
    /// a probe's landing as the executed feed saw it: (slot, block index, its fee)
    land: Option<(u64, Option<u64>, Option<u64>)>,
    /// dip71: a MID family trigger's (its buy lamports, its slot's buys so far incl. itself, their lamports, its age in slots); None: create
    mid: Option<(u64, u32, u64, u64)> }

/// NONCE: one sent durable-nonce variant of a buy: its signature, the one tip it pays (0: tipless), its send paths
#[derive(Clone)]
struct Var { sig: String, sig_b: [u8; 64], tip: u64, tip_acct: Option<Pk>, paths: Vec<String> }

fn var_json(v: &Var) -> serde_json::Value { serde_json::json!({"sig": v.sig, "tip": v.tip, "tip_acct": v.tip_acct.map(|a| b58(&a)), "paths": v.paths}) }

impl LivePos {
    /// dip62s: the records' "kind" (None: a plain regular buy, dip62r's records unchanged)
    /// dip77: an LWR3 buy (an Lr1Pos with an LWR3 id) "lwr3" / "lwr3probe"
    /// dip118: a CREW buy (an Lr1Pos with a CREW id, asked first) "crew"
    fn kind(&self) -> Option<&'static str> { if self.reg { Some("reg") } else { self.lr1.map(|l| if pslive::ps126_crewlive::is_crew(l.id) { "crew" } else { match (lwr3ctl::is_lw(l.id), l.probe) { (true, true) => "lwr3probe", (true, false) => "lwr3", (false, true) => "lr1probe", (false, false) => "lr1" } }) } }
    /// our buy's signature: the one tx, or (NONCE) any of its variants
    fn ours(&self, sig: &[u8; 64]) -> bool { self.buy_sig_b == *sig || self.vars.iter().any(|v| v.sig_b == *sig) }
    /// NONCE: the variant `sig` (seen on chain) becomes THE buy: its signature (the realized PnL reads that tx) and its one
    /// tip (the only one paid). Some(its record) for the logs; None when it is not one of our variants (nothing changes)
    fn adopt(&mut self, sig: &[u8; 64]) -> Option<serde_json::Value> {
        let v = self.vars.iter().find(|v| v.sig_b == *sig)?.clone();
        self.buy_sig = v.sig.clone();
        self.buy_sig_b = v.sig_b;
        self.tips = v.tip;
        Some(var_json(&v))
    }
}

/// a JSON record with the NONCE variant field added when there is one (records of today's one-tx buys are unchanged)
fn with_var(mut j: serde_json::Value, var: Option<serde_json::Value>) -> serde_json::Value {
    if let Some(v) = var { j["variant"] = v; }
    j
}

enum Msg { Land(Pk, Landed), Sold(Pk, SellOut), Ps(pslive::PsMsg),
    /// dip76: a paired twin's land poll (its LR1 id)
    TwinLand(u64, Landed),
    /// dip80: the reactive twin test's land polls / sells / wallet load / balance reads (routed by the event loop to rtwin, never on_msg)
    Rt(rtwin::RtMsg),
    /// dip118: CREW's pick or its sale's word (routed by the event loop to ps126_crewlive, never on_msg). None exists unless the engine was started with
    /// --presend-live-crew on and "crew_mode" is live
    Crew(Box<pslive::ps126_crewlive::CrewMsg>),
    /// dip122: CV's live thread asks for a coin (the same-coin lock; routed by the event loop to ps129_cvlive, never on_msg). None exists unless the engine was started with
    /// --presend-live-cv on and "cv_mode" is live
    Cv(Box<pslive::ps129_cvlive::CvAsk>) }

const TXC: f64 = 0.0008;    // the replay's per-tx cost (value math for TP / SL, as the study)
/// dip15: the run ends this long after the pre-send stop even if its bookkeeping never goes idle (AMS run 17, 10-25: 9 attempts
/// never resolved and the engine never exited); no pre-send position may be open
const PS_END_GRACE: Duration = Duration::from_secs(20);

/// dip24: why the run stopped taking new buys first (kill switch, profit lock, minutes, max buys, signal, ...), for run_end
static DIP_STOP_WHY: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
/// dip24 PROFIT LOCK state for the status line (run PnL terms, lamports)
static PL_ON: AtomicBool = AtomicBool::new(false);
static PL_PEAK: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
static PL_FLOOR: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
static PL_PNL: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
/// dip62m (ps62n.rs: the hot keys "max_loss_sol" / "profit_lock_min_sol" / "profit_lock_frac"): the kill switch's cap (lamports; 0 =
/// not a live run) and the profit lock's M (lamports) and F (f64 bits) as the balance task reads them at every poll. Set at the
/// start from the flags; only the control reader writes them afterwards (no key = the start values for the whole run)
static KS_CAP: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
static PL_M: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
static PL_F: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// dip24 PROFIT LOCK (pure; unit-tested): for the peak run PnL `peak` (lamports), the minimum give-back `m`, the fraction `f` and the kill
/// switch's cap: give-back G = max(m, f x peak profit); floor = max(-cap, peak - G). -> (floor, `pnl` below it)
pub fn lock_floor(peak: i64, m: i64, f: f64, cap: i64, pnl: i64) -> (i64, bool) {
    let g = m.max((f * peak.max(0) as f64).round() as i64);
    let floor = (peak - g).max(-cap);
    (floor, pnl < floor)
}

/// dip24: the run's end time (--minutes; 0 = none: the run ends on a signal, the kill switch or the profit lock)
pub fn run_deadline(minutes: u64) -> Option<Instant> { (minutes > 0).then(|| Instant::now() + Duration::from_secs(minutes.saturating_mul(60))) }

/// dip24: the profit lock's status-line part ("" when off)
fn lock_line() -> String {
    if !PL_ON.load(Ordering::Relaxed) { return String::new(); }
    let (p, f) = (PL_PEAK.load(Ordering::Relaxed), PL_FLOOR.load(Ordering::Relaxed));
    format!(" | lock: peak {:+.4}, floor {:+.4} ({:.4} give-back), run PnL {:+.4}", p as f64 / 1e9, f as f64 / 1e9, (p - f) as f64 / 1e9, PL_PNL.load(Ordering::Relaxed) as f64 / 1e9)
}

pub async fn run_dip(probe: &Probe, key: &SigningKey, user: Pk, rpc: &Arc<rpc::Rpc>, path: &Arc<send::Path>, live: bool, stop: &Arc<AtomicBool>) -> Result<()> {
    // dip84 GUARD CONFIG: --guard-program / --guard-expect (both absent = dip83: nothing read, nothing printed). Parsed FIRST (every
    // guard user's default comes from it), checked ON CHAIN before anything else of the run (fail closed; read-only RPC)
    if pslive::ps84_guardcfg::init_from_args()?.is_some() {
        pslive::ps84_guardcfg::start_check(rpc, user).await?;
        eprintln!("GUARD PROGRAM (dip84): {} is the default of every guard user{}", b58(&pslive::ps84_guardcfg::program()),
            if pslive::ps84_guardcfg::is_compiled(&user) { format!("; our wallet {} is compiled in", b58(&user)) } else { String::new() });
    }
    let model_p = arg("--dip-model").unwrap_or_else(|| "/root/dip/IMIT1.json".into());
    let model = Imit::load(&model_p).map_err(|e| anyhow::anyhow!("--dip-model: {e}"))?;
    let cohort_p = arg("--dip-cohort").unwrap_or_else(|| "/root/dip/cohort_train.json".into());
    let cohort: HashSet<String> = serde_json::from_str::<Vec<String>>(&std::fs::read_to_string(&cohort_p).with_context(|| format!("--dip-cohort {cohort_p}"))?)?.into_iter().collect();
    let targets: HashSet<String> = di::TARGETS.iter().map(|s| s.to_string()).collect();
    // M2 (--dip-m2 BUNDLE, 10-25 PKT; ops/strategies/dipdetect/PORT.md): the new dip detector (25-feature GBDT, "Stage A").
    //   --dip-m2-mode shadow (default): trading stays IMIT1; every in-envelope dump ALSO gets its M2 score, computed after the
    //     IMIT1 decision and any send, in its "dump" record (m2, m2_pick, m2_feats, m2_us)
    //   --dip-m2-mode gate: M2 score >= --dip-m2-min replaces the IMIT1 gate for tokens off the dev list (envelope, near
    //     leaders, spacing, launch checks, guard, sizes unchanged; dev-list tokens keep their IMIT1 tier); IMIT1 is still logged
    //   --dip-m2-min X: the threshold (default: the bundle's Stage A threshold)
    //   --dip-m2-extra on|off (default on; off with --dip-probe): M2 also scores the big sells the IMIT1 rules skip only because
    //     an earlier big sell of the same slot was the dump event (in the study's Stage A: ~20% of its picks); IMIT1 never picks them
    // Without --dip-m2 none of this runs (the other M2 flags alone are refused). (--dip-model is IMIT1's file, as before.)
    let m2: Option<arbx::dip_model::Bundle> = match arg("--dip-m2") {
        Some(p) => Some(arbx::dip_model::Bundle::load(&p).map_err(|e| anyhow::anyhow!("--dip-m2: {e}"))?),
        None => None,
    };
    let m2_gate = match arg("--dip-m2-mode").as_deref() { None | Some("shadow") => false, Some("gate") => true, Some(x) => bail!("--dip-m2-mode {x}: shadow | gate") };
    if m2.is_none() && (has("--dip-m2-mode") || has("--dip-m2-min") || has("--dip-m2-extra")) { bail!("--dip-m2-mode / --dip-m2-min / --dip-m2-extra need --dip-m2 BUNDLE"); }
    let m2_min = match (&m2, arg("--dip-m2-min")) {
        (Some(_), Some(s)) => s.parse::<f64>().map_err(|_| anyhow::anyhow!("--dip-m2-min {s}: not a number"))?,
        (Some(b), None) => b.thr_default,
        (None, _) => 0.0,
    };
    // PRE-SEND SHADOW (--presend-shadow; owner GO 10-25 ~02:00 PKT; ops/strategies/presend/SHADOW.md): the study's pre-sent
    // conditional buy, trigger T2 "whale buy" (src/presend.rs), LOG ONLY: it never sends and never changes a decision. Every
    // executed tx goes in AFTER the IMIT1 decision, any send and the exits of that tx; records presend_arm / _fill / _exit /
    // _disarm / _skip in --dip-log, counts in the 60 s status line. Parameters (defaults = the study's chosen config "T2|c"):
    // --presend-whale-pct 5, --presend-window-slots 10, --presend-drop 0.12, --presend-ref-ms 50, --presend-live-ms 50,
    // --presend-size-sol 0.55, --presend-exit-slots 2, --presend-tp 0.10 (0 = none), --presend-sl 0.20 (0 = none). A parameter
    // without --presend-shadow is refused; without --presend-shadow nothing of this runs.
    let presend_params = ["--presend-whale-pct", "--presend-window-slots", "--presend-drop", "--presend-ref-ms", "--presend-live-ms", "--presend-size-sol",
                          "--presend-exit-slots", "--presend-tp", "--presend-sl"];
    let mut presend: Option<arbx::presend::Shadow> = if has("--presend-shadow") {
        let d = arbx::presend::Params::default();
        let p = arbx::presend::Params { whale_pct: arg_f64("--presend-whale-pct", d.whale_pct), window_slots: arg_u64("--presend-window-slots", d.window_slots),
            drop: arg_f64("--presend-drop", d.drop), ref_ms: arg_f64("--presend-ref-ms", d.ref_ms), live_ms: arg_f64("--presend-live-ms", d.live_ms),
            size_sol: arg_f64("--presend-size-sol", d.size_sol), exit_slots: arg_u64("--presend-exit-slots", d.exit_slots), tp: arg_f64("--presend-tp", d.tp),
            sl: arg_f64("--presend-sl", d.sl), ..d };
        p.check().map_err(|e| anyhow::anyhow!("--presend-shadow: {e}"))?;
        let mut sh = arbx::presend::Shadow::new(p);
        // dip34 (--presend-move-log; log only, off = dip33's records): presend_disarm gets "move" (the in-window price path)
        sh.move_log = has("--presend-move-log");
        Some(sh)
    } else {
        if let Some(f) = presend_params.iter().find(|f| has(f)) { bail!("{f} needs --presend-shadow"); }
        if has("--presend-move-log") { bail!("--presend-move-log needs --presend-shadow"); }
        None
    };
    // dip30 WIDE SHADOW (--presend-wide-pct P; owner 10-30 ~20:40 PKT: "prepare a proper realistic logging for this in the next run
    // we will test this too"): a second, LOG-ONLY pre-send shadow with the main one's parameters but whale_pct P (< the main's), fed
    // the same executed txs. It scores the WIDER selection (a first >= 3% crossing holding P..main% at that buy) with the main
    // shadow's own fill / exit / cost model (the model calibrated against the live fills); only its windows below the main threshold
    // are kept, their records renamed presend_wide_* (the main shadow's records and the reports on them are unchanged)
    let mut presend_wide: Option<WideShadow> = if has("--presend-wide-pct") {
        let Some(main) = presend.as_ref() else { bail!("--presend-wide-pct needs --presend-shadow") };
        let pct = arg_f64("--presend-wide-pct", 0.0);
        if !(pct >= 1.0 && pct < main.p.whale_pct) { bail!("--presend-wide-pct must be in [1, --presend-whale-pct {})", main.p.whale_pct); }
        Some(WideShadow::new(arbx::presend::Shadow::new(arbx::presend::Params { whale_pct: pct, ..main.p.clone() }), main.p.whale_pct))
    } else { None };
    let mut ps_marks: Vec<[u64; 5]> = Vec::new();
    let mut ps_time = PresendTime::default();
    let tier = arg("--dip-tier").unwrap_or_else(|| "strict".into());
    let thr_key = match tier.as_str() { "strict" => "top2", "wider" => "top4", "top8" => "top8", t => bail!("--dip-tier {t}: strict | wider | top8") };
    let thr = *model.thresholds.get(thr_key).ok_or_else(|| anyhow::anyhow!("{model_p}: no threshold {thr_key}"))?;
    let tp = arg_f64("--dip-tp", 0.05); let sl = arg_f64("--dip-sl", 0.10); let hold = arg_u64("--dip-hold-slots", 6);
    // --dip-tp >= 9 (+900%) = no take-profit: stop-loss or the time limit (owner 10-24 for run 5: "1.3")
    let tp_s = if tp >= 9.0 { "TP off".to_string() } else { format!("TP +{:.0}%", tp * 100.0) };
    // --dip-dev-list FILE (owner 10-24: "0.75 for this dev tier"): tokens whose create was SIGNED by, or names as creator, a
    // listed wallet (serial launchers the imitated bots over-weight; ops/overnight/sel/haqq_dev.py) are picked from
    // --dip-dev-tier (default wider) and bought with --dip-dev-spend-lamports (default --spend-lamports)
    let devs: HashSet<String> = match arg("--dip-dev-list") {
        Some(p) => std::fs::read_to_string(&p).with_context(|| format!("--dip-dev-list {p}"))?.lines()
            .map(|l| l.split('#').next().unwrap_or("").trim().to_string()).filter(|l| !l.is_empty()).collect(),
        None => HashSet::new(),
    };
    for d in &devs { if bs58::decode(d).into_vec().map(|v| v.len()) != Ok(32) { bail!("--dip-dev-list: {d} is not a wallet address"); } }
    let dev_tier = arg("--dip-dev-tier").unwrap_or_else(|| "wider".into());
    let dev_key = match dev_tier.as_str() { "strict" => "top2", "wider" => "top4", "top8" => "top8", t => bail!("--dip-dev-tier {t}: strict | wider | top8") };
    let thr_dev = *model.thresholds.get(dev_key).ok_or_else(|| anyhow::anyhow!("{model_p}: no threshold {dev_key}"))?;
    let guard = arg_f64("--dip-guard", 1.02).max(1.0);
    let max_age_s = arg_f64("--dip-max-age-s", 1800.0);
    let spacing = arg_u64("--dip-spacing-slots", 5);
    let allow_holder = has("--dip-allow-holder");
    // --dip-probe N (10-24, owner: "improve our landing by fee or path"): LANDING PROBES instead of trades. On every in-envelope
    // dump (any score) of a tradable token, at most one per --dip-probe-gap-ms, fire a buy that CANNOT fill (min tokens out =
    // u64::MAX -> pump 6042 on chain: no token bought, tips revert, cost = base + priority fee) through the normal route for the
    // leader; its block position after the dump is the landing delay of that route (ops/dip/speed/probe_speed.py). No trades.
    let probe_n = arg_u64("--dip-probe", 0);
    let probe_gap = Duration::from_millis(arg_u64("--dip-probe-gap-ms", 1500));
    let (mut probes_fired, mut last_probe, mut probe_done_at): (u64, Option<Instant>, Option<Instant>) = (0, None, None);
    let mut probe_sigs: HashMap<[u8; 64], (String, u64)> = HashMap::new();
    // --dip-probe-paths a,b,c: one FORCED send path per probe, rotated (every path measured under the same conditions);
    // --dip-near-leaders FILE: probes AND picks only when the dump slot's leader is in the list (one pubkey per line)
    let probe_paths: Vec<String> = arg("--dip-probe-paths").map(|s| s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()).unwrap_or_default();
    let near: Option<HashSet<String>> = match arg("--dip-near-leaders") {
        Some(p) => Some(std::fs::read_to_string(&p).with_context(|| format!("--dip-near-leaders {p}"))?.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()),
        None => None,
    };
    // ---- dip14 (owner OK 10-25 ~08:45 PKT "yes do the fixes"; ops/dip/speed/fixes/FIXES.md); each one is off without its flag
    //   B1 SHRED FIRE: --dip-shred-fire shadow|live (+ --dip-shred-index exact|window, --dip-shred-window N, --dip-shred-margin N)
    let shred_cfg = shredfire::Cfg::from_args(live, probe_n > 0)?;
    //   C1: --dip-skip-clients LIST = no buy (executed or shred path) when the dump slot's leader client (clientId or class) is listed
    //   probes: --dip-probe-clients LIST (probe only on these leaders' slots), --dip-probe-tipless on|off (D3: every probe also sends a
    //   TIPLESS twin through its one path: do tipped copies that would revert get dropped?)
    let shredfire::ClientFlags { skip_clients, probe_clients, probe_tipless } = shredfire::client_flags(&std::env::args().collect::<Vec<_>>(), probe_n, !probe_paths.is_empty())?;
    if (skip_clients.is_some() || probe_clients.is_some()) && lat::BOOK.read().unwrap().is_none() { bail!("--dip-skip-clients / --dip-probe-clients need the leader book (--route-by-client)"); }
    //   B2: --dip-defer = the dump / pick / pick_skip records of a buy written after its sends; its route computed once
    let defer = has("--dip-defer");
    //   D1: --dip-clock2 = timing records with the block-position clocks (PoH position in the block, the real block size, the entries
    //   feed's arrival, every feed's own arrival of both txs) and both block indexes
    let clock2 = has("--dip-clock2");
    //   B3: --dip-feed-lag = a feed_lag record every 60 s (executed vs shred feeds on every pump tx, the providers' own lag, the queue)
    let feed_lag = has("--dip-feed-lag");
    // ---- dip16 (owner OK 10-25 ~19:50 PKT; speed16.rs, ops/dip/speed/clients/CLIENTS.md); each one is off without its flag
    //   B4: --dip-probe-nonce on|ab = landing probes on a durable nonce of the --nonce-fanout pool (ab: both arms on every path)
    //   C5: --dip-probe-lock-only on = landing probes that SUCCEED and only write-lock the token's curve accounts (they pay their tips)
    let argv: Vec<String> = std::env::args().collect();
    let probe_nonce = speed16::ProbeNonce::parse(&argv)?;
    let lock_only = speed16::lock_only_flag(&argv)?;
    if probe_n == 0 && (has("--dip-probe-nonce") || has("--dip-probe-lock-only") || has("--dip-probe-lock-cu")) { bail!("--dip-probe-nonce / --dip-probe-lock-only / --dip-probe-lock-cu need --dip-probe N"); }
    if has("--dip-probe-lock-cu") && !lock_only { bail!("--dip-probe-lock-cu needs --dip-probe-lock-only on"); }
    if probe_nonce != speed16::ProbeNonce::Off && lock_only { bail!("--dip-probe-nonce with --dip-probe-lock-only: one probe experiment at a time"); }
    // a lock-only probe SUCCEEDS, so it pays every tip it carries: one forced path per probe (a whole route's 3-4 tips would be ~0.003 SOL)
    if lock_only && probe_paths.is_empty() { bail!("--dip-probe-lock-only on needs --dip-probe-paths (one path per probe: a landed lock-only probe pays its tips)"); }
    if probe_nonce != speed16::ProbeNonce::Off && probe_tipless { bail!("--dip-probe-nonce with --dip-probe-tipless on: one probe experiment at a time (a twin would race its probe's nonce)"); }
    if probe_nonce != speed16::ProbeNonce::Off && live && noncefan::get().is_none() { bail!("--dip-probe-nonce {probe_nonce:?} needs the durable-nonce pool: --nonce-fanout --nonce-accounts FILE"); }
    let lock_cu = speed16::lock_cu();
    //   C4: --window-clock = the dump's leader-window clock in the fire / probe / timing (and shadow pick) records; the feeds' slot
    //   first-arrival table starts now, before the feeds
    speed16::window_setup();
    let wclock = speed16::window_on();
    // exact timing (10-24, owner: "focus on getting landings in nearby area"): the first sighting of every tx on ANY feed
    // (sig8 -> t_rx, feed; kept 30 s), and ~2 s after a fire / probe the PoH positions (the leader's clock) of the dump and of
    // our tx -> one "timing" record each (feed lag, our reaction, fire -> seen back, landing delay on the leader's clock)
    let feed_names: Vec<String> = probe.feeds.iter().filter(|f| f.enabled).map(|f| f.name.clone()).collect();
    let mut first_seen: rustc_hash::FxHashMap<u64, (u64, u16)> = Default::default();
    let mut first_order: std::collections::VecDeque<(u64, u64)> = Default::default();
    let mut pend: Vec<Pend> = Vec::new();
    let mut last_pend_check = Instant::now();
    let log = Arc::new(DipLog::open(arg("--dip-log"))?);
    if !probe.feeds.iter().any(|f| f.kind == config::FeedKind::YellowstoneTx) { bail!("--dip needs an executed feed (kind = \"yellowstone-tx\") in --config"); }
    let spend = arg_u64("--spend-lamports", 2_000_000);
    let dev_spend = arg_u64("--dip-dev-spend-lamports", spend);
    // dip24 (owner 10-29 02:10 PKT "remove any hard limits on fills, run time etc. - we can afford week-long runs"): --minutes 0 = no time
    // limit (the run ends on a signal, the kill switch or the profit lock); --max-buys 0 = unlimited regular buys (was refused with --live).
    // The kill switch (--max-loss-sol, required with --live) is unchanged
    let minutes = arg_u64("--minutes", 30);
    let max_buys = arg_u64("--max-buys", 0);
    let max_inflight = arg_u64("--max-inflight", 2) as usize;
    let (cap_lamports, loss_cap) = if live {
        let max_sol = arg_f64("--max-sol", -1.0);
        if max_sol <= 0.0 { bail!("--dip --live requires --max-sol <cap> (per-buy cap)"); }
        let max_loss = arg_f64("--max-loss-sol", -1.0);
        if max_loss <= 0.0 { bail!("--dip --live requires --max-loss-sol <cap> (balance kill switch)"); }
        ((max_sol * 1e9) as u64, (max_loss * 1e9) as u64)
    } else { (u64::MAX, u64::MAX) };
    // dip24 PROFIT LOCK (owner 10-29 02:20 PKT; off unless --profit-lock-min-sol M is given): a trailing stop that scales with profit, on the
    // kill switch's own balance source (balance + open positions at cost): give-back G = max(M, F x peak profit) (F = --profit-lock-frac,
    // default 0.30); stop floor = max(the kill switch's -LOSS, peak - G); below it the run stops exactly as on the kill switch
    let profit_lock: Option<(i64, f64)> = match has("--profit-lock-min-sol") {
        true => {
            let m = arg_f64("--profit-lock-min-sol", -1.0);
            let f = arg_f64("--profit-lock-frac", 0.30);
            if !(m > 0.0 && m <= 1_000.0) { bail!("--profit-lock-min-sol must be > 0 SOL"); }
            if !(f > 0.0 && f <= 1.0) { bail!("--profit-lock-frac must be in (0, 1]"); }
            if !live { bail!("--profit-lock-min-sol needs --live (it watches the wallet's balance)"); }
            Some(((m * 1e9) as i64, f))
        }
        false => { if has("--profit-lock-frac") { bail!("--profit-lock-frac needs --profit-lock-min-sol M"); } None }
    };
    // dip24 REGULAR MODE (owner 10-29 02:05 PKT): live (default: as today) | paper (decided as live, never sent: regpaper.rs) | off
    let regular = Regular::parse(arg("--dip-regular").as_deref())?;
    let paper_ms = arg_u64("--dip-regular-paper-ms", 60);
    if has("--dip-regular-paper-ms") && regular != Regular::Paper { bail!("--dip-regular-paper-ms needs --dip-regular paper"); }
    if !(1..=2_000).contains(&paper_ms) { bail!("--dip-regular-paper-ms must be 1..2000"); }
    if live && spend > cap_lamports { bail!("REFUSED: --spend-lamports {spend} exceeds --max-sol"); }
    // PRE-SEND LIVE (--presend-live): its flags checked now (refused before any feed starts); started below
    let ps_live_cfg = pslive::Cfg::from_args(&presend.as_ref().map(|s| s.p.clone()).unwrap_or_default(), live, cap_lamports)?;
    if live && dev_spend > cap_lamports { bail!("REFUSED: --dip-dev-spend-lamports {dev_spend} exceeds --max-sol"); }
    let fast = fastfire::get();
    if live && fast.is_none() { bail!("--dip --live fires through the FAST path: add --fast-send"); }
    // every buy template (tip shape x size) built now, not at a fire
    if let Some(f) = fast {
        let sp: Vec<u64> = if dev_spend != spend && !devs.is_empty() { vec![spend, dev_spend] } else { vec![spend] };
        let t0 = Instant::now();
        let n = f.warm_templates(&sp);
        eprintln!("DIP FAST templates ready: {n} (sizes {:?} lamports) in {:.1} ms", sp, t0.elapsed().as_secs_f64() * 1e3);
    }
    // NONCE (--nonce-fanout; set up and self-tested in run()): the variant templates too
    let npool = if live { noncefan::get() } else { None };
    if let (Some(f), Some(np)) = (fast, npool) {
        let sp: Vec<u64> = if dev_spend != spend && !devs.is_empty() { vec![spend, dev_spend] } else { vec![spend] };
        let t0 = Instant::now();
        let n = f.warm_nonce_templates(&sp);
        eprintln!("DIP NONCE variant templates ready: {n} (sizes {:?} lamports) in {:.1} ms | {}", sp, t0.elapsed().as_secs_f64() * 1e3, np.line());
    }
    let me = b58(&user);
    eprintln!("\nDIP {} | model {} tier {tier} (score >= {thr:.4}) | exit {tp_s} / SL -{:.0}% / {hold} slots | guard x{guard} | spend {:.3} SOL | max buys {max_buys} | max open {max_inflight} | loss cap {} | {minutes} min",
        if live { "LIVE" } else { "SHADOW (no sends)" }, model.g.name, sl * 100.0, spend as f64 / 1e9,
        if live { format!("{:.3} SOL", loss_cap as f64 / 1e9) } else { "-".into() });
    if !devs.is_empty() { eprintln!("DIP dev list: {} wallet(s) -> their tokens: tier {dev_tier} (score >= {thr_dev:.4}), spend {:.3} SOL", devs.len(), dev_spend as f64 / 1e9); }
    let m2_extra = m2.is_some() && probe_n == 0 && match arg("--dip-m2-extra").as_deref() { None | Some("on") => true, Some("off") => false, Some(x) => bail!("--dip-m2-extra {x}: on | off") };
    if let Some(b) = &m2 {
        eprintln!("DIP M2 {}{} | M2 score >= {m2_min} | bundle {} | {}", if m2_extra { "(+ later big sells of a dump slot) " } else { "" }, if m2_gate { "GATE: the M2 score replaces the IMIT1 gate (dev-list tokens keep their IMIT1 tier)" }
            else { "SHADOW: trading stays IMIT1; every in-envelope dump is also scored, after the decision and any send" }, b.path, b.summary());
    }
    if let Some(ps) = &presend {
        let p = &ps.p;
        eprintln!("DIP PRESEND SHADOW (log only, never sends): T2 whale buy >= {}% of supply -> window {} slots from +{} ms, fill on a -{:.0}% drop vs the price {} ms \
                   before, {} SOL, exit {} slots / TP {} / SL {} | queue rows a/b/c = +0/+5/+10 ms | after the IMIT1 decision and any send of each tx",
            p.whale_pct, p.window_slots, p.live_ms, p.drop * 100.0, p.ref_ms, p.size_sol, p.exit_slots, if p.tp > 0.0 { format!("+{:.0}%", p.tp * 100.0) } else { "off".into() },
            if p.sl > 0.0 { format!("-{:.0}%", p.sl * 100.0) } else { "off".into() });
    }
    if let Some(c) = &shred_cfg {
        eprintln!("DIP SHRED FIRE {}: a dump first seen on a shred feed is priced on the token's book (pump's integer sell) and decided for every tx index it can have \
                   ({}); a pick for every index {} | records shred_dump / shred_parity", c.mode.as_str().to_uppercase(),
            match c.window { None => "exact: after the token's newest trade of the slot .. end of slot".to_string(), Some((m, w)) => format!("window: executed feed's progress - {m} .. + {w}") },
            if c.mode == arbx::dip_shred::Mode::Live { "FIRES now (the executed feed then confirms it, never a second buy)" } else { "is logged (shadow: nothing is sent)" });
    }
    if let Some(l) = &skip_clients { eprintln!("DIP SKIP CLIENTS: no buy when the dump slot's leader is {}", l.join(", ")); }
    if probe_n > 0 && (probe_clients.is_some() || probe_tipless) {
        eprintln!("DIP PROBE filters: clients {} | tipless twin {}", probe_clients.as_ref().map(|l| l.join(",")).unwrap_or_else(|| "any".into()), if probe_tipless { "ON" } else { "off" });
    }
    if defer { eprintln!("DIP DEFER: dump / pick records written after the sends; the route computed once per buy"); }
    if clock2 { eprintln!("DIP CLOCK2: timing records with block indexes, PoH position, real block size, entries arrival, per-feed arrivals"); }
    // dip16
    if probe_nonce != speed16::ProbeNonce::Off {
        eprintln!("DIP PROBE NONCE {}: probes built as a buy's durable-nonce variant (still min_out = MAX: they cannot fill){}", if probe_nonce == speed16::ProbeNonce::On { "ON" } else { "A/B" },
            if probe_nonce == speed16::ProbeNonce::Ab { format!(": blocks of {} probe(s) alternate blockhash / nonce, so every path gets both arms", probe_paths.len().max(1)) } else { String::new() });
    }
    if lock_only { eprintln!("DIP PROBE LOCK-ONLY: probes SUCCEED (a 0-lamport self-transfer write-locking the curve accounts; {lock_cu} CU): they land through revert-protected paths and PAY their tips"); }
    // dip24 OBSERVATORY (owner 10-29 ~01:50 PKT; src/obs, ops/obs/OBSERVATORY.md): LOG-ONLY shadow modules on their own thread, each off
    // unless its flag is given (--observatory = all of them; the watch list needs --obs-watch FILE). Nothing of it runs otherwise
    let obs_cfg: Option<arbx::obs::Cfg> = {
        let all = has("--observatory");
        let (rearm, hold, migr, blink, backrun) = (all || has("--obs-rearm"), all || has("--obs-hold"), all || has("--obs-migration"), all || has("--obs-blink"), all || has("--obs-backrun"));
        let select = all || has("--obs-select");
        let race = all || has("--obs-feedrace");
        let inslot = all || has("--obs-inslot");
        let watch_file = arg("--obs-watch");
        if has("--obs-watch") && watch_file.as_deref().is_none_or(|p| p.starts_with("--")) { bail!("--obs-watch needs a file (one wallet per line)"); }
        let (watch, watch_names) = match &watch_file { Some(p) => arbx::obs::load_watch(p).map_err(|e| anyhow::anyhow!(e))?, None => (Vec::new(), Default::default()) };
        if watch_file.is_some() && watch.is_empty() { bail!("--obs-watch {}: no wallet in it", watch_file.as_deref().unwrap_or("")); }
        let any = rearm || hold || migr || blink || backrun || select || race || inslot || !watch.is_empty();
        if !any {
            if has("--obs-file") { bail!("--obs-file needs an observatory module (--observatory / --obs-*)"); }
            None
        } else {
            let out = match (arg("--obs-file"), arg("--dip-log")) {
                (Some(f), _) => std::path::PathBuf::from(f),
                (None, Some(l)) => arbx::obs::obs_path_for(&l),
                (None, None) => bail!("the observatory needs --dip-log (its file is <dip-log stem>.obs.jsonl) or --obs-file PATH"),
            };
            let fbots = match arg("--presend-live-fbots") { Some(p) => arbx::obs::load_pk_list(&p).unwrap_or_default(), None => Default::default() };
            let coh: rustc_hash::FxHashSet<Pk> = cohort.iter().filter_map(|s| bs58::decode(s).into_vec().ok().and_then(|v| <[u8; 32]>::try_from(v).ok())).collect();
            Some(arbx::obs::Cfg { rearm, hold, migr, blink, backrun, select, race, inslot, feed_names: feed_names.clone(), watch, watch_file, watch_names, out, tail: arg("--dip-log").map(std::path::PathBuf::from), user,
                rate_cap: ps_live_cfg.as_ref().map(|c| c.max_per_sec.min(c.path_max_per_sec)).unwrap_or(40), k: ps_live_cfg.as_ref().map(|c| c.k).unwrap_or(8),
                drop: ps_live_cfg.as_ref().map(|c| c.drop).unwrap_or(0.12), cohort: coh, fbots, quiet_book: arg("--presend-live-quiet-book").map(std::path::PathBuf::from),
                quiet_fol: arg_f64("--presend-live-quiet-fol", 2.24), chan: 0, rotate_ns: 0, rotate_bytes: 0 })
        }
    };
    // dip24: every effective limit (or none), the regular mode, the observatory
    let limits = serde_json::json!({"minutes": if minutes == 0 { serde_json::Value::Null } else { minutes.into() }, "max_buys": if max_buys == 0 { serde_json::Value::Null } else { max_buys.into() },
        "per_buy_cap": if live { serde_json::json!(cap_lamports) } else { serde_json::Value::Null }, "kill_switch": if live { serde_json::json!(loss_cap) } else { serde_json::Value::Null },
        "profit_lock": profit_lock.map(|(m, f)| serde_json::json!({"min_sol": m as f64 / 1e9, "frac": f})),
        "presend_max_fills": ps_live_cfg.as_ref().map(|c| if c.max_fills == 0 { serde_json::Value::Null } else { c.max_fills.into() }),
        "presend_fee_budget_24h": ps_live_cfg.as_ref().map(|c| c.fee_budget)});
    eprintln!("DIP LIMITS: time {} | regular buys {} | per-buy cap {} | kill switch {} | profit lock {} | pre-send fills {} | pre-send fee budget {}",
        if minutes == 0 { "no time limit".to_string() } else { format!("{minutes} min") }, if max_buys == 0 { "unlimited".to_string() } else { max_buys.to_string() },
        if live { format!("{:.3} SOL", cap_lamports as f64 / 1e9) } else { "-".into() }, if live { format!("-{:.4} SOL from the start balance", loss_cap as f64 / 1e9) } else { "-".into() },
        profit_lock.map(|(m, f)| format!("give back max({:.3} SOL, {:.0}% of the peak profit)", m as f64 / 1e9, f * 100.0)).unwrap_or_else(|| "none".into()),
        ps_live_cfg.as_ref().map(|c| if c.max_fills == 0 { "unlimited".to_string() } else { c.max_fills.to_string() }).unwrap_or_else(|| "-".into()),
        ps_live_cfg.as_ref().map(|c| format!("{:.4} SOL per rolling 24 h (pauses, never stops)", c.fee_budget as f64 / 1e9)).unwrap_or_else(|| "-".into()));
    eprintln!("DIP REGULAR {}", match regular { Regular::Live => "LIVE (as before)".to_string(), Regular::Paper => format!("PAPER: decided as live, NEVER sent; paper landing {paper_ms} ms; regular_paper_* records"),
        Regular::Off => "OFF: no regular buys (dumps still logged; would-be picks as pick_skip regular_off)".to_string() });
    if let Some(c) = &obs_cfg {
        eprintln!("DIP OBSERVATORY (LOG ONLY, own thread, never sends): {} -> {}{}", c.names().join(", "), c.out.display(),
            if has("--observatory") && c.watch.is_empty() { " | WARNING: no --obs-watch FILE: the watch list is off" } else { "" });
    }
    let mut rs = serde_json::json!({"ev": "run_start", "t": arbx::feeds::clock::now_ns(), "live": live, "wallet": me, "model": model.g.name, "tier": tier, "thr": thr, "tp": tp, "sl": sl,
        "hold_slots": hold, "guard": guard, "allow_holder": allow_holder, "spend": spend, "max_buys": max_buys, "max_inflight": max_inflight, "loss_cap": if live { loss_cap } else { 0 }, "minutes": minutes,
        "devs": devs.iter().collect::<Vec<_>>(), "dev_tier": dev_tier, "thr_dev": thr_dev, "dev_spend": dev_spend});
    if let Some(np) = npool { rs["nonce_accounts"] = serde_json::json!(np.keys.iter().map(b58).collect::<Vec<_>>()); }
    if let Some(b) = &m2 {
        rs["m2"] = serde_json::json!({"mode": if m2_gate { "gate" } else { "shadow" }, "min": m2_min, "extra": m2_extra, "bundle": b.path, "sha256": b.sha256, "model": b.model.name, "thr_default": b.thr_default});
    }
    if let Some(ps) = &presend { rs["presend"] = ps.p.json(); }
    if let Some(c) = &ps_live_cfg { rs["presend_live"] = c.json(); }
    // dip24: the limits and the regular mode (always), the observatory (only when on)
    rs["limits"] = limits;
    rs["regular"] = regular.as_str().into();
    if regular == Regular::Paper { rs["regular_paper_ms"] = paper_ms.into(); }
    if let Some(c) = &obs_cfg { rs["obs"] = c.json(); }
    // dip14: only when on (dip13's run_start is unchanged otherwise)
    if let Some(c) = &shred_cfg { rs["shred"] = c.json(); }
    if let Some(l) = &skip_clients { rs["skip_clients"] = serde_json::json!(l); }
    if probe_n > 0 && (probe_clients.is_some() || probe_tipless) { rs["probe_x"] = serde_json::json!({"clients": probe_clients, "tipless": probe_tipless, "paths": probe_paths}); }
    if defer { rs["defer"] = serde_json::json!(true); }
    if clock2 { rs["clock2"] = serde_json::json!(true); }
    if feed_lag { rs["feed_lag"] = serde_json::json!(true); }
    // dip16: only when one of its flags is on (dip15's run_start is unchanged otherwise)
    let d16 = (speed16::loaded_limit(), speed16::route_on(), wclock, probe_nonce != speed16::ProbeNonce::Off, lock_only);
    if d16.0.is_some() || d16.1 || d16.2 || d16.3 || d16.4 {
        rs["dip16"] = serde_json::json!({"loaded_data_limit": d16.0, "route_headers": d16.1, "window_clock": d16.2,
            "probe_nonce": format!("{probe_nonce:?}").to_lowercase(), "probe_lock_only": lock_only, "probe_lock_cu": if lock_only { Some(lock_cu) } else { None }});
    }
    log.w(rs);
    // dip24 OBSERVATORY: its thread starts now (it tails --dip-log from here on); the event loop only hands it messages (never waits)
    let mut obs: Option<arbx::obs::Obs> = match obs_cfg { Some(c) => Some(arbx::obs::Obs::start(c).map_err(|e| anyhow::anyhow!("observatory: {e}"))?), None => None };
    let mut paper: Option<Paper> = (regular == Regular::Paper).then(|| Paper::new(paper_ms));

    // feeds (the executed feed is the history; unexecuted feeds are ignored by the book)
    let interest = Arc::new(snipe::pump_interest());
    let (tx, rx) = crossbeam_channel::unbounded();
    let handle = tokio::runtime::Handle::current();
    // the feeds have their OWN stop: a signal stops new buys, but the exits of open positions need the feed's prices and
    // slots, so the feeds run until the loop below has closed every position
    let feed_stop = Arc::new(AtomicBool::new(false));
    let _feeds = arbx::feeds::start_merged(&probe.feeds, interest, tx, feed_stop.clone(), &handle, &arbx::rec::Rec::off(), None, user).context("starting the feeds")?;
    set_slot_clock(rpc).await;
    if let Some(n) = &near { eprintln!("DIP near-leader gate: {} leaders (--dip-near-leaders)", n.len()); }
    if !probe_paths.is_empty() {
        let f = fast.ok_or_else(|| anyhow::anyhow!("--dip-probe-paths needs --fast-send"))?;
        for n in &probe_paths { if !f.fps.iter().any(|fp| &fp.path.name == n) { bail!("--dip-probe-paths: no send path named {n} in --config"); } }
        eprintln!("DIP probes rotate over {} path(s): {}", probe_paths.len(), probe_paths.join(", "));
    }
    // SIGTERM / SIGINT / SIGHUP = no new buys; open positions finish their exit, then the run ends (the snipe loop's drain
    // handler is not installed in this mode: without this, a signal killed the engine with a position open)
    {
        use tokio::signal::unix::{signal, SignalKind};
        let (mut term, mut int, mut hup) = (signal(SignalKind::terminate())?, signal(SignalKind::interrupt())?, signal(SignalKind::hangup())?);
        let st = stop.clone();
        tokio::spawn(async move {
            loop {
                let name = tokio::select! { _ = term.recv() => "SIGTERM", _ = int.recv() => "SIGINT", _ = hup.recv() => "SIGHUP" };
                eprintln!("  SIGNAL {name}: no new buys; open positions finish their exit, then the run ends");
                st.store(true, Ordering::SeqCst);
            }
        });
    }
    let (atx, mut arx) = tokio::sync::mpsc::unbounded_channel();
    // B2 (--dip-busy-poll, dip14): no bridge thread: the loop spins on the feed channel itself (its own thread: run() put it in
    // block_in_place); --pin-core C pins it (the runtime's threads then avoid core C)
    let busy = has("--dip-busy-poll");
    if busy {
        drop(atx);
        if let Some(c) = arg_u64_opt("--pin-core") { eprintln!("DIP BUSY-POLL: event loop pinned to core {c}: {}", arbx::fast::pin_to_core(c as usize)); }
        else { eprintln!("DIP BUSY-POLL: the event loop spins on the feed channel (one core)"); }
    } else { let rx = rx.clone(); std::thread::spawn(move || { while let Ok(ev) = rx.recv() { if atx.send(ev).is_err() { break; } } }); }
    let (mtx, mut mrx) = tokio::sync::mpsc::unbounded_channel::<Msg>();

    // balance kill switch (live): stop new buys when balance + open positions at cost < start - loss cap
    let start_bal = if live { native_balance(rpc, user).await.context("--dip --live: the start balance must be readable")? } else { 0 };
    if live {
        ACCT.bal.store(start_bal, Ordering::SeqCst);
        eprintln!("START BALANCE {:.6} SOL; kill switch below {:.6} SOL", start_bal as f64 / 1e9, start_bal.saturating_sub(loss_cap) as f64 / 1e9);
        let (rpc2, stop2, cap) = (rpc.clone(), stop.clone(), loss_cap as i64);
        KS_CAP.store(cap, Ordering::SeqCst);
        if let Some((m, f)) = profit_lock {
            PL_M.store(m, Ordering::SeqCst); PL_F.store(f.to_bits(), Ordering::SeqCst);
            PL_ON.store(true, Ordering::SeqCst);
            PL_FLOOR.store((-m).max(-cap), Ordering::SeqCst);
            eprintln!("PROFIT LOCK ON: give back max({:.4} SOL, {:.0}% of the peak profit); floor now {:+.4} SOL from the start (never below the kill switch's -{:.4})",
                m as f64 / 1e9, f * 100.0, (-m).max(-cap) as f64 / 1e9, cap as f64 / 1e9);
        }
        tokio::spawn(async move {
            let mut st = KsState::default();
            // dip24 PROFIT LOCK: the peak run PnL (taken only on polls with nothing in flight: the kill switch's balance + open-at-cost sum is
            // exact then) and the lock's own 2-poll confirmation (as the kill switch's); dip24: a blind (unreadable) balance is said aloud
            let (mut peak, mut lprev, mut blind, mut blind_said) = (0i64, false, 0u32, 0u32);
            loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                if stop2.load(Ordering::Relaxed) || DIP_NO_FIRE.load(Ordering::Relaxed) && ACCT.inflight.load(Ordering::SeqCst) == 0 { break; }
                let a = &*ACCT; let seq0 = a.seq.load(Ordering::SeqCst);
                let (open, pending, inflight, realized) = (a.open.load(Ordering::SeqCst), a.pending.load(Ordering::SeqCst), a.inflight.load(Ordering::SeqCst), a.realized.load(Ordering::SeqCst));
                let Ok(b) = native_balance_at(&rpc2, user, a.last_slot.load(Ordering::SeqCst)).await else {
                    blind += 1;
                    if blind >= 15 && blind >= blind_said + 30 {
                        blind_said = blind;
                        eprintln!("  KILL-SWITCH BLIND: no balance read for {} s (RPC): the kill switch{} cannot act until a read succeeds", blind * 2, if profit_lock.is_some() { " and the profit lock" } else { "" });
                        tg::raise(arbx::alerts::Level::Warning, "dip_kill_blind", "blind", "⚠️", "DIP KILL-SWITCH BLIND", arbx::alerts::format::Body::new().kv("no balance read", format!("{} s", blind * 2)), false);
                    }
                    continue
                };
                if blind >= 15 { eprintln!("  KILL-SWITCH: balance readable again after {} s", blind * 2); }
                blind = 0; blind_said = 0;
                ACCT.bal.store(b, Ordering::SeqCst);
                if a.seq.load(Ordering::SeqCst) != seq0 { continue; }
                let pnl = (b + open) as i64 - start_bal as i64;
                // (dip122: bags of CV an earlier engine left open stand in `open` at cost, and the start balance does not have them: 0 but after such a start)
                let pnl = pnl - pslive::ps129_cvlive::carried();
                // dip62m: the cap now (the start flag's unless the hot key "max_loss_sol" moved it)
                let cap = KS_CAP.load(Ordering::SeqCst);
                let (v, _) = ks_eval(&mut st, pnl, realized, pending, inflight, cap, &[]);
                if v != KsVerdict::Go {
                    eprintln!("  DIP KILL-SWITCH: run PnL {:.6} SOL (balance {:.6} + open {:.6}) below -{:.6}: no new buys", pnl as f64 / 1e9, b as f64 / 1e9, open as f64 / 1e9, cap as f64 / 1e9);
                    tg::raise(arbx::alerts::Level::Critical, "dip_kill", "kill", "🛑", "DIP KILL-SWITCH", arbx::alerts::format::Body::new().kv("run PnL", sol_str(pnl)).txt("no new buys; open positions finish their exit"), false);
                    let _ = DIP_STOP_WHY.set("kill_switch");
                    DIP_NO_FIRE.store(true, Ordering::SeqCst);
                    break;
                }
                // dip24 PROFIT LOCK (only with --profit-lock-min-sol): after the kill switch, never instead of it
                if profit_lock.is_some() {
                    // dip62m: M and F now (the start flags' unless the hot keys moved them)
                    let (m, f) = (PL_M.load(Ordering::SeqCst), f64::from_bits(PL_F.load(Ordering::SeqCst)));
                    if inflight == 0 && pending == 0 { peak = peak.max(pnl); }
                    let (floor, below) = lock_floor(peak, m, f, cap, pnl);
                    PL_PEAK.store(peak, Ordering::SeqCst); PL_FLOOR.store(floor, Ordering::SeqCst); PL_PNL.store(pnl, Ordering::SeqCst);
                    let trip = below && lprev;
                    if below && !trip { eprintln!("  PROFIT LOCK pending confirmation: run PnL {:+.6} below the floor {:+.6} (peak {:+.6}; re-check next poll)", pnl as f64 / 1e9, floor as f64 / 1e9, peak as f64 / 1e9); }
                    lprev = below;
                    if trip {
                        eprintln!("  PROFIT LOCK: peak {:+.6}, floor {:+.6}, balance {:.6} (run PnL {:+.6}) -> stopping: no new buys of any kind; open positions finish their exit",
                            peak as f64 / 1e9, floor as f64 / 1e9, b as f64 / 1e9, pnl as f64 / 1e9);
                        tg::raise(arbx::alerts::Level::Critical, "dip_profit_lock", "lock", "🔒", "DIP PROFIT LOCK", arbx::alerts::format::Body::new().kv("peak", sol_str(peak))
                            .kv("floor", sol_str(floor)).kv("run PnL", sol_str(pnl)).txt("no new buys; open positions finish their exit"), false);
                        let _ = DIP_STOP_WHY.set("profit_lock");
                        DIP_NO_FIRE.store(true, Ordering::SeqCst);
                        break;
                    }
                }
            }
        });
        let mut body = arbx::alerts::format::Body::new().kv("start balance", sol_str(start_bal as i64)).kv("loss cap", sol_str(loss_cap as i64)).kv("exit", format!("{tp_s} / SL -{:.0}% / {hold} slots", sl * 100.0));
        if !devs.is_empty() { body = body.kv("dev list", format!("{} wallet(s): {dev_tier}, {:.2} SOL", devs.len(), dev_spend as f64 / 1e9)); }
        tg::raise(arbx::alerts::Level::Info, "dip_start", "start", "🚀", &format!("DIP RUN START ({tier}, {:.2} SOL, max {max_buys} buys)", spend as f64 / 1e9), body, false);
    }

    // dip24: --minutes 0 = no time limit
    let deadline: Option<Instant> = run_deadline(minutes);
    let mut toks: HashMap<Pk, Tok> = HashMap::new();
    // M2 (--dip-m2): one M2 state per followed token (made at its create, as the IMIT1 book), and the counters
    let mut m2toks: HashMap<Pk, arbx::dip_model::Tok> = HashMap::new();
    let mut m2st = M2Stats::default();
    let mut open: HashMap<Pk, LivePos> = HashMap::new();
    let (mut n_dumps, mut n_env, mut n_picks, mut n_fired, mut n_closed, mut skipped) = (0u64, 0u64, 0u64, 0u64, 0u64, HashMap::<&'static str, u64>::new());
    let mut last_status = Instant::now();
    let mut slot_now = 0u64;
    let key_arc = Arc::new(key.clone());
    // PRE-SEND LIVE: the sender + writer threads, the feed's failed-tx side channel for our wallet
    // dip43 C2: the snipe-guard program checked on chain by simulation before any try (fail closed; nothing with the guard off)
    if let Some(g) = ps_live_cfg.as_ref().and_then(|c| c.g43.as_ref()) { pslive::ps43_guard::verify(rpc, key, user, g).await.context("--presend-live-guard")?; }
    let mut pslive: Option<pslive::PsLive> = match ps_live_cfg {
        Some(c) => {
            // dip67 GRAD-DUMP: the executed feed whose endpoint GD's own PumpSwap stream borrows (used only once "gd" leaves off)
            if let Some(f) = probe.feeds.iter().find(|f| f.enabled && f.kind == config::FeedKind::YellowstoneTx) { let _ = pslive::gd67::GD_FEED.set(f.clone()); }
            // dip95: the pool arm's own stream borrows one of them (used only once "pp1" leaves off)
            let _ = pslive::ps95_pp1::PP1_FEEDS.set(probe.feeds.iter().filter(|f| f.enabled && f.kind == config::FeedKind::YellowstoneTx).cloned().collect());
            let mut p = pslive::PsLive::start(c, key_arc.clone(), user, rpc, path, &log, mtx.clone(), allow_holder, &cohort)?; p.fleet_feeds(&feed_names); Some(p)
        }
        None => None,
    };
    // dip62r: the regular arm's hot keys (the ledger control file; nothing until a regular key is in it; they act only in a run started
    // with --dip-regular paper). The first read now (a "live" in the file now is HELD at paper)
    let mut reg = regctl::Reg::new(regular.as_str(), spend, cap_lamports, pslive.as_ref().and_then(|p| p.cfg.ledger_ctl.clone()));
    reg_emit(reg.check(true), &log);
    let mut reg_warm = spend;
    // dip62s: the LR1 arm's hot keys (the same control file; nothing runs until an LR1 key is in it). The first read now (a "probe" /
    // "live" in the file now is HELD at log); probe / live only in a run that sends (--live with the FAST path)
    let mut lr1 = lr1ctl::Lr1::new(live && fast.is_some(), cap_lamports, user, pslive.as_ref().and_then(|p| p.cfg.ledger_ctl.clone()));
    lr1_emit(lr1.check(true), &log);
    let mut lr1_warm: Option<(u64, Option<u64>)> = None;
    // dip77: the LWR3 arm's hot keys (the same control file; nothing runs until an "lwr3*" key is in it). The first read now (a "probe" /
    // "live" in the file now is HELD at log); probe / live only in a run that sends
    let mut lwr3 = lwr3ctl::Lwr3::new(live && fast.is_some(), cap_lamports, pslive.as_ref().and_then(|p| p.cfg.ledger_ctl.clone()));
    lwr3_emit(lwr3.check(true), &log);
    let mut lwr3_warm: Option<(u64, Option<u64>)> = None;
    // dip80: the reactive twin test's hot keys (the same control file; nothing runs until an "rtwin*" key is in it). The first read now (a
    // "live" in the file now is HELD at log); live only in a run that sends
    let mut rtwin = rtwin::Rtwin::new(live && fast.is_some(), cap_lamports, user, pslive.as_ref().and_then(|p| p.cfg.ledger_ctl.clone()));
    rtwin::emit(rtwin.c.check(true), &log);
    // dip63: the send profile keys (the same control file) and the profile file; the lanes = this run's [[send]] entries (enabled in the
    // TOML and built). Part 1: the snapshot is published but no sender reads it (every arm on its dip62s path); nothing without the file
    let mut sendc = sendctl::SendCtl::new(pslive.as_ref().and_then(|p| p.cfg.ledger_ctl.clone()),
        sendctl::SendCtl::lanes_of(&probe.sends, |n| ALL_PATHS.get().is_some_and(|p| p.index(n).is_some())), true);
    send_emit(sendc.check(true), &log);
    // dip43 A1 FEED-STALL WATCHDOG (ON by default as a line + record; its pre-send pause / dead-man only with their flags: pslive::ps43*)
    let mut stall43 = pslive::ps43_stall::Watch::new(pslive.as_ref().map_or_else(Default::default, |p| p.cfg.c43.stall));
    let mut stall43_at = 0u64;
    let mut watch99 = arbx::feeds::watch::Watch::new(&probe.feeds, arbx::feeds::clock::now_ns());
    if let Some(w) = &watch99 { eprintln!("{}", w.desc()); }
    if pslive.is_none() { eprintln!("DIP43 A1 {}", stall43.cfg.desc()); }
    // dip43 A12 REACT-WATCH (LOG ONLY; off unless --react-watch FILE): its own thread; the loop does one lookup per arrival
    let react43 = match arg("--react-watch").filter(|v| !v.starts_with("--")) { Some(p) => Some(pslive::ps43_react::ReactTap::start(p, feed_names.clone(), log.clone())?), None => None };
    let ss = |_s: u64| -> Option<u64> { None };           // block sizes are unknown live (parity: 1 of 55 picks flips)
    // ---- dip14 state (all idle without the flags)
    let mut shred = shred_cfg.map(shredfire::ShredFire::new);
    // the shred decision scores M2 only when M2 is the gate (B2: M2 SHADOW scoring stays after the sends, in the executed path)
    let gates = shredfire::Gates { model: &model, cohort: &cohort, targets: &targets, max_age_s, thr, thr_dev, m2: if m2_gate { m2.as_ref() } else { None }, m2_gate, m2_min, m2_extra };
    let held = Held { on: defer, v: std::cell::RefCell::new(Vec::new()) };
    // D1 (--dip-clock2): every feed's own arrival of each tx (sig8 -> per feed ns, 0 = not seen), the executed feed's block index
    // of each tx (sig8 -> slot, index), our failed txs' indexes (the executed feed's side channel)
    let mut feed_seen: rustc_hash::FxHashMap<u64, [u64; 8]> = Default::default();
    let mut exec_idx: rustc_hash::FxHashMap<u64, (u64, u64)> = Default::default();
    let mut own_idx: rustc_hash::FxHashMap<u64, (u64, u64)> = Default::default();
    if clock2 { arbx::feeds::own_fail_watch(user); }
    // B3 (--dip-feed-lag): executed-feed lag behind the first shred sighting of every pump tx (ns, by the first feed), the event
    // loop's queue on executed arrivals (ns), this minute
    let mut lag_all: Vec<u64> = Vec::new();
    let mut lag_by: HashMap<u16, Vec<u64>> = HashMap::new();
    let mut q_exec: Vec<u64> = Vec::new();
    // dip118: a message of CREW (its pick / its sale's word) with what it needs of this loop; the same at both places the loop takes messages
    macro_rules! crew_msg { ($m:expr) => { if let Some(p) = pslive.as_mut() {
        let fenv = fast.filter(|_| live).map(|f| FireEnv { f, npool, defer, wclock, first_seen: &first_seen, feed_names: &feed_names, held: &held, log: &log, rpc, mtx: &mtx, user });
        pslive::ps126_crewlive::on_msg(*$m, p, &pslive::ps126_crewlive::LoopCx { env: fenv.as_ref(), toks: &toks, path, max_inflight, slot_now, key: &key_arc, user, rpc, mtx: &mtx, log: &log }, &mut open, &mut pend);
    } } }
    loop {
        let stopping = deadline.is_some_and(|d| Instant::now() >= d) || stop.load(Ordering::Relaxed) || DIP_NO_FIRE.load(Ordering::Relaxed)
            // dip62r: the hot regular arm's live fills do not count (REG_LANDED; 0 without it = dip62q); dip118: nor CREW's (CREW_LANDED; 0 without a CREW fill)
            || regctl::max_buys_hit(max_buys, ACCT.landed_buys.load(Ordering::SeqCst), regctl::REG_LANDED.load(Ordering::SeqCst) + lr1ctl::LR1_LANDED.load(Ordering::SeqCst) + lwr3ctl::LWR3_LANDED.load(Ordering::SeqCst) + pslive::ps126_crewlive::CREW_LANDED.load(Ordering::SeqCst))
            || probe_done_at.is_some_and(|t| t.elapsed() > Duration::from_secs(5));
        // dip24: the first reason (for run_end)
        if stopping && DIP_STOP_WHY.get().is_none() {
            let why = if deadline.is_some_and(|d| Instant::now() >= d) { "minutes" } else if stop.load(Ordering::Relaxed) { "signal" }
                else if regctl::max_buys_hit(max_buys, ACCT.landed_buys.load(Ordering::SeqCst), regctl::REG_LANDED.load(Ordering::SeqCst) + lr1ctl::LR1_LANDED.load(Ordering::SeqCst) + lwr3ctl::LWR3_LANDED.load(Ordering::SeqCst) + pslive::ps126_crewlive::CREW_LANDED.load(Ordering::SeqCst)) { "max_buys" } else if probe_done_at.is_some() { "probes_done" } else { "no_new_buys" };
            let _ = DIP_STOP_WHY.set(why);
        }
        // PRE-SEND LIVE: its positions finish their exit and its attempts resolve before the run ends
        // dip80: an open twin pair finishes its sell first (none while the test is off)
        if stopping && open.is_empty() && rtwin.pairs.is_empty() && pslive.as_ref().is_none_or(|p| p.can_end(PS_END_GRACE)) {
            if let Some(p) = pslive.as_ref().filter(|p| !p.idle()) {
                eprintln!("  PRESEND LIVE: run end {} s after the stop with state left: {} (finish() resolves the attempts as unseen)", PS_END_GRACE.as_secs(), p.not_idle_why());
            }
            break;
        }
        if stopping && !DIP_NO_FIRE.swap(true, Ordering::SeqCst) { eprintln!("  DIP: no new buys from here (end of run reached); {} position(s) finishing", open.len()); }
        if stopping { if let Some(p) = pslive.as_mut() { p.stop("run_stopping"); } }
        // positions + feed, whichever first. dip34 exact exit: the feed wait ends when the earliest pre-send time-ms exit is due (it
        // was always the 500 ms quiet timeout, so the exit waited for the next feed trade)
        // dip43 A1/A2: the watchdog's round (every 20 ms at most; a line / record only at an episode's start / end)
        { let n = arbx::fast::mono_ns(); if n >= stall43_at + 20_000_000 { stall43_at = n; pslive::ps43::stall_round(&mut stall43, pslive.as_mut(), &log, n);
            // dip99: which streams still deliver (only with two or more executed streams)
            if let Some(w) = watch99.as_mut() { pslive::ps43::feed_round99(w, &_feeds, pslive.as_ref(), &log, arbx::feeds::clock::now_ns()); }
        } }
        // dip62r: the control file's regular keys (every ~10 s on its mtime; nothing without the file), the live regular positions' realized
        // results (their budget), the buy templates of a new live size (built here, never at a fire)
        if reg.ctl.is_some() {
            reg_emit(reg.check(false), &log);
            for (m, pnl, src) in regctl::rz_drain() {
                log.w(serde_json::json!({"ev": "regular_live_realized", "kind": "reg", "mint": b58(&m), "pnl": pnl, "src": src, "realized_total": reg.realized + pnl, "t": arbx::feeds::clock::now_ns()}));
                reg_emit(reg.on_realized(pnl), &log);
            }
            if reg.live() && reg.size != reg_warm {
                reg_warm = reg.size;
                if let Some(f) = fast {
                    let t0 = Instant::now();
                    let n = f.warm_templates(&[reg.size]) + if npool.is_some() { f.warm_nonce_templates(&[reg.size]) } else { 0 };
                    eprintln!("  DIP62R REGULAR: buy templates for {:.3} SOL ready ({n}) in {:.1} ms", reg.size as f64 / 1e9, t0.elapsed().as_secs_f64() * 1e3);
                }
            }
        }
        // dip62s: the LR1 keys (every ~10 s on the file's mtime; the model / frequent-wallet files on theirs), its realized results, its buy
        // templates at a new size / CU price (built here, never at a fire), the failed-tx side channel for its probes (nothing without a key)
        if lr1.ctl.is_some() {
            lr1_emit(lr1.check(false), &log);
            for (m, pnl, src) in lr1ctl::rz_drain() {
                log.w(serde_json::json!({"ev": "lr1_live_realized", "kind": "lr1", "mint": b58(&m), "pnl": pnl, "src": src, "realized_total": lr1.realized + pnl, "t": arbx::feeds::clock::now_ns()}));
                lr1_emit(lr1.on_realized(pnl), &log);
            }
            if lr1.probe() { arbx::feeds::own_fail_watch(user); }
            if lr1.mode.sends() && lr1_warm != Some((lr1.k.size, lr1.k.cu)) {
                lr1_warm = Some((lr1.k.size, lr1.k.cu));
                if let Some(f) = fast {
                    let _cu = cu_scope(lr1.k.cu);
                    let t0 = Instant::now();
                    let n = f.warm_templates(&[lr1.k.size]) + if npool.is_some() { f.warm_nonce_templates(&[lr1.k.size]) } else { 0 };
                    eprintln!("  DIP62S LR1: buy templates for {:.3} SOL{} ready ({n}) in {:.1} ms", lr1.k.size as f64 / 1e9,
                        lr1.k.cu.map(|c| format!(" at CU price {c}")).unwrap_or_default(), t0.elapsed().as_secs_f64() * 1e3);
                }
            }
        }
        // dip77: the LWR3 keys (every ~10 s; the model / wallet files on their mtimes), its realized results, its buy templates at a new size /
        // CU price, the failed-tx side channel for its probes, the feed's LWR3 tap (nothing without an "lwr3*" key)
        if lwr3.ctl.is_some() {
            lwr3_emit(lwr3.check(false), &log);
            for (m, pnl, src) in lwr3ctl::rz_drain() {
                log.w(serde_json::json!({"ev": "lwr3_live_realized", "kind": "lwr3", "mint": b58(&m), "pnl": pnl, "src": src, "realized_total": lwr3.realized + pnl, "t": arbx::feeds::clock::now_ns()}));
                lwr3_emit(lwr3.on_realized(pnl), &log);
            }
            if lwr3.on() { lwr3.ensure_tap(); }
            if lwr3.probe() { arbx::feeds::own_fail_watch(user); }
            if lwr3.mode.sends() && lwr3_warm != Some((lwr3.k.size, lwr3.k.cu)) {
                lwr3_warm = Some((lwr3.k.size, lwr3.k.cu));
                if let Some(f) = fast {
                    let _cu = cu_scope(lwr3.k.cu);
                    let t0 = Instant::now();
                    let n = f.warm_templates(&[lwr3.k.size]) + if npool.is_some() { f.warm_nonce_templates(&[lwr3.k.size]) } else { 0 };
                    eprintln!("  DIP77 LWR3: buy templates for {:.3} SOL{} ready ({n}) in {:.1} ms", lwr3.k.size as f64 / 1e9,
                        lwr3.k.cu.map(|c| format!(" at CU price {c}")).unwrap_or_default(), t0.elapsed().as_secs_f64() * 1e3);
                }
            }
        }
        // dip63: the send keys and the profile file (every ~10 s on their mtimes; nothing without the control file)
        if sendc.ctl.is_some() { send_emit(sendc.check(false), &log); }
        // dip80: the twin test's keys (every ~10 s), its wallet load, balance reads, exits and closes (nothing without an "rtwin*" key)
        if rtwin.c.ctl.is_some() { rtwin::emit(rtwin.tick(slot_now, rpc, path, &mtx, &log), &log); }
        let wait = pslive.as_ref().and_then(|p| p.next_exit_in()).map_or(Duration::from_millis(500), |d| d.min(Duration::from_millis(500)));
        let ev = if busy {
            // B2 (--dip-busy-poll): the positions' messages first, then the feed channel (spun 1 ms at a time; 500 ms quiet = the timeout)
            let t_wait = Instant::now();
            let (mut got, mut msg, mut closed) = (None, None, false);
            loop {
                if let Ok(m) = mrx.try_recv() { msg = Some(m); break; }
                match fastfire::spin_recv(&rx, Duration::from_millis(1)) {
                    Ok(Some(e)) => { got = Some(e); break; }
                    Ok(None) => { if t_wait.elapsed() >= wait { break; } }
                    Err(()) => { closed = true; break; }
                }
            }
            if let Some(m) = msg {
                match m { Msg::Ps(m) => { if let Some(p) = pslive.as_mut() { p.on_msg(m, &|k| open.contains_key(k)); } }
                    Msg::Rt(m) => rtwin::emit(rtwin.on_msg(m, rpc, stop, &log), &log),
                    Msg::Crew(m) => crew_msg!(m),
                    Msg::Cv(a) => if let Some(p) = pslive.as_mut() { p.cv_ask(*a, &|k| open.contains_key(k)); },
                    m => on_msg(m, &mut open, &log, &mut n_closed, rpc, &mut reg, &mut lr1, &mut lwr3, pslive.as_mut()) }
                continue;
            }
            if closed {
                if open.is_empty() && rtwin.pairs.is_empty() && pslive.as_ref().is_none_or(|p| p.can_end(PS_END_GRACE)) { break; }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            match got {
                Some(e) => e,
                None => {
                    time_exits(&mut open, slot_now, hold, &log, &key_arc, user, rpc, path, &mtx);
                    if let Some(p) = pslive.as_mut() { p.reactive_open(open.len()); p.tick(slot_now, Some(&first_seen)); }
                    continue;
                }
            }
        } else { tokio::select! {
            m = mrx.recv() => {
                match m {
                    Some(Msg::Ps(m)) => { if let Some(p) = pslive.as_mut() { p.on_msg(m, &|k| open.contains_key(k)); } }
                    Some(Msg::Rt(m)) => rtwin::emit(rtwin.on_msg(m, rpc, stop, &log), &log),
                    Some(Msg::Crew(m)) => crew_msg!(m),
                    Some(Msg::Cv(a)) => if let Some(p) = pslive.as_mut() { p.cv_ask(*a, &|k| open.contains_key(k)); },
                    Some(m) => on_msg(m, &mut open, &log, &mut n_closed, rpc, &mut reg, &mut lr1, &mut lwr3, pslive.as_mut()),
                    None => {}
                }
                continue;
            }
            e = tokio::time::timeout(wait, arx.recv()) => match e {
                Ok(Some(e)) => e,
                // every feed died: never leave a position behind; the wall-clock backstop in time_exits sells it
                Ok(None) => {
                    if open.is_empty() && rtwin.pairs.is_empty() && pslive.as_ref().is_none_or(|p| p.can_end(PS_END_GRACE)) { break; }
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    time_exits(&mut open, slot_now, hold, &log, &key_arc, user, rpc, path, &mtx);
                    if let Some(p) = pslive.as_mut() { p.reactive_open(open.len()); p.tick(slot_now, Some(&first_seen)); }
                    continue;
                }
                Err(_) => {
                    time_exits(&mut open, slot_now, hold, &log, &key_arc, user, rpc, path, &mtx);
                    if let Some(p) = pslive.as_mut() { p.reactive_open(open.len()); p.tick(slot_now, Some(&first_seen)); }
                    continue
                }
            },
        } };
        if last_status.elapsed() > Duration::from_secs(60) {
            last_status = Instant::now();
            eprintln!("  DIP status: tokens {} dumps {n_dumps} in-envelope {n_env} picks {n_picks} fired {n_fired} closed {n_closed} open {} slot {slot_now} skipped {:?}{}{}{}{}{}{}{}", toks.len(), open.len(), skipped,
                npool.map(|np| format!(" | {}", np.line())).unwrap_or_default(), if m2.is_some() { m2st.line(m2_gate) } else { String::new() },
                presend.as_ref().map(|p| format!("{}{}{}", p.line(), ps_time.line(), presend_wide.as_ref().map(|w| w.line()).unwrap_or_default())).unwrap_or_default(),
                pslive.as_mut().map(|p| p.status()).unwrap_or_default(),
                // dip24 (each only when on)
                // dip62r: the regular key's part ("" until a regular key was in the control file)
                // dip62s: the LR1 part ("" until an LR1 key was in the control file)
                // dip63: the send profiles' part ("" until a send key / a profile file with profiles)
                format!("{}{}{}{}", paper.as_ref().map(|p| p.line()).unwrap_or_default(), reg.line(), lr1.line(), sendc.line()) + &lwr3.line() + &rtwin.line() + &_feeds.merge.as_ref().map(|m| m.line()).unwrap_or_default(), lock_line(), obs.as_ref().map(|o| o.feeder.line()).unwrap_or_default());
            let cutoff = Duration::from_secs_f64(max_age_s + 300.0);
            toks.retain(|m, t| t.t_created.elapsed() < cutoff || open.contains_key(m));
            if m2.is_some() { m2toks.retain(|m, _| toks.contains_key(m)); }
            // dip77: the launches LWR3 keeps for its tokens (the book forgets a token idle ~27 h)
            if lwr3.on() { let b = &lwr3.book; lwr3.launches.retain(|m, _| b.has(m)); }
            // dip14
            if let Some(sf) = shred.as_ref() { eprintln!("  DIP SHRED{}", sf.line()); }
            if clock2 && own_idx.len() > 20_000 { own_idx.clear(); }
            // dip99: the executed streams' race of the last minute (only with two or more of them)
            if let Some(m) = &_feeds.merge { log.w(m.record(arbx::feeds::clock::now_ns())); }
            if feed_lag { log.w(feed_lag_rec(&mut lag_all, &mut lag_by, &mut q_exec, &feed_names, &_feeds)); }
        }
        let arbx::feeds::Event::Tx(a) = ev else { continue };
        // dip43 A1: the executed feed's clock / our txs first seen on an unexecuted feed (one compare per arrival)
        stall43.on_arrival(a.executed.is_some(), a.slot, arbx::fast::mono_ns(), (a.executed.is_none() && pslive.is_some() && a.tx.keys.first() == Some(&user)).then_some(&a.tx.sig));
        if let Some(r) = react43.as_ref() { r.note(&a, |m| pslive.as_ref().map_or((false, false), |p| p.overlap43(m))); }
        let t_loop = arbx::feeds::clock::now_ns();     // the decision-time breakdown of a fire (lat_us in the fire record)
        // dip24 OBSERVATORY module 9 (--obs-feedrace only): this arrival's feed and time (one try_send; nothing otherwise)
        if let Some(o) = obs.as_ref() { o.feeder.any(&a); }
        {
            let k8 = u64::from_be_bytes(a.tx.sig[..8].try_into().unwrap());
            if let std::collections::hash_map::Entry::Vacant(v) = first_seen.entry(k8) { v.insert((a.t_rx, a.feed)); first_order.push_back((a.t_rx, k8)); }
            while first_order.front().is_some_and(|&(t, _)| a.t_rx.saturating_sub(t) > 30_000_000_000) {
                let (_, k) = first_order.pop_front().unwrap();
                first_seen.remove(&k);
                if clock2 { feed_seen.remove(&k); exec_idx.remove(&k); }
            }
            // D1 (--dip-clock2): this feed's own arrival; the executed feed's block index
            if clock2 {
                let e = feed_seen.entry(k8).or_insert([0u64; 8]);
                if (a.feed as usize) < 8 && e[a.feed as usize] == 0 { e[a.feed as usize] = a.t_rx; }
                if let Some(x) = a.exec.as_ref() { exec_idx.entry(k8).or_insert((a.slot, x.index)); }
            }
            // B3 (--dip-feed-lag): the executed feed's lag behind the tx's first sighting on another feed
            if feed_lag && a.executed.is_some() {
                if let Some(&(t0, f0)) = first_seen.get(&k8) { if f0 != a.feed { let l = a.t_rx.saturating_sub(t0); lag_all.push(l); lag_by.entry(f0).or_default().push(l); } }
                q_exec.push(t_loop.saturating_sub(a.t_rx));
            }
        }
        if !pend.is_empty() && last_pend_check.elapsed() > Duration::from_millis(500) {
            last_pend_check = Instant::now();
            let now_i = Instant::now();
            pend.retain(|p| { if p.due > now_i { return true; }
                log.w(if clock2 { timing_rec2(p, &first_seen, &feed_names, &feed_seen, &exec_idx, &own_idx) } else { timing_rec(p, &first_seen, &feed_names) }); false });
        }
        slot_now = slot_now.max(a.slot);
        // our own buy failed on chain (no TradeEvent, so no exec info): the executed feed says so first
        if a.executed == Some(false) && !probe_sigs.is_empty() {
            if let Some((mint_s, t_dump)) = probe_sigs.remove(&a.tx.sig) {
                let mut j = serde_json::json!({"ev": "probe_land", "mint": mint_s, "sig": bs58::encode(&a.tx.sig).into_string(), "slot": a.slot, "t": a.t_rx,
                    "ms_after_dump_feed": (a.t_rx as i64 - t_dump as i64) as f64 / 1e6});
                // D1 (--dip-clock2): its block index (the executed feed's failed-tx side channel) and error
                if clock2 {
                    if let Some(of) = arbx::feeds::own_fail_take(&a.tx.sig) {
                        own_idx.insert(u64::from_be_bytes(a.tx.sig[..8].try_into().unwrap()), (of.slot, of.index));
                        j["idx"] = serde_json::json!(of.index); j["err"] = serde_json::json!(of.err); j["fee"] = serde_json::json!(of.fee);
                    }
                }
                log.w(j);
            }
        }
        // dip16 C5 (--dip-probe-lock-only on): a lock-only probe SUCCEEDS and emits no pump event (so no exec info): the executed feed's
        // success is its landing
        if lock_only && a.executed == Some(true) && a.exec.is_none() && !probe_sigs.is_empty() {
            if let Some((mint_s, t_dump)) = probe_sigs.remove(&a.tx.sig) {
                log.w(serde_json::json!({"ev": "probe_land", "mint": mint_s, "sig": bs58::encode(&a.tx.sig).into_string(), "slot": a.slot, "t": a.t_rx,
                    "ms_after_dump_feed": (a.t_rx as i64 - t_dump as i64) as f64 / 1e6, "ok": true, "lock_only": true}));
            }
        }
        // D1 (--dip-clock2): our failed buys' block index (kept for their timing records)
        if clock2 && a.executed == Some(false) && a.exec.is_none() && open.values().any(|p| p.ours(&a.tx.sig)) {
            if let Some(of) = arbx::feeds::own_fail_take(&a.tx.sig) { own_idx.insert(u64::from_be_bytes(a.tx.sig[..8].try_into().unwrap()), (of.slot, of.index)); }
        }
        if a.executed == Some(false) && a.exec.is_none() {
            // NONCE: any of the buy's variants (the failed one is THE buy: its fee was paid, its tip reverted)
            if let Some(p) = open.values_mut().find(|p| p.ours(&a.tx.sig) && p.buy_ok.is_none()) {
                p.buy_ok = Some(false);
                let var = p.adopt(&a.tx.sig);
                let mut r = with_var(serde_json::json!({"ev": "buy_failed", "mint": b58(&p.mint), "sig": p.buy_sig, "slot": a.slot, "t": a.t_rx}), var);
                // dip63: a profile buy's fields and its landed count (nothing for every other buy)
                pslive::pssend63::react_land(&p.mint, false, &mut r);
                log.w(r);
                // dip62s: an LR1 probe landed (it always fails): its block index from the executed feed's failed-tx side channel -> lr1_probe
                if p.lr1.is_some_and(|l| l.probe && !l.logged) {
                    let k8 = u64::from_be_bytes(a.tx.sig[..8].try_into().unwrap());
                    let of = arbx::feeds::own_fail_take(&a.tx.sig).map(|f| (Some(f.index), f.fee, Some(f.err))).or_else(|| own_idx.get(&k8).map(|x| (Some(x.1), 0, None)));
                    lr1_probe_land(p, a.slot, of.as_ref().and_then(|x| x.0), of.as_ref().map(|x| x.1).filter(|f| *f > 0), of.and_then(|x| x.2), a.t_rx, "exec", &log);
                }
            }
        }
        // dip76: a paired twin landed (it always fails): its block index -> its lr1_probe record (lr1_pair off: one empty-map test)
        if a.executed == Some(false) && a.exec.is_none() && lr1.pairs.any() { lr1_twin_exec(&mut lr1, &a, &mut own_idx, clock2, &log); }
        // dip80: a twin of the test failed on chain (its block index / fee / error from the side channel; one empty-map test while off)
        if a.executed == Some(false) && rtwin.watching(&a.tx.sig) { rtwin.on_failed(&a.tx.sig, a.slot, &log); }
        // PRE-SEND LIVE: our failed attempts (no pump event, so no ExecInfo) and the feed's slot for the sender
        if let Some(p) = pslive.as_mut() { p.on_arrival(&a, slot_now); }
        // SHRED FIRE (dip14): an executed arrival confirms its tx (no longer pending on its tokens); a shred arrival is classified once
        // and its dump decided for every tx index; a pick fires here (live) or is logged (shadow), with the executed path's checks
        if shred.is_some() {
            let sf = shred.as_mut().unwrap();
            sf.tick(t_loop, &log);
            if a.executed.is_some() { sf.on_exec_arrival(&a, &log); }
            else {
                let (picks, decided) = sf.on_shred(&a, &mut toks, &mut m2toks, &gates);
                for pk in picks {
                    let (what, fired, min_out_s) = shred_pick(&pk, &a, t_loop, pk.t_dec, &mut toks, &mut open, &mut pend, &mut n_fired, ShredCtx {
                        live: sf.cfg.mode == arbx::dip_shred::Mode::Live && live && regular == Regular::Live, spacing, allow_holder, guard, spend, dev_spend, near: near.as_ref(),
                        skip_clients: skip_clients.as_deref(), max_inflight, pslive: pslive.as_ref(), npool, fast, user, rpc, path, mtx: &mtx, log: &log, names: &feed_names });
                    sf.set_what(pk.sig8, what, fired, min_out_s);
                }
                // the decision's record, after any send
                if decided { if let Some(r) = sf.dump_rec(arbx::dip_shred::sig8(&a.tx.sig), &feed_names) { log.w(r); } }
            }
        }
        // dip24 OBSERVATORY: a migration / pool tx or a watched wallet's failed tx (a message, never a wait; nothing without it)
        let Some(x) = a.exec.clone() else { time_exits(&mut open, slot_now, hold, &log, &key_arc, user, rpc, path, &mtx); if let Some(o) = obs.as_ref() { o.feeder.arrival(&a); } continue };
        if !x.ok { if let Some(o) = obs.as_ref() { o.feeder.arrival(&a); } continue; }
        let sig = bs58::encode(&a.tx.sig).into_string();
        // launches
        for c in &x.creates {
            let mint = c.mint;
            if toks.contains_key(&mint) { continue; }
            let launch = snipe::detect_launch(&a.tx).filter(|l| l.mint == mint);
            let (cr_s, us_s) = (b58(&c.creator), b58(&c.user));
            let dev = !devs.is_empty() && (devs.contains(&cr_s) || devs.contains(&us_s));
            let li = LaunchInfo { slot: a.slot, idx: Some(x.index as u32), creator: Some(cr_s), signer: Some(us_s), sig: sig.clone(), mayhem: x.mayhem };
            // B2 (--dip-defer): the buy's two ATA derivations now (off any decision), not at the buy
            let keys = match (defer, launch.as_ref(), fast) { (true, Some(l), Some(f)) => Some(f.var_keys(l)), _ => None };
            toks.insert(mint, Tok { book: TokenBook::new(li), launch, t_created: Instant::now(), last_pick_slot: None, dev, keys });
            if m2.is_some() { m2toks.insert(mint, arbx::dip_model::Tok::new(a.slot)); }
        }
        // dip62s LR1 (nothing while it is off): this tx's creates into its create-slot book (a Mayhem launch is not followed), the slot's last
        // pump tx index (the paper's spill rule)
        if lr1.on() {
            for c in &x.creates { lr1.book.create(c.mint, a.slot, c.creator, c.user, x.mayhem); }
            lr1.paper.note_idx(a.slot, x.index);
        }
        // dip77 LWR3 (nothing while it is off): this tx's creates into its book (a Mayhem launch is not followed; the launch's accounts kept
        // for a later buy), then the tx's rows from the feed's tap -> the picks -> the live checks / the send / the records. The mints it
        // would fire on in this tx: LR1 stands down on them
        let lw_won: Vec<Pk> = if lwr3.on() {
            for c in &x.creates {
                lwr3.book.create(&c.mint, a.slot, x.index, x.mayhem);
                if !x.mayhem { if let Some(l) = toks.get(&c.mint).and_then(|t| t.launch.clone()) { lwr3.launches.entry(c.mint).or_insert(l); } }
            }
            lwr3.book.tick(a.slot);
            match arbx::feeds::lw3_take(&a.tx.sig) {
                Some(lw) => {
                    lwr3.tx_taken += 1;
                    let fenv = fast.filter(|_| live).map(|f| FireEnv { f, npool, defer, wclock, first_seen: &first_seen, feed_names: &feed_names, held: &held, log: &log, rpc, mtx: &mtx, user });
                    let cx = lr1ctl::TrigCx { a: &a, idx: x.index, j: 0, sig: &sig, fbps: 0, cbps: 0, toks: &toks, near: near.as_ref(), skip_clients: skip_clients.as_deref(),
                        max_inflight, pslive: pslive.as_ref(), allow_holder, path, t_loop, env: fenv.as_ref() };
                    lwr3ctl::on_tx(&mut lwr3, &lw, &cx, &mut open, &mut pend, &log, &mut rtwin)
                }
                None => { if !x.trades.is_empty() { lwr3.tx_missing += 1; } Vec::new() }
            }
        } else { Vec::new() };
        // trades
        for (j, e) in x.trades.iter().enumerate() {
            // B2 (--dip-defer): the previous trade's held records (a no-op without the flag)
            held.flush(&log);
            // dip24 REGULAR PAPER: the paper positions take every trade (their own book; nothing without --dip-regular paper)
            if let Some(pp) = paper.as_mut() { pp.on_trade(e, a.slot, x.index, a.t_rx, tp, sl, &log); }
            // PRE-SEND SHADOW: the dip counters before this trade (what the reactive bot did on it goes into the shadow's records)
            if presend.is_some() { ps_marks.push([n_dumps, n_env, n_picks, n_fired, m2st.picks]); }
            let user_s = b58(&e.user);
            // dip80: the tape of a token with an open twin pair (one empty-map test while none is open); the twin test wallet's trades (a
            // twin's buy / a pair's sell; one Option test while it is not loaded)
            if !rtwin.pairs.is_empty() { rtwin.tape(&a.tx.sig, &e.mint, a.slot, x.index, j, &e.user, e.buy, e.sol, e.tok, a.t_rx, &log); }
            if rtwin.user().is_some_and(|u| u == e.user) { rtwin.on_trade(&a.tx.sig, &e.mint, e.buy, a.slot, x.index, a.t_rx, e.tok, e.sol, x.fee, &log); }
            // our own trades: buy landed / sell landed
            if e.user == user {
                if let Some(p) = open.get_mut(&e.mint) {
                    if e.buy && p.land.is_none() {
                        // NONCE: the variant that landed is THE buy (its signature for the realized PnL, its one tip as the tips paid)
                        let var = p.adopt(&a.tx.sig);
                        p.land = Some((a.slot, x.index, a.t_rx)); p.tokens = e.tok; p.sol_in = e.sol; p.buy_ok = Some(true);
                        let cost = p.spend + x.fee + p.tips;
                        if let Some(pos) = p.pos.as_mut() { pos.landed(cost, a.slot); }
                        let mut r = reg_kind(with_var(serde_json::json!({"ev": "buy_land", "mint": b58(&e.mint), "sig": sig, "slot": a.slot, "idx": x.index, "t": a.t_rx, "tokens": e.tok, "sol": e.sol,
                            "fee": x.fee, "slots_after_dump": a.slot as i64 - p.dump_slot as i64, "rx_ms_after_dump": (a.t_rx as i64 - p.t_dump_rx as i64) as f64 / 1e6,
                            "vsol": e.vsol, "vtok": e.vtok}), var), p.kind());
                        // dip63: a profile buy's fields, its landed / fill counts (nothing for every other buy)
                        pslive::pssend63::react_land(&e.mint, true, &mut r);
                        log.w(r);
                        // dip62r: a hot live regular fill (its budget; not counted by --max-buys)
                        if p.reg { regctl::REG_LANDED.fetch_add(1, Ordering::SeqCst); reg_emit(reg.on_fill(), &log); }
                        // dip62s: an LR1 fill (its budget; not counted by --max-buys); a probe can never fill: loud, sold by its exit
                        // dip77: an LWR3 fill (its own budget; not counted by --max-buys)
                        // dip118: a CREW fill (its own limits; not counted by --max-buys), asked first
                        if let Some(l) = p.lr1 { if pslive::ps126_crewlive::is_crew(l.id) { pslive::ps126_crewlive::CREW_LANDED.fetch_add(1, Ordering::SeqCst); if let Some(ps) = pslive.as_mut() { ps.crew_lv_fill(&e.mint, a.slot, "exec"); } }
                            else if lwr3ctl::is_lw(l.id) { lwr3ctl::LWR3_LANDED.fetch_add(1, Ordering::SeqCst); lwr3_fill(&mut lwr3, l, &e.mint, a.slot, "exec", &log); }
                            else { lr1ctl::LR1_LANDED.fetch_add(1, Ordering::SeqCst); lr1_fill(&mut lr1, l, &e.mint, a.slot, "exec", &log); } }
                    } else if !e.buy {
                        p.sell_land = Some((a.slot, x.index, a.t_rx, e.sol));
                        log.w(serde_json::json!({"ev": "sell_land", "mint": b58(&e.mint), "sig": sig, "slot": a.slot, "idx": x.index, "t": a.t_rx, "sol": e.sol, "fee": x.fee}));
                    }
                }
            }
            // the tape of a token we hold (who bought / sold around us: the run report's bots before / after)
            if open.contains_key(&e.mint) {
                log.w(serde_json::json!({"ev": "tape", "mint": b58(&e.mint), "sig": sig, "slot": a.slot, "idx": x.index, "j": j, "t": a.t_rx, "user": b58(&e.user),
                    "buy": e.buy, "sol": e.sol, "tok": e.tok, "vsol": e.vsol, "vtok": e.vtok}));
            }
            // dip62s LR1 (nothing while it is off): the paper positions' tape; the create-slot book; a trigger -> the selector, the live checks,
            // the send (probe / live, the regular live buy path), the paper, its records
            if lr1.on() {
                lr1.paper.trade(&e.mint, a.slot, x.index as u32, j as u32, e.buy, lr1.book.ours.contains(&e.user), e.sol, e.vsol, e.vtok);
                let freq = lr1.freq.as_ref().map(|f| &f.set);
                let bot = |u: &Pk| freq.is_some_and(|s| s.contains(u));
                // dip71: the mid family's book (a token's later life; light state) when "lr1_family" is "mid"; else dip62s's create-slot book
                let trig = if lr1.book.is_mid() { lr1.book.trade_mid(&e.mint, a.slot, x.index as u32, j as u32, e.user, e.buy, e.sol, e.tok, e.vsol, e.vtok, a.t_rx) }
                    else { lr1.book.trade(&e.mint, a.slot, x.index as u32, j as u32, e.user, e.buy, e.sol, e.tok, e.vsol, e.vtok, &bot) };
                // dip77: LWR3 would fire on this mint in this tx: LR1 stands down (counted)
                let trig = match trig { Some(t) if lw_won.contains(&t.mint) => { lr1.skip("lwr3_won"); None } t => t };
                if let Some(t) = trig {
                    let fenv = fast.filter(|_| live).map(|f| FireEnv { f, npool, defer, wclock, first_seen: &first_seen, feed_names: &feed_names, held: &held, log: &log, rpc, mtx: &mtx, user });
                    let cx = lr1ctl::TrigCx { a: &a, idx: x.index, j, sig: &sig, fbps: e.fbps, cbps: e.cbps, toks: &toks, near: near.as_ref(), skip_clients: skip_clients.as_deref(),
                        max_inflight, pslive: pslive.as_ref(), allow_holder, path, t_loop, env: fenv.as_ref() };
                    lr1ctl::on_trigger(&mut lr1, t, &cx, &mut open, &mut pend, &log);
                }
            }
            let Some(tk) = toks.get_mut(&e.mint) else { continue };
            let t = T { s: a.slot, i: x.index as u32, j: j as i32, sig: sig.clone(), user: user_s, buy: e.buy, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok,
                        fbps: e.fbps as u32, cbps: e.cbps as u32, syn: false };
            let dump_k = tk.book.push(t, &targets, max_age_s, &ss);
            // M2: this trade for the M2 state (a non-dump trade is applied after the exit check below, a dump trade by M2Dump)
            let m2t = m2.as_ref().map(|_| arbx::dip_model::Tr { s: a.slot, i: x.index as u32, j: j as i32, buy: e.buy, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok, user: e.user });
            // exits on this token's newest price
            if let Some(p) = open.get_mut(&e.mint) {
                if p.land.is_some() && p.exit.is_none() && e.user != user {
                    let fr = (e.fbps + e.cbps).max(1) as f64 / 1e4;
                    let so = di_sell_out(e.vsol, e.vtok, p.tokens) as f64 * (1.0 - fr) / 1e9;
                    let val = (so - TXC) / (p.spend as f64 / 1e9 + TXC);
                    let why = if val >= 1.0 + tp { Some("take-profit") } else if val <= 1.0 - sl { Some("stop-loss") } else { None };
                    if let Some(why) = why { trigger_exit(p, why, a.slot, val, a.t_rx, &log, &key_arc, user, rpc, path, &mtx); }
                }
            }
            // M2 extra dump: a big sell the IMIT1 rules skip only because an earlier big sell of this slot was the dump event
            let extra_k = match (dump_k, m2t.as_ref()) { (None, Some(t2)) if m2_extra && !e.buy && e.sol >= arbx::dip::MIN_SELL => tk.book.later_in_slot((t2.s, t2.i, t2.j), max_age_s), _ => None };
            if let (None, None, Some(t2), Some(b)) = (dump_k, extra_k, m2t.as_ref(), m2.as_ref()) { if let Some(mt) = m2toks.get_mut(&e.mint) { mt.push(t2, &b.sets); } }
            let Some(k) = dump_k.or(extra_k) else { continue };
            n_dumps += 1;
            let t_d0 = arbx::feeds::clock::now_ns();
            let d = tk.book.dump(&b58(&e.mint), k, &model, &cohort, &ss);
            let t_d1 = arbx::feeds::clock::now_ns();
            // M2 at this dump: gate = the dump trade enters the M2 state and (in the envelope) is scored NOW, before the decision;
            // shadow = when this trade's iteration ends (M2Dump's drop), i.e. after the IMIT1 decision and any send
            let mut m2d = match (m2.as_ref(), m2t) {
                (Some(b), Some(t2)) => Some(M2Dump::new(b, m2toks.get_mut(&e.mint), t2, d.env_ok, m2_gate, m2_min, extra_k.is_some(), &log, &mut m2st).held(defer.then_some(&held))),
                _ => None,
            };
            if !d.env_ok {
                // SHRED FIRE (dip14): the executed decision (no pick: out of the envelope) for the parity record
                if let Some(sf) = shred.as_mut() { sf.exec_dump(&a.tx.sig, &e.mint, &tk.book.tr[k], x.index, false, a.t_rx, &log); }
                continue;
            }
            n_env += 1;
            let (thr_t, spend_p) = if tk.dev { (thr_dev, dev_spend) } else { (thr, spend) };
            let pass = d.launch_ok && d.score >= thr_t;
            // M2 gate: the M2 score decides for tokens off the dev list (dev-list tokens keep their IMIT1 tier: PORT.md); IMIT1 never
            // picks an M2 extra dump (it is no IMIT1 dump event)
            let pass = match m2d.as_ref() { Some(g) if g.gate && !tk.dev => d.launch_ok && g.pick(), _ => pass && extra_k.is_none() };
            // SHRED FIRE (dip14): the parity record of a dump decided on its shred sighting; one already bought then is not bought again
            let shred_fired = match shred.as_mut() { Some(sf) => sf.exec_dump(&a.tx.sig, &e.mint, &tk.book.tr[k], x.index, pass, a.t_rx, &log), None => false };
            if shred_fired { if let Some(p) = open.get_mut(&e.mint) { if p.dump_idx == u64::MAX && p.dump_sig == sig { p.dump_idx = x.index; } } }
            let tr = &tk.book.tr[k];
            let dump_rec = serde_json::json!({"ev": "dump", "mint": b58(&e.mint), "sig": sig, "slot": a.slot, "idx": x.index, "t": a.t_rx, "age": d.age, "sell": d.feats[1],
                "drop_pct": d.feats[2], "score": d.score, "thr": thr_t, "pass": pass, "launch_ok": d.launch_ok, "vsol": tr.vsol, "vtok": tr.vtok, "dev": tk.dev});
            match m2d.as_mut() {
                Some(g) => g.record(dump_rec, d.launch_ok && d.score >= thr_t && extra_k.is_none(), d.score, d.age, d.feats[1], d.feats[2], d.launch_ok, tk.dev),
                None => { pslive::psh2::note_rec(&dump_rec, None); held.w(&log, dump_rec) }
            }
            if probe_n > 0 {
                held.flush(&log);
                if live && probes_fired < probe_n && d.launch_ok && last_probe.is_none_or(|t| t.elapsed() >= probe_gap) && !DIP_NO_FIRE.load(Ordering::Relaxed) {
                    let ok_kind = tk.launch.as_ref().is_some_and(|l| l.is_create_v2 && (l.is_vanilla() || (allow_holder && l.is_holder_reward && !l.is_mayhem && !l.is_cashback && l.creator_fee_bps == 0)));
                    let lead_ok = near.as_ref().is_none_or(|n| n.contains(&lat::buy_paths(path, ALSO_PATH.get(), Some(a.slot)).1.leader));
                    // dip14: --dip-probe-clients = only on these leader clients (e.g. only Jito, only Harmonic)
                    let client_ok = probe_clients.as_ref().is_none_or(|l| shredfire::client_in(l, &lat::buy_paths(path, ALSO_PATH.get(), Some(a.slot)).1.client));
                    if let (true, true, true, Some(launch), Some(f)) = (ok_kind, lead_ok, client_ok, tk.launch.clone(), fast) {
                        let t0 = arbx::feeds::clock::now_ns();
                        let cr = [a.t_rx, a.t_decoded, t0, t0, t0, t0];
                        let force = if probe_paths.is_empty() { None } else {
                            let name = &probe_paths[(probes_fired as usize) % probe_paths.len()];
                            f.fps.iter().find(|fp| &fp.path.name == name).map(|fp| vec![fp.path.clone()])
                        };
                        let force2 = if probe_tipless { force.clone() } else { None };
                        // dip16 B4 (--dip-probe-nonce on|ab): this probe's arm; on the nonce arm a READY nonce of the pool -> the probe is a
                        // buy's durable-nonce variant on the same route (still min_out = MAX). Off (dip15): never
                        let arm = probe_nonce.arm(probes_fired, probe_paths.len());
                        let lease = if arm { npool.and_then(|np| np.take()) } else { None };
                        let mut nonce_fb: Option<String> = if arm && lease.is_none() { Some("no nonce account ready".into()) } else { None };
                        let nprep = match &lease {
                            Some(l) => {
                                let (mut fan, mut meta) = lat::buy_paths(path, ALSO_PATH.get(), Some(a.slot));
                                if let Some(v) = force.clone().filter(|v| !v.is_empty()) {
                                    meta.route = format!("forced:{}", v.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join("+"));
                                    fan = v;
                                }
                                meta.route.push_str(":nonce");
                                match f.prepare_nonce_route(&launch, a.slot, u64::MAX, cr, None, (l.key, l.value), fan, meta, tk.keys) { Ok(p) => Some(p), Err(err) => { nonce_fb = Some(format!("{err:#}")); None } }
                            }
                            None => None,
                        };
                        if nprep.is_none() { if let (Some(np), Some(l)) = (npool, lease.as_ref()) { np.give_back(l); } }
                        // dip16 C5 (--dip-probe-lock-only on): a lock-only probe (succeeds; write-locks the curve accounts); else dip15's
                        let prep_r = match nprep {
                            Some(p) => Ok(p),
                            None if lock_only => f.prepare_lock_probe(&launch, a.slot, cr, force, lock_cu, false),
                            None => f.prepare_on(&launch, a.slot, u64::MAX, cr, force, None),
                        };
                        match prep_r {
                            Ok(mut prep) => {
                                let rec = f.fire(&mut prep);
                                let t_fire = arbx::feeds::clock::now_ns();
                                // D3 (--dip-probe-tipless on): the same can't-fill buy WITHOUT any tip through the same one path, right after
                                // (dip16 C5: the same lock-only probe without its tip)
                                let twin = if probe_tipless {
                                    match if lock_only { f.prepare_lock_probe(&launch, a.slot, cr, force2, lock_cu, true) } else { f.prepare_on_x(&launch, a.slot, u64::MAX, cr, force2, None, true) } {
                                        Ok(mut p2) => { let r2 = f.fire(&mut p2); Some(Ok((p2, r2, arbx::feeds::clock::now_ns()))) }
                                        Err(err) => Some(Err(format!("{err:#}"))),
                                    }
                                } else { None };
                                // B4: a nonce probe's account is out of rotation until its value changes, as a buy's
                                if let (Some(np), Some(l)) = (npool, lease.as_ref()) { if prep.nonce.is_some() { np.fired(l, prep.deadline); } }
                                probes_fired += 1; last_probe = Some(Instant::now());
                                if probes_fired >= probe_n { probe_done_at = Some(Instant::now()); }
                                probe_sigs.insert(prep.sig, (b58(&e.mint), a.t_rx));
                                // B4: a nonce probe's other variants (one per tip family of an unforced route; at most one can land)
                                let more: Vec<[u8; 64]> = prep.variants().into_iter().map(|v| v.1).filter(|s| *s != prep.sig).collect();
                                for s in &more { probe_sigs.insert(*s, (b58(&e.mint), a.t_rx)); }
                                // C4 (--window-clock): the dump's window clock at the decision and first write; C3 (--log-route-headers): the write tag
                                let t_first = first_seen.get(&u64::from_be_bytes(a.tx.sig[..8].try_into().unwrap())).map(|x| x.0);
                                let win = wclock.then(|| speed16::window_json(a.slot, t_first, a.t_rx, Some(t0), speed16::first_write_rt(&rec.w), &feed_names));
                                let tag = if speed16::route_on() { prep.id } else { 0 };
                                pend.push(Pend { kind: "probe", mint: b58(&e.mint), buy_sig: prep.meta.sig.clone(), dump_sig_b: a.tx.sig, buy_sig_b: prep.sig, t_dump_rx: a.t_rx, t_fire,
                                                 due: Instant::now() + Duration::from_secs(2), more, via: "", win: win.clone(), tag });
                                let mut pj = serde_json::json!({"ev": "probe", "n": probes_fired, "mint": b58(&e.mint), "dump_sig": sig, "slot": a.slot, "idx": x.index, "t_dump_rx": a.t_rx,
                                    "t_fire": t_fire, "decision_us": (t_fire as i64 - a.t_rx as i64) as f64 / 1e3, "buy_sig": prep.meta.sig, "route": prep.meta.route,
                                    "leader": prep.meta.leader, "client": prep.meta.client, "tips": prep.meta.tips, "score": d.score, "deadline": prep.deadline,
                                    "writes": rec.w.iter().map(|(n, k, a0, a1, st)| serde_json::json!({"path": n, "kind": k, "t0": a0, "t1": a1, "st": st})).collect::<Vec<_>>()});
                                // the fast path's tag (its FAST-ACK lines in the .log carry it: the relay's answer per copy), with --dip-clock2 (dip16: or C3)
                                if clock2 || tag != 0 { pj["tag"] = serde_json::json!(prep.id); }
                                // dip16 (each only with its flag)
                                if let Some(w) = &win { pj["win"] = w.clone(); }
                                if probe_nonce != speed16::ProbeNonce::Off {
                                    pj["nonce_arm"] = serde_json::json!(if prep.nonce.is_some() { "nonce" } else { "blockhash" });
                                    if let Some(n) = &prep.nonce {
                                        pj["nonce"] = serde_json::json!({"acct": b58(&n.acct), "value": b58(&n.value), "variants": prep.variants().iter().map(|v| serde_json::json!({"sig": v.0, "tip": v.2, "paths": v.4})).collect::<Vec<_>>()});
                                    }
                                    if let Some(why) = &nonce_fb { pj["nonce_fallback"] = serde_json::json!(why); }
                                }
                                if lock_only { pj["lock_only"] = serde_json::json!({"cu": lock_cu}); }
                                match twin {
                                    Some(Ok((p2, r2, t2))) => {
                                        if clock2 || tag != 0 { pj["tipless_tag"] = serde_json::json!(p2.id); }
                                        probe_sigs.insert(p2.sig, (b58(&e.mint), a.t_rx));
                                        let win2 = wclock.then(|| speed16::window_json(a.slot, t_first, a.t_rx, Some(t0), speed16::first_write_rt(&r2.w), &feed_names));
                                        pend.push(Pend { kind: "probe_tipless", mint: b58(&e.mint), buy_sig: p2.meta.sig.clone(), dump_sig_b: a.tx.sig, buy_sig_b: p2.sig, t_dump_rx: a.t_rx,
                                                         t_fire: t2, due: Instant::now() + Duration::from_secs(2), more: Vec::new(), via: "", win: win2, tag: if tag != 0 { p2.id } else { 0 } });
                                        pj["tipless"] = serde_json::json!({"buy_sig": p2.meta.sig, "tips": p2.meta.tips, "t_fire": t2, "route": p2.meta.route,
                                            "writes": r2.w.iter().map(|(n, k, a0, a1, st)| serde_json::json!({"path": n, "kind": k, "t0": a0, "t1": a1, "st": st})).collect::<Vec<_>>()});
                                    }
                                    Some(Err(e2)) => { pj["tipless"] = serde_json::json!({"error": e2}); }
                                    None => {}
                                }
                                log.w(pj);
                                eprintln!("  DIP PROBE #{probes_fired} {} | route {} leader {} ({}) | {}{}{}", b58(&e.mint), prep.meta.route, &prep.meta.leader[..8.min(prep.meta.leader.len())], prep.meta.client,
                                    prep.meta.sig, if probe_tipless { " + tipless twin" } else { "" }, match (&prep.nonce, &nonce_fb) { (Some(n), _) => format!(" | nonce {}", &b58(&n.acct)[..8]), (None, Some(w)) => format!(" | NONCE-FALLBACK: {w}"), _ => String::new() });
                            }
                            Err(err) => eprintln!("  DIP probe prepare {} failed: {err:#}", b58(&e.mint)),
                        }
                    }
                }
                continue;
            }
            if !pass { continue; }
            n_picks += 1;
            // the launch kind (create_v2 flags) goes with every pick / skip: the run report splits results by it
            let kind = tk.launch.as_ref().map(|l| serde_json::json!({"v2": l.is_create_v2, "mayhem": l.is_mayhem, "cashback": l.is_cashback, "holder": l.is_holder_reward, "cfee_bps": l.creator_fee_bps}));
            let skip = |why: &'static str, sk: &mut HashMap<&'static str, u64>| { *sk.entry(why).or_default() += 1; held.w(&log, serde_json::json!({"ev": "pick_skip", "mint": b58(&e.mint), "sig": sig, "why": why, "kind": kind})); };
            // dip24 REGULAR OFF: no regular pick is sent or paper-traded (the dump record above is written as before)
            if regular == Regular::Off { skip("regular_off", &mut skipped); continue; }
            // dip62r: "regular": "off" in a run started paper = the same (no paper, no real pick)
            if reg.off() { skip("regular_off", &mut skipped); continue; }
            if shred_fired { skip("shred_fired", &mut skipped); continue; }
            if tk.last_pick_slot.is_some_and(|s| a.slot < s + spacing) { skip("spacing", &mut skipped); continue; }
            tk.last_pick_slot = Some(a.slot);
            let Some(launch) = tk.launch.clone() else { skip("no_launch_accounts", &mut skipped); continue };
            // our buy / sell build the TOKEN-2022 accounts of a create_v2 token: a legacy `create` (SPL Token) would fail on chain
            if !launch.is_create_v2 { skip("legacy_create", &mut skipped); continue; }
            // vanilla only until the sell is verified on each kind; mayhem never passes the study's launch filter anyway.
            // --dip-allow-holder: holder-reward tokens too (10-24: --sim-roundtrip buy+sell as our wallet OK on 2 of them, same
            // Token-2022 extensions as vanilla; ~half of all picks). Cashback / creator-fee tokens stay skipped (unverified).
            let holder_ok = allow_holder && launch.is_holder_reward && !launch.is_mayhem && !launch.is_cashback && launch.creator_fee_bps == 0;
            if !launch.is_vanilla() && !holder_ok { skip("non_vanilla", &mut skipped); continue; }
            // the guard: tokens our spend buys on the post-dump curve, divided by --dip-guard
            let fr = (tr.fbps + tr.cbps).max(1) as f64 / 1e4;
            let xin = (spend_p as f64 / (1.0 + fr)) as u128;
            let q = (tr.vtok as u128 * xin / (tr.vsol as u128 + xin)) as f64;
            let min_out = ((q / guard).floor() as u64).max(1);
            let (fan, meta) = lat::buy_paths(path, ALSO_PATH.get(), Some(a.slot));
            if near.as_ref().is_some_and(|n| !n.contains(&meta.leader)) { skip("far_leader", &mut skipped); continue; }
            // C1 (--dip-skip-clients, dip14): never on these leader clients
            if skip_clients.as_ref().is_some_and(|l| shredfire::client_in(l, &meta.client)) { skip("skip_client", &mut skipped); continue; }
            let mut pick_j = serde_json::json!({"ev": "pick", "mint": b58(&e.mint), "sig": sig, "slot": a.slot, "idx": x.index, "t": a.t_rx, "score": d.score, "age": d.age,
                "min_out": min_out, "route": meta.route, "leader": meta.leader, "client": meta.client, "paths": fan.iter().map(|p| p.name.clone()).collect::<Vec<_>>(),
                "kind": kind, "feats": d.feats.to_vec(), "dev": tk.dev, "spend": spend_p});
            // dip16 C4 (--window-clock): the window clock of a SHADOW pick (nothing is sent); live, the fire record carries it (computed
            // after the writes: nothing more before them)
            if wclock && !live {
                let t_first = first_seen.get(&u64::from_be_bytes(a.tx.sig[..8].try_into().unwrap())).map(|x| x.0);
                pick_j["win"] = speed16::window_json(a.slot, t_first, a.t_rx, Some(arbx::feeds::clock::now_ns()), None, &feed_names);
            }
            held.w(&log, pick_j);
            if !live { continue; }
            // dip24 REGULAR PAPER: the live checks below in the same order (one position per token and --max-inflight on the PAPER book; the
            // pre-send blocks, pauses and balance as live), then a paper position: NOTHING is prepared or sent
            // dip62r: Some((size, min out)) = the pick goes on to the live buy under the "regular" hot key
            let mut hot: Option<(u64, u64)> = None;
            if let Some(pp) = paper.as_mut() {
                if DIP_NO_FIRE.load(Ordering::Relaxed) { skip("no_new_buys", &mut skipped); continue; }
                if pp.has(&e.mint) { skip("open_on_token", &mut skipped); continue; }
                if pp.open_count() >= max_inflight { skip("max_open", &mut skipped); continue; }
                if let Some(why) = pslive.as_ref().and_then(|p| p.blocks_reactive(&e.mint)) { skip(why, &mut skipped); continue; }
                if KS_PAUSE.load(Ordering::Relaxed) || FIRE_PAUSE.load(Ordering::Relaxed) { skip("paused", &mut skipped); continue; }
                let bal = ACCT.bal.load(Ordering::SeqCst);
                if bal > 0 && bal < spend_p + 30_000_000 + ACCT.reserved.load(Ordering::SeqCst) { skip("balance", &mut skipped); continue; }
                held.flush(&log);
                let tips = if npool.is_some() { fan.iter().map(|p| p.tip_lamports_cfg()).max().unwrap_or(0) } else { fan.iter().map(|p| p.tip_lamports_cfg()).sum() };
                pp.pick(e.mint, &sig, a.slot, x.index, a.t_rx, tr.vsol, tr.vtok, fr, spend_p, min_out, tips, tk.dev, d.score, &meta.route, &log);
                // dip62r: "regular": "live" -> this pick is ALSO sent through the regular live buy below at "regular_size" (paper: ends here)
                if !reg.live() { continue; }
                let rs = reg.size;
                let rq = (tr.vtok as u128 * (rs as f64 / (1.0 + fr)) as u128 / (tr.vsol as u128 + (rs as f64 / (1.0 + fr)) as u128)) as f64;
                let r_min = ((rq / guard).floor() as u64).max(1);
                // the live checks of the --dip-regular live path on the REAL book, then the arm's own: the blocklist (dumper / listed holder /
                // launcher, the pre-send arms' rule), a fill budget with buys still in flight
                let reg_inflight = open.values().filter(|p| p.reg && p.land.is_none()).count() as u64;
                let why: Option<&'static str> = if open.contains_key(&e.mint) { Some("open_on_token") }
                    else if open.len() >= max_inflight { Some("max_open") }
                    else if let Some(w) = pslive.as_ref().and_then(|p| p.blocks_reactive(&e.mint)) { Some(w) }
                    else if let Some(w) = pslive.as_ref().and_then(|p| p.reg_blocks_more(&e.mint)) { Some(w) }
                    else if pslive.as_ref().is_some_and(|p| p.reg_blocklisted(&e.mint, &e.user)) { Some("regular_blocklist") }
                    else if bal > 0 && bal < rs + 30_000_000 + ACCT.reserved.load(Ordering::SeqCst) { Some("balance") }
                    else if reg.fills + reg_inflight >= reg.max_fills { Some("regular_fills_pending") }
                    else if rs > cap_lamports { Some("regular_size_cap") }
                    else { None };
                if let Some(w) = why {
                    reg.skip(w);
                    log.w(serde_json::json!({"ev": "regular_live_skip", "kind": "reg", "mint": b58(&e.mint), "dump_sig": sig, "why": w, "size": rs, "t": a.t_rx}));
                    continue;
                }
                reg.sent += 1;
                hot = Some((rs, r_min));
            }
            if hot.is_none() {
            if DIP_NO_FIRE.load(Ordering::Relaxed) { skip("no_new_buys", &mut skipped); continue; }
            if open.contains_key(&e.mint) { skip("open_on_token", &mut skipped); continue; }
            if open.len() >= max_inflight { skip("max_open", &mut skipped); continue; }
            // PRE-SEND LIVE: a pre-send position on this token (or any, one position per server) / attempts armed or in flight on it
            if let Some(why) = pslive.as_ref().and_then(|p| p.blocks_reactive(&e.mint)) { skip(why, &mut skipped); continue; }
            if KS_PAUSE.load(Ordering::Relaxed) || FIRE_PAUSE.load(Ordering::Relaxed) { skip("paused", &mut skipped); continue; }
            let bal = ACCT.bal.load(Ordering::SeqCst);
            if bal > 0 && bal < spend_p + 30_000_000 + ACCT.reserved.load(Ordering::SeqCst) { skip("balance", &mut skipped); continue; }
            // dip24: only a LIVE regular mode reaches the fire (paper / off end above; this guard makes it structural)
            if regular != Regular::Live { skip("regular_not_live", &mut skipped); continue; }
            }
            // dip62r: a hot live regular buy: its size and guard (every other buy: as before)
            let (spend_p, min_out) = hot.unwrap_or((spend_p, min_out));
            // FIRE (dip62s: this code moved unchanged into fire_exec, which the LR1 arm's live and probe buys use too)
            let fenv = FireEnv { f: fast.expect("checked above"), npool, defer, wclock, first_seen: &first_seen, feed_names: &feed_names, held: &held, log: &log, rpc, mtx: &mtx, user };
            let rq = FireReq { a: &a, idx: x.index, mint: e.mint, launch, sig: &sig, min_out, spend: spend_p, fan, meta, keys: tk.keys, lat: [t_loop, t_d0, t_d1], score: d.score,
                vsol: tr.vsol, vtok: tr.vtok, dev: tk.dev, reg: hot.is_some(), lr1: None, line: FireLine::Dump { age: d.age, sell: d.feats[1], drop: d.feats[2] }, twin: None };
            if fire_exec(&fenv, rq, &mut open, &mut pend).is_err() { skip("prepare_failed", &mut skipped); continue; }
            n_fired += 1;
        }
        // B2 (--dip-defer): the last trade's held records; SHRED FIRE: a shred-decided dump of this tx the executed path found no dump in
        held.flush(&log);
        if let Some(sf) = shred.as_mut() { sf.exec_tx_done(&a.tx.sig, a.t_rx, &log); }
        // dip62s LR1: the paper results due, the book pruned (nothing while it is off)
        if lr1.on() { lr1_tick(&mut lr1, slot_now, &log); }
        time_exits(&mut open, slot_now, hold, &log, &key_arc, user, rpc, path, &mtx);
        // PRE-SEND LIVE: this tx's creates / trades (after every IMIT1 decision, send and exit of it): triggers, the windows' prices,
        // our fills, its positions' exits
        if let Some(p) = pslive.as_mut() {
            p.reactive_open(open.len());
            p.on_exec(&a, &x, slot_now, |m| toks.get(m).and_then(|t| t.launch.clone()), &|m| open.contains_key(m), Some(&first_seen));
        }
        // PRE-SEND SHADOW: this tx's creates and trades go in only now, after every IMIT1 decision, send and exit of the tx
        if let Some(ps) = presend.as_mut() {
            let t0 = Instant::now();
            ps_marks.push([n_dumps, n_env, n_picks, n_fired, m2st.picks]);
            presend_tx_live(ps, a.slot, slot_now, &x, &a.tx.sig, a.t_rx, &ps_marks, &log, pslive.as_mut());
            // dip30: the wide shadow, the same tx with the same marks (log only)
            if let Some(wd) = presend_wide.as_mut() { wd.tx(a.slot, slot_now, &x, &a.tx.sig, a.t_rx, &ps_marks, &log); }
            ps_marks.clear();
            ps_time.add(t0.elapsed().as_secs_f64() * 1e6, x.trades.len());
        }
        // dip24 (each only when on), after every live decision, send and record of this tx: the paper positions' clock; the observatory's
        // message (an Arc clone and a try_send into its bounded channel: a full channel drops and counts, never waits)
        if let Some(pp) = paper.as_mut() { pp.tick(slot_now, a.t_rx, hold, &log); }
        if let Some(o) = obs.as_ref() { o.feeder.exec(&a, &x); }
    }
    eprintln!("=== DIP DONE: dumps {n_dumps} in-envelope {n_env} picks {n_picks} fired {n_fired} closed {n_closed} landed buys {} realized {:+.6} SOL skipped {:?}",
        ACCT.landed_buys.load(Ordering::SeqCst), ACCT.realized.load(Ordering::SeqCst) as f64 / 1e9, skipped);
    if let Some(np) = npool { eprintln!("=== DIP NONCE: {}", np.line()); }
    if m2.is_some() { eprintln!("=== DIP M2:{}", m2st.line(m2_gate)); }
    // PRE-SEND SHADOW: what is buffered is processed; windows still open get a "run_end" disarm
    if let Some(ps) = presend.as_mut() {
        ps.finish();
        // dip20 QUIET: what it would have decided goes into the shadow's last records too (nothing without it)
        let mut evs = ps.drain();
        if let Some(p) = pslive.as_mut() { p.annotate_shadow(&mut evs); }
        for ev in evs {
            // PRE-SEND LIVE: the shadow's last triggers for the parity
            if ev.rec["ev"] == "presend_arm" { if let Some(p) = pslive.as_mut() { p.on_shadow_arm(&ev.rec); } }
            // dip34 CR-EARNBACK (log-only): the shadow's last exits credit too (before the state is saved)
            if let Some(p) = pslive.as_mut() { p.on_shadow_rec(&ev.rec); }
            log.w(ev.rec);
        }
        eprintln!("=== DIP PRESEND:{}{}", ps.line(), ps_time.line());
        if let Some(wd) = presend_wide.as_mut() { wd.finish(&log); eprintln!("=== DIP PRESEND{}", wd.line()); }
    }
    // PRE-SEND LIVE: the sender stops; unresolved attempts resolved, the records written, the totals for run_end
    let mut ps_live_end = pslive.as_mut().map(|p| p.finish(slot_now, Some(&first_seen)));
    // dip19 (fix 4): every mint pre-send filled / found holding / left open gets a confirmed read: a balance is sold now (the drain), an
    // empty account closed; what is still held is HELD-AT-EXIT (Telegram, --sell-held). Nothing of this without --presend-live
    if let Some(p) = pslive.as_mut() {
        let e = p.end_drain().await;
        if let Some(j) = ps_live_end.as_mut() { j["end_check"] = e; }
    }
    // let the realized-PnL readers finish (chain reads of the last trades)
    for _ in 0..40 { if REALIZED_INFLIGHT.load(Ordering::SeqCst) == 0 { break; } tokio::time::sleep(Duration::from_millis(500)).await; }
    // dip26 RE-ARM: the pre-send realized P&L split into T2 and re-arm positions, now that the lookups are in (only with the re-arm on)
    if let (Some(p), Some(j)) = (pslive.as_ref(), ps_live_end.as_mut()) {
        if let Some(s) = p.rearm_split() {
            eprintln!("=== DIP PRESEND LIVE REALIZED by kind: T2 {:+.6} SOL ({} positions), re-arm {:+.6} SOL ({} positions)", s["t2"]["pnl"].as_i64().unwrap_or(0) as f64 / 1e9,
                s["t2"]["n"], s["rearm"]["pnl"].as_i64().unwrap_or(0) as f64 / 1e9, s["rearm"]["n"]);
            j["realized_split"] = s;
        }
    }
    // dip37 FEE A/B: the realized P&L per fee arm (x leader group), now that the lookups are in, and the per-arm summary line (only with it on)
    if let (Some(p), Some(j)) = (pslive.as_ref(), ps_live_end.as_mut()) {
        if let Some((rz, line)) = p.fee_ab_end() {
            eprintln!("{line}");
            j["fee_ab"]["realized"] = rz;
        }
    }
    let mut re = serde_json::json!({"ev": "run_end", "t": arbx::feeds::clock::now_ns(), "dumps": n_dumps, "in_envelope": n_env, "picks": n_picks, "fired": n_fired, "closed": n_closed,
        "landed_buys": ACCT.landed_buys.load(Ordering::SeqCst), "realized": ACCT.realized.load(Ordering::SeqCst), "skipped": skipped});
    if let Some(np) = npool {
        re["nonce"] = serde_json::json!({"used": np.taken.load(Ordering::Relaxed), "fallbacks": np.fallbacks.load(Ordering::Relaxed), "advanced": np.advanced.load(Ordering::Relaxed),
            "reused": np.reused.load(Ordering::Relaxed)});
    }
    if m2.is_some() {
        let (p50, p99) = m2st.pct();
        re["m2"] = serde_json::json!({"mode": if m2_gate { "gate" } else { "shadow" }, "min": m2_min, "scored": m2st.scored, "picks": m2st.picks, "imit_also": m2st.both,
            "skipped": m2st.skipped, "us_p50": p50, "us_p99": p99});
    }
    if let Some(ps) = &presend { let mut j = ps.stats_json(); j["timing"] = ps_time.json(); re["presend"] = j; }
    if let Some(j) = ps_live_end { re["presend_live"] = j; }
    // dip63 part 3: PF1's totals (only once a PF1 key was in the control file)
    if let Some(j) = pslive.as_ref().and_then(|p| p.pf1_json()) { re["pf1"] = j; }
    if let Some(sf) = shred.as_ref() { re["shred"] = sf.json(); eprintln!("=== DIP SHRED:{}", sf.line()); }
    // dip24: why the run stopped first; the paper book's totals; the observatory's last records and totals (each only when on)
    re["stop_why"] = DIP_STOP_WHY.get().copied().unwrap_or("feeds_closed").into();
    if let Some(pp) = paper.as_mut() { pp.finish(&log); re["regular_paper"] = pp.json(); eprintln!("=== DIP{}", pp.line()); }
    if regular != Regular::Live { re["regular"] = regular.as_str().into(); }
    // dip62r (only once a regular key was in the control file)
    if let Some(j) = reg.json() { re["regular_live"] = j; eprintln!("=== DIP{}", reg.line()); }
    // dip62s (only once an LR1 key was in the control file)
    if let Some(j) = lr1.json() { re["lr1"] = j; eprintln!("=== DIP{}", lr1.line()); }
    // dip77: LWR3's part (only once an "lwr3*" key was in the control file)
    if let Some(j) = lwr3.json() { re["dip77_lwr3"] = j; eprintln!("=== DIP{}", lwr3.line()); }
    // dip80: the twin test's part (only once an "rtwin*" key was in the control file)
    if let Some(j) = rtwin.json() { re["dip80_rtwin"] = j; eprintln!("=== DIP{}", rtwin.line()); }
    // dip63 (only once a send key was in the control file or the profile file had profiles)
    if let Some(j) = sendc.json() { re["send_profiles"] = j; eprintln!("=== DIP{}", sendc.line()); }
    if PL_ON.load(Ordering::Relaxed) { re["profit_lock"] = serde_json::json!({"peak": PL_PEAK.load(Ordering::Relaxed), "floor": PL_FLOOR.load(Ordering::Relaxed)}); }
    if let Some(o) = obs.as_mut() { let j = o.finish(Duration::from_secs(15)); eprintln!("=== DIP OBSERVATORY: {j}"); re["obs"] = j; }
    log.w(re);
    feed_stop.store(true, Ordering::SeqCst);    // every position is closed: the feeds may stop now
    if live { tg::raise(arbx::alerts::Level::Info, "dip_end", "end", "🏁", "DIP RUN END", arbx::alerts::format::Body::new().kv("trades", ACCT.landed_buys.load(Ordering::SeqCst).to_string()).kv("realized", sol_str(ACCT.realized.load(Ordering::SeqCst))), false); }
    Ok(())
}

/// a fire / probe waiting for its timing record (the PoH positions arrive with the shreds, a little after the landing)
/// NONCE: `more` = the buy's other variants' signatures (empty: one tx)
/// dip14: `via` = "shred" for a buy fired on the dump's shred sighting ("" otherwise: the record is dip13's)
/// dip16: `win` = C4's window clock of the fire (--window-clock; None: off), `tag` = its write tag for C3's answers (--log-route-headers;
/// 0: off). Both None / 0: the timing record is dip15's
struct Pend { kind: &'static str, mint: String, buy_sig: String, dump_sig_b: [u8; 64], buy_sig_b: [u8; 64], t_dump_rx: u64, t_fire: u64, due: Instant, more: Vec<[u8; 64]>,
              via: &'static str, win: Option<serde_json::Value>, tag: u64 }

/// feed lag of the trigger (first sighting on any feed -> the executed feed), our reaction (first sighting -> fire), fire -> our tx
/// seen back on a feed, and the landing delay on the LEADER'S clock (PoH: our tx's position minus the dump's)
fn timing_rec(p: &Pend, first: &rustc_hash::FxHashMap<u64, (u64, u16)>, names: &[String]) -> serde_json::Value {
    let k8 = |s: &[u8; 64]| u64::from_be_bytes(s[..8].try_into().unwrap());
    let fs = |s: &[u8; 64]| first.get(&k8(s)).map(|&(t, f)| (t, names.get(f as usize).cloned().unwrap_or_else(|| f.to_string())));
    let poh = |s: &[u8; 64]| arbx::feeds::poh_index().get_sig(s).and_then(|(ph, _)| ph.ms().map(|ms| (ph.slot, ms)));
    // NONCE: the variant that was seen (only the landed one can be); without variants the one tx, as before
    let bsig = if p.more.is_empty() { &p.buy_sig_b } else { std::iter::once(&p.buy_sig_b).chain(p.more.iter()).find(|s| fs(s).is_some() || poh(s).is_some()).unwrap_or(&p.buy_sig_b) };
    let (df, bf) = (fs(&p.dump_sig_b), fs(bsig));
    let (dp, bp) = (poh(&p.dump_sig_b), poh(bsig));
    let slot_ms = arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) as f64 / 1000.0;
    let land = match (dp, bp) { (Some((ds, dm)), Some((bs, bm))) => Some((bs as f64 - ds as f64) * slot_ms + (bm - dm)), _ => None };
    let mut j = serde_json::json!({"ev": "timing", "kind": p.kind, "mint": p.mint, "buy_sig": p.buy_sig,
        "dump_first_rx": df.as_ref().map(|x| x.0), "dump_first_feed": df.as_ref().map(|x| x.1.clone()), "dump_exec_rx": p.t_dump_rx,
        "exec_lag_ms": df.as_ref().map(|x| (p.t_dump_rx as i64 - x.0 as i64) as f64 / 1e6),
        "reaction_ms": df.as_ref().map(|x| (p.t_fire as i64 - x.0 as i64) as f64 / 1e6),
        "buy_first_rx": bf.as_ref().map(|x| x.0), "buy_first_feed": bf.as_ref().map(|x| x.1.clone()),
        "fire_to_seen_ms": bf.as_ref().map(|x| (x.0 as i64 - p.t_fire as i64) as f64 / 1e6),
        "dump_poh": dp, "buy_poh": bp, "land_ms_poh": land, "slot_ms": slot_ms});
    if !p.more.is_empty() { j["buy_sig_seen"] = serde_json::json!(bs58::encode(bsig).into_string()); }
    if !p.via.is_empty() { j["via"] = serde_json::json!(p.via); }
    // dip16 C4 (--window-clock): the fire's window clock + when our tx was first seen, in ms since the window start and left in the block
    if let Some(w) = &p.win {
        let mut w = w.clone();
        if let (Some(w0), Some(b)) = (w["w0_rx"].as_u64(), bf.as_ref()) {
            let m = ((b.0 as i64 - w0 as i64) as f64 / 1e3).round() / 1e3;
            w["buy_seen_ms"] = serde_json::json!(m);
            w["left_ms_seen"] = serde_json::json!(((w["deadline_ms"].as_f64().unwrap_or(0.0) - m) * 1e3).round() / 1e3);
        }
        j["win"] = w;
    }
    // dip16 C3 (--log-route-headers): every send path's answer of this fire / probe (HTTP status, ms, Constant-K's route)
    if p.tag != 0 { if let Some(a) = speed16::take_acks(p.tag) { j["acks"] = serde_json::json!(a); } }
    j
}

/// D1 (--dip-clock2, dip14): the timing record + the clocks that still work since Alpenglow (ops/dip/speed/fixes/FIXES.md: the PoH
/// hash count now counts the block position, not time):
///  * both txs' block index (the executed feed; our failed tx's from its side channel) and slot; the slots' real sizes (entries feed)
///  * `pos`: the PoH hash count before the tx / the slot's total = its fraction of the block (the "fixed PoH": a position clock)
///  * land_ms_pos / land_ms_bmix (the real block size) / land_ms_b400 (size 400): slots x slot_ms + the position difference x slot_ms
///  * every feed's own arrival of both txs and the difference (`feeds`), the entries feed's (land_ms_ent)
fn timing_rec2(p: &Pend, first: &rustc_hash::FxHashMap<u64, (u64, u16)>, names: &[String], feed_seen: &rustc_hash::FxHashMap<u64, [u64; 8]>,
               exec_idx: &rustc_hash::FxHashMap<u64, (u64, u64)>, own_idx: &rustc_hash::FxHashMap<u64, (u64, u64)>) -> serde_json::Value {
    let mut j = timing_rec(p, first, names);
    let k8 = |s: &[u8; 64]| u64::from_be_bytes(s[..8].try_into().unwrap());
    // the buy: the variant that was seen (as timing_rec)
    let bsig = j["buy_sig_seen"].as_str().and_then(|s| bs58::decode(s).into_vec().ok()).and_then(|v| <[u8; 64]>::try_from(v).ok()).unwrap_or(p.buy_sig_b);
    let (dk, bk) = (k8(&p.dump_sig_b), k8(&bsig));
    let idx_of = |k: u64| exec_idx.get(&k).or_else(|| own_idx.get(&k)).copied();
    let (di, bi) = (idx_of(dk), idx_of(bk));
    let slot_ms = j["slot_ms"].as_f64().unwrap_or(212.0);
    let pi = arbx::feeds::poh_index();
    let pos = |k: u64| pi.get_full(k).and_then(|(ph, _, _)| pi.slot_total(ph.slot).filter(|t| t.valid && t.hashes > 0).map(|t| (ph.slot, ph.hashes as f64 / t.hashes as f64)));
    let (dp, bp) = (pos(dk), pos(bk));
    let size = |s: u64| pi.slot_total(s).filter(|t| t.valid).map(|t| t.txs);
    // B400: index / max(400, index + 1); Bmix: the real block size when it is above 400 (the study's clocks); the difference is
    // taken in slots + fractions (no absolute ms: f64 keeps sub-µs precision)
    let frac = |i: u64, n: Option<u64>| i as f64 / n.map_or(400, |x| x.max(400)).max(i + 1) as f64;
    let bland = |mix: bool| di.zip(bi).map(|(d, b)| {
        let (nd, nb) = if mix { (size(d.0), size(b.0)) } else { (None, None) };
        ((b.0 as f64 - d.0 as f64) + frac(b.1, nb) - frac(d.1, nd)) * slot_ms
    });
    let mut c = serde_json::json!({"dump_slot": di.map(|x| x.0), "dump_idx": di.map(|x| x.1), "buy_slot": bi.map(|x| x.0), "buy_idx": bi.map(|x| x.1),
        "dump_slot_txs": di.and_then(|x| size(x.0)), "buy_slot_txs": bi.and_then(|x| size(x.0)),
        "dump_pos": dp.map(|x| x.1), "buy_pos": bp.map(|x| x.1),
        "land_ms_pos": dp.zip(bp).map(|(d, b)| (b.0 as f64 - d.0 as f64) * slot_ms + (b.1 - d.1) * slot_ms),
        "land_ms_bmix": bland(true), "land_ms_b400": bland(false)});
    // the entries feed's own arrival of both (its message clock) and every feed's
    let ent = |k: u64| pi.get_full(k).map(|(_, f, t)| (f, t));
    if let (Some((fd, td)), Some((fb, tb))) = (ent(dk), ent(bk)) { if fd == fb { c["land_ms_ent"] = serde_json::json!((tb as i64 - td as i64) as f64 / 1e6); } }
    if let (Some(fd), Some(fb)) = (feed_seen.get(&dk), feed_seen.get(&bk)) {
        let mut m = serde_json::Map::new();
        for (i, n) in names.iter().enumerate().take(8) {
            if fd[i] > 0 && fb[i] > 0 { m.insert(n.clone(), serde_json::json!([fd[i], fb[i], (fb[i] as i64 - fd[i] as i64) as f64 / 1e6])); }
        }
        c["feeds"] = serde_json::Value::Object(m);
    }
    j["clock2"] = c;
    j
}

/// B2 (--dip-defer, dip14): the event loop's dump / pick / pick_skip records of the tx being decided, held until after its sends and
/// then written in the same order (without the flag every record is written at once, as dip13)
struct Held { on: bool, v: std::cell::RefCell<Vec<serde_json::Value>> }

impl Held {
    fn w(&self, log: &DipLog, v: serde_json::Value) { if self.on { self.v.borrow_mut().push(v); } else { log.w(v); } }
    fn flush(&self, log: &DipLog) {
        if !self.on { return; }
        let v = std::mem::take(&mut *self.v.borrow_mut());
        if !v.is_empty() { log.w_all(v); }
    }
}

/// B3 (--dip-feed-lag, dip14): one record per minute: the executed feed's lag behind the first sighting of every pump tx on another
/// feed (all of them, by the feed that saw it first), the providers' own lag (their message stamp -> our receipt), the event loop's
/// queue on executed arrivals; the minute's samples are cleared
fn feed_lag_rec(all: &mut Vec<u64>, by: &mut HashMap<u16, Vec<u64>>, q: &mut Vec<u64>, names: &[String], feeds: &arbx::feeds::Feeds) -> serde_json::Value {
    fn three(v: &mut [u64]) -> serde_json::Value {
        if v.is_empty() { return serde_json::json!({"n": 0}); }
        v.sort_unstable();
        let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize] as f64 / 1e6;
        serde_json::json!({"n": v.len(), "p50": at(0.5), "p90": at(0.9), "p99": at(0.99), "max": at(1.0)})
    }
    let mut j = serde_json::json!({"ev": "feed_lag", "t": arbx::feeds::clock::now_ns(), "exec_vs_first_ms": three(all), "queue_exec_ms": three(q)});
    let mut m = serde_json::Map::new();
    for (f, v) in by.iter_mut() { m.insert(names.get(*f as usize).cloned().unwrap_or_else(|| f.to_string()), three(v)); }
    j["exec_vs_first_ms_by_first_feed"] = serde_json::Value::Object(m);
    let mut pl = serde_json::Map::new();
    for c in &feeds.counters {
        if let Some(sr) = c.provider_lag.lock().unwrap_or_else(|e| e.into_inner()).as_mut() { pl.insert(c.name.clone(), sr.take_interval(1e6)); }
    }
    j["provider_lag_ms"] = serde_json::Value::Object(pl);
    all.clear(); by.clear(); q.clear();
    j
}

/// SHRED FIRE (dip14): what the executed path's checks + fire need besides the books
struct ShredCtx<'a> {
    live: bool, spacing: u64, allow_holder: bool, guard: f64, spend: u64, dev_spend: u64, near: Option<&'a HashSet<String>>, skip_clients: Option<&'a [String]>,
    max_inflight: usize, pslive: Option<&'a pslive::PsLive>, npool: Option<&'static Arc<noncefan::Pool>>, fast: Option<&'static fastfire::Fast>, user: Pk,
    rpc: &'a Arc<rpc::Rpc>, path: &'a Arc<send::Path>, mtx: &'a tokio::sync::mpsc::UnboundedSender<Msg>, log: &'a DipLog,
    /// dip16 C4: the feeds' names (the window clock's first-arrival feed)
    names: &'a [String],
}

/// SHRED FIRE (dip14): a robust shred pick through the executed path's own checks, in its order (spacing, launch kind, the guard's
/// min_out on the shred-priced post-dump curve, route, near leaders, skipped clients, the run's state) and, live, its buy: the
/// executed path's FIRE (prepare, writes, nonce, position, land poll), its records labeled "via": "shred" (fire, timing). Shadow
/// (or a run without --live): nothing is sent ("would_fire"). -> (what it became, (t_fire, buy sig) when fired, min_out)
#[allow(clippy::too_many_arguments)]
fn shred_pick(pk: &shredfire::Pick, a: &arbx::feeds::Arrival, t_loop: u64, t_dec: u64, toks: &mut HashMap<Pk, Tok>, open: &mut HashMap<Pk, LivePos>, pend: &mut Vec<Pend>,
              n_fired: &mut u64, c: ShredCtx) -> (String, Option<(u64, String)>, Option<u64>) {
    let skip = |w: &str, mo: Option<u64>| (format!("skip:{w}"), None, mo);
    let Some(tk) = toks.get_mut(&pk.mint) else { return skip("no_token", None) };
    let tr = &pk.tr;
    let spend_p = if pk.dev { c.dev_spend } else { c.spend };
    if tk.last_pick_slot.is_some_and(|s| a.slot < s + c.spacing) { return skip("spacing", None); }
    let Some(launch) = tk.launch.clone() else { return skip("no_launch_accounts", None) };
    if !launch.is_create_v2 { return skip("legacy_create", None); }
    let holder_ok = c.allow_holder && launch.is_holder_reward && !launch.is_mayhem && !launch.is_cashback && launch.creator_fee_bps == 0;
    if !launch.is_vanilla() && !holder_ok { return skip("non_vanilla", None); }
    let min_out = arbx::dip_shred::guard_min_out(spend_p, tr.vsol, tr.vtok, pk.fees, c.guard);
    let (fan, meta) = lat::buy_paths(c.path, ALSO_PATH.get(), Some(a.slot));
    if c.near.is_some_and(|n| !n.contains(&meta.leader)) { return skip("far_leader", Some(min_out)); }
    if c.skip_clients.is_some_and(|l| shredfire::client_in(l, &meta.client)) { return skip("skip_client", Some(min_out)); }
    if DIP_NO_FIRE.load(Ordering::Relaxed) { return skip("no_new_buys", Some(min_out)); }
    if open.contains_key(&pk.mint) { return skip("open_on_token", Some(min_out)); }
    if open.len() >= c.max_inflight { return skip("max_open", Some(min_out)); }
    if let Some(why) = c.pslive.and_then(|p| p.blocks_reactive(&pk.mint)) { return skip(why, Some(min_out)); }
    if KS_PAUSE.load(Ordering::Relaxed) || FIRE_PAUSE.load(Ordering::Relaxed) { return skip("paused", Some(min_out)); }
    let bal = ACCT.bal.load(Ordering::SeqCst);
    if bal > 0 && bal < spend_p + 30_000_000 + ACCT.reserved.load(Ordering::SeqCst) { return skip("balance", Some(min_out)); }
    if !c.live { return ("would_fire".into(), None, Some(min_out)); }
    let Some(f) = c.fast else { return skip("no_fast_path", Some(min_out)) };
    // FIRE (the executed path's code; the route computed above is reused)
    tk.last_pick_slot = Some(a.slot);
    let t0 = arbx::feeds::clock::now_ns();
    let cr = [a.t_rx, a.t_decoded, t0, t0, t0, t0];
    let lease = c.npool.and_then(|np| np.take());
    let mut nonce_fb: Option<String> = if c.npool.is_some() && lease.is_none() { Some("no nonce account ready".into()) } else { None };
    let nprep = match &lease {
        Some(l) => match f.prepare_nonce_route(&launch, a.slot, min_out, cr, Some(spend_p), (l.key, l.value), fan.clone(), meta.clone(), tk.keys) {
            Ok(p) => Some(p), Err(err) => { nonce_fb = Some(format!("{err:#}")); None }
        },
        None => None,
    };
    if nprep.is_none() { if let (Some(np), Some(l)) = (c.npool, lease.as_ref()) { np.give_back(l); } }
    let mut prep = match nprep {
        Some(p) => p,
        None => match f.prepare_on(&launch, a.slot, min_out, cr, None, Some(spend_p)) { Ok(p) => p, Err(err) => { eprintln!("  DIP SHRED prepare {} failed: {err:#}", b58(&pk.mint)); return skip("prepare_failed", Some(min_out)); } },
    };
    let t_p1 = arbx::feeds::clock::now_ns();
    let rec = f.fire(&mut prep);
    // ---- everything below runs after the writes ----
    if let (Some(np), Some(l)) = (c.npool, lease.as_ref()) { if prep.nonce.is_some() { np.fired(l, prep.deadline); } }
    *n_fired += 1;
    let pos = Pos::new(pk.mint, spend_p, 5_000 + prep.meta.tips + arg_u64("--cu-limit", 120_000) * arg_u64("--cu-price-micro", 3_000_000) / 1_000_000, &prep.meta.sig);
    let t_fire = arbx::feeds::clock::now_ns();
    let vars: Vec<Var> = prep.variants().into_iter().map(|(sig, sig_b, tip, tip_acct, paths)| Var { sig, sig_b, tip, tip_acct, paths }).collect();
    let dump_sig_b = a.tx.sig;
    // dip16 C4 (--window-clock): the window clock (the shred arrival is the dump's first sighting); C3: the write tag
    let win = speed16::window_on().then(|| speed16::window_json(a.slot, Some(a.t_rx), a.t_rx, Some(t0), speed16::first_write_rt(&rec.w), c.names));
    let tag = if speed16::route_on() { prep.id } else { 0 };
    pend.push(Pend { kind: "fire", mint: b58(&pk.mint), buy_sig: prep.meta.sig.clone(), dump_sig_b, buy_sig_b: prep.sig, t_dump_rx: a.t_rx, t_fire,
                     due: Instant::now() + Duration::from_secs(3), more: vars.iter().skip(1).map(|v| v.sig_b).collect(), via: "shred", win: win.clone(), tag });
    let mut fj = serde_json::json!({"ev": "fire", "via": "shred", "mint": b58(&pk.mint), "dump_sig": tr.sig, "buy_sig": prep.meta.sig, "slot": a.slot, "t_dump_rx": a.t_rx,
        "t_fire": t_fire, "decision_us": (t_fire as i64 - a.t_rx as i64) as f64 / 1e3,
        "lat_us": {"queue": (t_loop as i64 - a.t_rx as i64) as f64 / 1e3, "book": 0.0, "score": pk.eval_us, "checks_logs": (t0 as i64 - t_dec as i64) as f64 / 1e3,
                   "shred": (t_dec as i64 - t_loop as i64) as f64 / 1e3, "prepare": (t_p1 as i64 - t0 as i64) as f64 / 1e3, "fire": (t_fire as i64 - t_p1 as i64) as f64 / 1e3},
        "route": prep.meta.route, "leader": prep.meta.leader, "client": prep.meta.client, "tips": prep.meta.tips, "min_out": min_out, "spend": spend_p, "dev": pk.dev,
        "deadline": prep.deadline, "shred": {"i_lo": tr.i, "fees": pk.fees, "vsol": tr.vsol, "vtok": tr.vtok, "sol": tr.sol, "tok": tr.tok, "user": tr.user, "feed": a.feed},
        "writes": rec.w.iter().map(|(n, k, a0, a1, st)| serde_json::json!({"path": n, "kind": k, "t0": a0, "t1": a1, "st": st})).collect::<Vec<_>>()});
    if let Some(n) = &prep.nonce {
        fj["nonce"] = serde_json::json!({"acct": b58(&n.acct), "value": b58(&n.value), "variants": vars.iter().map(var_json).collect::<Vec<_>>(),
            "per_path": prep.fan.iter().enumerate().map(|(i, pth)| { let v = &n.vars[n.vi[i]];
                serde_json::json!({"path": pth.name, "sig": if v.signed { Some(v.sig58.clone()) } else { None }, "tip": v.tip.map_or(0, |t| t.1)}) }).collect::<Vec<_>>()});
    }
    if let Some(why) = &nonce_fb { fj["nonce_fallback"] = serde_json::json!(why); }
    // dip16 (each only with its flag)
    if let Some(w) = win { fj["win"] = w; }
    if tag != 0 { fj["tag"] = serde_json::json!(tag); }
    c.log.w(fj);
    let nnote = match (&prep.nonce, &nonce_fb) { (Some(n), _) => format!(" | nonce {} x{} variants", &b58(&n.acct)[..8], vars.len()), (None, Some(_)) => " | NONCE-FALLBACK".into(), _ => String::new() };
    eprintln!("  DIP FIRE (SHRED) {} score {:.3} age {:.1}s dump {:.2} SOL -{:.1}% | {:.2} SOL{} | route {} leader {} ({}) | buy {}{nnote}", b58(&pk.mint), pk.d.score, pk.d.age, pk.d.feats[1],
        pk.d.feats[2], spend_p as f64 / 1e9, if pk.dev { " DEV-LIST" } else { "" }, prep.meta.route, &prep.meta.leader[..8.min(prep.meta.leader.len())], prep.meta.client, prep.meta.sig);
    if let (Some(np), Some(why)) = (c.npool, nonce_fb.as_ref()) {
        np.fallbacks.fetch_add(1, Ordering::Relaxed);
        eprintln!("  NONCE-FALLBACK {}: {why}: this buy went as today's multi-tip tx ({})", b58(&pk.mint), np.line());
    }
    {
        let (rpc2, mtx2, sigs, sigb, slot, bhv, mint) = (c.rpc.clone(), c.mtx.clone(), prep.meta.sig.clone(), prep.sig, a.slot, prep.bh_valid, pk.mint);
        let all: Vec<(String, [u8; 64])> = vars.iter().map(|v| (v.sig.clone(), v.sig_b)).collect();
        let ata = pda::ata(&c.user, &mint, &pda::TOKEN_2022);
        tokio::spawn(async move {
            let to = Duration::from_millis(arg_u64("--land-timeout-ms", 8_000));
            let l = if all.is_empty() { poll_land(&rpc2, sigs, sigb, slot, to, Watch::BuyAta(ata), bhv).await } else { poll_land_any(&rpc2, all, slot, to, Watch::BuyAta(ata)).await };
            let _ = mtx2.send(Msg::Land(mint, l));
        });
    }
    let buy_sig = prep.meta.sig.clone();
    open.insert(pk.mint, LivePos { mint: pk.mint, launch, dump_sig: tr.sig.clone(), dump_slot: a.slot, dump_idx: u64::MAX, t_dump_rx: a.t_rx, dump_vsol: tr.vsol, dump_vtok: tr.vtok,
        score: pk.d.score, t_fire_ns: t_fire, buy_sig: prep.meta.sig.clone(), buy_sig_b: prep.sig, route: prep.meta.route.clone(), leader: prep.meta.leader.clone(),
        client: prep.meta.client.clone(), tips: prep.meta.tips, spend: spend_p, min_out, send_slot: a.slot, land: None, tokens: 0, sol_in: 0, buy_ok: None,
        exit: None, sell_land: None, pos: Some(pos), fired_at: Instant::now(), vars, reg: false, lr1: None });
    if prep.nonce.is_some() && f.verify_on() { tokio::spawn(async move { f.trace_prep(&prep) }); }
    ("fired".into(), Some((t_fire, buy_sig)), Some(min_out))
}

/// dip62s: what the executed path's FIRE needs of the event loop (fire_exec)
struct FireEnv<'a> {
    f: &'static fastfire::Fast, npool: Option<&'static Arc<noncefan::Pool>>, defer: bool, wclock: bool, first_seen: &'a rustc_hash::FxHashMap<u64, (u64, u16)>, feed_names: &'a [String],
    held: &'a Held, log: &'a Arc<DipLog>, rpc: &'a Arc<rpc::Rpc>, mtx: &'a tokio::sync::mpsc::UnboundedSender<Msg>, user: Pk,
}
/// dip62s: one buy for fire_exec: the deciding tx (`a`, its index `idx`, its signature `sig`), the token, min_out, the spend, the route
/// (fan, meta) computed by the caller for this slot, the token's derived keys, the decision's clocks [t_loop, t_d0, t_d1], what the
/// position and its records carry (score, the deciding trade's curve, dev, the hot regular flag, LR1), the line's kind
struct FireReq<'a> {
    a: &'a arbx::feeds::Arrival, idx: u64, mint: Pk, launch: Launch, sig: &'a str, min_out: u64, spend: u64, fan: Vec<Arc<send::Path>>, meta: lat::Meta,
    keys: Option<arbx::fast::VarKeys>, lat: [u64; 3], score: f64, vsol: u64, vtok: u64, dev: bool, reg: bool, lr1: Option<Lr1Pos>, line: FireLine,
    /// dip76: an LR1 probe's paired twin to send with it (its own LR1 id, the mode; None = dip75)
    twin: Option<(u64, lr1ctl::Pair)>,
}
/// the FIRE line's own part (written after the writes)
enum FireLine { Dump { age: f64, sell: f64, drop: f64 }, Lr1 { pred: f64, sol: f64, ntr: f32, probe: bool },
    /// dip77: an LWR3 pick's buy (its score, the trigger's SOL, the token's age in slots)
    Lwr3 { score: f64, sol: f64, age: u64, probe: bool },
    /// dip118: a CREW pick's buy (its score, the group's rows, acted at the first crossing; `from`: THE SLOT ITS GUARD COUNTS FROM (lands at or before from + N) instead of
    /// the deciding tx's slot. Only this line carries one: every other buy's guard is the deciding tx's slot + N, as before)
    Crew { score: f32, rows: u32, cross: bool, from: u64 } }

/// dip62s: the executed path's FIRE, moved here UNCHANGED from run_dip's dump loop (the --dip-regular live buy and dip62r's hot
/// regular buy) so that the LR1 arm's live and probe buys go through the very same code: FAST prepare (a READY durable nonce's
/// variants, else today's multi-tip tx), the writes, the fire record, the line, the RPC land poll, the position in `open`.
/// Err(()): the prepare failed, nothing was sent (the caller's pick_skip "prepare_failed"). The only additions, for an LR1 buy alone:
/// its own CU price (a cu_scope around the prepare; None = --cu-price-micro), its "kind" / "lr1_id" in the fire record, a probe's fire
/// record named "lr1_probe_fire" (and its timing record "lr1_probe"), its line
/// dip76: Ok(Some(..)) = what was done about an LR1 probe's paired twin (lr1_pair on); Ok(None) = no pair asked (dip75)
fn fire_exec(e: &FireEnv, q: FireReq, open: &mut HashMap<Pk, LivePos>, pend: &mut Vec<Pend>) -> std::result::Result<Option<lr1pair::TwinOut>, ()> {
    let FireReq { a, idx, mint, launch, sig, min_out, spend: spend_p, fan, meta, keys, lat: [t_loop, t_d0, t_d1], score, vsol, vtok, dev, reg, lr1, line, twin } = q;
    let (f, npool, log, user) = (e.f, e.npool, e.log, e.user);
    let probe = lr1.is_some_and(|l| l.probe);
    // dip118: a CREW buy (None for every other buy: nothing below changes): the slot its guard counts from; it goes on the caller's lanes, never on a send profile,
    // and never without a durable nonce
    let crew_from: Option<u64> = match &line { FireLine::Crew { from, .. } => Some(*from), _ => None };
    // dip63: this buy's REACTIVE SEND PROFILE ("send_regular" / "send_lr1"; A/B by the mint): its lanes instead of the fan, its CU limit /
    // fixed CU price / lane tips, ONE signed tx to all its lanes, no nonce variants. None (every arm on base: one snapshot load) = today's
    let sp63 = if crew_from.is_some() { None } else { sendctl::reactive_for(if lr1.is_some() { sendctl::ArmK::Lr1 } else { sendctl::ArmK::Regular }, &mint) };
    // dip72: a "probe_only" profile (lanes kept out of live trading: solami) serves LR1 probes only; any other buy goes on base
    let (sp63, sp_dropped) = sendctl::probe_only_gate(sp63, probe);
    // dip62s: an LR1 buy's own CU price for its prepare (None: --cu-price-micro, as every other buy); dip63: a profile's price first
    let _cu = cu_scope(sp63.as_ref().and_then(|s| s.prof.as_ref()).map(|p| p.copy_price(0, 0)).or_else(|| lr1.and_then(|l| l.cu)));
    let _sp = sp63.as_ref().and_then(|s| s.prof.as_ref()).map(|p| sp_scope(Some(p.cu_limit), Some(p.lanes.iter().filter_map(|l| l.tip.map(|t| (l.lane.clone(), t))).collect())));
    let t0 = arbx::feeds::clock::now_ns();
    let cr = [a.t_rx, a.t_decoded, t0, t0, t0, t0];
    // NONCE (--nonce-fanout): a READY durable nonce (no I/O) -> one variant per send path, one tip each. None ready, or
    // its variants cannot be built -> this buy is today's multi-tip tx (NONCE-FALLBACK, logged after the writes)
    // dip63: a profile buy is ONE signed tx to its lanes (never the nonce variants)
    let sp_on = sp63.as_ref().is_some_and(|s| s.prof.is_some());
    let lease = if sp_on { None } else { npool.and_then(|np| np.take()) };
    let mut nonce_fb: Option<String> = if npool.is_some() && lease.is_none() && !sp_on { Some("no nonce account ready".into()) } else { None };
    let nprep = match &lease {
        // B2 (--dip-defer): the route computed above (same slot) instead of a second lookup
        Some(l) => match if e.defer || crew_from.is_some() { f.prepare_nonce_route(&launch, crew_from.unwrap_or(a.slot), min_out, cr, Some(spend_p), (l.key, l.value), fan.clone(), meta.clone(), keys) }
                         else { f.prepare_nonce(&launch, a.slot, min_out, cr, Some(spend_p), (l.key, l.value)) } {
            Ok(p) => Some(p), Err(err) => { nonce_fb = Some(format!("{err:#}")); None }
        },
        None => None,
    };
    if nprep.is_none() { if let (Some(np), Some(l)) = (npool, lease.as_ref()) { np.give_back(l); } }
    // dip118: a CREW buy never goes as the multi-tip tx without a nonce: nothing is sent
    if crew_from.is_some() && nprep.is_none() { eprintln!("  DIP CREW {} not sent: {}", b58(&mint), nonce_fb.as_deref().unwrap_or("no durable nonce in this run")); return Err(()); }
    let mut prep = match nprep {
        Some(p) => p,
        None => match f.prepare_on(&launch, a.slot, min_out, cr, sp63.as_ref().and_then(|s| s.fan.clone()), Some(spend_p)) { Ok(p) => p, Err(err) => { eprintln!("  DIP prepare {} failed: {err:#}", b58(&mint)); return Err(()); } },
    };
    if let Some(p) = sp63.as_ref().and_then(|s| s.prof.as_ref()) { prep.meta.route = format!("sp:{}", p.name); }
    // dip76: an LR1 probe's PAIRED twin (lr1_pair "v1" / "aa"; None = dip75, nothing here runs): prepared now, before either is written,
    // on its OWN durable nonce (both can land), on the base's own fan and route (the same lanes and tips), v1 or v0; not paired (a skip):
    // a send profile buy (one tx, no nonce), the base without its nonce fan, no second nonce account ready, the twin's prepare failed
    let mut tw = None;
    let mut tw_skip: Option<&'static str> = None;
    if let Some((_, mode)) = twin {
        if !probe || min_out != u64::MAX { tw_skip = Some("not_a_probe"); }
        else if sp_on { tw_skip = Some("send_profile"); }
        else if prep.nonce.is_none() { tw_skip = Some("base_no_nonce"); }
        else {
            match npool.and_then(|np| np.take()) {
                None => tw_skip = Some("no_nonce"),
                Some(l2) => match f.prepare_nonce_twin(&launch, a.slot, min_out, cr, Some(spend_p), (l2.key, l2.value), prep.fan.clone(), prep.meta.clone(), keys, mode == lr1ctl::Pair::V1) {
                    Ok(p2) => tw = Some((p2, l2)),
                    Err(err) => { if let Some(np) = npool { np.give_back(&l2); } eprintln!("  LR1 PAIR {} twin prepare failed: {err:#}", b58(&mint)); tw_skip = Some("twin_prepare_failed"); }
                },
            }
        }
    }
    // dip76: an odd pair id writes the twin first, an even one the base (the write order's bias cancels over the pairs)
    let tw_first = tw.is_some() && lr1.is_some_and(|l| l.id % 2 == 1);
    let t_p1 = arbx::feeds::clock::now_ns();
    let rec_tw0 = if tw_first { tw.as_mut().map(|t| (f.fire(&mut t.0), arbx::feeds::clock::now_ns())) } else { None };
    let rec = f.fire(&mut prep);
    let rec_tw = if tw_first { rec_tw0 } else { tw.as_mut().map(|t| (f.fire(&mut t.0), arbx::feeds::clock::now_ns())) };
    // ---- everything below runs after the writes ----
    // B2 (--dip-defer): this dump's held dump / pick records now, before its fire record (the same order as without)
    e.held.flush(log);
    // NONCE: the account is out of rotation until its value changes (a variant landed / failed) or deadline + 150 slots
    if let (Some(np), Some(l)) = (npool, lease.as_ref()) { if prep.nonce.is_some() { np.fired(l, prep.deadline); } }
    // dip76: the twin's nonce account likewise
    if let (Some(np), Some((p2, l2))) = (npool, tw.as_ref()) { np.fired(l2, p2.deadline); }
    let pos = match sp63.as_ref().and_then(|s| s.prof.as_ref()) {
        // dip63: a profile buy's fee at its own CU limit / price
        Some(p) => Pos::new(mint, spend_p, 5_000 + prep.meta.tips + p.cu_limit as u64 * p.copy_price(0, 0) / 1_000_000, &prep.meta.sig),
        None => Pos::new(mint, spend_p, 5_000 + prep.meta.tips + arg_u64("--cu-limit", 120_000) * lr1.and_then(|l| l.cu).unwrap_or_else(|| arg_u64("--cu-price-micro", 3_000_000)) / 1_000_000, &prep.meta.sig),
    };
    let t_fire = arbx::feeds::clock::now_ns();
    // NONCE: the variants sent (only a signed one can have been): per path its own signature and tip
    let vars: Vec<Var> = prep.variants().into_iter().map(|(sig, sig_b, tip, tip_acct, paths)| Var { sig, sig_b, tip, tip_acct, paths }).collect();
    // dip16 C4 (--window-clock): the dump's window clock at our decision (t0, before the prepare) and first write; C3: the write tag
    let win = e.wclock.then(|| speed16::window_json(a.slot, e.first_seen.get(&u64::from_be_bytes(a.tx.sig[..8].try_into().unwrap())).map(|x| x.0), a.t_rx, Some(t0),
        speed16::first_write_rt(&rec.w), e.feed_names));
    let tag = if speed16::route_on() { prep.id } else { 0 };
    // dip77: an LWR3 buy's names (its Lr1Pos id >= LW_ID_BASE)
    // dip118: a CREW buy's (asked first: its id is above LWR3's)
    let crew = lr1.is_some_and(|l| pslive::ps126_crewlive::is_crew(l.id));
    let lw = !crew && lr1.is_some_and(|l| lwr3ctl::is_lw(l.id));
    pend.push(Pend { kind: if probe { if lw { "lwr3_probe" } else { "lr1_probe" } } else { "fire" }, mint: b58(&mint), buy_sig: prep.meta.sig.clone(), dump_sig_b: a.tx.sig, buy_sig_b: prep.sig, t_dump_rx: a.t_rx, t_fire,
                     due: Instant::now() + Duration::from_secs(3), more: vars.iter().skip(1).map(|v| v.sig_b).collect(), via: "", win: win.clone(), tag });
    let mut fj = serde_json::json!({"ev": if probe { if lw { "lwr3_probe_fire" } else { "lr1_probe_fire" } } else { "fire" }, "mint": b58(&mint), "dump_sig": sig, "buy_sig": prep.meta.sig, "slot": a.slot, "t_dump_rx": a.t_rx, "t_fire": t_fire,
        "decision_us": (t_fire as i64 - a.t_rx as i64) as f64 / 1e3, "lat_us": {"queue": (t_loop as i64 - a.t_rx as i64) as f64 / 1e3, "book": (t_d0 as i64 - t_loop as i64) as f64 / 1e3,
            "score": (t_d1 as i64 - t_d0 as i64) as f64 / 1e3, "checks_logs": (t0 as i64 - t_d1 as i64) as f64 / 1e3, "prepare": (t_p1 as i64 - t0 as i64) as f64 / 1e3,
            "fire": (t_fire as i64 - t_p1 as i64) as f64 / 1e3}, "route": prep.meta.route, "leader": prep.meta.leader, "client": prep.meta.client,
        "tips": prep.meta.tips, "min_out": min_out, "spend": spend_p, "dev": dev, "deadline": prep.deadline,
        "writes": rec.w.iter().map(|(n, k, a0, a1, st)| serde_json::json!({"path": n, "kind": k, "t0": a0, "t1": a1, "st": st})).collect::<Vec<_>>()});
    if let Some(n) = &prep.nonce {
        // "tips" above = the largest single variant tip (one variant lands: the most this buy pays in tips)
        fj["nonce"] = serde_json::json!({"acct": b58(&n.acct), "value": b58(&n.value), "variants": vars.iter().map(var_json).collect::<Vec<_>>(),
            "per_path": prep.fan.iter().enumerate().map(|(i, pth)| { let v = &n.vars[n.vi[i]];
                serde_json::json!({"path": pth.name, "sig": if v.signed { Some(v.sig58.clone()) } else { None }, "tip": v.tip.map_or(0, |t| t.1)}) }).collect::<Vec<_>>()});
    }
    if let Some(why) = &nonce_fb { fj["nonce_fallback"] = serde_json::json!(why); }
    // dip62r: a hot live regular buy (its paper twin is the regular_paper_pick with the same dump_sig, at the start's size)
    if reg { fj["kind"] = "reg".into(); }
    // dip62s: an LR1 buy (its decision record lr1_decision has the same id; "dump_sig" is the trigger's signature) and its CU price
    if let Some(l) = lr1.filter(|_| !lw && !crew) { fj["kind"] = (if l.probe { "lr1probe" } else { "lr1" }).into(); fj["lr1_id"] = l.id.into(); fj["exit_slots"] = l.hold.into(); fj["cu_price"] = l.cu.into(); }
    // dip118: a CREW buy (its crew_buy record has the same id)
    if let Some(l) = lr1.filter(|_| crew) { fj["kind"] = "crew".into(); fj["crew_id"] = l.id.into(); fj["exit_slots"] = l.hold.into(); fj["cu_price"] = l.cu.into(); fj["guard_from"] = crew_from.into(); }
    // dip77: an LWR3 buy (its lwr3_decision has the same id)
    if let Some(l) = lr1.filter(|_| lw) { fj["kind"] = (if l.probe { "lwr3probe" } else { "lwr3" }).into(); fj["lwr3_id"] = l.id.into(); fj["exit_slots"] = l.hold.into(); fj["cu_price"] = l.cu.into(); }
    // dip76: a paired base probe's pair fields (its records say recipe "base" and the pair; a skip says why it went alone)
    if let (Some(l), Some((tid, mode))) = (lr1, twin) {
        lr1ctl::note_pair(l.id, lr1pair::pair_json(l.id, mode, false, tw.is_some().then_some(tid), tw.is_some().then_some(tw_first), tw_skip));
    }
    // dip72: an LR1 buy sent with a send profile / A/B cell (or with a wallet table in force): its send for its lr1_probe record (recipe,
    // CU limit / price, one copy per signed tx); a profile buy's failed-tx fee at its own CU limit / price (the land poll's)
    if let Some(l) = lr1.filter(|l| sp63.is_some() || lr1ctl::note_has(l.id)) {
        let prof = sp63.as_ref().and_then(|s| s.prof.as_ref());
        let (cl, cp) = match prof { Some(p) => (p.cu_limit as u64, p.copy_price(0, 0)), None => (arg_u64("--cu-limit", 120_000), l.cu.unwrap_or_else(|| arg_u64("--cu-price-micro", 3_000_000))) };
        let copies: Vec<serde_json::Value> = if vars.is_empty() {
            vec![serde_json::json!({"sig": prep.meta.sig, "lanes": prep.fan.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), "tip": prep.meta.tips,
                "tips": prep.tips.iter().map(|t| serde_json::json!([b58(&t.0), t.1])).collect::<Vec<_>>(),
                "lane_tips": prof.map(|p| p.lanes.iter().map(|x| serde_json::json!([x.lane, x.tip])).collect::<Vec<_>>())})]
        } else {
            vars.iter().map(|v| serde_json::json!({"sig": v.sig, "lanes": v.paths, "tip": v.tip, "tip_acct": v.tip_acct.map(|a| b58(&a))})).collect()
        };
        let recipe = prof.map_or(arbx::sendprof::BASE, |p| p.name.as_str());
        lr1ctl::note_send(l.id, lr1ctl::send_desc(recipe, sp63.as_ref().and_then(|s| s.cell), cl, cp, copies), prof.map(|_| 5_000 + cl * cp / 1_000_000));
    }
    // dip63: a profile buy's / a base A/B cell's fields (its landing record gets them too); counted per arm x profile / cell
    if let Some(s) = &sp63 { s.fire(&mut fj, &prep.fan.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), &prep.tips, mint); }
    // dip72: a probe-only profile this (non-probe) buy did not use
    if let Some(n) = &sp_dropped { fj["sp_probe_only_dropped"] = n.clone().into(); }
    // dip16 (each only with its flag)
    if let Some(w) = win { fj["win"] = w; }
    if tag != 0 { fj["tag"] = serde_json::json!(tag); }
    log.w(fj);
    let nnote = match (&prep.nonce, &nonce_fb) { (Some(n), _) => format!(" | nonce {} x{} variants", &b58(&n.acct)[..8], vars.len()), (None, Some(_)) => " | NONCE-FALLBACK".into(), _ => String::new() };
    match line {
        FireLine::Dump { age, sell, drop } => eprintln!("  DIP FIRE {} score {:.3} age {:.1}s dump {:.2} SOL -{:.1}% | {:.2} SOL{} | route {} leader {} ({}) | buy {}{nnote}", b58(&mint), score, age, sell, drop,
            spend_p as f64 / 1e9, if dev { " DEV-LIST" } else if reg { " [reg]" } else { "" }, prep.meta.route, &prep.meta.leader[..8.min(prep.meta.leader.len())], prep.meta.client, prep.meta.sig),
        FireLine::Lwr3 { score, sol, age, probe } => eprintln!("  DIP LWR3 {} {} score {:.4} trigger {:.2} SOL age {} slots | {:.3} SOL{} | route {} leader {} ({}) | buy {}{nnote}", if probe { "PROBE" } else { "FIRE" },
            b58(&mint), score, sol, age, spend_p as f64 / 1e9, if probe { " min_out MAX (can never fill)" } else { " [lwr3]" }, prep.meta.route, &prep.meta.leader[..8.min(prep.meta.leader.len())],
            prep.meta.client, prep.meta.sig),
        FireLine::Crew { score, rows, cross, from } => eprintln!("  DIP CREW FIRE {} score {:.4} group of {} rows{} | {:.3} SOL | guard from slot {} | route {} leader {} ({}) | buy {}{nnote}", b58(&mint), score, rows,
            if cross { " (at the first crossing)" } else { "" }, spend_p as f64 / 1e9, from, prep.meta.route, &prep.meta.leader[..8.min(prep.meta.leader.len())], prep.meta.client, prep.meta.sig),
        FireLine::Lr1 { pred, sol, ntr, probe } => eprintln!("  DIP LR1 {} {} pred {:+.2} mSOL trigger {:.2} SOL trade #{} | {:.3} SOL{} | route {} leader {} ({}) | buy {}{nnote}", if probe { "PROBE" } else { "FIRE" },
            b58(&mint), pred, sol, ntr, spend_p as f64 / 1e9, if probe { " min_out MAX (can never fill)" } else { " [lr1]" }, prep.meta.route, &prep.meta.leader[..8.min(prep.meta.leader.len())],
            prep.meta.client, prep.meta.sig),
    }
    if let (Some(np), Some(why)) = (npool, nonce_fb.as_ref()) {
        np.fallbacks.fetch_add(1, Ordering::Relaxed);
        eprintln!("  NONCE-FALLBACK {}: {why}: this buy went as today's multi-tip tx ({})", b58(&mint), np.line());
    }
    // the RPC land poll runs beside the executed feed (whichever sees the landing first; the poll also classifies failures)
    {
        let (rpc2, mtx2, sigs, sigb, slot, bhv) = (e.rpc.clone(), e.mtx.clone(), prep.meta.sig.clone(), prep.sig, a.slot, prep.bh_valid);
        let all: Vec<(String, [u8; 64])> = vars.iter().map(|v| (v.sig.clone(), v.sig_b)).collect();
        let ata = pda::ata(&user, &mint, &pda::TOKEN_2022);
        tokio::spawn(async move {
            let to = Duration::from_millis(arg_u64("--land-timeout-ms", 8_000));
            // NONCE: every variant's status in one call per round (at most one of them can land)
            let l = if all.is_empty() { poll_land(&rpc2, sigs, sigb, slot, to, Watch::BuyAta(ata), bhv).await } else { poll_land_any(&rpc2, all, slot, to, Watch::BuyAta(ata)).await };
            let _ = mtx2.send(Msg::Land(mint, l));
        });
    }
    // dip76: the paired twin's records, its land poll, the twin handed back (never a position)
    let tw_out = match (twin, tw, rec_tw, lr1) {
        (Some((tid, mode)), Some((p2, l2)), Some((rec2, t_fire2)), Some(l)) =>
            Some(lr1pair::TwinOut::Sent(Box::new(twin_sent(e, TwinCx { a, idx, mint, launch: &launch, sig, min_out, spend: spend_p, vsol, vtok, score, l, tid, mode, tw_first, t_fire2, nonce: l2.key }, p2, rec2, pend)))),
        (Some(_), _, _, _) => Some(lr1pair::TwinOut::Skipped(tw_skip.unwrap_or("twin_not_sent"))),
        _ => None,
    };
    open.insert(mint, LivePos { mint, launch, dump_sig: sig.to_string(), dump_slot: a.slot, dump_idx: idx, t_dump_rx: a.t_rx, dump_vsol: vsol, dump_vtok: vtok,
        score, t_fire_ns: t_fire, buy_sig: prep.meta.sig.clone(), buy_sig_b: prep.sig, route: prep.meta.route.clone(), leader: prep.meta.leader.clone(),
        client: prep.meta.client.clone(), tips: prep.meta.tips, spend: spend_p, min_out, send_slot: a.slot, land: None, tokens: 0, sol_in: 0, buy_ok: None,
        exit: None, sell_land: None, pos: Some(pos), fired_at: Instant::now(), vars, reg, lr1 });
    // NONCE --fast-verify (off the hot path): every sent variant vs its own full compile, signature, requests and tips
    if prep.nonce.is_some() && f.verify_on() { tokio::spawn(async move { f.trace_prep(&prep) }); }
    Ok(tw_out)
}

/// dip76: what a written twin's records need of its fire
struct TwinCx<'a> {
    a: &'a arbx::feeds::Arrival, idx: u64, mint: Pk, launch: &'a Launch, sig: &'a str, min_out: u64, spend: u64, vsol: u64, vtok: u64, score: f64,
    /// the base probe's LR1 (its id = the pair id), the twin's own id, the mode, the twin written first, its last write's clock, its nonce account
    l: Lr1Pos, tid: u64, mode: lr1ctl::Pair, tw_first: bool, t_fire2: u64, nonce: Pk,
}

/// dip76: a written twin (after both fires): its fire record (lr1_probe_fire, recipe "v1" / "aa", the pair), its note (its lr1_probe record's
/// recipe / copies / pair), its timing record (kind "lr1_probe_twin"), its line, its land poll (signature statuses only: Msg::TwinLand),
/// its position RECORD (never in `open`); a --fast-verify check of its variants off the hot path
fn twin_sent(e: &FireEnv, c: TwinCx, mut p2: fastfire::Prep, rec2: fastfire::FireRec, pend: &mut Vec<Pend>) -> lr1pair::Twin {
    let (f, log) = (e.f, e.log);
    let a = c.a;
    let vars2: Vec<Var> = p2.variants().into_iter().map(|(sig, sig_b, tip, tip_acct, paths)| Var { sig, sig_b, tip, tip_acct, paths }).collect();
    let v1 = c.mode == lr1ctl::Pair::V1;
    // the base's CU limit / price (the twin is built under the same; in v1 they are its header's)
    let (cl, cp) = (arg_u64("--cu-limit", 120_000), c.l.cu.unwrap_or_else(|| arg_u64("--cu-price-micro", 3_000_000)));
    let fee_basis = 5_000 + cl * cp / 1_000_000;
    let pair = lr1pair::pair_json(c.l.id, c.mode, true, Some(c.tid), Some(c.tw_first), None);
    let tag = if speed16::route_on() { p2.id } else { 0 };
    pend.push(Pend { kind: "lr1_probe_twin", mint: b58(&c.mint), buy_sig: p2.meta.sig.clone(), dump_sig_b: a.tx.sig, buy_sig_b: p2.sig, t_dump_rx: a.t_rx, t_fire: c.t_fire2,
                     due: Instant::now() + Duration::from_secs(3), more: vars2.iter().skip(1).map(|v| v.sig_b).collect(), via: "", win: None, tag });
    let mut fj = serde_json::json!({"ev": "lr1_probe_fire", "mint": b58(&c.mint), "dump_sig": c.sig, "buy_sig": p2.meta.sig, "slot": a.slot, "t_dump_rx": a.t_rx, "t_fire": c.t_fire2,
        "decision_us": (c.t_fire2 as i64 - a.t_rx as i64) as f64 / 1e3, "route": p2.meta.route, "leader": p2.meta.leader, "client": p2.meta.client,
        "tips": p2.meta.tips, "min_out": c.min_out, "spend": c.spend, "dev": false, "deadline": p2.deadline, "bytes": p2.raw.len(), "tx_version": if v1 { "v1" } else { "v0" },
        "writes": rec2.w.iter().map(|(n, k, a0, a1, st)| serde_json::json!({"path": n, "kind": k, "t0": a0, "t1": a1, "st": st})).collect::<Vec<_>>(),
        "kind": "lr1probe", "lr1_id": c.tid, "exit_slots": c.l.hold, "cu_price": c.l.cu, "recipe": c.mode.recipe(), "pair": pair.clone()});
    if let Some(n) = &p2.nonce {
        fj["nonce"] = serde_json::json!({"acct": b58(&n.acct), "value": b58(&n.value), "variants": vars2.iter().map(var_json).collect::<Vec<_>>(),
            "per_path": p2.fan.iter().enumerate().map(|(i, pth)| { let v = &n.vars[n.vi[i]];
                serde_json::json!({"path": pth.name, "sig": if v.signed { Some(v.sig58.clone()) } else { None }, "tip": v.tip.map_or(0, |t| t.1)}) }).collect::<Vec<_>>()});
    }
    log.w(fj);
    let copies: Vec<serde_json::Value> = vars2.iter().map(|v| serde_json::json!({"sig": v.sig, "lanes": v.paths, "tip": v.tip, "tip_acct": v.tip_acct.map(|a| b58(&a))})).collect();
    lr1ctl::note_send(c.tid, lr1ctl::send_desc(c.mode.recipe(), None, cl, cp, copies), Some(fee_basis));
    lr1ctl::note_pair(c.tid, pair);
    eprintln!("  DIP LR1 PAIR {} twin {} ({} bytes, {} written first) | pair {} | route {} | buy {} | nonce {} x{} variants", b58(&c.mint), c.mode.recipe(), p2.raw.len(),
        if c.tw_first { "twin" } else { "base" }, c.l.id, p2.meta.route, p2.meta.sig, &b58(&c.nonce)[..8], vars2.len());
    {
        let (rpc2, mtx2, slot, tid) = (e.rpc.clone(), e.mtx.clone(), a.slot, c.tid);
        let all: Vec<(String, [u8; 64])> = vars2.iter().map(|v| (v.sig.clone(), v.sig_b)).collect();
        let (s1, b1, bhv) = (p2.meta.sig.clone(), p2.sig, p2.bh_valid);
        tokio::spawn(async move {
            let to = Duration::from_millis(arg_u64("--land-timeout-ms", 8_000));
            // signature statuses only (Watch::None): the token account is the base's too
            let l = if all.is_empty() { poll_land(&rpc2, s1, b1, slot, to, Watch::None, bhv).await } else { poll_land_any(&rpc2, all, slot, to, Watch::None).await };
            let _ = mtx2.send(Msg::TwinLand(tid, l));
        });
    }
    let pos = LivePos { mint: c.mint, launch: c.launch.clone(), dump_sig: c.sig.to_string(), dump_slot: a.slot, dump_idx: c.idx, t_dump_rx: a.t_rx, dump_vsol: c.vsol, dump_vtok: c.vtok,
        score: c.score, t_fire_ns: c.t_fire2, buy_sig: p2.meta.sig.clone(), buy_sig_b: p2.sig, route: p2.meta.route.clone(), leader: p2.meta.leader.clone(),
        client: p2.meta.client.clone(), tips: p2.meta.tips, spend: c.spend, min_out: c.min_out, send_slot: a.slot, land: None, tokens: 0, sol_in: 0, buy_ok: None,
        exit: None, sell_land: None, pos: None, fired_at: Instant::now(), vars: vars2, reg: false,
        lr1: Some(Lr1Pos { probe: true, id: c.tid, hold: c.l.hold, cu: c.l.cu, logged: false, land: None, mid: c.l.mid }) };
    // --fast-verify (off the hot path): the twin's variants vs their own full compile (v1: build::v1_from_ixs), signature, requests, tips
    if p2.nonce.is_some() && f.verify_on() { p2.min_out = c.min_out; tokio::spawn(async move { f.trace_prep(&p2) }); }
    lr1pair::Twin { id: c.tid, pair: c.l.id, mode: c.mode, pos, fee_basis, twin_first: c.tw_first }
}

/// no new buys (kill switch, end of run)
static DIP_NO_FIRE: AtomicBool = AtomicBool::new(false);

fn di_sell_out(vsol: u64, vtok: u64, tokens: u64) -> u64 { arbx::dip::sell_sol_out(vsol, vtok, tokens) }

/// time limit: the sell goes out one slot before the limit so it lands at buy slot + hold (the replay's exit slot)
#[allow(clippy::too_many_arguments)]
fn time_exits(open: &mut HashMap<Pk, LivePos>, slot_now: u64, hold: u64, log: &Arc<DipLog>, key: &Arc<SigningKey>, user: Pk, rpc: &Arc<rpc::Rpc>, path: &Arc<send::Path>,
              mtx: &tokio::sync::mpsc::UnboundedSender<Msg>) {
    for p in open.values_mut() {
        if p.exit.is_some() { continue; }
        // dip62s: an LR1 position's own exit (lr1_exit slots after the landing); every other position: the run's --dip-hold-slots
        let hold = p.lr1.map_or(hold, |l| l.hold);
        if let Some((ls, _, _)) = p.land {
            // backstop: the feed's slot stopped moving (stall / feed down) -> sell on the wall clock (hold x 400 ms + 3 s after the fire)
            let wall = p.fired_at.elapsed() > Duration::from_millis(hold * 400 + 3_000);
            if slot_now + 1 >= ls + hold || wall {
                let why = if slot_now + 1 >= ls + hold { "time-limit" } else { "time-limit-wall" };
                trigger_exit(p, why, slot_now, f64::NAN, arbx::feeds::clock::now_ns(), log, key, user, rpc, path, mtx);
            }
        } else if p.buy_ok == Some(false) || p.fired_at.elapsed() > Duration::from_secs(20) {
            // never landed / failed: nothing to sell; the land poll's answer closes the record
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn trigger_exit(p: &mut LivePos, why: &'static str, slot: u64, val: f64, t: u64, log: &Arc<DipLog>, key: &Arc<SigningKey>, user: Pk, rpc: &Arc<rpc::Rpc>, path: &Arc<send::Path>,
                mtx: &tokio::sync::mpsc::UnboundedSender<Msg>) {
    p.exit = Some((why, slot, val, t));
    log.w(reg_kind(serde_json::json!({"ev": "exit", "mint": b58(&p.mint), "why": why, "slot": slot, "value": if val.is_nan() { serde_json::Value::Null } else { serde_json::json!(val) }, "t": t,
        "slots_held": p.land.map(|(ls, _, _)| slot as i64 - ls as i64)}), p.kind()));
    eprintln!("  DIP EXIT {} {why} slot {slot}{}", b58(&p.mint), if val.is_nan() { String::new() } else { format!(" value x{val:.3}") });
    let (key, rpc, path, mtx, launch, mint, tokens, land_slot) = (key.clone(), rpc.clone(), path.clone(), mtx.clone(), p.launch.clone(), p.mint, p.tokens, p.land.map(|l| l.0).unwrap_or(slot));
    tokio::spawn(async move {
        let ata = pda::ata(&user, &mint, &pda::TOKEN_2022);
        let out = sell_until_zero(&key, user, &rpc, &path, &launch, &ata, (tokens > 0).then_some(tokens), tokens, land_slot, SellOpts::main()).await;
        let _ = mtx.send(Msg::Sold(mint, out));
    });
}

/// dip62r: the hot regular arm's records, lines and (a budget reached) its Telegram alert
fn reg_emit(outs: Vec<regctl::Out>, log: &DipLog) {
    for o in outs {
        log.w(o.rec);
        eprintln!("{}", o.line);
        if let Some((why, what)) = o.alert {
            tg::raise(arbx::alerts::Level::Warning, "dip_regular_budget", why, "⏸️", "REGULAR back to PAPER: a budget was reached", arbx::alerts::format::Body::new().kv("budget", why.to_string()).kv("what", what), false);
        }
    }
}

/// dip63: the send keys' / profile file's records and lines
fn send_emit(outs: Vec<sendctl::Out>, log: &DipLog) {
    for o in outs { log.w(o.rec); eprintln!("{}", o.line); }
}

/// dip62s: LR1's records, lines and (a budget reached) its Telegram alert
fn lr1_emit(outs: Vec<lr1ctl::Out>, log: &DipLog) {
    for o in outs {
        log.w(o.rec);
        eprintln!("{}", o.line);
        if let Some((why, what)) = o.alert {
            tg::raise(arbx::alerts::Level::Warning, "dip_lr1_budget", why, "⏸️", "LR1 back to LOG: a budget was reached", arbx::alerts::format::Body::new().kv("budget", why.to_string()).kv("what", what), false);
        }
    }
}

/// dip77: LWR3's records, lines and (a budget reached) its Telegram alert
fn lwr3_emit(outs: Vec<lwr3ctl::Out>, log: &DipLog) {
    for o in outs {
        log.w(o.rec);
        eprintln!("{}", o.line);
        if let Some((why, what)) = o.alert {
            tg::raise(arbx::alerts::Level::Warning, "dip_lwr3_budget", why, "⏸️", "LWR3 back to LOG: a budget was reached", arbx::alerts::format::Body::new().kv("budget", why.to_string()).kv("what", what), false);
        }
    }
}

/// dip77: an LWR3 buy landed WITH tokens: live -> its fill budget; a probe (impossible) -> loud (its exit sells it)
fn lwr3_fill(lw: &mut lwr3ctl::Lwr3, l: Lr1Pos, mint: &Pk, slot: u64, via: &'static str, log: &DipLog) {
    if !l.probe { lwr3_emit(lw.on_fill(), log); return; }
    lw.p_impossible += 1;
    log.w(serde_json::json!({"ev": "lwr3_probe_filled", "kind": "lwr3probe", "id": l.id, "mint": b58(mint), "slot": slot, "via": via, "t": arbx::feeds::clock::now_ns()}));
    eprintln!("  LWR3 PROBE FILLED?! {} slot {slot}: IMPOSSIBLE (min_out u64::MAX): its exit sells it as any position", b58(mint));
    tg::raise(arbx::alerts::Level::Warning, "dip_lwr3_probe_filled", &b58(mint), "⚠️", "LWR3 PROBE FILLED (impossible)", arbx::alerts::format::Body::new().kv("mint", b58(mint)).txt("its exit sells it"), false);
}

/// dip77: an LWR3 buy that did not fill, closed by its land poll (lr1_resolve_inner's rules, LWR3's budgets)
fn lwr3_resolve(lw: &mut lwr3ctl::Lwr3, p: &LivePos, x: Lr1Pos, land_slot: Option<u64>, fail_fee: u64, err: Option<String>, log: &DipLog) {
    if !x.probe {
        if land_slot.is_some() { lwr3_emit(lw.on_failed(fail_fee), log); } else { lw.not_landed += 1; }
    } else {
        match (x.land, land_slot) {
            (Some((s, idx, fee)), _) => {
                let pos = idx.filter(|_| s == p.dump_slot && p.dump_idx != u64::MAX).map(|i| i as i64 - p.dump_idx as i64);
                lwr3_emit(lw.on_probe_land(fee.unwrap_or(fail_fee), pos, s > p.dump_slot), log);
            }
            (None, Some(s)) => {
                log.w(lr1_probe_rec(p, x.id, Some(s), None, None, err, None, "rpc_poll"));
                lwr3_emit(lw.on_probe_land(fail_fee, None, s > p.dump_slot), log);
            }
            (None, None) => { log.w(lr1_probe_rec(p, x.id, None, None, None, err, None, "rpc_poll")); lw.p_not_landed += 1; }
        }
    }
    lr1ctl::note_drop(x.id);
}

/// dip62s: an LR1 buy landed WITH tokens: live -> its fill budget; a probe (impossible: min_out u64::MAX) -> a loud record and line (the
/// position's own exit sells it like any other)
fn lr1_fill(lr1: &mut lr1ctl::Lr1, l: Lr1Pos, mint: &Pk, slot: u64, via: &'static str, log: &DipLog) {
    if !l.probe { lr1_emit(lr1.on_fill(), log); return; }
    lr1.p_impossible += 1;
    log.w(serde_json::json!({"ev": "lr1_probe_filled", "kind": "lr1probe", "id": l.id, "mint": b58(mint), "slot": slot, "via": via, "t": arbx::feeds::clock::now_ns()}));
    eprintln!("  LR1 PROBE FILLED?! {} slot {slot}: IMPOSSIBLE (min_out u64::MAX): its exit sells it as any position", b58(mint));
    tg::raise(arbx::alerts::Level::Warning, "dip_lr1_probe_filled", &b58(mint), "⚠️", "LR1 PROBE FILLED (impossible)", arbx::alerts::format::Body::new().kv("mint", b58(mint)).txt("its exit sells it"), false);
}

/// dip62s: a probe's lr1_probe record: where it landed after the trigger (same slot: tx positions; later: slots), when, through what
#[allow(clippy::too_many_arguments)]
fn lr1_probe_rec(p: &LivePos, id: u64, slot: Option<u64>, idx: Option<u64>, fee: Option<u64>, err: Option<String>, t_rx: Option<u64>, via: &'static str) -> serde_json::Value {
    let pos = match (slot, idx) { (Some(s), Some(i)) if s == p.dump_slot && p.dump_idx != u64::MAX => Some(i as i64 - p.dump_idx as i64), _ => None };
    let paths = p.vars.iter().find(|v| v.sig_b == p.buy_sig_b).map(|v| v.paths.clone());
    // dip77: an LWR3 probe's record is "lwr3_probe" / "lwr3probe" (its id >= LW_ID_BASE); LR1's unchanged
    let lw = lwr3ctl::is_lw(id);
    serde_json::json!({"ev": if lw { "lwr3_probe" } else { "lr1_probe" }, "kind": if lw { "lwr3probe" } else { "lr1probe" }, "id": id, "mint": b58(&p.mint), "sig": p.buy_sig, "result": if slot.is_some() { "landed_failed" } else { "not_landed" },
        "trigger": {"sig": p.dump_sig, "slot": p.dump_slot, "idx": p.dump_idx, "t": p.t_dump_rx}, "landed": slot.map(|s| serde_json::json!({"slot": s, "idx": idx})),
        "slots_after": slot.map(|s| s as i64 - p.dump_slot as i64), "pos_after_trigger": pos, "next_slot": slot.map(|s| s > p.dump_slot),
        "ms_after_trigger": t_rx.map(|t| (t as i64 - p.t_dump_rx as i64) as f64 / 1e6), "ms_fire_to_seen": t_rx.map(|t| (t as i64 - p.t_fire_ns as i64) as f64 / 1e6),
        "err": err, "fee": fee, "leader": p.leader, "client": p.client, "route": p.route, "paths": paths, "tips": p.tips, "spend": p.spend, "via": via, "t": arbx::feeds::clock::now_ns()})
    // dip71: a mid family probe says so, with its trigger's buy and that slot's buys so far (the offline re-weighting to MOM / LF-B picks:
    // join by mint + slot); a not-landed probe counts as LATE ("late": true). The failed-tx count of the slot is not on the executed feed
    // (it carries our own failed txs only): null
    .as_object().cloned().map(|mut o| {
        if let Some((tsol, nb, nbs, age)) = p.lr1.and_then(|l| l.mid) {
            o.insert("family".into(), "mid".into());
            o.insert("mid".into(), serde_json::json!({"trigger_sol": tsol as f64 / 1e9, "slot_buys_so_far": nb, "slot_buy_sol_so_far": nbs as f64 / 1e9, "age": age,
                "slot_failed_txs": serde_json::Value::Null, "late": slot.is_none_or(|s| s > p.dump_slot)}));
        }
        // dip72: the buyer's table score, the send (recipe, copies with the landed one); nothing noted = dip71's record
        if let Some(n) = lr1ctl::note_get(id) { lr1ctl::probe_note_fields(&mut o, &n, &p.buy_sig, slot, idx, &err); }
        serde_json::Value::Object(o)
    }).unwrap_or_default()
}

/// dip62s: the executed feed saw a probe land (it always fails): its block index, fee, error -> lr1_probe now (its fee is counted when the
/// land poll closes it)
#[allow(clippy::too_many_arguments)]
fn lr1_probe_land(p: &mut LivePos, slot: u64, idx: Option<u64>, fee: Option<u64>, err: Option<String>, t_rx: u64, via: &'static str, log: &DipLog) {
    let Some(mut l) = p.lr1 else { return };
    l.logged = true;
    l.land = Some((slot, idx, fee));
    p.lr1 = Some(l);
    log.w(lr1_probe_rec(p, l.id, Some(slot), idx, fee, err, Some(t_rx), via));
    eprintln!("  {} PROBE LANDED {} slot +{}{} ({} ms after the trigger)", if lwr3ctl::is_lw(l.id) { "LWR3" } else { "LR1" }, b58(&p.mint), slot as i64 - p.dump_slot as i64,
        match idx { Some(i) if slot == p.dump_slot => format!(" position +{}", i as i64 - p.dump_idx as i64), Some(i) => format!(" index {i}"), None => String::new() },
        (t_rx as i64 - p.t_dump_rx as i64) as f64 / 1e6);
}

/// dip62s: an LR1 buy that did not fill, closed by its land poll: live -> its failed fee / not landed; a probe -> its fee, its position
/// (lr1_probe written here when the executed feed did not see it)
fn lr1_resolve(lr1: &mut lr1ctl::Lr1, p: &LivePos, x: Lr1Pos, land_slot: Option<u64>, fail_fee: u64, err: Option<String>, log: &DipLog) {
    // dip76: a paired base probe's final result for its lr1_pair record (lr1_pair off: one empty-map test)
    let side = (x.probe && lr1.pairs.has_pair(x.id)).then(|| lr1pair::Side { landed: match (x.land, land_slot) { (Some((s, i, _)), _) => Some((s, i)), (None, Some(s)) => Some((s, None)), _ => None },
        sig: p.buy_sig.clone(), err: err.clone() });
    lr1_resolve_inner(lr1, p, x, land_slot, fail_fee, err, log);
    if let Some(s) = side { if let Some(r) = lr1.pairs.side_done(x.id, false, s) { log.w(r); } }
    // dip72: the buy is closed: its note goes
    lr1ctl::note_drop(x.id);
}
fn lr1_resolve_inner(lr1: &mut lr1ctl::Lr1, p: &LivePos, x: Lr1Pos, land_slot: Option<u64>, fail_fee: u64, err: Option<String>, log: &DipLog) {
    if !x.probe {
        if land_slot.is_some() { lr1_emit(lr1.on_failed(fail_fee), log); } else { lr1.not_landed += 1; }
        return;
    }
    match (x.land, land_slot) {
        (Some((s, idx, fee)), _) => {
            let pos = idx.filter(|_| s == p.dump_slot && p.dump_idx != u64::MAX).map(|i| i as i64 - p.dump_idx as i64);
            lr1_emit(lr1.on_probe_land(fee.unwrap_or(fail_fee), pos, s > p.dump_slot), log);
        }
        (None, Some(s)) => {
            log.w(lr1_probe_rec(p, x.id, Some(s), None, None, err, None, "rpc_poll"));
            lr1_emit(lr1.on_probe_land(fail_fee, None, s > p.dump_slot), log);
        }
        (None, None) => { log.w(lr1_probe_rec(p, x.id, None, None, None, err, None, "rpc_poll")); lr1.p_not_landed += 1; }
    }
}

/// dip76: the executed feed saw a paired twin land (it always fails; never a position): its block index, fee, error -> its lr1_probe record
/// (its fee is counted when its land poll closes it), as lr1_probe_land does for the base probe
fn lr1_twin_exec(lr1: &mut lr1ctl::Lr1, a: &arbx::feeds::Arrival, own_idx: &mut rustc_hash::FxHashMap<u64, (u64, u64)>, clock2: bool, log: &DipLog) {
    let Some(id) = lr1.pairs.twin_of(&a.tx.sig) else { return };
    let Some(t) = lr1.pairs.twin_mut(id) else { return };
    let p = &mut t.pos;
    let Some(mut l) = p.lr1 else { return };
    if l.logged { return; }
    p.buy_ok = Some(false);
    p.adopt(&a.tx.sig);
    let k8 = u64::from_be_bytes(a.tx.sig[..8].try_into().unwrap());
    let of = arbx::feeds::own_fail_take(&a.tx.sig);
    if clock2 { if let Some(o) = &of { own_idx.insert(k8, (o.slot, o.index)); } }
    let of = of.map(|f| (Some(f.index), f.fee, Some(f.err))).or_else(|| own_idx.get(&k8).map(|x| (Some(x.1), 0, None)));
    let (idx, fee, err) = match of { Some((i, f, e)) => (i, Some(f).filter(|f| *f > 0), e), None => (None, None, None) };
    l.logged = true;
    l.land = Some((a.slot, idx, fee));
    p.lr1 = Some(l);
    log.w(lr1_probe_rec(p, id, Some(a.slot), idx, fee, err, Some(a.t_rx), "exec"));
    eprintln!("  LR1 PAIR TWIN LANDED {} pair {} slot +{}{} ({} ms after the trigger)", b58(&p.mint), t.pair, a.slot as i64 - p.dump_slot as i64,
        match idx { Some(i) if a.slot == p.dump_slot => format!(" position +{}", i as i64 - p.dump_idx as i64), Some(i) => format!(" index {i}"), None => String::new() },
        (a.t_rx as i64 - p.t_dump_rx as i64) as f64 / 1e6);
}

/// dip76: a paired twin's land poll closed it: its lr1_probe record when the executed feed did not write it, its fee into the probes' fee
/// budget, its side of the lr1_pair record; a twin that FILLED (impossible: min_out u64::MAX) is loud: it is no position, nothing sells it
fn lr1_twin_land(lr1: &mut lr1ctl::Lr1, id: u64, l: Landed, log: &DipLog) {
    let Some(mut t) = lr1.pairs.take(id) else { return };
    let err = l.err.as_ref().map(|e| e.to_string());
    log.w(serde_json::json!({"ev": "lr1_pair_poll", "lr1_id": id, "pair": t.pair, "mint": b58(&t.pos.mint), "sig": l.sig, "ok": l.ok, "land_slot": l.land_slot, "via": l.via, "err": l.err}));
    if l.via == "status" { if let Some(b) = bs58::decode(&l.sig).into_vec().ok().and_then(|b| <[u8; 64]>::try_from(b).ok()) { t.pos.adopt(&b); } }
    if l.ok && l.land_slot.is_some() {
        lr1.p_impossible += 1;
        log.w(serde_json::json!({"ev": "lr1_probe_filled", "kind": "lr1probe", "id": id, "pair": t.pair, "twin": true, "mint": b58(&t.pos.mint), "slot": l.land_slot, "via": "rpc_poll",
            "t": arbx::feeds::clock::now_ns()}));
        eprintln!("  LR1 PAIR TWIN FILLED?! {} slot {:?}: IMPOSSIBLE (min_out u64::MAX): the twin is NO position, nothing sells it: sell by hand (--sell-held)", b58(&t.pos.mint), l.land_slot);
        tg::raise(arbx::alerts::Level::Warning, "dip_lr1_twin_filled", &b58(&t.pos.mint), "⚠️", "LR1 PAIR TWIN FILLED (impossible)",
            arbx::alerts::format::Body::new().kv("mint", b58(&t.pos.mint)).txt("the twin is no position: sell by hand (--sell-held)"), false);
    }
    let x = t.pos.lr1.unwrap_or(Lr1Pos { probe: true, id, hold: 1, cu: None, logged: false, land: None, mid: None });
    let landed = match (x.land, l.land_slot) {
        (Some((s, idx, fee)), _) => { lr1_emit(lr1.on_twin_fee(fee.unwrap_or(t.fee_basis)), log); Some((s, idx)) }
        (None, Some(s)) => {
            log.w(lr1_probe_rec(&t.pos, id, Some(s), None, None, err.clone(), None, "rpc_poll"));
            lr1_emit(lr1.on_twin_fee(t.fee_basis), log);
            Some((s, None))
        }
        (None, None) => { log.w(lr1_probe_rec(&t.pos, id, None, None, None, err.clone(), None, "rpc_poll")); None }
    };
    if let Some(r) = lr1.pairs.side_done(t.pair, true, lr1pair::Side { landed, sig: t.pos.buy_sig.clone(), err }) { log.w(r); }
    lr1ctl::note_drop(id);
}

/// dip62s: the paper positions whose slots are complete -> lr1_paper; the book's create slots past (only while LR1 is on)
fn lr1_tick(lr1: &mut lr1ctl::Lr1, slot_now: u64, log: &DipLog) {
    for p in lr1.paper.due(slot_now, 2) {
        let (ga, gn) = (p.tag["greedy_ok"].as_bool().unwrap_or(false), p.tag["greedy_near_ok"].as_bool().unwrap_or(false));
        lr1.paper_done(p.m0, ga, gn);
        let mut r = p.rec;
        r["ev"] = "lr1_paper".into(); r["id"] = p.id.into(); r["mint"] = b58(&p.mint).into(); r["tag"] = p.tag; r["m0"] = serde_json::json!({"plain": p.m0[0], "fol8": p.m0[1], "strict": p.m0[2], "cal": p.m0[3], "fill_strict": p.m0_fill});
        r["t"] = arbx::feeds::clock::now_ns().into();
        log.w(r);
    }
    lr1.book.prune(slot_now);
}

/// dip62r: a record of a hot live regular position gets "kind": "reg" (every other record is unchanged); dip62s: an LR1 one "lr1" /
/// "lr1probe"
fn reg_kind(mut j: serde_json::Value, kind: Option<&'static str>) -> serde_json::Value { if let Some(k) = kind { j["kind"] = k.into(); } j }

#[allow(clippy::too_many_arguments)]
fn on_msg(m: Msg, open: &mut HashMap<Pk, LivePos>, log: &Arc<DipLog>, n_closed: &mut u64, rpc: &Arc<rpc::Rpc>, reg: &mut regctl::Reg, lr1: &mut lr1ctl::Lr1, lwr3: &mut lwr3ctl::Lwr3,
          mut ps: Option<&mut pslive::PsLive>) {
    match m {
        // dip118: routed by the event loop to CREW (never here)
        Msg::Crew(_) => {}
        Msg::Cv(_) => {}
        // PRE-SEND LIVE: routed to the probe by the event loop (never here)
        Msg::Ps(_) => {}
        // dip76: a paired twin's land poll
        Msg::TwinLand(id, l) => lr1_twin_land(lr1, id, l, log),
        // dip80: routed by the event loop to the twin test (never here)
        Msg::Rt(_) => {}
        Msg::Land(mint, l) => {
            let Some(p) = open.get_mut(&mint) else { return };
            log.w(serde_json::json!({"ev": "land_poll", "mint": b58(&mint), "sig": l.sig, "ok": l.ok, "land_slot": l.land_slot, "via": l.via, "err": l.err}));
            if p.land.is_some() { return; }                       // the executed feed saw it first
            // NONCE: the variant whose status the poll found is THE buy (its signature, its one tip). Not when the landing was
            // seen only on the token account (`via` "ata": which variant is unknown; the realized PnL then falls back)
            let var = if l.via == "status" { bs58::decode(&l.sig).into_vec().ok().and_then(|b| <[u8; 64]>::try_from(b).ok()).and_then(|b| p.adopt(&b)) } else { None };
            if l.ok && l.land_slot.is_some() {
                // landed but the executed feed missed our TradeEvent: open with the token count the poll read (or a quote)
                let ls = l.land_slot.unwrap();
                p.land = Some((ls, u64::MAX, 0)); p.buy_ok = Some(true);
                p.tokens = l.tokens.unwrap_or(p.min_out);
                if let Some(pos) = p.pos.as_mut() { pos.landed(p.spend + 5_000 + p.tips, ls); }
                let mut r = reg_kind(with_var(serde_json::json!({"ev": "buy_land", "mint": b58(&mint), "sig": p.buy_sig, "slot": ls, "via": "rpc_poll", "tokens": p.tokens}), var), p.kind());
                pslive::pssend63::react_land(&mint, true, &mut r);
                log.w(r);
                // dip62r: a hot live regular fill (its budget; not counted by --max-buys)
                if p.reg { regctl::REG_LANDED.fetch_add(1, Ordering::SeqCst); reg_emit(reg.on_fill(), log); }
                // dip62s: an LR1 fill (its budget; not counted by --max-buys); a probe can never fill (min_out u64::MAX): loud, sold by its exit
                // dip77: an LWR3 fill (its own budget; not counted by --max-buys)
                // dip118: a CREW fill (its own limits), asked first
                if let Some(l) = p.lr1 { if pslive::ps126_crewlive::is_crew(l.id) { pslive::ps126_crewlive::CREW_LANDED.fetch_add(1, Ordering::SeqCst); if let Some(ps) = ps.as_mut() { ps.crew_lv_fill(&mint, ls, "rpc_poll"); } }
                    else if lwr3ctl::is_lw(l.id) { lwr3ctl::LWR3_LANDED.fetch_add(1, Ordering::SeqCst); lwr3_fill(lwr3, l, &mint, ls, "rpc_poll", log); }
                    else { lr1ctl::LR1_LANDED.fetch_add(1, Ordering::SeqCst); lr1_fill(lr1, l, &mint, ls, "rpc_poll", log); } }
            } else {
                // failed (guard / deadline) or never landed: release and close the record
                // dip62s: an LR1 buy's own CU price (None: --cu-price-micro, every other buy)
                // dip72: a profile buy's own CU limit x price (noted at its fire); every other buy as before
                let fail_fee = p.lr1.and_then(|l| lr1ctl::note_fee(l.id))
                    .unwrap_or_else(|| 5_000 + arg_u64("--cu-limit", 120_000) * p.lr1.and_then(|l| l.cu).unwrap_or_else(|| arg_u64("--cu-price-micro", 3_000_000)) / 1_000_000);
                if let Some(mut pos) = p.pos.take() { if l.land_slot.is_some() { pos.reverted(fail_fee); } else { pos.not_landed(); } }
                let p = open.remove(&mint).unwrap();
                *n_closed += 1;
                log.w(reg_kind(with_var(serde_json::json!({"ev": "close", "mint": b58(&mint), "result": if l.land_slot.is_some() { "buy_failed" } else { "buy_not_landed" }, "buy_sig": p.buy_sig,
                    "dump_sig": p.dump_sig, "err": l.err, "route": p.route, "leader": p.leader, "client": p.client, "score": p.score}), var), p.kind()));
                // dip62r: a hot live regular buy's failed fee into its budget (the run's own accounting above is untouched)
                if p.reg { if l.land_slot.is_some() { reg_emit(reg.on_failed(fail_fee), log); } else { reg.on_not_landed(); } }
                // dip62s: an LR1 buy's failed fee / not landed into its budget; a probe's landing record (when the executed feed did not write it)
                // dip77: an LWR3 buy's failed fee / not landed / probe landing into its own budget
                // dip118: a CREW buy's failed fee / not landed into its own limits, asked first
                if let Some(x) = p.lr1 { if pslive::ps126_crewlive::is_crew(x.id) { if let Some(ps) = ps.as_mut() { ps.crew_lv_failed(&mint, l.land_slot, l.err.as_ref().map(|e| e.to_string())); } }
                    else if lwr3ctl::is_lw(x.id) { lwr3_resolve(lwr3, &p, x, l.land_slot, fail_fee, l.err.as_ref().map(|e| e.to_string()), log); }
                    else { lr1_resolve(lr1, &p, x, l.land_slot, fail_fee, l.err.as_ref().map(|e| e.to_string()), log); } }
                eprintln!("  DIP BUY {} {} ({})", b58(&mint), if l.land_slot.is_some() { "FAILED on chain" } else { "did not land" }, l.err.map(|e| e.to_string()).unwrap_or_default());
            }
        }
        Msg::Sold(mint, out) => {
            let Some(mut p) = open.remove(&mint) else { return };
            *n_closed += 1;
            let sold = out.sold_at.is_some();
            if let Some(mut pos) = p.pos.take() {
                if sold { pos.sold(out.sold_at.unwrap()); }
                pos.realized_done = true;
                let est = p.sell_land.map(|s| s.3 as i64).unwrap_or(0) - p.spend as i64;
                // dip62r: a hot live regular position's realized result comes back to its budget (regctl::rz_hook)
                if p.reg { regctl::rz_watch(mint); }
                // dip62s: an LR1 position's realized result comes back to its budget (lr1ctl::rz_hook)
                // dip77: an LWR3 position's to its own budget (lwr3ctl::rz_hook)
                // dip118: a CREW position's to its own limits (ps126_crewlive::rz_hook), asked first; not sold: the engine's background retry goes on
                if let Some(l) = p.lr1 { if pslive::ps126_crewlive::is_crew(l.id) { pslive::ps126_crewlive::rz_watch(mint); if let Some(ps) = ps.as_mut() { let (why, xs, _, _) = p.exit.unwrap_or(("?", 0, f64::NAN, 0)); ps.crew_lv_sold(&mint, sold, why, xs, out.last_qty); } }
                    else if lwr3ctl::is_lw(l.id) { lwr3ctl::rz_watch(mint); } else { lr1ctl::rz_watch(mint); } }
                spawn_realized_x((**rpc).clone(), mint, p.buy_sig.clone(), out.sigs.clone(), (est, "feed"), Some((p.spend, p.fired_at.elapsed().as_secs_f64(), None, p.tips, 5_000)));
                drop(pos);
            }
            let (why, xslot, xval, _) = p.exit.unwrap_or(("?", 0, f64::NAN, 0));
            let feed_pnl = p.sell_land.map(|s| s.3 as i64 - p.sol_in as i64);
            // NONCE: the variant that landed ("tips" = its one tip: the only one paid)
            let var = p.vars.iter().find(|v| v.sig_b == p.buy_sig_b).map(var_json);
            log.w(reg_kind(with_var(serde_json::json!({"ev": "close", "mint": b58(&mint), "result": if sold { "sold" } else { "UNSOLD" }, "buy_sig": p.buy_sig, "dump_sig": p.dump_sig,
                "dump_slot": p.dump_slot, "dump_idx": p.dump_idx, "land": p.land, "exit_why": why, "exit_slot": xslot, "exit_value": if xval.is_nan() { serde_json::Value::Null } else { serde_json::json!(xval) },
                "sell_land": p.sell_land, "sell_sigs": out.sigs, "sol_in_curve": p.sol_in, "sol_out_curve": p.sell_land.map(|s| s.3), "curve_pnl": feed_pnl,
                "route": p.route, "leader": p.leader, "client": p.client, "tips": p.tips, "spend": p.spend, "score": p.score, "min_out": p.min_out,
                "dump_vsol": p.dump_vsol, "dump_vtok": p.dump_vtok, "held_s": p.fired_at.elapsed().as_secs_f64()}), var), p.kind()));
            eprintln!("  DIP CLOSED {} {} via {why}; curve PnL {}", b58(&mint), if sold { "sold" } else { "UNSOLD" }, feed_pnl.map(|v| format!("{:+.4} SOL", v as f64 / 1e9)).unwrap_or("?".into()));
        }
    }
}

// ---- PRE-SEND SHADOW (--presend-shadow; src/presend.rs, ops/strategies/presend/SHADOW.md) ---------------------------------

/// PRE-SEND SHADOW: one executed tx into the shadow: its creates, then its trades, each with what the reactive bot did on it
/// (`marks`: the dip counters [dumps, in-envelope, picks, fired, M2 picks] before each trade, then after the last one); the
/// feed's clock moves on; the records go to --dip-log (and the short lines to the terminal)
#[allow(clippy::too_many_arguments)]
#[allow(dead_code)] // the engine calls presend_tx_live; the tests call this
fn presend_tx(ps: &mut arbx::presend::Shadow, slot: u64, slot_now: u64, x: &arbx::feeds::ExecInfo, sig: &[u8; 64], t_rx: u64, marks: &[[u64; 5]], log: &DipLog) {
    presend_tx_live(ps, slot, slot_now, x, sig, t_rx, marks, log, None)
}

/// `presend_tx`, and (PRE-SEND LIVE) the shadow's presend_arm records handed to the live probe (parity of the triggers)
#[allow(clippy::too_many_arguments)]
fn presend_tx_live(ps: &mut arbx::presend::Shadow, slot: u64, slot_now: u64, x: &arbx::feeds::ExecInfo, sig: &[u8; 64], t_rx: u64, marks: &[[u64; 5]], log: &DipLog,
                   live: Option<&mut pslive::PsLive>) {
    presend_feed(ps, slot, slot_now, x, sig, t_rx, marks);
    let mut evs = ps.drain();
    if evs.is_empty() { if let Some(l) = live { l.shadow_done(ps.done_slot()); } return; }
    // dip20 QUIET: the shadow's arm / disarm records get what QUIET would have decided (the shadow itself unchanged; nothing without it)
    // dip34 CR-EARNBACK (log-only): every shadow record to the live probe (nothing without --presend-live-cr-earn-log)
    if let Some(l) = live { l.annotate_shadow(&mut evs); for e in evs.iter().filter(|e| e.rec["ev"] == "presend_arm") { l.on_shadow_arm(&e.rec); } for e in evs.iter() { l.on_shadow_rec(&e.rec); } l.shadow_done(ps.done_slot()); }
    // one terminal write and one log flush for all of this call's records
    let lines: String = evs.iter().filter_map(|e| e.line.as_ref()).fold(String::new(), |mut a, l| { a.push_str(l); a.push('\n'); a });
    if !lines.is_empty() { eprint!("{lines}"); }
    log.w_all(evs.into_iter().map(|e| e.rec));
}

/// one executed tx's creates and trades into a pre-send shadow (the reactive bot's marks on each trade as flags), then its clock
#[allow(clippy::too_many_arguments)]
fn presend_feed(ps: &mut arbx::presend::Shadow, slot: u64, slot_now: u64, x: &arbx::feeds::ExecInfo, sig: &[u8; 64], t_rx: u64, marks: &[[u64; 5]]) {
    use arbx::presend::{F_DUMP, F_ENV, F_FIRED, F_M2, F_PICK};
    for c in &x.creates { ps.create(c.mint, slot, c.creator, c.user, x.mayhem, t_rx); }
    let ok = marks.len() == x.trades.len() + 1;
    for (j, e) in x.trades.iter().enumerate() {
        let flags = if ok {
            let (b0, b1) = (marks[j], marks[j + 1]);
            [F_DUMP, F_ENV, F_PICK, F_FIRED, F_M2].iter().enumerate().fold(0u8, |f, (k, &bit)| if b1[k] > b0[k] { f | bit } else { f })
        } else { 0 };
        ps.push(arbx::presend::In { mint: e.mint, s: slot, i: x.index as u32, j: j as i32, sig: *sig, user: e.user, buy: e.buy, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok,
                                    fbps: e.fbps, cbps: e.cbps, t_rx, flags });
    }
    ps.advance(slot_now);
}

/// dip30 WIDE SHADOW (--presend-wide-pct): a second pre-send shadow at a lower whale_pct, LOG ONLY. Its windows whose trigger
/// holding is >= the main shadow's whale_pct are the main shadow's own (dropped here); the rest (P..main%) are written renamed
/// presend_wide_arm / _fill / _exit / _disarm / _skip (same fields as the main shadow's). No terminal lines; counts in the status line.
struct WideShadow { ps: arbx::presend::Shadow, main_pct: f64, keep: rustc_hash::FxHashSet<u64>, arms: u64, fills_c: u64, exits_c: u64, net_c: f64, time: PresendTime }

impl WideShadow {
    fn new(ps: arbx::presend::Shadow, main_pct: f64) -> WideShadow {
        WideShadow { ps, main_pct, keep: Default::default(), arms: 0, fills_c: 0, exits_c: 0, net_c: 0.0, time: PresendTime::default() }
    }

    #[allow(clippy::too_many_arguments)]
    fn tx(&mut self, slot: u64, slot_now: u64, x: &arbx::feeds::ExecInfo, sig: &[u8; 64], t_rx: u64, marks: &[[u64; 5]], log: &DipLog) {
        let t0 = Instant::now();
        presend_feed(&mut self.ps, slot, slot_now, x, sig, t_rx, marks);
        let evs = self.ps.drain();
        if !evs.is_empty() { let recs = self.keep_recs(evs); if !recs.is_empty() { log.w_all(recs.into_iter()); } }
        self.time.add(t0.elapsed().as_secs_f64() * 1e6, x.trades.len());
    }

    /// the run's end: what is buffered is processed, windows still open get the "run_end" disarm
    fn finish(&mut self, log: &DipLog) {
        self.ps.finish();
        let evs = self.ps.drain();
        let recs = self.keep_recs(evs);
        if !recs.is_empty() { log.w_all(recs.into_iter()); }
    }

    /// the records of the windows below the main threshold, renamed presend_wide_*
    fn keep_recs(&mut self, evs: Vec<arbx::presend::Ev>) -> Vec<serde_json::Value> {
        let mut out = Vec::new();
        for e in evs {
            let mut rec = e.rec;
            let ev = rec["ev"].as_str().unwrap_or("").to_string();
            let Some(w) = rec["w"].as_u64() else { continue };
            if ev == "presend_arm" {
                if rec["pct"].as_f64().unwrap_or(f64::MAX) >= self.main_pct { continue; }
                self.keep.insert(w);
                self.arms += 1;
            } else if !self.keep.contains(&w) { continue; }
            if rec["row"] == "c" {
                if ev == "presend_fill" { self.fills_c += 1; }
                if ev == "presend_exit" { self.exits_c += 1; self.net_c += rec["net_cheap"].as_f64().or_else(|| rec["pnl"].as_f64()).unwrap_or(0.0); }
            }
            rec["ev"] = serde_json::json!(ev.replacen("presend_", "presend_wide_", 1));
            out.push(rec);
        }
        out
    }

    fn line(&self) -> String {
        format!(" | WIDE shadow (log only, whale {:.1}..{:.1}%): arms {} row-c fills {} exits {} net(cheap) {:+.3} SOL{}", self.ps.p.whale_pct, self.main_pct, self.arms,
                self.fills_c, self.exits_c, self.net_c, self.time.line())
    }
}

/// PRE-SEND SHADOW: its time per executed tx (microseconds, the last PS_US_KEEP txs), txs and trades fed
#[derive(Default)]
struct PresendTime { us: Vec<f32>, i: usize, calls: u64, trades: u64, total_us: f64, max_us: f64, over50: u64 }
const PS_US_KEEP: usize = 8192;

impl PresendTime {
    fn add(&mut self, us: f64, trades: usize) {
        if self.us.len() < PS_US_KEEP { self.us.push(us as f32); } else { self.us[self.i] = us as f32; self.i = (self.i + 1) % PS_US_KEEP; }
        self.calls += 1; self.trades += trades as u64; self.total_us += us; self.max_us = self.max_us.max(us);
        if us > 50.0 { self.over50 += 1; }
    }
    fn pct(&self) -> (f64, f64) {
        let mut v = self.us.clone();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let q = |p: f64| v.get(((v.len().max(1) - 1) as f64 * p).round() as usize).map(|&x| x as f64).unwrap_or(0.0);
        (q(0.5), q(0.99))
    }
    fn line(&self) -> String {
        let (p50, p99) = self.pct();
        format!(" | {:.1} / {:.1} / {:.0} us per tx p50 / p99 / max, {} over 50 us ({} txs, {} trades, {:.2} us per trade)", p50, p99, self.max_us, self.over50, self.calls,
                self.trades, self.total_us / self.trades.max(1) as f64)
    }
    fn json(&self) -> serde_json::Value {
        let (p50, p99) = self.pct();
        serde_json::json!({"us_p50": p50, "us_p99": p99, "us_max": self.max_us, "over_50us": self.over50, "txs": self.calls, "trades": self.trades,
                           "us_per_trade": self.total_us / self.trades.max(1) as f64})
    }
}

// ---- M2 (--dip-m2; ops/strategies/dipdetect/PORT.md) --------------------------------------------------------------------

/// M2 counters for the status line / run end: in-envelope dumps scored, M2 picks (and how many IMIT1 also picked), dumps not
/// scored (why), the M2 time per scored dump (the dump trade's state update + features + score, microseconds; the last
/// M2_US_KEEP dumps)
#[derive(Default)]
struct M2Stats { scored: u64, picks: u64, both: u64, extra: u64, extra_picks: u64, skipped: HashMap<&'static str, u64>, us: Vec<f32>, us_i: usize }
const M2_US_KEEP: usize = 4096;

impl M2Stats {
    fn time(&mut self, us: f64) {
        if self.us.len() < M2_US_KEEP { self.us.push(us as f32); } else { self.us[self.us_i] = us as f32; self.us_i = (self.us_i + 1) % M2_US_KEEP; }
    }
    fn pct(&self) -> (f64, f64) {
        let mut v = self.us.clone();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let q = |p: f64| v.get(((v.len().max(1) - 1) as f64 * p).round() as usize).map(|&x| x as f64).unwrap_or(0.0);
        (q(0.5), q(0.99))
    }
    fn line(&self, gate: bool) -> String {
        let (p50, p99) = self.pct();
        format!(" | M2 {}: scored {} picks {} (IMIT1 also {}; extra dumps {} picks {}) skipped {:?} | {p50:.0} / {p99:.0} us p50 / p99", if gate { "gate" } else { "shadow" },
            self.scored, self.picks, self.both, self.extra, self.extra_picks, self.skipped)
    }
}

/// The M2 work of ONE dump: the dump trade enters the token's M2 state and, in the envelope, is scored; the "dump" record then
/// carries m2 (score), m2_pick, m2_min, m2_feats (the 25 values, dip_model::FN order), m2_us (time), m2_mode, and m2_skip /
/// m2_gaps when they apply. gate: done at `new`, before the decision (the record is written where it always was). shadow: done
/// when this value is dropped at the end of the trade's iteration, i.e. after the IMIT1 decision and any send; the "dump" record
/// is written then (after the pick / fire records of the same dump; the readers match records by mint + sig).
struct M2Dump<'a> {
    b: &'a arbx::dip_model::Bundle, mt: Option<&'a mut arbx::dip_model::Tok>, t2: arbx::dip_model::Tr, env: bool, gate: bool, min: f64,
    /// an M2 extra dump (no IMIT1 dump event: a later big sell of the slot)
    extra: bool,
    log: &'a DipLog, st: &'a mut M2Stats,
    done: bool, score: Option<f64>, feats: Option<[f64; arbx::dip_model::NF]>, skip: Option<&'static str>, us: f64, gaps: u32, reorders: u32,
    /// shadow: the dump record waiting for the M2 fields; (IMIT1 pass, IMIT1 score, age, sell, drop %, launch ok, dev list)
    rec: Option<serde_json::Value>, info: (bool, f64, f64, f64, f64, bool, bool),
    /// the pick's log line, printed at drop (in gate mode too: never a terminal write ahead of a send)
    line: Option<String>,
    /// B2 (--dip-defer, dip14): the dump record goes through the held records (written after the sends)
    held: Option<&'a Held>,
}

impl<'a> M2Dump<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(b: &'a arbx::dip_model::Bundle, mt: Option<&'a mut arbx::dip_model::Tok>, t2: arbx::dip_model::Tr, env: bool, gate: bool, min: f64, extra: bool,
           log: &'a DipLog, st: &'a mut M2Stats) -> M2Dump<'a> {
        let mut g = M2Dump { b, mt, t2, env, gate, min, extra, log, st, done: false, score: None, feats: None, skip: None, us: 0.0, gaps: 0, reorders: 0, rec: None,
                             info: (false, f64::NAN, 0.0, 0.0, 0.0, false, false), line: None, held: None };
        if gate { g.eval(); }
        g
    }

    /// B2 (--dip-defer, dip14): write the dump record through `h` (None: at once, as dip13)
    fn held(mut self, h: Option<&'a Held>) -> M2Dump<'a> { self.held = h; self }

    /// the dump trade into the M2 state; the features and the score when the dump is in the envelope (once)
    fn eval(&mut self) {
        if self.done { return; }
        self.done = true;
        let t0 = Instant::now();
        match self.mt.as_deref_mut() {
            // the token's create was not seen by this engine (its history is incomplete): never scored
            None => self.skip = Some("no_history"),
            Some(mt) => {
                mt.push(&self.t2, &self.b.sets);
                self.reorders = mt.reorders;
                if self.env {
                    if mt.last_key() != Some((self.t2.s, self.t2.i, self.t2.j)) { self.skip = Some("not_newest"); }
                    else {
                        match mt.features() {
                            Ok(x) => { self.score = Some(self.b.model.score(&x)); self.feats = Some(x); }
                            Err(w) => self.skip = Some(w.as_str()),
                        }
                    }
                }
                self.gaps = mt.gaps;
            }
        }
        self.us = t0.elapsed().as_secs_f64() * 1e6;
        if self.env {
            match self.skip { Some(w) => *self.st.skipped.entry(w).or_default() += 1, None => { self.st.scored += 1; self.st.time(self.us); } }
            if self.extra { self.st.extra += 1; }
        }
    }

    /// the model's verdict (the caller adds the launch check, as for IMIT1)
    fn pick(&self) -> bool { self.score.is_some_and(|s| s >= self.min) }

    /// the in-envelope dump's record (+ what the log line needs): gate writes it now with the M2 fields, shadow keeps it for drop
    #[allow(clippy::too_many_arguments)]
    fn record(&mut self, rec: serde_json::Value, imit_pass: bool, imit_score: f64, age: f64, sell: f64, drop: f64, launch_ok: bool, dev: bool) {
        self.info = (imit_pass, imit_score, age, sell, drop, launch_ok, dev);
        if self.gate { self.finish(rec); } else { self.rec = Some(rec); }
    }

    fn finish(&mut self, mut rec: serde_json::Value) {
        let (imit_pass, imit_score, age, sell, drop, launch_ok, dev) = self.info;
        let pick = launch_ok && self.pick();
        // dip37 HYBRID-2: this scored dump for the pre-send arms (nothing unless the probe turned it on)
        pslive::psh2::note_rec(&rec, self.score);
        rec["m2"] = serde_json::json!(self.score);
        rec["m2_pick"] = serde_json::json!(pick);
        rec["m2_min"] = serde_json::json!(self.min);
        rec["m2_feats"] = serde_json::json!(self.feats.map(|x| x.to_vec()));
        rec["m2_us"] = serde_json::json!((self.us * 10.0).round() / 10.0);
        rec["m2_mode"] = serde_json::json!(if self.gate { "gate" } else { "shadow" });
        if self.gate { rec["imit_pass"] = serde_json::json!(imit_pass); }
        if self.extra { rec["m2_extra"] = serde_json::json!(true); }
        if let Some(w) = self.skip { rec["m2_skip"] = serde_json::json!(w); }
        if self.gaps > 0 { rec["m2_gaps"] = serde_json::json!(self.gaps); }
        if self.reorders > 0 { rec["m2_reorders"] = serde_json::json!(self.reorders); }
        let mint = rec["mint"].as_str().unwrap_or("?").to_string();
        match self.held { Some(h) => h.w(self.log, rec), None => self.log.w(rec) }
        if pick {
            self.st.picks += 1;
            if imit_pass { self.st.both += 1; }
            if self.extra { self.st.extra_picks += 1; }
            self.line = Some(format!("  DIP M2-{} pick {mint} m2 {:+.4} (>= {:.4}) | IMIT1 {imit_score:.3} {} | age {age:.1}s dump {sell:.2} SOL -{drop:.1}%{} | {:.0} us",
                if self.gate { "GATE" } else { "SHADOW" }, self.score.unwrap_or(f64::NAN), self.min,
                if self.extra { "no IMIT1 dump event (later big sell of the slot)" } else if imit_pass { "also picked" } else { "not picked" }, if dev { if self.gate { " | DEV-LIST (IMIT1 decides)" } else { " | DEV-LIST" } } else { "" }, self.us));
        }
    }
}

impl Drop for M2Dump<'_> {
    /// shadow: the M2 work of this dump, after the IMIT1 decision and any send of this iteration (gate: already done)
    fn drop(&mut self) {
        self.eval();
        if let Some(rec) = self.rec.take() { self.finish(rec); }
        if let Some(l) = self.line.take() { eprintln!("{l}"); }
    }
}

#[cfg(test)]
mod m2_tests {
    use super::*;
    use arbx::dip_model::{Bundle, Tok as M2Tok, Tr};

    fn load(p: &str) -> Option<serde_json::Value> { std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok()) }

    /// the M2 flags pass the engine's start-up flag check (a wrong spelling is refused; it is built at run time: a "--..."
    /// literal in this file would itself become a known flag); --dip-m2-min may be negative (it is not an arg_f64 flag)
    #[test]
    fn m2_flags_known() {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<String>>();
        assert!(check_flags(&v(&["snipe_engine", "--dip", "--dip-m2", "/x/m2.json", "--dip-m2-mode", "gate", "--dip-m2-min", "-0.002", "--dip-m2-extra", "off"])).is_ok());
        let wrong = ["-", "-dip-m2-mod"].concat();
        assert!(check_flags(&v(&["snipe_engine", "--dip", &wrong, "gate"])).is_err());
    }

    /// the engine's M2 wiring on the parity tapes: every trade enters the M2 state (non-dump trades directly, the study's
    /// in-envelope dump rows through M2Dump, as dipmode does), in shadow AND gate mode. Both modes give the study's exact score in
    /// the "dump" record; shadow writes the record only when the M2Dump is dropped (after the decision), gate before; a token
    /// with no M2 state is skipped as no_history.
    #[test]
    fn m2_dump_records_shadow_and_gate() {
        let root = env!("CARGO_MANIFEST_DIR");
        let (Some(par), Ok(b)) = (load(&format!("{root}/testdata/dip_m2_parity.json")), Bundle::load(&format!("{root}/testdata/dip_m2_bundle.json"))) else {
            eprintln!("M2 parity data missing: skipped"); return;
        };
        let dir = std::env::temp_dir().join(format!("m2_tests_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for gate in [false, true] {
            let p = dir.join(format!("dip_{gate}.jsonl"));
            let _ = std::fs::remove_file(&p);
            let log = DipLog::open(Some(p.to_string_lossy().to_string())).unwrap();
            let mut st = M2Stats::default();
            let (mut want, mut n_env) = (Vec::<(String, f64)>::new(), 0usize);
            for tk in par["tokens"].as_array().unwrap().iter().take(60) {
                let s0 = tk["launch"]["slot"].as_u64().unwrap();
                let mut mt = M2Tok::new(s0);
                let dumps: HashMap<usize, &serde_json::Value> = tk["dumps"].as_array().unwrap().iter().filter(|d| d["env"].as_bool().unwrap()).map(|d| (d["k"].as_u64().unwrap() as usize, d)).collect();
                for (k, r) in tk["trades"].as_array().unwrap().iter().enumerate() {
                    let user: Pk = bs58::decode(r[4].as_str().unwrap()).into_vec().unwrap().try_into().unwrap();
                    let t2 = Tr { s: r[0].as_u64().unwrap(), i: r[1].as_u64().unwrap() as u32, j: r[2].as_i64().unwrap() as i32, buy: r[5].as_bool().unwrap(),
                                  sol: r[6].as_u64().unwrap(), tok: r[7].as_u64().unwrap(), vsol: r[8].as_u64().unwrap(), vtok: r[9].as_u64().unwrap(), user };
                    let Some(d) = dumps.get(&k) else { mt.push(&t2, &b.sets); continue };
                    n_env += 1;
                    let sig = format!("{}:{k}", tk["mint"].as_str().unwrap());
                    let before = std::fs::read_to_string(&p).unwrap_or_default().lines().count();
                    {
                        let mut g = M2Dump::new(&b, Some(&mut mt), t2, true, gate, b.thr_default, false, &log, &mut st);
                        assert_eq!(g.score.is_some(), gate, "gate scores at new(), shadow at drop");
                        g.record(serde_json::json!({"ev": "dump", "mint": tk["mint"], "sig": sig}), false, 0.0, 10.0, 1.5, 6.0, true, false);
                        let mid = std::fs::read_to_string(&p).unwrap_or_default().lines().count();
                        assert_eq!(mid, before + gate as usize, "gate writes the record at once, shadow at drop");
                    }
                    want.push((sig, d["score"].as_str().unwrap().parse::<f64>().unwrap()));
                }
            }
            // a dump of a token the engine has no M2 state for
            {
                let t2 = Tr { s: 1, i: 0, j: 0, buy: false, sol: 2_000_000_000, tok: 1, vsol: 40_000_000_000, vtok: 800_000_000_000_000, user: [9; 32] };
                let mut g = M2Dump::new(&b, None, t2, true, gate, b.thr_default, false, &log, &mut st);
                g.record(serde_json::json!({"ev": "dump", "mint": "none", "sig": "none"}), false, 0.0, 10.0, 1.5, 6.0, true, false);
            }
            drop(log);
            let text = std::fs::read_to_string(&p).unwrap();
            let recs: Vec<serde_json::Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
            assert_eq!(recs.len(), want.len() + 1);
            let by: HashMap<String, &serde_json::Value> = recs.iter().map(|r| (r["sig"].as_str().unwrap().to_string(), r)).collect();
            // the score as WRITTEN (serde_json's reader can be 1 ulp off; Python's and Rust's str::parse are exact)
            let raw: HashMap<String, f64> = text.lines().filter_map(|l| {
                let v: serde_json::Value = serde_json::from_str(l).ok()?;
                let i = l.find("\"m2\":")? + 5;
                let n: String = l[i..].chars().take_while(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E')).collect();
                Some((v["sig"].as_str()?.to_string(), n.parse::<f64>().ok()?))
            }).collect();
            let mut picks = 0;
            for (sig, s) in &want {
                let r = by[sig];
                assert_eq!(raw[sig], *s, "record score == study score ({sig})");
                assert_eq!(r["m2_feats"].as_array().unwrap().len(), 25);
                assert_eq!(r["m2_pick"].as_bool().unwrap(), *s >= b.thr_default);
                assert_eq!(r["m2_mode"].as_str().unwrap(), if gate { "gate" } else { "shadow" });
                picks += (*s >= b.thr_default) as u64;
            }
            assert_eq!(by["none"]["m2_skip"].as_str(), Some("no_history"));
            assert!(by["none"]["m2"].is_null());
            assert_eq!((st.scored as usize, st.picks), (n_env, picks));
            assert_eq!(st.skipped.get("no_history"), Some(&1));
            eprintln!("m2 wiring ({}): {} in-envelope dumps scored, {} picks, status{}", if gate { "gate" } else { "shadow" }, st.scored, st.picks, st.line(gate));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod presend_tests {
    use super::*;

    fn load(p: &str) -> Option<serde_json::Value> { std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok()) }
    fn pk32(s: &str) -> Pk { bs58::decode(s).into_vec().unwrap().try_into().unwrap() }

    /// the pre-send flags pass the start-up check with their values; a wrong spelling (built at run time: a "--..." literal in
    /// this file would itself become a known flag) or a non-number is refused
    #[test]
    fn presend_flags_known() {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<String>>();
        assert!(check_flags(&v(&["snipe_engine", "--dip", "--presend-shadow", "--presend-whale-pct", "5", "--presend-window-slots", "10", "--presend-drop", "0.12",
            "--presend-ref-ms", "50", "--presend-live-ms", "50", "--presend-size-sol", "0.55", "--presend-exit-slots", "2", "--presend-tp", "0.10", "--presend-sl", "0.20"])).is_ok());
        let wrong = ["-", "-presend-shadw"].concat();
        assert!(check_flags(&v(&["snipe_engine", "--dip", &wrong])).is_err());
        let wrong2 = ["-", "-presend-whale"].concat();
        assert!(check_flags(&v(&["snipe_engine", "--dip", "--presend-shadow", &wrong2, "5"])).is_err());
        assert!(check_flags(&v(&["snipe_engine", "--dip", "--presend-shadow", "--presend-drop", "x"])).is_err());
        assert!(check_flags(&v(&["snipe_engine", "--dip", "--presend-shadow", "--presend-drop", "-0.1"])).is_err());
        assert!(check_flags(&v(&["snipe_engine", "--dip", "--presend-shadow", "--presend-window-slots", "1.5"])).is_err());
        assert!(arbx::presend::Params { drop: 1.5, ..Default::default() }.check().is_err());
        assert!(arbx::presend::Params::default().check().is_ok());
    }

    /// a parity token's executed txs as the engine's feed delivers them: (slot, tx index, signature, ExecInfo) in chain order, the
    /// create in its own tx
    fn token_txs(tk: &serde_json::Value) -> (Pk, Vec<(u64, u64, [u8; 64], arbx::feeds::ExecInfo)>) {
        let mint = pk32(tk["mint"].as_str().unwrap());
        let users: Vec<Pk> = tk["users"].as_array().unwrap().iter().map(|u| pk32(u.as_str().unwrap())).collect();
        let la = &tk["launch"];
        let signer = pk32(la["user"].as_str().unwrap());
        let creator = la["creator"].as_str().map(pk32).unwrap_or(signer);
        let (cs, ci) = (la["slot"].as_u64().unwrap(), la["idx"].as_u64().unwrap_or(0));
        let mut txs: Vec<(u64, u64, [u8; 64], arbx::feeds::ExecInfo)> = Vec::new();
        for r in tk["trades"].as_array().unwrap() {
            let (s, i) = (r[0].as_u64().unwrap(), r[1].as_u64().unwrap());
            if txs.last().map(|t| (t.0, t.1)) != Some((s, i)) {
                let sig: [u8; 64] = bs58::decode(r[3].as_str().unwrap()).into_vec().unwrap().try_into().unwrap();
                txs.push((s, i, sig, arbx::feeds::ExecInfo { index: i, fee: 5000, ok: true, trades: Vec::new(), creates: Vec::new(), mayhem: false }));
            }
            txs.last_mut().unwrap().3.trades.push(arbx::dip::TradeEvent { mint, sol: r[6].as_u64().unwrap(), tok: r[7].as_u64().unwrap(), buy: r[5].as_u64().unwrap() == 1,
                user: users[r[4].as_u64().unwrap() as usize], vsol: r[8].as_u64().unwrap(), vtok: r[9].as_u64().unwrap(), fbps: r[10].as_u64().unwrap_or(0), cbps: r[11].as_u64().unwrap_or(0) });
        }
        let cev = arbx::dip::CreateEvent { mint, bonding_curve: [0; 32], user: signer, creator };
        match txs.iter_mut().find(|t| (t.0, t.1) == (cs, ci)) {
            Some(t) => t.3.creates.push(cev),
            None => { let pos = txs.iter().position(|t| (t.0, t.1) > (cs, ci)).unwrap_or(txs.len());
                      txs.insert(pos, (cs, ci, [1; 64], arbx::feeds::ExecInfo { index: ci, fee: 5000, ok: true, trades: Vec::new(), creates: vec![cev], mayhem: false })); }
        }
        (mint, txs)
    }

    /// TIMING of the engine's wiring on a whole study day (PRESEND_PARITY_FULL=FILE from ps12_parity.py --full R4): every token's
    /// txs merged in chain order, each through `presend_tx` as the engine calls it (records written to a file): time per call
    #[test]
    fn presend_tx_timing_full_day() {
        let Ok(path) = std::env::var("PRESEND_PARITY_FULL") else { eprintln!("PRESEND_PARITY_FULL not set: skipped"); return; };
        let par = load(&path).expect("PRESEND_PARITY_FULL unreadable");
        let mut all: Vec<(u64, u64, [u8; 64], arbx::feeds::ExecInfo)> = Vec::new();
        for tk in par["tokens"].as_array().unwrap() { all.extend(token_txs(tk).1); }
        all.sort_by_key(|t| (t.0, t.1));
        let dir = std::env::temp_dir().join(format!("presend_timing_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("dip.jsonl");
        // PRESEND_TIMING_NOLOG=1: the same without a log file (the shadow's own work only)
        let nolog = std::env::var("PRESEND_TIMING_NOLOG").is_ok();
        let log = DipLog::open(if nolog { None } else { Some(p.to_string_lossy().to_string()) }).unwrap();
        let mut ps = arbx::presend::Shadow::new(arbx::presend::Params::default());
        let mut tm = PresendTime::default();
        let mut slot_now = 0u64;
        let mut marks: Vec<[u64; 5]> = Vec::new();
        for (s, _, sig, x) in &all {
            slot_now = slot_now.max(*s);
            let t0 = Instant::now();
            for _ in 0..=x.trades.len() { marks.push([0; 5]); }
            presend_tx(&mut ps, *s, slot_now, x, sig, 1, &marks, &log);
            marks.clear();
            tm.add(t0.elapsed().as_secs_f64() * 1e6, x.trades.len());
        }
        ps.finish();
        for ev in ps.drain() { log.w(ev.rec); }
        drop(log);
        let n = std::fs::read_to_string(&p).map(|t| t.lines().count()).unwrap_or(0);
        // the library alone (no records written, no terminal lines), twice in this process: the second pass runs on warm memory
        // (a long-running engine's case: freed memory is reused)
        for pass in 1..=2 {
            let mut ps2 = arbx::presend::Shadow::new(arbx::presend::Params::default());
            let (mut t_lib, mut slow, mut slow_adv, mut worst) = (PresendTime::default(), 0u64, 0u64, (0f64, 0usize, 0u64));
            let mut sn = 0u64;
            for (s, _, sig, x) in &all {
                let adv = *s > sn; sn = sn.max(*s);
                let t0 = Instant::now();
                for c in &x.creates { ps2.create(c.mint, *s, c.creator, c.user, false, 1); }
                for (j, e) in x.trades.iter().enumerate() {
                    ps2.push(arbx::presend::In { mint: e.mint, s: *s, i: x.index as u32, j: j as i32, sig: *sig, user: e.user, buy: e.buy, sol: e.sol, tok: e.tok, vsol: e.vsol,
                                                 vtok: e.vtok, fbps: e.fbps, cbps: e.cbps, t_rx: 1, flags: 0 });
                }
                ps2.advance(sn);
                let nev = ps2.drain().len();
                let us = t0.elapsed().as_secs_f64() * 1e6;
                t_lib.add(us, x.trades.len());
                if us > 50.0 { slow += 1; if adv { slow_adv += 1; } if us > worst.0 { worst = (us, nev, *s); } }
            }
            eprintln!("presend library alone, pass {pass}:{} | over 50 us: {slow} ({slow_adv} on a new slot), worst {:.0} us ({} records then)", t_lib.line(), worst.0, worst.1);
        }
        let _ = std::fs::remove_dir_all(&dir);
        eprintln!("presend wiring timing: {} executed txs{} | {n} records{}", all.len(), tm.line(), ps.line());
    }

    /// the engine's wiring (`presend_tx`, one executed tx at a time) writes exactly the library's records to --dip-log, and the
    /// reactive bot's marks on a trade reach the fill records of that trade only
    #[test]
    fn presend_tx_records() {
        let root = env!("CARGO_MANIFEST_DIR");
        let Some(par) = load(&format!("{root}/testdata/presend_parity.json")) else { eprintln!("presend_parity.json missing: skipped"); return; };
        let dir = std::env::temp_dir().join(format!("presend_tests_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (mut n_tok, mut n_recs, mut n_marked) = (0, 0, 0);
        for tk in par["tokens"].as_array().unwrap() {
            if !tk["windows"].as_array().unwrap().iter().any(|w| w["rows"]["c"]["fill"]["valid"].as_bool() == Some(true) && w["rows"]["c"]["armed"].as_bool() == Some(true)) { continue; }
            if n_tok == 25 { break; }
            n_tok += 1;
            let (mint, txs) = token_txs(tk);
            // run 1: no marks; the first row-c fill's crossing trade becomes the marked trade of run 2
            // the lines as written (compared as text: serde_json's reader can be 1 ulp off; Python's, the evaluator's, is exact)
            let run = |mark: Option<(u64, u64, i64)>, path: &std::path::Path| -> Vec<String> {
                let _ = std::fs::remove_file(path);
                let log = DipLog::open(Some(path.to_string_lossy().to_string())).unwrap();
                let mut ps = arbx::presend::Shadow::new(arbx::presend::Params::default());
                for (s, i, sig, x) in &txs {
                    let mut c = [0u64; 5]; let mut marks = Vec::new();
                    for j in 0..x.trades.len() {
                        marks.push(c);
                        if mark == Some((*s, *i, j as i64)) { for v in c.iter_mut() { *v += 1; } }
                    }
                    marks.push(c);
                    presend_tx(&mut ps, *s, *s, x, sig, 7, &marks, &log);
                }
                ps.complete();
                for ev in ps.drain() { log.w(ev.rec); }
                drop(log);
                std::fs::read_to_string(path).unwrap().lines().map(|l| l.to_string()).collect()
            };
            let parse = |v: &[String]| -> Vec<serde_json::Value> { v.iter().map(|l| serde_json::from_str(l).unwrap()).collect() };
            let p = dir.join("dip.jsonl");
            let r1s = run(None, &p);
            let r1 = parse(&r1s);
            let f = r1.iter().find(|r| r["ev"] == "presend_fill" && r["row"] == "c").expect("the study fills row c on this token");
            let mark = (f["x"]["slot"].as_u64().unwrap(), f["x"]["idx"].as_u64().unwrap(), f["x"]["j"].as_i64().unwrap());
            let r2 = parse(&run(Some(mark), &p));
            // the library's own records for the same feed
            let mut ps = arbx::presend::Shadow::new(arbx::presend::Params::default());
            for (s, _, sig, x) in &txs {
                for c in &x.creates { ps.create(c.mint, *s, c.creator, c.user, false, 7); }
                for (j, e) in x.trades.iter().enumerate() {
                    ps.push(arbx::presend::In { mint, s: *s, i: x.index as u32, j: j as i32, sig: *sig, user: e.user, buy: e.buy, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok,
                                                fbps: e.fbps, cbps: e.cbps, t_rx: 7, flags: 0 });
                }
                ps.advance(*s);
            }
            ps.complete();
            let lib: Vec<String> = ps.drain().into_iter().map(|e| e.rec.to_string()).collect();
            assert_eq!(r1s, lib, "the engine's records differ from the library's ({})", tk["mint"]);
            assert_eq!(r1.len(), r2.len());
            for (a, b) in r1.iter().zip(r2.iter()) {
                if a["ev"] == "presend_fill" {
                    let on = (a["x"]["slot"].as_u64().unwrap(), a["x"]["idx"].as_u64().unwrap(), a["x"]["j"].as_i64().unwrap()) == mark;
                    for k in ["dump", "env", "pick", "fired", "m2"] {
                        assert_eq!(a["imit"][k], false);
                        assert_eq!(b["imit"][k], on, "mark {k} on the fill at {mark:?}");
                    }
                    n_marked += on as usize;
                    let (mut a2, mut b2) = (a.clone(), b.clone());
                    a2["imit"] = serde_json::Value::Null; b2["imit"] = serde_json::Value::Null;
                    assert_eq!(a2, b2);
                } else { assert_eq!(a, b); }
            }
            n_recs += r1.len();
        }
        let _ = std::fs::remove_dir_all(&dir);
        eprintln!("presend wiring: {n_tok} tokens, {n_recs} records identical to the library's, {n_marked} fill records carry the reactive bot's marks");
        assert!(n_tok >= 10 && n_marked >= 10);
    }

    /// dip30 WIDE SHADOW: on the study tapes, (1) the main shadow's records are byte-identical with the wide shadow wired beside it,
    /// (2) every wide record is presend_wide_*, (3) every wide arm's holding is in [wide pct, main pct), (4) the wide shadow's arms
    /// are exactly a whale_pct-3 shadow's arms below 5% (same window ids, same fields) and its later records belong to kept windows only
    #[test]
    fn presend_wide_shadow() {
        let root = env!("CARGO_MANIFEST_DIR");
        let Some(par) = load(&format!("{root}/testdata/presend_parity.json")) else { eprintln!("presend_parity.json missing: skipped"); return; };
        let dir = std::env::temp_dir().join(format!("presend_wide_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let read = |p: &std::path::Path| -> Vec<serde_json::Value> {
            std::fs::read_to_string(p).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
        };
        let (mut n_tok, mut n_wide_arms, mut n_wide_recs, mut n_main) = (0, 0, 0, 0);
        for tk in par["tokens"].as_array().unwrap() {
            if n_tok == 60 { break; }
            n_tok += 1;
            let (_, txs) = token_txs(tk);
            let run = |wide: bool, p: &std::path::Path| -> Vec<serde_json::Value> {
                let _ = std::fs::remove_file(p);
                let log = DipLog::open(Some(p.to_string_lossy().to_string())).unwrap();
                let mut ps = arbx::presend::Shadow::new(arbx::presend::Params::default());
                let mut wd = wide.then(|| WideShadow::new(arbx::presend::Shadow::new(arbx::presend::Params { whale_pct: 3.0, ..Default::default() }), 5.0));
                for (s, _, sig, x) in &txs {
                    let marks = vec![[0u64; 5]; x.trades.len() + 1];
                    presend_tx(&mut ps, *s, *s, x, sig, 7, &marks, &log);
                    if let Some(w) = wd.as_mut() { w.tx(*s, *s, x, sig, 7, &marks, &log); }
                }
                ps.finish();
                for ev in ps.drain() { log.w(ev.rec); }
                if let Some(w) = wd.as_mut() { w.finish(&log); }
                drop(log);
                read(p)
            };
            let p = dir.join("dip.jsonl");
            let off = run(false, &p);
            let on = run(true, &p);
            let (main_on, wide): (Vec<_>, Vec<_>) = on.into_iter().partition(|r| !r["ev"].as_str().unwrap().starts_with("presend_wide_"));
            assert_eq!(off, main_on, "the main shadow's records changed with the wide shadow on ({})", tk["mint"]);
            // a plain whale_pct-3 shadow on the same tape: its arms below 5% are the wide shadow's arms
            let mut ref3 = arbx::presend::Shadow::new(arbx::presend::Params { whale_pct: 3.0, ..Default::default() });
            for (s, _, sig, x) in &txs { presend_feed(&mut ref3, *s, *s, x, sig, 7, &vec![[0u64; 5]; x.trades.len() + 1]); }
            ref3.finish();
            let want: Vec<serde_json::Value> = ref3.drain().into_iter().map(|e| e.rec).filter(|r| r["ev"] == "presend_arm" && r["pct"].as_f64().unwrap() < 5.0).collect();
            let got: Vec<serde_json::Value> = wide.iter().filter(|r| r["ev"] == "presend_wide_arm").map(|r| { let mut r = r.clone(); r["ev"] = "presend_arm".into(); r }).collect();
            // read back from the log, serde_json's float parse can be 1 ulp off: compare the floats at 12 significant digits
            fn norm(v: &serde_json::Value) -> serde_json::Value {
                match v {
                    serde_json::Value::Number(n) if n.is_f64() => serde_json::json!(format!("{:.11e}", n.as_f64().unwrap())),
                    serde_json::Value::Object(m) => serde_json::Value::Object(m.iter().map(|(k, x)| (k.clone(), norm(x))).collect()),
                    serde_json::Value::Array(a) => serde_json::Value::Array(a.iter().map(norm).collect()),
                    x => x.clone(),
                }
            }
            let (want, got): (Vec<_>, Vec<_>) = (want.iter().map(norm).collect(), got.iter().map(norm).collect());
            assert_eq!(want, got, "wide arms differ from a 3% shadow's arms below 5% ({})", tk["mint"]);
            let kept: std::collections::HashSet<u64> = got.iter().map(|r| r["w"].as_u64().unwrap()).collect();
            for r in &wide {
                let pct = r["pct"].as_f64();
                if r["ev"] == "presend_wide_arm" { assert!(pct.unwrap() >= 3.0 && pct.unwrap() < 5.0, "{r}"); }
                assert!(kept.contains(&r["w"].as_u64().unwrap()), "a wide record of a dropped window: {r}");
            }
            n_wide_arms += got.len(); n_wide_recs += wide.len(); n_main += main_on.len();
        }
        let _ = std::fs::remove_dir_all(&dir);
        eprintln!("presend wide shadow: {n_tok} tokens, main records unchanged ({n_main}), {n_wide_arms} wide arms, {n_wide_recs} wide records");
        assert!(n_tok >= 10 && n_wide_arms >= 1);
    }
}

#[cfg(test)]
mod defer_tests {
    use super::*;

    /// B2 (dip14) MEASUREMENT, run by hand: `cargo test --release --bin snipe_engine defer_hot_path_cost -- --ignored --nocapture`.
    /// The executed path's dump + pick records (the same json! expressions, realistic values) built and written to a --dip-log file
    /// (a) at once with a flush each, as dip13 does before the sends, (b) held (built only; the write happens after the sends);
    /// and the per-buy key derivations prepare does (fast vs dalek ATA). Times per buy, this machine.
    #[test]
    #[ignore]
    fn defer_hot_path_cost() {
        let dir = std::env::temp_dir().join(format!("defer_cost_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("dip.jsonl");
        let log = DipLog::open(Some(p.to_string_lossy().to_string())).unwrap();
        let n = 3000usize;
        let feats: [f64; 42] = std::array::from_fn(|i| (i as f64 * 1.37).sin() * 100.0 + 0.123456789);
        let mint: Pk = [7; 32];
        let sig = "4YsCCYitRJQ2wr1r6bnjeQjLhCKafYvo5bH1UNsg3TLnSFzaQu1Jxe1nXoRwYRiYbcmaXXBrRfRNze9AgasL2Ffc".to_string();
        let paths = vec!["nozomi".to_string(), "helius-swqos".to_string(), "landx-fra3".to_string(), "staked-rpc".to_string()];
        let build = |i: usize| -> (serde_json::Value, serde_json::Value) {
            let dump_rec = serde_json::json!({"ev": "dump", "mint": b58(&mint), "sig": sig, "slot": 461066304u64 + i as u64, "idx": 210, "t": 1792890727605937418u64 + i as u64,
                "age": feats[0], "sell": feats[1], "drop_pct": feats[2], "score": -0.7893482073165923, "thr": 0.21088520504965255, "pass": true, "launch_ok": true,
                "vsol": 32881911007u64, "vtok": 978957701200960u64, "dev": false});
            let kind = Some(serde_json::json!({"v2": true, "mayhem": false, "cashback": false, "holder": true, "cfee_bps": 0}));
            let pick = serde_json::json!({"ev": "pick", "mint": b58(&mint), "sig": sig, "slot": 461066304u64 + i as u64, "idx": 210, "t": 1792890727605937418u64, "score": 0.73, "age": 7.42,
                "min_out": 1840809047694u64, "route": "route:harmonic", "leader": "5ZqveVffQPiUbkjBg4KD9kib1MKHLqiFno4ke9jSq9qk", "client": "HarmonicAgave",
                "paths": paths.clone(), "kind": kind, "feats": feats.to_vec(), "dev": false, "spend": 350_000_000u64});
            (dump_rec, pick)
        };
        let pct = |v: &mut Vec<f64>, q: f64| { v.sort_by(|a, b| a.partial_cmp(b).unwrap()); v[((v.len() - 1) as f64 * q) as usize] };
        // warm up
        for i in 0..200 { let (a, b) = build(i); log.w(a); log.w(b); }
        let (mut inline, mut built, mut ata_d, mut ata_f) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let held = Held { on: true, v: std::cell::RefCell::new(Vec::new()) };
        for i in 0..n {
            let t0 = Instant::now();
            let (a, b) = build(i);
            log.w(a); log.w(b);
            inline.push(t0.elapsed().as_secs_f64() * 1e6);
            let t1 = Instant::now();
            let (a, b) = build(i);
            held.w(&log, a); held.w(&log, b);
            built.push(t1.elapsed().as_secs_f64() * 1e6);
            held.flush(&log);                       // after the sends: not on the hot path
            let user: Pk = [9; 32];
            let m: Pk = { let mut x = [0u8; 32]; x[..8].copy_from_slice(&(i as u64).to_le_bytes()); x[31] = 3; x };
            let t2 = Instant::now();
            let _ = (pda::ata(&m, &snipe_build::WSOL, &pda::TOKEN_PROGRAM), pda::ata(&user, &m, &pda::TOKEN_2022));
            ata_d.push(t2.elapsed().as_secs_f64() * 1e6);
            let t3 = Instant::now();
            let _ = (arbx::fast::ata_fast(&m, &snipe_build::WSOL, &pda::TOKEN_PROGRAM), arbx::fast::ata_fast(&user, &m, &pda::TOKEN_2022));
            ata_f.push(t3.elapsed().as_secs_f64() * 1e6);
        }
        drop(log);
        let lines = std::fs::read_to_string(&p).unwrap().lines().count();
        eprintln!("B2 hot-path cost per buy ({n} buys, this machine, µs p50 / p90 / p99):");
        eprintln!("  dump + pick records built AND written + flushed (dip13, before the sends): {:.1} / {:.1} / {:.1}", pct(&mut inline, 0.5), pct(&mut inline, 0.9), pct(&mut inline, 0.99));
        eprintln!("  the same records only built (--dip-defer: written after the sends):       {:.1} / {:.1} / {:.1}", pct(&mut built, 0.5), pct(&mut built, 0.9), pct(&mut built, 0.99));
        eprintln!("  the two ATAs of a buy, dalek / fast derive:                               {:.1} / {:.1}", pct(&mut ata_d, 0.5), pct(&mut ata_f, 0.5));
        assert_eq!(lines, 400 + 4 * n);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// D1 (dip14): timing_rec2 on a synthetic slot: PoH position = hashes / the slot's total, the block clocks with the real size
    /// and 400, the entries feed's and every feed's arrival differences, both block indexes
    #[test]
    fn clock2_timing_record() {
        let pi = arbx::feeds::poh_index();
        let slot = 4_000_000_123u64;
        let (mut ds, mut bs) = ([0u8; 64], [0u8; 64]);
        ds[..8].copy_from_slice(&0xD00Du64.to_be_bytes()); bs[..8].copy_from_slice(&0xB0B0u64.to_be_bytes());
        let ph = |h: u64| arbx::feeds::entries::Poh { slot, hashes: h, ticks: 0, hpt: 400 };
        pi.insert_many(&[(0xD00D, ph(100))], 3, 1_000_000);
        pi.insert_many(&[(0xB0B0, ph(300))], 3, 21_000_000);
        pi.slot_note(arbx::feeds::SlotTot { slot, feed: 3, hashes: 400, ticks: 1, entries: 50, txs: 800, t_first: 0, t_last: 0, valid: true });
        let p = Pend { kind: "fire", mint: "m".into(), buy_sig: bs58::encode(bs).into_string(), dump_sig_b: ds, buy_sig_b: bs, t_dump_rx: 2_000_000, t_fire: 3_000_000,
                       due: Instant::now(), more: Vec::new(), via: "shred", win: None, tag: 0 };
        let names = vec!["kaldera".to_string(), "turbo-kaldera".to_string(), "kaldera-tx".to_string(), "erpc".to_string()];
        let mut first = rustc_hash::FxHashMap::default(); first.insert(0xD00Du64, (1_500_000u64, 0u16)); first.insert(0xB0B0u64, (20_500_000u64, 1u16));
        let mut fs = rustc_hash::FxHashMap::default();
        fs.insert(0xD00Du64, [1_500_000u64, 1_600_000, 2_000_000, 1_000_000, 0, 0, 0, 0]);
        fs.insert(0xB0B0u64, [20_700_000u64, 20_500_000, 22_000_000, 21_000_000, 0, 0, 0, 0]);
        let mut ex = rustc_hash::FxHashMap::default(); ex.insert(0xD00Du64, (slot, 200u64));
        let mut ow = rustc_hash::FxHashMap::default(); ow.insert(0xB0B0u64, (slot, 600u64));
        let j = timing_rec2(&p, &first, &names, &fs, &ex, &ow);
        let c = &j["clock2"];
        let sm = j["slot_ms"].as_f64().unwrap();
        assert_eq!(j["via"], "shred");
        assert_eq!((c["dump_idx"].as_u64(), c["buy_idx"].as_u64(), c["dump_slot_txs"].as_u64()), (Some(200), Some(600), Some(800)));
        assert_eq!((c["dump_pos"].as_f64(), c["buy_pos"].as_f64()), (Some(0.25), Some(0.75)));
        assert!((c["land_ms_pos"].as_f64().unwrap() - 0.5 * sm).abs() < 1e-9);
        assert!((c["land_ms_bmix"].as_f64().unwrap() - (600.0 / 800.0 - 200.0 / 800.0) * sm).abs() < 1e-9);
        assert!((c["land_ms_b400"].as_f64().unwrap() - (600.0 / 601.0 - 200.0 / 400.0) * sm).abs() < 1e-9);
        assert_eq!(c["land_ms_ent"].as_f64(), Some(20.0));
        assert_eq!(c["feeds"]["kaldera"][2].as_f64(), Some(19.2));
        assert_eq!(c["feeds"]["kaldera-tx"][2].as_f64(), Some(20.0));
        assert!(c["feeds"].get("x").is_none());
    }

    /// B2 (dip14): the token's keys derived once (var_keys_of) = the per-buy derivation, dalek and fast, create_v2 or not
    #[test]
    fn var_keys_equal_per_buy_derivation() {
        let user: Pk = [0x42; 32];
        for i in 0..300u64 {
            let mut m = [0u8; 32]; m[..8].copy_from_slice(&i.to_le_bytes()); m[31] = 0x5a;
            let mut l = snipe_build::launch_from_target(m, [7u8; 32]);
            if i % 2 == 0 { l.is_create_v2 = false; }
            let bc = l.bonding_curve;
            let abc = if l.is_create_v2 { l.assoc_bonding_curve } else { pda::ata(&bc, &l.mint, &pda::TOKEN_2022) };
            let want: arbx::fast::VarKeys = [l.mint, bc, abc, pda::ata(&bc, &snipe_build::WSOL, &pda::TOKEN_PROGRAM), pda::ata(&user, &l.mint, &pda::TOKEN_2022), l.buyback_fee_recipient];
            assert_eq!(fastfire::var_keys_of(user, false, &l), want);
            assert_eq!(fastfire::var_keys_of(user, true, &l), want);
        }
    }

    /// B2 (dip14): the held records are written in the same order and with the same bytes as the immediate ones (two logs, the same
    /// sequence of writes and flush points)
    #[test]
    fn defer_records_identical() {
        let dir = std::env::temp_dir().join(format!("defer_same_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (pa, pb) = (dir.join("a.jsonl"), dir.join("b.jsonl"));
        let (la, lb) = (DipLog::open(Some(pa.to_string_lossy().to_string())).unwrap(), DipLog::open(Some(pb.to_string_lossy().to_string())).unwrap());
        let (ha, hb) = (Held { on: false, v: std::cell::RefCell::new(Vec::new()) }, Held { on: true, v: std::cell::RefCell::new(Vec::new()) });
        for i in 0..500u64 {
            for (h, l) in [(&ha, &la), (&hb, &lb)] {
                h.flush(l);                                                  // top of a trade
                h.w(l, serde_json::json!({"ev": "dump", "i": i, "x": i as f64 / 7.0}));
                if i % 3 == 0 { h.w(l, serde_json::json!({"ev": "pick_skip", "i": i})); continue; }
                h.w(l, serde_json::json!({"ev": "pick", "i": i, "feats": [1.5, i as f64 / 3.0]}));
                if i % 2 == 0 { h.flush(l); l.w(serde_json::json!({"ev": "fire", "i": i})); }   // a fire: held first, then the fire record
            }
        }
        ha.flush(&la); hb.flush(&lb);
        drop(la); drop(lb);
        assert_eq!(std::fs::read(&pa).unwrap(), std::fs::read(&pb).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// dip24 (10-29 PKT): the observatory wiring, the limits, the regular mode's paper tracker (dip24_tests.rs)
#[cfg(test)]
#[path = "dip24_tests.rs"]
mod dip24_tests;

// dip62r (12-03): the regular arm's hot keys, budgets and the --max-buys exclusion (dip62r_tests.rs)
#[cfg(test)]
#[path = "dip62r_tests.rs"]
mod dip62r_tests;
#[cfg(test)]
// dip62s (12-04): the LR1 arm's hot keys, budgets, files, model / inputs / paper parity with the study, checks, probe (dip62s_tests.rs)
#[path = "dip62s_tests.rs"]
mod dip62s_tests;
// dip71 (12-08): the LR1 "mid" trigger family: its keys, the book switch, never a send in log, the probe record (dip71_lr1mid_tests.rs)
#[cfg(test)]
#[path = "dip71_lr1mid_tests.rs"]
mod dip71_lr1mid_tests;
// dip72 (12-09): the LR1 mid family on the strategy's rules (the wallet table, the vSOL / gap keys), the probe record's recipe / copies,
// send_lr1_ab per mint, the reactive "ps_lanes" opt-in (dip72_tests.rs)
#[cfg(test)]
#[path = "dip72_tests.rs"]
mod dip72_tests;
// dip76 (12-11): the paired probe test (lr1_pair "v1" / "aa"): the key, the twin's bytes (v1: build::v1_from_ixs; aa: v0), the default
// probe's bytes = dip75's formula, the pair registry and its joined record, the probe record's pair fields (dip76_tests.rs)
#[cfg(test)]
#[path = "dip76_tests.rs"]
mod dip76_tests;
// dip77 (12-11): the LWR3 arm: its keys, HELD, budgets, files, the in-repo parity with the Python reference (93 inputs + scores bit for
// bit), the gap, the live checks, the id space / record names, the golden (dip77_lwr3_tests.rs)
#[cfg(test)]
#[path = "dip77_lwr3_tests.rs"]
mod dip77_lwr3_tests;
// dip80 (12-16): the reactive LWR3 twin landing test: its keys, pure rules, the twins' bytes, a pair's life (dip80_rtwin_tests.rs); the golden
// (every rtwin key in the control file = the dip63 digest) is dip80_golden_tests.rs, a child of pslive beside dip77's
#[cfg(test)]
#[path = "dip80_rtwin_tests.rs"]
mod dip80_rtwin_tests;
// dip85 (12-20): the twin test's TIP cell (T: A vs B-tip); its golden (no tip key / no T = dip82b's twin-test outputs byte for byte)
#[cfg(test)]
#[path = "dip85_twintip_tests.rs"]
mod dip85_twintip_tests;
#[cfg(test)]
#[path = "dip85_golden_tests.rs"]
mod dip85_golden_tests;
