//! Feed layer: every configured feed runs on its own (raw UDP: a thread; gRPC: a task) and pushes `Event`s into one
//! engine channel. Raw shreds are decoded by a streaming assembler, so a transaction leaves the feed the moment its
//! last shred arrived. Only transactions that can matter are forwarded (`Interest`): a static key is a watched program,
//! pool or vault, or one of its lookup tables is known to hold one. Everything else is dropped inside the feed.
pub mod clock;
pub mod entries;
#[cfg(test)]
pub(crate) mod fixture;
pub mod grpc;
pub mod merge;
pub mod shred;
pub mod udp;
pub mod watch;

use crate::config::{Feed, FeedKind};
use crate::rec::{self, Rec, Record};
use crate::tx::{self, Pk, Tx};
use clock::now_ns;
use rustc_hash::FxHashSet as HashSet;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use crossbeam_channel::Sender as UnboundedSender;

/// A transaction's bytes as its feed delivered them: what the input journal's TX_FIRST record holds (MEASUREMENT
/// §4.13, `enc`), so a replay decodes exactly the transaction the engine saw. Shared, never copied on the engine thread
#[derive(Clone, Default)]
pub enum RawTx {
    /// not kept (synthetic arrivals: the journal re-encodes the parsed transaction, `tx::to_wire`)
    #[default]
    None,
    /// wire bytes (raw shreds, ShredStream entries)
    Wire(Arc<[u8]>),
    /// Yellowstone's protobuf transaction (deshred, transaction streams)
    Pb(Arc<grpc::PbTransaction>),
}

/// A transaction as delivered by one feed.
pub struct Arrival {
    pub feed: u16,
    pub slot: u64,
    /// receive time of the bytes that completed the transaction (kernel timestamp for raw UDP, message time for gRPC)
    pub t_rx: u64,
    /// when our decoder handed it over (equal to t_rx for gRPC)
    pub t_decoded: u64,
    /// Some(succeeded) for executed feeds (processed commitment), None for unexecuted (shreds, deshred)
    pub executed: Option<bool>,
    pub tx: Tx,
    /// its place on the leader's PoH clock (entries feeds, slots seen from their start)
    pub poh: Option<entries::Poh>,
    /// its bytes as delivered (the input journal, WP-03)
    pub raw: RawTx,
    /// executed feeds only: the tx's index in its block, fee, and the pump.fun events it emitted (dip engine)
    pub exec: Option<Arc<ExecInfo>>,
}

/// What an executed feed (yellowstone-tx) knows about a transaction besides the transaction itself: its index in the block
/// (votes included, as getBlock), its fee and success, and the pump.fun events it emitted, decoded from its log lines as
/// the collector does. The dip engine's trade history and triggers (ops/dip/ENGINE_IMIT1.md). Set only when the tx
/// emitted a pump TradeEvent or CreateEvent.
#[derive(Clone, Debug, Default)]
pub struct ExecInfo {
    pub index: u64,
    pub fee: u64,
    pub ok: bool,
    pub trades: Vec<crate::dip::TradeEvent>,
    pub creates: Vec<crate::dip::CreateEvent>,
    /// the tx ran pump's InitializeMayhemState (a mayhem launch)
    pub mayhem: bool,
}

/// Where an account update came from (accounts.bin `src`, MEASUREMENT §4.12)
pub mod src {
    pub const GRPC: u8 = 0;
    pub const RPC_BOOT: u8 = 1;
    pub const RPC_REFETCH: u8 = 2;
    pub const RPC_SNAPSHOT: u8 = 3;
}

/// What an `Event::Input` carries (the journal's INPUT kinds, MEASUREMENT §4.13): inputs from other subsystems that
/// change engine or send-check decisions
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum InputKind { BlockhashHead = 1, LeaderWindow = 2, Gate = 3, Quarantine = 4, InflightRelease = 5, Health = 6, WalletTx = 7, SlotidxMissing = 8,
    /// an executor settlement (exec.rs `Settled`) in full: its replay is WP-05 / WP-09's
    Settled = 9,
    /// what the engine starts with that no input carries (`engine::EngineInit`): journaled once by `Engine::run` with
    /// `t_engine_ns` 0, never an `Event`
    EngineInit = 10,
    /// how one chunk of an engine RPC read ended (`reads.rs`; review WP-04 #1, #7): `{job, chunk, what, attempt, ok,
    /// slot, n, missing: [pk]}` or `{..., ok: false, err}`, after the chunk's account events
    Fetch = 11,
    /// ---- WP-09: what the executor starts with that the frozen config does not hold (`exec::ExecInit`): journaled once
    /// by the engine after engine_init, with `t_engine_ns` 0, never an `Event`; a replay builds its offline executor from it
    ExecInit = 12,
    /// WP-07: the ledger's RPC answers (src/ledger.rs): a balance snapshot (`what` `snapshot`: the accounts' raw answers
    /// at their context slots) or the window search of an unexplained reconciliation (`what` `sigs`)
    Snapshot = 13,
    /// ---- FT-001: a digest point (`Engine::digest_point`: the run's state and decision digests with each part's, where
    /// it took them: the end of its loop, `run_end`, and of its stop sequence, `stop_end`), journaled by the engine
    /// itself, never an `Event`: a replay digests at the record (and mirrors what the run did there) and compares
    DigestPoint = 14 }

impl InputKind {
    pub fn from_u8(k: u8) -> Option<InputKind> {
        use InputKind::*;
        Some(match k { 1 => BlockhashHead, 2 => LeaderWindow, 3 => Gate, 4 => Quarantine, 5 => InflightRelease, 6 => Health, 7 => WalletTx, 8 => SlotidxMissing, 9 => Settled,
            10 => EngineInit, 11 => Fetch, 12 => ExecInit, 13 => Snapshot, 14 => DigestPoint, _ => return None })
    }
}

pub enum Event {
    Tx(Arrival),
    /// one watched-account update. `aseq`: its record in accounts.bin (assigned when the record was emitted, WP-03;
    /// 0 without a recorder); `src`: [`src`]; `write_version` 0 for RPC reads; `bank_id`: the bank it was written in, when
    /// the provider says (WP-04 forks)
    Account { slot: u64, pubkey: Pk, owner: Pk, lamports: u64, data: Arc<[u8]>, t: u64, txn: Option<[u8; 64]>, write_version: u64, is_startup: bool, src: u8, aseq: u64,
        bank_id: Option<u64> },
    /// a slot status (Yellowstone SlotStatus 0-6), with its parent and bank when the provider sends them
    Slot { slot: u64, status: i32, t: u64, parent: Option<u64>, dead_error: Option<String>, bank_id: Option<u64> },
    /// a block's metadata (`blocks_meta`, when subscribed)
    BlockMeta(grpc::BlockMeta),
    /// an input from another subsystem (leader-schedule windows, SendGate changes, ...): journaled as INPUT (the
    /// journal shares `data`, serialized on the recorder's writer: review WP-03 N3)
    Input { kind: InputKind, data: Arc<serde_json::Value> },
    /// a feed connected, reconnected or failed (for the run log)
    Status { feed: u16, msg: String },
    /// a lookup table fetched off the hot path: `addrs` its entries; None with `err` None: no such table (yet); `err`:
    /// the fetch failed (WP-04: both are retried)
    Alt { table: Pk, addrs: Option<Arc<Vec<Pk>>>, err: Option<String> },
    /// an executor task's result (exec.rs: a fire result, a getSignatureStatuses answer, a dry run's simulation),
    /// journaled as INPUT 9 `settled`; the executor settles its attempts from it
    Settled(Box<crate::exec::Settled>),
}

/// What a transaction must touch to be forwarded. Shared and grown by the engine (new lookup tables).
#[derive(Default)]
pub struct Interest {
    /// watched venue programs, our program, pools and vaults
    pub keys: HashSet<Pk>,
    /// lookup tables known to contain a watched key
    pub tables: RwLock<HashSet<Pk>>,
}

impl Interest {
    pub fn wants(&self, t: &Tx) -> bool {
        if t.is_vote { return false; }
        if t.keys.iter().any(|k| self.keys.contains(k)) { return true; }
        if t.lookups.is_empty() { return false; }
        if let Some((w, r)) = &t.loaded { if w.iter().chain(r).any(|k| self.keys.contains(k)) { return true; } }
        let tables = self.tables.read().unwrap();
        t.lookups.iter().any(|l| tables.contains(&l.table))
    }
}

/// Per-feed counters, read by the engine's periodic status line and feedhealth.jsonl (MEASUREMENT §4.9; WP-02 adds
/// the connection state, the last message, the newest slot, the channel drops, first arrivals, UDP drops and the
/// shred assembler's numbers)
#[derive(Default)]
pub struct FeedCounters {
    pub name: String,
    pub kind: String,
    pub packets: AtomicU64,
    pub txs: AtomicU64,
    pub forwarded: AtomicU64,
    pub reconnects: AtomicU64,
    pub errors: AtomicU64,
    pub connected: AtomicBool,
    /// when the feed's last message arrived (ns)
    pub last_msg_ns: AtomicU64,
    /// the newest slot the feed delivered
    pub slot_max: AtomicU64,
    /// events the feed could not hand to the engine
    pub channel_drops: AtomicU64,
    /// signatures this feed delivered first (the engine counts them when a signature leaves its 10 s window)
    pub first_arrivals: AtomicU64,
    /// raw feeds: the kernel's receive drops of the feed's socket (the recorder's monitor stores what `/proc/net/udp`
    /// says every 10 s)
    pub udp_drops: Arc<AtomicU64>,
    pub udp_watched: AtomicBool,
    /// raw shred feeds: the assembler's totals
    pub shreds: ShredCounters,
    /// gRPC feeds whose provider stamps its messages (`created_at`): receive time minus that, ns (feedhealth.jsonl
    /// `provider_lag_ms`; a provider clock ahead of ours counts as 0)
    pub provider_lag: std::sync::Mutex<Option<crate::lat::Series>>,
    /// dip16 C4 (--window-clock): this feed's index (`Arrival::feed`, set by `start`) and the last slot it noted in the slot
    /// first-arrival table (`slot_first`); untouched while the table is off
    pub idx: std::sync::atomic::AtomicU16,
    pub first_noted: AtomicU64,
}

/// A raw shred feed's assembler totals (feedhealth.jsonl `shreds`), copied from `AsmStats` every 2 s by the feed thread
#[derive(Default)]
pub struct ShredCounters {
    pub on: AtomicBool,
    pub data: AtomicU64,
    pub code: AtomicU64,
    pub dup: AtomicU64,
    pub bad: AtomicU64,
    pub sets_ok: AtomicU64,
    pub sets_failed: AtomicU64,
    pub version: AtomicU32,
}

impl FeedCounters {
    pub fn named(name: &str, kind: &str) -> FeedCounters { FeedCounters { name: name.into(), kind: kind.into(), ..Default::default() } }

    /// a message arrived at `t` for `slot` (one feed thread or task writes these: plain stores)
    #[inline]
    pub fn seen(&self, slot: u64, t: u64) {
        self.last_msg_ns.store(t, Ordering::Relaxed);
        if !self.connected.load(Ordering::Relaxed) { self.connected.store(true, Ordering::Relaxed); }
        if slot > self.slot_max.load(Ordering::Relaxed) { self.slot_max.store(slot, Ordering::Relaxed); }
        // dip16 C4 (--window-clock): the slot's first arrival on any feed, noted when this feed's slot changes (off: one load)
        if SLOT_FIRST_ON.load(Ordering::Relaxed) && slot > 0 && self.first_noted.load(Ordering::Relaxed) != slot {
            self.first_noted.store(slot, Ordering::Relaxed);
            slot_first_note(slot, t, self.idx.load(Ordering::Relaxed));
        }
    }

    /// a message stamped `created` (ns) by the provider arrived at `t`
    pub fn provider_lag(&self, t: u64, created: u64) {
        let mut g = self.provider_lag.lock().unwrap_or_else(|e| e.into_inner());
        g.get_or_insert_with(|| crate::lat::Series::new("provider_lag")).push(t.saturating_sub(created));
    }

    fn copy_asm(&self, a: &shred::AsmStats, version: Option<u16>) {
        let s = &self.shreds;
        s.on.store(true, Ordering::Relaxed);
        s.data.store(a.data_shreds, Ordering::Relaxed);
        s.code.store(a.code_shreds, Ordering::Relaxed);
        s.dup.store(a.dup_shreds, Ordering::Relaxed);
        s.bad.store(a.bad_packets + a.implausible + a.wrong_version, Ordering::Relaxed);
        s.sets_ok.store(a.sets_decoded, Ordering::Relaxed);
        s.sets_failed.store(a.sets_failed, Ordering::Relaxed);
        s.version.store(version.unwrap_or(0) as u32, Ordering::Relaxed);
    }
}

/// PoH positions of forwarded transactions, by any feed (PLAN WP-08 item 2): an entries feed's when its message is
/// walked (they also ride on the arrival), a shred feed's when its PoH walk reaches them, which can be after the
/// transaction was handed over (so they never ride on the arrival and the engine's own map lacks them). Keyed by the
/// signature's first 8 bytes (big-endian, as poh.log's `sig8`), the earliest position kept, for `POH_KEEP_NS`.
/// Settlement (outcomes `poh`) and the `poh_trigger_pct` gauge read it ([`poh_index`]; WP-05 / WP-07 call sites)
pub struct PohIndex { m: std::sync::Mutex<(rustc_hash::FxHashMap<u64, (entries::Poh, u16, u64)>, std::collections::VecDeque<(u64, u64)>)>,
    /// dip14 (D1): per slot (the newest SLOT_TOT_KEEP) the entries feeds' totals once the slot is done
    slots: std::sync::Mutex<std::collections::VecDeque<SlotTot>> }

/// dip14 (D1): one finished slot as an entries feed walked it: its PoH hash count at the last entry, ticks, entries, transactions
/// (votes included), the arrival of its first / last message, and whether it was followed from its first entry
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct SlotTot { pub slot: u64, pub feed: u16, pub hashes: u64, pub ticks: u32, pub entries: u32, pub txs: u64, pub t_first: u64, pub t_last: u64, pub valid: bool }

/// slots kept in the PoH index's slot table
pub const SLOT_TOT_KEEP: usize = 4096;

/// how long a position is kept, and at most how many (a hard cap on memory)
pub const POH_KEEP_NS: u64 = 180_000_000_000;
pub const POH_KEEP_MAX: usize = 1_000_000;

impl PohIndex {
    fn new() -> PohIndex { PohIndex { m: std::sync::Mutex::new(Default::default()), slots: std::sync::Mutex::new(Default::default()) } }
    /// positions `(sig8, poh)` from feed `feed`, received at `t` (the first one of a signature wins)
    pub fn insert_many(&self, items: &[(u64, entries::Poh)], feed: u16, t: u64) {
        if items.is_empty() { return; }
        let mut g = self.m.lock().unwrap_or_else(|e| e.into_inner());
        let (map, order) = &mut *g;
        for (k, p) in items { if !map.contains_key(k) { map.insert(*k, (*p, feed, t)); order.push_back((t, *k)); } }
        while let Some(&(t0, k)) = order.front() {
            if t.saturating_sub(t0) < POH_KEEP_NS && order.len() <= POH_KEEP_MAX { break; }
            order.pop_front();
            map.remove(&k);
        }
    }
    /// the position of the transaction whose signature starts with `sig8`, and the feed that saw it
    pub fn get(&self, sig8: u64) -> Option<(entries::Poh, u16)> { self.m.lock().unwrap_or_else(|e| e.into_inner()).0.get(&sig8).map(|x| (x.0, x.1)) }
    /// dip14 (D1): the same and the arrival time of the message that carried it (the entries feed's clock of the tx)
    pub fn get_full(&self, sig8: u64) -> Option<(entries::Poh, u16, u64)> { self.m.lock().unwrap_or_else(|e| e.into_inner()).0.get(&sig8).copied() }
    /// dip14 (D1): a finished slot's totals (the first feed to report it wins)
    pub fn slot_note(&self, t: SlotTot) {
        let mut g = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        if g.iter().any(|x| x.slot == t.slot) { return; }
        g.push_back(t);
        while g.len() > SLOT_TOT_KEEP { g.pop_front(); }
    }
    /// dip14 (D1): the totals of `slot` once it is done
    pub fn slot_total(&self, slot: u64) -> Option<SlotTot> { self.slots.lock().unwrap_or_else(|e| e.into_inner()).iter().rev().find(|x| x.slot == slot).copied() }
    /// the same by full signature
    pub fn get_sig(&self, sig: &[u8; 64]) -> Option<(entries::Poh, u16)> { self.get(u64::from_be_bytes(sig[..8].try_into().unwrap())) }
    pub fn len(&self) -> usize { self.m.lock().unwrap_or_else(|e| e.into_inner()).0.len() }
    pub fn is_empty(&self) -> bool { self.len() == 0 }
}

/// dip16 C4 (--window-clock, log only; ops/dip/speed/clients/CLIENTS.md §2 "Slot timing"): the first arrival of anything of a slot
/// (a shred, an entries message, a transaction, a status) on ANY feed, kept for the newest SLOT_FIRST_N slots (ring by slot), with
/// the feed that saw it first. Under Alpenglow block k of a leader's 4-slot window must be recorded by 200 ms x k - 56 ms after the
/// window starts (144 / 344 / 544 / 744 ms); the window's first slot's first arrival is our clock of that start. OFF until
/// `slot_first_on()` (then each feed takes this lock once per slot change)
pub static SLOT_FIRST_ON: AtomicBool = AtomicBool::new(false);
pub const SLOT_FIRST_N: usize = 1024;
static SLOT_FIRST: std::sync::LazyLock<std::sync::Mutex<Vec<(u64, u64, u16)>>> = std::sync::LazyLock::new(|| std::sync::Mutex::new(vec![(0, 0, 0); SLOT_FIRST_N]));
/// start the slot first-arrival table (the feeds note from their next message)
pub fn slot_first_on() { SLOT_FIRST_ON.store(true, Ordering::Relaxed); }
/// `slot` arrived at `t` on feed `feed`: the earliest arrival is kept
pub fn slot_first_note(slot: u64, t: u64, feed: u16) {
    let mut g = SLOT_FIRST.lock().unwrap_or_else(|e| e.into_inner());
    let e = &mut g[(slot % SLOT_FIRST_N as u64) as usize];
    // a newer slot takes the bucket; a message of a slot SLOT_FIRST_N+ older never clobbers it
    if slot > e.0 { *e = (slot, t, feed); } else if slot == e.0 && t < e.1 { e.1 = t; e.2 = feed; }
}
/// the first arrival of `slot` on any feed (ns, that feed's index); None: not seen (or older than the table)
pub fn slot_first(slot: u64) -> Option<(u64, u16)> {
    let g = SLOT_FIRST.lock().unwrap_or_else(|e| e.into_inner());
    let e = g[(slot % SLOT_FIRST_N as u64) as usize];
    (e.0 == slot && slot > 0).then_some((e.1, e.2))
}

/// GAP (2026-10-19): the order of the non-vote transactions of each slot as an entries or shred feed walked it from the
/// slot's first entry: (sig8, forwarded to the engine). The race gate's creator-bundle rule (`--race-glued`) reads the
/// unbroken run right after a create from it, the same "glued" definition as the on-chain labels. Off unless ORDER_ON.
pub static ORDER_ON: AtomicBool = AtomicBool::new(false);
pub struct SlotOrder { m: std::sync::Mutex<std::collections::HashMap<(u16, u64), Vec<(u64, bool)>>>, max_slot: AtomicU64 }
impl SlotOrder {
    /// append a feed's next transactions of `slot` (in walk order)
    pub fn append(&self, feed: u16, slot: u64, items: &[(u64, bool)]) {
        if items.is_empty() { return; }
        let mut g = self.m.lock().unwrap_or_else(|e| e.into_inner());
        g.entry((feed, slot)).or_default().extend_from_slice(items);
        let prev = self.max_slot.fetch_max(slot, Ordering::Relaxed);
        if slot > prev && g.len() > 192 { let lo = slot.saturating_sub(48); g.retain(|k, _| k.1 >= lo); }
    }
    /// up to `max` transactions after `sig8` in its slot, from the feed whose walk holds the most of them
    pub fn after(&self, slot: u64, sig8: u64, max: usize) -> Option<Vec<(u64, bool)>> {
        let g = self.m.lock().unwrap_or_else(|e| e.into_inner());
        let mut best: Option<Vec<(u64, bool)>> = None;
        for (k, v) in g.iter() {
            if k.1 != slot { continue; }
            if let Some(i) = v.iter().position(|x| x.0 == sig8) {
                let tail = &v[i + 1..(i + 1 + max).min(v.len())];
                if best.as_ref().map_or(true, |b| tail.len() > b.len()) { best = Some(tail.to_vec()); }
            }
        }
        best
    }
}
pub fn slot_order() -> &'static SlotOrder {
    static O: std::sync::LazyLock<SlotOrder> = std::sync::LazyLock::new(|| SlotOrder { m: Default::default(), max_slot: AtomicU64::new(0) });
    &O
}

/// PRE-SEND LIVE (snipe_engine --presend-live, ops/strategies/presend/LIVE.md): the executed feeds' FAILED transactions paid by
/// ONE wallet (the engine's own), by signature: their index in the block, fee and error (`rec::tx_error` text). A failed
/// transaction emits no pump event, so its arrival carries no ExecInfo; the probe reads its pre-sent attempts' results here.
/// OFF until `own_fail_watch(payer)` is called (then one 32-byte compare per failed executed transaction); bounded (the oldest
/// entries go past OWN_FAIL_MAX).
pub static OWN_FAIL_PAYER: std::sync::OnceLock<Pk> = std::sync::OnceLock::new();
#[derive(Clone, Debug, PartialEq)]
pub struct OwnFail { pub slot: u64, pub index: u64, pub fee: u64, pub err: String }
type OwnFailMap = (rustc_hash::FxHashMap<[u8; 64], OwnFail>, std::collections::VecDeque<[u8; 64]>);
static OWN_FAIL: std::sync::LazyLock<std::sync::Mutex<OwnFailMap>> = std::sync::LazyLock::new(Default::default);
pub const OWN_FAIL_MAX: usize = 20_000;
/// dip80: a SECOND watched payer (the reactive twin test's probe wallet; unset = dip79: one OnceLock read more per failed tx)
pub static OWN_FAIL_PAYER2: std::sync::OnceLock<Pk> = std::sync::OnceLock::new();
/// start recording the failed executed transactions paid by `payer`
pub fn own_fail_watch(payer: Pk) { let _ = OWN_FAIL_PAYER.set(payer); }
/// dip80: also record the failed executed transactions paid by `payer` (the twin test's wallet; the first one set stays for the process)
pub fn own_fail_watch2(payer: Pk) { let _ = OWN_FAIL_PAYER2.set(payer); }
/// a failed executed transaction (the executed feed's thread): recorded when its fee payer is the watched wallet (dip80: or the second)
#[inline]
pub fn own_fail_note(sig: &[u8], payer: Option<&[u8]>, slot: u64, index: u64, fee: u64, err: &[u8]) {
    let (p1, p2) = (OWN_FAIL_PAYER.get(), OWN_FAIL_PAYER2.get());
    if p1.is_none() && p2.is_none() { return; }
    if !(p1.is_some_and(|p| payer == Some(&p[..])) || p2.is_some_and(|p| payer == Some(&p[..]))) { return; }
    let Ok(s) = <[u8; 64]>::try_from(sig) else { return };
    let e = rec::tx_error(err);
    let mut g = OWN_FAIL.lock().unwrap_or_else(|e| e.into_inner());
    let (m, order) = &mut *g;
    if m.insert(s, OwnFail { slot, index, fee, err: e }).is_none() { order.push_back(s); }
    while order.len() > OWN_FAIL_MAX { if let Some(k) = order.pop_front() { m.remove(&k); } }
}
/// the recorded failure of `sig` (taken: a second call gets None)
pub fn own_fail_take(sig: &[u8; 64]) -> Option<OwnFail> { OWN_FAIL.lock().unwrap_or_else(|e| e.into_inner()).0.remove(sig) }

/// dip75 E5F TAP (log-only shadow arm "E5F"; OFF until `e5f_watch` hands over at least one signer: then the executed feed's thread makes
/// one relaxed load + up to E5F_SIGNERS 32-byte compares per executed OK transaction): the BLOCK INDEX of an executed OK transaction
/// paid by a watched signer, by signature. Such a transaction has no pump event when its program decides not to buy, so no ExecInfo
/// carries its index. Bounded (the oldest go past E5F_MAX); the probe takes them.
pub const E5F_SIGNERS: usize = 8;
pub const E5F_MAX: usize = 8_192;
static E5F_N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static E5F_KEYS: std::sync::LazyLock<RwLock<Vec<Pk>>> = std::sync::LazyLock::new(Default::default);
type E5fMap = (rustc_hash::FxHashMap<[u8; 64], u64>, std::collections::VecDeque<[u8; 64]>);
static E5F_IDX: std::sync::LazyLock<std::sync::Mutex<E5fMap>> = std::sync::LazyLock::new(Default::default);
/// the watched signers (at most E5F_SIGNERS; an empty list = off again)
pub fn e5f_watch(signers: &[Pk]) {
    let v: Vec<Pk> = signers.iter().copied().take(E5F_SIGNERS).collect();
    let n = v.len();
    *E5F_KEYS.write().unwrap_or_else(|e| e.into_inner()) = v;
    E5F_N.store(n, Ordering::Release);
}
#[inline]
pub fn e5f_on() -> bool { E5F_N.load(Ordering::Relaxed) != 0 }
/// an executed OK transaction (the executed feed's thread): its index kept when its fee payer is a watched signer
#[inline]
pub fn e5f_note(sig: &[u8], payer: Option<&[u8]>, index: u64) {
    if E5F_N.load(Ordering::Relaxed) == 0 { return; }
    let Some(p) = payer else { return };
    if !E5F_KEYS.read().unwrap_or_else(|e| e.into_inner()).iter().any(|k| &k[..] == p) { return; }
    let Ok(s) = <[u8; 64]>::try_from(sig) else { return };
    let mut g = E5F_IDX.lock().unwrap_or_else(|e| e.into_inner());
    let (m, order) = &mut *g;
    if m.insert(s, index).is_none() { order.push_back(s); }
    while order.len() > E5F_MAX { if let Some(k) = order.pop_front() { m.remove(&k); } }
}
/// the recorded index of `sig` (taken: a second call gets None)
pub fn e5f_take(sig: &[u8; 64]) -> Option<u64> { E5F_IDX.lock().unwrap_or_else(|e| e.into_inner()).0.remove(sig) }
/// dip78: the recorded index of `sig` WITHOUT taking it (MC2 reads a try E5F will take after it; the map stays bounded)
pub fn e5f_peek(sig: &[u8; 64]) -> Option<u64> { E5F_IDX.lock().unwrap_or_else(|e| e.into_inner()).0.get(sig).copied() }

/// dip43 A3 TRUE-BALANCE BOOK (snipe_engine --presend-live-tbal on; src/ps43_book.rs): an executed pump tx's post_token_balances (proto tag
/// 8), by signature: (mint, owner, token account, raw amount) of every non-WSOL entry. OFF until `tbal_on()` (then the executed feed's
/// thread decodes them for txs with pump events only); bounded like OWN_FAIL (the oldest go past TBAL_MAX); the probe takes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TokBal { pub mint: Pk, pub owner: Pk, pub acct: Pk, pub amount: u64 }
pub static TBAL_ON: std::sync::OnceLock<()> = std::sync::OnceLock::new();
type TbalMap = (rustc_hash::FxHashMap<[u8; 64], Vec<TokBal>>, std::collections::VecDeque<[u8; 64]>);
static TBAL: std::sync::LazyLock<std::sync::Mutex<TbalMap>> = std::sync::LazyLock::new(Default::default);
pub const TBAL_MAX: usize = 20_000;
/// turn the decoding on (once per process)
pub fn tbal_on() { let _ = TBAL_ON.set(()); }
/// the feed's side: an executed pump tx's balances (nothing unless on)
pub fn tbal_note(sig: &[u8], v: Vec<TokBal>) {
    let Ok(s) = <[u8; 64]>::try_from(sig) else { return };
    let mut g = TBAL.lock().unwrap_or_else(|e| e.into_inner());
    let (m, order) = &mut *g;
    if m.insert(s, v).is_none() { order.push_back(s); }
    while order.len() > TBAL_MAX { if let Some(k) = order.pop_front() { m.remove(&k); } }
}
/// the balances of `sig` (taken)
pub fn tbal_take(sig: &[u8; 64]) -> Option<Vec<TokBal>> {
    if TBAL_ON.get().is_none() { return None; }
    TBAL.lock().unwrap_or_else(|e| e.into_inner()).0.remove(sig)
}

/// dip118 CREW TIP TAP (off unless "crew_mode" is on: one relaxed load per executed pump tx, nothing else): what a tx paid to the collector's tip
/// accounts (the model file's list, or an address that starts with "noz"), by signature. The executed feed's ExecInfo does not carry tips; CREW's
/// inputs and fee prints need them as the study's tape had them. The main loop takes it at the tx (bounded, as TBAL); off: the map is emptied
pub static CREW_ON: AtomicBool = AtomicBool::new(false);
static CREW_TIPS: RwLock<Option<Arc<HashSet<Pk>>>> = RwLock::new(None);
type CrewMap = (rustc_hash::FxHashMap<[u8; 64], u64>, std::collections::VecDeque<[u8; 64]>);
static CREW: std::sync::LazyLock<std::sync::Mutex<CrewMap>> = std::sync::LazyLock::new(Default::default);
pub const CREW_MAX: usize = 20_000;
/// turn the tap on or off; a list replaces the tip accounts
pub fn crew_tap_set(on: bool, tips: Option<Vec<Pk>>) {
    if let Some(t) = tips { *CREW_TIPS.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(t.into_iter().collect())); }
    CREW_ON.store(on, Ordering::SeqCst);
    if !on { let mut g = CREW.lock().unwrap_or_else(|e| e.into_inner()); *g = Default::default(); }
}
#[inline]
pub fn crew_tap_is_on() -> bool { CREW_ON.load(Ordering::Relaxed) }
pub fn crew_tips() -> Option<Arc<HashSet<Pk>>> { CREW_TIPS.read().unwrap_or_else(|e| e.into_inner()).clone() }
/// the feed's side: one executed OK pump tx's tips (lamports)
pub fn crew_tip_note(sig: &[u8], tip: u64) {
    let Ok(s) = <[u8; 64]>::try_from(sig) else { return };
    let mut g = CREW.lock().unwrap_or_else(|e| e.into_inner());
    let (m, order) = &mut *g;
    if m.insert(s, tip).is_none() { order.push_back(s); }
    while order.len() > CREW_MAX { if let Some(k) = order.pop_front() { m.remove(&k); } }
}
/// the tips of `sig` (taken). None: the feed told none (the tap was off then, or the tx is older than the map holds)
pub fn crew_tip_take(sig: &[u8; 64]) -> Option<u64> {
    if !crew_tap_is_on() { return None; }
    CREW.lock().unwrap_or_else(|e| e.into_inner()).0.remove(sig)
}

/// dip77 LWR3 TAP (off unless snipe_engine's "lwr3" key turned it on: one relaxed load per executed pump tx): the tx's extras the study's
/// tape had and the executed feed's ExecInfo does not (src/lwr3.rs LwTx: the first 12 "Program data" payloads' SOL-curve rows with the
/// TradeEvent's creator / fees / the user's token balance after the tx, nev, the CU price, the tips to the collector's tip accounts), by
/// signature; the main loop takes them at the tx (bounded, as TBAL)
pub static LW3_ON: AtomicBool = AtomicBool::new(false);
static LW3_TIPS: RwLock<Option<Arc<HashSet<Pk>>>> = RwLock::new(None);
type Lw3Map = (rustc_hash::FxHashMap<[u8; 64], crate::lwr3::LwTx>, std::collections::VecDeque<[u8; 64]>);
static LW3: std::sync::LazyLock<std::sync::Mutex<Lw3Map>> = std::sync::LazyLock::new(Default::default);
pub const LW3_MAX: usize = 20_000;
/// turn the tap on; a non-empty list replaces the tip accounts (the preload's: the collector's tipmap)
pub fn lw3_on(tips: Vec<Pk>) {
    if !tips.is_empty() { *LW3_TIPS.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(tips.into_iter().collect())); }
    LW3_ON.store(true, Ordering::SeqCst);
}
#[inline]
pub fn lw3_is_on() -> bool { LW3_ON.load(Ordering::Relaxed) }
/// the tip accounts in force (None: none yet)
pub fn lw3_tips() -> Option<Arc<HashSet<Pk>>> { LW3_TIPS.read().unwrap_or_else(|e| e.into_inner()).clone() }
/// the feed's side: one executed OK pump tx's extras
pub fn lw3_note(sig: &[u8], v: crate::lwr3::LwTx) {
    let Ok(s) = <[u8; 64]>::try_from(sig) else { return };
    let mut g = LW3.lock().unwrap_or_else(|e| e.into_inner());
    let (m, order) = &mut *g;
    if m.insert(s, v).is_none() { order.push_back(s); }
    while order.len() > LW3_MAX { if let Some(k) = order.pop_front() { m.remove(&k); } }
}
/// the extras of `sig` (taken)
pub fn lw3_take(sig: &[u8; 64]) -> Option<crate::lwr3::LwTx> {
    if !lw3_is_on() { return None; }
    LW3.lock().unwrap_or_else(|e| e.into_inner()).0.remove(sig)
}

/// dip68 MC1 (off unless snipe_engine's MC1 turned it on: one load per executed create tx): each create's name / uri (its CreateEvent) and the
/// tx's first "Program log: Instruction: X" name (the collector's ixn[0]: the study's "route"), by mint; the main loop takes them at the create
pub static CMETA_ON: std::sync::OnceLock<()> = std::sync::OnceLock::new();
type CmetaMap = (rustc_hash::FxHashMap<[u8; 32], (String, String, String)>, std::collections::VecDeque<[u8; 32]>);
static CMETA: std::sync::LazyLock<std::sync::Mutex<CmetaMap>> = std::sync::LazyLock::new(Default::default);
pub fn cmeta_on() { let _ = CMETA_ON.set(()); }
/// the feed's side: a create tx's logs (nothing unless on)
pub fn cmeta_note_logs(logs: &[String]) {
    use base64::Engine as _;
    let ixn0 = logs.iter().find_map(|l| l.strip_prefix("Program log: Instruction: ")).unwrap_or("").to_string();
    let mut g = CMETA.lock().unwrap_or_else(|e| e.into_inner());
    for l in logs {
        let Some(b) = l.strip_prefix("Program data: ") else { continue };
        let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(b.trim()) else { continue };
        if raw.len() < 8 || raw[..8] != crate::dip::CREATE_EVENT_DISC { continue; }
        let mut o = 8usize;
        let mut st: Vec<String> = Vec::new();
        for _ in 0..3 {
            let Some(n) = raw.get(o..o + 4).and_then(|x| x.try_into().ok()).map(u32::from_le_bytes) else { break };
            let Some(v) = raw.get(o + 4..o + 4 + n as usize) else { break };
            st.push(String::from_utf8_lossy(v).into_owned());
            o += 4 + n as usize;
        }
        let Some(mint) = raw.get(o..o + 32).and_then(|x| <[u8; 32]>::try_from(x).ok()) else { continue };
        if st.len() < 3 { continue; }
        let (m, order) = &mut *g;
        if m.insert(mint, (st[0].clone(), st[2].clone(), ixn0.clone())).is_none() { order.push_back(mint); }
        while order.len() > 20_000 { if let Some(x) = order.pop_front() { m.remove(&x); } }
    }
}
/// the main loop's side: (name, uri, first instruction name) of a mint's create (None: off / not seen)
pub fn cmeta_take(mint: &[u8; 32]) -> Option<(String, String, String)> {
    if CMETA_ON.get().is_none() { return None; }
    CMETA.lock().unwrap_or_else(|e| e.into_inner()).0.remove(mint)
}

/// dip36 FP-NOBOT (log-only, --presend-fpnb-log on): EVERY failed executed tx whose logs name a Buy* / Sell* instruction ("Program log:
/// Instruction: <NAME>", the first such NAME in log order wins), any payer and any program, goes to the FP-NOBOT thread with its payer
/// (account_keys[0]), slot, block index and account keys (static, then the loaded ones): that thread keeps it on the first mint it
/// tracks (src/fpnb.rs Store::fail). A failed tx with neither name is dropped here. Off (the tap never set): one load per failed tx.
/// Bounded: a full channel drops (counted in FAIL_TAP_DROPPED), never blocks the feed.
#[derive(Clone, Debug)]
pub struct FailTx { pub slot: u64, pub idx: u64, pub payer: Pk, pub buy: bool, pub keys: Vec<Pk> }
pub static FAIL_TAP: std::sync::OnceLock<crossbeam_channel::Sender<FailTx>> = std::sync::OnceLock::new();
pub static FAIL_TAP_DROPPED: AtomicU64 = AtomicU64::new(0);
pub static FAIL_TAP_SENT: AtomicU64 = AtomicU64::new(0);
/// the tap's channel capacity
pub const FAIL_TAP_CAP: usize = 1 << 16;
/// turn the tap on (once per process): the receiving end
pub fn fail_tap_on() -> Option<crossbeam_channel::Receiver<FailTx>> {
    let (tx, rx) = crossbeam_channel::bounded(FAIL_TAP_CAP);
    FAIL_TAP.set(tx).ok().map(|_| rx)
}
/// the kind of a failed tx from its log lines: Some(true) BUY, Some(false) SELL, None neither
#[inline]
pub fn fail_kind(logs: &[String]) -> Option<bool> {
    for l in logs {
        let Some(n) = l.strip_prefix("Program log: Instruction: ") else { continue };
        if n.starts_with("Buy") { return Some(true); }
        if n.starts_with("Sell") { return Some(false); }
    }
    None
}
/// the feed's side of the tap (a failed executed tx): classified and sent when the tap is on
#[inline]
pub fn fail_tap_note(slot: u64, idx: u64, logs: &[String], keys: &[Vec<u8>], loaded: (&[Vec<u8>], &[Vec<u8>])) {
    let Some(tx) = FAIL_TAP.get() else { return };
    let Some(buy) = fail_kind(logs) else { return };
    let to = |k: &Vec<u8>| -> Option<Pk> { k.as_slice().try_into().ok() };
    let Some(payer) = keys.first().and_then(to) else { return };
    let keys: Vec<Pk> = keys.iter().chain(loaded.0.iter()).chain(loaded.1.iter()).filter_map(to).collect();
    match tx.try_send(FailTx { slot, idx, payer, buy, keys }) {
        Ok(()) => { FAIL_TAP_SENT.fetch_add(1, Ordering::Relaxed); }
        Err(_) => { FAIL_TAP_DROPPED.fetch_add(1, Ordering::Relaxed); }
    }
}

/// dip49 RIVAL TAP (off unless snipe_engine --presend-live-rival-gate turned it on): every failed executed tx whose error is an
/// InstructionError with a slippage-type Custom code (rugdet's `slipsg`: 6001 / 6002 / 6003 / 6024 / 6040 / 6042, any instruction), its fee
/// payer and all its account keys (the mint is one of them; the engine matches its followed tokens). Bounded: a full channel drops (counted)
pub struct RivalFail { pub slot: u64, pub payer: Pk, pub keys: Vec<Pk> }
pub static RIVAL_TAP: std::sync::OnceLock<crossbeam_channel::Sender<RivalFail>> = std::sync::OnceLock::new();
pub static RIVAL_TAP_SENT: AtomicU64 = AtomicU64::new(0);
pub static RIVAL_TAP_DROPPED: AtomicU64 = AtomicU64::new(0);
pub const SLIP_CODES: [u32; 6] = [6001, 6002, 6003, 6024, 6040, 6042];
/// the tap on (once): the receiver
pub fn rival_tap_on() -> Option<crossbeam_channel::Receiver<RivalFail>> {
    let (tx, rx) = crossbeam_channel::bounded(65_536);
    RIVAL_TAP.set(tx).ok().map(|_| rx)
}
/// the Custom code of an InstructionError (the bincode TransactionError bytes); None: another error
pub fn custom_code(b: &[u8]) -> Option<u32> {
    let u32_at = |i: usize| b.get(i..i + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap()));
    (u32_at(0) == Some(8) && u32_at(5) == Some(25)).then(|| u32_at(9)).flatten()
}
/// the feed's side: a failed executed tx (its error bytes) -> the tap when the code is a slippage one
#[inline]
pub fn rival_tap_note(slot: u64, err: &[u8], keys: &[Vec<u8>], loaded: (&[Vec<u8>], &[Vec<u8>])) {
    let Some(tx) = RIVAL_TAP.get() else { return };
    let Some(c) = custom_code(err) else { return };
    if !SLIP_CODES.contains(&c) { return; }
    let to = |k: &Vec<u8>| -> Option<Pk> { k.as_slice().try_into().ok() };
    let Some(payer) = keys.first().and_then(to) else { return };
    let keys: Vec<Pk> = keys.iter().chain(loaded.0.iter()).chain(loaded.1.iter()).filter_map(to).collect();
    match tx.try_send(RivalFail { slot, payer, keys }) {
        Ok(()) => { RIVAL_TAP_SENT.fetch_add(1, Ordering::Relaxed); }
        Err(_) => { RIVAL_TAP_DROPPED.fetch_add(1, Ordering::Relaxed); }
    }
}

/// dip90 part 3 THE GATE TAP (off until the engine's hot key "gate_tap": "on" / "ra_gate": "log" turned it on; src/gatetap.rs is the
/// pure core): an executed tx WITHOUT pump events (a failed tx with any Custom code, or a successful tx that ran no pump instruction:
/// neither reaches the engine's on_exec, and the Arrival carries neither the error code, the CU used, the logs nor the inner programs)
/// that has the SHAPE of a gate try (`gatetap::Rule::default()`: one signer, ComputeBudget limit + price, exactly one program that is
/// none of the known ones, optionally System, no named instruction, <= 4,000 CU; never a wallet or a program list) -> its slot, block
/// index, kind (noop | fail), fee payer and all its account keys (the token is one of them: the engine matches its followed tokens,
/// as the RIVAL TAP). Bounded: a full channel drops (counted), the feed never waits.
/// THE COST ON THE FEED THREAD: a tx WITH pump events (the only kind that triggers or fills) is never looked at (one branch in
/// grpc.rs: `exec.is_none()`); a tx without them pays one relaxed load while the tap is off.
pub struct GateTx { pub slot: u64, pub idx: u64, pub sig8: u64, pub kind: crate::gatetap::Kind, pub payer: Pk, pub keys: Vec<Pk> }
pub static GATE_TAP_ON: AtomicBool = AtomicBool::new(false);
static GATE_TAP: std::sync::OnceLock<(crossbeam_channel::Sender<GateTx>, crossbeam_channel::Receiver<GateTx>)> = std::sync::OnceLock::new();
/// txs without pump events looked at while the tap was on / gate tries handed to the engine / dropped on a full channel
pub static GATE_TAP_SEEN: AtomicU64 = AtomicU64::new(0);
pub static GATE_TAP_SENT: AtomicU64 = AtomicU64::new(0);
pub static GATE_TAP_DROPPED: AtomicU64 = AtomicU64::new(0);
pub const GATE_TAP_CAP: usize = 65_536;
fn gate_chan() -> &'static (crossbeam_channel::Sender<GateTx>, crossbeam_channel::Receiver<GateTx>) { GATE_TAP.get_or_init(|| crossbeam_channel::bounded(GATE_TAP_CAP)) }
/// the engine's end of the tap (the same channel for every caller)
pub fn gate_tap_rx() -> crossbeam_channel::Receiver<GateTx> { gate_chan().1.clone() }
/// the tap on / off (the engine's hot key)
pub fn gate_tap_set(on: bool) { if on { gate_chan(); } GATE_TAP_ON.store(on, Ordering::Release); }
#[inline]
pub fn gate_tap_on() -> bool { GATE_TAP_ON.load(Ordering::Relaxed) }
/// THE CHECK (pure): the tx's shape from what the feed thread holds (the decoded `Tx`: signers, the ComputeBudget values, the
/// top-level instructions, the account keys incl. the loaded ones; the meta's error bytes, CU used, log lines and the inner
/// instructions' program indices) -> the gate try, or None. A program index that cannot be resolved (an address table the feed did
/// not load) = not a gate try (never guessed).
pub fn gate_tap_check(slot: u64, idx: u64, tx: &Tx, err: Option<&[u8]>, cu: Option<u64>, logs: &[String], inner: impl Iterator<Item = u32>, rule: &crate::gatetap::Rule) -> Option<GateTx> {
    let nk = tx.keys.len();
    let (lw, lr): (&[Pk], &[Pk]) = tx.loaded.as_ref().map_or((&[], &[]), |l| (&l.0[..], &l.1[..]));
    let unresolved = std::cell::Cell::new(false);
    let acct = |i: usize| -> Option<&Pk> {
        let k = tx.keys.get(i).or_else(|| lw.get(i.wrapping_sub(nk))).or_else(|| lr.get(i.wrapping_sub(nk + lw.len())));
        if k.is_none() { unresolved.set(true); }
        k
    };
    let progs = tx.ixs.iter().map(|i| i.program as usize).chain(inner.map(|i| i as usize)).filter_map(acct);
    let s = crate::gatetap::shape_of(tx.num_signers as u32, err, cu, tx.cu_limit, tx.cu_price_micro, logs, progs)?;
    if unresolved.get() { return None; }
    let kind = crate::gatetap::classify(&s, rule)?;
    let payer = *tx.keys.first()?;
    let mut keys: Vec<Pk> = Vec::with_capacity(nk + lw.len() + lr.len());
    keys.extend_from_slice(&tx.keys); keys.extend_from_slice(lw); keys.extend_from_slice(lr);
    Some(GateTx { slot, idx, sig8: u64::from_le_bytes(tx.sig[..8].try_into().unwrap()), kind, payer, keys })
}
/// the feed's side (called for a tx without pump events while the tap is on): a gate try -> the tap
#[inline]
pub fn gate_tap_note(slot: u64, idx: u64, tx: &Tx, err: Option<&[u8]>, cu: Option<u64>, logs: &[String], inner: impl Iterator<Item = u32>) {
    GATE_TAP_SEEN.fetch_add(1, Ordering::Relaxed);
    let Some(g) = gate_tap_check(slot, idx, tx, err, cu, logs, inner, &crate::gatetap::Rule::default()) else { return };
    match gate_chan().0.try_send(g) {
        Ok(()) => { GATE_TAP_SENT.fetch_add(1, Ordering::Relaxed); }
        Err(_) => { GATE_TAP_DROPPED.fetch_add(1, Ordering::Relaxed); }
    }
}

/// dip91 THE RECORD TAP (off until the engine's rec keys turned it on; src/rectap.rs is the pure core): an executed tx whose fee payer is
/// on the daily LIST (src/rectap.rs `List`: the rivals with a good record) and which is a TRY by the tape's rule (`rectap::counted`: a
/// success in which no named instruction ran, a failed tx in which none ran, a failed pump buy; any error, any programs, any number of
/// signers) -> its slot, block index, kind, payer and every account it names (static, loaded, and the mints of its token balances: the
/// tape finds a token in those too); the engine matches its followed tokens. Bounded: a full channel drops (counted), the feed never waits.
/// THE COST ON THE FEED THREAD: off = one relaxed load per executed tx; on = a success WITH pump events (the only kind that triggers or
/// fills) is not looked at; every other tx pays one hash lookup of its payer, and only a listed payer's tx is read further.
/// Unlike the gate tap it does not judge the SHAPE: only who pays and whether it was a try.
#[derive(Clone, Debug, PartialEq)]
pub struct RecTx { pub slot: u64, pub idx: u64, pub t_rx: u64, pub kind: crate::rectap::Kind, pub payer: u64, pub keys: Vec<Pk> }
pub static REC_TAP_ON: AtomicBool = AtomicBool::new(false);
static REC_TAP: std::sync::OnceLock<(crossbeam_channel::Sender<RecTx>, crossbeam_channel::Receiver<RecTx>)> = std::sync::OnceLock::new();
/// the listed payers (wallet heads)
static REC_WALLETS: std::sync::RwLock<Option<Arc<rustc_hash::FxHashSet<u64>>>> = std::sync::RwLock::new(None);
/// executed txs looked at while the tap was on / txs of a listed payer / tries handed to the engine / dropped on a full channel / listed
/// payers' txs that came without their log lines (not counted: whether an instruction ran is not known)
pub static REC_TAP_SEEN: AtomicU64 = AtomicU64::new(0);
pub static REC_TAP_LISTED: AtomicU64 = AtomicU64::new(0);
pub static REC_TAP_SENT: AtomicU64 = AtomicU64::new(0);
pub static REC_TAP_DROPPED: AtomicU64 = AtomicU64::new(0);
pub static REC_TAP_NOLOGS: AtomicU64 = AtomicU64::new(0);
pub const REC_TAP_CAP: usize = 65_536;
fn rec_chan() -> &'static (crossbeam_channel::Sender<RecTx>, crossbeam_channel::Receiver<RecTx>) { REC_TAP.get_or_init(|| crossbeam_channel::bounded(REC_TAP_CAP)) }
/// the engine's end of the tap (the same channel for every caller)
pub fn rec_tap_rx() -> crossbeam_channel::Receiver<RecTx> { rec_chan().1.clone() }
/// the tap on with this list (None: off)
pub fn rec_tap_set(wallets: Option<Arc<rustc_hash::FxHashSet<u64>>>) {
    let on = wallets.is_some();
    if on { rec_chan(); }
    *REC_WALLETS.write().unwrap_or_else(|e| e.into_inner()) = wallets;
    REC_TAP_ON.store(on, Ordering::Release);
}
#[inline]
pub fn rec_tap_on() -> bool { REC_TAP_ON.load(Ordering::Relaxed) }
/// THE CHECK (pure): `payer` = the tx's first account key; `keys` / `loaded` its account keys; `tb` the mints of its token balances;
/// `logs` = its log lines
#[allow(clippy::too_many_arguments)]
pub fn rec_tap_check<'a>(slot: u64, idx: u64, t_rx: u64, ok: bool, logs: &[String], keys: &[Vec<u8>], loaded: (&[Vec<u8>], &[Vec<u8>]), tb: impl Iterator<Item = &'a str>) -> Option<RecTx> {
    let kind = crate::rectap::counted(ok, crate::rectap::names(logs))?;
    let to = |k: &Vec<u8>| -> Option<Pk> { k.as_slice().try_into().ok() };
    let payer = crate::rectap::head(&keys.first().and_then(to)?);
    let mut v: Vec<Pk> = Vec::with_capacity(keys.len() + loaded.0.len() + loaded.1.len() + 2);
    v.extend(keys.iter().chain(loaded.0.iter()).chain(loaded.1.iter()).filter_map(to));
    let mut last = "";
    for m in tb {
        // (the balances of one tx name one or two mints over and over)
        if m == last { continue; }
        last = m;
        if let Some(k) = bs58::decode(m).into_vec().ok().and_then(|b| <Pk>::try_from(b.as_slice()).ok()) { if !v.contains(&k) { v.push(k); } }
    }
    Some(RecTx { slot, idx, t_rx, kind, payer, keys: v })
}
/// the feed's side (called for an executed tx that is not a success with pump events, while the tap is on)
#[allow(clippy::too_many_arguments)]
#[inline]
pub fn rec_tap_note<'a>(slot: u64, idx: u64, t_rx: u64, ok: bool, no_logs: bool, logs: &[String], keys: &[Vec<u8>], loaded: (&[Vec<u8>], &[Vec<u8>]), tb: impl Iterator<Item = &'a str>) {
    REC_TAP_SEEN.fetch_add(1, Ordering::Relaxed);
    let Some(h) = keys.first().and_then(|k| k.get(..8)).map(|b| u64::from_le_bytes(b.try_into().unwrap())) else { return };
    if !REC_WALLETS.read().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|w| w.contains(&h)) { return; }
    REC_TAP_LISTED.fetch_add(1, Ordering::Relaxed);
    if no_logs { REC_TAP_NOLOGS.fetch_add(1, Ordering::Relaxed); return; }
    let Some(x) = rec_tap_check(slot, idx, t_rx, ok, logs, keys, loaded, tb) else { return };
    match rec_chan().0.try_send(x) {
        Ok(()) => { REC_TAP_SENT.fetch_add(1, Ordering::Relaxed); }
        Err(_) => { REC_TAP_DROPPED.fetch_add(1, Ordering::Relaxed); }
    }
}

/// dip100 THE TRY TAP (off until the engine's "sl1" key turned it on; one relaxed load per executed tx without pump events or failed): EVERY payer's
/// try by the tape's rule (`rectap::counted`), for the SELLER arm's second model, whose inputs count the others' tries on a coin. Only the first 8
/// bytes of every account it names go out (the tape finds a coin in the accounts and in the token balances' mints); the arm's own thread matches its
/// coins, leaves our wallets out and takes a tx that several streams carry once (slot, index). Bounded: a full channel drops (counted), the feed
/// never waits.
#[derive(Clone, Debug, PartialEq)]
pub struct TryTx { pub slot: u64, pub idx: u64, pub payer: u64, pub keys: Vec<u64> }
pub static TRY_TAP_ON: AtomicBool = AtomicBool::new(false);
static TRY_TAP: std::sync::OnceLock<(crossbeam_channel::Sender<TryTx>, crossbeam_channel::Receiver<TryTx>)> = std::sync::OnceLock::new();
/// executed txs looked at while the tap was on / tries handed over / dropped on a full channel / came without their log lines (not counted)
pub static TRY_TAP_SEEN: AtomicU64 = AtomicU64::new(0);
pub static TRY_TAP_SENT: AtomicU64 = AtomicU64::new(0);
pub static TRY_TAP_DROPPED: AtomicU64 = AtomicU64::new(0);
pub static TRY_TAP_NOLOGS: AtomicU64 = AtomicU64::new(0);
pub const TRY_TAP_CAP: usize = 65_536;
fn try_chan() -> &'static (crossbeam_channel::Sender<TryTx>, crossbeam_channel::Receiver<TryTx>) { TRY_TAP.get_or_init(|| crossbeam_channel::bounded(TRY_TAP_CAP)) }
/// the arm's end of the tap (the same channel for every caller)
pub fn try_tap_rx() -> crossbeam_channel::Receiver<TryTx> { try_chan().1.clone() }
pub fn try_tap_set(on: bool) { if on { try_chan(); } TRY_TAP_ON.store(on, Ordering::Release); }
#[inline]
pub fn try_tap_on() -> bool { TRY_TAP_ON.load(Ordering::Relaxed) }
/// dip115: THE SECOND READER of the same tries (MARKHOR 2's thread, whatever SELLER and SELLER2 do): a channel and a switch of its own; a full one is its loss alone
static TRY_TAP2_ON: AtomicBool = AtomicBool::new(false);
static TRY_TAP2: std::sync::OnceLock<(crossbeam_channel::Sender<TryTx>, crossbeam_channel::Receiver<TryTx>)> = std::sync::OnceLock::new();
pub static TRY_TAP2_DROPPED: AtomicU64 = AtomicU64::new(0);
fn try_chan2() -> &'static (crossbeam_channel::Sender<TryTx>, crossbeam_channel::Receiver<TryTx>) { TRY_TAP2.get_or_init(|| crossbeam_channel::bounded(TRY_TAP_CAP)) }
pub fn try_tap2_rx() -> crossbeam_channel::Receiver<TryTx> { try_chan2().1.clone() }
pub fn try_tap2_set(on: bool) { if on { try_chan2(); } TRY_TAP2_ON.store(on, Ordering::Release); }
/// anybody at all wants the tries (the feed threads ask this)
#[inline]
pub fn try_taps_on() -> bool { try_tap_on() || TRY_TAP2_ON.load(Ordering::Relaxed) }
/// THE CHECK (pure), the arguments as `rec_tap_check`'s
pub fn try_tap_check<'a>(slot: u64, idx: u64, ok: bool, logs: &[String], keys: &[Vec<u8>], loaded: (&[Vec<u8>], &[Vec<u8>]), tb: impl Iterator<Item = &'a str>) -> Option<TryTx> {
    crate::rectap::counted(ok, crate::rectap::names(logs))?;
    let h = |k: &Vec<u8>| -> Option<u64> { (k.len() == 32).then(|| u64::from_le_bytes(k[..8].try_into().unwrap())) };
    let payer = keys.first().and_then(h)?;
    let mut v: Vec<u64> = Vec::with_capacity(keys.len() + loaded.0.len() + loaded.1.len() + 2);
    v.extend(keys.iter().chain(loaded.0.iter()).chain(loaded.1.iter()).filter_map(h));
    let mut last = "So11111111111111111111111111111111111111112";
    for m in tb {
        // (the balances of one tx name one or two mints over and over)
        if m == last || m == "So11111111111111111111111111111111111111112" { continue; }
        last = m;
        if let Some(k) = bs58::decode(m).into_vec().ok().as_ref().and_then(h) { if !v.contains(&k) { v.push(k); } }
    }
    Some(TryTx { slot, idx, payer, keys: v })
}
/// the feed's side (called for an executed tx that is not a success with pump events, while the tap is on)
#[inline]
pub fn try_tap_note<'a>(slot: u64, idx: u64, ok: bool, no_logs: bool, logs: &[String], keys: &[Vec<u8>], loaded: (&[Vec<u8>], &[Vec<u8>]), tb: impl Iterator<Item = &'a str>) {
    TRY_TAP_SEEN.fetch_add(1, Ordering::Relaxed);
    if no_logs { TRY_TAP_NOLOGS.fetch_add(1, Ordering::Relaxed); return; }
    let Some(x) = try_tap_check(slot, idx, ok, logs, keys, loaded, tb) else { return };
    if TRY_TAP2_ON.load(Ordering::Relaxed) {
        if !try_tap_on() { if try_chan2().0.try_send(x).is_err() { TRY_TAP2_DROPPED.fetch_add(1, Ordering::Relaxed); } return; }
        if try_chan2().0.try_send(x.clone()).is_err() { TRY_TAP2_DROPPED.fetch_add(1, Ordering::Relaxed); }
    }
    match try_chan().0.try_send(x) {
        Ok(()) => { TRY_TAP_SENT.fetch_add(1, Ordering::Relaxed); }
        Err(_) => { TRY_TAP_DROPPED.fetch_add(1, Ordering::Relaxed); }
    }
}

/// dip62n HM1 TAP (off unless snipe_engine --presend-live-hm1-preload turned it on; then one `try_send` per matching executed tx, never a
/// wait): what the HOLDER MODEL arm's own thread (src/hm1.rs) needs of an executed tx and the main loop's records do not carry.
///   a SUCCESSFUL tx with pump trade / create events: its events, fee payer, CU price, every token account whose balance changed
///     (mint, owner, before, after) and every account whose lamports went UP (the tip accounts are among them)
///   a FAILED tx that is a pre-send try as the study counted them (prep.py): it invokes Lighthouse (top level or inner), or it failed
///     with pump's Custom 6002 / 6042 while invoking pump; never one whose logs name a Sell instruction. Its payer and account keys.
/// Bounded: a full channel drops (counted), the feed never blocks.
#[derive(Clone, Debug, Default)]
pub struct Hm1Tx {
    pub slot: u64, pub idx: u32, pub t_rx: u64, pub ok: bool, pub payer: Pk,
    /// the ComputeBudget price (micro-lamports per CU; None: no such instruction)
    pub cup: Option<u64>,
    pub trades: Vec<crate::dip::TradeEvent>, pub creates: Vec<crate::dip::CreateEvent>,
    /// the tx ran pump's InitializeMayhemState: its creates are Mayhem launches (their curve is moved by the agent: not followed)
    pub mayhem: bool,
    /// (mint, owner, raw amount before, after) of every non-WSOL token account whose balance changed
    pub tb: Vec<(Pk, Pk, u64, u64)>,
    /// (account, lamports gained) of every account whose balance went up
    pub sol_up: Vec<(Pk, u64)>,
    /// a failed tx: it invoked Lighthouse; its account keys (static, then the loaded ones)
    pub light: bool, pub keys: Vec<Pk>,
}
pub static HM1_TAP: std::sync::OnceLock<crossbeam_channel::Sender<Hm1Tx>> = std::sync::OnceLock::new();
pub static HM1_TAP_SENT: AtomicU64 = AtomicU64::new(0);
pub static HM1_TAP_DROPPED: AtomicU64 = AtomicU64::new(0);
pub const HM1_TAP_CAP: usize = 1 << 17;
/// the tap on (once per process): the receiver
pub fn hm1_tap_on() -> Option<crossbeam_channel::Receiver<Hm1Tx>> {
    let (tx, rx) = crossbeam_channel::bounded(HM1_TAP_CAP);
    HM1_TAP.set(tx).ok().map(|_| rx)
}
/// the feed's side: hand one record over (a full channel: dropped and counted)
#[inline]
pub fn hm1_tap_send(x: Hm1Tx) {
    let Some(tx) = HM1_TAP.get() else { return };
    match tx.try_send(x) {
        Ok(()) => { HM1_TAP_SENT.fetch_add(1, Ordering::Relaxed); }
        Err(_) => { HM1_TAP_DROPPED.fetch_add(1, Ordering::Relaxed); }
    }
}

/// The process's PoH index
pub fn poh_index() -> &'static PohIndex {
    static I: std::sync::LazyLock<PohIndex> = std::sync::LazyLock::new(PohIndex::new);
    &I
}

/// The `poh_trigger_pct` gauge (PLAN WP-08 item 2, F38): the share of attempts whose trigger has a PoH position; the
/// target is >= 90% while at least one entries or shred feed is alive. The attempt writer (WP-05, exec.rs) notes every
/// attempt ([`PohGauge::note_attempt`]); the status line's `coverage` section (engine.rs) takes [`PohGauge::status`]
pub struct PohGauge { attempts: AtomicU64, with_poh: AtomicU64, prev: std::sync::Mutex<(u64, u64)> }

/// the process's gauge
pub static POH_GAUGE: PohGauge = PohGauge::new();

/// the gauge's target, percent
pub const POH_TRIGGER_TARGET_PCT: f64 = 90.0;

/// a feed that rebuilds a PoH clock (entries and raw shred feeds), by feedhealth `kind`
pub fn poh_capable(kind: &str) -> bool { matches!(kind, "jito-entries" | "udp" | "multicast") }

impl PohGauge {
    pub const fn new() -> PohGauge { PohGauge { attempts: AtomicU64::new(0), with_poh: AtomicU64::new(0), prev: std::sync::Mutex::new((0, 0)) } }
    /// one attempt; `has_poh`: its trigger has a PoH position (the engine's map or [`poh_index`])
    pub fn note_attempt(&self, has_poh: bool) {
        self.attempts.fetch_add(1, Ordering::Relaxed);
        if has_poh { self.with_poh.fetch_add(1, Ordering::Relaxed); }
    }
    /// `{poh_trigger_pct, attempts_delta, with_poh_delta, attempts_total, with_poh_total, poh_feeds_alive_now, target_pct,
    /// target_met}` since the previous call (`poh_trigger_pct` null without attempts; `target_met` null while no
    /// PoH-capable feed is alive, i.e. connected with a message in the last 10 s)
    pub fn status(&self, feeds: &[Arc<FeedCounters>], now: u64) -> serde_json::Value {
        let (a, w) = (self.attempts.load(Ordering::Relaxed), self.with_poh.load(Ordering::Relaxed));
        let (da, dw) = { let mut p = self.prev.lock().unwrap_or_else(|e| e.into_inner()); let d = (a - p.0, w - p.1); *p = (a, w); d };
        let alive = feeds.iter().filter(|c| poh_capable(&c.kind) && c.connected.load(Ordering::Relaxed)
            && now.saturating_sub(c.last_msg_ns.load(Ordering::Relaxed)) < 10_000_000_000).count();
        let pct = (da > 0).then(|| dw as f64 * 100.0 / da as f64);
        serde_json::json!({ "poh_trigger_pct": pct, "attempts_delta": da, "with_poh_delta": dw, "attempts_total": a, "with_poh_total": w,
            "poh_feeds_alive_now": alive, "target_pct": POH_TRIGGER_TARGET_PCT, "target_met": (alive > 0).then_some(pct.map(|p| p >= POH_TRIGGER_TARGET_PCT)).flatten() })
    }
}

/// feedhealth.jsonl `kind`
fn kind_name(k: &FeedKind) -> String { serde_json::to_value(k).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_else(|| format!("{k:?}")) }

pub struct Feeds {
    pub names: Vec<String>,
    pub counters: Vec<Arc<FeedCounters>>,
    /// dip99: the gate of several executed streams (None: `start`, or fewer than two of them)
    pub merge: Option<Arc<merge::ExecMerge>>,
}

/// What `forward` records besides the events, for the state stream (WP-03): every account update to accounts.bin
/// (its `aseq` goes into the event), and the block metas' leaders (blocks.jsonl). The transaction feeds have none
#[derive(Clone, Default)]
pub struct Fwd {
    /// this is the state stream (slots.jsonl is its slots')
    pub state: bool,
    pub acct: Option<Arc<crate::rec::accounts::AcctRec>>,
    pub leaders: Option<Arc<crate::leaders::LeaderBook>>,
}

/// Start every enabled feed. Returns the feed names (index = `Arrival::feed`) and their counters. `rt` is the hot
/// runtime (gRPC feeds); raw feeds run on their own threads. `rec`: the recorder (poh, slots-feed, exec, entries
/// archives; raw feeds' sockets are followed for kernel drops). `roles`: the watched accounts (exec.jsonl v2 `watched`)
pub fn start(feeds: &[Feed], interest: Arc<Interest>, out: UnboundedSender<Event>, stop: Arc<AtomicBool>, rt: &tokio::runtime::Handle, rec: &Rec,
    roles: Option<Arc<crate::rec::accounts::Roles>>) -> anyhow::Result<Feeds> { start_with(feeds, interest, out, stop, rt, rec, roles, None) }

/// dip99: `start` for an engine that must see every executed transaction ONCE: with two or more enabled yellowstone-tx feeds each
/// transaction goes on from the stream that brings it first (merge.rs); with one it is `start`. `own`: our wallet
#[allow(clippy::too_many_arguments)]
pub fn start_merged(feeds: &[Feed], interest: Arc<Interest>, out: UnboundedSender<Event>, stop: Arc<AtomicBool>, rt: &tokio::runtime::Handle, rec: &Rec,
    roles: Option<Arc<crate::rec::accounts::Roles>>, own: Pk) -> anyhow::Result<Feeds> {
    let ex: Vec<(u16, String)> = feeds.iter().filter(|f| f.enabled).enumerate().filter(|(_, f)| f.kind == FeedKind::YellowstoneTx).map(|(i, f)| (i as u16, f.name.clone())).collect();
    if ex.len() > merge::MAX_STREAMS { anyhow::bail!("{} executed streams: at most {}", ex.len(), merge::MAX_STREAMS); }
    start_with(feeds, interest, out, stop, rt, rec, roles, merge::ExecMerge::new(ex, own).map(Arc::new))
}

#[allow(clippy::too_many_arguments)]
fn start_with(feeds: &[Feed], interest: Arc<Interest>, out: UnboundedSender<Event>, stop: Arc<AtomicBool>, rt: &tokio::runtime::Handle, rec: &Rec,
    roles: Option<Arc<crate::rec::accounts::Roles>>, merge: Option<Arc<merge::ExecMerge>>) -> anyhow::Result<Feeds> {
    let mut names = Vec::new();
    let mut counters = Vec::new();
    for f in feeds.iter().filter(|f| f.enabled) {
        let id = names.len() as u16;
        names.push(f.name.clone());
        let c = Arc::new(FeedCounters::named(&f.name, &kind_name(&f.kind)));
        c.idx.store(id, Ordering::Relaxed); // dip16 C4: the slot first-arrival table names the feed
        counters.push(c.clone());
        if f.is_raw() {
            let sock = match f.kind {
                FeedKind::Udp => udp::open_unicast(f.bind.as_deref().unwrap())?,
                _ => udp::open_multicast(f.group.as_deref().unwrap(), f.port.unwrap(), f.interface.as_deref().unwrap())?,
            };
            if let Some(port) = sock.local_addr().ok().and_then(|a| a.as_socket()).map(|a| a.port()) {
                c.udp_watched.store(true, Ordering::Relaxed);
                rec.watch_udp(port, c.udp_drops.clone());
            }
            let allowed: Vec<Ipv4Addr> = f.allowed_src.iter().filter_map(|s| s.parse().ok()).collect();
            let (interest, out, stop, c, rec) = (interest.clone(), out.clone(), stop.clone(), c.clone(), rec.clone());
            let name = f.name.clone();
            std::thread::Builder::new().name(format!("feed-{name}")).spawn(move || {
                let mut asm = shred::Assembler::new();
                asm.rec = rec;
                asm.feed = id;
                let mut done = Vec::new();
                let mut last_gc = now_ns();
                let key = |k: &Pk| interest.keys.contains(k);
                let res = udp::run(&sock, 2048, || stop.load(Ordering::Relaxed), |p| {
                    c.packets.fetch_add(1, Ordering::Relaxed);
                    if !allowed.is_empty() && !allowed.contains(&p.src) { return; }
                    let h = {
                        let tables = interest.tables.read().unwrap();
                        let table = |k: &Pk| tables.contains(k);
                        let before = asm.stats.txs;
                        let h = asm.push(p.data, p.t_ns, &mut done, &shred::Want { key: &key, table: &table });
                        c.txs.fetch_add(asm.stats.txs - before, Ordering::Relaxed);
                        h
                    };
                    if let Some(h) = h { c.seen(h.slot, p.t_ns); }
                    let t_now = if done.is_empty() { p.t_ns } else { now_ns() };
                    if t_now.saturating_sub(last_gc) > 2_000_000_000 { asm.gc(t_now); last_gc = t_now; c.copy_asm(&asm.stats, asm.version()); }
                    if done.is_empty() { return; }
                    let t_decoded = t_now;
                    for d in done.drain(..) {
                        c.forwarded.fetch_add(1, Ordering::Relaxed);
                        if out.send(Event::Tx(Arrival { feed: id, slot: d.slot, t_rx: d.t, t_decoded, executed: None, tx: d.tx, poh: None, raw: RawTx::Wire(d.raw), exec: None })).is_err() {
                            c.channel_drops.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                });
                c.connected.store(false, Ordering::Relaxed);
                if let Err(e) = res { c.errors.fetch_add(1, Ordering::Relaxed); let _ = out.send(Event::Status { feed: id, msg: format!("{name}: receive failed: {e}") }); }
            })?;
        } else {
            let (f, interest, out, stop, c, rec, roles) = (f.clone(), interest.clone(), out.clone(), stop.clone(), c.clone(), rec.clone(), roles.clone());
            let merge = merge.clone();
            rt.spawn(async move {
                let mut backoff = 500u64;
                let fwd = Fwd::default();
                let mut recent = crate::rec::exec::Recent::default();
                let mut lines = ReconnectLog::default();
                while !stop.load(Ordering::Relaxed) {
                    let clock = std::sync::Mutex::new(entries::PohClock::default());
                    let got = AtomicBool::new(false);
                    let sink = |it: grpc::Item| -> bool { got.store(true, Ordering::Relaxed); forward(id, &interest, &out, &c, Some(&clock), &rec, &fwd, it) };
                    let started = now_ns();
                    let res = grpc::feed_once(&f, &sink, &rec, &c, roles.as_ref(), &mut recent, merge.as_deref().map(|m| (m, id))).await;
                    c.connected.store(false, Ordering::Relaxed);
                    if stop.load(Ordering::Relaxed) { break; }
                    c.reconnects.fetch_add(1, Ordering::Relaxed);
                    // FT-000 (S1-11): a connection that delivered ends a run of failures (said once, if lines were left out)
                    if got.load(Ordering::Relaxed) { if let Some(l) = lines.delivered(&f.name) { let _ = out.send(Event::Status { feed: id, msg: l }); } }
                    let msg = match res { Ok(()) => "stream closed".to_string(), Err(e) => { c.errors.fetch_add(1, Ordering::Relaxed); format!("{e:#}") } };
                    // WP-20: 503 / 429 storms (counted per stream; never waits)
                    crate::alerts::note_stream_error(&f.name, &msg);
                    if let Some(l) = lines.failed(now_ns(), format!("{}: {msg}; reconnecting in {backoff} ms", f.name)) { let _ = out.send(Event::Status { feed: id, msg: l }); }
                    if now_ns() - started > 30_000_000_000 { backoff = 500; }
                    tokio::time::sleep(std::time::Duration::from_millis(backoff)).await;
                    backoff = (backoff * 2).min(10_000);
                }
            });
        }
    }
    Ok(Feeds { names, counters, merge })
}

/// gRPC item -> engine events (entries are walked here, in the feed task, not in the engine). The entries feeds' PoH
/// positions (poh.log), finished slots (slots-feed.log) and raw messages (entries-<feed>, when archived) are recorded
/// here too; for the state stream (`fwd`), every account update (accounts.bin: its `aseq` goes into the event), every
/// slot status (slots.jsonl) and block meta (blocks.jsonl)
#[allow(clippy::too_many_arguments)]
pub fn forward(id: u16, interest: &Interest, out: &UnboundedSender<Event>, c: &FeedCounters, poh: Option<&std::sync::Mutex<entries::PohClock>>, rec: &Rec, fwd: &Fwd,
    it: grpc::Item) -> bool {
    // WP-03b tap: the chain-fetch service learns the state stream's transactions (watched writes, our wallet's), confirmed
    // slots and block metas (a non-blocking try_send; a no-op without the service)
    if fwd.state { crate::chainfetch::note_state(&it); }
    let sent = |c: &FeedCounters, ok: bool| { if !ok { c.channel_drops.fetch_add(1, Ordering::Relaxed); } ok };
    match it {
        grpc::Item::Entries { slot, bytes, t } => {
            c.packets.fetch_add(1, Ordering::Relaxed);
            c.seen(slot, t);
            // the raw message (bulk class): moved into the record once it has been walked, never copied
            let archive = |bytes: Vec<u8>| if let Some(s) = rec.entries(id) {
                rec.emit_sized(s, bytes.len() as u64 + 20, Record::enc(move |o| { o.extend(slot.to_le_bytes()); o.extend(t.to_le_bytes()); o.extend((bytes.len() as u32).to_le_bytes()); o.extend_from_slice(&bytes); }));
            };
            let Some((refs, ents, last_hash)) = entries::parse_entries_poh(&bytes) else { archive(bytes); return true };
            let (pohs, first_entry) = match poh {
                Some(p) => {
                    let (pohs, done, first) = {
                        let mut clock = p.lock().unwrap();
                        let r = clock.entries_at(slot, &ents, t);
                        clock.note_last(slot, last_hash, ents.last().is_some_and(|e| e.1 == 0));
                        r
                    };
                    if let Some(d) = done {
                        // dip14 (D1): the slot's totals for the block-position clock
                        poh_index().slot_note(SlotTot { slot: d.slot, feed: id, hashes: d.hashes, ticks: d.ticks, entries: d.entries, txs: d.txs, t_first: d.t_first,
                            t_last: d.t_last, valid: d.valid });
                        // WP-03b's blockhash ring (source `entries`, PLAN WP-03b item 4): a slot followed from its first entry
                        // that ended on a tick, with whole slots' worth of ticks (64, or more for a leader whose parent is slots
                        // back), ended on its final tick, whose hash is the slot's blockhash. An entries feed does not mark a
                        // slot's last entry: it is known once the next slot starts
                        if d.valid && d.ticks > 0 && d.ticks % 64 == 0 { if let Some(h) = d.last_tick_hash { crate::chainfetch::note_entry_hash(d.slot, h, id); } }
                        // slots-feed.log v2: the eight v1 columns; the shred columns are `-` for an entries feed, and
                        // poh_complete is whether the slot was followed from its start with all 64 ticks
                        rec.emit(rec::SLOTS_FEED, Record::enc(move |o| { let _ = std::io::Write::write_fmt(o, format_args!("{id} {} {} {} {} {} {} {} - - - - {}",
                            d.slot, d.ticks, d.entries, d.txs, d.t_first, d.t_last, d.valid as u8, (d.valid && d.ticks == 64) as u8)); }));
                    }
                    (pohs, first)
                }
                None => (vec![None; ents.len()], None),
            };
            // poh.log v2: `sig8 slot ms feed entry_idx` (WP-08: the entry's index in its slot when the slot is followed
            // from its start, as the PoH position itself; `-` otherwise). One record for the message's lines (review F11:
            // one queue slot, formatted on the writer)
            if rec.is_on() {
                let lines: Vec<(u64, f64, Option<u32>)> = refs.iter().filter(|r| !r.is_vote).filter_map(|r| {
                    let ms = pohs.get(r.entry as usize).copied().flatten().and_then(|p| p.ms())?;
                    Some((u64::from_be_bytes(r.sig[..8].try_into().unwrap()), ms, first_entry.map(|f| f + r.entry)))
                }).collect();
                if !lines.is_empty() {
                    rec.emit(rec::POH, Record::enc_lines(lines.len() as u32, move |o| {
                        for (k, (sig8, ms, e)) in lines.iter().enumerate() {
                            if k > 0 { o.push(b'\n'); }
                            let _ = match e {
                                Some(e) => std::io::Write::write_fmt(o, format_args!("{sig8:016x} {slot} {ms:.3} {id} {e}")),
                                None => std::io::Write::write_fmt(o, format_args!("{sig8:016x} {slot} {ms:.3} {id} -")),
                            };
                        }
                    }));
                }
            }
            let t_decoded = now_ns();
            let tables = interest.tables.read().unwrap();
            let (key, table) = (|k: &Pk| interest.keys.contains(k), |k: &Pk| tables.contains(k));
            let mut ok = true;
            let mut positions: Vec<(u64, entries::Poh)> = Vec::new();
            // GAP: the slot's non-vote order (only when the slot is followed from its first entry)
            let order_on = ORDER_ON.load(Ordering::Relaxed) && first_entry.is_some();
            let mut order: Vec<(u64, bool)> = Vec::new();
            for r in refs {
                if r.is_vote { continue; }
                c.txs.fetch_add(1, Ordering::Relaxed);
                let raw = &bytes[r.start..r.end];
                let hit = tx::scan(raw, &key, &table).map_or(false, |s| s.hit);
                if order_on { order.push((u64::from_be_bytes(r.sig[..8].try_into().unwrap()), hit)); }
                if !hit { continue; }
                let Some((tx, n)) = tx::parse_wire(raw) else { continue };
                c.forwarded.fetch_add(1, Ordering::Relaxed);
                let poh = pohs.get(r.entry as usize).copied().flatten();
                if let Some(p) = poh { positions.push((u64::from_be_bytes(r.sig[..8].try_into().unwrap()), p)); }
                let raw = RawTx::Wire(Arc::from(&raw[..n.min(raw.len())]));
                if !sent(c, out.send(Event::Tx(Arrival { feed: id, slot, t_rx: t, t_decoded, executed: None, tx, poh, raw, exec: None })).is_ok()) { ok = false; break; }
            }
            drop(tables);
            if order_on { slot_order().append(id, slot, &order); }
            poh_index().insert_many(&positions, id, t);
            archive(bytes);
            ok
        }
        grpc::Item::Tx { slot, tx, t, executed, raw, exec } => {
            c.packets.fetch_add(1, Ordering::Relaxed);
            c.txs.fetch_add(1, Ordering::Relaxed);
            c.seen(slot, t);
            if !interest.wants(&tx) && exec.is_none() { return true; }
            c.forwarded.fetch_add(1, Ordering::Relaxed);
            sent(c, out.send(Event::Tx(Arrival { feed: id, slot, t_rx: t, t_decoded: t, executed, tx, poh: None, raw, exec })).is_ok())
        }
        grpc::Item::Account { slot, pubkey, lamports, owner, data, t, txn, write_version, is_startup, bank_id } => {
            c.packets.fetch_add(1, Ordering::Relaxed);
            c.seen(slot, t);
            // one allocation shared by the accounts.bin record and the store (WP-03 item 1)
            let data: Arc<[u8]> = Arc::from(data);
            // every update, stale ones included (the store's verdict is the journal's), with its aseq (and bank, WP-04)
            let aseq = match &fwd.acct {
                Some(a) => a.record(&crate::rec::accounts::AcctUpdate { pubkey, slot, write_version, t_recv: t, src: src::GRPC, is_startup, txn, lamports, owner, data: &data,
                    bank_id }),
                None => 0,
            };
            sent(c, out.send(Event::Account { slot, pubkey, owner, lamports, data, t, txn, write_version, is_startup, src: src::GRPC, aseq, bank_id }).is_ok())
        }
        grpc::Item::Slot { slot, status, t, parent, dead_error, bank_id } => {
            c.packets.fetch_add(1, Ordering::Relaxed);
            // the feed's newest slot (feedhealth `slot_max_now`, `slot_lag_now`) by commitment statuses only: interslot
            // ones (first-shred, created-bank) run ahead of every processed slot (review WP-03 #6). Slot 0 moves no maximum
            c.seen(if (0..=2).contains(&status) { slot } else { 0 }, t);
            // slots.jsonl (MEASUREMENT §4.17): every status of every slot, with its parent
            if rec.is_on() && fwd.state {
                let de = dead_error.clone();
                rec.emit(rec::SLOTS, Record::enc(move |o| {
                    let _ = serde_json::to_writer(o, &serde_json::json!({ "slot": slot, "status": slot_status_name(status), "parent": parent, "dead_error": de, "t": t,
                        "bank_id": bank_id }));
                }));
            }
            sent(c, out.send(Event::Slot { slot, status, t, parent, dead_error, bank_id }).is_ok())
        }
        grpc::Item::BlockMeta(b) => {
            c.packets.fetch_add(1, Ordering::Relaxed);
            c.seen(b.slot, b.t);
            // blocks.jsonl (MEASUREMENT §4.16), with the slot's leader when the LeaderBook knows it
            if rec.is_on() {
                let leader = fwd.leaders.as_ref().and_then(|l| l.leader(b.slot));
                let x = b.clone();
                rec.emit(rec::BLOCKS, Record::enc(move |o| {
                    let _ = serde_json::to_writer(o, &serde_json::json!({ "slot": x.slot, "parent_slot": x.parent_slot, "blockhash": crate::tx::b58(&x.blockhash),
                        "parent_blockhash": crate::tx::b58(&x.parent_blockhash), "block_height": x.block_height, "block_time": x.block_time,
                        "executed_tx_count": x.executed_transaction_count, "entries_count": x.entries_count, "leader": leader.map(|k| crate::tx::b58(&k)),
                        "t_recv": x.t, "src": "grpc", "bank_id": x.bank_id }));
                }));
            }
            sent(c, out.send(Event::BlockMeta(b)).is_ok())
        }
    }
}

/// slots.jsonl `status` (Yellowstone SlotStatus)
pub fn slot_status_name(s: i32) -> &'static str {
    match s { 0 => "processed", 1 => "confirmed", 2 => "finalized", 3 => "first_shred", 4 => "completed", 5 => "created_bank", 6 => "dead", _ => "unknown" }
}

/// FT-000 (S1-11): a feed's reconnect lines for run.log. A dead feed fails every 10-20 s for the whole run: in FT-000
/// constantk-prism (401) and erpc (connect timeout) wrote 276 of run.log's 725 lines. The first `FIRST` failures in a row
/// are logged, then one line every `EVERY_NS` saying how many were left out since; the first delivery after left-out
/// failures says how many there were. Every failure is still counted (feedhealth.jsonl `reconnects`, `errors`)
#[derive(Debug, Default)]
pub struct ReconnectLog { fails: u64, left_out: u64, last_line_t: u64 }

impl ReconnectLog {
    pub const FIRST: u64 = 3;
    pub const EVERY_NS: u64 = 300_000_000_000;
    /// a failure at `t` (`line`: what to log): Some(the line) when it is logged, None when it is left out (counted)
    pub fn failed(&mut self, t: u64, line: String) -> Option<String> {
        self.fails += 1;
        if self.fails > Self::FIRST && t.saturating_sub(self.last_line_t) < Self::EVERY_NS { self.left_out += 1; return None; }
        let out = match (self.fails > Self::FIRST, self.left_out) {
            (true, n) if n > 0 => format!("{line} [{} failures in a row; {n} not logged since the last line, one line every {} min]", self.fails, Self::EVERY_NS / 60_000_000_000),
            (true, _) => format!("{line} [{} failures in a row]", self.fails),
            _ => line,
        };
        self.left_out = 0;
        self.last_line_t = t;
        Some(out)
    }
    /// the stream delivered: the run of failures ends; Some(a line) when failures were left out of run.log
    pub fn delivered(&mut self, name: &str) -> Option<String> {
        let n = self.fails;
        let quiet = n > Self::FIRST;
        *self = ReconnectLog::default();
        quiet.then(|| format!("{name}: delivering again after {n} failures in a row"))
    }
}

/// The state stream's health as an engine input (journaled INPUT kind 6 `health`; PLAN-ADDENDUM I-4): `connected` true
/// right before the first message of each (re)connection, false when the stream ends or fails (with the error). The
/// engine prices nothing while the stream is down, and reads every followed account again after a reconnect
pub fn state_health(connected: bool, connects: u64, reconnects: u64, error: Option<String>) -> Event {
    let msg = error.map(|e| crate::rpc::scrub(&e));
    Event::Input { kind: InputKind::Health, data: Arc::new(serde_json::json!({ "src": "state", "connected": connected, "connects": connects, "reconnects": reconnects,
        "error": msg })) }
}

/// Start the pool-state stream (accounts + slots, and block meta when `subs` says so) on `rt` (the hot runtime). The
/// engine changes the followed accounts through `list`. `c`: its counters (feedhealth.jsonl feed `state`); `rec` and
/// `fwd`: accounts.bin, slots.jsonl and blocks.jsonl (WP-03). Each connection's first message and each end are engine
/// inputs (`state_health`, WP-04 / I-4)
#[allow(clippy::too_many_arguments)]
pub fn start_state(url: String, token: Option<String>, list: tokio::sync::watch::Receiver<Vec<crate::tx::Pk>>, subs: grpc::StateSubs, out: UnboundedSender<Event>,
    stop: Arc<AtomicBool>, rt: &tokio::runtime::Handle, c: Arc<FeedCounters>, rec: Rec, fwd: Fwd) {
    rt.spawn(async move {
        let mut backoff = 500u64;
        let interest = Interest::default();
        let mut connects = 0u64;
        let lines = std::sync::Mutex::new(ReconnectLog::default());
        while !stop.load(Ordering::Relaxed) {
            // accounts.bin MARK stream_reconnect: updates written between the two connections were not seen
            if connects > 0 { if let Some(a) = &fwd.acct { a.mark(crate::rec::accounts::MARK_STREAM_RECONNECT, &[]); } }
            connects += 1;
            let started = now_ns();
            let reconnects = c.reconnects.load(Ordering::Relaxed);
            // review F1: the slot of the first update after each (re)connect goes to run.log (the snapshot's slot is
            // there too): writes between the two are not seen until the account's next write (WP-04: the engine reads
            // every followed account again after a reconnect)
            let first = std::sync::atomic::AtomicBool::new(true);
            let sink = |it: grpc::Item| -> bool {
                if first.swap(false, Ordering::Relaxed) {
                    if let Some(l) = lines.lock().unwrap_or_else(|e| e.into_inner()).delivered("state stream") { let _ = out.send(Event::Status { feed: u16::MAX, msg: l }); }
                    let _ = out.send(state_health(true, connects, reconnects, None));
                    let (slot, what) = match &it { grpc::Item::Account { slot, .. } => (*slot, "account"), grpc::Item::Slot { slot, .. } => (*slot, "slot"), _ => (0, "other") };
                    let _ = out.send(Event::Status { feed: u16::MAX, msg: format!("state stream: first update at slot {slot} ({what}), {:.0} ms after connecting",
                        now_ns().saturating_sub(started) as f64 / 1e6) });
                }
                forward(u16::MAX, &interest, &out, &c, None, &rec, &fwd, it)
            };
            let res = grpc::accounts_once(&url, token.as_deref(), list.clone(), subs, &c, &sink).await;
            c.connected.store(false, Ordering::Relaxed);
            if stop.load(Ordering::Relaxed) { break; }
            let reconnects = c.reconnects.fetch_add(1, Ordering::Relaxed) + 1;
            let msg = match res { Ok(()) => "stream closed".to_string(), Err(e) => { c.errors.fetch_add(1, Ordering::Relaxed); format!("{e:#}") } };
            // WP-20: 503 / 429 storms (I-2, I-3: Haan's 503s; counted per stream, never waits)
            crate::alerts::note_stream_error("state", &msg);
            let _ = out.send(state_health(false, connects, reconnects, Some(msg.clone())));
            let line = lines.lock().unwrap_or_else(|e| e.into_inner()).failed(now_ns(), format!("state stream: {msg}; reconnecting in {backoff} ms"));
            if let Some(l) = line { let _ = out.send(Event::Status { feed: u16::MAX, msg: l }); }
            if now_ns() - started > 30_000_000_000 { backoff = 500; }
            tokio::time::sleep(std::time::Duration::from_millis(backoff)).await;
            backoff = (backoff * 2).min(10_000);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("arbx-feeds-{name}-{}-{}", std::process::id(), now_ns()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// a recorder for one entries feed `ent`, archived
    fn recorder(d: &std::path::Path) -> Rec {
        rec::start(rec::Opts { dir: d.to_path_buf(), run: "t".into(), producer: "p".into(), cfg: crate::config::RecordCfg { archive_feeds: vec!["ent".into()], ..Default::default() },
            feeds: vec!["ent".into()], monitor: false, echo: Some(Box::new(std::io::sink())) }).unwrap()
    }

    /// a legacy transaction with one signature of `sig` bytes
    fn legacy_tx(sig: u8) -> Vec<u8> {
        let mut t = vec![1u8];
        t.extend([sig; 64]);
        t.extend([1, 0, 1]);
        t.push(2);
        t.extend([9u8; 32]);
        t.extend([3u8; 32]);
        t.extend([7u8; 32]);
        t.push(1);
        t.push(1);
        t.push(1); t.push(0);
        t.push(3); t.extend([1, 2, 3]);
        t
    }

    /// an entries message: (num_hashes, transactions) per entry
    fn msg(ents: &[(u64, Vec<Vec<u8>>)]) -> Vec<u8> {
        let mut b = (ents.len() as u64).to_le_bytes().to_vec();
        for (h, txs) in ents {
            b.extend(h.to_le_bytes());
            b.extend([0u8; 32]);
            b.extend((txs.len() as u64).to_le_bytes());
            for t in txs { b.extend(t); }
        }
        b
    }

    /// a serialized Vec<Entry> with each entry's hash: (num_hashes, hash, transactions)
    fn msg_hashed(ents: &[(u64, [u8; 32], Vec<Vec<u8>>)]) -> Vec<u8> {
        let mut b = (ents.len() as u64).to_le_bytes().to_vec();
        for (h, hash, txs) in ents {
            b.extend(h.to_le_bytes());
            b.extend(hash);
            b.extend((txs.len() as u64).to_le_bytes());
            for t in txs { b.extend(t); }
        }
        b
    }

    /// The merge of WP-03b and WP-08 (WP-03b's hand-off): an entries feed gives the chain-fetch service's blockhash ring
    /// the hash of each slot it followed from its first entry and that ended on a tick after whole slots' worth of ticks
    /// (the slot's final tick: its blockhash; source `entries`), once the next slot starts (an entries feed does not mark
    /// a slot's last entry). Slot 30: joined midway, none. Slot 31: 64 ticks in two messages, the last 0xAB. Slot 32: 63
    /// ticks (a message lost), none. Slot 33: a transaction entry after its ticks, none. Slot 34: a leader whose parent is
    /// a slot back, 128 ticks, the last 0xCD. Slot 35 is still open when the feed stops
    #[test]
    fn an_entries_feed_gives_each_whole_slots_blockhash() {
        let (tx, _rx) = crossbeam_channel::unbounded();
        let c = FeedCounters::named("ent", "jito-entries");
        let clock = std::sync::Mutex::new(entries::PohClock::default());
        let interest = Interest { keys: Default::default(), tables: Default::default() };
        let (shared, notes) = crate::chainfetch::Shared::new(Arc::new(crate::rpc::Registry::default()));
        let ticks = |n: usize, last: [u8; 32]| -> Vec<(u64, [u8; 32], Vec<Vec<u8>>)> {
            (0..n).map(|k| (100u64, if k + 1 == n { last } else { [k as u8; 32] }, Vec::new())).collect() };
        crate::chainfetch::with_test_service(shared, || {
            let feed = |slot: u64, ents: Vec<(u64, [u8; 32], Vec<Vec<u8>>)>| {
                assert!(forward(7, &interest, &tx, &c, Some(&clock), &Rec::off(), &Fwd::default(), grpc::Item::Entries { slot, bytes: msg_hashed(&ents), t: slot }));
            };
            feed(30, ticks(10, [0x30; 32]));
            feed(31, ticks(40, [1; 32]));
            feed(31, ticks(24, [0xAB; 32]));
            feed(32, ticks(63, [0x32; 32]));
            let mut e33 = ticks(64, [0x33; 32]);
            e33.push((5, [0x99; 32], vec![legacy_tx(0x6b)]));
            feed(33, e33);
            feed(34, ticks(100, [4; 32]));
            feed(34, ticks(28, [0xCD; 32]));
            feed(35, ticks(3, [0x35; 32]));
        });
        let got: Vec<(u64, [u8; 32], u16)> = notes.try_iter().filter_map(|n| match n {
            crate::chainfetch::Note::EntryHash { slot, hash, feed, .. } => Some((slot, hash, feed)), _ => None }).collect();
        assert_eq!(got, vec![(31, [0xAB; 32], 7), (34, [0xCD; 32], 7)]);
    }

    /// review F12: what an entries feed records through the recorder: poh.log v2 (`sig8 slot ms feed entry_idx`, one
    /// record per message, a line per transaction; WP-08: the entry's index in a slot followed from its start),
    /// slots-feed.log v2 (the eight v1 columns, four `-` shred columns, poh_complete) and the raw archive in its v1 frame
    /// layout (`u64 slot | u64 t | u32 len | bytes`)
    #[test]
    fn an_entries_feed_records_poh_slots_and_its_archive() {
        let d = tmp("ent");
        let rec = recorder(&d);
        let (tx, _rx) = crossbeam_channel::unbounded();
        let c = FeedCounters::named("ent", "jito-entries");
        let clock = std::sync::Mutex::new(entries::PohClock::default());
        let interest = Interest::default();
        // slot 10 joined midway (no PoH positions); slot 11 from its start: a tick of 100 hashes, then two
        // transactions 50 hashes later (1.5 ticks: 9.375 ms)
        let m10 = msg(&[(100, vec![legacy_tx(1)])]);
        let m11 = msg(&[(100, vec![]), (50, vec![legacy_tx(0x22), legacy_tx(0x33)])]);
        let fwd = Fwd::default();
        assert!(forward(0, &interest, &tx, &c, Some(&clock), &rec, &fwd, grpc::Item::Entries { slot: 10, bytes: m10.clone(), t: 1_000 }));
        assert!(forward(0, &interest, &tx, &c, Some(&clock), &rec, &fwd, grpc::Item::Entries { slot: 11, bytes: m11.clone(), t: 2_000 }));
        rec.close();
        assert_eq!(rec::read_text(&d, "poh").unwrap(), vec!["2222222222222222 11 9.375 0 1", "3333333333333333 11 9.375 0 1"]);
        assert_eq!(rec::read_text(&d, "slots-feed").unwrap(), vec!["0 10 0 1 1 1000 1000 0 - - - - 0"]);
        let m: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(d.join("manifest.json")).unwrap()).unwrap();
        let poh = m["streams"].as_array().unwrap().iter().find(|s| s["name"] == "poh").unwrap();
        assert_eq!(poh["records_total"].as_u64(), Some(2), "one queue slot, two lines");
        let b = rec::read_files(&d, "entries-ent").unwrap().remove(0);
        let hlen = u16::from_le_bytes([b[10], b[11]]) as usize;
        let mut p = 12 + hlen;
        for (slot, t, bytes) in [(10u64, 1_000u64, &m10), (11, 2_000, &m11)] {
            assert_eq!(u64::from_le_bytes(b[p..p + 8].try_into().unwrap()), slot);
            assert_eq!(u64::from_le_bytes(b[p + 8..p + 16].try_into().unwrap()), t);
            let n = u32::from_le_bytes(b[p + 16..p + 20].try_into().unwrap()) as usize;
            assert_eq!(&b[p + 20..p + 20 + n], bytes.as_slice());
            p += 20 + n;
        }
        assert_eq!(p, b.len());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// PLAN WP-03 acceptance, the synthetic stream fixture (F12): testdata/grpc/stream.bin (SubscribeUpdate messages
    /// encoded from the vendored proto text: wallet and pool account updates, PumpSwap transactions, slots with a fork,
    /// block meta) through `forward` into a channel, then through the engine's `step`. Checks the events' fields, and
    /// the accounts.bin, journal.bin (with its aseq references), exec.jsonl v2, slots.jsonl and blocks.jsonl records
    #[test]
    fn grpc_stream_fixture_through_forward() {
        use crate::rec::accounts::{role, AcctRec, RoleOf, Roles};
        use crate::rec::journal::{self, JBody};
        use fixture::{k, sig, Proto};
        use prost::Message as _;
        let p = Proto::load();
        let msgs = fixture::stream(&p);
        // the committed file is what the generator makes (ARBX_WRITE_FIXTURES=1 rewrites it)
        let bytes = fixture::encode_file(&msgs);
        if std::env::var("ARBX_WRITE_FIXTURES").is_ok() { std::fs::write(fixture::file_path(), &bytes).unwrap(); }
        let file = std::fs::read(fixture::file_path()).expect("testdata/grpc/stream.bin (ARBX_WRITE_FIXTURES=1 cargo test --release grpc_stream_fixture)");
        assert!(file == bytes, "testdata/grpc/stream.bin is stale: regenerate it with ARBX_WRITE_FIXTURES=1");
        let msgs = fixture::decode_file(&file);
        let d = tmp("fixture");
        let rec = rec::start(rec::Opts { dir: d.clone(), run: "t".into(), producer: "p".into(), cfg: Default::default(), feeds: vec!["haan-grpc".into()], monitor: false,
            echo: Some(Box::new(std::io::sink())) }).unwrap();
        let ri = |role: u8, pool_index: u32| RoleOf { role, pool_index };
        let roles = Arc::new(Roles::new([(k(fixture::WALLET), ri(role::WALLET, u32::MAX)), (k(fixture::POOL), ri(role::POOL, 0)),
            (k(fixture::VAULT0), ri(role::VAULT, 0)), (k(fixture::VAULT1), ri(role::VAULT, 0))]));
        let acct = AcctRec::new(rec.clone(), roles.clone());
        let book = crate::leaders::LeaderBook::new(Rec::off());
        book.add_window(1_000, &[k(0x99)]);
        let fwd = Fwd { state: true, acct: Some(acct.clone()), leaders: Some(book) };
        let (out, rx) = crossbeam_channel::unbounded();
        let (cs, ct) = (FeedCounters::named("state", "state-stream"), FeedCounters::named("haan-grpc", "yellowstone-tx"));
        let interest = Interest { keys: [fixture::pumpswap()].into_iter().collect(), tables: Default::default() };
        let mut recent = crate::rec::exec::Recent::default();
        for (t, b) in &msgs {
            let m = grpc::SubscribeUpdate::decode(&b[..]).unwrap();
            if let Some(c) = &m.created_at { let ns = c.ns().unwrap(); if m.transaction.is_some() { ct.provider_lag(*t, ns) } else { cs.provider_lag(*t, ns) } }
            match m.transaction.clone() {
                Some(u) => { let it = grpc::tx_stream_item(u, *t, &rec, Some(&roles), &mut recent).unwrap(); assert!(forward(0, &interest, &out, &ct, None, &rec, &Fwd::default(), it)); }
                None => { let it = grpc::state_item(m, *t).unwrap(); assert!(forward(u16::MAX, &interest, &out, &cs, None, &rec, &fwd, it)); }
            }
        }
        let evs: Vec<Event> = rx.try_iter().collect();
        assert_eq!(evs.len(), 15);
        // the events: accounts carry write_version, is_startup, src and their aseq (0.. in arrival order); slots their
        // parent and dead error; the block meta; transactions their protobuf bytes and executed flag
        let accs: Vec<(Pk, u64, u64, bool, u8, u64, Option<[u8; 64]>)> = evs.iter().filter_map(|e| match e {
            Event::Account { pubkey, slot, write_version, is_startup, src, aseq, txn, .. } => Some((*pubkey, *slot, *write_version, *is_startup, *src, *aseq, *txn)), _ => None }).collect();
        assert_eq!(accs, vec![(k(fixture::WALLET), 1_000, 100, false, 0, 0, Some(sig(fixture::OURS))), (k(fixture::VAULT0), 1_000, 101, false, 0, 1, Some(sig(fixture::T1))),
            (k(fixture::VAULT1), 1_000, 102, false, 0, 2, Some(sig(fixture::T1))), (k(fixture::POOL), 1_000, 103, false, 0, 3, Some(sig(fixture::T1))),
            (k(fixture::VAULT0), 999, 90, false, 0, 4, Some(sig(fixture::OLD))), (k(fixture::VAULT1), 1_002, 104, true, 0, 5, Some(sig(fixture::T2)))]);
        let slots: Vec<(u64, i32, Option<u64>, Option<String>)> = evs.iter().filter_map(|e| match e {
            Event::Slot { slot, status, parent, dead_error, .. } => Some((*slot, *status, *parent, dead_error.clone())), _ => None }).collect();
        assert_eq!(slots[4], (1_001, 6, Some(1_000), Some("fork abandoned".into())));
        assert_eq!(slots.len(), 6);
        assert!(evs.iter().any(|e| matches!(e, Event::BlockMeta(b) if b.slot == 1_000 && b.block_height == Some(900))));
        let txs: Vec<&Arrival> = evs.iter().filter_map(|e| match e { Event::Tx(a) => Some(a), _ => None }).collect();
        assert_eq!((txs.len(), txs[0].executed, txs[1].executed), (2, Some(true), Some(false)));
        assert!(matches!(txs[0].raw, RawTx::Pb(_)));
        assert_eq!(txs[0].tx.loaded, Some((vec![k(fixture::LW)], vec![k(fixture::LR)])));
        let t1 = txs[0].tx.clone();
        // the engine journals them at its dequeue point. WP-04: its registry holds the fixture's PumpSwap pool (and a second
        // pool on its pair), so the pool's writes form commit groups
        let ps = |pool: u8, v0: u8, v1: u8| crate::venues::PoolMeta { venue: crate::venues::Venue::PumpSwap, pool: k(pool), t0: k(0x41), t1: *crate::venues::WSOL,
            vault0: k(v0), vault1: k(v1), t0_prog: fixture::token(), t1_prog: fixture::token(), extra: vec![k(0x41)], flag: true };
        let mut reg = crate::pools::Registry { pools: vec![ps(fixture::POOL, fixture::VAULT0, fixture::VAULT1), ps(0x64, 0x65, 0x66)], by_pool: Default::default(),
            pairs: Default::default(), seeds: Default::default(), ours: Default::default() };
        reg.by_pool.insert(k(fixture::POOL), 0);
        reg.by_pool.insert(k(0x64), 1);
        reg.pairs.insert(crate::pools::pair_key(&k(0x41), &crate::venues::WSOL), vec![0, 1]);
        let mut e = crate::engine::Engine::new_offline(Arc::new(reg), crate::store::Store::default(), crate::config::StrategyCfg::default());
        e.set_rec(rec.clone());
        let mut status = |_: &str| {};
        for (i, ev) in evs.into_iter().enumerate() { e.step(ev, fixture::T0 + 100 + i as u64, &mut status); }
        e.timers(fixture::T0 + 1_000, &mut status);
        // the timers after the stream's last message (T2's lone update, W unknown, resolves by quiescence)
        e.timers(fixture::T0 + 100_000_000, &mut status);
        assert_eq!((e.store.updates, e.store.stale_dropped), (5, 1), "one stale update refused");
        assert!(cs.provider_lag.lock().unwrap().as_mut().unwrap().pct(0.5) == 2_000_000, "2 ms provider lag");
        rec.close();
        // accounts.bin: every update, the stale one too, in aseq order, with its role, write version and txn; the
        // second update of each vault is an XOR record whose data reconstructs
        let a = crate::rec::accounts::read_dir(&d).unwrap();
        assert_eq!(a.records.iter().map(|r| r.aseq).collect::<Vec<_>>(), vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(a.records.iter().map(|r| r.role).collect::<Vec<_>>(), vec![role::WALLET, role::VAULT, role::VAULT, role::POOL, role::VAULT, role::VAULT]);
        assert_eq!(a.records.iter().map(|r| r.kind).collect::<Vec<_>>(), vec![2, 2, 2, 2, 3, 3]);
        assert_eq!((a.records[4].write_version, a.records[4].txn, a.records[4].data.clone()), (90, Some(sig(fixture::OLD)), fixture::vault_data(900_000)));
        assert_eq!((a.records[5].is_startup, a.records[5].data.clone(), a.records[3].pool_index), (true, fixture::vault_data(2_100_000), Some(0)));
        assert_eq!(a.header["schema"], serde_json::json!("arbx.accounts/2.1"));
        // journal.bin: the ACCOUNT records name those aseqs with the store's verdicts; TX_FIRST holds the protobuf
        // transaction and its loaded addresses (it decodes back to the same transaction); slots carry their parents
        let j = journal::read_dir(&d).unwrap();
        assert_eq!(j.iter().map(|r| r.seq).collect::<Vec<_>>(), (0..j.len() as u64).collect::<Vec<_>>(), "seq without holes");
        let acc: Vec<(u64, bool)> = j.iter().filter_map(|r| match r.body { JBody::Account { aseq, stale } => Some((aseq, stale)), _ => None }).collect();
        assert_eq!(acc, vec![(0, false), (1, false), (2, false), (3, false), (4, true), (5, false)]);
        let by_aseq: std::collections::HashMap<u64, &crate::rec::accounts::AcctRecord> = a.records.iter().map(|r| (r.aseq, r)).collect();
        for (q, _) in &acc { assert!(by_aseq.contains_key(q), "aseq {q} in accounts.bin"); }
        let first: Vec<&JBody> = j.iter().filter(|r| matches!(r.body, JBody::TxFirst { .. })).map(|r| &r.body).collect();
        assert_eq!(first.len(), 2);
        let JBody::TxFirst { feed, slot, t_rx, t_decoded, executed, enc, bytes, loaded, poh } = first[0].clone() else { unreachable!() };
        assert_eq!((feed, slot, enc, executed, loaded.clone()), (0, 1_000, journal::ENC_PB, Some(true), Some((vec![k(fixture::LW)], vec![k(fixture::LR)]))));
        let back = journal::arrival(feed, slot, t_rx, t_decoded, executed, enc, &bytes, &loaded, poh).unwrap();
        assert_eq!((back.tx.sig, back.tx.keys.clone(), back.tx.loaded.clone(), back.tx.cu_price_micro, back.tx.lookups.len()), (t1.sig, t1.keys.clone(), t1.loaded.clone(), Some(5_000), 1));
        let sl: Vec<(u64, Option<u64>, i32)> = j.iter().filter_map(|r| match r.body { JBody::Slot { slot, parent, status, .. } => Some((slot, parent, status)), _ => None }).collect();
        assert_eq!(sl[4], (1_001, Some(1_000), 6));
        assert!(j.iter().any(|r| matches!(r.body, JBody::BlockMeta { slot: 1_000, height: Some(900), .. })));
        assert!(j.iter().any(|r| matches!(r.body, JBody::Timer { t, .. } if t == fixture::T0 + 1_000)), "the timers' evaluation");
        assert!(j.iter().zip(j.iter().skip(1)).all(|(x, y)| x.t_engine <= y.t_engine), "engine times in order");
        // exec.jsonl v2: the PumpSwap transactions with their full meta
        let ex = rec::read_jsonl(&d, "exec").unwrap();
        assert_eq!(ex.len(), 2);
        let x = &ex[0];
        let b = |n: u8| bs58::encode(k(n)).into_string();
        assert_eq!((x["sig"].as_str(), x["slot"].as_u64(), x["idx"].as_u64(), x["src"].as_str(), x["found_by"].clone()),
            (Some(bs58::encode(sig(fixture::T1)).into_string().as_str()), Some(1_000), Some(17), Some("grpc-tx"), serde_json::json!(["tx_stream"])));
        assert_eq!((x["ok"].as_bool(), x["fee"].as_u64(), x["cu"].as_u64(), x["cost_units"].as_u64(), x["version"].as_str()), (Some(true), Some(6_000), Some(45_000), Some(61_000), Some("0")));
        assert_eq!((x["cu_limit"].as_u64(), x["cu_price_micro"].as_u64(), x["priority_fee"].as_u64(), x["n_static"].as_u64()), (Some(200_000), Some(5_000), Some(1_000), Some(7)));
        assert_eq!(x["keys"].as_array().unwrap().len(), 9, "static keys, then loaded writable, then loaded readonly");
        assert_eq!((x["keys"][7].as_str(), x["keys"][8].as_str()), (Some(b(fixture::LW).as_str()), Some(b(fixture::LR).as_str())));
        assert_eq!(x["recent_blockhash"].as_str(), Some(b(0x33).as_str()));
        assert_eq!(x["alts"], serde_json::json!([{ "table": b(fixture::ALT), "w": [3], "r": [9] }]));
        assert_eq!(x["inner"][0]["list"][0], serde_json::json!({ "p": 6, "a": [2, 0], "d": "AwkJ", "h": 2 }));
        assert_eq!(x["return_data"], serde_json::json!({ "program": bs58::encode(fixture::pumpswap()).into_string(), "data": "AQID" }));
        assert_eq!(x["logs"].as_array().unwrap().len(), 2);
        assert_eq!(x["post_tok"][0]["dec"].as_u64(), Some(6));
        assert_eq!((x["signer_sol"].as_i64(), x["signer_tok"].clone()), (Some(-6_000), serde_json::json!({ b(0x41): "500" })));
        assert_eq!(x["venues"], serde_json::json!(["pumpswap"]));
        assert_eq!(x["pools"], serde_json::json!([b(fixture::POOL)]));
        assert_eq!(x["watched"], serde_json::json!([{ "acct": b(fixture::POOL), "role": "pool", "pool": 0 }, { "acct": b(fixture::VAULT0), "role": "vault", "pool": 0 },
            { "acct": b(fixture::VAULT1), "role": "vault", "pool": 0 }]));
        // WP-08's derived fields are filled on the writer (src/classify.rs; `ours` waits for WP-05)
        assert!(x["transfers"].is_array() && x["arb_like"].is_object() && x["tip_total"].is_u64() && x["ours"].is_null(), "{x}");
        let y = &ex[1];
        assert_eq!((y["ok"].as_bool(), y["err"].as_str(), y["err_ix"].as_u64(), y["idx"].as_u64()), (Some(false), Some("ix2:custom:0x1771"), Some(2), Some(3)));
        assert!(y["logs"].is_null() && y["inner"].is_null() && y["return_data"].is_null(), "the provider omitted them: null, not empty");
        assert_eq!(y["watched"], serde_json::json!([]), "a failed transaction writes no watched account");
        // slots.jsonl and blocks.jsonl
        let s = rec::read_jsonl(&d, "slots").unwrap();
        assert_eq!(s.len(), 6);
        assert_eq!(s[4], serde_json::json!({ "slot": 1_001, "status": "dead", "parent": 1_000, "dead_error": "fork abandoned", "t": s[4]["t"], "bank_id": null }));
        assert_eq!((s[1]["status"].as_str(), s[0]["parent"].as_u64()), (Some("first_shred"), Some(999)));
        let bl = rec::read_jsonl(&d, "blocks").unwrap();
        assert_eq!((bl[0]["slot"].as_u64(), bl[0]["blockhash"].as_str(), bl[0]["leader"].as_str(), bl[0]["block_height"].as_u64()),
            (Some(1_000), Some(b(0x34).as_str()), Some(b(0x99).as_str()), Some(900)));
        assert!(bl[0]["bank_id"].is_null() && x["bank_id"].is_null(), "the fixture's provider sends no bank_id");
        // WP-04 through `forward`: T1's three writes form one group, whose write set the PumpSwap transaction stream
        // registered after the updates (authoritative: `tx-stream`), and it completed then; T2's lone write (W unknown: its
        // transaction failed, so nothing registered it) resolved by quiescence; the dead slot 1001 was abandoned
        let c = rec::read_jsonl(&d, "commits").unwrap();
        let t1 = c.iter().find(|x| x["txn"] == serde_json::json!(bs58::encode(sig(fixture::T1)).into_string())).expect("T1's group");
        assert_eq!((t1["outcome"].as_str(), t1["w_src"].as_str(), t1["w_late"].as_bool(), t1["resolved_by"].as_str(), t1["w_seen"].as_array().unwrap().len()),
            (Some("complete"), Some("tx-stream"), Some(true), Some("register"), 3));
        let t2 = c.iter().find(|x| x["txn"] == serde_json::json!(bs58::encode(sig(fixture::T2)).into_string())).expect("T2's group");
        assert_eq!((t2["outcome"].as_str(), t2["w_src"].as_str()), (Some("timeout_quiescent"), Some("unknown")));
        assert_eq!(e.counter("fork_dead_slot"), 1, "slot 1001 died");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Review WP-04 #6, PLAN WP-04 offline acceptance: the S1, S1b' and S8b sequences as synthetic protobuf streams
    /// (testdata/grpc/wp04.bin, regenerated with ARBX_WRITE_FIXTURES=1) through `grpc::state_item` / `tx_stream_item`,
    /// `forward` and the engine's `step`, with the timers after every message (an empty queue): the split route's group
    /// learns its write set from the transaction stream and completes only with B's vaults, C's evaluation in between
    /// refuses the routes through A and B (`pending_commit`); the unknown-W group resolves by quiescence and its late write
    /// is a late member; the minority fork's writes are `fork_pending` while both siblings are unconfirmed, and dropped
    /// when the other is confirmed (no `dead` status)
    #[test]
    fn grpc_wp04_sequences_through_forward() {
        use fixture::{k, sig, Proto};
        use prost::Message as _;
        let p = Proto::load();
        let bytes = fixture::encode_file(&fixture::wp04_stream(&p));
        if std::env::var("ARBX_WRITE_FIXTURES").is_ok() { std::fs::write(fixture::wp04_file_path(), &bytes).unwrap(); }
        let file = std::fs::read(fixture::wp04_file_path()).expect("testdata/grpc/wp04.bin (ARBX_WRITE_FIXTURES=1 cargo test --release grpc_wp04)");
        assert!(file == bytes, "testdata/grpc/wp04.bin is stale: regenerate it with ARBX_WRITE_FIXTURES=1");
        let d = tmp("wp04-fixture");
        let rec = rec::start(rec::Opts { dir: d.clone(), run: "t".into(), producer: "p".into(), cfg: Default::default(), feeds: vec!["haan-grpc".into()], monitor: false,
            echo: Some(Box::new(std::io::sink())) }).unwrap();
        // three PumpSwap pools on one pair, every part held at slot 1999
        let ps = |pool: u8, v0: u8, v1: u8| crate::venues::PoolMeta { venue: crate::venues::Venue::PumpSwap, pool: k(pool), t0: k(0x41), t1: *crate::venues::WSOL,
            vault0: k(v0), vault1: k(v1), t0_prog: fixture::token(), t1_prog: fixture::token(), extra: vec![k(0x41)], flag: true };
        let pools = [ps(fixture::POOL, fixture::VAULT0, fixture::VAULT1), ps(fixture::POOL_B, fixture::VAULT_B0, fixture::VAULT_B1), ps(fixture::POOL_C, fixture::VAULT_C0, fixture::VAULT_C1)];
        let mut reg = crate::pools::Registry { pools: pools.to_vec(), by_pool: Default::default(), pairs: Default::default(), seeds: Default::default(), ours: Default::default() };
        let mut store = crate::store::Store::default();
        for (i, m) in pools.iter().enumerate() {
            reg.by_pool.insert(m.pool, i);
            store.update(m.pool, Arc::from(&[8u8; 300][..]), 1_999, 1, None);
            for v in [m.vault0, m.vault1] { store.update(v, Arc::from(fixture::vault_data(1_000_000)), 1_999, 1, None); }
        }
        store.update(*crate::pools::PUMP_FEE_CONFIG, Arc::from(&[0u8; 64][..]), 1_999, 1, None);
        // a part of every PumpSwap pool since WP-16 (arbx-sizing reads its disable flags)
        store.update(*crate::pools::PUMP_GLOBAL_CONFIG, Arc::from(&[0u8; 64][..]), 1_999, 1, None);
        store.update(k(0x41), Arc::from(&[0u8; 82][..]), 1_999, 1, None);
        reg.pairs.insert(crate::pools::pair_key(&k(0x41), &crate::venues::WSOL), vec![0, 1, 2]);
        let mut e = crate::engine::Engine::new_offline(Arc::new(reg), store, crate::config::StrategyCfg { state_triggers: true, ..Default::default() });
        e.set_rec(rec.clone());
        let (out, rx) = crossbeam_channel::unbounded();
        let (cs, ct) = (FeedCounters::named("state", "state-stream"), FeedCounters::named("haan-grpc", "yellowstone-tx"));
        let interest = Interest { keys: [fixture::pumpswap()].into_iter().collect(), tables: Default::default() };
        let mut recent = crate::rec::exec::Recent::default();
        let mut status = |_: &str| {};
        for (t, b) in fixture::decode_file(&file) {
            let m = grpc::SubscribeUpdate::decode(&b[..]).unwrap();
            match m.transaction.clone() {
                Some(u) => { let it = grpc::tx_stream_item(u, t, &rec, None, &mut recent).unwrap(); assert!(forward(0, &interest, &out, &ct, None, &rec, &Fwd::default(), it)); }
                None => { let it = grpc::state_item(m, t).unwrap(); assert!(forward(u16::MAX, &interest, &out, &cs, None, &rec, &Fwd::default(), it)); }
            }
            for ev in rx.try_iter() { e.step(ev, t + 10_000, &mut status); }
            e.timers(t + 20_000, &mut status);
        }
        rec.close();
        let b58 = |n: u8| bs58::encode(sig(n)).into_string();
        let c = rec::read_jsonl(&d, "commits").unwrap();
        let group = |n: u8| c.iter().find(|x| x["txn"] == serde_json::json!(b58(n)) && x.get("outcome").is_some()).unwrap_or_else(|| panic!("{n:#x}'s group")).clone();
        // S1: T3's write set from the transaction stream (after its first two updates), complete with B's vaults
        let t3 = group(fixture::T3);
        assert_eq!((t3["outcome"].as_str(), t3["w_src"].as_str(), t3["w_late"].as_bool(), t3["resolved_by"].as_str(), t3["w_seen"].as_array().unwrap().len()),
            (Some("complete"), Some("tx-stream"), Some(true), Some("member"), 6));
        let dec = rec::read_jsonl(&d, "decisions").unwrap();
        let of = |n: u8| -> Vec<serde_json::Value> { dec.iter().filter(|x| x["trigger"]["txn"] == serde_json::json!(b58(n))).cloned().collect() };
        let u = of(fixture::U);
        assert_eq!(u.len(), 1, "C evaluated once U resolved");
        assert!(u[0]["routes"].as_array().unwrap().iter().all(|r| r["reason"] == "pending_commit"), "C's routes through A and B wait for T3: {}", u[0]);
        assert_eq!(of(fixture::T3).len(), 2, "A and B evaluated once T3 completed");
        // S1b': T4 resolved by quiescence; its write that came after is a late member
        assert_eq!(group(fixture::T4)["outcome"].as_str(), Some("timeout_quiescent"));
        assert!(c.iter().any(|x| x["txn"] == serde_json::json!(b58(fixture::T4)) && x["late"] == serde_json::json!(true)
            && x["late_members"][0]["acct"] == serde_json::json!(crate::tx::b58(&k(fixture::VAULT0)))));
        assert_eq!(e.counter("commit_late_member"), 1);
        // S8b: A written in the minority fork 2002: fork_pending while 2002 and 2003 are both unconfirmed; 2003 confirmed:
        // 2002 abandoned (no dead status), its versions dropped, A evaluated again on its canonical (slot 2001) state
        let t5 = of(fixture::T5);
        assert!(!t5.is_empty() && t5.iter().all(|x| x["routes"].as_array().unwrap().iter().filter(|r| r["buy"] == serde_json::json!(crate::tx::b58(&k(fixture::POOL)))
            || r["sell"] == serde_json::json!(crate::tx::b58(&k(fixture::POOL)))).all(|r| r["reason"] == "fork_pending")), "{t5:?}");
        assert_eq!((e.counter("fork_abandoned_slot"), e.counter("fork_dead_slot"), e.counter("fork_versions_dropped")), (1, 0, 2));
        assert_eq!((e.store.get(&k(fixture::VAULT0)).unwrap().slot, e.store.get(&k(fixture::VAULT1)).unwrap().slot), (2_001, 2_001));
        assert!(dec.iter().any(|x| x["kind"] == "fork"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// PLAN WP-08 item 2: the PoH index keeps the earliest position of a forwarded transaction per signature, by feed,
    /// for 3 minutes; an entries feed's forwarded transactions go there (the walk in `forward`)
    #[test]
    fn the_poh_index_and_an_entries_feeds_forwarded_positions() {
        let ix = PohIndex::new();
        let p = |slot: u64, h: u64| entries::Poh { slot, hashes: h, ticks: 1, hpt: 100 };
        ix.insert_many(&[(7, p(1, 150)), (8, p(1, 160))], 2, 1_000);
        ix.insert_many(&[(7, p(1, 140))], 3, 2_000);
        assert_eq!((ix.get(7), ix.get(8).map(|x| x.1), ix.get(9)), (Some((p(1, 150), 2)), Some(2), None), "the first position of a signature stays");
        ix.insert_many(&[(10, p(2, 100))], 1, 1_000 + POH_KEEP_NS);
        assert_eq!((ix.get(7), ix.get(8), ix.get(10).map(|x| x.1), ix.len()), (None, None, Some(1), 1), "kept 3 minutes");
        // through `forward`: the walked message's forwarded transactions (a watched key) are indexed with the feed id
        let (tx, _rx) = crossbeam_channel::unbounded();
        let c = FeedCounters::named("ent", "jito-entries");
        let clock = std::sync::Mutex::new(entries::PohClock::default());
        let interest = Interest { keys: [[3u8; 32]].into_iter().collect(), tables: Default::default() };
        let m = msg(&[(100, vec![])]);
        assert!(forward(6, &interest, &tx, &c, Some(&clock), &Rec::off(), &Fwd::default(), grpc::Item::Entries { slot: 20, bytes: m, t: 1 }));
        let m = msg(&[(100, vec![]), (25, vec![legacy_tx(0x6a)])]);
        assert!(forward(6, &interest, &tx, &c, Some(&clock), &Rec::off(), &Fwd::default(), grpc::Item::Entries { slot: 21, bytes: m, t: 2 }));
        let (pos, feed) = poh_index().get_sig(&[0x6a; 64]).expect("indexed");
        assert_eq!((pos.slot, pos.hashes, pos.ms(), feed), (21, 125, Some(7.8125), 6));
    }

    /// PLAN WP-08 item 2 (F38): `poh_trigger_pct` over the attempts noted since the last status line, and the target
    /// judged only while a PoH-capable feed (entries, raw shreds) is alive
    #[test]
    fn the_poh_trigger_gauge() {
        let g = PohGauge::new();
        let ent = Arc::new(FeedCounters::named("ent", "jito-entries"));
        let tx = Arc::new(FeedCounters::named("tx", "yellowstone-tx"));
        let now = 100_000_000_000;
        tx.seen(1, now);
        let s = g.status(&[ent.clone(), tx.clone()], now);
        assert_eq!((s["poh_trigger_pct"].clone(), s["poh_feeds_alive_now"].as_u64(), s["target_met"].clone()), (serde_json::Value::Null, Some(0), serde_json::Value::Null));
        for has in [true, true, true, false] { g.note_attempt(has); }
        let s = g.status(&[ent.clone(), tx.clone()], now);
        assert_eq!((s["poh_trigger_pct"].as_f64(), s["attempts_delta"].as_u64(), s["target_met"].clone()), (Some(75.0), Some(4), serde_json::Value::Null), "no PoH feed alive: not judged");
        ent.seen(1, now);
        for _ in 0..9 { g.note_attempt(true); }
        g.note_attempt(false);
        let s = g.status(&[ent.clone(), tx.clone()], now + 1_000_000_000);
        assert_eq!((s["poh_trigger_pct"].as_f64(), s["poh_feeds_alive_now"].as_u64(), s["target_met"].as_bool(), s["attempts_total"].as_u64()), (Some(90.0), Some(1), Some(true), Some(14)));
        let s = g.status(&[ent], now + 11_000_000_000);
        assert_eq!((s["attempts_delta"].as_u64(), s["poh_feeds_alive_now"].as_u64()), (Some(0), Some(0)), "silent for 10 s: not alive");
        assert!(poh_capable("udp") && poh_capable("multicast") && !poh_capable("yellowstone-deshred"));
    }

    /// review WP-03 #6: an interslot status (first-shred, created-bank: ahead of every processed slot) counts as a message
    /// of the state stream but does not move its newest slot (feedhealth `slot_max_now`, `slot_lag_now`)
    #[test]
    fn interslot_statuses_do_not_move_the_feeds_newest_slot() {
        let (out, _rx) = crossbeam_channel::unbounded();
        let c = FeedCounters::named("state", "state-stream");
        let slot = |slot: u64, status: i32, t: u64| grpc::Item::Slot { slot, status, t, parent: None, dead_error: None, bank_id: None };
        let interest = Interest::default();
        assert!(forward(u16::MAX, &interest, &out, &c, None, &Rec::off(), &Fwd::default(), slot(4_000, 0, 10)));
        assert!(forward(u16::MAX, &interest, &out, &c, None, &Rec::off(), &Fwd::default(), slot(4_003, 3, 20)));
        assert!(forward(u16::MAX, &interest, &out, &c, None, &Rec::off(), &Fwd::default(), slot(4_003, 5, 30)));
        assert_eq!((c.slot_max.load(Ordering::Relaxed), c.last_msg_ns.load(Ordering::Relaxed)), (4_000, 30));
        assert!(forward(u16::MAX, &interest, &out, &c, None, &Rec::off(), &Fwd::default(), slot(4_001, 1, 40)));
        assert_eq!(c.slot_max.load(Ordering::Relaxed), 4_001);
    }

    /// FT-000 (S1-11): a dead feed's reconnect lines. FT-000's run.log had 276 of its 725 lines from two dead feeds:
    /// constantk-prism failing every ~10 s (184 in 30 minutes) and erpc every ~20 s (92). Now the first three failures in
    /// a row are logged, then one line every 5 minutes saying how many were not; every failure is still counted
    /// (feedhealth.jsonl). A delivery after left-out failures says so once, and the next failures are logged again
    #[test]
    fn repeated_reconnect_lines_are_rate_limited() {
        let lines_of = |every_ms: u64, n: u64| -> Vec<String> {
            let mut l = ReconnectLog::default();
            (0..n).filter_map(|i| l.failed(i * every_ms * 1_000_000, format!("f: Unauthenticated #{i}; reconnecting in 10000 ms"))).collect()
        };
        let (prism, erpc) = (lines_of(10_000, 184), lines_of(20_000, 92));
        assert_eq!((prism.len(), erpc.len()), (9, 8), "{prism:#?}");
        assert!(prism[..3].iter().all(|x| !x.contains('[')), "the first three as they are");
        assert!(prism[3].ends_with("[33 failures in a row; 29 not logged since the last line, one line every 5 min]"), "{}", prism[3]);
        assert!(erpc[3].ends_with("[18 failures in a row; 14 not logged since the last line, one line every 5 min]"), "{}", erpc[3]);
        assert_eq!(prism.len() + erpc.len(), 17, "where FT-000's 30 minutes had 276 lines");
        let mut l = ReconnectLog::default();
        for i in 0..10u64 { l.failed(i * 1_000_000_000, "x".into()); }
        assert_eq!(l.delivered("prism").as_deref(), Some("prism: delivering again after 10 failures in a row"));
        assert_eq!(l.failed(20_000_000_000, "y".into()).as_deref(), Some("y"), "a new run of failures is logged from its start");
        let mut q = ReconnectLog::default();
        q.failed(0, "z".into());
        assert_eq!(q.delivered("f"), None, "nothing was left out: nothing to say");
    }

    /// dip100: the try tap takes every payer's try by the tape's rule, names every account and balance mint once, is off by default
    #[test]
    fn dip100_try_tap_feed_side() {
        let k = |b: u8| -> Vec<u8> { vec![b; 32] };
        let h = |b: u8| u64::from_le_bytes([b; 8]);
        let lg = |n: &[&str]| -> Vec<String> { n.iter().map(|x| format!("Program log: Instruction: {x}")).collect() };
        let keys = vec![k(1), k(2), k(3)];
        let none: (&[Vec<u8>], &[Vec<u8>]) = (&[], &[]);
        let chk = |ok: bool, l: &[String]| try_tap_check(9, 7, ok, l, &keys, none, std::iter::empty()).is_some();
        assert!(chk(true, &[]) && chk(false, &[]) && chk(false, &lg(&["BuyExactSolIn"])));
        assert!(!chk(true, &lg(&["Buy"])) && !chk(false, &lg(&["Sell"])) && !chk(true, &lg(&["Transfer"])));
        let (m1, m2) = (bs58::encode([3u8; 32]).into_string(), bs58::encode([8u8; 32]).into_string());
        let w = "So11111111111111111111111111111111111111112";
        let r = try_tap_check(9, 7, false, &[], &keys, (&[k(4)], &[k(5)]), [w, m1.as_str(), m1.as_str(), m2.as_str(), w, "bad key"].into_iter()).unwrap();
        assert_eq!(r, TryTx { slot: 9, idx: 7, payer: h(1), keys: vec![h(1), h(2), h(3), h(4), h(5), h(8)] });
        assert!(!try_tap_on());
        let rx = try_tap_rx();
        try_tap_set(true);
        assert!(try_tap_on());
        let c = || (TRY_TAP_SEEN.load(Ordering::Relaxed), TRY_TAP_SENT.load(Ordering::Relaxed), TRY_TAP_NOLOGS.load(Ordering::Relaxed));
        let c0 = c();
        try_tap_note(9, 7, false, false, &lg(&["Buy"]), &keys, none, std::iter::empty());
        try_tap_note(9, 8, false, true, &[], &keys, none, std::iter::empty());
        try_tap_note(9, 9, true, false, &lg(&["Sell"]), &keys, none, std::iter::empty());
        let c1 = c();
        assert_eq!((c1.0 - c0.0, c1.1 - c0.1, c1.2 - c0.2), (3, 1, 1));
        assert_eq!(rx.try_recv().unwrap().idx, 7);
        assert!(rx.try_recv().is_err());
        // THE COST on the feed thread (MEASURED here, printed with --nocapture): a try with 30 accounts and 8 token balances of 2 mints
        let big: Vec<Vec<u8>> = (0..30u8).map(k).collect();
        let tb: Vec<&str> = (0..8).map(|i| if i < 4 { m1.as_str() } else { m2.as_str() }).collect();
        let t0 = std::time::Instant::now();
        for i in 0..20_000u64 { try_tap_note(1, i, false, false, &lg(&[]), &big, none, tb.iter().copied()); let _ = rx.try_recv(); }
        eprintln!("dip100 try tap, feed thread: {:.0} ns a try (30 accounts, 2 mints in the balances; incl. the channel)", t0.elapsed().as_nanos() as f64 / 20_000.0);
        try_tap_set(false);
        assert!(!try_tap_on());
    }
    /// dip90 part 3 THE GATE TAP, the feed's side: the shape is read from the decoded tx + the meta's pieces (signers, the ComputeBudget
    /// values, the top-level AND inner programs, the error bytes, CU used, the log lines); a gate try carries its payer and ALL its
    /// account keys (static, then the loaded ones); every other tx is None; the channel is bounded and counts its drops
    #[test]
    fn dip91_rec_tap_feed_side() {
        use crate::rectap::{head, Kind};
        let (payer, mint, mint2, curve, other): (Pk, Pk, Pk, Pk, Pk) = ([0x31u8; 32], [0x71u8; 32], [0x74u8; 32], [0x72u8; 32], [0x32u8; 32]);
        let v = |k: &Pk| k.to_vec();
        let keys = vec![v(&payer), v(&curve), v(&mint)];
        let b58 = |k: &Pk| bs58::encode(k).into_string();
        let lg = |x: &[&str]| -> Vec<String> { x.iter().map(|n| format!("Program log: Instruction: {n}")).collect() };
        let none: (&[Vec<u8>], &[Vec<u8>]) = (&[], &[]);
        let chk = |ok: bool, logs: &[String]| rec_tap_check(900, 17, 5, ok, logs, &keys, none, std::iter::empty()).map(|r| r.kind);
        // the tape's three kinds; a failed sell, a success that did something: not tries
        assert_eq!((chk(true, &[]), chk(false, &[]), chk(false, &lg(&["CreateIdempotent", "Buy"])), chk(false, &lg(&["Sell"])), chk(true, &lg(&["Buy"]))), (Some(Kind::Noop), Some(Kind::Early), Some(Kind::Buy), None, None));
        // the token named only by an address-table account, or only by a token balance (once each, never doubled)
        let (m1, m2) = (b58(&mint), b58(&mint2));
        let r = rec_tap_check(900, 17, 5, false, &[], &keys[..2], (&[v(&mint)], &[]), [m2.as_str(), m2.as_str(), m1.as_str(), "not a key"].into_iter()).unwrap();
        assert_eq!((r.slot, r.idx, r.t_rx, r.kind, r.payer, r.keys), (900, 17, 5, Kind::Early, head(&payer), vec![payer, curve, mint, mint2]));
        // the tap: off by default; on: only a LISTED payer's tries go to the channel
        assert!(!rec_tap_on(), "off until the engine's keys turn it on");
        rec_tap_set(Some(Arc::new([head(&payer)].into_iter().collect())));
        assert!(rec_tap_on());
        let rx = rec_tap_rx();
        let c = || (REC_TAP_SEEN.load(Ordering::Relaxed), REC_TAP_LISTED.load(Ordering::Relaxed), REC_TAP_SENT.load(Ordering::Relaxed), REC_TAP_NOLOGS.load(Ordering::Relaxed));
        let c0 = c();
        rec_tap_note(900, 17, 5, false, false, &lg(&["Buy"]), &keys, none, std::iter::empty());
        rec_tap_note(900, 18, 5, false, false, &lg(&["Buy"]), &[v(&other), v(&mint)], none, std::iter::empty());
        rec_tap_note(900, 19, 5, false, false, &lg(&["Sell"]), &keys, none, std::iter::empty());
        rec_tap_note(900, 20, 5, false, true, &[], &keys, none, std::iter::empty());
        let c1 = c();
        assert_eq!((c1.0 - c0.0, c1.1 - c0.1, c1.2 - c0.2, c1.3 - c0.3), (4, 3, 1, 1));
        let x = rx.try_recv().expect("the try is in the channel");
        assert_eq!((x.idx, x.kind, x.payer), (17, Kind::Buy, head(&payer)));
        assert!(rx.try_recv().is_err());
        rec_tap_set(None);
        assert!(!rec_tap_on());
        // the cost per tx of an unlisted payer / of a listed one (MEASURED here, printed with --nocapture)
        rec_tap_set(Some(Arc::new((0..1_100u64).map(|i| i.wrapping_mul(0x9E37_79B9_7F4A_7C15)).chain([head(&payer)]).collect())));
        let (un, li) = (vec![v(&other), v(&mint)], keys.clone());
        let t0 = std::time::Instant::now();
        for i in 0..200_000u64 { rec_tap_note(1, i, 5, false, false, &[], &un, none, std::iter::empty()); }
        let a = t0.elapsed().as_nanos() as f64 / 200_000.0;
        let t0 = std::time::Instant::now();
        for i in 0..20_000u64 { rec_tap_note(1, i, 5, false, false, &[], &li, none, std::iter::empty()); let _ = rx.try_recv(); }
        eprintln!("dip91 rec tap, feed thread: an unlisted payer's tx {a:.0} ns, a listed payer's try {:.0} ns (3 keys; incl. the channel)", t0.elapsed().as_nanos() as f64 / 20_000.0);
        rec_tap_set(None);
    }

    #[test]
    fn dip90_gate_tap_feed_side() {
        use crate::gatetap::{Kind, Rule};
        use crate::tx::Ix;
        let (payer, gate, mint, curve, other): (Pk, Pk, Pk, Pk, Pk) = ([1u8; 32], [0x61u8; 32], [0x71u8; 32], [0x72u8; 32], [0x62u8; 32]);
        let sys: Pk = [0u8; 32];
        let pump = crate::tx::pk("6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P");
        // keys: payer, mint, curve, ComputeBudget, the gate program, System, pump (named, not invoked)
        let keys = vec![payer, mint, curve, crate::tx::COMPUTE_BUDGET, gate, sys, pump];
        let mk = |ixs: &[u8], signers: u8, cul: Option<u32>, cup: Option<u64>| {
            let mut t = Tx { keys: keys.clone(), num_signers: signers, cu_limit: cul, cu_price_micro: cup, ..Default::default() };
            t.sig[..8].copy_from_slice(&0x1122334455667788u64.to_le_bytes());
            t.ixs = ixs.iter().map(|p| Ix { program: *p, accounts: vec![0, 1, 2], data: vec![1] }).collect();
            t
        };
        let rule = Rule::default();
        let none: [u32; 0] = [];
        let ok_logs = vec!["Program ComputeBudget111111111111111111111111111111 invoke [1]".to_string(), "Program log: nothing to do".to_string()];
        // a NO-OP: one signer, limit + price, ComputeBudget x2 + the gate program, success, 1,900 CU
        let t = mk(&[3, 3, 4], 1, Some(70_000), Some(500_000));
        let g = gate_tap_check(900, 17, &t, None, Some(1_900), &ok_logs, none.iter().copied(), &rule).expect("a no-op gate try");
        assert_eq!((g.slot, g.idx, g.kind, g.payer, g.sig8, g.keys.len()), (900, 17, Kind::Noop, payer, 0x1122334455667788, 7));
        assert!(g.keys.contains(&mint) && g.keys.contains(&curve));
        // a FAILED try: InstructionError(2, Custom(6077)) (bincode: 8u32, ix u8, 25u32, code u32), with the tip transfer behind the gate
        let mut err = vec![8u8, 0, 0, 0, 2, 25, 0, 0, 0]; err.extend(6077u32.to_le_bytes());
        let t2 = mk(&[3, 3, 4, 5], 1, Some(88_000), Some(1));
        assert_eq!(gate_tap_check(901, 3, &t2, Some(&err), Some(2_400), &ok_logs, none.iter().copied(), &rule).map(|g| g.kind), Some(Kind::Fail));
        // NOT a gate try: two signers | no price instruction | the limit outside the band | too much CU | a named instruction ran |
        // a second unknown program (top level, or only INNER) | a known program invoked (pump) | a non-Custom error | a no-op with a tip
        assert!(gate_tap_check(1, 1, &mk(&[3, 3, 4], 2, Some(70_000), Some(1)), None, Some(1_900), &ok_logs, none.iter().copied(), &rule).is_none());
        assert!(gate_tap_check(1, 1, &mk(&[3, 4], 1, Some(70_000), None), None, Some(1_900), &ok_logs, none.iter().copied(), &rule).is_none());
        assert!(gate_tap_check(1, 1, &mk(&[3, 3, 4], 1, Some(200_000), Some(1)), None, Some(1_900), &ok_logs, none.iter().copied(), &rule).is_none());
        assert!(gate_tap_check(1, 1, &t, None, Some(4_001), &ok_logs, none.iter().copied(), &rule).is_none());
        let named = vec!["Program log: Instruction: Buy".to_string()];
        assert!(gate_tap_check(1, 1, &t, None, Some(1_900), &named, none.iter().copied(), &rule).is_none());
        let mut k2 = keys.clone(); k2.push(other);
        let mut t3 = mk(&[3, 3, 4, 7], 1, Some(70_000), Some(1)); t3.keys = k2.clone();
        assert!(gate_tap_check(1, 1, &t3, None, Some(1_900), &ok_logs, none.iter().copied(), &rule).is_none(), "two unknown programs at the top level");
        let mut t4 = mk(&[3, 3, 4], 1, Some(70_000), Some(1)); t4.keys = k2;
        assert!(gate_tap_check(1, 1, &t4, None, Some(1_900), &ok_logs, [7u32].iter().copied(), &rule).is_none(), "the second unknown program is an INNER instruction's");
        assert!(gate_tap_check(1, 1, &t, None, Some(1_900), &ok_logs, [6u32].iter().copied(), &rule).is_none(), "pump invoked (inner)");
        assert!(gate_tap_check(1, 1, &t, Some(&[1u8, 0, 0, 0]), Some(1_900), &ok_logs, none.iter().copied(), &rule).is_none(), "not an InstructionError(Custom)");
        assert!(gate_tap_check(1, 1, &t2, None, Some(1_900), &ok_logs, none.iter().copied(), &rule).is_none(), "a successful try with a System instruction is no no-op");
        // the gate program invoked again as an inner instruction is still ONE program; a loaded (address table) account is resolved
        assert!(gate_tap_check(1, 1, &t, None, Some(1_900), &ok_logs, [4u32].iter().copied(), &rule).is_some());
        let mut t5 = mk(&[3, 3, 4], 1, Some(70_000), Some(1)); t5.loaded = Some((vec![[0x81u8; 32]], vec![sys]));
        let g5 = gate_tap_check(1, 1, &t5, None, Some(1_900), &ok_logs, [8u32].iter().copied(), &rule);
        assert!(g5.is_none(), "index 8 = the loaded readonly account = System: a no-op carries no System instruction");
        let g5 = gate_tap_check(1, 1, &t5, Some(&err), Some(1_900), &ok_logs, [8u32].iter().copied(), &rule).expect("a failed try with an inner System instruction");
        assert_eq!((g5.kind, g5.keys.len(), g5.keys[7], g5.keys[8]), (Kind::Fail, 9, [0x81u8; 32], sys), "static keys, then the loaded writable and readonly ones");
        // a program index nobody can resolve: never guessed
        assert!(gate_tap_check(1, 1, &t, None, Some(1_900), &ok_logs, [40u32].iter().copied(), &rule).is_none());
        // the tap: off by default; on: a gate try goes to the channel (the same channel for every receiver), every other tx is only counted
        assert!(!gate_tap_on(), "off until the engine's key turns it on");
        gate_tap_set(true);
        assert!(gate_tap_on());
        let rx = gate_tap_rx();
        let (seen0, sent0) = (GATE_TAP_SEEN.load(Ordering::Relaxed), GATE_TAP_SENT.load(Ordering::Relaxed));
        gate_tap_note(900, 17, &t, None, Some(1_900), &ok_logs, none.iter().copied());
        gate_tap_note(900, 18, &t, None, Some(1_900), &named, none.iter().copied());
        assert_eq!((GATE_TAP_SEEN.load(Ordering::Relaxed) - seen0, GATE_TAP_SENT.load(Ordering::Relaxed) - sent0), (2, 1));
        let g = gate_tap_rx().try_recv().expect("the try is in the channel");
        assert_eq!((g.slot, g.idx, g.kind), (900, 17, Kind::Noop));
        assert!(rx.try_recv().is_err());
        gate_tap_set(false);
        assert!(!gate_tap_on());
    }
}
