// ===================================================================================================================
// dip62n HM1 tests (a child of dip52_tests: its helpers): the HOLDER MODEL arm kind "hm1" on the PD7 machinery.
//   the core (src/hm1.rs): the tree evaluator against sklearn's own scores (testdata/hm1_fixture.json), the features on a
//     hand-computed example, the EV rule, the try's limit, the book (chains, the slot plan, max tokens per slot, the paper's one
//     position, the sale and its fresh-arm facts, the bots behind the sale), the engine's slot batching, the feed tap's record
//   the engine (pshm1.rs): the flags (known to the start-up check), the preload files (load, a bad file), every hot key accepted /
//     refused, the mode key (absent = log, a first-read "live" held, log -> live, off), LOG sends nothing and writes the records,
//     LIVE arms a real PD7-style window with the holder check and the price limit (it can not fill before the holder's sale), a
//     blocklisted holder (live skipped, the shadow goes on, "bl"), its own budgets (back to log), OFF = dip62m, and LOG changes
//     nothing else (the parity tapes)
//   #[ignore] dip62n_hm1_parity_replay: the offline replay of a recorded day through the engine's feature code (hm1_parity.py)
// ===================================================================================================================
use super::*;
use super::super::pshm1::{self, ctl_parse as h_parse, HCfg, Vals, NP, PKEYS};
use super::super::ps55_mh1::Kv;
use arbx::hm1 as h1;

fn sg(r: f64) -> f64 { 1.0 / (1.0 + (-r).exp()) }
/// THE TESTS' MODEL: p8 = sigmoid(3) = 0.953 and p2 = sigmoid(2) = 0.881 for a holder with MORE than 5% of supply (input 51,
/// "h_bag"), sigmoid(-10) for a smaller one or a missing input; ns = 2; v0 / v1 / v2 = 0.004 / 0.010 / 0.002 SOL. So: a > 5% holder
/// is armed with level 0.94 (v1 is the best value) and the 8-slot window (p8 > p2, the same bill)
fn tmodel() -> serde_json::Value {
    let haz = |right: f64| serde_json::json!({"base": 0.0, "sigmoid": true, "trees": [{"f": [51, -1, -1], "tb": [0.05f64.to_bits(), 0, 0], "l": [1, 0, 0], "r": [2, 0, 0], "v": [0.0, -10.0, right], "m": [true, false, false]}]});
    let reg = |b: f64| serde_json::json!({"base": b, "sigmoid": false, "trees": [{"f": [-1], "tb": [0], "l": [0], "r": [0], "v": [0.0], "m": [false]}]});
    let row = |bag: Option<f64>, hz: [f64; 2]| { let mut x = vec![serde_json::Value::Null; h1::NF]; if let Some(b) = bag { x[51] = b.into(); } serde_json::json!({"x": x, "y": [hz[0], hz[1], 2.0, 0.004, 0.010, 0.002]}) };
    serde_json::json!({"hm1_model": 1, "built_utc": "2026-12-01T00:00:00Z", "fit": {"runs": ["t"]}, "features": h1::FEAT.to_vec(), "models": {"p2": haz(2.0), "p8": haz(3.0), "ns": reg(2.0), "v0": reg(0.004), "v1": reg(0.010), "v2": reg(0.002)},
        "tips": [b58(&[0x77u8; 32])], "selftest": [row(Some(0.1), [sg(2.0), sg(3.0)]), row(Some(0.01), [sg(-10.0), sg(-10.0)]), row(None, [sg(-10.0), sg(-10.0)])]})
}
/// a history file: one wallet row (0x11.. with 4 positions), `bots` as dip bots, `cr` as a creator with 3 launches, 2/3 dumped fast
fn thist(bots: &[Pk]) -> Vec<u8> {
    let mut b = h1::HIST_MAGIC.to_vec();
    for x in [1u64, bots.len() as u64 + 1, 1_796_000_000, 476_000_000] { b.extend(x.to_le_bytes()); }
    b.extend(h1::h64(&[0x11u8; 32]).to_le_bytes());
    for f in [4.0f32, 0.25, 0.5, 0.75, 1.0, 3.0, 1.5, 0.5, 0.25, 0.125] { b.extend(f.to_le_bytes()); }
    for k in bots { b.extend(h1::h64(k).to_le_bytes()); for f in [7.0f32, 1.0, 0.0, 0.0] { b.extend(f.to_le_bytes()); } }
    b.extend(h1::h64(&CREATOR).to_le_bytes());
    for f in [0.0f32, 0.0, 3.0, 2.0 / 3.0] { b.extend(f.to_le_bytes()); }
    b
}
fn hfile(name: &str, bots: &[Pk]) -> String {
    let p = std::env::temp_dir().join(format!("dip62n_hm1_{name}_{}.json", std::process::id())).to_string_lossy().into_owned();
    std::fs::write(&p, serde_json::to_vec(&tmodel()).unwrap()).unwrap();
    std::fs::write(format!("{p}.hist"), thist(bots)).unwrap();
    p
}
fn rm(p: &str) { let _ = (std::fs::remove_file(p), std::fs::remove_file(format!("{p}.hist"))); }
fn leak(s: &str) -> &'static str { Box::leak(s.to_string().into_boxed_str()) }
fn hflags(base: &[&'static str], pre: &str, extra: &[&'static str]) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = base.to_vec();
    v.push("--presend-live-hm1-preload"); v.push(leak(pre));
    v.extend(extra); v
}
fn hst(c: &mut Ctx) -> &mut pshm1::H1 { &mut c.pd().h }
fn ctl(c: &mut Ctx, s: &str) { c.p.hm1_ctl_apply(h_parse(s.as_bytes(), S), "test"); c.pump(); }
/// token `k` created at `b` (a 0.3 SOL dev buy), 5 buyers of 1 SOL at b + 1 (each about 3% of supply), then `h` buys 3.3 SOL at
/// b + 10 (7.8% of supply; the curve at 38.6 SOL): the tests' model arms `h` after slot b + 10
fn htoken(c: &mut Ctx, k: u8, b: u64, h: Pk) -> (Tk, u64) {
    let mut tk = Tk::new(k);
    c.launches.push(tk.launch.clone());
    let dev = tk.buy(CREATOR, 3 * S / 10);
    c.tx(b, 1, vec![dev], vec![tk.create()]);
    for i in 0..5u8 { let e = tk.buy(w(0xE0 + i), S); c.tx(b + 1, 2 + i as u64, vec![e], vec![]); }
    let e = tk.buy(h, 33 * S / 10);
    let tok = e.tok;
    c.tx(b + 10, 50, vec![e], vec![]);
    (tk, tok)
}

// ---- the core, pure ---------------------------------------------------------------------------------------------------

/// THE TREE EVALUATOR equals sklearn: a small model set fitted by sklearn on random data with missing values (hm1/make_fixture.py,
/// the same export code as the real preload) and 200 rows scored by sklearn itself: every model, every row, to 1e-9
#[test]
fn dip62n_hm1_tree_evaluator_fixture() {
    let raw = include_bytes!("../../../testdata/hm1_fixture.json");
    let m = h1::Model::from_bytes(raw).expect("the fixture loads");
    assert_eq!((m.selftest_n, m.p2.trees(), m.p8.trees(), m.ns.trees(), m.v[0].trees(), m.v[2].trees(), m.tips.len()), (200, 25, 25, 25, 25, 25, 1));
    assert!(m.selftest_max <= 1e-9, "self-test max diff {:e}", m.selftest_max);
    // row by row, model by model (the loader's self-test is the same sum: here every score is compared on its own)
    let j: serde_json::Value = serde_json::from_slice(raw).unwrap();
    let (mut n, mut worst, mut nan_rows) = (0usize, 0.0f64, 0usize);
    for r in j["selftest"].as_array().unwrap() {
        let mut x = [f64::NAN; h1::NF];
        for (a, b) in x.iter_mut().zip(r["x"].as_array().unwrap()) { *a = b.as_f64().map_or(f64::NAN, |v| v as f32 as f64); }
        if x.iter().any(|v| v.is_nan()) { nan_rows += 1; }
        let got = [m.p2.predict(&x), m.p8.predict(&x), m.ns.predict(&x), m.v[0].predict(&x), m.v[1].predict(&x), m.v[2].predict(&x)];
        for (a, b) in got.iter().zip(r["y"].as_array().unwrap()) { let d = (a - b.as_f64().unwrap()).abs(); assert!(d <= 1e-9, "a score differs by {d:e}"); worst = worst.max(d); n += 1; }
        // the hazards are probabilities
        assert!(got[0] > 0.0 && got[0] < 1.0 && got[1] > 0.0 && got[1] < 1.0);
    }
    assert_eq!(n, 1200);
    assert!(nan_rows >= 150, "the fixture's rows carry missing inputs ({nan_rows})");
    eprintln!("dip62n hm1 fixture: 6 models x 200 rows, max |rust - sklearn| = {worst:.2e}");
    // the 32-bit score as the engine uses it: the value models only run for p8 > 0.004 or p2 > 0.002
    let x32 = [f32::NAN; h1::NF];
    let s = m.score(&x32);
    assert_eq!(s.full, s.p8 > 0.004 || s.p2 > 0.002);
    // A BAD FILE IS REFUSED: not the format, other inputs, a malformed tree, no / a wrong self-test
    let with = |f: &dyn Fn(&mut serde_json::Value)| { let mut v = j.clone(); f(&mut v); h1::Model::from_bytes(&serde_json::to_vec(&v).unwrap()).err().unwrap_or_default() };
    assert!(with(&|v| v["hm1_model"] = 2.into()).contains("not an HM1 model"));
    assert!(with(&|v| v["features"][3] = "other".into()).contains("83"));
    assert!(with(&|v| { v["features"].as_array_mut().unwrap().pop(); }).contains("82 inputs"));
    assert!(with(&|v| v["models"]["p8"]["trees"][3]["l"][0] = 0.into()).contains("tree 3: node 0 is malformed"));
    assert!(with(&|v| { v["models"]["v1"]["trees"][2]["v"].as_array_mut().unwrap().pop(); }).contains("lists differ"));
    assert!(with(&|v| v["models"]["p2"]["sigmoid"] = false.into()).contains("classifiers"));
    assert!(with(&|v| v["models"]["ns"]["trees"] = serde_json::json!([])).contains("0 trees"));
    assert!(with(&|v| { v.as_object_mut().unwrap().remove("selftest"); }).contains("no self-test rows"));
    assert!(with(&|v| v["selftest"][7]["y"][1] = 0.5.into()).contains("self-test differs"));
    assert!(with(&|v| v["tips"][0] = "x".into()).contains("tip account"));
    assert!(h1::Model::from_bytes(b"{").unwrap_err().contains("bad JSON"));
    // the tests' own model
    let t = h1::Model::from_bytes(&serde_json::to_vec(&tmodel()).unwrap()).unwrap();
    let mut x = [f32::NAN; h1::NF];
    x[51] = 0.078;
    let s = t.score(&x);
    assert!((s.p8 as f64 - sg(3.0)).abs() < 1e-6 && (s.p2 as f64 - sg(2.0)).abs() < 1e-6 && s.ns == 2.0 && s.v == [0.004, 0.010, 0.002] && s.full);
    // AN INPUT EQUAL TO A THRESHOLD GOES LEFT, to the bit: the thresholds travel as bit patterns (a decimal parsed one unit in the
    // last place low would send it right). 3.7135720252990723 is such a value of the real model ("nhold" = ln(1 + 40))
    let tie = 3.713_572_f32;
    let g = h1::Gbt::from_json(&serde_json::json!({"base": 0.0, "sigmoid": false, "trees": [{"f": [30, -1, -1], "tb": [(tie as f64).to_bits(), 0, 0], "l": [1, 0, 0], "r": [2, 0, 0], "v": [0.0, 1.0, 2.0], "m": [false, false, false]}]})).unwrap();
    let mut xx = [0.0f64; h1::NF];
    xx[30] = tie as f64;
    assert_eq!(g.predict(&xx), 1.0);
    xx[30] = f64::from_bits((tie as f64).to_bits() + 1);
    assert_eq!(g.predict(&xx), 2.0);
    assert!(h1::Gbt::from_json(&serde_json::json!({"base": 0.0, "sigmoid": false, "trees": [{"f": [30, -1, -1], "t": [3.7], "l": [1, 0, 0], "r": [2, 0, 0], "v": [0.0, 1.0, 2.0], "m": [false, false, false]}]})).unwrap_err().contains("no \"tb\""), "decimal thresholds are refused");
    x[51] = 0.049;
    assert!(!t.score(&x).full && (t.score(&x).p8 as f64 - sg(-10.0)).abs() < 1e-9, "at or under the threshold: left");
    // (a 32-bit input is widened before the comparison, as sklearn does with its float32 rows: 0.05f32 is 0.0500000007 > 0.05)
    x[51] = 0.05;
    assert!(t.score(&x).full);
    // THE HISTORY FILE
    let h = h1::Hist::from_bytes(&thist(&[w(0xB0)])).unwrap();
    assert_eq!((h.hi.len(), h.ch.len(), h.meta["dip_bots"].as_u64(), h.meta["last_slot"].as_u64(), h.hi[&h1::h64(&[0x11u8; 32])][5]), (1, 2, Some(1), Some(476_000_000), 3.0));
    let mut b = thist(&[]); b.pop();
    assert!(h1::Hist::from_bytes(&b).unwrap_err().contains("truncated"));
    assert!(h1::Hist::from_bytes(b"HM1HIST0").unwrap_err().contains("not an HM1 history file"));
}

fn feat0() -> h1::Feat { h1::Feat::new(h1::Hist::from_bytes(&thist(&[w(0xB0)])).unwrap()) }
fn tin(tk: &Tk, e: &TradeEvent, s: u64, i: u32) -> h1::TradeIn {
    let _ = tk;
    h1::TradeIn { s, i, mint: e.mint, user: e.user, rel: false, buy: e.buy, sol: e.sol as f64 / 1e9, tok: e.tok as f64 / 1e6, tok_raw: e.tok, vsol: e.vsol as f64 / 1e9, vtok: e.vtok as f64 / 1e6, cup: u32::MAX, tip: 0, bt: 1_796_000_000,
        vs_raw: e.vsol, vt_raw: e.vtok, fr: 0.0125 }
}

/// THE FEATURES on a hand-made token (pm.cpp's definitions, value by value)
#[test]
fn dip62n_hm1_features_pure() {
    assert_eq!((h1::NF, h1::NT, h1::FEAT.len(), h1::FEAT[0], h1::FEAT[50], h1::FEAT[51], h1::FEAT[82]), (83, 51, 83, "vsol", "cr_dumprate", "h_bag", "hh_isbot"));
    let mut f = feat0();
    let mut tk = Tk::new(1);
    let (h, cp) = ([0x11u8; 32], h1::CandP::DEFAULT);
    f.create(tk.mint, 1000, &CREATOR, tk.launch.bonding_curve, 1_796_000_000);
    let lg = |x: f64| x.ln_1p() as f32;
    // the create slot: the dev buys 0.3 SOL (a relayed tx with a CU price and a tip), the listed wallet 0x11 buys 4 SOL
    let e = tk.buy(CREATOR, 3 * S / 10);
    let (b0, b1, before) = f.trade(&h1::TradeIn { rel: true, cup: 250_000, tip: 1_000_000, ..tin(&tk, &e, 1000, 1) }).unwrap();
    assert_eq!((b0, b1, before), (0.0, e.tok as f64, 30.0), "the balances come back in raw units (exact)");
    let e = tk.buy(h, 4 * S);
    let (htok, htok_raw) = (e.tok as f64 / 1e6, e.tok);
    f.trade(&h1::TradeIn { cup: 900, tip: 5_000_000, ..tin(&tk, &e, 1000, 2) }).unwrap();
    let c = f.end_slot(1000, &cp);
    // the curve is at 34.3 SOL: the 4 SOL holder (12.5% of supply) is offered; the dev (1%) is not big enough
    assert_eq!((c.len(), c[0].holder, c[0].rank, c[0].s), (1, h, 0, 1000));
    let x = &c[0].x;
    let at = |n: &str| x[h1::FEAT.iter().position(|q| *q == n).unwrap()];
    assert_eq!((at("vsol"), at("age"), at("ntr"), at("gap"), at("ls_buy"), at("ls_sell"), at("ls_n")), (34.3, 0.0, lg(2.0), -1.0, 4.3, 0.0, 2.0));
    assert_eq!((at("slot_ret"), at("bs5"), at("nb5"), at("nb150"), at("ns150"), at("mxall"), at("mn25")), ((34.3f64 / 30.0) as f32, 4.3, 2.0, 2.0, 0.0, 1.0, (34.3f64 / 30.3) as f32));
    assert_eq!((at("ubuy"), at("n1pct"), at("top1"), at("nhold"), at("cr_sold"), at("relay_share"), at("sell_buy_ratio")), (lg(2.0), 2.0, (htok / 1e9) as f32, lg(2.0), 0.0, 0.5, 0.0));
    assert_eq!((at("riv25"), at("riv150"), at("rivfail25"), at("rivlh25"), at("bots_ever"), at("ndumps")), (0.0, 0.0, 0.0, 0.0, 0.0, 0.0));
    assert!(at("dump_follow_mean").is_nan() && at("mk_follow").is_nan() && at("mk_rate") == 0.0);
    // the creator's history: 3 launches, 2/3 dumped fast; the hour of day in PKT
    assert_eq!((at("cr_nlaunch"), at("cr_dumprate"), at("hour")), (lg(3.0), 2.0f32 / 3.0, (((1_796_000_000u32 + 18_000) % 86_400) as f64 / 3600.0) as f32));
    // the holder's own
    let vt = tk.t as f64 / 1e6;
    assert_eq!((at("h_bag"), at("h_drop"), at("h_rank"), at("h_left"), at("h_nb"), at("h_ns")), ((htok / 1e9) as f32, (1.0 - (vt / (vt + htok)) * (vt / (vt + htok))) as f32, 0.0, 1.0, 1.0, 0.0));
    assert_eq!((at("h_since_first"), at("h_since_buy"), at("h_since_sell"), at("h_entry_off"), at("h_cs"), at("h_is_cr"), at("h_relay")), (0.0, 0.0, -1.0, 0.0, 1.0, 0.0, 0.0));
    assert_eq!((at("h_cup"), at("h_tip"), at("h_firstsol"), at("h_xfer_in")), (lg(900.0), lg(5000.0), lg(4.0), 0.0));
    assert!((at("h_unreal") - ((34.3 / vt) / (4.0 / htok)).ln() as f32).abs() < 1e-6 && at("h_realized") == 0.0);
    // its history row: npos 4 -> log1p; the shares as they are; its age against its usual hold
    assert_eq!((at("hh_npos"), at("hh_d5"), at("hh_d600"), at("hh_loghold"), at("hh_dipshare"), at("hh_age_vs_hold"), at("hh_presendfails"), at("hh_isbot")), (lg(4.0), 0.25, 1.0, 3.0, 0.125, 0.0 - 3.0, 0.0, 0.0));
    // slot 1003: two other payers fail pre-send tries (one through Lighthouse), a dip bot buys, the holder sells 30% (the curve
    // falls more than 3%: a dump), a buyer follows in the slot after
    f.fail(1003, &tk.mint, &w(0xD1), true); f.fail(1003, &tk.mint, &w(0xD2), false); f.fail(1003, &tk.mint, &w(0xD1), false);
    let e = tk.buy(w(0xB0), S / 2); f.trade(&tin(&tk, &e, 1003, 3)).unwrap();
    let sold = (htok * 0.3 * 1e6) as u64;
    let e = tk.sell_tok(h, sold); let (b0, b1, before) = f.trade(&tin(&tk, &e, 1003, 4)).unwrap();
    assert!(b0 == htok_raw as f64 && b1 == (htok_raw - sold) as f64 && (before - 34.8).abs() < 1e-9);
    let c = f.end_slot(1003, &cp);
    let x = &c[0].x;
    let at = |n: &str| x[h1::FEAT.iter().position(|q| *q == n).unwrap()];
    assert_eq!((at("gap"), at("riv25"), at("riv150"), at("rivfail25"), at("rivlh25"), at("bots_ever"), at("botbuys150"), at("ndumps")), (lg(3.0), 2.0, 2.0, lg(3.0), 1.0, 1.0, 1.0, 0.0), "the dump counts two slots later");
    assert_eq!((at("h_ns"), at("h_since_sell"), at("h_since_first"), at("ls_n"), at("ns5"), at("sell_buy_ratio")), (1.0, 0.0, lg(3.0), 2.0, 1.0, 1.0f32 / 3.0));
    assert!((at("h_left") - 0.7).abs() < 1e-6 && at("h_realized") > 0.0);
    let e = tk.buy(w(0xF1), S / 4); f.trade(&tin(&tk, &e, 1004, 9)).unwrap();
    let _ = f.end_slot(1004, &cp);
    let e = tk.buy(w(0xF2), S / 4); f.trade(&tin(&tk, &e, 1006, 9)).unwrap();
    let c = f.end_slot(1006, &cp);
    let x = &c[0].x;
    let at = |n: &str| x[h1::FEAT.iter().position(|q| *q == n).unwrap()];
    assert_eq!((at("ndumps"), at("dump_follow_mean"), at("dump_follow_last")), (1.0, 0.25, 0.25), "the buying in the two slots after the dump (1004, 1005): 0.25 SOL");
    // the market table: that dump is in [s - 3000, s - 2) from slot 1006 on: its follow, one dump per 3000 slots
    assert_eq!((at("mk_follow"), at("mk_rate"), at("mk_follow_long")), (0.25, 1.0f32 * 1000.0 / 3000.0, 0.25));
    // A TRANSFER: tokens moved to a wallet that never traded (a new holder, all of it transferred in); out of the holder (no sale)
    let (b0, b1) = f.xfer(1007, &tk.mint, &w(0x31), 60_000_000.0, 60e12).unwrap();
    assert_eq!((b0, b1, f.bal(&tk.mint, &w(0x31)), f.raw(&tk.mint, &w(0x31))), (0.0, 60e12, Some(60_000_000.0), Some(60e12)));
    assert!(f.xfer(1007, &tk.mint, &w(0x32), -5.0, -5e6).is_none(), "a wallet never seen, nothing received: nothing");
    assert!(f.xfer(1007, &tk.mint, &tk.launch.bonding_curve, 5.0, 5e6).is_none(), "the curve's own account is no holder");
    let e = tk.buy(w(0xF3), S / 10); f.trade(&tin(&tk, &e, 1007, 9)).unwrap();
    let c = f.end_slot(1007, &cp);
    let xi = c.iter().find(|q| q.holder == w(0x31)).expect("the transfer's receiver is a candidate (6% of supply)");
    let at = |n: &str| xi.x[h1::FEAT.iter().position(|q| *q == n).unwrap()];
    assert_eq!((at("h_xfer_in"), at("h_nb"), at("h_since_buy"), at("h_since_first"), at("hh_npos")), (1.0, 0.0, -1.0, 0.0, 0.0));
    assert!(at("h_unreal").is_nan() && at("hh_d5").is_nan());
    // OUR OWN trade moves the curve and nothing else; an unknown token / a token off the standard curve is not followed
    let n0 = f.holders();
    f.curve_only(&tk.mint, 1008, 3, 40.0, 800_000_000.0, 40_000_000_000, 800_000_000_000_000, 0.0125);
    assert_eq!((f.holders(), f.curve(&tk.mint).unwrap().0), (n0, 40.0));
    let mut z = Tk::new(9);
    let e = z.buy(w(1), S);
    assert!(f.trade(&tin(&z, &e, 1008, 1)).is_none() && f.n_unknown == 1);
    f.kcheck = true;
    f.create(z.mint, 1008, &CREATOR, z.launch.bonding_curve, 0);
    let bad = h1::TradeIn { vs_raw: 31 * S, vt_raw: 900_000_000_000_000, ..tin(&z, &e, 1008, 2) };
    assert!(f.trade(&bad).is_none() && !f.tracked(&z.mint) && f.n_bad == 1, "a trade off the standard curve: the token leaves");
    // the candidate rules' numbers: the curve band, the bag's size, the holders per state
    let n = |p: h1::CandP| {
        let (mut g, mut t2) = (h1::Feat::new(h1::Hist::default()), Tk::new(2));
        g.create(t2.mint, 2000, &CREATOR, t2.launch.bonding_curve, 0);
        for (i, sol) in [(1u8, 9 * S / 10), (2, 3 * S), (3, 2 * S), (4, 2 * S), (5, 2 * S), (6, 2 * S)] { let e = t2.buy(w(i), sol); g.trade(&tin(&t2, &e, 2000, i as u32)).unwrap(); }
        g.end_slot(2000, &p).len()
    };
    // the curve is at 41.9 SOL; six holders of 3.1 .. 9.2% of supply, all big enough for 0.97 x: the 4 biggest are offered
    assert_eq!(n(cp), 4);
    assert_eq!(n(h1::CandP { holders: 2, ..cp }), 2);
    assert_eq!(n(h1::CandP { bag_curve: 0.93, ..cp }), 1, "only the 9.2% bag takes the curve to 0.93 x");
    assert_eq!((n(h1::CandP { vs_lo: 42.0, ..cp }), n(h1::CandP { vs_hi: 41.0, ..cp })), (0, 0));
}

fn sc(p2: f32, p8: f32, ns: f32, v: [f32; 3]) -> h1::Score { h1::Score { p2, p8, ns, v, full: true } }

/// THE EV RULE (evaluate.py decide) and the try's limit, on hand numbers
#[test]
fn dip62n_hm1_ev_rule_and_limit() {
    let p = h1::Params { size: 0.5, ..h1::Params::DEFAULT };
    assert_eq!((p.cut, p.k, p.sold, p.max_tok, p.max_pos, p.cand, h1::CUT_A, h1::CUT_B, h1::LEVELS, h1::WINDOWS), (2e-4, 4, 0.5, 3, 1, h1::CandP { vs_lo: 31.0, vs_hi: 100.0, bag_curve: 0.97, holders: 4 }, 2e-4, 6e-4, [0.97, 0.94, 0.90], [2, 8]),
        "the frozen setting (out/FROZEN.txt, primary)");
    // EV(N, r) = p_N x v_r x (size / 0.5) - k x fee x min(ns, N):  p2 0.05, p8 0.10, ns 5, v = 0.004 / 0.010 / 0.002, fee 9400 lamports
    //   N = 2: 0.05 x 0.010 - 4 x 9.4e-6 x 2 = 0.0004248      N = 8: 0.10 x 0.010 - 4 x 9.4e-6 x 5 = 0.000812   -> window 8, level 0.94
    let s = sc(0.05, 0.10, 5.0, [0.004, 0.010, 0.002]);
    let (ev, ni, r) = h1::ev_best(&s, &p).unwrap();
    assert!((ev as f64 - 0.000812).abs() < 1e-7 && (ni, r) == (1, 1), "{ev} {ni} {r}");
    // the size scales the value, not the bill: at 0.2 SOL  N = 8: 0.10 x 0.010 x 0.4 - 0.000188 = 0.000212; N = 2: 0.0002 - 0.0000752 = 0.0001248
    let (ev, ni, _) = h1::ev_best(&s, &h1::Params { size: 0.2, ..p }).unwrap();
    assert!((ev as f64 - 0.000212).abs() < 1e-7 && ni == 1);
    // only the 2-slot window allowed / only the level 0.90: the best of what is allowed
    let (ev, ni, r) = h1::ev_best(&s, &h1::Params { windows: [true, false], ..p }).unwrap();
    assert!((ev as f64 - 0.0004248).abs() < 1e-7 && (ni, r) == (0, 1));
    // (with only the 0.002 value left, the 2-slot window's smaller bill wins: 0.05 x 0.002 - 0.0000752 = 0.0000248 against 0.000012)
    let (ev, ni, r) = h1::ev_best(&s, &h1::Params { levels: [false, false, true], ..p }).unwrap();
    assert!((ev as f64 - (0.05 * 0.002 - 4.0 * 9.4e-6 * 2.0)).abs() < 1e-7 && (ni, r) == (0, 2));
    // ns is taken inside 1..8; more tries cost more
    assert!((h1::ev_best(&sc(0.05, 0.10, 20.0, [0.004, 0.010, 0.002]), &p).unwrap().0 as f64 - (0.001 - 4.0 * 9.4e-6 * 8.0)).abs() < 1e-7);
    assert!((h1::ev_best(&s, &h1::Params { k: 8, ..p }).unwrap().0 as f64 - (0.001 - 8.0 * 9.4e-6 * 5.0)).abs() < 1e-7);
    // no value above 0.001 anywhere / the value models did not run: nothing
    assert!(h1::ev_best(&sc(0.5, 0.5, 2.0, [0.0009, 0.0005, -0.01]), &p).is_none());
    assert!(h1::ev_best(&h1::Score { full: false, ..s }, &p).is_none());
    // a value at or under 0 is never chosen while another is positive
    assert_eq!(h1::ev_best(&sc(0.2, 0.2, 2.0, [-0.05, 0.002, 0.0]), &p).unwrap().2, 1);
    // THE CUT: version A arms it (0.000812 > 0.0002), version B's 0.0006 too, a cut of 0.001 does not; the best holder of a state wins
    assert_eq!(h1::pick(&[s], &p).map(|b| b.0), Some(0));
    assert_eq!(h1::pick(&[s], &h1::Params { cut: h1::CUT_B, ..p }).map(|b| b.0), Some(0));
    assert_eq!(h1::pick(&[s], &h1::Params { cut: 0.001, ..p }), None);
    assert_eq!(h1::pick(&[sc(0.05, 0.05, 5.0, [0.004, 0.010, 0.002]), s, sc(0.05, 0.10, 5.0, [0.004, 0.010, 0.002])], &p).map(|b| b.0), Some(1), "the first of equals");
    // THE TRY'S LIMIT: the curve BEFORE our buy at or under level x the curve at the decision. 0.2 SOL at 1.25%: x = 197,530,864.2
    // lamports into the curve; at the limit state (56.4 SOL = 0.94 x 60) it buys K / 56.4e9 x x / (56.4e9 + x) raw tokens
    let k = p7::K;
    let (q, price, vl) = h1::try_limit(0.94 * 60e9, k, 200_000_000, 0.0125).unwrap();
    let x = 200_000_000.0 / 1.0125;
    let want = (k / 56.4e9 * x / (56.4e9 + x)).floor() as u64;
    assert_eq!((q, vl), (want, 56_400_000_000));
    assert!((price - 56.4e9 * 56.4e9 / k).abs() / price < 1e-12);
    let got = |vs: f64| k / vs - k / (vs + x);
    assert!(got(56.4e9) >= q as f64 && got(56.4e9 + 1e6) < q as f64 && got(60e9) < q as f64, "at the limit it passes; one step above, or at the curve of the decision (before the holder's sale), pump's min-out fails");
    assert_eq!((h1::try_limit(0.0, k, 1, 0.01), h1::try_limit(1e9, k, 0, 0.01), h1::try_limit(401e9, k, 1, 0.01)), (Err("hm1_no_state"), Err("hm1_no_state"), Err("hm1_no_limit")));
    // the holder check's ceiling: floor((1 - sold) x bag)
    assert_eq!((h1::ceiling(7.8e13, 0.5), h1::ceiling(5.0, 0.5), h1::ceiling(3.0, 0.5), h1::ceiling(1e14, 0.9), h1::ceiling(0.0, 0.5)), (39_000_000_000_000, 2, 1, 9_999_999_999_999, 0));
    assert!(h1::fills(56.4e9, 56.4e9) && !h1::fills(56.5e9, 56.4e9));
}

fn dec(k: u8, holder: Pk, s: u64, n: u64, r: usize, ev: f32, vref: f64) -> h1::Dec {
    h1::Dec { mint: [k; 32], holder, s, n, r, ev, sc: sc(0.1, 0.2, 2.0, [0.01; 3]), rank: 0, bag: 7.8e13, vref, vt_raw: (p7::K / vref) as u64, fr: 0.0125, idx: 50, k: 4, sold: 0.5, us: 7, ncand: 2 }
}
/// a sell of `user` on token `k` at (s, i): the curve goes `v0` -> `v1` SOL; the seller's balance `b0` -> `b1` (raw units)
#[allow(clippy::too_many_arguments)]
fn bsell(b: &mut h1::Book, k: u8, user: Pk, s: u64, i: u32, v0: f64, v1: f64, b0: f64, b1: f64, t_rx: u64) {
    let t = h1::TradeIn { s, i, mint: [k; 32], user, rel: false, buy: false, sol: v0 - v1, tok: (b0 - b1) / 1e6, tok_raw: (b0 - b1) as u64, vsol: v1, vtok: p7::K / (v1 * 1e9) / 1e6, cup: u32::MAX, tip: 0, bt: 0, vs_raw: (v1 * 1e9) as u64, vt_raw: (p7::K / (v1 * 1e9)) as u64, fr: 0.0125 };
    b.trade(&t, t_rx, b0, b1, v0, &|| { let mut r = FxHashSet::default(); r.insert(h1::h64(&w(0xD1))); r });
}
fn bbuy(b: &mut h1::Book, k: u8, user: Pk, s: u64, i: u32, sol: f64, v1: f64) {
    let t = h1::TradeIn { s, i, mint: [k; 32], user, rel: false, buy: true, sol, tok: 1.0, tok_raw: 1_000_000, vsol: v1, vtok: p7::K / (v1 * 1e9) / 1e6, cup: u32::MAX, tip: 0, bt: 0, vs_raw: (v1 * 1e9) as u64, vt_raw: (p7::K / (v1 * 1e9)) as u64, fr: 0.0125 };
    b.trade(&t, 0, 0.0, 1.0, v1 - sol, &FxHashSet::default);
}

/// THE BOOK: chains, the slot plan (the best `max_tok` tokens by EV), the window's end, the sale with its fresh-arm facts, the
/// paper at PD7's rows with both exits, ONE paper position at a time, the bots behind the sale
#[test]
fn dip62n_hm1_book_limits_and_paper() {
    let p = h1::Params::DEFAULT;
    let h = w(0x61);
    let mut b = h1::Book::new(0.2);
    // FOUR tokens armed after slot 100: the three best EVs send in slot 101, the fourth is withheld "max_tok"
    let plan = b.end_slot(100, vec![([1; 32], Some(dec(1, h, 100, 8, 1, 0.004, 60e9))), ([2; 32], Some(dec(2, h, 100, 2, 0, 0.009, 60e9))), ([3; 32], Some(dec(3, h, 100, 8, 2, 0.001, 60e9))), ([4; 32], Some(dec(4, h, 100, 8, 1, 0.002, 60e9))), ([5; 32], None)], 1_000, &p);
    assert_eq!((plan.slot, plan.items.len(), plan.ended.len(), b.armed_now(), b.n_chains, b.n_decs), (101, 4, 0, 4, 4, 4));
    assert_eq!(plan.items.iter().map(|i| (i.dec.mint[0], i.send, i.why, i.new_chain, i.new_dec)).collect::<Vec<_>>(), vec![(2, true, None, true, true), (1, true, None, true, true), (4, true, None, true, true), (3, false, Some("max_tok"), true, true)]);
    // max_tok 1 from the next slot: only the best sends; nothing traded: the same decisions, no new chain
    let plan = b.end_slot(101, vec![], 2_000, &h1::Params { max_tok: 1, ..p });
    assert_eq!(plan.items.iter().map(|i| (i.dec.mint[0], i.send, i.new_chain, i.new_dec)).collect::<Vec<_>>(), vec![(2, true, false, false), (1, false, false, false), (4, false, false, false), (3, false, false, false)]);
    // slot 102 ends: token 2's 2-slot window (send slots 101, 102) is over: "expired"; token 4 traded and the model wants ANOTHER
    // holder: its chain ends "holder_change" and a new one begins; token 3 traded without a decision: "no_decision"; token 1 traded and
    // keeps its holder: the same chain, a second decision
    let plan = b.end_slot(102, vec![([4; 32], Some(dec(4, w(0x62), 102, 8, 1, 0.003, 61e9))), ([3; 32], None), ([1; 32], Some(dec(1, h, 102, 8, 0, 0.005, 62e9)))], 3_000, &p);
    let mut ended: Vec<(u8, &str)> = plan.ended.iter().map(|e| (e.1[0], e.2)).collect(); ended.sort();
    assert_eq!(ended, vec![(2, "expired"), (3, "no_decision"), (4, "holder_change")]);
    assert_eq!(plan.items.iter().map(|i| (i.dec.mint[0], i.dec.holder, i.new_chain, i.new_dec, i.dec.s)).collect::<Vec<_>>(), vec![(1, h, false, true, 102), (4, w(0x62), true, true, 102)]);
    let r: Vec<(u8, &str, u64, usize, u64, u64)> = b.res.drain(..).map(|r| (r.decs[0].mint[0], r.result, r.last, r.decs.len(), r.tries(), r.sent_slots())).collect();
    assert_eq!(r.len(), 3);
    assert!(r.contains(&(2, "expired", 102, 1, 8, 2)) && r.contains(&(3, "no_decision", 102, 1, 0, 0)) && r.contains(&(4, "holder_change", 102, 1, 4, 1)), "{r:?}");
    // THE SALE of token 1's holder in slot 103 (the first send slot of the decision made after 102: "fresh"; the chain's previous
    // decision's tries were sent in slot 102? no: withheld "max_tok" there). 100% sold, the curve 62 -> 55 SOL (0.887: under 0.97 x 62)
    bsell(&mut b, 1, h, 103, 10, 62.0, 55.0, 7.8e13, 0.0, 9_003_000);
    assert_eq!((b.armed_now(), b.pending()), (1, 1));
    // behind it in the slot: a rival payer buys 1 SOL at index 14, somebody else 0.5 at index 40; slot 104: 2 SOL of followers
    bbuy(&mut b, 1, w(0xD1), 103, 14, 1.0, 56.0); bbuy(&mut b, 1, w(0xF1), 103, 40, 0.5, 56.5); bbuy(&mut b, 1, w(0xF2), 104, 5, 2.0, 58.5);
    let plan = b.end_slot(103, vec![], 4_000, &p);
    assert!(plan.ended.contains(&(1, [1; 32], "sale")) && plan.items.iter().all(|i| i.dec.mint[0] != 1), "the chain left the plan: a live window ends");
    for s in 104..109 { b.end_slot(s, vec![], 5_000, &p); assert!(b.res.is_empty(), "the paper waits for its tape"); }
    b.end_slot(109, vec![], 5_000, &p);
    let r = b.res.pop().expect("the paper is due 7 slots after the sale");
    let d = r.sale.clone().unwrap();
    assert_eq!((r.result, r.decs.len(), d.s, d.i, d.why, d.gap, d.lead_ms, d.xfer), ("sale", 2, 103, 10, None, 1, 9.0, false), "gap 1 slot; the decision was handed over (at 3,000 ns) 9 ms before the sale arrived");
    assert_eq!((d.prev, d.in_flight()), (Some((100, false, true, true)), "race"), "the previous decision's tries were NOT sent in slot 102 (max_tok): only the new ones, 9 ms old");
    // row 5 (5 tx behind the sale: index <= 15): behind the rival's buy at 14: the curve 56 <= 0.97 x 62 = 60.14: a fill, place 2,
    // one known bot ahead; the exit one slot later sees the 0.5 + 2 SOL of buying
    let c = r.cell(0, 5).unwrap();
    assert_eq!((c.fill, c.place, c.fs, c.vs0, c.followers), (true, 2, 103, 56e9, 2));
    assert!(c.pnl[0] > c.pnl[1] && c.pnl[1] > c.pnl[2] && c.pnl[0] > 0.0, "followers x1.0 / 0.8 / 0.6: {:?}", c.pnl);
    assert_eq!((r.rivals_ahead(5, &|_| false), r.rivals_ahead(-1, &|_| false), r.rivals_ahead(5, &|k| *k == w(0xF1)), r.rivals_ahead(40, &|k| *k == w(0xF1))), ((1, 1.0), (1, 1.0), (1, 1.0), (2, 1.5)));
    assert_eq!(r.behind.iter().map(|b| (b.0, b.1, b.2, b.4)).collect::<Vec<_>>(), vec![(w(0xD1), 14, 1.0, true), (w(0xF1), 40, 0.5, false)]);
    // the next-slot row and the 5-slot exit are there too
    assert!(r.cell(0, -1).unwrap().fill && r.cell(0, -1).unwrap().fs == 104 && r.cell(1, 10).unwrap().fill);
    let j = r.json(&|_| false);
    assert_eq!((j["dump"]["gap"].as_u64(), j["dump"]["in_flight"].as_str(), j["dump"]["first_send_slot"].as_bool(), j["dump"]["lead_ms"].as_f64(), j["dump"]["prev"]["sent"].as_bool(), j["dump"]["crossed"].as_bool()), (Some(1), Some("race"), Some(true), Some(9.0), Some(false), Some(true)));
    assert_eq!((j["fills"]["5|0.2"]["rivals_ahead"].as_u64(), j["fills"]["5|0.2"]["place"].as_u64(), j["fills_x5"]["5|0.2"]["fill"].as_bool(), j["score"]["us"].as_u64(), j["score"]["level"].as_f64(), j["score"]["window"].as_u64()), (Some(1), Some(2), Some(true), Some(7), Some(0.97), Some(8)));
    assert_eq!((j["decisions"].as_array().unwrap().len(), j["slots"].as_array().unwrap().len(), j["behind"][0][4].as_str(), j["rivals_ahead"][0][1].as_u64(), j["kind"].as_str()), (2, 3, Some("riv"), Some(1), Some("hm1")));
    // THE FRESH-ARM CLASSES: two or more slots after the deciding state = "new"; the first send slot with the previous decision's
    // tries sent and passing = "old"; a decision handed over before the sale = "race", after it = "none"
    let mk = |gap: u64, lead: f64, prev: Option<(u64, bool, bool, bool)>| h1::Sale { gap, lead_ms: lead, prev, ..d.clone() }.in_flight();
    assert_eq!((mk(2, -5.0, None), mk(1, 3.0, Some((1, true, true, true))), mk(1, 3.0, Some((1, true, false, true))), mk(1, 3.0, None), mk(1, -3.0, None), mk(1, -3.0, Some((1, true, true, false)))), ("new", "old", "race", "race", "none", "none"));
    // ONE PAPER POSITION: tokens 6 and 7 armed after 200; both holders sell in slot 202 far enough for the limit: the first takes the
    // position at every row, the second is "position_open"; with max_pos 2 both fill
    for max_pos in [1u32, 2] {
        let pp = h1::Params { max_pos, ..p };
        let mut b = h1::Book::new(0.2);
        b.end_slot(200, vec![([6; 32], Some(dec(6, h, 200, 8, 0, 0.004, 60e9))), ([7; 32], Some(dec(7, h, 200, 8, 0, 0.003, 60e9)))], 0, &pp);
        b.end_slot(201, vec![], 0, &pp);
        bsell(&mut b, 6, h, 202, 10, 60.0, 54.0, 7.8e13, 0.0, 0); bsell(&mut b, 7, h, 202, 20, 60.0, 54.0, 7.8e13, 1e13, 0);
        for s in 202..209 { b.end_slot(s, vec![], 0, &pp); }
        let mut r = std::mem::take(&mut b.res); r.sort_by_key(|r| r.decs[0].mint[0]);
        assert_eq!((r.len(), r[0].cell(0, 10).unwrap().fill, r[1].cell(0, 10).unwrap().fill, r[1].cell(0, 10).unwrap().why, r[1].sale.as_ref().unwrap().gap, r[1].sale.as_ref().unwrap().in_flight()),
            (2, true, max_pos == 2, if max_pos == 2 { "" } else { "position_open" }, 2, "new"));
    }
    // NOT A SALE: the holder at more than half its bag; another wallet's sell; a sale in a slot that was not sent ("max_tok": no paper fill)
    let mut b = h1::Book::new(0.2);
    b.end_slot(300, vec![([8; 32], Some(dec(8, h, 300, 8, 0, 0.004, 60e9))), ([9; 32], Some(dec(9, h, 300, 8, 0, 0.003, 60e9)))], 0, &h1::Params { max_tok: 1, ..p });
    bsell(&mut b, 8, h, 301, 5, 60.0, 58.0, 7.8e13, 4.0e13, 0); bsell(&mut b, 8, w(0x77), 301, 6, 58.0, 50.0, 9e13, 0.0, 0);
    assert_eq!((b.armed_now(), b.pending()), (2, 0), "51% of the bag left: the holder check would not pass");
    bsell(&mut b, 9, h, 301, 9, 60.0, 50.0, 7.8e13, 3.9e13, 0);
    assert_eq!(b.pending(), 1, "exactly half: the ceiling is met");
    b.finish(301, 1);
    let r = b.res.iter().find(|r| r.result == "sale").unwrap();
    assert_eq!((r.sale.as_ref().unwrap().why, r.cell(0, 10).unwrap().fill, r.cell(0, 10).unwrap().why, b.res.iter().filter(|r| r.result == "run_end").count()), (Some("max_tok"), false, "max_tok", 1));
    // A TRANSFER OUT is a "sale" for the holder check; the price did not move: the paper's limit decides (no fill)
    let mut b = h1::Book::new(0.2);
    b.end_slot(400, vec![([8; 32], Some(dec(8, h, 400, 8, 0, 0.004, 60e9)))], 0, &p);
    b.xfer(&[8; 32], &h, 401, 3, 0, 7.8e13, 0.0, 60.0, &FxHashSet::default);
    b.finish(401, 1);
    let r = &b.res[0];
    assert_eq!((r.sale.as_ref().unwrap().xfer, r.cell(0, 10).unwrap().fill, r.cell(0, 10).unwrap().why), (true, false, "limit"));
}

fn htx(slot: u64, idx: u32, payer: Pk, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) -> arbx::feeds::Hm1Tx {
    arbx::feeds::Hm1Tx { slot, idx, t_rx: 1_796_000_000_000_000_000 + slot * 400_000_000 + idx as u64, ok: true, payer, trades, creates, ..Default::default() }
}
fn eng() -> h1::Engine {
    let m = h1::Model::from_bytes(&serde_json::to_vec(&tmodel()).unwrap()).unwrap();
    h1::Engine::new(m, h1::Hist::from_bytes(&thist(&[w(0xB0)])).unwrap(), h1::Params::DEFAULT, 0.2, USER)
}

/// THE WORKER'S ENGINE: a slot is taken when a tx of a newer slot arrives, its txs in block order whatever their arrival order, a
/// tx seen twice once, a straggler of the slot just closed still booked; the tap's record: the tips, the transfers, our own trades,
/// the other payers' failed tries; the decision's scoring time is measured
#[test]
fn dip62n_hm1_engine_batches_slots() {
    let mut e = eng();
    e.keep_cands = true;
    let mut tk = Tk::new(1);
    let h = w(0x61);
    let dev = tk.buy(CREATOR, 3 * S / 10);
    assert!(e.tx(htx(1000, 1, CREATOR, vec![dev], vec![tk.create()]), &|| 0).is_none());
    // slot 1001: the holder's 3.3 SOL buy (index 9: a relayed tx with a tip to a tip account and a "noz..." account, CU price 777)
    // ARRIVES BEFORE the 5 small buys (indexes 2..6), and once more as a duplicate
    let small: Vec<TradeEvent> = (0..5u8).map(|i| tk.buy(w(0xE0 + i), S)).collect();
    let big = tk.buy(h, 33 * S / 10);
    let noz: Pk = bs58::decode(format!("noz{}", "1".repeat(40))).into_vec().unwrap().try_into().unwrap();
    let mut x = htx(1001, 9, w(0x99), vec![big.clone()], vec![]);
    x.cup = Some(777); x.sol_up = vec![([0x77; 32], 100_000), (noz, 50_000), ([0x55; 32], 9_000_000)];
    // the same tx moves 2.5% of supply from another wallet to a fresh one (a transfer: both are booked: the sender traded the token,
    // the receiver holds >= 2%) and 0.5% to a second fresh one (left out: it never traded the token and holds under 2%, the study's
    // rule), and reports the buyer's own account (not a transfer: its trade explains it) and the curve's (never a holder)
    x.tb = vec![(tk.mint, w(0xE0), small[0].tok, small[0].tok - 30_000_000_000_000), (tk.mint, w(0x31), 0, 25_000_000_000_000), (tk.mint, w(0x32), 0, 5_000_000_000_000), (tk.mint, h, 0, big.tok), (tk.mint, tk.launch.bonding_curve, 5, 1)];
    let first = e.tx(x.clone(), &|| 0);
    assert_eq!(first.map(|p| (p.slot, p.items.len())), Some((1001, 0)), "slot 1000 closed: nothing to arm (the curve is under 31 SOL)");
    assert!(e.tx(x, &|| 0).is_none());
    for (i, t) in small.iter().enumerate().rev() { assert!(e.tx(htx(1001, 2 + i as u32, t.user, vec![t.clone()], vec![]), &|| 0).is_none()); }
    // another payer's failed pre-send try on the token; our own failed try is not counted
    let fail = |payer: Pk, light: bool| arbx::feeds::Hm1Tx { slot: 1001, idx: 30, t_rx: 0, ok: false, payer, light, keys: vec![payer, [9; 32], tk.mint], ..Default::default() };
    e.tx(arbx::feeds::Hm1Tx { idx: 31, ..fail(w(0xD1), true) }, &|| 0); e.tx(arbx::feeds::Hm1Tx { idx: 32, ..fail(USER, false) }, &|| 0);
    // OUR OWN buy at index 40: the curve moves, we are no holder
    let ours = tk.buy(USER, S / 5);
    e.tx(htx(1001, 40, USER, vec![ours.clone()], vec![]), &|| 0);
    // the first tx of slot 1002 closes 1001: the holder (7.8%) is armed
    let other = tk.buy(w(0xF1), S / 10);
    let plan = e.tx(htx(1002, 3, w(0xF1), vec![other], vec![]), &|| 5_000).expect("slot 1001 closed");
    assert_eq!((plan.slot, plan.items.len(), e.st.dup, e.st.trades, e.st.fails, e.st.xfers, e.st.xfers_small, e.st.states, e.st.slots), (1002, 1, 1, 7, 1, 2, 2, 1, 2), "2 transfers booked; 2 rows left out: the small one to a wallet that never traded, the curve's own");
    let d = &plan.items[0].dec;
    assert_eq!((d.holder, d.s, d.n, d.r, d.k, d.rank, d.ncand, plan.items[0].send, plan.items[0].new_chain), (h, 1001, 8, 1, 4, 0, 4, true, true));
    assert!(d.bag == big.tok as f64 && d.vref == ours.vsol as f64 && d.vt_raw == ours.vtok && d.ceiling() == big.tok / 2 && (d.limit() - 0.94 * ours.vsol as f64).abs() < 1.0, "the curve as the chain has it, our own buy included");
    assert!(d.us < 5_000_000, "the scoring time is measured ({} us)", d.us);
    // what the features saw: block order (the holder bought LAST of the six), the relay flag, the tip (the two tip accounts, not the
    // third account), the CU price; the transfer's receiver; the rival payer; not our wallet
    let xh = e.cands.iter().find(|q| q.holder == h).unwrap();
    let at = |n: &str| xh.x[h1::FEAT.iter().position(|q| *q == n).unwrap()];
    let lg = |x: f64| x.ln_1p() as f32;
    assert_eq!((at("h_relay"), at("h_cup"), at("h_tip"), at("h_firstsol"), at("riv25"), at("rivlh25"), at("ubuy"), at("h_xfer_in")), (1.0, lg(777.0), lg(150.0), lg(3.3), 1.0, 1.0, lg(7.0), 0.0));
    assert_eq!((e.feat.bal(&tk.mint, &w(0x31)), e.feat.bal(&tk.mint, &USER), e.feat.bal(&tk.mint, &w(0xE0)).map(|b| (b * 1e6).round() as u64)), (Some(25_000_000.0), None, Some(small[0].tok - 30_000_000_000_000)));
    assert_eq!(e.feat.bal(&tk.mint, &w(0x32)), None);
    // A STRAGGLER of slot 1001 after it closed: booked (never dropped), counted; a tx two slots old: dropped
    let late = tk.buy(w(0xF2), S / 10);
    assert!(e.tx(htx(1001, 60, w(0xF2), vec![late], vec![]), &|| 0).is_none());
    assert!(e.tx(htx(1000, 60, w(0xF3), vec![], vec![]), &|| 0).is_none());
    assert_eq!((e.st.late, e.feat.bal(&tk.mint, &w(0xF2)).is_some()), (2, true));
    // A MAYHEM LAUNCH is not followed: its trades are an unknown token's
    let mut mz = Tk::new(7);
    let buy = mz.buy(w(1), 5 * S);
    let mut cx = htx(1002, 70, CREATOR, vec![buy], vec![mz.create()]);
    cx.mayhem = true;
    e.tx(cx, &|| 0);
    let p = e.tx(htx(1003, 1, w(0xF4), vec![], vec![]), &|| 0).unwrap();
    assert_eq!((e.st.mayhem, e.feat.tracked(&mz.mint), p.items.iter().any(|i| i.dec.mint == mz.mint)), (1, false, false));
    // OFF: the features go on, nothing is decided
    e.on = false; e.book.clear();
    let p = e.tx(htx(1004, 1, w(0xF4), vec![], vec![]), &|| 0).unwrap();
    assert!(p.items.is_empty() && e.book.armed_now() == 0);
}

/// THE FEED TAP's record (arbx::feeds::grpc::hm1_tx): a successful pump tx (balances before / after, lamports gained) and the
/// study's failed-tx test
#[test]
fn dip62n_hm1_tap_record() {
    use arbx::feeds::grpc::*;
    let pk = |s: &str| -> Pk { bs58::decode(s).into_vec().unwrap().try_into().unwrap() };
    assert_eq!(HM1_PUMP, pk("6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P"));
    assert_eq!(HM1_LIGHT, pk("L2TExMFKdjpN9kozasaurPirfHy9P8sbXoAN1qA3S95"));
    let mint = bs58::encode([5u8; 32]).into_string();
    let (o1, o2) = (bs58::encode([1u8; 32]).into_string(), bs58::encode([2u8; 32]).into_string());
    let tb = |i: u32, o: &str, a: &str| PbTokenBalance { account_index: i, mint: mint.clone(), owner: o.into(), ui_token_amount: Some(PbUiAmount { decimals: 6, amount: a.into() }), program_id: String::new() };
    let keys = vec![vec![9u8; 32], vec![11u8; 32], vec![12u8; 32], HM1_PUMP.to_vec(), HM1_LIGHT.to_vec(), vec![13u8; 32]];
    let ix = |p: u32| PbIx { program_id_index: p, accounts: vec![], data: vec![] };
    let pb = |ixs: Vec<PbIx>| PbTransaction { signatures: vec![], message: Some(PbMessage { account_keys: keys.clone(), instructions: ixs, ..Default::default() }) };
    let tx = arbx::tx::Tx { cu_price_micro: Some(777), ..Default::default() };
    let ev = TradeEvent { mint: [5u8; 32], sol: 1, tok: 2, buy: true, user: [9u8; 32], vsol: 3, vtok: 4, fbps: 0, cbps: 0 };
    let x = arbx::feeds::ExecInfo { index: 7, fee: 5000, ok: true, trades: vec![ev], creates: vec![], mayhem: false };
    // a successful tx: account 1 closed (900 -> gone), account 2 500 -> 700, account 5 unchanged (left out); lamports up on keys 1 and 5
    let m = PbMeta { pre_token_balances: vec![tb(1, &o1, "900"), tb(2, &o2, "500"), tb(5, &o2, "40")], post_token_balances: vec![tb(2, &o2, "700"), tb(5, &o2, "40")],
        pre_balances: vec![100, 10, 10, 0, 0, 7], post_balances: vec![50, 30, 10, 0, 0, 9], ..Default::default() };
    let h = hm1_tx(99, 7, 123, true, &m, &pb(vec![ix(3)]), &tx, Some(&x), &[], &[]).unwrap();
    assert_eq!((h.slot, h.idx, h.t_rx, h.ok, h.payer, h.cup, h.trades.len()), (99, 7, 123, true, [9u8; 32], Some(777), 1));
    assert_eq!(h.tb, vec![([5u8; 32], [1u8; 32], 900, 0), ([5u8; 32], [2u8; 32], 500, 700)]);
    assert_eq!(h.sol_up, vec![([11u8; 32], 20), ([13u8; 32], 2)]);
    // a v1 transaction's price field is its total fee, not a CU price: none
    assert_eq!(hm1_tx(99, 7, 123, true, &m, &pb(vec![ix(3)]), &arbx::tx::Tx { cu_price_micro: Some(777), v1: true, ..Default::default() }, Some(&x), &[], &[]).unwrap().cup, None);
    // no pump event: nothing
    assert!(hm1_tx(99, 7, 123, true, &m, &pb(vec![ix(3)]), &tx, None, &[], &[]).is_none());
    // a Mayhem launch says so
    let xm = arbx::feeds::ExecInfo { mayhem: true, ..x.clone() };
    assert!(hm1_tx(99, 7, 123, true, &m, &pb(vec![ix(3)]), &tx, Some(&xm), &[], &[]).unwrap().mayhem && !h.mayhem);
    // FAILED txs. Custom 6002 on a pump instruction: kept (light false); the same with a Sell log: dropped; Custom 6001 without Lighthouse: dropped
    let err = |c: u32| { let mut b = vec![8u8, 0, 0, 0, 2, 25, 0, 0, 0]; b.extend(c.to_le_bytes()); Some(PbTxError { err: b }) };
    let mf = |c: u32, logs: &[&str]| PbMeta { err: err(c), log_messages: logs.iter().map(|s| s.to_string()).collect(), ..Default::default() };
    let f = hm1_tx(5, 1, 9, false, &mf(6002, &["Program log: Instruction: Buy"]), &pb(vec![ix(3)]), &tx, None, &[], &[]).unwrap();
    assert_eq!((f.ok, f.light, f.keys.len(), f.payer), (false, false, 6, [9u8; 32]));
    assert!(hm1_tx(5, 1, 9, false, &mf(6042, &[]), &pb(vec![ix(3)]), &tx, None, &[], &[]).is_some());
    assert!(hm1_tx(5, 1, 9, false, &mf(6002, &["Program log: Instruction: Sell"]), &pb(vec![ix(3)]), &tx, None, &[], &[]).is_none());
    assert!(hm1_tx(5, 1, 9, false, &mf(6001, &[]), &pb(vec![ix(3)]), &tx, None, &[], &[]).is_none());
    assert!(hm1_tx(5, 1, 9, false, &mf(6002, &[]), &pb(vec![ix(5)]), &tx, None, &[], &[]).is_none(), "6002 without pump among the programs");
    // Lighthouse among the programs (top level, or inner): kept whatever the code
    assert!(hm1_tx(5, 1, 9, false, &mf(6001, &[]), &pb(vec![ix(4), ix(3)]), &tx, None, &[], &[]).unwrap().light);
    let mut mi = mf(1, &[]);
    mi.inner_instructions = vec![PbInnerIxs { index: 0, instructions: vec![PbInnerIx { program_id_index: 4, accounts: vec![], data: vec![], stack_height: None }] }];
    assert!(hm1_tx(5, 1, 9, false, &mi, &pb(vec![ix(5)]), &tx, None, &[], &[]).unwrap().light);
    // the build of one record is cheap (it runs on the feed's thread when HM1 is on): measured here, printed
    let t0 = Instant::now();
    for _ in 0..20_000 { std::hint::black_box(hm1_tx(99, 7, 123, true, &m, &pb(vec![ix(3)]), &tx, Some(&x), &[], &[])); }
    eprintln!("dip62n hm1 tap: {:.2} us per successful pump tx record (3 token balances; the test also builds the protobuf each time)", t0.elapsed().as_micros() as f64 / 20_000.0);
}

// ---- the engine ---------------------------------------------------------------------------------------------------------

#[test]
fn dip62n_hm1_flags() {
    assert_eq!(cfg(&ON).unwrap().unwrap().hm1, HCfg::default());
    assert!(!HCfg::default().on() && cfg(&ON).unwrap().unwrap().json().get("dip62n").is_none());
    // the preload flag gives the arm; the defaults: 0.20 SOL, 4 tries per slot; the history file is the preload's name + ".hist"
    let c = cfg(&hflags(&ON, "/x/hm1.json", &[])).unwrap().unwrap();
    assert_eq!(c.hm1, HCfg { preload: Some("/x/hm1.json".into()), size: 200_000_000, k: 4 });
    assert_eq!((c.hm1.hist_path().as_deref(), c.json()["dip62n"].clone()), (Some("/x/hm1.json.hist"), serde_json::json!({"preload": "/x/hm1.json", "hist": "/x/hm1.json.hist", "size": 200_000_000, "k": 4})));
    let c = cfg(&hflags(&ON, "/x/hm1.json", &["--presend-live-hm1-size-sol", "0.35", "--presend-live-hm1-k", "6"])).unwrap().unwrap();
    assert_eq!((c.hm1.size, c.hm1.k), (350_000_000, 6));
    // refused
    let e = |x: &[&str]| format!("{:#}", cfg(x).err().expect("refused"));
    assert!(e(&["--presend-live-hm1-preload", "/x/h.json"]).contains("--presend-live-predl7 on"));
    let on = |x: &[&'static str]| { let mut v = ON.to_vec(); v.extend(x); v };
    assert!(e(&on(&["--presend-live-hm1-size-sol", "0.2"])).contains("needs --presend-live-hm1-preload"));
    assert!(e(&on(&["--presend-live-hm1-k", "4"])).contains("needs --presend-live-hm1-preload"));
    assert!(e(&hflags(&ON, "/x/h.json", &["--presend-live-hm1-size-sol", "2.5"])).contains("(0, 2]"));
    assert!(e(&hflags(&ON, "/x/h.json", &["--presend-live-hm1-size-sol", "0"])).contains("(0, 2]"));
    assert!(e(&hflags(&ON, "/x/h.json", &["--presend-live-hm1-size-sol", "1.5"])).contains("--max-sol"), "the test run sends with --max-sol 1");
    assert!(e(&hflags(&ON, "/x/h.json", &["--presend-live-hm1-size-sol", "x"])).contains("not a number"));
    assert!(e(&hflags(&ON, "/x/h.json", &["--presend-live-hm1-k", "0"])).contains("1..50"));
    assert!(e(&hflags(&ON, "/x/h.json", &["--presend-live-hm1-k", "51"])).contains("1..50"));
    assert!(e(&on(&["--presend-live-hm1-preload"])).contains("needs a value"));
    // the start-up flag check knows every flag (it reads the names from pslive.rs's text)
    assert_eq!(D62NFLAGS, ["--presend-live-hm1-preload", "--presend-live-hm1-size-sol", "--presend-live-hm1-k"]);
    let a: Vec<String> = ["snipe_engine", "--presend-live", "--presend-live-predl7", "on", "--presend-live-hm1-preload", "/x/h.json", "--presend-live-hm1-size-sol", "0.2", "--presend-live-hm1-k", "4"].iter().map(|x| x.to_string()).collect();
    assert!(crate::check_flags(&a).is_ok(), "{:?}", crate::check_flags(&a));
    let b: Vec<String> = ["snipe_engine", "--presend-live", "--presend-live-hm1-preloads", "/x/h.json"].iter().map(|x| x.to_string()).collect();
    assert!(crate::check_flags(&b).is_err(), "a misspelt flag is still refused");
}

/// EVERY HOT KEY, pure: the table (names, the frozen defaults, ranges), each key accepted at its range ends and refused outside
#[test]
fn dip62n_hm1_keys_parse() {
    assert_eq!(PKEYS.len(), NP);
    assert_eq!(PKEYS.iter().map(|k| k.name).collect::<Vec<_>>(), ["hm1_cut", "hm1_curve_min", "hm1_curve_max", "hm1_bag_curve", "hm1_holders", "hm1_sold", "hm1_k", "hm1_max_pos", "hm1_max_tok", "hm1_max_fills", "hm1_fee_budget", "hm1_loss_cap", "hm1_snap_slots", "hm1_bag_share", "hm1_read_ms", "hm1_read_rps"]);
    // the start values = the frozen setting (out/FROZEN.txt primary "A": cut 2e-4, 4 tries, 1 position, 3 tokens per slot)
    let v = Vals::start(4);
    assert_eq!(v.num, [2e-4, 31.0, 100.0, 0.97, 4.0, 0.5, 4.0, 1.0, 3.0, 30.0, 0.30, 0.30, 150.0, 0.90, 400.0, 1.0]);
    assert_eq!((v.version, v.levels, v.windows, v.verify, Vals::cut_of(b'A'), Vals::cut_of(b'B')), (b'A', [true; 3], [true; 2], pshm1::V_READ, 2e-4, 6e-4));
    let p = v.params(250_000_000, 9_400);
    assert_eq!(p, h1::Params { size: 0.25, ..h1::Params::DEFAULT });
    assert_eq!(v.json(), serde_json::json!({"hm1_cut": 2e-4, "hm1_curve_min": 31.0, "hm1_curve_max": 100.0, "hm1_bag_curve": 0.97, "hm1_holders": 4, "hm1_sold": 0.5, "hm1_k": 4, "hm1_max_pos": 1, "hm1_max_tok": 3,
        "hm1_max_fills": 30, "hm1_fee_budget": 0.3, "hm1_loss_cap": 0.3, "hm1_version": "A", "hm1_levels": [0.97, 0.94, 0.90], "hm1_windows": [2, 8], "hm1_verify": "read", "hm1_snap_slots": 150, "hm1_bag_share": 0.9, "hm1_read_ms": 400, "hm1_read_rps": 1.0}));
    // every numeric key: its range ends pass, just outside fails, an integer key refuses a fraction, every key refuses a string
    for (i, k) in PKEYS.iter().enumerate() {
        let one = |x: serde_json::Value| h_parse(serde_json::json!({k.name: x}).to_string().as_bytes(), S).unwrap();
        assert_eq!((one(k.lo.into()).par[i], one(k.hi.into()).par[i]), (Kv::Val(k.lo), Kv::Val(k.hi)), "{}", k.name);
        for bad in [serde_json::json!(k.lo - 0.0001), serde_json::json!(k.hi + 0.0001), serde_json::json!("x"), serde_json::json!(true), serde_json::json!([1])] {
            let c = one(bad.clone());
            assert_eq!((c.par[i], c.errs.len(), c.errs[0].0), (Kv::Bad, 1, k.name), "{} {bad}", k.name);
        }
        if k.int { let c = one((k.lo + 0.5).into()); assert_eq!(c.par[i], Kv::Bad, "{}", k.name); assert!(c.errs[0].1.contains("an integer")); }
        assert_eq!(one(serde_json::Value::Null).par[i], Kv::Absent);
    }
    let c = h_parse(br#"{"hm1": "live", "hm1_size": 0.25, "hm1_exit_slots": 3, "hm1_version": "B", "hm1_levels": [0.94, 0.9], "hm1_windows": [8]}"#, S).unwrap();
    assert_eq!((c.mode, c.size, c.exit, c.version, c.levels, c.windows, c.errs.len()), (Kv::Val(Mode::Live), Kv::Val(250_000_000), Kv::Val(3), Kv::Val(b'B'), Kv::Val([false, true, true]), Kv::Val([false, true]), 0));
    let c = h_parse(br#"{"hm1": "off", "hm1_levels": [0.97], "hm1_windows": [2, 8], "hm1_verify": "off"}"#, S).unwrap();
    assert_eq!((c.mode, c.levels, c.windows, c.verify), (Kv::Val(Mode::Off), Kv::Val([true, false, false]), Kv::Val([true, true]), Kv::Val(pshm1::V_OFF)));
    assert_eq!((h_parse(br#"{"hm1_verify": "snapshot"}"#, S).unwrap().verify, h_parse(b"{}", S).unwrap().verify), (Kv::Val(pshm1::V_SNAP), Kv::Absent));
    assert_eq!(h_parse(br#"{"hm1_verify": "read"}"#, S).unwrap().verify, Kv::Val(pshm1::V_READ));
    // refused: a mode that is none, a size above --max-sol (1 SOL in the tests) / 0, exit 0 / 41, a version that is none, a level /
    // a window the model has no model for, an empty list, a value twice, not a list
    let bad = |s: &str, key: &str| { let c = h_parse(s.as_bytes(), S).unwrap(); assert!(c.errs.len() == 1 && c.errs[0].0 == key, "{s}: {:?}", c.errs); };
    bad(r#"{"hm1": "on"}"#, "hm1"); bad(r#"{"hm1": 1}"#, "hm1");
    bad(r#"{"hm1_size": 1.5}"#, "hm1_size"); bad(r#"{"hm1_size": 0}"#, "hm1_size"); bad(r#"{"hm1_size": "big"}"#, "hm1_size");
    bad(r#"{"hm1_exit_slots": 0}"#, "hm1_exit_slots"); bad(r#"{"hm1_exit_slots": 41}"#, "hm1_exit_slots"); bad(r#"{"hm1_exit_slots": 1.5}"#, "hm1_exit_slots");
    bad(r#"{"hm1_version": "C"}"#, "hm1_version"); bad(r#"{"hm1_version": 1}"#, "hm1_version");
    bad(r#"{"hm1_levels": [0.95]}"#, "hm1_levels"); bad(r#"{"hm1_levels": []}"#, "hm1_levels"); bad(r#"{"hm1_levels": [0.97, 0.97]}"#, "hm1_levels"); bad(r#"{"hm1_levels": 0.97}"#, "hm1_levels"); bad(r#"{"hm1_levels": [1.0]}"#, "hm1_levels");
    bad(r#"{"hm1_verify": "on"}"#, "hm1_verify"); bad(r#"{"hm1_verify": false}"#, "hm1_verify");
    bad(r#"{"hm1_windows": [4]}"#, "hm1_windows"); bad(r#"{"hm1_windows": []}"#, "hm1_windows"); bad(r#"{"hm1_windows": "8"}"#, "hm1_windows");
    assert_eq!(h_parse(br#"{"hm1_size": 2.0}"#, 3 * S).unwrap().size, Kv::Val(2 * S));
    assert!(h_parse(b"[1]", S).is_err() && h_parse(b"{", S).is_err());
    let c = h_parse(b"{}", S).unwrap();
    assert!(c.mode == Kv::Absent && c.size == Kv::Absent && c.par.iter().all(|x| *x == Kv::Absent) && c.version == Kv::Absent && c.levels == Kv::Absent);
}

/// THE KEYS ON THE ENGINE: absent = log; a "live" at the run's FIRST read is HELD; log -> live works; off; a bad value keeps the old
/// one with a refusal record; every rule key reaches the worker's parameters; absent again = the start values; the cross rule
#[test]
fn dip62n_hm1_mode_and_param_keys() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let hf = hfile("keys", &[]);
    let mut c = Ctx::with(cfg(&hflags(&GUARDED, &hf, &[])).unwrap().unwrap());
    assert!(hst(&mut c).running() && hst(&mut c).loaded);
    assert_eq!((hst(&mut c).mode, hst(&mut c).held, hst(&mut c).size, hst(&mut c).exit, hst(&mut c).v), (Mode::Log, false, 200_000_000, 1, Vals::start(4)), "LOG at the start");
    let s = c.ev("presend_live_hm1_start");
    assert_eq!((s.len(), s[0]["mode"].as_str(), s[0]["running"].as_bool(), s[0]["cfg"]["k"].as_u64(), s[0]["cfg"]["p"]["hm1_cut"].as_f64(), s[0]["model"]["trees"]["p8"].as_u64(), s[0]["history"]["wallets"].as_u64()), (1, Some("log"), Some(true), Some(4), Some(2e-4), Some(1), Some(1)));
    assert_eq!(c.ev("presend_live_hm1_preload").iter().filter(|r| r["ok"] == true && r["start"] == true).count(), 2);
    assert!(c.lines.iter().any(|l| l.contains("DIP62N HM1 (arm kind \"hm1\", the HOLDER MODEL)") && l.contains("LOG at the start")));
    // THE FIRST READ carries "live": held at log, said once
    ctl(&mut c, r#"{"hm1": "live"}"#);
    assert_eq!((hst(&mut c).mode, hst(&mut c).held), (Mode::Log, true));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "hm1" && r["err"] == "held" && r["dip62n"] == true));
    assert!(c.lines.iter().any(|l| l.contains("\"hm1\": \"live\" HELD at log")));
    ctl(&mut c, r#"{"hm1": "live"}"#);
    assert_eq!(hst(&mut c).mode, Mode::Log, "still held");
    assert!(c.p.status().contains("DIP62N HM1 LOG (live HELD)"), "{}", c.p.status());
    // "log", then "live": LIVE, with a size and an exit
    ctl(&mut c, r#"{"hm1": "log"}"#);
    assert_eq!((hst(&mut c).mode, hst(&mut c).held), (Mode::Log, false));
    ctl(&mut c, r#"{"hm1": "live", "hm1_size": 0.25, "hm1_exit_slots": 3}"#);
    assert_eq!((hst(&mut c).mode, hst(&mut c).size, hst(&mut c).exit), (Mode::Live, 250_000_000, 3));
    let r = c.ev("presend_live_ledger_mode").into_iter().rfind(|r| r["ok"] == true && r.get("dip62n").is_some()).unwrap();
    assert_eq!((r["dip62n"]["hm1"].as_str(), r["dip62n"]["hm1_size"].as_f64(), r["dip62n"]["hm1_exit_slots"].as_u64(), r["was"]["dip62n"]["hm1"].as_str()), (Some("live"), Some(0.25), Some(3), Some("log")));
    assert!(c.lines.iter().any(|l| l.contains("LEDGER MODES dip62n: hm1 \"log\" -> \"live\"") && l.contains("LIVE: real PD7-style windows")));
    assert_eq!((c.p.fs_map().get("hm1"), c.p.fs_map().get("hm1_size"), c.p.fs_map().get("hm1_exit_slots"), c.p.fs_map().get("hm1_cut"), c.p.fs_map().get("hm1_version")), (Some(&serde_json::json!("live")), Some(&serde_json::json!(0.25)), Some(&serde_json::json!(3)), Some(&serde_json::json!(2e-4)), Some(&serde_json::json!("A"))));
    // a bad value: refused (a record and a line each), the old ones stay
    let n0 = c.ev("presend_live_ledger_mode").len();
    ctl(&mut c, r#"{"hm1": "on", "hm1_size": 1.5, "hm1_exit_slots": 41, "hm1_cut": 9, "hm1_levels": [0.5]}"#);
    assert_eq!((hst(&mut c).mode, hst(&mut c).size, hst(&mut c).exit, hst(&mut c).ctl_errors, hst(&mut c).v), (Mode::Live, 250_000_000, 3, 5, Vals::start(4)));
    assert_eq!(c.ev("presend_live_ledger_mode").len(), n0 + 5);
    assert!(c.lines.iter().any(|l| l.contains("\"hm1_cut\" REFUSED")));
    // OFF; then every rule key at once: the worker's parameters follow (the size scales the EV)
    ctl(&mut c, r#"{"hm1": "off"}"#);
    assert_eq!((hst(&mut c).mode, hst(&mut c).size, hst(&mut c).exit), (Mode::Off, 200_000_000, 1), "the absent keys are back at the start values");
    ctl(&mut c, r#"{"hm1": "log", "hm1_version": "B", "hm1_curve_min": 35, "hm1_curve_max": 90, "hm1_bag_curve": 0.9, "hm1_holders": 2, "hm1_sold": 0.6, "hm1_levels": [0.94, 0.90], "hm1_windows": [2], "hm1_k": 6, "hm1_max_pos": 2, "hm1_max_tok": 5,
        "hm1_max_fills": 7, "hm1_fee_budget": 0.05, "hm1_loss_cap": 0.08, "hm1_size": 0.5}"#);
    let want = h1::Params { cand: h1::CandP { vs_lo: 35.0, vs_hi: 90.0, bag_curve: 0.9, holders: 2 }, cut: 6e-4, levels: [false, true, true], windows: [true, false], k: 6, sold: 0.6, max_tok: 5, max_pos: 2, size: 0.5, fail_fee: c.p.cfg.fail_fee() as f64 / 1e9 };
    assert_eq!(c.p.hm1_params_test(), Some(want), "version B's cut (0.0006) and every key");
    assert_eq!((hst(&mut c).v.num[9], hst(&mut c).v.num[10], hst(&mut c).v.num[11], hst(&mut c).v.version), (7.0, 0.05, 0.08, b'B'));
    // "hm1_cut" given: it overrides the version's
    ctl(&mut c, r#"{"hm1_version": "B", "hm1_cut": 0.001}"#);
    assert_eq!((hst(&mut c).v.num[0], hst(&mut c).v.version, hst(&mut c).mode), (0.001, b'B', Mode::Log));
    // the cross rule: the band's low edge at or above its high edge: both keys refused, both stay
    ctl(&mut c, r#"{"hm1_curve_min": 60, "hm1_curve_max": 50}"#);
    assert_eq!((hst(&mut c).v.num[1], hst(&mut c).v.num[2]), (31.0, 100.0));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "hm1_curve_max"));
    // no key: the start values (log, version A)
    ctl(&mut c, "{}");
    assert_eq!((hst(&mut c).mode, hst(&mut c).v, hst(&mut c).size, c.p.hm1_params_test()), (Mode::Log, Vals::start(4), 200_000_000, Some(h1::Params { fail_fee: c.p.cfg.fail_fee() as f64 / 1e9, ..h1::Params::DEFAULT })));
    // not JSON: nothing changes
    c.p.hm1_ctl_apply(h_parse(b"{", S), "test");
    assert_eq!(hst(&mut c).mode, Mode::Log);
    assert!(hst(&mut c).key_changes["hm1"] == 3 && hst(&mut c).key_refused["hm1_cut"] == 1, "{:?}", hst(&mut c).key_changes);
    let f = c.p.hm1_finish().unwrap();
    assert_eq!((f["mode"].as_str(), f["running"].as_bool(), f["params"]["hm1_k"].as_u64(), f["key_refused"]["hm1_size"].as_u64()), (Some("log"), Some(true), Some(4), Some(1)));
    rm(&hf);

    // A PRELOAD THAT DOES NOT LOAD: the arm does not run (no decision, no record), the run goes on; the keys are still read
    let bad = std::env::temp_dir().join(format!("dip62n_hm1_bad_{}.json", std::process::id())).to_string_lossy().into_owned();
    std::fs::write(&bad, b"{not json").unwrap();
    let mut c = Ctx::with(cfg(&hflags(&GUARDED, &bad, &[])).unwrap().unwrap());
    assert!(!hst(&mut c).running() && c.lines.iter().any(|l| l.contains("the model file did NOT load")) && c.lines.iter().any(|l| l.contains("the hist file did NOT load")));
    assert_eq!(c.ev("presend_live_hm1_preload").iter().filter(|r| r["ok"] == false).count(), 2);
    let (_tk, _) = htoken(&mut c, 1, 1000, w(0x61));
    c.clock(1012);
    assert!(c.ev("presend_live_hm1_arm").is_empty() && c.p.status().contains("NOT RUNNING"));
    let _ = std::fs::remove_file(&bad);
}

/// OFF (no preload flag) = dip62m: no HM1 state key, the same filter-state map, no status part, no run_end part, no record, no line;
/// the PD7 window's sender struct carries nothing of it
#[test]
fn dip62n_hm1_off_is_dip62m() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let hf = hfile("off", &[]);
    let mut a = Ctx::with(cfg(&GUARDED).unwrap().unwrap());
    let mut b = Ctx::with(cfg(&hflags(&GUARDED, &hf, &[])).unwrap().unwrap());
    assert!(!a.p.hm1_on() && a.p.hm1_fs().is_empty() && a.p.hm1_finish().is_none() && a.p.hm1_status().is_empty() && !a.pd().h.running());
    // the same tape through both: without the flag no key of the arm exists and the filter state is the flagged run's minus the arm's keys
    let h = w(0x61);
    for c in [&mut a, &mut b] { let (mut tk, tok) = htoken(c, 1, 1000, h); c.clock(1011); let e = tk.sell_tok(h, tok); c.tx(1012, 5, vec![e], vec![]); c.clock(1021); c.clock(1022); }
    let (fa, mut fb) = (a.p.fs_map(), b.p.fs_map());
    assert!(fa.keys().all(|k| !k.starts_with("hm1")), "{fa:?}");
    let own: Vec<String> = fb.keys().filter(|k| k.starts_with("hm1")).cloned().collect();
    assert_eq!(own.len(), 23, "mode, size, exit, version, levels, windows, verify and the 16 numbers: {own:?}");
    for k in &own { fb.remove(k); }
    assert_eq!(fa, fb, "without its keys the filter state (and so its hash) is the no-flag run's");
    assert!(!a.p.status().contains("DIP62N") && b.p.status().contains("DIP62N HM1 LOG"));
    assert!(a.recs.iter().all(|r| !r["ev"].as_str().unwrap_or("").contains("hm1") && r.get("dip62n").is_none()) && a.lines.iter().all(|l| !l.contains("HM1")));
    assert_eq!((b.ev("presend_live_hm1_arm").len(), b.ev("presend_live_hm1_result").len()), (1, 1));
    // the same record kinds, one for one, apart from the arm's own (the parity tapes compare their contents: dip62n_hm1_log_changes_nothing_else)
    let kinds = |c: &Ctx| -> Vec<String> { c.recs.iter().map(|r| r["ev"].as_str().unwrap_or("").to_string()).filter(|e| !e.starts_with("presend_live_hm1_")).collect() };
    assert_eq!(kinds(&a), kinds(&b));
    assert!(cfg(&GUARDED).unwrap().unwrap().json().get("dip62n").is_none());
    rm(&hf);
}

/// LOG (the shadow): HM1 sends nothing and writes the arm and result records: the decisions with their scores and scoring time, the
/// armed slots, the holder's sale with the slot gap / the lead / were tries in flight, the paper at PD7's rows with both exits and
/// the x0.8 haircut, the known bots that bought behind the sale ahead of our place, the tries' bill
#[test]
fn dip62n_hm1_log_sends_nothing() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (h, bot) = (w(0x61), w(0xB0));
    let hf = hfile("log", &[bot]);
    let mut c = Ctx::with(cfg(&hflags(&GUARDED, &hf, &[])).unwrap().unwrap());
    let (mut tk, tok) = htoken(&mut c, 1, 1000, h);
    assert!(c.ev("presend_live_hm1_arm").is_empty(), "slot 1010 is not over yet");
    let vref = tk.v;
    // the first tx of slot 1011 closes 1010: THE ARM RECORD (nothing sent, nothing armed)
    c.clock(1011);
    let a = c.ev("presend_live_hm1_arm");
    assert_eq!(a.len(), 1, "{:?}", c.lines);
    assert_eq!((a[0]["mode"].as_str(), a[0]["kind"].as_str(), a[0]["holder"].as_str(), a[0]["slot"].as_u64(), a[0]["level"].as_f64(), a[0]["k"].as_u64(), a[0]["size"].as_u64(), a[0]["rank"].as_u64()),
        (Some("log"), Some("hm1"), Some(b58(&h).as_str()), Some(1010), Some(0.94), Some(4), Some(200_000_000), Some(0)));
    assert_eq!((a[0]["window"]["first_slot"].as_u64(), a[0]["window"]["last_slot"].as_u64(), a[0]["window"]["slots"].as_u64(), a[0]["ceiling"].as_u64(), a[0]["curve"].as_f64(), a[0]["score"]["cands"].as_u64()), (Some(1011), Some(1018), Some(8), Some(tok / 2), Some(vref as f64 / 1e9), Some(4)));
    assert!((a[0]["score"]["p8"].as_f64().unwrap() - sg(3.0)).abs() < 1e-6 && (a[0]["limit"].as_f64().unwrap() - 0.94 * vref as f64 / 1e9).abs() < 1e-5 && a[0]["score"]["us"].is_u64() && a[0]["close_us"].is_u64() && a[0].get("bl").is_none());
    // EV = p8 x v1 x (0.2 / 0.5) - 4 x fee x min(ns 2, 8)
    let fee = c.p.cfg.fail_fee() as f64 / 1e9;
    assert!((a[0]["score"]["ev"].as_f64().unwrap() - (sg(3.0) * 0.010 * 0.4 - 4.0 * fee * 2.0)).abs() < 1e-6);
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE HM1 WOULD-ARM") && l.contains("log: nothing sent") && l.contains("level 0.94 window 8 slots (send slots 1011..1018)")), "{:?}", c.lines);
    assert!(c.p.armed.is_empty() && c.ev("presend_live_hm1_go").is_empty() && c.ev("presend_live_arm").is_empty() && c.cmds.is_empty() && c.p.sh.wins.lock().unwrap().is_empty(), "LOG: no window, no try");
    // a trade of somebody else in 1011: the token's next state; the model keeps the holder: the SAME chain, a second decision
    let e = tk.buy(w(0xF1), S / 10); c.tx(1011, 20, vec![e], vec![]);
    let vref2 = tk.v;
    // slot 1012: the holder sells EVERYTHING (index 5); behind it a dip bot of the history buys 0.5 SOL (index 8), somebody 0.25
    // (index 30); slot 1013: 0.25 more
    let e = tk.sell_tok(h, tok); let after = e.vsol; c.tx(1012, 5, vec![e], vec![]);
    let e = tk.buy(bot, S / 2); c.tx(1012, 8, vec![e], vec![]);
    let e = tk.buy(w(0xF2), S / 4); c.tx(1012, 30, vec![e], vec![]);
    let e = tk.buy(w(0xF3), S / 4); c.tx(1013, 10, vec![e], vec![]);
    assert!(c.ev("presend_live_hm1_result").is_empty());
    // the paper waits 7 slots for its tape: due when the feed has closed slot 1018
    c.clock(1018);
    assert!(c.ev("presend_live_hm1_result").is_empty());
    c.clock(1020);
    let r = c.ev("presend_live_hm1_result");
    assert_eq!(r.len(), 1, "{:?}", c.lines);
    let r = &r[0];
    assert_eq!((r["mode"].as_str(), r["result"].as_str(), r["n_decisions"].as_u64(), r["arm_slot"].as_u64(), r["holder"].as_str(), r["k"].as_u64(), r["size"].as_u64(), r["tries"].as_u64(), r["armed_slots"].as_u64()),
        (Some("log"), Some("sale"), Some(2), Some(1010), Some(b58(&h).as_str()), Some(4), Some(200_000_000), Some(8), Some(2)));
    assert!((r["try_cost"].as_f64().unwrap() - 8.0 * fee).abs() < 1e-12 && r["try_fee"].as_u64() == Some(c.p.cfg.fail_fee()));
    // (d) the model's score, the chosen level and window; (e) the scoring time
    assert_eq!((r["score"]["level"].as_f64(), r["score"]["window"].as_u64(), r["decisions"][0][0].as_u64(), r["decisions"][1][0].as_u64(), r["decisions"][1][1].as_f64(), r["decisions"][1][2].as_u64()), (Some(0.94), Some(8), Some(1010), Some(1011), Some(0.94), Some(8)));
    assert!(r["score"]["us"].is_u64() && r["us_max"].is_u64() && r["decisions"][0][8].is_u64() && (r["score"]["p2"].as_f64().unwrap() - sg(2.0)).abs() < 1e-6);
    assert_eq!(r["slots"], serde_json::json!([[1011, 4, null, 1010], [1012, 4, null, 1011]]), "each armed slot: the tries and the state that decided them");
    // (a) the sale against the deciding state: one slot after the state of 1011 (its first send slot); the chain's previous decision
    // (state 1010) had its tries sent in slot 1011 and they pass on this sale too: tries were in flight ("old")
    let d = &r["dump"];
    assert_eq!((d["slot"].as_u64(), d["idx"].as_u64(), d["state_slot"].as_u64(), d["gap"].as_u64(), d["first_send_slot"].as_bool(), d["in_flight"].as_str(), d["sent"].as_bool(), d["crossed"].as_bool(), d["transfer"].as_bool()),
        (Some(1012), Some(5), Some(1011), Some(1), Some(true), Some("old"), Some(true), Some(true), Some(false)));
    assert_eq!(d["prev"], serde_json::json!({"state_slot": 1010, "sent": true, "ceiling_ok": true, "limit_ok": true}));
    assert!(d["lead_ms"].is_f64() && d["pct_sold"].as_f64() == Some(100.0) && (d["curve_after"].as_f64().unwrap() - after as f64 / 1e9).abs() < 1e-6 && (d["limit"].as_f64().unwrap() - 0.94 * vref2 as f64 / 1e9).abs() < 1e-5);
    // (c) the paper at PD7's rows: row 10 fills behind the bot's buy (place 2), the 1-slot exit, followers x1.0 / 0.8 / 0.6, the
    // 5-slot exit beside it; (b) the known bot ahead of our place
    let f = &r["fills"]["10|0.2"];
    assert_eq!((f["fill"].as_bool(), f["place"].as_u64(), f["slot"].as_u64(), f["exit_slot"].as_u64(), f["rivals_ahead"].as_u64(), f["rivals_ahead_sol"].as_f64(), f["pnl"].as_array().map(|a| a.len())), (Some(true), Some(2), Some(1012), Some(1013), Some(1), Some(0.5), Some(3)));
    assert!(f["pnl"][0].as_f64() > f["pnl"][1].as_f64(), "the x0.8 follower haircut");
    assert_eq!((r["fills_x5"]["10|0.2"]["fill"].as_bool(), r["fills_x5"]["10|0.2"]["exit_slot"].as_u64(), r["fills"]["-1|0.2"]["slot"].as_u64(), r["exits"].clone()), (Some(true), Some(1017), Some(1013), serde_json::json!([1, 5])));
    assert_eq!(r["behind"], serde_json::json!([[b58(&bot)[..8], 8, 0.5, "bot", "", ""], [b58(&w(0xF2))[..8], 30, 0.25, "", "", ""]]));
    assert_eq!(r["rivals_ahead"][1], serde_json::json!([10, 1, 0.5]));
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE HM1 RESULT") && l.contains("sale slot 1012 (gap 1 slot(s)") && l.contains("tries in flight: old") && l.contains("paper row 10: fill place 2") && l.contains("known bots ahead: 1")), "{:?}", c.lines);
    // nothing was ever sent or armed; the status and the run's end carry the counters
    assert!(c.p.armed.is_empty() && c.p.pos.is_empty() && c.ev("presend_live_fill").is_empty() && c.ev("presend_live_hm1_go").is_empty());
    let st = c.p.status();
    assert!(st.contains("DIP62N HM1 LOG") && st.contains("chains 1") && st.contains("decisions 2") && st.contains("results {sale 1}") && st.contains("would-send 8 tries over 2 of 2 slots") && st.contains("tries in flight {old 1}") && st.contains("paper row 10: 1-slot 1 fills")
        && st.contains("without fresh-arm sales 1 fills") && st.contains("a known bot ahead in 1 of the 1-slot fills"), "{st}");
    c.p.hm1_flush_end(); c.pump();
    let fin = c.p.hm1_finish().unwrap();
    assert_eq!((fin["shadow"]["chains"].as_u64(), fin["shadow"]["decisions"].as_u64(), fin["shadow"]["sales"].as_u64(), fin["shadow"]["in_flight"]["old"].as_u64(), fin["paper_row10"]["exit1"]["fills"].as_u64(), fin["paper_row10"]["exit1_no_fresh"]["fills"].as_u64(),
        fin["paper_row10"]["exit1_fills_bot_ahead"].as_u64(), fin["live"]["windows"].as_u64(), fin["shadow"]["score_us"]["n"].as_u64()), (Some(1), Some(2), Some(1), Some(1), Some(1), Some(1), Some(1), Some(0), Some(2)));
    rm(&hf);
}

/// LIVE HM1: a real PD7-style window at the chain's first send slot, with the ceiling floor((1 - sold) x bag) in the Lighthouse
/// instruction and the level's min-out: THE FILL GATE (the holder sold at least half AND the price limit) can not fire before the
/// holder's sale; its size / k / exit; the window follows the chain's next decision; the holder's sell stops it; the chain's end ends it
#[test]
fn dip62n_hm1_live_window() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let h = w(0x61);
    let hf = hfile("live", &[]);
    let mut c = Ctx::with(cfg(&hflags(&GUARDED, &hf, &[])).unwrap().unwrap());
    ctl(&mut c, r#"{"hm1": "log"}"#);
    ctl(&mut c, r#"{"hm1": "live", "hm1_size": 0.25, "hm1_exit_slots": 3, "hm1_verify": "off"}"#);
    assert_eq!(hst(&mut c).mode, Mode::Live);
    assert!(c.lines.iter().any(|l| l.contains("\"hm1_verify\" is OFF: a holder that moved its tokens away outside a pump tx is NOT detected")));
    let (mut tk, tok) = htoken(&mut c, 1, 1000, h);
    let (vref, vtref) = (tk.v, tk.t);
    assert!(c.p.armed.is_empty());
    c.clock(1011);
    let a = c.ev("presend_live_hm1_arm");
    assert_eq!((a.len(), a[0]["mode"].as_str(), a[0]["size"].as_u64(), a[0]["size_live"].as_u64()), (1, Some("live"), Some(200_000_000), Some(250_000_000)));
    let g = c.ev("presend_live_hm1_go");
    let id = g[0]["w"].as_u64().unwrap_or_else(|| panic!("armed live: {}", g[0]));
    assert_eq!((g.len(), g[0]["kind"].as_str(), g[0]["slot"].as_u64(), g[0]["arm_slot"].as_u64(), g[0]["ceiling"].as_u64(), g[0]["level"].as_f64(), c.p.armed.get(&tk.mint).copied()), (1, Some("hm1"), Some(1011), Some(1010), Some(tok / 2), Some(0.94), Some(id)));
    assert!(c.lines.iter().any(|l| l.contains(&format!("PRESEND LIVE HM1 ARM w{id}"))));
    let sw = c.swin(id).unwrap();
    let x = sw.pd7.clone().unwrap();
    assert_eq!((sw.spend, sw.en_slot, sw.rearm, sw.pace.iv, x.var, sw.vsol, sw.vtok), (250_000_000, 1018, false, arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000 / 4, h1::KIND, vref, vtref));
    let lim = 0.94 * vref as f64;
    assert_eq!((x.h.clone(), x.m.clone(), x.hold), (Some(pshm1::HW { lim, wh: None }), None, Some((tacct(&h, &tk.mint), tok / 2))), "the price limit, and the holder's REAL token account with the ceiling: half its bag");
    assert_eq!((c.pd().exit_of(id), c.p.pd7_kind(id), c.p.hm1_w(id), c.p.hm1_w(id + 1)), (3, "hm1", true, false), "the position's slot timer is the arm's own key");
    // THE TRY: pump's min-out passes only at or under the limit; the Lighthouse instruction is on the holder's account
    let (q, _, vl) = ps52_predl7::att_limit(&x, sw.vsol, sw.vtok, sw.spend, sw.fr).unwrap();
    assert_eq!(vl, lim as u64);
    let k = vref as f64 * vtref as f64;
    let net = sw.spend as f64 / (1.0 + sw.fr);
    let got = |vs: f64| k / vs - k / (vs + net);
    assert!(got(lim) >= q as f64 && got(lim + 2e6) < q as f64, "at the limit state the buy gets the min-out; just above it does not");
    assert!(got(vref as f64) < q as f64 * 0.95, "AT THE CURVE OF THE DECISION (the holder has not sold) the buy gets far less than the min-out: it fails");
    // ... and even if the price fell to the limit for another reason, the holder check fails while it holds more than half:
    // the instruction asserts its token account <= tok / 2 (odd tries) or closed (even tries)
    let guard = guard_ix_enc(GuardEnc { disc: 15, op: 4, acct: true }, 461_000_123);
    let build_n = |n: u32| { let (mut ixs, mut r) = att_ixs_fee(USER, &sw, q, c.p.cfg.cu_limit, c.p.cfg.cu_price, guard.clone(), None); add_holder(sw.pd7.as_ref(), n, &mut ixs, &mut r); ixs };
    let (amt, cls) = (build_n(1), build_n(2));
    let lh = |v: &[build::Ix]| v.iter().find(|ix| ix.program == *LIGHTHOUSE && ix.accounts.first().is_some_and(|m| m.key == tacct(&h, &tk.mint))).map(|ix| ix.data.clone());
    assert_eq!((lh(&amt), lh(&cls)), (Some(p7::lh_token_amount_le(tok / 2).to_vec()), Some(p7::lh_account_closed().to_vec())));
    assert!(pshm1::has_check(&amt, x.hold.map(|h| h.0)) && pshm1::has_check(&cls, x.hold.map(|h| h.0)));
    // the sender's last test: a try built WITHOUT the instruction is never sent; without an account there is no try at all
    let (bare, _) = att_ixs_fee(USER, &sw, q, c.p.cfg.cu_limit, c.p.cfg.cu_price, guard.clone(), None);
    assert!(!pshm1::has_check(&bare, x.hold.map(|h| h.0)) && !pshm1::has_check(&amt, None) && !pshm1::has_check(&amt, Some([3; 32])));
    let mut nohold = x.clone(); nohold.hold = None;
    assert_eq!(ps52_predl7::att_limit(&nohold, sw.vsol, sw.vtok, sw.spend, sw.fr), Err("hm1_no_check"));
    let mut held = x.clone(); held.h = Some(pshm1::HW { lim, wh: Some("hm1_max_tok") });
    assert_eq!(ps52_predl7::att_limit(&held, sw.vsol, sw.vtok, sw.spend, sw.fr), Err("hm1_max_tok"));
    // ONE POSITION across PD7 and all its kinds: with the cap's flag up there is no try
    x.cap.store(true, Ordering::Relaxed);
    assert_eq!(ps52_predl7::att_limit(&x, sw.vsol, sw.vtok, sw.spend, sw.fr), Err("predl7_cap"));
    x.cap.store(false, Ordering::Relaxed);
    // THE CHAIN'S NEXT DECISION (a trade in 1011, the same holder): the window stays and follows it: reference, limit, last slot
    let e = tk.buy(w(0xF1), S / 10); c.tx(1011, 20, vec![e], vec![]);
    let vref2 = tk.v;
    c.clock(1012);
    let sw2 = c.swin(id).expect("the same window");
    let x2 = sw2.pd7.unwrap();
    assert_eq!((sw2.en_slot, x2.ref_vsol, x2.h, x2.hold.map(|h| h.1), c.ev("presend_live_hm1_go").len(), c.ev("presend_live_hm1_arm").len()), (1019, vref2 as f64, Some(pshm1::HW { lim: 0.94 * vref2 as f64, wh: None }), Some(tok / 2), 1, 1));
    // THE HOLDER SELLS: the sender stops 30 ms later; the next plan ends the window
    let e = tk.sell_tok(h, tok); c.tx(1012, 5, vec![e], vec![]);
    assert_eq!(c.pd().wins.get(&id).map(|w| w.stop), Some(Some("holder_sold")));
    assert!(c.swin(id).unwrap().stop_ns < u64::MAX);
    c.clock(1013);
    assert!(c.swin(id).is_none() && !c.p.armed.contains_key(&tk.mint));
    let dis = c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == id).unwrap();
    assert_eq!((dis["kind"].as_str(), dis["why"].as_str(), dis["predl7"]["variant"].as_str()), (Some("hm1"), Some("holder_sold"), Some("hm1")));
    c.clock(1021); c.clock(1022);
    let r = c.ev("presend_live_hm1_result");
    assert_eq!((r.len(), r[0]["mode"].as_str(), r[0]["w"].as_u64(), r[0]["size_live"].as_u64(), r[0]["result"].as_str()), (1, Some("live"), Some(id), Some(250_000_000), Some("sale")));
    assert!(c.p.status().contains("live windows 1") && c.p.status().contains("ends {holder_sold 1}"), "{}", c.p.status());
    // A CHAIN THAT ENDS WITHOUT A SALE ends its window: token 2 armed
    let h2 = w(0x62);
    let (mut t2, _tok2) = htoken(&mut c, 2, 2000, h2);
    c.clock(2011);
    let id2 = c.ev("presend_live_hm1_go").last().and_then(|g| g["w"].as_u64()).expect("armed live on token 2");
    // the window's 8 slots (2011 ..= 2018) pass without a trade on the token: "expired"
    c.clock(2018);
    assert!(c.swin(id2).is_some_and(|s| s.en_slot == 2018), "slot 2018 is its last send slot");
    c.clock(2019);
    assert!(c.swin(id2).is_none());
    assert_eq!(c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == id2).unwrap()["why"].as_str(), Some("expired"));
    // "hm1": "log" ends an armed live window; "off" too
    let h3 = w(0x63);
    let (_t3, _) = htoken(&mut c, 3, 3000, h3);
    c.clock(3011);
    let id3 = c.ev("presend_live_hm1_go").last().and_then(|g| g["w"].as_u64()).expect("armed live on token 3");
    ctl(&mut c, r#"{"hm1": "log", "hm1_verify": "off"}"#);
    assert!(c.swin(id3).is_none());
    assert_eq!(c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == id3).unwrap()["why"].as_str(), Some("predl7_mode"));
    let _ = t2.buy(w(1), 1);
    rm(&hf);
}

/// NEVER LIVE in an unguarded run or without the holder's real token account; a BLOCKLISTED holder is skipped live while the shadow
/// goes on (its records say "bl": true); the "predl7" key off drops the arm's plans
#[test]
fn dip62n_hm1_live_safeties_and_blocklist() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (h, hb) = (w(0x61), w(0x6B));
    let hf = hfile("safe", &[]);
    let bl = std::env::temp_dir().join(format!("dip62n-hm1-bl-{}.json", std::process::id())).to_string_lossy().to_string();
    std::fs::write(&bl, serde_json::json!({"version": 3, "wallets": [{"w": b58(&hb), "why": "test"}]}).to_string()).unwrap();
    let live = |c: &mut Ctx| { ctl(c, r#"{"hm1": "log"}"#); ctl(c, r#"{"hm1": "live", "hm1_verify": "off"}"#); assert_eq!(hst(c).mode, Mode::Live); };
    // UNGUARDED: the shadow runs, no live window (the holder check is the rule's condition)
    let mut c = Ctx::with(cfg(&hflags(&UNG, &hf, &[])).unwrap().unwrap());
    assert!(c.lines.iter().any(|l| l.contains("DIP62N HM1") && l.contains("UNGUARDED: HM1 can NOT go live")));
    live(&mut c);
    let (_tk, _) = htoken(&mut c, 1, 1000, h);
    c.clock(1011);
    let g = c.ev("presend_live_hm1_go");
    assert_eq!((g.len(), g[0]["live_skip"].as_str(), g[0].get("w").is_none(), c.p.armed.is_empty()), (1, Some("m62_unguarded"), true, true));
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE HM1 NOT armed live") && l.contains("m62_unguarded")));
    // GUARDED, but the holder's token account is not known to the true-balance book: no live window
    let mut c = Ctx::with(cfg(&hflags(&GUARDED, &hf, &[])).unwrap().unwrap());
    live(&mut c);
    c.tb_skip.push(h);
    let (_tk, _) = htoken(&mut c, 1, 1000, h);
    c.clock(1011);
    assert_eq!((c.ev("presend_live_hm1_go")[0]["live_skip"].as_str(), c.p.armed.is_empty()), (Some("predl7_no_account"), true));
    // THE BLOCKLIST: the listed holder's chain is recorded ("bl": true) and never armed live; another holder arms as usual
    let mut base = GUARDED.to_vec(); base.extend(["--presend-live-blocklist", leak(&bl)]);
    let mut c = Ctx::with(cfg(&hflags(&base, &hf, &[])).unwrap().unwrap());
    live(&mut c);
    let (mut tk, tok) = htoken(&mut c, 1, 1000, hb);
    c.clock(1011);
    let (a, g) = (c.ev("presend_live_hm1_arm"), c.ev("presend_live_hm1_go"));
    assert_eq!((a.len(), a[0]["bl"].as_bool(), a[0]["mode"].as_str(), g.len(), g[0]["live_skip"].as_str(), g[0]["bl"].as_bool(), g[0].get("w").is_none(), c.p.armed.is_empty()), (1, Some(true), Some("live"), 1, Some("blocklist"), Some(true), true, true));
    assert!(c.lines.iter().any(|l| l.contains("HM1 WOULD-ARM") && l.contains("the wallet is on the blocklist (no live window)")));
    let e = tk.sell_tok(hb, tok); c.tx(1012, 5, vec![e], vec![]);
    c.clock(1021); c.clock(1022);
    let r = c.ev("presend_live_hm1_result");
    assert_eq!((r.len(), r[0]["bl"].as_bool(), r[0]["live_skip"].as_str(), r[0]["result"].as_str(), r[0].get("w").is_none(), r[0]["fills"]["10|0.2"]["fill"].as_bool()), (1, Some(true), Some("blocklist"), Some("sale"), true, Some(true)), "the shadow still records its paper");
    assert!(c.p.status().contains("wallet on the blocklist 1") && c.p.status().contains("skips {blocklist 1}"), "{}", c.p.status());
    let (_t2, _) = htoken(&mut c, 2, 2000, h);
    c.clock(2011);
    assert!(c.ev("presend_live_hm1_go").last().unwrap()["w"].is_u64(), "a holder that is not listed arms live");
    // THE LIVE INTERLOCK (the default, "hm1_verify": snapshot): without a fresh RPC snapshot of the token in the true-balance book
    // there is NO live window ("hm1_unverified"; the shadow goes on); with one that shows the holder whole, the window arms; with
    // one that shows it EMPTY (it moved its tokens away outside a pump tx: the feeds never saw it), none
    ctl(&mut c, r#"{"hm1": "live", "hm1_verify": "snapshot"}"#);
    assert!(hst(&mut c).v.verify == pshm1::V_SNAP && c.lines.iter().any(|l| l.contains("LEDGER MODES dip62n: hm1_verify \"off\" -> \"snapshot\"")), "{:?}", c.lines.last());
    let (t5, tok5) = htoken(&mut c, 5, 5000, w(0x65));
    c.clock(5011);
    let g = c.ev("presend_live_hm1_go");
    assert_eq!((g.last().unwrap()["live_skip"].as_str(), g.last().unwrap().get("w").is_none(), c.p.armed.contains_key(&t5.mint)), (Some("hm1_unverified"), true, false));
    let mut tk6 = Tk::new(6);
    c.launches.push(tk6.launch.clone());
    let dev = tk6.buy(CREATOR, 3 * S / 10); c.tx(6000, 1, vec![dev], vec![tk6.create()]);
    for i in 0..5u8 { let e = tk6.buy(w(0xE0 + i), S); c.tx(6001, 2 + i as u64, vec![e], vec![]); }
    let e = tk6.buy(w(0x66), 33 * S / 10); let tok6 = e.tok; c.tx(6010, 50, vec![e], vec![]);
    c.p.d43.book.as_mut().unwrap().snapshot_top(tk6.mint, tk6.launch.bonding_curve, &[(w(0x66), tacct(&w(0x66), &tk6.mint), tok6)], 6010, 1);
    c.clock(6011);
    assert!(c.ev("presend_live_hm1_go").last().unwrap()["w"].is_u64(), "the snapshot shows the holder with its bag: armed live: {}", c.ev("presend_live_hm1_go").last().unwrap());
    let mut tk7 = Tk::new(7);
    c.launches.push(tk7.launch.clone());
    let dev = tk7.buy(CREATOR, 3 * S / 10); c.tx(7000, 1, vec![dev], vec![tk7.create()]);
    for i in 0..5u8 { let e = tk7.buy(w(0xE0 + i), S); c.tx(7001, 2 + i as u64, vec![e], vec![]); }
    let e = tk7.buy(w(0x67), 33 * S / 10); c.tx(7010, 50, vec![e], vec![]);
    c.p.d43.book.as_mut().unwrap().snapshot(tk7.mint, tk7.launch.bonding_curve, &[(w(0xE0), 5)], 7010, 1);
    c.clock(7011);
    assert_eq!(c.ev("presend_live_hm1_go").last().unwrap()["live_skip"].as_str(), Some("hm1_moved"), "the snapshot does not show the holder: it holds nothing on chain");
    // a snapshot older than 150 slots at the deciding state proves nothing
    let mut tk8 = Tk::new(8);
    c.launches.push(tk8.launch.clone());
    let dev = tk8.buy(CREATOR, 3 * S / 10); c.tx(8000, 1, vec![dev], vec![tk8.create()]);
    for i in 0..5u8 { let e = tk8.buy(w(0xE0 + i), S); c.tx(8001, 2 + i as u64, vec![e], vec![]); }
    let e = tk8.buy(w(0x68), 33 * S / 10); let tok8 = e.tok; c.tx(8010, 50, vec![e], vec![]);
    c.p.d43.book.as_mut().unwrap().snapshot_top(tk8.mint, tk8.launch.bonding_curve, &[(w(0x68), tacct(&w(0x68), &tk8.mint), tok8)], 8010, 1);
    let e = tk8.buy(w(0xF7), S / 10); c.tx(8200, 5, vec![e], vec![]);
    c.clock(8201);
    let g8: Vec<serde_json::Value> = c.ev("presend_live_hm1_go").into_iter().filter(|g| g["mint"] == b58(&tk8.mint)).collect();
    assert_eq!((g8.len(), g8[0]["w"].is_u64(), g8[1]["arm_slot"].as_u64(), g8[1]["live_skip"].as_str()), (2, true, Some(8200), Some("hm1_unverified")), "{g8:?}");
    let _ = tok5;
    assert!(c.p.status().contains("hm1_moved 1, hm1_unverified 2"), "{}", c.p.status());
    // "predl7": off: the live window ends, the arm's plans are dropped (no record) until it is back
    c.mode(Mode::Off);
    assert!(c.p.armed.is_empty());
    let n = c.ev("presend_live_hm1_arm").len();
    let (_t3, _) = htoken(&mut c, 3, 9000, w(0x63));
    c.clock(9011);
    assert_eq!((c.ev("presend_live_hm1_arm").len(), hst(&mut c).st.plans_dropped > 0), (n, true));
    let _ = (std::fs::remove_file(&bl), rm(&hf));
}

/// ITS OWN BUDGETS: live fills, failed-try fees, realized loss. Reached while live -> back to LOG by itself (a record, a line, the
/// live window ends); "live" in the file is then HELD until the key reads "log" again; other windows' fees / fills never count
#[test]
fn dip62n_hm1_budgets_back_to_log() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let hf = hfile("bud", &[]);
    let mut c = Ctx::with(cfg(&hflags(&GUARDED, &hf, &[])).unwrap().unwrap());
    ctl(&mut c, r#"{"hm1": "log"}"#);
    ctl(&mut c, r#"{"hm1": "live", "hm1_verify": "off"}"#);
    let (_tk, _) = htoken(&mut c, 1, 1000, w(0x61));
    c.clock(1011);
    let id = c.ev("presend_live_hm1_go")[0]["w"].as_u64().expect("armed live");
    // THE FEE BUDGET (0.30 SOL): a failed try of ANOTHER window does not count; HM1's own do
    c.p.hm1_failed(id + 77, 400_000_000);
    c.p.hm1_failed(id, 200_000_000); c.pump();
    assert_eq!((hst(&mut c).fee_failed, hst(&mut c).mode, c.swin(id).is_some()), (200_000_000, Mode::Live, true));
    c.p.hm1_failed(id, 100_000_000); c.pump();
    assert_eq!((hst(&mut c).fee_failed, hst(&mut c).mode, hst(&mut c).held, hst(&mut c).latch, hst(&mut c).trips, c.swin(id).is_none()), (300_000_000, Mode::Log, true, Some("fee_budget"), 1, true), "0.30 SOL of failed-try fees: back to log, the window ends");
    let b = c.ev("presend_live_hm1_budget");
    assert_eq!((b.len(), b[0]["budget"].as_str(), b[0]["fee_failed"].as_u64(), b[0]["limits"]["hm1_fee_budget"].as_f64()), (1, Some("fee_budget"), Some(300_000_000), Some(0.3)));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == true && r["budget"] == "fee_budget" && r["dip62n"]["hm1"] == "log"));
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE HM1 BUDGET REACHED (fee_budget")) && c.p.status().contains("BUDGET REACHED: fee_budget"));
    assert_eq!(c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == id).unwrap()["why"].as_str(), Some("predl7_mode"));
    // "live" is still in the file: HELD at log; "log" then "live" WITHOUT raising the budget: it trips again at once on the next fee
    ctl(&mut c, r#"{"hm1": "live"}"#);
    assert_eq!((hst(&mut c).mode, hst(&mut c).held), (Mode::Log, true));
    ctl(&mut c, r#"{"hm1": "log"}"#);
    ctl(&mut c, r#"{"hm1": "live", "hm1_fee_budget": 1.0, "hm1_max_fills": 2}"#);
    assert_eq!((hst(&mut c).mode, hst(&mut c).held, hst(&mut c).latch), (Mode::Live, false, None), "the key raised, log -> live: live again");
    // MAX FILLS (2 now)
    c.p.hm1_fill(id + 77, 0, 0); c.p.hm1_fill(id, 0, 0); c.pump();
    assert_eq!((hst(&mut c).fills, hst(&mut c).mode), (1, Mode::Live));
    c.p.hm1_fill(id, 0, 0); c.pump();
    assert_eq!((hst(&mut c).fills, hst(&mut c).mode, hst(&mut c).latch), (2, Mode::Log, Some("max_fills")));
    // THE LOSS CAP (0.30 SOL realized): HM1 positions' realized records count, another kind's do not
    ctl(&mut c, r#"{"hm1": "log", "hm1_fee_budget": 1.0, "hm1_max_fills": 50}"#);
    ctl(&mut c, r#"{"hm1": "live", "hm1_fee_budget": 1.0, "hm1_max_fills": 50}"#);
    assert_eq!(hst(&mut c).mode, Mode::Live);
    c.p.rec(serde_json::json!({"ev": "presend_live_realized", "w": 1, "kind": "split", "pnl": -900_000_000i64}));
    c.p.rec(serde_json::json!({"ev": "presend_live_realized", "w": id, "kind": "hm1", "pnl": -200_000_000i64}));
    c.p.rec(serde_json::json!({"ev": "presend_live_realized", "w": id, "kind": "hm1", "pnl": 50_000_000i64})); c.pump();
    assert_eq!((hst(&mut c).realized, hst(&mut c).mode), (-150_000_000, Mode::Live));
    c.p.rec(serde_json::json!({"ev": "presend_live_realized", "w": id, "kind": "hm1", "pnl": -150_000_000i64})); c.pump();
    assert_eq!((hst(&mut c).realized, hst(&mut c).mode, hst(&mut c).latch, hst(&mut c).trips), (-300_000_000, Mode::Log, Some("loss_cap"), 3));
    assert_eq!(c.ev("presend_live_hm1_budget").iter().map(|b| b["budget"].as_str().unwrap().to_string()).collect::<Vec<_>>(), ["fee_budget", "max_fills", "loss_cap"]);
    // in LOG nothing trips (the counters are the live windows')
    c.p.hm1_failed(id, 900_000_000); c.pump();
    assert_eq!(hst(&mut c).trips, 3);
    let fin = c.p.hm1_finish().unwrap();
    assert_eq!((fin["live"]["budget"]["latch"].as_str(), fin["live"]["budget"]["trips"].as_u64(), fin["live"]["budget"]["fills"].as_u64()), (Some("loss_cap"), Some(3), Some(2)));
    rm(&hf);
}

/// THE PRELOAD FILES ARE RE-READ (the worker thread's reader, called here as it calls it): a new model / history replaces the
/// old one; a bad file keeps the old one
#[test]
fn dip62n_hm1_preload_reload() {
    let hf = hfile("reload", &[]);
    let (m0, h0) = (std::fs::read(&hf).unwrap(), std::fs::read(format!("{hf}.hist")).unwrap());
    let mut e = h1::Engine::new(h1::Model::from_bytes(&m0).unwrap(), h1::Hist::from_bytes(&h0).unwrap(), h1::Params::DEFAULT, 0.2, USER);
    assert_eq!((e.model.meta["trees"]["p8"].as_u64(), e.feat.hist.ch.len()), (Some(1), 1));
    // a new history (one more dip bot) and a model with another value: both load
    let h1b = thist(&[w(0xB0)]);
    let mut mj = tmodel(); mj["models"]["v1"]["base"] = 0.02.into(); for r in mj["selftest"].as_array_mut().unwrap() { r["y"][4] = 0.02.into(); }
    assert!(pshm1::reload(&mut e, "hist", &h1b).is_ok() && pshm1::reload(&mut e, "model", &serde_json::to_vec(&mj).unwrap()).is_ok());
    let mut x = [f32::NAN; h1::NF]; x[51] = 0.1;
    assert_eq!((e.feat.hist.ch.len(), e.model.score(&x).v[1]), (2, 0.02));
    // bad files: refused, the old ones stay
    assert!(pshm1::reload(&mut e, "hist", &h1b[..h1b.len() - 3]).unwrap_err().as_str().unwrap().contains("truncated"));
    mj["selftest"][0]["y"][0] = 0.123.into();
    assert!(pshm1::reload(&mut e, "model", &serde_json::to_vec(&mj).unwrap()).unwrap_err().as_str().unwrap().contains("self-test differs"));
    assert_eq!((e.feat.hist.ch.len(), e.model.score(&x).v[1]), (2, 0.02));
    rm(&hf);
}

/// dip62o THE HOLDER READ AT THE ARM ("hm1_verify": "read", the default): a new chain asks the T2 arm's own largest-accounts reader
/// (asynchronous); the live window arms only when the answer shows the holder with >= 90% of its bag, for the slots that are left;
/// moved / missing / error / timeout / capped: no live window, a record; in LOG the read is made and recorded, nothing is sent
#[test]
fn dip62o_hm1_read_at_arm() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let hf = hfile("read", &[]);
    let mut base = GUARDED.to_vec(); base.extend(["--presend-live-tbal-src", "largest"]);
    let mut c = Ctx::with(cfg(&hflags(&base, &hf, &[])).unwrap().unwrap());
    assert_eq!((hst(&mut c).v.verify, hst(&mut c).v.num[12..].to_vec()), (pshm1::V_READ, vec![150.0, 0.9, 400.0, 1.0]), "the defaults: read, 150 slots, 90%, 400 ms, 1 read / s");
    ctl(&mut c, r#"{"hm1": "log", "hm1_read_rps": 20}"#);
    ctl(&mut c, r#"{"hm1": "live", "hm1_read_rps": 20}"#);
    let asked = |c: &mut Ctx, m: &Pk| { let n = c.cmds.iter().filter(|x| matches!(x, Cmd::Largest(q) if q.mint == *m)).count(); c.cmds.clear(); n };
    let answer = |c: &mut Ctx, tk: &Tk, read: std::result::Result<Vec<(Pk, u64)>, String>, ms: f64| {
        let req = ps43::LargestReq { w: 0, mint: tk.mint, curve: tk.launch.bonding_curve, at: Instant::now() };
        c.p.largest_done(ps43::LargestRes { req, read: read.map(|v| (1, v.into_iter().map(|(o, a)| (o, tacct(&o, &tk.mint), a)).collect())), ms, top: None }); c.pump();
    };
    let go = |c: &Ctx, tk: &Tk| c.ev("presend_live_hm1_go").into_iter().filter(|g| g["mint"] == b58(&tk.mint)).collect::<Vec<_>>();
    let rd = |c: &Ctx, tk: &Tk| c.ev("presend_live_hm1_read").into_iter().rfind(|g| g["mint"] == b58(&tk.mint)).unwrap();
    // WHOLE: the arm asks; nothing is armed while the answer is out; the answer (5 ms) arms the window at the next executed tx
    let h = w(0x61);
    let (t1, tok) = htoken(&mut c, 1, 1000, h);
    c.clock(1011);
    assert_eq!((asked(&mut c, &t1.mint), go(&c, &t1).len(), c.p.armed.contains_key(&t1.mint), c.ev("presend_live_hm1_arm").len()), (1, 0, false, 1));
    answer(&mut c, &t1, Ok(vec![(w(0xE0), 5), (h, tok)]), 5.0);
    assert!(go(&c, &t1).is_empty(), "the window arms from the main loop's next executed tx");
    c.clock(1012);
    let g = go(&c, &t1);
    let id = g[0]["w"].as_u64().unwrap_or_else(|| panic!("armed live: {}", g[0]));
    assert_eq!((g.len(), g[0]["slot"].as_u64(), g[0]["slots_lost"].as_u64(), g[0]["read"]["result"].as_str(), g[0]["read"]["ms"].as_f64(), c.swin(id).map(|s| s.en_slot)), (1, Some(1012), Some(1), Some("whole"), Some(5.0), Some(1018)),
        "armed for the slots that are left (1012 ..= 1018): one send slot was lost waiting");
    let r = rd(&c, &t1);
    assert_eq!((r["result"].as_str(), r["src"].as_str(), r["mode"].as_str(), r["share"].as_f64(), r["chain_ended"].as_bool(), r["slots_lost"].as_u64()), (Some("whole"), Some("read"), Some("live"), Some(1.0), Some(false), Some(0)));
    assert!(r["req_t"].is_u64() && r["ans_t"].is_u64());
    // MOVED (the holder has 10% of the bag left), MISSING (not among the largest accounts), ERROR: no live window, a record, a line
    for (k, read, res, skip) in [(2u8, Ok(vec![(w(0x62), 1)]), "moved", "hm1_moved"), (3, Ok(vec![(w(0xE1), 9)]), "missing", "hm1_moved"), (4, Err("rpc 429".to_string()), "error", "hm1_read_error")] {
        let hk = w(0x60 + k);
        let (tk, tokk) = htoken(&mut c, k, 1000 * k as u64, hk);
        c.clock(1000 * k as u64 + 11);
        assert_eq!(asked(&mut c, &tk.mint), 1);
        answer(&mut c, &tk, read.map(|v: Vec<(Pk, u64)>| v.into_iter().map(|(o, a)| if o == hk { (o, tokk / 10 * a) } else { (o, a) }).collect()), 7.0);
        c.clock(1000 * k as u64 + 12);
        let g = go(&c, &tk);
        assert_eq!((g.len(), g[0]["live_skip"].as_str(), g[0].get("w").is_none(), g[0]["read"]["result"].as_str(), rd(&c, &tk)["result"].as_str(), c.p.armed.contains_key(&tk.mint)), (1, Some(skip), true, Some(res), Some(res), false), "{res}");
    }
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE HM1 READ") && l.contains("moved (it holds 10% of the bag)") && l.contains("no live window")));
    // TIMEOUT (400 ms): no live window; the late answer changes nothing
    let (t5, tok5) = htoken(&mut c, 5, 5000, w(0x65));
    c.clock(5011);
    assert_eq!(asked(&mut c, &t5.mint), 1);
    c.p.hm1_test_age_reads(401);
    c.clock(5012);
    assert_eq!((go(&c, &t5)[0]["live_skip"].as_str(), rd(&c, &t5)["result"].as_str()), (Some("hm1_read_timeout"), Some("timeout")));
    answer(&mut c, &t5, Ok(vec![(w(0x65), tok5)]), 900.0);
    c.clock(5013);
    assert!(go(&c, &t5).len() == 1 && !c.p.armed.contains_key(&t5.mint));
    // A LATE ANSWER INSIDE THE TIME: the window arms for what is left of it (3 send slots passed)
    ctl(&mut c, r#"{"hm1": "live", "hm1_read_rps": 20, "hm1_read_ms": 5000}"#);
    let (t6, tok6) = htoken(&mut c, 6, 6000, w(0x66));
    c.clock(6011); c.clock(6013);
    assert_eq!(asked(&mut c, &t6.mint), 1);
    answer(&mut c, &t6, Ok(vec![(w(0x66), tok6)]), 1300.0);
    c.clock(6014);
    let g = go(&c, &t6);
    assert_eq!((g[0]["w"].is_u64(), g[0]["slot"].as_u64(), g[0]["slots_lost"].as_u64(), rd(&c, &t6)["slots_lost"].as_u64()), (true, Some(6014), Some(3), Some(2)));
    // CAPPED: 1 read per second by default: the second new chain in the same instant gets none (its own counter)
    ctl(&mut c, r#"{"hm1": "live", "hm1_read_rps": 0.1}"#);
    let (t7, _) = htoken(&mut c, 7, 7000, w(0x67));
    c.clock(7011);
    let (t8, _) = htoken(&mut c, 8, 8000, w(0x68));
    c.clock(8011);
    assert_eq!((asked(&mut c, &t8.mint), go(&c, &t8)[0]["live_skip"].as_str(), go(&c, &t8)[0]["read"]["result"].as_str()), (0, Some("hm1_read_capped"), Some("capped")));
    let _ = t7;
    // LOG: the read is made and recorded (the shadow's measure), nothing is armed or sent; the result record carries it
    ctl(&mut c, r#"{"hm1": "log", "hm1_read_rps": 20}"#);
    std::thread::sleep(Duration::from_millis(250));      // the bucket was emptied at 0.1 / s: at 20 / s it holds 5 reads again
    let (mut t9, tok9) = htoken(&mut c, 9, 9000, w(0x69));
    c.clock(9011);
    assert_eq!(asked(&mut c, &t9.mint), 1);
    answer(&mut c, &t9, Ok(vec![(w(0x69), tok9 / 4)]), 4.0);
    let e = t9.sell_tok(w(0x69), tok9); c.tx(9012, 5, vec![e], vec![]);
    c.clock(9021); c.clock(9022);
    let r = c.ev("presend_live_hm1_result").into_iter().find(|r| r["mint"] == b58(&t9.mint)).unwrap();
    assert_eq!((rd(&c, &t9)["mode"].as_str(), rd(&c, &t9)["result"].as_str(), r["read"]["result"].as_str(), r["read"]["share"].as_f64(), r["mode"].as_str(), go(&c, &t9).len(), c.p.armed.contains_key(&t9.mint)), (Some("log"), Some("moved"), Some("moved"), Some(0.25), Some("log"), 0, false));
    // the knobs: the share asked; "snapshot" and "off" ask for no read
    ctl(&mut c, r#"{"hm1": "log", "hm1_read_rps": 20, "hm1_bag_share": 0.5}"#);
    ctl(&mut c, r#"{"hm1": "live", "hm1_read_rps": 20, "hm1_bag_share": 0.5}"#);
    let (ta, toka) = htoken(&mut c, 10, 10_000, w(0x6A));
    c.clock(10_011);
    assert_eq!(asked(&mut c, &ta.mint), 1);
    answer(&mut c, &ta, Ok(vec![(w(0x6A), toka * 6 / 10)]), 3.0);
    c.clock(10_012);
    assert!(go(&c, &ta)[0]["w"].is_u64(), "60% of the bag is enough at hm1_bag_share 0.5");
    for (k, v) in [(11u8, "snapshot"), (12, "off")] {
        ctl(&mut c, &format!(r#"{{"hm1": "live", "hm1_verify": "{v}"}}"#));
        let (tk, _) = htoken(&mut c, k, 1000 * k as u64, w(0x60 + k));
        c.clock(1000 * k as u64 + 11);
        assert_eq!((asked(&mut c, &tk.mint), go(&c, &tk)[0]["live_skip"].as_str() == Some("hm1_unverified")), (0, v == "snapshot"));
    }
    let st = c.p.status();
    assert!(st.contains("holder proof") && st.contains("capped 1") && st.contains("timeout 1") && st.contains("whole 3") && st.contains("reads answered 7"), "{st}");
    let fin = c.p.hm1_finish().unwrap();
    assert_eq!((fin["holder_proof"]["results"]["moved"].as_u64(), fin["holder_proof"]["results"]["missing"].as_u64(), fin["holder_proof"]["results"]["error"].as_u64(), fin["holder_proof"]["reads_answered"].as_u64()), (Some(2), Some(1), Some(1), Some(7)));
    // without --presend-live-tbal-src largest there is no reader: "read" proves nothing (no live window), nothing is asked
    let mut c = Ctx::with(cfg(&hflags(&GUARDED, &hf, &[])).unwrap().unwrap());
    ctl(&mut c, r#"{"hm1": "log"}"#); ctl(&mut c, r#"{"hm1": "live"}"#);
    let (tk, _) = htoken(&mut c, 1, 1000, h);
    c.clock(1011);
    assert_eq!((asked(&mut c, &tk.mint), go(&c, &tk)[0]["live_skip"].as_str()), (0, Some("hm1_read_unavailable")));
    rm(&hf);
}

/// THE WORKER THREAD, as a run uses it (here on a private tap instead of the feed's): the tap's txs go in, the plan comes back to the
/// main loop's drain and becomes the arm record; a key change reaches the worker; a changed preload file is read again by the
/// thread (a bad one keeps the old); the run's end closes the open chains
#[test]
fn dip62n_hm1_worker_thread() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let hf = hfile("thread", &[]);
    let mut c = Ctx::with(cfg(&hflags(&GUARDED, &hf, &[])).unwrap().unwrap());
    let tap = c.p.hm1_test_thread(Duration::from_millis(40)).expect("the worker thread");
    // token `k` at slot `b` as the feed's tap hands it over; the first tx of slot b + 11 closes slot b + 10
    let feed = |k: u8, b: u64, h: Pk| {
        let mut tk = Tk::new(k);
        let dev = tk.buy(CREATOR, 3 * S / 10);
        tap.send(htx(b, 1, CREATOR, vec![dev], vec![tk.create()])).unwrap();
        for i in 0..5u8 { let e = tk.buy(w(0xE0 + i), S); tap.send(htx(b + 1, 2 + i as u32, w(0xE0 + i), vec![e], vec![])).unwrap(); }
        let e = tk.buy(h, 33 * S / 10);
        tap.send(htx(b + 10, 50, h, vec![e], vec![])).unwrap();
        tap.send(htx(b + 11, 1, w(0xF1), vec![], vec![])).unwrap();
        tk.mint
    };
    let wait = |c: &mut Ctx, what: &str, f: &dyn Fn(&Ctx) -> bool| {
        let t0 = Instant::now();
        loop { c.p.hm1_drain(None); c.pump(); if f(c) { return; } assert!(t0.elapsed() < Duration::from_secs(20), "timed out waiting for {what}"); std::thread::sleep(Duration::from_millis(5)); }
    };
    let m1 = feed(1, 1000, w(0x61));
    wait(&mut c, "the first arm", &|c| !c.ev("presend_live_hm1_arm").is_empty());
    let a = c.ev("presend_live_hm1_arm");
    assert_eq!((a.len(), a[0]["mint"].as_str(), a[0]["holder"].as_str(), a[0]["mode"].as_str(), a[0]["slot"].as_u64()), (1, Some(b58(&m1).as_str()), Some(b58(&w(0x61)).as_str()), Some("log"), Some(1010)));
    assert!(a[0]["score"]["us"].is_u64() && a[0]["close_us"].is_u64());
    // a KEY reaches the worker: with the cut at 0.01 SOL nothing is armed (token 2); back at the default token 3 is
    // (the orders and the tap are two channels: the pauses let the idle worker take each before the next is sent)
    ctl(&mut c, r#"{"hm1_cut": 0.01}"#);
    std::thread::sleep(Duration::from_millis(150));
    let m2 = feed(2, 2000, w(0x62));
    std::thread::sleep(Duration::from_millis(400));
    ctl(&mut c, "{}");
    std::thread::sleep(Duration::from_millis(150));
    let m3 = feed(3, 3000, w(0x63));
    wait(&mut c, "token 3's arm", &|c| c.ev("presend_live_hm1_arm").iter().any(|a| a["mint"] == b58(&m3)));
    assert!(c.ev("presend_live_hm1_arm").iter().all(|a| a["mint"] != b58(&m2)), "token 2 was decided while the cut was 0.01");
    // token 1's 8-slot window passed long ago: its result came with a later plan
    wait(&mut c, "token 1's result", &|c| c.ev("presend_live_hm1_result").iter().any(|r| r["mint"] == b58(&m1)));
    assert_eq!(c.ev("presend_live_hm1_result").iter().find(|r| r["mint"] == b58(&m1)).unwrap()["result"].as_str(), Some("expired"));
    // THE FILES: a new history file is read by the thread; a bad model file is refused and the old one stays
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(format!("{hf}.hist"), thist(&[w(0xB0), w(0xB1)])).unwrap();
    wait(&mut c, "the history reload", &|c| c.ev("presend_live_hm1_preload").iter().any(|r| r["what"] == "hist" && r["start"] == false && r["ok"] == true));
    let r = c.ev("presend_live_hm1_preload").into_iter().find(|r| r["what"] == "hist" && r["start"] == false).unwrap();
    assert_eq!((r["meta"]["dip_bots"].as_u64(), hst(&mut c).reloads, hst(&mut c).meta[1]["dip_bots"].as_u64()), (Some(2), [0, 1], Some(2)));
    std::fs::write(&hf, b"{not json").unwrap();
    wait(&mut c, "the model refusal", &|c| c.ev("presend_live_hm1_preload").iter().any(|r| r["what"] == "model" && r["start"] == false && r["ok"] == false));
    assert_eq!((hst(&mut c).load_errs, hst(&mut c).reloads), ([1, 0], [0, 1]));
    assert!(c.lines.iter().any(|l| l.contains("HM1 PRELOAD NOT loaded: the model file")) && c.lines.iter().any(|l| l.contains("HM1 PRELOAD reloaded: the hist file")));
    // the old model still decides: token 4 is armed
    let m4 = feed(4, 4000, w(0x64));
    wait(&mut c, "token 4's arm", &|c| c.ev("presend_live_hm1_arm").iter().any(|a| a["mint"] == b58(&m4)));
    // "hm1": "off" stops the decisions (the worker's chains go); the run's end: the thread closes what is open and stops
    let n = c.ev("presend_live_hm1_result").len();
    c.p.hm1_flush_end(); c.pump();
    let r = c.ev("presend_live_hm1_result");
    assert!(r.len() > n && r.iter().any(|r| r["mint"] == b58(&m4) && r["result"] == "run_end"), "the open chain got its record at the end");
    assert!(hst(&mut c).wst.0.slots > 0 || hst(&mut c).st.plans > 0);
    rm(&hf);
}

/// HM1 IN LOG CHANGES NOTHING ELSE: the parity tapes with PD7 on, without and with the HM1 preload (the tests' model arms every
/// holder above 5% of supply): every record and line that is not HM1's own is identical
#[test]
fn dip62n_hm1_log_changes_nothing_else() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let par = format!("{}/testdata/presend_parity.json", env!("CARGO_MANIFEST_DIR"));
    if std::fs::metadata(&par).is_err() { eprintln!("presend_parity.json missing: skipped"); return; }
    let hf = hfile("golden", &[]);
    let strip = |l: &str| -> Option<String> {
        if l.contains("DIP62N") && !l.contains(" | DIP62N ") || l.contains("PRESEND LIVE HM1") { return None; }
        // the status line's part (the last one)
        let l = match l.find(" | DIP62N ") { Some(i) => &l[..i], None => l };
        let (tag, body) = l.split_at(2.min(l.len()));
        if tag != "R " && tag != "F " { return Some(l.to_string()); }
        let Ok(mut v) = serde_json::from_str::<serde_json::Value>(body) else { return Some(l.to_string()) };
        let ev = v["ev"].as_str().unwrap_or("").to_string();
        if ev.starts_with("presend_live_hm1_") || ev == "presend_live_filter_state" { return None; }
        fn deep(v: &mut serde_json::Value) {
            match v {
                serde_json::Value::Object(o) => { o.remove("dip62n"); o.remove("fh"); o.remove("fv"); for x in o.values_mut() { deep(x); } }
                serde_json::Value::Array(a) => a.iter_mut().for_each(deep),
                _ => {}
            }
        }
        deep(&mut v);
        Some(format!("{tag}{v}"))
    };
    let (mut n_arm, mut n_res) = (0usize, 0usize);
    for (tag, ps, fe) in [(1u8, arbx::presend::Params::default(), 7u64), (2, arbx::presend::Params { whale_pct: 6.0, tp: 0.20, ..Default::default() }, 5), (3, arbx::presend::Params::default(), 0)] {
        let base: Vec<&'static str> = vec!["--presend-live-predl7", "on", "--presend-live-ann", "on"];
        let a = dip26_tests::golden_pass(tag, &base, ps.clone(), fe).unwrap();
        let mut ex = base.clone(); ex.extend_from_slice(&["--presend-live-hm1-preload", leak(&hf)]);
        let b = dip26_tests::golden_pass(tag, &ex, ps, fe).unwrap();
        n_arm += b.iter().filter(|l| l.contains("\"presend_live_hm1_arm\"")).count();
        n_res += b.iter().filter(|l| l.contains("\"presend_live_hm1_result\"")).count();
        let (a, b): (Vec<String>, Vec<String>) = (a.iter().filter_map(|l| strip(l)).collect(), b.iter().filter_map(|l| strip(l)).collect());
        assert_eq!(a.len(), b.len(), "pass {tag}");
        for (x, y) in a.iter().zip(&b) { assert_eq!(x, y, "pass {tag}: a record / line differs with HM1 in log"); }
    }
    rm(&hf);
    eprintln!("dip62n hm1 golden: {n_arm} hm1 arm records, {n_res} result records on the parity tapes; every other record and line identical");
    assert!(n_arm > 0, "the tests' model arms on the parity tapes");
    assert_eq!(n_arm, n_res, "every chain got its result record by the run's end");
}

/// THE FEATURE PARITY REPLAY (offline; hm1_parity.py drives it): a recorded day's event stream through the engine's feature code and
/// the preload's trees; every candidate's 83 inputs, scores and decision go to a file that the script compares with the study's
/// own pipeline (pm.cpp's cand.bin, sklearn's scores). Environment: HM1_PARITY_DIR (skeys_<MODE>.bin, stream_<MODE>.bin, hist.bin,
/// chist.bin), HM1_PARITY_MODE (S = the study's event set, E = what the engine sees live), HM1_PARITY_MODEL (the preload JSON)
#[test]
#[ignore]
fn dip62n_hm1_parity_replay() {
    use std::io::{Read, Write};
    let dir = std::env::var("HM1_PARITY_DIR").expect("HM1_PARITY_DIR");
    let mode = std::env::var("HM1_PARITY_MODE").unwrap_or_else(|_| "S".into());
    let model = h1::Model::from_bytes(&std::fs::read(std::env::var("HM1_PARITY_MODEL").expect("HM1_PARITY_MODEL")).unwrap()).expect("the model loads");
    let hist = h1::Hist::from_parts(&std::fs::read(format!("{dir}/hist.bin")).unwrap(), &std::fs::read(format!("{dir}/chist.bin")).unwrap()).unwrap();
    let keys = std::fs::read(format!("{dir}/skeys_{mode}.bin")).unwrap();
    let key = |i: u32| -> Pk { keys[i as usize * 32..i as usize * 32 + 32].try_into().unwrap() };
    let mut f = h1::Feat::new(hist);
    if mode == "S" { f.idle = i64::MAX / 4; }
    let p = h1::Params { size: 0.5, ..h1::Params::DEFAULT };
    let mut rd = std::io::BufReader::with_capacity(1 << 22, std::fs::File::open(format!("{dir}/stream_{mode}.bin")).unwrap());
    let mut out = std::io::BufWriter::with_capacity(1 << 22, std::fs::File::create(format!("{dir}/rust_{mode}.bin")).unwrap());
    let mut rec = [0u8; 68];
    let (mut cur, mut n_ev, mut n_cand, mut n_state, mut n_dec) = (0u64, 0u64, 0u64, 0u64, 0u64);
    let (mut t_feat, mut t_score) = (Duration::ZERO, Duration::ZERO);
    let mut us_state: Vec<u32> = Vec::new();
    let mut flush = |f: &mut h1::Feat, s: u64, out: &mut std::io::BufWriter<std::fs::File>, n_cand: &mut u64, n_state: &mut u64, n_dec: &mut u64, t_feat: &mut Duration, t_score: &mut Duration, us_state: &mut Vec<u32>| {
        let t0 = Instant::now();
        let cands = f.end_slot(s, &p.cand);
        *t_feat += t0.elapsed();
        let mut a = 0;
        while a < cands.len() {
            let mut b = a + 1;
            while b < cands.len() && cands[b].mint == cands[a].mint { b += 1; }
            let t1 = Instant::now();
            let scores: Vec<h1::Score> = cands[a..b].iter().map(|c| model.score(&c.x)).collect();
            let pick = h1::pick(&scores, &p);
            let el = t1.elapsed();
            *t_score += el; us_state.push(el.as_micros() as u32);
            *n_state += 1;
            if pick.is_some() { *n_dec += 1; }
            for (i, (c, sc)) in cands[a..b].iter().zip(&scores).enumerate() {
                out.write_all(&h1::h64(&c.mint).to_le_bytes()).unwrap(); out.write_all(&h1::h64(&c.holder).to_le_bytes()).unwrap(); out.write_all(&(c.s as i64).to_le_bytes()).unwrap(); out.write_all(&c.rank.to_le_bytes()).unwrap();
                for v in c.x { out.write_all(&v.to_le_bytes()).unwrap(); }
                for v in [sc.p2, sc.p8, sc.ns, sc.v[0], sc.v[1], sc.v[2]] { out.write_all(&v.to_le_bytes()).unwrap(); }
                let ev = h1::ev_best(sc, &p);
                out.write_all(&ev.map_or(f32::NAN, |e| e.0).to_le_bytes()).unwrap();
                let sel = pick.filter(|k| k.0 == i);
                out.write_all(&[ev.map_or(255, |e| e.1 as u8), ev.map_or(255, |e| e.2 as u8), sel.is_some() as u8, 0]).unwrap();
                *n_cand += 1;
            }
            a = b;
        }
    };
    let t_all = Instant::now();
    while rd.read_exact(&mut rec).is_ok() {
        let s = i64::from_le_bytes(rec[0..8].try_into().unwrap()) as u64;
        let i = u32::from_le_bytes(rec[8..12].try_into().unwrap());
        let (typ, flags) = (rec[14], rec[15]);
        let (mint, wk) = (key(u32::from_le_bytes(rec[16..20].try_into().unwrap())), key(u32::from_le_bytes(rec[20..24].try_into().unwrap())));
        let fl = |o: usize| f64::from_le_bytes(rec[o..o + 8].try_into().unwrap());
        let u4 = |o: usize| u32::from_le_bytes(rec[o..o + 4].try_into().unwrap());
        if s != cur { if cur != 0 { flush(&mut f, cur, &mut out, &mut n_cand, &mut n_state, &mut n_dec, &mut t_feat, &mut t_score, &mut us_state); } cur = s; }
        n_ev += 1;
        match typ {
            4 => f.create(mint, s, &wk, [0u8; 32], u4(64)),
            0 | 1 => { let (vsol, vtok) = (fl(40), fl(48)); f.trade(&h1::TradeIn { s, i, mint, user: wk, rel: flags & 4 != 0, buy: typ == 0, sol: fl(24), tok: fl(32), tok_raw: (fl(32) * 1e6).round() as u64, vsol, vtok, cup: u4(56), tip: u4(60), bt: u4(64), vs_raw: (vsol * 1e9) as u64, vt_raw: (vtok * 1e6) as u64, fr: 0.0125 }); }
            2 => { f.xfer(s, &mint, &wk, fl(32), (fl(32) * 1e6).round()); }
            3 => f.fail(s, &mint, &wk, flags & 2 != 0),
            _ => panic!("a bad stream record (type {typ})"),
        }
    }
    flush(&mut f, cur, &mut out, &mut n_cand, &mut n_state, &mut n_dec, &mut t_feat, &mut t_score, &mut us_state);
    out.flush().unwrap();
    us_state.sort_unstable();
    let q = |x: f64| us_state.get(((us_state.len() as f64 * x) as usize).min(us_state.len().saturating_sub(1))).copied().unwrap_or(0);
    let stats = serde_json::json!({"mode": mode, "events": n_ev, "states": n_state, "candidates": n_cand, "decisions": n_dec, "tokens_created": f.n_created, "tokens_idle_dropped": f.n_idle, "tokens_now": f.tokens(), "holders_now": f.holders(),
        "wall_s": t_all.elapsed().as_secs_f64(), "features_s": t_feat.as_secs_f64(), "scoring_s": t_score.as_secs_f64(),
        "score_us_per_state": {"mean": t_score.as_micros() as f64 / n_state.max(1) as f64, "p50": q(0.5), "p90": q(0.9), "p99": q(0.99), "max": us_state.last().copied().unwrap_or(0)},
        "feature_us_per_state": t_feat.as_micros() as f64 / n_state.max(1) as f64});
    std::fs::write(format!("{dir}/rust_{mode}.json"), stats.to_string()).unwrap();
    eprintln!("dip62n hm1 parity replay: {stats}");
}

// dip62q ("hm1_missing" / "hm1_acct_fallback" / "hm1_tier"): its own file, a child of this one (it uses these helpers)
#[path = "dip62q_hm1_tests.rs"]
mod dip62q_hm1;
