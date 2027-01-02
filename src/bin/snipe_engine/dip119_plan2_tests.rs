// dip119 engine tests: SELLER 3's SENDING PLAN 2 (ps125_sl3plan2.rs). The tools are dip114's (dip114_sl3live_tests.rs: the main loop with a played wallet, the real sender thread on dry lanes), copied where they are private there
use super::super::ps101_sl1live::{guard, send_pass, Job, Wn};
use super::super::ps111_keys::Fl;
use super::super::ps111_sl2::{ctl_parse as ctl2, Keys2};
use super::super::ps118_sl3::{Yes3, P3};
use super::super::ps119_sl3live::TEST_OPEN;
use super::super::ps55_mh1::M3;
use super::super::ps90_x::{self as x90, MK2, SL1, SL2, SL3, SW1};
use super::super::ps93_both::dip93_both_tests::{pct, Ctx, Tk};
use super::super::ps94_sp1::{self as p94, dip94_sp1_tests as t94};
use super::*;
use arbx::feeds::TokBal;
use arbx::seller_live::{Shot, Shots};
use arbx::sendplan as sp;
use std::collections::BTreeMap;

const S: u64 = 1_000_000_000;
const H: Pk = [0xA1u8; 32];
const HA: Pk = [0xA2u8; 32];
const ID3: u8 = SL3 as u8 + 2;
const FLAGS: [&str; 7] = ["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3", "--presend-live-tbal", "on", "--presend-live-fam-log"];
const LIM: &str = r#""sl2": "log", "sl3_size_cap": 0.98, "sl3_fee_cap": 0.3, "sl3_loss_cap": 3.0, "sl3_buys_day": 60"#;
/// leaders with keys as a real book has them (the first two begin with the same 8 letters)
const LA: &str = "DRpbCBMxVnDK7maPM5tGv6MvB3v1sRMC86PZ8okm21hy";
const LB: &str = "DRpbCBMxZZZK7maPM5tGv6MvB3v1sRMC86PZ8okm21hz";
const LC: &str = "HEL1USMZKAL2odpNBj2oCjffnFGaYwmbGmyewGv1e2TU";
const LD: &str = "7jtWrBujVnDK7maPM5tGv6MvB3v1sRMC86PZ8okm21hy";
const LE: &str = "E8fRwe9kVnDK7maPM5tGv6MvB3v1sRMC86PZ8okm21hy";
const LF: &str = "AgasPtDaFpC1b9Zuj2xG5CzppnnySEE6F59Yk9KszXzZ";

fn tmp(tag: &str) -> String { std::env::temp_dir().join(format!("dip119_{}_{tag}", std::process::id())).display().to_string() }
fn locks() -> (std::sync::MutexGuard<'static, ()>, std::sync::MutexGuard<'static, ()>) { (crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner()), ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner())) }
fn keys(j: &str) -> (K2, Vec<String>) { let c = ctl2(format!("{{{j}}}").as_bytes(), &Keys2::default(), S).unwrap(); (c.k.s3.p2.clone(), c.errs.into_iter().map(|e| e.0).collect()) }
fn table_text(rows: &str) -> String { format!("# a test\n# name=t119\n# gap_ms=17\n# centre=0.52\n# slot=1\nleader,kind,slots,start_1st,start_2nd,start_3rd,start_4th\n{rows}") }
fn tab(rows: &str) -> Table { parse_table(table_text(rows).as_bytes(), "ab12cd34ef").unwrap() }

/// THE KEYS: none = nothing of this part; each one alone; refused words; what the state says can be read back
#[test]
fn dip119_keys_absent_is_off_and_each_has_its_own() {
    let (k, e) = keys(r#""sl3_mode": "log", "sl2": "log""#); assert!(k == K2::default() && !k.any() && e.is_empty() && k.state().is_empty() && k.words().is_empty(), "{k:?} {e:?}");
    let sha = "ab".repeat(32);
    for (j, f) in [(r#""sl3_start": "odd""#.to_string(), Box::new(|k: &K2| k.start == W::Odd) as Box<dyn Fn(&K2) -> bool>), (r#""sl3_plan_bam": "on""#.into(), Box::new(|k: &K2| k.bam == W::On)), (r#""sl3_plan_harmonic": "odd""#.into(), Box::new(|k: &K2| k.harm == W::Odd)), (r#""sl3_all13": "on""#.into(), Box::new(|k: &K2| k.all13 == W::On)),
        (format!(r#""sl3_start_table": "/x/t.csv", "sl3_start_table_sha256": "{sha}""#), Box::new(|k: &K2| k.table == Fl { path: Some("/x/t.csv".into()), sha: Some("ab".repeat(32)) })), (r#""sl3_start_min_slots": 20, "sl3_start_age_h": 48"#.into(), Box::new(|k: &K2| k.min_slots == Some(20) && k.age_h == Some(48.0)))] {
        let (k, e) = keys(&j); assert!(f(&k) && e.is_empty() && k.any(), "{j}: {k:?} {e:?}");
        // every other part stays off, and the state's words are taken again as they stand
        let n = [k.start != W::Off, k.bam != W::Off, k.harm != W::Off, k.all13 != W::Off].iter().filter(|x| **x).count(); assert!(n <= 1, "{j}");
        let back: String = k.state().iter().map(|(a, b)| format!("\"{a}\": {b}")).collect::<Vec<_>>().join(", "); assert_eq!(keys(&back).0, k, "{back}");
    }
    for bad in [r#""sl3_start": "live""#, r#""sl3_start": true"#, r#""sl3_all13": "even""#, r#""sl3_plan_bam": 1"#, r#""sl3_plan_harmonic": "all""#, r#""sl3_start_min_slots": 0"#, r#""sl3_start_min_slots": "20""#, r#""sl3_start_age_h": 0"#, r#""sl3_start_table_sha256": "abc""#, r#""sl3_start_table": """#, r#""sl3_plan_jito": "on""#, r#""sl3_all14": "on""#] {
        let (k, e) = keys(bad); assert!(k == K2::default() && e.len() == 1, "{bad}: {k:?} {e:?}");
    }
    assert!(W::Odd.of(7) && !W::Odd.of(8) && W::On.of(8) && !W::Off.of(7));
    let w = keys(r#""sl3_start": "odd", "sl3_all13": "on", "sl3_start_min_slots": 20, "sl3_start_age_h": 48"#).0.words(); assert!(w.contains("ODD windows") && w.contains("ALL windows") && w.contains("20 slots") && w.contains("48 h"), "{w}");
}

/// THE TABLE FILE: what it must say; rows two leaders could mean are not used; a short row and the engine's book
#[test]
fn dip119_table_file_and_whose_row_it_is() {
    let t = tab(&format!("{LC},Jito,414,208,60,166,164\nDRpbCBMx,BAM,159,147,18,80,-84\n7jtWrBuj,Harmonic,5,159,100,148,151\n"));
    assert_eq!((t.name.as_str(), t.gap_ms, t.centre, t.slot, t.rows.len(), t.refused.len(), t.tag().as_str()), ("t119", 17.0, 0.52, 1, 3, 0, "t119@ab12cd34"));
    assert_eq!(t.rows[1], Row { leader: "DRpbCBMx".into(), kind: 0, slots: 159, ms: [147, 18, 80, -84] });
    let (one, two, none) = (|_: &str| 1usize, |_: &str| 2usize, |_: &str| 0usize);
    // the full key: his row, whatever the book says of its letters; a short row: only while ONE leader of the book begins so
    assert_eq!(t.row_of(LC, &two).map(|r| r.slots), Ok(414));
    assert_eq!(t.row_of(LA, &one).map(|r| r.slots), Ok(159)); assert_eq!(t.row_of(LA, &two).err(), Some("ambiguous")); assert_eq!(t.row_of(LA, &none).err(), Some("ambiguous"), "a leader the book does not hold is no one leader");
    assert_eq!(t.row_of(LE, &one).err(), Some("unknown_leader")); assert_eq!(t.row_of("DRpbCBM", &one).err(), Some("unknown_leader"), "fewer letters than the row has");
    // two rows for one leader: both out, the others stay
    let t = tab(&format!("DRpbCBMx,BAM,159,147,18,80,84\n{LA},BAM,20,1,2,3,4\n{LC},Jito,414,208,60,166,164\n{LC},Jito,2,1,1,1,1\n7jtWrBuj,Harmonic,5,159,100,148,151\n"));
    assert_eq!((t.rows.len(), t.refused.len()), (1, 4), "{:?}", t.refused); assert!(t.refused.iter().all(|r| r.1 == "two_rows") && t.row_of(LA, &one).is_err() && t.row_of(LC, &one).is_err() && t.row_of(LD, &one).is_ok());
    // (the file's reader lets no two such rows through; a table that held them all the same answers "ambiguous" for that leader)
    let two = Table { rows: vec![Row { leader: "DRpbCBMx".into(), kind: 0, slots: 9, ms: [1; 4] }, Row { leader: LA.into(), kind: 0, slots: 9, ms: [2; 4] }], ..Table::default() }; assert_eq!(two.row_of(LA, &one).err(), Some("ambiguous")); assert_eq!(two.row_of(LB, &one).map(|r| r.ms[0]), Ok(1));
    // the whole file refused
    let p = |s: &str| parse_table(s.as_bytes(), "00").err().unwrap_or_default();
    assert!(p("leader,kind,slots,start_1st,start_2nd,start_3rd,start_4th\nDRpbCBMx,BAM,1,1,1,1,1\n").contains("head"), "no head");
    assert!(p(&table_text("").replace("# slot=1\n", "")).contains("slot"));
    assert!(p(&table_text("").replace("# gap_ms=17\n", "")).contains("head"));
    assert!(p(&table_text("").replace("leader,kind", "leader,client")).contains("columns"));
    for (row, why) in [("DRpbCBM,BAM,1,1,1,1,1", "no leader key"), ("DRpbCBM0,BAM,1,1,1,1,1", "no leader key"), ("DRpbCBMx,Bam,1,1,1,1,1", "kind"), ("DRpbCBMx,BAM,0,1,1,1,1", "slots"), ("DRpbCBMx,BAM,1,1,1,1,1001", "start"), ("DRpbCBMx,BAM,1,1,1,1,1.5", "start"), ("DRpbCBMx,BAM,1,1,1,1", "columns"), ("DRpbCBMx,BAM,1,1,1,1,1,1", "columns")] { let e = p(&table_text(&format!("{row}\n"))); assert!(e.contains(why), "{row}: {e}"); }
    assert!(parse_table(&[0xff, 0xfe], "00").is_err());
    assert_eq!([kind_of("AgaveBam"), kind_of("FireBAM"), kind_of("HarmonicAgave"), kind_of("HarmonicFiredancer"), kind_of("JitoLabs"), kind_of("Firedancer"), kind_of("Agave"), kind_of("")], [0, 0, 1, 1, 2, 3, 3, 3]);
}

/// PART 1, THE RULE: the table's start only when everything fits, else today's, each with its reason; the place in the turn; never before the pick is ready
#[test]
fn dip119_start_by_leader_and_turn_or_todays() {
    let t = tab(&format!("{LC},Jito,414,208,60,166,164\nDRpbCBMx,BAM,159,147,18,80,-84\n7jtWrBuj,Harmonic,5,159,100,148,151\n"));
    let one = |_: &str| 1usize; let l = |k: &str, c: &str| Some((k.to_string(), c.to_string()));
    let go = |mode: W, tab: Option<(&Table, u32, bool)>, w: u64, slot: u64, lead: Option<(String, String)>| start_of(mode, tab, w, slot, lead, &one, 160);
    // every place of the turn, by the slot's number
    for (slot, ms, turn) in [(8000u64, 147i64, 1u8), (8001, 18, 2), (8002, 80, 3), (8003, -84, 4), (8004, 147, 1)] { let s = go(W::On, Some((&t, 20, true)), 7, slot, l(LA, "AgaveBam")); assert_eq!((s.table, s.why, s.ms, s.turn, s.leader.as_str()), (true, "table", ms, turn, "DRpbCBMx"), "slot {slot}"); }
    assert_eq!(go(W::On, Some((&t, 20, true)), 8, 8001, l(LC, "JitoLabs")).ms, 60);
    // today's start, and why
    let no = |s: St, why: &str| { assert_eq!((s.table, s.why, s.ms), (false, why, 160), "{s:?}"); s };
    no(go(W::Off, Some((&t, 20, true)), 7, 8001, l(LA, "AgaveBam")), "off");
    no(go(W::Odd, Some((&t, 20, true)), 8, 8001, l(LA, "AgaveBam")), "even_window"); assert!(go(W::Odd, Some((&t, 20, true)), 9, 8001, l(LA, "AgaveBam")).table);
    no(go(W::On, None, 7, 8001, l(LA, "AgaveBam")), "no_table");
    no(go(W::On, Some((&t, 20, false)), 7, 8001, l(LA, "AgaveBam")), "old_table");
    let s = no(go(W::On, Some((&t, 20, true)), 7, 8001, None), "no_leader"); assert_eq!((s.turn, s.leader.as_str()), (0, ""));
    let s = no(go(W::On, Some((&t, 20, true)), 7, 8002, l(LE, "JitoLabs")), "unknown_leader"); assert_eq!((s.turn, s.leader.as_str()), (3, "E8fRwe9k"), "the leader and the place are said all the same");
    no(start_of(W::On, Some((&t, 20, true)), 7, 8001, l(LA, "AgaveBam"), &|_: &str| 2usize, 160), "ambiguous");
    no(go(W::On, Some((&t, 20, true)), 7, 8001, l(LD, "HarmonicAgave")), "few_slots"); assert!(go(W::On, Some((&t, 5, true)), 7, 8001, l(LD, "HarmonicAgave")).table, "the least number is the key's");
    no(go(W::On, Some((&t, 160, true)), 7, 8001, l(LA, "AgaveBam")), "few_slots"); assert!(go(W::On, Some((&t, 159, true)), 7, 8001, l(LA, "AgaveBam")).table);
    no(go(W::On, Some((&t, 20, true)), 7, 8001, l(LA, "JitoLabs")), "other_kind"); no(go(W::On, Some((&t, 20, true)), 7, 8001, l(LC, "AgaveBam")), "other_kind");
    // THE TIME: the table's ms into the slot before; over already: at once, and how far it was moved; today's start is never moved
    let (base, now) = (50_000_000_000u64, 50_100_000_000u64); let today = base + 160_000_000;
    let mut s = go(W::On, Some((&t, 20, true)), 7, 8000, l(LA, "AgaveBam")); assert_eq!((t0_of(&mut s, base, today, now), s.moved), (base + 147_000_000, 0.0));
    let mut s = go(W::On, Some((&t, 20, true)), 7, 8001, l(LA, "AgaveBam")); assert_eq!((t0_of(&mut s, base, today, now), s.moved), (now, 82.0), "18 ms was 82 ms ago");
    let mut s = go(W::On, Some((&t, 20, true)), 7, 8003, l(LA, "AgaveBam")); assert_eq!((t0_of(&mut s, base, today, now), s.moved), (now, 184.0), "a start before the slot before began");
    let mut s = go(W::On, Some((&t, 20, true)), 7, 8003, l(LA, "AgaveBam")); assert_eq!(t0_of(&mut s, 10_000_000, 170_000_000, 0), 0, "never under zero");
    let mut s = go(W::On, None, 7, 8001, l(LA, "AgaveBam")); assert_eq!((t0_of(&mut s, base, today, now + S), s.moved), (today, 0.0), "today's start stays where it is, late or not");
}

/// PARTS 2 AND 3, THE FILE: the arm "sl3" is known, holds "bam" and "harmonic" only, no number of tries of its own, no Nozomi or Helius lane; the order the plan's own rule gives the prices and the tips
#[test]
fn dip119_the_plan_files_own_arm() {
    let lanes = t94::names(); let sha = |b: &str| sp::sha256_hex(b.as_bytes());
    let of = |arm: &str| format!(r#"{{"name": "p119", "arms": {{"sl1": {{"when": "all", "bam": {{"prices": [{{"cu_price": 70000, "n": 13}}]}}}}, {arm}}}}}"#);
    let ok = of(r#""sl3": {"when": "all", "bam": {"prices": [{"cu_price": 50000, "n": 1}, {"cu_price": 1000, "n": 2}]}, "harmonic": {"prices": [{"cu_price": 1000, "n": 4}], "jito_tip": [{"lamports": 0, "tries": 1}, {"lamports": 6000, "tries": 1}, {"lamports": 50000, "tries": 1}, {"lamports": 250000, "tries": 1}]}}"#);
    let (p, _) = p94::plan_of(ok.as_bytes(), &sha(&ok), &lanes).unwrap(); let a = p.arm(ARM).unwrap();
    // the plan's own spreading rule: the step with more tries goes first, so 50,000 / 1,000 / 1,000 written is SENT as 1,000 / 50,000 / 1,000 ..; the tips in the order written
    let b = a.cells[0].as_ref().unwrap(); assert_eq!((0..13).map(|i| b.price(i, true).unwrap().1).collect::<Vec<_>>(), [1000, 50000, 1000, 1000, 50000, 1000, 1000, 50000, 1000, 1000, 50000, 1000, 1000]);
    let h = a.cells[1].as_ref().unwrap(); assert_eq!((0..13).map(|i| { let s = h.step(i, true).unwrap(); (s.1.unwrap(), s.2) }).collect::<Vec<_>>(), [0, 6000, 50000, 250000, 0, 6000, 50000, 250000, 0, 6000, 50000, 250000, 0].map(|t| (1000u64, t as u64)).to_vec());
    // 50,000 first needs three prices that differ (a price may not stand there twice)
    let x = of(r#""sl3": {"when": "all", "bam": {"prices": [{"cu_price": 50000, "n": 1}, {"cu_price": 1000, "n": 1}, {"cu_price": 1001, "n": 1}]}}"#); let (p3, _) = p94::plan_of(x.as_bytes(), &sha(&x), &lanes).unwrap();
    assert_eq!((0..6).map(|i| p3.arm(ARM).unwrap().cells[0].as_ref().unwrap().price(i, true).unwrap().1).collect::<Vec<_>>(), [50000, 1000, 1001, 50000, 1000, 1001]);
    let tw = of(r#""sl3": {"when": "all", "bam": {"prices": [{"cu_price": 50000, "n": 1}, {"cu_price": 1000, "n": 1}, {"cu_price": 1000, "n": 1}]}}"#); assert!(p94::plan_of(tw.as_bytes(), &sha(&tw), &lanes).err().unwrap_or_default().contains("twice"));
    // refused
    for (arm, why) in [(r#""sl3": {"when": "all", "jito": {"prices": [{"cu_price": 2000, "n": 13}]}}"#, "\"bam\" and \"harmonic\" only"), (r#""sl3": {"when": "all", "default": {"prices": [{"cu_price": 2000, "n": 13}]}}"#, "only"), (r#""sl3": {"when": "all", "firedancer": {"prices": [{"cu_price": 2000, "n": 13}]}}"#, "only"),
        (r#""sl3": {"bam": {"prices": [{"cu_price": 2000, "n": 13}]}}"#, "when"), (r#""sl3": {"when": "pass", "bam": {"prices": [{"cu_price": 2000, "n": 13}]}}"#, "when"), (r#""sl3": {"when": "all", "first_slots": 2, "bam": {"prices": [{"cu_price": 2000, "n": 13}]}}"#, "first_slots"),
        (r#""sl3": {"when": "all", "bam": {"tries": 12, "prices": [{"cu_price": 2000, "n": 12}]}}"#, "tries"), (r#""sl3": {"when": "all", "bam": {"tries": 14, "prices": [{"cu_price": 2000, "n": 14}]}}"#, "tries"), (r#""sl4": {"when": "all", "bam": {"prices": [{"cu_price": 2000, "n": 13}]}}"#, "unknown arm")] {
        let j = of(arm); let e = p94::plan_of(j.as_bytes(), &sha(&j), &lanes).err().unwrap_or_default(); assert!(e.contains(why), "{arm}: {e}");
    }
    let j = of(r#""sl3": {"when": "all", "bam": {"tries": 13, "prices": [{"cu_price": 2000, "n": 13}]}}"#); assert!(p94::plan_of(j.as_bytes(), &sha(&j), &lanes).is_ok(), "13 is its own number");
    let hl = ["flashblock-ps".to_string(), "helius-ps".to_string(), "nozomi-ps".to_string()];
    for l in ["helius-ps", "nozomi-ps"] { let j = of(&format!(r#""sl3": {{"when": "all", "bam": {{"prices": [{{"cu_price": 2000, "n": 13}}], "lanes": ["flashblock-ps", "{l}"]}}}}"#)); let e = p94::plan_of(j.as_bytes(), &sha(&j), &hl).err().unwrap_or_default(); assert!(e.contains("never carry"), "{l}: {e}"); }
    // a file without the arm: as ever; the sender's own list of arms is the eight it was
    let j = of(r#""sl2": {"when": "all", "jito": {"prices": [{"cu_price": 2000, "n": 13}]}}"#); assert!(p94::plan_of(j.as_bytes(), &sha(&j), &lanes).is_ok()); assert_eq!((p94::arms().len(), file_arms().len(), file_arms()[8].name), (8, 9, "sl3"));
}

// ---------------------------------------------------------------------------------------------------------------- the real sender thread
fn shot(slot: u64, ms: u64, gap: u64, n: u32) -> Shot { Shot { slot, min_out: 7_000_000_000 + slot, acct: HA, b: 25_050_000_000_001, lim: 3.1e-8, t0: arbx::fast::mono_ns() + ms * 1_000_000, gap: gap * 1_000_000, n, sent: 0, stop: None, dl: 0 } }
fn win_of(t: &mut t94::Th, id: u64, slot: u64, arm: u8) -> (SWin, Arc<Wn>) {
    let mut w = t.win(id, arm, slot, true); w.spend = 490_000_000; let x = Arc::new(Wn { shots: Shots::default(), g: guard(ps84_guardcfg::program(), None), out: AtomicU64::new(0) });
    let f = &t.p.sh.f47; match arm as usize - 2 { SL3 => &f.sl3, SL2 => &f.sl2, SW1 => &f.sw1, MK2 => &f.mk2, _ => &f.sl1 }.put(id, x.clone()); (w, x)
}
fn wide() -> Cfg { let mut c = t94::cfg_of(&[]); c.path_max_per_sec = 400; c.max_per_sec = 1200; c }
fn set(sh: &Shared) {
    for k in [&sh.f47.sw3, &sh.f47.sw2, &sh.f47.swm] { k.max_tries.store(13, Ordering::Relaxed); k.give_way.store(arbx::seller::two::load::GW_TRUE, Ordering::Relaxed); k.cell.store(0, Ordering::Relaxed); }
    sh.f47.more3.set([13; 3], 8, 0); sh.f47.morem.set([13; 3], 8, 0); sh.f47.more2.set([13; 3], 8, 0);
}
struct Held;
impl Drop for Held { fn drop(&mut self) { *x90::HOLD.lock().unwrap_or_else(|e| e.into_inner()) = None; } }
fn hold() -> Held { *x90::HOLD.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::thread::current().id()); Held }
/// one coin-slot of `n` tries of window `id` (arm `arm`) for a slot of leader kind `c`, through the sender; its records
fn go(t: &mut t94::Th, z: u64, id: u64, arm: u8, c: usize, n: u32) -> Vec<serde_json::Value> {
    let sh = t.sh(); let slot = t94::at(z, c, 10 + (id / 10) % 80);
    *BLOCKHASH_CACHE.lock().unwrap() = Some((t94::BH, Instant::now(), 1_000));      // (a blockhash older than 20 s sends nothing: these tests run longer)
    let (w, x) = win_of(t, id, slot, arm); assert!(x.shots.put(shot(slot + 1, 5, 15, n))); sh.slot.store(slot, Ordering::Relaxed); t.push(w); t.run(270); x.shots.close(); let v = t.tries(id); sh.wins.lock().unwrap().clear(); t.run(3); x90::del(id); v
}
fn k2(start: W, bam: W, harm: W, all13: W) -> K2 { K2 { start, bam, harm, all13, ..K2::default() } }
const LANE_TIP: u64 = 1_000_000;
fn tips(v: &[serde_json::Value]) -> Vec<u64> { v.iter().map(|r| r["tip"].as_u64().unwrap() - LANE_TIP).collect() }
const PLAN: &str = r#"{"name": "p119", "arms": {
  "sl1": {"when": "all", "bam": {"prices": [{"cu_price": 70000, "n": 13}]}},
  "sl2": {"when": "all", "bam": {"prices": [{"cu_price": 60000, "n": 13}]}, "harmonic": {"prices": [{"cu_price": 3000, "n": 13}], "jito_tip": [{"lamports": 7000, "tries": 13}]}, "jito": {"prices": [{"cu_price": 2000, "n": 13}]}},
  "sl3": {"when": "all", "bam": {"prices": [{"cu_price": 50000, "n": 1}, {"cu_price": 1000, "n": 2}]}, "harmonic": {"prices": [{"cu_price": 1000, "n": 4}], "jito_tip": [{"lamports": 0, "tries": 1}, {"lamports": 6000, "tries": 1}, {"lamports": 50000, "tries": 1}, {"lamports": 250000, "tries": 1}]}}}}"#;
fn plan119() -> sp::Plan { let p = sp::parse(PLAN.as_bytes(), &file_arms(), &t94::names()).unwrap(); plan_ok(&p).unwrap(); p }

/// PARTS 2 AND 3 THROUGH THE REAL SENDER: with its key SELLER 3 takes its own arm's cell on that kind of leader, and nothing else moves: not on Jito, not the other kind, not an even window of "odd", not SELLER2, SELLER, SWEEP or MARKHOR 2
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip119_own_arm_through_the_real_sender() {
    let _g = locks(); let _h = hold(); const Z: u64 = 11_900_000; t94::book(Z);
    let mut t = t94::Th::new(wide(), [None; 3]).await; let sh = t.sh(); set(&sh); t94::put(&sh, Some(t94::state(true, p94::Ab::Off, &plan119(), None)));
    let (b3, h3): (Vec<u64>, Vec<u64>) = ((0..13).map(|i| if i % 3 == 1 { 50_000 } else { 1_000 }).collect(), (0..13).map(|i| [0, 6_000, 50_000, 250_000][i % 4]).collect());
    let idc = std::cell::Cell::new(119_000_001u64); let next = |odd: bool| { idc.set(idc.get() + 10); if odd { idc.get() } else { idc.get() + 1 } };
    // what an arm sends on the three kinds of leader: (prices, tips beside the lane's)
    let mut look = |t: &mut t94::Th, arm: u8, odd: bool| -> Vec<(Vec<u64>, Vec<u64>)> { (0..3).map(|c| { let v = go(t, Z, next(odd), arm, c, 13); assert!(v.len() == 13, "{} tries of arm {arm} on kind {c}: {:?}", v.len(), sh.f47.sl3.skips.lock().unwrap()); (t94::prices(&v), tips(&v)) }).collect() };
    let others = |t: &mut t94::Th, look: &mut dyn FnMut(&mut t94::Th, u8, bool) -> Vec<(Vec<u64>, Vec<u64>)>| [SL1, SL2, SW1, MK2].map(|a| (look(t, a as u8 + 2, true), look(t, a as u8 + 2, false)));
    // no key: SELLER2's cell, as dip114
    let base = look(&mut t, ID3, true); assert_eq!(base, vec![(vec![60_000; 13], vec![0; 13]), (vec![3_000; 13], vec![7_000; 13]), (vec![2_000; 13], vec![0; 13])]); assert_eq!(look(&mut t, ID3, false), base);
    let o0 = others(&mut t, &mut look); assert_eq!(o0[1].0, base, "SELLER2's own windows take the same cell"); assert_eq!(o0[3].0, base, "MARKHOR 2's too");
    // a key that only names the arm's existence does nothing: the start and part 4 are other keys
    sh.f47.p2.set(&k2(W::On, W::Off, W::Off, W::On)); assert_eq!(look(&mut t, ID3, true), base);
    // PART 2 alone: BAM by the arm's cell; Harmonic and Jito as before
    sh.f47.p2.set(&k2(W::Off, W::On, W::Off, W::Off)); let x = look(&mut t, ID3, true); assert_eq!(x, vec![(b3.clone(), vec![0; 13]), base[1].clone(), base[2].clone()]); assert_eq!(look(&mut t, ID3, false), x, "on: every window");
    // PART 3 alone: Harmonic by the arm's cell (CU price 1,000, the tips in turn); BAM and Jito as before
    sh.f47.p2.set(&k2(W::Off, W::Off, W::On, W::Off)); let y = look(&mut t, ID3, false); assert_eq!(y, vec![base[0].clone(), (vec![1_000; 13], h3.clone()), base[2].clone()]);
    // both, odd windows only: the even ones are dip116's; and NOBODY ELSE'S tries move with every key on
    sh.f47.p2.set(&k2(W::On, W::Odd, W::Odd, W::On)); assert_eq!(look(&mut t, ID3, true), vec![x[0].clone(), y[1].clone(), base[2].clone()]); assert_eq!(look(&mut t, ID3, false), base);
    sh.f47.p2.set(&k2(W::On, W::On, W::On, W::On)); assert_eq!(others(&mut t, &mut look), o0, "SELLER, SELLER2, SWEEP, MARKHOR 2: the same prices and tips on every kind of leader, odd and even windows");
    // the record says whose cell it was
    let v = go(&mut t, Z, next(true), ID3, 0, 13); assert!(v.len() == 13 && v.iter().all(|r| r["sl3"]["plan2"]["cell"] == "sl3.bam" && r["sl3"]["plan2"]["all13"] == false && r["sl3"]["plan2"]["start"] == "default"), "{}", v[0]);
    let v = go(&mut t, Z, next(true), ID3, 2, 13); assert!(v.len() == 13 && v.iter().all(|r| r["sl3"]["plan2"]["cell"].is_null()), "{}", v[0]);
    let v = go(&mut t, Z, next(true), ID3, 1, 13); assert!(v.len() == 13 && v.iter().all(|r| r["sl3"]["plan2"]["cell"] == "sl3.harmonic"), "{}", v[0]);
    assert!(sh.f47.p2.own[0].load(Ordering::Relaxed) >= 39 && sh.f47.p2.own[1].load(Ordering::Relaxed) >= 26);
    // an arm that holds one cell only: the other kind of leader keeps SELLER2's cell, key or not
    let one = sp::parse(PLAN.replace(r#", "harmonic": {"prices": [{"cu_price": 1000, "n": 4}], "jito_tip": [{"lamports": 0, "tries": 1}, {"lamports": 6000, "tries": 1}, {"lamports": 50000, "tries": 1}, {"lamports": 250000, "tries": 1}]}}}}"#, "}}}").as_bytes(), &file_arms(), &t94::names()).unwrap(); assert!(one.arm(ARM).unwrap().cells[1].is_none() && one.arm(ARM).unwrap().cells[0].is_some());
    t94::put(&sh, Some(t94::state(true, p94::Ab::Off, &one, None))); assert_eq!(look(&mut t, ID3, true), vec![x[0].clone(), base[1].clone(), base[2].clone()]); t94::put(&sh, Some(t94::state(true, p94::Ab::Off, &plan119(), None)));
    // a cell for Jito leaders in the arm (the file's check refuses it; put past the check here): still nobody's
    let bad = sp::parse(PLAN.replace(r#""sl3": {"when": "all", "#, r#""sl3": {"when": "all", "jito": {"prices": [{"cu_price": 9000, "n": 13}]}, "#).as_bytes(), &file_arms(), &t94::names()).unwrap(); assert!(plan_ok(&bad).is_err() && bad.arm(ARM).unwrap().cells[2].is_some());
    t94::put(&sh, Some(t94::state(true, p94::Ab::Off, &bad, None))); assert_eq!(look(&mut t, ID3, true)[2], base[2]); t94::put(&sh, Some(t94::state(true, p94::Ab::Off, &plan119(), None)));
    // no key again: no word of this part in a record
    sh.f47.p2.set(&K2::default()); let v = go(&mut t, Z, next(true), ID3, 0, 13); assert!(t94::prices(&v) == vec![60_000; 13] && v.iter().all(|r| r["sl3"].get("plan2").is_none()), "{}", v[0]);
    // the plan on log, or no plan: the keys alone send nothing other than before
    sh.f47.p2.set(&k2(W::Off, W::On, W::On, W::Off)); t94::put(&sh, Some(t94::state(false, p94::Ab::Off, &plan119(), None))); let a = look(&mut t, ID3, true); t94::put(&sh, None); let b = look(&mut t, ID3, true); assert_eq!(a, b); assert!(a.iter().all(|x| x.1 == vec![0; 13]));
    sh.f47.p2.set(&K2::default()); t.end(); lat::test_book(0, None);
}

/// PART 4 THROUGH THE REAL SENDER: little room on every lane. Without the key the tries over 8 leave half a lane free; with it they go out while a lane has room; never more than 13; an even window of "odd" as without the key; the others' tries beside it are the same
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip119_all13_through_the_real_sender() {
    let _g = locks(); let _h = hold(); const Z: u64 = 11_950_000; t94::book(Z);
    let left = |sh: &Shared| sh.f47.more3.json().unwrap()["extra_left_out"]["extra_keeps_half"].as_u64().unwrap_or(0);
    let mut res = Vec::new();
    for (key, id) in [(W::Off, 119_100_001u64), (W::On, 119_100_011), (W::Odd, 119_100_021), (W::Odd, 119_100_032)] {
        let mut t = t94::Th::new(wide(), [Some(5); 3]).await; let sh = t.sh(); set(&sh); sh.f47.p2.set(&k2(W::Off, W::Off, W::Off, key)); let l0 = left(&sh);
        let v = go(&mut t, Z, id, ID3, 1, 13); let out = v.iter().filter(|r| r["sl3"]["plan2"]["all13"] == true).count(); let mut on: BTreeMap<String, usize> = BTreeMap::new(); for r in &v { *on.entry(r["path"].as_str().unwrap().to_string()).or_default() += 1; }
        assert!(v.len() <= 13 && on.values().all(|n| *n <= 5), "never more than 13, never over a lane's own limit: {on:?}");
        let tr: Vec<u64> = v.iter().map(|r| r["sl3"]["try"].as_u64().unwrap()).collect(); assert!(tr.windows(2).all(|x| x[0] < x[1]) && tr.iter().all(|n| (1..=13).contains(n)), "{tr:?}");
        res.push((key, id, v.len(), out, left(&sh) - l0, sh.f47.p2.let_out.load(Ordering::Relaxed))); sh.f47.p2.set(&K2::default()); t.end();
    }
    let (off, on, odd, even) = (res[0], res[1], res[2], res[3]);
    assert!(off.2 < 13 && off.3 == 0 && off.4 > 0 && off.5 == 0, "without the key: left out by the half rule {off:?}");
    assert!(on.2 == 13 && on.3 > 0 && on.4 == 0 && on.5 == on.3 as u64, "with it all 13 leave, the ones the rule would have held are marked and counted {on:?}");
    assert_eq!((odd.2, odd.4), (13, 0), "odd window {odd:?}"); assert!(even.2 < 13 && even.3 == 0 && even.5 == 0 && even.4 > 0, "even window of odd: as without the key {even:?}");
    // SELLER2's and MARKHOR 2's own tries over 8 keep the half rule, whatever SELLER 3's key says
    for arm in [SL2, MK2] {
        let mut t = t94::Th::new(wide(), [Some(5); 3]).await; let sh = t.sh(); set(&sh); sh.f47.p2.set(&k2(W::Off, W::Off, W::Off, W::On));
        let v = go(&mut t, Z, 119_100_051 + arm as u64 * 10, arm as u8 + 2, 1, 13); let m = if arm == SL2 { &sh.f47.more2 } else { &sh.f47.morem };
        assert!(v.len() >= 8 && v.len() < 13 && m.json().unwrap()["extra_left_out"]["extra_keeps_half"].as_u64().unwrap_or(0) > 0 && sh.f47.p2.let_out.load(Ordering::Relaxed) == 0, "arm {arm}: {} tries {:?}", v.len(), m.json());
        sh.f47.p2.set(&K2::default()); t.end();
    }
    // THE OTHERS BESIDE IT, the lanes wide: T2's, RA's, SELLER's and SELLER2's tries with every key of this part on and with none
    let mut n = Vec::new();
    for with in [false, true] {
        let mut t = t94::Th::new(wide(), [None; 3]).await; let sh = t.sh(); set(&sh); t94::put(&sh, Some(t94::state(true, p94::Ab::Off, &plan119(), None))); if with { sh.f47.p2.set(&k2(W::On, W::On, W::On, W::On)); }
        let slot = t94::at(Z, 0, 97); let b = 119_200_001u64; sh.slot.store(slot, Ordering::Relaxed); t.run(5);
        for (id, arm) in [(b + 1, 0u8), (b + 2, 1)] { let w = t.win(id, arm, slot, true); t.push(w); }
        let (w1, x1) = win_of(&mut t, b + 10, slot, SL1 as u8 + 2); assert!(x1.shots.put(shot(slot + 1, 20, 12, 8))); let (w3, x3) = win_of(&mut t, b + 20, slot, ID3); assert!(x3.shots.put(shot(slot + 1, 20, 12, 13))); t.push(w3); t.push(w1); t.run(190); sh.slot.store(slot + 1, Ordering::Relaxed); t.run(60);
        let (v1, v3) = (t.tries(b + 10), t.tries(b + 20)); assert_eq!((v1.len(), v3.len()), (8, 13), "{:?}", sh.f47.sl3.skips.lock().unwrap());
        assert_eq!(t94::prices(&v3), if with { (0..13).map(|i| if i % 3 == 1 { 50_000 } else { 1_000 }).collect::<Vec<u64>>() } else { vec![60_000; 13] });
        n.push(([b + 1, b + 2].map(|w| t.tries(w).iter().map(|r| (r["n"].to_string(), (r["kind"].clone(), r["cu_price"].clone(), r["tip"].clone(), r["min_out"].clone(), r["deadline"].as_u64().unwrap() - r["slot"].as_u64().unwrap()))).collect::<BTreeMap<_, _>>()), v1.iter().map(|r| (r["min_out"].clone(), r["cu_price"].clone(), r["tip"].clone(), r["deadline"].clone(), r["sl1"]["b"].clone())).collect::<Vec<_>>()));
        for i in [b + 10, b + 20] { x90::del(i); } sh.f47.p2.set(&K2::default()); t.end();
    }
    assert_eq!(n[0].1, n[1].1, "SELLER's eight"); for i in 0..2 { let (x, y) = (&n[0].0[i], &n[1].0[i]); assert!(x.len() > 5 && x.len().abs_diff(y.len()) <= 2 && x.iter().all(|(k, v)| y.get(k).is_none_or(|z| z == v)), "{x:?} and {y:?}"); }
    lat::test_book(0, None);
}

/// PART 4, THE LANES: a try the key lets out never takes Helius or Nozomi, in the sender's own function; the tries the half rule lets pass are dip116's
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip119_all13_never_on_helius_or_nozomi() {
    let _g = locks(); const Z: u64 = 11_980_000; t94::book(Z); let mut t = t94::Th::new(t94::cfg_of(&[]), [None; 3]).await; let sh = t.sh(); set(&sh); std::env::set_var("ARB_TEST_DIP94_KEY", "t94-not-a-key");
    let f = |n: &str, k: &str, max: u32| { let (q, e) = if k == "nozomi" { ("?c=${ARB_TEST_DIP94_KEY}", "") } else if k == "helius" { ("fast", "") } else { ("", "token_env = \"ARB_TEST_DIP94_KEY\"\n") }; toml::from_str::<arbx::config::SendPath>(&format!("name = \"{n}\"\nkind = \"{k}\"\nurl = \"https://127.0.0.1:1/{q}\"\n{e}tip_lamports = 1000000\nmax_per_sec = {max}\n")).unwrap() };
    let mk = |v: Vec<arbx::config::SendPath>, cfg: Cfg| async move { let (paths, _) = send::Paths::new(&v, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap(); let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
        routes.insert("default".into(), paths.list.iter().map(|p| RouteP { path: p.clone(), fast: None, bucket: send::TokenBucket::new(400.0, 100) }).collect()); let sk = SigningKey::from_bytes(&[0x63; 32]); SCfg { cfg, user: sk.verifying_key().to_bytes(), key: sk, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None } };
    let cf = t.cfg.clone(); let slot = t94::at(Z, 0, 10); let mut id = 119_300_000u64;
    // 13 jobs of one coin-slot, one after the other -> (try number, lane, let out by part 4), and why the others were not sent
    let mut go = |sc: &mut SCfg, odd: bool| {
        // (30 on: the same lane in turn for every window of this test)
        id += 30; let id = id + odd as u64; sh.slot.store(slot, Ordering::Relaxed); sh.f47.sl3.skips.lock().unwrap().clear(); let (w, x) = win_of(&mut t, id, slot, ID3); let s = shot(slot + 1, 0, 1, 13); assert!(x.shots.put(s)); let ((out, orx), (atx, _arx)) = (crossbeam_channel::unbounded(), crossbeam_channel::unbounded()); let mut global = send::TokenBucket::new(400.0, 100); let mut g105 = Default::default();
        for i in 1..=13u32 { let mut w = w.clone(); w.n = i - 1; let j = Job { w, x: x.clone(), s: Shot { sent: i, ..s }, arm: SL3 }; let mut q = vec![j]; send_pass(&sh, &mut g105, sc, &mut global, &out, &atx, &mut q, None, &FxHashMap::default(), &mut Vec::new(), &mut Vec::new(), &mut FxHashMap::default()); }
        x90::del(id); (orx.try_iter().filter_map(pslive::Out::rec).filter(|r| r["ev"] == "presend_attempt").map(|r| (r["sl3"]["try"].as_u64().unwrap(), r["path"].as_str().unwrap().to_string(), r["sl3"]["plan2"]["all13"] == true)).collect::<Vec<_>>(), sh.f47.sl3.skips.lock().unwrap().iter().map(|(k, v)| (*k, *v)).collect::<BTreeMap<_, _>>())
    };
    let lanes = || vec![f("nozomi-ps", "nozomi", 50), f("helius-ps", "helius", 8), f("flashblock-ps", "flash-block", 4)];
    // WITHOUT THE KEY (dip116): Nozomi never; the eight usual tries take both other lanes; every extra one is left out by the half rule
    let mut a = mk(lanes(), cf.clone()).await; let (v0, k0) = go(&mut a, true);
    assert!(v0.len() == 8 && v0.iter().all(|x| x.0 <= 8 && x.1 != "nozomi-ps" && !x.2) && v0.iter().any(|x| x.1 == "helius-ps") && v0.iter().any(|x| x.1 == "flashblock-ps"), "{v0:?}");
    // (the reason counted is the last lane's of the walk: the half rule, or Nozomi where the walk ended on it)
    assert!(k0.values().sum::<u64>() == 5 && k0.get("extra_keeps_half").is_some_and(|n| *n >= 1) && k0.keys().all(|k| *k == "extra_keeps_half" || *k == "nozomi_never"), "{k0:?}");
    // WITH IT: the usual eight as before; an extra one only on the lane that is neither, as long as that lane has room at all; the rest is left out and counted, never sent later
    sh.f47.p2.set(&k2(W::Off, W::Off, W::Off, W::On)); let mut b = mk(lanes(), cf.clone()).await; let (v1, k1) = go(&mut b, true);
    assert_eq!(v1.iter().filter(|x| x.0 <= 8).map(|x| (x.0, x.1.clone())).collect::<Vec<_>>(), v0.iter().map(|x| (x.0, x.1.clone())).collect::<Vec<_>>(), "the usual tries are the same");
    let ex: Vec<_> = v1.iter().filter(|x| x.0 > 8).collect(); let room = 4 - v0.iter().filter(|x| x.1 == "flashblock-ps").count();
    assert!(!ex.is_empty() && ex.len() == room.min(5) && ex.iter().all(|x| x.1 == "flashblock-ps" && x.2), "{ex:?} room {room}"); assert!(v1.len() <= 13 && k1.get("extra_keeps_half").is_none() && sh.f47.p2.never.load(Ordering::Relaxed) > 0, "{k1:?}");
    assert_eq!(sh.f47.p2.let_out.load(Ordering::Relaxed), ex.len() as u64);
    // Helius alone beside Nozomi: no extra try leaves at all
    let mut c = mk(vec![f("nozomi-ps", "nozomi", 50), f("helius-ps", "helius", 12)], cf.clone()).await; let (v2, k2_) = go(&mut c, true); assert!(v2.len() == 8 && v2.iter().all(|x| x.1 == "helius-ps" && !x.2), "{v2:?} {k2_:?}");
    // an even window of "odd": dip116 again
    sh.f47.p2.set(&k2(W::Off, W::Off, W::Off, W::Odd)); let mut d = mk(lanes(), cf.clone()).await; let (v3, k3) = go(&mut d, false); assert!(v3.len() == 8 && k3.values().sum::<u64>() == 5 && k3.contains_key("extra_keeps_half"), "{v3:?} {k3:?}");
    // a name is enough: a lane called after Helius, whatever its kind
    assert!(never_lane(&b.routes["default"][0].path) && never_lane(&b.routes["default"][1].path) && !never_lane(&b.routes["default"][2].path));
    let e = mk(vec![f("my-helius-lane", "flash-block", 6)], cf.clone()).await; assert!(never_lane(&e.routes["default"][0].path));
    sh.f47.p2.set(&K2::default()); t.end(); lat::test_book(0, None);
}

// ---------------------------------------------------------------------------------------------------------------- the main loop (part 1)
fn base(tag: &str) -> Ctx {
    TEST_OPEN.with(|t| t.set(true));
    let mut c = Ctx::new(&format!("d119{tag}"), &FLAGS); c.p.d43_start(); c.p.cx68.live = ps68_cx::LiveSt::Live; c.p.cfg.size_cap = S;
    let f = tmp(&format!("{tag}.sl3caps")); for x in ["", ".1", ".2"] { let _ = std::fs::remove_file(format!("{f}{x}")); }
    c.p.sl3.lv.caps_path = Some(f.clone()); c.p.sl2.lv.caps_path = Some(format!("{f}.2")); c.p.sl1.lv.caps_path = Some(format!("{f}.1")); c
}
fn raw(c: &mut Ctx, j: &str) { let k = c.p.sl2.k.clone(); c.p.sl2_apply(ctl2(format!("{{{j}}}").as_bytes(), &k, S), "t"); c.drain(); }
fn live(tag: &str, more: &str) -> Ctx {
    let mut c = base(tag); let m = if more.is_empty() { String::new() } else { format!(", {more}") };
    raw(&mut c, &format!(r#""sl3_mode": "log", {LIM}{m}"#)); { let s = &c.p.sl2.sh; s.ready.store(true, Ordering::Release); s.warm.store(500, Ordering::Release); s.closed.store(900, Ordering::Release); s.s3.ready.store(true, Ordering::Release); }
    raw(&mut c, &format!(r#""sl3_mode": "live", {LIM}{m}"#)); assert!(c.p.sl3.lv.on && c.p.x90.arms[SL3].mode == M3::Live, "{:?} {:?}", c.p.sl3.lv.said, c.lines); c
}
fn tb(c: &mut Ctx, slot: u64, idx: u64, e: arbx::dip::TradeEvent, acct: Pk, bal: u64) {
    let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x04; sig[17..49].copy_from_slice(&e.mint);
    arbx::feeds::tbal_note(&sig, vec![TokBal { mint: e.mint, owner: e.user, acct, amount: bal }]);
    c.tx_sig(slot, idx, sig, e.user, vec![e], vec![]);
}
fn coin(c: &mut Ctx, k: u8, s0: u64) -> Tk { let mut t = c.token(k, s0, &[]); let e = t.buy_tok(H, pct(5.0)); tb(c, s0, 50, e, HA, pct(5.0)); t }
/// a pick of coin `t` for slot `s`, brought to the loop while our clock is in s - 1 -> its sl3_slot record (Null: no try)
fn try_at(c: &mut Ctx, z: &mut Tk, t: &Tk, s: u64) -> serde_json::Value {
    let n = c.ev("sl3_slot").len(); let y = Yes3 { p: P3 { mint: t.mint, holder: H, m8: 1, g8: 1, sc: 0.02, limit: 0.10, real: Some((HA, pct(5.0))), v: t.v as f64 }, slot: s as u32, limit: 0.15, size: 0.49, f: [2.5, 1.0], lx: arbx::seller3::Lx { x: arbx::seller3::LIMIT_X, side: None } };
    { let h = &c.p.sl2.sh.s3; *h.yes.lock().unwrap() = vec![(y.slot, vec![y], arbx::feeds::clock::now_ns())]; h.n_yes.store(1, Ordering::Release); } c.clock(z, s - 1, s - 1);
    let v = c.ev("sl3_slot"); if v.len() > n { v.last().cloned().unwrap() } else { serde_json::Value::Null }
}
fn book() { lat::replay_book(&format!("6000 4 {LA} AgaveBam\n6004 4 {LC} JitoLabs\n6008 4 {LD} HarmonicAgave\n6012 4 {LE} JitoLabs\n6016 4 {LA} AgaveBam\n6020 4 {LB} AgaveBam\n6024 4 {LF} AgaveBam\n")).unwrap(); }
fn table_file(tag: &str, rows: &str) -> (String, String) { let (p, b) = (tmp(&format!("{tag}.csv")), table_text(rows)); std::fs::write(&p, &b).unwrap(); (p, sp::sha256_hex(b.as_bytes())) }

/// PART 1 IN THE MAIN LOOP: the coin-slot's first try by the table, the record says which start it was; every doubt = today's start; without the key the record is dip116's
#[test]
fn dip119_start_in_the_main_loop() {
    let _g = locks(); book();
    let rows = format!("{LC},Jito,414,208,60,166,164\nDRpbCBMx,BAM,159,147,118,80,-84\n7jtWrBuj,Harmonic,5,159,100,148,151\nAgasPtDa,Jito,409,147,88,162,158\n");
    let (path, sha) = table_file("main", &rows);
    let keys = |mode: &str, min: u32, age: f64| format!(r#""sl3_start": "{mode}", "sl3_start_table": "{path}", "sl3_start_table_sha256": "{sha}", "sl3_start_min_slots": {min}, "sl3_start_age_h": {age}"#);
    // NO KEY: the record has no word of this part and today's start
    let mut c = live("s0", ""); let mut z = c.token(90, 6000, &[]); let t = coin(&mut c, 1, 6000); c.clock(&mut z, 6001, 6002);
    let r = try_at(&mut c, &mut z, &t, 6005); assert!(r.get("start").is_none() && r["start_ms"] == 160 && (r["ms_left"].as_f64().unwrap() - 160.0).abs() < 25.0, "{r}"); assert!(c.p.p2_json().is_none() && c.ev("sl3_plan2").is_empty());
    // THE TABLE: slot 6005 = the Jito leader's 2nd slot -> 60 ms; the line and the record of the table say what was taken
    let mut c = live("s1", &keys("on", 20, 1.0)); let mut z = c.token(90, 6000, &[]); let t = coin(&mut c, 1, 6000); c.clock(&mut z, 6001, 6002);
    let f = c.ev("sl3_plan2"); assert!(f.len() == 1 && f[0]["ok"] == true && f[0]["rows"] == 4 && f[0]["rows_used"] == 3 && f[0]["rows_too_few_slots"] == 1 && f[0]["gap_ms"] == 17.0, "{f:?}"); assert!(c.lines.iter().any(|l| l.contains("start table t119@") && l.contains("taken")));
    let r = try_at(&mut c, &mut z, &t, 6005); let s = &r["start"]; assert_eq!((s["by"].as_str(), s["why"].as_str(), s["leader"].as_str(), s["turn"].as_u64(), s["ms"].as_i64(), r["start_ms"].as_i64()), (Some("table"), Some("table"), Some("HEL1USMZ"), Some(2), Some(60), Some(60)), "{r}");
    let ml = r["ms_left"].as_f64().unwrap(); assert!(ml > 60.0 - 25.0 && ml <= 60.5 && s["moved_ms"] == 0.0, "the first try leaves 60 ms into the slot before, not 160: {ml}"); assert!(s["table"].as_str().unwrap().starts_with("t119@"));
    assert_eq!(r["gap_ms"], c.ev("sl3_slot")[0]["gap_ms"]); assert!(c.ev("sl3_plan2").iter().any(|x| x["what"] == "gap"), "the table's gap is not the one in force: said once");
    // what the sender's record will say of it
    let w = r["w"].as_u64().unwrap(); let p = c.p.sh.f47.p2.rec(w, 6005, "jito", false, false); assert_eq!((p["start"].as_str(), p["leader"].as_str(), p["turn"].as_u64(), p["start_ms"].as_i64(), p["all13"].as_bool()), (Some("table"), Some("HEL1USMZ"), Some(2), Some(60), Some(false)), "{p}");
    assert_eq!(c.p.p2_json().unwrap()["starts"]["table"], 1);
    // every doubt: today's start, and the record says why. (one coin a test: a pick needs the coin free)
    for (tag, k, slot, why, lead) in [("d1", keys("on", 20, 1.0), 6013u64, "unknown_leader", "E8fRwe9k"), ("d2", keys("on", 20, 1.0), 6009, "few_slots", "7jtWrBuj"), ("d3", keys("on", 20, 1.0), 6025, "other_kind", "AgasPtDa"), ("d4", keys("on", 20, 1.0), 6017, "ambiguous", "DRpbCBMx"), ("d5", keys("on", 20, 1.0), 6030, "no_leader", ""),
        ("d6", keys("on", 20, 0.3), 6005, "old_table", "HEL1USMZ"), ("d7", keys("on", 20, 1.0).replace(&sha, &"0".repeat(64)), 6005, "no_table", "HEL1USMZ"), ("d8", format!(r#""sl3_start": "on", "sl3_start_table": "{path}", "sl3_start_table_sha256": "{sha}", "sl3_start_age_h": 1"#), 6005, "no_table", "HEL1USMZ"),
        ("d9", format!(r#""sl3_start": "on", "sl3_start_table": "{path}", "sl3_start_table_sha256": "{sha}", "sl3_start_min_slots": 20"#), 6005, "no_table", "HEL1USMZ"), ("d10", r#""sl3_start": "on""#.to_string(), 6005, "no_table", "HEL1USMZ"), ("d11", keys("on", 20, 1.0).replace(&path, "/nowhere/t.csv"), 6005, "no_table", "HEL1USMZ")] {
        let mut c = live(tag, &k); let mut z = c.token(90, 6000, &[]); let t = coin(&mut c, 1, 6000); c.clock(&mut z, 6001, 6002);
        let r = try_at(&mut c, &mut z, &t, slot); let s = &r["start"]; assert_eq!((s["by"].as_str(), s["why"].as_str(), s["leader"].as_str(), s["ms"].as_i64(), r["start_ms"].as_i64()), (Some("default"), Some(why), Some(lead), Some(160), Some(160)), "{tag}: {r}");
        assert!((r["ms_left"].as_f64().unwrap() - 160.0).abs() < 25.0, "{tag}: {r}");
        if why == "no_table" || why == "old_table" { let n = c.ev("sl3_plan2").iter().filter(|x| x["ok"] == false).count(); assert_eq!(n, 1, "{tag}: said once {:?}", c.ev("sl3_plan2")); assert!(c.lines.iter().any(|l| l.contains("SL3 PLAN 2") && l.contains("today's start")), "{tag}"); }
        // and once only, however often the file is read and a pick comes
        raw(&mut c, &format!(r#""sl3_mode": "live", {LIM}, {k}"#)); assert_eq!(c.ev("sl3_plan2").iter().filter(|x| x["ok"] == false).count(), (why == "no_table" || why == "old_table") as usize, "{tag}");
    }
    // ODD WINDOWS ONLY: the window's own id decides
    let mut c = live("odd", &keys("odd", 20, 1.0)); let mut z = c.token(90, 6000, &[]); let t = coin(&mut c, 1, 6000); c.clock(&mut z, 6001, 6002);
    let r = try_at(&mut c, &mut z, &t, 6005); let odd = r["w"].as_u64().unwrap() & 1 == 1; assert_eq!((r["start"]["by"].as_str(), r["start"]["why"].as_str()), if odd { (Some("table"), Some("table")) } else { (Some("default"), Some("even_window")) }, "{r}");
    let t2 = coin(&mut c, 2, 6000); c.clock(&mut z, 6005, 6030);
    let r2 = try_at(&mut c, &mut z, &t2, 6033); let odd2 = r2["w"].as_u64().unwrap() & 1 == 1; assert!(r2.is_object() && odd2 != odd, "the next window has the other kind of id: {r2}"); assert_eq!(r2["start"]["why"].as_str(), Some(if odd2 { "no_leader" } else { "even_window" }), "{r2}");
    // NEVER BEFORE THE PICK IS READY: a start that is over when the pick comes begins at once, and the record says by how much
    let (p2, s2) = table_file("neg", &format!("{LC},Jito,414,208,-153,166,164\n"));
    let mut c = live("neg", &format!(r#""sl3_start": "on", "sl3_start_table": "{p2}", "sl3_start_table_sha256": "{s2}", "sl3_start_min_slots": 1, "sl3_start_age_h": 1"#)); let mut z = c.token(90, 6000, &[]); let t = coin(&mut c, 1, 6000); c.clock(&mut z, 6001, 6002);
    let r = try_at(&mut c, &mut z, &t, 6005); let ml = r["ms_left"].as_f64().unwrap(); assert!(r["start"]["by"] == "table" && r["start"]["ms"] == -153 && ml <= 0.5 && ml > -25.0 && r["start"]["moved_ms"].as_f64().unwrap() >= 153.0, "{r}");
    // the key taken away while it runs: the next coin-slot is dip116's again, the table is let go
    raw(&mut c, &format!(r#""sl3_mode": "live", {LIM}"#)); assert!(c.p.sl3.p2.tab.is_none() && !c.p.sh.f47.p2.any());
    for f in [path, p2] { let _ = std::fs::remove_file(f); } lat::test_book(0, None);
}
