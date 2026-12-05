// =====================================================================================================================
// dip53 MH1: the Mayhem pre-send arm, the RULE (pure: no clock, no I/O, no engine types). Log-only paper arm kind "mh1".
// Study: ~/sniper-studies/sniper-mayhem-bots/MAYHEMBOTS.md (Rounds 2-4); wiring notes: ops/strategies/mh1/WIRING.md.
// This file is self-contained (it is also compiled alone by src/bin/mh1_replay.rs, where its tests run); the engine wrapper adds
// `pub mod mh1;` to lib.rs and feeds `Core`.
//
// WHAT IT TRADES. pump.fun Mayhem tokens carry an "agent" (pump's own bot) that trades every 2-3 slots at random. An agent SELL
// that removes >= 30% of the curve's real SOL drops the real price by the same share; the price comes back when the agent next
// BUYS. The frozen rule (Round 4, the best set on the held-out days):
//   ARM    after every agent trade on a token (its >= 10th agent trade, token seen >= 60 slots, no window open on the token):
//          slots +2 and +3 after that trade, each on the reserves at its slot start: virtual SOL in 0.15 .. 7 SOL (= 0.1 .. 5 SOL
//          after a 30% sell); limit = 0.7 x the slot-start price.
//   CROSS  the first trade of an armed slot that leaves the price <= the limit (the fill a pre-sent limit buy behind it would get).
//          An agent trade that does not cross ends the window (the next window starts from that trade).
//   PAPER  our buy of `size` stands 5 / 10 / 20 / 40 / 80 block positions behind the crossing trade (the token's reserves as of
//          the last trade at or before that position) or lands at the end of the slot ("next"): filled if the price there is still
//          <= the limit.
//   EXIT   at the end of the slot of the first agent BUY (in a later slot) that puts the price >= tp x our entry price; else at the
//          end of slot fill + timer.
//   P&L    both own-impact conventions per row: `pnl` = our tokens are out of the pool when we sell (the convention that matched
//          the real bots within 10-25%), `pnl_c` = cautious, our sell lands on top of the recorded pool. 1.25% pump fee each way,
//          `trip_fee` per round trip. Failed-try bills are carried as counts x fee (tries per armed slot 3 and 5; 5,110 / 10,500).
//
// THE AGENT'S RESERVE RULE (Round 2, MEASURED: trade SOL within 1 lamport on 149 held-out agent txs; post-trade virtual SOL
// within 1e-6 on 96.9% of 1,680,605 agent trades; the other 3.1% sit at real SOL ~0.05, outside the band above).
//   state: V virtual SOL, K virtual tokens, R real SOL (all in the pump TradeEvent); offset S = V - R (30 SOL on a fresh curve)
//   every trade is constant product on (V, K); R moves by the trade's SOL, K by its tokens; other wallets leave S unchanged
//   the agent's instruction carries no amount, only b (u16):   sol = floor(R0 x (10000 - b) / 10000)
//   after an agent trade:                                      S1 = S0 x (R1 / R0) x (K1 / K0),   V1 = R1 + S1
//   so a sell's price drop is ~ 1 - b / 10000, known from the instruction BEFORE it executes (`predict`, `predict_drop`).
// =====================================================================================================================
use rustc_hash::{FxHashMap, FxHashSet};
use serde::Serialize;

pub type Pk = [u8; 32];

// ---- the agent (evidence: 12,262,783 agent trades on all 12 recorded collector runs 11-08 .. 11-19 carry exactly this signer and
// this event user; 3 txs opened in full + 160 for their arguments, out/r2_agenttx.txt, out/r2_agentargs.parquet) ----------------
/// the Mayhem program (the agent's txs call it; it calls pump's Sell / Buy inside)
pub const MAYHEM_PROGRAM: &str = "MAyhSmzXzV1pTf7LsNkrNwkWKTo4ougAJ1PPg47MD4e";
/// the fee payer / only signer of every agent tx
pub const AGENT_SIGNER: &str = "Gygj9QQby4j2jryqyqBHvLP7ctv2SaANgh4sCb69BUpA";
/// the `user` of the pump TradeEvent of every agent trade (holds the agent's tokens and SOL)
pub const AGENT_USER: &str = "BwWK17cbHxwWBKZkUYvzxLcNQ1YVyaFezduWbtm2de6s";
/// Mayhem program instruction discriminators (first 8 data bytes)
pub const IX_SELL: [u8; 8] = [0x33, 0xe6, 0x85, 0xa4, 0x01, 0x7f, 0x83, 0xad];
pub const IX_BUY: [u8; 8] = [0x66, 0x06, 0x3d, 0x12, 0x01, 0xda, 0xeb, 0xea];
/// a second buy form (32 accounts instead of 23; same data layout)
pub const IX_BUY2: [u8; 8] = [0xb8, 0x17, 0xee, 0x61, 0x67, 0xc5, 0xd3, 0x3d];
/// instruction data (28 bytes): [0..8] discriminator, [8..16] x: u64 = the market cap the sender saw (pre-trade price x 1e15),
/// [16..24] u64 0, [24..26] a: u16 = 2400 (always), [26..28] b: u16 (4,612 .. 9,834 seen)
pub const IX_LEN: usize = 28;
/// account positions in the instruction. Sell (21 accounts): 0 signer, 3 agent user, 4 mint, 9 bonding curve.
/// Buy (23 accounts): 0 signer, 3 mint, 5 agent user, 9 bonding curve. (IX_BUY2: not opened; `parse_agent_ix` returns no mint for it.)
pub const SELL_ACC_MINT: usize = 4;
pub const BUY_ACC_MINT: usize = 3;
pub const ACC_CURVE: usize = 9;
/// the two bots dissected (Round 1) and other wallets that buy first behind agent sells (Round 3), for the records' "who was there"
pub const BOT_FMN: &str = "FMN9nz2fs1X9XEVLi58VtQoJfsX75pySEsmvDQaTu25X";
pub const BOT_8QT: &str = "8qtTJ6UPTw2gWwxrJtCjxFU8drkPRDeENZ6e9Af9QxXT";
pub const BOTS_OTHER: [&str; 6] = ["ED955oi2oV3627hjsybxxpnA2QUV4QWsBHSc36hLVNre", "4LLrpASiWyGfxhFPexKjXzGdCdC7yA4STC3BCCVpCNDy", "29osZx6o2d3CQMpzajE8cyvB9EdYeGhmaFda13CMLoCL",
    "PirpGaKqx46rbCTGmsUeEYGjNmagVVoQmbXBUfXpkGM", "GRDBKj4zpGNJsYa9gMALKBXeepD1f1YxPgxVw7Fhwdg9", "3n2zw7DonkUMbbtCgreXdT4Zii6ZxtRBrSerUs2zP7FX"];

/// pump's fee on a buy / a sell (MEASURED on the bots' txs: 1.25% each way)
pub const FEE: f64 = 0.0125;
/// a fresh curve's offset (virtual - real SOL, lamports) and constant product
pub const S_FRESH: f64 = 30e9;
pub const K_FRESH: f64 = 30e9 * 1.073e15;
/// paper position rows: our buy stands this many block positions behind the crossing trade (-1 = the end of the slot)
pub const ROWS: [i32; 6] = [5, 10, 20, 40, 80, -1];
pub const NR: usize = 6;
/// dip64 PAPER v2 (FINDINGS D.i.5): the wallet-true rows 5 / 10 / 30 / 60 / 110 behind the cross and the next slot (the study's landing
/// rows): the sale goes INTO the curve with our own tokens still in the pool (pool = recorded pool + our buy), capped by the real SOL
/// reserve, less the REAL fixed costs of a trip (`Params::trip_real`). The six legacy rows above and their `pnl` / `pnl_c` are unchanged
pub const ROWS_W: [i32; 6] = [5, 10, 30, 60, 110, -1];
/// every row the core tracks: the legacy six, then the new positions 30 / 60 / 110
const ROWS_ALL: [i32; 9] = [5, 10, 20, 40, 80, -1, 30, 60, 110];
const NRA: usize = 9;
/// ROWS_W[i] is tracked as ROWS_ALL[W_IX[i]]
const W_IX: [usize; 6] = [0, 1, 6, 7, 8, 5];
/// dip64: pump's virtual token reserve when no real token is left (virtual - real token reserve = 279.9M tokens on EVERY curve:
/// MEASURED on all 1,879,281 Mayhem trade events of run_20261203_2330, each exactly 279.9e12)
pub const TOK_FLOOR: f64 = 279.9e12;
/// dip64 THE RESERVE GUARD's measure: real / virtual token reserve of a curve with `k` virtual tokens (0 = the curve is complete).
/// MEASURED (C8_GRADUATION, 6.5M agent buys): at 0.30 or more no single agent buy completed a curve; under 0.05, 85% did
pub fn reserve_ratio(k: f64) -> f64 { if k > TOK_FLOOR { (k - TOK_FLOOR) / k } else { 0.0 } }
/// the guard's default (hot key "mh_reserve_min")
pub const RESERVE_MIN: f64 = 0.30;

const B58: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
pub fn b58(k: &[u8]) -> String {
    let mut d: Vec<u8> = Vec::with_capacity(45);
    for &b in k {
        let mut c = b as u32;
        for x in d.iter_mut() { c += (*x as u32) << 8; *x = (c % 58) as u8; c /= 58; }
        while c > 0 { d.push((c % 58) as u8); c /= 58; }
    }
    let mut s: String = k.iter().take_while(|&&b| b == 0).map(|_| '1').collect();
    s.extend(d.iter().rev().map(|&x| B58[x as usize] as char));
    s
}
pub fn pk(s: &str) -> Option<Pk> {
    let mut out = [0u8; 32];
    for ch in s.bytes() {
        let mut c = B58.iter().position(|&x| x == ch)? as u32;
        for x in out.iter_mut().rev() { c += (*x as u32) * 58; *x = (c & 0xff) as u8; c >>= 8; }
        if c != 0 { return None; }
    }
    Some(out)
}
fn ser_pk<S: serde::Serializer>(k: &Pk, s: S) -> Result<S::Ok, S::Error> { s.serialize_str(&b58(k)) }

/// the frozen parameters
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Params {
    /// armed slots after an agent trade: +lo ..= +hi
    pub lo: u64, pub hi: u64,
    /// limit = limit x the slot-start price
    pub limit: f64,
    /// virtual SOL band at the slot start (lamports)
    pub v_lo: f64, pub v_hi: f64,
    /// the arming agent trade is at least the token's min_agn-th; the token has been seen for min_age slots
    pub min_agn: u32, pub min_age: u64,
    /// paper size (SOL into the curve)
    pub size: f64,
    /// exit: price >= tp x entry on an agent buy, else timer slots after the fill slot
    pub tp: f64, pub timer: u64,
    /// paper costs (SOL): one round trip's tx fees + tips; a failed try (two values carried)
    pub trip_fee: f64, pub fail_fee: [f64; 2],
    /// tries per armed slot (two values carried)
    pub tries: [u32; 2],
    /// a book idle this many slots is forgotten
    pub idle_slots: u64,
    /// dip64 paper v2: the REAL fixed cost of one round trip (SOL): MEASURED on r122's 44 sold fills (4 Dec): buy tip 0.43 + sell tip
    /// 1.20 + sell priority 0.61 mSOL = 2.24 mSOL (the legacy `trip_fee` 0.65 mSOL was the plan, not the wallet)
    pub trip_real: f64,
}
impl Params {
    /// the held-out best of Round 4
    pub const V1: Params = Params { lo: 2, hi: 3, limit: 0.7, v_lo: 0.15e9, v_hi: 7.0e9, min_agn: 10, min_age: 60, size: 0.057, tp: 1.3, timer: 23, trip_fee: 0.65e-3,
        fail_fee: [5_110e-9, 10_500e-9], tries: [3, 5], idle_slots: 100_000, trip_real: 2.24e-3 };
    /// the alternate exit (FMN-like): 1.5x / 40 slots
    pub const ALT: Params = Params { tp: 1.5, timer: 40, ..Params::V1 };
    pub fn tag(&self) -> &'static str { if self.tp == 1.5 && self.timer == 40 { "alt" } else if *self == Params::V1 { "v1" } else { "custom" } }
}

// ---------------------------------------------------------------------------------------------------------------- the reserve rule

/// a Mayhem curve's reserves (lamports / raw tokens, as f64)
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Res { pub v: f64, pub k: f64, pub r: f64 }
impl Res {
    pub fn price(&self) -> f64 { self.v / self.k }
    pub fn offset(&self) -> f64 { self.v - self.r }
    /// any wallet but the agent: constant product; the offset stays
    pub fn after_buy(&self, sol: f64) -> (Res, f64) { let tok = self.k * sol / (self.v + sol); (Res { v: self.v + sol, k: self.k - tok, r: self.r + sol }, tok) }
    pub fn after_sell(&self, tok: f64) -> (Res, f64) { let sol = self.v * tok / (self.k + tok); (Res { v: self.v - sol, k: self.k + tok, r: self.r - sol }, sol) }
}

/// the simple reading of `b`: a sell's price drop (a buy's rise) is about this share
pub fn predict_drop(b: u16) -> f64 { (10_000u32.saturating_sub(b as u32)) as f64 / 10_000.0 }

/// an agent trade predicted from the PRE-trade reserves and the instruction's b: (reserves after, trade SOL, tokens, price move
/// p1 / p0 - 1). None: no real SOL to scale (R0 <= 0)
pub fn predict(pre: &Res, buy: bool, b: u16) -> Option<(Res, f64, f64, f64)> {
    if !(pre.r > 0.0) || !(pre.v > 0.0) || !(pre.k > 0.0) { return None; }
    let sol = (pre.r * (10_000u32.saturating_sub(b as u32)) as f64 / 10_000.0).floor();
    let (r1, k1, tok) = if buy { let tok = pre.k * sol / (pre.v + sol); (pre.r + sol, pre.k - tok, tok) } else {
        if sol >= pre.v { return None; }
        let tok = pre.k * sol / (pre.v - sol); (pre.r - sol, pre.k + tok, tok) };
    let s1 = pre.offset() * (r1 / pre.r) * (k1 / pre.k);
    let post = Res { v: r1 + s1, k: k1, r: r1 };
    Some((post, sol, tok, post.price() / pre.price() - 1.0))
}

/// the b an executed agent trade must have carried (its SOL against the real SOL before it)
pub fn implied_b(pre_r: f64, sol: f64) -> Option<u16> { (pre_r > 0.0).then(|| (10_000.0 * (1.0 - sol / pre_r)).round().clamp(0.0, 10_000.0) as u16) }

/// a Mayhem agent instruction seen before execution
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AgentIx { pub sell: bool, pub b: u16, pub a: u16, pub x: u64, pub mint: Option<Pk>, pub curve: Option<Pk> }

/// decode an instruction of the Mayhem program (`data`, its account keys in order). None: not an agent Sell / Buy
pub fn parse_agent_ix(data: &[u8], accounts: &[Pk]) -> Option<AgentIx> {
    if data.len() < IX_LEN { return None; }
    let d: [u8; 8] = data[..8].try_into().ok()?;
    let (sell, mint_at) = if d == IX_SELL { (true, Some(SELL_ACC_MINT)) } else if d == IX_BUY { (false, Some(BUY_ACC_MINT)) } else if d == IX_BUY2 { (false, None) } else { return None };
    Some(AgentIx { sell, x: u64::from_le_bytes(data[8..16].try_into().ok()?), a: u16::from_le_bytes([data[24], data[25]]), b: u16::from_le_bytes([data[26], data[27]]),
        mint: mint_at.and_then(|i| accounts.get(i).copied()), curve: mint_at.and_then(|_| accounts.get(ACC_CURVE).copied()) })
}

// ---------------------------------------------------------------------------------------------------------------- inputs

/// one executed pump trade of a Mayhem token (chain order). `rsol`: the event's real SOL reserves after the trade (TradeEvent
/// offset 113) when the feed carries it; None = kept by the book (R moves by the trade's SOL). `b`: the agent instruction's b when
/// the caller has the instruction; None = the implied one.
#[derive(Clone, Copy, Debug)]
pub struct Tr { pub slot: u64, pub idx: u32, pub mint: Pk, pub user: Pk, pub agent: bool, pub buy: bool, pub sol: u64, pub tok: u64, pub vsol: u64, pub vtok: u64, pub rsol: Option<u64>, pub b: Option<u16> }

/// a token's book
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Book { pub res: Res, pub r_known: bool, pub first_slot: u64, pub last_slot: u64, pub agn: u32, pub last_ag_slot: u64 }

// ---------------------------------------------------------------------------------------------------------------- the record

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct RowRec {
    /// block positions behind the crossing trade (-1: the end of the slot)
    pub row: i32,
    pub fill: bool,
    /// price at our position / the limit price (<= 1 fills)
    pub p_vs_limit: f64,
    /// tokens bought (raw), our entry price x 1e9
    pub tok: f64,
    /// "tp" | "timer" | "" (no fill)
    pub exit: &'static str,
    pub exit_slot: u64,
    /// price at the exit / our entry price
    pub exit_x: f64,
    /// net SOL after pump fees and trip_fee: our tokens out of the pool at the exit / cautious (sold on top of the recorded pool)
    pub pnl: f64, pub pnl_c: f64,
}

/// dip64 paper v2: one wallet-true row (ROWS_W)
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct RowW {
    pub row: i32,
    pub fill: bool,
    /// "tp" | "timer" | "" (no fill)
    pub exit: &'static str,
    pub exit_slot: u64,
    /// net SOL: sold INTO the curve with our own tokens in the pool (capped by the real SOL reserve), pump fees, `trip_real`
    pub pnl_w: f64,
}

/// one window = one arming agent trade (kind "mh1")
#[derive(Clone, Debug, Serialize)]
pub struct Rec {
    pub kind: &'static str, pub params: &'static str,
    #[serde(serialize_with = "ser_pk")] pub mint: Pk,
    /// the agent trade that armed it
    pub ag_slot: u64, pub ag_idx: u32, pub ag_buy: bool, pub ag_n: u32, pub ag_b: Option<u16>,
    /// first armed slot (0: none), armed slots, the first one's reserves, price x 1e9 and limit x 1e9
    pub arm_slot: u64, pub armed_slots: u32, pub band_skips: u32,
    pub arm_v: f64, pub arm_k: f64, pub arm_r: f64, pub p_ref: f64, pub limit: f64,
    /// "cross" | "cross_nofill" | "agent_traded" | "expired" | "end"
    pub end: &'static str,
    /// the crossing trade (slot 0: none)
    pub x_slot: u64, pub x_idx: u32, pub x_agent: bool, pub x_sol: f64,
    /// b of the crossing agent sell (the instruction's when fed, else implied), its drop predicted from b and the pre-trade reserves, the realised drop
    pub x_b: Option<u16>, pub x_b_fed: bool, pub drop_pred: Option<f64>, pub drop_real: f64,
    /// reserves before / after the crossing trade
    pub x_v0: f64, pub x_k0: f64, pub x_r0: f64, pub x_v1: f64, pub x_k1: f64, pub x_r1: f64,
    /// who bought in the crossing slot after the cross: first buy by anyone but the agent, FMN, 8qt, another listed bot (tx index)
    pub buy1_idx: Option<u32>, pub fmn_idx: Option<u32>, pub q8_idx: Option<u32>, pub bot_idx: Option<u32>, pub bot: Option<String>,
    pub rows: [RowRec; NR],
    /// dip64 paper v2: the wallet-true rows (ROWS_W: 5 / 10 / 30 / 60 / 110 / next slot) and the real trip cost they carry
    pub rows_w: [RowW; NR], pub trip_real: f64,
    /// tries a pre-send would have sent (armed slots x tries per slot) and their bill (SOL) at each fee: [tries a, tries b], [fee x][tries y]
    pub tries: [u32; 2], pub try_bill: [[f64; 2]; 2],
    pub size: f64, pub trip_fee: f64,
}

// ---------------------------------------------------------------------------------------------------------------- the core

#[derive(Clone, Copy, Debug, PartialEq)]
enum St { Waiting, Armed(u64), Crossed(u64), Holding(u64) }
#[derive(Clone, Copy, Debug, Default)]
struct Row { v: f64, k: f64, fill: bool, tok: f64, pe: f64, exit_at: u64, why: u8, done: bool }
struct Win { st: St, next: u64, hi: u64, lim: f64, rec: Rec, rows: [Row; NRA] }

pub struct Core {
    pub p: Params,
    pub books: FxHashMap<Pk, Book>,
    wins: FxHashMap<Pk, Win>,
    pub out: Vec<Rec>,
    pub cur_slot: u64,
    agent_user: Pk, fmn: Pk, q8: Pk, bots: FxHashSet<Pk>,
    pub n_trades: u64, pub n_agent: u64, pub n_windows: u64, pub n_unarmed: u64, pub n_ignored: u64,
    last_retire: u64,
}

impl Core {
    pub fn new(p: Params) -> Core {
        Core { p, books: FxHashMap::default(), wins: FxHashMap::default(), out: Vec::new(), cur_slot: 0, agent_user: pk(AGENT_USER).unwrap(), fmn: pk(BOT_FMN).unwrap(), q8: pk(BOT_8QT).unwrap(),
            bots: BOTS_OTHER.iter().filter_map(|s| pk(s)).collect(), n_trades: 0, n_agent: 0, n_windows: 0, n_unarmed: 0, n_ignored: 0, last_retire: 0 }
    }
    pub fn is_agent_user(&self, u: &Pk) -> bool { *u == self.agent_user }
    pub fn take(&mut self) -> Vec<Rec> { std::mem::take(&mut self.out) }
    pub fn open_windows(&self) -> usize { self.wins.len() }
    /// dip53 wiring: the windows in an armed slot now (the ones a pre-send would be sending tries for)
    pub fn armed_windows(&self) -> usize { self.wins.values().filter(|w| matches!(w.st, St::Armed(_))).count() }
    /// dip55 (read only): the window the agent trade at (slot, idx) just opened on `mint`: (its first, its last armed slot, the
    /// book's reserves after that trade). None: that trade opened none (too few agent trades / too young / a window already open)
    pub fn window_of(&self, mint: &Pk, slot: u64, idx: u32) -> Option<(u64, u64, Res)> {
        let w = self.wins.get(mint).filter(|w| w.rec.ag_slot == slot && w.rec.ag_idx == idx && w.st == St::Waiting)?;
        Some((w.next, w.hi, self.books.get(mint)?.res))
    }
    /// a token's state known before the first trade seen (the preload; a create: Res { v: 30e9, k: 1.073e15, r: 0 })
    pub fn preload(&mut self, mint: Pk, b: Book) { self.books.insert(mint, b); }
    /// "would this agent instruction cross an armed window's limit?" for a tx seen before execution: (predicted price / limit, predicted
    /// reserves after). None: no armed window on the mint now, or no book
    pub fn shred_check(&self, mint: &Pk, sell: bool, b: u16) -> Option<(f64, Res)> {
        let w = self.wins.get(mint)?;
        if !matches!(w.st, St::Armed(_)) { return None; }
        let (post, ..) = predict(&self.books.get(mint)?.res, !sell, b)?;
        Some((post.price() / w.lim, post))
    }

    /// the slot clock (call it at least once per slot, before that slot's trades; `trade` calls it too)
    pub fn clock(&mut self, slot: u64) {
        if slot <= self.cur_slot { return; }
        let upto = slot - 1; // every slot <= upto is complete
        self.cur_slot = slot;
        if !self.wins.is_empty() {
            let keys: Vec<Pk> = self.wins.keys().copied().collect();
            for m in keys { self.roll(&m, upto); }
        }
        if slot >= self.last_retire + 5_000 {
            self.last_retire = slot;
            let (idle, wins) = (self.p.idle_slots, &self.wins);
            self.books.retain(|k, b| b.last_slot + idle >= slot || wins.contains_key(k));
        }
    }

    fn roll(&mut self, m: &Pk, upto: u64) {
        let Some((res, r_known)) = self.books.get(m).map(|b| (b.res, b.r_known)) else { return };
        let p = self.p;
        let mut emit = false;
        if let Some(w) = self.wins.get_mut(m) {
            loop {
                match w.st {
                    St::Armed(t) if t <= upto => { w.next = t + 1; w.st = St::Waiting; }
                    St::Crossed(t) if t <= upto => {
                        let x = p.size * 1e9;
                        // dip64: `any` = a legacy row filled (the record's "end", as before); `any_w` = one of the new positions did
                        let (mut any, mut any_w) = (false, false);
                        for (j, r) in w.rows.iter_mut().enumerate() {
                            if ROWS_ALL[j] < 0 { r.v = res.v; r.k = res.k; }
                            let pr = r.v / r.k;
                            if j < NR { w.rec.rows[j].row = ROWS[j]; w.rec.rows[j].p_vs_limit = pr / w.lim; }
                            if pr <= w.lim {
                                r.fill = true; r.tok = r.k * x / (r.v + x); r.pe = x / r.tok;
                                if j < NR { any = true; w.rec.rows[j].fill = true; w.rec.rows[j].tok = r.tok; } else { any_w = true; }
                            } else { r.done = true; }
                        }
                        for (i, wi) in W_IX.iter().enumerate() { w.rec.rows_w[i].row = ROWS_W[i]; w.rec.rows_w[i].fill = w.rows[*wi].fill; }
                        w.rec.end = if any { "cross" } else { "cross_nofill" };
                        if any || any_w { w.st = St::Holding(t); } else { emit = true; break; }
                    }
                    St::Holding(t) => {
                        let x = p.size * 1e9;
                        let mut open = false;
                        for (j, r) in w.rows.iter_mut().enumerate() {
                            if r.done { continue; }
                            let due_tp = r.exit_at != 0 && r.exit_at <= upto;
                            let due_tm = upto >= t + p.timer;
                            if due_tp || due_tm {
                                let (why, at) = (if due_tp { "tp" } else { "timer" }, if due_tp { r.exit_at } else { t + p.timer });
                                if j < NR {
                                    let out = if res.k > r.tok * 1.02 { res.v * r.tok / (res.k - r.tok) * (1.0 - FEE) } else { 0.0 };
                                    let out_c = res.v * r.tok / (res.k + r.tok) * (1.0 - FEE);
                                    let rr = &mut w.rec.rows[j];
                                    rr.exit = why; rr.exit_slot = at; rr.exit_x = (res.v / res.k) / r.pe;
                                    rr.pnl = (out - x * (1.0 + FEE)) / 1e9 - p.trip_fee; rr.pnl_c = (out_c - x * (1.0 + FEE)) / 1e9 - p.trip_fee;
                                }
                                // dip64 paper v2: the sale INTO the curve with our own buy still in the pool: (V + x) T / K, never more than
                                // the real SOL there (R + x; R unknown: no cap), pump's fee, the real trip cost
                                if let Some(i) = W_IX.iter().position(|wi| *wi == j) {
                                    let gross = (res.v + x) * r.tok / res.k;
                                    let gross = if r_known { gross.min((res.r + x).max(0.0)) } else { gross };
                                    w.rec.rows_w[i] = RowW { row: ROWS_W[i], fill: true, exit: why, exit_slot: at, pnl_w: (gross * (1.0 - FEE) - x * (1.0 + FEE)) / 1e9 - p.trip_real };
                                }
                                r.done = true;
                            } else { open = true; }
                        }
                        if !open { emit = true; }
                        break;
                    }
                    St::Waiting => {
                        if w.next > w.hi { w.rec.end = "expired"; emit = true; break; }
                        if w.next > upto + 1 { break; }
                        // slot `next` starts now, on the reserves as they stand
                        if res.v >= p.v_lo && res.v <= p.v_hi {
                            let pr = res.price();
                            w.lim = p.limit * pr;
                            if w.rec.armed_slots == 0 { w.rec.arm_slot = w.next; w.rec.arm_v = res.v; w.rec.arm_k = res.k; w.rec.arm_r = res.r; w.rec.p_ref = pr * 1e9; w.rec.limit = w.lim * 1e9; }
                            w.rec.armed_slots += 1;
                            w.st = St::Armed(w.next);
                        } else { w.rec.band_skips += 1; w.next += 1; }
                    }
                    _ => break,
                }
            }
        }
        if emit { self.close(m); }
    }

    fn close(&mut self, m: &Pk) {
        if let Some(mut w) = self.wins.remove(m) {
            if w.rec.armed_slots == 0 { self.n_unarmed += 1; return; }
            let p = &self.p;
            for a in 0..2 { w.rec.tries[a] = w.rec.armed_slots * p.tries[a]; for f in 0..2 { w.rec.try_bill[f][a] = w.rec.tries[a] as f64 * p.fail_fee[f]; } }
            self.n_windows += 1;
            self.out.push(w.rec);
        }
    }

    /// one executed trade (chain order)
    pub fn trade(&mut self, t: &Tr) {
        self.clock(t.slot);
        self.n_trades += 1;
        let agent = t.agent || t.user == self.agent_user;
        let post_v = t.vsol as f64; let post_k = t.vtok as f64; let sol = t.sol as f64;
        let bk = self.books.entry(t.mint).or_insert_with(|| {
            // first sight: the reserves before this trade from the trade itself; real SOL known only on a fresh curve
            let (v0, k0) = if t.buy { (post_v - sol, post_k + t.tok as f64) } else { (post_v + sol, post_k - t.tok as f64) };
            let fresh = (v0 * k0 / K_FRESH - 1.0).abs() < 0.005;
            let (r0, known) = match t.rsol { Some(r) => (if t.buy { r as f64 - sol } else { r as f64 + sol }, true), None => (if fresh { v0 - S_FRESH } else { 0.0 }, fresh) };
            Book { res: Res { v: v0, k: k0, r: r0 }, r_known: known, first_slot: t.slot, last_slot: t.slot, agn: 0, last_ag_slot: 0 }
        });
        let pre = bk.res;
        let pre_known = bk.r_known && pre.r > 0.0;
        let post_r = match t.rsol { Some(r) => { bk.r_known = true; r as f64 } None => if t.buy { pre.r + sol } else { pre.r - sol } };
        let post = Res { v: post_v, k: post_k, r: post_r };
        bk.res = post; bk.last_slot = t.slot;
        if agent { bk.agn += 1; bk.last_ag_slot = t.slot; self.n_agent += 1; }
        let (agn, first_slot) = (bk.agn, bk.first_slot);
        let b_imp = if agent && pre_known { implied_b(pre.r, sol) } else { None };
        let b_use = if agent { t.b.or(b_imp) } else { None };
        let p1 = post.price();
        let mut ended = false;
        if let Some(w) = self.wins.get_mut(&t.mint) {
            match w.st {
                St::Armed(s) if s == t.slot => {
                    if p1 <= w.lim {
                        let r = &mut w.rec;
                        r.x_slot = t.slot; r.x_idx = t.idx; r.x_agent = agent; r.x_sol = sol / 1e9; r.x_b = b_use; r.x_b_fed = agent && t.b.is_some();
                        r.drop_real = 1.0 - p1 / pre.price();
                        r.drop_pred = match (agent, b_use) { (true, Some(b)) => predict(&pre, t.buy, b).map(|x| -x.3), _ => None };
                        r.x_v0 = pre.v; r.x_k0 = pre.k; r.x_r0 = pre.r; r.x_v1 = post.v; r.x_k1 = post.k; r.x_r1 = post.r;
                        for row in w.rows.iter_mut() { row.v = post.v; row.k = post.k; }
                        w.st = St::Crossed(s);
                    } else if agent { w.rec.end = "agent_traded"; ended = true; }
                }
                St::Crossed(s) if s == t.slot => {
                    for (j, row) in w.rows.iter_mut().enumerate() { if ROWS_ALL[j] >= 0 && t.idx <= w.rec.x_idx + ROWS_ALL[j] as u32 { row.v = post.v; row.k = post.k; } }
                    if t.buy && !agent {
                        let r = &mut w.rec;
                        if r.buy1_idx.is_none() { r.buy1_idx = Some(t.idx); }
                        if t.user == self.fmn { if r.fmn_idx.is_none() { r.fmn_idx = Some(t.idx); } }
                        else if t.user == self.q8 { if r.q8_idx.is_none() { r.q8_idx = Some(t.idx); } }
                        else if r.bot_idx.is_none() && self.bots.contains(&t.user) { r.bot_idx = Some(t.idx); r.bot = Some(b58(&t.user)[..8].to_string()); }
                    }
                }
                St::Holding(s) => {
                    if agent && t.buy && t.slot > s {
                        let tp = self.p.tp;
                        for row in w.rows.iter_mut() { if !row.done && row.exit_at == 0 && p1 / row.pe >= tp { row.exit_at = t.slot; } }
                    }
                }
                St::Waiting => { if agent { w.rec.end = "agent_traded"; ended = true; } }
                _ => {}
            }
        }
        if ended { self.close(&t.mint); }
        if agent {
            if self.wins.contains_key(&t.mint) { self.n_ignored += 1; }
            else if agn >= self.p.min_agn && t.slot >= first_slot + self.p.min_age {
                let rec = Rec { kind: "mh1", params: self.p.tag(), mint: t.mint, ag_slot: t.slot, ag_idx: t.idx, ag_buy: t.buy, ag_n: agn, ag_b: b_use, arm_slot: 0, armed_slots: 0, band_skips: 0,
                    arm_v: 0.0, arm_k: 0.0, arm_r: 0.0, p_ref: 0.0, limit: 0.0, end: "end", x_slot: 0, x_idx: 0, x_agent: false, x_sol: 0.0, x_b: None, x_b_fed: false, drop_pred: None, drop_real: 0.0,
                    x_v0: 0.0, x_k0: 0.0, x_r0: 0.0, x_v1: 0.0, x_k1: 0.0, x_r1: 0.0, buy1_idx: None, fmn_idx: None, q8_idx: None, bot_idx: None, bot: None, rows: [RowRec::default(); NR],
                    rows_w: [RowW::default(); NR], trip_real: self.p.trip_real,
                    tries: [0; 2], try_bill: [[0.0; 2]; 2], size: self.p.size, trip_fee: self.p.trip_fee };
                self.wins.insert(t.mint, Win { st: St::Waiting, next: t.slot + self.p.lo, hi: t.slot + self.p.hi, lim: 0.0, rec, rows: [Row::default(); NRA] });
            }
        }
    }

    /// the end of a replay: every slot seen is complete; open windows are closed as they stand ("end" keeps their state's name)
    pub fn finish(&mut self) {
        let s = self.cur_slot + self.p.timer + self.p.hi + 2;
        self.clock(s);
        let keys: Vec<Pk> = self.wins.keys().copied().collect();
        for m in keys { self.close(&m); }
    }
}

/// the preload file's entries (ops/strategies/mh1/mh1_preload.py): {"mh1_books": 1, "slot": N, "books": {mint: [first_slot, last_slot, agn, last_ag_slot, v, k, r]}}
pub fn preload_json(core: &mut Core, text: &str) -> Result<(usize, u64), String> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if v["mh1_books"].as_u64() != Some(1) { return Err("not an mh1 preload".into()); }
    let mut n = 0;
    for (m, a) in v["books"].as_object().ok_or("books")? {
        let (Some(mint), Some(a)) = (pk(m), a.as_array()) else { continue };
        if a.len() < 7 { continue; }
        let f = |i: usize| a[i].as_f64().unwrap_or(0.0);
        core.preload(mint, Book { res: Res { v: f(4), k: f(5), r: f(6) }, r_known: true, first_slot: f(0) as u64, last_slot: f(1) as u64, agn: f(2) as u32, last_ag_slot: f(3) as u64 });
        n += 1;
    }
    Ok((n, v["slot"].as_u64().unwrap_or(0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn m(n: u8) -> Pk { [n; 32] }
    fn agent() -> Pk { pk(AGENT_USER).unwrap() }

    #[test]
    fn mh1_keys_and_ix() {
        for s in [MAYHEM_PROGRAM, AGENT_SIGNER, AGENT_USER, BOT_FMN, BOT_8QT] { assert_eq!(b58(&pk(s).unwrap()), s); }
        assert!(BOTS_OTHER.iter().all(|s| pk(s).is_some()));
        // the Sell opened in full (sig 53ihM1Ud.., slot 471117916): data 33e685a4017f83ad 7f8c32fe1b000000 0000000000000000 6009 251d
        let data = [0x33, 0xe6, 0x85, 0xa4, 0x01, 0x7f, 0x83, 0xad, 0x7f, 0x8c, 0x32, 0xfe, 0x1b, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x60, 0x09, 0x25, 0x1d];
        let acc: Vec<Pk> = (0..21).map(|i| m(i as u8)).collect();
        let ix = parse_agent_ix(&data, &acc).unwrap();
        assert_eq!((ix.sell, ix.b, ix.a, ix.x, ix.mint, ix.curve), (true, 7461, 2400, 120_228_842_623, Some(m(4)), Some(m(9))));
        let mut buy = data; buy[..8].copy_from_slice(&IX_BUY);
        assert_eq!(parse_agent_ix(&buy, &acc).unwrap().mint, Some(m(3)));
        buy[..8].copy_from_slice(&IX_BUY2);
        assert_eq!(parse_agent_ix(&buy, &acc).map(|x| (x.sell, x.mint)), Some((false, None)));
        assert!(parse_agent_ix(&data[..27], &acc).is_none());
        assert!(parse_agent_ix(&[0u8; 28], &acc).is_none());
        assert_eq!(predict_drop(7000), 0.3);
    }

    /// agent trades recorded on chain (run_20261118_1745, mint BE3UNjAQ..): pre-state, side, b implied by the trade, the post-state
    #[test]
    fn mh1_reserve_rule_on_recorded_agent_trades() {
        // (V0, K0, R0, buy, sol, tok, V1, K1, R1)
        let rows: [(f64, f64, f64, bool, f64, f64, f64, f64, f64); 4] = [
            (30_778_421_413.0, 1_045_862_605_291_351.0, 778_421_413.0, true, 172_653_869.0, 5_834_117_994_310.0, 37_400_609_125.0, 1_040_028_487_297_041.0, 951_075_282.0),
            (37_599_374_556.0, 1_034_530_478_064_198.0, 1_149_840_713.0, true, 299_763_473.0, 8_182_625_388_249.0, 47_038_074_492.0, 1_026_347_852_675_949.0, 1_449_604_186.0),
            (58_415_170_120.0, 1_018_888_841_267_165.0, 1_812_989_745.0, false, 807_686_930.0, 14_285_352_452_098.0, 32_831_258_675.0, 1_033_174_193_719_263.0, 1_005_302_815.0),
            (32_831_258_675.0, 1_033_174_193_719_263.0, 1_005_302_815.0, false, 223_076_693.0, 7_068_075_233_243.0, 25_715_414_552.0, 1_040_242_268_952_506.0, 782_226_122.0),
        ];
        for (v0, k0, r0, buy, sol, tok, v1, k1, r1) in rows {
            let pre = Res { v: v0, k: k0, r: r0 };
            // the state rule alone, from the executed amounts
            let s1 = pre.offset() * (r1 / r0) * (k1 / k0);
            assert!(((r1 + s1) / v1 - 1.0).abs() < 1e-7, "{}", (r1 + s1) / v1);
            // from b: the trade's SOL to the lamport's neighbourhood (b is in bps: the SOL is exact only for the real b), reserves to 2e-4
            let b = implied_b(r0, sol).unwrap();
            let (post, sol_p, tok_p, mv) = predict(&pre, buy, b).unwrap();
            assert!((sol_p / sol - 1.0).abs() < 6e-4 && (tok_p / tok - 1.0).abs() < 6e-4, "{b} {sol_p} {sol}");
            assert!((post.v / v1 - 1.0).abs() < 6e-4 && (post.k / k1 - 1.0).abs() < 1e-5 && (post.r / r1 - 1.0).abs() < 6e-4);
            let real = (v1 / k1) / (v0 / k0) - 1.0;
            assert!((mv - real).abs() < 5e-4, "{mv} {real}");
            if !buy { assert!((predict_drop(b) + real).abs() < 2e-3); }
        }
        assert!(predict(&Res { v: 1e9, k: 1e15, r: 0.0 }, false, 5000).is_none());
        // other wallets: constant product, offset unchanged
        let pre = Res { v: 20e9, k: 1e15, r: 2e9 };
        let (a, tok) = pre.after_buy(1e9);
        assert!((a.v * a.k / (pre.v * pre.k) - 1.0).abs() < 1e-12 && a.offset() == pre.offset() && tok > 0.0);
        let (s, sol) = a.after_sell(tok);
        assert!((s.v / pre.v - 1.0).abs() < 1e-12 && (sol / 1e9 - 1.0).abs() < 1e-9);
    }

    /// a hand-made token: the window's life, the paper rows, both own-impact numbers
    struct Sim { c: Core, res: Res, mint: Pk }
    impl Sim {
        fn new() -> Sim { let mut c = Core::new(Params::V1); let res = Res { v: 2e9, k: 1e15, r: 1e9 }; c.preload(m(1), Book { res, r_known: true, first_slot: 100, last_slot: 100, agn: 20, last_ag_slot: 0 }); Sim { c, res, mint: m(1) } }
        fn other(&mut self, slot: u64, idx: u32, user: Pk, buy: bool, amt: f64) {
            let (post, x) = if buy { self.res.after_buy(amt) } else { self.res.after_sell(amt) };
            let (sol, tok) = if buy { (amt, x) } else { (x, amt) };
            self.res = post;
            self.c.trade(&Tr { slot, idx, mint: self.mint, user, agent: false, buy, sol: sol as u64, tok: tok as u64, vsol: post.v as u64, vtok: post.k as u64, rsol: Some(post.r as u64), b: None });
            self.res = self.c.books[&self.mint].res;
        }
        fn agent(&mut self, slot: u64, idx: u32, buy: bool, b: u16, fed: bool) {
            let (post, sol, tok, _) = predict(&self.res, buy, b).unwrap();
            self.c.trade(&Tr { slot, idx, mint: self.mint, user: agent(), agent: false, buy, sol: sol as u64, tok: tok as u64, vsol: post.v as u64, vtok: post.k as u64, rsol: Some(post.r as u64), b: fed.then_some(b) });
            self.res = self.c.books[&self.mint].res;
        }
    }

    #[test]
    fn mh1_window_cross_fill_exit() {
        let mut s = Sim::new();
        s.agent(1000, 50, true, 9000, false);                // arms 1002, 1003
        assert_eq!(s.c.open_windows(), 1);
        s.c.clock(1002);
        let p_ref = s.res.price();
        // the shred hook: a sell with b = 6500 would cross (price x 0.65), b = 8000 would not
        assert!(s.c.shred_check(&m(1), true, 6500).unwrap().0 < 1.0 && s.c.shred_check(&m(1), true, 8000).unwrap().0 > 1.0);
        s.other(1002, 10, m(7), true, 1e6);                  // a small buy: nothing
        s.c.clock(1003);
        s.agent(1003, 100, false, 6000, true);               // a 40% sell in armed slot 1003: the cross
        let p_x = s.res.price();
        assert!(p_x <= 0.7 * p_ref * 1.02);
        s.other(1003, 104, pk(BOT_FMN).unwrap(), true, 5e7); // FMN 4 positions behind: in front of rows 5.. but still under the limit
        s.other(1003, 130, m(8), true, 4e8);                 // a big buy 30 positions behind: rows 40, 80 and "next" see a price over the limit
        s.c.clock(1004);
        assert!(s.c.take().is_empty(), "positions open");
        s.agent(1006, 20, true, 6000, false);                // +40%: the take-profit for the filled rows
        s.other(1006, 60, m(9), false, 1e12);
        s.c.clock(1007);
        let recs = s.c.take();
        assert_eq!(recs.len(), 1);
        let r = &recs[0];
        assert_eq!((r.kind, r.params, r.end, r.ag_slot, r.arm_slot, r.armed_slots, r.x_slot, r.x_idx, r.x_agent, r.x_b, r.x_b_fed), ("mh1", "v1", "cross", 1000, 1002, 2, 1003, 100, true, Some(6000), true));
        assert!((r.drop_pred.unwrap() - r.drop_real).abs() < 1e-6 && r.drop_real > 0.40 && r.drop_real < 0.50, "{:?} {}", r.drop_pred, r.drop_real);
        assert_eq!((r.buy1_idx, r.fmn_idx, r.q8_idx, r.bot_idx), (Some(104), Some(104), None, None));
        let fills: Vec<bool> = r.rows.iter().map(|x| x.fill).collect();
        assert_eq!(fills, [true, true, true, false, false, false]);
        for x in &r.rows[..3] {
            assert_eq!((x.exit, x.exit_slot), ("tp", 1006));
            assert!(x.pnl > x.pnl_c && x.pnl > 0.0 && x.exit_x >= 1.3, "{x:?}");
        }
        assert!(r.rows[3].p_vs_limit > 1.0 && r.rows[5].row == -1);
        assert_eq!(r.tries, [6, 10]);
        assert!((r.try_bill[0][1] - 10.0 * 5_110e-9).abs() < 1e-15 && (r.try_bill[1][0] - 6.0 * 10_500e-9).abs() < 1e-15);
        // the record is one flat JSON object
        let j = serde_json::to_value(r).unwrap();
        assert_eq!(j["kind"], "mh1"); assert_eq!(j["mint"], b58(&m(1))); assert_eq!(j["rows"][0]["row"], 5);
        // the agent trades at 1003 (the cross) and 1006 came while the window was open: ignored as arming trades
        assert_eq!(s.c.n_ignored, 2);
        // dip64 paper v2: rows 5 / 10 / 30 / 60 / 110 / next. 5 and 10 are the legacy positions (same fills, same exit); the big buy 30
        // behind lifts 30 / 60 / 110 and the slot's end over the limit. The wallet-true result sells INTO the curve with our tokens in
        // the pool and pays the real trip cost: below the optimistic `pnl`, and between it and... never above `pnl`
        assert_eq!(r.rows_w.iter().map(|x| x.row).collect::<Vec<_>>(), ROWS_W.to_vec());
        assert_eq!(r.rows_w.iter().map(|x| x.fill).collect::<Vec<_>>(), [true, true, false, false, false, false]);
        assert_eq!(r.trip_real, 2.24e-3);
        for (i, x) in r.rows_w[..2].iter().enumerate() {
            assert_eq!((x.exit, x.exit_slot), ("tp", 1006));
            assert!(x.pnl_w < r.rows[i].pnl - (r.trip_real - r.trip_fee) + 1e-12, "{x:?} {:?}", r.rows[i]);
            // by hand: gross = (V + x) tok / K at the exit pool, fee 1.25% each way, 2.24 mSOL
            let (v, k) = (s.res.v, s.res.k);
            let _ = (v, k);
            assert!(x.pnl_w.is_finite() && x.pnl_w > -0.06);
        }
        assert!(j["rows_w"][4]["row"] == 110 && j["rows_w"][5]["row"] == -1 && j["trip_real"] == 2.24e-3);
    }

    /// dip64 paper v2 by hand: one fill at every position, a timer exit on an unchanged pool: the wallet-true loss is the round trip's
    /// own impact (zero on an unchanged pool: we sell back what we bought), pump's two fees and the real trip cost
    #[test]
    fn mh1_paper_v2_own_tokens_in_the_pool() {
        let mut s = Sim::new();
        s.agent(1000, 5, true, 9500, false);
        s.c.clock(1002);
        s.agent(1002, 40, false, 5000, false);          // the cross; nothing else trades
        s.c.clock(1002 + 24);
        let r = s.c.take();
        assert_eq!((r.len(), r[0].end), (1, "cross"));
        let x = Params::V1.size * 1e9;
        for w in &r[0].rows_w {
            assert!(w.fill && w.exit == "timer" && w.exit_slot == 1002 + 23, "{w:?}");
            // sold into the same pool we bought from: gross = x exactly; the loss = 2 x 1.25% of x + 2.24 mSOL
            let want = (x * (1.0 - FEE) - x * (1.0 + FEE)) / 1e9 - 2.24e-3;
            assert!((w.pnl_w - want).abs() < 1e-9, "{} {want}", w.pnl_w);
        }
        // the legacy optimistic row says less of a loss (our tokens out of the pool), the cautious one more own impact
        assert!(r[0].rows[0].pnl > r[0].rows_w[0].pnl_w && r[0].rows[0].pnl_c < r[0].rows[0].pnl);
        // the reserve guard's measure
        assert_eq!(reserve_ratio(TOK_FLOOR), 0.0);
        assert!((reserve_ratio(1.073e15) - 793.1 / 1073.0).abs() < 1e-12 && (reserve_ratio(TOK_FLOOR / 0.7) - 0.30).abs() < 1e-12 && reserve_ratio(1e14) == 0.0);
    }

    #[test]
    fn mh1_window_ends_and_timer() {
        // an agent trade that does not cross ends the window and arms the next one
        let mut s = Sim::new();
        s.agent(1000, 5, true, 9500, false);
        s.c.clock(1002);
        s.agent(1002, 9, false, 9000, false);                // 10% sell: no cross
        let r = s.c.take(); assert_eq!((r.len(), r[0].end, r[0].armed_slots), (1, "agent_traded", 1));
        // the new window (armed 1004, 1005) expires
        s.c.clock(1007);
        let r = s.c.take(); assert_eq!((r.len(), r[0].end, r[0].ag_slot, r[0].armed_slots, r[0].tries), (1, "expired", 1002, 2, [6, 10]));
        // an agent trade before the first armed slot: nothing was armed, no record
        s.agent(1010, 1, true, 9500, false);
        s.agent(1011, 1, true, 9500, false);
        assert!(s.c.take().is_empty()); assert_eq!(s.c.n_unarmed, 1);
        // a cross, then no agent buy: the timer exit at fill slot + 23, a loss of about the fees
        s.c.clock(1013);
        s.agent(1013, 40, false, 5000, false);
        s.c.clock(1013 + 23);
        assert!(s.c.take().is_empty());
        s.c.clock(1013 + 24);
        let r = s.c.take();
        assert_eq!((r.len(), r[0].end, r[0].x_b_fed), (1, "cross", false));
        assert!(r[0].rows.iter().all(|x| x.fill && x.exit == "timer" && x.exit_slot == 1036 && x.pnl < 0.0 && x.pnl > -0.004), "{:?}", r[0].rows);
        // outside the reserve band nothing arms
        let mut c = Core::new(Params::V1);
        c.preload(m(2), Book { res: Res { v: 20e9, k: 1e15, r: 3e9 }, r_known: true, first_slot: 1, last_slot: 1, agn: 50, last_ag_slot: 0 });
        c.trade(&Tr { slot: 500, idx: 1, mint: m(2), user: agent(), agent: true, buy: true, sol: 1, tok: 1, vsol: 20_000_000_000, vtok: 1_000_000_000_000_000, rsol: None, b: None });
        c.clock(510);
        assert!(c.take().is_empty()); assert_eq!(c.n_unarmed, 1);
        // too young / too few agent trades: no window at all
        let mut c = Core::new(Params::ALT);
        assert_eq!(c.p.tag(), "alt");
        c.trade(&Tr { slot: 500, idx: 1, mint: m(3), user: agent(), agent: true, buy: true, sol: 1_000_000, tok: 1, vsol: 30_001_000_000, vtok: 1_072_964_000_000_000, rsol: None, b: None });
        assert_eq!(c.open_windows(), 0);
        assert!(c.books[&m(3)].r_known, "a fresh curve's real SOL is known from the first trade");
    }

    #[test]
    fn mh1_preload_text() {
        let mut c = Core::new(Params::V1);
        let t = format!(r#"{{"mh1_books":1,"slot":123,"books":{{"{}":[10,120,33,119,2000000000,1000000000000000,1000000000]}}}}"#, b58(&m(5)));
        assert_eq!(preload_json(&mut c, &t), Ok((1, 123)));
        let b = c.books[&m(5)]; assert_eq!((b.first_slot, b.last_slot, b.agn, b.last_ag_slot, b.res.r), (10, 120, 33, 119, 1e9));
        assert!(preload_json(&mut c, "{}").is_err());
    }
    /// the committed tape (testdata/mh1/tape.mh1: 14 tokens, 9,000 slots of the 11-18 recording) against the Python reference's windows
    /// (ops/strategies/mh1/mh1_ref.py, written independently; expect_v1.mh1 / expect_alt.mh1): every window, every paper cell
    #[test]
    fn mh1_fixture_parity_with_python_reference() {
        let dir = format!("{}/testdata/mh1", env!("CARGO_MANIFEST_DIR"));
        let tape = std::fs::read_to_string(format!("{dir}/tape.mh1")).unwrap();
        let close = |a: f64, b: f64| a == b || (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1e-12);
        for (p, file) in [(Params::V1, "expect_v1.mh1"), (Params::ALT, "expect_alt.mh1")] {
            let mut c = Core::new(p);
            let mut recs: Vec<Rec> = Vec::new();
            for line in tape.lines() {
                let a: Vec<serde_json::Value> = serde_json::from_str(line).unwrap();
                let u = |i: usize| a[i].as_u64().unwrap();
                c.trade(&Tr { slot: u(0), idx: u(1) as u32, mint: pk(a[2].as_str().unwrap()).unwrap(), user: pk(a[3].as_str().unwrap()).unwrap(), agent: u(4) == 1, buy: u(5) == 1, sol: u(6), tok: u(7), vsol: u(8),
                    vtok: u(9), rsol: Some(u(10)), b: None });
                recs.extend(c.take());
            }
            c.finish(); recs.extend(c.take());
            let exp: Vec<Vec<serde_json::Value>> = std::fs::read_to_string(format!("{dir}/{file}")).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
            assert_eq!(recs.len(), exp.len(), "{file}");
            assert!(recs.len() > 1000 && recs.iter().filter(|r| r.x_slot > 0).count() >= 70);
            let by: FxHashMap<(String, u64), &Rec> = recs.iter().map(|r| ((b58(&r.mint), r.ag_slot), r)).collect();
            let ou = |v: &serde_json::Value| v.as_u64().map(|x| x as u32);
            for e in &exp {
                let r = by.get(&(e[0].as_str().unwrap().to_string(), e[1].as_u64().unwrap())).unwrap_or_else(|| panic!("{file}: window {} {} missing", e[0], e[1]));
                assert_eq!((r.ag_idx as u64, r.ag_n as u64, r.ag_b.map(|x| x as u64), r.end, r.arm_slot, r.armed_slots as u64, r.x_slot, r.x_idx as u64, r.x_agent, r.x_b.map(|x| x as u64)),
                    (e[2].as_u64().unwrap(), e[3].as_u64().unwrap(), e[4].as_u64(), e[5].as_str().unwrap(), e[6].as_u64().unwrap(), e[7].as_u64().unwrap(), e[8].as_u64().unwrap(), e[9].as_u64().unwrap(),
                     e[10].as_bool().unwrap(), e[11].as_u64()), "{file} {} {}", e[0], e[1]);
                assert!(match (r.drop_pred, e[12].as_f64()) { (Some(a), Some(b)) => close(a, b), (None, None) => true, _ => false } && close(r.drop_real, e[13].as_f64().unwrap()));
                assert_eq!((r.buy1_idx, r.fmn_idx, r.q8_idx, r.bot_idx), (ou(&e[14]), ou(&e[15]), ou(&e[16]), ou(&e[17])));
                for (j, x) in e[18].as_array().unwrap().iter().enumerate() {
                    let rr = &r.rows[j];
                    assert_eq!((rr.fill, rr.exit, rr.exit_slot), (x[0].as_bool().unwrap(), x[1].as_str().unwrap(), x[2].as_u64().unwrap()), "{file} {} {} row {j}", e[0], e[1]);
                    assert!(close(rr.pnl, x[3].as_f64().unwrap()) && close(rr.pnl_c, x[4].as_f64().unwrap()), "{file} {} {} row {j}: {} {}", e[0], e[1], rr.pnl, x[3]);
                }
                assert_eq!((r.tries[0] as u64, r.tries[1] as u64), (e[19].as_u64().unwrap(), e[20].as_u64().unwrap()));
            }
        }
    }
}
