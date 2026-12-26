//! dip105 GBX: Astralane's Gravity Block Exchange as a carrier of pre-sent buys (facts: sniper-handoff/dip105/GBX_FACTS.md).
//!
//! WHAT IT IS (their public docs and protos, github.com/Astralane/gbx-protos, read 26 Dec 2026): a searcher gRPC that is wire-compatible with
//! Jito's (`auth.AuthService` challenge-response with ANY keypair, `searcher.SearcherService/SendBundle`). A bundle "lands all or nothing";
//! "if any transaction reverts, the entire bundle is dropped and does not land on-chain"; it is paid by the transactions' priority fee alone (at
//! least 5,000 lamports, "higher fees will result in higher priority"); it lands only in slots led by validators connected to GBX
//! (`GetConnectedLeaders`, keyless). Two fields beyond Jito's `Bundle`: `slot` (5) = "the bundle may only land in this slot" and
//! `target_accounts` (6) = "the builder will consider the bundle after transactions that write to these accounts".
//!
//! WHAT THIS BUILD DOES: it builds the exact request (`request`), keeps the connected list (`Book`, fetched by `Gbx::leaders` off the hot
//! path), keeps an auth token fresh off the hot path (`Gbx::keep_token`), limits the rate per auth key and region (`Limiter`) and can send
//! (`Gbx::send`). dip107: **`RELEASED` is true: this build CAN log in and send.** Whether it does is the engine's gate (ps105_gbx.rs: live only
//! from a running log, with its money written, under its caps). With the environment variable GBX_LOCAL_ONLY set (every test run and dry run
//! sets it) an authenticated call leaves only for an endpoint on this machine, as in dip105.
//!
//! THE EXPENSIVE MISTAKE would be a transaction signed with a GBX fee (millions of lamports of priority) that reaches a leader the NORMAL
//! way: it would land failed and pay that fee. So `twin_ixs` makes the GBX copy only from a finished try that can succeed in no other way
//! than by a buy (`jitotip::can_tip`: a guard first, the non-idempotent account creation, exactly one pump buy with a real least amount), and
//! the engine hands the copy to a `Gbx` only: it has no other way out (`send::Path::send` refuses a gbx-bundle path).
use crate::build::Ix;
use crate::feeds::clock::now_ns;
use crate::send::jito::{self, CachedToken, GrpcStatus};
use crate::tx::Pk;
use anyhow::{bail, Context, Result};
use ed25519_dalek::{Signer, SigningKey};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tonic::codec::ProstCodec;
use tonic::transport::{Channel, Endpoint};

/// dip107: the release. A login or a bundle to a real endpoint is possible; the engine's gate decides (the owner's yes is for each real use)
pub const RELEASED: bool = true;
/// the tests' and dry runs' lock: with this variable set, no authenticated call leaves for an endpoint that is not on this machine
pub const LOCAL_ONLY_ENV: &str = "GBX_LOCAL_ONLY";
fn local_only() -> bool { static L: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *L.get_or_init(|| cfg!(test) || std::env::var_os(LOCAL_ONLY_ENV).is_some()) }
/// their documented minimum priority fee of a bundle, lamports
pub const MIN_FEE: u64 = 5_000;
/// the most a GBX try may pay as priority fee, whatever a plan or a key says (the rivals pay 1.8-8 M; lamports)
pub const MAX_FEE: u64 = 10_000_000;
/// their limit of target accounts a bundle
pub const MAX_TARGETS: usize = 16;
/// "Without registration you get 5 requests/s per key per region"
pub const FREE_PER_SEC: u32 = 5;
/// the most an entry may ask for (a registered key)
pub const MAX_PER_SEC: u32 = 50;
/// the send path uses the cached token only while it has this much life left
pub const SEND_MIN_LEFT_MS: i64 = 5_000;
/// dip107: the least time between two logins of one key at one endpoint, whatever the endpoint answers (a token without an expiry, or
/// one that is dead on arrival, must not become a login loop)
pub const LOGIN_GAP: Duration = Duration::from_secs(5);
const RENEW_MARGIN_MS: i64 = 30_000;
pub const SEND_BUNDLE: &str = "/searcher.SearcherService/SendBundle";
pub const GET_REGIONS: &str = "/searcher.SearcherService/GetRegions";
pub const GET_LEADERS: &str = "/searcher.SearcherService/GetConnectedLeaders";
pub const GET_LEADERS_REGIONED: &str = "/searcher.SearcherService/GetConnectedLeadersRegioned";
pub const AUTH_CHALLENGE: &str = "/auth.AuthService/GenerateAuthChallenge";
pub const AUTH_TOKENS: &str = "/auth.AuthService/GenerateAuthTokens";
pub const AUTH_REFRESH: &str = "/auth.AuthService/RefreshAccessToken";

// ---------- bundle.proto, searcher.proto of gbx-protos (commit 57f628d, 18 Nov 2026): only what we send and read
#[derive(Clone, PartialEq, prost::Message)]
pub struct Bundle {
    #[prost(message, repeated, tag = "3")] pub packets: Vec<jito::Packet>,
    /// "Indices into packets for transactions that may be dropped from the bundle": never set by us (all or nothing)
    #[prost(uint32, repeated, tag = "4")] pub dropping_indices: Vec<u32>,
    /// "If set, the bundle may only land in this slot"
    #[prost(uint64, optional, tag = "5")] pub slot: Option<u64>,
    /// "Accounts that this bundle is targeting. Each account must be 32 bytes, max 16 ... The builder will consider the bundle after
    /// transactions that write to these accounts"
    #[prost(bytes = "vec", repeated, tag = "6")] pub target_accounts: Vec<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "7")] pub target_bundle_id: Option<Vec<u8>>,
}
#[derive(Clone, PartialEq, prost::Message)]
pub struct SendBundleRequest { #[prost(message, optional, tag = "1")] pub bundle: Option<Bundle> }
#[derive(Clone, PartialEq, prost::Message)]
pub struct SlotList { #[prost(uint64, repeated, tag = "1")] pub slots: Vec<u64> }
#[derive(Clone, PartialEq, prost::Message)]
pub struct ConnectedLeadersRequest {}
#[derive(Clone, PartialEq, prost::Message)]
pub struct ConnectedLeadersResponse { #[prost(map = "string, message", tag = "1")] pub connected_validators: HashMap<String, SlotList> }
#[derive(Clone, PartialEq, prost::Message)]
pub struct ConnectedLeadersRegionedRequest { #[prost(string, repeated, tag = "1")] pub regions: Vec<String> }
#[derive(Clone, PartialEq, prost::Message)]
pub struct ConnectedLeadersRegionedResponse { #[prost(map = "string, message", tag = "1")] pub connected_validators: HashMap<String, ConnectedLeadersResponse> }
#[derive(Clone, PartialEq, prost::Message)]
pub struct GetRegionsRequest {}
#[derive(Clone, PartialEq, prost::Message)]
pub struct GetRegionsResponse {
    #[prost(string, tag = "1")] pub current_region: String,
    #[prost(string, repeated, tag = "2")] pub available_regions: Vec<String>,
}

/// THE REQUEST: one signed transaction as a one-transaction bundle for `slot`, watching `targets` (the coin's curve). No header, no packet
/// meta (their own example sends none), no dropping index
pub fn request(tx: &[u8], slot: u64, targets: &[Pk]) -> SendBundleRequest {
    SendBundleRequest { bundle: Some(Bundle { packets: vec![jito::Packet { data: tx.to_vec(), meta: None }], dropping_indices: Vec::new(), slot: Some(slot),
        target_accounts: targets.iter().take(MAX_TARGETS).map(|t| t.to_vec()).collect(), target_bundle_id: None }) }
}
/// the request's bytes as they go over the wire inside the gRPC frame
pub fn encode(r: &SendBundleRequest) -> Vec<u8> { prost::Message::encode_to_vec(r) }
/// sha256 of those bytes, hex (the journal's `req_sha256`)
pub fn digest(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// the lowest CU price (micro-lamports) whose limit x price is GBX's minimum of 5,000 lamports in full (rounded up)
pub fn min_price(cu_limit: u32) -> u64 { ((MIN_FEE as u128 * 1_000_000).div_ceil(cu_limit.max(1) as u128)) as u64 }
/// the CU price (micro-lamports) for a priority fee of `fee` lamports at `cu_limit`: rounded DOWN, so the chain (which rounds the fee up)
/// charges exactly `fee` and never more (a fee is a ceiling: the cap holds to the lamport); never under `min_price`
pub fn price_for(fee: u64, cu_limit: u32) -> u64 { ((fee as u128 * 1_000_000 / cu_limit.max(1) as u128) as u64).max(min_price(cu_limit)) }
/// the priority fee (lamports) the chain charges for a limit and a price: rounded up, as the chain does
pub fn fee_of(cu_limit: u32, cu_price: u64) -> u64 { ((cu_limit as u128 * cu_price as u128).div_ceil(1_000_000)) as u64 }

pub const BAD_FEE: &str = "gbx_bad_fee";
pub const NO_BUDGET: &str = "gbx_no_compute_budget";

/// THE GBX COPY of a finished try's instructions: the same list with the CU price that pays `fee` lamports, and without the transfers
/// that stand behind the buy (the lane's tip, a planned Jito tip: GBX takes no tip). Err: why not (nothing is made):
///   * the fee is outside MIN_FEE..=MAX_FEE,
///   * the list does not start with SetComputeUnitLimit, SetComputeUnitPrice,
///   * the list could succeed without a buy (`jitotip::can_tip`'s reasons: a set-up, a probe, a close, a sell, a lean try ...).
/// `bump`: micro-lamports OFF the price (`bump_of`; on top of it only at GBX's minimum). Two copies of one window would else be the same
/// bytes, so the same signature (the tips that tell the normal tries apart are gone): a duplicate. The fee stays the asked one or a few
/// lamports under it (at most 63 micro-lamports a unit: 7 lamports at 110,000 units)
/// -> (the instructions, the CU limit, the CU price signed)
/// THE BUMP OF A COPY: its place among the slot's copies of its window (0..=7) + 8 x (its slot mod 8). So no two copies of a window are the
/// same transaction, in one slot or in neighbouring slots (whose tries can share deadline, limit and blockhash): each bundle is its own
/// signature, and the main loop has one try for each
pub fn bump_of(slot: u64, i: u32) -> u64 { i.min(7) as u64 + 8 * (slot % 8) }
pub fn twin_ixs(ixs: &[Ix], user: &Pk, fee: u64, bump: u64) -> std::result::Result<(Vec<Ix>, u32, u64), &'static str> {
    if !(MIN_FEE..=MAX_FEE).contains(&fee) { return Err(BAD_FEE); }
    let cb = |i: usize, tag: u8, len: usize| ixs.get(i).filter(|x| x.program == crate::tx::COMPUTE_BUDGET && x.data.len() == len && x.data[0] == tag);
    let (Some(l), Some(_)) = (cb(0, 2, 5), cb(1, 3, 9)) else { return Err(NO_BUDGET) };
    let cu_limit = u32::from_le_bytes(l.data[1..5].try_into().unwrap());
    crate::jitotip::can_tip(ixs, user)?;
    let buy = ixs.iter().position(|x| x.program == *crate::snipe::PUMP).ok_or(crate::jitotip::NO_BUY)?;
    let (p0, bump) = (price_for(fee, cu_limit), bump.min(64));
    let price = if p0 >= min_price(cu_limit) + bump { p0 - bump } else { p0 + bump };
    let mut out = Vec::with_capacity(ixs.len());
    for (i, x) in ixs.iter().enumerate() {
        if i == 1 { out.push(crate::build::cu_price_ix(price)); continue; }
        // a System transfer behind the buy is a tip (the lane's, Jito's): not on a GBX try
        if i > buy && x.program == *crate::pda::SYSTEM_PROGRAM && x.data.len() == 12 && x.data[..4] == [2, 0, 0, 0] { continue; }
        out.push(x.clone());
    }
    Ok((out, cu_limit, price))
}

// ---------------------------------------------------------------------------------------------------------------- the auth key's file
/// THE GBX AUTH KEYPAIR from its file (a JSON array of the 64 secret-key bytes, as solana-keygen writes it). dip107:
///   * a path that names `sniper-keys` is REFUSED unread: that is where the wallets and program keys live, never a login key;
///   * NOTHING OF THE FILE'S CONTENT is ever in an error: a parser's message can quote what it read (a key written as text would be shown)
pub fn load_auth_key(path: &str) -> Result<SigningKey> {
    if path.to_ascii_lowercase().contains("sniper-keys") { bail!("gbx auth key: the path names sniper-keys: refused unread (a GBX login key is a fresh keypair file of its own, never kept with the wallets)"); }
    let path = match path.strip_prefix("~/") { Some(rest) => format!("{}/{rest}", std::env::var("HOME").unwrap_or_default()), None => path.to_string() };
    let text = std::fs::read_to_string(&path).map_err(|e| anyhow::anyhow!("gbx auth key {path}: {:?}", e.kind()))?;
    let bytes: Vec<u8> = serde_json::from_str(&text).map_err(|_| anyhow::anyhow!("gbx auth key {path}: not a JSON array of 64 numbers (its content is never shown)"))?;
    if bytes.len() != 64 { bail!("gbx auth key {path}: {} bytes, a keypair has 64", bytes.len()); }
    let key = SigningKey::from_bytes(bytes[..32].try_into().unwrap());
    if key.verifying_key().as_bytes()[..] != bytes[32..] { bail!("gbx auth key {path}: the public half does not match the secret half"); }
    Ok(key)
}

// ---------------------------------------------------------------------------------------------------------------- the first contact's probe
/// A PROBE BUNDLE'S INSTRUCTIONS: the compute budget (limit 100,000 + `k`, the price that pays GBX's minimum of 5,000 lamports) and `guard`,
/// a slot-deadline check whose deadline is long past, so the transaction can only FAIL on chain. Nothing else: no pump instruction, no token
/// program, no transfer. It cannot buy, sell or move anything; if it ever landed it would fail and cost its fee (10,000 lamports).
/// `k` (0..=15) makes each probe of a run its own bytes
pub fn probe_ixs(guard: Ix, k: u32) -> Vec<Ix> {
    let limit = 100_000 + k.min(15);
    vec![crate::build::cu_limit_ix(limit), crate::build::cu_price_ix(min_price(limit)), guard]
}
/// is this list a probe and nothing more: exactly the two compute-budget instructions and ONE instruction of a program that is none of
/// pump, System, the token programs or the account program
pub fn probe_ok(ixs: &[Ix]) -> bool {
    let cb = |i: usize, tag: u8| ixs.get(i).is_some_and(|x| x.program == crate::tx::COMPUTE_BUDGET && x.data.first() == Some(&tag));
    let bad = |p: &Pk| *p == *crate::snipe::PUMP || *p == *crate::pda::SYSTEM_PROGRAM || *p == *crate::pda::TOKEN_PROGRAM || *p == *crate::pda::TOKEN_2022 || *p == *crate::pda::ATA_PROGRAM || *p == crate::tx::COMPUTE_BUDGET;
    ixs.len() == 3 && cb(0, 2) && cb(1, 3) && !bad(&ixs[2].program) && !ixs[2].data.is_empty()
}

// ---------------------------------------------------------------------------------------------------------------- the run's caps (a file)
/// What GBX has done in this RUN, kept in a file beside the journal so that a restart of the engine goes on with it: engine starts, fills
/// through GBX, the priority fees GBX has cost (lamports: every fill's AND every failed landing's), bundles sent, GBX-priced transactions
/// seen FAILED on chain (a probe that landed counts as one), probes sent, the slot of the newest copy sent (an engine started after
/// it sends nothing until that copy is surely dead), and EVERY COPY THAT IS STILL OUT with its fee (`out`): an engine started after
/// this file was written counts those fees as PAID and knows those signatures, so that one of them landing failed still raises the alarm.
/// dip109: `ghosts` = the copies of the engines BEFORE this start that nobody has an answer for yet (their fees are in `fees` already): they stay
/// in the file until they are answered, so a second and a third restart know them too. A file without one is dip107's, letter for letter
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Caps { pub starts: u64, pub fills: u64, pub fees: u64, pub sent: u64, pub failed: u64, pub probes: u64, pub last: u64, pub out: Vec<OutCopy>, pub ghosts: Vec<OutCopy> }
/// a copy that is out: its signature, its priority fee, the slot it was for, its window
#[derive(Clone, Debug, PartialEq)]
pub struct OutCopy { pub sig: [u8; 64], pub prio: u64, pub slot: u64, pub w: u64 }
/// the first line of the caps file
pub const CAPS_HEAD: &str = "gbxcaps 2";
/// THE RUN'S JOURNAL, READ FOR A SIGN THAT GBX'S CAPS FILE WAS EVER OPENED IN THIS RUN (the record the engine writes each time it opens
/// the file). true with the caps file missing = the file is gone: its counts must not start from zero
pub fn journal_has_gbx(path: &str) -> std::io::Result<bool> {
    use std::io::BufRead;
    const NEEDLE: &[u8] = br#""ev":"gbx_caps""#;
    let mut r = std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(path)?);
    let mut line = Vec::with_capacity(4_096);
    loop {
        line.clear();
        if r.read_until(b'\n', &mut line)? == 0 { return Ok(false); }
        // ("ev" is the record's first key: the line's first bytes are enough; a journal line can be long)
        if line.len() >= NEEDLE.len() && line.windows(NEEDLE.len()).take(64).any(|w| w == NEEDLE) { return Ok(true); }
    }
}
fn fnv(s: &str) -> u64 { s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)) }
impl Caps {
    pub fn text(&self) -> String {
        let mut s = format!("{CAPS_HEAD}\nstarts {}\nfills {}\nfees {}\nsent {}\nfailed {}\nprobes {}\nlast {}\n", self.starts, self.fills, self.fees, self.sent, self.failed, self.probes, self.last);
        for (k, v) in [("out", &self.out), ("ghost", &self.ghosts)] { for o in v { s += &format!("{k} {} {} {} {}\n", bs58::encode(&o.sig).into_string(), o.prio, o.slot, o.w); } }
        format!("{s}end {:016x}\n", fnv(&s))
    }
    pub fn parse(t: &str) -> std::result::Result<Caps, String> {
        let at = t.rfind("end ").ok_or("no end line: the file is cut off")?;
        if t[at..].trim() != format!("end {:016x}", fnv(&t[..at])) { return Err("damaged: its check sum is wrong".into()); }
        let mut l = t[..at].lines();
        if l.next() != Some(CAPS_HEAD) { return Err("not a GBX caps file of this build".into()); }
        let mut c = Caps::default();
        let mut seen = 0u32;
        for x in l {
            if let Some((o, ghost)) = x.strip_prefix("out ").map(|o| (o, false)).or_else(|| x.strip_prefix("ghost ").map(|o| (o, true))) {
                let f: Vec<&str> = o.split(' ').collect();
                let sig = f.first().and_then(|b| bs58::decode(b).into_vec().ok()).and_then(|b| <[u8; 64]>::try_from(b).ok());
                let n = |i: usize| f.get(i).and_then(|v| v.parse::<u64>().ok());
                match (f.len(), sig, n(1), n(2), n(3)) { (4, Some(sig), Some(prio), Some(slot), Some(w)) => if ghost { &mut c.ghosts } else { &mut c.out }.push(OutCopy { sig, prio, slot, w }), _ => return Err(format!("bad line: {x}")) }
                continue;
            }
            let (k, v) = x.split_once(' ').ok_or_else(|| format!("bad line: {x}"))?;
            let v: u64 = v.parse().map_err(|_| format!("bad number: {x}"))?;
            match k { "starts" => c.starts = v, "fills" => c.fills = v, "fees" => c.fees = v, "sent" => c.sent = v, "failed" => c.failed = v, "probes" => c.probes = v, "last" => c.last = v, _ => return Err(format!("unknown line: {x}")) }
            seen += 1;
        }
        if seen != 7 { return Err("a line is missing".into()); }
        Ok(c)
    }
    /// written whole beside the old one, then moved over it: a crash leaves the old file or the new one, never half of one
    pub fn save(&self, path: &str) -> std::result::Result<(), String> {
        let tmp = format!("{path}.tmp");
        std::fs::write(&tmp, self.text()).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| format!("{path}: {e}"))
    }
    /// the run's file at an engine start: read (none yet: a new one), one more start counted, written back. Err: it cannot be read or written
    /// (then there is no live). THE COPIES THE ENGINE BEFORE THIS START STILL HAD OUT: their fees are counted as PAID now (this engine
    /// cannot know what became of them: the cap must not be spent a second time), and they are given back as `ghosts`, for the book. dip109: those of
    /// the starts before that one with them (counted as paid ONCE, at the first start after theirs), and all of them stay in the file
    pub fn start(path: &str) -> std::result::Result<(Caps, Vec<OutCopy>), String> {
        let mut c = match std::fs::read_to_string(path) { Ok(t) => Caps::parse(&t).map_err(|e| format!("{path}: {e}"))?, Err(e) if e.kind() == std::io::ErrorKind::NotFound => Caps::default(), Err(e) => return Err(format!("{path}: {e}")) };
        c.starts += 1;
        let out = std::mem::take(&mut c.out);
        c.fees += out.iter().map(|o| o.prio).sum::<u64>();
        // (a copy that was not registered yet has no slot of its own in the file: the newest one known then, not a later engine's)
        let last = c.last;
        c.ghosts.extend(out.into_iter().map(|o| OutCopy { slot: if o.slot > 0 { o.slot } else { last }, ..o }));
        c.save(path)?;
        let ghosts = c.ghosts.clone();
        Ok((c, ghosts))
    }
}

/// THE CAPS FILE'S WRITER: a thread of its own (as SELLER's caps: the engine's main loop never waits for a disk). The newest counts sent to
/// it win; whoever sent an answer channel with its counts gets `true` after a write that took them in, `false` after one that failed; a
/// failed write is also told in `bad` (the flag, the error's text). The thread ends when the sender is dropped
pub struct CapsWriter { pub tx: crossbeam_channel::Sender<(Caps, Option<crossbeam_channel::Sender<bool>>)>, pub bad: Arc<(AtomicBool, Mutex<Option<String>>)> }
pub fn caps_writer(path: String) -> std::io::Result<CapsWriter> {
    let (tx, rx) = crossbeam_channel::unbounded::<(Caps, Option<crossbeam_channel::Sender<bool>>)>();
    let bad: Arc<(AtomicBool, Mutex<Option<String>>)> = Default::default();
    let b = bad.clone();
    std::thread::Builder::new().name("gbx-caps".into()).spawn(move || while let Ok((mut c, a)) = rx.recv() {
        let mut acks: Vec<crossbeam_channel::Sender<bool>> = a.into_iter().collect();
        while let Ok((n, a)) = rx.try_recv() { c = n; acks.extend(a); }
        let r = c.save(&path);
        if let Err(e) = &r { *b.1.lock().unwrap_or_else(|e| e.into_inner()) = Some(e.clone()); b.0.store(true, Relaxed); }
        for a in acks { let _ = a.send(r.is_ok()); }
    })?;
    Ok(CapsWriter { tx, bad })
}

// ---------------------------------------------------------------------------------------------------------------- the connected list
/// GBX's connected validators and their leader slots, as one answer of GetConnectedLeadersRegioned gave them
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Book {
    /// when the answer came (unix ms); 0 = no list yet
    pub fetched_ms: i64,
    pub regions: Vec<String>,
    /// (identity, the region that serves it, its slots in the answer)
    pub validators: Vec<(String, u8, u32)>,
    /// (slot, validator) sorted by slot
    slots: Vec<(u64, u16)>,
}
impl Book {
    pub fn from_regioned(r: &ConnectedLeadersRegionedResponse, fetched_ms: i64) -> Book {
        let mut regions: Vec<String> = r.connected_validators.keys().cloned().collect();
        regions.sort();
        let mut b = Book { fetched_ms, regions, ..Default::default() };
        for (ri, rg) in b.regions.clone().iter().enumerate() {
            let mut vs: Vec<(&String, &SlotList)> = r.connected_validators[rg].connected_validators.iter().collect();
            vs.sort_by(|a, c| a.0.cmp(c.0));
            for (v, sl) in vs {
                let vi = b.validators.len() as u16;
                b.validators.push((v.clone(), ri as u8, sl.slots.len() as u32));
                b.slots.extend(sl.slots.iter().map(|s| (*s, vi)));
            }
        }
        b.slots.sort_unstable();
        // (a slot two validators claim would be a broken answer: the first stays)
        b.slots.dedup_by_key(|x| x.0);
        b
    }
    /// the list is there and not older than `max_age_ms`
    #[inline]
    pub fn fresh(&self, now_ms: i64, max_age_ms: i64) -> bool { self.fetched_ms > 0 && now_ms - self.fetched_ms <= max_age_ms }
    /// `slot` is a connected validator's: (its identity, its region)
    #[inline]
    pub fn at(&self, slot: u64) -> Option<(&str, &str)> {
        let i = self.slots.binary_search_by_key(&slot, |x| x.0).ok()?;
        let v = self.validators.get(self.slots[i].1 as usize)?;
        Some((v.0.as_str(), self.regions.get(v.1 as usize)?.as_str()))
    }
    pub fn n_slots(&self) -> usize { self.slots.len() }
    /// the first listed slot at or after `slot` (`region`: only that region's): (the slot, its validator, its region)
    pub fn next(&self, slot: u64, region: Option<&str>) -> Option<(u64, &str, &str)> {
        let i = self.slots.partition_point(|x| x.0 < slot);
        self.slots[i..].iter().find_map(|x| { let v = self.validators.get(x.1 as usize)?; let r = self.regions.get(v.1 as usize)?.as_str(); (region.is_none() || region == Some(r)).then_some((x.0, v.0.as_str(), r)) })
    }
    /// slots of the list at or after `slot`, by region
    pub fn ahead(&self, slot: u64) -> Vec<(String, usize)> {
        let i = self.slots.partition_point(|x| x.0 < slot);
        let mut n = vec![0usize; self.regions.len()];
        for x in &self.slots[i..] { if let Some(v) = self.validators.get(x.1 as usize) { n[v.1 as usize] += 1; } }
        self.regions.iter().cloned().zip(n).collect()
    }
}
/// the list as the sender reads it: a `try_lock`, never a wait (a refresh swapping it at that instant = no list for that try)
#[derive(Default)]
pub struct BookCell(Mutex<Arc<Book>>);
impl BookCell {
    #[inline]
    pub fn get(&self) -> Option<Arc<Book>> { self.0.try_lock().ok().map(|g| g.clone()) }
    pub fn set(&self, b: Book) { *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(b); }
}

// ---------------------------------------------------------------------------------------------------------------- the rate limit
/// At most `per_sec` requests in any rolling second, for one auth key in one region. Entries with the same key and endpoint share one
/// (`limiter`). `try_take` never waits: a busy lock counts as "no room"
pub struct Limiter { per_sec: AtomicU64, recent: Mutex<VecDeque<u64>> }
impl Limiter {
    pub fn new(per_sec: u32) -> Limiter { Limiter { per_sec: AtomicU64::new(per_sec.max(1) as u64), recent: Mutex::new(VecDeque::new()) } }
    pub fn per_sec(&self) -> u32 { self.per_sec.load(Relaxed) as u32 }
    /// one request at `now_ns` (any monotonic clock) if the second has room
    #[inline]
    pub fn try_take(&self, now_ns: u64) -> bool {
        let Ok(mut g) = self.recent.try_lock() else { return false };
        while g.front().is_some_and(|t| now_ns.saturating_sub(*t) >= 1_000_000_000) { g.pop_front(); }
        if g.len() as u64 >= self.per_sec.load(Relaxed) { return false; }
        g.push_back(now_ns);
        true
    }
}
/// the limiter of (auth key, endpoint host): made once; a second entry of the same key and host gets the same one, at the LOWER of the two rates
pub fn limiter(key: &Pk, host: &str, per_sec: u32) -> Arc<Limiter> {
    static ALL: Mutex<Vec<(Pk, String, Arc<Limiter>)>> = Mutex::new(Vec::new());
    let mut g = ALL.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(x) = g.iter().find(|x| x.0 == *key && x.1 == host) {
        if (per_sec.max(1) as u64) < x.2.per_sec.load(Relaxed) { x.2.per_sec.store(per_sec.max(1) as u64, Relaxed); }
        return x.2.clone();
    }
    let l = Arc::new(Limiter::new(per_sec));
    g.push((*key, host.to_string(), l.clone()));
    l
}

// ---------------------------------------------------------------------------------------------------------------- the client
/// why a bundle was not sent / what the endpoint said
#[derive(Debug)]
pub enum GbxError {
    /// the lock of tests and dry runs (GBX_LOCAL_ONLY) is set and the endpoint is not on this machine: no authenticated call
    NotReleased,
    /// no valid cached token (the send path never asks for one)
    AuthStale,
    /// the endpoint answered with a refusal (invalid, over the rate, not authorised ...): it cannot land
    Refused(tonic::Code, String),
    /// a timeout or a transport error: it may have reached the endpoint
    Other(String),
    /// dip107: the bundle's slot passed before a connection could take it: the bundle was NOT written
    Late,
}
impl std::fmt::Display for GbxError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            GbxError::NotReleased => f.write_str("gbx_not_released: no bundle and no login leaves for an endpoint that is not on this machine (GBX_LOCAL_ONLY is set: the lock of tests and dry runs)"),
            GbxError::AuthStale => f.write_str("gbx_auth_stale: no valid cached auth token"),
            GbxError::Refused(c, m) => write!(f, "refused ({c:?}): {m}"),
            GbxError::Other(m) => f.write_str(m),
            GbxError::Late => f.write_str("slot_passed: no connection took the bundle before its slot was over: not sent"),
        }
    }
}
impl GbxError {
    pub fn code(&self) -> &'static str { match self { GbxError::NotReleased => "not_released", GbxError::AuthStale => "auth_stale", GbxError::Refused(tonic::Code::ResourceExhausted, _) => "rate_limited", GbxError::Refused(tonic::Code::Unauthenticated | tonic::Code::PermissionDenied, _) => "unauthorised", GbxError::Refused(..) => "refused", GbxError::Late => "slot_passed", GbxError::Other(_) => "no_answer" } }
}

/// THE REQUEST OF ONE CALL AS A STREAM OF ONE MESSAGE WITH A GATE: the connection asks for the message when it is about to write it (the
/// connection stands, the call's stream is open). THEN `go()` is asked: true = the message is handed over (state 1: it is on its way);
/// false = the stream ends without a message (state 2): the endpoint gets a call with nothing in it, which is no bundle
pub struct Gate<M> { msg: Option<M>, go: Box<dyn FnMut() -> bool + Send>, state: Arc<std::sync::atomic::AtomicU8> }
pub const G_WAITING: u8 = 0; pub const G_HANDED: u8 = 1; pub const G_HELD_BACK: u8 = 2;
impl<M: Unpin> tokio_stream::Stream for Gate<M> {
    type Item = M;
    fn poll_next(mut self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<Option<M>> {
        let Some(m) = self.msg.take() else { return std::task::Poll::Ready(None) };
        if (self.go)() { self.state.store(G_HANDED, Relaxed); std::task::Poll::Ready(Some(m)) } else { self.state.store(G_HELD_BACK, Relaxed); std::task::Poll::Ready(None) }
    }
}
#[derive(Default)]
struct Tokens { access: Option<(String, i64)>, refresh: Option<(String, i64)> }
#[derive(Default)]
pub struct Stats { /// bundles not sent because their slot had passed when the connection was ready
    pub late: AtomicU64, pub sent: AtomicU64, pub ok: AtomicU64, pub refused: AtomicU64, pub rate_limited: AtomicU64, pub no_answer: AtomicU64, pub logins: AtomicU64, pub login_errors: AtomicU64, pub send_us_sum: AtomicU64 }

fn unix_ms() -> i64 { (now_ns() / 1_000_000) as i64 }
fn token_of(t: Option<jito::Token>) -> Option<(String, i64)> {
    let t = t?;
    let ms = t.expires_at_utc.map_or(0, |e| e.seconds * 1_000 + e.nanos as i64 / 1_000_000);
    if t.value.is_empty() { None } else { Some((t.value, ms)) }
}
/// the endpoint's host, and whether it is this machine (127.0.0.0/8, ::1, localhost)
pub fn host_of(url: &str) -> (String, bool) {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let hp = rest.split('/').next().unwrap_or("");
    let host = if let Some(x) = hp.strip_prefix('[') { x.split(']').next().unwrap_or("").to_string() } else { hp.rsplit_once(':').map_or(hp, |x| x.0).to_string() };
    let local = host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback());
    (host, local)
}
/// the region an endpoint's name says ("fra-gbx.astralane.io" -> "fra"); the endpoint's own GetRegions answer replaces it
pub fn region_of_host(host: &str) -> String { host.split(['-', '.']).next().unwrap_or("").to_ascii_lowercase() }

/// One GBX entry: one auth key at one regional endpoint
pub struct Gbx {
    pub name: String,
    channel: Channel,
    key: SigningKey,
    pub host: String,
    /// the endpoint is on this machine (a test server)
    pub local: bool,
    region: Mutex<String>,
    tokens: tokio::sync::Mutex<Tokens>,
    cached: Mutex<Option<CachedToken>>,
    pub limiter: Arc<Limiter>,
    pub stats: Stats,
}
impl Gbx {
    /// not connected yet (the channel connects at its first call, never at the start), not authenticated. `payer`: the trading wallet,
    /// whose key the auth key must never be
    pub fn new(name: &str, url: &str, key: SigningKey, per_sec: u32, payer: Option<&Pk>) -> Result<Arc<Gbx>> {
        if !url.starts_with("http://") && !url.starts_with("https://") { bail!("send path {name}: the GBX url needs a scheme (http://fra-gbx.astralane.io:5064)"); }
        let pk = key.verifying_key().to_bytes();
        if payer.is_some_and(|p| *p == pk) { bail!("send path {name}: its auth keypair is the payer's (the GBX auth key must never be the trading wallet: any fresh keypair does)"); }
        if per_sec == 0 || per_sec > MAX_PER_SEC { bail!("send path {name}: max_per_sec {per_sec}: 1..{MAX_PER_SEC} (without registration GBX gives {FREE_PER_SEC} a second for each key in each region)"); }
        let mut ep = Endpoint::from_shared(url.to_string())?.tcp_nodelay(true).http2_keep_alive_interval(Duration::from_secs(10)).keep_alive_timeout(Duration::from_secs(20))
            .keep_alive_while_idle(true).connect_timeout(Duration::from_secs(3));
        if url.starts_with("https://") { ep = ep.tls_config(tonic::transport::ClientTlsConfig::new().with_webpki_roots())?; }
        let (host, local) = host_of(url);
        Ok(Arc::new(Gbx { name: name.to_string(), channel: ep.connect_lazy(), limiter: limiter(&pk, &host, per_sec), region: Mutex::new(region_of_host(&host)), key, host, local,
            tokens: Default::default(), cached: Default::default(), stats: Default::default() }))
    }
    pub fn pubkey(&self) -> String { bs58::encode(self.key.verifying_key().as_bytes()).into_string() }
    pub fn pubkey_bytes(&self) -> Pk { self.key.verifying_key().to_bytes() }
    pub fn region(&self) -> String { self.region.lock().unwrap_or_else(|e| e.into_inner()).clone() }
    /// the sender's question (a try_lock: busy = no)
    #[inline]
    pub fn region_is(&self, r: &str) -> bool { self.region.try_lock().is_ok_and(|g| *g == r) }
    pub fn set_region(&self, r: &str) { if !r.is_empty() { *self.region.lock().unwrap_or_else(|e| e.into_inner()) = r.to_string(); } }
    /// may this build log in and send there
    #[inline]
    pub fn may_call(&self) -> bool { self.local || (RELEASED && !local_only()) }

    async fn unary<Req, Resp>(&self, path: &'static str, req: Req, bearer: Option<&str>, timeout: Duration) -> std::result::Result<Resp, GrpcStatus>
    where Req: prost::Message + Send + Sync + Unpin + 'static, Resp: prost::Message + Default + Send + Sync + 'static {
        self.unary_gated(path, Gate { msg: Some(req), go: Box::new(|| true), state: Arc::new(std::sync::atomic::AtomicU8::new(0)) }, bearer, timeout).await
    }
    /// One call whose request message passes a GATE AT THE MOMENT IT IS HANDED TO THE CONNECTION (`Gate`). (tonic's `ready()` says nothing
    /// about a connection: its channel is "ready" as soon as its queue has room, and the request then WAITS in that queue until a
    /// connection stands, which after a break can be seconds later. A check after `ready()` is therefore a check at call time.)
    async fn unary_gated<Req, Resp>(&self, path: &'static str, gate: Gate<Req>, bearer: Option<&str>, timeout: Duration) -> std::result::Result<Resp, GrpcStatus>
    where Req: prost::Message + Send + Sync + Unpin + 'static, Resp: prost::Message + Default + Send + Sync + 'static {
        if path != SEND_BUNDLE { crate::netcount::note(); }
        let st = |code: tonic::Code, m: String| GrpcStatus { code, msg: format!("{path}: {m}") };
        let mut grpc = tonic::client::Grpc::new(self.channel.clone());
        tokio::time::timeout(timeout, grpc.ready()).await.map_err(|_| st(tonic::Code::DeadlineExceeded, "not ready in time".into()))?.map_err(|e| st(tonic::Code::Unavailable, format!("not ready: {e}")))?;
        let mut r = tonic::Request::new(gate);
        r.set_timeout(timeout);
        if let Some(b) = bearer { r.metadata_mut().insert("authorization", format!("Bearer {b}").parse().map_err(|_| st(tonic::Code::Internal, "token is not a header value".into()))?); }
        let codec: ProstCodec<Req, Resp> = ProstCodec::default();
        // (the request's own timeout is the server's deadline; ours stands too, for a server that never answers. A unary call IS a
        // client stream of one message: tonic's own `unary` is this call with a ready-made stream)
        let resp = tokio::time::timeout(timeout + Duration::from_millis(250), grpc.client_streaming(r, http::uri::PathAndQuery::from_static(path), codec)).await
            .map_err(|_| st(tonic::Code::DeadlineExceeded, "no answer in time".into()))?.map_err(|s| st(s.code(), format!("{:?} {}", s.code(), s.message())))?;
        Ok(resp.into_inner())
    }

    /// GetRegions (keyless, not counted against the rate): where this endpoint is; kept as the entry's region
    pub async fn regions(&self) -> Result<GetRegionsResponse> {
        let r: GetRegionsResponse = self.unary(GET_REGIONS, GetRegionsRequest {}, None, Duration::from_secs(5)).await?;
        self.set_region(&r.current_region);
        Ok(r)
    }
    /// GetConnectedLeadersRegioned for every region (keyless, not counted against the rate) -> the list
    pub async fn leaders(&self) -> Result<Book> {
        let r: ConnectedLeadersRegionedResponse = self.unary(GET_LEADERS_REGIONED, ConnectedLeadersRegionedRequest { regions: Vec::new() }, None, Duration::from_secs(8)).await?;
        Ok(Book::from_regioned(&r, unix_ms()))
    }

    /// A valid access token: the cached one, a refresh, else the whole challenge-response (`force`: a new one whatever the old one's life).
    /// NEVER on the send path. -> how it was got: cached | refresh | challenge
    pub async fn login(&self, force: bool) -> Result<&'static str> {
        if !self.may_call() { return Err(anyhow::anyhow!("{}", GbxError::NotReleased)); }
        let mut t = self.tokens.lock().await;
        let now = unix_ms();
        if !force { if let Some((_, exp)) = &t.access { if exp - now > RENEW_MARGIN_MS { return Ok("cached"); } } }
        let d = Duration::from_secs(5);
        let (access, how) = 'got: {
            if let Some((r, exp)) = t.refresh.clone() {
                if exp - now > RENEW_MARGIN_MS {
                    if let Ok(resp) = self.unary::<_, jito::RefreshAccessTokenResponse>(AUTH_REFRESH, jito::RefreshAccessTokenRequest { refresh_token: r }, None, d).await { break 'got (token_of(resp.access_token), "refresh"); }
                }
            }
            let pubkey = self.pubkey_bytes().to_vec();
            let ch: jito::GenerateAuthChallengeResponse = self.unary(AUTH_CHALLENGE, jito::GenerateAuthChallengeRequest { role: jito::ROLE_SEARCHER, pubkey: pubkey.clone() }, None, d).await.context("challenge")?;
            let signed = format!("{}-{}", self.pubkey(), ch.challenge);
            let sig = self.key.sign(signed.as_bytes()).to_bytes().to_vec();
            let resp: jito::GenerateAuthTokensResponse = self.unary(AUTH_TOKENS, jito::GenerateAuthTokensRequest { challenge: signed, client_pubkey: pubkey, signed_challenge: sig }, None, d).await.context("tokens")?;
            t.refresh = token_of(resp.refresh_token);
            (token_of(resp.access_token), "challenge")
        };
        t.access = access;
        let (v, exp) = t.access.clone().context("gbx auth: no access token in the reply")?;
        *self.cached.lock().unwrap_or_else(|e| e.into_inner()) = Some(CachedToken { value: v, exp_ms: exp, issued_ms: now });
        Ok(how)
    }
    /// the cached token with at least `SEND_MIN_LEFT_MS` of life (the send path: a `try_lock`, no network, no wait)
    #[inline]
    pub fn cached_token(&self, now_ms: i64) -> Option<String> {
        self.cached.try_lock().ok()?.as_ref().filter(|c| c.exp_ms - now_ms > SEND_MIN_LEFT_MS).map(|c| c.value.clone())
    }
    /// seconds the cached token still lives (None: none / expired)
    pub fn token_left_s(&self, now_ms: i64) -> Option<i64> { self.cached.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|c| (c.exp_ms - now_ms) / 1_000).filter(|s| *s > 0) }
    fn renew_due_ms(&self, now_ms: i64) -> i64 { self.cached.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(now_ms, |c| c.issued_ms + (c.exp_ms - c.issued_ms).max(0) / 2) }

    /// THE TOKEN'S KEEPER (a background task): a new token at half the old one's life; a failure is tried again after 5 s, doubling to 30 s.
    /// NEVER TWO LOGINS WITHIN `LOGIN_GAP` (5 s), whatever the endpoint answers: a token without an expiry, or with one that is past or
    /// under the 5 s a bundle needs, is a FAILED login (said so), not a reason to ask again at once.
    /// `want()` false (the part is off, or this build may not call there): it sleeps. `note`: (ok, how / why). Until `stop`
    pub async fn keep_token(self: Arc<Self>, stop: Arc<std::sync::atomic::AtomicBool>, want: impl Fn() -> bool + Send + 'static, note: impl Fn(bool, String) + Send + 'static) {
        let mut backoff = LOGIN_GAP;
        let mut last: Option<std::time::Instant> = None;
        while !stop.load(Relaxed) {
            if !want() || !self.may_call() { tokio::time::sleep(Duration::from_millis(500)).await; continue; }
            let now = unix_ms();
            if now >= self.renew_due_ms(now) {
                if let Some(left) = last.and_then(|l| LOGIN_GAP.checked_sub(l.elapsed())) { tokio::time::sleep(left.min(Duration::from_millis(500))).await; continue; }
                last = Some(std::time::Instant::now());
                let r = match self.login(true).await {
                    Ok(_) if self.cached_token(unix_ms()).is_none() => Err(anyhow::anyhow!("the token it gave has no life (no expiry, one that is past, or under {} s)", SEND_MIN_LEFT_MS / 1_000)),
                    x => x,
                };
                match r {
                    Ok(how) => { backoff = LOGIN_GAP; self.stats.logins.fetch_add(1, Relaxed); note(true, how.to_string()); }
                    Err(e) => {
                        self.stats.login_errors.fetch_add(1, Relaxed);
                        note(false, crate::rpc::scrub(&format!("{e:#}")));
                        // (in steps, so that a stop or an off is seen)
                        let t = std::time::Instant::now();
                        while t.elapsed() < backoff && !stop.load(Relaxed) && want() { tokio::time::sleep(Duration::from_millis(200)).await; }
                        backoff = (backoff * 2).min(Duration::from_secs(30));
                        continue;
                    }
                }
            }
            let wait = (self.renew_due_ms(unix_ms()) - unix_ms()).clamp(50, 2_000) as u64;
            tokio::time::sleep(Duration::from_millis(wait)).await;
        }
    }

    /// SEND ONE BUNDLE with the cached token. Never from the sender's own thread: it is spawned on the runtime. -> the bundle's uuid.
    /// `slot_now`: the newest slot we know. A BUNDLE IS NEVER WRITTEN AFTER ITS SLOT HAS PASSED (`GbxError::Late`), in two ways:
    ///   * while the call WAITS for a connection (a first connect, or a reconnect after a break: seconds), the slot is looked at every
    ///     5 ms; once it has passed the call is given up and dropped: a request still in the channel's queue is cancelled there;
    ///   * at the moment the connection takes the message to write it, the slot is looked at once more (`Gate`): passed = no message.
    /// A message that WAS handed over in its slot is then waited for as any call (its answer may come after the slot's end).
    /// One call, never repeated
    pub async fn send(&self, req: SendBundleRequest, slot_now: impl Fn() -> u64 + Send + Sync + 'static) -> std::result::Result<String, GbxError> {
        if !self.may_call() { return Err(GbxError::NotReleased); }
        let token = self.cached_token(unix_ms()).ok_or(GbxError::AuthStale)?;
        let target = req.bundle.as_ref().and_then(|b| b.slot);
        let t = std::time::Instant::now();
        let slot_now = Arc::new(slot_now);
        let in_time = { let s = slot_now.clone(); move || target.is_none_or(|x| s() <= x) };
        let late = |me: &Gbx| { me.stats.late.fetch_add(1, Relaxed); Err(GbxError::Late) };
        if !in_time() { return late(self); }
        let state = Arc::new(std::sync::atomic::AtomicU8::new(G_WAITING));
        let gate = Gate { msg: Some(req), go: Box::new(in_time.clone()), state: state.clone() };
        let r: std::result::Result<jito::SendBundleResponse, GrpcStatus> = {
            let call = self.unary_gated(SEND_BUNDLE, gate, Some(&token), Duration::from_secs(2));
            tokio::pin!(call);
            loop {
                tokio::select! {
                    r = &mut call => break r,
                    _ = tokio::time::sleep(Duration::from_millis(5)) => if state.load(Relaxed) == G_WAITING && !in_time() { return late(self); },
                }
            }
        };
        if state.load(Relaxed) != G_HANDED { return if state.load(Relaxed) == G_HELD_BACK { late(self) } else { self.stats.no_answer.fetch_add(1, Relaxed); Err(GbxError::Other(crate::rpc::scrub(&r.err().map_or_else(|| "the message was never handed to a connection".to_string(), |s| s.msg)))) }; }
        self.stats.sent.fetch_add(1, Relaxed);
        self.stats.send_us_sum.fetch_add(t.elapsed().as_micros() as u64, Relaxed);
        match r {
            Ok(x) => { self.stats.ok.fetch_add(1, Relaxed); Ok(x.uuid) }
            Err(s) if jito::refused_code(s.code) => {
                if s.code == tonic::Code::ResourceExhausted { self.stats.rate_limited.fetch_add(1, Relaxed); } else { self.stats.refused.fetch_add(1, Relaxed); }
                Err(GbxError::Refused(s.code, crate::rpc::scrub(&s.msg)))
            }
            Err(s) => { self.stats.no_answer.fetch_add(1, Relaxed); Err(GbxError::Other(crate::rpc::scrub(&s.msg))) }
        }
    }
    pub fn stats_json(&self) -> serde_json::Value {
        let s = &self.stats;
        serde_json::json!({"sent": s.sent.load(Relaxed), "late": s.late.load(Relaxed), "ok": s.ok.load(Relaxed), "refused": s.refused.load(Relaxed), "rate_limited": s.rate_limited.load(Relaxed), "no_answer": s.no_answer.load(Relaxed),
            "logins": s.logins.load(Relaxed), "login_errors": s.login_errors.load(Relaxed), "send_ms_avg": if s.sent.load(Relaxed) > 0 { serde_json::json!(s.send_us_sum.load(Relaxed) as f64 / 1e3 / s.sent.load(Relaxed) as f64) } else { serde_json::Value::Null }})
    }
}

/// the mock endpoint of the tests (this file's and the engine's): a plain HTTP/2 server that answers gRPC calls from a closure
#[cfg(test)]
#[path = "gbx_mock.rs"]
pub mod mock;

#[cfg(test)]
#[path = "gbx_tests.rs"]
mod tests;
