//! THE SECOND REVIEW'S FAULTS IN THE FINISHED PROGRAM (A to F): the same network and the same life as dress_faults.rs, with more switches in the network
//! (from the reviewer's own rehearsals, dress_review2.rs of his worktree). Every address in here is 127.0.0.1.
//!   LPBOT_BIN=.../release/lpbot LPBOT_DIR=/some/folder cargo test --test dress_second -- --ignored --nocapture --test-threads 1
//! (one after the other; b_the_entry_was_not_seen needs MISS=1, f_a_slow_disk_at_an_entry needs SLOW=1 and LPBOT_SHIM=slow.so from tests/slow.c)
#![allow(dead_code)]
mod common;
#[path = "common/market.rs"] mod market;
#[path = "../../../src/bin/lpbot/ix.rs"] mod ix;
use arbx::build::{self, Ix};
use arbx::feeds::grpc::{pool::synth, SubscribeUpdate};
use arbx::gd;
use arbx::pda::{ata, TOKEN_2022};
use arbx::tx::{b58, Pk};
use base64::Engine as _;
use common::*;
use market::*;
use prost::Message;
use serde_json::{json, Value};
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Net { dead1: bool, dead2: bool, seq: u8, seq_at: Option<Instant>, no_tx: bool, no_sale: bool, miss_entry: bool, seen_in: bool, m: Market, slot: u64, idx: u64, n: u32, feed: tokio::sync::broadcast::Sender<Vec<u8>>, left_at: Option<Instant>, exit_us: Vec<f64>, got: Vec<(String, bool)>, bh: [u8; 32], silent: bool, hist: Vec<Value>, asked: std::collections::BTreeMap<String, u32>, bhs: std::collections::HashMap<[u8; 32], u64>, stale: Option<(u64, [u8; 32])>, dead: u32, fork: Option<Instant>, forked: u32, want_fork: bool, stale2: bool, hide: bool, lose: bool, lost: u32, bht: std::collections::HashMap<[u8; 32], u64> }
impl Net {
    fn send(&mut self, sig: &[u8], signer: Pk, ok: bool, fee: u64, keys: &[Pk], evs: &[Vec<u8>]) {
        if self.silent { return; }
        if self.miss_entry && signer == self.m.me && ok && !self.seen_in { self.seen_in = true; println!("the stream loses our entry"); return; }
        let keys: Vec<Pk> = keys.iter().filter(|k| **k != *gd::PUMPSWAP).copied().collect(); // synth names the program itself
        let mut u = synth(self.slot, self.idx, signer, ok, None, fee, &keys, evs);
        u.transaction.as_mut().unwrap().signature = sig.to_vec();
        let mut b = SubscribeUpdate { transaction: Some(u), ..Default::default() }.encode_to_vec();
        let mut f = vec![0u8]; f.extend((b.len() as u32).to_be_bytes()); f.append(&mut b);
        let _ = self.feed.send(f);
    }
    fn run(&mut self, raw: &[u8]) -> Res {
        self.idx += 1;
        let b0 = self.m.sim.lam(&self.m.me);
        let r = self.m.sim.run(raw);
        let (t, _) = arbx::tx::parse_wire(raw).unwrap();
        if t.keys[0] == self.m.me { // as getTransaction tells it
            let (mut keys, me): (Vec<String>, _) = (t.keys.iter().map(b58).collect(), b58(&gd::PUMPSWAP));
            let pi = keys.iter().position(|k| *k == me).unwrap_or_else(|| { keys.push(me); keys.len() - 1 });
            let ins: Vec<Value> = r.evs.iter().map(|e| { let mut d = gd::EV_CPI.to_vec(); d.extend(e); json!({"programIdIndex": pi, "accounts": [], "data": bs58::encode(d).into_string()}) }).collect();
            self.hist.push(json!({"slot": self.slot, "blockTime": 1_797_000_000u64, "transaction": {"signatures": [bs58::encode(&raw[1..65]).into_string()], "message": {"accountKeys": keys}},
                "meta": {"err": r.err, "fee": r.fee, "innerInstructions": [{"index": 0, "instructions": ins}], "loadedAddresses": {"writable": [], "readonly": []}, "preBalances": [b0], "postBalances": [self.m.sim.lam(&self.m.me)]}}));
        }
        self.send(&raw[1..65], t.keys[0], r.err.is_none(), r.fee, &t.keys[1..], &r.evs);
        r
    }
    fn by(&mut self, who: u8, ixs: Vec<Ix>) { self.n += 1; let k = key(who); let mut v = vec![build::cu_limit_ix(400_000 + self.n)]; v.extend(ixs); let raw = build::sign(&build::compile_v0(pkof(&k), &v, [9; 32], &[], &[]).unwrap(), &k); let r = self.run(&raw); assert!(r.err.is_none(), "{:?} {:?}", r.err, r.logs); }
    fn norm(&mut self, sol: u64) { let i = buy_v2(&self.m.norm, pkof(&key(3)), ix::buyback(0), sol); self.by(3, vec![i]); }
    fn swap(&mut self, sol: u64, back: bool) {
        let (s, u) = (self.m.side.clone(), pkof(&key(3)));
        let i = if back { let (b, q) = (self.m.sim.tokens(&s.base_vault), self.m.sim.tokens(&s.quote_vault)); buy_v2(&s, u, ix::buyback(2), (sol as u128 * q as u128 / b as u128) as u64) } else { ix::sell_v2(&s, u, ix::buyback(2), sol, 1) };
        self.by(3, vec![i]);
    }
    fn high(&self) -> bool { let t = |k: &Pk| self.m.sim.tokens(k) as f64; let (s, n) = (&self.m.side, &self.m.norm); t(&s.base_vault) / t(&s.quote_vault) > t(&n.quote_vault) / t(&n.base_vault) }
    /// a CreatePoolEvent as the program writes it (the fields the reader uses)
    fn created(&mut self, pool: Pk, creator: Pk, base: Pk, quote: Pk, b: u64, q: u64, index: u16, liq: u64) {
        let mut e = vec![0u8; 340];
        e[..8].copy_from_slice(&gd::EV_CREATE_POOL);
        e[16..18].copy_from_slice(&index.to_le_bytes()); e[18..50].copy_from_slice(&creator); e[50..82].copy_from_slice(&base); e[82..114].copy_from_slice(&quote);
        e[116..124].copy_from_slice(&b.to_le_bytes()); e[124..132].copy_from_slice(&q.to_le_bytes()); e[156..164].copy_from_slice(&liq.to_le_bytes()); e[173..205].copy_from_slice(&pool);
        self.idx += 1; self.n += 1;
        let mut sig = [0u8; 64]; sig[..4].copy_from_slice(&self.n.to_le_bytes()); sig[5] = 7;
        self.send(&sig, creator, true, 5_000, &[pool], &[e]);
    }
    fn account(&self, k: &Pk) -> Value {
        // the two program accounts: only their heads are asked for
        for (p, s) in [("6naEzKeUuFh1Jeeu51NXQgr5qkXgXtc9WKNct4xynVJc", 477_469_907u64), ("75Uu23mqWBb8LM8vDppqC1mQAnCcBuLXhVaDezVMQLRw", 471_854_409)] { if *k == arbx::tx::pk(p) { let mut d = vec![3u8, 0, 0, 0]; d.extend(s.to_le_bytes()); d.resize(45, 0); return json!({"lamports": 1, "owner": "BPFLoaderUpgradeab1e11111111111111111111111", "data": [base64::engine::general_purpose::STANDARD.encode(d), "base64"], "executable": false, "rentEpoch": 0, "space": 45}); } }
        self.m.sim.get(k).map_or(Value::Null, |a| json!({"lamports": a.lamports, "owner": b58(&a.owner.to_bytes()), "data": [base64::engine::general_purpose::STANDARD.encode(&a.data), "base64"], "executable": false, "rentEpoch": 0, "space": a.data.len()})) }
    /// the node and the sender
    fn answer(&mut self, q: &Value, first: bool) -> Value {
        if (self.dead1 && first) || (self.dead2 && !first) || (self.no_tx && q["method"] == "getTransaction") { return json!({"__error": "not available in your plan"}); }
        // one that hangs behind and does not know the deposit yet
        if let (true, true, Some((s, _)), "getTokenAccountsByOwner") = (self.hide, first || self.stale2, self.stale, q["method"].as_str().unwrap_or("")) { return json!({"context": {"slot": s}, "value": []}); }
        // (nor by its address: our two token accounts are not there yet at its slot)
        if let (true, true, Some((s, _)), "getMultipleAccounts") = (self.hide, first || self.stale2, self.stale, q["method"].as_str().unwrap_or("")) {
            let own = [b58(&ata(&self.m.me, &self.m.side.lp_mint, &TOKEN_2022)), b58(&ata(&self.m.me, &self.m.coin, &TOKEN_2022))]; let ks: Vec<&str> = q["params"][0].as_array().unwrap().iter().map(|k| k.as_str().unwrap()).collect();
            if ks.iter().any(|k| own.iter().any(|o| o == k)) { return json!({"context": {"slot": s}, "value": ks.iter().map(|k| if own.iter().any(|o| o == k) { Value::Null } else { self.account(&arbx::tx::pk(k)) }).collect::<Vec<_>>()}); }
        }
        if let (Some((s, b)), true) = (self.stale, first || self.stale2) { match q["method"].as_str().unwrap_or("") {
            "getLatestBlockhash" => return json!({"context": {"slot": s}, "value": {"blockhash": bs58::encode(b).into_string(), "lastValidBlockHeight": s + 150}}),
            "getSlot" => return json!(s),
            "getSignatureStatuses" => return json!({"context": {"slot": s}, "value": q["params"][0].as_array().unwrap().iter().map(|_| Value::Null).collect::<Vec<_>>()}),
            _ => {} } }
        // PumpSwap itself always has transactions, also when our wallet is new
        let some = json!(bs58::encode([5u8; 64]).into_string()); if self.hist.is_empty() && q["method"] == "getSignaturesForAddress" && q["params"][0] == b58(&gd::PUMPSWAP).as_str() { return json!([{"signature": some, "slot": self.slot, "err": null}]); }
        if q["method"] == "getTransaction" && q["params"][0] == some { return json!({"slot": self.slot}); }
        let ctx = |v: Value, s: u64| json!({"context": {"slot": s}, "value": v});
        *self.asked.entry(q["method"].as_str().unwrap_or("").into()).or_default() += 1;
        match q["method"].as_str().unwrap_or("") {
            "getSignatureStatuses" => ctx(Value::Array(q["params"][0].as_array().unwrap().iter().map(|s| self.hist.iter().find(|t| t["transaction"]["signatures"][0] == *s).map_or(Value::Null, |t| json!({"slot": t["slot"], "err": t["meta"]["err"], "confirmationStatus": "confirmed"}))).collect()), self.slot),
            "getSignaturesForAddress" => Value::Array(self.hist.iter().rev().filter(|t| t["transaction"]["message"]["accountKeys"].as_array().unwrap().contains(&q["params"][0])).map(|t| json!({"signature": t["transaction"]["signatures"][0], "slot": t["slot"], "err": t["meta"]["err"]})).collect()),
            "getTransaction" => self.hist.iter().find(|t| t["transaction"]["signatures"][0] == q["params"][0]).cloned().unwrap_or(Value::Null),
            "getHealth" => json!("ok"),
            "getBlockHeight" => json!(self.slot.saturating_sub(40)),
            "getGenesisHash" => json!("5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d"),
            "getSlot" => json!(self.slot),
            "getBalance" => ctx(json!(self.m.sim.lam(&self.m.me)), self.slot),
            "getLatestBlockhash" => ctx(json!({"blockhash": bs58::encode(self.bh).into_string(), "lastValidBlockHeight": self.slot + 150}), self.slot),
            "getMultipleAccounts" => ctx(Value::Array(q["params"][0].as_array().unwrap().iter().map(|k| self.account(&arbx::tx::pk(k.as_str().unwrap()))).collect()), self.slot),
            "getTokenAccountsByOwner" => { let me = self.m.me; let v: Vec<Value> = [ata(&me, &self.m.side.lp_mint, &TOKEN_2022), ata(&me, &self.m.coin, &TOKEN_2022)].iter().filter(|k| self.m.sim.get(k).is_some()).map(|k| json!({"pubkey": b58(k), "account": self.account(k)})).collect(); ctx(json!(v), self.slot) }
            "getTokenLargestAccounts" => ctx(Value::Array((0..20u8).map(|i| json!({"address": b58(&[i + 1; 32]), "amount": if i < 3 { NB as u128 * (i as u128 + 1) } else { BAGC as u128 }.to_string(), "decimals": 6})).collect()), self.slot),
            "sendTransaction" => {
                let s = q["params"][0].as_str().unwrap();
                let raw = base64::engine::general_purpose::STANDARD.decode(s).or_else(|_| bs58::decode(s).into_vec()).unwrap();
                if let Some(t) = self.left_at { self.exit_us.push(t.elapsed().as_nanos() as f64 / 1e3); }
                let (t, _) = arbx::tx::parse_wire(&raw).unwrap();
                let bh = bh_of(&raw, &t); let age = self.bhs.get(&bh).map(|s| self.slot.saturating_sub(*s));
                if age.is_none_or(|a| a > 150) { self.dead += 1; return json!(bs58::encode(&raw[1..65]).into_string()); } // the leaders drop it, the sender says "taken"
                // `seq`: the withdrawal lands alone; the sale lands in a block that the chain drops; what is sold after that lands
                if self.seq > 0 { let (a, b) = (t.keys.contains(&self.m.side.pool), t.keys.contains(&self.m.norm.pool)); let gone = json!(bs58::encode(&raw[1..65]).into_string());
                    match self.seq { 1 => { if a && !b { let r = self.run(&raw); println!("block N: the withdrawal alone {:?}", r.err); if r.err.is_none() { self.seq = 2; } } return gone; }
                        2 => { if b && !a { let keep: Vec<_> = t.keys.iter().map(|k| (*k, self.m.sim.get(k))).collect(); let h = self.hist.len(); let r = self.run(&raw); self.hist.truncate(h); println!("block N+1, dropped: the sale {:?}", r.err); for (k, a) in keep { if a.as_ref().is_some_and(|a| a.executable) { continue; } self.m.sim.set(&k, a.unwrap_or_default()); } self.seq = 3; self.seq_at = Some(Instant::now()); } return gone; }
                        _ => if self.seq_at.is_some_and(|t| t.elapsed() < Duration::from_millis(60)) { return gone; } } }
                if self.no_sale && t.keys.contains(&self.m.norm.pool) { self.lost += 1; return json!(bs58::encode(&raw[1..65]).into_string()); }
                if self.lose { self.lost += 1; return json!(bs58::encode(&raw[1..65]).into_string()); } // gone on the way
                if self.fork.is_some_and(|t| t.elapsed() < Duration::from_millis(600)) || (self.fork.is_none() && self.forked == 0 && self.want_fork) {
                    if self.fork.is_none() { // the block with our exit: on the stream, and then dropped by the chain
                        self.fork = Some(Instant::now());
                        let b: Vec<_> = t.keys.iter().map(|k| (*k, self.m.sim.get(k))).collect();
                        let h = self.hist.len(); let r = self.run(&raw); self.hist.truncate(h);
                        println!("in a block that is dropped: {:?}", r.err);
                        for (k, a) in b { if a.as_ref().is_some_and(|a| a.executable) { continue; } self.m.sim.set(&k, a.unwrap_or_default()); }
                    }
                    self.forked += 1;
                    return json!(bs58::encode(&raw[1..65]).into_string());
                }
                let r = self.run(&raw);
                self.got.push((bs58::encode(&raw[1..65]).into_string(), r.err.is_none()));
                json!(bs58::encode(&raw[1..65]).into_string())
            }
            m => { println!("the node was asked for {m}"); Value::Null }
        }
    }
}
type N = Arc<Mutex<Net>>;
/// the recent blockhash of a v0 / legacy message
fn bh_of(raw: &[u8], t: &arbx::tx::Tx) -> [u8; 32] { let _ = t; let mut o = 65; if raw[o] & 0x80 != 0 { o += 1; } o += 3; let n = raw[o] as usize; o += 1 + 32 * n; raw[o..o + 32].try_into().unwrap() }

async fn feed_server(l: tokio::net::TcpListener, tx: tokio::sync::broadcast::Sender<Vec<u8>>) {
    while let Ok((s, _)) = l.accept().await {
        let _ = s.set_nodelay(true);
        let tx = tx.clone();
        tokio::spawn(async move {
            let Ok(mut c) = h2::server::handshake(s).await else { return };
            while let Some(Ok((req, mut resp))) = c.accept().await {
                let mut rx = tx.subscribe();
                tokio::spawn(async move {
                    let _body = req.into_body();
                    let Ok(mut st) = resp.send_response(http::Response::builder().status(200).header("content-type", "application/grpc").body(()).unwrap(), false) else { return };
                    loop { match rx.recv().await { Ok(b) => if st.send_data(bytes::Bytes::from(b), false).is_err() { return }, Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}, Err(_) => return } }
                });
            }
        });
    }
}
async fn rpc_server(l: tokio::net::TcpListener, net: N, first: bool) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    while let Ok((mut s, _)) = l.accept().await {
        let _ = s.set_nodelay(true);
        let net = net.clone();
        tokio::spawn(async move {
            let (mut buf, mut x) = (Vec::new(), vec![0u8; 65_536]);
            loop {
                let (h, len) = loop {
                    if let Some(h) = buf.windows(4).position(|w: &[u8]| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..h]).to_lowercase();
                        let len: usize = head.lines().find_map(|l| l.strip_prefix("content-length:")).map_or(0, |v| v.trim().parse().unwrap());
                        if buf.len() >= h + 4 + len { break (h, len); }
                    }
                    let Ok(n) = s.read(&mut x).await else { return }; if n == 0 { return; } buf.extend(&x[..n]);
                };
                let body: Vec<u8> = buf[h + 4..h + 4 + len].to_vec();
                buf.drain(..h + 4 + len);
                let r = match serde_json::from_slice::<Value>(&body) { Ok(q) => { let v = net.lock().unwrap().answer(&q, first); if v["__error"].is_string() { json!({"jsonrpc": "2.0", "id": q["id"], "error": {"code": -32600, "message": v["__error"]}}).to_string() } else { json!({"jsonrpc": "2.0", "id": q["id"], "result": v}).to_string() } } Err(_) => "{}".into() };
                if s.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{r}", r.len()).as_bytes()).await.is_err() { return; }
            }
        });
    }
}
struct Child(std::process::Child);
impl Drop for Child { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }
/// `out`: its folder; what it says goes to stdoutN.log, or into a pipe that the caller closes
fn begin(dir: &str, n: u32, out: &str, new: bool, piped: bool) -> Child {
    let log = std::fs::File::create(format!("{dir}/stdout{n}.log")).unwrap();
    let mut c = std::process::Command::new(bin());
    c.args(["live", "--config", &format!("{dir}/lpbot.toml"), "--out", &format!("{dir}/{out}"), "--start-live", "--max-sol", "2"]).args(if new { vec!["--new-test"] } else { vec![] }).current_dir(dir).stdin(std::process::Stdio::piped());
    if piped { c.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()); } else { c.stdout(log.try_clone().unwrap()).stderr(log); }
    // a clock that can be set back while it runs (tests/shim.c)
    if let Ok(s) = std::env::var("LPBOT_SHIM") { c.env("LD_PRELOAD", s).env("LPBOT_SHIFT", format!("{dir}/shift")); }
    let mut c = c.spawn().unwrap();
    let _ = c.stdin.take().unwrap().write_all(b"a passphrase only for this test\n");
    Child(c)
}
fn bin() -> String { std::env::var("LPBOT_BIN").expect("LPBOT_BIN") }
fn start(dir: &str, n: u32, new: bool) -> Child { begin(dir, n, "out", new, false) }
/// another command of the program -> (did it end well, everything it said)
fn tell(dir: &str, args: &[&str]) -> (bool, String) { let o = std::process::Command::new(bin()).args(args).current_dir(dir).output().unwrap(); (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))) }
/// the end of a process within `secs`
fn ended(c: &mut Child, secs: u64) -> Option<std::process::ExitStatus> { let t = Instant::now(); loop { if let Some(c) = c.0.try_wait().unwrap() { return Some(c); } if t.elapsed().as_secs() >= secs { return None; } std::thread::sleep(Duration::from_millis(20)); } }
fn journal(dir: &str) -> Vec<Value> { journal_of(dir, "out") }
fn journal_of(dir: &str, out: &str) -> Vec<Value> { std::fs::read_to_string(format!("{dir}/{out}/journal.jsonl")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect() }
fn wait(what: &str, secs: u64, f: impl Fn() -> bool) { let t = Instant::now(); while !f() { assert!(t.elapsed().as_secs() < secs, "waited {secs} s for: {what}"); std::thread::sleep(Duration::from_millis(5)); } println!("{:6.1} s  {what}", t.elapsed().as_secs_f64()); }


fn lp(net: &N) -> u64 { let n = net.lock().unwrap(); n.m.sim.tokens(&ata(&n.m.me, &n.m.side.lp_mint, &TOKEN_2022)) }
fn coins(net: &N) -> u64 { let n = net.lock().unwrap(); n.m.sim.tokens(&ata(&n.m.me, &n.m.coin, &TOKEN_2022)) }
fn op_out(net: &N) -> u64 { let mut n = net.lock().unwrap(); let (o, side) = (n.m.op, n.m.side.clone()); let l = n.m.sim.tokens(&ata(&o, &side.lp_mint, &TOKEN_2022)); n.left_at = Some(Instant::now()); n.by(2, vec![ix::withdraw(&side, o, l, 0, 0)]); n.slot }
fn slot(net: &N) -> u64 { net.lock().unwrap().slot }
fn status(dir: &str) -> String { std::fs::read_to_string(format!("{dir}/out/status.txt")).unwrap_or_default().lines().filter(|l| l.contains("LIVE") || l.contains("DEPOSIT") || l.contains("THE TEST")).collect::<Vec<_>>().join("\n") }
/// slots until our provider tokens are out (None: not within `secs`)
fn out_after(net: &N, s0: u64, secs: u64) -> Option<u64> { let t = Instant::now(); while lp(net) > 0 { if t.elapsed().as_secs() >= secs { return None; } std::thread::sleep(Duration::from_millis(5)); } Some(slot(net) - s0) }
fn signal(c: &Child, s: &str) { std::process::Command::new("kill").args([s, &c.0.id().to_string()]).status().unwrap(); }
/// everything out, everything sold
fn clean(net: &N) -> bool { lp(net) == 0 && coins(net) == 0 }

/// a command on a terminal of its own; `lines`: (what must stand there first, what the owner types)
fn tty(dir: &str, cmd: &str, lines: &[(&str, &str)], n: &str) -> (bool, String) {
    let log = format!("{dir}/tty{n}.log"); let _ = std::fs::remove_file(&log);
    let mut c = std::process::Command::new("script").args(["-qefc", &format!("{} {cmd}", bin()), &log]).current_dir(dir).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn().unwrap();
    let mut i = c.stdin.take().unwrap(); let t = Instant::now(); let text = || std::fs::read_to_string(&log).unwrap_or_default();
    for (w, l) in lines { while !text().contains(w) && t.elapsed().as_secs() < 60 && c.try_wait().unwrap().is_none() { std::thread::sleep(Duration::from_millis(50)); } std::thread::sleep(Duration::from_millis(300)); let _ = i.write_all(format!("{l}\n").as_bytes()); }
    let t = Instant::now(); let ok = loop { if let Some(s) = c.try_wait().unwrap() { break s.success(); } if t.elapsed().as_secs() > 120 { let _ = c.kill(); break false; } std::thread::sleep(Duration::from_millis(50)); };
    (ok, text().lines().filter(|l| !l.starts_with("Script ")).collect::<Vec<_>>().join("\n"))
}
fn ledger(dir: &str) -> Value { serde_json::from_str(&std::fs::read_to_string(format!("{dir}/out/ledger.json")).unwrap_or_default()).unwrap_or(Value::Null) }
fn check(dir: &str) -> (bool, String) { tell(dir, &["check", "--config", &format!("{dir}/lpbot.toml"), "--secs", "2", "--out", &format!("{dir}/out")]) }
fn stop(dir: &str) { std::fs::write(format!("{dir}/STOP"), "").unwrap(); }
fn wallet(net: &N) -> i64 { let n = net.lock().unwrap(); n.m.sim.lam(&n.m.me) as i64 }
/// what the wallet gained since the start, and what the book says
fn gained(net: &N) -> i64 { wallet(net) - 2_150_000_000 }
fn pay(net: &N, sol: f64) { let mut n = net.lock().unwrap(); let me = n.m.me; let mut a = n.m.sim.get(&me).unwrap(); a.lamports = (a.lamports as i64 + (sol * 1e9) as i64) as u64; n.m.sim.set(&me, a); }
/// the result of the deposit was read from the wallet's own transactions
fn read(dir: &str) -> bool { let j = journal(dir); j.iter().any(|v| v["ev"] == "exit record") && !j.iter().any(|v| v["ev"] == "the wallet's own transactions could not be read") }
fn sleep(s: f64) { std::thread::sleep(Duration::from_secs_f64(s)); }

/// A. A crash with a deposit open, and no node answers: nobody knows anything, and the ledger names the deposit. Build 2: "No deposit is open"
#[test] #[ignore] fn a_no_node_answers() { life("a", false, |dir, net, mut a| {
    a.0.kill().unwrap(); a.0.wait().unwrap(); assert!(lp(net) > 0); let pool = b58(&net.lock().unwrap().m.side.pool);
    // one node is enough to know it
    net.lock().unwrap().dead1 = true; let (ok, t) = check(dir); println!("one node is dead:\n{t}"); let _ = ok; assert!(t.contains("START NOW, A DEPOSIT IS OPEN") && !t.to_lowercase().contains("no deposit is open"));
    { let mut n = net.lock().unwrap(); n.dead2 = true; }
    let (ok, t) = check(dir); println!("both are dead:\n{t}"); let low = t.to_lowercase();
    assert!(!ok && t.contains("IT IS NOT KNOWN") && t.contains(&pool) && t.contains("START") && t.contains(&format!("{dir}/out")), "it names the deposit and the way out"); assert!(!low.contains("no deposit is open") && !low.contains("do not start"));
    // without the folder it cannot name it, and says so
    let (_, t) = tell(dir, &["check", "--config", &format!("{dir}/lpbot.toml"), "--secs", "2"]); println!("without the folder:\n{}", t.lines().rev().take(3).collect::<Vec<_>>().join("\n")); assert!(t.contains("IT IS NOT KNOWN") && !t.to_lowercase().contains("no deposit is open"));
    let (ok, t) = tty(dir, &format!("send-back --config {dir}/lpbot.toml --to {} --out {dir}/out", b58(&pkof(&key(77)))), &[], "1"); println!("send-back: {t}"); assert!(!ok && !t.to_lowercase().contains("no deposit is open"));
    // what it tells him to do works: it waits for a node, finds the deposit, and leaves
    let mut b = start(dir, 2, false); sleep(12.0); assert!(b.0.try_wait().unwrap().is_none(), "it goes on asking"); let said = std::fs::read_to_string(format!("{dir}/stdout2.log")).unwrap(); println!("the start: {said}"); assert!(!said.to_lowercase().contains("no deposit is open"));
    { let mut n = net.lock().unwrap(); n.dead1 = false; n.dead2 = false; } wait("the deposit is found", 40, || journal(dir).iter().any(|v| v["ev"] == "deposit found at the start"));
    sleep(2.0); stop(dir); assert!(ended(&mut b, 100).expect("it ends").success() && clean(net));
}); }
/// A, the other side: when a node has just shown that nothing is there, it says so; with the ledger broken and no node it does not
#[test] #[ignore] fn a_what_a_node_has_shown() { life("a2", false, |dir, net, mut a| {
    stop(dir); assert!(ended(&mut a, 100).expect("it ends").success() && clean(net) && read(dir)); std::fs::remove_file(format!("{dir}/STOP")).unwrap();
    let (ok, t) = check(dir); println!("{}", t.lines().rev().take(4).collect::<Vec<_>>().join("\n")); assert!(ok && t.contains("No deposit is open: the nodes have just shown it"));
    { let mut n = net.lock().unwrap(); n.dead1 = true; n.dead2 = true; } std::fs::write(format!("{dir}/out/ledger.json"), "").unwrap();
    let (ok, t) = check(dir); println!("{}", t.lines().rev().take(4).collect::<Vec<_>>().join("\n")); assert!(!ok && t.contains("IT IS NOT KNOWN") && !t.to_lowercase().contains("no deposit is open"));
}); }
/// B. The stream loses our entry, the nodes give no transaction, his sale hits us: -0.497 SOL. Build 2 booked +0.0015 and went on. MISS=1
#[test] #[ignore] fn b_the_entry_was_not_seen() { life("b", false, |dir, net, mut a| {
    wait("the wallet look finds it", 90, || journal(dir).iter().any(|v| v["ev"] == "put right from the chain")); sleep(2.0);
    { let mut n = net.lock().unwrap(); let (o, side, norm) = (n.m.op, n.m.side.clone(), n.m.norm.clone()); let l = n.m.sim.tokens(&ata(&o, &side.lp_mint, &TOKEN_2022)); n.left_at = Some(Instant::now()); n.lose = true; n.by(2, vec![ix::withdraw(&side, o, l, 0, 0), ix::sell_v2(&norm, o, ix::buyback(0), OPC, 1)]);
      for _ in 0..30 { let t = |k: &Pk| n.m.sim.tokens(k) as f64; let (b, q, nb, nq) = (t(&side.base_vault), t(&side.quote_vault), t(&norm.base_vault), t(&norm.quote_vault)); let want = (b * q * nq / nb).sqrt(); let d = b - want; if d < b / 500.0 { break; } let c = (q * d / want) as u64; let i = buy_v2(&side, pkof(&key(3)), ix::buyback(2), c.min((q * 0.5) as u64)); n.by(3, vec![i]); } }
    sleep(0.3); net.lock().unwrap().lose = false; sleep(12.0); assert!(clean(net)); let (g, l) = (gained(net), ledger(dir)["realized"].as_i64().unwrap()); println!("the wallet {g}, the book {l}, the limit's word {}", status(dir)); assert!(g < -480_000_000 && l < -480_000_000, "the book must not be better than the wallet");
    wait("it stops for good", 200, || !ledger(dir)["stopped_for_good"].is_null()); println!("{}", ledger(dir)["stopped_for_good"]);
    let c = ended(&mut a, 100); println!("ended {c:?}; the book {}", ledger(dir)["realized"]); assert!(c.is_some() && std::path::Path::new(&format!("{dir}/out/STOPPED_FOR_GOOD.txt")).exists());
}); }
/// B. `check` tries the call that a deposit's result comes from. Build 2: READY
#[test] #[ignore] fn b_check_without_get_transaction() { life("b2", false, |dir, net, mut a| {
    stop(dir); assert!(ended(&mut a, 100).is_some()); std::fs::remove_file(format!("{dir}/STOP")).unwrap(); let (ok, _) = check(dir); assert!(ok); net.lock().unwrap().no_tx = true;
    let (ok, t) = check(dir); println!("{}", t.lines().filter(|l| l.contains("FAIL") || l.contains("READY")).collect::<Vec<_>>().join("\n")); assert!(!ok && t.contains("NOT READY") && t.contains("getTransaction"));
}); }
/// B, THE GENERAL GUARD in the finished program: 1 SOL comes in: nothing happens. 0.25 SOL are gone that the book knows nothing of: stopped for good
#[test] #[ignore] fn b_the_book_and_the_wallet() { life("b3", false, |dir, net, mut a| {
    op_out(net); wait("out", 40, || clean(net)); wait("read from the wallet", 90, || read(dir)); let l = ledger(dir)["realized"].as_i64().unwrap(); println!("the book {l}, the wallet {}", gained(net)); assert!((l - gained(net)).abs() < 3_000_000);
    pay(net, 1.0); sleep(30.0); assert!(a.0.try_wait().unwrap().is_none() && ledger(dir)["stopped_for_good"].is_null() && ledger(dir)["realized"] == l, "more is no reason to stop, and no gain");
    pay(net, -0.25); wait("it stops for good", 40, || !ledger(dir)["stopped_for_good"].is_null()); println!("{} / the book {}", ledger(dir)["stopped_for_good"], ledger(dir)["realized"]);
    assert!(ledger(dir)["stopped_for_good"].to_string().contains("0.25") && (ledger(dir)["realized"].as_i64().unwrap() - l + 250_000_000).abs() < 3_000_000); assert!(ended(&mut a, 60).is_some());
}); }
/// C. The withdrawal stands, the block with the sale is dropped, a later small sale is confirmed. Build 2 kept 0.25 SOL of coins and said "clean"
#[test] #[ignore] fn c_a_later_sale_proves_nothing() { life("c", false, |dir, net, mut a| {
    net.lock().unwrap().seq = 1; op_out(net); let t = Instant::now(); wait("all coins are sold", 25, || clean(net) && t.elapsed().as_secs() >= 6); sleep(8.0); assert!(clean(net));
    let (g, l) = (gained(net), ledger(dir)["realized"].as_i64().unwrap()); println!("the wallet {g}, the book {l}"); assert!((g - l).abs() < 3_000_000); stop(dir); assert!(ended(&mut a, 100).expect("it ends").success());
}); }
/// C. The same at the end of the run (stop file): only the block with the sale is dropped
#[test] #[ignore] fn c_the_sales_block_is_dropped() { life("c2", false, |dir, net, mut a| {
    net.lock().unwrap().no_sale = true; stop(dir); wait("the withdrawal by itself", 40, || lp(net) == 0);
    { let mut n = net.lock().unwrap(); n.no_sale = false; n.want_fork = true; } wait("the sale in the dropped block", 30, || net.lock().unwrap().forked > 0);
    let c = ended(&mut a, 100); println!("ended {c:?}, coins {}, the wallet {}, the book {}", coins(net), gained(net), ledger(dir)["realized"]); assert!(c.is_some_and(|c| c.success()) && clean(net)); assert!((gained(net) - ledger(dir)["realized"].as_i64().unwrap()).abs() < 3_000_000);
}); }
/// D. Our coins are left over and the ledger is broken; a stranger has sent some of the same coin. What `check` and `send-back` say is what works:
/// `lpbot sell-coins`, which sells ours and only ours, and asks twice at a bad price
#[test] #[ignore] fn d_sell_coins() { life("d", false, |dir, net, mut a| {
    net.lock().unwrap().no_sale = true; op_out(net); wait("the withdrawal", 40, || lp(net) == 0); sleep(0.1); a.0.kill().unwrap(); a.0.wait().unwrap(); net.lock().unwrap().no_sale = false;
    let cfg = format!("{dir}/lpbot.toml"); let have = coins(net); assert!(have > 0); let to = b58(&pkof(&key(77))); let pass = "a passphrase only for this test";
    // with a good ledger the program itself does it, and says so
    let (ok, t) = tty(dir, &format!("sell-coins --config {cfg} --out {dir}/out"), &[], "0"); println!("a good ledger: {t}"); assert!(!ok && t.contains("START THE PROGRAM") && coins(net) == have);
    std::fs::write(format!("{dir}/out/ledger.json"), "").unwrap(); let gift = have / 3; { let mut n = net.lock().unwrap(); let (me, c) = (n.m.me, n.m.coin); n.m.sim.token(&ata(&me, &c, &TOKEN_2022), &c, &me, have + gift, None); }
    let (ok, t) = check(dir); println!("check:\n{}", t.lines().filter(|l| !l.starts_with("  ok") && !l.trim().is_empty()).collect::<Vec<_>>().join("\n")); assert!(!ok && t.contains("lpbot sell-coins") && t.contains("NOT SOLD"));
    let (ok, t) = tell(dir, &["check", "--config", &cfg, "--secs", "2"]); assert!(!ok && t.contains("lpbot sell-coins"), "without the folder too:\n{t}");
    let (ok, t) = tty(dir, &format!("send-back --config {cfg} --to {to} --out {dir}/new"), &[], "1"); println!("send-back:\n{t}"); assert!(!ok && t.contains("lpbot sell-coins") && !t.contains("the program sells"));
    // somebody has sold a lot: 40 % less. SELL is not enough then
    let sell = |net: &N, c: u64| { let mut n = net.lock().unwrap(); let (i, u, m) = (n.m.norm.clone(), pkof(&key(5)), n.m.coin); n.m.sim.token(&ata(&u, &m, &TOKEN_2022), &m, &u, c, None); n.by(5, vec![ix::sell_v2(&i, u, ix::buyback(0), c, 1)]); };
    let price = |net: &N| { let n = net.lock().unwrap(); n.m.sim.tokens(&n.m.norm.quote_vault) as f64 / n.m.sim.tokens(&n.m.norm.base_vault) as f64 }; let p0 = price(net); let nb = { let n = net.lock().unwrap(); n.m.sim.tokens(&n.m.norm.base_vault) }; sell(net, (nb as f64 * 0.3) as u64); println!("the price: {:.2} of what it was", price(net) / p0);
    let (_, t) = tty(dir, &format!("sell-coins --config {cfg} --out {dir}/new"), &[("to sell them", "SELL")], "2"); println!("a bad price:\n{t}"); assert!(t.contains("A BAD PRICE") && t.contains("they stay") && coins(net) == have + gift);
    // the price is back
    { let mut n = net.lock().unwrap(); let want = (p0.sqrt() * (n.m.sim.tokens(&n.m.norm.base_vault) as f64 * n.m.sim.tokens(&n.m.norm.quote_vault) as f64).sqrt()) as u64; let q = n.m.sim.tokens(&n.m.norm.quote_vault); n.norm(want - q); } println!("the price: {:.2} of what it was", price(net) / p0);
    // the wrong word, the wrong passphrase: nothing
    let (_, t) = tty(dir, &format!("sell-coins --config {cfg} --out {dir}/new"), &[("to sell them", "yes")], "3"); assert!(t.contains("they stay") && coins(net) == have + gift);
    let (ok, t) = tty(dir, &format!("sell-coins --config {cfg} --out {dir}/new"), &[("to sell them", "SELL"), ("assphrase", "wrong")], "4"); println!("{t}"); assert!(!ok && coins(net) == have + gift);
    let b0 = wallet(net); let (ok, t) = tty(dir, &format!("sell-coins --config {cfg} --out {dir}/new"), &[("to sell them", "SELL"), ("assphrase", pass)], "5"); println!("sold:\n{t}"); println!("the wallet {:+.4} SOL, coins left {} (the stranger's {gift})", (wallet(net) - b0) as f64 / 1e9, coins(net)); assert!(ok && t.contains("SOLD: +0.2") && coins(net) == gift && wallet(net) - b0 > 220_000_000);
    // now nothing of ours is left, and the stranger's coins hold nothing up
    let (ok, t) = tty(dir, &format!("sell-coins --config {cfg} --out {dir}/new"), &[], "6"); println!("again:\n{t}"); assert!(ok && t.contains("Nothing was sold") && coins(net) == gift);
    let (_, t) = tty(dir, &format!("send-back --config {cfg} --to {to} --out {dir}/new --leave-coins"), &[("Type the address again", &to), ("assphrase", pass)], "7"); println!("send-back:\n{t}"); assert_eq!(wallet(net), 0);
}); }
/// E. PumpSwap switches sales off for seven minutes while our coin half waits: the tries become few, and when it switches them on again the coins are sold
/// within a minute
#[test] #[ignore] fn e_sales_are_switched_off() { life("e", false, |dir, net, mut a| {
    let turn = |net: &N, off: bool| { let mut n = net.lock().unwrap(); let c = *gd::GLOBAL_CONFIG; let mut x = n.m.sim.get(&c).unwrap(); if off { x.data[56] |= 16; } else { x.data[56] &= !16; } n.m.sim.set(&c, x); };
    net.lock().unwrap().no_sale = true; op_out(net); wait("the withdrawal", 40, || lp(net) == 0);
    // buys go on in the normal pool, sales do not
    turn(net, true); { let mut n = net.lock().unwrap(); n.no_sale = false; n.got.clear(); } let (mut last, mut per, b0) = (0, vec![], wallet(net));
    for _ in 0..14 { sleep(30.0); let g = net.lock().unwrap().got.len(); per.push(g - last); last = g; } let cost = b0 - wallet(net); println!("tries in every half minute: {per:?}; {:.4} SOL in all", cost as f64 / 1e9);
    assert!(coins(net) > 0 && per[..5].iter().all(|n| *n >= 30) && per[8..].iter().all(|n| *n <= 9) && cost < 15_000_000);
    let t = Instant::now(); turn(net, false); wait("sold", 60, || clean(net)); println!("switched on again: sold after {:.0} s", t.elapsed().as_secs_f64()); sleep(6.0); stop(dir); assert!(ended(&mut a, 100).is_some() && clean(net));
}); }
/// F. The disk needs over a second for the ledger while an entry waits for it: that entry is given up, and the run goes on: the next one goes in. Build 2
/// ended the whole run. Needs LPBOT_SHIM=slow.so (tests/slow.c) and SLOW=1
#[test] #[ignore] fn f_a_slow_disk_at_an_entry() { life("f", false, |dir, net, mut a| {
    assert!(journal(dir).iter().any(|v| v["ev"] == "no entry: it had to wait for the ledger")); assert!(a.0.try_wait().unwrap().is_none() && lp(net) > 0); println!("{}", status(dir));
    op_out(net); wait("out", 40, || clean(net)); stop(dir); assert!(ended(&mut a, 100).expect("it ends").success()); assert_eq!(ledger(dir)["deposits"], 1);
}); }

// ------------------------------------------------------------------------------------------------ START.md, typed word for word
/// the grey blocks of START.md, in order
fn grey() -> Vec<String> { let t = std::fs::read_to_string(format!("{}/START.md", std::env::var("WALK").unwrap())).unwrap(); t.split("```").skip(1).step_by(2).map(|b| b.trim().to_string()).collect() }
fn block(has: &str) -> String { grey().into_iter().find(|b| b.contains(has)).unwrap_or_else(|| panic!("START.md has no line with {has}")) }
const PASS: &str = "only a test passphrase";
/// a line of START.md in a terminal in the folder, and what is typed when a word shows up -> what stood on the screen
struct Typed { c: Child, log: String }
impl Typed {
    fn text(&self) -> String { std::fs::read_to_string(&self.log).unwrap_or_default() }
    /// the program under `script` and `bash`
    fn pid(&self) -> u32 { let kid = |p: u32| std::fs::read_to_string(format!("/proc/{p}/task/{p}/children")).unwrap_or_default().split_whitespace().next().and_then(|s| s.parse().ok()); let mut p = self.c.0.id(); while let Some(k) = kid(p) { p = k; } p }
}
fn typed(dir: &str, line: &str, n: &str, says: &[(&str, &str)]) -> Typed {
    println!("$ {}", line.replace('\n', "\n$ ")); std::fs::write(format!("{dir}/line{n}.sh"), line).unwrap(); let log = format!("{dir}/walk{n}.log"); let _ = std::fs::remove_file(&log);
    let mut c = std::process::Command::new("script").args(["-qefc", &format!("bash line{n}.sh"), &log]).current_dir(dir).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn().unwrap();
    let mut i = c.stdin.take().unwrap(); let t = Instant::now();
    for (w, l) in says { while !std::fs::read_to_string(&log).unwrap_or_default().contains(w) && t.elapsed().as_secs() < 60 && c.try_wait().unwrap().is_none() { std::thread::sleep(Duration::from_millis(50)); } std::thread::sleep(Duration::from_millis(300)); let _ = i.write_all(format!("{l}\n").as_bytes()); }
    std::mem::forget(i); Typed { c: Child(c), log }
}
/// typed, and waited for its end
fn done(dir: &str, line: &str, n: &str, says: &[(&str, &str)]) -> (bool, String) { let mut t = typed(dir, line, n, says); let e = ended(&mut t.c, 120); (e.is_some_and(|e| e.success()), t.text()) }
fn last(t: &str, n: usize) -> String { let v: Vec<&str> = t.lines().filter(|l| !l.trim().is_empty() && !l.starts_with("Script ")).collect(); v[v.len().saturating_sub(n)..].join("\n") }
/// step 1 of START.md. The only thing done besides: every address in lpbot.toml becomes 127.0.0.1
fn step1(dir: &str, pf: u16, pr: u16, pr2: u16) -> Pk {
    let w = std::env::var("WALK").unwrap(); for f in ["arbx", "lpbot.toml.example", "lpbot-alarm.sh", "alarm.conf.example"] { std::fs::copy(format!("{w}/{f}"), format!("{dir}/{f}")).unwrap(); } std::fs::copy(bin(), format!("{dir}/lpbot")).unwrap(); let _ = std::fs::remove_file(format!("{dir}/wallet.enc"));
    assert!(done(dir, &block("cp lpbot.toml.example"), "1", &[]).0);
    let (ok, t) = done(dir, &block("keystore-encrypt"), "2", &[("passphrase", PASS), ("again", PASS)]); println!("{}", last(&t, 1)); assert!(ok); let me = t.split("wallet ").nth(1).unwrap().split_whitespace().next().unwrap().to_string();
    assert!(done(dir, &block("sed -i"), "3", &[]).0);
    let p = format!("{dir}/lpbot.toml"); let s = std::fs::read_to_string(&p).unwrap(); let gap = "ADDRESS OF A NEW WALLET, USED BY NOTHING ELSE"; assert_eq!(s.matches(gap).count(), 1); assert_eq!(s.lines().filter(|l| !l.trim_start().starts_with('#') && l.split('#').next().unwrap().contains("/PATH/TO")).count(), 0, "the line has filled in the three folders"); assert_eq!(s.lines().filter(|l| l.contains("<== FILL IN") && !l.starts_with('#')).count(), 4);
    let mut s = s.replace(gap, &me);
    assert!(done(dir, &block("chmod 600").lines().filter(|l| !l.contains("nano")).collect::<Vec<_>>().join("\n"), "4", &[]).0);
    let keys = block("HELIUS_API_KEY="); assert_eq!(keys.lines().count(), 5); std::fs::write(format!("{dir}/lpbot.env"), keys.lines().enumerate().map(|(i, l)| format!("{}=dummy{i}\n", l.split('=').next().unwrap())).collect::<String>()).unwrap();
    let mut feed = true; s = s.lines().map(|l| { if l.starts_with("[live]") { feed = false; } let k = l.split('=').next().unwrap().trim(); match k { "url" => format!("url = \"http://127.0.0.1:{}\"", if feed { pf } else { pr }), "rpc_url" => format!("rpc_url = \"http://127.0.0.1:{pr}\""), "rpc_backup_url" => format!("rpc_backup_url = \"http://127.0.0.1:{pr2}\""), _ => l.to_string() } }).collect::<Vec<_>>().join("\n");
    assert!(!s.lines().any(|l| !l.trim_start().starts_with('#') && l.contains("://") && !l.contains("://127.0.0.1"))); std::fs::write(&p, s).unwrap(); std::os::unix::fs::symlink("test1", format!("{dir}/out")).unwrap();
    arbx::tx::pk(&me)
}
/// the check and the first start; the network moves meanwhile
fn step2(dir: &str, net: &N) -> Child {
    let end = Arc::new(std::sync::atomic::AtomicBool::new(false)); let th = { let (net, end) = (net.clone(), end.clone()); std::thread::spawn(move || while !end.load(std::sync::atomic::Ordering::Relaxed) { std::thread::sleep(Duration::from_millis(100)); let mut n = net.lock().unwrap(); n.slot += 1; n.idx = 0; let s = n.slot; n.m.sim.slot(s, 1_797_000_000); let mut b = [8u8; 32]; b[..8].copy_from_slice(&s.to_le_bytes()); n.bh = b; n.bhs.insert(b, s); n.norm(SOL / 50); }) };
    let (ok, t) = done(dir, &block("lpbot check"), "5", &[]); end.store(true, std::sync::atomic::Ordering::Relaxed); let _ = th.join(); println!("{t}"); assert!(ok && t.contains("EVERYTHING IS READY"));
    let first = grey().into_iter().find(|b| b.starts_with("./lpbot live") && b.contains("--new-test")).unwrap(); typed(dir, &first, "6", &[("assphrase", PASS)]).c
}
/// G. START.md from the first line to the last, by somebody who types exactly what stands there. Needs WALK=the folder with START.md, lpbot.toml.example, arbx
#[test] #[ignore] fn g_start_md_word_for_word() { life("g", false, |dir, net, a| {
    let first = Typed { c: a, log: format!("{dir}/walk6.log") }; let (check, again) = (block("lpbot check"), grey().into_iter().find(|b| b.starts_with("./lpbot live") && !b.contains("--new-test")).unwrap());
    let (ok, t) = done(dir, &block("cat test1/status.txt"), "7", &[]); println!("{}", last(&t, 12)); assert!(ok);
    // step 7, the alarm: the only thing done besides is the command, which writes into a file here
    assert!(done(dir, &block("cp alarm.conf.example").lines().filter(|l| !l.contains("nano")).collect::<Vec<_>>().join("\n"), "a1", &[]).0); let c = std::fs::read_to_string(format!("{dir}/alarm.conf")).unwrap(); assert!(c.contains(&format!("folder = {dir}/test1\n")) && c.matches("command = FILL IN").count() == 1);
    let (ok, t) = done(dir, &block("lpbot-alarm.sh test"), "a2", &[]); println!("{}", last(&t, 1)); assert!(!ok && t.contains("is not filled in")); std::fs::write(format!("{dir}/alarm.conf"), c.replace("command = FILL IN", &format!("command = echo \"$1\" >> {dir}/phone"))).unwrap(); let phone = || std::fs::read_to_string(format!("{dir}/phone")).unwrap_or_default();
    let (ok, t) = done(dir, &block("lpbot-alarm.sh test"), "a3", &[]); println!("{}", last(&t, 2)); assert!(ok && phone().contains("TEST")); let _alarm = typed(dir, &grey().into_iter().find(|b| b == "./lpbot-alarm.sh").unwrap(), "a4", &[]); sleep(12.0); assert_eq!(phone().lines().count(), 1, "all is well");
    // the program is killed; START.md: run the check, do what its last lines say
    let p = first.pid(); assert!(std::fs::read_to_string(format!("/proc/{p}/comm")).unwrap().trim() == "lpbot"); std::process::Command::new("kill").args(["-9", &p.to_string()]).status().unwrap(); sleep(1.0); assert!(lp(net) > 0);
    let (_, t) = done(dir, &check, "8", &[]); println!("{}", last(&t, 2)); assert!(t.contains("START NOW, A DEPOSIT IS OPEN"));
    wait("the phone rings", 30, || phone().contains("THE PROGRAM IS GONE AND 1 DEPOSIT(S) WERE OPEN")); println!("the phone: {}", phone());
    let mut b = typed(dir, &again, "9", &[("assphrase", PASS)]); wait("the deposit is found", 40, || journal(dir).iter().any(|v| v["ev"] == "deposit found at the start"));
    let (_, t) = done(dir, &check, "10", &[]); println!("{}", last(&t, 1)); assert!(t.contains("THE PROGRAM IS RUNNING"));
    wait("the phone says that it is well", 60, || phone().contains("LPBOT is well again"));
    assert!(done(dir, "touch LPBOT_STOP", "11", &[]).0); assert!(ended(&mut b.c, 100).is_some()); println!("{}", last(&b.text(), 3)); assert!(b.text().contains("LPBOT ended") && clean(net)); assert!(done(dir, "rm LPBOT_STOP", "12", &[]).0);
    let (_, t) = done(dir, &check, "13", &[]); println!("{}", last(&t, 1)); assert!(t.contains("No deposit is open: the nodes have just shown it"));
    // the ledger is broken
    std::fs::write(format!("{dir}/test1/ledger.json"), "").unwrap(); let (ok, t) = done(dir, &again, "14", &[("assphrase", PASS)]); println!("{}", last(&t, 4)); assert!(!ok && t.contains("ledger.json cannot be read"));
    let (_, t) = done(dir, &block("--out test2"), "15", &[("assphrase", PASS)]); println!("{}", last(&t, 2)); assert!(t.contains("No deposit is open: both nodes say so")); assert!(done(dir, "rm LPBOT_STOP", "16", &[]).0);
    assert!(done(dir, &block("s#/test1#/test2#"), "a5", &[]).0); assert!(std::fs::read_to_string(format!("{dir}/alarm.conf")).unwrap().contains(&format!("folder = {dir}/test2\n")), "the alarm watches the new folder");
    let (ok, t) = done(dir, &block("sell-coins"), "17", &[]); println!("{}", last(&t, 1)); assert!(ok && t.contains("Nothing was sold"));
    let to = b58(&pkof(&key(77))); let (ok, t) = done(dir, &block("send-back").replace("YOUR_MAIN_WALLET", &to).replace("test1", "test2"), "18", &[("Type the address again", &to), ("assphrase", PASS)]); println!("{}", last(&t, 4)); assert!(ok); assert_eq!(wallet(net), 0);
}); }

fn life(name: &str, piped: bool, what: impl FnOnce(&str, &N, Child)) {
    let dir = format!("{}/{name}", std::env::var("LPBOT_DIR").expect("LPBOT_DIR"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap();
    let (tx, _keep) = tokio::sync::broadcast::channel(100_000);
    let mut m = Market::new(1_031, 8_421, 2_150_000_000);
    let (coin, bagk) = (m.coin, pkof(&key(5)));
    m.sim.fund(&bagk, SOL); m.sim.token(&ata(&bagk, &coin, &TOKEN_2022), &coin, &bagk, BAGC, None); m.sim.token(&ata(&bagk, &wsol(), &arbx::pda::TOKEN_PROGRAM), &wsol(), &bagk, SOL, None);
    let (me, slot) = (m.me, m.slot);
    let walk = std::env::var("WALK").is_ok();
    let net: N = Arc::new(Mutex::new(Net { dead1: false, dead2: false, seq: 0, seq_at: None, no_tx: false, no_sale: false, miss_entry: std::env::var("MISS").is_ok(), seen_in: false, m, slot, idx: 0, n: 0, feed: tx.clone(), left_at: None, exit_us: vec![], got: vec![], bh: [9; 32], silent: false, hist: vec![], asked: Default::default(), bhs: Default::default(), stale: None, dead: 0, fork: None, forked: 0, want_fork: false, stale2: false, hide: false, lose: false, lost: 0, bht: Default::default() }));
    let (lf, lr, lr2) = rt.block_on(async { (tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(), tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(), tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap()) });
    let (pf, pr, pr2) = (lf.local_addr().unwrap().port(), lr.local_addr().unwrap().port(), lr2.local_addr().unwrap().port());
    rt.spawn(feed_server(lf, tx)); rt.spawn(rpc_server(lr, net.clone(), true)); rt.spawn(rpc_server(lr2, net.clone(), false));
    let mut sec = key(1).to_bytes().to_vec(); sec.extend(me);
    std::fs::write(format!("{dir}/wallet.enc"), arbx::wallet::encrypt(&bs58::encode(sec).into_string(), b"a passphrase only for this test", 14).unwrap()).unwrap();
    std::fs::write(format!("{dir}/lpbot.toml"), format!(r#"
[[feed]]
name = "mock-a"
kind = "yellowstone-tx"
url = "http://127.0.0.1:{pf}"
[[feed]]
name = "mock-b"
kind = "yellowstone-tx"
url = "http://127.0.0.1:{pf}"

[live]
wallet = "{}"
wallet_keystore = "{dir}/wallet.enc"
rpc_url = "http://127.0.0.1:{pr}"
rpc_backup_url = "http://127.0.0.1:{pr2}"
deposit_sol = 0.5
max_total_sol = 2.0
max_open = 4
max_deposits = 20
loss_cap_sol = 0.6
max_exit_slots = 40
max_drop_pct = {}
allow_old_coins = true
stop_file = "{dir}/STOP"
[[live.send]]
name = "node-a"
kind = "rpc"
url = "http://127.0.0.1:{pr2}"
[[live.send]]
name = "node-b"
kind = "rpc"
url = "http://127.0.0.1:{pr}"
"#, b58(&me), "5.0")).unwrap();
    let a = if walk { let me = step1(&dir, pf, pr, pr2); { let mut n = net.lock().unwrap(); n.m.me = me; n.m.sim.fund(&me, 2_150_000_000); } step2(&dir, &net) } else { begin(&dir, 1, "out", true, piped) };
    wait("the program runs", 30, || std::path::Path::new(&format!("{dir}/out/status.txt")).exists());
    std::thread::sleep(Duration::from_millis(1500));
    if std::env::var("SLOW").is_ok() { std::fs::write(format!("{dir}/slow"), "").unwrap(); }
    {
        let mut n = net.lock().unwrap();
        let (norm, side, coin, op, sb, sq, nb, sup, index) = (n.m.norm.pool, n.m.side.pool, n.m.coin, n.m.op, n.m.sb, n.m.sq, n.m.nb, n.m.sup, n.m.index);
        n.slot -= 100_000;
        n.created(norm, gd::pool_authority(&coin), coin, wsol(), nb, 85 * SOL, 0, 4_000_000_000_000);
        n.slot += 100_000; n.idx = 0;
        n.norm(SOL);
        n.created(side, op, wsol(), coin, sb, sq, index, sup);
    }
    // the clock: 25 ms a slot until our deposit is in, real slots of 216 ms after that; strangers trade in both pools
    let fast = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let end = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let th = { let (net, fast, end) = (net.clone(), fast.clone(), end.clone()); std::thread::spawn(move || { let mut i = 0u64; while !end.load(std::sync::atomic::Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(if fast.load(std::sync::atomic::Ordering::Relaxed) { 25 } else { 216 }));
        let mut n = net.lock().unwrap();
        n.slot += 1; n.idx = 0; i += 1; let s = n.slot; n.m.sim.slot(s, 1_797_000_000 + (i / 5) as i64); let mut b = [7u8; 32]; b[..8].copy_from_slice(&i.to_le_bytes()); n.bh = b; n.bhs.insert(b, s);
        if n.left_at.is_none() && i % 12 == 0 { let b = n.high(); n.swap(12 * SOL, b); }
        if i % 3 == 0 { n.norm(SOL / 50); }
    } }) };
    if std::env::var("SLOW").is_ok() { wait("an entry waited too long for the disk", 90, || journal(&dir).iter().any(|v| v["ev"] == "no entry: it had to wait for the ledger")); }
    if std::env::var("MISS").is_ok() { net.lock().unwrap().no_tx = true; wait("our deposit is in, unseen", 90, || lp(&net) > 0); } else { wait("our deposit is in", 90, || journal(&dir).iter().any(|v| v["ev"] == "ours landed" && v["phase"] == "open")); }
    fast.store(false, std::sync::atomic::Ordering::Relaxed);
    std::thread::sleep(Duration::from_secs(4));
    assert!(lp(&net) > 0);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| what(&dir, &net, a)));
    end.store(true, std::sync::atomic::Ordering::Relaxed); let _ = th.join();
    for (n, f) in ["stdout1.log", "stdout2.log", "stdout3.log"].iter().enumerate() { if let Ok(t) = std::fs::read_to_string(format!("{dir}/{f}")) { if !t.trim().is_empty() { println!("---- start {}\n{}", n + 1, t.lines().filter(|l| !l.starts_with("  ") || l.contains("DEPOSIT")).take(30).collect::<Vec<_>>().join("\n")); } } }
    if let Err(e) = r { std::panic::resume_unwind(e); }
}
