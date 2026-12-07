//! dip67 GD: the pure module against REAL landed PumpSwap transactions and one real fleet graduation (testdata/dip67/pool_fixture.json:
//! public RPC getTransaction / getMultipleAccounts answers, cached, and the collector tape's lines of mint 7xeTJS.., 6 Dec 2026)
use super::*;
use crate::tx::b58 as b58k;

fn fx() -> serde_json::Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/dip67/pool_fixture.json");
    serde_json::from_slice(&std::fs::read(p).expect("testdata/dip67/pool_fixture.json")).unwrap()
}
fn hexd(s: &str) -> Vec<u8> { (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect() }
/// the PumpSwap instruction of a fixture tx: (data, [(key, signer, writable)])
fn pamm_ix(tx: &serde_json::Value) -> (Vec<u8>, Vec<(String, bool, bool)>) {
    let ix = tx["ixs"].as_array().unwrap().iter().find(|i| i["program"] == "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA" && i["accounts"].as_array().unwrap().len() > 5).unwrap();
    (hexd(ix["data"].as_str().unwrap()), ix["accounts"].as_array().unwrap().iter().map(|a| (a[0].as_str().unwrap().to_string(), a[1].as_bool().unwrap(), a[2].as_bool().unwrap())).collect())
}
fn metas(ix: &Ix) -> Vec<(String, bool, bool)> { ix.accounts.iter().map(|m| (b58k(&m.key), m.signer, m.writable)).collect() }
fn ev_of(tape_row: &serde_json::Value) -> Vec<Ev> { tape_events(&tape_row["ev"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect::<Vec<_>>()).iter().filter_map(|r| decode(r)).collect() }
fn row_by_sig<'a>(f: &'a serde_json::Value, pre: &str) -> &'a serde_json::Value { f["tape"].as_array().unwrap().iter().find(|d| d["sig"].as_str().unwrap().starts_with(pre)).unwrap() }

const MINT: &str = "7xeTJSZNQVB6oCbGb6UDozfRwiXRbzPs4tQKkLevpump";
const POOL: &str = "A9WLF4eLopk5Cv9P41LgcrznMEgHKqicbsBiTSgyHPXt";
const COIN_CREATOR: &str = "JkFDKuDx9VBZZduPoD8wEaKpPDSVnGkhmKMovi3YXEe";

#[test]
fn gd_addresses_match_the_real_pool() {
    let mint = pk(MINT);
    let k = PoolKeys::new(canonical_pool(&mint), mint, pk(COIN_CREATOR), *pda::TOKEN_2022);
    assert_eq!(b58k(&pool_authority(&mint)), "3ZTuY8wDpBe8hAAGrNFgq2y3WyXmwU8ad7GanKhvLFxN", "the CreatePool event's creator");
    assert_eq!(b58k(&k.pool), POOL, "canonical pool PDA");
    assert_eq!(b58k(&k.base_vault), "GZh1mfYgz4cDX9UoxewLAANkXiLLmi97JyyGHGSnG16w");
    assert_eq!(b58k(&k.quote_vault), "5D4HHLR8NNPY2j5bB2zzuto2wBFywJnkuD4ZiqZQorsk");
    assert_eq!(b58k(&k.cv_ata), "2SQWCMa5L9u8oBHJUvgAbUGWHNNSVd46dVjMRLqTFNjr");
    assert_eq!(b58k(&k.cv_auth), "2V88a6fsJcsD3Pvukfhic1U4AoNt5jp32K9kJkfeCHKh");
    assert_eq!(b58k(&k.v2), "G5ggUaZr7wSJcXc4BBty7Vevszr2YKDbymA7d5358Loc");
    assert_eq!(b58k(&uva(&pk("C6dNCFFqUppyUaPiojLctSxVmjCppsjMCJ58gwfqeeeG"))), "DYj8SFEPRRuz43LVygN2TDVGFdfwACHyTHY92bTpMDyD");
    // the pool account (fetched later than the trades): its keys and the virtual quote at @245
    let f = fx();
    use base64::Engine as _;
    let d = base64::engine::general_purpose::STANDARD.decode(f["accounts"][POOL].as_str().unwrap()).unwrap();
    assert_eq!(d.len(), 301);
    assert_eq!(&d[43..75], &mint[..]);
    assert_eq!(&d[211..243], &pk(COIN_CREATOR)[..]);
    let vq = i128::from_le_bytes(d[245..261].try_into().unwrap());
    assert!((17_500_000_000..17_700_000_000).contains(&vq), "V {vq}");
    // GlobalConfig's lists = the built-in fallback
    let g = base64::engine::general_purpose::STANDARD.decode(f["accounts"]["ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"].as_str().unwrap()).unwrap();
    assert_eq!(Recipients::from_global(&g).unwrap(), Recipients::default());
}

#[test]
fn gd_buy_and_sell_builders_equal_real_landed_txs() {
    let f = fx();
    let mint = pk(MINT);
    let k = PoolKeys::new(pk(POOL), mint, pk(COIN_CREATOR), *pda::TOKEN_2022);
    // the BUY: a real landed buy_exact_quote_in (0.5 SOL) in the slot of his sell; its recipients forced (the program takes any listed one)
    let (data, acc) = pamm_ix(&f["buy_eqi"]);
    let user = pk("C6dNCFFqUppyUaPiojLctSxVmjCppsjMCJ58gwfqeeeG");
    let rc = Recipients { protocol: vec![pk(&acc[9].0)], buyback: vec![pk(&acc[24].0)] };
    assert!(Recipients::default().protocol.contains(&pk(&acc[9].0)) && Recipients::default().buyback.contains(&pk(&acc[24].0)));
    let spend = u64::from_le_bytes(data[8..16].try_into().unwrap());
    let min_out = u64::from_le_bytes(data[16..24].try_into().unwrap());
    let ix = buy_ix(&k, user, &rc, spend, min_out);
    // the global volume accumulator: writable in this tx, read-only in the real exact-out buy of the same slot (5tnNniF4): the
    // program does not write it; ours is read-only
    let mut want = acc.clone();
    want[19].2 = false;
    assert_eq!(metas(&ix), want, "buy account list");
    assert_eq!(ix.data, data, "buy data (disc, spend, min_out, track_volume 1)");
    assert_eq!(ix.data.len(), 25);
    let (_, acc2) = pamm_ix(&f["buy_exact_out"]);
    assert!(!acc2[19].2 && acc2[19].0 == "C2aFPdENg4A2HQsmrd5rTw5TaYBX5Ku887cWjbFKtZpw", "a landed buy names the global volume accumulator read-only");
    // the failed one: same layout, error 6040 = our cap's error
    let (d3, acc3) = pamm_ix(&f["buy_eqi_fail"]);
    assert_eq!(&d3[..8], &DISC_BUY_EXACT_QUOTE_IN);
    assert_eq!(acc3.len(), 26);
    assert_eq!(f["buy_eqi_fail"]["err"]["InstructionError"][1]["Custom"], ERR_BUY_CAP);
    assert!(f["buy_eqi_fail"]["logs"].as_array().unwrap().iter().any(|l| l.as_str().unwrap().contains("BuySlippageBelowMinBaseAmountOut")));
    // the SELL: his own landed graduation sell
    let (data, acc) = pamm_ix(&f["his_sell"]);
    let user = pk(FLEET[0]);
    let rc = Recipients { protocol: vec![pk(&acc[9].0)], buyback: vec![pk(&acc[22].0)] };
    let tokens = u64::from_le_bytes(data[8..16].try_into().unwrap());
    let minq = u64::from_le_bytes(data[16..24].try_into().unwrap());
    let ix = sell_ix(&k, user, &rc, tokens, minq);
    assert_eq!(metas(&ix), acc, "sell account list");
    assert_eq!(ix.data, data, "sell data");
    // the sibling's sell of the same slot: same layout
    let (_, accw) = pamm_ix(&f["wdk_sell"]);
    let ixw = sell_ix(&k, pk(FLEET[1]), &Recipients { protocol: vec![pk(&accw[9].0)], buyback: vec![pk(&accw[22].0)] }, 1, 1);
    assert_eq!(metas(&ixw), accw);
    // the whole buy tx: create (non-idempotent) then the WSOL wrap then the buy then the WSOL close
    let g = build::Ix { program: pk("L2TExMFKdjpN9kozasaurPirfHy9P8sbXoAN1qA3S95"), accounts: vec![], data: vec![15, 0, 0] };
    let v = buy_tx_ixs(&k, user, &Recipients::default(), 100_000_000, 7, 160_000, 1_000, Some(g));
    let progs: Vec<String> = v.iter().map(|i| b58k(&i.program)).collect();
    assert_eq!(progs, ["ComputeBudget111111111111111111111111111111", "ComputeBudget111111111111111111111111111111", "L2TExMFKdjpN9kozasaurPirfHy9P8sbXoAN1qA3S95",
        "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL", "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL", "11111111111111111111111111111111", "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA",
        "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA", "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"]);
    assert_eq!(v[3].data, vec![0], "the base account's create is NOT idempotent (the double-fill guard)");
    assert_eq!(v[4].data, vec![1]);
    assert_eq!(b58k(&v[3].accounts[1].key), b58k(&pda::ata(&user, &mint, &pda::TOKEN_2022)));
    let sv = sell_tx_ixs(&k, user, &Recipients::default(), 5, 1, 120_000, 1_000, true);
    assert_eq!(sv.len(), 6);
    assert_eq!(sv[5].data, vec![9]);
    // compiled, the buy fits one packet with a tip transfer and room for a lookup-free v0 message
    let mut with_tip = vec![build::transfer_ix(user, pk("speede8xCcUq2Tiv1efXeTuE3k9TDNq8TnGKaKSc6J4"), 1_000_000)];
    with_tip.extend(v.clone());
    let msg = build::compile_v0(user, &with_tip, [7u8; 32], &[], &[]).unwrap();
    let raw = build::sign(&msg, &ed25519_dalek::SigningKey::from_bytes(&[9u8; 32]));
    assert!(raw.len() <= 1232, "buy tx {} bytes", raw.len());
}

#[test]
fn gd_events_decode_as_the_chain_reports() {
    let f = fx();
    let r = row_by_sig(&f, "5Z9S7xCb");
    let Ev::Pool(e) = ev_of(r).into_iter().next().unwrap() else { panic!() };
    assert!(!e.buy && b58k(&e.user) == FLEET[0] && b58k(&e.pool) == POOL && b58k(&e.coin_creator) == COIN_CREATOR);
    assert_eq!((e.base, e.pool_base, e.pool_quote, e.quote, e.quote_lp, e.user_quote), (6363388623395, 213881404394511, 64659130156, 2375451599, 2374976508, 2345758453));
    assert_eq!((e.lp_bps, e.proto_bps, e.cr_bps, e.fee_bps()), (2, 93, 30, 125));
    assert_eq!(e.user_base, e.base, "he sold his whole balance");
    assert_eq!(e.user_quote, e.quote - e.lp_fee - e.proto_fee - e.cr_fee);
    // V read back from his sell: the pool account's own V of that time to a few lamports (both his sell and the next buy agree)
    let v = implied_vq(&e).unwrap();
    let Ev::Pool(b) = ev_of(row_by_sig(&f, "2ut3hKRE")).into_iter().next().unwrap() else { panic!() };
    assert!(b.buy && b.exact_in());
    assert_eq!(b.user_sol(), 500_000_000);
    let vb = implied_vq(&b).unwrap();
    assert!((v - vb).abs() < 2.0, "V {v} vs {vb}");
    // CreatePool
    let c = ev_of(row_by_sig(&f, "3WcpoMZY")).into_iter().find_map(|x| if let Ev::Create(c) = x { Some(c) } else { None }).unwrap();
    assert_eq!((b58k(&c.pool).as_str(), b58k(&c.base_mint).as_str(), c.index, c.quote, c.mayhem()), (POOL, MINT, 0, 85343135654, false));
    assert_eq!(b58k(&c.creator), b58k(&pool_authority(&pk(MINT))));
}

/// THE POOL PRICE vs every real trade of the pool's first 450 slots: each trade predicted from what was known BEFORE it (the previous
/// event's after-state: its virtual quote Q + V, the event's own base reserve), kappa = sum real / sum predicted. MEASURED here: between
/// trades the program moves lamports into the quote vault and lowers V by the same amount (Q + V, the price, unchanged): the
/// continuity that holds is Q + V's, not Q's
#[test]
fn gd_pool_math_vs_real_trades() {
    let f = fx();
    let mut prev: Option<PoolSt> = None;
    let (mut n, mut real, mut pred, mut worst, mut cont_ok, mut cont_n, mut q_moves) = (0u64, 0f64, 0f64, 0f64, 0u64, 0u64, 0u64);
    let (mut vmin, mut vmax, mut zero_fee) = (f64::MAX, 0f64, 0u64);
    for d in f["tape"].as_array().unwrap() {
        if d["ok"] != true { continue; }
        for ev in ev_of(d) {
            let Ev::Pool(e) = ev else { continue };
            if b58k(&e.pool) != POOL { continue; }
            let v = implied_vq(&e).unwrap();
            if let Some(p) = prev.filter(|p| p.base == e.pool_base) {
                cont_n += 1;
                let qv_now = e.pool_quote as f64 + v;
                // the rounding of a small trade's read-back V: |dQv| / Qv up to ~6e-7 (MEASURED)
                if ((qv_now - (p.quote as f64 + p.vq as f64)) / qv_now).abs() < 2e-6 { cont_ok += 1; }
                if e.pool_quote != p.quote { q_moves += 1; }
                // what the engine knew: the previous after-state's Q + V (the trade's own fee bps: a few trades pay none)
                let st = PoolSt { lp: e.lp_bps, proto: e.proto_bps, cr: e.cr_bps, ..p };
                let (q_real, q_pred) = if !e.buy {
                    (e.quote as f64, ((st.quote as u128 + st.vq as u128) * e.base as u128 / (st.base as u128 + e.base as u128)) as f64)
                } else if e.exact_in() {
                    (e.base as f64, st.buy_out(e.quote).unwrap_or(0) as f64)
                } else {
                    (e.quote as f64, ((st.quote as u128 + st.vq as u128) * e.base as u128).div_ceil(st.base as u128 - e.base as u128) as f64)
                };
                n += 1; real += q_real; pred += q_pred;
                if (q_real / q_pred - 1.0).abs() > worst { worst = (q_real / q_pred - 1.0).abs(); }
                if e.fee_bps() == 0 { zero_fee += 1; }
            }
            vmin = vmin.min(v); vmax = vmax.max(v);
            prev = Some(PoolSt::after(&e, DEFAULT_VQ));
        }
    }
    let kappa = real / pred;
    eprintln!("GD pool math: {n} real trades predicted from the state before them, kappa {kappa:.7}, worst |real/pred - 1| {worst:.2e}; Q + V continuity {cont_ok}/{cont_n} (the vault Q itself moved between trades {q_moves} times); V {vmin:.0}..{vmax:.0}; fee-free trades {zero_fee}");
    assert!(n > 1_000, "{n}");
    assert!((kappa - 1.0).abs() < 1e-5, "kappa {kappa}");
    assert!(worst < 1e-4, "worst {worst}");
    assert!(cont_ok as f64 >= 0.99 * cont_n as f64, "continuity {cont_ok}/{cont_n}");
}

#[test]
fn gd_amm_pnl_is_the_studys() {
    // sim6_lib.amm_pnl(80.0, 84.0, 1.0, 0.0125) and (80, 78, 0.1) computed by the study's Python
    let a = amm_pnl(80.0, 84.0, 1.0, 0.0125);
    let b = amm_pnl(80.0, 78.0, 0.1, 0.0125);
    let py = |q0: f64, q1: f64, s: f64, fee: f64| { let sin = s * (1.0 - fee); let q = q1 + sin; (q - q * q0 * (q0 + sin) / (q0 * (q0 + sin) + q * sin)) * (1.0 - fee) - s };
    assert!((a - py(80.0, 84.0, 1.0, 0.0125)).abs() < 1e-15 && (b - py(80.0, 78.0, 0.1, 0.0125)).abs() < 1e-15);
    assert!(a > 0.07 && a < 0.08, "{a}");
    assert!(b < 0.0, "{b}");
    // the cap: a buy at the state 5% above refuses with the min out, at 4% above it fills
    let st = PoolSt { base: 220_000_000_000_000, quote: 62_000_000_000, vq: 17_558_203_519, lp: 2, proto: 93, cr: 30 };
    let mo = min_out_at_cap(&st, 100_000_000, 1.05).unwrap();
    assert!(st.at_price(1.04).buy_out(100_000_000).unwrap() >= mo);
    assert!(st.at_price(1.06).buy_out(100_000_000).unwrap() < mo);
    assert!((st.at_price(1.05).price() / st.price() - 1.05).abs() < 1e-6);
}

/// THE CORE on the real graduation: the fleet's curve buys -> bags; the migration -> the pool followed; DdM sells (both hold: wait),
/// wdk sells in the same slot -> ONE trigger at wdk's sell; the paper closes after +400
#[test]
fn gd_core_on_the_real_graduation() {
    let f = fx();
    let mut c = Core::new(Params::default());
    let mut outs = Vec::new();
    let mut last_slot = 0;
    for d in f["tape"].as_array().unwrap() {
        if d["ok"] != true { continue; }
        let pos = (d["s"].as_u64().unwrap(), d["i"].as_u64().unwrap() as u32);
        if pos.0 > last_slot { outs.extend(c.slot(pos.0)); last_slot = pos.0; }
        let sig: [u8; 64] = bs58::decode(d["sig"].as_str().unwrap()).into_vec().unwrap().try_into().unwrap();
        let pump_tx = d["progs"].as_array().unwrap().iter().any(|p| p == "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P");
        for raw in tape_events(&d["ev"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect::<Vec<_>>()) {
            if let Some(t) = crate::dip::trade_event_raw(&raw) { outs.extend(c.curve_trade(&t.mint, &t.user, t.buy, t.tok, t.vsol, t.vtok, pos.0)); continue; }
            match decode(&raw) { Some(Ev::Create(cp)) => outs.extend(c.create_pool(pos, &cp, pump_tx, *pda::TOKEN_2022)), Some(Ev::Pool(e)) => outs.extend(c.pool_event(pos, &sig, &e)), None => {} }
        }
    }
    outs.extend(c.slot(last_slot + 500));
    let recs: Vec<serde_json::Value> = outs.iter().map(|o| match o { Out::Rec(r) => r.clone(), Out::Trig(t) => t.rec.clone() }).collect();
    let by = |ev: &str| recs.iter().filter(|r| r["ev"] == ev).cloned().collect::<Vec<_>>();
    let grads = by("gd_grad");
    assert_eq!(grads.len(), 1, "{recs:?}");
    assert_eq!(grads[0]["pool"], POOL);
    let trig = by("gd_trigger");
    assert_eq!(trig.len(), 1, "{trig:?}");
    let t = &trig[0];
    assert_eq!((t["slot"].as_u64(), t["idx"].as_u64(), t["who"].as_str()), (Some(478460583), Some(100), Some("ssssswdk")), "the LATER of the two sells (both held)");
    assert_eq!((t["pass"].as_bool(), t["waited"].as_bool(), t["ds"].as_u64()), (Some(true), Some(true), Some(1)));
    assert!(t["sell_sol"].as_f64().unwrap() > 1.0);
    let pp = by("gd_paper");
    assert_eq!(pp.len(), 1);
    assert_eq!(pp[0]["rows"].as_array().unwrap().len(), ROWS.len());
    assert_eq!(pp[0]["marks"].as_array().unwrap().len(), MARKS.len());
    eprintln!("trigger {t}\npaper {}", pp[0]);
    assert!(by("gd_arm").len() == 1);
}

/// the trigger rules on scripted events (no chain data needed)
#[test]
fn gd_core_rules() {
    let (ddm, wdk) = (pk(FLEET[0]), pk(FLEET[1]));
    let mint = [0x11u8; 32];
    let pool = [0x22u8; 32];
    let cp = CreatePool { index: 0, creator: pool_authority(&mint), base_mint: mint, quote_mint: *WSOL, base: 206_000_000_000_000, quote: 85_000_000_000, pool, coin_creator: [3; 32], tail: vec![0; 11] };
    let sell = |user: Pk, sol: u64, pb: u64, pq: u64| PoolEv { buy: false, pool, user, base: 6_000_000_000_000, limit: 0, user_base: 6_000_000_000_000, pool_base: pb, pool_quote: pq,
        quote: sol + sol / 80, lp_bps: 2, lp_fee: 0, proto_bps: 93, proto_fee: 0, quote_lp: sol, user_quote: sol, proto_recipient: [0; 32], coin_creator: [3; 32], cr_bps: 30, cr_fee: 0 };
    let buy = |pb: u64, pq: u64| PoolEv { buy: true, user: [9; 32], user_base: 0, quote: 300_000_000, user_quote: 296_000_000, quote_lp: 296_000_000, ..sell([9; 32], 0, pb, pq) };
    let trigs = |o: &[Out]| o.iter().filter_map(|x| if let Out::Trig(t) = x { Some(t.clone()) } else { None }).collect::<Vec<_>>();
    let setup = |bag_ddm: u64, bag_wdk: u64| {
        let mut c = Core::new(Params::default());
        if bag_ddm > 0 { c.curve_trade(&mint, &ddm, true, bag_ddm, 90_000_000_000, 400_000_000_000_000, 100); }
        if bag_wdk > 0 { c.curve_trade(&mint, &wdk, true, bag_wdk, 95_000_000_000, 380_000_000_000_000, 101); }
        let a = c.curve_trade(&mint, &[7; 32], true, 1, 115_000_000_000, 279_000_000_000_000, 150);
        assert!(matches!(a.first(), Some(Out::Rec(r)) if r["ev"] == "gd_arm"), "GD-P arm at completion: {a:?}");
        // the completion follows the CANONICAL pool (a real mint's PDA; the scripted pool key is not it): the CreatePool follows ours
        assert!(a.iter().any(|o| matches!(o, Out::Rec(r) if r["ev"] == "gd_grad" && r["src"] == "complete")), "{a:?}");
        let o = c.create_pool((200, 5), &cp, true, *pda::TOKEN_2022);
        assert!(c.follows(&pool), "{o:?}");
        c.pool_event((201, 3), &[1; 64], &buy(206_000_000_000_000, 85_000_000_000));
        c
    };
    // 1. DdM alone (wdk holds nothing): the trigger at his sell
    let mut c = setup(5, 0);
    let t = trigs(&c.pool_event((202, 50), &[2; 64], &sell(ddm, 2_400_000_000, 205_000_000_000_000, 85_300_000_000)));
    assert_eq!(t.len(), 1);
    assert!(t[0].pass && t[0].ds == 1 && t[0].wallet == 0 && !t[0].waited);
    // a second fleet sell on the same pool: nothing more
    assert!(trigs(&c.pool_event((202, 60), &[3; 64], &sell(ddm, 2_400_000_000, 205_000_000_000_000, 83_000_000_000))).is_empty());
    // 2. both hold: DdM sells -> wait; wdk sells -> the trigger (waited)
    let mut c = setup(5, 5);
    assert!(trigs(&c.pool_event((202, 50), &[2; 64], &sell(ddm, 2_400_000_000, 205_000_000_000_000, 85_300_000_000))).is_empty());
    let t = trigs(&c.pool_event((203, 7), &[4; 64], &sell(wdk, 2_000_000_000, 211_000_000_000_000, 83_000_000_000)));
    assert!(t.len() == 1 && t[0].wallet == 1 && t[0].waited && t[0].pass && t[0].ds == 2);
    // 3. both hold, the other never sells: the wait expires (a record, no trigger)
    let mut c = setup(5, 5);
    c.pool_event((202, 50), &[2; 64], &sell(ddm, 2_400_000_000, 205_000_000_000_000, 85_300_000_000));
    let o = c.slot(215);
    assert!(o.iter().any(|x| matches!(x, Out::Rec(r) if r["why"] == "wait_expired")) && trigs(&o).is_empty());
    // 4. too late (ds 7): no trigger
    let mut c = setup(5, 0);
    assert!(trigs(&c.pool_event((208, 1), &[2; 64], &sell(ddm, 2_400_000_000, 205_000_000_000_000, 85_300_000_000))).is_empty());
    assert_eq!(c.c.late_sells, 1);
    // 5. a bag under 1 SOL: the trigger is recorded, not passed
    let mut c = setup(5, 0);
    let t = trigs(&c.pool_event((202, 50), &[2; 64], &sell(ddm, 600_000_000, 205_000_000_000_000, 85_300_000_000)));
    assert!(t.len() == 1 && !t[0].pass && t[0].why == "small_bag");
    // 6. not a fleet bag mint: no pool followed
    let mut c = Core::new(Params::default());
    assert!(c.create_pool((200, 5), &cp, true, *pda::TOKEN_2022).is_empty() && !c.follows(&pool));
    // 7. a CreatePool outside a migration tx (no pump): not followed
    let mut c = Core::new(Params::default());
    c.curve_trade(&mint, &ddm, true, 5, 90_000_000_000, 400_000_000_000_000, 100);
    assert!(c.create_pool((200, 5), &cp, false, *pda::TOKEN_2022).is_empty());
    // 8. the paper closes once +400 passed, with every row and mark
    let mut c = setup(5, 0);
    c.pool_event((202, 50), &[2; 64], &sell(ddm, 2_400_000_000, 205_000_000_000_000, 85_300_000_000));
    assert_eq!(c.open_papers(), 1);
    c.pool_event((210, 3), &[5; 64], &buy(211_000_000_000_000, 82_900_000_000));
    assert!(c.slot(400).iter().all(|o| !matches!(o, Out::Rec(r) if r["ev"] == "gd_paper")));
    let o = c.slot(605);
    let p = o.iter().find_map(|x| if let Out::Rec(r) = x { (r["ev"] == "gd_paper").then(|| r.clone()) } else { None }).unwrap();
    assert_eq!(c.open_papers(), 0);
    assert_eq!(p["rows"][0]["row"], "pre");
    assert_eq!(p["rows"].as_array().unwrap().len(), 6);
}

/// GD's feed decoder: a Yellowstone update -> the PumpSwap event payloads (inner instructions of PumpSwap carrying Anchor's event-CPI
/// tag), signer, failure code and failing instruction; a tx without a PumpSwap event that succeeded -> nothing
#[test]
fn gd_feed_decodes_the_event_cpi() {
    use crate::feeds::grpc::{gd_tx, PbInnerIx, PbInnerIxs, PbMessage, PbMeta, PbTransaction, PbTxError, TxInfo, UpdateTx};
    let f = fx();
    let r = row_by_sig(&f, "5Z9S7xCb");
    let ev: Vec<u8> = tape_events(&[r["ev"][0].as_str().unwrap().to_string()]).remove(0);
    let user = pk(FLEET[0]);
    let keys: Vec<Vec<u8>> = vec![user.to_vec(), pk(POOL).to_vec(), PUMPSWAP.to_vec(), EVENT_AUTHORITY.to_vec()];
    let mut data = EV_CPI.to_vec(); data.extend(&ev);
    let mk = |err: Option<Vec<u8>>, inner: Vec<PbInnerIx>| UpdateTx { slot: 478460583, bank_id: 0, transaction: Some(TxInfo { signature: vec![9u8; 64], is_vote: false, index: 99,
        transaction: Some(PbTransaction { signatures: vec![vec![9u8; 64]], message: Some(PbMessage { account_keys: keys.clone(), ..Default::default() }) }),
        meta: Some(PbMeta { err: err.map(|e| PbTxError { err: e }), fee: 1_705_001, inner_instructions: vec![PbInnerIxs { index: 6, instructions: inner }], ..Default::default() }) }) };
    let x = gd_tx(mk(None, vec![PbInnerIx { program_id_index: 2, accounts: vec![3], data: data.clone(), stack_height: Some(2) },
        PbInnerIx { program_id_index: 1, accounts: vec![], data: vec![1, 2, 3], stack_height: Some(2) }]), 7).unwrap();
    assert!(x.ok && x.signer == user && x.idx == 99 && x.slot == 478460583 && x.fee == 1_705_001 && x.evs.len() == 1 && !x.pump && x.keys.is_empty());
    assert!(matches!(decode(&x.evs[0]), Some(Ev::Pool(p)) if p.user == user && !p.buy));
    // a successful tx without a PumpSwap event: nothing
    assert!(gd_tx(mk(None, vec![]), 7).is_none());
    // a failed one: InstructionError(3, Custom(6040)) -> code 6040 at instruction 3
    let mut e = 8u32.to_le_bytes().to_vec(); e.push(3); e.extend(25u32.to_le_bytes()); e.extend(6040u32.to_le_bytes());
    let x = gd_tx(mk(Some(e), vec![]), 7).unwrap();
    assert!(!x.ok && x.err == Some(6040) && x.err_ix == Some(3) && x.evs.is_empty());
}
