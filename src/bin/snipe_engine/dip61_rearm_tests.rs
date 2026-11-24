// ===================================================================================================================
// dip61 tests, the re-arm half (a child of dip26_tests: its helpers arm a re-arm window on the probe): --presend-rearm-k /
// "rearm_k" = the re-arm window's own tries per slot (T2's --presend-live-k untouched); "rearm_cu_price" reaches the sender's cell
// ===================================================================================================================
use super::*;

fn key61(c: &mut Ctx, b: &[u8]) { c.p.d61_ctl_apply(ps61::ctl_parse(b), "test"); c.drain(); }
/// whale A dumps 7 % at s0 + 5 with B (8 %) left: the re-arm window arms at s0 + 8. -> (the token, the window)
fn arm(c: &mut Ctx, k: u8, s0: u64) -> (Tk, u64) {
    let (a, b, x) = ([0xA1u8; 32], [0xB1u8; 32], [0x33u8; 32]);
    let mut tk = c.token(k, s0, &[(a, 7.0), (b, 8.0)]);
    let mut z = c.token(k + 100, s0, &[]);
    for s in s0 + 1..=s0 + 4 { let e = tk.buy(x, S / 10); c.tx(s, 5, vec![e], vec![]); }
    let d = tk.sell_tok(a, pct(7.0));
    c.tx(s0 + 5, 5, vec![d], vec![]);
    clock(c, &mut z, s0 + 6, s0 + 8);
    let w = *c.p.armed.get(&tk.mint).expect("armed at dump + 3");
    assert!(c.p.rearm_w(w));
    (tk, w)
}
fn pace_iv(c: &Ctx, w: u64) -> u64 { c.p.sh.wins.lock().unwrap().iter().find(|s| s.id == w).unwrap().pace.iv }

/// THE RE-ARM WINDOW'S K: not set = the run's --presend-live-k (dip60); the flag / the hot key = its own, for windows armed from
/// then on; the arm record's "k"; T2's k never moves; the CU price key reaches the sender's cell (price + 1; 0 = not set)
#[test]
fn dip61_rearm_k_and_cu_price_on_the_probe() {
    let slot_ns = arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000;
    // not set: the run's k (4)
    let mut c = Ctx::new(&RE_ON);
    c.drain();
    let (_tk, w) = arm(&mut c, 1, 1000);
    assert_eq!((c.p.d61_rearm_k(), pace_iv(&c, w), c.ev("presend_live_arm").pop().unwrap()["k"].as_u64(), c.p.sh.f47.rearm_cu.load(Ordering::Relaxed)), (4, slot_ns / 4, Some(4), 0));
    assert!(c.ev("presend_live_d61_start").is_empty() && c.p.d61_fs().is_none());
    // the flags
    let mut c = Ctx::new(&["--presend-live-rearm", "on", "--presend-live-k", "12", "--presend-rearm-k", "8", "--presend-rearm-cu-price-micro", "20000"]);
    c.drain();
    assert_eq!((c.p.cfg.k, c.p.d61_rearm_k(), c.p.sh.f47.rearm_cu.load(Ordering::Relaxed)), (12, 8, 20_001));
    let s = c.ev("presend_live_d61_start");
    assert_eq!((s.len(), s[0]["values"]["rearm_k"].as_u64(), s[0]["values"]["rearm_cu_price"].as_u64(), s[0]["k"].as_u64()), (1, Some(8), Some(20_000), Some(12)));
    let (_t1, w1) = arm(&mut c, 1, 1000);
    assert_eq!((pace_iv(&c, w1), c.ev("presend_live_arm").pop().unwrap()["k"].as_u64()), (slot_ns / 8, Some(8)));
    // the hot keys: windows armed from now on; the armed one keeps its pace
    key61(&mut c, br#"{"rearm_k": 6, "rearm_cu_price": 5000}"#);
    assert_eq!((c.p.d61_rearm_k(), c.p.sh.f47.rearm_cu.load(Ordering::Relaxed), pace_iv(&c, w1), c.p.cfg.k), (6, 5_001, slot_ns / 8, 12));
    let m: Vec<serde_json::Value> = c.ev("presend_live_ledger_mode").into_iter().filter(|r| r.get("dip61").is_some()).collect();
    assert_eq!((m.len(), m[0]["dip61"]["rearm_k"].as_u64(), m[0]["was"]["dip61"]["rearm_k"].as_u64(), m[1]["dip61"]["rearm_cu_price"].as_u64()), (2, Some(6), Some(8), Some(5_000)), "{m:?}");
    let (_t2, w2) = arm(&mut c, 2, 2000);
    assert_eq!((pace_iv(&c, w2), c.ev("presend_live_arm").pop().unwrap()["k"].as_u64()), (slot_ns / 6, Some(6)));
    // "rearm_k": 0 = the run's k; the keys absent = the flags again; a BT key without BT is refused
    key61(&mut c, br#"{"rearm_k": 0, "rearm_cu_price": 0}"#);
    assert_eq!((c.p.d61_rearm_k(), c.p.sh.f47.rearm_cu.load(Ordering::Relaxed)), (12, 1), "k 0 = --presend-live-k; a CU price of 0 is a price");
    key61(&mut c, br#"{"bt_gap_ms": 18}"#);
    assert_eq!((c.p.d61_rearm_k(), c.p.sh.f47.rearm_cu.load(Ordering::Relaxed), c.p.d61.cur.gap_ms, c.p.d61.ctl_errors), (8, 20_001, 0, 1));
    assert_eq!(c.p.d61_fs().unwrap()["rearm_k"].as_u64(), Some(8));
    assert!(c.p.d61_status().contains("re-arm k 8 cu 20000"), "{}", c.p.d61_status());
}
