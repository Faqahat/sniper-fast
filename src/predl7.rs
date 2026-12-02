// =====================================================================================================================
// dip52 PRE-DL7 v1: the frozen holder-dump arm rule (testdata/predl7_rule.json, sha256 8c3fd1f0...; study and
// Python shadow in ~/sniper-studies/sniper-predl7: PREDL7.md, predl7_shadow.py). PURE: no clock, no I/O but the state file.
// This file is the rule; src/bin/snipe_engine/ps52_predl7.rs is its engine wrapper (log / live modes).
//
// The rule (every number is a frozen parameter; nothing here is tuned):
//   LIST   a wallet is listed when, of its last <= N (20) plain buys >= minbuy (2 SOL) in tokens <= 300 slots old whose K (10) slot
//          outcome window had closed before the arming buy, >= minrate (70%) were followed by the wallet being >= 90% out of that
//          buy within K slots; it needs >= minn (2) such buys.
//   ARM    a listed holder (not the creator; its last >= 1.5 SOL buy a plain self-signed single buy) holding >= 2% of supply whose
//          full dump would take >= V (3.0 SOL) out of the curve and drop the price >= D (10%); token age < 200 slots; curve < 60 SOL.
//   BUY    when the holder is at <= r (0.5) x its balance before its first sell, the dump is still worth >= vref_min (2 SOL), and
//          the price after our buy <= floor + f (0.5) x (reference - floor) in price terms (reference = the curve at the start of
//          the dump slot, floor = the curve after the holder's full remaining dump).
//   CLOSE  grace (12) slots after the position stops qualifying, or wmax (20) slots after the arm.
//   EXIT   everything one slot after the fill. CAP one position.  A holder arms at most once per token; another holder of the
//          same token may arm (re-arm).
//
// The code below follows predl7_shadow.py statement by statement (same state, same order, f64 as Python's floats), so a replay of
// the collector tape gives the shadow's records (parity: ~/sniper-studies/sniper-predl7/engine_port).
// =====================================================================================================================
// dip62k (owner 11-30; study ~/sniper-studies/sniper-newarms1130): THE VALUE-LIST VARIANTS of the same arm, off unless the wrapper
// turns them on (`von`) and gives a wallet list (`vlist`, built offline: wallets whose past bag exits were quick and worth buying at
// our seat). A LISTED wallet (never the creator) arms at ITS OWN BUY when it then holds
//   V6 (var 1): >= 6% of supply          V4 (var 2): >= 4% and < 6% of supply
// on a curve of 31..110 SOL, any token age the state follows, no dump-value / drop / plain-buy conditions. The v1 rule goes first: a
// holder v1 arms is v1's; a holder arms once per token. BUY: the same holder test and price cap (f); no "dump still worth" floor.
// CLOSE: wmax slots after the arm. EXIT in the paper: V_EXIT slots after the fill (1 / 2). The paper's one-position cap book is per
// variant. With `von` all false nothing here runs: every event, record and counter is v1's.
use crate::tx::Pk;
use rustc_hash::{FxHashMap, FxHashSet};

/// dip62k: the variants' bag bands (raw tokens: 6% / 4% of supply), curve band (lamports) and paper exits (slots after the fill)
pub const V_BAL6: f64 = 6.0e13;
pub const V_BAL4: f64 = 4.0e13;
pub const V_VS_LO: f64 = 31e9;
pub const V_VS_HI: f64 = 110e9;
pub const V_EXIT: [u64; 2] = [1, 2];
/// dip62k: the arm kinds' record names by variant (0 = v1)
/// dip62m: + the SPLIT / DEVX kinds (3, 4: src/predl7m.rs; live windows on PD7's machinery)
/// dip62n: + the HM1 kind (5: src/hm1.rs)
pub const KINDS: [&str; 6] = ["predl7", "pd7v6", "pd7v4", "split", "devx", "hm1"];
/// dip62k: the variant a listed wallet's own buy arms now (0: none). Pure
#[inline]
pub fn v_arm(von: &[bool; 2], listed: bool, own_buy: bool, bal: f64, vsol: f64) -> u8 {
    if !listed || !own_buy || !(V_VS_LO..V_VS_HI).contains(&vsol) { return 0; }
    if bal >= V_BAL6 { if von[0] { 1 } else { 0 } } else if bal >= V_BAL4 { if von[1] { 2 } else { 0 } } else { 0 }
}

/// pump's constant product (virtual SOL lamports x virtual raw tokens), as the study's
pub const K: f64 = 30e9 * 1073e12;
/// pump's fee on a buy / a sell (the study's)
pub const FEE: f64 = 0.0125;
/// a round trip's transaction fees in the paper (lamports; the study's)
pub const TXFEE: f64 = 0.0014e9;
/// paper position rows: our buy stands this many block positions behind the dump (-1 = the next slot)
pub const ROWS: [i32; 7] = [5, 10, 20, 40, 80, 150, -1];
/// follower weights of the paper
pub const FOLS: [f64; 3] = [1.0, 0.8, 0.6];
/// the study's reference size (SOL)
pub const REF_SIZE: f64 = 0.69;
/// a holder is watched from a buy of this many lamports, in a token at most this many slots old
pub const WATCH_SOL: f64 = 1.5e9;
pub const LIST_AGE: i64 = 300;
/// a watched holder is looked at from this balance (raw tokens: 2% of supply)
pub const WATCH_BAL: f64 = 2.0e13;
/// tokens are followed to this age (slots); their state goes after this one
pub const TRACK_AGE: i64 = 400;
pub const DROP_AGE: i64 = 420;
/// a dump's paper waits this many slots for the trades after it
pub const FINAL_SLOTS: u64 = 4;
/// a wallet's history kept in memory / in the state file (the rule reads the last N = 20 closed ones)
pub const HIST_KEEP: usize = 128;
pub const HIST_SAVE: usize = 40;

/// the frozen parameters (predl7_rule.json "params"; the unit test `rule_file_is_v1` pins them to the file)
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    pub d: f64, pub k: u64, pub n: usize, pub v: f64, pub age_lo: i64, pub age_hi: i64, pub cap: u32, pub exit: u64, pub f: f64, pub grace: u64,
    pub minbuy: f64, pub minn: usize, pub minrate: f64, pub r: f64, pub vref_min: f64, pub vs_hi: f64, pub wmax: u64,
}

impl Params {
    /// PRE-DL7 v1
    pub const V1: Params = Params { d: 0.1, k: 10, n: 20, v: 3.0, age_lo: 0, age_hi: 200, cap: 1, exit: 1, f: 0.5, grace: 12, minbuy: 2.0, minn: 2, minrate: 0.7, r: 0.5,
        vref_min: 2.0, vs_hi: 60.0, wmax: 20 };
    /// dip62k: a variant's try (v1's price cap and holder test; no "dump still worth" floor)
    pub const VAR: Params = Params { vref_min: 0.0, ..Params::V1 };
    /// the parameters a window of variant `var` signs with (0 = v1)
    pub fn of_var(var: u8) -> &'static Params { if var == 0 { &Params::V1 } else { &Params::VAR } }
    /// the rule file's parameters; the shape this code implements is refused otherwise (as the shadow's assert)
    pub fn from_rule(j: &serde_json::Value) -> Result<Params, String> {
        let p = j.get("params").ok_or("no \"params\"")?;
        let f = |k: &str| p.get(k).and_then(|x| x.as_f64()).ok_or_else(|| format!("params.{k} missing"));
        if p["list"] != "own" || p["metric"] != "o" || p["rearm"] != true || f("fol_exit_k")? != 0.0 || f("exit")? != 1.0 || p["skip_age_2_9"] != false
            || p["block_off"] != "" || f("max_pieces")? < 99.0 {
            return Err("not the frozen v1 shape (list own, metric o, exit 1, rearm, no follower exit / block / piece rules)".into());
        }
        Ok(Params { d: f("D")?, k: f("K")? as u64, n: f("N")? as usize, v: f("V")?, age_lo: f("age_lo")? as i64, age_hi: f("age_hi")? as i64, cap: f("cap")? as u32,
            exit: f("exit")? as u64, f: f("f")?, grace: f("grace")? as u64, minbuy: f("minbuy")?, minn: f("minn")? as usize, minrate: f("minrate")?, r: f("r")?,
            vref_min: f("vref_min")?, vs_hi: f("vs_hi")?, wmax: f("wmax")? as u64 })
    }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"rule": "PRE-DL7 v1", "D": self.d, "K": self.k, "N": self.n, "V": self.v, "age_lo": self.age_lo, "age_hi": self.age_hi, "cap": self.cap, "exit": self.exit,
            "f": self.f, "grace": self.grace, "minbuy": self.minbuy, "minn": self.minn, "minrate": self.minrate, "r": self.r, "vref_min": self.vref_min, "vs_hi": self.vs_hi, "wmax": self.wmax})
    }
}

pub fn b58(k: &Pk) -> String { bs58::encode(k).into_string() }
fn pk_of(s: &str) -> Option<Pk> { bs58::decode(s).into_vec().ok().and_then(|v| <[u8; 32]>::try_from(v).ok()) }

// ---- the curve maths ------------------------------------------------------------------------------------------------

/// the curve (virtual SOL) after `bal` raw tokens are sold into a curve at `vsol`
#[inline]
pub fn floor_of(vsol: f64, bal: f64) -> f64 { K / (K / vsol + bal.max(0.0)) }
/// a full dump of `bal` at `vsol`: (the SOL it takes out, the price drop it causes)
#[inline]
pub fn dump_of(vsol: f64, bal: f64) -> (f64, f64) { let fl = floor_of(vsol, bal); (vsol - fl, 1.0 - (fl / vsol) * (fl / vsol)) }
/// the limit in curve terms squared (price is proportional to vsol^2): floor^2 + f x (ref^2 - floor^2)
#[inline]
pub fn limit_sq(reference: f64, floor: f64, f: f64) -> f64 { floor * floor + f * (reference * reference - floor * floor) }
/// the BUY rule's price test: our buy of `net` lamports (after pump's fee) at a curve of `vs0` ends at or under the limit
#[inline]
pub fn fills(vs0: f64, net: f64, reference: f64, floor: f64, f: f64) -> bool { (vs0 + net) * (vs0 + net) <= limit_sq(reference, floor, f) }
/// what a buy of `size_sol` puts into the curve (lamports)
#[inline]
pub fn net_of(size_sol: f64) -> f64 { size_sol * 1e9 / (1.0 + FEE) }

/// A LIVE try's limit for a window whose reference curve is `ref_vsol` (the curve at the start of the slot) and whose holder held
/// `bal` then, on the token's own product `k` (vsol x vtok now): the pump buy's min-tokens-out that passes exactly when the curve
/// at execution is at or under limit - net, i.e. when the price AFTER our buy is at or under the rule's limit.
/// -> (min tokens out, the limit as a pre-buy price, the limit state's virtual SOL); Err: why no try can be built
pub fn try_limit(ref_vsol: f64, k: f64, bal: f64, spend: u64, fr: f64, p: &Params) -> Result<(u64, f64, u64), &'static str> {
    if !(ref_vsol > 0.0 && k > 0.0 && spend > 0 && (0.0..1.0).contains(&fr)) { return Err("predl7_no_state"); }
    let floor = k / (k / ref_vsol + bal.max(0.0));
    // the BUY rule's "the dump is still worth >= vref_min"
    if ref_vsol - floor < p.vref_min * 1e9 { return Err("predl7_dump_small"); }
    let x = spend as f64 / (1.0 + fr);
    let vl = (floor * floor + p.f * (ref_vsol * ref_vsol - floor * floor)).sqrt() - x;
    if !(vl > 0.0) || vl >= 100e9 { return Err("predl7_no_limit"); }
    let tl = k / vl;
    let q = (tl * x / (vl + x)).floor();
    if !(q >= 1.0) { return Err("predl7_no_limit"); }
    Ok((q as u64, vl / tl, vl as u64))
}

// ---- the live try's holder check --------------------------------------------------------------------------------------

/// Lighthouse (L2TExMFK...) AssertTokenAccount / Amount: [9, 0, 2] + u64 LE value + operator; ONE read-only account (the token account).
/// The bytes are the payout bot's (sniper-psnipe/psnipe/spl.py lh_token_amount_ix), confirmed by simulation on mainnet 11-19
/// (engine_port/lh_sim.py): `<=` passes at the balance and above it, fails with custom 6001 (0x1771) when the account holds more,
/// and fails with custom 6009 (0x1779) when the account does not exist / is closed / is not a token account (NOT read as 0). ~700 CU.
pub const LH_TOKEN_AMOUNT: [u8; 3] = [9, 0, 2];
/// Lighthouse's integer operators (spl.py: LH_EQ, LH_NE, LH_GT, LH_LT, LH_GE, LH_LE = 0..5)
pub const LH_LE: u8 = 5;
/// the assertion's custom errors: the amount is above the ceiling / the account is not a readable token account
pub const LH_ERR_ASSERT: u32 = 6001;
pub const LH_ERR_ACCOUNT: u32 = 6009;
/// the instruction data of "token account amount <= value"
pub fn lh_token_amount_le(value: u64) -> [u8; 12] {
    let mut d = [0u8; 12];
    d[..3].copy_from_slice(&LH_TOKEN_AMOUNT);
    d[3..11].copy_from_slice(&value.to_le_bytes());
    d[11] = LH_LE;
    d
}
/// Lighthouse AssertAccountInfo / Lamports: [5, 0, 0] + u64 LE lamports + operator; ONE read-only account. Found and confirmed by
/// simulation on mainnet 11-19 (engine_port/lh_sim2.py): `== N` passes on an account holding exactly N lamports and fails 6001
/// otherwise; `== 0` passes on an account that does not exist (closed / never created) and fails 6001 on a live one. ~830 CU.
pub const LH_ACCOUNT_LAMPORTS: [u8; 3] = [5, 0, 0];
pub const LH_EQ: u8 = 0;
/// the instruction data of "this account holds no lamports" = it is closed
pub fn lh_account_closed() -> [u8; 12] {
    let mut d = [0u8; 12];
    d[..3].copy_from_slice(&LH_ACCOUNT_LAMPORTS);
    d[11] = LH_EQ;
    d
}
/// THE BUY RULE's holder test as a ceiling on its token account (raw tokens): the rule buys at balance <= r x bp + 1, `bp` = its
/// balance before its first sell since the arm (while it has not sold: its balance now, which is what bp becomes at its next sell)
pub fn holder_ceiling(bp: f64, p: &Params) -> u64 { (p.r * bp.max(0.0) + 1.0).floor() as u64 }

// ---- the wallet list ------------------------------------------------------------------------------------------------

/// one plain buy >= minbuy of a wallet in a token <= 300 slots old: its slot, lamports, and how many slots later the wallet was
/// >= 90% out of it (None: not yet / never while the token was followed)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rec { pub slot: u64, pub sol: f64, pub out: Option<u32>, pub id: u64,
    /// the token (its mint's first 8 bytes, big-endian; 0: not known): only to tell two buys of one slot apart when files are merged
    pub mt: u64 }

/// a change of the list, for a saver that keeps its own copy (the engine's saver thread)
#[derive(Clone, Copy, Debug)]
pub enum Jr { Add(Pk, Rec), Out(Pk, u64, u32) }

#[derive(Default)]
pub struct Hist { pub w: FxHashMap<Pk, Vec<Rec>>, next: u64,
    /// Some: every change is also queued here (the engine drains it to its saver thread); None: nothing is queued
    pub jr: Option<Vec<Jr>> }

impl Hist {
    pub fn add(&mut self, user: Pk, slot: u64, sol: f64, out: Option<u32>, mt: u64) -> u64 {
        self.next += 1;
        let v = self.w.entry(user).or_default();
        let r = Rec { slot, sol, out, id: self.next, mt };
        v.push(r);
        if v.len() > HIST_KEEP { let cut = v.len() - HIST_KEEP; v.drain(..cut); }
        if let Some(j) = self.jr.as_mut() { j.push(Jr::Add(user, r)); }
        self.next
    }
    fn resolve(&mut self, user: &Pk, id: u64, out: u32) {
        if let Some(r) = self.w.get_mut(user).and_then(|v| v.iter_mut().rev().find(|r| r.id == id)) { r.out = Some(out); }
        if let Some(j) = self.jr.as_mut() { j.push(Jr::Out(*user, id, out)); }
    }
    /// a saver's copy takes a queued change
    pub fn apply(&mut self, j: Jr) {
        match j {
            Jr::Add(u, r) => { let v = self.w.entry(u).or_default(); v.push(r); if v.len() > HIST_KEEP { let cut = v.len() - HIST_KEEP; v.drain(..cut); } }
            Jr::Out(u, id, out) => { if let Some(r) = self.w.get_mut(&u).and_then(|v| v.iter_mut().rev().find(|r| r.id == id)) { r.out = Some(out); } }
        }
    }
    /// a copy for a saver (records and ids; no queue)
    pub fn copy(&self) -> Hist { Hist { w: self.w.clone(), next: self.next, jr: None } }
    /// the newest buy's slot (0: empty)
    pub fn last_slot(&self) -> u64 { self.w.values().filter_map(|v| v.last()).map(|r| r.slot).max().unwrap_or(0) }
    /// the LIST test for an arming buy at slot `s`: (listed, buys looked at, their exit rate)
    pub fn listed(&self, user: &Pk, s: u64, p: &Params) -> (bool, usize, Option<f64>) {
        let Some(v) = self.w.get(user) else { return (false, 0, None) };
        let cut = s as i64 - p.k as i64;
        let mut h: Vec<&Rec> = v.iter().filter(|x| (x.slot as i64) < cut).collect();
        if h.len() > p.n { h.drain(..h.len() - p.n); }
        if h.len() < p.minn { return (false, h.len(), None); }
        let rate = h.iter().filter(|x| x.out.is_some_and(|o| o as u64 <= p.k)).count() as f64 / h.len() as f64;
        (rate >= p.minrate, h.len(), Some((rate * 1000.0).round() / 1000.0))
    }
    pub fn wallets(&self) -> usize { self.w.len() }
    pub fn recs(&self) -> usize { self.w.values().map(|v| v.len()).sum() }
    /// wallets the rule would list for a buy now (every closed record counted): the status line's number
    pub fn listed_now(&self, p: &Params) -> usize { self.w.keys().filter(|k| self.listed(k, u64::MAX / 4, p).0).count() }

    /// the state / preload file: {"predl7_hist": 1, "slot": last slot, "wallets": {wallet: [[slot, lamports, out | null, mint tag hex], ...]}}
    pub fn to_json(&self, slot: u64) -> serde_json::Value {
        let mut m = serde_json::Map::new();
        for (k, v) in &self.w {
            let from = v.len().saturating_sub(HIST_SAVE);
            m.insert(b58(k), v[from..].iter().map(|r| serde_json::json!([r.slot, r.sol as u64, r.out, format!("{:016x}", r.mt)])).collect::<Vec<_>>().into());
        }
        serde_json::json!({"predl7_hist": 1, "rule": "PRE-DL7 v1", "slot": slot, "wallets": m})
    }
    /// merge a state / preload file's records in (a record of the same wallet, slot, token and lamports is kept once; each wallet stays
    /// slot-sorted, the file's order within a slot).
    /// -> (wallets in the file, records added, the file's last slot)
    pub fn merge_json(&mut self, j: &serde_json::Value) -> Result<(usize, usize, u64), String> {
        if j["predl7_hist"] != 1 { return Err("not a predl7 history file (\"predl7_hist\": 1)".into()); }
        let ws = j["wallets"].as_object().ok_or("no \"wallets\" object")?;
        let mut added = 0usize;
        for (k, v) in ws {
            let Some(pk) = pk_of(k) else { continue };
            let Some(a) = v.as_array() else { continue };
            let have = self.w.entry(pk).or_default();
            let mut ch = false;
            for r in a {
                let (Some(slot), Some(sol)) = (r[0].as_u64(), r[1].as_f64()) else { continue };
                let mt = r[3].as_str().and_then(|h| u64::from_str_radix(h, 16).ok()).unwrap_or(0);
                if have.iter().any(|x| x.slot == slot && x.mt == mt && x.sol as u64 == sol as u64) { continue; }
                let out = r[2].as_u64().filter(|o| *o < 9999).map(|o| o as u32);
                self.next += 1;
                have.push(Rec { slot, sol, out, id: self.next, mt });
                added += 1; ch = true;
            }
            if ch { have.sort_by_key(|x| x.slot); if have.len() > HIST_KEEP { let cut = have.len() - HIST_KEEP; have.drain(..cut); } }
            if have.is_empty() { self.w.remove(&pk); }
        }
        Ok((ws.len(), added, j["slot"].as_u64().unwrap_or(0)))
    }
    pub fn load(&mut self, path: &str) -> Result<(usize, usize, u64), String> {
        let b = std::fs::read(path).map_err(|e| format!("read {path}: {e}"))?;
        let j: serde_json::Value = serde_json::from_slice(&b).map_err(|e| format!("parse {path}: {e}"))?;
        self.merge_json(&j)
    }
    /// written to PATH.tmp, then renamed
    pub fn save(j: &serde_json::Value, path: &str) -> Result<(), String> {
        let tmp = format!("{path}.tmp");
        std::fs::write(&tmp, serde_json::to_vec(j).map_err(|e| e.to_string())?).map_err(|e| format!("write {tmp}: {e}"))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("rename {tmp}: {e}"))
    }
}

// ---- the state machine ----------------------------------------------------------------------------------------------

/// a tx signature for the records: raw (the engine; encoded only when a record needs it) or its base58 text (a replay; a prefix is enough)
#[derive(Clone, Copy, Debug)]
pub enum Sig<'a> { Raw(&'a [u8; 64]), Text(&'a str) }
impl Sig<'_> { pub fn text(&self) -> String { match self { Sig::Raw(b) => bs58::encode(&b[..]).into_string(), Sig::Text(s) => s.to_string() } } }

/// one landed pump trade as the rule needs it. `plain`: the trade's wallet signed (paid) the tx, it is the tx's only trade and the
/// tx creates no token
#[derive(Clone, Copy, Debug)]
pub struct Tr<'a> { pub s: u64, pub i: u32, pub bt: u64, pub mint: Pk, pub user: Pk, pub buy: bool, pub sol: f64, pub tok: f64, pub vsol: f64, pub plain: bool, pub sig: Sig<'a> }

/// what an ARM knew (the arm record)
#[derive(Clone, Debug, PartialEq)]
pub struct ArmInfo {
    pub arm_s: u64, pub arm_i: u32, pub arm_bt: u64, pub age: i64,
    /// the holder's balance (raw tokens), the curve (lamports) and the floor after its full dump (lamports) at the arm
    pub bal: f64, pub vsol: f64, pub floor: f64,
    /// the dump's value (SOL) and price drop
    pub val: f64, pub drop: f64,
    /// the limit as a curve level before any buy (SOL): sqrt((vsol^2 + floor^2) / 2)
    pub lim: f64,
    /// the list test: buys looked at, their exit rate
    pub n: usize, pub rate: Option<f64>,
    /// the arming buy (slot, lamports)
    pub lb: (u64, f64),
    /// the window's last slot at the arm (arm + wmax)
    pub close: u64,
    /// dip62k: the variant that armed (0 = v1, 1 = V6, 2 = V4)
    pub var: u8,
}

#[derive(Clone, Debug)]
struct Holder { u: Pk, st: u8, bss: f64, lb: Option<(u64, f64, bool, i64)>, arm: Option<ArmInfo>, bp: Option<f64>, inel: Option<u64>,
    /// dip62k: watched only as a value-list wallet (no >= 1.5 SOL buy yet): v1 never looks at it
    vo: bool,
    /// log-only: the first time the limit was met while the holder was still above r x its pre-dump balance (slot, idx, by, the holder's share left)
    xcross: Option<(u64, u32, Pk, f64)> }

/// the dump that met the BUY rule's holder test
#[derive(Clone, Debug)]
pub struct Dump { pub sd: u64, pub id: u32, pub bt: u64, pub sol: f64, pub reference: f64, pub floor: f64, pub vs_after: f64, pub age: i64, pub sig: String,
    /// the holder's balance before its first sell and after this one
    pub bp: f64, pub bal: f64 }

struct Pend { key: (Pk, Pk), arm: ArmInfo, d: Dump, xcross: Option<(u64, u32, Pk, f64)>, tr: Vec<Tp> }
/// a tape row of a paper: (slot, idx, wallet, buy, lamports, tokens, the curve after it)
pub type Tp = (u64, u32, Pk, bool, f64, f64, f64);
/// log-only: the paper of a buy at the moment the price limit was met while the holder was still above r x its pre-dump balance
/// (what a live try WITHOUT the holder check does there): the crossing trade's place, the slot's reference and floor, the tape after it
struct XPend { key: (Pk, Pk), sd: u64, id: u32, reference: f64, floor: f64, vs_after: f64, tr: Vec<Tp> }

struct MintSt { vs: f64, bal: FxHashMap<Pk, f64>, h: Vec<Holder>, hidx: FxHashMap<Pk, usize>, slot: u64, vss: f64, open: FxHashMap<Pk, Vec<(u64, f64)>>, npend: u32 }

/// what the state machine tells its user (the engine wrapper / the replay), in order
#[derive(Clone, Debug)]
pub enum Ev {
    /// a holder armed: tries would start now
    Arm { mint: Pk, holder: Pk, a: ArmInfo },
    /// the armed position stopped qualifying: the window's last slot is now `close`
    Window { mint: Pk, holder: Pk, close: u64 },
    /// the holder's first sell since the arm: its balance before it (the BUY rule's holder test is r x this)
    FirstSell { mint: Pk, holder: Pk, bp: f64 },
    /// the holder is at <= r x its pre-dump balance (tries stop: the paper decides the rest). `ok` false: too small / too old (no paper)
    Dumped { mint: Pk, holder: Pk, slot: u64, idx: u32, ok: bool },
    /// the window's final record (shadow format: result no_dump | dump_too_small | dump, its paper fills)
    Result(Box<Res>),
}

/// one paper fill cell (a position row x a size)
#[derive(Clone, Debug, PartialEq)]
pub struct Cell { pub row: i32, pub size: f64, pub fill: bool, pub why: &'static str, pub place: u32, pub fs: u64, pub vs0: f64, pub net: f64, pub pnl: [f64; 3], pub followers: u32, pub followers_sol: f64 }

#[derive(Clone, Debug)]
pub struct Res { pub mint: Pk, pub holder: Pk, pub arm: ArmInfo, pub last: u64, pub result: &'static str, pub dump: Option<Dump>, pub cells: Vec<Cell>,
    pub xcross: Option<(u64, u32, Pk, f64)>,
    /// the paper of a buy at `xcross` (no cap; empty without one)
    pub xcells: Vec<Cell> }

impl Res {
    pub fn armed_slots(&self) -> u64 { self.last.saturating_sub(self.arm.arm_s) + 1 }
    /// the engine's result record: the shadow's fields plus, per paper cell, the fill slot, the curve before / after our buy, the exit
    /// slot, and on the dump the rule's reference, floor and limit and whether the dump itself crossed the limit for `size`
    pub fn engine_json(&self, size: f64, f: f64) -> serde_json::Value {
        let mut j = self.shadow_json();
        let sol = |x: f64| (x / 1e9 * 1e6).round() / 1e6;
        if let (Some(d), Some(o)) = (&self.dump, j["dump"].as_object_mut()) {
            let l = limit_sq(d.reference, d.floor, f).sqrt();
            o.insert("ref".into(), sol(d.reference).into()); o.insert("floor".into(), sol(d.floor).into()); o.insert("limit".into(), sol(l).into());
            o.insert("curve_after".into(), sol(d.vs_after).into());
            o.insert("holder_before".into(), d.bp.into()); o.insert("holder_after".into(), d.bal.into());
            o.insert("holder_left".into(), (if d.bp > 0.0 { (d.bal / d.bp * 1e4).round() / 1e4 } else { 0.0 }).into());
            o.insert("crossed".into(), fills(d.vs_after, net_of(size), d.reference, d.floor, f).into());
            o.insert("age".into(), d.age.into()); o.insert("bt".into(), d.bt.into());
        }
        for c in self.cells.iter().filter(|c| c.fill) {
            let k = format!("{}|{}", c.row, if c.size.fract() == 0.0 { format!("{:.1}", c.size) } else { format!("{}", c.size) });
            if let Some(o) = j["fills"][&k].as_object_mut() {
                let ex = if self.arm.var == 0 { 1 } else { V_EXIT[self.arm.var as usize - 1] };
                o.insert("slot".into(), c.fs.into()); o.insert("exit_slot".into(), (c.fs + ex).into());
                o.insert("curve_pre".into(), sol(c.vs0).into()); o.insert("curve_post".into(), sol(c.vs0 + c.net).into());
                // our average buy price and the price after our buy, in SOL per whole token (6 decimals)
                let tk = K / c.vs0 - K / (c.vs0 + c.net);
                o.insert("price".into(), (c.size * 1e9 / tk / 1e3).into()); o.insert("price_post".into(), ((c.vs0 + c.net) * (c.vs0 + c.net) / K / 1e3).into());
            }
        }
        if let Some((s, i, by, left)) = self.xcross {
            let mut paper = serde_json::Map::new();
            for c in &self.xcells {
                let k = format!("{}|{}", c.row, if c.size.fract() == 0.0 { format!("{:.1}", c.size) } else { format!("{}", c.size) });
                paper.insert(k, if c.fill { serde_json::json!({"fill": true, "place": c.place, "pnl": c.pnl, "followers": c.followers, "slot": c.fs}) } else { serde_json::json!({"fill": false, "why": c.why}) });
            }
            // "above_half": the price limit was met while the holder still held more than r x its pre-dump balance: the rule does not buy
            // there, a try without the holder check does; "paper" = that buy's result (the rows count from the crossing trade)
            j["xcross"] = serde_json::json!({"above_half": true, "slot": s, "idx": i, "by": b58(&by), "holder_left": (left * 1e4).round() / 1e4, "paper": paper});
        }
        // dip62k: only a variant's record says which (a v1 record is unchanged)
        if self.arm.var != 0 { j["variant"] = KINDS[self.arm.var as usize].into(); }
        j
    }

    /// the Python shadow's record (records.jsonl), field for field (without its rival-overlap fields)
    pub fn shadow_json(&self) -> serde_json::Value {
        let a = &self.arm;
        let r4 = |x: f64, n: i32| { let m = 10f64.powi(n); (x * m).round() / m };
        let mut fills = serde_json::Map::new();
        for c in &self.cells {
            let k = format!("{}|{}", c.row, if c.size.fract() == 0.0 { format!("{:.1}", c.size) } else { format!("{}", c.size) });
            fills.insert(k, if c.fill { serde_json::json!({"fill": true, "place": c.place, "pnl": c.pnl, "followers": c.followers, "followers_sol": r4(c.followers_sol, 3)}) }
                else { serde_json::json!({"fill": false, "why": c.why}) });
        }
        serde_json::json!({"mint": b58(&self.mint), "watched": b58(&self.holder), "arm_slot": a.arm_s, "arm_bt": a.arm_bt, "age": a.age, "exp_drop": r4(a.drop, 4), "dump_value": r4(a.val, 3),
            "curve": r4(a.vsol / 1e9, 2), "limit_curve": r4(a.lim, 3), "list": {"n": a.n, "rate": a.rate, "K": Params::V1.k}, "buy": {"slot": a.lb.0, "sol": r4(a.lb.1 / 1e9, 3)},
            "armed_slots": self.armed_slots(), "last_slot": self.last,
            "dump": self.dump.as_ref().map(|d| serde_json::json!({"slot": d.sd, "idx": d.id, "sol": r4(d.sol, 3), "sig": d.sig.chars().take(16).collect::<String>()})),
            "result": self.result, "fills": fills})
    }
}

/// the PRE-DL7 state: the wallet list, the followed tokens, the dumps waiting for their paper
pub struct Core {
    pub p: Params,
    pub hist: Hist,
    m: FxHashMap<Pk, MintSt>,
    launch: FxHashMap<Pk, (u64, Pk)>,
    pending: Vec<Pend>,
    xp: Vec<XPend>,
    xdone: FxHashMap<(Pk, Pk), Vec<Cell>>,
    pub cur_slot: u64,
    /// the paper's sizes (SOL); the cap's open paper position per (row, size)
    pub sizes: Vec<f64>,
    last_exit: FxHashMap<(i32, usize), u64>,
    /// dip62k: the value list, which variants arm (V6, V4), their arms so far, their paper cap books
    pub vlist: FxHashSet<Pk>,
    pub von: [bool; 2],
    pub n_varms: [u64; 2],
    v_last_exit: [FxHashMap<(i32, usize), u64>; 2],
    /// events since the last take()
    pub ev: Vec<Ev>,
    /// counters: trades taken, trades of tokens never seen created, arms, holders refused at their first qualifying trade
    pub n_trades: u64, pub n_unknown: u64, pub n_arms: u64, pub n_refused: u64,
}

impl Core {
    pub fn new(p: Params, sizes: Vec<f64>) -> Core {
        Core { p, hist: Hist::default(), m: FxHashMap::default(), launch: FxHashMap::default(), pending: Vec::new(), xp: Vec::new(), xdone: FxHashMap::default(), cur_slot: 0, sizes, last_exit: FxHashMap::default(), ev: Vec::new(),
            n_trades: 0, n_unknown: 0, n_arms: 0, n_refused: 0, vlist: FxHashSet::default(), von: [false; 2], n_varms: [0; 2], v_last_exit: [FxHashMap::default(), FxHashMap::default()] }
    }
    pub fn take(&mut self) -> Vec<Ev> { std::mem::take(&mut self.ev) }
    pub fn mints(&self) -> usize { self.m.len() }
    pub fn armed_now(&self) -> usize { self.m.values().map(|m| m.h.iter().filter(|h| h.st == 1).count()).sum() }
    pub fn pending(&self) -> usize { self.pending.len() }

    /// a token's create (the first one of a mint counts)
    pub fn create(&mut self, mint: Pk, slot: u64, creator: Pk) { self.launch.entry(mint).or_insert((slot, creator)); }
    pub fn launch_of(&self, mint: &Pk) -> Option<(u64, Pk)> { self.launch.get(mint).copied() }
    /// dip62m: `holder` has an ARMED window of the rule (v1 or a value-list variant) on `mint` now
    pub fn holder_armed(&self, mint: &Pk, holder: &Pk) -> bool { self.m.get(mint).is_some_and(|m| m.hidx.get(holder).is_some_and(|&i| m.h[i].st == 1)) }

    /// a trade the rule must not learn from (our own buys and sells): the token's curve and slot bookkeeping only
    pub fn curve_only(&mut self, mint: &Pk, s: u64, vsol: f64) {
        let Some(m) = self.m.get_mut(mint) else { return };
        if s != m.slot {
            m.slot = s; m.vss = m.vs;
            for h in m.h.iter_mut() { h.bss = m.bal.get(&h.u).copied().unwrap_or(0.0); }
        }
        m.vs = vsol;
    }

    /// the token's latest curve (lamports) and a wallet's balance on it (raw tokens), as the rule tracks them
    pub fn latest(&self, mint: &Pk, user: &Pk) -> Option<(f64, f64)> { self.m.get(mint).map(|m| (m.vs, m.bal.get(user).copied().unwrap_or(0.0))) }

    fn close_at(p: &Params, h: &Holder) -> u64 {
        let a = h.arm.as_ref().map_or(0, |a| a.arm_s);
        h.inel.map_or(u64::MAX, |s| s + p.grace).min(a + p.wmax)
    }

    /// the feed's slot clock (the shadow sweeps when its clock reaches a new slot that is a multiple of 8)
    pub fn clock(&mut self, s: u64) {
        if s > self.cur_slot {
            self.cur_slot = s;
            if s % 8 == 0 { self.sweep(); }
        }
    }

    /// ONE TRADE (predl7_shadow.py trade())
    pub fn trade(&mut self, t: &Tr) {
        let Some(&(ls, creator)) = self.launch.get(&t.mint) else { self.n_unknown += 1; return };
        let age = t.s as i64 - ls as i64;
        if age > TRACK_AGE { return; }
        self.n_trades += 1;
        let p = self.p.clone();
        let (s, user) = (t.s, t.user);
        let m = self.m.entry(t.mint).or_insert_with(|| MintSt { vs: 30e9, bal: FxHashMap::default(), h: Vec::new(), hidx: FxHashMap::default(), slot: s, vss: 30e9, open: FxHashMap::default(), npend: 0 });
        if s != m.slot {
            m.slot = s; m.vss = m.vs;
            for h in m.h.iter_mut() { h.bss = m.bal.get(&h.u).copied().unwrap_or(0.0); }
        }
        let b0 = m.bal.get(&user).copied().unwrap_or(0.0);
        let b1 = b0 + if t.buy { t.tok } else { -t.tok };
        m.bal.insert(user, b1);
        // dip62k: a value-list wallet's buy (any size, any followed age) is watched too; v1 never looks at such a holder until it
        // makes a buy v1 itself watches
        let vany = self.von[0] || self.von[1];
        let vlisted = vany && user != creator && self.vlist.contains(&user);
        if t.buy {
            let v1w = user != creator && t.sol >= WATCH_SOL && age <= LIST_AGE;
            if v1w || vlisted {
                let ix = match m.hidx.get(&user) { Some(&i) => i, None => { m.h.push(Holder { u: user, st: 0, bss: b0, lb: None, arm: None, bp: None, inel: None, vo: !v1w, xcross: None }); m.hidx.insert(user, m.h.len() - 1); m.h.len() - 1 } };
                if v1w {
                    m.h[ix].vo = false;
                    if m.h[ix].st == 0 { m.h[ix].lb = Some((s, t.sol, t.plain, age)); }
                    if t.plain && t.sol >= p.minbuy * 1e9 {
                        let id = self.hist.add(user, s, t.sol, None, u64::from_be_bytes(t.mint[..8].try_into().expect("8 bytes")));
                        m.open.entry(user).or_default().push((id, b1));
                    }
                }
            }
        } else if let Some(v) = m.open.get_mut(&user) {
            if !v.is_empty() {
                let hist = &mut self.hist;
                v.retain(|&(id, ba)| {
                    if b1 <= 0.1 * ba { let slot = hist.w.get(&user).and_then(|x| x.iter().rev().find(|r| r.id == id)).map(|r| r.slot); if let Some(sl) = slot { hist.resolve(&user, id, s.saturating_sub(sl) as u32); } false } else { true }
                });
            }
        }
        m.vs = t.vsol;
        if m.npend > 0 { for pd in self.pending.iter_mut().filter(|x| x.key.0 == t.mint) { pd.tr.push((s, t.i, user, t.buy, t.sol, t.tok, t.vsol)); } }
        if !self.xp.is_empty() { for x in self.xp.iter_mut().filter(|x| x.key.0 == t.mint) { x.tr.push((s, t.i, user, t.buy, t.sol, t.tok, t.vsol)); } }
        let net0 = net_of(self.sizes.first().copied().unwrap_or(REF_SIZE));
        let (vss, vsol) = (m.vss, t.vsol);
        let mut closes: Vec<(usize, u64, Option<Dump>, &'static str)> = Vec::new();
        for ix in 0..m.h.len() {
            let st = m.h[ix].st;
            // dip62k: a holder v1 refused (3) can still arm as a variant at its own buy; with the variants off: v1's own filter
            if st != 0 && st != 1 && !(st == 3 && vlisted) { continue; }
            let hu = m.h[ix].u;
            let bal = m.bal.get(&hu).copied().unwrap_or(0.0);
            // dip62k: the variant this trade arms (0: none): the listed holder's own buy into a bag band; v1 decides first below
            let var = if st != 1 && vlisted && user == hu { v_arm(&self.von, true, t.buy, bal, vsol) } else { 0 };
            if st == 0 && bal < WATCH_BAL && var == 0 { continue; }
            let fl = floor_of(vsol, bal);
            let (val, drop) = (vsol - fl, 1.0 - (fl / vsol) * (fl / vsol));
            let el = val >= p.v * 1e9 && drop >= p.d && age < 200;
            if st == 0 || st == 3 {
                // v1 (never a holder watched only as a value-list wallet, never one it already refused)
                if st == 0 && !m.h[ix].vo && bal >= WATCH_BAL && el {
                    let lb = m.h[ix].lb;
                    let (ok, n, rate) = match lb { Some(l) => self.hist.listed(&hu, l.0, &p), None => (false, 0, None) };
                    let pass = lb.is_some_and(|l| l.2) && ok && vsol < p.vs_hi * 1e9 && p.age_lo <= age && age < p.age_hi;
                    if pass {
                        let l = lb.expect("checked");
                        let a = ArmInfo { arm_s: s, arm_i: t.i, arm_bt: t.bt, age, bal, vsol, floor: fl, val: val / 1e9, drop, lim: ((vsol * vsol + fl * fl) / 2.0).sqrt() / 1e9, n, rate, lb: (l.0, l.1),
                            close: s + p.wmax, var: 0 };
                        let h = &mut m.h[ix];
                        h.st = 1; h.arm = Some(a.clone()); h.bp = None; h.inel = None; h.xcross = None;
                        self.n_arms += 1;
                        self.ev.push(Ev::Arm { mint: t.mint, holder: hu, a });
                        continue;
                    }
                    m.h[ix].st = 3; self.n_refused += 1;
                }
                // dip62k: the value-list variant (the holder's own buy took it into a band)
                if var != 0 {
                    let a = ArmInfo { arm_s: s, arm_i: t.i, arm_bt: t.bt, age, bal, vsol, floor: fl, val: val / 1e9, drop, lim: ((vsol * vsol + fl * fl) / 2.0).sqrt() / 1e9, n: 0, rate: None, lb: (s, t.sol),
                        close: s + p.wmax, var };
                    let h = &mut m.h[ix];
                    h.st = 1; h.arm = Some(a.clone()); h.bp = None; h.inel = None; h.xcross = None;
                    self.n_varms[var as usize - 1] += 1;
                    self.ev.push(Ev::Arm { mint: t.mint, holder: hu, a });
                }
                continue;
            }
            // armed
            let mine = user == hu;
            let h = &mut m.h[ix];
            let hvar = h.arm.as_ref().map_or(0, |a| a.var);
            if mine && !t.buy && h.bp.is_none() { h.bp = Some(b0); self.ev.push(Ev::FirstSell { mint: t.mint, holder: hu, bp: b0 }); }
            // dip62k: a variant's window has no "stops qualifying" (its last slot is arm + wmax)
            if hvar == 0 && h.inel.is_none() && !el { h.inel = Some(s); self.ev.push(Ev::Window { mint: t.mint, holder: hu, close: Core::close_at(&p, h) }); }
            let close = Core::close_at(&p, h);
            if s > close { closes.push((ix, close, None, "no_dump")); continue; }
            let bp = h.bp.filter(|b| *b != 0.0);
            let dumped = mine && !t.buy && bp.is_some_and(|b| bal <= p.r * b + 1.0);
            if dumped {
                let bp = bp.expect("checked");
                let bref = if h.bss > p.r * bp { h.bss } else { b0 };
                let floor = floor_of(vss, bref);
                let d = Dump { sd: s, id: t.i, bt: t.bt, sol: t.sol / 1e9, reference: vss, floor, vs_after: vsol, age, sig: t.sig.text(), bp, bal };
                // dip62k: a variant's dump has no age / value floor
                let ok = hvar != 0 || (age < 200 && vss - floor >= p.vref_min * 1e9);
                self.ev.push(Ev::Dumped { mint: t.mint, holder: hu, slot: s, idx: t.i, ok });
                if ok {
                    h.st = 2;
                    m.npend += 1;
                    self.pending.push(Pend { key: (t.mint, hu), arm: h.arm.clone().expect("armed"), d, xcross: h.xcross, tr: Vec::new() });
                } else { closes.push((ix, s, Some(d), "dump_too_small")); }
            } else if h.xcross.is_none() {
                // log-only (not the shadow's): the price limit met while the holder is still above r x its pre-dump balance, on the slot's
                // own reference (the state a live try signed at the slot's start carries): a live try fills here, the rule does not buy
                let fss = floor_of(vss, h.bss);
                if vss - fss >= p.vref_min * 1e9 && fills(vsol, net0, vss, fss, p.f) {
                    let left = match h.bp { Some(b) if b > 0.0 => bal / b, _ => 1.0 };
                    h.xcross = Some((s, t.i, user, left));
                    self.xp.push(XPend { key: (t.mint, hu), sd: s, id: t.i, reference: vss, floor: fss, vs_after: vsol, tr: Vec::new() });
                }
            }
        }
        for (ix, last, d, why) in closes {
            let h = &mut m.h[ix];
            h.st = 2;
            let xcells = Core::x_take(&mut self.xp, &mut self.xdone, &self.sizes, &p, &(t.mint, h.u));
            let r = Res { mint: t.mint, holder: h.u, arm: h.arm.clone().expect("armed"), last, result: why, dump: d, cells: Vec::new(), xcross: h.xcross, xcells };
            self.ev.push(Ev::Result(Box::new(r)));
        }
    }

    /// the windows past their last slot, the tokens past their age, the dumps whose paper is due (predl7_shadow.py sweep())
    pub fn sweep(&mut self) {
        let (p, cur) = (self.p.clone(), self.cur_slot);
        let mut gone: Vec<Pk> = Vec::new();
        for (mint, m) in self.m.iter_mut() {
            for h in m.h.iter_mut() {
                if h.st == 1 {
                    let close = Core::close_at(&p, h);
                    if cur > close {
                        h.st = 2;
                        let xcells = Core::x_take(&mut self.xp, &mut self.xdone, &self.sizes, &p, &(*mint, h.u));
                        self.ev.push(Ev::Result(Box::new(Res { mint: *mint, holder: h.u, arm: h.arm.clone().expect("armed"), last: close, result: "no_dump", dump: None, cells: Vec::new(), xcross: h.xcross, xcells })));
                    }
                }
            }
            if let Some(ls) = self.launch.get(mint) {
                if cur as i64 - ls.0 as i64 > DROP_AGE && m.npend == 0 && !m.h.iter().any(|h| h.st == 1) { gone.push(*mint); }
            }
        }
        for g in gone { self.m.remove(&g); }
        // the launches of tokens long past their age (the shadow keeps them; nothing reads them again)
        if self.launch.len() > 20_000 { let m = &self.m; self.launch.retain(|k, v| cur as i64 - v.0 as i64 <= 4 * DROP_AGE || m.contains_key(k)); }
        // the crossing papers due (before the dumps': a window's dump paper takes its crossing paper along)
        let mut i = 0;
        while i < self.xp.len() {
            if cur >= self.xp[i].sd + FINAL_SLOTS { let x = self.xp.remove(i); let c = Core::paper(x.sd, x.id, x.vs_after, x.reference, x.floor, &x.tr, &self.sizes, &p, None, p.exit); self.xdone.insert(x.key, c); } else { i += 1; }
        }
        let mut i = 0;
        while i < self.pending.len() {
            if cur >= self.pending[i].d.sd + FINAL_SLOTS { let pd = self.pending.remove(i); self.finalize(pd); } else { i += 1; }
        }
    }

    /// a dump's paper (predl7_shadow.py finalize()): our buy at each position row behind the dump with every other trade left on the
    /// tape, the exit one slot after the fill slot at block position ~100, the cap
    /// a crossing paper of `key` for its window's record: the finished one, or the one still waiting computed on the tape so far
    fn x_take(xp: &mut Vec<XPend>, xdone: &mut FxHashMap<(Pk, Pk), Vec<Cell>>, sizes: &[f64], p: &Params, key: &(Pk, Pk)) -> Vec<Cell> {
        if let Some(c) = xdone.remove(key) { return c; }
        match xp.iter().position(|x| x.key == *key) {
            Some(i) => { let x = xp.remove(i); Core::paper(x.sd, x.id, x.vs_after, x.reference, x.floor, &x.tr, sizes, p, None, p.exit) }
            None => Vec::new(),
        }
    }

    /// THE PAPER (predl7_shadow.py finalize()): our buy at each position row behind the trade at (sd, id) with every other trade left on
    /// the tape, the exit one slot after the fill slot at block position ~100; `cap`: the one-position cap's book (None: no cap)
    #[allow(clippy::too_many_arguments)]
    fn paper(sd: u64, id: u32, vs_after: f64, reference: f64, floor: f64, tr: &[Tp], sizes: &[f64], p: &Params, cap: Option<&mut FxHashMap<(i32, usize), u64>>, exit: u64) -> Vec<Cell> {
        Core::paper_with(sd, id, vs_after, tr, sizes, cap, p.cap == 1, exit, &|vs0, net| fills(vs0, net, reference, floor, p.f))
    }

    /// dip62m: the same paper with the fill test given (`ok(curve before our buy, what our buy puts in)`): PD7's own is `fills` on its
    /// reference / floor / f; `cap_on`: the book refuses a row whose paper position is still open
    #[allow(clippy::too_many_arguments)]
    pub fn paper_with(sd: u64, id: u32, vs_after: f64, tr: &[Tp], sizes: &[f64], cap: Option<&mut FxHashMap<(i32, usize), u64>>, cap_on: bool, exit: u64, ok: &dyn Fn(f64, f64) -> bool) -> Vec<Cell> {
        Core::paper_rows(&ROWS, sd, id, vs_after, tr, sizes, cap, cap_on, exit, ok)
    }
    /// dip62p: the same paper at the given rows (a row = that many block positions behind the sale; -1 = the next slot)
    #[allow(clippy::too_many_arguments)]
    pub fn paper_rows(rows: &[i32], sd: u64, id: u32, vs_after: f64, tr: &[Tp], sizes: &[f64], mut cap: Option<&mut FxHashMap<(i32, usize), u64>>, cap_on: bool, exit: u64, ok: &dyn Fn(f64, f64) -> bool) -> Vec<Cell> {
        let key = |s: u64, i: u32| s * 4096 + i as u64;
        let keys: Vec<u64> = tr.iter().map(|t| key(t.0, t.1)).collect();
        let mut cells = Vec::new();
        for &row in rows {
            let (fs, lk) = if row < 0 { (sd + 1, (sd + 1) * 4096 - 1) } else { (sd, sd * 4096 + id as u64 + row as u64) };
            let jj = keys.iter().filter(|k| **k <= lk).count();
            let vs0 = if jj > 0 { tr[jj - 1].6 } else { vs_after };
            let place = 1 + tr[..jj].iter().filter(|t| t.3).count() as u32;
            // dip62k: `exit` slots after the fill (v1: its 1)
            let xk = (fs + exit) * 4096 + 100;
            let (mut nf, mut sf) = (0u32, 0.0f64);
            for t in tr[jj..].iter().filter(|t| t.3 && t.0 <= fs + exit) { nf += 1; sf += t.4; }
            for (si, &size) in sizes.iter().enumerate() {
                let net = net_of(size);
                let mut c = Cell { row, size, fill: false, why: "", place, fs, vs0, net, pnl: [0.0; 3], followers: nf, followers_sol: sf / 1e9 };
                if !ok(vs0, net) { c.why = "limit"; cells.push(c); continue; }
                if let Some(le) = cap.as_deref_mut() {
                    if cap_on && le.get(&(row, si)).copied().unwrap_or(0) > fs { c.why = "position_open"; cells.push(c); continue; }
                    le.insert((row, si), fs + exit);
                }
                let tk = K / vs0 - K / (vs0 + net);
                for (fi, fol) in FOLS.iter().enumerate() {
                    let mut vs = vs0 + net;
                    for (t, k) in tr[jj..].iter().zip(&keys[jj..]) {
                        if *k > xk { break; }
                        if t.3 { vs += t.4 * fol; } else { vs = K / (K / vs + t.5); }
                    }
                    let out = vs - K / (K / vs + tk);
                    c.pnl[fi] = (((out * (1.0 - FEE) - size * 1e9 - TXFEE) / 1e9) * 1e5).round() / 1e5;
                }
                c.fill = true;
                cells.push(c);
            }
        }
        cells
    }

    /// a dump's paper is due: its window's record
    fn finalize(&mut self, pd: Pend) {
        if let Some(m) = self.m.get_mut(&pd.key.0) { m.npend = m.npend.saturating_sub(1); }
        let p = self.p.clone();
        // dip62k: a variant's paper: its own exit and its own one-position book
        let var = pd.arm.var;
        let (book, exit) = if var == 0 { (&mut self.last_exit, p.exit) } else { (&mut self.v_last_exit[var as usize - 1], V_EXIT[var as usize - 1]) };
        let cells = Core::paper(pd.d.sd, pd.d.id, pd.d.vs_after, pd.d.reference, pd.d.floor, &pd.tr, &self.sizes, &p, Some(book), exit);
        let xcells = Core::x_take(&mut self.xp, &mut self.xdone, &self.sizes, &p, &pd.key);
        let r = Res { mint: pd.key.0, holder: pd.key.1, arm: pd.arm, last: pd.d.sd, result: "dump", dump: Some(pd.d), cells, xcross: pd.xcross, xcells };
        self.ev.push(Ev::Result(Box::new(r)));
    }

    /// the run's end: every dump's paper with the trades seen so far, every armed window closed where it stands
    pub fn finish(&mut self) {
        self.cur_slot += 100;
        self.sweep();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_file_is_v1() {
        let txt = include_str!("../testdata/predl7_rule.json");
        use sha2::Digest;
        let h: String = sha2::Sha256::digest(txt.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(h, "8c3fd1f08296514d87ee4b534d816889914b5771270ba91ba785d83adc846af6", "the frozen rule file changed");
        let j: serde_json::Value = serde_json::from_str(txt).unwrap();
        assert_eq!(j["name"], "PRE-DL7 v1");
        assert_eq!(Params::from_rule(&j).unwrap(), Params::V1);
    }
}
