// =====================================================================================================================
// dip115 MARKHOR 2 ("mk2_pools"), THE NOTES OF ITS POOLS PART: off (absent: nothing of this runs, no thread, no stream) | log. It works with "mk2_mode" (the curve part, ps120_mk2.rs) off or on. The rule, its
// records, model, prices and books are src/markhor_pools.rs + markhor_poolbook.rs (the study TENADAY, frozen 29 Dec). THIS FILE HOLDS NOTHING THAT SENDS (`dip115_pools_nothing_can_be_sent` reads its text); the buying and
// selling, off without a start option of its own, is ps122_mk2plive.rs: it gets the picks here, over one queue, and only while it is live.
//
// AN ARM OF ITS OWN  No score, list or pick of the pool arm "pp1" or of any other arm comes in, none of this goes to them. Two threads of its own: "mk2p-feed" (a PumpSwap stream of its own, every tx that names the
//   program, failed and do-nothing ones too: the reader of feeds/grpc_pool.rs, the thread function of ps95_pp1.rs) and "mk2p-core" (below the main loop's priority). The main loop hands over, at the very end of an
//   executed tx, a copy of its launches and curve trades with one try_send. It never waits for either: a full queue, a dead stream, a panic is this arm's loss alone.
// THE CLOCK  Slot t is over `mk2p_grace_ms` after the first tx of a later slot was seen on the stream, or when our clock stands two slots on. Then the rows for slot t + 2 are made: of what was seen by then.
// FAIL CLOSED  No file, a wrong sha256, other inputs, a model or records that are too old: no pick, said once. A pool counts only when its whole life was seen: the coin's launch and every trade on the curve in this
//   run, its opening and every trade since on one unbroken stream. After a new connection, a lost tx or a silent stream no pool that is open counts any more; the next ones do (a pool is looked at for 65 s only).
// KEYS  mk2_pools off | log | live · mk2p_model + _sha256 (MK2Q, taught every morning) · mk2p_model_age_h 36 · mk2p_state + _sha256 (MK2W: the wallets' records) · mk2p_state_age_h 24 · mk2p_state_from newest | files ·
//   mk2p_save (a path prefix: its own records every mk2p_save_min 60 minutes and at the end) · mk2p_feed (a yellowstone-tx [[feed]]'s name; absent = the first) · mk2p_grace_ms 60 · mk2p_stale_ms 2000 · mk2p_ours
// RECORDS (money is MODELLED and says so; "part": "pools" in all of them)  mk2_file · mk2_pool (a pool opens: is it followed, was its whole life seen) · mk2_pick (slot, coin, pool, the two names, value, chance,
//   limit; when it is made) · mk2_buy (28 slots later, for a pick whose named holder sold or whose price fell under the limit: what a buy made on every line of the book; and what no replay can say: where his sale
//   stood, how far behind it the first try of anybody else, is the price still under our limit 5, 20 and 60 places behind) · mk2_sum each 512 slots and at the end · mk2_status each minute · run_end and the filter
//   state "dip115_markhor2_pools".
// =====================================================================================================================
use super::ps111_keys::Fl;
use super::ps111_sl2::{age_err, gap_h, lead_kind, LEAD};
use super::ps120_mk2::checked;
use super::ps122_mk2plive::{Arm, LIn, LKeysP, LSh, Lm, Who, KEYS_L};
use super::ps95_pp1::{feed_thread, ps95_live::PoolId, FeedMsg, FeedSh, PP1_FEEDS};
use super::*;
use arbx::buyers;
use arbx::feeds::clock::now_ns;
use arbx::markhor::{Places, KNOWN, SETS};
use arbx::markhor_poolbook::{self as pb, picks, Desk, Model, Money, Pick, Told, LINES};
use arbx::markhor_pools::{Core, Cv, Ev, Open, Recs, Row, Slots, MIN_BASE, MIN_OPEN, REC_BYTES};
use arbx::pool::{self, PTx};
use std::collections::BTreeMap;

const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: u64 = 60_000_000_000;
const FILES_EVERY: u64 = 30_000_000_000;
const AHEAD: u32 = 150;
pub const DRAWS: usize = 20;
const SUM_SLOTS: u32 = 512;
/// wallets written to the save in one slot
const SAVE_STEP: usize = 8_000;
/// a coin's curve trades are forgotten after so many slots without one (MEASURED on 28 Dec: none of 369 pools opened later than that behind its coin's last trade)
const QUIET: u32 = 50_000;
pub const Q_FEED: usize = 65_536;
pub const Q_TAP: usize = 65_536;

// ---------------------------------------------------------------------------------------------------------------- the keys
pub const K_POOLS: &str = "mk2_pools";
pub const PRE: &str = "mk2p_";
pub const KEYS: [&str; 13] = ["mk2p_model", "mk2p_model_sha256", "mk2p_model_age_h", "mk2p_state", "mk2p_state_sha256", "mk2p_state_age_h", "mk2p_state_from", "mk2p_save", "mk2p_save_min", "mk2p_feed", "mk2p_grace_ms", "mk2p_stale_ms", "mk2p_ours"];
#[derive(Clone, Debug, PartialEq)]
pub struct KeysP { pub model: Fl, pub model_age_h: f64, pub state: Fl, pub state_age_h: f64, /// its own save may be the start file if it is newer
    pub own_save: bool, pub save: Option<String>, pub save_min: u64, pub feed: Option<String>, pub grace_ms: u64, pub stale_ms: u64, pub ours: Vec<Pk>, /// the buying and selling part's (ps122_mk2plive.rs)
    pub l: LKeysP }
impl Default for KeysP { fn default() -> KeysP { KeysP { model: Fl::default(), model_age_h: 36.0, state: Fl::default(), state_age_h: 24.0, own_save: true, save: None, save_min: 60, feed: None, grace_ms: 60, stale_ms: 2_000, ours: Vec::new(), l: LKeysP::default() } } }
impl KeysP {
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        KEYS.into_iter().zip([self.model.path.clone().into(), self.model.sha.clone().into(), self.model_age_h.into(), self.state.path.clone().into(), self.state.sha.clone().into(), self.state_age_h.into(), if self.own_save { "newest" } else { "files" }.into(),
            self.save.clone().into(), self.save_min.into(), self.feed.clone().into(), self.grace_ms.into(), self.stale_ms.into(), serde_json::json!(self.ours.iter().map(b58).collect::<Vec<_>>())]).chain(self.l.state()).collect()
    }
}
fn set_key(k: &mut KeysP, key: &str, x: &serde_json::Value) -> Result<(), String> {
    if let Some(r) = k.l.set(key, x) { return r; }
    let i = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).ok_or_else(|| format!("an integer {lo}..{hi}"));
    let f = |lo: f64, hi: f64| x.as_f64().filter(|v| *v >= lo && *v <= hi).ok_or_else(|| format!("a number {lo}..{hi}"));
    let txt = || x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from).ok_or_else(|| "a text".to_string());
    let sha = || txt().and_then(|s| { let s = s.to_ascii_lowercase(); if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) { Ok(s) } else { Err("64 hex digits".into()) } });
    match key {
        "mk2p_model" => k.model.path = Some(txt()?), "mk2p_model_sha256" => k.model.sha = Some(sha()?), "mk2p_state" => k.state.path = Some(txt()?), "mk2p_state_sha256" => k.state.sha = Some(sha()?), "mk2p_model_age_h" => k.model_age_h = f(0.1, 240.0)?, "mk2p_state_age_h" => k.state_age_h = f(0.1, 240.0)?,
        "mk2p_state_from" => k.own_save = match x.as_str() { Some("newest") => true, Some("files") => false, _ => return Err("newest | files".into()) }, "mk2p_save" => k.save = Some(txt()?), "mk2p_save_min" => k.save_min = i(1, 1_440)?, "mk2p_feed" => k.feed = Some(txt()?),
        "mk2p_grace_ms" => k.grace_ms = i(0, 200)?, "mk2p_stale_ms" => k.stale_ms = i(200, 60_000)?,
        "mk2p_ours" => { const W: &str = "a list of up to 32 base58 addresses"; k.ours = x.as_array().filter(|a| a.len() <= 32).ok_or(W)?.iter().map(|s| s.as_str().and_then(|s| bs58::decode(s.trim()).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()).ok_or_else(|| W.to_string())).collect::<Result<_, _>>()? }
        _ => return Err("unknown mk2p key".into()),
    }
    Ok(())
}
#[derive(Debug, PartialEq)]
pub struct CtlP { /// None: refused, the mode in force stays
    pub on: Option<bool>, /// the file asks for "live" (None: refused)
    pub live: Option<bool>, pub k: KeysP, pub errs: Vec<(String, String)>, pub any: bool }
/// the control file's pools keys (pure): absent = the default, refused = the value in force. Err: not a JSON object: nothing changes
pub fn ctl_parse(b: &[u8], cur: &KeysP) -> Result<CtlP, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?; let o = v.as_object().ok_or("not an object")?; let mut errs = Vec::new();
    let on = match o.get(K_POOLS).filter(|x| !x.is_null()).map(|x| x.as_str().unwrap_or("?")) { None | Some("off") => Some(false), Some("log") => Some(true),
        Some("live") if super::ps122_mk2plive::opened() => Some(true), Some("live") => { errs.push((K_POOLS.into(), super::ps122_mk2plive::NO_LIVE.into())); None } Some(_) => { errs.push((K_POOLS.into(), format!("\"{K_POOLS}\": {} (off | log | live)", o[K_POOLS]))); None } }; let live = on.map(|_| o.get(K_POOLS).is_some_and(|x| x == "live"));
    let mut k = KeysP::default(); let was: BTreeMap<&str, serde_json::Value> = cur.state().into_iter().collect();
    for key in KEYS.into_iter().chain(KEYS_L) {
        let Some(x) = o.get(key).filter(|x| !x.is_null()) else { continue };
        if let Err(w) = set_key(&mut k, key, x) { errs.push((key.to_string(), format!("\"{key}\": {x} ({w})"))); if let Some(v) = was.get(key).filter(|v| !v.is_null()) { let _ = set_key(&mut k, key, v); } }
    }
    for key in o.keys() { if key.starts_with(PRE) && !KEYS.contains(&key.as_str()) && !KEYS_L.contains(&key.as_str()) { errs.push((key.clone(), format!("\"{key}\": unknown mk2p key"))); } }
    Ok(CtlP { on, live, k, errs, any: o.keys().any(|k| k == K_POOLS || k.starts_with(PRE)) })
}

// ---------------------------------------------------------------------------------------------------------------- the files
const MAGIC_W: &[u8; 8] = b"MK2W\x01\0\0\0";
/// the head of a records' file: wallets, last slot; the file stands behind it then
fn rec_head(f: &mut std::fs::File) -> Result<(usize, u32), String> {
    use std::io::Read; let e = |e: std::io::Error| e.to_string(); let mut b = [0u8; 12]; f.read_exact(&mut b).map_err(e)?; let n = u32::from_le_bytes(b[8..].try_into().unwrap()) as usize; if n > 1 << 20 { return Err("its head is too long".into()); }
    let mut h = b.to_vec(); h.resize(12 + n, 0); f.read_exact(&mut h[12..]).map_err(e)?; let (j, _, _) = buyers::head(&h, MAGIC_W, None)?; let w = j["wallets"].as_u64().ok_or("no number of wallets")? as usize; let s = j["slot"].as_u64().filter(|s| *s > 0 && *s < u32::MAX as u64).ok_or("its head does not say its last slot")? as u32;
    if j["bytes"].as_u64() != Some(REC_BYTES as u64) { return Err("another kind of record".into()); } if f.metadata().map_err(e)?.len() != (12 + n + w * (8 + REC_BYTES)) as u64 { return Err("its length is not what its head says".into()); } Ok((w, s))
}
/// the wallets' records: they stay asleep in a file of our own beside the state file (markhor_sleep.rs); in memory lie those that a run has met
pub fn rec_load(p: &str) -> Result<(Recs, u32, usize), String> {
    use std::io::Read; let e = |x: String| format!("{p}: {x}"); let mut f = std::fs::File::open(p).map_err(|x| e(x.to_string()))?; let (n, slot) = rec_head(&mut f).map_err(e)?; let mut k = vec![0u8; 8 * n]; f.read_exact(&mut k).map_err(|x| e(x.to_string()))?;
    let k: Vec<u64> = k.chunks_exact(8).map(|x| u64::from_le_bytes(x.try_into().unwrap()).max(1)).collect(); let at = f.metadata().map_err(|x| e(x.to_string()))?.len() - (n * REC_BYTES) as u64; let dir = std::path::Path::new(p).parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
    let b = arbx::markhor_sleep::Sleep::make(dir, &k, &f, at, &mut |x| (0..27).all(|z| f32::from_le_bytes(x[4 * z..][..4].try_into().unwrap()).is_finite())).map_err(|x| e(x.to_string()))?; Ok((Recs::asleep(b), slot, n))
}
struct Want { model: Option<Fl>, model_age_h: f64, state: Option<Fl>, save: Option<String>, at: u32, age_h: f64 }
pub struct Start { pub w: Recs, pub slot: u32, pub n: usize, pub from: (&'static str, String), pub not: Vec<String> }
#[derive(Default)]
struct Got { model: Option<(Fl, Result<Box<Model>, String>)>, start: Option<Result<Box<Start>, String>>, ms: f64 }
/// THE ARM'S OWN SAVE: "<mk2p_save>.json", written behind the file: its last slot and sha256
fn own_save(p: &str) -> Result<Option<(Fl, u32)>, String> {
    let l = format!("{p}.json"); let b = match std::fs::read(&l) { Ok(b) => b, Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None), Err(e) => return Err(format!("{l}: {e}")) }; let j: serde_json::Value = serde_json::from_slice(&b).map_err(|e| format!("{l}: {e}"))?;
    Ok(Some((Fl { path: Some(format!("{p}.pls")), sha: Some(j["sha256"].as_str().ok_or(format!("{l}: no sha256"))?.to_string()) }, j["slot"].as_u64().ok_or(format!("{l}: no slot"))? as u32)))
}
fn load(w: Want) -> Got {
    let t0 = Instant::now();
    let model = w.model.map(|f| { let r = checked(&f, "mk2p_model").and_then(|p| std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| Model::from_bytes(&b, f.sha.as_deref())).map_err(|e| format!("{p}: {e}"))).and_then(|m| age_err(w.at, m.slot, w.model_age_h, "mk2p_model_age_h").map_or(Ok(Box::new(m)), Err)); (f, r) });
    let start = w.state.map(|f| {
        let mut not = Vec::new(); let own = w.save.as_ref().and_then(|p| match own_save(p) { Ok(x) => x, Err(e) => { not.push(e); None } }); let slot_of = |p: &str| std::fs::File::open(p).ok().and_then(|mut f| rec_head(&mut f).ok()).map(|x| x.1);
        let mut from = None; if let Some(o) = own.filter(|o| f.path.as_ref().and_then(|p| slot_of(p)).is_none_or(|s| o.1 > s)) { match checked(&o.0, "mk2p_state").and_then(|p| age_err(w.at, o.1, w.age_h, "mk2p_state_age_h").map_or(Ok(p), Err)) { Ok(p) => from = Some(("own save", p)), Err(e) => not.push(e) } }
        let from = match from { Some(x) => x, None => ("control file", checked(&f, "mk2p_state")?) }; let (r, slot, n) = rec_load(&from.1)?; if let Some(e) = age_err(w.at, slot, w.age_h, "mk2p_state_age_h") { return Err(e); } Ok(Box::new(Start { w: r, slot, n, from, not }))
    });
    Got { model, start, ms: t0.elapsed().as_secs_f64() * 1e3 }
}
/// THE RECORDS' FILE, WRITTEN A PIECE A SLOT: no copy of the table in memory, no slot that waits for it. First the list of the wallets (those asleep are looked through a piece a slot), then their records. A wallet stands as it was when its piece was
/// written, within a minute of the file's slot
struct Saver { p: String, t: u32, f: std::io::BufWriter<std::fs::File>, h: sha2::Sha256, z: arbx::markhor_pools::Kept, listed: bool, kat: usize, at: usize, t0: Instant }
impl Saver {
    fn new(p: String, t: u32, w: &Recs) -> std::io::Result<Saver> { use sha2::Digest; let f = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(format!("{p}.pls.tmp"))?); Ok(Saver { p, t, f, h: sha2::Sha256::new(), z: w.kept(t), listed: false, kat: 0, at: 0, t0: Instant::now() }) }
    fn head(&mut self) -> std::io::Result<()> {
        let head = serde_json::to_vec(&serde_json::json!({"name": "mk2p own save", "slot": self.t, "made_t": now_ns() / 1_000_000_000, "wallets": self.z.has.len(), "bytes": REC_BYTES, "by": "markhor2"}))?; let mut b = MAGIC_W.to_vec(); b.extend((head.len() as u32).to_le_bytes()); b.extend(head); self.put(&b)
    }
    fn put(&mut self, b: &[u8]) -> std::io::Result<()> { use sha2::Digest; use std::io::Write; self.h.update(b); self.f.write_all(b) }
    /// a slot's piece: k records, or 4 k wallets looked through
    fn step(&mut self, w: &Recs, k: usize) -> std::io::Result<bool> {
        if !self.listed { if !w.kept_more(&mut self.z, k.saturating_mul(4))? { return Ok(false); } self.listed = true; self.head()?; if k < usize::MAX { return Ok(false); } }
        // the wallets' names, 12 MB in all: 16 k of them at a time
        let m = self.z.keys.len(); while self.kat < m { let to = self.kat.saturating_add(k.saturating_mul(16)).min(m); let b: Vec<u8> = self.z.keys[self.kat..to].iter().flat_map(|k| k.to_le_bytes()).collect(); self.put(&b)?; self.kat = to; if k < usize::MAX { return Ok(false); } }
        let n = self.z.has.len(); while self.at < n { let to = self.at.saturating_add(k.min(1 << 15)).min(n); let b = w.kept_bytes(&self.z, self.at, to)?; self.put(&b)?; self.at = to; if k < usize::MAX { break; } } Ok(self.at == n)
    }
    /// the disk, the list last (by a thread of its own)
    fn end(mut self, out: &crossbeam_channel::Sender<Out>) {
        let r = (|| -> Result<(), String> {
            use sha2::Digest; use std::io::Write; let e = |e: std::io::Error| e.to_string(); self.f.flush().map_err(e)?; self.f.get_ref().sync_all().map_err(e)?; let p = &self.p; std::fs::rename(format!("{p}.pls.tmp"), format!("{p}.pls")).map_err(e)?; let y: String = self.h.clone().finalize().iter().map(|x| format!("{x:02x}")).collect(); let q = format!("{p}.json.tmp");
            std::fs::write(&q, serde_json::json!({"slot": self.t, "sha256": y, "wallets": self.z.has.len(), "t": now_ns() / 1_000_000_000}).to_string()).and_then(|_| std::fs::rename(&q, format!("{p}.json"))).map_err(e)
        })();
        let _ = out.send(Out::Rec(serde_json::json!({"ev": "mk2_file", "part": "pools", "what": "saved", "ok": r.is_ok(), "path": self.p, "slot": self.t, "wallets": self.z.has.len(), "err": r.err(), "ms": (self.t0.elapsed().as_secs_f64() * 1e3).round(), "t": now_ns()})));
    }
}

// ---------------------------------------------------------------------------------------------------------------- the thread
/// WHERE THE HOLDERS' TOKENS STAND: asked once, when a pool opens (the curve is over then: nothing on it changes any more), answered by the main loop out of its book of real balances (the token accounts that the
/// pump transactions themselves name). Only holders with 0.1 % of the coin: a smaller one is never a name
#[derive(Default)]
pub struct Accts { q: Mutex<Vec<(u32, Pk)>>, n: AtomicU64, got: Mutex<Vec<(u32, Vec<(Pk, Option<Pk>, u64)>)>> }
const LEAST_HELD: u64 = 1_000_000_000_000;
impl Accts {
    fn ask(&self, p: u32, m: Pk) { let mut q = self.q.lock().unwrap_or_else(|e| e.into_inner()); q.push((p, m)); self.n.store(q.len() as u64, Ordering::Release); }
    #[inline]
    pub fn due(&self) -> bool { self.n.load(Ordering::Acquire) > 0 }
    /// the main loop: never waits
    pub fn answer(&self, book: Option<&arbx::ps43_book::TBook>) { let (Ok(mut q), Ok(mut g)) = (self.q.try_lock(), self.got.try_lock()) else { return }; for (p, m) in q.drain(..) { g.push((p, book.map(|b| b.owners(&m, LEAST_HELD)).unwrap_or_default())); } self.n.store(0, Ordering::Release); }
    fn take(&self) -> Vec<(u32, Vec<(Pk, Option<Pk>, u64)>)> { std::mem::take(&mut *self.got.lock().unwrap_or_else(|e| e.into_inner())) }
}
/// a holder's token account of the pool's coin as far as it was seen: on the curve (with what stood on it), in the pool; `two`: more than one; `sold`: his newest sales in the pool: slot, account
#[derive(Clone, Copy, Debug, Default)]
pub struct Held { pub owner: Pk, pub acct: Pk, pub on_curve: u64, pub pool: bool, pub two: bool, pub sold: [(u32, Pk); 3] }
/// what the check of a try would ask: his account, or why there is none
pub const NO_ACCT: &str = "his token account was not seen";
pub const TWO_ACCTS: &str = "he has more than one token account";
pub const OTHER_BAL: &str = "his balance is not what the account held";
/// what the main loop and the thread share
#[derive(Default)]
pub struct ShP { pub accts: Accts, pub closed: AtomicU64, pub ready: AtomicBool, pub dead: AtomicBool, /// what the live gate says of the picked coins' launches
    pub launch: super::ps115_launch::Ask }
/// the last places of the slots seen, on both streams (the study's "nm": the last place of a pump tx in it)
pub struct Tops { t: Vec<(u32, u32)> }
impl Default for Tops { fn default() -> Tops { Tops { t: vec![(0, 0); 256] } } }
impl Tops { pub fn seen(&mut self, s: u32, i: u32) { let x = &mut self.t[s as usize & 255]; if x.0 < s { *x = (s, i); } else if x.0 == s && x.1 < i { x.1 = i; } } }
/// a build for studying the replays alone (feature memprof): every row behind the gate with its inputs, as the tape tool's --rows, to the file $MK2P_ROWS
#[cfg(feature = "memprof")]
fn rows_out(r: &arbx::markhor_pools::Row, b: &[u8], y: arbx::markhor_poolbook::Say) {
    use std::io::Write; static F: std::sync::OnceLock<Option<std::sync::Mutex<std::io::BufWriter<std::fs::File>>>> = std::sync::OnceLock::new();
    let Some(f) = F.get_or_init(|| std::env::var("MK2P_ROWS").ok().and_then(|p| std::fs::File::create(p).ok()).map(|f| std::sync::Mutex::new(std::io::BufWriter::new(f)))) else { return }; let mut f = f.lock().unwrap();
    for x in [&r.p.to_le_bytes()[..], &r.s.to_le_bytes(), &r.h.to_le_bytes(), &(r.rk as u32).to_le_bytes(), &r.sh.to_le_bytes(), b, &y.p.to_le_bytes(), &y.v.to_le_bytes(), &y.f.to_le_bytes()] { let _ = f.write_all(x); }
}
impl Slots for Tops { fn txs(&self, s: u32) -> u32 { let x = self.t[s as usize & 255]; if x.0 == s { x.1.max(200) } else { 1300 } } fn lead(&self, s: u32) -> u8 { lead_kind(s as u64) } }
/// a coin on the curve: born in this run and nothing of it lost since, the slot of its last trade, its trades
struct Coin { whole: bool, last: u32, v: Vec<Cv> }
/// a pool: its keys, whether the opening is still to be handed to the counters
#[derive(Clone, Copy, Debug)]
pub struct Id { pub pool: Pk, pub mint: Pk, pub creator: Pk, pub s: u32, set: bool, /// for the buying: the coin's token program, who gets the protocol's fee, the pool at the end of its last slots with a trade
    prog: Option<Pk>, fee_to: Pk, st: [(u32, arbx::gd::PoolSt); 6] }
#[derive(Clone, Debug, Default)]
pub struct CntP { pub tx: u64, pub trades: u64, pub bad: u64, pub tries: u64, pub tries_ours: u64, pub creates: u64, pub not_ours: u64, pub twice: u64, pub not_whole: u64, pub curve: u64, pub launches: u64, pub bad_slot: u64, pub holes: BTreeMap<&'static str, u64>, pub forced: u64, pub closed: u64, pub closed_late: u64,
    pub no_model: u64, pub saves: u64, pub save_errs: u64, pub swaps: u64, pub refused_files: u64, pub refused_launch: u64, pub launch_open: u64, pub told: u64, /// the names' token accounts: asked at the pick, known (from the curve / from the pool), why not
    pub names: u64, pub known: [u64; 2], pub unknown: BTreeMap<&'static str, u64>, /// their sales in the pool behind a pick: from the known account, from another one, no account known
    pub from: [u64; 3] }
fn r4(x: f64) -> f64 { (x * 1e4).round() / 1e4 }
fn r9(x: f64) -> f64 { (x * 1e9).round() / 1e9 }
fn r7(x: f32) -> f64 { (x as f64 * 1e7).round() / 1e7 }
/// THE KERNEL (its tests drive it without a thread)
pub struct KerP {
    pub c: Option<Core>, pub m: Option<(Box<Model>, Fl)>, pub d: Desk, pub k: KeysP, user: Pk, out: crossbeam_channel::Sender<Out>, pub sh: Arc<ShP>, pub fsh: Arc<FeedSh>, /// true: files are read where they are asked for (the tests)
    pub inline: bool, job: Option<crossbeam_channel::Receiver<Got>>, asked_at: u64, errs: BTreeMap<&'static str, String>, start: (u32, u32, usize, &'static str), ours: FxHashSet<u64>,
    pub ids: Vec<Id>, /// (pool, wallet) -> his token account
    held: FxHashMap<(u32, u64), Held>, /// the accounts known when a pick was made, till it is priced
    asked: FxHashMap<(u32, u32), [Option<Pk>; 2]>, by_pool: FxHashMap<Pk, u32>, by_mint: FxHashMap<Pk, u32>, coins: FxHashMap<u64, Coin>, pub tops: Tops,
    pub seen: u32, t_seen: BTreeMap<u32, u64>, pub closed: u32, pub clock: u32, last_rx: u64, silent: bool, broken: bool, drops: u64, tap_drops: u64, saver: Option<Saver>, last_save: u64,
    pub n: CntP, us_tx: Ring, us_slot: Ring, us_max: f32, lag: Ring, feed_lag: Ring, last_status: u64, sum_at: u32, rows: Vec<Row>, pub told: Vec<Told>, /// the picks of the slot that was closed last
    pub picked: Vec<Pick>, /// the buying and selling part's thread, once it was live
    pub lv: Option<(crossbeam_channel::Sender<LIn>, Arc<LSh>)>,
    #[cfg(test)]
    pub panic_at: u32,
}
impl KerP {
    pub fn new(k: KeysP, user: Pk, out: crossbeam_channel::Sender<Out>, sh: Arc<ShP>, fsh: Arc<FeedSh>) -> KerP {
        let ours = arbx::seller_tape::OWN.iter().map(|w| arbx::tx::pk(w)).chain([user]).chain(k.ours.iter().copied()).map(|w| pool::id(&w)).collect();
        KerP { c: None, m: None, d: Desk::new(DRAWS), k, user, out, sh, fsh, inline: false, job: None, asked_at: 0, errs: BTreeMap::new(), start: (0, 0, 0, ""), ours, ids: Vec::new(), held: FxHashMap::default(), asked: FxHashMap::default(), by_pool: FxHashMap::default(), by_mint: FxHashMap::default(), coins: FxHashMap::default(), tops: Tops::default(),
            seen: 0, t_seen: BTreeMap::new(), closed: 0, clock: 0, last_rx: 0, silent: false, broken: false, drops: 0, tap_drops: 0, saver: None, last_save: 0, n: CntP::default(), us_tx: Ring::default(), us_slot: Ring::default(), us_max: 0.0, lag: Ring::default(), feed_lag: Ring::default(), last_status: 0, sum_at: 0, rows: Vec::new(), told: Vec::new(), picked: Vec::new(), lv: None,
            #[cfg(test)]
            panic_at: 0 }
    }
    fn rec(&self, mut v: serde_json::Value, now: u64) { v["t"] = now.into(); v["part"] = "pools".into(); let _ = self.out.send(Out::Rec(v)); }
    fn line(&self, l: String) { let _ = self.out.send(Out::Line(l)); }
    fn at(&self) -> u32 { self.clock.max(self.seen) }
    pub fn ready(&self) -> bool { self.c.is_some() && self.m.is_some() }
    fn to_live(&self, m: LIn) { if let Some((t, sh)) = &self.lv { if t.try_send(m).is_err() { sh.drop.fetch_add(1, Ordering::Relaxed); } } }
    /// THE PICKS OF A SLOT TO THE BUYING PART: each with its names' token accounts as they are known now, or why there is none
    fn arm(&self, v: &[Pick], t0: u64) {
        let Some((_, sh)) = self.lv.as_ref().filter(|l| l.1.live.load(Ordering::SeqCst)) else { return };
        for p in v.iter().filter(|p| p.ok && !p.late) {
            let i = &self.ids[p.p as usize]; let st = i.st.iter().filter(|q| q.0 != 0 && q.0 + 2 <= p.s).max_by_key(|q| q.0).map(|q| q.1).filter(|q| (q.price() / p.px - 1.0).abs() < 1e-3); let (Some(st), Some(prog)) = (st, i.prog) else { self.rec(serde_json::json!({"ev": "mk2_notry", "slot": p.s, "mint": b58(&i.mint), "why": if i.prog.is_none() { "the coin's token program is not known" } else { "the pool's state is not sure" }}), now_ns()); continue };
            let who: Vec<_> = p.n.iter().filter(|n| n.h != 0).map(|n| (n.h, self.acct(p.p, n.h, n.bal).map(|(a, _)| Who { owner: self.held[&(p.p, n.h)].owner, h: n.h, acct: a, b: ((1.0 - pb::NEED) * n.bal) as u64 }))).collect();
            for w in who.iter().filter_map(|w| w.1.ok()) { sh.bl.ask(i.mint, w.owner, p.s); }
            self.to_live(LIn::Arm(Box::new(Arm { id: PoolId { pool: i.pool, mint: i.mint, coin_creator: i.creator, base_prog: prog, fee_to: i.fee_to }, slot: p.s as u64, st, who, t0, ask: self.sh.clone() })));
        }
    }
    pub fn set(&mut self, k: KeysP) {
        if (&k.model, k.model_age_h) != (&self.k.model, self.k.model_age_h) || (self.c.is_none() && (&k.state, k.state_age_h) != (&self.k.state, self.k.state_age_h)) { self.asked_at = 0; }
        else if self.c.is_some() && k.state != self.k.state { self.line("  MK2 pools: the start file changed: it counts from the next start of the part".into()); }
        if k.ours != self.k.ours { self.line("  MK2 pools: mk2p_ours changed: it counts from the next start of the part".into()); } self.k = k;
    }
    fn files(&mut self, now: u64) {
        if let Some(r) = self.job.as_ref() { match r.try_recv() { Ok(g) => { self.job = None; self.take(g, now); } Err(crossbeam_channel::TryRecvError::Empty) => return, Err(_) => { self.job = None; self.say("loader", None, "its thread died".into(), now); } } }
        if self.at() == 0 || (self.asked_at != 0 && now < self.asked_at + FILES_EVERY) { return; } let m = self.m.as_ref().map(|x| &x.1) != Some(&self.k.model); if !m && self.c.is_some() { return; } self.asked_at = now.max(1);
        let w = Want { model: m.then(|| self.k.model.clone()), model_age_h: self.k.model_age_h, state: self.c.is_none().then(|| self.k.state.clone()), save: self.k.save.clone().filter(|_| self.k.own_save), at: self.at(), age_h: self.k.state_age_h };
        if self.inline { let g = load(w); self.take(g, now); return; } let (tx, rx) = crossbeam_channel::bounded(1);
        match std::thread::Builder::new().name("mk2p-load".into()).spawn(move || { arbx::runtime::nice_this_thread(super::ps100_sl1::CORE_NICE); let _ = tx.send(load(w)); }) { Ok(_) => self.job = Some(rx), Err(e) => self.say("loader", None, format!("no thread: {e}"), now) }
    }
    fn say(&mut self, what: &'static str, f: Option<&Fl>, e: String, now: u64) {
        if self.errs.get(what) == Some(&e) { return; } self.n.refused_files += 1; self.rec(serde_json::json!({"ev": "mk2_file", "what": what, "ok": false, "path": f.and_then(|f| f.path.clone()), "sha256": f.and_then(|f| f.sha.clone()), "err": e}), now);
        self.line(format!("  MK2 pools {what} NOT loaded ({e}): {}", if what == "model" && self.m.is_some() { "the old one stays" } else { "no pick until it is there" })); self.errs.insert(what, e);
    }
    fn take(&mut self, g: Got, now: u64) {
        let ms = r4(g.ms);
        if let Some((f, r)) = g.model { match r {
            Err(e) => self.say("model", Some(&f), e, now),
            Ok(m) => {
                let old = self.m.as_ref().map(|m| m.0.sha256.clone());
                self.rec(serde_json::json!({"ev": "mk2_file", "what": "model", "ok": true, "name": m.name, "sha256": m.sha256, "was": old, "path": f.path, "ms": ms, "trees": m.trees(), "slot": m.slot, "tapes": m.head["tapes"], "upto": m.head["upto"], "gate": m.head["gate_sha256"], "rule": m.head["rule"], "places": Places::embedded().sha256}), now);
                self.line(format!("  MK2 pools model {} -> {} ({}..), in force from the end of slot {} on", old.as_ref().map_or("none".into(), |o| format!("{}..", &o[..8])), m.name, &m.sha256[..8], self.closed + 1)); self.n.swaps += old.is_some() as u64; self.errs.remove("model"); self.m = Some((m, f));
            }
        } }
        match g.start {
            Some(Err(e)) => { let f = self.k.state.clone(); self.say("state", Some(&f), e, now) }
            Some(Ok(s)) => {
                let s = *s; let g = gap_h(self.at(), s.slot); for e in &s.not { self.rec(serde_json::json!({"ev": "mk2_file", "what": "own save", "ok": false, "err": e}), now); self.line(format!("  MK2 pools: its own save is NOT taken as a start file ({e}): the control file's")); }
                self.rec(serde_json::json!({"ev": "mk2_file", "what": "start", "ok": true, "from": s.from.0, "state": s.from.1, "wallets": s.n, "mb": s.w.bytes() >> 20, "slot": s.slot, "gap_h": g, "ms": ms}), now);
                self.line(format!("  MK2 pools start file loaded: {} wallets up to slot {} ({g:.1} h ago, {}), {} MB in memory, the rest asleep in a file, {ms:.0} ms", s.n, s.slot, s.from.0, s.w.bytes() >> 20)); if g > super::ps111_sl2::START_OLD_H { self.line(format!("  MK2 pools WARNING: THE START FILE IS {g:.1} h OLD: what the wallets did since then is missing in their records")); }
                self.start = (self.at(), s.slot, s.n, s.from.0); self.errs.remove("state"); let mut c = Core::new(s.w); c.closed = self.closed; self.c = Some(c);
                // (pools that opened before the records were there have no counters: they are never looked at)
                self.ids.clear(); self.held.clear(); self.asked.clear(); self.by_pool.clear(); self.by_mint.clear();
            }
            None => {}
        }
        self.sh.ready.store(self.ready(), Ordering::Release);
    }
    /// something is missing in what this thread saw: no pool that is open counts any more; `curve`: neither do the coins that are on the curve now
    fn hole(&mut self, why: &'static str, curve: bool, now: u64) {
        self.to_live(LIn::Gap); *self.n.holes.entry(why).or_default() += 1; if let Some(c) = self.c.as_mut() { c.hole(); } if curve { for c in self.coins.values_mut() { c.whole = false; } }
        self.rec(serde_json::json!({"ev": "mk2_file", "what": "hole", "ok": false, "why": why, "slot": self.seen, "curve": curve}), now); self.line(format!("  MK2 pools: {why} at slot {}: no pool that is open now is picked from any more", self.seen));
    }
    /// the main loop's copy of an executed tx: launches, curve trades
    pub fn curve(&mut self, slot: u32, idx: u32, cr: &[Pk], tr: &[(Pk, Cv)], now: u64) {
        let d = self.fsh.tap_drop.load(Ordering::Relaxed); if d != self.tap_drops { self.tap_drops = d; self.hole("curve trades dropped at a full queue", true, now); }
        if self.clock > 0 && slot > self.clock + AHEAD { self.n.bad_slot += 1; return; } self.tops.seen(slot, idx);
        for m in cr { self.n.launches += 1; self.coins.entry(arbx::seller::id8(m)).or_insert_with(|| Coin { whole: true, last: slot, v: Vec::new() }).last = slot; }
        for (m, c) in tr { self.n.curve += 1; let own = self.ours.contains(&c.u); let x = self.coins.entry(arbx::seller::id8(m)).or_insert_with(|| Coin { whole: false, last: slot, v: Vec::new() }); x.last = slot; x.v.push(Cv { own, ..*c }); }
    }
    /// a new connection: what the stream carried since its last tx is lost
    pub fn broke(&mut self) { self.broken = true; }
    /// one tx of its own PumpSwap stream
    pub fn feed(&mut self, x: PTx, lag: Option<i64>, now: u64) {
        let t0 = Instant::now(); let s = x.slot.min(u32::MAX as u64) as u32; if self.clock > 0 && s > self.clock + AHEAD { self.n.bad_slot += 1; return; } self.n.tx += 1; self.last_rx = now;
        if std::mem::take(&mut self.broken) && self.seen != 0 { self.hole("a new connection", false, now); } let d = self.fsh.drop.load(Ordering::Relaxed); if d != self.drops { self.drops = d; self.hole("txs dropped at a full queue", false, now); }
        if s > self.seen { self.seen = s; self.t_seen.insert(s, now); if self.closed == 0 { self.closed = s - 1; } } if self.n.tx % 16 == 0 { if let Some(l) = lag { self.feed_lag.add(l as f32 / 1e6); } }
        self.tops.seen(s, x.idx); let mut traded = false; if x.signer == self.user && self.lv.is_some() { self.to_live(LIn::Own(Box::new(x.clone()))); }
        for (j, raw) in &x.evs { match pool::event(raw) {
            Some(pool::Ev::Create(c)) => self.opened(s, &c, &x.keys, now),
            Some(pool::Ev::Trade(t)) => {
                let Some(p) = self.by_pool.get(&t.pool).copied() else { continue }; traded = true; let yy = t.pool_quote as f64 + t.virt as f64; if !(yy > 1e9 && (!t.buy || t.pool_base as f64 > t.base as f64 * 1.0000001)) { self.n.bad += 1; continue; }
                self.n.trades += 1; let u = pool::id(&t.user); let e = Ev { s, i: x.idx.min(65_535), j: *j, buy: t.buy, own: self.ours.contains(&u), g: 0, lp: t.lp_bps as f32 / 1e4, b: t.base as f32, q: t.q as f32, ub: t.user_base as f32, y0: t.pool_base as f64, yy0: yy }; if let Some(c) = self.c.as_mut() { c.trade(p, u, e); } self.saw(p, u, &t.user, raw, t.buy, s);
                { let i = &mut self.ids[p as usize]; i.creator = t.coin_creator; if t.fee_to != [0; 32] { i.fee_to = t.fee_to; } let st = t.after(); match i.st.iter_mut().find(|q| q.0 == s) { Some(q) => q.1 = st, None => { let q = i.st.iter_mut().min_by_key(|q| q.0).unwrap(); if s > q.0 { *q = (s, st); } } } }
                if self.lv.is_some() { self.to_live(LIn::St { pool: t.pool, st: t.after(), coin_creator: t.coin_creator, fee_to: t.fee_to, slot: s as u64, user: u, buy: t.buy, q: t.q, own: self.ours.contains(&u) }); }
            }
            Some(pool::Ev::Bad) => { self.n.bad += 1; }
            None => {}
        } }
        // a try of somebody: a tx without a trade in a pool that names the coin of an open pool
        if !traded { let me = pool::id(&x.signer); let mut last = None; for m in x.keys.iter().chain(&x.tmints) { let Some(p) = self.by_mint.get(m).copied() else { continue }; if last == Some(p) { continue; } last = Some(p); if self.ours.contains(&me) { self.n.tries_ours += 1; continue; } if self.ids[p as usize].s <= s { self.n.tries += 1; if let Some(c) = self.c.as_mut() { c.try_(p, me, x.idx, s); } } } }
        self.us_tx.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }
    /// a trade in the pool names his token account
    fn saw(&mut self, p: u32, u: u64, user: &Pk, raw: &[u8], buy: bool, s: u32) { let Some(a) = raw.get(184..216).map(|a| -> Pk { a.try_into().unwrap() }).filter(|a| *a != [0; 32]) else { return }; let h = self.held.entry((p, u)).or_default(); h.owner = *user; h.two |= h.acct != [0; 32] && h.acct != a; h.acct = a; h.pool = true; if !buy { h.sold = [(s, a), h.sold[0], h.sold[1]]; } }
    /// THE ACCOUNT THE CHECK OF A TRY WOULD ASK for a pick's name, as it is known now; `bal`: his tokens as the counters have them
    pub fn acct(&self, p: u32, h: u64, bal: f64) -> Result<(Pk, bool), &'static str> { let x = self.held.get(&(p, h)).ok_or(NO_ACCT)?; if x.two { return Err(TWO_ACCTS); } if x.acct == [0; 32] { return Err(NO_ACCT); } if !x.pool && (x.on_curve as f64 - bal).abs() > 0.001 * bal { return Err(OTHER_BAL); } Ok((x.acct, x.pool)) }
    /// the main loop's answers: the holders at the end of the curve
    fn accounts(&mut self) { for (p, v) in self.sh.accts.take() { for (o, a, q) in v { let h = self.held.entry((p, pool::id(&o))).or_default(); h.owner = o; h.on_curve = q; match a { None => h.two = true, Some(a) => { h.two |= h.acct != [0; 32] && h.acct != a; h.acct = a; } } } } }
    fn opened(&mut self, s: u32, c: &arbx::gd::CreatePool, keys: &[Pk], now: u64) {
        self.n.creates += 1; if c.quote_mint != *arbx::gd::WSOL || c.quote <= MIN_OPEN || c.base <= MIN_BASE { self.n.not_ours += 1; return; } if self.by_mint.contains_key(&c.base_mint) { self.n.twice += 1; return; } let Some(core) = self.c.as_mut() else { return };
        let p = core.open(Open { s, m8: arbx::seller::id8(&c.base_mint), cre: pool::id(&c.coin_creator), launch: s, curve: Vec::new(), whole: true }); debug_assert_eq!(p as usize, self.ids.len()); self.ids.push(Id { pool: c.pool, mint: c.base_mint, creator: c.coin_creator, s, set: false, prog: None, fee_to: [0; 32], st: Default::default() }); let prog = [*arbx::pda::TOKEN_2022, *arbx::pda::TOKEN_PROGRAM].into_iter().find(|q| keys.contains(&arbx::pda::ata(&c.pool, &c.base_mint, q))); self.ids[p as usize].prog = prog; self.by_pool.insert(c.pool, p); self.by_mint.insert(c.base_mint, p); self.sh.accts.ask(p, c.base_mint);
        let x = self.coins.get(&arbx::seller::id8(&c.base_mint)); self.rec(serde_json::json!({"ev": "mk2_pool", "slot": s, "pool": b58(&c.pool), "mint": b58(&c.base_mint), "sol": c.quote as f64 / 1e9, "whole": x.is_some_and(|x| x.whole), "curve_trades": x.map_or(0, |x| x.v.len())}), now);
    }
    pub fn tick(&mut self, now: u64, clock: u64) {
        let c = clock.min(u32::MAX as u64) as u32; if c > self.clock { self.clock = c; }
        let quiet = self.last_rx != 0 && now > self.last_rx + self.k.stale_ms * 1_000_000; if quiet && !self.silent { self.hole("the stream is silent", false, now); } self.silent = quiet;
        if self.closed != 0 { loop {
            let t = self.closed + 1; if self.seen <= t && self.clock < t + 2 { break; } let first = self.t_seen.range(t + 1..).next().is_some_and(|x| now >= *x.1 + self.k.grace_ms * 1_000_000); if !first { if self.clock >= t + 2 && self.seen >= t { self.n.forced += 1; } else { break; } } self.close(t, now);
        } }
        self.files(now); if now > self.last_status + STATUS_EVERY { if self.last_status != 0 { self.status(now); } self.last_status = now; }
    }
    fn close(&mut self, t: u32, now: u64) {
        #[cfg(test)]
        if self.panic_at == t { panic!("asked for by a test"); }
        self.closed = t; self.n.closed += 1; self.to_live(LIn::Over(t as u64)); let t0s = self.t_seen.range(t + 1..).next().filter(|x| *x.0 == t + 1).map(|x| *x.1); if let Some(x) = self.t_seen.range(t + 1..).next() { self.lag.add(now.saturating_sub(*x.1) as f32 / 1e6); } while self.t_seen.first_key_value().is_some_and(|x| *x.0 <= t) { self.t_seen.pop_first(); } let late = self.clock >= t + 2; self.n.closed_late += late as u64; let t0 = Instant::now(); self.picked.clear();
        self.accounts(); let Some(c) = self.c.as_mut() else { return };
        // the coins whose pool opened: what they did on the curve
        for p in (0..self.ids.len()).rev() { let i = &mut self.ids[p]; if i.s + 64 < t { break; } if i.set || i.s > t { continue; } i.set = true; let x = self.coins.remove(&arbx::seller::id8(&i.mint)); let w = x.as_ref().is_some_and(|x| x.whole); self.n.not_whole += !w as u64; let v = x.map_or(Vec::new(), |x| x.v); c.curve(p as u32, v.iter().map(|x| x.s).min().unwrap_or(i.s), w, v); }
        let m = self.m.as_ref().map(|m| &m.0); let tops = &self.tops; c.close(t, tops, &mut |x| m.is_some_and(|m| m.keeps(x)), &mut self.rows); self.d.n.rows += self.rows.len() as u64;
        match m { None => self.n.no_model += 1, Some(m) if !self.rows.is_empty() => self.picked = picks(m, c, &self.rows, &c.x, tops.lead(t + 2), late, &mut |_r, _b, _y| { #[cfg(feature = "memprof")] rows_out(_r, _b, *_y); }), _ => {} } let us = t0.elapsed().as_nanos() as f32 / 1e3; self.us_slot.add(us); self.us_max = self.us_max.max(us);
        // (a sleeping record that cannot be read: the numbers are not the study's any more; no pick until a start file is loaded again)
        if let Some(e) = self.c.as_mut().and_then(|c| c.w.sick.take()) { self.picked.clear(); self.to_live(LIn::Gap); let f = self.k.state.clone(); self.say("state", Some(&f), format!("a wallet's record could not be read ({e}): no picks until a start file is loaded again"), now); self.c = None; self.sh.ready.store(self.ready(), Ordering::Release); return; }
        // ---- the picks are made: the records, then the money of those whose slot is long over
        let v = std::mem::take(&mut self.picked); for p in &v { let mut a = [None; 2]; for (n, a) in p.n.iter().zip(&mut a).filter(|n| n.0.h != 0) { self.n.names += 1; match self.acct(p.p, n.h, n.bal) { Ok((k, pool)) => { *a = Some(k); self.n.known[pool as usize] += 1 } Err(e) => *self.n.unknown.entry(e).or_default() += 1 } } self.asked.insert((p.p, p.s), a); self.rec(self.pick_json(p), now); } if !v.is_empty() { self.sh.launch.ask(t + 2, v.iter().map(|p| self.ids[p.p as usize].mint)); if let Some(t0) = t0s { self.arm(&v, t0); } } self.d.put(&v); self.picked = v;
        let mut told = std::mem::take(&mut self.told); self.d.done(t, self.c.as_ref().unwrap(), &self.tops, Places::embedded(), true, &mut told);
        for w in &told { for x in 0..pb::NAMES { if let Some(q) = self.sold_from(w, x) { self.n.from[q] += 1; } } let said = self.sh.launch.get(&self.ids[w.pick.p as usize].mint, w.pick.s); self.n.launch_open += said.is_none() as u64; let no = said.flatten(); self.n.refused_launch += no.is_some() as u64; if w.p.seen.sale.is_some() || !w.p.st.is_empty() { self.n.told += 1; self.rec(self.buy_json(w, no), now); } } for w in &told { self.asked.remove(&(w.pick.p, w.pick.s)); } self.told = told;
        if t % 64 == 0 { self.sh.launch.upto(t); } if t % 4096 == 0 { self.coins.retain(|_, c| c.last + QUIET > t); self.coins.shrink_to_fit(); } if t % 1024 == 0 { self.held.retain(|k, _| self.c.as_ref().unwrap().alive(k.0) || self.ids[k.0 as usize].s + 1_000 > t); let c = self.c.as_ref().unwrap(); let gone = |p: u32| !c.alive(p) && c.opened(p) + 6_000 < t; self.by_pool.retain(|_, p| !gone(*p)); }
        if self.sum_at == 0 { self.sum_at = t; } else if t >= self.sum_at + SUM_SLOTS { self.sum_at = t; if self.d.b.picks > 0 { self.rec(self.sum_json(), now); } } self.sh.closed.store(t as u64, Ordering::Release);
        // the save goes a piece a slot, behind the slot's work
        if let Some(mut z) = self.saver.take() { match z.step(&self.c.as_ref().unwrap().w, SAVE_STEP) { Ok(false) => self.saver = Some(z), Ok(true) => self.save_end(z), Err(e) => self.save_err(e.to_string(), now) } }
        else if self.last_save == 0 { self.last_save = now; } else if now > self.last_save + self.k.save_min * 60_000_000_000 { if let Some(p) = self.k.save.clone() { self.last_save = now; self.n.saves += 1; match Saver::new(p, t, &self.c.as_ref().unwrap().w) { Ok(z) => self.saver = Some(z), Err(e) => self.save_err(e.to_string(), now) } } }
    }
    fn save_err(&mut self, e: String, now: u64) { self.n.save_errs += 1; self.rec(serde_json::json!({"ev": "mk2_file", "what": "saved", "ok": false, "path": self.k.save, "err": e}), now); }
    fn save_end(&mut self, z: Saver) { let out = self.out.clone(); if self.inline { z.end(&out); } else if std::thread::Builder::new().name("mk2p-save".into()).spawn(move || { arbx::runtime::nice_this_thread(super::ps100_sl1::CORE_NICE); z.end(&out) }).is_err() { self.n.save_errs += 1; } }
    fn pick_json(&self, p: &Pick) -> serde_json::Value {
        let i = &self.ids[p.p as usize]; let n: Vec<_> = p.n.iter().filter(|n| n.h != 0).map(|n| serde_json::json!({"id": format!("{:016x}", n.h.swap_bytes()), "rank": n.rk, "tokens": n.bal, "chance": r7(n.say.p), "money": r7(n.say.v), "share": r7(n.say.f), "w": n.w as f64, "account": match self.acct(p.p, n.h, n.bal) { Ok((_, true)) => "seen in the pool", Ok(_) => "seen on the curve", Err(e) => e }})).collect();
        serde_json::json!({"ev": "mk2_pick", "label": "MODELLED", "slot": p.s, "mint": b58(&i.mint), "pool": b58(&i.pool), "names": n, "expected": r9(p.e), "value": r9(p.value), "size": pb::SIZE, "limit": pb::LIMIT, "lead": LEAD[p.lead.min(3) as usize], "age": p.age, "price": p.px, "pool_sol": r4(p.yy / 1e9), "whole": p.ok, "late": p.late, "clock": self.clock, "model": self.m.as_ref().map(|m| m.0.sha256[..8].to_string())})
    }
    fn buy_json(&self, w: &Told, refused: Option<&'static str>) -> serde_json::Value {
        let (p, i, s) = (&w.pick, &self.ids[w.pick.p as usize], &w.p.seen); let mut l = serde_json::json!({}); for (k, n) in LINES.iter().enumerate() { let x = w.p.mean(k); l[n.name] = serde_json::json!([r4(x[0]), r9(x[1]), r9(x[2])]); }
        serde_json::json!({"ev": "mk2_buy", "label": "MODELLED", "slot": p.s, "mint": b58(&i.mint), "pool": b58(&i.pool), "value": r9(p.value), "lost": w.lost, "refused_launch": refused, "sold_before": if w.p.f1 < 0.0 { serde_json::Value::Null } else { r4(w.p.f1).into() }, "bought_in_draws": w.bought, "draws": DRAWS, "part_that_buys_normal_cautious": l,
            "sold_from": (0..pb::NAMES).map(|x| self.sold_from(w, x).map(|q| ["the known account", "another account", "no account was known"][q])).collect::<Vec<_>>(), "his_sale": s.sale.map(|x| serde_json::json!({"slot": x.0, "place": x.1, "name": s.who + 1})), "open_at": s.open, "others_tries": s.tries, "next_try_behind": s.next_try, "still_under_the_limit": {"places_behind": pb::BEHIND, "yes": s.under}})
    }
    /// name x of a pick sold in slots s-1, s: 0 from the account that was known, 1 from another one, 2 no account was known; None: no sale of his was seen
    fn sold_from(&self, w: &Told, x: usize) -> Option<usize> { let (p, n) = (&w.pick, &w.pick.n[x]); let h = self.held.get(&(p.p, n.h)).filter(|_| n.h != 0)?; let (_, a) = *h.sold.iter().find(|q| q.0 + 1 >= p.s && q.0 <= p.s)?; Some(match self.asked.get(&(p.p, p.s)).and_then(|a| a[x]) { None => 2, Some(k) => (k != a) as usize }) }
    fn sum_json(&self) -> serde_json::Value {
        let f = |x: &Money| serde_json::json!({"known": x.known, "tried": r4(x.tried), "buys": r4(x.fills), "won": r4(x.won), "no_sale_of_a_name": r4(x.stray), "fees": r9(x.fees), "normal": r9(x.plain), "cautious": r9(x.cautious), "without_5_best_coins": [r9(x.n5), r9(x.c5)], "cautious_of_the_draws": [r4(x.low), r4(x.high)]});
        let mut j = serde_json::json!({}); for (k, n) in LINES.iter().enumerate() { j[n.name] = serde_json::json!({"size": n.size, "tries": SETS[n.set], "far": n.far, "worst": f(&self.d.b.money(k)), "at": (0..KNOWN.len()).map(|c| f(&self.d.b.money_at(k, c))).collect::<Vec<_>>()}); }
        serde_json::json!({"ev": "mk2_sum", "part": "pools", "label": "MODELLED", "slot": self.closed, "main": LINES[0].name, "pools": j, "picks": self.d.b.picks, "draws": DRAWS})
    }
    pub fn json(&self) -> serde_json::Value {
        let pc = |r: &Ring| { let p = r.pct(); serde_json::json!([p.0, p.1]) }; let (n, o, d) = (&self.n, Ordering::Relaxed, &self.d.n);
        let mut j = serde_json::json!({"slot": self.closed, "clock": self.clock, "seen": self.seen, "ready": self.ready(), "err": self.errs, "model": self.m.as_ref().map(|m| (&m.0.name, &m.0.sha256[..12], m.0.slot)), "swaps": n.swaps, "refused": n.refused_files, "tx": n.tx, "trades": n.trades, "bad_trades": n.bad, "tries": n.tries, "tries_ours": n.tries_ours,
            "pools": {"opened": n.creates, "not_for_us": n.not_ours, "second": n.twice, "followed": self.ids.len(), "not_whole": n.not_whole}, "curve": {"launches": n.launches, "trades": n.curve, "coins": self.coins.len(), "kept": self.coins.values().map(|c| c.v.len()).sum::<usize>()}, "closed": n.closed, "closed_late": n.closed_late, "forced": n.forced, "holes": n.holes, "bad_slot": n.bad_slot, "no_model_slots": n.no_model,
            "feed": {"connections": self.fsh.conns.load(o), "dropped": self.fsh.drop.load(o), "tap_dropped": self.fsh.tap_drop.load(o), "errors": self.fsh.errs.load(o), "last_error": self.fsh.last_err.lock().map(|e| e.clone()).unwrap_or_default(), "silent": self.silent, "lag_ms": pc(&self.feed_lag)},
            "picks": {"rows": d.rows, "picks": d.picks, "not_whole": d.not_whole, "late": d.late, "lost": d.lost, "priced": d.priced, "told": n.told, "refused_launch": n.refused_launch, "launch_open": n.launch_open, "accounts": {"names": n.names, "seen_on_the_curve": n.known[0], "seen_in_the_pool": n.known[1], "not_known": n.unknown, "sold_from_the_known_one": n.from[0], "sold_from_another": n.from[1], "sold_and_none_known": n.from[2]}, "waiting": self.d.waiting()}, "us": {"tx": pc(&self.us_tx), "slot": pc(&self.us_slot), "slot_max": self.us_max}, "ms_after_slot": pc(&self.lag), "saves": n.saves, "save_errs": n.save_errs});
        if let Some(c) = &self.c { j["records"] = serde_json::json!({"wallets": c.w.len(), "awake": c.w.awake(), "wake_us": c.w.wake_us(), "mb": c.w.bytes() >> 20, "slot": self.start.1, "from": self.start.3, "start_age_h": gap_h(self.start.0, self.start.1), "open": c.followed(), "holders": c.holders(), "late_trades": c.n.late}); }
        j["money"] = self.sum_json(); j
    }
    fn status(&mut self, now: u64) {
        let mut j = self.json(); j["ev"] = "mk2_status".into(); let live = self.lv.as_ref().filter(|l| l.1.live.load(Ordering::SeqCst)).is_some(); j["mode"] = if live { "live" } else { "log" }.into(); if let Some(l) = &self.lv { j["live"] = l.1.stat.lock().unwrap_or_else(|e| e.into_inner()).clone(); } let l = |k: usize| self.d.b.money(k); let (a, b, z, n) = (l(0), l(1), l(pb::STUDY), &self.n);
        self.line(format!("MK2 status: MARKHOR 2 POOLS, {} | {} | slot {} | pools followed {} of {} opened, {} picks | MODELLED one name a try, 1.5 ◎: {:.1} buys {:+.3} / {:+.3} ◎ (normal / cautious), without the 5 best coins {:+.3} / {:+.3}; 0.5 ◎: {:+.3} / {:+.3}; the study's two names {:+.3} / {:+.3} | dropped {} + {} holes {} late {} | slot {:.0} / {:.0} us, {:.0} ms after its end",
            if live { "LIVE" } else { "THE NOTES" }, if !self.ready() { format!("NOT READY: {}", self.errs.iter().map(|(k, e)| format!("{k}: {e}")).collect::<Vec<_>>().join("; ")) } else { self.m.as_ref().unwrap().0.name.clone() }, self.closed, self.ids.len(), n.creates, self.d.n.picks, a.fills, a.plain, a.cautious, a.n5, a.c5, b.plain, b.cautious, z.plain, z.cautious,
            self.fsh.drop.load(Ordering::Relaxed), self.fsh.tap_drop.load(Ordering::Relaxed), n.holes.values().sum::<u64>(), n.closed_late, self.us_slot.pct().0, self.us_slot.pct().1, self.lag.pct().0)); self.rec(j, now);
    }
    pub fn finish(&mut self) -> serde_json::Value {
        if let (Some(p), Some(c)) = (self.k.save.clone(), self.c.as_ref()) { self.saver = None; self.n.saves += 1; match Saver::new(p, self.closed, &c.w).and_then(|mut z| z.step(&c.w, usize::MAX).map(|_| z)) { Ok(z) => z.end(&self.out), Err(e) => self.save_err(e.to_string(), now_ns()) } }
        let now = now_ns(); if self.d.b.picks > 0 { self.rec(self.sum_json(), now); } self.json()
    }
}
/// what its thread is told
pub enum PIn { /// the buying part's thread
    Live(crossbeam_channel::Sender<LIn>, Arc<LSh>), Curve(u32, u32, Vec<Pk>, Vec<(Pk, Cv)>), Set(Box<KeysP>), Finish(crossbeam_channel::Sender<serde_json::Value>), Stop }
/// ON ITS OWN THREAD: a panic in here ends this part alone
fn core_thread(mut k: Box<KerP>, q: crossbeam_channel::Receiver<PIn>, feed: crossbeam_channel::Receiver<FeedMsg>, clock: Arc<Shared>) {
    arbx::runtime::nice_this_thread(super::ps100_sl1::CORE_NICE); let (sh, out) = (k.sh.clone(), k.out.clone());
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| loop {
        let mut n = 0;
        loop {
            let m = if n == 0 { crossbeam_channel::select! { recv(q) -> m => match m { Ok(m) => Some(m), Err(_) => return }, recv(feed) -> x => { match x { Ok(Some((x, l))) => k.feed(x, l, now_ns()), Ok(None) => k.broke(), Err(_) => std::thread::sleep(Duration::from_millis(2)) } None } default(Duration::from_millis(2)) => break } }
                else { match q.try_recv() { Ok(m) => Some(m), Err(crossbeam_channel::TryRecvError::Disconnected) => return, Err(_) => match feed.try_recv() { Ok(Some((x, l))) => { k.feed(x, l, now_ns()); None } Ok(None) => { k.broke(); None } Err(_) => break } } };
            match m { Some(PIn::Curve(s, i, c, t)) => k.curve(s, i, &c, &t, now_ns()), Some(PIn::Set(x)) => k.set(*x), Some(PIn::Live(t, s)) => k.lv = Some((t, s)), Some(PIn::Finish(r)) => { let _ = r.send(k.finish()); return; } Some(PIn::Stop) => return, None => {} }
            n += 1; if n >= 64 { break; }
        }
        k.tick(now_ns(), clock.cur_slot());
    }));
    if let Err(e) = r {
        let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default(); sh.dead.store(true, Ordering::Release); sh.ready.store(false, Ordering::Release);
        let _ = out.send(Out::Rec(serde_json::json!({"ev": "mk2_file", "part": "pools", "ok": false, "what": "arm died", "err": why, "t": now_ns()}))); let _ = out.send(Out::Line(format!("  MK2 pools: its thread DIED ({why}): the pools' notes are off for this run (nothing else is touched)")));
    }
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
pub struct Mk2p { pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>, pub used: bool, pub on: bool, /// the control file says "live"; the buying part's switch, limits and thread
    pub asked: bool, pub lv: Lm, pub tab: super::ps123_mk2ptab::Tab, pub k: KeysP, /// its queue: Some = it runs (on_exec's one branch)
    pub tap: Option<crossbeam_channel::Sender<PIn>>, h: Option<std::thread::JoinHandle<()>>, pub feed_tx: Option<crossbeam_channel::Sender<FeedMsg>>, feed_stop: Option<Arc<AtomicBool>>, pub sh: Arc<ShP>, pub fsh: Arc<FeedSh>, pub dead: bool, set_due: bool, pub us_tap: Ring, pub ctl_changes: u64, pub ctl_errors: u64, pub no_threads: bool, /// the replay tool hands the stream over itself
    pub no_stream: bool,
    #[cfg(test)]
    pub parked: Option<(Box<KerP>, crossbeam_channel::Receiver<PIn>, crossbeam_channel::Receiver<FeedMsg>)> }
impl Default for Mk2p { fn default() -> Mk2p { Mk2p { ctl: None, used: false, on: false, asked: false, lv: Lm::default(), tab: Default::default(), k: KeysP::default(), tap: None, h: None, feed_tx: None, feed_stop: None, sh: Arc::new(ShP::default()), fsh: Arc::new(FeedSh::default()), dead: false, set_due: false, us_tap: Ring::default(), ctl_changes: 0, ctl_errors: 0, no_threads: cfg!(test), no_stream: false,
    #[cfg(test)]
    parked: None } } }
impl PsLive {
    pub(super) fn mk2p_start(&mut self) { let no_stream = self.mk2p.no_stream; self.mk2p = Mk2p { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), no_stream, ..Default::default() }; self.mk2p_ctl_check(true); }
    pub(super) fn mk2p_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.mk2p.ctl.clone() else { return }; if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok(); if let Some(c) = self.mk2p.ctl.as_mut() { c.2 = Instant::now(); } if !force && mt == mt0 { return; } if let Some(c) = self.mk2p.ctl.as_mut() { c.1 = mt; }
        let cur = self.mk2p.k.clone(); let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, &cur), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", &cur), Err(e) => Err(e.to_string()) }; self.mk2p_apply(got, &path);
    }
    pub(super) fn mk2p_out(&mut self, ok: bool, mut r: serde_json::Value, l: String) { r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip115p").is_none() { r["dip115p"] = true.into(); } r["t"] = now_ns().into(); self.rec(r); self.line(l); }
    fn mk2p_state(&self) -> serde_json::Value { let mut j = serde_json::json!({K_POOLS: if self.mk2p.lv.on { "live" } else if self.mk2p.on { "log" } else { "off" }}); for (k, v) in self.mk2p.k.state() { j[k] = v; } j }
    /// apply the parsed control keys (the tests call it directly)
    pub(super) fn mk2p_apply(&mut self, got: Result<CtlP, String>, path: &str) {
        let c = match got { Ok(c) => c, Err(e) => { if self.mk2p.used { self.mk2p.ctl_errors += 1; self.mk2p_out(false, serde_json::json!({"key": "the file", "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip115 pools: the control file is not taken ({e}): nothing changes")); } return } };
        if c.any && (c.on == Some(true) || !c.errs.is_empty()) { self.mk2p.used = true; } if !self.mk2p.used { return; }
        for (k, e) in c.errs { self.mk2p.ctl_errors += 1; self.mk2p_out(false, serde_json::json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip115 pools: \"{k}\" REFUSED ({e}): the old value stays")); }
        let was = self.mk2p_state(); let ch = self.mk2p.k != c.k; let feed = self.mk2p.k.feed != c.k.feed; self.mk2p.k = c.k; self.mk2p.on = c.on.unwrap_or(self.mk2p.on); let asked = self.mk2p.asked; self.mk2p.asked = c.live.unwrap_or(asked); let sent = self.mk2p.lv.on;
        if !self.mk2p.on { self.mk2p.lv.stop_due = !self.mk2pl_idle(); if self.mk2p.lv.stop_due { self.line("  MARKHOR 2 POOLS OFF: a position or a try is still open: no buy from here, its stream stays until that is over".into()); } else { self.mk2p_threads_stop(); } } else if self.mk2p.tap.is_none() && !self.mk2p.dead { self.mk2p_threads_start(); } else if ch { self.mk2p.set_due = true; self.mk2p_set(); if feed && self.mk2p.tap.is_some() { self.mk2p_feed_stop(); self.mk2p_feed_start(); } }
        let now_s = self.mk2p_state(); if now_s != was { self.mk2p.ctl_changes += 1; let (mut ch, mut old, mut txt) = (serde_json::json!({}), serde_json::json!({}), Vec::new());
        for (key, v) in now_s.as_object().unwrap() { if was.get(key) != Some(v) { ch[key] = v.clone(); old[key] = was.get(key).cloned().unwrap_or_default(); txt.push(format!("{key} {} -> {v}", was.get(key).cloned().unwrap_or_default())); } }
        let m = if self.mk2p.on { "MARKHOR 2 POOLS LOG: its picks in the pools and their money are noted (MODELLED), nothing is sent" } else { "MARKHOR 2 POOLS OFF: nothing" };
        self.mk2p_out(true, serde_json::json!({"dip115p": ch, "was": {"dip115p": old}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip115 pools: {} ({path}) | {m}", txt.join(", ")));
        }
        if ch && self.mk2p.lv.on { self.mk2p.lv.set_due = true; } self.mk2pt_tick(); self.mk2pl_apply(path);
        // "live" taken back by the control file is said too, whether it was live or refused (off: said above)
        if asked && !self.mk2p.asked && self.mk2p.on {
            let m = if sent { "no new buy from here; what it holds is still sold" } else { "it was not live (refused, waiting or put back before)" };
            self.mk2p_out(true, serde_json::json!({"dip115p": {"mk2_pools": "log"}, "was": {"dip115p": {"mk2_pools": "live"}}, "sent": sent, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip115 pools: mk2_pools \"live\" -> \"log\" ({path}) | MARKHOR 2 POOLS LOG: {m}"));
        }
    }
    /// the core thread gets the buying part's queue
    pub(super) fn mk2p_to_core(&mut self) { if let (Some(t), Some(l)) = (self.mk2p.tap.as_ref(), self.mk2p.lv.tx.clone()) { let _ = t.try_send(PIn::Live(l, self.mk2p.lv.sh.clone())); } }
    /// the new keys to the thread; a full queue: again at the next tick
    fn mk2p_set(&mut self) { if !std::mem::take(&mut self.mk2p.set_due) { return; } if let Some(t) = self.mk2p.tap.as_ref() { self.mk2p.set_due = matches!(t.try_send(PIn::Set(Box::new(self.mk2p.k.clone()))), Err(crossbeam_channel::TrySendError::Full(_))); } }
    fn mk2p_threads_start(&mut self) {
        let (sh, fsh) = (Arc::new(ShP::default()), Arc::new(FeedSh::default())); let ker = Box::new(KerP::new(self.mk2p.k.clone(), self.user, self.out.clone(), sh.clone(), fsh.clone())); self.mk2p.sh = sh; self.mk2p.fsh = fsh; let (tx, rx) = crossbeam_channel::bounded::<PIn>(Q_TAP); let (ftx, frx) = crossbeam_channel::bounded::<FeedMsg>(Q_FEED);
        #[cfg(test)]
        if self.mk2p.no_threads { self.mk2p.tap = Some(tx); self.mk2p.feed_tx = Some(ftx); self.mk2p.parked = Some((ker, rx, frx)); return; }
        let clock = self.sh.clone();
        match std::thread::Builder::new().name("mk2p-core".into()).spawn(move || core_thread(ker, rx, frx, clock)) { Ok(h) => { self.mk2p.tap = Some(tx); self.mk2p.h = Some(h); self.mk2p.feed_tx = Some(ftx); self.mk2p_feed_start(); }
            Err(e) => { self.rec(serde_json::json!({"ev": "mk2_file", "part": "pools", "ok": false, "what": "no thread", "err": e.to_string(), "t": now_ns()})); self.line(format!("  MK2 pools: no thread ({e}): off")); } }
    }
    fn mk2p_feed_stop(&mut self) { if let Some(s) = self.mk2p.feed_stop.take() { s.store(true, Ordering::SeqCst); } }
    fn mk2p_feed_start(&mut self) {
        let Some(ftx) = self.mk2p.feed_tx.clone() else { return }; if self.mk2p.no_stream { return; } let want = self.mk2p.k.feed.clone(); let f = PP1_FEEDS.get().and_then(|v| match &want { Some(n) => v.iter().find(|f| f.name == *n).cloned(), None => v.first().cloned() });
        let Some(f) = f else { self.rec(serde_json::json!({"ev": "mk2_file", "part": "pools", "ok": false, "what": "stream", "err": "no such yellowstone-tx feed in the run's config: no pool is seen", "want": want, "t": now_ns()})); self.line(format!("  MK2 pools STREAM: NONE ({}): no pool is seen", want.map_or("no yellowstone-tx [[feed]] in the run's config".into(), |n| format!("no yellowstone-tx [[feed]] named {n}")))); return };
        let (name, sh, stop) = (f.name.clone(), self.mk2p.fsh.clone(), Arc::new(AtomicBool::new(false))); self.mk2p.feed_stop = Some(stop.clone()); let include = vec![b58(&arbx::gd::PUMPSWAP)]; let ok = std::thread::Builder::new().name("mk2p-feed".into()).spawn(move || feed_thread(f, include, stop, sh, ftx)).is_ok();
        self.rec(serde_json::json!({"ev": "mk2_file", "part": "pools", "ok": ok, "what": "stream", "feed": name, "include": "PumpSwap", "failed": true, "t": now_ns()})); self.line(format!("  MK2 pools STREAM: its own PumpSwap stream on {name}'s endpoint {} (failed and do-nothing txs included)", if ok { "started" } else { "FAILED TO START" }));
    }
    /// (never waits: the threads end by themselves and give their memory back)
    pub(super) fn mk2p_threads_stop(&mut self) { self.mk2p_feed_stop(); if let Some(t) = self.mk2p.tap.take() { if !self.mk2p.no_threads { let _ = t.try_send(PIn::Stop); } } self.mk2p.feed_tx = None; self.mk2p.h = None; }
    /// ONE EXECUTED TX to its thread, at the very end of the main loop's work for it: its launches and curve trades over its own queue, never a wait; a full queue loses it for this part alone
    pub(super) fn mk2p_exec(&mut self, slot: u64, x: &arbx::feeds::ExecInfo) {
        let Some(t) = self.mk2p.tap.as_ref() else { return }; if !x.ok || (x.creates.is_empty() && x.trades.is_empty()) { return; } let t0 = Instant::now(); let (s, i) = (slot as u32, x.index as u32);
        let m = PIn::Curve(s, i, x.creates.iter().map(|c| c.mint).collect(), x.trades.iter().filter(|e| e.vsol > 0).map(|e| (e.mint, Cv { s, i: i.min(65_535) as u16, buy: e.buy, own: false, u: pool::id(&e.user), sol: e.sol as f64, tok: e.tok as f64 })).collect());
        if t.try_send(m).is_err() { self.mk2p.fsh.tap_drop.fetch_add(1, Ordering::Relaxed); } self.mk2p.us_tap.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }
    pub(super) fn mk2p_tick(&mut self) {
        self.mk2p_ctl_check(false); self.mk2p_set(); self.mk2pt_tick(); if self.mk2p.asked || self.mk2p.lv.tx.is_some() { self.mk2pl_tick(); }
        if self.mk2p.tap.is_some() && !self.mk2p.dead && (self.mk2p.sh.dead.load(Ordering::Acquire) || self.mk2p.h.as_ref().is_some_and(|h| h.is_finished())) { self.mk2p.dead = true; self.mk2p_threads_stop(); self.rec(serde_json::json!({"ev": "mk2_file", "part": "pools", "ok": false, "what": "thread died", "t": now_ns()})); self.line("  MK2 pools: its thread DIED: the pools' notes are off for this run (nothing else is touched)".into()); }
    }
    pub(super) fn mk2p_fs(&self) -> Option<serde_json::Value> { self.mk2p.used.then(|| self.mk2p_state()) }
    /// run_end: the part's numbers (waits up to 5 s: it writes its records first); None: "mk2_pools" never on
    pub(super) fn mk2p_finish(&mut self) -> Option<serde_json::Value> {
        if !self.mk2p.used { return None; } self.mk2p_feed_stop(); let (tx, rx) = crossbeam_channel::bounded(1);
        let mut j = match self.mk2p.tap.take() {
            #[cfg(test)]
            Some(_) if self.mk2p.no_threads => self.mk2p.parked.as_mut().map(|p| p.0.finish()).unwrap_or_else(|| serde_json::json!({})),
            Some(t) => { if t.send_timeout(PIn::Finish(tx), Duration::from_secs(1)).is_ok() { rx.recv_timeout(Duration::from_secs(4)).unwrap_or_else(|_| serde_json::json!({"err": "no answer from its thread"})) } else { serde_json::json!({"err": "its queue is full"}) } }
            None => serde_json::json!({}),
        };
        if let Some(l) = self.mk2pl_finish() { j["live"] = l; } let p = self.mk2p.us_tap.pct(); if super::ps122_mk2plive::opened() { j["table"] = self.mk2p.tab.json(); } j["mode"] = if self.mk2p.lv.on { "live" } else if self.mk2p.on { "log" } else { "off" }.into(); j["dead"] = self.mk2p.dead.into(); j["ctl_changes"] = self.mk2p.ctl_changes.into(); j["ctl_errors"] = self.mk2p.ctl_errors.into(); j["tap_us"] = serde_json::json!([p.0, p.1]); j["keys"] = self.mk2p_state(); Some(j)
    }
}
#[cfg(test)]
#[path = "dip115_mk2p_tests.rs"]
mod dip115_mk2p_tests;
