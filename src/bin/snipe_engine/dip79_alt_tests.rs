// =====================================================================================================================
// dip79 "buy_alt" / "buy_alt_ab" tests (ps79_alt.rs; the pure part: src/buy_alt.rs)
//  * the keys and their refusals
//  * THE BYTE TABLE: the exact size of a T2 / re-arm buy with 0 / 8 / 12 / 14 / 15 / 16 holder floors, with and without the lookup
//    table, for today's wallet (through the guard's allowlist) and a compiled-in one, with the launch's buyback fee recipient in the
//    table or not: how many floors fit (the numbers of BUILD.md / START_dip79.md)
//  * the table changes NOTHING but where the keys come from: the same instructions on the same accounts with the same signer /
//    writable flags; the wallet, every invoked program, the tip account, the mint / curve accounts and every holder floor account stay
//    static keys
//  * the engine's handling: read -> check -> on; refused aloud (missing address, deactivated, extension not rooted yet, not a table, the RPC
//    down at the first read); an RPC error on a re-read changes nothing; a table that turns bad is switched off; null = off; the A/B
//    rule (bit 1 of the window id), the loaded-data rule, the marks on landing / fill records, the A/B counts
//  * THE REAL SENDER THREAD (dry): no key = the bytes of a dip78 try and no field; the table: "alt": true and exactly the bytes saved;
//    the A/B: by window; a CROWDEXIT2 window with the table carries 12 floors
//  * GOLDEN: "buy_alt" / "buy_alt_ab" (and every dip79 key at once) = the dip63 digest once the dip79 records / lines / parts are cut
// =====================================================================================================================
use super::*;
use super::super::ps43_guard::{self as g43m, HSet};
use super::super::ps79_cx2::{self, Hold, D79_TESTS};
use super::super::ps68_cx::CxLive;
use super::super::dip65_tests::{cut_key, golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use super::super::dip63_golden_tests as gold;
use arbx::crowdexit as cxr;

const USER: Pk = [0x5Au8; 32];
const TABLE: &str = "BuyA1tTab1e11111111111111111111111111111111";
const ALLOW: &str = "GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp";

fn ctx(extra: &[&str]) -> (PsLive, crossbeam_channel::Receiver<Out>) {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4", "--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
    let (p, _atx, orx) = PsLive::for_test(cfg, USER);
    let _ = drain(&orx);
    (p, orx)
}
fn drain(orx: &crossbeam_channel::Receiver<Out>) -> (Vec<serde_json::Value>, Vec<String>) {
    let (mut r, mut l) = (Vec::new(), Vec::new());
    for o in orx.try_iter() { match o { Out::Rec(v) => r.push(v), Out::Line(x) => l.push(x) } }
    (r, l)
}
/// a table account as the chain holds it: `addrs`, last extended in `ext` (it then held `start`), authority / frozen, deactivation
fn table(key: Pk, addrs: &[Pk], ext: u64, start: u8, frozen: bool, deact: u64) -> ba::Table {
    ba::Table { key, deactivation_slot: deact, last_extended_slot: ext, last_extended_start: start, authority: (!frozen).then_some([9u8; 32]), addrs: addrs.to_vec() }
}
fn addrs_of(user: &Pk, allow: Option<Pk>, bb: &[Pk]) -> Vec<Pk> { ba::tool_list(user, allow, bb).iter().map(|e| e.key).collect() }

#[test]
fn dip79_alt_ctl_parse() {
    let c = ctl_parse(b"{}").unwrap();
    assert!(!c.any && c.errs.is_empty() && c.table == Kv::Absent && c.ab == Kv::Absent);
    // null alone is "off" and silent; "buy_alt_ab" speaks
    let c = ctl_parse(br#"{"buy_alt": null}"#).unwrap();
    assert!(!c.any && c.table == Kv::Val(None));
    let c = ctl_parse(format!(r#"{{"buy_alt": "{TABLE}", "buy_alt_ab": "on"}}"#).as_bytes()).unwrap();
    assert!(c.any && c.errs.is_empty() && c.table == Kv::Val(Some(arbx::tx::pk(TABLE))) && c.ab == Kv::Val(true));
    assert_eq!(ctl_parse(br#"{"buy_alt_ab": "off"}"#).unwrap().ab, Kv::Val(false));
    for (b, k, why) in [(&br#"{"buy_alt": "not base58 !"}"#[..], K_ALT, "base58 address"), (br#"{"buy_alt": 5}"#, K_ALT, "base58 address"), (br#"{"buy_alt": "11111111111111111111111111111111"}"#, K_ALT, "base58 address"),
        (br#"{"buy_alt": "abc"}"#, K_ALT, "base58 address"), (br#"{"buy_alt_ab": true}"#, K_AB, "off | on"), (br#"{"buy_alt_ab": "ab"}"#, K_AB, "off | on")] {
        let c = ctl_parse(b).unwrap();
        assert!(c.any && c.errs.len() == 1 && c.errs[0].0 == k && c.errs[0].1.contains(why), "{:?}", c.errs);
    }
    // the A/B rule: bit 1 of the window id (balanced over every parity A/B)
    assert_eq!((0..8u64).map(ab_table).collect::<Vec<_>>(), vec![false, false, true, true, false, false, true, true]);
    assert_eq!(ba::LOADED_BYTES, 8_312);
    assert_eq!(ll_need(), speed16::LL_MIN, "no start-up measurement in a test: the smallest limit the engine accepts covers the table");
    assert!(12_520_412 + ba::LOADED_BYTES + speed16::LL_PER_TX <= speed16::LL_MIN, "the largest buy measured (speed16) + the table + the per-transaction allowance fit 13 MiB");
}

/// the tests' window, the sender's shape (the dip68 test's token)
fn swin(id: u64, bb: Option<Pk>) -> SWin {
    let mut l = snipe_build::launch_from_target(arbx::tx::pk("7oeUduY1zhUwQ3YdSP9CGDYF8nYzfRdhgqtc6wAbpump"), arbx::tx::pk("3tNPvytXB9yTZLgh5RGdjrXVxHp89vGeCiwx9juqgp7q"));
    if let Some(b) = bb { l.buyback_fee_recipient = b; }
    SWin { id, mint: l.mint, launch: l, st_ns: 0, stop_ns: u64::MAX, en_slot: 10, vsol: 40_000_000_000, vtok: 800_000_000_000_000, fr: 0.0125, pos: (1, 0, 0),
        pace: pl::Pace::new(0, 4, 400_000_000), n: 0, done: false, spend: 650_000_000, rearm: false, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk: None, bd: None, g43: HSet::default(), p46: None, rfl: Default::default(), rg: Default::default(), pd7: None, mh1: None, bt: None, wf1: None }
}
fn hset(n: u8) -> HSet {
    let mut hs = HSet::default();
    for i in 0..n { hs.f[i as usize] = ([0xA0 + i; 32], 9_000_000 + i as u32, [0xB0 + i; 32]); }
    hs.n = n; hs.why = g43m::WHY_OK; hs.t_snap = arbx::fast::mono_ns();
    hs
}
/// the guard of a wide set of 16 (k 4) for a wallet that passes `allow` (None: a compiled-in wallet)
fn guard16(allow: Option<Pk>) -> g43m::G43 {
    g43m::G43 { mode: g43m::Mode::Holders, program: arbx::tx::pk(ps68_cx::PROGRAM_DEF), n: 16, theta: 0.9, max_leavers: 3, min_pct: 0.3, ab: false, allowlist: allow, max_age_ms: 600_000, curve_deep: None, floor_rearm: true }
}

/// THE BYTE TABLE (the run's shape: the tip transfer, the loaded-data limit, CU limit + price): the EXACT serialized size of the buy.
/// A floor costs 37 bytes (32 its account + 1 its index + 4 its floor), the first one 2 more (n, max_viol); an account named through
/// the table saves 31; the table costs 34.
#[test]
fn dip79_buy_bytes_table() {
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let user = key.verifying_key().to_bytes();
    // a compiled-in wallet needs no allowlist account on its guard instruction
    let comp: Pk = snipe_guard::logic::COMPILED[3];
    let lh = GuardEnc { disc: 15, op: 4, acct: false };
    let tip = Some((arbx::tx::pk(send::known_tip_accounts(config::SendKind::Helius)[0]), 1_000_000u64));
    let ll = Some(16_777_216u32);
    let allow = arbx::tx::pk(ALLOW);
    let other_bb: Pk = [0x77; 32];
    let tkey = arbx::tx::pk(TABLE);
    // the size of the buy of wallet `u` (guard: None = the Lighthouse deadline; Some(n) = our guard with n floors), compiled with `alt`
    let size = |u: Pk, allowlist: Option<Pk>, floors: Option<usize>, bb: Option<Pk>, alt: Option<&build::Alt>| -> usize {
        let w = swin(5, bb);
        let hs = hset(16);
        let gix = match floors { None => guard_ix_enc(lh, 461_000_123), Some(n) => guard16(allowlist).ix_ga(u, 461_000_123, &hs, n, None, None) };
        let (mut ixs, _) = att_ixs_fee(u, &w, 1_234_567, 110_000, 50_000, gix, tip);
        speed16::add_ll(&mut ixs, ll);
        let alts: &[&build::Alt] = match &alt { Some(a) => std::slice::from_ref(a), None => &[] };
        let keep: &[Pk] = match (&alt, &tip) { (Some(_), Some(t)) => std::slice::from_ref(&t.0), _ => &[] };
        build::compile_v0(u, &ixs, [9; 32], alts, keep).unwrap().bytes.len() + 65
    };
    // the tables: our wallet's (the 8 required + the System program + the allowlist + the default buyback recipient)
    let view_of = |u: &Pk, al: Option<Pk>| ba::View::new(&table(tkey, &addrs_of(u, al, &[]), 100, 0, true, u64::MAX), u, &al.into_iter().collect::<Vec<_>>(), 132).unwrap();
    let (v_al, v_comp) = (view_of(&user, Some(allow)), view_of(&comp, None));
    let dbb = *snipe::DEFAULT_BUYBACK;
    let mut rows: Vec<String> = Vec::new();
    let mut row = |name: &str, got: usize, want: usize| { rows.push(format!("{name}: {got} bytes{}", if got > 1232 { " (DOES NOT FIT 1,232)" } else { "" })); assert_eq!(got, want, "{name}"); };
    // ---- the plain T2 / re-arm try (the Lighthouse deadline)
    row("plain buy (Lighthouse), no table", size(user, None, None, None, None), 901);
    row("plain buy (Lighthouse), table (the launch's buyback recipient not in it)", size(user, None, None, Some(other_bb), Some(v_al.for_buyback(&other_bb))), 901 - 8 * 31 + 34);
    row("plain buy (Lighthouse), table + buyback recipient", size(user, None, None, None, Some(v_al.for_buyback(&dbb))), 901 - 9 * 31 + 34);
    // ---- our guard, TODAY'S WALLET (not compiled in: the allowlist account on every guard try)
    for (n, no_table, with_table, with_bb) in [(0usize, 933usize, 688usize, 657usize), (8, 1231, 986, 955), (12, 1379, 1134, 1103), (14, 1453, 1208, 1177), (15, 1490, 1245, 1214), (16, 1527, 1282, 1251)] {
        row(&format!("guard via the allowlist, {n:>2} floors, no table"), size(user, Some(allow), Some(n), None, None), no_table);
        row(&format!("guard via the allowlist, {n:>2} floors, table"), size(user, Some(allow), Some(n), Some(other_bb), Some(v_al.for_buyback(&other_bb))), with_table);
        row(&format!("guard via the allowlist, {n:>2} floors, table + buyback recipient"), size(user, Some(allow), Some(n), None, Some(v_al.for_buyback(&dbb))), with_bb);
        assert_eq!((no_table - with_table, no_table - with_bb), (9 * 31 - 34, 10 * 31 - 34), "the table takes 9 accounts (10 with the buyback recipient) out of the message");
        if n > 0 { assert_eq!(no_table, 933 + 2 + 37 * n, "37 bytes a floor"); }
    }
    // ---- our guard, a COMPILED-IN wallet (no allowlist account: 33 bytes less without the table, 2 less with it)
    for (n, no_table, with_table, with_bb) in [(0usize, 900usize, 686usize, 655usize), (8, 1198, 984, 953), (12, 1346, 1132, 1101), (14, 1420, 1206, 1175), (15, 1457, 1243, 1212), (16, 1494, 1280, 1249)] {
        row(&format!("guard, compiled wallet, {n:>2} floors, no table"), size(comp, None, Some(n), None, None), no_table);
        row(&format!("guard, compiled wallet, {n:>2} floors, table"), size(comp, None, Some(n), Some(other_bb), Some(v_comp.for_buyback(&other_bb))), with_table);
        row(&format!("guard, compiled wallet, {n:>2} floors, table + buyback recipient"), size(comp, None, Some(n), None, Some(v_comp.for_buyback(&dbb))), with_bb);
    }
    // the group-A byte (guard v0.5's second threshold): one byte more while group A is a real part of the floors
    let w = swin(5, None);
    let g2 = guard16(Some(allow)).ix_ga(user, 461_000_123, &hset(16), 15, None, Some((8, 2)));
    let (mut ixs, _) = att_ixs_fee(user, &w, 1_234_567, 110_000, 50_000, g2, tip);
    speed16::add_ll(&mut ixs, ll);
    let a = v_al.for_buyback(&dbb);
    row("guard via the allowlist, 15 floors + group A, table + buyback recipient", build::compile_v0(user, &ixs, [9; 32], &[a], &[tip.unwrap().0]).unwrap().bytes.len() + 65, 1215);
    for r in &rows { eprintln!("dip79 buy bytes | {r}"); }
    // ---- HOW MANY FIT: the sender's own loop (try_ixs_k79) on a 16-member set, the program's cap 12 (v0.4) and 16 (v0.5)
    let fit = |u: Pk, allowlist: Option<Pk>, cap: usize, bb: Option<Pk>, alt: Option<&build::Alt>| -> (usize, usize, usize) {
        let w = swin(5, bb);
        let g = guard16(allowlist);
        let hs = hset(16);
        let alts: &[&build::Alt] = match &alt { Some(a) => std::slice::from_ref(a), None => &[] };
        let keep: &[Pk] = match (&alt, &tip) { (Some(_), Some(t)) => std::slice::from_ref(&t.0), _ => &[] };
        let gt = g43m::try_ixs_k79(Some(&g), w.id, false, false, &hs, arbx::fast::mono_ns(), u, 461_000_123, [9; 32], None, cap, None, alts, keep, |d| guard_ix_enc(lh, d),
            |gix| { let (mut i, r) = att_ixs_fee(u, &w, 1_234_567, 110_000, 50_000, gix, tip); speed16::add_ll(&mut i, ll); (i, r) });
        let raw = build::sign(&build::compile_v0(u, &gt.ixs, [9; 32], alts, keep).unwrap(), &key);
        assert!(gt.used && raw.len() <= 1232);
        (gt.nf, gt.dropped, raw.len())
    };
    let fits: Vec<(&str, (usize, usize, usize), (usize, usize, usize))> = vec![
        ("today's wallet, no table: program cap 12", fit(user, Some(allow), 12, None, None), (8, 8, 1231)),
        ("today's wallet, no table: program cap 16", fit(user, Some(allow), 16, None, None), (8, 8, 1231)),
        ("today's wallet, table: program cap 12 (v0.4)", fit(user, Some(allow), 12, Some(other_bb), Some(v_al.for_buyback(&other_bb))), (12, 4, 1134)),
        ("today's wallet, table + buyback recipient: program cap 12 (v0.4)", fit(user, Some(allow), 12, None, Some(v_al.for_buyback(&dbb))), (12, 4, 1103)),
        ("today's wallet, table: program cap 16 (v0.5)", fit(user, Some(allow), 16, Some(other_bb), Some(v_al.for_buyback(&other_bb))), (14, 2, 1208)),
        ("today's wallet, table + buyback recipient: program cap 16 (v0.5)", fit(user, Some(allow), 16, None, Some(v_al.for_buyback(&dbb))), (15, 1, 1214)),
        ("compiled wallet, table: program cap 16 (v0.5)", fit(comp, None, 16, Some(other_bb), Some(v_comp.for_buyback(&other_bb))), (14, 2, 1206)),
        ("compiled wallet, table + buyback recipient: program cap 16 (v0.5)", fit(comp, None, 16, None, Some(v_comp.for_buyback(&dbb))), (15, 1, 1212)),
    ];
    for (name, got, want) in &fits { eprintln!("dip79 floors that fit | {name}: {} floors carried, {} dropped, {} bytes", got.0, got.1, got.2); assert_eq!(got, want, "{name}"); }
    // 16 floors never fit a v0 transaction next to our buy: the best case is 17 bytes over
    assert_eq!(1249 - 1232, 17);
}

/// THE TABLE CHANGES ONLY WHERE THE KEYS COME FROM: the signed transaction with the table resolves to the same instructions on the same
/// accounts, each with the same signer / writable flag; what must stay static stays static
#[test]
fn dip79_alt_same_transaction_semantics() {
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let user = key.verifying_key().to_bytes();
    let allow = arbx::tx::pk(ALLOW);
    let tip = Some((arbx::tx::pk(send::known_tip_accounts(config::SendKind::Helius)[0]), 1_000_000u64));
    let tkey = arbx::tx::pk(TABLE);
    // a table with MORE than the engine may take: a holder floor account, the mint, the curve, the tip account, pump itself
    let w = swin(5, None);
    let hs = hset(12);
    let mut addrs = addrs_of(&user, Some(allow), &[]);
    addrs.extend([hs.f[0].0, hs.f[5].0, w.mint, w.launch.bonding_curve, tip.unwrap().0, *snipe::PUMP, arbx::pda::ata(&user, &w.mint, &arbx::pda::TOKEN_2022)]);
    let t = table(tkey, &addrs, 100, 0, false, u64::MAX);
    let view = ba::View::new(&t, &user, &[allow], 132).unwrap();
    let gix = guard16(Some(allow)).ix_ga(user, 461_000_123, &hs, 12, None, None);
    let (mut ixs, _) = att_ixs_fee(user, &w, 1_234_567, 110_000, 50_000, gix, tip);
    speed16::add_ll(&mut ixs, Some(16_777_216));
    let alt = view.for_buyback(&w.launch.buyback_fee_recipient);
    let raw0 = build::sign(&build::compile_v0(user, &ixs, [9; 32], &[], &[]).unwrap(), &key);
    let raw1 = build::sign(&build::compile_v0(user, &ixs, [9; 32], &[alt], &[tip.unwrap().0]).unwrap(), &key);
    assert!(raw0.len() > 1232 && raw1.len() == 1103, "{} -> {}", raw0.len(), raw1.len());
    let (t0, u0) = arbx::tx::parse_wire(&raw0).unwrap();
    let (t1, u1) = arbx::tx::parse_wire(&raw1).unwrap();
    assert_eq!((u0, u1), (raw0.len(), raw1.len()));
    let tbl = Arc::new(t.addrs.clone());
    let (k0, k1) = (t0.resolve(|_| None).unwrap(), t1.resolve(|k| (*k == tkey).then(|| tbl.clone())).unwrap());
    assert_eq!((t0.lookups.len(), t1.lookups.len()), (0, 1));
    assert_eq!(t1.lookups[0].table, tkey);
    // every instruction: the same program, the same accounts in the same order, each with the same flags, the same data
    assert_eq!(t0.ixs.len(), t1.ixs.len());
    for (a, b) in t0.ixs.iter().zip(&t1.ixs) {
        assert_eq!(k0[a.program as usize], k1[b.program as usize]);
        assert_eq!(a.data, b.data);
        assert_eq!(a.accounts.len(), b.accounts.len());
        for (x, y) in a.accounts.iter().zip(&b.accounts) {
            assert_eq!(k0[*x as usize], k1[*y as usize]);
            assert_eq!((t0.is_writable(*x as usize), (*x as usize) < t0.num_signers as usize), (t1.is_writable(*y as usize), (*y as usize) < t1.num_signers as usize), "{}", b58(&k0[*x as usize]));
        }
    }
    // loaded from the table: exactly the 8 required + the allowlist + the launch's buyback recipient
    let loaded: Vec<Pk> = k1[t1.keys.len()..].to_vec();
    let mut want: Vec<Pk> = ba::required(&user).iter().map(|e| e.key).collect();
    want.extend([allow, w.launch.buyback_fee_recipient]);
    assert_eq!(loaded.len(), 10);
    for k in &want { assert!(loaded.contains(k), "{}", b58(k)); }
    assert_eq!((t1.lookups[0].writable.len(), t1.lookups[0].readonly.len()), (3, 7), "our WSOL account, our volume accumulator, the buyback recipient | the 6 fixed + the allowlist");
    // STATIC whatever the table holds: the wallet, every top-level program (the System program: the tip transfer invokes it), the tip
    // account, the mint, the curve and its token accounts, our token account, every holder floor account
    let stat = &t1.keys;
    let bc = w.launch.bonding_curve;
    for k in [user, arbx::tx::COMPUTE_BUDGET, arbx::tx::pk(ps68_cx::PROGRAM_DEF), *arbx::pda::ATA_PROGRAM, *snipe::PUMP, *arbx::pda::SYSTEM_PROGRAM, tip.unwrap().0, w.mint, bc,
        arbx::pda::ata(&bc, &w.mint, &arbx::pda::TOKEN_2022), arbx::pda::ata(&bc, &snipe_build::WSOL, &arbx::pda::TOKEN_PROGRAM), arbx::pda::ata(&user, &w.mint, &arbx::pda::TOKEN_2022)] {
        assert!(stat.contains(&k), "{} must stay a static key", b58(&k));
    }
    for i in 0..12 { assert!(stat.contains(&hs.f[i].0), "holder floor {i} stays static"); }
    assert_eq!(stat.len(), 12 + 12);
    // the send path's own check still finds the tip (a tip behind a table would not count)
    assert!(send::tip_paid(&t1, &[tip.unwrap().0]) == 1_000_000);
    // a try WITHOUT a tip: the System program is only handed to the token program's CPI: it may come from the table too
    let (ixs2, _) = att_ixs_fee(user, &w, 1_234_567, 110_000, 50_000, guard_ix_enc(GuardEnc { disc: 15, op: 4, acct: false }, 461_000_123), None);
    let m2 = build::compile_v0(user, &ixs2, [9; 32], &[alt], &[]).unwrap();
    let (t2, _) = arbx::tx::parse_wire(&build::sign(&m2, &key)).unwrap();
    assert!(!t2.keys.contains(&*arbx::pda::SYSTEM_PROGRAM) && t2.lookups[0].readonly.len() == 7, "6 fixed + the System program (no guard: no allowlist)");
}

/// THE ENGINE'S HANDLING of the key: read, check, on; every refusal aloud with the tries left as they are; re-reads; off; the A/B and
/// the loaded-data rule; the marks on landing / fill records and the A/B counts
#[test]
fn dip79_alt_load_refuse_reread_ab_and_records() {
    let _b = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = D79_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, orx) = ctx(&[]);
    let _h = Hold::take();
    let tkey = arbx::tx::pk(TABLE);
    let good = addrs_of(&USER, None, &[[0x61; 32]]);
    // nothing in the file: nothing at all
    p.alt79_apply(ctl_parse(b"{}"), "t");
    p.alt79_apply(ctl_parse(br#"{"buy_alt": null}"#), "t");
    assert!(!p.alt79.used && drain(&orx).0.is_empty() && p.alt79_status().is_empty() && p.alt79_finish().is_none() && p.alt79_fs().is_none());
    assert!(for_try(2, None, || true).is_none());
    // the key: the change record, a read starts, the tries stay WITHOUT the table until it is read and checked
    p.alt79_apply(ctl_parse(format!(r#"{{"buy_alt": "{TABLE}"}}"#).as_bytes()), "t");
    let (r, l) = drain(&orx);
    assert!(r.iter().any(|x| x["ev"] == "presend_live_ledger_mode" && x["ok"] == true && x["dip79"][K_ALT] == TABLE && x["was"]["dip79"][K_ALT].is_null()), "{r:?}");
    assert!(l.iter().any(|x| x.contains("PRESEND LIVE LEDGER MODES dip79") && x.contains("reading the table")), "{l:?}");
    assert!(p.alt79.st == St::Reading && p.alt79.reads == 1 && for_try(2, None, || true).is_none());
    // REFUSED: a required address missing
    p.alt79_set_read(Ok((table(tkey, &good[1..], 100, 0, false, u64::MAX), 500)));
    let (r, l) = drain(&orx);
    assert!(matches!(&p.alt79.st, St::Refused(e) if e.contains("lacks 1 of the 8") && e.contains("pump global")), "{:?}", p.alt79.st);
    assert!(r.iter().any(|x| x["ev"] == "buy_alt_table" && x["ok"] == false && x["was_on"] == false) && r.iter().any(|x| x["ev"] == "presend_live_ledger_mode" && x["ok"] == false && x["key"] == K_ALT && x["dip79"] == true), "{r:?}");
    assert!(l.iter().any(|x| x.contains("\"buy_alt\" REFUSED") && x.contains("the tries stay without a table")), "{l:?}");
    assert!(for_try(2, None, || true).is_none());
    // the same answer again (the 30 s re-read): said once
    p.alt79_set_read(Ok((table(tkey, &good[1..], 100, 0, false, u64::MAX), 600)));
    assert!(drain(&orx).0.is_empty());
    // REFUSED: its extension (slot 700) is not ROOT_MARGIN = 32 slots behind the FINALIZED slot of the read yet (a block producer
    // drops a try whose table extension is not rooted on it: measured, rehearsal_v05_localnet.txt). Said once while it waits; then ON
    p.alt79_set_read(Ok((table(tkey, &good, 700, 0, false, u64::MAX), 700)));
    assert!(matches!(&p.alt79.st, St::Refused(e) if e.contains("usable only from finalized slot 732")), "{:?}", p.alt79.st);
    assert!(drain(&orx).0.iter().any(|x| x["ev"] == "presend_live_ledger_mode" && x["ok"] == false && x["key"] == K_ALT));
    p.alt79_set_read(Ok((table(tkey, &good, 700, 0, false, u64::MAX), 731)));
    assert!(matches!(&p.alt79.st, St::Refused(_)) && drain(&orx).0.is_empty() && for_try(2, None, || true).is_none(), "one slot short: still refused, said once");
    // a FROZEN table that still waits for its margin is read again in 30 s, not in 10 min
    p.alt79_set_read(Ok((table(tkey, &good, 700, 0, true, u64::MAX), 731)));
    assert!(matches!(&p.alt79.st, St::Refused(_)) && p.alt79.next_read.is_some_and(|t| t <= Instant::now() + RECHECK), "{:?}", p.alt79.st);
    let _ = drain(&orx);
    p.alt79_set_read(Ok((table(tkey, &good, 700, 0, false, u64::MAX), 732)));
    let (r, l) = drain(&orx);
    assert!(p.alt79.is_on() && p.alt79.loads == 1);
    let rec = r.iter().find(|x| x["ev"] == "buy_alt_table" && x["ok"] == true).expect("the load record");
    assert_eq!((rec["table"].as_str(), rec["n_addrs"].as_u64(), rec["frozen"].as_bool(), rec["slot"].as_u64(), rec["taken"].as_array().map(|a| a.len()), rec["other"].as_array().map(|a| a.len())),
        (Some(TABLE), Some(11), Some(false), Some(732), Some(9), Some(2)), "8 required + the System program taken; the two buyback recipients as extras: {rec}");
    assert!(l.iter().any(|x| x.contains("BUY-ALT ON") && x.contains("NOT frozen") && x.contains("re-read every 30 s")), "{l:?}");
    let t = for_try(2, None, || true).expect("a table in use");
    assert!(t.table && t.alt(&[0x61; 32]).unwrap().index.len() == 10 && t.alt(&[0x99; 32]).unwrap().index.len() == 9);
    assert!(for_try(2, None, || false).is_none(), "another kind of try never");
    // the engine's own feed cache knows the table (its own tries resolve)
    let mut own = arbx::tx::Tx { lookups: vec![arbx::tx::Lookup { table: tkey, writable: vec![6], readonly: vec![0] }], ..Default::default() };
    assert!(crate::altc::fill(&mut own) && own.loaded == Some((vec![good[6]], vec![good[0]])), "{:?}", own.loaded);
    // a re-read: the same table = nothing; an RPC error = nothing (the tries keep the table)
    p.alt79_set_read(Ok((table(tkey, &good, 700, 0, false, u64::MAX), 900)));
    assert!(drain(&orx).0.is_empty());
    // the same table answered by an RPC that is far BEHIND (finalized slot 705 < 732): finality does not go back, nothing changes
    p.alt79_set_read(Ok((table(tkey, &good, 700, 0, false, u64::MAX), 705)));
    assert!(p.alt79.is_on() && drain(&orx).0.is_empty() && p.alt79.table.as_ref().is_some_and(|x| x.1 == 900));
    // THE TABLE IS EXTENDED WHILE IN USE (one more buyback recipient, slot 2000): the tries keep the table with what it held before;
    // the new address joins only ROOT_MARGIN finalized slots later (a re-read of the SAME account: the usable part changed)
    let mut more = good.clone();
    more.push([0x62; 32]);
    let n0 = good.len() as u8;
    p.alt79_set_read(Ok((table(tkey, &more, 2_000, n0, false, u64::MAX), 2_010)));
    let (r, _) = drain(&orx);
    assert!(p.alt79.is_on() && r.iter().any(|x| x["ev"] == "buy_alt_table" && x["ok"] == true && x["reload"] == true && x["n_addrs"] == 12 && x["other"].as_array().map(|a| a.len()) == Some(2)), "{r:?}");
    assert_eq!(for_try(2, None, || true).unwrap().alt(&[0x62; 32]).unwrap().index.len(), 9, "the new recipient is not usable yet: the base view");
    p.alt79_set_read(Ok((table(tkey, &more, 2_000, n0, false, u64::MAX), 2_031)));
    assert!(drain(&orx).0.is_empty());
    p.alt79_set_read(Ok((table(tkey, &more, 2_000, n0, false, u64::MAX), 2_032)));
    let (r, _) = drain(&orx);
    assert!(r.iter().any(|x| x["ev"] == "buy_alt_table" && x["reload"] == true && x["other"].as_array().map(|a| a.len()) == Some(3)), "{r:?}");
    assert_eq!(for_try(2, None, || true).unwrap().alt(&[0x62; 32]).unwrap().index.len(), 10, "rooted long enough: taken by index");
    // back to the first table for the rest of the test
    p.alt79_set_read(Ok((table(tkey, &good, 700, 0, false, u64::MAX), 2_100)));
    let _ = drain(&orx);
    p.alt79_set_read(Err(Bad::Rpc("timed out".into())));
    assert!(p.alt79.is_on() && p.alt79.read_errs == 1 && drain(&orx).0.is_empty() && for_try(2, None, || true).is_some());
    // THE A/B: windows with bit 1 of their id set carry the table, the others do not; both are marked
    p.alt79_apply(ctl_parse(format!(r#"{{"buy_alt": "{TABLE}", "buy_alt_ab": "on"}}"#).as_bytes()), "t");
    let (r, _) = drain(&orx);
    assert!(r.iter().any(|x| x["ok"] == true && x["dip79"][K_AB] == "on" && x["was"]["dip79"][K_AB] == "off"), "{r:?}");
    assert_eq!((0..8u64).map(|w| for_try(w, None, || true).unwrap().table).collect::<Vec<_>>(), vec![false, false, true, true, false, false, true, true]);
    // the marks: the try record's field, then its landing and its fill
    let (s_with, s_without, s_none) = ([0x71u8; 64], [0x72u8; 64], [0x73u8; 64]);
    let mut rec = serde_json::json!({"ev": "presend_attempt"});
    for_try(2, None, || true).unwrap().note(&s_with, &mut rec);
    assert_eq!(rec["alt"], true);
    let mut rec = serde_json::json!({"ev": "presend_attempt"});
    for_try(4, None, || true).unwrap().note(&s_without, &mut rec);
    assert_eq!(rec["alt"], false);
    let mut land = serde_json::json!({"ev": "presend_attempt_land", "res": "6042", "send_slot": 50, "slot": 50, "idx": 120});
    p.alt79_land(&mut land, &s_with);
    let mut land2 = serde_json::json!({"ev": "presend_attempt_land", "res": "ok", "send_slot": 50, "slot": 51, "idx": 30});
    p.alt79_land(&mut land2, &s_without);
    let mut land3 = serde_json::json!({"ev": "presend_attempt_land", "res": "unseen", "send_slot": 50});
    p.alt79_land(&mut land3, &s_with);
    let mut land4 = serde_json::json!({"ev": "presend_attempt_land", "res": "ok", "send_slot": 50, "slot": 50, "idx": 1});
    p.alt79_land(&mut land4, &s_none);
    assert_eq!((land["alt"].as_bool(), land2["alt"].as_bool(), land3["alt"].as_bool(), land4.get("alt")), (Some(true), Some(false), Some(true), None));
    let mut fill = serde_json::json!({"ev": "presend_live_fill"});
    p.alt79_fill(&mut fill, &s_without);
    assert_eq!(fill["alt"], false);
    let fin = p.alt79_finish().unwrap();
    assert_eq!(fin["ab"]["with"], serde_json::json!({"tries": 9, "landed": 1, "unseen": 1, "same_slot": 1, "same_slot_pct": 100.0, "median_idx": 120, "fills": 0}), "{fin}");
    assert_eq!(fin["ab"]["without"], serde_json::json!({"tries": 5, "landed": 1, "unseen": 0, "same_slot": 0, "same_slot_pct": 0.0, "median_idx": 30, "fills": 1}), "{fin}");
    assert!(p.alt79_status().contains("BUY-ALT") && p.alt79_status().contains("A/B") && p.alt79_fs().unwrap()["state"] == "on");
    // the loaded-data rule: a try whose own limit would not cover the table goes without it (counted); the limit's need
    live_put(Some(Arc::new(AltLive { view: ba::View::new(&table(tkey, &good, 700, 0, false, u64::MAX), &USER, &[], 732).unwrap(), ab: false, ll_need: 14 << 20 })));
    assert!(!for_try(2, Some(13 << 20), || true).unwrap().table && for_try(2, Some(14 << 20), || true).unwrap().table && for_try(2, None, || true).unwrap().table);
    assert_eq!(tries_n()[2], 1);
    // the guard allowlist in force joins the view at the next tick (the table must hold it)
    let allow = arbx::tx::pk(ALLOW);
    let with_al = addrs_of(&USER, Some(allow), &[]);
    p.alt79_set_read(Ok((table(tkey, &with_al, 700, 0, true, u64::MAX), 950)));
    let (r, l) = drain(&orx);
    assert!(r.iter().any(|x| x["ev"] == "buy_alt_table" && x["ok"] == true && x["reload"] == true && x["frozen"] == true) && l.iter().any(|x| x.contains("BUY-ALT RELOADED") && x.contains("FROZEN")), "{r:?} {l:?}");
    assert_eq!(for_try(2, None, || true).unwrap().alt(&[0x99; 32]).unwrap().index.len(), 9);
    p.cx68.allowlist = Some(allow);
    p.alt79_tick();
    assert_eq!(for_try(2, None, || true).unwrap().alt(&[0x99; 32]).unwrap().index.len(), 10, "the allowlist account by index");
    // SWITCHED OFF ALOUD: the table reads deactivated
    p.alt79_set_read(Ok((table(tkey, &with_al, 700, 0, false, 1_000), 1_001)));
    let (r, l) = drain(&orx);
    assert!(matches!(&p.alt79.st, St::Refused(e) if e.contains("DEACTIVATED")) && for_try(2, None, || true).is_none());
    assert!(r.iter().any(|x| x["ev"] == "buy_alt_table" && x["ok"] == false && x["was_on"] == true) && l.iter().any(|x| x.contains("SWITCHED OFF")), "{r:?} {l:?}");
    // a good read later: on again; the account gone (closed): off again
    p.alt79_set_read(Ok((table(tkey, &with_al, 700, 0, true, u64::MAX), 1_100)));
    assert!(p.alt79.is_on());
    p.alt79_set_read(Err(Bad::Table("the account does not exist (missing, or closed)".into())));
    assert!(matches!(&p.alt79.st, St::Refused(e) if e.contains("does not exist")) && for_try(2, None, || true).is_none());
    // the answer for ANOTHER table (the key changed meanwhile) is ignored; null: off, the old value named
    p.alt79_set_read(Ok((table([0x44; 32], &with_al, 700, 0, true, u64::MAX), 1_200)));
    assert!(!p.alt79.is_on());
    let _ = drain(&orx);
    p.alt79_apply(ctl_parse(br#"{"buy_alt": null, "buy_alt_ab": "on"}"#), "t");
    let (r, _) = drain(&orx);
    assert!(p.alt79.st == St::Off && p.alt79.want.is_none() && r.iter().any(|x| x["ok"] == true && x["dip79"][K_ALT].is_null() && x["was"]["dip79"][K_ALT] == TABLE), "{r:?}");
    assert!(p.alt79.meaning().contains("nothing to alternate"));
    // the first read fails at the RPC: refused aloud once, retried
    p.alt79_apply(ctl_parse(format!(r#"{{"buy_alt": "{TABLE}"}}"#).as_bytes()), "t");
    let _ = drain(&orx);
    p.alt79_set_read(Err(Bad::Rpc("connection refused".into())));
    p.alt79_set_read(Err(Bad::Rpc("connection refused".into())));
    let (r, _) = drain(&orx);
    assert_eq!(r.iter().filter(|x| x["ev"] == "buy_alt_table" && x["ok"] == false).count(), 1, "{r:?}");
    assert!(matches!(&p.alt79.st, St::Refused(e) if e.contains("could not be read")) && p.alt79.next_read.is_some());
    // a refused value keeps the old one
    p.alt79_apply(ctl_parse(br#"{"buy_alt": "xx", "buy_alt_ab": 3}"#), "t");
    let (r, l) = drain(&orx);
    assert_eq!(r.iter().filter(|x| x["ok"] == false && x["dip79"] == true).count(), 2, "{r:?}");
    assert!(p.alt79.want == Some(tkey) && l.iter().all(|x| x.contains("the old value stays")), "{l:?}");
}

/// THE REAL SENDER THREAD (dry): without the keys a T2 / re-arm try is dip78's (its bytes, no field); with the table every try says
/// "alt": true and is exactly the saved bytes smaller; with the A/B the windows split by bit 1 of their id; a window with a live wide
/// set carries 12 floors with the table (8 without)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip79_alt_real_sender_dry() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let _d = D79_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    const SLOT: u64 = 79_000_000_000;
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![toml_of("name = \"helius-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n")];
    let paths = send::Paths::new(&pcs, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap().0;
    let mut cfg = gold::gold_cfg();
    cfg.dry = true; cfg.max_per_sec = 2_000; cfg.path_max_per_sec = 2_000;
    let key = SigningKey::from_bytes(&[0x79; 32]);
    let user = key.verifying_key().to_bytes();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), paths.list.iter().map(|p| RouteP { path: p.clone(), fast: None, bucket: send::TokenBucket::new(2_000.0, 500) }).collect());
    let (p, _atx, orx) = PsLive::for_test(cfg.clone(), user);
    let _h = Hold::take();
    let sc = SCfg { cfg, user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([0x5A; 32], Instant::now(), 1_000));
    lat::test_book(SLOT, Some(&["JitoLabs", "JitoLabs", "JitoLabs", "JitoLabs", "JitoLabs", "JitoLabs", "JitoLabs", "JitoLabs"]));
    let (sh, out) = (p.sh.clone(), p.out.clone());
    sh.slot.store(SLOT, Ordering::Relaxed);
    let (atx, _arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    let th = { let sh = sh.clone(); std::thread::spawn(move || sender(sh, sc, out, atx)) };
    let mk = |id: u64, rearm: bool| { let now = arbx::fast::mono_ns(); let mut w = gold::gold_win(id, rearm, None, 0); w.st_ns = now; w.en_slot = SLOT + 7; w.pos = (SLOT, 3, 0); w.pace = pl::Pace::new(now, 40, 400_000_000); w };
    let phase = |ids: &[(u64, bool)]| -> Vec<serde_json::Value> {
        let _ = orx.try_iter().count();
        { let mut g = sh.wins.lock().unwrap(); g.clear(); for (id, ra) in ids { g.push(mk(*id, *ra)); } }
        std::thread::sleep(Duration::from_millis(220));
        sh.wins.lock().unwrap().clear();
        std::thread::sleep(Duration::from_millis(40));
        orx.try_iter().filter_map(|o| o.rec()).filter(|r| r["ev"] == "presend_attempt").collect()
    };
    let ids = [(800u64, false), (801, true), (802, false), (803, true)];
    // (1) NO KEY: dip78's tries: one size, no "alt"
    let r0 = phase(&ids);
    assert!(r0.len() >= 20 && r0.iter().all(|r| r.get("alt").is_none() && r.get("crowdexit2").is_none()), "{} tries", r0.len());
    let b0 = r0[0]["bytes"].as_u64().unwrap();
    assert!(r0.iter().all(|r| r["bytes"] == b0) && b0 == 893, "the plain Lighthouse try with a tip and NO loaded-data limit instruction (901 - 8): {b0}");
    // (2) THE TABLE: our wallet's fixed accounts + the default buyback recipient (the launch's): 9 accounts by index
    let tkey = arbx::tx::pk(TABLE);
    let t = table(tkey, &addrs_of(&user, None, &[]), 100, 0, true, u64::MAX);
    let view = || ba::View::new(&t, &user, &[], 132).unwrap();
    live_put(Some(Arc::new(AltLive { view: view(), ab: false, ll_need: ll_need() })));
    let r1 = phase(&ids);
    assert!(r1.len() >= 20 && r1.iter().all(|r| r["alt"] == true && r["bytes"] == b0 - (9 * 31 - 34)), "{:?}", r1.first());
    assert!(r1.iter().any(|r| r["kind"] == "rearm") && r1.iter().any(|r| r.get("kind").is_none()), "T2 and re-arm windows alike");
    // (3) THE A/B: windows 802 / 803 with the table, 800 / 801 without (dip78's bytes), every try marked
    live_put(Some(Arc::new(AltLive { view: view(), ab: true, ll_need: ll_need() })));
    let r2 = phase(&ids);
    for r in &r2 {
        let with = matches!(r["w"].as_u64(), Some(802) | Some(803));
        assert_eq!((r["alt"].as_bool(), r["bytes"].as_u64()), (Some(with), Some(if with { b0 - 245 } else { b0 })), "{r}");
    }
    for w in 800..804u64 { assert!(r2.iter().filter(|r| r["w"] == w).count() >= 4, "window {w} sent"); }
    // (4) a window with a LIVE WIDE SET (16 members, k 4; the guard instruction without an allowlist account and the try without the
    // loaded-data limit instruction: 41 bytes less than the run's shape): 12 floors with the table (the program's cap), 9 without it
    // (the run's shape: 8); the try says what it carried
    let mut hs = HSet::default();
    for i in 0..16u8 { hs.f[i as usize] = ([0xA0 + i; 32], 9_000_000, [0xB0 + i; 32]); }
    hs.n = 16; hs.why = g43m::WHY_OK; hs.t_snap = arbx::fast::mono_ns();
    let g = g43m::G43 { mode: g43m::Mode::Holders, program: arbx::tx::pk(ps68_cx::PROGRAM_DEF), n: 16, theta: 0.9, max_leavers: 3, min_pct: 0.3, ab: false, allowlist: None, max_age_ms: 600_000, curve_deep: None, floor_rearm: true };
    for id in [802u64, 800] { ps79_cx2::test_live_set(id, Some(Arc::new(CxLive { g: g.clone(), h: hs, nosnap: false, ga: None }))); }
    let r3 = phase(&[(800, false), (802, false)]);
    let (with, without): (Vec<_>, Vec<_>) = r3.iter().partition(|r| r["w"] == 802);
    assert!(with.len() >= 4 && without.len() >= 4);
    for r in &with { assert_eq!((r["alt"].as_bool(), r["crowdexit2"]["n_floors"].as_u64(), r["crowdexit2"]["dropped"].as_u64(), r["crowdexit2"]["cap"].as_u64(), r["crowdexit2"]["set"].as_u64()), (Some(true), Some(12), Some(4), Some(12), Some(16)), "{r}"); assert!(r["bytes"].as_u64().unwrap() <= 1232 && r.get("crowdexit").is_none()); }
    for r in &without { assert_eq!((r["alt"].as_bool(), r["crowdexit2"]["n_floors"].as_u64(), r["crowdexit2"]["dropped"].as_u64()), (Some(false), Some(9), Some(7)), "{r}"); }
    // no allowlist account, no loaded-data limit instruction: 892 + 2 + 37 n bytes without the table (9 floors: 1,227); 12 floors with
    // the table + the buyback recipient: 1,101 - 8 = 1,093
    assert_eq!((without[0]["bytes"].as_u64(), with[0]["bytes"].as_u64()), (Some(1227), Some(1093)));
    assert_eq!(ps79_cx2::carried(&<[u8; 64]>::try_from(bs58::decode(with[0]["sig"].as_str().unwrap()).into_vec().unwrap()).unwrap()), Some((12, 4)));
    sh.stop.store(true, Ordering::SeqCst);
    th.join().unwrap();
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    lat::test_book(0, None);
    let n = tries_n();
    eprintln!("dip79 real sender (dry): no key {} tries at {b0} bytes; table {} tries at {} bytes; A/B {} tries; wide set + table 12 floors at {} bytes, without the table 9 floors at {} bytes; counts with / without {} / {}",
        r0.len(), r1.len(), b0 - 245, r2.len(), with[0]["bytes"], without[0]["bytes"], n[0], n[1]);
    assert!(n[0] > 0 && n[1] > 0 && n[2] == 0);
}

/// the passes with every dip79 record / field / line / part cut
fn cut(p: &[(u8, Vec<String>)]) -> (Vec<(u8, Vec<String>)>, usize) {
    let mut own = 0usize;
    let ps = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") {
            if j.contains("\"dip79\":") || j.contains("\"ev\":\"buy_alt_table\"") || j.contains("\"ev\":\"crowdexit2_live\"") { own += 1; return None; }
            let mut t = j.to_string();
            for k in ["crowdexit2", "alt", "dip79_crowdexit2", "dip79_buy_alt"] { if let Some(x) = cut_key(&t, k) { t = x; } }
            Some(format!("R {t}"))
        }
        else if let Some(j) = l.strip_prefix("F ") { let mut t = j.to_string(); for k in ["dip79_crowdexit2", "dip79_buy_alt"] { if let Some(x) = cut_key(&t, k) { t = x; } } Some(format!("F {t}")) }
        else if l.starts_with("L ") && (l.contains("PRESEND LIVE LEDGER MODES dip79") || l.contains("BUY-ALT ON") || l.contains("BUY-ALT WARNING")) { own += 1; None }
        else if l.starts_with("L ") { let i = [l.find(" | CROWDEXIT2 "), l.find(" | BUY-ALT ")].into_iter().flatten().min(); Some(match i { Some(i) => l[..i].to_string(), None => l.clone() }) }
        else { Some(l.clone()) }
    }).collect())).collect();
    (ps, own)
}

/// GOLDEN: "buy_alt" (a table the harness cannot read: the tries stay as they are) and "buy_alt_ab", alone and with every other dip79
/// key, = the dip63 digest once the dip79 records / fields / lines / parts are cut: no other record moved
#[test]
fn dip79_golden_buy_alt_and_every_dip79_key() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = D79_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _e = rt.enter();
    let _h = Hold::take();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end_matches('}'));
    let p = golden_ra_lines(&with(r#""buy_alt": null"#)).expect("testdata/presend_parity.json");
    assert_eq!(ra_digest(&p).0, DIP63_GOLDEN_RA, "\"buy_alt\": null = absent = dip78 byte for byte");
    let p = golden_ra_lines(&with(r#""buy_alt": null, "buy_alt_ab": "off""#)).unwrap();
    let (ps, own) = cut(&p);
    assert_eq!(ra_digest(&ps).0, DIP63_GOLDEN_RA, "\"buy_alt_ab\": \"off\" ({own} own records)");
    for (name, keys) in [("buy_alt", format!(r#""buy_alt": "{TABLE}""#)), ("buy_alt + A/B", format!(r#""buy_alt": "{TABLE}", "buy_alt_ab": "on""#)),
        ("every dip79 key", format!(r#""buy_alt": "{TABLE}", "buy_alt_ab": "on", "crowdexit2": "log", "crowdexit2_base": "cx", "crowdexit2_n": 8, "crowdexit2_recent": 4, "crowdexit2_k": 3, "crowdexit2_k_a": 3, "crowdexit2_n_a": 8, "guard_max_floors": 16, "crowdexit": "log", "crowdexit_n": 12"#))] {
        let p = golden_ra_lines(&with(&keys)).unwrap();
        let (ps, own) = cut(&p);
        // CROWDEXIT's own log fields / records (dip68) out too in the last case
        let ps: Vec<(u8, Vec<String>)> = ps.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
            if let Some(j) = l.strip_prefix("R ") {
                if j.contains("\"dip68\":") { return None; }
                let mut t = j.to_string();
                for k in ["crowdexit", "dip68_crowdexit"] { if let Some(x) = cut_key(&t, k) { t = x; } }
                Some(format!("R {t}"))
            } else if let Some(j) = l.strip_prefix("F ") { Some(format!("F {}", cut_key(j, "dip68_crowdexit").unwrap_or_else(|| j.to_string())))
            } else if l.starts_with("L ") && l.contains("PRESEND LIVE LEDGER MODES dip68") { None
            } else if l.starts_with("L ") { Some(match l.find(" | CROWDEXIT ") { Some(i) => l[..i].to_string(), None => l.clone() }) } else { Some(l.clone()) }
        }).collect())).collect();
        let (d, n, ..) = ra_digest(&ps);
        eprintln!("dip79 golden, {name}: {n} lines after the cut ({own} dip79 records / lines out), sha256 {d}");
        assert!(own >= 2, "{name}: its change record and line at least");
        assert_eq!(d, DIP63_GOLDEN_RA, "{name} must not change any other record");
    }
    assert!(for_try(2, None, || true).is_none());
    drop(_h);
    assert_eq!(ps79_cx2::max_floors(), 12);
}
