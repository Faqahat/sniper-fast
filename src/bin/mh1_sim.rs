// dip55 MH1 LIVE pre-live check, OFFLINE HALF (builds bytes, talks to nothing): the engine's own try (presend_live::attempt_ixs: CU
// limit / price, the Lighthouse slot deadline, the non-idempotent Token-2022 ATA create, the WSOL ATA, the pump buy) and the engine's own
// sell (snipe_build::sell_ix) for a Mayhem token, as UNSIGNED transactions (one zeroed signature) for `simulateTransaction` with
// sigVerify false. ops/strategies/mh1/mh1_sim.py does the read-only RPC half.
//
// usage: mh1_sim --payer PUBKEY --mint MINT --spend LAMPORTS --min-out TOKENS --deadline SLOT [--guard-disc 15] [--cu-limit 110000] [--cu-price 0]
//        mh1_sim --sell --payer HOLDER --mint MINT --amount TOKENS --min-sol LAMPORTS
//        mh1_sim --roundtrip --payer PUBKEY --mint MINT --spend LAMPORTS --min-out TOKENS --deadline SLOT --amount TOKENS --min-sol LAMPORTS --cu-limit 250000
// prints one line: base64 of [1][64 zero bytes][v0 message]
use arbx::{build, presend_live as pl, snipe_build};
use base64::Engine as _;

fn main() -> anyhow::Result<()> {
    let argv: Vec<String> = std::env::args().collect();
    let has = |f: &str| argv.iter().any(|x| x == f);
    let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
    let pk = |f: &str| -> anyhow::Result<[u8; 32]> { let s = arg(f).ok_or_else(|| anyhow::anyhow!("{f} needed"))?; bs58::decode(&s).into_vec()?.try_into().map_err(|_| anyhow::anyhow!("{f}: not a 32-byte key")) };
    let num = |f: &str, d: u64| arg(f).and_then(|s| s.parse::<u64>().ok()).unwrap_or(d);
    let (payer, mint) = (pk("--payer")?, pk("--mint")?);
    // a Mayhem token's accounts need nothing but the mint: the v3 buy / sell take no creator account; account 13 is the default pool
    let mut l = snipe_build::launch_from_target(mint, mint);
    l.is_mayhem = true;
    // --ata: the token account the engine's sell reads (the payer's Token-2022 associated account of the mint)
    if has("--ata") { println!("{}", bs58::encode(snipe_build::assoc_user(&payer, &mint)).into_string()); return Ok(()); }
    let ixs = if has("--sell") {
        vec![build::cu_limit_ix(num("--cu-limit", 100_000) as u32), build::cu_price_ix(num("--cu-price", 0)), snipe_build::sell_ix(payer, &l, num("--amount", 0), num("--min-sol", 0))]
    } else {
        // the engine's slot deadline (Lighthouse AssertSysvarClock slot <= deadline; the disc is probed at the engine's start: 15 today)
        let mut d = vec![num("--guard-disc", 15) as u8, 0, 0];
        d.extend(num("--deadline", 0).to_le_bytes());
        d.push(5);
        let guard = build::Ix { program: arbx::tx::pk("L2TExMFKdjpN9kozasaurPirfHy9P8sbXoAN1qA3S95"), accounts: vec![], data: d };
        let mut v = pl::attempt_ixs(payer, &l, num("--spend", 57_000_000), num("--min-out", 1), num("--cu-limit", 110_000) as u32, num("--cu-price", 0), guard, None).0;
        // --roundtrip: the engine's sell of --amount tokens appended to the same transaction (our own buy -> sell, proven in one simulation)
        if has("--roundtrip") { v.push(snipe_build::sell_ix(payer, &l, num("--amount", 0), num("--min-sol", 0))); }
        v
    };
    let msg = build::compile_v0(payer, &ixs, [0u8; 32], &[], &[]).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut raw = vec![1u8];
    raw.extend([0u8; 64]);
    raw.extend(&msg.bytes);
    println!("{}", base64::engine::general_purpose::STANDARD.encode(&raw));
    Ok(())
}
