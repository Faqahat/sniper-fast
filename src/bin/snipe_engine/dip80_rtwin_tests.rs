// =====================================================================================================================
// dip80 tests: THE REACTIVE LWR3 TWIN LANDING TEST (rtwinctl.rs: keys / pure rules; rtwin.rs: the engine side).
//  * the keys: every one parsed, every bad value refused (a "-ps" lane never), absent = silent (no record, no line, no run_end part),
//    "live" HELD at the first read, refused in a run that does not send, a stop goes back to log HELD
//  * the pure rules: the cell draw (70 / 15 / 15), the coin flip, B-fee's CU price from its total, the quote / min_out at 15 %, B-lanes' table
//    per leader client (the next leader's union, "other", rtwin_drop), the recipes, the gate (every reason, the loss cap's reservation, the
//    balance check), the stops (hard stop on spend / balance, stop-and-read at 60 pairs), the hour window, the lane gap / yield rule
//  * the budget file round trip, the keypair file rule (0600, 64 bytes, its public half)
//  * THE TWINS' BYTES: on the test's OWN wallet (never the trading one), each twin on its own nonce (every variant of a twin the same nonce),
//    A at CU limit 100k / price 5M, B-fee at 20M (total 2.005M), B-lanes = A + the client's test lanes (the untipped copy joins the tipless
//    variant: same nonce), min_out = quote x 0.85, every tip its lane's own (never raised), helius-swqos left out
//  * a pair's life: landings (feed / failed side channel), who landed first, spill, own-twin signature, the round trip into the budget file,
//    the hard stop
// =====================================================================================================================
use super::rtwin::*;
use super::rtwinctl::*;
use super::pslive::ps55_mh1::Kv;
use arbx::tx::Pk;
use ed25519_dalek::SigningKey;
use std::collections::VecDeque;
use std::sync::Arc;

const SOL: u64 = 1_000_000_000;

#[test]
fn dip80_ctl_parse_every_key() {
    let all = br#"{"rtwin": "log", "rtwin_size": 0.01, "rtwin_slippage": 0.15, "rtwin_cells": {"L": 70, "F": 15, "P": 15},
        "rtwin_lanes": {"JitoLabs": ["jito-tx-tt", "astralane-tt"], "other": ["astralane-tt"]}, "rtwin_drop": ["helius-swqos"], "rtwin_cu_limit": 100000,
        "rtwin_cu_price": 5000000, "rtwin_fee_total": 2005000, "rtwin_max_per_hour": 20, "rtwin_stop_pairs": 60, "rtwin_loss_cap": 0.4, "rtwin_max_open": 1,
        "rtwin_lane_gap_ms": 1000, "rtwin_yield": {"astralane-tt": "astralane-ps"}, "rtwin_yield_room": 2, "rtwin_exit": 1, "rtwin_wallet": "/w.json",
        "rtwin_nonces": "/n.txt", "rtwin_budget": "/b.json"}"#;
    let c = ctl_parse(all, SOL).unwrap();
    assert!(c.errs.is_empty(), "{:?}", c.errs);
    assert!(c.any);
    assert_eq!(c.mode, Kv::Val(Mode::Log));
    assert_eq!(c.size, Kv::Val(10_000_000));
    assert_eq!(c.cells, Kv::Val([70, 15, 15]));
    assert_eq!(c.loss, Kv::Val(400_000_000));
    assert_eq!(c.fee, Kv::Val(2_005_000));
    assert!(matches!(&c.lanes, Kv::Val(m) if m["JitoLabs"] == ["jito-tx-tt", "astralane-tt"]));
    assert!(matches!(&c.yld, Kv::Val(m) if m["astralane-tt"] == "astralane-ps"));
    for (k, v) in [("rtwin", "\"probe\""), ("rtwin_size", "0.06"), ("rtwin_size", "0"), ("rtwin_slippage", "0.6"), ("rtwin_cells", r#"{"L": 0, "F": 0, "P": 0}"#),
        ("rtwin_cells", r#"{"X": 1}"#), ("rtwin_lanes", r#"{"JitoLabs": ["astralane-ps"]}"#), ("rtwin_lanes", r#"{"JitoLabs": ["speedlanding-ps"]}"#), ("rtwin_lanes", "{}"),
        ("rtwin_lanes", r#"{"JitoLabs": ["a b"]}"#), ("rtwin_drop", "\"helius\""), ("rtwin_cu_limit", "1000"), ("rtwin_cu_price", "100000001"), ("rtwin_fee_total", "100"),
        ("rtwin_max_per_hour", "61"), ("rtwin_stop_pairs", "0"), ("rtwin_loss_cap", "3"), ("rtwin_max_open", "5"), ("rtwin_lane_gap_ms", "100"),
        ("rtwin_yield", r#"{"speedlanding-ps": "x"}"#), ("rtwin_yield_room", "0"), ("rtwin_exit", "9"), ("rtwin_wallet", "\"\""), ("rtwin_nonces", "7"), ("rtwin_budget", "\" \"")] {
        let c = ctl_parse(format!("{{\"{k}\": {v}}}").as_bytes(), SOL).unwrap();
        assert!(c.errs.iter().any(|(x, _)| *x == k), "{k}: {v} must be refused ({:?})", c.errs);
        assert!(c.any);
    }
    // a twin above --max-sol
    assert!(ctl_parse(br#"{"rtwin_size": 0.02}"#, 10_000_000).unwrap().errs.iter().any(|(k, _)| *k == K_SIZE));
    // another arm's keys only: not used
    assert!(!ctl_parse(br#"{"lwr3": "log", "lr1": "probe", "crowdexit2": "log"}"#, SOL).unwrap().any);
    assert_eq!(KEYS.len(), 20);
    assert!(KEYS.iter().all(|k| k.starts_with("rtwin")));
}

#[test]
fn dip80_absent_is_silent_live_held_refused_and_stops() {
    let mu = [9u8; 32];
    let mut r = Rtwin::new(true, SOL, mu, None);
    // no rtwin key: nothing (no record, no line, no run_end part)
    assert!(r.c.apply(ctl_parse(b"{}", SOL), "ctl").is_empty());
    assert!(r.c.apply(ctl_parse(br#"{"lwr3": "log", "lr1": "probe"}"#, SOL), "ctl").is_empty());
    assert_eq!(r.c.mode, Mode::Off);
    assert!(!r.c.used && !r.on());
    assert_eq!(r.line(), "");
    assert!(r.json().is_none());
    // "off" with every other key: used (the run_end shows it), off
    let o = r.c.apply(ctl_parse(br#"{"rtwin": "off", "rtwin_size": 0.02}"#, SOL), "ctl");
    assert!(r.c.used && !r.on());
    assert!(o.iter().all(|x| x.rec["dip80"]["rtwin"].is_null()), "the mode did not change");
    // a fresh run with "live" in the file: HELD at log
    let mut r = Rtwin::new(true, SOL, mu, None);
    let o = r.c.apply(ctl_parse(br#"{"rtwin": "live"}"#, SOL), "ctl");
    assert_eq!(r.c.mode, Mode::Log);
    assert!(r.c.held);
    assert!(o.iter().any(|x| x.rec["err"] == "held" && x.rec["dip80"] == true && x.rec["kept"] == "log"), "{:?}", o.iter().map(|x| x.rec.to_string()).collect::<Vec<_>>());
    assert!(o.iter().any(|x| x.rec["ok"] == true && x.rec["dip80"]["rtwin"] == "log" && x.rec["was"]["dip80"]["rtwin"] == "off"));
    assert!(r.line().starts_with(" | RTWIN LOG (live HELD)"), "{}", r.line());
    r.c.apply(ctl_parse(br#"{"rtwin": "live"}"#, SOL), "ctl");
    assert_eq!(r.c.mode, Mode::Log, "still held");
    r.c.apply(ctl_parse(br#"{"rtwin": "log"}"#, SOL), "ctl");
    assert!(!r.c.held);
    let o = r.c.apply(ctl_parse(br#"{"rtwin": "live"}"#, SOL), "ctl");
    assert_eq!(r.c.mode, Mode::Live);
    assert!(o.iter().any(|x| x.line.contains("RTWIN LIVE")));
    assert!(r.line().contains("(waiting: wallet"), "no wallet loaded: live waits: {}", r.line());
    // a bad mode: the old stays
    let o = r.c.apply(ctl_parse(br#"{"rtwin": "probe"}"#, SOL), "ctl");
    assert_eq!(r.c.mode, Mode::Live);
    assert!(o.iter().any(|x| x.rec["ok"] == false && x.rec["key"] == K_MODE));
    // B-fee cheaper than A: refused whole (the three fee keys stay)
    let o = r.c.apply(ctl_parse(br#"{"rtwin": "live", "rtwin_fee_total": 100000}"#, SOL), "ctl");
    assert_eq!(r.c.k.fee_total, FEE_DEF);
    assert!(o.iter().any(|x| x.rec["key"] == K_FEE && x.rec["ok"] == false));
    // a fee total whose CU price is above the reactive ceiling at a small CU limit: refused
    let o = r.c.apply(ctl_parse(br#"{"rtwin": "live", "rtwin_cu_limit": 20000, "rtwin_cu_price": 0, "rtwin_fee_total": 20000000}"#, SOL), "ctl");
    assert!(o.iter().any(|x| x.rec["key"] == K_FEE && x.rec["ok"] == false));
    assert_eq!((r.c.k.cu_limit, r.c.k.cu_price, r.c.k.fee_total), (CUL_DEF, CUP_DEF, FEE_DEF));
    // run_end
    let j = r.json().unwrap();
    assert_eq!(j["mode"], "live");
    assert_eq!(j["keys"]["rtwin_cells"]["L"], 70);
    assert_eq!(j["keys"]["rtwin_loss_cap"], 0.4);
    // a stop: back to log HELD, its records and Telegram alert
    let o = r.c.stop("loss_cap", "x".into(), serde_json::json!({}));
    assert_eq!((r.c.mode, r.c.held, r.c.latch), (Mode::Log, true, Some("loss_cap")));
    assert!(o[0].alert.is_some() && o[0].rec["ev"] == "rtwin_stop" && o[1].rec["dip80"]["rtwin"] == "log" && o[1].rec["was"]["dip80"]["rtwin"] == "live");
    assert!(r.c.stop("loss_cap", "x".into(), serde_json::json!({})).is_empty(), "no second stop in log");
    r.c.apply(ctl_parse(br#"{"rtwin": "live"}"#, SOL), "ctl");
    assert_eq!(r.c.mode, Mode::Log, "a stop holds \"live\" until \"log\" is written");
    r.c.apply(ctl_parse(br#"{"rtwin": "log"}"#, SOL), "ctl");
    r.c.apply(ctl_parse(br#"{"rtwin": "live"}"#, SOL), "ctl");
    assert_eq!((r.c.mode, r.c.latch), (Mode::Live, None));
    // a run that does not send: live refused (log)
    let mut r2 = Rtwin::new(false, u64::MAX, mu, None);
    r2.c.apply(ctl_parse(br#"{"rtwin": "log"}"#, SOL), "ctl");
    let o = r2.c.apply(ctl_parse(br#"{"rtwin": "live"}"#, SOL), "ctl");
    assert_eq!(r2.c.mode, Mode::Log);
    assert!(o.iter().any(|x| x.rec["ok"] == false && x.rec["kept"] == "log" && x.rec["key"] == K_MODE));
}

#[test]
fn dip80_cells_fees_quote_lanes_recipes() {
    let w = [70u32, 15, 15];
    let mut n = std::collections::BTreeMap::new();
    for r in 0..100u64 { *n.entry(cell_draw(r, w)).or_insert(0) += 1; }
    assert_eq!((n[&Cell::L], n[&Cell::F], n[&Cell::P]), (70, 15, 15), "exact shares over one cycle");
    let mut m = std::collections::BTreeMap::new();
    for i in 0..100_000u64 { *m.entry(cell_draw(mix(i), w)).or_insert(0u32) += 1; }
    assert!((69_000..71_000).contains(&m[&Cell::L]) && (14_300..15_700).contains(&m[&Cell::F]) && (14_300..15_700).contains(&m[&Cell::P]), "{m:?}");
    let ones = (0..100_000u64).filter(|i| mix(mix(*i)) & 1 == 1).count();
    assert!((49_000..51_000).contains(&ones), "the coin flip: {ones}");
    assert_eq!(cell_draw(5, [0, 0, 1]), Cell::P);
    assert_eq!(cell_draw(5, [1, 0, 0]), Cell::L);
    assert_eq!(cell_draw(5, [0, 3, 0]), Cell::F);
    // B-fee's price from its TOTAL (2.005M at limit 100k = 20M micro-lamports); A's total 505k
    assert_eq!(fee_price(2_005_000, 100_000), 20_000_000);
    assert_eq!(total_fee(100_000, 5_000_000), 505_000);
    assert_eq!(total_fee(100_000, fee_price(2_005_000, 100_000)), 2_005_000);
    assert!(total_fee(130_000, fee_price(2_005_000, 130_000)) <= 2_005_000, "rounded down: never above the total");
    // the quote / min_out at 15 %
    let (q, mo) = quote_min_out(10_000_000, 30_000_000_000, 1_073_000_000_000_000, 95, 30, 0.15);
    assert!(q > 300_000_000_000 && q < 360_000_000_000, "{q}");
    assert_eq!(mo, (q as f64 * 0.85).floor() as u64);
    // B-lanes' table: the spec's, on the test's own lanes
    let t = default_lanes();
    assert_eq!(b_lanes(&t, &["JitoLabs"], &[]), ["jito-tx-tt", "astralane-tt", "speedlanding-tt", "tpu-direct-tt"]);
    assert_eq!(b_lanes(&t, &["HarmonicAgave"], &[]), ["astralane-tt", "speedlanding-tt"]);
    assert_eq!(b_lanes(&t, &["HarmonicFiredancer"], &[]), ["astralane-tt", "speedlanding-tt"]);
    assert_eq!(b_lanes(&t, &["AgaveBam"], &[]), ["jito-bundle-tt", "speedlanding-tt"]);
    assert_eq!(b_lanes(&t, &["FireBAM"], &[]), ["astralane-tt"]);
    assert_eq!(b_lanes(&t, &["Firedancer"], &[]), ["tpu-direct-tt", "astralane-tt"]);
    assert_eq!(b_lanes(&t, &["Rakurai"], &[]), ["tpu-direct-tt", "astralane-tt"], "a client not in the table: other");
    assert_eq!(b_lanes(&t, &["FireBAM", "Firedancer"], &[]), ["astralane-tt", "tpu-direct-tt"], "the next leader's lanes too, each once");
    assert_eq!(b_lanes(&t, &["HarmonicAgave"], &["speedlanding-tt".into()]), ["astralane-tt"], "rtwin_drop");
    assert!(t.values().flatten().all(|l| !live_ps_lane(l) && l.ends_with("-tt")));
    // the recipes
    let k = Keys::defaults(SOL);
    let [a, b] = recipes(Cell::L, &k, &["JitoLabs"]);
    assert_eq!((a.name, a.cu_limit, a.cu_price, a.total_fee()), ("A", 100_000, 5_000_000, 505_000));
    assert!(a.extra.is_empty());
    assert_eq!((b.name, b.cu_price, b.extra.len()), ("B-lanes", 5_000_000, 4));
    let [_, b] = recipes(Cell::F, &k, &["JitoLabs"]);
    assert_eq!((b.name, b.cu_price, b.total_fee()), ("B-fee", 20_000_000, 2_005_000));
    assert!(b.extra.is_empty());
    let [a, b] = recipes(Cell::P, &k, &["JitoLabs"]);
    assert_eq!(a, b, "placebo: A vs A");
    // the owner's numbers are the defaults
    assert_eq!((k.size, k.cells, k.max_hour, k.stop_pairs, k.loss_cap, k.max_open, k.slip, k.exit), (10_000_000, [70, 15, 15], 20, 60, 400_000_000, 1, 0.15, 1));
    assert_eq!(k.drop, ["helius-swqos"]);
    assert_eq!(k.pair_worst(), 2 * (10_000_000 + 2_005_000 + 10_000_000));
    assert_eq!(k.yld["astralane-tt"], "astralane-ps");
}

#[test]
fn dip80_gate_caps_stops_and_lanes() {
    let k = Keys::defaults(SOL);
    let ok = Gate { accepted: true, launch: Some((true, true)), ready: true, nonces_ready: 4, bal: Some(SOL), live: true, can_fire: true, pair_worst: k.pair_worst(), ..Default::default() };
    assert_eq!(gate_why(&ok, &k), None);
    let w = |f: &dyn Fn(&mut Gate)| { let mut g = ok.clone(); f(&mut g); gate_why(&g, &k) };
    assert_eq!(w(&|g| g.accepted = false), Some("gap"));
    assert_eq!(w(&|g| g.launch = None), Some("no_launch_accounts"));
    assert_eq!(w(&|g| g.launch = Some((false, true))), Some("legacy_create"));
    assert_eq!(w(&|g| g.launch = Some((true, false))), Some("non_vanilla"));
    assert_eq!(w(&|g| g.skip_client = true), Some("skip_client"));
    assert_eq!(w(&|g| g.no_fire = true), Some("no_new_buys"));
    assert_eq!(w(&|g| g.paused = true), Some("paused"));
    assert_eq!(w(&|g| g.blocklisted = true), Some("blocklist"));
    assert_eq!(w(&|g| g.main_on_token = Some("main_open")), Some("main_open"), "the trading wallet's position on the token: the test stays off it");
    assert_eq!(w(&|g| g.ready = false), Some("not_ready"));
    assert_eq!(w(&|g| g.nonces_ready = 1), Some("no_nonce"), "two nonce accounts per pair");
    assert_eq!(w(&|g| g.open_pairs = 1), Some("max_open"), "one open position per twin");
    assert_eq!(w(&|g| g.hour_n = 20), Some("max_per_hour"));
    assert_eq!(w(&|g| g.hour_n = 19), None);
    assert_eq!(w(&|g| g.pairs = 60), Some("stop_pairs"));
    // the hard stop's reservation: spend + open pairs' worst + this pair's worst within 0.40
    assert_eq!(w(&|g| g.spent = 360_000_000), Some("loss_cap"));
    assert_eq!(w(&|g| g.spent = 350_000_000), None);
    assert_eq!(w(&|g| { g.spent = 300_000_000; g.reserved = 60_000_000; }), Some("loss_cap"));
    assert_eq!(w(&|g| g.bal_drop = 360_000_000), Some("loss_cap"), "the wallet's balance drop counts too");
    assert_eq!(w(&|g| g.bal = Some(30_000_000)), Some("balance"));
    assert_eq!(w(&|g| g.can_fire = false), Some("run_not_live"));
    assert_eq!(w(&|g| { g.live = false; g.can_fire = false; }), None, "log: the plan says would_fire");
    // the stops after a change of the budget
    let mut b = Budget::new("W", 1);
    assert!(stop_why(&b, &k).is_none());
    b.spent = 399_999_999;
    assert!(stop_why(&b, &k).is_none());
    b.spent = 400_000_000;
    assert_eq!(stop_why(&b, &k).unwrap().0, "loss_cap");
    b.spent = 0;
    b.start_bal = Some(SOL);
    b.last_bal = Some(SOL - 400_000_000);
    assert_eq!(stop_why(&b, &k).unwrap().0, "loss_cap_balance");
    b.last_bal = Some(SOL);
    b.pairs = 60;
    assert_eq!(stop_why(&b, &k).unwrap().0, "stop_pairs");
    // the rolling hour
    let mut h = VecDeque::from([0u64, 1_000_000_000, 3_000_000_000_000]);
    assert_eq!(hour_count(&mut h, 3_600_000_000_000), 2);
    assert_eq!(h.len(), 2);
    // a test lane's copy: built, rested, the live lane it yields to keeps its room
    assert_eq!(lane_skip(false, None, 1000, None, 2), Some("not_built"));
    assert_eq!(lane_skip(true, Some(999), 1000, None, 2), Some("lane_gap"));
    assert_eq!(lane_skip(true, Some(1000), 1000, None, 2), None);
    assert_eq!(lane_skip(true, None, 1000, Some((1, 5)), 2), Some("yield"));
    assert_eq!(lane_skip(true, None, 1000, Some((2, 5)), 2), None);
}

#[test]
fn dip80_budget_file_and_keypair() {
    let mut b = Budget::new("Wx", 100);
    b.pairs = 3; b.spent = -5; b.start_bal = Some(9); b.stop = Some("loss_cap".into()); b.fees = 7;
    assert_eq!(Budget::from_json(&serde_json::to_vec(&b.json()).unwrap()).unwrap(), b);
    assert!(Budget::from_json(br#"{"wallet": "x"}"#).is_err());
    assert!(Budget::from_json(b"[]").is_err());
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let mut v: Vec<u8> = key.to_bytes().to_vec();
    v.extend(key.verifying_key().to_bytes());
    let js = serde_json::to_vec(&v).unwrap();
    assert_eq!(parse_keypair(&js, Some(0o100600)).unwrap().verifying_key(), key.verifying_key());
    assert!(parse_keypair(&js, Some(0o100644)).unwrap_err().contains("chmod 600"));
    assert!(parse_keypair(&js, Some(0o100640)).is_err());
    let mut bad = v.clone();
    bad[63] ^= 1;
    assert!(parse_keypair(&serde_json::to_vec(&bad).unwrap(), None).unwrap_err().contains("public half"));
    assert!(parse_keypair(b"[1,2,3]", None).is_err());
    assert!(parse_keypair(b"not json", None).is_err());
}

/// the test's lanes as the dip80 tests build them (local URLs: nothing is ever written). tpu-direct-tt: a tipless "rpc" lane stands in for the
/// real kind "tpu" (which opens QUIC to the leaders when built): the untipped direct copy's rule (the tipless variant) is the same
async fn lanes80() -> Arc<arbx::send::Paths> {
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![
        toml_of("name = \"nozomi\"\nkind = \"nozomi\"\nurl = \"http://127.0.0.1:1/?c=t80\"\ntip_lamports = 1000000\n"),
        toml_of("name = \"helius-swqos\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 200000\n"),
        toml_of("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\n"),
        toml_of("name = \"jito-tx-tt\"\nkind = \"jito-tx\"\nurl = \"http://127.0.0.1:1/api/v1/transactions\"\ntip_lamports = 5000\nmax_per_sec = 1\n"),
        toml_of("name = \"astralane-tt\"\nkind = \"iris\"\nurl = \"http://127.0.0.1:1/iris?api-key=t80\"\ntip_lamports = 1000000\nmax_per_sec = 1\n"),
        toml_of("name = \"speedlanding-tt\"\nkind = \"speed-landing\"\nurl = \"http://127.0.0.1:1/sendTx?apikey=t80\"\ntip_lamports = 1000000\nmax_per_sec = 1\n"),
        toml_of("name = \"tpu-direct-tt\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\nmax_per_sec = 1\n"),
    ];
    let (p, notes) = arbx::send::Paths::new(&pcs, arbx::send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    assert_eq!(p.list.len(), 7, "{notes:?}");
    p
}

/// (the parsed tx, its instructions resolved: program, accounts, data)
fn ixs_of(raw: &[u8]) -> (arbx::tx::Tx, Vec<(Pk, Vec<Pk>, Vec<u8>)>) {
    let (t, n) = arbx::tx::parse_wire(raw).unwrap();
    assert_eq!(n, raw.len());
    let r = t.ixs.iter().map(|ix| (t.keys[ix.program as usize], ix.accounts.iter().map(|a| t.keys[*a as usize]).collect(), ix.data.clone())).collect();
    (t, r)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip80_twins_bytes_wallet_nonce_recipes_lanes_tips() {
    let paths = lanes80().await;
    let main = SigningKey::from_bytes(&[0x80; 32]);
    let mu: Pk = main.verifying_key().to_bytes();
    let tk = SigningKey::from_bytes(&[0x81; 32]);
    let tu: Pk = tk.verifying_key().to_bytes();
    let fm = super::fastfire::for_test(&main, mu, &paths.list);
    let f = fm.twin_fast(&tk, tu);
    assert_eq!(f.user_pk(), tu);
    let by = |n: &str| paths.list[paths.index(n).unwrap()].clone();
    let k = Keys::defaults(SOL);
    // A: the run's route for the slot (here nozomi + helius-swqos + staked-rpc) minus rtwin_drop
    let route: Vec<Arc<arbx::send::Path>> = ["nozomi", "helius-swqos", "staked-rpc"].iter().map(|n| by(n)).collect();
    let fan_a: Vec<Arc<arbx::send::Path>> = route.iter().filter(|p| !k.drop.contains(&p.name)).cloned().collect();
    let names = |v: &[Arc<arbx::send::Path>]| v.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&fan_a), ["nozomi", "staked-rpc"], "helius-swqos left out of A (and so of B)");
    let fan_b: Vec<Arc<arbx::send::Path>> = fan_a.iter().cloned().chain(b_lanes(&k.lanes, &["JitoLabs"], &k.drop).iter().map(|n| by(n))).collect();
    let mut mint = [0x80u8; 32];
    mint[31] = 0x16;
    let launch = arbx::snipe_build::launch_from_target(mint, [0xC8; 32]);
    let (n1, n2) = (([0xA1u8; 32], [0x11u8; 32]), ([0xB2u8; 32], [0x22u8; 32]));
    let (_, mo) = quote_min_out(k.size, 30_000_000_000, 1_073_000_000_000_000, 95, 30, k.slip);
    let meta = super::lat::Meta { route: "dip80-test".into(), ..Default::default() };
    let buy_disc = arbx::snipe_build::BUY_EXACT_QUOTE_IN_V3_DISC;
    for cell in [Cell::L, Cell::F, Cell::P] {
        let rs = recipes(cell, &k, &["JitoLabs"]);
        let fans = [fan_a.clone(), if cell == Cell::L { fan_b.clone() } else { fan_a.clone() }];
        let mut pp = build_pair(&f, &launch, 1000, mo, k.size, [0; 6], [n1, n2], &rs, fans, &meta).unwrap();
        for (i, p) in pp.iter_mut().enumerate() {
            f.nv_sign_all(p);
            let nonce = if i == 0 { n1 } else { n2 };
            let nf = p.nonce.as_ref().unwrap();
            assert_eq!(nf.acct, nonce.0, "twin {i}: its own nonce account");
            let want_lanes = if i == 1 && cell == Cell::L { 6 } else { 2 };
            assert_eq!(p.fan.len(), want_lanes, "cell {cell:?} twin {i}");
            // one variant per tip family: A = nozomi + the tipless one; B-lanes + jito-tx-tt, astralane-tt, speedlanding-tt (tpu-direct-tt joins the
            // tipless variant: the untipped direct copy on the SAME nonce)
            assert_eq!(nf.vars.len(), if want_lanes == 6 { 5 } else { 2 });
            let tipless: Vec<&str> = nf.vars.iter().filter(|v| v.tip.is_none()).flat_map(|v| v.paths.iter().map(|&j| p.fan[j].name.as_str())).collect();
            if want_lanes == 6 { assert_eq!(tipless, ["staked-rpc", "tpu-direct-tt"]); } else { assert_eq!(tipless, ["staked-rpc"]); }
            for v in &nf.vars {
                let (t, ixs) = ixs_of(&v.raw);
                assert_eq!(t.keys[0], tu, "signed and paid by the TEST wallet");
                assert!(!t.keys.contains(&mu), "never the trading wallet");
                assert!(ed25519_dalek::VerifyingKey::from_bytes(&tu).unwrap().verify_strict(&v.msg, &ed25519_dalek::Signature::from_bytes(&v.sig)).is_ok());
                // AdvanceNonceAccount first, on THIS twin's nonce account, authority = the test wallet
                assert_eq!(ixs[0].0, [0u8; 32], "the System program");
                assert_eq!(ixs[0].2[..4], 4u32.to_le_bytes(), "AdvanceNonceAccount");
                assert_eq!((ixs[0].1[0], ixs[0].1[2]), (nonce.0, tu));
                // the recipe's CU limit / price
                let cb: Vec<&Vec<u8>> = ixs.iter().filter(|x| x.0 == arbx::tx::COMPUTE_BUDGET).map(|x| &x.2).collect();
                let lim = cb.iter().find(|d| d[0] == 2).map(|d| u32::from_le_bytes(d[1..5].try_into().unwrap()));
                let price = cb.iter().find(|d| d[0] == 3).map(|d| u64::from_le_bytes(d[1..9].try_into().unwrap()));
                assert_eq!((lim, price), (Some(rs[i].cu_limit), Some(rs[i].cu_price)), "cell {cell:?} twin {i} ({})", rs[i].name);
                // the real buy: size in, min_out = quote x 0.85
                let buy = ixs.iter().find(|x| x.2.starts_with(&buy_disc)).unwrap();
                assert_eq!(u64::from_le_bytes(buy.2[8..16].try_into().unwrap()), k.size);
                assert_eq!(u64::from_le_bytes(buy.2[16..24].try_into().unwrap()), mo);
                assert_eq!(buy.1[8], tu, "the buy's user is the test wallet");
                // the tip: at most one transfer, its lanes' own amount to one of their accounts (never raised)
                let tips: Vec<&(Pk, Vec<Pk>, Vec<u8>)> = ixs.iter().filter(|x| x.0 == [0u8; 32] && x.2.len() == 12 && x.2[..4] == 2u32.to_le_bytes()).collect();
                match v.tip {
                    None => assert!(tips.is_empty(), "the untipped copy has no tip ix"),
                    Some((acct, amt)) => {
                        assert_eq!(tips.len(), 1);
                        assert_eq!((tips[0].1[1], u64::from_le_bytes(tips[0].2[4..12].try_into().unwrap())), (acct, amt));
                        let lanes: Vec<&Arc<arbx::send::Path>> = v.paths.iter().map(|&j| &p.fan[j]).collect();
                        assert_eq!(amt, lanes.iter().map(|l| l.tip_lamports_cfg()).max().unwrap(), "the lane's own tip");
                        assert!(lanes.iter().all(|l| l.tip_accounts().contains(&acct)));
                    }
                }
                assert!(v.raw.len() <= 1232);
            }
        }
        assert_ne!(pp[0].nonce.as_ref().unwrap().acct, pp[1].nonce.as_ref().unwrap().acct, "two nonces: both twins can land");
    }
    // the main Fast is untouched: it still signs for the trading wallet
    let mut pm = fm.prepare_nonce_route(&launch, 1000, mo, [0; 6], Some(k.size), n1, fan_a.clone(), meta.clone(), None).unwrap();
    fm.nv_sign_all(&mut pm);
    assert_eq!(ixs_of(&pm.nonce.as_ref().unwrap().vars[0].raw).0.keys[0], mu);
}

fn side(rec: Recipe, tid: u64, nonce: Pk, sig: [u8; 64], tip: u64, lanes: &[&str]) -> Side {
    let v = super::Var { sig: bs58::encode(sig).into_string(), sig_b: sig, tip, tip_acct: (tip > 0).then_some([0x71; 32]), paths: lanes.iter().map(|s| s.to_string()).collect() };
    Side { recipe: rec, twin_id: tid, nonce, prep_id: tid, sig: v.sig.clone(), vars: vec![v], fan: lanes.iter().map(|s| s.to_string()).collect(), bytes: 900, deadline: Some(1002),
        t_fire: 1_001_000_000, writes: serde_json::json!([]), land: None, ok: None, via: "", err: None, tokens: 0, fee: None, landed: None, polled: false, covered: false }
}

#[test]
fn dip80_pair_landings_first_spill_round_trip_and_hard_stop() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let dir = std::env::temp_dir().join(format!("dip80_pair_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let logp = dir.join("dip.jsonl");
    let _ = std::fs::remove_file(&logp);
    let log = super::DipLog::open(Some(logp.to_string_lossy().into())).unwrap();
    let bp = dir.join("budget.json").to_string_lossy().to_string();
    let rpc = Arc::new(arbx::rpc::Rpc::new("http://127.0.0.1:1".into()));
    let (mtx, _mrx) = tokio::sync::mpsc::unbounded_channel();
    let mut r = Rtwin::new(true, SOL, [9u8; 32], None);
    r.c.apply(ctl_parse(br#"{"rtwin": "log"}"#, SOL), "ctl");
    r.c.apply(ctl_parse(br#"{"rtwin": "live"}"#, SOL), "ctl");
    assert!(r.c.live());
    let mut b = Budget::new("TESTWALLET", 1);
    b.pairs = 1;
    b.spent = 380_000_000;
    r.test_budget(b, Some(bp.clone()));
    let k = r.c.k.clone();
    let [ra, rb] = recipes(Cell::L, &k, &["JitoLabs"]);
    let (sa, sb) = ([0xA5u8; 64], [0xB5u8; 64]);
    let mint = [0x66u8; 32];
    r.add_pair(Pair { id: 1, lwr3_id: 77, mint, launch: arbx::snipe_build::launch_from_target(mint, [0xC8; 32]), cell: Cell::L, first: 1,
        trig: ("TRIG".into(), 1000, 40, 1_000_000_000), leader: "L".into(), client: "JitoLabs".into(), next_client: "JitoLabs".into(), size: 10_000_000, quote: 1000,
        min_out: 850, worst: k.pair_worst(), t_fire: 1_001_000_000, fired_at: std::time::Instant::now(),
        sides: [side(ra, 2, [0xA1; 32], sa, 1_000_000, &["nozomi"]), side(rb, 3, [0xB2; 32], sb, 1_000_000, &["astralane-tt"])],
        sell_inflight: false, sells: Vec::new(), sell_sol: 0, sell_fee: 0, sold_at: None, unsold: false, shadow: serde_json::Value::Null, bal_before: None, skipped: Vec::new() });
    assert!(r.watching(&sa) && r.watching(&sb) && !r.watching(&[0u8; 64]));
    // A lands in the trigger slot at index 50 (the feed's TradeEvent); B lands FAILED in the next slot (spill), seen by the failed side channel
    r.on_trade(&sa, &mint, true, 1000, 50, 1_002_000_000, 400_000, 10_000_000, 505_000, &log);
    r.on_failed(&sb, 1001, &log);
    // not closed: A is not sold yet
    assert!(r.test_closes(&rpc, &mtx, &log).is_empty());
    assert_eq!(r.pairs.len(), 1);
    // A's sell (the exit took A's tokens; its sell loop ended 3 s ago; the sell's TradeEvent)
    {
        let p = r.pairs.get_mut(&1).unwrap();
        p.sides[0].covered = true;
        p.sold_at = Some(std::time::Instant::now() - std::time::Duration::from_secs(3));
    }
    r.on_trade(&[0x5E; 64], &mint, false, 1002, 7, 1_003_000_000, 0, 9_000_000, 5_000, &log);
    let o = r.test_closes(&rpc, &mtx, &log);
    assert!(r.pairs.is_empty(), "closed");
    // the round trip: sells - buys - fees (A's from the feed, B's failed one at its recipe's total) - A's tip - the sell fee
    let pnl = 9_000_000i64 - 10_000_000 - 505_000 - 505_000 - 1_000_000 - 5_000;
    let bd = r.budget.as_ref().unwrap();
    assert_eq!(bd.spent, 380_000_000 - pnl);
    assert_eq!((bd.landed, bd.tips, bd.buys, bd.sells), (1, 1_000_000, 10_000_000, 9_000_000));
    // the budget file holds it (across runs)
    let on_disk = Budget::from_json(&std::fs::read(&bp).unwrap()).unwrap();
    assert_eq!(on_disk.spent, bd.spent);
    // over the hard stop (0.380 + 0.0030 + ... >= 0.40? no: 0.38302): no stop yet; one more loss of 0.02 does
    assert!(o.is_empty(), "{:?}", o.iter().map(|x| x.line.clone()).collect::<Vec<_>>());
    assert!(r.c.live());
    drop(log);
    let recs: Vec<serde_json::Value> = std::fs::read_to_string(&logp).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let pr = recs.iter().find(|x| x["ev"] == "rtwin_pair").unwrap();
    assert_eq!(pr["cell"], "L");
    assert_eq!(pr["written_first"], "B");
    assert_eq!(pr["landed_first"], "A", "the earlier slot wins");
    assert_eq!(pr["sides"][0]["result"], "landed");
    assert_eq!(pr["sides"][1]["result"], "landed_failed");
    assert_eq!(pr["sides"][0]["spill"], false);
    assert_eq!(pr["sides"][1]["spill"], true, "landed after the trigger slot");
    assert_eq!(pr["sides"][0]["pos_after_trigger"], 10);
    assert_eq!(pr["sides"][0]["own_twin_sig"], bs58::encode(sb).into_string(), "the analysis excludes the own twin");
    assert_eq!(pr["sides"][1]["own_twin_sig"], bs58::encode(sa).into_string());
    assert_eq!(pr["sides"][0]["winning_lanes"], serde_json::json!(["nozomi"]));
    assert_eq!(pr["sides"][1]["fee_src"], "recipe");
    assert_eq!(pr["round_trip"]["pnl"], pnl);
    assert_eq!(pr["sides"][0]["recipe"]["recipe"], "A");
    assert_eq!(pr["sides"][1]["recipe"]["recipe"], "B-lanes");
    assert!(recs.iter().any(|x| x["ev"] == "rtwin_land" && x["side"] == "A" && x["idx"] == 50 && x["via"] == "exec"));
    assert!(recs.iter().any(|x| x["ev"] == "rtwin_land" && x["side"] == "B" && x["ok"] == false && x["via"] == "exec_fail"));
    assert!(recs.iter().any(|x| x["ev"] == "rtwin_sell_land" && x["sol"] == 9_000_000));
    // the counts
    assert_eq!((r.n.side[0], r.n.side[1], r.n.spill, r.n.a_first, r.n.closed), ([1, 0, 0], [0, 1, 0], [0, 1], 1, 1));
    assert_eq!(r.n.lane_landed.get("nozomi"), Some(&1));
    // ---- a second pair: both unseen -> nothing landed first; its fees nothing; then a loss over the cap -> the HARD STOP
    let log = super::DipLog::open(Some(logp.to_string_lossy().into())).unwrap();
    let [ra, rb] = recipes(Cell::F, &k, &["JitoLabs"]);
    let (sc, sd) = ([0xC5u8; 64], [0xD5u8; 64]);
    r.add_pair(Pair { id: 2, lwr3_id: 78, mint, launch: arbx::snipe_build::launch_from_target(mint, [0xC8; 32]), cell: Cell::F, first: 0,
        trig: ("TRIG2".into(), 2000, 10, 2_000_000_000), leader: "L".into(), client: "JitoLabs".into(), next_client: "JitoLabs".into(), size: 10_000_000, quote: 1000,
        min_out: 850, worst: k.pair_worst(), t_fire: 2_001_000_000, fired_at: std::time::Instant::now(),
        sides: [side(ra, 4, [0xA1; 32], sc, 1_000_000, &["nozomi"]), side(rb, 5, [0xB2; 32], sd, 1_000_000, &["nozomi"])],
        sell_inflight: false, sells: Vec::new(), sell_sol: 0, sell_fee: 0, sold_at: None, unsold: false, shadow: serde_json::Value::Null, bal_before: None, skipped: Vec::new() });
    for p in r.pairs.values_mut() { for s in p.sides.iter_mut() { s.polled = true; } }
    assert!(r.test_closes(&rpc, &mtx, &log).is_empty());
    assert_eq!(r.n.side[0][2] + r.n.side[1][2], 2, "both unseen");
    assert_eq!(r.budget.as_ref().unwrap().spent, 380_000_000 - pnl, "an unseen twin costs nothing");
    // a third pair whose twin A landed and was sold for nothing: 0.0105 SOL more -> the spend crosses 0.40: STOP (back to log, held)
    let (se, sf) = ([0xE5u8; 64], [0xF5u8; 64]);
    let [ra, rb] = recipes(Cell::P, &k, &["JitoLabs"]);
    r.budget.as_mut().unwrap().spent = 392_000_000;
    r.add_pair(Pair { id: 3, lwr3_id: 79, mint, launch: arbx::snipe_build::launch_from_target(mint, [0xC8; 32]), cell: Cell::P, first: 0,
        trig: ("TRIG3".into(), 3000, 10, 3_000_000_000), leader: "L".into(), client: "JitoLabs".into(), next_client: "JitoLabs".into(), size: 10_000_000, quote: 1000,
        min_out: 850, worst: k.pair_worst(), t_fire: 3_001_000_000, fired_at: std::time::Instant::now(),
        sides: [side(ra, 6, [0xA1; 32], se, 0, &["staked-rpc"]), side(rb, 7, [0xB2; 32], sf, 0, &["staked-rpc"])],
        sell_inflight: false, sells: Vec::new(), sell_sol: 0, sell_fee: 0, sold_at: None, unsold: false, shadow: serde_json::Value::Null, bal_before: None, skipped: Vec::new() });
    r.on_trade(&se, &mint, true, 3000, 12, 3_002_000_000, 400_000, 10_000_000, 505_000, &log);
    {
        let p = r.pairs.get_mut(&3).unwrap();
        p.sides[0].covered = true;
        p.sides[1].polled = true;
        p.sold_at = Some(std::time::Instant::now() - std::time::Duration::from_secs(3));
    }
    let o = r.test_closes(&rpc, &mtx, &log);
    assert!(o.iter().any(|x| x.rec["ev"] == "rtwin_stop" && x.rec["stop"] == "loss_cap" && x.alert.is_some()), "{:?}", o.iter().map(|x| x.line.clone()).collect::<Vec<_>>());
    assert_eq!((r.c.mode, r.c.held, r.c.latch), (Mode::Log, true, Some("loss_cap")));
    assert_eq!(Budget::from_json(&std::fs::read(&bp).unwrap()).unwrap().stop.as_deref(), Some("loss_cap"), "the stop is in the budget file");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dip80_pair_done_rule() {
    let k = Keys::defaults(SOL);
    let [ra, rb] = recipes(Cell::P, &k, &[]);
    let mint = [0x67u8; 32];
    let mut p = Pair { id: 9, lwr3_id: 1, mint, launch: arbx::snipe_build::launch_from_target(mint, [0xC8; 32]), cell: Cell::P, first: 0, trig: ("T".into(), 10, 1, 0),
        leader: String::new(), client: String::new(), next_client: String::new(), size: 1, quote: 1, min_out: 1, worst: 1, t_fire: 0, fired_at: std::time::Instant::now(),
        sides: [side(ra, 18, [1; 32], [1; 64], 0, &["a"]), side(rb, 19, [2; 32], [2; 64], 0, &["a"])], sell_inflight: false, sells: Vec::new(), sell_sol: 0, sell_fee: 0,
        sold_at: None, unsold: false, shadow: serde_json::Value::Null, bal_before: None, skipped: Vec::new() };
    assert!(!pair_done(&p), "nothing resolved");
    p.sides[0].polled = true;
    assert!(!pair_done(&p));
    p.sides[1].land = Some((10, Some(3), None));
    p.sides[1].ok = Some(true);
    assert!(!pair_done(&p), "a landed twin not sold");
    p.sides[1].covered = true;
    p.sell_inflight = true;
    assert!(!pair_done(&p), "its sell running");
    p.sell_inflight = false;
    p.sold_at = Some(std::time::Instant::now());
    assert!(!pair_done(&p), "2 s for the sell's TradeEvent");
    p.sold_at = Some(std::time::Instant::now() - std::time::Duration::from_secs(3));
    assert!(pair_done(&p));
    // 120 s old with no sell running: closed anyway (a stop / the run's end never waits on it)
    p.sold_at = None;
    p.sides[1].covered = false;
    assert!(!pair_done(&p));
    p.fired_at = std::time::Instant::now() - std::time::Duration::from_secs(121);
    assert!(pair_done(&p));
}
