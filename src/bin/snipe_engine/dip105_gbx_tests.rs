// =====================================================================================================================
// dip105 engine tests: GBX (ps105_gbx.rs; the client's, the request's, the list's and the rate limit's own tests: src/send/gbx_tests.rs)
//  * THE SENDER THREAD (dry): no key = nothing; log = the copy of a connected slot's first try is built and recorded and NEVER sent, the
//    normal tries are the same transactions as without the part; the request's bytes decoded: the slot, the curve, one transaction signed by
//    us with the GBX price, no tip, the same buy; a slot that is not on the list, a list too old, another leader, no fee, the fee cap, the
//    rate of a lane, the leader's region first, the plan's "gbx_fee"
//  * THE KEYS: ranges, unknown keys, absent = nothing; "live" is REFUSED by this build and runs as log; a gbx-bundle path in a route is refused
//  * THE LIVE BRANCH against a mock endpoint on this machine (opened for the test only): the try is registered before its bytes leave, the
//    endpoint gets exactly the recorded bytes with the token, and a slow endpoint does not slow the sender
//  * THE GOLDEN: no key and "off" = dip63's digest byte for byte; "log" = the same once the part's own records and lines are cut
//  * "sp1_max_tries": the limit of 20 tries a slot lifted by the key, and never without it
// =====================================================================================================================
use super::*;
use super::super::dip65_tests::{golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use super::super::ps94_sp1::dip94_sp1_tests::{at, book, cfg_of, names, put as put94, state, Th};
use super::super::ps94_sp1::{self as p94, Ab};
use arbx::sendplan as sp;
use ed25519_dalek::SigningKey;
use prost::Message;

#[path = "../../send/gbx_mock.rs"]
mod mock;
use mock::{Reply, Seen};

/// the part's switch for the live branch is one for the whole test binary: its tests run one after the other
static ONE: Mutex<()> = Mutex::new(());
fn lane(name: &str, url: &str, region: &str, per_sec: u32, kb: u8) -> Lane {
    let g = gbx::Gbx::new(name, url, SigningKey::from_bytes(&[kb; 32]), per_sec, Some(&SigningKey::from_bytes(&[0x63; 32]).verifying_key().to_bytes())).unwrap();
    g.set_region(region);
    Lane { name: name.into(), gbx: g }
}
/// the connected list: each (slot, region), led by the test book's own leader of that slot ("L<slot - base>") or by `other`
fn list(sh: &Shared, base: u64, slots: &[(u64, &str)], fetched_ms: i64, other: Option<&str>) {
    let mut r = gbx::ConnectedLeadersRegionedResponse::default();
    for (s, rg) in slots {
        let v = other.map_or(format!("L{}", s - base), str::to_string);
        r.connected_validators.entry(rg.to_string()).or_default().connected_validators.entry(v).or_default().slots.push(*s);
    }
    sh.f47.gbx.book.set(gbx::Book::from_regioned(&r, fetched_ms));
}
fn reqs(th: &Th) -> Vec<serde_json::Value> { th.recs.iter().filter(|r| r["ev"] == "gbx_request").cloned().collect() }
fn skips(sh: &Shared, i: usize) -> u64 { sh.f47.gbx.skips[i].load(Ordering::Relaxed) }
/// what a try IS, without its times: the signature stands for every byte of the transaction
fn what(r: &serde_json::Value) -> serde_json::Value {
    let mut o = r.as_object().unwrap().clone();
    for k in ["t", "build_us", "write_us", "bh_age_ms", "tag", "sp1", "rec"] { o.remove(k); }
    o.into()
}
fn keys(p: &mut PsLive, j: &str) { p.gbx_apply(ctl_parse(j.as_bytes()), "t"); }
/// the mock endpoint: any key whose challenge is signed right gets a token; SendBundle answers `send`
fn handler(send: impl Fn(&Seen) -> Reply + Send + Sync + 'static) -> mock::Handler {
    use arbx::send::jito;
    Arc::new(move |s: &Seen| match s.path.as_str() {
        gbx::AUTH_CHALLENGE => Reply::ok(jito::GenerateAuthChallengeResponse { challenge: "c-9".into() }.encode_to_vec()),
        gbx::AUTH_TOKENS => {
            let exp = Some(jito::Timestamp { seconds: (arbx::feeds::clock::now_ns() / 1_000_000_000) as i64 + 600, nanos: 0 });
            Reply::ok(jito::GenerateAuthTokensResponse { access_token: Some(jito::Token { value: "access-1".into(), expires_at_utc: exp.clone() }), refresh_token: Some(jito::Token { value: "r".into(), expires_at_utc: exp.clone() }) }.encode_to_vec())
        }
        gbx::SEND_BUNDLE => send(s),
        _ => Reply::err(12, "unimplemented"),
    })
}

/// one window alone in `slot` until it made `n` normal tries -> (those tries, the GBX copies made meanwhile). The records before it are dropped
/// (the harness counts a window's tries over all it has)
fn go(th: &mut Th, all: &mut Vec<serde_json::Value>, id: u64, arm: u8, slot: u64, n: usize) -> (Vec<serde_json::Value>, Vec<serde_json::Value>) {
    th.recs.clear();
    let a = th.alone(id, arm, slot, true, n);
    let g = reqs(th);
    all.extend(g.iter().cloned());
    (a, g)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip105_gbx_the_copy_is_built_recorded_and_never_sent() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    const Z: u64 = 9_100_000;
    book(Z);
    let mut all: Vec<serde_json::Value> = Vec::new();
    // ---- the engine without the part: a window's first six tries in a Jito leader's slot (a sender of its own: the lanes' tip accounts take turns
    // from the start, so the same window in a fresh sender gives the same bytes)
    let mut th0 = Th::new(cfg_of(&[]), [None; 3]).await;
    let (a0, g) = go(&mut th0, &mut all, 11, 0, at(Z, 2, 10), 6);
    assert!(g.is_empty());
    th0.end();
    let mut th = Th::new(cfg_of(&[]), [None; 3]).await;
    let sh = th.sh();
    // two lanes: one auth key in Frankfurt, another in Amsterdam, 5 a second each. Their endpoint is a closed port of this machine
    assert!(sh.f47.gbx.lanes.set(vec![lane("gbx-fra", "http://127.0.0.1:9", "fra", 5, 0xA1), lane("gbx-ams", "http://127.0.0.1:9", "ams", 5, 0xA2)]).is_ok());
    th.p.bh90.gbx.helpers = true;                                              // (no helper task here: the list is put there by hand)
    *sh.f47.gbx.tap.lock().unwrap() = Some(Vec::new());
    // slots of Jito leaders on the list (Frankfurt, Amsterdam), one that is not on it, and a BAM leader's on it
    let (s_fra, s_ams, s_off, s_bam) = (at(Z, 2, 10), at(Z, 2, 20), at(Z, 2, 30), at(Z, 0, 10));
    let on_list = |sh: &Shared, age_ms: i64| list(sh, Z, &[(s_fra, "fra"), (s_ams, "ams"), (s_bam, "fra"), (at(Z, 2, 40), "fra"), (at(Z, 2, 50), "fra"), (at(Z, 2, 60), "fra"), (at(Z, 2, 70), "fra"), (at(Z, 2, 80), "fra"), (at(Z, 2, 81), "fra"),
        (at(Z, 2, 82), "fra"), (at(Z, 2, 84), "fra"), (at(Z, 2, 85), "fra"), (at(Z, 2, 86), "lon"), (at(Z, 2, 87), "lon")], unix_ms() - age_ms, None);
    on_list(&sh, 0);
    let n0 = arbx::netcount::total();
    let why = |sh: &Shared| format!("not made: {}", sh.f47.gbx.skips_json());

    // ---- no key: nothing, although the list and the lanes are there
    let (_, g) = go(&mut th, &mut all, 10, 0, s_off, 3);
    assert!(g.is_empty() && !Snd105::on(&sh) && !th.p.bh90.gbx.used && sh.f47.gbx.seen.load(Ordering::Relaxed) == 0);
    // (a fresh sender for the comparison with `a0`)
    th.end();
    let mut th = Th::new(cfg_of(&[]), [None; 3]).await;
    let sh = th.sh();
    assert!(sh.f47.gbx.lanes.set(vec![lane("gbx-fra", "http://127.0.0.1:9", "fra", 5, 0xA1), lane("gbx-ams", "http://127.0.0.1:9", "ams", 5, 0xA2)]).is_ok());
    th.p.bh90.gbx.helpers = true;
    *sh.f47.gbx.tap.lock().unwrap() = Some(Vec::new());
    on_list(&sh, 0);

    // ---- log with a fee: ONE copy for the window in the slot (the first try's), and the normal tries are the same transactions, byte for byte
    keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000}"#);
    assert!(Snd105::on(&sh) && th.p.bh90.gbx.used && th.p.bh90.gbx.eff.0 == M3::Log);
    let (a1, g) = go(&mut th, &mut all, 11, 0, s_fra, 6);
    assert_eq!(a0.iter().map(what).collect::<Vec<_>>(), a1.iter().map(what).collect::<Vec<_>>(), "the normal tries do not move");
    assert_eq!(g.len(), 1, "{g:?} {}", why(&sh));
    let r = &g[0];
    assert_eq!((r["w"].as_u64(), r["i"].as_u64(), r["slot"].as_u64(), r["leader"].as_str(), r["region"].as_str(), r["lane"].as_str()), (Some(11), Some(0), Some(s_fra), Some("L210"), Some("fra"), Some("gbx-fra")));
    assert_eq!((r["fee"].as_u64(), r["fee_asked"].as_u64(), r["cu"].as_u64(), r["cu_price"].as_u64(), r["mode"].as_str(), r["sent"].as_bool(), r["why_not_sent"].as_str()), (Some(2_200_000), Some(2_200_000), Some(110_000), Some(20_000_000), Some("log"), Some(false), Some("log")));
    assert_eq!((&r["twin_of"], r["n"].as_u64(), r.get("fee_cut")), (&a1[0]["sig"], a1[0]["n"].as_u64(), None));
    assert_ne!(r["sig"], a1[0]["sig"]);
    // THE REQUEST'S BYTES: the bundle for this slot, watching the coin's curve, with one transaction
    let tap = sh.f47.gbx.tap.lock().unwrap().clone().unwrap();
    assert_eq!((tap.len(), tap[0].len() as u64, gbx::digest(&tap[0])), (1, r["req_bytes"].as_u64().unwrap(), r["req_sha256"].as_str().unwrap().to_string()));
    let b = gbx::SendBundleRequest::decode(&tap[0][..]).unwrap().bundle.unwrap();
    let mint: Pk = [12; 32];
    let curve = snipe_build::launch_from_target(mint, [0xC1; 32]).bonding_curve;
    assert_eq!((b.slot, b.target_accounts.clone(), b.packets.len(), b.dropping_indices.len(), b.target_bundle_id.is_none()), (Some(s_fra), vec![curve.to_vec()], 1, 0, true));
    assert_eq!(r["target"][0].as_str().unwrap(), b58(&curve));
    // the transaction: signed by our wallet (every byte), the GBX price, NO transfer at all (no lane tip), the same buy as the normal try
    let raw = &b.packets[0].data;
    assert_eq!((raw.len() as u64, raw[0]), (r["bytes"].as_u64().unwrap(), 1));
    assert!(raw.len() < a1[0]["bytes"].as_u64().unwrap() as usize && raw.len() <= 1232);
    let vk = SigningKey::from_bytes(&[0x63; 32]).verifying_key();
    assert!(vk.verify_strict(&raw[65..], &ed25519_dalek::Signature::from_slice(&raw[1..65]).unwrap()).is_ok());
    let (tx, used) = arbx::tx::parse_wire(raw).unwrap();
    assert_eq!((used, bs58::encode(&tx.sig).into_string(), tx.cu_price_micro), (raw.len(), r["sig"].as_str().unwrap().to_string(), Some(20_000_000)));
    assert!(!tx.ixs.iter().any(|ix| tx.keys[ix.program as usize] == [0u8; 32] && ix.data.len() == 12 && ix.data[..4] == [2, 0, 0, 0]), "a transfer on a GBX try");
    let buy = tx.ixs.iter().find(|ix| tx.keys[ix.program as usize] == *arbx::snipe::PUMP).unwrap();
    assert_eq!((u64::from_le_bytes(buy.data[8..16].try_into().unwrap()), u64::from_le_bytes(buy.data[16..24].try_into().unwrap())), (490_000_000, a1[0]["min_out"].as_u64().unwrap()));
    assert_eq!(tx.ixs.iter().filter(|ix| tx.keys[ix.program as usize] == *arbx::snipe::PUMP).count(), 1);

    // ---- a slot that is not on the list: nothing, and nothing counted
    let before = (sh.f47.gbx.seen.load(Ordering::Relaxed), sh.f47.gbx.built.load(Ordering::Relaxed), why(&sh));
    let (_, g) = go(&mut th, &mut all, 12, 0, s_off, 5);
    assert_eq!((g.len(), sh.f47.gbx.seen.load(Ordering::Relaxed), sh.f47.gbx.built.load(Ordering::Relaxed), why(&sh)), (0, before.0, before.1, before.2));
    // ---- an Amsterdam validator's slot: the Amsterdam lane. A RE-ARM window's try likewise
    let (_, g) = go(&mut th, &mut all, 13, 1, s_ams, 4);
    assert_eq!(g.iter().map(|r| (r["w"].as_u64(), r["region"].as_str(), r["lane"].as_str(), r["leader"].as_str())).collect::<Vec<_>>(), [(Some(13), Some("ams"), Some("gbx-ams"), Some("L220"))], "{}", why(&sh));
    // ---- a BAM leader on the list: the normal try keeps its 50,000, the copy has the GBX price
    let (a, g) = go(&mut th, &mut all, 14, 0, s_bam, 4);
    assert_eq!((a[0]["cu_price"].as_u64(), g[0]["cu_price"].as_u64(), g[0]["w"].as_u64(), &g[0]["twin_of"], g.len()), (Some(50_000), Some(20_000_000), Some(14), &a[0]["sig"], 1));

    // ---- three a slot: the slot's first three tries, each its own bytes (one micro-lamport step apart; the fee the same to the lamport)
    keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000, "gbx_tries": 3}"#);
    let (a, g) = go(&mut th, &mut all, 15, 0, at(Z, 2, 40), 8);
    assert_eq!(g.len(), 3, "{g:?} {}", why(&sh));
    assert_eq!(g.iter().map(|r| (r["i"].as_u64().unwrap(), r["cu_price"].as_u64().unwrap(), r["twin_of"].clone())).collect::<Vec<_>>(), (0..3u64).map(|i| (i, 20_000_000 - i, a[i as usize]["sig"].clone())).collect::<Vec<_>>());
    assert_eq!(g.iter().map(|r| r["sig"].as_str().unwrap()).collect::<std::collections::HashSet<_>>().len(), 3);
    assert!(g.iter().all(|r| r["lane"] == "gbx-fra"));

    // ---- the fee is cut to the cap (2,500,000 without the key); a higher cap by its key
    keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 9000000}"#);
    let (_, g) = go(&mut th, &mut all, 16, 0, at(Z, 2, 50), 3);
    assert_eq!((g[0]["fee"].as_u64(), g[0]["fee_asked"].as_u64(), g[0]["fee_cut"].as_bool(), g[0]["cu_price"].as_u64()), (Some(2_500_000), Some(9_000_000), Some(true), Some(22_727_272)));
    keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 9000000, "gbx_fee_cap": 9500000}"#);
    let (_, g) = go(&mut th, &mut all, 17, 0, at(Z, 2, 60), 3);
    assert_eq!((g[0]["fee"].as_u64(), g[0].get("fee_cut")), (Some(9_000_000), None));

    // ---- no fee by key and no plan: no copy (counted)
    keys(&mut th.p, r#"{"gbx": "log"}"#);
    let k = skips(&sh, S_NOFEE);
    let (_, g) = go(&mut th, &mut all, 18, 0, at(Z, 2, 70), 3);
    assert!(g.is_empty() && skips(&sh, S_NOFEE) > k);
    // ---- THE SEND PLAN'S FEE: the plan sends the slot and its cell names "gbx_fee": the slot's copies take its steps in turn (over the key's)
    let pl_ = sp::parse(br#"{"name": "g", "arms": {"t2": {"jito": {"tries": 13, "prices": [{"cu_price": 1000, "n": 13}], "gbx_fee": [1800000, 7950000]}}}}"#, &p94::arms(), &names()).unwrap();
    put94(&sh, Some(state(true, Ab::Off, &pl_, None)));
    keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 5000, "gbx_tries": 3, "gbx_fee_cap": 10000000}"#);
    let (_, g) = go(&mut th, &mut all, 19, 0, at(Z, 2, 80), 13);
    assert_eq!(g.iter().map(|r| (r["fee_asked"].as_u64().unwrap(), r["cu_price"].as_u64().unwrap())).collect::<Vec<_>>(), [(1_800_000, 16_363_636), (7_950_000, 72_272_726), (1_800_000, 16_363_634)], "{}", why(&sh));
    // (a window the plan does not send, here a RE-ARM one: the key's fee)
    let (_, g) = go(&mut th, &mut all, 20, 1, at(Z, 2, 81), 3);
    assert_eq!(g[0]["fee_asked"].as_u64(), Some(5_000));
    put94(&sh, None);

    // ---- A LIST TOO OLD IS NO LIST (180 s without the key); the leader our schedule names must be the list's validator
    keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000}"#);
    on_list(&sh, 181_000);
    let k = skips(&sh, S_STALE);
    let (_, g) = go(&mut th, &mut all, 21, 0, at(Z, 2, 82), 3);
    assert!(g.is_empty() && skips(&sh, S_STALE) > k, "{}", why(&sh));
    keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000, "gbx_max_age_s": 600}"#);
    let (_, g) = go(&mut th, &mut all, 21, 0, at(Z, 2, 82), 3);
    assert_eq!((g.len(), g[0]["list_age_ms"].as_i64().is_some_and(|a| (181_000..195_000).contains(&a))), (1, true));
    list(&sh, Z, &[(at(Z, 2, 83), "fra")], unix_ms(), Some("SomebodyElse1111111111111111111111111111111"));
    let k = skips(&sh, S_LEADER);
    let (_, g) = go(&mut th, &mut all, 22, 0, at(Z, 2, 83), 3);
    assert!(g.is_empty() && skips(&sh, S_LEADER) > k);

    // ---- THE RATE: 5 a second for a key in a region. Eight copies wanted in one slot, the Amsterdam lane not allowed to help: five are made
    keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000, "gbx_tries": 8, "gbx_cross": "off"}"#);
    on_list(&sh, 0);
    std::thread::sleep(Duration::from_millis(1_050));
    let k = skips(&sh, S_RATE);
    let (_, g) = go(&mut th, &mut all, 23, 0, at(Z, 2, 84), 9);
    assert!(g.len() == 5 && g.iter().all(|r| r["lane"] == "gbx-fra") && skips(&sh, S_RATE) >= k + 3, "{} {}", g.len(), why(&sh));
    // with the other region's lane allowed: the Frankfurt lane first, then the Amsterdam one carries the rest
    keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000, "gbx_tries": 8}"#);
    std::thread::sleep(Duration::from_millis(1_050));
    let (_, g) = go(&mut th, &mut all, 24, 0, at(Z, 2, 85), 9);
    let l: Vec<&str> = g.iter().map(|r| r["lane"].as_str().unwrap()).collect();
    assert_eq!((l.len(), l.iter().filter(|l| **l == "gbx-fra").count(), l[..5].iter().all(|l| *l == "gbx-fra")), (8, 5, true), "{l:?} {}", why(&sh));
    // a region without a lane of its own (London): another region's lane, or none with "gbx_cross": "off"
    std::thread::sleep(Duration::from_millis(1_050));
    keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000}"#);
    let (_, g) = go(&mut th, &mut all, 25, 0, at(Z, 2, 86), 2);
    assert_eq!(g.iter().map(|r| (r["region"].as_str(), r["w"].as_u64(), r["lane"].as_str())).collect::<Vec<_>>(), [(Some("lon"), Some(25), Some("gbx-fra"))], "{}", why(&sh));
    keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000, "gbx_cross": "off"}"#);
    let k = skips(&sh, S_NOLANE);
    let (_, g) = go(&mut th, &mut all, 26, 0, at(Z, 2, 87), 2);
    assert!(g.is_empty() && skips(&sh, S_NOLANE) > k);

    // ---- off again: nothing
    keys(&mut th.p, r#"{"gbx": "off", "gbx_fee": 2200000}"#);
    let (_, g) = go(&mut th, &mut all, 27, 0, s_fra, 3);
    assert!(g.is_empty() && !Snd105::on(&sh));
    // NOTHING WAS SENT, NOBODY WAS ASKED: no login, no bundle, not one network call of the client; nothing registered (Th::end checks the tries)
    for l in sh.f47.gbx.lanes() { let s = &l.gbx.stats; assert_eq!(s.sent.load(Ordering::Relaxed) + s.logins.load(Ordering::Relaxed) + s.login_errors.load(Ordering::Relaxed), 0); assert!(l.gbx.token_left_s(unix_ms()).is_none()); }
    assert_eq!((arbx::netcount::total(), sh.f47.gbx.sent.load(Ordering::Relaxed), sh.f47.gbx.built.load(Ordering::Relaxed) as usize), (n0, 0, all.len()));
    assert!(sh.f47.gbx.ev_rx.try_recv().is_err());
    // every copy's work on the sender's thread, as the records measured it
    let mut us: Vec<f64> = all.iter().map(|r| r["build_us"].as_f64().unwrap()).collect();
    us.sort_by(|a, b| a.partial_cmp(b).unwrap());
    eprintln!("dip105: {} GBX copies built; the sender's work for one (list, shape, lane, compile, sign, encode, sha256): median {:.0} us, worst {:.0} us; {}", us.len(), us[us.len() / 2], us[us.len() - 1], why(&sh));
    assert!(us[us.len() / 2] < 2_000.0);
    th.end();
}

#[test]
fn dip105_gbx_keys_and_live_is_refused() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    assert!(!gbx::RELEASED && !released());
    // the parser: ranges, words, unknown names
    let errs = |j: &str| ctl_parse(j.as_bytes()).unwrap().errs.iter().map(|e| e.0.clone()).collect::<Vec<_>>();
    assert!(errs(r#"{"gbx": "log", "gbx_fee": 5000, "gbx_fee_cap": 10000000, "gbx_tries": 8, "gbx_max_age_s": 10, "gbx_refresh_s": 600, "gbx_cross": "off"}"#).is_empty());
    assert_eq!(errs(r#"{"gbx": "on", "gbx_fee": 4999, "gbx_fee_cap": 10000001, "gbx_tries": 9, "gbx_max_age_s": 9, "gbx_refresh_s": 19, "gbx_cross": true}"#), KEYS);
    assert_eq!(errs(r#"{"gbx_fees": 5000, "gbx_lane": "x", "gbxx": 1, "sp1": "log"}"#), ["gbx_fees", "gbx_lane"]);
    assert!(ctl_parse(b"[1]").is_err() && !ctl_parse(br#"{"sp1": "live", "x": {"gbx": 1}}"#).unwrap().any);
    let (mut p, _a, orx) = PsLive::for_test(cfg_of(&[]), [0x5A; 32]);
    let _ = orx.try_iter().count();                                            // (the start's own records)
    let out = |p: &mut PsLive, j: &str| -> (Vec<serde_json::Value>, Vec<String>) {
        keys(p, j);
        let (mut r, mut l) = (Vec::new(), Vec::new());
        for o in orx.try_iter() { match o { pslive::Out::Rec(v) => r.push(v), pslive::Out::Line(x) => l.push(x) } }
        (r, l)
    };
    // no key of the part, or "off" with every other key: nothing at all
    for j in [r#"{"sp1": "log", "whale": "log"}"#, r#"{"gbx": "off", "gbx_fee": 2200000, "gbx_tries": 3}"#] {
        let (r, l) = out(&mut p, j);
        assert!(r.is_empty() && l.is_empty() && !p.bh90.gbx.used && p.sh.f47.gbx.mode.load(Ordering::Relaxed) == 0, "{r:?} {l:?}");
    }
    // log: the mode line and record; no lane was built in this test: said, and nothing can be made
    let (r, l) = out(&mut p, r#"{"gbx": "log", "gbx_fee": 2200000}"#);
    assert!(p.bh90.gbx.used && p.bh90.gbx.eff.0 == M3::Log && p.sh.f47.gbx.mode.load(Ordering::Relaxed) == 1);
    assert!(l.iter().any(|x| x.contains("GBX has no lane")) && l.iter().any(|x| x.contains("GBX LOG: every GBX try is built and recorded, NEVER sent")), "{l:?}");
    let m = r.iter().find(|x| x["ok"] == true).unwrap();
    assert_eq!((m["ev"].as_str(), m["dip105"]["gbx"].as_str(), m["dip105"]["released"].as_bool(), m["dip105"]["gbx_fee"].as_u64(), m["dip105"]["gbx_fee_cap"].as_u64(), m["dip105"]["gbx_tries"].as_u64()),
        (Some("presend_live_ledger_mode"), Some("log"), Some(false), Some(2_200_000), Some(2_500_000), Some(1)));
    // "LIVE" IS REFUSED BY THIS BUILD: said aloud, recorded, and the part stays at log: the sender's switch never reads live
    let (r, l) = out(&mut p, r#"{"gbx": "live", "gbx_fee": 2200000}"#);
    assert!(l.iter().any(|x| x.contains("\"live\" is REFUSED BY THIS BUILD")), "{l:?}");
    assert!(r.iter().any(|x| x["ok"] == false && x["err"] == "not released" && x["kept"] == "log" && x["dip105"] == true));
    assert_eq!((p.bh90.gbx.eff.0, p.bh90.gbx.k.mode, p.sh.f47.gbx.mode.load(Ordering::Relaxed), p.bh90.gbx.refused_live), (M3::Log, M3::Live, 1, true));
    // the same file read again: not said again; a first "live" of a run (no log before it) is refused the same way
    let (r, l) = out(&mut p, r#"{"gbx": "live", "gbx_fee": 2200000}"#);
    assert!(r.is_empty() && l.is_empty() && p.sh.f47.gbx.mode.load(Ordering::Relaxed) == 1);
    let (mut p2, _a2, orx2) = PsLive::for_test(cfg_of(&[]), [0x5A; 32]);
    let _ = orx2.try_iter().count();
    keys(&mut p2, r#"{"gbx": "live"}"#);
    assert!(p2.sh.f47.gbx.mode.load(Ordering::Relaxed) == 1 && orx2.try_iter().any(|o| matches!(o, pslive::Out::Line(l) if l.contains("REFUSED BY THIS BUILD"))));
    // the status says it every minute
    let (j, line) = p.gbx_status();
    assert_eq!((j["mode"].as_str(), j["asked"].as_str(), j["released"].as_bool(), j["built"].as_u64(), j["sent"].as_u64(), j["list"]["fresh"].as_bool()), (Some("log"), Some("live"), Some(false), Some(0), Some(0), Some(false)));
    assert!(line.starts_with("GBX status: LOG (live REFUSED by this build)") && line.contains("list none yet"), "{line}");
    // a bad value: refused aloud, the old value stays; a misspelled key is said
    let (r, l) = out(&mut p, r#"{"gbx": "log", "gbx_fee": 99000000, "gbx_tries": 2, "gbx_feecap": 1}"#);
    assert_eq!((p.bh90.gbx.k.fee, p.bh90.gbx.k.tries, p.sh.f47.gbx.tries.load(Ordering::Relaxed), p.bh90.gbx.refused_live), (2_200_000, 2, 2, false));
    assert_eq!(r.iter().filter(|x| x["ok"] == false).map(|x| x["key"].as_str().unwrap().to_string()).collect::<Vec<_>>(), ["gbx_fee", "gbx_feecap"]);
    assert!(l.iter().any(|x| x.contains("\"gbx_fee\" REFUSED")) && l.iter().any(|x| x.contains("unknown GBX key")));
    // a key left out goes back to its default (as every key of the control file)
    out(&mut p, r#"{"gbx": "log"}"#);
    assert_eq!(p.bh90.gbx.k, Keys { mode: M3::Log, ..Keys::default() });
    // off: the sender's switch is off at once
    out(&mut p, r#"{"gbx": "off"}"#);
    assert_eq!((p.sh.f47.gbx.mode.load(Ordering::Relaxed), p.bh90.gbx.eff.0), (0, M3::Off));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip105_gbx_a_gbx_path_is_no_lane_of_a_route_and_never_the_wallets_key() {
    let dir = std::env::temp_dir().join(format!("dip105_keys_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |n: &str, k: &SigningKey| { let f = dir.join(n); let mut b = k.to_bytes().to_vec(); b.extend(k.verifying_key().to_bytes()); std::fs::write(&f, serde_json::to_string(&b).unwrap()).unwrap(); f.display().to_string() };
    let (wallet, auth) = (SigningKey::from_bytes(&[0x63; 32]), SigningKey::from_bytes(&[0xB7; 32]));
    let (fw, fa) = (file("wallet.json", &wallet), file("auth.json", &auth));
    let entry = |kp: Option<&str>, more: &str| -> arbx::config::SendPath { toml::from_str(&format!("name = \"gbx-fra\"\nkind = \"gbx-bundle\"\nurl = \"http://fra-gbx.astralane.io:5064\"\n{}{more}", kp.map_or(String::new(), |k| format!("auth_keypair = \"{k}\"\n")))).unwrap() };
    let opts = || send::PathsOpts { queue_ms: 0, payer: Some(wallet.verifying_key().to_bytes()) };
    let build = |c: arbx::config::SendPath| async move { send::Paths::new(&[c], opts(), arbx::rec::Rec::off(), false).await.map(|x| x.0).map_err(|e| format!("{e:#}")) };
    let n0 = arbx::netcount::total();
    // THE TRADING WALLET'S KEY AS THE AUTH KEY: the start is refused (both checks: the key material and the client)
    let e = build(entry(Some(&fw), "max_per_sec = 5\nno_tls_endpoint = \"GBX publishes http endpoints only\"\n")).await.err().unwrap();
    assert!(e.contains("payer"), "{e}");
    assert!(send::check_key_material(&entry(Some(&fw), "max_per_sec = 5\n"), &wallet.verifying_key().to_bytes()).unwrap_err().to_string().contains("auth keypair is the payer's"));
    assert!(send::check_key_material(&entry(Some(&fa), "max_per_sec = 5\n"), &wallet.verifying_key().to_bytes()).is_ok());
    // what an entry must say: its own key file, its rate, that the endpoint has no TLS; and no tip
    for (c, why) in [(entry(None, "max_per_sec = 5\nno_tls_endpoint = \"x\"\n"), "needs auth_keypair"), (entry(Some(&fa), "no_tls_endpoint = \"x\"\n"), "needs max_per_sec"), (entry(Some(&fa), "max_per_sec = 5\n"), "say so with no_tls_endpoint"),
        (entry(Some(&fa), "max_per_sec = 51\nno_tls_endpoint = \"x\"\n"), "max_per_sec 51"), (entry(Some(&fa), "max_per_sec = 5\nno_tls_endpoint = \"x\"\ntip_lamports = 1000\n"), "has no tip"),
        (entry(Some("/nonexistent/dip105.json"), "max_per_sec = 5\nno_tls_endpoint = \"x\"\n"), "auth_keypair")] {
        let e = build(c).await.err().unwrap();
        assert!(e.contains(why), "{why}: {e}");
    }
    // a good entry: built without one network call (the real endpoint's name is in it: the name is not even looked up, nothing connects)
    let paths = build(entry(Some(&fa), "max_per_sec = 5\nno_tls_endpoint = \"GBX publishes http endpoints only\"\n")).await.unwrap();
    let p = &paths.list[0];
    let g = p.gbx.as_ref().unwrap();
    assert_eq!((p.kind, g.region().as_str(), g.may_call(), g.limiter.per_sec(), g.pubkey(), p.tip(0).is_none()), (arbx::config::SendKind::GbxBundle, "fra", false, 5, bs58::encode(auth.verifying_key().to_bytes()).into_string(), true));
    // NOTHING THAT REACHES A PATH BY ITS NAME CAN SEND THROUGH IT: Path::send refuses the kind (a route, a profile, a probe would end here)
    let e = p.send(&[1u8; 200], send::Prio::default(), None).await.unwrap_err();
    assert_eq!((e.code, e.answered), (Some("gbx_not_a_lane"), false));
    assert_eq!((arbx::netcount::total(), g.stats.sent.load(Ordering::Relaxed)), (n0, 0));
    // and it cannot stand in a route: --presend-live-routes and --route-by-client refuse it at the start
    for spec in ["default=gbx-fra", "default=gbx-fra;jito=gbx-fra"] {
        let e = format!("{:#}", lat::parse_routes(spec, &paths).err().unwrap());
        assert!(e.contains("is a gbx-bundle path: it cannot stand in a route"), "{e}");
        assert!(format!("{:#}", pslive::parse_routes(spec, &paths, &[], None).err().unwrap()).contains("cannot stand in a route"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip105_gbx_the_live_branch_against_the_mock_never_waits() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    const Z: u64 = 9_300_000;
    book(Z);
    // an endpoint on this machine that answers a bundle only after 900 ms
    let m = mock::start(handler(|_| Reply::ok(arbx::send::jito::SendBundleResponse { uuid: "uuid-7".into() }.encode_to_vec()).after(Duration::from_millis(900)))).await;
    let mut c = cfg_of(&[]);
    c.dry = false;                                                             // (the normal tries go to closed ports of this machine)
    let mut th = Th::new(c, [None; 3]).await;
    let sh = th.sh();
    let l = lane("gbx-test", &m.url, "fra", 5, 0xC4);
    assert!(l.gbx.may_call() && l.gbx.login(false).await.is_ok());
    assert!(sh.f47.gbx.lanes.set(vec![l]).is_ok());
    th.p.bh90.gbx.helpers = true;
    *sh.f47.gbx.tap.lock().unwrap() = Some(Vec::new());
    let s1 = at(Z, 2, 10);
    list(&sh, Z, &[(s1, "fra")], unix_ms(), None);
    // without the test's switch "live" is refused as in the release: the copy is built and NOT sent
    keys(&mut th.p, r#"{"gbx": "live", "gbx_fee": 2200000}"#);
    assert_eq!(sh.f47.gbx.mode.load(Ordering::Relaxed), 1);
    th.alone(31, 0, s1, true, 3);
    assert!(reqs(&th).pop().is_some_and(|r| r["sent"] == false && r["mode"] == "log") && m.calls(gbx::SEND_BUNDLE).is_empty());
    // THE LIVE BRANCH, opened for this test only
    TEST_LIVE.store(true, Ordering::SeqCst);
    keys(&mut th.p, r#"{"gbx": "log"}"#);
    keys(&mut th.p, r#"{"gbx": "live", "gbx_fee": 2200000}"#);
    assert_eq!((sh.f47.gbx.mode.load(Ordering::Relaxed), th.p.bh90.gbx.eff.0), (2, M3::Live));
    let _ = th.arx.try_iter().count();
    let a = th.alone(32, 0, s1, true, 8);
    TEST_LIVE.store(false, Ordering::SeqCst);
    let r = reqs(&th).pop().unwrap();
    assert_eq!((r["w"].as_u64(), r["mode"].as_str(), r["sent"].as_bool(), r.get("why_not_sent"), r["lane"].as_str()), (Some(32), Some("live"), Some(true), None, Some("gbx-test")));
    // registered as a try of its window, with its own signature and no tip, before anything could land
    let atts: Vec<Att> = th.arx.try_iter().collect();
    let x: Vec<&Att> = atts.iter().filter(|x| x.path == "gbx-test").collect();
    assert_eq!((x.len(), bs58::encode(&x[0].sig).into_string(), x[0].w, x[0].tip, x[0].wst, x[0].slot), (1, r["sig"].as_str().unwrap().to_string(), 32, 0, "gbx", s1));
    assert!(atts.iter().filter(|x| x.path != "gbx-test" && x.w == 32).count() >= 8);
    // THE SENDER DID NOT WAIT for the endpoint's 900 ms: its 8 normal tries kept their pace (33 ms apart) and the copy's own work was small
    let t: Vec<u64> = a.iter().map(|r| r["t"].as_u64().unwrap()).collect();
    let gap = t.windows(2).map(|w| w[1] - w[0]).max().unwrap();
    assert!(gap < 150_000_000 && t[7] - t[0] < 600_000_000 && r["build_us"].as_f64().unwrap() < 20_000.0, "{gap} {} {}", t[7] - t[0], r["build_us"]);
    // the endpoint got exactly the recorded bytes, with the token; its late answer comes back as a note for the main loop
    let calls = m.wait_calls(gbx::SEND_BUNDLE, 1, 2_000).await;
    let tap = sh.f47.gbx.tap.lock().unwrap().clone().unwrap();
    assert_eq!((calls.len(), calls[0].body.clone(), calls[0].bearer.as_deref(), gbx::digest(&calls[0].body)), (1, tap.last().unwrap().clone(), Some("access-1"), r["req_sha256"].as_str().unwrap().to_string()));
    let t0 = Instant::now();
    let ans = loop { if let Ok(j) = sh.f47.gbx.ev_rx.try_recv() { break j; } assert!(t0.elapsed() < Duration::from_secs(4)); tokio::time::sleep(Duration::from_millis(10)).await; };
    assert_eq!((ans["ev"].as_str(), ans["ok"].as_bool(), ans["uuid"].as_str(), &ans["sig"], ans["ms"].as_f64().is_some_and(|x| x >= 850.0)), (Some("gbx_answer"), Some(true), Some("uuid-7"), &r["sig"], true));
    assert_eq!((sh.f47.gbx.sent.load(Ordering::Relaxed), sh.f47.gbx.lanes()[0].gbx.stats.ok.load(Ordering::Relaxed)), (1, 1));
    // the switch closed again: live is refused again at the next read of the keys
    keys(&mut th.p, r#"{"gbx": "log"}"#);
    keys(&mut th.p, r#"{"gbx": "live", "gbx_fee": 2200000}"#);
    assert_eq!(sh.f47.gbx.mode.load(Ordering::Relaxed), 1);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let _ = th.arx.try_iter().count();
    th.end();
}

/// THE GOLDEN (dip63's recorded pass, the same one every part since is held to): no key and "off" = byte for byte; "log" = the same once
/// the part's own records and lines are cut
#[test]
fn dip105_golden_gbx_absent_off_and_log() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let (d0, n0, arms0, fills0) = ra_digest(&golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json"));
    assert_eq!(d0, DIP63_GOLDEN_RA, "no gbx key: dip103 byte for byte");
    let (d, n, ..) = ra_digest(&golden_ra_lines(&with(r#""gbx": "off", "gbx_fee": 2200000, "gbx_tries": 3"#)).unwrap());
    assert_eq!((d.as_str(), n), (DIP63_GOLDEN_RA, n0), "\"gbx\": \"off\" with its other keys: nothing written");
    for mode in ["log", "live"] {
        let p = golden_ra_lines(&with(&format!(r#""gbx": "{mode}", "gbx_fee": 2200000, "gbx_tries": 3"#))).unwrap();
        let mut own = 0usize;
        let ps: Vec<(u8, Vec<String>)> = p.iter().map(|(t, lines)| (*t, lines.iter().filter(|l| {
            let mine = if let Some(j) = l.strip_prefix("R ") { let v: serde_json::Value = serde_json::from_str(j).unwrap(); v["ev"].as_str().is_some_and(|e| e.starts_with("gbx_")) || v.get("dip105").is_some() }
                else { l.starts_with("L ") && (l.contains("LEDGER MODES dip105") || l.starts_with("L GBX status") || l.starts_with("L   GBX ")) };
            own += mine as usize;
            !mine
        }).cloned().collect())).collect();
        let (d, n, arms, fills) = ra_digest(&ps);
        eprintln!("dip105 golden, gbx {mode}: {n} lines after the cut ({own} own records / lines out; {arms} re-arm arms, {fills} re-arm fills), sha256 {d}");
        assert!(own >= 2 && (arms, fills) == (arms0, fills0));
        assert_eq!(d, DIP63_GOLDEN_RA, "\"gbx\": \"{mode}\" must not change any other record");
    }
}

/// PART 3: "sp1_max_tries" lifts the limit of 20 tries a slot for one window to at most 48; without the key it stays 20 whatever a plan says
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip105_max_tries_by_the_key() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    // the key's range
    let errs = |j: &str| p94::ctl_parse(j.as_bytes()).unwrap().errs.iter().map(|e| e.0.clone()).collect::<Vec<_>>();
    assert!(errs(r#"{"sp1": "log", "sp1_max_tries": 1}"#).is_empty() && errs(r#"{"sp1_max_tries": 48}"#).is_empty());
    for bad in ["0", "49", "\"36\"", "20.5", "-1"] { assert_eq!(errs(&format!(r#"{{"sp1_max_tries": {bad}}}"#)), [p94::K_MAXT], "{bad}"); }
    // a plan file with 36 tries a slot: refused under the old limit and under a key below it, read under a key that allows it
    let j = r#"{"name": "many", "arms": {"t2": {"jito": {"tries": 36, "prices": [{"cu_price": 1000, "n": 36}]}}}}"#;
    let sha = sp::sha256_hex(j.as_bytes());
    for (max, ok) in [(20, false), (35, false), (36, true), (48, true)] { assert_eq!(p94::plan_of_max(j.as_bytes(), &sha, &names(), max).is_ok(), ok, "{max}"); }
    let e = p94::plan_of(j.as_bytes(), &sha, &names()).unwrap_err();
    assert!(e.contains("t2.jito.tries: 36 (a whole number 1..20)"), "{e}");
    let many = p94::plan_of_max(j.as_bytes(), &sha, &names(), 36).unwrap().0;
    // THE SENDER: one window, a slot that does not end. Without the key it stops at 20 whatever the plan in force says; with the key at the
    // plan's 36; with the key lowered under a plan in force at the key's number
    const Z: u64 = 9_500_000;
    book(Z);
    let mut cfg = cfg_of(&[]);
    cfg.max_per_sec = 400;                                                     // (the run's own cap is not what is tested here)
    let mut th = Th::new(cfg, [None; 3]).await;
    let sh = th.sh();
    put94(&sh, Some(state(true, Ab::Off, &many, None)));
    let in_slot = |th: &mut Th, id: u64, slot: u64| -> usize {
        let w = th.win(id, 0, slot, true);
        th.sh().slot.store(slot, Ordering::Relaxed);
        let now = arbx::fast::mono_ns();
        th.push(SWin { st_ns: now, pace: pl::Pace::with_front(now, 6, 400_000_000, Some((6, 12))), ..w });
        // (a slot is 400 ms here: 36 tries are 11 ms apart; three slot lengths are waited, the slot itself never ends)
        th.run(1_200);
        th.p.sh.wins.lock().unwrap().retain(|x| x.id != id);
        th.run(3);
        th.in_slot(id, slot).len()
    };
    assert_eq!(sh.f47.sp1.max_tries.load(Ordering::Relaxed), 20);
    assert_eq!(in_slot(&mut th, 41, at(Z, 2, 10)), 20, "no key: 20, as before");
    sh.f47.sp1.max_tries.store(36, Ordering::Relaxed);
    let n = in_slot(&mut th, 43, at(Z, 2, 20));
    assert_eq!(n, 36, "the key allows the plan's 36");
    // (the plan's 36 is a PACE, 36 in a slot's length; the key is what stops a slot that goes on and on, as the 20 did before: here the slot never ends)
    sh.f47.sp1.max_tries.store(48, Ordering::Relaxed);
    assert_eq!(in_slot(&mut th, 45, at(Z, 2, 30)), 48, "a slot three times as long: the key's 48 stop it");
    sh.f47.sp1.max_tries.store(25, Ordering::Relaxed);
    assert_eq!(in_slot(&mut th, 47, at(Z, 2, 40)), 25, "the key lowered under the plan in force");
    sh.f47.sp1.max_tries.store(4_000, Ordering::Relaxed);
    assert_eq!(in_slot(&mut th, 49, at(Z, 2, 50)), 48, "never above 48 whatever stands there");
    // all 36 are the plan's tries at the plan's price. NOT all are different transactions: on ONE lane a window's tries of a slot differ only by
    // the lane's tip account, and a lane has only so many (flashblock 10, speedlanding 8, astralane 17): here 22 + 11 + 3 tries on the three
    // lanes are 10 + 8 + 3 = 21 different signatures. More tries a slot need more LANES (or price steps), not a longer list of the same lane
    let t = th.in_slot(43, at(Z, 2, 20));
    assert!(t.iter().all(|r| r["cu_price"] == 1_000 && r["sp1"]["on"] == true));
    let by = |lane: &str| { let v: Vec<&str> = t.iter().filter(|r| r["path"] == lane).map(|r| r["sig"].as_str().unwrap()).collect(); (v.len(), v.iter().collect::<std::collections::HashSet<_>>().len()) };
    assert_eq!((by("flashblock-ps"), by("speedlanding-ps"), by("astralane-ps")), ((22, 10), (11, 8), (3, 3)));
    put94(&sh, None);
    th.end();
    // THE KEY through the control file: taken, said, the sender's limit at once; left out: 20 again; a bad value: refused, the old one stays
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, _a, orx) = PsLive::for_test(cfg_of(&[]), [0x5A; 32]);
    let _ = orx.try_iter().count();
    let out = |p: &mut PsLive, j: &str| -> Vec<String> { p.sp1_apply(p94::ctl_parse(j.as_bytes()), "t"); orx.try_iter().filter_map(|o| match o { pslive::Out::Line(l) => Some(l), _ => None }).collect() };
    assert!(out(&mut p, r#"{"sp1": "off", "sp1_max_tries": 36}"#).is_empty() && p.sh.f47.sp1.max_tries.load(Ordering::Relaxed) == 20, "the part off: nothing");
    let l = out(&mut p, r#"{"sp1": "log", "sp1_max_tries": 36}"#);
    assert!(l.iter().any(|x| x.contains("at most 36 tries a slot for one window (was 20")), "{l:?}");
    assert_eq!((p.sh.f47.sp1.max_tries.load(Ordering::Relaxed), p.bh90.sp1.k.max_tries), (36, 36));
    let l = out(&mut p, r#"{"sp1": "log", "sp1_max_tries": 77}"#);
    assert!(l.iter().any(|x| x.contains("\"sp1_max_tries\" REFUSED")) && p.sh.f47.sp1.max_tries.load(Ordering::Relaxed) == 36, "{l:?}");
    let l = out(&mut p, r#"{"sp1": "log"}"#);
    assert!(l.iter().any(|x| x.contains("at most 20 tries a slot for one window (was 36")) && p.sh.f47.sp1.max_tries.load(Ordering::Relaxed) == 20, "{l:?}");
}

/// PART 3: the draft plan files of sniper-handoff/dip105/config (copies in testdata/dip105_plans) are read by the engine's own reader, with
/// the lanes of the route lists proposed beside them; above 20 tries only under the key
#[test]
fn dip105_plan_drafts_parse() {
    let lanes: Vec<String> = ["flashblock-ps", "speedlanding-ps", "astralane-ps", "helius-ps", "0slot-ps", "glaive-ps", "nozomi-ps-fra", "nozomi-ps-lon", "soyas-ps-fra", "soyas-ps-fra2", "soyas-ps-ams", "soyas-ps-lon", "falcon-ps"].iter().map(|s| s.to_string()).collect();
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/dip105_plans/");
    for (f, harm, jito, key) in [("lanes_step1_19", 19u32, 19u32, 20u32), ("lanes_step2_22", 22, 20, 22), ("lanes_step3_27", 27, 21, 27)] {
        let b = std::fs::read(format!("{dir}{f}.json")).unwrap();
        let sha = sp::sha256_hex(&b);
        let (p, _) = p94::plan_of_max(&b, &sha, &lanes, key).unwrap_or_else(|e| panic!("{f}: {e}"));
        for arm in ["t2", "ra"] {
            let a = p.arm(arm).unwrap();
            let (h, j) = (a.cells[1].as_ref().unwrap(), a.cells[2].as_ref().unwrap());
            assert_eq!((h.tries, j.tries, h.lanes.as_ref().unwrap().len() as u32, j.lanes.as_ref().unwrap().len() as u32, a.cells[0].is_none(), a.pass), (Some(harm), Some(jito), harm, jito, true, true), "{f}");
            assert!(h.slot(harm, true, 50_000) == vec![(1_000, harm)] && h.gbx_fee.is_empty());
        }
        // one below the tries it names: refused; without the key (20): only the first passes
        assert!(p94::plan_of_max(&b, &sha, &lanes, harm - 1).is_err());
        assert_eq!(p94::plan_of(&b, &sha, &lanes).is_ok(), harm <= 20, "{f}");
        // a run without the new lanes in its routes refuses the file
        assert!(p94::plan_of_max(&b, &sha, &lanes[..3].to_vec(), 48).unwrap_err().contains("is not a lane of --presend-live-routes"));
    }
}

/// THE LIST'S KEEPER, against the mock: in log the only calls are the two keyless queries (no login, no bundle); the list is swapped in off the
/// main loop and the sender's thread; a failed read keeps the old list, which then grows too old; the entry's region is the endpoint's own word
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip105_gbx_the_list_is_kept_by_a_helper() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let down = Arc::new(AtomicBool::new(false));
    let d2 = down.clone();
    let mut resp = gbx::ConnectedLeadersRegionedResponse::default();
    resp.connected_validators.entry("fra".into()).or_default().connected_validators.insert("Vfra".into(), gbx::SlotList { slots: vec![700, 701, 702, 703] });
    resp.connected_validators.entry("ams".into()).or_default().connected_validators.insert("Vams".into(), gbx::SlotList { slots: vec![800, 801] });
    let (leaders, regions) = (resp.encode_to_vec(), gbx::GetRegionsResponse { current_region: "ams".into(), available_regions: vec!["ams".into(), "fra".into()] }.encode_to_vec());
    let m = mock::start(Arc::new(move |s: &Seen| match s.path.as_str() {
        _ if d2.load(Ordering::Relaxed) => Reply::err(14, "down"),
        gbx::GET_REGIONS => Reply::ok(regions.clone()),
        gbx::GET_LEADERS_REGIONED => Reply::ok(leaders.clone()),
        _ => Reply::err(12, "unimplemented"),
    })).await;
    let (mut p, _a, orx) = PsLive::for_test(cfg_of(&[]), [0x5A; 32]);
    let _ = orx.try_iter().count();
    let sh = p.sh.clone();
    // (the lane's name says Frankfurt; its endpoint will say Amsterdam)
    assert!(sh.f47.gbx.lanes.set(vec![lane("gbx-x", &m.url, "fra", 5, 0xD1)]).is_ok());
    keys(&mut p, r#"{"gbx": "log", "gbx_fee": 2200000, "gbx_max_age_s": 10}"#);
    sh.f47.gbx.refresh_ms.store(150, Ordering::Relaxed);                      // (the key's least is 20 s: the test does not wait that long)
    let mut got = |p: &mut PsLive, what: &str, ok: bool| -> (serde_json::Value, Vec<String>) {
        let t = Instant::now();
        loop {
            p.gbx_tick();
            let (mut hit, mut lines) = (None, Vec::new());
            for o in orx.try_iter() { match o { pslive::Out::Rec(v) if v["ev"] == what && v["ok"] == ok => hit = Some(v), pslive::Out::Line(l) => lines.push(l), _ => {} } }
            if let Some(v) = hit { return (v, lines); }
            assert!(t.elapsed() < Duration::from_secs(5), "no {what} ok {ok}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let (r, lines) = got(&mut p, "gbx_leaders", true);
    assert_eq!((r["validators"].as_u64(), r["slots"].as_u64(), r["lane"].as_str(), r["region"].as_str()), (Some(2), Some(6), Some("gbx-x"), Some("ams")));
    assert!(lines.iter().any(|l| l.contains("GBX connected list: 2 validators, 6 slots")), "{lines:?}");
    let b = sh.f47.gbx.book.get().unwrap();
    assert_eq!((b.at(701), b.at(800), b.at(704), b.fresh(unix_ms(), 10_000), sh.f47.gbx.lanes()[0].gbx.region().as_str()), (Some(("Vfra", "fra")), Some(("Vams", "ams")), None, true, "ams"));
    // the endpoint goes down: said once, the old list stays, and after its max age (10 s by the key; here: asked with 1 s) it is no list
    let f0 = b.fetched_ms;
    down.store(true, Ordering::Relaxed);
    let (r, lines) = got(&mut p, "gbx_leaders", false);
    assert!(r["err"].as_str().is_some_and(|e| e.contains("Unavailable")) && lines.iter().any(|l| l.contains("GBX connected list NOT read")), "{r} {lines:?}");
    std::thread::sleep(Duration::from_millis(1_100));
    let b = sh.f47.gbx.book.get().unwrap();
    assert!(b.fetched_ms == f0 && b.at(701).is_some() && b.fresh(unix_ms(), 10_000) && !b.fresh(unix_ms(), 1_000));
    sh.f47.gbx.max_age_ms.store(1_000, Ordering::Relaxed);
    let (j, line) = p.gbx_status();
    assert!(j["list"]["fresh"] == false && j["list"]["reads_ok"].as_u64().unwrap() >= 1 && j["list"]["reads_failed"].as_u64().unwrap() >= 1 && line.contains("TOO OLD: no GBX try"), "{j} {line}");
    // it comes back: read again, fresh again
    down.store(false, Ordering::Relaxed);
    got(&mut p, "gbx_leaders", true);
    assert!(sh.f47.gbx.book.get().unwrap().fetched_ms > f0);
    // IN LOG NOBODY IS ASKED FOR A TOKEN AND NOTHING IS SENT: the server saw the two keyless queries only, none with a token
    let seen = m.seen.lock().unwrap().clone();
    assert!(seen.len() >= 3 && seen.iter().all(|s| (s.path == gbx::GET_REGIONS || s.path == gbx::GET_LEADERS_REGIONED) && s.bearer.is_none()), "{:?}", seen.iter().map(|s| s.path.clone()).collect::<Vec<_>>());
    assert_eq!(m.calls(gbx::GET_REGIONS).len(), 1, "the region is asked once");
    let g = &sh.f47.gbx.lanes()[0].gbx;
    assert_eq!((g.stats.logins.load(Ordering::Relaxed) + g.stats.login_errors.load(Ordering::Relaxed) + g.stats.sent.load(Ordering::Relaxed), g.token_left_s(unix_ms())), (0, None));
    // off: the helper asks nothing more
    keys(&mut p, r#"{"gbx": "off"}"#);
    std::thread::sleep(Duration::from_millis(400));
    let n = m.seen.lock().unwrap().len();
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(m.seen.lock().unwrap().len(), n);
    sh.stop.store(true, Ordering::SeqCst);
    sh.f47.gbx.stop.store(true, Ordering::SeqCst);
}
