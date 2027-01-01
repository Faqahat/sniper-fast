// dip122: the same-coin lock at the pre-send arms themselves (a child of dip26_tests: its helpers bring a T2 and a re-arm trigger about). While CV has the coin: no window; given back: armed again
use super::super::ps130_cvlock as lock;
use super::*;
fn arm_t2(c: &mut Ctx, k: u8, s0: u64, cv: bool) -> (Tk, Option<u64>) { let mut tk = c.token(k, s0, &[]); if cv { lock::take(&tk.mint, s0, 1).unwrap(); } let e = tk.buy_tok([0xE1u8; 32], pct(6.0)); c.tx(s0 + 2, 5, vec![e], vec![]); let w = c.p.armed.get(&tk.mint).copied(); (tk, w) }
fn arm_re(c: &mut Ctx, k: u8, s0: u64, cv: bool) -> (Tk, Option<u64>) {
    let (a, b, x) = ([0xA1u8; 32], [0xB1u8; 32], [0x33u8; 32]); let mut tk = c.token(k, s0, &[(a, 7.0), (b, 8.0)]); let mut z = c.token(k + 100, s0, &[]); for s in s0 + 1..=s0 + 4 { let e = tk.buy(x, S / 10); c.tx(s, 5, vec![e], vec![]); } if cv { lock::take(&tk.mint, s0, 1).unwrap(); }
    let d = tk.sell_tok(a, pct(7.0)); c.tx(s0 + 5, 5, vec![d], vec![]); clock(c, &mut z, s0 + 6, s0 + 8); let w = c.p.armed.get(&tk.mint).copied(); (tk, w)
}
#[test]
fn dip122_t2_and_rearm_ask_the_lock() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); lock::reset(); let mut c = Ctx::new(&["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"]);
    let (tk, w) = arm_t2(&mut c, 1, 1_000, false); assert!(w.is_some_and(|w| !c.p.rearm_w(w)), "nobody has it: T2 arms"); let (t2, w) = arm_t2(&mut c, 2, 2_000, true); assert!(w.is_none(), "CV has it: no T2 window"); assert!(c.ev("presend_live_skip").iter().any(|r| r["why"] == "reactive_position"), "{:?}", c.ev("presend_live_skip")); assert_eq!(c.p.blocks_reactive(&t2.mint), Some("cv_has_the_coin"));
    let (_, w) = arm_re(&mut c, 3, 3_000, false); assert!(w.is_some_and(|w| c.p.rearm_w(w)), "nobody has it: RE-ARM arms"); let (t4, w) = arm_re(&mut c, 4, 4_000, true); assert!(w.is_none(), "CV has it: no re-arm window");
    // an account of ours that waits for its close is not touched while CV has the coin: a read that finds tokens there is CV's tokens, never an orphan to sell
    let n = c.p.st.orphans; c.p.on_msg(PsMsg::Read(t4.mint, Why::Window(1), 1, 1, crate::Tok::Amount(777, 5_000)), &|_| false); c.drain(); assert!(c.p.st.orphans == n && !c.p.pos.contains_key(&t4.mint) && c.ev("presend_live_held").iter().any(|r| r["skipped"] == "reactive_position"));
    lock::free(&t4.mint); c.p.on_msg(PsMsg::Read(t4.mint, Why::Window(1), 1, 1, crate::Tok::Amount(777, 5_000)), &|_| false); c.drain(); assert_eq!(c.p.st.orphans, n + 1, "CV has given it back: as ever"); lock::reset(); let _ = tk;
}
