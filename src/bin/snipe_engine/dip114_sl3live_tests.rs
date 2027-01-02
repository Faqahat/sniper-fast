// dip114 engine tests: SELLER 3's SENDING PART (ps119_sl3live.rs). Its notes: dip114_sl3_tests.rs; the way of trading is SELLER2's (dip111_sl2live_tests.rs), whose tests' tools are used here
use super::super::ps101_sl1live::{send_pass, Job};
use super::super::ps111_sl2::{ctl_parse as ctl2, Keys2};
use super::super::ps118_sl3::P3;
use super::super::ps90_x::{KINDS, NAMES, SL1, SL2, SR1, TAGS};
use super::super::ps93_both::dip93_both_tests::{pct, sold, Ctx, Tk};
use super::super::ps94_sp1::{self as p94, dip94_sp1_tests as t94};
use super::super::ps100_sl1::Pick;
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

fn caps_file(tag: &str) -> String { std::env::temp_dir().join(format!("dip114_{}_{tag}.sl3caps", std::process::id())).display().to_string() }
fn base(tag: &str, f: &[&str]) -> Ctx {
    TEST_OPEN.with(|t| t.set(true));
    let mut c = Ctx::new(&format!("d114{tag}"), f); c.p.d43_start(); c.p.cx68.live = ps68_cx::LiveSt::Live; c.p.cfg.size_cap = S;
    let f = caps_file(tag); for x in ["", ".1", ".2"] { let _ = std::fs::remove_file(format!("{f}{x}")); }
    c.p.sl3.lv.caps_path = Some(f.clone()); c.p.sl2.lv.caps_path = Some(format!("{f}.2")); c.p.sl1.lv.caps_path = Some(format!("{f}.1")); c
}
fn ctx(tag: &str) -> Ctx { base(tag, &FLAGS) }
fn raw(c: &mut Ctx, j: &str) { let k = c.p.sl2.k.clone(); c.p.sl2_apply(ctl2(format!("{{{j}}}").as_bytes(), &k, S), "t"); c.drain(); }
const LIM: [(&str, &str); 5] = [("sl2", "\"log\""), ("sl3_size_cap", "0.98"), ("sl3_fee_cap", "0.3"), ("sl3_loss_cap", "3.0"), ("sl3_buys_day", "60")];
/// the keys, with SELLER2 on log and SELLER 3's four limits where the test names none
fn key(c: &mut Ctx, j: &str) { let m: String = LIM.iter().filter(|(k, _)| !j.contains(&format!("\"{k}\""))).map(|(k, v)| format!(", \"{k}\": {v}")).collect(); raw(c, &format!("{j}{m}")) }
fn ready2(c: &mut Ctx) { let s = &c.p.sl2.sh; s.ready.store(true, Ordering::Release); s.warm.store(500, Ordering::Release); s.closed.store(900, Ordering::Release); }
fn ready(c: &mut Ctx) { ready2(c); c.p.sl2.sh.s3.ready.store(true, Ordering::Release); }
fn go_live(c: &mut Ctx, more: &str) {
    let m = if more.is_empty() { String::new() } else { format!(", {more}") };
    key(c, &format!(r#""sl3_mode": "log"{m}"#)); ready(c); key(c, &format!(r#""sl3_mode": "live"{m}"#));
    assert!(c.p.sl3.lv.on && c.p.x90.arms[SL3].mode == M3::Live && c.p.sl2.mode == M3::Log && c.p.sl2.sh.s3.want.load(Ordering::Relaxed), "{:?} {:?}", c.p.sl3.lv.said, c.lines);
}
fn live(tag: &str, more: &str) -> Ctx { let mut c = ctx(tag); go_live(&mut c, more); c }
fn again(c: &mut Ctx) { c.p.sl3.lv.asked_at = None; c.p.sl3_tick(); c.drain(); }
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
fn pick(t: &Tk, slot: u64) -> Yes3 { Yes3 { p: P3 { mint: t.mint, holder: H, m8: 1, g8: 1, sc: 0.02, limit: 0.10, real: Some((HA, pct(5.0))), v: t.v as f64 }, slot: slot as u32, limit: 0.15, size: 0.49, f: [2.5, 1.0], lx: arbx::seller3::Lx { x: arbx::seller3::LIMIT_X, side: None } } }
fn big(t: &Tk, slot: u64) -> Yes3 { Yes3 { size: 0.98, f: [1.0, 3.0], ..pick(t, slot) } }
fn put(c: &Ctx, v: Vec<Yes3>) { let h = &c.p.sl2.sh.s3; *h.yes.lock().unwrap() = vec![(v[0].slot, v, now_ns())]; h.n_yes.store(1, Ordering::Release); }
/// the yes-list of a slot; the next tx of another coin (in slot `s`, where our clock is) brings it to the loop
fn give(c: &mut Ctx, z: &mut Tk, s: u64, v: Vec<Yes3>) { put(c, v); c.clock(z, s, s); }
fn give1(c: &mut Ctx, z: &mut Tk, s: u64, t: &Tk) { c.p.sl1.sh.n_picks.store(1, Ordering::Release); *c.p.sl1.sh.picks.lock().unwrap() = vec![Pick { mint: t.mint, slot: s + 1, holder: H, acct: HA, bal: pct(5.0), v: t.v as f64, ev: (3e-4, 2e-4), t_slot: now_ns() }]; c.clock(z, s, s); }
fn skip(c: &Ctx, m: &Pk) -> String { let r = c.last("sl3_skip", m); format!("{}{}", r["why"].as_str().unwrap_or("-"), r["by"].as_str().map_or(String::new(), |d| format!(":{d}"))) }
fn why(c: &Ctx, w: u64) -> String { c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == w).map(|r| r["why"].as_str().unwrap_or("").to_string()).unwrap_or_default() }
fn shots(c: &Ctx, w: u64) -> Arc<Wn> { c.p.sh.f47.sl3.get(w).expect("the sender's part") }
fn err(c: &Ctx) -> String { c.ev("presend_live_ledger_mode").into_iter().rev().find(|r| r["ok"] == false).map(|r| r["err"].as_str().unwrap().to_string()).unwrap_or_default() }
fn mode(c: &Ctx) -> String { c.p.sl2_state()["sl3_mode"].as_str().unwrap_or("-").to_string() }
fn arm(c: &mut Ctx, z: &mut Tk, t: &Tk, s: u64) -> u64 { give(c, z, s - 1, vec![pick(t, s)]); let w = *c.p.armed.get(&t.mint).unwrap_or_else(|| panic!("{} on {} {:?} yes {} {:?}", skip(c, &t.mint), c.p.sl3.lv.on, c.p.sl3.lv.said, c.p.sl2.sh.s3.n_yes.load(Ordering::Relaxed), c.recs.iter().rev().take(3).collect::<Vec<_>>())); assert_eq!(c.p.x90_arm_of(w), Some(SL3)); w }
fn fill(c: &mut Ctx, z: &mut Tk, t: &mut Tk, s: u64) -> (u64, u64) {
    let w = arm(c, z, t, s); let sig = c.attempt(w, t.mint, s - 1);
    let e = t.sell_tok(H, pct(5.0)); tb(c, s, 5, e, HA, 0); c.fill(t, sig, s, 9, 480_000_000); (w, c.p.pos[&t.mint].pid)
}
fn close(c: &mut Ctx, m: &Pk, w: u64, pid: u64, s: u64, pnl: i64) {
    let n = c.p.pos[m].tokens; c.p.on_msg(PsMsg::Sold(*m, pid, 1, sold(Some(s), &["S1"], n)), &|_| false);
    c.p.x90_rz(w).unwrap().send((w, pnl)).unwrap(); c.p.sl3_tick(); c.drain();
}
fn done(tag: &str) { let f = caps_file(tag); for x in ["", ".1", ".2"] { let _ = std::fs::remove_file(format!("{f}{x}")); } }
fn acct_lock() -> std::sync::MutexGuard<'static, ()> { ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()) }
fn caps(tag: &str) -> Caps { Caps::parse(&std::fs::read_to_string(caps_file(tag)).unwrap()).unwrap() }

#[test]
fn dip114_live_the_seventh_arm() {
    assert_eq!((SL3, KINDS.len(), KINDS[SL3], NAMES[SL3], TAGS[SL3]), (6, 8, "sl3", "SELLER 3", " [sl3]"));
    let x = x90::X90::default(); assert_eq!((x.arms.len(), x.arms[SL3].mode, x.any), (8, M3::Off, false));
    // no plan file can name it, the other eight stand where they stood
    let a = p94::arms(); assert!(a.len() == 8 && a.iter().all(|a| a.name != "sl3"));
    for w in ["sl1_fee_cap", "sl1_loss_cap", "sl1_slot_over", "sl1_no_check", "sl1_busy", "sl1_ended", "sl1_sale_seen", "sl1_reserve_lane", "sl1_reserve_global"] { assert_eq!(ren(w), w.replace("sl1", "sl3")); } assert_eq!(ren("stopped"), "stopped");
    // the start option's word
    assert_eq!((open(None), open(Some("off"))), (Ok(false), Ok(false))); for x in ["yes", "live", "", "1"] { assert!(open(Some(x)).unwrap_err().contains("on | off")); }
    // NOZOMI by its name, its kind, its host
    use arbx::config::SendKind as K;
    for (n, k, h) in [("nozomi", K::Iris, "h"), ("Nozomi-2", K::Iris, "h"), ("x-ps", K::Nozomi, "127.0.0.1"), ("x-ps", K::Iris, "fra2.nozomi.temporal.xyz"), ("temporal", K::Iris, "h")] { assert!(lane_no(n, k, h), "{n}"); }
    for n in ["flashblock-ps", "speedlanding-ps", "astralane-ps", "0slot-ps"] { assert!(!lane_no(n, K::Iris, "h")); }
}

/// THE THREE THINGS "live" takes, each alone missing, and the wait
#[test]
fn dip114_live_needs_and_the_wait() {
    let _acct = acct_lock();
    // the start option
    let mut c = ctx("opt"); TEST_OPEN.with(|t| t.set(false)); key(&mut c, r#""sl3_mode": "log""#); ready(&mut c); key(&mut c, r#""sl3_mode": "live""#);
    assert!(!c.p.sl3.lv.any() && mode(&c) == "log" && err(&c).contains(NO_LIVE) && c.p.sl2.k.s3.on && !c.p.sl2.k.s3.live, "{}", err(&c)); TEST_OPEN.with(|t| t.set(true));
    // each of the four limits, alone and together; no word for "none"
    let mut c = ctx("need"); raw(&mut c, r#""sl2": "log", "sl3_mode": "log""#); ready(&mut c);
    for m in 0..15usize {
        let j: String = LIM[1..].iter().enumerate().filter(|(i, _)| m >> i & 1 == 1).map(|(_, (k, v))| format!(", \"{k}\": {v}")).collect();
        raw(&mut c, r#""sl2": "log", "sl3_mode": "log""#); raw(&mut c, &format!(r#""sl2": "log", "sl3_mode": "live"{j}"#)); let e = err(&c);
        assert!(!c.p.sl3.lv.on && !c.p.sl3.lv.held && mode(&c) == "log" && e.contains("four limits"), "{e}"); for (i, (k, _)) in LIM[1..].iter().enumerate() { assert_eq!(e.contains(k), m >> i & 1 == 0, "{e}"); }
    }
    for (k, v) in [("sl3_size_cap", "\"off\""), ("sl3_size_cap", "0"), ("sl3_size_cap", "1.5"), ("sl3_fee_cap", "\"off\""), ("sl3_fee_cap", "-1"), ("sl3_loss_cap", "0"), ("sl3_loss_cap", "\"off\""), ("sl3_buys_day", "0"), ("sl3_buys_day", "2.5"), ("sl3_buys_day", "\"off\"")] {
        raw(&mut c, r#""sl2": "log", "sl3_mode": "log""#); let n = c.recs.len(); key(&mut c, &format!(r#""sl3_mode": "live", "{k}": {v}"#)); assert!(!c.p.sl3.lv.on && c.recs[n..].iter().any(|r| r["ok"] == false && r["key"] == k) && c.recs[n..].iter().any(|r| r["key"] == "sl3_mode"), "{k} {v}: {:?}", &c.recs[n..]);
    }
    assert!(!c.p.sl3.lv.run && c.p.sl3.lv.caps.is_none() && !std::path::Path::new(&caps_file("need")).exists() && c.p.x90.arms[SL3].mode == M3::Off && !c.p.sl2.sh.s3.want.load(Ordering::Relaxed), "nothing of the sending part ran");
    // at the first read, and from off: held until the file says log
    for (tag, off) in [("h1", false), ("h2", true)] {
        let mut c = ctx(tag); if off { key(&mut c, r#""sl3_mode": "log""#); key(&mut c, r#""sl3_mode": "off""#); }
        key(&mut c, r#""sl3_mode": "live""#); ready(&mut c); key(&mut c, r#""sl3_mode": "live""#); for _ in 0..3 { again(&mut c); } assert!(!c.p.sl3.lv.on && c.p.sl3.lv.held && err(&c).contains("HELD") && mode(&c) == "log", "{}", err(&c));
        key(&mut c, r#""sl3_mode": "log""#); key(&mut c, r#""sl3_mode": "live""#); assert!(c.p.sl3.lv.on && mode(&c) == "live");
        // a word that is no mode changes nothing
        key(&mut c, r#""sl3_mode": "on""#); assert!(c.p.sl3.lv.on); key(&mut c, r#""sl3_mode": "lve""#); assert!(c.p.sl3.lv.on); done(tag);
    }
    // SELLER2 not ready, then its own notes: it waits, said once each, and goes live by itself
    let mut c = ctx("wait"); key(&mut c, r#""sl3_mode": "log""#); key(&mut c, r#""sl3_mode": "live""#); assert!(!c.p.sl3.lv.on && !c.p.sl3.lv.held && err(&c).contains("SELLER2 is not ready"), "{}", err(&c));
    ready2(&mut c); again(&mut c); assert!(!c.p.sl3.lv.on && err(&c).contains("its notes are not ready"), "{}", err(&c)); let n = c.recs.len(); for _ in 0..3 { again(&mut c); } assert_eq!(c.recs.len(), n, "said once");
    c.p.sl2.sh.s3.ready.store(true, Ordering::Release); again(&mut c); let r = c.ev("presend_live_ledger_mode").pop().unwrap(); assert!(c.p.sl3.lv.on && r["ok"] == true && r["dip111"]["sl3_mode"] == "live" && r["was"]["dip111"]["sl3_mode"] == "log", "{r}");
    assert!(c.lines.iter().any(|l| l.contains("SELLER 3 LIVE") && l.contains("never over 0.98 SOL") && l.contains("13 tries") && l.contains("60 buys in 24 hours")), "{:?}", c.lines);
    // CROWDEXIT, the re-arm path, the balances, the one-position rule, a damaged caps file
    let mut c = ctx("cx"); c.p.cx68.live = ps68_cx::LiveSt::No; key(&mut c, r#""sl3_mode": "log""#); ready(&mut c); key(&mut c, r#""sl3_mode": "live""#); assert!(!c.p.sl3.lv.on && err(&c).contains("CROWDEXIT")); c.p.cx68.live = ps68_cx::LiveSt::Live; again(&mut c); assert!(c.p.sl3.lv.on, "it only waited");
    for (fl, w) in [(vec!["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"], "tbal"), (vec!["--presend-live-tbal", "on", "--presend-live-fam-log"], "rearm")] { let mut c = base("fl", &fl); key(&mut c, r#""sl3_mode": "log""#); ready(&mut c); key(&mut c, r#""sl3_mode": "live""#); assert!(!c.p.sl3.lv.on && err(&c).contains(w), "{}", err(&c)); }
    let mut c = ctx("one"); c.p.cfg.one_position = false; key(&mut c, r#""sl3_mode": "log""#); ready(&mut c); key(&mut c, r#""sl3_mode": "live""#); assert!(!c.p.sl3.lv.on && err(&c).contains("one-position"));
    let mut c = ctx("dmg"); std::fs::write(caps_file("dmg"), "fills 3\n").unwrap(); key(&mut c, r#""sl3_mode": "log""#); ready(&mut c); key(&mut c, r#""sl3_mode": "live""#); assert!(!c.p.sl3.lv.on && err(&c).contains("caps file"), "{}", err(&c));
    for t in ["opt", "need", "wait", "cx", "fl", "one", "dmg"] { done(t); }
}

/// NEVER LIVE BESIDE SELLER2 OR SWEEP, whichever came first; the refused one does not come up by itself when the other leaves
#[test]
fn dip114_live_never_beside_seller2_or_sweep() {
    let _acct = acct_lock();
    const Q: &str = r#""sl2_size": 0.49, "sl2_loss_cap": 0.9, "sl2_fee_cap": 0.3"#;
    // SELLER 3 is live: SELLER2's live is refused
    let mut c = live("two", ""); key(&mut c, &format!(r#""sl2": "live", {Q}, "sl3_mode": "live""#));
    assert!(!(c.p.sl2.lv.on && c.p.sl3.lv.on), "{:?} {:?}", c.p.sl2.lv.said, c.p.sl3.lv.said); assert!(c.p.sl2.mode != M3::Live && !c.p.sl2.lv.on && err(&c).contains("never live together"), "{}", err(&c));
    // SELLER2 is live: ours is refused and held
    let mut c = ctx("two2"); key(&mut c, &format!(r#""sl2": "log", {Q}, "sl3_mode": "log""#)); ready(&mut c); key(&mut c, &format!(r#""sl2": "live", {Q}, "sl3_mode": "log""#)); assert!(c.p.sl2.lv.on);
    key(&mut c, &format!(r#""sl2": "live", {Q}, "sl3_mode": "live""#)); assert!(c.p.sl2.lv.on && !c.p.sl3.lv.on && c.p.sl3.lv.held && err(&c).contains("SELLER2 is live"), "{}", err(&c));
    key(&mut c, &format!(r#""sl2": "log", {Q}, "sl3_mode": "live""#)); for _ in 0..3 { again(&mut c); } assert!(!c.p.sl2.lv.on && !c.p.sl3.lv.on, "not by itself"); key(&mut c, r#""sl3_mode": "log""#); key(&mut c, r#""sl3_mode": "live""#); assert!(c.p.sl3.lv.on);
    // both words at once from log: at most one, never both
    let mut c = ctx("two3"); key(&mut c, &format!(r#""sl2": "log", {Q}, "sl3_mode": "log""#)); ready(&mut c); key(&mut c, &format!(r#""sl2": "live", {Q}, "sl3_mode": "live""#)); for _ in 0..3 { again(&mut c); c.p.sl2.lv.asked_at = None; c.p.sl2_tick(); assert!(!(c.p.sl2.lv.on && c.p.sl3.lv.on)); }
    // SWEEP
    let mut c = ctx("sw"); c.p.sw1.lv.on = true; key(&mut c, r#""sl3_mode": "log""#); ready(&mut c); key(&mut c, r#""sl3_mode": "live""#); assert!(!c.p.sl3.lv.on && err(&c).contains("SWEEP is live"), "{}", err(&c)); c.p.sw1.lv.on = false;
    key(&mut c, r#""sl3_mode": "log""#); key(&mut c, r#""sl3_mode": "live""#); assert!(c.p.sl3.lv.on && c.p.sw1_lv_no().is_some_and(|e| e.contains("SELLER 3 is live")), "SWEEP's own list of reasons names us");
    for t in ["two", "two2", "two3", "sw"] { done(t); }
}

/// a pick becomes one window with the pick's own limit, size and share, 13 tries; the next slot joins it; its end
#[test]
fn dip114_live_a_pick_its_window_and_its_end() {
    let _acct = acct_lock();
    let mut c = live("pick", ""); let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 1, 1000, &[]); c.clock(&mut z, 1001, 1002);
    let w = arm(&mut c, &mut z, &t, 1004); let g = shots(&c, w); let s = g.shots.last().unwrap();
    assert_eq!((s.slot, s.acct, s.b, s.n, s.sent, s.stop, s.dl), (1004, HA, (pct(5.0) as f64 * 0.99).floor() as u64, 13, 0, None, 0), "good for its own slot only");
    let lim = |l: f64, spend: u64| pl::limit_min_out(t.v, t.t, spend, arbx::presend::fee_rate(95, 30), l).unwrap().0; assert!(s.min_out.abs_diff(lim(0.15, 490_000_000)) <= 2 && s.min_out > lim(0.10, 490_000_000), "V3's limit x 1.5: the price must have fallen that far");
    { let l = c.p.sh.wins.lock().unwrap(); let q = l.iter().find(|q| q.id == w).unwrap(); assert_eq!((q.spend, q.en_slot, q.rearm), (490_000_000, 1004, true)); }
    let a = c.ev("presend_live_arm").pop().unwrap(); assert_eq!((a["kind"].as_str(), a["seller3"]["limit"].as_f64(), a["seller3"]["tries"].as_u64(), a["spend"].as_u64()), (Some("sl3"), Some(0.15), Some(13), Some(490_000_000)), "{a}");
    let q = c.last("sl3_slot", &t.mint); assert_eq!((q["slot"].as_u64(), q["w"].as_u64(), q["size"].as_f64(), q["f49"].as_f64()), (Some(1004), Some(w), Some(0.49), Some(2.5)));
    // the next coin-slot joins it; one that wants more signs with the opening's size, one that wants less is left
    give(&mut c, &mut z, 1004, vec![big(&t, 1005)]); let s = g.shots.last().unwrap(); assert_eq!((c.p.armed[&t.mint], c.p.wins[&w].en_slot, s.slot, c.p.sl3.lv.n.slots, c.p.x90.arms[SL3].n.live_arms), (w, 1005, 1005, 2, 1)); assert!(s.min_out.abs_diff(lim(0.15, 490_000_000)) <= 2);
    c.clock(&mut z, 1005, 1007); assert!(!c.p.armed.contains_key(&t.mint) && ["expired", "lapsed"].contains(&why(&c, w).as_str()) && c.p.sl3.lv.win.is_empty() && g.shots.alive(1005).is_some(), "{}", why(&c, w));
    give(&mut c, &mut z, 1007, vec![big(&t, 1008)]); let w = c.p.armed[&t.mint]; assert!(c.p.sh.wins.lock().unwrap().iter().find(|q| q.id == w).unwrap().spend == 980_000_000); give(&mut c, &mut z, 1008, vec![pick(&t, 1009)]); assert_eq!(skip(&c, &t.mint), "window_is_bigger"); c.clock(&mut z, 1009, 1012);
    // THE SIZE CAP: every buy at the cap when the cap is 0.49 or less, the forecast's below it; a pick above it is cut
    for (cap, small, large) in [("0.2", 200_000_000u64, 200_000_000u64), ("0.49", 490_000_000, 490_000_000), ("0.7", 490_000_000, 700_000_000)] {
        go_live(&mut c, &format!(r#""sl3_size_cap": {cap}"#)); let s0 = c.p.sh.cur_slot() + 3;
        for (i, (y, want)) in [(pick(&t, s0 + 1), small), (big(&t, s0 + 5), large)].into_iter().enumerate() { let s = s0 + 4 * i as u64; give(&mut c, &mut z, s, vec![y]); let w = c.p.armed.get(&t.mint).copied().unwrap_or_else(|| panic!("{}", skip(&c, &t.mint))); assert_eq!(c.p.sh.wins.lock().unwrap().iter().find(|q| q.id == w).unwrap().spend, want, "{cap}"); c.clock(&mut z, s + 1, s + 3); }
    }
    // (the run's own per-buy cap wins over ours)
    c.p.cfg.size_cap = 100_000_000; assert_eq!(c.p.sl3_cap(), 100_000_000);
    let fin = c.p.finish(1100, None); let l = &fin["dip111_seller2"]["sl3_live"]; assert!(l["slots"].as_u64() == Some(9) && l["caps"]["fills"] == 0 && l["held"] == false && l["next_slot"] == false, "{l}");
    done("pick");
}

/// every reason for no try; a reason of the coin alone lets the next in the list have the slot
#[test]
fn dip114_live_no_try_and_the_next_in_the_list() {
    let _acct = acct_lock();
    let mut c = live("skip", ""); let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 1, 1000, &[]); let t2 = coin(&mut c, 2, 1000, &[]); let sc = std::cell::Cell::new(1003u64);
    let q = |c: &mut Ctx, z: &mut Tk, f: &dyn Fn(&mut Yes3)| { let s = sc.get(); let mut p = pick(&t, s + 1); f(&mut p); give(c, z, s, vec![p, pick(&t2, s + 1)]); let r = (skip(c, &t.mint), c.p.armed.contains_key(&t2.mint)); assert!(!c.p.armed.contains_key(&t.mint)); c.clock(z, s + 1, s + 4); sc.set(s + 4); r };
    let next = |w: &str| (w.to_string(), true); let all = |w: &str| (w.to_string(), false);
    assert_eq!(q(&mut c, &mut z, &|p| p.slot -= 1), all("late"));
    // an unknown holder, an account that is not his, a bag that is gone
    assert_eq!(q(&mut c, &mut z, &|p| p.p.real = None), next("no_balance")); assert_eq!(q(&mut c, &mut z, &|p| p.p.real = Some((HA, 1))), next("no_balance")); assert_eq!(q(&mut c, &mut z, &|p| p.p.real = Some((G, pct(5.0)))), next("account_moved"));
    assert_eq!(q(&mut c, &mut z, &|p| p.p.holder = X), next("no_balance")); assert_eq!(q(&mut c, &mut z, &|p| p.p.real = Some((HA, pct(6.0)))), next("sale_seen"));
    assert_eq!(q(&mut c, &mut z, &|p| p.p.v = f64::NAN), next("untradeable")); assert_eq!(q(&mut c, &mut z, &|p| p.p.v = 0.0), next("untradeable")); assert_eq!(q(&mut c, &mut z, &|p| p.p.v = START_MAX), next("near_end")); assert_eq!(q(&mut c, &mut z, &|p| p.size = 0.0), all("no_size"));
    // a coin again: not before the third slot behind its sale is over
    for (d, w) in [(1u64, true), (2, true), (3, false)] { let s = sc.get(); c.p.sl3.lv.sold.push_back((t.mint, s + 1 - d - 1)); give(&mut c, &mut z, s, vec![pick(&t, s + 1)]); assert_eq!(!c.p.armed.contains_key(&t.mint), w || GAP as u64 >= d + 1, "{d}"); c.p.sl3.lv.sold.clear(); c.clock(&mut z, s + 1, s + 4); sc.set(s + 4); }
    // the room under the loss cap and the buys a day: for every coin the same
    c.p.sl3.lv.caps.as_mut().unwrap().realized = -(3_000 - 480) * M; assert_eq!(q(&mut c, &mut z, &|_| {}), all("caps")); c.p.sl3.lv.caps.as_mut().unwrap().realized = 0; go_live(&mut c, "");
    c.p.sh.pause_pos.store(true, Ordering::Relaxed); assert_eq!(q(&mut c, &mut z, &|_| {}), all("position_open")); c.p.sh.pause_pos.store(false, Ordering::Relaxed);
    // the blocklist: SELLER2's key
    let f = std::env::temp_dir().join(format!("dip114_{}_bl.json", std::process::id())); std::fs::write(&f, serde_json::to_vec(&serde_json::json!({"version": 1, "wallets": [{"w": b58(&H), "why": "test"}]})).unwrap()).unwrap(); c.p.bl = Some(psblock::Blocklist::load(f.to_str().unwrap()).unwrap());
    assert_eq!(q(&mut c, &mut z, &|_| {}), ("blocklist:holder".into(), false), "he holds the second coin too"); key(&mut c, r#""sl3_mode": "live", "sl2_blocklist": "log""#); assert!(c.p.sl3.lv.on); let s = sc.get(); give(&mut c, &mut z, s, vec![pick(&t, s + 1)]); assert!(c.p.armed.contains_key(&t.mint) && c.p.sl3.lv.n.bl_would == 1);
    c.p.bl = None; std::fs::remove_file(f).unwrap(); key(&mut c, r#""sl3_mode": "live""#); c.clock(&mut z, s + 1, s + 4); let s = s + 4;
    // two good ones: the better alone; a list that waited too long is late; one that the notes gave before "log" is not taken
    give(&mut c, &mut z, s, vec![pick(&t2, s + 1), pick(&t, s + 1)]); assert!(c.p.armed.contains_key(&t2.mint) && !c.p.armed.contains_key(&t.mint)); c.clock(&mut z, s + 1, s + 4); let s = s + 4;
    put(&c, vec![pick(&t, s + 1)]); key(&mut c, r#""sl3_mode": "log""#); c.clock(&mut z, s, s); assert!(c.p.armed.is_empty() && c.p.sl2.sh.s3.n_yes.load(Ordering::Relaxed) == 0); key(&mut c, r#""sl3_mode": "live""#);
    // the run stops
    c.p.stop("test_stop"); c.drain(); let t4 = coin(&mut c, 4, s + 9, &[]); c.clock(&mut z, s + 9, s + 11); give(&mut c, &mut z, s + 11, vec![pick(&t4, s + 12)]); assert_eq!(skip(&c, &t4.mint), "stopped");
    done("skip");
}

/// THE MOST THAT IS OUT AT ONCE: tries of one coin that can still land while the next coin's start, with and without "sl3_next_slot", under a cap of 0.49 and of 0.98; both land
#[test]
fn dip114_live_the_most_sol_out_at_once() {
    let _acct = acct_lock();
    let mut k = 1u8;
    for (cap, next) in [("0.49", false), ("0.49", true), ("0.98", false), ("0.98", true)] {
        let tag = format!("air{k}"); let on = if next { "on" } else { "off" };
        let mut c = live(&tag, &format!(r#""sl3_size_cap": {cap}, "sl3_next_slot": "{on}""#)); let mut z = c.token(90, 1000, &[]); let v: Vec<Tk> = (0..4).map(|i| coin(&mut c, 20 + i, 1000, &[])).collect(); let two = cap == "0.98"; let max = (cap.parse::<f64>().unwrap() * 1e9).round() as u64;
        // coin 0 for slot 1004: its last slot
        let w = arm(&mut c, &mut z, &v[0], 1004); let end = 1004 + next as u64; assert_eq!((shots(&c, w).shots.last().unwrap().dl, c.p.sl3.lv.air[&v[0].mint].end), (next as u64, end));
        // coin 1 for 1005: beside it only where two fit
        give(&mut c, &mut z, 1004, vec![pick(&v[1], 1005)]); assert_eq!(c.p.armed.contains_key(&v[1].mint), two, "{cap} {on}: {}", skip(&c, &v[1].mint)); if !two { assert_eq!(skip(&c, &v[1].mint), "in_the_air"); }
        // a third coin for 1006: what was for 1004 may still land or be unseen only with "next"; coin 1's always counts
        give(&mut c, &mut z, 1005, vec![pick(&v[2], 1006)]); assert_eq!(c.p.armed.contains_key(&v[2].mint), !next, "{cap} {on}: {}", skip(&c, &v[2].mint));
        assert!(c.p.sl3.lv.n.most <= max && c.p.sl3.lv.n.coins <= 1 + two as u64, "{} {}", c.p.sl3.lv.n.most, c.p.sl3.lv.n.coins); c.clock(&mut z, 1006, 1012);
        // a buy of 0.98 is alone, whoever came first
        if two { let e = 1 + next as u64; give(&mut c, &mut z, 1012, vec![big(&v[0], 1013)]); assert!(c.p.armed.contains_key(&v[0].mint)); give(&mut c, &mut z, 1013, vec![pick(&v[1], 1014)]); assert_eq!(skip(&c, &v[1].mint), "in_the_air"); c.clock(&mut z, 1014, 1020);
            give(&mut c, &mut z, 1020, vec![pick(&v[0], 1021)]); give(&mut c, &mut z, 1021, vec![big(&v[1], 1022), pick(&v[2], 1022)]); assert!(skip(&c, &v[1].mint) == "in_the_air" && c.p.armed.contains_key(&v[2].mint), "the one that does not fit lets the next in, it is not made smaller"); c.clock(&mut z, 1022, 1028 + e);
            // THE LATE TRY AND THE NEXT COIN'S BOTH LAND: two positions, what is out is the cap, no third try; each is sold by its own clock
            let s0 = c.p.sh.cur_slot() + 1; let (mut a, mut b) = (coin(&mut c, 31, s0, &[]), coin(&mut c, 32, s0, &[])); let s = s0 + 3; c.clock(&mut z, s, s); let wa = arm(&mut c, &mut z, &a, s + 1); let sa = c.attempt(wa, a.mint, s); let wb = arm(&mut c, &mut z, &b, s + 2); let sb = c.attempt(wb, b.mint, s + 1);
            let e = a.sell_tok(H, pct(5.0)); tb(&mut c, s + 2, 5, e, HA, 0); c.fill(&mut a, sa, s + 2, 9, 480_000_000); let e = b.sell_tok(H, pct(5.0)); tb(&mut c, s + 2, 15, e, HA, 0); c.fill(&mut b, sb, s + 2, 19, 480_000_000);
            assert!(c.p.pos.len() == 2 && c.p.pos.values().map(|p| p.spend).sum::<u64>() == max, "{:?}", c.p.pos.values().map(|p| p.spend).collect::<Vec<_>>()); assert_eq!(c.p.sl3.lv.caps.as_ref().unwrap().fills, 2);
            give(&mut c, &mut z, s + 2, vec![pick(&v[2], s + 3)]); assert_eq!(skip(&c, &v[2].mint), "position_open"); c.clock(&mut z, s + 3, s + 5); assert!(c.p.pos.values().all(|p| p.exit.map(|x| x.0) == Some("sl3-quiet")));
        }
        // THE LOSS CAP AND THE BUYS A DAY count what is in the air
        done(&tag); k += 1;
    }
    let mut c = live("airl", r#""sl3_loss_cap": 1.2"#); let mut z = c.token(90, 1000, &[]); let v: Vec<Tk> = (0..2).map(|i| coin(&mut c, 20 + i, 1000, &[])).collect(); arm(&mut c, &mut z, &v[0], 1004); c.p.sl3.lv.caps.as_mut().unwrap().realized = -300 * M; give(&mut c, &mut z, 1004, vec![pick(&v[1], 1005)]); assert_eq!(skip(&c, &v[1].mint), "caps"); again(&mut c); assert!(!c.p.sl3.lv.on, "a buy of the size cap does not fit under it any more: the next tick ends it");
    let mut c = live("aird", r#""sl3_buys_day": 1"#); let mut z = c.token(90, 1000, &[]); let v: Vec<Tk> = (0..2).map(|i| coin(&mut c, 20 + i, 1000, &[])).collect(); arm(&mut c, &mut z, &v[0], 1004); give(&mut c, &mut z, 1004, vec![pick(&v[1], 1005)]); assert_eq!(skip(&c, &v[1].mint), "caps");
    // the same coin in the next slot is no second buy
    let mut c = live("airs", r#""sl3_size_cap": 0.49, "sl3_buys_day": 1"#); let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 20, 1000, &[]); let w = arm(&mut c, &mut z, &t, 1004); give(&mut c, &mut z, 1004, vec![pick(&t, 1005)]); assert_eq!((c.p.wins[&w].en_slot, c.p.sl3.lv.n.most, c.p.sl3.lv.n.coins), (1005, 490_000_000, 1));
    for t in ["airl", "aird", "airs"] { done(t); }
}

/// T2, RA, BOTH and SELLER come first
#[test]
fn dip114_live_who_goes_first() {
    let _acct = acct_lock();
    let mut c = live("prio", r#""sl3_next_slot": "on""#); let mut z = c.token(90, 1000, &[]);
    // T2 arms on the coin: ours ends there; a T2 window's coin is never ours
    let mut t1 = coin(&mut c, 1, 1000, &[(G, 3.0)]); let w1 = arm(&mut c, &mut z, &t1, 1004); let g1 = shots(&c, w1); let e = t1.buy_tok(X, pct(6.0)); c.tx(1003, 905, vec![e], vec![]); let wt = c.p.armed[&t1.mint];
    assert!(wt != w1 && c.p.x90_arm_of(wt).is_none() && why(&c, w1) == "superseded" && g1.shots.alive(1004).is_some()); give(&mut c, &mut z, 1005, vec![pick(&t1, 1006)]); assert_eq!((skip(&c, &t1.mint).as_str(), c.p.armed[&t1.mint]), ("overlap_armed:t2", wt));
    // RA looks at the coin in 1015: a try for 1014 is good for 1014 only, although "next" is on; none for 1015; its window comes and the coin is RA's
    let mut t2 = coin(&mut c, 2, 1010, &[(G, 8.0), (BAD, 7.0)]); let d = t2.sell_tok(BAD, pct(7.0)); c.tx(1012, 5, vec![d], vec![]); c.clock(&mut z, 1013, 1013); let w2 = arm(&mut c, &mut z, &t2, 1014); assert_eq!(shots(&c, w2).shots.last().unwrap().dl, 0);
    give(&mut c, &mut z, 1014, vec![pick(&t2, 1015)]); assert_eq!(skip(&c, &t2.mint), "ra_looks"); c.clock(&mut z, 1015, 1015); let wr = c.p.armed[&t2.mint]; assert!(wr != w2 && c.p.rearm_w(wr) && c.p.x90_arm_of(wr).is_none()); give(&mut c, &mut z, 1015, vec![pick(&t2, 1016)]); assert_eq!(skip(&c, &t2.mint), "overlap_armed:rearm");
    // BOTH's live gate ends ours, a gate that only logs passes over it; SELLER2 and SWEEP never do
    let ls = |c: &Ctx| { let l = c.launches.clone(); move |m: &Pk| l.get(m).cloned() }; let t4 = coin(&mut c, 4, 1030, &[]); let w4 = arm(&mut c, &mut z, &t4, 1034); assert_eq!(shots(&c, w4).shots.last().unwrap().dl, 1); let lo = ls(&c);
    assert!(c.p.x90_gate(SR1, &t4.mint, 1033, t4.v, false, &lo, &|_| false).is_ok() && c.p.armed.get(&t4.mint) == Some(&w4)); assert_eq!(c.p.x90_gate(SL2, &t4.mint, 1033, t4.v, true, &lo, &|_| false).err().map(|e| e.0), Some("overlap_armed")); assert_eq!(c.p.armed.get(&t4.mint), Some(&w4));
    assert!(c.p.x90_gate(SR1, &t4.mint, 1033, t4.v, true, &lo, &|_| false).is_ok()); c.drain(); assert!(!c.p.armed.contains_key(&t4.mint) && why(&c, w4) == "superseded" && c.p.sl3.lv.win.is_empty());
    // our tries that can still land: BOTH and SELLER do not wait ("free"); with "wait" they do
    sl1_live(&mut c);
    for (k, free, s0) in [(5u8, true, 1040u64), (6, false, 1050)] {
        key(&mut c, &format!(r#""sl3_mode": "live", "sl2_inflight": "{}""#, if free { "free" } else { "wait" })); assert!(c.p.sl3.lv.on);
        let t = coin(&mut c, k, s0, &[]); let w = arm(&mut c, &mut z, &t, s0 + 4); shots(&c, w).out.store(s0 + 4, Ordering::SeqCst); let lo = ls(&c); let mut gate = |c: &mut Ctx, a: usize| c.p.x90_gate(a, &t.mint, s0 + 3, t.v, true, &lo, &|_| false).err().map(|e| e.0); let wait = (!free).then_some("blocked_inflight");
        assert_eq!((gate(&mut c, SL1), gate(&mut c, SR1), gate(&mut c, SL3)), (wait, wait, Some("blocked_inflight")), "ours always waits for our own last tries"); c.clock(&mut z, s0 + 5, s0 + 7); assert_eq!((gate(&mut c, SL1), gate(&mut c, SR1), gate(&mut c, SL3)), (None, None, None));
    }
    key(&mut c, r#""sl3_mode": "live""#);
    // SELLER's pick on OUR coin: its window, ours ends; on ANOTHER coin: ours ends too, and nothing of ours goes out while its tries can land
    let t = coin(&mut c, 7, 1070, &[]); let w = arm(&mut c, &mut z, &t, 1074); let g = shots(&c, w); give1(&mut c, &mut z, 1073, &t); let w1 = c.p.armed[&t.mint];
    assert!(c.p.x90_arm_of(w1) == Some(SL1) && why(&c, w) == "seller_first" && g.shots.alive(1074).is_some() && c.p.sl3.lv.win.is_empty(), "{}", why(&c, w)); give(&mut c, &mut z, 1073, vec![pick(&t, 1074)]); assert_eq!((skip(&c, &t.mint).as_str(), c.p.armed[&t.mint]), ("seller_first", w1));
    c.clock(&mut z, 1074, 1079); let (a, b) = (coin(&mut c, 8, 1080, &[]), coin(&mut c, 9, 1080, &[])); let w = arm(&mut c, &mut z, &a, 1084); give1(&mut c, &mut z, 1083, &b); assert!(c.p.x90_arm_of(c.p.armed[&b.mint]) == Some(SL1) && !c.p.armed.contains_key(&a.mint) && why(&c, w) == "seller_first");
    give(&mut c, &mut z, 1084, vec![pick(&a, 1085)]); assert_eq!(skip(&c, &a.mint), "seller_in_flight"); c.clock(&mut z, 1085, 1087); give(&mut c, &mut z, 1087, vec![pick(&a, 1088)]); assert!(c.p.armed.contains_key(&a.mint), "{}", skip(&c, &a.mint));
    done("prio");
}

/// his sale stops the tries; a fill: its own caps file, no price exit, sold behind two quiet slots; the other arms' counts are not touched; a restart goes on with them; THE FEE CAP
#[test]
fn dip114_live_sale_fill_exit_and_caps() {
    let _acct = acct_lock();
    let mut c = live("fill", ""); sl1_live(&mut c); let mut z = c.token(90, 1000, &[]);
    let mut t0 = coin(&mut c, 1, 1000, &[(X, 3.0)]); let w = arm(&mut c, &mut z, &t0, 1004); let g = shots(&c, w); let e = t0.sell_tok(X, pct(3.0)); c.tx(1003, 905, vec![e], vec![]); assert_eq!((g.shots.alive(1004), c.p.sl3.lv.n.sales), (None, 0));
    let e = t0.sell_tok(H, pct(2.0)); tb(&mut c, 1003, 906, e, HA, pct(3.0)); assert_eq!((g.shots.alive(1004).is_some(), c.p.sl3.lv.n.sales), (true, 1)); c.clock(&mut z, 1004, 1008);
    let mut t = coin(&mut c, 2, 1010, &[]); let (w, pid) = fill(&mut c, &mut z, &mut t, 1014); let r = c.ev("presend_live_fill").pop().unwrap(); assert_eq!((r["kind"].as_str(), c.p.pos[&t.mint].spend), (Some("sl3"), 490_000_000), "{r}");
    assert_eq!((c.p.rx62_exit(pid), c.p.sl3.lv.q.len(), c.p.sl1.lv.caps.as_ref().unwrap().fills), (Some((26, 60_000)), 1, 0)); let k = caps("fill"); assert_eq!((k.fills, k.buys.len(), k.open.len(), k.open[0].1), (1, 1, 1, 490_000_000));
    let b = coin(&mut c, 3, 1014, &[]); give(&mut c, &mut z, 1014, vec![pick(&b, 1015)]); assert_eq!(skip(&c, &b.mint), "position_open");
    c.p.cfg.dump_exit = Some((1, 1, 0.0)); c.p.d43.dx_live = true; let e = t.buy(X, 20 * S); c.tx(1015, 3, vec![e], vec![]); for i in 0..4 { let q = t.sell_tok(X, pct(5.0)); c.tx(1015, 4 + i, vec![q], vec![]); }
    c.clock(&mut z, 1016, 1017); assert!(c.p.pos[&t.mint].exit.is_none(), "no price exit"); c.clock(&mut z, 1018, 1018); let x = c.ev("presend_live_exit").pop().expect("two whole slots without a buy"); assert_eq!((x["why"].as_str(), x["kind"].as_str(), x["w"].as_u64()), (Some("sl3-quiet"), Some("sl3"), Some(w)), "{x}"); assert!(c.cmds.iter().any(|x| matches!(x, Cmd::Sell { .. })));
    close(&mut c, &t.mint, w, pid, 1018, -30 * M); let Some(Cmd::Realized { wd: Some((kind, _, tag)), .. }) = c.cmds.iter().find(|x| matches!(x, Cmd::Realized { .. })).cloned() else { panic!("{:?}", c.cmds) }; assert_eq!((kind, tag["name"].as_str()), ("sl3", Some("SELLER 3")));
    assert!(c.p.x90_failed(w, 81_480)); c.p.sl3_tick(); c.drain(); let k = caps("fill"); let k1 = c.p.sl1.lv.caps.clone().unwrap(); assert_eq!((k.fills, k.fees, k.realized, k.open.len()), (1, 81_480, -30 * M, 0)); assert_eq!((k1.fills, k1.fees, k1.realized), (0, 0, 0)); assert!(c.p.sl2.lv.caps.is_none(), "SELLER2 has none");
    // the coin we just sold: again from the third slot behind the sale on
    let e = t.buy_tok(H, pct(5.0)); tb(&mut c, 1019, 5, e, HA, pct(5.0)); c.clock(&mut z, 1019, 1019); give(&mut c, &mut z, 1019, vec![pick(&t, 1020)]); assert_eq!(skip(&c, &t.mint), "just_sold"); c.clock(&mut z, 1020, 1021); give(&mut c, &mut z, 1021, vec![pick(&t, 1022)]); assert_eq!(skip(&c, &t.mint), "just_sold", "the sale was seen over in 1019"); std::thread::sleep(Duration::from_millis(310)); c.p.atas.remove(&t.mint); give(&mut c, &mut z, 1022, vec![pick(&t, 1023)]); assert!(c.p.armed.contains_key(&t.mint), "{}", skip(&c, &t.mint));
    // THE LONGEST HOLD, THE CURVE'S END
    c.clock(&mut z, 1024, 1026); let mut t = coin(&mut c, 5, 1030, &[]); let (w, pid) = fill(&mut c, &mut z, &mut t, 1034); for s in 1035..=1059 { let e = t.buy([0x2E; 32], 1_000_000); c.tx(s, 5, vec![e], vec![]); assert_eq!(c.p.pos[&t.mint].exit.is_none(), s < 1059, "{s}"); } assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), Some("sl3-cap")); close(&mut c, &t.mint, w, pid, 1060, 0);
    // THE ENGINE STARTS AGAIN in the same run
    let mut c = { let k = caps_file("fill"); let b = std::fs::read(&k).unwrap(); let mut c = ctx("fill2"); std::fs::write(caps_file("fill2"), b).unwrap(); go_live(&mut c, ""); c }; let k = c.p.sl3.lv.caps.clone().unwrap(); assert_eq!((k.starts, k.fills, k.fees, k.realized, k.buys.len()), (2, 2, 81_480, -30 * M, 2));
    // THE FEE CAP: SELLER 3 alone goes back to log and is held; SELLER trades on
    sl1_live(&mut c); let t9 = coin(&mut c, 9, 1100, &[]); let mut z = c.token(91, 1100, &[]); let w9 = arm(&mut c, &mut z, &t9, 1104);
    assert!(c.p.x90_failed(w9, 299_918_519)); c.p.sl3_tick(); assert!(c.p.sl3.lv.on, "one lamport under it"); assert!(c.p.x90_failed(w9, 1)); c.p.sl3_tick(); c.drain(); assert_eq!((c.p.sl3.lv.on, c.p.sl3.lv.held, c.p.x90.arms[SL3].budget, c.p.sl2.sh.s3.want.load(Ordering::Relaxed), c.p.sl1.mode, mode(&c).as_str()), (false, true, Some("sl3_fee_cap"), false, M3::Live, "log"));
    assert!(!c.p.armed.contains_key(&t9.mint)); let b = c.ev("sl3_budget").pop().unwrap(); assert_eq!((b["why"].as_str(), b["fills"].as_u64()), (Some("sl3_fee_cap"), Some(2))); assert!(c.lines.iter().any(|l| l.contains("SELLER 3 STOPPED")));
    for _ in 0..3 { again(&mut c); } key(&mut c, r#""sl3_mode": "live""#); assert!(!c.p.sl3.lv.on, "held until the file says log once"); key(&mut c, r#""sl3_mode": "log""#); key(&mut c, r#""sl3_mode": "live""#); assert!(!c.p.sl3.lv.on && err(&c).contains("a limit is reached: sl3_fee_cap"), "{}", err(&c));
    // a higher cap, by the switch: log, then live: it goes on, with the true totals
    key(&mut c, r#""sl3_mode": "log", "sl3_fee_cap": 2.0"#); key(&mut c, r#""sl3_mode": "live", "sl3_fee_cap": 2.0"#); assert!(c.p.sl3.lv.on && c.p.sl3.lv.caps.as_ref().unwrap().fees == 300_000_000);
    done("fill"); done("fill2");
}

/// what no other test asks: the tries over 8 are "extra" ones; a yes-list from before the switch is not used after it; SELLER's waiting pick is looked at first; another arm's position keeps us out
#[test]
fn dip114_live_small_print() {
    let _acct = acct_lock();
    let mut c = live("small", ""); let mut z = c.token(90, 1000, &[]); let m = &c.p.sh.f47.more3; assert!(m.is_on() && !m.extra(8) && m.extra(9) && m.lanes() == 0);
    let t = coin(&mut c, 1, 1000, &[]); put(&c, vec![pick(&t, 1004)]); for w in ["log", "live"] { key(&mut c, &format!(r#""sl3_mode": "{w}""#)); } assert!(c.p.sl3.lv.on); c.clock(&mut z, 1003, 1003); assert_eq!((c.p.sl3.lv.n.picks, c.p.armed.len()), (0, 0));
    sl1_live(&mut c); let x = arbx::feeds::ExecInfo { index: 700, fee: 5_000, ok: true, trades: vec![], creates: vec![], mayhem: false }; put(&c, vec![pick(&t, 1005)]); c.clock(&mut z, 1004, 1004); assert_eq!(c.p.armed.len(), 1);
    let t = coin(&mut c, 2, 1010, &[]); c.clock(&mut z, 1013, 1013); put(&c, vec![pick(&t, 1014)]); let l = c.launches.clone(); let lo = move |m: &Pk| l.get(m).cloned();
    for (n, there) in [(1, false), (0, true)] { c.p.sl1.sh.n_picks.store(n, Ordering::Release); c.p.sl3_lv_exec(1013, &x, &lo, &|_| false); assert_eq!(c.p.armed.contains_key(&t.mint), there, "{n} picks of SELLER wait: {}", { c.drain(); skip(&c, &t.mint) }); }
    let mut a = coin(&mut c, 3, 1020, &[(G, 3.0)]); let e = a.buy_tok(X, pct(6.0)); c.tx(1023, 905, vec![e], vec![]); let w = c.p.armed[&a.mint]; assert!(c.p.x90_arm_of(w).is_none()); let sig = c.attempt(w, a.mint, 1023); c.fill(&mut a, sig, 1024, 9, 290_000_000); assert!(c.p.pos.contains_key(&a.mint));
    let b = coin(&mut c, 4, 1025, &[]); give(&mut c, &mut z, 1027, vec![pick(&b, 1028)]); assert_eq!((skip(&c, &b.mint).as_str(), c.p.armed.len()), ("position_open", 0));
    // the engine's own look at its start line knows the option (the launcher passes it on: logs/scripts/launcher114.sh of the handoff), and no word like it
    let a = |f: &str| crate::check_flags(&["snipe_engine", "--presend-live", f, "on"].map(String::from)); assert!(a(FLAG).is_ok(), "{:?}", a(FLAG)); assert!(a("--presend-live-seller4").is_err()); for f in [FLAG, super::super::ps116_more::FLAG] { assert!(a(f).is_ok() && super::super::BLSFLAGS.contains(&f), "{f}"); } assert!(open(Some("yes")).is_err() && !open(None).unwrap() && !open(Some("off")).unwrap());
    done("small");
}

/// RA or BOTH want the coin we hold: sold at once ("sl2_yield" "ra") or not ("own"); the curve's end sells; a window that came behind ours owns the tokens a read finds
#[test]
fn dip114_live_the_other_ways_out() {
    let _acct = acct_lock();
    let mut c = live("both", ""); let mut z = c.token(90, 1000, &[]); let mut t = coin(&mut c, 12, 1080, &[]); let (w, pid) = fill(&mut c, &mut z, &mut t, 1084); let l = c.launches.clone(); let lo = move |m: &Pk| l.get(m).cloned();
    for (live, x) in [(false, None), (true, Some("sl3-yield"))] { assert_eq!(c.p.x90_gate(SR1, &t.mint, 1084, t.v, live, &lo, &|_| false).unwrap_err().0, "blocked_position"); c.clock(&mut z, 1084, 1084); assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), x); } close(&mut c, &t.mint, w, pid, 1086, 0);
    for (tag, y) in [("ya", true), ("yo", false)] {
        let mut c = live(tag, if y { "" } else { r#""sl2_yield": "own""# }); let mut z = c.token(90, 1000, &[]); let mut t = c.token(1, 1000, &[(G, 8.0)]); let e = t.buy_tok(H, pct(7.0)); tb(&mut c, 1000, 50, e, HA, pct(7.0));
        let mut y3 = pick(&t, 1004); y3.p.real = Some((HA, pct(7.0))); give(&mut c, &mut z, 1003, vec![y3]); let w = c.p.armed[&t.mint]; let sig = c.attempt(w, t.mint, 1003); let e = t.sell_tok(H, pct(7.0)); tb(&mut c, 1004, 5, e, HA, 0); c.fill(&mut t, sig, 1004, 9, 480_000_000);
        for s in 1005..=1006 { let e = t.buy([0x2E; 32], 1_000_000); c.tx(s, 5, vec![e], vec![]); } assert!(c.p.pos[&t.mint].exit.is_none()); let e = t.buy([0x2E; 32], 1_000_000); c.tx(1007, 5, vec![e], vec![]); assert_eq!((c.p.pos[&t.mint].exit.map(|x| x.0), c.p.sl3.lv.n.yields), (y.then_some("sl3-yield"), y as u64)); done(tag);
    }
    let mut c = live("end", ""); let mut z = c.token(90, 1000, &[]); let mut t = coin(&mut c, 2, 1010, &[]); fill(&mut c, &mut z, &mut t, 1014); let e = t.buy(X, 90 * S); c.tx(1015, 3, vec![e], vec![]); assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), Some("sl3-curve-end"));
    let mut c = live("own", ""); let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 1, 1000, &[]); let w = arm(&mut c, &mut z, &t, 1004); assert_eq!(c.p.sl3_lv_whose(&t.mint), 0, "no try went out"); c.p.x90.arms[SL3].live.get_mut(&w).unwrap().sent = 1; assert_eq!(c.p.sl3_lv_whose(&t.mint), w);
    c.p.wins.get_mut(&w).unwrap().id += 1; assert_eq!(c.p.sl3_lv_whose(&t.mint), 0); c.p.wins.get_mut(&w).unwrap().id -= 1; c.p.disarm(w, "superseded"); assert_eq!(c.p.sl3_lv_whose(&t.mint), 0);
    for t in ["both", "end", "own"] { done(t); }
}

/// THE LOSS CAP, THE BUYS A DAY, a caps file that cannot be written, dead notes, SELLER2 off: back to log, said once, never up again by itself
#[test]
fn dip114_live_every_stop_goes_back_to_log() {
    let _acct = acct_lock();
    let stopped = |c: &mut Ctx, w: &str| { for _ in 0..3 { again(c); } let b = c.ev("sl3_budget"); assert!(!c.p.sl3.lv.on && c.p.sl3.lv.held && b.len() == 1 && b[0]["why"] == w && !c.p.sl2.sh.s3.want.load(Ordering::Relaxed) && mode(c) != "live", "{w}: {b:?} {:?}", c.p.sl3.lv.said); };
    // the loss cap: no further buy of the size cap fits under it
    let mut c = live("loss", r#""sl3_loss_cap": 1.0"#); let mut z = c.token(90, 1000, &[]); let mut t = coin(&mut c, 2, 1010, &[]); let (w, pid) = fill(&mut c, &mut z, &mut t, 1014); c.clock(&mut z, 1015, 1018); close(&mut c, &t.mint, w, pid, 1018, -21 * M); stopped(&mut c, "sl3_loss_cap");
    // the buys a day: reached with the second fill; the open position is still sold; 24 hours later there is room, but it takes the words
    let mut c = live("day", r#""sl3_buys_day": 2"#); let mut z = c.token(90, 1000, &[]);
    for (i, s) in [1014u64, 1034].into_iter().enumerate() { let mut t = coin(&mut c, 2 + i as u8, s - 4, &[]); let (w, pid) = fill(&mut c, &mut z, &mut t, s); c.p.sl3_tick(); c.drain(); assert_eq!(c.p.sl3.lv.on, i == 0); c.clock(&mut z, s + 1, s + 4); assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), Some("sl3-quiet")); close(&mut c, &t.mint, w, pid, s + 4, 5 * M); }
    stopped(&mut c, "sl3_buys_day"); key(&mut c, r#""sl3_mode": "log", "sl3_buys_day": 2"#); key(&mut c, r#""sl3_mode": "live", "sl3_buys_day": 2"#); assert!(!c.p.sl3.lv.on && err(&c).contains("2 buys in 24 hours"), "{}", err(&c));
    c.p.sl3.lv.ahead = 86_401; for _ in 0..3 { again(&mut c); } assert!(!c.p.sl3.lv.on, "not by itself"); key(&mut c, r#""sl3_mode": "log", "sl3_buys_day": 2"#); key(&mut c, r#""sl3_mode": "live", "sl3_buys_day": 2"#); assert!(c.p.sl3.lv.on, "{}", err(&c));
    // a buy only our token account showed counts for the day as well
    let mut c = live("read", r#""sl3_buys_day": 1"#); let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 1, 1000, &[]); let w = arm(&mut c, &mut z, &t, 1004); let _ = c.attempt(w, t.mint, 1003); c.p.x90.arms[SL3].live.get_mut(&w).unwrap().sent = 1; assert_eq!((c.p.sl3_lv_whose(&t.mint), c.p.sl2_lv_whose(&t.mint)), (w, 0));
    c.p.sl3_lv_read(w); c.p.sl3_lv_fill(w); let k = c.p.sl3.lv.caps.as_ref().unwrap(); assert_eq!((k.fills, k.buys.len()), (1, 1), "the feed's copy is not a second one"); stopped(&mut c, "sl3_buys_day");
    // its caps cannot be written; its notes' thread died; SELLER2's thread died; SELLER2 off (the keys go with it)
    let mut c = live("wr", ""); *c.p.sl3.lv.werr.lock().unwrap() = Some("disk full".into()); stopped(&mut c, "sl3_caps_file");
    let mut c = live("dead", ""); c.p.sl2.sh.s3.dead.store(true, Ordering::Release); stopped(&mut c, "sl3_no_picks"); key(&mut c, r#""sl3_mode": "log""#); key(&mut c, r#""sl3_mode": "live""#); assert!(!c.p.sl3.lv.on && err(&c).contains("died"));
    let mut c = live("dead2", ""); c.p.sl2.dead = true; stopped(&mut c, "sl3_no_picks");
    let mut c = live("off", ""); let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 1, 1000, &[]); let w = arm(&mut c, &mut z, &t, 1004); key(&mut c, r#""sl2": "off", "sl3_mode": "live""#); assert!(!c.p.sl3.lv.on && !c.p.armed.contains_key(&t.mint) && why(&c, w) == "mode" && !c.p.sl2.sh.s3.want.load(Ordering::Relaxed)); for _ in 0..3 { again(&mut c); } assert!(!c.p.sl3.lv.on);
    // LOG while its tries are out: the window ends; one that was out and lands is a position, counted and sold
    let mut c = live("log", ""); let mut z = c.token(90, 1000, &[]); let mut t = coin(&mut c, 2, 1020, &[]); let w = arm(&mut c, &mut z, &t, 1024); let g = shots(&c, w); let sig = c.attempt(w, t.mint, 1023); key(&mut c, r#""sl3_mode": "log""#); assert!(!c.p.armed.contains_key(&t.mint) && g.shots.alive(1024).is_some());
    let e = t.sell_tok(H, pct(5.0)); tb(&mut c, 1024, 5, e, HA, 0); c.fill(&mut t, sig, 1024, 9, 480_000_000); let pid = c.p.pos[&t.mint].pid; assert_eq!((c.p.pos[&t.mint].w, c.p.sl3.lv.caps.as_ref().unwrap().fills), (w, 1)); raw(&mut c, r#""sl2": "log""#); c.clock(&mut z, 1025, 1027); assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), Some("sl3-quiet")); close(&mut c, &t.mint, w, pid, 1028, 5 * M); assert_eq!(c.p.sl3.lv.caps.as_ref().unwrap().realized, 5 * M);
    // a limit taken out of the file, or a value it refuses, while it is live: no live without all four
    let mut c = live("gone", ""); raw(&mut c, r#""sl2": "log", "sl3_mode": "live", "sl3_size_cap": 0.98, "sl3_fee_cap": 0.3, "sl3_buys_day": 60"#); assert!(!c.p.sl3.lv.on && c.p.sl3.lv.held && err(&c).contains("sl3_loss_cap"), "{}", err(&c)); key(&mut c, r#""sl3_mode": "live""#); assert!(!c.p.sl3.lv.on, "not by itself");
    for t in ["loss", "day", "read", "wr", "dead", "dead2", "off", "log", "gone"] { done(t); }
}

/// by `dip114_live_the_run_stops_it` alone, in a process of its own (the engine's stop is one flag a process)
#[test]
#[ignore]
fn dip114_run_stops_inner() {
    let _acct = acct_lock();
    let try_ = |c: &mut Ctx, z: &mut Tk, k: u8, s: u64| -> std::result::Result<u64, String> { let t = coin(c, k, s, &[]); give(c, z, s + 3, vec![pick(&t, s + 4)]); c.p.armed.get(&t.mint).copied().ok_or_else(|| skip(c, &t.mint)) };
    let mut c = live("st", ""); let mut z = c.token(90, 990, &[]); assert!(try_(&mut c, &mut z, 1, 1000).is_ok()); c.clock(&mut z, 1004, 1008);
    // the flag that the kill switch and the profit lock set
    DIP_NO_FIRE.store(true, Ordering::SeqCst); assert_eq!(send_gate(&c.p.sh, true, 490_000_000), Some("stopped")); let e = try_(&mut c, &mut z, 2, 1010).unwrap_err(); assert!(e.contains("stopped"), "{e}"); DIP_NO_FIRE.store(false, Ordering::SeqCst);
    let mut c = live("br", ""); let mut z = c.token(90, 990, &[]); let t = coin(&mut c, 1, 1000, &[]); let w = arm(&mut c, &mut z, &t, 1004); c.p.sh.brk_until.store(u64::MAX, Ordering::SeqCst); give(&mut c, &mut z, 1004, vec![pick(&t, 1005)]); assert_eq!((skip(&c, &t.mint).as_str(), c.p.wins[&w].en_slot), ("breaker", 1004));
    c.clock(&mut z, 1005, 1008); let e = try_(&mut c, &mut z, 2, 1010).unwrap_err(); assert!(e.contains("breaker"), "{e}"); c.p.sh.brk_until.store(0, Ordering::SeqCst); assert!(try_(&mut c, &mut z, 3, 1020).is_ok());
    // the run's own fee budget: SELLER 3's failed tries are the wallet's
    c.p.test_fee(1_800_000_000 * S, 100_000_000); assert_eq!(send_gate(&c.p.sh, true, 490_000_000), Some("paused_fee_budget")); println!("dip114 inner: all of it ran");
}
#[test]
fn dip114_live_the_run_stops_it() {
    let o = std::process::Command::new(std::env::current_exe().unwrap()).args(["--ignored", "--nocapture", "--test-threads", "1", "dip114_run_stops_inner"]).output().unwrap(); let t = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(o.status.success() && t.contains("dip114 inner: all of it ran") && t.contains("1 passed"), "{}", &t[t.len().saturating_sub(4000)..]);
}

// ---------------------------------------------------------------------------------------------------------------- the sender thread (dry)
const ID3: u8 = SL3 as u8 + 2;
fn locks() -> (std::sync::MutexGuard<'static, ()>, std::sync::MutexGuard<'static, ()>) { (crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner()), acct_lock()) }
fn shot(slot: u64, ms: u64, gap: u64, n: u32, dl: u64) -> Shot { Shot { slot, min_out: 7_000_000_000 + slot, acct: HA, b: 25_050_000_000_001, lim: 3.1e-8, t0: arbx::fast::mono_ns() + ms * 1_000_000, gap: gap * 1_000_000, n, sent: 0, stop: None, dl } }
fn win_of(t: &mut t94::Th, id: u64, slot: u64, arm: u8) -> (SWin, Arc<Wn>) {
    let mut w = t.win(id, arm, slot, true); w.spend = 490_000_000; let x = Arc::new(Wn { shots: Shots::default(), g: guard(ps84_guardcfg::program(), None), out: AtomicU64::new(0) });
    let f = &t.p.sh.f47; match arm as usize - 2 { SL3 => &f.sl3, SL2 => &f.sl2, _ => &f.sl1 }.put(id, x.clone()); (w, x)
}
fn wide() -> Cfg { let mut c = t94::cfg_of(&[]); c.path_max_per_sec = 400; c.max_per_sec = 1200; c }
fn set(sh: &Shared) { let k = &sh.f47.sw3; k.max_tries.store(13, Ordering::Relaxed); k.give_way.store(arbx::seller::two::load::GW_TRUE, Ordering::Relaxed); k.cell.store(0, Ordering::Relaxed); sh.f47.more3.set([13; 3], 8, 0); }
/// THE SENDER: 13 tries at SELLER2's price and lanes, its plan cell; the ones over 8 leave half of a lane free; T2's, RA's and SELLER's tries beside them are the same; late tries carry the next slot as their last
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip114_live_through_the_real_sender() {
    let _g = locks(); struct Held; impl Drop for Held { fn drop(&mut self) { *x90::HOLD.lock().unwrap_or_else(|e| e.into_inner()) = None; } } *x90::HOLD.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::thread::current().id()); let _h = Held;
    const Z: u64 = 11_400_000; t94::book(Z); let mut id = 114_000_000u64;
    let mut go = |t: &mut t94::Th, arm: u8, c: usize, n: u32, dl: u64, beside: Option<u8>| { let sh = t.sh(); id += 10; let slot = t94::at(Z, c, 10 + (id / 10) % 80); if let Some(a) = beside { let w = t.win(id + 5, a, slot, true); t.push(w); }
        let (w, x) = win_of(t, id, slot, arm); assert!(x.shots.put(shot(slot + 1, 5, 15, n, dl))); sh.slot.store(slot, Ordering::Relaxed); t.push(w); t.run(270); x.shots.close(); let v = t.tries(id); sh.wins.lock().unwrap().clear(); t.run(3); x90::del(id); (v, slot) };
    let mut t = t94::Th::new(wide(), [None; 3]).await; let sh = t.sh(); set(&sh); sh.f47.sw2.max_tries.store(13, Ordering::Relaxed); sh.f47.sw2.give_way.store(arbx::seller::two::load::GW_TRUE, Ordering::Relaxed);
    // the same tries as SELLER2's 13: price, tip, lanes' names, limit of compute; only the name of the arm differs
    let what = |v: &[serde_json::Value]| { let mut p: Vec<String> = v.iter().map(|r| r["path"].as_str().unwrap().into()).collect(); p.sort(); p.dedup(); (v.len(), t94::prices(v), p) };
    for c in 0..3 { let (a, s) = go(&mut t, ID3, c, 13, 0, None); let (b, _) = go(&mut t, SL2 as u8 + 2, c, 13, 0, None); assert_eq!(what(&a), what(&b), "{:?}", sh.f47.sl3.skips.lock().unwrap()); assert!(a.len() == 13 && a.iter().all(|r| r["kind"] == "sl3" && r["deadline"].as_u64() == Some(s + 1) && r.get("sl2").is_none() && !r["path"].as_str().unwrap().contains("nozomi")), "{}", a[0]); }
    let j = sh.f47.more3.json().unwrap(); assert_eq!((j["extra_due"].as_u64(), j["extra_sent"].as_u64(), j["extra_on_own_lanes"].as_u64()), (Some(15), Some(15), Some(0)), "{j}");
    // good for the next slot too
    let (a, s) = go(&mut t, ID3, 1, 13, 1, None); assert!(a.len() == 13 && a.iter().all(|r| r["deadline"].as_u64() == Some(s + 2)), "{}", a[0]);
    // SELLER2's plan cell, or SELLER's, or none, as SELLER2's own key says
    let p = t94::plan(r#"{"name": "s3", "arms": {"sl2": {"when": "all", "bam": {"tries": 11, "prices": [{"cu_price": 60000, "n": 11}], "lanes": ["flashblock-ps", "speedlanding-ps"]}}, "sl1": {"when": "all", "bam": {"tries": 12, "prices": [{"cu_price": 70000, "n": 12}]}}}}"#); t94::put(&sh, Some(t94::state(true, ps94_sp1::Ab::Off, &p, None)));
    for (cell, price) in [(0u8, 60_000u64), (1, 70_000)] { sh.f47.sw3.cell.store(cell, Ordering::Relaxed); let (a, _) = go(&mut t, ID3, 0, 13, 0, None); assert!(a.len() == 13 && t94::prices(&a).iter().all(|p| *p == price), "{} {:?}", a.len(), t94::prices(&a)); } sh.f47.sw3.cell.store(0, Ordering::Relaxed); t94::put(&sh, None);
    // GIVE WAY by a number: at most so many while T2 / RA / BOTH is armed; "true" leaves 13 or less as SELLER2's rule says
    let n0 = go(&mut t, ID3, 1, 13, 0, Some(0)).0.len(); sh.f47.sw3.give_way.store(3, Ordering::Relaxed); let n = go(&mut t, ID3, 1, 13, 0, Some(0)).0.len(); assert_eq!((n0, n), (13, 3)); sh.f47.sw3.give_way.store(arbx::seller::two::load::GW_TRUE, Ordering::Relaxed);
    // a window without its part: nothing
    let id = 114_090_000u64; let q = t.win(id, ID3, t94::at(Z, 0, 99), true); t.push(q); t.run(60); assert!(t.tries(id).is_empty() && sh.f47.sl3.skips.lock().unwrap().get("sl3_no_part").is_some_and(|n| *n > 0)); sh.wins.lock().unwrap().clear(); x90::del(id); t.end();
    // THE OTHERS BESIDE IT: T2's, RA's and SELLER's tries with and without ours; SELLER's are built first
    let mut n = Vec::new();
    for with in [false, true] {
        let mut t = t94::Th::new(wide(), [None; 3]).await; let sh = t.sh(); set(&sh); let slot = t94::at(Z, 0, 97); let b = 114_100_000u64; sh.slot.store(slot, Ordering::Relaxed); t.run(5);
        for (id, arm) in [(b + 1, 0u8), (b + 2, 1)] { let w = t.win(id, arm, slot, true); t.push(w); }
        let (w1, x1) = win_of(&mut t, b + 10, slot, SL1 as u8 + 2); assert!(x1.shots.put(shot(slot + 1, 20, 12, 8, 0))); let (w3, x3) = win_of(&mut t, b + 20, slot, ID3); if with { assert!(x3.shots.put(shot(slot + 1, 20, 12, 13, 0))); t.push(w3); } t.push(w1); t.run(190); sh.slot.store(slot + 1, Ordering::Relaxed); t.run(60);
        let (v1, v3) = (t.tries(b + 10), t.tries(b + 20)); assert_eq!((v1.len(), v3.len()), (8, if with { 13 } else { 0 }), "{:?}", sh.f47.sl3.skips.lock().unwrap()); if with { for i in 0..8 { assert!(v1[i]["t"].as_u64() < v3[i]["t"].as_u64(), "try {i}: SELLER's is built first"); } }
        n.push(([b + 1, b + 2].map(|w| t.tries(w).iter().map(|r| (r["n"].to_string(), (r["kind"].clone(), r["cu_price"].clone(), r["tip"].clone(), r["min_out"].clone(), r["deadline"].as_u64().unwrap() - r["slot"].as_u64().unwrap()))).collect::<BTreeMap<_, _>>()), v1.iter().map(|r| (r["min_out"].clone(), r["cu_price"].clone(), r["deadline"].clone(), r["sl1"]["b"].clone())).collect::<Vec<_>>()));
        for i in [b + 10, b + 20] { x90::del(i); } t.end();
    }
    assert_eq!(n[0].1, n[1].1, "SELLER's eight"); for i in 0..2 { let (x, y) = (&n[0].0[i], &n[1].0[i]); assert!(x.len() > 5 && x.len().abs_diff(y.len()) <= 2 && x.iter().all(|(k, v)| y.get(k).is_none_or(|z| z == v)), "{x:?} and {y:?}"); }
    // LITTLE ROOM: 5 a second on each lane. An extra try takes no more than half of it; what finds no room is left out and counted, never sent later
    let mut t = t94::Th::new(wide(), [Some(5); 3]).await; let sh = t.sh(); set(&sh); let (v, _) = go(&mut t, ID3, 1, 13, 0, None); let m = &sh.f47.more3; let mut on = std::collections::HashMap::new();
    for r in &v { let n = on.entry(r["path"].to_string()).or_insert(0); assert!(r["sl3"]["extra"] == false || *n <= 2, "{r}"); *n += 1; } let left: u64 = m.json().unwrap()["extra_left_out"].as_object().unwrap().values().map(|x| x.as_u64().unwrap()).sum(); assert!(v.len() < 13 && m.due.load(Ordering::Relaxed) == m.sent.load(Ordering::Relaxed) + left && left > 0, "{} {:?}", v.len(), m.json()); t.end();
    t94::put(&sh, None); lat::test_book(0, None);
}
/// NOZOMI NEVER CARRIES ONE: a route that names it first, in the sender's own function; SELLER2's try beside it takes it as today
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip114_live_never_on_nozomi() {
    let _g = locks(); const Z: u64 = 11_500_000; t94::book(Z); let mut t = t94::Th::new(t94::cfg_of(&[]), [None; 3]).await; let sh = t.sh(); set(&sh); std::env::set_var("ARB_TEST_DIP94_KEY", "t94-not-a-key");
    let f = |n: &str, k: &str, h: &str| { let (q, e) = if k == "nozomi" { ("?c=${ARB_TEST_DIP94_KEY}", "") } else { ("", "token_env = \"ARB_TEST_DIP94_KEY\"\n") }; toml::from_str::<arbx::config::SendPath>(&format!("name = \"{n}\"\nkind = \"{k}\"\nurl = \"https://{h}:1/{q}\"\n{e}tip_lamports = 1000000\n")).unwrap() };
    let mk = |v: Vec<arbx::config::SendPath>, cfg: Cfg| async move { let (paths, _) = send::Paths::new(&v, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap(); let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
        routes.insert("default".into(), paths.list.iter().map(|p| RouteP { path: p.clone(), fast: None, bucket: send::TokenBucket::new(400.0, 100) }).collect()); let sk = SigningKey::from_bytes(&[0x63; 32]); SCfg { cfg, user: sk.verifying_key().to_bytes(), key: sk, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None } };
    let cf = t.cfg.clone(); let slot = t94::at(Z, 0, 10); let mut id = 115_000_000u64;
    let mut go = |sc: &mut SCfg, arm: usize, n: u32, spoil: &dyn Fn(&Wn, &mut Shot)| {
        id += 1; sh.slot.store(slot, Ordering::Relaxed); for q in [&sh.f47.sl2, &sh.f47.sl3] { q.skips.lock().unwrap().clear(); } let (w, x) = win_of(&mut t, id, slot, arm as u8 + 2); let (n, dl) = (n % 100, (n >= 100) as u64); let s = shot(slot + 1, 0, 1, 13, dl); assert!(x.shots.put(s)); let ((out, orx), (atx, _arx)) = (crossbeam_channel::unbounded(), crossbeam_channel::unbounded()); let mut global = send::TokenBucket::new(400.0, 100); let mut g105 = Default::default();
        for i in 1..=n { let mut w = w.clone(); w.n = i - 1; let mut j = Job { w, x: x.clone(), s: Shot { sent: i, ..s }, arm }; spoil(&j.x, &mut j.s); let mut q = vec![j]; send_pass(&sh, &mut g105, sc, &mut global, &out, &atx, &mut q, None, &FxHashMap::default(), &mut Vec::new(), &mut Vec::new(), &mut FxHashMap::default()); }
        x90::del(id); let k = if arm == SL3 { &sh.f47.sl3 } else { &sh.f47.sl2 }; (orx.try_iter().filter_map(pslive::Out::rec).filter(|r| r["ev"] == "presend_attempt").map(|r| r["path"].as_str().unwrap().to_string()).collect::<Vec<_>>(), k.skips.lock().unwrap().iter().map(|(k, v)| (*k, *v)).collect::<Vec<_>>())
    };
    // one lane, and it is nozomi: nothing, counted by name; SELLER2's own tries are not touched by this rule
    let mut a = mk(vec![f("nozomi-ps", "nozomi", "127.0.0.1")], cf.clone()).await; let (v, k) = go(&mut a, SL3, 3, &|_, _| {}); assert!(v.is_empty() && k.iter().map(|x| x.1).sum::<u64>() == 3 && k.iter().all(|x| x.0 == "nozomi_never"), "{v:?} {k:?}"); assert_eq!(go(&mut a, SL2, 3, &|_, _| {}).0.len(), 3);
    // ... beside another lane: that one carries every try of ours
    let mut b = mk(vec![f("nozomi-ps", "nozomi", "127.0.0.1"), f("flashblock-ps", "flash-block", "127.0.0.1")], cf.clone()).await; let (v, k) = go(&mut b, SL3, 6, &|_, _| {}); assert!(v.len() == 6 && v.iter().all(|p| p == "flashblock-ps"), "{v:?} {k:?}"); assert!(go(&mut b, SL2, 6, &|_, _| {}).0.iter().any(|p| p == "nozomi-ps"));
    // THE LAST LOOK, for our jobs
    assert_eq!(go(&mut b, SL3, 1, &|x, _| x.shots.close()), (vec![], vec![("sl3_ended", 1)])); assert_eq!(go(&mut b, SL3, 1, &|x, _| assert_eq!(x.shots.sale(&HA, slot + 1), 1)), (vec![], vec![("sl3_sale_seen", 1)])); assert_eq!(go(&mut b, SL3, 1, &|_, s| s.b = 0), (vec![], vec![("sl3_no_check", 1)]), "nothing leaves without the check on his balance");
    let s2 = sh.clone(); assert_eq!(go(&mut b, SL3, 1, &move |_, _| s2.slot.store(slot + 2, Ordering::Relaxed)), (vec![], vec![("sl3_slot_over", 1)])); let s2 = sh.clone(); assert_eq!(go(&mut b, SL3, 101, &move |_, _| s2.slot.store(slot + 2, Ordering::Relaxed)), (vec![], vec![("sl3_slot_over", 1)]), "good for the next slot, but none is SENT in it: they are the same 13 tries");
    t.end(); lat::test_book(0, None);
}

/// A whole engine command as the launcher builds it (a file, one word a line, named by DIP114_WORDS) through the check of the start line AND the pre-send arms' own option reader, which a real start reaches only behind
/// the wallet and the network (logs/scripts/startline114.py of the handoff runs it on r152's words)
#[test]
#[ignore]
fn dip114_words_of_a_start() {
    let f = std::env::var("DIP114_WORDS").expect("DIP114_WORDS"); let a: Vec<String> = std::fs::read_to_string(&f).unwrap().lines().map(String::from).collect(); let v = |f: &str| a.iter().position(|x| x == f).map(|i| a[i + 1].as_str());
    crate::check_flags(&a).unwrap(); let cap = (v("--max-sol").unwrap().parse::<f64>().unwrap() * 1e9) as u64; let c = pslive::Cfg::from_argv(&a, &arbx::presend::Params::default(), a.iter().any(|x| x == "--live"), cap).unwrap().unwrap();
    assert!(c.c43.tbal && c.rearm.on, "what SELLER 3 needs besides"); println!("{} words read; {:?} -> may be live: {:?}", a.len(), v(FLAG), open(v(FLAG)));
}
#[path = "dip116_minsold_tests.rs"]
mod dip116_minsold_tests;
#[path = "dip123_limitx_live_tests.rs"]
mod dip123_limitx_live_tests;
