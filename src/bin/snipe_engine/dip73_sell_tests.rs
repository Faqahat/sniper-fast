// =====================================================================================================================
// dip73 SELL PROFILE: the sell side (snipe_engine.rs sell_presend_fan_t73 / sell73_fan / tips_for_t73 / sell73_suffix).
// THE RULE: no profile (s73 None) = dip72's sell byte for byte (the same fan, the same transaction but for the rotating tip account);
// a profile ADDS its lanes after the run's (sell path, --sell-fanout, fallback), each once, with its own tip for an ADDED lane only, a
// lane over its rate budget left out (never waited for), the tx-size rule dropping the added lanes first; no RPC on the way (M4-1).
// =====================================================================================================================
use super::*;

async fn paths() -> Arc<send::Paths> {
    // flashblock takes its key as a header (token_env; a test value, never sent: nothing is sent here) over https
    std::env::set_var("ARB_TEST_DIP73_KEY", "t73-not-a-key");
    let toml_of = |s: &str| -> config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![
        toml_of("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\n"),
        toml_of("name = \"nozomi\"\nkind = \"nozomi\"\nurl = \"http://127.0.0.1:1/?c=t73\"\ntip_lamports = 1000000\n"),
        toml_of("name = \"helius-swqos\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 200000\n"),
        toml_of("name = \"flashblock-ps\"\nkind = \"flash-block\"\nurl = \"https://127.0.0.1:1/\"\ntoken_env = \"ARB_TEST_DIP73_KEY\"\ntip_lamports = 100000\n"),
        toml_of("name = \"speedlanding-ps\"\nkind = \"speed-landing\"\nurl = \"http://127.0.0.1:1/sendTx?apikey=t73\"\ntip_lamports = 1000000\nmax_per_sec = 1\n"),
    ];
    send::Paths::new(&pcs, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap().0
}
fn names(p: &SellTx) -> Vec<String> { p.fan.iter().map(|x| x.name.clone()).collect() }
/// the transaction's instructions but the tip transfers' destination accounts (each path's tip account rotates per build)
fn shape(raw: &[u8]) -> Vec<(Pk, Vec<u8>)> {
    let (t, _) = arbx::tx::parse_wire(raw).unwrap();
    t.ixs.iter().map(|ix| (t.keys[ix.program as usize], ix.data.clone())).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip73_sell_fan_absent_is_dip72_and_profile_adds() {
    let _g = super::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let user = key.verifying_key().to_bytes();
    let ps = paths().await;
    let (staked, noz, hel, fbps, slps) = (ps.list[0].clone(), ps.list[1].clone(), ps.list[2].clone(), ps.list[3].clone(), ps.list[4].clone());
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([3u8; 32], Instant::now(), 1_000));
    let launch = snipe_build::launch_from_target([0x5Au8; 32], [0x6Bu8; 32]);
    let ixs = snipe_build::sell_message_ixs(user, &launch, 123_456, 0, 120_000, 5_000_000, false);
    RPC_TRAP.store(true, Ordering::SeqCst); // M4-1: nothing on this path may read the chain
    // 1. absent: the same fan and the same transaction as dip72's sell_presend_fan_t (with and without the low tip / a fan-out)
    for (fan, low) in [(vec![], None), (vec![hel.clone()], None), (vec![hel.clone()], Some(10_000u64))] {
        let a = sell_presend_fan_t(&key, user, &staked, &fan, Some(&noz), &ixs, Duration::from_secs(20), low).ok().unwrap();
        let b = sell_presend_fan_t73(&key, user, &staked, &fan, Some(&noz), &ixs, Duration::from_secs(20), low, None).ok().unwrap();
        assert_eq!(names(&a), names(&b));
        assert_eq!((a.raw.len(), a.meta.tips, shape(&a.raw)), (b.raw.len(), b.meta.tips, shape(&b.raw)), "absent = dip72's bytes but the rotating tip account");
        assert!(b.x_left.is_empty());
    }
    // 2. a profile: flashblock-ps (its own tip) + nozomi (already the fallback: not twice, keeps its own tip) + speedlanding-ps at 1.5M
    let s = Sell73 { name: "fdps".into(), lanes: vec![fbps.clone(), noz.clone(), slps.clone()], tips: vec![("speedlanding-ps".into(), 1_500_000), ("nozomi".into(), 3_000_000)], cu_price: None };
    let x = sell_presend_fan_t73(&key, user, &staked, &[hel.clone()], Some(&noz), &ixs, Duration::from_secs(20), None, Some(&s)).ok().unwrap();
    assert_eq!(names(&x), vec!["staked-rpc", "helius-swqos", "nozomi", "flashblock-ps", "speedlanding-ps"], "the run's lanes first, the added ones after, each once");
    assert_eq!(x.meta.tips, 200_000 + 1_000_000 + 100_000 + 1_500_000, "helius 200k, nozomi its OWN 1M (not added: no override), flashblock 100k, speedlanding the profile's 1.5M");
    for p in [&hel, &noz, &fbps, &slps] { assert!(p.check(&x.raw).is_ok(), "{} finds its tip", p.name); }
    let (t, _) = arbx::tx::parse_wire(&x.raw).unwrap();
    assert!(t.ixs.iter().any(|ix| ix.data.starts_with(&snipe_build::SELL_V3_DISC)), "the sell itself");
    assert!(x.raw.len() <= 1232);
    // 3. a lane over its rate budget is left out of this send (never waited for); the next send takes it again once there is room
    assert!(slps.fast_budget(), "take speedlanding-ps's one slot of this second");
    let y = sell_presend_fan_t73(&key, user, &staked, &[hel.clone()], Some(&noz), &ixs, Duration::from_secs(20), None, Some(&s)).ok().unwrap();
    assert_eq!(names(&y), vec!["staked-rpc", "helius-swqos", "nozomi", "flashblock-ps"]);
    assert_eq!(y.x_left, vec!["speedlanding-ps".to_string()]);
    assert_eq!(sell73_suffix(&s, &y.fan, &y.x_left), " profile=fdps added=flashblock-ps+nozomi left_out=speedlanding-ps");
    // 4. the pure fan rule
    let (f, left, ovr) = sell73_fan(&[staked.clone(), noz.clone()], &Sell73 { name: "x".into(), lanes: vec![noz.clone(), fbps.clone()], tips: vec![("flashblock-ps".into(), 200_000)], cu_price: None });
    assert_eq!((f.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), left.len(), ovr), (vec!["staked-rpc", "nozomi", "flashblock-ps"], 0, vec![("flashblock-ps".to_string(), 200_000)]));
    // 5. the low tip (dip55) still lowers the run's lanes, never an added lane's override
    let z = sell_presend_fan_t73(&key, user, &staked, &[hel.clone()], Some(&noz), &ixs, Duration::from_secs(20), Some(10_000), Some(&Sell73 { name: "f".into(), lanes: vec![fbps.clone()], tips: vec![("flashblock-ps".into(), 300_000)], cu_price: None })).ok().unwrap();
    assert_eq!(z.meta.tips, 10_000 + 1_000_000 + 300_000, "helius low 10k, nozomi at its minimum 1M, flashblock the profile's 300k");
    assert_eq!(lat::tips_for_t73(&z.fan, Some(10_000), &[]).iter().map(|t| t.1).collect::<Vec<_>>(), lat::tips_for_t(&z.fan, Some(10_000)).iter().map(|t| t.1).collect::<Vec<_>>(), "no override: tips_for_t (the tip accounts rotate per call)");
    RPC_TRAP.store(false, Ordering::SeqCst);
}
