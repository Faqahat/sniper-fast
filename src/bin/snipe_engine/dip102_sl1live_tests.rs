// =====================================================================================================================
// dip102 engine tests: SELLER's SENDING PART (ps101_sl1live.rs; the pure pieces' own tests: src/seller_live.rs; the scores and the log: dip100_sl1_tests.rs)
//  * THE TABLES of ps90_x.rs: the fourth entry; BOUNCER's, SEER's / BOTH's and RECON's values are what they were
//  * the keys; "live" REFUSED in a run that sends; what else it asks for; the first-read hold; the caps file, a restart, a damaged file
//  * a pick: every reason for no try; the coin-slot's numbers; the window, its second slot, its end
//  * WHO GOES FIRST: T2, RA, BOTH end it; it never takes a coin they have; where RA looks it sends nothing; a gate that only logs passes over it
//  * his sale stops the tries; a fill: no price exit, sold behind 2 quiet slots, at the cap, or as soon as RA / BOTH wants the coin
//  * the caps: back to log, held, over a restart
//  * THE CHECK ON HIS BALANCE is in the built transaction, or it is not sent; the room above the reserve
//  * THE SENDER THREAD (dry): the coin-slot's tries, their deadline, limit and guard; nothing after his sale; a plan's price, tries and lanes; the
//    windows beside it send as without it
// =====================================================================================================================
use super::super::dip63_golden_tests as gold;
use super::super::ps93_both::dip93_both_tests::{pct, Ctx, Tk};
use super::super::ps100_sl1::{ctl_parse, Ctl, Keys, KEYS, KEY_ONE};
use super::super::ps90_x::{BN1, KINDS, NAMES, REC1, SR1, TAGS, XW};
use super::*;
use arbx::feeds::TokBal;
type POut = pslive::Out;
use super::super::ps55_mh1::Kv;

const S: u64 = 1_000_000_000;
const USER: Pk = [0x5Au8; 32];
/// the holder our tries wait for, his token account, another holder over 6 %, a dumper, a buyer
const H: Pk = [0xA1u8; 32];
const HA: Pk = [0xA2u8; 32];
const G: Pk = [0xB1u8; 32];
const BAD: Pk = [0xBDu8; 32];
const X: Pk = [0xE1u8; 32];
const FLAGS: [&str; 7] = ["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3", "--presend-live-tbal", "on", "--presend-live-fam-log"];

fn parse(j: &str) -> std::result::Result<Ctl, String> { ctl_parse(j.as_bytes(), &Keys::default(), S) }
fn caps_file(tag: &str) -> String { std::env::temp_dir().join(format!("dip102_{}_{tag}.sl1caps", std::process::id())).display().to_string() }
/// an engine that may go live: CROWDEXIT checked, its own caps file (the tests have no word of their own: the release's rule is the one that runs)
fn ctx(tag: &str) -> Ctx {
    let mut c = Ctx::new(&format!("d102{tag}"), &FLAGS);
    c.p.d43_start();
    c.p.cx68.live = ps68_cx::LiveSt::Live;
    let f = caps_file(tag);
    let _ = std::fs::remove_file(&f);
    c.p.sl1.lv.caps_path = Some(f);
    c
}
/// the keys as a control file of the first live says them: the three of MONEY always there (dip102's values where the test names none)
fn key(c: &mut Ctx, j: &str) { let m: String = [("sl1_size", "0.25"), ("sl1_loss_cap", "0.5"), ("sl1_fee_cap", "0.3")].iter().filter(|(k, _)| !j.contains(k)).map(|(k, v)| format!(", \"{k}\": {v}")).collect(); raw(c, &format!("{j}{m}")) }
/// the keys exactly as written
fn raw(c: &mut Ctx, j: &str) { let k = c.p.sl1.k.clone(); c.p.sl1_apply(ctl_parse(format!("{{{j}}}").as_bytes(), &k, S), "t"); c.drain(); }
fn live(tag: &str, more: &str) -> Ctx {
    let mut c = ctx(tag);
    let m = if more.is_empty() { String::new() } else { format!(", {more}") };
    key(&mut c, &format!(r#""sl1": "log"{m}"#));
    key(&mut c, &format!(r#""sl1": "live"{m}"#));
    assert!(c.p.sl1.mode == M3::Live && c.p.sl1.lv.on && c.p.x90.arms[SL1].mode == M3::Live, "{:?}", c.lines);
    c
}
/// a tx of one trade after which the trader's account `acct` holds `bal`
fn tb(c: &mut Ctx, slot: u64, idx: u64, e: arbx::dip::TradeEvent, acct: Pk, bal: u64) {
    let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x02; sig[17..49].copy_from_slice(&e.mint);
    arbx::feeds::tbal_note(&sig, vec![TokBal { mint: e.mint, owner: e.user, acct, amount: bal }]);
    c.tx_sig(slot, idx, sig, e.user, vec![e], vec![]);
}
/// a coin whose holder H has `p` % in his one account
fn coin(c: &mut Ctx, k: u8, s0: u64, p: f64, more: &[(Pk, f64)]) -> Tk {
    let mut t = c.token(k, s0, more);
    let e = t.buy_tok(H, pct(p));
    tb(c, s0, 50, e, HA, pct(p));
    t
}
fn pick(t: &Tk, slot: u64) -> Pick { Pick { mint: t.mint, slot, holder: H, acct: HA, bal: pct(5.0), v: t.v as f64, ev: (3e-4, 2e-4), t_slot: now_ns() } }
/// the arm's thread hands picks over; the next tx of another coin (slot `s`: the slot our clock is in) brings them to the loop
fn give(c: &mut Ctx, z: &mut Tk, s: u64, v: Vec<Pick>) {
    c.p.sl1.sh.n_picks.store(v.len(), Ordering::Release);
    *c.p.sl1.sh.picks.lock().unwrap() = v;
    c.clock(z, s, s);
}
fn skip(c: &Ctx, m: &Pk) -> String { let r = c.last("sl1_skip", m); format!("{}{}", r["why"].as_str().unwrap_or("-"), r["by"].as_str().map_or(String::new(), |d| format!(":{d}"))) }
fn why(c: &Ctx, w: u64) -> String { c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == w).map(|r| r["why"].as_str().unwrap_or("").to_string()).unwrap_or_default() }
fn shots(c: &Ctx, w: u64) -> Arc<Wn> { c.p.sh.f47.sl1.get(w).expect("the sender's part") }

/// the other arms' lines of ps90_x.rs's tables are what they were in dip101
#[test]
fn dip102_the_others_values_are_unchanged() {
    assert_eq!((BN1, SR1, REC1, SL1), (0, 1, 2, 3));
    // (dip111 put SELLER2 behind them)
    assert_eq!((&KINDS[..4], &NAMES[..4], &TAGS[..4]), (&["bn1", "sr1", "rec1", "sl1"][..], &["BOUNCER", "SEER", "RECON", "SELLER"][..], &[" [bn1]", " [sr1]", " [rec1]", " [sl1]"][..]));
    let d = |cap: u64| XKeys { cap, limit: 0.12, size: 250_000_000, k: None, max_windows: 4, cooldown: 2, exit_slots: None, exit_ms: None, bd_run: false, rg_run: true, max_fills: 100, fee_cap: 300_000_000, loss_cap: 300_000_000, max_vsol: None, max_age: None };
    let x = x90::X90::default();
    assert_eq!((&x.arms[BN1].k, &x.arms[SR1].k, x.any), (&d(10), &d(3), false));
    assert_eq!(x.arms[REC1].k, XKeys { size: 490_000_000, rg_run: false, max_fills: 80, fee_cap: 600_000_000, loss_cap: 500_000_000, ..d(3) });
    // BOTH's own values (its part's on)
    let b = super::super::ps93_both::xkeys();
    assert_eq!(b, XKeys { size: 490_000_000, rg_run: false, max_fills: 80, fee_cap: 300_000_000, loss_cap: 500_000_000, ..d(3) });
    assert_eq!(x.arms[SL1].k, XKeys { cap: 1, limit: 0.08, k: Some(8), max_windows: 1, cooldown: 0, exit_slots: Some(26), exit_ms: Some(60_000), rg_run: false, max_fills: 60, loss_cap: 500_000_000, ..d(1) });
    assert!(x.arms.iter().all(|a| a.mode == M3::Off && !a.held && a.budget.is_none()));
    // the send plan's arms: the state arms' order and which of them wait for a rival's "yes" are as before; SELLER needs none
    let a: Vec<(&str, bool)> = ps94_sp1::arms().iter().map(|a| (a.name, a.pass)).collect();
    assert_eq!(a[2..6], [("bn1", false), ("sr1", true), ("rec1", true), ("sl1", false)]);
}

#[test]
fn dip102_keys() {
    let d = LKeys::default();
    assert_eq!((d.start_ms, d.gap_ms, d.quiet, d.cap, d.fills, d.fees, d.loss, d.cu_price, d.ra_try, d.yield_ra, d.free), (160, 0, 2, 25, 60, 300_000_000, 500_000_000, 0, false, true, false));
    assert_eq!(d.state().iter().map(|x| x.0).collect::<Vec<_>>(), LKEYS.to_vec());
    let c = parse(r#"{"sl1": "live", "sl1_start_ms": 120, "sl1_gap_ms": 20, "sl1_quiet": 3, "sl1_cap": 20, "sl1_max_fills": 10, "sl1_fee_cap": 0.1, "sl1_loss_cap": 0.2, "sl1_cu_price": 90000, "sl1_ra_look": "try", "sl1_yield": "own", "sl1_inflight": "free"}"#).unwrap();
    assert!(c.errs.is_empty() && c.mode == Kv::Val(M3::Live), "{:?}", c.errs);
    assert_eq!(c.k.l, LKeys { start_ms: 120, gap_ms: 20, quiet: 3, cap: 20, fills: 10, fees: 100_000_000, loss: 200_000_000, cu_price: 90_000, ra_try: true, yield_ra: false, free: true, ..d });
    // the caps are the first test's: a key can only lower them. Refused: the value in force stays
    for (j, k) in [(r#""sl1_max_fills": 61"#, "sl1_max_fills"), (r#""sl1_fee_cap": 0.31"#, "sl1_fee_cap"), (r#""sl1_loss_cap": 1.01"#, "sl1_loss_cap"), (r#""sl1_quiet": 0"#, "sl1_quiet"), (r#""sl1_cap": 0"#, "sl1_cap"), (r#""sl1_ra_look": "no""#, "sl1_ra_look"),
        (r#""sl1_yield": true"#, "sl1_yield"), (r#""sl1_start_ms": -1"#, "sl1_start_ms"), (r#""sl1_cu_price": 600000"#, "sl1_cu_price"), (r#""sl1_fill_cap": 5"#, "sl1_fill_cap")] {
        let e = ctl_parse(format!("{{{j}, \"sl1_place\": 7}}").as_bytes(), &c.k, S).unwrap();
        assert!(e.errs.len() == 1 && e.errs[0].0 == k && e.k.b.place == 7, "{j}: {:?}", e.errs);
        if LKEYS.contains(&k) { let v = |k0: &Keys| k0.state().into_iter().find(|x| x.0 == k).unwrap().1; assert_eq!(v(&e.k), v(&c.k)); }
    }
    assert!(KEYS.iter().chain([&KEY_ONE]).all(|k| !LKEYS.contains(k)));
}

/// "live" in a run that sends whose control file does not say its money: refused aloud, once; nothing of the sending part runs, no file is touched
#[test]
fn dip103_no_defaults_for_money() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    assert!(RELEASED, "the owner's word of 25 Dec for this build");
    assert!(!Ctx::new("d103cfg", &FLAGS).p.cfg.dry, "every test here is a run that sends");
    let err = |c: &Ctx| c.ev("presend_live_ledger_mode").into_iter().rev().find(|r| r["ok"] == false).map(|r| r["err"].as_str().unwrap().to_string()).unwrap_or_default();
    let mut c = ctx("ref");
    raw(&mut c, r#""sl1": "log""#);
    const M: [&str; 3] = [r#""sl1_size": 0.15"#, r#""sl1_loss_cap": 0.2"#, r#""sl1_fee_cap": 0.1"#];
    const K: [&str; 3] = MONEY;
    // each of them missing, alone and together; null, a word, zero, and more than the first test's caps are no money said either
    for m in 0..7usize {
        let j: Vec<&str> = std::iter::once(r#""sl1": "live""#).chain((0..3).filter(|i| m >> i & 1 == 1).map(|i| M[i])).collect();
        raw(&mut c, r#""sl1": "log""#); raw(&mut c, &j.join(", "));
        let e = err(&c); assert!(c.p.sl1.mode == M3::Log && !c.p.sl1.lv.held && e.contains("written in the control file"), "{e}");
        for i in 0..3 { assert_eq!(e.contains(K[i]), m >> i & 1 == 0, "{e}"); }
    }
    for bad in [r#""sl1_size": null"#, r#""sl1_size": "0.15""#, r#""sl1_size": 0"#, r#""sl1_size": 1.5"#, r#""sl1_loss_cap": 0"#, r#""sl1_loss_cap": 1.001"#, r#""sl1_loss_cap": null"#, r#""sl1_fee_cap": 0.301"#, r#""sl1_fee_cap": true"#] {
        let j: Vec<&str> = std::iter::once(r#""sl1": "live""#).chain((0..3).map(|i| if bad.contains(K[i]) { bad } else { M[i] })).collect();
        raw(&mut c, r#""sl1": "log""#); raw(&mut c, &j.join(", "));
        assert!(c.p.sl1.mode == M3::Log && c.p.sl1.lv.unset.len() == 1 && bad.contains(c.p.sl1.lv.unset[0]) && c.p.sl1.lv.said.as_ref().unwrap().contains("written in the control file"), "{bad}: {:?}", c.p.sl1.lv.said);
    }
    assert!(!c.p.sl1.lv.on && !c.p.sl1.lv.run && !c.p.sl1.sh.want.load(Ordering::Relaxed) && c.p.x90.arms[SL1].mode == M3::Off && c.p.sl1.lv.caps.is_none() && !std::path::Path::new(&caps_file("ref")).exists());
    let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 1, 1000, 5.0, &[]);
    give(&mut c, &mut z, 1003, vec![pick(&t, 1004)]);
    assert!(c.p.armed.is_empty() && !c.p.x90.any && c.ev("sl1_skip").is_empty());
    // the same refusal twice is said once
    raw(&mut c, r#""sl1": "live""#); let n = c.recs.len(); raw(&mut c, r#""sl1": "live""#); assert_eq!(c.recs.len(), n);
    // all three: it goes, with what the file says and nothing else
    let all = format!(r#""sl1": "live", {}"#, M.join(", "));
    raw(&mut c, &all);
    let x = &c.p.x90.arms[SL1]; assert_eq!((c.p.sl1.mode, x.mode, x.k.size, x.k.loss_cap, x.k.fee_cap, x.k.max_fills), (M3::Live, M3::Live, 150_000_000, 200_000_000, 100_000_000, 60));
    assert!(c.lines.iter().any(|l| l.contains("SELLER LIVE: 0.150 SOL") && l.contains("caps 60 fills / 0.100 SOL fees / 0.200 SOL loss")), "{:?}", c.lines.last());
    // one of them taken out, or spoiled, while it is live: back to log at once, its window ends, no buy at a default
    for spoil in [r#""sl1": "live", "sl1_size": 0.15, "sl1_fee_cap": 0.1"#, r#""sl1": "live", "sl1_size": 0.15, "sl1_loss_cap": 9, "sl1_fee_cap": 0.1"#] {
        raw(&mut c, &all); assert!(c.p.sl1.mode == M3::Live);
        raw(&mut c, spoil);
        assert!(c.p.sl1.mode == M3::Log && !c.p.sl1.lv.on && c.p.x90.arms[SL1].mode == M3::Log && !c.p.sl1.sh.want.load(Ordering::Relaxed) && err(&c).contains("sl1_loss_cap"), "{spoil}");
    }
    let _ = std::fs::remove_file(caps_file("ref"));
}
/// what else a live needs; a live at the first read is held; the same refusal is said once
#[test]
fn dip102_live_needs_and_the_hold() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let err = |c: &Ctx| c.ev("presend_live_ledger_mode").into_iter().rev().find(|r| r["ok"] == false).map(|r| r["err"].as_str().unwrap().to_string()).unwrap_or_default();
    let mut c = ctx("need");
    key(&mut c, r#""sl1": "live""#);
    assert!(c.p.sl1.mode == M3::Log && c.p.sl1.lv.held && err(&c).contains("HELD"));
    let n = c.recs.len(); key(&mut c, r#""sl1": "live""#); assert_eq!(c.recs.len(), n, "said once");
    key(&mut c, r#""sl1": "log""#);
    key(&mut c, r#""sl1": "live", "sl1_rule": "young""#); assert!(c.p.sl1.mode == M3::Log && err(&c).contains("sl1_rule"));
    c.p.cx68.live = ps68_cx::LiveSt::No; key(&mut c, r#""sl1": "live""#); assert!(c.p.sl1.mode == M3::Log && err(&c).contains("CROWDEXIT"));
    c.p.cx68.live = ps68_cx::LiveSt::Live; key(&mut c, r#""sl1": "live""#); assert_eq!(c.p.sl1.mode, M3::Live);
    assert!(c.lines.iter().any(|l| l.contains("SELLER LIVE: 0.250 SOL") && l.contains("caps 60 fills / 0.300 SOL fees / 0.500 SOL loss")), "{:?}", c.lines.last());
    key(&mut c, r#""sl1": "log""#); assert!(!c.p.sl1.lv.on && !c.p.sl1.sh.want.load(Ordering::Relaxed) && c.p.x90.arms[SL1].mode == M3::Log);
    // the hold is the file's own "log", nothing else: not a word that is no mode, not a first refusal for another reason, not "off"
    for (tag, first, then) in [("h1", "live", "lve"), ("h2", "lve", "live"), ("h3", "off", "live"), ("h4", "live", "off")] {
        let mut c = ctx(tag);
        for m in [first, then, "live", "live"] { key(&mut c, &format!(r#""sl1": "{m}""#)); assert!(c.p.sl1.mode != M3::Live, "{first} {then} {m}"); }
        assert!(c.p.sl1.lv.held, "{first} {then}");
        key(&mut c, r#""sl1": "log""#); key(&mut c, r#""sl1": "live""#); assert_eq!(c.p.sl1.mode, M3::Live, "{first} {then}");
        // while it is live such a word changes nothing
        key(&mut c, r#""sl1": "lve""#); assert!(c.p.sl1.mode == M3::Live && c.p.sl1.lv.on);
        let _ = std::fs::remove_file(caps_file(tag));
    }
    let mut c = ctx("h5"); c.p.cx68.live = ps68_cx::LiveSt::No;
    key(&mut c, r#""sl1": "live""#); assert!(c.p.sl1.mode == M3::Log && err(&c).contains("CROWDEXIT"));
    c.p.cx68.live = ps68_cx::LiveSt::Live;
    key(&mut c, r#""sl1": "live", "sl1_k": 7"#); assert!(c.p.sl1.mode == M3::Log && err(&c).contains("HELD"), "CROWDEXIT came later: the first read's hold is still there");
    let _ = std::fs::remove_file(caps_file("h5"));
    // without the holders' real balances / the re-arm path
    for (tag, fl, w) in [("nb", vec!["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"], "tbal"), ("nr", vec!["--presend-live-tbal", "on", "--presend-live-fam-log"], "rearm")] {
        let mut c = Ctx::new(&format!("d102{tag}"), &fl); c.p.d43_start(); c.p.cx68.live = ps68_cx::LiveSt::Live;
        key(&mut c, r#""sl1": "log""#); key(&mut c, r#""sl1": "live""#);
        assert!(c.p.sl1.mode == M3::Log && err(&c).contains(w), "{}", err(&c));
    }
    // a damaged caps file: no live
    let mut c = ctx("dmg"); std::fs::write(caps_file("dmg"), "fills 3\n").unwrap();
    key(&mut c, r#""sl1": "log""#); key(&mut c, r#""sl1": "live""#);
    assert!(c.p.sl1.mode == M3::Log && err(&c).contains("caps file"), "{}", err(&c));
    let _ = std::fs::remove_file(caps_file("dmg"));
}

/// a pick becomes one window with the coin-slot's numbers; the next slot joins it; it ends behind its last slot
#[test]
fn dip102_a_pick_its_window_and_its_end() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = live("pick", "");
    let mut z = c.token(90, 1000, &[]);
    let t = coin(&mut c, 1, 1000, 5.0, &[]);
    c.clock(&mut z, 1001, 1002);
    let p = pick(&t, 1004);
    give(&mut c, &mut z, 1003, vec![p.clone()]);
    let w = *c.p.armed.get(&t.mint).unwrap_or_else(|| panic!("{} {:?}", skip(&c, &t.mint), c.lines));
    assert!(c.p.x90_arm_of(w) == Some(SL1) && c.p.rearm_w(w) && c.p.sl1.lv.n.slots == 1);
    let g = shots(&c, w);
    let s = g.shots.last().unwrap();
    assert_eq!((s.slot, s.acct, s.b, s.n, s.gap, s.sent, s.stop), (1004, HA, (pct(5.0) as f64 * 0.501) as u64, 8, 50_000_000, 0, None));
    let (min, lim, _) = pl::limit_min_out(t.v, t.t, 250_000_000, arbx::presend::fee_rate(95, 30), 0.08).unwrap();
    assert!(s.min_out.abs_diff(min) <= 2 && (s.lim / lim - 1.0).abs() < 1e-9, "{} {min}", s.min_out);
    let left = s.t0 as i64 - (arbx::fast::mono_ns() as i64 - (now_ns() - p.t_slot) as i64 + 160_000_000);
    assert!(left.abs() < 3_000_000, "160 ms behind the start of slot 1003: {left}");
    assert_eq!((g.g.mode, g.g.program, g.g.curve_deep.is_none()), (ps43_guard::Mode::Deadline, ps84_guardcfg::program(), true));
    { let l = c.p.sh.wins.lock().unwrap(); let q = l.iter().find(|q| q.id == w).unwrap(); assert_eq!((q.spend, q.en_slot, q.rearm, q.vsol), (250_000_000, 1004, true, t.v)); }
    let a = c.ev("presend_live_arm").pop().unwrap();
    assert_eq!((a["kind"].as_str(), a["en_slot"].as_u64(), a["k"].as_u64(), a["seller"]["holder"].as_str(), a["seller"]["b"].as_u64(), a["spend"].as_u64()), (Some("sl1"), Some(1004), Some(8), Some(b58(&H).as_str()), Some(s.b), Some(250_000_000)));
    let q = c.last("sl1_slot", &t.mint); assert_eq!((q["slot"].as_u64(), q["w"].as_u64(), q["tries"].as_u64()), (Some(1004), Some(w), Some(8)));
    // the next coin-slot: the same window, one slot more
    give(&mut c, &mut z, 1004, vec![pick(&t, 1005)]);
    assert_eq!((c.p.armed[&t.mint], c.p.wins[&w].en_slot, g.shots.last().unwrap().slot, c.p.sl1.lv.n.slots, c.p.x90.arms[SL1].n.live_arms), (w, 1005, 1005, 2, 1));
    // the same slot twice: nothing new
    give(&mut c, &mut z, 1004, vec![pick(&t, 1005)]); assert_eq!((skip(&c, &t.mint).as_str(), c.p.sl1.lv.n.slots), ("window_over", 2));
    c.clock(&mut z, 1005, 1005); assert!(c.p.armed.contains_key(&t.mint));
    c.clock(&mut z, 1006, 1007);
    assert!(!c.p.armed.contains_key(&t.mint) && why(&c, w) == "expired" || why(&c, w) == "lapsed", "{}", why(&c, w));
    assert!(g.shots.alive(1005) == Some("sl1_ended") && c.p.sl1.lv.win.is_none() && c.p.sl1.lv.last == Some((t.mint, 1005)) && x90::get(w).is_none());
    let fin = c.p.finish(1100, None);
    assert_eq!((fin["dip100_seller"]["live"]["slots"].as_u64(), fin["dip100_seller"]["live"]["caps"]["fills"].as_u64()), (Some(2), Some(0)), "{}", fin["dip100_seller"]["live"]);
}

/// every reason for no try
#[test]
fn dip102_no_try() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = live("skip", "");
    let mut z = c.token(90, 1000, &[]);
    let t = coin(&mut c, 1, 1000, 5.0, &[]);
    let mut q = |c: &mut Ctx, z: &mut Tk, s: u64, f: &dyn Fn(&mut Pick)| { let mut p = pick(&t, s + 1); f(&mut p); give(c, z, s, vec![p]); assert!(!c.p.armed.contains_key(&t.mint)); skip(c, &t.mint) };
    assert_eq!(q(&mut c, &mut z, 1003, &|p| p.slot = 1003), "late");
    assert_eq!(q(&mut c, &mut z, 1003, &|p| p.bal = 0), "no_balance");
    assert_eq!(q(&mut c, &mut z, 1003, &|p| p.bal = 1), "no_balance");
    assert_eq!(q(&mut c, &mut z, 1003, &|p| p.acct = G), "account_moved");
    assert_eq!(q(&mut c, &mut z, 1003, &|p| p.holder = X), "no_balance");
    assert_eq!(q(&mut c, &mut z, 1003, &|p| p.bal = pct(12.0)), "sale_seen");
    assert_eq!(q(&mut c, &mut z, 1003, &|p| p.v = f64::NAN), "untradeable");
    assert_eq!(q(&mut c, &mut z, 1003, &|p| p.v = 101e9), "untradeable");
    // a second account of his with tokens: not known
    let (mut t2, mut sig) = (coin(&mut c, 2, 1003, 5.0, &[]), [7u8; 64]); sig[17..49].copy_from_slice(&t2.mint);
    let e = t2.buy_tok(H, 1000);
    arbx::feeds::tbal_note(&sig, vec![TokBal { mint: t2.mint, owner: H, acct: HA, amount: pct(5.0) }, TokBal { mint: t2.mint, owner: H, acct: G, amount: 1000 }]);
    c.tx_sig(1003, 60, sig, H, vec![e], vec![]);
    give(&mut c, &mut z, 1004, vec![pick(&t2, 1005)]); assert_eq!(skip(&c, &t2.mint), "no_balance");
    // the stop, the caps' room, a coin whose curve was not seen while live
    c.p.sl1.lv.caps.as_mut().unwrap().realized = -400_000_000;
    assert_eq!(q(&mut c, &mut z, 1004, &|_| {}), "caps", "0.40 lost, 0.25 more could be");
    // (and the arm is back at log, held: no further buy fits, nothing is open; the test goes on with an earlier state of the caps)
    c.p.sl1_tick(); assert_eq!((c.p.sl1.mode, c.p.sl1.lv.held), (M3::Log, true));
    c.p.sl1.lv.caps.as_mut().unwrap().realized = 0;
    key(&mut c, r#""sl1": "log""#); key(&mut c, r#""sl1": "live""#); assert_eq!(c.p.sl1.mode, M3::Live);
    c.p.sl1.lv.cur.remove(&t.mint); assert_eq!(q(&mut c, &mut z, 1004, &|_| {}), "no_curve");
    let mut t = t; let e = t.buy([0x2F; 32], 1_000_000); c.tx(1004, 901, vec![e], vec![]);
    // a position of any arm / its pause; another coin's window; its tries that can still land
    c.p.sh.pause_pos.store(true, Ordering::Relaxed); give(&mut c, &mut z, 1004, vec![pick(&t, 1005)]); assert_eq!(skip(&c, &t.mint), "position_open"); c.p.sh.pause_pos.store(false, Ordering::Relaxed);
    let t3 = coin(&mut c, 3, 1004, 5.0, &[]);
    give(&mut c, &mut z, 1004, vec![pick(&t, 1005), { let mut p = pick(&t3, 1005); p.ev.0 = 9e-4; p }]);
    assert!(c.p.armed.contains_key(&t3.mint) && !c.p.armed.contains_key(&t.mint) && skip(&c, &t.mint) == "other_coin", "the better one of two coins in a slot");
    c.clock(&mut z, 1005, 1007);
    assert!(!c.p.armed.contains_key(&t3.mint));
    c.p.sl1.lv.last = Some((t3.mint, 1007)); give(&mut c, &mut z, 1007, vec![pick(&t, 1008)]); assert_eq!(skip(&c, &t.mint), "other_coin_in_flight");
    give(&mut c, &mut z, 1008, vec![pick(&t, 1009)]); assert!(c.p.armed.contains_key(&t.mint));
    c.p.stop("test_stop"); c.drain();
    let t4 = coin(&mut c, 4, 1012, 5.0, &[]); c.clock(&mut z, 1012, 1014);
    give(&mut c, &mut z, 1014, vec![pick(&t4, 1015)]); assert_eq!(skip(&c, &t4.mint), "stopped");
}

/// T2 / RA / BOTH FIRST
#[test]
fn dip102_the_others_first() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = live("prio", "");
    let mut z = c.token(90, 1000, &[]);
    // T2 arms on the coin: SELLER's window ends there and its tries with it; it never takes a T2 window's coin
    let mut t1 = coin(&mut c, 1, 1000, 5.0, &[(G, 3.0)]);
    give(&mut c, &mut z, 1003, vec![pick(&t1, 1004)]);
    let w1 = c.p.armed[&t1.mint]; let g1 = shots(&c, w1);
    let e = t1.buy_tok(X, pct(6.0)); c.tx(1003, 905, vec![e], vec![]);
    let wt = c.p.armed[&t1.mint];
    assert!(wt != w1 && c.p.x90_arm_of(wt).is_none() && why(&c, w1) == "superseded" && g1.shots.alive(1004) == Some("sl1_ended") && c.p.sh.f47.both.has_ended(w1));
    give(&mut c, &mut z, 1005, vec![pick(&t1, 1006)]); assert_eq!((skip(&c, &t1.mint).as_str(), c.p.armed[&t1.mint]), ("overlap_armed:t2", wt));
    // RA: a dump of slot 1012 is looked at in 1015: no try for 1015; its window comes and the coin is RA's
    let mut t2 = coin(&mut c, 2, 1010, 5.0, &[(G, 8.0), (BAD, 7.0)]);
    let d = t2.sell_tok(BAD, pct(7.0)); c.tx(1012, 5, vec![d], vec![]);
    assert!(!c.p.sl1_lv_ra(&t2.mint, 1014) && c.p.sl1_lv_ra(&t2.mint, 1015));
    c.clock(&mut z, 1013, 1013);
    give(&mut c, &mut z, 1013, vec![pick(&t2, 1014)]);
    let w2 = c.p.armed[&t2.mint]; assert_eq!(c.p.x90_arm_of(w2), Some(SL1), "{}", skip(&c, &t2.mint));
    give(&mut c, &mut z, 1014, vec![pick(&t2, 1015)]); assert_eq!((skip(&c, &t2.mint).as_str(), c.p.wins[&w2].en_slot), ("ra_looks", 1014));
    c.clock(&mut z, 1015, 1015);
    let wr = c.p.armed[&t2.mint];
    assert!(wr != w2 && c.p.rearm_w(wr) && c.p.x90_arm_of(wr).is_none() && ["superseded", "lapsed"].contains(&why(&c, w2).as_str()), "{}", why(&c, w2));
    give(&mut c, &mut z, 1015, vec![pick(&t2, 1016)]); assert_eq!(skip(&c, &t2.mint), "overlap_armed:rearm");
    // ... with the key "try" SELLER's window is there when RA arms: it ends at that moment
    key(&mut c, r#""sl1": "live", "sl1_ra_look": "try""#);
    let mut t3 = coin(&mut c, 3, 1020, 5.0, &[(G, 8.0), (BAD, 7.0)]);
    let d = t3.sell_tok(BAD, pct(7.0)); c.tx(1022, 5, vec![d], vec![]);
    c.clock(&mut z, 1023, 1024);
    give(&mut c, &mut z, 1024, vec![pick(&t3, 1025)]);
    let w3 = c.p.armed[&t3.mint]; let g3 = shots(&c, w3); assert_eq!(c.p.x90_arm_of(w3), Some(SL1));
    c.clock(&mut z, 1025, 1025);
    assert!(why(&c, w3) == "superseded" && g3.shots.alive(1025) == Some("sl1_ended") && c.p.x90_arm_of(c.p.armed[&t3.mint]).is_none(), "{}", why(&c, w3));
    // BOTH (a state arm that goes live): its gate ends SELLER's window; a gate that only logs passes over it and leaves it. NO TRY WENT OUT: BOTH has the
    // coin at once. One is out for slot 1044: BOTH waits for the end of that slot, not longer; "sl1_inflight": "free": not at all
    let ls = |c: &Ctx| { let l = c.launches.clone(); move |m: &Pk| l.get(m).cloned() };
    let t4 = coin(&mut c, 4, 1030, 5.0, &[]);
    give(&mut c, &mut z, 1033, vec![pick(&t4, 1034)]);
    let w4 = c.p.armed[&t4.mint]; let lo = ls(&c);
    assert!(c.p.x90_gate(SR1, &t4.mint, 1033, t4.v, false, &lo, &|_| false).is_ok() && c.p.armed.get(&t4.mint) == Some(&w4));
    let g = c.p.x90_gate(SR1, &t4.mint, 1033, t4.v, true, &lo, &|_| false); assert!(g.is_ok(), "{:?}", g.err()); c.drain();
    assert!(!c.p.armed.contains_key(&t4.mint) && why(&c, w4) == "superseded" && c.p.sl1.lv.win.is_none());
    for (k, free, s0) in [(5u8, false, 1040u64), (6, true, 1050)] {
        key(&mut c, &format!(r#""sl1": "live", "sl1_inflight": "{}""#, if free { "free" } else { "wait" }));
        let t = coin(&mut c, k, s0, 5.0, &[]);
        give(&mut c, &mut z, s0 + 3, vec![pick(&t, s0 + 4)]);
        shots(&c, c.p.armed[&t.mint]).out.store(s0 + 4, Ordering::SeqCst);
        let lo = ls(&c);
        let mut gate = |c: &mut Ctx| c.p.x90_gate(SR1, &t.mint, s0 + 3, t.v, true, &lo, &|_| false).err().map(|e| (e.0, e.1));
        let wait = (!free).then_some(("blocked_inflight", true));
        assert_eq!(gate(&mut c), wait);
        c.clock(&mut z, s0 + 4, s0 + 4); assert_eq!(gate(&mut c), wait);
        c.clock(&mut z, s0 + 5, s0 + 5); assert_eq!(gate(&mut c), None);
    }
    // a window that lapses keeps nobody waiting: its last try was good for a slot that is over (an ordinary window: one slot more)
    let t7 = coin(&mut c, 7, 1060, 5.0, &[]);
    key(&mut c, r#""sl1": "live""#);
    give(&mut c, &mut z, 1063, vec![pick(&t7, 1064)]);
    shots(&c, c.p.armed[&t7.mint]).out.store(1064, Ordering::SeqCst);
    c.clock(&mut z, 1064, 1065);
    assert!(!c.p.armed.contains_key(&t7.mint) && c.p.quiet[&t7.mint] == 1064 && c.p.rearm_block(&t7.mint).is_none());
}

/// his sale: nothing more for that slot and the next one; somebody else's sale and a sale that leaves him over B change nothing
#[test]
fn dip102_his_sale_stops_the_tries() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = live("sale", "");
    let mut z = c.token(90, 1000, &[]);
    let mut t = coin(&mut c, 1, 1000, 5.0, &[(X, 3.0)]);
    give(&mut c, &mut z, 1003, vec![pick(&t, 1004)]);
    let g = shots(&c, c.p.armed[&t.mint]);
    let e = t.sell_tok(X, pct(3.0)); c.tx(1003, 905, vec![e], vec![]);
    let e = t.sell_tok(H, pct(2.0)); tb(&mut c, 1003, 906, e, HA, pct(3.0));
    assert_eq!((g.shots.alive(1004), c.p.sl1.lv.n.sales), (None, 0));
    let e = t.sell_tok(H, pct(1.0)); tb(&mut c, 1003, 907, e, HA, pct(2.0));
    assert_eq!((g.shots.alive(1004), c.p.sl1.lv.n.sales), (Some("sl1_sale_seen"), 1));
    // the next pick of the coin: his balance now is at or under its B already
    give(&mut c, &mut z, 1004, vec![pick(&t, 1005)]); assert_eq!(skip(&c, &t.mint), "sale_seen");
}

/// a window of SELLER's for slot 1004, live, his sale in it seen (for other files' tests)
pub fn seller_window(tag: &str) -> (Ctx, u64, Tk) {
    let mut c = live(tag, ""); let mut z = c.token(90, 1000, &[]); let mut t = coin(&mut c, 1, 1000, 5.0, &[]);
    give(&mut c, &mut z, 1003, vec![pick(&t, 1004)]);
    let w = *c.p.armed.get(&t.mint).unwrap_or_else(|| panic!("{}", skip(&c, &t.mint)));
    let e = t.sell_tok(H, pct(5.0)); tb(&mut c, 1004, 5, e, HA, 0);
    (c, w, t)
}
fn fill(c: &mut Ctx, z: &mut Tk, t: &mut Tk, s: u64) -> (u64, u64) {
    give(c, z, s - 1, vec![pick(t, s)]);
    let w = *c.p.armed.get(&t.mint).unwrap_or_else(|| panic!("{}", skip(c, &t.mint)));
    let sig = c.attempt(w, t.mint, s - 1);
    let e = t.sell_tok(H, pct(5.0)); tb(c, s, 5, e, HA, 0);
    c.fill(t, sig, s, 9, 240_000_000);
    (w, c.p.pos[&t.mint].pid)
}
/// a fill: the records' kind, the caps, no price exit; sold behind two whole slots without a buy
#[test]
fn dip102_fill_quiet_exit_and_caps_over_a_restart() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let f = caps_file("fill");
    let mut c = live("fill", "");
    let mut z = c.token(90, 1000, &[]);
    let mut t = coin(&mut c, 1, 1000, 5.0, &[]);
    let (w, pid) = fill(&mut c, &mut z, &mut t, 1004);
    let r = c.ev("presend_live_fill").pop().unwrap();
    assert_eq!((r["kind"].as_str(), r["sl1"]["slot"].as_u64().or(r["sl1"]["name"].as_str().map(|_| 1004)), c.p.pos[&t.mint].spend), (Some("sl1"), Some(1004), 250_000_000), "{r}");
    assert_eq!((c.p.rx62_exit(pid), c.p.rx62_wall(pid)), (Some((26, 60_000)), Some(13_400)), "no ms timer; the wall clock behind a feed that stands still");
    let k = Caps::parse(&std::fs::read_to_string(&f).unwrap()).unwrap();
    assert_eq!((k.fills, k.open.len(), k.open[0].1), (1, 1, 250_000_000), "in the file at once");
    // the price triples, then falls by half: held (no take profit, no stop loss, not the exit on a dump either)
    c.p.cfg.dump_exit = Some((1, 1, 0.0)); c.p.d43.dx_live = true;
    let e = t.buy(X, 20 * S); c.tx(1005, 3, vec![e], vec![]); for i in 0..4 { let q = t.sell_tok(X, pct(5.0)); c.tx(1005, 4 + i, vec![q], vec![]); }
    c.clock(&mut z, 1006, 1007); assert!(c.p.pos[&t.mint].exit.is_none(), "the buy of 1005 keeps it: 1006 is the first quiet slot, 1007 the second");
    c.clock(&mut z, 1008, 1008);
    let x = c.ev("presend_live_exit").pop().expect("two whole slots without a buy");
    assert_eq!((x["why"].as_str(), x["kind"].as_str(), x["w"].as_u64()), (Some("sl1-quiet"), Some("sl1"), Some(w)), "{x}");
    assert!(c.cmds.iter().any(|x| matches!(x, Cmd::Sell { .. })), "the engine's own sell");
    c.p.on_msg(PsMsg::Sold(t.mint, pid, 1, super::super::ps93_both::dip93_both_tests::sold(Some(1008), &["S1"], c.p.pos[&t.mint].tokens)), &|_| false); c.drain();
    let Some(Cmd::Realized { wd: Some((kind, _, tag)), .. }) = c.cmds.iter().find(|x| matches!(x, Cmd::Realized { .. })).cloned() else { panic!("{:?}", c.cmds) };
    assert_eq!((kind, tag["name"].as_str()), ("sl1", Some("SELLER")));
    c.p.x90_rz(w).unwrap().send((w, -30_000_000)).unwrap();
    assert!(c.p.x90_failed(w, 10_500));
    c.p.sl1_tick(); c.drain();
    let k = Caps::parse(&std::fs::read_to_string(&f).unwrap()).unwrap();
    assert_eq!((k.fills, k.fees, k.realized, k.open.len(), c.p.x90.arms[SL1].n.realized), (1, 10_500, -30_000_000, 0, -30_000_000));
    // THE ENGINE STARTS AGAIN in the same run: it goes on with them; a cap already reached = no live
    let mut c = ctx("fill2"); c.p.sl1.lv.caps_path = Some(f.clone());
    key(&mut c, r#""sl1": "log""#); key(&mut c, r#""sl1": "live""#);
    let k = c.p.sl1.lv.caps.clone().unwrap(); assert_eq!((k.starts, k.fills, k.fees, k.realized), (2, 1, 10_500, -30_000_000));
    assert_eq!(c.ev("sl1_caps").len(), 1);
    // a key that sets a cap under what is spent already: refused, and held
    key(&mut c, r#""sl1": "live", "sl1_max_fills": 1"#);
    assert_eq!((c.p.sl1.mode, c.p.sl1.lv.held, c.p.sl1.sh.want.load(Ordering::Relaxed)), (M3::Log, true, false));
    assert!(c.lines.iter().any(|l| l.contains("a cap of the run is reached")));
    key(&mut c, r#""sl1": "live""#); assert_eq!(c.p.sl1.mode, M3::Log, "held until the file says log once");
    key(&mut c, r#""sl1": "log""#); key(&mut c, r#""sl1": "live", "sl1_max_fills": 2"#); assert_eq!(c.p.sl1.mode, M3::Live);
    // the cap is reached while it is live (here: the fees of failed tries): back to log by itself, the same hold
    let t9 = coin(&mut c, 9, 1100, 5.0, &[]); let mut z = c.token(91, 1100, &[]);
    give(&mut c, &mut z, 1103, vec![pick(&t9, 1104)]); let w9 = c.p.armed[&t9.mint];
    assert!(c.p.x90_failed(w9, 299_989_499)); c.p.sl1_tick(); assert_eq!((c.p.sl1.mode, c.p.sl1.lv.caps.as_ref().unwrap().fees), (M3::Live, 299_999_999), "one lamport under it");
    assert!(c.p.x90_failed(w9, 1)); c.p.sl1_tick(); c.drain();
    assert_eq!((c.p.sl1.mode, c.p.sl1.lv.held, c.p.x90.arms[SL1].budget, c.p.sl1.sh.want.load(Ordering::Relaxed)), (M3::Log, true, Some("sl1_fee_cap"), false));
    assert!(!c.p.armed.contains_key(&t9.mint), "its window ends with it");
    let b = c.ev("sl1_budget").pop().unwrap(); assert_eq!((b["why"].as_str(), b["fills"].as_u64()), (Some("sl1_fee_cap"), Some(1)));
    key(&mut c, r#""sl1": "live""#); assert_eq!(c.p.sl1.mode, M3::Log, "held until the file says log once");
    key(&mut c, r#""sl1": "log""#); key(&mut c, r#""sl1": "live""#); assert!(c.p.sl1.mode == M3::Log, "the cap itself stays reached");
    // (a run's caps never go up again: the rest of this test goes on with an earlier state of them)
    c.p.sl1.lv.caps.as_mut().unwrap().fees = 0;
    key(&mut c, r#""sl1": "log""#); key(&mut c, r#""sl1": "live""#); assert_eq!(c.p.sl1.mode, M3::Live);
    // a caps file that cannot be written any more: back to log
    c.p.sl1.lv.caps_path = Some("/nonexistent/x.sl1caps".into()); c.p.sl1_lv_failed(5); c.p.sl1_tick(); c.drain();
    assert_eq!((c.p.sl1.mode, c.p.x90.arms[SL1].budget), (M3::Log, Some("sl1_caps_file")));
    let _ = std::fs::remove_file(f);
}
/// THE ENGINE DIES WITH A SELLER POSITION OPEN and starts again in the same run: the control file still says "live": held at log. After log -> live the lost
/// position counts as fully lost: a buy that still fits may go, one that does not is refused, and the counts go on
#[test]
fn dip103_a_restart_with_a_position_open() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let f = caps_file("rs1");
    let mut c = live("rs1", r#""sl1_size": 0.15, "sl1_loss_cap": 0.35, "sl1_fee_cap": 0.1"#);
    let mut z = c.token(90, 1000, &[]);
    let mut t = coin(&mut c, 1, 1000, 5.0, &[]);
    let (w, _) = fill(&mut c, &mut z, &mut t, 1004);
    assert!(c.p.x90_failed(w, 10_500) && c.p.pos.len() == 1);
    // ---- dead here, the position open: what the file on disk says is all the next engine has
    let k = Caps::parse(&std::fs::read_to_string(&f).unwrap()).unwrap();
    assert_eq!((k.starts, k.fills, k.fees, k.realized, k.open.len(), k.open[0].1), (1, 1, 10_500, 0, 1, 150_000_000));
    drop(c);
    let on = r#""sl1": "live", "sl1_size": 0.15, "sl1_loss_cap": 0.35, "sl1_fee_cap": 0.1"#;
    let again = |tag: &str| { let mut c = ctx(tag); c.p.sl1.lv.caps_path = Some(f.clone()); c };
    let mut c = again("rs2");
    raw(&mut c, on);
    assert!(c.p.sl1.mode == M3::Log && c.p.sl1.lv.held && !c.p.sl1.lv.on, "the file still says live: held");
    raw(&mut c, on); assert_eq!(c.p.sl1.mode, M3::Log);
    raw(&mut c, r#""sl1": "log""#); raw(&mut c, on);
    let k = c.p.sl1.lv.caps.clone().unwrap();
    assert_eq!((c.p.sl1.mode, k.starts, k.fills, k.fees, k.orphan, k.open.len(), k.lost()), (M3::Live, 2, 1, 10_500, 150_000_000, 0, 150_000_000), "it counts as lost, one more buy fits");
    assert!(c.lines.iter().any(|l| l.contains("0.150 SOL in positions an earlier engine left open (count as lost)")), "{:?}", c.lines);
    // ---- the same again with the second buy open: 0.30 lost of 0.35, no buy fits: refused aloud, held, and every further start too
    let mut z = c.token(90, 1000, &[]);
    let mut t = coin(&mut c, 2, 1000, 5.0, &[]);
    fill(&mut c, &mut z, &mut t, 1004);
    drop(c);
    for (i, tag) in ["rs3", "rs4"].into_iter().enumerate() {
        let mut c = again(tag);
        raw(&mut c, r#""sl1": "log""#); raw(&mut c, on);
        let k = c.p.sl1.lv.caps.clone().unwrap();
        assert_eq!((c.p.sl1.mode, c.p.sl1.lv.held, k.starts, k.fills, k.lost()), (M3::Log, true, 3 + i as u64, 2, 300_000_000));
        assert!(c.lines.iter().any(|l| l.contains("a cap of the run is reached")), "{:?}", c.lines);
    }
    let _ = std::fs::remove_file(f);
}
/// NO SILENT LIVE THAT NEVER BUYS: no further buy fits under the loss cap = back to log, held, as at a reached cap; an open position is waited for (its
/// result can make room again)
#[test]
fn dip102_no_room_for_a_further_buy() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = live("room", "");
    let mut z = c.token(90, 1000, &[]);
    c.p.sl1.lv.caps.as_mut().unwrap().realized = -200_000_000;
    // buys `t` in slot s, sells it (two quiet slots); its result has not come yet
    let hold = |c: &mut Ctx, z: &mut Tk, k: u8, s: u64| -> u64 {
        let mut t = coin(c, k, s - 4, 5.0, &[]);
        let (w, pid) = fill(c, z, &mut t, s);
        c.p.sl1_tick(); c.drain(); assert_eq!(c.p.sl1.mode, M3::Live, "a position is open: no decision yet");
        c.clock(z, s + 1, s + 3); assert!(c.p.pos[&t.mint].exit.is_some());
        let n = c.p.pos[&t.mint].tokens; c.p.on_msg(PsMsg::Sold(t.mint, pid, 1, super::super::ps93_both::dip93_both_tests::sold(Some(s + 3), &["S1"], n)), &|_| false); c.drain();
        assert!(c.p.pos.is_empty()); let q = c.p.sl1.lv.caps.as_ref().unwrap(); assert!(!q.room(&c.p.sl1.k.l.caps(), 250_000_000) && q.open.len() == 1);
        c.p.sl1_tick(); c.drain(); assert_eq!(c.p.sl1.mode, M3::Live, "sold, the result is not known: still waited for");
        w
    };
    // 0.20 lost, 0.25 open: nothing more fits now; it comes back 0.03 up: a further buy fits
    let w = hold(&mut c, &mut z, 1, 1004);
    c.p.x90_rz(w).unwrap().send((w, 30_000_000)).unwrap(); c.p.sl1_tick(); c.drain();
    assert_eq!((c.p.sl1.mode, c.p.sl1.lv.held, c.ev("sl1_budget").len()), (M3::Live, false, 0));
    // exactly the cap still fits: 0.17 + 0.08 lost
    let w = hold(&mut c, &mut z, 2, 1104);
    c.p.x90_rz(w).unwrap().send((w, -80_000_000)).unwrap(); c.p.sl1_tick(); c.drain();
    assert_eq!((c.p.sl1.mode, c.ev("sl1_budget").len()), (M3::Live, 0));
    // one lamport more: over
    let w = hold(&mut c, &mut z, 3, 1204);
    c.p.x90_rz(w).unwrap().send((w, -1)).unwrap(); c.p.sl1_tick(); c.drain();
    assert_eq!((c.p.sl1.mode, c.p.sl1.lv.held, c.p.sl1.lv.on, c.p.x90.arms[SL1].mode, c.p.x90.arms[SL1].budget, c.p.sl1.sh.want.load(Ordering::Relaxed)), (M3::Log, true, false, M3::Log, Some("sl1_loss_cap"), false));
    let b = c.ev("sl1_budget"); assert!(b.len() == 1 && b[0]["why"] == "sl1_loss_cap" && b[0]["what"].as_str().unwrap().contains("does not fit"), "{b:?}");
    let m = c.ev("presend_live_ledger_mode").pop().unwrap(); assert_eq!((m["dip100"]["sl1"].as_str(), m["budget"].as_str()), (Some("log"), Some("sl1_loss_cap")));
    assert!(c.lines.iter().any(|l| l.contains("SELLER CAP REACHED (sl1_loss_cap")));
    // (dip103: what the minute status and the monitor read)
    let said = |c: &Ctx| { let z = c.p.sl1.sh.state.lock().unwrap().clone(); let j = c.p.sl1_lv_json(); assert_eq!((j["on"].as_bool(), j["held"].as_bool()), (Some(z.live), Some(z.held))); (z.live, z.held, z.why.unwrap_or_default()) };
    assert_eq!(said(&c), (false, true, "sl1_loss_cap".into()));
    assert_eq!(c.p.sl1_lv_json()["limits"], serde_json::json!({"size": 250_000_000, "fills": 60, "fees": 300_000_000, "loss": 500_000_000}));
    // held: live is refused, and after "log" as well: the cap itself stays; a smaller buy that fits may
    key(&mut c, r#""sl1": "live""#); assert_eq!(c.p.sl1.mode, M3::Log); assert!(said(&c).2.contains("a cap of the run is reached"));
    key(&mut c, r#""sl1": "log""#); assert_eq!(said(&c), (false, false, String::new()));
    key(&mut c, r#""sl1": "log""#); key(&mut c, r#""sl1": "live""#); assert_eq!(c.p.sl1.mode, M3::Log); assert!(c.lines.iter().any(|l| l.contains("a cap of the run is reached: lost 0.2500 of 0.5000 SOL")), "{:?}", c.lines.last());
    key(&mut c, r#""sl1": "log", "sl1_size": 0.2"#); key(&mut c, r#""sl1": "live", "sl1_size": 0.2"#); assert_eq!(c.p.sl1.mode, M3::Live);
    assert_eq!(said(&c), (true, false, String::new()));
    // a larger buy set while it is live: the same end, no live that skips every pick
    key(&mut c, r#""sl1": "live", "sl1_size": 0.25"#); c.p.sl1_tick(); c.drain();
    assert_eq!((c.p.sl1.mode, c.p.sl1.lv.held), (M3::Log, true));
    let _ = std::fs::remove_file(caps_file("room"));
}
/// the cap of 25 slots; "sl1_yield": RA waits for the coin / BOTH asks for it = sold at once ("own": its own exit)
#[test]
fn dip102_cap_and_yield() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = live("cap", "");
    let mut z = c.token(90, 1000, &[]);
    let mut t = coin(&mut c, 1, 1000, 5.0, &[]);
    fill(&mut c, &mut z, &mut t, 1004);
    for s in 1005..=1028 { let e = t.buy([0x2E; 32], 1_000_000); c.tx(s, 5, vec![e], vec![]); assert!(c.p.pos[&t.mint].exit.is_none(), "a buy in every slot: {s}"); }
    let e = t.buy([0x2E; 32], 1_000_000); c.tx(1029, 5, vec![e], vec![]);
    assert_eq!(c.ev("presend_live_exit").pop().unwrap()["why"], "sl1-cap");
    for (tag, y) in [("ya", true), ("yo", false)] {
        let mut c = live(tag, if y { "" } else { r#""sl1_yield": "own""# });
        let mut z = c.token(90, 1000, &[]);
        // his own sale (7 %) is a dump RA looks at 3 slots later, a holder of 8 % is left
        let mut t = c.token(1, 1000, &[(G, 8.0)]);
        let e = t.buy_tok(H, pct(7.0)); tb(&mut c, 1000, 50, e, HA, pct(7.0));
        let mut p = pick(&t, 1004); p.bal = pct(7.0); give(&mut c, &mut z, 1003, vec![p]);
        let w = c.p.armed[&t.mint];
        let sig = c.attempt(w, t.mint, 1003);
        let e = t.sell_tok(H, pct(7.0)); tb(&mut c, 1004, 5, e, HA, 0);
        c.fill(&mut t, sig, 1004, 9, 240_000_000);
        for s in 1005..=1006 { let e = t.buy([0x2E; 32], 1_000_000); c.tx(s, 5, vec![e], vec![]); }
        assert!(c.p.pos[&t.mint].exit.is_none());
        let e = t.buy([0x2E; 32], 1_000_000); c.tx(1007, 5, vec![e], vec![]);
        assert_eq!(c.p.rm.as_ref().unwrap().defer.iter().filter(|d| d.mint == t.mint).count(), 1, "RA waits for the coin");
        assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), y.then_some("sl1-yield"));
        assert_eq!(c.p.sl1.lv.n.yields, y as u64);
    }
    // BOTH's gate meets SELLER's position
    let mut c = live("yb", "");
    let mut z = c.token(90, 1000, &[]);
    let mut t = coin(&mut c, 1, 1000, 5.0, &[]);
    fill(&mut c, &mut z, &mut t, 1004);
    let ls = c.launches.clone(); let lo = move |m: &Pk| ls.get(m).cloned();
    assert_eq!(c.p.x90_gate(SR1, &t.mint, 1004, t.v, false, &lo, &|_| false).unwrap_err().0, "blocked_position"); c.clock(&mut z, 1004, 1004);
    assert!(c.p.pos[&t.mint].exit.is_none(), "a gate that only logs asks for nothing");
    assert_eq!(c.p.x90_gate(SR1, &t.mint, 1004, t.v, true, &lo, &|_| false).unwrap_err().0, "blocked_position"); c.clock(&mut z, 1004, 1004);
    assert_eq!(c.p.pos[&t.mint].exit.map(|x| x.0), Some("sl1-yield"));
}

// ================================================================================================ dip103: what the independent review of 25 Dec found
/// 1. AN OPEN WINDOW SIGNS WITH THE SIZE OF ITS OPENING. A change of size, limit, tries, CU price or a cap ends it, the next pick opens one with the new
/// values; and what is worked out for an open window (the limit in tokens, the room under the loss cap) takes that window's own spend
#[test]
fn dip103_a_changed_size_never_moves_the_limit() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = live("chg", "");
    let mut z = c.token(90, 1000, &[]);
    let t = coin(&mut c, 1, 1000, 5.0, &[]);
    let (mut s, on) = (1003u64, r#""sl1": "live""#);
    for (j, spend) in [(r#", "sl1_size": 0.1"#, 100_000_000u64), (r#", "sl1_limit": 0.1"#, 250_000_000), (r#", "sl1_cu_price": 60000"#, 250_000_000), (r#", "sl1_max_fills": 10"#, 250_000_000), (r#", "sl1_fee_cap": 0.1"#, 250_000_000),
        (r#", "sl1_loss_cap": 0.4"#, 250_000_000), (r#", "sl1_k": 7"#, 250_000_000)] {
        key(&mut c, on);
        give(&mut c, &mut z, s, vec![pick(&t, s + 1)]);
        let w = *c.p.armed.get(&t.mint).unwrap_or_else(|| panic!("{j} {}", skip(&c, &t.mint))); let g = shots(&c, w);
        key(&mut c, on); assert_eq!(c.p.armed.get(&t.mint), Some(&w), "the same keys again change nothing");
        key(&mut c, &format!("{on}{j}"));
        assert!(!c.p.armed.contains_key(&t.mint) && why(&c, w) == "keys" && g.shots.alive(s + 1) == Some("sl1_ended") && c.p.sl1.mode == M3::Live, "{j}: {}", why(&c, w));
        // the next pick of the coin: another window, its size and its limit fit each other
        give(&mut c, &mut z, s + 1, vec![pick(&t, s + 2)]);
        let w2 = c.p.armed[&t.mint]; assert!(w2 != w);
        let sent = c.p.sh.wins.lock().unwrap().iter().find(|q| q.id == w2).unwrap().spend;
        let (min, ..) = pl::limit_min_out(t.v, t.t, spend, arbx::presend::fee_rate(95, 30), if j.contains("limit") { 0.1 } else { 0.08 }).unwrap();
        assert!(sent == spend && shots(&c, w2).shots.last().unwrap().min_out.abs_diff(min) <= 2, "{j}");
        c.clock(&mut z, s + 2, s + 4); assert!(!c.p.armed.contains_key(&t.mint)); s += 5;
    }
    // the second half alone: were the window still open beside another size, the coin-slot's limit and the room would go by what its tries spend
    key(&mut c, on);
    give(&mut c, &mut z, s, vec![pick(&t, s + 1)]);
    let w = c.p.armed[&t.mint]; let min = shots(&c, w).shots.last().unwrap().min_out;
    c.p.x90.arms[SL1].k.size = 100_000_000;
    give(&mut c, &mut z, s + 1, vec![pick(&t, s + 2)]);
    let q = shots(&c, w).shots.last().unwrap();
    assert!(c.p.armed[&t.mint] == w && q.slot == s + 2 && q.min_out.abs_diff(min) <= 2, "0.25 is what it signs: {} {min}", q.min_out);
    assert_eq!(c.last("sl1_slot", &t.mint)["size"].as_f64(), Some(0.25));
    c.p.sl1.lv.caps.as_mut().unwrap().realized = -300_000_000; // 0.10 more would fit under 0.50, 0.25 does not
    give(&mut c, &mut z, s + 2, vec![pick(&t, s + 3)]); assert_eq!(skip(&c, &t.mint), "caps");
    let _ = std::fs::remove_file(caps_file("chg"));
}
/// 2. THE CURVE'S END: this engine cannot sell a coin whose curve is full. No try from 80 SOL on; a coin we hold is sold in the moment its curve stands at 100 SOL
#[test]
fn dip103_the_curves_end() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    assert!(SELL_AT == psrearm::RE_UNTRADE && START_MAX < SELL_AT as f64);
    let mut c = live("end", r#""sl1_yield": "own""#);
    let mut z = c.token(90, 1000, &[]);
    let t = coin(&mut c, 1, 1000, 5.0, &[]);
    for (v, w) in [(80e9, "near_end"), (99e9, "near_end"), (100e9, "untradeable")] { let mut p = pick(&t, 1004); p.v = v; give(&mut c, &mut z, 1003, vec![p]); assert_eq!((skip(&c, &t.mint).as_str(), c.p.armed.is_empty()), (w, true)); }
    let mut p = pick(&t, 1004); p.v = 80e9 - 1.0; give(&mut c, &mut z, 1003, vec![p]); assert!(c.p.armed.contains_key(&t.mint));
    let mut c = live("end2", r#""sl1_yield": "own""#);
    let mut z = c.token(90, 1000, &[]);
    let mut t = coin(&mut c, 1, 1000, 5.0, &[]);
    fill(&mut c, &mut z, &mut t, 1004);
    let e = t.buy(X, 99 * S + S / 2 - t.v); c.tx(1005, 3, vec![e], vec![]);
    c.clock(&mut z, 1005, 1006); assert!(c.p.pos[&t.mint].exit.is_none(), "99.5 SOL: held");
    // the same slot goes on: at once, not at the next slot
    let e = t.buy(X, S / 2); c.tx(1006, 950, vec![e], vec![]);
    let x = c.ev("presend_live_exit"); assert!(x.len() == 1 && x[0]["why"] == "sl1-curve-end" && c.cmds.iter().any(|x| matches!(x, Cmd::Sell { .. })), "{x:?}");
    for f in ["end", "end2"] { let _ = std::fs::remove_file(caps_file(f)); }
}
/// 3. A FILL THE FEED DID NOT SHOW: a read of our token account (of the window; before the account's close, no window named) or a status read finds it. The
/// caps have it at once, its result counts, and the feed's late copy is not a second fill
#[test]
fn dip103_a_fill_only_a_read_found() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    const M: &str = r#""sl1_size": 0.25, "sl1_loss_cap": 0.35, "sl1_fee_cap": 0.1"#;
    for how in ["window", "close", "status"] { for late in [false, true] {
        let tag = format!("rd{how}{late}"); let mut c = live(&tag, M);
        let mut z = c.token(90, 1000, &[]);
        let mut t = coin(&mut c, 1, 1000, 5.0, &[]);
        give(&mut c, &mut z, 1003, vec![pick(&t, 1004)]);
        let w = c.p.armed[&t.mint];
        let sig = c.attempt(w, t.mint, 1003);
        let caps = |c: &Ctx| { let k = c.p.sl1.lv.caps.as_ref().unwrap(); (k.fills, k.realized, k.open.iter().map(|x| x.1).collect::<Vec<_>>()) };
        c.clock(&mut z, 1004, 1007); assert_eq!(caps(&c), (0, 0, vec![]), "the feed shows no fill");
        let tok = pct(0.8);
        match how {
            "window" => c.p.on_msg(PsMsg::Read(t.mint, Why::Window(w), 1005, 1, crate::Tok::Amount(tok, 1007)), &|_| false),
            "close" => { c.p.atas.insert(t.mint, Ata { st: AtaSt::Busy, not_before: None, min_slot: 1005, reads: 1, closes: 0 }); c.p.on_msg(PsMsg::Read(t.mint, Why::Close, 1005, 1, crate::Tok::Amount(tok, 1007)), &|_| false) }
            _ => c.p.on_status43(ps43::StatusRes { req: ps43::StatusReq { sig, w, mint: t.mint, first_ns: arbx::fast::mono_ns(), min_out: tok }, st: Some((1004, true)), tokens: Some(tok), ms: 1.0 }),
        }
        c.drain();
        assert_eq!((c.p.pos.get(&t.mint).map(|p| p.w), caps(&c)), (Some(w), (1, 0, vec![250_000_000])), "{how}: the caps have it at once");
        assert_eq!(Caps::parse(&std::fs::read_to_string(caps_file(&tag)).unwrap()).unwrap().fills, 1, "in the file");
        if late { let e = t.buy(USER, 240_000_000); c.tx_sig(1004, 9, sig, USER, vec![e], vec![]); c.drain(); assert_eq!(caps(&c), (1, 0, vec![250_000_000]), "{how}: the feed's copy is the same fill"); }
        c.p.x90_rz(w).unwrap().send((w, -240_000_000)).unwrap(); c.p.sl1_tick(); c.drain();
        assert_eq!(caps(&c), (1, -240_000_000, vec![]), "{how} {late}");
        assert_eq!((c.p.sl1.mode, c.p.sl1.lv.held, c.p.x90.arms[SL1].budget), (M3::Log, true, Some("sl1_loss_cap")), "0.24 lost of 0.35: no further 0.25 fits");
        let _ = std::fs::remove_file(caps_file(&tag));
    } }
    // the feed's copy comes after the result: still the same fill
    let mut c = live("rdl", ""); let mut z = c.token(90, 1000, &[]); let mut t = coin(&mut c, 1, 1000, 5.0, &[]);
    give(&mut c, &mut z, 1003, vec![pick(&t, 1004)]); let w = c.p.armed[&t.mint]; let sig = c.attempt(w, t.mint, 1003); c.clock(&mut z, 1004, 1007);
    c.p.on_msg(PsMsg::Read(t.mint, Why::Window(w), 1005, 1, crate::Tok::Amount(pct(0.8), 1007)), &|_| false);
    c.p.x90_rz(w).unwrap().send((w, -10_000_000)).unwrap(); c.p.sl1_tick();
    let e = t.buy(USER, 240_000_000); c.tx_sig(1004, 9, sig, USER, vec![e], vec![]);
    let k = c.p.sl1.lv.caps.clone().unwrap(); assert_eq!((k.fills, k.realized, k.open.len()), (1, -10_000_000, 0));
    // a result nobody told the caps of: a fill and its money (no money of SELLER's stays outside its caps)
    c.p.x90_rz(w).unwrap().send((w, -20_000_000)).unwrap(); c.p.sl1_tick();
    let k = c.p.sl1.lv.caps.clone().unwrap(); assert_eq!((k.fills, k.realized), (2, -30_000_000));
    // somebody else's tokens in our open account (dust) are no buy of ours; a coin another arm's window tried last is not SELLER's
    let mut c = live("rdd", ""); let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 1, 1000, 5.0, &[]);
    give(&mut c, &mut z, 1003, vec![pick(&t, 1004)]); let w = c.p.armed[&t.mint];
    assert_eq!(c.p.sl1_lv_whose(&t.mint), 0, "no try went out"); c.attempt(w, t.mint, 1003); assert_eq!((c.p.sl1_lv_whose(&t.mint), c.p.sl1_lv_whose(&z.mint)), (w, 0));
    c.clock(&mut z, 1004, 1007);
    c.p.on_msg(PsMsg::Read(t.mint, Why::Window(w), 1005, 1, crate::Tok::Amount(1000, 1007)), &|_| false);
    assert_eq!((c.p.pos.len(), c.p.sl1.lv.caps.as_ref().unwrap().fills), (1, 0));
    let mut t2 = coin(&mut c, 2, 1010, 5.0, &[(G, 3.0)]);
    c.p.sh.pause_pos.store(false, Ordering::Relaxed); c.p.pos.clear();
    give(&mut c, &mut z, 1013, vec![pick(&t2, 1014)]); let w2 = *c.p.armed.get(&t2.mint).unwrap_or_else(|| panic!("{}", skip(&c, &t2.mint))); c.attempt(w2, t2.mint, 1013); assert_eq!(c.p.sl1_lv_whose(&t2.mint), w2);
    let e = t2.buy_tok(X, pct(6.0)); c.tx(1013, 905, vec![e], vec![]); assert!(c.p.armed[&t2.mint] != w2); assert_eq!(c.p.sl1_lv_whose(&t2.mint), 0, "T2's window came behind it");
    for f in ["rdl", "rdd"] { let _ = std::fs::remove_file(caps_file(f)); }
}
/// tokens the read before our account's close finds on a coin another arm had AFTER SELLER, that window already forgotten: not SELLER's, nothing in its caps
/// (the review of 25 Dec, second round). By how the other window came: it took SELLER's over, or it came when SELLER's had run out
#[test]
fn dip103_leftovers_of_another_arm_are_not_sellers() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    for over in [true, false] {
        let tag = format!("lo{over}"); let mut c = live(&tag, "");
        let mut z = c.token(90, 1000, &[]);
        let mut t = coin(&mut c, 1, 1000, 5.0, &[(G, 3.0)]);
        give(&mut c, &mut z, 1003, vec![pick(&t, 1004)]); let w = c.p.armed[&t.mint]; c.attempt(w, t.mint, 1003);
        let at = if over { 1003 } else { c.clock(&mut z, 1004, 1009); 1010 };
        let e = t.buy_tok(X, pct(6.0)); c.tx(at, 905, vec![e], vec![]);
        let wt = c.p.armed[&t.mint]; assert!(wt > w && c.p.x90_arm_of(wt).is_none());
        assert_eq!((why(&c, w).as_str(), c.p.sl1_lv_whose(&t.mint)), (if over { "superseded" } else { "lapsed" }, 0), "the other window is still known");
        // it buys, sells, and is forgotten; the account waits for its close
        let sig = c.attempt(wt, t.mint, at); c.fill(&mut t, sig, at + 1, 9, 390_000_000); assert_eq!(c.p.pos[&t.mint].w, wt);
        if c.p.pos[&t.mint].exit.is_none() { c.p.exit(&t.mint, "test", at + 2, f64::NAN, 0); }
        let (pid, n) = { let p = &c.p.pos[&t.mint]; (p.pid, p.tokens) };
        c.p.on_msg(PsMsg::Sold(t.mint, pid, 1, super::super::ps93_both::dip93_both_tests::sold(Some(at + 3), &["S1"], n)), &|_| false); c.drain();
        c.clock(&mut z, at + 3, at + 12); for s in at + 3..at + 13 { c.p.tick(s, None); } c.drain();
        assert!(!c.p.wins.contains_key(&wt) && !c.p.pos.contains_key(&t.mint) && c.p.atas.contains_key(&t.mint), "the everyday order: T2's window is forgotten before the read");
        assert_eq!(c.p.sl1_lv_whose(&t.mint), 0, "over {over}: quiet {:?}", c.p.quiet.get(&t.mint));
        // (took it over in SELLER's own last slot and nothing of the other's could land later: only "superseded" says it)
        if over { let q = c.p.quiet.insert(t.mint, 1004); assert_eq!(c.p.sl1_lv_whose(&t.mint), 0); c.p.quiet.insert(t.mint, q.unwrap()); }
        c.p.atas.insert(t.mint, Ata { st: AtaSt::Busy, not_before: None, min_slot: at + 12, reads: 1, closes: 0 });
        c.p.on_msg(PsMsg::Read(t.mint, Why::Close, at + 12, 1, crate::Tok::Amount(pct(0.9), at + 30)), &|_| false); c.drain();
        let p = &c.p.pos[&t.mint]; let k = c.p.sl1.lv.caps.as_ref().unwrap();
        assert_eq!((p.w, p.spend, k.fills, k.open.len()), (0, c.p.cfg.spend, 0, 0), "over {over}: no fill of SELLER's");
        let _ = std::fs::remove_file(caps_file(&tag));
    }
}
/// 5. T2 / RA's history filter (FP-NOBOT's and SKIP-2's worker) never sees a window or a skip of a state arm; a T2 window it does
#[test]
fn dip103_the_history_filter_stays_the_others() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = live("hist", "");
    let (f, rx) = pslog36::Fp::tap(); c.p.fp = Some(f);
    let told = |rx: &crossbeam_channel::Receiver<pslog36::FpMsg>| rx.try_iter().filter(|m| matches!(m, pslog36::FpMsg::Skip(_) | pslog36::FpMsg::Disarm { .. } | pslog36::FpMsg::End { .. })).count();
    let mut z = c.token(90, 1000, &[]);
    let t = coin(&mut c, 1, 1000, 5.0, &[]); told(&rx);
    give(&mut c, &mut z, 1003, vec![pick(&t, 1004)]); let w = c.p.armed[&t.mint];
    c.clock(&mut z, 1004, 1007); assert!(["lapsed", "expired"].contains(&why(&c, w).as_str()));
    assert_eq!(told(&rx), 0, "SELLER's window came and went");
    for k in KINDS { c.p.rec(serde_json::json!({"ev": "presend_live_disarm", "kind": k, "mint": b58(&t.mint), "w": 5, "filled": false, "why": "expired"})); c.p.rec(serde_json::json!({"ev": "presend_live_skip", "kind": k})); assert_eq!(told(&rx), 0, "{k}"); }
    c.p.rec(serde_json::json!({"ev": "presend_live_disarm", "kind": "rearm", "mint": b58(&t.mint), "w": 5, "filled": false, "why": "expired"})); assert_eq!(told(&rx), 2);
    let _ = std::fs::remove_file(caps_file("hist"));
}
/// 6. A PAUSE, the run's stop, the breaker: an open window gets no further coin-slot (a new one does not open: x90_gate)
#[test]
fn dip103_a_pause_stops_the_open_window_too() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = live("pause", "");
    let mut z = c.token(90, 1000, &[]);
    let t = coin(&mut c, 1, 1000, 5.0, &[]);
    give(&mut c, &mut z, 1003, vec![pick(&t, 1004)]);
    let w = c.p.armed[&t.mint];
    let pause = |c: &mut Ctx, on: &str| { c.p.ctl47_apply(&super::super::psctl47::ctl47_parse(format!(r#"{{"pause_now": "{on}"}}"#).as_bytes()).unwrap(), "test"); c.drain(); };
    pause(&mut c, "on"); assert!(c.p.paused47_peek());
    give(&mut c, &mut z, 1004, vec![pick(&t, 1005)]);
    assert_eq!((skip(&c, &t.mint).as_str(), shots(&c, w).shots.last().unwrap().slot, c.p.wins[&w].en_slot), ("pause_window", 1004, 1004));
    pause(&mut c, "off");
    give(&mut c, &mut z, 1004, vec![pick(&t, 1005)]); assert_eq!((c.p.wins[&w].en_slot, shots(&c, w).shots.last().unwrap().slot), (1005, 1005));
    let _ = std::fs::remove_file(caps_file("pause"));
}
fn meta(k: Pk) -> build::Meta { build::Meta { key: k, signer: false, writable: false } }
/// nothing leaves without the check on his balance: the built instructions are compared with the guard this coin-slot must carry
#[test]
fn dip102_the_check_is_in_the_transaction() {
    let g = guard(ps84_guardcfg::program(), None);
    let s = Shot { slot: 1004, min_out: 9, acct: HA, b: 5_010, lim: 1.0, t0: 0, gap: 1, n: 8, sent: 0, stop: None, dl: 0 };
    let none = ps43_guard::HSet::default();
    let mk = |slot: u64, h: Option<(Pk, u64)>| vec![g.ix(USER, slot, &none, 0, h), build::Ix { program: [9; 32], accounts: vec![meta(HA)], data: vec![1] }];
    let r = pl::Roles { guard: Some(0), ata: None, buy: Some(1), tip: None };
    assert!(has_check(&mk(1004, Some((HA, 5_010))), &r, &g, USER, &s));
    // another slot, balance, account; no condition at all; a buy before the guard; no guard / no buy named; an account flag turned; B = 0
    for (what, v) in [("slot", mk(1005, Some((HA, 5_010)))), ("balance", mk(1004, Some((HA, 5_011)))), ("account", mk(1004, Some((G, 5_010)))), ("none", mk(1004, None))] { assert!(!has_check(&v, &r, &g, USER, &s), "{what}"); }
    let v = mk(1004, Some((HA, 5_010)));
    assert!(!has_check(&v, &pl::Roles { guard: None, ..r }, &g, USER, &s) && !has_check(&v, &pl::Roles { buy: None, ..r }, &g, USER, &s) && !has_check(&v, &pl::Roles { guard: Some(1), buy: Some(0), ..r }, &g, USER, &s) && !has_check(&v[..0], &r, &g, USER, &s));
    let mut v2 = v.clone(); let i = v2[0].accounts.iter().position(|a| a.key == HA).unwrap(); v2[0].accounts[i].signer = true; assert!(!has_check(&v2, &r, &g, USER, &s));
    assert!(!has_check(&mk(1004, Some((HA, 0))), &r, &g, USER, &Shot { b: 0, ..s }) && !has_check(&v, &r, &g, X, &s), "{:?}", v[0].accounts.len());
}
/// a lane's token only with room above the reserve in both buckets
#[test]
fn dip102_room_above_the_reserve() {
    let (mut g, mut l) = (send::TokenBucket::new(100.0, 25), send::TokenBucket::new(40.0, 10));
    let t = arbx::fast::mono_ns();
    assert_eq!(rate_ok(&g, &l, t), Ok(()));
    while l.peek_n(t, 1 + ps55_mh1::reserve(l.burst())) { assert!(l.try_take(t)); }
    assert!(l.peek_n(t, 1), "what is left is the others'"); assert_eq!(rate_ok(&g, &l, t), Err("sl1_reserve_lane"));
    let l = send::TokenBucket::new(40.0, 10);
    while g.peek_n(t, 1 + ps55_mh1::reserve(g.burst())) { assert!(g.try_take(t)); }
    assert_eq!(rate_ok(&g, &l, t), Err("sl1_reserve_global"));
}
/// the sender's registry: closed windows stay to be found, the oldest go
#[test]
fn dip102_registry() {
    let r = ShS::default();
    assert!(r.get(1).is_none());
    for i in 1..=70u64 { r.put(i, Arc::new(Wn { shots: Shots::default(), g: guard([1; 32], None), out: AtomicU64::new(0) })); if i < 70 { r.close(i); } }
    assert!(r.get(1).is_none() && r.get(6).is_none() && r.get(7).is_some_and(|w| w.shots.alive(5) == Some("sl1_ended")) && r.get(70).is_some());
    let s = Shot { slot: 5, min_out: 1, acct: HA, b: 1, lim: 1.0, t0: 0, gap: 1, n: 1, sent: 0, stop: None, dl: 0 };
    assert!(r.get(70).unwrap().shots.put(s) && !r.get(69).unwrap().shots.put(s));
}

// ---------------------------------------------------------------------------------------------------------------- the sender thread (dry)
use super::super::ps94_sp1::dip94_sp1_tests as t94;
const ID: u8 = SL1 as u8 + 2;
fn locks() -> (std::sync::MutexGuard<'static, ()>, std::sync::MutexGuard<'static, ()>) { (crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner()), ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner())) }
fn sk() -> SigningKey { SigningKey::from_bytes(&[0x63; 32]) }
/// a coin-slot whose tries are due `ms` from now, `gap` ms apart
fn shot(slot: u64, ms: u64, gap: u64) -> Shot { Shot { slot, min_out: 7_000_000_000 + slot, acct: HA, b: 25_050_000_000_001, lim: 3.1e-8, t0: arbx::fast::mono_ns() + ms * 1_000_000, gap: gap * 1_000_000, n: 8, sent: 0, stop: None, dl: 0 } }
/// a SELLER window in the sender's hands: its part first, as the main loop does it
fn sl_win(t: &mut t94::Th, id: u64, slot: u64) -> (SWin, Arc<Wn>) {
    let mut w = t.win(id, ID, slot, true);
    w.spend = 250_000_000;
    let x = Arc::new(Wn { shots: Shots::default(), g: guard(ps84_guardcfg::program(), None), out: AtomicU64::new(0) });
    t.p.sh.f47.sl1.put(id, x.clone());
    (w, x)
}
/// THE TRANSACTION a SELLER try must be, composed here from the public builders: our guard with the slot and the one balance condition, the token
/// account, the buy, the lane's tip (and the plan's Jito tip last)
fn want(w: &SWin, s: &Shot, cu: u32, price: u64, lane: Pk, jito: Option<(Pk, u64)>) -> String {
    let user = sk().verifying_key().to_bytes();
    let g = snipe_guard::client::Guard { deadline: Some(s.end()), curve: Some((s.acct, 0, s.b)), ..Default::default() };
    let gix = ps43_guard::guard_ix(ps84_guardcfg::program(), &g, user, None);
    let mut v = pl::attempt_ixs(user, &w.launch, w.spend, s.min_out, cu, price, gix, Some((lane, 1_000_000))).0;
    if let Some((to, l)) = jito { v.push(build::transfer_ix(user, to, l)); }
    bs58::encode(&build::sign(&build::compile_v0(user, &v, t94::BH, &[], &[]).unwrap(), &sk())[1..65]).into_string()
}
/// the lane's next tip account is any of its own: which one gives this signature
fn is_ours(t: &t94::Th, w: &SWin, s: &Shot, r: &serde_json::Value, cu: u32, price: u64, jito: Option<(Pk, u64)>) {
    let sig = r["sig"].as_str().unwrap();
    assert!(t.tips[r["path"].as_str().unwrap()].iter().any(|l| want(w, s, cu, price, *l, jito) == sig), "not the transaction composed here: {r}");
}
/// the coin-slot's 8 tries, each byte for byte the transaction composed here; their time; his sale, the slot's end, the window's end, the pause, the
/// blocklist, a skipped client; the windows beside it
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip102_sender_thread() {
    let _g = locks();
    const Z: u64 = 1_020_000;
    t94::book(Z);
    let mut t = t94::Th::new(t94::cfg_of(&["--presend-live-skip-clients", "Rakurai"]), [None; 3]).await;
    assert!(t.cfg.b43.skip_client("Rakurai"));
    let sh = t.sh();
    let slot = t94::at(Z, 0, 10);
    // a T2 and an RA window beside it all along
    for (id, arm) in [(10_200_001u64, 0u8), (10_200_002, 1)] { let w = t.win(id, arm, slot, true); t.push(w); }
    let id = 10_200_010u64;
    let (w, x) = sl_win(&mut t, id, slot);
    let s = shot(slot + 1, 60, 15);
    assert!(x.shots.put(s));
    sh.slot.store(slot, Ordering::Relaxed);
    t.push(w.clone());
    t.run(50);
    assert!(t.tries(id).is_empty() && !t.tries(10_200_001).is_empty(), "nothing before the slot's moment");
    t.run(60); sh.slot.store(slot + 1, Ordering::Relaxed); t.run(140);
    let v = t.tries(id);
    assert_eq!(v.len(), 8, "eight tries, no more; {:?}", sh.f47.sl1.skips.lock().unwrap());
    for (i, r) in v.iter().enumerate() {
        assert_eq!((r["sl1"]["for"].as_u64(), r["deadline"].as_u64(), r["sl1"]["try"].as_u64(), r["sl1"]["of"].as_u64(), r["n"].as_u64()), (Some(slot + 1), Some(slot + 1), Some(i as u64 + 1), Some(8), Some(i as u64 + 1)));
        assert_eq!((r["min_out"].as_u64(), r["spend"].as_u64(), r["kind"].as_str(), r["cu_price"].as_u64(), r["cu"].as_u64(), r["dry"].as_bool(), r["sl1"]["b"].as_u64()), (Some(s.min_out), Some(250_000_000), Some("sl1"), Some(50_000), Some(110_000), Some(true), Some(s.b)), "{r}");
        is_ours(&t, &w, &s, r, 110_000, 50_000, None);
        let late = r["sl1"]["late_ms"].as_f64().unwrap(); assert!((0.0..40.0).contains(&late), "{late}");
    }
    assert!(v.iter().any(|r| r["slot"] == slot) && v.iter().any(|r| r["slot"] == slot + 1), "some leave in the slot before, some in the slot");
    eprintln!("dip102 one try: build {:?} us", v.iter().map(|r| r["build_us"].as_f64().unwrap().round()).collect::<Vec<_>>());
    // HIS SALE after the third try: nothing more, not in the next coin-slot either
    let s = shot(slot + 2, 1, 40);
    assert!(x.shots.put(s) && x.shots.put(shot(slot + 3, 60, 5)));
    let n0 = t.tries(id).len();
    while t.tries(id).len() < n0 + 3 { t.run(1); }
    assert_eq!(x.shots.sale(&HA, slot + 2), 2);
    t.run(80); sh.slot.store(slot + 2, Ordering::Relaxed); t.run(80);
    assert_eq!(t.tries(id).len(), n0 + 3, "{:?}", sh.f47.sl1.skips.lock().unwrap());
    // the slot is over: what is left of it stays here
    assert!(x.shots.put(shot(slot + 4, 1, 60)));
    sh.slot.store(slot + 3, Ordering::Relaxed); t.run(30); sh.slot.store(slot + 5, Ordering::Relaxed); t.run(100);
    assert_eq!(t.tries(id).iter().filter(|r| r["deadline"] == slot + 4).count(), 1);
    // an open position anywhere, the blocklist: none (counted by name)
    assert!(x.shots.put(shot(slot + 6, 1, 3)));
    sh.pause_pos.store(true, Ordering::Relaxed); t.run(60);
    assert!(t.in_slot(id, slot + 5).is_empty() && sh.f47.sl1.skips.lock().unwrap().get("paused_presend_position").copied() == Some(8), "{:?}", sh.f47.sl1.skips.lock().unwrap());
    sh.pause_pos.store(false, Ordering::Relaxed);
    { let mut g = sh.wins.lock().unwrap(); g.iter_mut().find(|q| q.id == id).unwrap().blk = Some((G, 4.0)); }
    sh.bl_send_live.store(true, Ordering::Relaxed);
    assert!(x.shots.put(shot(slot + 7, 1, 3))); sh.slot.store(slot + 6, Ordering::Relaxed); t.run(60);
    assert!(t.in_slot(id, slot + 6).is_empty() && sh.f47.sl1.skips.lock().unwrap().get("blocklist_withheld").copied() == Some(8));
    sh.bl_send_live.store(false, Ordering::Relaxed);
    // a client the run skips: by the leader of the slot the tries are FOR (it stands in the last slot of the client before)
    let z5 = t94::at(Z, 5, 0);
    assert!(x.shots.put(shot(z5, 1, 3))); sh.slot.store(z5 - 1, Ordering::Relaxed); t.run(60);
    assert!(t.in_slot(id, z5 - 1).is_empty() && sh.f47.sl1.skips.lock().unwrap().get("skip_client").copied() == Some(8), "{:?}", sh.f47.sl1.skips.lock().unwrap());
    // dip103: A SELLER WINDOW WITHOUT ITS PART (it never should be): not one transaction, also not by the path all other windows take
    let bare = 10_200_020u64; let q = t.win(bare, ID, z5 + 40, true); t.push(q);
    t.run(80); assert!(t.tries(bare).is_empty() && sh.f47.sl1.skips.lock().unwrap().get("sl1_no_part").is_some_and(|n| *n > 0), "{:?}", t.tries(bare).first());
    sh.wins.lock().unwrap().retain(|q| q.id != bare); x90::del(bare);
    // THE WINDOW ENDS while tries are due: nothing more; and never a try of it by the shared path
    assert!(x.shots.put(shot(z5 - 50, 1, 20))); sh.slot.store(z5 - 51, Ordering::Relaxed);
    while t.in_slot(id, z5 - 51).len() < 2 { t.run(1); }
    sh.f47.sl1.close(id); t.run(10);
    let n = t.tries(id).len(); sh.slot.store(z5 - 50, Ordering::Relaxed); t.run(120);
    assert_eq!(t.tries(id).len(), n);
    assert!(t.tries(id).iter().all(|r| r.get("sl1").is_some()) && [10_200_001u64, 10_200_002].iter().all(|w| t.tries(*w).iter().all(|r| r.get("sl1").is_none() && r["kind"] != "sl1")));
    x90::del(id);
    t.end();
    lat::test_book(0, None);
}
/// THE SEND PLAN (arm "sl1"): its number of tries over the same time, its price steps, its lanes, its Jito tip behind everything; the guard is the same
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip102_sender_with_a_plan() {
    let _g = locks();
    const Z: u64 = 1_030_000;
    t94::book(Z);
    let mut t = t94::Th::new(t94::cfg_of(&[]), [None; 3]).await;
    let sh = t.sh();
    let p = t94::plan(r#"{"name": "sl", "arms": {"sl1": {"when": "all", "bam": {"tries": 12, "prices": [{"cu_price": 60000, "n": 8}, {"cu_price": 300000, "n": 4}], "lanes": ["flashblock-ps", "speedlanding-ps"]},
        "harmonic": {"tries": 6, "prices": [{"cu_price": 1000, "n": 6}], "jito_tip": [{"lamports": 20000, "tries": 3}, {"lamports": 200000, "tries": 3}]}}}}"#);
    let mut go = |t: &mut t94::Th, id: u64, c: usize, live: Option<bool>| {
        t94::put(&t.p.sh, live.map(|l| t94::state(l, ps94_sp1::Ab::Off, &p, None)));
        let slot = t94::at(Z, c, 10 + id % 10);
        let (w, x) = sl_win(t, id, slot); let s = shot(slot + 1, 5, 12);
        x.shots.put(s); sh.slot.store(slot, Ordering::Relaxed); t.push(w.clone()); t.run(190);
        x.shots.close(); sh.wins.lock().unwrap().retain(|q| q.id != id); t.run(3); x90::del(id);
        (w, s, t.tries(id))
    };
    // at log and without a plan: SELLER's own 8, the run's price
    for (id, live) in [(10_300_001u64, None), (10_300_002, Some(false))] {
        let (w, s, v) = go(&mut t, id, 0, live);
        assert_eq!((v.len(), t94::prices(&v)), (8, vec![50_000; 8]), "{:?}", sh.f47.sl1.skips.lock().unwrap());
        for r in &v { is_ours(&t, &w, &s, r, 110_000, 50_000, None); }
        assert_eq!(v[0].get("sp1").is_some(), live.is_some());
    }
    // live on a BAM leader
    let (w, s, v) = go(&mut t, 10_300_003, 0, Some(true));
    assert_eq!(v.len(), 12, "{:?}", sh.f47.sl1.skips.lock().unwrap());
    let mut pr = t94::prices(&v); pr.sort(); assert_eq!(pr, [vec![60_000; 8], vec![300_000; 4]].concat());
    for r in &v { is_ours(&t, &w, &s, r, 110_000, r["cu_price"].as_u64().unwrap(), None); assert!(r["path"] != "astralane-ps"); }
    let gaps: Vec<f64> = v.windows(2).map(|a| (a[1]["t"].as_u64().unwrap() - a[0]["t"].as_u64().unwrap()) as f64 / 1e6).collect();
    assert!((gaps.iter().sum::<f64>() / gaps.len() as f64 - 8.0).abs() < 1.5, "12 tries over the time of 8 x 12 ms: {gaps:?}");
    assert_eq!((t.ev("sp1_slot", 10_300_003).len(), t.ev("sp1_slot", 10_300_003)[0]["kind"].as_str(), t.ev("sp1_slot", 10_300_003)[0]["slot"].as_u64()), (1, Some("sl1"), Some(s.slot)));
    // a Harmonic leader: a Jito tip, last; within one packet with the holder check
    let (w, s, v) = go(&mut t, 10_300_004, 1, Some(true));
    assert_eq!(v.len(), 6);
    let mut tips = std::collections::BTreeMap::<u64, u32>::new();
    for r in &v {
        let tip = r["sp1"]["tip"].as_u64().unwrap(); *tips.entry(tip).or_default() += 1;
        is_ours(&t, &w, &s, r, 110_000, 1_000, Some((arbx::jitotip::account(r["n"].as_u64().unwrap() + w.id * 3), tip)));
        assert!(r["tip"].as_u64() == Some(1_000_000 + tip) && r["bytes"].as_u64().unwrap() <= 1232);
    }
    assert_eq!(tips, [(20_000, 3), (200_000, 3)].into_iter().collect());
    // a leader type without a cell: today's
    let (w, s, v) = go(&mut t, 10_300_005, 2, Some(true));
    assert_eq!((v.len(), t94::prices(&v)), (8, vec![1_000; 8])); for r in &v { is_ours(&t, &w, &s, r, 110_000, 1_000, None); }
    t94::put(&t.p.sh, None);
    t.end();
    lat::test_book(0, None);
}

/// THE LAST LOOK, in the sender's own function: a try that is in the queue already while its window ends, his sale is seen or its slot goes by, and a
/// built transaction without the check on his balance: nothing is recorded or sent, the reason is counted
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip102_the_last_look() {
    let _g = locks();
    const Z: u64 = 1_040_000;
    t94::book(Z);
    let mut t = t94::Th::new(t94::cfg_of(&[]), [None; 3]).await;
    let sh = t.sh();
    let pc: arbx::config::SendPath = toml::from_str("name = \"helius-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 1000000\n").unwrap();
    let (paths, _) = send::Paths::new(&[pc], send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), vec![RouteP { path: paths.list[0].clone(), fast: None, bucket: send::TokenBucket::new(400.0, 100) }]);
    let mut sc = SCfg { cfg: t.cfg.clone(), user: sk().verifying_key().to_bytes(), key: sk(), guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    assert!(sc.cfg.dry);
    let slot = t94::at(Z, 0, 10);
    let mut id = 10_400_000u64;
    let mut go = |what: &str, spoil: &dyn Fn(&Wn, &mut Shot)| -> (usize, Vec<(&'static str, u64)>) {
        id += 1;
        sh.slot.store(slot, Ordering::Relaxed);
        sh.f47.sl1.skips.lock().unwrap().clear();
        let (w, x) = sl_win(&mut t, id, slot);
        let s = shot(slot + 1, 0, 1);
        assert!(x.shots.put(s), "{what}");
        let mut j = ps101_sl1live::Job { w, x, s: Shot { sent: 1, ..s }, arm: SL1 };
        spoil(&j.x, &mut j.s);
        let ((out, orx), (atx, arx)) = (crossbeam_channel::unbounded(), crossbeam_channel::unbounded());
        let (mut q, mut global) = (vec![j], send::TokenBucket::new(400.0, 100));
        send_pass(&sh, &mut Default::default(), &mut sc, &mut global, &out, &atx, &mut q, None, &FxHashMap::default(), &mut Vec::new(), &mut Vec::new(), &mut FxHashMap::default());
        assert!(q.is_empty() && arx.try_recv().is_err(), "{what}: dry, nothing to a lane");
        x90::del(id);
        let n = orx.try_iter().filter_map(POut::rec).filter(|r| r["ev"] == "presend_attempt").count();
        let c = sh.f47.sl1.skips.lock().unwrap().iter().map(|(k, v)| (*k, *v)).collect();
        (n, c)
    };
    assert_eq!(go("as it is", &|_, _| {}), (1, vec![]));
    assert_eq!(go("the window ended", &|x, _| x.shots.close()), (0, vec![("sl1_ended", 1)]));
    assert_eq!(go("his sale", &|x, _| assert_eq!(x.shots.sale(&HA, slot + 1), 1)), (0, vec![("sl1_sale_seen", 1)]));
    let s2 = sh.clone();
    assert_eq!(go("the slot is over", &move |_, _| s2.slot.store(slot + 2, Ordering::Relaxed)), (0, vec![("sl1_slot_over", 1)]));
    assert_eq!(go("no balance to check", &|_, s| s.b = 0), (0, vec![("sl1_no_check", 1)]));
    assert_eq!(go("no account to check", &|_, s| s.acct = [0; 32]), (0, vec![("sl1_no_check", 1)]));
    t.end();
    lat::test_book(0, None);
}
/// THE SEND ITSELF, in a run that sends (dry off): a lane of this machine (127.0.0.1) stands in for the paid one. The main loop knows the signature before the
/// bytes leave; what arrives is the signed transaction composed here, once; a lane whose connection is down takes the engine's own slower way; a try refused
/// at the last look leaves nothing
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip103_a_try_leaves_on_a_lane() {
    use base64::Engine as _;
    use std::io::Read as _;
    let _g = locks();
    const Z: u64 = 1_060_000;
    t94::book(Z);
    let mut t = t94::Th::new(t94::cfg_of(&[]), [None; 3]).await;
    let sh = t.sh();
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let pc: arbx::config::SendPath = toml::from_str(&format!("name = \"helius-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:{port}/fast?swqos_only=true\"\ntip_lamports = 1000000\n")).unwrap();
    let (paths, _) = send::Paths::new(&[pc], send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    let ((kx, _krx), stop) = (crossbeam_channel::unbounded(), Arc::new(AtomicBool::new(false)));
    let conn = arbx::fast::FastConn::start("helius-ps", &format!("http://127.0.0.1:{port}/fast?swqos_only=true"), "application/json", &[], None, kx, stop.clone()).unwrap();
    let (mut lane, _) = l.accept().unwrap();
    lane.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
    let t0 = Instant::now();
    while !conn.up.load(Ordering::Acquire) && t0.elapsed() < Duration::from_secs(3) { std::thread::sleep(Duration::from_millis(2)); }
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), vec![RouteP { path: paths.list[0].clone(), fast: Some((conn.clone(), true)), bucket: send::TokenBucket::new(400.0, 100) }]);
    let mut cfg = t.cfg.clone(); cfg.dry = false; cfg.b43.single_token = true;
    let mut sc = SCfg { cfg, user: sk().verifying_key().to_bytes(), key: sk(), guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    let slot = t94::at(Z, 0, 10);
    sh.slot.store(slot, Ordering::Relaxed);
    let tips: Vec<Pk> = send::known_tip_accounts(paths.list[0].kind).iter().map(|a| bs58::decode(a).into_vec().unwrap().try_into().unwrap()).collect();
    let mut id = 10_600_000u64;
    let mut one = |sc: &mut SCfg, ended: bool, dl: u64| -> (Option<Att>, Option<serde_json::Value>, SWin, Shot) {
        id += 1;
        let (w, x) = sl_win(&mut t, id, slot);
        let s = Shot { sent: 1, dl, ..shot(slot + 1, 0, 1) };
        assert!(x.shots.put(s));
        if ended { x.shots.close(); }
        let ((out, orx), (atx, arx)) = (crossbeam_channel::unbounded(), crossbeam_channel::unbounded());
        let (mut q, mut global) = (vec![Job { w: w.clone(), x, s, arm: SL1 }], send::TokenBucket::new(400.0, 100));
        send_pass(&sh, &mut Default::default(), sc, &mut global, &out, &atx, &mut q, None, &FxHashMap::default(), &mut Vec::new(), &mut Vec::new(), &mut FxHashMap::default());
        x90::del(id);
        let r = orx.try_iter().filter_map(POut::rec).find(|r| r["ev"] == "presend_attempt");
        (arx.try_recv().ok(), r, w, s)
    };
    let mut read = || { let (mut got, mut b) = (Vec::new(), [0u8; 8192]); while let Ok(n) = lane.read(&mut b) { if n == 0 { break; } got.extend_from_slice(&b[..n]); if got.ends_with(b"}") { break; } } String::from_utf8(got).unwrap() };
    // ---- it leaves
    let (a, r, w, s) = one(&mut sc, false, 0);
    let (a, r) = (a.expect("registered with the main loop"), r.expect("its record"));
    let sig = bs58::encode(&a.sig).into_string();
    assert_eq!((r["w_status"].as_str(), r["dry"].as_bool(), r["kind"].as_str(), r["sig"].as_str(), a.w, a.deadline), (Some("written"), Some(false), Some("sl1"), Some(sig.as_str()), w.id, slot + 1), "{r}");
    let req = read();
    assert!(req.starts_with("POST /fast?swqos_only=true HTTP/1.1\r\n") && req.matches("POST ").count() == 1, "one request: {req}");
    let raw = req.split('"').filter_map(|p| base64::engine::general_purpose::STANDARD.decode(p).ok()).find(|p| p.len() > 200).expect("the transaction in the body");
    assert_eq!((raw[0], bs58::encode(&raw[1..65]).into_string()), (1, sig.clone()), "the bytes on the lane carry the signature the main loop waits for");
    let (cu, price) = (r["cu"].as_u64().unwrap() as u32, r["cu_price"].as_u64().unwrap());
    assert!(r["tip"] == 1_000_000 && tips.iter().any(|l| want(&w, &s, cu, price, *l, None) == sig), "and are the transaction composed here: guard (slot, his balance), account, buy, tip; {r}");
    assert_eq!((sh.f47.sl1.sent.load(Ordering::Relaxed), sh.f47.sl1.dry.load(Ordering::Relaxed)), (1, 0));
    // ---- the window ended before the last look: nothing on the lane, nothing registered
    let (a, r, ..) = one(&mut sc, true, 0);
    assert!(a.is_none() && r.is_none() && read().is_empty() && sh.f47.sl1.skips.lock().unwrap().get("sl1_ended").copied() == Some(1));
    // ---- the lane's connection is down: the same transaction by the slower way, registered all the same
    conn.up.store(false, Ordering::Release);
    let (a, r, ..) = one(&mut sc, false, 0);
    let (a, r) = (a.unwrap(), r.unwrap());
    assert_eq!((r["w_status"].as_str(), r["sig"].as_str()), (Some("conn_down_async"), Some(bs58::encode(&a.sig).into_string().as_str())));
    assert_eq!(sh.f47.sl1.sent.load(Ordering::Relaxed), 2);
    // ---- dip108, good for a slot longer: the main loop books the deadline the chain checks (our token account is not closed, RA / BOTH do not come before it)
    let (a, r, w, s) = one(&mut sc, false, 1);
    let (a, r) = (a.unwrap(), r.unwrap());
    assert_eq!((a.deadline, r["deadline"].as_u64(), r["sl1"]["for"].as_u64(), sh.f47.sl1.get(w.id).unwrap().out.load(Ordering::SeqCst)), (slot + 2, Some(slot + 2), Some(slot + 1), slot + 2));
    assert!(tips.iter().any(|l| want(&w, &s, cu, price, *l, None) == bs58::encode(&a.sig).into_string()), "and the transaction carries it");
    stop.store(true, Ordering::Relaxed);
    t.end();
    lat::test_book(0, None);
}

/// FOR THE SIMULATOR (by hand): the exact transactions of a coin-slot, built by the sender's own `try_tx` on a real token's recorded accounts, for
/// program/snipe-guard-svm/tests/sl1_live102.rs. DIP96_SVM = the output folder, DIP96_FIX = pump_buy_accounts.json
#[test]
#[ignore]
fn dip102_dump_svm() {
    let dir = std::env::var("DIP96_SVM").expect("DIP96_SVM: the output folder");
    let j: serde_json::Value = serde_json::from_slice(&std::fs::read(std::env::var("DIP96_FIX").expect("DIP96_FIX")).unwrap()).unwrap();
    use base64::Engine as _;
    let d64 = |v: &serde_json::Value| base64::engine::general_purpose::STANDARD.decode(v.as_str().unwrap()).unwrap();
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let a: Vec<Pk> = j["accounts"].as_array().unwrap().iter().map(|x| arbx::tx::pk(x.as_str().unwrap())).collect();
    let curve = d64(&j["snap"][b58(&a[5])]["data_b64"]);
    let u = |i: usize| u64::from_le_bytes(curve[i..i + 8].try_into().unwrap());
    let (vtok, vsol, user, mint) = (u(8), u(16), a[8], a[1]);
    let mut l = snipe_build::launch_from_target(mint, curve[49..81].try_into().unwrap());
    l.buyback_fee_recipient = a[13];
    let ata = snipe_build::buy_ix(user, &l, 1, 1, true).accounts[9].key;
    let mut w = gold::gold_win(5, true, None, 0);
    (w.mint, w.launch, w.spend) = (mint, l, 250_000_000);
    // he holds an odd balance; B = 50.1 % of it; the limit = 8 % under the recorded price
    let (real, b) = (29_629_431_818_181u64, (29_629_431_818_181f64 * 0.501).floor() as u64);
    let (min_out, lim, _) = pl::limit_min_out(vsol, vtok, w.spend, arbx::presend::fee_rate(95, 30), 0.08).unwrap();
    let s = Shot { slot: 1_001, min_out, acct: HA, b, lim, t0: 0, gap: 1, n: 8, sent: 1, stop: None, dl: 0 };
    // our wallet is on the guard's own list (its account: the seed as in program/snipe-guard)
    let g = guard(ps84_guardcfg::program(), Some(arbx::fast::find_pda_fast(&[&[0xce, 0xb5, 0xc3, 0xbb, 0x6e, 0x5a, 0x49, 0x90]], &ps84_guardcfg::program()).0));
    let enc = GuardEnc { disc: 15, op: 5, acct: false };
    let lane = (arbx::tx::pk(send::known_tip_accounts(config::SendKind::Helius)[0]), 1_000_000);
    let jt = arbx::jitotip::account(2);
    let gt = try_tx(user, enc, &w, &g, &s, t94::BH, (110_000, 50_000, Some(lane)), None, None, 0);
    assert!(gt.used && has_check(&gt.ixs, &gt.roles, &g, user, &s));
    let raw = |v: &[build::Ix]| build::sign(&build::compile_v0(user, v, t94::BH, &[], &[]).unwrap(), &sk());
    let mut tipped = gt.ixs.clone(); tipped.push(build::transfer_ix(user, jt, 150_000));
    let mut out = String::new();
    for (k, v) in j["snap"].as_object().unwrap() { out += &format!("acct {k} {} {} {}\n", v["owner"].as_str().unwrap(), v["lamports"], hex(&d64(&v["data_b64"]))); }
    out += &format!("who {} {} {} {}\n", b58(&user), b58(&ata), b58(&a[10]), b58(&a[5]));
    out += &format!("tips {} {}\nhis {} {real} {b} {min_out}\n", b58(&lane.0), b58(&jt), b58(&HA));
    out += &format!("tx plain {}\ntx tip {}\n", hex(&raw(&gt.ixs)), hex(&raw(&tipped)));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(format!("{dir}/tx.txt"), out).unwrap();
    eprintln!("a SELLER try: {} bytes, with a Jito tip {}", raw(&gt.ixs).len(), raw(&tipped).len());
}

/// dip108: the tries that are good for a slot longer, the loss cap's upper limit, the launch run's record
#[path = "dip108_sl1_tests.rs"]
mod dip108_sl1_tests;

/// bestland, part 1: a plan that changes under the tries
#[path = "bestland_sl1_tests.rs"]
mod bestland_sl1_tests;
