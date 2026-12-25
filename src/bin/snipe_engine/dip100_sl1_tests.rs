// =====================================================================================================================
// dip100 engine tests: THE SELLER ARM "sl1" (ps100_sl1.rs; the pure core's own tests: src/seller_both.rs, src/seller_n89.rs, src/seller_golden.rs;
// the tapes and agent N89's golden slice: src/bin/sl1_replay.rs)
//  * the keys, the defaults, refusals, misspelled keys; "live" refused; change records
//  * THE GOLDEN: absent / off = dip99's digest; log = the same digest once its own records and its field are cut
//  * the tap: what on_exec hands over (creates, trades, the trader's real balance), never a failed tx; a full queue drops, counts, never waits
//  * the thread's work without a thread: the slot clock, late trades, a hole, the others' tries (each once, at most 2 coins, never ours)
//  * agent YOUNG's golden slice through the arm itself: the same coin-slots armed, the same holders and scores
//  * the field "sl1" on an arm record; a busy table never waits
//  * the real thread: starts, says what is missing, answers at the end; the try tap follows it
// =====================================================================================================================
use super::super::dip26_tests::golden_pass;
use super::super::dip65_tests::{ctl_file, cut_key, norm_wall, ra_digest, ra_flags, CTL_R124ISH};
use super::*;
use arbx::dip::{CreateEvent, TradeEvent};
use arbx::feeds::{Arrival, ExecInfo};
use arbx::seller::golden as gold;

type POut = pslive::Out;
const USER: Pk = [0x5Au8; 32];
const S: u64 = 1_000_000_000;
const MS: u64 = 1_000_000;
const T0: u64 = 1_798_100_000 * S;
const MODEL_Y: &str = "/home/it/sniper-data/dip100-seller/young_norec.sl1m";
fn w(k: u8) -> Pk { [k; 32] }
fn parse(j: &str) -> std::result::Result<Ctl, String> { ctl_parse(j.as_bytes(), &Keys::default(), S) }
fn recs(rx: &crossbeam_channel::Receiver<POut>) -> Vec<serde_json::Value> { rx.try_iter().filter_map(|o| o.rec()).collect() }
fn engine(extra: &[&str]) -> (PsLive, crossbeam_channel::Receiver<POut>) {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, S).unwrap().unwrap();
    let (p, _atx, orx) = PsLive::for_test(cfg, USER);
    recs(&orx);
    (p, orx)
}
fn trade(mint: Pk, user: Pk, buy: bool, sol: u64, tok: u64, vsol: u64) -> TradeEvent { TradeEvent { mint, sol, tok, buy, user, vsol, vtok: (sl::KC / vsol as f64) as u64, fbps: 95, cbps: 30 } }

#[test]
fn dip100_sl1_keys() {
    let c = parse(r#"{"size_rearm": 0.3, "sl": 1}"#).unwrap();
    assert!(!c.any && c.mode == Kv::Absent && c.errs.is_empty() && c.k == Keys::default());
    let d = Keys::default();
    assert_eq!((d.b.size, d.b.drop, d.b.b_share, d.b.tries, d.b.place, d.b.max_open, d.b.both, d.log_one, d.save.is_none()), (0.25, 0.08, 0.501, 8, 40, 2, true, true, true));
    assert_eq!((d.b.thr_y, d.b.thr_n, d.age_h, d.grace_ms, d.grace2_ms), (1.89e-4, 1.56e-4, 24.0, 10, 25));
    assert_eq!(d.state().iter().map(|x| x.0).collect::<Vec<_>>(), KEYS.into_iter().chain([KEY_ONE]).chain(LKEYS).collect::<Vec<_>>(), "every key has its value in the state");
    let c = parse(r#"{"sl1": "log", "sl1_model": " /a ", "sl1_state": "/b", "sl1_model2": "/c", "sl1_state2": "/d", "sl1_max_age_h": 12, "sl1_save": "/e", "sl1_save_min": 5, "sl1_rule": "young", "sl1_thr": 0.0002, "sl1_thr2": 0.0001,
        "sl1_size": 0.49, "sl1_limit": 0.1, "sl1_b_share": 0.6, "sl1_k": 20, "sl1_try_fee": 0.00002, "sl1_cost": 0.003, "sl1_place": 12, "sl1_max_open": 4, "sl1_grace_ms": 0, "sl1_grace2_ms": 9, "sl1_ours": ["8dhWiET8JZY57gnUNcpfdQJGHHRxvtKteTP2LJR2VCEA"], "sl1_log_one": false}"#).unwrap();
    assert!(c.errs.is_empty() && c.mode == Kv::Val(M3::Log), "{:?}", c.errs);
    let (k, d) = (c.k.state(), Keys::default().state());
    assert!(k.iter().zip(&d).take(KEYS.len() + 1).all(|(a, b)| a.1 != b.1), "every key took its value: {k:?}"); // (the sending part's: dip102_keys)
    // refused: the value in force stays, the rest is taken; a misspelled key is refused aloud
    let cur = c.k.clone();
    for (j, key) in [(r#""sl1": "on""#, "sl1"), (r#""sl1_size": 1.5"#, "sl1_size"), (r#""sl1_k": 0"#, "sl1_k"), (r#""sl1_limit": -1"#, "sl1_limit"), (r#""sl1_rule": "n89""#, "sl1_rule"), (r#""sl1_ours": ["x"]"#, "sl1_ours"), (r#""sl1_b_share": 1.2"#, "sl1_b_share"),
        (r#""sl1_save": 3"#, "sl1_save"), (r#""sl1_log_one": 1"#, "sl1_log_one"), (r#""sl1_fee_cp": 0.1"#, "sl1_fee_cp"), (r#""sl1-size": 0.1"#, "sl1-size")] {
        let c = ctl_parse(format!("{{{j}, \"sl1_place\": 7}}").as_bytes(), &cur, S).unwrap();
        assert!(c.any && c.errs.len() == 1 && c.errs[0].0 == key && c.k.b.place == 7, "{j}: {:?}", c.errs);
        if key == KEY_ONE || KEYS.contains(&key) { let v = |k: &Keys| k.state().into_iter().find(|x| x.0 == key).unwrap().1; assert_eq!(v(&c.k), v(&cur), "{key} keeps the value in force"); }
    }
    assert!(parse("[]").is_err() && parse("{").is_err());
    // the run's per-buy cap is under the default size: the default follows it
    assert_eq!(ctl_parse(b"{}", &Keys::default(), 100_000_000).unwrap().k.b.size, 0.1);
}

/// absent / off: nothing at all; "live" is refused aloud once and runs as log; changes and refusals are written
#[test]
fn dip100_sl1_modes_and_changes() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, rx) = engine(&[]);
    p.sl1_apply(parse(r#"{"rec1": "off"}"#), "t"); p.sl1_apply(parse(r#"{"sl1": "off", "sl1_size": 0.2}"#), "t");
    assert!(!p.sl1.used && p.sl1.tap.is_none() && recs(&rx).is_empty() && p.sl1_fs().is_none() && p.sl1_finish().is_none());
    p.sl1_apply(parse(r#"{"sl1": "live"}"#), "t");
    let no = |r: &[serde_json::Value]| r.iter().filter(|r| r["ok"] == false && r["key"] == "sl1" && r["kept"] == "log" && r["dip100"] == true).count();
    assert!(p.sl1.mode == M3::Log && p.sl1.tap.is_some() && no(&recs(&rx)) == 1);
    p.sl1_apply(parse(r#"{"sl1": "live", "sl1_k": 7}"#), "t");
    let r = recs(&rx);
    let ch = r.iter().find(|r| r["ok"] == true).unwrap();
    assert!(no(&r) == 0 && p.sl1.mode == M3::Log && ch["dip100"]["sl1_k"] == 7 && ch["was"]["dip100"]["sl1_k"] == 8, "said once; {ch}");
    // dip103: the minute status says which mode runs, that a live is refused or held, and why; a plain "log" says neither
    let st = |p: &mut PsLive| { p.sl1.parked.as_mut().unwrap().0.status(1); recs(&rx).pop().unwrap() };
    let j = st(&mut p); assert!(j["ev"] == "sl1_status" && j["mode"] == "log" && j["held"] == true && j["why"].as_str().unwrap().contains("written in the control file: \"sl1_size\", \"sl1_loss_cap\", \"sl1_fee_cap\""), "{j}");
    p.sl1_apply(ctl_parse(br#"{"sl1": "log", "sl1_limit": 99}"#, &p.sl1.k.clone(), S), "t");
    let j = st(&mut p); assert!(j["mode"] == "log" && j.get("held").is_none() && j.get("why").is_none(), "{j}");
    assert!(p.sl1.ctl_errors == 1 && p.sl1.k.b.tries == 8 && p.sl1_fs().unwrap()["sl1"] == "log");
    // the thread gets the new keys by its queue
    let (mut k, q) = p.sl1.parked.take().unwrap();
    let n = q.try_iter().filter(|m| if let SIn::Set(x) = m { k.set((**x).clone()); true } else { false }).count();
    assert!(n >= 1 && k.k.b.tries == 8, "the last set: the file without sl1_k is back at the default");
    p.sl1_apply(parse("{}"), "t");
    assert!(p.sl1.mode == M3::Off && p.sl1.tap.is_none() && !arbx::feeds::try_tap_on());
}

/// dip65's golden passes with this test's OWN tags. (The harness makes a try's signature from tag + number, and the process-wide table of failed tries'
/// notes drops its oldest signature past 20,000: in the whole suite an old pass's entry with the same tag falls out and takes the fresh note of the
/// same signature with it: a "failed_unknown" instead of a 6042. Real signatures never repeat)
fn passes(ctl_json: &str) -> Vec<(u8, Vec<String>)> {
    [(110u8, 5u64), (111, 0)].into_iter().map(|(tag, fe)| {
        let ctl = ctl_file(&format!("d100sl{tag}"), ctl_json);
        let fl = ra_flags(&ctl);
        let ex: Vec<&str> = fl.iter().map(|s| s.as_str()).collect();
        let l = golden_pass(tag, &ex, arbx::presend::Params { whale_pct: 6.0, tp: 0.20, ..Default::default() }, fe).expect("testdata/presend_parity.json");
        let _ = std::fs::remove_file(&ctl);
        (tag, l.into_iter().map(|l| norm_wall(&l.replace(&ctl, "<ctl>"))).collect())
    }).collect()
}
/// the same lines, or the first ones that are not
fn same(a: &[(u8, Vec<String>)], b: &[(u8, Vec<String>)], what: &str) {
    let cut = |s: &str, i: usize| s.chars().skip(i.saturating_sub(60)).take(200).collect::<String>();
    let d: Vec<_> = a.iter().zip(b).flat_map(|(x, y)| x.1.iter().zip(&y.1)).filter(|(p, q)| p != q).map(|(p, q)| { let i = p.chars().zip(q.chars()).position(|(a, b)| a != b).unwrap_or(0); (cut(p, i), cut(q, i)) }).collect();
    assert!(d.is_empty(), "{what}: {} lines differ, the first: {:#?}", d.len(), &d[..d.len().min(3)]);
    assert_eq!(ra_digest(a), ra_digest(b), "{what}");
}
/// off: the bytes of an engine without an "sl1" key (that one is dip99 byte for byte: every older golden test of this suite, DIP63_GOLDEN_RA); log:
/// nothing but its own records, its own lines and its field on the arm records
#[test]
fn dip100_golden_sl1_absent_off_and_log() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let base = passes(CTL_R124ISH);
    let (d0, n0, arms0, fills0) = ra_digest(&base);
    assert!(n0 > 30_000 && arms0 > 0 && fills0 > 0);
    same(&base, &passes(&with(r#""sl1": "off", "sl1_size": 0.2, "sl1_k": 5"#)), "off: nothing written");
    for mode in ["log", "live"] {
        let p = passes(&with(&format!(r#""sl1": "{mode}""#)));
        let (mut own, mut field) = (0usize, 0usize);
        let ps: Vec<(u8, Vec<String>)> = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
            if let Some(j) = l.strip_prefix("R ") {
                let v: serde_json::Value = serde_json::from_str(j).unwrap();
                if v["ev"].as_str().is_some_and(|e| e.starts_with("sl1_")) || v.get("dip100").is_some() { own += 1; return None; }
                if v.get("sl1").is_some() { assert_eq!(v["ev"], "presend_live_arm"); field += 1; return Some(format!("R {}", cut_key(j, "sl1").unwrap())); }
                Some(l.clone())
            } else if let Some(j) = l.strip_prefix("F ") { Some(format!("F {}", cut_key(j, "dip100_seller").unwrap_or_else(|| j.to_string()))) }
            else if l.starts_with("L ") && (l.contains("LEDGER MODES dip100") || l.starts_with("L SL1 status") || l.starts_with("L   SL1")) { own += 1; None }
            else { Some(l.clone()) }
        }).collect())).collect();
        eprintln!("dip100 golden, sl1 {mode}: {} lines after the cut ({own} own records / lines, {field} arm records with its field), sha256 {d0}", ra_digest(&ps).1);
        assert!(own >= 2 && field > 0);
        same(&base, &ps, &format!("sl1 {mode} must not change any other record"));
    }
}

fn exec(p: &mut PsLive, slot: u64, idx: u64, ok: bool, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>, bal: Vec<arbx::feeds::TokBal>) {
    let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[20] = 0x64;
    if !bal.is_empty() { arbx::feeds::tbal_note(&sig, bal); }
    let x = ExecInfo { index: idx, fee: 7_000, ok, trades, creates, mayhem: false };
    let a = Arrival { feed: 0, slot, t_rx: T0 + slot * 1000, t_decoded: 0, executed: Some(ok), tx: arbx::tx::Tx { sig, keys: vec![w(1)], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
    p.on_exec(&a, &x, slot, |_| None, &|_| false, None);
}
/// what on_exec hands over; a stuck thread and a full queue cost nothing but a count
#[test]
fn dip100_sl1_tap() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, _rx) = engine(&["--presend-live-tbal", "on", "--presend-live-fam-log"]);
    p.d43_start();
    assert!(p.d43.book.is_some());
    p.sl1_apply(parse(r#"{"sl1": "log"}"#), "t");
    let (_k, q) = p.sl1.parked.take().unwrap();
    let m = w(0x41);
    let tb = |o: u8, a: u8, n: u64| arbx::feeds::TokBal { mint: m, owner: w(o), acct: w(a), amount: n };
    exec(&mut p, 500, 3, true, vec![trade(m, w(2), true, S, 34_612_903_225_806, 31 * S)], vec![CreateEvent { mint: m, bonding_curve: w(0x99), user: w(2), creator: w(3) }], vec![tb(2, 0xA2, 34_612_903_225_806)]);
    // a buy that pays its tokens into another account of his too: two accounts with a balance = not known; a wallet without any balance line: not known
    exec(&mut p, 501, 4, true, vec![trade(m, w(4), true, S, 1_000, 32 * S), trade(m, w(5), true, S, 1_000, 33 * S)], vec![], vec![tb(4, 0xA4, 600), tb(4, 0xB4, 400)]);
    exec(&mut p, 501, 5, false, vec![trade(m, w(4), true, S, 1_000, 34 * S)], vec![], vec![]);
    exec(&mut p, 501, 6, true, vec![], vec![], vec![]);
    let v: Vec<STx> = q.try_iter().filter_map(|m| if let SIn::Tx(x) = m { Some(x) } else { None }).collect();
    assert_eq!(v.len(), 2, "a failed tx and one without pump events are no business of the arm");
    assert_eq!((v[0].slot, v[0].idx, v[0].fee, v[0].cr.clone()), (500, 3, 7_000, vec![(m, w(2), false)]), "the creator = the account that signed the create, not its `creator` argument");
    assert_eq!((v[0].tr[0].0.user, v[0].tr[0].1), (w(2), Some((w(0xA2), 34_612_903_225_806))));
    assert_eq!((v[1].tr[0].1, v[1].tr[1].1), (None, None));
    // nobody reads the queue: full, dropped, counted, never a wait
    let t0 = Instant::now();
    for i in 0..(Q_TAP as u64 + 100) { p.sl1_exec(600 + i, &ExecInfo { index: 1, fee: 5_000, ok: true, trades: vec![trade(m, w(4), true, S, 1_000, 32 * S)], creates: vec![], mayhem: false }); }
    let us = t0.elapsed().as_micros() as f64 / (Q_TAP as f64 + 100.0);
    assert_eq!(p.sl1.sh.tap_drop.load(Ordering::Relaxed), 100);
    let t = p.sl1.us_tap.pct();
    eprintln!("dip100 tap on the engine's loop: {us:.2} us a tx, p50 / p99 {:.2} / {:.2} us (incl. the balance lookup)", t.0, t.1);
    assert!(t.0 < 50.0);
}

struct K { k: Ker, rx: crossbeam_channel::Receiver<POut>, r: Vec<serde_json::Value> }
fn at(slot: u32, ms: u64) -> u64 { T0 + slot as u64 % 1_000_000 * 216 * MS + ms * MS }
impl K {
    fn new(keys: &str) -> K {
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut k = Ker::new(parse(keys).unwrap().k, USER, tx, Arc::new(Sh::default()));
        k.files_at = T0 * 2; // no file reads in here
        K { k, rx, r: Vec::new() }
    }
    fn pump(&mut self) { self.r.extend(recs(&self.rx)); }
    fn n(&self, ev: &str) -> usize { self.r.iter().filter(|r| r["ev"] == ev).count() }
}
fn stx(slot: u32, idx: u32, mint: Pk, user: Pk, buy: bool, vsol: u64) -> STx { STx { slot, idx, fee: 5_000, cr: vec![], tr: vec![(T1 { mint, user, sol: S, tok: 1, vsol, vtok: (sl::KC / vsol as f64) as u64, buy }, None)] } }

/// when a slot is closed: a trade of a later slot + the grace; a later try + the longer grace; our own clock at the latest; a hole forgets the coins
#[test]
fn dip100_sl1_slot_clock_and_holes() {
    let mut c = K::new(r#"{"sl1": "log"}"#);
    c.k.b = Some(Both::new(Core::new(None, sl::Wallets::new(1 << 10), &[], true), None, sb::Keys::default()));
    let m = w(0x51);
    c.k.tx(stx(1000, 5, m, w(2), true, 31 * S), at(1000, 60));
    c.k.tick(at(1000, 90), 1000);
    assert_eq!(c.k.closed, 999, "nothing of a later slot yet");
    c.k.tx(stx(1001, 1, m, w(2), true, 32 * S), at(1001, 40));
    c.k.tick(at(1001, 49), 1001); assert_eq!(c.k.closed, 999);
    c.k.tick(at(1001, 50), 1001); assert_eq!(c.k.closed, 1000, "10 ms after the first trade of 1001");
    // a try of slot 1002 (no trade there): 25 ms
    let t = |s: u64, i: u64, p: u64, k: Vec<u64>| TryTx { slot: s, idx: i, payer: p, keys: k };
    c.k.try_(t(1002, 7, 1, vec![1]), at(1002, 30));
    c.k.tick(at(1002, 54), 1002); assert_eq!(c.k.closed, 1000);
    c.k.tick(at(1002, 55), 1002); assert_eq!(c.k.closed, 1001);
    // silence: our clock closes it when slot t + 2 has begun; what it says then is late
    c.k.tick(at(1003, 10), 1003); assert_eq!(c.k.closed, 1001);
    c.k.tick(at(1004, 10), 1004); assert_eq!((c.k.closed, c.k.n.forced, c.k.n.closed_late), (1002, 1, 1));
    // several slots at once
    c.k.tx(stx(1008, 1, m, w(2), true, 33 * S), at(1008, 40));
    c.k.tick(at(1008, 50), 1008); assert_eq!(c.k.closed, 1007);
    // a slot far ahead of our clock is no slot; more than 25 slots without a trade: a hole; so are dropped txs
    c.k.tx(stx(5000, 1, m, w(2), true, 33 * S), at(1008, 60)); assert_eq!((c.k.n.bad_slot, c.k.seen), (1, 1008));
    c.k.tx(stx(1034, 1, m, w(2), true, 33 * S), at(1034, 40)); assert_eq!(c.k.n.holes, 1);
    c.k.sh.tap_drop.store(3, Ordering::Relaxed);
    c.k.tx(stx(1035, 1, m, w(2), true, 33 * S), at(1035, 40)); assert_eq!(c.k.n.holes, 2);
    c.k.tx(stx(1035, 2, m, w(2), true, 33 * S), at(1035, 41)); assert_eq!(c.k.n.holes, 2);
    c.pump();
    assert_eq!(c.n("sl1_file"), 2);
    // a status each minute
    c.k.tick(at(1036, 0), 1036); c.k.tick(at(1036, 0) + 61 * S, 1036); c.pump();
    assert!(c.n("sl1_status") >= 1);
}

/// the others' tries: each tx once (several streams carry it), only on coins whose create this run saw, at most 2 of them, never ours
#[test]
fn dip100_sl1_tries_of_the_others() {
    let mut c = K::new(r#"{"sl1": "log"}"#);
    let mut b = Both::new(Core::new(None, sl::Wallets::new(1 << 10), &[], true), None, sb::Keys::default());
    b.n = Some(sn::N89::new(None, Default::default(), &[]));
    c.k.b = Some(b);
    let (m1, m2, m3) = (w(0x61), w(0x62), w(0x63));
    for m in [m1, m2, m3] { c.k.tx(STx { slot: 2000, idx: m[0] as u32, fee: 1, cr: vec![(m, w(2), false)], tr: vec![] }, at(2000, 1)); }
    let h = |k: &Pk| sl::id8(k);
    let t = |i: u64, p: u64, k: &[u64]| TryTx { slot: 2001, idx: i, payer: p, keys: k.to_vec() };
    let now = at(2001, 1);
    c.k.try_(t(1, 10, &[10, h(&m1), 99, h(&m1)]), now);
    c.k.try_(t(1, 10, &[10, h(&m1)]), now); // the second stream's copy
    c.k.try_(t(2, 10, &[10, h(&m1), h(&m2)]), now);
    c.k.try_(t(3, 11, &[11, h(&m1), h(&m2), h(&m3)]), now); // names 3 coins: counts nowhere
    c.k.try_(t(4, 11, &[11, 98]), now); // a coin we did not see born
    c.k.try_(t(5, h(&USER), &[h(&USER), h(&m1)]), now); // ours
    let n = &c.k.n;
    assert_eq!((n.tries, n.tries_twice, n.tries_many, n.tries_other), (3, 1, 1, 1));
    assert_eq!(c.k.b.as_ref().unwrap().n.as_ref().unwrap().n.tries, 3, "m1 twice, m2 once");
}

/// AGENT YOUNG'S GOLDEN SLICE THROUGH THE ARM: his stream as the main loop would hand it over, slot by slot in time: the coin-slots he arms, with
/// his holder and his score, and nothing else. The files are not in the repo: without them the test says so
#[test]
fn dip100_sl1_young_golden_through_the_arm() {
    if !std::path::Path::new(MODEL_Y).exists() || !std::path::Path::new(gold::DIR).exists() { eprintln!("SKIPPED: no golden files here"); return; }
    let model = Model::load(MODEL_Y, Some(SHA256), &sl::input_names()).unwrap();
    let (t0, t1) = gold::slice(gold::DIR).unwrap();
    let ev = gold::events(gold::DIR).unwrap();
    let (g, _) = gold::rows(gold::DIR).unwrap();
    // the golden rows: the best holder of every coin-slot
    let mut want: FxHashMap<(Pk, u32), (u64, f32)> = FxHashMap::default();
    for r in &g { let e = want.entry((r.mint, r.slot)).or_insert((r.holder, r.score)); if r.score > e.1 { *e = (r.holder, r.score); } }
    want.retain(|_, x| x.1 > gold::THR);
    let mut c = K::new(r#"{"sl1": "log", "sl1_rule": "young"}"#);
    let mut b = Both::new(gold::core(gold::DIR, Some(model)).unwrap(), None, sb::Keys { both: false, ..Default::default() });
    b.k.max_open = 20;
    c.k.b = Some(b); c.k.closed = t0;
    let mut i = ev.partition_point(|e| e.slot <= t0);
    let wall = Instant::now();
    for s in t0 + 1..=t1 + 40 {
        c.k.try_(TryTx { slot: s as u64, idx: 0, payer: 1, keys: vec![] }, at(s, 1));
        let mut ms = 5;
        while i < ev.len() && ev[i].slot == s && s <= t1 {
            let z = i;
            while i < ev.len() && (ev[i].slot, ev[i].idx) == (s, ev[z].idx) { i += 1; }
            let tx = &ev[z..i];
            let x = STx { slot: s, idx: ev[z].idx, fee: ev[z].fee, cr: tx.iter().filter(|e| e.kind == 0).map(|e| (e.mint, e.user, e.mayhem)).collect(),
                tr: tx.iter().filter(|e| e.kind != 0).map(|e| (T1 { mint: e.mint, user: e.user, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok, buy: e.kind == 1 }, None)).collect() };
            c.k.tx(x, at(s, ms)); ms = (ms + 1).min(200);
            c.k.tick(at(s, ms), s as u64);
        }
        c.k.tick(at(s, 210), s as u64);
    }
    c.pump();
    let (mut same, mut other) = (0, 0);
    for r in c.r.iter().filter(|r| r["ev"] == "sl1_arm" && r["slot"].as_u64().unwrap() <= t1 as u64 + 2) {
        assert!(r["young"] == true && r["agree"] == false && r["late"] == false && r["real"].is_null());
        let m = pk_b58(r["mint"].as_str().unwrap()).unwrap();
        match want.remove(&(m, r["slot"].as_u64().unwrap() as u32)) {
            Some((h, e)) if sl::id8(&pk_b58(r["y"]["holder"].as_str().unwrap()).unwrap()) == h && (r["y"]["ev"].as_f64().unwrap() - e as f64).abs() < 2e-9 => same += 1,
            _ => other += 1,
        }
    }
    let st = c.k.json();
    let p = &c.k.b.as_ref().unwrap().money;
    eprintln!("dip100 golden slice through the arm: {same} coin-slots armed as the export says, {other} otherwise, {} missing; {} would_fill records; paper {p:?}; {:.1} s for {} slots; us {}; forced {}", want.len(), c.n("sl1_would_fill"), wall.elapsed().as_secs_f64(), t1 - t0, st["us"], c.k.n.forced);
    assert!(same > 500 && other == 0 && want.is_empty());
    assert!(c.n("sl1_would_fill") > 0 && st["holes"] == 0 && st["arms"]["late"] == 0);
}

/// the field on the T2 / RA / BOTH arm records: the coin's newest scores; null when it has none; a busy table never waits
#[test]
fn dip100_sl1_field_on_arm_records() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, rx) = engine(&[]);
    p.rec(serde_json::json!({"ev": "presend_live_arm", "w": 1, "mint": b58(&w(0x71))}));
    assert!(recs(&rx)[0].get("sl1").is_none(), "off: no field");
    p.sl1_apply(parse(r#"{"sl1": "log"}"#), "t"); recs(&rx);
    p.sl1.sh.tab.lock().unwrap().insert(w(0x71), vec![Sc { slot: 900, y: 1e-4, n: 0.0, ya: false, na: false, hy: Some(w(3)), hn: None, bag: 5.0 }, Sc { slot: 901, y: 3e-4, n: 2e-4, ya: true, na: true, hy: Some(w(4)), hn: Some(w(4)), bag: 6.0 }]);
    p.sl1.sh.closed.store(899, Ordering::Relaxed);
    p.rec(serde_json::json!({"ev": "presend_live_arm", "w": 1, "mint": b58(&w(0x71))}));
    p.rec(serde_json::json!({"ev": "presend_live_arm", "kind": "rearm", "w": 2, "mint": b58(&w(0x72))}));
    p.rec(serde_json::json!({"ev": "presend_live_fill", "w": 1, "mint": b58(&w(0x71))}));
    let sh = p.sl1.sh.clone();
    let g = sh.tab.lock().unwrap();
    p.rec(serde_json::json!({"ev": "presend_live_arm", "w": 3, "mint": b58(&w(0x71))}));
    drop(g);
    let r = recs(&rx);
    assert_eq!(r[0]["sl1"], serde_json::json!({"closed": 899, "s": [[900, 1e-4, 0.0, false], [901, 3e-4, 2e-4, true]], "holder": b58(&w(4)), "holder2": b58(&w(4)), "bag": 6.0}));
    assert!(r[1].get("sl1").is_some_and(|x| x.is_null()) && r[2].get("sl1").is_none() && r[3]["sl1"] == "busy" && p.sl1.rec_busy == 1);
}

/// the real thread: no files = nothing scored, said once; its answer at the end; the try tap is on only while it runs
#[test]
fn dip100_sl1_real_thread() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, rx) = engine(&[]);
    p.sl1.no_threads = false;
    p.sl1_apply(parse(r#"{"sl1": "log", "sl1_model": "/nonexistent/m", "sl1_state": "/nonexistent/s"}"#), "t");
    assert!(p.sl1.tap.is_some() && arbx::feeds::try_tap_on());
    p.sl1_exec(700, &ExecInfo { index: 1, fee: 5_000, ok: true, trades: vec![trade(w(0x41), w(4), true, S, 1_000, 32 * S)], creates: vec![], mayhem: false });
    std::thread::sleep(Duration::from_millis(60));
    // dip103: its thread runs below the priority of the thread that started it, so it never takes the main loop's core
    let me = arbx::runtime::this_thread_nice();
    let low = std::fs::read_dir("/proc/self/task").unwrap().filter_map(|t| t.ok()).filter(|t| std::fs::read_to_string(t.path().join("comm")).is_ok_and(|c| c.trim() == "sl1-core"))
        .filter_map(|t| std::fs::read_to_string(t.path().join("stat")).ok()?.rsplit(") ").next()?.split(' ').nth(16)?.parse::<i32>().ok()).max();
    assert_eq!(low, Some((me + CORE_NICE).min(19)), "the scoring thread's priority");
    p.sl1_tick();
    assert!(!p.sl1.dead);
    let j = p.sl1_finish().unwrap();
    assert!(j["tx"] == 1 && j["err"]["model"].as_str().is_some() && j["mode"] == "log" && j.get("young").is_none(), "{j}");
    assert!(!arbx::feeds::try_tap_on());
    let r = recs(&rx);
    assert_eq!(r.iter().filter(|r| r["ev"] == "sl1_file" && r["ok"] == false && r["what"] == "model").count(), 1);
}

/// dip101 THE START KIT'S FILES ON THE SERVER: missing, another model, cut short, damaged, too old, from the future: each
/// time one loud line and one record, nothing scored, and the arm loads them by itself (within 30 s) once they are right. One half alone
/// (N89 missing) scores YOUNG but agrees on nothing. The model files are not in the repo: without them the test says so
#[test]
fn dip101_sl1_bad_start_files() {
    let dir = std::path::Path::new(MODEL_Y).parent().unwrap();
    if !std::path::Path::new(MODEL_Y).exists() { eprintln!("SKIPPED: no model files here"); return; }
    let (my, mn) = (MODEL_Y.to_string(), dir.join("n89_m49.sl1m").display().to_string());
    let d = std::env::temp_dir().join(format!("sl1files_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = |n: &str| d.join(n).display().to_string();
    // two small state files up to slot 1,000,000
    let mut w = sl::Wallets::new(1 << 10);
    for i in 1..50u64 { let g = w.id(i * 7_919); let mut a = [0f32; sl::WSN]; a[0] = i as f32; *w.mt(g) = sl::Ws::from_arr(&a); }
    seller_pre::save(&f("s"), &w, 1_000_000, 0, serde_json::json!({})).unwrap();
    let nn = sn::N89::new(None, { let mut x = sn::Wals::default(); let g = x.id(77); x.w[g as usize].sv = 1.0; x.w[g as usize].n = 3; x }, &[]);
    nn.save(&f("n"), 1_000_000, 0, serde_json::json!({})).unwrap();
    let cut = |from: &str, to: &str, how: fn(&mut Vec<u8>)| { let mut b = std::fs::read(f(from)).unwrap(); how(&mut b); std::fs::write(f(to), b).unwrap(); };
    cut("s", "s_short", |b| { b.truncate(b.len() / 2) }); cut("s", "s_bad", |b| { let i = b.len() - 40; b[i] ^= 1; }); cut("s", "s_empty", |b| b.clear());
    cut("n", "n_short", |b| { b.truncate(b.len() / 2) }); cut("n", "n_bad", |b| { let i = b.len() - 12; b[i] ^= 1; }); cut("n", "n_empty", |b| b.clear());
    std::fs::write(f("m_bad"), { let mut b = std::fs::read(&my).unwrap(); let i = b.len() - 9; b[i] ^= 1; b }).unwrap();
    let mut t = T0;
    let hours = |h: f64| (h / SLOT_H) as u32;
    let mut go = |m: &str, s: &str, m2: &str, s2: &str, clock: u32| -> (Vec<serde_json::Value>, Vec<String>, bool, bool) {
        let (tx, rx) = crossbeam_channel::unbounded();
        let k = Keys { model: m.into(), state: s.into(), model2: m2.into(), state2: s2.into(), ..Default::default() };
        let mut k = Ker::new(k, USER, tx, Arc::new(Sh::default()));
        k.clock = clock; t += 1;
        // three looks in the first 30 s: said once
        for i in 0..3 { k.files(t + i); } k.files(t + FILES_EVERY + 5);
        // it takes trades and time without its files
        k.tx(stx(clock, 1, w32(9), w32(2), true, 31 * S), t); k.tick(t + 60 * MS, clock as u64 + 3);
        let (mut r, mut l) = (Vec::new(), Vec::new());
        for o in rx.try_iter() { match o { POut::Rec(v) => if v["ev"] == "sl1_file" { r.push(v) }, POut::Line(x) => l.push(x) } }
        (r, l, k.b.is_some(), k.b.as_ref().is_some_and(|b| b.n.is_some()))
    };
    fn w32(k: u8) -> Pk { [k; 32] }
    let (s, n) = (f("s"), f("n"));
    let ok = go(&my, &s, &mn, &n, 1_000_000 + hours(12.0));
    assert!(ok.2 && ok.3 && ok.0.len() == 2 && ok.0.iter().all(|r| r["ok"] == true) && ok.0[0]["gap_h"].as_f64().unwrap() > 11.9, "{:?}", ok.0);
    let c = 1_000_000 + hours(2.0);
    for (name, m, s, m2, s2, clock, what, why) in [
        ("missing model", f("nothing"), s.clone(), mn.clone(), n.clone(), c, "model", "No such file"), ("another model", f("m_bad"), s.clone(), mn.clone(), n.clone(), c, "model", "sha256"),
        ("missing state", my.clone(), f("nothing"), mn.clone(), n.clone(), c, "state", "No such file"), ("short state", my.clone(), f("s_short"), mn.clone(), n.clone(), c, "state", "bytes"),
        ("damaged state", my.clone(), f("s_bad"), mn.clone(), n.clone(), c, "state", "damaged"), ("empty state", my.clone(), f("s_empty"), mn.clone(), n.clone(), c, "state", "s_empty"),
        ("state too old", my.clone(), s.clone(), mn.clone(), n.clone(), 1_000_000 + hours(24.2), "state", "24.2 h old (sl1_max_age_h 24)"), ("state of the future", my.clone(), s.clone(), mn.clone(), n.clone(), 999_000, "state", "ahead of the chain"),
        ("missing model 2", my.clone(), s.clone(), f("nothing"), n.clone(), c, "model2", "No such file"), ("the other model as model 2", my.clone(), s.clone(), my.clone(), n.clone(), c, "model2", ""),
        ("missing state 2", my.clone(), s.clone(), mn.clone(), f("nothing"), c, "state2", "No such file"), ("short state 2", my.clone(), s.clone(), mn.clone(), f("n_short"), c, "state2", "damaged"),
        ("damaged state 2", my.clone(), s.clone(), mn.clone(), f("n_bad"), c, "state2", "damaged"), ("empty state 2", my.clone(), s.clone(), mn.clone(), f("n_empty"), c, "state2", "SL1N"),
    ] {
        let (r, l, y, both) = go(&m, &s, &m2, &s2, clock);
        let bad: Vec<_> = r.iter().filter(|r| r["ok"] == false).collect();
        assert!(bad.len() == 1 && bad[0]["what"] == what && bad[0]["err"].as_str().unwrap().contains(why), "{name}: {r:?}");
        let two = what.ends_with('2');
        assert!(y == two && !both, "{name}: only the half that is right is there");
        let say: Vec<_> = l.iter().filter(|l| l.contains("NOT loaded")).collect();
        assert!(say.len() == 1 && say[0].contains(if two { "nothing agrees until it is there" } else { "nothing is scored until it is there" }), "{name}: {l:?}");
        eprintln!("  {name:28} -> {}", say[0].trim().replace(&d.display().to_string(), "<dir>").chars().take(170).collect::<String>());
    }
    // the chain's slot not known yet (the first moments of a run): it waits, says nothing, and loads with the first slot
    let (tx, rx) = crossbeam_channel::unbounded();
    let mut k = Ker::new(Keys { model: my.clone(), state: s.clone(), model2: mn.clone(), state2: n.clone(), ..Default::default() }, USER, tx, Arc::new(Sh::default()));
    k.tick(t, 0); assert!(k.b.is_none() && rx.try_recv().is_err());
    k.tick(t + 1, c as u64); assert!(k.b.as_ref().unwrap().n.is_some());
    // put right during the run: loaded at the next look, 30 s later at the latest
    let (tx, rx) = crossbeam_channel::unbounded();
    let mut k = Ker::new(Keys { model: my, state: f("late"), model2: mn, state2: n, ..Default::default() }, USER, tx, Arc::new(Sh::default()));
    k.clock = c; k.files(t);
    assert!(k.b.is_none());
    std::fs::copy(&s, f("late")).unwrap();
    k.files(t + FILES_EVERY - 1); assert!(k.b.is_none());
    k.files(t + FILES_EVERY); assert!(k.b.as_ref().unwrap().n.is_some() && k.errs.is_empty());
    assert_eq!(recs(&rx).iter().filter(|r| r["ok"] == true).count(), 2);
    let _ = std::fs::remove_dir_all(&d);
}
