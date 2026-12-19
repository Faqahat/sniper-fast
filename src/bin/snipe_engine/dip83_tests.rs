// =====================================================================================================================
// dip83 tests: PATH0 (p0.rs; rtwin cell X; LWR3's PATH0 keys)
//  * the keys: absent = silent (no record / line / run_end part), every key parsed, bad values refused (the old value stays), "fpnm",
//    a "-ps" lane never, removal = back to today
//  * the pure rules: prep_slot (deadline = trigger + slack), min_out none = 1, cell_draw_x (x = 0 is cell_draw exactly), the direct lane's
//    own rate rule, the contest count, the map's resolution on the built lanes
//  * cell X's bytes: B-path0 on the map's lanes, min_out 1, its own nonce; the tipless direct copy on B's nonce (same buy / min_out, no tip,
//    the test wallet); fire_par writes what fire writes
//  * THE GOLDEN (dip83_golden_body.rs, constants printed by the SAME body compiled in the dip82c tree 418a5517): the twins' bytes, the twin
//    test's and LWR3's control records over a recorded sequence of control files, with every PATH0 key absent AND with every PATH0 key
//    present (cell_x 0: cells L / F / P are untouched by them)
// =====================================================================================================================
include!("dip83_golden_body.rs");
use super::p0::*;
use super::rtwinctl::{cell_draw, cell_draw_x, Cell, Keys, Recipe};
use arbx::tx::Pk;
use std::sync::Arc;

/// printed by dip83_gold_print in the dip82c tree (418a5517; logs/gold_82c.log)
const GOLD_82C: [&str; 3] = ["e0352bbeda5fd936d2ae388a66ed5fb6e8850f645490347cc19bad76f6e8665c", "1a8ec4cc70b84999c690c8fc53c1cc382a2b78386161d99bbf2ac6d27d03e96d",
    "b802e2089d42e59123beeedf1e41677cf6b55b4ab8f6490cf5f3885420af72f2"];

const ALL_P0: &str = r#""rtwin_deadline_slack": 0, "rtwin_ps_deadline_slack": 1, "rtwin_slip_mode": "none", "rtwin_lane_map": "fpnm", "rtwin_parallel_writes": true,
    "rtwin_cell_x": 0, "rtwin_contest": true, "lwr3_deadline_slack": 0, "lwr3_ps_deadline_slack": 1, "lwr3_slip_mode": "none", "lwr3_lane_map": {"JitoLabs": ["nozomi", "direct"], "other": ["nozomi"]},
    "lwr3_parallel_writes": true"#;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip83_golden_absent_and_present_keys_equal_dip82c() {
    let d = gold_digests("").await;
    eprintln!("dip83 golden (every PATH0 key absent): {d:?}");
    assert_eq!(d.iter().map(|s| s.as_str()).collect::<Vec<_>>(), GOLD_82C, "every PATH0 key absent = dip82c byte for byte");
    let d2 = gold_digests(ALL_P0).await;
    eprintln!("dip83 golden (every PATH0 key present, cell_x 0): {d2:?}");
    assert_eq!(d2.iter().map(|s| s.as_str()).collect::<Vec<_>>(), GOLD_82C, "the PATH0 keys change no L / F / P twin byte and no dip82c control record");
}

fn p0_of(n: &'static Names, files: &[&str]) -> (P0Ctl, Vec<Vec<(serde_json::Value, String)>>) {
    let mut c = P0Ctl::new(n);
    let outs = files.iter().map(|f| c.apply_bytes(f.as_bytes(), "/x/ctl.json")).collect();
    (c, outs)
}

#[test]
fn dip83_keys_absent_silent_parsed_refused_removed() {
    // absent: nothing, ever (other keys of the file do not wake it)
    let (c, o) = p0_of(&RT, &["{}", r#"{"rtwin": "live", "rtwin_size": 0.02, "lwr3": "log"}"#, "not json"]);
    assert!(o.iter().all(|x| x.is_empty()));
    assert!(!c.used && c.k == P0::default() && c.run_json().is_none());
    // every key
    let (c, o) = p0_of(&RT, &[&format!("{{{ALL_P0}}}")]);
    assert!(c.used);
    assert_eq!(c.k.dl, Some(0)); assert_eq!(c.k.ps_dl, Some(1)); assert!(c.k.slip_none); assert!(c.k.par); assert!(c.k.contest); assert_eq!(c.k.cell_x, 0);
    assert_eq!(c.k.map.as_ref(), Some(&fpnm_map())); assert_eq!(c.k.map_name.as_deref(), Some("fpnm"));
    assert_eq!(o[0].len(), 1, "one change record");
    assert_eq!(o[0][0].0["ok"], true);
    assert_eq!(o[0][0].0["dip83"]["rtwin_lane_map"], "fpnm");
    assert!(c.k.send_on() && c.k.wants_direct());
    // LWR3's names: its own keys only
    let (l, _) = p0_of(&LW, &[&format!("{{{ALL_P0}}}")]);
    assert_eq!(l.k.lanes_for("JitoLabs").unwrap(), &vec!["nozomi".to_string(), DIRECT.to_string()]);
    assert_eq!(l.k.lanes_for("AgaveBam").unwrap(), &vec!["nozomi".to_string()], "\"other\"");
    assert_eq!(l.k.cell_x, 0); assert!(!l.k.contest);
    // fpnm: BAM / FireBAM nozomi only; Jito / FD / Harmonic + direct; a client not named (Agave): the run's route
    let m = fpnm_map();
    let k = P0 { map: Some(m), ..Default::default() };
    assert_eq!(k.lanes_for("FireBAM").unwrap(), &vec!["nozomi".to_string()]);
    for c in ["JitoLabs", "Firedancer", "HarmonicAgave", "HarmonicFiredancer"] { assert!(k.lanes_for(c).unwrap().contains(&DIRECT.to_string())); }
    assert!(k.lanes_for("Agave").is_none());
    // bad values: refused, the old value stays
    let (c, o) = p0_of(&RT, &[r#"{"rtwin_deadline_slack": 1, "rtwin_slip_mode": "none"}"#,
        r#"{"rtwin_deadline_slack": 9, "rtwin_slip_mode": "tight", "rtwin_lane_map": {"JitoLabs": ["astralane-ps"]}, "rtwin_parallel_writes": "yes", "rtwin_cell_x": 2000}"#]);
    assert_eq!(o[1].iter().filter(|r| r.0["ok"] == false).count(), 5, "{:?}", o[1]);
    assert!(o[1].iter().all(|r| r.1.contains("REFUSED") || r.0["ok"] == true));
    assert_eq!(c.k.dl, Some(1)); assert!(c.k.slip_none); assert!(c.k.map.is_none()); assert!(!c.k.par); assert_eq!(c.k.cell_x, 0);
    // removed: back to today, one change record; then silent
    let (c, o) = p0_of(&RT, &[r#"{"rtwin_deadline_slack": 0}"#, "{}", "{}"]);
    assert_eq!(c.k, P0::default());
    assert_eq!(o[1].len(), 1); assert_eq!(o[1][0].0["dip83"]["rtwin_deadline_slack"], serde_json::Value::Null);
    assert!(o[2].is_empty());
}

#[test]
fn dip83_pure_rules() {
    // deadline = trigger + slack: prepare adds the run's N
    assert_eq!(prep_slot(1000, Some(0), Some(1)) + 1, 1000);
    assert_eq!(prep_slot(1000, Some(2), Some(1)) + 1, 1002);
    assert_eq!(prep_slot(1000, None, Some(1)), 1000, "absent: today");
    assert_eq!(prep_slot(1000, Some(0), None), 1000, "no guard: today (no deadline at all)");
    assert_eq!(min_out_of(true, 12345), 1);
    assert_eq!(min_out_of(false, 12345), 12345);
    // x = 0: the dip82c draw for every r; x > 0: X's share
    let mut r = 7u64;
    let (mut nx, n) = (0, 20_000);
    for _ in 0..n {
        r = super::rtwinctl::mix(r);
        assert_eq!(cell_draw_x(r, [70, 15, 15], 0), cell_draw(r, [70, 15, 15]));
        if cell_draw_x(r, [70, 15, 15], 100) == Cell::X { nx += 1; }
        assert_eq!(cell_draw_x(r, [0, 0, 1], 1000) == Cell::X, r % 1001 >= 1);
    }
    assert!((nx as f64 / n as f64 - 0.5).abs() < 0.02, "{nx}");
    let k = Keys::defaults(1_000_000_000);
    let rs = super::rtwinctl::recipes(Cell::X, &k, &["JitoLabs"]);
    assert_eq!(rs[0], Recipe { name: "A", cu_limit: k.cu_limit, cu_price: k.cu_price, extra: vec![] });
    assert_eq!((rs[1].name, rs[1].cu_limit, rs[1].cu_price), ("B-path0", k.cu_limit, k.cu_price));
    assert_eq!(Cell::X.s(), "X"); assert_eq!(Cell::X.b(), "B-path0");
    // the direct lane's own rate rule
    let mut q = std::collections::VecDeque::new();
    let t = std::time::Instant::now();
    for i in 0..DIRECT_PER_SEC { assert!(rate_room(&mut q, t, DIRECT_PER_SEC), "{i}"); }
    assert!(!rate_room(&mut q, t, DIRECT_PER_SEC));
    assert!(rate_room(&mut q, t + std::time::Duration::from_millis(1001), DIRECT_PER_SEC));
    // contest: other wallets strictly between the trigger (100, 5) and the landing
    let (u1, u2, me): (Pk, Pk, Pk) = ([1; 32], [2; 32], [9; 32]);
    let tape = vec![(100, 4, true, false, u1), (100, 5, true, false, u1), (100, 6, true, false, u1), (100, 7, false, false, u2), (100, 8, true, true, me),
        (100, 9, true, false, u2), (101, 0, true, false, u2)];
    let c = contest(&tape, (100, 5), (100, Some(9)));
    assert_eq!((c["ok_buys"].as_u64(), c["ok_sells"].as_u64(), c["wallets"].as_u64(), c["contested"].as_bool()), (Some(1), Some(1), Some(2), Some(false)));
    assert!(c["failed"].is_null());
    let c = contest(&tape, (100, 5), (101, Some(1)));
    assert_eq!((c["rival_txs"].as_u64(), c["contested"].as_bool(), c["partial"].as_bool()), (Some(4), Some(true), Some(false)));
    let c = contest(&tape, (100, 5), (101, None));
    assert_eq!((c["rival_txs"].as_u64(), c["partial"].as_bool()), (Some(3), Some(true)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip83_cell_x_bytes_map_min_out_direct_copy_and_fire_par() {
    let paths = g_lanes().await;
    let main = ed25519_dalek::SigningKey::from_bytes(&[0x80; 32]);
    let mu: Pk = main.verifying_key().to_bytes();
    let tk = ed25519_dalek::SigningKey::from_bytes(&[0x81; 32]);
    let tu: Pk = tk.verifying_key().to_bytes();
    let fm = super::fastfire::for_test(&main, mu, &paths.list);
    let f = fm.twin_fast(&tk, tu);
    let lookup = |n: &str| paths.index(n).map(|i| paths.list[i].clone());
    let k = Keys::defaults(1_000_000_000);
    // the map on the built lanes: JitoLabs -> nozomi + direct; an unknown lane is left out, said; a client not named -> None (the route)
    let p0k = P0 { map: Some([("JitoLabs".to_string(), vec!["nozomi".to_string(), DIRECT.to_string(), "nolane".to_string()])].into_iter().collect()), slip_none: true, ..Default::default() };
    let (fan_b, direct, skip) = resolve(&p0k, "JitoLabs", &lookup).unwrap();
    assert_eq!(fan_b.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["nozomi"]);
    assert!(direct);
    assert_eq!(skip, vec![("nolane".to_string(), "not_built")]);
    assert!(resolve(&p0k, "AgaveBam", &lookup).is_none());
    let fan_a: Vec<Arc<arbx::send::Path>> = ["nozomi", "staked-rpc"].iter().map(|n| lookup(n).unwrap()).collect();
    let mut mint = [0x80u8; 32];
    mint[31] = 0x16;
    let launch = arbx::snipe_build::launch_from_target(mint, [0xC8; 32]);
    let (n1, n2) = (([0xA1u8; 32], [0x11u8; 32]), ([0xB2u8; 32], [0x22u8; 32]));
    let (_, mo) = super::rtwinctl::quote_min_out(k.size, 30_000_000_000, 1_073_000_000_000_000, 95, 30, k.slip);
    let meta = super::lat::Meta { route: "dip83-test".into(), ..Default::default() };
    let rs = super::rtwinctl::recipes(Cell::X, &k, &["JitoLabs"]);
    let mob = min_out_of(p0k.slip_none, mo);
    let mut pp = super::rtwin::build_pair_x(&f, &launch, [1000, 1000], [mo, mob], k.size, [0; 6], [n1, n2], &rs, [fan_a.clone(), fan_b.clone()], &meta).unwrap();
    let buy_disc = arbx::snipe_build::BUY_EXACT_QUOTE_IN_V3_DISC;
    let buy_of = |raw: &[u8]| {
        let (t, _) = arbx::tx::parse_wire(raw).unwrap();
        let ix = t.ixs.iter().find(|ix| ix.data.starts_with(&buy_disc)).unwrap();
        (t.keys[0], u64::from_le_bytes(ix.data[8..16].try_into().unwrap()), u64::from_le_bytes(ix.data[16..24].try_into().unwrap()), t.ixs.len())
    };
    for (i, p) in pp.iter_mut().enumerate() {
        f.nv_sign_all(p);
        for v in &p.nonce.as_ref().unwrap().vars {
            let (payer, size, m, _) = buy_of(&v.raw);
            assert_eq!((payer, size, m), (tu, k.size, if i == 0 { mo } else { 1 }), "twin {i}: A today's min_out, B-path0 min_out 1, the test wallet");
        }
    }
    assert_eq!(pp[1].fan.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["nozomi"]);
    // the direct copy: B's nonce, B's buy and min_out, NO tip, the test wallet; v0; signature verifies
    let (raw, sig) = super::rtwin::direct_tx(&f, &launch, &rs[1], n2, k.size, mob, pp[1].deadline).unwrap();
    let (t, _) = arbx::tx::parse_wire(&raw).unwrap();
    assert_eq!(t.keys[0], tu);
    assert!(!t.keys.contains(&mu));
    let tips = t.ixs.iter().filter(|ix| t.keys[ix.program as usize] == [0u8; 32] && ix.data.len() == 12 && ix.data[..4] == 2u32.to_le_bytes()).count();
    assert_eq!(tips, 0, "untipped");
    assert_eq!(t.ixs[0].data[..4], 4u32.to_le_bytes(), "AdvanceNonceAccount first");
    assert_eq!(t.keys[t.ixs[0].accounts[0] as usize], n2.0, "B's own nonce account: at most one of B's copies lands");
    assert_eq!(buy_of(&raw).2, 1);
    // = the tipless variant a fan with an untipped lane would carry, byte for byte
    let mut pt = super::rtwin::build_pair_x(&f, &launch, [1000, 1000], [mo, mob], k.size, [0; 6], [n1, n2], &rs, [fan_a.clone(), vec![lookup("staked-rpc").unwrap()]], &meta).unwrap();
    f.nv_sign_all(&mut pt[1]);
    let tl = pt[1].nonce.as_ref().unwrap().vars.iter().find(|v| v.tip.is_none()).unwrap();
    assert_eq!(tl.raw, raw, "the direct copy = the tipless nonce variant");
    assert_eq!(tl.sig, sig);
    // fire_par writes what fire writes (the same paths, kinds and statuses; here every path is the async kind of for_test)
    let mut p1 = super::rtwin::build_pair_x(&f, &launch, [1000, 1000], [mo, mob], k.size, [0; 6], [n1, n2], &rs, [fan_a.clone(), fan_a.clone()], &meta).unwrap();
    let a = f.fire(&mut p1[0]);
    let b = f.fire_par(&mut p1[1]);
    let key = |r: &super::fastfire::FireRec| { let mut v: Vec<(String, &str, &str)> = r.w.iter().map(|w| (w.0.clone(), w.1, w.4)).collect(); v.sort(); v };
    assert_eq!(key(&a), key(&b));
}
