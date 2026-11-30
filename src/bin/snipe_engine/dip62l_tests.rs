// ===================================================================================================================
// dip62l tests (a child of dip52_tests: its helpers): the TOOLMARK filter "toolmark" - the two marks (W100k, P755) from the
// executed feed's own transactions, log at the start, live by the hot key only (a "live" at the first read is held), every arm
// kind refused on a marked token in live, an armed window ended by a new mark, the records, off = dip62k's records
// ===================================================================================================================
use super::*;
use super::super::ps62l::{self, ctl_parse as tm_parse, Core, Tool, TxMark, W_CUL, W_CUP};
use super::super::ps55_mh1::Kv;

const TM: [&str; 2] = ["--presend-live-toolmark", "log"];
fn flags(extra: &[&'static str]) -> Vec<&'static str> { let mut v: Vec<&'static str> = UNG.to_vec(); v.extend(extra); v }
const W1: TxMark = TxMark { cu: Some((W_CUP, 160_000)), nsig: 1, tip: false };
const P7: TxMark = TxMark { cu: Some((5_000_000, 150_000)), nsig: 1, tip: false };
fn m(k: u8) -> Pk { [k; 32] }

#[test]
fn dip62l_flags() {
    assert!(!cfg(&ON).unwrap().unwrap().toolmark);
    assert!(!cfg(&flags(&["--presend-live-toolmark", "off"])).unwrap().unwrap().toolmark);
    assert!(cfg(&flags(&TM)).unwrap().unwrap().toolmark);
    // the start-up flag check knows it (the engine refused to start without this: the check reads flag names from the source text)
    assert_eq!(D62LFLAGS[0], ps62l::FLAG);
    let a: Vec<String> = ["snipe_engine", "--presend-live", "--presend-live-toolmark", "log"].iter().map(|x| x.to_string()).collect();
    assert!(crate::check_flags(&a).is_ok(), "{:?}", crate::check_flags(&a));
    let e = |x: &[&str]| format!("{:#}", cfg(x).err().expect("refused"));
    assert!(e(&flags(&["--presend-live-toolmark", "live"])).contains("hot key"));
    assert!(e(&flags(&["--presend-live-toolmark", "on"])).contains("off | log"));
    assert!(e(&flags(&["--presend-live-toolmark"])).contains("needs a value"));
    // the start record names it only when on
    assert!(cfg(&flags(&[])).unwrap().unwrap().json().get("toolmark").is_none());
    assert_eq!(cfg(&flags(&TM)).unwrap().unwrap().json()["toolmark"], "log");
}

#[test]
fn dip62l_control_key_parse() {
    assert_eq!(tm_parse(br#"{"predl7": "live"}"#).unwrap(), (Kv::Absent, None));
    assert_eq!(tm_parse(br#"{"toolmark": null}"#).unwrap(), (Kv::Absent, None));
    for (s, md) in [("off", Mode::Off), ("log", Mode::Log), ("live", Mode::Live)] {
        assert_eq!(tm_parse(format!(r#"{{"toolmark": "{s}"}}"#).as_bytes()).unwrap(), (Kv::Val(md), None));
    }
    for bad in [&br#"{"toolmark": "on"}"#[..], br#"{"toolmark": true}"#, br#"{"toolmark": 1}"#] {
        let (kv, err) = tm_parse(bad).unwrap();
        assert!(kv == Kv::Bad && err.unwrap().contains("off | log | live"), "{}", String::from_utf8_lossy(bad));
    }
    assert!(tm_parse(b"[1]").is_err() && tm_parse(b"{").is_err());
}

/// a hand-made transaction: the ComputeBudget settings as the parser leaves them, an optional System transfer to `tip_to`
fn mk_tx(nsig: u8, cu: Option<(u64, u32)>, tip_to: Option<Pk>, via_lookup: bool) -> arbx::tx::Tx {
    let payer = [7u8; 32];
    let mut tx = arbx::tx::Tx { num_signers: nsig, keys: vec![payer, [0u8; 32]], cu_price_micro: cu.map(|c| c.0), cu_limit: cu.map(|c| c.1), ..Default::default() };
    if let Some(to) = tip_to {
        let to_ix = if via_lookup { tx.loaded = Some((vec![[9u8; 32], to], vec![])); 3u8 } else { tx.keys.push(to); 2u8 };
        let mut data = vec![2u8, 0, 0, 0]; data.extend(1_000_000u64.to_le_bytes());
        tx.ixs.push(arbx::tx::Ix { program: 1, accounts: vec![0, to_ix], data });
    }
    tx
}

#[test]
fn dip62l_tx_mark() {
    let jito = arbx::send::known_tip_accounts(arbx::config::SendKind::JitoBundle)[0];
    let tip: Pk = bs58::decode(jito).into_vec().unwrap().try_into().unwrap();
    assert!(arbx::classify::tip_map().get(&tip).is_some());
    // the template: 1 signer, CU price 100,000, CU limit within the band, no tip
    let t = TxMark::of(&mk_tx(1, Some((100_000, 160_123)), None, false));
    assert_eq!(t, TxMark { cu: Some((100_000, 160_123)), nsig: 1, tip: false });
    assert!(t.w100k());
    for l in [W_CUL.0, W_CUL.1] { assert!(TxMark { cu: Some((W_CUP, l)), nsig: 1, tip: false }.w100k()); }
    for l in [W_CUL.0 - 1, W_CUL.1 + 1, 120_000] { assert!(!TxMark { cu: Some((W_CUP, l)), nsig: 1, tip: false }.w100k()); }
    assert!(!TxMark { cu: Some((100_001, 160_000)), nsig: 1, tip: false }.w100k());
    assert!(!TxMark { cu: Some((W_CUP, 160_000)), nsig: 2, tip: false }.w100k(), "two signers: not the tool");
    // a tip transfer (a static key, or one the feed resolved from a lookup table): not the template
    for lk in [false, true] {
        let t = TxMark::of(&mk_tx(1, Some((100_000, 160_000)), Some(tip), lk));
        assert!(t.tip && !t.w100k(), "lookup {lk}");
    }
    // a transfer to someone who is no tip account: still the template
    assert!(TxMark::of(&mk_tx(1, Some((100_000, 160_000)), Some([0x33u8; 32]), false)).w100k());
    // no CU settings / only one of them / a v1 tx (its field is a fee, not a price): cannot be judged
    assert_eq!(TxMark::of(&mk_tx(1, None, None, false)).cu, None);
    let mut half = mk_tx(1, Some((100_000, 160_000)), None, false); half.cu_limit = None;
    assert_eq!(TxMark::of(&half).cu, None);
    let mut v1 = mk_tx(1, Some((100_000, 160_000)), None, false); v1.v1 = true;
    assert!(TxMark::of(&v1).cu.is_none() && !TxMark::of(&v1).w100k());
}

#[test]
fn dip62l_core_w100k() {
    let mut c = Core::default();
    // two template wallets: not yet; the same wallet again: still two; a sell, a non-template buy: never counted
    assert_eq!(c.trade(m(1), 100, 5, w(1), true, W1), None);
    assert_eq!(c.trade(m(1), 100, 6, w(2), true, W1), None);
    assert_eq!(c.trade(m(1), 101, 1, w(2), true, W1), None);
    assert_eq!(c.trade(m(1), 101, 2, w(3), false, W1), None);
    assert_eq!(c.trade(m(1), 101, 3, w(4), true, TxMark { cu: Some((W_CUP, 120_000)), nsig: 1, tip: false }), None);
    assert_eq!(c.trade(m(1), 101, 4, w(5), true, TxMark { cu: None, nsig: 1, tip: false }), None);
    assert_eq!(c.check(&m(1), 102), None);
    // the third distinct template wallet: marked, once
    assert_eq!(c.trade(m(1), 103, 1, w(6), true, W1), Some(Tool::W100k));
    assert_eq!(c.check(&m(1), 103), Some((Tool::W100k, 3)));
    assert_eq!(c.trade(m(1), 104, 1, w(7), true, W1), None, "the token's first mark only");
    assert_eq!(c.check(&m(1), 104), Some((Tool::W100k, 4)), "the count keeps growing");
    // another token is its own
    assert_eq!(c.check(&m(2), 104), None);
    assert_eq!((c.n_flag, c.buys, c.no_cu), ([1, 0], 7, 1));
}

#[test]
fn dip62l_core_p755() {
    let cr = w(0xC0);
    // the create at index 5 with the dev's own buy, then two chain buys of other wallets on the template; the next trade closes it
    let mut c = Core::default();
    c.create(m(1), 200, 5, cr);
    assert_eq!(c.trade(m(1), 200, 5, cr, true, P7), None);
    assert_eq!(c.trade(m(1), 200, 6, w(1), true, P7), None);
    assert_eq!(c.trade(m(1), 200, 7, w(2), true, P7), None);
    assert_eq!(c.check(&m(1), 200), None, "the chain is still open in the create slot");
    assert_eq!(c.trade(m(1), 200, 9, w(3), true, W1), Some(Tool::P755), "a gap in the indices ends the chain");
    assert_eq!(c.check(&m(1), 200), Some((Tool::P755, 2)));
    assert_eq!(c.n_flag, [0, 1]);
    // the clock alone closes it (no later trade): at an arm's check, or at the sweep
    let mut c = Core::default();
    c.create(m(2), 200, 0, cr);
    c.trade(m(2), 200, 0, cr, true, W1);
    for i in 0..3 { c.trade(m(2), 200, 1 + i, w(10 + i as u8), true, TxMark { cu: Some((100_000, 120_000)), nsig: 1, tip: true }); }
    assert_eq!(c.check(&m(2), 200), None);
    assert_eq!(c.check(&m(2), 201), Some((Tool::P755, 3)), "the second template; a tip does not matter for this mark");
    let mut c = Core::default();
    c.create(m(3), 200, 0, cr);
    c.trade(m(3), 200, 0, cr, true, W1);
    for i in 0..2 { c.trade(m(3), 200, 1 + i, w(10 + i as u8), true, P7); }
    assert_eq!(c.sweep(200), vec![]);
    assert_eq!(c.sweep(201), vec![(m(3), Tool::P755)]);
    assert_eq!(c.sweep(202), vec![], "once");
    // not the tool: one chain buy only; another template in the majority; a chain that does not start at the create's index
    let mut c = Core::default();
    c.create(m(4), 200, 0, cr);
    c.trade(m(4), 200, 0, cr, true, P7);
    c.trade(m(4), 200, 1, w(1), true, P7);
    assert_eq!(c.check(&m(4), 201), None);
    c.create(m(5), 200, 0, cr);
    c.trade(m(5), 200, 0, cr, true, P7);
    c.trade(m(5), 200, 1, w(1), true, P7);
    for i in 0..2 { c.trade(m(5), 200, 2 + i, w(2 + i as u8), true, TxMark { cu: Some((1_000_000, 100_000)), nsig: 1, tip: false }); }
    assert_eq!(c.check(&m(5), 201), None, "the most common template is not the tool's");
    c.create(m(6), 200, 10, cr);
    for i in 0..3 { c.trade(m(6), 200, 11 + i, w(1 + i as u8), true, P7); }
    assert_eq!(c.check(&m(6), 201), None, "no buy in the create tx itself: not a create bundle (the study's rule)");
    // buys in a later slot never join the chain
    c.create(m(7), 200, 0, cr);
    c.trade(m(7), 200, 0, cr, true, P7);
    for i in 0..3 { c.trade(m(7), 201, i, w(1 + i as u8), true, P7); }
    assert_eq!(c.check(&m(7), 202), None);
    // a sell inside the chain ends it
    c.create(m(8), 200, 0, cr);
    c.trade(m(8), 200, 0, cr, true, P7);
    c.trade(m(8), 200, 1, w(1), true, P7);
    c.trade(m(8), 200, 2, w(1), false, P7);
    c.trade(m(8), 200, 3, w(2), true, P7);
    assert_eq!(c.check(&m(8), 201), None);
    assert_eq!(c.n_flag, [0, 0]);
}

#[test]
fn dip62l_core_old_state() {
    let mut c = Core::default();
    c.trade(m(1), 1000, 0, w(1), true, W1);
    for i in 0..3 { c.trade(m(2), 1000, 1 + i, w(1 + i as u8), true, W1); }
    assert_eq!(c.mints(), 2);
    c.sweep(1000 + ps62l::TRACK_SLOTS - 1);
    assert_eq!(c.mints(), 2);
    c.sweep(1000 + ps62l::TRACK_SLOTS);
    assert_eq!(c.mints(), 1, "the unmarked token's state is dropped; the marked one is kept");
    assert_eq!(c.check(&m(2), 1000 + ps62l::TRACK_SLOTS), Some((Tool::W100k, 3)));
    c.sweep(1000 + ps62l::KEEP_SLOTS - 1);
    assert_eq!(c.mints(), 1);
    c.sweep(1000 + ps62l::KEEP_SLOTS);
    assert_eq!(c.mints(), 0);
}

/// one executed buy whose transaction carries the mark's settings (the helper's own txs carry none)
fn mtx(c: &mut Ctx, slot: u64, idx: u64, e: TradeEvent, cu: Option<(u64, u32)>) {
    let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x6C; sig[17] = e.mint[0];
    let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades: vec![e.clone()], creates: vec![], mayhem: false };
    let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: 1_700_000_000_000_000_000 + slot * 400_000_000 + idx, t_decoded: 0, executed: Some(true),
        tx: arbx::tx::Tx { sig, keys: vec![e.user], num_signers: 1, cu_price_micro: cu.map(|c| c.0), cu_limit: cu.map(|c| c.1), ..Default::default() },
        poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
    let ls = c.launches.clone();
    c.p.on_arrival(&a, slot);
    c.p.on_exec(&a, &x, slot, move |mm: &Pk| ls.iter().find(|l| l.mint == *mm).cloned(), &|_| false, None);
    c.pump();
}
/// a token: the create with the dev buy, 5 plain buys, `marks` tool buys (W100k template), then the listed holder's buy at b + 10
fn token(c: &mut Ctx, b: u64, k: u8, h: Pk, marks: u8) -> Tk {
    let mut tk = Tk::new(k);
    c.launches.push(tk.launch.clone());
    let dev = tk.buy(CREATOR, 3 * S / 10);
    c.tx(b, 1, vec![dev], vec![tk.create()]);
    for i in 0..5u8 { let e = tk.buy(w(0xE0 + i), S); c.tx(b + 1, 2 + i as u64, vec![e], vec![]); }
    for i in 0..marks { let e = tk.buy(w(0xA0 + i), S / 20); mtx(c, b + 2, 10 + i as u64, e, Some((W_CUP, 157_000 + i as u32 * 1_000))); }
    let e = tk.buy(h, 33 * S / 10);
    c.tx(b + 10, 50, vec![e], vec![]);
    tk
}

#[test]
fn dip62l_off_is_dip62k() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let h = w(0x81);
    let mut c = Ctx::with(cfg(&flags(&[])).unwrap().unwrap());
    c.list(h); c.mode(Mode::Live);
    let tk = token(&mut c, 1000, 1, h, 4);
    assert!(!c.p.tm62.on && !c.p.tm62.active());
    assert_eq!((c.p.tm62.core.buys, c.p.tm62.core.mints()), (0, 0), "nothing is tracked");
    assert!(c.p.fs_map().get("toolmark").is_none());
    assert_eq!(c.p.tm62_status(), "");
    assert!(c.p.tm62_finish().is_none() && c.p.tm62_fill(&tk.mint).is_none() && !c.p.tm62_block(&tk.mint, "t2"));
    assert!(c.ev("presend_live_toolmark").is_empty() && c.ev("presend_live_toolmark_would").is_empty());
    assert!(!c.lines.iter().any(|l| l.contains("TOOLMARK")), "{:?}", c.lines);
    // the hot key without the flag: nothing
    c.p.tm62_ctl_apply(tm_parse(br#"{"toolmark": "live"}"#), "test"); c.pump();
    assert!(c.ev("presend_live_ledger_mode").iter().all(|r| r.get("dip62l").is_none()));
    // the PD7 window armed live as before
    assert!(c.ev("presend_live_predl7_arm")[0]["w"].as_u64().is_some());
}

#[test]
fn dip62l_log_then_live() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let h = w(0x81);
    let mut c = Ctx::with(cfg(&flags(&TM)).unwrap().unwrap());
    assert!(c.lines.iter().any(|l| l.contains("DIP62L TOOLMARK FILTER: LOG at the start")), "{:?}", c.lines);
    assert_eq!(c.p.fs_map().get("toolmark"), Some(&serde_json::json!("log")));
    assert_eq!((c.p.tm62.on, c.p.tm62.mode), (true, Mode::Log));
    c.list(h); c.mode(Mode::Live);

    // LOG: token 1 gets the mark at its third tool buy (recorded once); the PD7 window still arms live, the would-skip is counted
    let tk1 = token(&mut c, 1000, 1, h, 4);
    let mk = c.ev("presend_live_toolmark");
    assert_eq!(mk.len(), 1, "{mk:?}");
    assert_eq!((mk[0]["mint"].as_str().unwrap(), mk[0]["tool"].as_str(), mk[0]["n"].as_u64(), mk[0]["slot"].as_u64(), mk[0]["mode"].as_str(), mk[0]["age"].as_u64()),
        (b58(&tk1.mint).as_str(), Some("w100k"), Some(3), Some(1002), Some("log"), Some(2)));
    let a = c.ev("presend_live_predl7_arm");
    assert!(a[0]["w"].as_u64().is_some() && a[0].get("live_skip").is_none(), "log never skips: {:?}", a[0]);
    let wd = c.ev("presend_live_toolmark_would");
    assert_eq!((wd.len(), wd[0]["kind"].as_str(), wd[0]["tool"].as_str(), wd[0]["n"].as_u64()), (1, Some("predl7"), Some("w100k"), Some(4)));
    assert_eq!((c.p.tm62.would, c.p.tm62.skipped), ([0, 0, 1, 0, 0], [0; 5]));
    // the test helper's own txs carry no CU settings: counted, so a feed without them is visible
    assert!(c.p.tm62.core.no_cu >= 6 && c.p.tm62.core.buys > c.p.tm62.core.no_cu);
    // our own wallet is never counted
    let b0 = c.p.tm62.core.buys;
    let mut tkx = Tk::new(0x70); c.launches.push(tkx.launch.clone());
    let e = tkx.buy(USER, S / 10); mtx(&mut c, 1012, 1, e, Some((W_CUP, 160_000)));
    assert_eq!(c.p.tm62.core.buys, b0);
    // a fill on a marked token says so; an unmarked one says nothing
    assert_eq!(c.p.tm62_fill(&tk1.mint), Some(serde_json::json!({"tool": "w100k", "n": 4, "mode": "log"})));
    assert_eq!(c.p.tm62_fill(&[0x55u8; 32]), None);

    // the hot key: "live" at the first read is HELD at log, said once; "log" releases it; then "live"
    c.p.tm62_ctl_apply(tm_parse(br#"{"toolmark": "live"}"#), "test"); c.pump();
    assert_eq!((c.p.tm62.mode, c.p.tm62.held), (Mode::Log, true));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "toolmark" && r["err"] == "held"));
    c.p.tm62_ctl_apply(tm_parse(br#"{"toolmark": "live"}"#), "test"); c.pump();
    assert_eq!(c.p.tm62.mode, Mode::Log);
    assert_eq!(c.lines.iter().filter(|l| l.contains("\"toolmark\": \"live\" HELD at log")).count(), 1, "said once");
    c.p.tm62_ctl_apply(tm_parse(br#"{"toolmark": "on"}"#), "test"); c.pump();
    assert_eq!((c.p.tm62.mode, c.p.tm62.ctl_errors), (Mode::Log, 1));
    c.p.tm62_ctl_apply(tm_parse(br#"{"toolmark": "log"}"#), "test"); c.pump();
    assert_eq!((c.p.tm62.mode, c.p.tm62.held), (Mode::Log, false));
    c.p.tm62_ctl_apply(tm_parse(br#"{"toolmark": "live"}"#), "test"); c.pump();
    assert_eq!(c.p.tm62.mode, Mode::Live);
    assert!(c.lines.iter().any(|l| l.contains("dip62l: toolmark log -> live") && l.contains("no arm of any kind")), "{:?}", c.lines);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == true && r["dip62l"]["toolmark"] == "live" && r["was"]["dip62l"]["toolmark"] == "log"));
    assert_eq!(c.p.fs_map().get("toolmark"), Some(&serde_json::json!("live")));

    // LIVE: token 2 is marked before the listed holder buys: no PD7 window ("toolmark"); every other kind's check refuses too
    let (h2, h3) = (w(0x82), w(0x83));
    c.list(h2); c.list(h3);
    let tk2 = token(&mut c, 2000, 2, h2, 3);
    let a2: Vec<_> = c.ev("presend_live_predl7_arm").into_iter().filter(|r| r["mint"] == b58(&tk2.mint).as_str()).collect();
    assert_eq!((a2.len(), a2[0]["live_skip"].as_str(), a2[0]["w"].as_u64()), (1, Some("toolmark"), None), "{:?}", a2[0]);
    assert!(c.p.armed.get(&tk2.mint).is_none());
    for k in ["t2", "rearm", "bt", "wf1"] { assert!(c.p.tm62_block(&tk2.mint, k), "{k}"); }
    assert_eq!(c.p.tm62.skipped, [1, 1, 1, 1, 1]);
    assert_eq!(c.ev("presend_live_toolmark_would").len(), 1, "live refuses, it does not log a would-skip");
    // an unmarked token (two tool buys only) arms as usual
    let mut tk3 = token(&mut c, 3000, 3, h3, 2);
    let a3: Vec<_> = c.ev("presend_live_predl7_arm").into_iter().filter(|r| r["mint"] == b58(&tk3.mint).as_str()).collect();
    let id3 = a3[0]["w"].as_u64().expect("armed live");
    assert_eq!(c.p.armed.get(&tk3.mint), Some(&id3));
    assert!(!c.p.tm62_block(&tk3.mint, "t2"));
    // ... and its armed window ENDS when the third tool wallet buys
    let e = tk3.buy(w(0xA9), S / 20);
    mtx(&mut c, 3011, 3, e, Some((W_CUP, 163_000)));
    assert!(c.p.armed.get(&tk3.mint).is_none(), "the window ended");
    assert_eq!(c.p.tm62.disarmed, 1);
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE TOOLMARK (live)") && l.contains("the window ends")), "{:?}", c.lines);
    let mk3: Vec<_> = c.ev("presend_live_toolmark").into_iter().filter(|r| r["mint"] == b58(&tk3.mint).as_str()).collect();
    assert_eq!((mk3.len(), mk3[0]["armed"].as_u64(), mk3[0]["mode"].as_str()), (1, Some(id3), Some("live")));

    // off by the key: nothing tracked, nothing refused; absent: back to log
    c.p.tm62_ctl_apply(tm_parse(br#"{"toolmark": "off"}"#), "test"); c.pump();
    assert!(!c.p.tm62.active() && !c.p.tm62_block(&tk2.mint, "t2"));
    c.p.tm62_ctl_apply(tm_parse(b"{}"), "test"); c.pump();
    assert_eq!(c.p.tm62.mode, Mode::Log);
    assert!(!c.p.tm62_block(&tk2.mint, "t2"), "log counts, never refuses");
    assert_eq!(c.p.tm62.would[0], 1);
    // the status part and run_end
    let st = c.p.tm62_status();
    assert!(st.contains("DIP62L TOOLMARK LOG") && st.contains("marked w100k 3 p755 0") && st.contains("windows ended 1"), "{st}");
    let f = c.p.tm62_finish().unwrap();
    assert_eq!((f["toolmark"].as_str(), f["marked"]["w100k"].as_u64(), f["refused"]["predl7"].as_u64(), f["would"]["t2"].as_u64(), f["windows_ended"].as_u64(), f["ctl_errors"].as_u64()),
        (Some("log"), Some(3), Some(1), Some(1), Some(1), Some(1)));
}
