//! dip70 PAPER: the ONLINE assembler + the DRY SENDER. The engine's paper thread (ps70_paper.rs) and `paper_replay` feed it the
//! records as they are written and the executed feed's trades; it settles each window once its sell horizon passed and returns the
//! paper records. Pure apart from its own state (no I/O, no clock: times come with the inputs).
//!
//!  * LIVE windows (and a dry run's): the arm's own tries (presend_attempt) -> paper_win's crossings / input -> paper.rs. The same code
//!    path as `paper_check` (whose numbers equal the study's prototype bit for bit).
//!  * LOG windows (an arm in log mode: its would-window record) -> THE DRY SENDER: the arm's send schedule replayed on the feed clock
//!    (k tries per armed slot, evenly spaced, each signed on the newest trade of the mint seen by then, the arm's limit / slot deadline /
//!    size / fee), never a transaction (nothing here can build or send one) -> the same paper. The arm's live caps and one-position
//!    rules weight the would-window by the share of the paper's paths in which the arm was free (expected value).
//!  * the dead-lane rule from the landing records (causal), the arm's guard asserts on the replayed book (paper_arms::TryGuard).

use crate::paper::{self, MintTape, PaperOut};
use crate::paper_arms::{self as pa, Lim, PaperArm, Support, TryGuard};
use crate::paper_model::Model;
use crate::paper_win::{self as pw, ArmSide, Att, Land, Win};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

/// a slot when the feed has no clock (replay without feed times): 214 ms (MEASURED: 403,986 slots in 24 h; the study's la3 clock)
pub const SLOT_NS: u64 = 214_000_000;
/// block positions a slot's trades spread over in the synthetic clock (the study's la3: 1,100)
pub const BLK: u64 = 1_100;
/// a dry try's failed fee and buy tip when the arm's config does not say (the arms' fail_fee 5,110; tip 0.0001 SOL)
pub const DRY_FEE: u64 = 5_110;
pub const DRY_TIP: u64 = 100_000;
/// the owner's bar is judged on a live arm from this many windows with a crossing; the drift check's rolling span
pub const BAR_MIN: usize = 10;
pub const DRIFT_N: usize = 200;

#[derive(Clone, Debug)]
pub struct OnlineCfg {
    /// our wallets (base58): their trades are taken out of the paper's market
    pub ours: Vec<String>,
    /// a dry run's tries (presend_attempt dry: true) are the window's tries
    pub include_dry_tries: bool,
    /// trades kept per mint (slots) for mints without an open window
    pub keep_slots: u64,
    /// slots after a window's last deadline before it settles (the sell sets reach ~4 slots; + the arm's timer shift)
    pub settle_slots: u64,
    /// slots to wait for a live window's outcome (realized / rent / every try resolved) before its pair is written with what is known
    pub pair_wait_slots: u64,
    /// the clock when the feed has none (replay of tapes): slot x 214 ms + index x 214 ms / 1,100
    pub synth_clock: bool,
    /// the arms' guard asserts on a live try (the CYBER guard's floors it carried); off = the prototype (paper_check's parity)
    pub guard_asserts: bool,
    /// the dead-lane history kept per lane: entries sent within this span of the newest (and always the last 2 x 100)
    pub lane_keep_ns: u64,
    /// a replay without a sender thread: a window armed without any try is run by the dry sender on its arm record's schedule
    pub dry_empty: bool,
    /// dip70a (replay diagnostics only; the engine never sets it): the run budgets (max_fills / fee / loss) not applied to log arms, to read
    /// every window the live arm would have armed (its arming rules: one position, max_windows, overlap, superseded still apply)
    pub no_budgets: bool,
}
impl Default for OnlineCfg {
    fn default() -> OnlineCfg { OnlineCfg { ours: Vec::new(), include_dry_tries: true, keep_slots: 3_000, settle_slots: 6, pair_wait_slots: 150, synth_clock: false, guard_asserts: true, lane_keep_ns: 600_000_000_000, dry_empty: false, no_budgets: false } }
}

/// one trade of the feed (the engine's TradeEvent, our wallet included: the assembler marks it)
#[derive(Clone, Debug)]
pub struct FeedTrade { pub mint: String, pub buy: bool, pub sol: u64, pub tok: u64, pub user: String, pub vs: u64, pub vt: u64 }

/// a log arm's would-window (the dry sender's input)
#[derive(Clone, Debug)]
pub struct DryWin {
    pub id: u64, pub kind: String, pub mint: String, pub lo: u64, pub hi: u64, pub k: u64, pub lim: Lim, pub dl: u64, pub size: u64, pub fee: u64, pub tip: u64,
    pub guard: DryGuard, pub src: &'static str,
    /// the window's end is still open (its result record will close it; else `hi` is the cap)
    pub open: bool, pub key: Option<(u64, String)>,
    /// dip70a MC1: the tiers (spend lamports, the limit's PRICE drop), try n takes tier n mod len (empty: `size` / `lim` for every try)
    pub tiers: Vec<(u64, f64)>,
    /// dip70a: the live arm would not have armed this window (MC1: "overlap" / "max_windows" / "blocked_position"; "superseded"): weight 0
    pub pre: Option<&'static str>,
    /// dip70a PF1: the window ends at the creator's first sell + after_sell (found on the feed), at most `hi`
    pub pf1: Option<Pf1W>,
    /// dip70a: the window was cut short (MC1 "superseded": a T2 / re-arm arm on its token)
    pub cut: Option<&'static str>,
    /// dip71 LEADCOPY: the live window's tries after the leader's buy (lc_after slots)
    pub lc_after: Option<u64>,
    /// dip73 RA SKIP SHADOW: (the skip reason, the sampling rate) of a skipped re-arm window's shadow (None: every other window)
    pub shadow: Option<(String, f64)>,
}
/// dip70a PF1: what ends a PF1 would-window (the creator's first sell: a sell by the creator or the create's payer, after the create)
#[derive(Clone, Debug)]
pub struct Pf1W { pub creator: String, pub payer: String, pub c: u64, pub idx: i64, pub after_sell: u64, pub sell: Option<(u64, i64)> }

/// dip70a: MC1's keys as the run set them (presend_live_ledger_mode dip68.mc1; absent = ps68_mc1::Keys::defaults())
#[derive(Clone, Debug, PartialEq)]
pub struct Mc1Keys { pub base: u64, pub tiers: Vec<(f64, f64)>, pub k: u64, pub exit: u64, pub cool: u64, pub max_windows: u64, pub max_fills: u64, pub fee_cap: u64, pub loss_cap: u64 }
impl Default for Mc1Keys {
    fn default() -> Mc1Keys { Mc1Keys { base: 500_000_000, tiers: vec![(0.045, 1.0), (0.08, 1.5), (0.11, 2.0)], k: 12, exit: 1, cool: 2, max_windows: 1, max_fills: 150, fee_cap: 300_000_000, loss_cap: 100_000_000 } }
}
impl Mc1Keys {
    /// the live tiers = ps68_mc1::Keys::live_tiers: (base x mult lamports, the price drop 1 - (1 - vSOL drop)^2)
    pub fn live_tiers(&self) -> Vec<(u64, f64)> { self.tiers.iter().map(|t| ((self.base as f64 * t.1).round() as u64, 1.0 - (1.0 - t.0) * (1.0 - t.0))).collect() }
    /// merge a ledger-mode record's dip68.mc1 object (the keys present)
    pub fn merge(&mut self, o: &serde_json::Value) { self.merge_p(o, "mc1") }
    /// dip88: the same for an arm with MC1's keys under another prefix (MC3: dip87.mc3, "mc3_*")
    pub fn merge_p(&mut self, o: &serde_json::Value, p: &str) {
        let key = |k: &str| format!("{p}_{k}");
        let sol = |k: &str| o.get(key(k)).and_then(|x| x.as_f64()).map(|x| (x * 1e9).round() as u64);
        let n = |k: &str| o.get(key(k)).and_then(|x| x.as_u64());
        if let Some(x) = sol("size_base") { self.base = x; }
        if let Some(a) = o.get(key("tiers")).and_then(|x| x.as_array()) {
            let t: Vec<(f64, f64)> = a.iter().filter_map(|t| Some((t.get(0)?.as_f64()?, t.get(1)?.as_f64()?))).collect();
            if !t.is_empty() { self.tiers = t; }
        }
        if let Some(x) = n("k") { self.k = x; }
        if let Some(x) = n("exit") { self.exit = x; }
        if let Some(x) = n("cooldown") { self.cool = x; }
        if let Some(x) = n("max_windows") { self.max_windows = x; }
        if let Some(x) = n("max_fills") { self.max_fills = x; }
        if let Some(x) = sol("fee_cap") { self.fee_cap = x; }
        if let Some(x) = sol("loss_cap") { self.loss_cap = x; }
    }
}
/// dip70a: GD's keys as the run set them (presend_live_ledger_mode dip67: the keys that changed; absent = gd67's defaults)
#[derive(Clone, Debug, PartialEq)]
pub struct GdKeys { pub size: u64, pub exit: u64, pub max_ds: u64, pub late: u64, pub max_open: u64, pub max_fills: u64, pub fee_cap: u64, pub loss_cap: u64, pub pre_cap: f64 }
impl Default for GdKeys {
    fn default() -> GdKeys { GdKeys { size: 100_000_000, exit: 100, max_ds: 6, late: 1, max_open: 2, max_fills: 100, fee_cap: 50_000_000, loss_cap: 150_000_000, pre_cap: 0.97 } }
}
impl GdKeys {
    pub fn merge(&mut self, o: &serde_json::Value) {
        let sol = |k: &str| o.get(k).and_then(|x| x.as_f64()).map(|x| (x * 1e9).round() as u64);
        let n = |k: &str| o.get(k).and_then(|x| x.as_u64());
        if let Some(x) = sol("gd_size") { self.size = x; }
        if let Some(x) = n("gd_exit_slots") { self.exit = x; }
        if let Some(x) = n("gd_max_ds") { self.max_ds = x; }
        if let Some(x) = n("gd_late_slots") { self.late = x; }
        if let Some(x) = n("gd_max_open") { self.max_open = x; }
        if let Some(x) = n("gd_max_fills") { self.max_fills = x; }
        if let Some(x) = sol("gd_fee_cap") { self.fee_cap = x; }
        if let Some(x) = sol("gd_loss_cap") { self.loss_cap = x; }
    }
}
/// dip70a: PF1's keys as the run set them (presend_live_ledger_mode dip63: the changed keys; absent = pf1ctl's defaults)
#[derive(Clone, Debug, PartialEq)]
pub struct Pf1Keys { pub size: u64, pub k: u64, pub after_sell: u64, pub window_slots: u64, pub drop: f64, pub exit: u64, pub max_windows: u64, pub max_fills: u64, pub loss_cap: u64, pub fee_cap: u64 }
impl Default for Pf1Keys {
    fn default() -> Pf1Keys { Pf1Keys { size: 50_000_000, k: 12, after_sell: 2, window_slots: 60, drop: 0.075, exit: 1, max_windows: 2, max_fills: 400, loss_cap: 250_000_000, fee_cap: 2_500_000_000 } }
}
impl Pf1Keys {
    pub fn merge(&mut self, o: &serde_json::Value) {
        let sol = |k: &str| o.get(k).and_then(|x| x.as_f64()).map(|x| (x * 1e9).round() as u64);
        let n = |k: &str| o.get(k).and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.trim_start_matches("hold").trim().parse().ok())));
        if let Some(x) = sol("pf1_size") { self.size = x; }
        if let Some(x) = n("pf1_k") { self.k = x; }
        if let Some(x) = n("pf1_after_sell") { self.after_sell = x; }
        if let Some(x) = n("pf1_window_slots") { self.window_slots = x; }
        if let Some(x) = o.get("pf1_drop").and_then(|x| x.as_f64()) { self.drop = x; }
        if let Some(x) = n("pf1_exit") { self.exit = x; }
        if let Some(x) = n("pf1_max_windows") { self.max_windows = x; }
        if let Some(x) = n("pf1_max_fills") { self.max_fills = x; }
        if let Some(x) = sol("pf1_loss_cap") { self.loss_cap = x; }
        if let Some(x) = sol("pf1_fee_cap") { self.fee_cap = x; }
    }
}
#[derive(Clone, Debug, Default)]
pub enum DryGuard {
    #[default]
    None,
    /// PD7 / SPLIT / DX1 / HM1: the holder's balance at the arm, the ceiling (odd try: amount <= ceiling; even: account closed)
    Holder { holder: String, bal: u64, ceiling: u64, from_slot: u64, from_idx: Option<i64> },
    /// WF1: the watched wallet must hold T (counted from the armed slot's start), the curve >= B
    Wf1 { wallet: String, t: u64, b: u64, from_slot: u64 },
    /// dip71 LEADCOPY: a leader must hold >= t raw tokens (its trades of the mint on the feed): the leader-floor ASSERT every LC try carries
    Leaders { wallets: Vec<String>, t: u64 },
}

/// a settled window's paper (the caller writes the records)
#[derive(Clone, Debug)]
pub struct Settled { pub kind: String, pub mode: &'static str, pub w: Option<u64>, pub mint: String, pub out: Option<PaperOut>, pub rec: serde_json::Value, pub weight: f64 }

/// a live window waiting for its outcome
struct Pend { key: (String, u64), p: PaperOut, at_slot: u64, has_c: bool, arm: String }

/// dip93: THE KILL MARK of a log arm (REDTEAM, 24 Dec: "dead if the first 60 paper fills average <= +10 thousandths of a SOL, cautious"): the
/// value per paper fill over the arm's would-windows, each window's fills weighted by their probability, WITHOUT the failed tries' bill
/// and before the arm's caps; "cautious" = our SOL replaces the first buys behind us, "plain" = the others trade unchanged. The verdict
/// is taken once, on the first `n` fills. The numbers (n, mark, what earlier runs counted) come with the arm's records ("kill")
#[derive(Clone, Debug, Default)]
pub struct Kill { pub n: f64, pub mark: f64, /// what this run started from (earlier runs' `carry`)
    pub prev: [f64; 5], /// this run: fills, sums over them (SOL): cautious, plain, cautious squared; the windows' slots
    pub sum: [f64; 5], /// at the verdict: (fills, cautious average, plain average); told
    pub at: Option<(f64, f64, f64)>, pub told: bool }
impl Kill {
    pub fn total(&self) -> [f64; 5] { std::array::from_fn(|i| self.prev[i] + self.sum[i]) }
    /// a window: its fill probability, (plain, cautious, cautious squared) of a fill in lamports, its slots
    pub fn add(&mut self, f: f64, v: Option<(f64, f64, f64)>, slots: u64) {
        self.sum[4] += slots as f64;
        if let (Some((p, c, c2)), true) = (v, f > 0.0) { for (i, x) in [1.0, c / 1e9, p / 1e9, c2 / 1e18].into_iter().enumerate() { self.sum[i] += f * x; } }
        self.judge();
    }
    pub fn judge(&mut self) { let t = self.total(); if self.at.is_none() && self.n > 0.0 && t[0] >= self.n { self.at = Some((t[0], t[1] / t[0], t[2] / t[0])); } }
    pub fn verdict(&self) -> &'static str { match self.at { None => "wait", Some(a) if a.1 <= self.mark => "dead", Some(_) => "passed" } }
    pub fn json(&self) -> serde_json::Value {
        let t = self.total();
        let r = |x: f64, k: f64| (x * k).round() / k;
        let av = |i: usize| (t[0] > 0.0).then(|| r(t[i] / t[0], 1e6));
        let sd = (t[0] > 0.0).then(|| r((t[3] / t[0] - (t[1] / t[0]).powi(2)).max(0.0).sqrt(), 1e6));
        serde_json::json!({"n": self.n, "mark": self.mark, "fills": r(t[0], 1e3), "caut": av(1), "plain": av(2), "sd": sd, "slots": t[4], "per_1000": (t[4] > 0.0).then(|| r(t[0] / t[4] * 1e3, 10.0)), "verdict": self.verdict(),
            "at": self.at.map(|a| serde_json::json!({"fills": r(a.0, 1e3), "caut": r(a.1, 1e6), "plain": r(a.2, 1e6)})), "carry": t.iter().map(|x| r(*x, 1e9)).collect::<Vec<_>>()})
    }
    pub fn txt(&self) -> String {
        let t = self.total();
        if t[0] <= 0.0 { return format!("kill mark: no paper fill yet (of {:.0})", self.n); }
        let a = match self.at { Some(a) => format!("{} at {:.0} fills ({:+.1} against {:+.1})", if self.verdict() == "dead" { "DEAD" } else { "passed" }, a.0, a.1 * 1e3, self.mark * 1e3), None => format!("{:.1} of {:.0} fills, dead at <= {:+.1}", t[0], self.n, self.mark * 1e3) };
        format!("per paper fill, thousandths of a SOL: cautious {:+.1} plain {:+.1} | kill mark: {a}", t[1] / t[0] * 1e3, t[2] / t[0] * 1e3)
    }
}

/// per arm: the run's numbers (the common status shape)
#[derive(Clone, Debug, Default)]
pub struct ArmStat {
    pub kind: String, pub mode: &'static str, pub windows: u64, pub log_windows: u64, pub live_windows: u64, pub would_fills: f64, pub fills: u64, pub paper_fills: f64,
    pub paper: f64, pub var: f64, pub live: f64, pub live_paper: f64, pub live_var: f64, pub paired: u64, pub capped: u64, pub unsupported: u64, pub no_tries: u64,
    /// the bar's windows (paired live windows) and the rolling drift span (windows with a crossing)
    pub bar: Vec<pw::BarWin>, pub roll: VecDeque<pw::BarWin>, pub drift: bool, pub drift_n: u64,
    /// log caps (expected value): fills, bill, net so far; open positions (until slot, probability) and open windows
    pub cap_fills: f64, pub cap_bill: f64, pub cap_net: f64, pub cap_pos: Vec<(u64, f64)>, pub cap_wins: Vec<u64>,
    /// dip70a: the arm's OWN log paper as its records say (MC1: mc1_paper dumps / expected fills / gross SOL; a cross-check, never summed in)
    pub own_n: u64, pub own_fills: f64, pub own_gross: f64,
    /// dip93: the arm's kill mark (arm "both"; None: it has none)
    pub kill: Option<Kill>,
}

#[derive(Default)]
struct OWin { win: Win, opened: u64, last_dl: u64, en_slot: Option<u64>, dis_slot: Option<u64>, dry: bool, settled: bool, lo: Option<u64>,
    /// dip70a: the arm the window counts under when its records say another (a PF1 window on a lean_only profile = "pf2"); its live landing
    /// story (pf1_window_end's land.first)
    alias: Option<String>, land: Option<serde_json::Value> }

pub struct Online {
    pub cfg: OnlineCfg,
    pub keys: Vec<String>, kix: HashMap<String, u32>, ours: HashSet<u32>,
    pub by: HashMap<String, MintTape>,
    pub slot: u64, slot_t: BTreeMap<u64, u64>,
    wins: HashMap<(String, u64), OWin>, sig: HashMap<String, (String, u64)>,
    lanes: HashMap<String, Vec<(u64, bool)>>,
    dry: Vec<DryWin>, dry_id: u64, pd7_open: HashMap<(String, String, u64), usize>,
    pend: Vec<Pend>, rent_wait: HashMap<String, Vec<(String, u64)>>,
    pub stats: BTreeMap<String, ArmStat>,
    pub n_recs: u64, pub n_trades: u64, pub settled: u64, pruned_at: u64,
    /// the arm descriptions (the table + the run's values from the arms' records)
    pub arms: HashMap<String, PaperArm>,
    /// dip70a: MC1 / PF1 keys as the run set them; MC1's armed would-windows in record order (cw, mint); mints with our position / token
    /// account open (a fill until its ATA close); MC1's own paper per window (dumps, fills, gross SOL); the lean_only send profiles (PF2)
    pub mc1k: Mc1Keys, pub pf1k: Pf1Keys, mc1_cur: Vec<(u64, String)>, held: HashSet<String>, mc1_own: HashMap<u64, (u64, f64, f64)>, lean: HashSet<String>,
    /// dip70a GD: its keys, the graduations seen (one GD-P window per pool), GD's own paper "pre" row per mint (n, fills, SOL at +100)
    pub gdk: GdKeys, gd_seen: HashSet<String>, gd_own: HashMap<String, (u64, f64, f64)>,
    /// dip88 MC3 (ps87_mc3: MC1's arm with its own mc3* keys / records): its keys (dip87.mc3), armed would-windows, own paper per window
    pub mc3k: Mc1Keys, mc3_cur: Vec<(u64, String)>, mc3_own: HashMap<u64, (u64, f64, f64)>,
    /// dip95 THE POOL ARM: one position per pool: (mint, held until this slot, probability)
    pp1_pos: Vec<(String, u64, f64)>,
}

fn u(v: &serde_json::Value, k: &str) -> Option<u64> { v.get(k).and_then(|x| x.as_u64().or_else(|| x.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))) }
fn f(v: &serde_json::Value, k: &str) -> Option<f64> { v.get(k).and_then(|x| x.as_f64()) }
fn s(v: &serde_json::Value, k: &str) -> Option<String> { v.get(k).and_then(|x| x.as_str()).map(String::from) }

impl Online {
    pub fn new(cfg: OnlineCfg) -> Online {
        let mut o = Online { cfg, keys: Vec::new(), kix: HashMap::new(), ours: HashSet::new(), by: HashMap::new(), slot: 0, slot_t: BTreeMap::new(), wins: HashMap::new(),
            sig: HashMap::new(), lanes: HashMap::new(), dry: Vec::new(), dry_id: 0, pd7_open: HashMap::new(), pend: Vec::new(), rent_wait: HashMap::new(),
            stats: BTreeMap::new(), n_recs: 0, n_trades: 0, settled: 0, pruned_at: 0, arms: pa::table().into_iter().map(|a| (a.kind.to_string(), a)).collect(),
            mc1k: Mc1Keys::default(), pf1k: Pf1Keys::default(), mc1_cur: Vec::new(), held: HashSet::new(), mc1_own: HashMap::new(), lean: HashSet::new(),
            gdk: GdKeys::default(), gd_seen: HashSet::new(), gd_own: HashMap::new(), mc3k: Mc1Keys::default(), mc3_cur: Vec::new(), mc3_own: HashMap::new(), pp1_pos: Vec::new() };
        let ours = o.cfg.ours.clone();
        for w in ours { let k = o.key(&w); o.ours.insert(k); }
        o
    }
    fn key(&mut self, k: &str) -> u32 {
        if let Some(i) = self.kix.get(k) { return *i; }
        let i = self.keys.len() as u32;
        self.keys.push(k.to_string()); self.kix.insert(k.to_string(), i);
        i
    }
    /// dip88: MC1 / MC3 (the same arm, its own keys and windows): the kind's keys, armed would-windows, own paper
    fn mc_keys(&self, kind: &str) -> &Mc1Keys { if kind == "mc3" { &self.mc3k } else { &self.mc1k } }
    fn mc_cur(&mut self, kind: &str) -> &mut Vec<(u64, String)> { if kind == "mc3" { &mut self.mc3_cur } else { &mut self.mc1_cur } }
    fn mc_own(&mut self, kind: &str) -> &mut HashMap<u64, (u64, f64, f64)> { if kind == "mc3" { &mut self.mc3_own } else { &mut self.mc1_own } }
    pub fn arm(&self, kind: &str) -> PaperArm { self.arms.get(kind).cloned().unwrap_or_else(|| pa::arm_of(kind)) }
    fn stat(&mut self, kind: &str) -> &mut ArmStat {
        self.stats.entry(kind.to_string()).or_insert_with(|| ArmStat { kind: kind.to_string(), mode: "off", ..Default::default() })
    }

    // ---------------------------------------------------------------------------------------------------------------- the feed
    /// one executed tx's trades: slot, index in the block, feed time (0 = unknown: the synthetic clock)
    pub fn on_trades(&mut self, slot: u64, idx: u64, t_rx: u64, trades: &[FeedTrade]) {
        let t_rx = if self.cfg.synth_clock { 0 } else { t_rx };
        let t = if t_rx == 0 { synth_t(slot, idx as i64) } else { t_rx };
        if slot > self.slot { self.slot = slot; }
        self.slot_t.entry(slot).and_modify(|x| *x = (*x).min(t)).or_insert(t);
        for (j, e) in trades.iter().enumerate() {
            let ui = self.key(&e.user);
            let ours = self.ours.contains(&ui);
            self.n_trades += 1;
            let d = self.by.entry(e.mint.clone()).or_default();
            d.push(slot, idx as i64, j as i64, e.buy, e.sol, e.tok, e.vs, e.vt, ours, ui, t_rx, 0);
            // dip70a: two feeds into one mint (GD's pool stream beside the executed feed) can arrive out of order: kept sorted
            let n = d.len();
            if n >= 2 && d.pos[n - 1] < d.pos[n - 2] { d.finish(); }
        }
    }
    /// dip95: a PumpSwap pool's trades (GD's stream and the pool arm's both carry them): a trade already on the token's tape (the same tx, trader,
    /// side and amounts) is left out; else exactly `on_trades`
    pub fn on_pool_trades(&mut self, slot: u64, idx: u64, t_rx: u64, trades: &[FeedTrade]) {
        let have = |o: &Online, e: &FeedTrade| -> bool {
            let (Some(d), Some(u)) = (o.by.get(&e.mint), o.kix.get(&e.user)) else { return false };
            let k = d.s.partition_point(|x| *x < slot);
            (k..d.len()).take_while(|k| d.s[*k] == slot).any(|k| d.i[k] == idx as i64 && d.user[k] == *u && d.buy[k] == e.buy && d.sol[k] == e.sol && d.tok[k] == e.tok)
        };
        if trades.iter().any(|e| have(self, e)) {
            let v: Vec<FeedTrade> = trades.iter().filter(|e| !have(self, e)).cloned().collect();
            if !v.is_empty() { self.on_trades(slot, idx, t_rx, &v); }
        } else { self.on_trades(slot, idx, t_rx, trades); }
    }
    /// one trade with its own place in its tx (a tape row: `j` counts every trade event of the tx)
    pub fn push_trade(&mut self, slot: u64, idx: u64, j: i64, t_rx: u64, e: &FeedTrade) {
        let t_rx = if self.cfg.synth_clock { 0 } else { t_rx };
        let t = if t_rx == 0 { synth_t(slot, idx as i64) } else { t_rx };
        if slot > self.slot { self.slot = slot; }
        self.slot_t.entry(slot).and_modify(|x| *x = (*x).min(t)).or_insert(t);
        let ui = self.key(&e.user);
        let ours = self.ours.contains(&ui);
        self.n_trades += 1;
        self.by.entry(e.mint.clone()).or_default().push(slot, idx as i64, j, e.buy, e.sol, e.tok, e.vs, e.vt, ours, ui, t_rx, 0);
    }
    /// sort every mint's trades (after rows were pushed out of order)
    pub fn finish_tape(&mut self) { for d in self.by.values_mut() { d.finish(); } }
    /// the feed reached `slot` (a tick without a trade)
    pub fn on_slot(&mut self, slot: u64) { if slot > self.slot { self.slot = slot; } }

    // ---------------------------------------------------------------------------------------------------------------- the records
    pub fn on_rec(&mut self, v: &serde_json::Value) {
        let Some(ev) = v.get("ev").and_then(|e| e.as_str()) else { return };
        self.n_recs += 1;
        let kind = pw::kind_of(v);
        let w = u(v, "w");
        self.pre_rec(ev, v, &kind, w);
        match ev {
            "presend_live_arm" => {
                let Some(w) = w else { return };
                let ow = self.wins.entry((kind.clone(), w)).or_default();
                // a T2 arm record carries its mint in its trigger
                ow.win.kind = kind.clone(); ow.win.w = Some(w); if ow.win.mint.is_none() { ow.win.mint = s(v, "mint").or_else(|| v.get("trig").and_then(|t| s(t, "mint"))); }
                ow.win.arm = Some(v.clone()); ow.opened = self.slot; ow.en_slot = u(v, "en_slot");
                ow.dry = v.get("dry").and_then(|x| x.as_bool()).unwrap_or(false);
                ow.lo = u(v, "arm_slot").or_else(|| v.get("trig").and_then(|t| u(t, "slot")));
            }
            "presend_attempt" => {
                let Some(w) = w else { return };
                let dry = v.get("dry").and_then(|x| x.as_bool()).unwrap_or(false);
                if dry && !self.cfg.include_dry_tries { return; }
                let a = Att::from(v);
                let ow = self.wins.entry((kind.clone(), w)).or_default();
                ow.win.kind = kind.clone(); ow.win.w = Some(w); if ow.win.mint.is_none() { ow.win.mint = s(v, "mint"); }
                if ow.opened == 0 { ow.opened = self.slot; }
                ow.last_dl = ow.last_dl.max(a.deadline.unwrap_or(0));
                if !a.sig.is_empty() { self.sig.insert(a.sig.clone(), (kind.clone(), w)); }
                ow.win.tries.push(a);
            }
            "presend_attempt_land" => {
                let Some(sig) = s(v, "sig") else { return };
                let l = Land::from(v);
                let key = match w { Some(w) if self.wins.contains_key(&(kind.clone(), w)) => Some((kind.clone(), w)), _ => self.sig.get(&sig).cloned() };
                let Some(key) = key else { return };
                let Some(ow) = self.wins.get_mut(&key) else { return };
                if let Some(a) = ow.win.tries.iter().find(|a| a.sig == sig) {
                    if let (Some(t), Some(p)) = (a.t.filter(|t| *t != 0), a.path.clone().filter(|p| !p.is_empty())) {
                        let h = self.lanes.entry(p).or_default();
                        let x = (t, l.res.as_deref() == Some("unseen"));
                        let at = h.partition_point(|y| *y <= x);
                        h.insert(at, x);
                        // time-based: entries older than the newest - lane_keep_ns go (the last 2 x 100 always stay)
                        let keep = self.cfg.lane_keep_ns;
                        if h.len() > 4 * pw::DEAD_N {
                            let newest = h.last().map_or(0, |y| y.0);
                            let old = h.partition_point(|y| y.0.saturating_add(keep) < newest).min(h.len() - 2 * pw::DEAD_N);
                            if old > 0 { h.drain(..old); }
                        }
                    }
                }
                ow.win.put_land(sig, l);
            }
            "presend_live_disarm" => {
                let Some(w) = w else { return };
                let slot = self.slot;
                if let Some(ow) = self.find_win(&kind, w, s(v, "mint").as_deref()) { ow.win.dis = Some(v.clone()); ow.dis_slot = Some(u(v, "slot").unwrap_or(slot)); }
            }
            "presend_live_fill" | "presend_live_close" | "presend_live_realized" | "presend_live_exit" => {
                let Some(w) = w else { return };
                let mint = s(v, "mint");
                let Some(ow) = self.find_win(&kind, w, mint.as_deref()) else { return };
                match ev {
                    "presend_live_fill" => { if ow.win.fill.is_none() { ow.win.fill = Some(v.clone()); } }
                    "presend_live_close" => {
                        if ow.win.close.is_none() { ow.win.close = Some(v.clone()); }
                        let k = (ow.win.kind.clone(), w);
                        if let Some(m) = mint { self.rent_wait.entry(m).or_default().push(k); }
                    }
                    "presend_live_exit" => { if ow.win.exit.is_none() { ow.win.exit = Some(v.clone()); } }
                    _ => { ow.win.real = Some(ow.win.real.unwrap_or(0) + v.get("pnl").and_then(|x| x.as_i64()).unwrap_or(0)); }
                }
            }
            "presend_live_ata_close" => {
                if v.get("ok").and_then(|x| x.as_bool()) == Some(false) { return; }
                let Some(m) = s(v, "mint") else { return };
                let Some(ks) = self.rent_wait.get_mut(&m) else { return };
                // the latest close without rent yet
                if let Some(pos) = ks.iter().rposition(|k| self.wins.get(k).is_some_and(|ow| ow.win.rent == 0)) {
                    let k = ks.remove(pos);
                    if let Some(ow) = self.wins.get_mut(&k) { ow.win.rent = v.get("delta").and_then(|x| x.as_i64()).unwrap_or(0); }
                }
            }
            _ => self.log_window(ev, v),
        }
    }
    /// dip70a: what the MC1 / PF1 / PF2 readers need from records the other cases also read (nothing here changes another arm's window)
    fn pre_rec(&mut self, ev: &str, v: &serde_json::Value, kind: &str, w: Option<u64>) {
        match ev {
            // the run's keys (MC1: dip68.mc1 = its whole state; PF1: dip63 = the keys that changed)
            "presend_live_ledger_mode" => {
                if v.get("ok").and_then(|x| x.as_bool()) != Some(true) { return; }
                let mut ch = false;
                if let Some(o) = v.get("dip68").and_then(|x| x.get("mc1")).filter(|x| x.is_object()) {
                    self.mc1k.merge(o); ch = true;
                    // MC1 off: its windows end without mc1_window_end (the core is dropped): none stays armed
                    if o.get("mc1").and_then(|x| x.as_str()) == Some("off") { self.mc1_cur.clear(); }
                }
                // dip88 MC3: dip87.mc3 = its whole state (as MC1's dip68.mc1)
                if let Some(o) = v.get("dip87").and_then(|x| x.get("mc3")).filter(|x| x.is_object()) {
                    self.mc3k.merge_p(o, "mc3"); ch = true;
                    if o.get("mc3").and_then(|x| x.as_str()) == Some("off") { self.mc3_cur.clear(); }
                }
                if let Some(o) = v.get("dip63").filter(|x| x.is_object()) { self.pf1k.merge(o); ch = true; }
                if let Some(o) = v.get("dip67").filter(|x| x.is_object()) { self.gdk.merge(o); ch = true; }
                if ch { self.apply_keys(); }
            }
            // PF2: the lean_only send profiles
            "send_profiles" => {
                if v.get("ok").and_then(|x| x.as_bool()) != Some(true) { return; }
                if let Some(o) = v.get("profiles").and_then(|x| x.as_object()) {
                    self.lean = o.iter().filter(|(_, p)| p.get("lean_only").and_then(|x| x.as_bool()) == Some(true)).map(|(n, _)| n.clone()).collect();
                }
            }
            // a PF1 live window's end (dip68: land{} + sp): on a lean_only profile it is PF2's; its live landing story kept for the pair
            "pf1_window_end" => {
                let Some(w) = w else { return };
                let lean = s(v, "sp").is_some_and(|sp| self.lean.contains(&sp));
                if let Some(ow) = self.wins.get_mut(&("pf1".to_string(), w)) {
                    if let Some(l) = v.get("land").filter(|x| x.is_object()) { ow.land = Some(l.get("first").cloned().unwrap_or(serde_json::Value::Null)); }
                    if lean { ow.alias = Some("pf2".into()); }
                }
            }
            // our position / token account on a mint (MC1's blocked_position)
            "presend_live_fill" => { if let Some(m) = s(v, "mint") { self.held.insert(m); } }
            "presend_live_ata_close" => { if v.get("ok").and_then(|x| x.as_bool()) != Some(false) { if let Some(m) = s(v, "mint") { self.held.remove(&m); } } }
            // MC1 overlap "skip": a T2 / re-arm arm takes an MC1 window's token over ("superseded")
            // (dip88: MC1 and MC3 never take each other's token over: one window per token, neither arms a held one)
            "presend_live_arm" => {
                if kind == "mc1" || kind == "mc3" || (self.mc1_cur.is_empty() && self.mc3_cur.is_empty()) { return; }
                let Some(m) = s(v, "mint").or_else(|| v.get("trig").and_then(|t| s(t, "mint"))) else { return };
                let sl = u(v, "arm_slot").or_else(|| v.get("trig").and_then(|t| u(t, "slot")));
                self.mc_take_over("mc1", &m, sl);
                self.mc_take_over("mc3", &m, sl);
            }
            _ => {}
        }
    }
    /// the run's keys into the arm table (MC1: k, base, exit, budgets; PF1 / PF2: k, size, exit, max_windows, budgets)
    fn apply_keys(&mut self) {
        for kk in ["mc1", "mc3"] {
            let m = self.mc_keys(kk).clone();
            if let Some(a) = self.arms.get_mut(kk) {
                a.k = m.k; a.size = m.base; a.exit = pa::Exit::TimerSlots { slots: m.exit.max(1) };
                a.caps.max_fills = m.max_fills; a.caps.fee_budget = m.fee_cap; a.caps.loss_cap = m.loss_cap;
            }
        }
        let g = self.gdk.clone();
        if let Some(a) = self.arms.get_mut("gdp") {
            a.size = g.size; a.exit = pa::Exit::TimerSlots { slots: g.exit.max(1) };
            a.caps.max_positions = g.max_open; a.caps.max_fills = g.max_fills; a.caps.fee_budget = g.fee_cap; a.caps.loss_cap = g.loss_cap;
        }
        let p = self.pf1k.clone();
        for kk in ["pf1", "pf2"] {
            if let Some(a) = self.arms.get_mut(kk) {
                a.k = p.k; a.size = p.size; a.exit = pa::Exit::TimerSlots { slots: p.exit.max(1) };
                a.caps.max_windows = p.max_windows; a.caps.max_fills = p.max_fills; a.caps.fee_budget = p.fee_cap; a.caps.loss_cap = p.loss_cap;
            }
        }
    }
    /// MC1 (dip88: or MC3): an armed would-window's token taken over at slot `sl` (its tries stop before that slot)
    fn mc_take_over(&mut self, kind: &str, mint: &str, sl: Option<u64>) {
        let Some(pos) = self.mc_cur(kind).iter().position(|x| x.1 == mint) else { return };
        let (cw, _) = self.mc_cur(kind).remove(pos);
        let Some(ix) = self.pd7_open.remove(&(kind.to_string(), mint.to_string(), cw)) else { return };
        let at = sl.unwrap_or(self.slot);
        if let Some(d) = self.dry.get_mut(ix) {
            d.cut = Some("superseded"); d.open = false;
            if at <= d.lo { d.pre = Some("superseded"); } else { d.hi = d.hi.min(at - 1); }
        }
    }
    fn find_win(&mut self, kind: &str, w: u64, mint: Option<&str>) -> Option<&mut OWin> {
        let k = (kind.to_string(), w);
        if self.wins.get(&k).is_some_and(|ow| mint.is_none() || ow.win.mint.as_deref() == mint) { return self.wins.get_mut(&k); }
        let k2 = self.wins.iter().find(|(kk, ow)| kk.1 == w && (mint.is_none() || ow.win.mint.as_deref() == mint)).map(|(kk, _)| kk.clone())?;
        self.wins.get_mut(&k2)
    }

    /// a log arm's would-window record -> a dry window (the dry sender's input)
    fn log_window(&mut self, ev: &str, v: &serde_json::Value) {
        let mint = match s(v, "mint") { Some(m) => m, None => return };
        let slot = self.slot;
        let push = |o: &mut Online, kind: &str, lo: u64, hi: u64, lim: Lim, guard: DryGuard, src: &'static str, k: Option<u64>, size: Option<u64>, open: bool, key: Option<(u64, String)>| -> Option<usize> {
            if hi < lo { return None; }
            let a = o.arm(kind);
            if !matches!(a.support, Support::Full) { o.stat(kind).unsupported += 1; o.stat(kind).mode = "log"; return None; }
            o.dry_id += 1;
            let d = DryWin { id: o.dry_id, kind: kind.to_string(), mint: mint.clone(), lo, hi, k: k.filter(|x| *x > 0).unwrap_or(a.k).min(64), lim, dl: a.dl, size: size.filter(|x| *x > 0).unwrap_or(a.size),
                fee: DRY_FEE, tip: DRY_TIP, guard, src, open, key, tiers: Vec::new(), pre: None, pf1: None, cut: None, lc_after: None, shadow: None };
            o.dry.push(d);
            let _ = slot;
            Some(o.dry.len() - 1)
        };
        match ev {
            // MH1: its armed slots, the fixed limit = limit / p_ref x the price before the window (la1)
            "presend_live_mh1" => {
                let (Some(a), Some(n)) = (u(v, "arm_slot"), u(v, "armed_slots")) else { return };
                let r = match (f(v, "limit"), f(v, "p_ref")) { (Some(l), Some(p)) if p > 0.0 => l / p, _ => 0.7 };
                push(self, "mh1", a, a + n.max(1) - 1, Lim::RatioBase(r), DryGuard::None, "presend_live_mh1", None, None, false, None);
            }
            "presend_live_wf1_trig" => {
                if u(v, "armed") != Some(1) { return; }
                let (Some(b), Some(sl)) = (u(v, "B"), u(v, "slot")) else { return };
                let g = match (s(v, "wallet"), u(v, "T")) { (Some(w), Some(t)) => DryGuard::Wf1 { wallet: w, t, b, from_slot: sl }, _ => DryGuard::None };
                push(self, "wf1", sl, sl + 1, Lim::Vsol((1.135 * b as f64) as u64), g, "presend_live_wf1_trig", None, None, false, None);
            }
            "presend_live_bt_win" => {
                if !v.get("skip").is_none_or(|x| x.is_null()) { return; }
                let (Some(lo), Some(lv)) = (u(v, "first_slot"), u(v, "lim_vsol")) else { return };
                let hi = u(v, "last_slot").unwrap_or(lo);
                let kind = s(v, "kind").unwrap_or_else(|| "bt1".into());
                push(self, &kind, lo, hi, Lim::Vsol(lv), DryGuard::None, "presend_live_bt_win", u(v, "tries"), u(v, "spend"), false, None);
            }
            "presend_live_predl7_arm" | "presend_live_pd7v4_arm" | "presend_live_pd7v6_arm" => {
                let kind = ev.trim_start_matches("presend_live_").trim_end_matches("_arm").to_string();
                let Some(a) = u(v, "slot") else { return };
                let r = match (f(v, "limit_p"), f(v, "ref_p")) { (Some(l), Some(p)) if p > 0.0 => l / p, _ => return };
                let cap = v.get("window").and_then(|w| u(w, "last_slot")).unwrap_or(a + 20);
                let bal = f(v, "holder_bal").unwrap_or(0.0) as u64;
                let half = v.get("window").and_then(|w| f(w, "buy_at_holder")).unwrap_or(0.5);
                let g = match s(v, "holder") { Some(h) => DryGuard::Holder { holder: h, bal, ceiling: (bal as f64 * half) as u64, from_slot: a, from_idx: v.get("idx").and_then(|x| x.as_i64()) }, None => DryGuard::None };
                if let Some(ix) = push(self, &kind, a + 1, cap, Lim::RatioSign(r), g, "presend_live_pd7_arm", u(v, "k"), u(v, "size"), true, Some((a, kind.clone()))) {
                    self.pd7_open.insert((kind, mint.clone(), a), ix);
                }
            }
            "presend_live_predl7_result" | "presend_live_pd7v4_result" | "presend_live_pd7v6_result" | "presend_live_devx_result" | "presend_live_split_result" | "presend_live_hm1_result" => {
                let kind = ev.trim_start_matches("presend_live_").trim_end_matches("_result").to_string();
                let Some(a) = u(v, "arm_slot") else { return };
                if let Some(ix) = self.pd7_open.remove(&(kind, mint.clone(), a)) {
                    if let Some(d) = self.dry.get_mut(ix) {
                        let end = u(v, "last_slot").or_else(|| u(v, "armed_slots").map(|n| a + n));
                        if let Some(e) = end { d.hi = d.hi.min(e.max(d.lo)); }
                        d.open = false;
                    }
                }
            }
            "presend_live_devx_arm" | "presend_live_split_arm" | "presend_live_hm1_arm" => {
                let kind = ev.trim_start_matches("presend_live_").trim_end_matches("_arm").to_string();
                let Some(a) = u(v, "slot") else { return };
                let win = v.get("window");
                let lo = win.and_then(|w| u(w, "first_slot")).unwrap_or(a + 1);
                let hi = win.and_then(|w| u(w, "last_slot")).unwrap_or(lo + 1);
                let lim = match kind.as_str() {
                    "devx" => match f(v, "limit").or_else(|| f(v, "limit_state")) { Some(l) => Lim::Vsol((l * 1e9) as u64), None => return },
                    _ => match (f(v, "limit"), f(v, "curve")) { (Some(l), Some(c)) if c > 0.0 => Lim::RatioSign((l / c) * (l / c)), _ => return },
                };
                let bal = f(v, "bag").or_else(|| f(v, "holder_before")).or_else(|| f(v, "bought")).unwrap_or(0.0) as u64;
                let g = match (s(v, "holder").or_else(|| s(v, "wallet")), u(v, "ceiling")) { (Some(h), Some(c)) => DryGuard::Holder { holder: h, bal, ceiling: c, from_slot: a, from_idx: v.get("idx").and_then(|x| x.as_i64()) }, _ => DryGuard::None };
                if let Some(ix) = push(self, &kind, lo, hi, lim, g, "presend_live_holder_arm", u(v, "k"), u(v, "size"), true, Some((a, kind.clone()))) {
                    self.pd7_open.insert((kind, mint.clone(), a), ix);
                }
            }
            // dip73 RA SKIP SHADOW (log only): a skipped re-arm window on RA's rules [dump + 3, dump + 3 + gap], the limit (1 - drop) x the latest
            // price, the re-arm's k and size; its own arm "rearm_skip" (RA's landing / exit; never the live RA's numbers); the skip reason and
            // the sampling rate on its paper_window ("skip", "sample"; src "rearm_skip_shadow")
            "presend_live_rearm_skip_shadow" => {
                let (Some(lo), Some(hi)) = (u(v, "lo"), u(v, "hi")) else { return };
                let drop = f(v, "drop").unwrap_or(0.12);
                let why = s(v, "why").unwrap_or_else(|| "?".into());
                let sample = f(v, "sample").unwrap_or(1.0);
                if let Some(ix) = push(self, "rearm_skip", lo, hi, Lim::Drop(drop), DryGuard::None, "rearm_skip_shadow", u(v, "k"), u(v, "size"), false, None) {
                    if let Some(d) = self.dry.get_mut(ix) { d.shadow = Some((why, sample)); }
                }
            }
            // dip75 E5F (log only): the shadow window of the rival-follow arm, written at its close with its final [lo, hi], our limit's
            // drop, k and size; its own arm "e5f" (name E5F: RA's landing library and exit, borrowed)
            "e5f_window" => {
                let (Some(lo), Some(hi)) = (u(v, "lo"), u(v, "hi")) else { return };
                push(self, "e5f", lo, hi, Lim::Drop(f(v, "drop").unwrap_or(0.12)), DryGuard::None, "e5f_window", u(v, "k"), u(v, "size"), false, None);
            }
            // dip78 MC2: the E5-follow window's record, written at its close with its final [lo, hi], its mean planned tries per slot and size;
            // its own arm "mc2" (the gate t07 as the limit). A window with a live part has its real tries (the live arm): no dry window then
            "mc2_window" => {
                if v.get("live").is_some_and(|x| !x.is_null()) { return; }
                let (Some(lo), Some(hi)) = (u(v, "lo"), u(v, "hi")) else { return };
                push(self, "mc2", lo, hi, Lim::Gate07, DryGuard::None, "mc2_window", u(v, "k"), u(v, "size"), false, None);
            }
            // dip90 BOUNCER: its would-window's record, written at its end with its armed slots [lo, hi], its tries per slot, size and the limit's
            // PRICE drop; its own arm "bn1". A window with a live part ("w") has its real tries (the live arm): no dry window then
            "bn1_window_end" => {
                if v.get("w").is_some_and(|x| !x.is_null()) { return; }
                let (Some(lo), Some(hi)) = (u(v, "lo"), u(v, "hi")) else { return };
                push(self, "bn1", lo, hi, Lim::Drop(f(v, "drop").unwrap_or(0.12)), DryGuard::None, "bn1_window_end", u(v, "k"), u(v, "size"), false, None);
            }
            // dip90 SEER: its would-window (a state scored >= sr1_log_thr; ps90_sr1.rs), the same record as BOUNCER's; its own arm "sr1". (The
            // windows at sr1_thr, sr1_thr_window_end, are NOT read: they lie inside these.)
            "sr1_window_end" => {
                if v.get("w").is_some_and(|x| !x.is_null()) { return; }
                let (Some(lo), Some(hi)) = (u(v, "lo"), u(v, "hi")) else { return };
                push(self, "sr1", lo, hi, Lim::Drop(f(v, "drop").unwrap_or(0.12)), DryGuard::None, "sr1_window_end", u(v, "k"), u(v, "size"), false, None);
            }
            // dip92 RECON: a run of ON slots (ps92_rec1.rs), the same record as BOUNCER's; its own arm "rec1". With a live window ("w"): its real tries
            "rec1_window_end" => {
                if v.get("w").is_some_and(|x| !x.is_null()) { return; }
                let (Some(lo), Some(hi)) = (u(v, "lo"), u(v, "hi")) else { return };
                push(self, "rec1", lo, hi, Lim::Drop(f(v, "drop").unwrap_or(0.12)), DryGuard::None, "rec1_window_end", u(v, "k"), u(v, "size"), false, None);
            }
            // dip93 BOTH: a run of slots where SEER and the record rule agree (ps93_both.rs), RECON's record shape; its own arm "both" (whose live
            // tries are the "kind": "sr1" records: paper_win::kind_of)
            "sr1_both_window_end" => {
                if v.get("w").is_some_and(|x| !x.is_null()) { return; }
                let (Some(lo), Some(hi)) = (u(v, "lo"), u(v, "hi")) else { return };
                // its kill mark's numbers: [fills, the mark in SOL], earlier runs' sums
                if let Some(k) = v.get("kill").filter(|k| k.is_object()) {
                    let st = self.stat("both");
                    let x = st.kill.get_or_insert_with(Kill::default);
                    x.n = f(k, "n").unwrap_or(0.0); x.mark = f(k, "mark").unwrap_or(0.0);
                    x.prev = std::array::from_fn(|i| k["prev"].get(i).and_then(|y| y.as_f64()).unwrap_or(0.0));
                    x.judge();
                }
                push(self, "both", lo, hi, Lim::Drop(f(v, "drop").unwrap_or(0.12)), DryGuard::None, "sr1_both_window_end", u(v, "k"), u(v, "size"), false, None);
            }
            // dip95 THE POOL ARM: a window of ON slots on a PumpSwap pool (ps95_pp1.rs), the same record; its exit's slots come with it; its own arm
            // "pp1". The mint's rows after its launch curve are the pool's (the arm's own stream)
            "pp1_window_end" => {
                if v.get("w").is_some_and(|x| !x.is_null()) { return; }
                let (Some(lo), Some(hi)) = (u(v, "lo"), u(v, "hi")) else { return };
                if let (Some(x), Some(a)) = (u(v, "exit").filter(|x| *x > 0), self.arms.get_mut("pp1")) { a.exit = pa::Exit::TimerSlots { slots: x }; }
                push(self, "pp1", lo, hi, Lim::Drop(f(v, "drop").unwrap_or(0.12)), DryGuard::None, "pp1_window_end", u(v, "k"), u(v, "size"), false, None);
            }
            // dip71 LEADCOPY (log): its would-window on T2's path [lo, hi] (a later precursor's first buy extends it; presend_lc_window_end has the
            // final end: the leader's buy + lc_after, or the last slot), lc_k tries per slot, the limit (1 + lc_max_up) x the latest price (the
            // record's "drop" = -lc_max_up), deadline + 1, lc_size; every try the leader-floor guard. A live window: its own tries (dip70)
            "presend_lc_would_arm" => {
                if v.get("w").is_some_and(|w| !w.is_null()) { return; }
                let (Some(lo), Some(hi), Some(sid)) = (u(v, "lo"), u(v, "hi"), u(v, "sid")) else { return };
                let drop = f(v, "drop").unwrap_or(-0.9);
                let wallets: Vec<String> = v.get("leader_wallets").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                let g = DryGuard::Leaders { wallets, t: u(v, "floor_raw").unwrap_or(1_000_000) };
                if let Some(ix) = push(self, "lc", lo, hi, Lim::Drop(drop), g, "presend_lc_would_arm", u(v, "k"), u(v, "size"), true, Some((sid, "lc".to_string()))) {
                    self.pd7_open.insert(("lc".into(), mint.clone(), sid), ix);
                    if let Some(d) = self.dry.get_mut(ix) { d.lc_after = u(v, "after"); }
                }
            }
            "presend_lc_window_end" => {
                let Some(sid) = u(v, "sid") else { return };
                if let Some(ix) = self.pd7_open.remove(&("lc".to_string(), mint.clone(), sid)) {
                    if let Some(d) = self.dry.get_mut(ix) {
                        let hi_final = u(v, "hi").unwrap_or(d.hi);
                        let end_slot = v.get("end").and_then(|e| u(e, "slot"));
                        let why = v.get("end").and_then(|e| s(e, "why")).unwrap_or_default();
                        let lead = v.get("leader").filter(|l| l.is_object()).and_then(|l| u(l, "slot"));
                        d.hi = match (lead, why.as_str()) {
                            // the live window tries on lc_after slots past the leader's buy (no more after it)
                            (Some(ls), _) => hi_final.min(ls + d.lc_after.unwrap_or(2)).max(d.lo),
                            (None, "expired") => hi_final,
                            (None, _) => end_slot.unwrap_or(hi_final).min(hi_final).max(d.lo),
                        };
                        // a leader's buy before the first slot: the live window is disarmed at once (no try)
                        if why == "leader_before_window" { d.k = 0; }
                        d.open = false;
                    }
                }
            }
            // SCH: its would-window on T2's path: [a, e], sch_k tries per slot, (1 - drop) x the latest curve, deadline + 1
            "presend_sch_would_arm" => {
                let sc = v.get("sch").unwrap_or(v);
                let (Some(a), Some(e)) = (u(sc, "a").or_else(|| u(v, "a")), u(sc, "e").or_else(|| u(v, "e"))) else { return };
                let drop = f(v, "drop").unwrap_or(0.12);
                push(self, "sch", a, e, Lim::Drop(drop), DryGuard::None, "presend_sch_would_arm", u(v, "k"), u(v, "size"), false, None);
            }
            // dip70a MC1 (log): the window [lo, hi] opened at mc1_arm (a fire inside it extends it: mc1_window_end has the final hi); the live
            // schedule = mc1_k tries per armed slot, try n at tier n mod 3 (spend base x mult, limit (1 - vSOL drop)^2 x the latest price),
            // deadline + 1. The live arm would NOT have armed it (record order, as ps68_mc1::mc68_arm_live): another window on the token
            // ("overlap"), mc1_max_windows MC1 windows armed ("max_windows"), our position / token account on it ("blocked_position")
            "mc1_arm" | "mc3_arm" => {
                // dip88: MC3's records are MC1's under its own name (kind "mc3", its keys, its armed list)
                let kk = if ev == "mc3_arm" { "mc3" } else { "mc1" };
                if s(v, "mode").as_deref() != Some("log") { return; }      // live: its own tries are the window (not armed live: none)
                let (Some(cw), Some(lo), Some(hi)) = (u(v, "cw"), u(v, "lo"), u(v, "hi")) else { return };
                // an armed window whose end record never came (gone from the dry list, or long past its last slot) holds no slot
                let mut cur = std::mem::take(self.mc_cur(kk));
                cur.retain(|x| self.dry.iter().any(|d| d.kind == kk && d.key.as_ref().is_some_and(|k| k.0 == x.0) && d.mint == x.1 && d.hi + 64 >= lo));
                *self.mc_cur(kk) = cur;
                let k = self.mc_keys(kk).clone();
                let pre = if !v.get("overlap").is_none_or(|x| x.is_null()) { Some("overlap") }
                    else if self.mc_cur(kk).len() as u64 >= k.max_windows.max(1) { Some("max_windows") }
                    else if self.held.contains(&mint) { Some("blocked_position") } else { None };
                let tiers = k.live_tiers();
                let lim = Lim::Drop(tiers.first().map_or(0.088, |t| t.1));
                let src: &'static str = if kk == "mc3" { "mc3_arm" } else { "mc1_arm" };
                if let Some(ix) = push(self, kk, lo, hi, lim, DryGuard::None, src, Some(k.k), Some(k.base), true, Some((cw, kk.into()))) {
                    self.dry[ix].tiers = tiers; self.dry[ix].pre = pre;
                    self.pd7_open.insert((kk.into(), mint.clone(), cw), ix);
                    if pre.is_none() { self.mc_cur(kk).push((cw, mint.clone())); }
                }
            }
            "mc1_window_end" | "mc3_window_end" => {
                let kk = if ev == "mc3_window_end" { "mc3" } else { "mc1" };
                let Some(cw) = u(v, "cw") else { return };
                self.mc_cur(kk).retain(|x| x.0 != cw);
                if let Some(ix) = self.pd7_open.remove(&(kk.to_string(), mint.clone(), cw)) {
                    if let Some(d) = self.dry.get_mut(ix) { if let Some(h) = u(v, "hi") { d.hi = h.max(d.lo); } d.open = false; }
                }
            }
            // MC1's (MC3's) own log paper (its 20 measured offsets behind each dump, before costs): a cross-check beside the dry sender's
            "mc1_paper" | "mc3_paper" => {
                let kk = if ev == "mc3_paper" { "mc3" } else { "mc1" };
                let (n, fl, g) = (1u64, f(v, "fills").unwrap_or(0.0), f(v, "gross").unwrap_or(0.0));
                if let Some(cw) = u(v, "cw") { let e = self.mc_own(kk).entry(cw).or_default(); e.0 += n; e.1 += fl; e.2 += g; }
                let st = self.stat(kk);
                st.own_n += n; st.own_fills += fl; st.own_gross += g;
                if st.mode == "off" { st.mode = "log"; }
            }
            // dip70a PF1: a would-arm in log ("would_arm", no gate) or a paper arm ("arm"): create + 1 .. the creator's first sell +
            // pf1_after_sell (found on the feed), at most create + pf1_window_slots; live: its own tries
            "pf1_decision" => {
                let take = match s(v, "mode").as_deref() {
                    Some("log") => v.get("would_arm").and_then(|x| x.as_bool()) == Some(true) && v.get("gate").is_none_or(|x| x.is_null()),
                    Some("paper") => v.get("arm").and_then(|x| x.as_bool()) == Some(true),
                    _ => false,
                };
                if !take { return; }
                let (Some(c), Some(creator), Some(payer)) = (u(v, "slot"), s(v, "creator"), s(v, "payer")) else { return };
                let idx = v.get("idx").and_then(|x| x.as_i64()).unwrap_or(0);
                let p = self.pf1k.clone();
                if let Some(ix) = push(self, "pf1", c + 1, c + p.window_slots.max(1), Lim::Drop(p.drop), DryGuard::None, "pf1_decision", Some(p.k), Some(p.size), false, None) {
                    self.dry[ix].pf1 = Some(Pf1W { creator, payer, c, idx, after_sell: p.after_sell, sell: None });
                }
            }
            // an arm with a known kind but no would-window record in this build (LR1, GD): counted as unsupported
            "lr1_decision" => { self.stat("lr1").unsupported += 1; self.stat("lr1").mode = "log"; }
            // dip70a GD: GD-R (reactive, live-capable) = its passing triggers, no number; GD-P (pre-sent) = one window per followed graduation
            // on the pool, from the pool's first trade (found on the feed at the settle) to + gd_max_ds + gd_late_slots, cut at the fleet's
            // first pool sell + gd_late_slots (the trigger: a pre-sent try after the dump it waited for is pointless)
            "gd_trigger" => {
                if v.get("pass").and_then(|x| x.as_bool()) == Some(true) { let mode = if s(v, "mode").as_deref() == Some("live") { "live" } else { "log" }; let st = self.stat("gd"); st.unsupported += 1; st.mode = mode; }
                let Some(sl) = u(v, "slot") else { return };
                let late = self.gdk.late;
                let ks: Vec<((String, String, u64), usize)> = self.pd7_open.iter().filter(|(k, _)| k.0 == "gdp" && k.1 == mint).map(|(k, i)| (k.clone(), *i)).collect();
                for (k, ix) in ks {
                    self.pd7_open.remove(&k);
                    if let Some(d) = self.dry.get_mut(ix) { d.hi = d.hi.min(sl + late).max(d.lo); d.open = false; d.cut = Some("his_sell"); }
                }
            }
            "gd_grad" => {
                if v.get("mayhem").and_then(|x| x.as_bool()) == Some(true) || !self.gd_seen.insert(mint.clone()) { return; }
                let Some(sl) = u(v, "slot") else { return };
                let g = self.gdk.clone();
                // hi = a cap (the pool's first trade is usually the migration's slot; the settle puts lo / hi on the pool's first trade)
                if let Some(ix) = push(self, "gdp", sl, sl + g.max_ds + g.late + 3, Lim::Price(0.0), DryGuard::None, "gd_grad", None, Some(g.size), true, Some((sl, "gdp".into()))) {
                    self.pd7_open.insert(("gdp".into(), mint.clone(), sl), ix);
                }
            }
            // GD's own paper (its "pre" row = GD-P: right after his sell, cap = open x 0.97; the +100 mark at gd_size): a cross-check
            "gd_paper" => {
                let Some(r) = v.get("rows").and_then(|x| x.as_array()).and_then(|a| a.iter().find(|r| r.get("row").and_then(|x| x.as_str()) == Some("pre"))) else { return };
                let fill = r.get("fill").and_then(|x| x.as_bool()) == Some(true);
                let g = if fill { r.get("pnl").and_then(|p| f(p, "x100")).unwrap_or(0.0) } else { 0.0 };
                let e = self.gd_own.entry(mint.clone()).or_default(); e.0 += 1; e.1 += fill as u64 as f64; e.2 += g;
                let st = self.stat("gdp");
                st.own_n += 1; st.own_fills += fill as u64 as f64; st.own_gross += g;
                if st.mode == "off" { st.mode = "log"; }
            }
            _ => {}
        }
    }

    // ---------------------------------------------------------------------------------------------------------------- settle
    fn dead(&self, path: &str, t: u64) -> bool {
        let Some(h) = self.lanes.get(path) else { return false };
        let thr = t as f64 - pw::DEAD_LAG_NS;
        let k = h.partition_point(|x| (x.0 as i128) <= thr as i128);
        if k < pw::DEAD_MIN { return false; }
        let lo = k.saturating_sub(pw::DEAD_N);
        h[lo..k].iter().filter(|x| x.1).count() as f64 / (k - lo) as f64 >= pw::DEAD_THR
    }
    fn side(&self, a: &PaperArm) -> ArmSide {
        ArmSide { group: Some(a.group.to_string()), sell_group: a.sell_group.map(String::from), sell_shift: a.exit.sell_shift(), tpsl: Some(a.tpsl) }
    }
    fn horizon(&self, a: &PaperArm) -> u64 { self.cfg.settle_slots + a.exit.sell_shift().max(0) as u64 }

    /// a live window's guard asserts from its tries' records (the CYBER guard's floors: an 8-character prefix of the holder + the floor,
    /// matched to the mint's traders); None: no try carried floors (or the asserts are off)
    /// dip71 LEADCOPY: a live LC window's leaders (trader indices; its arm record's list) and the floor (raw tokens)
    fn lc_leaders(&self, w: &Win) -> Option<(Vec<u32>, u64)> {
        if w.kind != "lc" { return None; }
        let lc = w.arm.as_ref().and_then(|a| a.get("lc"));
        let ls: Vec<u32> = lc.and_then(|x| x.get("leaders")).and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().and_then(|k| self.kix.get(k).copied())).collect()).unwrap_or_default();
        Some((ls, lc.and_then(|x| u(x, "floor_raw")).unwrap_or(1_000_000)))
    }
    fn live_guard(&self, w: &Win, d: &MintTape) -> Option<Vec<TryGuard>> {
        // dip71 LEADCOPY: every live LC try carried the leader floors (its arm record's list, floor raw)
        if self.cfg.guard_asserts {
            if let Some((ls, t)) = self.lc_leaders(w) { return Some(w.tries.iter().map(|_| TryGuard { leaders: ls.clone(), lead_t: t, lead_set: true, ..Default::default() }).collect()); }
        }
        if !self.cfg.guard_asserts || w.tries.iter().all(|a| a.floors.is_empty()) { return None; }
        let mut users: Vec<u32> = d.user.clone();
        users.sort(); users.dedup();
        let find = |pre: &str| users.iter().copied().find(|u| self.keys.get(*u as usize).is_some_and(|k| k.starts_with(pre)));
        Some(w.tries.iter().map(|a| TryGuard { floors: a.floors.iter().filter_map(|(p, fl)| find(p).map(|u| (u, *fl))).collect(), max_viol: a.max_viol, ..Default::default() }).collect())
    }

    /// settle what is due -> the settled windows (paper_window / paper_pair records); `model` None: nothing settles (no model loaded)
    pub fn poll(&mut self, model: &Model, force_all: bool) -> Vec<Settled> {
        let mut out = Vec::new();
        let now = self.slot;
        // LIVE windows
        let due: Vec<(String, u64)> = self.wins.iter().filter(|(_, ow)| !ow.settled && !ow.win.tries.is_empty() && ow.win.mint.is_some()).filter(|(k, ow)| {
            let a = self.arm(&k.0);
            let closed = ow.dis_slot.is_some() || ow.en_slot.is_some_and(|e| now > e + 2);
            force_all || (closed && now >= ow.last_dl.max(ow.en_slot.unwrap_or(0)).max(ow.dis_slot.unwrap_or(0)) + self.horizon(&a))
        }).map(|(k, _)| k.clone()).collect();
        for k in due {
            // dip70a: the arm the window counts under (a PF1 window on a lean_only profile: PF2)
            let kk = self.wins.get(&k).and_then(|ow| ow.alias.clone()).unwrap_or_else(|| k.0.clone());
            let a = self.arm(&kk);
            let ow = self.wins.get(&k).unwrap();
            let mint = ow.win.mint.clone().unwrap();
            let mode: &'static str = if ow.dry || ow.win.tries.iter().all(|t| t.sig.starts_with("dry:")) { "dry" } else { "live" };
            let (p, has_c, rec) = if let Support::Unsupported(why) = a.support {
                (None, false, serde_json::json!({"paper": "unsupported", "why": why}))
            } else {
                match self.by.get(&mint) {
                    None => (None, false, serde_json::json!({"paper": "no_market", "why": "no trade of the mint on the feed"})),
                    Some(d) => {
                        // dip71 LEADCOPY: a live LC try's crossing is the leader's buy (lc_view); no leader buy on the feed: nothing can fill
                        let lcv = if kk == "lc" { self.lc_leaders(&ow.win).map(|(ls, t)| lc_view(&ow.win, d, &ls, t)) } else { None };
                        let wv: &Win = match &lcv { Some(Some(v)) => v, _ => &ow.win };
                        let cxs = if matches!(lcv, Some(None)) { Vec::new() } else { pw::crossings(wv, d, 3) };
                        let dead = |x: &Att| self.dead(x.path.as_deref().unwrap_or(""), x.t.unwrap_or(0));
                        let mut wi = pw::win_input(wv, &cxs, model.dead_lanes, &dead, &self.side(&a));
                        // dip70a: a live MC1 window's tries carry their tier's spend (try n: tier n mod 3)
                        if kk == "mc1" || kk == "mc3" { wi.spends = Some(ow.win.tries.iter().map(|t| t.spend.unwrap_or(wi.spend)).collect()); }
                        let tries_dead = ow.win.tries.iter().filter(|x| x.pos.is_some()).count() - wi.tries.len();
                        let gv = self.live_guard(&ow.win, d);
                        let valid = |ix: usize, s: u64, i: i64| -> bool {
                            let Some(g) = gv.as_ref().and_then(|g| g.get(ix)) else { return true };
                            let sp = ow.win.tries[ix].pos.map_or(0, |p| paper::pos(p.0, p.1, 9));
                            g.valid(d, sp, paper::pos(s, i, 0))
                        };
                        let p = paper::paper_window(Some(d), &wi, model, if gv.is_some() { Some(&valid) } else { None });
                        let r = window_json(&a, model, &p, &cxs.iter().map(|c| (c.s, c.i)).collect::<Vec<_>>(), wi.tries.len(), tries_dead, "tries", 1.0, None);
                        (Some(p), !cxs.is_empty(), r)
                    }
                }
            };
            let mut rec = rec;
            rec["ev"] = "paper_window".into(); rec["arm"] = kk.clone().into(); rec["name"] = a.name.into(); rec["mode"] = mode.into(); rec["w"] = k.1.into(); rec["mint"] = mint.clone().into();
            rec["model"] = model.version.clone().into(); rec["sha"] = model.sha12.clone().into();
            {
                let st = self.stat(&kk);
                st.windows += 1; st.live_windows += 1;
                if st.mode != "live" { st.mode = mode; }
                if let Some(p) = &p { st.paper_fills += p.f; st.live_paper += p.e_net; st.live_var += p.var; }
            }
            if let Some(ow) = self.wins.get_mut(&k) { ow.settled = true; }
            self.settled += 1;
            if let Some(p) = p.clone() { self.pend.push(Pend { key: k.clone(), p, at_slot: now, has_c, arm: kk.clone() }); }
            else if let Some(ow) = self.wins.remove(&k) { for t in &ow.win.tries { self.sig.remove(&t.sig); } }
            out.push(Settled { kind: kk, mode, w: Some(k.1), mint, out: p, rec, weight: 1.0 });
        }
        // windows without a try: a dry run's (the sender did not run: replay) -> the dry sender on the arm record's schedule; a live
        // window whose tries were all withheld -> nothing to settle (dropped, counted)
        let empty: Vec<(String, u64)> = self.wins.iter().filter(|(_, ow)| !ow.settled && ow.win.tries.is_empty()).filter(|(_, ow)| {
            let end = ow.dis_slot.or(ow.en_slot).unwrap_or(ow.opened);
            force_all || (ow.dis_slot.is_some() || ow.en_slot.is_some_and(|e| now > e + 2)) && now >= end + self.cfg.settle_slots
        }).map(|(k, _)| k.clone()).collect();
        for k in empty {
            let Some(ow) = self.wins.remove(&k) else { continue };
            let (Some(arm), Some(mint), true) = (ow.win.arm.as_ref(), ow.win.mint.clone(), ow.dry || self.cfg.dry_empty) else { self.stat(&k.0).no_tries += 1; continue };
            let a = self.arm(&k.0);
            let lo = ow.lo.unwrap_or(ow.opened).max(1);
            let hi = ow.dis_slot.unwrap_or(u64::MAX).min(ow.en_slot.unwrap_or(lo)).max(lo);
            self.dry_id += 1;
            let d = DryWin { id: self.dry_id, kind: k.0.clone(), mint, lo, hi, k: u(arm, "k").filter(|x| *x > 0).unwrap_or(a.k).min(64), lim: Lim::Drop(f(arm, "drop").unwrap_or(0.12)), dl: a.dl,
                size: u(arm, "spend").filter(|x| *x > 0).unwrap_or(a.size), fee: DRY_FEE, tip: DRY_TIP, guard: DryGuard::None, src: "dry_run_arm", open: false, key: None,
                tiers: Vec::new(), pre: None, pf1: None, cut: None, lc_after: None, shadow: None };
            let mut st = self.settle_dry(&d, &a, model);
            st.mode = "dry"; st.w = Some(k.1);
            st.rec["mode"] = "dry".into(); st.rec["w"] = k.1.into();
            if let Some(x) = self.stats.get_mut(&k.0) { x.mode = "dry"; }
            out.push(st);
        }
        // the live outcomes: paper_pair
        let mut keep = Vec::new();
        for pd in std::mem::take(&mut self.pend) {
            let Some(ow) = self.wins.get(&pd.key) else { continue };
            let w = &ow.win;
            let resolved = w.tries.iter().all(|t| w.land(&t.sig).is_some());
            let final_ = if w.fill.is_some() { w.real.is_some() && (w.rent != 0 || now >= pd.at_slot + 20) } else { resolved };
            if !(final_ || force_all || now >= pd.at_slot + self.cfg.pair_wait_slots) { keep.push(pd); continue; }
            let (net, ..) = w.live_net();
            let a = self.arm(&pd.arm);
            let mut rec = serde_json::json!({"ev": "paper_pair", "arm": pd.arm, "name": a.name, "w": pd.key.1, "mint": w.mint, "live": {"filled": w.fill.is_some(), "net": net, "tx_behind": w.tx_behind(),
                "final": final_}, "paper": {"f": pd.p.f, "cond_net": pd.p.cond_net, "e_net": pd.p.e_net, "sigma": pd.p.var.sqrt()}});
            // dip70a PF2: live's own landing story (pf1_window_end land.first: the first landed try after the creator's sell)
            if let Some(l) = &ow.land { rec["live"]["land_first"] = l.clone(); }
            let bw = pw::BarWin { live_filled: w.fill.is_some(), live_net: net as f64, f: pd.p.f, e_net: pd.p.e_net, cond_net: pd.p.cond_net, var: pd.p.var, has_c: pd.has_c, sgn_impl: pd.p.sgn_impl };
            let mode: &'static str = if ow.dry { "dry" } else { "live" };
            let sigs: Vec<String> = w.tries.iter().map(|t| t.sig.clone()).collect();
            let (kind, mint, wid) = (pd.arm.clone(), w.mint.clone().unwrap_or_default(), pd.key.1);
            {
                let st = self.stat(&kind);
                // (the window's paper is already in live_paper / live_var since its settle; paper / var are the dry sender's windows)
                st.paired += 1; st.live += net as f64; st.fills += bw.live_filled as u64;
                if pd.has_c { st.roll.push_back(bw.clone()); if st.roll.len() > DRIFT_N { st.roll.pop_front(); } }
                st.bar.push(bw);
            }
            self.wins.remove(&pd.key);
            for sg in sigs { self.sig.remove(&sg); }
            out.push(Settled { kind, mode, w: Some(wid), mint, out: None, rec, weight: 1.0 });
        }
        self.pend = keep;
        // dip70a PF1: a would-window's end = the creator's first sell (the creator or the create's payer selling, after the create tx) +
        // pf1_after_sell, at most its cap (create + pf1_window_slots)
        {
            let (by, kix) = (&self.by, &self.kix);
            for d in self.dry.iter_mut() {
                let Some(pw) = d.pf1.as_mut() else { continue };
                if pw.sell.is_some() { continue; }
                let Some(t) = by.get(&d.mint) else { continue };
                let us: Vec<u32> = [&pw.creator, &pw.payer].iter().filter_map(|k| kix.get(k.as_str()).copied()).collect();
                if us.is_empty() { continue; }
                for k in t.ub(paper::pos(pw.c, pw.idx, 99_999))..t.len() {
                    if t.s[k] > d.hi { break; }
                    if !t.buy[k] && !t.ours[k] && us.contains(&t.user[k]) { pw.sell = Some((t.s[k], t.i[k])); d.hi = d.hi.min(t.s[k] + pw.after_sell).max(d.lo); break; }
                }
            }
        }
        // LOG windows: the dry sender, in their first slot's order (the caps are applied in that order)
        self.dry.sort_by_key(|d| (d.lo, d.id));
        let mut rest = Vec::new();
        let mut pd7_live: HashSet<usize> = HashSet::new();
        for (ix, d) in std::mem::take(&mut self.dry).into_iter().enumerate() {
            let a = self.arm(&d.kind);
            let due = force_all || (!d.open && now >= d.hi + d.dl + self.horizon(&a)) || (d.open && now >= d.hi + d.dl + self.horizon(&a) + 40);
            if !due { rest.push(d); pd7_live.insert(ix); continue; }
            let s = self.settle_dry(&d, &a, model);
            out.push(s);
        }
        self.dry = rest;
        // the pd7 index map points into the old vector: rebuilt
        self.pd7_open.retain(|_, _| false);
        for (i, d) in self.dry.iter().enumerate() { if let (true, Some((a, k))) = (d.open, d.key.clone()) { self.pd7_open.insert((k, d.mint.clone(), a), i); } }
        let _ = pd7_live;
        self.prune();
        out
    }

    /// THE DRY SENDER for one would-window: the arm's schedule on the feed clock -> its tries -> the paper, weighted by the arm's caps
    fn settle_dry(&mut self, d: &DryWin, a: &PaperArm, model: &Model) -> Settled {
        // dip70a GD-P: the window on the pool (its first trade on the feed), the limit at the pool-open price x the pre-sent cap
        let gdp;
        let d = if d.kind == "gdp" {
            match self.gdp_prep(d) {
                Some(x) => { gdp = x; &gdp }
                None => {
                    // no pool trade of the mint on the feed (GD's pool stream not tee'd / the tape without its PumpSwap rows): no number
                    self.stat("gdp").windows += 1;
                    let rec = serde_json::json!({"ev": "paper_window", "arm": "gdp", "name": a.name, "mode": "log", "w": null, "mint": d.mint, "model": model.version, "sha": model.sha12,
                        "window": [d.lo, d.hi], "src": "dry_sender", "paper": "no_market", "why": "no PumpSwap pool trade of the mint on the feed"});
                    return Settled { kind: d.kind.clone(), mode: "log", w: None, mint: d.mint.clone(), out: None, rec, weight: 0.0 };
                }
            }
        } else { d };
        let mut rec = serde_json::json!({"ev": "paper_window", "arm": d.kind, "name": a.name, "mode": "log", "w": null, "mint": d.mint, "model": model.version, "sha": model.sha12,
            "window": [d.lo, d.hi], "src": "dry_sender"});
        let Some(tape) = self.by.get(&d.mint) else {
            rec["paper"] = "no_market".into(); rec["why"] = "no trade of the mint on the feed".into();
            self.stat(&d.kind).windows += 1;
            return Settled { kind: d.kind.clone(), mode: "log", w: None, mint: d.mint.clone(), out: None, rec, weight: 0.0 };
        };
        let tries = dry_tries(tape, d, &|s| self.slot_start(s), self.cfg.synth_clock);
        let mut w = Win { kind: d.kind.clone(), mint: Some(d.mint.clone()), ..Default::default() };
        w.tries = tries;
        // dip71 LEADCOPY: the guarded tries' crossing is the leader's buy (lc_view); no leader buy on the feed: no crossing, nothing fills
        let lcv = match &d.guard { DryGuard::Leaders { wallets, t } => { let ls: Vec<u32> = wallets.iter().filter_map(|x| self.kix.get(x).copied()).collect(); Some(lc_view(&w, tape, &ls, *t)) } _ => None };
        if let Some(Some(v)) = lcv.clone() { w = v; }
        let cxs = if matches!(lcv, Some(None)) { Vec::new() } else { pw::crossings(&w, tape, 3) };
        let mut wi = pw::win_input(&w, &cxs, false, &|_| false, &self.side(a));
        // dip70a MC1: each try's own tier spend (only one can fill: the paper's first filling try's)
        if !d.tiers.is_empty() { wi.spends = Some(w.tries.iter().map(|t| t.spend.unwrap_or(d.size)).collect()); }
        let g = match &d.guard {
            DryGuard::None => None,
            // the holder's balance at the arm (its record's) moves with its trades AFTER the arm's trade (its index; none: from the next slot)
            DryGuard::Holder { holder, bal, ceiling, from_slot, from_idx } => self.kix.get(holder).map(|u| (Some((*u, *bal, *ceiling)), None,
                match from_idx { Some(i) => paper::pos(*from_slot, *i, 9), None => paper::pos(*from_slot + 1, 0, 0) }, 0, 0)),
            DryGuard::Wf1 { wallet, t, b, from_slot } => Some((None, self.kix.get(wallet).copied(), paper::pos(*from_slot, 0, 0), *t, *b)),
            DryGuard::Leaders { .. } => None,
        };
        // dip71 LEADCOPY: the leaders on the feed (a leader never seen holds nothing: the guard fails as on chain)
        let lead_g: Option<TryGuard> = match &d.guard {
            DryGuard::Leaders { wallets, t } => Some(TryGuard { leaders: wallets.iter().filter_map(|w| self.kix.get(w).copied()).collect(), lead_t: *t, lead_set: true, ..Default::default() }),
            _ => None,
        };
        let valid = |ix: usize, s: u64, i: i64| -> bool {
            if let Some(lg) = &lead_g { let sp = w.tries[ix].pos.map_or(0, |p| paper::pos(p.0, p.1, 9)); return lg.valid(tape, sp, paper::pos(s, i, 0)); }
            let Some((h, wl, from, t, b)) = g else { return true };
            let gd = TryGuard { holder: h.map(|(u, bal, c)| (u, bal, c, ix % 2 == 1)), holder_from: from, watched: wl.into_iter().collect(), wf1_t: t, wf1_b: b,
                wf1_from: from, ..Default::default() };
            let sp = w.tries[ix].pos.map_or(0, |p| paper::pos(p.0, p.1, 9));
            // a WF1 guard without the watched wallet on the feed: no wallet can hold T -> every try fails at g1
            if matches!(d.guard, DryGuard::Wf1 { .. }) && wl.is_none() { return false; }
            gd.valid(tape, sp, paper::pos(s, i, 0))
        };
        // dip93: the arm with a kill mark: also a fill's cautious value
        wi.caut = self.stats.get(&d.kind).is_some_and(|s| s.kill.is_some());
        let mut p = paper::paper_window(Some(tape), &wi, model, if g.is_some() || matches!(d.guard, DryGuard::Wf1 { .. } | DryGuard::Leaders { .. }) { Some(&valid) } else { None });
        // the arm's live caps / one-position rule (expected value)
        let caps = a.caps;
        let f_raw = p.f;
        let exit_slots = a.exit.sell_shift().max(0) as u64 + 1;
        // dip70a MC1: no try while its position is open nor mc1_cooldown slots after its fill
        let exit_slots = if d.kind == "mc1" || d.kind == "mc3" { exit_slots.max(self.mc_keys(&d.kind).cool) } else { exit_slots };
        let own = if d.kind == "mc1" || d.kind == "mc3" { let kk = d.kind.clone(); d.key.as_ref().and_then(|k| self.mc_own(&kk).remove(&k.0)) } else if d.kind == "gdp" { self.gd_own.remove(&d.mint) } else { None };
        let nb = self.cfg.no_budgets;
        let st = self.stats.entry(d.kind.clone()).or_insert_with(|| ArmStat { kind: d.kind.clone(), mode: "log", ..Default::default() });
        st.cap_pos.retain(|x| x.0 >= d.lo);
        st.cap_wins.retain(|x| *x >= d.lo);
        let mut weight = 1.0f64;
        let mut why: Option<&'static str> = None;
        // dip70a: a window the live arm would not have armed (MC1's overlap / max_windows / blocked_position / superseded)
        if let Some(p) = d.pre { weight = 0.0; why = Some(p); }
        else if !nb && caps.max_fills > 0 && st.cap_fills >= caps.max_fills as f64 { weight = 0.0; why = Some("max_fills"); }
        else if !nb && caps.fee_budget > 0 && st.cap_bill >= caps.fee_budget as f64 { weight = 0.0; why = Some("fee_budget"); }
        else if !nb && caps.loss_cap > 0 && -st.cap_net >= caps.loss_cap as f64 { weight = 0.0; why = Some("loss_cap"); }
        else if caps.max_windows > 0 && st.cap_wins.len() as u64 >= caps.max_windows { weight = 0.0; why = Some("max_windows"); }
        else if caps.max_positions > 0 {
            let busy: f64 = st.cap_pos.iter().map(|x| x.1).sum();
            if busy >= caps.max_positions as f64 { weight = 0.0; why = Some("max_positions"); }
            else if caps.max_positions == 1 { let free: f64 = st.cap_pos.iter().map(|x| 1.0 - x.1).product(); if free < 1.0 { weight = free; why = Some("max_positions"); } }
        }
        // dip95 THE POOL ARM: one position per POOL (an earlier window's fill on this token holds it until its sale)
        if d.kind == "pp1" && weight > 0.0 {
            self.pp1_pos.retain(|x| x.1 + 64 >= d.lo);
            let free: f64 = self.pp1_pos.iter().filter(|x| x.0 == d.mint && x.1 >= d.lo).map(|x| 1.0 - x.2).product();
            if free < 1.0 { weight *= free; why = why.or(Some("pool_position")); }
        }
        // (dip70a: a window of the new readers that was not armed holds no window slot; the older arms as dip70)
        if weight > 0.0 || !matches!(d.kind.as_str(), "mc1" | "mc3" | "pf1" | "pf2" | "gdp") { st.cap_wins.push(d.hi); }
        if weight < 1.0 {
            p.f *= weight; p.e_net *= weight; p.var *= weight * weight; p.bill *= weight; p.e_gross *= weight;
            st.capped += 1;
        }
        st.cap_fills += p.f; st.cap_bill += p.bill; st.cap_net += p.e_net;
        if p.f > 0.0 { st.cap_pos.push((d.hi + exit_slots, p.f.min(1.0))); }
        if d.kind == "pp1" && p.f > 0.0 { self.pp1_pos.push((d.mint.clone(), d.hi + exit_slots, p.f.min(1.0))); }
        st.windows += 1; st.log_windows += 1; st.would_fills += p.f; st.paper += p.e_net; st.var += p.var;
        if let Some(k) = st.kill.as_mut() { k.add(f_raw, p.caut, d.hi.saturating_sub(d.lo) + 1); }
        if st.mode != "live" { st.mode = "log"; }
        let mut r = window_json(a, model, &p, &cxs.iter().map(|c| (c.s, c.i)).collect::<Vec<_>>(), wi.tries.len(), 0, "dry_sender", weight, why);
        for (k, v) in rec.as_object().unwrap() { r[k] = v.clone(); }
        r["guard"] = match &d.guard { DryGuard::None => serde_json::Value::Null, DryGuard::Holder { .. } => "holder_check".into(), DryGuard::Wf1 { .. } => "wf1_g1_g6".into(),
            DryGuard::Leaders { .. } => "lc_leader_floors".into() };
        // dip70a: the tiers (MC1), the cut / not-armed reason, PF1's creator sell, the arm's own log paper of this window (MC1)
        if !d.tiers.is_empty() { r["tiers"] = d.tiers.iter().map(|t| serde_json::json!([t.0, t.1])).collect::<Vec<_>>().into(); }
        if let Some(c) = d.cut { r["cut"] = c.into(); }
        if !d.tiers.is_empty() || d.pf1.is_some() || d.kind == "gdp" { r["e_gross"] = p.e_gross.into(); }
        if let Some(p) = &d.pf1 { r["pf1"] = serde_json::json!({"create_slot": p.c, "first_sell": p.sell.map(|x| [x.0 as i64, x.1]), "after_sell": p.after_sell}); }
        if let Some(o) = own { r["arm_paper"] = if d.kind == "gdp" { serde_json::json!({"triggers": o.0, "pre_fills": o.1, "pre_x100_sol": o.2}) } else { serde_json::json!({"dumps": o.0, "fills": o.1, "gross_sol": o.2}) }; }
        if let Lim::Price(p) = d.lim { if d.kind == "gdp" { r["limit"] = p.into(); } }
        if let Some(k) = d.key.as_ref().filter(|_| d.kind == "mc1" || d.kind == "mc3") { r["cw"] = k.0.into(); }
        // dip93: a fill's value without the failed tries' bill: the others unchanged / our SOL in place of the first buys behind it
        if let Some((pl, ca, _)) = p.caut { r["per_fill"] = serde_json::json!({"f": f_raw, "plain": pl.round(), "caut": ca.round()}); }
        // dip73: a skipped re-arm window's shadow says why it was skipped and how it was sampled
        if let Some((why, sample)) = &d.shadow { r["src"] = d.src.into(); r["skip"] = why.clone().into(); r["sample"] = (*sample).into(); }
        Settled { kind: d.kind.clone(), mode: "log", w: None, mint: d.mint.clone(), out: Some(p), rec: r, weight }
    }

    /// dip70a GD-P: the pool's first trade at / after the window's first slot (a pool row: B < the completed curve's virtual tokens; the
    /// curve never goes below them) -> lo = its slot, hi = min(the cut, lo + gd_max_ds + gd_late_slots), the limit = the state BEFORE it
    /// (its amounts taken back out) x gd's pre-sent cap. None: no pool trade on the feed (no number)
    fn gdp_prep(&self, d: &DryWin) -> Option<DryWin> {
        let mut x = d.clone();
        let t = self.by.get(&d.mint)?;
        let k0 = t.lb(paper::pos(d.lo, 0, 0));
        let k = (k0..t.len()).find(|&k| (t.vt[k] as f64) < crate::gd::CURVE_DONE_VTOK as f64 * 0.95 && t.s[k] <= d.hi + 64)?;
        let (vs, vt) = (t.vs[k] as f64, t.vt[k] as f64);
        let (b0, t0) = if t.buy[k] { (vs - t.sol[k] as f64, vt + t.tok[k] as f64) } else { (vs + t.sol[k] as f64, vt - t.tok[k] as f64) };
        let open = if t0 > 0.0 && b0 > 0.0 { b0 / t0 } else { vs / vt };
        x.lo = t.s[k];
        x.hi = d.hi.min(x.lo + self.gdk.max_ds + self.gdk.late).max(x.lo);
        x.lim = Lim::Price(self.gdk.pre_cap * open);
        Some(x)
    }
    /// the feed clock's start of `slot` (its first trade's feed time; the synthetic clock without one)
    pub fn slot_start(&self, slot: u64) -> (u64, u64) {
        if self.cfg.synth_clock { return (slot * SLOT_NS, SLOT_NS); }
        let t0 = self.slot_t.get(&slot).copied();
        let t1 = self.slot_t.range(slot + 1..).next().map(|(s, t)| (*s, *t));
        match (t0, t1) {
            (Some(a), Some((s1, b))) if b > a => (a, (b - a) / (s1 - slot)),
            (Some(a), _) => (a, SLOT_NS),
            (None, _) => {
                // no trade in that slot: interpolate from the nearest earlier slot
                match self.slot_t.range(..slot).next_back() { Some((s0, t)) => (t + (slot - s0) * SLOT_NS, SLOT_NS), None => (slot * SLOT_NS, SLOT_NS) }
            }
        }
    }
    fn prune(&mut self) {
        // every 256 slots of the feed (the poll does not see every slot)
        if self.slot < self.pruned_at + 256 { return; }
        self.pruned_at = self.slot;
        let keep = self.slot.saturating_sub(self.cfg.keep_slots);
        let open: HashSet<String> = self.wins.values().filter_map(|w| w.win.mint.clone()).chain(self.dry.iter().map(|d| d.mint.clone())).collect();
        self.by.retain(|m, d| open.contains(m) || d.s.last().is_some_and(|s| *s >= keep));
        for (m, d) in self.by.iter_mut() {
            if open.contains(m) || d.s.first().is_none_or(|s| *s >= keep) { continue; }
            let cut = d.s.partition_point(|s| *s < keep);
            if cut == 0 { continue; }
            let mut n = MintTape::default();
            for k in cut.saturating_sub(1)..d.len() { n.push(d.s[k], d.i[k], d.j[k], d.buy[k], d.sol[k], d.tok[k], d.vs[k], d.vt[k], d.ours[k], d.user[k], d.t_rx[k], d.sig8[k]); }
            *d = n;
        }
        let ks = self.slot.saturating_sub(self.cfg.keep_slots);
        self.slot_t = self.slot_t.split_off(&ks);
        let wins = &self.wins;
        self.rent_wait.retain(|_, v| { v.retain(|k| wins.contains_key(k)); !v.is_empty() });
    }

    /// THE COMMON PER-ARM STATUS (paper_status.arms): every arm seen this run + the table's unsupported arms seen
    pub fn status(&mut self, model: &Model) -> (Vec<serde_json::Value>, Vec<String>, Vec<(String, serde_json::Value)>) {
        let mut arms = Vec::new();
        let mut parts = Vec::new();
        let mut drift_ch = Vec::new();
        let kinds: Vec<String> = self.stats.keys().cloned().collect();
        for k in kinds {
            let a = self.arm(&k);
            let own = model.own_landing(a.group);
            let st = self.stats.get_mut(&k).unwrap();
            if let Support::Unsupported(why) = a.support {
                arms.push(serde_json::json!({"name": a.name, "kind": k, "mode": st.mode, "windows": st.unsupported, "trust": "unsupported", "why": why}));
                parts.push(format!("{} unsupported", a.name));
                continue;
            }
            // the bar / pairs only for a live arm (a dry run's or a replay's windows have no live outcome)
            let live = st.mode == "live";
            let hc = st.bar.iter().filter(|x| x.has_c).count();
            let b = (live && hc >= BAR_MIN).then(|| pw::bar(&st.bar));
            // the drift check on the rolling span (and the run): out of the owner's bar -> the alarm
            let roll: Vec<pw::BarWin> = st.roll.iter().cloned().collect();
            let rb = (live && roll.len() >= BAR_MIN * 4).then(|| pw::bar(&roll));
            // THE DRIFT ALARM: the owner's bar failed over the last DRIFT_N windows with a crossing (>= 40 of them), or |z| > 3 on the run
            let out_now = rb.as_ref().is_some_and(|x| !x.owner_ok) || b.as_ref().is_some_and(|x| x.z.abs() > 3.0);
            if out_now != st.drift {
                st.drift = out_now;
                if out_now { st.drift_n += 1; }
                let x = rb.clone().or_else(|| b.clone()).unwrap_or_default();
                drift_ch.push((k.clone(), serde_json::json!({"ev": "paper_drift", "arm": k, "name": a.name, "scope": if rb.is_some() { format!("last_{}", roll.len()) } else { "run".into() },
                    "alarm": out_now, "n": x.n, "fills": x.live_fills, "live_sol": x.live, "paper_sol": x.paper, "diff_sol": x.diff, "sigma_sol": x.sigma, "z": x.z, "bar": bar_json(&x)})));
            }
            let trust = if st.mode == "dry" { if own { "dry" } else { "borrowed" } } else if live { if st.drift { "drift" } else if b.as_ref().is_some_and(|x| x.owner_ok) { "ok" } else if b.is_none() { "wait" } else { "out" } } else if own { "rough" } else { "borrowed" };
            // dip70a: PF2's stage-1 windows were never on a real journal: built from the code and a synthetic fixture
            let trust = if k == "pf2" { "unverified" } else { trust };
            let landing = if own { "own".to_string() } else { "borrowed:*".to_string() };
            // the arm's paper: its windows settled on their own tries + its would-windows on the dry sender
            let (paper_sol, sigma) = ((st.live_paper + st.paper) / 1e9, (st.live_var + st.var).sqrt() / 1e9);
            arms.push(serde_json::json!({"name": a.name, "kind": k, "mode": st.mode, "windows": st.windows, "would_fills": st.would_fills, "fills": st.fills, "paper_fills": st.paper_fills,
                "paper_sol": paper_sol, "sigma_sol": sigma, "live_sol": if live { serde_json::json!(st.live / 1e9) } else { serde_json::Value::Null }, "paired": st.paired,
                "blocked": serde_json::Value::Null, "saved_sol": serde_json::Value::Null, "capped": st.capped, "trust": trust, "landing": landing,
                "bar": b.as_ref().map(bar_json), "drift": st.drift, "exit": a.exit.json()}));
            // dip70a: the arm's own log paper (MC1's mc1_paper: before costs, its measured offsets; a cross-check, not in paper_sol)
            if st.own_n > 0 { if let Some(x) = arms.last_mut() { x["arm_paper"] = serde_json::json!({"dumps": st.own_n, "fills": st.own_fills, "gross_sol": st.own_gross}); } }
            if let (Some(k), Some(x)) = (st.kill.as_ref(), arms.last_mut()) { x["kill"] = k.json(); }
            parts.push(if live {
                format!("{} {} live {:+.3} paper {:+.3} ±{:.3}{} fills {}/{:.1} [{}]", a.name, st.mode.to_uppercase(), st.live / 1e9, paper_sol, sigma,
                    b.as_ref().map(|x| format!(" z {:+.1}", x.z)).unwrap_or_default(), st.fills, st.paper_fills, trust)
            } else {
                format!("{} {} paper {:+.3} ±{:.3} would-fills {:.1} of {} windows{} [{}]", a.name, st.mode.to_uppercase(), paper_sol, sigma, st.would_fills + st.paper_fills, st.windows,
                    if st.capped > 0 { format!(" ({} capped)", st.capped) } else { String::new() }, trust)
            });
            if let (Some(k), Some(x)) = (st.kill.as_ref(), parts.last_mut()) { x.push_str(&format!(" ({})", k.txt())); }
        }
        (arms, parts, drift_ch)
    }
    /// dip93: the kill marks whose verdict fell since the last call: (kind, name, its numbers, its words)
    pub fn kill_news(&mut self) -> Vec<(String, &'static str, serde_json::Value, String)> {
        let ks: Vec<String> = self.stats.iter().filter(|(_, s)| s.kill.as_ref().is_some_and(|k| k.at.is_some() && !k.told)).map(|(k, _)| k.clone()).collect();
        let mut out = Vec::new();
        for k in ks { let n = self.arm(&k).name; if let Some(x) = self.stats.get_mut(&k).and_then(|s| s.kill.as_mut()) { x.told = true; out.push((k, n, x.json(), x.txt())); } }
        out
    }
}

/// dip71 LEADCOPY: the window as the paper's crossing search must see it. An LC try can fill only once a leader holds the floor (its guard),
/// so its trigger is the LEADER'S BUY, not the first trade under its limit (its limit is above the price): the tries signed before the first
/// trade that gave a leader >= `t` raw tokens are viewed as signed right before that trade (their slot deadline unchanged: one that expired
/// before it cannot cross). None: no leader reached the floor on the tape (no crossing: nothing can fill)
pub fn lc_view(w: &Win, d: &MintTape, leaders: &[u32], t: u64) -> Option<Win> {
    let mut bal: HashMap<u32, i128> = HashMap::new();
    let mut at: Option<usize> = None;
    for k in 0..d.len() {
        if !leaders.contains(&d.user[k]) { continue; }
        let b = bal.entry(d.user[k]).or_default();
        *b += if d.buy[k] { d.tok[k] as i128 } else { -(d.tok[k] as i128) };
        if *b >= t.max(1) as i128 { at = Some(k); break; }
    }
    let k = at?;
    let (sl, il) = (d.s[k], d.i[k]);
    let mut v = w.clone();
    for a in v.tries.iter_mut() {
        if let Some((s, i)) = a.pos { if (s, i) < (sl, il) { a.pos = Some(if il > 0 { (sl, il - 1) } else { (sl.saturating_sub(1), 1_000_000) }); } }
    }
    Some(v)
}

/// the synthetic feed clock: slot x 214 ms + index x 214 ms / 1,100 (the study's la3 placement)
pub fn synth_t(slot: u64, idx: i64) -> u64 { slot * SLOT_NS + (idx.clamp(0, BLK as i64) as u64) * SLOT_NS / BLK }

pub fn bar_json(x: &pw::Bar) -> serde_json::Value {
    serde_json::json!({"n": x.n, "n_c": x.n_c, "fills": x.live_fills, "paper_fills": x.paper_fills, "live_sol": x.live, "paper_sol": x.paper, "diff_sol": x.diff, "tol_sol": x.tol,
        "sigma_sol": x.sigma, "z": x.z, "total_ok": x.owner_total, "sign_ok": x.sign2, "agree_ok": x.agree2, "rate_ok": x.rate, "rate2_ok": x.rate2, "owner_ok": x.owner_ok,
        "same_sign": x.same_sign, "sign_ideal": x.sign_impl, "agree": x.agree_c, "agree_ideal": x.agree_impl, "rate_rel": x.rate_rel})
}

/// the paper_window record's numbers
#[allow(clippy::too_many_arguments)]
pub fn window_json(a: &PaperArm, model: &Model, p: &PaperOut, cross: &[(u64, i64)], tries: usize, tries_dead: usize, src: &str, weight: f64, why: Option<&str>) -> serde_json::Value {
    let own = model.own_landing(a.group);
    serde_json::json!({"paper": "ok", "crossings": cross, "tries": tries, "tries_dead": tries_dead, "f": p.f, "e_net": p.e_net, "cond_net": p.cond_net, "bill": p.bill,
        "sigma": p.var.sqrt(), "cell": p.cell, "landing": if own { "own".to_string() } else { format!("borrowed:{}", p.cell.as_deref().unwrap_or("*")) },
        "sells": if model.own_sells(a.group) { "own" } else { "borrowed" }, "exit": a.exit.json(), "tpsl": a.tpsl.map(|(t, s)| [t, s]),
        "asserts": a.asserts.iter().map(|x| x.name()).collect::<Vec<_>>(), "caps": {"weight": weight, "why": why}, "src": src})
}

/// THE DRY SENDER's schedule: k tries per armed slot at (j + 0.5) / k of the slot on the feed clock, each signed on the newest trade of the
/// mint seen by then (its position, its curve: the limit), the slot deadline + dl, the arm's size and fee. Never a transaction.
pub fn dry_tries(d: &MintTape, w: &DryWin, slot_start: &dyn Fn(u64) -> (u64, u64), synth: bool) -> Vec<Att> {
    let mut out = Vec::new();
    // a trade's feed time (the synthetic clock where the feed gave none)
    let tt = |k: usize| if d.t_rx[k] != 0 && !synth { d.t_rx[k] } else { synth_t(d.s[k], d.i[k]) };
    // the newest trade of the mint at or before slot s with its feed time <= t (binary search to the slot's end, then back over the few
    // trades of that slot not seen yet)
    let newest = |s: u64, t: u64| -> Option<usize> {
        let mut k = d.ub(paper::pos(s, 99_999, 9));
        while k > 0 { k -= 1; if tt(k) <= t { return Some(k); } if d.s[k] + 2 < s { break; } }
        None
    };
    let base = { let (t0, _) = slot_start(w.lo); newest(w.lo, t0).map(|k| d.price(k)) };
    let mut n = 0u64;
    for s in w.lo..=w.hi.min(w.lo + 400) {
        let (t0, ns) = slot_start(s);
        for j in 0..w.k {
            let t = t0 + ((j as f64 + 0.5) / w.k as f64 * ns as f64) as u64;
            // the newest trade of the mint seen by then (its feed time <= the try's)
            let Some(k) = newest(s, t) else { continue };
            let price = d.price(k);
            // dip70a MC1: try n (0-based) takes tier n mod len: its spend, its limit (1 - the tier's price drop) x the latest price
            let tier = (!w.tiers.is_empty()).then(|| w.tiers[(n as usize) % w.tiers.len()]);
            let lim = if let Some(t) = tier { (1.0 - t.1) * price } else { match w.lim {
                Lim::Drop(x) => (1.0 - x) * price,
                Lim::Price(p) => p,
                Lim::RatioSign(r) => r * price,
                Lim::RatioBase(r) => r * base.unwrap_or(price),
                Lim::Vsol(v) => { let (vs, vt) = (d.vs[k] as f64, d.vt[k] as f64); (v as f64) * (v as f64) / (vs * vt) }
                // dip78 MC2: the gate's V_max on the signing curve (0: no allowed state = a limit no curve meets)
                Lim::Gate07 => { let v = pa::gate07_vmax(d.vs[k]) as f64; let (vs, vt) = (d.vs[k] as f64, d.vt[k] as f64); v * v / (vs * vt) }
            } };
            n += 1;
            out.push(Att { t: Some(t), sig: format!("dry:{}:{n}", w.id), slot: Some(s), lim: Some(lim), p: Some(price), spend: Some(tier.map_or(w.size, |t| t.0)), cu: Some(1_000_000),
                cu_price: Some(w.fee.saturating_sub(paper::BASE_FEE)), tip: Some(w.tip), path: None, deadline: Some(s + w.dl), pos: Some((d.s[k], d.i[k])), mint: Some(String::new()), floors: Vec::new(), max_viol: 0 });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tr(m: &str, buy: bool, sol: u64, tok: u64, user: &str, vs: u64, vt: u64) -> FeedTrade { FeedTrade { mint: m.into(), buy, sol, tok, user: user.into(), vs, vt } }
    #[test]
    fn dry_sender_schedule_and_no_transaction() {
        // a mint trading every slot; a 2-slot window, 3 tries per slot: 6 tries, each signed on the newest trade seen, limit = (1 - 0.1) x its price
        let mut o = Online::new(OnlineCfg { synth_clock: true, ..Default::default() });
        let (mut vs, mut vt) = (30_000_000_000u64, 1_000_000_000_000u64);
        for s in 100..110u64 {
            for i in [100u64, 500, 900] { vs += 10_000_000; vt -= 300_000_000; o.on_trades(s, i, 0, &[tr("M", true, 10_000_000, 300_000_000, "X", vs, vt)]); }
        }
        let d = DryWin { id: 1, kind: "sch".into(), mint: "M".into(), lo: 103, hi: 104, k: 3, lim: Lim::Drop(0.1), dl: 1, size: 100_000_000, fee: 5_110, tip: 100_000,
            guard: DryGuard::None, src: "t", open: false, key: None, tiers: Vec::new(), pre: None, pf1: None, cut: None, lc_after: None, shadow: None };
        let t = dry_tries(&o.by["M"], &d, &|s| o.slot_start(s), true);
        assert_eq!(t.len(), 6);
        // try 1 of slot 103 at 1/6 of the slot (index ~183): signed on (103, 100); try 2 at 1/2 (index 550): on (103, 500)
        assert_eq!(t[0].pos, Some((103, 100)));
        assert_eq!(t[1].pos, Some((103, 500)));
        assert_eq!(t[0].deadline, Some(104));
        let k = o.by["M"].lb(paper::pos(103, 100, 0));
        assert!((t[0].lim.unwrap() - 0.9 * o.by["M"].price(k)).abs() < 1e-18);
        assert_eq!(t[0].fee(), 5_110);
        assert!(t.iter().all(|a| a.sig.starts_with("dry:")), "a dry try is a schedule entry, never a signed transaction");
    }
    #[test]
    fn the_trade_ring_is_pruned() {
        // 20,000 slots of trades on 50 mints without any window: only the last keep_slots (3,000) stay
        let mut o = Online::new(OnlineCfg { synth_clock: true, ..Default::default() });
        let m = Model::from_bytes(br#"{"version": "t", "scheme": ["rb", "flb"], "offset_mode": "ratio", "cells": {"*|*|*": [[[3, true, 0.0, 1.0, 1.0]]]},
            "sell": {"*": [[1, 20]]}, "land_rate": {"*": 0.97}, "sell_cost": {"*": 1265000}}"#).unwrap();
        for s in 1..20_000u64 {
            o.on_trades(s, 10, 0, &[tr(&format!("M{}", s % 50), true, 1, 1, "X", 30_000_000_000, 1_000_000_000_000)]);
            if s % 3 == 0 { o.poll(&m, false); }
        }
        let n: usize = o.by.values().map(|d| d.len()).sum();
        assert!(n <= 3_000 + 50 * 2 + 256, "the ring keeps ~keep_slots of trades: {n}");
    }
    /// dip73 RA SKIP SHADOW: the shadow record -> a dry window of the arm "rearm_skip" (RA's rules: the limit (1 - drop) x the latest price,
    /// the record's k / size, RA's landing group), its paper_window tagged (src rearm_skip_shadow, skip, sample); the live RA arm gets nothing
    #[test]
    fn dip73_rearm_skip_shadow_window() {
        let mut o = Online::new(OnlineCfg { synth_clock: true, ..Default::default() });
        let m = tmodel();
        mint_every_slot(&mut o, "M", 990, 1040);
        o.on_rec(&serde_json::json!({"ev": "presend_live_rearm_skip_shadow", "why": "fresh_holders", "mint": "M", "dump": {"slot": 1000}, "lo": 1003, "hi": 1023, "drop": 0.12,
            "k": 12, "size": 650_000_000u64, "sample": 1.0}));
        assert_eq!(o.dry.len(), 1);
        let d = &o.dry[0];
        assert_eq!((d.kind.as_str(), d.lo, d.hi, d.k, d.size, d.lim, d.src, d.shadow.clone()), ("rearm_skip", 1003, 1023, 12, 650_000_000, Lim::Drop(0.12), "rearm_skip_shadow",
            Some(("fresh_holders".to_string(), 1.0))));
        let st = o.poll(&m, true);
        let r = st.iter().find(|s| s.kind == "rearm_skip").map(|s| s.rec.clone()).expect("settled");
        assert_eq!((r["ev"].as_str(), r["arm"].as_str(), r["name"].as_str(), r["src"].as_str(), r["skip"].as_str(), r["sample"].as_f64(), r["mode"].as_str()),
            (Some("paper_window"), Some("rearm_skip"), Some("RA-SKIP"), Some("rearm_skip_shadow"), Some("fresh_holders"), Some(1.0), Some("log")));
        assert!(st.iter().all(|s| s.kind != "rearm"), "the live RA arm gets no window");
        assert_eq!(o.arm("rearm_skip").group, "rearm");
        // a sampled reason keeps its rate on the record (the monitor weights it 1 / sample)
        o.on_rec(&serde_json::json!({"ev": "presend_live_rearm_skip_shadow", "why": "rearm_age", "mint": "M", "lo": 1005, "hi": 1025, "drop": 0.12, "sample": 0.1}));
        assert_eq!(o.dry.last().and_then(|d| d.shadow.clone()), Some(("rearm_age".to_string(), 0.1)));
    }
    /// dip95 THE POOL ARM: its window's record -> a dry window of the arm "pp1" (its k / size / limit, the exit's slots from the record, RA's
    /// landing borrowed) -> a paper_window; ONE POSITION PER POOL: a later window on the same token is only counted for the part of it that
    /// is free, another token's window is not touched; a live window ("w") or an empty one is none
    #[test]
    fn dip95_pp1_window_record_and_one_position_per_pool() {
        let mut o = Online::new(OnlineCfg { synth_clock: true, ..Default::default() });
        // the frozen LM-v2 the runs use
        let m = Model::load(&format!("{}/testdata/dip70/paper_model_v2.json", env!("CARGO_MANIFEST_DIR"))).unwrap();
        // both tokens rise by small buys; slots 1021, 1027 and 1061 have a dump to 0.81 x the price, bought back in the same slot (the buys are
        // limits 12 % under the price: without such a dump nothing of a window fills)
        for mint in ["M", "N"] {
            let (mut vs, mut vt) = (40_000_000_000u64, 800_000_000_000_000u64);
            for s in 1000..1080u64 {
                for i in [100u64, 500, 900] { vs += 10_000_000; vt -= 200_000_000_000; o.on_trades(s, i, 0, &[tr(mint, true, 10_000_000, 200_000_000_000, "X", vs, vt)]); }
                if [1021, 1027, 1061].contains(&s) {
                    let (v2, t2) = (vs / 10 * 9, vt / 9 * 10);
                    o.on_trades(s, 950, 0, &[tr(mint, false, vs - v2, t2 - vt, "D", v2, t2)]);
                    // the paper's landing is some trades behind the dump: it stays down for ten small ones
                    for j in 0..10u64 { o.on_trades(s, 951 + j, 0, &[tr(mint, j % 2 == 0, 1_000, 0, "Z", v2, t2)]); }
                    o.on_trades(s, 990, 0, &[tr(mint, true, vs - v2, t2 - vt, "Y", vs, vt)]);
                }
            }
        }
        let w = |mint: &str, lo: u64, hi: u64| serde_json::json!({"ev": "pp1_window_end", "mint": mint, "pool": "P", "mode": "log", "w": null, "cw": 1, "lo": lo, "hi": hi, "k": 10, "size": 490_000_000u64, "drop": 0.12, "exit": 7});
        o.on_rec(&w("M", 1020, 1025));
        let d = &o.dry[0];
        assert_eq!((d.kind.as_str(), d.lo, d.hi, d.k, d.size, d.lim, d.src, d.open), ("pp1", 1020, 1025, 10, 490_000_000, Lim::Drop(0.12), "pp1_window_end", false));
        let a = o.arm("pp1");
        assert_eq!((a.name, a.group, a.exit.clone(), a.tpsl, a.caps.max_fills, a.caps.max_positions, a.log_window), ("POOL", "rearm", pa::Exit::TimerSlots { slots: 7 }, None, 100, 0, Some("pp1_window_end")));
        o.on_rec(&w("M", 1026, 1028)); o.on_rec(&w("N", 1026, 1028)); o.on_rec(&w("M", 1060, 1062));
        let mut live = w("N", 1040, 1041); live["w"] = 5.into();
        o.on_rec(&live); o.on_rec(&w("N", 1041, 1040));
        assert_eq!(o.dry.len(), 4, "a live window and an empty one are none");
        let st: Vec<Settled> = o.poll(&m, true).into_iter().filter(|s| s.kind == "pp1").collect();
        let g = |mint: &str, lo: u64| st.iter().find(|s| s.mint == mint && s.rec["window"][0].as_u64() == Some(lo)).unwrap_or_else(|| panic!("no {mint} {lo}: {:?}", st.iter().map(|s| s.rec.to_string()).collect::<Vec<_>>()));
        let f = |s: &Settled| s.out.as_ref().map_or(0.0, |p| p.f);
        let (a1, a2, b, a3) = (g("M", 1020), g("M", 1026), g("N", 1026), g("M", 1060));
        assert!(st.len() == 4 && f(a1) > 0.0 && a1.rec["ev"] == "paper_window" && a1.rec["arm"] == "pp1" && a1.weight == 1.0, "{}", a1.rec);
        // the same shape of window on both tokens: M's is scaled by what its first window left free, N's is whole; long after the sale M is free again
        assert!((a2.weight - (1.0 - f(a1).min(1.0))).abs() < 1e-9 && b.weight == 1.0 && a3.weight == 1.0, "weights {} {} {}", a2.weight, b.weight, a3.weight);
        assert!((f(a2) - f(b) * a2.weight).abs() < 1e-9);
    }
    /// dip95: a pool that GD and the pool arm both follow comes twice: every trade once on the token's tape, whatever the order; two
    /// different trades of one tx stay two
    #[test]
    fn dip95_pool_trades_once() {
        let mut o = Online::new(OnlineCfg { synth_clock: true, ..Default::default() });
        let (a, b) = (tr("M", true, 5, 7, "X", 100, 1000), tr("M", false, 6, 8, "X", 94, 1008));
        o.on_pool_trades(50, 3, 0, &[a.clone(), b.clone()]);
        o.on_pool_trades(50, 3, 0, &[a.clone(), b.clone()]);
        o.on_pool_trades(50, 3, 0, &[a.clone()]);
        assert_eq!(o.by["M"].len(), 2);
        o.on_pool_trades(50, 4, 0, &[a.clone()]); o.on_pool_trades(51, 3, 0, &[a.clone()]); o.on_pool_trades(50, 3, 0, &[a.clone(), tr("N", true, 5, 7, "X", 100, 1000)]);
        assert_eq!((o.by["M"].len(), o.by["N"].len()), (4, 1), "another tx, another slot, the part that is new");
    }
    /// dip75 E5F (log only): the rival-follow shadow window's record -> a dry window of the arm "e5f" (name E5F: our limit (1 - drop) x the
    /// latest price, the record's k / size, RA's landing library borrowed, the sell one slot after the landing); a window without an
    /// armed slot (hi < lo) is none; the RA arms get nothing
    #[test]
    fn dip75_e5f_window_record() {
        let mut o = Online::new(OnlineCfg { synth_clock: true, ..Default::default() });
        let m = tmodel();
        mint_every_slot(&mut o, "M", 1010, 1040);
        o.on_rec(&serde_json::json!({"ev": "e5f_window", "w": 2, "mint": "M", "mode": "log", "lo": 1021, "hi": 1024, "k": 12, "size": 500_000_000u64, "drop": 0.12, "close": "would_fill"}));
        assert_eq!(o.dry.len(), 1);
        let d = &o.dry[0];
        assert_eq!((d.kind.as_str(), d.lo, d.hi, d.k, d.size, d.lim, d.src, d.open), ("e5f", 1021, 1024, 12, 500_000_000, Lim::Drop(0.12), "e5f_window", false));
        let a = o.arm("e5f");
        assert_eq!((a.name, a.group, a.exit.clone(), a.tpsl, a.log_window), ("E5F", "rearm", pa::Exit::TimerSlots { slots: 1 }, None, Some("e5f_window")));
        o.on_rec(&serde_json::json!({"ev": "e5f_window", "w": 3, "mint": "M", "lo": 1031, "hi": 1030, "k": 12, "size": 500_000_000u64, "drop": 0.12}));
        assert_eq!(o.dry.len(), 1, "no armed slot: no paper window");
        let st = o.poll(&m, true);
        let r = st.iter().find(|s| s.kind == "e5f").map(|s| s.rec.clone()).expect("settled");
        assert_eq!((r["ev"].as_str(), r["arm"].as_str(), r["name"].as_str(), r["src"].as_str(), r["mode"].as_str(), r["tries"].as_u64()),
            (Some("paper_window"), Some("e5f"), Some("E5F"), Some("dry_sender"), Some("log"), Some(12 * 4)));
        assert!(st.iter().all(|s| s.kind != "rearm" && s.kind != "rearm_skip"));
    }
    /// dip78 MC2: the E5-follow window's record -> a dry window of the arm "mc2" (the decoded gate t07 as the limit, the record's k / size, RA's
    /// landing library borrowed, the sell one slot after the landing); a window with a live part: none (its real tries are the live arm)
    #[test]
    fn dip78_mc2_window_record() {
        let mut o = Online::new(OnlineCfg { synth_clock: true, ..Default::default() });
        let m = tmodel();
        mint_every_slot(&mut o, "M", 1010, 1040);
        o.on_rec(&serde_json::json!({"ev": "mc2_window", "w": 2, "mint": "M", "mode": "log", "lo": 1021, "hi": 1024, "k": 8, "size": 250_000_000u64, "live": null, "close": "would_fill"}));
        assert_eq!(o.dry.len(), 1);
        let d = &o.dry[0];
        assert_eq!((d.kind.as_str(), d.lo, d.hi, d.k, d.size, d.lim, d.src), ("mc2", 1021, 1024, 8, 250_000_000, Lim::Gate07, "mc2_window"));
        let a = o.arm("mc2");
        assert_eq!((a.name, a.group, a.exit.clone(), a.tpsl, a.log_window), ("MC2", "rearm", pa::Exit::TimerSlots { slots: 1 }, None, Some("mc2_window")));
        o.on_rec(&serde_json::json!({"ev": "mc2_window", "w": 3, "mint": "M", "mode": "live", "lo": 1031, "hi": 1033, "k": 8, "size": 250_000_000u64, "live": {"w": 7}}));
        assert_eq!(o.dry.len(), 1, "a window with a live part: its own tries");
        let st = o.poll(&m, true);
        let r = st.iter().find(|s| s.kind == "mc2").map(|s| s.rec.clone()).expect("settled");
        assert_eq!((r["ev"].as_str(), r["arm"].as_str(), r["name"].as_str(), r["src"].as_str(), r["mode"].as_str(), r["tries"].as_u64()),
            (Some("paper_window"), Some("mc2"), Some("MC2"), Some("dry_sender"), Some("log"), Some(8 * 4)));
        // the gate's V_max on the signing vSOL: the 2.0 SOL line at 40, 4.08 % at 50, the band top 90, none below
        assert_eq!((pa::gate07_vmax(40_000_000_000), pa::gate07_vmax(50_000_000_000), pa::gate07_vmax(120_000_000_000), pa::gate07_vmax(1_000_000_000)),
            (38_000_000_000, 47_960_000_000, 90_000_000_000, 0));
    }
    fn tmodel() -> Model {
        Model::from_bytes(br#"{"version": "t", "scheme": ["rb", "flb"], "offset_mode": "ratio", "cells": {"*|*|*": [[[3, true, 0.0, 1.0, 1.0]]]},
            "sell": {"*": [[1, 20]]}, "land_rate": {"*": 0.97}, "sell_cost": {"*": 1265000}}"#).unwrap()
    }
    fn mint_every_slot(o: &mut Online, m: &str, from: u64, to: u64) {
        let (mut vs, mut vt) = (40_000_000_000u64, 800_000_000_000_000u64);
        for s in from..to { for i in [100u64, 500, 900] { vs += 10_000_000; vt -= 200_000_000_000; o.on_trades(s, i, 0, &[tr(m, true, 10_000_000, 200_000_000_000, "X", vs, vt)]); } }
    }
    #[test]
    fn dip70a_mc1_reader_keys_tiers_and_live_rules() {
        let mut o = Online::new(OnlineCfg { synth_clock: true, ..Default::default() });
        mint_every_slot(&mut o, "M", 100, 140);
        mint_every_slot(&mut o, "N", 100, 140);
        // the run's keys (dip68.mc1 = MC1's whole state): k 3, base 0.4 SOL, exit 2, cooldown 3
        o.on_rec(&serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip68": {"mc1": {"mc1": "log", "mc1_k": 3, "mc1_size_base": 0.4, "mc1_exit": 2, "mc1_cooldown": 3,
            "mc1_tiers": [[0.045, 1.0], [0.08, 1.5], [0.11, 2.0]], "mc1_max_windows": 1, "mc1_max_fills": 150, "mc1_fee_cap": 0.3, "mc1_loss_cap": 0.1}}}));
        assert_eq!((o.mc1k.k, o.mc1k.base, o.mc1k.exit, o.mc1k.cool), (3, 400_000_000, 2, 3));
        assert_eq!((o.arm("mc1").k, o.arm("mc1").size, o.arm("mc1").exit.clone()), (3, 400_000_000, pa::Exit::TimerSlots { slots: 2 }));
        // cw 1 armed; cw 2 (another token) while cw 1 is armed: max_windows; cw 3 on a token with another window: overlap
        o.on_rec(&serde_json::json!({"ev": "mc1_arm", "mode": "log", "cw": 1, "lo": 103, "hi": 108, "mint": "M", "overlap": null, "w": null}));
        o.on_rec(&serde_json::json!({"ev": "mc1_arm", "mode": "log", "cw": 2, "lo": 104, "hi": 109, "mint": "N", "overlap": null, "w": null}));
        o.on_rec(&serde_json::json!({"ev": "mc1_arm", "mode": "live", "cw": 9, "lo": 104, "hi": 109, "mint": "N", "overlap": null, "w": 5}));
        assert_eq!(o.dry.len(), 2, "a live mc1_arm opens no dry window (its own tries are the window)");
        o.on_rec(&serde_json::json!({"ev": "mc1_paper", "cw": 1, "mint": "M", "slot": 105, "fills": 0.4, "gross": 0.01}));
        o.on_rec(&serde_json::json!({"ev": "mc1_window_end", "cw": 2, "lo": 104, "hi": 109, "mint": "N"}));
        // a fire inside cw 1 extended it to 110
        o.on_rec(&serde_json::json!({"ev": "mc1_window_end", "cw": 1, "lo": 103, "hi": 110, "mint": "M"}));
        o.on_rec(&serde_json::json!({"ev": "mc1_arm", "mode": "log", "cw": 3, "lo": 120, "hi": 125, "mint": "N", "overlap": "t2", "w": null}));
        assert_eq!(o.dry.iter().map(|d| (d.key.as_ref().unwrap().0, d.lo, d.hi, d.open, d.pre)).collect::<Vec<_>>(),
            vec![(1, 103, 110, false, None), (2, 104, 109, false, Some("max_windows")), (3, 120, 125, true, Some("overlap"))]);
        // the tiers: 0.4 / 0.6 / 0.8 SOL at the PRICE drops 1 - (1 - vSOL drop)^2; try n takes tier n mod 3
        let d = o.dry[0].clone();
        assert_eq!(d.tiers.iter().map(|t| t.0).collect::<Vec<_>>(), vec![400_000_000, 600_000_000, 800_000_000]);
        assert!((d.tiers[1].1 - (1.0 - 0.92f64 * 0.92)).abs() < 1e-12);
        assert_eq!(d.k, 3);
        let t = dry_tries(&o.by["M"], &d, &|s| o.slot_start(s), true);
        assert_eq!(t.len(), 3 * 8, "3 tries x the 8 armed slots 103..=110");
        for (n, a) in t.iter().enumerate() {
            assert_eq!(a.spend, Some(d.tiers[n % 3].0));
            assert!((a.lim.unwrap() - (1.0 - d.tiers[n % 3].1) * a.p.unwrap()).abs() < 1e-18);
            assert_eq!(a.deadline, Some(a.slot.unwrap() + 1));
            assert!(a.sig.starts_with("dry:"), "never a transaction");
        }
        let set = o.poll(&tmodel(), true);
        let w: Vec<&Settled> = set.iter().filter(|x| x.kind == "mc1").collect();
        assert_eq!(w.len(), 3);
        assert_eq!(w[1].rec["caps"]["why"], "max_windows");
        assert_eq!(w[1].weight, 0.0);
        assert_eq!(w[2].rec["caps"]["why"], "overlap");
        assert_eq!(w[0].rec["arm_paper"]["dumps"], 1);
        assert_eq!(w[0].rec["tiers"][2][0], 800_000_000);
        let (arms, _, _) = o.status(&tmodel());
        let m = arms.iter().find(|x| x["kind"] == "mc1").unwrap();
        assert_eq!((m["windows"].as_u64(), m["trust"].as_str(), m["arm_paper"]["dumps"].as_u64()), (Some(3), Some("borrowed"), Some(1)));
    }
    /// dip88: MC3 in the common paper = MC1's reader under its own names: its keys (dip87.mc3), its log windows (mc3_arm / mc3_window_end),
    /// its own paper (mc3_paper), its tiers and cooldown; beside MC1 each keeps its own max_windows count; a T2 arm takes either over,
    /// MC1 / MC3 never each other
    #[test]
    fn dip88_mc3_reader_beside_mc1() {
        let mut o = Online::new(OnlineCfg { synth_clock: true, ..Default::default() });
        mint_every_slot(&mut o, "M", 100, 140);
        mint_every_slot(&mut o, "N", 100, 140);
        assert_eq!(o.arm("mc3").name, "MC3");
        assert_eq!(o.arm("mc3").group, "mc1", "MC1's landing group");
        o.on_rec(&serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip87": {"mc3": {"mc3": "log", "mc3_k": 12, "mc3_size_base": 0.25, "mc3_exit": 1, "mc3_cooldown": 2,
            "mc3_tiers": [[0.0408, 1.0]], "mc3_max_windows": 1, "mc3_max_fills": 100, "mc3_fee_cap": 0.4, "mc3_loss_cap": 0.5}}}));
        assert_eq!((o.mc3k.k, o.mc3k.base, o.mc3k.tiers.clone(), o.mc3k.max_fills, o.mc3k.fee_cap), (12, 250_000_000, vec![(0.0408, 1.0)], 100, 400_000_000));
        assert_eq!(o.mc1k, Mc1Keys::default(), "MC1's keys untouched");
        assert_eq!((o.arm("mc3").size, o.arm("mc3").caps.loss_cap), (250_000_000, 500_000_000));
        // MC1 cw 1 on M; MC3 cw 1 on N (its own counter: no max_windows from MC1's)
        o.on_rec(&serde_json::json!({"ev": "mc1_arm", "mode": "log", "cw": 1, "lo": 103, "hi": 108, "mint": "M", "overlap": null, "w": null}));
        o.on_rec(&serde_json::json!({"ev": "mc3_arm", "mode": "log", "cw": 1, "lo": 104, "hi": 109, "mint": "N", "overlap": null, "w": null}));
        o.on_rec(&serde_json::json!({"ev": "mc3_arm", "mode": "live", "cw": 7, "lo": 104, "hi": 109, "mint": "N", "overlap": null, "w": 5}));
        // a second MC3 window while its cw 1 is armed: max_windows (MC3's own)
        o.on_rec(&serde_json::json!({"ev": "mc3_arm", "mode": "log", "cw": 2, "lo": 105, "hi": 110, "mint": "M", "overlap": "mc1", "w": null}));
        o.on_rec(&serde_json::json!({"ev": "mc3_paper", "cw": 1, "mint": "N", "slot": 106, "fills": 0.5, "gross": 0.02}));
        // an MC3 live arm record does not take MC1's token over (nor MC1 MC3's)
        o.on_rec(&serde_json::json!({"ev": "presend_live_arm", "w": 5, "kind": "mc3", "mint": "M", "arm_slot": 105}));
        assert_eq!((o.dry[0].kind.as_str(), o.dry[0].cut), ("mc1", None));
        o.on_rec(&serde_json::json!({"ev": "mc3_window_end", "cw": 1, "lo": 104, "hi": 111, "mint": "N"}));
        o.on_rec(&serde_json::json!({"ev": "mc3_window_end", "cw": 2, "lo": 105, "hi": 110, "mint": "M"}));
        o.on_rec(&serde_json::json!({"ev": "mc1_window_end", "cw": 1, "lo": 103, "hi": 108, "mint": "M"}));
        assert_eq!(o.dry.iter().map(|d| (d.kind.as_str(), d.key.as_ref().unwrap().0, d.lo, d.hi, d.open, d.pre)).collect::<Vec<_>>(),
            vec![("mc1", 1, 103, 108, false, None), ("mc3", 1, 104, 111, false, None), ("mc3", 2, 105, 110, false, Some("overlap"))]);
        let d = o.dry[1].clone();
        assert_eq!((d.k, d.size, d.tiers.iter().map(|t| t.0).collect::<Vec<_>>()), (12, 250_000_000, vec![250_000_000]));
        assert!((d.tiers[0].1 - (1.0 - 0.9592f64 * 0.9592)).abs() < 1e-12, "the limit = MC3's tier");
        let set = o.poll(&tmodel(), true);
        let w3: Vec<&Settled> = set.iter().filter(|x| x.kind == "mc3").collect();
        assert_eq!(w3.len(), 2);
        assert_eq!((w3[0].rec["arm_paper"]["dumps"].as_u64(), w3[0].rec["cw"].as_u64(), w3[0].rec["src"].as_str()), (Some(1), Some(1), Some("dry_sender")));
        assert_eq!(w3[1].rec["caps"]["why"], "overlap");
        assert_eq!(set.iter().filter(|x| x.kind == "mc1").count(), 1);
        let (arms, parts, _) = o.status(&tmodel());
        let m = arms.iter().find(|x| x["kind"] == "mc3").unwrap();
        assert_eq!((m["name"].as_str(), m["windows"].as_u64(), m["arm_paper"]["dumps"].as_u64()), (Some("MC3"), Some(2), Some(1)));
        assert!(parts.iter().any(|x| x.starts_with("MC3 LOG")) && parts.iter().any(|x| x.starts_with("MC1 LOG")), "{parts:?}");
        // a T2 arm takes an MC3 window's token over (as MC1's)
        o.on_rec(&serde_json::json!({"ev": "mc3_arm", "mode": "log", "cw": 3, "lo": 120, "hi": 125, "mint": "N", "overlap": null}));
        o.on_rec(&serde_json::json!({"ev": "presend_live_arm", "w": 9, "trig": {"mint": "N", "slot": 122}, "spend": 850_000_000}));
        let d = o.dry.last().unwrap();
        assert_eq!((d.kind.as_str(), d.hi, d.cut), ("mc3", 121, Some("superseded")));
        // "mc3": "off" ends its armed windows
        o.on_rec(&serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip87": {"mc3": {"mc3": "off"}}}));
        assert!(o.mc3_cur.is_empty());
    }
    #[test]
    fn dip70a_mc1_superseded_by_a_t2_arm() {
        let mut o = Online::new(OnlineCfg { synth_clock: true, ..Default::default() });
        mint_every_slot(&mut o, "M", 100, 130);
        o.on_rec(&serde_json::json!({"ev": "mc1_arm", "mode": "log", "cw": 1, "lo": 103, "hi": 108, "mint": "M", "overlap": null}));
        // a T2 trigger on the token at slot 106 takes it over: MC1's tries stop before 106; the slot is free for the next MC1 window
        o.on_rec(&serde_json::json!({"ev": "presend_live_arm", "w": 4, "trig": {"mint": "M", "slot": 106}, "spend": 850_000_000}));
        o.on_rec(&serde_json::json!({"ev": "mc1_window_end", "cw": 1, "lo": 103, "hi": 112, "mint": "M"}));
        assert_eq!((o.dry[0].hi, o.dry[0].cut, o.dry[0].open), (105, Some("superseded"), false));
        o.on_rec(&serde_json::json!({"ev": "mc1_arm", "mode": "log", "cw": 2, "lo": 115, "hi": 120, "mint": "M", "overlap": null}));
        assert_eq!(o.dry[1].pre, None, "cw 1 no longer holds MC1's window slot");
        // a fill on a token holds it until its ATA closes: an MC1 window there is not armed (blocked_position)
        o.on_rec(&serde_json::json!({"ev": "mc1_window_end", "cw": 2, "lo": 115, "hi": 120, "mint": "M"}));
        o.on_rec(&serde_json::json!({"ev": "presend_live_fill", "w": 4, "mint": "M"}));
        o.on_rec(&serde_json::json!({"ev": "mc1_arm", "mode": "log", "cw": 3, "lo": 122, "hi": 127, "mint": "M", "overlap": null}));
        assert_eq!(o.dry[2].pre, Some("blocked_position"));
        // an armed window whose mc1_window_end never comes (MC1 turned off mid-window) stops holding the slot 64 slots after its end
        o.on_rec(&serde_json::json!({"ev": "presend_live_ata_close", "mint": "M", "ok": true}));
        o.on_rec(&serde_json::json!({"ev": "mc1_arm", "mode": "log", "cw": 4, "lo": 200, "hi": 205, "mint": "M", "overlap": null}));
        o.on_rec(&serde_json::json!({"ev": "mc1_arm", "mode": "log", "cw": 5, "lo": 230, "hi": 235, "mint": "N", "overlap": null}));
        o.on_rec(&serde_json::json!({"ev": "mc1_arm", "mode": "log", "cw": 6, "lo": 300, "hi": 305, "mint": "N", "overlap": null}));
        assert_eq!((o.dry[3].pre, o.dry[4].pre, o.dry[5].pre), (None, Some("max_windows"), None));
        o.on_rec(&serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip68": {"mc1": {"mc1": "off"}}}));
        o.on_rec(&serde_json::json!({"ev": "mc1_arm", "mode": "log", "cw": 7, "lo": 310, "hi": 315, "mint": "M", "overlap": null}));
        assert_eq!(o.dry[6].pre, None, "MC1 off: no window stays armed");
    }
    #[test]
    fn dip70a_pf1_log_window_ends_at_the_creator_sell() {
        let mut o = Online::new(OnlineCfg { synth_clock: true, ..Default::default() });
        o.on_rec(&serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip63": {"pf1": "log", "pf1_k": 5, "pf1_after_sell": 3, "pf1_size": 0.1, "pf1_exit": "hold 2"}}));
        assert_eq!((o.pf1k.k, o.pf1k.after_sell, o.pf1k.size, o.pf1k.exit, o.pf1k.window_slots), (5, 3, 100_000_000, 2, 60));
        mint_every_slot(&mut o, "P", 100, 200);
        // the creator sells at (112, 700)
        o.on_trades(112, 700, 0, &[tr("P", false, 1_000_000_000, 30_000_000_000_000, "CREATOR", 39_000_000_000, 820_000_000_000_000)]);
        o.finish_tape();
        // a would-arm in log (no gate) opens a window; a refused one (gate) and a live one do not
        o.on_rec(&serde_json::json!({"ev": "pf1_decision", "mode": "log", "would_arm": true, "gate": null, "arm": false, "slot": 100, "idx": 7, "mint": "P", "creator": "CREATOR", "payer": "PAYER"}));
        o.on_rec(&serde_json::json!({"ev": "pf1_decision", "mode": "log", "would_arm": true, "gate": "blocklisted_launcher", "slot": 100, "idx": 9, "mint": "P", "creator": "C2", "payer": "P2"}));
        o.on_rec(&serde_json::json!({"ev": "pf1_decision", "mode": "live", "would_arm": true, "gate": null, "arm": true, "slot": 101, "idx": 9, "mint": "P", "creator": "C3", "payer": "P3"}));
        assert_eq!(o.dry.len(), 1);
        assert_eq!((o.dry[0].lo, o.dry[0].hi, o.dry[0].k, o.dry[0].size), (101, 160, 5, 100_000_000));
        let set = o.poll(&tmodel(), true);
        let w = set.iter().find(|x| x.kind == "pf1").unwrap();
        assert_eq!(w.rec["window"], serde_json::json!([101, 115]), "the creator's first sell (112) + after_sell 3");
        assert_eq!(w.rec["pf1"]["first_sell"], serde_json::json!([112, 700]));
        assert_eq!(w.rec["exit"]["slots"], 2);
        assert_eq!(w.rec["tries"], 5 * 15);
    }
    #[test]
    fn dip70a_pf2_window_from_a_lean_only_profile() {
        // a PF1 live window on a lean_only profile (dip68 stage 1: pf1_window_end with land{} and sp) counts as PF2, trust "unverified"
        let mut o = Online::new(OnlineCfg { synth_clock: true, ..Default::default() });
        mint_every_slot(&mut o, "Q", 100, 140);
        o.on_rec(&serde_json::json!({"ev": "send_profiles", "ok": true, "profiles": {"pf1e20": {"shape": "lean", "lean_only": true, "k": 20}, "carpet36": {"shape": "v3", "k": 36}}}));
        for n in 0..4u64 {
            o.on_rec(&serde_json::json!({"ev": "presend_attempt", "kind": "pf1", "w": 7, "mint": "Q", "sig": format!("S{n}"), "slot": 105, "pos": [105, 100 + n * 200, 0], "lim": 1.0, "p": 0.00005,
                "spend": 50_000_000, "deadline": 106, "cu": 110000, "cu_price": 50000, "tip": 100000, "t": 0}));
        }
        o.on_rec(&serde_json::json!({"ev": "presend_live_disarm", "kind": "pf1", "w": 7, "mint": "Q", "slot": 108, "why": "expired"}));
        o.on_rec(&serde_json::json!({"ev": "pf1_window_end", "kind": "pf1", "w": 7, "mint": "Q", "why": "after_sell", "sp": "pf1e20",
            "land": {"armed": [101, 107], "first": {"slot": 106, "idx": 40, "tx_behind": 12, "slots_after": 0, "filled": false}}}));
        // a base / non-lean window stays PF1
        o.on_rec(&serde_json::json!({"ev": "presend_attempt", "kind": "pf1", "w": 8, "mint": "Q", "sig": "T0", "slot": 110, "pos": [110, 100, 0], "lim": 1.0, "p": 0.00005, "spend": 50_000_000, "deadline": 111, "t": 0}));
        o.on_rec(&serde_json::json!({"ev": "presend_live_disarm", "kind": "pf1", "w": 8, "mint": "Q", "slot": 112, "why": "expired"}));
        o.on_rec(&serde_json::json!({"ev": "pf1_window_end", "kind": "pf1", "w": 8, "mint": "Q", "why": "after_sell", "sp": "carpet36", "land": {"first": null}}));
        let set = o.poll(&tmodel(), true);
        let ws: Vec<(String, String)> = set.iter().filter(|x| x.rec["ev"] == "paper_window").map(|x| (x.kind.clone(), x.rec["arm"].as_str().unwrap().to_string())).collect();
        assert!(ws.contains(&("pf2".into(), "pf2".into())) && ws.contains(&("pf1".into(), "pf1".into())), "{ws:?}");
        let pr = set.iter().find(|x| x.rec["ev"] == "paper_pair" && x.rec["arm"] == "pf2").unwrap();
        assert_eq!(pr.rec["live"]["land_first"]["tx_behind"], 12);
        let (arms, _, _) = o.status(&tmodel());
        let p2 = arms.iter().find(|x| x["kind"] == "pf2").unwrap();
        assert_eq!((p2["name"].as_str(), p2["trust"].as_str(), p2["mode"].as_str()), (Some("PF2"), Some("unverified"), Some("live")));
    }
    #[test]
    fn dip70a_per_try_spend_is_the_filling_tries() {
        // one window, one try, one crossing: the try's own spend (MC1's tier) prices the fill; None = the window's spend (every other arm)
        let mut d = MintTape::default();
        let (mut vs, mut vt) = (40_000_000_000u64, 800_000_000_000_000u64);
        for i in 0..40i64 {
            let sell = i == 10;
            if sell { vs -= 3_000_000_000; vt += 70_000_000_000_000; } else { vs += 20_000_000; vt -= 400_000_000_000; }
            d.push(100 + (i / 20) as u64, (i % 20) * 10, 0, !sell, 1, 1, vs, vt, false, 1, 0, 0);
        }
        d.finish();
        let cross = paper::CrossIn { s: 100, i: 100, first_send_slot: Some(100), inflight: 1, lims_pre: vec![paper::LimIn { lim: 1.0, dl: Some(101), age: 0.0, ix: 0 }], lims_post: vec![] };
        let base = paper::WinIn { group: "mc1".into(), spend: 500_000_000, tries: vec![paper::TryIn { s: 100, i: 5, fee: 10_000 }], cs: vec![cross], ..Default::default() };
        let m = tmodel();
        let p0 = paper::paper_window(Some(&d), &base, &m, None);
        assert!(p0.f > 0.0, "the pattern fills");
        let p1 = paper::paper_window(Some(&d), &paper::WinIn { spends: Some(vec![1_000_000_000]), ..base.clone() }, &m, None);
        let p2 = paper::paper_window(Some(&d), &paper::WinIn { spend: 1_000_000_000, ..base.clone() }, &m, None);
        assert_eq!((p1.f, p1.e_net, p1.e_gross), (p2.f, p2.e_net, p2.e_gross));
        assert_ne!(p0.e_gross, p1.e_gross);
    }
    #[test]
    fn dip70a_gdp_on_the_pool() {
        // a fleet-bag curve completes at slot 103 (gd_grad); its pool trades from 104 (rows on the virtual curve Q + V over B); his first pool
        // sell at (106, 200) is the trigger: GD-P's window = the pool's first trade's slot .. his sell + gd_late_slots, the limit = the pool
        // open x 0.97, gd_size from the keys, the sell 100 slots on, GD-R counted unsupported
        let mut o = Online::new(OnlineCfg { synth_clock: true, ..Default::default() });
        o.on_rec(&serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip67": {"gd": "log", "gd_size": 0.2}}));
        assert_eq!(o.arm("gdp").size, 200_000_000);
        let (mut vs, mut vt) = (100_000_000_000u64, 300_000_000_000_000u64);
        for s in 100..104u64 { vs += 1_000_000_000; vt -= 5_000_000_000_000; o.on_trades(s, 50, 0, &[tr("G", true, 1_000_000_000, 5_000_000_000_000, "X", vs, vt)]); }
        let (mut q, mut b) = (102_500_000_000u64, 206_900_000_000_000u64);
        let open = q as f64 / b as f64;
        for s in 104..240u64 {
            for i in [100u64, 200, 300] {
                if (s, i) == (106, 200) { let tok = 12_000_000_000_000; let so = (q as u128 * tok as u128 / (b as u128 + tok as u128)) as u64; q -= so; b += tok;
                    o.on_trades(s, i, 0, &[tr("G", false, so, tok, "ssssswdk4RR8HqkE3uwUWzDbd6mXFTTPjcXBKNzQ57E", q, b)]); continue; }
                let sol = 20_000_000; let t = (b as u128 * sol as u128 / (q as u128 + sol as u128)) as u64; q += sol; b -= t;
                o.on_trades(s, i, 0, &[tr("G", true, sol, t, "Y", q, b)]);
            }
        }
        o.on_rec(&serde_json::json!({"ev": "gd_grad", "mint": "G", "slot": 103, "mayhem": false, "pool": "PL"}));
        o.on_rec(&serde_json::json!({"ev": "gd_grad", "mint": "G", "slot": 104, "mayhem": false, "pool": "PL"}));
        o.on_rec(&serde_json::json!({"ev": "gd_trigger", "mint": "G", "slot": 106, "idx": 200, "pass": true, "mode": "log", "id": 1}));
        o.on_rec(&serde_json::json!({"ev": "gd_paper", "mint": "G", "id": 1, "rows": [{"row": "pre", "fill": true, "pnl": {"x100": 0.004}}, {"row": "s30", "fill": true, "pnl": {"x100": 0.003}}]}));
        assert_eq!(o.dry.len(), 1, "one GD-P window per pool");
        let set = o.poll(&tmodel(), true);
        let w = set.iter().find(|x| x.kind == "gdp").unwrap();
        assert_eq!(w.rec["window"], serde_json::json!([104, 107]));
        let lim = w.rec["limit"].as_f64().unwrap();
        assert!((lim / (0.97 * open) - 1.0).abs() < 1e-3, "limit {lim} vs open {open}");
        assert_eq!((w.rec["tries"].as_u64(), w.rec["exit"]["slots"].as_u64(), w.rec["cut"].as_str()), (Some(12 * 4), Some(100), Some("his_sell")));
        assert_eq!(w.rec["arm_paper"]["pre_fills"], 1.0);
        assert!(w.rec["crossings"].as_array().is_some_and(|c| c.first().is_some_and(|c| c[0] == 106)), "the first pool trade under the limit = his sell: {:?}", w.rec["crossings"]);
        let (arms, _, _) = o.status(&tmodel());
        let gp = arms.iter().find(|x| x["kind"] == "gdp").unwrap();
        let gr = arms.iter().find(|x| x["kind"] == "gd").unwrap();
        assert_eq!((gp["name"].as_str(), gp["trust"].as_str()), (Some("GD-P"), Some("borrowed")));
        assert_eq!((gr["name"].as_str(), gr["trust"].as_str(), gr["windows"].as_u64()), (Some("GD-R"), Some("unsupported"), Some(1)));
    }
    #[test]
    fn dip71_lc_reader_leader_floors() {
        // LEADCOPY (log): its would-window on T2's path; every dry try carries the leader-floor assert: it can fill only behind a leader's buy
        let mut o = Online::new(OnlineCfg { synth_clock: true, ..Default::default() });
        mint_every_slot(&mut o, "L", 100, 160);
        mint_every_slot(&mut o, "N", 100, 160);
        // the leader buys "L" at (110, 950): 3 SOL
        o.on_trades(110, 950, 0, &[tr("L", true, 3_000_000_000, 40_000_000_000_000, "LEAD", 50_000_000_000, 700_000_000_000_000)]);
        o.finish_tape();
        let arm = |m: &str, sid: u64, w: serde_json::Value| serde_json::json!({"ev": "presend_lc_would_arm", "mode": "log", "sid": sid, "mint": m, "lo": 103, "hi": 122, "k": 12,
            "size": 100_000_000, "drop": -0.9, "leader_wallets": ["LEAD", "LEAD2"], "floor_raw": 1_000_000, "after": 2, "exit": 25, "w": w});
        o.on_rec(&arm("L", 1, serde_json::Value::Null));
        o.on_rec(&arm("N", 2, serde_json::Value::Null));
        o.on_rec(&arm("N", 3, serde_json::json!(77)));
        assert_eq!(o.dry.len(), 2, "a live window runs on its own tries");
        assert_eq!((o.dry[0].k, o.dry[0].size, o.dry[0].open, o.dry[0].lc_after), (12, 100_000_000, true, Some(2)));
        assert!(matches!(o.dry[0].lim, Lim::Drop(x) if (x + 0.9).abs() < 1e-12));
        // the window ends: L at the leader's buy (+ lc_after 2 = its live tries' last slot), N expired at its last slot
        o.on_rec(&serde_json::json!({"ev": "presend_lc_window_end", "mint": "L", "sid": 1, "hi": 122, "end": {"why": "leader_bought", "slot": 110}, "leader": {"wallet": "LEAD", "slot": 110}}));
        o.on_rec(&serde_json::json!({"ev": "presend_lc_window_end", "mint": "N", "sid": 2, "hi": 122, "end": {"why": "expired", "slot": 122}, "leader": null}));
        assert_eq!((o.dry[0].hi, o.dry[0].open, o.dry[1].hi), (112, false, 122));
        let set = o.poll(&tmodel(), true);
        let wl = set.iter().find(|x| x.kind == "lc" && x.mint == "L").unwrap();
        let wn = set.iter().find(|x| x.kind == "lc" && x.mint == "N").unwrap();
        assert_eq!((wl.rec["guard"].as_str(), wl.rec["window"].clone(), wl.rec["exit"]["slots"].as_u64()), (Some("lc_leader_floors"), serde_json::json!([103, 112]), Some(25)));
        assert!(wl.rec["asserts"].as_array().unwrap().iter().any(|x| x == "lc_leader_floors"));
        let (fl, fn_) = (wl.out.as_ref().unwrap().f, wn.out.as_ref().unwrap().f);
        assert!(fl > 0.0 && fn_ == 0.0, "behind the leader's buy only: L f {fl}, N f {fn_}");
        let (arms, parts, _) = o.status(&tmodel());
        let a = arms.iter().find(|x| x["kind"] == "lc").unwrap();
        assert_eq!((a["name"].as_str(), a["mode"].as_str(), a["trust"].as_str(), a["windows"].as_u64()), (Some("LEADCOPY"), Some("log"), Some("borrowed"), Some(2)));
        assert!(parts.iter().any(|p| p.starts_with("LEADCOPY LOG paper")), "{parts:?}");
    }
    #[test]
    fn caps_stop_a_log_arm() {
        // MH1's cap: 100 fills. A would-window after the arm's expected fills reached the cap gets weight 0
        let mut o = Online::new(OnlineCfg { synth_clock: true, ..Default::default() });
        o.stat("mh1").cap_fills = 100.0;
        let m = Model::from_bytes(br#"{"version": "t", "scheme": ["rb", "flb"], "offset_mode": "ratio", "cells": {"*|*|*": [[[3, true, 0.0, 1.0, 1.0]]]},
            "sell": {"*": [[1, 20]]}, "land_rate": {"*": 0.97}, "sell_cost": {"*": 1265000}}"#).unwrap();
        o.on_trades(10, 5, 0, &[tr("M", true, 1, 1, "X", 30_000_000_000, 1_000_000_000_000)]);
        let d = DryWin { id: 1, kind: "mh1".into(), mint: "M".into(), lo: 11, hi: 11, k: 3, lim: Lim::Drop(0.3), dl: 0, size: 57_000_000, fee: 5_110, tip: 0, guard: DryGuard::None, src: "t", open: false, key: None, tiers: Vec::new(), pre: None, pf1: None, cut: None, lc_after: None, shadow: None };
        let a = o.arm("mh1");
        let s = o.settle_dry(&d, &a, &m);
        assert_eq!(s.weight, 0.0);
        assert_eq!(s.rec["caps"]["why"], "max_fills");
    }

    /// dip93: the kill mark: fills weighted by their probability, one verdict on the first n fills, earlier runs' sums
    #[test]
    fn dip93_kill_mark() {
        let mut k = Kill { n: 3.0, mark: 0.010, ..Kill::default() };
        assert!(k.verdict() == "wait" && k.json()["caut"].is_null() && k.txt().contains("no paper fill yet"));
        let v = |p: f64, c: f64| Some((p * 1e6, c * 1e6, c * c * 1e12));
        k.add(1.0, v(40.0, 30.0), 3); k.add(0.5, v(20.0, 10.0), 2); k.add(0.0, None, 1);
        let j = k.json();
        assert_eq!((j["fills"].as_f64(), j["slots"].as_f64(), j["verdict"].as_str()), (Some(1.5), Some(6.0), Some("wait")));
        assert!((j["caut"].as_f64().unwrap() - 0.023333).abs() < 1e-6 && (j["plain"].as_f64().unwrap() - 0.033333).abs() < 1e-6 && j["per_1000"] == 250.0, "{j}");
        assert!((j["sd"].as_f64().unwrap() - 0.009428).abs() < 1e-6, "{j}");
        // the third fill decides; what comes later moves the averages, not the verdict
        k.add(1.5, v(0.0, -4.0), 1);
        let j = k.json();
        assert!(j["verdict"] == "dead" && (j["at"]["caut"].as_f64().unwrap() - 0.009667).abs() < 1e-6 && k.txt().contains("DEAD at 3 fills"), "{j} {}", k.txt());
        k.add(3.0, v(90.0, 80.0), 1);
        assert!(k.verdict() == "dead" && k.json()["caut"].as_f64().unwrap() > 0.04);
        // the next run goes on from "carry"
        let c: Vec<f64> = k.json()["carry"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        let mut n = Kill { n: 10.0, mark: 0.010, prev: std::array::from_fn(|i| c[i]), ..Kill::default() };
        n.add(1.0, v(10.0, 5.0), 1);
        assert!(n.verdict() == "wait" && n.json()["fills"] == 7.0 && n.json()["slots"] == 9.0);
        n.add(4.0, v(50.0, 40.0), 1);
        assert_eq!(n.verdict(), "passed");
    }
    /// dip93: BOTH's would-window through the paper: a sell in it, buys behind: the row says the plain and the cautious value of a fill, RECON's on
    /// the very same window is unchanged and says neither; the status row carries the kill mark
    #[test]
    fn dip93_both_window_says_its_cautious_value() {
        let mut o = Online::new(OnlineCfg { synth_clock: true, ..Default::default() });
        let (mut vs, mut vt) = (40_000_000_000u64, 804_750_143_250_000u64);
        let put = |o: &mut Online, s: u64, i: u64, buy: bool, x: u64, vs: &mut u64, vt: &mut u64| {
            let (a, b) = (*vs as u128, *vt as u128);
            let (sol, tok) = if buy { let t = b - (a * b) / (a + x as u128); (x, t as u64) } else { ((a * x as u128 / (b + x as u128)) as u64, x) };
            if buy { *vs += sol; *vt -= tok; } else { *vs -= sol; *vt += tok; }
            o.on_trades(s, i, 0, &[tr("M", buy, sol, tok, "X", *vs, *vt)]);
        };
        for s in 100..105 { put(&mut o, s, 100, true, 1_000_000, &mut vs, &mut vt); }
        let q = vt / 10;
        put(&mut o, 105, 300, false, q, &mut vs, &mut vt); // 17 % down
        for i in 0..5 { put(&mut o, 105, 320 + 10 * i, true, 400_000_000, &mut vs, &mut vt); }
        for s in 106..135 { put(&mut o, s, 100, true, 1_000_000, &mut vs, &mut vt); }
        let both = serde_json::json!({"ev": "sr1_both_window_end", "mint": "M", "cw": 1, "w": null, "lo": 103, "hi": 106, "k": 60, "size": 490_000_000u64, "drop": 0.12, "kill": {"n": 0.5, "mark": 0.010, "prev": [0.0, 0.0, 0.0, 0.0, 0.0]}});
        let mut rec = both.clone(); rec["ev"] = "rec1_window_end".into();
        o.on_rec(&rec); o.on_rec(&both);
        let m = tmodel();
        let set = o.poll(&m, true);
        let get = |a: &str| set.iter().find(|x| x.rec["arm"] == a).unwrap_or_else(|| panic!("{a}: {:?}", set.iter().map(|x| x.rec.clone()).collect::<Vec<_>>())).rec.clone();
        let (b, r) = (get("both"), get("rec1"));
        assert_eq!((b["f"].as_f64(), b["e_net"].as_f64(), b["cond_net"].as_f64()), (r["f"].as_f64(), r["e_net"].as_f64(), r["cond_net"].as_f64()), "the paper itself is the same");
        assert!(r.get("per_fill").is_none() && b["f"] == 1.0, "{b}");
        let (pl, ca) = (b["per_fill"]["plain"].as_f64().unwrap(), b["per_fill"]["caut"].as_f64().unwrap());
        assert!(pl > ca && pl - b["cond_net"].as_f64().unwrap() >= 0.0, "2 SOL of buys behind us, 0.48 of them ours in the cautious one; without the failed tries' bill: {b}");
        let (arms, parts, _) = o.status(&m);
        let row = |a: &str| arms.iter().find(|x| x["kind"] == a).unwrap().clone();
        let k = row("both")["kill"].clone();
        assert!((k["caut"].as_f64().unwrap() - ca / 1e9).abs() < 1e-6 && k["slots"] == 4.0 && k["verdict"] == if ca / 1e9 <= 0.010 { "dead" } else { "passed" } && row("rec1").get("kill").is_none(), "{k}");
        assert!(parts.iter().any(|p| p.contains("BOTH") && p.contains("kill mark")), "{parts:?}");
        let n = o.kill_news();
        assert!(n.len() == 1 && n[0].0 == "both" && n[0].1 == "BOTH" && o.kill_news().is_empty(), "said once");
    }
}
