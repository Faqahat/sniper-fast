// =====================================================================================================================
// dip71 LR1 "mid" trigger family tests (lr1ctl.rs; the book: src/lr1.rs tests_mid). Owner 8 Dec ~7 PM PKT; spec:
// ~/sniper-studies/sniper-validate-mom-1208/FINDINGS.md 9.
//  * the keys: lr1_family / lr1_mid_min_buy / lr1_mid_rate / lr1_mid_max_per_hour parsed and refused (the old value stays); absent = "create"
//    = dip62s (the state, the change records and the run_end carry no mid key; the book follows the create slot only)
//  * the family switch moves the book (mid: light state from the create on; create: dip62s's create-slot book)
//  * NEVER A SEND IN LOG: send_kind (the one decision on_trigger sends by) is None for log / off whatever the family; probe = a probe
//    (min_out u64::MAX: can never fill), live = a live buy
//  * the lr1_probe record of a mid probe: family, its trigger's buy, that slot's buys so far, late (a later slot / not landed); the status
//    part with a not-landed probe counted LATE in the median
// =====================================================================================================================
use super::lr1ctl::*;
use super::pslive::ps55_mh1::Kv;
use arbx::lr1;
use arbx::tx::Pk;

const SOL: u64 = 1_000_000_000;
const USER: Pk = [0x5Au8; 32];
fn st(can_send: bool) -> Lr1 { Lr1::new(can_send, SOL, USER, None) }
fn put(l: &mut Lr1, j: &str) -> Vec<Out> { l.apply(ctl_parse(j.as_bytes(), SOL), "/ctl.json") }

#[test]
fn dip71_lr1mid_keys() {
    let c = ctl_parse(br#"{"lr1": "log", "lr1_family": "mid", "lr1_mid_min_buy": 0.4, "lr1_mid_rate": 0.3, "lr1_mid_max_per_hour": 60}"#, SOL).unwrap();
    assert!(c.errs.is_empty(), "{:?}", c.errs);
    assert_eq!(c.fam, Kv::Val(lr1::Family::Mid));
    assert_eq!(c.mmin, Kv::Val(400_000_000));
    assert_eq!(c.mrate, Kv::Val(0.3));
    assert_eq!(c.mcap, Kv::Val(60));
    for (j, k) in [(r#"{"lr1_family": "late"}"#, K_FAM), (r#"{"lr1_mid_min_buy": 0.05}"#, K_MMIN), (r#"{"lr1_mid_rate": 1.5}"#, K_MRATE), (r#"{"lr1_mid_max_per_hour": 0}"#, K_MCAP)] {
        let c = ctl_parse(j.as_bytes(), SOL).unwrap();
        assert!(c.errs.len() == 1 && c.errs[0].0 == k, "{j}: {:?}", c.errs);
    }
    // absent = create = dip62s: the defaults, no mid key in the change record or the run_end
    let k = Keys::defaults(SOL);
    assert_eq!((k.fam, k.mid), (lr1::Family::Create, lr1::MidCfg { min_buy: 1_000_000_000, rate: 0.3, max_per_hour: 60 }));
    let mut l = st(true);
    let o = put(&mut l, r#"{"lr1": "log"}"#);
    let ch = o.iter().find(|x| x.rec["ok"] == true).expect("a change record");
    assert!(ch.rec["dip62s"].get(K_FAM).is_none() && ch.rec["dip62s"].get(K_MRATE).is_none(), "{}", ch.rec);
    let j = l.json().unwrap();
    assert!(j["keys"].get(K_FAM).is_none() && j.get("family").is_none() && j.get("mid").is_none(), "{j}");
    assert!(!l.book.is_mid() && !l.line().contains("family MID"));
    // mid: the book follows the later life; the keys reach it; a bad value keeps the old one
    let o = put(&mut l, r#"{"lr1": "log", "lr1_family": "mid", "lr1_mid_min_buy": 0.4, "lr1_mid_rate": 0.5, "lr1_mid_max_per_hour": 30}"#);
    let ch = o.iter().find(|x| x.rec["ok"] == true).expect("a change record");
    assert_eq!((ch.rec["dip62s"][K_FAM].as_str(), ch.rec["dip62s"][K_MMIN].as_f64()), (Some("mid"), Some(0.4)));
    assert!(l.book.is_mid() && l.book.mcfg == lr1::MidCfg { min_buy: 400_000_000, rate: 0.5, max_per_hour: 30 });
    put(&mut l, r#"{"lr1": "log", "lr1_family": "mid", "lr1_mid_min_buy": 0.4, "lr1_mid_rate": 7, "lr1_mid_max_per_hour": 30}"#);
    assert_eq!(l.k.mid.rate, 0.5, "the old value stays");
    l.book.create([0x11; 32], 1000, [0xC1; 32], [0xC2; 32], false);
    assert!(l.book.mid.contains_key(&[0x11; 32]) && l.book.toks.is_empty());
    let j = l.json().unwrap();
    assert!(j["keys"][K_FAM] == "mid" && j["family"] == "mid" && j["mid"]["stats"].as_str().is_some(), "{j}");
    assert!(l.line().contains("family MID (buy >= 0.40 SOL, rate 0.5, cap 30/h): creates 1"), "{}", l.line());
    // back to create: dip62s's book
    put(&mut l, r#"{"lr1": "log"}"#);
    assert!(!l.book.is_mid() && l.book.mid.is_empty());
}

/// NEVER A SEND IN LOG (every family): on_trigger sends only through send_kind; probe = min_out u64::MAX (can never fill), live = the guard
#[test]
fn dip71_lr1mid_log_never_sends_probe_is_min_out_max() {
    for would in [true, false] {
        assert_eq!(send_kind(would, Mode::Log), None);
        assert_eq!(send_kind(would, Mode::Off), None);
    }
    assert_eq!(send_kind(false, Mode::Probe), None);
    assert_eq!(send_kind(false, Mode::Live), None);
    assert_eq!(send_kind(true, Mode::Probe), Some(true));
    assert_eq!(send_kind(true, Mode::Live), Some(false));
    // the probe's buy: min_out u64::MAX whatever the curve (the same min_out on_trigger builds from l.probe())
    for (v, t) in [(36_000_000_000u64, 894_000_000_000_000u64), (79_000_000_000, 407_000_000_000_000)] { assert_eq!(min_out(true, 200_000_000, v, t, 95, 30, 1.05), u64::MAX); }
    // a mid trigger in log with every live check passing would fire (counted) and nothing is sent: the mode decides, not the family
    let mut l = st(true);
    put(&mut l, r#"{"lr1": "log", "lr1_family": "mid"}"#);
    assert_eq!((l.mode, l.probe()), (Mode::Log, false));
    // a probe / live in the file at the first read is HELD at log (dip62s's rule, the mid family too)
    let mut l = st(true);
    put(&mut l, r#"{"lr1": "probe", "lr1_family": "mid"}"#);
    assert!(l.mode == Mode::Log && l.held);
}

/// the lr1_probe record of a MID probe and the status part (a not-landed probe counts LATE)
#[test]
fn dip71_lr1mid_probe_record_and_late() {
    let mint = [0x44u8; 32];
    let p = super::LivePos { mint, launch: arbx::snipe_build::launch_from_target(mint, [0xC1; 32]), dump_sig: "TRIG".into(), dump_slot: 500, dump_idx: 120, t_dump_rx: 1_000_000_000,
        dump_vsol: 0, dump_vtok: 0, score: 0.0, t_fire_ns: 1_002_000_000, buy_sig: "BUY".into(), buy_sig_b: [1; 64], route: "route:jito".into(), leader: "L".into(), client: "C".into(),
        tips: 1000, spend: 200_000_000, min_out: u64::MAX, send_slot: 500, land: None, tokens: 0, sol_in: 0, buy_ok: None, exit: None, sell_land: None, pos: None,
        fired_at: std::time::Instant::now(), vars: Vec::new(), reg: false,
        lr1: Some(super::Lr1Pos { probe: true, id: 9, hold: 1, cu: None, logged: false, land: None, mid: Some((1_500_000_000, 4, 6_200_000_000, 340)) }) };
    let r = super::lr1_probe_rec(&p, 9, Some(500), Some(185), Some(10_500), None, Some(1_040_000_000), "exec");
    assert_eq!((r["family"].as_str(), r["mid"]["trigger_sol"].as_f64(), r["mid"]["slot_buys_so_far"].as_u64(), r["mid"]["age"].as_u64(), r["mid"]["late"].as_bool()),
        (Some("mid"), Some(1.5), Some(4), Some(340), Some(false)));
    assert!(r["mid"]["slot_failed_txs"].is_null() && r["pos_after_trigger"] == 65);
    let r = super::lr1_probe_rec(&p, 9, None, None, None, None, None, "rpc_poll");
    assert_eq!((r["result"].as_str(), r["mid"]["late"].as_bool()), (Some("not_landed"), Some(true)));
    let r = super::lr1_probe_rec(&p, 9, Some(501), Some(3), None, None, None, "rpc_poll");
    assert_eq!(r["mid"]["late"].as_bool(), Some(true), "a later slot = late");
    // a create-family probe's record is dip62s's (no family / mid fields)
    let mut q = p;
    q.lr1 = Some(super::Lr1Pos { probe: true, id: 9, hold: 1, cu: None, logged: false, land: None, mid: None });
    let r = super::lr1_probe_rec(&q, 9, Some(500), Some(185), Some(10_500), None, Some(1_040_000_000), "exec");
    assert!(r.get("family").is_none() && r.get("mid").is_none());
    // the median with a not-landed probe and a next-slot probe counted LATE
    let mut l = st(true);
    put(&mut l, r#"{"lr1": "log", "lr1_family": "mid"}"#);
    l.p_pos = vec![40, 60]; l.p_landed = 3; l.p_next = 1; l.p_not_landed = 1;
    assert_eq!(l.probe_med_all(), Some(60), "4 resolved: 40, 60, late, late -> the 2nd (lower median)");
    assert_eq!(l.probe_late(), (0.5, 4));
    l.p_not_landed = 3;
    assert_eq!(l.probe_med_all(), Some(i64::MAX), "mostly late");
    assert!(l.line().contains("probes: median late late (next slot + not landed) 67% of 6"), "{}", l.line());
}
