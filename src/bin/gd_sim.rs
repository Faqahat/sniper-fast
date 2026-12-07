//! dip67 GD: the engine's own buy / sell transactions (arbx::gd::buy_tx_ixs / sell_tx_ixs) as UNSIGNED bytes for a read-only
//! simulateTransaction (sigVerify off, replaceRecentBlockhash on): nothing is signed with a real key, nothing is sent. Prints base64.
//!   gd_sim buy  --payer PK --mint PK --pool PK --coin-creator PK --spend LAMPORTS --min-out N [--cu-price N]
//!   gd_sim sell --payer PK --mint PK --pool PK --coin-creator PK --tokens N --min-quote N [--keep-base]
use arbx::gd;
use base64::Engine as _;

fn arg(f: &str) -> Option<String> { let a: Vec<String> = std::env::args().collect(); a.iter().position(|x| x == f).and_then(|i| a.get(i + 1).cloned()) }
fn pk(f: &str) -> [u8; 32] { bs58::decode(arg(f).unwrap_or_else(|| panic!("{f}"))).into_vec().unwrap().try_into().unwrap() }
fn num(f: &str, d: u64) -> u64 { arg(f).and_then(|s| s.parse().ok()).unwrap_or(d) }

fn main() {
    let what = std::env::args().nth(1).expect("buy | sell");
    let (payer, mint, pool, cc) = (pk("--payer"), pk("--mint"), pk("--pool"), pk("--coin-creator"));
    let k = gd::PoolKeys::new(pool, mint, cc, *arbx::pda::TOKEN_2022);
    let rc = gd::Recipients::default();
    let ixs = match what.as_str() {
        "buy" => gd::buy_tx_ixs(&k, payer, &rc, num("--spend", 10_000_000), num("--min-out", 1), 180_000, num("--cu-price", 1_000), None),
        "sell" => gd::sell_tx_ixs(&k, payer, &rc, num("--tokens", 1), num("--min-quote", 1), 140_000, num("--cu-price", 1_000), !std::env::args().any(|a| a == "--keep-base")),
        _ => panic!("buy | sell"),
    };
    let msg = arbx::build::compile_v0(payer, &ixs, [1u8; 32], &[], &[]).expect("compile");
    // the wire format with an all-zero signature (simulateTransaction with sigVerify false accepts it)
    let raw = arbx::build::sign(&msg, &ed25519_dalek::SigningKey::from_bytes(&[7u8; 32]));
    let mut raw = raw;
    for b in raw[1..65].iter_mut() { *b = 0; }
    println!("{}", base64::engine::general_purpose::STANDARD.encode(&raw));
    eprintln!("gd_sim {what}: {} bytes, {} instructions", raw.len(), ixs.len());
}
