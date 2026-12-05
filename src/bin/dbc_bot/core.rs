//! The bot's one state machine: every feed message goes through `Core::handle` on one thread (live: the core thread; replay:
//! the caller). It writes the receive-time tape, the slot timeline and the event journal, detects creations, decides, builds the
//! plans, hands the order to the lane (dbc1 v0: the log) and follows each new pool for `track_slots`.
use crate::cfg::{self, Cfg, Filter};
use crate::ix::{self, b58, Event, Item};
use crate::journal::{day_tag, free_bytes, hms, DayFile};
use crate::math::{self, SwapIn};
use crate::plan::{self, Lane, Order, Plan, Planner, PoolView};
use arbx::tx::{Pk, Tx};
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedKind { Entries, Deshred, YTx }
impl FeedKind {
    pub fn executed(self) -> bool { self == FeedKind::YTx }
    pub fn as_str(self) -> &'static str { match self { FeedKind::Entries => "jito-entries", FeedKind::Deshred => "yellowstone-deshred", FeedKind::YTx => "yellowstone-tx" } }
}

/// Counters a feed task keeps (read by the status line)
#[derive(Default)]
pub struct FeedStats {
    pub msgs: AtomicU64,
    pub last_t: AtomicU64,
    pub reconnects: AtomicU64,
    pub errors: AtomicU64,
    pub drops: AtomicU64,
    pub connected: AtomicBool,
}

pub struct FeedInfo { pub name: String, pub kind: FeedKind, pub stats: Arc<FeedStats> }

/// What an executed feed adds to a transaction
#[derive(Debug, Clone, Default)]
pub struct Exec {
    pub index: u64,
    pub ok: bool,
    pub fee: u64,
    pub err: Option<String>,
    pub cu: Option<u64>,
    /// inner instructions: (index of the outer instruction, program index, account indexes, data, stack height)
    pub inner: Vec<(u32, u8, Vec<u8>, Vec<u8>, u32)>,
}

pub struct TxMsg { pub feed: u16, pub slot: u64, pub t_rx: u64, pub tx: Tx, pub exec: Option<Exec> }

pub struct CfgAnswer { pub key: Pk, pub why: &'static str, pub t_req: u64, pub t_done: u64, pub attempts: u32, pub data: Option<Vec<u8>>, pub err: Option<String> }

pub struct LeaderSched { pub epoch: u64, pub first_slot: u64, pub slots: u64, pub idents: Vec<String>, pub by_slot: Vec<u16> }

pub enum Msg {
    Tx(Box<TxMsg>),
    /// any data of `slot` arrived on `feed`
    Seen { feed: u16, slot: u64, t: u64 },
    /// a Yellowstone slot status
    Status { feed: u16, slot: u64, status: i32, t: u64 },
    /// a feed connected, failed or fell back (text is already free of URLs and tokens)
    FeedNote { feed: u16, fault: bool, text: String },
    Config(CfgAnswer),
    Leaders(Result<LeaderSched, String>),
    /// an RPC task's note for the log (already safe)
    Note { fault: bool, text: String },
}

/// What the core asks of the RPC side
pub trait Fetcher {
    fn config(&mut self, key: Pk, why: &'static str, t_req: u64);
    fn leaders(&mut self, slot: u64);
}

#[derive(Default, Clone)]
struct FeedSlot { first: u64, last: u64, n: u32, st: [u64; 5] }
struct SlotRec { feeds: Vec<FeedSlot>, t_last: u64 }

struct SeenTx { mask: u32, unexec_done: bool, exec_done: bool, is_create: bool, cfg_keys: Vec<Pk>, created: bool }

enum CfgState { Known(Arc<Cfg>), Pending, Missing, Bad }

#[derive(Debug, Clone)]
struct DevBuy { name: &'static str, a0: u64, a1: u64, mode: u8, sysvar: bool, referral: bool }

/// what a decision and a plan need of a pool besides its config
#[derive(Debug, Clone, Copy)]
struct PoolIds { slot: u64, t_rx: u64, config: Pk, base_mint: Pk, quote_mint: Pk, token2022: bool, token_quote_program: Pk }

struct PoolTrack {
    sig: [u8; 64],
    ids: PoolIds,
    creator: Pk,
    pass: bool,
    check_done: bool,
    n_tx: u32,
    n_exec: u32,
    completed: bool,
    cfg_pending: bool,
    exec_only: bool,
    dev_buy: Option<DevBuy>,
    static_reasons: Vec<&'static str>,
}

#[derive(Default)]
pub struct Counts {
    pub dbc_txs: u64, pub creations: u64, pub creations_unexec: u64, pub creations_exec_only: u64, pub creations_confirmed: u64, pub creations_failed: u64,
    pub passed: u64, pub cfg_known: u64, pub cfg_miss: u64, pub cfg_fetch_ok: u64, pub cfg_fetch_notfound: u64, pub cfg_fetch_err: u64, pub late_decisions: u64, pub late_pass: u64,
    pub plans: u64, pub plan_fail: u64, pub check_ok: u64, pub check_bad: u64, pub pooltx: u64, pub pooltx_exec: u64, pub completes: u64, pub cfg_txs: u64,
    pub slots: u64, pub late_slot_msgs: u64, pub faults: u64, pub unresolved: u64, pub tape_skipped: u64, pub orders: u64,
}

pub struct CoreCfg {
    pub out_dir: PathBuf,
    pub track_slots: u64,
    pub min_free_bytes: u64,
    pub status_every_ns: u64,
    pub slot_finish_ns: u64,
    pub seen_keep_ns: u64,
    pub replay: bool,
    /// replay: a config whose creation is seen on the tape cannot have been preloaded (it is dropped and fetched as live would)
    pub drop_on_create: bool,
    pub quiet: bool,
    pub version: String,
    /// ask again for configs that were not found, this often (0 = never)
    pub cfg_refresh_ns: u64,
}

pub struct Core {
    pub cc: CoreCfg,
    pub feeds: Vec<FeedInfo>,
    pub filter: Filter,
    pub planner: Planner,
    pub lane: Box<dyn Lane>,
    pub fetcher: Box<dyn Fetcher>,
    pub counts: Counts,
    rx: DayFile,
    slots_f: DayFile,
    ev: DayFile,
    log: DayFile,
    cfg_store: Option<std::io::BufWriter<std::fs::File>>,
    vnow: u64,
    seen: FxHashMap<u128, SeenTx>,
    seen_q: VecDeque<(u64, u128)>,
    slots: BTreeMap<u64, SlotRec>,
    slot_done: u64,
    max_slot: u64,
    max_slot_unexec: u64,
    cfgs: FxHashMap<Pk, CfgState>,
    waiting: FxHashMap<Pk, Vec<Pk>>,
    pools: FxHashMap<Pk, PoolTrack>,
    tracked: FxHashSet<Pk>,
    leaders: Option<LeaderSched>,
    leaders_asked: u64,
    tape_on: bool,
    last_disk: u64,
    last_status: u64,
    last_flush: u64,
    last_refresh: u64,
    t_start: u64,
    /// slot length estimate (ns) from the slot timeline (for timestamp-activated configs' sell point)
    slot_ns: f64,
    last_slot_first: (u64, u64),
    feed_dbc: Vec<u64>,
    /// per feed: when its last note was logged, and how many were left out since (a dead feed reconnects every 10 s)
    feed_notes: Vec<(u64, u64)>,
}

fn sig_key(sig: &[u8; 64]) -> u128 { u128::from_le_bytes(sig[..16].try_into().unwrap()) }
fn sig58(sig: &[u8; 64]) -> String { bs58::encode(sig).into_string() }

impl Core {
    pub fn new(cc: CoreCfg, feeds: Vec<FeedInfo>, filter: Filter, planner: Planner, lane: Box<dyn Lane>, fetcher: Box<dyn Fetcher>) -> Core {
        let dir = cc.out_dir.clone();
        let mut slots_f = DayFile::new(&dir, "dbc1_slots", "tsv");
        slots_f.header = Some(format!("#slots v1\tslot\tleader\tper feed: first,last,n,first_shred,completed,created_bank,processed,dead (ns; 0 = none)\tfeeds={}",
            feeds.iter().map(|f| format!("{}:{}", f.name, f.kind.as_str())).collect::<Vec<_>>().join(",")));
        let mut rx = DayFile::new(&dir, "dbc1_rx", "tsv");
        rx.header = Some("#rx v1\tfeed\tt_rx_ns\tslot\tsignature\tU|E\tblock_index\tok|fail".to_string());
        let n = feeds.len();
        Core { rx, slots_f, ev: DayFile::new(&dir, "dbc1_events", "jsonl"), log: DayFile::new(&dir, "dbc1", "log"), cfg_store: None, vnow: 0, seen: FxHashMap::default(),
            seen_q: VecDeque::new(), slots: BTreeMap::new(), slot_done: 0, max_slot: 0, max_slot_unexec: 0, cfgs: FxHashMap::default(), waiting: FxHashMap::default(),
            pools: FxHashMap::default(), tracked: FxHashSet::default(), leaders: None, leaders_asked: 0, tape_on: true, last_disk: 0, last_status: 0, last_flush: 0, last_refresh: 0, t_start: 0,
            slot_ns: 0.0, last_slot_first: (0, 0), feed_dbc: vec![0; n], feed_notes: vec![(0, 0); n], counts: Counts::default(), cc, feeds, filter, planner, lane, fetcher }
    }

    pub fn now(&self) -> u64 { if self.cc.replay { self.vnow } else { arbx::feeds::clock::real_ns() } }
    /// replay: move the virtual clock
    pub fn set_now(&mut self, t: u64) { if t > self.vnow { self.vnow = t; } }

    // ---------------------------------------------------------------- output

    /// one journal line: `ev` and `t` first (for grep and for readers that skip kinds), the other fields in name order
    fn event(&mut self, t: u64, mut v: Value) {
        let line = match v.as_object_mut() {
            Some(o) => {
                let (ev, tt) = (o.remove("ev").unwrap_or(Value::Null), o.remove("t").unwrap_or(Value::Null));
                let rest = Value::Object(std::mem::take(o)).to_string();
                if rest.len() > 2 { format!("{{\"ev\":{ev},\"t\":{tt},{}", &rest[1..]) } else { format!("{{\"ev\":{ev},\"t\":{tt}}}") }
            }
            None => v.to_string(),
        };
        if !self.ev.line(t, &line) { self.counts.faults += 1; }
    }

    pub fn say(&mut self, fault: bool, text: &str) {
        let t = self.now();
        let line = format!("{} {} {}{}", day_tag(t), hms(t), if fault { "FAULT " } else { "" }, text);
        self.log.line(t, &line);
        if !self.cc.quiet || fault { eprintln!("dbc_bot: {line}"); }
        if fault {
            self.counts.faults += 1;
            self.event(t, json!({ "ev": "fault", "t": t, "text": text }));
        }
    }

    pub fn flush(&mut self) { self.rx.flush(); self.slots_f.flush(); self.ev.flush(); self.log.flush(); if let Some(w) = self.cfg_store.as_mut() { use std::io::Write; let _ = w.flush(); } }

    // ---------------------------------------------------------------- start / stop

    /// Load configs known before the run (the persisted cache, seed files with data). Returns how many decoded
    pub fn preload(&mut self, raw: Vec<(Pk, Vec<u8>)>) -> usize {
        let mut n = 0;
        for (k, d) in raw {
            if let Ok(c) = cfg::decode(&d) { self.cfgs.insert(k, CfgState::Known(Arc::new(c))); n += 1; }
        }
        n
    }
    pub fn cfg_count(&self) -> usize { self.cfgs.values().filter(|c| matches!(c, CfgState::Known(_))).count() }
    pub fn cfg_known(&self, k: &Pk) -> bool { matches!(self.cfgs.get(k), Some(CfgState::Known(_))) }

    /// append fetched configs to `dbc1_configs.jsonl` (the next start's preload, and the report's config source)
    pub fn open_cfg_store(&mut self) {
        let p = self.cc.out_dir.join("dbc1_configs.jsonl");
        match std::fs::OpenOptions::new().create(true).append(true).open(&p) {
            Ok(f) => self.cfg_store = Some(std::io::BufWriter::new(f)),
            Err(e) => self.say(true, &format!("cannot open the config store: {}", e.kind())),
        }
    }
    fn store_cfg(&mut self, k: &Pk, data: &[u8], t: u64) {
        use base64::Engine;
        use std::io::Write;
        if let Some(w) = self.cfg_store.as_mut() {
            let line = json!({ "k": b58(k), "d": base64::engine::general_purpose::STANDARD.encode(data), "t": t }).to_string();
            let _ = w.write_all(line.as_bytes()).and_then(|_| w.write_all(b"\n"));
        }
    }

    pub fn started(&mut self, extra: Value) {
        let t = self.now();
        self.t_start = t;
        self.last_status = t;
        self.last_flush = t;
        self.last_refresh = t;
        let feeds: Vec<Value> = self.feeds.iter().map(|f| json!({ "name": f.name, "kind": f.kind.as_str() })).collect();
        let v = json!({ "ev": "start", "t": t, "version": self.cc.version, "mode": "log", "lane": self.lane.name(), "replay": self.cc.replay, "feeds": feeds,
            "track_slots": self.cc.track_slots, "sizes_sol": self.planner.cfg.sizes_sol, "plan_payer": b58(&self.planner.payer), "sell_after_slots": self.planner.cfg.sell_after_slots,
            "buy_slippage_bps": self.planner.cfg.buy_slippage_bps, "sell_slippage_bps": self.planner.cfg.sell_slippage_bps, "plan_all": self.planner.cfg.plan_all,
            "filter": { "quote_mint": self.filter.cfg.quote_mint, "classes": self.filter.cfg.classes, "class_a_max_thr_sol": self.filter.cfg.class_a_max_thr_sol,
                "class_b_max_fee": self.filter.cfg.class_b_max_fee, "class_b_max_thr_sol": self.filter.cfg.class_b_max_thr_sol, "class_b_min_free_lp_pct": self.filter.cfg.class_b_min_free_lp_pct,
                "usdc_sol_price": self.filter.cfg.usdc_sol_price, "require_flat_fee": self.filter.cfg.require_flat_fee, "max_flat_fee": self.filter.cfg.max_flat_fee,
                "reject_mint_suffix": self.filter.cfg.reject_mint_suffix, "require_spl_token": self.filter.cfg.require_spl_token, "reject_dynamic_fee": self.filter.cfg.reject_dynamic_fee,
                "reject_transfer_fee": self.filter.cfg.reject_transfer_fee, "reject_rate_limiter": self.filter.cfg.reject_rate_limiter, "reject_exec_only": self.filter.cfg.reject_exec_only },
            "configs_known": self.cfg_count(), "extra": extra });
        self.event(t, v);
        self.say(false, &format!("dbc1 {} started in LOG mode (nothing is signed or sent): {} feeds, {} configs cached, output {}", self.cc.version, self.feeds.len(),
            self.cfg_count(), self.cc.out_dir.display()));
    }

    pub fn finish(&mut self, reason: &str) {
        let t = self.now();
        // write what is still open
        let open: Vec<u64> = self.slots.keys().copied().collect();
        for s in open { self.write_slot(s); }
        let pools: Vec<Pk> = self.pools.keys().copied().collect();
        for p in pools { self.end_track(&p, t); }
        let v = self.status_json(t, "summary", reason);
        self.event(t, v);
        self.say(false, &format!("stopped ({reason}): {}", self.status_text()));
        self.flush();
    }

    // ---------------------------------------------------------------- periodic

    /// timers: flush, finished slots, expired tracking, disk guard, status line (call about every 200 ms)
    pub fn tick(&mut self) {
        let t = self.now();
        self.finish_slots(t);
        if t.saturating_sub(self.last_flush) >= 1_000_000_000 {
            self.last_flush = t;
            self.flush();
            self.expire(t);
        }
        if t.saturating_sub(self.last_disk) >= 30_000_000_000 || self.last_disk == 0 {
            self.last_disk = t.max(1);
            if let Some(free) = free_bytes(&self.cc.out_dir) {
                if self.tape_on && free < self.cc.min_free_bytes {
                    self.tape_on = false;
                    self.say(true, &format!("disk has {:.1} GB free (< {:.1} GB): the receive-time tape is STOPPED (events and the slot timeline go on)", free as f64 / 1e9, self.cc.min_free_bytes as f64 / 1e9));
                } else if !self.tape_on && free > self.cc.min_free_bytes + 1_000_000_000 {
                    self.tape_on = true;
                    self.say(false, &format!("disk has {:.1} GB free again: the receive-time tape is back on", free as f64 / 1e9));
                }
            }
        }
        if t.saturating_sub(self.last_status) >= self.cc.status_every_ns {
            self.last_status = t;
            let v = self.status_json(t, "status", "");
            self.event(t, v);
            let line = self.status_text();
            let tl = format!("{} {} STATUS {}", day_tag(t), hms(t), line);
            self.log.line(t, &tl);
            if !self.cc.quiet { eprintln!("dbc_bot: {tl}"); }
        }
        // leader schedule: at the start and when the newest slot leaves the known epoch (asked at most once a minute)
        let need = match &self.leaders { None => true, Some(l) => self.max_slot >= l.first_slot + l.slots };
        if need && (self.leaders_asked == 0 || t.saturating_sub(self.leaders_asked) >= 60_000_000_000) {
            self.leaders_asked = t.max(1);
            self.fetcher.leaders(self.max_slot);
        }
        // configs that were not found are asked for again now and then (a feed gap can hide a config's creation)
        if self.cc.cfg_refresh_ns > 0 && t.saturating_sub(self.last_refresh) >= self.cc.cfg_refresh_ns {
            self.last_refresh = t;
            let again: Vec<Pk> = self.cfgs.iter().filter(|(_, v)| matches!(v, CfgState::Missing)).map(|(k, _)| *k).take(20).collect();
            for k in again { self.cfgs.insert(k, CfgState::Pending); self.fetcher.config(k, "refresh", t); }
        }
    }

    fn status_json(&self, t: u64, ev: &str, reason: &str) -> Value {
        let c = &self.counts;
        let feeds: Vec<Value> = self.feeds.iter().enumerate().map(|(i, f)| {
            let last = f.stats.last_t.load(Ordering::Relaxed);
            json!({ "name": f.name, "kind": f.kind.as_str(), "connected": f.stats.connected.load(Ordering::Relaxed), "msgs": f.stats.msgs.load(Ordering::Relaxed),
                "dbc_txs": self.feed_dbc[i], "age_ms": if last == 0 { Value::Null } else { json!(t.saturating_sub(last) / 1_000_000) }, "reconnects": f.stats.reconnects.load(Ordering::Relaxed),
                "errors": f.stats.errors.load(Ordering::Relaxed), "drops": f.stats.drops.load(Ordering::Relaxed) })
        }).collect();
        json!({ "ev": ev, "t": t, "reason": reason, "up_s": t.saturating_sub(self.t_start) / 1_000_000_000, "feeds": feeds, "dbc_txs": c.dbc_txs, "creations": c.creations,
            "creations_unexec": c.creations_unexec, "creations_exec_only": c.creations_exec_only, "creations_confirmed": c.creations_confirmed, "creations_failed": c.creations_failed,
            "passed": c.passed, "cfg_known_at_creation": c.cfg_known, "cfg_miss_at_creation": c.cfg_miss, "cfg_cache": self.cfg_count(), "cfg_fetch_ok": c.cfg_fetch_ok,
            "cfg_fetch_notfound": c.cfg_fetch_notfound, "cfg_fetch_err": c.cfg_fetch_err, "cfg_txs": c.cfg_txs, "late_decisions": c.late_decisions, "late_pass": c.late_pass,
            "plans": c.plans, "plan_fail": c.plan_fail, "orders": c.orders, "plan_check_ok": c.check_ok, "plan_check_bad": c.check_bad, "pooltx": c.pooltx, "pooltx_exec": c.pooltx_exec,
            "completes": c.completes, "tape_lines": self.rx.lines, "tape_on": self.tape_on, "tape_skipped": c.tape_skipped, "slots": c.slots, "late_slot_msgs": c.late_slot_msgs,
            "tracked_pools": self.pools.len(), "faults": c.faults, "unresolved": c.unresolved, "max_slot": self.max_slot, "slot_ms": self.slot_ns / 1e6,
            "leaders": self.leaders.as_ref().map(|l| l.epoch), "write_errors": self.rx.errors + self.ev.errors + self.slots_f.errors + self.log.errors })
    }

    fn status_text(&self) -> String {
        let c = &self.counts;
        let t = self.now();
        let feeds: Vec<String> = self.feeds.iter().enumerate().map(|(i, f)| {
            let last = f.stats.last_t.load(Ordering::Relaxed);
            format!("{}[{} msgs {} dbc {} age {} rc {} err {}]", f.name, if f.stats.connected.load(Ordering::Relaxed) { "up" } else { "DOWN" }, f.stats.msgs.load(Ordering::Relaxed),
                self.feed_dbc[i], if last == 0 { "-".to_string() } else { format!("{}ms", t.saturating_sub(last) / 1_000_000) }, f.stats.reconnects.load(Ordering::Relaxed),
                f.stats.errors.load(Ordering::Relaxed))
        }).collect();
        format!("feeds {} | creations {} (unexec {} exec-only {}) passed {} | config known {} miss {} cache {} fetch ok/nf/err {}/{}/{} | plan checks ok {} bad {} | tape lines {}{} | slots {} | tracked {} | faults {}",
            feeds.join(" "), c.creations, c.creations_unexec, c.creations_exec_only, c.passed, c.cfg_known, c.cfg_miss, self.cfg_count(), c.cfg_fetch_ok, c.cfg_fetch_notfound,
            c.cfg_fetch_err, c.check_ok, c.check_bad, self.rx.lines, if self.tape_on { "" } else { " (TAPE OFF: disk)" }, c.slots, self.pools.len(), c.faults)
    }

    // ---------------------------------------------------------------- slots

    fn slot_rec(&mut self, slot: u64) -> Option<&mut SlotRec> {
        if slot == 0 { return None; }
        if slot <= self.slot_done { self.counts.late_slot_msgs += 1; return None; }
        let n = self.feeds.len();
        Some(self.slots.entry(slot).or_insert_with(|| SlotRec { feeds: vec![FeedSlot::default(); n], t_last: 0 }))
    }

    fn note_seen(&mut self, feed: u16, slot: u64, t: u64) {
        if slot > self.max_slot {
            // a jump of more than a few thousand slots is a bad message, not the chain
            if self.max_slot != 0 && slot > self.max_slot + 100_000 { return; }
            self.max_slot = slot;
        }
        let unexec = !self.feeds[feed as usize].kind.executed();
        if unexec && slot > self.max_slot_unexec { self.max_slot_unexec = slot; }
        let Some(r) = self.slot_rec(slot) else { return };
        let was_new = r.feeds.iter().all(|f| f.n == 0);
        let f = &mut r.feeds[feed as usize];
        if f.n == 0 || t < f.first { f.first = t; }
        if t > f.last { f.last = t; }
        f.n += 1;
        if t > r.t_last { r.t_last = t; }
        // slot length: first arrivals of consecutive slots on any feed (a robust running mean)
        if was_new && unexec {
            let (ps, pt) = self.last_slot_first;
            if ps != 0 && slot == ps + 1 && t > pt {
                let d = (t - pt) as f64;
                if d < 2e9 { self.slot_ns = if self.slot_ns == 0.0 { d } else { self.slot_ns * 0.98 + d * 0.02 }; }
            }
            if slot > ps { self.last_slot_first = (slot, t); }
        }
    }

    fn note_status(&mut self, feed: u16, slot: u64, status: i32, t: u64) {
        let i = match status { 3 => 0, 4 => 1, 5 => 2, 0 => 3, 6 => 4, _ => return };
        if slot > self.max_slot && (self.max_slot == 0 || slot <= self.max_slot + 100_000) { self.max_slot = slot; }
        let Some(r) = self.slot_rec(slot) else { return };
        let f = &mut r.feeds[feed as usize];
        if f.st[i] == 0 { f.st[i] = t; }
        if t > r.t_last { r.t_last = t; }
    }

    fn finish_slots(&mut self, now: u64) {
        loop {
            let Some((&slot, r)) = self.slots.iter().next() else { break };
            let newer = self.slots.len() > 1;
            let idle = now.saturating_sub(r.t_last);
            if (newer && idle >= self.cc.slot_finish_ns) || idle >= 4 * self.cc.slot_finish_ns { self.write_slot(slot); } else { break; }
        }
    }

    fn leader_of(&self, slot: u64) -> &str {
        match &self.leaders {
            Some(l) if slot >= l.first_slot && slot < l.first_slot + l.slots => l.by_slot.get((slot - l.first_slot) as usize).and_then(|i| l.idents.get(*i as usize)).map(|s| s.as_str()).unwrap_or("-"),
            _ => "-",
        }
    }

    fn write_slot(&mut self, slot: u64) {
        let Some(r) = self.slots.remove(&slot) else { return };
        if slot > self.slot_done { self.slot_done = slot; }
        let mut line = format!("{slot}\t{}", self.leader_of(slot));
        for f in &r.feeds {
            line.push_str(&format!("\t{},{},{},{},{},{},{},{}", f.first, f.last, f.n, f.st[0], f.st[1], f.st[2], f.st[3], f.st[4]));
        }
        let t = if r.t_last != 0 { r.t_last } else { self.now() };
        self.slots_f.line(t, &line);
        self.counts.slots += 1;
    }

    // ---------------------------------------------------------------- messages

    pub fn handle(&mut self, m: Msg) {
        match m {
            Msg::Tx(t) => self.on_tx(*t),
            Msg::Seen { feed, slot, t } => { if self.cc.replay { self.set_now(t); } self.note_seen(feed, slot, t); }
            Msg::Status { feed, slot, status, t } => { if self.cc.replay { self.set_now(t); } self.note_status(feed, slot, status, t); }
            Msg::FeedNote { feed, fault, text } => {
                // one line a minute per feed at most; the rest are counted and said with the next line
                let t = self.now();
                let (last, left_out) = self.feed_notes[feed as usize];
                // (a change of the slot-status filter is always said)
                if last != 0 && t.saturating_sub(last) < 60_000_000_000 && !text.contains("slot statuses") { self.feed_notes[feed as usize].1 += 1; }
                else {
                    self.feed_notes[feed as usize] = (t.max(1), 0);
                    let name = self.feeds[feed as usize].name.clone();
                    let more = if left_out > 0 { format!(" (+{left_out} more like it since the last line)") } else { String::new() };
                    self.say(fault, &format!("feed {name}: {text}{more}"));
                }
            }
            Msg::Config(a) => self.on_config(a),
            Msg::Leaders(Ok(l)) => {
                let t = self.now();
                self.say(false, &format!("leader schedule: epoch {} from slot {} ({} slots, {} validators)", l.epoch, l.first_slot, l.slots, l.idents.len()));
                self.event(t, json!({ "ev": "leaders", "t": t, "epoch": l.epoch, "first_slot": l.first_slot, "slots": l.slots, "idents": l.idents.len() }));
                self.leaders = Some(l);
            }
            Msg::Leaders(Err(e)) => self.say(true, &format!("leader schedule not loaded: {e} (slots are written without a leader; asked again in a minute)")),
            Msg::Note { fault, text } => self.say(fault, &text),
        }
    }

    fn on_tx(&mut self, m: TxMsg) {
        if self.cc.replay { self.set_now(m.t_rx); }
        let t_core = self.now();
        let h0 = std::time::Instant::now();
        self.note_seen(m.feed, m.slot, m.t_rx);
        let kind = self.feeds[m.feed as usize].kind;
        let touches = !self.tracked.is_empty() && (m.tx.keys.iter().any(|k| self.tracked.contains(k))
            || m.tx.loaded.as_ref().is_some_and(|(w, r)| w.iter().chain(r.iter()).any(|k| self.tracked.contains(k))));
        if !ix::names_dbc(&m.tx) && !touches { return; }
        let key = sig_key(&m.tx.sig);
        let bit = 1u32 << (m.feed as u32 & 31);
        let (first_for_feed, do_unexec, do_exec, is_create, cfg_keys) = {
            let e = self.seen.entry(key).or_insert_with(|| { self.seen_q.push_back((m.t_rx, key)); SeenTx { mask: 0, unexec_done: false, exec_done: false, is_create: false,
                cfg_keys: Vec::new(), created: false } });
            let first = e.mask & bit == 0;
            e.mask |= bit;
            let du = !kind.executed() && !e.unexec_done;
            let de = kind.executed() && !e.exec_done;
            if du { e.unexec_done = true; }
            if de { e.exec_done = true; }
            (first, du, de, e.is_create, e.cfg_keys.clone())
        };
        if first_for_feed {
            self.counts.dbc_txs += 1;
            self.feed_dbc[m.feed as usize] += 1;
            if self.tape_on {
                let line = match &m.exec {
                    Some(x) => format!("{}\t{}\t{}\t{}\tE\t{}\t{}", self.feeds[m.feed as usize].name, m.t_rx, m.slot, sig58(&m.tx.sig), x.index, if x.ok { "ok" } else { "fail" }),
                    None => format!("{}\t{}\t{}\t{}\tU\t-\t-", self.feeds[m.feed as usize].name, m.t_rx, m.slot, sig58(&m.tx.sig)),
                };
                self.rx.line(m.t_rx, &line);
            } else { self.counts.tape_skipped += 1; }
        }
        let mut is_create = is_create;
        let mut cfg_keys = cfg_keys;
        if do_unexec || do_exec {
            let items = ix::top_level(&m.tx);
            if do_unexec { self.process_unexec(&m, &items, t_core, h0, &mut is_create, &mut cfg_keys); }
            if do_exec { self.process_exec(&m, &items, t_core, h0, &mut is_create, &mut cfg_keys); }
            if let Some(e) = self.seen.get_mut(&key) { e.is_create = is_create; e.cfg_keys = cfg_keys.clone(); }
        }
        if first_for_feed && (is_create || !cfg_keys.is_empty()) {
            let (idx, ok) = match &m.exec { Some(x) => (json!(x.index), json!(x.ok)), None => (Value::Null, Value::Null) };
            let feed = self.feeds[m.feed as usize].name.clone();
            if is_create {
                self.event(m.t_rx, json!({ "ev": "create_rx", "t": m.t_rx, "sig": sig58(&m.tx.sig), "feed": feed, "slot": m.slot, "exec": m.exec.is_some(), "idx": idx, "ok": ok }));
            }
            for k in &cfg_keys {
                self.event(m.t_rx, json!({ "ev": "cfg_rx", "t": m.t_rx, "sig": sig58(&m.tx.sig), "config": b58(k), "feed": feed, "slot": m.slot, "exec": m.exec.is_some(), "idx": idx, "ok": ok }));
            }
        }
        // bound the first-seen table
        while let Some(&(t0, k)) = self.seen_q.front() {
            if m.t_rx.saturating_sub(t0) < self.cc.seen_keep_ns && self.seen_q.len() < 400_000 { break; }
            self.seen_q.pop_front();
            self.seen.remove(&k);
        }
    }

    /// the tracked pool a transaction touches (any account), if any
    fn touched_pool(&self, tx: &Tx) -> Option<Pk> {
        if self.tracked.is_empty() { return None; }
        tx.keys.iter().find(|k| self.tracked.contains(*k)).or_else(|| tx.loaded.as_ref().and_then(|(w, r)| w.iter().chain(r.iter()).find(|k| self.tracked.contains(*k)))).copied()
    }

    fn process_unexec(&mut self, m: &TxMsg, items: &[(usize, Item)], t_core: u64, h0: std::time::Instant, is_create: &mut bool, cfg_keys: &mut Vec<Pk>) {
        let feed = self.feeds[m.feed as usize].name.clone();
        for (pos, (_, it)) in items.iter().enumerate() {
            match it {
                Item::CreateConfig(cc) => { self.on_cfg_tx(m, cc, &feed, cfg_keys); }
                Item::Init(init) => {
                    *is_create = true;
                    let key = sig_key(&m.tx.sig);
                    let already = self.seen.get(&key).is_some_and(|e| e.created);
                    if !already {
                        if let Some(e) = self.seen.get_mut(&key) { e.created = true; }
                        let dev = dev_buy_of(&items[pos + 1..], &init.pool);
                        self.on_creation(m, init, dev, false, 1, t_core, h0);
                    }
                }
                Item::Unresolved(_) => { self.counts.unresolved += 1; }
                _ => {}
            }
        }
        // tracking: one record per transaction on a followed pool (the creation itself is the `create` record)
        if let Some(pool) = self.touched_pool(&m.tx) {
            let is_own_creation = self.pools.get(&pool).is_some_and(|p| p.sig == m.tx.sig);
            if !is_own_creation { self.pooltx(m, &pool, items, &feed); }
        }
    }

    fn on_cfg_tx(&mut self, m: &TxMsg, cc: &ix::CreateConfig, feed: &str, cfg_keys: &mut Vec<Pk>) {
        if cfg_keys.contains(&cc.config) { return; }
        cfg_keys.push(cc.config);
        self.counts.cfg_txs += 1;
        self.event(m.t_rx, json!({ "ev": "cfg_tx", "t": m.t_rx, "sig": sig58(&m.tx.sig), "slot": m.slot, "feed": feed, "exec": m.exec.is_some(), "config": b58(&cc.config), "kind": cc.name,
            "payer": b58(&cc.payer), "quote_mint": b58(&cc.quote_mint), "fee_claimer": b58(&cc.fee_claimer) }));
        if self.cc.drop_on_create && self.cfg_known(&cc.config) { self.cfgs.remove(&cc.config); }
        if !matches!(self.cfgs.get(&cc.config), Some(CfgState::Known(_)) | Some(CfgState::Pending)) {
            self.cfgs.insert(cc.config, CfgState::Pending);
            self.fetcher.config(cc.config, "seen_create", m.t_rx);
        }
    }

    fn cfg_summary(&self, c: &Cfg) -> Value {
        json!({ "quote": b58(&c.quote_mint), "fee0": c.fee0(), "fee_end": c.fee_end(), "flat": c.fee_is_flat(), "mode": c.base_fee_mode, "cliff_fee_num": c.cliff_fee_num,
            "first_factor": c.first_factor, "second_factor": c.second_factor, "third_factor": c.third_factor, "dyn": c.dyn_init, "collect": c.collect_fee_mode,
            "act_type": c.activation_type, "tok_type": c.token_type, "dec": c.token_decimal, "thr": c.mig_quote_thr, "thr_sol": self.filter.thr_sol(c), "tfee_bps": c.transfer_fee_bps,
            "first_min": c.first_swap_min_fee, "lp_c": c.creator_liq_pct, "lp_p": c.partner_liq_pct, "segs": c.segs(), "sqrt_start": c.sqrt_start_price.to_string(),
            "mig_sqrt": c.mig_sqrt_price.to_string(), "claimer": b58(&c.fee_claimer), "hook": c.hook })
    }

    /// Decision from what is known now. Returns (class, reasons, pool state after the creation tx) for a known config
    fn decide(&self, c: &Cfg, p: &PoolIds, dev_buy: &Option<DevBuy>) -> (char, Vec<&'static str>, Option<(u128, &'static str)>) {
        let (cls, mut why) = self.filter.decide(c, &p.base_mint, p.token2022);
        if c.quote_mint != p.quote_mint { why.push("quote_mint_mismatch"); }
        // the state after the creation transaction: the start price, or the price after the creation's own first swap
        let mut state = Some((c.sqrt_start_price, "start"));
        if let Some(d) = dev_buy {
            if d.mode == 2 { why.push("dev_buy_exact_out"); state = None; }
            else {
                let min_fee = c.first_swap_min_fee == 1 && !d.referral && d.sysvar;
                let sin = SwapIn { sqrt_price: c.sqrt_start_price, activation: p.slot, point: p.slot, amount_in: d.a0, buy: true, has_referral: d.referral, min_fee, var_fee: 0, partial: d.mode == 1 };
                match math::swap(c, &sin) {
                    Ok(r) => { state = Some((r.next_sqrt, "after_dev_buy")); if r.next_sqrt >= c.mig_sqrt_price { why.push("curve_full_at_creation"); } }
                    Err(math::MathErr::CurveEnd) => { why.push("dev_buy_fails"); }
                    Err(_) => { why.push("dev_buy_math"); state = None; }
                }
            }
        }
        (cls, why, state)
    }

    fn build_plans(&mut self, c: &Cfg, p: &PoolIds, sqrt_price: u128) -> (Vec<Plan>, Vec<Plan>, Option<String>) {
        let pps = if c.activation_type == 0 { 1.0 } else if self.slot_ns > 0.0 { self.slot_ns / 1e9 } else { 0.0 };
        let point = if c.activation_type == 0 { p.slot } else { p.t_rx / 1_000_000_000 };
        let view = PoolView { cfg: c, config_key: p.config, base_mint: p.base_mint, quote_mint: p.quote_mint, token2022: p.token2022, token_quote_program: p.token_quote_program,
            sqrt_price, activation: point, point, points_per_slot: pps };
        let (mut buys, mut sells, mut err) = (Vec::new(), Vec::new(), None);
        for &size in &self.planner.sizes {
            match self.planner.buy(&view, size) {
                Ok(b) => match self.planner.sell(&view, &b) {
                    Ok(s) => { buys.push(b); sells.push(s); }
                    Err(e) => { err = Some(format!("sell_{size}:{e:?}")); break; }
                },
                Err(e) => { err = Some(format!("buy_{size}:{e:?}")); break; }
            }
        }
        (buys, sells, err)
    }

    #[allow(clippy::too_many_arguments)]
    fn on_creation(&mut self, m: &TxMsg, init: &ix::Init, dev: Option<DevBuy>, exec_only: bool, depth: u32, t_core: u64, h0: std::time::Instant) {
        let stamp = |h0: &std::time::Instant| t_core + h0.elapsed().as_nanos() as u64;
        self.counts.creations += 1;
        if exec_only { self.counts.creations_exec_only += 1; } else { self.counts.creations_unexec += 1; }
        let ids = PoolIds { slot: m.slot, t_rx: m.t_rx, config: init.config, base_mint: init.base_mint, quote_mint: init.quote_mint, token2022: init.token2022,
            token_quote_program: init.token_quote_program };
        let mut track = PoolTrack { sig: m.tx.sig, ids, creator: init.creator, pass: false, check_done: false, n_tx: 0, n_exec: 0, completed: false, cfg_pending: false,
            exec_only, dev_buy: dev.clone(), static_reasons: Vec::new() };
        // checks that need no config: the addresses are the program's own derivations (a decode doubt otherwise)
        let mut reasons: Vec<&'static str> = Vec::new();
        if exec_only && self.filter.cfg.reject_exec_only { reasons.push("exec_only"); }
        if init.hook { reasons.push("transfer_hook"); }
        if init.pool_authority != *ix::POOL_AUTHORITY { reasons.push("pool_authority_mismatch"); }
        let pool = ix::pool_pda(&init.config, &init.base_mint, &init.quote_mint);
        if pool != init.pool || ix::vault_pda(&init.base_mint, &pool) != init.base_vault || ix::vault_pda(&init.quote_mint, &pool) != init.quote_vault { reasons.push("pda_mismatch"); }
        if init.token_program != ix::token_program_of(init.token2022) { reasons.push("token_program_mismatch"); }
        if init.quote_mint == *ix::WSOL && init.token_quote_program != *arbx::pda::TOKEN_PROGRAM { reasons.push("quote_program_mismatch"); }
        track.static_reasons = reasons.clone();
        let t_decoded = stamp(&h0);
        let cfg = match self.cfgs.get(&init.config) { Some(CfgState::Known(c)) => Some(c.clone()), _ => None };
        let (mut cls, mut state) = ('?', None);
        match &cfg {
            Some(c) => {
                self.counts.cfg_known += 1;
                let (k, why, st) = self.decide(c, &ids, &dev);
                cls = k;
                state = st;
                reasons.extend(why);
            }
            None => {
                self.counts.cfg_miss += 1;
                reasons.push(match self.cfgs.get(&init.config) { Some(CfgState::Bad) => "config_decode", Some(CfgState::Missing) => "config_missing", _ => "config_unknown" });
                track.cfg_pending = true;
                self.waiting.entry(init.config).or_default().push(init.pool);
                if !matches!(self.cfgs.get(&init.config), Some(CfgState::Pending)) {
                    self.cfgs.insert(init.config, CfgState::Pending);
                    self.fetcher.config(init.config, "miss", m.t_rx);
                }
            }
        }
        let mut pass = reasons.is_empty();
        let t_decided = stamp(&h0);
        // plans: for a passing creation (or every creation with a known config and a SOL quote under plan_all)
        let (mut buys, mut sells) = (Vec::new(), Vec::new());
        if let (Some(c), Some((sp, _))) = (&cfg, state) {
            if (pass || self.planner.cfg.plan_all) && init.quote_mint == *ix::WSOL && !track.static_reasons.contains(&"pda_mismatch") {
                let (b, s, err) = self.build_plans(c, &ids, sp);
                if let Some(e) = err {
                    self.counts.plan_fail += 1;
                    let was_pass = pass;
                    if pass { pass = false; reasons.push("plan_math"); }
                    self.say(was_pass, &format!("plan not built for pool {}: {e}", b58(&init.pool)));
                } else {
                    self.counts.plans += (b.len() + s.len()) as u64;
                    buys = b;
                    sells = s;
                }
            }
        }
        let t_plan = stamp(&h0);
        track.pass = pass;
        if pass { self.counts.passed += 1; }
        // THE SEAM: a passing creation's order goes to the lane (dbc1 v0: the log lane; nothing is signed or sent)
        let mut disposition = Value::Null;
        if pass && !buys.is_empty() {
            let order = Order { create_sig: m.tx.sig, pool: init.pool, create_slot: m.slot, t_decided, buys: buys.clone(), sells: sells.clone() };
            let d = self.lane.submit(&order);
            self.counts.orders += 1;
            disposition = json!(format!("{d:?}").to_lowercase());
        }
        let feed = self.feeds[m.feed as usize].name.clone();
        let plans: Vec<Value> = buys.iter().zip(sells.iter()).map(|(b, s)| json!({ "size_sol": b.size_lamports as f64 / 1e9, "buy": b.json(), "sell": s.json() })).collect();
        let v = json!({ "ev": "create", "t": m.t_rx, "sig": sig58(&m.tx.sig), "slot": m.slot, "src": if exec_only { "exec" } else { "unexec" }, "feed": feed,
            "ix": init.name, "token2022": init.token2022, "depth": depth, "pool": b58(&init.pool), "config": b58(&init.config), "base_mint": b58(&init.base_mint),
            "creator": b58(&init.creator), "payer": b58(&init.payer), "quote_mint": b58(&init.quote_mint), "token_program": b58(&init.token_program),
            "token_quote_program": b58(&init.token_quote_program), "base_vault": b58(&init.base_vault), "quote_vault": b58(&init.quote_vault),
            "fee_payer": m.tx.keys.first().map(b58), "v1": m.tx.v1, "alts": m.tx.lookups.len(), "n_ix": m.tx.ixs.len(), "cu_limit": m.tx.cu_limit, "cu_price": m.tx.cu_price(),
            "exec_idx": m.exec.as_ref().map(|x| x.index), "exec_ok": m.exec.as_ref().map(|x| x.ok),
            "dev_buy": dev.as_ref().map(|d| json!({ "ix": d.name, "amount_in": d.a0, "min_out": d.a1, "mode": d.mode, "sysvar": d.sysvar, "referral": d.referral })),
            "cfg_known": cfg.is_some(), "cfg": cfg.as_ref().map(|c| self.cfg_summary(c)), "class": cls.to_string(), "pass": pass, "reasons": reasons,
            "state": state.map(|(sp, basis)| json!({ "sqrt_price": sp.to_string(), "basis": basis,
                "room": cfg.as_ref().and_then(|c| math::quote_room(c, sp).ok()) })),
            "t_core": t_core, "t_decoded": t_decoded, "t_decided": t_decided, "t_plan": t_plan, "max_slot_seen": self.max_slot_unexec,
            "plans": plans, "lane": self.lane.name(), "disposition": disposition });
        self.event(m.t_rx, v);
        self.tracked.insert(init.pool);
        self.pools.insert(init.pool, track);
    }

    fn on_config(&mut self, a: CfgAnswer) {
        let ms = a.t_done.saturating_sub(a.t_req) as f64 / 1e6;
        let mut found = false;
        let mut note = a.err.clone();
        match &a.data {
            Some(d) => match cfg::decode(d) {
                Ok(c) => {
                    found = true;
                    self.counts.cfg_fetch_ok += 1;
                    self.cfgs.insert(a.key, CfgState::Known(Arc::new(c)));
                    self.store_cfg(&a.key, d, a.t_done);
                }
                Err(why) => { self.counts.cfg_fetch_err += 1; note = Some(why.to_string()); self.cfgs.insert(a.key, CfgState::Bad); }
            },
            None => {
                if a.err.is_some() { self.counts.cfg_fetch_err += 1; } else { self.counts.cfg_fetch_notfound += 1; }
                if !self.cfg_known(&a.key) { self.cfgs.insert(a.key, CfgState::Missing); }
            }
        }
        if a.why != "preload" || !found {
            self.event(a.t_done, json!({ "ev": "cfg_fetch", "t": a.t_done, "config": b58(&a.key), "why": a.why, "t_req": a.t_req, "ms": ms, "attempts": a.attempts, "found": found,
                "err": note, "max_slot_seen": self.max_slot_unexec }));
        }
        if !found && a.why != "preload" { self.say(a.err.is_some(), &format!("config {} not fetched ({}): {} after {:.0} ms, {} tries", b58(&a.key), a.why, note.as_deref().unwrap_or("not found"), ms, a.attempts)); }
        // creations that were waiting for this config: what we would have decided (LATE: logged, never an order)
        let Some(pools) = self.waiting.remove(&a.key) else { return };
        let cfg = match self.cfgs.get(&a.key) { Some(CfgState::Known(c)) => Some(c.clone()), _ => None };
        for pk in pools {
            let Some(p) = self.pools.get(&pk) else { continue };
            let (sig, ids, dev) = (p.sig, p.ids, p.dev_buy.clone());
            let (slot, t_rx) = (ids.slot, ids.t_rx);
            let mut reasons = p.static_reasons.clone();
            let (mut cls, mut plans) = ('?', Vec::new());
            match &cfg {
                Some(c) => {
                    let (k, why, state) = self.decide(c, &ids, &dev);
                    cls = k;
                    reasons.extend(why);
                    if let (true, Some((sp, _)), true) = (reasons.is_empty() || self.planner.cfg.plan_all, state, ids.quote_mint == *ix::WSOL) {
                        let (b, s, err) = self.build_plans(c, &ids, sp);
                        if err.is_some() { if reasons.is_empty() { reasons.push("plan_math"); } }
                        else { plans = b.iter().zip(s.iter()).map(|(b, s)| json!({ "size_sol": b.size_lamports as f64 / 1e9, "buy": b.json(), "sell": s.json() })).collect(); }
                    }
                }
                None => reasons.push("config_not_fetched"),
            }
            let pass = reasons.is_empty();
            self.counts.late_decisions += 1;
            if pass { self.counts.late_pass += 1; }
            if let Some(p) = self.pools.get_mut(&pk) { p.cfg_pending = false; }
            self.event(a.t_done, json!({ "ev": "late_decision", "t": a.t_done, "sig": sig58(&sig), "pool": b58(&pk), "config": b58(&a.key), "create_slot": slot,
                "class": cls.to_string(), "pass_late": pass, "reasons": reasons, "ms_after_rx": a.t_done.saturating_sub(t_rx) as f64 / 1e6, "max_slot_seen": self.max_slot_unexec,
                "cfg": cfg.as_ref().map(|c| self.cfg_summary(c)), "plans": plans }));
        }
    }

    // ---------------------------------------------------------------- pool tracking

    fn plan_check(&mut self, m: &TxMsg, pool: &Pk, sw: &ix::Swap, feed: &str) {
        let Some(p) = self.pools.get(pool) else { return };
        if p.check_done || sw.accs.len() < 15 || m.tx.sig == p.sig || *sw.user() == p.creator { return; }
        let (ok, diffs, ata_in, ata_out) = plan::self_check(&p.ids.config, &p.ids.base_mint, &p.ids.quote_mint, p.ids.token2022, &p.ids.token_quote_program, sw);
        let data_ok = true;
        if let Some(p) = self.pools.get_mut(pool) { p.check_done = true; }
        if ok && data_ok { self.counts.check_ok += 1; } else { self.counts.check_bad += 1; }
        self.event(m.t_rx, json!({ "ev": "plan_check", "t": m.t_rx, "pool": b58(pool), "sig": sig58(&m.tx.sig), "payer": b58(sw.user()), "feed": feed, "slot": m.slot,
            "match": ok, "diffs": diffs, "ata_in": ata_in, "ata_out": ata_out, "ix": sw.name, "buy": sw.guess_buy(), "n_accs": sw.accs.len() }));
        if !ok { self.say(true, &format!("plan self-check MISMATCH on pool {} ({}): {}", b58(pool), sw.name, diffs.join(","))); }
    }

    fn pooltx(&mut self, m: &TxMsg, pool: &Pk, items: &[(usize, Item)], feed: &str) {
        let Some(p) = self.pools.get_mut(pool) else { return };
        p.n_tx += 1;
        let off = m.slot as i64 - p.ids.slot as i64;
        self.counts.pooltx += 1;
        // the transaction's DBC instructions on this pool (top level); a routed swap shows as "cpi"
        let mut kind = "cpi";
        let (mut dir, mut a0, mut a1, mut mode, mut user) = ("unk", Value::Null, Value::Null, Value::Null, None);
        let mut first_swap: Option<ix::Swap> = None;
        for (_, it) in items {
            match it {
                Item::Swap(sw) if sw.pool() == pool => {
                    if first_swap.is_none() {
                        kind = sw.name;
                        dir = match sw.guess_buy() { Some(true) => "buy", Some(false) => "sell", None => "unk" };
                        (a0, a1, mode, user) = (json!(sw.a0), json!(sw.a1), json!(sw.mode), Some(*sw.user()));
                        first_swap = Some(sw.clone());
                    }
                }
                Item::Other(n) if kind == "cpi" => kind = n,
                Item::Unresolved(n) if kind == "cpi" => kind = n,
                _ => {}
            }
        }
        self.event(m.t_rx, json!({ "ev": "pooltx", "t": m.t_rx, "feed": feed, "sig": sig58(&m.tx.sig), "slot": m.slot, "off": off, "pool": b58(pool),
            "payer": m.tx.keys.first().map(b58), "user": user.as_ref().map(b58), "kind": kind, "dir": dir, "a0": a0, "a1": a1, "mode": mode, "cu_limit": m.tx.cu_limit, "cu_price": m.tx.cu_price(),
            "n_dbc": items.len(), "v1": m.tx.v1 }));
        if let Some(sw) = first_swap { self.plan_check(m, pool, &sw, feed); }
    }

    fn process_exec(&mut self, m: &TxMsg, items: &[(usize, Item)], t_core: u64, h0: std::time::Instant, is_create: &mut bool, cfg_keys: &mut Vec<Pk>) {
        let Some(x) = &m.exec else { return };
        let feed = self.feeds[m.feed as usize].name.clone();
        // every DBC instruction in execution order: the top-level ones and the inner ones (CPI), with the events they emit
        let mut inits: Vec<(ix::Init, u32, usize)> = Vec::new();
        let mut swaps: Vec<ix::Swap> = Vec::new();
        let mut events: Vec<Event> = Vec::new();
        let mut kinds: Vec<&'static str> = Vec::new();
        let mut cfgs: Vec<ix::CreateConfig> = Vec::new();
        let mut all: Vec<Item> = Vec::new();
        for (i, _) in m.tx.ixs.iter().enumerate() {
            if let Some((_, it)) = items.iter().find(|(j, _)| *j == i) { all.push(it.clone()); note_item(it, 1, all.len() - 1, &mut inits, &mut swaps, &mut kinds, &mut cfgs); }
            for (outer, prog, accs, data, depth) in x.inner.iter().filter(|z| z.0 as usize == i) {
                let _ = outer;
                if ix::key_at(&m.tx, *prog) != Some(*ix::DBC) { continue; }
                if let Some(e) = ix::decode_event(data) { events.push(e); continue; }
                let keys: Option<Vec<Pk>> = accs.iter().map(|a| ix::key_at(&m.tx, *a)).collect();
                let Some(keys) = keys else { self.counts.unresolved += 1; continue };
                if let Some(it) = ix::decode_ix(&keys, data) { all.push(it.clone()); note_item(&it, (*depth).max(2), all.len() - 1, &mut inits, &mut swaps, &mut kinds, &mut cfgs); }
            }
        }
        for cc in &cfgs { if x.ok { self.on_cfg_tx(m, cc, &feed, cfg_keys); } }
        for (init, depth, pos) in &inits {
            *is_create = true;
            let key = sig_key(&m.tx.sig);
            let already = self.seen.get(&key).is_some_and(|e| e.created);
            let act = events.iter().find_map(|e| match e { Event::Init { pool, activation_point, .. } if *pool == init.pool => Some(*activation_point), _ => None });
            if x.ok { self.counts.creations_confirmed += 1; } else { self.counts.creations_failed += 1; }
            self.event(m.t_rx, json!({ "ev": "create_exec", "t": m.t_rx, "sig": sig58(&m.tx.sig), "slot": m.slot, "feed": feed, "idx": x.index, "ok": x.ok, "fee": x.fee, "err": x.err,
                "pool": b58(&init.pool), "config": b58(&init.config), "depth": depth, "activation_point": act, "seen_unexec": already, "cu": x.cu }));
            if !already && x.ok {
                if let Some(e) = self.seen.get_mut(&key) { e.created = true; }
                let dev = dev_buy_items(&all[pos + 1..], &init.pool);
                self.on_creation(m, init, dev, true, *depth, t_core, h0);
            }
        }
        // tracking
        let Some(pool) = self.touched_pool(&m.tx) else { return };
        let Some(p) = self.pools.get_mut(&pool) else { return };
        let own_creation = p.sig == m.tx.sig;
        p.n_exec += 1;
        let off = m.slot as i64 - p.ids.slot as i64;
        let mut complete = None;
        let sw_json: Vec<Value> = events.iter().filter_map(|e| match e {
            Event::Swap(s) if s.pool == pool => Some(json!({ "dir": s.dir, "ref": s.has_referral, "mode": s.mode, "a0": s.a0, "a1": s.a1, "in": s.in_incl, "in_excl": s.in_excl, "left": s.left,
                "out": s.out, "tfee": s.trading_fee, "pfee": s.protocol_fee, "rfee": s.referral_fee, "sqrt": s.next_sqrt.to_string(), "qres": s.quote_reserve, "thr": s.mig_thr, "ts": s.ts })),
            Event::Complete { pool: pp, base_reserve, quote_reserve, .. } if *pp == pool => { complete = Some((*base_reserve, *quote_reserve)); None }
            _ => None,
        }).collect();
        let user = swaps.iter().find(|s| *s.pool() == pool).map(|s| *s.user());
        self.counts.pooltx_exec += 1;
        self.event(m.t_rx, json!({ "ev": "pooltx_exec", "t": m.t_rx, "feed": feed, "sig": sig58(&m.tx.sig), "slot": m.slot, "off": off, "idx": x.index, "ok": x.ok, "fee": x.fee,
            "err": x.err, "cu": x.cu, "pool": b58(&pool), "payer": m.tx.keys.first().map(b58), "user": user.as_ref().map(b58), "kinds": kinds, "swaps": sw_json, "creation": own_creation,
            "cu_limit": m.tx.cu_limit, "cu_price": m.tx.cu_price() }));
        if let Some((br, qr)) = complete {
            self.counts.completes += 1;
            if let Some(p) = self.pools.get_mut(&pool) { p.completed = true; }
            self.event(m.t_rx, json!({ "ev": "complete", "t": m.t_rx, "sig": sig58(&m.tx.sig), "slot": m.slot, "off": off, "pool": b58(&pool), "base_reserve": br, "quote_reserve": qr }));
        }
        if !own_creation {
            if let Some(sw) = swaps.iter().find(|s| *s.pool() == pool) { let sw = sw.clone(); self.plan_check(m, &pool, &sw, &feed); }
        }
    }

    fn end_track(&mut self, pool: &Pk, t: u64) {
        let Some(p) = self.pools.remove(pool) else { return };
        self.tracked.remove(pool);
        self.event(t, json!({ "ev": "track_end", "t": t, "pool": b58(pool), "sig": sig58(&p.sig), "create_slot": p.ids.slot, "n_tx": p.n_tx, "n_exec": p.n_exec, "completed": p.completed,
            "checked": p.check_done, "pass": p.pass, "exec_only": p.exec_only, "cfg_pending": p.cfg_pending }));
    }

    fn expire(&mut self, t: u64) {
        if self.pools.is_empty() { return; }
        // a pool is followed for track_slots after its creation, plus a grace for the executed feed's later delivery
        let done: Vec<Pk> = self.pools.iter().filter(|(_, p)| self.max_slot > p.ids.slot + self.cc.track_slots + 32).map(|(k, _)| *k).collect();
        for k in done { self.end_track(&k, t); }
    }
}

fn note_item(it: &Item, depth: u32, pos: usize, inits: &mut Vec<(ix::Init, u32, usize)>, swaps: &mut Vec<ix::Swap>, kinds: &mut Vec<&'static str>, cfgs: &mut Vec<ix::CreateConfig>) {
    match it {
        Item::Init(i) => { inits.push((i.clone(), depth, pos)); kinds.push(i.name); }
        Item::Swap(s) => { swaps.push(s.clone()); kinds.push(s.name); }
        Item::CreateConfig(c) => { cfgs.push(c.clone()); kinds.push(c.name); }
        Item::Other(n) | Item::Unresolved(n) => kinds.push(n),
    }
}

/// the creation transaction's own first swap on the new pool (the dev buy), from the instructions after the creation
fn dev_buy_of(rest: &[(usize, Item)], pool: &Pk) -> Option<DevBuy> {
    rest.iter().find_map(|(_, it)| match it { Item::Swap(s) if s.pool() == pool => Some(DevBuy { name: s.name, a0: s.a0, a1: s.a1, mode: s.mode, sysvar: s.has_sysvar(), referral: s.referral().is_some() }), _ => None })
}
fn dev_buy_items(rest: &[Item], pool: &Pk) -> Option<DevBuy> {
    rest.iter().find_map(|it| match it { Item::Swap(s) if s.pool() == pool => Some(DevBuy { name: s.name, a0: s.a0, a1: s.a1, mode: s.mode, sysvar: s.has_sysvar(), referral: s.referral().is_some() }), _ => None })
}
