// =====================================================================================================================
// dip72 tests: the LR1 "mid" family on the strategy's (LWR3's) rules for the Phase-2 landing probe (owner 9 Dec 2026 ~8 PM PKT;
// ~/sniper-studies/sniper-dip72-probe). The book's own rules: src/lr1.rs tests_mid72.
//  * the keys lr1_mid_wallets / lr1_mid_min_score / lr1_mid_max_vsol / lr1_mid_gap_slots: parsed, refused (the old value stays); every one
//    absent = dip71 (state defaults, no dip72 key in the change record / run_end, dip71's status line)
//  * the wallet table on its loader thread: in / out / score / reload on its mtime / a bad file keeps the old one (said aloud) / a missing
//    file = fail closed
//  * NEVER A SEND IN LOG with the table in force; a probe = min_out u64::MAX
//  * send_lr1_ab: one recipe per MINT (stable), the reactive "ps_lanes" opt-in, and the lr1_probe record: recipe, cell, CU limit / price,
//    copies with the landed one, w_score; a profile probe's failed-tx fee = its own CU limit x price
// =====================================================================================================================
use super::lr1ctl::*;
use super::pslive::ps55_mh1::Kv;
use arbx::lr1;
use arbx::tx::Pk;
use std::sync::Arc;

const SOL: u64 = 1_000_000_000;
const USER: Pk = [0x5Au8; 32];
fn st(can_send: bool) -> Lr1 { Lr1::new(can_send, SOL, USER, None) }
fn put(l: &mut Lr1, j: &str) -> Vec<Out> { l.apply(ctl_parse(j.as_bytes(), SOL), "/ctl.json") }
fn b58(k: &Pk) -> String { bs58::encode(k).into_string() }
fn tmpdir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("dip72_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn write_table(p: &std::path::Path, ws: &[(Pk, f64)], age_s: u64) {
    let o: serde_json::Map<String, serde_json::Value> = ws.iter().map(|(k, v)| (b58(k), serde_json::json!(v))).collect();
    std::fs::write(p, serde_json::json!({"lr1_mid_wallets": 1, "wallets": o, "meta": {"built_utc": "test"}}).to_string()).unwrap();
    // a distinct mtime per write (the reload is on the mtime)
    let t = std::time::SystemTime::now() - std::time::Duration::from_secs(age_s);
    std::fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
}
/// the loader thread's result taken (as check() does), up to 3 s
fn load(l: &mut Lr1) -> Vec<Out> {
    let mut out = l.wal_files();
    for _ in 0..300 {
        if !out.is_empty() { return out; }
        std::thread::sleep(std::time::Duration::from_millis(10));
        out = l.wal_take();
    }
    out
}

#[test]
fn dip72_keys_and_absent_is_dip71() {
    let c = ctl_parse(br#"{"lr1": "log", "lr1_family": "mid", "lr1_mid_wallets": "/w.json", "lr1_mid_min_score": 0.02, "lr1_mid_max_vsol": 82, "lr1_mid_gap_slots": 3,
        "lr1_mid_min_buy": 0.1, "lr1_mid_max_per_hour": 300}"#, SOL).unwrap();
    assert!(c.errs.is_empty(), "{:?}", c.errs);
    assert_eq!((c.mwal, c.mscore, c.mvsol, c.mgap), (Kv::Val("/w.json".to_string()), Kv::Val(0.02), Kv::Val(82_000_000_000), Kv::Val(3)));
    assert_eq!((c.mmin, c.mcap), (Kv::Val(100_000_000), Kv::Val(300)));
    for (j, k) in [(r#"{"lr1_mid_wallets": ""}"#, K_MWAL), (r#"{"lr1_mid_wallets": 5}"#, K_MWAL), (r#"{"lr1_mid_min_score": "x"}"#, K_MSCORE), (r#"{"lr1_mid_min_score": 2e6}"#, K_MSCORE),
        (r#"{"lr1_mid_max_vsol": 9}"#, K_MVSOL), (r#"{"lr1_mid_max_vsol": 101}"#, K_MVSOL), (r#"{"lr1_mid_gap_slots": 0}"#, K_MGAP), (r#"{"lr1_mid_gap_slots": 1.5}"#, K_MGAP)] {
        let c = ctl_parse(j.as_bytes(), SOL).unwrap();
        assert!(c.errs.len() == 1 && c.errs[0].0 == k, "{j}: {:?}", c.errs);
    }
    // absent = dip71: the defaults; the change record, the run_end and the status line carry no dip72 key
    let k = Keys::defaults(SOL);
    assert_eq!((k.mx, k.mwal.clone(), k.x72()), (lr1::MidExt::default(), None, false));
    let mut l = st(true);
    let o = put(&mut l, r#"{"lr1": "log", "lr1_family": "mid", "lr1_mid_min_buy": 0.4}"#);
    let ch = o.iter().find(|x| x.rec["ok"] == true).expect("a change record");
    assert!(K72_KEYS.iter().all(|k| ch.rec["dip62s"].get(*k).is_none()), "{}", ch.rec);
    let j = l.json().unwrap();
    assert!(K72_KEYS.iter().all(|k| j["keys"].get(*k).is_none()) && j["mid"].get("x72").is_none(), "{j}");
    assert!(!l.line().contains("wallet table") && !l.line().contains("gap "), "{}", l.line());
    assert_eq!(l.book.mx, lr1::MidExt::default());
    // the keys reach the book; a bad value keeps the old one
    put(&mut l, r#"{"lr1": "log", "lr1_family": "mid", "lr1_mid_min_buy": 0.4, "lr1_mid_wallets": "/nope.json", "lr1_mid_min_score": 0.5, "lr1_mid_max_vsol": 82, "lr1_mid_gap_slots": 3}"#);
    assert_eq!(l.book.mx, lr1::MidExt { wallets: true, min_score: Some(0.5), max_vsol: 82_000_000_000, gap: 3 });
    put(&mut l, r#"{"lr1": "log", "lr1_family": "mid", "lr1_mid_min_buy": 0.4, "lr1_mid_wallets": "/nope.json", "lr1_mid_min_score": 0.5, "lr1_mid_max_vsol": 7, "lr1_mid_gap_slots": 3}"#);
    assert_eq!(l.k.mx.max_vsol, 82_000_000_000, "the old value stays");
    let j = l.json().unwrap();
    assert!(j["keys"][K_MWAL] == "/nope.json" && j["keys"][K_MGAP] == 3 && j["mid"]["x72"]["gap"] == 3, "{j}");
    assert!(l.line().contains("wallet table NONE (fail closed) score >= 0.5") && l.line().contains("vSOL < 82, gap 3 slots"), "{}", l.line());
    // the keys gone: dip71 again (no table, no filter)
    put(&mut l, r#"{"lr1": "log", "lr1_family": "mid"}"#);
    assert!(l.book.mx == lr1::MidExt::default() && l.book.wal.is_none() && l.k.mwal.is_none());
}
const K72_KEYS: [&str; 4] = [K_MWAL, K_MSCORE, K_MVSOL, K_MGAP];

/// the wallet table: loaded on its thread, in / out / score, reloaded on its mtime, a bad file keeps the old one (said aloud), missing = fail closed
#[test]
fn dip72_wallet_table_load_reload_bad() {
    let d = tmpdir("wal");
    let p = d.join("w.json");
    let (a, b, c) = ([0xA1u8; 32], [0xB1u8; 32], [0xD1u8; 32]);
    let (m, cr, sg) = ([0x11u8; 32], [0xC1u8; 32], [0xC2u8; 32]);
    let mut l = st(true);
    let ps = p.to_str().unwrap().to_string();
    put(&mut l, &format!(r#"{{"lr1": "log", "lr1_family": "mid", "lr1_mid_min_buy": 0.1, "lr1_mid_rate": 1.0, "lr1_mid_wallets": "{ps}", "lr1_mid_min_score": 0.5, "lr1_mid_gap_slots": 3}}"#));
    l.book.create(m, 1000, cr, sg, false);
    let buy = |l: &mut Lr1, s: u64, i: u32, u: Pk| l.book.trade_mid(&m, s, i, 0, u, true, 200_000_000, 1_000, 40_000_000_000, 800_000_000_000_000, 3_600_000_000_000);
    // the file missing: NOT loaded, said aloud, no trigger (fail closed)
    let o = load(&mut l);
    assert!(o.len() == 1 && o[0].rec["ev"] == "lr1_mid_wallets" && o[0].rec["ok"] == false && o[0].line.contains("NONE in use: no mid trigger"), "{:?}", o.iter().map(|x| &x.line).collect::<Vec<_>>());
    assert!(buy(&mut l, 1003, 1, a).is_none() && l.book.wst.no_table == 1);
    // the file appears: loaded (its mtime moved)
    write_table(&p, &[(a, 0.9), (b, 0.1)], 30);
    let o = load(&mut l);
    assert!(o.len() == 1 && o[0].rec["ok"] == true && o[0].line.contains("LR1 MID WALLET TABLE loaded") && o[0].line.contains("2 wallets"), "{:?}", o.iter().map(|x| &x.line).collect::<Vec<_>>());
    let id1 = l.book.wal.as_ref().unwrap().id.clone();
    let t = buy(&mut l, 1004, 1, a).expect("listed, 0.9 >= 0.5");
    assert_eq!(t.mid.unwrap().wscore, Some(0.9));
    assert!(buy(&mut l, 1008, 1, b).is_none() && buy(&mut l, 1008, 2, c).is_none());
    assert_eq!((l.book.wst.below, l.book.wst.not_listed, l.book.wst.listed), (1, 1, 1));
    // the same mtime: nothing re-read
    assert!(l.wal_files().is_empty() && !l.wal_loading_now());
    // a BAD file: refused aloud, the old table stays
    std::fs::write(&p, b"{\"lr1_mid_wallets\": 1, \"wallets\": {\"zzz\": 1}}").unwrap();
    std::fs::File::options().write(true).open(&p).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(20)).unwrap();
    let o = load(&mut l);
    assert!(o.len() == 1 && o[0].rec["ok"] == false && o[0].line.contains(&format!("the old one stays ({id1})")), "{:?}", o.iter().map(|x| &x.line).collect::<Vec<_>>());
    assert_eq!(l.book.wal.as_ref().unwrap().id, id1);
    assert!(buy(&mut l, 1012, 1, a).is_some(), "the old table in force");
    // a new good file: c listed now, a gone
    write_table(&p, &[(c, 0.6)], 10);
    let o = load(&mut l);
    assert!(o[0].rec["ok"] == true && l.book.wal.as_ref().unwrap().id != id1);
    assert!(buy(&mut l, 1016, 1, a).is_none() && buy(&mut l, 1016, 2, c).is_some());
    assert!(l.line().contains("wallet table ") && l.line().contains("(1w) score >= 0.5"), "{}", l.line());
    let j = l.json().unwrap();
    assert!(j["mid"]["x72"]["table"]["n"] == 1 && j["mid"]["x72"]["wallets"].as_str().unwrap().contains("listed: 3"), "{j}");
    let _ = std::fs::remove_dir_all(&d);
}

/// NEVER A SEND IN LOG with the table in force (the mode decides); a probe's buy can never fill (min_out u64::MAX)
#[test]
fn dip72_log_never_sends_probe_min_out_max() {
    let mut l = st(true);
    put(&mut l, r#"{"lr1": "log", "lr1_family": "mid", "lr1_mid_wallets": "/w.json", "lr1_mid_min_buy": 0.1}"#);
    assert_eq!((l.mode, send_kind(true, l.mode)), (Mode::Log, None));
    // probe at the first read: HELD at log; then log -> probe: a would-fire is a probe, its min_out u64::MAX
    let mut l = st(true);
    put(&mut l, r#"{"lr1": "probe", "lr1_family": "mid", "lr1_mid_wallets": "/w.json"}"#);
    assert!(l.mode == Mode::Log && l.held && send_kind(true, l.mode).is_none());
    put(&mut l, r#"{"lr1": "log", "lr1_family": "mid", "lr1_mid_wallets": "/w.json"}"#);
    put(&mut l, r#"{"lr1": "probe", "lr1_family": "mid", "lr1_mid_wallets": "/w.json"}"#);
    assert!(l.probe() && send_kind(true, l.mode) == Some(true) && send_kind(false, l.mode).is_none());
    assert_eq!(min_out(l.probe(), l.k.size, 40_000_000_000, 800_000_000_000_000, 95, 30, l.k.guard), u64::MAX);
    // a run that does not send: probe refused (log)
    let mut l = st(false);
    put(&mut l, r#"{"lr1": "log", "lr1_family": "mid"}"#);
    put(&mut l, r#"{"lr1": "probe", "lr1_family": "mid"}"#);
    assert_eq!(l.mode, Mode::Log);
}

/// the lr1_probe record with a recipe (send note) and a table score: recipe, cell, CU, copies (the landed one marked), w_score; a profile
/// probe's fee basis; no note = dip71's record
#[test]
fn dip72_probe_record_recipe_copies_and_fee() {
    let mint = [0x45u8; 32];
    let mk = |id: u64, buy_sig: &str| super::LivePos { mint, launch: arbx::snipe_build::launch_from_target(mint, [0xC1; 32]), dump_sig: "TRIG".into(), dump_slot: 500, dump_idx: 120,
        t_dump_rx: 1_000_000_000, dump_vsol: 0, dump_vtok: 0, score: 0.0, t_fire_ns: 1_002_000_000, buy_sig: buy_sig.into(), buy_sig_b: [1; 64], route: "sp:ra".into(), leader: "L".into(),
        client: "C".into(), tips: 2_000_000, spend: 200_000_000, min_out: u64::MAX, send_slot: 500, land: None, tokens: 0, sol_in: 0, buy_ok: None, exit: None, sell_land: None, pos: None,
        fired_at: std::time::Instant::now(), vars: Vec::new(), reg: false,
        lr1: Some(super::Lr1Pos { probe: true, id, hold: 1, cu: None, logged: false, land: None, mid: Some((1_500_000_000, 4, 6_200_000_000, 340)) }) };
    // a profile probe: one signed tx to two lanes
    let id = 7_200_001;
    note_wscore(id, 0.75);
    note_send(id, send_desc("ra", Some(1), 100_000, 10_000_000, vec![serde_json::json!({"sig": "SIGA", "lanes": ["speedlanding-ps", "astralane-ps"], "tip": 2_000_000})]),
        Some(5_000 + 100_000 * 10_000_000 / 1_000_000));
    assert_eq!(note_fee(id), Some(1_005_000));
    let p = mk(id, "SIGA");
    let r = super::lr1_probe_rec(&p, id, Some(500), Some(160), None, Some("custom 6042".into()), Some(1_030_000_000), "exec");
    assert_eq!((r["recipe"].as_str(), r["recipe_cell"].as_u64(), r["cu_limit"].as_u64(), r["cu_price"].as_u64(), r["fee_basis"].as_u64()),
        (Some("ra"), Some(1), Some(100_000), Some(10_000_000), Some(1_005_000)));
    assert_eq!((r["copies"][0]["landed"]["slot"].as_u64(), r["copies"][0]["landed"]["idx"].as_u64(), r["copies"][0]["err"].as_str()), (Some(500), Some(160), Some("custom 6042")));
    assert_eq!((r["mid"]["w_score"].as_f64(), r["pos_after_trigger"].as_i64(), r["family"].as_str()), (Some(0.75), Some(40), Some("mid")));
    // base nonce variants: the landed variant marked, the others null; not landed: every copy null
    let id2 = 7_200_002;
    note_send(id2, send_desc("base", Some(0), 100_000, 5_000_000, vec![serde_json::json!({"sig": "V1", "lanes": ["falcon", "falcon-udp"], "tip": 1_000_000}),
        serde_json::json!({"sig": "V2", "lanes": ["nozomi"], "tip": 1_000_000})]), None);
    assert_eq!(note_fee(id2), None, "base: the land poll's fee as before");
    let r = super::lr1_probe_rec(&mk(id2, "V2"), id2, Some(501), Some(9), None, None, None, "rpc_poll");
    assert!(r["copies"][0]["landed"].is_null() && r["copies"][1]["landed"]["slot"] == 501 && r["recipe"] == "base" && r["mid"].get("w_score").is_none(), "{r}");
    let r = super::lr1_probe_rec(&mk(id2, "V2"), id2, None, None, None, None, None, "rpc_poll");
    assert!(r["copies"].as_array().unwrap().iter().all(|c| c["landed"].is_null()));
    // no note: dip71's record (no recipe / copies)
    let r = super::lr1_probe_rec(&mk(7_200_003, "X"), 7_200_003, Some(500), Some(160), None, None, None, "exec");
    assert!(r.get("recipe").is_none() && r.get("copies").is_none() && r["mid"].get("w_score").is_none());
    note_drop(id); note_drop(id2);
    assert!(note_get(id).is_none());
}

/// send_lr1_ab over the probe recipes: one recipe per MINT (stable), each cell's lanes / CU / tips; "ps_lanes" lets a reactive profile use
/// pre-send lanes (refused without it)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip72_ab_per_mint_and_ps_lanes() {
    use super::sendctl as sct;
    use arbx::sendprof::LaneInfo;
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![
        toml_of("name = \"speedlanding-ps\"\nkind = \"speed-landing\"\nurl = \"http://127.0.0.1:1/?k=t72\"\ntip_lamports = 1000000\n"),
        toml_of("name = \"astralane-ps\"\nkind = \"iris\"\nurl = \"http://127.0.0.1:1/?k=t72\"\ntip_lamports = 100000\n"),
        toml_of("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\n"),
        toml_of("name = \"helius-swqos\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 200000\n"),
        toml_of("name = \"nozomi\"\nkind = \"nozomi\"\nurl = \"http://127.0.0.1:1/?c=t72\"\ntip_lamports = 1000000\n"),
    ];
    let paths = arbx::send::Paths::new(&pcs, arbx::send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap().0;
    let lanes: Vec<LaneInfo> = paths.list.iter().map(|p| LaneInfo::of_kind(&p.name, true, p.kind.min_tip(), &sct::kind_name(p.kind))).collect();
    let file = |ps: bool| format!(r#"{{"send_profiles": 1, "profiles": {{
      "ra": {{"use": "reactive", {} "cu_limit": 100000, "cu_price": {{"fixed": 10000000}}, "intents": 1, "copies": 1,
             "lanes": [{{"lane": "speedlanding-ps", "tip": 1000000}}, {{"lane": "astralane-ps", "tip": 1000000}}], "deadline_slots": 1, "max_per_sec": 5}},
      "rs": {{"use": "reactive", "cu_limit": 100000, "cu_price": {{"fixed": 10000000}}, "intents": 1, "copies": 1,
             "lanes": [{{"lane": "staked-rpc"}}, {{"lane": "helius-swqos"}}], "deadline_slots": 1, "max_per_sec": 5}},
      "rq": {{"use": "reactive", "cu_limit": 100000, "cu_price": {{"fixed": 10000000}}, "intents": 1, "copies": 1,
             "lanes": [{{"lane": "nozomi", "tip": 1000000}}], "deadline_slots": 1, "max_per_sec": 5}}}}}}"#, if ps { r#""ps_lanes": true,"# } else { "" });
    // without the opt-in a reactive profile on "-ps" lanes is refused (the whole file); with it, it loads and says so in its json
    let e = arbx::sendprof::parse(file(false).as_bytes(), &lanes).unwrap_err();
    assert!(e.contains("is a pre-send lane") && e.contains("ps_lanes"), "{e}");
    let f = arbx::sendprof::parse(file(true).as_bytes(), &lanes).unwrap();
    assert_eq!(f.get("ra").unwrap().json()["ps_lanes"], true);
    assert!(f.get("rs").unwrap().json().get("ps_lanes").is_none(), "only when set");
    let e = arbx::sendprof::parse(br#"{"send_profiles": 1, "profiles": {"p": {"cu_limit": 90000, "cu_price": {"fixed": 1}, "intents": 1, "copies": 1, "ps_lanes": true,
        "lanes": [{"lane": "speedlanding-ps"}], "deadline_slots": 1, "max_per_sec": 5}}}"#, &lanes).unwrap_err();
    assert!(e.contains("is for a reactive profile"), "{e}");
    // the A/B: one recipe per mint, stable, every cell seen; base = today's buy (tagged cell 0)
    let mut s = sct::SendState::base();
    s.file = Arc::new(f);
    let names = vec!["base".to_string(), "ra".into(), "rs".into(), "rq".into()];
    s.assign[sct::ArmK::Lr1 as usize] = sct::Assign::Ab(names.clone());
    let mut seen = [0u32; 4];
    for i in 0..400u32 {
        let mut m = [0x33u8; 32]; m[..4].copy_from_slice(&i.to_le_bytes());
        let x = sct::reactive_in(&s, sct::ArmK::Lr1, &m, &paths.list).expect("an A/B cell");
        let y = sct::reactive_in(&s, sct::ArmK::Lr1, &m, &paths.list).unwrap();
        let c = x.cell.unwrap();
        assert_eq!((c, y.cell), (arbx::sendprof::ab_cell(&m, 4), Some(c)), "stable per mint");
        assert_eq!(x.prof.as_ref().map_or("base", |p| p.name.as_str()), names[c]);
        if let Some(p) = &x.prof {
            let fan: Vec<&str> = x.fan.as_ref().unwrap().iter().map(|q| q.name.as_str()).collect();
            let want: Vec<&str> = p.lanes.iter().map(|l| l.lane.as_str()).collect();
            assert_eq!(fan, want);
            assert_eq!((p.cu_limit, p.copy_price(0, 0)), (100_000, 10_000_000));
        }
        seen[c] += 1;
    }
    assert!(seen.iter().all(|n| *n > 60), "{seen:?}");
    // the regular arm is untouched by send_lr1_ab
    assert!(sct::reactive_in(&s, sct::ArmK::Regular, &[0x33u8; 32], &paths.list).is_none());
}

/// the hand-off's recipes (ops/strategies/lr1probe/send_profiles_recipes.json) merged into r129's profile file parse on the AMS lane list
/// (names / kinds as r129's fires, the lead's list and the dip72 QUIC side file give them: a lane missing on the server refuses the whole
/// file there, the old one stays); each recipe's CU limit / price / tips as costed in BUILD.md; the owner's lane rules: no profile names
/// bolt / bolt-ps; every profile naming solami is reactive and probe_only (pre-send profiles cannot name it: not a "-ps" lane)
#[test]
fn dip72_recipes_parse_on_ams_lanes() {
    use arbx::config::SendKind as K;
    use arbx::sendprof::LaneInfo;
    let ams = [("staked-rpc", K::Rpc), ("tpu-direct", K::Tpu), ("helius-swqos", K::Helius), ("helius-ps", K::Helius), ("nozomi", K::Nozomi), ("landx-fra3", K::Landx),
        ("astralane-ps", K::Iris), ("speedlanding-ps", K::SpeedLanding), ("flashblock-ps", K::FlashBlock), ("0slot-ps", K::ZeroSlot), ("0slot", K::ZeroSlot), ("soyas", K::Soyas),
        ("solami", K::Solami), ("falcon-udp", K::FalconUdp), ("falcon", K::Falcon), ("glaive", K::Glaive)];
    let lanes: Vec<LaneInfo> = ams.iter().map(|(n, k)| LaneInfo::of_kind(n, true, k.min_tip(), &super::sendctl::kind_name(*k))).collect();
    let merged = include_str!("../../../ops/strategies/lr1probe/send_profiles_r129_plus_recipes.json");
    let f = arbx::sendprof::parse(merged.as_bytes(), &lanes).unwrap_or_else(|e| panic!("{e}"));
    let all = ["carpet36", "lean12", "mc1cheap", "pf1_base", "pf1e20", "pf1e40", "ra", "rs", "rq", "rsol", "rn", "ras", "rqs"];
    for n in all { assert!(f.get(n).is_some(), "{n}"); }
    // the owner's lane rules on every profile of the merged file
    for n in all {
        let p = f.get(n).unwrap();
        assert!(p.lanes.iter().all(|l| l.lane != "bolt" && l.lane != "bolt-ps"), "{n} names bolt");
        if p.lanes.iter().any(|l| l.lane == "solami") { assert!(p.use_ == arbx::sendprof::Use::Reactive && p.probe_only, "{n} names solami without probe_only"); }
    }
    let rec = include_str!("../../../ops/strategies/lr1probe/send_profiles_recipes.json");
    let r = arbx::sendprof::parse(rec.as_bytes(), &lanes).unwrap_or_else(|e| panic!("{e}"));
    let lanes_of = |n: &str| r.get(n).unwrap().lanes.iter().map(|l| (l.lane.clone(), l.tip)).collect::<Vec<_>>();
    // owner 9 Dec ~9:35 PM PKT ("go cheaper"): only ra (and the optional ras) pays the rivals' fee; the lane tests are at base's CU price
    // (the run's --cu-price-micro 5,000,000); CU limit 70,000 for every recipe
    for (n, price) in [("ra", 10_000_000), ("rs", 5_000_000), ("rq", 5_000_000), ("rsol", 5_000_000), ("rn", 5_000_000), ("ras", 10_000_000), ("rqs", 5_000_000)] {
        let p = r.get(n).unwrap();
        assert_eq!((p.use_, p.cu_limit, p.copy_price(0, 0), p.copies), (arbx::sendprof::Use::Reactive, 70_000, price, 1), "{n}");
        assert_eq!(p.probe_only, n == "rsol" || n == "rqs", "{n}");
    }
    let s = |x: &str| x.to_string();
    assert_eq!(lanes_of("ra"), vec![(s("speedlanding-ps"), Some(1_000_000)), (s("astralane-ps"), Some(1_000_000))]);
    assert_eq!(lanes_of("rs"), vec![(s("staked-rpc"), None), (s("helius-swqos"), None), (s("tpu-direct"), None)]);
    assert_eq!(lanes_of("rq"), vec![(s("tpu-direct"), None), (s("soyas"), Some(1_000_000)), (s("falcon-udp"), Some(1_000_000))]);
    assert_eq!(lanes_of("rsol"), vec![(s("solami"), Some(100_000)), (s("tpu-direct"), None)]);
    assert_eq!(lanes_of("rn"), vec![(s("nozomi"), Some(1_000_000)), (s("landx-fra3"), Some(1_000_000)), (s("staked-rpc"), None)]);
    assert_eq!(lanes_of("rqs"), vec![(s("tpu-direct"), None), (s("soyas"), Some(1_000_000)), (s("falcon-udp"), Some(1_000_000)), (s("solami"), Some(100_000))]);
    assert!(r.get("ra").unwrap().ps_lanes && !r.get("rs").unwrap().ps_lanes);
    // without the dip72 opt-in the rival recipe is refused (pre-send lanes)
    let no = rec.replace("\"ps_lanes\": true", "\"ps_lanes\": false");
    assert!(arbx::sendprof::parse(no.as_bytes(), &lanes).unwrap_err().contains("is a pre-send lane"));
    // a lane the run did not build refuses the whole file (the load line names it): tpu-direct; solami without --profile-lanes solami
    for gone in ["tpu-direct", "solami"] {
        let few: Vec<LaneInfo> = lanes.iter().filter(|l| l.name != gone).cloned().collect();
        assert!(arbx::sendprof::parse(rec.as_bytes(), &few).unwrap_err().contains(gone), "{gone}");
    }
    // probe_only on a pre-send profile is refused; a pre-send profile can never name solami (not a "-ps" lane)
    let e = arbx::sendprof::parse(br#"{"send_profiles": 1, "profiles": {"p": {"cu_limit": 90000, "cu_price": {"fixed": 1}, "intents": 1, "copies": 1, "probe_only": true,
        "lanes": [{"lane": "speedlanding-ps"}], "deadline_slots": 1, "max_per_sec": 5}}}"#, &lanes).unwrap_err();
    assert!(e.contains("is for a reactive profile"), "{e}");
    let e = arbx::sendprof::parse(br#"{"send_profiles": 1, "profiles": {"p": {"cu_limit": 90000, "cu_price": {"fixed": 1}, "intents": 1, "copies": 1,
        "lanes": [{"lane": "solami"}], "deadline_slots": 1, "max_per_sec": 5}}}"#, &lanes).unwrap_err();
    assert!(e.contains("is a reactive lane"), "{e}");
}

/// a "probe_only" profile (solami's) serves LR1 PROBES only: a live LR1 / regular buy resolved to it goes on base (its name for the record)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip72_probe_only_profile_never_live() {
    use super::sendctl as sct;
    use arbx::sendprof::LaneInfo;
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![toml_of("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\n"),
        toml_of("name = \"nozomi\"\nkind = \"nozomi\"\nurl = \"http://127.0.0.1:1/?c=t72\"\ntip_lamports = 1000000\n")];
    let paths = arbx::send::Paths::new(&pcs, arbx::send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap().0;
    let lanes: Vec<LaneInfo> = paths.list.iter().map(|p| LaneInfo::of_kind(&p.name, true, p.kind.min_tip(), &sct::kind_name(p.kind))).collect();
    let f = arbx::sendprof::parse(br#"{"send_profiles": 1, "profiles": {
        "po": {"use": "reactive", "probe_only": true, "cu_limit": 100000, "cu_price": {"fixed": 10000000}, "intents": 1, "copies": 1, "lanes": [{"lane": "staked-rpc"}], "deadline_slots": 1, "max_per_sec": 5},
        "pl": {"use": "reactive", "cu_limit": 100000, "cu_price": {"fixed": 10000000}, "intents": 1, "copies": 1, "lanes": [{"lane": "nozomi"}], "deadline_slots": 1, "max_per_sec": 5}}}"#, &lanes).unwrap();
    assert_eq!(f.get("po").unwrap().json()["probe_only"], true);
    assert!(f.get("pl").unwrap().json().get("probe_only").is_none(), "only when set");
    let mut s = sct::SendState::base();
    s.file = Arc::new(f);
    s.assign[sct::ArmK::Lr1 as usize] = sct::Assign::One("po".into());
    s.assign[sct::ArmK::Regular as usize] = sct::Assign::One("po".into());
    let m = [0x51u8; 32];
    // an LR1 probe uses it
    let (x, d) = sct::probe_only_gate(sct::reactive_in(&s, sct::ArmK::Lr1, &m, &paths.list), true);
    assert!(x.is_some_and(|x| x.prof.is_some_and(|p| p.name == "po")) && d.is_none());
    // a live LR1 buy / a regular buy: base (None), the dropped name returned
    let (x, d) = sct::probe_only_gate(sct::reactive_in(&s, sct::ArmK::Lr1, &m, &paths.list), false);
    assert!(x.is_none() && d.as_deref() == Some("po"));
    let (x, d) = sct::probe_only_gate(sct::reactive_in(&s, sct::ArmK::Regular, &m, &paths.list), false);
    assert!(x.is_none() && d.as_deref() == Some("po"));
    // a normal profile is untouched for live buys; base stays base
    s.assign[sct::ArmK::Regular as usize] = sct::Assign::One("pl".into());
    let (x, d) = sct::probe_only_gate(sct::reactive_in(&s, sct::ArmK::Regular, &m, &paths.list), false);
    assert!(x.is_some_and(|x| x.prof.is_some_and(|p| p.name == "pl")) && d.is_none());
    assert_eq!(sct::probe_only_gate(None, false).1, None);
}

/// the hand-off's wallet table through the engine's own parser (ignored by default; run with DIP72_TABLE=<path> -- --ignored)
#[test]
#[ignore]
fn dip72_handoff_table_parses() {
    let p = std::env::var("DIP72_TABLE").unwrap_or_else(|_| "/home/it/sniper-handoff/dip72/lr1_mid_wallets.json".into());
    let w = lr1::MidWallets::from_bytes(&std::fs::read(&p).unwrap()).unwrap_or_else(|e| panic!("{p}: {e}"));
    let n_hi = w.map.values().filter(|s| **s >= 0.0125).count();
    eprintln!("DIP72 TABLE {p}: {} wallets, {} with score >= 0.0125, id {}, meta {}", w.len(), n_hi, w.id, w.meta["meta"]);
    assert!(w.len() > 1000 && n_hi > 1000);
}
