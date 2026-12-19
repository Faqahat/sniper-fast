// ===================================================================================================================
// dip80 THE REACTIVE LWR3 TWIN LANDING TEST: its hot keys, its pure rules (owner OK 16 Dec 2026 ~9 PM PKT; spec
// ~/sniper-handoff/dip80/SPEC_reactive_twin.md). The engine side (the wallet, the twins' builds and writes, their landings and sells) is
// rtwin.rs; this file only PARSES, DECIDES and COUNTS (the tests drive it).
// PURPOSE: LANDING, not profit. Per accepted LWR3 pick two REAL buys (twins) from the test's OWN wallet, each on its own durable nonce, written
// back to back from the same thread (the order a coin flip), the cell drawn per pick:
//   L (lanes)   twin A = today's reactive recipe; twin B = A + the extra lanes of the leader's client (rtwin_lanes)
//   F (fee)     twin A; twin B = A's lanes with the priority fee set as a TOTAL (rtwin_fee_total: the CU price = (total - 5,000) / CU limit)
//   P (placebo) both twins A
// A = the run's per-client route (--route-by-client) minus rtwin_drop (helius-swqos: its regional Sender refuses every send since 15 Dec), v0,
// CU limit rtwin_cu_limit at CU price rtwin_cu_price, the run's loaded-data limit, every lane's own tip (never raised; one variant per tip
// family: only the landed copy pays). min_out = the quote x (1 - rtwin_slippage) (a real slippage limit: the twins must SUCCEED).
// Sell 100% rtwin_exit slots after the landing (the run's sell path: not under test).
// EVERY SETTING IS A HOT KEY of the ledger control file (--presend-live-ledger-control; re-read every ~10 s on its mtime). NO "rtwin*" KEY IN
// THE FILE = dip79 byte for byte (nothing of the test runs: no wallet read, no record, no line). Absent key = its default. A bad value: the
// old value stays + presend_live_ledger_mode {ok: false, key, err, dip80: true} + a "REFUSED" line. A change: one presend_live_ledger_mode
// {ok: true, dip80: {..new}, was: {dip80: {..old}}} + one line.
//   "rtwin": "off" | "log" | "live"     absent = off.
//        log:  the wallet / nonces / budget file are loaded and checked; every accepted LWR3 pick draws its cell and plans both twins
//              (rtwin_plan: cell, write order, the lanes of each twin, would_fire / why_not); NOTHING is sent
//        live: as log, and a pick that passes the gate (rtwin_gate) SENDS both twins. A "live" at the run's FIRST read is HELD at log (write
//              "log", then "live"); the same after a stop. Refused in a run that does not send (no --live). Live sends only once the wallet,
//              its nonce accounts (2 READY) and the budget file are loaded (the status line says "waiting" until then)
//   "rtwin_size": SOL (0, 0.05] and <= --max-sol; absent 0.01 (each twin)
//   "rtwin_slippage": 0.01..0.5; absent 0.15 (min_out = quote x (1 - x))
//   "rtwin_cells": {"L": w, "F": w, "P": w}  integers 0..1000, sum > 0; absent 70 / 15 / 15
//   "rtwin_lanes": {"<clientId>": ["<[[send]] lane>", ..], .., "other": [..]}   B-lanes' extra lanes per leader client (the leader book's
//              clientId; "other" = any client not named); 1..16 clients, 0..8 lanes each; a "-ps" lane (the live pre-send lanes: their rate
//              counters) is refused. Absent = the spec's table (rtwinctl::default_lanes) on the test's own "-tt" lanes
//   "rtwin_drop": ["<lane>", ..]  0..8 lanes left out of A and B; absent ["helius-swqos"]
//   "rtwin_cu_limit": 20000..400000; absent 100000.   "rtwin_cu_price": micro-lamports 0..100000000; absent 5000000 (A and B-lanes)
//   "rtwin_fee_total": lamports 5000..20000000 (B-fee's total fee: 5,000 + CU limit x price); absent 2005000
//   "rtwin_max_per_hour": 1..60 pairs in any rolling hour; absent 20
//   "rtwin_stop_pairs": 1..10000; absent 60: the STOP-AND-READ marker: at this many pairs (the budget file's count: across runs) the test goes
//              back to log by itself (raise the key, write "log", then "live" to go on)
//   "rtwin_loss_cap": SOL 0.01..2; absent 0.40: the HARD STOP: test spend (fees + tips + buys - sells, the budget file's: across runs) or the
//              wallet's balance drop since the budget file's first read reaches it -> back to log by itself; a pair is fired only when the
//              spend + the open pairs' worst case + this pair's worst case stays within the cap
//   "rtwin_max_open": 1..4 pairs open at once; absent 1 (one open position per twin)
//   "rtwin_lane_gap_ms": 200..60000; absent 1000: a test lane (rtwin_lanes) carries at most one twin copy per this many ms (in-engine, on top
//              of its [[send]] max_per_sec)
//   "rtwin_yield": {"<test lane>": "<live lane>", ..}  0..8; absent {"astralane-tt": "astralane-ps"} (same host + key): the test lane's copy is
//              left out while the live lane has fewer than rtwin_yield_room free rate slots this second
//   "rtwin_yield_room": 1..50; absent 2
//   "rtwin_exit": 1..8 slots after the landing; absent 1
//   "rtwin_wallet": FILE  absent /root/dip/rtwin_wallet.json: the test's OWN wallet (solana-keygen JSON, mode 0600, NEVER the trading wallet)
//   "rtwin_nonces": FILE  absent /root/dip/rtwin_nonces.txt: its durable-nonce accounts (one base58 pubkey a line; authority = that wallet)
//   "rtwin_budget": FILE  absent /root/dip/rtwin_budget.json: its own budget file (created at the first load; written after every change)
// dip83 PATH0 (owner 19 Dec 2026 "start the build"; design ~/sniper-studies/sniper-path0-1219/FINDINGS.md). EVERY dip83 KEY ABSENT = dip82c BYTE
// FOR BYTE (the same txs, the same writes, the same dip80 records; the only new record field: the trade count ahead on every landed twin).
// Their changes / refusals are their own presend_live_ledger_mode records {.., "dip83": {..}} / {ok: false, key, err, dip83: true}.
//   "rtwin_deadline_slack": 0..4   the Lighthouse slot deadline of the curve twins = the TRIGGER slot + this; absent = the run's
//              --buy-max-slot-delta N (today: trigger + 1). 0 = the buy can only land IN the trigger slot (a spill fails at the guard: fee only)
//   "rtwin_ps_deadline_slack": 0..4  the same for PumpSwap twins. NOTE: the twin test has no PumpSwap twin (LWR3 triggers are curve buys):
//              accepted, shown, changes nothing today
//   "rtwin_slip_mode": "pct" | "gate"   absent "pct" (= today: min_out = quote x (1 - rtwin_slippage))
//        gate: the POSITION GATE (gate_min_out): min_out = what our buy gets if rtwin_gate_buys buys of rtwin_gate_buy_sol SOL each land between
//              the trigger and us, x (1 - rtwin_gate_tol). On the curve (vsol, vtok) the trigger left (constant product, pump's fee on every buy):
//                  fr = (fee bps + creator bps) / 1e4; ahead = N x B / (1 + fr); vsol' = vsol + ahead; vtok' = floor(vtok x vsol / vsol')
//                  xin = floor(size / (1 + fr)); q' = floor(vtok' x xin / (vsol' + xin)); min_out = max(1, floor(q' x (1 - tol)))
//              => the twin FILLS only if the net SOL bought into the curve between the trigger and us is <= ~N x B (sells ahead give room);
//              more = it fails on chain (slippage, fee only). N = 0: only if nothing (net) bought ahead of us
//   "rtwin_gate_buys": 0..5; absent 1.   "rtwin_gate_buy_sol": SOL 0.01..20; absent 0.5 (a typical buy ahead).   "rtwin_gate_tol": 0..0.2; absent 0.005
//   "rtwin_parallel_writes": true | false  absent false (= today's order: Jito spawns, UDP, jito-h2, HTTP, then the async lanes). true: the async
//              lanes (QUIC / TPU direct / every spawned send) are dispatched FIRST (right after the Jito spawns: they run on the runtime's
//              threads in parallel with this thread's writes), then UDP, jito-h2, HTTP (fastfire::Fast::fire_opt)
//   "rtwin_cell_x": 0..1000  absent 0: the weight of cell X (drawn with rtwin_cells' L / F / P weights; 0 = never = today's draw exactly)
//   "rtwin_x": {"deadline_slack": 0..4, "slip_mode": "pct"|"gate", "gate_buys": 0..5, "parallel_writes": bool, "lanes": ["<lane>"|"direct", ..]}
//              cell X: twin A = the run-level recipe above, twin B ("B-x") = A with these overrides (+ these extra lanes, rested / yielding as
//              B-lanes'); absent {} (B-x = A)
//   lane "direct" (in rtwin_lanes / rtwin_x lanes): the run's first built [[send]] of kind "tpu" (send/tpu.rs: untipped, one QUIC uni-stream
//              to the TPU of the current leader + the next distinct ones, unstaked); not built = the lane is skipped ("not_built")
// ===================================================================================================================
use super::pslive::ps55_mh1::Kv;
use std::collections::{BTreeMap, VecDeque};

pub const K_MODE: &str = "rtwin";
pub const K_SIZE: &str = "rtwin_size";
pub const K_SLIP: &str = "rtwin_slippage";
pub const K_CELLS: &str = "rtwin_cells";
pub const K_LANES: &str = "rtwin_lanes";
pub const K_DROP: &str = "rtwin_drop";
pub const K_CUL: &str = "rtwin_cu_limit";
pub const K_CUP: &str = "rtwin_cu_price";
pub const K_FEE: &str = "rtwin_fee_total";
pub const K_HOUR: &str = "rtwin_max_per_hour";
pub const K_STOP: &str = "rtwin_stop_pairs";
pub const K_LOSS: &str = "rtwin_loss_cap";
pub const K_OPEN: &str = "rtwin_max_open";
pub const K_GAP: &str = "rtwin_lane_gap_ms";
pub const K_YIELD: &str = "rtwin_yield";
pub const K_YROOM: &str = "rtwin_yield_room";
pub const K_EXIT: &str = "rtwin_exit";
pub const K_WAL: &str = "rtwin_wallet";
pub const K_NONCES: &str = "rtwin_nonces";
pub const K_BUDGET: &str = "rtwin_budget";
pub const K_DL: &str = "rtwin_deadline_slack";
pub const K_PSDL: &str = "rtwin_ps_deadline_slack";
pub const K_SLIPM: &str = "rtwin_slip_mode";
pub const K_GBUYS: &str = "rtwin_gate_buys";
pub const K_GSOL: &str = "rtwin_gate_buy_sol";
pub const K_GTOL: &str = "rtwin_gate_tol";
pub const K_PAR: &str = "rtwin_parallel_writes";
pub const K_XW: &str = "rtwin_cell_x";
pub const K_X: &str = "rtwin_x";
/// dip83's keys (their own records: "dip83")
pub const KEYS83: [&str; 9] = [K_DL, K_PSDL, K_SLIPM, K_GBUYS, K_GSOL, K_GTOL, K_PAR, K_XW, K_X];
pub const GBUYS_DEF: u32 = 1;
pub const GSOL_DEF: u64 = 500_000_000;
pub const GTOL_DEF: f64 = 0.005;
/// the lane name that means "the run's TPU direct lane" (kind "tpu")
pub const DIRECT: &str = "direct";
pub const KEYS: [&str; 20] = [K_MODE, K_SIZE, K_SLIP, K_CELLS, K_LANES, K_DROP, K_CUL, K_CUP, K_FEE, K_HOUR, K_STOP, K_LOSS, K_OPEN, K_GAP, K_YIELD, K_YROOM, K_EXIT,
    K_WAL, K_NONCES, K_BUDGET];

pub const SIZE_DEF: u64 = 10_000_000;
pub const SIZE_MAX: u64 = 50_000_000;
pub const SLIP_DEF: f64 = 0.15;
pub const CELLS_DEF: [u32; 3] = [70, 15, 15];
pub const CUL_DEF: u32 = 100_000;
pub const CUP_DEF: u64 = 5_000_000;
pub const FEE_DEF: u64 = 2_005_000;
pub const HOUR_DEF: u32 = 20;
pub const STOP_DEF: u64 = 60;
pub const LOSS_DEF: u64 = 400_000_000;
pub const OPEN_DEF: u32 = 1;
pub const GAP_DEF: u64 = 1_000;
pub const YROOM_DEF: u32 = 2;
pub const EXIT_DEF: u64 = 1;
pub const WAL_DEF: &str = "/root/dip/rtwin_wallet.json";
pub const NONCES_DEF: &str = "/root/dip/rtwin_nonces.txt";
pub const BUDGET_DEF: &str = "/root/dip/rtwin_budget.json";
/// a tx's base fee (one signature)
pub const BASE_FEE: u64 = 5_000;
/// the reactive CU price ceiling (sendprof::PRICE_MAX_REACTIVE)
pub const PRICE_MAX: u64 = 100_000_000;
/// the lanes never allowed in the test (the live pre-send lanes' names end in "-ps": their [[send]] rate counters are T2 / RA's)
pub fn live_ps_lane(n: &str) -> bool { n.ends_with("-ps") }

/// the spec's per-client table (16 Dec): B-lanes = A + these, on the test's OWN [[send]] entries ("-tt": own rate counters)
pub fn default_lanes() -> BTreeMap<String, Vec<String>> {
    let v = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    BTreeMap::from([
        ("JitoLabs".to_string(), v(&["jito-tx-tt", "astralane-tt", "speedlanding-tt", "tpu-direct-tt"])),
        ("HarmonicAgave".to_string(), v(&["astralane-tt", "speedlanding-tt"])),
        ("HarmonicFiredancer".to_string(), v(&["astralane-tt", "speedlanding-tt"])),
        ("AgaveBam".to_string(), v(&["jito-bundle-tt", "speedlanding-tt"])),
        ("FireBAM".to_string(), v(&["astralane-tt"])),
        ("Firedancer".to_string(), v(&["tpu-direct-tt", "astralane-tt"])),
        ("other".to_string(), v(&["tpu-direct-tt", "astralane-tt"])),
    ])
}
pub fn default_yield() -> BTreeMap<String, String> { BTreeMap::from([("astralane-tt".to_string(), "astralane-ps".to_string())]) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Off, Log, Live }
impl Mode {
    pub fn s(self) -> &'static str { match self { Mode::Off => "off", Mode::Log => "log", Mode::Live => "live" } }
    pub fn parse(s: &str) -> Option<Mode> { match s { "off" => Some(Mode::Off), "log" => Some(Mode::Log), "live" => Some(Mode::Live), _ => None } }
}

/// the cell of a pair: L = A vs B-lanes, F = A vs B-fee, P = A vs A (placebo)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Cell { L, F, P, X }
impl Cell {
    pub fn s(self) -> &'static str { match self { Cell::L => "L", Cell::F => "F", Cell::P => "P", Cell::X => "X" } }
    /// twin B's recipe in this cell
    pub fn b(self) -> &'static str { match self { Cell::L => "B-lanes", Cell::F => "B-fee", Cell::P => "A", Cell::X => "B-x" } }
}

/// splitmix64 (the cell draw's and the coin flip's mixer)
pub fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}
/// the cell for a draw `r` (uniform u64) under the weights [L, F, P] (sum > 0): r mod sum falls in L's, F's or P's share
pub fn cell_draw(r: u64, w: [u32; 3]) -> Cell {
    let sum: u64 = w.iter().map(|&x| x as u64).sum();
    if sum == 0 { return Cell::P; }
    let x = r % sum;
    if x < w[0] as u64 { Cell::L } else if x < (w[0] + w[1]) as u64 { Cell::F } else { Cell::P }
}
/// dip83: the cell for a draw `r` under [L, F, P] and cell X's weight `x` (0 = cell_draw exactly: today's draw)
pub fn cell_draw_x(r: u64, w: [u32; 3], x: u32) -> Cell {
    if x == 0 { return cell_draw(r, w); }
    let sum: u64 = w.iter().map(|&v| v as u64).sum::<u64>() + x as u64;
    let v = r % sum;
    if v < w[0] as u64 { Cell::L } else if v < (w[0] + w[1]) as u64 { Cell::F } else if v < (w[0] + w[1] + w[2]) as u64 { Cell::P } else { Cell::X }
}

/// dip83: how a twin's min_out is set
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SlipMode { #[default] Pct, Gate }
impl SlipMode {
    pub fn s(self) -> &'static str { match self { SlipMode::Pct => "pct", SlipMode::Gate => "gate" } }
    pub fn parse(s: &str) -> Option<SlipMode> { match s { "pct" => Some(SlipMode::Pct), "gate" => Some(SlipMode::Gate), _ => None } }
}
/// dip83: one twin's send options (default = today: the run's deadline, pct slippage, serial writes)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Opt { pub dl: Option<u64>, pub gate: Option<u32>, pub par: bool }
impl Opt {
    pub fn is_default(&self) -> bool { *self == Opt::default() }
}
/// dip83: cell X's overrides of twin B (None = as twin A)
#[derive(Clone, Debug, PartialEq, Default)]
pub struct XOv { pub dl: Option<u64>, pub slip_mode: Option<SlipMode>, pub gate_buys: Option<u32>, pub par: Option<bool>, pub lanes: Vec<String> }
impl XOv {
    pub fn json(&self) -> serde_json::Value {
        let mut o = serde_json::Map::new();
        if let Some(v) = self.dl { o.insert("deadline_slack".into(), v.into()); }
        if let Some(v) = self.slip_mode { o.insert("slip_mode".into(), v.s().into()); }
        if let Some(v) = self.gate_buys { o.insert("gate_buys".into(), v.into()); }
        if let Some(v) = self.par { o.insert("parallel_writes".into(), v.into()); }
        if !self.lanes.is_empty() { o.insert("lanes".into(), serde_json::json!(self.lanes)); }
        serde_json::Value::Object(o)
    }
}
/// dip83 PATH0 keys (all absent = today)
#[derive(Clone, Debug, PartialEq)]
pub struct P0 { pub dl: Option<u64>, pub ps_dl: Option<u64>, pub slip_mode: SlipMode, pub gate_buys: u32, pub gate_sol: u64, pub gate_tol: f64, pub par: bool, pub x_w: u32, pub x: XOv }
impl Default for P0 {
    fn default() -> P0 { P0 { dl: None, ps_dl: None, slip_mode: SlipMode::Pct, gate_buys: GBUYS_DEF, gate_sol: GSOL_DEF, gate_tol: GTOL_DEF, par: false, x_w: 0, x: XOv::default() } }
}
impl P0 {
    /// twin A's options (every cell's A, and both twins of L / F / P)
    pub fn base(&self) -> Opt { Opt { dl: self.dl, gate: (self.slip_mode == SlipMode::Gate).then_some(self.gate_buys), par: self.par } }
    /// cell X's twin B: A with rtwin_x's overrides
    pub fn x_opt(&self) -> Opt {
        let mode = self.x.slip_mode.unwrap_or(self.slip_mode);
        let n = self.x.gate_buys.unwrap_or(self.gate_buys);
        Opt { dl: self.x.dl.or(self.dl), gate: (mode == SlipMode::Gate).then_some(n), par: self.x.par.unwrap_or(self.par) }
    }
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        vec![(K_DL, self.dl.map_or(serde_json::Value::Null, |v| v.into())), (K_PSDL, self.ps_dl.map_or(serde_json::Value::Null, |v| v.into())), (K_SLIPM, self.slip_mode.s().into()),
            (K_GBUYS, self.gate_buys.into()), (K_GSOL, sol(self.gate_sol).into()), (K_GTOL, self.gate_tol.into()), (K_PAR, self.par.into()), (K_XW, self.x_w.into()), (K_X, self.x.json())]
    }
}
/// dip83 THE POSITION GATE's min_out (pure; the formula in the header): (q', min_out) for our `size` lamports on the curve (vsol, vtok) the trigger
/// left, if `n` buys of `buy` lamports each land ahead of us; `tol` the rounding cushion
#[allow(clippy::too_many_arguments)]
pub fn gate_min_out(size: u64, vsol: u64, vtok: u64, fbps: u64, cbps: u64, n: u32, buy: u64, tol: f64) -> (u64, u64) {
    let fr = (fbps + cbps).max(1) as f64 / 1e4;
    let ahead = ((n as u64 as f64) * buy as f64 / (1.0 + fr)) as u128;
    let vs2 = vsol as u128 + ahead;
    let vt2 = if vs2 == 0 { 0 } else { vtok as u128 * vsol as u128 / vs2 };
    let xin = (size as f64 / (1.0 + fr)) as u128;
    let q = if vs2 + xin == 0 { 0 } else { (vt2 * xin / (vs2 + xin)) as u64 };
    (q, ((q as f64 * (1.0 - tol)).floor() as u64).max(1))
}
/// dip83: one twin's (quote, min_out): pct = quote_min_out (today); gate = gate_min_out with the keys' buy size / cushion
#[allow(clippy::too_many_arguments)]
pub fn twin_min_out(o: &Opt, k: &Keys, vsol: u64, vtok: u64, fbps: u64, cbps: u64) -> (u64, u64) {
    match o.gate {
        None => quote_min_out(k.size, vsol, vtok, fbps, cbps, k.slip),
        Some(n) => {
            let (q, _) = quote_min_out(k.size, vsol, vtok, fbps, cbps, k.slip);
            (q, gate_min_out(k.size, vsol, vtok, fbps, cbps, n, k.p0.gate_sol, k.p0.gate_tol).1)
        }
    }
}
/// dip83: the deadline slot of a buy on a trigger in `slot`: slot + the slack (None: the run's N; guard off: None)
pub fn deadline_of(slot: u64, slack: Option<u64>, run_n: Option<u64>) -> Option<u64> { run_n.map(|n| slot + slack.unwrap_or(n)) }

/// a CU price (micro-lamports / CU) whose total fee (5,000 + limit x price / 10^6) is `total` at CU limit `limit` (rounded down: never above)
pub fn fee_price(total: u64, limit: u32) -> u64 { if limit == 0 { 0 } else { (total.saturating_sub(BASE_FEE) as u128 * 1_000_000 / limit as u128) as u64 } }
/// the total fee of one landed tx at (limit, price): 5,000 + limit x price / 10^6
pub fn total_fee(limit: u32, price: u64) -> u64 { BASE_FEE + (limit as u128 * price as u128 / 1_000_000) as u64 }
/// the tokens `size` lamports buy on the curve (vsol, vtok) after the fees (bps), and min_out = floor(quote x (1 - slip)), at least 1
pub fn quote_min_out(size: u64, vsol: u64, vtok: u64, fbps: u64, cbps: u64, slip: f64) -> (u64, u64) {
    let fr = (fbps + cbps).max(1) as f64 / 1e4;
    let xin = (size as f64 / (1.0 + fr)) as u128;
    let q = if vsol == 0 && xin == 0 { 0 } else { (vtok as u128 * xin / (vsol as u128 + xin)) as u64 };
    (q, ((q as f64 * (1.0 - slip)).floor() as u64).max(1))
}
/// B-lanes' extra lanes for the leaders of the trigger slot and the next one (a client not in the table: "other"), in table order, each once,
/// minus `drop`
pub fn b_lanes(table: &BTreeMap<String, Vec<String>>, clients: &[&str], drop: &[String]) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for c in clients {
        if c.is_empty() { continue; }
        for l in table.get(*c).or_else(|| table.get("other")).into_iter().flatten() {
            if !v.contains(l) && !drop.contains(l) { v.push(l.clone()); }
        }
    }
    v
}

/// one twin's recipe: its name, its CU limit / price, the extra lanes it adds to A's route
#[derive(Clone, Debug, PartialEq)]
pub struct Recipe { pub name: &'static str, pub cu_limit: u32, pub cu_price: u64, pub extra: Vec<String>, pub opt: Opt }
impl Recipe {
    pub fn total_fee(&self) -> u64 { total_fee(self.cu_limit, self.cu_price) }
    pub fn json(&self) -> serde_json::Value {
        let mut j = serde_json::json!({"recipe": self.name, "cu_limit": self.cu_limit, "cu_price": self.cu_price, "total_fee": self.total_fee(), "extra_lanes": self.extra});
        // dip83: only a non-default twin says its options (default: the dip80 record byte for byte)
        if !self.opt.is_default() {
            j["deadline_slack"] = self.opt.dl.map_or(serde_json::Value::Null, |v| v.into());
            j["slip_mode"] = if self.opt.gate.is_some() { "gate" } else { "pct" }.into();
            j["gate_buys"] = self.opt.gate.map_or(serde_json::Value::Null, |v| v.into());
            j["parallel_writes"] = self.opt.par.into();
        }
        j
    }
}
/// the two recipes of a cell: [A, B] (P: [A, A]); `clients`: the trigger slot's leader client and the next slot's
pub fn recipes(cell: Cell, k: &Keys, clients: &[&str]) -> [Recipe; 2] {
    let o = k.p0.base();
    let a = Recipe { name: "A", cu_limit: k.cu_limit, cu_price: k.cu_price, extra: Vec::new(), opt: o };
    let b = match cell {
        Cell::L => Recipe { name: "B-lanes", cu_limit: k.cu_limit, cu_price: k.cu_price, extra: b_lanes(&k.lanes, clients, &k.drop), opt: o },
        Cell::F => Recipe { name: "B-fee", cu_limit: k.cu_limit, cu_price: fee_price(k.fee_total, k.cu_limit), extra: Vec::new(), opt: o },
        Cell::P => a.clone(),
        Cell::X => Recipe { name: "B-x", cu_limit: k.cu_limit, cu_price: k.cu_price,
            extra: k.p0.x.lanes.iter().filter(|l| !k.drop.contains(l)).cloned().collect(), opt: k.p0.x_opt() },
    };
    [a, b]
}

#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    pub size: u64, pub slip: f64, pub cells: [u32; 3], pub lanes: BTreeMap<String, Vec<String>>, pub drop: Vec<String>, pub cu_limit: u32, pub cu_price: u64,
    pub fee_total: u64, pub max_hour: u32, pub stop_pairs: u64, pub loss_cap: u64, pub max_open: u32, pub lane_gap_ms: u64, pub yld: BTreeMap<String, String>,
    pub yield_room: u32, pub exit: u64, pub wallet: String, pub nonces: String, pub budget: String,
    /// dip83 PATH0
    pub p0: P0,
}
impl Keys {
    pub fn defaults(cap: u64) -> Keys {
        Keys { size: SIZE_DEF.min(cap), slip: SLIP_DEF, cells: CELLS_DEF, lanes: default_lanes(), drop: vec!["helius-swqos".into()], cu_limit: CUL_DEF, cu_price: CUP_DEF,
            fee_total: FEE_DEF, max_hour: HOUR_DEF, stop_pairs: STOP_DEF, loss_cap: LOSS_DEF, max_open: OPEN_DEF, lane_gap_ms: GAP_DEF, yld: default_yield(),
            yield_room: YROOM_DEF, exit: EXIT_DEF, wallet: WAL_DEF.into(), nonces: NONCES_DEF.into(), budget: BUDGET_DEF.into(), p0: P0::default() }
    }
    /// the most one pair can cost (lamports): two twins, each its whole size lost + the larger recipe's total fee + the largest tip a variant
    /// can carry (0.01 SOL: sendprof::TIP_MAX) — the hard stop's reservation per open pair
    pub fn pair_worst(&self) -> u64 { 2 * (self.size + total_fee(self.cu_limit, self.cu_price.max(fee_price(self.fee_total, self.cu_limit))) + 10_000_000) }
}
fn sol(l: u64) -> f64 { l as f64 / 1e9 }

#[derive(Debug, PartialEq)]
pub struct Ctl {
    pub mode: Kv<Mode>, pub size: Kv<u64>, pub slip: Kv<f64>, pub cells: Kv<[u32; 3]>, pub lanes: Kv<BTreeMap<String, Vec<String>>>, pub drop: Kv<Vec<String>>,
    pub cul: Kv<u32>, pub cup: Kv<u64>, pub fee: Kv<u64>, pub hour: Kv<u32>, pub stop: Kv<u64>, pub loss: Kv<u64>, pub open: Kv<u32>, pub gap: Kv<u64>,
    pub yld: Kv<BTreeMap<String, String>>, pub yroom: Kv<u32>, pub exit: Kv<u64>, pub wal: Kv<String>, pub nonces: Kv<String>, pub budget: Kv<String>,
    pub dl: Kv<u64>, pub psdl: Kv<u64>, pub slipm: Kv<SlipMode>, pub gbuys: Kv<u32>, pub gsol: Kv<u64>, pub gtol: Kv<f64>, pub par: Kv<bool>, pub xw: Kv<u32>, pub x: Kv<XOv>,
    pub errs: Vec<(&'static str, String)>, pub any: bool,
}
type O<'a> = &'a serde_json::Map<String, serde_json::Value>;
fn get<'a>(o: O<'a>, k: &str) -> Option<&'a serde_json::Value> { o.get(k).filter(|x| !x.is_null()) }
fn kv<T>(o: O, k: &'static str, errs: &mut Vec<(&'static str, String)>, want: &str, f: impl Fn(&serde_json::Value) -> Option<T>) -> Kv<T> {
    match get(o, k) { None => Kv::Absent, Some(x) => match f(x) { Some(v) => Kv::Val(v), None => { errs.push((k, format!("\"{k}\": {x} ({want})"))); Kv::Bad } } }
}
fn num_in(x: &serde_json::Value, lo: f64, hi: f64) -> Option<f64> { x.as_f64().filter(|f| f.is_finite() && *f >= lo && *f <= hi) }
fn int_in(x: &serde_json::Value, lo: u64, hi: u64) -> Option<u64> { x.as_u64().filter(|n| (lo..=hi).contains(n)) }
fn path_of(x: &serde_json::Value) -> Option<String> { x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from) }
fn lane_name(x: &serde_json::Value) -> Option<String> {
    x.as_str().map(str::trim).filter(|s| !s.is_empty() && s.len() <= 32 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')).map(String::from)
}
fn cells_of(x: &serde_json::Value) -> Option<[u32; 3]> {
    let o = x.as_object()?;
    if o.keys().any(|k| !matches!(k.as_str(), "L" | "F" | "P")) { return None; }
    let w = |k: &str| match o.get(k) { None => Some(0u32), Some(v) => v.as_u64().filter(|n| *n <= 1000).map(|n| n as u32) };
    let c = [w("L")?, w("F")?, w("P")?];
    (c.iter().sum::<u32>() > 0).then_some(c)
}
fn lanes_of(x: &serde_json::Value) -> Option<BTreeMap<String, Vec<String>>> {
    let o = x.as_object()?;
    if o.is_empty() || o.len() > 16 { return None; }
    let mut m = BTreeMap::new();
    for (c, v) in o {
        let c = c.trim();
        if c.is_empty() || c.len() > 32 { return None; }
        let a = v.as_array()?;
        if a.len() > 8 { return None; }
        let mut ls: Vec<String> = Vec::new();
        for l in a { let n = lane_name(l)?; if live_ps_lane(&n) { return None; } if !ls.contains(&n) { ls.push(n); } }
        m.insert(c.to_string(), ls);
    }
    Some(m)
}
fn drop_of(x: &serde_json::Value) -> Option<Vec<String>> {
    let a = x.as_array()?;
    if a.len() > 8 { return None; }
    let mut v: Vec<String> = Vec::new();
    for l in a { let n = lane_name(l)?; if !v.contains(&n) { v.push(n); } }
    Some(v)
}
fn x_of(x: &serde_json::Value) -> Option<XOv> {
    let o = x.as_object()?;
    let mut v = XOv::default();
    for (k, x) in o {
        match k.as_str() {
            "deadline_slack" => v.dl = Some(int_in(x, 0, 4)?),
            "slip_mode" => v.slip_mode = Some(x.as_str().and_then(SlipMode::parse)?),
            "gate_buys" => v.gate_buys = Some(int_in(x, 0, 5)? as u32),
            "parallel_writes" => v.par = Some(x.as_bool()?),
            "lanes" => {
                let a = x.as_array()?;
                if a.len() > 8 { return None; }
                for l in a { let n = lane_name(l)?; if live_ps_lane(&n) { return None; } if !v.lanes.contains(&n) { v.lanes.push(n); } }
            }
            _ => return None,
        }
    }
    Some(v)
}
fn yield_of(x: &serde_json::Value) -> Option<BTreeMap<String, String>> {
    let o = x.as_object()?;
    if o.len() > 8 { return None; }
    let mut m = BTreeMap::new();
    for (t, l) in o {
        let t = lane_name(&serde_json::Value::String(t.clone()))?;
        if live_ps_lane(&t) { return None; }
        m.insert(t, lane_name(l)?);
    }
    Some(m)
}

/// the control file's rtwin keys (pure). `cap`: --max-sol (lamports) when the run sends, else u64::MAX. Err: not a JSON object
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut e = Vec::new();
    let hi = SIZE_MAX.min(cap);
    let size_want = format!("SOL, above 0 and <= {}{}", hi as f64 / 1e9, if hi < SIZE_MAX { " = --max-sol" } else { "" });
    let c = Ctl {
        mode: kv(o, K_MODE, &mut e, "off | log | live", |x| x.as_str().and_then(Mode::parse)),
        size: kv(o, K_SIZE, &mut e, &size_want, |x| x.as_f64().filter(|f| f.is_finite() && *f > 0.0).map(|f| (f * 1e9).round()).filter(|l| *l >= 1.0 && *l <= hi as f64).map(|l| l as u64)),
        slip: kv(o, K_SLIP, &mut e, "a share, 0.01..0.5", |x| num_in(x, 0.01, 0.5)),
        cells: kv(o, K_CELLS, &mut e, "{\"L\": w, \"F\": w, \"P\": w}, integers 0..1000, sum above 0", cells_of),
        lanes: kv(o, K_LANES, &mut e, "{\"<clientId>\": [\"<lane>\", ..]}: 1..16 clients, 0..8 lane names each, never a \"-ps\" lane (the live pre-send lanes)", lanes_of),
        drop: kv(o, K_DROP, &mut e, "[\"<lane>\", ..]: 0..8 lane names", drop_of),
        cul: kv(o, K_CUL, &mut e, "an integer 20000..400000", |x| int_in(x, 20_000, 400_000).map(|n| n as u32)),
        cup: kv(o, K_CUP, &mut e, "micro-lamports per CU, an integer 0..100000000", |x| int_in(x, 0, PRICE_MAX)),
        fee: kv(o, K_FEE, &mut e, "lamports, an integer 5000..20000000 (5,000 + CU limit x price)", |x| int_in(x, BASE_FEE, 20_000_000)),
        hour: kv(o, K_HOUR, &mut e, "pairs per rolling hour, an integer 1..60", |x| int_in(x, 1, 60).map(|n| n as u32)),
        stop: kv(o, K_STOP, &mut e, "pairs, an integer 1..10000", |x| int_in(x, 1, 10_000)),
        loss: kv(o, K_LOSS, &mut e, "SOL, 0.01..2", |x| num_in(x, 0.01, 2.0).map(|f| (f * 1e9).round() as u64)),
        open: kv(o, K_OPEN, &mut e, "pairs open at once, an integer 1..4", |x| int_in(x, 1, 4).map(|n| n as u32)),
        gap: kv(o, K_GAP, &mut e, "ms, an integer 200..60000", |x| int_in(x, 200, 60_000)),
        yld: kv(o, K_YIELD, &mut e, "{\"<test lane>\": \"<live lane>\"}: 0..8 entries, the test lane never a \"-ps\" lane", yield_of),
        yroom: kv(o, K_YROOM, &mut e, "free rate slots, an integer 1..50", |x| int_in(x, 1, 50).map(|n| n as u32)),
        exit: kv(o, K_EXIT, &mut e, "slots after the landing, an integer 1..8", |x| int_in(x, 1, 8)),
        wal: kv(o, K_WAL, &mut e, "a file path", path_of),
        nonces: kv(o, K_NONCES, &mut e, "a file path", path_of),
        budget: kv(o, K_BUDGET, &mut e, "a file path", path_of),
        dl: kv(o, K_DL, &mut e, "slots after the trigger slot, an integer 0..4", |x| int_in(x, 0, 4)),
        psdl: kv(o, K_PSDL, &mut e, "slots after the trigger slot, an integer 0..4", |x| int_in(x, 0, 4)),
        slipm: kv(o, K_SLIPM, &mut e, "pct | gate", |x| x.as_str().and_then(SlipMode::parse)),
        gbuys: kv(o, K_GBUYS, &mut e, "buys ahead, an integer 0..5", |x| int_in(x, 0, 5).map(|n| n as u32)),
        gsol: kv(o, K_GSOL, &mut e, "SOL, 0.01..20", |x| num_in(x, 0.01, 20.0).map(|f| (f * 1e9).round() as u64)),
        gtol: kv(o, K_GTOL, &mut e, "a share, 0..0.2", |x| num_in(x, 0.0, 0.2)),
        par: kv(o, K_PAR, &mut e, "true | false", |x| x.as_bool()),
        xw: kv(o, K_XW, &mut e, "a weight, an integer 0..1000", |x| int_in(x, 0, 1000).map(|n| n as u32)),
        x: kv(o, K_X, &mut e, "{\"deadline_slack\": 0..4, \"slip_mode\": \"pct\"|\"gate\", \"gate_buys\": 0..5, \"parallel_writes\": bool, \"lanes\": [0..8 lane names, never \"-ps\"]}", x_of),
        errs: Vec::new(), any: KEYS.iter().chain(KEYS83.iter()).any(|k| get(o, k).is_some()),
    };
    Ok(Ctl { errs: e, ..c })
}

#[derive(Debug, Clone)]
pub struct Out { pub rec: serde_json::Value, pub line: String, pub alert: Option<(&'static str, String)> }

/// the keys' state (the mode is the caller's)
pub fn state_of(mode: Mode, k: &Keys) -> Vec<(&'static str, serde_json::Value)> {
    vec![(K_MODE, mode.s().into()), (K_SIZE, sol(k.size).into()), (K_SLIP, k.slip.into()), (K_CELLS, serde_json::json!({"L": k.cells[0], "F": k.cells[1], "P": k.cells[2]})),
        (K_LANES, serde_json::json!(k.lanes)), (K_DROP, serde_json::json!(k.drop)), (K_CUL, k.cu_limit.into()), (K_CUP, k.cu_price.into()), (K_FEE, k.fee_total.into()),
        (K_HOUR, k.max_hour.into()), (K_STOP, k.stop_pairs.into()), (K_LOSS, sol(k.loss_cap).into()), (K_OPEN, k.max_open.into()), (K_GAP, k.lane_gap_ms.into()),
        (K_YIELD, serde_json::json!(k.yld)), (K_YROOM, k.yield_room.into()), (K_EXIT, k.exit.into()), (K_WAL, k.wallet.clone().into()), (K_NONCES, k.nonces.clone().into()),
        (K_BUDGET, k.budget.clone().into())]
}

/// the control half of the test: the mode (held / refused as the other arms), the keys, the stop latch. Nothing of it acts while no
/// rtwin key was ever in the file
pub struct RtCtl {
    pub can_send: bool, pub cap: u64, pub mode: Mode, pub held: bool, first_done: bool, pub k: Keys, pub used: bool,
    /// the stop that sent it back to log (loss_cap / stop_pairs / unsold / ...) and how many times
    pub latch: Option<&'static str>, pub trips: u64,
    pub ctl_changes: u64, pub ctl_errors: u64,
    pub ctl: Option<(String, Option<std::time::SystemTime>, std::time::Instant)>,
    pub hist: VecDeque<String>,
}
impl RtCtl {
    pub fn new(can_send: bool, cap: u64, ctl: Option<String>) -> RtCtl {
        RtCtl { can_send, cap, mode: Mode::Off, held: false, first_done: false, k: Keys::defaults(cap), used: false, latch: None, trips: 0, ctl_changes: 0, ctl_errors: 0,
            ctl: ctl.map(|p| (p, None, std::time::Instant::now())), hist: VecDeque::new() }
    }
    #[inline]
    pub fn on(&self) -> bool { self.mode != Mode::Off }
    pub fn live(&self) -> bool { self.mode == Mode::Live }
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> { state_of(self.mode, &self.k) }

    /// the control file's rtwin keys (`got`: ctl_parse of the file; a missing file = "{}")
    pub fn apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) -> Vec<Out> {
        let mut out = Vec::new();
        let Ok(c) = got else { return out };
        let first = !self.first_done;
        self.first_done = true;
        let now = arbx::feeds::clock::now_ns();
        if c.any { self.used = true; }
        for (k, e) in &c.errs {
            self.ctl_errors += 1;
            let tag = if KEYS83.contains(k) { "dip83" } else { "dip80" };
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, tag: true, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES {tag}: \"{k}\" REFUSED ({e}): the old value stays"), alert: None });
        }
        let was = self.state();
        let was83 = self.k.p0.state();
        let was_mode = self.mode;
        let mut want = match c.mode { Kv::Absent => Mode::Off, Kv::Val(m) => m, Kv::Bad => self.mode };
        match c.mode {
            Kv::Val(Mode::Live) => { if first { self.held = true; } if self.held { want = Mode::Log; } }
            Kv::Bad => {}
            _ => self.held = false,
        }
        if first && c.mode == Kv::Val(Mode::Live) {
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_MODE, "err": "held", "kept": "log", "path": path, "dip80": true, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip80: \"{K_MODE}\": \"live\" HELD at log: it was in the control file when the run started (write \"log\", then \"live\")"),
                alert: None });
        }
        if want == Mode::Live && !self.can_send {
            self.ctl_errors += 1;
            let e = "the run does not send (started without --live / the FAST path): live is refused";
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_MODE, "err": e, "kept": "log", "path": path, "dip80": true, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip80: \"{K_MODE}\": \"live\" REFUSED ({e}): log"), alert: None });
            want = Mode::Log;
        }
        self.mode = want;
        let d = Keys::defaults(self.cap);
        fn pick<T: Clone>(v: &Kv<T>, def: T, old: T) -> T { match v { Kv::Absent => def, Kv::Val(x) => x.clone(), Kv::Bad => old } }
        let k = self.k.clone();
        let mut nk = Keys {
            size: pick(&c.size, d.size, k.size), slip: pick(&c.slip, d.slip, k.slip), cells: pick(&c.cells, d.cells, k.cells), lanes: pick(&c.lanes, d.lanes.clone(), k.lanes.clone()),
            drop: pick(&c.drop, d.drop.clone(), k.drop.clone()), cu_limit: pick(&c.cul, d.cu_limit, k.cu_limit), cu_price: pick(&c.cup, d.cu_price, k.cu_price),
            fee_total: pick(&c.fee, d.fee_total, k.fee_total), max_hour: pick(&c.hour, d.max_hour, k.max_hour), stop_pairs: pick(&c.stop, d.stop_pairs, k.stop_pairs),
            loss_cap: pick(&c.loss, d.loss_cap, k.loss_cap), max_open: pick(&c.open, d.max_open, k.max_open), lane_gap_ms: pick(&c.gap, d.lane_gap_ms, k.lane_gap_ms),
            yld: pick(&c.yld, d.yld.clone(), k.yld.clone()), yield_room: pick(&c.yroom, d.yield_room, k.yield_room), exit: pick(&c.exit, d.exit, k.exit),
            wallet: pick(&c.wal, d.wallet.clone(), k.wallet.clone()), nonces: pick(&c.nonces, d.nonces.clone(), k.nonces.clone()), budget: pick(&c.budget, d.budget.clone(), k.budget.clone()),
            p0: P0 {
                dl: match &c.dl { Kv::Absent => None, Kv::Val(v) => Some(*v), Kv::Bad => k.p0.dl },
                ps_dl: match &c.psdl { Kv::Absent => None, Kv::Val(v) => Some(*v), Kv::Bad => k.p0.ps_dl },
                slip_mode: pick(&c.slipm, d.p0.slip_mode, k.p0.slip_mode), gate_buys: pick(&c.gbuys, d.p0.gate_buys, k.p0.gate_buys), gate_sol: pick(&c.gsol, d.p0.gate_sol, k.p0.gate_sol),
                gate_tol: pick(&c.gtol, d.p0.gate_tol, k.p0.gate_tol), par: pick(&c.par, d.p0.par, k.p0.par), x_w: pick(&c.xw, d.p0.x_w, k.p0.x_w), x: pick(&c.x, d.p0.x.clone(), k.p0.x.clone()),
            },
        };
        // together: B-fee's CU price within the reactive ceiling; a fee total below A's would make B-fee CHEAPER than A (the test asks "more")
        let fp = fee_price(nk.fee_total, nk.cu_limit);
        let combo = if fp > PRICE_MAX { Some(format!("{K_FEE} {} at {K_CUL} {} = CU price {fp} > {PRICE_MAX}", nk.fee_total, nk.cu_limit)) }
            else if nk.fee_total < total_fee(nk.cu_limit, nk.cu_price) { Some(format!("{K_FEE} {} is below A's total fee {} ({K_CUL} {} x {K_CUP} {})", nk.fee_total, total_fee(nk.cu_limit, nk.cu_price), nk.cu_limit, nk.cu_price)) }
            else { None };
        if let Some(e) = combo {
            self.ctl_errors += 1;
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_FEE, "err": e, "path": path, "dip80": true, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip80: \"{K_FEE}\" REFUSED ({e}): the old fee keys stay"), alert: None });
            nk.fee_total = k.fee_total; nk.cu_limit = k.cu_limit; nk.cu_price = k.cu_price;
        }
        self.k = nk;
        // dip83: its keys' change: its own record (the dip80 record below stays dip82c's)
        let now83 = self.k.p0.state();
        let ch83: Vec<usize> = (0..now83.len()).filter(|i| was83[*i].1 != now83[*i].1).collect();
        if !ch83.is_empty() {
            self.ctl_changes += 1;
            let obj = |s: &[(&'static str, serde_json::Value)]| serde_json::Value::Object(ch83.iter().map(|i| (s[*i].0.to_string(), s[*i].1.clone())).collect());
            let what = ch83.iter().map(|i| format!("{} {} -> {}", was83[*i].0, was83[*i].1, now83[*i].1)).collect::<Vec<_>>().join(", ");
            self.note_hist(&what);
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip83": obj(&now83), "was": {"dip83": obj(&was83)}, "path": path, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip83: {what} ({path})"), alert: None });
        }
        let now_s = self.state();
        let ch: Vec<usize> = (0..now_s.len()).filter(|i| was[*i].1 != now_s[*i].1).collect();
        if !ch.is_empty() {
            self.ctl_changes += 1;
            let obj = |s: &[(&'static str, serde_json::Value)]| serde_json::Value::Object(ch.iter().map(|i| (s[*i].0.to_string(), s[*i].1.clone())).collect());
            let what = ch.iter().map(|i| format!("{} {} -> {}", was[*i].0, was[*i].1, now_s[*i].1)).collect::<Vec<_>>().join(", ");
            self.note_hist(&what);
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip80": obj(&now_s), "was": {"dip80": obj(&was)}, "path": path, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip80: {what} ({path}){}", match (was_mode, self.mode) {
                    (a, b) if a == b => String::new(),
                    (_, Mode::Live) => format!(" | RTWIN LIVE: every accepted LWR3 pick that passes the gate SENDS two {:.3} SOL twins from the test wallet (cells L/F/P {}/{}/{}, <= {} pairs/hour, stop-and-read at {} pairs, hard stop at -{:.2} SOL)",
                        sol(self.k.size), self.k.cells[0], self.k.cells[1], self.k.cells[2], self.k.max_hour, self.k.stop_pairs, sol(self.k.loss_cap)),
                    (_, Mode::Log) => " | RTWIN LOG: the test wallet / nonces / budget file are loaded and checked; every accepted LWR3 pick is planned (rtwin_plan); nothing sent".to_string(),
                    (_, Mode::Off) => " | RTWIN OFF: nothing of the twin test runs (an open twin position finishes its sell)".to_string(),
                }), alert: None });
        }
        if self.mode == Mode::Live && was_mode != Mode::Live { self.latch = None; }
        out
    }

    pub fn note_hist(&mut self, what: &str) {
        let s = arbx::feeds::clock::now_ns() / 1_000_000_000;
        self.hist.push_back(format!("{:02}:{:02}:{:02}Z {what}", (s / 3600) % 24, (s / 60) % 60, s % 60));
        while self.hist.len() > 20 { self.hist.pop_front(); }
    }

    /// a stop: back to log by itself, HELD (write "log", then "live" to go on); the records, the line, the Telegram alert
    pub fn stop(&mut self, why: &'static str, what: String, extra: serde_json::Value) -> Vec<Out> {
        if self.mode != Mode::Live { return Vec::new(); }
        self.latch = Some(why); self.trips += 1; self.held = true; self.mode = Mode::Log; self.ctl_changes += 1;
        self.note_hist(&format!("rtwin \"live\" -> \"log\" (stop {why})"));
        let now = arbx::feeds::clock::now_ns();
        vec![
            Out { rec: serde_json::json!({"ev": "rtwin_stop", "stop": why, "what": what, "mode": "live", "state": extra, "t": now}),
                  line: format!("  RTWIN STOP ({why}: {what}): the twin test goes back to LOG by itself; an open twin position finishes its sell. To continue: read the results, raise the key if wanted, write \"{K_MODE}\": \"log\", then \"live\""),
                  alert: Some((why, what)) },
            Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip80": {K_MODE: "log"}, "was": {"dip80": {K_MODE: "live"}}, "stop": why, "path": serde_json::Value::Null, "t": now}),
                  line: format!("  PRESEND LIVE LEDGER MODES dip80: {K_MODE} \"live\" -> \"log\" (stop {why})"), alert: None },
        ]
    }

    /// the control file (every ~10 s on its mtime; `force`: now)
    pub fn check(&mut self, force: bool) -> Vec<Out> {
        let Some((path, mt0, at)) = self.ctl.clone() else { return Vec::new() };
        if !force && at.elapsed() < std::time::Duration::from_secs(10) { return Vec::new(); }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.ctl.as_mut() { c.2 = std::time::Instant::now(); }
        if !(force || mt != mt0) { return Vec::new(); }
        if let Some(c) = self.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, self.cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", self.cap), Err(e) => Err(e.to_string()) };
        self.apply(got, &path)
    }
}

// ---- the budget file (the test's own; across runs) ---------------------------------------------------------------------------------
/// the test's spend book. `spent` = fees + tips + buys - sells (lamports; negative = the test made money); `pairs` = pairs fired (the
/// stop-and-read count); `start_bal` = the wallet's balance at the file's first load (the balance check's base)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Budget {
    pub wallet: String, pub pairs: u64, pub twins: u64, pub landed: u64, pub spent: i64, pub fees: u64, pub tips: u64, pub buys: u64, pub sells: u64,
    pub start_bal: Option<u64>, pub last_bal: Option<u64>, pub stop: Option<String>, pub created: u64, pub updated: u64,
}
impl Budget {
    pub fn new(wallet: &str, now_s: u64) -> Budget { Budget { wallet: wallet.into(), created: now_s, updated: now_s, ..Default::default() } }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"rtwin_budget": 1, "wallet": self.wallet, "pairs": self.pairs, "twins": self.twins, "landed": self.landed, "spent": self.spent, "fees": self.fees,
            "tips": self.tips, "buys": self.buys, "sells": self.sells, "start_bal": self.start_bal, "last_bal": self.last_bal, "stop": self.stop, "created": self.created,
            "updated": self.updated})
    }
    pub fn from_json(b: &[u8]) -> std::result::Result<Budget, String> {
        let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
        if v["rtwin_budget"].as_u64() != Some(1) { return Err("not an rtwin budget file (\"rtwin_budget\": 1 missing)".into()); }
        let u = |k: &str| -> std::result::Result<u64, String> { v[k].as_u64().ok_or_else(|| format!("\"{k}\" is not a non-negative integer")) };
        Ok(Budget { wallet: v["wallet"].as_str().ok_or("\"wallet\" missing")?.to_string(), pairs: u("pairs")?, twins: u("twins")?, landed: u("landed")?,
            spent: v["spent"].as_i64().ok_or("\"spent\" is not an integer")?, fees: u("fees")?, tips: u("tips")?, buys: u("buys")?, sells: u("sells")?,
            start_bal: v["start_bal"].as_u64(), last_bal: v["last_bal"].as_u64(), stop: v["stop"].as_str().map(String::from), created: u("created")?, updated: u("updated")? })
    }
    /// the balance drop since the first load (lamports; 0 without both reads)
    pub fn bal_drop(&self) -> i64 { match (self.start_bal, self.last_bal) { (Some(a), Some(b)) => a as i64 - b as i64, _ => 0 } }
}

// ---- the gate (pure) ---------------------------------------------------------------------------------------------------------------
/// everything one pick's twins are checked against (the caller fills it from the engine's state)
#[derive(Clone, Debug, Default)]
pub struct Gate {
    /// the LWR3 pick was accepted (not within its gap)
    pub accepted: bool,
    /// the launch's accounts (create_v2, a kind our buy takes); None: not held
    pub launch: Option<(bool, bool)>,
    pub skip_client: bool, pub no_fire: bool, pub paused: bool, pub blocklisted: bool,
    /// the trading wallet holds / plans the token (open position, pre-send arm): the test stays off it
    pub main_on_token: Option<&'static str>,
    /// the wallet + its nonce pool + the budget file are loaded; READY nonce accounts
    pub ready: bool, pub nonces_ready: usize,
    /// open pairs, pairs in the last hour, pairs fired so far (the budget file's)
    pub open_pairs: u32, pub hour_n: u32, pub pairs: u64,
    /// the spend so far, the open pairs' worst case, this pair's worst case, the balance drop (lamports)
    pub spent: i64, pub reserved: u64, pub pair_worst: u64, pub bal_drop: i64,
    /// the wallet's last balance (None: not read yet)
    pub bal: Option<u64>,
    /// the mode sends (live), the run can fire
    pub live: bool, pub can_fire: bool,
}
/// why a pick's twins do not go (None: they do). The order: the pick, the token, the run, the test's own state, its caps
pub fn gate_why(g: &Gate, k: &Keys) -> Option<&'static str> {
    if !g.accepted { return Some("gap"); }
    let Some((v2, kind_ok)) = g.launch else { return Some("no_launch_accounts") };
    if !v2 { return Some("legacy_create"); }
    if !kind_ok { return Some("non_vanilla"); }
    if g.skip_client { return Some("skip_client"); }
    if g.no_fire { return Some("no_new_buys"); }
    if g.paused { return Some("paused"); }
    if g.blocklisted { return Some("blocklist"); }
    if let Some(w) = g.main_on_token { return Some(w); }
    if !g.ready { return Some("not_ready"); }
    if g.nonces_ready < 2 { return Some("no_nonce"); }
    if g.open_pairs >= k.max_open { return Some("max_open"); }
    if g.hour_n >= k.max_hour { return Some("max_per_hour"); }
    if g.pairs >= k.stop_pairs { return Some("stop_pairs"); }
    if g.spent.max(g.bal_drop) + g.reserved as i64 + g.pair_worst as i64 > k.loss_cap as i64 { return Some("loss_cap"); }
    if g.bal.is_some_and(|b| b < 2 * k.size + 20_000_000) { return Some("balance"); }
    if g.live && !g.can_fire { return Some("run_not_live"); }
    None
}
/// the hard stop / the stop-and-read marker after a change of the budget (None: neither)
pub fn stop_why(b: &Budget, k: &Keys) -> Option<(&'static str, String)> {
    if b.spent >= k.loss_cap as i64 { return Some(("loss_cap", format!("test spend {:.4} SOL >= {:.4}", b.spent as f64 / 1e9, sol(k.loss_cap)))); }
    if b.bal_drop() >= k.loss_cap as i64 { return Some(("loss_cap_balance", format!("wallet balance down {:.4} SOL >= {:.4}", b.bal_drop() as f64 / 1e9, sol(k.loss_cap)))); }
    if b.pairs >= k.stop_pairs { return Some(("stop_pairs", format!("{} pairs >= {} (the stop-and-read marker)", b.pairs, k.stop_pairs))); }
    None
}

/// pairs in the last hour (`times`: their fire times, ns; older ones are dropped)
pub fn hour_count(times: &mut VecDeque<u64>, now: u64) -> u32 {
    while times.front().is_some_and(|&t| now.saturating_sub(t) >= 3_600_000_000_000) { times.pop_front(); }
    times.len() as u32
}

/// one test lane's copy in a twin: kept, or why it is left out (the lane is not built in this run, it carried a copy less than
/// rtwin_lane_gap_ms ago, its live twin lane is short of free rate slots)
pub fn lane_skip(built: bool, last_ms_ago: Option<u64>, gap_ms: u64, yield_room: Option<(usize, usize)>, need: u32) -> Option<&'static str> {
    if !built { return Some("not_built"); }
    if last_ms_ago.is_some_and(|a| a < gap_ms) { return Some("lane_gap"); }
    if let Some((room, _)) = yield_room { if room < need as usize { return Some("yield"); } }
    None
}
