// ===================================================================================================================
// dip73 SELL PROFILE tests (ps73_sell.rs + the "use": "sell" profiles of src/sendprof.rs). THE RULE: with no dip73 key the exit,
// its record, the sell command (sx73 None) and the status / run_end are dip72's; a control file without a dip73 key writes nothing.
//  * the keys (parse, refusals), the HOLD at the first read, "off", the modes (log records only; ab on bit 3 of the position id; on), the
//    leader clients, the cap
//  * the profile file: a sell profile parses (lanes, tips, clients, CU price), never names bolt / bolt-ps / solami, refuses the buy keys;
//    an arm's send_<arm> key never takes a sell profile; the hand-off profile parses on the AMS lane list
// ===================================================================================================================
use super::*;
use super::ps73_sell::*;
use super::ps55_mh1::Kv;

fn pk32(s: &str) -> Pk { bs58::decode(s).into_vec().unwrap().try_into().unwrap() }
fn sig64(s: &str) -> [u8; 64] { bs58::decode(s).into_vec().unwrap().try_into().unwrap() }

/// dip19's w51 accounts (FRA run 22), as dip43_b_tests
const MINT: &str = "6ESztPpqDyndKTfWZyhnuVEC2tC4QtVgVSAgXy6Bpump";
const WHALE: &str = "DxvwmNvYTUAPUQBtioT1SS3iL2Jj22b8qyPBk4WnE34B";
const SIG_TRIG: &str = "35eE9ByHoRVudQyJmnFymVx66ZTwBwHRgiHtqSV7cfdurGxwNxxwenSdhrnzSRdvF55irV8cRWdNtJi1Jarb2JTQ";
const SIG_A: &str = "4WT6Vdm5VpnGbzuqvdmxAt2xvHQN9UiP8ErwFvCtWMagb7CeQwoPx6EaHDTow5Nox4eDXGzQjY94GeLFxsoxJqVL";
const SIG_B: &str = "465WMBNiK2gSrkxzJbJc9SZBjKwNoP4BMrZojthKTzUR99KXQd1FDsH6YHstm9P5BScsDDYtkYkGSG3G1oba7Sfd";
const N: u64 = 461_415_576;
const USER: Pk = [0x5Au8; 32];
const TA: u64 = 9_803_077_983_112;

fn args(extra: &[&str]) -> Vec<String> {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    a
}
fn cfg(extra: &[&str]) -> Result<Option<Cfg>> { Cfg::from_argv(&args(extra), &arbx::presend::Params::default(), true, 1_000_000_000) }
fn arr(slot: u64, sig: [u8; 64], payer: Pk, ok: bool, exec: Option<arbx::feeds::ExecInfo>, t_rx: u64) -> arbx::feeds::Arrival {
    let tx = arbx::tx::Tx { sig, keys: vec![payer], ..Default::default() };
    arbx::feeds::Arrival { feed: 0, slot, t_rx, t_decoded: t_rx, executed: Some(ok), tx, poh: None, raw: arbx::feeds::RawTx::None, exec: exec.map(Arc::new) }
}
fn outs(orx: &crossbeam_channel::Receiver<Out>) -> (Vec<serde_json::Value>, Vec<String>) {
    let (mut r, mut l) = (Vec::new(), Vec::new());
    for o in orx.try_iter() { match o { Out::Rec(v) => r.push(v), Out::Line(x) => l.push(x) } }
    (r, l)
}
#[allow(clippy::too_many_arguments)]
fn trade(p: &mut PsLive, slot: u64, idx: u64, sig: [u8; 64], user: Pk, buy: bool, sol: u64, tok: u64, vsol: u64, vtok: u64, launch: &Launch) {
    let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades: vec![arbx::dip::TradeEvent { mint: launch.mint, sol, tok, buy, user, vsol, vtok, fbps: 95, cbps: 30 }],
        creates: Vec::new(), mayhem: false };
    let a = arr(slot, sig, user, true, Some(x.clone()), slot * 1_000_000 + idx);
    let l = launch.clone();
    p.on_arrival(&a, slot);
    p.on_exec(&a, &x, slot, move |m: &Pk| (*m == l.mint).then(|| l.clone()), &|_| false, None);
}
fn att(w: u64, n: u32, mint: Pk, sig: [u8; 64], slot: u64) -> Att {
    Att { sp: None, w, n, mint, sig, tag: pl::PS_TAG | (0xD73 << 8) | n as u64, path: "helius-ps".into(), client: "AgaveBam".into(), slot, deadline: slot + 1, lim: 0.000041, min_out: 9_524_401_719_354,
        p_sign: 0.0000466, sign_pos: (slot, 34, 0), t_send: slot * 1_000_000, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) }, tip: 200_000, wst: "written", ob6: 0.0,
        grd: Grd::default(), fa: None, bd: None, x46: Default::default(), rf: None, rg: None, rv7: None }
}
/// the probe, w51's window armed and fill A (slot N): the position open (pid 1)
fn open(extra: &[&str]) -> (PsLive, crossbeam_channel::Sender<Att>, crossbeam_channel::Receiver<Out>, Pk) {
    arbx::feeds::own_fail_watch(USER);
    let c = cfg(extra).unwrap().unwrap();
    let (mut p, atx, orx) = PsLive::for_test(c, USER);
    let mint = pk32(MINT);
    let launch = snipe_build::launch_from_target(mint, [0xC1u8; 32]);
    let creator = [0xC1u8; 32];
    let x = arbx::feeds::ExecInfo { index: 7, fee: 5_000, ok: true, trades: Vec::new(), mayhem: false,
        creates: vec![arbx::dip::CreateEvent { mint, bonding_curve: launch.bonding_curve, user: creator, creator }] };
    let a = arr(N - 2, [0xC7u8; 64], creator, true, Some(x.clone()), (N - 2) * 1_000_000);
    let l = launch.clone();
    p.on_exec(&a, &x, N - 2, move |m: &Pk| (*m == l.mint).then(|| l.clone()), &|_| false, None);
    trade(&mut p, N - 1, 34, sig64(SIG_TRIG), pk32(WHALE), true, 2_666_666_666, 61_580_021_739_287, 38_692_888_509, 831_935_821_811_615, &launch);
    assert_eq!(p.armed.get(&mint), Some(&1), "armed: {:?}", p.st.skips);
    atx.send(att(1, 1, mint, sig64(SIG_A), N - 1)).unwrap();
    atx.send(att(1, 2, mint, sig64(SIG_B), N)).unwrap();
    p.drain_atts();
    trade(&mut p, N, 192, sig64(SIG_A), USER, true, 395_061_727, TA, 36_215_421_019, 888_847_874_680_162, &launch);
    assert!(p.pos.contains_key(&mint));
    let _ = p.take_cmds();
    (p, atx, orx, mint)
}
fn sx_of(c: &[Cmd]) -> Vec<Option<Arc<Sell73>>> { c.iter().filter_map(|c| match c { Cmd::Sell { sx73, .. } => Some(sx73.clone()), _ => None }).collect() }
fn exits(r: &[serde_json::Value]) -> Vec<serde_json::Value> { r.iter().filter(|x| x["ev"] == "presend_live_exit").cloned().collect() }
fn key(p: &mut PsLive, j: &str) { p.ps73_apply(ctl_parse(j.as_bytes()), "ctl.json"); }

const FILE: &str = r#"{"send_profiles": 1, "profiles": {
  "fdps": {"use": "sell", "lanes": [{"lane": "flashblock-ps"}, {"lane": "speedlanding-ps", "tip": 1000000}], "clients": ["Firedancer"], "note": "t73"},
  "allps": {"use": "sell", "lanes": [{"lane": "flashblock-ps"}], "cu_price": {"fixed": 5000000}},
  "react1": {"use": "reactive", "cu_limit": 70000, "cu_price": {"fixed": 5000000}, "intents": 1, "copies": 1, "lanes": [{"lane": "staked-rpc"}], "deadline_slots": 1, "max_per_sec": 5}}}"#;

async fn test_paths() -> Arc<send::Paths> {
    std::env::set_var("ARB_TEST_DIP73_KEY", "t73-not-a-key");
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![
        toml_of("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\n"),
        toml_of("name = \"flashblock-ps\"\nkind = \"flash-block\"\nurl = \"https://127.0.0.1:1/\"\ntoken_env = \"ARB_TEST_DIP73_KEY\"\ntip_lamports = 100000\n"),
        toml_of("name = \"speedlanding-ps\"\nkind = \"speed-landing\"\nurl = \"http://127.0.0.1:1/sendTx?apikey=t73\"\ntip_lamports = 1000000\n"),
    ];
    send::Paths::new(&pcs, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap().0
}
fn lanes_of(paths: &send::Paths) -> Vec<arbx::sendprof::LaneInfo> {
    paths.list.iter().map(|p| arbx::sendprof::LaneInfo::of_kind(&p.name, true, p.kind.min_tip(), &super::super::sendctl::kind_name(p.kind))).collect()
}
/// the probe with the test profile file, lanes and leader clients (c0, c1) in place of the snapshot / ALL_PATHS / the leader book
fn with_profiles(p: &mut PsLive, paths: &send::Paths, c0: &str, c1: &str) {
    p.ps73.test_file = Some(Arc::new(arbx::sendprof::parse(FILE.as_bytes(), &lanes_of(paths)).unwrap()));
    p.ps73.test_paths = Some(paths.list.clone());
    p.ps73.test_clients = Some((c0.into(), c1.into()));
}

#[test]
fn dip73_keys_parse() {
    let c = ctl_parse(b"{}").unwrap();
    assert_eq!((c.name.clone(), c.mode, c.cap, c.any), (Kv::Absent, Kv::Absent, Kv::Absent, false));
    let c = ctl_parse(br#"{"lr1": "log", "sell_profile": null}"#).unwrap();
    assert!(!c.any && c.errs.is_empty(), "other keys / a null are not dip73's");
    let c = ctl_parse(br#"{"sell_profile": "fdps", "sell_profile_mode": "ab", "sell_profile_cap_sol": 0.02}"#).unwrap();
    assert_eq!((c.name, c.mode, c.cap, c.any), (Kv::Val(Some("fdps".into())), Kv::Val(Mode::Ab), Kv::Val(20_000_000), true));
    assert_eq!((ctl_parse(br#"{"sell_profile_mode": "log"}"#).unwrap().mode, ctl_parse(br#"{"sell_profile_mode": "on"}"#).unwrap().mode), (Kv::Val(Mode::Log), Kv::Val(Mode::On)));
    assert_eq!(ctl_parse(br#"{"sell_profile": "off"}"#).unwrap().name, Kv::Val(None));
    for (j, k) in [(r#"{"sell_profile": "base"}"#, K_NAME), (r#"{"sell_profile": "Fd-PS"}"#, K_NAME), (r#"{"sell_profile": 3}"#, K_NAME), (r#"{"sell_profile_mode": "live"}"#, K_MODE), (r#"{"sell_profile_mode": true}"#, K_MODE),
                   (r#"{"sell_profile_cap_sol": 5}"#, K_CAP), (r#"{"sell_profile_cap_sol": 0.0001}"#, K_CAP)] {
        let c = ctl_parse(j.as_bytes()).unwrap();
        assert!(c.errs.iter().any(|e| e.0 == k), "{j}: {:?}", c.errs);
    }
    assert!(ctl_parse(b"[1]").is_err());
    // the arms: log = none (recorded only), on = every position, ab = bit 3 of the position id
    assert_eq!((arm73(Mode::Log, 8), arm73(Mode::On, 1), arm73(Mode::On, 8)), (None, Some(true), Some(true)));
    let ab = |p: u64| arm73(Mode::Ab, p) == Some(true);
    assert!(!ab(1) && !ab(7) && ab(8) && ab(15) && !ab(16) && ab(24));
    assert_eq!((0..64u64).filter(|p| ab(*p)).count(), 32, "half of the positions");
    // independent of the other sell A/Bs' bits (0, 1, 2): every combination of them sees both arms
    for b in 0..8u64 { assert!(ab(b | 8) && !ab(b)); }
}

/// THE RULE: no dip73 key = dip72's exit, record, sell command, status and run_end; a control file without a dip73 key writes nothing
#[test]
fn dip73_absent_is_dip72() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, _atx, orx, _mint) = open(&[]);
    assert!(p.ps73.ctl.is_none() && !p.ps73.used);
    let _ = outs(&orx);
    key(&mut p, r#"{"lr1": "log", "leadcopy": "off"}"#);
    let (r, l) = outs(&orx);
    assert!(r.is_empty() && l.is_empty(), "no dip73 key: nothing written: {r:?} {l:?}");
    p.tick(N + 2, None);
    let c = p.take_cmds();
    assert_eq!(sx_of(&c).len(), 1);
    assert!(sx_of(&c).iter().all(|x| x.is_none()), "dip72's sell");
    let (r, _) = outs(&orx);
    let e = exits(&r);
    assert_eq!(e.len(), 1);
    assert!(e[0].get("sell73").is_none(), "the exit record is dip72's: {}", e[0]);
    assert_eq!(p.ps73_status(), "");
    assert!(p.ps73_finish().is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip73_hold_apply_clients_ab_cap() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let paths = test_paths().await;
    // 1. a name at the FIRST read is HELD: the exit sells as dip72 and says so
    let (mut p, _atx, orx, _m) = open(&[]);
    with_profiles(&mut p, &paths, "AgaveBam", "Firedancer");
    key(&mut p, r#"{"sell_profile": "fdps"}"#);
    let (r, l) = outs(&orx);
    assert!(l.iter().any(|x| x.contains("\"sell_profile\" is HELD")), "{l:?}");
    assert!(r.iter().any(|x| x["ev"] == "presend_live_ledger_mode" && x["err"] == "held"));
    assert_eq!(p.ps73.active(), None);
    p.tick(N + 2, None);
    assert!(sx_of(&p.take_cmds()).iter().all(|x| x.is_none()));
    let (r, _) = outs(&orx);
    assert_eq!(exits(&r)[0]["sell73"], serde_json::json!({"profile": null, "state": "held"}));
    // 2. "off" then the name: in force; Firedancer leads the next slot -> the profile's lanes and tips on the sell command
    let (mut p, _atx, orx, _m) = open(&[]);
    with_profiles(&mut p, &paths, "AgaveBam", "Firedancer");
    key(&mut p, r#"{"sell_profile": "off"}"#);
    key(&mut p, r#"{"sell_profile": "fdps", "sell_profile_mode": "on"}"#);
    let (r, l) = outs(&orx);
    assert!(l.iter().any(|x| x.contains("SELL PROFILE fdps ON every position")), "{l:?}");
    assert!(r.iter().any(|x| x["ev"] == "presend_live_ledger_mode" && x["ok"] == true && x["dip73"]["sell_profile"] == "fdps"));
    p.tick(N + 2, None);
    let sx = sx_of(&p.take_cmds());
    let s = sx[0].as_ref().expect("the profile");
    assert_eq!(s.lanes.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), vec!["flashblock-ps", "speedlanding-ps"]);
    assert_eq!((s.tips.clone(), s.cu_price, s.name.as_str()), (vec![("speedlanding-ps".to_string(), 1_000_000)], None, "fdps"));
    let (r, _) = outs(&orx);
    let x = &exits(&r)[0]["sell73"];
    assert_eq!((x["arm"].as_str(), x["applies"].as_bool(), x["c0"].as_str(), x["c1"].as_str(), x["tip_planned"].as_u64()), (Some("profile"), Some(true), Some("AgaveBam"), Some("Firedancer"), Some(1_100_000)));
    assert!(p.ps73_status().contains("applied 1"), "{}", p.ps73_status());
    assert_eq!(p.ps73_finish().unwrap()["applied"], 1);
    // 3. neither slot led by a listed client: the profile does not apply (dip72's sell), said in the record
    let (mut p, _atx, orx, _m) = open(&[]);
    with_profiles(&mut p, &paths, "AgaveBam", "JitoLabs");
    key(&mut p, r#"{}"#);
    key(&mut p, r#"{"sell_profile": "fdps", "sell_profile_mode": "on"}"#);
    p.tick(N + 2, None);
    assert!(sx_of(&p.take_cmds())[0].is_none());
    let (r, _) = outs(&orx);
    assert_eq!(exits(&r)[0]["sell73"]["applies"], false);
    // 4. the A/B: pid 1 (bit 3 clear) = base arm; pid 8 = the profile (a no-clients profile with its own CU price)
    let (mut p, _atx, orx, _m) = open(&[]);
    with_profiles(&mut p, &paths, "AgaveBam", "JitoLabs");
    key(&mut p, r#"{}"#);
    key(&mut p, r#"{"sell_profile": "allps", "sell_profile_mode": "ab"}"#);
    p.tick(N + 2, None);
    assert!(sx_of(&p.take_cmds())[0].is_none(), "the base arm: dip72's sell");
    let (r, _) = outs(&orx);
    assert_eq!(exits(&r)[0]["sell73"], serde_json::json!({"profile": "allps", "arm": "base", "mode": "ab"}));
    let (mut p, _atx, _orx, m) = open(&[]);
    with_profiles(&mut p, &paths, "AgaveBam", "JitoLabs");
    key(&mut p, r#"{}"#);
    key(&mut p, r#"{"sell_profile": "allps", "sell_profile_mode": "ab"}"#);
    p.pos.get_mut(&m).unwrap().pid = 8;
    p.tick(N + 2, None);
    let sx = sx_of(&p.take_cmds());
    assert_eq!(sx[0].as_ref().map(|s| (s.lanes.len(), s.cu_price)), Some((1, Some(5_000_000))));
    // 5. the cap: 0.001 SOL < one sell's planned 1.1 mSOL: this sell carries it, then the profile stops (said); "off" clears it
    let (mut p, _atx, orx, _m) = open(&[]);
    with_profiles(&mut p, &paths, "Firedancer", "Firedancer");
    key(&mut p, r#"{}"#);
    key(&mut p, r#"{"sell_profile": "fdps", "sell_profile_mode": "on", "sell_profile_cap_sol": 0.001}"#);
    p.tick(N + 2, None);
    assert!(sx_of(&p.take_cmds())[0].is_some());
    let (r, l) = outs(&orx);
    assert!(l.iter().any(|x| x.contains("SELL PROFILE fdps STOPPED")), "{l:?}");
    assert_eq!(exits(&r)[0]["sell73"]["capped_now"], true);
    assert!(p.ps73.capped && p.ps73.active().is_none() && p.ps73_status().contains("CAPPED"));
    key(&mut p, r#"{"sell_profile": "off"}"#);
    assert!(!p.ps73.capped && p.ps73.n.planned == 0);
    // 6. a name that is not a sell profile of the file: dip72's sell, said once
    let (mut p, _atx, orx, _m) = open(&[]);
    with_profiles(&mut p, &paths, "Firedancer", "Firedancer");
    key(&mut p, r#"{}"#);
    key(&mut p, r#"{"sell_profile": "react1", "sell_profile_mode": "on"}"#);
    p.tick(N + 2, None);
    assert!(sx_of(&p.take_cmds())[0].is_none());
    let (r, l) = outs(&orx);
    assert!(exits(&r)[0]["sell73"]["err"].as_str().unwrap().contains("not a sell profile"));
    assert_eq!(l.iter().filter(|x| x.contains("SELL PROFILE \"react1\"")).count(), 1);
}

/// LOG (the default mode): every exit records what the profile would do; every sell stays dip72's; nothing counts against the cap
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip73_log_mode_records_only() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let paths = test_paths().await;
    let (mut p, _atx, orx, _m) = open(&[]);
    with_profiles(&mut p, &paths, "Firedancer", "AgaveBam");
    key(&mut p, r#"{}"#);
    key(&mut p, r#"{"sell_profile": "fdps"}"#);
    let (_, l) = outs(&orx);
    assert!(l.iter().any(|x| x.contains("SELL PROFILE fdps LOG")), "{l:?}");
    p.tick(N + 2, None);
    assert!(sx_of(&p.take_cmds()).iter().all(|x| x.is_none()), "log: dip72's sell");
    let (r, _) = outs(&orx);
    let x = &exits(&r)[0]["sell73"];
    assert_eq!((x["arm"].as_str(), x["mode"].as_str(), x["applies"].as_bool(), x["tip_planned"].as_u64()), (Some("log"), Some("log"), Some(true), Some(1_100_000)));
    assert_eq!((p.ps73.n.log_would, p.ps73.n.applied, p.ps73.n.planned, p.ps73.capped), (1, 0, 0, false));
}

/// the profile file: a sell profile parses (lanes in order, tips, clients, CU price) and prints its own keys; refusals; the other profiles
/// of a file are dip72's; a send_<arm> key never takes a sell profile
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip73_sell_profile_file() {
    use arbx::sendprof::{parse, LaneInfo, Use};
    let paths = test_paths().await;
    let mut lanes = lanes_of(&paths);
    lanes.push(LaneInfo::of_kind("bolt-ps", true, 1_000_000, "bolt"));
    lanes.push(LaneInfo::of_kind("solami", true, 100_000, "solami"));
    lanes.push(LaneInfo::of_kind("jito-bundle", true, 1_000, "jito-bundle"));
    let f = parse(FILE.as_bytes(), &lanes).unwrap();
    let p = f.get("fdps").unwrap();
    assert_eq!(p.use_, Use::Sell);
    assert_eq!(p.sell.as_ref().unwrap().clients, vec!["Firedancer".to_string()]);
    assert!(p.sell.as_ref().unwrap().applies("AgaveBam", "Firedancer") && p.sell.as_ref().unwrap().applies("Firedancer", "") && !p.sell.as_ref().unwrap().applies("AgaveBam", "JitoLabs"));
    assert!(f.get("allps").unwrap().sell.as_ref().unwrap().applies("x", "y"), "no clients: every sell");
    assert_eq!(p.json(), serde_json::json!({"use": "sell", "lanes": [{"lane": "flashblock-ps", "tip": null}, {"lane": "speedlanding-ps", "tip": 1_000_000}], "clients": ["Firedancer"], "cu_price": null}));
    assert!(f.get("react1").unwrap().sell.is_none() && f.get("react1").unwrap().json().get("clients").is_none(), "a buy profile is dip72's");
    let bad = |prof: &str, want: &str| {
        let s = format!(r#"{{"send_profiles": 1, "profiles": {{"x": {prof}}}}}"#);
        match parse(s.as_bytes(), &lanes) { Ok(_) => panic!("accepted: {prof}"), Err(e) => assert!(e.contains(want), "{e} (wanted {want})") }
    };
    bad(r#"{"use": "sell", "lanes": [{"lane": "bolt-ps"}]}"#, "never goes on bolt");
    bad(r#"{"use": "sell", "lanes": [{"lane": "solami"}]}"#, "never goes on bolt");
    bad(r#"{"use": "sell", "lanes": [{"lane": "jito-bundle"}]}"#, "bundle lane");
    bad(r#"{"use": "sell", "lanes": [{"lane": "nosuch"}]}"#, "is not a [[send]] lane");
    bad(r#"{"use": "sell", "lanes": []}"#, "entries");
    bad(r#"{"use": "sell", "lanes": [{"lane": "flashblock-ps", "tip": 5}]}"#, "\"tip\"");
    bad(r#"{"use": "sell", "lanes": [{"lane": "flashblock-ps", "w": 2}]}"#, "unknown key \"w\"");
    bad(r#"{"use": "sell", "lanes": [{"lane": "flashblock-ps"}, {"lane": "flashblock-ps"}]}"#, "twice");
    bad(r#"{"use": "sell", "lanes": [{"lane": "flashblock-ps"}], "intents": 1}"#, "unknown key \"intents\"");
    bad(r#"{"use": "sell", "lanes": [{"lane": "flashblock-ps"}], "clients": []}"#, "\"clients\"");
    bad(r#"{"use": "sell", "lanes": [{"lane": "flashblock-ps"}], "clients": ["Fire dancer"]}"#, "\"clients\"");
    bad(r#"{"use": "sell", "lanes": [{"lane": "flashblock-ps"}], "cu_price": {"ladder": {}}}"#, "\"cu_price\"");
    bad(r#"{"use": "sell", "lanes": [{"lane": "flashblock-ps"}], "cu_price": {"fixed": 60000000}}"#, "\"cu_price\"");
    // a send_<arm> key never takes a sell profile (sendctl's use check)
    let mut s = super::super::sendctl::SendCtl::new(Some("ctl.json".into()), lanes.clone(), false);
    let mut stat = |_p: &str| (Some(std::time::UNIX_EPOCH + Duration::from_secs(1)), |_p: &str| super::super::sendctl::FileRead::Bytes(FILE.as_bytes().to_vec()));
    let _ = s.tick(Some(super::super::sendctl::ctl_parse(b"{}")), "ctl.json", &mut stat);
    let o = s.tick(Some(super::super::sendctl::ctl_parse(br#"{"send_t2": "fdps", "send_regular": "allps"}"#)), "ctl.json", &mut stat);
    let l: Vec<String> = o.iter().map(|x| x.line.clone()).collect();
    assert!(l.iter().any(|x| x.contains("\"send_t2\" REFUSED (profile \"fdps\" is a sell profile")), "{l:?}");
    assert!(l.iter().any(|x| x.contains("\"send_regular\" REFUSED (profile \"allps\" is a sell profile")), "{l:?}");
    assert!(s.snap.all_base());
}

/// the hand-off's sell profiles (ops/strategies/selltiming/sell_profiles_dip73.json) merged into r129's profile file parse on the AMS lane
/// list; they name only flashblock-ps / speedlanding-ps (never bolt / bolt-ps / solami) and every one is a sell profile
#[test]
fn dip73_handoff_profiles_parse_on_ams_lanes() {
    use arbx::config::SendKind as K;
    use arbx::sendprof::{LaneInfo, Use};
    let ams = [("staked-rpc", K::Rpc), ("tpu-direct", K::Tpu), ("helius-swqos", K::Helius), ("helius-ps", K::Helius), ("nozomi", K::Nozomi), ("landx-fra3", K::Landx),
        ("astralane-ps", K::Iris), ("speedlanding-ps", K::SpeedLanding), ("flashblock-ps", K::FlashBlock), ("0slot-ps", K::ZeroSlot), ("0slot", K::ZeroSlot), ("soyas", K::Soyas),
        ("solami", K::Solami), ("falcon-udp", K::FalconUdp), ("falcon", K::Falcon), ("glaive", K::Glaive)];
    let lanes: Vec<LaneInfo> = ams.iter().map(|(n, k)| LaneInfo::of_kind(n, true, k.min_tip(), &super::super::sendctl::kind_name(*k))).collect();
    let sells = include_str!("../../../ops/strategies/selltiming/sell_profiles_dip73.json");
    let f = arbx::sendprof::parse(sells.as_bytes(), &lanes).unwrap_or_else(|e| panic!("{e}"));
    let merged = include_str!("../../../ops/strategies/selltiming/send_profiles_r129_plus_sell.json");
    let m = arbx::sendprof::parse(merged.as_bytes(), &lanes).unwrap_or_else(|e| panic!("{e}"));
    for n in f.names() {
        let p = f.get(&n).unwrap();
        assert_eq!(p.use_, Use::Sell, "{n}");
        assert!(p.lanes.iter().all(|l| l.lane == "flashblock-ps" || l.lane == "speedlanding-ps"), "{n}");
        assert_eq!(m.get(&n).map(|x| x.json()), Some(p.json()), "{n} in the merged file");
    }
    for n in m.names() { assert!(m.get(&n).unwrap().lanes.iter().all(|l| !["bolt", "bolt-ps"].contains(&l.lane.as_str())), "{n}"); }
    assert_eq!(f.get("fdps").unwrap().sell.as_ref().unwrap().clients, vec!["Firedancer".to_string()]);
}
