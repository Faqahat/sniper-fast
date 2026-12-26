//! dip105: the GBX client against a mock endpoint on this machine, the request's bytes, the connected list, the rate limit, the GBX copy
use super::mock::{self, Reply, Seen};
use super::*;
use crate::presend_lean as plean;
use crate::presend_live as pl;
use crate::snipe_build as sb;
use prost::Message;
use std::sync::atomic::{AtomicBool, AtomicU32};

const U: Pk = [7; 32];
const M: Pk = [9; 32];
fn key(b: u8) -> SigningKey { SigningKey::from_bytes(&[b; 32]) }
fn l() -> crate::snipe::Launch { sb::launch_from_target(M, [0xC1; 32]) }
fn guard() -> Ix { let mut d = vec![15, 0, 0]; d.extend(5u64.to_le_bytes()); d.push(5); Ix { program: *plean::LIGHTHOUSE, accounts: vec![], data: d } }
fn try_(min: u64, tip: Option<(Pk, u64)>) -> Vec<Ix> { pl::attempt_ixs(U, &l(), 490_000_000, min, 110_000, 1_000, guard(), tip).0 }
const REGIONED: &[u8] = include_bytes!("../../testdata/dip105/gbx_regioned_20261225.bin");
const REGIONS: &[u8] = include_bytes!("../../testdata/dip105/gbx_regions_20261225.bin");

/// a mock that logs in any key whose challenge is signed right, and answers SendBundle with `send`
fn handler(life_s: i64, logins: Arc<AtomicU32>, send: impl Fn(&Seen) -> Reply + Send + Sync + 'static) -> mock::Handler {
    Arc::new(move |s: &Seen| match s.path.as_str() {
        AUTH_CHALLENGE => {
            let r = jito::GenerateAuthChallengeRequest::decode(&s.body[..]).unwrap();
            assert_eq!((r.role, r.pubkey.len()), (jito::ROLE_SEARCHER, 32));
            Reply::ok(jito::GenerateAuthChallengeResponse { challenge: "c-123".into() }.encode_to_vec())
        }
        AUTH_TOKENS => {
            let r = jito::GenerateAuthTokensRequest::decode(&s.body[..]).unwrap();
            let pk: [u8; 32] = r.client_pubkey[..].try_into().unwrap();
            let want = format!("{}-c-123", bs58::encode(pk).into_string());
            let ok = r.challenge == want && ed25519_dalek::VerifyingKey::from_bytes(&pk).unwrap().verify_strict(want.as_bytes(), &ed25519_dalek::Signature::from_slice(&r.signed_challenge).unwrap()).is_ok();
            if !ok { return Reply::err(16, "bad signature"); }
            let n = logins.fetch_add(1, Relaxed) + 1;
            let exp = |s: i64| Some(jito::Timestamp { seconds: (now_ns() / 1_000_000_000) as i64 + s, nanos: 0 });
            Reply::ok(jito::GenerateAuthTokensResponse { access_token: Some(jito::Token { value: format!("access-{n}"), expires_at_utc: exp(life_s) }),
                refresh_token: Some(jito::Token { value: format!("refresh-{n}"), expires_at_utc: exp(1) }) }.encode_to_vec())
        }
        SEND_BUNDLE => send(s),
        GET_REGIONS => Reply::ok(REGIONS.to_vec()),
        GET_LEADERS_REGIONED => Reply::ok(REGIONED.to_vec()),
        _ => Reply::err(12, "unimplemented"),
    })
}
fn uuid(u: &str) -> Reply { Reply::ok(jito::SendBundleResponse { uuid: u.into() }.encode_to_vec()) }

#[test]
fn dip105_the_request_is_the_protos_bytes() {
    // by hand from bundle.proto / searcher.proto: SendBundleRequest{1: Bundle{3: Packet{1: data}, 5: slot, 6: target}}
    let tx = [0xAAu8; 3];
    let r = request(&tx, 486_000_123, &[[0x11; 32]]);
    let mut packet = vec![0x0a, 3]; packet.extend(tx);                         // Packet.data (1, bytes)
    let mut b = vec![0x1a, packet.len() as u8]; b.extend(&packet);             // Bundle.packets (3)
    b.push(0x28); b.extend([0xfb, 0x8b, 0xdf, 0xe7, 0x01]);                    // Bundle.slot (5, varint 486000123 = 0x1CF7C5FB)
    b.extend([0x32, 32]); b.extend([0x11; 32]);                                // Bundle.target_accounts (6, bytes)
    let mut want = vec![0x0a, b.len() as u8]; want.extend(&b);                 // SendBundleRequest.bundle (1)
    assert_eq!(encode(&r), want);
    // 486000123 really is that varint
    let mut v = Vec::new(); prost::encoding::encode_varint(486_000_123, &mut v); assert_eq!(v, [0xfb, 0x8b, 0xdf, 0xe7, 0x01]);
    // no header (2), no packet meta, no dropping index (4), no bundle id (7); at most 16 targets
    let d = SendBundleRequest::decode(&want[..]).unwrap().bundle.unwrap();
    assert_eq!((d.packets.len(), d.packets[0].meta.is_none(), d.dropping_indices.len(), d.slot, d.target_bundle_id.is_none()), (1, true, 0, Some(486_000_123), true));
    assert_eq!(request(&tx, 1, &[[1; 32]; 20]).bundle.unwrap().target_accounts.len(), MAX_TARGETS);
    // a Jito client's bundle (packets only) reads as a GBX bundle without the new fields: the wire is compatible
    let j = jito::SendBundleRequest { bundle: Some(jito::Bundle { packets: vec![jito::Packet { data: tx.to_vec(), meta: None }] }) }.encode_to_vec();
    let g = SendBundleRequest::decode(&j[..]).unwrap().bundle.unwrap();
    assert_eq!((g.packets[0].data.clone(), g.slot, g.target_accounts.len()), (tx.to_vec(), None, 0));
    assert_eq!(digest(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}

#[test]
fn dip105_the_real_answers_of_26_dec_decode() {
    // the bytes ams-gbx.astralane.io:5064 answered on 25 Dec 2026 23:02 UTC (keyless calls; GBX_FACTS.md a)
    let rg = GetRegionsResponse::decode(REGIONS).unwrap();
    assert_eq!((rg.current_region.as_str(), rg.available_regions.join(",")), ("ams", "ams,fra,lon,nyo,tyo".to_string()));
    let b = Book::from_regioned(&ConnectedLeadersRegionedResponse::decode(REGIONED).unwrap(), 1_000);
    assert_eq!((b.validators.len(), b.n_slots(), b.regions.join(",")), (18, 36_124, "ams,fra,lon,tyo".to_string()));
    let of = |p: &str| b.validators.iter().find(|v| v.0.starts_with(p)).map(|v| (b.regions[v.1 as usize].as_str(), v.2)).unwrap();
    assert_eq!((of("AgasPtDa").0, of("E8fRwe9k").0, of("HH5dA42X").0, of("Ha1iade1").0, of("8pyp3vfV").0), ("fra", "fra", "ams", "tyo", "lon"));
    // epoch 1125 (486,000,000 .. 486,431,999): the 33,920 slots of the facts file, by region
    let ep: Vec<(String, usize)> = b.ahead(486_000_000);
    assert_eq!(ep.iter().map(|x| x.1).sum::<usize>(), 33_920);
    assert_eq!(ep, vec![("ams".to_string(), 2_304), ("fra".to_string(), 30_460), ("lon".to_string(), 204), ("tyo".to_string(), 952)]);
    // a slot of the list and one that is not on it
    let first = 485_972_780u64;
    let (v, r) = b.at(first).unwrap();
    assert!(b.validators.iter().any(|x| x.0 == v) && ["ams", "fra", "lon", "tyo"].contains(&r));
    let free = (first..first + 2_000).find(|s| b.at(*s).is_none()).unwrap();
    assert!(b.at(free).is_none() && b.at(0).is_none() && b.at(u64::MAX).is_none());
    // leaders hold 4 slots in a row: a listed slot's neighbours inside its group of four are the same validator's
    let g = first / 4 * 4;
    assert!((g..g + 4).all(|s| b.at(s).map(|x| x.0) == Some(v)));
}

#[test]
fn dip105_a_list_too_old_is_no_list() {
    let mut r = ConnectedLeadersRegionedResponse::default();
    r.connected_validators.insert("fra".into(), ConnectedLeadersResponse { connected_validators: [("V1".to_string(), SlotList { slots: vec![100, 101, 102, 103] })].into() });
    r.connected_validators.insert("ams".into(), ConnectedLeadersResponse { connected_validators: [("V2".to_string(), SlotList { slots: vec![200, 201] }), ("V3".to_string(), SlotList { slots: vec![] })].into() });
    let b = Book::from_regioned(&r, 50_000);
    assert_eq!((b.at(100), b.at(103), b.at(104), b.at(201), b.at(99)), (Some(("V1", "fra")), Some(("V1", "fra")), None, Some(("V2", "ams")), None));
    assert!(b.fresh(50_000, 0) && b.fresh(230_000, 180_000) && !b.fresh(230_001, 180_000));
    // no list yet is never fresh, whatever the age allowed
    assert!(!Book::default().fresh(1, i64::MAX) && Book::default().at(100).is_none());
    let c = BookCell::default();
    assert!(c.get().is_some_and(|b| b.fetched_ms == 0));
    c.set(b.clone());
    assert_eq!(*c.get().unwrap(), b);
    // while a refresh holds the cell the sender gets nothing, at once (it never waits)
    let g = c.0.lock().unwrap();
    let t = std::time::Instant::now();
    assert!(c.get().is_none() && t.elapsed() < Duration::from_millis(5));
    drop(g);
    assert!(c.get().is_some());
}

#[test]
fn dip105_five_a_second_for_a_key_in_a_region() {
    let l = Limiter::new(5);
    let s = 1_000_000_000u64;
    assert_eq!((0..8).filter(|i| l.try_take(10 * s + i * 1_000)).count(), 5);
    // a rolling second: nothing until the first of the five is a second old
    assert!(!l.try_take(10 * s + 999_999_999));
    assert!(l.try_take(11 * s) && !l.try_take(11 * s + 500));
    assert_eq!((0..8).filter(|i| l.try_take(11 * s + 7_000 + i)).count(), 4);
    // over a minute: never more than 5 in any second, 300 in all
    let l = Limiter::new(5);
    let took: Vec<u64> = (0..60_000u64).map(|ms| 100 * s + ms * 1_000_000).filter(|t| l.try_take(*t)).collect();
    assert_eq!(took.len(), 300);
    assert!(took.windows(6).all(|w| w[5] - w[0] >= s));
    // one limiter for a key and a host, whatever entry asks; the lower rate stands; another key or another region has its own
    let (a, b) = (limiter(&[0xA1; 32], "fra-gbx.test", 5), limiter(&[0xA1; 32], "fra-gbx.test", 4));
    assert!(Arc::ptr_eq(&a, &b) && a.per_sec() == 4);
    assert_eq!((0..9).filter(|i| a.try_take(*i) || b.try_take(*i)).count(), 4);
    let (c, d) = (limiter(&[0xA2; 32], "fra-gbx.test", 5), limiter(&[0xA1; 32], "ams-gbx.test", 5));
    assert!(!Arc::ptr_eq(&a, &c) && !Arc::ptr_eq(&a, &d) && c.try_take(1) && d.try_take(1));
    // a busy lock is "no room", at once
    let g = c.recent.lock().unwrap();
    assert!(!c.try_take(2));
    drop(g);
}

#[test]
fn dip105_the_gbx_copy_only_of_a_try_that_can_only_buy() {
    let lane = Some(([0x55; 32], 1_000_000u64));
    let n = try_(12_345, lane);
    let (v, cu, price) = twin_ixs(&n, &U, 2_200_000, 0).unwrap();
    // the price that pays 2.2 M lamports at 110,000 units; the lane's tip is gone; nothing else moved
    assert_eq!((cu, price, fee_of(cu, price)), (110_000, 20_000_000, 2_200_000));
    assert_eq!(v.len(), n.len() - 1);
    assert_eq!(v[1].data, crate::build::cu_price_ix(20_000_000).data);
    for i in [0usize, 2, 3, 4, 5] { assert_eq!(format!("{:?}", v[i]), format!("{:?}", n[i])); }
    assert!(!v.iter().any(|x| x.program == *crate::pda::SYSTEM_PROGRAM));
    // a planned Jito tip behind the lane's tip and a loaded-data limit behind both: both tips go, the limit stays last
    let mut m = n.clone(); crate::jitotip::add(&mut m, U, crate::jitotip::account(3), 150_000).unwrap(); m.push(crate::build::loaded_data_limit_ix(16 << 20));
    let (v2, _, _) = twin_ixs(&m, &U, 7_950_000, 0).unwrap();
    assert_eq!((v2.len(), v2.last().unwrap().data[0], v2[1].data.clone()), (n.len(), 4, crate::build::cu_price_ix(72_272_727).data));
    // a try without a lane tip: the same list but for the price
    let (v3, _, _) = twin_ixs(&try_(12_345, None), &U, 5_000, 0).unwrap();
    assert_eq!((v3.len(), v3[1].data.clone()), (6, crate::build::cu_price_ix(45_455).data));
    // the slot's second and third copy: one micro-lamport step less each, so no two copies are the same bytes; the fee is the same to the lamport
    let (b1, _, p1) = twin_ixs(&n, &U, 2_200_000, 1).unwrap();
    assert_eq!((p1, fee_of(110_000, p1), b1.len(), twin_ixs(&n, &U, 2_200_000, 2).unwrap().2, twin_ixs(&n, &U, 2_200_000, 1_000).unwrap().2), (19_999_999, 2_200_000, v.len(), 19_999_998, 19_999_936));
    // at GBX's minimum the step goes up instead: limit x price never falls under 5,000 lamports
    assert_eq!((twin_ixs(&n, &U, 5_000, 0).unwrap().2, twin_ixs(&n, &U, 5_000, 2).unwrap().2, min_price(110_000)), (45_455, 45_457, 45_455));
    // the fee's limits
    for f in [0, 4_999, MAX_FEE + 1, u64::MAX] { assert_eq!(twin_ixs(&n, &U, f, 0).err(), Some(BAD_FEE)); }
    assert!(twin_ixs(&n, &U, MIN_FEE, 0).is_ok() && twin_ixs(&n, &U, MAX_FEE, 0).is_ok());
    // WHAT COULD SUCCEED WITHOUT A BUY, or is no try of ours: never a GBX copy (it would pay the dear fee for nothing)
    assert_eq!(twin_ixs(&try_(u64::MAX, lane), &U, 2_200_000, 0).err(), Some(crate::jitotip::PROBE));
    assert_eq!(twin_ixs(&try_(0, lane), &U, 2_200_000, 0).err(), Some(crate::jitotip::NO_MIN));
    assert_eq!(twin_ixs(&plean::setup_tx_ixs(U, M, 1_000, guard(), lane), &U, 2_200_000, 0).err(), Some(crate::jitotip::NO_BUY));
    assert_eq!(twin_ixs(&sb::sell_message_ixs(U, &l(), 5, 1, 90_000, 1_000, true), &U, 2_200_000, 0).err(), Some(crate::jitotip::NOT_BUY));
    let mut x = n.clone(); x.remove(2); assert_eq!(twin_ixs(&x, &U, 2_200_000, 0).err(), Some(crate::jitotip::NO_GUARD));
    let mut x = n.clone(); x[3].data = vec![1]; assert_eq!(twin_ixs(&x, &U, 2_200_000, 0).err(), Some(crate::jitotip::NO_CREATE));
    let mut x = n.clone(); x.swap(0, 1); assert_eq!(twin_ixs(&x, &U, 2_200_000, 0).err(), Some(NO_BUDGET));
    let mut x = n.clone(); x.remove(1); assert_eq!(twin_ixs(&x, &U, 2_200_000, 0).err(), Some(NO_BUDGET));
    assert_eq!(twin_ixs(&[], &U, 2_200_000, 0).err(), Some(NO_BUDGET));
    // THE FEE IS A CEILING: the price is rounded down and the chain rounds the fee up, so a fill pays exactly the fee asked for, never a lamport
    // more (the cap holds to the lamport). Only at GBX's minimum it is rounded up: limit x price is then 5,000 lamports in full
    for (fee, cu) in [(5_001u64, 110_000u32), (1_777_767, 63_966), (2_200_000, 97_000), (2_500_000, 110_000), (7_995_000, 113_400), (10_000_000, 200_000)] {
        let p = price_for(fee, cu);
        assert!(fee_of(cu, p) == fee && fee_of(cu, p + 1) >= fee && (cu as u128 * p as u128) <= fee as u128 * 1_000_000, "{fee} {cu} {p}");
    }
    for cu in [60_000u32, 97_000, 110_000, 113_400, 200_000] { let p = price_for(MIN_FEE, cu); assert!(cu as u128 * p as u128 >= 5_000_000_000 && fee_of(cu, p) <= MIN_FEE + 1 && p == min_price(cu), "{cu} {p}"); }
    // our Jito-cell try today (110,000 x 1,000) pays 110 lamports: below GBX's minimum
    assert!(fee_of(110_000, 1_000) < MIN_FEE && fee_of(110_000, 50_000) >= MIN_FEE);
}

#[tokio::test]
async fn dip105_the_auth_key_is_never_the_trading_wallet() {
    let pay = key(3).verifying_key().to_bytes();
    let e = Gbx::new("gbx-fra", "http://127.0.0.1:9", key(3), 5, Some(&pay)).err().unwrap().to_string();
    assert!(e.contains("auth keypair is the payer's"), "{e}");
    assert!(Gbx::new("gbx-fra", "http://127.0.0.1:9", key(4), 5, Some(&pay)).is_ok());
    for (url, n, why) in [("fra-gbx.astralane.io:5064", 5, "needs a scheme"), ("http://127.0.0.1:9", 0, "max_per_sec 0"), ("http://127.0.0.1:9", 51, "max_per_sec 51")] {
        let e = Gbx::new("g", url, key(4), n, None).err().unwrap().to_string();
        assert!(e.contains(why), "{e}");
    }
    assert_eq!((host_of("http://fra-gbx.astralane.io:5064"), host_of("http://127.0.0.1:5064/"), host_of("http://[::1]:5064"), host_of("https://localhost")),
        (("fra-gbx.astralane.io".to_string(), false), ("127.0.0.1".to_string(), true), ("::1".to_string(), true), ("localhost".to_string(), true)));
    assert_eq!((region_of_host("fra-gbx.astralane.io"), region_of_host("ams-gbx.astralane.io"), region_of_host("jp-gbx.astralane.io")), ("fra".to_string(), "ams".to_string(), "jp".to_string()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip107_the_lock_of_tests_and_dry_runs() {
    // dip107: the build is released. In a test (and with GBX_LOCAL_ONLY set: every test run and dry run) a login or a bundle still leaves only
    // for an endpoint on this machine. The name below is a reserved one that resolves nowhere: nothing could reach anybody even without the lock
    assert!(RELEASED && local_only());
    let g = Gbx::new("gbx-fra", "http://fra-gbx.invalid:5064", key(5), 5, None).unwrap();
    assert!(!g.may_call() && !g.local && g.region() == "fra");
    let n0 = crate::netcount::total();
    assert!(g.login(true).await.unwrap_err().to_string().contains("gbx_not_released"));
    assert!(matches!(g.send(request(&[1, 2, 3], 5, &[]), || 0).await, Err(GbxError::NotReleased)));
    *g.cached.lock().unwrap() = Some(CachedToken { value: "x".into(), exp_ms: unix_ms() + 600_000, issued_ms: unix_ms() });
    assert!(matches!(g.send(request(&[1, 2, 3], 5, &[]), || 0).await, Err(GbxError::NotReleased)));
    assert_eq!((g.stats.sent.load(Relaxed), crate::netcount::total()), (0, n0));
    let stop = Arc::new(AtomicBool::new(false));
    let h = tokio::spawn(g.clone().keep_token(stop.clone(), || true, |_, _| panic!("a login was tried")));
    tokio::time::sleep(Duration::from_millis(700)).await;
    stop.store(true, Relaxed);
    h.await.unwrap();
    assert_eq!(g.stats.logins.load(Relaxed) + g.stats.login_errors.load(Relaxed), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip107_no_login_loop() {
    // REVIEW (point 5): an endpoint whose tokens carry no expiry, one in the past, or 4 s of life made the keeper log in about 20 times a
    // second. Now: never two logins within LOGIN_GAP (5 s), and such a token is a FAILED login, said so
    use crate::send::jito;
    let run = |off: Option<i64>, ms: u64| async move {
        let m = mock::start(Arc::new(move |s: &Seen| match s.path.as_str() {
            AUTH_CHALLENGE => Reply::ok(jito::GenerateAuthChallengeResponse { challenge: "c".into() }.encode_to_vec()),
            AUTH_TOKENS => { let exp = off.map(|o| jito::Timestamp { seconds: (now_ns() / 1_000_000_000) as i64 + o, nanos: 0 });
                Reply::ok(jito::GenerateAuthTokensResponse { access_token: Some(jito::Token { value: "a".into(), expires_at_utc: exp.clone() }), refresh_token: Some(jito::Token { value: "r".into(), expires_at_utc: exp }) }.encode_to_vec()) }
            _ => Reply::err(12, "unimplemented"),
        })).await;
        let g = Gbx::new("gbx-test", &m.url, key(21), 5, None).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let notes: Arc<Mutex<Vec<(bool, String)>>> = Default::default();
        let n2 = notes.clone();
        let h = tokio::spawn(g.clone().keep_token(stop.clone(), || true, move |ok, how| n2.lock().unwrap().push((ok, how))));
        tokio::time::sleep(Duration::from_millis(ms)).await;
        stop.store(true, Relaxed);
        let _ = h.await;
        let n = notes.lock().unwrap().clone();
        (m.calls(AUTH_CHALLENGE).len(), m.calls(AUTH_TOKENS).len(), n, g.cached_token(unix_ms()))
    };
    let (a, b, c, d) = tokio::join!(run(None, 3_000), run(Some(-2), 3_000), run(Some(4), 7_000), run(Some(7), 7_500));
    for (what, (ch, tk, notes, tok)) in [("no expiry", &a), ("expired 2 s ago", &b)] {
        assert_eq!((*ch, *tk, notes.len(), tok.is_none()), (1, 1, 1, true), "{what}: {notes:?}");
        assert!(!notes[0].0 && notes[0].1.contains("no life"), "{what}: {notes:?}");
    }
    // a token that lives 4 s (under the 5 s a bundle needs): one login at the start, the next one 5 s later, not before
    assert_eq!((c.0, c.1), (2, 2), "{:?}", c.2);
    assert!(c.2.iter().all(|x| !x.0));
    // A GOOD token that lives 6 to 7 s: it is due again at half its life, about 3 s on; the next login is made 5 s after the first, not
    // before (in 7.5 s: two logins, both good; without the 5 s between them it would be three)
    assert_eq!((d.0, d.1, d.2.len()), (2, 2, 2), "{:?}", d.2);
    assert!(d.2.iter().all(|x| x.0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip107_a_bundle_whose_slot_has_passed_is_not_sent() {
    // REVIEW (point 8): the newest slot is asked when the connection is READY (after a broken connection that can be seconds later): a bundle
    // for a slot that is over is not sent; the endpoint sees nothing of it
    let m = mock::start(handler(600, Default::default(), |_| uuid("ok"))).await;
    let g = Gbx::new("gbx-test", &m.url, key(22), 5, None).unwrap();
    g.login(false).await.unwrap();
    let req = request(&[7u8; 300], 1_000, &[[3; 32]]);
    let e = g.send(req.clone(), || 1_001).await.unwrap_err();
    assert_eq!((e.code(), matches!(e, GbxError::Late), m.calls(SEND_BUNDLE).len(), g.stats.late.load(Relaxed), g.stats.sent.load(Relaxed)), ("slot_passed", true, 0, 1, 0));
    // in its slot, and before it: sent
    assert_eq!((g.send(req.clone(), || 1_000).await.unwrap(), g.send(req.clone(), || 998).await.unwrap(), m.calls(SEND_BUNDLE).len()), ("ok".to_string(), "ok".to_string(), 2));
    // A MESSAGE HANDED OVER IN ITS SLOT is waited for as any call, also when its answer comes after the slot's end (here 300 ms later)
    let slow = mock::start(handler(600, Default::default(), |_| uuid("late-answer").after(Duration::from_millis(300)))).await;
    let g2 = Gbx::new("gbx-test2", &slow.url, key(23), 5, None).unwrap();
    g2.login(false).await.unwrap();
    let clock = Arc::new(AtomicU64::new(1_000));
    let c2 = clock.clone();
    let h = tokio::spawn({ let (g2, req) = (g2.clone(), req.clone()); async move { g2.send(req, move || c2.load(Relaxed)).await } });
    slow.wait_calls(SEND_BUNDLE, 1, 2_000).await;
    clock.store(1_001, Relaxed);
    assert_eq!((h.await.unwrap().unwrap(), g2.stats.late.load(Relaxed), g2.stats.ok.load(Relaxed)), ("late-answer".to_string(), 0, 1));
    // a bundle without a slot (none of ours) is not held back
    let mut free = req.clone(); free.bundle.as_mut().unwrap().slot = None;
    assert!(g.send(free, || u64::MAX).await.is_ok());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dip107_a_broken_connection_sends_no_bundle_after_its_slot() {
    // SECOND REVIEW 1 (its own test, made to assert): tonic's ready() says nothing about a connection. A bundle handed over while the
    // connection is BROKEN waits in the channel; before, it was sent 1.1 s later, long after its slot. Now the slot is watched while
    // the call waits and looked at again when a connection takes the message: the call is given up and NOTHING arrives later
    let m = mock::start(handler(600, Default::default(), |_| uuid("u"))).await;
    let target = m.url.trim_start_matches("http://").to_string();
    // a proxy with an accept queue of one: while it does not accept, a new connection hangs (a real broken path)
    let sk = tokio::net::TcpSocket::new_v4().unwrap(); sk.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let l = sk.listen(1).unwrap(); let addr = l.local_addr().unwrap();
    let pump = |c: tokio::net::TcpStream, t: String| tokio::spawn(async move { let mut c = c; let mut s = tokio::net::TcpStream::connect(t).await.unwrap(); let _ = tokio::io::copy_bidirectional(&mut c, &mut s).await; });
    let g = Gbx::new("gbx-test", &format!("http://{addr}"), key(25), 50, None).unwrap();
    let g2 = g.clone();
    let login = tokio::spawn(async move { g2.login(false).await.map(|x| x.to_string()).map_err(|e| e.to_string()) });
    let (c, _) = l.accept().await.unwrap();
    let h = pump(c, target.clone());
    assert!(login.await.unwrap().is_ok());
    let clock = Arc::new(AtomicU64::new(1_000));
    let c2 = clock.clone();
    assert!(g.send(request(&[7u8; 300], 1_000, &[[3; 32]]), move || c2.load(Relaxed)).await.is_ok(), "the good connection");
    // the connection breaks; new ones hang
    h.abort(); let _ = h.await;
    let mut fill = Vec::new();
    for _ in 0..4 { let f = tokio::time::timeout(Duration::from_millis(150), tokio::net::TcpStream::connect(addr)).await; if let Ok(Ok(s)) = f { fill.push(s); } }
    let n0 = m.calls(SEND_BUNDLE).len();
    let t0 = std::time::Instant::now();
    let (c3, c4, g3) = (clock.clone(), clock.clone(), g.clone());
    let snd = tokio::spawn(async move { let r = g3.send(request(&[8u8; 300], 1_000, &[[3; 32]]), move || c3.load(Relaxed)).await; (r.map_err(|e| e.code().to_string()), t0.elapsed()) });
    tokio::time::sleep(Duration::from_millis(250)).await;
    c4.store(1_001, Relaxed);                                                 // the bundle's slot is over
    let (r, took) = snd.await.unwrap();
    assert_eq!(r, Err("slot_passed".to_string()));
    assert!(took >= Duration::from_millis(240) && took < Duration::from_millis(400), "given up when its slot was over, not when a connection came: {took:?}");
    // the path heals 250 ms later: NOTHING of that bundle arrives
    tokio::time::sleep(Duration::from_millis(250)).await;
    drop(fill);
    let acc = tokio::spawn(async move { loop { let Ok((c, _)) = l.accept().await else { return }; let t = target.clone(); tokio::spawn(async move { let mut c = c; let mut s = tokio::net::TcpStream::connect(t).await.unwrap(); let _ = tokio::io::copy_bidirectional(&mut c, &mut s).await; }); } });
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert_eq!((m.calls(SEND_BUNDLE).len() - n0, g.stats.late.load(Relaxed), g.stats.sent.load(Relaxed)), (0, 1, 1), "a bundle of a passed slot reached the endpoint");
    // and the client works again on the healed path, for a slot that is not over
    let c5 = clock.clone();
    assert!(g.send(request(&[9u8; 300], 1_001, &[[3; 32]]), move || c5.load(Relaxed)).await.is_ok());
    assert_eq!(m.calls(SEND_BUNDLE).len() - n0, 1);
    acc.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip107_the_slot_is_looked_at_where_the_connection_takes_the_bundle() {
    // the bundle's slot ends between the call and the moment the connection takes the bundle's message to write it (here: at the very
    // next look at the slot after the call's own): the message is HELD BACK. The endpoint gets no bundle, the call counts as late
    let m = mock::start(handler(600, Default::default(), |_| uuid("u"))).await;
    let g = Gbx::new("gbx-test", &m.url, key(26), 50, None).unwrap();
    g.login(false).await.unwrap();
    assert!(g.send(request(&[7u8; 300], 1_000, &[[3; 32]]), || 1_000).await.is_ok(), "a first bundle: the connection stands");
    let n0 = m.calls(SEND_BUNDLE).len();
    let looks = Arc::new(AtomicU32::new(0));
    let l2 = looks.clone();
    let r = g.send(request(&[8u8; 300], 1_000, &[[3; 32]]), move || if l2.fetch_add(1, Relaxed) == 0 { 1_000 } else { 1_001 }).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(r.map_err(|e| e.code().to_string()), Err("slot_passed".to_string()));
    // (the call itself may have reached the endpoint, with nothing in it: that is no bundle)
    let with_a_bundle = m.calls(SEND_BUNDLE)[n0..].iter().filter(|s| !s.body.is_empty()).count();
    assert_eq!((with_a_bundle, g.stats.late.load(Relaxed), g.stats.sent.load(Relaxed), looks.load(Relaxed) >= 2), (0, 1, 1, true), "a bundle whose slot was over was written");
    // and the lane works on: the next bundle, in its slot, goes out
    assert!(g.send(request(&[9u8; 300], 1_001, &[[3; 32]]), || 1_001).await.is_ok());
    assert_eq!(m.calls(SEND_BUNDLE)[n0..].iter().filter(|s| !s.body.is_empty()).count(), 1);
}

#[test]
fn dip107_the_auth_key_file() {
    // REVIEW (point 10): a path under sniper-keys is refused unread; no error ever carries what the file holds
    let e = format!("{:#}", load_auth_key("/home/it/sniper-keys/program-payer.json").unwrap_err());
    assert!(e.contains("sniper-keys") && e.contains("refused unread"), "{e}");
    assert!(load_auth_key("/tmp/x/Sniper-Keys/a.json").is_err() && load_auth_key("~/sniper-keys/k.json").is_err());
    let dir = std::env::temp_dir().join(format!("dip107_key_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = |name: &str, text: &str| { let p = dir.join(name); std::fs::write(&p, text).unwrap(); p.display().to_string() };
    const SECRET: &str = "5Kb8kLf9zgWQnogidDA76MzPL6TsZZY36hWXMssSzNydYXYB9KF";
    // a key written as text, as a list of texts, as an object: the parser's own message would quote it
    for (name, text) in [("a.json", format!("\"{SECRET}\"")), ("b.json", format!("[\"{SECRET}\", 1]")), ("c.json", format!("{{\"secretKey\": \"{SECRET}\"}}")), ("d.json", SECRET.to_string())] {
        let p = f(name, &text);
        assert!(serde_json::from_str::<Vec<u8>>(&text).is_err());
        let e = format!("{:#} | {:?}", load_auth_key(&p).as_ref().unwrap_err(), load_auth_key(&p).unwrap_err());
        assert!(!e.contains(SECRET) && !e.contains(&SECRET[..12]) && e.contains("never shown"), "{name}: {e}");
    }
    // (what this guards against: serde's message for the first of them does quote the text)
    assert!(format!("{}", serde_json::from_str::<Vec<u8>>(&format!("\"{SECRET}\"")).unwrap_err()).contains(&SECRET[..12]));
    let k = key(24);
    let mut good: Vec<u8> = k.to_bytes().to_vec(); good.extend(k.verifying_key().to_bytes());
    assert!(load_auth_key(&f("short.json", &serde_json::to_string(&good[..63]).unwrap())).unwrap_err().to_string().contains("63 bytes"));
    let mut bad = good.clone(); bad[40] ^= 1;
    assert!(load_auth_key(&f("bad.json", &serde_json::to_string(&bad).unwrap())).unwrap_err().to_string().contains("does not match"));
    assert_eq!(load_auth_key(&f("good.json", &serde_json::to_string(&good).unwrap())).unwrap().to_bytes(), k.to_bytes());
    assert!(format!("{:#}", load_auth_key(&dir.join("none.json").display().to_string()).unwrap_err()).contains("NotFound"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dip107_no_two_copies_of_a_window_are_the_same_bytes() {
    // THE DRY HOUR FOUND IT: a window's tries in two neighbouring slots can share deadline, limit and blockhash; without the tips that tell
    // the normal tries apart their copies were the same transaction. The bump (place in the slot + 8 x slot mod 8) makes each its own
    let t = try_(12_345, Some(([0x55; 32], 1_000_000)));
    for fee in [2_200_000u64, 1_000_000, 7_950_000, MIN_FEE] {
        let mut seen = std::collections::HashSet::new();
        for slot in 485_566_544u64..485_566_552 {
            for i in 0..8u32 {
                let (ixs, cu, price) = twin_ixs(&t, &U, fee, bump_of(slot, i)).unwrap();
                assert!(seen.insert(ixs.iter().map(|x| x.data.clone()).collect::<Vec<_>>()), "slot {slot} place {i}: the same instructions as another copy");
                let paid = fee_of(cu, price);
                // the asked fee or a few lamports under it; only at GBX's minimum a few over (the price may not go under the minimum)
                if fee == MIN_FEE { assert!((MIN_FEE..=MIN_FEE + 8).contains(&paid) && price >= min_price(cu), "{paid}"); } else { assert!(paid <= fee && fee - paid <= 8, "{fee} {paid}"); }
            }
        }
        assert_eq!(seen.len(), 64);
    }
    assert_eq!((bump_of(0, 0), bump_of(7, 7), bump_of(8, 0), bump_of(9, 99)), (0, 63, 0, 15));
}

#[test]
fn dip107_the_caps_file_and_the_probe() {
    // THE CAPS FILE: written whole, read back the same, counted starts; a damaged or cut file is refused (then there is no live)
    let dir = std::env::temp_dir().join(format!("dip107_caps_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("run.jsonl.gbxcaps").display().to_string();
    let (c, ghosts) = Caps::start(&p).unwrap();
    assert_eq!((c.clone(), ghosts.len()), (Caps { starts: 1, ..Default::default() }, 0));
    let c2 = Caps { fills: 3, fees: 6_600_000, sent: 412, failed: 0, probes: 2, ..c };
    c2.save(&p).unwrap();
    assert_eq!((Caps::parse(&std::fs::read_to_string(&p).unwrap()).unwrap(), Caps::start(&p).unwrap().0), (c2.clone(), Caps { starts: 2, ..c2.clone() }));
    let t = c2.text();
    assert!(t.starts_with("gbxcaps 2\n") && t.contains("\nlast 0\n"));
    for bad in [t.replace("fills 3", "fills 4"), t[..t.len() - 9].to_string(), t.replace("gbxcaps 2", "sl1caps 1"), t.replace("gbxcaps 2", "gbxcaps 1"), String::new(), t.replace("probes 2\n", ""), t.replace("last 0\n", "")] { assert!(Caps::parse(&bad).is_err(), "{bad}"); }
    // the newest copy's slot is kept too
    let c3 = Caps { last: 485_566_544, ..c2.clone() };
    assert_eq!(Caps::parse(&c3.text()).unwrap(), c3);
    // (2nd review, 2) EVERY COPY THAT IS OUT is in the file with its fee. The engine started next counts those fees as PAID, gets the
    // copies back as ghosts, and writes the file without them
    let out = vec![OutCopy { sig: [0x81; 64], prio: 2_200_000, slot: 485_566_544, w: 81 }, OutCopy { sig: [0x82; 64], prio: 1_000_000, slot: 485_566_545, w: 82 }];
    let c4 = Caps { out: out.clone(), ..c3.clone() };
    let t4 = c4.text();
    assert!(t4.matches("\nout ").count() == 2 && Caps::parse(&t4).unwrap() == c4);
    // a changed line fails the check sum; a line of the wrong shape is refused even under a right check sum
    assert!(Caps::parse(&t4.replace(" 2200000 ", " 2200001 ")).is_err());
    let body = &t4[..t4.rfind("end ").unwrap()];
    let signed = |b: String| format!("{b}end {:016x}\n", fnv(&b));
    assert_eq!(Caps::parse(&signed(body.to_string())).unwrap(), c4);
    for bad in [body.replacen(" 81\n", "\n", 1), body.replacen("out ", "out !", 1), body.replacen(" 2200000 ", " x ", 1), format!("{body}out 11111111 1 2 3\n")] { assert!(Caps::parse(&signed(bad.clone())).is_err(), "{bad}"); }
    let p4 = dir.join("out.gbxcaps").display().to_string();
    c4.save(&p4).unwrap();
    let (c5, ghosts) = Caps::start(&p4).unwrap();
    assert_eq!((c5.fees, c5.starts, c5.out.len(), ghosts.clone(), Caps::parse(&std::fs::read_to_string(&p4).unwrap()).unwrap()), (c4.fees + 3_200_000, c4.starts + 1, 0, out, c5.clone()));
    // dip109: A SECOND AND A THIRD RESTART: nobody has answered for them yet: they come back again, and their fees are NOT counted again
    for n in 2..=3 { let (c6, g6) = Caps::start(&p4).unwrap(); assert_eq!((c6.fees, c6.starts, c6.out.len(), g6), (c4.fees + 3_200_000, c4.starts + n, 0, ghosts.clone()), "counted once"); }
    // ... with what that engine had out itself: its own fees once, the older ones not again; a copy the file knows no slot of (it was not registered yet)
    // takes the newest slot known THEN, for good (a later engine's newest slot is not it). The older ones stand in the file as "ghost" lines
    let new = OutCopy { sig: [0x83; 64], prio: 500_000, slot: 0, w: 83 };
    let c7 = Caps { out: vec![new.clone()], ghosts: ghosts.clone(), last: 485_567_000, ..c3.clone() };
    let t7 = c7.text();
    assert!(t7.matches("\nout ").count() == 1 && t7.matches("\nghost ").count() == 2 && t7.matches("\nend ").count() == 1 && Caps::parse(&t7).unwrap() == c7);
    let b7 = t7[..t7.rfind("end ").unwrap()].to_string();
    assert_eq!(Caps::parse(&signed(b7.clone())).unwrap(), c7);
    for bad in [b7.replacen("ghost ", "ghost !", 1), b7.replacen("ghost ", "ghosts ", 1), b7.replacen(" 81\n", "\n", 1)] { assert!(Caps::parse(&signed(bad.clone())).is_err(), "{bad}"); }
    c7.save(&p4).unwrap();
    let (c8, g8) = Caps::start(&p4).unwrap();
    assert_eq!((c8.fees, c8.out.len(), g8.iter().map(|o| (o.sig[0], o.slot, o.prio, o.w)).collect::<Vec<_>>()), (c3.fees + 500_000, 0, vec![(0x81, 485_566_544, 2_200_000, 81), (0x82, 485_566_545, 1_000_000, 82), (0x83, 485_567_000, 500_000, 83)]));
    Caps { last: 485_999_999, ..c8.clone() }.save(&p4).unwrap();
    assert_eq!(Caps::start(&p4).unwrap().1, g8);
    // without any of them the file is dip107's, letter for letter
    assert_eq!(c3.text(), signed(format!("gbxcaps 2\nstarts {}\nfills 3\nfees 6600000\nsent 412\nfailed 0\nprobes 2\nlast 485566544\n", c3.starts)));
    // THE RUN'S JOURNAL AS THE WITNESS (review 12): a caps record in it = the file was opened in this run
    let j = dir.join("run.jsonl").display().to_string();
    std::fs::write(&j, "{\"ev\":\"run_start\",\"t\":1}\n{\"ev\":\"gbx_request\",\"sent\":false}\n{\"ev\":\"presend_attempt\",\"note\":\"\\\"ev\\\":\\\"gbx_caps\\\" far inside a line is not a record\",\"pad\":\"".to_string() + &"x".repeat(200) + "\"}\n").unwrap();
    assert_eq!(journal_has_gbx(&j).unwrap(), false);
    std::fs::write(&j, format!("{{\"ev\":\"run_start\"}}\n{}\n{{\"ev\":\"gbx_caps\",\"fills\":0,\"start\":1}}\n{{\"ev\":\"x\"}}\n", "y".repeat(3_000_000))).unwrap();
    assert_eq!(journal_has_gbx(&j).unwrap(), true);
    assert!(journal_has_gbx(&dir.join("none.jsonl").display().to_string()).is_err());
    std::fs::write(&p, "fills 0\n").unwrap();
    assert!(Caps::start(&p).is_err());
    assert!(Caps::start(&dir.join("no/such/dir/x.gbxcaps").display().to_string()).is_err());
    // THE FILE'S WRITER (its own thread): of counts sent in a row the newest is in the file; a write that is waited for says so; a path
    // that cannot be written is told (flag, text) and answers false
    let p2 = dir.join("w.gbxcaps").display().to_string();
    let w = caps_writer(p2.clone()).unwrap();
    for f in 1..=50u64 { w.tx.send((Caps { fills: f, ..Default::default() }, None)).unwrap(); }
    let (a, b) = crossbeam_channel::bounded(1);
    w.tx.send((Caps { fills: 51, fees: 7, ..Default::default() }, Some(a))).unwrap();
    assert_eq!(b.recv_timeout(Duration::from_secs(3)), Ok(true));
    assert_eq!((Caps::parse(&std::fs::read_to_string(&p2).unwrap()).unwrap(), w.bad.0.load(Relaxed)), (Caps { fills: 51, fees: 7, ..Default::default() }, false));
    let w2 = caps_writer(dir.join("no/such/dir/x.gbxcaps").display().to_string()).unwrap();
    let (a, b) = crossbeam_channel::bounded(1);
    w2.tx.send((Caps::default(), Some(a))).unwrap();
    assert_eq!(b.recv_timeout(Duration::from_secs(3)), Ok(false));
    assert!(w2.bad.0.load(Relaxed) && w2.bad.1.lock().unwrap().as_ref().is_some_and(|e| e.contains("x.gbxcaps")));
    let _ = std::fs::remove_dir_all(&dir);
    // THE PROBE: two compute-budget instructions and the guard, nothing else; each probe its own bytes; the smallest fee GBX takes
    let v = probe_ixs(guard(), 0);
    assert!(probe_ok(&v) && v.len() == 3);
    assert_eq!((v[0].data.clone(), v[1].data.clone(), fee_of(100_000, 50_000)), (crate::build::cu_limit_ix(100_000).data, crate::build::cu_price_ix(50_000).data, MIN_FEE));
    assert!(probe_ixs(guard(), 3)[0].data != v[0].data && probe_ok(&probe_ixs(guard(), 3)) && probe_ixs(guard(), 99)[0].data == probe_ixs(guard(), 15)[0].data);
    for i in 0..5u32 { let l = 100_000 + i; assert!(l as u128 * min_price(l) as u128 >= 5_000_000_000 && fee_of(l, min_price(l)) <= MIN_FEE + 1); }
    // IT CANNOT BUY: no instruction of pump, of System or of a token program is in it, and nothing that has one passes as a probe
    assert!(!v.iter().any(|x| x.program == *crate::snipe::PUMP || x.program == *crate::pda::SYSTEM_PROGRAM || x.program == *crate::pda::TOKEN_2022 || x.program == *crate::pda::ATA_PROGRAM));
    assert!(crate::jitotip::can_tip(&v, &U).is_err() && twin_ixs(&v, &U, 5_000, 0).is_err());
    let lane = Some(([0x55; 32], 1_000_000u64));
    assert!(!probe_ok(&try_(12_345, lane)) && !probe_ok(&try_(u64::MAX, None)) && !probe_ok(&[]) && !probe_ok(&v[..2]));
    let mut x = v.clone(); x.push(crate::build::transfer_ix(U, U, 1)); assert!(!probe_ok(&x));
    let mut x = v.clone(); x[2] = try_(12_345, None)[5].clone(); assert!(!probe_ok(&x), "a pump buy in the guard's place");
    let mut x = v.clone(); x[2] = crate::build::transfer_ix(U, U, 1); assert!(!probe_ok(&x));
    // the list: the next connected slot, of any region or of one
    let b = Book::from_regioned(&ConnectedLeadersRegionedResponse::decode(REGIONED).unwrap(), 1_000);
    let (s, v1, r) = b.next(486_000_000, None).unwrap();
    assert!(s >= 486_000_000 && b.at(s) == Some((v1, r)) && (486_000_000..s).all(|x| b.at(x).is_none()));
    let (s2, _, r2) = b.next(486_000_000, Some("tyo")).unwrap();
    assert!(r2 == "tyo" && s2 >= s && b.next(u64::MAX, None).is_none() && b.next(0, Some("nyo")).is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip105_login_and_bundle_reach_the_mock_byte_for_byte() {
    let logins = Arc::new(AtomicU32::new(0));
    let m = mock::start(handler(600, logins.clone(), |_| uuid("bundle-1"))).await;
    let g = Gbx::new("gbx-test", &m.url, key(6), 5, Some(&key(1).verifying_key().to_bytes())).unwrap();
    assert!(g.may_call() && g.local);
    // no token yet: nothing is sent, nothing reaches the server
    let req = request(&[9u8; 700], 486_000_500, &[[0x22; 32]]);
    assert!(matches!(g.send(req.clone(), || 0).await, Err(GbxError::AuthStale)));
    assert!(m.calls(SEND_BUNDLE).is_empty() && g.cached_token(unix_ms()).is_none());
    // the Jito flow: challenge, the signed "<pubkey>-<challenge>", tokens
    assert_eq!(g.login(false).await.unwrap(), "challenge");
    assert_eq!((g.login(false).await.unwrap(), logins.load(Relaxed)), ("cached", 1));
    assert_eq!((m.calls(AUTH_CHALLENGE).len(), m.calls(AUTH_TOKENS).len(), g.cached_token(unix_ms())), (1, 1, Some("access-1".to_string())));
    assert!(g.token_left_s(unix_ms()).is_some_and(|s| (590..=600).contains(&s)));
    // the bundle: the server got exactly the request's bytes, with the token as a Bearer header
    assert_eq!(g.send(req.clone(), || 0).await.unwrap(), "bundle-1");
    let c = m.calls(SEND_BUNDLE);
    assert_eq!((c.len(), c[0].body.clone(), c[0].bearer.as_deref()), (1, encode(&req), Some("access-1")));
    assert_eq!(digest(&c[0].body), digest(&encode(&req)));
    let b = SendBundleRequest::decode(&c[0].body[..]).unwrap().bundle.unwrap();
    assert_eq!((b.packets.len(), b.packets[0].data.len(), b.slot, b.target_accounts), (1, 700, Some(486_000_500), vec![vec![0x22u8; 32]]));
    assert_eq!((g.stats.sent.load(Relaxed), g.stats.ok.load(Relaxed)), (1, 1));
    // the keyless queries: the region the endpoint says, the list
    assert_eq!((g.region().as_str(), g.regions().await.unwrap().available_regions.len(), g.region().as_str()), ("127", 5, "ams"));
    let book = g.leaders().await.unwrap();
    assert_eq!((book.validators.len(), book.n_slots()), (18, 36_124));
    assert!(m.calls(GET_REGIONS)[0].bearer.is_none() && m.calls(GET_LEADERS_REGIONED)[0].bearer.is_none() && book.fresh(unix_ms(), 5_000));
    // a key the server does not take: the login fails, the old token stays, nothing panics
    let bad = mock::start(Arc::new(|s: &Seen| if s.path == AUTH_CHALLENGE { Reply::err(7, "not registered") } else { Reply::err(12, "") })).await;
    let g2 = Gbx::new("gbx-bad", &bad.url, key(7), 5, None).unwrap();
    let e = format!("{:#}", g2.login(true).await.unwrap_err());
    assert!(e.contains("PermissionDenied") && g2.cached_token(unix_ms()).is_none(), "{e}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip105_what_the_endpoint_answers() {
    let n = Arc::new(AtomicU32::new(0));
    let n2 = n.clone();
    // one answer after the other: over the rate, token not taken, a bad bundle, the endpoint down, then fine
    let m = mock::start(handler(600, Default::default(), move |_| match n2.fetch_add(1, Relaxed) {
        0 => Reply::err(8, "rate limit: 5 rps"), 1 => Reply::err(16, "token expired"), 2 => Reply::err(3, "bundle must contain at most 10 transactions"), 3 => Reply::err(14, "builder down"), _ => uuid("ok-5") })).await;
    let g = Gbx::new("gbx-test", &m.url, key(8), 5, None).unwrap();
    g.login(false).await.unwrap();
    let req = request(&[1u8; 100], 77, &[[3; 32]]);
    let mut got = Vec::new();
    for _ in 0..5 { got.push(match g.send(req.clone(), || 0).await { Ok(u) => u, Err(e) => { assert!(!e.to_string().is_empty()); e.code().to_string() } }); }
    assert_eq!(got, ["rate_limited", "unauthorised", "refused", "no_answer", "ok-5"]);
    let s = &g.stats;
    assert_eq!((s.sent.load(Relaxed), s.ok.load(Relaxed), s.rate_limited.load(Relaxed), s.refused.load(Relaxed), s.no_answer.load(Relaxed)), (5, 1, 1, 2, 1));
    assert_eq!(g.stats_json()["sent"], 5);
    // an endpoint that is not there at all: an error, never a panic, in bounded time
    let dead = Gbx::new("gbx-dead", "http://127.0.0.1:9", key(8), 5, None).unwrap();
    *dead.cached.lock().unwrap() = Some(CachedToken { value: "t".into(), exp_ms: unix_ms() + 600_000, issued_ms: unix_ms() });
    let t = std::time::Instant::now();
    assert!(matches!(dead.send(req.clone(), || 0).await, Err(GbxError::Other(_))) && t.elapsed() < Duration::from_secs(4));
    // an expired token is not used (5 s of life are the least)
    *g.cached.lock().unwrap() = Some(CachedToken { value: "old".into(), exp_ms: unix_ms() + 4_000, issued_ms: unix_ms() - 600_000 });
    assert!(matches!(g.send(req, || 0).await, Err(GbxError::AuthStale)) && m.calls(SEND_BUNDLE).len() == 5);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip105_a_slow_endpoint_costs_the_caller_nothing() {
    // the endpoint answers after 4 s. The caller hands the bundle to the runtime and goes on at once; the call itself gives up after about 2 s
    let m = mock::start(handler(600, Default::default(), |_| uuid("late").after(Duration::from_secs(4)))).await;
    let g = Gbx::new("gbx-slow", &m.url, key(9), 5, None).unwrap();
    g.login(false).await.unwrap();
    let h = tokio::runtime::Handle::current();
    let (g2, t0) = (g.clone(), std::time::Instant::now());
    let mut worst = Duration::ZERO;
    let mut tasks = Vec::new();
    for i in 0..20u64 {
        let t = std::time::Instant::now();
        let (g3, req) = (g2.clone(), request(&[i as u8; 900], 1_000 + i, &[[4; 32]]));
        tasks.push(h.spawn(async move { g3.send(req, || 0).await }));
        worst = worst.max(t.elapsed());
    }
    // 20 bundles handed over in well under a millisecond each, while not one answer has come
    assert!(worst < Duration::from_millis(2) && t0.elapsed() < Duration::from_millis(20), "{worst:?} {:?}", t0.elapsed());
    assert_eq!(m.wait_calls(SEND_BUNDLE, 20, 1_500).await.len(), 20);
    for t in tasks { assert!(matches!(t.await.unwrap(), Err(GbxError::Other(_)))); }
    let el = t0.elapsed();
    assert!(el > Duration::from_millis(1_900) && el < Duration::from_millis(3_500), "{el:?}");
    assert_eq!((g.stats.sent.load(Relaxed), g.stats.no_answer.load(Relaxed), g.stats.ok.load(Relaxed)), (20, 20, 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip105_the_token_is_kept_fresh_off_the_hot_path() {
    // tokens that live 12 s: the keeper renews at half their life; the reader always finds one and never waits
    let logins = Arc::new(AtomicU32::new(0));
    let m = mock::start(handler(12, logins.clone(), |_| uuid("u"))).await;
    let g = Gbx::new("gbx-keep", &m.url, key(10), 5, None).unwrap();
    let (stop, on) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let notes: Arc<Mutex<Vec<(bool, String)>>> = Default::default();
    let (on2, n2) = (on.clone(), notes.clone());
    let k = tokio::spawn(g.clone().keep_token(stop.clone(), move || on2.load(Relaxed), move |ok, how| n2.lock().unwrap().push((ok, how))));
    // while the part is off the keeper asks for nothing
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!((logins.load(Relaxed), g.cached_token(unix_ms())), (0, None));
    on.store(true, Relaxed);
    let t = std::time::Instant::now();
    while g.cached_token(unix_ms()).is_none() && t.elapsed() < Duration::from_secs(3) { tokio::time::sleep(Duration::from_millis(20)).await; }
    assert_eq!(g.cached_token(unix_ms()), Some("access-1".to_string()));
    // the life is 12 s, the token is usable for 7 of them (5 s are kept back): the keeper renews at 6 s, so the reader never finds none
    let mut gaps = 0;
    let mut worst = Duration::ZERO;
    while t.elapsed() < Duration::from_millis(9_500) {
        let r = std::time::Instant::now();
        if g.cached_token(unix_ms()).is_none() { gaps += 1; }
        worst = worst.max(r.elapsed());
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    stop.store(true, Relaxed);
    k.await.unwrap();
    assert!(logins.load(Relaxed) >= 2 && gaps == 0 && worst < Duration::from_millis(2), "{} logins, {gaps} gaps, {worst:?}", logins.load(Relaxed));
    assert_eq!(g.cached_token(unix_ms()), Some(format!("access-{}", logins.load(Relaxed))));
    assert!(notes.lock().unwrap().iter().all(|n| n.0) && g.stats.login_errors.load(Relaxed) == 0);
}
