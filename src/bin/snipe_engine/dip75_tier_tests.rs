// ===================================================================================================================
// dip75 SIZE TIER tests (ps75_tier.rs), a child of dip26_tests (its helpers arm T2 and re-arm windows on the probe):
//  * the keys: "size_t2_tier" / "tier_t2_min_n" / "tier_t2_min_buy" / "size_rearm_tier" / "tier_rearm_min_bots": absent = the
//    defaults (no tier, 10, 4.0 SOL, 7), bad values refused (the old value stays), through the control FILE and its reload
//  * THE CAP: a tier size above the run's per-buy cap (--max-sol) is REFUSED with its own line, never clipped
//  * the rules at their edges: wh_n 9 / 10, buy 3.99 / 4.0 SOL, bots 6 / 7 (pure and on the probe)
//  * a tier window: its size on the arm record, on the try's bytes (the buy's spend, the limit's min_out), on its fill (costed /
//    valued at it), "tier" on the arm / fill records; the counters, the status line, run_end
//  * the paper's size of a window = its first try's "spend" (the sender writes SWin.spend there)
//  * absent = dip74: nothing of it anywhere; the GOLDEN: tier keys in the file whose rules no trigger can pass = the dip63 digest
//    (= dip65 .. dip74's) once the tiers' own records / lines / fields are cut out
// ===================================================================================================================
use super::*;
use super::super::dip65_tests::{cut_key, golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use ps75_tier::{ctl_parse, Ctl, Keys, Kv, Rz75};

const WH: Pk = [0xE1u8; 32];
const CAP: u64 = 1_000_000_000;
fn swin(c: &Ctx, w: u64) -> SWin { c.p.sh.wins.lock().unwrap().iter().find(|s| s.id == w).cloned().unwrap() }
fn ctl0() -> Ctl { Ctl { t2: Kv::Absent, t2_n: Kv::Absent, t2_buy: Kv::Absent, re: Kv::Absent, re_bots: Kv::Absent } }
fn keys(c: &mut Ctx, k: Ctl) { c.p.tr75_apply(Ok(k), "test"); c.drain(); }
/// the whale's ledger history before a trigger (a position realized later would move it: set before every arm)
fn seed(c: &Ctx, n: u32) { c.p.sh.wh.lock().unwrap().all.insert(WH, pswh::WhHist { n, sum: 1_000_000, ..Default::default() }); }
fn bot(i: u8) -> Pk { let mut k = [0x40 + i; 32]; k[31] = 0x75; k }
fn tmp(tag: &str) -> String { std::env::temp_dir().join(format!("dip75-tier-{}-{tag}.json", std::process::id())).to_string_lossy().to_string() }
/// a T2 window on a fresh token `k`: the whale buys 6 % at s0 + 2 -> (the token, the window)
fn arm_t2(c: &mut Ctx, k: u8, s0: u64) -> (Tk, u64) {
    let mut tk = c.token(k, s0, &[]);
    let e = tk.buy_tok(WH, pct(6.0)); c.tx(s0 + 2, 5, vec![e], vec![]);
    let w = *c.p.armed.get(&tk.mint).expect("a T2 window");
    assert!(!c.p.rearm_w(w));
    (tk, w)
}
/// a re-arm window on a fresh token `k` that `bots` listed wallets bought before the dump: A dumps 7 % at s0 + 5 with B (8 %) left;
/// armed at s0 + 8 -> (the token, the window)
fn arm_re(c: &mut Ctx, k: u8, s0: u64, bots: u8) -> (Tk, u64) {
    let (a, b) = ([0xA1u8; 32], [0xB1u8; 32]);
    let mut tk = c.token(k, s0, &[(a, 7.0), (b, 8.0)]);
    let mut z = c.token(k + 100, s0, &[]);
    for i in 0..bots { let e = tk.buy(bot(i), S / 20); c.tx(s0 + 1 + (i as u64 % 4), 5 + i as u64, vec![e], vec![]); }
    let d = tk.sell_tok(a, pct(7.0));
    c.tx(s0 + 5, 5, vec![d], vec![]);
    clock(c, &mut z, s0 + 6, s0 + 8);
    let w = *c.p.armed.get(&tk.mint).expect("armed at dump + 3");
    assert!(c.p.rearm_w(w));
    (tk, w)
}
fn close(c: &mut Ctx, tk: &Tk, slot: u64, tok: u64) {
    let pid = c.p.pos[&tk.mint].pid;
    c.p.on_msg(PsMsg::Sold(tk.mint, pid, 1, sold(Some(slot), &["S"], tok)), &|_| false);
    c.drain();
}
/// the buy instruction's (spend, min_out) of a try of `sw`, and the limit at `size`
fn try_bytes(sw: &SWin, c0: &Cfg, size: u64) -> (u64, u64) {
    let (min_out, lim, _) = att_limit(sw, c0.drop).unwrap();
    assert_eq!(Some((min_out, lim)), pl::limit_min_out(sw.vsol, sw.vtok, size, sw.fr, c0.drop).map(|x| (x.0, x.1)), "the limit at the window's size");
    let user = pk("2g7rYv7yCQuNsxUfr5B61LBfkhYzHMhYTZkcZ6e2iTLE");
    let (ixs, roles) = att_ixs(user, sw, min_out, c0, guard_ix_enc(GuardEnc { disc: 15, op: 4, acct: true }, 1013), None);
    let bi = &ixs[roles.buy.unwrap() as usize];
    assert_eq!(u64::from_le_bytes(bi.data[16..24].try_into().unwrap()), min_out);
    (u64::from_le_bytes(bi.data[8..16].try_into().unwrap()), min_out)
}

/// THE KEYS (pure): absent = no tier and the default thresholds; the ranges; THE CAP: above --max-sol refused, never clipped
#[test]
fn dip75_tier_ctl_parse_and_rules() {
    let p = |j: &str| ctl_parse(j.as_bytes(), CAP).unwrap();
    assert_eq!(p(r#"{"size_t2": 0.3, "botdepth": "live"}"#), ctl0());
    assert!(!p("{}").any() && !p(r#"{"size_t2_tier": null, "size_rearm_tier": null}"#).any());
    let c = p(r#"{"size_t2_tier": 0.5, "tier_t2_min_n": 12, "tier_t2_min_buy": 3.5, "size_rearm_tier": "0.75", "tier_rearm_min_bots": 8}"#);
    assert_eq!(c, Ctl { t2: Kv::Val(500_000_000), t2_n: Kv::Val(12), t2_buy: Kv::Val(3_500_000_000), re: Kv::Val(750_000_000), re_bots: Kv::Val(8) });
    assert!(c.any() && c.errs().is_empty());
    // the cap: AT it accepted, one lamport's worth above refused with --max-sol named; never clipped to the cap
    assert_eq!(p(r#"{"size_t2_tier": 1.0, "size_rearm_tier": 1.0}"#), Ctl { t2: Kv::Val(CAP), re: Kv::Val(CAP), ..ctl0() });
    let c = p(r#"{"size_t2_tier": 1.01, "size_rearm_tier": 1.5}"#);
    let e = c.errs();
    assert_eq!((e.len(), e[0].0, e[1].0), (2, "size_t2_tier", "size_rearm_tier"));
    assert!(e[0].1.contains("ABOVE the run's per-buy cap 1 SOL") && e[0].1.contains("--max-sol") && e[0].1.contains("never clipped"), "{}", e[0].1);
    assert!(matches!(c.t2, Kv::Bad(_)) && matches!(c.re, Kv::Bad(_)));
    // a lower cap refuses what a higher one takes; the engine's own ceiling 2 SOL under any cap
    assert!(matches!(ctl_parse(br#"{"size_t2_tier": 0.5}"#, 400_000_000).unwrap().t2, Kv::Bad(_)));
    assert_eq!(ctl_parse(br#"{"size_t2_tier": 2.0}"#, 2_000_000_000).unwrap().t2, Kv::Val(2_000_000_000));
    assert!(matches!(ctl_parse(br#"{"size_t2_tier": 2.1}"#, u64::MAX).unwrap().t2, Kv::Bad(_)));
    // the other bad values
    for j in [r#"{"size_t2_tier": 0}"#, r#"{"size_t2_tier": -0.5}"#, r#"{"size_t2_tier": "big"}"#, r#"{"size_t2_tier": true}"#] { assert!(matches!(p(j).t2, Kv::Bad(_)), "{j}"); }
    for j in [r#"{"tier_t2_min_n": 0}"#, r#"{"tier_t2_min_n": 9.5}"#, r#"{"tier_t2_min_n": "x"}"#] { assert!(matches!(p(j).t2_n, Kv::Bad(_)), "{j}"); }
    for j in [r#"{"tier_t2_min_buy": -1}"#, r#"{"tier_t2_min_buy": 10001}"#] { assert!(matches!(p(j).t2_buy, Kv::Bad(_)), "{j}"); }
    for j in [r#"{"tier_rearm_min_bots": 0}"#, r#"{"tier_rearm_min_bots": 1001}"#, r#"{"tier_rearm_min_bots": 6.5}"#] { assert!(matches!(p(j).re_bots, Kv::Bad(_)), "{j}"); }
    assert_eq!(p(r#"{"tier_t2_min_buy": 0}"#).t2_buy, Kv::Val(0));
    assert!(ctl_parse(b"[1]", CAP).is_err() && ctl_parse(b"{", CAP).is_err());
    // THE RULES at their edges (the defaults: wh_n >= 10 and buy >= 4.0 SOL; bots >= 7)
    let k = Keys::default();
    assert_eq!((k.t2, k.t2_min_n, k.t2_min_buy, k.re, k.re_min_bots), (None, 10, 4_000_000_000, None, 7));
    assert!(k.t2_tier(Some(10), 4_000_000_000) && k.t2_tier(Some(250), 40_000_000_000));
    assert!(!k.t2_tier(Some(9), 4_000_000_000), "wh_n 9");
    assert!(!k.t2_tier(Some(10), 3_990_000_000) && !k.t2_tier(Some(10), 3_999_999_999), "buy 3.99");
    assert!(!k.t2_tier(None, 9_000_000_000), "no whale ledger: never");
    assert!(k.re_tier(Some(7)) && k.re_tier(Some(30)) && !k.re_tier(Some(6)) && !k.re_tier(None));
    // the realized counters
    let z = Rz75::default();
    z.add(false, true, 5); z.add(false, false, -2); z.add(true, true, 7);
    assert_eq!((z.get(false), z.get(true)), ((2, 3, 1, 5), (1, 7, 1, 7)));
}

/// T2 ON THE PROBE: absent = dip74 (the start size, nothing of the tiers anywhere); a tier trigger (wh_n 10, the buy AT the line) is
/// armed at the tier's size: the arm record, the try's bytes, the fill's cost / record; wh_n 9 and a buy one lamport under the line
/// stay at the base size with "tier": false; the cap refusal on the probe; the counters
#[test]
fn dip75_tier_t2_window() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let c0 = cfg(&["--presend-live-wh-loss", "2:0.207"]).unwrap().unwrap();
    assert_eq!((c0.spend, c0.size_cap), (400_000_000, CAP));
    let mut c = Ctx::with(c0.clone());
    // absent: dip74
    seed(&c, 10);
    let (_t0, w0) = arm_t2(&mut c, 1, 1000);
    let arm0 = c.ev("presend_live_arm").pop().unwrap();
    let buy = arm0["trig"]["sol"].as_u64().unwrap();
    assert!(arm0.get("tier").is_none() && arm0["wh_n"] == 10 && arm0["spend"] == 400_000_000 && swin(&c, w0).spend == 400_000_000, "{arm0}");
    assert!(!c.p.tr75.used && c.p.tr75.ws.is_empty() && c.p.tr75_status().is_empty() && c.p.tr75_finish().is_none() && c.p.tr75_rz(w0).is_none());
    assert!(!c.p.status().contains("SIZE TIERS") && c.ev("presend_live_ledger_mode").is_empty());
    // the T2 tier 0.8 SOL, the buy line AT this token shape's trigger buy (every fresh token's 6 % buy costs the same)
    keys(&mut c, Ctl { t2: Kv::Val(800_000_000), t2_buy: Kv::Val(buy), ..ctl0() });
    let m = c.ev("presend_live_ledger_mode").pop().unwrap();
    assert!(m["ok"] == true && m["dip75"]["tiers"]["size_t2_tier"] == 0.8 && m["was"]["dip75"]["tiers"]["size_t2_tier"].is_null() && m["dip75"]["tiers"]["tier_t2_min_n"] == 10
        && m["dip75"]["tiers"]["size_rearm_tier"].is_null() && m["dip75"]["tiers"]["tier_rearm_min_bots"] == 7, "{m}");
    let l = c.lines.iter().rev().find(|l| l.contains("LEDGER MODES dip75")).unwrap().clone();
    assert!(l.contains("size_t2_tier null -> 0.8") && l.contains("SIZE TIERS: T2 tier 0.800 SOL (base 0.400) for a trigger whose whale has wh_n >= 10 ledger positions")
        && l.contains("re-arm tier OFF") && l.contains("per-buy cap 1.000 SOL (--max-sol)"), "{l}");
    // the armed window keeps its size; wh_n 10 and the buy at the line: a TIER window
    assert_eq!((swin(&c, w0).spend, c.p.w_spend(w0)), (400_000_000, 400_000_000));
    seed(&c, 10);
    let (mut t1, w1) = arm_t2(&mut c, 2, 1010);
    let arm = c.ev("presend_live_arm").pop().unwrap();
    assert!(arm["tier"] == true && arm["spend"] == 800_000_000 && arm["trig"]["sol"] == buy && arm["wh_n"] == 10, "{arm}");
    let s1 = swin(&c, w1);
    assert_eq!((s1.spend, c.p.w_spend(w1)), (800_000_000, 800_000_000));
    assert_eq!(try_bytes(&s1, &c0, 800_000_000).0, 800_000_000, "the buy spends the tier's size");
    // its fill: costed / valued at the tier's size; the record says tier + spend
    let sg = c.attempt(w1, t1.mint, 1012);
    let f = c.fill(&mut t1, sg, 1013, 4, 790_123_456);
    assert_eq!((c.p.pos[&t1.mint].spend, c.p.pos[&t1.mint].buys[0].cost), (800_000_000, 800_000_000 + 5_000 + 200_000 + T22_ATA_RENT));
    assert_eq!(ACCT.open_pos.lock().unwrap().get(&t1.mint).copied(), Some(800_000_000 + 5_000 + 200_000 + T22_ATA_RENT), "the kill switch values it at its real cost");
    let fr = c.ev("presend_live_fill").pop().unwrap();
    assert!(fr["tier"] == true && fr["spend"] == 800_000_000 && fr.get("kind").is_none(), "{fr}");
    // the realized task's handle: the window's (re-arm, tier) + the shared counters
    let (z, re, tier) = c.p.tr75_rz(w1).expect("armed under the key");
    assert!(!re && tier);
    z.add(re, tier, 31_000_000);
    close(&mut c, &t1, 1013, f.tok);
    // wh_n 9: not a tier ("tier": false, the base size, the try's bytes at the base)
    seed(&c, 9);
    let (mut t2, w2) = arm_t2(&mut c, 3, 1020);
    let arm = c.ev("presend_live_arm").pop().unwrap();
    assert!(arm["tier"] == false && arm["spend"] == 400_000_000 && arm["wh_n"] == 9, "{arm}");
    assert_eq!((swin(&c, w2).spend, c.p.w_spend(w2), try_bytes(&swin(&c, w2), &c0, 400_000_000).0), (400_000_000, 400_000_000, 400_000_000));
    let sg = c.attempt(w2, t2.mint, 1022);
    let f = c.fill(&mut t2, sg, 1023, 4, 395_061_728);
    let fr = c.ev("presend_live_fill").pop().unwrap();
    assert!(fr["tier"] == false && fr["spend"] == 400_000_000 && c.p.pos[&t2.mint].spend == 400_000_000, "{fr}");
    let (z, re, tier) = c.p.tr75_rz(w2).unwrap();
    assert!(!re && !tier);
    z.add(re, tier, -4_000_000);
    close(&mut c, &t2, 1023, f.tok);
    // the buy one lamport under the line: not a tier
    keys(&mut c, Ctl { t2: Kv::Val(800_000_000), t2_buy: Kv::Val(buy + 1), ..ctl0() });
    seed(&c, 10);
    let (_t3, w3) = arm_t2(&mut c, 4, 1030);
    let arm = c.ev("presend_live_arm").pop().unwrap();
    assert!(arm["tier"] == false && arm["spend"] == 400_000_000 && arm["trig"]["sol"] == buy, "{arm}");
    assert_eq!(swin(&c, w3).spend, 400_000_000);
    // THE CAP on the probe: a tier above --max-sol (1 SOL) is refused with its line; the old tier (0.8) stays, never 1.0
    let n_err = c.ev("presend_live_ledger_mode").iter().filter(|r| r["ok"] == false).count();
    c.p.tr75_apply(ctl_parse(br#"{"size_t2_tier": 1.5}"#, c.p.cfg.size_cap), "test"); c.drain();
    let e = c.ev("presend_live_ledger_mode").into_iter().filter(|r| r["ok"] == false).collect::<Vec<_>>();
    assert!(e.len() == n_err + 1 && e.last().unwrap()["key"] == "size_t2_tier" && e.last().unwrap()["err"].as_str().unwrap().contains("--max-sol"), "{e:?}");
    assert!(c.lines.iter().any(|l| l.contains("\"size_t2_tier\" REFUSED") && l.contains("ABOVE the run's per-buy cap 1 SOL") && l.contains("the old value stays")), "{:?}", c.lines);
    assert_eq!((c.p.tr75.k.t2, c.p.tr75.k.t2_min_buy, c.p.tr75.ctl_errors), (Some(800_000_000), 4_000_000_000, 1), "the size kept; the buy line (absent in that file) back at its default");
    // with no old value a refused size = no tier: the window at the base size, no "tier" on its record
    let mut d = Ctx::with(c0.clone());
    d.p.tr75_apply(ctl_parse(br#"{"size_t2_tier": 1.5, "tier_t2_min_buy": 0.5}"#, d.p.cfg.size_cap), "test"); d.drain();
    assert!(d.p.tr75.used && d.p.tr75.k.t2.is_none() && d.lines.iter().any(|l| l.contains("the old value stays = NO T2 tier")), "{:?}", d.lines);
    seed(&d, 10);
    let (_t, w) = arm_t2(&mut d, 1, 1000);
    assert!(d.ev("presend_live_arm").pop().unwrap().get("tier").is_none() && swin(&d, w).spend == 400_000_000);
    assert!(d.p.tr75_status().contains("SIZE TIERS T2 off | RE-ARM off (control errors 1)"), "{}", d.p.tr75_status());
    // the counters: 3 windows armed under the key, 1 tier; 2 fills, 1 the tier's; realized +0.031 of +0.027
    let st = c.p.tr75_status();
    assert!(st.contains(" | SIZE TIERS T2 0.800 SOL (wh_n>=10 & buy>=4): tier windows 1 of 3, fills 1 of 2, realized +0.0310 of +0.0270 SOL (1 of 2) | RE-ARM off (control errors 1)"), "{st}");
    assert!(c.p.status().contains(&st), "on the status line");
    // the key removed: no tier again (the windows armed under it keep their verdicts)
    keys(&mut c, ctl0());
    assert!(c.p.tr75.k == Keys::default() && c.p.tr75_rz(w1).is_some());
    seed(&c, 10);
    let (_t4, w4) = arm_t2(&mut c, 5, 1040);
    assert!(c.ev("presend_live_arm").pop().unwrap().get("tier").is_none() && swin(&c, w4).spend == 400_000_000 && c.p.tr75_rz(w4).is_none());
    assert!(c.p.tr75_status().contains("T2 off now (wh_n>=10 & buy>=4): tier windows 1 of 3"), "{}", c.p.tr75_status());
    let fin = c.p.finish(1100, None);
    let j = &fin["dip75_tier"];
    assert!(j["keys"]["size_t2_tier"].is_null() && j["cap"] == 1.0 && j["t2"] == serde_json::json!({"windows": 3, "tier_windows": 1, "fills": 2, "tier_fills": 1, "realized_n": 2,
        "tier_realized_n": 1, "realized": 27_000_000, "tier_realized": 31_000_000}) && j["rearm"]["windows"] == 0 && j["ctl_errors"] == 1, "{j}");
}

/// THE RE-ARM ON THE PROBE: 7 listed bots on the token at the arm = a tier window (its size on the record, the try's bytes, the fill);
/// 6 = the base size, "tier": false; no bot-depth list gate = never a tier; T2 windows are untouched by the re-arm key
#[test]
fn dip75_tier_rearm_window() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let l = tmp("bots");
    std::fs::write(&l, serde_json::json!((0..8u8).map(|i| b58(&bot(i))).collect::<Vec<_>>()).to_string()).unwrap();
    let fl = ["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3", "--presend-live-wh-loss", "2:0.207", "--presend-live-botdepth", "1:100",
        "--presend-live-botdepth-list", l.as_str(), "--presend-live-botdepth-mode", "live"];
    let c0 = cfg(&fl).unwrap().unwrap();
    let mut c = Ctx::with(c0.clone());
    // absent: dip74 (7 bots, the re-arm's own size)
    let (_ta, wa) = arm_re(&mut c, 1, 1000, 7);
    let arm = c.ev("presend_live_arm").pop().unwrap();
    assert!(arm.get("tier").is_none() && arm["botdepth"]["n"] == 7 && arm["spend"] == 300_000_000 && swin(&c, wa).spend == 300_000_000 && !c.p.tr75.used, "{arm}");
    keys(&mut c, Ctl { re: Kv::Val(900_000_000), ..ctl0() });
    let l1 = c.lines.iter().rev().find(|l| l.contains("LEDGER MODES dip75")).unwrap().clone();
    assert!(l1.contains("size_rearm_tier null -> 0.9") && l1.contains("T2 tier OFF | re-arm tier 0.900 SOL (base 0.300) for a window with >= 7 listed bots on the token at its ARM slot")
        && !l1.contains("NOTE"), "{l1}");
    assert_eq!((swin(&c, wa).spend, c.p.w_spend(wa)), (300_000_000, 300_000_000), "the armed window keeps its size");
    // 7 bots: a TIER window
    let (mut t1, w1) = arm_re(&mut c, 2, 1020, 7);
    let arm = c.ev("presend_live_arm").pop().unwrap();
    assert!(arm["kind"] == "rearm" && arm["tier"] == true && arm["spend"] == 900_000_000 && arm["botdepth"]["n"] == 7, "{arm}");
    let s1 = swin(&c, w1);
    assert_eq!((s1.spend, c.p.w_spend(w1), try_bytes(&s1, &c0, 900_000_000).0), (900_000_000, 900_000_000, 900_000_000));
    assert!(c.lines.iter().any(|l| l.contains(&format!("PRESEND LIVE REARM ARM w{w1} ")) && l.contains("0.900 SOL")), "{:?}", c.lines);
    let sg = c.attempt(w1, t1.mint, 1029);
    let f = c.fill(&mut t1, sg, 1030, 4, 888_888_888);
    assert_eq!((c.p.pos[&t1.mint].spend, c.p.pos[&t1.mint].buys[0].cost), (900_000_000, 900_000_000 + 5_000 + 200_000 + T22_ATA_RENT));
    let fr = c.ev("presend_live_fill").pop().unwrap();
    assert!(fr["kind"] == "rearm" && fr["tier"] == true && fr["spend"] == 900_000_000, "{fr}");
    let (z, re, tier) = c.p.tr75_rz(w1).unwrap();
    assert!(re && tier);
    z.add(re, tier, 12_000_000);
    close(&mut c, &t1, 1030, f.tok);
    // 6 bots: the base size, "tier": false
    let (_t2, w2) = arm_re(&mut c, 3, 1040, 6);
    let arm = c.ev("presend_live_arm").pop().unwrap();
    assert!(arm["tier"] == false && arm["spend"] == 300_000_000 && arm["botdepth"]["n"] == 6, "{arm}");
    assert_eq!((swin(&c, w2).spend, c.p.w_spend(w2), try_bytes(&swin(&c, w2), &c0, 300_000_000).0), (300_000_000, 300_000_000, 300_000_000));
    // 8 bots with the line at 8: a tier; the base size moved by "size_rearm" while a tier is set: the tier is absolute
    keys(&mut c, Ctl { re: Kv::Val(900_000_000), re_bots: Kv::Val(8), ..ctl0() });
    let (_t3, w3) = arm_re(&mut c, 4, 1060, 7);
    assert!(c.ev("presend_live_arm").pop().unwrap()["tier"] == false && swin(&c, w3).spend == 300_000_000);
    let (_t4, w4) = arm_re(&mut c, 5, 1080, 8);
    assert!(c.ev("presend_live_arm").pop().unwrap()["tier"] == true && swin(&c, w4).spend == 900_000_000);
    // a T2 window is not the re-arm key's business: no "tier", the start size
    seed(&c, 50);
    let mut tk = c.token(9, 1100, &[]);
    let e = tk.buy_tok(WH, pct(6.0)); c.tx(1102, 5, vec![e], vec![]);
    let wt = c.p.armed[&tk.mint];
    assert!(c.ev("presend_live_arm").pop().unwrap().get("tier").is_none() && swin(&c, wt).spend == 400_000_000 && c.p.tr75_rz(wt).is_none());
    let st = c.p.tr75_status();
    assert!(st.contains(" | SIZE TIERS T2 off | RE-ARM 0.900 SOL (bots>=8 at the arm): tier windows 2 of 4, fills 1 of 1, realized +0.0120 of +0.0120 SOL (1 of 1)"), "{st}");
    let fin = c.p.finish(1200, None);
    assert!(fin["dip75_tier"]["rearm"]["tier_windows"] == 2 && fin["dip75_tier"]["rearm"]["windows"] == 4 && fin["dip75_tier"]["t2"]["windows"] == 0, "{}", fin["dip75_tier"]);
    // no bot-depth list gate: the key is taken, its NOTE says so, no window is a tier
    let mut d = Ctx::new(&["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"]);
    keys(&mut d, Ctl { re: Kv::Val(900_000_000), t2: Kv::Val(700_000_000), ..ctl0() });
    let l2 = d.lines.iter().rev().find(|l| l.contains("LEDGER MODES dip75")).unwrap().clone();
    assert!(l2.contains("NO bot-depth LIST gate") && l2.contains("NO whale ledger"), "{l2}");
    let (_t, w) = arm_re(&mut d, 1, 1000, 7);
    assert!(d.ev("presend_live_arm").pop().unwrap()["tier"] == false && swin(&d, w).spend == 300_000_000);
    let (_t, w) = arm_t2(&mut d, 2, 1020);
    assert!(d.ev("presend_live_arm").pop().unwrap()["tier"] == false && swin(&d, w).spend == 400_000_000, "no whale ledger: no wh_n, never a tier");
    let _ = std::fs::remove_file(&l);
}

/// THE CONTROL FILE: the keys at the start are taken (no hold, as "size_t2" / "size_rearm"); the reload by the clock on the file's
/// mtime; a refused value keeps the old one while the file's other keys apply; the keys removed = no tier
#[test]
fn dip75_tier_control_file() {
    let p = tmp("ctl");
    std::fs::write(&p, r#"{"size_t2_tier": 0.8, "tier_t2_min_n": 12, "size_rearm_tier": 0.6}"#).unwrap();
    let mut c = Ctx::new(&["--presend-live-rearm", "on", "--presend-live-wh-loss", "2:0.207", "--presend-live-ledger-control", &p]);
    c.drain();
    assert_eq!(c.p.tr75.k, Keys { t2: Some(800_000_000), t2_min_n: 12, t2_min_buy: 4_000_000_000, re: Some(600_000_000), re_min_bots: 7 }, "taken at the start: no hold");
    assert!(c.p.tr75.used && c.p.tr75.ctl_changes == 1);
    let m = c.ev("presend_live_ledger_mode").into_iter().filter(|r| r.get("dip75").is_some()).collect::<Vec<_>>();
    assert!(m.len() == 1 && m[0]["dip75"]["tiers"]["size_rearm_tier"] == 0.6 && m[0]["path"] == p.as_str(), "{m:?}");
    // an unchanged file read again: nothing
    c.p.tr75_ctl_check(true); c.drain();
    assert_eq!(c.p.tr75.ctl_changes, 1);
    // a refused size (above --max-sol 1 SOL) keeps 0.8; the file's other tier keys apply
    std::fs::write(&p, r#"{"size_t2_tier": 1.2, "tier_t2_min_n": 15, "size_rearm_tier": 0.7}"#).unwrap();
    c.p.tr75_ctl_check(true); c.drain();
    assert_eq!(c.p.tr75.k, Keys { t2: Some(800_000_000), t2_min_n: 15, t2_min_buy: 4_000_000_000, re: Some(700_000_000), re_min_bots: 7 });
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "size_t2_tier" && r["dip75"] == true));
    // the reload by the clock: not before the file's mtime moves / the timer is due
    std::fs::write(&p, r#"{"size_t2": 0.3}"#).unwrap();
    if let Some(x) = c.p.tr75.ctl.as_mut() { x.1 = None; x.2 = Instant::now() - Duration::from_secs(11); }
    c.p.tr75_ctl_check(false); c.drain();
    assert_eq!(c.p.tr75.k, Keys::default(), "the keys removed: no tier, the default lines");
    let last = c.ev("presend_live_ledger_mode").into_iter().filter(|r| r["ok"] == true && r.get("dip75").is_some()).last().unwrap();
    assert!(last["dip75"]["tiers"]["size_t2_tier"].is_null() && last["was"]["dip75"]["tiers"]["size_t2_tier"] == 0.8, "{last}");
    // a file without the keys from the start: nothing of the tiers
    let mut d = Ctx::new(&["--presend-live-rearm", "on", "--presend-live-wh-loss", "2:0.207", "--presend-live-ledger-control", &p]);
    d.drain();
    assert!(!d.p.tr75.used && d.p.tr75_status().is_empty() && d.p.tr75_finish().is_none() && d.ev("presend_live_ledger_mode").iter().all(|r| r.get("dip75").is_none()));
    let _ = std::fs::remove_file(&p);
}

/// THE PAPER'S SIZE of a live window is its first try's "spend" (paper_win::win_input); the sender writes SWin.spend there
/// (pslive.rs presend_attempt "spend": w.spend): a tier window's paper row is scored at the tier's size with no change in the paper
#[test]
fn dip75_tier_paper_reads_the_window_size() {
    use arbx::paper_win as pw;
    let att = |spend: u64| pw::Att::from(&serde_json::json!({"ev": "presend_attempt", "w": 7, "mint": "M", "sig": "s1", "slot": 100, "n": 0, "lim": 1.0e-7, "p": 1.1e-7, "spend": spend,
        "cu": 110_000, "cu_price": 50_000, "tip": 100_000, "path": "helius-ps", "deadline": 101, "pos": [100, 5, 0], "t": 1}));
    for size in [300_000_000u64, 900_000_000] {
        let w = pw::Win { kind: "rearm".into(), w: Some(7), mint: Some("M".into()), tries: vec![att(size), att(size)], ..Default::default() };
        let wi = pw::win_input(&w, &[], false, &|_| false, &pw::ArmSide::default());
        assert_eq!(wi.spend, size, "the paper's window size = the try's spend");
    }
}

/// GOLDEN: tier keys in the file whose rules no trigger of the tapes can pass (a whale with 100,000 ledger positions; a re-arm
/// without a bot-depth list) = the dip63 digest (= dip65 .. dip74's) once the tiers' own change record / line, the "tier": false of
/// the arm / fill records (+ the T2 fill's "spend", which only a sized T2 window carries) and the status / run_end parts are cut out:
/// no window's size, try or decision moved. (The keys absent = the digest itself: every golden test of dip63 .. dip75.)
#[test]
fn dip75_golden_tier_keys_that_never_fire() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let ctl = format!("{}, {}}}", CTL_R124ISH.trim_end_matches('}'), r#""size_t2_tier": 0.9, "tier_t2_min_n": 100000, "size_rearm_tier": 0.9"#);
    let p = golden_ra_lines(&ctl).expect("testdata/presend_parity.json");
    let (mut own, mut tiers, mut t2f) = (0usize, 0usize, 0usize);
    let ps: Vec<(u8, Vec<String>)> = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") {
            if j.contains("\"dip75\":") { own += 1; return None; }
            let Some(mut x) = cut_key(j, "tier") else { return Some(l.clone()) };
            assert!(j.contains("\"tier\":false"), "no trigger can pass: {j}");
            tiers += 1;
            // a T2 fill (no "kind") of a window at the start size has no "spend" in dip74
            if j.contains("\"ev\":\"presend_live_fill\"") && cut_key(&x, "kind").is_none() { x = cut_key(&x, "spend").expect("the tier's fill says its size"); t2f += 1; }
            Some(format!("R {x}"))
        } else if let Some(j) = l.strip_prefix("F ") {
            Some(format!("F {}", cut_key(j, "dip75_tier").unwrap_or_else(|| j.to_string())))
        } else if l.starts_with("L ") && l.contains("PRESEND LIVE LEDGER MODES dip75") { own += 1; None }
        else if l.starts_with("L ") { Some(match l.find(" | SIZE TIERS ") { Some(i) => l[..i].to_string(), None => l.clone() }) }
        else { Some(l.clone()) }
    }).collect())).collect();
    let (d, n, arms, fills) = ra_digest(&ps);
    eprintln!("dip75 golden, tier keys that never fire: {n} lines after the strip ({own} dip75 records / lines out, {tiers} \"tier\": false cut, {t2f} T2 fills), re-arm arms {arms} fills {fills}, sha256 {d}");
    assert!(own >= 4 && tiers > arms && arms > 0, "the change record + line of both passes; every T2 / re-arm arm record said tier false: {own} / {tiers} / {arms}");
    assert_eq!(d, DIP63_GOLDEN_RA, "tier keys that no trigger passes must not change any window, try or record beyond their own fields");
}
