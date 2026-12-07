// ===================================================================================================================
// dip64 MH2-R, THE ENGINE SIDE (owner OK 5 Dec 2026 "Yes, build it"; spec ~/sniper-studies/sniper-mh2plan-1205/FINDINGS.md D.ii /
// D.iii; the rule src/mh2.rs; the keys mh2ctl.rs; the docs ~/sniper-handoff/dip64/). NOTHING HERE RUNS until an MH2 key is in the
// control file: `Mh2::on_arrival` returns at its first line, no record, no line, no send (dip63 byte for byte).
//
// THE TRIGGER'S PATH (the event loop's thread, no RPC, no wait):
//   an unexecuted arrival (shreds / entries) whose fee payer is the Mayhem agent's signer -> its Mayhem instruction (mh1::parse_agent_ix)
//   SELL: the rule (mh2::decide on the token's book) -> mh2_trigger. A would-fire in probe / live FIRES at once: one separately signed
//         copy per lane of the reactive send profile "mh2_send" (the first mh2_copies lanes whose tip is <= mh2_tip_max): CU limit,
//         CU price + the copy's index, the Lighthouse slot deadline (the sell's slot + the profile's deadline_slots), the NON-idempotent
//         Token-2022 token-account create (the double-fill guard: when one copy fills, every other copy fails at it), the WSOL account,
//         pump's buy_exact_quote_in_v3 (spend, min tokens out for 0.60 x the slot-start price), the lane's tip last (reverted with a
//         failed copy). The copies are registered by signature BEFORE the writes; each is written on the FAST path's own connection
//         of its lane (fastfire::Fast::write_raw; a lane without one: its async send).
//   BUY:  a held position whose value the predicted pool leaves at or above its cost -> sell at once ("tp", src "shred";
//         mh2_exit_shred off: at the buy's execution).
// THE EXECUTED FEED: every Mayhem token's trades keep the books (the event's real SOL reserve through dip::rsol_of); the agent
//   sell's execution gives the trigger its block index; our own copies land as a FILL (our buy's TradeEvent) or FAILED (the feed's
//   failed-tx side channel: block index, fee, error -> 6042 above the limit / deadline / ata_exists / other); a held position's exit:
//   the agent buy rule at execution, the reserve guard on every trade, the slot timer, a wall-clock backstop.
// THE SELL: the engine's own sell loop (sell_until_zero_t: first send from the decision with no RPC, cached blockhash; confirmed
//   empty account; dip64's stop on 6005 / 3 failed sells) at mh2_sell_fee, with the token account's close inside the sell tx once
//   no buy copy can land any more (the fire's deadline is over), else kept open and closed right after (Cmd::Deltas' close).
// THE WALLET LEDGER (mh2::Ledger): the buy's, every sell's and the close's wallet deltas are READ FROM THE CHAIN (tx_payer) when the
//   position is done; failed copies count at their fee the moment they land. The loss cap, the fee budget and "net" are these.
// RECORDS (kind "mh2"): mh2_trigger, mh2_trigger_exec, mh2_fire, mh2_copy, mh2_fill, mh2_exit, mh2_sell_land, mh2_position,
//   mh2_unsold, mh2_paper, mh2_hour, mh2_day, mh2_status, mh2_budget, mh2_lane_probe*, run_end.mh2; the line "MH2 status:".
// ===================================================================================================================
use super::mh2ctl::{self, LaneProbe, Mode};
use super::*;
// dip66: the MH3-O arm (another wallet's executed dump) lives inside this arm: its keys mh3ctl.rs, its engine side mh3arm.rs (a child
// module: it uses this arm's books, fires, copies, positions, exits, sells and wallet deltas with its own ledger, budgets and records)
#[path = "mh3arm.rs"]
pub mod mh3arm;
use mh3arm::{arm_of, M3};
/// which arm a fire / position belongs to (dip66; mh3arm::arm_of: MH3's ids carry mh3arm::M3_BIT)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arm { Mh2, Mh3 }
use arbx::mh1 as m1;
use arbx::mh1_ix as mx;
use arbx::mh2;
use arbx::presend_live as pl;
use arbx::sendprof::{Profile, Use};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{BTreeMap, VecDeque};

/// first sightings of agent txs kept (sig -> ...)
const SEEN_MAX: usize = 4_096;
/// a fire's copies not seen this many slots after their deadline are "unseen" (their status is then asked once over RPC)
const UNSEEN_SLOTS: u64 = 3;
/// the lane probe's guard deadline: this many slots BEFORE the send slot (the guard fails on chain: the try can only fail)
pub const LP_PAST: u64 = 1_000;
/// the lane probe's spend (lamports; never spent: the try fails at its guard, and its min-out is u64::MAX)
pub const LP_SPEND: u64 = 1_000;
/// a transaction's base fee (one signature)
const BASE_FEE: u64 = 5_000;
/// --mh2-only: every other arm's sending is off in code (set once at the start; read by their send gates)
pub static MH2_ONLY: AtomicBool = AtomicBool::new(false);
#[cfg(test)]
thread_local! {
    /// the tests' own switch (this thread's: the tests run in parallel and the process's switch is every sender's)
    pub static MH2_ONLY_TEST: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}
#[inline]
pub fn mh2_only() -> bool {
    #[cfg(test)]
    if let Some(v) = MH2_ONLY_TEST.with(|c| c.get()) { return v; }
    MH2_ONLY.load(Ordering::Relaxed)
}
/// the reactive fire (fastfire::Fast::fire) writes nothing in an --mh2-only run
#[inline]
pub fn fast_fire_blocked() -> bool { mh2_only() }

/// a failed copy's fee: base + CU limit x CU price (the tip transfer reverts with it)
pub fn fail_fee(cu_limit: u32, cu_price: u64) -> u64 { BASE_FEE + cu_limit as u64 * cu_price / 1_000_000 }

// ---------------------------------------------------------------------------------------------------------------- the send recipe

/// one lane of a fire: its name, its tip (account, lamports) or none, its built path (None: the tests)
#[derive(Clone)]
pub struct LaneT { pub name: String, pub tip: Option<(Pk, u64)>, pub path: Option<Arc<send::Path>> }
/// the recipe of a fire, resolved from the reactive profile "mh2_send"
#[derive(Clone)]
pub struct Recipe { pub name: String, pub file: u64, pub cu_limit: u32, pub cu_price: u64, pub deadline_slots: u64, pub lanes: Vec<LaneT>, pub dropped: Vec<(String, &'static str)> }

/// THE RECIPE (pure but for `lookup`): the profile's lanes in its order, each with its tip (the profile's own for the lane, else the
/// lane's), a lane whose tip is above `tip_max` or that is not built left out, the first `copies` of the rest
pub fn recipe_of(p: &Profile, file: u64, copies: u32, tip_max: u64, lookup: &dyn Fn(&str) -> Option<LaneT>) -> std::result::Result<Recipe, &'static str> {
    if p.use_ != Use::Reactive { return Err("profile_not_reactive"); }
    let mut r = Recipe { name: p.name.clone(), file, cu_limit: p.cu_limit, cu_price: p.copy_price(0, 0), deadline_slots: p.deadline_slots, lanes: Vec::new(), dropped: Vec::new() };
    for l in &p.lanes {
        let Some(mut t) = lookup(&l.lane) else { r.dropped.push((l.lane.clone(), "not_built")); continue };
        if let (Some(over), Some(tip)) = (l.tip, t.tip.as_mut()) { tip.1 = over; }
        if t.tip.is_some_and(|x| x.1 > tip_max) { r.dropped.push((l.lane.clone(), "tip_over_max")); continue; }
        if r.lanes.len() < copies as usize { r.lanes.push(t); }
    }
    if r.lanes.is_empty() { return Err("no_lane"); }
    Ok(r)
}
impl Recipe {
    /// the paper's fixed costs of this recipe (lamports): a filled trip (the landing copy's fee and tip, the other copies' failed
    /// fees, the sell's fee) and a fire that does not fill (every copy's failed fee)
    pub fn costs(&self, sell_fee: u64) -> (f64, f64) {
        let n = self.lanes.len() as u64;
        let fee: u64 = (0..n).map(|i| fail_fee(self.cu_limit, self.cu_price + i)).sum();
        ((fee + self.lanes.first().and_then(|l| l.tip).map_or(0, |t| t.1) + sell_fee) as f64, fee as f64)
    }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"sp": self.name, "sp_file": format!("{:016x}", self.file), "cu_limit": self.cu_limit, "cu_price": self.cu_price, "deadline_slots": self.deadline_slots,
            "lanes": self.lanes.iter().map(|l| serde_json::json!({"lane": l.name, "tip": l.tip.map(|t| t.1)})).collect::<Vec<_>>(),
            "dropped": self.dropped.iter().map(|d| serde_json::json!([d.0, d.1])).collect::<Vec<_>>()})
    }
}

/// one signed copy
#[derive(Clone, Debug)]
pub struct CopyTx { pub lane: String, pub raw: Vec<u8>, pub sig: [u8; 64], pub cu_price: u64, pub tip: u64, pub tip_acct: Option<Pk>, pub roles: pl::Roles }

/// one copy's instructions: the pre-send try's layout on a Mayhem curve (CU limit, CU price, the slot deadline, the NON-idempotent
/// token-account create, the WSOL account, the buy, the tip last)
#[allow(clippy::too_many_arguments)]
/// dip64d: `ll` (the run's --loaded-data-limit, dip16 C1): SetLoadedAccountsDataSizeLimit as the LAST instruction, after the tip, as
/// every other arm's buy carries it (speed16::add_ll): no instruction index moves (guard 2, account create 3, buy 5, tip 6 as
/// without it), so the on-chain errors read the same. Without it the leader's ordering charges the copy for the 64 MiB default
/// (16,384 cost units against 4,096 at 16 MiB). None: the bytes of dip64c
#[allow(clippy::too_many_arguments)]
pub fn copy_ixs(user: Pk, mint: Pk, spend: u64, min_out: u64, cu_limit: u32, cu_price: u64, deadline: u64, guard: GuardEnc, tip: Option<(Pk, u64)>, ll: Option<u32>) -> (Vec<build::Ix>, pl::Roles) {
    let (mut ixs, roles) = pl::attempt_ixs(user, &mx::launch_of(mint), spend, min_out, cu_limit, cu_price, guard_ix_enc(guard, deadline), tip);
    speed16::add_ll(&mut ixs, ll);
    (ixs, roles)
}

/// THE COPIES OF ONE FIRE (pure): one separately signed transaction per lane, CU price `cu_price` + the copy's index (every copy a
/// distinct transaction even on two tipless lanes), each with its own lane's tip
#[allow(clippy::too_many_arguments)]
pub fn build_copies(user: Pk, key: &SigningKey, mint: Pk, spend: u64, min_out: u64, cu_limit: u32, cu_price: u64, deadline: u64, guard: GuardEnc, bh: [u8; 32], lanes: &[LaneT], ll: Option<u32>) -> std::result::Result<Vec<CopyTx>, String> {
    let mut out = Vec::with_capacity(lanes.len());
    for (i, l) in lanes.iter().enumerate() {
        let price = cu_price + i as u64;
        let (ixs, roles) = copy_ixs(user, mint, spend, min_out, cu_limit, price, deadline, guard, l.tip, ll);
        let raw = build::sign(&build::compile_v0(user, &ixs, bh, &[], &[])?, key);
        if raw.len() > 1232 { return Err(format!("copy {i} is {} bytes", raw.len())); }
        let mut sig = [0u8; 64]; sig.copy_from_slice(&raw[1..65]);
        out.push(CopyTx { lane: l.name.clone(), raw, sig, cu_price: price, tip: l.tip.map_or(0, |t| t.1), tip_acct: l.tip.map(|t| t.0), roles });
    }
    Ok(out)
}

/// the separate close of a token account the sell kept open: CU limit 20,000, the run's sell CU price (at most 1,000,000), the
/// Token-2022 CloseAccount (rent to the wallet). SIMULATED on mainnet (SIM.md): 1,766 CU
pub fn close_ixs(user: Pk, mint: Pk, price: u64) -> Vec<build::Ix> {
    vec![build::cu_limit_ix(20_000), build::cu_price_ix(price.min(1_000_000)), build::close_account_ix(pda::ata(&user, &mint, &pda::TOKEN_2022), user, user, *pda::TOKEN_2022)]
}

/// A LANE PROBE'S TRY (pure): a copy that CAN ONLY FAIL: its slot deadline is LP_PAST slots before `slot` (the guard fails on chain
/// before anything else runs), and its buy asks for u64::MAX tokens for LP_SPEND lamports (pump's 6042 even without the guard).
/// Fees only: base + CU limit x CU price; the tip transfer reverts with it
#[allow(clippy::too_many_arguments)]
pub fn build_lane_probe(user: Pk, key: &SigningKey, mint: Pk, cu_limit: u32, cu_price: u64, slot: u64, guard: GuardEnc, bh: [u8; 32], lane: &LaneT, ll: Option<u32>) -> std::result::Result<CopyTx, String> {
    let deadline = slot.saturating_sub(LP_PAST);
    if deadline >= slot { return Err("the lane probe needs a slot above LP_PAST".into()); }
    let (ixs, roles) = copy_ixs(user, mint, LP_SPEND, u64::MAX, cu_limit, cu_price, deadline, guard, lane.tip, ll);
    let raw = build::sign(&build::compile_v0(user, &ixs, bh, &[], &[])?, key);
    if raw.len() > 1232 { return Err(format!("the probe is {} bytes", raw.len())); }
    let mut sig = [0u8; 64]; sig.copy_from_slice(&raw[1..65]);
    Ok(CopyTx { lane: lane.name.clone(), raw, sig, cu_price, tip: lane.tip.map_or(0, |t| t.1), tip_acct: lane.tip.map(|t| t.0), roles })
}

// ---------------------------------------------------------------------------------------------------------------- state

/// an agent tx first seen before execution
#[derive(Clone, Copy, Debug)]
struct Seen { t_rx: u64, feed: u16, phase_ms: f32, id: Option<u64> }

#[derive(Clone, Debug)]
struct CopyS { lane: String, sig: [u8; 64], cu_price: u64, tip: u64, roles: pl::Roles, t_send: u64, w: &'static str,
    /// (result, slot, block index, fee, t seen): None = not seen yet
    res: Option<(String, u64, Option<u64>, u64, u64)>, emitted: bool,
    /// dip66 (MH3): buys by other wallets between the dump and this copy's landing (0 for MH2)
    buys: u32 }
/// one fire (its id = the trigger's)
struct Fire { mint: Pk, slot: u64, deadline: u64, size: u64, min_out: u64, probe: bool, cu_limit: u32, copies: Vec<CopyS>,
    /// the agent sell's execution (slot, block index)
    x: Option<(u64, u64)>, filled: bool, swept: bool, t_fire: u64,
    /// dip66 (MH3): buys by other wallets on the token since the dump while a copy is unresolved
    buys: u32 }

/// an exit decision
#[derive(Clone, Copy, Debug)]
struct Exit { why: &'static str, slot: u64, src: &'static str, t: u64 }
/// a real position
struct LPos { id: u64, mint: Pk, pos: mh2::Pos, deadline: u64, size: u64, lane: String, buy_sig: String, fee: u64, tip: u64, est_buy: i64, probe: bool, opened: Instant,
    exit: Option<Exit>, keep_ata: bool,
    /// tokens the exit's sale LEAVES in the account (0 = the whole position is sold): the sale of all of them was worth more than
    /// the pool's real SOL (mh2::sellable; on chain that sale reverts with pump's 6024)
    left: u64,
    /// the agent buy the exit answered / our sell's landing, as the executed feed showed them: (slot, block index[, SOL out])
    exit_ref: Option<(u64, u64)>, sell_land: Option<(u64, u64, u64)>,
    sells: Vec<(String, bool, u64)>, bg: bool, done: Option<&'static str> }

/// what one of our signatures is
#[derive(Clone, Copy, Debug)]
enum Own { Copy(u64, u8), Lp(u64) }

/// the chain work (queued in the tests, spawned on the runtime in a run); every answer comes back as an `Up`
#[derive(Debug)]
pub enum Cmd {
    /// `tokens`: the account's balance; `keep`: the tokens of it the sale leaves (0 = all sold)
    Sell { mint: Pk, id: u64, tokens: u64, keep: u64, land_slot: u64, keep_ata: bool, cu_price: u64, low_tip: Option<u64>, slot: u64 },
    Unsold { mint: Pk, id: u64, land_slot: u64, last_qty: (u64, bool), keep_ata: bool },
    /// the wallet deltas of a finished position's transactions; `close`: close its kept-open token account first
    Deltas { mint: Pk, id: u64, buy_sig: String, sells: Vec<(String, bool)>, close: bool },
    /// the status of a fire's copies the feed never showed, and our token account
    Sweep { fire: u64, mint: Pk, sigs: Vec<(usize, [u8; 64])> },
    Alert { level: arbx::alerts::Level, kind: &'static str, key: String, icon: &'static str, title: String, body: Vec<(String, String)> },
}
/// (wallet delta, fee, succeeded) of a transaction read from the chain
pub type TxD = Option<(i64, u64, bool)>;
/// the chain work's answers (Msg::Mh2)
pub enum Up {
    Sold { mint: Pk, id: u64, out: SellOut },
    UnsoldDone { mint: Pk, id: u64, sold: bool },
    Deltas { mint: Pk, id: u64, buy: TxD, sells: Vec<(String, TxD)>, close: Option<(String, TxD)> },
    Sweep { fire: u64, st: Vec<(usize, Option<(u64, bool)>)>, tokens: Option<u64> },
}

#[derive(Default, Clone)]
struct Hour {
    key: u64, triggers: u64, pass: u64, would: u64, fires: u64, copies: u64, landed: u64, fills: u64, same_slot: u64, hist: [u64; mh2::NH], behind: Vec<i64>, fill_hist: [u64; mh2::NH],
    paper_n: u64, paper_fill: [u64; mh2::NR], paper_pnl: [f64; mh2::NR], positions: u64, net: i64, failed_fees: u64,
}
impl Hour {
    fn json(&self) -> serde_json::Value {
        let mut b = self.behind.clone();
        let med = mh2::median(&mut b);
        serde_json::json!({"triggers": self.triggers, "pass": self.pass, "would_fire": self.would, "fires": self.fires, "copies": self.copies, "landed": self.landed, "fills": self.fills,
            "same_slot": self.same_slot, "same_slot_share": if self.landed > 0 { Some(self.same_slot as f64 / self.landed as f64) } else { None },
            "hist": mh2::HIST_NAMES.iter().zip(self.hist).map(|(n, v)| (n.to_string(), serde_json::json!(v))).collect::<serde_json::Map<_, _>>(),
            "fill_hist": mh2::HIST_NAMES.iter().zip(self.fill_hist).map(|(n, v)| (n.to_string(), serde_json::json!(v))).collect::<serde_json::Map<_, _>>(),
            "tx_behind_median": if self.behind.is_empty() { None } else { Some(med) },
            "paper": {"n": self.paper_n, "rows": mh2::ROWS.iter().enumerate().map(|(j, r)| serde_json::json!({"row": r, "fills": self.paper_fill[j], "pnl": self.paper_pnl[j]})).collect::<Vec<_>>()},
            "positions": self.positions, "net": self.net, "net_sol": self.net as f64 / 1e9, "failed_fees": self.failed_fees})
    }
}

#[derive(Default)]
struct Stats {
    shreds: u64, sells_seen: u64, triggers: u64, pass: u64, would: u64, exec_only: u64, trig_exec: u64, lead_ms_sum: f64,
    /// agent txs seen before execution whose lookup tables the feed had not resolved (their accounts are unknown: not parsed)
    unresolved: u64,
    fires: u64, copies: u64, landed: u64, fills: u64, unseen: u64, dropped: u64, results: BTreeMap<String, u64>, per_lane: BTreeMap<String, [u64; 4]>,
    skips: BTreeMap<&'static str, u64>, not_sent: BTreeMap<&'static str, u64>, exits: BTreeMap<&'static str, u64>, reserve_skips: u64, reserve_exits: u64,
    closed: u64, unsold: u64, graduated: u64, positions_net: i64, wins: u64, rpc_fills: u64,
}

/// the lane probe's run
struct Lp { cfg: LaneProbe, lanes: Vec<LaneT>, sent: Vec<u32>, next: usize, last_ns: u64, fees: u64, n_sent: u64, n_landed: u64, seq: u64,
    open: FxHashMap<u64, LpTry>, cells: Vec<LpCell>, started: u64 }
#[derive(Clone)]
struct LpTry { cell: usize, sig: [u8; 64], t_send: u64, slot: u64, agent8: u64, cu_price: u64 }
#[derive(Default, Clone)]
struct LpCell { landed: u64, same_slot: u64, behind: Vec<i64>, ms: Vec<f64>, fees: u64, results: BTreeMap<String, u64>, by_client: BTreeMap<String, [u64; 2]> }

/// the arm
pub struct Mh2 {
    pub ctl: mh2ctl::State,
    pub core: mh2::Core,
    user: Pk, key: Arc<SigningKey>, rpc: Option<Arc<rpc::Rpc>>, path: Option<Arc<send::Path>>, log: Option<Arc<DipLog>>, mtx: Option<tokio::sync::mpsc::UnboundedSender<Msg>>,
    /// the verified on-chain slot guard's encoding (None: the run has none: nothing can fire)
    pub guard: Option<GuardEnc>,
    agent_signer: Pk, agent_user: Pk, program: Pk,
    seen: FxHashMap<[u8; 64], Seen>, seen_q: VecDeque<[u8; 64]>, slot_first: (u64, u64), exec_slot: u64, shred_slot: u64,
    fires: FxHashMap<u64, Fire>, by_sig: FxHashMap<[u8; 64], Own>, inflight: FxHashMap<Pk, u64>,
    pos: FxHashMap<Pk, LPos>,
    /// mints we left a bag on (graduated / unsold): never fired on again (their token account exists: every copy would fail)
    bags: FxHashSet<Pk>, my_mints: FxHashSet<Pk>,
    fps: mh2::Bucket, pub led: mh2::Ledger, fills: u64, probe_fees: u64, sell_failed_max: u32,
    st: Stats, hour: Hour, tot: Hour, started: bool, preload_done: Option<String>, last_recipe_err: Option<&'static str>,
    /// the agent txs' executions (sig8 -> slot, block index): the lane probe's reference
    agent_exec: FxHashMap<u64, (u64, u64)>, agent_exec_q: VecDeque<u64>,
    lp: Option<Lp>, lp_done: u64,
    #[cfg(test)]
    lp_sigs: FxHashSet<[u8; 64]>,
    /// the tests: the chain work and the writes are queued here instead of being done; a recipe of their own
    pub q: Option<Vec<Cmd>>, pub sent: Vec<(String, Vec<u8>)>, pub recs: Vec<serde_json::Value>, pub lines: Vec<String>, pub test_recipe: Option<Recipe>, pub test_bh: Option<[u8; 32]>,
    /// no new fire (the run is stopping)
    pub stop_new: bool,
    /// dip64d: the loaded-accounts data limit every copy and lane-probe try carries (the run's --loaded-data-limit; None: none)
    pub ll: Option<u32>,
    /// dip66: the MH3-O arm (silent until "mh3" first leaves off)
    pub m3: M3,
}

fn sig8(sig: &[u8; 64]) -> u64 { u64::from_be_bytes(sig[..8].try_into().unwrap()) }
fn s58(sig: &[u8; 64]) -> String { bs58::encode(sig).into_string() }
fn solf(l: i64) -> f64 { l as f64 / 1e9 }
fn map_json<V: serde::Serialize>(m: &BTreeMap<&'static str, V>) -> serde_json::Value { serde_json::to_value(m).unwrap_or_default() }

impl Mh2 {
    /// `can_send`: the run sends (--live); `cap`: --max-sol (lamports); `ctl`: the control file
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(can_send: bool, cap: u64, user: Pk, key: Arc<SigningKey>, rpc: Option<Arc<rpc::Rpc>>, path: Option<Arc<send::Path>>, log: Option<Arc<DipLog>>, mtx: Option<tokio::sync::mpsc::UnboundedSender<Msg>>,
               guard: Option<GuardEnc>, ctl: Option<String>) -> Mh2 {
        let k = |s: &str| m1::pk(s).expect("a constant key");
        let m3 = M3::new(can_send && guard.is_some(), cap, ctl.clone());
        Mh2 { ctl: mh2ctl::State::new(can_send && guard.is_some(), cap, ctl), core: mh2::Core::new(mh2::Params::V1), user, key, rpc, path, log, mtx, guard,
            agent_signer: k(m1::AGENT_SIGNER), agent_user: k(m1::AGENT_USER), program: k(m1::MAYHEM_PROGRAM), seen: FxHashMap::default(), seen_q: VecDeque::new(), slot_first: (0, 0), exec_slot: 0, shred_slot: 0,
            fires: FxHashMap::default(), by_sig: FxHashMap::default(), inflight: FxHashMap::default(), pos: FxHashMap::default(), bags: FxHashSet::default(), my_mints: FxHashSet::default(),
            fps: mh2::Bucket::new(mh2ctl::FPS_DEF), led: mh2::Ledger::default(), fills: 0, probe_fees: 0, sell_failed_max: 0, st: Stats::default(), hour: Hour::default(), tot: Hour::default(),
            started: false, preload_done: None, last_recipe_err: None, agent_exec: FxHashMap::default(), agent_exec_q: VecDeque::new(), lp: None, lp_done: 0,
            #[cfg(test)]
            lp_sigs: FxHashSet::default(),
            q: None, sent: Vec::new(), recs: Vec::new(), lines: Vec::new(), test_recipe: None, test_bh: None, stop_new: false,
            // dip64d: the run's --loaded-data-limit (checked on chain at the start: speed16::ll_setup), read once
            ll: speed16::loaded_limit(), m3 }
    }
    /// what the copies and the lane-probe tries carry as their loaded-accounts data limit (None: the 64 MiB default)
    pub fn loaded_limit(&self) -> Option<u32> { self.ll }
    fn ll_text(&self) -> String {
        match self.ll { Some(b) => format!("loaded-data limit {b} B ({} cost units; every copy and probe try carries SetLoadedAccountsDataSizeLimit last)", speed16::ll_cost(b as u64)),
            None => "loaded-data limit NONE (the 64 MiB default: 16,384 cost units in the leader's ordering; start with --loaded-data-limit 16777216)".to_string() }
    }
    /// the tests' arm: nothing is sent or spawned (queued in `q` / `sent`), records and lines kept
    #[cfg(test)]
    pub fn test(cap: u64, user: Pk, key: Arc<SigningKey>) -> Mh2 {
        let mut m = Mh2::new(true, cap, user, key, None, None, None, None, Some(GuardEnc { disc: 15, op: 5, acct: false }), None);
        m.q = Some(Vec::new());
        m
    }
    /// MH2 follows the tape (log, probe, live) or has something left to finish
    #[inline]
    pub fn active(&self) -> bool { self.mh2_active() || self.m3_active() }
    /// dip66: MH2-R's own part of `active` (the dip64d rule)
    #[inline]
    pub fn mh2_active(&self) -> bool { self.ctl.used && (self.ctl.on() || self.lp.is_some() || !self.pos.is_empty() || !self.fires.is_empty()) }
    /// nothing of ours is open (the run may end)
    pub fn idle(&self) -> bool { self.pos.is_empty() && self.fires.is_empty() }
    pub fn open_positions(&self) -> usize { self.pos.len() }
    pub fn holds(&self, mint: &Pk) -> bool { self.pos.contains_key(mint) || self.inflight.contains_key(mint) }

    fn rec(&mut self, mut v: serde_json::Value) {
        // (the arm's own records carry "kind": "mh2"; the control file's change records keep the engine's shape)
        if v.get("kind").is_none() && v["ev"].as_str().is_some_and(|e| e.starts_with("mh2_")) { v["kind"] = "mh2".into(); }
        if v.get("kind").is_none() && v["ev"].as_str().is_some_and(|e| e.starts_with("mh3_")) { v["kind"] = "mh3".into(); }
        if v.get("t").is_none() { v["t"] = arbx::feeds::clock::now_ns().into(); }
        match &self.log { Some(l) => l.w(v), None => self.recs.push(v) }
    }
    fn line(&mut self, l: String) { if self.log.is_some() { eprintln!("{l}"); } else { self.lines.push(l); } }
    fn emit(&mut self, outs: Vec<mh2ctl::Out>) {
        for o in outs {
            if let Some((why, what)) = &o.alert {
                self.exec(Cmd::Alert { level: arbx::alerts::Level::Warning, kind: "dip_mh2_budget", key: why.to_string(), icon: "⏸️", title: "MH2 back to LOG: a budget was reached".into(),
                    body: vec![("budget".into(), why.to_string()), ("what".into(), what.clone()), ("fills".into(), self.fills.to_string()), ("wallet net today".into(), format!("{:+.4} SOL", solf(self.led.cur.net())))] });
            }
            self.rec(o.rec);
            self.line(o.line);
        }
    }

    // ---- the keys --------------------------------------------------------------------------------------------------------------

    /// the control file (every ~10 s on its mtime; `force`: now), then what the keys in force need
    pub fn check(&mut self, force: bool) {
        // dip66: MH3's keys first (silent until "mh3" first leaves off)
        self.m3_check(force);
        if !force && !self.ctl.due() { return; }
        let was = (self.ctl.mode, self.ctl.k.clone());
        let outs = self.ctl.check(force);
        self.emit(outs);
        self.after_keys(was);
    }
    /// the tests: the keys as a parsed control file
    pub fn apply(&mut self, text: &str) {
        self.m3_apply(text);
        let was = (self.ctl.mode, self.ctl.k.clone());
        let outs = self.ctl.apply(mh2ctl::ctl_parse(text.as_bytes(), self.ctl.cap), "test");
        self.emit(outs);
        self.after_keys(was);
    }
    fn after_keys(&mut self, was: (Mode, mh2ctl::Keys)) {
        if !self.ctl.used { return; }
        let k = self.ctl.k.clone();
        if !self.started {
            self.started = true;
            // the event's real SOL reserve from now on (src/dip.rs side channel); our failed copies from the executed feed
            arbx::dip::rsol_on();
            arbx::feeds::own_fail_watch(self.user);
            let line = format!("DIP64 MH2-R (reactive Mayhem arm; nothing runs until its mode leaves off): trigger = an agent SELL seen before execution with a predicted drop >= {:.0}% from the slot-start price; pools {:.2}-{:.2} SOL after it, >= {} buys by others in {} slots, reserve >= {:.2}, seen >= {} slots, >= {} agent trades | buy {:.3} / {:.3} / {:.3} SOL by band, limit {:.2}x the slot-start price | exit: the agent's next buy at >= {}x entry, else {} slots | caps {} positions, {} fires/s | control key \"{}\": off | log | probe | live (probe / live at the first read HELD)",
                k.p.drop * 100.0, k.p.v_lo / 1e9, k.p.v_hi / 1e9, k.p.act_min, k.p.act_slots, k.p.reserve_min, k.p.min_age, k.p.min_agn, solf(k.p.size[0] as i64), solf(k.p.size[1] as i64), solf(k.p.size[2] as i64),
                k.p.limit, k.p.tp, k.p.exit_slots, k.max_pos, k.fps, mh2ctl::K_MODE);
            self.rec(serde_json::json!({"ev": "mh2_start", "mode": self.ctl.mode.s(), "keys": self.ctl.keys_json(), "can_send": self.ctl.can_send, "guard": self.guard.is_some(), "mh2_only": mh2_only(), "loaded_limit": self.ll}));
            self.line(line);
        }
        // the rule's values (the paper costs follow the recipe below)
        let (cf, cn) = (self.core.p.cost_fill, self.core.p.cost_nofill);
        self.core.p = mh2::Params { cost_fill: cf, cost_nofill: cn, ..k.p };
        if k.fps != was.1.fps { self.fps = mh2::Bucket::new(k.fps); }
        // the preload: once per path, when MH2 first follows the tape
        if self.ctl.on() { if let Some(p) = k.preload.clone().filter(|p| self.preload_done.as_ref() != Some(p)) {
            self.preload_done = Some(p.clone());
            match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| mh2::preload_json(&mut self.core, &t)) {
                Ok((n, slot)) => { self.rec(serde_json::json!({"ev": "mh2_preload", "ok": true, "path": p, "books": n, "slot": slot})); self.line(format!("  MH2 PRELOAD loaded: {n} Mayhem books as of slot {slot} ({p})")); }
                Err(e) => { self.rec(serde_json::json!({"ev": "mh2_preload", "ok": false, "path": p, "err": e})); self.line(format!("  MH2 PRELOAD NOT loaded ({p}: {e}): the books fill from the feed (a token arms after {} slots and {} agent trades seen)", k.p.min_age, k.p.min_agn)); }
            }
        } }
        // the recipe in force: its costs for the paper, a line when it cannot be resolved
        if self.ctl.on() && (k.send != was.1.send || k.copies != was.1.copies || k.tip_max != was.1.tip_max || k.sell_fee != was.1.sell_fee || self.ctl.mode != was.0) { self.recipe_note(); }
        // the lane probe
        if k.lane_probe != was.1.lane_probe { self.lp_set(k.lane_probe.clone()); }
        if self.ctl.mode.sends() && !was.0.sends() { self.budget_check(); }
    }

    /// the recipe of the next fire (the tests' own; else the published profile file's "mh2_send")
    fn recipe(&self) -> std::result::Result<Recipe, &'static str> {
        if let Some(r) = &self.test_recipe { return Ok(r.clone()); }
        let Some(name) = self.ctl.k.send.as_deref() else { return Err("no_profile") };
        let snap = sendctl::snapshot();
        let Some(p) = snap.file.get(name) else { return Err("profile_missing") };
        recipe_of(p, snap.file.id, self.ctl.k.copies, self.ctl.k.tip_max, &|n| {
            let ps = ALL_PATHS.get()?;
            let path = ps.list[ps.index(n)?].clone();
            Some(LaneT { name: n.to_string(), tip: path.tip(0), path: Some(path) })
        })
    }
    fn recipe_note(&mut self) {
        let sell_fee = self.ctl.k.sell_fee;
        match self.recipe() {
            Ok(r) => {
                let (cf, cn) = r.costs(sell_fee);
                self.core.p.cost_fill = cf; self.core.p.cost_nofill = cn;
                self.last_recipe_err = None;
                let mut j = r.json();
                j["ev"] = "mh2_recipe".into(); j["ok"] = true.into(); j["cost_fill"] = cf.into(); j["cost_nofill"] = cn.into(); j["sell_fee"] = sell_fee.into();
                j["loaded_limit"] = self.ll.into();
                self.rec(j);
                self.line(format!("  MH2 SEND RECIPE: profile {} | {} copies on {} | CU limit {} x price {} (+ the copy's index) = {} lamports per failed copy | tips {} | deadline + {} slot(s) | {}{} | paper costs: a filled trip {:.6} SOL, a fire that does not fill {:.6} SOL",
                    r.name, r.lanes.len(), r.lanes.iter().map(|l| l.name.as_str()).collect::<Vec<_>>().join(" + "), r.cu_limit, r.cu_price, fail_fee(r.cu_limit, r.cu_price),
                    r.lanes.iter().map(|l| l.tip.map_or("none".to_string(), |t| t.1.to_string())).collect::<Vec<_>>().join(" / "), r.deadline_slots, self.ll_text(),
                    if r.dropped.is_empty() { String::new() } else { format!(" | LEFT OUT: {}", r.dropped.iter().map(|d| format!("{} ({})", d.0, d.1)).collect::<Vec<_>>().join(", ")) }, cf / 1e9, cn / 1e9));
            }
            Err(e) => {
                if self.last_recipe_err != Some(e) || self.ctl.mode.sends() {
                    self.rec(serde_json::json!({"ev": "mh2_recipe", "ok": false, "err": e, "mh2_send": self.ctl.k.send}));
                    self.line(format!("  MH2 SEND RECIPE: NONE ({e}; \"{}\": {}): {}", mh2ctl::K_SEND, self.ctl.k.send.as_deref().unwrap_or("absent"),
                        if self.ctl.mode.sends() { "NOTHING CAN FIRE until it names a reactive profile of the profile file with a lane whose tip is <= mh2_tip_max" } else { "the paper uses the lean default costs" }));
                }
                self.last_recipe_err = Some(e);
            }
        }
    }

    // ---- the feed ----------------------------------------------------------------------------------------------------------------

    /// EVERY ARRIVAL OF EVERY FEED (one compare while no MH2 key was ever in the control file)
    #[inline]
    pub fn on_arrival(&mut self, a: &arbx::feeds::Arrival, blocked: &dyn Fn(&Pk) -> Option<&'static str>) {
        if !self.ctl.used && !self.m3.ctl.used { return; }
        if !self.active() { return; }
        if a.slot > self.slot_first.0 { self.slot_first = (a.slot, a.t_rx); }
        match a.executed {
            None => {
                // dip66: every unexecuted tx's first sighting (the MH3 trigger's lead_ms)
                if self.m3.ctl.on() { self.m3.seen_note(&a.tx.sig, a.t_rx, a.feed); }
                if a.tx.keys.first() == Some(&self.agent_signer) { self.agent_shred(a, blocked); }
            }
            Some(false) if a.exec.is_none() => { if !self.by_sig.is_empty() && self.by_sig.contains_key(&a.tx.sig) { self.own_failed(a); } }
            _ => {}
        }
        if let Some(x) = a.exec.as_ref() { if x.ok { self.on_exec(a, x, blocked); } }
    }

    /// an agent tx seen BEFORE execution: its Mayhem instruction (any instruction of the program is taken)
    fn agent_shred(&mut self, a: &arbx::feeds::Arrival, blocked: &dyn Fn(&Pk) -> Option<&'static str>) {
        if self.seen.contains_key(&a.tx.sig) { return; }
        let prog = self.program;
        // dip64c (found live on Frankfurt, 5 Dec, run 94: 15,052 agent sells seen, 0 triggers): the agent's transactions name most of
        // their accounts through a lookup table (12 of the sell's 21, MEASURED), so the instruction's account indexes are into the
        // FULL list (static keys, then the feed-resolved addresses), never the static keys alone: the static keys alone gave another
        // account as "the mint", no book, no trigger. A tx whose tables the feed did not resolve is counted and left alone (no guess)
        let Some(all) = a.tx.resolve(|_| None) else { self.st.unresolved += 1; return };
        let ag = a.tx.ixs.iter().filter(|ix| a.tx.keys.get(ix.program as usize) == Some(&prog)).find_map(|ix| {
            let accs: Vec<Pk> = ix.accounts.iter().map(|i| all.get(*i as usize).copied()).collect::<Option<_>>()?;
            m1::parse_agent_ix(&ix.data, &accs)
        });
        let Some(x) = ag else { return };
        let Some(mint) = x.mint else { return };
        self.st.shreds += 1;
        self.shred_slot = self.shred_slot.max(a.slot);
        let phase = if self.slot_first.0 == a.slot { (a.t_rx.saturating_sub(self.slot_first.1)) as f32 / 1e6 } else { 0.0 };
        self.seen.insert(a.tx.sig, Seen { t_rx: a.t_rx, feed: a.feed, phase_ms: phase, id: None });
        self.seen_q.push_back(a.tx.sig);
        while self.seen_q.len() > SEEN_MAX { if let Some(k) = self.seen_q.pop_front() { self.seen.remove(&k); } }
        if x.sell { self.agent_sell_seen(a, mint, x.b, phase, blocked); } else { self.agent_buy_seen(a, mint, x.b); }
    }

    /// THE TRIGGER'S PATH
    fn agent_sell_seen(&mut self, a: &arbx::feeds::Arrival, mint: Pk, b: u16, phase: f32, blocked: &dyn Fn(&Pk) -> Option<&'static str>) {
        // the lane probe takes any agent sell as its reference (its own pace and fee cap)
        if self.lp.is_some() { self.lp_fire(a, mint); }
        if !self.ctl.on() { return; }
        self.st.sells_seen += 1;
        let Some(pn) = self.core.shred(&mint, a.slot, b, self.ctl.size_over()) else { return };
        let d = pn.d;
        let mode = self.ctl.mode;
        let (mut would, mut why) = (d.pass, d.why);
        if would {
            let now = arbx::fast::mono_ns();
            let on_mint = self.pos.contains_key(&mint) || self.inflight.contains_key(&mint);
            if self.bags.contains(&mint) { would = false; why = "bag_held"; }
            // another arm holds / has armed the token (the caller's rule: a reactive position, the pre-send arms' blocks_reactive)
            else if let Some(w) = blocked(&mint) { would = false; why = w; }
            else if let Err(w) = mh2::cap_check(self.pos.len() + self.inflight.len(), on_mint, self.ctl.k.max_pos, &mut self.fps, now) { would = false; why = w; }
            // log: one PAPER position per token (the study's chain)
            else if !mode.sends() && !pn.paper { would = false; why = "paper_open"; }
        }
        let mut fired: Option<usize> = None;
        let mut not_sent: Option<&'static str> = None;
        if would && mode.sends() { match self.fire(a, &pn, mint, phase) { Ok(n) => fired = Some(n), Err(w) => { not_sent = Some(w); *self.st.not_sent.entry(w).or_default() += 1; } } }
        self.st.triggers += 1; self.hour.triggers += 1; self.tot.triggers += 1;
        if d.pass { self.st.pass += 1; self.hour.pass += 1; self.tot.pass += 1; }
        if would { self.st.would += 1; self.hour.would += 1; self.tot.would += 1; } else { *self.st.skips.entry(why).or_default() += 1; if why == "reserve" { self.st.reserve_skips += 1; } }
        if let Some(s) = self.seen.get_mut(&a.tx.sig) { s.id = Some(pn.id); }
        let t_dec = arbx::feeds::clock::now_ns();
        self.rec(trigger_json(pn.id, &mint, "shred", &d, would, if would { "" } else { why }, mode, pn.paper, fired, not_sent, a, phase, t_dec));
    }

    /// an agent BUY seen before execution on a token we hold: the exit rule on the predicted pool
    fn agent_buy_seen(&mut self, a: &arbx::feeds::Arrival, mint: Pk, b: u16) {
        // dip66: an MH3 position follows MH3's keys (its own "mh3_exit_shred", tp, reserve guard)
        let m3p = self.pos.get(&mint).is_some_and(|p| arm_of(p.id) == Arm::Mh3);
        if !(if m3p { self.m3.ctl.k.exit_shred } else { self.ctl.k.exit_shred }) { return; }
        let Some(p) = self.pos.get(&mint).filter(|p| p.exit.is_none()) else { return };
        let Some(bk) = self.core.books.get(&mint) else { return };
        let Some((post, ..)) = m1::predict(&bk.res, true, b) else { return };
        let par = if m3p { self.m3.xp } else { self.ctl.k.p };
        // a buy still in the shreds comes after everything executed so far: after our fill
        if let Some(why) = mh2::exit_on_trade(&p.pos, &par, a.slot, u32::MAX, true, post.v, post.k) {
            if why != "graduated" { self.exit_at(&mint, why, a.slot, "shred", Some(post)); }
        }
    }

    /// the cached blockhash and its age (the tests: their own)
    fn blockhash(&self) -> Option<([u8; 32], Duration)> {
        if let Some(b) = self.test_bh { return Some((b, Duration::ZERO)); }
        (*BLOCKHASH_CACHE.lock().unwrap()).map(|(h, t, _)| (h, t.elapsed()))
    }
    /// the run's own stops (the process's switches; the tests' arm does not read them: other tests move them)
    fn run_stopped(&self) -> Option<&'static str> {
        if self.stop_new { return Some("stopped"); }
        if self.q.is_some() { return None; }
        if DIP_NO_FIRE.load(Ordering::Relaxed) { return Some("stopped"); }
        if fires_paused() { return Some("paused"); }
        None
    }

    /// FIRE: the copies of the trigger `pn` on `mint`. Err: not sent, why
    fn fire(&mut self, a: &arbx::feeds::Arrival, pn: &mh2::Pending, mint: Pk, phase: f32) -> std::result::Result<usize, &'static str> {
        if let Some(w) = self.run_stopped() { return Err(w); }
        let Some(guard) = self.guard else { return Err("no_slot_guard") };
        let recipe = self.recipe()?;
        let Some((bh, age)) = self.blockhash() else { return Err("no_blockhash") };
        if age > Duration::from_secs(20) { return Err("blockhash_old"); }
        let f = &pn.d.f;
        if f.size > self.ctl.cap { return Err("size_over_max_sol"); }
        let bal = if self.q.is_some() { 0 } else { ACCT.bal.load(Ordering::SeqCst) };
        if bal > 0 && bal < f.size + 10_000_000 + ACCT.reserved.load(Ordering::SeqCst) { return Err("balance"); }
        if !self.fps.take(arbx::fast::mono_ns()) { return Err("cap_fps"); }
        let deadline = a.slot + recipe.deadline_slots;
        let copies = build_copies(self.user, &self.key, mint, f.size, f.min_out, recipe.cu_limit, recipe.cu_price, deadline, guard, bh, &recipe.lanes, self.ll).map_err(|_| "build_error")?;
        // registered BEFORE the writes: the event loop knows every signature before its landing can arrive
        let id = pn.id;
        for (i, c) in copies.iter().enumerate() { self.by_sig.insert(c.sig, Own::Copy(id, i as u8)); }
        self.inflight.insert(mint, id);
        let t_send = arbx::feeds::clock::now_ns();
        let mut cs = Vec::with_capacity(copies.len());
        for (i, c) in copies.iter().enumerate() {
            let w = self.write(&recipe.lanes[i], &c.raw, id.wrapping_mul(16) + i as u64);
            cs.push(CopyS { lane: c.lane.clone(), sig: c.sig, cu_price: c.cu_price, tip: c.tip, roles: c.roles, t_send, w, res: None, emitted: false, buys: 0 });
        }
        let t_done = arbx::feeds::clock::now_ns();
        let probe = self.ctl.mode == Mode::Probe;
        let n = cs.len();
        let rec = serde_json::json!({"ev": "mh2_fire", "id": id, "mint": b58(&mint), "slot": a.slot, "mode": self.ctl.mode.s(), "b": f.b, "t_shred": a.t_rx, "phase_ms": phase, "feed": a.feed,
            "decision_us": (t_send as i64 - a.t_rx as i64) as f64 / 1e3, "write_us": (t_done as i64 - t_send as i64) as f64 / 1e3, "bh_age_ms": age.as_secs_f64() * 1e3,
            "pool": {"v_after": f.v1 / 1e9, "v0": f.v0 / 1e9, "r0": f.r0 / 1e9, "rtv": f.rtv}, "drop": f.drop, "act": f.act, "band": f.band, "size": f.size, "min_out": f.min_out, "limit_p": f.limit_p, "deadline": deadline,
            "sp": recipe.name, "sp_file": format!("{:016x}", recipe.file), "cu_limit": recipe.cu_limit,
            "copies": cs.iter().enumerate().map(|(i, c)| serde_json::json!({"copy": i, "lane": c.lane, "cu_price": c.cu_price, "tip": c.tip, "tip_acct": copies[i].tip_acct.map(|a| b58(&a)), "sig": s58(&c.sig), "w": c.w, "bytes": copies[i].raw.len()})).collect::<Vec<_>>()});
        self.fires.insert(id, Fire { mint, slot: a.slot, deadline, size: f.size, min_out: f.min_out, probe, cu_limit: recipe.cu_limit, copies: cs, x: None, filled: false, swept: false, t_fire: t_send, buys: 0 });
        self.led.fire();
        self.st.fires += 1; self.st.copies += n as u64;
        for h in [&mut self.hour, &mut self.tot] { h.fires += 1; h.copies += n as u64; }
        self.rec(rec);
        Ok(n)
    }

    /// write one signed transaction to one lane now (the tests: kept in `sent`)
    fn write(&mut self, lane: &LaneT, raw: &[u8], tag: u64) -> &'static str {
        if self.q.is_some() { self.sent.push((lane.name.clone(), raw.to_vec())); return "test"; }
        let Some(path) = lane.path.as_ref() else { return "no_path" };
        if let Err(e) = path.check(raw) { eprintln!("  MH2 copy refused before sending ({}): {}", lane.name, redact(&format!("{e:#}")).chars().take(160).collect::<String>()); return "path_check"; }
        match fastfire::get() {
            Some(f) => f.write_raw(path, raw, tag).1,
            None => {
                let (p, raw) = (path.clone(), raw.to_vec());
                tokio::spawn(async move { let _ = p.send(&raw, send::Prio::default(), None).await; });
                "async"
            }
        }
    }

    /// one of our transactions landed FAILED (the executed feed's side channel: block index, fee, error)
    fn own_failed(&mut self, a: &arbx::feeds::Arrival) {
        let Some(own) = self.by_sig.get(&a.tx.sig).copied() else { return };
        let of = arbx::feeds::own_fail_take(&a.tx.sig);
        match own {
            Own::Copy(id, ci) => {
                let (roles, est) = match self.fires.get(&id).and_then(|f| f.copies.get(ci as usize).map(|c| (c.roles, fail_fee(f.cu_limit, c.cu_price)))) { Some(x) => x, None => return };
                let res = of.as_ref().map_or("failed".to_string(), |f| pl::classify(&f.err, &roles));
                self.copy_done(id, ci, res, a.slot, of.as_ref().map(|f| f.index), of.as_ref().map_or(est, |f| f.fee), a.t_rx);
            }
            Own::Lp(seq) => self.lp_land(seq, a, of),
        }
    }

    /// a copy's result (the feed's, or the sweep's)
    #[allow(clippy::too_many_arguments)]
    fn copy_done(&mut self, id: u64, ci: u8, res: String, slot: u64, idx: Option<u64>, fee: u64, t: u64) {
        let Some(f) = self.fires.get_mut(&id) else { return };
        let Some(c) = f.copies.get_mut(ci as usize) else { return };
        if c.res.is_some() { return; }
        c.res = Some((res.clone(), slot, idx, fee, t));
        c.buys = f.buys;
        let (probe, lane, ok) = (f.probe, c.lane.clone(), res == "ok");
        if ok { f.filled = true; }
        // dip66: an MH3 fire's copy books into MH3's own stats, ledger and hours; its paper window learns the actual landing
        if arm_of(id) == Arm::Mh3 {
            let st = &mut self.m3.st;
            *st.results.entry(res.clone()).or_default() += 1;
            let pl_ = st.per_lane.entry(lane).or_default();
            if res == "unseen" || res == "dropped" { pl_[3] += 1; } else { pl_[0] += 1; if ok { pl_[1] += 1; } else { pl_[2] += 1; } }
            if res == "unseen" { st.unseen += 1; } else if res == "dropped" { st.dropped += 1; } else { st.landed += 1; }
            if !ok && fee > 0 && res != "unseen" && res != "dropped" {
                self.m3.led.failed_try(fee);
                for h in [&mut self.m3.hour, &mut self.m3.tot] { h.failed_fees += fee; }
            }
            if !ok && res != "unseen" && res != "dropped" && res != "ok_no_tokens" { if let Some(i) = idx { self.m3.paper.land_fail(id, slot, i as u32, &res); } }
            self.copies_emit(id, false);
            self.fire_close(id);
            self.budget_check();
            return;
        }
        *self.st.results.entry(res.clone()).or_default() += 1;
        let pl_ = self.st.per_lane.entry(lane).or_default();
        if res == "unseen" || res == "dropped" { pl_[3] += 1; } else { pl_[0] += 1; if ok { pl_[1] += 1; } else { pl_[2] += 1; } }
        if res == "unseen" { self.st.unseen += 1; } else if res == "dropped" { self.st.dropped += 1; } else { self.st.landed += 1; }
        if !ok && fee > 0 && res != "unseen" && res != "dropped" {
            self.led.failed_try(fee);
            if probe { self.probe_fees += fee; }
            for h in [&mut self.hour, &mut self.tot] { h.failed_fees += fee; }
        }
        self.copies_emit(id, false);
        self.fire_close(id);
        self.budget_check();
    }

    /// the mh2_copy records of fire `id`'s resolved copies (once the agent sell's block index is known; `all`: now, whatever is known)
    fn copies_emit(&mut self, id: u64, all: bool) {
        let mut out: Vec<serde_json::Value> = Vec::new();
        let mut lands: Vec<(bool, Option<i64>, bool)> = Vec::new();
        if let Some(f) = self.fires.get_mut(&id) {
            if f.x.is_none() && !all { return; }
            let (x, mint, slot0) = (f.x, f.mint, f.slot);
            let m3 = arm_of(id) == Arm::Mh3;
            for (i, c) in f.copies.iter_mut().enumerate() {
                let Some((res, slot, idx, fee, t)) = c.res.clone() else { continue };
                if c.emitted { continue; }
                c.emitted = true;
                if m3 {
                    // dip66: MH3's copy: the reference is the dump (it executed before the fire), the contest before our landing
                    let landed = res != "unseen" && res != "dropped";
                    let (same, behind) = match (x, idx, landed) { (Some(x), Some(i), true) => mh2::landing((x.0, x.1 as u32), (slot, i as u32)), (Some(x), None, true) => (slot == x.0, None), _ => (false, None) };
                    if landed { lands.push((same, behind, res == "ok")); }
                    let (leader, client) = if landed { lat::leader_of(slot).unzip() } else { (None, None) };
                    out.push(serde_json::json!({"ev": "mh3_copy", "id": id, "mint": b58(&mint), "copy": i, "lane": c.lane, "cu_price": c.cu_price, "tip": c.tip, "sig": s58(&c.sig), "res": res, "w": c.w,
                        "slot": if landed { Some(slot) } else { None }, "idx": idx, "fee": if landed { Some(fee) } else { None }, "dump_slot": x.map(|x| x.0), "dump_idx": x.map(|x| x.1),
                        "same_slot": if landed && x.is_some() { Some(same) } else { None }, "tx_behind": behind, "slots_after": if landed { Some(slot as i64 - slot0 as i64) } else { None },
                        "buys_before": if landed { Some(c.buys) } else { None },
                        "ms_send_to_seen": if landed { Some((t as i64 - c.t_send as i64) as f64 / 1e6) } else { None }, "leader": leader.map(|l| l.chars().take(8).collect::<String>()), "client": client, "t_send": c.t_send}));
                    continue;
                }
                let landed = res != "unseen" && res != "dropped";
                let (same, behind) = match (x, idx, landed) { (Some(x), Some(i), true) => mh2::landing((x.0, x.1 as u32), (slot, i as u32)), (Some(x), None, true) => (slot == x.0, None), _ => (false, None) };
                if landed { lands.push((same, behind, res == "ok")); }
                let (leader, client) = if landed { lat::leader_of(slot).unzip() } else { (None, None) };
                out.push(serde_json::json!({"ev": "mh2_copy", "id": id, "mint": b58(&mint), "copy": i, "lane": c.lane, "cu_price": c.cu_price, "tip": c.tip, "sig": s58(&c.sig), "res": res, "w": c.w,
                    "slot": if landed { Some(slot) } else { None }, "idx": idx, "fee": if landed { Some(fee) } else { None }, "agent_slot": x.map(|x| x.0), "agent_idx": x.map(|x| x.1),
                    "same_slot": if landed && x.is_some() { Some(same) } else { None }, "tx_behind": behind, "slots_after": if landed { Some(slot as i64 - slot0 as i64) } else { None },
                    "ms_send_to_seen": if landed { Some((t as i64 - c.t_send as i64) as f64 / 1e6) } else { None }, "leader": leader.map(|l| l.chars().take(8).collect::<String>()), "client": client, "t_send": c.t_send}));
            }
        }
        let hs: [&mut Hour; 2] = if arm_of(id) == Arm::Mh3 { [&mut self.m3.hour, &mut self.m3.tot] } else { [&mut self.hour, &mut self.tot] };
        let [h0, h1] = hs;
        for (same, behind, ok) in lands {
            let b = mh2::hist_bucket(same, behind);
            for h in [&mut *h0, &mut *h1] {
                h.landed += 1; h.hist[b] += 1;
                if same { h.same_slot += 1; if let Some(x) = behind { if h.behind.len() < 20_000 { h.behind.push(x); } } }
                if ok { h.fill_hist[b] += 1; }
            }
        }
        for r in out { self.rec(r); }
    }

    /// fire `id` is over when every copy has its result: its last records, the token free again (unless a position holds it)
    fn fire_close(&mut self, id: u64) {
        let Some(f) = self.fires.get(&id) else { return };
        if f.copies.iter().any(|c| c.res.is_none()) { return; }
        self.copies_emit(id, true);
        let Some(f) = self.fires.remove(&id) else { return };
        for c in &f.copies { self.by_sig.remove(&c.sig); }
        if self.inflight.get(&f.mint) == Some(&id) { self.inflight.remove(&f.mint); }
        let res: Vec<&str> = f.copies.iter().map(|c| c.res.as_ref().map_or("", |r| r.0.as_str())).collect();
        // dip66: an MH3 fire that ends without a landing the feed showed: its paper window closes on its rows alone
        if arm_of(id) == Arm::Mh3 { self.m3.paper.land_none(id); }
        self.rec(serde_json::json!({"ev": if arm_of(id) == Arm::Mh3 { "mh3_fire_end" } else { "mh2_fire_end" }, "id": id, "mint": b58(&f.mint), "filled": f.filled, "results": res, "agent_slot": f.x.map(|x| x.0), "agent_idx": f.x.map(|x| x.1),
            "ms": (arbx::feeds::clock::now_ns() as i64 - f.t_fire as i64) as f64 / 1e6}));
    }

    /// ONE EXECUTED TX with pump events
    fn on_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, blocked: &dyn Fn(&Pk) -> Option<&'static str>) {
        if a.slot > self.exec_slot { self.exec_slot = a.slot; self.core.clock(a.slot); if self.m3.ctl.used { self.m3.paper.clock(a.slot); } }
        // a Mayhem launch: its fresh curve (real SOL 0, known)
        if x.mayhem && (self.ctl.on() || self.m3.ctl.on()) {
            for c in &x.creates { if !self.core.books.contains_key(&c.mint) { self.core.preload(c.mint, mh2::Book::new(m1::Res { v: m1::S_FRESH, k: 1.073e15, r: 0.0 }, true, a.slot, a.slot, 0, 0)); } }
        }
        if x.trades.is_empty() { return; }
        let by_agent = a.tx.keys.first() == Some(&self.agent_signer);
        for e in x.trades.iter().filter(|e| e.tok != 0) {
            let agent = by_agent || e.user == self.agent_user;
            if !agent && !self.core.books.contains_key(&e.mint) { continue; }
            let ours = e.user == self.user;
            let seen = if agent { self.seen.remove(&a.tx.sig) } else { None };
            if agent && self.lp.is_some() {
                let k = sig8(&a.tx.sig);
                if self.agent_exec.insert(k, (a.slot, x.index)).is_none() { self.agent_exec_q.push_back(k); }
                while self.agent_exec_q.len() > 8_192 { if let Some(o) = self.agent_exec_q.pop_front() { self.agent_exec.remove(&o); } }
            }
            // an agent sell that was NOT seen before execution: the rule at its execution (for the record; never a fire, never paper)
            if agent && !e.buy && seen.is_none() && self.ctl.on() {
                if let Some(pn) = self.core.exec_only(&e.mint, a.slot, e.sol, self.ctl.size_over()) {
                    self.st.exec_only += 1;
                    self.rec(trigger_json(pn.id, &e.mint, "exec", &pn.d, false, "not_seen_before_execution", self.ctl.mode, false, None, None, a, 0.0, a.t_rx));
                }
            }
            // dip66 MH3-O: another wallet's executed SELL: the rule on the book BEFORE it takes the trade (and the fire, at once)
            let t3 = if self.m3.ctl.on() && !agent && !ours && !e.buy { self.mh3_sell(a, x, e, blocked) } else { None };
            let out = self.core.trade(&mh2::Tr { slot: a.slot, idx: x.index as u32, mint: e.mint, agent, ours, buy: e.buy, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok, rsol: arbx::dip::rsol_of(e),
                fr: arbx::presend::fee_rate(e.fbps, e.cbps) });
            if !out.known { continue; }
            if let Some(t) = t3 { self.mh3_after(t, a, x, e, &out); }
            if self.m3.ctl.used { self.mh3_paper_trade(a, x, e, agent, ours, &out); }
            if let Some((id, d, _)) = out.trig { self.trig_exec(id, a, x.index, seen, &d, &out); }
            if ours {
                if e.buy { self.own_buy(a, x, e); } else { self.own_sell(a, x, e); }
            } else if let Some(p) = self.pos.get_mut(&e.mint) {
                if p.exit.is_none() {
                    let par = if arm_of(p.id) == Arm::Mh3 { &self.m3.xp } else { &self.ctl.k.p };
                    if let Some(why) = mh2::exit_on_trade(&p.pos, par, a.slot, x.index as u32, agent && e.buy, e.vsol as f64, e.vtok as f64) {
                        if agent && e.buy { p.exit_ref = Some((a.slot, x.index)); }
                        let m = e.mint;
                        self.exit(&m, why, a.slot, "exec");
                    }
                } else if agent && e.buy && p.exit_ref.is_none() && p.exit.is_some_and(|x| x.why == "tp") { p.exit_ref = Some((a.slot, x.index)); }
            }
        }
        if !self.core.out.is_empty() { for r in self.core.take() { self.paper_done(r); } }
        if !self.m3.paper.out.is_empty() { for r in self.m3.paper.take() { self.m3_paper_done(r); } }
    }

    /// the pending trigger's agent sell executed at block index `idx`
    fn trig_exec(&mut self, id: u64, a: &arbx::feeds::Arrival, idx: u64, seen: Option<Seen>, d: &mh2::Decision, out: &mh2::TradeOut) {
        self.st.trig_exec += 1;
        let lead = seen.map(|s| (a.t_rx as i64 - s.t_rx as i64) as f64 / 1e6);
        if let Some(l) = lead { self.st.lead_ms_sum += l; }
        let (ss_p, real) = (d.f.p0 / 1e9, out.post.price());
        // the slot's leader and its client (the leader book; null without it): shred sight by leader client (FINDINGS D.iii.1)
        let (leader, client) = lat::leader_of(a.slot).unzip();
        self.rec(serde_json::json!({"ev": "mh2_trigger_exec", "id": id, "slot": a.slot, "idx": idx, "lead_ms": lead, "feed_first": seen.map(|s| s.feed), "phase_ms": seen.map(|s| s.phase_ms),
            "t_first": seen.map(|s| s.t_rx), "leader": leader.map(|l| l.chars().take(8).collect::<String>()), "client": client,
            "drop_pred": d.f.drop, "drop_real": if ss_p > 0.0 { Some(1.0 - real / ss_p) } else { None }, "v_pred": d.f.v1 / 1e9, "v_real": out.post.v / 1e9, "t_exec": a.t_rx}));
        if let Some(f) = self.fires.get_mut(&id) { f.x = Some((a.slot, idx)); }
        self.copies_emit(id, false);
    }

    /// OUR BUY executed: a copy of a fire filled
    fn own_buy(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, e: &arbx::dip::TradeEvent) {
        let Some(own) = self.by_sig.get(&a.tx.sig).copied() else { return };
        let (id, ci) = match own { Own::Copy(id, ci) => (id, ci), Own::Lp(seq) => { self.lp_impossible_fill(seq, a, e); return; } };
        // the position first (the fire's facts are needed: resolving its last copy closes the fire)
        self.open_pos(id, ci as usize, e.mint, e.tok, e.sol, a.slot, Some(x.index), x.fee, arbx::presend::fee_rate(e.fbps, e.cbps), "feed", s58(&a.tx.sig));
        self.copy_done(id, ci, "ok".into(), a.slot, Some(x.index), x.fee, a.t_rx);
        // the reserve guard right behind our own buy (it takes tokens out of the pool)
        if let Some(p) = self.pos.get(&e.mint) {
            let par = if arm_of(p.id) == Arm::Mh3 { &self.m3.xp } else { &self.ctl.k.p };
            if let Some(why) = mh2::exit_on_trade(&p.pos, par, a.slot, x.index as u32, false, e.vsol as f64, e.vtok as f64) { let m = e.mint; self.exit(&m, why, a.slot, "exec"); }
        }
    }

    /// a position opens (the feed's fill, or the sweep's)
    #[allow(clippy::too_many_arguments)]
    fn open_pos(&mut self, id: u64, ci: usize, mint: Pk, tokens: u64, sol_in: u64, slot: u64, idx: Option<u64>, fee: u64, fr: f64, via: &'static str, sig: String) {
        if self.pos.contains_key(&mint) { return; }
        // dip66: an MH3 fire's fill opens an MH3 position (its own ledger, stats, keys and records)
        if arm_of(id) == Arm::Mh3 { self.m3_open_pos(id, ci, mint, tokens, sol_in, slot, idx, fee, fr, via, sig); return; }
        if !self.m3.mints.is_empty() { self.m3.mints.remove(&mint); }
        // the fire may be closed already (this copy was its last): its facts were taken before
        let (trig_slot, deadline, size, min_out, probe, lane, tip, x, cu_price) = match self.fires.get(&id) {
            Some(f) => { let c = &f.copies[ci.min(f.copies.len() - 1)]; (f.slot, f.deadline, f.size, f.min_out, f.probe, c.lane.clone(), c.tip, f.x, c.cu_price) }
            None => (slot, slot, sol_in, 0, self.ctl.mode == Mode::Probe, String::new(), 0, None, 0),
        };
        let est = -((sol_in as f64 * (1.0 + fr)) as i64 + fee as i64 + tip as i64 + mh2::ATA_RENT as i64);
        let pos = mh2::Pos { trig_slot, fill_slot: slot, fill_idx: idx.map_or(u32::MAX, |i| i as u32), tokens, sol_in };
        let (same, behind) = match (x, idx) { (Some(x), Some(i)) => mh2::landing((x.0, x.1 as u32), (slot, i as u32)), _ => (x.is_some_and(|x| x.0 == slot), None) };
        self.led.open(id, est, false);
        self.fills += 1; self.st.fills += 1;
        if via == "rpc" { self.st.rpc_fills += 1; }
        for h in [&mut self.hour, &mut self.tot] { h.fills += 1; }
        if self.my_mints.len() > 50_000 { self.my_mints.clear(); }
        if self.my_mints.insert(mint) { mayhem_wallet_watch(mint); }
        sell_cap_set(mint, Some((self.ctl.k.bud.sell_fail_max, SELL_FAIL_FEE)));
        let fill = serde_json::json!({"ev": "mh2_fill", "id": id, "mint": b58(&mint), "copy": ci, "lane": lane, "cu_price": cu_price, "via": via, "sig": sig, "slot": slot, "idx": idx, "tokens": tokens, "sol_in": sol_in,
            "p_entry": pos.pe() * 1e9, "fee": fee, "tip": tip, "size": size, "min_out": min_out, "trig_slot": trig_slot, "agent_idx": x.map(|x| x.1), "same_slot": same, "tx_behind": behind, "mode": if probe { "probe" } else { "live" },
            "est_buy_delta": est, "open_now": self.pos.len() + 1});
        // the run's balance kill switch counts open positions at cost (balance + open against the start balance): ours too
        if self.q.is_none() { ACCT.open.fetch_add((-est).max(0) as u64, Ordering::SeqCst); acct_bump(); acct_slot(slot); }
        self.pos.insert(mint, LPos { id, mint, pos, deadline, size, lane, buy_sig: sig, fee, tip, est_buy: est, probe, opened: Instant::now(), exit: None, keep_ata: false, left: 0, exit_ref: None, sell_land: None, sells: Vec::new(),
            bg: false, done: None });
        self.rec(fill);
        self.line(format!("  MH2 FILL {} {:.4} SOL{} | {} | slot {slot}{} | positions {}/{}", b58(&mint), solf(sol_in as i64), if probe { " [probe]" } else { "" },
            self.pos.get(&mint).map_or("", |p| p.lane.as_str()), behind.map(|b| format!(", {b} tx behind the agent sell")).unwrap_or_else(|| if same { String::new() } else { " (a later slot)".into() }), self.pos.len(), self.ctl.k.max_pos));
        self.budget_check();
    }

    /// OUR SELL executed (the executed feed's view: where it landed)
    fn own_sell(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, e: &arbx::dip::TradeEvent) {
        let Some(p) = self.pos.get_mut(&e.mint) else { return };
        if p.sell_land.is_some() { return; }
        p.sell_land = Some((a.slot, x.index, e.sol));
        let (id, r, ex) = (p.id, p.exit_ref, p.exit);
        let (same, behind) = match r { Some(r) => mh2::landing((r.0, r.1 as u32), (a.slot, x.index as u32)), None => (false, None) };
        self.rec(serde_json::json!({"ev": if arm_of(id) == Arm::Mh3 { "mh3_sell_land" } else { "mh2_sell_land" }, "id": id, "mint": b58(&e.mint), "sig": s58(&a.tx.sig), "slot": a.slot, "idx": x.index, "sol_out": e.sol, "tokens": e.tok, "fee": x.fee,
            "exit": ex.map(|x| x.why), "exit_slot": ex.map(|x| x.slot), "slots_after_exit": ex.map(|x| a.slot as i64 - x.slot as i64), "agent_buy_slot": r.map(|r| r.0), "agent_buy_idx": r.map(|r| r.1),
            "same_slot_as_agent_buy": if r.is_some() { Some(same) } else { None }, "tx_behind_agent_buy": behind}));
    }

    /// THE EXIT of the position on `mint`: recorded, then sold at once (no RPC before the first send)
    fn exit(&mut self, mint: &Pk, why: &'static str, slot: u64, src: &'static str) { self.exit_at(mint, why, slot, src, None) }
    /// `pool`: the pool the sale will meet when it is not the book's (an agent buy seen before execution: its predicted pool)
    fn exit_at(&mut self, mint: &Pk, why: &'static str, slot: u64, src: &'static str, pool: Option<m1::Res>) {
        let slot_now = self.exec_slot.max(self.shred_slot).max(slot);
        // dip66: an MH3 position sells at MH3's own sell fee / tip
        let m3 = self.pos.get(mint).is_some_and(|p| arm_of(p.id) == Arm::Mh3);
        let (sell_fee, sell_tip) = if m3 { (self.m3.ctl.k.sell_fee, self.m3.ctl.k.sell_tip) } else { (self.ctl.k.sell_fee, self.ctl.k.sell_tip) };
        // the pool's real SOL when the book knows it (the events' own reserve): a sale worth more than it reverts on chain
        let pool: Option<(m1::Res, bool)> = self.core.books.get(mint).map(|b| (pool.unwrap_or(b.res), b.r_known));
        let Some(p) = self.pos.get_mut(mint) else { return };
        if p.exit.is_some() { return; }
        let t = arbx::feeds::clock::now_ns();
        p.exit = Some(Exit { why, slot, src, t });
        // the token account's close goes INSIDE the sell only when no buy copy can land any more (its slot deadline is over):
        // a close before that would let a late copy create the account again and buy a second time
        p.keep_ata = slot_now <= p.deadline;
        // THE PART THE POOL'S REAL SOL PAYS (mh2::sellable; SIM.md): the whole position but in the rare exit where our tokens are worth
        // more than everything in the pool. What fits under 3 sell fees: nothing is sold
        let sell = match pool { Some((r, known)) if why != "graduated" => mh2::sellable(p.pos.tokens, r.v, r.k, known.then_some(r.r), 3.0 * sell_fee as f64), _ => p.pos.tokens };
        p.left = p.pos.tokens - sell.min(p.pos.tokens);
        let (id, tokens, left, fill_slot, keep_ata) = (p.id, p.pos.tokens, p.left, p.pos.fill_slot, p.keep_ata);
        let st = if m3 { &mut self.m3.st } else { &mut self.st };
        *st.exits.entry(why).or_default() += 1;
        if why == "reserve" { st.reserve_exits += 1; }
        let mut j = serde_json::json!({"ev": if m3 { "mh3_exit" } else { "mh2_exit" }, "id": id, "mint": b58(mint), "why": why, "src": src, "slot": slot, "slots_held": slot as i64 - fill_slot as i64, "keep_ata": keep_ata, "t": t});
        if left > 0 { j["left"] = left.into(); j["sell"] = (tokens - left).into(); j["pool_real_sol"] = pool.map(|x| x.0.r).into(); }
        self.rec(j);
        self.line(format!("  {} EXIT {} {why} ({src}) slot {slot} (held {} slots){}", if m3 { "MH3" } else { "MH2" }, b58(mint), slot as i64 - fill_slot as i64,
            if left > 0 { format!(" | the pool's real SOL pays only {} of {tokens} tokens: {left} are LEFT", tokens - left) } else { String::new() }));
        if why == "graduated" { self.abandon(mint, "graduated"); return; }
        if left == tokens { self.abandon(mint, "real_sol_cap"); return; }
        let cu_price = sell_fee.saturating_sub(BASE_FEE) * 1_000_000 / sell_cu_limit() as u64;
        self.exec(Cmd::Sell { mint: *mint, id, tokens, keep: left, land_slot: fill_slot, keep_ata, cu_price, low_tip: sell_tip.or(SELL_TIP.get().copied()), slot });
    }

    /// the position on `mint` is LEFT (graduated / its sells stopped): marked, alerted, its wallet deltas read
    fn abandon(&mut self, mint: &Pk, why: &'static str) {
        let stop = sell_stop_of(mint);
        let Some(p) = self.pos.get_mut(mint) else { return };
        if p.done.is_some() { return; }
        p.done = Some(why);
        // a part sale's rest ("real_sol_cap"): the tokens it left
        let (id, tokens, sol_in, buy_sig, sells) = (p.id, if p.left > 0 { p.left } else { p.pos.tokens }, p.pos.sol_in, p.buy_sig.clone(), p.sells.iter().map(|s| (s.0.clone(), s.1)).collect::<Vec<_>>());
        let m3 = arm_of(id) == Arm::Mh3;
        let st = if m3 { &mut self.m3.st } else { &mut self.st };
        if why == "graduated" { st.graduated += 1; } else { st.unsold += 1; }
        if self.bags.len() > 20_000 { self.bags.clear(); }
        self.bags.insert(*mint);
        let failed = stop.as_ref().map_or(0, |s| s.failed);
        if m3 { self.m3.sell_failed_max = self.m3.sell_failed_max.max(failed); } else { self.sell_failed_max = self.sell_failed_max.max(failed); }
        self.rec(serde_json::json!({"ev": if m3 { "mh3_unsold" } else { "mh2_unsold" }, "id": id, "mint": b58(mint), "why": why, "tokens": tokens, "sol_in": sol_in, "failed_sells": failed, "failed_sell_fee": stop.as_ref().map(|s| s.failed_fee),
            "pump_code": stop.as_ref().and_then(|s| s.code)}));
        let an = if m3 { "MH3" } else { "MH2" };
        if why == "real_sol_cap" {
            self.line(format!("  {an} REST LEFT {} (real_sol_cap): {tokens} tokens of a position bought for {:.4} SOL are LEFT in the wallet: the pool's real SOL paid for the rest only; sell by hand when the pool has SOL again", b58(mint), solf(sol_in as i64)));
        } else {
            self.line(format!("  {an} GRADUATED/UNSOLD {} ({why}): {tokens} tokens bought for {:.4} SOL are LEFT in the wallet (no more curve sells); sell by hand (PumpSwap)", b58(mint), solf(sol_in as i64)));
        }
        self.exec(Cmd::Alert { level: if why == "real_sol_cap" { arbx::alerts::Level::Warning } else { arbx::alerts::Level::Critical }, kind: if m3 { "dip_mh3_unsold" } else { "dip_mh2_unsold" }, key: b58(mint), icon: "🪦",
            title: if why == "real_sol_cap" { format!("{an}: the pool's real SOL paid for a part only: the rest is left") } else { format!("{an} position graduated / unsold: bag left") },
            body: vec![("mint".into(), b58(mint)), ("why".into(), why.to_string()), ("bought for".into(), format!("{:.4} SOL", solf(sol_in as i64))), ("failed sells".into(), failed.to_string())] });
        self.exec(Cmd::Deltas { mint: *mint, id, buy_sig, sells, close: false });
        self.budget_check();
    }

    // ---- the chain work ----------------------------------------------------------------------------------------------------------

    fn exec(&mut self, c: Cmd) {
        if let Some(q) = self.q.as_mut() { q.push(c); return; }
        let (Some(rpc), Some(path), Some(mtx)) = (self.rpc.clone(), self.path.clone(), self.mtx.clone()) else { return };
        let (key, user) = (self.key.clone(), self.user);
        match c {
            Cmd::Sell { mint, id, tokens, keep, land_slot, keep_ata, cu_price, low_tip, slot } => {
                tokio::spawn(async move {
                    let ata = pda::ata(&user, &mint, &pda::TOKEN_2022);
                    let mut o = SellOpts::main();
                    o.keep_ata = keep_ata;
                    o.t_decision = Some((Instant::now(), slot));
                    let out = sell_until_zero_t(&key, user, &rpc, &path, &mx::launch_of(mint), &ata, Some(tokens), tokens, land_slot, o, Some(SellX { keep, cu_price: Some(cu_price), lot: 0 }), low_tip).await;
                    let _ = mtx.send(Msg::Mh2(Up::Sold { mint, id, out }));
                });
            }
            Cmd::Unsold { mint, id, land_slot, last_qty, keep_ata } => {
                let done: UnsoldDone = Box::new(move |sold| { let _ = mtx.send(Msg::Mh2(Up::UnsoldDone { mint, id, sold })); });
                spawn_unsold_retry((*key).clone(), user, (*rpc).clone(), sp(&path).clone(), mx::launch_of(mint), pda::ata(&user, &mint, &pda::TOKEN_2022), land_slot, last_qty, keep_ata, Some(done));
            }
            Cmd::Deltas { mint, id, buy_sig, sells, close } => {
                tokio::spawn(async move {
                    // the kept-open token account first (its deadline is over: no copy can land any more): CloseAccount, rent back
                    let cl = if close {
                        let ixs = close_ixs(user, mint, arg_u64("--sell-cu-price-micro", arg_u64("--cu-price-micro", 3_000_000)));
                        match send_and_poll(&key, user, &rpc, sp(&path), &ixs, Duration::from_secs(8)).await {
                            Ok(l) if l.land_slot.is_some() => { let d = tx_payer(&rpc, &l.sig, 8).await; Some((l.sig, d)) }
                            Ok(l) => Some((l.sig, None)),
                            Err(_) => Some((String::new(), None)),
                        }
                    } else { None };
                    let buy = if buy_sig.is_empty() { None } else { tx_payer(&rpc, &buy_sig, 8).await };
                    let mut ss = Vec::with_capacity(sells.len());
                    for (s, seen) in &sells { ss.push((s.clone(), tx_payer(&rpc, s, if *seen { 8 } else { 2 }).await)); }
                    let _ = mtx.send(Msg::Mh2(Up::Deltas { mint, id, buy, sells: ss, close: cl }));
                });
            }
            Cmd::Sweep { fire, mint, sigs } => {
                tokio::spawn(async move {
                    let ss: Vec<String> = sigs.iter().map(|s| bs58::encode(&s.1).into_string()).collect();
                    let ata = pda::ata(&user, &mint, &pda::TOKEN_2022);
                    let (st, tk) = tokio::join!(call2(&rpc, "getSignatureStatuses", serde_json::json!([ss, { "searchTransactionHistory": false }])), tok_read(&rpc, &ata, "processed", 0));
                    let st: Vec<(usize, Option<(u64, bool)>)> = match st {
                        Ok(v) => sigs.iter().enumerate().map(|(k, s)| (s.0, v["value"].get(k).filter(|x| !x.is_null()).map(|x| (x["slot"].as_u64().unwrap_or(0), x["err"].is_null())))).collect(),
                        Err(_) => sigs.iter().map(|s| (s.0, None)).collect(),
                    };
                    let tokens = match tk { crate::Tok::Amount(a, _) => Some(a), crate::Tok::Closed(_) => Some(0), crate::Tok::Unknown => None };
                    let _ = mtx.send(Msg::Mh2(Up::Sweep { fire, st, tokens }));
                });
            }
            Cmd::Alert { level, kind, key, icon, title, body } => {
                let mut b = arbx::alerts::format::Body::new();
                for (k, v) in body { b = b.kv(&k, v); }
                tg::raise(level, kind, &key, icon, &title, b, false);
            }
        }
    }

    /// the chain work's answers
    pub fn on_msg(&mut self, u: Up) {
        match u {
            Up::Sold { mint, id, out } => {
                let Some(p) = self.pos.get_mut(&mint).filter(|p| p.id == id) else { return };
                p.sells.extend(out.sigs.iter().cloned());
                let left = p.left;
                // a part sale (the pool's real SOL paid for a part): done either way; its rest is left, never retried in the background
                // (a retry sells the whole balance: the sale that cannot work)
                if left > 0 && sell_stop_of(&mint).is_none() { self.abandon(&mint, "real_sol_cap"); }
                else if out.sold_at.is_some() { self.sold(&mint); }
                else if sell_stop_of(&mint).is_some() { let why = sell_stop_of(&mint).map_or("failed_cap", |s| s.why); self.abandon(&mint, why); }
                else {
                    // not confirmed sold within the sell loop's deadline: the engine's background retry (it stops itself on 6005 / the cap)
                    p.bg = true;
                    let (land_slot, keep_ata) = (p.pos.fill_slot, p.keep_ata);
                    self.rec(serde_json::json!({"ev": "mh2_unsold_retry", "id": id, "mint": b58(&mint), "attempts": out.attempts}));
                    self.exec(Cmd::Unsold { mint, id, land_slot, last_qty: out.last_qty, keep_ata });
                }
            }
            Up::UnsoldDone { mint, id, sold } => {
                if self.pos.get(&mint).is_none_or(|p| p.id != id) { return; }
                if sold { self.sold(&mint); } else { let why = sell_stop_of(&mint).map_or("unsold_at_exit", |s| s.why); self.abandon(&mint, why); }
            }
            Up::Deltas { mint, id, buy, sells, close } => self.settle(mint, id, buy, sells, close),
            Up::Sweep { fire, st, tokens } => self.swept(fire, st, tokens),
        }
    }

    /// the position on `mint` is SOLD (a confirmed empty account): its wallet deltas are read, its kept-open account closed
    fn sold(&mut self, mint: &Pk) {
        let Some(p) = self.pos.get_mut(mint) else { return };
        if p.done.is_some() { return; }
        p.done = Some("sold");
        let c = Cmd::Deltas { mint: *mint, id: p.id, buy_sig: p.buy_sig.clone(), sells: p.sells.iter().map(|s| (s.0.clone(), s.1)).collect(), close: p.keep_ata };
        self.exec(c);
    }

    /// the wallet deltas of a finished position: the ledger, its record, the token free again
    fn settle(&mut self, mint: Pk, id: u64, buy: TxD, sells: Vec<(String, TxD)>, close: Option<(String, TxD)>) {
        let Some(p) = self.pos.remove(&mint) else { return };
        if p.id != id { self.pos.insert(mint, p); return; }
        // out of the kill switch's open-at-cost sum (sold: the balance has it back; left: the loss is the balance's now)
        if self.q.is_none() { let c = (-p.est_buy).max(0) as u64; let mut o = ACCT.open.load(Ordering::SeqCst); while let Err(x) = ACCT.open.compare_exchange(o, o.saturating_sub(c), Ordering::SeqCst, Ordering::SeqCst) { o = x; } acct_bump(); }
        let abandoned = p.done != Some("sold");
        // dip66: an MH3 position settles in MH3's own ledger
        if arm_of(id) == Arm::Mh3 { self.m3_settle(mint, p, buy, sells, close, abandoned); return; }
        if let Some((d, _, _)) = buy { self.led.buy_exact(id, d); }
        let (mut sell_delta, mut failed_fee, mut failed_n) = (0i64, 0u64, 0u32);
        let mut sj = Vec::new();
        for (s, d) in &sells {
            match d {
                Some((delta, fee, true)) => { self.led.sell(id, *delta); sell_delta += delta; sj.push(serde_json::json!({"sig": s, "delta": delta, "fee": fee, "ok": true})); }
                Some((delta, fee, false)) => { self.led.failed_sell((-*delta).max(0) as u64); failed_fee += (-*delta).max(0) as u64; failed_n += 1; sj.push(serde_json::json!({"sig": s, "delta": delta, "fee": fee, "ok": false})); }
                None => sj.push(serde_json::json!({"sig": s, "delta": null})),
            }
        }
        for h in [&mut self.hour, &mut self.tot] { h.failed_fees += failed_fee; h.positions += 1; }
        self.sell_failed_max = self.sell_failed_max.max(failed_n);
        let close_delta = close.as_ref().and_then(|c| c.1).map_or(0, |d| d.0);
        let (net, exact) = self.led.settle(id, close_delta, abandoned).unwrap_or((0, false));
        let net_all = net - failed_fee as i64;
        self.st.closed += 1; self.st.positions_net += net_all;
        if net_all > 0 { self.st.wins += 1; }
        for h in [&mut self.hour, &mut self.tot] { h.net += net_all; }
        let buy_delta = buy.map_or(p.est_buy, |b| b.0);
        let ex = p.exit;
        self.rec(serde_json::json!({"ev": "mh2_position", "id": id, "mint": b58(&mint), "result": p.done, "mode": if p.probe { "probe" } else { "live" }, "lane": p.lane, "size": p.size, "tokens": p.pos.tokens, "sol_in": p.pos.sol_in,
            "fill_slot": p.pos.fill_slot, "fill_idx": if p.pos.fill_idx == u32::MAX { None } else { Some(p.pos.fill_idx) }, "trig_slot": p.pos.trig_slot,
            "exit": ex.map(|x| x.why), "exit_src": ex.map(|x| x.src), "exit_slot": ex.map(|x| x.slot), "exit_t": ex.map(|x| x.t), "slots_held": ex.map(|x| x.slot as i64 - p.pos.fill_slot as i64),
            "buy_fee": p.fee, "buy_tip": p.tip,
            "sell_land": p.sell_land.map(|s| serde_json::json!({"slot": s.0, "idx": s.1, "sol_out": s.2})), "slots_held_to_sale": p.sell_land.map(|s| s.0 as i64 - p.pos.fill_slot as i64),
            "buy_delta": buy_delta, "buy_src": if exact { "rpc" } else { "est" }, "sells": sj, "sell_delta": sell_delta, "failed_sells": failed_n, "failed_sell_fee": failed_fee,
            "close": close.as_ref().map(|c| serde_json::json!({"sig": c.0, "delta": c.1.map(|d| d.0)})), "close_delta": close_delta, "kept_ata": p.keep_ata, "left": p.left,
            "net": net_all, "net_sol": solf(net_all), "held_s": p.opened.elapsed().as_secs_f64(), "background_retry": p.bg, "wallet_day_net": self.led.cur.net()}));
        self.line(format!("  MH2 POSITION {} {} | wallet deltas: buy {:+.6} sells {:+.6}{}{} = {:+.6} SOL{} | day net {:+.6} SOL", b58(&mint), p.done.unwrap_or("?"), solf(buy_delta), solf(sell_delta),
            if close_delta != 0 { format!(" close {:+.6}", solf(close_delta)) } else { String::new() }, if failed_fee > 0 { format!(" failed sells -{:.6}", solf(failed_fee as i64)) } else { String::new() }, solf(net_all),
            if exact { "" } else { " (the buy's delta is an estimate: its transaction was not read)" }, solf(self.led.cur.net())));
        // a kept-open account that could not be closed stays the token's guard: no fire on it again
        if !abandoned && p.keep_ata && close.as_ref().is_none_or(|c| c.1.is_none()) { self.bags.insert(mint); }
        self.budget_check();
    }

    /// the status of a fire's copies the feed never showed
    fn swept(&mut self, fire: u64, st: Vec<(usize, Option<(u64, bool)>)>, tokens: Option<u64>) {
        let Some(f) = self.fires.get(&fire) else { return };
        let (mint, cu_limit, size) = (f.mint, f.cu_limit, f.size);
        let prices: Vec<u64> = f.copies.iter().map(|c| c.cu_price).collect();
        let sigs: Vec<[u8; 64]> = f.copies.iter().map(|c| c.sig).collect();
        let now = arbx::feeds::clock::now_ns();
        // landed OK with the tokens there: a fill the feed never showed. The position first (the fire's facts are needed)
        let filled: Option<(usize, u64)> = st.iter().find_map(|(ci, s)| match s { Some((slot, true)) if tokens.is_some_and(|t| t > 0) => Some((*ci, *slot)), _ => None });
        if let (Some((ci, slot)), Some(t)) = (filled, tokens) {
            // the SOL that reached the curve is not known here: the size less pump's fee (the ledger reads the real delta at the close)
            self.open_pos(fire, ci, mint, t, (size as f64 / (1.0 + mh2::FEE)) as u64, slot, None, fail_fee(cu_limit, prices[ci]), mh2::FEE, "rpc", s58(&sigs[ci]));
        }
        for (ci, s) in &st {
            match s {
                Some((slot, true)) if tokens.is_some_and(|t| t > 0) => self.copy_done(fire, *ci as u8, "ok".into(), *slot, None, fail_fee(cu_limit, prices[*ci]), now),
                Some((slot, true)) => self.copy_done(fire, *ci as u8, "ok_no_tokens".into(), *slot, None, 0, now),
                Some((slot, false)) => self.copy_done(fire, *ci as u8, "failed".into(), *slot, None, fail_fee(cu_limit, prices[*ci]), now),
                None => self.copy_done(fire, *ci as u8, "dropped".into(), 0, None, 0, now),
            }
        }
    }

    // ---- tick / budgets / records -----------------------------------------------------------------------------------------------

    /// the event loop's tick (every loop pass is fine: cheap): the slot clock's exits, the unseen copies, the day / hour, the budgets
    pub fn tick(&mut self, slot_now: u64) {
        self.check(false);
        if !(self.ctl.used || self.m3.ctl.used) || !self.active() { return; }
        let slot = slot_now.max(self.exec_slot);
        // the timer exits; the wall-clock backstop (a blind feed)
        if !self.pos.is_empty() {
            let p = self.ctl.k.p;
            let wall = Duration::from_millis(p.exit_slots * 450 + 3_000);
            // dip66: an MH3 position's timer is MH3's ("mh3_exit_slots")
            let p3 = self.m3.xp;
            let wall3 = Duration::from_millis(p3.exit_slots * 450 + 3_000);
            let due: Vec<(Pk, &'static str)> = self.pos.values().filter(|x| x.exit.is_none()).filter_map(|x| {
                let (p, wall) = if arm_of(x.id) == Arm::Mh3 { (&p3, wall3) } else { (&p, wall) };
                if mh2::exit_on_clock(&x.pos, p, slot) { Some((x.mint, "timer")) } else if x.opened.elapsed() >= wall { Some((x.mint, "timer_wall")) } else { None } }).collect();
            for (m, why) in due { self.exit(&m, why, slot, "clock"); }
        }
        // the copies the feed never showed: asked once over RPC
        if !self.fires.is_empty() {
            let late: Vec<u64> = self.fires.iter().filter(|(_, f)| !f.swept && slot > f.deadline + UNSEEN_SLOTS && f.copies.iter().any(|c| c.res.is_none())).map(|(id, _)| *id).collect();
            for id in late {
                let Some(f) = self.fires.get_mut(&id) else { continue };
                f.swept = true;
                let sigs: Vec<(usize, [u8; 64])> = f.copies.iter().enumerate().filter(|(_, c)| c.res.is_none()).map(|(i, c)| (i, c.sig)).collect();
                let mint = f.mint;
                if self.q.is_none() && self.rpc.is_none() { for (i, _) in &sigs { self.copy_done(id, *i as u8, "unseen".into(), 0, None, 0, 0); } }
                else { self.exec(Cmd::Sweep { fire: id, mint, sigs }); }
            }
            // a sweep that never answered: the copies are "unseen" 150 slots after their deadline
            let dead: Vec<(u64, Vec<usize>)> = self.fires.iter().filter(|(_, f)| f.swept && slot > f.deadline + 150).map(|(id, f)| (*id, f.copies.iter().enumerate().filter(|(_, c)| c.res.is_none()).map(|(i, _)| i).collect())).collect();
            for (id, cis) in dead { for i in cis { self.copy_done(id, i as u8, "unseen".into(), 0, None, 0, 0); } }
        }
        // the wallet deltas outside the positions' own sell loops (a background retry's sells) of our mints
        if !self.my_mints.is_empty() {
            let mine = &self.my_mints;
            let got = mayhem_wallet_take(|m| mine.contains(m));
            for (m, d, what) in got {
                // dip66: an MH3 mint's late deltas go to MH3's ledger
                if self.m3.mints.contains(&m) {
                    match self.pos.get(&m).map(|p| p.id) { Some(id) if what == "unsold_retry" && self.m3.led.is_open(id) => self.m3.led.sell(id, d), _ => self.m3.led.late(d, what == "close") }
                    self.rec(serde_json::json!({"ev": "mh3_wallet", "mint": b58(&m), "what": what, "delta": d, "wallet_run_net": self.m3.led.total.net()}));
                    continue;
                }
                match self.pos.get(&m).map(|p| p.id) { Some(id) if what == "unsold_retry" && self.led.is_open(id) => self.led.sell(id, d), _ => self.led.late(d, what == "close") }
                self.rec(serde_json::json!({"ev": "mh2_wallet", "mint": b58(&m), "what": what, "delta": d, "wallet_day_net": self.led.cur.net()}));
            }
        }
        // dip66: MH2's own part of the tick (its paper clock, day, hour, lane probe, budgets) only while MH2 follows the tape
        if !self.mh2_active() {
            let pslot = slot.saturating_sub(1).max(self.exec_slot);
            if pslot > self.core.cur_slot { self.core.clock(pslot); }
            if self.m3.ctl.used { self.m3_tick(slot); }
            return;
        }
        // the paper windows' clock (a quiet feed still ends them): never ahead of the executed feed by more than the newest slot - 1
        // (the shreds run a slot ahead: a slot's last executed trades must reach the rows before the slot is closed)
        let pslot = slot.saturating_sub(1).max(self.exec_slot);
        if pslot > self.core.cur_slot { self.core.clock(pslot); for r in self.core.take() { self.paper_done(r); } }
        let now_s = arbx::feeds::clock::now_ns() / 1_000_000_000;
        if let Some(old) = self.led.roll(now_s) {
            let mut j = serde_json::to_value(old).unwrap_or_default();
            j["ev"] = "mh2_day".into(); j["net"] = old.net().into(); j["net_sol"] = solf(old.net()).into(); j["failed_fees"] = old.failed_fees().into();
            self.rec(j);
        }
        let hk = now_s / 3600;
        if self.hour.key == 0 { self.hour.key = hk; }
        if self.hour.key != hk {
            self.hour_rec();
            self.hour = Hour { key: hk, ..Default::default() };
        }
        self.lp_tick();
        self.budget_check();
        if self.m3.ctl.used { self.m3_tick(slot); }
    }

    fn hour_rec(&mut self) {
        let mut j = self.hour.json();
        j["ev"] = "mh2_hour".into(); j["hour_utc"] = self.hour.key.into(); j["mode"] = self.ctl.mode.s().into();
        j["wallet_day"] = serde_json::to_value(self.led.cur).unwrap_or_default(); j["wallet_day_net"] = self.led.cur.net().into(); j["open_cost"] = self.led.open_cost().into(); j["books"] = self.core.books.len().into();
        self.rec(j);
    }

    /// a finished paper window: its record, the sums
    fn paper_done(&mut self, r: mh2::PaperRec) {
        for h in [&mut self.hour, &mut self.tot] {
            h.paper_n += 1;
            for (j, row) in r.rows.iter().enumerate() { if row.fill { h.paper_fill[j] += 1; } h.paper_pnl[j] += row.pnl; }
        }
        let Ok(mut j) = serde_json::to_value(&r) else { return };
        j["ev"] = "mh2_paper".into();
        self.rec(j);
    }

    /// THE BUDGETS (after a fill, a failed copy, a settled position, a key change, every tick): reached -> back to LOG by itself
    pub fn budget_check(&mut self) {
        // dip66: MH3's own budgets (nothing while MH3 does not send)
        self.m3_budget_check();
        if !self.ctl.mode.sends() { return; }
        let Some((why, what)) = mh2::budget_hit(&self.ctl.k.bud, self.ctl.mode == Mode::Probe, self.fills, &self.led, self.probe_fees, self.sell_failed_max) else { return };
        let facts = serde_json::json!({"fills": self.fills, "wallet_day": self.led.cur, "wallet_day_net": self.led.cur.net(), "failed_fees_day": self.led.cur.failed_fees(), "probe_fees": self.probe_fees,
            "sell_failed_max": self.sell_failed_max, "open_cost": self.led.open_cost(), "open": self.pos.len()});
        let outs = self.ctl.trip(why, what, facts);
        // the per-position failed-sell trip is one event: the next position starts from zero
        if why == "sell_failed" { self.sell_failed_max = 0; }
        self.emit(outs);
    }

    /// the "MH2 status:" line and its mh2_status record (every status tick; "" until an MH2 key was in the control file)
    pub fn status(&mut self) -> String {
        // dip66: MH2's line (dip64d) then MH3's (each only once its arm was used)
        let l2 = if self.ctl.used { self.status2() } else { String::new() };
        let l3 = self.m3_status();
        match (l2.is_empty(), l3.is_empty()) { (_, true) => l2, (true, false) => l3, _ => format!("{l2}\n{l3}") }
    }
    fn status2(&mut self) -> String {
        let j = self.status_json();
        let (t, k) = (&self.tot, &self.ctl.k);
        let mut b = t.behind.clone();
        let med = mh2::median(&mut b);
        let landed = t.landed.max(1) as f64;
        let sh = |m: usize| -> f64 { t.hist[..=m].iter().sum::<u64>() as f64 / landed * 100.0 };
        let line = format!("  MH2 status: {}{} | books {} | agent txs seen before execution {} sells {} triggers {} pass {} would-fire {} (not seen before execution {}) | fires {} copies {} landed {} fills {} | same slot {:.0}% tx behind p50 {} (<=30 {:.0}% <=60 {:.0}% <=110 {:.0}%) | paper n {} rows {} | wallet net: day {:+.6} SOL (open cost {:.6}), run {:+.6}; positions {:+.6} over {} ({} wins) | budgets: fills {}/{} loss day {:.4}/{:.4} failed fees day {:.4}/{:.4}{} | positions now {}/{} in flight {} | reserve guard {:.2}: skips {} exits {} | graduated {} unsold {}{}{}{}",
            self.ctl.mode.s().to_uppercase(), if self.ctl.held && !self.ctl.mode.sends() { " (probe/live HELD)" } else { "" }, self.core.books.len(), self.st.shreds, self.st.sells_seen, self.st.triggers, self.st.pass, self.st.would,
            self.st.exec_only, self.st.fires, self.st.copies, self.st.landed, self.st.fills, t.same_slot as f64 / landed * 100.0, if b.is_empty() { "-".to_string() } else { med.to_string() }, sh(2), sh(3), sh(4),
            t.paper_n, mh2::ROWS.iter().enumerate().map(|(i, r)| format!("{}:{:+.4}", if *r < 0 { "next".to_string() } else { r.to_string() }, t.paper_pnl[i])).collect::<Vec<_>>().join(" "),
            solf(self.led.cur.net()), solf(self.led.open_cost() as i64), solf(self.led.total.net()), solf(self.st.positions_net), self.st.closed, self.st.wins,
            self.fills, k.bud.max_fills, solf((-self.led.cur.net()).max(0)), solf(k.bud.loss_cap_day as i64), solf(self.led.cur.failed_fees() as i64), solf(k.bud.fee_cap_day as i64),
            if self.ctl.mode == Mode::Probe { format!(" probe fees {:.4}/{:.4}", solf(self.probe_fees as i64), solf(k.bud.probe_fee_cap as i64)) } else { String::new() },
            self.pos.len(), k.max_pos, self.fires.len(), k.p.reserve_min, self.st.reserve_skips, self.st.reserve_exits, self.st.graduated, self.st.unsold,
            self.ctl.latch.map(|l| format!(" | BUDGET REACHED: {l}")).unwrap_or_default(),
            if self.st.skips.is_empty() { String::new() } else { format!(" | not-fired {{{}}}", self.st.skips.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")) },
            if self.st.not_sent.is_empty() { String::new() } else { format!(" | NOT SENT {{{}}}", self.st.not_sent.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")) });
        self.rec(j);
        line + &self.lp_line()
    }

    fn status_json(&self) -> serde_json::Value {
        let mut j = self.tot.json();
        j["ev"] = "mh2_status".into(); j["loaded_limit"] = self.ll.into(); j["mode"] = self.ctl.mode.s().into(); j["held"] = self.ctl.held.into(); j["latch"] = self.ctl.latch.into(); j["trips"] = self.ctl.trips.into();
        j["books"] = self.core.books.len().into(); j["shreds"] = self.st.shreds.into(); j["sells_seen"] = self.st.sells_seen.into(); j["exec_only"] = self.st.exec_only.into(); j["trig_exec"] = self.st.trig_exec.into();
        j["lead_ms_avg"] = if self.st.trig_exec > 0 { serde_json::json!(self.st.lead_ms_sum / self.st.trig_exec as f64) } else { serde_json::Value::Null };
        j["unseen"] = self.st.unseen.into(); j["dropped"] = self.st.dropped.into(); j["unresolved"] = self.st.unresolved.into(); j["results"] = serde_json::to_value(&self.st.results).unwrap_or_default();
        j["per_lane"] = serde_json::Value::Object(self.st.per_lane.iter().map(|(k, v)| (k.clone(), serde_json::json!({"landed": v[0], "fills": v[1], "failed": v[2], "not_seen": v[3]}))).collect());
        j["skips"] = map_json(&self.st.skips); j["not_sent"] = map_json(&self.st.not_sent); j["exits"] = map_json(&self.st.exits);
        j["reserve_min"] = self.ctl.k.p.reserve_min.into(); j["reserve_skips"] = self.st.reserve_skips.into(); j["reserve_exits"] = self.st.reserve_exits.into();
        j["graduated"] = self.st.graduated.into(); j["unsold"] = self.st.unsold.into(); j["closed"] = self.st.closed.into(); j["wins"] = self.st.wins.into(); j["positions_net"] = self.st.positions_net.into();
        j["rpc_fills"] = self.st.rpc_fills.into();
        j["open"] = self.pos.len().into(); j["max_pos"] = self.ctl.k.max_pos.into(); j["in_flight"] = self.fires.len().into(); j["open_paper"] = self.core.open_paper().into();
        j["open_list"] = self.pos.values().map(|p| serde_json::json!({"mint": b58(&p.mint), "sol_in": p.pos.sol_in, "fill_slot": p.pos.fill_slot, "exit": p.exit.map(|x| x.why), "bg": p.bg})).collect::<Vec<_>>().into();
        j["wallet_day"] = serde_json::to_value(self.led.cur).unwrap_or_default(); j["wallet_day_net"] = self.led.cur.net().into(); j["wallet_run"] = serde_json::to_value(self.led.total).unwrap_or_default();
        j["wallet_run_net"] = self.led.total.net().into(); j["open_cost"] = self.led.open_cost().into();
        j["budgets"] = serde_json::json!({"fills": self.fills, "max_fills": self.ctl.k.bud.max_fills, "loss_day": (-self.led.cur.net()).max(0), "loss_cap_day": self.ctl.k.bud.loss_cap_day,
            "failed_fees_day": self.led.cur.failed_fees(), "fee_cap_day": self.ctl.k.bud.fee_cap_day, "probe_fees": self.probe_fees, "probe_fee_cap": self.ctl.k.bud.probe_fee_cap,
            "sell_fail_max": self.ctl.k.bud.sell_fail_max});
        j["send"] = self.ctl.k.send.clone().into(); j["mh2_only"] = mh2_only().into();
        j["lane_probe"] = self.lp_json();
        j
    }

    /// run_end's part (None until an MH2 key was in the control file); the open hour, the last records
    pub fn finish(&mut self) -> Option<serde_json::Value> {
        if !self.ctl.used { return None; }
        self.core.finish();
        for r in self.core.take() { self.paper_done(r); }
        let open: Vec<u64> = self.fires.keys().copied().collect();
        for id in open { self.copies_emit(id, true); }
        if self.hour.key == 0 { self.hour.key = arbx::feeds::clock::now_ns() / 3_600_000_000_000; }
        self.hour_rec();
        self.lp_end("run_end");
        let mut j = self.status_json();
        j.as_object_mut().map(|o| o.remove("ev"));
        j["keys"] = self.ctl.keys_json(); j["ctl_changes"] = self.ctl.ctl_changes.into(); j["ctl_errors"] = self.ctl.ctl_errors.into(); j["ctl_hist"] = serde_json::to_value(&self.ctl.hist).unwrap_or_default();
        j["held_at_end"] = self.pos.values().map(|p| serde_json::json!({"mint": b58(&p.mint), "tokens": p.pos.tokens, "sol_in": p.pos.sol_in, "state": p.done})).collect::<Vec<_>>().into();
        j["bags"] = self.bags.iter().map(b58).collect::<Vec<_>>().into();
        Some(j)
    }

    // ---- the lane probe (FINDINGS D.iii.2) ----------------------------------------------------------------------------------------

    fn lp_set(&mut self, cfg: Option<LaneProbe>) {
        if self.lp.is_some() { self.lp_end("key_changed"); }
        let Some(cfg) = cfg else { return };
        // every lane built; its own tip (the kind's rule: path.check); bundle lanes carry no single transaction
        let mut lanes = Vec::new();
        for n in &cfg.lanes {
            let t = if self.q.is_some() { Some(LaneT { name: n.clone(), tip: None, path: None }) } else {
                ALL_PATHS.get().and_then(|ps| ps.index(n).map(|i| ps.list[i].clone())).filter(|p| !matches!(p.kind, config::SendKind::JitoBundle | config::SendKind::HarmonicBundle))
                    .map(|p| LaneT { name: n.clone(), tip: p.tip(0), path: Some(p) }) };
            match t { Some(t) => lanes.push(t), None => {
                self.rec(serde_json::json!({"ev": "mh2_lane_probe_start", "ok": false, "err": format!("lane {n} is not a built single-transaction [[send]] lane"), "cfg": cfg.json()}));
                self.line(format!("  MH2 LANE PROBE REFUSED: lane {n} is not a built single-transaction [[send]] lane of this run"));
                return;
            } }
        }
        if self.guard.is_none() { self.rec(serde_json::json!({"ev": "mh2_lane_probe_start", "ok": false, "err": "no on-chain slot guard (--buy-max-slot-delta)", "cfg": cfg.json()}));
            self.line("  MH2 LANE PROBE REFUSED: the run has no verified on-chain slot guard (--buy-max-slot-delta): a probe must fail at it".into()); return; }
        let ncell = cfg.lanes.len() * cfg.cu_prices.len();
        self.rec(serde_json::json!({"ev": "mh2_lane_probe_start", "ok": true, "cfg": cfg.json(), "cells": ncell, "tries": ncell as u64 * cfg.n as u64, "bill_if_all_land": cfg.bill(), "deadline_slots_past": LP_PAST, "loaded_limit": self.ll}));
        self.line(format!("  MH2 LANE PROBE: {} tries per cell x {} lanes x {} CU prices = {} guard-failing tries (they can only fail: slot deadline {LP_PAST} slots in the past, min-out u64::MAX), one per agent sell seen, at most every {} ms; fees if all land {:.4} SOL, cap {:.4} SOL",
            cfg.n, cfg.lanes.len(), cfg.cu_prices.len(), ncell as u64 * cfg.n as u64, cfg.gap_ms, solf(cfg.bill() as i64), solf(cfg.fee_cap as i64)));
        self.lp = Some(Lp { lanes, sent: vec![0; ncell], next: 0, last_ns: 0, fees: 0, n_sent: 0, n_landed: 0, seq: 0, open: FxHashMap::default(), cells: vec![LpCell::default(); ncell], started: arbx::feeds::clock::now_ns(), cfg });
    }

    /// one probe behind the agent sell `a` (the lane probe's pace, cells in turn)
    fn lp_fire(&mut self, a: &arbx::feeds::Arrival, mint: Pk) {
        if self.run_stopped().is_some() { return; }
        let Some(guard) = self.guard else { return };
        let now = arbx::fast::mono_ns();
        let Some((bh, age)) = self.blockhash() else { return };
        if age > Duration::from_secs(20) { return; }
        let Some(lp) = self.lp.as_mut() else { return };
        if now < lp.last_ns + lp.cfg.gap_ms * 1_000_000 { return; }
        if lp.fees >= lp.cfg.fee_cap { return; }
        let ncell = lp.sent.len();
        let Some(cell) = (0..ncell).map(|k| (lp.next + k) % ncell).find(|c| lp.sent[*c] < lp.cfg.n) else { return };
        let (li, pi) = (cell / lp.cfg.cu_prices.len(), cell % lp.cfg.cu_prices.len());
        let (lane, price, cu_limit) = (lp.lanes[li].clone(), lp.cfg.cu_prices[pi], lp.cfg.cu_limit);
        // a rotated tip account per try (the lane's own tip: reverted with the failed try)
        let lane = match lane.path.as_ref() { Some(p) => LaneT { tip: p.tip(0), ..lane.clone() }, None => lane };
        let Ok(c) = build_lane_probe(self.user, &self.key, mint, cu_limit, price, a.slot, guard, bh, &lane, self.ll) else { return };
        lp.next = (cell + 1) % ncell; lp.sent[cell] += 1; lp.last_ns = now; lp.n_sent += 1; lp.seq += 1;
        let seq = lp.seq;
        let t_send = arbx::feeds::clock::now_ns();
        lp.open.insert(seq, LpTry { cell, sig: c.sig, t_send, slot: a.slot, agent8: sig8(&a.tx.sig), cu_price: price });
        self.by_sig.insert(c.sig, Own::Lp(seq));
        #[cfg(test)]
        self.lp_sigs.insert(c.sig);
        let w = self.write(&lane, &c.raw, (1u64 << 40) | seq);
        self.rec(serde_json::json!({"ev": "mh2_lane_probe", "seq": seq, "cell": cell, "lane": lane.name, "cu_price": price, "cu_limit": cu_limit, "tip": c.tip, "sig": s58(&c.sig), "slot": a.slot, "mint": b58(&mint),
            "agent_sig": s58(&a.tx.sig), "t_shred": a.t_rx, "t_send": t_send, "w": w, "bytes": c.raw.len()}));
    }

    /// a probe landed (failed, as it must)
    fn lp_land(&mut self, seq: u64, a: &arbx::feeds::Arrival, of: Option<arbx::feeds::OwnFail>) {
        self.by_sig.remove(&a.tx.sig);
        let ag = self.lp.as_ref().and_then(|lp| lp.open.get(&seq)).and_then(|t| self.agent_exec.get(&t.agent8).copied());
        let Some(lp) = self.lp.as_mut() else { return };
        let Some(t) = lp.open.remove(&seq) else { return };
        let fee = of.as_ref().map_or(fail_fee(lp.cfg.cu_limit, t.cu_price), |f| f.fee);
        lp.fees += fee; lp.n_landed += 1;
        let idx = of.as_ref().map(|f| f.index);
        let (same, behind) = match (ag, idx) { (Some(x), Some(i)) => mh2::landing((x.0, x.1 as u32), (a.slot, i as u32)), (Some(x), None) => (x.0 == a.slot, None), _ => (false, None) };
        let ms = (a.t_rx as i64 - t.t_send as i64) as f64 / 1e6;
        let (leader, client) = lat::leader_of(a.slot).unzip();
        let res = of.as_ref().map_or("failed".to_string(), |f| if f.err.starts_with("ix2:") { "guard".to_string() } else { f.err.clone() });
        let c = &mut lp.cells[t.cell];
        c.landed += 1; c.fees += fee; c.ms.push(ms);
        *c.results.entry(res.clone()).or_default() += 1;
        if ag.is_some() { if same { c.same_slot += 1; if let Some(b) = behind { c.behind.push(b); } } let e = c.by_client.entry(client.clone().unwrap_or_else(|| "?".into())).or_default(); e[0] += 1; if same { e[1] += 1; } }
        let (li, pi) = (t.cell / lp.cfg.cu_prices.len(), t.cell % lp.cfg.cu_prices.len());
        let rec = serde_json::json!({"ev": "mh2_lane_probe_land", "seq": seq, "cell": t.cell, "lane": lp.cfg.lanes[li], "cu_price": lp.cfg.cu_prices[pi], "sig": s58(&t.sig), "slot": a.slot, "idx": idx, "fee": fee, "res": res,
            "err": of.as_ref().map(|f| f.err.clone()), "ms_send_to_seen": ms, "send_slot": t.slot, "slots_after": a.slot as i64 - t.slot as i64, "agent_slot": ag.map(|x| x.0), "agent_idx": ag.map(|x| x.1),
            "same_slot": if ag.is_some() { Some(same) } else { None }, "tx_behind": behind, "leader": leader.map(|l| l.chars().take(8).collect::<String>()), "client": client, "fees_total": lp.fees});
        self.led.lane_probe(fee);
        self.rec(rec);
    }

    /// a lane probe try FILLED: impossible by construction (its guard is 1,000 slots in the past and its min-out is u64::MAX). If the
    /// chain ever says otherwise: the probe stops for good, a Critical alert, and the tokens are sold as a position
    fn lp_impossible_fill(&mut self, seq: u64, a: &arbx::feeds::Arrival, e: &arbx::dip::TradeEvent) {
        self.lp_end("IMPOSSIBLE_FILL");
        self.ctl.lp_held = true;
        self.rec(serde_json::json!({"ev": "mh2_lane_probe_impossible_fill", "seq": seq, "sig": s58(&a.tx.sig), "mint": b58(&e.mint), "tokens": e.tok, "sol": e.sol, "slot": a.slot}));
        self.line(format!("  MH2 LANE PROBE: A PROBE FILLED ({} tokens of {}): IMPOSSIBLE BY CONSTRUCTION; the lane probe is stopped and held; the tokens are sold now", e.tok, b58(&e.mint)));
        self.exec(Cmd::Alert { level: arbx::alerts::Level::Critical, kind: "dip_mh2_lp_fill", key: b58(&e.mint), icon: "🚨", title: "MH2 lane probe FILLED (impossible): stopped".into(), body: vec![("mint".into(), b58(&e.mint)), ("tokens".into(), e.tok.to_string())] });
        let id = (1u64 << 62) | seq;
        self.by_sig.remove(&a.tx.sig);
        self.open_pos(id, 0, e.mint, e.tok, e.sol, a.slot, None, 0, mh2::FEE, "lane_probe", s58(&a.tx.sig));
        let m = e.mint;
        self.exit(&m, "lane_probe_fill", a.slot, "exec");
    }

    fn lp_tick(&mut self) {
        let Some(lp) = self.lp.as_mut() else { return };
        // a probe not seen 30 s after its send: dropped (no fee known)
        let now = arbx::feeds::clock::now_ns();
        let old: Vec<u64> = lp.open.iter().filter(|(_, t)| now.saturating_sub(t.t_send) > 30_000_000_000).map(|(k, _)| *k).collect();
        for k in old { if let Some(t) = lp.open.remove(&k) { self.by_sig.remove(&t.sig); } }
        let Some(lp) = self.lp.as_ref() else { return };
        let done = lp.sent.iter().all(|s| *s >= lp.cfg.n);
        if lp.fees >= lp.cfg.fee_cap { self.lp_end("fee_cap"); } else if done && lp.open.is_empty() { self.lp_end("done"); }
    }

    fn lp_cells_json(lp: &Lp) -> Vec<serde_json::Value> {
        let q = |v: &mut Vec<f64>, p: f64| -> Option<f64> { if v.is_empty() { return None; } v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)); Some(v[((v.len() - 1) as f64 * p).round() as usize]) };
        lp.cells.iter().enumerate().map(|(ci, c)| {
            let (li, pi) = (ci / lp.cfg.cu_prices.len(), ci % lp.cfg.cu_prices.len());
            let mut b: Vec<f64> = c.behind.iter().map(|x| *x as f64).collect();
            let mut ms = c.ms.clone();
            serde_json::json!({"lane": lp.cfg.lanes[li], "cu_price": lp.cfg.cu_prices[pi], "sent": lp.sent[ci], "landed": c.landed, "same_slot": c.same_slot,
                "same_slot_share": if c.landed > 0 { Some(c.same_slot as f64 / c.landed as f64) } else { None }, "tx_behind_p25": q(&mut b, 0.25), "tx_behind_p50": q(&mut b, 0.5), "tx_behind_p75": q(&mut b, 0.75),
                "le30": c.behind.iter().filter(|x| **x <= 30).count(), "le60": c.behind.iter().filter(|x| **x <= 60).count(), "le110": c.behind.iter().filter(|x| **x <= 110).count(),
                "ms_p10": q(&mut ms, 0.1), "ms_p50": q(&mut ms, 0.5), "ms_p90": q(&mut ms, 0.9), "fees": c.fees, "results": c.results,
                "by_client": c.by_client.iter().map(|(k, v)| (k.clone(), serde_json::json!({"landed": v[0], "same_slot": v[1]}))).collect::<serde_json::Map<_, _>>()})
        }).collect()
    }
    fn lp_end(&mut self, why: &'static str) {
        let Some(lp) = self.lp.take() else { return };
        self.lp_done += 1;
        for t in lp.open.values() { self.by_sig.remove(&t.sig); }
        self.rec(serde_json::json!({"ev": "mh2_lane_probe_end", "why": why, "sent": lp.n_sent, "landed": lp.n_landed, "fees": lp.fees, "cfg": lp.cfg.json(), "cells": Self::lp_cells_json(&lp),
            "s": (arbx::feeds::clock::now_ns().saturating_sub(lp.started)) as f64 / 1e9}));
        self.line(format!("  MH2 LANE PROBE ENDED ({why}): {} tries sent, {} landed (failed, as they must), fees {:.6} SOL | per cell: mh2_lane_probe_end", lp.n_sent, lp.n_landed, solf(lp.fees as i64)));
    }
    fn lp_line(&self) -> String {
        match &self.lp { None => String::new(), Some(lp) => format!(" | LANE PROBE: sent {}/{} landed {} fees {:.4}/{:.4} SOL", lp.n_sent, lp.sent.len() as u64 * lp.cfg.n as u64, lp.n_landed, solf(lp.fees as i64), solf(lp.cfg.fee_cap as i64)) }
    }
    fn lp_json(&self) -> serde_json::Value {
        match &self.lp { None => serde_json::json!({"running": false, "runs_done": self.lp_done, "held": self.ctl.lp_held}),
            Some(lp) => serde_json::json!({"running": true, "sent": lp.n_sent, "of": lp.sent.len() as u64 * lp.cfg.n as u64, "landed": lp.n_landed, "fees": lp.fees, "fee_cap": lp.cfg.fee_cap, "cells": Self::lp_cells_json(lp)}) }
    }

    /// the queued chain work is dropped (the tape replay: nothing is ever sent or asked of the chain)
    pub fn drop_cmds(&mut self) -> usize { self.q.as_mut().map_or(0, |q| { let n = q.len(); q.clear(); n }) }

    // ---- the tests' handles -------------------------------------------------------------------------------------------------------
    #[cfg(test)]
    pub fn test_take_cmds(&mut self) -> Vec<Cmd> { self.q.as_mut().map(std::mem::take).unwrap_or_default() }
    #[cfg(test)]
    pub fn test_ev(&self, ev: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == ev).cloned().collect() }
    #[cfg(test)]
    pub fn test_pos(&self, mint: &Pk) -> Option<(u64, bool, bool)> { self.pos.get(mint).map(|p| (p.id, p.exit.is_some(), p.keep_ata)) }
    #[cfg(test)]
    pub fn test_fires(&self) -> usize { self.fires.len() }
    /// the signature is a fire's copy (not a lane probe's)
    #[cfg(test)]
    pub fn test_is_copy(&self, sig: &[u8; 64]) -> bool { matches!(self.by_sig.get(sig), Some(Own::Copy(..))) || !self.lp_sigs.contains(sig) }
}

/// the mh2_trigger record
#[allow(clippy::too_many_arguments)]
fn trigger_json(id: u64, mint: &Pk, src: &'static str, d: &mh2::Decision, would: bool, why: &'static str, mode: Mode, paper: bool, fired: Option<usize>, not_sent: Option<&'static str>, a: &arbx::feeds::Arrival,
                phase: f32, t_dec: u64) -> serde_json::Value {
    let f = &d.f;
    serde_json::json!({"ev": "mh2_trigger", "kind": "mh2", "id": id, "mint": b58(mint), "src": src, "slot": a.slot, "sig": s58(&a.tx.sig), "t": a.t_rx, "feed": a.feed, "phase_ms": phase, "decision_us": (t_dec as i64 - a.t_rx as i64) as f64 / 1e3,
        "mode": mode.s(), "b": f.b, "drop": f.drop, "p0": f.p0, "p_pred": f.p_pred, "p_min": f.p_min, "ag_sol": f.ag_sol, "v0": f.v0 / 1e9, "r0": f.r0 / 1e9, "k0": f.k0, "v_after": f.v1 / 1e9, "r_after": f.r1 / 1e9,
        "k_after": f.k1, "vs": f.vs / 1e9, "ks": f.ks, "rtv": f.rtv, "act": f.act, "age": f.age, "agn": f.agn, "band": f.band, "size": f.size, "min_out": f.min_out, "limit_p": f.limit_p,
        "pass": d.pass, "would_fire": would, "why": if why.is_empty() { serde_json::Value::Null } else { why.into() }, "paper": paper, "fired": fired, "not_sent": not_sent})
}

#[cfg(test)]
#[path = "dip64_mh2_tests.rs"]
mod dip64_mh2_tests;

#[cfg(test)]
#[path = "dip66_golden_tests.rs"]
mod dip66_golden_tests;

#[cfg(test)]
#[path = "dip66_mh3_tests.rs"]
mod dip66_mh3_tests;
