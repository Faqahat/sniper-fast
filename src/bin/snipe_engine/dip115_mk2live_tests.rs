// dip115 engine tests: MARKHOR 2's CURVE PART, BUYING AND SELLING (ps124_mk2live.rs). Its notes: dip115_mk2_tests.rs; the way of trading is SELLER 3's (dip114_sl3live_tests.rs): the same questions, asked of this arm
use super::super::ps100_sl1::Pick;
use super::super::ps101_sl1live::{send_pass, Job};
use super::super::ps111_sl2::ctl_parse as ctl2;
use super::super::ps118_sl3::{Yes3, P3};
use super::super::ps120_mk2::ctl_parse as ctlm;
use super::super::ps90_x::{KINDS, NAMES, SL1, SL2, SL3, SR1, SW1, TAGS};
use super::super::ps93_both::dip93_both_tests::{pct, sold, Ctx, Tk};
use super::super::ps94_sp1::{self as p94, dip94_sp1_tests as t94};
use super::*;
use arbx::feeds::TokBal;

const S: u64 = 1_000_000_000;
const M: i64 = 1_000_000;
const H: Pk = [0xA1u8; 32];
const HA: Pk = [0xA2u8; 32];
const G: Pk = [0xB1u8; 32];
const BAD: Pk = [0xBDu8; 32];
const X: Pk = [0xE1u8; 32];
const FLAGS: [&str; 7] = ["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3", "--presend-live-tbal", "on", "--presend-live-fam-log"];

fn caps_file(tag: &str) -> String { std::env::temp_dir().join(format!("dip115_{}_{tag}.mk2caps", std::process::id())).display().to_string() }
fn base(tag: &str, f: &[&str]) -> Ctx {
    TEST_OPEN.with(|t| t.set(true));
    let mut c = Ctx::new(&format!("d115{tag}"), f); c.p.d43_start(); c.p.cx68.live = ps68_cx::LiveSt::Live; c.p.cfg.size_cap = S;
    let f = caps_file(tag); for x in ["", ".1", ".2", ".3"] { let _ = std::fs::remove_file(format!("{f}{x}")); }
    c.p.mk2.lv.caps_path = Some(f.clone()); c.p.sl3.lv.caps_path = Some(format!("{f}.3")); c.p.sl2.lv.caps_path = Some(format!("{f}.2")); c.p.sl1.lv.caps_path = Some(format!("{f}.1")); c
}
fn ctx(tag: &str) -> Ctx { base(tag, &FLAGS) }
fn raw(c: &mut Ctx, j: &str) { let k = c.p.mk2.k.clone(); c.p.mk2_apply(ctlm(format!("{{{j}}}").as_bytes(), &k), "t"); c.drain(); }
const LIM: [(&str, &str); 5] = [("mk2_size_cap", "1.0"), ("mk2_out_cap", "2.0"), ("mk2_fee_cap", "0.3"), ("mk2_loss_cap", "3.0"), ("mk2_buys_day", "60")];
/// the keys, with the five limits where the test names none
fn key(c: &mut Ctx, j: &str) { let m: String = LIM.iter().filter(|(k, _)| !j.contains(&format!("\"{k}\""))).map(|(k, v)| format!(", \"{k}\": {v}")).collect(); raw(c, &format!("{j}{m}")) }
fn ready(c: &mut Ctx) { let s = &c.p.mk2.sh; s.ready.store(true, Ordering::Release); s.warm.store(500, Ordering::Release); s.closed.store(900, Ordering::Release); }
fn go_live(c: &mut Ctx, more: &str) {
    let m = if more.is_empty() { String::new() } else { format!(", {more}") };
    key(c, &format!(r#""mk2_mode": "log"{m}"#)); ready(c); key(c, &format!(r#""mk2_mode": "live"{m}"#));
    assert!(c.p.mk2.lv.on && c.p.x90.arms[MK2].mode == M3::Live && c.p.mk2.sh.want.load(Ordering::Relaxed), "{:?} {:?}", c.p.mk2.lv.said, c.lines);
}
fn live(tag: &str, more: &str) -> Ctx { let mut c = ctx(tag); go_live(&mut c, more); c }
fn again(c: &mut Ctx) { c.p.mk2.lv.asked_at = None; c.p.mk2_lv_tick(); c.drain(); }
/// SELLER 3 live beside it
fn sl3_live(c: &mut Ctx) {
    super::super::ps119_sl3live::TEST_OPEN.with(|t| t.set(true)); let q = |c: &mut Ctx, w: &str| { let k = c.p.sl2.k.clone(); c.p.sl2_apply(ctl2(format!(r#"{{"sl2": "log", "sl3_mode": "{w}", "sl3_size_cap": 0.98, "sl3_fee_cap": 0.3, "sl3_loss_cap": 3.0, "sl3_buys_day": 60}}"#).as_bytes(), &k, S), "t"); c.drain(); };
    q(c, "log"); let s = &c.p.sl2.sh; s.ready.store(true, Ordering::Release); s.warm.store(500, Ordering::Release); s.closed.store(900, Ordering::Release); s.s3.ready.store(true, Ordering::Release); q(c, "live"); assert!(c.p.sl3.lv.on, "{:?}", c.p.sl3.lv.said);
}
fn give3(c: &mut Ctx, z: &mut Tk, s: u64, t: &Tk) { let y = Yes3 { p: P3 { mint: t.mint, holder: H, m8: 1, g8: 1, sc: 0.02, limit: 0.10, real: Some((HA, pct(5.0))), v: t.v as f64 }, slot: s as u32 + 1, limit: 0.15, size: 0.49, f: [2.5, 1.0], lx: arbx::seller3::Lx { x: arbx::seller3::LIMIT_X, side: None } }; let h = &c.p.sl2.sh.s3; *h.yes.lock().unwrap() = vec![(y.slot, vec![y], now_ns())]; h.n_yes.store(1, Ordering::Release); c.clock(z, s, s); }
fn sl1_live(c: &mut Ctx) {
    for w in ["log", "live"] { let j = format!(r#"{{"sl1": "{w}", "sl1_size": 0.25, "sl1_loss_cap": 0.5, "sl1_fee_cap": 0.3}}"#); let k = c.p.sl1.k.clone(); c.p.sl1_apply(super::super::ps100_sl1::ctl_parse(j.as_bytes(), &k, S), "t"); }
    c.drain(); assert_eq!(c.p.sl1.mode, M3::Live);
}
fn tb(c: &mut Ctx, slot: u64, idx: u64, e: arbx::dip::TradeEvent, acct: Pk, bal: u64) {
    let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x04; sig[17..49].copy_from_slice(&e.mint);
    arbx::feeds::tbal_note(&sig, vec![TokBal { mint: e.mint, owner: e.user, acct, amount: bal }]);
    c.tx_sig(slot, idx, sig, e.user, vec![e], vec![]);
}
fn coin(c: &mut Ctx, k: u8, s0: u64, more: &[(Pk, f64)]) -> Tk { let mut t = c.token(k, s0, more); let e = t.buy_tok(H, pct(5.0)); tb(c, s0, 50, e, HA, pct(5.0)); t }
fn pick(t: &Tk, slot: u64) -> YesM { YesM { mint: t.mint, holder: H, g8: 7, la: 8, slot: slot as u32, limit: 0.15, size: 0.49, e: 0.01, u: 0.02, bag: pct(5.0) as f64, v: t.v as f64, day: 5 } }
fn big(t: &Tk, slot: u64) -> YesM { YesM { size: 1.0, ..pick(t, slot) } }
fn put(c: &Ctx, v: Vec<YesM>) { let h = &c.p.mk2.sh; *h.offers.lock().unwrap() = vec![(v[0].slot, v, now_ns())]; h.n_offers.store(1, Ordering::Release); }
/// the yes-list of a slot; the next tx of another coin (in slot `s`, where our clock is) brings it to the loop
fn give(c: &mut Ctx, z: &mut Tk, s: u64, v: Vec<YesM>) { put(c, v); c.clock(z, s, s); }
fn give1(c: &mut Ctx, z: &mut Tk, s: u64, t: &Tk) { c.p.sl1.sh.n_picks.store(1, Ordering::Release); *c.p.sl1.sh.picks.lock().unwrap() = vec![Pick { mint: t.mint, slot: s + 1, holder: H, acct: HA, bal: pct(5.0), v: t.v as f64, ev: (3e-4, 2e-4), t_slot: now_ns() }]; c.clock(z, s, s); }
fn skip(c: &Ctx, m: &Pk) -> String { let r = c.last("mk2_skip", m); format!("{}{}", r["why"].as_str().unwrap_or("-"), r["by"].as_str().map_or(String::new(), |d| format!(":{d}"))) }
fn why(c: &Ctx, w: u64) -> String { c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == w).map(|r| r["why"].as_str().unwrap_or("").to_string()).unwrap_or_default() }
fn shots(c: &Ctx, w: u64) -> Arc<Wn> { c.p.sh.f47.mk2.get(w).expect("the sender's part") }
fn err(c: &Ctx) -> String { c.ev("presend_live_ledger_mode").into_iter().rev().find(|r| r["ok"] == false).map(|r| r["err"].as_str().unwrap().to_string()).unwrap_or_default() }
fn mode(c: &Ctx) -> String { c.p.mk2_state()["mk2_mode"].as_str().unwrap_or("-").to_string() }
fn arm(c: &mut Ctx, z: &mut Tk, t: &Tk, s: u64) -> u64 { give(c, z, s - 1, vec![pick(t, s)]); let w = *c.p.armed.get(&t.mint).unwrap_or_else(|| panic!("{} on {} {:?} yes {} {:?}", skip(c, &t.mint), c.p.mk2.lv.on, c.p.mk2.lv.said, c.p.mk2.sh.n_offers.load(Ordering::Relaxed), c.recs.iter().rev().take(3).collect::<Vec<_>>())); assert_eq!(c.p.x90_arm_of(w), Some(MK2)); w }
fn fill(c: &mut Ctx, z: &mut Tk, t: &mut Tk, s: u64) -> (u64, u64) {
    let w = arm(c, z, t, s); let sig = c.attempt(w, t.mint, s - 1);
    let e = t.sell_tok(H, pct(5.0)); tb(c, s, 5, e, HA, 0); c.fill(t, sig, s, 9, 480_000_000); (w, c.p.pos[&t.mint].pid)
}
fn close(c: &mut Ctx, m: &Pk, w: u64, pid: u64, s: u64, pnl: i64) {
    let n = c.p.pos[m].tokens; c.p.on_msg(PsMsg::Sold(*m, pid, 1, sold(Some(s), &["S1"], n)), &|_| false);
    c.p.x90_rz(w).unwrap().send((w, pnl)).unwrap(); c.p.mk2_lv_tick(); c.drain();
}
fn done(tag: &str) { let f = caps_file(tag); for x in ["", ".1", ".2"] { let _ = std::fs::remove_file(format!("{f}{x}")); } }
fn acct_lock() -> std::sync::MutexGuard<'static, ()> { ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()) }
fn caps(tag: &str) -> Caps { Caps::parse(&std::fs::read_to_string(caps_file(tag)).unwrap()).unwrap() }

#[test]
fn dip115_live_the_eighth_arm() {
    assert_eq!((MK2, KINDS.len(), KINDS[MK2], NAMES[MK2], TAGS[MK2]), (7, 8, "mk2", "MARKHOR 2", " [mk2]"));
    let x = x90::X90::default(); assert_eq!((x.arms.len(), x.arms[MK2].mode, x.any), (8, M3::Off, false));
    // no plan file can name it, the other eight stand where they stood
    let a = p94::arms(); assert!(a.len() == 8 && a.iter().all(|a| a.name != "mk2" && a.name != "sl3"));
    for w in ["sl1_fee_cap", "sl1_loss_cap", "sl1_slot_over", "sl1_no_check", "sl1_busy", "sl1_ended", "sl1_sale_seen", "sl1_reserve_lane", "sl1_reserve_global"] { assert_eq!(ren(w), w.replace("sl1", "mk2")); } assert_eq!(ren("stopped"), "stopped");
    // its numbers never meet the others'
    assert!(is_mk2_id(MK0 + 1) && !is_mk2_id(1) && !is_mk2_id(1 << 40) && !is_mk2_id(ps78_mc2::M2P0 + 9) && !is_mk2_id(ps81_lc1::L1C0 + 9) && !ps78_mc2::is_probe_id(MK0 + 9) && !ps81_lc1::is_catch_id(MK0 + 9));
}

/// THE THREE THINGS "live" takes, each alone missing, and the wait
#[test]
fn dip115_live_needs_and_the_wait() {
    let _acct = acct_lock();
    // the start option
    let mut c = ctx("opt"); TEST_OPEN.with(|t| t.set(false)); key(&mut c, r#""mk2_mode": "log""#); ready(&mut c); key(&mut c, r#""mk2_mode": "live""#);
    assert!(!c.p.mk2.lv.any() && mode(&c) == "log" && err(&c).contains(NO_LIVE) && c.p.mk2.on && !c.p.mk2.k.l.live, "{}", err(&c)); TEST_OPEN.with(|t| t.set(true));
    // each of the five limits, alone and together; no word for "none"
    let mut c = ctx("need"); raw(&mut c, r#""mk2_mode": "log""#); ready(&mut c);
    for m in 0..31usize {
        let j: String = LIM.iter().enumerate().filter(|(i, _)| m >> i & 1 == 1).map(|(_, (k, v))| format!(", \"{k}\": {v}")).collect();
        raw(&mut c, r#""mk2_mode": "log""#); raw(&mut c, &format!(r#""mk2_mode": "live"{j}"#)); let e = err(&c);
        assert!(!c.p.mk2.lv.on && !c.p.mk2.lv.held && mode(&c) == "log" && e.contains("five limits"), "{e}"); for (i, (k, _)) in LIM.iter().enumerate() { assert_eq!(e.contains(k), m >> i & 1 == 0, "{e}"); }
    }
    for (k, v) in [("mk2_size_cap", "\"off\""), ("mk2_size_cap", "0"), ("mk2_size_cap", "1.5"), ("mk2_out_cap", "\"off\""), ("mk2_out_cap", "2.5"), ("mk2_fee_cap", "\"off\""), ("mk2_fee_cap", "-1"), ("mk2_loss_cap", "0"), ("mk2_loss_cap", "\"off\""), ("mk2_buys_day", "0"), ("mk2_buys_day", "2.5"), ("mk2_buys_day", "\"off\"")] {
        raw(&mut c, r#""mk2_mode": "log""#); let n = c.recs.len(); key(&mut c, &format!(r#""mk2_mode": "live", "{k}": {v}"#)); assert!(!c.p.mk2.lv.on && c.recs[n..].iter().any(|r| r["ok"] == false && r["key"] == k) && c.recs[n..].iter().any(|r| r["key"] == "mk2_mode"), "{k} {v}: {:?}", &c.recs[n..]);
    }
    assert!(!c.p.mk2.lv.run && c.p.mk2.lv.caps.is_none() && !std::path::Path::new(&caps_file("need")).exists() && c.p.x90.arms[MK2].mode == M3::Off && !c.p.mk2.sh.want.load(Ordering::Relaxed), "nothing of the sending part ran");
    // at the first read, and from off: held until the file says log
    for (tag, off) in [("h1", false), ("h2", true)] {
        let mut c = ctx(tag); if off { key(&mut c, r#""mk2_mode": "log""#); key(&mut c, r#""mk2_mode": "off""#); }
        key(&mut c, r#""mk2_mode": "live""#); ready(&mut c); key(&mut c, r#""mk2_mode": "live""#); for _ in 0..3 { again(&mut c); } assert!(!c.p.mk2.lv.on && c.p.mk2.lv.held && err(&c).contains("HELD") && mode(&c) == "log", "{}", err(&c));
        key(&mut c, r#""mk2_mode": "log""#); key(&mut c, r#""mk2_mode": "live""#); assert!(c.p.mk2.lv.on && mode(&c) == "live");
        // a word that is no mode changes nothing
        key(&mut c, r#""mk2_mode": "on""#); assert!(c.p.mk2.lv.on); key(&mut c, r#""mk2_mode": "lve""#); assert!(c.p.mk2.lv.on); done(tag);
    }
    // its notes not ready, its 300 slots not over: it waits, said once each, and goes live by itself
    // a "live" that never sent, taken back: said once; one that sent is said by what changed, once
    { let mut c = ctx("back"); let n = |c: &Ctx| c.ev("presend_live_ledger_mode").into_iter().filter(|r| r["ok"] == true && r["dip115"]["mk2_mode"] == "log" && r["was"]["dip115"]["mk2_mode"] == "live").count();
        key(&mut c, r#""mk2_mode": "log""#); key(&mut c, r#""mk2_mode": "live""#); assert!(!c.p.mk2.lv.on && n(&c) == 0); for _ in 0..2 { key(&mut c, r#""mk2_mode": "log""#); assert_eq!(n(&c), 1); } assert!(c.lines.iter().any(|l| l.contains("it was not live")));
        go_live(&mut c, ""); for _ in 0..2 { key(&mut c, r#""mk2_mode": "log""#); assert_eq!(n(&c), 2); } done("back"); }
    let mut c = ctx("wait"); key(&mut c, r#""mk2_mode": "log""#); key(&mut c, r#""mk2_mode": "live""#); assert!(!c.p.mk2.lv.on && !c.p.mk2.lv.held && err(&c).contains("its notes are not ready"), "{}", err(&c)); let n = c.recs.len(); for _ in 0..3 { again(&mut c); }
    ready(&mut c); c.p.mk2.sh.closed.store(400, Ordering::Release); again(&mut c); assert_eq!((c.p.mk2.lv.on, c.recs.len(), c.p.mk2.lv.said.clone().unwrap().contains("100 slots left")), (false, n, true), "said once");
    c.p.mk2.sh.closed.store(500, Ordering::Release); again(&mut c); let r = c.ev("presend_live_ledger_mode").pop().unwrap(); assert!(c.p.mk2.lv.on && r["ok"] == true && r["dip115"]["mk2_mode"] == "live" && r["was"]["dip115"]["mk2_mode"] == "log", "{r}");
    assert!(c.lines.iter().any(|l| l.contains("MARKHOR 2 CURVE LIVE") && l.contains("never over 1 SOL a buy and 2 SOL out") && l.contains("13 tries") && l.contains("60 buys in 24 hours")), "{:?}", c.lines);
    // CROWDEXIT, the re-arm path, the balances, the one-position rule, a damaged caps file
    let mut c = ctx("cx"); c.p.cx68.live = ps68_cx::LiveSt::No; key(&mut c, r#""mk2_mode": "log""#); ready(&mut c); key(&mut c, r#""mk2_mode": "live""#); assert!(!c.p.mk2.lv.on && err(&c).contains("CROWDEXIT")); c.p.cx68.live = ps68_cx::LiveSt::Live; again(&mut c); assert!(c.p.mk2.lv.on, "it only waited");
    for (fl, w) in [(vec!["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"], "tbal"), (vec!["--presend-live-tbal", "on", "--presend-live-fam-log"], "rearm")] { let mut c = base("fl", &fl); key(&mut c, r#""mk2_mode": "log""#); ready(&mut c); key(&mut c, r#""mk2_mode": "live""#); assert!(!c.p.mk2.lv.on && err(&c).contains(w), "{}", err(&c)); }
    let mut c = ctx("one"); c.p.cfg.one_position = false; key(&mut c, r#""mk2_mode": "log""#); ready(&mut c); key(&mut c, r#""mk2_mode": "live""#); assert!(!c.p.mk2.lv.on && err(&c).contains("one-position"));
    let mut c = ctx("dmg"); std::fs::write(caps_file("dmg"), "fills 3\n").unwrap(); key(&mut c, r#""mk2_mode": "log""#); ready(&mut c); key(&mut c, r#""mk2_mode": "live""#); assert!(!c.p.mk2.lv.on && err(&c).contains("caps file"), "{}", err(&c));
    // NEVER BESIDE SELLER2 OR SWEEP: neither knows us: ours does not start, and goes back to log when one of them is live; not up again by itself
    let mut c = ctx("two"); c.p.sw1.lv.on = true; key(&mut c, r#""mk2_mode": "log""#); ready(&mut c); key(&mut c, r#""mk2_mode": "live""#); assert!(!c.p.mk2.lv.on && err(&c).contains("SWEEP is live")); c.p.sw1.lv.on = false; for _ in 0..3 { again(&mut c); } assert!(!c.p.mk2.lv.on, "not by itself");
    key(&mut c, r#""mk2_mode": "log""#); key(&mut c, r#""mk2_mode": "live""#); assert!(c.p.mk2.lv.on); c.p.sl2.lv.on = true; again(&mut c); assert!(!c.p.mk2.lv.on && c.p.mk2.lv.held && c.ev("mk2_budget").pop().unwrap()["what"] == "SELLER2 is live"); c.p.sl2.lv.on = false; for _ in 0..3 { again(&mut c); } assert!(!c.p.mk2.lv.on);
    for t in ["opt", "need", "wait", "cx", "fl", "one", "dmg", "two"] { done(t); }
}

/// THE MOST THAT IS OUT AT ONCE: two coins whose tries can still land, never three, never over "mk2_out_cap"; both land: two positions, no third try while anything is held; the loss cap and the buys a day count what is in the air
#[test]
fn dip115_live_the_most_sol_out_at_once() {
    let _acct = acct_lock();
    for (k, (cap, fit)) in [("0.49", 1usize), ("0.98", 2), ("2.0", 2)].into_iter().enumerate() {
        let tag = format!("air{k}"); let mut c = live(&tag, &format!(r#""mk2_out_cap": {cap}"#)); let mut z = c.token(90, 1000, &[]); let v: Vec<Tk> = (0..4).map(|i| coin(&mut c, 20 + i, 1000, &[])).collect(); let max = (cap.parse::<f64>().unwrap() * 1e9).round() as u64;
        // three of one slot; two of the next slot beside those that can still land
        give(&mut c, &mut z, 1003, v[..3].iter().map(|t| pick(t, 1004)).collect()); assert_eq!(c.p.armed.len(), fit, "{cap}"); if fit == 1 { assert_eq!(skip(&c, &v[1].mint), "in_the_air"); }
        give(&mut c, &mut z, 1004, vec![pick(&v[3], 1005)]); assert_eq!(skip(&c, &v[3].mint), "in_the_air", "what was for 1004 may still land"); give(&mut c, &mut z, 1005, vec![pick(&v[3], 1006)]); assert!(c.p.armed.contains_key(&v[3].mint), "{}", skip(&c, &v[3].mint));
        assert!(c.p.mk2.lv.n.most <= max && c.p.mk2.lv.n.coins as usize == fit); c.clock(&mut z, 1006, 1012);
        // a big one beside a small one: only where both fit; it is not made smaller, the next one may have the place
        give(&mut c, &mut z, 1012, vec![pick(&v[0], 1013), big(&v[1], 1013), pick(&v[2], 1013)]); assert!(c.p.armed.contains_key(&v[0].mint)); assert_eq!((c.p.armed.contains_key(&v[1].mint), c.p.armed.contains_key(&v[2].mint)), (cap == "2.0", cap == "0.98"), "{cap}"); c.clock(&mut z, 1013, 1019);
        if cap == "2.0" {
            let s = 1023; let (mut a, mut b) = (coin(&mut c, 31, 1020, &[]), coin(&mut c, 32, 1020, &[])); c.clock(&mut z, 1021, 1022); give(&mut c, &mut z, s, vec![big(&a, s + 1), pick(&b, s + 1)]); let (wa, wb) = (c.p.armed[&a.mint], c.p.armed[&b.mint]); let (sa, sb) = (c.attempt(wa, a.mint, s), c.attempt(wb, b.mint, s));
            let e = a.sell_tok(H, pct(5.0)); tb(&mut c, s + 1, 5, e, HA, 0); c.fill(&mut a, sa, s + 1, 9, 980_000_000); let e = b.sell_tok(H, pct(5.0)); tb(&mut c, s + 1, 15, e, HA, 0); c.fill(&mut b, sb, s + 1, 19, 480_000_000);
            assert!(c.p.pos.len() == 2 && c.p.pos.values().map(|p| p.spend).sum::<u64>() == 1_490_000_000); assert_eq!(c.p.mk2.lv.caps.as_ref().unwrap().fills, 2); give(&mut c, &mut z, s + 1, vec![pick(&v[2], s + 2)]); assert_eq!(skip(&c, &v[2].mint), "position_open"); c.clock(&mut z, s + 2, s + 4); assert!(c.p.pos.values().all(|p| p.exit.map(|x| x.0) == Some("mk2-quiet")));
        }
        done(&tag);
    }
    let mut c = live("airl", r#""mk2_loss_cap": 1.4"#); let mut z = c.token(90, 1000, &[]); let v: Vec<Tk> = (0..2).map(|i| coin(&mut c, 20 + i, 1000, &[])).collect(); arm(&mut c, &mut z, &v[0], 1004); c.p.mk2.lv.caps.as_mut().unwrap().realized = -500 * M; give(&mut c, &mut z, 1003, vec![pick(&v[1], 1004)]); assert_eq!(skip(&c, &v[1].mint), "caps"); again(&mut c); assert!(!c.p.mk2.lv.on, "a buy of the size cap does not fit under it any more: the next tick ends it");
    let mut c = live("aird", r#""mk2_buys_day": 1"#); let mut z = c.token(90, 1000, &[]); let v: Vec<Tk> = (0..2).map(|i| coin(&mut c, 20 + i, 1000, &[])).collect(); give(&mut c, &mut z, 1003, vec![pick(&v[0], 1004), pick(&v[1], 1004)]); assert!(c.p.armed.contains_key(&v[0].mint)); assert_eq!(skip(&c, &v[1].mint), "caps");
    // the same coin in the next slot is no second buy
    let mut c = live("airs", r#""mk2_out_cap": 0.49, "mk2_buys_day": 1"#); let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 20, 1000, &[]); let w = arm(&mut c, &mut z, &t, 1004); give(&mut c, &mut z, 1004, vec![pick(&t, 1005)]); assert_eq!((c.p.wins[&w].en_slot, c.p.mk2.lv.n.most, c.p.mk2.lv.n.coins), (1005, 490_000_000, 1));
    for t in ["airl", "aird", "airs"] { done(t); }
}

/// a pick becomes one window with the pick's own limit, size and share, 13 tries; the next slot joins it; its end
#[test]
fn dip115_live_a_pick_its_window_and_its_end() {
    let _acct = acct_lock();
    let mut c = live("pick", ""); let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 1, 1000, &[]); c.clock(&mut z, 1001, 1002);
    let w = arm(&mut c, &mut z, &t, 1004); let g = shots(&c, w); let s = g.shots.last().unwrap();
    assert_eq!((s.slot, s.acct, s.b, s.n, s.sent, s.stop, s.dl), (1004, HA, (pct(5.0) as f64 * 0.99).floor() as u64, 13, 0, None, 0), "good for its own slot only");
    let lim = |l: f64, spend: u64| pl::limit_min_out(t.v, t.t, spend, arbx::presend::fee_rate(95, 30), l).unwrap().0; assert!(s.min_out.abs_diff(lim(0.15, 490_000_000)) <= 2 && s.min_out > lim(0.10, 490_000_000), "the rule's limit: the price must have fallen that far");
    { let l = c.p.sh.wins.lock().unwrap(); let q = l.iter().find(|q| q.id == w).unwrap(); assert_eq!((q.spend, q.en_slot, q.rearm), (490_000_000, 1004, true)); }
    let a = c.ev("presend_live_arm").pop().unwrap(); assert_eq!((a["kind"].as_str(), a["markhor2"]["limit"].as_f64(), a["markhor2"]["tries"].as_u64(), a["spend"].as_u64()), (Some("mk2"), Some(0.15), Some(13), Some(490_000_000)), "{a}");
    let q = c.last("mk2_slot", &t.mint); assert_eq!((q["slot"].as_u64(), q["w"].as_u64(), q["size"].as_f64(), q["expected"].as_f64()), (Some(1004), Some(w), Some(0.49), Some(0.01)));
    // the next coin-slot joins it; one that wants more signs with the opening's size, one that wants less is left
    give(&mut c, &mut z, 1004, vec![big(&t, 1005)]); let s = g.shots.last().unwrap(); assert_eq!((c.p.armed[&t.mint], c.p.wins[&w].en_slot, s.slot, c.p.mk2.lv.n.slots, c.p.x90.arms[MK2].n.live_arms), (w, 1005, 1005, 2, 1)); assert!(is_mk2_id(w) && w == MK0 + 1); assert!(s.min_out.abs_diff(lim(0.15, 490_000_000)) <= 2);
    c.clock(&mut z, 1005, 1007); assert!(!c.p.armed.contains_key(&t.mint) && ["expired", "lapsed"].contains(&why(&c, w).as_str()) && c.p.mk2.lv.win.is_empty() && g.shots.alive(1005).is_some(), "{}", why(&c, w));
    give(&mut c, &mut z, 1007, vec![big(&t, 1008)]); let w = c.p.armed[&t.mint]; assert!(c.p.sh.wins.lock().unwrap().iter().find(|q| q.id == w).unwrap().spend == S); give(&mut c, &mut z, 1008, vec![pick(&t, 1009)]); assert_eq!(skip(&c, &t.mint), "window_is_bigger"); c.clock(&mut z, 1009, 1012);
    // THE SIZE CAP: every buy at the cap when the cap is 0.49 or less, the forecast's below it; a pick above it is cut
    for (cap, small, large) in [("0.2", 200_000_000u64, 200_000_000u64), ("0.49", 490_000_000, 490_000_000), ("0.7", 490_000_000, 700_000_000), ("1.0", 490_000_000, 1_000_000_000)] {
        go_live(&mut c, &format!(r#""mk2_size_cap": {cap}"#)); let s0 = c.p.sh.cur_slot() + 3;
        for (i, (y, want)) in [(pick(&t, s0 + 1), small), (big(&t, s0 + 5), large)].into_iter().enumerate() { let s = s0 + 4 * i as u64; give(&mut c, &mut z, s, vec![y]); let w = c.p.armed.get(&t.mint).copied().unwrap_or_else(|| panic!("{}", skip(&c, &t.mint))); assert_eq!(c.p.sh.wins.lock().unwrap().iter().find(|q| q.id == w).unwrap().spend, want, "{cap}"); c.clock(&mut z, s + 1, s + 3); }
    }
    // (the run's own per-buy cap wins over ours)
    c.p.cfg.size_cap = 100_000_000; assert_eq!(c.p.mk2_top(), 100_000_000);
    let fin = c.p.finish(1100, None); let l = &fin["dip115_markhor2"]["live"]; assert!(l["slots"].as_u64() == Some(11) && l["caps"]["fills"] == 0 && l["held"] == false && l["windows"] == 10, "{l}"); assert_eq!(c.p.wid, 0, "the run's own counter of windows never moved");
    done("pick");
}

/// every reason for no try; a reason of the coin alone lets the next in the list have the slot
#[test]
fn dip115_live_no_try_and_the_next_in_the_list() {
    let _acct = acct_lock();
    let mut c = live("skip", ""); let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 1, 1000, &[]); let t2 = coin(&mut c, 2, 1000, &[]); let sc = std::cell::Cell::new(1003u64);
    let q = |c: &mut Ctx, z: &mut Tk, f: &dyn Fn(&mut YesM)| { let s = sc.get(); let mut p = pick(&t, s + 1); f(&mut p); give(c, z, s, vec![p, pick(&t2, s + 1)]); let r = (skip(c, &t.mint), c.p.armed.contains_key(&t2.mint)); assert!(!c.p.armed.contains_key(&t.mint)); c.clock(z, s + 1, s + 4); sc.set(s + 4); r };
    let next = |w: &str| (w.to_string(), true); let all = |w: &str| (w.to_string(), false);
    assert_eq!(q(&mut c, &mut z, &|p| p.slot -= 1), all("late"));
    // an unknown holder; a bag that is smaller than the notes count, or bigger; a bag that is gone
    assert_eq!(q(&mut c, &mut z, &|p| p.holder = X), next("no_balance")); assert_eq!(q(&mut c, &mut z, &|p| p.bag = pct(6.0) as f64), next("sale_seen")); assert_eq!(q(&mut c, &mut z, &|p| p.bag = pct(4.0) as f64), next("other_balance")); assert_eq!(q(&mut c, &mut z, &|p| p.bag = pct(5.0) as f64 * 1.002), next("sale_seen"));
    // THE RULE'S OWN: a holder or a launcher that cost 0.8 SOL today is left alone; not with 0.79, not another day
    c.p.mk2.lv.day = 5; for (i, g) in [7u64, 8].into_iter().enumerate() { c.p.mk2.lv.by[i].insert(g, -0.81); assert_eq!(q(&mut c, &mut z, &|p| p.size = 0.49), ("cost_too_much".into(), false), "they hold the second coin too"); c.p.mk2.lv.by[i].insert(g, -0.79); }
    { let s = sc.get(); give(&mut c, &mut z, s, vec![pick(&t, s + 1)]); assert!(c.p.armed.contains_key(&t.mint)); c.clock(&mut z, s + 1, s + 4); c.p.mk2.lv.by[0].insert(7, -3.0); give(&mut c, &mut z, s + 4, vec![YesM { day: 6, ..pick(&t, s + 5) }]); assert!(c.p.armed.contains_key(&t.mint) && c.p.mk2.lv.by[0].is_empty()); c.clock(&mut z, s + 5, s + 8); sc.set(s + 8); }
    assert_eq!(q(&mut c, &mut z, &|p| p.v = f64::NAN), next("untradeable")); assert_eq!(q(&mut c, &mut z, &|p| p.v = 0.0), next("untradeable")); assert_eq!(q(&mut c, &mut z, &|p| p.v = START_MAX), next("near_end")); assert_eq!(q(&mut c, &mut z, &|p| p.size = 0.0), all("no_size"));
    // a coin again: not before the third slot behind its sale is over
    for (d, w) in [(1u64, true), (2, true), (3, false)] { let s = sc.get(); c.p.mk2.lv.sold.push_back((t.mint, s + 1 - d - 1)); give(&mut c, &mut z, s, vec![pick(&t, s + 1)]); assert_eq!(!c.p.armed.contains_key(&t.mint), w || GAP as u64 >= d + 1, "{d}"); c.p.mk2.lv.sold.clear(); c.clock(&mut z, s + 1, s + 4); sc.set(s + 4); }
    // the room under the loss cap and the buys a day: for every coin the same
    c.p.mk2.lv.caps.as_mut().unwrap().realized = -(3_000 - 480) * M; assert_eq!(q(&mut c, &mut z, &|_| {}), all("caps")); c.p.mk2.lv.caps.as_mut().unwrap().realized = 0; go_live(&mut c, "");
    c.p.sh.pause_pos.store(true, Ordering::Relaxed); assert_eq!(q(&mut c, &mut z, &|_| {}), all("position_open")); c.p.sh.pause_pos.store(false, Ordering::Relaxed);
    // the blocklist
    let f = std::env::temp_dir().join(format!("dip115_{}_bl.json", std::process::id())); std::fs::write(&f, serde_json::to_vec(&serde_json::json!({"version": 1, "wallets": [{"w": b58(&H), "why": "test"}]})).unwrap()).unwrap(); c.p.bl = Some(psblock::Blocklist::load(f.to_str().unwrap()).unwrap());
    assert_eq!(q(&mut c, &mut z, &|_| {}), ("blocklist:holder".into(), false), "he holds the second coin too"); let s = sc.get();
    c.p.bl = None; std::fs::remove_file(f).unwrap(); key(&mut c, r#""mk2_mode": "live""#); c.clock(&mut z, s + 1, s + 4); let s = s + 4;
    // two good ones: both, the rule has two positions; a third not. A list that the notes gave before "log" is not taken
    let t3 = coin(&mut c, 3, s, &[]); give(&mut c, &mut z, s, vec![pick(&t2, s + 1), pick(&t, s + 1), pick(&t3, s + 1)]); assert!(c.p.armed.contains_key(&t2.mint) && c.p.armed.contains_key(&t.mint) && !c.p.armed.contains_key(&t3.mint)); assert_eq!((c.p.mk2.lv.n.coins, c.p.mk2.lv.n.most), (2, 980_000_000)); c.clock(&mut z, s + 1, s + 4); let s = s + 4;
    put(&c, vec![pick(&t, s + 1)]); key(&mut c, r#""mk2_mode": "log""#); c.clock(&mut z, s, s); assert!(c.p.armed.is_empty() && c.p.mk2.sh.n_offers.load(Ordering::Relaxed) == 0); key(&mut c, r#""mk2_mode": "live""#);
    // the run stops
    c.p.stop("test_stop"); c.drain(); let t4 = coin(&mut c, 4, s + 9, &[]); c.clock(&mut z, s + 9, s + 11); give(&mut c, &mut z, s + 11, vec![pick(&t4, s + 12)]); assert_eq!(skip(&c, &t4.mint), "stopped");
    done("skip");
}

/// T2, RA, BOTH, SELLER and SELLER 3 come first
#[test]
fn dip115_live_who_goes_first() {
    let _acct = acct_lock();
    let mut c = live("prio", ""); let mut z = c.token(90, 1000, &[]);
    // T2 arms on the coin: ours ends there; a T2 window's coin is never ours. T2's number is the run's first: ours took none
    let mut t1 = coin(&mut c, 1, 1000, &[(G, 3.0)]); let w1 = arm(&mut c, &mut z, &t1, 1004); let g1 = shots(&c, w1); let e = t1.buy_tok(X, pct(6.0)); c.tx(1003, 905, vec![e], vec![]); let wt = c.p.armed[&t1.mint];
    assert!(wt == 1 && c.p.x90_arm_of(wt).is_none() && why(&c, w1) == "superseded" && g1.shots.alive(1004).is_some()); give(&mut c, &mut z, 1005, vec![pick(&t1, 1006)]); assert_eq!((skip(&c, &t1.mint).as_str(), c.p.armed[&t1.mint]), ("overlap_armed:t2", wt));
    // RA looks at the coin in 1015: none for 1015; its window comes and the coin is RA's
    let mut t2 = coin(&mut c, 2, 1010, &[(G, 8.0), (BAD, 7.0)]); let d = t2.sell_tok(BAD, pct(7.0)); c.tx(1012, 5, vec![d], vec![]); c.clock(&mut z, 1013, 1013); let w2 = arm(&mut c, &mut z, &t2, 1014);
    give(&mut c, &mut z, 1014, vec![pick(&t2, 1015)]); assert_eq!(skip(&c, &t2.mint), "ra_looks"); c.clock(&mut z, 1015, 1015); let wr = c.p.armed[&t2.mint]; assert!(wr != w2 && !is_mk2_id(wr) && c.p.rearm_w(wr) && c.p.x90_arm_of(wr).is_none()); give(&mut c, &mut z, 1015, vec![pick(&t2, 1016)]); assert_eq!(skip(&c, &t2.mint), "overlap_armed:rearm");
    // every other arm's live gate ends ours, by a name that says who; a gate that only logs passes over it
    let ls = |c: &Ctx| { let l = c.launches.clone(); move |m: &Pk| l.get(m).cloned() }; sl1_live(&mut c); let mut s0 = 1030;
    for (a, w) in [(SR1, "superseded"), (SL2, "superseded"), (SW1, "superseded"), (SL3, "seller3_first"), (SL1, "seller_first")] {
        let t = coin(&mut c, 40 + a as u8, s0, &[]); let w4 = arm(&mut c, &mut z, &t, s0 + 4); let lo = ls(&c); if a == SR1 { assert!(c.p.x90_gate(a, &t.mint, s0 + 3, t.v, false, &lo, &|_| false).is_ok()); } assert_eq!(c.p.armed.get(&t.mint), Some(&w4));
        c.p.x90.arms[a].k.max_windows = 3; assert!(c.p.x90_gate(a, &t.mint, s0 + 3, t.v, true, &lo, &|_| false).is_ok(), "{a}"); c.drain(); assert!(!c.p.armed.contains_key(&t.mint) && why(&c, w4) == w && c.p.mk2.lv.win.is_empty(), "{a} {}", why(&c, w4)); c.clock(&mut z, s0 + 5, s0 + 7); s0 += 10;
    }
    // our tries that can still land: nobody waits for them but we
    let t = coin(&mut c, 5, 1080, &[]); let w = arm(&mut c, &mut z, &t, 1084); shots(&c, w).out.store(1084, Ordering::SeqCst); let lo = ls(&c); let gate = |c: &mut Ctx, a: usize| c.p.x90_gate(a, &t.mint, 1083, t.v, true, &lo, &|_| false).err().map(|e| e.0);
    assert_eq!((gate(&mut c, SL1), gate(&mut c, SR1), gate(&mut c, SL3), gate(&mut c, MK2)), (None, None, None, Some("blocked_inflight"))); c.clock(&mut z, 1085, 1087); assert_eq!(gate(&mut c, MK2), None);
    // SELLER's pick on OUR coin: its window, ours ends; on ANOTHER coin: ours ends too, and nothing of ours goes out while its tries can land
    let t = coin(&mut c, 7, 1090, &[]); let w = arm(&mut c, &mut z, &t, 1094); let g = shots(&c, w); give1(&mut c, &mut z, 1093, &t); let w1 = c.p.armed[&t.mint];
    assert!(c.p.x90_arm_of(w1) == Some(SL1) && why(&c, w) == "seller_first" && g.shots.alive(1094).is_some() && c.p.mk2.lv.win.is_empty(), "{}", why(&c, w)); give(&mut c, &mut z, 1093, vec![pick(&t, 1094)]); assert_eq!((skip(&c, &t.mint).as_str(), c.p.armed[&t.mint]), ("seller_first", w1));
    c.clock(&mut z, 1094, 1099); let (a, b) = (coin(&mut c, 8, 1100, &[]), coin(&mut c, 9, 1100, &[])); let w = arm(&mut c, &mut z, &a, 1104); give1(&mut c, &mut z, 1103, &b); assert!(c.p.x90_arm_of(c.p.armed[&b.mint]) == Some(SL1) && !c.p.armed.contains_key(&a.mint) && why(&c, w) == "seller_first");
    give(&mut c, &mut z, 1104, vec![pick(&a, 1105)]); assert_eq!(skip(&c, &a.mint), "seller_in_flight"); c.clock(&mut z, 1105, 1107); give(&mut c, &mut z, 1107, vec![pick(&a, 1108)]); assert!(c.p.armed.contains_key(&a.mint), "{}", skip(&c, &a.mint)); done("prio");
    // SELLER 3 live beside it: the same, on our coin and on another; its own window, number and size are what they are without us; a position of its keeps us out
    let mut c = live("pri3", ""); sl3_live(&mut c); let mut z = c.token(90, 1000, &[]); let (a, b) = (coin(&mut c, 1, 1000, &[]), coin(&mut c, 2, 1000, &[]));
    let w = arm(&mut c, &mut z, &a, 1004); give3(&mut c, &mut z, 1003, &a); let w3 = c.p.armed[&a.mint]; assert!(w3 == 1 && c.p.x90_arm_of(w3) == Some(SL3) && why(&c, w) == "seller3_first" && c.p.mk2.lv.win.is_empty(), "{w3} {}", why(&c, w)); give(&mut c, &mut z, 1003, vec![pick(&a, 1004), pick(&b, 1004)]); assert_eq!((skip(&c, &a.mint).as_str(), c.p.armed.contains_key(&b.mint)), ("seller3_first", false));
    c.clock(&mut z, 1004, 1008); let w = arm(&mut c, &mut z, &a, 1009); give3(&mut c, &mut z, 1008, &b); assert!(c.p.armed[&b.mint] == 2 && !c.p.armed.contains_key(&a.mint) && why(&c, w) == "seller3_first"); give(&mut c, &mut z, 1009, vec![pick(&a, 1010)]); assert_eq!(skip(&c, &a.mint), "seller3_in_flight");
    c.clock(&mut z, 1010, 1012); give(&mut c, &mut z, 1012, vec![pick(&a, 1013)]); assert!(c.p.armed.contains_key(&a.mint), "{}", skip(&c, &a.mint)); assert_eq!((c.p.wid, c.p.mk2.lv.wid), (2, 3), "two counters");
    // a list of SELLER 3 that waits is looked at first
    let x = arbx::feeds::ExecInfo { index: 700, fee: 5_000, ok: true, trades: vec![], creates: vec![], mayhem: false }; c.clock(&mut z, 1013, 1016); put(&c, vec![pick(&a, 1017)]); let lo = ls(&c); for (n, there) in [(1, false), (0, true)] { c.p.sl2.sh.s3.n_yes.store(n, Ordering::Release); c.p.mk2_lv_exec(1016, &x, &lo, &|_| false); assert_eq!(c.p.armed.contains_key(&a.mint), there, "{n}"); }
    done("pri3");
}

/// his sale stops the tries; a fill: its own caps file, no price exit, sold behind two quiet slots; the other arms' counts are not touched; a restart goes on with them; THE FEE CAP
#[test]
fn dip115_live_sale_fill_exit_and_caps() {
    let _acct = acct_lock();
    let mut c = live("fill", ""); sl1_live(&mut c); let mut z = c.token(90, 1000, &[]);
    let mut t0 = coin(&mut c, 1, 1000, &[(X, 3.0)]); let w = arm(&mut c, &mut z, &t0, 1004); let g = shots(&c, w); let e = t0.sell_tok(X, pct(3.0)); c.tx(1003, 905, vec![e], vec![]); assert_eq!((g.shots.alive(1004), c.p.mk2.lv.n.sales), (None, 0));
    let e = t0.sell_tok(H, pct(2.0)); tb(&mut c, 1003, 906, e, HA, pct(3.0)); assert_eq!((g.shots.alive(1004).is_some(), c.p.mk2.lv.n.sales), (true, 1)); c.clock(&mut z, 1004, 1008);
    let mut t = coin(&mut c, 2, 1010, &[]); let (w, pid) = fill(&mut c, &mut z, &mut t, 1014); let r = c.ev("presend_live_fill").pop().unwrap(); assert_eq!((r["kind"].as_str(), c.p.pos[&t.mint].spend), (Some("mk2"), 490_000_000), "{r}");
    assert_eq!((c.p.rx62_exit(pid), c.p.mk2.lv.q.len(), c.p.sl1.lv.caps.as_ref().unwrap().fills), (Some((26, 60_000)), 1, 0)); let k = caps("fill"); assert_eq!((k.fills, k.buys.len(), k.open.len(), k.open[0].1), (1, 1, 1, 490_000_000));
    let b = coin(&mut c, 3, 1014, &[]); give(&mut c, &mut z, 1014, vec![pick(&b, 1015)]); assert_eq!(skip(&c, &b.mint), "position_open");
    c.p.cfg.dump_exit = Some((1, 1, 0.0)); c.p.d43.dx_live = true; let e = t.buy(X, 20 * S); c.tx(1015, 3, vec![e], vec![]); for i in 0..4 { let q = t.sell_tok(X, pct(5.0)); c.tx(1015, 4 + i, vec![q], vec![]); }
    c.clock(&mut z, 1016, 1017); assert!(c.p.pos[&t.mint].exit.is_none(), "no price exit"); c.clock(&mut z, 1018, 1018); let x = c.ev("presend_live_exit").pop().expect("two whole slots without a buy"); assert_eq!((x["why"].as_str(), x["kind"].as_str(), x["w"].as_u64()), (Some("mk2-quiet"), Some("mk2"), Some(w)), "{x}"); assert!(c.cmds.iter().any(|x| matches!(x, Cmd::Sell { .. })));
    close(&mut c, &t.mint, w, pid, 1018, -30 * M); let Some(Cmd::Realized { wd: Some((kind, _, tag)), .. }) = c.cmds.iter().find(|x| matches!(x, Cmd::Realized { .. })).cloned() else { panic!("{:?}", c.cmds) }; assert_eq!((kind, tag["name"].as_str()), ("mk2", Some("MARKHOR 2")));
    assert!(c.p.x90_failed(w, 81_480)); c.p.mk2_lv_tick(); c.drain(); let k = caps("fill"); let k1 = c.p.sl1.lv.caps.clone().unwrap(); assert_eq!((k.fills, k.fees, k.realized, k.open.len()), (1, 81_480, -30 * M, 0)); assert_eq!((k1.fills, k1.fees, k1.realized), (0, 0, 0)); assert!(c.p.sl2.lv.caps.is_none() && c.p.sl3.lv.caps.is_none(), "SELLER2 and SELLER 3 have none");
    // the coin we just sold: again from the third slot behind the sale on
    let e = t.buy_tok(H, pct(5.0)); tb(&mut c, 1019, 5, e, HA, pct(5.0)); c.clock(&mut z, 1019, 1019); give(&mut c, &mut z, 1019, vec![pick(&t, 1020)]); assert_eq!(skip(&c, &t.mint), "just_sold"); c.clock(&mut z, 1020, 1021); give(&mut c, &mut z, 1021, vec![pick(&t, 1022)]); assert_eq!(skip(&c, &t.mint), "just_sold", "the sale was seen over in 1019"); std::thread::sleep(Duration::from_millis(310)); c.p.atas.remove(&t.mint); give(&mut c, &mut z, 1022, vec![pick(&t, 1023)]); assert!(c.p.armed.contains_key(&t.mint), "{}", skip(&c, &t.mint));
    // THE LONGEST HOLD, THE CURVE'S END
    c.clock(&mut z, 1024, 1026); let mut t = coin(&mut c, 5, 1030, &[]); let (w, pid) = fill(&mut c, &mut z, &mut t, 1034); for s in 1035..=1059 { let e = t.buy([0x2E; 32], 1_000_000); c.tx(s, 5, vec![e], vec![]); assert_eq!(c.p.pos[&t.mint].exit.is_none(), s < 1059, "{s}"); } assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), Some("mk2-cap")); close(&mut c, &t.mint, w, pid, 1060, 0);
    // THE ENGINE STARTS AGAIN in the same run
    let mut c = { let k = caps_file("fill"); let b = std::fs::read(&k).unwrap(); let mut c = ctx("fill2"); std::fs::write(caps_file("fill2"), b).unwrap(); go_live(&mut c, ""); c }; let k = c.p.mk2.lv.caps.clone().unwrap(); assert_eq!((k.starts, k.fills, k.fees, k.realized, k.buys.len()), (2, 2, 81_480, -30 * M, 2));
    // THE FEE CAP: this arm alone goes back to log and is held; SELLER trades on
    sl1_live(&mut c); let t9 = coin(&mut c, 9, 1100, &[]); let mut z = c.token(91, 1100, &[]); let w9 = arm(&mut c, &mut z, &t9, 1104);
    assert!(c.p.x90_failed(w9, 299_918_519)); c.p.mk2_lv_tick(); assert!(c.p.mk2.lv.on, "one lamport under it"); assert!(c.p.x90_failed(w9, 1)); c.p.mk2_lv_tick(); c.drain(); assert_eq!((c.p.mk2.lv.on, c.p.mk2.lv.held, c.p.x90.arms[MK2].budget, c.p.mk2.sh.want.load(Ordering::Relaxed), c.p.sl1.mode, mode(&c).as_str()), (false, true, Some("mk2_fee_cap"), false, M3::Live, "log"));
    assert!(!c.p.armed.contains_key(&t9.mint)); let b = c.ev("mk2_budget").pop().unwrap(); assert_eq!((b["why"].as_str(), b["fills"].as_u64()), (Some("mk2_fee_cap"), Some(2))); assert!(c.lines.iter().any(|l| l.contains("MARKHOR 2 CURVE STOPPED")));
    for _ in 0..3 { again(&mut c); } key(&mut c, r#""mk2_mode": "live""#); assert!(!c.p.mk2.lv.on, "held until the file says log once"); key(&mut c, r#""mk2_mode": "log""#); key(&mut c, r#""mk2_mode": "live""#); assert!(!c.p.mk2.lv.on && err(&c).contains("a limit is reached: mk2_fee_cap"), "{}", err(&c));
    // a higher cap, by the switch: log, then live: it goes on, with the true totals
    key(&mut c, r#""mk2_mode": "log", "mk2_fee_cap": 2.0"#); key(&mut c, r#""mk2_mode": "live", "mk2_fee_cap": 2.0"#); assert!(c.p.mk2.lv.on && c.p.mk2.lv.caps.as_ref().unwrap().fees == 300_000_000);
    done("fill"); done("fill2");
}

/// what no other test asks: the tries over 8 are "extra" ones; a yes-list from before the switch is not used after it; SELLER's waiting pick is looked at first; another arm's position keeps us out
#[test]
fn dip115_live_small_print() {
    let _acct = acct_lock();
    let mut c = live("small", ""); let mut z = c.token(90, 1000, &[]); let m = &c.p.sh.f47.morem; assert!(m.is_on() && !m.extra(8) && m.extra(9) && m.lanes() == 0);
    let t = coin(&mut c, 1, 1000, &[]); put(&c, vec![pick(&t, 1004)]); for w in ["log", "live"] { key(&mut c, &format!(r#""mk2_mode": "{w}""#)); } assert!(c.p.mk2.lv.on); c.clock(&mut z, 1003, 1003); assert_eq!((c.p.mk2.lv.n.picks, c.p.armed.len()), (0, 0));
    sl1_live(&mut c); let x = arbx::feeds::ExecInfo { index: 700, fee: 5_000, ok: true, trades: vec![], creates: vec![], mayhem: false }; put(&c, vec![pick(&t, 1005)]); c.clock(&mut z, 1004, 1004); assert_eq!(c.p.armed.len(), 1);
    let t = coin(&mut c, 2, 1010, &[]); c.clock(&mut z, 1013, 1013); put(&c, vec![pick(&t, 1014)]); let l = c.launches.clone(); let lo = move |m: &Pk| l.get(m).cloned();
    for (n, there) in [(1, false), (0, true)] { c.p.sl1.sh.n_picks.store(n, Ordering::Release); c.p.mk2_lv_exec(1013, &x, &lo, &|_| false); assert_eq!(c.p.armed.contains_key(&t.mint), there, "{n} picks of SELLER wait: {}", { c.drain(); skip(&c, &t.mint) }); }
    let mut a = coin(&mut c, 3, 1020, &[(G, 3.0)]); let e = a.buy_tok(X, pct(6.0)); c.tx(1023, 905, vec![e], vec![]); let w = c.p.armed[&a.mint]; assert!(c.p.x90_arm_of(w).is_none()); let sig = c.attempt(w, a.mint, 1023); c.fill(&mut a, sig, 1024, 9, 290_000_000); assert!(c.p.pos.contains_key(&a.mint));
    let b = coin(&mut c, 4, 1025, &[]); give(&mut c, &mut z, 1027, vec![pick(&b, 1028)]); assert_eq!((skip(&c, &b.mint).as_str(), c.p.armed.len()), ("position_open", 0));
    // the engine's own look at its start line knows the option, and no word like it
    let a = |f: &str| crate::check_flags(&["snipe_engine", "--presend-live", f, "on"].map(String::from)); assert!(a(FLAG).is_ok(), "{:?}", a(FLAG)); assert!(a("--presend-live-markhor2").is_err() && super::super::BLSFLAGS.contains(&FLAG)); for x in ["yes", "live", "", "1"] { assert!(open(Some(x)).unwrap_err().contains("on | off")); } assert!(!open(None).unwrap() && !open(Some("off")).unwrap());
    done("small");
}

/// RA or BOTH want the coin we hold: sold at once; the curve's end sells; a window that came behind ours owns the tokens a read finds
#[test]
fn dip115_live_the_other_ways_out() {
    let _acct = acct_lock();
    let mut c = live("both", ""); let mut z = c.token(90, 1000, &[]); let mut t = coin(&mut c, 12, 1080, &[]); let (w, pid) = fill(&mut c, &mut z, &mut t, 1084); let l = c.launches.clone(); let lo = move |m: &Pk| l.get(m).cloned();
    for (live, x) in [(false, None), (true, Some("mk2-yield"))] { assert_eq!(c.p.x90_gate(SR1, &t.mint, 1084, t.v, live, &lo, &|_| false).unwrap_err().0, "blocked_position"); c.clock(&mut z, 1084, 1084); assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), x); } close(&mut c, &t.mint, w, pid, 1086, 0);
    for (tag, y) in [("ya", true)] {
        let mut c = live(tag, ""); let mut z = c.token(90, 1000, &[]); let mut t = c.token(1, 1000, &[(G, 8.0)]); let e = t.buy_tok(H, pct(7.0)); tb(&mut c, 1000, 50, e, HA, pct(7.0));
        let mut y3 = pick(&t, 1004); y3.bag = pct(7.0) as f64; give(&mut c, &mut z, 1003, vec![y3]); let w = c.p.armed[&t.mint]; let sig = c.attempt(w, t.mint, 1003); let e = t.sell_tok(H, pct(7.0)); tb(&mut c, 1004, 5, e, HA, 0); c.fill(&mut t, sig, 1004, 9, 480_000_000);
        for s in 1005..=1006 { let e = t.buy([0x2E; 32], 1_000_000); c.tx(s, 5, vec![e], vec![]); } assert!(c.p.pos[&t.mint].exit.is_none()); let e = t.buy([0x2E; 32], 1_000_000); c.tx(1007, 5, vec![e], vec![]); assert_eq!((c.p.pos[&t.mint].exit.map(|x| x.0), c.p.mk2.lv.n.yields), (y.then_some("mk2-yield"), y as u64)); done(tag);
    }
    let mut c = live("end", ""); let mut z = c.token(90, 1000, &[]); let mut t = coin(&mut c, 2, 1010, &[]); fill(&mut c, &mut z, &mut t, 1014); let e = t.buy(X, 90 * S); c.tx(1015, 3, vec![e], vec![]); assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), Some("mk2-curve-end"));
    let mut c = live("own", ""); let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 1, 1000, &[]); let w = arm(&mut c, &mut z, &t, 1004); assert_eq!(c.p.mk2_lv_whose(&t.mint), 0, "no try went out"); c.p.x90.arms[MK2].live.get_mut(&w).unwrap().sent = 1; assert_eq!(c.p.mk2_lv_whose(&t.mint), w);
    { let q = coin(&mut c, 2, 1005, &[]); let w2 = arm(&mut c, &mut z, &q, 1009); assert_eq!((c.p.mk2_lv_whose(&t.mint), c.p.win_behind(&t.mint, w)), (w, false)); let mut x = c.p.wins.remove(&w2).unwrap(); x.mint = t.mint; x.id = 3; c.p.wins.insert(3, x); assert_eq!(c.p.mk2_lv_whose(&t.mint), 0, "a window of another arm, armed later, with a smaller number"); assert!(!c.p.win_behind(&t.mint, 3) && c.p.win_behind(&t.mint, 2)); c.p.wins.remove(&3); }
    { let q = coin(&mut c, 3, 1020, &[]); let w = arm(&mut c, &mut z, &q, 1024); c.p.x90.arms[MK2].live.get_mut(&w).unwrap().sent = 1; assert_eq!(c.p.mk2_lv_whose(&q.mint), w); c.p.disarm(w, "superseded"); assert_eq!(c.p.mk2_lv_whose(&q.mint), 0); }
    for t in ["both", "end", "own"] { done(t); }
}

/// THE LOSS CAP, THE BUYS A DAY, a caps file that cannot be written, dead notes, SELLER2 off: back to log, said once, never up again by itself
#[test]
fn dip115_live_every_stop_goes_back_to_log() {
    let _acct = acct_lock();
    let stopped = |c: &mut Ctx, w: &str| { for _ in 0..3 { again(c); } let b = c.ev("mk2_budget"); assert!(!c.p.mk2.lv.on && c.p.mk2.lv.held && b.len() == 1 && b[0]["why"] == w && !c.p.mk2.sh.want.load(Ordering::Relaxed) && mode(c) != "live", "{w}: {b:?} {:?}", c.p.mk2.lv.said); };
    // the loss cap: no further buy of the size cap fits under it
    let mut c = live("loss", r#""mk2_loss_cap": 1.0"#); let mut z = c.token(90, 1000, &[]); let mut t = coin(&mut c, 2, 1010, &[]); let (w, pid) = fill(&mut c, &mut z, &mut t, 1014); c.clock(&mut z, 1015, 1018); close(&mut c, &t.mint, w, pid, 1018, -21 * M); stopped(&mut c, "mk2_loss_cap");
    // the buys a day: reached with the second fill; the open position is still sold; 24 hours later there is room, but it takes the words
    let mut c = live("day", r#""mk2_buys_day": 2"#); let mut z = c.token(90, 1000, &[]);
    for (i, s) in [1014u64, 1034].into_iter().enumerate() { let mut t = coin(&mut c, 2 + i as u8, s - 4, &[]); let (w, pid) = fill(&mut c, &mut z, &mut t, s); c.p.mk2_lv_tick(); c.drain(); assert_eq!(c.p.mk2.lv.on, i == 0); c.clock(&mut z, s + 1, s + 4); assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), Some("mk2-quiet")); close(&mut c, &t.mint, w, pid, s + 4, 5 * M); }
    stopped(&mut c, "mk2_buys_day"); key(&mut c, r#""mk2_mode": "log", "mk2_buys_day": 2"#); key(&mut c, r#""mk2_mode": "live", "mk2_buys_day": 2"#); assert!(!c.p.mk2.lv.on && err(&c).contains("2 buys in 24 hours"), "{}", err(&c));
    c.p.mk2.lv.ahead = 86_401; for _ in 0..3 { again(&mut c); } assert!(!c.p.mk2.lv.on, "not by itself"); key(&mut c, r#""mk2_mode": "log", "mk2_buys_day": 2"#); key(&mut c, r#""mk2_mode": "live", "mk2_buys_day": 2"#); assert!(c.p.mk2.lv.on, "{}", err(&c));
    // a buy only our token account showed counts for the day as well
    let mut c = live("read", r#""mk2_buys_day": 1"#); let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 1, 1000, &[]); let w = arm(&mut c, &mut z, &t, 1004); let _ = c.attempt(w, t.mint, 1003); c.p.x90.arms[MK2].live.get_mut(&w).unwrap().sent = 1; assert_eq!((c.p.mk2_lv_whose(&t.mint), c.p.sl3_lv_whose(&t.mint)), (w, 0));
    c.p.mk2_lv_read(w); c.p.mk2_lv_fill(w); let k = c.p.mk2.lv.caps.as_ref().unwrap(); assert_eq!((k.fills, k.buys.len()), (1, 1), "the feed's copy is not a second one"); stopped(&mut c, "mk2_buys_day");
    // its caps cannot be written; its notes' thread died; its thread is gone for the run; off
    let mut c = live("wr", ""); *c.p.mk2.lv.werr.lock().unwrap() = Some("disk full".into()); stopped(&mut c, "mk2_caps_file");
    let mut c = live("dead", ""); c.p.mk2.sh.dead.store(true, Ordering::Release); stopped(&mut c, "mk2_no_picks"); key(&mut c, r#""mk2_mode": "log""#); key(&mut c, r#""mk2_mode": "live""#); assert!(!c.p.mk2.lv.on && err(&c).contains("died"));
    let mut c = live("dead2", ""); c.p.mk2.dead = true; stopped(&mut c, "mk2_no_picks");
    let mut c = live("off", ""); let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 1, 1000, &[]); let w = arm(&mut c, &mut z, &t, 1004); key(&mut c, r#""mk2_mode": "off""#); assert!(!c.p.mk2.lv.on && !c.p.armed.contains_key(&t.mint) && why(&c, w) == "mode" && !c.p.mk2.sh.want.load(Ordering::Relaxed)); for _ in 0..3 { again(&mut c); } assert!(!c.p.mk2.lv.on);
    // LOG while its tries are out: the window ends; one that was out and lands is a position, counted and sold
    let mut c = live("log", ""); let mut z = c.token(90, 1000, &[]); let mut t = coin(&mut c, 2, 1020, &[]); let w = arm(&mut c, &mut z, &t, 1024); let g = shots(&c, w); let sig = c.attempt(w, t.mint, 1023); key(&mut c, r#""mk2_mode": "log""#); assert!(!c.p.armed.contains_key(&t.mint) && g.shots.alive(1024).is_some());
    let e = t.sell_tok(H, pct(5.0)); tb(&mut c, 1024, 5, e, HA, 0); c.fill(&mut t, sig, 1024, 9, 480_000_000); let pid = c.p.pos[&t.mint].pid; assert_eq!((c.p.pos[&t.mint].w, c.p.mk2.lv.caps.as_ref().unwrap().fills), (w, 1)); raw(&mut c, r#""mk2_mode": "off""#); c.clock(&mut z, 1025, 1027); assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), Some("mk2-quiet")); close(&mut c, &t.mint, w, pid, 1028, 5 * M); assert_eq!(c.p.mk2.lv.caps.as_ref().unwrap().realized, 5 * M);
    // a limit taken out of the file, or a value it refuses, while it is live: no live without all five
    let mut c = live("gone", ""); raw(&mut c, r#""mk2_mode": "live", "mk2_size_cap": 1.0, "mk2_out_cap": 2.0, "mk2_fee_cap": 0.3, "mk2_buys_day": 60"#); assert!(!c.p.mk2.lv.on && c.p.mk2.lv.held && err(&c).contains("mk2_loss_cap"), "{}", err(&c)); key(&mut c, r#""mk2_mode": "live""#); assert!(!c.p.mk2.lv.on, "not by itself");
    for t in ["loss", "day", "read", "wr", "dead", "dead2", "off", "log", "gone"] { done(t); }
}

/// by `dip115_live_the_run_stops_it` alone, in a process of its own (the engine's stop is one flag a process)
#[test]
#[ignore]
fn dip115_run_stops_inner() {
    let _acct = acct_lock();
    let try_ = |c: &mut Ctx, z: &mut Tk, k: u8, s: u64| -> std::result::Result<u64, String> { let t = coin(c, k, s, &[]); give(c, z, s + 3, vec![pick(&t, s + 4)]); c.p.armed.get(&t.mint).copied().ok_or_else(|| skip(c, &t.mint)) };
    let mut c = live("st", ""); let mut z = c.token(90, 990, &[]); assert!(try_(&mut c, &mut z, 1, 1000).is_ok()); c.clock(&mut z, 1004, 1008);
    // the flag that the kill switch and the profit lock set
    DIP_NO_FIRE.store(true, Ordering::SeqCst); assert_eq!(send_gate(&c.p.sh, true, 490_000_000), Some("stopped")); let e = try_(&mut c, &mut z, 2, 1010).unwrap_err(); assert!(e.contains("stopped"), "{e}"); DIP_NO_FIRE.store(false, Ordering::SeqCst);
    let mut c = live("br", ""); let mut z = c.token(90, 990, &[]); let t = coin(&mut c, 1, 1000, &[]); let w = arm(&mut c, &mut z, &t, 1004); c.p.sh.brk_until.store(u64::MAX, Ordering::SeqCst); give(&mut c, &mut z, 1004, vec![pick(&t, 1005)]); assert_eq!((skip(&c, &t.mint).as_str(), c.p.wins[&w].en_slot), ("breaker", 1004));
    c.clock(&mut z, 1005, 1008); let e = try_(&mut c, &mut z, 2, 1010).unwrap_err(); assert!(e.contains("breaker"), "{e}"); c.p.sh.brk_until.store(0, Ordering::SeqCst); assert!(try_(&mut c, &mut z, 3, 1020).is_ok());
    // the run's own fee budget: this arm's failed tries are the wallet's
    c.p.test_fee(1_800_000_000 * S, 100_000_000); assert_eq!(send_gate(&c.p.sh, true, 490_000_000), Some("paused_fee_budget")); println!("dip115 inner: all of it ran");
}
#[test]
fn dip115_live_the_run_stops_it() {
    let o = std::process::Command::new(std::env::current_exe().unwrap()).args(["--ignored", "--nocapture", "--test-threads", "1", "dip115_run_stops_inner"]).output().unwrap(); let t = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(o.status.success() && t.contains("dip115 inner: all of it ran") && t.contains("1 passed"), "{}", &t[t.len().saturating_sub(4000)..]);
}

// ---------------------------------------------------------------------------------------------------------------- the sender thread (dry)
const IDM: u8 = MK2 as u8 + 2;
fn locks() -> (std::sync::MutexGuard<'static, ()>, std::sync::MutexGuard<'static, ()>) { (crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner()), acct_lock()) }
fn shot(slot: u64, ms: u64, gap: u64, n: u32, dl: u64) -> Shot { Shot { slot, min_out: 7_000_000_000 + slot, acct: HA, b: 25_050_000_000_001, lim: 3.1e-8, t0: arbx::fast::mono_ns() + ms * 1_000_000, gap: gap * 1_000_000, n, sent: 0, stop: None, dl } }
fn win_of(t: &mut t94::Th, id: u64, slot: u64, arm: u8) -> (SWin, Arc<Wn>) {
    let mut w = t.win(id, arm, slot, true); w.spend = 490_000_000; let x = Arc::new(Wn { shots: Shots::default(), g: guard(ps84_guardcfg::program(), None), out: AtomicU64::new(0) });
    let f = &t.p.sh.f47; match arm as usize - 2 { MK2 => &f.mk2, SL3 => &f.sl3, _ => &f.sl1 }.put(id, x.clone()); (w, x)
}
fn wide() -> Cfg { let mut c = t94::cfg_of(&[]); c.path_max_per_sec = 400; c.max_per_sec = 1200; c }
fn set(sh: &Shared) { let k = &sh.f47.swm; k.max_tries.store(13, Ordering::Relaxed); k.give_way.store(arbx::seller::two::load::GW_TRUE, Ordering::Relaxed); k.cell.store(0, Ordering::Relaxed); sh.f47.morem.set([13; 3], 8, 0); }
/// THE SENDER: 13 tries at SELLER 3's price and lanes, its plan cell; the ones over 8 leave half of a lane free; T2's, RA's and SELLER's tries beside them are the same; late tries carry the next slot as their last
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip115_live_through_the_real_sender() {
    let _g = locks(); struct Held; impl Drop for Held { fn drop(&mut self) { *x90::HOLD.lock().unwrap_or_else(|e| e.into_inner()) = None; } } *x90::HOLD.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::thread::current().id()); let _h = Held;
    const Z: u64 = 11_600_000; t94::book(Z); let mut id = 214_000_000u64;
    let mut go = |t: &mut t94::Th, arm: u8, c: usize, n: u32, dl: u64, beside: Option<u8>| { let sh = t.sh(); id += 10; let slot = t94::at(Z, c, 10 + (id / 10) % 80); if let Some(a) = beside { let w = t.win(id + 5, a, slot, true); t.push(w); }
        let (w, x) = win_of(t, id, slot, arm); assert!(x.shots.put(shot(slot + 1, 5, 15, n, dl))); sh.slot.store(slot, Ordering::Relaxed); t.push(w); t.run(270); x.shots.close(); let v = t.tries(id); sh.wins.lock().unwrap().clear(); t.run(3); x90::del(id); (v, slot) };
    let mut t = t94::Th::new(wide(), [None; 3]).await; let sh = t.sh(); set(&sh); sh.f47.sw3.max_tries.store(13, Ordering::Relaxed); sh.f47.sw3.give_way.store(arbx::seller::two::load::GW_TRUE, Ordering::Relaxed); sh.f47.more3.set([13; 3], 8, 0);
    // the same tries as SELLER 3's 13: price, tip, lanes' names, limit of compute; only the name of the arm differs
    let what = |v: &[serde_json::Value]| { let mut p: Vec<String> = v.iter().map(|r| r["path"].as_str().unwrap().into()).collect(); p.sort(); p.dedup(); (v.len(), t94::prices(v), p) };
    for c in 0..3 { let (a, s) = go(&mut t, IDM, c, 13, 0, None); let (b, _) = go(&mut t, SL3 as u8 + 2, c, 13, 0, None); assert_eq!(what(&a), what(&b), "{:?}", sh.f47.mk2.skips.lock().unwrap()); assert!(a.len() == 13 && a.iter().all(|r| r["kind"] == "mk2" && r["deadline"].as_u64() == Some(s + 1) && r.get("sl3").is_none() && !r["path"].as_str().unwrap().contains("nozomi")), "{}", a[0]); }
    let j = sh.f47.morem.json().unwrap(); assert_eq!((j["extra_due"].as_u64(), j["extra_sent"].as_u64(), j["extra_on_own_lanes"].as_u64()), (Some(15), Some(15), Some(0)), "{j}");
    // SELLER 3's plan cell, or SELLER's, or none, as SELLER 3's own key says
    let p = t94::plan(r#"{"name": "s3", "arms": {"sl2": {"when": "all", "bam": {"tries": 11, "prices": [{"cu_price": 60000, "n": 11}], "lanes": ["flashblock-ps", "speedlanding-ps"]}}, "sl1": {"when": "all", "bam": {"tries": 12, "prices": [{"cu_price": 70000, "n": 12}]}}}}"#); t94::put(&sh, Some(t94::state(true, ps94_sp1::Ab::Off, &p, None)));
    for (cell, price) in [(0u8, 60_000u64), (1, 70_000)] { sh.f47.swm.cell.store(cell, Ordering::Relaxed); let (a, _) = go(&mut t, IDM, 0, 13, 0, None); assert!(a.len() == 13 && t94::prices(&a).iter().all(|p| *p == price), "{} {:?}", a.len(), t94::prices(&a)); } sh.f47.swm.cell.store(0, Ordering::Relaxed); t94::put(&sh, None);
    // GIVE WAY by a number: at most so many while T2 / RA / BOTH is armed; "true" leaves 13 or less as SELLER 3's rule says
    let n0 = go(&mut t, IDM, 1, 13, 0, Some(0)).0.len(); sh.f47.swm.give_way.store(3, Ordering::Relaxed); let n = go(&mut t, IDM, 1, 13, 0, Some(0)).0.len(); assert_eq!((n0, n), (13, 3)); sh.f47.swm.give_way.store(arbx::seller::two::load::GW_TRUE, Ordering::Relaxed);
    // a window without its part: nothing
    let id = MK0 + 90_000; let q = t.win(id, IDM, t94::at(Z, 0, 99), true); t.push(q); t.run(60); assert!(t.tries(id).is_empty() && sh.f47.mk2.skips.lock().unwrap().get("mk2_no_part").is_some_and(|n| *n > 0)); sh.wins.lock().unwrap().clear(); x90::del(id); t.end();
    // THE OTHERS BESIDE IT: T2's, RA's and SELLER's tries with and without ours; SELLER's are built first
    let mut n = Vec::new();
    for with in [false, true] {
        let mut t = t94::Th::new(wide(), [None; 3]).await; let sh = t.sh(); set(&sh); let slot = t94::at(Z, 0, 97); let b = 214_100_000u64; sh.slot.store(slot, Ordering::Relaxed); t.run(5);
        for (id, arm) in [(b + 1, 0u8), (b + 2, 1)] { let w = t.win(id, arm, slot, true); t.push(w); }
        let (w1, x1) = win_of(&mut t, b + 10, slot, SL1 as u8 + 2); assert!(x1.shots.put(shot(slot + 1, 20, 12, 8, 0))); let (w3, x3) = win_of(&mut t, b + 20, slot, IDM); if with { assert!(x3.shots.put(shot(slot + 1, 20, 12, 13, 0))); t.push(w3); } t.push(w1); t.run(190); sh.slot.store(slot + 1, Ordering::Relaxed); t.run(60);
        let (v1, v3) = (t.tries(b + 10), t.tries(b + 20)); assert_eq!((v1.len(), v3.len()), (8, if with { 13 } else { 0 }), "{:?}", sh.f47.mk2.skips.lock().unwrap()); if with { for i in 0..8 { assert!(v1[i]["t"].as_u64() < v3[i]["t"].as_u64(), "try {i}: SELLER's is built first"); } }
        n.push(([b + 1, b + 2].map(|w| t.tries(w).iter().map(|r| (r["n"].to_string(), (r["kind"].clone(), r["cu_price"].clone(), r["tip"].clone(), r["min_out"].clone(), r["deadline"].as_u64().unwrap() - r["slot"].as_u64().unwrap()))).collect::<BTreeMap<_, _>>()), v1.iter().map(|r| (r["min_out"].clone(), r["cu_price"].clone(), r["deadline"].clone(), r["sl1"]["b"].clone())).collect::<Vec<_>>()));
        for i in [b + 10, b + 20] { x90::del(i); } t.end();
    }
    assert_eq!(n[0].1, n[1].1, "SELLER's eight"); for i in 0..2 { let (x, y) = (&n[0].0[i], &n[1].0[i]); assert!(x.len() > 5 && x.len().abs_diff(y.len()) <= 2 && x.iter().all(|(k, v)| y.get(k).is_none_or(|z| z == v)), "{x:?} and {y:?}"); }
    // LITTLE ROOM: 5 a second on each lane. An extra try takes no more than half of it; what finds no room is left out and counted, never sent later
    let mut t = t94::Th::new(wide(), [Some(5); 3]).await; let sh = t.sh(); set(&sh); let (v, _) = go(&mut t, IDM, 1, 13, 0, None); let m = &sh.f47.morem; let mut on = std::collections::HashMap::new();
    for r in &v { let n = on.entry(r["path"].to_string()).or_insert(0); assert!(r["mk2"]["extra"] == false || *n <= 2, "{r}"); *n += 1; } let left: u64 = m.json().unwrap()["extra_left_out"].as_object().unwrap().values().map(|x| x.as_u64().unwrap()).sum(); assert!(v.len() < 13 && m.due.load(Ordering::Relaxed) == m.sent.load(Ordering::Relaxed) + left && left > 0, "{} {:?}", v.len(), m.json()); t.end();
    t94::put(&sh, None); lat::test_book(0, None);
}
/// NOZOMI NEVER CARRIES ONE: a route that names it first, in the sender's own function
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip115_live_never_on_nozomi() {
    let _g = locks(); const Z: u64 = 11_700_000; t94::book(Z); let mut t = t94::Th::new(t94::cfg_of(&[]), [None; 3]).await; let sh = t.sh(); set(&sh); std::env::set_var("ARB_TEST_DIP94_KEY", "t94-not-a-key");
    let f = |n: &str, k: &str, h: &str| { let (q, e) = if k == "nozomi" { ("?c=${ARB_TEST_DIP94_KEY}", "") } else { ("", "token_env = \"ARB_TEST_DIP94_KEY\"\n") }; toml::from_str::<arbx::config::SendPath>(&format!("name = \"{n}\"\nkind = \"{k}\"\nurl = \"https://{h}:1/{q}\"\n{e}tip_lamports = 1000000\n")).unwrap() };
    let mk = |v: Vec<arbx::config::SendPath>, cfg: Cfg| async move { let (paths, _) = send::Paths::new(&v, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap(); let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
        routes.insert("default".into(), paths.list.iter().map(|p| RouteP { path: p.clone(), fast: None, bucket: send::TokenBucket::new(400.0, 100) }).collect()); let sk = SigningKey::from_bytes(&[0x63; 32]); SCfg { cfg, user: sk.verifying_key().to_bytes(), key: sk, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None } };
    let cf = t.cfg.clone(); let slot = t94::at(Z, 0, 10); let mut id = 215_000_000u64;
    let mut go = |sc: &mut SCfg, arm: usize, n: u32, spoil: &dyn Fn(&Wn, &mut Shot)| {
        id += 1; sh.slot.store(slot, Ordering::Relaxed); for q in [&sh.f47.sl3, &sh.f47.mk2] { q.skips.lock().unwrap().clear(); } let (w, x) = win_of(&mut t, id, slot, arm as u8 + 2); let (n, dl) = (n % 100, (n >= 100) as u64); let s = shot(slot + 1, 0, 1, 13, dl); assert!(x.shots.put(s)); let ((out, orx), (atx, _arx)) = (crossbeam_channel::unbounded(), crossbeam_channel::unbounded()); let mut global = send::TokenBucket::new(400.0, 100); let mut g105 = Default::default();
        for i in 1..=n { let mut w = w.clone(); w.n = i - 1; let mut j = Job { w, x: x.clone(), s: Shot { sent: i, ..s }, arm }; spoil(&j.x, &mut j.s); let mut q = vec![j]; send_pass(&sh, &mut g105, sc, &mut global, &out, &atx, &mut q, None, &FxHashMap::default(), &mut Vec::new(), &mut Vec::new(), &mut FxHashMap::default()); }
        x90::del(id); let k = if arm == MK2 { &sh.f47.mk2 } else { &sh.f47.sl3 }; (orx.try_iter().filter_map(pslive::Out::rec).filter(|r| r["ev"] == "presend_attempt").map(|r| r["path"].as_str().unwrap().to_string()).collect::<Vec<_>>(), k.skips.lock().unwrap().iter().map(|(k, v)| (*k, *v)).collect::<Vec<_>>())
    };
    // one lane, and it is nozomi: nothing, counted by name
    let mut a = mk(vec![f("nozomi-ps", "nozomi", "127.0.0.1")], cf.clone()).await; let (v, k) = go(&mut a, MK2, 3, &|_, _| {}); assert!(v.is_empty() && k.iter().map(|x| x.1).sum::<u64>() == 3 && k.iter().all(|x| x.0 == "nozomi_never"), "{v:?} {k:?}");
    // ... beside another lane: that one carries every try of ours
    let mut b = mk(vec![f("nozomi-ps", "nozomi", "127.0.0.1"), f("flashblock-ps", "flash-block", "127.0.0.1")], cf.clone()).await; let (v, k) = go(&mut b, MK2, 6, &|_, _| {}); assert!(v.len() == 6 && v.iter().all(|p| p == "flashblock-ps"), "{v:?} {k:?}");
    // THE LAST LOOK, for our jobs
    assert_eq!(go(&mut b, MK2, 1, &|x, _| x.shots.close()), (vec![], vec![("mk2_ended", 1)])); assert_eq!(go(&mut b, MK2, 1, &|x, _| assert_eq!(x.shots.sale(&HA, slot + 1), 1)), (vec![], vec![("mk2_sale_seen", 1)])); assert_eq!(go(&mut b, MK2, 1, &|_, s| s.b = 0), (vec![], vec![("mk2_no_check", 1)]), "nothing leaves without the check on his balance");
    let s2 = sh.clone(); assert_eq!(go(&mut b, MK2, 1, &move |_, _| s2.slot.store(slot + 2, Ordering::Relaxed)), (vec![], vec![("mk2_slot_over", 1)]));
    t.end(); lat::test_book(0, None);
}


/// more of the small print, each alone: the start option is asked at the last step too; tries of SELLER2 or SWEEP that can still land keep us out; a holder with next to nothing; our own buy of the coin we hold keeps nobody in
#[test]
fn dip115_live_small_print_two() {
    let _acct = acct_lock(); let mut c = live("smal2", ""); let mut z = c.token(90, 1000, &[]); TEST_OPEN.with(|t| t.set(false)); assert_eq!(c.p.mk2_no().as_deref(), Some(NO_LIVE)); TEST_OPEN.with(|t| t.set(true)); assert_eq!(c.p.mk2_no(), None);
    let t = coin(&mut c, 1, 1000, &[]); let run = c.p.sl2.lv.run; c.p.sl2.lv.run = true; for (last, w) in [(1004u64, "seller2_in_flight"), (1003, "")] { let s = if w.is_empty() { 1004 } else { 1003 }; c.p.sl2.lv.last = Some((X, last)); give(&mut c, &mut z, s, vec![pick(&t, s + 1)]); assert_eq!(c.p.armed.contains_key(&t.mint), w.is_empty(), "{}", skip(&c, &t.mint)); if !w.is_empty() { assert_eq!(skip(&c, &t.mint), w); } }
    c.p.sl2.lv.run = run; c.p.sl2.lv.last = None; c.clock(&mut z, 1005, 1009); let mut b = c.token(2, 1010, &[]); let e = b.buy_tok(H, pct(5.0)); tb(&mut c, 1010, 50, e, HA, 1); give(&mut c, &mut z, 1012, vec![YesM { bag: 1.0, ..pick(&b, 1013) }]); assert_eq!(skip(&c, &b.mint), "no_balance"); assert!(!c.p.armed.contains_key(&b.mint));
    c.clock(&mut z, 1013, 1016); let mut t = coin(&mut c, 3, 1020, &[]); let (_, pid) = fill(&mut c, &mut z, &mut t, 1024); let me = c.p.user; let land = c.p.mk2.lv.q[&pid].1.last; for (who, last) in [(me, land), (X, 1025)] { let e = t.buy(who, S); c.tx(1025, 3 + (who == X) as u64, vec![e], vec![]); assert_eq!(c.p.mk2.lv.q[&pid].1.last, last, "{}", who == me); }
    done("smal2");
}
