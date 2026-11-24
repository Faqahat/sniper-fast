// ===================================================================================================================
// dip43 C2 tests (ps43_guard.rs): the snipe-guard program on the pre-send tries. OFF (the default): the sender's try is dip42's byte
// for byte (pinned sha256 of a sample signed try); the flags and their refusals; deadline / holders tries <= 1,232 bytes with the
// largest tip / loaded-data-limit shapes, floors dropped from the tail; the CU budget; a missing / stale snapshot signs the deadline
// only; G-A semantics (6:0.9:1 = abort when MORE THAN 1 holder is below) checked against the program's own logic; every abort code
// decoded into guard_abort; the A/B parity; the golden instruction bytes shared with program/snipe-guard's tests.
// ===================================================================================================================
use super::*;
use super::ps43_guard::*;
use snipe_guard::logic as sgl;

const S: u64 = 1_000_000_000;
const PROG: &str = "75hbt6uvDqjPZ9WgFtMhBnTeyHw7cinoHiz4FD2vEz2d"; // [0x5A; 32]

fn args(extra: &[&str]) -> Vec<String> {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    // holders mode needs the true-balance book (the merge's start check)
    if extra.contains(&"holders") { a.extend(["--presend-live-tbal", "on", "--presend-live-fam-log"].iter().map(|s| s.to_string())); }
    a
}
fn cfg(extra: &[&str]) -> Result<Option<Cfg>> { Cfg::from_argv(&args(extra), &arbx::presend::Params::default(), true, 1_000_000_000) }
fn prog() -> Pk { pk(PROG) }
fn g43(extra: &[&str]) -> G43 {
    let mut v = vec!["--presend-live-guard-program", PROG];
    v.extend_from_slice(extra);
    cfg(&v).unwrap().unwrap().g43.unwrap()
}
fn ams() -> Pk { pk("EgxfYgEbruk94yjiWrMa9ex8fS3jeQFLwkrkHg3BtdtR") }
fn helius() -> Vec<Pk> { send::known_tip_accounts(config::SendKind::Helius).iter().map(|a| pk(a)).collect() }
fn launch() -> Launch { snipe_build::launch_from_target(pk("7oeUduY1zhUwQ3YdSP9CGDYF8nYzfRdhgqtc6wAbpump"), pk("3tNPvytXB9yTZLgh5RGdjrXVxHp89vGeCiwx9juqgp7q")) }
fn swin(id: u64, h: HSet) -> SWin {
    let l = launch();
    SWin { id, mint: l.mint, launch: l, st_ns: 0, stop_ns: u64::MAX, en_slot: 10, vsol: 40 * S, vtok: 800_000_000_000_000, fr: 0.0125, pos: (1, 0, 0),
        pace: pl::Pace::new(0, 4, 400_000_000), n: 0, done: false, spend: 400_000_000, rearm: false, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk: None, bd: None, g43: h, p46: None, rfl: Default::default(), rg: Default::default(), pd7: None, mh1: None, bt: None, wf1: None }
}
const LH: GuardEnc = GuardEnc { disc: 15, op: 4, acct: true };
const BH: [u8; 32] = [9u8; 32];
const DEADLINE: u64 = 461_000_123;

/// the sender's try for window `w` through ps43_guard::try_ixs, with dip42's body (attempt_ixs at the fee values, + the loaded-data limit `ll`)
fn sender_try(g: Option<&G43>, w: &SWin, user: Pk, tip: Option<(Pk, u64)>, ll: Option<u32>, now: u64) -> GTry {
    try_ixs(g, w.id, &w.g43, now, user, DEADLINE, BH, |d| guard_ix_enc(LH, d), |gix| {
        let (mut ixs, roles) = att_ixs_fee(user, w, 1_234_567, CU_DEFAULT as u32, 1_000, gix, tip);
        speed16::add_ll(&mut ixs, ll);
        (ixs, roles)
    })
}
fn signed(user_key: &SigningKey, ixs: &[build::Ix]) -> Vec<u8> {
    build::sign(&build::compile_v0(user_key.verifying_key().to_bytes(), ixs, BH, &[], &[]).unwrap(), user_key)
}
fn sha(b: &[u8]) -> String { use sha2::Digest; sha2::Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect() }

/// a snapshot of `n` holders at 4.0%, 3.5%, ... of supply (+ ours, + a dust holder), fresh
fn snap(n: usize, age: Option<u64>) -> Snap {
    let mut h: Vec<(Pk, u64)> = (0..n).map(|i| ([0x40 + i as u8; 32], (40 - 5 * i as u64).max(11) * 1_000_000_000_000)).collect();
    h.push((ams(), 90_000_000_000_000));
    h.push(([0x3F; 32], 9_000_000_000_000)); // 0.9%: below MINPCT 1.0
    Snap { holders: h, age_ms: age, accts: vec![] }
}

#[test]
fn dip43_guard_off_is_dip42_bytes() {
    // no guard flag: the parsed config carries no guard
    let c = cfg(&[]).unwrap().unwrap();
    assert!(c.g43.is_none());
    assert!(cfg(&["--presend-live-guard", "off"]).unwrap().unwrap().g43.is_none());
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let user = key.verifying_key().to_bytes();
    let w = swin(7, HSet::default());
    for (tip, ll) in [(Some((helius()[3], 200_000)), None), (Some((helius()[0], 1_000_000)), Some(13_631_488u32)), (None, None)] {
        // dip42: exactly the expression the dip42 sender ran
        let (mut ref_ixs, ref_roles) = att_ixs_fee(user, &w, 1_234_567, CU_DEFAULT as u32, 1_000, guard_ix_enc(LH, DEADLINE), tip);
        speed16::add_ll(&mut ref_ixs, ll);
        let want = signed(&key, &ref_ixs);
        // dip43 off: the sender's builder
        let gt = sender_try(None, &w, user, tip, ll, 0);
        assert!(!gt.used && gt.nf == 0 && gt.dropped == 0);
        assert_eq!(gt.roles, ref_roles);
        assert_eq!(signed(&key, &gt.ixs), want, "guard off: the try must be dip42's byte for byte");
        // the A/B's Lighthouse arm (even windows) is dip42's too
        let g = g43(&["--presend-live-guard", "deadline", "--presend-live-guard-ab", "on"]);
        let gl = sender_try(Some(&g), &swin(8, HSet::default()), user, tip, ll, 0);
        assert!(!gl.used);
        assert_eq!(signed(&key, &gl.ixs), signed(&key, &{ let (mut x, _) = att_ixs_fee(user, &swin(8, HSet::default()), 1_234_567, CU_DEFAULT as u32, 1_000, guard_ix_enc(LH, DEADLINE), tip); speed16::add_ll(&mut x, ll); x }));
    }
    // the sample try pinned (sha256 of the signed bytes; computed on dip42 = sniper/main f2d41b0f's attempt_ixs): a change to the off
    // path, attempt_ixs or the Lighthouse encoding shows here
    let gt = sender_try(None, &w, user, Some((helius()[3], 200_000)), None, 0);
    let raw = signed(&key, &gt.ixs);
    assert_eq!(raw.len(), DIP42_SAMPLE_LEN);
    assert_eq!(sha(&raw), DIP42_SAMPLE_SHA256);
    assert_eq!(gt.ixs[2].program, pk("L2TExMFKdjpN9kozasaurPirfHy9P8sbXoAN1qA3S95"));
}
/// the dip42 sample try (Lighthouse disc 15 op 4 acct, deadline 461000123, tip 200000 to Helius tip account 3, blockhash 0x09.., key 0x07..)
const DIP42_SAMPLE_LEN: usize = 894;
const DIP42_SAMPLE_SHA256: &str = "a24570a97403289b076d31dcd6cf049356d99a1a0199a234d83bca34fa404e75";

#[test]
fn dip43_guard_flags() {
    let g = g43(&["--presend-live-guard", "deadline"]);
    assert_eq!((g.mode, g.program, g.n, g.theta, g.max_leavers, g.min_pct, g.ab, g.allowlist, g.max_age_ms), (Mode::Deadline, prog(), 6, 0.9, 1, 1.0, false, None, 2_000));
    let h = g43(&["--presend-live-guard", "holders", "--presend-live-guard-holders", "8:0.8:2:0.5", "--presend-live-guard-ab", "on", "--presend-live-guard-max-age-ms", "1500",
        "--presend-live-guard-allowlist", PROG]);
    assert_eq!((h.mode, h.n, h.theta, h.max_leavers, h.min_pct, h.ab, h.allowlist, h.max_age_ms), (Mode::Holders, 8, 0.8, 2, 0.5, true, Some(prog()), 1_500));
    for (a, e) in [
        (&["--presend-live-guard", "deadline"][..], "needs --presend-live-guard-program"),
        (&["--presend-live-guard", "on", "--presend-live-guard-program", PROG][..], "off | deadline | holders"),
        (&["--presend-live-guard-program", PROG][..], "needs --presend-live-guard deadline | holders"),
        (&["--presend-live-guard", "off", "--presend-live-guard-ab", "on"][..], "needs --presend-live-guard deadline | holders"),
        (&["--presend-live-guard", "deadline", "--presend-live-guard-program", "xyz0"][..], "not a base58"),
        (&["--presend-live-guard", "deadline", "--presend-live-guard-program", PROG, "--presend-live-guard-holders", "6:0.9:1:1.0"][..], "needs --presend-live-guard holders"),
        (&["--presend-live-guard", "holders", "--presend-live-guard-program", PROG, "--presend-live-guard-holders", "6:0.9:6:1.0"][..], "MAXLEAVERS must be < N"),
        (&["--presend-live-guard", "holders", "--presend-live-guard-program", PROG, "--presend-live-guard-holders", "11:0.9:1:1.0"][..], "N must be 1..10"),
        (&["--presend-live-guard", "holders", "--presend-live-guard-program", PROG, "--presend-live-guard-holders", "6:1.5:1:1.0"][..], "THETA"),
        (&["--presend-live-guard", "holders", "--presend-live-guard-program", PROG, "--presend-live-guard-holders", "6:0.9"][..], "N:THETA:MAXLEAVERS:MINPCT"),
        (&["--presend-live-guard", "holders", "--presend-live-guard-program", PROG, "--presend-live-guard-max-age-ms", "0"][..], "1..600000"),
        (&["--presend-live-guard", "holders", "--presend-live-guard-program", PROG, "--presend-live-guard-ab", "maybe"][..], "on | off"),
        (&["--presend-live-guard", "deadline", "--presend-live-guard-program", "11111111111111111111111111111111"][..], "system program"),
    ] {
        let err = cfg(a).err().map(|e| format!("{e:#}")).unwrap_or_default();
        assert!(err.contains(e), "{a:?}: {err}");
    }
    // without --presend-live every guard flag is refused
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--presend-live-guard", "deadline"].iter().map(|s| s.to_string()).collect();
    assert!(Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1).err().map(|e| e.to_string()).unwrap_or_default().contains("needs --presend-live"));
    // the start-up flag check knows every flag
    a = args(&["--presend-live-guard", "holders", "--presend-live-guard-program", PROG, "--presend-live-guard-holders", "6:0.9:1:1.0", "--presend-live-guard-ab", "on",
        "--presend-live-guard-allowlist", PROG, "--presend-live-guard-max-age-ms", "2000"]);
    assert!(crate::check_flags(&a).is_ok(), "{:?}", crate::check_flags(&a));
    // the wallet check: compiled wallets need no list, another wallet needs one
    assert!(g.check_wallet(&ams()).is_ok());
    assert!(g.check_wallet(&[1u8; 32]).unwrap_err().to_string().contains("--presend-live-guard-allowlist"));
    assert!(h.check_wallet(&[1u8; 32]).is_ok());
    assert!(g.desc().starts_with("GUARD (dip43 snipe-guard) deadline"));
    assert!(h.desc().contains("abort when more than 2 of the top 8 below 80%"), "{}", h.desc());
}

#[test]
fn dip43_guard_deadline_try() {
    let g = g43(&["--presend-live-guard", "deadline"]);
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let user = ams(); // compiled in: no list account
    let w = swin(3, HSet::default());
    for (tip, ll) in [(Some((helius()[3], 200_000)), None), (Some((helius()[1], 5_000_000)), Some(13_631_488u32))] {
        let gt = sender_try(Some(&g), &w, user, tip, ll, 0);
        assert!(gt.used && gt.nf == 0);
        let gi = &gt.ixs[gt.roles.guard.unwrap() as usize];
        assert_eq!(gi.program, prog());
        assert_eq!(gi.data, [&[sgl::OP_ASSERT, sgl::F_DEADLINE][..], &DEADLINE.to_le_bytes()].concat());
        assert_eq!(gi.accounts.len(), 1);
        assert!(gi.accounts[0].key == user && gi.accounts[0].signer);
        assert_eq!(gt.roles, pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: tip.map(|_| 6) }, "the layout is dip42's");
        let (mut lh, _) = att_ixs_fee(user, &w, 1_234_567, CU_DEFAULT as u32, 1_000, guard_ix_enc(LH, DEADLINE), tip);
        speed16::add_ll(&mut lh, ll);
        let (a, b) = (signed(&key, &gt.ixs).len(), signed(&key, &lh).len());
        assert!(a <= 1232 && a <= b, "snipe-guard deadline {a} bytes vs Lighthouse {b}");
        // the wallet is the fee payer: the guard adds no key (its program replaces Lighthouse's)
        let m = build::compile_v0(user, &gt.ixs, BH, &[], &[]).unwrap();
        let ml = build::compile_v0(user, &lh, BH, &[], &[]).unwrap();
        assert_eq!(m.static_keys, ml.static_keys);
        let rec = g.rec(true, &w.g43, gt.nf, gt.dropped, gi, 0);
        assert_eq!(rec, serde_json::json!({"mode": "deadline", "n_floors": 0, "ix_bytes": 14, "keys": 0}));
    }
    // a wallet not compiled in carries the allowlist account last (+1 key)
    let gl = g43(&["--presend-live-guard", "deadline", "--presend-live-guard-allowlist", "So11111111111111111111111111111111111111112"]);
    let other = SigningKey::from_bytes(&[8u8; 32]);
    let gt = sender_try(Some(&gl), &w, other.verifying_key().to_bytes(), Some((helius()[3], 200_000)), None, 0);
    let gi = &gt.ixs[2];
    assert_eq!(gi.accounts.last().unwrap().key, pk("So11111111111111111111111111111111111111112"));
    assert!(signed(&other, &gt.ixs).len() <= 1232);
    // the A/B: odd windows the guard, even windows Lighthouse
    let gab = g43(&["--presend-live-guard", "deadline", "--presend-live-guard-ab", "on"]);
    assert!(gab.uses(1) && gab.uses(3) && !gab.uses(2) && !gab.uses(4));
    assert_eq!(gab.rec(false, &w.g43, 0, 0, gi, 0), serde_json::json!({"mode": "lighthouse", "arm": "L"}));
}

#[test]
fn dip43_guard_holders_floors_size_and_semantics() {
    let g = g43(&["--presend-live-guard", "holders"]);
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let user = ams();
    let mint = launch().mint;
    let now = 10_000_000_000u64;
    // a fresh snapshot: top 6 >= 1%, ours and the 0.9% holder out, floors = 90% in whole tokens, the holders' Token-2022 ATAs
    let h = g.hset(&snap(8, Some(100)), &user, &mint, now);
    assert_eq!((h.n, h.why), (6, WHY_OK));
    assert_eq!(h.f[0].2, [0x40; 32]);
    assert_eq!(h.f[0].1, 36_000_000, "40M tokens x 0.9");
    assert_eq!(h.f[0].0, arbx::pda::ata(&[0x40; 32], &mint, &arbx::pda::TOKEN_2022));
    assert!(h.f[..6].iter().all(|x| x.2 != user && x.2 != [0x3F; 32]));
    let w = swin(5, h);
    let gt = sender_try(Some(&g), &w, user, Some((helius()[3], 200_000)), None, now);
    assert_eq!((gt.nf, gt.dropped), (6, 0));
    let raw = signed(&key, &gt.ixs);
    assert!(raw.len() <= 1232, "{} bytes", raw.len());
    let gi = &gt.ixs[2];
    assert_eq!(gi.accounts.len(), 7);
    // G-A semantics on the program's own logic: 6:0.9:1 = abort when MORE THAN 1 holder is below (1 below passes, 2 abort)
    let bal = |i: usize| (40 - 5 * i as u64) * 1_000_000_000_000;
    let n_bal = gi.accounts.len() - 1;
    let ok_all = sgl::assert_checks(&gi.data, || Some(DEADLINE), |i| (i < 6).then(|| bal(i)), n_bal);
    assert!(ok_all.is_ok());
    let one = sgl::assert_checks(&gi.data, || Some(DEADLINE), |i| (i < 6).then(|| if i == 0 { 0 } else { bal(i) }), n_bal);
    assert!(one.is_ok(), "one leaver tolerated");
    let two = sgl::assert_checks(&gi.data, || Some(DEADLINE), |i| (i < 6).then(|| if i == 0 || i == 3 { bal(i) * 8 / 10 } else { bal(i) }), n_bal);
    assert_eq!(two.map_err(|f| (f.kind, f.cnt)), Err((sgl::K_FLOORS, 2)), "two leavers abort");
    let rec = g.rec(true, &w.g43, gt.nf, gt.dropped, gi, now);
    assert_eq!((rec["mode"].as_str(), rec["n_floors"].as_u64(), rec["max_viol"].as_u64(), rec["floors"].as_array().map(|a| a.len())), (Some("holders"), Some(6), Some(1), Some(6)));
    // the biggest shape: N 10 with the largest tip and the loaded-data limit: floors dropped from the tail until the try fits
    let g10 = g43(&["--presend-live-guard", "holders", "--presend-live-guard-holders", "10:0.9:1:1.0"]);
    let h10 = g10.hset(&snap(10, Some(100)), &user, &mint, now);
    assert_eq!(h10.n, 10);
    let other = SigningKey::from_bytes(&[8u8; 32]);
    let gl = G43 { allowlist: Some([0x77; 32]), ..g10.clone() };
    for (gg, k) in [(&g10, &key), (&gl, &other)] {
        let u = k.verifying_key().to_bytes();
        let gt = sender_try(Some(gg), &swin(5, h10), u, Some((helius()[1], 5_000_000)), Some(13_631_488), now);
        let n = signed(k, &gt.ixs).len();
        assert!(n <= 1232, "{n} bytes");
        assert!(gt.dropped > 0 && gt.nf < 10 && gt.nf > 1, "nf {} dropped {}", gt.nf, gt.dropped);
        // one more floor would not have fit
        let more = { let (mut x, _) = att_ixs_fee(u, &swin(5, h10), 1_234_567, CU_DEFAULT as u32, 1_000, gg.ix(u, DEADLINE, &h10, gt.nf + 1, None), Some((helius()[1], 5_000_000))); speed16::add_ll(&mut x, Some(13_631_488)); x };
        assert!(signed(k, &more).len() > 1232);
        let r = gg.rec(true, &h10, gt.nf, gt.dropped, &gt.ixs[2], now);
        assert_eq!(r["dropped"].as_u64(), Some(gt.dropped as u64));
        println!("N 10, biggest shape, {}: {} floors fit ({} dropped), {n} bytes", if gg.allowlist.is_some() { "listed wallet" } else { "compiled wallet" }, gt.nf, gt.dropped);
    }
    // shrink: never leaves a check that cannot fail
    assert_eq!((g.shrink(6), g.shrink(3), g.shrink(2)), (5, 2, 0));
}

#[test]
fn dip43_guard_stale_or_missing_snapshot_signs_deadline_only() {
    let g = g43(&["--presend-live-guard", "holders"]);
    let user = ams();
    let mint = launch().mint;
    let now = 10_000_000_000u64;
    // the provider: no book / no snapshot of the mint -> no floors (age None, reason no_snapshot)
    assert!(holders_for_floor(None, &mint, now).age_ms.is_none());
    let mut book = arbx::ps43_book::TBook::new();
    assert!(holders_for_floor(Some(&book), &mint, now).age_ms.is_none());
    // a snapshot 300 ms old: its holders (the curve excluded), largest first, age 300
    let curve = [7u8; 32];
    book.snapshot(mint, curve, &[([1u8; 32], 5_000), (curve, 900_000), ([2u8; 32], 9_000)], 100, now - 300_000_000);
    let s = holders_for_floor(Some(&book), &mint, now);
    assert_eq!(s.age_ms, Some(300));
    assert_eq!(s.holders, vec![([2u8; 32], 9_000), ([1u8; 32], 5_000)]);
    for (sn, why, reason) in [(snap(6, None), WHY_NO_SNAPSHOT, "no_snapshot"), (snap(6, Some(2_001)), WHY_STALE, "stale"), (snap(1, Some(5)), WHY_FEW, "few_holders")] {
        let h = g.hset(&sn, &user, &mint, now);
        assert_eq!(h.why, why);
        let gt = sender_try(Some(&g), &swin(1, h), user, Some((helius()[3], 200_000)), None, now);
        assert_eq!(gt.nf, 0);
        assert_eq!(gt.ixs[2].data.len(), 10, "deadline only");
        assert_eq!(g.rec(true, &h, 0, 0, &gt.ixs[2], now)["reason"], reason);
    }
    // fresh when built, stale when the try signs 2.5 s later (no trade refreshed it): deadline only
    let h = g.hset(&snap(6, Some(100)), &user, &mint, now);
    assert_eq!(g.n_floors(&h, now), 6);
    assert_eq!(g.n_floors(&h, now + 1_850_000_000), 6);
    assert_eq!(g.n_floors(&h, now + 2_000_000_000), 0, "100 ms + 2 s > 2,000 ms");
    let gt = sender_try(Some(&g), &swin(1, h), user, Some((helius()[3], 200_000)), None, now + 2_500_000_000);
    assert_eq!((gt.nf, gt.ixs[2].data.len()), (0, 10));
    assert_eq!(g.rec(true, &h, 0, 0, &gt.ixs[2], now + 2_500_000_000)["reason"], "stale");
    // deadline mode never carries floors
    let gd = g43(&["--presend-live-guard", "deadline"]);
    assert_eq!(gd.n_floors(&h, now), 0);
    assert_eq!(gd.hset(&snap(6, Some(1)), &user, &mint, now).n, 0);
}

/// the guard's CU in the try's CU limit: measured on the built program under LiteSVM (program/snipe-guard-svm compute_units_table:
/// deadline 330, 6 floors 1,445, 8 floors 1,793, curve + 12 floors 2,613; a listed wallet + 1,647 for the PDA check) against the dip42
/// buys' measured max 102.2k CU incl. Lighthouse (onchain REPORT, 425 fills): the default 120,000 limit holds the worst shape
#[test]
fn dip43_guard_cu_fits_the_limit() {
    const BUY_MAX_CU: u64 = 102_200;
    const GUARD_WORST_CU: u64 = 2_613 + 1_647;
    assert!(BUY_MAX_CU + GUARD_WORST_CU < CU_DEFAULT, "{}", BUY_MAX_CU + GUARD_WORST_CU);
    let c = cfg(&["--presend-live-guard", "holders", "--presend-live-guard-program", PROG]).unwrap().unwrap();
    assert_eq!(c.cu_limit as u64, CU_DEFAULT, "the guard does not change the CU limit");
}

#[test]
fn dip43_guard_abort_codes_decoded() {
    let g = g43(&["--presend-live-guard", "holders", "--presend-live-guard-ab", "on"]);
    let code = |f: sgl::Fail| format!("ix2:custom:0x{:x}", sgl::code(f));
    // late: stays "deadline" (as Lighthouse's), decoded
    let (r, j) = reclassify(Some(&g), 1, "deadline".into(), &code(sgl::Fail { kind: sgl::K_DEADLINE, idx: 0, cnt: 0, gap: 2 }));
    assert_eq!(r, "deadline");
    let j = j.unwrap();
    assert_eq!((j["kind"].as_str(), j["gap_bucket"].as_u64(), j["gap"].as_str()), (Some("deadline"), Some(2), Some("2 slots")));
    // floors: its own result, the worst holder's index, how many below, how far
    let (r, j) = reclassify(Some(&g), 3, "deadline".into(), &code(sgl::Fail { kind: sgl::K_FLOORS, idx: 4, cnt: 2, gap: 0 }));
    assert_eq!(r, "guard_abort");
    assert_eq!(j.unwrap(), serde_json::json!({"kind": "floors", "idx": 4, "cnt": 2, "gap_bucket": 0, "gap": "0% held (sold out / closed)", "code": format!("{:#010x}", sgl::code(sgl::Fail { kind: sgl::K_FLOORS, idx: 4, cnt: 2, gap: 0 }))}));
    // auth: the sub-reason named
    let (r, j) = reclassify(Some(&g), 5, "deadline".into(), &code(sgl::Fail::new(sgl::K_AUTH, sgl::A_NOT_LISTED)));
    assert_eq!((r.as_str(), j.unwrap()["sub"].as_str()), ("guard_abort", Some("not_listed")));
    // every kind / sub-reason round-trips through the engine's decoder
    for kind in sgl::K_AUTH..=sgl::K_ADMIN { for idx in 0..16u8 {
        let f = sgl::Fail { kind, idx, cnt: idx % 3, gap: idx % 6 };
        let (r, j) = reclassify(Some(&g), 1, "deadline".into(), &code(f));
        assert_eq!(r, if kind == sgl::K_DEADLINE { "deadline" } else { "guard_abort" });
        let j = j.unwrap();
        assert_eq!((j["idx"].as_u64(), j["cnt"].as_u64(), j["gap_bucket"].as_u64()), (Some(idx as u64), Some((idx % 3) as u64), Some((idx % 6) as u64)));
    } }
    // an unknown code is logged raw; a non-custom failure at the guard is guard_other
    let (r, j) = reclassify(Some(&g), 1, "deadline".into(), "ix2:custom:0x1771");
    assert_eq!((r.as_str(), j.unwrap()["kind"].as_str()), ("guard_abort", Some("unknown")));
    let (r, _) = reclassify(Some(&g), 1, "deadline".into(), "ix2:ie26");
    assert_eq!(r, "guard_other");
    // a Lighthouse try (guard off; the A/B's even windows) is never reclassified; other results never
    assert_eq!(reclassify(None, 1, "deadline".into(), "ix2:custom:0x1771"), ("deadline".to_string(), None));
    assert_eq!(reclassify(Some(&g), 2, "deadline".into(), "ix2:custom:0x1771"), ("deadline".to_string(), None));
    assert_eq!(reclassify(Some(&g), 1, "6042".into(), "ix5:custom:0x179a"), ("6042".to_string(), None));
    // classify still reports any failure at index 2 as "deadline" first (dip42), which reclassify then splits
    let roles = pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) };
    assert_eq!(pl::classify(&code(sgl::Fail { kind: sgl::K_FLOORS, idx: 0, cnt: 2, gap: 1 }), &roles), "deadline");
}

/// the engine's instruction bytes = the program's golden vectors (program/snipe-guard/src/tests.rs golden_bytes)
#[test]
fn dip43_guard_golden_bytes() {
    let hex = |d: &[u8]| d.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let user = ams();
    let gix = guard_ix(prog(), &snipe_guard::client::Guard { deadline: Some(467_582_218), ..Default::default() }, user, None);
    assert_eq!(hex(&gix.data), "54010abdde1b00000000");
    let gix = guard_ix(prog(), &snipe_guard::client::Guard { deadline: Some(467_582_218), floors: vec![([2; 32], 36_000_000), ([3; 32], 27_000_000), ([4; 32], 9_000)], max_viol: 1, ..Default::default() }, user, None);
    assert_eq!(hex(&gix.data), "54050abdde1b000000000301".to_owned() + "00512502" + "c0fc9b01" + "28230000");
    assert_eq!(gix.accounts.iter().map(|m| (m.key, m.signer, m.writable)).collect::<Vec<_>>(), vec![(user, true, false), ([2; 32], false, false), ([3; 32], false, false), ([4; 32], false, false)]);
}

/// dip43c: holders mode floors go on the holder's REAL token account when the book knows it (else its ATA)
#[test]
fn dip43c_floor_on_real_account() {
    let g = g43(&["--presend-live-guard", "holders"]);
    let (user, mint) = (ams(), launch().mint);
    let now = 10_000_000_000u64;
    let mut s = snap(6, Some(5));
    let real = [77u8; 32];
    s.accts = vec![(s.holders[0].0, real)];
    let h = g.hset(&s, &user, &mint, now);
    assert!(h.n >= 2);
    let first = h.f[..h.n as usize].iter().find(|f| f.2 == s.holders[0].0).unwrap();
    assert_eq!(first.0, real, "floor on the real account");
    let other = h.f[..h.n as usize].iter().find(|f| f.2 != s.holders[0].0).unwrap();
    assert_eq!(other.0, arbx::pda::ata(&other.2, &mint, &arbx::pda::TOKEN_2022), "unknown: the ATA");
}

/// dip43c: --presend-live-tbal-src largest needs the book; bad values refused; off by default
#[test]
fn dip43c_tbal_src_flag() {
    assert!(!cfg(&[]).unwrap().unwrap().c43.tbal_largest);
    assert!(cfg(&["--presend-live-tbal-src", "largest"]).is_err(), "needs the book");
    assert!(cfg(&["--presend-live-tbal", "on", "--presend-live-fam-log", "--presend-live-tbal-src", "largest"]).unwrap().unwrap().c43.tbal_largest);
    assert!(cfg(&["--presend-live-tbal", "on", "--presend-live-fam-log", "--presend-live-tbal-src", "maybe"]).is_err());
}

// ---- dip43d: the CURVE band ------------------------------------------------------------------------------------------------------
/// the bound: a curve token account at exactly curve_hi(vtok, d) means a price (1 − d) × the signing price (constant product, price ∝ 1/vtok²)
#[test]
fn dip43d_curve_hi_math() {
    for &(vsol, vtok) in &[(30_000_000_000u64, 1_073_000_000_000_000u64), (45_000_000_000, 715_333_333_333_333), (80_000_000_000, 402_375_000_000_000)] {
        for &d in &[0.35, 0.42, 0.5] {
            let hi = curve_hi(vtok, d);
            let vtok_hi = hi + PUMP_ATA_OFFSET;
            let k = vsol as f64 * vtok as f64;
            let p_sign = vsol as f64 / vtok as f64;
            let p_hi = (k / vtok_hi as f64) / vtok_hi as f64;
            assert!(((p_hi / p_sign) - (1.0 - d)).abs() < 1e-6, "d {d}: ratio {}", p_hi / p_sign);
            assert!(hi > vtok - PUMP_ATA_OFFSET, "the bound is above today's account: a try at the signing price passes");
        }
    }
    assert_eq!(curve_hi(0, 0.42), 0);
}

/// flag: range, needs a guard mode; banner says so
#[test]
fn dip43d_curve_flag() {
    assert!(g43(&["--presend-live-guard", "deadline"]).curve_deep.is_none());
    let g = g43(&["--presend-live-guard", "deadline", "--presend-live-guard-curve-deep", "0.42"]);
    assert_eq!(g.curve_deep, Some(0.42));
    assert!(g.desc().contains("CURVE BAND LIVE") && g.desc().contains("42%"));
    for bad in ["0.01", "0.95", "x"] { assert!(cfg(&["--presend-live-guard-program", PROG, "--presend-live-guard", "deadline", "--presend-live-guard-curve-deep", bad]).is_err(), "{bad}"); }
    assert!(cfg(&["--presend-live-guard-curve-deep", "0.42"]).is_err(), "needs --presend-live-guard deadline | holders");
}

fn band_body(user: Pk, w: &SWin) -> impl Fn(build::Ix) -> (Vec<build::Ix>, pl::Roles) + '_ {
    move |gix: build::Ix| att_ixs_fee(user, w, 1_234_567, CU_DEFAULT as u32, 1_000, gix, None)
}
/// with the band: the A/B's Lighthouse-arm window carries snipe-guard (deadline + band, no floors); the guard arm carries floors + band;
/// the band's account is the curve's token account and the bound sits in the data; without the band: try_ixs byte for byte
#[test]
fn dip43d_band_on_both_arms() {
    let g = g43(&["--presend-live-guard", "holders", "--presend-live-guard-ab", "on", "--presend-live-guard-curve-deep", "0.42"]);
    let user = ams();
    let now = 10_000_000_000u64;
    let h = g.hset(&snap(6, Some(5)), &user, &launch().mint, now);
    let w_g = swin(1, h);
    let w_l = swin(2, h);
    let acct = w_l.launch.assoc_bonding_curve;
    let hi = curve_hi(w_l.vtok, 0.42);
    // Lighthouse arm + band
    let t = try_ixs_c(Some(&g), 2, &w_l.g43, now, user, DEADLINE, BH, Some((acct, hi)), |d| guard_ix_enc(LH, d), band_body(user, &w_l));
    assert!(t.used && t.l_arm && t.nf == 0 && t.curve_hi == Some(hi));
    assert_eq!(t.ixs[2].program, prog());
    assert_eq!(t.ixs[2].accounts[1].key, acct, "the curve's token account right after the wallet");
    assert!(t.ixs[2].data.windows(8).any(|x| x == hi.to_le_bytes()), "the bound in the data");
    // guard arm + band: floors too
    let t = try_ixs_c(Some(&g), 1, &w_g.g43, now, user, DEADLINE, BH, Some((acct, hi)), |d| guard_ix_enc(LH, d), band_body(user, &w_g));
    assert!(t.used && !t.l_arm && t.nf >= 2 && t.curve_hi == Some(hi));
    assert_eq!(t.ixs[2].accounts[1].key, acct);
    // no band: try_ixs (dip43c) byte for byte, both arms
    for (id, w) in [(1u64, &w_g), (2, &w_l)] {
        let a = try_ixs_c(Some(&g), id, &w.g43, now, user, DEADLINE, BH, None, |d| guard_ix_enc(LH, d), band_body(user, w));
        let b = try_ixs(Some(&g), id, &w.g43, now, user, DEADLINE, BH, |d| guard_ix_enc(LH, d), band_body(user, w));
        assert_eq!(a.ixs.iter().map(|i| (i.program, i.data.clone())).collect::<Vec<_>>(), b.ixs.iter().map(|i| (i.program, i.data.clone())).collect::<Vec<_>>());
        assert_eq!((a.used, a.l_arm, a.curve_hi), (b.used, false, None));
    }
    // the Lighthouse arm without the band stays Lighthouse
    let t = try_ixs_c(Some(&g), 2, &w_l.g43, now, user, DEADLINE, BH, None, |d| guard_ix_enc(LH, d), band_body(user, &w_l));
    assert!(!t.used && !t.l_arm);
}

/// a band + 6 floors + the largest tip + the loaded-data limit still fits one packet (floors dropped if not)
#[test]
fn dip43d_band_fits_a_packet() {
    let g = g43(&["--presend-live-guard", "holders", "--presend-live-guard-holders", "10:0.9:1:1.0", "--presend-live-guard-curve-deep", "0.42"]);
    let key = SigningKey::from_bytes(&[3u8; 32]);
    let user = key.verifying_key().to_bytes();
    let now = 10_000_000_000u64;
    let h = g.hset(&snap(10, Some(5)), &user, &launch().mint, now);
    let w = swin(1, h);
    let band = Some((w.launch.assoc_bonding_curve, curve_hi(w.vtok, 0.42)));
    let t = try_ixs_c(Some(&g), 1, &w.g43, now, user, DEADLINE, BH, band, |d| guard_ix_enc(LH, d), |gix| {
        let (mut ixs, roles) = att_ixs_fee(user, &w, 1_234_567, CU_DEFAULT as u32, 1_000, gix, Some((helius()[3], 200_000)));
        speed16::add_ll(&mut ixs, Some(16_777_216));
        (ixs, roles)
    });
    assert!(signed(&key, &t.ixs).len() <= 1232, "{} bytes", signed(&key, &t.ixs).len());
    assert!(t.curve_hi.is_some(), "the band is never dropped, only floors");
}

/// a Lighthouse-arm try that carried snipe-guard: its band abort is decoded; a plain Lighthouse try is not
#[test]
fn dip43d_reclassify_l_arm() {
    let g = g43(&["--presend-live-guard", "holders", "--presend-live-guard-ab", "on", "--presend-live-guard-curve-deep", "0.42"]);
    let code = format!("ix2:custom:0x{:x}", sgl::code(sgl::Fail { kind: sgl::K_CURVE_DEEP, idx: 0, cnt: 0, gap: 3 }));
    let (r, j) = reclassify_sg(Some(&g), 2, true, "deadline".into(), &code);
    assert_eq!((r.as_str(), j.unwrap()["kind"].as_str()), ("guard_abort", Some("curve_deep")));
    assert_eq!(reclassify_sg(Some(&g), 2, false, "deadline".into(), "ix2:custom:0x1771"), ("deadline".to_string(), None));
    let s = [9u8; 64];
    assert!(!sg_l_has(&s)); sg_l_note(&s); assert!(sg_l_has(&s));
}

/// the hot switch: control key "curve_deep" live | log
#[test]
fn dip43d_ctl_key() {
    assert_eq!(ps43::ctl43_parse(br#"{"curve_deep": "log"}"#).unwrap().curve_deep, Some(false));
    assert_eq!(ps43::ctl43_parse(br#"{"curve_deep": "live"}"#).unwrap().curve_deep, Some(true));
    assert_eq!(ps43::ctl43_parse(br#"{}"#).unwrap().curve_deep, None);
    assert!(ps43::ctl43_parse(br#"{"curve_deep": "off"}"#).is_err());
}

/// dip43f --presend-live-guard-floor-kinds t2: a re-arm window's try = snipe-guard deadline + band, no floors; a T2 window keeps its floors;
/// `all` (the default) = dip43e (floors on both); the flag needs holders mode; the banner says so
#[test]
fn dip43f_floor_kinds_t2() {
    let user = ams();
    let now = 10_000_000_000u64;
    let g = g43(&["--presend-live-guard", "holders", "--presend-live-guard-curve-deep", "0.42", "--presend-live-guard-floor-kinds", "t2"]);
    assert!(!g.floor_rearm && g.desc().contains("FLOORS ON T2 WINDOWS ONLY"));
    let h = g.hset(&snap(6, Some(5)), &user, &launch().mint, now);
    let w = swin(1, h);
    let acct = w.launch.assoc_bonding_curve;
    let hi = curve_hi(w.vtok, 0.42);
    let t2 = try_ixs_k(Some(&g), 1, false, &w.g43, now, user, DEADLINE, BH, Some((acct, hi)), |d| guard_ix_enc(LH, d), band_body(user, &w));
    assert!(t2.used && !t2.rearm_nf && t2.nf >= 2 && t2.curve_hi == Some(hi));
    let ra = try_ixs_k(Some(&g), 1, true, &w.g43, now, user, DEADLINE, BH, Some((acct, hi)), |d| guard_ix_enc(LH, d), band_body(user, &w));
    assert!(ra.used && ra.rearm_nf && !ra.l_arm && ra.nf == 0 && ra.curve_hi == Some(hi));
    assert_eq!(ra.ixs[2].program, prog());
    assert_eq!(ra.ixs[2].accounts[1].key, acct, "the band still carried");
    // no band: the re-arm try still goes through snipe-guard (deadline only)
    let rn = try_ixs_k(Some(&g), 1, true, &w.g43, now, user, DEADLINE, BH, None, |d| guard_ix_enc(LH, d), band_body(user, &w));
    assert!(rn.used && rn.rearm_nf && rn.nf == 0);
    // default all: dip43e (re-arm keeps floors; try_ixs_k == try_ixs_c)
    let g0 = g43(&["--presend-live-guard", "holders", "--presend-live-guard-curve-deep", "0.42"]);
    assert!(g0.floor_rearm && !g0.desc().contains("T2 WINDOWS ONLY"));
    let a = try_ixs_k(Some(&g0), 1, true, &w.g43, now, user, DEADLINE, BH, Some((acct, hi)), |d| guard_ix_enc(LH, d), band_body(user, &w));
    let b = try_ixs_c(Some(&g0), 1, &w.g43, now, user, DEADLINE, BH, Some((acct, hi)), |d| guard_ix_enc(LH, d), band_body(user, &w));
    assert!(!a.rearm_nf && a.nf == b.nf && a.nf >= 2);
    assert_eq!(build::compile_v0(user, &a.ixs, BH, &[], &[]).unwrap().bytes, build::compile_v0(user, &b.ixs, BH, &[], &[]).unwrap().bytes);
    // refusals
    assert!(cfg(&["--presend-live-guard-program", PROG, "--presend-live-guard", "deadline", "--presend-live-guard-floor-kinds", "t2"]).is_err());
    assert!(cfg(&["--presend-live-guard-program", PROG, "--presend-live-guard", "holders", "--presend-live-guard-floor-kinds", "rearm"]).is_err());
    assert!(cfg(&["--presend-live-guard-floor-kinds", "t2"]).is_err());
}

/// dip46 holder_floors A/B: `nofloors` false = try_ixs_k byte for byte; true (an odd window with the A/B on) = snipe-guard with the deadline
/// and the band, NO floors (ab_nf); the Lighthouse arm / guard off never change
#[test]
fn dip46_floors_ab_bypass() {
    let g = g43(&["--presend-live-guard", "holders", "--presend-live-guard-curve-deep", "0.42"]);
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let user = key.verifying_key().to_bytes();
    let now = 50_000_000_000u64;
    let l = launch();
    let h = g.hset(&snap(6, Some(100)), &user, &l.mint, now);
    assert!(h.n >= 2, "floors to carry");
    for id in [6u64, 7] {
        let w = swin(id, h);
        let band = Some((l.assoc_bonding_curve, curve_hi(w.vtok, 0.42)));
        let body = |gix| att_ixs_fee(user, &w, 1_234_567, CU_DEFAULT as u32, 1_000, gix, None);
        let a = try_ixs_k(Some(&g), id, false, &h, now, user, DEADLINE, BH, band, |d| guard_ix_enc(LH, d), body);
        let b = try_ixs_k46(Some(&g), id, false, false, &h, now, user, DEADLINE, BH, band, |d| guard_ix_enc(LH, d), body);
        assert_eq!(signed(&key, &a.ixs), signed(&key, &b.ixs), "off: try_ixs_k exactly");
        assert!(a.nf > 0 && !a.ab_nf && !b.ab_nf);
        let c = try_ixs_k46(Some(&g), id, false, true, &h, now, user, DEADLINE, BH, band, |d| guard_ix_enc(LH, d), body);
        assert!(c.used && c.nf == 0 && c.ab_nf && c.curve_hi == a.curve_hi, "bypass: deadline + band, no floors");
        let want = g.ix(user, DEADLINE, &h, 0, band);
        assert_eq!(c.ixs[c.roles.guard.unwrap() as usize].data, want.data, "the guard carries the deadline and the band only");
        // guard off: Lighthouse whatever the A/B says
        let d = try_ixs_k46(None, id, false, true, &h, now, user, DEADLINE, BH, band, |d| guard_ix_enc(LH, d), body);
        assert!(!d.used && !d.ab_nf);
    }
}
