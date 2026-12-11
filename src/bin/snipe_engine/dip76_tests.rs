// =====================================================================================================================
// dip76 tests: the PAIRED probe test (owner OK 11 Dec 2026; ~/sniper-studies/sniper-rivalsend-1211 TEST_LIST.txt test #2).
//  * the key "lr1_pair": off | v1 | aa (absent / off = dip75: no key in the state's change record / run_end, dip75's status line); refused
//  * DEFAULT BYTES: a probe's nonce variants are byte for byte dip75's formula (count byte 1, the signature over the v0 message, the message
//    = compile_v0 of nonce_variant_ixs) and a fixed golden digest
//  * THE V1 TWIN: each variant = the same instructions / accounts / tip / nonce advance as the v0 variant minus ComputeBudget, the same CU
//    limit and price (as the header's total fee) and loaded-data limit, 0x81 first, the signature LAST over the message, parse_wire reads
//    it whole, nonce_verify (its own full compile, signature, tips, every lane's tip rule) passes; the "aa" twin = the base's formula
//  * the pair registry: its signatures, the joined lr1_pair record (who landed first, the same-slot difference), its counts / line / json
//  * the lr1_probe record's pair fields (recipe "base" / "v1", the pair) and nothing without them (dip75's record)
// =====================================================================================================================
use super::lr1ctl::*;
use super::lr1pair::*;
use super::pslive::ps55_mh1::Kv;
use arbx::build;
use arbx::tx::Pk;
use ed25519_dalek::Signer as _;
use std::sync::Arc;

const SOL: u64 = 1_000_000_000;
const USER: Pk = [0x5Au8; 32];

#[test]
fn dip76_pair_key() {
    let mut l = Lr1::new(true, SOL, USER, None);
    // absent: Off, nothing of it anywhere
    let c = ctl_parse(br#"{"lr1": "log"}"#, SOL).unwrap();
    assert_eq!(c.pair, Kv::Absent);
    let o = l.apply(Ok(c), "ctl");
    assert!(o.iter().all(|x| x.rec["dip62s"].get(K_PAIR).is_none()), "{:?}", o.iter().map(|x| x.rec.to_string()).collect::<Vec<_>>());
    assert_eq!(l.k.pair, Pair::Off);
    assert!(!l.line().contains("PAIR"));
    let j = l.json().unwrap();
    assert!(j["keys"].get(K_PAIR).is_none() && j.get("pair").is_none(), "{j}");
    // values
    for (v, want) in [("v1", Pair::V1), ("aa", Pair::Aa), ("off", Pair::Off)] {
        let c = ctl_parse(format!(r#"{{"lr1": "log", "lr1_pair": "{v}"}}"#).as_bytes(), SOL).unwrap();
        assert_eq!(c.pair, Kv::Val(want));
        assert!(c.any);
    }
    assert!(ctl_parse(br#"{"lr1_pair": "v1"}"#, SOL).unwrap().any, "the key alone marks LR1 used");
    // on: the change record names it, the status line and run_end show the pair
    let o = l.apply(ctl_parse(br#"{"lr1": "log", "lr1_pair": "v1"}"#, SOL), "ctl");
    assert!(o.iter().any(|x| x.rec["dip62s"][K_PAIR] == "v1" && x.rec["was"]["dip62s"][K_PAIR] == "off"), "{:?}", o.iter().map(|x| x.rec.to_string()).collect::<Vec<_>>());
    assert_eq!(l.k.pair, Pair::V1);
    assert!(l.line().contains(" | PAIR v1: twins sent 0"), "{}", l.line());
    let j = l.json().unwrap();
    assert!(j["keys"][K_PAIR] == "v1" && j["pair"]["sent"] == 0, "{j}");
    // a bad value: refused, the old value stays
    let o = l.apply(ctl_parse(br#"{"lr1": "log", "lr1_pair": "v2"}"#, SOL), "ctl");
    assert!(o.iter().any(|x| x.rec["ok"] == false && x.rec["key"] == K_PAIR), "{:?}", o.iter().map(|x| x.rec.to_string()).collect::<Vec<_>>());
    assert_eq!(l.k.pair, Pair::V1);
    // absent again: off (once on, the run_end keeps showing it)
    l.apply(ctl_parse(br#"{"lr1": "log"}"#, SOL), "ctl");
    assert_eq!(l.k.pair, Pair::Off);
    assert!(Pair::V1.recipe() == "v1" && Pair::Aa.recipe() == "aa" && Pair::Off.recipe() == "base");
    // the twin's fee goes to the probes' fee budget (two probes per pick count double)
    let f0 = l.fee_probe;
    l.on_twin_fee(505_000);
    assert_eq!(l.fee_probe, f0 + 505_000);
}

/// the probe lanes as the dip76 tests build them (local URLs: nothing is ever written)
async fn lanes() -> Arc<arbx::send::Paths> {
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![
        toml_of("name = \"nozomi\"\nkind = \"nozomi\"\nurl = \"http://127.0.0.1:1/?c=t76\"\ntip_lamports = 1000000\n"),
        toml_of("name = \"0slot\"\nkind = \"0slot\"\nurl = \"http://127.0.0.1:1/?api-key=t76\"\ntip_lamports = 1000000\n"),
        toml_of("name = \"helius-swqos\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 200000\n"),
        toml_of("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\n"),
    ];
    arbx::send::Paths::new(&pcs, arbx::send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap().0
}

/// (signed variants: tip, message, wire) of a prepared buy
fn vars_of(p: &super::fastfire::Prep) -> Vec<(Option<(Pk, u64)>, Vec<u8>, Vec<u8>)> {
    p.nonce.as_ref().unwrap().vars.iter().map(|v| { assert!(v.signed); (v.tip, v.msg.clone(), v.raw.clone()) }).collect()
}

/// a parsed transaction's instructions without ComputeBudget, resolved (program, accounts with signer / writable, data)
fn resolved(raw: &[u8]) -> (arbx::tx::Tx, Vec<(Pk, Vec<(Pk, bool, bool)>, Vec<u8>)>) {
    let (t, n) = arbx::tx::parse_wire(raw).unwrap();
    assert_eq!(n, raw.len());
    let r = t.ixs.iter().filter(|ix| t.keys[ix.program as usize] != arbx::tx::COMPUTE_BUDGET)
        .map(|ix| (t.keys[ix.program as usize], ix.accounts.iter().map(|a| (t.keys[*a as usize], (*a as usize) < t.num_signers as usize, t.is_writable(*a as usize))).collect(), ix.data.clone())).collect();
    (t, r)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip76_default_bytes_and_the_twins() {
    let paths = lanes().await;
    let key = ed25519_dalek::SigningKey::from_bytes(&[0x76; 32]);
    let user: Pk = key.verifying_key().to_bytes();
    let f = super::fastfire::for_test(&key, user, &paths.list);
    let fan: Vec<Arc<arbx::send::Path>> = paths.list.clone();
    let meta = || super::lat::Meta { route: "dip76-test".into(), ..Default::default() };
    let mut m = [0x76u8; 32];
    m[31] = 0x79;
    let launch = arbx::snipe_build::launch_from_target(m, user);
    let (n1, n2) = (([0x4Eu8; 32], [0x77u8; 32]), ([0x4Fu8; 32], [0x78u8; 32]));
    let spend = 200_000_000u64;
    // the LR1 probe's own CU price, as fire_exec's cu_scope sets it
    let _cu = super::cu_scope(Some(5_000_000));
    // ---- the DEFAULT probe (lr1_pair off): dip75's formula byte for byte ----
    let mut base = f.prepare_nonce_route(&launch, 0, u64::MAX, [0; 6], Some(spend), n1, fan.clone(), meta(), None).unwrap();
    f.nv_sign_all(&mut base);
    let bv = vars_of(&base);
    assert_eq!(bv.len(), 4, "one variant per tip group: nozomi, 0slot, helius, tipless staked-rpc");
    let mut digest = sha2::Sha256::default();
    for (tip, msg, raw) in &bv {
        // dip75: compile_v0 of nonce_variant_ixs (the template patch equals it); the wire = 1, the signature, the message
        let ixs = super::fastfire::nonce_variant_ixs(user, &launch, n1.0, *tip, spend, u64::MAX, None);
        let want = build::compile_v0(user, &ixs, n1.1, &[], &[]).unwrap().bytes;
        assert_eq!(msg, &want);
        let mut w = vec![1u8];
        w.extend(key.sign(&want).to_bytes());
        w.extend(&want);
        assert_eq!(raw, &w, "dip75's wire bytes");
        assert!(raw.len() <= 1232);
        sha2::Digest::update(&mut digest, raw);
    }
    let gold = sha2::Digest::finalize(digest).iter().map(|b| format!("{b:02x}")).collect::<String>();
    eprintln!("dip76 default probe variants digest {gold}");
    assert_eq!(&gold[..16], DEFAULT_DIGEST16, "the default probe's bytes moved");
    let (ok, bad, why) = f.nonce_verify(&base);
    assert_eq!((ok, bad), (4, 0), "{why:?}");
    // ---- the V1 twin (lr1_pair "v1"): its own nonce, the same lanes ----
    let mut tw = f.prepare_nonce_twin(&launch, 0, u64::MAX, [0; 6], Some(spend), n2, fan.clone(), meta(), None, true).unwrap();
    f.nv_sign_all(&mut tw);
    let tv = vars_of(&tw);
    assert_eq!(tv.len(), bv.len());
    assert!(!tw.fast_built, "a v1 variant is a full compile");
    // the v0 variant the base formula gives for the SAME tip (each prepare rotates a path's tip account, as every dip75 buy does: the
    // twin pays the same provider the same amount, possibly to another of its tip accounts)
    let v0_of = |tip: Option<(Pk, u64)>| -> Vec<u8> {
        let ixs = super::fastfire::nonce_variant_ixs(user, &launch, n2.0, tip, spend, u64::MAX, None);
        let m = build::compile_v0(user, &ixs, n2.1, &[], &[]).unwrap().bytes;
        super::fastfire::wire_of(&m, &key.sign(&m).to_bytes())
    };
    for (i, ((tip, msg, raw), (btip, _, _))) in tv.iter().zip(bv.iter()).enumerate() {
        assert_eq!(tip.map(|t| t.1), btip.map(|t| t.1), "variant {i}: the same tip group's amount");
        let braw = &v0_of(*tip);
        assert_eq!(msg[0], 0x81);
        assert_eq!(raw.len(), msg.len() + 64);
        assert_eq!(&raw[..msg.len()], &msg[..], "the message first");
        let sig: [u8; 64] = raw[msg.len()..].try_into().unwrap();
        key.verifying_key().verify_strict(msg, &ed25519_dalek::Signature::from_bytes(&sig)).unwrap();
        assert_eq!(super::fastfire::wire_of(msg, &sig), *raw);
        let (t1, r1) = resolved(raw);
        let (t0, r0) = resolved(braw);
        assert!(t1.v1 && !t0.v1);
        assert_eq!(r1, r0, "variant {i}: the same instructions and accounts minus ComputeBudget");
        assert_eq!((t1.cu_limit, t1.cu_price()), (t0.cu_limit, t0.cu_price()), "the same CU limit and price");
        assert_eq!((t1.cu_limit, t1.cu_price()), (Some(120_000), Some(5_000_000)));
        let (v, _) = build::v1_decode(msg).unwrap();
        assert_eq!(u32::from_le_bytes(v.config[12..16].try_into().unwrap()), build::MAX_LOADED_DATA, "no loaded-data instruction in the v0: its runtime default");
        assert_eq!(v.lifetime, n2.1, "the nonce value is the lifetime");
        assert!(raw.len() < braw.len() && raw.len() <= 1232);
        assert_eq!(arbx::send::first_signature(raw), Some(bs58::encode(sig).into_string()));
    }
    let (ok, bad, why) = f.nonce_verify(&tw);
    assert_eq!((ok, bad), (4, 0), "{why:?}");
    assert_eq!(tw.meta.sig, bs58::encode(&tw.nonce.as_ref().unwrap().vars[0].sig).into_string());
    // ---- the A/A twin (lr1_pair "aa"): exactly the base's formula on its own nonce ----
    let mut aa = f.prepare_nonce_twin(&launch, 0, u64::MAX, [0; 6], Some(spend), n2, fan.clone(), meta(), None, false).unwrap();
    f.nv_sign_all(&mut aa);
    for (tip, msg, raw) in vars_of(&aa) { assert_eq!(raw, v0_of(tip)); assert_eq!(msg[0], 0x80); }
    assert_eq!(vars_of(&aa).len(), bv.len());
    // a junk-free v0 / v1 wire split by the first byte
    assert_eq!(super::fastfire::wire_of(&[0x80, 1, 2], &[9; 64])[..2], [1, 9]);
    assert_eq!(super::fastfire::wire_of(&[0x81, 1, 2], &[9; 64])[..3], [0x81, 1, 2]);
}

/// the default probe variants' digest (the 4 lanes above, key 0x76.., the mint 0x76..79, nonces, 0.2 SOL, min_out u64::MAX, CU 120,000 x
/// 5,000,000): pinned so any change of the default bytes fails here (equal to dip75's formula, asserted above)
const DEFAULT_DIGEST16: &str = "8ccfe5ab8252184c";

fn twin(id: u64, pair: u64, first: bool) -> Twin {
    let mint = [0x46u8; 32];
    let mut sb = [0u8; 64];
    sb[0] = id as u8;
    let mut s2 = sb;
    s2[1] = 2;
    let pos = super::LivePos { mint, launch: arbx::snipe_build::launch_from_target(mint, [0xC1; 32]), dump_sig: "TRIG".into(), dump_slot: 500, dump_idx: 120, t_dump_rx: 1_000_000_000,
        dump_vsol: 0, dump_vtok: 0, score: 0.0, t_fire_ns: 1_002_000_000, buy_sig: bs58::encode(sb).into_string(), buy_sig_b: sb, route: "r".into(), leader: "L".into(), client: "C".into(),
        tips: 1000, spend: 200_000_000, min_out: u64::MAX, send_slot: 500, land: None, tokens: 0, sol_in: 0, buy_ok: None, exit: None, sell_land: None, pos: None,
        fired_at: std::time::Instant::now(), vars: vec![super::Var { sig: bs58::encode(sb).into_string(), sig_b: sb, tip: 1000, tip_acct: None, paths: vec!["nozomi".into()] },
            super::Var { sig: bs58::encode(s2).into_string(), sig_b: s2, tip: 0, tip_acct: None, paths: vec!["staked-rpc".into()] }], reg: false,
        lr1: Some(super::Lr1Pos { probe: true, id, hold: 1, cu: Some(5_000_000), logged: false, land: None, mid: None }) };
    Twin { id, pair, mode: Pair::V1, pos, fee_basis: 605_000, twin_first: first }
}

#[test]
fn dip76_pairs_join() {
    let mut p = Pairs::default();
    assert!(!p.any() && p.twin_of(&[0; 64]).is_none() && !p.shown(Pair::Off) && p.shown(Pair::V1));
    p.add(twin(11, 10, false));
    let mut s2 = [0u8; 64];
    s2[0] = 11;
    s2[1] = 2;
    assert!(p.any() && p.has_pair(10) && !p.has_pair(11));
    assert_eq!((p.twin_of(&{ let mut s = [0u8; 64]; s[0] = 11; s }), p.twin_of(&s2)), (Some(11), Some(11)), "every variant's signature");
    // same slot: the twin at +3, the base at +5 -> the twin first, difference -2
    assert!(p.side_done(10, false, Side { landed: Some((500, Some(125))), sig: "B".into(), err: Some("6042".into()) }).is_none(), "waits for the twin");
    let r = p.side_done(10, true, Side { landed: Some((500, Some(123))), sig: "T".into(), err: None }).unwrap();
    assert_eq!(r["ev"], "lr1_pair");
    assert_eq!((r["pair"].as_u64(), r["landed_first"].as_str(), r["twin_minus_base_idx"].as_i64()), (Some(10), Some("twin"), Some(-2)));
    assert_eq!((r["base"]["pos_after_trigger"].as_i64(), r["twin"]["pos_after_trigger"].as_i64(), r["written_first"].as_str()), (Some(5), Some(3), Some("base")));
    assert_eq!(r["recipe"], serde_json::json!(["base", "v1"]));
    assert!(!p.has_pair(10));
    // later slot vs same slot: the earlier slot first; only one landed; none landed; an unordered same slot (no index)
    p.add(twin(13, 12, true));
    p.side_done(12, true, Side { landed: Some((501, Some(3))), sig: "T".into(), err: None });
    assert_eq!(p.side_done(12, false, Side { landed: Some((500, Some(200))), sig: "B".into(), err: None }).unwrap()["landed_first"], "base");
    p.add(twin(15, 14, false));
    p.side_done(14, true, Side { landed: None, sig: "T".into(), err: None });
    assert_eq!(p.side_done(14, false, Side { landed: Some((500, Some(130))), sig: "B".into(), err: None }).unwrap()["landed_first"], "base");
    p.add(twin(17, 16, false));
    p.side_done(16, false, Side { landed: Some((500, None)), sig: "B".into(), err: None });
    let r = p.side_done(16, true, Side { landed: Some((500, Some(140))), sig: "T".into(), err: None }).unwrap();
    assert!(r["landed_first"].is_null() && r["twin_minus_base_idx"].is_null());
    assert_eq!((p.sent, p.joined, p.both, p.twin_ahead, p.base_ahead, p.unordered, p.only_base, p.only_twin, p.landed, p.not_landed), (4, 4, 3, 1, 2, 1, 1, 0, 3, 1));
    assert_eq!(p.diff_med(), Some(-2));
    // the poll takes a twin out of the watch
    assert!(p.take(11).is_some() && p.twin_of(&s2).is_none() && p.take(11).is_none());
    p.skip("no_nonce");
    let line = p.line(Pair::V1);
    assert!(line.contains("twins sent 4") && line.contains("twin first 1 base first 2") && line.contains("pair skips {no_nonce 1}") && line.contains("p50 -2"), "{line}");
    assert_eq!(p.json()["skips"]["no_nonce"], 1);
    // the side's pair fields
    let b = pair_json(10, Pair::V1, false, Some(11), Some(true), None);
    assert_eq!((b["side"].as_str(), b["recipe"].as_str(), b["tx_version"].as_str(), b["written_first"].as_str()), (Some("base"), Some("base"), Some("v0"), Some("twin")));
    let t = pair_json(10, Pair::V1, true, Some(11), Some(true), None);
    assert_eq!((t["side"].as_str(), t["recipe"].as_str(), t["tx_version"].as_str()), (Some("twin"), Some("v1"), Some("v1")));
    let a = pair_json(10, Pair::Aa, true, Some(11), Some(false), None);
    assert_eq!((a["recipe"].as_str(), a["tx_version"].as_str()), (Some("aa"), Some("v0")));
    let s = pair_json(10, Pair::V1, false, None, None, Some("no_nonce"));
    assert!(s["skip"] == "no_nonce" && s["twin_id"].is_null());
}

/// the lr1_probe record: a paired probe carries recipe and pair (and its copies); an unpaired one is dip75's record
#[test]
fn dip76_probe_record_pair_fields() {
    let t = twin(7_600_001, 7_600_000, false);
    note_send(7_600_001, send_desc("v1", None, 120_000, 5_000_000, vec![serde_json::json!({"sig": t.pos.buy_sig, "lanes": ["nozomi"], "tip": 1000})]), Some(605_000));
    note_pair(7_600_001, pair_json(7_600_000, Pair::V1, true, Some(7_600_001), Some(false), None));
    let r = super::lr1_probe_rec(&t.pos, 7_600_001, Some(500), Some(123), Some(605_000), Some("6042".into()), Some(1_040_000_000), "exec");
    assert_eq!((r["recipe"].as_str(), r["pair"]["id"].as_u64(), r["pair"]["side"].as_str(), r["pos_after_trigger"].as_i64()), (Some("v1"), Some(7_600_000), Some("twin"), Some(3)));
    assert_eq!(r["copies"][0]["landed"]["idx"], 123);
    assert_eq!(r["fee_basis"], 605_000);
    note_drop(7_600_001);
    let r = super::lr1_probe_rec(&t.pos, 7_600_001, Some(500), Some(123), None, None, None, "exec");
    assert!(r.get("pair").is_none() && r.get("recipe").is_none(), "{r}");
}
