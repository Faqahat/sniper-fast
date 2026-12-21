// =================================================================================================================================
// dip84 GUARD CONFIG (owner 20 Dec 2026, the wallet + guard rotation: /home/it/sniper-rotate/DESIGN.md, prerequisite 1).
//
// The snipe-guard program id was a compiled constant (CYBERjpcr..., ps68_cx / ps79_cx2 / ps71_lc / lc1ctl defaults); every rotation
// deploys a NEW guard program (its own id, the new trading wallet compiled in). Two optional start flags:
//
//   --guard-program PUBKEY   the run's guard program. It becomes the DEFAULT of every guard user: CROWDEXIT / CROWDEXIT2
//                            ("crowdexit_program"), LEADCOPY ("lc_program"), LC1 ("lc1_guard_program"), and the value of
//                            --presend-live-guard-program / --presend-live-wf1-guard-program when those are not given. A start
//                            flag or hot key naming ANOTHER program is refused (start: refuse to start; hot key: the key is refused,
//                            the old value stays). Any id other than CYBER.. needs --guard-expect (no unchecked guard).
//   --guard-expect SPEC      checked ON CHAIN before anything else of the dip run (fail closed; read-only RPC, nothing sent):
//                            sha:LEN:SHA256                      the programdata's ELF = exactly these LEN bytes (sha256), zeros after
//                            tpl:IFACE:LEN:OFF:SHA256            a rotation template: the ELF's LEN bytes with the 32 bytes at OFF
//                                                                zeroed hash to SHA256; the 16-byte id block before OFF carries the
//                                                                template MAGIC and INTERFACE VERSION IFACE (which this engine must
//                                                                support: SUPPORTED_IFACE), and the 32 bytes AT OFF are OUR wallet
//                                                                (then the wallet counts as compiled in: no allowlist account).
//
// BOTH ABSENT = dip83 BYTE FOR BYTE: every default is CYBER.., no check, no new line (the golden test dip84_golden_tests.rs).
// =================================================================================================================================
use super::*;

pub const FLAG_PROGRAM: &str = "--guard-program";
pub const FLAG_EXPECT: &str = "--guard-expect";
/// today's guard (v0.4, deployed 12 Dec 2026): the default when --guard-program is absent
pub const CYBER: &str = "CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ";
/// the rotation template's id block: MAGIC (8) | INTERFACE VERSION u32 LE | reserved u32 | WALLET (32) (sniper-rotate/guard)
pub const MAGIC: [u8; 8] = [0x9e, 0x3b, 0xd1, 0x07, 0xc4, 0x58, 0xa2, 0xf6];
/// the guard interfaces this engine builds instructions for (4 = snipe-guard v0.4's ops: ASSERT 0x54 <= 12 floors, the allowlist
/// ops, WF1 0x57)
pub const SUPPORTED_IFACE: [u32; 1] = [4];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expect {
    Sha { len: usize, sha: [u8; 32] },
    Tpl { iface: u32, len: usize, off: usize, sha: [u8; 32] },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct St {
    /// Some = --guard-program given
    pub program: Option<Pk>,
    pub expect: Option<Expect>,
    /// a wallet the start check PROVED compiled into the guard (tpl): treated as compiled in
    pub compiled: Option<Pk>,
}

// the run's state: one per process (tests: one per thread, so parallel tests never see each other's flags)
#[cfg(not(test))]
static ST: std::sync::RwLock<Option<St>> = std::sync::RwLock::new(None);
#[cfg(not(test))]
fn get() -> Option<St> { ST.read().unwrap().clone() }
#[cfg(not(test))]
pub fn set(s: Option<St>) { *ST.write().unwrap() = s; }
#[cfg(test)]
thread_local! { static ST: std::cell::RefCell<Option<St>> = const { std::cell::RefCell::new(None) }; }
#[cfg(test)]
fn get() -> Option<St> { ST.with(|s| s.borrow().clone()) }
#[cfg(test)]
pub fn set(s: Option<St>) { ST.with(|x| *x.borrow_mut() = s); }

fn pk_strict(f: &str, s: &str) -> Result<Pk> {
    let v = bs58::decode(s.trim()).into_vec().map_err(|_| anyhow::anyhow!("{f} {s}: not a base58 public key"))?;
    let k = <[u8; 32]>::try_from(v).map_err(|_| anyhow::anyhow!("{f} {s}: not a 32-byte public key"))?;
    if b58(&k) != s.trim() { bail!("{f} {s}: not a canonical base58 public key"); }
    Ok(k)
}
fn hex32(f: &str, s: &str) -> Result<[u8; 32]> {
    let s = s.trim();
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) { bail!("{f}: '{s}' is not a sha256 (64 hex digits)"); }
    let mut o = [0u8; 32];
    for (i, b) in o.iter_mut().enumerate() { *b = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap_or(0); }
    Ok(o)
}
fn hexs(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }

pub fn parse_expect(s: &str) -> Result<Expect> {
    let p: Vec<&str> = s.trim().split(':').collect();
    let num = |x: &str, what: &str| x.trim().parse::<usize>().map_err(|_| anyhow::anyhow!("{FLAG_EXPECT} {s}: {what} '{x}' is not a whole number"));
    match p.as_slice() {
        ["sha", len, sha] => {
            let len = num(len, "LEN")?;
            if !(1..=10_485_760).contains(&len) { bail!("{FLAG_EXPECT} {s}: LEN 1..10485760"); }
            Ok(Expect::Sha { len, sha: hex32(FLAG_EXPECT, sha)? })
        }
        ["tpl", iface, len, off, sha] => {
            let (iface, len, off) = (num(iface, "IFACE")? as u32, num(len, "LEN")?, num(off, "OFF")?);
            if !(1..=10_485_760).contains(&len) { bail!("{FLAG_EXPECT} {s}: LEN 1..10485760"); }
            if off < 16 || off + 32 > len { bail!("{FLAG_EXPECT} {s}: OFF must leave the 16-byte id block before it and the wallet inside LEN"); }
            if !SUPPORTED_IFACE.contains(&iface) { bail!("{FLAG_EXPECT} {s}: interface version {iface} is not one this engine was built for ({SUPPORTED_IFACE:?}): refusing to start"); }
            Ok(Expect::Tpl { iface, len, off, sha: hex32(FLAG_EXPECT, sha)? })
        }
        _ => bail!("{FLAG_EXPECT} {s}: sha:LEN:SHA256 | tpl:IFACE:LEN:OFF:SHA256"),
    }
}

/// the two flags -> the state (None: both absent = dip83). `others` = the per-arm program flags given at start
/// (--presend-live-guard-program, --presend-live-wf1-guard-program): they must name the same program
pub fn parse(arg: &dyn Fn(&str) -> Option<String>, has: &dyn Fn(&str) -> bool) -> Result<Option<St>> {
    for f in [FLAG_PROGRAM, FLAG_EXPECT] { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
    let program = arg(FLAG_PROGRAM).map(|s| pk_strict(FLAG_PROGRAM, &s)).transpose()?;
    let expect = arg(FLAG_EXPECT).map(|s| parse_expect(&s)).transpose()?;
    if program.is_none() && expect.is_none() { return Ok(None); }
    if let Some(g) = program {
        if g == [0u8; 32] || g == *arbx::snipe::PUMP || g == *arbx::pda::TOKEN_2022 || g == *arbx::pda::TOKEN_PROGRAM { bail!("{FLAG_PROGRAM}: that is not a guard program"); }
        if g != arbx::tx::pk(CYBER) && expect.is_none() { bail!("{FLAG_PROGRAM} {} needs {FLAG_EXPECT} (a new guard is checked on chain before the run): refusing to start", b58(&g)); }
    }
    let eff = program.unwrap_or_else(|| arbx::tx::pk(CYBER));
    for f in [ps43_guard::FLAG_PROGRAM, "--presend-live-wf1-guard-program"] {
        if let Some(v) = arg(f) {
            if pk_strict(f, &v).ok() != Some(eff) { bail!("{f} {v} is not the run's guard {} ({FLAG_PROGRAM}): one guard per run, refusing to start", b58(&eff)); }
        }
    }
    Ok(Some(St { program, expect, compiled: None }))
}

/// called once at the start of the dip run (before any config that takes a guard default)
pub fn init_from_args() -> Result<Option<St>> {
    let s = parse(&|f| arg(f), &|f| has(f))?;
    set(s.clone());
    Ok(s)
}
/// the same over an explicit argv (tests)
#[cfg(test)]
pub fn init_from_args_with(v: &[&str]) -> Result<Option<St>> {
    let has = |x: &str| v.contains(&x);
    let arg = |x: &str| v.iter().position(|y| *y == x).and_then(|i| v.get(i + 1)).map(|s| s.to_string());
    let s = parse(&arg, &has)?;
    set(s.clone());
    Ok(s)
}

/// --guard-program when given
pub fn override_pk() -> Option<Pk> { get().and_then(|s| s.program) }
/// the default program of every guard user: --guard-program, else CYBER..
pub fn program() -> Pk { override_pk().unwrap_or_else(|| arbx::tx::pk(CYBER)) }
/// a hot key's program: allowed unless --guard-program names another one
pub fn hot_ok(p: &Pk) -> bool { override_pk().is_none_or(|g| g == *p) }
pub fn hot_err() -> String { format!("not the run's guard {} (--guard-program): one guard per run", override_pk().map(|g| b58(&g)).unwrap_or_default()) }
/// our wallet is compiled into the guard: the program's own list (snipe-guard v0.4's COMPILED) or PROVED by the tpl start check
pub fn is_compiled(user: &Pk) -> bool { snipe_guard::logic::is_compiled(user) || get().and_then(|s| s.compiled).is_some_and(|c| c == *user) }
/// the allowlist a guard instruction carries: none for a compiled wallet (snipe-guard's own client drops it for its COMPILED; this
/// also drops it for a wallet the tpl check proved compiled in). Without --guard-expect tpl: exactly the client's own answer
pub fn allowlist_for(user: &Pk, al: Option<Pk>) -> Option<Pk> { if is_compiled(user) { None } else { al } }

/// THE IMAGE CHECK (pure): `elf` = the programdata account's data after its 45-byte header. Ok(the line) or the refusal
pub fn check_image(elf: &[u8], ex: &Expect, user: &Pk) -> std::result::Result<String, String> {
    use sha2::Digest;
    let (len, sha) = match ex { Expect::Sha { len, sha } | Expect::Tpl { len, sha, .. } => (*len, *sha) };
    if elf.len() < len { return Err(format!("the on-chain program is {} bytes, the expected image {len}", elf.len())); }
    if elf[len..].iter().any(|b| *b != 0) { return Err(format!("the on-chain program has {} non-zero bytes past the expected {len}", elf[len..].iter().filter(|b| **b != 0).count())); }
    let mut img = elf[..len].to_vec();
    let what = match ex {
        Expect::Sha { .. } => "image".to_string(),
        Expect::Tpl { iface, off, .. } => {
            let off = *off;
            if img[off - 16..off - 8] != MAGIC { return Err(format!("no rotation-template id block at offset {} (magic {})", off - 16, hexs(&img[off - 16..off - 8]))); }
            let iv = u32::from_le_bytes(img[off - 8..off - 4].try_into().unwrap_or([0; 4]));
            if iv != *iface { return Err(format!("the guard's interface version is {iv}, expected {iface}")); }
            if !SUPPORTED_IFACE.contains(&iv) { return Err(format!("interface version {iv} is not one this engine was built for ({SUPPORTED_IFACE:?})")); }
            let w: [u8; 32] = img[off..off + 32].try_into().unwrap_or([0; 32]);
            if w != *user { return Err(format!("the guard is compiled for wallet {}, not our wallet {}", b58(&w), b58(user))); }
            for b in &mut img[off..off + 32] { *b = 0; }
            format!("template iface {iv}, wallet {} compiled in at offset {off}", b58(&w))
        }
    };
    let got: [u8; 32] = sha2::Sha256::digest(&img).into();
    if got != sha { return Err(format!("the on-chain {what} hashes to {}, expected {}", hexs(&got), hexs(&sha))); }
    Ok(format!("{what}, {len} bytes, sha256 {}", hexs(&sha)))
}

/// THE START CHECK (fail closed, read-only RPC): nothing without --guard-expect (= dip83). Reads the program account (loader v3,
/// executable) -> its programdata -> the image check. A tpl pass records our wallet as compiled in.
pub async fn start_check(rpc: &rpc::Rpc, user: Pk) -> Result<Option<String>> {
    let Some(st) = get() else { return Ok(None) };
    let Some(ex) = st.expect.clone() else { return Ok(None) };
    let prog = st.program.unwrap_or_else(|| arbx::tx::pk(CYBER));
    use base64::Engine as _;
    let b64 = |v: &serde_json::Value| -> Option<Vec<u8>> { base64::engine::general_purpose::STANDARD.decode(v["value"]["data"][0].as_str()?).ok() };
    let pa = rpc.call("getAccountInfo", serde_json::json!([b58(&prog), { "encoding": "base64", "commitment": "confirmed" }])).await.context("getAccountInfo(guard program)")?;
    if pa["value"].is_null() { bail!("GUARD {}: no such account on this cluster: refusing to start", b58(&prog)); }
    if pa["value"]["executable"].as_bool() != Some(true) || pa["value"]["owner"].as_str() != Some("BPFLoaderUpgradeab1e11111111111111111111111") {
        bail!("GUARD {}: not an executable upgradeable-loader program: refusing to start", b58(&prog));
    }
    let d = b64(&pa).context("guard program account data")?;
    if d.len() < 36 || d[0..4] != [2, 0, 0, 0] { bail!("GUARD {}: not a loader-v3 program account: refusing to start", b58(&prog)); }
    let pd: Pk = d[4..36].try_into().unwrap_or([0; 32]);
    let pv = rpc.call("getAccountInfo", serde_json::json!([b58(&pd), { "encoding": "base64", "commitment": "confirmed" }])).await.context("getAccountInfo(guard programdata)")?;
    let pdd = b64(&pv).context("guard programdata")?;
    if pdd.len() < 45 || pdd[0..4] != [3, 0, 0, 0] { bail!("GUARD {}: programdata {} is not loader-v3 programdata: refusing to start", b58(&prog), b58(&pd)); }
    let line = check_image(&pdd[45..], &ex, &user).map_err(|e| anyhow::anyhow!("GUARD {} CHECK FAILED: {e}: refusing to start (fail closed)", b58(&prog)))?;
    if matches!(ex, Expect::Tpl { .. }) { set(Some(St { compiled: Some(user), ..st })); }
    let line = format!("GUARD PROGRAM {} verified on chain (dip84 {FLAG_EXPECT}): {line}", b58(&prog));
    eprintln!("{line}");
    Ok(Some(line))
}
