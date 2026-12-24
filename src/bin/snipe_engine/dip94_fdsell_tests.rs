// =====================================================================================================================
// dip94 "fd_sell_tip" tests (ps94_fdsell.rs + snipe_engine.rs fd94_fan / sell_presend_fan_t94). THE RULE: no key = the sell command carries
// no option (fd94 None) and the transaction is dip92's; "one" = the first send has exactly one tip transfer, "none" = none; nothing else in
// the transaction differs from dip92's but the CU limit's raise for the extra transfers.
// =====================================================================================================================
use super::*;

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
    Att { sp: None, w, n, mint, sig, tag: pl::PS_TAG | (0xD94 << 8) | n as u64, path: "helius-ps".into(), client: "AgaveBam".into(), slot, deadline: slot + 1, lim: 0.000041, min_out: 9_524_401_719_354,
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
fn fds(c: &[Cmd]) -> Vec<Option<Fd94>> { c.iter().filter_map(|c| match c { Cmd::Sell { fd94, .. } => Some(fd94.clone()), _ => None }).collect() }
fn exits(r: &[serde_json::Value]) -> Vec<serde_json::Value> { r.iter().filter(|x| x["ev"] == "presend_live_exit").cloned().collect() }
fn key(p: &mut PsLive, j: &str) { p.fd94_apply(ctl_parse(j.as_bytes()), "ctl.json"); }
fn lead(p: &mut PsLive, c0: &str, c1: &str) { p.bh90.fd94.test_clients = Some((c0.into(), c1.into())); }

async fn paths() -> Arc<send::Paths> {
    std::env::set_var("ARB_TEST_DIP94_KEY", "t94-not-a-key");
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![
        toml_of("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\n"),
        toml_of("name = \"nozomi\"\nkind = \"nozomi\"\nurl = \"http://127.0.0.1:1/?c=t94\"\ntip_lamports = 1000000\n"),
        toml_of("name = \"helius-swqos\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 200000\n"),
        toml_of("name = \"flashblock-ps\"\nkind = \"flash-block\"\nurl = \"https://127.0.0.1:1/\"\ntoken_env = \"ARB_TEST_DIP94_KEY\"\ntip_lamports = 100000\n"),
        toml_of("name = \"speedlanding-ps\"\nkind = \"speed-landing\"\nurl = \"http://127.0.0.1:1/sendTx?apikey=t94\"\ntip_lamports = 1000000\nmax_per_sec = 1\n"),
    ];
    send::Paths::new(&pcs, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap().0
}
fn names(p: &SellTx) -> Vec<String> { p.fan.iter().map(|x| x.name.clone()).collect() }
/// (program, data, account keys) of every instruction, in order
fn ixs_of(raw: &[u8]) -> Vec<(Pk, Vec<u8>, Vec<Pk>)> {
    let (t, _) = arbx::tx::parse_wire(raw).unwrap();
    t.ixs.iter().map(|ix| (t.keys[ix.program as usize], ix.data.clone(), ix.accounts.iter().map(|a| t.keys[*a as usize]).collect())).collect()
}
const SYSTEM: Pk = [0u8; 32];
fn split(raw: &[u8]) -> (Vec<(Vec<u8>, Pk)>, Vec<(Pk, Vec<u8>, Vec<Pk>)>) {
    let v = ixs_of(raw);
    let (t, r): (Vec<_>, Vec<_>) = v.into_iter().partition(|x| x.0 == SYSTEM && x.1.len() == 12 && x.1[0] == 2);
    (t.into_iter().map(|x| (x.1, x.2[1])).collect(), r)
}
fn cu_limit(r: &[(Pk, Vec<u8>, Vec<Pk>)]) -> u32 { r.iter().find(|x| x.0 == arbx::tx::COMPUTE_BUDGET && x.1[0] == 2).map(|x| u32::from_le_bytes(x.1[1..5].try_into().unwrap())).unwrap() }
fn no_limit(r: &[(Pk, Vec<u8>, Vec<Pk>)]) -> Vec<(Pk, Vec<u8>, Vec<Pk>)> { r.iter().filter(|x| !(x.0 == arbx::tx::COMPUTE_BUDGET && x.1[0] == 2)).cloned().collect() }

/// the transactions: absent = dip92's; one = one transfer; none = no transfer; the sell itself, its accounts, the CU price: the same
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip94_fdsell_exact_transactions() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let ed = SigningKey::from_bytes(&[7u8; 32]);
    let user = ed.verifying_key().to_bytes();
    let ps = paths().await;
    let (staked, noz, hel, fbps, slps) = (ps.list[0].clone(), ps.list[1].clone(), ps.list[2].clone(), ps.list[3].clone(), ps.list[4].clone());
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([3u8; 32], Instant::now(), 1_000));
    let launch = snipe_build::launch_from_target([0x5Au8; 32], [0x6Bu8; 32]);
    let ixs = sell_exact_ixs(user, &launch, 123_456, 120_000, 5_000_000, false, true);
    RPC_TRAP.store(true, Ordering::SeqCst); // nothing on this path may read the chain
    let fdps = Sell73 { name: "fdps".into(), lanes: vec![fbps.clone(), slps.clone()], tips: vec![("speedlanding-ps".into(), 1_500_000)], cu_price: None };
    let mk = |fan: &[Arc<send::Path>], s: Option<&Sell73>, low: Option<u64>, fd: Option<&Fd94>| sell_presend_fan_t94(&ed, user, &staked, fan, Some(&noz), &ixs, Duration::from_secs(20), low, s, fd).ok().unwrap();
    // 1. absent = dip92 (t73) in every shape of the fan: same lanes, tips, instructions (the tip accounts rotate per build)
    for (fan, s, low) in [(vec![], None, None), (vec![hel.clone()], None, Some(10_000u64)), (vec![hel.clone()], Some(&fdps), None)] {
        let a = sell_presend_fan_t73(&ed, user, &staked, &fan, Some(&noz), &ixs, Duration::from_secs(20), low, s).ok().unwrap();
        let b = mk(&fan, s, low, None);
        assert_eq!((names(&a), a.meta.tips, a.raw.len(), &a.x_left), (names(&b), b.meta.tips, b.raw.len(), &b.x_left));
        let (x, y) = (split(&a.raw), split(&b.raw));
        assert_eq!((x.0.iter().map(|t| t.0.clone()).collect::<Vec<_>>(), x.1), (y.0.iter().map(|t| t.0.clone()).collect::<Vec<_>>(), y.1));
        assert!(b.fd_left.is_none());
    }
    // 2. dip92's sell of our case (staked, helius, nozomi, the profile's two): four tips, CU limit + 600
    let full = mk(&[hel.clone()], Some(&fdps), None, None);
    let (ft, fr) = split(&full.raw);
    assert_eq!((names(&full), ft.len(), cu_limit(&fr)), (["staked-rpc", "helius-swqos", "nozomi", "flashblock-ps", "speedlanding-ps"].map(String::from).to_vec(), 4, 120_600));
    // 3. one: only the named lane's tip, at its own amount; the untipped sell path stays; the rest leaves
    let one = mk(&[hel.clone()], Some(&fdps), None, Some(&Fd94 { lanes: vec!["flashblock-ps".into()] }));
    let (ot, or) = split(&one.raw);
    assert_eq!((names(&one), one.meta.tips, ot.len()), (vec!["staked-rpc".to_string(), "flashblock-ps".to_string()], 100_000, 1));
    assert_eq!(ot[0].0[4..12], 100_000u64.to_le_bytes());
    assert!(fbps.tip_accounts().contains(&ot[0].1), "it pays the kept lane's own account");
    assert!(fbps.check(&one.raw).is_ok() && hel.check(&one.raw).is_err() && slps.check(&one.raw).is_err(), "the kept lane takes it, a lane left out would refuse it");
    assert_eq!((cu_limit(&or), no_limit(&or)), (120_000, no_limit(&fr)), "no CU raise; every other instruction and its accounts as dip92's");
    assert_eq!(one.fd_left, Some(vec!["helius-swqos".to_string(), "nozomi".into(), "speedlanding-ps".into()]));
    assert!(one.x_left.is_empty(), "a lane left out by this part is not called a budget / size loss: {:?}", one.x_left);
    let (tf, _) = arbx::tx::parse_wire(&full.raw).unwrap();
    let (t1, _) = arbx::tx::parse_wire(&one.raw).unwrap();
    assert_eq!((tf.keys.len() - t1.keys.len(), full.raw.len() > one.raw.len()), (3, true), "three tip accounts fewer");
    // 4. the profile's own tip for the kept lane stays the profile's
    let sl = mk(&[hel.clone()], Some(&fdps), None, Some(&Fd94 { lanes: vec!["speedlanding-ps".into(), "flashblock-ps".into()] }));
    assert_eq!((names(&sl), sl.meta.tips), (vec!["staked-rpc".to_string(), "speedlanding-ps".into()], 1_500_000));
    // 5. that lane's budget is full: the next of the list; a list of one = dip92's sell, nothing lost
    assert!(slps.fast_budget(), "take speedlanding-ps's one slot of this second");
    let nx = mk(&[hel.clone()], Some(&fdps), None, Some(&Fd94 { lanes: vec!["speedlanding-ps".into(), "flashblock-ps".into()] }));
    assert_eq!((names(&nx), nx.x_left.clone()), (vec!["staked-rpc".to_string(), "flashblock-ps".into()], vec!["speedlanding-ps".to_string()]));
    let nl = mk(&[hel.clone()], Some(&fdps), None, Some(&Fd94 { lanes: vec!["speedlanding-ps".into()] }));
    assert_eq!((names(&nl), nl.fd_left.clone()), (["staked-rpc", "helius-swqos", "nozomi", "flashblock-ps"].map(String::from).to_vec(), None), "the named lane has no room: dip92's sell");
    // 6. none: no transfer at all, only the untipped path
    let no = mk(&[hel.clone()], Some(&fdps), None, Some(&Fd94 { lanes: vec![] }));
    let (nt, nr) = split(&no.raw);
    assert_eq!((names(&no), no.meta.tips, nt.len(), cu_limit(&nr)), (vec!["staked-rpc".to_string()], 0, 0, 120_000));
    assert_eq!((no_limit(&nr), nr), (no_limit(&fr), ixs_of(&no.raw)), "the sell and nothing else");
    assert!(staked.check(&no.raw).is_ok());
    // 7. without a profile; the low tip of the sell-tip test holds for the kept lane
    let lo = mk(&[hel.clone()], None, Some(10_000), Some(&Fd94 { lanes: vec!["helius-swqos".into()] }));
    assert_eq!((names(&lo), lo.meta.tips), (vec!["staked-rpc".to_string(), "helius-swqos".into()], 10_000));
    // 8. the pure rule: no untipped lane = "none" cannot be built (dip92's sell)
    assert!(fd94_fan(&[noz.clone(), hel.clone()], &Fd94 { lanes: vec![] }).is_none());
    assert!(fd94_fan(&[staked.clone(), hel.clone()], &Fd94 { lanes: vec!["bolt".into()] }).is_none());
    RPC_TRAP.store(false, Ordering::SeqCst);
}

#[test]
fn dip94_fdsell_keys() {
    let d = ctl_parse(b"{\"mc1\": \"log\"}").unwrap();
    assert!(!d.any && d.errs.is_empty());
    for (j, bad) in [(r#"{"fd_sell_tip": "on"}"#, "fd_sell_tip"), (r#"{"fd_sell_tip_mode": "two"}"#, "fd_sell_tip_mode"), (r#"{"fd_sell_tip_lane": ""}"#, "fd_sell_tip_lane"), (r#"{"fd_sell_tip_aim": 1}"#, "fd_sell_tip_aim"),
                     (r#"{"fd_sell_tip_ab": "even"}"#, "fd_sell_tip_ab"), (r#"{"fd_sell_tip_max": 0}"#, "fd_sell_tip_max"), (r#"{"fd_sell_tips": "log"}"#, "fd_sell_tips")] {
        let c = ctl_parse(j.as_bytes()).unwrap();
        assert!(c.any && c.errs.len() == 1 && c.errs[0].0 == bad, "{j}: {:?}", c.errs);
    }
}

/// no key, or off: nothing written, dip92's command and record; the hold; log; live; the aim; the A/B; the count; only the first round
#[test]
fn dip94_fdsell_main_loop() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // absent, and "off"
    for j in [r#"{"mc1": "log"}"#, r#"{"fd_sell_tip": "off"}"#] {
        let (mut p, _atx, orx, _m) = open(&[]);
        let _ = outs(&orx);
        lead(&mut p, FD, FD);
        key(&mut p, j);
        assert_eq!(outs(&orx), (vec![], vec![]), "{j}");
        p.tick(N + 2, None);
        assert_eq!(fds(&p.take_cmds()), vec![None]);
        let (r, _) = outs(&orx);
        assert!(exits(&r)[0].get("fd_sell").is_none());
        assert_eq!((p.fd94_status(), p.fd94_fs(), p.fd94_finish()), (String::new(), None, None));
    }
    // live at the first read: held at log, recorded, not done
    let (mut p, _atx, orx, _m) = open(&[]);
    lead(&mut p, FD, FD);
    key(&mut p, r#"{"fd_sell_tip": "live", "fd_sell_tip_lane": "flashblock-ps"}"#);
    let (_, l) = outs(&orx);
    assert!(l.iter().any(|x| x.contains("HELD")), "{l:?}");
    p.tick(N + 2, None);
    assert_eq!(fds(&p.take_cmds()), vec![None]);
    let (r, _) = outs(&orx);
    assert_eq!(exits(&r)[0]["fd_sell"], serde_json::json!({"on": false, "applies": true, "mode": "log", "tips": "one", "lane": "flashblock-ps", "c0": FD, "c1": FD}));
    assert_eq!((p.bh90.fd94.n.would, p.bh90.fd94.n.on), (1, 0));
    // log, then live: the first round carries it, a later round does not
    let live = |j: &str, c0: &str, c1: &str, pid: Option<u64>| {
        let (mut p, _atx, orx, m) = open(&[]);
        lead(&mut p, c0, c1);
        key(&mut p, r#"{"fd_sell_tip": "log"}"#);
        key(&mut p, j);
        if let Some(x) = pid { p.pos.get_mut(&m).unwrap().pid = x; }
        let _ = outs(&orx);
        p.tick(N + 2, None);
        let c = fds(&p.take_cmds());
        let (r, l) = outs(&orx);
        (p, c, exits(&r)[0]["fd_sell"].clone(), l)
    };
    let one = |l: &str| Some(Fd94 { lanes: vec![l.to_string()] });
    let (p, c, r, _) = live(r#"{"fd_sell_tip": "live", "fd_sell_tip_lane": "flashblock-ps"}"#, FD, FD, None);
    assert_eq!((c, r["on"].as_bool()), (vec![one("flashblock-ps")], Some(true)));
    assert_eq!((p.bh90.fd94.sx(1, 1), p.bh90.fd94.sx(1, 2), p.bh90.fd94.sx(2, 1)), (one("flashblock-ps"), None, None), "round 1 of this position only");
    assert!(p.fd94_status().contains("sent with one tip 1"), "{}", p.fd94_status());
    assert_eq!(p.fd94_finish().unwrap()["on"], 1);
    let (_, c, r, _) = live(r#"{"fd_sell_tip": "live", "fd_sell_tip_mode": "none"}"#, FD, FD, None);
    assert_eq!((c, r["tips"].as_str(), r["lane"].is_null()), (vec![Some(Fd94 { lanes: vec![] })], Some("none"), true));
    // the aim: the measured case needs both slots; another client (Frankendancer, unknown) is never meant
    for (aim, c0, c1, want) in [("turn", "AgaveBam", FD, false), ("turn", FD, "AgaveBam", false), ("next", "AgaveBam", FD, true), ("next", FD, "", false), ("turn", "Frankendancer", "Frankendancer", false), ("turn", "", "", false)] {
        let (_, c, r, _) = live(&format!(r#"{{"fd_sell_tip": "live", "fd_sell_tip_lane": "flashblock-ps", "fd_sell_tip_aim": "{aim}"}}"#), c0, c1, None);
        assert_eq!((c[0].is_some(), r["applies"].as_bool()), (want, Some(want)), "{aim} {c0} {c1}");
    }
    // the A/B: bit 4 of the position id, independent of bits 0-3
    let ab = r#"{"fd_sell_tip": "live", "fd_sell_tip_lane": "flashblock-ps", "fd_sell_tip_ab": "odd"}"#;
    for (pid, want) in [(1u64, false), (15, false), (16, true), (31, true), (32, false), (48, true)] {
        let (_, c, r, _) = live(ab, FD, FD, Some(pid));
        assert_eq!((c[0].is_some(), r["ab"].as_str()), (want, Some(if want { "odd" } else { "even" })), "pid {pid}");
    }
    // no lane named and none known (no profile, no fallback, no fan-out in this test): dip92's sell, never an untipped one by accident
    if SELL_FALLBACK.get().is_none() && SELL_FANOUT.get().is_none() {
        let (_, c, r, _) = live(r#"{"fd_sell_tip": "live"}"#, FD, FD, None);
        assert_eq!((c, r["on"].as_bool()), (vec![None], Some(false)));
    }
    // the count: this one is sent, then back to log until the key is written anew
    let (mut p, c, _, l) = live(r#"{"fd_sell_tip": "live", "fd_sell_tip_lane": "flashblock-ps", "fd_sell_tip_max": 1}"#, FD, FD, None);
    assert!(c[0].is_some() && l.iter().any(|x| x.contains("STOPPED after 1 sells")), "{l:?}");
    assert_eq!((p.bh90.fd94.eff(), p.bh90.fd94.budget), (M3::Log, true));
    key(&mut p, r#"{"fd_sell_tip": "log"}"#);
    assert_eq!((p.bh90.fd94.budget, p.bh90.fd94.n.on), (false, 0));
    // a bad value keeps the old one and is said
    key(&mut p, r#"{"fd_sell_tip": "yes"}"#);
    assert_eq!((p.bh90.fd94.k.mode, p.bh90.fd94.ctl_errors), (M3::Log, 1));
}
