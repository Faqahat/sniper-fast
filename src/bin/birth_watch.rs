//! birth_watch: WATCH ONLY. How early do our own feeds show the address of a pump.fun token before it is created?
//! No wallet, no signing, no sending: this file has no code path that writes a transaction anywhere. The only secrets
//! read are the feed tokens named by `token_env` in the feed config (never printed, never logged; URLs neither).
//!
//! Lines (tab separated, t = CLOCK_REALTIME ns when the message was received, idx = position in the block incl. votes
//! where the feed gives it, else '-'):
//!   S feed t slot                                                      first message of a slot on this feed
//!   Z feed slot ntx nent ticks t_first t_last                           one finished slot of an entries feed
//!   W feed t slot idx eidx sig payer kind mints sol_in tok ver ok made  a tx whose fee payer is on the watch list
//!   C feed t slot idx eidx sig payer mint how dev fee ver quote made ok uri      a pump create
//!   L feed t slot idx sig payer mint j7 disc fee ver                    a LaunchLab / J7Tracker-program launch elsewhere
//!   A feed t slot idx sig payer table authority n hits ok addrs         ExtendLookupTable adding >= 2 addresses
//!   T t slot idx mint buy sol tok vsol vtok user sig                    executed trade on a mint we were warned about
//!   P START route mint t t_done slot idx feed payer sig old_ms          paper: we would start sending now
//!   P END route mint t0 slot0 idx0 feed0 payer0 tc slotc idxc feedc lead_ms lead_slots tries wallets how dev fee uri
//!   P NONE route mint t0 slot0 payer0 tries t_last slot_last            no create within the time limit
//!   O END feed mint t0 slot0 idx0 payer0 kind0 sig0 tc slotc idxc tries wallets   per feed: the first buy by ANY wallet that
//!                                                                       reached this feed before the create did (same feed, same clock)
//!   O NONE feed mint t0 slot0 idx0 payer0 kind0 sig0 t_last tries wallets        such buys, but no create and no trade ever seen
//!   G feed t gap_ms        silent gap > 1 s        H feed t key=value    health every 30 s, reconnects, stop reason
//! Routes: watch = a watch-list wallet's buy names the mint; table = a lookup table gets a mint and its curve; other =
//! somebody else's buy names it (only written when it was before the create).
use anyhow::{bail, Context, Result};
use arbx::fast::find_pda_fast;
use arbx::feeds::clock::now_ns;
use arbx::feeds::entries::parse_entries_poh;
use arbx::feeds::grpc::*;
use arbx::snipe;
use arbx::tx::{b58, parse_wire, pk, scan, Pk, Tx};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{mpsc, Arc, LazyLock, Mutex};
use std::time::Duration;
use tonic::codec::ProstCodec;

static PUMP: LazyLock<Pk> = LazyLock::new(|| pk("6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P"));
static MINT_AUTH: LazyLock<Pk> = LazyLock::new(|| pk("TSLvdd1pWpHVjahSpsvCXUbgwsL3JAcvokwaKt1eokM"));
static ALT: LazyLock<Pk> = LazyLock::new(|| pk("AddressLookupTab1e1111111111111111111111111"));
static LAUNCHLAB: LazyLock<Pk> = LazyLock::new(|| pk("LanMV9sAd7wArD4vJFi2qDdfnVhFxYSUg6eADduJ3uj"));
static J7PROG: LazyLock<Pk> = LazyLock::new(|| pk("J7pourVwqP1VtRNBiFNqbdGxwkx7ta2LHAURURRRJqmd"));
static STOP: AtomicBool = AtomicBool::new(false);
static DROPPED: AtomicU64 = AtomicU64::new(0);
static STOP_WHY: Mutex<String> = Mutex::new(String::new());

/// wallets that fire at pump launches before the create lands (24 Dec 2026)
const WATCH: [&str; 6] = ["6Kj5ChEZnyNjgATjjSvp8AveJRa9Nerjir2c4Nh2RVRp", "7VJZmgmCLXnoX8eBEeNCuCy2kTbn9ML43CzhqSShb7j4",
    "CSJVsZDEjUt3stANnULPqPZhnuNJDHeomP3TLZQrWir4", "7u3g996hMiA933SkgmJwXSz8LJbR8sLAHH6Qa5CiXzEG",
    "6p9YWCTr3zYbFxdRJTq7en3AUXXAxzVC4b8u1pFjsd9P", "4waprGTUVhLLz8UBPFTovR7YiFMdENU56PWVGxanLddn"];
/// a warned mint without a create is given up this long after its last warning
const NONE_AFTER_NS: u64 = 600_000_000_000;
/// a mint only named by other wallets' buys is given up after this
const ANY_AFTER_NS: u64 = 300_000_000_000;
/// executed trades of a warned mint are written this long after its create
const TRADES_FOR_NS: u64 = 120_000_000_000;

// ---------------------------------------------------------------- parsing (pure, tested on real transactions)

fn key_at(tx: &Tx, i: usize) -> Option<Pk> {
    if let Some(k) = tx.keys.get(i) { return Some(*k); }
    let (w, r) = tx.loaded.as_ref()?;
    let j = i - tx.keys.len();
    w.get(j).or_else(|| r.get(j.checked_sub(w.len())?)).copied()
}
fn all_keys(tx: &Tx) -> Vec<Pk> {
    let mut v = tx.keys.clone();
    if let Some((w, r)) = &tx.loaded { v.extend_from_slice(w); v.extend_from_slice(r); }
    v
}
fn curve_of(mint: &Pk) -> Pk { find_pda_fast(&[b"bonding-curve", mint], &PUMP).0 }

/// every mint a transaction names: a key whose pump curve address is among the keys too. Works for direct pump calls and
/// for any guard / router program, whatever its account order
fn mints_named(keys: &[Pk]) -> Vec<Pk> {
    let set: HashSet<&Pk> = keys.iter().collect();
    let mut out: Vec<Pk> = Vec::new();
    for k in keys.iter().skip(1) {
        // sysvars, system program, compute budget and the like: never a mint (cheap skip of the commonest keys)
        if k[8..] == [0u8; 24] || *k == *PUMP || out.contains(k) { continue; }
        if set.contains(&curve_of(k)) { out.push(*k); }
    }
    out
}

const SELLS: [([u8; 8], &str); 3] = [(arbx::snipe_build::SELL_DISC, "sell"), (arbx::snipe_build::SELL_EXACT_TOKENS_IN_V3_DISC, "sellv3in"), (arbx::snipe_build::SELL_V3_DISC, "sellv3")];
fn buy_name(d: &[u8; 8]) -> Option<&'static str> {
    Some(match *d {
        snipe::BUY_EXACT_QUOTE_IN_V3_DISC => "buyv3in", snipe::BUY_EXACT_QUOTE_IN_V2_DISC => "buyv2in", snipe::BUY_EXACT_SOL_IN_DISC => "buyin",
        snipe::BUY_DISC => "buy", snipe::BUY_V2_DISC => "buyv2", snipe::BUY_V3_DISC => "buyv3", _ => return None,
    })
}
struct PumpCall { kind: String, mint: Option<Pk>, a: u64, b: u64 }
/// the first top-level pump buy / sell; `a`, `b` = its two amounts (exact-in buys: SOL in, min tokens; others: tokens, max SOL)
fn pump_call(tx: &Tx) -> Option<PumpCall> {
    let mut other = None;
    for ix in &tx.ixs {
        if tx.keys.get(ix.program as usize) != Some(&*PUMP) || ix.data.len() < 8 { continue; }
        let d: [u8; 8] = ix.data[..8].try_into().ok()?;
        let u = |o: usize| ix.data.get(o..o + 8).and_then(|x| x.try_into().ok()).map(u64::from_le_bytes).unwrap_or(0);
        let name = buy_name(&d).or_else(|| SELLS.iter().find(|s| s.0 == d).map(|s| s.1));
        if let Some(n) = name {
            // the old 16-account layouts carry the mint at [2], the quote-model ones at [1]
            let pos = if matches!(n, "buy" | "buyin" | "sell") { 2 } else { 1 };
            let mint = ix.accounts.get(pos).and_then(|i| key_at(tx, *i as usize));
            return Some(PumpCall { kind: n.into(), mint, a: u(8), b: u(16) });
        }
        other.get_or_insert_with(|| PumpCall { kind: format!("x{}", d.iter().map(|b| format!("{b:02x}")).collect::<String>()), mint: None, a: 0, b: 0 });
    }
    other
}
fn is_buyish(kind: &str) -> bool { kind.starts_with("buy") || kind == "cpi" }

/// (kind, mints, a, b) of any transaction touching pump: kind "cpi" = pump only through another program
fn named(tx: &Tx) -> (String, Vec<Pk>, u64, u64) {
    let keys = all_keys(tx);
    let mut m = mints_named(&keys);
    match pump_call(tx) {
        Some(c) => {
            if let Some(x) = c.mint { if !m.contains(&x) && m.is_empty() { m.push(x); } }
            (c.kind, m, c.a, c.b)
        }
        None => (if keys.contains(&*PUMP) { "cpi".into() } else { "none".into() }, m, 0, 0),
    }
}

struct Create { mint: Pk, how: &'static str, dev: u64, quote: Option<Pk>, uri: String }
fn create_of(tx: &Tx) -> Option<Create> {
    if tx.is_vote { return None; }
    for ix in &tx.ixs {
        if tx.keys.get(ix.program as usize) != Some(&*PUMP) || ix.data.len() < 8 { continue; }
        let how = if ix.data[..8] == snipe::CREATE_V2_DISC { "v2" } else if ix.data[..8] == snipe::CREATE_DISC { "v1" } else { continue };
        let mint = ix.accounts.first().and_then(|i| key_at(tx, *i as usize))?;
        return Some(Create { mint, how, dev: snipe::dev_buy_effective(tx, &mint), quote: snipe::create_quote_mint(tx), uri: snipe::launch_uri(tx).unwrap_or_default() });
    }
    // creates made through another program: the mint signs, so it is a static key right after the payer
    let auth = |k: &Pk| *k == *MINT_AUTH;
    if tx.num_signers < 2 || !(tx.keys.iter().any(auth) || tx.loaded.as_ref().is_some_and(|(w, r)| w.iter().chain(r).any(auth))) { return None; }
    let keys = all_keys(tx);
    let signers = &tx.keys[1..(tx.num_signers as usize).min(tx.keys.len())];
    let mint = signers.iter().find(|k| keys.contains(&curve_of(k))).or(signers.first())?;
    Some(Create { mint: *mint, how: "cpi", dev: 0, quote: None, uri: snipe::launch_uri(tx).unwrap_or_default() })
}

/// a launch on LaunchLab (Raydium): its base mint is account 6 of the initialize call and signs. (mint, first 8 data bytes)
fn launchlab_of(tx: &Tx) -> Option<(Pk, String)> {
    let signer = |i: u8| i > 0 && (i as usize) < tx.num_signers as usize;
    tx.ixs.iter().find_map(|ix| {
        if tx.keys.get(ix.program as usize) != Some(&*LAUNCHLAB) || ix.data.len() < 8 { return None; }
        let i = *ix.accounts.get(6)?;
        signer(i).then(|| (tx.keys[i as usize], ix.data[..8].iter().map(|b| format!("{b:02x}")).collect()))
    })
}

struct Extend { table: Pk, authority: Pk, addrs: Vec<Pk> }
fn extends_of(tx: &Tx) -> Vec<Extend> {
    tx.ixs.iter().filter_map(|ix| {
        if tx.keys.get(ix.program as usize) != Some(&*ALT) || ix.data.get(..4)? != [2, 0, 0, 0] { return None; }
        let n = u64::from_le_bytes(ix.data.get(4..12)?.try_into().ok()?) as usize;
        let raw = ix.data.get(12..12usize.checked_add(n.checked_mul(32)?)?)?;
        Some(Extend { table: key_at(tx, *ix.accounts.first()? as usize)?, authority: key_at(tx, *ix.accounts.get(1)? as usize)?,
            addrs: raw.chunks_exact(32).map(|c| c.try_into().unwrap()).collect() })
    }).collect()
}
/// addresses of a table whose pump curve address is in it as well
fn table_hits(addrs: &[Pk]) -> Vec<Pk> {
    let set: HashSet<&Pk> = addrs.iter().collect();
    addrs.iter().filter(|a| set.contains(&curve_of(a))).copied().collect()
}

/// lamports of network fee as far as the transaction itself tells (signatures + priority)
fn fee_of(tx: &Tx) -> Option<u64> {
    let sigs = 5000 * tx.num_signers as u64;
    if tx.v1 { return Some(sigs + tx.cu_price_micro.unwrap_or(0)); }
    match (tx.cu_price_micro, tx.cu_limit) { (None, _) => Some(sigs), (Some(p), Some(l)) => Some(sigs + (p as u128 * l as u128).div_ceil(1_000_000) as u64), _ => None }
}
fn ver(tx: &Tx) -> &'static str { if tx.v1 { "1" } else if tx.lookups.is_empty() { "L" } else { "0" } }
fn sig8(s: &[u8; 64]) -> u64 { u64::from_be_bytes(s[..8].try_into().unwrap()) }
fn opt<T: std::fmt::Display>(v: Option<T>) -> String { v.map(|x| x.to_string()).unwrap_or_else(|| "-".into()) }
fn clean(s: &str) -> String { s.chars().filter(|c| !c.is_control()).take(120).collect() }

// ---------------------------------------------------------------- shared state

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Route { Watch = 0, Table = 1, Other = 2 }
impl Route { fn s(self) -> &'static str { match self { Route::Watch => "watch", Route::Table => "table", Route::Other => "other" } } }
#[derive(Clone)]
struct Sight { t: u64, slot: u64, idx: Option<u32>, feed: String, payer: Pk }
/// one feed's own view of a mint: the first buy by any wallet, how many, and whether this feed has shown the create yet
struct Any { feed: String, s: Sight, kind: String, sig: String, n: u32, wallets: FxHashSet<Pk>, last_t: u64 }
#[derive(Default)]
struct MintSt {
    any: Vec<Any>, cre: Vec<String>,
    first: [Option<Sight>; 3], tries: FxHashSet<u64>, wallets: FxHashSet<Pk>, last_t: u64, last_slot: u64, created: Option<u64>, warned: bool, closed: bool }
#[derive(Default)]
struct State {
    m: FxHashMap<Pk, MintSt>,
    /// mints with a create or an executed trade seen: they exist, so a try on them is no warning
    known: FxHashSet<Pk>,
    tables: FxHashMap<Pk, (Vec<Pk>, u64)>,
    last_prune: u64,
}

/// what an executed feed adds: did it succeed, the fee paid, its log lines
struct Exec<'a> { ok: bool, fee: u64, logs: &'a [String] }
struct Ctx { out: mpsc::SyncSender<String>, st: Mutex<State>, watch: HashSet<Pk> }
struct At<'a> { feed: &'a str, t: u64, slot: u64, idx: Option<u32>, eidx: Option<u32>, made: u64 }

impl Ctx {
    fn put(&self, l: String) { if self.out.try_send(l).is_err() { DROPPED.fetch_add(1, Relaxed); } }

    fn sight(&self, r: Route, mint: &Pk, a: &At, payer: &Pk, sig: &[u8; 64]) {
        let mut g = self.st.lock().unwrap_or_else(|e| e.into_inner());
        let known = g.known.contains(mint);
        if known && r != Route::Table && !g.m.contains_key(mint) { return; }
        let e = g.m.entry(*mint).or_default();
        if e.created.is_some() { return; }
        e.last_t = e.last_t.max(a.t); e.last_slot = e.last_slot.max(a.slot);
        if r != Route::Table && e.tries.len() < 20_000 { e.tries.insert(sig8(sig)); if r == Route::Watch || e.wallets.len() < 200 { e.wallets.insert(*payer); } }
        let i = r as usize;
        // the same tx again on another feed fills in the block position the first feed did not give
        if let Some(f) = e.first[i].as_mut() { if f.idx.is_none() && f.slot == a.slot && f.payer == *payer && a.idx.is_some() { f.idx = a.idx; } return; }
        e.first[i] = Some(Sight { t: a.t, slot: a.slot, idx: a.idx, feed: a.feed.into(), payer: *payer });
        if r == Route::Other || known { return; }
        e.warned = true; e.closed = false;
        let old = e.first[2].as_ref().map(|o| a.t.saturating_sub(o.t) / 1_000_000);
        drop(g);
        self.put(format!("P\tSTART\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", r.s(), b58(mint), a.t, now_ns(), a.slot, opt(a.idx), a.feed, b58(payer), bs58::encode(sig).into_string(), opt(old)));
    }

    /// a buy by any wallet, kept per feed so that one feed's delay never looks like a warning
    fn any_buy(&self, mint: &Pk, a: &At, payer: &Pk, kind: &str, sig: &[u8; 64]) {
        let mut g = self.st.lock().unwrap_or_else(|e| e.into_inner());
        if g.known.contains(mint) && !g.m.contains_key(mint) { return; }
        let e = g.m.entry(*mint).or_default();
        if e.cre.iter().any(|f| f == a.feed) { return; }
        e.last_t = e.last_t.max(a.t);
        if let Some(x) = e.any.iter_mut().find(|x| x.feed == a.feed) { x.n += 1; x.last_t = a.t; if x.wallets.len() < 200 { x.wallets.insert(*payer); } return; }
        e.any.push(Any { feed: a.feed.into(), s: Sight { t: a.t, slot: a.slot, idx: a.idx, feed: a.feed.into(), payer: *payer }, kind: kind.into(), sig: bs58::encode(sig).into_string(), n: 1, wallets: [*payer].into_iter().collect(), last_t: a.t });
    }
    /// this feed shows the create: write what this same feed had shown before it
    fn any_created(&self, mint: &Pk, a: &At) {
        let l = {
            let mut g = self.st.lock().unwrap_or_else(|e| e.into_inner());
            let Some(e) = g.m.get_mut(mint) else { return };
            if e.cre.iter().any(|f| f == a.feed) { return; }
            e.cre.push(a.feed.into());
            e.any.iter().find(|x| x.feed == a.feed).map(|x| format!("O\tEND\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", x.feed, b58(mint), x.s.t, x.s.slot, opt(x.s.idx), b58(&x.s.payer), x.kind, x.sig, a.t, a.slot, opt(a.idx), x.n, x.wallets.len()))
        };
        if let Some(l) = l { self.put(l); }
    }

    #[allow(clippy::too_many_arguments)]
    fn created(&self, mint: &Pk, a: &At, how: &str, dev: u64, fee: Option<u64>, uri: &str) {
        let mut g = self.st.lock().unwrap_or_else(|e| e.into_inner());
        g.known.insert(*mint);
        let Some(e) = g.m.get_mut(mint) else { return };
        if e.created.is_some() { return; }
        e.created = Some(a.t); e.closed = true;
        let (n, w) = (e.tries.len(), e.wallets.len());
        let mut v = Vec::new();
        for r in [Route::Watch, Route::Table, Route::Other] {
            let Some(f) = &e.first[r as usize] else { continue };
            // another feed's delay must not look like a warning: 'other' only from an earlier slot or the same feed
            if r == Route::Other && !(f.slot < a.slot || f.feed == a.feed) { continue; }
            v.push(format!("P\tEND\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.3}\t{}\t{n}\t{w}\t{how}\t{dev}\t{}\t{}", r.s(), b58(mint), f.t, f.slot, opt(f.idx), f.feed, b58(&f.payer),
                a.t, a.slot, opt(a.idx), a.feed, (a.t as f64 - f.t as f64) / 1e6, a.slot as i64 - f.slot as i64, opt(fee), clean(uri)));
        }
        drop(g);
        for l in v { self.put(l); }
    }

    /// drop what is over; write P NONE for warned mints that never launched
    fn prune(&self, now: u64) {
        let mut g = self.st.lock().unwrap_or_else(|e| e.into_inner());
        if now < g.last_prune + 5_000_000_000 { return; }
        g.last_prune = now;
        let mut v = Vec::new();
        let State { m, known, .. } = &mut *g;
        m.retain(|k, e| {
            if let Some(c) = e.created { return now < c + 2 * TRADES_FOR_NS; }
            if !e.warned && now < e.last_t + ANY_AFTER_NS { return true; }
            if e.warned && now < e.last_t + NONE_AFTER_NS { return true; }
            if !known.contains(k) {
                for x in &e.any { v.push(format!("O\tNONE\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", x.feed, b58(k), x.s.t, x.s.slot, opt(x.s.idx), b58(&x.s.payer), x.kind, x.sig, x.last_t, x.n, x.wallets.len())); }
            }
            if !e.warned { return false; }
            for r in [Route::Watch, Route::Table] {
                if let Some(f) = &e.first[r as usize] {
                    v.push(format!("P\tNONE\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", r.s(), b58(k), f.t, f.slot, b58(&f.payer), e.tries.len(), e.last_t, e.last_slot));
                }
            }
            false
        });
        if g.tables.len() > 20_000 { let cut = now.saturating_sub(3_600_000_000_000); g.tables.retain(|_, t| t.1 > cut); }
        drop(g);
        for l in v { self.put(l); }
    }

    /// one decoded transaction from any feed. `exec`: executed feeds only
    fn tx(&self, a: &At, tx: &Tx, exec: Option<Exec>) {
        if tx.is_vote { return; }
        let Some(payer) = tx.fee_payer().copied() else { return };
        let ok = exec.as_ref().map(|e| e.ok);
        let sig = || bs58::encode(tx.sig).into_string();
        let create = create_of(tx);
        if let Some(c) = &create {
            let fee = exec.as_ref().map(|e| e.fee).or_else(|| fee_of(tx));
            self.put(format!("C\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", a.feed, a.t, a.slot, opt(a.idx), opt(a.eidx), sig(), b58(&payer), b58(&c.mint), c.how, c.dev, opt(fee), ver(tx),
                c.quote.map(|q| if q == snipe::UNRESOLVED_QUOTE { "?".into() } else { b58(&q)[..8].to_string() }).unwrap_or_else(|| "SOL".into()), a.made, opt(ok.map(|x| x as u8)), clean(&c.uri)));
            if ok != Some(false) { self.any_created(&c.mint, a); self.created(&c.mint, a, c.how, c.dev, fee, &c.uri); }
        }
        if let Some((mint, disc)) = launchlab_of(tx) {
            let j7 = tx.keys.contains(&*J7PROG);
            let fee = exec.as_ref().map(|e| e.fee).or_else(|| fee_of(tx));
            self.put(format!("L\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{disc}\t{}\t{}", a.feed, a.t, a.slot, opt(a.idx), sig(), b58(&payer), b58(&mint), j7 as u8, opt(fee), ver(tx)));
            self.created(&mint, a, if j7 { "launchlab-j7" } else { "launchlab" }, 0, fee, "");
        }
        for x in extends_of(tx) {
            if x.addrs.len() < 2 { continue; }
            let all = {
                let mut g = self.st.lock().unwrap_or_else(|e| e.into_inner());
                let e = g.tables.entry(x.table).or_insert_with(|| (Vec::new(), a.t));
                for k in &x.addrs { if e.0.len() < 256 && !e.0.contains(k) { e.0.push(*k); } }
                e.0.clone()
            };
            let hits = table_hits(&all);
            let j = |v: &[Pk]| if v.is_empty() { "-".to_string() } else { v.iter().map(b58).collect::<Vec<_>>().join(",") };
            for h in &hits { self.sight(Route::Table, h, a, &payer, &tx.sig); }
            self.put(format!("A\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", a.feed, a.t, a.slot, opt(a.idx), sig(), b58(&payer), b58(&x.table), b58(&x.authority), x.addrs.len(), j(&hits), opt(ok.map(|x| x as u8)), if exec.is_some() { "=".into() } else { j(&x.addrs) }));
        }
        let watched = self.watch.contains(&payer);
        if watched || create.is_none() {
            let (kind, mints, p, q) = named(tx);
            if create.is_none() && is_buyish(&kind) { for m in &mints { self.any_buy(m, a, &payer, &kind, &tx.sig); } }
            if watched {
                if create.is_none() && is_buyish(&kind) { for m in &mints { self.sight(Route::Watch, m, a, &payer, &tx.sig); } }
                let ms = if mints.is_empty() { "-".to_string() } else { mints.iter().map(b58).collect::<Vec<_>>().join(",") };
                self.put(format!("W\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{kind}\t{ms}\t{p}\t{q}\t{}\t{}\t{}", a.feed, a.t, a.slot, opt(a.idx), opt(a.eidx), sig(), b58(&payer), ver(tx), opt(ok.map(|x| x as u8)), a.made));
            } else if is_buyish(&kind) && exec.is_none() {
                for m in &mints { self.sight(Route::Other, m, a, &payer, &tx.sig); }
            }
        }
        if let Some(Exec { ok: true, logs, .. }) = exec {
            for e in arbx::dip::trade_events(logs) {
                let warned = {
                    let mut g = self.st.lock().unwrap_or_else(|e| e.into_inner());
                    let w = g.m.get(&e.mint).is_some_and(|x| x.warned && x.created.is_none_or(|c| a.t < c + TRADES_FOR_NS));
                    if !g.known.contains(&e.mint) { g.known.insert(e.mint); }
                    w
                };
                if warned { self.put(format!("T\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", a.t, a.slot, opt(a.idx), b58(&e.mint), e.buy as u8, e.sol, e.tok, e.vsol, e.vtok, b58(&e.user), sig())); }
            }
        }
    }
}

// ---------------------------------------------------------------- feeds (as src/bin/feed_race.rs)

#[derive(serde::Deserialize)]
struct Cfg { #[serde(default)] feed: Vec<FeedCfg> }
#[derive(serde::Deserialize, Clone)]
struct FeedCfg {
    name: String, kind: String,
    #[serde(default = "yes")] enabled: bool,
    url: Option<String>, token_env: Option<String>, token_header: Option<String>,
    #[serde(default)] account_include: Vec<String>,
}
fn yes() -> bool { true }

#[derive(Default)]
struct Health { msgs: AtomicU64, txs: AtomicU64, bad: AtomicU64, reconnects: AtomicU64, errors: AtomicU64, last_t: AtomicU64, max_gap: AtomicU64, gaps: AtomicU64 }
impl Health {
    fn msg(&self, feed: &str, t: u64, c: &Ctx) {
        self.msgs.fetch_add(1, Relaxed);
        let last = self.last_t.swap(t, Relaxed);
        if last > 0 && t > last {
            let g = (t - last) / 1_000_000;
            self.max_gap.fetch_max(g, Relaxed);
            if g > 1000 { self.gaps.fetch_add(1, Relaxed); c.put(format!("G\t{feed}\t{t}\t{g}")); }
        }
    }
}
fn stop(why: &str) { let mut w = STOP_WHY.lock().unwrap_or_else(|e| e.into_inner()); if w.is_empty() { *w = why.into(); } STOP.store(true, Relaxed); }

/// position count of one slot on an entries feed
#[derive(Default)]
struct SlotClk { ntx: u32, nent: u32, ticks: u32, t0: u64, t1: u64, done: bool }
struct Entries { slots: HashMap<u64, SlotClk>, first: u64 }

fn on_entries(f: &str, slot: u64, buf: &[u8], t: u64, es: &mut Entries, c: &Ctx, h: &Health) {
    if es.first == 0 { es.first = slot; }
    if !es.slots.contains_key(&slot) { c.put(format!("S\t{f}\t{t}\t{slot}")); }
    let Some((txs, ents, _)) = parse_entries_poh(buf) else { h.bad.fetch_add(1, Relaxed); return };
    // a slot joined midway has no true positions
    let known = slot > es.first;
    let k = es.slots.entry(slot).or_insert_with(|| SlotClk { t0: t, ..Default::default() });
    k.t1 = t;
    let (tx0, e0) = (k.ntx, k.nent);
    k.ntx += txs.len() as u32; k.nent += ents.len() as u32; k.ticks += ents.iter().filter(|e| e.1 == 0).count() as u32;
    h.txs.fetch_add(txs.len() as u64, Relaxed);
    let want = |k: &Pk| *k == *PUMP || *k == *MINT_AUTH || *k == *ALT || *k == *LAUNCHLAB || c.watch.contains(k);
    for (i, r) in txs.iter().enumerate() {
        if r.is_vote { continue; }
        let b = &buf[r.start..r.end];
        match scan(b, &want, &|_| false) { Some(s) if s.hit => {} Some(_) => continue, None => { h.bad.fetch_add(1, Relaxed); continue; } }
        let Some((tx, _)) = parse_wire(b) else { h.bad.fetch_add(1, Relaxed); continue };
        c.tx(&At { feed: f, t, slot, idx: known.then_some(tx0 + i as u32), eidx: known.then_some(e0 + r.entry), made: 0 }, &tx, None);
    }
    if es.slots.len() > 40 {
        let lo = slot.saturating_sub(16);
        for (s, k) in es.slots.iter_mut().filter(|(s, k)| **s < lo && !k.done) { k.done = true; c.put(format!("Z\t{f}\t{s}\t{}\t{}\t{}\t{}\t{}", k.ntx, k.nent, k.ticks, k.t0, k.t1)); }
        let old = slot.saturating_sub(1000);
        es.slots.retain(|s, _| *s >= old);
    }
}

fn token<T>(req: &mut tonic::Request<T>, tok: Option<&str>, header: Option<&str>) -> Result<()> {
    if let Some(tok) = tok {
        let key: tonic::metadata::MetadataKey<tonic::metadata::Ascii> = header.unwrap_or("x-token").parse().context("bad token header name")?;
        req.metadata_mut().insert(key, tok.parse().map_err(|_| anyhow::anyhow!("token is not a valid header value"))?);
    }
    Ok(())
}
const IDLE: Duration = Duration::from_secs(15);
async fn client(url: &str) -> Result<tonic::client::Grpc<tonic::transport::Channel>> {
    let mut g = tonic::client::Grpc::new(channel(url).await?).max_decoding_message_size(256 * 1024 * 1024);
    g.ready().await.context("service not ready")?;
    Ok(g)
}

async fn entries_once(f: &FeedCfg, url: &str, tok: Option<&str>, c: &Ctx, h: &Health) -> Result<()> {
    let mut g = client(url).await?;
    let mut req = tonic::Request::new(SubscribeEntriesRequest {});
    token(&mut req, tok, f.token_header.as_deref())?;
    let codec: ProstCodec<SubscribeEntriesRequest, JitoEntry> = ProstCodec::default();
    let mut st = g.server_streaming(req, http::uri::PathAndQuery::from_static("/shredstream.ShredstreamProxy/SubscribeEntries"), codec).await?.into_inner();
    let mut es = Entries { slots: HashMap::new(), first: 0 };
    loop {
        if STOP.load(Relaxed) { return Ok(()); }
        let m = match tokio::time::timeout(IDLE, st.message()).await { Ok(r) => r?, Err(_) => bail!("silent for {IDLE:?}") };
        let Some(m) = m else { bail!("stream ended") };
        let t = now_ns();
        h.msg(&f.name, t, c);
        on_entries(&f.name, m.slot, &m.entries, t, &mut es, c, h);
    }
}

/// bidi Yellowstone call: send `first`, ping every 10 s, hand each update to `on_msg`
async fn bidi<Req, Resp>(g: &mut tonic::client::Grpc<tonic::transport::Channel>, path: &'static str, first: Req, ping: Req, tok: Option<&str>, header: Option<&str>, mut on_msg: impl FnMut(Resp)) -> Result<()>
where Req: prost::Message + Clone + Default + Send + 'static, Resp: prost::Message + Default + Send + 'static {
    let (tx, rx) = tokio::sync::mpsc::channel::<Req>(16);
    tx.send(first).await.ok();
    let pinger = tokio::spawn(async move { loop { tokio::time::sleep(Duration::from_secs(10)).await; if tx.send(ping.clone()).await.is_err() { break; } } });
    let mut req = tonic::Request::new(tokio_stream::wrappers::ReceiverStream::new(rx));
    token(&mut req, tok, header)?;
    let codec: ProstCodec<Req, Resp> = ProstCodec::default();
    let res = async {
        let mut st = g.streaming(req, http::uri::PathAndQuery::from_static(path), codec).await?.into_inner();
        loop {
            if STOP.load(Relaxed) { return Ok(()); }
            let m = match tokio::time::timeout(IDLE, st.message()).await { Ok(r) => r?, Err(_) => bail!("silent for {IDLE:?}") };
            let Some(m) = m else { bail!("stream ended") };
            on_msg(m);
        }
    }.await;
    pinger.abort();
    res
}
/// what our own subscription asks for: pump (from the feed block) plus the lookup-table program, J7Tracker's program (its
/// launches on LaunchLab) and the watched wallets. This is what the whole-block feed gave before (erpc is dead from FRA)
fn include(f: &FeedCfg, c: &Ctx) -> Vec<String> {
    let mut v = if f.account_include.is_empty() { vec![b58(&PUMP)] } else { f.account_include.clone() };
    v.extend([b58(&ALT), b58(&J7PROG)]);
    v.extend(c.watch.iter().map(b58));
    v
}
/// a v1 transaction as Yellowstone sends it: its fee and limit sit in the message config
fn v1_config(tx: &mut Tx, pb: &PbTransaction) {
    if let Some(cf) = pb.message.as_ref().and_then(|m| m.config.as_ref()) { tx.v1 = true; tx.cu_price_micro = cf.priority_fee; tx.cu_limit = cf.compute_unit_limit; }
}
fn slot_filter() -> HashMap<String, FilterSlots> { HashMap::from([("s".to_string(), FilterSlots { filter_by_commitment: None, interslot_updates: Some(true) })]) }

async fn deshred_once(f: &FeedCfg, url: &str, tok: Option<&str>, c: &Ctx, h: &Health) -> Result<()> {
    let mut g = client(url).await?;
    let filter = FilterDeshredTx { vote: Some(false), account_include: include(f, c), ..Default::default() };
    let first = SubscribeDeshredRequest { deshred_transactions: HashMap::from([("bw".to_string(), filter)]), slots: slot_filter(), ..Default::default() };
    let ping = SubscribeDeshredRequest { ping: Some(Ping { id: 1 }), ..Default::default() };
    let mut last = 0u64;
    bidi(&mut g, "/geyser.Geyser/SubscribeDeshred", first, ping, tok, f.token_header.as_deref(), |m: SubscribeUpdateDeshred| {
        let t = now_ns();
        h.msg(&f.name, t, c);
        let made = m.created_at.as_ref().and_then(|x| x.ns()).unwrap_or(0);
        let Some(d) = m.deshred_transaction else { return };
        let Some(i) = d.transaction else { return };
        let Some(pb) = i.transaction.as_ref() else { return };
        if d.slot > last { last = d.slot; c.put(format!("S\t{}\t{t}\t{}", f.name, d.slot)); }
        let Some(mut tx) = tx_from_pb(&i.signature, i.is_vote, pb, &i.loaded_writable_addresses, &i.loaded_readonly_addresses) else { h.bad.fetch_add(1, Relaxed); return };
        v1_config(&mut tx, pb);
        h.txs.fetch_add(1, Relaxed);
        c.tx(&At { feed: &f.name, t, slot: d.slot, idx: None, eidx: None, made }, &tx, None);
    }).await
}

async fn ytx_once(f: &FeedCfg, url: &str, tok: Option<&str>, c: &Ctx, h: &Health) -> Result<()> {
    let mut g = client(url).await?;
    let filt = FilterTx { vote: Some(false), failed: None, account_include: include(f, c), ..Default::default() };
    let first = SubscribeRequest { transactions: HashMap::from([("bw".to_string(), filt)]), slots: slot_filter(), commitment: Some(0), ..Default::default() };
    let ping = SubscribeRequest { ping: Some(Ping { id: 1 }), ..Default::default() };
    bidi(&mut g, "/geyser.Geyser/Subscribe", first, ping, tok, f.token_header.as_deref(), |m: SubscribeUpdate| {
        let t = now_ns();
        h.msg(&f.name, t, c);
        let made = m.created_at.as_ref().and_then(|x| x.ns()).unwrap_or(0);
        let Some(u) = m.transaction else { return };
        let Some(i) = u.transaction else { return };
        let (Some(pb), Some(meta)) = (i.transaction.as_ref(), i.meta.as_ref()) else { return };
        let Some(mut tx) = tx_from_pb(&i.signature, i.is_vote, pb, &meta.loaded_writable_addresses, &meta.loaded_readonly_addresses) else { h.bad.fetch_add(1, Relaxed); return };
        v1_config(&mut tx, pb);
        h.txs.fetch_add(1, Relaxed);
        c.tx(&At { feed: &f.name, t, slot: u.slot, idx: Some(i.index as u32), eidx: None, made }, &tx, Some(Exec { ok: meta.err.is_none(), fee: meta.fee, logs: &meta.log_messages }));
    }).await
}

/// an answer that means we are one connection too many or not welcome: the whole program stops at once
fn is_limit_error(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase().replace("deadline exceeded", "").replace("deadlineexceeded", "");
    ["too many", "limit", "exhausted", "exceed", "kick", "already connected", "duplicate", "permission", "unauthenticated", "unauthorized", "forbidden", "403", "401", "429", "max connections", "quota"].iter().any(|w| m.contains(w))
}

async fn feed_loop(f: FeedCfg, tok: Option<String>, c: Arc<Ctx>, h: Arc<Health>) {
    let (mut backoff, mut recent) = (2u64, Vec::<u64>::new());
    while !STOP.load(Relaxed) {
        let t0 = now_ns();
        let url = f.url.clone().unwrap_or_default();
        let r = match f.kind.as_str() {
            "jito-entries" => entries_once(&f, &url, tok.as_deref(), &c, &h).await,
            "yellowstone-deshred" => deshred_once(&f, &url, tok.as_deref(), &c, &h).await,
            "yellowstone-tx" => ytx_once(&f, &url, tok.as_deref(), &c, &h).await,
            k => { stop(&format!("unknown feed kind {k}")); return }
        };
        if STOP.load(Relaxed) { return; }
        let now = now_ns();
        h.reconnects.fetch_add(1, Relaxed);
        h.last_t.store(0, Relaxed);
        if let Err(e) = r {
            h.errors.fetch_add(1, Relaxed);
            // tonic errors can echo the URL: words with "://", '?' or the host never reach a log
            let msg: String = format!("{e:#}").split_whitespace().filter(|w| !w.contains("://") && !w.contains('?') && !w.contains('=')).collect::<Vec<_>>().join(" ");
            let msg: String = msg.chars().take(160).collect();
            eprintln!("birth_watch: {}: {msg}", f.name);
            c.put(format!("H\t{}\t{now}\treconnect after_s={} err=\"{}\"", f.name, (now - t0) / 1_000_000_000, msg.replace('\t', " ")));
            if is_limit_error(&msg) { stop(&format!("{}: limit / refused: {msg}", f.name)); return; }
        }
        recent.retain(|x| now < x + 120_000_000_000); recent.push(now);
        if recent.len() >= 5 { stop(&format!("{}: 5 reconnects in 2 minutes", f.name)); return; }
        if now - t0 > 60_000_000_000 { backoff = 2; }
        tokio::time::sleep(Duration::from_secs(backoff)).await;
        backoff = (backoff * 2).min(20);
    }
}

// ---------------------------------------------------------------- output: rotated, gzipped, capped

fn dir_bytes(d: &str) -> u64 { std::fs::read_dir(d).map(|r| r.filter_map(|e| e.ok()?.metadata().ok()).map(|m| m.len()).sum()).unwrap_or(0) }
fn free_bytes(d: &str) -> u64 {
    let Ok(c) = std::ffi::CString::new(d) else { return 0 };
    // SAFETY: statvfs fills a zeroed struct for a valid path
    unsafe { let mut s: libc::statvfs = std::mem::zeroed(); if libc::statvfs(c.as_ptr(), &mut s) == 0 { s.f_bavail as u64 * s.f_frsize as u64 } else { 0 } }
}
fn writer(rx: mpsc::Receiver<String>, dir: String, cap: u64) -> Result<()> {
    let open = || -> Result<(String, std::io::BufWriter<std::fs::File>)> {
        let p = format!("{dir}/bw_{}.tsv", now_ns() / 1_000_000_000);
        Ok((p.clone(), std::io::BufWriter::with_capacity(1 << 18, std::fs::OpenOptions::new().append(true).create(true).open(p)?)))
    };
    let gzip = |p: &str| { let _ = std::process::Command::new("nice").args(["-n", "19", "gzip", "-f", p]).status(); };
    let (mut path, mut w) = open()?;
    let (mut n, mut born, mut flushed, mut checked) = (0u64, std::time::Instant::now(), std::time::Instant::now(), std::time::Instant::now());
    let mut kids = Vec::new();
    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(l) => { w.write_all(l.as_bytes())?; w.write_all(b"\n")?; n += l.len() as u64 + 1; }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => { w.flush()?; drop(w); gzip(&path); for k in kids { let _: std::thread::Result<()> = std::thread::JoinHandle::join(k); } return Ok(()); }
        }
        if flushed.elapsed() > Duration::from_secs(1) { w.flush()?; flushed = std::time::Instant::now(); }
        if born.elapsed() > Duration::from_secs(1800) || n > 300_000_000 {
            w.flush()?;
            let done = std::mem::replace(&mut path, String::new());
            let (p2, w2) = open()?; path = p2; w = w2; n = 0; born = std::time::Instant::now();
            kids.push(std::thread::spawn(move || { let _ = std::process::Command::new("nice").args(["-n", "19", "gzip", "-f", &done]).status(); }));
        }
        if checked.elapsed() > Duration::from_secs(20) {
            checked = std::time::Instant::now();
            let (b, f) = (dir_bytes(&dir), free_bytes(&dir));
            if b > cap { stop(&format!("output cap reached: {b} bytes")); }
            if f < 6_000_000_000 { stop(&format!("disk nearly full: {f} bytes free")); }
        }
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let arg = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1).cloned());
    let cfg: Cfg = {
        let p = arg("--config").context("--config FILE (its [[feed]] blocks are used)")?;
        // only the [[feed]] blocks: everything else in that file is ignored
        toml::from_str(&std::fs::read_to_string(&p).with_context(|| format!("read {p}"))?).map_err(|_| anyhow::anyhow!("config does not parse"))?
    };
    let dir = arg("--out-dir").context("--out-dir DIR required")?;
    let minutes: u64 = arg("--minutes").context("--minutes N required")?.parse()?;
    let cap: u64 = arg("--cap-mb").and_then(|v| v.parse().ok()).unwrap_or(2000) * 1_000_000;
    let only: Vec<String> = arg("--feeds").context("--feeds a,b,c required")?.split(',').map(|x| x.to_string()).collect();
    let feeds: Vec<FeedCfg> = cfg.feed.into_iter().filter(|f| f.enabled && only.contains(&f.name)).collect();
    if feeds.len() != only.len() { bail!("asked for {} feeds, {} enabled in the config", only.len(), feeds.len()); }
    // the tokens these feeds name, and nothing else, from the env file in place
    let need: HashSet<String> = feeds.iter().filter_map(|f| f.token_env.clone()).collect();
    let mut env: HashMap<String, String> = HashMap::new();
    if let Some(p) = arg("--env-file") {
        for kv in dotenvy::from_path_iter(&p).map_err(|_| anyhow::anyhow!("env file not readable"))? { if let Ok((k, v)) = kv { if need.contains(&k) { env.insert(k, v); } } }
    }
    for k in &need { if !env.contains_key(k) { bail!("token {k} not in the env file"); } }
    // everything that needs root is read: give root up
    if let Some(u) = arg("--drop-uid").and_then(|v| v.parse::<u32>().ok()) {
        // SAFETY: plain credential calls before any thread is started
        unsafe { if libc::setgroups(0, std::ptr::null()) != 0 || libc::setgid(u) != 0 || libc::setuid(u) != 0 { bail!("could not drop to uid {u}"); } }
    }
    std::fs::create_dir_all(&dir)?;
    let mut watch: HashSet<Pk> = WATCH.iter().map(|w| pk(w)).collect();
    if let Some(x) = arg("--watch") { watch.extend(x.split(',').map(pk)); }
    let (out, rx) = mpsc::sync_channel::<String>(1 << 18);
    let wr = { let d = dir.clone(); std::thread::spawn(move || writer(rx, d, cap)) };
    let ctx = Arc::new(Ctx { out, st: Mutex::new(State::default()), watch });
    eprintln!("birth_watch: WATCH ONLY, {} feeds, {} wallets, {minutes} minutes", feeds.len(), ctx.watch.len());
    ctx.put(format!("H\tall\t{}\tstart feeds={} wallets={} minutes={minutes}", now_ns(), only.join(","), ctx.watch.len()));
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(3).enable_all().build()?;
    let mut hs = Vec::new();
    for f in feeds {
        let h = Arc::new(Health::default());
        hs.push((f.name.clone(), h.clone()));
        let tok = f.token_env.as_ref().and_then(|k| env.get(k).cloned());
        rt.spawn(feed_loop(f, tok, ctx.clone(), h));
    }
    drop(env);
    let end = std::time::Instant::now() + Duration::from_secs(minutes * 60);
    rt.block_on(async {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
        let mut tick = 0u64;
        loop {
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                _ = tokio::signal::ctrl_c() => { stop("SIGINT"); }
                _ = async { if let Some(s) = term.as_mut() { s.recv().await; } else { std::future::pending::<()>().await } } => { stop("SIGTERM"); }
            }
            tick += 1;
            let t = now_ns();
            ctx.prune(t);
            if std::time::Instant::now() >= end { stop("time limit"); }
            let over = STOP.load(Relaxed);
            if tick % 30 == 0 || over {
                let (nm, nk, nt) = { let g = ctx.st.lock().unwrap_or_else(|e| e.into_inner()); (g.m.len(), g.known.len(), g.tables.len()) };
                let rss = std::fs::read_to_string("/proc/self/statm").ok().and_then(|s| s.split(' ').nth(1)?.parse::<u64>().ok()).unwrap_or(0) * 4 / 1024;
                for (n, h) in &hs {
                    let last = h.last_t.load(Relaxed);
                    let l = format!("H\t{n}\t{t}\tmsgs={} txs={} bad={} reconnects={} errors={} gaps={} max_gap_ms={} age_ms={} dropped={} mints={nm} known={nk} tables={nt} rss_mb={rss}", h.msgs.load(Relaxed), h.txs.load(Relaxed),
                        h.bad.load(Relaxed), h.reconnects.load(Relaxed), h.errors.load(Relaxed), h.gaps.load(Relaxed), h.max_gap.swap(0, Relaxed), if last > 0 { (t.saturating_sub(last) / 1_000_000) as i64 } else { -1 }, DROPPED.load(Relaxed));
                    if tick % 300 == 0 || over { eprintln!("{l}"); }
                    ctx.put(l);
                }
            }
            if over { break; }
        }
    });
    let why = STOP_WHY.lock().unwrap_or_else(|e| e.into_inner()).clone();
    ctx.put(format!("H\tall\t{}\tstop {why}", now_ns()));
    eprintln!("birth_watch: stop: {why}");
    rt.shutdown_timeout(Duration::from_secs(3));
    drop(ctx);
    for _ in 0..600 { if wr.is_finished() { break; } std::thread::sleep(Duration::from_millis(100)); }
    if wr.is_finished() { if let Ok(Err(e)) = wr.join() { eprintln!("birth_watch: writer: {e:#}"); } }
    eprintln!("birth_watch: done");
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    /// a real transaction fetched from the chain (testdata/birth_watch/<name>.json), parsed from its wire bytes
    fn real(name: &str) -> (Tx, Vec<u8>, String) {
        let p = format!("{}/testdata/birth_watch/{name}.json", env!("CARGO_MANIFEST_DIR"));
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
        let raw = base64::engine::general_purpose::STANDARD.decode(v["b64"].as_str().unwrap()).unwrap();
        let (tx, used) = parse_wire(&raw).unwrap();
        assert_eq!(used, raw.len(), "{name}: all bytes used");
        assert_eq!(bs58::encode(tx.sig).into_string(), v["sig"].as_str().unwrap(), "{name}: signature");
        (tx, raw, v["ver"].to_string())
    }
    fn ctx() -> (Ctx, mpsc::Receiver<String>) {
        let (out, rx) = mpsc::sync_channel(10_000);
        (Ctx { out, st: Mutex::new(State::default()), watch: WATCH.iter().map(|w| pk(w)).collect() }, rx)
    }
    fn at(feed: &str, t: u64, slot: u64) -> At<'_> { At { feed, t, slot, idx: Some(7), eidx: Some(3), made: 0 } }
    /// a one-entry block message holding these transactions
    fn message(txs: &[&[u8]]) -> Vec<u8> {
        let mut b = 1u64.to_le_bytes().to_vec();
        b.extend(5u64.to_le_bytes()); b.extend([0u8; 32]); b.extend((txs.len() as u64).to_le_bytes());
        for t in txs { b.extend_from_slice(t); }
        b
    }

    #[test]
    fn mint_of_every_watched_wallets_try() {
        for (f, kind, payer, mint) in [
            ("k6_legacy", "buyv3in", "6Kj5", "612BTHMieAtecvZ1652p8Duk85HGAWDuyhBaaWU4pump"),
            ("k6_v1", "buyv3in", "6Kj5", "HxLGsBcg8LxXY3Czuq72eLifqkbokuHtUEVo6nXjpump"),
            ("w7VJZ_false", "buyv3in", "7VJZ", "GMsy3rmNzbJ6r5R8FXcB7TikbMj2zg8BMUfL5HDapump"),
            ("7VJZ_ok", "buyv3in", "7VJZ", "29HVT6andBeoPPdmfdzn2dCUotUiXqgjxUd9GDwmpump"),
            ("CSJV_ok", "buyv3in", "CSJV", "HXjxiKMG"),
            ("7u3g_ok", "buyv3in", "7u3g", "BnnQpMJx"),
            ("6p9Y_ok", "buyv3in", "6p9Y", "4kX2d2tawoSQnopHbFuuyV1uxvXWiXGpC4cAzd7eBiRP"),
            // a guard program that calls pump itself: no top-level pump call, two different account orders
            ("4wap_ok", "cpi", "4wap", "7HNhGysvBKsVHaR3eKJQ3fhiPPXSMFUhjuTudBwipump"),
            ("4wap_fail", "cpi", "4wap", "3DtPG1vrNQhwvTxrUhWathzW5oFrLy3oDrxfxsXYpump"),
            ("CSJV_fail2", "cpi", "CSJV", "FSjUh8Aj"),
        ] {
            let (tx, _, _) = real(f);
            let (k, m, a, _) = named(&tx);
            assert_eq!(k, kind, "{f}");
            assert!(b58(tx.fee_payer().unwrap()).starts_with(payer), "{f}: payer");
            assert_eq!(m.len(), 1, "{f}: {:?}", m.iter().map(b58).collect::<Vec<_>>());
            assert!(b58(&m[0]).starts_with(mint), "{f}: {}", b58(&m[0]));
            if let Some(c) = pump_call(&tx) { assert_eq!(c.mint, Some(m[0]), "{f}: account 1 of the pump buy agrees"); assert!(a > 0); }
        }
        // his known size: 1.25 SOL in
        assert_eq!(named(&real("k6_legacy").0).2, 1_250_000_000);
    }

    #[test]
    fn creates_v1_wire_and_router_and_launchlab() {
        let (tx, _, v) = real("j7_create");
        assert_eq!(v, "1"); assert!(tx.v1);
        let c = create_of(&tx).unwrap();
        assert_eq!((b58(&c.mint).as_str(), c.how, c.quote), ("8dfzY6od8DKyfnXXL69t7q2CKgp9aPUudwDXXFMQpump", "v2", None));
        assert_eq!(c.uri, "https://j7m.io/metadata/7ca64157c1ed4367.json");
        assert_eq!(fee_of(&tx), Some(110_000));
        assert!(c.dev > 0);
        let (tx, _, _) = real("router_create");
        let c = create_of(&tx).unwrap();
        assert_eq!((b58(&c.mint).as_str(), c.how), ("jKmjiuq8YmXeufDF5KBW8QvHHLxXX8fJZU3i8gzpump", "cpi"));
        assert_eq!(fee_of(&tx), Some(15_000));
        let (tx, _, _) = real("launchlab");
        assert!(create_of(&tx).is_none());
        assert_eq!(b58(&launchlab_of(&tx).unwrap().0), "4QrjoPDL2pCH1vo5CJqtsto5bMDdaf2Vv39yqi8MHB6X");
        for f in ["k6_legacy", "7VJZ_ok", "4wap_ok", "ext_b"] { let t = real(f).0; assert!(create_of(&t).is_none() && launchlab_of(&t).is_none(), "{f}"); }
    }

    #[test]
    fn lookup_tables_that_name_a_mint() {
        for (f, n, mint, table) in [("ext_vortex", 28, "7e77n1R11hVTWhQjU3cCim8EWk9q2MhpsBpHntoLpump", "8mnmJHUc"), ("ext_b", 25, "5ax5qwZbhNnsfvR2HgaULJWssXjxUddfQitWy1tDpump", "79ryBYKL"),
            ("ext_fl1", 25, "DBKEyt3BpXbJ5fU1sMTPsewk9ijD3FxiQs61hsZyupup", "6ewjmY8D")] {
            let x = extends_of(&real(f).0);
            assert_eq!((x.len(), x[0].addrs.len()), (1, n), "{f}");
            assert!(b58(&x[0].table).starts_with(table));
            assert_eq!(table_hits(&x[0].addrs).iter().map(b58).collect::<Vec<_>>(), vec![mint.to_string()], "{f}");
        }
        assert!(extends_of(&real("j7_create").0).is_empty());
    }

    /// the whole path from a block message: a try, then the create of the same mint, gives one paper line with the lead
    #[test]
    fn paper_line_from_block_messages() {
        let (c, rx) = ctx();
        let h = Health::default();
        let mut es = Entries { slots: HashMap::new(), first: 0 };
        // real J7Tracker create (v1) and a real try whose mint we swap for the create's mint and curve
        let (create, create_raw, _) = real("j7_create");
        let mint = create_of(&create).unwrap().mint;
        let (mut try_tx, _, _) = real("k6_legacy");
        let old = named(&try_tx).1[0]; let oldc = curve_of(&old);
        for k in try_tx.keys.iter_mut() { if *k == old { *k = mint } else if *k == oldc { *k = curve_of(&mint) } }
        let try_raw = arbx::tx::to_wire(&try_tx).unwrap();
        let other = real("ext_b").1;
        on_entries("erpc", 99, &message(&[&other]), 1, &mut es, &c, &h); // the slot we join in: no positions
        on_entries("erpc", 100, &message(&[&other]), 1_000_000_000, &mut es, &c, &h);
        on_entries("erpc", 100, &message(&[&other, &try_raw]), 1_010_000_000, &mut es, &c, &h);
        on_entries("erpc", 102, &message(&[&create_raw]), 1_450_000_000, &mut es, &c, &h);
        assert_eq!(h.bad.load(Relaxed), 0);
        let l: Vec<String> = rx.try_iter().collect();
        let p: Vec<&String> = l.iter().filter(|x| x.starts_with("P\t") && x.contains("\twatch\t")).collect();
        assert_eq!(p.len(), 2, "{l:#?}");
        let s: Vec<&str> = p[0].split('\t').collect();
        assert_eq!((s[1], s[3], s[6], s[7], s[8]), ("START", b58(&mint).as_str(), "100", "2", "erpc"));
        let e: Vec<&str> = p[1].split('\t').collect();
        assert_eq!((e[1], e[3], e[5], e[6], e[10], e[11], e[13], e[14], e[15], e[17]), ("END", b58(&mint).as_str(), "100", "2", "102", "0", "440.000", "2", "1", "v2"));
        // a try after the create is no warning
        on_entries("erpc", 103, &message(&[&try_raw]), 1_600_000_000, &mut es, &c, &h);
        assert!(!rx.try_iter().any(|x| x.starts_with("P\t")));
    }

    #[test]
    fn table_warning_then_nothing_and_known_mints() {
        let (c, rx) = ctx();
        c.tx(&at("erpc", 1_000_000_000, 10), &real("ext_vortex").0, None);
        let l: Vec<String> = rx.try_iter().collect();
        assert!(l.iter().any(|x| x.starts_with("P\tSTART\ttable\t7e77n1R1")), "{l:#?}");
        assert!(l.iter().any(|x| x.starts_with("A\terpc") && x.contains("\t28\t7e77n1R1")));
        c.prune(1_000_000_000 + NONE_AFTER_NS + 1);
        assert!(rx.try_iter().any(|x| x.starts_with("P\tNONE\ttable\t7e77n1R1")));
        // a watched wallet buying a mint that already trades is logged, but is no warning
        let (tx, _, _) = real("7VJZ_ok");
        c.st.lock().unwrap().known.insert(named(&tx).1[0]);
        c.tx(&at("kaldera", 2_000_000_000, 11), &tx, None);
        let l: Vec<String> = rx.try_iter().collect();
        assert_eq!(l.len(), 1); assert!(l[0].starts_with("W\tkaldera"));
    }

    /// any wallet: only what the same feed showed before the same feed's create counts
    #[test]
    fn any_wallet_first_buy_is_judged_per_feed() {
        let (c, rx) = ctx();
        let (create, _, _) = real("j7_create");
        let mint = create_of(&create).unwrap().mint;
        let (mut t, _, _) = real("k6_legacy");
        let old = named(&t).1[0]; let oldc = curve_of(&old);
        for k in t.keys.iter_mut() { if *k == old { *k = mint } else if *k == oldc { *k = curve_of(&mint) } }
        t.keys[0] = [9; 32]; // a wallet nobody watches
        let fail = |t: &Tx, a: &At| c.tx(a, t, Some(Exec { ok: false, fee: 5000, logs: &[] }));
        c.tx(&at("turbo", 1_000, 50), &t, None);
        c.tx(&at("turbo", 2_000, 50), &t, None);
        c.tx(&at("kaldera", 3_000, 51), &create, None);            // kaldera shows the create first ..
        c.tx(&at("kaldera", 4_000, 51), &t, None);                 // .. and the buy after it: no warning there
        fail(&t, &at("exec", 4_500, 51));                          // the executed feed still had the buy before its own create
        c.tx(&at("exec", 5_000, 51), &create, Some(Exec { ok: true, fee: 5000, logs: &[] }));
        c.tx(&at("turbo", 6_000, 51), &create, None);
        let l: Vec<String> = rx.try_iter().filter(|x| x.starts_with("O\t")).collect();
        assert_eq!(l.len(), 2, "{l:#?}");
        assert!(l[0].starts_with(&format!("O\tEND\texec\t{}\t4500\t51\t7\t", b58(&mint))));
        assert!(l[1].starts_with(&format!("O\tEND\tturbo\t{}\t1000\t50\t7\t", b58(&mint))) && l[1].ends_with("\t6000\t51\t7\t2\t1"), "{l:#?}");
        // a mint that never launches
        let (t2, _, _) = real("k6_legacy");
        c.tx(&at("turbo", 1_000_000_000, 60), &t2, None);
        c.prune(1_000_000_000 + NONE_AFTER_NS + ANY_AFTER_NS);
        assert!(rx.try_iter().any(|x| x.starts_with("O\tNONE\tturbo\t")));
    }

    #[test]
    fn limit_errors_stop_us() {
        assert!(is_limit_error("status: ResourceExhausted, message: \"too many connections\""));
        assert!(is_limit_error("Unauthenticated"));
        assert!(!is_limit_error("stream ended"));
        assert!(!is_limit_error("silent for 15s"));
        assert!(!is_limit_error("h2 protocol error: error reading a body from connection"));
    }
}
