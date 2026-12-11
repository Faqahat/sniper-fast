// =====================================================================================================================
// dip77 LWR3 (owner 11 Dec 2026 ~11 PM PKT: "build the EXACT LWR3 strategy as a live-ready engine arm"): THE PURE PARTS (no clock, no
// I/O). Study ~/sniper-studies/sniper-launchwatch-1208 (out/frozen_LWR3.json, out/SUMMARY.txt 2.2; code/b1_rows.py, b2_events.py,
// lw_kern.py row_state / feat_events / fwd_ret / smart, b3_wallet.py, b3v2_wallet.py smart2, lw_data.py, b5_train.py, lw_eval.py dedupe).
// The engine wrapper is src/bin/snipe_engine/lwr3ctl.rs; the offline parity replay src/bin/lwr3_replay.rs; the offline builders /
// parity checker ~/sniper-handoff/dip77 (lw77.py = the study's code restated for new tapes, lwr3_wallets.py, lwr3_parity.py).
//
// THE DATA (xa.cpp, the study's x table): per executed OK tx, the collector's "ev" = its FIRST 12 "Program data: " payloads; a pump
//   TradeEvent of >= 249 bytes with virtual SOL != 0 is a SOL-curve row; every amount is stored as f32 (qa = SOL paid incl. both fees
//   / received net of them, the curve's virtual reserves AFTER the trade, the user's token balance after the tx), the tx's fee / tips /
//   CU price as u32 (null CU price = u32::MAX), nev = the pump-family events among those 12 payloads. `decode` restates that; the rows
//   of a token CREATED while we watch (non-Mayhem, first create) are the token's rows (b1_rows.py "owned").
// THE EVENTS (b2_events.py): a BUY whose f32 SOL >= 0.1 and vSOL (f32 reserve / 1e9) <= 82. Every event gets the trigger wallet's record
//   (b3 v1: n, mean, win share, sd of its earlier events' y1 = clip(y3, -0.5, 1) - 0.04, y3 = price at the end of slot s+3 / price after
//   the row - 1; b3v2: recency-weighted (0.7/day), yesterday-only, >= 1 SOL, size-weighted) from PRIOR PKT DAYS ONLY (the study's
//   walk-forward adds a day's events after that day's features: here the ledger rolls at PKT midnight), and the good / bad flags the
//   smart-money windows read.
// THE 93 INPUTS (lw_data.load, LW_V2=1): the 68 launch-state / tx features of feat_events (row_state's cumulative state stored f32,
//   windows of 1..64 slots scanned back from the row itself), the 9 v1 wallet / smart inputs, hour (PKT, of the tx's time), isbund,
//   ioffc, the 7 v2 wallet inputs, the 6 smart2 inputs; f64 arithmetic, every input stored f32, every rounding where the study rounds.
// THE MODEL: m_r30v2.pkl (sha256 ea401287..), exported tree by tree (src/gbt.rs; lwr3_model_export.py: bit-exact vs sklearn).
// THE TRIGGER (cfg_LWR3.json, b20_final.py): an event at token age >= 3 slots; fire when float32(score) >= float32(theta) (numpy compares
//   the float32 score array with a Python float in float32); per token one accepted pick per `gap` slots (lw_eval.dedupe: the last
//   ACCEPTED pick's slot, whether or not it filled). Exit H1 (the engine's: sell 1 slot after the landing).
// =====================================================================================================================
use crate::tx::Pk;
use rustc_hash::FxHashMap;
use std::collections::VecDeque;

pub const NF: usize = 93;
pub const NF68: usize = 68;
pub const FEATS: [&str; NF] = ["sol", "age", "ntr", "vsol", "fill", "mv_launch", "mv1", "mv3", "mv10", "mv30", "dd_peak", "prev_gap", "i_pos", "logfee", "tip", "logcup", "nev",
    "nb_tot", "ns_tot", "ub_tot", "sb_tot", "ss_tot", "cr_dev", "cr_sold", "cr_hold", "cs_nb", "cs_sol", "cs_tip", "cs_same", "is_cr", "unused30",
    "nb1", "sb1", "ns1", "ss1", "nb2", "sb2", "ns2", "nb4", "sb4", "ns4", "ss4", "ub4", "new4", "nb8", "sb8", "ns8", "ub8", "new8", "nb16", "sb16", "ns16", "ub16", "new16",
    "nb32", "sb32", "ub32", "nb4p", "nb8p", "nb16p", "sb4p", "sb8p", "sb16p", "mx16", "big16", "dust16", "tipsh16", "heavysh16",
    "wn", "wmean", "wwin", "wsd", "g4n", "g16n", "g64n", "gmax16", "bad16", "hour", "isbund", "ioffc",
    "e_mean", "e_n", "y1_mean", "y1_n", "big_mean", "big_n", "vsum", "s2_n4", "s2_n16", "s2_s4", "s2_s16", "s2_mx", "s2_neg"];
/// the curve's initial price (lamports per raw token unit; lw_kern P0)
pub const P0: f64 = 30e9 / 1.073e15;
/// PKT = UTC+5 (the study's days and hours)
pub const PKT_S: f64 = 5.0 * 3600.0;
/// the study's event set (b2_events.py): buy >= 0.1 SOL, vSOL <= 82 (never changed by the hot keys: the wallet records and the smart
/// windows are defined on it)
pub const EV_MIN_SOL: f64 = 0.1;
pub const EV_MAX_VSOL: f64 = 82.0;
/// the collector keeps the first 12 "Program data: " payloads of a tx (collect.py ev=evs[:12])
pub const MAX_EV: usize = 12;
/// a token idle this many slots (~27 h at 215 ms: longer than a run) is forgotten (memory; the study never forgets: a disagreement class of the parity)
pub const IDLE_SLOTS: u64 = 450_000;
/// y3: an event's outcome is taken once the feed is this many slots past slot + 3 with no newer row of the token
pub const Y3_MARGIN: u64 = 2;

pub const TRADE_DISC: [u8; 8] = [0xbd, 0xdb, 0x7f, 0xd3, 0x4e, 0xe6, 0x61, 0xee];
pub const PS_BUY_DISC: [u8; 8] = [103, 244, 82, 31, 44, 245, 119, 119];
pub const PS_SELL_DISC: [u8; 8] = [62, 47, 55, 10, 165, 3, 220, 42];

/// the study's 64-bit key of a pubkey (lw_common.h64 / xa.cpp kid: its first 8 bytes, little endian)
#[inline]
pub fn h64(pk: &Pk) -> u64 { u64::from_le_bytes(pk[..8].try_into().unwrap()) }

/// absolute PKT day number of unix seconds
#[inline]
pub fn pday(t: f64) -> i64 { ((t + PKT_S) / 86400.0).floor() as i64 }

// ------------------------------------------------------------------------------------------------------------------- decode
/// one SOL-curve trade row of a tx (xa.cpp venue 0), exact integers (the book rounds them as xa.cpp stores them)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LwRow {
    /// xa.cpp's event counter within the tx (its row order)
    pub j: u32,
    pub mint: Pk, pub user: Pk, pub buy: bool,
    /// the TradeEvent's creator is its user
    pub creator: bool,
    /// buy: SOL paid incl. the protocol and creator fees; sell: received net of them (lamports)
    pub qa: u64,
    pub vsol: u64, pub vtok: u64,
    /// the user's token balance of this mint after the tx (a changed token account; None: not found)
    pub ubal: Option<u64>,
    /// the event's fee / creator-fee bps (the live buy's min_out)
    pub fbps: u64, pub cbps: u64,
}

/// one executed OK tx as the study's tape holds it: fee, CU price (None = no ComputeBudget price), tips (lamports to the collector's
/// tip accounts), nev, the SOL-curve rows
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LwTx { pub fee: u64, pub cup: Option<u64>, pub tip: u64, pub nev: u32, pub rows: Vec<LwRow> }

/// xa.cpp b64dec: decode until the first non-alphabet char, at most `cap` bytes
pub fn b64dec(s: &[u8], cap: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity((s.len() * 3 / 4).min(cap));
    let (mut acc, mut bits) = (0u32, 0u32);
    for &c in s {
        let v = match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' => 62, b'/' => 63, _ => break } as u32;
        acc = (acc << 6) | v; bits += 6;
        if bits >= 8 { bits -= 8; out.push(((acc >> bits) & 0xff) as u8); if out.len() >= cap { break; } }
    }
    out
}
#[inline]
fn rd64(b: &[u8], o: usize) -> u64 { u64::from_le_bytes(b[o..o + 8].try_into().unwrap()) }
fn pk_at(b: &[u8], o: usize) -> Pk { b[o..o + 32].try_into().unwrap() }

/// a tx's rows exactly as xa.cpp parse_line takes them from the collector's record: `ev` = the base64 payloads of its "Program data: "
/// lines (only the first 12 are read), `tb` = its changed token accounts (mint, owner, pre, post) in the collector's order (the pre
/// balances' accounts first, then post-only ones; pre != post), `fee`, `cup` (None: no SetComputeUnitPrice), `tip` (sum of positive
/// SOL deltas of the collector's tip accounts)
pub fn decode<S: AsRef<[u8]>>(ev: &[S], tb: &[(Pk, Pk, u64, u64)], fee: u64, cup: Option<u64>, tip: u64) -> LwTx {
    let mut rows = Vec::new();
    let (mut j, mut nev) = (0u32, 0u32);
    for e in ev.iter().take(MAX_EV) {
        let e = e.as_ref();
        if e.len() < 150 { continue; }
        let raw = b64dec(&e[..e.len().min(1860)], 1400);
        let n = raw.len();
        if n < 113 { continue; }
        if raw[..8] == TRADE_DISC {
            nev += 1;
            if n < 249 { j += 1; continue; }
            let vsol = rd64(&raw, 97);
            if vsol != 0 {
                let (mint, user) = (pk_at(&raw, 8), pk_at(&raw, 57));
                let buy = raw[56] == 1;
                let creator = pk_at(&raw, 177) == user;
                let (f1, cf) = (rd64(&raw, 169), if n >= 225 { rd64(&raw, 217) } else { 0 });
                let (b1, cb) = (rd64(&raw, 161), if n >= 217 { rd64(&raw, 209) } else { 0 });
                let sol = rd64(&raw, 40);
                let fees = f1.wrapping_add(cf);
                let qa = if buy { sol.wrapping_add(fees) } else if sol > fees { sol - fees } else { 0 };
                let ubal = tb.iter().find(|t| t.0 == mint && t.1 == user).map(|t| t.3);
                rows.push(LwRow { j, mint, user, buy, creator, qa, vsol, vtok: rd64(&raw, 105), ubal, fbps: b1, cbps: cb });
            }
            j += 1;
        } else if raw[..8] == PS_BUY_DISC || raw[..8] == PS_SELL_DISC {
            if n < 8 + 176 { continue; }
            nev += 1; j += 1;
        }
    }
    LwTx { fee, cup, tip, nev, rows }
}

// ------------------------------------------------------------------------------------------------------------------- the model
/// the frozen model file (lwr3_model_export.py): the trees (gbt.rs), its theta per landing row, a self test that must reproduce
/// sklearn's raw predictions bit for bit
#[derive(Clone, Debug)]
pub struct Model { pub gbt: crate::gbt::Ensemble, pub meta: serde_json::Value, pub id: String, pub theta_s30: f64 }
pub fn fnv8(b: &[u8]) -> String { let mut h: u64 = 0xcbf29ce484222325; for x in b { h ^= *x as u64; h = h.wrapping_mul(0x100000001b3); } format!("{:08x}", (h >> 32) as u32 ^ h as u32) }
impl Model {
    pub fn from_bytes(b: &[u8]) -> Result<Model, String> {
        let j: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
        if j["lwr3_model"] != 1 { return Err("not an LWR3 model file (\"lwr3_model\": 1)".into()); }
        let fe = j["features"].as_array().ok_or("no \"features\"")?;
        if fe.len() != NF || fe.iter().zip(FEATS.iter()).any(|(a, b)| a.as_str() != Some(*b)) { return Err(format!("its \"features\" are not the study's {NF} inputs in order")); }
        let gbt = crate::gbt::Ensemble::from_json(&j, NF)?;
        let (n, worst, exact) = gbt.selftest(&j["selftest"], 0.0, 50)?;
        let id = fnv8(b);
        let theta_s30 = j["theta"]["S30"].as_f64().unwrap_or(0.010);
        let meta = serde_json::json!({"id": id, "name": j["name"], "pkl_sha256": j["pkl_sha256"], "frozen_cfg_sha256": j["frozen_cfg_sha256"], "sklearn": j["sklearn"],
            "built_utc": j["built_utc"], "trees": gbt.trees(), "nodes": gbt.nodes(), "theta": j["theta"], "selftest": {"rows": n, "max_diff": worst, "bit_identical": exact}});
        Ok(Model { gbt, meta, id, theta_s30 })
    }
    #[inline]
    pub fn score(&self, x: &[f32; NF]) -> f64 { self.gbt.predict(x) }
}
/// the study's fire rule: float32(score) >= float32(theta)
#[inline]
pub fn fires(score: f64, theta: f64) -> bool { (score as f32) >= (theta as f32) }

// ------------------------------------------------------------------------------------------------------------------- the ledger
/// one wallet's walk-forward state (b3: n s w s2; b3v2: es en decayed, y1s y1n = the previous data day, bs bn >= 1 SOL, vs size-weighted)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WS { pub n: f64, pub s: f64, pub w: f64, pub s2: f64, pub es: f64, pub en: f64, pub y1s: f64, pub y1n: f64, pub bs: f64, pub bn: f64, pub vs: f64 }

/// a resolved event's contribution (the walk-forward's input): its day, its token-major sort key (mint, s, i, j), its wallet, y1, SOL
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contrib { pub day: i64, pub mint: u64, pub s: u64, pub i: u32, pub j: u32, pub user: u64, pub y1: f64, pub sol: f64 }

/// one event's wallet inputs (v1 four, v2 seven) and its flags for the smart windows
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WFeat { pub v1: [f32; 4], pub v2: [f32; 7], pub good: i8 }
impl WFeat {
    /// b3_wallet.py / b3v2_wallet.py per event, with their float32 stores (wsd from the f32 mean squared in f32)
    pub fn of(w: &WS) -> WFeat {
        let nm = w.n.max(1.0);
        let wn = w.n as f32;
        let wmean = (w.s / nm) as f32;
        let wwin = (w.w / nm) as f32;
        let wsd = (w.s2 / nm - (wmean * wmean) as f64).max(0.0).sqrt() as f32;
        let v2 = [(w.es / w.en.max(1e-9)) as f32, w.en as f32, (w.y1s / w.y1n.max(1.0)) as f32, w.y1n as f32, (w.bs / w.bn.max(1.0)) as f32, w.bn as f32, w.vs.clamp(-5.0, 5.0) as f32];
        let good = if wn >= 20.0 && wmean >= 0.03f32 && wwin >= 0.5f32 { 1 } else if wn >= 20.0 && wmean <= -0.03f32 { -1 } else { 0 };
        WFeat { v1: [wn, wmean, wwin, wsd], v2, good }
    }
}

/// THE WALLET LEDGER: the walk-forward state at the START of PKT day `day` (prior days added, decayed to `day`), the day's events known
/// from the tapes before `cutoff` (the preload's partial day), and the events this book resolved (added at the next PKT midnight in the
/// study's order: token-major (mint key, slot, idx, j)). The preload file (lwr3_wallets.py): "LWR3WAL1", u32 header length, the header
/// JSON (day, cutoff_slot, n_wallets, n_partial, tips, ...), n_wallets x (u64 key, 11 x f64 n s w s2 es en y1s y1n bs bn vs), n_partial x
/// (u64 user, u64 mint, f64 y1, f64 sol, u64 slot).
#[derive(Clone, Debug, Default)]
pub struct Ledger {
    pub map: FxHashMap<u64, WS>,
    pub day: i64,
    pub partial: Vec<Contrib>,
    pub cutoff: u64,
    /// events resolved here, not yet in `map` (their day >= `day`)
    pub own: Vec<Contrib>,
    pub meta: serde_json::Value, pub id: String,
    /// the collector's tip accounts (the feed's tip sum)
    pub tips: Vec<Pk>,
    /// rolls done, events added at rolls, late adds (an event resolved after its day's roll: added decayed, outside the study's order)
    pub rolls: u64, pub rolled_events: u64, pub late: u64,
}
pub const WAL_MAGIC: &[u8; 8] = b"LWR3WAL1";
impl Ledger {
    pub fn from_bytes(b: &[u8]) -> Result<Ledger, String> {
        if b.len() < 12 || &b[..8] != WAL_MAGIC { return Err("not an LWR3 wallet preload (magic LWR3WAL1)".into()); }
        let hl = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize;
        let h: serde_json::Value = serde_json::from_slice(b.get(12..12 + hl).ok_or("short header")?).map_err(|e| format!("bad header JSON: {e}"))?;
        if h["lwr3_wallets"] != 1 { return Err("header: not \"lwr3_wallets\": 1".into()); }
        let day = h["day"].as_i64().ok_or("header: no day")?;
        let cutoff = h["cutoff_slot"].as_u64().unwrap_or(0);
        let nw = h["n_wallets"].as_u64().ok_or("header: no n_wallets")? as usize;
        let np = h["n_partial"].as_u64().unwrap_or(0) as usize;
        let mut o = 12 + hl;
        if b.len() != o + nw * 96 + np * 40 { return Err(format!("size {} != header's {} wallets x 96 + {} partial x 40", b.len() - o, nw, np)); }
        let f = |o: usize| f64::from_le_bytes(b[o..o + 8].try_into().unwrap());
        let mut map = FxHashMap::with_capacity_and_hasher(nw, Default::default());
        for _ in 0..nw {
            let k = u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
            let w = WS { n: f(o + 8), s: f(o + 16), w: f(o + 24), s2: f(o + 32), es: f(o + 40), en: f(o + 48), y1s: f(o + 56), y1n: f(o + 64), bs: f(o + 72), bn: f(o + 80), vs: f(o + 88) };
            if [w.n, w.s, w.w, w.s2, w.es, w.en, w.y1s, w.y1n, w.bs, w.bn, w.vs].iter().any(|x| !x.is_finite()) { return Err(format!("wallet {k:016x}: a non-finite value")); }
            map.insert(k, w);
            o += 96;
        }
        if map.len() != nw { return Err("duplicate wallet keys".into()); }
        let mut partial = Vec::with_capacity(np);
        for _ in 0..np {
            let u = |q: usize| u64::from_le_bytes(b[q..q + 8].try_into().unwrap());
            partial.push(Contrib { day, mint: u(o + 8), s: u(o + 32), i: 0, j: 0, user: u(o), y1: f(o + 16), sol: f(o + 24) });
            o += 40;
        }
        let tips = h["tips"].as_array().map(|a| a.iter().filter_map(|s| s.as_str()).filter_map(|s| bs58::decode(s).into_vec().ok()).filter_map(|v| <[u8; 32]>::try_from(v).ok()).collect())
            .unwrap_or_default();
        let id = fnv8(b);
        let meta = serde_json::json!({"id": id, "day": day, "day_pkt": h["day_pkt"], "cutoff_slot": cutoff, "wallets": nw, "partial": np, "built_utc": h["built_utc"],
            "runs": h["runs"].as_array().map(|a| a.len()), "last_run": h["runs"].as_array().and_then(|a| a.last().cloned()), "partial_runs": h["partial_runs"], "tips": h["tips"].as_array().map(|a| a.len())});
        Ok(Ledger { map, day, partial, cutoff, own: Vec::new(), meta, id, tips, rolls: 0, rolled_events: 0, late: 0 })
    }

    /// an event's wallet inputs (an unknown wallet = all zero = the study's)
    #[inline]
    pub fn feat(&self, user: u64) -> WFeat { WFeat::of(self.map.get(&user).unwrap_or(&WS::default())) }

    fn add(&mut self, c: &Contrib, k: f64, y1day: bool) {
        let w = self.map.entry(c.user).or_default();
        w.s += c.y1; w.n += 1.0; w.w += if c.y1 > 0.0 { 1.0 } else { 0.0 }; w.s2 += c.y1 * c.y1;
        if k == 1.0 { w.es += c.y1; w.en += 1.0; } else { w.es += c.y1 * k; w.en += k; }
        if y1day { w.y1s += c.y1; w.y1n += 1.0; }
        if c.sol >= 1.0 { w.bs += c.y1; w.bn += 1.0; }
        w.vs += c.y1 * c.sol;
    }

    /// a resolved event (its day; s > cutoff on the preload's day, else the tapes had it)
    pub fn resolved(&mut self, c: Contrib) {
        if c.day == self.day && c.s <= self.cutoff { return; }
        if c.day >= self.day { self.own.push(c); return; }
        // late: its day was rolled already: added now, decayed to today (Y1 only when it is yesterday's)
        let k = 0.7f64.powf((self.day - c.day) as f64);
        let y1 = c.day == self.day - 1;
        self.add(&c, k, y1);
        self.late += 1;
    }

    /// PKT midnight (or a later start): the day's events into the tables in the study's order (the tapes' partial day first, then ours
    /// token-major), Y1 = that day only, then the decay to `to` (0.7^(to - day), one multiplication: b3v2's), Y1 cleared when the gap is
    /// not one day. A day without any event: no add, Y1 cleared, the decay.
    pub fn roll_to(&mut self, to: i64) {
        if to <= self.day { return; }
        let d = self.day;
        let mut adds: Vec<Contrib> = std::mem::take(&mut self.partial);
        let (mut mine, rest): (Vec<Contrib>, Vec<Contrib>) = std::mem::take(&mut self.own).into_iter().partition(|c| c.day == d);
        mine.sort_by(|a, b| (a.mint, a.s, a.i, a.j).cmp(&(b.mint, b.s, b.i, b.j)));
        adds.extend(mine);
        self.own = rest.into_iter().filter(|c| c.day > d).collect();
        for w in self.map.values_mut() { w.y1s = 0.0; w.y1n = 0.0; }
        if !adds.is_empty() {
            for c in &adds { let c = *c; self.add(&c, 1.0, true); }
        }
        let f = 0.7f64.powf((to - d) as f64);
        let clear_y1 = to - d != 1 || adds.is_empty();
        for w in self.map.values_mut() {
            w.es *= f; w.en *= f;
            if clear_y1 { w.y1s = 0.0; w.y1n = 0.0; }
        }
        self.rolled_events += adds.len() as u64;
        self.rolls += 1;
        self.day = to;
        self.cutoff = 0;
    }
}

// ------------------------------------------------------------------------------------------------------------------- the book
/// a row as the windows read it (the study's per-row arrays)
#[derive(Clone, Copy, Debug)]
struct WRow { s: u64, buy: bool, sol: f64, price: f64, fee: u32, tip: u32, pbs: i64, good: i8, wm: f64, em: f64, en: f64 }

/// row_state's cumulative state (f64 running values; read through f32 as the study's C array)
#[derive(Clone, Copy, Debug)]
struct Cum { nb: f64, ns: f64, ub: f64, sb: f64, ss: f64, pk: f64, cb: f64, csl: f64, cu0: f64, cu1: f64, c_nb: f64, c_sol: f64, c_tip: f64, c_same: f64 }
impl Default for Cum { fn default() -> Cum { Cum { nb: 0.0, ns: 0.0, ub: 0.0, sb: 0.0, ss: 0.0, pk: P0, cb: 0.0, csl: 0.0, cu0: -1.0, cu1: -1.0, c_nb: 0.0, c_sol: 0.0, c_tip: 0.0, c_same: 0.0 } } }

/// a pending y3 (an event's outcome): its row's price, slot, day, keys, wallet, SOL
#[derive(Clone, Copy, Debug)]
struct Pend { s: u64, price: f64, day: i64, i: u32, j: u32, user: u64, sol: f64 }

/// one followed token (created while watched)
#[derive(Clone, Debug)]
struct Tok {
    cs: u64, ci: u64, mint: u64,
    /// the create tx's creator row: (fee, cup, tip) as u32 (None: no creator row in the create tx)
    sig: Option<(u32, u32, u32)>,
    n: u64, last_s: Option<u64>, last_price: f64, c: Cum,
    win: VecDeque<WRow>,
    buyers: FxHashMap<u64, u64>,
    last_acc: Option<u64>,
    pend: Vec<Pend>,
}

/// the trigger rule's hot settings (the study's values by default)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule { pub theta: f64, pub min_buy: f64, pub max_vsol: f64, pub min_age: u64, pub gap: u64 }
impl Default for Rule { fn default() -> Rule { Rule { theta: 0.010, min_buy: 0.1, max_vsol: 82.0, min_age: 3, gap: 3 } } }

/// one scored trigger candidate (an event at age >= min_age passing min_buy / max_vsol)
#[derive(Clone, Debug)]
pub struct Trig {
    pub mint: Pk, pub user: Pk, pub s: u64, pub i: u64, pub j: u32,
    /// the row as the study stores it: SOL (f32), vSOL (f32 / 1e9)
    pub sol: f64, pub vsol_f: f64,
    /// exact: SOL paid (lamports), the curve after it, the fee bps (the live buy's min_out)
    pub qa: u64, pub vsol: u64, pub vtok: u64, pub fbps: u64, pub cbps: u64,
    pub age: u64, pub ntr: u64,
    pub x: [f32; NF],
    /// None: no model / no ledger (fail closed)
    pub score: Option<f64>,
    /// selected = score >= theta; accepted = selected and not within `gap` slots of the token's last accepted pick
    pub selected: bool, pub accepted: bool,
    /// why it is no pick: "no_model" | "no_wallets" | "below_theta" | "gap"
    pub why: Option<&'static str>,
    /// the feature + score time (ns)
    pub ns: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BookStats { pub creates: u64, pub mayhem: u64, pub txs: u64, pub rows: u64, pub events: u64, pub cands: u64, pub scored: u64, pub selected: u64, pub accepted: u64,
    pub y3: u64, pub pruned: u64, pub sig: u64 }

/// THE BOOK: every token created while watched, its rows' state, its events' wallet flags and pending outcomes; the ledger
#[derive(Clone, Debug, Default)]
pub struct Book {
    toks: FxHashMap<u64, Tok>,
    pub led: Option<Ledger>,
    pub st: BookStats,
    /// the feed's newest slot (the outcomes' sweep) and the last prune
    slot_now: u64, pruned_at: u64,
    /// the pending outcomes in time order (slot, token): the sweep's queue
    pq: VecDeque<(u64, u64)>,
    /// events resolved before any ledger was loaded (handed to the ledger when one loads; bounded)
    early: Vec<Contrib>,
}

impl Book {
    pub fn new() -> Book { Book::default() }
    pub fn len(&self) -> usize { self.toks.len() }
    /// the token is followed
    pub fn has(&self, mint: &Pk) -> bool { self.toks.contains_key(&h64(mint)) }
    pub fn is_empty(&self) -> bool { self.toks.is_empty() }
    pub fn clear(&mut self) { self.toks.clear(); self.early.clear(); self.pq.clear(); }
    /// the buyers remembered over all tokens (memory)
    pub fn buyers(&self) -> usize { self.toks.values().map(|t| t.buyers.len()).sum() }

    /// a new ledger (a preload file): our resolved events it does not hold are kept (a later day than its own, or its day after its
    /// cutoff slot); the older ones are in its tapes
    /// Returns the old ledger (its own events moved out) so the caller can free it off the hot loop.
    pub fn set_ledger(&mut self, mut l: Ledger) -> Option<Ledger> {
        let mut old = self.led.take();
        let mut own: Vec<Contrib> = old.as_mut().map(|o| std::mem::take(&mut o.own)).unwrap_or_default();
        own.append(&mut self.early);
        l.own = own.into_iter().filter(|c| c.day > l.day || (c.day == l.day && c.s > l.cutoff)).collect();
        self.led = Some(l);
        old
    }

    /// a create (the tx's slot and index); a Mayhem launch is never followed; a mint seen before keeps its first create
    pub fn create(&mut self, mint: &Pk, slot: u64, idx: u64, mayhem: bool) {
        if mayhem { self.st.mayhem += 1; return; }
        let k = h64(mint);
        if self.toks.contains_key(&k) { return; }
        self.st.creates += 1;
        self.toks.insert(k, Tok { cs: slot, ci: idx, mint: k, sig: None, n: 0, last_s: None, last_price: 0.0, c: Cum::default(), win: VecDeque::new(), buyers: FxHashMap::default(),
            last_acc: None, pend: Vec::new() });
    }

    fn give(&mut self, c: Contrib) {
        self.st.y3 += 1;
        match self.led.as_mut() { Some(l) => l.resolved(c), None => { if self.early.len() < 2_000_000 { self.early.push(c); } } }
    }

    /// the feed moved to `slot`: outcomes whose slot + 3 + margin passed with no newer row of their token are taken at its last price;
    /// idle tokens are forgotten every ~1000 slots
    pub fn tick(&mut self, slot: u64) {
        if slot <= self.slot_now { return; }
        self.slot_now = slot;
        let mut done: Vec<Contrib> = Vec::new();
        while self.pq.front().is_some_and(|(s, _)| s + 3 + Y3_MARGIN < slot) {
            let (_, mk) = self.pq.pop_front().unwrap();
            let Some(t) = self.toks.get_mut(&mk) else { continue };
            if t.pend.is_empty() { continue; }
            let lp = t.last_price;
            t.pend.retain(|p| {
                if p.s + 3 + Y3_MARGIN < slot {
                    let y3 = (lp / p.price - 1.0) as f32 as f64;
                    done.push(Contrib { day: p.day, mint: mk, s: p.s, i: p.i, j: p.j, user: p.user, y1: y3.clamp(-0.5, 1.0) - 0.04, sol: p.sol });
                    false
                } else { true }
            });
        }
        for c in done { self.give(c); }
        if slot >= self.pruned_at + 1_000 {
            self.pruned_at = slot;
            let before = self.toks.len();
            self.toks.retain(|_, t| !(t.pend.is_empty() && (t.last_s.map_or(t.cs, |s| s) + IDLE_SLOTS < slot)));
            self.st.pruned += (before - self.toks.len()) as u64;
        }
    }

    /// every outcome still pending (the end of a tape): taken at the tokens' last prices
    pub fn flush(&mut self) {
        let mut done = Vec::new();
        for t in self.toks.values_mut() {
            for p in t.pend.drain(..) {
                let y3 = (t.last_price / p.price - 1.0) as f32 as f64;
                done.push(Contrib { day: p.day, mint: t.mint, s: p.s, i: p.i, j: p.j, user: p.user, y1: y3.clamp(-0.5, 1.0) - 0.04, sol: p.sol });
            }
        }
        for c in done { self.give(c); }
    }

    /// ONE EXECUTED OK TX (its slot, block index, time in unix seconds): its rows of followed tokens in order; the triggers (scored when a
    /// model and a ledger are in force). `score_all`: score every candidate (the parity replay; the engine scores only age >= min_age)
    #[allow(clippy::too_many_arguments)]
    pub fn on_tx(&mut self, slot: u64, idx: u64, t: f64, tx: &LwTx, model: Option<&Model>, rule: &Rule, score_all: bool, out: &mut Vec<Trig>) {
        self.st.txs += 1;
        if tx.rows.is_empty() { return; }
        // the day: the ledger rolls at PKT midnight before this tx's events read it
        let day = pday(t);
        if let Some(l) = self.led.as_mut() { if day > l.day { l.roll_to(day); } }
        let fee = tx.fee.min(u32::MAX as u64) as u32;
        let tip = tx.tip.min(u32::MAX as u64) as u32;
        let cup = tx.cup.map_or(u32::MAX, |c| c.min(0xFFFF_FFFE) as u32);
        let nev = tx.nev.min(255) as f64;
        let i16 = idx.min(65_535);
        // the create tx's creator row first (b1_rows.py: a token-level value the study knows for every row of the create tx)
        for r in &tx.rows {
            if !r.creator { continue; }
            if let Some(tk) = self.toks.get_mut(&h64(&r.mint)) {
                if tk.cs == slot && tk.ci == i16 { tk.sig = Some((fee, cup, tip)); self.st.sig += 1; }
            }
        }
        for r in &tx.rows {
            let mk = h64(&r.mint);
            let Some(tk) = self.toks.get_mut(&mk) else { continue };
            self.st.rows += 1;
            // xa.cpp's f32 stores, b2_events.prep's f64
            let sol = ((r.qa as f32) / 1.0e9f32) as f64;
            let qres = (r.vsol as f32) as f64;
            let bres = (r.vtok as f32) as f64;
            let price = qres / bres.max(1.0);
            let ubal = r.ubal.map_or(-1.0f32, |u| u as f32) as f64;
            // outcomes waiting for this token: a row past their slot + 3 -> the last price before it
            if !tk.pend.is_empty() {
                let lp = tk.last_price;
                let mut done: Vec<Contrib> = Vec::new();
                tk.pend.retain(|p| {
                    if slot > p.s + 3 {
                        let y3 = (lp / p.price - 1.0) as f32 as f64;
                        done.push(Contrib { day: p.day, mint: mk, s: p.s, i: p.i, j: p.j, user: p.user, y1: y3.clamp(-0.5, 1.0) - 0.04, sol: p.sol });
                        false
                    } else { true }
                });
                for c in done { self.st.y3 += 1; match self.led.as_mut() { Some(l) => l.resolved(c), None => { if self.early.len() < 2_000_000 { self.early.push(c); } } } }
            }
            let tk = self.toks.get_mut(&mk).unwrap();
            let uk = h64(&r.user);
            // pbs: the user's previous buy slot in this token
            let pbs = if r.buy { tk.buyers.get(&uk).map_or(-1, |s| *s as i64) } else { -1 };
            if r.buy { tk.buyers.insert(uk, slot); }
            // row_state
            let c = &mut tk.c;
            if r.buy { c.nb += 1.0; c.sb += sol; if pbs < 0 { c.ub += 1.0; } } else { c.ns += 1.0; c.ss += sol; }
            if price > c.pk { c.pk = price; }
            if r.creator {
                if r.buy { c.cb += sol; } else { c.csl += sol; }
                if c.cu0 < 0.0 && r.buy { c.cu0 = ubal; }
                c.cu1 = ubal;
            }
            if slot == tk.cs && r.buy {
                c.c_nb += 1.0; c.c_sol += sol;
                if tip > 0 { c.c_tip += 1.0; }
                if let Some((sf, _, st)) = tk.sig { if fee == sf && tip == st { c.c_same += 1.0; } }
            }
            let prev_s = tk.last_s;
            tk.n += 1;
            tk.last_s = Some(slot);
            tk.last_price = price;
            // the window (rows of the last 64 slots, this row last)
            while tk.win.front().is_some_and(|w| w.s + 64 <= slot) { tk.win.pop_front(); }
            // the study's event set (b2_events.py)
            let vsol_f = qres / 1e9;
            let is_ev = r.buy && sol >= EV_MIN_SOL && vsol_f <= EV_MAX_VSOL;
            let (mut good, mut wm, mut em, mut en) = (0i8, 0.0f64, 0.0f64, 0.0f64);
            let mut wf = WFeat::default();
            if is_ev {
                self.st.events += 1;
                if let Some(l) = self.led.as_ref() { wf = l.feat(uk); }
                good = wf.good; wm = wf.v1[1] as f64; em = wf.v2[0] as f64; en = wf.v2[1] as f64;
                tk.pend.push(Pend { s: slot, price, day, i: i16 as u32, j: r.j, user: uk, sol });
                self.pq.push_back((slot, mk));
            }
            tk.win.push_back(WRow { s: slot, buy: r.buy, sol, price, fee, tip, pbs, good, wm, em, en });
            if !is_ev { continue; }
            let age = slot - tk.cs;
            let cand = age >= rule.min_age && sol >= rule.min_buy && vsol_f <= rule.max_vsol;
            if !cand && !score_all { continue; }
            if cand { self.st.cands += 1; }
            let t0 = crate::feeds::clock::now_ns();
            let mut x = [0f32; NF];
            feat68(tk, slot, i16, sol, price, qres, r.creator, fee, cup, tip, nev, prev_s, &mut x);
            x[68] = wf.v1[0]; x[69] = wf.v1[1]; x[70] = wf.v1[2]; x[71] = wf.v1[3];
            smart(tk, slot, &mut x);
            x[77] = (((t + PKT_S) % 86400.0) / 3600.0) as f32;
            // isbund / ioffc (b2_events.py bund / ioff; age 0 only can be a bundle)
            let isc = r.creator;
            let bund = if isc { true } else if age == 0 {
                let (sf, sc, st) = tk.sig.map_or((-1i64, -1i64, -1i64), |(a, b, c)| (a as i64, b as i64, c as i64));
                let sigm = sf >= 0 && fee as i64 == sf && tip as i64 == st && cup as i64 == sc;
                let near = (i16 as i64 - tk.ci as i64).abs() <= 8;
                let tipm = st > 0 && tip as i64 == st;
                sigm || (near && tipm)
            } else { false };
            x[78] = if bund { 1.0 } else { 0.0 };
            x[79] = if age == 0 { (i16 as i64 - tk.ci as i64).clamp(-50, 200) as f32 } else { 200.0 };
            for k in 0..7 { x[80 + k] = wf.v2[k]; }
            smart2(tk, slot, &mut x);
            let score = match (model, self.led.as_ref()) { (Some(m), Some(_)) => Some(m.score(&x)), _ => None };
            let ns = crate::feeds::clock::now_ns().saturating_sub(t0);
            let mut why = match (model, self.led.as_ref()) { (None, _) => Some("no_model"), (_, None) => Some("no_wallets"), _ => None };
            let mut selected = false;
            let mut accepted = false;
            if cand {
                if let Some(sc) = score {
                    self.st.scored += 1;
                    selected = fires(sc, rule.theta);
                    if !selected { why = Some("below_theta"); }
                    else {
                        self.st.selected += 1;
                        accepted = tk.last_acc.is_none_or(|l| slot - l >= rule.gap);
                        if accepted { tk.last_acc = Some(slot); self.st.accepted += 1; } else { why = Some("gap"); }
                    }
                }
            } else { why = Some("not_candidate"); }
            out.push(Trig { mint: r.mint, user: r.user, s: slot, i: idx, j: r.j, sol, vsol_f, qa: r.qa, vsol: r.vsol, vtok: r.vtok, fbps: r.fbps, cbps: r.cbps, age, ntr: tk.n,
                x, score, selected, accepted, why, ns });
        }
    }
}

// ------------------------------------------------------------------------------------------------------------------- the replay tape
/// one record of a replay tape (lwr3_build.py tape: the study's x table of a recorded run in chain order; keys = the study's h64, a
/// pubkey of h64 = its first 8 bytes little endian, zeros after)
#[derive(Clone, Debug)]
pub enum TapeRec { Create { mint: Pk, slot: u64, idx: u64, mayhem: bool }, Tx { slot: u64, idx: u64, bt: f64, tx: LwTx } }
pub fn pk_of_h64(h: u64) -> Pk { let mut p = [0u8; 32]; p[..8].copy_from_slice(&h.to_le_bytes()); p }
/// the tape's records in order (little endian; 0u8 create: mint u64, slot u64, idx u64, mayhem u8; 1u8 tx: slot u64, idx u64, bt f64,
/// fee u64, cup u64 (MAX none), tip u64, nev u32, nrows u32, rows: j u32, mint u64, user u64, buy u8, creator u8, qa u64, vsol u64,
/// vtok u64, ubal u64 (MAX none))
pub fn tape_for_each(b: &[u8], mut f: impl FnMut(TapeRec)) -> Result<(), String> {
    let mut o = 0usize;
    let need = |o: usize, n: usize| -> Result<(), String> { if o + n <= b.len() { Ok(()) } else { Err(format!("tape truncated at {o}")) } };
    let u64_ = |o: &mut usize| { let v = u64::from_le_bytes(b[*o..*o + 8].try_into().unwrap()); *o += 8; v };
    let u32_ = |o: &mut usize| { let v = u32::from_le_bytes(b[*o..*o + 4].try_into().unwrap()); *o += 4; v };
    while o < b.len() {
        let k = b[o]; o += 1;
        match k {
            0 => { need(o, 25)?; let (m, slot, idx) = (u64_(&mut o), u64_(&mut o), u64_(&mut o)); let may = b[o] != 0; o += 1; f(TapeRec::Create { mint: pk_of_h64(m), slot, idx, mayhem: may }); }
            1 => {
                need(o, 56)?;
                let (slot, idx) = (u64_(&mut o), u64_(&mut o));
                let bt = f64::from_bits(u64_(&mut o));
                let (fee, cup, tip) = (u64_(&mut o), u64_(&mut o), u64_(&mut o));
                let (nev, nr) = (u32_(&mut o), u32_(&mut o));
                need(o, nr as usize * 54)?;
                let mut rows = Vec::with_capacity(nr as usize);
                for _ in 0..nr {
                    let j = u32_(&mut o);
                    let (m, u) = (u64_(&mut o), u64_(&mut o));
                    let (buy, cr) = (b[o] != 0, b[o + 1] != 0); o += 2;
                    let (qa, vsol, vtok, ub) = (u64_(&mut o), u64_(&mut o), u64_(&mut o), u64_(&mut o));
                    rows.push(LwRow { j, mint: pk_of_h64(m), user: pk_of_h64(u), buy, creator: cr, qa, vsol, vtok, ubal: (ub != u64::MAX).then_some(ub), fbps: 95, cbps: 30 });
                }
                f(TapeRec::Tx { slot, idx, bt, tx: LwTx { fee, cup: (cup != u64::MAX).then_some(cup), tip, nev, rows } });
            }
            x => return Err(format!("bad record kind {x} at {}", o - 1)),
        }
    }
    Ok(())
}

/// feat_events (lw_kern.py) for the window's last row: the 68 launch-state / tx inputs
#[allow(clippy::too_many_arguments)]
fn feat68(tk: &Tok, sr: u64, i: u64, sol: f64, price: f64, qres: f64, creator: bool, fee: u32, cup: u32, tip: u32, nev: f64, prev_s: Option<u64>, x: &mut [f32; NF]) {
    let c = &tk.c;
    let mut f = [0f64; NF68];
    f[0] = sol; f[1] = (sr - tk.cs) as f64; f[2] = tk.n as f64; f[3] = qres / 1e9; f[4] = (qres / 1e9 - 30.0) / 55.0;
    f[5] = price / P0 - 1.0;
    f[10] = price / ((c.pk as f32) as f64) - 1.0;
    f[11] = match prev_s { Some(p) => (sr - p) as f64, None => 99999.0 };
    f[12] = i.min(4095) as f64; f[13] = (fee as f64 + 1.0).log10(); f[14] = if tip > 0 { 1.0 } else { 0.0 };
    f[15] = ((cup as u64).min(4_000_000_000) as f64 + 1.0).log10(); f[16] = nev;
    let r32 = |v: f64| (v as f32) as f64;
    f[17] = r32(c.nb); f[18] = r32(c.ns); f[19] = r32(c.ub); f[20] = r32(c.sb); f[21] = r32(c.ss);
    f[22] = r32(c.cb); f[23] = r32(c.csl);
    let (c8, c9) = (c.cu0 as f32, c.cu1 as f32);
    f[24] = if c8 > 0.0 { (c9 / c8) as f64 } else { -1.0 };
    f[25] = r32(c.c_nb); f[26] = r32(c.c_sol); f[27] = r32(c.c_tip); f[28] = r32(c.c_same);
    f[29] = if creator { 1.0 } else { 0.0 };
    const W: [u64; 6] = [1, 2, 4, 8, 16, 32];
    let (mut w_nb, mut w_sb, mut w_ns, mut w_ss, mut w_ub, mut w_new) = ([0f64; 6], [0f64; 6], [0f64; 6], [0f64; 6], [0f64; 6], [0f64; 6]);
    let (mut pw_nb, mut pw_sb) = ([0f64; 3], [0f64; 3]);
    let (mut mx, mut big, mut dust, mut tp, mut hv, mut nb16) = (0f64, 0f64, 0f64, 0f64, 0f64, 0f64);
    let (mut got1, mut got3, mut got10, mut got30) = (false, false, false, false);
    for (cnt, q) in tk.win.iter().rev().enumerate() {
        if cnt >= 8000 { break; }
        let d = sr - q.s;
        if d >= 64 { break; }
        if !got1 && d >= 1 { f[6] = price / q.price - 1.0; got1 = true; }
        if !got3 && d >= 3 { f[7] = price / q.price - 1.0; got3 = true; }
        if !got10 && d >= 10 { f[8] = price / q.price - 1.0; got10 = true; }
        if !got30 && d >= 30 { f[9] = price / q.price - 1.0; got30 = true; }
        for k in 0..6 {
            if d < W[k] {
                if q.buy {
                    w_nb[k] += 1.0; w_sb[k] += q.sol;
                    if q.pbs < sr as i64 - W[k] as i64 + 1 { w_ub[k] += 1.0; }
                    if q.pbs < 0 { w_new[k] += 1.0; }
                } else { w_ns[k] += 1.0; w_ss[k] += q.sol; }
            }
        }
        if q.buy {
            if d < 16 {
                nb16 += 1.0;
                if q.sol > mx { mx = q.sol; }
                if q.sol >= 0.5 { big += 1.0; }
                if q.sol < 0.1 { dust += 1.0; }
                if q.tip > 0 { tp += 1.0; }
                if q.fee >= 100_000 { hv += 1.0; }
            }
            if (4..8).contains(&d) { pw_nb[0] += 1.0; pw_sb[0] += q.sol; }
            if (8..16).contains(&d) { pw_nb[1] += 1.0; pw_sb[1] += q.sol; }
            if (16..32).contains(&d) { pw_nb[2] += 1.0; pw_sb[2] += q.sol; }
        }
    }
    if !got1 { f[6] = price / P0 - 1.0; }
    if !got3 { f[7] = price / P0 - 1.0; }
    if !got10 { f[8] = price / P0 - 1.0; }
    if !got30 { f[9] = price / P0 - 1.0; }
    f[31] = w_nb[0]; f[32] = w_sb[0]; f[33] = w_ns[0]; f[34] = w_ss[0];
    f[35] = w_nb[1]; f[36] = w_sb[1]; f[37] = w_ns[1];
    f[38] = w_nb[2]; f[39] = w_sb[2]; f[40] = w_ns[2]; f[41] = w_ss[2]; f[42] = w_ub[2]; f[43] = w_new[2];
    f[44] = w_nb[3]; f[45] = w_sb[3]; f[46] = w_ns[3]; f[47] = w_ub[3]; f[48] = w_new[3];
    f[49] = w_nb[4]; f[50] = w_sb[4]; f[51] = w_ns[4]; f[52] = w_ub[4]; f[53] = w_new[4];
    f[54] = w_nb[5]; f[55] = w_sb[5]; f[56] = w_ub[5];
    f[57] = pw_nb[0]; f[58] = pw_nb[1]; f[59] = pw_nb[2]; f[60] = pw_sb[0]; f[61] = pw_sb[1]; f[62] = pw_sb[2];
    f[63] = mx; f[64] = big; f[65] = dust;
    f[66] = tp / nb16.max(1.0); f[67] = hv / nb16.max(1.0);
    for k in 0..NF68 { x[k] = f[k] as f32; }
}

/// b3_wallet.py smart (lw_kern.smart): good / bad-record buyers in the last 4 / 16 / 64 slots -> x[72..77]
fn smart(tk: &Tok, sr: u64, x: &mut [f32; NF]) {
    let (mut n4, mut n16, mut n64, mut mx, mut nbad) = (0f64, 0f64, 0f64, -1f64, 0f64);
    for (cnt, q) in tk.win.iter().rev().enumerate() {
        if cnt >= 6000 { break; }
        let d = sr - q.s;
        if d >= 64 { break; }
        if q.buy && q.good > 0 {
            if d < 4 { n4 += 1.0; }
            if d < 16 { n16 += 1.0; if q.wm > mx { mx = q.wm; } }
            n64 += 1.0;
        }
        if q.buy && q.good < 0 && d < 16 { nbad += 1.0; }
    }
    x[72] = n4 as f32; x[73] = n16 as f32; x[74] = n64 as f32; x[75] = mx as f32; x[76] = nbad as f32;
}

/// b3v2_wallet.py smart2: buyers with a recency-weighted record (>= 5 weighted events) in the last 4 / 16 slots -> x[87..93]
fn smart2(tk: &Tok, sr: u64, x: &mut [f32; NF]) {
    let (mut n4, mut n16, mut s4, mut s16, mut mx, mut nneg) = (0f64, 0f64, 0f64, 0f64, -1f64, 0f64);
    for (cnt, q) in tk.win.iter().rev().enumerate() {
        if cnt >= 6000 { break; }
        let d = sr - q.s;
        if d >= 16 { break; }
        if q.buy && q.en >= 5.0 {
            if q.em >= 0.04 {
                if d < 4 { n4 += 1.0; s4 += q.em; }
                n16 += 1.0; s16 += q.em;
                if q.em > mx { mx = q.em; }
            } else if q.em <= -0.04 { nneg += 1.0; }
        }
    }
    x[87] = n4 as f32; x[88] = n16 as f32; x[89] = s4 as f32; x[90] = s16 as f32; x[91] = mx as f32; x[92] = nneg as f32;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pk(b: u8) -> Pk { let mut p = [0u8; 32]; p[0] = b; p[31] = 7; p }
    fn row(j: u32, mint: Pk, user: Pk, buy: bool, qa: u64, vsol: u64, vtok: u64) -> LwRow {
        LwRow { j, mint, user, buy, creator: false, qa, vsol, vtok, ubal: Some(1_000), fbps: 95, cbps: 30 }
    }
    fn tx(rows: Vec<LwRow>) -> LwTx { LwTx { fee: 5_000, cup: Some(100_000), tip: 0, nev: rows.len() as u32, rows } }

    #[test]
    fn lwr3_b64_as_xa() {
        assert_eq!(b64dec(b"AQID", 10), vec![1, 2, 3]);
        assert_eq!(b64dec(b"AQI=", 10), vec![1, 2], "stops at the padding");
        assert_eq!(b64dec(b"AQIDBA", 2), vec![1, 2], "the cap");
    }

    /// the decode of real collector records (run 12-09_2300) = the rows xa77 extracted from the same records (the study's x table)
    #[test]
    fn lwr3_decode_matches_xa() {
        let j: serde_json::Value = serde_json::from_slice(&std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/lwr3_decode_fixture.json")).unwrap()).unwrap();
        let pk = |s: &str| -> Pk { <[u8; 32]>::try_from(bs58::decode(s).into_vec().unwrap()).unwrap() };
        let (mut ntx, mut nrow) = (0, 0);
        for t in j["txs"].as_array().unwrap() {
            let ev: Vec<String> = t["ev"].as_array().unwrap().iter().map(|e| e.as_str().unwrap().to_string()).collect();
            let tb: Vec<(Pk, Pk, u64, u64)> = t["tb"].as_array().unwrap().iter().filter_map(|b| Some((pk(b[0].as_str()?), pk(b[1].as_str()?), b[2].as_u64()?, b[3].as_u64()?))).collect();
            let tip: u64 = t["tips"].as_array().unwrap().iter().map(|x| x[1].as_u64().unwrap()).sum();
            let x = decode(&ev, &tb, t["fee"].as_u64().unwrap(), t["cup"].as_u64(), tip);
            let want = t["rows"].as_array().unwrap();
            assert_eq!(x.rows.len(), want.len(), "tx {} {}", t["s"], t["i"]);
            for (r, w) in x.rows.iter().zip(want) {
                assert_eq!(r.j as u64, w["j"].as_u64().unwrap());
                assert_eq!((h64(&r.mint), h64(&r.user)), (w["mint"].as_u64().unwrap(), w["user"].as_u64().unwrap()));
                assert_eq!((r.buy, r.creator), (w["buy"].as_bool().unwrap(), w["creator"].as_bool().unwrap()));
                assert_eq!(((r.qa as f32) as f64, (r.vsol as f32) as f64, (r.vtok as f32) as f64), (w["qa"].as_f64().unwrap(), w["qres"].as_f64().unwrap(), w["bres"].as_f64().unwrap()));
                assert_eq!(r.ubal.map_or(-1.0f32, |u| u as f32) as f64, w["ubal"].as_f64().unwrap());
                assert_eq!((x.nev.min(255) as u64, x.fee.min(u32::MAX as u64), x.tip.min(u32::MAX as u64), x.cup.map_or(u32::MAX as u64, |c| c.min(0xFFFF_FFFE))),
                    (w["nev"].as_u64().unwrap(), w["fee"].as_u64().unwrap(), w["tip"].as_u64().unwrap(), w["cup"].as_u64().unwrap()));
                nrow += 1;
            }
            ntx += 1;
        }
        assert!(ntx > 150 && nrow > 150, "{ntx} txs {nrow} rows");
        // the collector's 12-payload cap: a 13th TradeEvent is not a row
        let t0 = &j["txs"][0]["ev"];
        let one = t0.as_array().unwrap().iter().map(|e| e.as_str().unwrap().to_string()).find(|e| { let r = b64dec(e.as_bytes(), 1400); r.len() >= 249 && r[..8] == TRADE_DISC }).unwrap();
        let many: Vec<String> = (0..13).map(|_| one.clone()).collect();
        let x = decode(&many, &[], 5000, None, 0);
        assert_eq!((x.rows.len(), x.nev), (12, 12));
        assert_eq!(x.rows.iter().map(|r| r.j).collect::<Vec<_>>(), (0..12).collect::<Vec<_>>());
    }

    /// the ledger's day roll = b3_wallet.py + b3v2_wallet.py's walk (add the day's events in the study's order, Y1 = that day, decay 0.7 per
    /// day, Y1 cleared after a gap); a late event decayed; the cutoff; a new preload keeps only what it does not hold
    #[test]
    fn lwr3_ledger_roll() {
        let c = |day, mint, s, user, y1: f64, sol| Contrib { day, mint, s, i: 0, j: 0, user, y1, sol };
        let mut l = Ledger { day: 10, cutoff: 500, ..Default::default() };
        l.map.insert(1, WS { n: 2.0, s: 0.2, w: 1.0, s2: 0.05, es: 0.3, en: 1.4, y1s: 0.1, y1n: 1.0, bs: 0.0, bn: 0.0, vs: 0.4 });
        l.partial.push(c(10, 7, 100, 1, 0.5, 2.0));
        l.resolved(c(10, 9, 400, 1, 0.9, 1.0));       // at / under the cutoff: the tapes have it
        l.resolved(c(10, 3, 600, 1, -0.1, 0.5));
        l.resolved(c(10, 2, 601, 2, 0.2, 0.2));
        l.resolved(c(11, 2, 900, 2, 0.3, 0.2));       // tomorrow's: kept
        l.roll_to(11);
        let w = l.map[&1];
        // python: S += 0.5 then -0.1; N 4; W +1 (0.5 > 0) +0; S2 += .25 + .01; ES = (0.3 + 0.5 - 0.1) * 0.7; EN = (1.4 + 2) * 0.7; Y1 = day 10 only; BS/BN >= 1 SOL; VS
        assert_eq!((w.n, w.s, w.w), (4.0, 0.2 + 0.5 + -0.1, 2.0));
        assert_eq!(w.s2, 0.05 + 0.25 + 0.010000000000000002);
        assert_eq!((w.es, w.en), ((0.3 + 0.5 + -0.1) * 0.7, (1.4 + 1.0 + 1.0) * 0.7));
        assert_eq!((w.y1s, w.y1n), (0.5 + -0.1, 2.0));
        assert_eq!((w.bs, w.bn, w.vs), (0.5, 1.0, 0.4 + 0.5 * 2.0 + -0.1 * 0.5));
        assert_eq!((l.day, l.rolls, l.rolled_events, l.own.len(), l.cutoff), (11, 1, 3, 1, 0));
        // a late event of day 10 (resolved after the roll): decayed 0.7, yesterday's Y1
        l.resolved(c(10, 5, 700, 3, 0.4, 0.1));
        let w3 = l.map[&3];
        assert_eq!((w3.n, w3.es, w3.en, w3.y1s, w3.y1n, l.late), (1.0, 0.4 * 0.7, 0.7, 0.4, 1.0, 1));
        // a two-day jump: Y1 cleared, one multiplication by 0.7^2
        let es = l.map[&2].es;
        l.roll_to(13);
        assert_eq!(l.map[&2].es, (es + 0.3) * 0.7f64.powf(2.0));
        assert_eq!((l.map[&2].y1s, l.map[&1].y1n), (0.0, 0.0));
        // WFeat: the study's f32 stores
        let f = WFeat::of(&WS { n: 25.0, s: 1.0, w: 13.0, s2: 0.5, es: 2.0, en: 10.0, y1s: 0.3, y1n: 2.0, bs: 0.1, bn: 0.0, vs: 9.0 });
        assert_eq!(f.v1, [25.0, 0.04, 0.52, ((0.5f64 / 25.0) - (0.04f32 * 0.04f32) as f64).max(0.0).sqrt() as f32]);
        assert_eq!(f.v2, [0.2, 10.0, 0.15, 2.0, 0.1, 0.0, 5.0]);
        assert_eq!(f.good, 1);
        assert_eq!(WFeat::of(&WS { n: 20.0, s: -0.7, ..Default::default() }).good, -1);
        assert_eq!(WFeat::of(&WS { n: 19.0, s: 5.0, w: 19.0, ..Default::default() }).good, 0);
        // a new preload: our events it does not hold
        let mut b = Book::new();
        b.set_ledger(Ledger { day: 19, ..Default::default() });
        b.led.as_mut().unwrap().own = vec![c(19, 1, 10, 1, 0.1, 0.1), c(20, 1, 900, 1, 0.1, 0.1), c(20, 1, 1001, 1, 0.1, 0.1), c(21, 1, 5, 1, 0.1, 0.1)];
        b.set_ledger(Ledger { day: 20, cutoff: 1000, ..Default::default() });
        assert_eq!(b.led.as_ref().unwrap().own.iter().map(|c| c.s).collect::<Vec<_>>(), vec![1001, 5]);
    }

    #[test]
    fn lwr3_trigger_rule_edges() {
        // vSOL 82 SOL exactly is an event, 82.1 not; 0.1 SOL is (f32 of 0.1 >= 0.1 in f64: 0.1f32 = 0.100000001), age 3 is a candidate, 2 not
        let mint = pk(1);
        let mut b = Book::new();
        b.create(&mint, 100, 5, false);
        b.create(&pk(9), 100, 6, true);
        assert_eq!(b.len(), 1, "a Mayhem create is not followed");
        let r = Rule::default();
        let mut out = Vec::new();
        // age 2: an event but no candidate
        b.on_tx(102, 10, 1.8e9, &tx(vec![row(0, mint, pk(2), true, 100_000_000, 50_000_000_000, 600_000_000_000_000)]), None, &r, false, &mut out);
        assert!(out.is_empty(), "age 2 is not a candidate");
        assert_eq!(b.st.events, 1);
        // THE EDGES ARE THE STUDY'S f32 ONES: vSOL 82e9 lamports is f32 82000003072 > 82 (no event); 81,999,990,000 -> f32 81999986688 <= 82;
        // 99,999,999 lamports is f32 1e8 = 0.1 SOL (an event)
        b.on_tx(103, 10, 1.8e9, &tx(vec![row(0, mint, pk(2), true, 100_000_000, 82_000_000_000, 400_000_000_000_000)]), None, &r, false, &mut out);
        assert!(out.is_empty(), "vSOL 82e9 lamports: f32 above 82");
        // age 3, 0.1 SOL, vSOL just under 82: a candidate (no model: fail closed)
        b.on_tx(103, 11, 1.8e9, &tx(vec![row(0, mint, pk(2), true, 99_999_999, 81_999_990_000, 400_000_000_000_000)]), None, &r, false, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].why, Some("no_model"));
        assert_eq!(out[0].age, 3);
        // 0.0999 SOL, vSOL 82.1, a sell: none
        b.on_tx(104, 10, 1.8e9, &tx(vec![row(0, mint, pk(2), true, 99_900_000, 50_000_000_000, 600_000_000_000_000),
            row(1, mint, pk(3), true, 200_000_000, 82_100_000_000, 400_000_000_000_000), row(2, mint, pk(4), false, 900_000_000, 50_000_000_000, 600_000_000_000_000)]), None, &r, false, &mut out);
        assert_eq!(out.len(), 1, "under 0.1 SOL, over vSOL 82, a sell: no candidates");
        // a token created before we watched: nothing
        b.on_tx(105, 10, 1.8e9, &tx(vec![row(0, pk(5), pk(2), true, 500_000_000, 50_000_000_000, 600_000_000_000_000)]), None, &r, false, &mut out);
        assert_eq!(out.len(), 1, "a token not created while watched has no rows");
    }
}
