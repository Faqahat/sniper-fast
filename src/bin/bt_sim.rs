// dip57 BT pre-live check, OFFLINE HALF (builds bytes, talks to nothing): the engine's own BT try (presend_live::attempt_ixs: CU
// limit / price, the Lighthouse slot deadline, the non-idempotent Token-2022 ATA create, the WSOL ATA, the pump buy) with the
// BT limit (presend_live::limit_min_out(reference, spend, fr, 0.0784) = "curve <= 0.96 x the close") and the engine's own sell
// (snipe_build::sell_ix) for a standard pump token, as UNSIGNED transactions (one zeroed signature) for `simulateTransaction` with
// sigVerify false. ops/strategies/bt/bt_sim.py does the read-only RPC half.
//
// usage: bt_sim --curve --mint MINT                                   -> the bonding curve's address
//        bt_sim --ata --payer PUBKEY --mint MINT                      -> the payer's Token-2022 associated account of the mint
//        bt_sim --payer PUBKEY --mint MINT --creator CREATOR --spend LAMPORTS --deadline SLOT (--ref-vsol V --ref-vtok T | --min-out N)
//               [--cu-limit 110000] [--cu-price 1000] [--roundtrip --amount TOKENS|min --min-sol LAMPORTS]
//        bt_sim --sell --payer HOLDER --mint MINT --creator CREATOR --amount TOKENS --min-sol LAMPORTS
// prints one line: base64 of [1][64 zero bytes][v0 message], then (a try) the min tokens out and the limit level it carries
use arbx::{bt, build, presend_live as pl, snipe_build};
use base64::Engine as _;

fn main() -> anyhow::Result<()> {
    let argv: Vec<String> = std::env::args().collect();
    let has = |f: &str| argv.iter().any(|x| x == f);
    let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
    let pk = |f: &str| -> anyhow::Result<[u8; 32]> { let s = arg(f).ok_or_else(|| anyhow::anyhow!("{f} needed"))?; bs58::decode(&s).into_vec()?.try_into().map_err(|_| anyhow::anyhow!("{f}: not a 32-byte key")) };
    let num = |f: &str, d: u64| arg(f).and_then(|s| s.parse::<u64>().ok()).unwrap_or(d);
    let mint = pk("--mint")?;
    if has("--curve") { println!("{}", bs58::encode(snipe_build::bonding_curve(&mint)).into_string()); return Ok(()); }
    let payer = pk("--payer")?;
    if has("--ata") { println!("{}", bs58::encode(snipe_build::assoc_user(&payer, &mint)).into_string()); return Ok(()); }
    // a standard launch (create_v2, vanilla): what the engine's launch_refusal lets BT arm on
    let l = snipe_build::launch_from_target(mint, pk("--creator")?);
    let mut note = String::new();
    let ixs = if has("--sell") {
        vec![build::cu_limit_ix(num("--cu-limit", 100_000) as u32), build::cu_price_ix(num("--cu-price", 0)), snipe_build::sell_ix(payer, &l, num("--amount", 0), num("--min-sol", 0))]
    } else {
        let spend = num("--spend", 350_000_000);
        // THE BT LIMIT: min tokens out for the reference (the close) at a price drop of 0.0784, fee rate 0.0125 (src/bt.rs)
        let (min_out, level) = match (arg("--ref-vsol"), arg("--ref-vtok")) {
            (Some(v), Some(t)) => { let (m, _, lv) = pl::limit_min_out(v.parse()?, t.parse()?, spend, bt::FEE, bt::DROP_PRICE).ok_or_else(|| anyhow::anyhow!("untradeable reference"))?; (m, lv) }
            _ => (num("--min-out", 1), 0),
        };
        note = format!(" {min_out} {level}");
        // the engine's slot deadline (Lighthouse AssertSysvarClock slot <= deadline; the disc is probed at the engine's start: 15 today)
        let mut d = vec![num("--guard-disc", 15) as u8, 0, 0];
        d.extend(num("--deadline", 0).to_le_bytes());
        d.push(5);
        let guard = build::Ix { program: arbx::tx::pk("L2TExMFKdjpN9kozasaurPirfHy9P8sbXoAN1qA3S95"), accounts: vec![], data: d };
        let mut v = pl::attempt_ixs(payer, &l, spend, min_out, num("--cu-limit", 110_000) as u32, num("--cu-price", 1_000), guard, None).0;
        // --roundtrip: the engine's sell appended to the same transaction (our own buy -> sell, proven in one simulation); --amount min = the try's min-out
        if has("--roundtrip") { let amt = if arg("--amount").as_deref() == Some("min") { min_out } else { num("--amount", 0) }; v.push(snipe_build::sell_ix(payer, &l, amt, num("--min-sol", 0))); }
        v
    };
    let msg = build::compile_v0(payer, &ixs, [0u8; 32], &[], &[]).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut raw = vec![1u8];
    raw.extend([0u8; 64]);
    raw.extend(&msg.bytes);
    println!("{}{note}", base64::engine::general_purpose::STANDARD.encode(&raw));
    Ok(())
}
