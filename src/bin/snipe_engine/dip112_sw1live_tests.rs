// =====================================================================================================================
// dip112 engine tests: SWEEP's SENDING PART (ps114_sw1live.rs). Its names, paper and log: dip112_sw1_tests.rs; the sender's function itself is SELLER's (dip102_sl1live_tests.rs)
//  * the sixth entry of ps90_x.rs's tables; "live" needs all four of its money keys, a running log, the files, the first 100 slots: it waits for the last two and goes live by itself
//  * a pick: its own size, limit and bound in the shot; every reason for no try; which of them give the slot to its next coin
//  * WHO GOES FIRST: T2, RA, BOTH end its window; a slot SELLER named is SELLER's while SELLER is live; with SELLER off or at log every slot is free; SELLER2 is never live with it
//  * a fill: its caps file, its exit with the numbers it was named with, SELLER's and SELLER2's caps untouched; a restart; each limit
//  * THE HOT SWITCHES: every key in both directions while its tries go out and while a coin is held; log and off
//  * what stops the run stops it; no try at log or off
//  * THE SENDER THREAD: the plan's cells "sw1" / "sl1", the top on tries, GIVE WAY, SELLER's tries before its own, the other windows' tries the same, the last look
//  * GBX: SELLER's and SWEEP's tries copied, the check in the copy, the caps (dip105's rules)
// =====================================================================================================================
use arbx::seller::two::load::{GW_FALSE, GW_TRUE};
use arbx::sweep::{book::Set, model::NF, RowS};
use super::super::ps101_sl1live::{send_pass, Job};
use super::super::ps113_sw1::{ctl_parse as ctlw, KeysW, MONEY};
use super::super::ps90_x::{KINDS, NAMES, SL1, SL2, SR1, TAGS};
use super::super::ps93_both::dip93_both_tests::{pct, sold, Ctx, Tk};
use super::super::ps94_sp1::{self as p94, dip94_sp1_tests as t94};
use super::*;
use arbx::feeds::TokBal;
use super::super::ps100_sl1::Pick;

const S: u64 = 1_000_000_000;
const M: i64 = 1_000_000;
const H: Pk = [0xA1u8; 32];
const HA: Pk = [0xA2u8; 32];
const G: Pk = [0xB1u8; 32];
const BAD: Pk = [0xBDu8; 32];
const X: Pk = [0xE1u8; 32];
const FLAGS: [&str; 7] = ["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3", "--presend-live-tbal", "on", "--presend-live-fam-log"];
const EVER: u64 = u64::MAX / 2;

fn caps_file(tag: &str) -> String { std::env::temp_dir().join(format!("dip112_{}_{tag}.sw1caps", std::process::id())).display().to_string() }
fn ctx(tag: &str) -> Ctx {
    let mut c = Ctx::new(&format!("d112{tag}"), &FLAGS);
    c.p.d43_start();
    c.p.cx68.live = ps68_cx::LiveSt::Live;
    let f = caps_file(tag);
    for x in ["", ".1", ".2"] { let _ = std::fs::remove_file(format!("{f}{x}")); }
    c.p.sw1.lv.caps_path = Some(f.clone()); c.p.sl1.lv.caps_path = Some(format!("{f}.1")); c.p.sl2.lv.caps_path = Some(format!("{f}.2"));
    c
}
fn raw(c: &mut Ctx, j: &str) { let k = c.p.sw1.k.clone(); c.p.sw1_apply(ctlw(format!("{{{j}}}").as_bytes(), &k, S), "t"); c.drain(); }
/// the keys with the four of money where the test names none
fn key(c: &mut Ctx, j: &str) { let m: String = [("sw1_size", "0.49"), ("sw1_loss", "0.9"), ("sw1_fees", "0.3"), ("sw1_buys", "60")].iter().filter(|(k, _)| !j.contains(&format!("{k}\""))).map(|(k, v)| format!(", \"{k}\": {v}")).collect(); raw(c, &format!("{j}{m}")) }
/// (the arm's thread is parked in a test: its files are "loaded", the first slots over)
fn ready(c: &mut Ctx) { let s = &c.p.sw1.sh; s.ready.store(true, Ordering::Release); s.warm.store(500, Ordering::Release); s.closed.store(900, Ordering::Release); }
fn live(tag: &str, more: &str) -> Ctx { let mut c = ctx(tag); go_live(&mut c, more); c }
fn go_live(c: &mut Ctx, more: &str) {
    let m = if more.is_empty() { String::new() } else { format!(", {more}") };
    key(c, &format!(r#""sw1": "log"{m}"#)); ready(c);
    key(c, &format!(r#""sw1": "live"{m}"#));
    assert!(c.p.sw1.mode == M3::Live && c.p.sw1.lv.on && c.p.x90.arms[SW1].mode == M3::Live, "{:?} {:?}", c.p.sw1.lv.said, c.lines);
}
fn sl1(c: &mut Ctx, w: &str) { let j = format!(r#"{{"sl1": "{w}", "sl1_size": 0.25, "sl1_loss_cap": 0.5, "sl1_fee_cap": 0.3}}"#); let k = c.p.sl1.k.clone(); c.p.sl1_apply(super::super::ps100_sl1::ctl_parse(j.as_bytes(), &k, S), "t"); c.drain(); }
/// SELLER live; its thread is parked too: it "told" every slot, and named none
fn sl1_live(c: &mut Ctx) { sl1(c, "log"); sl1(c, "live"); assert_eq!(c.p.sl1.mode, M3::Live); c.p.sl1.sh.told.store(EVER, Ordering::Release); }
fn sl2(c: &mut Ctx, w: &str) { let j = format!(r#"{{"sl2": "{w}", "sl2_size": 0.49, "sl2_loss_cap": 0.9, "sl2_fee_cap": 0.3}}"#); let k = c.p.sl2.k.clone(); c.p.sl2_apply(super::super::ps111_sl2::ctl_parse(j.as_bytes(), &k, S), "t"); c.drain(); }
fn sl2_ready(c: &mut Ctx) { let s = &c.p.sl2.sh; s.ready.store(true, Ordering::Release); s.warm.store(500, Ordering::Release); s.closed.store(900, Ordering::Release); }
fn tb(c: &mut Ctx, slot: u64, idx: u64, e: arbx::dip::TradeEvent, acct: Pk, bal: u64) {
    let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x03; sig[17..49].copy_from_slice(&e.mint);
    arbx::feeds::tbal_note(&sig, vec![TokBal { mint: e.mint, owner: e.user, acct, amount: bal }]);
    c.tx_sig(slot, idx, sig, e.user, vec![e], vec![]);
}
fn coin(c: &mut Ctx, k: u8, s0: u64, p: f64, more: &[(Pk, f64)]) -> Tk { let mut t = c.token(k, s0, more); let e = t.buy_tok(H, pct(p)); tb(c, s0, 50, e, HA, pct(p)); t }
fn set() -> Set { Set { h: 0.02, v: 5.0, size: 490_000_000, drop: 0.08, share: 0.501, late: 1, quiet: 1, cap: 6 } }
fn pick(t: &Tk, slot: u64) -> Named {
    let mut x = [0f32; NF]; x[0] = (t.v as f64 / 1e9) as f32; x[1] = 40.0;
    Named { r: Box::new(RowS { c: 0, mint: t.mint, m: arbx::seller::id8(&t.mint), s: slot as u32, g: arbx::seller::id8(&H), holder: H, bag: pct(5.0) as f64, vref: t.v as f64, kind: 0, gap: 1, x }), h: 0.3, v: 9.0, nth: 0, of: 1, set: set(), real: Some((HA, pct(5.0))), late: false }
}
fn with(mut n: Named, f: impl FnOnce(&mut Named)) -> Named { f(&mut n); n }
fn pick1(t: &Tk, slot: u64) -> Pick { Pick { mint: t.mint, slot, holder: H, acct: HA, bal: pct(5.0), v: t.v as f64, ev: (3e-4, 2e-4), t_slot: now_ns() } }
fn put(c: &Ctx, v: Vec<Named>) { c.p.sw1.sh.n_picks.store(1, Ordering::Release); *c.p.sw1.sh.picks.lock().unwrap() = vec![(v, now_ns())]; }
/// the names of a slot, best first; the next tx of another coin (in slot `s`, where our clock is) brings them to the loop
fn give(c: &mut Ctx, z: &mut Tk, s: u64, v: Vec<Named>) { put(c, v); c.clock(z, s, s); }
fn give1(c: &mut Ctx, z: &mut Tk, s: u64, v: Vec<Pick>) { c.p.sl1.sh.n_picks.store(v.len(), Ordering::Release); *c.p.sl1.sh.picks.lock().unwrap() = v; c.clock(z, s, s); }
/// SELLER's thread named these coins for landing slot `s`
fn names(c: &Ctx, s: u64, t: &[&Tk]) { c.p.sl1.sh.names.lock().unwrap().push_back((s as u32, t.iter().map(|t| arbx::seller::id8(&t.mint)).collect())); }
fn skip(c: &Ctx, m: &Pk) -> String { let r = c.last("sw1_skip", m); format!("{}{}", r["why"].as_str().unwrap_or("-"), r["by"].as_str().map_or(String::new(), |d| format!(":{d}"))) }
fn why(c: &Ctx, w: u64) -> String { c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == w).map(|r| r["why"].as_str().unwrap_or("").to_string()).unwrap_or_default() }
fn shots(c: &Ctx, w: u64) -> Arc<Wn> { c.p.sh.f47.sw1.get(w).expect("the sender's part") }
fn err(c: &Ctx) -> String { c.ev("presend_live_ledger_mode").into_iter().rev().find(|r| r["ok"] == false).map(|r| r["err"].as_str().unwrap().to_string()).unwrap_or_default() }
fn arm(c: &mut Ctx, z: &mut Tk, t: &Tk, s: u64) -> u64 { give(c, z, s - 1, vec![pick(t, s)]); let w = *c.p.armed.get(&t.mint).unwrap_or_else(|| panic!("{} {:?}", skip(c, &t.mint), c.lines.last())); assert_eq!(c.p.x90_arm_of(w), Some(SW1)); w }
fn fill(c: &mut Ctx, z: &mut Tk, t: &mut Tk, s: u64) -> (u64, u64) {
    let w = arm(c, z, t, s);
    let sig = c.attempt(w, t.mint, s - 1);
    let e = t.sell_tok(H, pct(5.0)); tb(c, s, 5, e, HA, 0);
    c.fill(t, sig, s, 9, 480_000_000);
    (w, c.p.pos[&t.mint].pid)
}
/// our sale landed, its result is `pnl`
fn close(c: &mut Ctx, m: &Pk, w: u64, pid: u64, s: u64, pnl: i64) {
    let n = c.p.pos[m].tokens;
    c.p.on_msg(PsMsg::Sold(*m, pid, 1, sold(Some(s), &["S1"], n)), &|_| false);
    c.p.x90_rz(w).unwrap().send((w, pnl)).unwrap();
    c.p.sw1_tick(); c.drain();
}
fn done(tag: &str) { let f = caps_file(tag); for x in ["", ".1", ".2"] { let _ = std::fs::remove_file(format!("{f}{x}")); } }
fn acct_lock() -> std::sync::MutexGuard<'static, ()> { ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()) }
fn caps(tag: &str) -> Caps { Caps::parse(&std::fs::read_to_string(caps_file(tag)).unwrap()).unwrap() }

#[test]
fn dip112_the_sixth_arm() {
    assert_eq!((SW1, KINDS.len(), KINDS[SW1], NAMES[SW1], TAGS[SW1]), (5, 6, "sw1", "SWEEP", " [sw1]"));
    let x = x90::X90::default();
    assert_eq!((&x.arms[SW1].k, x.arms[SW1].mode, x.any), (&x.arms[SL1].k, M3::Off, false));
    let a = p94::arms(); assert_eq!((a.len(), a[7].name, a[7].pass, p94::arm_name(7)), (8, "sw1", false, "sw1"));
    // the shared pieces' words, in our name (a limit by its key)
    for (w, n) in [("sl1_max_fills", "sw1_buys"), ("sl1_fee_cap", "sw1_fees"), ("sl1_loss_cap", "sw1_loss")] { assert_eq!(ren(w), n); }
    for w in ["sl1_slot_over", "sl1_no_check", "sl1_busy", "sl1_ended", "sl1_sale_seen", "sl1_reserve_lane", "sl1_reserve_global"] { assert_eq!(ren(w), w.replace("sl1", "sw1")); }
    assert_eq!(ren("stopped"), "stopped");
}

/// what a "live" asks for; it waits for the files and the first 100 slots and goes live by itself
#[test]
fn dip112_live_needs_and_the_wait() {
    let _acct = acct_lock();
    let mut c = ctx("need");
    const Q: [&str; 4] = [r#""sw1_size": 0.2"#, r#""sw1_loss": 0.5"#, r#""sw1_fees": 0.1"#, r#""sw1_buys": 9"#];
    raw(&mut c, r#""sw1": "log""#); ready(&mut c);
    for m in 0..15usize {
        let j: Vec<&str> = std::iter::once(r#""sw1": "live""#).chain((0..4).filter(|i| m >> i & 1 == 1).map(|i| Q[i])).collect();
        raw(&mut c, r#""sw1": "log""#); raw(&mut c, &j.join(", "));
        let e = err(&c); assert!(c.p.sw1.mode == M3::Log && !c.p.sw1.lv.held && e.contains("written in the control file"), "{e}");
        for (i, k) in MONEY.iter().enumerate() { assert_eq!(e.contains(k), m >> i & 1 == 0, "{e}"); }
    }
    assert!(!c.p.sw1.lv.run && c.p.sw1.lv.caps.is_none() && !std::path::Path::new(&caps_file("need")).exists() && c.p.x90.arms[SW1].mode == M3::Off, "nothing of the sending part ran");
    // the size has no "off"; a money key that is refused is not written
    raw(&mut c, r#""sw1": "log""#); raw(&mut c, &format!(r#""sw1": "live", "sw1_size": "off", {}, {}, {}"#, Q[1], Q[2], Q[3])); assert!(c.p.sw1.mode == M3::Log && err(&c).contains("sw1_size"), "{}", err(&c));
    // said once; the word "off" is said too
    let n = c.recs.len(); raw(&mut c, &format!(r#""sw1": "live", {}, {}"#, Q[0], Q[1])); let n1 = c.recs.len(); raw(&mut c, &format!(r#""sw1": "live", {}, {}"#, Q[0], Q[1])); assert!(n1 > n && c.recs.len() == n1);
    raw(&mut c, r#""sw1": "live", "sw1_size": 0.49, "sw1_loss": "off", "sw1_fees": "off", "sw1_buys": "off""#);
    assert_eq!((c.p.sw1.mode, c.p.x90.arms[SW1].k.size), (M3::Live, 490_000_000));
    assert!(c.lines.iter().any(|l| l.contains("SWEEP LIVE") && l.contains("0.49 SOL a buy") && l.contains("limits none: only the run's own")), "{:?}", c.lines.last());
    // a live at the first read, and from off: held, until the file says log
    for (tag, first) in [("h1", None), ("h2", Some("off"))] {
        let mut c = ctx(tag); if let Some(f) = first { key(&mut c, r#""sw1": "log""#); key(&mut c, &format!(r#""sw1": "{f}""#)); }
        key(&mut c, r#""sw1": "live""#); ready(&mut c); key(&mut c, r#""sw1": "live""#);
        assert!(c.p.sw1.mode == M3::Log && c.p.sw1.lv.held && err(&c).contains("HELD"), "{}", err(&c));
        for _ in 0..3 { c.p.sw1.lv.asked_at = None; c.p.sw1_tick(); } assert_eq!(c.p.sw1.mode, M3::Log, "never by itself");
        key(&mut c, r#""sw1": "log""#); key(&mut c, r#""sw1": "live""#); assert_eq!(c.p.sw1.mode, M3::Live);
        // a word that is no mode changes nothing
        key(&mut c, r#""sw1": "lve""#); assert!(c.p.sw1.mode == M3::Live && c.p.sw1.lv.on);
        done(tag);
    }
    // FILES NOT LOADED, then WARMING UP: it waits, says what for and how long, and goes live by itself
    let mut c = ctx("wait"); key(&mut c, r#""sw1": "log""#); key(&mut c, r#""sw1": "live""#);
    assert!(c.p.sw1.mode == M3::Log && !c.p.sw1.lv.held && err(&c).contains("not loaded yet"), "{}", err(&c));
    { let s = &c.p.sw1.sh; s.ready.store(true, Ordering::Release); s.warm.store(1_300, Ordering::Release); s.closed.store(1_240, Ordering::Release); }
    c.p.sw1.lv.asked_at = None; c.p.sw1_tick(); c.drain();
    assert!(c.p.sw1.mode == M3::Log && err(&c).contains("60 slots left"), "{}", err(&c));
    let r = c.ev("presend_live_ledger_mode").into_iter().rev().find(|r| r["ok"] == false).unwrap(); assert_eq!(r["waits"], true);
    let n = c.recs.len(); c.p.sw1.sh.closed.store(1_250, Ordering::Release); c.p.sw1.lv.asked_at = None; c.p.sw1_tick(); c.drain(); assert_eq!(c.recs.len(), n, "said once");
    { let s = c.p.sw1.sh.state.lock().unwrap(); assert!(!s.live && s.held && s.why.as_ref().unwrap().contains("50 slots left"), "the status says how long: {:?}", s.why); }
    c.p.sw1.sh.closed.store(1_300, Ordering::Release); c.p.sw1.lv.asked_at = None; c.p.sw1_tick(); c.drain();
    assert_eq!((c.p.sw1.mode, c.p.sw1.lv.on), (M3::Live, true));
    let r = c.ev("presend_live_ledger_mode").pop().unwrap(); assert_eq!((r["ok"].as_bool(), r["dip112"]["sw1"].as_str(), r["was"]["dip112"]["sw1"].as_str()), (Some(true), Some("live"), Some("log")));
    // ... CROWDEXIT, the re-arm path, the balances, a damaged caps file
    let mut c = ctx("cx"); c.p.cx68.live = ps68_cx::LiveSt::No; key(&mut c, r#""sw1": "log""#); ready(&mut c); key(&mut c, r#""sw1": "live""#); assert!(c.p.sw1.mode == M3::Log && err(&c).contains("CROWDEXIT"));
    c.p.cx68.live = ps68_cx::LiveSt::Live; c.p.sw1.lv.asked_at = None; c.p.sw1_tick(); assert_eq!(c.p.sw1.mode, M3::Live, "it only waited");
    for (fl, w) in [(vec!["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"], "tbal"), (vec!["--presend-live-tbal", "on", "--presend-live-fam-log"], "rearm")] {
        let mut c = Ctx::new("d112fl", &fl); c.p.d43_start(); c.p.cx68.live = ps68_cx::LiveSt::Live; key(&mut c, r#""sw1": "log""#); ready(&mut c); key(&mut c, r#""sw1": "live""#);
        assert!(c.p.sw1.mode == M3::Log && err(&c).contains(w), "{}", err(&c));
    }
    let mut c = ctx("dmg"); std::fs::write(caps_file("dmg"), "fills 3\n").unwrap(); key(&mut c, r#""sw1": "log""#); ready(&mut c); key(&mut c, r#""sw1": "live""#);
    assert!(c.p.sw1.mode == M3::Log && err(&c).contains("caps file"), "unreadable counts = no live: {}", err(&c));
    for t in ["need", "wait", "cx", "dmg"] { done(t); }
}

/// NO SEND AT LOG OR OFF: the names stay with the thread, no window, no part of the sender, no gate of the arm
#[test]
fn dip112_nothing_at_log_or_off() {
    let _acct = acct_lock();
    for m in ["log", "off"] {
        let mut c = ctx("quiet"); key(&mut c, r#""sw1": "log""#); ready(&mut c); key(&mut c, &format!(r#""sw1": "{m}""#));
        let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 1, 1000, 5.0, &[]);
        let n = c.p.sh.wins.lock().unwrap().len();
        for s in 1003..1010 { give(&mut c, &mut z, s, vec![pick(&t, s + 1)]); c.p.sw1_tick(); }
        assert!(c.p.armed.is_empty() && c.p.wins.is_empty() && c.p.sh.wins.lock().unwrap().len() == n && c.p.sh.f47.sw1.get(1).is_none() && !c.p.sw1.lv.run && !c.p.sw1.sh.want.load(Ordering::Relaxed) && c.p.sw1.lv.caps.is_none(), "{m}");
        assert!(c.p.sw1.lv.n.slots_offered == 0 && c.ev("sw1_slot").is_empty() && c.ev("sw1_skip").is_empty() && c.p.x90.arms[SW1].mode == M3::Off && c.cmds.is_empty(), "{m}: {:?}", c.cmds);
        done("quiet");
    }
}

/// a pick becomes one window with the pick's own limit, size and share; the next slot joins it; it ends behind its last slot
#[test]
fn dip112_a_pick_its_window_and_its_end() {
    let _acct = acct_lock();
    let mut c = live("pick", "");
    let mut z = c.token(90, 1000, &[]);
    let t = coin(&mut c, 1, 1000, 5.0, &[]);
    c.clock(&mut z, 1001, 1002);
    let w = arm(&mut c, &mut z, &t, 1004);
    let g = shots(&c, w); let s = g.shots.last().unwrap();
    assert_eq!((s.slot, s.acct, s.b, s.n, s.sent, s.stop, s.dl, s.end()), (1004, HA, (pct(5.0) as f64 * 0.501).floor() as u64, 8, 0, None, 1, 1005), "good for S + 1 too");
    let lim = |l: f64, spend: u64| pl::limit_min_out(t.v, t.t, spend, arbx::presend::fee_rate(95, 30), l).unwrap().0;
    assert!(s.min_out.abs_diff(lim(0.08, 490_000_000)) <= 2);
    { let l = c.p.sh.wins.lock().unwrap(); let q = l.iter().find(|q| q.id == w).unwrap(); assert_eq!((q.spend, q.en_slot, q.rearm), (490_000_000, 1005, true)); }
    let a = c.ev("presend_live_arm").pop().unwrap();
    assert_eq!((a["kind"].as_str(), a["en_slot"].as_u64(), a["sweep"]["holder"].as_str(), a["sweep"]["limit"].as_f64(), a["sweep"]["share"].as_f64(), a["spend"].as_u64()), (Some("sw1"), Some(1005), Some(b58(&H).as_str()), Some(0.08), Some(0.501), Some(490_000_000)), "{a}");
    let q = c.last("sw1_slot", &t.mint); assert_eq!((q["slot"].as_u64(), q["w"].as_u64(), q["tries"].as_u64(), q["size"].as_f64(), q["quiet"].as_u64(), q["cap"].as_u64(), q["sl1"].as_str()), (Some(1004), Some(w), Some(8), Some(0.49), Some(1), Some(6), Some("off")), "{q}");
    // (the arm's own values are its keys' again: the next window does not inherit this pick's)
    assert_eq!((c.p.x90.arms[SW1].k.size, c.p.x90.arms[SW1].k.limit), (490_000_000, 0.08));
    // the next coin-slot: the same window, its own limit and bound
    give(&mut c, &mut z, 1004, vec![with(pick(&t, 1005), |p| { p.set.drop = 0.15; p.set.share = 0.3; })]);
    let s = g.shots.last().unwrap();
    assert_eq!((c.p.armed[&t.mint], c.p.wins[&w].en_slot, s.slot, c.p.sw1.lv.n.slots, c.p.x90.arms[SW1].n.live_arms), (w, 1006, 1005, 2, 1));
    assert!(s.min_out.abs_diff(lim(0.15, 490_000_000)) <= 2 && s.b == (pct(5.0) as f64 * 0.3).floor() as u64);
    give(&mut c, &mut z, 1004, vec![pick(&t, 1005)]); assert_eq!((skip(&c, &t.mint).as_str(), c.p.sw1.lv.n.slots), ("window_over", 2), "a slot is given out once");
    c.clock(&mut z, 1005, 1008);
    assert!(!c.p.armed.contains_key(&t.mint) && ["expired", "lapsed"].contains(&why(&c, w).as_str()), "{}", why(&c, w));
    assert!(g.shots.alive(1005).is_some() && c.p.sw1.lv.win.is_none() && c.p.sw1.lv.last == Some((t.mint, 1006)) && x90::get(w).is_none());
    // FOR ITS SLOT ALONE ("late" 0 in what it was named with)
    let t2 = coin(&mut c, 2, 1010, 5.0, &[]); give(&mut c, &mut z, 1013, vec![with(pick(&t2, 1014), |p| p.set.late = 0)]); let w = c.p.armed[&t2.mint]; let s = shots(&c, w).shots.last().unwrap(); assert_eq!((s.dl, s.end(), c.p.wins[&w].en_slot), (0, 1014, 1014));
    let fin = c.p.finish(1100, None);
    assert_eq!((fin["dip112_sweep"]["live"]["coin_slots"].as_u64(), fin["dip112_sweep"]["live"]["caps"]["fills"].as_u64(), fin["dip112_sweep"]["mode"].as_str()), (Some(3), Some(0), Some("live")), "{}", fin["dip112_sweep"]);
    done("pick");
}

/// every reason for no try; the study's rule: one coin a slot, no second choice, but a coin of T2 / RA / BOTH was never a candidate
#[test]
fn dip112_no_try_and_the_next_coin() {
    let _acct = acct_lock();
    let mut c = live("skip", "");
    let mut z = c.token(90, 1000, &[]);
    let t = coin(&mut c, 1, 1000, 5.0, &[]); let t2 = coin(&mut c, 2, 1000, 5.0, &[]);
    let sc = std::cell::Cell::new(1003u64);
    // (the first name is spoiled, the second is a good one: does it get the slot?)
    let q = |c: &mut Ctx, z: &mut Tk, f: &dyn Fn(&mut Named)| { let s = sc.get(); let mut p = pick(&t, s + 1); f(&mut p); give(c, z, s, vec![p, pick(&t2, s + 1)]); let r = (skip(c, &t.mint), c.p.armed.contains_key(&t2.mint)); assert!(!c.p.armed.contains_key(&t.mint)); c.clock(z, s + 1, s + 5); sc.set(s + 5); r };
    let end = |w: &str| (w.to_string(), false);
    assert_eq!(q(&mut c, &mut z, &|p| p.r.s -= 1), end("late"));
    assert_eq!(q(&mut c, &mut z, &|p| p.real = None), end("no_balance"));
    assert_eq!(q(&mut c, &mut z, &|p| p.real = Some((HA, 0))), end("no_balance"));
    assert_eq!(q(&mut c, &mut z, &|p| p.real = Some((HA, 1))), end("no_balance"));
    assert_eq!(q(&mut c, &mut z, &|p| p.real = Some((G, pct(5.0)))), end("account_moved"));
    assert_eq!(q(&mut c, &mut z, &|p| p.r.holder = X), end("no_balance"));
    assert_eq!(q(&mut c, &mut z, &|p| p.real = Some((HA, pct(6.0)))), end("sale_seen"), "he holds less than at the end of s-2: a sale in s-1");
    assert_eq!(q(&mut c, &mut z, &|p| p.r.vref = f64::NAN), end("untradeable"));
    assert_eq!(q(&mut c, &mut z, &|p| p.r.vref = 101e9), end("untradeable"));
    assert_eq!(q(&mut c, &mut z, &|p| p.r.vref = START_MAX), end("near_end"));
    assert_eq!(q(&mut c, &mut z, &|p| p.set.size = 0), end("no_size"));
    c.p.sw1.lv.sold.push_back((t.mint, sc.get())); assert_eq!(q(&mut c, &mut z, &|_| {}), end("just_sold"));
    // twelve slots after its sale: not yet; thirteen: again
    let s = sc.get(); c.p.sw1.lv.sold.clear(); c.p.sw1.lv.sold.push_back((t.mint, s + 1 - 12)); let n = c.p.sw1.lv.n.skips["just_sold"]; give(&mut c, &mut z, s, vec![pick(&t, s + 1)]); assert_eq!((c.p.sw1.lv.n.skips["just_sold"], c.p.armed.contains_key(&t.mint)), (n + 1, false));
    give(&mut c, &mut z, s + 1, vec![pick(&t, s + 2)]); assert!(c.p.armed.contains_key(&t.mint)); c.p.sw1.lv.sold.clear(); c.clock(&mut z, s + 2, s + 7); sc.set(s + 7);
    c.p.sw1.sh.warm.store(9_000, Ordering::Release); assert_eq!(q(&mut c, &mut z, &|_| {}), end("warming_up"), "a hole: a hundred slots again"); ready(&mut c);
    // the room under the limits
    c.p.sw1.lv.caps.as_mut().unwrap().realized = -(900 - 480) * M; assert_eq!(q(&mut c, &mut z, &|_| {}), end("caps"));
    c.p.sw1_tick(); assert_eq!((c.p.sw1.mode, c.p.sw1.lv.held), (M3::Log, true)); c.p.sw1.lv.caps.as_mut().unwrap().realized = 0; go_live(&mut c, "");
    c.p.sh.pause_pos.store(true, Ordering::Relaxed); assert_eq!(q(&mut c, &mut z, &|_| {}), end("position_open")); c.p.sh.pause_pos.store(false, Ordering::Relaxed);
    c.p.sw1.lv.last = Some((t2.mint, sc.get() + 1)); assert_eq!(q(&mut c, &mut z, &|_| {}), end("other_coin_in_flight"));
    // the blocklist: a listed holder is not tried on "live", counted on "log"
    let f = std::env::temp_dir().join(format!("dip112_{}_bl.json", std::process::id()));
    std::fs::write(&f, serde_json::to_vec(&serde_json::json!({"version": 1, "wallets": [{"w": b58(&H), "why": "test"}]})).unwrap()).unwrap(); c.p.bl = Some(psblock::Blocklist::load(f.to_str().unwrap()).unwrap());
    assert_eq!(q(&mut c, &mut z, &|_| {}), end("blocklist:holder")); assert_eq!(c.p.sw1.lv.n.bl_would, 0);
    key(&mut c, r#""sw1": "live", "sw1_blocklist": "log""#); let s = sc.get(); give(&mut c, &mut z, s, vec![pick(&t, s + 1)]); assert!(c.p.armed.contains_key(&t.mint) && c.p.sw1.lv.n.bl_would == 1);
    c.p.bl = None; std::fs::remove_file(f).unwrap(); key(&mut c, r#""sw1": "live""#); c.clock(&mut z, s + 1, s + 5);
    let s = s + 5;
    // two good ones: the better one alone (nothing is said of the other), and the other coin's window keeps the first out while it can land
    let n = c.ev("sw1_skip").len();
    give(&mut c, &mut z, s, vec![pick(&t2, s + 1), pick(&t, s + 1)]); assert!(c.p.armed.contains_key(&t2.mint) && !c.p.armed.contains_key(&t.mint) && c.ev("sw1_skip").len() == n);
    give(&mut c, &mut z, s, vec![pick(&t, s + 2)]); assert_eq!(skip(&c, &t.mint), "other_coin");
    c.clock(&mut z, s + 1, s + 5); let s = s + 5;
    // the run stops
    c.p.stop("test_stop"); c.drain();
    let t4 = coin(&mut c, 4, s + 9, 5.0, &[]); c.clock(&mut z, s + 9, s + 11); give(&mut c, &mut z, s + 11, vec![pick(&t4, s + 12)]); assert_eq!(skip(&c, &t4.mint), "stopped");
    done("skip");
}

/// T2, RA and BOTH come first: their window on the coin ends ours; the slot's next coin may have it
#[test]
fn dip112_who_goes_first() {
    let _acct = acct_lock();
    let mut c = live("prio", "");
    let mut z = c.token(90, 1000, &[]);
    let mut t1 = coin(&mut c, 1, 1000, 5.0, &[(G, 3.0)]); let tb2 = coin(&mut c, 3, 1000, 5.0, &[]);
    let w1 = arm(&mut c, &mut z, &t1, 1004); let g1 = shots(&c, w1);
    let e = t1.buy_tok(X, pct(6.0)); c.tx(1003, 905, vec![e], vec![]);
    let wt = c.p.armed[&t1.mint];
    assert!(wt != w1 && c.p.x90_arm_of(wt).is_none() && why(&c, w1) == "superseded" && g1.shots.alive(1004) == Some("sl1_ended"));
    // (T2 holds the coin: it was no candidate, the slot's next one has it)
    give(&mut c, &mut z, 1007, vec![pick(&t1, 1008), pick(&tb2, 1008)]); assert_eq!((skip(&c, &t1.mint).as_str(), c.p.armed[&t1.mint], c.p.armed.contains_key(&tb2.mint)), ("overlap_armed:t2", wt, true));
    // the paper is told the same: the coin's window was there when slot 1007 began
    c.p.sw1_tick(); let f = c.p.sw1.sh.fact(1008, arbx::seller::id8(&t1.mint)); assert!(f.win && !f.pos && !f.sl1); let f = c.p.sw1.sh.fact(1008, arbx::seller::id8(&tb2.mint)); assert!(!f.win, "its own window is not one");
    // RA: a dump of slot 1012 is looked at in 1015: no try for 1015; its window comes and the coin is RA's
    let mut c = live("prio2", ""); let mut z = c.token(90, 1000, &[]);
    let mut t2 = coin(&mut c, 2, 1010, 5.0, &[(G, 8.0), (BAD, 7.0)]); let o = coin(&mut c, 3, 1010, 5.0, &[]);
    let d = t2.sell_tok(BAD, pct(7.0)); c.tx(1012, 5, vec![d], vec![]); c.clock(&mut z, 1013, 1013);
    let w2 = arm(&mut c, &mut z, &t2, 1014); assert_eq!(shots(&c, w2).shots.last().unwrap().dl, 0, "RA looks in 1015: these tries are good for 1014 alone");
    give(&mut c, &mut z, 1014, vec![pick(&t2, 1015), pick(&o, 1015)]); assert_eq!((skip(&c, &t2.mint).as_str(), c.p.wins[&w2].en_slot), ("ra_looks", 1014)); assert_eq!(skip(&c, &o.mint), "other_coin", "one coin at a time: our window is still there");
    c.clock(&mut z, 1015, 1015); let wr = c.p.armed[&t2.mint];
    assert!(wr != w2 && c.p.rearm_w(wr) && c.p.x90_arm_of(wr).is_none(), "{}", why(&c, w2));
    give(&mut c, &mut z, 1017, vec![pick(&t2, 1018), pick(&o, 1018)]); assert_eq!((skip(&c, &t2.mint).as_str(), c.p.armed.contains_key(&o.mint)), ("overlap_armed:rearm", true));
    // BOTH: its live gate ends ours, a gate that only logs passes over it
    let ls = |c: &Ctx| { let l = c.launches.clone(); move |m: &Pk| l.get(m).cloned() };
    c.clock(&mut z, 1018, 1029); let t4 = coin(&mut c, 4, 1030, 5.0, &[]); let w4 = arm(&mut c, &mut z, &t4, 1034); let lo = ls(&c);
    assert!(c.p.x90_gate(SR1, &t4.mint, 1033, t4.v, false, &lo, &|_| false).is_ok() && c.p.armed.get(&t4.mint) == Some(&w4));
    assert!(c.p.x90_gate(SR1, &t4.mint, 1033, t4.v, true, &lo, &|_| false).is_ok()); c.drain();
    assert!(!c.p.armed.contains_key(&t4.mint) && why(&c, w4) == "superseded" && c.p.sw1.lv.win.is_none());
    // our tries that can still land: BOTH and SELLER do not wait ("free", the default); with "wait" they do; we and SELLER2 always do
    sl1_live(&mut c);
    for (k, free, s0) in [(5u8, true, 1040u64), (6, false, 1050)] {
        key(&mut c, &format!(r#""sw1": "live", "sw1_inflight": "{}""#, if free { "free" } else { "wait" }));
        let t = coin(&mut c, k, s0, 5.0, &[]); let w = arm(&mut c, &mut z, &t, s0 + 4); shots(&c, w).out.store(s0 + 4, Ordering::SeqCst); let lo = ls(&c);
        let mut gate = |c: &mut Ctx, a: usize| c.p.x90_gate(a, &t.mint, s0 + 3, t.v, true, &lo, &|_| false).err().map(|e| e.0);
        let wait = (!free).then_some("blocked_inflight");
        assert_eq!((gate(&mut c, SL1), gate(&mut c, SR1), gate(&mut c, SW1), gate(&mut c, SL2)), (wait, wait, Some("blocked_inflight"), Some("blocked_inflight")));
        c.clock(&mut z, s0 + 5, s0 + 7); assert_eq!((gate(&mut c, SL1), gate(&mut c, SR1), gate(&mut c, SW1), gate(&mut c, SL2)), (None, None, None, None));
    }
    done("prio"); done("prio2");
}

/// SELLER LIVE: the slot it named is its own, whatever the coin; a pick waits for its word, 60 ms at most; a pick of its that comes later ends our window
#[test]
fn dip112_a_slot_seller_named_is_sellers() {
    let _acct = acct_lock();
    let mut c = live("sl", ""); sl1_live(&mut c); let mut z = c.token(90, 1000, &[]);
    let (a, b) = (coin(&mut c, 1, 1000, 5.0, &[]), coin(&mut c, 2, 1000, 5.0, &[]));
    // on another coin, on our coin, both: nothing of ours, no second coin either
    for (i, n) in [vec![&b], vec![&a], vec![&a, &b]].into_iter().enumerate() {
        let s = 1003 + 3 * i as u64; names(&c, s + 1, &n);
        give(&mut c, &mut z, s, vec![pick(&a, s + 1), pick(&b, s + 1)]); assert_eq!((skip(&c, &a.mint).as_str(), c.p.armed.is_empty()), ("sellers_slot", true)); c.clock(&mut z, s + 1, s + 2);
    }
    // the slot behind it is free
    c.clock(&mut z, 1012, 1012); names(&c, 1013, &[&b]); let w = arm(&mut c, &mut z, &a, 1014); c.clock(&mut z, 1014, 1019); assert!(c.p.armed.is_empty() && shotless(&c, w));
    // ITS WORD IS WAITED FOR: SELLER's thread is at the end of 1020, the pick is for 1023 (it tells of 1023 at the end of 1021)
    c.p.sl1.sh.told.store(1020, Ordering::Release);
    give(&mut c, &mut z, 1022, vec![pick(&a, 1023)]); assert!(c.p.armed.is_empty() && c.p.sw1.lv.wait.len() == 1 && c.p.sw1.lv.n.slots_offered == 3 + 1, "{} {:?}", skip(&c, &a.mint), c.p.sw1.lv.n);
    c.p.sl1.sh.told.store(1021, Ordering::Release); std::thread::sleep(Duration::from_millis(2)); c.clock(&mut z, 1022, 1022); assert!(c.p.armed.contains_key(&a.mint) && c.p.sw1.lv.wait.is_empty() && c.p.sw1.lv.n.waited == 1);
    c.clock(&mut z, 1023, 1028);
    // it named the slot in the meantime: SELLER's
    c.p.sl1.sh.told.store(1028, Ordering::Release); give(&mut c, &mut z, 1030, vec![pick(&a, 1031)]); names(&c, 1031, &[&b]); c.p.sl1.sh.told.store(1029, Ordering::Release); c.clock(&mut z, 1030, 1030); assert_eq!(skip(&c, &a.mint), "sellers_slot");
    // it never says a word (its thread stands): 60 ms, then ours all the same, and counted
    c.p.sl1.sh.told.store(1030, Ordering::Release); give(&mut c, &mut z, 1034, vec![pick(&a, 1035)]); assert!(c.p.armed.is_empty());
    std::thread::sleep(Duration::from_millis(62)); c.clock(&mut z, 1034, 1034); assert!(c.p.armed.contains_key(&a.mint) && c.p.sw1.lv.n.unheard == 1); c.clock(&mut z, 1035, 1040);
    // the slot is over while it waits: nothing
    give(&mut c, &mut z, 1043, vec![pick(&a, 1044)]); c.clock(&mut z, 1044, 1044); assert_eq!((skip(&c, &a.mint).as_str(), c.p.armed.is_empty()), ("late", true)); assert_eq!(c.last("sw1_skip", &a.mint)["seller_not_heard"], true);
    c.p.sl1.sh.told.store(EVER, Ordering::Release);
    // A PICK OF SELLER'S BEHIND OUR WINDOW: on our coin its gate ends it, on another coin its try does; nothing of ours goes out while its tries can land
    c.clock(&mut z, 1045, 1069); let t = coin(&mut c, 7, 1070, 5.0, &[]); let w = arm(&mut c, &mut z, &t, 1074); let g = shots(&c, w);
    give1(&mut c, &mut z, 1073, vec![pick1(&t, 1074)]); let w1 = c.p.armed[&t.mint];
    assert_eq!((c.p.x90_arm_of(w1), why(&c, w).as_str(), g.shots.alive(1074), c.p.sw1.lv.win.is_none()), (Some(SL1), "seller_first", Some("sl1_ended"), true));
    { let l = c.launches.clone(); let lo = move |m: &Pk| l.get(m).cloned(); assert_eq!(c.p.x90_gate(SW1, &t.mint, 1073, t.v, true, &lo, &|_| false).err().map(|e| e.0), Some("overlap_armed")); assert_eq!(c.p.armed.get(&t.mint), Some(&w1), "our gate never ends SELLER's window"); }
    c.clock(&mut z, 1074, 1079);
    let (a, b) = (coin(&mut c, 8, 1080, 5.0, &[]), coin(&mut c, 9, 1080, 5.0, &[])); let w = arm(&mut c, &mut z, &a, 1084);
    give1(&mut c, &mut z, 1083, vec![pick1(&b, 1084)]);
    assert_eq!((c.p.x90_arm_of(c.p.armed[&b.mint]), c.p.armed.contains_key(&a.mint), why(&c, w).as_str()), (Some(SL1), false, "seller_first"));
    give(&mut c, &mut z, 1084, vec![pick(&a, 1085)]); assert_eq!(skip(&c, &a.mint), "seller_in_flight");
    c.clock(&mut z, 1085, 1087); assert!(!c.p.armed.contains_key(&b.mint));
    give(&mut c, &mut z, 1087, vec![pick(&a, 1088)]); assert!(c.p.armed.contains_key(&a.mint), "{}", skip(&c, &a.mint));
    done("sl");
}
fn shotless(c: &Ctx, w: u64) -> bool { x90::get(w).is_none() && c.p.sw1.lv.win.is_none() }

/// AN INDEPENDENT ARM: it runs and trades with SELLER off, at log, live, and when SELLER changes in the middle; its picks that SELLER's rule names too are marked
#[test]
fn dip112_whatever_seller_does() {
    let _acct = acct_lock();
    let mut c = live("ind", ""); let mut z = c.token(90, 1000, &[]);
    assert!(!c.p.sl1.lv.on && c.p.sl1.tap.is_none() && c.p.sl1.mode == M3::Off && c.p.sl2.tap.is_none());
    // SELLER OFF: a fill and its sale, no file and no count of SELLER's
    let mut t = coin(&mut c, 1, 1000, 5.0, &[]); let (w, pid) = fill(&mut c, &mut z, &mut t, 1004); assert_eq!(c.last("sw1_slot", &t.mint)["sl1"], "off");
    c.clock(&mut z, 1005, 1007); assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), Some("sw1-quiet")); close(&mut c, &t.mint, w, pid, 1008, 5 * M);
    assert!(caps("ind").fills == 1 && !std::path::Path::new(&format!("{}.1", caps_file("ind"))).exists() && !c.p.sl1.used);
    // SELLER AT LOG: its thread's names are heard; none keeps the slot; its own coin-slot is marked
    sl1(&mut c, "log"); c.p.sh.slot.store(1019, Ordering::Relaxed); c.p.sw1_tick(); assert!(c.p.sl1.sh.tell.load(Ordering::Relaxed), "SWEEP listens");
    let (a, b) = (coin(&mut c, 2, 1020, 5.0, &[]), coin(&mut c, 3, 1020, 5.0, &[]));
    names(&c, 1024, &[&a]); let w = arm(&mut c, &mut z, &a, 1024); assert!(shots(&c, w).shots.alive(1024).is_none()); let q = c.last("sw1_slot", &a.mint); assert_eq!((q["sl1_pick"].as_bool(), q["sl1"].as_str(), c.p.sw1.lv.n.sl1_picks), (Some(true), Some("log"), 1), "{q}");
    c.clock(&mut z, 1024, 1029); names(&c, 1031, &[&a]); arm(&mut c, &mut z, &b, 1031); assert_eq!(c.last("sw1_slot", &b.mint).get("sl1_pick"), None, "another coin than SELLER's: no mark");
    c.clock(&mut z, 1031, 1036);
    // SELLER LIVE, AND BACK TO LOG IN THE MIDDLE: a slot it named is kept free up to then; the pick that waits for its word goes out; our own window goes on
    c.p.sl1.lv.held = false; sl1_live(&mut c); names(&c, 1040, &[&a]); give(&mut c, &mut z, 1039, vec![pick(&b, 1040)]); assert_eq!(skip(&c, &b.mint), "sellers_slot");
    let w = arm(&mut c, &mut z, &b, 1042); c.p.sl1.sh.told.store(1040, Ordering::Release); give(&mut c, &mut z, 1042, vec![pick(&b, 1043)]); assert_eq!((c.p.sw1.lv.wait.len(), c.p.wins[&w].en_slot), (1, 1043));
    names(&c, 1043, &[&a]); sl1(&mut c, "log"); assert!(!c.p.sl1.lv.on && c.p.sl1.tap.is_some());
    c.clock(&mut z, 1042, 1042); assert_eq!((c.p.armed.get(&b.mint), c.p.wins[&w].en_slot, c.p.sw1.lv.wait.len()), (Some(&w), 1044, 0), "SELLER is not live any more: its names keep nobody out ({})", skip(&c, &b.mint));
    assert!(c.p.sw1.sh.fact(1043, arbx::seller::id8(&b.mint)).sl1_live, "(it was live when slot 1042 began)");
    names(&c, 1044, &[&a]); for s in [1043, 1044] { c.p.sh.slot.store(s, Ordering::Relaxed); c.p.sw1_tick(); } let f = c.p.sw1.sh.fact(1044, arbx::seller::id8(&b.mint)); assert!(f.sl1 && !f.sl1_live && !f.sl1_pick, "{f:?}");
    // SELLER OFF with our tries out: they go on; its list is let go
    sl1(&mut c, "off"); assert!(c.p.armed.contains_key(&b.mint) && shots(&c, w).shots.alive(1043).is_none() && c.p.sw1.mode == M3::Live); c.p.sh.slot.store(1045, Ordering::Relaxed); c.p.sw1_tick(); assert!(c.p.sw1.sh.sl1.lock().unwrap().is_none());
    // and the other way: SWEEP moves, SELLER stays as it is
    sl1_live(&mut c); for m in ["log", "live", "log", "off"] { key(&mut c, &format!(r#""sw1": "{m}""#)); assert!(c.p.sl1.mode == M3::Live && c.p.sl1.lv.on && c.p.sl1.tap.is_some(), "{m}"); }
    done("ind");
}

/// SELLER2 AND SWEEP NEVER LIVE TOGETHER: the second one is refused aloud and held; the first one goes on; log beside live is fine, both ways
#[test]
fn dip112_never_with_seller2() {
    let _acct = acct_lock();
    let mut c = live("two", ""); let mut z = c.token(90, 1000, &[]);
    sl2(&mut c, "log"); sl2_ready(&mut c); sl2(&mut c, "live");
    assert!(c.p.sl2.mode == M3::Log && c.p.sl2.lv.held && err(&c).contains("SWEEP is live") && c.p.sw1.mode == M3::Live && c.p.sw1.lv.on, "{}", err(&c));
    let t = coin(&mut c, 1, 1000, 5.0, &[]); arm(&mut c, &mut z, &t, 1004); c.clock(&mut z, 1004, 1009);
    // SWEEP back to log: SELLER2 does not go live by itself
    key(&mut c, r#""sw1": "log""#); for _ in 0..3 { c.p.sl2.lv.asked_at = None; c.p.sl2_tick(); } assert_eq!(c.p.sl2.mode, M3::Log);
    sl2(&mut c, "log"); sl2(&mut c, "live"); assert_eq!(c.p.sl2.mode, M3::Live);
    key(&mut c, r#""sw1": "live""#); assert!(c.p.sw1.mode == M3::Log && c.p.sw1.lv.held && err(&c).contains("SELLER2 is live") && c.p.sl2.mode == M3::Live, "{}", err(&c));
    sl2(&mut c, "off"); for _ in 0..3 { c.p.sw1.lv.asked_at = None; c.p.sw1_tick(); } assert_eq!(c.p.sw1.mode, M3::Log);
    go_live(&mut c, "");
    // (SELLER2's last tries can still land when it goes to log: they count as ours)
    c.p.sl2.lv.run = true; c.p.sl2.lv.last = Some((t.mint, 1021)); c.clock(&mut z, 1018, 1018); give(&mut c, &mut z, 1020, vec![pick(&t, 1021)]); assert_eq!(skip(&c, &t.mint), "seller2_in_flight");
    done("two");
}

/// his sale; a fill: its own caps file, no price exit, sold behind one quiet slot; nobody else's counts are touched; a restart goes on with them; EACH LIMIT REACHED
#[test]
fn dip112_sale_fill_exit_and_limits() {
    let _acct = acct_lock();
    let mut c = live("fill", ""); sl1_live(&mut c);
    let mut z = c.token(90, 1000, &[]);
    // HE SOLD IN S-1 = NOTHING FOR S, of any size; somebody else's sale is nothing to us
    let mut t0 = coin(&mut c, 1, 1000, 5.0, &[(X, 3.0)]); let w = arm(&mut c, &mut z, &t0, 1004); let g = shots(&c, w);
    let e = t0.sell_tok(X, pct(3.0)); c.tx(1003, 905, vec![e], vec![]); assert_eq!((g.shots.alive(1004), c.p.sw1.lv.n.sales), (None, 0));
    let e = t0.sell_tok(H, pct(0.1)); tb(&mut c, 1003, 906, e, HA, pct(4.9)); assert_eq!((g.shots.alive(1004), c.p.sw1.lv.n.sales), (Some("sl1_sale_seen"), 1), "any sale of his in the slot before");
    c.clock(&mut z, 1004, 1009);
    // a small one in S itself leaves him over B: the tries go on; one that takes him under B ends them (for S + 1 too)
    let mut t0 = coin(&mut c, 4, 1010, 5.0, &[]); let w = arm(&mut c, &mut z, &t0, 1014); let g = shots(&c, w); c.clock(&mut z, 1014, 1014);
    let e = t0.sell_tok(H, pct(0.1)); tb(&mut c, 1014, 906, e, HA, pct(4.9)); assert_eq!(g.shots.alive(1014), None);
    let e = t0.sell_tok(H, pct(4.0)); tb(&mut c, 1014, 907, e, HA, pct(0.9)); assert_eq!(g.shots.alive(1014), Some("sl1_sale_seen"));
    c.clock(&mut z, 1015, 1019);
    let mut t = coin(&mut c, 2, 1020, 5.0, &[]);
    let (w, pid) = fill(&mut c, &mut z, &mut t, 1024);
    let r = c.ev("presend_live_fill").pop().unwrap(); assert_eq!((r["kind"].as_str(), r.get("sw1").is_some(), c.p.pos[&t.mint].spend), (Some("sw1"), true, 490_000_000), "{r}");
    assert_eq!((c.p.rx62_exit(pid), c.p.sw1.lv.q.len(), c.p.sl1.lv.caps.as_ref().unwrap().fills), (Some((7, 60_000)), 1, 0));
    let k = caps("fill"); assert_eq!((k.fills, k.open.len(), k.open[0].1), (1, 1, 490_000_000));
    // one position in all: neither SELLER nor we look at another coin
    let b = coin(&mut c, 3, 1024, 5.0, &[]); give(&mut c, &mut z, 1024, vec![pick(&b, 1025)]); assert_eq!(skip(&c, &b.mint), "position_open");
    c.p.cfg.dump_exit = Some((1, 1, 0.0)); c.p.d43.dx_live = true;
    let e = t.buy(X, 20 * S); c.tx(1025, 3, vec![e], vec![]); for i in 0..4 { let q = t.sell_tok(X, pct(5.0)); c.tx(1025, 4 + i, vec![q], vec![]); }
    c.clock(&mut z, 1026, 1026); assert!(c.p.pos[&t.mint].exit.is_none(), "no price exit");
    c.clock(&mut z, 1027, 1027); let x = c.ev("presend_live_exit").pop().expect("one whole slot without a buy of others"); assert_eq!((x["why"].as_str(), x["kind"].as_str(), x["w"].as_u64(), x["slot"].as_u64()), (Some("sw1-quiet"), Some("sw1"), Some(w), Some(1027)), "{x}");
    assert!(c.cmds.iter().any(|x| matches!(x, Cmd::Sell { .. })));
    close(&mut c, &t.mint, w, pid, 1027, -30 * M);
    let Some(Cmd::Realized { wd: Some((kind, _, tag)), .. }) = c.cmds.iter().find(|x| matches!(x, Cmd::Realized { .. })).cloned() else { panic!("{:?}", c.cmds) }; assert_eq!((kind, tag["name"].as_str()), ("sw1", Some("SWEEP")), "its own kind in the results");
    assert!(c.p.x90_failed(w, 81_480)); c.p.sw1_tick(); c.drain();
    let k = caps("fill"); let k1 = c.p.sl1.lv.caps.clone().unwrap();
    assert_eq!((k.fills, k.fees, k.realized, k.open.len()), (1, 81_480, -30 * M, 0)); assert_eq!((k1.fills, k1.fees, k1.realized), (0, 0, 0), "SELLER's own counts are its own");
    let e = t.buy_tok(H, pct(5.0)); tb(&mut c, 1029, 5, e, HA, pct(5.0)); c.clock(&mut z, 1029, 1029); give(&mut c, &mut z, 1029, vec![pick(&t, 1030)]); assert_eq!(skip(&c, &t.mint), "just_sold");
    // THE CAP: a buy of others in every slot: sold at land + 6
    c.p.cfg.dump_exit = None; let mut t = coin(&mut c, 5, 1040, 5.0, &[]); let (w, pid) = fill(&mut c, &mut z, &mut t, 1044);
    for s in 1045..=1049 { let e = t.buy([0x2E; 32], 1_000_000); c.tx(s, 5, vec![e], vec![]); assert!(c.p.pos[&t.mint].exit.is_none(), "{s}"); }
    let e = t.buy([0x2E; 32], 1_000_000); c.tx(1050, 5, vec![e], vec![]); assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), Some("sw1-cap")); close(&mut c, &t.mint, w, pid, 1051, 0);
    // THE ENGINE STARTS AGAIN in the same run: the counts go on
    let mut c = ctx("fill2"); c.p.sw1.lv.caps_path = Some(caps_file("fill")); go_live(&mut c, "");
    let k = c.p.sw1.lv.caps.clone().unwrap(); assert_eq!((k.starts, k.fills, k.fees, k.realized), (2, 2, 81_480, -30 * M));
    // ---- its FEE limit reached: SWEEP alone goes back to log and is held; SELLER trades on; the alert's record
    sl1_live(&mut c);
    let t9 = coin(&mut c, 9, 1100, 5.0, &[]); let mut z = c.token(91, 1100, &[]); let w9 = arm(&mut c, &mut z, &t9, 1104);
    assert!(c.p.x90_failed(w9, 299_918_519)); c.p.sw1_tick(); assert_eq!(c.p.sw1.mode, M3::Live, "one lamport under it"); assert!(c.p.x90_failed(w9, 1)); assert_eq!(c.p.sw1.mode, M3::Log, "with the failed try itself, not a moment later"); c.p.sw1_tick(); c.drain();
    assert_eq!((c.p.sw1.mode, c.p.sw1.lv.held, c.p.x90.arms[SW1].budget, c.p.sw1.sh.want.load(Ordering::Relaxed), c.p.sl1.mode), (M3::Log, true, Some("sw1_fees"), false, M3::Live));
    assert!(!c.p.armed.contains_key(&t9.mint)); let b = c.ev("sw1_budget").pop().unwrap(); assert_eq!((b["why"].as_str(), b["fills"].as_u64()), (Some("sw1_fees"), Some(2)));
    assert!(c.lines.iter().any(|l| l.contains("SWEEP LIMIT REACHED (sw1_fees")));
    for _ in 0..3 { c.p.sw1.lv.asked_at = None; c.p.sw1_tick(); } key(&mut c, r#""sw1": "live""#); assert_eq!(c.p.sw1.mode, M3::Log, "held until the file says log once");
    // a higher limit, by the switch: log, then live: it goes on, with the true totals
    key(&mut c, r#""sw1": "log", "sw1_fees": 2.0"#); key(&mut c, r#""sw1": "live", "sw1_fees": 2.0"#); assert_eq!((c.p.sw1.mode, c.p.sw1.lv.caps.as_ref().unwrap().fees), (M3::Live, 300_000_000));
    // ---- the BUYS: 3 with 2 done: one more, then back to log
    key(&mut c, r#""sw1": "live", "sw1_fees": 2.0, "sw1_buys": 3"#); assert_eq!(c.p.sw1.mode, M3::Live); c.clock(&mut z, 1105, 1110);
    let mut t = coin(&mut c, 10, 1110, 5.0, &[]); let (w, pid) = fill(&mut c, &mut z, &mut t, 1114); c.p.x90_budget(SW1); assert_eq!((c.p.sw1.mode, c.p.x90.arms[SW1].budget), (M3::Log, Some("sw1_buys")), "with the fill itself: 2 buys of the start before and 1 of this one"); c.p.sw1_tick(); assert_eq!(c.p.sw1.mode, M3::Log);
    // (the open coin is sold by its own exit all the same)
    c.clock(&mut z, 1115, 1117); assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), Some("sw1-quiet")); close(&mut c, &t.mint, w, pid, 1118, -10 * M); assert_eq!(caps("fill").realized, -40 * M);
    // ---- the LOSS: 0.55 with -0.04 done: 0.49 fits; after another -0.03 it does not
    key(&mut c, r#""sw1": "log""#); key(&mut c, r#""sw1": "live", "sw1_fees": 2.0, "sw1_loss": 0.55"#); assert_eq!(c.p.sw1.mode, M3::Live, "{}", err(&c));
    let mut t = coin(&mut c, 11, 1120, 5.0, &[]); let (w, pid) = fill(&mut c, &mut z, &mut t, 1124); c.clock(&mut z, 1125, 1127); close(&mut c, &t.mint, w, pid, 1127, -30 * M); c.p.sw1_tick();
    assert_eq!((c.p.sw1.mode, c.p.x90.arms[SW1].budget, c.p.sl1.mode), (M3::Log, Some("sw1_loss"), M3::Live));
    // all three off: only the run's own limits
    key(&mut c, r#""sw1": "log""#); key(&mut c, r#""sw1": "live", "sw1_fees": "off", "sw1_loss": "off", "sw1_buys": "off""#); assert_eq!(c.p.sw1.mode, M3::Live); c.p.sw1.lv.caps.as_mut().unwrap().realized = -3_000 * M; c.p.sw1_tick(); assert_eq!(c.p.sw1.mode, M3::Live);
    // its counts cannot be written: back to log, and held there also when the next write works
    *c.p.sw1.lv.werr.lock().unwrap() = Some("disk full".into()); c.p.sw1_lv_caps(); assert_eq!((c.p.sw1.mode, c.p.sw1.lv.held, c.p.x90.arms[SW1].budget), (M3::Log, true, Some("sw1_caps_file")));
    for _ in 0..3 { c.p.sw1.lv.asked_at = None; c.p.sw1_tick(); } key(&mut c, r#""sw1": "live", "sw1_fees": "off", "sw1_loss": "off", "sw1_buys": "off""#); assert_eq!(c.p.sw1.mode, M3::Log);
    // a limit reached before a restart holds behind it
    c.p.sw1.lv.caps.as_mut().unwrap().realized = -600 * M; c.p.sw1_lv_save();
    let mut c = ctx("fill3"); c.p.sw1.lv.caps_path = Some(caps_file("fill")); key(&mut c, r#""sw1": "log", "sw1_fees": "off""#); ready(&mut c); key(&mut c, r#""sw1": "live", "sw1_fees": "off""#); assert!(c.p.sw1.mode == M3::Log && c.p.sw1.lv.held && err(&c).contains("sw1_loss"), "{}", err(&c));
    for t in ["fill", "fill2", "fill3"] { done(t); }
}

/// a restart with an open position: what the last engine left open counts as lost until it is known (as SELLER's); the counts are read
#[test]
fn dip112_a_restart_with_an_open_position() {
    let _acct = acct_lock();
    let mut c = live("open", r#""sw1_loss": 1.0"#); let mut z = c.token(90, 1000, &[]); let mut t = coin(&mut c, 1, 1000, 5.0, &[]); let _ = fill(&mut c, &mut z, &mut t, 1004);
    assert_eq!(caps("open").open.len(), 1); drop(c);
    let mut c = ctx("open2"); c.p.sw1.lv.caps_path = Some(caps_file("open")); key(&mut c, r#""sw1": "log", "sw1_loss": 0.9"#); ready(&mut c); key(&mut c, r#""sw1": "live", "sw1_loss": 0.9"#);
    let r = c.ev("sw1_caps").pop().unwrap(); assert_eq!((r["start"].as_u64(), r["fills"].as_u64(), r["orphan"].as_u64()), (Some(2), Some(1), Some(490_000_000)), "{r}");
    assert!(c.p.sw1.mode == M3::Log && err(&c).contains("sw1_loss"), "0.49 in the open coin + 0.49 a buy is over 0.9: {}", err(&c));
    key(&mut c, r#""sw1": "log", "sw1_loss": 1.2"#); key(&mut c, r#""sw1": "live", "sw1_loss": 1.2"#); assert_eq!(c.p.sw1.mode, M3::Live);
    done("open"); done("open2");
}

/// THE HOT SWITCHES: what each key does while a window's tries go out and while a coin is held. The window goes on in every case but "log" / "off"; the coin is always sold, by the
/// numbers it was named with
#[test]
fn dip112_every_switch_while_it_runs() {
    let _acct = acct_lock();
    let vals: [(&str, &str, &str); 25] = [("sw1_size", "0.49", "0.6"), ("sw1_chance", "\"model\"", "0.05"), ("sw1_worth", "\"model\"", "7.5"), ("sw1_late", "\"model\"", "0"), ("sw1_quiet", "\"model\"", "3"), ("sw1_cap", "\"model\"", "3"), ("sw1_limit", "0.08", "0.07"), ("sw1_share", "0.501", "0.3"),
        ("sw1_loss", "0.9", "\"off\""), ("sw1_fees", "0.3", "2.5"), ("sw1_buys", "60", "\"off\""), ("sw1_loss_from", "\"sum\"", "\"peak\""), ("sw1_tries", "8", "5"), ("sw1_start_ms", "160", "120"), ("sw1_gap_ms", "0", "9"), ("sw1_cu_price", "0", "9000"), ("sw1_gbx", "0", "2"), ("sw1_wait_ms", "60", "20"),
        ("sw1_ra_look", "\"skip\"", "\"try\""), ("sw1_yield", "\"ra\"", "\"own\""), ("sw1_inflight", "\"free\"", "\"wait\""), ("sw1_give_way", "true", "false"), ("sw1_give_way", "true", "0"), ("sw1_plan_cell", "\"auto\"", "\"off\""), ("sw1_blocklist", "\"live\"", "\"log\"")];
    let mut c = live("sw", r#""sw1_buys": 60"#); let mut z = c.token(90, 1000, &[]);
    let mut s0 = 1000u64; let mut k8 = 1u8;
    let mut said = 0;
    for (k, a, b) in vals {
        let d = &c.p.sw1.k.state().into_iter().find(|x| x.0 == k).unwrap().1.to_string(); assert_eq!(d, a, "{k}: the default stands in the table");
        for (to, from) in [(b, a), (a, b)] {
            let mut t = coin(&mut c, k8, s0, 5.0, &[]); k8 += 1;
            let w = arm(&mut c, &mut z, &t, s0 + 4); let g = shots(&c, w); let was = g.shots.last().unwrap();
            let sig = c.attempt(w, t.mint, s0 + 3);
            let n = c.recs.len(); key(&mut c, &format!(r#""sw1": "live", "{k}": {to}"#));
            let r: Vec<_> = c.recs[n..].iter().filter(|r| r["ev"] == "presend_live_ledger_mode").collect();
            assert!(r.len() == 1 && r[0]["ok"] == true && r[0]["dip112"][k].to_string() == to && r[0]["was"]["dip112"][k].to_string() == from && r[0]["dip112"].as_object().unwrap().len() == 1, "{k} {from} -> {to}: {r:?}"); said += 1;
            assert!(c.p.sw1.mode == M3::Live && c.p.armed.get(&t.mint) == Some(&w) && g.shots.alive(s0 + 4).is_none() && g.shots.last() == Some(was), "{k}: the coin-slot given out keeps its numbers");
            let e = t.sell_tok(H, pct(5.0)); tb(&mut c, s0 + 4, 5, e, HA, 0); c.fill(&mut t, sig, s0 + 4, 9, 480_000_000);
            let pid = c.p.pos.get(&t.mint).unwrap_or_else(|| panic!("{k}: the fill is a position")).pid;
            key(&mut c, &format!(r#""sw1": "live", "{k}": {from}"#)); key(&mut c, &format!(r#""sw1": "live", "{k}": {to}"#)); said += 2;
            c.clock(&mut z, s0 + 5, s0 + 5); assert!(c.p.pos[&t.mint].exit.is_none(), "{k}");
            c.clock(&mut z, s0 + 6, s0 + 11);
            let x = c.p.pos[&t.mint].exit.unwrap_or_else(|| panic!("{k}: sold")); assert_eq!(x.0, "sw1-quiet");
            assert_eq!(c.ev("presend_live_exit").pop().unwrap()["slot"].as_u64(), Some(s0 + 6), "{k}: the quiet slots it was named with, whatever the key says now");
            close(&mut c, &t.mint, w, pid, s0 + 9, 0);
            s0 += 20;
        }
    }
    assert_eq!(c.p.sw1.lv.caps.as_ref().unwrap().fills, 50, "no fill was lost"); assert!(c.p.pos.is_empty() && said == 150);
    done("sw");
}

/// what a new size, number of tries or set of names does; "log" and "off" while its tries are out and while a coin is held
#[test]
fn dip112_switch_meanings() {
    let _acct = acct_lock();
    let mut c = live("mean", ""); let mut z = c.token(90, 1000, &[]);
    // ANOTHER SIZE, smaller or larger: the window signs with the size of its opening, so a pick with another one waits for its end
    let t = coin(&mut c, 1, 1000, 5.0, &[]); let w = arm(&mut c, &mut z, &t, 1004); let spend = |c: &Ctx, w: u64| c.p.sh.wins.lock().unwrap().iter().find(|q| q.id == w).unwrap().spend;
    for x in [200_000_000u64, 600_000_000] { give(&mut c, &mut z, 1004, vec![with(pick(&t, 1005), |p| p.set.size = x)]); assert_eq!((skip(&c, &t.mint).as_str(), c.p.wins[&w].en_slot, spend(&c, w)), ("window_has_another_size", 1005, 490_000_000)); }
    c.clock(&mut z, 1005, 1008); give(&mut c, &mut z, 1008, vec![with(pick(&t, 1009), |p| p.set.size = 200_000_000)]); let w2 = c.p.armed[&t.mint]; assert!(w2 != w && spend(&c, w2) == 200_000_000); c.clock(&mut z, 1009, 1013);
    // (the run's own per-buy cap is over every size)
    c.p.cfg.size_cap = 300_000_000; give(&mut c, &mut z, 1013, vec![pick(&t, 1014)]); let w = c.p.armed[&t.mint]; assert_eq!(spend(&c, w), 300_000_000); c.p.cfg.size_cap = S; c.clock(&mut z, 1014, 1018);
    // FEWER TRIES A COIN-SLOT, and their time: the next slot's
    key(&mut c, r#""sw1": "live", "sw1_tries": 4, "sw1_gap_ms": 7, "sw1_start_ms": 100"#); give(&mut c, &mut z, 1018, vec![pick(&t, 1019)]);
    let s = shots(&c, c.p.armed[&t.mint]).shots.last().unwrap(); assert_eq!((s.n, s.gap, c.p.sh.f47.sww.k.max_tries.load(Ordering::Relaxed)), (4, 7_000_000, 4)); c.clock(&mut z, 1019, 1023); key(&mut c, r#""sw1": "live""#);
    // LOG while its tries are out: no new try at once; one that was out and lands is a position, sold by the rules; the counts have it
    let mut t = coin(&mut c, 2, 1030, 5.0, &[]); let w = arm(&mut c, &mut z, &t, 1034); let g = shots(&c, w); let sig = c.attempt(w, t.mint, 1033);
    key(&mut c, r#""sw1": "log""#); assert!(!c.p.armed.contains_key(&t.mint) && why(&c, w) == "mode" && g.shots.alive(1034).is_some() && !c.p.sw1.sh.want.load(Ordering::Relaxed));
    give(&mut c, &mut z, 1033, vec![pick(&t, 1034)]); assert!(c.p.armed.is_empty());
    let e = t.sell_tok(H, pct(5.0)); tb(&mut c, 1034, 5, e, HA, 0); c.fill(&mut t, sig, 1034, 9, 480_000_000); let pid = c.p.pos[&t.mint].pid; assert_eq!((c.p.pos[&t.mint].w, c.p.sw1.lv.caps.as_ref().unwrap().fills), (w, 1));
    // ... and OFF while the coin is held: sold all the same (the main loop's rule: its thread is gone)
    key(&mut c, r#""sw1": "off""#); assert!(c.p.sw1.tap.is_none());
    c.clock(&mut z, 1035, 1036); assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), Some("sw1-quiet")); close(&mut c, &t.mint, w, pid, 1037, 5 * M);
    assert_eq!(c.p.sw1.lv.caps.as_ref().unwrap().realized, 5 * M);
    // live again: from off by way of log only; the counts go on
    key(&mut c, r#""sw1": "live""#); ready(&mut c); key(&mut c, r#""sw1": "live""#); assert!(c.p.sw1.mode == M3::Log && c.p.sw1.lv.held);
    go_live(&mut c, ""); assert_eq!(c.p.sw1.lv.caps.as_ref().unwrap().fills, 1);
    // A COIN-SLOT NAMED WITH OTHER NUMBERS (the model file's, or the keys' at that moment): 3 quiet slots, 9 at the most. The coin-slot that landed decides, not the window's first or last
    let mut t = coin(&mut c, 3, 1040, 5.0, &[]); give(&mut c, &mut z, 1043, vec![with(pick(&t, 1044), |p| { p.set.quiet = 3; p.set.cap = 9; })]); let w = c.p.armed[&t.mint]; let sig = c.attempt(w, t.mint, 1043);
    give(&mut c, &mut z, 1044, vec![pick(&t, 1045)]); assert_eq!(c.p.wins[&w].en_slot, 1046);
    let e = t.sell_tok(H, pct(5.0)); tb(&mut c, 1044, 1005, e, HA, 0); c.fill(&mut t, sig, 1044, 1009, 480_000_000); let pid = c.p.pos[&t.mint].pid;
    c.clock(&mut z, 1045, 1047); assert!(c.p.pos[&t.mint].exit.is_none()); c.clock(&mut z, 1048, 1048); assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), Some("sw1-quiet")); close(&mut c, &t.mint, w, pid, 1049, 0);
    // a try for S that lands in S + 1: the coin-slot is S's, its quiet count starts at the landing
    let mut t = coin(&mut c, 4, 1070, 5.0, &[]); let w = arm(&mut c, &mut z, &t, 1074); let sig = c.attempt(w, t.mint, 1074); c.clock(&mut z, 1074, 1074);
    let e = t.sell_tok(H, pct(5.0)); tb(&mut c, 1075, 5, e, HA, 0); c.fill(&mut t, sig, 1075, 9, 480_000_000); let pid = c.p.pos[&t.mint].pid; c.clock(&mut z, 1076, 1076); assert!(c.p.pos[&t.mint].exit.is_none()); c.clock(&mut z, 1077, 1077); assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), Some("sw1-quiet")); close(&mut c, &t.mint, w, pid, 1078, 0);
    // BOTH's live gate meets the coin we hold: ours is sold at once
    let mut t = coin(&mut c, 12, 1080, 5.0, &[]); let (w, pid) = fill(&mut c, &mut z, &mut t, 1084); let l = c.launches.clone(); let lo = move |m: &Pk| l.get(m).cloned();
    for (live, x) in [(false, None), (true, Some("sw1-yield"))] { assert_eq!(c.p.x90_gate(SR1, &t.mint, 1084, t.v, live, &lo, &|_| false).unwrap_err().0, "blocked_position"); c.clock(&mut z, 1084, 1084); assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), x); }
    close(&mut c, &t.mint, w, pid, 1086, 0);
    // a missing landing: the tries die, nothing is held, the coin-slot is over; the fee of each failed one is counted
    let t = coin(&mut c, 13, 1100, 5.0, &[]); let w = arm(&mut c, &mut z, &t, 1104); for _ in 0..3 { assert!(c.p.x90_failed(w, 8_150)); } c.clock(&mut z, 1104, 1109); assert!(c.p.pos.is_empty() && c.p.armed.is_empty() && c.p.sw1.lv.caps.as_ref().unwrap().fees == 24_450);
    // RA wants the coin we hold: sold at once ("ra"), or not ("own")
    for (tag, y) in [("ya", true), ("yo", false)] {
        let mut c = live(tag, if y { "" } else { r#""sw1_yield": "own""# }); let mut z = c.token(90, 1000, &[]);
        let mut t = c.token(1, 1000, &[(G, 8.0)]); let e = t.buy_tok(H, pct(7.0)); tb(&mut c, 1000, 50, e, HA, pct(7.0));
        give(&mut c, &mut z, 1003, vec![with(pick(&t, 1004), |p| { p.real = Some((HA, pct(7.0))); p.set.quiet = 5; })]); let w = c.p.armed[&t.mint]; let sig = c.attempt(w, t.mint, 1003);
        let e = t.sell_tok(H, pct(7.0)); tb(&mut c, 1004, 5, e, HA, 0); c.fill(&mut t, sig, 1004, 9, 480_000_000);
        for s in 1005..=1006 { let e = t.buy([0x2E; 32], 1_000_000); c.tx(s, 5, vec![e], vec![]); } assert!(c.p.pos[&t.mint].exit.is_none());
        let e = t.buy([0x2E; 32], 1_000_000); c.tx(1007, 5, vec![e], vec![]); assert_eq!((c.p.pos[&t.mint].exit.map(|x| x.0), c.p.sw1.lv.n.yields), (y.then_some("sw1-yield"), y as u64));
        done(tag);
    }
    done("mean");
}

/// a try whose fill only a status read or a read of our account finds; leftovers of another arm are not ours
#[test]
fn dip112_a_fill_only_a_read_found() {
    let _acct = acct_lock();
    let mut c = live("read", r#""sw1_loss": "off""#); let mut z = c.token(90, 1000, &[]);
    let t = coin(&mut c, 1, 1000, 5.0, &[]); let w = arm(&mut c, &mut z, &t, 1004); let _ = c.attempt(w, t.mint, 1003); c.p.x90.arms[SW1].live.get_mut(&w).unwrap().sent = 1;
    assert_eq!(c.p.sw1_lv_whose(&t.mint), w);
    c.p.wins.get_mut(&w).unwrap().id += 1; assert_eq!(c.p.sw1_lv_whose(&t.mint), 0); c.p.wins.get_mut(&w).unwrap().id -= 1;
    c.clock(&mut z, 1005, 1009);
    assert_eq!((c.p.sw1_lv_whose(&t.mint), c.p.sl1_lv_whose(&t.mint), c.p.sl2_lv_whose(&t.mint)), (w, 0, 0));
    c.p.sw1_lv_read(w); assert_eq!(c.p.sw1.lv.caps.as_ref().unwrap().fills, 1); c.p.sw1_lv_fill(w); assert_eq!(c.p.sw1.lv.caps.as_ref().unwrap().fills, 1, "the feed's copy is not a second one");
    let t2 = coin(&mut c, 2, 1010, 5.0, &[]); let w2 = arm(&mut c, &mut z, &t2, 1014); c.p.x90.arms[SW1].live.get_mut(&w2).unwrap().sent = 1; c.p.disarm(w2, "superseded"); assert_eq!(c.p.sw1_lv_whose(&t2.mint), 0);
    done("read");
}

/// its thread dies while it is live and holds a coin: SWEEP back to log for good, its tries end, the coin is sold; SELLER goes on
#[test]
fn dip112_its_thread_dies_while_it_holds() {
    let _acct = acct_lock();
    let mut c = live("die", ""); sl1_live(&mut c); let mut z = c.token(90, 1000, &[]); let mut t = coin(&mut c, 1, 1000, 5.0, &[]); let (w, pid) = fill(&mut c, &mut z, &mut t, 1004);
    c.p.sw1.sh.dead.store(true, Ordering::Release); c.p.sw1_tick(); c.drain(); assert!(c.p.sw1.mode == M3::Log && c.p.sw1.dead && c.p.sw1.tap.is_none() && c.p.sl1.mode == M3::Live);
    c.clock(&mut z, 1005, 1006); assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), Some("sw1-quiet")); close(&mut c, &t.mint, w, pid, 1007, 0);
    key(&mut c, r#""sw1": "log""#); key(&mut c, r#""sw1": "live""#); assert!(c.p.sw1.mode == M3::Log && err(&c).contains("its thread died"), "{}", err(&c));
    done("die");
}

// ---------------------------------------------------------------------------------------------------------------- what stops the run stops it
/// by `dip112_the_run_stops_it` alone, in a process of its own (the engine's stop is one flag a process)
#[test]
#[ignore]
fn dip112_run_stops_inner() {
    let _acct = acct_lock();
    let try_ = |c: &mut Ctx, z: &mut Tk, k: u8, s: u64| -> std::result::Result<u64, String> { let t = coin(c, k, s, 5.0, &[]); give(c, z, s + 3, vec![pick(&t, s + 4)]); c.p.armed.get(&t.mint).copied().ok_or_else(|| skip(c, &t.mint)) };
    const NONE: &str = r#""sw1_buys": "off", "sw1_fees": "off", "sw1_loss": "off""#;
    // the flag that the kill switch and the profit lock set (dipmode.rs; dip110's test shows both deciders set it)
    let mut c = live("st", NONE); let mut z = c.token(90, 990, &[]);
    assert!(try_(&mut c, &mut z, 1, 1000).is_ok()); c.clock(&mut z, 1004, 1009);
    DIP_NO_FIRE.store(true, Ordering::SeqCst); assert_eq!(send_gate(&c.p.sh, true, 490_000_000), Some("stopped")); let e = try_(&mut c, &mut z, 2, 1010).unwrap_err(); assert!(e.contains("stopped"), "{e}");
    DIP_NO_FIRE.store(false, Ordering::SeqCst);
    // the breaker, and the pause ahead of a window that is open already
    let mut c = live("br", NONE); let mut z = c.token(90, 990, &[]); let t = coin(&mut c, 1, 1000, 5.0, &[]); let w = arm(&mut c, &mut z, &t, 1004);
    c.p.sh.brk_until.store(u64::MAX, Ordering::SeqCst); assert_eq!(send_gate(&c.p.sh, true, 490_000_000), Some("paused_breaker"));
    give(&mut c, &mut z, 1004, vec![pick(&t, 1005)]); assert_eq!((skip(&c, &t.mint).as_str(), c.p.wins[&w].en_slot), ("breaker", 1005));
    c.clock(&mut z, 1005, 1009); let e = try_(&mut c, &mut z, 2, 1010).unwrap_err(); assert!(e.contains("breaker"), "{e}");
    c.p.sh.brk_until.store(0, Ordering::SeqCst); assert!(try_(&mut c, &mut z, 3, 1020).is_ok());
    // the run's own fee budget (0.1 in these flags): SWEEP's failed tries are the wallet's
    c.p.test_fee(1_800_000_000 * S, 100_000_000); assert_eq!(send_gate(&c.p.sh, true, 490_000_000), Some("paused_fee_budget"));
    println!("dip112 inner: all of it ran");
}
#[test]
fn dip112_the_run_stops_it() {
    let o = std::process::Command::new(std::env::current_exe().unwrap()).args(["--ignored", "--nocapture", "--test-threads", "1", "dip112_run_stops_inner"]).output().unwrap();
    let t = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(o.status.success() && t.contains("dip112 inner: all of it ran") && t.contains("1 passed"), "{}", &t[t.len().saturating_sub(4000)..]);
}

// ---------------------------------------------------------------------------------------------------------------- the sender thread (dry)
const IDW: u8 = SW1 as u8 + 2;
const ID1: u8 = SL1 as u8 + 2;
fn locks() -> (std::sync::MutexGuard<'static, ()>, std::sync::MutexGuard<'static, ()>) { (crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner()), acct_lock()) }
fn shot(slot: u64, ms: u64, gap: u64, n: u32) -> Shot { Shot { slot, min_out: 7_000_000_000 + slot, acct: HA, b: 25_050_000_000_001, lim: 3.1e-8, t0: arbx::fast::mono_ns() + ms * 1_000_000, gap: gap * 1_000_000, n, sent: 0, stop: None, dl: 0 } }
fn win_of(t: &mut t94::Th, id: u64, slot: u64, arm: u8) -> (SWin, Arc<Wn>) {
    let mut w = t.win(id, arm, slot, true); w.spend = 490_000_000;
    let x = Arc::new(Wn { shots: Shots::default(), g: guard(ps84_guardcfg::program(), None), out: AtomicU64::new(0) });
    if arm == IDW { t.p.sh.f47.sw1.put(id, x.clone()); } else { t.p.sh.f47.sl1.put(id, x.clone()); }
    (w, x)
}
fn wide() -> Cfg { let mut c = t94::cfg_of(&[]); c.path_max_per_sec = 400; c.max_per_sec = 1200; c }
const PLAN: &str = r#"{"name": "w2", "arms": {"sw1": {"when": "all", "bam": {"tries": 20, "prices": [{"cu_price": 60000, "n": 20}], "lanes": ["flashblock-ps", "speedlanding-ps"]}},
    "sl1": {"when": "all", "bam": {"tries": 12, "prices": [{"cu_price": 70000, "n": 12}]}, "harmonic": {"tries": 10, "prices": [{"cu_price": 80000, "n": 10}]}}}}"#;

/// the plan's cells ("sw1", else SELLER's), THE KEY FOR FEWER TRIES A COIN-SLOT, GIVE WAY, the blocklist's switch; good for S + 1; a window without its part sends nothing
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip112_sender_plan_tries_give_way_and_blocklist() {
    let _g = locks();
    const Z: u64 = 1_300_000;
    t94::book(Z);
    let mut t = t94::Th::new(wide(), [None; 3]).await;
    let sh = t.sh(); let k = &sh.f47.sww.k;
    k.max_tries.store(20, Ordering::Relaxed); k.give_way.store(GW_TRUE, Ordering::Relaxed);
    let p = t94::plan(PLAN); t94::put(&sh, Some(t94::state(true, ps94_sp1::Ab::Off, &p, None)));
    let mut id = 13_000_000u64;
    let mut go = |t: &mut t94::Th, c: usize, beside: Option<u8>| -> (Vec<serde_json::Value>, usize) {
        id += 10; let slot = t94::at(Z, c, 10 + (id / 10) % 80);
        if let Some(a) = beside { let w = t.win(id + 5, a, slot, true); t.push(w); }
        let (w, x) = win_of(t, id, slot, IDW); assert!(x.shots.put(Shot { dl: 1, ..shot(slot + 1, 5, 12, 8) })); sh.slot.store(slot, Ordering::Relaxed); t.push(w); t.run(150);
        x.shots.close(); let v = t.tries(id); let o = t.tries(id + 5).len(); sh.wins.lock().unwrap().retain(|q| q.id != id && q.id != id + 5); t.run(3); x90::del(id); (v, o)
    };
    let pr = |v: &[serde_json::Value]| { let mut p = t94::prices(v); p.dedup(); (v.len(), p) };
    let (v, _) = go(&mut t, 0, None); assert_eq!(pr(&v), (20, vec![60_000]), "the cell sw1: {:?}", sh.f47.sw1.skips.lock().unwrap());
    assert!(v.iter().all(|r| r["kind"] == "sw1" && r["sw1"]["of"].as_u64() == Some(20) && r.get("sl1").is_none() && r.get("sl2").is_none() && r["deadline"].as_u64() == r["sw1"]["for"].as_u64().map(|s| s + 1) && r["path"] != "astralane-ps"), "{}", v[0]);
    assert_eq!(pr(&go(&mut t, 1, None).0), (10, vec![80_000]), "no cell sw1 for this leader: sl1's");
    let (v, _) = go(&mut t, 2, None); assert_eq!((v.len(), v[0].get("sp1").and_then(|x| x.get("cell")).is_some()), (8, false), "neither: today's number");
    k.cell.store(1, Ordering::Relaxed); assert_eq!(pr(&go(&mut t, 0, None).0), (12, vec![70_000]), "\"sw1_plan_cell\": \"sl1\"");
    k.cell.store(2, Ordering::Relaxed); assert_eq!(go(&mut t, 0, None).0.len(), 8, "\"off\": today's"); k.cell.store(0, Ordering::Relaxed);
    for n in [17u32, 5, 1] { k.max_tries.store(n, Ordering::Relaxed); assert_eq!(go(&mut t, 0, None).0.len(), n as usize, "never more than sw1_tries, whatever the plan says"); } k.max_tries.store(20, Ordering::Relaxed);
    // GIVE WAY: T2, RA, BOTH armed beside it: 8 tries; with a number at most so many of any slot; 0: the slot is theirs; off: all
    for (i, a) in [0u8, 1, 3].into_iter().enumerate() { assert_eq!(go(&mut t, 0, Some(a)).0.len(), 8, "arm {a}"); assert_eq!(k.gave_way.load(Ordering::Relaxed), i as u64 + 1); }
    k.give_way.store(3, Ordering::Relaxed); assert_eq!((go(&mut t, 0, Some(0)).0.len(), go(&mut t, 2, None).0.len()), (3, 8)); k.give_way.store(0, Ordering::Relaxed); assert_eq!(go(&mut t, 0, Some(0)).0.len(), 0);
    k.give_way.store(GW_FALSE, Ordering::Relaxed); assert_eq!(go(&mut t, 0, Some(0)).0.len(), 20); k.give_way.store(GW_TRUE, Ordering::Relaxed);
    // THE BLOCKLIST: a mark on the window withholds every try ("live"), or is counted ("log")
    sh.bl_send_live.store(true, Ordering::Relaxed);
    for (log, n) in [(false, 0usize), (true, 20)] {
        k.bl_log.store(log, Ordering::Relaxed); k.bl_would.store(0, Ordering::Relaxed); sh.f47.sw1.skips.lock().unwrap().clear();
        id += 10; let slot = t94::at(Z, 0, 97 + log as u64); let (mut w, x) = win_of(&mut t, id, slot, IDW); w.blk = Some((G, 4.0)); assert!(x.shots.put(shot(slot + 1, 1, 8, 8))); sh.slot.store(slot, Ordering::Relaxed); t.push(w); t.run(110);
        assert_eq!((t.tries(id).len(), k.bl_would.load(Ordering::Relaxed), sh.f47.sw1.skips.lock().unwrap().get("blocklist_withheld").copied().unwrap_or(0)), (n, n as u64, 20 - n as u64)); x.shots.close(); sh.wins.lock().unwrap().clear(); t.run(3); x90::del(id);
    }
    sh.bl_send_live.store(false, Ordering::Relaxed); k.bl_log.store(false, Ordering::Relaxed);
    id += 10; let bare = id; let q = t.win(bare, IDW, t94::at(Z, 0, 99), true); t.push(q); t.run(60); assert!(t.tries(bare).is_empty() && sh.f47.sw1.skips.lock().unwrap().get("sw1_no_part").is_some_and(|n| *n > 0), "{:?}", sh.f47.sw1.skips.lock().unwrap()); sh.wins.lock().unwrap().clear(); x90::del(bare);
    assert_eq!((sh.f47.sl1.dry.load(Ordering::Relaxed), sh.f47.sl2.dry.load(Ordering::Relaxed)), (0, 0), "nobody else's counts");
    t94::put(&sh, None); t.end(); lat::test_book(0, None);
}
/// SELLER'S TRIES COME FIRST in a pass where both are due, and T2's, RA's and SELLER's windows send the same tries with and without SWEEP beside them
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip112_sender_the_others_are_the_same() {
    let _g = locks();
    const Z: u64 = 1_310_000;
    t94::book(Z);
    let mut n = Vec::new();
    for with in [false, true] {
        let mut t = t94::Th::new(wide(), [None; 3]).await; let sh = t.sh(); sh.f47.sww.k.max_tries.store(48, Ordering::Relaxed); sh.f47.sww.k.give_way.store(GW_TRUE, Ordering::Relaxed);
        let slot = t94::at(Z, 0, 10); let b = 13_100_000u64;
        sh.slot.store(slot, Ordering::Relaxed); t.run(5);
        for (id, arm) in [(b + 1, 0u8), (b + 2, 1)] { let w = t.win(id, arm, slot, true); t.push(w); }
        let (w1, x1) = win_of(&mut t, b + 10, slot, ID1); assert!(x1.shots.put(shot(slot + 1, 20, 12, 8)));
        let (w2, x2) = win_of(&mut t, b + 20, slot, IDW); if with { assert!(x2.shots.put(shot(slot + 1, 20, 4, 26))); }
        if with { t.push(w2); } t.push(w1); sh.slot.store(slot, Ordering::Relaxed);
        t.run(120); sh.slot.store(slot + 1, Ordering::Relaxed); t.run(60);
        let v1 = t.tries(b + 10); let v2 = t.tries(b + 20); assert_eq!((v1.len(), v2.len()), (8, if with { 8 } else { 0 }), "{:?}", sh.f47.sw1.skips.lock().unwrap());
        if with { for i in 0..8 { assert!(v1[i]["t"].as_u64() < v2[i]["t"].as_u64(), "try {i}: SELLER's is built first"); } }
        n.push(([b + 1, b + 2].map(|w| t.tries(w).iter().map(|r| (r["kind"].clone(), r["cu_price"].clone(), r["tip"].clone(), r["min_out"].clone(), r["deadline"].as_u64().unwrap() - r["slot"].as_u64().unwrap(), r["n"].clone())).collect::<Vec<_>>()), v1.iter().map(|r| (r["min_out"].clone(), r["cu_price"].clone(), r["deadline"].clone(), r["sl1"]["b"].clone())).collect::<Vec<_>>()));
        for i in [b + 10, b + 20] { x90::del(i); } t.end();
    }
    let (a, b) = (&n[0], &n[1]); assert_eq!(a.1, b.1, "SELLER's eight");
    for i in 0..2 {
        let by = |v: &[(serde_json::Value, serde_json::Value, serde_json::Value, serde_json::Value, u64, serde_json::Value)]| v.iter().map(|x| (x.5.to_string(), (x.0.clone(), x.1.clone(), x.2.clone(), x.3.clone(), x.4))).collect::<std::collections::BTreeMap<_, _>>();
        let (x, y) = (by(&a.0[i]), by(&b.0[i])); let both = x.keys().filter(|k| y.contains_key(*k)).count();
        assert!(both >= 2 && a.0[i].len() > 5 && a.0[i].len().abs_diff(b.0[i].len()) <= 2 && x.iter().all(|(k, v)| y.get(k).is_none_or(|z| z == v)), "{:?} and {:?}", a.0[i], b.0[i]);
    }
    lat::test_book(0, None);
}
/// the last look in the sender's own function, for its jobs: nothing leaves without the check on his balance, behind his sale, or for a slot that is over; the counts are its own
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip112_the_last_look() {
    let _g = locks();
    const Z: u64 = 1_320_000;
    t94::book(Z);
    let mut t = t94::Th::new(t94::cfg_of(&[]), [None; 3]).await; let sh = t.sh();
    std::env::set_var("ARB_TEST_DIP94_KEY", "t94-not-a-key");
    let pc: arbx::config::SendPath = toml::from_str("name = \"flashblock-ps\"\nkind = \"flash-block\"\nurl = \"https://127.0.0.1:1/\"\ntoken_env = \"ARB_TEST_DIP94_KEY\"\ntip_lamports = 1000000\n").unwrap();
    let (paths, _) = send::Paths::new(&[pc], send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default(); routes.insert("default".into(), vec![RouteP { path: paths.list[0].clone(), fast: None, bucket: send::TokenBucket::new(400.0, 100) }]);
    let sk = SigningKey::from_bytes(&[0x63; 32]);
    let mut sc = SCfg { cfg: t.cfg.clone(), user: sk.verifying_key().to_bytes(), key: sk, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    let slot = t94::at(Z, 0, 10); let mut id = 13_200_000u64;
    let mut go = |spoil: &dyn Fn(&Wn, &mut Shot)| {
        id += 1; sh.slot.store(slot, Ordering::Relaxed); sh.f47.sw1.skips.lock().unwrap().clear(); let (w, x) = win_of(&mut t, id, slot, IDW); let s = shot(slot + 1, 0, 1, 8); assert!(x.shots.put(s));
        let mut j = Job { w, x, s: Shot { sent: 1, ..s }, arm: SW1 }; spoil(&j.x, &mut j.s);
        let ((out, orx), (atx, _arx)) = (crossbeam_channel::unbounded(), crossbeam_channel::unbounded()); let (mut q, mut global) = (vec![j], send::TokenBucket::new(400.0, 100));
        send_pass(&sh, &mut Default::default(), &mut sc, &mut global, &out, &atx, &mut q, None, &FxHashMap::default(), &mut Vec::new(), &mut Vec::new(), &mut FxHashMap::default()); x90::del(id);
        (orx.try_iter().filter_map(pslive::Out::rec).filter(|r| r["ev"] == "presend_attempt").count(), sh.f47.sw1.skips.lock().unwrap().iter().map(|(k, v)| (*k, *v)).collect::<Vec<_>>())
    };
    assert_eq!(go(&|_, _| {}), (1, vec![]));
    assert_eq!(go(&|x, _| x.shots.close()), (0, vec![("sw1_ended", 1)]));
    assert_eq!(go(&|x, _| assert_eq!(x.shots.sale(&HA, slot + 1), 1)), (0, vec![("sw1_sale_seen", 1)]));
    assert_eq!(go(&|x, _| assert_eq!(x.shots.sale_next(&HA, slot), 1)), (0, vec![("sw1_sale_seen", 1)]), "he sold in the slot before");
    assert_eq!(go(&|x, _| assert_eq!(x.shots.sale_next(&HA, slot + 1), 0)), (1, vec![]), "(a small sale in the slot itself is no reason)");
    assert_eq!(go(&|_, s| s.b = 0), (0, vec![("sw1_no_check", 1)]), "nothing leaves without the check on his balance");
    let s2 = sh.clone(); assert_eq!(go(&move |_, _| s2.slot.store(slot + 2, Ordering::Relaxed)), (0, vec![("sw1_slot_over", 1)]));
    assert_eq!((sh.f47.sw1.dry.load(Ordering::Relaxed), sh.f47.sl1.dry.load(Ordering::Relaxed), sh.f47.sl2.dry.load(Ordering::Relaxed)), (2, 0, 0), "SELLER's counts are its own");
    t.end(); lat::test_book(0, None);
}
