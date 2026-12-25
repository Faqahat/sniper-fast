//! Host tests (`cargo test` in program/snipe-guard): AUTH first, the checks and their codes, the allowlist data ops, the private
//! code scramble (round trip, never 0, distinct, not small), golden bytes (the engine asserts the same hex), a mutation fuzzer.
use super::client::*;
use super::logic::*;

fn k(b: u8) -> [u8; 32] { [b; 32] }
const AMS: &str = "EgxfYgEbruk94yjiWrMa9ex8fS3jeQFLwkrkHg3BtdtR";
const FRA: &str = "2g7rYv7yCQuNsxUfr5B61LBfkhYzHMhYTZkcZ6e2iTLE";
const FRZ: &str = "FRZh63L6L8m3MEPwHVimRkWPzwSgizr22Z6wvpWTyTWS";
/// v0.4: the AMS trading wallet of Dec 2026
const AMS2: &str = "EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x";

/// base58 (no crate on the host side of the program)
fn b58(k: &[u8]) -> String {
    const A: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    let mut digits: Vec<u8> = vec![];
    for &b in k {
        let mut c = b as u32;
        for d in digits.iter_mut() { c += (*d as u32) << 8; *d = (c % 58) as u8; c /= 58; }
        while c > 0 { digits.push((c % 58) as u8); c /= 58; }
    }
    let mut s: String = k.iter().take_while(|b| **b == 0).map(|_| '1').collect();
    s.extend(digits.iter().rev().map(|d| A[*d as usize] as char));
    s
}

/// run ASSERT's checks after AUTH (a compiled wallet: the balance accounts are the instruction's accounts after the wallet)
fn run(g: &Guard, slot: u64, amounts: &[u64]) -> Result<[u8; 3], Fail> {
    let n = g.accounts(COMPILED[0], None).len() - 1;
    assert_checks(&g.data(), || Some(slot), |i| amounts.get(i).copied(), n)
}

#[test]
fn compiled_allowlist_is_ours() {
    // v0.4: exactly these four, in this order (the first three are v0.2 / v0.3's, unchanged)
    assert_eq!(COMPILED.iter().map(|k| b58(k)).collect::<Vec<_>>(), [AMS, FRA, FRZ, AMS2]);
    assert!(COMPILED.iter().all(|k| is_compiled(k)) && !is_compiled(&k(9)) && !is_compiled(&[0u8; 32]));
    assert_eq!(b58(&LOADER_V3), "BPFLoaderUpgradeab1e11111111111111111111111");
    assert_eq!(b58(&TOKEN), "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
    assert_eq!(b58(&TOKEN_2022), "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb");
    assert_eq!(AL_LEN, 546);
}

#[test]
fn auth_runs_first_and_alone() {
    let ok_list = || -> Result<bool, u8> { panic!("the list must not be read for a compiled wallet") };
    for w in COMPILED { assert_eq!(auth(3, true, &w, ok_list), Ok(2)); }
    // not a signer: refused before anything else (the list is not read either)
    assert_eq!(auth(3, false, &COMPILED[0], ok_list), Err(Fail::new(K_AUTH, A_NOT_SIGNER)));
    assert_eq!(auth(0, true, &COMPILED[0], ok_list), Err(Fail::new(K_AUTH, A_NO_ACCOUNTS)));
    // another signer: needs the list (last account)
    assert_eq!(auth(1, true, &k(9), || Ok(true)), Err(Fail::new(K_AUTH, A_NO_LIST)));
    assert_eq!(auth(3, true, &k(9), || Ok(true)), Ok(1));
    assert_eq!(auth(3, true, &k(9), || Ok(false)), Err(Fail::new(K_AUTH, A_NOT_LISTED)));
    assert_eq!(auth(3, true, &k(9), || Err(A_LIST_OWNER)), Err(Fail::new(K_AUTH, A_LIST_OWNER)));
    // the list account itself
    let mut l = vec![0u8; AL_LEN];
    al_init(&mut l, &k(1), 254).unwrap();
    al_edit(&mut l, OP_AL_ADD, &k(1), &k(9)).unwrap();
    assert_eq!(list_check(true, &l, |b| b == 254, &k(9)), Ok(true));
    assert_eq!(list_check(true, &l, |b| b == 254, &k(8)), Ok(false));
    assert_eq!(list_check(false, &l, |_| true, &k(9)), Err(A_LIST_OWNER), "a look-alike owned by someone else");
    assert_eq!(list_check(true, &l, |b| b == 253, &k(9)), Err(A_LIST_ADDR), "right owner, wrong seeds / address");
    assert_eq!(list_check(true, &l[..AL_LEN - 1], |_| true, &k(9)), Err(A_LIST_LEN));
}

#[test]
fn allowlist_edits() {
    let (admin, other) = (k(1), k(2));
    let mut l = vec![0u8; AL_LEN];
    assert_eq!(al_init(&mut l, &[0u8; 32], 7), Err(M_ZERO));
    al_init(&mut l, &admin, 7).unwrap();
    assert_eq!(al_init(&mut l, &admin, 7), Err(M_LIST_STATE), "init only once");
    for i in 0..AL_MAX as u8 { al_edit(&mut l, OP_AL_ADD, &admin, &k(100 + i)).unwrap(); }
    assert_eq!(al_edit(&mut l, OP_AL_ADD, &admin, &k(99)), Err(M_FULL));
    assert_eq!(al_edit(&mut l, OP_AL_ADD, &admin, &k(100)), Err(M_PRESENT));
    assert_eq!(al_edit(&mut l, OP_AL_ADD, &other, &k(99)), Err(M_NOT_ADMIN), "not the admin");
    assert_eq!(al_edit(&mut l, OP_AL_REMOVE, &other, &k(100)), Err(M_NOT_ADMIN));
    al_edit(&mut l, OP_AL_REMOVE, &admin, &k(103)).unwrap();
    assert!(!al_contains(&l, &k(103)) && al_contains(&l, &k(115)) && al_contains(&l, &k(100)));
    assert_eq!(al_edit(&mut l, OP_AL_REMOVE, &admin, &k(103)), Err(M_ABSENT));
    let (a, b, ws) = al_read(&l).unwrap();
    assert_eq!((a, b, ws.len()), (admin, 7, AL_MAX - 1));
    assert_eq!(&l[34 + 32 * (AL_MAX - 1)..], &[0u8; 32], "the freed slot is zeroed");
    // rotate the admin: the old one can no longer edit
    al_edit(&mut l, OP_AL_ADMIN, &admin, &other).unwrap();
    assert_eq!(al_edit(&mut l, OP_AL_ADD, &admin, &k(99)), Err(M_NOT_ADMIN));
    al_edit(&mut l, OP_AL_ADD, &other, &k(99)).unwrap();
    assert_eq!(al_edit(&mut l, OP_AL_ADD, &other, &[0u8; 32]), Err(M_ZERO));
    // a list whose count byte lies is clamped (never read past the end)
    let mut bad = l.clone(); bad[33] = 255;
    assert!(!al_contains(&bad, &k(250)));
}

#[test]
fn deadline_with_late_bucket() {
    let g = Guard { deadline: Some(100), ..Default::default() };
    assert_eq!(g.data(), [&[OP_ASSERT, F_DEADLINE][..], &100u64.to_le_bytes()].concat());
    assert!(run(&g, 100, &[]).is_ok());
    for (slot, gap) in [(101, 1), (102, 2), (104, 3), (108, 4), (116, 5), (164, 6), (165, 7)] {
        assert_eq!(run(&g, slot, &[]), Err(Fail { kind: K_DEADLINE, idx: 0, cnt: 0, gap }), "slot {slot}");
    }
    assert_eq!(assert_checks(&g.data(), || None, |_| None, 0), Err(Fail::new(K_ACCTS, X_CLOCK)), "no clock: refused, never passed blind");
}

#[test]
fn curve_band_buckets() {
    let g = Guard { curve: Some((k(1), 850_000_000_000_000, 950_000_000_000_000)), ..Default::default() };
    assert!(run(&g, 0, &[850_000_000_000_000]).is_ok() && run(&g, 0, &[950_000_000_000_000]).is_ok());
    assert_eq!(run(&g, 0, &[849_999_000_000_000]).unwrap_err().kind, K_CURVE_HIGH);
    assert_eq!(run(&g, 0, &[800_000_000_000_000]), Err(Fail { kind: K_CURVE_HIGH, idx: 0, cnt: 0, gap: 5 }), "5.9% short");
    assert_eq!(run(&g, 0, &[1_000_000_000_000_000]), Err(Fail { kind: K_CURVE_DEEP, idx: 0, cnt: 0, gap: 5 }), "5.26% deeper than the band");
    let bad = Guard { curve: Some((k(1), 2, 1)), ..Default::default() };
    assert_eq!(run(&bad, 0, &[1]), Err(Fail::new(K_DATA, D_BAND)));
}

#[test]
fn floors_report_worst_holder_count_and_gap() {
    let m = UNIT * 1_000_000;
    // six holders signed at 40/30/20/15/12/10 M tokens; floors at 90%; ONE may leave (G-A: 6:0.9:1)
    let floors: Vec<([u8; 32], u32)> = [36, 27, 18, 13, 10, 9].iter().enumerate().map(|(i, f)| (k(10 + i as u8), f * 1_000_000)).collect();
    let g = Guard { floors, max_viol: 1, ..Default::default() };
    let full = [40 * m, 30 * m, 20 * m, 15 * m, 12 * m, 10 * m];
    let e = run(&g, 0, &full).unwrap();
    assert_eq!(e, [F_FLOORS, 6, 2], "6 floors, 0 below, tightest margin 111% (40/36, 30/27, 20/18, 10/9) -> bucket 2");
    let mut a = full; a[0] = 0;
    assert_eq!(run(&g, 0, &a).unwrap()[1], 6 | 1 << 4, "one leaver tolerated, echo says so");
    let mut a = full; a[0] = 0; a[3] = 12 * m; // holder 3 at 12/13 = 92% of its floor
    assert_eq!(run(&g, 0, &a), Err(Fail { kind: K_FLOORS, idx: 0, cnt: 2, gap: 0 }), "worst = holder 0, sold out");
    let mut a = full; a[2] = 9 * m; a[5] = 8 * m; // 9/18 = 50%, 8/9 = 88%
    assert_eq!(run(&g, 0, &a), Err(Fail { kind: K_FLOORS, idx: 2, cnt: 2, gap: 3 }), "worst = holder 2 at 50%");
    let mut a = full; a[4] = 1 * m; a[1] = 26 * m;
    assert_eq!(run(&g, 0, &a), Err(Fail { kind: K_FLOORS, idx: 4, cnt: 2, gap: 1 }), "1/10 = 10% -> <25%");
    assert_eq!(run(&g, 0, &full[..5]), Err(Fail::new(K_ACCTS, X_COUNT)), "an account short");
    let off = Guard { max_viol: 6, ..g.clone() };
    assert_eq!(run(&off, 0, &full), Err(Fail::new(K_DATA, D_VIOL)), "a check that cannot fail is refused");
    // v0.5: 16 floors are taken (v0.4: 12), 17 are not
    let ok16 = Guard { floors: (0..16).map(|i| (k(i), 1)).collect(), ..Default::default() };
    assert_eq!(run(&ok16, 0, &[m; 16]).unwrap()[1], 0, "16 floors, 0 below: the echo's n nibble is 16 & 15 = 0");
    let big = Guard { floors: (0..17).map(|i| (k(i), 1)).collect(), ..Default::default() };
    assert_eq!(run(&big, 0, &[m; 17]), Err(Fail::new(K_DATA, D_N)));
}

#[test]
fn data_refusals() {
    assert_eq!(assert_checks(&[OP_ASSERT, 0x10], || Some(0), |_| None, 0), Err(Fail::new(K_DATA, D_FLAGS)), "unknown flag");
    assert_eq!(assert_checks(&[OP_ASSERT, 0x08], || Some(0), |_| None, 0), Err(Fail::new(K_DATA, D_GROUP)), "v0.5: the group-A bit without floors");
    assert_eq!(assert_checks(&[OP_ASSERT, 0], || Some(0), |_| None, 0), Err(Fail::new(K_DATA, D_FLAGS)), "no check");
    assert_eq!(assert_checks(&[OP_ASSERT, F_ECHO], || Some(0), |_| None, 0), Err(Fail::new(K_DATA, D_FLAGS)), "echo alone");
    assert_eq!(assert_checks(&[OP_ASSERT], || Some(0), |_| None, 0), Err(Fail::new(K_DATA, D_SHORT)));
    assert_eq!(assert_checks(&[OP_ASSERT, F_DEADLINE, 1, 2], || Some(0), |_| None, 0), Err(Fail::new(K_DATA, D_SHORT)));
    let mut d = Guard { deadline: Some(5), ..Default::default() }.data(); d.push(0);
    assert_eq!(assert_checks(&d, || Some(0), |_| None, 0), Err(Fail::new(K_DATA, D_TRAILING)));
    let d = Guard { deadline: Some(5), ..Default::default() }.data();
    assert_eq!(assert_checks(&d, || Some(0), |_| Some(0), 1), Err(Fail::new(K_ACCTS, X_COUNT)), "an extra account");
}

#[test]
fn codes_roundtrip_opaque_distinct() {
    let mut seen = std::collections::HashSet::new();
    let mut small = 0;
    for kind in K_AUTH..=K_ADMIN { for idx in 0..16u8 { for cnt in 0..16u8 { for gap in 0..16u8 {
        let f = Fail { kind, idx, cnt, gap };
        let c = code(f);
        assert_ne!(c, 0, "a code of 0 is success");
        assert!(seen.insert(c), "duplicate code {c:#x}");
        assert_eq!(decode(c), Some(f), "{c:#x}");
        if c < 0x1_0000 { small += 1; }
    } } } }
    // the codes do not look like an enum (0, 1, 2 ...): almost none is a small number
    assert!(small < 8, "{small} codes below 0x10000");
    // consecutive kinds / holders do not give consecutive codes
    let (a, b) = (code(Fail::new(K_DEADLINE, 0)), code(Fail::new(K_CURVE_HIGH, 0)));
    assert!(a.abs_diff(b) > 1_000, "{a:#x} {b:#x}");
    // foreign codes (pump's 6042 = 0x179a, Anchor, Lighthouse's 0x1771...) mostly do not decode
    let foreign = (0u32..200_000).filter(|c| decode(*c).is_some()).count();
    assert!(foreign < 100, "{foreign} of 200k small codes decode");
    assert_eq!(decode(0x179a), None);
    assert_eq!(decode(0x1771), None);
    // the names the engine logs
    assert_eq!(kind_name(K_FLOORS), "floors");
    assert_eq!(sub_name(K_AUTH, A_NOT_SIGNER), Some("not_signer"));
    assert_eq!(gap_text(K_DEADLINE, 3), "3-4 slots");
    println!("deadline 1 slot late = {:#010x}, floors idx 2 cnt 2 gap 3 = {:#010x}, auth not signer = {:#010x}",
        code(Fail { kind: K_DEADLINE, idx: 0, cnt: 0, gap: 1 }), code(Fail { kind: K_FLOORS, idx: 2, cnt: 2, gap: 3 }), code(Fail::new(K_AUTH, A_NOT_SIGNER)));
}

/// golden: the engine's builder (src/bin/snipe_engine/ps43_guard.rs) must produce exactly these bytes (it asserts the same hex)
#[test]
fn golden_bytes() {
    let g = Guard { deadline: Some(467_582_218), ..Default::default() };
    let hex = |d: &[u8]| d.iter().map(|b| format!("{b:02x}")).collect::<String>();
    assert_eq!(hex(&g.data()), "54010abdde1b00000000");
    let g = Guard { deadline: Some(467_582_218), floors: vec![(k(2), 36_000_000), (k(3), 27_000_000), (k(4), 9_000)], max_viol: 1, ..Default::default() };
    assert_eq!(hex(&g.data()), "54050abdde1b000000000301" .to_owned() + "00512502" + "c0fc9b01" + "28230000");
    let g = Guard { deadline: Some(1), curve: Some((k(1), 2, 3)), floors: vec![(k(2), 5)], max_viol: 0, echo: true, group_a: None };
    assert_eq!(hex(&g.data()), "5487".to_owned() + "0100000000000000" + "0200000000000000" + "0300000000000000" + "0100" + "05000000");
    assert_eq!(g.accounts(COMPILED[0], Some(k(7))), vec![(COMPILED[0], true, false), (k(1), false, false), (k(2), false, false)], "compiled: no list");
    assert_eq!(g.accounts(k(9), Some(k(7))).last(), Some(&(k(7), false, false)), "listed wallet: the list last");
    assert_eq!(al_init_data(254, k(1), 5).len(), 42);
    assert_eq!(al_edit_data(OP_AL_ADD, k(1)).len(), 33);
}

/// mutation fuzz: random edits of valid instructions never panic and never pass with a bad shape
#[test]
fn fuzz_never_panics() {
    let base = Guard { deadline: Some(5), curve: Some((k(1), 10, 20)), floors: vec![(k(2), 1), (k(3), 1)], max_viol: 1, echo: true, group_a: None }.data();
    let mut s = 0x9E37_79B9_7F4A_7C15u64;
    let mut rnd = move || { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s };
    let (mut ok, mut err) = (0u32, 0u32);
    for _ in 0..300_000 {
        let mut d = base.clone();
        for _ in 0..(rnd() % 4) {
            match rnd() % 4 {
                0 => { if !d.is_empty() { let i = (rnd() as usize) % d.len(); d[i] = rnd() as u8; } }
                1 => { let n = (rnd() as usize) % (d.len() + 1); d.truncate(n); }
                2 => d.push(rnd() as u8),
                _ => { if !d.is_empty() { let i = (rnd() as usize) % d.len(); d[i] ^= 1 << (rnd() % 8); } }
            }
        }
        let good = [15u64, 2_000_000, 2_000_000];
        let n_bal = if rnd() % 4 != 0 { 3 } else { (rnd() % 8) as usize };
        match assert_checks(&d, || Some(d.len() as u64 % 7), |i| (i < n_bal).then(|| good.get(i).copied().unwrap_or(0)), n_bal) {
            Ok(_) => ok += 1,
            Err(f) => { err += 1; assert!(decode(code(f)) == Some(f)); }
        }
        // the list ops never panic on any data either
        let mut l = d.clone(); l.resize(AL_LEN, rnd() as u8);
        let _ = al_edit(&mut l, [OP_AL_ADD, OP_AL_REMOVE, OP_AL_ADMIN, 0][(rnd() % 4) as usize], &k(1), &k(2));
        let _ = al_contains(&l, &k(2));
        let _ = programdata_authority(&d);
    }
    assert!(ok > 100 && err > 100_000, "ok {ok} err {err}");
}

// ---- v0.3: the WF1 instruction (the standalone wf1-guard's host tests, on this program's reference and codes) --------------------

fn wtok(amount: u64) -> Vec<u8> { let mut d = vec![0u8; 170]; d[64..72].copy_from_slice(&amount.to_le_bytes()); d }
fn wcurve(vsol: u64) -> Vec<u8> { let mut d = vec![0u8; 151]; d[16..24].copy_from_slice(&vsol.to_le_bytes()); d }

#[test]
fn wf1_data_bytes_and_codes() {
    let d = wf1_data(0x0102030405060708, 0x1112131415161718, 0x2122232425262728, 40, 3);
    assert_eq!(d.len(), WF1_DATA_LEN);
    assert_eq!(d[0], OP_WF1);
    assert_eq!(&d[1..9], &0x0102030405060708u64.to_le_bytes());
    assert_eq!(&d[9..17], &0x1112131415161718u64.to_le_bytes());
    assert_eq!(&d[17..25], &0x2122232425262728u64.to_le_bytes());
    assert_eq!((d[25], d[26]), (40, 3));
    // the golden bytes the engine's encoder is pinned to (src/wf1_live.rs `guard_data_golden`)
    let g = wf1_data(471_726_540, 31_415_926_535, 46_000_000_000, 40, 3);
    let hex: String = g.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, "57ccf91d1c0000000007ff885007000000004cd0b50a0000002803");
    // the op collides with no old op
    for op in [OP_ASSERT, OP_AL_INIT, OP_AL_ADD, OP_AL_REMOVE, OP_AL_ADMIN] { assert_ne!(op, OP_WF1); }
    // THE CODES: six new codes of kind 9; distinct from each other and from EVERY code of the old kinds 1..=8 (the old space is
    // untouched: codes_roundtrip_opaque_distinct still covers all of it); never the plain 1..=6; they decode back; golden values
    let mut old = std::collections::HashSet::new();
    for kind in K_AUTH..=K_ADMIN { for idx in 0..16u8 { for cnt in 0..16u8 { for gap in 0..16u8 { old.insert(code(Fail { kind, idx, cnt, gap })); } } } }
    let mut seen = std::collections::HashSet::new();
    for i in W_HOLD..=W_FLOOR {
        let c = wf1_code(i);
        assert!(c > 0xFFFF && !old.contains(&c) && seen.insert(c), "{c:#x}");
        assert_eq!((decode(c), wf1_idx(c)), (Some(Fail::new(K_WF1, i)), Some(i)));
        assert_eq!(kind_name(K_WF1), "wf1");
        assert!(sub_name(K_WF1, i).is_some());
    }
    for c in 0..=6u32 { assert_eq!(wf1_idx(c), None, "a plain {c} is not ours"); }
    // an old kind's code is never read as WF1; a WF1 raw with cnt / gap bits does not decode
    assert_eq!(wf1_idx(code(Fail::new(K_DEADLINE, 0))), None);
    assert_eq!(decode(code(Fail { kind: K_WF1, idx: 1, cnt: 1, gap: 0 })), None);
    assert_eq!(decode(code(Fail::new(K_WF1, 7))), None);
    println!("WF1 codes: {}", (W_HOLD..=W_FLOOR).map(|i| format!("{} {} = {:#010x}", i, sub_name(K_WF1, i).unwrap(), wf1_code(i))).collect::<Vec<_>>().join(" | "));
}

#[test]
fn wf1_every_error_in_order() {
    const OTHER: [u8; 32] = [7u8; 32];
    let leak = |v: Vec<u8>| -> &'static [u8] { Box::leak(v.into_boxed_slice()) };
    let (t0, t1, c, none) = (leak(wtok(0)), leak(wtok(500)), leak(wcurve(40_000_000_000)), leak(vec![]));
    let a = |owner: &'static [u8; 32], data: &'static [u8]| WAcc { owner, data };
    let watched = [a(&SYSTEM, none), a(&TOKEN_2022, t1)];
    let full = [watched[0], watched[1], a(&SYSTEM, none), a(&OTHER, c)];
    let ok = wf1_data(100, 500, 40_000_000_000, 2, 3);
    assert_eq!(wf1_check(&ok, &full, 100), Ok(()));
    assert_eq!(wf1_check(&ok[..26], &[], 999), Err(W_DATA));
    let mut d = ok.clone(); d[0] = 1; assert_eq!(wf1_check(&d, &[], 999), Err(W_DATA));
    for n in [0u8, 41, 255] { let mut d = ok.clone(); d[25] = n; assert_eq!(wf1_check(&d, &[], 999), Err(W_DATA)); }
    for f in [4u8, 8, 255] { let mut d = ok.clone(); d[26] = f; assert_eq!(wf1_check(&d, &[], 999), Err(W_DATA)); }
    assert_eq!(wf1_check(&ok, &full[..3], 999), Err(W_ACCOUNTS));
    assert_eq!(wf1_check(&wf1_data(100, 500, 0, 2, 0), &full[..1], 999), Err(W_ACCOUNTS));
    assert_eq!(wf1_check(&wf1_data(100, 500, 0, 2, 0), &full[..2], 100), Ok(()));
    assert_eq!(wf1_check(&wf1_data(100, 501, 0, 2, 3), &full, 999), Err(W_HOLD));
    let empty = [a(&SYSTEM, none), a(&TOKEN_2022, t0), a(&SYSTEM, none), a(&OTHER, c)];
    assert_eq!(wf1_check(&ok, &empty, 100), Err(W_HOLD));
    assert_eq!(wf1_check(&wf1_data(100, 0, 0, 2, 0), &empty, 100), Err(W_HOLD), "T 0 is read as 1");
    assert_eq!(wf1_check(&wf1_data(100, 0, 0, 2, 0), &full, 100), Ok(()));
    assert_eq!(wf1_check(&wf1_data(100, 500, 0, 2, 0), &[a(&OTHER, t1), a(&SYSTEM, t1)], 100), Err(W_HOLD));
    assert_eq!(wf1_check(&wf1_data(100, 500, 0, 1, 0), &[a(&TOKEN, t1)], 100), Ok(()));
    assert_eq!(wf1_check(&wf1_data(100, 500, 0, 1, 0), &[a(&TOKEN, &t1[..71])], 100), Err(W_HOLD));
    let own_full = [watched[0], watched[1], a(&TOKEN_2022, t1), a(&OTHER, c)];
    assert_eq!(wf1_check(&ok, &own_full, 101), Err(W_SLOT));
    assert_eq!(wf1_check(&wf1_data(100, 500, u64::MAX, 2, 3), &own_full, 100), Err(W_OWN));
    let own_zero = [watched[0], watched[1], a(&TOKEN_2022, t0), a(&OTHER, c)];
    assert_eq!(wf1_check(&ok, &own_zero, 100), Ok(()));
    assert_eq!(wf1_check(&wf1_data(100, 500, 40_000_000_001, 2, 3), &full, 100), Err(W_FLOOR));
    assert_eq!(wf1_check(&ok, &[watched[0], watched[1], a(&SYSTEM, none), a(&SYSTEM, none)], 100), Err(W_FLOOR));
    let f2 = [watched[0], watched[1], a(&OTHER, c)];
    assert_eq!(wf1_check(&wf1_data(100, 500, 40_000_000_000, 2, 2), &f2, 100), Ok(()));
    assert_eq!(wf1_check(&wf1_data(100, 500, 40_000_000_001, 2, 2), &f2, 100), Err(W_FLOOR));
    assert_eq!(wf1_check(&wf1_data(100, 500, u64::MAX, 2, 1), &own_zero[..3], 100), Ok(()));
    assert_eq!(wf1_check(&wf1_data(100, 500, 0, 2, 1), &own_full[..3], 100), Err(W_OWN));
}

#[test]
fn wf1_forty_accounts_any_position() {
    let none: &'static [u8] = &[];
    let t: &'static [u8] = Box::leak(wtok(1_000).into_boxed_slice());
    for hit in 0..40 {
        let v: Vec<WAcc> = (0..40).map(|i| if i == hit { WAcc { owner: &TOKEN_2022, data: t } } else { WAcc { owner: &SYSTEM, data: none } }).collect();
        assert_eq!(wf1_check(&wf1_data(5, 1_000, 0, 40, 0), &v, 5), Ok(()));
        assert_eq!(wf1_check(&wf1_data(5, 1_001, 0, 40, 0), &v, 5), Err(W_HOLD));
        if hit > 0 { assert_eq!(wf1_check(&wf1_data(5, 1_000, 0, hit as u8, 0), &v, 5), Err(W_HOLD)); }
    }
}

// =====================================================================================================================
// v0.5 (dip79): 16 floors and the group-A threshold (flag 0x08, one byte after max_viol)
// =====================================================================================================================

/// v0.4's ASSERT checks, copied from the v0.4 source (commit 2000067b, MAX_FLOORS 12, F_ALL without the group-A bit): the reference a
/// v0.4-format instruction is compared against
fn v04_assert_checks(data: &[u8], slot: Option<u64>, amount: &dyn Fn(usize) -> Option<u64>, n_bal: usize) -> Result<[u8; 3], Fail> {
    const V04_MAX_FLOORS: usize = 12;
    const V04_ALL: u8 = F_DEADLINE | F_CURVE | F_FLOORS | F_ECHO;
    if data.first() != Some(&OP_ASSERT) { return Err(Fail::new(K_DATA, D_OP)); }
    let flags = *data.get(1).ok_or(Fail::new(K_DATA, D_SHORT))?;
    if flags & !V04_ALL != 0 || flags & !F_ECHO == 0 { return Err(Fail::new(K_DATA, D_FLAGS)); }
    let (mut o, mut a) = (2usize, 0usize);
    let mut echo = [flags & !F_ECHO, 0u8, 0u8];
    if flags & F_DEADLINE != 0 {
        let dl = u64_at(data, o).ok_or(Fail::new(K_DATA, D_SHORT))?;
        o += 8;
        let now = slot.ok_or(Fail::new(K_ACCTS, X_CLOCK))?;
        if now > dl { return Err(Fail { kind: K_DEADLINE, idx: 0, cnt: 0, gap: late_bucket(now - dl) }); }
    }
    if flags & F_CURVE != 0 {
        let lo = u64_at(data, o).ok_or(Fail::new(K_DATA, D_SHORT))?;
        let hi = u64_at(data, o + 8).ok_or(Fail::new(K_DATA, D_SHORT))?;
        o += 16;
        if lo > hi { return Err(Fail::new(K_DATA, D_BAND)); }
        let t = amount(a).ok_or(Fail::new(K_ACCTS, X_COUNT))?;
        a += 1;
        if t < lo { return Err(Fail { kind: K_CURVE_HIGH, idx: 0, cnt: 0, gap: bps_bucket(lo - t, lo) }); }
        if t > hi { return Err(Fail { kind: K_CURVE_DEEP, idx: 0, cnt: 0, gap: bps_bucket(t - hi, hi) }); }
    }
    if flags & F_FLOORS != 0 {
        let n = *data.get(o).ok_or(Fail::new(K_DATA, D_SHORT))? as usize;
        let max_viol = *data.get(o + 1).ok_or(Fail::new(K_DATA, D_SHORT))? as usize;
        o += 2;
        if n == 0 || n > V04_MAX_FLOORS { return Err(Fail::new(K_DATA, D_N)); }
        if max_viol >= n { return Err(Fail::new(K_DATA, D_VIOL)); }
        if data.len() < o + 4 * n { return Err(Fail::new(K_DATA, D_SHORT)); }
        let (mut viol, mut worst, mut worst_pct, mut margin) = (0usize, 0usize, u64::MAX, u64::MAX);
        for k in 0..n {
            let floor = (u32_at(data, o + 4 * k).ok_or(Fail::new(K_DATA, D_SHORT))? as u64).saturating_mul(UNIT);
            let amt = amount(a + k).ok_or(Fail::new(K_ACCTS, X_COUNT))?;
            let pct = if floor == 0 { u64::MAX } else { amt.saturating_mul(100) / floor };
            if amt < floor {
                viol += 1;
                if pct < worst_pct { worst_pct = pct; worst = k; }
            } else if pct < margin { margin = pct; }
        }
        o += 4 * n;
        a += n;
        if viol > max_viol { return Err(Fail { kind: K_FLOORS, idx: worst as u8, cnt: viol.min(15) as u8, gap: short_bucket(worst_pct) }); }
        echo[1] = (n as u8 & 15) | ((viol as u8 & 15) << 4);
        echo[2] = if margin == u64::MAX { 0 } else { margin_bucket(margin) };
    }
    if o != data.len() { return Err(Fail::new(K_DATA, D_TRAILING)); }
    if a != n_bal { return Err(Fail::new(K_ACCTS, X_COUNT)); }
    Ok(echo)
}

/// A v0.4-FORMAT INSTRUCTION BEHAVES EXACTLY AS v0.4: 400,000 random instructions without the new bit (every shape, malformed ones,
/// 1..=12 floors) give the same answer, echo bytes included; the only differences allowed: a flags byte WITH bit 0x08 (v0.4: "data /
/// flags") and 13..=16 floors (v0.4: "data / n")
#[test]
fn v05_old_format_is_v04() {
    let mut s = 0x1234_5678_9ABC_DEF1u64;
    let mut rnd = move || { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s };
    let (mut same, mut new_bit, mut more_floors, mut pass, mut floors_abort) = (0u32, 0u32, 0u32, 0u32, 0u32);
    for _ in 0..400_000 {
        let n = (rnd() % 18) as usize;
        let mut g = Guard { deadline: (rnd() % 3 != 0).then(|| 100 + rnd() % 3), curve: (rnd() % 5 == 0).then(|| (k(1), 10, 20 + rnd() % 3)),
            floors: (0..n).map(|i| (k(10 + i as u8), (rnd() % 4) as u32)).collect(), max_viol: (rnd() % (n.max(1) as u64 + 1)) as u8, echo: rnd() % 2 == 0, group_a: None };
        if g.deadline.is_none() && g.curve.is_none() && g.floors.is_empty() { g.deadline = Some(100); }
        let mut d = g.data();
        // sometimes damaged: a flipped bit, a cut, a byte more
        match rnd() % 12 { 0 => { let i = (rnd() as usize) % d.len(); d[i] ^= 1 << (rnd() % 8); } 1 => { let c = (rnd() as usize) % (d.len() + 1); d.truncate(c); } 2 => d.push(rnd() as u8), _ => {} }
        let n_bal = g.curve.is_some() as usize + n + (rnd() % 9 == 0) as usize;
        let amts: Vec<u64> = (0..n_bal).map(|_| (rnd() % 5) * UNIT + rnd() % 2).collect();
        let slot = (rnd() % 50 != 0).then(|| 99 + rnd() % 4);
        let new = assert_checks(&d, || slot, |i| amts.get(i).copied(), n_bal);
        let old = v04_assert_checks(&d, slot, &|i| amts.get(i).copied(), n_bal);
        if new == old { same += 1; if new.is_ok() { pass += 1; } else if new.unwrap_err().kind == K_FLOORS { floors_abort += 1; } continue; }
        // the two allowed differences, and only where v0.4 refused
        let flags = d.get(1).copied().unwrap_or(0);
        if flags & F_GROUP_A != 0 { assert_eq!(old, Err(Fail::new(K_DATA, D_FLAGS)), "{d:02x?}"); new_bit += 1; continue; }
        assert_eq!(old, Err(Fail::new(K_DATA, D_N)), "{d:02x?}: new {new:?}");
        more_floors += 1;
    }
    println!("v0.5 vs v0.4 on 400,000 v0.4-format instructions: same answer {same} ({pass} pass, {floors_abort} floors aborts); differ only where v0.4 refused: bit 0x08 set by damage {new_bit}, 13..=16 floors {more_floors}");
    assert!(same > 250_000 && pass > 5_000 && floors_abort > 2_000 && more_floors > 1_000);
}

/// THE TWO THRESHOLDS: more than max_viol_a of the FIRST n_a floors -> floors_a; else more than max_viol of ALL -> floors. Both
/// branches, the boundary counts, n_a = 0 = no group A, the refusals, the bytes
#[test]
fn v05_group_a_two_thresholds() {
    let m = UNIT;
    // 16 floors of 100 tokens; "3 of the first 8 OR 4 of all 16": n 16, max_viol 3, group A (8, max_viol_a 2)
    let floors: Vec<([u8; 32], u32)> = (0..16).map(|i| (k(20 + i as u8), 100)).collect();
    let g = Guard { deadline: Some(500), floors: floors.clone(), max_viol: 3, group_a: Some((8, 2)), ..Default::default() };
    let d = g.data();
    assert_eq!(d[1], F_DEADLINE | F_FLOORS | F_GROUP_A);
    assert_eq!(&d[10..13], &[16, 3, 0x28], "n, max_viol, ga = n_a 8 | max_viol_a 2 << 4");
    assert_eq!(d.len(), 2 + 8 + 3 + 4 * 16, "one byte more than the v0.4 form");
    let amt = |below: &[usize]| -> Vec<u64> { (0..16).map(|i| if below.contains(&i) { 50 * m } else { 100 * m }).collect() };
    let run16 = |g: &Guard, below: &[usize]| run(g, 0, &amt(below));
    // nobody below; the boundaries of each threshold alone
    assert!(run16(&g, &[]).is_ok());
    assert!(run16(&g, &[0, 7]).is_ok(), "2 of group A: at its max_viol");
    assert_eq!(run16(&g, &[0, 3, 7]), Err(Fail { kind: K_FLOORS_A, idx: 0, cnt: 3, gap: 3 }), "3 of group A: today's rule aborts (worst = the first at 50%)");
    assert!(run16(&g, &[8, 9, 15]).is_ok(), "3 outside group A: under both thresholds");
    assert!(run16(&g, &[0, 1, 8]).is_ok(), "2 in group A + 1 outside = 3 of all: at max_viol");
    assert_eq!(run16(&g, &[8, 9, 14, 15]), Err(Fail { kind: K_FLOORS, idx: 8, cnt: 4, gap: 3 }), "4 outside group A: the threshold over all");
    assert_eq!(run16(&g, &[0, 1, 8, 9]), Err(Fail { kind: K_FLOORS, idx: 0, cnt: 4, gap: 3 }), "2 + 2: only the threshold over all");
    // both exceeded: group A is reported (it is checked first), with ITS count and ITS worst
    let mut a = amt(&[1, 2, 3, 9, 10]); a[9] = 0;
    assert_eq!(run(&g, 0, &a), Err(Fail { kind: K_FLOORS_A, idx: 1, cnt: 3, gap: 3 }), "the sold-out holder 9 is outside group A: not its worst");
    // the last floor of group A counts for it, the first one behind it does not
    assert_eq!(run16(&g, &[5, 6, 7]).unwrap_err().kind, K_FLOORS_A);
    assert!(run16(&g, &[6, 7, 8]).is_ok());
    // the deadline is still first
    assert_eq!(run(&g, 501, &amt(&[0, 1, 2])).unwrap_err().kind, K_DEADLINE);
    // the echo on a pass: n nibble 16 & 15 = 0, the count of all below
    let ge = Guard { echo: true, ..g.clone() };
    assert_eq!(run16(&ge, &[0, 9, 10]).unwrap()[1], 3 << 4);
    // n_a = 0 = NO group A: the flag with a zero byte behaves as the v0.4 form (4 of all abort, 3 of the first 8 do not)
    let mut d0 = d.clone(); d0[12] = 0x00;
    let chk = |d: &[u8], below: &[usize]| { let a = amt(below); assert_checks(d, || Some(0), |i| a.get(i).copied(), 16) };
    assert!(chk(&d0, &[0, 1, 2]).is_ok(), "no group A: 3 of the first 8 pass");
    assert_eq!(chk(&d0, &[0, 1, 2, 3]).unwrap_err().kind, K_FLOORS);
    let plain = Guard { group_a: None, ..g.clone() };
    // (the echo's first byte repeats the flags: compare the rest)
    for below in [&[][..], &[0, 1, 2], &[0, 1, 2, 3], &[8, 9, 10, 11, 12]] { assert_eq!(chk(&d0, below).map(|e| (e[1], e[2])), run16(&plain, below).map(|e| (e[1], e[2])), "{below:?}"); }
    // the refusals ("data / group"): n_a > n, max_viol_a >= n_a, n_a 0 with a threshold; a missing byte is "short"
    for (ga, what) in [(0x0F_u8, "n_a 15 with max_viol_a 0 is fine"), (0xE0, "n_a 0 with max_viol_a 14"), (0x22, "max_viol_a 2 >= n_a 2"), (0x31, "max_viol_a 3 > n_a 1")] {
        let mut x = d.clone(); x[12] = ga;
        let r = chk(&x, &[]);
        if ga == 0x0F { assert!(r.is_ok(), "{what}"); } else { assert_eq!(r, Err(Fail::new(K_DATA, D_GROUP)), "{what}"); }
    }
    let g4 = Guard { floors: floors[..4].to_vec(), max_viol: 1, group_a: Some((5, 1)), ..Default::default() };
    assert_eq!(run(&g4, 0, &[100 * m; 4]), Err(Fail::new(K_DATA, D_GROUP)), "n_a 5 > n 4");
    let g44 = Guard { group_a: Some((4, 1)), ..g4.clone() };
    assert!(run(&g44, 0, &[100 * m; 4]).is_ok(), "n_a = n is taken (group A = all)");
    assert_eq!(run(&g44, 0, &[0, 0, 100 * m, 100 * m]).unwrap_err().kind, K_FLOORS_A);
    assert_eq!(assert_checks(&d[..12], || Some(0), |_| Some(0), 16), Err(Fail::new(K_DATA, D_SHORT)), "the group byte missing");
    let mut cut = d.clone(); cut.pop();
    assert_eq!(assert_checks(&cut, || Some(0), |_| Some(100 * m), 16), Err(Fail::new(K_DATA, D_SHORT)), "the floors one byte short behind the group byte");
    // the client leaves the bit out without floors (a group with nothing to group)
    assert_eq!(Guard { deadline: Some(1), group_a: Some((3, 1)), ..Default::default() }.flags(), F_DEADLINE);
    // exhaustively, against the rule in words: every n, n_a, both max_viols, every count of below inside / outside group A
    let mut cases = 0u32;
    for n in 1..=16usize { for n_a in 0..=n.min(15) { for mva in 0..n_a.max(1) { for mv in 0..n {
        if n_a == 0 && mva != 0 { continue; }
        let g = Guard { floors: floors[..n].to_vec(), max_viol: mv as u8, group_a: Some((n_a as u8, mva as u8)), ..Default::default() };
        for ba in 0..=n_a { for bo in 0..=(n - n_a) {
            // the first `ba` of group A and the first `bo` behind it are below
            let a: Vec<u64> = (0..n).map(|i| if (i < n_a && i < ba) || (i >= n_a && i - n_a < bo) { 0 } else { 100 * m }).collect();
            let want = if n_a > 0 && ba > mva { Some(K_FLOORS_A) } else if ba + bo > mv { Some(K_FLOORS) } else { None };
            let got = run(&g, 0, &a);
            assert_eq!(got.as_ref().err().map(|f| f.kind), want, "n {n} n_a {n_a} max_viol_a {mva} max_viol {mv}: {ba} + {bo} below");
            if let Err(f) = got { assert_eq!(f.cnt as usize, (if f.kind == K_FLOORS_A { ba } else { ba + bo }).min(15)); }
            cases += 1;
        } }
    } } } }
    println!("v0.5 group A: {cases} (n, n_a, max_viol_a, max_viol, below in A, below outside) cases match the rule");
    // THE CODES of the new kind: distinct from every code of the kinds 1..=9, they decode back, the names the engine logs
    let mut old = std::collections::HashSet::new();
    for kind in K_AUTH..=K_WF1 { for idx in 0..16u8 { for cnt in 0..16u8 { for gap in 0..16u8 { old.insert(code(Fail { kind, idx, cnt, gap })); } } } }
    let mut seen = std::collections::HashSet::new();
    for idx in 0..16u8 { for cnt in 0..16u8 { for gap in 0..6u8 {
        let f = Fail { kind: K_FLOORS_A, idx, cnt, gap };
        let c = code(f);
        assert!(c != 0 && !old.contains(&c) && seen.insert(c), "{c:#x}");
        assert_eq!(decode(c), Some(f));
    } } }
    assert_eq!(kind_name(K_FLOORS_A), "floors_a");
    assert_eq!(sub_name(K_DATA, D_GROUP), Some("group"));
    assert_eq!(gap_text(K_FLOORS_A, 0), gap_text(K_FLOORS, 0));
    assert_eq!(decode(code(Fail::new(11, 0))), None, "kind 11 is nobody's");
    println!("floors_a idx 0 cnt 3 gap 3 = {:#010x}, data / group = {:#010x}", code(Fail { kind: K_FLOORS_A, idx: 0, cnt: 3, gap: 3 }), code(Fail::new(K_DATA, D_GROUP)));
}

// ---------------------------------------------------------------------------------------------------------------- v0.6: SIZE
/// a Token-2022 account of `mint` holding `amount`
fn stok(mint: &[u8; 32], amount: u64) -> Vec<u8> { let mut d = vec![0u8; 170]; d[..32].copy_from_slice(mint); d[64..72].copy_from_slice(&amount.to_le_bytes()); d[108] = 1; d }
/// the plan's table (sniper-famcheck-1226 PLAN.md 4.2): he sold and 0.75 deep = pair 0 (top); he sold, or 1.5 deep = pair 1 (middle); neither = pair 2 (low)
fn plan_args() -> SizeArgs {
    // the limit state at 50 SOL: v1 = (50 - 0.75) SOL >> 16, dv = 0.75 SOL >> 16
    SizeArgs { ceil: 7_500_000, v1: (49_250_000_000u64 >> 16) as u32, dv: (750_000_000u64 >> 16) as u16, map: size_map([2, 2, 1, 1, 0, 0]), spend: [7_500, 4_900, 2_500], min_out: [13_000_000, 8_600_000, 4_400_000] }
}

#[test]
fn v06_size_data_bytes() {
    let a = plan_args();
    let d = size_data(&a);
    assert_eq!((d.len(), d[0]), (SIZE_DATA_LEN, OP_SIZE));
    assert_eq!(size_parse(&d), Ok(a));
    let hex = |d: &[u8]| d.iter().map(|b| format!("{b:02x}")).collect::<String>();
    // golden: the engine's builder (src/sizer.rs) asserts the same hex
    assert_eq!(hex(&d), "5be070720087770bb42c5a004c1d2413c409405dc600c039830080234300", "{}", hex(&d));
    assert_eq!(a.map, 0b00_00_01_01_10_10);
    // refused: a byte less, a byte more, another op, the map's high bits
    assert_eq!(size_parse(&d[..29]), Err(Z_DATA));
    let mut x = d.clone(); x.push(0); assert_eq!(size_parse(&x), Err(Z_DATA));
    let mut x = d.clone(); x[0] = OP_ASSERT; assert_eq!(size_parse(&x), Err(Z_DATA));
    for bit in 4..8 { let mut x = d.clone(); x[11] |= 1 << bit; assert_eq!(size_parse(&x), Err(Z_DATA), "bit {bit}"); }
    // every field at its largest value comes back
    let m = SizeArgs { ceil: u32::MAX, v1: 0xff_ffff, dv: u16::MAX, map: 0x0fff, spend: [u16::MAX; 3], min_out: [u32::MAX; 3] };
    assert_eq!(size_parse(&size_data(&m)), Ok(m));
    assert_eq!(PUMP_BUY_LEN, 8 + 8 + 8 + 1);
    assert_eq!(b58(&PUMP), "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P");
}

/// EVERY CELL of the table and both sides of each line
#[test]
fn v06_size_every_cell_and_boundary() {
    let a = plan_args();
    let bag = 10_000_000u64 * UNIT;                       // his bag: 10 M tokens; "sold" = 7.5 M or less left
    let (lim, d1, d2) = (50_000_000_000u64, 750_000_000u64, 1_500_000_000u64);
    let pair = |held: u64, vsol: u64| { let (c, i) = size_cell(&a, held, vsol); (c, i, size_pair(&a, i)) };
    let p = |i: usize| Some((a.spend[i] as u64 * SZ_SPEND_UNIT, a.min_out[i] as u64 * UNIT));
    // the six cells, well inside
    for (held, vsol, cell, i) in [
        (bag, lim - d1 / 2, 0u8, 2u8),             // not sold, 0.375 deep: LOW
        (bag, lim - 1_000_000_000, 1, 2),          // not sold, 1.0 deep: LOW (one of the two needs 1.5)
        (bag, lim - 2_000_000_000, 2, 1),          // not sold, 2.0 deep: MIDDLE
        (bag / 2, lim - d1 / 2, 3, 1),             // sold, 0.375 deep: MIDDLE
        (bag / 2, lim - 1_000_000_000, 4, 0),      // sold, 1.0 deep: TOP
        (0, lim - 2_000_000_000, 5, 0),            // sold everything, 2.0 deep: TOP
        (bag, lim + 5_000_000_000, 0, 2),          // the price ABOVE the limit: class 0 (pump's own check then refuses the buy)
    ] { assert_eq!(pair(held, vsol), (cell, i, p(i as usize)), "held {held} vsol {vsol}"); }
    assert_eq!((p(0), p(1), p(2)), (Some((750_000_000, 13_000_000 * UNIT)), Some((490_000_000, 8_600_000 * UNIT)), Some((250_000_000, 4_400_000 * UNIT))));
    // THE HOLDER'S LINE: exactly 75 % left = sold; one raw unit more = not sold
    let ceil = a.ceil as u64 * UNIT;
    assert_eq!((size_cell(&a, ceil, lim).0, size_cell(&a, ceil + 1, lim).0, size_cell(&a, 0, lim).0, size_cell(&a, u64::MAX, lim).0), (3, 0, 3, 0));
    // THE DEPTH LINES, in the program's unit (65,536 lamports of virtual SOL): at the line = deep; one unit above = not
    let u = 1u64 << SZ_V_SHIFT;
    let (v1, v2) = (a.v1 as u64 * u, (a.v1 - a.dv as u32) as u64 * u);
    assert_eq!((size_cell(&a, bag, v1).0, size_cell(&a, bag, v1 + u - 1).0, size_cell(&a, bag, v1 + u).0), (1, 1, 0), "0.75 deep");
    assert_eq!((size_cell(&a, bag, v2).0, size_cell(&a, bag, v2 + u - 1).0, size_cell(&a, bag, v2 + u).0), (2, 2, 1), "1.5 deep");
    assert_eq!((size_cell(&a, 0, v1 + u).0, size_cell(&a, 0, v1).0, size_cell(&a, 0, v2 + u).0, size_cell(&a, 0, v2).0), (3, 4, 4, 5));
    // the unit's rounding: the lines stand within 65,536 lamports (0.000066 SOL) of the limit less 0.75 / 1.5 SOL
    assert!(lim - d1 >= v1 && lim - d1 - v1 < u && lim - d2 >= v2 && lim - d2 - v2 < 2 * u, "{v1} {v2}");
    // no curve at all (virtual SOL 0) is the deepest class; the largest one the shallowest; nothing overflows
    assert_eq!((size_cell(&a, bag, 0).0, size_cell(&a, bag, u64::MAX).0), (2, 0));
    let w = SizeArgs { v1: 0xff_ffff, dv: u16::MAX, ceil: u32::MAX, ..a };
    assert_eq!((size_cell(&w, u64::MAX, u64::MAX).0, size_cell(&w, 0, 0).0), (0, 5));
    // dv larger than v1: class 2 is never reached (the sum is compared, nothing is subtracted)
    let w = SizeArgs { v1: 10, dv: 11, ..a };
    assert_eq!((size_cell(&w, bag, 0).0, size_cell(&w, bag, 10 * u).0, size_cell(&w, bag, 11 * u).0), (1, 1, 0));
    // "NO BUY": the map's value 3, or a spend of 0, in any cell
    let n = SizeArgs { map: size_map([3, 2, 1, 1, 0, 0]), ..a };
    assert_eq!(size_pair(&n, size_cell(&n, bag, lim).1), None);
    let z = SizeArgs { spend: [7_500, 4_900, 0], ..a };
    assert_eq!((size_pair(&z, 2), size_pair(&z, 1), size_pair(&z, 3)), (None, p(1), None));
    // the most a SIZE instruction can ever spend is the largest of its three written spends
    assert_eq!((0..=5u8).filter_map(|c| size_pair(&a, ((a.map >> (2 * c)) & 3) as u8)).map(|x| x.0).max(), Some(750_000_000));
}

/// THE NAMED HOLDER'S ACCOUNT: his token account of this mint, or no account at all. Everything else is refused: nothing is bought
#[test]
fn v06_size_holder_account() {
    let (mint, other) = (k(0x11), k(0x12));
    assert_eq!(holder_amount(&TOKEN_2022, &stok(&mint, 5), &mint), Ok(5));
    assert_eq!(holder_amount(&TOKEN, &stok(&mint, 7)[..165], &mint), Ok(7));
    // closed / never made: the system program's, no data (with or without lamports: anybody can send lamports to an address)
    assert_eq!(holder_amount(&SYSTEM, &[], &mint), Ok(0));
    // ANOTHER MINT'S ACCOUNT (an empty one would read "he sold"): refused
    assert_eq!(holder_amount(&TOKEN_2022, &stok(&other, 0), &mint), Err(()));
    // AN ACCOUNT OF ANOTHER PROGRAM made to look like his (the right mint bytes, any amount): refused
    assert_eq!(holder_amount(&k(0x77), &stok(&mint, 0), &mint), Err(()));
    assert_eq!(holder_amount(&k(0x77), &stok(&mint, u64::MAX), &mint), Err(()));
    // a system account WITH data, a short token account, one that is not in use (state 0), the mint account itself (82 bytes)
    assert_eq!(holder_amount(&SYSTEM, &[0u8; 8], &mint), Err(()));
    assert_eq!(holder_amount(&TOKEN_2022, &stok(&mint, 5)[..164], &mint), Err(()));
    let mut d = stok(&mint, 5); d[108] = 0; assert_eq!(holder_amount(&TOKEN_2022, &d, &mint), Err(()));
    assert_eq!(holder_amount(&TOKEN_2022, &[1u8; 82], &mint), Err(()));
    // a frozen account (state 2) still says what it holds
    let mut d = stok(&mint, 9); d[108] = 2; assert_eq!(holder_amount(&TOKEN_2022, &d, &mint), Ok(9));
}

/// THE CHECKS IN ORDER, and that nothing but the three written pairs can come out
#[test]
fn v06_size_checks_in_order() {
    let a = plan_args();
    let d = size_data(&a);
    let (mint, sys) = (k(0x11), SYSTEM);
    let (h, c) = (stok(&mint, 0), wcurve(48_000_000_000));
    let f = |s: u8| Err(Fail::new(K_SIZE, s));
    let go = |d: &[u8], n: usize, k16: &[u8; 32], ho: &[u8; 32], hd: &[u8], cv: &[u8]| size_check(d, n, k16, (ho, hd), &mint, cv);
    assert_eq!(go(&d, 18, &PUMP, &TOKEN_2022, &h, &c), Ok((5, 750_000_000, 13_000_000 * UNIT)));
    // data first, then the count, then pump, then the holder, then the curve
    assert_eq!(go(&d[..29], 17, &sys, &sys, &[1], &[]), f(Z_DATA));
    assert_eq!(go(&d, 17, &sys, &sys, &[1], &[]), f(Z_ACCOUNTS));
    assert_eq!(go(&d, 19, &sys, &sys, &[1], &[]), f(Z_ACCOUNTS));
    assert_eq!(go(&d, 18, &sys, &sys, &[1], &[]), f(Z_PUMP));
    let mut p2 = PUMP; p2[31] ^= 1; assert_eq!(go(&d, 18, &p2, &TOKEN_2022, &h, &c), f(Z_PUMP));
    assert_eq!(go(&d, 18, &PUMP, &sys, &[1], &[]), f(Z_HOLDER));
    assert_eq!(go(&d, 18, &PUMP, &TOKEN_2022, &stok(&k(0x12), 0), &c), f(Z_HOLDER));
    assert_eq!(go(&d, 18, &PUMP, &TOKEN_2022, &h, &c[..23]), f(Z_CURVE));
    // no buy: its own code, with the cell
    let n = size_data(&SizeArgs { map: size_map([2, 2, 1, 1, 0, 3]), ..a });
    assert_eq!(go(&n, 18, &PUMP, &TOKEN_2022, &h, &c), Err(Fail { kind: K_SIZE, idx: Z_NOBUY, cnt: 5, gap: 0 }));
    // FUZZ: whatever the 30 bytes, the holder and the curve say, the answer is a refusal or one of the three pairs written in those bytes
    let mut s = 0x9e3779b97f4a7c15u64;
    let mut r = || { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s };
    let (mut ok, mut no) = (0, 0);
    for _ in 0..200_000 {
        let mut x = [0u8; 30]; for b in x.iter_mut() { *b = r() as u8; }
        x[0] = OP_SIZE; if r() % 4 != 0 { x[11] &= 0x0f; }
        let held = if r() % 3 == 0 { 0 } else { r() >> (r() % 40) };
        let hd = stok(&mint, held);
        let cv = wcurve(r() >> (r() % 30));
        match go(&x, 18, &PUMP, &TOKEN_2022, &hd, &cv) {
            Ok((cell, sp, mo)) => {
                ok += 1;
                let a = size_parse(&x).unwrap();
                assert!(cell <= 5 && (0..3).any(|i| sp == a.spend[i] as u64 * SZ_SPEND_UNIT && mo == a.min_out[i] as u64 * UNIT) && sp > 0 && sp <= u16::MAX as u64 * SZ_SPEND_UNIT, "{x:?}");
            }
            Err(e) => { no += 1; assert!(e.kind == K_SIZE && (e.idx == Z_DATA || e.idx == Z_NOBUY), "{e:?}"); }
        }
    }
    assert!(ok > 50_000 && no > 10_000, "{ok} {no}");
}

/// SIZE's codes: decoded, distinct from every other code of ours, never one of pump's numbers
#[test]
fn v06_size_codes() {
    let mut ours = std::collections::HashSet::new();
    for kind in K_AUTH..=K_FLOORS_A { for idx in 0..16u8 { for cnt in 0..16u8 { for gap in 0..16u8 { ours.insert(code(Fail { kind, idx, cnt, gap })); } } } }
    let mut mine = Vec::new();
    for idx in Z_DATA..=Z_NOBUY { for cnt in 0..=5u8 {
        if cnt > 0 && idx != Z_NOBUY { continue; }
        let f = Fail { kind: K_SIZE, idx, cnt, gap: 0 };
        let c = code(f);
        assert!(c != 0 && !ours.contains(&c) && !mine.contains(&c) && !(6000..=6999).contains(&c) && c > 0x1_0000, "{c:#x}");
        assert_eq!((decode(c), size_fail(c)), (Some(f), Some((idx, cnt))));
        mine.push(c);
    } }
    assert_eq!(mine.len(), 5 + 6);
    assert_eq!((size_fail(0x179a), size_fail(code(Fail::new(K_FLOORS, 2))), decode(code(Fail { kind: K_SIZE, idx: Z_DATA, cnt: 1, gap: 0 }))), (None, None, None));
    assert_eq!((kind_name(K_SIZE), sub_name(K_SIZE, Z_HOLDER), sub_name(K_SIZE, Z_NOBUY)), ("size", Some("not_his_account"), Some("no_buy")));
    println!("size no_buy cell 0 = {:#010x}, not his account = {:#010x}, not pump = {:#010x}", code(Fail { kind: K_SIZE, idx: Z_NOBUY, cnt: 0, gap: 0 }), code(Fail::new(K_SIZE, Z_HOLDER)), code(Fail::new(K_SIZE, Z_PUMP)));
}
