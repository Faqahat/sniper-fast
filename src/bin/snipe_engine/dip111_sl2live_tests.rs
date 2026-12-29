// =====================================================================================================================
// dip111 engine tests: SELLER2's SENDING PART (ps112_sl2live.rs). Its scores and its log: dip111_sl2_tests.rs; the sender's function itself is SELLER's (dip102_sl1live_tests.rs)
//  * the fifth entry of ps90_x.rs's tables; "live" needs its money, a running log, the files, the coins of 300 slots: it waits for the last two and goes live by itself
//  * a pick: its own limit, size and share in the shot; every reason for no try; which of them let the next offer in
//  * WHO GOES FIRST: T2, RA, BOTH, SELLER end its window; SELLER never waits for it; a gate that only logs passes over it
//  * a fill: its caps file, its exit, SELLER's caps untouched; a restart
//  * THE HOT SWITCHES: every key in both directions, with nothing open, while its tries go out and while a coin is held
//  * what stops the run stops it; the blocklist on live and on log
//  * THE SENDER THREAD: the plan's cells "sl2" / "sl1", the top on tries, GIVE WAY, SELLER's tries before its own, the other windows' tries the same with and without it
// =====================================================================================================================
use arbx::seller::two::load::{GW_FALSE, GW_TRUE};
use super::super::ps101_sl1live::{send_pass, Job};
use super::super::ps111_sl2::{ctl_parse as ctl2, Keys2};
use super::super::ps90_x::{KINDS, NAMES, SL1, SR1, TAGS};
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

fn caps_file(tag: &str) -> String { std::env::temp_dir().join(format!("dip111_{}_{tag}.sl2caps", std::process::id())).display().to_string() }
fn ctx(tag: &str) -> Ctx {
    let mut c = Ctx::new(&format!("d111{tag}"), &FLAGS);
    c.p.d43_start();
    c.p.cx68.live = ps68_cx::LiveSt::Live;
    let f = caps_file(tag);
    let _ = std::fs::remove_file(&f); let _ = std::fs::remove_file(format!("{f}.1"));
    c.p.sl2.lv.caps_path = Some(f.clone()); c.p.sl1.lv.caps_path = Some(format!("{f}.1"));
    c
}
fn raw(c: &mut Ctx, j: &str) { let k = c.p.sl2.k.clone(); c.p.sl2_apply(ctl2(format!("{{{j}}}").as_bytes(), &k, S), "t"); c.drain(); }
/// the keys with the three of money where the test names none
fn key(c: &mut Ctx, j: &str) { let m: String = [("sl2_size", "0.49"), ("sl2_loss_cap", "0.9"), ("sl2_fee_cap", "0.3")].iter().filter(|(k, _)| !j.contains(&format!("{k}\""))).map(|(k, v)| format!(", \"{k}\": {v}")).collect(); raw(c, &format!("{j}{m}")) }
/// (the arm's thread is parked in a test: its files are "loaded", the coins seen)
fn ready(c: &mut Ctx) { let s = &c.p.sl2.sh; s.ready.store(true, Ordering::Release); s.warm.store(500, Ordering::Release); s.closed.store(900, Ordering::Release); }
fn live(tag: &str, more: &str) -> Ctx {
    let mut c = ctx(tag);
    go_live(&mut c, more);
    c
}
fn go_live(c: &mut Ctx, more: &str) {
    let m = if more.is_empty() { String::new() } else { format!(", {more}") };
    key(c, &format!(r#""sl2": "log"{m}"#)); ready(c);
    key(c, &format!(r#""sl2": "live"{m}"#));
    assert!(c.p.sl2.mode == M3::Live && c.p.sl2.lv.on && c.p.x90.arms[SL2].mode == M3::Live, "{:?} {:?}", c.p.sl2.lv.said, c.lines);
}
fn sl1_live(c: &mut Ctx, more: &str) {
    let m = if more.is_empty() { String::new() } else { format!(", {more}") };
    for w in ["log", "live"] { let j = format!(r#"{{"sl1": "{w}", "sl1_size": 0.25, "sl1_loss_cap": 0.5, "sl1_fee_cap": 0.3{m}}}"#); let k = c.p.sl1.k.clone(); c.p.sl1_apply(super::super::ps100_sl1::ctl_parse(j.as_bytes(), &k, S), "t"); }
    c.drain(); assert_eq!(c.p.sl1.mode, M3::Live);
}
fn tb(c: &mut Ctx, slot: u64, idx: u64, e: arbx::dip::TradeEvent, acct: Pk, bal: u64) {
    let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x03; sig[17..49].copy_from_slice(&e.mint);
    arbx::feeds::tbal_note(&sig, vec![TokBal { mint: e.mint, owner: e.user, acct, amount: bal }]);
    c.tx_sig(slot, idx, sig, e.user, vec![e], vec![]);
}
fn coin(c: &mut Ctx, k: u8, s0: u64, p: f64, more: &[(Pk, f64)]) -> Tk { let mut t = c.token(k, s0, more); let e = t.buy_tok(H, pct(p)); tb(c, s0, 50, e, HA, pct(p)); t }
fn pick(t: &Tk, slot: u64) -> Pick2 {
    Pick2 { mint: t.mint, slot: slot as u32, holder: 1, holder_pk: H, own: false, sc: 0.02, score: 0.02, p: 0.3, money: 0.04, limit: 0.10, size: 0.49, share: 0.99, v: t.v as f64, age: 40, xd: 0.2, bag: pct(5.0) as f64, real: Some((HA, pct(5.0))), broken: false, late: false, lead: 0, no: None, x: None, hash: 0xAB }
}
fn pick1(t: &Tk, slot: u64) -> Pick { Pick { mint: t.mint, slot, holder: H, acct: HA, bal: pct(5.0), v: t.v as f64, ev: (3e-4, 2e-4), t_slot: now_ns() } }
fn put(c: &Ctx, v: Vec<Pick2>) { c.p.sl2.sh.n_picks.store(1, Ordering::Release); *c.p.sl2.sh.picks.lock().unwrap() = vec![(v, now_ns())]; }
/// the offers of a slot, best first; the next tx of another coin (in slot `s`, where our clock is) brings them to the loop
fn give(c: &mut Ctx, z: &mut Tk, s: u64, v: Vec<Pick2>) { put(c, v); c.clock(z, s, s); }
fn give1(c: &mut Ctx, z: &mut Tk, s: u64, v: Vec<Pick>) { c.p.sl1.sh.n_picks.store(v.len(), Ordering::Release); *c.p.sl1.sh.picks.lock().unwrap() = v; c.clock(z, s, s); }
fn skip(c: &Ctx, m: &Pk) -> String { let r = c.last("sl2_skip", m); format!("{}{}", r["why"].as_str().unwrap_or("-"), r["by"].as_str().map_or(String::new(), |d| format!(":{d}"))) }
fn why(c: &Ctx, w: u64) -> String { c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == w).map(|r| r["why"].as_str().unwrap_or("").to_string()).unwrap_or_default() }
fn shots(c: &Ctx, w: u64) -> Arc<Wn> { c.p.sh.f47.sl2.get(w).expect("the sender's part") }
fn err(c: &Ctx) -> String { c.ev("presend_live_ledger_mode").into_iter().rev().find(|r| r["ok"] == false).map(|r| r["err"].as_str().unwrap().to_string()).unwrap_or_default() }
fn arm(c: &mut Ctx, z: &mut Tk, t: &Tk, s: u64) -> u64 { give(c, z, s - 1, vec![pick(t, s)]); let w = *c.p.armed.get(&t.mint).unwrap_or_else(|| panic!("{} {:?}", skip(c, &t.mint), c.lines.last())); assert_eq!(c.p.x90_arm_of(w), Some(SL2)); w }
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
    c.p.sl2_tick(); c.drain();
}
fn done(tag: &str) { let f = caps_file(tag); let _ = std::fs::remove_file(format!("{f}.1")); let _ = std::fs::remove_file(f); }
fn acct_lock() -> std::sync::MutexGuard<'static, ()> { ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()) }

#[test]
fn dip111_the_fifth_arm() {
    assert_eq!((SL2, KINDS.len(), KINDS[SL2], NAMES[SL2], TAGS[SL2]), (4, 8, "sl2", "SELLER2", " [sl2]"));
    let x = x90::X90::default();
    assert_eq!((&x.arms[SL2].k, x.arms[SL2].mode, x.any), (&x.arms[SL1].k, M3::Off, false));
    let a = p94::arms(); assert_eq!((a.len(), a[6].name, a[6].pass, p94::arm_name(6)), (8, "sl2", false, "sl2"));
    // the shared pieces' words, in our name
    for w in ["sl1_max_fills", "sl1_fee_cap", "sl1_loss_cap", "sl1_slot_over", "sl1_no_check", "sl1_busy", "sl1_ended", "sl1_sale_seen", "sl1_reserve_lane", "sl1_reserve_global"] { assert_eq!(ren(w), w.replace("sl1", "sl2")); }
    assert_eq!(ren("stopped"), "stopped");
}

/// what a "live" asks for; it waits for the files and the coins of 300 slots and goes live by itself
#[test]
fn dip111_live_needs_and_the_wait() {
    let _acct = acct_lock();
    let mut c = ctx("need");
    // each of the money keys missing, alone and together
    const Q: [&str; 3] = [r#""sl2_size": 0.2"#, r#""sl2_loss_cap": 0.5"#, r#""sl2_fee_cap": 0.1"#];
    raw(&mut c, r#""sl2": "log""#); ready(&mut c);
    for m in 0..7usize {
        let j: Vec<&str> = std::iter::once(r#""sl2": "live""#).chain((0..3).filter(|i| m >> i & 1 == 1).map(|i| Q[i])).collect();
        raw(&mut c, r#""sl2": "log""#); raw(&mut c, &j.join(", "));
        let e = err(&c); assert!(c.p.sl2.mode == M3::Log && !c.p.sl2.lv.held && e.contains("written in the control file"), "{e}");
        for (i, k) in super::super::ps111_sl2::MONEY2.iter().enumerate() { assert_eq!(e.contains(k), m >> i & 1 == 0, "{e}"); }
    }
    assert!(!c.p.sl2.lv.run && c.p.sl2.lv.caps.is_none() && !std::path::Path::new(&caps_file("need")).exists() && c.p.x90.arms[SL2].mode == M3::Off, "nothing of the sending part ran");
    // said once; the words "table" and "off" are said too
    let n = c.recs.len(); raw(&mut c, &format!(r#""sl2": "live", {}, {}"#, Q[0], Q[1])); let n1 = c.recs.len(); raw(&mut c, &format!(r#""sl2": "live", {}, {}"#, Q[0], Q[1])); assert!(n1 > n && c.recs.len() == n1);
    raw(&mut c, r#""sl2": "live", "sl2_size": "table", "sl2_loss_cap": "off", "sl2_fee_cap": "off""#);
    assert_eq!((c.p.sl2.mode, c.p.x90.arms[SL2].k.size), (M3::Live, 490_000_000), "the table's sizes, under the upper bound");
    assert!(c.lines.iter().any(|l| l.contains("SELLER2 LIVE") && l.contains("size by the table") && l.contains("no fee cap / no loss cap")), "{:?}", c.lines.last());
    // a live at the first read, and from off: held, until the file says log
    for (tag, first) in [("h1", None), ("h2", Some("off"))] {
        let mut c = ctx(tag); if let Some(f) = first { key(&mut c, r#""sl2": "log""#); key(&mut c, &format!(r#""sl2": "{f}""#)); }
        key(&mut c, r#""sl2": "live""#); ready(&mut c); key(&mut c, r#""sl2": "live""#);
        assert!(c.p.sl2.mode == M3::Log && c.p.sl2.lv.held && err(&c).contains("HELD"), "{}", err(&c));
        for _ in 0..3 { c.p.sl2.lv.asked_at = None; c.p.sl2_tick(); } assert_eq!(c.p.sl2.mode, M3::Log, "never by itself");
        key(&mut c, r#""sl2": "log""#); key(&mut c, r#""sl2": "live""#); assert_eq!(c.p.sl2.mode, M3::Live);
        // a word that is no mode changes nothing
        key(&mut c, r#""sl2": "lve""#); assert!(c.p.sl2.mode == M3::Live && c.p.sl2.lv.on);
        done(tag);
    }
    // FILES NOT LOADED, then WARMING UP: it waits, says what for and how long, and goes live by itself
    let mut c = ctx("wait"); key(&mut c, r#""sl2": "log""#); key(&mut c, r#""sl2": "live""#);
    assert!(c.p.sl2.mode == M3::Log && !c.p.sl2.lv.held && err(&c).contains("not loaded yet"), "{}", err(&c));
    { let s = &c.p.sl2.sh; s.ready.store(true, Ordering::Release); s.warm.store(1_300, Ordering::Release); s.closed.store(1_100, Ordering::Release); }
    c.p.sl2.lv.asked_at = None; c.p.sl2_tick(); c.drain();
    assert!(c.p.sl2.mode == M3::Log && err(&c).contains("200 slots left"), "{}", err(&c));
    let n = c.recs.len(); c.p.sl2.sh.closed.store(1_250, Ordering::Release); c.p.sl2.lv.asked_at = None; c.p.sl2_tick(); c.drain(); assert_eq!(c.recs.len(), n, "said once");
    { let s = c.p.sl2.sh.state.lock().unwrap(); assert!(!s.live && s.held && s.why.as_ref().unwrap().contains("50 slots left"), "the status says how long: {:?}", s.why); }
    c.p.sl2.sh.closed.store(1_300, Ordering::Release); c.p.sl2.lv.asked_at = None; c.p.sl2_tick(); c.drain();
    assert_eq!((c.p.sl2.mode, c.p.sl2.lv.on), (M3::Live, true));
    let r = c.ev("presend_live_ledger_mode").pop().unwrap(); assert_eq!((r["ok"].as_bool(), r["dip111"]["sl2"].as_str(), r["was"]["dip111"]["sl2"].as_str()), (Some(true), Some("live"), Some("log")));
    // ... CROWDEXIT, the re-arm path, the balances, a damaged caps file
    let mut c = ctx("cx"); c.p.cx68.live = ps68_cx::LiveSt::No; key(&mut c, r#""sl2": "log""#); ready(&mut c); key(&mut c, r#""sl2": "live""#); assert!(c.p.sl2.mode == M3::Log && err(&c).contains("CROWDEXIT"));
    c.p.cx68.live = ps68_cx::LiveSt::Live; c.p.sl2.lv.asked_at = None; c.p.sl2_tick(); assert_eq!(c.p.sl2.mode, M3::Live, "it only waited");
    for (fl, w) in [(vec!["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"], "tbal"), (vec!["--presend-live-tbal", "on", "--presend-live-fam-log"], "rearm")] {
        let mut c = Ctx::new("d111f", &fl); c.p.d43_start(); c.p.cx68.live = ps68_cx::LiveSt::Live; key(&mut c, r#""sl2": "log""#); ready(&mut c); key(&mut c, r#""sl2": "live""#);
        assert!(c.p.sl2.mode == M3::Log && err(&c).contains(w), "{}", err(&c));
    }
    let mut c = ctx("dmg"); std::fs::write(caps_file("dmg"), "fills 3\n").unwrap(); key(&mut c, r#""sl2": "log""#); ready(&mut c); key(&mut c, r#""sl2": "live""#);
    assert!(c.p.sl2.mode == M3::Log && err(&c).contains("caps file"), "{}", err(&c));
    for t in ["need", "wait", "cx", "dmg"] { done(t); }
}

/// a pick becomes one window with the pick's own limit, size and share; the next slot joins it with another limit; it ends behind its last slot
#[test]
fn dip111_a_pick_its_window_and_its_end() {
    let _acct = acct_lock();
    let mut c = live("pick", "");
    let mut z = c.token(90, 1000, &[]);
    let t = coin(&mut c, 1, 1000, 5.0, &[]);
    c.clock(&mut z, 1001, 1002);
    let w = arm(&mut c, &mut z, &t, 1004);
    let g = shots(&c, w); let s = g.shots.last().unwrap();
    assert_eq!((s.slot, s.acct, s.b, s.n, s.sent, s.stop, s.dl), (1004, HA, (pct(5.0) as f64 * 0.99).floor() as u64, 8, 0, None, 0), "late tries are off");
    let lim = |l: f64, spend: u64| pl::limit_min_out(t.v, t.t, spend, arbx::presend::fee_rate(95, 30), l).unwrap().0;
    assert!(s.min_out.abs_diff(lim(0.10, 490_000_000)) <= 2 && s.min_out > lim(0.08, 490_000_000), "his limit is 10 %, not SELLER's 8");
    { let l = c.p.sh.wins.lock().unwrap(); let q = l.iter().find(|q| q.id == w).unwrap(); assert_eq!((q.spend, q.en_slot, q.rearm), (490_000_000, 1004, true)); }
    let a = c.ev("presend_live_arm").pop().unwrap();
    assert_eq!((a["kind"].as_str(), a["en_slot"].as_u64(), a["seller2"]["holder"].as_str(), a["seller2"]["limit"].as_f64(), a["seller2"]["share"].as_f64(), a["spend"].as_u64()), (Some("sl2"), Some(1004), Some(b58(&H).as_str()), Some(0.10), Some(0.99), Some(490_000_000)), "{a}");
    let q = c.last("sl2_slot", &t.mint); assert_eq!((q["slot"].as_u64(), q["w"].as_u64(), q["tries"].as_u64(), q["own"].as_bool(), q["size"].as_f64()), (Some(1004), Some(w), Some(8), Some(false), Some(0.49)));
    // (the arm's own values are its keys' again: the next window does not inherit this pick's)
    assert_eq!((c.p.x90.arms[SL2].k.size, c.p.x90.arms[SL2].k.limit), (490_000_000, 0.08));
    // the next coin-slot: the same window, the limit of its own pick
    give(&mut c, &mut z, 1004, vec![Pick2 { limit: 0.15, ..pick(&t, 1005) }]);
    let s = g.shots.last().unwrap();
    assert_eq!((c.p.armed[&t.mint], c.p.wins[&w].en_slot, s.slot, c.p.sl2.lv.n.slots, c.p.x90.arms[SL2].n.live_arms), (w, 1005, 1005, 2, 1));
    assert!(s.min_out.abs_diff(lim(0.15, 490_000_000)) <= 2);
    give(&mut c, &mut z, 1004, vec![pick(&t, 1005)]); assert_eq!((skip(&c, &t.mint).as_str(), c.p.sl2.lv.n.slots), ("window_over", 2));
    c.clock(&mut z, 1005, 1007);
    assert!(!c.p.armed.contains_key(&t.mint) && ["expired", "lapsed"].contains(&why(&c, w).as_str()), "{}", why(&c, w));
    assert!(g.shots.alive(1005).is_some() && c.p.sl2.lv.win.is_none() && c.p.sl2.lv.last == Some((t.mint, 1005)) && x90::get(w).is_none());
    // LATE TRIES (the key at 1): good for the slot behind it too
    key(&mut c, r#""sl2": "live", "sl2_deadline_slots": 1"#);
    let t2 = coin(&mut c, 2, 1010, 5.0, &[]); let w = arm(&mut c, &mut z, &t2, 1014); let s = shots(&c, w).shots.last().unwrap(); assert_eq!((s.dl, s.end(), c.p.wins[&w].en_slot), (1, 1015, 1015));
    let fin = c.p.finish(1100, None);
    assert_eq!((fin["dip111_seller2"]["live"]["slots"].as_u64(), fin["dip111_seller2"]["live"]["caps"]["fills"].as_u64()), (Some(3), Some(0)), "{}", fin["dip111_seller2"]);
    done("pick");
}

/// every reason for no try; a reason of the coin alone lets the next offer have the slot
#[test]
fn dip111_no_try_and_the_next_offer() {
    let _acct = acct_lock();
    let mut c = live("skip", "");
    let mut z = c.token(90, 1000, &[]);
    let t = coin(&mut c, 1, 1000, 5.0, &[]); let t2 = coin(&mut c, 2, 1000, 5.0, &[]);
    let sc = std::cell::Cell::new(1003u64);
    // (the first offer is spoiled, the second is a good one: does it get the slot?)
    let q = |c: &mut Ctx, z: &mut Tk, f: &dyn Fn(&mut Pick2)| { let s = sc.get(); let mut p = pick(&t, s + 1); f(&mut p); give(c, z, s, vec![p, pick(&t2, s + 1)]); let r = (skip(c, &t.mint), c.p.armed.contains_key(&t2.mint)); assert!(!c.p.armed.contains_key(&t.mint)); c.clock(z, s + 1, s + 4); sc.set(s + 4); r };
    let next = |w: &str| (w.to_string(), true);
    assert_eq!(q(&mut c, &mut z, &|p| p.slot -= 1), ("late".into(), false), "the slot is over for every offer");
    assert_eq!(q(&mut c, &mut z, &|p| p.real = None), next("no_balance"));
    assert_eq!(q(&mut c, &mut z, &|p| p.real = Some((HA, 1))), next("no_balance"));
    assert_eq!(q(&mut c, &mut z, &|p| p.real = Some((G, pct(5.0)))), next("account_moved"));
    assert_eq!(q(&mut c, &mut z, &|p| p.holder_pk = X), next("no_balance"));
    assert_eq!(q(&mut c, &mut z, &|p| p.real = Some((HA, pct(6.0)))), next("sale_seen"));
    assert_eq!(q(&mut c, &mut z, &|p| p.v = f64::NAN), next("untradeable"));
    assert_eq!(q(&mut c, &mut z, &|p| p.v = 101e9), next("untradeable"));
    assert_eq!(q(&mut c, &mut z, &|p| p.v = START_MAX), next("near_end"));
    // SELLER's own pick, SELLER not live and "sl2_own": "leave": not bought, the next offer may; "take": ours to buy
    assert_eq!(q(&mut c, &mut z, &|p| p.own = true), next("sellers_pick_not_bought"));
    // a coin we sold a moment ago
    c.p.sl2.lv.sold.push_back((t.mint, sc.get())); assert_eq!(q(&mut c, &mut z, &|_| {}), next("just_sold")); c.p.sl2.lv.sold.clear();
    // warming up again (a new model asked for more slots): no slot before it
    c.p.sl2.sh.warm.store(9_000, Ordering::Release); assert_eq!(q(&mut c, &mut z, &|_| {}), ("warming_up".into(), false)); ready(&mut c);
    // the room under the caps: for every coin the same
    c.p.sl2.lv.caps.as_mut().unwrap().realized = -(900 - 480) * M; assert_eq!(q(&mut c, &mut z, &|_| {}), ("caps".into(), false));
    // (and with it the arm is back at log, held; the test goes on with an earlier state of the caps)
    c.p.sl2_tick(); assert_eq!((c.p.sl2.mode, c.p.sl2.lv.held), (M3::Log, true)); c.p.sl2.lv.caps.as_mut().unwrap().realized = 0; go_live(&mut c, "");
    c.p.sh.pause_pos.store(true, Ordering::Relaxed); assert_eq!(q(&mut c, &mut z, &|_| {}), ("position_open".into(), false)); c.p.sh.pause_pos.store(false, Ordering::Relaxed);
    c.p.sl2.lv.last = Some((t2.mint, sc.get() + 1)); assert_eq!(q(&mut c, &mut z, &|_| {}), next("other_coin_in_flight"), "our tries on the second coin can still land: not on the first");
    // the blocklist: a listed holder is not tried on "live", counted on "log"
    let f = std::env::temp_dir().join(format!("dip111_{}_bl.json", std::process::id()));
    std::fs::write(&f, serde_json::to_vec(&serde_json::json!({"version": 1, "wallets": [{"w": b58(&H), "why": "test"}]})).unwrap()).unwrap(); c.p.bl = Some(psblock::Blocklist::load(f.to_str().unwrap()).unwrap());
    assert_eq!(q(&mut c, &mut z, &|_| {}), ("blocklist:holder".into(), false), "he holds the second coin too"); assert_eq!(c.p.sl2.lv.n.bl_would, 0);
    key(&mut c, r#""sl2": "live", "sl2_blocklist": "log""#); let s = sc.get(); give(&mut c, &mut z, s, vec![pick(&t, s + 1)]); assert!(c.p.armed.contains_key(&t.mint) && c.p.sl2.lv.n.bl_would == 1);
    c.p.bl = None; std::fs::remove_file(f).unwrap(); key(&mut c, r#""sl2": "live""#); c.clock(&mut z, s + 1, s + 4);
    let s = s + 4;
    // two good ones: the better one alone (nothing is said of the other), and the other coin's window keeps the first out
    let n = c.ev("sl2_skip").len();
    give(&mut c, &mut z, s, vec![pick(&t2, s + 1), pick(&t, s + 1)]); assert!(c.p.armed.contains_key(&t2.mint) && !c.p.armed.contains_key(&t.mint) && c.ev("sl2_skip").len() == n);
    give(&mut c, &mut z, s, vec![pick(&t, s + 2)]); assert_eq!(skip(&c, &t.mint), "other_coin");
    c.clock(&mut z, s + 1, s + 4); let s = s + 4;
    key(&mut c, r#""sl2": "live", "sl2_own": "take""#);
    give(&mut c, &mut z, s, vec![Pick2 { own: true, limit: 0.08, share: 0.501, ..pick(&t, s + 1) }]); let w = c.p.armed[&t.mint];
    let x = shots(&c, w).shots.last().unwrap(); assert_eq!((c.p.x90_arm_of(w), x.b), (Some(SL2), (pct(5.0) as f64 * 0.501) as u64), "with SELLER's own settings");
    // the run stops
    c.p.stop("test_stop"); c.drain();
    let t4 = coin(&mut c, 4, s + 9, 5.0, &[]); c.clock(&mut z, s + 9, s + 11); give(&mut c, &mut z, s + 11, vec![pick(&t4, s + 12)]); assert_eq!(skip(&c, &t4.mint), "stopped");
    done("skip");
}

/// T2, RA, BOTH and SELLER come first
#[test]
fn dip111_who_goes_first() {
    let _acct = acct_lock();
    let mut c = live("prio", "");
    let mut z = c.token(90, 1000, &[]);
    // T2 arms on the coin: ours ends there; a T2 window's coin is never ours
    let mut t1 = coin(&mut c, 1, 1000, 5.0, &[(G, 3.0)]);
    let w1 = arm(&mut c, &mut z, &t1, 1004); let g1 = shots(&c, w1);
    let e = t1.buy_tok(X, pct(6.0)); c.tx(1003, 905, vec![e], vec![]);
    let wt = c.p.armed[&t1.mint];
    assert!(wt != w1 && c.p.x90_arm_of(wt).is_none() && why(&c, w1) == "superseded" && g1.shots.alive(1004) == Some("sl1_ended"));
    give(&mut c, &mut z, 1005, vec![pick(&t1, 1006)]); assert_eq!((skip(&c, &t1.mint).as_str(), c.p.armed[&t1.mint]), ("overlap_armed:t2", wt));
    // RA: a dump of slot 1012 is looked at in 1015: no try for 1015; its window comes and the coin is RA's
    let mut t2 = coin(&mut c, 2, 1010, 5.0, &[(G, 8.0), (BAD, 7.0)]);
    let d = t2.sell_tok(BAD, pct(7.0)); c.tx(1012, 5, vec![d], vec![]); c.clock(&mut z, 1013, 1013);
    let w2 = arm(&mut c, &mut z, &t2, 1014);
    give(&mut c, &mut z, 1014, vec![pick(&t2, 1015)]); assert_eq!((skip(&c, &t2.mint).as_str(), c.p.wins[&w2].en_slot), ("ra_looks", 1014));
    c.clock(&mut z, 1015, 1015); let wr = c.p.armed[&t2.mint];
    assert!(wr != w2 && c.p.rearm_w(wr) && c.p.x90_arm_of(wr).is_none(), "{}", why(&c, w2));
    give(&mut c, &mut z, 1015, vec![pick(&t2, 1016)]); assert_eq!(skip(&c, &t2.mint), "overlap_armed:rearm");
    // BOTH: its live gate ends ours, a gate that only logs passes over it
    let ls = |c: &Ctx| { let l = c.launches.clone(); move |m: &Pk| l.get(m).cloned() };
    let t4 = coin(&mut c, 4, 1030, 5.0, &[]); let w4 = arm(&mut c, &mut z, &t4, 1034); let lo = ls(&c);
    assert!(c.p.x90_gate(SR1, &t4.mint, 1033, t4.v, false, &lo, &|_| false).is_ok() && c.p.armed.get(&t4.mint) == Some(&w4));
    assert!(c.p.x90_gate(SR1, &t4.mint, 1033, t4.v, true, &lo, &|_| false).is_ok()); c.drain();
    assert!(!c.p.armed.contains_key(&t4.mint) && why(&c, w4) == "superseded" && c.p.sl2.lv.win.is_none());
    // our tries that can still land: BOTH and SELLER do not wait ("free", the default); with "wait" they do
    sl1_live(&mut c, "");
    for (k, free, s0) in [(5u8, true, 1040u64), (6, false, 1050)] {
        key(&mut c, &format!(r#""sl2": "live", "sl2_inflight": "{}""#, if free { "free" } else { "wait" }));
        let t = coin(&mut c, k, s0, 5.0, &[]); let w = arm(&mut c, &mut z, &t, s0 + 4); shots(&c, w).out.store(s0 + 4, Ordering::SeqCst); let lo = ls(&c);
        let mut gate = |c: &mut Ctx, a: usize| c.p.x90_gate(a, &t.mint, s0 + 3, t.v, true, &lo, &|_| false).err().map(|e| e.0);
        let wait = (!free).then_some("blocked_inflight");
        assert_eq!((gate(&mut c, SL1), gate(&mut c, SR1), gate(&mut c, SL2)), (wait, wait, Some("blocked_inflight")), "ours always waits for our own last tries");
        c.clock(&mut z, s0 + 5, s0 + 6); assert_eq!((gate(&mut c, SL1), gate(&mut c, SR1), gate(&mut c, SL2)), (None, None, None));
    }
    key(&mut c, r#""sl2": "live""#);
    // SELLER's pick on OUR coin: its window, ours ends ("seller_first"); on ANOTHER coin: ours ends too, and nothing of ours goes out while its tries can land
    let t = coin(&mut c, 7, 1070, 5.0, &[]); let w = arm(&mut c, &mut z, &t, 1074); let g = shots(&c, w);
    give1(&mut c, &mut z, 1073, vec![pick1(&t, 1074)]); let w1 = c.p.armed[&t.mint];
    assert_eq!((c.p.x90_arm_of(w1), why(&c, w).as_str(), g.shots.alive(1074), c.p.sl2.lv.win.is_none()), (Some(SL1), "seller_first", Some("sl1_ended"), true));
    give(&mut c, &mut z, 1073, vec![pick(&t, 1074)]); assert_eq!((skip(&c, &t.mint).as_str(), c.p.armed[&t.mint]), ("seller_first", w1), "the coin-slot is SELLER's");
    { let lo = ls(&c); assert_eq!(c.p.x90_gate(SL2, &t.mint, 1073, t.v, true, &lo, &|_| false).err().map(|e| e.0), Some("overlap_armed")); assert_eq!(c.p.armed.get(&t.mint), Some(&w1), "our gate never ends SELLER's window"); }
    c.clock(&mut z, 1074, 1079);
    let (a, b) = (coin(&mut c, 8, 1080, 5.0, &[]), coin(&mut c, 9, 1080, 5.0, &[])); let w = arm(&mut c, &mut z, &a, 1084);
    give1(&mut c, &mut z, 1083, vec![pick1(&b, 1084)]);
    assert_eq!((c.p.x90_arm_of(c.p.armed[&b.mint]), c.p.armed.contains_key(&a.mint), why(&c, w).as_str()), (Some(SL1), false, "seller_first"));
    give(&mut c, &mut z, 1084, vec![pick(&a, 1085)]); assert_eq!(skip(&c, &a.mint), "seller_in_flight");
    c.clock(&mut z, 1085, 1087); assert!(!c.p.armed.contains_key(&b.mint));
    give(&mut c, &mut z, 1087, vec![pick(&a, 1088)]); assert!(c.p.armed.contains_key(&a.mint), "{}", skip(&c, &a.mint));
    c.clock(&mut z, 1088, 1092);
    // SELLER's own pick in OUR ranking while it is live: its to buy. It took the slot: nothing of ours; it did not: our next offer may
    let (a, b) = (coin(&mut c, 10, 1100, 5.0, &[]), coin(&mut c, 11, 1100, 5.0, &[]));
    give(&mut c, &mut z, 1103, vec![Pick2 { own: true, ..pick(&a, 1104) }, pick(&b, 1104)]);
    assert_eq!((skip(&c, &a.mint).as_str(), c.p.armed.contains_key(&b.mint)), ("sellers_pick", true));
    c.clock(&mut z, 1104, 1107);
    // the same slot, SELLER's picks in the loop's hands first
    let p = pick1(&a, 1109); put(&c, vec![Pick2 { own: true, ..pick(&a, 1109) }, pick(&b, 1109)]); give1(&mut c, &mut z, 1108, vec![p]);
    assert_eq!((c.p.x90_arm_of(c.p.armed[&a.mint]), c.p.armed.contains_key(&b.mint)), (Some(SL1), false));
    done("prio");
}

/// his sale stops the tries; a fill: its own caps file, no price exit, sold behind two quiet slots; SELLER's counts are not touched; a restart goes on with them
#[test]
fn dip111_sale_fill_exit_and_caps() {
    let _acct = acct_lock();
    let mut c = live("fill", ""); sl1_live(&mut c, "");
    let mut z = c.token(90, 1000, &[]);
    let mut t0 = coin(&mut c, 1, 1000, 5.0, &[(X, 3.0)]); let w = arm(&mut c, &mut z, &t0, 1004); let g = shots(&c, w);
    let e = t0.sell_tok(X, pct(3.0)); c.tx(1003, 905, vec![e], vec![]); assert_eq!((g.shots.alive(1004), c.p.sl2.lv.n.sales), (None, 0));
    let e = t0.sell_tok(H, pct(2.0)); tb(&mut c, 1003, 906, e, HA, pct(3.0)); assert_eq!((g.shots.alive(1004), c.p.sl2.lv.n.sales), (Some("sl1_sale_seen"), 1), "B is 99 % of his bag: any sale of a hundredth");
    c.clock(&mut z, 1004, 1008);
    let mut t = coin(&mut c, 2, 1010, 5.0, &[]);
    let (w, pid) = fill(&mut c, &mut z, &mut t, 1014);
    let r = c.ev("presend_live_fill").pop().unwrap(); assert_eq!((r["kind"].as_str(), r.get("sl2").is_some(), c.p.pos[&t.mint].spend), (Some("sl2"), true, 490_000_000), "{r}");
    assert_eq!((c.p.rx62_exit(pid), c.p.sl2.lv.q.len(), c.p.sl1.lv.caps.as_ref().unwrap().fills), (Some((26, 60_000)), 1, 0));
    let k = Caps::parse(&std::fs::read_to_string(caps_file("fill")).unwrap()).unwrap(); assert_eq!((k.fills, k.open.len(), k.open[0].1), (1, 1, 490_000_000));
    // one position in all: neither SELLER nor we look at another coin
    let b = coin(&mut c, 3, 1014, 5.0, &[]); give(&mut c, &mut z, 1014, vec![pick(&b, 1015)]); assert_eq!(skip(&c, &b.mint), "position_open");
    c.p.cfg.dump_exit = Some((1, 1, 0.0)); c.p.d43.dx_live = true;
    let e = t.buy(X, 20 * S); c.tx(1015, 3, vec![e], vec![]); for i in 0..4 { let q = t.sell_tok(X, pct(5.0)); c.tx(1015, 4 + i, vec![q], vec![]); }
    c.clock(&mut z, 1016, 1017); assert!(c.p.pos[&t.mint].exit.is_none(), "no price exit");
    c.clock(&mut z, 1018, 1018); let x = c.ev("presend_live_exit").pop().expect("two whole slots without a buy"); assert_eq!((x["why"].as_str(), x["kind"].as_str(), x["w"].as_u64()), (Some("sl2-quiet"), Some("sl2"), Some(w)), "{x}");
    assert!(c.cmds.iter().any(|x| matches!(x, Cmd::Sell { .. })));
    close(&mut c, &t.mint, w, pid, 1018, -30 * M);
    let Some(Cmd::Realized { wd: Some((kind, _, tag)), .. }) = c.cmds.iter().find(|x| matches!(x, Cmd::Realized { .. })).cloned() else { panic!("{:?}", c.cmds) }; assert_eq!((kind, tag["name"].as_str()), ("sl2", Some("SELLER2")));
    assert!(c.p.x90_failed(w, 81_480)); c.p.sl2_tick(); c.drain();
    // dip113: which of them was an extra try is told apart only while a key of that part is there; another arm's or a T2 window's try is never counted here
    let f = |c: &Ctx| c.p.sh.f47.more2.json().map(|j| (j["failed"]["usual"].as_u64().unwrap(), j["failed"]["extra"].as_u64().unwrap()));
    c.p.more_failed(w, &[1; 64], 5_000); assert_eq!(f(&c), None); c.p.sh.f47.more2.set([14, 26, 26], 8, 0); c.p.sh.f47.more2.signed(1014, &[2; 64], true, false);
    for s in [1, 2, 3] { c.p.more_failed(w, &[s; 64], 5_000); } c.p.more_failed(w + 77, &[2; 64], 5_000); assert_eq!((f(&c), c.p.sh.f47.more1.json().is_none()), (Some((2, 1)), true)); c.p.sh.f47.more2.set([0; 3], 8, 0);
    let k = Caps::parse(&std::fs::read_to_string(caps_file("fill")).unwrap()).unwrap(); let k1 = c.p.sl1.lv.caps.clone().unwrap();
    assert_eq!((k.fills, k.fees, k.realized, k.open.len()), (1, 81_480, -30 * M, 0)); assert_eq!((k1.fills, k1.fees, k1.realized), (0, 0, 0), "SELLER's own counts are its own");
    // the coin we just sold: not again for twelve slots (the paper's rule)
    let e = t.buy_tok(H, pct(5.0)); tb(&mut c, 1019, 5, e, HA, pct(5.0)); c.clock(&mut z, 1019, 1019); give(&mut c, &mut z, 1019, vec![pick(&t, 1020)]); assert_eq!(skip(&c, &t.mint), "just_sold");
    // THE ENGINE STARTS AGAIN in the same run
    let mut c = ctx("fill2"); c.p.sl2.lv.caps_path = Some(caps_file("fill")); go_live(&mut c, "");
    let k = c.p.sl2.lv.caps.clone().unwrap(); assert_eq!((k.starts, k.fills, k.fees, k.realized), (2, 1, 81_480, -30 * M));
    // its cap reached: SELLER2 alone goes back to log and is held; SELLER trades on
    sl1_live(&mut c, "");
    assert!(c.p.sl2.lv.caps.as_mut().is_some()); let t9 = coin(&mut c, 9, 1100, 5.0, &[]); let mut z = c.token(91, 1100, &[]); let w9 = arm(&mut c, &mut z, &t9, 1104);
    assert!(c.p.x90_failed(w9, 299_918_519)); c.p.sl2_tick(); assert_eq!(c.p.sl2.mode, M3::Live, "one lamport under it"); assert!(c.p.x90_failed(w9, 1)); c.p.sl2_tick(); c.drain();
    assert_eq!((c.p.sl2.mode, c.p.sl2.lv.held, c.p.x90.arms[SL2].budget, c.p.sl2.sh.want.load(Ordering::Relaxed), c.p.sl1.mode), (M3::Log, true, Some("sl2_fee_cap"), false, M3::Live));
    assert!(!c.p.armed.contains_key(&t9.mint)); let b = c.ev("sl2_budget").pop().unwrap(); assert_eq!((b["why"].as_str(), b["fills"].as_u64()), (Some("sl2_fee_cap"), Some(1)));
    for _ in 0..3 { c.p.sl2.lv.asked_at = None; c.p.sl2_tick(); } key(&mut c, r#""sl2": "live""#); assert_eq!(c.p.sl2.mode, M3::Log, "held until the file says log once");
    // a higher cap, by the switch: log, then live: it goes on, with the true totals
    key(&mut c, r#""sl2": "log", "sl2_fee_cap": 2.0"#); key(&mut c, r#""sl2": "live", "sl2_fee_cap": 2.0"#); assert_eq!((c.p.sl2.mode, c.p.sl2.lv.caps.as_ref().unwrap().fees), (M3::Live, 300_000_000));
    done("fill"); done("fill2");
}

/// THE HOT SWITCHES: what each key does while a window's tries go out and while a coin is held. The window goes on in every case but "log" / "off"; the coin is always sold
#[test]
fn dip111_every_switch_while_it_runs() {
    let _acct = acct_lock();
    let vals: [(&str, &str, &str); 26] = [("sl2_size", "0.49", "0.6"), ("sl2_size_max", "0.49", "0.7"), ("sl2_bar", "\"table\"", "0.05"), ("sl2_limit", "\"table\"", "0.07"), ("sl2_share", "\"table\"", "0.5"), ("sl2_own", "\"leave\"", "\"off\""), ("sl2_order", "\"seller\"", "\"score\""),
        ("sl2_loss_cap", "0.9", "\"off\""), ("sl2_fee_cap", "0.3", "2.5"), ("sl2_max_fills", "60", "\"off\""), ("sl2_loss_from", "\"sum\"", "\"peak\""), ("sl2_k", "8", "13"), ("sl2_max_tries", "20", "26"), ("sl2_start_ms", "160", "120"), ("sl2_gap_ms", "0", "9"), ("sl2_deadline_slots", "0", "1"), ("sl2_quiet", "2", "4"), ("sl2_hold", "25", "30"),
        ("sl2_cu_price", "0", "9000"), ("sl2_ra_look", "\"skip\"", "\"try\""), ("sl2_yield", "\"ra\"", "\"own\""), ("sl2_inflight", "\"free\"", "\"wait\""), ("sl2_give_way", "true", "false"), ("sl2_give_way", "true", "0"), ("sl2_plan_cell", "\"auto\"", "\"off\""), ("sl2_blocklist", "\"live\"", "\"log\"")];
    let mut c = live("sw", ""); let mut z = c.token(90, 1000, &[]);
    let mut s0 = 1000u64; let mut k8 = 1u8;
    let mut said = 0;
    for (k, a, b) in vals {
        let d = &c.p.sl2.k.state().into_iter().find(|x| x.0 == k).unwrap().1.to_string(); assert_eq!(d, a, "{k}: the default stands in the table");
        for (to, from) in [(b, a), (a, b)] {
            // tries are out: one coin-slot given, a change, the next coin-slot
            let mut t = coin(&mut c, k8, s0, 5.0, &[]); k8 += 1;
            let w = arm(&mut c, &mut z, &t, s0 + 4); let g = shots(&c, w); let was = g.shots.last().unwrap();
            let sig = c.attempt(w, t.mint, s0 + 3);
            let n = c.recs.len(); key(&mut c, &format!(r#""sl2": "live", "{k}": {to}"#));
            let r: Vec<_> = c.recs[n..].iter().filter(|r| r["ev"] == "presend_live_ledger_mode").collect();
            assert!(r.len() == 1 && r[0]["ok"] == true && r[0]["dip111"][k].to_string() == to && r[0]["was"]["dip111"][k].to_string() == from && r[0]["dip111"].as_object().unwrap().len() == 1, "{k} {from} -> {to}: {r:?}"); said += 1;
            assert!(c.p.sl2.mode == M3::Live && c.p.armed.get(&t.mint) == Some(&w) && g.shots.alive(s0 + 4).is_none() && g.shots.last() == Some(was), "{k}: the coin-slot given out keeps its numbers");
            // the fill of the try that was out; then the other way round while the coin is held
            let e = t.sell_tok(H, pct(5.0)); tb(&mut c, s0 + 4, 5, e, HA, 0); c.fill(&mut t, sig, s0 + 4, 9, 480_000_000);
            let pid = c.p.pos.get(&t.mint).unwrap_or_else(|| panic!("{k}: the fill is a position")).pid;
            key(&mut c, &format!(r#""sl2": "live", "{k}": {from}"#)); key(&mut c, &format!(r#""sl2": "live", "{k}": {to}"#)); said += 2;
            c.clock(&mut z, s0 + 5, s0 + 6); assert!(c.p.pos[&t.mint].exit.is_none(), "{k}");
            c.clock(&mut z, s0 + 7, s0 + 11);
            let x = c.p.pos[&t.mint].exit.unwrap_or_else(|| panic!("{k}: sold")); assert_eq!(x.0, "sl2-quiet");
            let at = c.ev("presend_live_exit").pop().unwrap()["slot"].as_u64(); let q = if k == "sl2_quiet" && to == "4" { 4 } else { 2 }; assert_eq!(at, Some(s0 + 5 + q), "{k}: the quiet slots in force at the sale");
            close(&mut c, &t.mint, w, pid, s0 + 9, 0);
            s0 += 20;
        }
    }
    assert_eq!(c.p.sl2.lv.caps.as_ref().unwrap().fills, 52, "no fill was lost"); assert!(c.p.pos.is_empty() && said == 156);
    done("sw");
}

/// what a new size, bound, number of tries or hold does; "log" and "off" while its tries are out and while a coin is held
#[test]
fn dip111_switch_meanings() {
    let _acct = acct_lock();
    let mut c = live("mean", ""); let mut z = c.token(90, 1000, &[]);
    // SMALLER: a window opened with more takes no further slot; the pick after it signs with the new size. The upper bound wins over the file and the size
    let t = coin(&mut c, 1, 1000, 5.0, &[]); let w = arm(&mut c, &mut z, &t, 1004);
    key(&mut c, r#""sl2": "live", "sl2_size": 0.2"#);
    give(&mut c, &mut z, 1004, vec![Pick2 { size: 0.2, ..pick(&t, 1005) }]); assert_eq!((skip(&c, &t.mint).as_str(), c.p.wins[&w].en_slot), ("window_is_bigger", 1004));
    c.clock(&mut z, 1005, 1006); give(&mut c, &mut z, 1006, vec![Pick2 { size: 0.2, ..pick(&t, 1007) }]); let w2 = c.p.armed[&t.mint];
    let spend = |c: &Ctx, w: u64| c.p.sh.wins.lock().unwrap().iter().find(|q| q.id == w).unwrap().spend;
    assert!(w2 != w && spend(&c, w2) == 200_000_000); c.clock(&mut z, 1007, 1010);
    key(&mut c, r#""sl2": "live", "sl2_size": "table", "sl2_size_max": 0.3"#); give(&mut c, &mut z, 1010, vec![Pick2 { size: 0.49, ..pick(&t, 1011) }]); let w = c.p.armed[&t.mint]; assert_eq!(spend(&c, w), 300_000_000, "never over the bound"); c.clock(&mut z, 1011, 1014);
    // tries and their time: the next slot's
    key(&mut c, r#""sl2": "live", "sl2_k": 26, "sl2_max_tries": 24, "sl2_gap_ms": 7, "sl2_start_ms": 100"#); give(&mut c, &mut z, 1014, vec![pick(&t, 1015)]);
    let s = shots(&c, c.p.armed[&t.mint]).shots.last().unwrap(); assert_eq!((s.n, s.gap), (24, 7_000_000)); c.clock(&mut z, 1015, 1019);
    // LOG while its tries are out: the window ends, no new one; a try that was out and lands is a position, sold by the rules; the caps have it
    let mut t = coin(&mut c, 2, 1020, 5.0, &[]); let w = arm(&mut c, &mut z, &t, 1024); let g = shots(&c, w); let sig = c.attempt(w, t.mint, 1023);
    key(&mut c, r#""sl2": "log""#); assert!(!c.p.armed.contains_key(&t.mint) && why(&c, w) == "mode" && g.shots.alive(1024).is_some() && !c.p.sl2.sh.want.load(Ordering::Relaxed));
    give(&mut c, &mut z, 1023, vec![pick(&t, 1024)]); assert!(c.p.armed.is_empty());
    let e = t.sell_tok(H, pct(5.0)); tb(&mut c, 1024, 5, e, HA, 0); c.fill(&mut t, sig, 1024, 9, 480_000_000); let pid = c.p.pos[&t.mint].pid; assert_eq!((c.p.pos[&t.mint].w, c.p.sl2.lv.caps.as_ref().unwrap().fills), (w, 1));
    // ... and OFF while the coin is held: sold all the same (the main loop's rule: its thread is gone)
    key(&mut c, r#""sl2": "off""#); assert!(c.p.sl2.tap.is_none());
    c.clock(&mut z, 1025, 1027); assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), Some("sl2-quiet")); close(&mut c, &t.mint, w, pid, 1028, 5 * M);
    assert_eq!(c.p.sl2.lv.caps.as_ref().unwrap().realized, 5 * M);
    // live again: from off by way of log only; the counts go on
    key(&mut c, r#""sl2": "live""#); ready(&mut c); key(&mut c, r#""sl2": "live""#); assert!(c.p.sl2.mode == M3::Log && c.p.sl2.lv.held);
    go_live(&mut c, ""); assert_eq!(c.p.sl2.lv.caps.as_ref().unwrap().fills, 1);
    // THE LONGEST HOLD: shorter counts for a coin that is held; longer for the next
    let t9 = coin(&mut c, 9, 1040, 5.0, &[]); let mut t = coin(&mut c, 3, 1040, 5.0, &[]); let (w, pid) = fill(&mut c, &mut z, &mut t, 1044);
    // (one coin in all: a position of an arm that does not pause the others' tries is seen too)
    let q = std::mem::take(&mut c.p.sl2.lv.q); c.p.sh.pause_pos.store(false, Ordering::Relaxed);
    give(&mut c, &mut z, 1044, vec![pick(&t9, 1046)]); assert_eq!(skip(&c, &t9.mint), "position_open"); c.p.sl2.lv.q = q; c.p.sh.pause_pos.store(true, Ordering::Relaxed);
    key(&mut c, r#""sl2": "live", "sl2_hold": 6"#); key(&mut c, r#""sl2": "live", "sl2_hold": 30"#);
    for s in 1045..=1049 { let e = t.buy([0x2E; 32], 1_000_000); c.tx(s, 5, vec![e], vec![]); assert!(c.p.pos[&t.mint].exit.is_none(), "{s}"); }
    let e = t.buy([0x2E; 32], 1_000_000); c.tx(1050, 5, vec![e], vec![]); assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), Some("sl2-cap")); close(&mut c, &t.mint, w, pid, 1052, 0);
    // THE QUIET SLOTS: the new number counts for a coin that is held
    let mut t = coin(&mut c, 10, 1060, 5.0, &[]); let (w, pid) = fill(&mut c, &mut z, &mut t, 1064);
    key(&mut c, r#""sl2": "live", "sl2_quiet": 4"#); c.clock(&mut z, 1065, 1068); assert!(c.p.pos[&t.mint].exit.is_none()); c.clock(&mut z, 1069, 1072);
    assert_eq!((c.p.pos[&t.mint].exit.map(|x| x.0), c.ev("presend_live_exit").pop().unwrap()["slot"].as_u64()), (Some("sl2-quiet"), Some(1069))); close(&mut c, &t.mint, w, pid, 1073, 0);
    // BOTH's live gate meets the coin we hold: ours is sold at once
    let mut t = coin(&mut c, 12, 1080, 5.0, &[]); let (w, pid) = fill(&mut c, &mut z, &mut t, 1084); let l = c.launches.clone(); let lo = move |m: &Pk| l.get(m).cloned();
    for (live, x) in [(false, None), (true, Some("sl2-yield"))] { assert_eq!(c.p.x90_gate(SR1, &t.mint, 1084, t.v, live, &lo, &|_| false).unwrap_err().0, "blocked_position"); c.clock(&mut z, 1084, 1084); assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), x); }
    close(&mut c, &t.mint, w, pid, 1086, 0);
    // SELLER is switched beside it, in every direction: neither moves the other
    for m in ["log", "off"] { sl1_live(&mut c, ""); assert!(c.p.sl2.mode == M3::Live && c.p.sl2.lv.on); let k = c.p.sl1.k.clone(); c.p.sl1_apply(super::super::ps100_sl1::ctl_parse(format!(r#"{{"sl1": "{m}"}}"#).as_bytes(), &k, S), "t"); c.drain(); assert!(c.p.sl2.mode == M3::Live && c.p.sl2.lv.on && c.p.sl2.tap.is_some()); }
    sl1_live(&mut c, ""); for m in ["log", "live", "log", "off"] { key(&mut c, &format!(r#""sl2": "{m}""#)); assert!(c.p.sl1.mode == M3::Live && c.p.sl1.lv.on && c.p.sl1.tap.is_some(), "{m}"); }
    // RA wants the coin we hold: sold at once ("ra"), or not ("own")
    for (tag, y) in [("ya", true), ("yo", false)] {
        let mut c = live(tag, if y { "" } else { r#""sl2_yield": "own""# }); let mut z = c.token(90, 1000, &[]);
        let mut t = c.token(1, 1000, &[(G, 8.0)]); let e = t.buy_tok(H, pct(7.0)); tb(&mut c, 1000, 50, e, HA, pct(7.0));
        give(&mut c, &mut z, 1003, vec![Pick2 { real: Some((HA, pct(7.0))), ..pick(&t, 1004) }]); let w = c.p.armed[&t.mint]; let sig = c.attempt(w, t.mint, 1003);
        let e = t.sell_tok(H, pct(7.0)); tb(&mut c, 1004, 5, e, HA, 0); c.fill(&mut t, sig, 1004, 9, 480_000_000);
        for s in 1005..=1006 { let e = t.buy([0x2E; 32], 1_000_000); c.tx(s, 5, vec![e], vec![]); } assert!(c.p.pos[&t.mint].exit.is_none());
        let e = t.buy([0x2E; 32], 1_000_000); c.tx(1007, 5, vec![e], vec![]); assert_eq!((c.p.pos[&t.mint].exit.map(|x| x.0), c.p.sl2.lv.n.yields), (y.then_some("sl2-yield"), y as u64));
        done(tag);
    }
    done("mean");
}

/// a try whose fill only a status read or a read of our account finds; leftovers of another arm are not ours
#[test]
fn dip111_a_fill_only_a_read_found() {
    let _acct = acct_lock();
    let mut c = live("read", r#""sl2_loss_cap": "off""#); let mut z = c.token(90, 1000, &[]);
    let t = coin(&mut c, 1, 1000, 5.0, &[]); let w = arm(&mut c, &mut z, &t, 1004); let _ = c.attempt(w, t.mint, 1003); c.p.x90.arms[SL2].live.get_mut(&w).unwrap().sent = 1;
    assert_eq!(c.p.sl2_lv_whose(&t.mint), w);
    // (a window that came behind ours on the same coin: the tokens can be its own)
    c.p.wins.get_mut(&w).unwrap().id += 1; assert_eq!(c.p.sl2_lv_whose(&t.mint), 0); c.p.wins.get_mut(&w).unwrap().id -= 1;
    c.clock(&mut z, 1005, 1008);
    assert_eq!((c.p.sl2_lv_whose(&t.mint), c.p.sl1_lv_whose(&t.mint)), (w, 0));
    c.p.sl2_lv_read(w); assert_eq!(c.p.sl2.lv.caps.as_ref().unwrap().fills, 1); c.p.sl2_lv_fill(w); assert_eq!(c.p.sl2.lv.caps.as_ref().unwrap().fills, 1, "the feed's copy is not a second one");
    let t2 = coin(&mut c, 2, 1010, 5.0, &[]); let w2 = arm(&mut c, &mut z, &t2, 1014); c.p.x90.arms[SL2].live.get_mut(&w2).unwrap().sent = 1; c.p.disarm(w2, "superseded"); assert_eq!(c.p.sl2_lv_whose(&t2.mint), 0);
    done("read");
}

// ---------------------------------------------------------------------------------------------------------------- what stops the run stops it
/// by `dip111_the_run_stops_it` alone, in a process of its own (the engine's stop is one flag a process)
#[test]
#[ignore]
fn dip111_run_stops_inner() {
    let _acct = acct_lock();
    let try_ = |c: &mut Ctx, z: &mut Tk, k: u8, s: u64| -> std::result::Result<u64, String> { let t = coin(c, k, s, 5.0, &[]); give(c, z, s + 3, vec![pick(&t, s + 4)]); c.p.armed.get(&t.mint).copied().ok_or_else(|| skip(c, &t.mint)) };
    const NONE: &str = r#""sl2_max_fills": "off", "sl2_fee_cap": "off", "sl2_loss_cap": "off""#;
    // the flag that the kill switch and the profit lock set (dipmode.rs; dip110's test shows both deciders set it)
    let mut c = live("st", NONE); let mut z = c.token(90, 990, &[]);
    assert!(try_(&mut c, &mut z, 1, 1000).is_ok()); c.clock(&mut z, 1004, 1008);
    DIP_NO_FIRE.store(true, Ordering::SeqCst); assert_eq!(send_gate(&c.p.sh, true, 490_000_000), Some("stopped")); let e = try_(&mut c, &mut z, 2, 1010).unwrap_err(); assert!(e.contains("stopped"), "{e}");
    DIP_NO_FIRE.store(false, Ordering::SeqCst);
    // the breaker, and the pause ahead of a window that is open already
    let mut c = live("br", NONE); let mut z = c.token(90, 990, &[]); let t = coin(&mut c, 1, 1000, 5.0, &[]); let w = arm(&mut c, &mut z, &t, 1004);
    c.p.sh.brk_until.store(u64::MAX, Ordering::SeqCst); assert_eq!(send_gate(&c.p.sh, true, 490_000_000), Some("paused_breaker"));
    give(&mut c, &mut z, 1004, vec![pick(&t, 1005)]); assert_eq!((skip(&c, &t.mint).as_str(), c.p.wins[&w].en_slot), ("breaker", 1004));
    c.clock(&mut z, 1005, 1008); let e = try_(&mut c, &mut z, 2, 1010).unwrap_err(); assert!(e.contains("breaker"), "{e}");
    c.p.sh.brk_until.store(0, Ordering::SeqCst); assert!(try_(&mut c, &mut z, 3, 1020).is_ok());
    // the run's own fee budget (0.1 in these flags): SELLER2's failed tries are the wallet's
    c.p.test_fee(1_800_000_000 * S, 100_000_000); assert_eq!(send_gate(&c.p.sh, true, 490_000_000), Some("paused_fee_budget"));
    println!("dip111 inner: all of it ran");
}
#[test]
fn dip111_the_run_stops_it() {
    let o = std::process::Command::new(std::env::current_exe().unwrap()).args(["--ignored", "--nocapture", "--test-threads", "1", "dip111_run_stops_inner"]).output().unwrap();
    let t = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(o.status.success() && t.contains("dip111 inner: all of it ran") && t.contains("1 passed"), "{}", &t[t.len().saturating_sub(4000)..]);
}

// ---------------------------------------------------------------------------------------------------------------- the sender thread (dry)
const ID2: u8 = SL2 as u8 + 2;
const ID1: u8 = SL1 as u8 + 2;
fn locks() -> (std::sync::MutexGuard<'static, ()>, std::sync::MutexGuard<'static, ()>) { (crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner()), acct_lock()) }
fn shot(slot: u64, ms: u64, gap: u64, n: u32) -> Shot { Shot { slot, min_out: 7_000_000_000 + slot, acct: HA, b: 25_050_000_000_001, lim: 3.1e-8, t0: arbx::fast::mono_ns() + ms * 1_000_000, gap: gap * 1_000_000, n, sent: 0, stop: None, dl: 0 } }
fn win_of(t: &mut t94::Th, id: u64, slot: u64, arm: u8) -> (SWin, Arc<Wn>) {
    let mut w = t.win(id, arm, slot, true); w.spend = 490_000_000;
    let x = Arc::new(Wn { shots: Shots::default(), g: guard(ps84_guardcfg::program(), None), out: AtomicU64::new(0) });
    if arm == ID2 { t.p.sh.f47.sl2.put(id, x.clone()); } else { t.p.sh.f47.sl1.put(id, x.clone()); }
    (w, x)
}
/// room for every try (what does not fit under the run's limits a second: `dip111_what_does_not_fit_is_dropped`)
fn wide() -> Cfg { let mut c = t94::cfg_of(&[]); c.path_max_per_sec = 400; c.max_per_sec = 1200; c }
const PLAN: &str = r#"{"name": "s2", "arms": {"sl2": {"when": "all", "bam": {"tries": 20, "prices": [{"cu_price": 60000, "n": 20}], "lanes": ["flashblock-ps", "speedlanding-ps"]}},
    "sl1": {"when": "all", "bam": {"tries": 12, "prices": [{"cu_price": 70000, "n": 12}]}, "harmonic": {"tries": 10, "prices": [{"cu_price": 80000, "n": 10}]}}}}"#;

/// THE CRASH OF A CHANGED PLAN FILE (bestland, 27 Dec; dip109, dip110 and dip111 before this test): the kept place of a coin-slot's cell is asked in the NEW file. With fewer arms
/// the sender thread ended there, every arm's tries with it; with as many in another order the tries went out at another arm's price. SELLER2's tries and SELLER's beside them
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip111_a_plan_changes_under_the_tries() {
    let _g = locks();
    const Z: u64 = 1_250_000;
    t94::book(Z);
    let mut t = t94::Th::new(wide(), [None; 3]).await;
    let sh = t.sh(); let k2 = &sh.f47.sw2;
    k2.max_tries.store(20, Ordering::Relaxed); k2.cell.store(0, Ordering::Relaxed);
    let c = |p: u64, l: &str| format!(r#"{{"when": "all", "bam": {{"tries": 12, "prices": [{{"cu_price": {p}, "n": 12}}], "lanes": ["{l}"]}}}}"#);
    let mk = |n: &str, v: &[(&str, u64, &str)]| t94::plan(&format!(r#"{{"name": "{n}", "arms": {{{}}}}}"#, v.iter().map(|(a, p, l)| format!(r#""{a}": {}"#, c(*p, l))).collect::<Vec<_>>().join(", ")));
    // (the arms stand in the file's order of names: ra, rec1, sl1, sl2, sr1, t2)
    let (f, sp, as_) = ("flashblock-ps", "speedlanding-ps", "astralane-ps");
    let six = mk("six", &[("t2", 11_000, f), ("ra", 12_000, f), ("sr1", 13_000, f), ("rec1", 14_000, f), ("sl1", 60_000, f), ("sl2", 65_000, f)]);
    let own = mk("own", &[("sl2", 70_000, sp)]);
    let shared = mk("shared", &[("sl1", 75_000, sp)]);
    let other = mk("other", &[("bn1", 21_000, as_), ("ra", 22_000, as_), ("sl1", 76_000, as_), ("sl2", 80_000, sp), ("t2", 23_000, as_)]);
    let none = mk("none", &[("ra", 22_000, as_), ("t2", 23_000, as_)]);
    let at = |p: &arbx::sendplan::Plan, n: &str| p.arms.iter().position(|a| a.0 == n);
    assert_eq!((at(&six, "sl2"), at(&own, "sl2"), at(&shared, "sl1"), at(&other, "sl2"), at(&none, "sl2")), (Some(3), Some(0), Some(0), Some(3), None));
    let ab = ps94_sp1::Ab::Off; let st = |p: &arbx::sendplan::Plan, live: bool| Some(t94::state(live, ab, p, None));
    // (what comes; SELLER2's price and lane after it; SELLER's price after it; their group)
    let cases: Vec<(&str, Option<ps94_sp1::State>, u64, &str, u64, &str)> = vec![
        ("one arm, ours", st(&own, true), 70_000, sp, 50_000, "plan"), ("one arm, SELLER's: ours too", st(&shared, true), 75_000, sp, 75_000, "plan"), ("another order", st(&other, true), 80_000, sp, 76_000, "plan"),
        ("neither in it", st(&none, true), 50_000, "", 50_000, "out"), ("back to log", st(&six, false), 50_000, "", 50_000, "today"), ("no plan any more", None, 50_000, "", 50_000, "-")];
    let grp = |r: &serde_json::Value| r["sp1"]["grp"].as_str().unwrap_or("-").to_string();
    let mut id = 12_500_000u64;
    for (i, (what, new, price, lane, price1, g)) in cases.into_iter().enumerate() {
        t94::put(&sh, st(&six, true));
        id += 10; let slot = t94::at(Z, 0, 10 + 3 * i as u64);
        let (w1, x1) = win_of(&mut t, id + 1, slot, ID1); assert!(x1.shots.put(shot(slot + 1, 5, 24, 8)));
        let (w, x) = win_of(&mut t, id, slot, ID2); assert!(x.shots.put(shot(slot + 1, 15, 24, 8)));
        sh.slot.store(slot, Ordering::Relaxed); t.push(w1); t.push(w);
        while t.tries(id).len() < 4 { t.run(1); }
        t94::put(&sh, new);
        let (n, n1) = (t.tries(id).len(), t.tries(id + 1).len());
        t.run(330); x.shots.close(); x1.shots.close(); sh.wins.lock().unwrap().clear(); t.run(3); x90::del(id); x90::del(id + 1);
        let (v, v1) = (t.tries(id), t.tries(id + 1));
        assert_eq!((v.len(), v1.len()), (12, 12), "{what}: every try of both coin-slots goes out: {:?} {:?}", sh.f47.sl2.skips.lock().unwrap(), sh.f47.sl1.skips.lock().unwrap());
        assert_eq!((t94::prices(&v[..n]), t94::prices(&v1[..n1])), (vec![65_000; n], vec![60_000; n1]), "{what}: before");
        // (one try may have been signed while the new plan was put)
        assert!(n <= 6 && v[n + 1..].iter().all(|r| r["cu_price"] == price && grp(r) == g && (lane.is_empty() || r["path"] == lane)), "{what}: SELLER2 after: {:?}", t94::prices(&v[n + 1..]));
        assert!(v1[n1 + 1..].iter().all(|r| r["cu_price"] == price1), "{what}: SELLER after: {:?}", t94::prices(&v1[n1 + 1..]));
    }
    // a new file every few ms, all along the tries: none lost, each at a price of one of the files, each file's own
    id += 10; let slot = t94::at(Z, 0, 40);
    let (w, x) = win_of(&mut t, id, slot, ID2); t94::put(&sh, st(&six, true)); assert!(x.shots.put(shot(slot + 1, 5, 12, 8))); sh.slot.store(slot, Ordering::Relaxed); t.push(w);
    for i in 0..60 { t94::put(&sh, st([&own, &six, &shared, &other, &none][i % 5], true)); t.run(4); }
    x.shots.close(); sh.wins.lock().unwrap().clear(); t.run(3); x90::del(id);
    let v = t.tries(id); assert_eq!(v.len(), 12);
    for r in &v { let n = r["sp1"]["plan"].as_str().unwrap_or("-").split('@').next().unwrap(); let (p, l) = match n { "own" => (70_000, sp), "six" => (65_000, f), "shared" => (75_000, sp), "other" => (80_000, sp), _ => (50_000, "") }; assert!(r["cu_price"] == p && (l.is_empty() || r["path"] == l), "{n}: {r}"); }
    // the windows of the other arms go on: the sender lives
    t94::put(&sh, None); let v = t.alone(id + 5, 0, t94::at(Z, 0, 60), true, 3); assert_eq!(v.len(), 3);
    t.end(); lat::test_book(0, None);
}

/// the plan's cells, the top on tries, GIVE WAY, the blocklist's switch; the T2 and RA windows beside it send the same
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip111_sender_plan_give_way_and_blocklist() {
    let _g = locks();
    const Z: u64 = 1_200_000;
    t94::book(Z);
    let mut t = t94::Th::new(wide(), [None; 3]).await;
    let sh = t.sh(); let k2 = &sh.f47.sw2;
    k2.max_tries.store(20, Ordering::Relaxed); k2.give_way.store(GW_TRUE, Ordering::Relaxed);
    let p = t94::plan(PLAN); t94::put(&sh, Some(t94::state(true, ps94_sp1::Ab::Off, &p, None)));
    let mut id = 12_000_000u64;
    // one coin-slot for a leader of kind `c` (0 BAM, 1 Harmonic, 2 Jito) -> its tries; `beside`: an armed window of that arm all along
    let mut go = |t: &mut t94::Th, c: usize, beside: Option<u8>| -> (Vec<serde_json::Value>, usize) {
        id += 10; let slot = t94::at(Z, c, 10 + (id / 10) % 80);
        if let Some(a) = beside { let w = t.win(id + 5, a, slot, true); t.push(w); }
        let (w, x) = win_of(t, id, slot, ID2); assert!(x.shots.put(shot(slot + 1, 5, 12, 8))); sh.slot.store(slot, Ordering::Relaxed); t.push(w); t.run(150);
        x.shots.close(); let v = t.tries(id); let o = t.tries(id + 5).len(); sh.wins.lock().unwrap().retain(|q| q.id != id && q.id != id + 5); t.run(3); x90::del(id); (v, o)
    };
    let pr = |v: &[serde_json::Value]| { let mut p = t94::prices(v); p.dedup(); (v.len(), p) };
    let (v, _) = go(&mut t, 0, None); assert_eq!(pr(&v), (20, vec![60_000]), "the cell sl2: {:?}", sh.f47.sl2.skips.lock().unwrap());
    assert!(v.iter().all(|r| r["kind"] == "sl2" && r["sl2"]["of"].as_u64() == Some(20) && r.get("sl1").is_none() && r["deadline"] == r["sl2"]["for"] && r["path"] != "astralane-ps"));
    assert_eq!(pr(&go(&mut t, 1, None).0), (10, vec![80_000]), "no cell sl2 for this leader: sl1's");
    let (v, _) = go(&mut t, 2, None); assert_eq!((v.len(), v[0].get("sp1").and_then(|x| x.get("cell")).is_some()), (8, false), "neither: today's number");
    k2.cell.store(1, Ordering::Relaxed); assert_eq!(pr(&go(&mut t, 0, None).0), (12, vec![70_000]), "\"sl2_plan_cell\": \"sl1\"");
    k2.cell.store(2, Ordering::Relaxed); assert_eq!(go(&mut t, 0, None).0.len(), 8, "\"off\": today's"); k2.cell.store(0, Ordering::Relaxed);
    k2.max_tries.store(17, Ordering::Relaxed); assert_eq!(go(&mut t, 0, None).0.len(), 17, "never more than sl2_max_tries, whatever the plan says"); k2.max_tries.store(20, Ordering::Relaxed);
    // GIVE WAY: T2, RA, BOTH armed beside it: 8 tries; not for another SELLER window, a RECON window, a number of 13 or less, or with the key off
    assert_eq!(k2.gave_way.load(Ordering::Relaxed), 0);
    for (i, a) in [0u8, 1, 3].into_iter().enumerate() { assert_eq!(go(&mut t, 0, Some(a)).0.len(), 8, "arm {a}"); assert_eq!(k2.gave_way.load(Ordering::Relaxed), i as u64 + 1); }
    assert_eq!(go(&mut t, 0, Some(4)).0.len(), 20, "RECON is not one of the three");
    assert_eq!(go(&mut t, 1, Some(0)).0.len(), 10, "13 tries or less stay");
    k2.give_way.store(GW_FALSE, Ordering::Relaxed); assert_eq!(go(&mut t, 0, Some(0)).0.len(), 20);
    // a number: at most so many of ANY slot while one of the three is armed; 0: the slot is theirs
    let g0 = k2.gave_way.load(Ordering::Relaxed);
    k2.give_way.store(3, Ordering::Relaxed); assert_eq!((go(&mut t, 0, Some(0)).0.len(), go(&mut t, 2, Some(1)).0.len(), go(&mut t, 2, None).0.len(), go(&mut t, 0, Some(4)).0.len()), (3, 3, 8, 20)); assert_eq!(k2.gave_way.load(Ordering::Relaxed), g0 + 2);
    k2.give_way.store(0, Ordering::Relaxed); assert_eq!((go(&mut t, 0, Some(0)).0.len(), go(&mut t, 2, Some(3)).0.len(), go(&mut t, 2, None).0.len()), (0, 0, 8)); assert_eq!(k2.gave_way.load(Ordering::Relaxed), g0 + 4);
    k2.give_way.store(GW_TRUE, Ordering::Relaxed);
    // the window beside it comes while the tries go out: no more than one try after it
    { id += 10; let slot = t94::at(Z, 0, 95); let (w, x) = win_of(&mut t, id, slot, ID2); assert!(x.shots.put(shot(slot + 1, 1, 15, 8))); sh.slot.store(slot, Ordering::Relaxed); t.push(w); while t.tries(id).len() < 10 { t.run(1); }
      let w = t.win(id + 5, 0, slot, true); t.push(w); t.run(100); let n = t.tries(id).len(); assert!((10..=12).contains(&n), "{n}"); assert!(sh.f47.sl2.skips.lock().unwrap().get("gave_way").is_some_and(|n| *n >= 7)); x.shots.close(); sh.wins.lock().unwrap().clear(); t.run(3); x90::del(id); }
    // THE BLOCKLIST: a mark on the window withholds every try ("live"), or is counted ("log")
    sh.bl_send_live.store(true, Ordering::Relaxed);
    for (log, n) in [(false, 0usize), (true, 20)] {
        k2.bl_log.store(log, Ordering::Relaxed); k2.bl_would.store(0, Ordering::Relaxed); sh.f47.sl2.skips.lock().unwrap().clear();
        id += 10; let slot = t94::at(Z, 0, 97 + log as u64); let (mut w, x) = win_of(&mut t, id, slot, ID2); w.blk = Some((G, 4.0)); assert!(x.shots.put(shot(slot + 1, 1, 8, 8))); sh.slot.store(slot, Ordering::Relaxed); t.push(w); t.run(110);
        assert_eq!((t.tries(id).len(), k2.bl_would.load(Ordering::Relaxed), sh.f47.sl2.skips.lock().unwrap().get("blocklist_withheld").copied().unwrap_or(0)), (n, n as u64, 20 - n as u64)); x.shots.close(); sh.wins.lock().unwrap().clear(); t.run(3); x90::del(id);
    }
    // (SELLER2's word "log" is not SELLER's: a mark on SELLER's window withholds its tries)
    { id += 10; let slot = t94::at(Z, 0, 101); let (mut w, x) = win_of(&mut t, id, slot, ID1); w.blk = Some((G, 4.0)); assert!(x.shots.put(shot(slot + 1, 1, 8, 8))); sh.slot.store(slot, Ordering::Relaxed); t.push(w); t.run(110);
      assert!(t.tries(id).is_empty() && sh.f47.sl1.skips.lock().unwrap().get("blocklist_withheld").is_some_and(|n| *n > 0)); x.shots.close(); sh.wins.lock().unwrap().clear(); t.run(3); x90::del(id); }
    sh.bl_send_live.store(false, Ordering::Relaxed); k2.bl_log.store(false, Ordering::Relaxed);
    // a window without its part: nothing
    id += 10; let bare = id; let q = t.win(bare, ID2, t94::at(Z, 0, 99), true); t.push(q); t.run(60); assert!(t.tries(bare).is_empty() && sh.f47.sl2.skips.lock().unwrap().get("sl2_no_part").is_some_and(|n| *n > 0)); sh.wins.lock().unwrap().clear(); x90::del(bare);
    t94::put(&sh, None); t.end(); lat::test_book(0, None);
}
/// SELLER'S TRIES COME FIRST in a pass where both are due, and T2's and RA's windows send the same tries with and without SELLER2 beside them
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip111_sender_the_others_are_the_same() {
    let _g = locks();
    const Z: u64 = 1_210_000;
    t94::book(Z);
    let mut n = Vec::new();
    for with in [false, true] {
        let mut t = t94::Th::new(wide(), [None; 3]).await; let sh = t.sh(); sh.f47.sw2.max_tries.store(48, Ordering::Relaxed); sh.f47.sw2.give_way.store(GW_TRUE, Ordering::Relaxed);
        let slot = t94::at(Z, 0, 10); let b = 12_100_000u64;
        // (the clock stands in the slot before a window comes: a first try for the slot before it would be priced for another leader)
        sh.slot.store(slot, Ordering::Relaxed); t.run(5);
        for (id, arm) in [(b + 1, 0u8), (b + 2, 1)] { let w = t.win(id, arm, slot, true); t.push(w); }
        let (w1, x1) = win_of(&mut t, b + 10, slot, ID1); assert!(x1.shots.put(shot(slot + 1, 20, 12, 8)));
        let (w2, x2) = win_of(&mut t, b + 20, slot, ID2); if with { assert!(x2.shots.put(shot(slot + 1, 20, 4, 26))); }
        // (ours stands in front of SELLER's in the list: the order must not come from there)
        if with { t.push(w2); } t.push(w1); sh.slot.store(slot, Ordering::Relaxed);
        t.run(120); sh.slot.store(slot + 1, Ordering::Relaxed); t.run(60);
        let v1 = t.tries(b + 10); let v2 = t.tries(b + 20); assert_eq!((v1.len(), v2.len()), (8, if with { 8 } else { 0 }), "{:?}", sh.f47.sl2.skips.lock().unwrap());
        if with { for i in 0..8 { assert!(v1[i]["t"].as_u64() < v2[i]["t"].as_u64(), "try {i}: SELLER's is built first"); } }
        let late = v1.iter().map(|r| r["sl1"]["late_ms"].as_f64().unwrap()).fold(0.0, f64::max); eprintln!("dip111 with SELLER2 {with}: SELLER's latest try {late:.2} ms behind its moment");
        n.push(([b + 1, b + 2].map(|w| t.tries(w).iter().map(|r| (r["kind"].clone(), r["cu_price"].clone(), r["tip"].clone(), r["min_out"].clone(), r["deadline"].as_u64().unwrap() - r["slot"].as_u64().unwrap(), r["n"].clone())).collect::<Vec<_>>()), v1.iter().map(|r| (r["min_out"].clone(), r["cu_price"].clone(), r["deadline"].clone(), r["sl1"]["b"].clone())).collect::<Vec<_>>()));
        for i in [b + 10, b + 20] { x90::del(i); } t.end();
    }
    let (a, b) = (&n[0], &n[1]); assert_eq!(a.1, b.1, "SELLER's eight");
    // (their pace is by the clock, and a slot's first try starts the count again: what the n-th try of a slot is made of is compared, and that there are as many, one or two more or less)
    for i in 0..2 {
        let by = |v: &[(serde_json::Value, serde_json::Value, serde_json::Value, serde_json::Value, u64, serde_json::Value)]| v.iter().map(|x| (x.5.to_string(), (x.0.clone(), x.1.clone(), x.2.clone(), x.3.clone(), x.4))).collect::<std::collections::BTreeMap<_, _>>();
        let (x, y) = (by(&a.0[i]), by(&b.0[i])); let both = x.keys().filter(|k| y.contains_key(*k)).count();
        assert!(both >= 2 && a.0[i].len() > 5 && a.0[i].len().abs_diff(b.0[i].len()) <= 2 && x.iter().all(|(k, v)| y.get(k).is_none_or(|z| z == v)), "{:?} and {:?}", a.0[i], b.0[i]);
    }
    lat::test_book(0, None);
}
/// THE RUN'S LIMITS A SECOND ALWAYS WIN: a 20-try cell on two lanes under r149's limits (40 a lane, 130 in all): what does not fit is dropped and counted, never sent
/// later, and half of every burst stays free for the arms before us
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip111_what_does_not_fit_is_dropped() {
    let _g = locks();
    const Z: u64 = 1_230_000;
    t94::book(Z);
    let mut t = t94::Th::new(t94::cfg_of(&[]), [None; 3]).await; let sh = t.sh(); sh.f47.sw2.max_tries.store(20, Ordering::Relaxed);
    let p = t94::plan(PLAN); t94::put(&sh, Some(t94::state(true, ps94_sp1::Ab::Off, &p, None)));
    let (mut sent, mut b0) = (Vec::new(), 12_300_000u64);
    for i in 0..4u64 {
        b0 += 10; let slot = t94::at(Z, 0, 10 + i); let (w, x) = win_of(&mut t, b0, slot, ID2); sh.f47.sl2.skips.lock().unwrap().clear(); assert!(x.shots.put(shot(slot + 1, 5, 24, 8))); sh.slot.store(slot, Ordering::Relaxed); t.push(w); t.run(216);
        let n = t.tries(b0).len() as u64; let k: u64 = sh.f47.sl2.skips.lock().unwrap().values().sum(); assert_eq!(n + k, 20, "{:?}", sh.f47.sl2.skips.lock().unwrap()); assert!(sh.f47.sl2.skips.lock().unwrap().keys().all(|k| k.starts_with("sl2_reserve")), "by its name");
        let late = t.tries(b0).iter().map(|r| r["sl2"]["late_ms"].as_f64().unwrap()).fold(0.0, f64::max); assert!(late < 40.0, "never later than its moment: {late}");
        x.shots.close(); sh.wins.lock().unwrap().clear(); x90::del(b0); sent.push(n);
    }
    eprintln!("dip111: a 20-try cell on two lanes at 40 a second each, four coin-slots in a row: {sent:?} tries went out"); assert!(sent[3] < 20 && sent[3] > 8, "{sent:?}");
    t94::put(&sh, None); t.end(); lat::test_book(0, None);
}
/// the last look in the sender's own function, for our jobs: the counts are ours, SELLER's stay
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip111_the_last_look() {
    let _g = locks();
    const Z: u64 = 1_220_000;
    t94::book(Z);
    let mut t = t94::Th::new(t94::cfg_of(&[]), [None; 3]).await; let sh = t.sh();
    std::env::set_var("ARB_TEST_DIP94_KEY", "t94-not-a-key");
    let pc: arbx::config::SendPath = toml::from_str("name = \"flashblock-ps\"\nkind = \"flash-block\"\nurl = \"https://127.0.0.1:1/\"\ntoken_env = \"ARB_TEST_DIP94_KEY\"\ntip_lamports = 1000000\n").unwrap();
    let (paths, _) = send::Paths::new(&[pc], send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default(); routes.insert("default".into(), vec![RouteP { path: paths.list[0].clone(), fast: None, bucket: send::TokenBucket::new(400.0, 100) }]);
    let sk = SigningKey::from_bytes(&[0x63; 32]);
    let mut sc = SCfg { cfg: t.cfg.clone(), user: sk.verifying_key().to_bytes(), key: sk, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    let slot = t94::at(Z, 0, 10); let mut id = 12_200_000u64;
    let mut go = |spoil: &dyn Fn(&Wn, &mut Shot)| {
        id += 1; sh.slot.store(slot, Ordering::Relaxed); sh.f47.sl2.skips.lock().unwrap().clear(); let (w, x) = win_of(&mut t, id, slot, ID2); let s = shot(slot + 1, 0, 1, 8); assert!(x.shots.put(s));
        let mut j = Job { w, x, s: Shot { sent: 1, ..s }, arm: SL2 }; spoil(&j.x, &mut j.s);
        let ((out, orx), (atx, _arx)) = (crossbeam_channel::unbounded(), crossbeam_channel::unbounded()); let (mut q, mut global) = (vec![j], send::TokenBucket::new(400.0, 100));
        send_pass(&sh, &mut Default::default(), &mut sc, &mut global, &out, &atx, &mut q, None, &FxHashMap::default(), &mut Vec::new(), &mut Vec::new(), &mut FxHashMap::default()); x90::del(id);
        (orx.try_iter().filter_map(pslive::Out::rec).filter(|r| r["ev"] == "presend_attempt").count(), sh.f47.sl2.skips.lock().unwrap().iter().map(|(k, v)| (*k, *v)).collect::<Vec<_>>())
    };
    assert_eq!(go(&|_, _| {}), (1, vec![]));
    assert_eq!(go(&|x, _| x.shots.close()), (0, vec![("sl2_ended", 1)]));
    assert_eq!(go(&|x, _| assert_eq!(x.shots.sale(&HA, slot + 1), 1)), (0, vec![("sl2_sale_seen", 1)]));
    assert_eq!(go(&|_, s| s.b = 0), (0, vec![("sl2_no_check", 1)]), "nothing leaves without the check on his balance");
    let s2 = sh.clone(); assert_eq!(go(&move |_, _| s2.slot.store(slot + 2, Ordering::Relaxed)), (0, vec![("sl2_slot_over", 1)]));
    assert_eq!((sh.f47.sl2.dry.load(Ordering::Relaxed), sh.f47.sl1.dry.load(Ordering::Relaxed), sh.f47.sl1.skips.lock().unwrap().len()), (1, 0, 0), "SELLER's counts are its own");
    t.end(); lat::test_book(0, None);
}
