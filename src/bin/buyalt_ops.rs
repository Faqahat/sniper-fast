//! buyalt_ops (dip79): the tool for the pre-sent buy's STATIC address lookup table (the engine's hot key "buy_alt"; the pure part is
//! src/buy_alt.rs; ops/guard/BUY_ALT.md). It prints the address list, builds the create + extend (+ freeze) transactions and, BY
//! DEFAULT, ONLY SIMULATES them (simulateTransaction, signatures not checked: no key is needed and nothing is sent). A real send
//! needs `--send` AND a payer keypair; a freeze also needs `--freeze-forever`.
//! It reads ONLY the keypair file named on its command line (solana-keygen JSON); engine keystores (.enc, sniper-keys) are refused.
//!
//!   buyalt_ops list   --wallet PUBKEY [--allowlist PDA] [--buyback PK[,PK..]]
//!         the addresses the table gets for this trading wallet, what each is, the bytes a try saves
//!   buyalt_ops create --cluster C --wallet PUBKEY (--payer PUBKEY | --payer-keypair KP) [--allowlist PDA] [--buyback PK[,PK..]]
//!                     [--recent-slot N] [--cu-price MICRO] [--send]
//!         ONE transaction: create the table (authority = the payer) and extend it with the whole list. Prints the table's address.
//!   buyalt_ops extend --cluster C --table T (--payer PUBKEY | --payer-keypair KP) --add PK[,PK..] [--cu-price MICRO] [--send]
//!         more addresses later (another buyback fee recipient, a new allowlist account); only the authority can
//!   buyalt_ops freeze --cluster C --table T (--payer PUBKEY | --payer-keypair KP) [--cu-price MICRO] [--send --freeze-forever]
//!         IRREVERSIBLE: nobody can extend, deactivate or close the table afterwards (its rent stays locked)
//!   buyalt_ops show   --cluster C --table T --wallet PUBKEY [--allowlist PDA] [--wait]
//!         read the table (at FINALIZED commitment, as the engine does) and run THE ENGINE'S OWN CHECK on it: what the engine would
//!         take from it, what is missing, frozen or not, usable yet or not. --wait: poll until it is usable (at most 3 min)
//!   buyalt_ops probe  --cluster C --table T (--payer PUBKEY | --payer-keypair KP) [--send] [--early]
//!         a v0 transaction, compiled as the engine compiles (build::compile_v0 with the table), that LOADS EVERY ADDRESS OF THE TABLE
//!         (a 0-lamport transfer from the payer to itself with the table's addresses as extra accounts): the cluster itself says whether
//!         the table resolves. Simulated by default (no key, nothing sent); --send waits until the transaction is IN A BLOCK
//!   buyalt_ops guard-probe --cluster C --table T --program-id GUARD (--wallet PUBKEY | --wallet-keypair KP) [--allowlist PDA]
//!                     [--floors N] [--group-a NA,MAXVIOL] [--send] [--early]
//!         the engine's guard instruction (deadline + N floors of 0 tokens on accounts that do not exist: nobody is below) in a v0
//!         transaction compiled WITH the table (the allowlist account by index): the program's answer and its compute units for N
//!         floors / a group A, with the table in the message. Simulated by default; --send (a wallet keypair) for a local rehearsal
//! dip115, MARKHOR 2's pools (the engine's key "mk2p_table"; the list and the check: src/markhor_alt.rs):
//!   buyalt_ops pools-list   --wallet PUBKEY --allowlist (PDA | none) [--payer PUBKEY]
//!         NO NETWORK: the addresses, which of them could change, the table's size and rent, the transactions that would make it
//!   buyalt_ops pools-create --cluster C --wallet PUBKEY --allowlist (PDA | none) (--payer PUBKEY | --payer-keypair KP) [--table T] [--cu-price MICRO] [--send]
//!         without --send the first transaction is SIMULATED, nothing is sent. --send asks for the words of POOLS_WORD, typed on a terminal. --table T: a table left half made gets what it lacks
//!   buyalt_ops pools-show   --cluster C --table T --wallet PUBKEY --allowlist (PDA | none)     the engine's own check on a finalized read
//! --cluster: mainnet | devnet | testnet | localhost | an https URL.
//! ADDED IS NOT USABLE. The runtime resolves a new address from the slot after its extension, and a SIMULATION passes from then on;
//! but a BLOCK PRODUCER resolves the table against its ROOTED bank and silently DROPS a transaction whose table extension it has not
//! rooted (measured on a local validator: ops/guard/rehearsal_v05_localnet.txt). The engine therefore reads the table at finalized
//! commitment and uses an extension only 32 slots after it is final (arbx::buy_alt::ROOT_MARGIN): about 30 s after the create /
//! extend. `show`, `probe` and `guard-probe` apply the same rule; --early (demonstration only) skips it.
//! Write the engine's "buy_alt" key only after `show` says USABLE (the engine checks the same and refuses aloud otherwise).
use anyhow::{bail, Context, Result};
use arbx::buy_alt as ba;
use arbx::build;
use base64::Engine as _;
use ed25519_dalek::SigningKey;

type Pk = [u8; 32];

fn b58(k: &[u8]) -> String { bs58::encode(k).into_string() }
fn pk(s: &str) -> Result<Pk> {
    let v = bs58::decode(s.trim()).into_vec().with_context(|| format!("{s}: not base58"))?;
    <[u8; 32]>::try_from(v).map_err(|_| anyhow::anyhow!("{s}: not a 32-byte key"))
}
fn url_of(c: &str) -> String {
    match c {
        "devnet" => "https://api.devnet.solana.com".into(),
        "mainnet" | "mainnet-beta" => "https://api.mainnet-beta.solana.com".into(),
        "testnet" => "https://api.testnet.solana.com".into(),
        "localhost" => "http://127.0.0.1:8899".into(),
        u => u.to_string(),
    }
}
/// a solana-keygen JSON keypair; keystores of the engine are refused
fn keypair(path: &str) -> Result<SigningKey> {
    let low = path.to_ascii_lowercase();
    if low.ends_with(".enc") || low.contains("sniper-keys") || low.contains("keystore") {
        bail!("{path}: refusing to read an engine keystore (buyalt_ops only takes a solana-keygen JSON keypair you name for it)");
    }
    let txt = std::fs::read_to_string(path).with_context(|| format!("read {path}"))?;
    let v: Vec<u8> = serde_json::from_str(&txt).with_context(|| format!("{path}: not a solana-keygen JSON keypair"))?;
    if v.len() != 64 { bail!("{path}: {} bytes, a keypair has 64", v.len()); }
    let sk = SigningKey::from_bytes(v[..32].try_into().unwrap());
    if sk.verifying_key().to_bytes()[..] != v[32..] { bail!("{path}: the public half does not match the secret"); }
    Ok(sk)
}

struct Args(Vec<String>);
impl Args {
    fn get(&self, f: &str) -> Option<String> { self.0.iter().position(|a| a == f).and_then(|i| self.0.get(i + 1)).filter(|v| !v.starts_with("--")).cloned() }
    fn has(&self, f: &str) -> bool { self.0.iter().any(|a| a == f) }
    fn need(&self, f: &str) -> Result<String> { self.get(f).with_context(|| format!("{f} <value> is needed")) }
    fn pks(&self, f: &str) -> Result<Vec<Pk>> { self.get(f).map_or(Ok(Vec::new()), |s| s.split(',').filter(|x| !x.trim().is_empty()).map(pk).collect()) }
    /// the flags this tool knows (anything else is refused: a mistyped --send must not become a silent dry run, nor the reverse)
    fn check(&self) -> Result<()> {
        const KNOWN: [&str; 19] = ["--wallet", "--allowlist", "--buyback", "--cluster", "--payer", "--payer-keypair", "--recent-slot", "--cu-price", "--send", "--table", "--add", "--freeze-forever", "--help",
            "--program-id", "--wallet-keypair", "--floors", "--group-a", "--wait", "--early"];
        for a in self.0.iter().skip(2) { if a.starts_with("--") && !KNOWN.contains(&a.as_str()) { bail!("unknown flag {a}"); } }
        Ok(())
    }
}

struct Cx { rpc: arbx::rpc::Rpc, cluster: String, rt: tokio::runtime::Runtime }
impl Cx {
    fn new(a: &Args) -> Result<Cx> {
        let cluster = a.need("--cluster")?;
        Ok(Cx { rpc: arbx::rpc::Rpc::new(url_of(&cluster)), cluster, rt: tokio::runtime::Builder::new_current_thread().enable_all().build()? })
    }
    fn call(&self, m: &str, p: serde_json::Value) -> Result<serde_json::Value> { self.rt.block_on(self.rpc.call(m, p)) }
    fn name(&self) -> String { if self.cluster.starts_with("http") { arbx::rpc::scrub(&self.cluster) } else { self.cluster.clone() } }
    /// (the table, the slot of the read); None: no such account. The CURRENT state (confirmed): what an extend / a freeze acts on
    fn table(&self, key: &Pk) -> Result<Option<(std::result::Result<ba::Table, String>, u64)>> { self.table_at(key, "confirmed") }
    /// THE ENGINE'S READ (finalized: the slot is the finalized slot, the data is rooted). `early` (demonstration only): the current
    /// state with every address taken as usable
    fn table_engine(&self, key: &Pk, early: bool) -> Result<(ba::Table, u64)> {
        let (t, slot) = if early { self.table_at(key, "confirmed")? } else { self.table_at(key, "finalized")? }
            .with_context(|| format!("{} is not there on {} at {} commitment (just created? `show --wait`)", b58(key), self.name(), if early { "confirmed" } else { "finalized" }))?;
        let t = t.map_err(|e| anyhow::anyhow!("{} on {}: {e}", b58(key), self.name()))?;
        Ok((t, if early { u64::MAX } else { slot }))
    }
    /// a sent transaction: wait until it is IN A BLOCK (a preflight that passed does not say so). -> (slot, err, the transaction)
    fn landed(&self, sig: &str, secs: u64) -> Result<Option<(serde_json::Value, serde_json::Value, serde_json::Value)>> {
        for _ in 0..secs * 2 {
            std::thread::sleep(std::time::Duration::from_millis(500));
            // the status first (the block's details can come a little later than its status)
            let st = self.call("getSignatureStatuses", serde_json::json!([[sig], {"searchTransactionHistory": true}]))?;
            let s0 = st["value"][0].clone();
            if s0.is_null() { continue; }
            let mut v = serde_json::Value::Null;
            for _ in 0..20 {
                v = self.call("getTransaction", serde_json::json!([sig, {"encoding": "json", "commitment": "confirmed", "maxSupportedTransactionVersion": 0}]))?;
                if !v.is_null() { break; }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            let (slot, err) = if v.is_null() { (s0["slot"].clone(), s0["err"].clone()) } else { (v["slot"].clone(), v["meta"]["err"].clone()) };
            return Ok(Some((slot, err, v)));
        }
        Ok(None)
    }
    fn table_at(&self, key: &Pk, commitment: &str) -> Result<Option<(std::result::Result<ba::Table, String>, u64)>> {
        let v = self.call("getAccountInfo", serde_json::json!([b58(key), {"encoding": "base64", "commitment": commitment}]))?;
        let slot = v["context"]["slot"].as_u64().unwrap_or(0);
        if v["value"].is_null() { return Ok(None); }
        let d = base64::engine::general_purpose::STANDARD.decode(v["value"]["data"][0].as_str().unwrap_or("")).context("account data")?;
        let owner = pk(v["value"]["owner"].as_str().unwrap_or(""))?;
        Ok(Some((ba::Table::parse(*key, &owner, &d), slot)))
    }
    fn blockhash(&self) -> Result<Pk> {
        let v = self.call("getLatestBlockhash", serde_json::json!([{"commitment": "confirmed"}]))?;
        pk(v["value"]["blockhash"].as_str().context("no blockhash")?)
    }
    /// a slot of the cluster's recent slot hashes (a rooted block a little behind the tip)
    fn recent_slot(&self) -> Result<u64> { self.call("getSlot", serde_json::json!([{"commitment": "finalized"}]))?.as_u64().context("getSlot") }
    fn balance(&self, k: &Pk) -> Result<u64> { Ok(self.call("getBalance", serde_json::json!([b58(k), {"commitment": "confirmed"}]))?["value"].as_u64().unwrap_or(0)) }

    /// THE DRY RUN (default) or the send. -> the transaction's signature when it was sent
    fn run(&self, what: &str, payer: Pk, key: Option<&SigningKey>, ixs: &[build::Ix], send: bool) -> Result<Option<String>> {
        let msg = build::compile_v0(payer, ixs, self.blockhash()?, &[], &[]).map_err(|e| anyhow::anyhow!(e))?;
        let size = build::tx_bytes(&msg);
        if size > build::MAX_TX_BYTES { bail!("{what}: {size} bytes, a transaction takes {} (fewer addresses per extend)", build::MAX_TX_BYTES); }
        println!("{what}: {} instruction(s), {size} bytes, fee payer and table authority {}", ixs.len(), b58(&payer));
        if !send {
            let raw = build::unsigned(&msg);
            let v = self.call("simulateTransaction", serde_json::json!([base64::engine::general_purpose::STANDARD.encode(&raw),
                {"sigVerify": false, "replaceRecentBlockhash": true, "encoding": "base64", "commitment": "processed"}]))?;
            let (err, cu) = (&v["value"]["err"], v["value"]["unitsConsumed"].as_u64().unwrap_or(0));
            for l in v["value"]["logs"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) { println!("    | {}", l.as_str().unwrap_or("")); }
            if !err.is_null() { bail!("DRY RUN on {}: the simulation FAILED: {err} ({cu} CU). Nothing was sent.", self.name()); }
            println!("DRY RUN on {}: the simulation PASSED ({cu} CU). NOTHING WAS SENT. To send: the same command with --send and --payer-keypair.", self.name());
            return Ok(None);
        }
        let key = key.context("--send needs --payer-keypair <solana-keygen JSON> (a public key can only simulate)")?;
        let raw = build::sign(&msg, key);
        let sig = self.call("sendTransaction", serde_json::json!([base64::engine::general_purpose::STANDARD.encode(&raw), {"encoding": "base64", "skipPreflight": false, "preflightCommitment": "confirmed", "maxRetries": 5}]))?;
        let sig = sig.as_str().context("sendTransaction gave no signature")?.to_string();
        println!("SENT on {}: {sig}", self.name());
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let st = self.call("getSignatureStatuses", serde_json::json!([[sig], {"searchTransactionHistory": false}]))?;
            let s = &st["value"][0];
            if s.is_null() { continue; }
            if !s["err"].is_null() { bail!("the transaction FAILED on chain: {}", s["err"]); }
            if matches!(s["confirmationStatus"].as_str(), Some("confirmed") | Some("finalized")) { println!("CONFIRMED in slot {}", s["slot"]); return Ok(Some(sig)); }
        }
        bail!("not confirmed after 30 s: check {sig} before sending anything again");
    }
}

fn payer_of(a: &Args) -> Result<(Pk, Option<SigningKey>)> {
    match (a.get("--payer-keypair"), a.get("--payer")) {
        (Some(p), None) => { let k = keypair(&p)?; Ok((k.verifying_key().to_bytes(), Some(k))) }
        (None, Some(p)) => Ok((pk(&p)?, None)),
        _ => bail!("give --payer <PUBKEY> (dry run only) or --payer-keypair <solana-keygen JSON>"),
    }
}
fn budget(a: &Args, cu: u32) -> Result<Vec<build::Ix>> {
    let price: u64 = a.get("--cu-price").map_or(Ok(10_000), |s| s.parse()).context("--cu-price: micro-lamports per CU")?;
    Ok(vec![build::cu_limit_ix(cu), build::cu_price_ix(price)])
}

fn print_list(list: &[ba::Entry], wallet: &Pk) {
    let req = ba::required(wallet);
    println!("the buy's lookup table for the trading wallet {} ({} addresses):", b58(wallet), list.len());
    for (i, e) in list.iter().enumerate() {
        println!("  {i:>2}  {:<44}  {:<8}  {:<8}  {}", b58(&e.key), if e.writable { "writable" } else { "readonly" }, if req.iter().any(|r| r.key == e.key) { "REQUIRED" } else { "optional" }, e.name);
    }
    let n_req = req.len();
    println!("a T2 / re-arm try names them by index: {} bytes each instead of 32; the table itself costs {} bytes in the message:", 1, ba::MSG_OVERHEAD);
    println!("  the {n_req} required alone:                      {} bytes saved", n_req * ba::SAVED_PER_ACCOUNT - ba::MSG_OVERHEAD);
    println!("  + the guard's allowlist account (a guard try):  {} bytes saved", (n_req + 1) * ba::SAVED_PER_ACCOUNT - ba::MSG_OVERHEAD);
    println!("  + the launch's buyback fee recipient:           {} bytes saved (only for a launch whose recipient is in the table)", (n_req + 2) * ba::SAVED_PER_ACCOUNT - ba::MSG_OVERHEAD);
    println!("never from the table: the wallet (signer), the programs the try invokes, the tip account, the mint / curve accounts, the holder floors.");
}

/// the owner types this before a pools table is made (paid transactions); no flag stands in for it
const POOLS_WORD: &str = "MAKE THE POOLS TABLE";
fn typed(got: &str, terminal: bool) -> Result<()> { if !terminal { bail!("--send asks for the words typed on a terminal: nothing was sent"); } if got.trim() != POOLS_WORD { bail!("not the words \"{POOLS_WORD}\": nothing was sent"); } Ok(()) }
fn pools_print(list: &[ba::Entry], payer: Pk, cu_price: u64, recent: u64) -> Result<(Pk, Vec<(String, Vec<build::Ix>)>)> {
    use arbx::markhor_alt as ma; let (table, txs) = ma::make(payer, recent, list, cu_price); println!("the lookup table of MARKHOR 2's pools: {} addresses", list.len());
    for (i, e) in list.iter().enumerate() { println!("  {i:>2}  {:<44}  {:<8}  {}{}", b58(&e.key), if e.writable { "writable" } else { "readonly" }, e.name, ma::can_change(e.name).map_or(String::new(), |w| format!("  [can change: {w}]"))); }
    let n = list.len(); println!("size {} bytes; rent {} lamports at 5,080 a byte, {} at the old 6,960 (it comes back when the table is switched off and closed, never once it is frozen)", ma::bytes(n), ma::rent(n, 5_080), ma::rent(n, 6_960)); let mut fees = 0;
    for (i, (what, ixs)) in txs.iter().enumerate() { let m = build::compile_v0(payer, ixs, [0; 32], &[], &[]).map_err(|e| anyhow::anyhow!(e))?; let cu = u32::from_le_bytes(ixs[0].data[1..5].try_into().unwrap()) as u64; let f = 5_000 + (cu * cu_price).div_ceil(1_000_000); fees += f; println!("transaction {}: {what}, {} bytes, {f} lamports of fees at most", i + 1, build::tx_bytes(&m)); } println!("fees of all {}: {fees} lamports at most", txs.len()); Ok((table, txs))
}

/// the pools' table holds the guard's list of wallets, or not: said by the operator, never guessed (the engine takes the table only when both say the same): `--allowlist PDA` or `--allowlist none`
fn pools_al(a: &Args) -> Result<Option<Pk>> { match a.get("--allowlist").as_deref() { None => bail!("--allowlist: the guard's list of wallets as the engine is started with it, or the word none (the wallet is compiled into the guard)"), Some("none") => Ok(None), Some(s) => Ok(Some(pk(s)?)) } }
fn main() {
    if let Err(e) = run() { eprintln!("buyalt_ops: {e:#}"); std::process::exit(1); }
}

fn run() -> Result<()> {
    let a = Args(std::env::args().collect());
    let cmd = a.0.get(1).map(|s| s.as_str()).unwrap_or("");
    if cmd.is_empty() || a.has("--help") || cmd == "help" {
        println!("buyalt_ops list | create | extend | freeze | show | probe | guard-probe   (see the head of src/bin/buyalt_ops.rs and ops/guard/BUY_ALT.md). Every command that could send only SIMULATES unless --send is given.");
        return Ok(());
    }
    a.check()?;
    match cmd {
        "list" => {
            let wallet = pk(&a.need("--wallet")?)?;
            let list = ba::tool_list(&wallet, a.get("--allowlist").map(|s| pk(&s)).transpose()?, &a.pks("--buyback")?);
            print_list(&list, &wallet);
        }
        "create" => {
            let cx = Cx::new(&a)?;
            let wallet = pk(&a.need("--wallet")?)?;
            let (payer, key) = payer_of(&a)?;
            let list = ba::tool_list(&wallet, a.get("--allowlist").map(|s| pk(&s)).transpose()?, &a.pks("--buyback")?);
            if list.len() > ba::EXTEND_MAX { bail!("{} addresses: one create transaction takes {} (create with fewer --buyback, then `extend`)", list.len(), ba::EXTEND_MAX); }
            print_list(&list, &wallet);
            let recent = match a.get("--recent-slot") { Some(s) => s.parse().context("--recent-slot")?, None => cx.recent_slot()? };
            let (create, table) = ba::create_ix(payer, payer, recent);
            let addrs: Vec<Pk> = list.iter().map(|e| e.key).collect();
            let mut ixs = budget(&a, 60_000)?;
            ixs.extend([create, ba::extend_ix(table, payer, payer, &addrs)]);
            println!("TABLE ADDRESS {} (the lookup-table program's address of authority {} and recent slot {recent})", b58(&table), b58(&payer));
            println!("payer balance {:.6} SOL; the table's rent is about {:.6} SOL ({} bytes; it comes back only if the table is closed, never once it is frozen)",
                cx.balance(&payer)? as f64 / 1e9, (128 + ba::HEADER + 32 * addrs.len()) as f64 * 6_960.0 / 1e9, ba::HEADER + 32 * addrs.len());
            let sent = cx.run("create + extend", payer, key.as_ref(), &ixs, a.has("--send"))?;
            if sent.is_some() {
                println!("NOT USABLE YET: a block producer drops a transaction whose table extension it has not rooted. The engine (and this tool) use the table {} slots after the extension is FINAL, about 30 s from now.", ba::ROOT_MARGIN);
                println!("Wait for it: buyalt_ops show --wait --cluster <C> --table {} --wallet {}", b58(&table), b58(&wallet));
            }
        }
        "extend" => {
            let cx = Cx::new(&a)?;
            let table = pk(&a.need("--table")?)?;
            let (payer, key) = payer_of(&a)?;
            let add = a.pks("--add")?;
            if add.is_empty() { bail!("--add PK[,PK..]: the addresses to add"); }
            let Some((Ok(t), slot)) = cx.table(&table)? else { bail!("{} is not a lookup table on {}", b58(&table), cx.name()) };
            if t.authority != Some(payer) { bail!("the table's authority is {} (None = frozen), not the payer {}: only the authority can extend", t.authority.map_or("None".into(), |k| b58(&k)), b58(&payer)); }
            let new: Vec<Pk> = add.iter().filter(|k| !t.addrs.contains(k)).copied().collect();
            if new.is_empty() { println!("every address is in the table already ({} addresses, read at slot {slot}): nothing to do", t.addrs.len()); return Ok(()); }
            if t.addrs.len() + new.len() > ba::MAX_ADDRS { bail!("the table would hold {} addresses (at most {})", t.addrs.len() + new.len(), ba::MAX_ADDRS); }
            for k in &new { println!("  + {}", b58(k)); }
            let mut ixs = budget(&a, 40_000)?;
            ixs.push(ba::extend_ix(table, payer, payer, &new));
            if cx.run("extend", payer, key.as_ref(), &ixs, a.has("--send"))?.is_some() { println!("the new address(es): usable {} slots after this extension is FINAL (about 30 s; `show --wait`); the engine re-reads a table that is not frozen every 30 s and takes them then. The addresses the table held before stay usable throughout.", ba::ROOT_MARGIN); }
        }
        "freeze" => {
            let cx = Cx::new(&a)?;
            let table = pk(&a.need("--table")?)?;
            let (payer, key) = payer_of(&a)?;
            let Some((Ok(t), _)) = cx.table(&table)? else { bail!("{} is not a lookup table on {}", b58(&table), cx.name()) };
            if t.frozen() { println!("the table is frozen already"); return Ok(()); }
            if t.authority != Some(payer) { bail!("the table's authority is {}, not the payer {}", t.authority.map_or("None".into(), |k| b58(&k)), b58(&payer)); }
            println!("FREEZE {} ({} addresses): IRREVERSIBLE. Afterwards nobody can extend it (no new buyback recipient, no new allowlist account: that needs a NEW table and a new \"buy_alt\" key), deactivate it or close it; its rent stays locked.", b58(&table), t.addrs.len());
            let send = a.has("--send");
            if send && !a.has("--freeze-forever") { bail!("a real freeze needs --send AND --freeze-forever"); }
            let mut ixs = budget(&a, 20_000)?;
            ixs.push(ba::freeze_ix(table, payer));
            cx.run("freeze", payer, key.as_ref(), &ixs, send)?;
        }
        "show" => {
            let cx = Cx::new(&a)?;
            let table = pk(&a.need("--table")?)?;
            let wallet = pk(&a.need("--wallet")?)?;
            let allow = a.get("--allowlist").map(|s| pk(&s)).transpose()?;
            let wait = a.has("--wait");
            let t0 = std::time::Instant::now();
            loop {
                // the engine's read: FINALIZED (None: not there at that commitment; the current state says whether it is on its way)
                let fin = cx.table_at(&table, "finalized")?;
                let res: std::result::Result<String, String> = match &fin {
                    None => match cx.table(&table)? {
                        Some((Ok(t), slot)) => Err(format!("the table exists at confirmed commitment (slot {slot}, {} addresses, extended in slot {}) but is NOT FINAL yet", t.addrs.len(), t.last_extended_slot)),
                        Some((Err(e), _)) => { bail!("NOT USABLE: {e}") }
                        None => { bail!("NOT USABLE: {} does not exist on {}", b58(&table), cx.name()) }
                    },
                    Some((Err(e), _)) => { bail!("NOT USABLE: {e}") }
                    Some((Ok(t), slot)) => {
                        let slot = *slot;
                        if !wait || t.active_len(slot) == t.addrs.len() {
                            println!("table {} on {} (FINALIZED read at slot {slot}): {} addresses, last extended in slot {} (it then held {}), {}, {}", b58(&table), cx.name(), t.addrs.len(), t.last_extended_slot, t.last_extended_start,
                                if t.active() { "active".to_string() } else { format!("DEACTIVATED since slot {}", t.deactivation_slot) },
                                match t.authority { Some(k) => format!("NOT frozen (authority {}: it can extend, deactivate and close the table; the engine re-reads it every 30 s)", b58(&k)), None => "FROZEN (it can never change)".into() });
                            let known = ba::tool_list(&wallet, allow, &[]);
                            for (i, k) in t.addrs.iter().enumerate() {
                                println!("  {i:>3}  {:<44}  {}{}", b58(k), known.iter().find(|e| e.key == *k).map_or("(an extra: taken only as a launch's buyback fee recipient)", |e| e.name),
                                    if i >= t.active_len(slot) { format!("   NOT YET USABLE (from finalized slot {})", t.usable_from()) } else { String::new() });
                            }
                        }
                        ba::View::new(t, &wallet, &allow.into_iter().collect::<Vec<_>>(), slot).map(|v| format!("USABLE by the engine for wallet {}: {} addresses taken by index ({} bytes saved on a try that names them all), {} extra as buyback fee recipients{}. Write: \"buy_alt\": \"{}\"",
                            b58(&wallet), v.taken.len(), v.taken.len() * ba::SAVED_PER_ACCOUNT - ba::MSG_OVERHEAD, v.with_bb.len(),
                            if t.active_len(slot) < t.addrs.len() { format!(" ({} more address(es) from finalized slot {})", t.addrs.len() - t.active_len(slot), t.usable_from()) } else { String::new() }, b58(&table)))
                            .and_then(|ok| if wait && t.active_len(slot) < t.addrs.len() { Err(format!("its last extension (slot {}) is usable from finalized slot {} (now {slot})", t.last_extended_slot, t.usable_from())) } else { Ok(ok) })
                    }
                };
                match res {
                    Ok(ok) => { println!("{ok}"); break; }
                    Err(e) if wait && t0.elapsed().as_secs() < 180 => { println!("  waiting ({} s): {}", t0.elapsed().as_secs(), e.chars().take(160).collect::<String>()); std::thread::sleep(std::time::Duration::from_secs(3)); }
                    Err(e) => bail!("NOT USABLE by the engine for wallet {}: {e}", b58(&wallet)),
                }
            }
        }
        "probe" => {
            let cx = Cx::new(&a)?;
            let table = pk(&a.need("--table")?)?;
            let (payer, key) = payer_of(&a)?;
            let early = a.has("--early");
            let (mut t, slot) = cx.table_engine(&table, early)?;
            if t.active_len(slot) < t.addrs.len() {
                println!("probe: {} of the table's {} addresses are not usable yet (extended in slot {}, usable from finalized slot {}, now {slot}): probing the usable part", t.addrs.len() - t.active_len(slot), t.addrs.len(), t.last_extended_slot, t.usable_from());
                let n = t.active_len(slot);
                t.addrs.truncate(n);
                if n == 0 { bail!("nothing of the table is usable yet: `show --wait`"); }
            }
            if early { println!("probe --early: DEMONSTRATION, the table is used before its extension is rooted"); }
            // a 0-lamport transfer payer -> payer; every table address rides along as an extra account (readonly: nothing is locked
            // for writing but the payer). The System program is the instruction's program here: static, as in a try with a tip
            let mut ix = build::transfer_ix(payer, payer, 0);
            for k in &t.addrs { if *k != payer && *k != [0u8; 32] { ix.accounts.push(build::Meta { key: *k, signer: false, writable: false }); } }
            let alt = build::Alt::new(table, &t.addrs);
            let mut ixs = budget(&a, 20_000)?;
            ixs.push(ix);
            let msg = build::compile_v0(payer, &ixs, cx.blockhash()?, &[&alt], &[]).map_err(|e| anyhow::anyhow!(e))?;
            println!("probe: a v0 transaction of {} bytes that loads {} of the table's {} usable addresses by index (lookups in the message: {})",
                build::tx_bytes(&msg), t.addrs.iter().filter(|k| **k != payer && **k != [0u8; 32]).count(), t.addrs.len(), msg.lookups);
            if msg.lookups != 1 { bail!("the message names no table (nothing to probe)"); }
            if a.has("--send") {
                let key = key.as_ref().context("--send needs --payer-keypair")?;
                let raw = build::sign(&msg, key);
                let sig = cx.call("sendTransaction", serde_json::json!([base64::engine::general_purpose::STANDARD.encode(&raw), {"encoding": "base64", "skipPreflight": false, "preflightCommitment": "confirmed", "maxRetries": if early { 0 } else { 5 }}]))?;
                let sig = sig.as_str().context("no signature")?.to_string();
                match cx.landed(&sig, 30)? {
                    Some((slot, err, _)) if err.is_null() => println!("LANDED on {} in slot {slot}: a block producer resolved the table | {sig}", cx.name()),
                    Some((slot, err, _)) => bail!("landed in slot {slot} but FAILED: {err} | {sig}"),
                    None => bail!("NOT IN A BLOCK after 30 s (preflight passed): the block producer dropped it: {sig}"),
                }
            } else {
                let v = cx.call("simulateTransaction", serde_json::json!([base64::engine::general_purpose::STANDARD.encode(build::unsigned(&msg)),
                    {"sigVerify": false, "replaceRecentBlockhash": true, "encoding": "base64", "commitment": "processed"}]))?;
                let err = &v["value"]["err"];
                if !err.is_null() { bail!("PROBE FAILED on {}: {err}: the cluster does not resolve the table for a transaction now (deactivated?). Nothing was sent.", cx.name()); }
                println!("PROBE PASSED on {} ({} CU): the cluster resolved every usable address of the table in a simulation. NOTHING WAS SENT.", cx.name(), v["value"]["unitsConsumed"]);
            }
        }
        "guard-probe" => {
            use snipe_guard::client as sgc;
            let cx = Cx::new(&a)?;
            let table = pk(&a.need("--table")?)?;
            let program = pk(&a.need("--program-id")?)?;
            let (wallet, key) = match (a.get("--wallet-keypair"), a.get("--wallet")) {
                (Some(p), None) => { let k = keypair(&p)?; (k.verifying_key().to_bytes(), Some(k)) }
                (None, Some(p)) => (pk(&p)?, None),
                _ => bail!("give --wallet <PUBKEY> (simulation only) or --wallet-keypair <solana-keygen JSON>"),
            };
            let allow = a.get("--allowlist").map(|s| pk(&s)).transpose()?;
            let n: usize = a.get("--floors").map_or(Ok(16), |s| s.parse()).context("--floors")?;
            let ga = match a.get("--group-a") {
                None => None,
                Some(s) => { let v: Vec<u8> = s.split(',').map(|x| x.trim().parse()).collect::<std::result::Result<_, _>>().context("--group-a NA,MAXVIOL")?;
                    if v.len() != 2 { bail!("--group-a NA,MAXVIOL"); } Some((v[0], v[1])) }
            };
            let early = a.has("--early");
            let (t, slot) = cx.table_engine(&table, early)?;
            let view = ba::View::new(&t, &wallet, &allow.into_iter().collect::<Vec<_>>(), slot).map_err(|e| anyhow::anyhow!("the engine would refuse the table: {e}"))?;
            if early { println!("guard-probe --early: DEMONSTRATION, the table is used before its extension is rooted"); }
            let cur = cx.call("getSlot", serde_json::json!([{"commitment": "processed"}]))?.as_u64().context("getSlot")?;
            let gone = |b: u8| -> Pk { let mut k = [0u8; 32]; k[0] = 0x5e; k[1] = b; k[31] = 4; k };
            let g = sgc::Guard { deadline: Some(cur + 150), floors: (0..n as u8).map(|i| (gone(i), 0u32)).collect(), max_viol: 3.min(n.saturating_sub(1) as u8), group_a: ga, ..Default::default() };
            let gix = build::Ix { program, data: g.data(), accounts: g.accounts(wallet, allow).into_iter().map(|(key, signer, writable)| build::Meta { key, signer, writable }).collect() };
            let mut ixs = budget(&a, 40_000)?;
            ixs.push(gix);
            let plain = build::compile_v0(wallet, &ixs, cx.blockhash()?, &[], &[]).map_err(|e| anyhow::anyhow!(e))?;
            let msg = build::compile_v0(wallet, &ixs, cx.blockhash()?, &[&view.base], &[]).map_err(|e| anyhow::anyhow!(e))?;
            println!("guard-probe: {n} floors{}, wallet {}{}: {} bytes with the table ({} lookup table in the message), {} bytes without",
                ga.map(|(na, mv)| format!(" + group A ({na}, max_viol {mv})")).unwrap_or_default(), b58(&wallet), allow.map(|l| format!(" through the allowlist {}", b58(&l))).unwrap_or_default(),
                build::tx_bytes(&msg), msg.lookups, build::tx_bytes(&plain));
            let decode = |err: &serde_json::Value| -> String {
                err.get("InstructionError").and_then(|x| x.get(1)).and_then(|x| x.get("Custom")).and_then(|c| c.as_u64()).and_then(|c| sgc::decode(c as u32))
                    .map(|f| format!(" = {} {}", sgc::kind_name(f.kind), sgc::sub_name(f.kind, f.idx).unwrap_or(""))).unwrap_or_default()
            };
            if a.has("--send") {
                let key = key.as_ref().context("--send needs --wallet-keypair")?;
                let raw = build::sign(&msg, key);
                let sig = cx.call("sendTransaction", serde_json::json!([base64::engine::general_purpose::STANDARD.encode(&raw), {"encoding": "base64", "skipPreflight": false, "preflightCommitment": "processed", "maxRetries": if early { 0 } else { 5 }}]))?;
                let sig = sig.as_str().context("no signature")?.to_string();
                println!("sent (the preflight simulation PASSED): {sig}");
                let Some((slot, err, v)) = cx.landed(&sig, 30)? else { bail!("NOT IN A BLOCK after 30 s (preflight passed): the block producer dropped it: {sig}") };
                let cu = &v["meta"]["computeUnitsConsumed"];
                let loaded = v["meta"]["loadedAddresses"]["readonly"].as_array().map_or(0, |x| x.len()) + v["meta"]["loadedAddresses"]["writable"].as_array().map_or(0, |x| x.len());
                println!("LANDED on {} in slot {slot}: {} | {cu} CU (the whole transaction) | {loaded} address(es) loaded from the table | {sig}", cx.name(),
                    if err.is_null() { "the guard PASSED".to_string() } else { format!("FAILED {err}{}", decode(&err)) });
                if !err.is_null() { bail!("the guard did not pass"); }
                return Ok(());
            }
            let v = cx.call("simulateTransaction", serde_json::json!([base64::engine::general_purpose::STANDARD.encode(build::unsigned(&msg)),
                {"sigVerify": false, "replaceRecentBlockhash": true, "encoding": "base64", "commitment": "processed"}]))?;
            let (err, cu) = (&v["value"]["err"], &v["value"]["unitsConsumed"]);
            if !err.is_null() { bail!("GUARD-PROBE on {}: FAILED {err}{} ({cu} CU). Nothing was sent.", cx.name(), decode(err)); }
            println!("GUARD-PROBE on {}: the guard PASSED in simulation, {cu} CU (the whole transaction: ComputeBudget + the guard). NOTHING WAS SENT.", cx.name());
        }
        "pools-list" => {
            for f in ["--cluster", "--send", "--payer-keypair"] { if a.has(f) { bail!("pools-list asks no network and sends nothing: {f} has no place here"); } }
            let wallet = pk(&a.need("--wallet")?)?; let list = arbx::markhor_alt::list(&wallet, pools_al(&a)?); let payer = a.get("--payer").map(|s| pk(&s)).transpose()?.unwrap_or(wallet);
            let price: u64 = a.get("--cu-price").map_or(Ok(10_000), |s| s.parse()).context("--cu-price")?; pools_print(&list, payer, price, 1)?; println!("DRY PRINT: nothing was asked, nothing was sent. The table's address depends on the slot it is made in.");
        }
        "pools-create" => {
            let cx = Cx::new(&a)?; let wallet = pk(&a.need("--wallet")?)?; let (payer, key) = payer_of(&a)?; let mut list = arbx::markhor_alt::list(&wallet, pools_al(&a)?); let price: u64 = a.get("--cu-price").map_or(Ok(10_000), |s| s.parse()).context("--cu-price")?;
            let (table, txs) = match a.get("--table") {
                None => { let recent = cx.recent_slot()?; pools_print(&list, payer, price, recent)? }
                Some(t) => { let table = pk(&t)?; let Some((Ok(t), _)) = cx.table(&table)? else { bail!("{t} is not a lookup table on {}", cx.name()) }; if t.authority != Some(payer) { bail!("only its owner can add to it"); } if let Some(k) = t.addrs.iter().find(|k| !list.iter().any(|e| e.key == **k)) { bail!("it holds {}, which is not on our list: the engine would never take it", b58(k)); }
                    list.retain(|e| !t.addrs.contains(&e.key)); if list.is_empty() { println!("the whole list is in it already: nothing to do"); return Ok(()); } let keys: Vec<Pk> = list.iter().map(|e| e.key).collect(); let mut v = Vec::new(); for c in keys.chunks(arbx::markhor_alt::MORE) { let mut x = vec![build::cu_limit_ix(40_000), build::cu_price_ix(price.max(1))]; x.push(ba::extend_ix(table, payer, payer, c)); v.push((format!("add {} addresses", c.len()), x)); } println!("{} addresses are missing", keys.len()); (table, v) }
            };
            println!("TABLE ADDRESS {} | payer and owner {} (balance {:.6} SOL)", b58(&table), b58(&payer), cx.balance(&payer)? as f64 / 1e9);
            if !a.has("--send") { cx.run(&txs[0].0, payer, None, &txs[0].1, false)?; println!("(the others need the table to be there: not simulated)"); return Ok(()); }
            println!("THIS SENDS {} PAID TRANSACTIONS on {}. Type the words {POOLS_WORD} to go on:", txs.len(), cx.name()); let mut l = String::new(); std::io::stdin().read_line(&mut l)?; typed(&l, std::io::IsTerminal::is_terminal(&std::io::stdin()))?;
            for (i, (what, ixs)) in txs.iter().enumerate() { if let Err(e) = cx.run(what, payer, key.as_ref(), ixs, true) { bail!("transaction {} of {}: {e:#}. Look at `show`, then go on with --table {}", i + 1, txs.len(), b58(&table)); } }
            println!("made. The engine takes it once it is {} slots behind the finalized slot (about half a minute): pools-show, then \"mk2p_table\": \"{}\"", ba::ROOT_MARGIN, b58(&table));
        }
        "pools-show" => {
            let cx = Cx::new(&a)?; let table = pk(&a.need("--table")?)?; let wallet = pk(&a.need("--wallet")?)?; let list = arbx::markhor_alt::list(&wallet, pools_al(&a)?); let (t, slot) = cx.table_engine(&table, false)?;
            match arbx::markhor_alt::check(&t, &list, slot) { Ok(_) => println!("USABLE by the engine for wallet {}: exactly the {} addresses, finalized read at slot {slot}, {}", b58(&wallet), list.len(), t.authority.map_or("frozen for ever".into(), |k| format!("owner {}", b58(&k)))), Err(arbx::markhor_alt::No::Young(e)) => bail!("NOT YET: {e} (now {slot})"), Err(arbx::markhor_alt::No::Bad(e)) => bail!("NOT USABLE: {e}") }
        }
        x => bail!("unknown command {x} (pools-list | pools-create | pools-show | list | create | extend | freeze | show | probe | guard-probe)"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// the pools table: made only behind the words typed on a terminal; the dry print needs no network
    #[test]
    fn dip115_pools_word() {
        assert!(typed(POOLS_WORD, true).is_ok() && typed(&format!("{POOLS_WORD}\n"), true).is_ok()); for (w, t) in [(POOLS_WORD, false), ("yes", true), ("", true), ("make the pools table", true)] { assert!(typed(w, t).unwrap_err().to_string().contains("nothing was sent")); }
        let l = arbx::markhor_alt::list(&[9; 32], Some([7; 32])); assert_eq!(pools_print(&l, [9; 32], 10_000, 1).unwrap().1.len(), 3); let s = include_str!("buyalt_ops.rs"); let c = &s[s.find("\"pools-create\" =>").unwrap()..s.find("\"pools-show\" =>").unwrap()]; assert!(c.find("typed(&l").unwrap() < c.find("ixs, true)").unwrap() && c.matches(", true)").count() == 1, "nothing leaves before the words");
    }
    #[test]
    fn keystores_and_unknown_flags_are_refused() {
        for p in ["/home/it/sniper-keys/ams3.enc", "/x/sniper-keys/program-payer.json", "/tmp/wallet.enc", "/x/keystore-v3.json"] {
            assert!(keypair(p).unwrap_err().to_string().contains("refusing to read an engine keystore"), "{p}");
        }
        let a = Args(["buyalt_ops", "create", "--cluster", "localhost", "--sned"].iter().map(|s| s.to_string()).collect());
        assert!(a.check().unwrap_err().to_string().contains("unknown flag --sned"), "a mistyped --send is refused, never a silent choice");
        let a = Args(["buyalt_ops", "create", "--cluster", "localhost", "--payer", "11111111111111111111111111111112"].iter().map(|s| s.to_string()).collect());
        a.check().unwrap();
        assert!(!a.has("--send"), "no --send: a dry run");
        let (p, k) = payer_of(&a).unwrap();
        assert!(k.is_none() && p[31] == 1, "a public key can only simulate");
        assert_eq!(url_of("localhost"), "http://127.0.0.1:8899");
    }
}
