//! dip104 `guard_hash`: THE GUARD PROGRAM'S CODE HASH of a .so file and of the program on chain, worked out the same way (src/guardhash.rs: the sha256
//! of the ELF file itself), so the two can be compared by eye and the right value written in the control key "sz1_guard_sha256". READ ONLY: a file,
//! or one getMultipleAccounts call to a public RPC for the program's two accounts. No key, no wallet, nothing is sent.
//!
//!   guard_hash FILE.so [FILE.so ...]
//!   guard_hash --program <PROGRAM ID> [--rpc URL]        (default RPC: https://api.mainnet-beta.solana.com)
use arbx::guardhash as gh;
use arbx::tx::Pk;
use base64::Engine as _;

fn pk(s: &str) -> Option<Pk> { bs58::decode(s).into_vec().ok()?.try_into().ok() }
fn b58(k: &Pk) -> String { bs58::encode(k).into_string() }

fn main() -> anyhow::Result<()> {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.is_empty() { anyhow::bail!("usage: guard_hash FILE.so ... | guard_hash --program <PROGRAM ID> [--rpc URL]"); }
    let opt = |k: &str| argv.iter().position(|x| x == k).and_then(|i| argv.get(i + 1)).cloned();
    if let Some(id) = opt("--program") {
        let program = pk(&id).ok_or_else(|| anyhow::anyhow!("{id}: not a program id"))?;
        let url = opt("--rpc").unwrap_or_else(|| "https://api.mainnet-beta.solana.com".into());
        let k = gh::keys(&program);
        let body = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "getMultipleAccounts", "params": [[b58(&k[0]), b58(&k[1])], {"encoding": "base64", "commitment": "finalized"}]});
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let v: serde_json::Value = rt.block_on(async { reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).user_agent("guard_hash").build()?.post(&url).json(&body).send().await?.error_for_status()?.json().await })?;
        if let Some(e) = v.get("error") { anyhow::bail!("the RPC answers: {e}"); }
        let acct = |i: usize| -> Option<(Pk, Vec<u8>)> {
            let a = v["result"]["value"].get(i).filter(|a| !a.is_null())?;
            Some((pk(a["owner"].as_str()?)?, base64::engine::general_purpose::STANDARD.decode(a["data"][0].as_str()?).ok()?))
        };
        let (p, d) = (acct(0), acct(1));
        let i = gh::info(program, p.as_ref().map(|x| (&x.0, &x.1[..])), d.as_ref().map(|x| (&x.0, &x.1[..]))).map_err(|e| anyhow::anyhow!("{id}: {e}"))?;
        println!("{}  {} bytes of code  ON CHAIN {} (read at slot {}, finalized)", i.hex(), i.code_len, id, v["result"]["context"]["slot"]);
        println!("  program data account {} ({} bytes), last deployed in slot {}", b58(&i.programdata), d.map_or(0, |x| x.1.len()), i.slot);
        println!("  {}", match i.authority { Some(a) => format!("UPGRADEABLE: its upgrade authority is {}", b58(&a)), None => "NOT upgradeable (no upgrade authority: final)".into() });
        return Ok(());
    }
    for f in &argv {
        let b = std::fs::read(f).map_err(|e| anyhow::anyhow!("{f}: {e}"))?;
        let (h, n) = gh::code_sha(&b).map_err(|e| anyhow::anyhow!("{f}: {e}"))?;
        println!("{}  {} bytes of code  FILE {f}{}", gh::hex32(&h), n, if n == b.len() { "" } else { " (zeros behind the code)" });
    }
    Ok(())
}
