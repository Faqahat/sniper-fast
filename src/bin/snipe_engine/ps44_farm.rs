// =====================================================================================================================
// dip44 FARM FLOOR SHADOW (owner 11-11 ~02:30 PKT "Build, shadow first"). LOG ONLY: nothing is ever sent, armed, skipped or changed for the
// dip flows; with --presend-live-farm-log off (the default) nothing of it exists (no thread, no record, no field: dip43d byte for byte).
// Spec: /home/it/sniper-studies/sniper-plan1110/playbook/REPORT.md §C (the paper: farm floor +3.14 SOL/day TEST net at 1.0 SOL) and its
// model floorsim.py / gen_floor.py / floor_an.py (mirrored here number for number); the operator map trap5ak/REPORT.md. docs/dip44_farm.md.
//
//  1. TAGGER at create. A token is FARM when
//     (a) FP: its create tx has CU price 250,000, the create's own buy is exactly 0.98765432 SOL, the creator (fee account) != the create's
//         user (fees go to holders), and in the create slot after the create >= 2 buys by other wallets at CU price 5,000,000 with one of
//         them paying exactly 0.007 SOL to a known tip account (decided as soon as all parts are seen; else at the end of the create slot:
//         a "near" record when the core parts matched); or
//     (b) FUND: the create payer's funding chain (dip38's resolver psfund.rs on its own thread: --presend-live-insider-log on) holds a hub
//         of the hub file (--presend-live-farm-hubs FILE, hot reloaded; built-in: the three 5aK4 hubs). Asked by the event loop at the
//         create (try_send, never a wait) for the creates --presend-live-farm-fund names (core: creator != user AND (CU 250,000 OR the
//         0.98765432 buy); cne: every creator != user create; off). The answer can come late: the token is followed from its create and
//         the tag records when it became available relative to the exit ("in_time").
//  2. VIRTUAL STANDING ORDER from the tag until the exit or ARM_MAX_SLOTS (1,500) slots: limit = curve vSOL <= 33 SOL absolute (the CURVE
//     band). It only triggers on a SELL that takes the curve from > 33 to <= 33 SOL (a buy never does: BujUx's 14.642 buys; the first leg of a
//     two-stage exit that stays above 33 never does).
//  3. EXIT: that sell (slot, block index, seller, fee payer, signers, % of supply, vSOL before / after, hub-paid, the volume before it, BujUx
//     buys seen). HUB ROTATION WATCH: on an FP-tagged token, the fee payer of a multi-signer sell >= 15% of supply that is NOT a hub ->
//     a "hub_cand" record (never added).
//  4. WOULD-FILL + PAPER P&L (floorsim.py): landing models k = 1 / 5 / 20 / 50 / 100 block positions behind the exit (our fill sits after
//     every trade with (slot, index) < (exit slot, exit index + k)), "eos" = the end of the exit slot, "ns" = the end of the next slot, and
//     "paper" = the mean over the playbook's 20 measured landing draws (its floor_x*.parquet 'pre' rows). A model fills when the curve
//     there is <= 33 SOL; our tokens = the constant product at that curve for 0.25 / 0.5 / 1.0 SOL; exits on the real later trades WITH our
//     buy in the curve: +20% net (checked trade by trade, sold at the end of the next slot) else a 60-slot timer, and hold 6 / 20 slots;
//     pump fee 1.25% each way, pre-sent buy tx 0.000111, sell tx 0.0018, a missed fill costs its try (0.000111); arm cost 0.0000957 per
//     armed slot (tag -> exit, cap 1,500). The first buyer after the exit and the first listed harvester (hub file "harvesters") vs ours.
//  5. RECORDS presend_live_farm, "stage": config | hubs | tag | near | fund | arm | exit | hub_cand | fill | close | expire; the status line's
//     "FARM LOG" part; run_end "farm". A token's exit / fill / close records wait until it is tagged (written then with "late": true) and
//     are dropped if it never is.
// HOW: the event loop hands each executed pump tx (its trades, creates, payer, signers, CU price, tip) to a channel; everything else runs
// on the thread "farm-log" (the tests: inline). The engine reads nothing back.
// =====================================================================================================================
use super::*;
use super::psfund::Chain;
use std::sync::atomic::AtomicI64;

/// the built-in hubs (trap5ak operator_map.json: hub1, hub2, hub3)
pub const DEFAULT_HUBS: [&str; 3] = ["5aK4YKjsfpAKtQUawVWCQorARqYjHNT5dNDCuuxiMuwQ", "5DqGiPZRnRNKRgy3zhCY12KC14nNRdiUmwCEr23tDDh3", "9sQ93Ysush6mXCi6DEuVbPCnoBmEoBYGQDQet8SXyYxx"];
/// the create fingerprint (trap5ak REPORT §2)
pub const FP_CREATE_CU: u64 = 250_000;
pub const FP_DEV_SOL: u64 = 987_654_320;
pub const FP_BUNDLE_CU: u64 = 5_000_000;
pub const FP_TIP: u64 = 7_000_000;
pub const FP_BUNDLE_MIN: u32 = 2;
/// the virtual order's absolute limit (curve vSOL, lamports) and its life (slots after the tag)
pub const LIMIT_VSOL: u64 = 33_000_000_000;
pub const ARM_MAX_SLOTS: u64 = 1_500;
/// 15% of the supply (raw): the hub watch's sell size
pub const EXIT_TOK: u64 = 150_000_000_000_000;
/// the BujUx family's exact buy (lamports)
pub const BUJUX_SOL: u64 = 14_642_469_135;
/// floorsim.py's costs (SOL)
pub const FEE: f64 = 0.0125;
pub const SELL_TX: f64 = 0.0018;
pub const PRE_TX: f64 = 0.000111;
pub const ARM_SLOT: f64 = 0.0000957;
/// the paper sizes (SOL), the exit rules
pub const SIZES: [f64; 3] = [0.25, 0.5, 1.0];
/// their record keys
pub const SIZE_KEYS: [&str; 3] = ["0.25", "0.5", "1.0"];
pub const TP: f64 = 0.20;
pub const TP_SLOTS: u64 = 60;
pub const HOLDS: [u64; 2] = [6, 20];
/// the landing models: k block positions behind the exit
pub const KS: [u32; 5] = [1, 5, 20, 50, 100];
/// floorsim.py DRAWS: 20 quantiles of the 325 measured pre-sent fills (/home/it/sniper-data/trap/landing_measured.json): (slot delta, index)
pub const DRAWS: [(u64, u32); 20] = [(0, 2), (0, 4), (0, 6), (0, 8), (0, 10), (0, 11), (0, 13), (0, 15), (0, 17), (0, 20), (0, 22), (0, 26), (0, 30), (0, 35),
    (0, 43), (0, 52), (0, 70), (0, 119), (0, 214), (1, 68)];
/// the fills are judged when the slot clock reaches exit slot + FILL_AFTER (the next slot complete, one of slack); the P&L at + CLOSE_AFTER
/// (the 60-slot timer's sale at the end of entry slot + 60, the entry at most one slot after the exit, one of slack)
pub const FILL_AFTER: u64 = 3;
pub const CLOSE_AFTER: u64 = 64;
/// tokens followed at most (a guard)
const TOK_CAP: usize = 50_000;
/// the hub file's change check
const HUB_CHECK: Duration = Duration::from_secs(10);

/// --presend-live-farm-fund: which creates' payers are asked for their funding chain
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FundMode { Off, Core, Cne }
impl FundMode {
    pub fn parse(s: &str) -> Result<FundMode> {
        match s { "off" => Ok(FundMode::Off), "core" => Ok(FundMode::Core), "cne" => Ok(FundMode::Cne), x => bail!("--presend-live-farm-fund {x}: core | cne | off") }
    }
    pub fn s(self) -> &'static str { match self { FundMode::Off => "off", FundMode::Core => "core", FundMode::Cne => "cne" } }
}

/// the flags' values
#[derive(Clone, Debug, PartialEq)]
pub struct FarmCfg { pub hubs: Option<String>, pub fund: FundMode }
impl FarmCfg {
    pub fn json(&self) -> serde_json::Value { serde_json::json!({"hubs": self.hubs, "fund": self.fund.s()}) }
}

/// the hub file: ["HUB", ...] or {"hubs": [...], "harvesters": [...]} -> (hubs, harvesters)
pub fn hubs_parse(b: &[u8]) -> Result<(FxHashSet<Pk>, FxHashSet<Pk>)> {
    let j: serde_json::Value = serde_json::from_slice(b).context("parse")?;
    let list = |v: &serde_json::Value, what: &str| -> Result<FxHashSet<Pk>> {
        let a = v.as_array().with_context(|| format!("\"{what}\" is not a list"))?;
        let mut s = FxHashSet::default();
        for x in a {
            let t = x.as_str().with_context(|| format!("{what}: not a string: {x}"))?;
            let k: Pk = bs58::decode(t).into_vec().ok().and_then(|v| v.try_into().ok()).with_context(|| format!("{what}: bad address {t}"))?;
            s.insert(k);
        }
        Ok(s)
    };
    let (h, v) = match &j {
        serde_json::Value::Array(_) => (list(&j, "hubs")?, FxHashSet::default()),
        serde_json::Value::Object(o) => (list(o.get("hubs").context("no \"hubs\"")?, "hubs")?,
            match o.get("harvesters") { Some(v) => list(v, "harvesters")?, None => FxHashSet::default() }),
        _ => bail!("want a list of hubs or {{\"hubs\": [...], \"harvesters\": [...]}}"),
    };
    if h.is_empty() { bail!("no hub in the file"); }
    Ok((h, v))
}
pub fn default_hubs() -> FxHashSet<Pk> { DEFAULT_HUBS.iter().map(|s| bs58::decode(s).into_vec().unwrap().try_into().unwrap()).collect() }

/// the event loop's fund-ask filter at a create: `cu` the create tx's CU price, `dev` its own buy (lamports)
pub fn fund_ask(mode: FundMode, creator: &Pk, user: &Pk, cu: Option<u64>, dev: u64) -> bool {
    match mode {
        FundMode::Off => false,
        FundMode::Cne => creator != user,
        FundMode::Core => creator != user && (cu == Some(FP_CREATE_CU) || dev == FP_DEV_SOL),
    }
}

// ---- what the event loop hands over -------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FTrade { pub mint: Pk, pub user: Pk, pub buy: bool, pub sol: u64, pub tok: u64, pub vsol: u64, pub vtok: u64 }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FCreate { pub mint: Pk, pub user: Pk, pub creator: Pk, pub mayhem: bool, pub ask: bool }
/// one executed pump tx: its slot, block index, arrival (ns), fee payer, first signers (up to 4) and their number, CU price, the lamports
/// it paid to known tip accounts, its trades and creates in order
#[derive(Clone, Debug)]
pub struct FTx { pub slot: u64, pub idx: u32, pub t: u64, pub payer: Pk, pub signers: [Pk; 4], pub nsig: u8, pub cu: Option<u64>, pub tip: u64,
    pub trades: Vec<FTrade>, pub creates: Vec<FCreate> }

// ---- the paper model (floorsim.py) --------------------------------------------------------------------------------------

/// one trade of a followed token (curve after it)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FT { pub s: u64, pub i: u32, pub j: u16, pub buy: bool, pub sol: u64, pub tok: u64, pub vsol: u64, pub vtok: u64, pub user: Pk }

/// tokens for `x` SOL at the curve after `t` (no fee: floorsim q_of)
pub fn q_of(t: &FT, x: f64) -> f64 { let (vs, vt) = (t.vsol as f64 / 1e9, t.vtok as f64); let k = vs * vt; vt - k / (vs + x) }
/// SOL out for `q` tokens at the curve after `t` with our `x` still in it (floorsim val)
pub fn val(t: &FT, x: f64, q: f64) -> f64 { let (vs, vt) = (t.vsol as f64 / 1e9, t.vtok as f64); let s1 = vs + x; let k1 = vs * vt; s1 - k1 / (k1 / s1 + q) }
/// a round trip's P&L (SOL; floorsim pnl, pre-sent buy)
pub fn pnl(gross: f64, x: f64) -> f64 { gross * (1.0 - FEE) - x * (1.0 + FEE) - PRE_TX - SELL_TX }
/// the index of the last trade strictly before position (s, i) (None: none)
pub fn before(tr: &[FT], s: u64, i: u32) -> Option<usize> { tr.partition_point(|t| (t.s, t.i) < (s, i)).checked_sub(1) }
/// the index of the last trade in a slot <= s
pub fn end_of(tr: &[FT], s: u64) -> Option<usize> { tr.partition_point(|t| t.s <= s).checked_sub(1) }

/// a landing model
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Model { K(u32), Eos, Ns, Draw(u64, u32) }
impl Model {
    pub fn name(self) -> String { match self { Model::K(k) => format!("k{k}"), Model::Eos => "eos".into(), Model::Ns => "ns".into(), Model::Draw(a, b) => format!("d{a}_{b}") } }
    /// the trade our fill sits right after (the exit at (xs, xi))
    pub fn entry(self, tr: &[FT], xs: u64, xi: u32) -> Option<usize> {
        match self {
            Model::K(k) => before(tr, xs, xi.saturating_add(k)),
            Model::Eos => end_of(tr, xs),
            Model::Ns => end_of(tr, xs + 1),
            Model::Draw(0, d) => before(tr, xs, xi.saturating_add(d)),
            Model::Draw(_, d) => before(tr, xs + 1, d),
        }
    }
    /// its position for "ahead of" a later buy (s, i): our tx's (slot, index); end-of-slot models sit after the whole slot
    fn ahead(self, xs: u64, xi: u32, s: u64, i: u32) -> bool {
        match self {
            Model::K(k) => (xs, xi.saturating_add(k)) < (s, i),
            Model::Eos => s > xs,
            Model::Ns => s > xs + 1,
            Model::Draw(0, d) => (xs, xi.saturating_add(d)) < (s, i),
            Model::Draw(_, d) => (xs + 1, d) < (s, i),
        }
    }
}
pub fn models() -> Vec<Model> { KS.iter().map(|&k| Model::K(k)).chain([Model::Eos, Model::Ns]).collect() }

/// the gross SOL out of an exit rule from entry trade `j` (floorsim exits): (gross, hold slots). `tp`: +TP net checked trade by trade within
/// TP_SLOTS, sold at the end of the next slot, else the timer (decision at entry slot + 59, sold at the end of + 60); else hold `h` slots
pub fn exit_gross(tr: &[FT], j: usize, x: f64, q: f64, tp: bool, h: u64) -> (f64, u64) {
    let se = tr[j].s;
    if !tp {
        let k = end_of(tr, se + h).unwrap_or(j);
        return (val(&tr[k], x, q), h);
    }
    let mut dec = None;
    for t in &tr[j + 1..] {
        if t.s > se + TP_SLOTS { break; }
        if val(t, x, q) * (1.0 - FEE) >= x * (1.0 + FEE) * (1.0 + TP) { dec = Some(t.s); break; }
    }
    let dec = dec.unwrap_or(se + TP_SLOTS - 1);
    let k = end_of(tr, dec + 1).unwrap_or(j);
    (val(&tr[k], x, q), dec + 1 - se)
}

/// one model at one size: filled?, its P&L (SOL) by rule [tp, hold 6, hold 20], the TP rule's hold (slots)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Res { pub fill: bool, pub q: f64, pub pnl: [f64; 3], pub tp_hold: u64 }
pub fn eval(tr: &[FT], xs: u64, xi: u32, m: Model, x: f64) -> Res {
    let Some(j) = m.entry(tr, xs, xi) else { return Res { fill: false, q: 0.0, pnl: [-PRE_TX; 3], tp_hold: 0 } };
    if tr[j].vsol as f64 / 1e9 > LIMIT_VSOL as f64 / 1e9 + 1e-9 { return Res { fill: false, q: 0.0, pnl: [-PRE_TX; 3], tp_hold: 0 }; }
    let q = q_of(&tr[j], x);
    let (g_tp, hold) = exit_gross(tr, j, x, q, true, 0);
    let (g6, _) = exit_gross(tr, j, x, q, false, HOLDS[0]);
    let (g20, _) = exit_gross(tr, j, x, q, false, HOLDS[1]);
    Res { fill: true, q, pnl: [pnl(g_tp, x), pnl(g6, x), pnl(g20, x)], tp_hold: hold }
}
/// the paper model: the mean over DRAWS (floor_x*.parquet mode 'pre': the fill share, P&L [tp, h6, h20])
pub fn eval_paper(tr: &[FT], xs: u64, xi: u32, x: f64) -> (f64, [f64; 3]) {
    let (mut f, mut s) = (0usize, [0.0f64; 3]);
    for &(a, b) in DRAWS.iter() {
        let r = eval(tr, xs, xi, Model::Draw(a, b), x);
        if r.fill { f += 1; }
        for k in 0..3 { s[k] += r.pnl[k]; }
    }
    let n = DRAWS.len() as f64;
    (f as f64 / n, [s[0] / n, s[1] / n, s[2] / n])
}

fn r6(x: f64) -> f64 { (x * 1e6).round() / 1e6 }

// ---- the per-token state ------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
struct Fp { cu: Option<u64>, dev: u64, cne: bool, n_b: u32, n_b5: u32, tip_max: u64, tip7: bool }
impl Fp {
    fn core(&self) -> bool { self.cu == Some(FP_CREATE_CU) && self.dev == FP_DEV_SOL && self.cne }
    fn full(&self) -> bool { self.core() && self.n_b5 >= FP_BUNDLE_MIN && self.tip7 }
    fn json(&self) -> serde_json::Value {
        serde_json::json!({"create_cu": self.cu, "dev_sol": self.dev, "cne": self.cne, "bundle_buys": self.n_b, "bundle_cu5m": self.n_b5, "tip_max": self.tip_max,
            "tip7": self.tip7, "core": self.core(), "full": self.full()})
    }
}

#[derive(Clone, Copy, Debug)]
struct Tag { fp: bool, fund: bool, slot: u64, t: u64 }

#[derive(Clone, Debug)]
struct Exit { s: u64, i: u32, t: u64, seller: Pk, payer: Pk, signers: Vec<Pk>, sol: u64, tok: u64, vpre: u64, vpost: u64, hub: bool, vol_pre: u64, n_pre: u32, bujux: u32 }

#[derive(Debug)]
struct Tok {
    cs: u64, ci: u32, t0: u64, payer: Pk, user: Pk, creator: Pk, fp: Fp, decided: bool, ask: bool, fund_done: bool,
    hub: Option<(Pk, usize)>, tag: Option<Tag>, tr: Vec<FT>, exit: Option<Exit>, filled: bool, closed: bool, expired: bool,
    held: Vec<serde_json::Value>, hub_cand: bool, bujux: u32, vol: u64,
    /// the fill record's numbers (the close reuses them): per model at 1.0 SOL filled?
    k20_fill: bool,
}

#[derive(Debug, Default)]
pub struct FarmStats {
    pub creates: AtomicU64, pub near: AtomicU64, pub fp: AtomicU64, pub fund_res: AtomicU64, pub fund_hub: AtomicU64, pub tags: AtomicU64, pub tags_fp: AtomicU64,
    pub tags_fund: AtomicU64, pub tags_late: AtomicU64, pub armed: AtomicU64, pub exits: AtomicU64, pub exits_in_time: AtomicU64, pub exits_hub: AtomicU64,
    pub fills_k20: AtomicU64, pub fills_paper_x100: AtomicU64, pub closes: AtomicU64, pub expired: AtomicU64, pub hub_cands: AtomicU64,
    /// in-time closes at 1.0 SOL, the TP rule (lamports): k20, eos, paper; and the arm cost of in-time exits / expiries
    pub pnl_k20: AtomicI64, pub pnl_eos: AtomicI64, pub pnl_paper: AtomicI64, pub arm_cost: AtomicI64,
    pub hubs: AtomicU64, pub late_trades: AtomicU64,
    /// the event loop's side: fund asks made / dropped (the resolver's queue full)
    pub asked: AtomicU64, pub ask_dropped: AtomicU64,
}

#[derive(Debug)]
pub struct Farm {
    pub cfg: FarmCfg,
    pub hubs: FxHashSet<Pk>, pub harv: FxHashSet<Pk>,
    hub_src: String, mtime: Option<std::time::SystemTime>, checked: Instant,
    toks: FxHashMap<Pk, Tok>,
    /// payer -> the mints that wait for its chain
    wait: FxHashMap<Pk, Vec<Pk>>,
    pub now_slot: u64, pub now_t: u64,
    pub st: Arc<FarmStats>,
}

fn lam(x: f64) -> i64 { (x * 1e9).round() as i64 }

impl Farm {
    pub fn open(cfg: FarmCfg) -> (Farm, Option<String>) {
        let mut f = Farm { cfg, hubs: default_hubs(), harv: FxHashSet::default(), hub_src: "built-in".into(), mtime: None, checked: Instant::now(), toks: FxHashMap::default(),
            wait: FxHashMap::default(), now_slot: 0, now_t: 0, st: Arc::new(FarmStats::default()) };
        let mut err = None;
        if let Some(p) = f.cfg.hubs.clone() {
            f.mtime = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
            match std::fs::read(&p).map_err(|e| anyhow::anyhow!("read: {e}")).and_then(|b| hubs_parse(&b)) {
                Ok((h, v)) => { f.hubs = h; f.harv = v; f.hub_src = p; }
                Err(e) => err = Some(format!("{p}: {e:#} (the built-in hubs are used; the file is re-read on change)")),
            }
        }
        f.st.hubs.store(f.hubs.len() as u64, Ordering::Relaxed);
        (f, err)
    }
    pub fn config_rec(&self, err: &Option<String>) -> serde_json::Value {
        serde_json::json!({"ev": "presend_live_farm", "stage": "config", "mode": "log", "cfg": self.cfg.json(), "hubs": self.hubs.iter().map(b58).collect::<Vec<_>>(),
            "harvesters": self.harv.len(), "hub_src": self.hub_src, "err": err, "limit_vsol": LIMIT_VSOL, "arm_max_slots": ARM_MAX_SLOTS, "sizes": SIZES, "tp": TP,
            "tp_slots": TP_SLOTS, "holds": HOLDS, "ks": KS, "draws": DRAWS.iter().map(|d| [d.0, d.1 as u64]).collect::<Vec<_>>(), "fee": FEE, "sell_tx": SELL_TX,
            "pre_tx": PRE_TX, "arm_slot": ARM_SLOT, "fp": {"create_cu": FP_CREATE_CU, "dev_sol": FP_DEV_SOL, "bundle_cu": FP_BUNDLE_CU, "bundle_min": FP_BUNDLE_MIN, "tip": FP_TIP},
            "t": arbx::feeds::clock::now_ns()})
    }

    /// the hub file re-read on change (every HUB_CHECK; a bad file keeps the old lists)
    pub fn hub_check(&mut self, force: bool, out: &mut Vec<serde_json::Value>) {
        let Some(p) = self.cfg.hubs.clone() else { return };
        if !force && self.checked.elapsed() < HUB_CHECK { return; }
        self.checked = Instant::now();
        let m = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
        if m.is_none() || m == self.mtime { return; }
        self.mtime = m;
        let r = std::fs::read(&p).map_err(|e| anyhow::anyhow!("read: {e}")).and_then(|b| hubs_parse(&b));
        let mut rec = serde_json::json!({"ev": "presend_live_farm", "stage": "hubs", "file": p, "t": self.now_t, "slot": self.now_slot});
        match r {
            Ok((h, v)) => { self.hubs = h; self.harv = v; self.hub_src = p; rec["ok"] = true.into(); rec["hubs"] = self.hubs.iter().map(b58).collect::<Vec<_>>().into(); rec["harvesters"] = self.harv.len().into(); }
            Err(e) => { rec["ok"] = false.into(); rec["err"] = format!("{e:#} (the old lists kept)").into(); }
        }
        self.st.hubs.store(self.hubs.len() as u64, Ordering::Relaxed);
        out.push(rec);
    }

    #[cfg(test)]
    pub fn n_toks(&self) -> usize { self.toks.len() }
    #[cfg(test)]
    pub fn tagged(&self, m: &Pk) -> Option<(bool, bool)> { self.toks.get(m).and_then(|t| t.tag.map(|g| (g.fp, g.fund))) }
    #[cfg(test)]
    pub fn exit_of(&self, m: &Pk) -> Option<(u64, u32)> { self.toks.get(m).and_then(|t| t.exit.as_ref().map(|e| (e.s, e.i))) }

    /// one executed pump tx
    pub fn tx(&mut self, x: &FTx, out: &mut Vec<serde_json::Value>) {
        if x.t > self.now_t { self.now_t = x.t; }
        if x.slot > self.now_slot { self.now_slot = x.slot; self.on_slot(out); }
        for c in &x.creates {
            if c.mayhem || self.toks.contains_key(&c.mint) || self.toks.len() >= TOK_CAP { continue; }
            self.st.creates.fetch_add(1, Ordering::Relaxed);
            let dev = x.trades.iter().find(|t| t.mint == c.mint && t.buy).map_or(0, |t| t.sol);
            let fp = Fp { cu: x.cu, dev, cne: c.creator != c.user, ..Default::default() };
            self.toks.insert(c.mint, Tok { cs: x.slot, ci: x.idx, t0: x.t, payer: x.payer, user: c.user, creator: c.creator, fp, decided: false, ask: c.ask,
                fund_done: false, hub: None, tag: None, tr: Vec::new(), exit: None, filled: false, closed: false, expired: false, held: Vec::new(), hub_cand: false, bujux: 0, vol: 0,
                k20_fill: false });
            if c.ask {
                self.wait.entry(x.payer).or_default().push(c.mint);
                if c.user != x.payer { self.wait.entry(c.user).or_default().push(c.mint); }
            }
        }
        for (j, e) in x.trades.iter().enumerate() {
            let Some(tk) = self.toks.get_mut(&e.mint) else { continue };
            if tk.closed || tk.expired { continue; }
            if tk.exit.as_ref().is_some_and(|ex| x.slot >= ex.s + CLOSE_AFTER) { self.st.late_trades.fetch_add(1, Ordering::Relaxed); continue; }
            let ft = FT { s: x.slot, i: x.idx, j: j as u16, buy: e.buy, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok, user: e.user };
            // the create slot's bundle (after the create, other wallets' buys)
            if !tk.decided && x.slot == tk.cs && x.idx > tk.ci && e.buy && e.user != tk.user {
                tk.fp.n_b += 1;
                if x.cu == Some(FP_BUNDLE_CU) { tk.fp.n_b5 += 1; }
                tk.fp.tip_max = tk.fp.tip_max.max(x.tip);
                if x.tip == FP_TIP { tk.fp.tip7 = true; }
            }
            let prev = tk.tr.last().map(|t| t.vsol);
            // keep the list sorted by (slot, index, j) (a late arrival goes in its place)
            if tk.tr.last().is_some_and(|t| (t.s, t.i, t.j) > (ft.s, ft.i, ft.j)) {
                let k = tk.tr.partition_point(|t| (t.s, t.i, t.j) < (ft.s, ft.i, ft.j));
                tk.tr.insert(k, ft);
            } else { tk.tr.push(ft); }
            let mut new_exit = false;
            if tk.exit.is_none() {
                if e.buy && e.sol == BUJUX_SOL { tk.bujux += 1; }
                // THE TRIGGER: a sell taking the curve from > 33 to <= 33 SOL (never a buy, never a leg that stays above)
                if !e.buy && e.vsol <= LIMIT_VSOL && prev.is_some_and(|p| p > LIMIT_VSOL) && x.slot > tk.cs {
                    let n = (x.nsig as usize).clamp(1, 4);
                    tk.exit = Some(Exit { s: x.slot, i: x.idx, t: x.t, seller: e.user, payer: x.payer, signers: x.signers[..n].to_vec(), sol: e.sol, tok: e.tok,
                        vpre: prev.unwrap_or(0), vpost: e.vsol, hub: self.hubs.contains(&x.payer), vol_pre: tk.vol, n_pre: tk.tr.len() as u32 - 1, bujux: tk.bujux });
                    new_exit = true;
                } else { tk.vol += e.sol; }
            }
            // the hub rotation watch: an FP token's multi-signer sell >= 15% paid by a wallet that is not a hub
            if !e.buy && e.tok >= EXIT_TOK && x.nsig >= 2 && tk.fp.full() && !tk.hub_cand && !self.hubs.contains(&x.payer) && x.slot > tk.cs {
                tk.hub_cand = true;
                self.st.hub_cands.fetch_add(1, Ordering::Relaxed);
                let n = (x.nsig as usize).min(4);
                out.push(serde_json::json!({"ev": "presend_live_farm", "stage": "hub_cand", "mint": b58(&e.mint), "payer": b58(&x.payer), "nsig": x.nsig,
                    "signers": x.signers[..n].iter().map(b58).collect::<Vec<_>>(), "seller": b58(&e.user), "slot": x.slot, "idx": x.idx, "t": x.t, "age": x.slot - tk.cs,
                    "pct": e.tok as f64 / pl::SUPPLY * 100.0, "sol": e.sol, "vsol": e.vsol, "note": "a candidate hub: never added (add it to the hub file by hand)"}));
            }
            let fp_now = !tk.decided && x.slot == tk.cs && tk.fp.full() && tk.tag.is_none();
            if fp_now { self.decide(&e.mint, x.t, out); }
            if new_exit { self.on_exit(&e.mint, out); }
        }
    }

    /// the end of a create slot (or the full fingerprint seen): FP tag, a "near" record, or drop
    fn decide(&mut self, m: &Pk, t: u64, out: &mut Vec<serde_json::Value>) {
        let slot = self.now_slot;
        let Some(tk) = self.toks.get_mut(m) else { return };
        if tk.decided { return; }
        tk.decided = true;
        if tk.fp.full() {
            self.st.fp.fetch_add(1, Ordering::Relaxed);
            let s = slot.max(tk.cs);
            self.tag(m, true, false, s, t, out);
        } else if tk.fp.core() {
            self.st.near.fetch_add(1, Ordering::Relaxed);
            out.push(serde_json::json!({"ev": "presend_live_farm", "stage": "near", "mint": b58(m), "slot": tk.cs, "idx": tk.ci, "t": t, "payer": b58(&tk.payer),
                "user": b58(&tk.user), "creator": b58(&tk.creator), "fp": tk.fp.json(), "fund_asked": tk.ask}));
        }
    }

    /// a tag (FP or FUND): the "tag" record (the first) or a "fund" addition; the order armed (now, or never: the exit already passed)
    fn tag(&mut self, m: &Pk, fp: bool, fund: bool, slot: u64, t: u64, out: &mut Vec<serde_json::Value>) {
        let Some(tk) = self.toks.get_mut(m) else { return };
        match tk.tag.as_mut() {
            Some(g) => { g.fp |= fp; g.fund |= fund; return; }
            None => tk.tag = Some(Tag { fp, fund, slot, t }),
        }
        let st = &self.st;
        st.tags.fetch_add(1, Ordering::Relaxed);
        if fp { st.tags_fp.fetch_add(1, Ordering::Relaxed); }
        if fund { st.tags_fund.fetch_add(1, Ordering::Relaxed); }
        let late = tk.exit.as_ref().map(|e| (e.s, e.t));
        if late.is_some() { st.tags_late.fetch_add(1, Ordering::Relaxed); }
        let vnow = tk.tr.last().map(|x| x.vsol);
        let mut r = serde_json::json!({"ev": "presend_live_farm", "stage": "tag", "mint": b58(m), "kind": if fp { "fp" } else { "fund" }, "slot": tk.cs, "idx": tk.ci,
            "tag_slot": slot, "tag_t": t, "dt_slots": slot.saturating_sub(tk.cs), "dt_ms": t.saturating_sub(tk.t0) as f64 / 1e6, "payer": b58(&tk.payer), "user": b58(&tk.user),
            "creator": b58(&tk.creator), "fp": tk.fp.json(), "fund_asked": tk.ask, "after_exit": late.is_some()});
        if let Some((h, hop)) = tk.hub { r["hub"] = b58(&h).into(); r["hop"] = hop.into(); }
        out.push(r);
        if let Some((xs, xt)) = late {
            // the exit came first: nothing armed; the held records go out marked late (a closed token is done)
            for mut h in std::mem::take(&mut tk.held) { h["late"] = true.into(); h["tag_slot"] = slot.into(); h["tag_lag_slots"] = (slot as i64 - xs as i64).into();
                h["tag_lag_ms"] = ((t as i64 - xt as i64) as f64 / 1e6).into(); out.push(h); }
            if tk.closed { self.drop_tok(m); }
        } else {
            st.armed.fetch_add(1, Ordering::Relaxed);
            out.push(serde_json::json!({"ev": "presend_live_farm", "stage": "arm", "mint": b58(m), "slot": slot, "t": t, "limit_vsol": LIMIT_VSOL, "vsol": vnow,
                "below": vnow.is_some_and(|v| v <= LIMIT_VSOL), "until_slot": slot + ARM_MAX_SLOTS}));
        }
    }

    /// the resolver's chain for a payer (None: unknown / failed): the waiting mints tagged FUND when a hub is in it
    pub fn fund(&mut self, w: &Pk, c: Option<&Chain>, t: u64, out: &mut Vec<serde_json::Value>) {
        let Some(ms) = self.wait.remove(w) else { return };
        let hit = if self.hubs.contains(w) { Some((*w, 0usize)) } else { c.and_then(|c| c.links.iter().find(|l| self.hubs.contains(&l.a)).map(|l| (l.a, l.hops as usize + 1))) };
        let slot = self.now_slot;
        for m in ms {
            let Some(tk) = self.toks.get_mut(&m) else { continue };
            if tk.fund_done && tk.hub.is_some() { continue; }
            tk.fund_done = true;
            self.st.fund_res.fetch_add(1, Ordering::Relaxed);
            if hit.is_some() { tk.hub = hit; self.st.fund_hub.fetch_add(1, Ordering::Relaxed); }
            let ex = tk.exit.as_ref().map(|e| (e.s, e.t));
            out.push(serde_json::json!({"ev": "presend_live_farm", "stage": "fund", "mint": b58(&m), "wallet": b58(w), "st": c.map(|c| c.st.s()), "hub": hit.map(|h| b58(&h.0)),
                "hop": hit.map(|h| h.1), "slot": slot, "t": t, "dt_slots": slot.saturating_sub(tk.cs), "dt_ms": t.saturating_sub(tk.t0) as f64 / 1e6,
                "before_exit": ex.is_none_or(|e| t <= e.1), "exit_slot": ex.map(|e| e.0)}));
            if hit.is_some() { self.tag(&m, false, true, slot, t, out); }
            else if self.toks.get(&m).is_some_and(|t| t.tag.is_none() && t.decided) { self.drop_tok(&m); }
        }
    }

    /// the exit seen: its record (held until the token is tagged)
    fn on_exit(&mut self, m: &Pk, out: &mut Vec<serde_json::Value>) {
        let Some(tk) = self.toks.get_mut(m) else { return };
        let Some(e) = tk.exit.as_ref() else { return };
        let in_time = tk.tag.is_some_and(|g| g.t <= e.t && g.slot <= e.s);
        let r = serde_json::json!({"ev": "presend_live_farm", "stage": "exit", "mint": b58(m), "slot": e.s, "idx": e.i, "t": e.t, "age": e.s - tk.cs, "seller": b58(&e.seller),
            "payer": b58(&e.payer), "signers": e.signers.iter().map(b58).collect::<Vec<_>>(), "nsig": e.signers.len(), "hub_paid": e.hub, "sol": e.sol, "tok": e.tok,
            "pct": e.tok as f64 / pl::SUPPLY * 100.0, "x15": e.tok >= EXIT_TOK, "vpre": e.vpre, "vpost": e.vpost, "vol_pre": e.vol_pre, "n_pre": e.n_pre, "bujux": e.bujux,
            "seller_is_user": e.seller == tk.user, "in_time": in_time, "arm_slots": tk.tag.map(|g| e.s.saturating_sub(g.slot).min(ARM_MAX_SLOTS))});
        if tk.tag.is_some() {
            self.st.exits.fetch_add(1, Ordering::Relaxed);
            if in_time { self.st.exits_in_time.fetch_add(1, Ordering::Relaxed); self.st.armed.fetch_sub(1, Ordering::Relaxed); }
            if e.hub { self.st.exits_hub.fetch_add(1, Ordering::Relaxed); }
            out.push(r);
        } else { tk.held.push(r); }
    }

    /// the slot clock moved: create slots decided, fills / closes due, expiries, stale waits dropped
    fn on_slot(&mut self, out: &mut Vec<serde_json::Value>) {
        let now = self.now_slot;
        let t = self.now_t;
        let due: Vec<Pk> = self.toks.iter().filter(|(_, k)| (!k.decided && now > k.cs) || k.exit.as_ref().is_some_and(|e| (!k.filled && now >= e.s + FILL_AFTER) || (!k.closed && now >= e.s + CLOSE_AFTER))
            || (k.exit.is_none() && k.tag.is_some_and(|g| now > g.slot + ARM_MAX_SLOTS)) || (k.tag.is_none() && k.decided && now > k.cs + ARM_MAX_SLOTS + CLOSE_AFTER)
            || (k.tag.is_none() && k.decided && !k.ask)).map(|(m, _)| *m).collect();
        for m in due {
            if self.toks.get(&m).is_some_and(|k| !k.decided && now > k.cs) { self.decide(&m, t, out); }
            let Some(k) = self.toks.get(&m) else { continue };
            if k.tag.is_none() && k.decided && (!k.ask || k.fund_done || now > k.cs + ARM_MAX_SLOTS + CLOSE_AFTER) { self.drop_tok(&m); continue; }
            if k.exit.is_none() && k.tag.is_some_and(|g| now > g.slot + ARM_MAX_SLOTS) { self.expire(&m, out); continue; }
            if k.exit.as_ref().is_some_and(|e| !k.filled && now >= e.s + FILL_AFTER) { self.fills(&m, out); }
            let Some(k) = self.toks.get(&m) else { continue };
            if k.exit.as_ref().is_some_and(|e| !k.closed && now >= e.s + CLOSE_AFTER) { self.close(&m, out); }
        }
    }

    fn drop_tok(&mut self, m: &Pk) {
        if let Some(k) = self.toks.remove(m) {
            for w in [k.payer, k.user] { if let Some(v) = self.wait.get_mut(&w) { v.retain(|x| x != m); if v.is_empty() { self.wait.remove(&w); } } }
        }
    }

    fn expire(&mut self, m: &Pk, out: &mut Vec<serde_json::Value>) {
        let Some(k) = self.toks.get(m) else { return };
        let g = k.tag.unwrap();
        let cost = ARM_SLOT * ARM_MAX_SLOTS as f64;
        self.st.expired.fetch_add(1, Ordering::Relaxed);
        self.st.armed.fetch_sub(1, Ordering::Relaxed);
        self.st.arm_cost.fetch_add(lam(cost), Ordering::Relaxed);
        out.push(serde_json::json!({"ev": "presend_live_farm", "stage": "expire", "mint": b58(m), "slot": self.now_slot, "t": self.now_t, "tag_slot": g.slot,
            "arm_slots": ARM_MAX_SLOTS, "arm_cost": r6(cost), "vsol": k.tr.last().map(|x| x.vsol)}));
        self.drop_tok(m);
    }

    /// the first buy after the exit by anyone but the exit's seller, and by a listed harvester: (slot, index, user, sol)
    fn followers(&self, k: &Tok, e: &Exit) -> (Option<FT>, Option<FT>) {
        let after = k.tr.iter().filter(|t| (t.s, t.i) > (e.s, e.i) && t.buy && t.user != e.seller);
        let first = after.clone().next().copied();
        let harv = if self.harv.is_empty() { None } else { after.filter(|t| self.harv.contains(&t.user)).next().copied() };
        (first, harv)
    }

    fn fol_json(t: &Option<FT>, e: &Exit, harv: &FxHashSet<Pk>) -> serde_json::Value {
        match t {
            None => serde_json::Value::Null,
            Some(t) => serde_json::json!({"slot": t.s, "idx": t.i, "dslot": t.s - e.s, "didx": (t.s == e.s).then(|| t.i - e.i), "user": b58(&t.user), "sol": t.sol,
                "harvester": harv.contains(&t.user)}),
        }
    }

    /// the fills (exit slot + 1 complete): per model filled?, where, the curve, our tokens per size, ahead of the first buyer / harvester
    fn fills(&mut self, m: &Pk, out: &mut Vec<serde_json::Value>) {
        let Some(k) = self.toks.get(m) else { return };
        let e = k.exit.clone().unwrap();
        let (fb, fh) = self.followers(k, &e);
        let mut ms = serde_json::Map::new();
        let mut k20 = false;
        for md in models() {
            let j = md.entry(&k.tr, e.s, e.i);
            let r = eval(&k.tr, e.s, e.i, md, 1.0);
            if md == Model::K(20) { k20 = r.fill; }
            let t = j.map(|j| k.tr[j]);
            ms.insert(md.name(), serde_json::json!({"fill": r.fill, "slot": t.map(|t| t.s), "idx": t.map(|t| t.i), "vsol": t.map(|t| t.vsol),
                "q": SIZES.iter().map(|&x| if r.fill { j.map_or(0.0, |j| q_of(&k.tr[j], x)).round() } else { 0.0 }).collect::<Vec<_>>(),
                "px": SIZES.iter().map(|&x| if r.fill { j.map_or(0.0, |j| x / (q_of(&k.tr[j], x) / 1e6)) } else { 0.0 }).collect::<Vec<_>>(),
                "ahead_first": fb.map(|f| md.ahead(e.s, e.i, f.s, f.i)), "ahead_harv": fh.map(|f| md.ahead(e.s, e.i, f.s, f.i))}));
        }
        let (pf, _) = eval_paper(&k.tr, e.s, e.i, 1.0);
        let ahead_paper = fb.map(|f| DRAWS.iter().filter(|d| Model::Draw(d.0, d.1).ahead(e.s, e.i, f.s, f.i)).count() as f64 / DRAWS.len() as f64);
        let r = serde_json::json!({"ev": "presend_live_farm", "stage": "fill", "mint": b58(m), "slot": e.s, "idx": e.i, "t": self.now_t, "models": ms,
            "paper": {"fill": pf, "ahead_first": ahead_paper}, "first_buy": Self::fol_json(&fb, &e, &self.harv), "first_harv": Self::fol_json(&fh, &e, &self.harv),
            "note": "fill = the curve at our landing <= 33 SOL; q = tokens (raw) for 0.25 / 0.5 / 1.0 SOL, px = SOL per token"});
        let k = self.toks.get_mut(m).unwrap();
        k.filled = true;
        k.k20_fill = k20;
        if k.tag.is_some() {
            if k20 { self.st.fills_k20.fetch_add(1, Ordering::Relaxed); }
            self.st.fills_paper_x100.fetch_add((pf * 100.0).round() as u64, Ordering::Relaxed);
            out.push(r);
        } else { k.held.push(r); }
    }

    /// the P&L (all trades to exit + 62 slots in): per model x size x rule, the paper's mean, the arm cost
    fn close(&mut self, m: &Pk, out: &mut Vec<serde_json::Value>) {
        let Some(k) = self.toks.get(m) else { return };
        let e = k.exit.clone().unwrap();
        let mut pm = serde_json::Map::new();
        let (mut k20_tp, mut eos_tp) = (0.0, 0.0);
        for md in models() {
            let mut sz = serde_json::Map::new();
            for (&x, key) in SIZES.iter().zip(SIZE_KEYS) {
                let r = eval(&k.tr, e.s, e.i, md, x);
                if x == 1.0 && md == Model::K(20) { k20_tp = r.pnl[0]; }
                if x == 1.0 && md == Model::Eos { eos_tp = r.pnl[0]; }
                sz.insert(key.to_string(), serde_json::json!({"fill": r.fill, "tp": r6(r.pnl[0]), "h6": r6(r.pnl[1]), "h20": r6(r.pnl[2]), "tp_hold": r.tp_hold}));
            }
            pm.insert(md.name(), sz.into());
        }
        let mut pp = serde_json::Map::new();
        let mut paper_tp = 0.0;
        for (&x, key) in SIZES.iter().zip(SIZE_KEYS) {
            let (f, p) = eval_paper(&k.tr, e.s, e.i, x);
            if x == 1.0 { paper_tp = p[0]; }
            pp.insert(key.to_string(), serde_json::json!({"fill": f, "tp": r6(p[0]), "h6": r6(p[1]), "h20": r6(p[2])}));
        }
        let in_time = k.tag.is_some_and(|g| g.t <= e.t && g.slot <= e.s);
        let arm_slots = k.tag.filter(|_| in_time).map_or(0, |g| e.s.saturating_sub(g.slot).min(ARM_MAX_SLOTS));
        let arm_create = (e.s - k.cs).min(ARM_MAX_SLOTS);
        let r = serde_json::json!({"ev": "presend_live_farm", "stage": "close", "mint": b58(m), "slot": e.s, "idx": e.i, "t": self.now_t, "age": e.s - k.cs, "in_time": in_time,
            "kind": k.tag.map(|g| if g.fp && g.fund { "fp+fund" } else if g.fp { "fp" } else { "fund" }), "hub": k.hub.map(|h| b58(&h.0)), "hub_paid": e.hub,
            "vol_pre": e.vol_pre, "pnl": pm, "paper": pp, "arm_slots": arm_slots, "arm_cost": r6(ARM_SLOT * arm_slots as f64),
            "arm_slots_create": arm_create, "arm_cost_create": r6(ARM_SLOT * arm_create as f64), "trades": k.tr.len(),
            "note": "pnl SOL per model / size: tp = +20% net else 60-slot timer, h6 / h20 = hold; paper = mean over the 20 measured draws (floor_x*.parquet)"});
        let k = self.toks.get_mut(m).unwrap();
        k.closed = true;
        if k.tag.is_some() {
            self.st.closes.fetch_add(1, Ordering::Relaxed);
            if in_time {
                self.st.pnl_k20.fetch_add(lam(k20_tp), Ordering::Relaxed);
                self.st.pnl_eos.fetch_add(lam(eos_tp), Ordering::Relaxed);
                self.st.pnl_paper.fetch_add(lam(paper_tp), Ordering::Relaxed);
                self.st.arm_cost.fetch_add(lam(ARM_SLOT * arm_slots as f64), Ordering::Relaxed);
            }
            out.push(r);
            self.drop_tok(m);
        } else { k.held.push(r); }
    }

    pub fn n_open(&self) -> (usize, usize) { (self.toks.values().filter(|k| k.tag.is_some()).count(), self.toks.len()) }

    pub fn finish(&mut self) -> serde_json::Value {
        let s = &self.st;
        let l = |a: &AtomicU64| a.load(Ordering::Relaxed);
        let li = |a: &AtomicI64| a.load(Ordering::Relaxed) as f64 / 1e9;
        let (tagged, followed) = self.n_open();
        serde_json::json!({"mode": "log", "creates": l(&s.creates), "fp": l(&s.fp), "near": l(&s.near), "fund_asked": l(&s.asked), "fund_dropped": l(&s.ask_dropped),
            "fund_resolved": l(&s.fund_res), "fund_hub": l(&s.fund_hub), "tags": l(&s.tags), "tags_fp": l(&s.tags_fp), "tags_fund": l(&s.tags_fund), "tags_late": l(&s.tags_late),
            "exits": l(&s.exits), "exits_in_time": l(&s.exits_in_time), "exits_hub": l(&s.exits_hub), "fills_k20": l(&s.fills_k20), "closes": l(&s.closes), "expired": l(&s.expired),
            "hub_cands": l(&s.hub_cands), "in_time_1sol_tp": {"k20": li(&s.pnl_k20), "eos": li(&s.pnl_eos), "paper": li(&s.pnl_paper), "arm_cost": li(&s.arm_cost)},
            "open_tagged": tagged, "followed": followed, "hubs": self.hubs.iter().map(b58).collect::<Vec<_>>(), "late_trades": l(&s.late_trades)})
    }
}

// ---- the thread ---------------------------------------------------------------------------------------------------------

pub enum FarmMsg { Tx(Box<FTx>), Fund(Pk, Option<Arc<Chain>>, u64), Finish(crossbeam_channel::Sender<serde_json::Value>) }

/// the event loop's handle: the shadow inline (the tests) or on its own thread (a run)
pub struct FarmTap {
    tx: Option<crossbeam_channel::Sender<FarmMsg>>,
    inline: Option<Box<Farm>>,
    out: crossbeam_channel::Sender<Out>,
    thread: Option<std::thread::JoinHandle<()>>,
    pub st: Arc<FarmStats>,
    pub cfg: FarmCfg,
    /// the payers asked for their chain, waiting for the resolver (the event loop's side)
    pub pending: FxHashSet<Pk>,
    /// the known tip accounts (send::tip_owner_names)
    pub tips: FxHashSet<Pk>,
}

fn emit(out: &crossbeam_channel::Sender<Out>, recs: &mut Vec<serde_json::Value>) { for r in recs.drain(..) { let _ = out.send(Out::Rec(r)); } }

impl FarmTap {
    pub fn start(cfg: FarmCfg, insider_log: bool, out: &crossbeam_channel::Sender<Out>, inline: bool) -> FarmTap {
        let (mut f, err) = Farm::open(cfg.clone());
        let st = f.st.clone();
        eprintln!("DIP FARM FLOOR SHADOW (dip44, LOG ONLY: nothing sent): tag at create = FP (CU {FP_CREATE_CU} + own buy {} SOL + creator != user + >= {FP_BUNDLE_MIN} create-slot buys at CU {FP_BUNDLE_CU} \
            with a {} SOL tip) or FUND (the create payer's funding chain holds a hub; resolver asks: {}{}) -> virtual order vSOL <= {} SOL for <= {ARM_MAX_SLOTS} slots -> exit / would-fill \
            k {:?} + end of slot + next slot + the paper's 20 draws, sizes {:?} SOL, +{}% net else {TP_SLOTS}-slot timer, hold {:?} | hubs {} ({}){}",
            FP_DEV_SOL as f64 / 1e9, FP_TIP as f64 / 1e9, cfg.fund.s(), if cfg.fund != FundMode::Off && !insider_log { " NOT RUNNING (needs --presend-live-insider-log on)" } else { "" },
            LIMIT_VSOL as f64 / 1e9, KS, SIZES, TP * 100.0, HOLDS, f.hubs.len(), f.hub_src, err.as_ref().map(|e| format!(" | HUB FILE ERROR {e}")).unwrap_or_default());
        let _ = out.send(Out::Rec(f.config_rec(&err)));
        let tips: FxHashSet<Pk> = send::tip_owner_names().into_keys().collect();
        if inline { return FarmTap { tx: None, inline: Some(Box::new(f)), out: out.clone(), thread: None, st, cfg, pending: FxHashSet::default(), tips }; }
        let (tx, rx) = crossbeam_channel::unbounded::<FarmMsg>();
        let o = out.clone();
        let thread = std::thread::Builder::new().name("farm-log".into()).spawn(move || {
            let mut recs = Vec::new();
            loop {
                match rx.recv_timeout(Duration::from_secs(1)) {
                    Ok(FarmMsg::Tx(x)) => f.tx(&x, &mut recs),
                    Ok(FarmMsg::Fund(w, c, t)) => f.fund(&w, c.as_deref(), t, &mut recs),
                    Ok(FarmMsg::Finish(r)) => { emit(&o, &mut recs); let _ = r.send(f.finish()); return; }
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                    Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return,
                }
                f.hub_check(false, &mut recs);
                if !recs.is_empty() { emit(&o, &mut recs); }
            }
        }).ok();
        FarmTap { tx: Some(tx), inline: None, out: out.clone(), thread, st, cfg, pending: FxHashSet::default(), tips }
    }

    /// one executed pump tx (the event loop: before the probe's own trade handling; nothing is read back)
    pub fn on_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, asks: &mut Vec<Pk>) {
        if x.trades.is_empty() && x.creates.is_empty() { return; }
        let payer = a.tx.keys.first().copied().unwrap_or_else(|| x.creates.first().map_or([0u8; 32], |c| c.user));
        let nsig = a.tx.num_signers.max(1);
        let mut signers = [[0u8; 32]; 4];
        for (k, s) in a.tx.keys.iter().take((nsig as usize).min(4)).enumerate() { signers[k] = *s; }
        let tip = if self.tips.is_empty() { 0 } else { tip_in(&a.tx, &self.tips) };
        let creates: Vec<FCreate> = x.creates.iter().map(|c| {
            let dev = x.trades.iter().find(|t| t.mint == c.mint && t.buy).map_or(0, |t| t.sol);
            let ask = !x.mayhem && fund_ask(self.cfg.fund, &c.creator, &c.user, a.tx.cu_price_micro, dev);
            if ask { asks.push(payer); if c.user != payer { asks.push(c.user); } }
            FCreate { mint: c.mint, user: c.user, creator: c.creator, mayhem: x.mayhem, ask }
        }).collect();
        let trades = x.trades.iter().map(|e| FTrade { mint: e.mint, user: e.user, buy: e.buy, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok }).collect();
        let ftx = FTx { slot: a.slot, idx: x.index as u32, t: a.t_rx, payer, signers, nsig, cu: a.tx.cu_price_micro, tip, trades, creates };
        self.send(FarmMsg::Tx(Box::new(ftx)));
    }

    /// a chain the farm waits for (or a known one handed over at once)
    pub fn fund(&mut self, w: Pk, c: Option<Arc<Chain>>, t: u64) { self.pending.remove(&w); self.send(FarmMsg::Fund(w, c, t)); }

    fn send(&mut self, m: FarmMsg) {
        if let Some(f) = self.inline.as_mut() {
            let mut recs = Vec::new();
            match m { FarmMsg::Tx(x) => f.tx(&x, &mut recs), FarmMsg::Fund(w, c, t) => f.fund(&w, c.as_deref(), t, &mut recs), FarmMsg::Finish(_) => {} }
            f.hub_check(false, &mut recs);
            emit(&self.out, &mut recs);
            return;
        }
        if let Some(tx) = &self.tx { let _ = tx.send(m); }
    }

    pub fn status(&self) -> String {
        let s = &self.st;
        let l = |a: &AtomicU64| a.load(Ordering::Relaxed);
        let li = |a: &AtomicI64| a.load(Ordering::Relaxed) as f64 / 1e9;
        format!(" | FARM LOG: tags {} (fp {}, fund {}, late {}; near {}) armed {} | exits {} (in time {}, hub-paid {}) fills k20 {} | paper 1.0 SOL +20%: k20 {:+.3} eos {:+.3} draws {:+.3} arm {:+.3} \
            | fund asked {} (dropped {}) resolved {} hub {} | hub cands {} | expired {}",
            l(&s.tags), l(&s.tags_fp), l(&s.tags_fund), l(&s.tags_late), l(&s.near), l(&s.armed), l(&s.exits), l(&s.exits_in_time), l(&s.exits_hub), l(&s.fills_k20),
            li(&s.pnl_k20), li(&s.pnl_eos), li(&s.pnl_paper), -li(&s.arm_cost), l(&s.asked), l(&s.ask_dropped), l(&s.fund_res), l(&s.fund_hub), l(&s.hub_cands), l(&s.expired))
    }

    pub fn finish(&mut self) -> Option<serde_json::Value> {
        if let Some(f) = self.inline.as_mut() { return Some(f.finish()); }
        let tx = self.tx.take()?;
        let (rtx, rrx) = crossbeam_channel::bounded(1);
        let _ = tx.send(FarmMsg::Finish(rtx));
        let j = rrx.recv_timeout(Duration::from_secs(20)).ok();
        if j.is_some() { if let Some(t) = self.thread.take() { let _ = t.join(); } }
        Some(j.unwrap_or_else(|| serde_json::json!({"mode": "log", "err": "the farm thread did not answer in 20 s"})))
    }
}

/// lamports a tx pays to known tip accounts with top-level System transfers (send::tip_paid on a set)
pub fn tip_in(tx: &arbx::tx::Tx, tips: &FxHashSet<Pk>) -> u64 {
    tx.ixs.iter().filter_map(|ix| {
        if *tx.keys.get(ix.program as usize)? != [0u8; 32] || ix.data.len() != 12 || ix.data[..4] != [2, 0, 0, 0] { return None; }
        let to = tx.keys.get(*ix.accounts.get(1)? as usize)?;
        tips.contains(to).then(|| u64::from_le_bytes(ix.data[4..12].try_into().unwrap()))
    }).sum()
}

// ---- the event loop's side ----------------------------------------------------------------------------------------------

impl PsLive {
    /// on_exec: the tx to the farm shadow; each asked create payer's chain: known -> handed over at once, else queued on dip38's resolver
    /// (try_send: a full queue = dropped and counted, the token then has no FUND path)
    pub(super) fn farm_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo) {
        let mut asks = Vec::new();
        let Some(f) = self.farm.as_mut() else { return };
        f.on_exec(a, x, &mut asks);
        for w in asks { self.farm_ask(w, a.t_rx); }
    }

    fn farm_ask(&mut self, w: Pk, t: u64) {
        let known = self.l38.chains.get(&w).filter(|c| !c.stale(psfund::unix_s())).cloned();
        let Some(f) = self.farm.as_mut() else { return };
        if f.pending.contains(&w) { return; }
        f.st.asked.fetch_add(1, Ordering::Relaxed);
        if let Some(c) = known { f.fund(w, Some(c), t); return; }
        f.pending.insert(w);
        self.l38_ask(w);
        if !self.l38.pending.contains(&w) {
            let f = self.farm.as_mut().unwrap();
            f.st.ask_dropped.fetch_add(1, Ordering::Relaxed);
            f.fund(w, None, t);
        }
    }
}
