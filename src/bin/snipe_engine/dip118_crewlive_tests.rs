// =====================================================================================================================
// dip118 stage 2 tests: CREW's SENDING PART (ps126_crewlive.rs; the notes' own tests: dip118_crew_tests.rs)
//  * the keys; "live" needs the start option, its five limits, the reactive path, ready notes; a live at the first read is HELD
//  * each limit puts it back to log, held, said once
//  * the gate's order; the thread's side of a position (the quiet count, the sale asked once)
//  * a pick leaves its thread only while `want`: at the whole group (frozen) or at the first crossing ("crew_at" cross)
//  * THE BUY through the engine's own fire_exec on a durable nonce: the bytes a lane got, decoded (size, least tokens out, guard, CU limit / price); the fill, the failed try,
//    the sale through trigger_exit with every node call trapped, the result; the run's accounts (in flight, open) move as for every reactive buy
//  * ONE WAY OUT: the text of ps126_crewlive.rs
// =====================================================================================================================
use super::super::ps111_sl2::dip111_sl2_tests::{engine, recs, Files};
use super::super::ps125_crew::dip118_crew_tests::{ctx, pk, sig_of, K, TAP};
use super::super::ps125_crew::{ctl_parse2, CIn};
use super::*;

const SOL: u64 = 1_000_000_000;
const LIM: &str = r#""crew_size": 0.3, "crew_out": 0.6, "crew_fee_cap": 0.002, "crew_loss_cap": 0.5, "crew_buys_day": 3"#;
/// the start option (and the reactive path) for this test's thread, taken back at the end
struct Opened;
impl Drop for Opened { fn drop(&mut self) { TEST_OPEN.with(|t| t.set(false)); TEST_PATH.with(|t| t.set(false)); } }
fn opened_now(path: bool) -> Opened { TEST_OPEN.with(|t| t.set(true)); TEST_PATH.with(|t| t.set(path)); Opened }
fn apply(p: &mut PsLive, j: &str) { let (k, l) = (p.crew.k.clone(), p.crew.lv.k.clone()); p.crew_apply(ctl_parse2(j.as_bytes(), &k, &l), "t"); }
fn launch_of(n: u32) -> Launch { arbx::snipe_build::launch_from_target(pk(n, 1), pk(n, 7)) }
fn pos(p: &mut PsLive, n: u32, spend: u64) -> Pk { let m = pk(n, 1); p.crew.lv.pos.insert(m, PosL { id: ID_BASE + n as u64, spend, slot: 100, land: None, buy_sig: format!("sig{n}"), t_fire: arbx::feeds::clock::now_ns(), exit: None, sold: None, launch: launch_of(n) }); m }
/// log, then live with its limits, its notes ready: live
fn go_live(p: &mut PsLive, f: &Files, lim: &str) {
    p.crew.lv.caps_path = Some(f.p("x.crewcaps")); let lim = if lim.is_empty() { LIM } else { lim };
    apply(p, r#"{"crew_mode": "log"}"#); apply(p, &format!(r#"{{"crew_mode": "live", {lim}}}"#)); assert!(!p.crew.lv.on && p.crew.lv.asked, "{:?}", p.crew.lv.said);
    p.crew.sh.lv.ready_is(true); p.crew_lv_tick(); assert!(p.crew.lv.on, "{:?}", p.crew.lv.said);
}

#[test]
fn dip118_live_keys() {
    let d = LKeys::default(); assert_eq!((d.cu_limit, d.cu_price, d.tip, d.same_slot, d.cross, d.live), (super::super::super::rtwinctl::CUL_DEF, super::super::super::rtwinctl::CUP_DEF, None, false, false, false), "the twin test's values; the frozen form");
    assert_eq!(d.fee(), 505_000); assert_eq!(d.unset(), LIMITS); assert!(d.state().is_empty(), "a control file without a live key shows none");
    let cur = (super::super::ps125_crew::KeysC::default(), LKeys::default());
    let c = ctl_parse2(format!(r#"{{"crew_mode": "log", {LIM}, "crew_deadline": "same_slot", "crew_at": "cross", "crew_cu_limit": 90000, "crew_cu_price": 7000000, "crew_tip": 1500000}}"#).as_bytes(), &cur.0, &cur.1).unwrap();
    assert!(c.errs.is_empty(), "{:?}", c.errs); let k = &c.lk; assert_eq!((k.live, k.size, k.out, k.fee_cap, k.loss_cap, k.buys_day, k.same_slot, k.cross, k.cu_limit, k.cu_price, k.tip), (false, Some(300_000_000), Some(600_000_000), Some(2_000_000), Some(500_000_000), Some(3), true, true, 90_000, 7_000_000, Some(1_500_000)));
    assert_eq!(k.fee(), 5_000 + 630_000); assert_eq!(k.state().len(), 10);
    // never above 0.49; a bad value keeps the one in force; an unknown key is said
    let c2 = ctl_parse2(br#"{"crew_mode": "log", "crew_size": 0.5, "crew_out": 9, "crew_buys_day": 0, "crew_deadline": "next", "crew_at": "open", "crew_cu_limit": 10, "crew_tip": 5, "crew_fee": 1}"#, &cur.0, k).unwrap();
    let mut e: Vec<&str> = c2.errs.iter().map(|x| x.0.as_str()).collect(); e.sort(); assert_eq!(e, ["crew_at", "crew_buys_day", "crew_cu_limit", "crew_deadline", "crew_fee", "crew_out", "crew_size", "crew_tip"]);
    assert_eq!((c2.lk.size, c2.lk.out, c2.lk.buys_day, c2.lk.same_slot, c2.lk.cross, c2.lk.cu_limit, c2.lk.tip), (Some(300_000_000), Some(600_000_000), Some(3), true, true, 90_000, Some(1_500_000)), "refused: the value in force stays");
    assert_eq!(ctl_parse2(br#"{"crew_size": 0.49}"#, &cur.0, &cur.1).unwrap().lk.size, Some(490_000_000));
    // "live": refused without the start option (the mode in force stays), taken with it
    let c = ctl_parse2(br#"{"crew_mode": "live"}"#, &cur.0, &cur.1).unwrap(); assert!(c.on.is_none() && !c.lk.live && c.errs[0].1.contains("--presend-live-crew on"), "{:?}", c.errs);
    { let _o = opened_now(false); let c = ctl_parse2(br#"{"crew_mode": "live"}"#, &cur.0, &cur.1).unwrap(); assert!(c.on == Some(true) && c.lk.live && c.errs.is_empty()); }
    assert!(open(Some("yes")).is_err() && !open(None).unwrap() && !open(Some("off")).unwrap());
    let a = |f: &str| crate::check_flags(&["snipe_engine", "--presend-live", f, "on"].map(String::from)); assert!(a(FLAG).is_ok(), "{:?}", a(FLAG)); assert!(a("--presend-live-crew2").is_err() && super::super::BLSFLAGS.contains(&FLAG));
    // lanes that never carry a try of CREW
    use arbx::config::SendKind as SK;
    for (n, k, h, no) in [("nozomi-ps", SK::Rpc, "x", true), ("a", SK::Nozomi, "x", true), ("a", SK::Rpc, "ams1.nozomi.temporal.xyz", true), ("helius-swqos", SK::Rpc, "x", true), ("a", SK::Helius, "x", true), ("a", SK::Rpc, "sender.helius-rpc.com", true), ("staked-rpc", SK::Rpc, "rpc.example", false), ("astralane-ps", SK::Iris, "fra.gateway.astralane.io", false)] { assert_eq!(lane_never(n, k, h), no, "{n} {h}"); }
    // the least tokens out: what the size buys with the curve at 1.02 x the reserve behind the group's last buy
    let (v, t) = (40 * SOL, (3.219e25 / 40e9) as u64); let mo = least_out(300_000_000, v, t, 125).unwrap(); let (vl, x) = (40e9 * 1.02, 0.3e9 / 1.0125); let want = (v as f64 * t as f64 / vl) * x / (vl + x);
    assert!((mo as f64 - want).abs() <= 2.0, "{mo} {want}"); let at_ref = (t as u128 * x as u128 / (v as u128 + x as u128)) as u64; assert!(mo < at_ref && mo as f64 > at_ref as f64 * 0.955, "a landing at the reference gives more than the least: {mo} < {at_ref}");
    assert!(least_out(0, v, t, 125).is_none() && least_out(1, 0, t, 125).is_none());
}

#[test]
fn dip118_live_needs_the_option_its_limits_the_path_and_is_held() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner()); let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let f = Files::new("crewlv1"); let (mut p, rx) = engine(&[]); p.crew.lv.caps_path = Some(f.p("a.crewcaps"));
    let last = |rx: &crossbeam_channel::Receiver<Out>| recs(rx).into_iter().filter(|r| r["ev"] == "presend_live_ledger_mode").next_back();
    // 1. without the start option the word is refused aloud and nothing of the sending part is there
    apply(&mut p, &format!(r#"{{"crew_mode": "live", {LIM}}}"#)); let all = recs(&rx); let r = all.iter().find(|r| r["ok"] == false).unwrap(); assert!(r["key"] == "crew_mode" && r["err"].as_str().unwrap().contains("no sending part in this run"), "{r}"); assert!(!p.crew.on && !p.crew.lv.asked && !p.crew.lv.on && p.crew.tap.is_none() && !p.crew.sh.lv.want());
    apply(&mut p, &format!(r#"{{"crew_mode": "log", {LIM}}}"#)); assert!(p.crew.on && !p.crew.lv.on && !p.crew.sh.lv.want()); assert!(p.crew.sh.lv.wake.get().is_none(), "no way into the main loop without the option"); let _ = recs(&rx);
    apply(&mut p, "{}"); let _ = recs(&rx);
    let _o = opened_now(true);
    // 2. with the option: a live at the first read is HELD at log
    apply(&mut p, &format!(r#"{{"crew_mode": "live", {LIM}}}"#)); assert!(p.crew.on && p.crew.lv.asked && !p.crew.lv.on && p.crew.lv.held, "{:?}", p.crew.lv.said);
    let all = recs(&rx); let r = all.iter().find(|r| r["ok"] == false).unwrap(); assert!(r["key"] == "crew_mode" && r["kept"] == "log" && r["err"].as_str().unwrap().contains("HELD"), "{r}"); assert_eq!(p.crew_fs().unwrap()["crew_mode"], "log"); assert!(p.crew.sh.lv.wake.get().is_some()); assert!(all.iter().any(|r| r["ev"] == "crew_caps" && r["start"] == 1), "its caps file is opened at the word live");
    // 3. log, then live: its five limits must be written, each named
    apply(&mut p, r#"{"crew_mode": "log"}"#); apply(&mut p, r#"{"crew_mode": "live"}"#); let e = p.crew.lv.said.clone().unwrap(); for k in LIMITS { assert!(e.contains(k), "{e}"); } assert!(!p.crew.lv.on);
    apply(&mut p, r#"{"crew_mode": "log"}"#); apply(&mut p, r#"{"crew_mode": "live", "crew_size": 0.3, "crew_out": 0.6, "crew_fee_cap": 0.002, "crew_buys_day": 3}"#); let e = p.crew.lv.said.clone().unwrap(); assert!(e.contains("\"crew_loss_cap\"") && !e.contains("crew_size"), "{e}");
    // 4. a size above the run's largest buy; out below the size
    let cap = std::mem::replace(&mut p.cfg.size_cap, 400_000_000);
    apply(&mut p, r#"{"crew_mode": "log"}"#); apply(&mut p, r#"{"crew_mode": "live", "crew_size": 0.49, "crew_out": 0.6, "crew_fee_cap": 0.002, "crew_loss_cap": 0.5, "crew_buys_day": 3}"#); assert!(p.crew.lv.said.as_ref().unwrap().contains("above the run's largest buy"), "{:?}", p.crew.lv.said);
    p.cfg.size_cap = cap;
    apply(&mut p, r#"{"crew_mode": "log"}"#); apply(&mut p, r#"{"crew_mode": "live", "crew_size": 0.3, "crew_out": 0.2, "crew_fee_cap": 0.002, "crew_loss_cap": 0.5, "crew_buys_day": 3}"#); assert!(p.crew.lv.said.as_ref().unwrap().contains("no buy fits under it"), "{:?}", p.crew.lv.said);
    // 5. the run must be able to send a reactive buy on a nonce under the guard
    TEST_PATH.with(|t| t.set(false));
    apply(&mut p, r#"{"crew_mode": "log"}"#); apply(&mut p, &format!(r#"{{"crew_mode": "live", {LIM}}}"#)); assert!(p.crew.lv.said.as_ref().unwrap().contains("a run that sends reactive buys"), "{:?}", p.crew.lv.said); assert!(!p.crew.lv.on);
    TEST_PATH.with(|t| t.set(true));
    // 6. its notes are not ready: it WAITS and goes live by itself
    apply(&mut p, r#"{"crew_mode": "log"}"#); let _ = recs(&rx); apply(&mut p, &format!(r#"{{"crew_mode": "live", {LIM}}}"#)); let all = recs(&rx); let r = all.iter().find(|r| r["ok"] == false).unwrap(); assert!(r["waits"] == true && r["err"].as_str().unwrap().starts_with("its notes are not ready"), "{r}"); assert!(!p.crew.lv.on && !p.crew.lv.held && p.crew.lv.caps.is_some());
    p.crew_lv_tick(); assert!(!p.crew.lv.on); p.crew.sh.lv.ready_is(true); p.crew_lv_tick(); assert!(p.crew.lv.on && p.crew.sh.lv.want() && !p.crew.sh.lv.cross());
    let all = recs(&rx); let r = all.iter().find(|r| r["ev"] == "presend_live_ledger_mode").unwrap(); assert!(r["ok"] == true && r["dip118"]["crew_mode"] == "live" && r["was"]["dip118"]["crew_mode"] == "log", "{r}");
    let fs = p.crew_fs().unwrap(); assert!(fs["crew_mode"] == "live" && fs["crew_size"] == 0.3 && fs["crew_buys_day"] == 3 && fs.get("crew_deadline").is_none(), "{fs}");
    let m = p.crew_meaning(); assert!(m.contains("0.3 SOL") && m.contains("the frozen rule") && m.contains("the frozen form has no deadline") && m.contains("no nozomi, no helius"), "{m}");
    // 7. the two test keys are taken while it runs and said; back to the frozen form
    apply(&mut p, &format!(r#"{{"crew_mode": "live", {LIM}, "crew_at": "cross", "crew_deadline": "same_slot"}}"#)); assert!(p.crew.lv.on && p.crew.sh.lv.cross() && p.crew.lv.k.same_slot); let r = last(&rx).unwrap(); assert!(r["dip118"]["crew_at"] == "cross" && r["dip118"]["crew_deadline"] == "same_slot", "{r}");
    let m = p.crew_meaning(); assert!(m.contains("NOT the frozen rule") && m.contains("the group's own slot"), "{m}");
    apply(&mut p, &format!(r#"{{"crew_mode": "live", {LIM}}}"#)); assert!(p.crew.lv.on && !p.crew.sh.lv.cross() && !p.crew.lv.k.same_slot);
    // (taken back = said too: the key is gone from the file, the record says "-> null")
    let r = last(&rx).unwrap(); assert!(r["ok"] == true && r["dip118"]["crew_at"].is_null() && r["dip118"].get("crew_at").is_some() && r["was"]["dip118"]["crew_at"] == "cross" && r["was"]["dip118"]["crew_deadline"] == "same_slot", "{r}");
    // 8. log: at once; off: its thread goes, nothing is wanted
    apply(&mut p, &format!(r#"{{"crew_mode": "log", {LIM}}}"#)); assert!(!p.crew.lv.on && !p.crew.sh.lv.want() && p.crew.on); let r = last(&rx).unwrap(); assert!(r["dip118"]["crew_mode"] == "log" && r["was"]["dip118"]["crew_mode"] == "live", "{r}");
    apply(&mut p, &format!(r#"{{"crew_mode": "live", {LIM}}}"#)); assert!(p.crew.lv.on, "log, then live: live again"); apply(&mut p, "{}"); assert!(!p.crew.lv.on && !p.crew.on && !p.crew.sh.lv.want() && p.crew.tap.is_none());
    let j = p.crew_finish().unwrap(); assert!(j["live"]["mode"] == "off" && j["live"]["opened"] == true, "{j}");
}

#[test]
fn dip118_each_limit_puts_it_back_to_log() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner()); let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); let _o = opened_now(true);
    let lim = |rx: &crossbeam_channel::Receiver<Out>| recs(rx).into_iter().filter(|r| r["ev"] == "crew_limit").collect::<Vec<_>>();
    // the fees of failed tries: 505,000 lamports each, the cap 0.002 SOL: the fourth reaches it
    let f = Files::new("crewlv2"); let (mut p, rx) = engine(&[]); go_live(&mut p, &f, ""); let _ = recs(&rx);
    for n in 1..=4u32 { let m = pos(&mut p, n, 300_000_000); assert!(p.crew.lv.on, "before try {n}"); p.crew_lv_failed(&m, Some(200 + n as u64), Some("slippage".into())); }
    assert!(!p.crew.lv.on && p.crew.lv.held && !p.crew.sh.lv.want()); let all = recs(&rx); let l: Vec<_> = all.iter().filter(|r| r["ev"] == "crew_limit").collect(); assert_eq!(l.len(), 1, "said once"); assert!(l[0]["why"] == "crew_fee_cap" && l[0]["fees"] == 2_020_000, "{}", l[0]);
    assert!(all.iter().any(|r| r["ev"] == "presend_live_ledger_mode" && r["budget"] == "crew_fee_cap" && r["dip118"]["crew_mode"] == "log")); assert_eq!(all.iter().filter(|r| r["ev"] == "crew_land" && r["result"] == "failed" && r["fee"] == 505_000).count(), 4);
    // a try that was never seen costs nothing
    let m = pos(&mut p, 9, 300_000_000); p.crew_lv_failed(&m, None, None); assert_eq!(p.crew.lv.caps.as_ref().unwrap().fees, 2_020_000); assert_eq!((p.crew.lv.n.failed, p.crew.lv.n.not_landed), (4, 1));
    // "live" again is HELD; log, then live: refused, the limit is reached; the counts hold over a restart of the engine (the file)
    apply(&mut p, &format!(r#"{{"crew_mode": "live", {LIM}}}"#)); assert!(!p.crew.lv.on); apply(&mut p, r#"{"crew_mode": "log"}"#); apply(&mut p, &format!(r#"{{"crew_mode": "live", {LIM}}}"#)); assert!(!p.crew.lv.on && p.crew.lv.said.as_ref().unwrap().contains("a limit is reached: crew_fee_cap"), "{:?}", p.crew.lv.said);
    let (mut p2, _rx2) = engine(&[]); p2.crew.lv.caps_path = Some(f.p("x.crewcaps")); apply(&mut p2, r#"{"crew_mode": "log"}"#); apply(&mut p2, &format!(r#"{{"crew_mode": "live", {LIM}}}"#)); assert!(!p2.crew.lv.on && p2.crew.lv.said.as_ref().unwrap().contains("crew_fee_cap"), "{:?}", p2.crew.lv.said); assert_eq!(p2.crew.lv.caps.as_ref().unwrap().starts, 2);

    // the loss cap 0.5: lost 0.25, and a further buy of 0.3 does not fit
    let f = Files::new("crewlv3"); let (mut p, rx) = engine(&[]); go_live(&mut p, &f, ""); let _ = recs(&rx);
    let m = pos(&mut p, 1, 300_000_000); p.crew_lv_fill(&m, 101, "exec"); assert!(p.crew.lv.on); assert_eq!(p.crew.lv.caps.as_ref().unwrap().open.len(), 1);
    assert!(matches!(p.crew.parked.as_ref().unwrap().1.try_iter().last(), Some(CIn::Lv(LvIn::Landed(x, 101))) if x == m), "its thread is told of the landing");
    p.crew_lv_sold(&m, true, "crew-quiet", 104, (0, true)); rz_watch(m); assert!(rz_hook(&m, -250_000_000, "tx")); assert!(!rz_hook(&m, 1, "tx"), "once"); p.crew_lv_tick();
    assert!(!p.crew.lv.on && p.crew.lv.held); let all = recs(&rx); let l: Vec<_> = all.iter().filter(|r| r["ev"] == "crew_limit").collect(); assert!(l.len() == 1 && l[0]["why"] == "crew_loss_cap" && l[0]["what"].as_str().unwrap().contains("does not fit"), "{l:?}");
    let s = all.iter().find(|r| r["ev"] == "crew_sell").unwrap(); assert!(s["pnl"] == -250_000_000i64 && s["why"] == "crew-quiet" && s["sold"] == true && s["slots_held"] == 3 && s["realized_total"] == -250_000_000i64 && s["land"] == 101, "{s}");
    // (while the position was open its result could still make room: no stop before it)
    let f = Files::new("crewlv4"); let (mut p, rx) = engine(&[]); go_live(&mut p, &f, ""); let m = pos(&mut p, 1, 300_000_000); p.crew_lv_fill(&m, 101, "exec"); p.crew_lv_sold(&m, true, "crew-quiet", 104, (0, true)); rz_watch(m); rz_hook(&m, -150_000_000, "tx"); p.crew_lv_tick(); assert!(p.crew.lv.on, "0.15 lost + 0.3 fits under 0.5");
    let m = pos(&mut p, 2, 300_000_000); p.crew_lv_fill(&m, 201, "exec"); p.crew_lv_sold(&m, true, "crew-quiet", 204, (0, true)); rz_watch(m); rz_hook(&m, -60_000_000, "tx"); p.crew_lv_tick(); assert!(!p.crew.lv.on, "0.21 lost + 0.3 does not"); assert_eq!(lim(&rx).len(), 1);

    // the buys of 24 hours: the third fill reaches 3; a day later there is room again
    let f = Files::new("crewlv5"); let (mut p, rx) = engine(&[]); go_live(&mut p, &f, "");
    for n in 1..=3u32 { assert!(p.crew.lv.on, "before buy {n}"); let m = pos(&mut p, n, 300_000_000); p.crew_lv_fill(&m, 100 + n as u64, "exec"); p.crew_lv_sold(&m, true, "crew-quiet", 110, (0, true)); rz_watch(m); rz_hook(&m, 1_000_000, "tx"); p.crew_lv_tick(); }
    assert!(!p.crew.lv.on); let l = lim(&rx); assert!(l.len() == 1 && l[0]["why"] == "crew_buys_day", "{l:?}");
    apply(&mut p, r#"{"crew_mode": "log"}"#); apply(&mut p, &format!(r#"{{"crew_mode": "live", {LIM}}}"#)); assert!(!p.crew.lv.on); p.crew.lv.ahead = 86_401; apply(&mut p, r#"{"crew_mode": "log"}"#); apply(&mut p, &format!(r#"{{"crew_mode": "live", {LIM}}}"#)); assert!(p.crew.lv.on, "{:?}", p.crew.lv.said);
    // its thread gone while live: back to log; an open position is sold at once (asked of the main loop)
    let m = pos(&mut p, 7, 300_000_000); p.crew_lv_fill(&m, 300, "exec"); p.crew.tap = None; p.crew_lv_tick(); assert!(!p.crew.lv.on); let l = lim(&rx); assert!(l.len() == 1 && l[0]["why"] == "crew_thread" && l[0]["open"] == 1, "{l:?}"); assert!(p.crew.lv.sold_all.is_some());
}

#[test]
fn dip118_the_gate_in_its_order() {
    let ok = Gate { live: true, can_fire: true, nonce: true, guard: true, launch: Some(None), no_fire: false, open_on_token: false, open_n: 0, max_inflight: 2, out_now: 0, size: 300, out_cap: 600, blocks: None, more: None, blocklisted: false, paused: false, bal: 0, reserved: 0, room: true, day: 2, day_cap: 3, lanes: 1, quote: true };
    assert_eq!(gate_why(&ok), None);
    let all: Vec<(Gate, &str)> = vec![(Gate { live: false, ..ok.clone() }, "not_live"), (Gate { can_fire: false, ..ok.clone() }, "run_not_live"), (Gate { nonce: false, ..ok.clone() }, "no_nonce_pool"), (Gate { guard: false, ..ok.clone() }, "no_slot_guard"), (Gate { launch: None, ..ok.clone() }, "no_launch_accounts"),
        (Gate { launch: Some(Some("mayhem")), ..ok.clone() }, "mayhem"), (Gate { no_fire: true, ..ok.clone() }, "no_new_buys"), (Gate { open_on_token: true, ..ok.clone() }, "open_on_token"), (Gate { out_now: 301, ..ok.clone() }, "crew_out"), (Gate { open_n: 2, ..ok.clone() }, "max_open"),
        (Gate { blocks: Some("presend_armed"), ..ok.clone() }, "presend_armed"), (Gate { more: Some("presend_cooldown"), ..ok.clone() }, "presend_cooldown"), (Gate { blocklisted: true, ..ok.clone() }, "crew_blocklist"), (Gate { paused: true, ..ok.clone() }, "paused"),
        (Gate { bal: 30_000_299, ..ok.clone() }, "balance"), (Gate { room: false, ..ok.clone() }, "crew_loss_cap"), (Gate { day: 3, ..ok.clone() }, "crew_buys_day"), (Gate { lanes: 0, ..ok.clone() }, "no_lane"), (Gate { quote: false, ..ok.clone() }, "no_quote")];
    for (i, (g, w)) in all.iter().enumerate() { assert_eq!(gate_why(g), Some(*w)); for (g2, w2) in &all[i + 1..] { let mut both = g2.clone(); match *w { "not_live" => both.live = false, "run_not_live" => both.can_fire = false, _ => continue } assert_eq!(gate_why(&both), Some(*w), "{w} before {w2}"); } }
    assert_eq!(gate_why(&Gate { out_now: 300, ..ok.clone() }), None, "two buys of 0.3 fit under 0.6"); assert_eq!(gate_why(&Gate { bal: 30_000_300, ..ok.clone() }), None);
}

#[test]
fn dip118_the_threads_side_counts_the_quiet_slots() {
    let (tx, rx) = crossbeam_channel::unbounded::<CrewMsg>(); let sh = ShL::default(); let _ = sh.wake.set(Box::new(move |m| { let _ = tx.send(m); }));
    let sales = |rx: &crossbeam_channel::Receiver<CrewMsg>| rx.try_iter().map(|m| match m { CrewMsg::Sale { mint, why, slot, .. } => (mint, why, slot), _ => panic!("only sales") }).collect::<Vec<_>>();
    let (a, b) = (pk(1, 1), pk(2, 1)); let mut t = ThL::default(); assert!(t.idle());
    // a pick leaves in slot 100; our buy lands in 101: 102 and 103 without a buy -> asked when 104 begins, once
    t.pick(a, 100); assert!(!t.idle() && t.held() == 0); t.told(LvIn::Landed(a, 101)); assert_eq!(t.held(), 1);
    for s in 101..=103 { t.clock(s, &sh); assert!(sales(&rx).is_empty(), "slot {s}"); } t.clock(104, &sh); assert_eq!(sales(&rx), [(a, "crew-quiet", 104)]); t.clock(105, &sh); t.clock(106, &sh); assert!(sales(&rx).is_empty(), "asked once");
    t.told(LvIn::Gone(a)); assert!(t.idle());
    // a buy by anybody moves it: bought 101, buys in 102 and 104 -> 105, 106 quiet -> 107; a sale of somebody does not count
    t.pick(b, 100); t.told(LvIn::Landed(b, 101)); t.trade(&b, true, 102); t.clock(104, &sh); t.trade(&b, true, 104); t.trade(&b, false, 105); t.trade(&a, true, 106); for s in 105..=106 { t.clock(s, &sh); } assert!(sales(&rx).is_empty()); t.clock(107, &sh); assert_eq!(sales(&rx), [(b, "crew-quiet", 107)]); t.told(LvIn::Gone(b));
    // the landing is told late (found by a read): the buys seen since the pick count
    let c = pk(3, 1); t.pick(c, 200); t.trade(&c, true, 203); t.told(LvIn::Landed(c, 201)); t.clock(205, &sh); assert!(sales(&rx).is_empty()); t.clock(206, &sh); assert_eq!(sales(&rx), [(c, "crew-quiet", 206)]); t.told(LvIn::Gone(c));
    // 200 slots at the most, however many buy
    let d = pk(4, 1); t.told(LvIn::Landed(d, 300)); for s in 301..500 { t.trade(&d, true, s); t.clock(s, &sh); } assert!(sales(&rx).is_empty()); t.trade(&d, true, 500); t.clock(500, &sh); assert_eq!(sales(&rx), [(d, "crew-cap", 500)]); t.told(LvIn::Gone(d));
    // a pick nobody answered is forgotten
    t.pick(a, 1000); t.clock(1399, &sh); assert!(!t.idle()); t.clock(1400, &sh); assert!(t.idle());
    // without the way in nothing is told (no start option)
    let sh0 = ShL::default(); assert!(!sh0.tell(CrewMsg::Warm) && !sh0.want());
}

#[test]
fn dip118_a_pick_leaves_only_while_wanted() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner());
    let run = |want: bool, cross: bool, tag: &str| -> (Vec<CrewMsg>, K) {
        let mut k = K::new(tag, 990, ""); let (tx, rx) = crossbeam_channel::unbounded::<CrewMsg>(); let _ = k.k.sh.lv.wake.set(Box::new(move |m| { let _ = tx.send(m); })); k.k.sh.lv.want.store(want, Ordering::Release); k.k.sh.lv.cross.store(cross, Ordering::Release);
        k.warm(); k.tx(ctx(1400, 1, 80_000, 4, 904, true, 1.0, 31.0)); let t = 100_000u64;
        for (i, u) in [1u32, 2, 3, 4].iter().enumerate() { k.tx(ctx(1460, 20 + i as u32, t + i as u64, 4, *u, true, 0.5, 31.5 + 0.5 * i as f64)); }
        let early: Vec<CrewMsg> = rx.try_iter().collect(); if !cross { assert!(early.is_empty(), "nothing before the group is whole"); }
        k.tx(ctx(1460, 40, t + 4, 4, 9, false, 0.1, 32.9)); let mut v = early; v.extend(rx.try_iter()); (v, k)
    };
    // not wanted (log, or live held): the notes are the same and nothing leaves
    let (m, k) = run(false, false, "lvp0"); assert!(m.is_empty() && k.k.lv.idle()); assert_eq!(k.recs().iter().filter(|r| r["ev"] == "crew_signal" && r["would_buy"] == true).count(), 1);
    // wanted, the frozen rule: ONE pick, when the group is whole, with the group's LAST buy (place 23, reserve 33) as the reference
    let (m, k) = run(true, false, "lvp1"); assert_eq!(m.len(), 1); let CrewMsg::Pick(p) = &m[0] else { panic!() };
    assert_eq!((p.mint, p.slot, p.idx, p.sig, p.user, p.wallets.len(), p.vsol, p.fbp, p.rows, p.cross), (pk(4, 1), 1460, 23, sig_of(1460, 23), pk(4, 2), 4, 33 * SOL, 125, 4, false)); assert!((p.score - 0.008).abs() < 1e-6 && p.vtok == (3.219e25 / 33e9) as u64 && p.t_ready > 0 && p.us_ready >= 7.0);
    assert!(!k.k.lv.idle(), "the coin's buys are watched from the pick on"); assert_eq!(k.recs().iter().filter(|r| r["ev"] == "crew_signal" && r["would_buy"] == true).count(), 1, "the notes say the same");
    // "crew_at" cross: at the first buy that takes the score over the bar (the 2nd, place 21, reserve 32), and no second pick when the group is whole
    let (m, _k) = run(true, true, "lvp2"); assert_eq!(m.len(), 1); let CrewMsg::Pick(p) = &m[0] else { panic!() }; assert_eq!((p.slot, p.idx, p.sig, p.user, p.vsol, p.rows, p.cross), (1460, 21, sig_of(1460, 21), pk(2, 2), 32 * SOL, 2, true));
    // the sale: our buy landed in 1460; a buy in 1462; 1463 and 1464 quiet: asked at the first trade of 1465
    let (_, mut k) = run(true, false, "lvp3"); let (tx, rx) = crossbeam_channel::unbounded::<CrewMsg>(); let sh = Arc::new(super::super::ps125_crew::ShC::default()); let _ = sh.lv.wake.set(Box::new(move |m| { let _ = tx.send(m); })); k.k.sh = sh;
    k.k.lv.told(LvIn::Landed(pk(4, 1), 1460)); let t = 100_000u64; k.tx(ctx(1462, 3, t + 500, 4, 13, true, 0.3, 34.4)); k.tx(ctx(1464, 9, t + 900, 53, 953, true, 1.0, 31.0)); assert!(rx.try_iter().next().is_none());
    k.tx(ctx(1465, 0, t + 1_100, 53, 953, true, 1.0, 31.0)); let v: Vec<CrewMsg> = rx.try_iter().collect(); assert!(matches!(v.as_slice(), [CrewMsg::Sale { mint, why: "crew-quiet", slot: 1465, .. }] if *mint == pk(4, 1)));
}

// ---------------------------------------------------------------------------------------------------------------- the buy and the sale, for real
/// a lane on this machine: what it was sent (each request's transaction, parsed)
fn lane() -> (u16, Arc<Mutex<Vec<Vec<u8>>>>) {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); let port = l.local_addr().unwrap().port(); let got = Arc::new(Mutex::new(Vec::new())); let g = got.clone();
    std::thread::spawn(move || for s in l.incoming() { let Ok(mut s) = s else { continue }; let g = g.clone(); std::thread::spawn(move || { let mut buf = Vec::new(); let mut b = [0u8; 4096];
        loop {
            let (head, clen) = loop { if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") { let h = String::from_utf8_lossy(&buf[..i]).to_ascii_lowercase(); let n = h.lines().find_map(|l| l.strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok())).unwrap_or(0); break (i + 4, n); } match s.read(&mut b) { Ok(0) | Err(_) => return, Ok(n) => buf.extend_from_slice(&b[..n]) } };
            while buf.len() < head + clen { match s.read(&mut b) { Ok(0) | Err(_) => return, Ok(n) => buf.extend_from_slice(&b[..n]) } }
            let body: Vec<u8> = buf[head..head + clen].to_vec(); buf.drain(..head + clen);
            let raw = serde_json::from_slice::<serde_json::Value>(&body).ok().and_then(|j| j["params"][0].as_str().map(String::from)).and_then(|t| { use base64::Engine as _; base64::engine::general_purpose::STANDARD.decode(&t).ok().or_else(|| bs58::decode(&t).into_vec().ok()) }).unwrap_or(body);
            g.lock().unwrap().push(raw); let r = br#"{"jsonrpc":"2.0","result":"ok","id":1}"#; let _ = s.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n", r.len()).as_bytes()); let _ = s.write_all(r);
        } }); });
    (port, got)
}
fn ixs_of(raw: &[u8]) -> (arbx::tx::Tx, Vec<(Pk, Vec<Pk>, Vec<u8>)>) { let (t, n) = arbx::tx::parse_wire(raw).unwrap(); assert_eq!(n, raw.len()); let r = t.ixs.iter().map(|ix| (t.keys[ix.program as usize], ix.accounts.iter().map(|a| t.keys[*a as usize]).collect(), ix.data.clone())).collect(); (t, r) }
async fn until(what: &str, mut f: impl FnMut() -> bool) { let t = Instant::now(); while !f() { assert!(t.elapsed() < Duration::from_secs(20), "{what}: not within 20 s"); tokio::time::sleep(Duration::from_millis(10)).await; } }

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip118_the_buy_through_fire_exec_and_the_sale_through_trigger_exit() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner()); let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); let _bh = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner()); let _o = opened_now(true);
    let _ = SLOT_GUARD.set((GuardEnc { disc: 15, op: 4, acct: true }, 2)); let (genc, n) = *SLOT_GUARD.get().unwrap(); assert_eq!(n, 2);
    let (port, got) = lane();
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let (paths, notes) = arbx::send::Paths::new(&[toml_of(&format!("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:{port}/\"\n")), toml_of("name = \"nozomi\"\nkind = \"nozomi\"\nurl = \"http://127.0.0.1:1/?c=t118\"\ntip_lamports = 1000000\n")], arbx::send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    assert_eq!(paths.list.len(), 2, "{notes:?}");
    let key = Arc::new(SigningKey::from_bytes(&[0x18; 32])); let user: Pk = key.verifying_key().to_bytes();
    let fast: &'static fastfire::Fast = Box::leak(Box::new(fastfire::for_test(&key, user, &paths.list)));
    let nonces: Vec<(Pk, [u8; 32])> = (0..3u8).map(|i| ([0xA0 + i; 32], [0x10 + i; 32])).collect();
    let pool: &'static Arc<noncefan::Pool> = Box::leak(Box::new(Arc::new(noncefan::Pool::new(&nonces))));
    let f = Files::new("crewlv9"); let logp = f.p("dip.jsonl"); let log = Arc::new(DipLog::open(Some(logp.clone())).unwrap());
    let rpc = Arc::new(rpc::Rpc::new("http://127.0.0.1:9".into())); let (mtx, mut mrx) = tokio::sync::mpsc::unbounded_channel::<Msg>();
    let (first_seen, held, names): (rustc_hash::FxHashMap<u64, (u64, u16)>, Held, Vec<String>) = (Default::default(), Held { on: false, v: std::cell::RefCell::new(Vec::new()) }, Vec::new());
    let env = FireEnv { f: fast, npool: Some(pool), defer: false, wclock: false, first_seen: &first_seen, feed_names: &names, held: &held, log: &log, rpc: &rpc, mtx: &mtx, user };
    let toks: HashMap<Pk, Tok> = HashMap::new();
    // (two buys of 0.3 may be out: the loss cap must hold both and the next one)
    const LIM: &str = r#""crew_size": 0.3, "crew_out": 0.6, "crew_fee_cap": 0.002, "crew_loss_cap": 1.0, "crew_buys_day": 10"#;
    let (mut p, rx) = engine(&[]); go_live(&mut p, &f, LIM); let _ = recs(&rx);
    let (mut open, mut pend): (HashMap<Pk, LivePos>, Vec<Pend>) = (HashMap::new(), Vec::new());
    let (mut reg, mut lr1, mut lwr3) = (regctl::Reg::new("off", SOL, SOL, None), lr1ctl::Lr1::new(false, SOL, user, None), lwr3ctl::Lwr3::new(false, SOL, None));
    let (v, t) = (40 * SOL, (3.219e25 / 40e9) as u64);
    let pick = |n: u32, slot: u64, cross: bool| Pick { mint: pk(n, 1), slot, idx: 7, t_rx: arbx::feeds::clock::now_ns() - 150_000, sig: [n as u8; 64], user: pk(900 + n, 2), wallets: vec![pk(900 + n, 2), pk(800 + n, 2)], vsol: v, vtok: t, fbp: 125, score: 0.0042, rows: 3, cross, t_ready: arbx::feeds::clock::now_ns(), us_ready: 140.0 };
    let acct = || (ACCT.inflight.load(Ordering::SeqCst), ACCT.pending.load(Ordering::SeqCst), ACCT.open.load(Ordering::SeqCst), ACCT.reserved.load(Ordering::SeqCst));
    let a0 = acct();
    macro_rules! cx { ($path:expr, $slot:expr) => { LoopCx { env: Some(&env), toks: &toks, path: $path, max_inflight: 3, slot_now: $slot, key: &key, user, rpc: &rpc, mtx: &mtx, log: &log } } }
    let skips = |rx: &crossbeam_channel::Receiver<Out>| recs(rx).into_iter().filter(|r| r["ev"] == "crew_skip").map(|r| r["why"].as_str().unwrap().to_string()).collect::<Vec<_>>();

    // ---- a pick on a coin whose launch accounts are not known: no buy; a NOZOMI lane alone: no buy. Nothing reaches a lane
    on_msg(CrewMsg::Pick(Box::new(pick(1, 5000, false))), &mut p, &cx!(&paths.list[0], 5000), &mut open, &mut pend); assert_eq!(skips(&rx), ["no_launch_accounts"]);
    for nn in 1..=4u32 { p.crew_lv_launch(&pk(nn, 1), &launch_of(nn), 4000); }
    on_msg(CrewMsg::Pick(Box::new(pick(1, 5000, false))), &mut p, &cx!(&paths.list[1], 5000), &mut open, &mut pend); assert_eq!(skips(&rx), ["no_lane"]); assert!(open.is_empty() && got.lock().unwrap().is_empty() && acct() == a0);

    // ---- THE BUY (the frozen form): one signed transaction on a durable nonce to the lane
    let pk1 = pick(1, 5000, false); let t_ready = pk1.t_ready; on_msg(CrewMsg::Pick(Box::new(pk1)), &mut p, &cx!(&paths.list[0], 5000), &mut open, &mut pend);
    let m1 = pk(1, 1); let size = 300_000_000u64; let mo = least_out(size, v, t, 125).unwrap();
    let o = open.get(&m1).expect("a position of the main loop"); assert_eq!((o.kind(), o.spend, o.min_out, o.dump_slot, o.lr1.unwrap().hold, o.lr1.unwrap().cu, o.lr1.unwrap().probe), (Some("crew"), size, mo, 5000, 200, Some(5_000_000), false)); assert!(is_crew(o.lr1.unwrap().id) && lwr3ctl::is_lw(o.lr1.unwrap().id), "above LWR3's base: asked first at every hook");
    let a1 = acct(); assert_eq!((a1.0 - a0.0, a1.1 - a0.1, a1.2 - a0.2), (1, 1, 0), "the run counts the buy in flight (kill switch, profit lock)"); assert!(a1.3 - a0.3 >= size);
    let all = recs(&rx); let b = all.iter().find(|r| r["ev"] == "crew_buy").expect("crew_buy");
    assert!(b["mint"] == b58(&m1) && b["slot"] == 5000 && b["crew_at"] == "closed" && b["crew_deadline"] == "off" && b["deadline"] == 5002 && b["n"] == 2 && b["replaces"] == "the frozen form has no deadline" && b["size"] == size && b["min_out"] == mo && b["limit"] == 1.02, "{b}");
    assert!(b["cu_limit"] == 100_000 && b["cu_price"] == 5_000_000 && b["fee"] == 505_000 && b["tip"].is_null() && b["tips"] == 0 && b["lanes"] == serde_json::json!(["staked-rpc"]) && b["buy_sig"] == o.buy_sig.as_str() && b["id"] == o.lr1.unwrap().id, "{b}");
    let us = &b["us"]; let (w, e, h) = (us["decision_to_loop"].as_f64().unwrap(), us["decision_to_fire_exec"].as_f64().unwrap(), us["decision_to_handed"].as_f64().unwrap()); assert!(0.0 <= w && w <= e && e < h && h < 2_000_000.0, "{us}"); assert!(o.t_fire_ns > t_ready);
    until("the lane has the buy", || !got.lock().unwrap().is_empty()).await;
    let raw = got.lock().unwrap()[0].clone(); let (tx, ixs) = ixs_of(&raw); let lease = nonces.iter().find(|x| ixs[0].1.first() == Some(&x.0)).expect("one of the run's nonce accounts");
    assert_eq!(tx.keys[0], user); assert_eq!((ixs[0].0, &ixs[0].2[..]), ([0u8; 32], &[4u8, 0, 0, 0][..]), "AdvanceNonceAccount first"); assert!(raw.windows(32).any(|w| w == lease.1), "the nonce's value in the blockhash field");
    let has = |ix: &arbx::build::Ix| ixs.iter().any(|x| x.0 == ix.program && x.2 == ix.data);
    assert!(has(&build::cu_limit_ix(100_000)) && has(&build::cu_price_ix(5_000_000)), "the twin test's CU limit and price"); assert!(has(&guard_ix_enc(genc, 5002)) && !has(&guard_ix_enc(genc, 5000)), "the guard: lands at or before the group's slot + N");
    let buy = ixs.iter().find(|x| x.2.starts_with(&arbx::snipe_build::BUY_EXACT_QUOTE_IN_V3_DISC)).expect("the buy"); assert_eq!((u64::from_le_bytes(buy.2[8..16].try_into().unwrap()), u64::from_le_bytes(buy.2[16..24].try_into().unwrap())), (size, mo), "fixed SOL in, least tokens out");
    assert!(buy.1.contains(&m1) && !ixs.iter().any(|x| x.0 == [0u8; 32] && x.2.first() == Some(&2)), "no tip transfer on an untipped lane");
    let fire: Vec<serde_json::Value> = std::fs::read_to_string(&logp).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect(); let fr = fire.iter().find(|r| r["ev"] == "fire").unwrap();
    assert!(fr["kind"] == "crew" && fr["crew_id"] == o.lr1.unwrap().id && fr["guard_from"] == 5000 && fr["deadline"] == 5002 && fr["min_out"] == mo && fr["spend"] == size && fr["nonce"]["acct"] == b58(&lease.0) && fr.get("lr1_id").is_none() && fr.get("lwr3_id").is_none(), "{fr}");

    // ---- the gates on the state as it is: the same coin again; "crew_out" 0.6 = two buys; the third does not fit
    on_msg(CrewMsg::Pick(Box::new(pick(1, 5001, false))), &mut p, &cx!(&paths.list[0], 5001), &mut open, &mut pend); assert_eq!(skips(&rx), ["open_on_token"]);
    // "crew_deadline" same_slot + "crew_at" cross, switched while it runs: the guard is the group's own slot
    apply(&mut p, &format!(r#"{{"crew_mode": "live", {LIM}, "crew_deadline": "same_slot", "crew_at": "cross"}}"#)); let _ = recs(&rx);
    on_msg(CrewMsg::Pick(Box::new(pick(2, 5003, true))), &mut p, &cx!(&paths.list[0], 5004), &mut open, &mut pend); let m2 = pk(2, 1); assert!(open.contains_key(&m2));
    let all = recs(&rx); let b = all.iter().find(|r| r["ev"] == "crew_buy").unwrap(); assert!(b["crew_deadline"] == "same_slot" && b["crew_at"] == "cross" && b["deadline"] == 5003 && b["route_slot"] == 5004, "{b}");
    until("the lane has the second buy", || got.lock().unwrap().len() >= 2).await; let (_, ixs2) = ixs_of(&got.lock().unwrap()[1].clone()); assert!(ixs2.iter().any(|x| { let g = guard_ix_enc(genc, 5003); x.0 == g.program && x.2 == g.data }), "same_slot: at or before the group's own slot");
    assert_ne!(ixs2[0].1[0], lease.0, "its own nonce account");
    on_msg(CrewMsg::Pick(Box::new(pick(3, 5004, false))), &mut p, &cx!(&paths.list[0], 5004), &mut open, &mut pend); assert_eq!(skips(&rx), ["crew_out"]); assert_eq!(got.lock().unwrap().len(), 2);
    apply(&mut p, &format!(r#"{{"crew_mode": "live", {LIM}}}"#)); let _ = recs(&rx);

    // ---- the second try FAILED on chain (its fee into the fee cap), by the land poll: CREW's own books, not LR1's or LWR3's
    let landed = |sig: &str, slot: Option<u64>, ok: bool, tokens: Option<u64>| Landed { sig: sig.to_string(), send_slot: 5000, land_slot: slot, ok, t_seen: None, via: "status", last_valid: 0, err: (!ok && slot.is_some()).then(|| serde_json::json!({"InstructionError": [3, {"Custom": 6042}]})), roles: (None, None), tokens, t_sent: None, tips: 0, fan: Vec::new() };
    let mut closed = 0u64; let s2 = open[&m2].buy_sig.clone();
    crate::dipmode::on_msg(Msg::Land(m2, landed(&s2, Some(5005), false, None)), &mut open, &log, &mut closed, &rpc, &mut reg, &mut lr1, &mut lwr3, Some(&mut p));
    assert!(!open.contains_key(&m2) && closed == 1); let all = recs(&rx); let l = all.iter().find(|r| r["ev"] == "crew_land").unwrap(); assert!(l["result"] == "failed" && l["fee"] == 505_000 && l["slot"] == 5005 && l["slots_behind"] == 2, "{l}"); assert_eq!(p.crew.lv.caps.as_ref().unwrap().fees, 505_000);
    assert_eq!((lr1.not_landed, lwr3.not_landed, lr1.fills, lwr3.fills), (0, 0, 0, 0), "no other arm's book moved"); assert!(matches!(p.crew.parked.as_ref().unwrap().1.try_iter().last(), Some(CIn::Lv(LvIn::Gone(x))) if x == m2));
    // a try that is never seen: no fee
    on_msg(CrewMsg::Pick(Box::new(pick(3, 5006, false))), &mut p, &cx!(&paths.list[0], 5006), &mut open, &mut pend); let m3 = pk(3, 1); let s3 = open[&m3].buy_sig.clone(); let _ = recs(&rx);
    crate::dipmode::on_msg(Msg::Land(m3, landed(&s3, None, false, None)), &mut open, &log, &mut closed, &rpc, &mut reg, &mut lr1, &mut lwr3, Some(&mut p)); assert_eq!((p.crew.lv.n.failed, p.crew.lv.n.not_landed, p.crew.lv.caps.as_ref().unwrap().fees), (1, 1, 505_000)); let _ = recs(&rx);
    // no nonce account ready (all three are out): nothing is sent, never the transaction without a nonce
    let sent = got.lock().unwrap().len(); on_msg(CrewMsg::Pick(Box::new(pick(4, 5007, false))), &mut p, &cx!(&paths.list[0], 5007), &mut open, &mut pend); assert_eq!(skips(&rx), ["prepare_failed"]); assert!(!open.contains_key(&pk(4, 1)));
    tokio::time::sleep(Duration::from_millis(150)).await; assert_eq!(got.lock().unwrap().len(), sent + 1, "three buys reached the lane, the fourth none");

    // ---- the first buy LANDED (found by the land poll): open at cost in the run's accounts, in CREW's limits, told to its thread
    let s1 = open[&m1].buy_sig.clone(); let tokens = mo + 1_000; let a2 = acct();
    crate::dipmode::on_msg(Msg::Land(m1, landed(&s1, Some(5001), true, Some(tokens))), &mut open, &log, &mut closed, &rpc, &mut reg, &mut lr1, &mut lwr3, Some(&mut p));
    let o = &open[&m1]; assert_eq!((o.land.map(|l| l.0), o.tokens, o.buy_ok), (Some(5001), tokens, Some(true))); let a3 = acct(); assert_eq!((a3.0, a2.1 - a3.1, a3.2 - a2.2), (a2.0, 1, size + 5_000), "open at its cost: the kill switch and the profit lock see balance + open");
    let c = p.crew.lv.caps.as_ref().unwrap(); assert_eq!((c.fills, c.open.clone(), c.day(arbx::feeds::clock::now_ns() / 1_000_000_000)), (1, vec![(m1, size)], 1)); assert_eq!(p.crew.lv.pos[&m1].land, Some(5001));
    assert!(p.crew.parked.as_ref().unwrap().1.try_iter().any(|m| matches!(m, CIn::Lv(LvIn::Landed(x, 5001)) if x == m1))); assert_eq!((lr1.fills, lwr3.fills), (0, 0));
    let all = recs(&rx); assert!(all.iter().any(|r| r["ev"] == "crew_land" && r["result"] == "filled" && r["slot"] == 5001));

    // ---- THE SALE: its thread's word -> trigger_exit -> the run's own sale. EVERY NODE CALL IS TRAPPED until the lane has the sale's bytes: the first send asks no node
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([0x3Cu8; 32], Instant::now(), 9_000)); let before = got.lock().unwrap().len();
    // (a sale's word for a coin that is not CREW's position, or not landed, does nothing)
    on_msg(CrewMsg::Sale { mint: pk(77, 1), why: "crew-quiet", slot: 5004, t: arbx::feeds::clock::now_ns() }, &mut p, &cx!(&paths.list[0], 5004), &mut open, &mut pend); assert!(open[&m1].exit.is_none());
    RPC_TRAP.store(true, Ordering::SeqCst);
    let t_dec = arbx::feeds::clock::now_ns(); on_msg(CrewMsg::Sale { mint: m1, why: "crew-quiet", slot: 5004, t: t_dec }, &mut p, &cx!(&paths.list[0], 5004), &mut open, &mut pend);
    assert_eq!(open[&m1].exit.map(|e| (e.0, e.1)), Some(("crew-quiet", 5004))); assert_eq!(p.crew.lv.pos[&m1].exit.map(|e| e.0), Some("crew-quiet"));
    until("the lane has the sale", || got.lock().unwrap().len() > before).await; RPC_TRAP.store(false, Ordering::SeqCst);
    let (txs, ixs) = ixs_of(&got.lock().unwrap()[before].clone()); assert_eq!(txs.keys[0], user); assert!(got.lock().unwrap()[before].windows(32).any(|w| w == [0x3Cu8; 32]), "the cached blockhash");
    let sell = ixs.iter().find(|x| x.2.starts_with(&arbx::snipe_build::SELL_V3_DISC)).expect("the sale"); assert_eq!(u64::from_le_bytes(sell.2[8..16].try_into().unwrap()), tokens, "the amount the fill gave: no read of the token account");
    // a second word does nothing (one sale under way)
    on_msg(CrewMsg::Sale { mint: m1, why: "crew-cap", slot: 5005, t: t_dec }, &mut p, &cx!(&paths.list[0], 5005), &mut open, &mut pend); assert_eq!(open[&m1].exit.map(|e| e.0), Some("crew-quiet")); assert_eq!(p.crew.lv.n.sales, 1);

    // ---- sold: the main loop closes it; the result comes back into CREW's limits (never LR1's)
    crate::dipmode::on_msg(Msg::Sold(m1, SellOut { sold_at: Some(5006), sigs: Vec::new(), last: None, attempts: 1, last_qty: (tokens, true), first_send_us: None }), &mut open, &log, &mut closed, &rpc, &mut reg, &mut lr1, &mut lwr3, Some(&mut p));
    assert!(open.is_empty() && p.crew.lv.pos.is_empty() && p.crew.lv.done.contains_key(&m1)); let a4 = acct(); assert_eq!((a4.0, a4.2), (a0.0, a0.2), "nothing in flight, nothing open");
    let fire: Vec<serde_json::Value> = std::fs::read_to_string(&logp).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    for ev in ["buy_land", "exit", "close"] { assert!(fire.iter().any(|r| r["ev"] == ev && r["mint"] == b58(&m1) && r["kind"] == "crew"), "the main loop's {ev} record says kind crew"); }
    // (the engine's own reader of the transactions finds none here and hands the estimate on: through CREW's hook)
    until("the realized result", || { p.crew_lv_tick(); p.crew.lv.done.is_empty() }).await; until("the reader is done", || REALIZED_INFLIGHT.load(Ordering::SeqCst) == 0).await;
    let all = recs(&rx); let s = all.iter().find(|r| r["ev"] == "crew_sell").expect("crew_sell"); assert!(s["mint"] == b58(&m1) && s["why"] == "crew-quiet" && s["sold"] == true && s["land"] == 5001 && s["slots_held"] == 3 && s["spend"] == size && s["pnl"].is_i64(), "{s}");
    let c = p.crew.lv.caps.as_ref().unwrap(); assert!(c.open.is_empty() && c.realized == s["pnl"].as_i64().unwrap() && c.fills == 1);
    assert_eq!((lr1.realized, lwr3.realized), (0, 0)); assert_eq!(CREW_LANDED.load(Ordering::SeqCst), 1);
    let st = p.crew_lv_json(); assert!(st["fired"] == 3 && st["fills"] == 1 && st["failed"] == 1 && st["not_landed"] == 1 && st["sold"] == 1 && st["skips"]["crew_out"] == 1 && st["us"]["decision_to_handed"][0].as_f64().unwrap() > 0.0, "{st}");
    while mrx.try_recv().is_ok() {}
}

/// PROOF 12, as far as a test can show it (TEST: this machine, one lane on this machine): 300 picks, each made on ANOTHER thread and handed over through the thread's own handle; the loop
/// here waits on its message queue as the engine's loop does without --dip-busy-poll (with it the loop looks at its messages between two feed events, at the latest 1 ms apart).
/// The numbers are printed (`DIP118 TIMES`); the engine writes the same three into every crew_buy
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip118_times_from_the_decision_to_the_bytes_handed_over() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner()); let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); let _o = opened_now(true);
    let _ = SLOT_GUARD.set((GuardEnc { disc: 15, op: 4, acct: true }, 2));
    let (port, got) = lane(); let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let (paths, _) = arbx::send::Paths::new(&[toml_of(&format!("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:{port}/\"\n"))], arbx::send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    let key = Arc::new(SigningKey::from_bytes(&[0x19; 32])); let user: Pk = key.verifying_key().to_bytes();
    let fast: &'static fastfire::Fast = Box::leak(Box::new(fastfire::for_test(&key, user, &paths.list)));
    const N: u32 = 300;
    let nonces: Vec<(Pk, [u8; 32])> = (0..N + 8).map(|i| (pk(50_000 + i, 0xA0), pk(60_000 + i, 0x10))).collect();
    let pool: &'static Arc<noncefan::Pool> = Box::leak(Box::new(Arc::new(noncefan::Pool::new(&nonces))));
    let f = Files::new("crewlvt"); let log = Arc::new(DipLog::open(Some(f.p("dip.jsonl"))).unwrap());
    let rpc = Arc::new(rpc::Rpc::new("http://127.0.0.1:9".into())); let (mtx, mut mrx) = tokio::sync::mpsc::unbounded_channel::<Msg>();
    let (first_seen, held, names): (rustc_hash::FxHashMap<u64, (u64, u16)>, Held, Vec<String>) = (Default::default(), Held { on: false, v: std::cell::RefCell::new(Vec::new()) }, Vec::new());
    let env = FireEnv { f: fast, npool: Some(pool), defer: true, wclock: false, first_seen: &first_seen, feed_names: &names, held: &held, log: &log, rpc: &rpc, mtx: &mtx, user };
    let toks: HashMap<Pk, Tok> = HashMap::new();
    // (its way into the loop is this test's queue: set before its thread's handle is made)
    let (mut p, rx) = engine(&[]); p.mtx = mtx.clone(); go_live(&mut p, &f, r#""crew_size": 0.3, "crew_out": 0.3, "crew_fee_cap": 10, "crew_loss_cap": 5, "crew_buys_day": 5000"#);
    for n in 0..N { p.crew_lv_launch(&pk(1000 + n, 1), &launch_of(1000 + n), 4000); }
    let (mut open, mut pend): (HashMap<Pk, LivePos>, Vec<Pend>) = (HashMap::new(), Vec::new());
    let (mut reg, mut lr1, mut lwr3) = (regctl::Reg::new("off", SOL, SOL, None), lr1ctl::Lr1::new(false, SOL, user, None), lwr3ctl::Lwr3::new(false, SOL, None));
    // the other thread: at a word it makes a pick (the decision is ready NOW) and hands it over as CREW's thread does
    let (go, gone) = crossbeam_channel::bounded::<u32>(1); let sh = p.crew.sh.clone(); let (v, t) = (40 * SOL, (3.219e25 / 40e9) as u64);
    std::thread::spawn(move || for n in gone.iter() { let now = arbx::feeds::clock::now_ns(); sh.lv.tell(CrewMsg::Pick(Box::new(Pick { mint: pk(1000 + n, 1), slot: 6000 + n as u64, idx: 7, t_rx: now - 140_000, sig: sig_of(6000 + n, 7), user: pk(900, 2), wallets: vec![pk(900, 2), pk(901, 2)], vsol: v, vtok: t, fbp: 125, score: 0.0042, rows: 3, cross: false, t_ready: now, us_ready: 140.0 }))); });
    let mut closed = 0u64; let mut fired = 0u32;
    for n in 0..N {
        go.send(n).unwrap();
        loop {
            let m = tokio::time::timeout(Duration::from_secs(10), mrx.recv()).await.expect("a message").unwrap();
            match m {
                Msg::Crew(m) => { let pick = matches!(*m, CrewMsg::Pick(_)); on_msg(*m, &mut p, &LoopCx { env: Some(&env), toks: &toks, path: &paths.list[0], max_inflight: 2, slot_now: 6000 + n as u64, key: &key, user, rpc: &rpc, mtx: &mtx, log: &log }, &mut open, &mut pend); if pick { break; } }
                // (the land polls of earlier buys end by themselves: closed below already)
                m => crate::dipmode::on_msg(m, &mut open, &log, &mut closed, &rpc, &mut reg, &mut lr1, &mut lwr3, Some(&mut p)),
            }
        }
        let mint = pk(1000 + n, 1); if let Some(o) = open.get(&mint) { fired += 1; let s = o.buy_sig.clone();
            crate::dipmode::on_msg(Msg::Land(mint, Landed { sig: s, send_slot: 0, land_slot: None, ok: false, t_seen: None, via: "status", last_valid: 0, err: None, roles: (None, None), tokens: None, t_sent: None, tips: 0, fan: Vec::new() }), &mut open, &log, &mut closed, &rpc, &mut reg, &mut lr1, &mut lwr3, Some(&mut p)); }
    }
    let why: Vec<String> = recs(&rx).into_iter().filter(|r| r["ev"] == "crew_skip").map(|r| r["why"].to_string()).collect(); assert_eq!(fired, N, "{why:?}");
    let (w, e, h) = (p.crew.lv.us_wake.pct(), p.crew.lv.us_enter.pct(), p.crew.lv.us_handed.pct());
    eprintln!("DIP118 TIMES (TEST, {N} buys, us, middle / 99 %): decision ready -> the loop has the pick {:.0} / {:.0} | -> fire_exec entered {:.0} / {:.0} | -> bytes handed to the sender {:.0} / {:.0}", w.0, w.1, e.0, e.1, h.0, h.1);
    assert!(w.0 <= e.0 && e.0 < h.0 && h.0 < 5_000.0, "the middle from the decision to the bytes handed over is under 5 ms on this machine: {h:?}");
    let t0 = Instant::now(); while got.lock().unwrap().len() < N as usize && t0.elapsed() < Duration::from_secs(20) { tokio::time::sleep(Duration::from_millis(20)).await; } assert_eq!(got.lock().unwrap().len(), N as usize, "every buy reached the lane once");
}

fn code(t: &str) -> String { t.lines().map(|l| match l.find("//") { Some(i) if !l[..i].ends_with(':') => &l[..i], _ => l }).collect::<Vec<_>>().join("\n") }
/// off and log can send nothing; live has ONE way out
#[test]
fn dip118_live_has_one_way_out() {
    let c = code(include_str!("ps126_crewlive.rs"));
    // no lane, socket or signer of its own; the engine's reactive buy and the engine's sale are each called in one place
    for bad in ["TcpStream", "UdpSocket", "reqwest", "hyper::", "sendTransaction", "send_tx", "send_one", "sign(", "Keypair", ".fire(", "prepare_nonce", "prepare_on", "send_sell", "sell_until_zero", "build_tx", "compile_v0", "Command::new", "unsafe", "atx"] { assert!(!c.contains(bad), "ps126_crewlive.rs names {bad}"); }
    assert_eq!(c.matches("fire_exec(").count(), 1); assert_eq!(c.matches("trigger_exit(").count(), 1); assert_eq!(c.matches("spawn_unsold_retry(").count(), 1, "an unsold position: the engine's own background retry");
    // what its thread reads is set in ONE place (crew_lv_sync), the way into the main loop in ONE place and only with the start option
    assert_eq!(c.matches("want.store(").count(), 1); assert!(c.contains("h.want.store(on, Ordering::Release);")); assert_eq!(c.matches("wake.set(").count(), 1); assert!(c.contains("if opened() { let m = self.mtx.clone(); let _ = h.wake.set("));
    // every message it puts into the main loop
    assert_eq!(c.matches("Msg::Crew(").count(), 4, "the thread's handle, Warm, a sale untold, SellAll, and nothing else");
    // the buy is refused unless live: the gate's first line
    assert!(c.contains("if !g.live { return Some(\"not_live\"); }") && c.contains("live: self.crew.lv.on,"));
    // a sale is only ever CREW's own position's
    assert!(c.contains("if !p.lr1.is_some_and(|l| is_crew(l.id)) || one.is_some_and(|m| m != p.mint) || p.exit.is_some() || p.land.is_none() { continue; }"));
    // NOZOMI and Helius are taken out before the buy is built
    assert!(c.contains("fan.retain(|x| !lane_never(&x.name, x.kind, x.host()));"));
    // the main loop: a CREW id is asked before LWR3's at every hook that tells LR1 from LWR3
    let d = code(include_str!("dipmode.rs")); let n = d.matches("lwr3ctl::is_lw(").count(); let pre = d.matches("is_crew(l.id) {").count() + d.matches("is_crew(x.id) {").count() + d.matches("!crew && lr1.is_some_and(|l| lwr3ctl::is_lw(l.id))").count();
    assert_eq!((n, pre), (8, 6), "kind, the fill by the feed, the fire's names, the fill by the poll, the failed try, the sold position: CREW first; the other two are probes' (a CREW buy is never one)");
    assert_eq!(d.matches("fn fire_exec(").count(), 1); assert_eq!(d.matches("crew_from").count(), 6);
}
