// dip113 engine tests: MORE TRIES (ps116_more.rs): the keys, the numbers by the kind of leader through the real sender thread, who goes first, the extra lanes, the counts
use super::super::ps100_sl1::{ctl_parse as ctl1, Keys as K1};
use super::super::ps101_sl1live::{guard, Wn};
use super::super::ps111_keys::{ctl_parse as ctl2, Keys2};
use super::super::ps90_x::{self as x90, SL1, SL2, SW1};
use super::super::ps94_sp1::dip94_sp1_tests::{at, book, cfg_of, Th};
use super::*;
use arbx::seller_live::{Shot, Shots};
static ONE: Mutex<()> = Mutex::new(());
const CAP: u64 = 1_000_000_000;
const LANE: &str = "0slot-ps";
fn opened_here() { open(vec![LANE.into()]); assert_eq!(opened(), [LANE.to_string()]); }

#[test]
fn dip113_more_keys() {
    opened_here();
    let j = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
    assert_eq!(parse_by(&j(r#"{"bam": 14, "harmonic": 26, "jito": 26}"#)), Ok([14, 26, 26])); assert_eq!(parse_by(&j(r#"{"jito": 20}"#)), Ok([0, 0, 20]));
    for x in [r#"{}"#, r#"14"#, r#"{"bam": 0}"#, r#"{"bam": 27}"#, r#"{"bam": 8.5}"#, r#"{"firedancer": 8}"#, r#"[14, 26, 26]"#, r#""off""#] { assert!(parse_by(&j(x)).is_err(), "{x}"); }
    assert!(said_by(&[0; 3]) == "off" && said_by(&[8, 0, 20]) == j(r#"{"bam": 8, "jito": 20}"#));
    assert!(apart(&names_of("a-ps+b-ps"), ["c-ps", "d-ps"].into_iter()).is_ok() && apart(&names_of("a-ps+b-ps"), ["c-ps", "b-ps"].into_iter()).unwrap_err().contains("b-ps"));
    let open = names_of("glaive-ps+0slot-ps, 0slot-b+glaive-ps"); assert_eq!(open, ["0slot-b", "0slot-ps", "glaive-ps"]);
    assert_eq!(parse_lanes(&j(r#"["glaive-ps", "0slot-b"]"#), &open), Ok(0b101)); assert_eq!(parse_lanes(&j("[]"), &open), Ok(0));
    assert!(parse_lanes(&j(r#"["glaive-x"]"#), &open).unwrap_err().contains("was not opened at the start")); assert!(parse_lanes(&j(r#"["0slot-ps"]"#), &[]).unwrap_err().contains("none")); assert!(parse_lanes(&j(r#""0slot-ps""#), &open).is_err());
    // WITHOUT THE KEYS neither arm's state names them (every record of the switches stays dip112's)
    let (a, b) = (K1::default(), Keys2::default());
    assert!(!a.state().iter().any(|x| x.0.contains("tries_by") || x.0.contains("extra_lanes")) && !b.state().iter().any(|x| x.0.contains("tries_by") || x.0.contains("extra_lanes")));
    // SELLER
    let c = ctl1(br#"{"sl1": "log", "sl1_tries_by": {"harmonic": 20, "jito": 20}, "sl1_extra_lanes": ["0slot-ps"]}"#, &a, CAP).unwrap(); assert!(c.errs.is_empty(), "{:?}", c.errs); assert_eq!((c.k.l.by, c.k.l.xl), ([0, 20, 20], 1));
    assert!(c.k.state().iter().any(|x| x.0 == "sl1_tries_by" && x.1 == j(r#"{"harmonic": 20, "jito": 20}"#)) && c.k.state().iter().any(|x| x.0 == "sl1_extra_lanes" && x.1 == j(r#"["0slot-ps"]"#)));
    // a bad value: refused aloud, what is in force stays; the key gone: gone
    let d = ctl1(br#"{"sl1": "log", "sl1_tries_by": {"harmonic": 40}, "sl1_extra_lanes": ["glaive-ps"]}"#, &c.k, CAP).unwrap(); assert!(d.errs.len() == 2 && d.k.l.by == [0, 20, 20] && d.k.l.xl == 1, "{:?}", d.errs);
    let d = ctl1(br#"{"sl1": "log"}"#, &c.k, CAP).unwrap(); assert_eq!((d.k.l.by, d.k.l.xl), ([0; 3], 0));
    // SELLER2: a number above "sl2_max_tries" (20 without it) is refused, not cut
    let c = ctl2(br#"{"sl2": "log", "sl2_tries_by": {"bam": 14, "harmonic": 26, "jito": 26}}"#, &b, CAP).unwrap(); assert!(c.errs.len() == 1 && c.errs[0].1.contains("sl2_max_tries") && c.k.l.by == [0; 3], "{:?}", c.errs);
    let c = ctl2(br#"{"sl2": "log", "sl2_max_tries": 26, "sl2_tries_by": {"bam": 14, "harmonic": 26, "jito": 26}, "sl2_extra_lanes": ["0slot-ps"]}"#, &b, CAP).unwrap(); assert!(c.errs.is_empty() && c.k.l.by == [14, 26, 26] && c.k.l.xl == 1, "{:?}", c.errs);
    let d = ctl2(br#"{"sl2": "log", "sl2_max_tries": 20, "sl2_tries_by": {"harmonic": 21}}"#, &c.k, CAP).unwrap(); assert!(d.errs.len() == 1 && d.k.l.by == [0; 3], "what was in force does not fit either");
    let d = ctl2(br#"{"sl2": "log", "sl2_max_tries": 26, "sl2_tries_by": {"harmonic": 27}}"#, &c.k, CAP).unwrap(); assert!(d.errs.len() == 1 && d.k.l.by == [14, 26, 26]);
}

/// NOZOMI NEVER CARRIES AN EXTRA TRY (28 Dec): refused by the start option and by both keys, under any name, by its kind and by its host, with the reason; no other provider but 0slot and glaive either
#[test]
fn dip113_more_never_nozomi() {
    use arbx::config::SendKind as K; let why = |r: std::result::Result<(), String>| { let e = r.unwrap_err(); assert!(e.contains("nozomi must not carry extra tries") && e.contains("carries our sales"), "{e}"); };
    for n in ["nozomi", "nozomi-ps", "Nozomi-2", "my-nozomi"] { why(may(n, None)); why(asked(&format!("0slot-ps+{n}")).map(|_| ())); }
    // an entry that is called something else is known by what it is
    why(may("0slot-ps", Some((K::Nozomi, "127.0.0.1")))); why(may("glaive-ps", Some((K::Glaive, "fra2.nozomi.temporal.xyz"))));
    assert!(may("0slot-ps", Some((K::ZeroSlot, "h"))).is_ok() && may("glaive-ps", Some((K::Glaive, "h"))).is_ok() && may("0slot", None).is_ok()); assert_eq!(asked("glaive-ps+0slot-ps"), Ok(vec!["0slot-ps".into(), "glaive-ps".into()]));
    for n in ["soyas-ps", "bolt-ps", "astralane-ps", "0slots", "glaivex-ps"] { assert!(asked(n).unwrap_err().contains("only 0slot and glaive"), "{n}"); } assert!(may("0slot-ps", Some((K::Iris, "h"))).unwrap_err().contains("only 0slot and glaive")); assert!(asked("").is_err());
    // the control file: refused aloud with the reason, nothing is taken, even if a list of open lanes held it
    let j = serde_json::json!(["nozomi-ps"]); why(parse_lanes(&j, &["nozomi-ps".to_string()]).map(|_| ()));
    let c = ctl2(br#"{"sl2": "log", "sl2_extra_lanes": ["nozomi-ps"]}"#, &Keys2::default(), CAP).unwrap(); assert!(c.errs.len() == 1 && c.errs[0].1.contains("nozomi must not") && c.k.l.xl == 0, "{:?}", c.errs);
    let c = ctl1(br#"{"sl1": "log", "sl1_extra_lanes": ["nozomi-ps"]}"#, &K1::default(), CAP).unwrap(); assert!(c.errs.len() == 1 && c.errs[0].1.contains("nozomi must not") && c.k.l.xl == 0, "{:?}", c.errs);
}

#[test]
fn dip113_more_counts() {
    let m = More::default(); assert!(!m.is_on() && m.json().is_none() && !m.extra(26) && m.seller(5, Some(13), true) == Some(13) && m.seller(5, None, true).is_none());
    m.set([14, 26, 0], 8, 0); assert!(m.is_on() && !m.extra(8) && m.extra(9)); assert_eq!((m.of_class("bam"), m.of_class("harmonic"), m.of_class("jito"), m.of_class("fd"), m.of_class("unknown")), (Some(14), Some(26), None, None, None));
    let sig = |k: u8| [k; 64];
    m.signed(100, &sig(1), false, false); m.signed(100, &sig(2), true, false); m.signed(100, &sig(3), true, true); m.note_due(); m.note_due(); m.note_due(); m.leave("sl2_reserve_lane");
    m.failed(&sig(1), 5_020); m.failed(&sig(2), 7_000); m.failed(&sig(9), 1);
    let j = m.json().unwrap(); assert_eq!((j["extra_due"].as_u64(), j["extra_sent"].as_u64(), j["extra_on_own_lanes"].as_u64(), j["usual_sent"].as_u64()), (Some(3), Some(2), Some(1), Some(1)));
    assert_eq!((j["extra_left_out"]["sl2_reserve_lane"].as_u64(), j["failed"]["usual"].as_u64(), j["failed"]["extra"].as_u64(), j["failed"]["extra_fees"].as_f64()), (Some(1), Some(2), Some(1), Some(0.000007)));
    // half of a lane's own limit stays free
    assert_eq!([None, Some((39, 39)), Some((20, 39)), Some((19, 39)), Some((11, 20)), Some((10, 20)), Some((3, 5)), Some((2, 5)), Some((0, 1)), Some((1, 1))].map(|r| half(r).is_ok()), [true, true, true, false, true, false, true, false, false, true]);
    // the words of the "LIVE" line
    assert_eq!((words(&[0; 3], 0), words(&[14, 26, 0], 0)), (String::new(), " (BUT 14 on bam, 26 on harmonic)".into())); opened_here();
    assert_eq!((words(&[0; 3], 1), words(&[8, 20, 20], 1)), (format!(" (the ones beyond the usual number on {LANE} too)"), format!(" (BUT 8 on bam, 20 on harmonic, 20 on jito; the ones beyond the usual number on {LANE} too)")));
    // the keys go: nothing is extra any more, what was counted is still told
    m.set([0; 3], 8, 0); assert!(!m.is_on() && !m.extra(20) && m.json().is_some());
}

/// one window of `arm`, its coin-slot for `s`; until its tries stop -> its tries
fn go(th: &mut Th, id: u64, arm: usize, s: u64) -> Vec<serde_json::Value> { go_mid(th, id, arm, s, None) }
/// (the map of the windows is the process': a number no test beside this one gives)
const ID: u64 = 113_000_000;
/// ... `mid`: this window comes up 100 ms after the first tries
fn go_mid(th: &mut Th, id: u64, arm: usize, s: u64, mid: Option<SWin>) -> Vec<serde_json::Value> {
    let id = ID + id; let sh = th.sh(); th.recs.clear();
    let mut w = th.win(id, arm as u8 + 2, s - 1, true); w.spend = 490_000_000;
    let x = Arc::new(Wn { shots: Shots::default(), g: guard(ps84_guardcfg::program(), None), out: AtomicU64::new(0) });
    match arm { SL1 => &sh.f47.sl1, SL2 => &sh.f47.sl2, _ => &sh.f47.sw1 }.put(id, x.clone());
    assert!(x.shots.put(Shot { slot: s, min_out: 7_000_000_000, acct: [0xA2; 32], b: 25_050_000_000_001, lim: 3.1e-8, t0: arbx::fast::mono_ns() + 5_000_000, gap: 26_000_000, n: 8, sent: 0, stop: None, dl: 0 }));
    sh.slot.store(s - 1, Ordering::Relaxed); th.push(w); match mid { None => th.run(260), Some(m) => { th.run(105); th.push(m); th.run(155); } }
    x.shots.close(); sh.wins.lock().unwrap().retain(|q| q.id != id); th.run(3); x90::del(id); th.tries(id)
}
fn left(m: &More) -> u64 { m.left.lock().unwrap().values().sum() }

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip113_more_through_the_real_sender() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _g = (crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner()), ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()));
    opened_here();
    // nobody else empties the map of the windows while the sender runs over it (a window without its entry counts as T2's: the arm would give way to itself)
    struct Held; impl Drop for Held { fn drop(&mut self) { *x90::HOLD.lock().unwrap_or_else(|e| e.into_inner()) = None; } }
    *x90::HOLD.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::thread::current().id()); let _h = Held;
    const Z: u64 = 9_700_000; book(Z);
    let wide = || { let mut c = cfg_of(&[]); c.path_max_per_sec = 400; c.max_per_sec = 1200; c };
    let what = |v: &[serde_json::Value]| v.iter().map(|r| (r["sig"].to_string(), r["path"].to_string(), r["cu_price"].to_string())).collect::<Vec<_>>();
    // ---- WITHOUT THE KEYS: 8 tries, no word of this part in a record
    let mut th = Th::new(wide(), [None; 3]).await;
    let base = go(&mut th, 31, SL2, at(Z, 1, 10)); let base1 = go(&mut th, 32, SL1, at(Z, 1, 12));
    assert!(base.len() == 8 && base1.len() == 8, "{} {} {:?} {:?}", base.len(), base1.len(), th.sh().f47.sl2.skips.lock().unwrap(), th.sh().f47.sl1.skips.lock().unwrap());
    assert!(base.iter().chain(&base1).all(|r| r["sl2"].get("extra").is_none() && r["sl1"].get("extra").is_none() && r["path"] != LANE)); th.end();
    // ---- SELLER2 14 / 26 / 26 by the leader of the slot the tries are FOR; another kind: its own 8. SELLER and SWEEP: as before
    let mut th = Th::new(wide(), [None; 3]).await; let sh = th.sh(); sh.f47.sw2.max_tries.store(26, Ordering::Relaxed); sh.f47.sw2.give_way.store(GW_TRUE, Ordering::Relaxed); sh.f47.more2.set([14, 26, 26], 8, 0);
    let again = go(&mut th, 31, SL2, at(Z, 1, 10));
    let n: Vec<usize> = [(0, 14), (1, 26), (2, 26), (3, 8), (4, 8)].iter().map(|(c, want)| { let v = go(&mut th, 40 + *c as u64, SL2, at(Z, *c, 20)); if *c != 3 { assert_eq!(v.len(), *want, "{:?}", sh.f47.sl2.skips.lock().unwrap()); } v.len() }).collect();
    assert_eq!((n[0], n[1], n[2], n[4]), (14, 26, 26, 8));
    assert!(again.len() == 26 && again[7]["sl2"]["extra"] == false && again[8]["sl2"]["extra"] == true && again[25]["sl2"]["of"] == 26, "{}", again[8]);
    assert_eq!(what(&again)[..1], what(&base)[..1], "the first try is the same transaction on the same lane");
    let v = go(&mut th, 50, SL1, at(Z, 1, 30)); assert!(v.len() == 8 && v[0]["sl1"].get("extra").is_none()); let v = go(&mut th, 51, SW1, at(Z, 1, 32)); assert_eq!(v.len(), 8);
    let j = sh.f47.more2.json().unwrap(); assert_eq!((j["extra_due"].as_u64(), j["extra_sent"].as_u64(), j["extra_on_own_lanes"].as_u64()), (Some(18 + 6 + 18 + 18), Some(60), Some(0)), "{j}");
    th.end();
    // ---- SELLER by its own key; T2's window is there: 8, and the ones that were on their way are left out and counted
    let mut th = Th::new(wide(), [None; 3]).await; let sh = th.sh(); sh.f47.more1.set([8, 20, 20], 8, 0);
    assert_eq!(go(&mut th, 60, SL1, at(Z, 1, 40)).len(), 20); assert_eq!(go(&mut th, 61, SL1, at(Z, 0, 40)).len(), 8);
    let mut t2 = th.win(ID + 62, 0, at(Z, 1, 41), true); t2.en_slot = at(Z, 1, 60); t2.pace = pl::Pace::new(arbx::fast::mono_ns() + 60_000_000_000, 6, 230_000_000); th.push(t2);
    assert_eq!(go(&mut th, 63, SL1, at(Z, 1, 44)).len(), 8, "T2 / RA / BOTH first"); sh.wins.lock().unwrap().clear();
    assert_eq!(sh.f47.more1.gave.load(Ordering::Relaxed), 1);
    // ... and one that comes up while the tries go out: the ones over 8 that are still due are left out, by name, for SELLER and SELLER2; SELLER2's own usual ones go on
    sh.f47.sw2.max_tries.store(26, Ordering::Relaxed); sh.f47.sw2.give_way.store(GW_TRUE, Ordering::Relaxed); sh.f47.more2.set([14, 26, 26], 8, 0);
    for (k, arm, m) in [(64, SL1, &sh.f47.more1), (66, SL2, &sh.f47.more2)] {
        let mut t2 = th.win(ID + k, 0, at(Z, 1, 41), true); t2.en_slot = at(Z, 1, 60); t2.pace = pl::Pace::new(arbx::fast::mono_ns() + 60_000_000_000, 6, 230_000_000);
        let (d0, s0, l0) = (m.due.load(Ordering::Relaxed), m.sent.load(Ordering::Relaxed), left(m)); let v = go_mid(&mut th, k + 1, arm, at(Z, 1, 46 + k - 64), Some(t2)); sh.wins.lock().unwrap().clear();
        let (d, s, l) = (m.due.load(Ordering::Relaxed) - d0, m.sent.load(Ordering::Relaxed) - s0, left(m) - l0);
        assert!((8..=20).contains(&v.len()) && v.iter().filter(|r| r[["sl1", "sl2"][(arm == SL2) as usize]]["extra"] == false).count() == 8, "{} {:?}", v.len(), m.json());
        assert!(l > 0 && d == s + l && m.left.lock().unwrap().get("gave_way").copied() == Some(l), "{d} {s} {l} {:?}", m.json());
    }
    // the rule itself: such a window, a number named for this leader, more than 8 in the slot, and this try over them
    let m = &sh.f47.more1; let s = at(Z, 1, 48); assert!(m.cut(s, 9, 20, true) && !m.cut(s, 9, 20, false) && !m.cut(s, 8, 20, true) && !m.cut(s, 9, 8, true) && !m.cut(at(Z, 3, 48), 9, 20, true)); th.end();
    // ---- THE EXTRA LANES: the usual lanes have little room. Without the key the extra tries are left out and counted; with it they take their own lane; a usual try never does
    let lim = [Some(5), Some(5), Some(5)];
    let mut th = Th::new(wide(), lim).await; let sh = th.sh(); sh.f47.sw2.max_tries.store(26, Ordering::Relaxed); sh.f47.more2.set([14, 26, 26], 8, 0);
    let a = go(&mut th, 70, SL2, at(Z, 1, 50)); let m = &sh.f47.more2;
    assert!(a.len() < 26 && a.iter().all(|r| r["path"] != LANE) && left(m) > 0, "{} {:?}", a.len(), m.json()); assert_eq!(m.due.load(Ordering::Relaxed), m.sent.load(Ordering::Relaxed) + left(m), "every extra try is sent or counted");
    assert!(a.iter().filter(|r| r["sl2"]["extra"] == false).count() == 8 && m.left.lock().unwrap().contains_key("extra_keeps_half"), "{} {:?}", a.len(), m.json());
    let mut on = std::collections::HashMap::new(); for r in &a { let n = on.entry(r["path"].to_string()).or_insert(0); assert!(r["sl2"]["extra"] == false || *n <= 2, "half of the lane's 5 a second stays for the others: {r}"); *n += 1; } th.end();
    let mut th = Th::new(wide(), lim).await; let sh = th.sh(); sh.f47.sw2.max_tries.store(26, Ordering::Relaxed); sh.f47.more2.set([14, 26, 26], 8, 1);
    let b = go(&mut th, 71, SL2, at(Z, 1, 54)); let m = &sh.f47.more2; let own: Vec<_> = b.iter().filter(|r| r["path"] == LANE).collect();
    assert!(b.len() > a.len() && !own.is_empty() && own.iter().all(|r| r["sl2"]["extra"] == true && r["sl2"]["own_lane"] == true && r["path_orig"].is_string()), "{} {} {:?}", a.len(), b.len(), m.json());
    assert_eq!(m.own_lane.load(Ordering::Relaxed) as usize, own.len()); assert!(b.iter().filter(|r| r["sl2"]["extra"] == false).all(|r| r["path"] != LANE));
    // the key names another lane than the one that is there / the lane is switched off for the run: it takes nothing
    sh.f47.more2.set([14, 26, 26], 8, 2); let v = go(&mut th, 72, SL2, at(Z, 1, 58)); assert!(!v.is_empty() && v.iter().all(|r| r["path"] != LANE), "not named");
    let nm = ps62g::names_of(&ps62g::routes_of(&th.cfg.routes)); assert!(!nm.contains(&LANE.to_string())); th.end();
    // THE USUAL TRIES NEVER GO THERE: one try a second on each usual lane, 8 usual tries: what finds no room is left out as ever
    let mut th = Th::new(wide(), [Some(1); 3]).await; let sh = th.sh(); sh.f47.sw2.max_tries.store(26, Ordering::Relaxed); sh.f47.more2.set([14, 26, 26], 8, 1);
    let v = go(&mut th, 73, SL2, at(Z, 1, 62)); let own: Vec<_> = v.iter().filter(|r| r["path"] == LANE).collect();
    assert!(v.iter().filter(|r| r["sl2"]["extra"] == false).count() < 8 && !own.is_empty() && own.iter().all(|r| r["sl2"]["extra"] == true), "{} {}", v.len(), own.len()); th.end();
    // THE RUN'S RESERVE holds on the extra lanes too: half of what the run may send at once stays free
    let mut c = wide(); c.max_per_sec = 24;
    let mut th = Th::new(c, [Some(1); 3]).await; let sh = th.sh(); sh.f47.sw2.max_tries.store(26, Ordering::Relaxed); sh.f47.more2.set([14, 26, 26], 8, 1);
    let v = go(&mut th, 74, SL2, at(Z, 1, 66)); let m = &sh.f47.more2; assert!(v.len() < 14 && m.left.lock().unwrap().keys().all(|k| k.contains("reserve")) && left(m) > 0, "{} {:?}", v.len(), m.json()); th.end();
    lat::test_book(0, None);
}
