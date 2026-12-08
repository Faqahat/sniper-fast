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
}
impl Default for OnlineCfg {
    fn default() -> OnlineCfg { OnlineCfg { ours: Vec::new(), include_dry_tries: true, keep_slots: 3_000, settle_slots: 6, pair_wait_slots: 150, synth_clock: false, guard_asserts: true, lane_keep_ns: 600_000_000_000, dry_empty: false } }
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
}
#[derive(Clone, Debug, Default)]
pub enum DryGuard {
    #[default]
    None,
    /// PD7 / SPLIT / DX1 / HM1: the holder's balance at the arm, the ceiling (odd try: amount <= ceiling; even: account closed)
    Holder { holder: String, bal: u64, ceiling: u64, from_slot: u64, from_idx: Option<i64> },
    /// WF1: the watched wallet must hold T (counted from the armed slot's start), the curve >= B
    Wf1 { wallet: String, t: u64, b: u64, from_slot: u64 },
}

/// a settled window's paper (the caller writes the records)
#[derive(Clone, Debug)]
pub struct Settled { pub kind: String, pub mode: &'static str, pub w: Option<u64>, pub mint: String, pub out: Option<PaperOut>, pub rec: serde_json::Value, pub weight: f64 }

/// a live window waiting for its outcome
struct Pend { key: (String, u64), p: PaperOut, at_slot: u64, has_c: bool }

/// per arm: the run's numbers (the common status shape)
#[derive(Clone, Debug, Default)]
pub struct ArmStat {
    pub kind: String, pub mode: &'static str, pub windows: u64, pub log_windows: u64, pub live_windows: u64, pub would_fills: f64, pub fills: u64, pub paper_fills: f64,
    pub paper: f64, pub var: f64, pub live: f64, pub live_paper: f64, pub live_var: f64, pub paired: u64, pub capped: u64, pub unsupported: u64, pub no_tries: u64,
    /// the bar's windows (paired live windows) and the rolling drift span (windows with a crossing)
    pub bar: Vec<pw::BarWin>, pub roll: VecDeque<pw::BarWin>, pub drift: bool, pub drift_n: u64,
    /// log caps (expected value): fills, bill, net so far; open positions (until slot, probability) and open windows
    pub cap_fills: f64, pub cap_bill: f64, pub cap_net: f64, pub cap_pos: Vec<(u64, f64)>, pub cap_wins: Vec<u64>,
}

#[derive(Default)]
struct OWin { win: Win, opened: u64, last_dl: u64, en_slot: Option<u64>, dis_slot: Option<u64>, dry: bool, settled: bool, lo: Option<u64> }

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
}

fn u(v: &serde_json::Value, k: &str) -> Option<u64> { v.get(k).and_then(|x| x.as_u64().or_else(|| x.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))) }
fn f(v: &serde_json::Value, k: &str) -> Option<f64> { v.get(k).and_then(|x| x.as_f64()) }
fn s(v: &serde_json::Value, k: &str) -> Option<String> { v.get(k).and_then(|x| x.as_str()).map(String::from) }

impl Online {
    pub fn new(cfg: OnlineCfg) -> Online {
        let mut o = Online { cfg, keys: Vec::new(), kix: HashMap::new(), ours: HashSet::new(), by: HashMap::new(), slot: 0, slot_t: BTreeMap::new(), wins: HashMap::new(),
            sig: HashMap::new(), lanes: HashMap::new(), dry: Vec::new(), dry_id: 0, pd7_open: HashMap::new(), pend: Vec::new(), rent_wait: HashMap::new(),
            stats: BTreeMap::new(), n_recs: 0, n_trades: 0, settled: 0, pruned_at: 0, arms: pa::table().into_iter().map(|a| (a.kind.to_string(), a)).collect() };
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
            self.by.entry(e.mint.clone()).or_default().push(slot, idx as i64, j as i64, e.buy, e.sol, e.tok, e.vs, e.vt, ours, ui, t_rx, 0);
        }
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
                fee: DRY_FEE, tip: DRY_TIP, guard, src, open, key };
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
            // SCH: its would-window on T2's path: [a, e], sch_k tries per slot, (1 - drop) x the latest curve, deadline + 1
            "presend_sch_would_arm" => {
                let sc = v.get("sch").unwrap_or(v);
                let (Some(a), Some(e)) = (u(sc, "a").or_else(|| u(v, "a")), u(sc, "e").or_else(|| u(v, "e"))) else { return };
                let drop = f(v, "drop").unwrap_or(0.12);
                push(self, "sch", a, e, Lim::Drop(drop), DryGuard::None, "presend_sch_would_arm", u(v, "k"), u(v, "size"), false, None);
            }
            // an arm with a known kind but no would-window record in this build (LR1, GD): counted as unsupported
            "lr1_decision" => { self.stat("lr1").unsupported += 1; self.stat("lr1").mode = "log"; }
            "gd_arm" | "gd_trigger" => { self.stat("gd").unsupported += 1; self.stat("gd").mode = "log"; }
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
    fn live_guard(&self, w: &Win, d: &MintTape) -> Option<Vec<TryGuard>> {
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
            let a = self.arm(&k.0);
            let ow = self.wins.get(&k).unwrap();
            let mint = ow.win.mint.clone().unwrap();
            let mode: &'static str = if ow.dry || ow.win.tries.iter().all(|t| t.sig.starts_with("dry:")) { "dry" } else { "live" };
            let (p, has_c, rec) = if let Support::Unsupported(why) = a.support {
                (None, false, serde_json::json!({"paper": "unsupported", "why": why}))
            } else {
                match self.by.get(&mint) {
                    None => (None, false, serde_json::json!({"paper": "no_market", "why": "no trade of the mint on the feed"})),
                    Some(d) => {
                        let cxs = pw::crossings(&ow.win, d, 3);
                        let dead = |x: &Att| self.dead(x.path.as_deref().unwrap_or(""), x.t.unwrap_or(0));
                        let wi = pw::win_input(&ow.win, &cxs, model.dead_lanes, &dead, &self.side(&a));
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
            rec["ev"] = "paper_window".into(); rec["arm"] = k.0.clone().into(); rec["name"] = a.name.into(); rec["mode"] = mode.into(); rec["w"] = k.1.into(); rec["mint"] = mint.clone().into();
            rec["model"] = model.version.clone().into(); rec["sha"] = model.sha12.clone().into();
            {
                let st = self.stat(&k.0);
                st.windows += 1; st.live_windows += 1;
                if st.mode != "live" { st.mode = mode; }
                if let Some(p) = &p { st.paper_fills += p.f; st.live_paper += p.e_net; st.live_var += p.var; }
            }
            if let Some(ow) = self.wins.get_mut(&k) { ow.settled = true; }
            self.settled += 1;
            if let Some(p) = p.clone() { self.pend.push(Pend { key: k.clone(), p, at_slot: now, has_c }); }
            else if let Some(ow) = self.wins.remove(&k) { for t in &ow.win.tries { self.sig.remove(&t.sig); } }
            out.push(Settled { kind: k.0.clone(), mode, w: Some(k.1), mint, out: p, rec, weight: 1.0 });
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
                size: u(arm, "spend").filter(|x| *x > 0).unwrap_or(a.size), fee: DRY_FEE, tip: DRY_TIP, guard: DryGuard::None, src: "dry_run_arm", open: false, key: None };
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
            let a = self.arm(&pd.key.0);
            let rec = serde_json::json!({"ev": "paper_pair", "arm": pd.key.0, "name": a.name, "w": pd.key.1, "mint": w.mint, "live": {"filled": w.fill.is_some(), "net": net, "tx_behind": w.tx_behind(),
                "final": final_}, "paper": {"f": pd.p.f, "cond_net": pd.p.cond_net, "e_net": pd.p.e_net, "sigma": pd.p.var.sqrt()}});
            let bw = pw::BarWin { live_filled: w.fill.is_some(), live_net: net as f64, f: pd.p.f, e_net: pd.p.e_net, cond_net: pd.p.cond_net, var: pd.p.var, has_c: pd.has_c, sgn_impl: pd.p.sgn_impl };
            let mode: &'static str = if ow.dry { "dry" } else { "live" };
            let sigs: Vec<String> = w.tries.iter().map(|t| t.sig.clone()).collect();
            let (kind, mint, wid) = (pd.key.0.clone(), w.mint.clone().unwrap_or_default(), pd.key.1);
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
        let cxs = pw::crossings(&w, tape, 3);
        let wi = pw::win_input(&w, &cxs, false, &|_| false, &self.side(a));
        let g = match &d.guard {
            DryGuard::None => None,
            // the holder's balance at the arm (its record's) moves with its trades AFTER the arm's trade (its index; none: from the next slot)
            DryGuard::Holder { holder, bal, ceiling, from_slot, from_idx } => self.kix.get(holder).map(|u| (Some((*u, *bal, *ceiling)), None,
                match from_idx { Some(i) => paper::pos(*from_slot, *i, 9), None => paper::pos(*from_slot + 1, 0, 0) }, 0, 0)),
            DryGuard::Wf1 { wallet, t, b, from_slot } => Some((None, self.kix.get(wallet).copied(), paper::pos(*from_slot, 0, 0), *t, *b)),
        };
        let valid = |ix: usize, s: u64, i: i64| -> bool {
            let Some((h, wl, from, t, b)) = g else { return true };
            let gd = TryGuard { holder: h.map(|(u, bal, c)| (u, bal, c, ix % 2 == 1)), holder_from: from, watched: wl.into_iter().collect(), wf1_t: t, wf1_b: b,
                wf1_from: from, ..Default::default() };
            let sp = w.tries[ix].pos.map_or(0, |p| paper::pos(p.0, p.1, 9));
            // a WF1 guard without the watched wallet on the feed: no wallet can hold T -> every try fails at g1
            if matches!(d.guard, DryGuard::Wf1 { .. }) && wl.is_none() { return false; }
            gd.valid(tape, sp, paper::pos(s, i, 0))
        };
        let mut p = paper::paper_window(Some(tape), &wi, model, if g.is_some() || matches!(d.guard, DryGuard::Wf1 { .. }) { Some(&valid) } else { None });
        // the arm's live caps / one-position rule (expected value)
        let caps = a.caps;
        let exit_slots = a.exit.sell_shift().max(0) as u64 + 1;
        let st = self.stats.entry(d.kind.clone()).or_insert_with(|| ArmStat { kind: d.kind.clone(), mode: "log", ..Default::default() });
        st.cap_pos.retain(|x| x.0 >= d.lo);
        st.cap_wins.retain(|x| *x >= d.lo);
        let mut weight = 1.0f64;
        let mut why: Option<&'static str> = None;
        if caps.max_fills > 0 && st.cap_fills >= caps.max_fills as f64 { weight = 0.0; why = Some("max_fills"); }
        else if caps.fee_budget > 0 && st.cap_bill >= caps.fee_budget as f64 { weight = 0.0; why = Some("fee_budget"); }
        else if caps.loss_cap > 0 && -st.cap_net >= caps.loss_cap as f64 { weight = 0.0; why = Some("loss_cap"); }
        else if caps.max_windows > 0 && st.cap_wins.len() as u64 >= caps.max_windows { weight = 0.0; why = Some("max_windows"); }
        else if caps.max_positions > 0 {
            let busy: f64 = st.cap_pos.iter().map(|x| x.1).sum();
            if busy >= caps.max_positions as f64 { weight = 0.0; why = Some("max_positions"); }
            else if caps.max_positions == 1 { let free: f64 = st.cap_pos.iter().map(|x| 1.0 - x.1).product(); if free < 1.0 { weight = free; why = Some("max_positions"); } }
        }
        st.cap_wins.push(d.hi);
        if weight < 1.0 {
            p.f *= weight; p.e_net *= weight; p.var *= weight * weight; p.bill *= weight; p.e_gross *= weight;
            st.capped += 1;
        }
        st.cap_fills += p.f; st.cap_bill += p.bill; st.cap_net += p.e_net;
        if p.f > 0.0 { st.cap_pos.push((d.hi + exit_slots, p.f.min(1.0))); }
        st.windows += 1; st.log_windows += 1; st.would_fills += p.f; st.paper += p.e_net; st.var += p.var;
        if st.mode != "live" { st.mode = "log"; }
        let mut r = window_json(a, model, &p, &cxs.iter().map(|c| (c.s, c.i)).collect::<Vec<_>>(), wi.tries.len(), 0, "dry_sender", weight, why);
        for (k, v) in rec.as_object().unwrap() { r[k] = v.clone(); }
        r["guard"] = match &d.guard { DryGuard::None => serde_json::Value::Null, DryGuard::Holder { .. } => "holder_check".into(), DryGuard::Wf1 { .. } => "wf1_g1_g6".into() };
        Settled { kind: d.kind.clone(), mode: "log", w: None, mint: d.mint.clone(), out: Some(p), rec: r, weight }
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
            let landing = if own { "own".to_string() } else { "borrowed:*".to_string() };
            // the arm's paper: its windows settled on their own tries + its would-windows on the dry sender
            let (paper_sol, sigma) = ((st.live_paper + st.paper) / 1e9, (st.live_var + st.var).sqrt() / 1e9);
            arms.push(serde_json::json!({"name": a.name, "kind": k, "mode": st.mode, "windows": st.windows, "would_fills": st.would_fills, "fills": st.fills, "paper_fills": st.paper_fills,
                "paper_sol": paper_sol, "sigma_sol": sigma, "live_sol": if live { serde_json::json!(st.live / 1e9) } else { serde_json::Value::Null }, "paired": st.paired,
                "blocked": serde_json::Value::Null, "saved_sol": serde_json::Value::Null, "capped": st.capped, "trust": trust, "landing": landing,
                "bar": b.as_ref().map(bar_json), "drift": st.drift, "exit": a.exit.json()}));
            parts.push(if live {
                format!("{} {} live {:+.3} paper {:+.3} ±{:.3}{} fills {}/{:.1} [{}]", a.name, st.mode.to_uppercase(), st.live / 1e9, paper_sol, sigma,
                    b.as_ref().map(|x| format!(" z {:+.1}", x.z)).unwrap_or_default(), st.fills, st.paper_fills, trust)
            } else {
                format!("{} {} paper {:+.3} ±{:.3} would-fills {:.1} of {} windows{} [{}]", a.name, st.mode.to_uppercase(), paper_sol, sigma, st.would_fills + st.paper_fills, st.windows,
                    if st.capped > 0 { format!(" ({} capped)", st.capped) } else { String::new() }, trust)
            });
        }
        (arms, parts, drift_ch)
    }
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
            let lim = match w.lim {
                Lim::Drop(x) => (1.0 - x) * price,
                Lim::Price(p) => p,
                Lim::RatioSign(r) => r * price,
                Lim::RatioBase(r) => r * base.unwrap_or(price),
                Lim::Vsol(v) => { let (vs, vt) = (d.vs[k] as f64, d.vt[k] as f64); (v as f64) * (v as f64) / (vs * vt) }
            };
            n += 1;
            out.push(Att { t: Some(t), sig: format!("dry:{}:{n}", w.id), slot: Some(s), lim: Some(lim), p: Some(price), spend: Some(w.size), cu: Some(1_000_000),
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
            guard: DryGuard::None, src: "t", open: false, key: None };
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
    #[test]
    fn caps_stop_a_log_arm() {
        // MH1's cap: 100 fills. A would-window after the arm's expected fills reached the cap gets weight 0
        let mut o = Online::new(OnlineCfg { synth_clock: true, ..Default::default() });
        o.stat("mh1").cap_fills = 100.0;
        let m = Model::from_bytes(br#"{"version": "t", "scheme": ["rb", "flb"], "offset_mode": "ratio", "cells": {"*|*|*": [[[3, true, 0.0, 1.0, 1.0]]]},
            "sell": {"*": [[1, 20]]}, "land_rate": {"*": 0.97}, "sell_cost": {"*": 1265000}}"#).unwrap();
        o.on_trades(10, 5, 0, &[tr("M", true, 1, 1, "X", 30_000_000_000, 1_000_000_000_000)]);
        let d = DryWin { id: 1, kind: "mh1".into(), mint: "M".into(), lo: 11, hi: 11, k: 3, lim: Lim::Drop(0.3), dl: 0, size: 57_000_000, fee: 5_110, tip: 0, guard: DryGuard::None, src: "t", open: false, key: None };
        let a = o.arm("mh1");
        let s = o.settle_dry(&d, &a, &m);
        assert_eq!(s.weight, 0.0);
        assert_eq!(s.rec["caps"]["why"], "max_fills");
    }
}
