//! keystore_addr: print ONLY the public address of a v3 keystore (.enc). Asks the passphrase on the terminal (hidden),
//! decrypts in memory with the engine's own wallet code, derives the keypair, prints the base58 public key and the file's
//! sha256. Never prints, logs or writes the secret key. Usage: keystore_addr FILE.enc [EXPECTED_ADDRESS]
use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};

fn main() -> Result<()> {
    arbx::wallet::harden_process();
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 || args.len() > 3 { bail!("usage: keystore_addr FILE.enc [EXPECTED_ADDRESS]"); }
    let raw = std::fs::read(&args[1]).with_context(|| format!("cannot read {}", args[1]))?;
    let sha: String = Sha256::digest(&raw).iter().map(|b| format!("{:02x}", b)).collect();
    let blob = String::from_utf8(raw).context("keystore is not text")?;
    let pass = arbx::wallet::read_pass()?;
    let secret = arbx::wallet::decrypt(&blob, pass.as_bytes())?;
    let key = arbx::wallet::keypair(&secret)?;
    drop(secret);
    let addr = bs58::encode(key.verifying_key().as_bytes()).into_string();
    println!("file    {}", args[1]);
    println!("sha256  {}", sha);
    println!("address {}", addr);
    if let Some(exp) = args.get(2) {
        if exp.trim() == addr { println!("MATCH: the keystore decrypts to the expected address"); }
        else { println!("MISMATCH: expected {}", exp.trim()); std::process::exit(2); }
    }
    Ok(())
}
