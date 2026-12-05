//! `--replay <tape files>`: recorded DBC transactions (the recorder's `txs_<bucket>.jsonl.gz`, lines `{sig, slot, bt, err, tx}`
//! with `tx` = the RPC's getTransaction answer) pushed through the same decode -> decision -> plan -> tracking path as live,
//! writing the same journal. Everything except the network is exercised.
//!
//! Receive times are SYNTHETIC (the tape has none): a slot starts at `t0 + (slot - slot0) * slot_len`, with `slot_len` measured
//! from the tape's own block times; a transaction with block index i arrives on the unexecuted feed "replay-deshred" at
//! `start + min(i, 1999) / 2000 * 0.9 * slot_len` and on the executed feed "replay-ytx" `exec_lag_ms` later. Every slot of the
//! range gets a first and a last arrival (start, start + 0.95 slot), as an entries feed would give. Config fetches are answered
//! from `--replay-configs` after `fetch_ms`, and a config created on the tape exists only from its creation's executed arrival.
use crate::core::{CfgAnswer, Core, Exec, Fetcher, Msg, TxMsg};
use crate::ix;
use anyhow::{bail, Context, Result};
use arbx::tx::{Ix, Lookup, Pk, Tx};
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::rc::Rc;

pub struct ReplayOpts { pub files: Vec<String>, pub exec_lag_ms: u64, pub fetch_ms: u64, pub ladder: Vec<u64>, pub resolve_alts: bool }

#[derive(Default)]
pub struct SimState { pub reqs: Vec<(Pk, &'static str, u64)> }
pub struct SimFetcher(pub Rc<RefCell<SimState>>);
impl Fetcher for SimFetcher {
    fn config(&mut self, key: Pk, why: &'static str, t_req: u64) { self.0.borrow_mut().reqs.push((key, why, t_req)); }
    fn leaders(&mut self, _slot: u64) {}
}

fn pk_of(s: &str) -> Option<Pk> { bs58::decode(s).into_vec().ok()?.try_into().ok() }
fn bytes_of(v: &Value) -> Option<Vec<u8>> { v.as_array()?.iter().map(|x| x.as_u64().map(|b| b as u8)).collect() }

/// One tape transaction as the feeds would deliver it: the transaction, what the executed feed adds, its block index
pub fn convert(t: &Value, resolve_alts: bool) -> Option<(Tx, Exec)> {
    let msg = &t["transaction"]["message"];
    let meta = &t["meta"];
    let mut tx = Tx::default();
    let sig = bs58::decode(t["transaction"]["signatures"][0].as_str()?).into_vec().ok()?;
    tx.sig.copy_from_slice(sig.get(..64)?);
    let h = &msg["header"];
    tx.num_signers = h["numRequiredSignatures"].as_u64()? as u8;
    tx.num_ro_signed = h["numReadonlySignedAccounts"].as_u64()? as u8;
    tx.num_ro_unsigned = h["numReadonlyUnsignedAccounts"].as_u64()? as u8;
    tx.keys = msg["accountKeys"].as_array()?.iter().map(|k| pk_of(k.as_str()?)).collect::<Option<_>>()?;
    let ix_of = |i: &Value| -> Option<Ix> {
        let data = match i["data"].as_str() { Some("") | None => Vec::new(), Some(s) => bs58::decode(s).into_vec().ok()? };
        Some(Ix { program: i["programIdIndex"].as_u64()? as u8, accounts: bytes_of(&i["accounts"])?, data })
    };
    tx.ixs = msg["instructions"].as_array()?.iter().map(ix_of).collect::<Option<_>>()?;
    if let Some(l) = msg["addressTableLookups"].as_array() {
        tx.lookups = l.iter().map(|x| Some(Lookup { table: pk_of(x["accountKey"].as_str()?)?, writable: bytes_of(&x["writableIndexes"])?, readonly: bytes_of(&x["readonlyIndexes"])? })).collect::<Option<_>>()?;
    }
    let la = &meta["loadedAddresses"];
    let list = |v: &Value| -> Option<Vec<Pk>> { v.as_array().map(|a| a.iter().filter_map(|k| pk_of(k.as_str()?)).collect()) };
    let (lw, lr) = (list(&la["writable"]).unwrap_or_default(), list(&la["readonly"]).unwrap_or_default());
    if resolve_alts && (!lw.is_empty() || !lr.is_empty()) { tx.loaded = Some((lw, lr)); }
    let mut tx = arbx::tx::finish(tx)?;
    let tc = &msg["transactionConfig"];
    if tc.is_object() {
        tx.v1 = true;
        if let Some(l) = tc["computeUnitLimit"].as_u64() { tx.cu_limit = Some(l as u32); }
        if let Some(p) = tc["priorityFee"].as_u64() { tx.cu_price_micro = Some(p); }
    }
    let mut inner = Vec::new();
    for g in meta["innerInstructions"].as_array().into_iter().flatten() {
        let outer = g["index"].as_u64()? as u32;
        for i in g["instructions"].as_array().into_iter().flatten() {
            let x = ix_of(i)?;
            inner.push((outer, x.program, x.accounts, x.data, i["stackHeight"].as_u64().unwrap_or(2) as u32));
        }
    }
    let err = if meta["err"].is_null() { None } else { Some(meta["err"].to_string().chars().take(120).collect()) };
    let exec = Exec { index: t["transactionIndex"].as_u64().unwrap_or(0), ok: err.is_none(), fee: meta["fee"].as_u64().unwrap_or(0), err, cu: meta["computeUnitsConsumed"].as_u64(), inner };
    Some((tx, exec))
}

/// lines of a tape file (`.gz` through `gzip -dc`; plain `.jsonl` as is)
fn lines(path: &str) -> Result<Box<dyn Iterator<Item = std::io::Result<String>>>> {
    if path.ends_with(".gz") {
        let mut child = std::process::Command::new("gzip").arg("-dc").arg(path).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().context("gzip -dc")?;
        let out = child.stdout.take().context("gzip stdout")?;
        // the child is reaped when its pipe closes and the iterator is dropped
        std::thread::spawn(move || { let _ = child.wait(); });
        Ok(Box::new(BufReader::with_capacity(1 << 20, out).lines()))
    } else {
        Ok(Box::new(BufReader::with_capacity(1 << 20, std::fs::File::open(path).with_context(|| format!("open {path}"))?).lines()))
    }
}

/// (slot, block time) range of a file: (min slot, its bt, max slot, its bt), from the line prefixes
fn span(path: &str) -> Result<Option<(u64, u64, u64, u64)>> {
    let mut r: Option<(u64, u64, u64, u64)> = None;
    for l in lines(path)? {
        let l = l?;
        let Ok(v) = serde_json::from_str::<Value>(&l) else { continue };
        let (Some(s), Some(bt)) = (v["slot"].as_u64(), v["bt"].as_u64().or_else(|| v["tx"]["blockTime"].as_u64())) else { continue };
        r = Some(match r { None => (s, bt, s, bt), Some((a, ab, b, bb)) => (if s < a { s } else { a }, if s < a { bt } else { ab }, if s > b { s } else { b }, if s > b { bt } else { bb }) });
    }
    Ok(r)
}

enum SimEv { Tx(Box<TxMsg>), Seen(u16, u64), Cfg(CfgAnswer) }

pub struct ReplayStats { pub txs: u64, pub dup: u64, pub bad: u64, pub files: usize, pub slot_ns: f64, pub first_slot: u64, pub last_slot: u64 }

/// Run the replay over `opts.files` (processed in file-name order; files with the same name are one bucket)
pub fn run(core: &mut Core, sim: Rc<RefCell<SimState>>, configs: &FxHashMap<Pk, Vec<u8>>, opts: &ReplayOpts) -> Result<ReplayStats> {
    let mut files = opts.files.clone();
    let base = |p: &String| std::path::Path::new(p).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    files.sort_by_key(|p| (base(p), p.clone()));
    if files.is_empty() { bail!("--replay needs tape files"); }
    // the clock: slot length from the tape's own block times
    let (a, b) = (span(&files[0])?, span(files.last().unwrap())?);
    let (Some(a), Some(b)) = (a, b) else { bail!("no transactions with a slot and block time in the first / last file") };
    let (slot0, bt0, slot1, bt1) = (a.0, a.1, b.2.max(a.2), if b.2 >= a.2 { b.3 } else { a.3 });
    if slot1 <= slot0 { bail!("the tape spans no slots"); }
    let slot_ns = (bt1.saturating_sub(bt0)) as f64 * 1e9 / (slot1 - slot0) as f64;
    if !(50e6..2e9).contains(&slot_ns) { bail!("implausible slot length {:.1} ms from the tape's block times", slot_ns / 1e6); }
    let t_of = |slot: u64| -> u64 { (bt0 as f64 * 1e9 + (slot.saturating_sub(slot0)) as f64 * slot_ns) as u64 };
    core.set_now(t_of(slot0));
    core.started(serde_json::json!({ "replay_files": files.len(), "slot_ms_tape": slot_ns / 1e6, "exec_lag_ms": opts.exec_lag_ms, "fetch_ms": opts.fetch_ms }));
    let mut st = ReplayStats { txs: 0, dup: 0, bad: 0, files: files.len(), slot_ns, first_slot: slot0, last_slot: slot1 };
    let mut q: BTreeMap<(u64, u64), SimEv> = BTreeMap::new();
    let mut seq = 0u64;
    let mut seen: FxHashSet<u128> = FxHashSet::default();
    let mut born: FxHashMap<Pk, u64> = FxHashMap::default();
    let mut next_slot_seen = slot0;
    let exec_lag = opts.exec_lag_ms * 1_000_000;
    let mut i = 0;
    while i < files.len() {
        // one bucket: every file with this name
        let name = base(&files[i]);
        let mut batch: Vec<(u64, u64, Value)> = Vec::new();
        while i < files.len() && base(&files[i]) == name {
            for l in lines(&files[i])? {
                let l = l?;
                let Ok(mut v) = serde_json::from_str::<Value>(&l) else { st.bad += 1; continue };
                let tx = v["tx"].take();
                if tx.is_null() { st.bad += 1; continue; }
                let (Some(slot), idx) = (tx["slot"].as_u64().or_else(|| v["slot"].as_u64()), tx["transactionIndex"].as_u64().unwrap_or(0)) else { st.bad += 1; continue };
                batch.push((slot, idx, tx));
            }
            i += 1;
        }
        batch.sort_by_key(|x| (x.0, x.1));
        let mut hi = 0u64;
        for (slot, idx, t) in batch {
            let Some((tx, exec)) = convert(&t, opts.resolve_alts) else { st.bad += 1; continue };
            if !seen.insert(u128::from_le_bytes(tx.sig[..16].try_into().unwrap())) { st.dup += 1; continue; }
            st.txs += 1;
            hi = hi.max(slot);
            let t_rx = t_of(slot) + (idx.min(1999) as f64 / 2000.0 * 0.9 * slot_ns) as u64;
            // a config created by this transaction exists on the simulated RPC from its executed arrival
            if exec.ok {
                let mut note = |accs: Option<Vec<Pk>>, data: &[u8]| { if let Some(a) = accs { if let Some(ix::Item::CreateConfig(c)) = ix::decode_ix(&a, data) { born.entry(c.config).or_insert(t_rx + exec_lag); } } };
                for x in &tx.ixs { if ix::key_at(&tx, x.program) == Some(*ix::DBC) { note(x.accounts.iter().map(|a| ix::key_at(&tx, *a)).collect(), &x.data); } }
                for (_, p, accs, data, _) in &exec.inner { if ix::key_at(&tx, *p) == Some(*ix::DBC) { note(accs.iter().map(|a| ix::key_at(&tx, *a)).collect(), data); } }
            }
            let mut unexec = tx.clone();
            if !opts.resolve_alts { unexec.loaded = None; }
            q.insert((t_rx, seq), SimEv::Tx(Box::new(TxMsg { feed: 0, slot, t_rx, tx: unexec, exec: None }))); seq += 1;
            q.insert((t_rx + exec_lag, seq), SimEv::Tx(Box::new(TxMsg { feed: 1, slot, t_rx: t_rx + exec_lag, tx, exec: Some(exec) }))); seq += 1;
        }
        // every slot up to this bucket's last gets its first and last arrival
        while next_slot_seen <= hi {
            let s = next_slot_seen;
            q.insert((t_of(s), seq), SimEv::Seen(0, s)); seq += 1;
            q.insert((t_of(s) + (0.95 * slot_ns) as u64, seq), SimEv::Seen(0, s)); seq += 1;
            next_slot_seen += 1;
        }
        // play everything up to the end of this bucket's last slot (later arrivals wait for the next bucket), all of it at the end
        let until = if i >= files.len() { u64::MAX } else { t_of(hi + 1) };
        let mut ticks = 0u32;
        while let Some((&(t, _), _)) = q.iter().next() {
            if t > until { break; }
            let ((t, _), ev) = q.pop_first().unwrap();
            core.set_now(t);
            match ev {
                SimEv::Tx(m) => core.handle(Msg::Tx(m)),
                SimEv::Seen(f, s) => core.handle(Msg::Seen { feed: f, slot: s, t }),
                SimEv::Cfg(a) => core.handle(Msg::Config(a)),
            }
            // config requests the core just made: answered from the config file after the simulated delay, with the live ladder
            let reqs: Vec<_> = sim.borrow_mut().reqs.drain(..).collect();
            for (key, why, t_req) in reqs {
                let exists_from = born.get(&key).copied().unwrap_or(0);
                let data = configs.get(&key);
                let mut ans = None;
                for (n, off) in std::iter::once(&0u64).chain(opts.ladder.iter()).enumerate() {
                    let t_try = t_req + off * 1_000_000;
                    if data.is_some() && t_try >= exists_from { ans = Some((t_try + opts.fetch_ms * 1_000_000, n as u32 + 1)); break; }
                }
                let (t_done, attempts, d) = match ans { Some((t, n)) => (t, n, data.cloned()), None => (t_req + (opts.ladder.last().copied().unwrap_or(0) + opts.fetch_ms) * 1_000_000, opts.ladder.len() as u32 + 1, None) };
                q.insert((t_done.max(t), seq), SimEv::Cfg(CfgAnswer { key, why, t_req, t_done: t_done.max(t), attempts, data: d, err: None })); seq += 1;
            }
            ticks += 1;
            if ticks % 64 == 0 { core.tick(); }
        }
        core.tick();
    }
    core.set_now(core.now() + 10_000_000_000);
    core.tick();
    Ok(st)
}
