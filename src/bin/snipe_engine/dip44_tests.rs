// ===================================================================================================================
// dip44 FARM FLOOR shadow tests (ps44_farm.rs; LOG ONLY). Declared inside pslive.rs.
//  * GOLDEN: no new flag = dip43d's records byte for byte (the dip25 digest every build since dip26 pins); the farm log on (fund off) = the
//    same digest once its records / fields are taken out (it changes no decision, send, fee or exit)
//  * flags and refusals; the fingerprint (and its negatives); the tag flow (FP, FUND, late FUND, no hub); the virtual order (only a sell
//    crossing 33 SOL; BujUx's 14.642 buys and a two-stage exit's first leg never); expiry; the hub rotation watch; the landing-model fill
//    math, the exit rules, the fees; the tip reader; the hub file and its reload
//  * OFFLINE: the shadow over real farm tokens of the tape (testdata/dip44_farm_tape.jsonl) vs the playbook's own model
//    (testdata/dip44_farm_expect.json, ops/farm44/paper_check.py = floorsim.py on cand.pkl)
// ===================================================================================================================
use super::*;
use super::ps44_farm::*;
use super::psfund::{Chain, FSt, Kind, Link};

const USER: Pk = [0x5Au8; 32];
const S: u64 = 1_000_000_000;

fn args(extra: &[&str]) -> Vec<String> {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-size-sol", "0.4"]
        .iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    a
}
fn cfg(extra: &[&str]) -> Result<Option<Cfg>> { Cfg::from_argv(&args(extra), &arbx::presend::Params { whale_pct: 6.0, ..Default::default() }, true, 1_000_000_000) }

// ---- GOLDEN -------------------------------------------------------------------------------------------------------------

/// the dip44 additions taken out of a golden line
fn strip44(l: &str) -> Option<String> {
    let (tag, body) = l.split_at(2);
    if tag != "R " && tag != "F " { return Some(l.to_string()); }
    let mut v: serde_json::Value = serde_json::from_str(body).unwrap();
    if v["ev"] == "presend_live_farm" { return None; }
    if let Some(o) = v.as_object_mut() { o.remove("farm"); }
    if let Some(o) = v.get_mut("cfg").and_then(|c| c.as_object_mut()) { o.remove("farm"); }
    Some(format!("{tag}{v}"))
}

fn digest(extra44: &[&str], strip: bool) -> Option<(String, usize, usize)> {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    let (mut n, mut dropped) = (0usize, 0usize);
    let passes: [(u8, Vec<&str>, arbx::presend::Params, u64); 3] = [
        (1, vec![], arbx::presend::Params::default(), 7),
        (2, vec!["--presend-live-k", "8", "--presend-live-size-sol", "0.696", "--presend-live-quiet-stop", "5:2", "--presend-live-quiet-skip", "on", "--presend-live-fbots",
            "/unused-in-tests.json", "--presend-live-quiet-fol", "4.0", "--presend-live-quiet-v2-log", "--presend-live-min-age-slots", "2"],
            arbx::presend::Params { whale_pct: 6.0, tp: 0.20, ..Default::default() }, 5),
        (3, vec!["--presend-live-fee-budget-sol", "0.0005"], arbx::presend::Params::default(), 0),
    ];
    for (tag, mut extra, ps, fe) in passes {
        extra.extend_from_slice(extra44);
        let lines = dip26_tests::golden_pass(tag, &extra, ps, fe)?;
        h.update([tag]);
        for l in &lines {
            let l = if strip { match strip44(l) { Some(x) => x, None => { dropped += 1; continue } } } else { l.clone() };
            h.update(l.as_bytes()); h.update(b"\n"); n += 1;
        }
    }
    Some((h.finalize().iter().map(|b| format!("{b:02x}")).collect(), n, dropped))
}

/// no dip44 flag: dip43d's records, lines, chain work and totals byte for byte (the dip25 digest)
#[test]
fn dip44_golden_no_flags_equals_dip43d() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let Some((d, n, _)) = digest(&[], false) else { eprintln!("presend_parity.json missing: skipped"); return };
    assert!(n > 3_000, "{n}");
    assert_eq!(d, dip26_tests::DIP25_GOLDEN, "dip44 with no new flag must write dip43d's records ({n} lines)");
}

/// the farm log on (fund off: no resolver): the same decisions, sends, fees and exits (its records / fields taken out = the no-flag digest)
#[test]
fn dip44_golden_farm_log_changes_no_decision() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let Some((d0, n0, dropped0)) = digest(&[], true) else { eprintln!("presend_parity.json missing: skipped"); return };
    let (d, n, dropped) = digest(&["--presend-live-farm-log", "on"], true).unwrap();
    eprintln!("dip44 golden with the farm log: {n} lines kept ({n0} without), {dropped} farm records taken out");
    assert_eq!(dropped0, 0, "no flag: no farm record");
    assert!(dropped >= 3, "the farm log wrote its config records");
    assert_eq!((d, n), (d0, n0), "the farm log must not change a decision");
}

// ---- flags --------------------------------------------------------------------------------------------------------------

#[test]
fn dip44_flags_and_refusals() {
    let c = cfg(&[]).unwrap().unwrap();
    assert!(c.farm.is_none() && c.json().get("farm").is_none(), "no flag: off, the start record is dip43d's");
    let c = cfg(&["--presend-live-farm-log", "on"]).unwrap().unwrap();
    assert_eq!(c.farm, Some(FarmCfg { hubs: None, fund: FundMode::Off }), "without dip38's resolver the fund path is off");
    assert_eq!(c.json()["farm"]["fund"], "off");
    let c = cfg(&["--presend-live-farm-log", "on", "--presend-live-insider-log", "on", "--presend-live-farm-hubs", "/root/dip/farm_hubs.json"]).unwrap().unwrap();
    assert_eq!(c.farm, Some(FarmCfg { hubs: Some("/root/dip/farm_hubs.json".into()), fund: FundMode::Core }), "with the resolver: core by default");
    let c = cfg(&["--presend-live-farm-log", "on", "--presend-live-insider-log", "on", "--presend-live-farm-fund", "cne"]).unwrap().unwrap();
    assert_eq!(c.farm.unwrap().fund, FundMode::Cne);
    let c = cfg(&["--presend-live-farm-log", "off"]).unwrap().unwrap();
    assert!(c.farm.is_none());
    for bad in [&["--presend-live-farm-log", "yes"][..], &["--presend-live-farm-hubs", "/x.json"], &["--presend-live-farm-fund", "core"],
        &["--presend-live-farm-log", "on", "--presend-live-farm-fund", "core"], &["--presend-live-farm-log", "on", "--presend-live-insider-log", "on", "--presend-live-farm-fund", "all"],
        &["--presend-live-farm-log", "on", "--presend-live-farm-hubs"], &["--presend-live-farm-log"]] {
        assert!(cfg(bad).is_err(), "{bad:?} must be refused");
    }
    // without --presend-live every dip44 flag is refused
    for f in F44FLAGS {
        let a: Vec<String> = ["snipe_engine", "--dip", f, "on"].iter().map(|s| s.to_string()).collect();
        assert!(Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1).is_err(), "{f}");
        // the engine's flag check knows it
        assert!(ENGINE_SRC.contains(&format!("\"{f}\"")), "{f}");
    }
}

// ---- synthetic tokens ---------------------------------------------------------------------------------------------------

const MINT: Pk = [0x4Du8; 32];
const DEVU: Pk = [0xD1u8; 32];
const CREATOR: Pk = [0xC1u8; 32];
const B1: Pk = [0xB1u8; 32];
const B2: Pk = [0xB2u8; 32];
const W1: Pk = [0x71u8; 32];
const SELLER: Pk = [0xE1u8; 32];
fn hub1() -> Pk { bs58::decode(DEFAULT_HUBS[0]).into_vec().unwrap().try_into().unwrap() }

/// a constant-product curve state (pump's: 30 SOL / 1,073,000,000 tokens virtual at the start)
#[derive(Clone, Copy)]
struct Curve { vsol: u64, vtok: u64 }
impl Curve {
    fn new() -> Curve { Curve { vsol: 30 * S, vtok: 1_073_000_000_000_000 } }
    fn buy(&mut self, sol: u64) -> FTrade {
        let k = self.vsol as u128 * self.vtok as u128;
        let vs = self.vsol + sol; let vt = (k / vs as u128) as u64; let tok = self.vtok - vt;
        self.vsol = vs; self.vtok = vt;
        FTrade { mint: MINT, user: W1, buy: true, sol, tok, vsol: vs, vtok: vt }
    }
    /// a sell that leaves the curve at `to` lamports of vSOL
    fn sell_to(&mut self, to: u64) -> FTrade {
        let k = self.vsol as u128 * self.vtok as u128;
        let vt = (k / to as u128) as u64; let tok = vt - self.vtok; let sol = self.vsol - to;
        self.vsol = to; self.vtok = vt;
        FTrade { mint: MINT, user: SELLER, buy: false, sol, tok, vsol: to, vtok: vt }
    }
}

fn ftx(slot: u64, idx: u32, payer: Pk, nsig: u8, cu: Option<u64>, tip: u64, trades: Vec<FTrade>, creates: Vec<FCreate>) -> FTx {
    let mut signers = [[0u8; 32]; 4];
    signers[0] = payer;
    for k in 1..(nsig as usize).min(4) { signers[k] = [0x90 + k as u8; 32]; }
    FTx { slot, idx, t: slot * 400_000_000 + idx as u64 * 1_000, payer, signers, nsig, cu, tip, trades, creates }
}
fn empty(slot: u64) -> FTx { ftx(slot, 0, [9u8; 32], 1, None, 0, vec![], vec![]) }

/// the template's create + bundle (parts changeable): returns the farm, its records and the curve after the bundle
struct Tpl { create_cu: Option<u64>, dev: u64, creator: Pk, bundle_cu: u64, tip: u64, nb: u32, ask: bool }
impl Default for Tpl { fn default() -> Tpl { Tpl { create_cu: Some(FP_CREATE_CU), dev: FP_DEV_SOL, creator: CREATOR, bundle_cu: FP_BUNDLE_CU, tip: FP_TIP, nb: 2, ask: false } } }

fn farm() -> Farm { Farm::open(FarmCfg { hubs: None, fund: FundMode::Off }).0 }

fn launch(f: &mut Farm, t: &Tpl, out: &mut Vec<serde_json::Value>) -> Curve {
    let mut c = Curve::new();
    let mut dev = c.buy(t.dev);
    dev.user = DEVU;
    f.tx(&ftx(100, 10, DEVU, 2, t.create_cu, 0, vec![dev], vec![FCreate { mint: MINT, user: DEVU, creator: t.creator, mayhem: false, ask: t.ask }]), out);
    for k in 0..t.nb {
        let mut b = c.buy(5 * S);
        b.user = if k % 2 == 0 { B1 } else { B2 };
        let tip = if k + 1 == t.nb { t.tip } else { 0 };
        f.tx(&ftx(100, 11 + k, b.user, 1, Some(t.bundle_cu), tip, vec![b], vec![]), out);
    }
    c
}
fn stages(out: &[serde_json::Value]) -> Vec<String> { out.iter().map(|r| r["stage"].as_str().unwrap_or("").to_string()).collect() }

#[test]
fn dip44_fingerprint_and_negatives() {
    // the full template: tagged FP inside the create slot (at the tip buy)
    let (mut f, mut out) = (farm(), Vec::new());
    launch(&mut f, &Tpl::default(), &mut out);
    assert_eq!(f.tagged(&MINT), Some((true, false)));
    assert_eq!(stages(&out), ["tag", "arm"]);
    assert_eq!(out[0]["kind"], "fp");
    assert_eq!(out[0]["fp"]["bundle_cu5m"], 2);
    assert_eq!(out[0]["tag_slot"], 100);
    // core matched but the bundle part missing / wrong -> "near" at the end of the create slot, nothing followed
    for t in [Tpl { bundle_cu: 1_000_000, ..Default::default() }, Tpl { tip: 5_000_000, ..Default::default() }, Tpl { nb: 1, ..Default::default() }, Tpl { tip: 0, ..Default::default() }] {
        let (mut f, mut out) = (farm(), Vec::new());
        launch(&mut f, &t, &mut out);
        assert!(f.tagged(&MINT).is_none());
        f.tx(&empty(101), &mut out);
        assert_eq!(stages(&out), ["near"]);
        assert_eq!(f.n_toks(), 0, "a near token is not followed");
    }
    // not even core: creator == user (no fees to holders), another CU price, another dev buy -> nothing
    for t in [Tpl { creator: DEVU, ..Default::default() }, Tpl { create_cu: Some(200_000), ..Default::default() }, Tpl { create_cu: None, ..Default::default() },
        Tpl { dev: 1_000_000_000, ..Default::default() }] {
        let (mut f, mut out) = (farm(), Vec::new());
        launch(&mut f, &t, &mut out);
        f.tx(&empty(101), &mut out);
        assert!(out.is_empty(), "{out:?}");
        assert_eq!(f.n_toks(), 0);
    }
    // bundle buys by the create's own user, or in the next slot, do not count
    let (mut f, mut out) = (farm(), Vec::new());
    let mut c = launch(&mut f, &Tpl { nb: 0, ..Default::default() }, &mut out);
    let mut b = c.buy(5 * S); b.user = DEVU;
    f.tx(&ftx(100, 20, DEVU, 1, Some(FP_BUNDLE_CU), 0, vec![b], vec![]), &mut out);
    let mut b = c.buy(5 * S); b.user = B1;
    f.tx(&ftx(101, 1, B1, 1, Some(FP_BUNDLE_CU), 0, vec![b], vec![]), &mut out);
    let mut b = c.buy(5 * S); b.user = B2;
    f.tx(&ftx(101, 2, B2, 1, Some(FP_BUNDLE_CU), FP_TIP, vec![b], vec![]), &mut out);
    assert!(f.tagged(&MINT).is_none());
    assert_eq!(stages(&out), ["near"]);
    assert_eq!(out[0]["fp"]["bundle_buys"], 0);
    // the event loop's fund-ask filter
    assert!(fund_ask(FundMode::Core, &CREATOR, &DEVU, Some(FP_CREATE_CU), 0));
    assert!(fund_ask(FundMode::Core, &CREATOR, &DEVU, None, FP_DEV_SOL));
    assert!(!fund_ask(FundMode::Core, &CREATOR, &DEVU, Some(1), 1));
    assert!(!fund_ask(FundMode::Core, &DEVU, &DEVU, Some(FP_CREATE_CU), FP_DEV_SOL));
    assert!(fund_ask(FundMode::Cne, &CREATOR, &DEVU, None, 0) && !fund_ask(FundMode::Off, &CREATOR, &DEVU, Some(FP_CREATE_CU), FP_DEV_SOL));
}

fn chain(links: &[Pk]) -> Chain {
    Chain { st: FSt::Ok, n: 9, t: 0, links: links.iter().enumerate().map(|(k, a)| Link { a: *a, kind: if k + 1 == links.len() { Kind::Hub } else { Kind::Oneshot }, hops: k as u8 }).collect(), err: None }
}

/// pump the curve to `top`, then the exit dump to `to` at `slot`; trades to slot + 70 after it (a follower buy 2 slots later)
fn run_to_exit(f: &mut Farm, c: &mut Curve, out: &mut Vec<serde_json::Value>, slot: u64, to: u64) {
    let b = c.buy(3 * S);
    f.tx(&ftx(slot - 2, 5, W1, 1, None, 0, vec![b], vec![]), out);
    let x = c.sell_to(to);
    f.tx(&ftx(slot, 40, hub1(), 3, None, 0, vec![x], vec![]), out);
    let b = c.buy(S / 2);
    f.tx(&ftx(slot + 2, 3, W1, 1, None, 0, vec![b], vec![]), out);
}

#[test]
fn dip44_tag_flow_fp_fund_late_nohub() {
    // FUND before the exit: in time; the exit / fill / close records follow
    let (mut f, mut out) = (farm(), Vec::new());
    let mut c = launch(&mut f, &Tpl { creator: DEVU, ask: true, ..Default::default() }, &mut out);
    f.tx(&empty(101), &mut out);
    assert_eq!(f.n_toks(), 1, "followed while its chain is asked");
    f.fund(&DEVU, Some(&chain(&[[0x33u8; 32], hub1()])), 101 * 400_000_000 + 5, &mut out);
    assert_eq!(f.tagged(&MINT), Some((false, true)));
    run_to_exit(&mut f, &mut c, &mut out, 130, 31 * S);
    f.tx(&empty(200), &mut out);
    let st = stages(&out);
    assert_eq!(st, ["fund", "tag", "arm", "exit", "fill", "close"], "{out:#?}");
    assert_eq!(out[0]["hop"], 2);
    assert_eq!(out[3]["in_time"], true);
    assert_eq!(out[3]["hub_paid"], true);
    assert_eq!(out[3]["arm_slots"], 29);
    assert_eq!(out[5]["kind"], "fund");
    assert_eq!(f.n_toks(), 0, "closed and dropped");
    // FUND after the exit: the held records go out marked late; nothing armed
    let (mut f, mut out) = (farm(), Vec::new());
    let mut c = launch(&mut f, &Tpl { creator: DEVU, ask: true, ..Default::default() }, &mut out);
    run_to_exit(&mut f, &mut c, &mut out, 130, 31 * S);
    f.tx(&empty(200), &mut out);
    assert!(out.is_empty(), "nothing written before the tag: {out:?}");
    f.fund(&DEVU, Some(&chain(&[hub1()])), 300 * 400_000_000, &mut out);
    assert_eq!(stages(&out), ["fund", "tag", "exit", "fill", "close"]);
    assert_eq!(out[1]["after_exit"], true);
    for r in &out[2..] { assert_eq!(r["late"], true); assert_eq!(r["tag_lag_slots"], 70); }
    assert_eq!(out[2]["in_time"], false);
    assert_eq!(out[4]["arm_slots"], 0);
    assert_eq!(f.st.tags_late.load(Ordering::Relaxed), 1);
    assert_eq!(f.st.pnl_k20.load(Ordering::Relaxed), 0, "a late tag's P&L is not counted in time");
    // no hub in the chain: dropped silently (no tag)
    let (mut f, mut out) = (farm(), Vec::new());
    launch(&mut f, &Tpl { creator: DEVU, ask: true, ..Default::default() }, &mut out);
    f.tx(&empty(101), &mut out);
    f.fund(&DEVU, Some(&chain(&[[0x33u8; 32], [0x34u8; 32]])), 0, &mut out);
    assert_eq!(stages(&out), ["fund"]);
    assert!(out[0]["hub"].is_null());
    f.tx(&empty(102), &mut out);
    assert_eq!(f.n_toks(), 0);
    // FP + FUND: one tag, kind fp+fund at the close
    let (mut f, mut out) = (farm(), Vec::new());
    let mut c = launch(&mut f, &Tpl { ask: true, ..Default::default() }, &mut out);
    f.fund(&DEVU, Some(&chain(&[hub1()])), 0, &mut out);
    run_to_exit(&mut f, &mut c, &mut out, 130, 31 * S);
    f.tx(&empty(200), &mut out);
    assert_eq!(stages(&out), ["tag", "arm", "fund", "exit", "fill", "close"]);
    assert_eq!(out.last().unwrap()["kind"], "fp+fund");
}

#[test]
fn dip44_virtual_order_only_on_a_sell_crossing_33() {
    let (mut f, mut out) = (farm(), Vec::new());
    let mut c = launch(&mut f, &Tpl::default(), &mut out);
    assert!(c.vsol > 40 * S);
    // BujUx: buys exactly 14.642469135 SOL, sells 1 slot later (the curve stays far above 33)
    let mut b = c.buy(BUJUX_SOL); b.user = [0x7Eu8; 32];
    f.tx(&ftx(120, 4, b.user, 1, None, 0, vec![b], vec![]), &mut out);
    let s = c.sell_to(c.vsol - BUJUX_SOL + 100_000_000);
    f.tx(&ftx(121, 4, [0x7Eu8; 32], 1, None, 0, vec![s], vec![]), &mut out);
    // a two-stage exit: the first leg leaves 34 SOL (no trigger), a buy, the second leg to 31 (the trigger)
    let s1 = c.sell_to(34 * S);
    f.tx(&ftx(125, 7, hub1(), 3, None, 0, vec![s1], vec![]), &mut out);
    assert!(f.exit_of(&MINT).is_none(), "the first leg stays above 33");
    let b = c.buy(S);
    f.tx(&ftx(126, 2, W1, 1, None, 0, vec![b], vec![]), &mut out);
    assert!(f.exit_of(&MINT).is_none(), "a buy never triggers");
    let s2 = c.sell_to(31 * S);
    f.tx(&ftx(127, 9, hub1(), 3, None, 0, vec![s2], vec![]), &mut out);
    assert_eq!(f.exit_of(&MINT), Some((127, 9)));
    let e = out.iter().find(|r| r["stage"] == "exit").unwrap();
    assert_eq!(e["bujux"], 1);
    assert_eq!(e["vpre"].as_u64().unwrap(), 35 * S);
    assert_eq!(e["x15"], e["tok"].as_u64().unwrap() >= EXIT_TOK);
    // exactly 33 SOL triggers; one lamport above does not
    let (mut f, mut out) = (farm(), Vec::new());
    let mut c = launch(&mut f, &Tpl::default(), &mut out);
    let s = c.sell_to(LIMIT_VSOL + 1);
    f.tx(&ftx(110, 1, hub1(), 2, None, 0, vec![s], vec![]), &mut out);
    assert!(f.exit_of(&MINT).is_none());
    let b = c.buy(2 * S);
    f.tx(&ftx(111, 1, W1, 1, None, 0, vec![b], vec![]), &mut out);
    let s = c.sell_to(LIMIT_VSOL);
    f.tx(&ftx(112, 1, hub1(), 2, None, 0, vec![s], vec![]), &mut out);
    assert_eq!(f.exit_of(&MINT), Some((112, 1)));
}

#[test]
fn dip44_expiry_and_hub_watch() {
    // tagged, no exit within ARM_MAX_SLOTS: expire (arm cost 1,500 slots)
    let (mut f, mut out) = (farm(), Vec::new());
    launch(&mut f, &Tpl::default(), &mut out);
    f.tx(&empty(100 + ARM_MAX_SLOTS), &mut out);
    assert_eq!(f.n_toks(), 1);
    f.tx(&empty(101 + ARM_MAX_SLOTS), &mut out);
    assert_eq!(stages(&out), ["tag", "arm", "expire"]);
    assert_eq!(out[2]["arm_slots"], ARM_MAX_SLOTS);
    assert!((out[2]["arm_cost"].as_f64().unwrap() - 0.14355).abs() < 1e-9);
    assert_eq!(f.n_toks(), 0);
    // the hub rotation watch: a multi-signer >= 15% sell on an FP token paid by a non-hub -> one hub_cand
    let new_hub: Pk = [0x4Eu8; 32];
    let (mut f, mut out) = (farm(), Vec::new());
    let mut c = launch(&mut f, &Tpl::default(), &mut out);
    let x = c.sell_to(31 * S);
    assert!(x.tok >= EXIT_TOK);
    f.tx(&ftx(130, 4, new_hub, 3, None, 0, vec![x], vec![]), &mut out);
    let h: Vec<_> = out.iter().filter(|r| r["stage"] == "hub_cand").collect();
    assert_eq!(h.len(), 1);
    assert_eq!(h[0]["payer"], b58(&new_hub));
    assert_eq!(h[0]["nsig"], 3);
    assert!(!f.hubs.contains(&new_hub), "never added");
    let e = out.iter().find(|r| r["stage"] == "exit").unwrap();
    assert_eq!(e["hub_paid"], false);
    // a hub-paid exit or a single-signer sell: no candidate
    for (payer, nsig) in [(hub1(), 3u8), (new_hub, 1u8)] {
        let (mut f, mut out) = (farm(), Vec::new());
        let mut c = launch(&mut f, &Tpl::default(), &mut out);
        let x = c.sell_to(31 * S);
        f.tx(&ftx(130, 4, payer, nsig, None, 0, vec![x], vec![]), &mut out);
        assert!(!out.iter().any(|r| r["stage"] == "hub_cand"));
    }
}

// ---- the paper model ----------------------------------------------------------------------------------------------------

fn ft(s: u64, i: u32, vsol: u64, vtok: u64, buy: bool) -> FT { FT { s, i, j: 0, buy, sol: 0, tok: 0, vsol, vtok, user: W1 } }

#[test]
fn dip44_landing_fill_math_and_fees() {
    // the exit at (1000, 50) to 31 SOL; a buy at (1000, 60) back to 34 SOL; (1000, 80) a sell to 32; next slot (1001, 5) a buy to 36
    let k = 30.0 * 1.073e15;
    let vt = |s: f64| (k / s) as u64;
    let tr = vec![ft(990, 1, 40 * S, vt(40.0), true), ft(1000, 50, 31 * S, vt(31.0), false), ft(1000, 60, 34 * S, vt(34.0), true),
        ft(1000, 80, 32 * S, vt(32.0), false), ft(1001, 5, 36 * S, vt(36.0), true)];
    // k1 / k5 sit before (1000, 60): after the exit (31 SOL) -> fill; k20 before (1000, 70): after the 34 SOL buy -> no fill; k50 after the
    // 32 SOL sell -> fill; end of slot = 32 -> fill; next slot's end = 36 -> no fill
    let fill = |m: Model| eval(&tr, 1000, 50, m, 1.0).fill;
    assert!(fill(Model::K(1)) && fill(Model::K(5)) && !fill(Model::K(20)) && fill(Model::K(50)) && fill(Model::Eos) && !fill(Model::Ns));
    assert_eq!(Model::K(20).entry(&tr, 1000, 50), Some(2));
    assert_eq!(Model::K(10).entry(&tr, 1000, 50), Some(1));
    assert_eq!(Model::Eos.entry(&tr, 1000, 50), Some(3));
    assert_eq!(Model::Ns.entry(&tr, 1000, 50), Some(4));
    assert_eq!(Model::Draw(1, 68).entry(&tr, 1000, 50), Some(4));
    // a missed fill costs its try
    assert_eq!(eval(&tr, 1000, 50, Model::K(20), 1.0).pnl, [-PRE_TX; 3]);
    // our tokens: the constant product at 31 SOL; selling them back at once with our SOL in returns x (no fee in val)
    let t = tr[1];
    let q = q_of(&t, 1.0);
    let want = vt(31.0) as f64 - (31.0 * vt(31.0) as f64) / 32.0;
    assert!((q - want).abs() < 1e-3, "{q} {want}");
    assert!((val(&t, 1.0, q) - 1.0).abs() < 1e-9);
    // the fees: 1.25% each way, pre-sent buy 0.000111, sell 0.0018
    assert!((pnl(1.0, 1.0) - (0.9875 - 1.0125 - 0.000111 - 0.0018)).abs() < 1e-12);
    assert!((pnl(1.2, 0.5) - (1.2 * 0.9875 - 0.5 * 1.0125 - 0.000111 - 0.0018)).abs() < 1e-12);
    // paper = mean over the 20 draws: d0_2..d0_214 all after the 31 / 34 / 32 trades as indexed, d1_68 the next slot's end
    let (fr, _) = eval_paper(&tr, 1000, 50, 1.0);
    let n = DRAWS.iter().filter(|d| eval(&tr, 1000, 50, Model::Draw(d.0, d.1), 1.0).fill).count();
    assert!((fr - n as f64 / 20.0).abs() < 1e-12);
    assert_eq!(n, 11, "d0_2..d0_10 sit before the 34 SOL buy (5), d0_35..d0_214 after the 32 SOL sell (6); d0_11..d0_30 and d1_68 do not fill");
}

#[test]
fn dip44_exit_rules() {
    let k = 30.0 * 1.073e15;
    let vt = |s: f64| (k / s) as u64;
    // entry at 31 SOL (slot 1000); +25% curve at slot 1010 (the TP decision), sold at the end of slot 1011
    let mut tr = vec![ft(1000, 50, 31 * S, vt(31.0), false)];
    for s in 1001..=1070u64 {
        let v = if s == 1010 { 45.0 } else if s == 1011 { 44.0 } else { 31.5 };
        tr.push(ft(s, 1, (v * 1e9) as u64, vt(v), true));
    }
    let q = q_of(&tr[0], 1.0);
    let (g, h) = exit_gross(&tr, 0, 1.0, q, true, 0);
    assert_eq!(h, 11, "decided in slot 1010, sold at the end of 1011");
    assert!((g - val(&tr[11], 1.0, q)).abs() < 1e-12);
    let (g6, h6) = exit_gross(&tr, 0, 1.0, q, false, 6);
    assert_eq!(h6, 6);
    assert!((g6 - val(&tr[6], 1.0, q)).abs() < 1e-12);
    // never +20%: the 60-slot timer (decision at entry + 59, sold at the end of + 60)
    let flat: Vec<FT> = tr.iter().map(|t| if t.s == 1010 || t.s == 1011 { ft(t.s, t.i, (31.5e9) as u64, vt(31.5), true) } else { *t }).collect();
    let (g, h) = exit_gross(&flat, 0, 1.0, q, true, 0);
    assert_eq!(h, 60);
    assert!((g - val(&flat[60], 1.0, q)).abs() < 1e-12);
    // the TP threshold is net of both fees: +20% on the net mark
    let r = eval(&tr, 1000, 50, Model::K(1), 1.0);
    assert!(r.fill && r.tp_hold == 11 && r.pnl[0] > 0.2);
}

#[test]
fn dip44_tip_reader_and_hub_file() {
    let tips: FxHashSet<Pk> = send::tip_owner_names().into_keys().collect();
    let jito: Pk = bs58::decode("96gYZGLnJYVFmbjzopPSU6QiEV5fGqZNyN9nmNhvrZU5").into_vec().unwrap().try_into().unwrap();
    assert!(tips.contains(&jito));
    let mut data = vec![2u8, 0, 0, 0]; data.extend_from_slice(&FP_TIP.to_le_bytes());
    let tx = arbx::tx::Tx { keys: vec![B1, [0u8; 32], jito, W1], ixs: vec![arbx::tx::Ix { program: 1, accounts: vec![0, 2], data: data.clone() },
        arbx::tx::Ix { program: 1, accounts: vec![0, 3], data }], num_signers: 1, ..Default::default() };
    assert_eq!(tip_in(&tx, &tips), FP_TIP, "only the transfer to a tip account");
    // the hub file: a list, or hubs + harvesters; bad files refused
    let (h, v) = hubs_parse(br#"["5aK4YKjsfpAKtQUawVWCQorARqYjHNT5dNDCuuxiMuwQ"]"#).unwrap();
    assert_eq!((h.len(), v.len()), (1, 0));
    let (h, v) = hubs_parse(br#"{"hubs": ["5aK4YKjsfpAKtQUawVWCQorARqYjHNT5dNDCuuxiMuwQ", "5DqGiPZRnRNKRgy3zhCY12KC14nNRdiUmwCEr23tDDh3"], "harvesters": ["GG5ATPW7bxGm5y4aGa2uWWZV1JvjETiM2Rabc2fT8Y7f"]}"#).unwrap();
    assert_eq!((h.len(), v.len()), (2, 1));
    for bad in [&b"[]"[..], b"{}", b"[\"xx\"]", b"nope", b"{\"hubs\": 3}"] { assert!(hubs_parse(bad).is_err()); }
    // hot reload: a good change replaces the lists, a bad one keeps them (a record each)
    let p = std::env::temp_dir().join(format!("dip44_hubs_{}.json", std::process::id()));
    std::fs::write(&p, format!("[\"{}\"]", DEFAULT_HUBS[0])).unwrap();
    let (mut f, err) = Farm::open(FarmCfg { hubs: Some(p.display().to_string()), fund: FundMode::Off });
    assert!(err.is_none());
    assert_eq!(f.hubs.len(), 1);
    let mut out = Vec::new();
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&p, format!("{{\"hubs\": [\"{}\", \"{}\"], \"harvesters\": [\"{}\"]}}", DEFAULT_HUBS[1], DEFAULT_HUBS[2], DEFAULT_HUBS[0])).unwrap();
    let t = std::time::SystemTime::now() + Duration::from_secs(5);
    let _ = std::fs::File::options().write(true).open(&p).and_then(|fh| fh.set_modified(t));
    f.hub_check(true, &mut out);
    assert_eq!((f.hubs.len(), f.harv.len()), (2, 1));
    assert!(!f.hubs.contains(&hub1()));
    assert_eq!(out[0]["ok"], true);
    std::fs::write(&p, "garbage").unwrap();
    let _ = std::fs::File::options().write(true).open(&p).and_then(|fh| fh.set_modified(t + Duration::from_secs(5)));
    f.hub_check(true, &mut out);
    assert_eq!(f.hubs.len(), 2, "a bad file keeps the old lists");
    assert_eq!(out[1]["ok"], false);
    // a missing file at the start: the built-in hubs and an error note
    let _ = std::fs::remove_file(&p);
    let (f, err) = Farm::open(FarmCfg { hubs: Some(p.display().to_string()), fund: FundMode::Off });
    assert!(err.is_some() && f.hubs.len() == 3);
}

// ---- OFFLINE: real farm tokens vs the playbook's model --------------------------------------------------------------------

/// the tape fixture -> the shadow (inline) as the event loop would hand it the txs; `fund`: every create asked and answered with a hub1
/// chain right after its create tx (else FP only). -> the close records by mint
fn replay(fund: bool) -> Option<(FxHashMap<String, serde_json::Value>, Vec<serde_json::Value>)> {
    let root = env!("CARGO_MANIFEST_DIR");
    let tape = std::fs::read_to_string(format!("{root}/testdata/dip44_farm_tape.jsonl")).ok()?;
    let pk = |s: &str| -> Pk { bs58::decode(s).into_vec().unwrap().try_into().unwrap() };
    use base64::Engine as _;
    let (mut f, _) = Farm::open(FarmCfg { hubs: None, fund: if fund { FundMode::Cne } else { FundMode::Off } });
    let mut out = Vec::new();
    let mut last = 0;
    for l in tape.lines() {
        let r: serde_json::Value = serde_json::from_str(l).unwrap();
        let (s, i) = (r["s"].as_u64().unwrap(), r["i"].as_u64().unwrap() as u32);
        let signers: Vec<Pk> = r["signers"].as_array().unwrap().iter().map(|x| pk(x.as_str().unwrap())).collect();
        let (mut trades, mut creates) = (Vec::new(), Vec::new());
        for e in r["ev"].as_array().unwrap() {
            // as the study's extract.py: an event that does not decode as is (a truncated one) is skipped
            let Ok(b) = base64::engine::general_purpose::STANDARD.decode(e.as_str().unwrap()) else { continue };
            if let Some(t) = arbx::dip::trade_event_raw(&b) { trades.push(FTrade { mint: t.mint, user: t.user, buy: t.buy, sol: t.sol, tok: t.tok, vsol: t.vsol, vtok: t.vtok }); }
            else if let Some(c) = arbx::dip::create_event_raw(&b) { creates.push(FCreate { mint: c.mint, user: c.user, creator: c.creator, mayhem: false, ask: fund }); }
        }
        let tip: u64 = r["tips"].as_array().unwrap().iter().map(|x| x[1].as_u64().unwrap_or(0)).sum();
        let mut sg = [[0u8; 32]; 4];
        for (k, x) in signers.iter().take(4).enumerate() { sg[k] = *x; }
        let payer = signers[0];
        let x = FTx { slot: s, idx: i, t: s * 400_000_000 + i as u64 * 1_000, payer, signers: sg, nsig: signers.len() as u8, cu: r["cup"].as_u64(), tip, trades, creates: creates.clone() };
        f.tx(&x, &mut out);
        if fund { for c in &creates { for w in [payer, c.user] { f.fund(&w, Some(&chain(&[hub1()])), x.t, &mut out); } } }
        last = s;
    }
    f.tx(&empty(last + 200), &mut out);
    let closes = out.iter().filter(|r| r["stage"] == "close").map(|r| (r["mint"].as_str().unwrap().to_string(), r.clone())).collect();
    Some((closes, out))
}

/// the shadow's P&L per real farm token = the playbook's own model (floorsim.py) on the same token: the paper (20 measured draws) and every
/// landing model at 0.25 / 0.5 / 1.0 SOL, rules +20% / hold 6 / hold 20; the paper itself = the study's floor_x*.parquet rows
#[test]
fn dip44_replay_matches_paper() {
    let root = env!("CARGO_MANIFEST_DIR");
    let Ok(ex) = std::fs::read_to_string(format!("{root}/testdata/dip44_farm_expect.json")) else { eprintln!("dip44_farm_expect.json missing: skipped"); return };
    let ex: serde_json::Value = serde_json::from_str(&ex).unwrap();
    let Some((cl, out)) = replay(true) else { eprintln!("dip44_farm_tape.jsonl missing: skipped"); return };
    let (fp_cl, fp_out) = replay(false).unwrap();
    let mut worst = 0.0f64;
    let mut n = 0;
    eprintln!("mint      tag    exit age  pct  | paper 1.0 tp   shadow      study   | k20 1.0 tp  shadow     | fill k1 k5 k20 k50 k100 eos ns");
    for (m, e) in ex.as_object().unwrap() {
        let c = cl.get(m).unwrap_or_else(|| panic!("{m}: no close record"));
        assert_eq!((c["slot"].as_u64().unwrap(), c["idx"].as_u64().unwrap()), (e["x_s"].as_u64().unwrap(), e["x_i"].as_u64().unwrap()), "{m}: the exit is the study's");
        for x in ["0.25", "0.5", "1.0"] {
            for r in ["tp", "h6", "h20"] {
                let d = (c["paper"][x][r].as_f64().unwrap() - e["paper"][x][r].as_f64().unwrap()).abs();
                worst = worst.max(d);
                assert!(d < 2e-6, "{m} paper {x} {r}: {} vs {}", c["paper"][x][r], e["paper"][x][r]);
                assert!((e["paper"][x][r].as_f64().unwrap() - e["paper"][x]["study"][r].as_f64().unwrap()).abs() < 1e-9, "{m}: the expectation is the study's own number");
            }
            assert!((c["paper"][x]["fill"].as_f64().unwrap() - e["paper"][x]["fill"].as_f64().unwrap()).abs() < 1e-9);
            for (md, v) in e["models"].as_object().unwrap() {
                assert_eq!(c["pnl"][md][x]["fill"], v[x]["fill"], "{m} {md} {x} fill");
                for r in ["tp", "h6", "h20"] {
                    let d = (c["pnl"][md][x][r].as_f64().unwrap() - v[x][r].as_f64().unwrap()).abs();
                    worst = worst.max(d);
                    assert!(d < 2e-6, "{m} {md} {x} {r}: {} vs {}", c["pnl"][md][x][r], v[x][r]);
                }
                n += 1;
            }
        }
        let xr = out.iter().find(|r| r["stage"] == "exit" && r["mint"] == m.as_str()).unwrap();
        let fills: Vec<&str> = ["k1", "k5", "k20", "k50", "k100", "eos", "ns"].iter().map(|k| if c["pnl"][k]["1.0"]["fill"] == true { "Y" } else { "-" }).collect();
        eprintln!("{} {:6} {:>4} {:>5.1} | {:+.5} {:+.5} {:+.5} | {:+.5} {:+.5} | {}", &m[..8], if fp_cl.contains_key(m) { "fp" } else { "fund" }, xr["age"], xr["pct"].as_f64().unwrap(),
            e["paper"]["1.0"]["tp"].as_f64().unwrap(), c["paper"]["1.0"]["tp"].as_f64().unwrap(), e["paper"]["1.0"]["study"]["tp"].as_f64().unwrap(),
            e["models"]["k20"]["1.0"]["tp"].as_f64().unwrap(), c["pnl"]["k20"]["1.0"]["tp"].as_f64().unwrap(), fills.join(" "));
    }
    eprintln!("{} tokens, {n} model x size cells; worst |shadow - floorsim| = {worst:.2e} SOL", ex.as_object().unwrap().len());
    // FP alone: the template tokens (core + bundle) tag, the others need the FUND path
    let fp_tags = fp_out.iter().filter(|r| r["stage"] == "tag").count();
    let near = fp_out.iter().filter(|r| r["stage"] == "near").count();
    eprintln!("FP only: {fp_tags} of {} tagged at create, {near} near (core matched, bundle part not)", ex.as_object().unwrap().len());
    assert!(fp_tags >= 5, "{fp_tags}");
    for (m, c) in &fp_cl { assert_eq!(c["in_time"], true, "{m}: an FP tag is in time"); assert_eq!(c["pnl"], cl[m]["pnl"], "{m}: the P&L does not depend on the tag path"); }
}
