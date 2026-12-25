//! THE REVIEW'S FAULTS IN THE FINISHED PROGRAM: `lpbot` as its own process against a network on 127.0.0.1 (a stream, TWO nodes, a sender), all backed
//! by the real PumpSwap code in the simulator. The leaders of this network drop a transaction with a dead blockhash, as the real ones do. One life
//! per test: a deposit goes in, then something breaks. Built on the reviewer's own rehearsals (dress_review.rs of his worktree).
//!   LPBOT_BIN=.../release/lpbot LPBOT_DIR=/some/folder cargo test --test dress_faults -- --ignored --nocapture --test-threads 1
//! (one after the other: the program allows one process a wallet, and all of these use the same test wallet)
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

struct Net { m: Market, slot: u64, idx: u64, n: u32, feed: tokio::sync::broadcast::Sender<Vec<u8>>, left_at: Option<Instant>, exit_us: Vec<f64>, got: Vec<(String, bool)>, bh: [u8; 32], silent: bool, hist: Vec<Value>, asked: std::collections::BTreeMap<String, u32>, bhs: std::collections::HashMap<[u8; 32], u64>, stale: Option<(u64, [u8; 32])>, dead: u32, fork: Option<Instant>, forked: u32, want_fork: bool, stale2: bool, hide: bool, lose: bool, lost: u32, bht: std::collections::HashMap<[u8; 32], u64> }
impl Net {
    fn send(&self, sig: &[u8], signer: Pk, ok: bool, fee: u64, keys: &[Pk], evs: &[Vec<u8>]) {
        if self.silent { return; }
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
                let r = match serde_json::from_slice::<Value>(&body) { Ok(q) => { let v = net.lock().unwrap().answer(&q, first); json!({"jsonrpc": "2.0", "id": q["id"], "result": v}).to_string() } Err(_) => "{}".into() };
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

/// FAULT 1. The first node hangs but still answers: always the same old blockhash. The program signs with the other one's, and says which node hangs
#[test] #[ignore] fn f01_the_first_node_hangs() { life("node1", false, |dir, net, mut a| {
    { let mut n = net.lock().unwrap(); let (s, b) = (n.slot, n.bh); n.stale = Some((s, b)); println!("the first node hangs at slot {s}"); }
    std::thread::sleep(Duration::from_secs(40));
    println!("40 s later: {}", status(dir));
    assert!(lp(net) > 0, "nothing speaks against staying in: one good node is enough");
    let s = op_out(net); let o = out_after(net, s, 60);
    println!("out {o:?} slots after he left; {} exits had a dead blockhash", net.lock().unwrap().dead);
    assert!(o.is_some_and(|o| o <= 5) && net.lock().unwrap().dead == 0);
    assert!(status(dir).contains("NODE 1 HANGS"));
    std::thread::sleep(Duration::from_secs(5)); std::fs::write(format!("{dir}/STOP"), "").unwrap();
    assert!(ended(&mut a, 60).expect("it ends").success() && clean(net));
}); }
/// FAULT 1. BOTH nodes hang, the stream lives: it leaves by itself while its last blockhash is still good
#[test] #[ignore] fn f01_both_nodes_hang() { life("nodes", false, |dir, net, _a| {
    let s = { let mut n = net.lock().unwrap(); let (s, b) = (n.slot, n.bh); n.stale = Some((s, b)); n.stale2 = true; s };
    let o = out_after(net, s, 60);
    println!("both nodes hang from slot {s}: out {o:?} slots later, {} copies with a dead blockhash\n{}", net.lock().unwrap().dead, status(dir));
    assert!(o.is_some_and(|o| (40..120).contains(&o)));
    assert!(journal(dir).iter().any(|v| v["ev"] == "leaving" && v["why"] == "no fresh blockhash"));
}); }
/// FAULT 2. No file can grow any more (a full disk) with a deposit open: it says so, leaves, and only ends when everything is out
#[test] #[ignore] fn f02_the_disk_is_full() { life("full", false, |dir, net, mut a| {
    assert!(std::process::Command::new("prlimit").args(["--pid", &a.0.id().to_string(), "--fsize=0:0"]).status().unwrap().success());
    let s = slot(net); let o = out_after(net, s, 60); let c = ended(&mut a, 120);
    println!("disk full: out {o:?} slots later; it ended with {c:?}; clean {}", clean(net));
    assert!(o.is_some() && c.is_some_and(|c| c.code() == Some(1)) && clean(net), "{}", dir);
}); }
/// FAULT 2. The disk does not even answer (two of its files are pipes nobody reads: every write waits for ever), and the terminal is gone too
#[test] #[ignore] fn f02_the_disk_hangs_and_the_terminal_is_gone() { life("stuck", true, |dir, net, mut a| {
    drop(a.0.stdout.take()); drop(a.0.stderr.take()); // nobody reads its words any more
    std::fs::rename(format!("{dir}/out/journal.jsonl"), format!("{dir}/out/journal_before.jsonl")).unwrap();
    // the journal gets a line only when something happens; the status is written every 2 seconds (first into status.tmp)
    let _ = std::fs::remove_file(format!("{dir}/out/status.tmp"));
    assert!(std::process::Command::new("mkfifo").args([format!("{dir}/out/journal.jsonl"), format!("{dir}/out/status.tmp")]).status().unwrap().success());
    let s = slot(net); let o = out_after(net, s, 60); let c = ended(&mut a, 150);
    println!("the disk hangs: out {o:?} slots later; it ended with {c:?}; clean {}", clean(net));
    assert!(o.is_some() && c.is_some() && clean(net));
}); }
/// FAULT 3. A crash with a deposit open, then `lpbot check`: no FAIL about the money, and it says START NOW. Then the start finds the deposit. And
/// after a small loss, with nothing open, the balance is no FAIL either
#[test] #[ignore] fn f03_check_after_a_crash() { life("check", false, |dir, net, mut a| {
    a.0.kill().unwrap(); a.0.wait().unwrap();
    let cfg = format!("{dir}/lpbot.toml"); let out = format!("{dir}/out");
    for more in [vec![], vec!["--out", out.as_str()]] {
        let mut v = vec!["check", "--config", cfg.as_str(), "--secs", "3"]; v.extend(more);
        let (ok, t) = tell(dir, &v); println!("---- check, a deposit is open\n{t}");
        assert!(ok && t.contains("START NOW, A DEPOSIT IS OPEN") && t.contains("OPEN DEPOSITS IN THE WALLET: 1") && !t.contains(" FAIL "));
    }
    // the same while the program runs: it does not ask for a second start
    let mut b = start(dir, 2, false); wait("found again", 30, || journal(dir).iter().any(|v| v["ev"] == "deposit found at the start")); std::thread::sleep(Duration::from_secs(3));
    let (ok, t) = tell(dir, &["check", "--config", &cfg, "--secs", "3"]); assert!(ok && t.contains("THE PROGRAM IS RUNNING") && !t.contains("START NOW"), "{t}");
    op_out(net); std::thread::sleep(Duration::from_secs(9)); std::fs::write(format!("{dir}/STOP"), "").unwrap(); assert!(ended(&mut b, 60).unwrap().success() && clean(net));
    std::fs::remove_file(format!("{dir}/STOP")).unwrap();
    { let mut n = net.lock().unwrap(); let me = n.m.me; let mut x = n.m.sim.get(&me).unwrap(); x.lamports = 2_050_000_000; n.m.sim.set(&me, x); }
    let (ok, t) = tell(dir, &["check", "--config", &cfg, "--secs", "3"]); println!("---- check, nothing open, 2.05 SOL left\n{}", t.lines().filter(|l| l.contains("wallet") || l.contains("deposit is") || l.contains("READY")).collect::<Vec<_>>().join("\n"));
    assert!(ok && t.contains("EVERYTHING IS READY") && !t.contains(" FAIL "));
    { let mut n = net.lock().unwrap(); let me = n.m.me; let mut x = n.m.sim.get(&me).unwrap(); x.lamports = 400_000_000; n.m.sim.set(&me, x); }
    let (ok, t) = tell(dir, &["check", "--config", &cfg, "--secs", "3"]); assert!(!ok && t.contains("not enough for one deposit"), "{t}");
}); }
/// FAULT 4. The stop file; the block with our exit is dropped by the chain: the exit goes out again within seconds and the program ends clean
#[test] #[ignore] fn f04_the_exits_block_is_dropped() { life("fork", false, |dir, net, mut a| {
    net.lock().unwrap().want_fork = true;
    std::fs::write(format!("{dir}/STOP"), "").unwrap();
    wait("the exit in the dropped block", 30, || net.lock().unwrap().forked > 0);
    let s = slot(net); let o = out_after(net, s, 100); let c = ended(&mut a, 100);
    println!("out for good {o:?} slots after the dropped block; ended {c:?}, clean {}", clean(net));
    for v in journal(dir).iter().filter(|v| ["leaving", "ours landed", "our exit is not confirmed: it goes out again", "exit sent again", "deposit closed", "exit record", "end"].contains(&v["ev"].as_str().unwrap_or(""))) { println!("  {}", v.to_string().chars().take(300).collect::<String>()); }
    assert!(o.is_some_and(|o| o < 25) && c.is_some_and(|c| c.success()) && clean(net));
}); }
/// FAULT 5. `lpbot send-back` on a terminal: refused with a deposit open and with a wrong second address; then everything but the fee arrives, once
#[test] #[ignore] fn f05_send_back() { life("back", false, |dir, net, mut a| {
    let to = b58(&pkof(&key(77))); let cfg = format!("{dir}/lpbot.toml");
    // a terminal of its own (`script`), and the owner's fingers
    let type_in = |lines: &[&str], n: &str| -> (bool, String) {
        let mut c = std::process::Command::new("script").args(["-qefc", &format!("{} send-back --config {cfg} --to {to} --out {dir}/out", bin()), &format!("{dir}/tty{n}.log")]).current_dir(dir).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn().unwrap();
        let mut i = c.stdin.take().unwrap();
        let t = Instant::now(); let seen = |w: &str| std::fs::read_to_string(format!("{dir}/tty{n}.log")).unwrap_or_default().contains(w);
        for (l, w) in lines.iter().zip(["Type the address again", "passphrase"]) { while !seen(w) && t.elapsed().as_secs() < 40 && c.try_wait().unwrap().is_none() { std::thread::sleep(Duration::from_millis(50)); } std::thread::sleep(Duration::from_millis(300)); let _ = i.write_all(format!("{l}\n").as_bytes()); }
        let ok = c.wait().unwrap().success(); (ok, std::fs::read_to_string(format!("{dir}/tty{n}.log")).unwrap_or_default())
    };
    let pass = "a passphrase only for this test";
    let (ok, t) = type_in(&[&to, pass], "0"); println!("---- while the program runs\n{t}"); assert!(!ok && t.contains("RUNNING"));
    a.0.kill().unwrap(); a.0.wait().unwrap();
    let (ok, t) = type_in(&[&to, pass], "1"); println!("---- with a deposit open\n{t}"); assert!(!ok && t.contains("a deposit is open") && t.contains("nothing is sent"));
    let mut b = start(dir, 2, false); wait("found again", 30, || journal(dir).iter().any(|v| v["ev"] == "deposit found at the start")); op_out(net); std::thread::sleep(Duration::from_secs(9)); std::fs::write(format!("{dir}/STOP"), "").unwrap(); assert!(ended(&mut b, 60).unwrap().success() && clean(net));
    let me = net.lock().unwrap().m.me; let have = net.lock().unwrap().m.sim.lam(&me);
    let other = b58(&pkof(&key(78)));
    let (ok, t) = type_in(&[&other, pass], "2"); println!("---- another address the second time\n{t}"); assert!(!ok && t.contains("not the same address"));
    assert_eq!(net.lock().unwrap().m.sim.lam(&me), have);
    let (ok, t) = type_in(&[&to, "a wrong passphrase, much too wrong"], "3"); assert!(!ok, "{t}"); assert_eq!(net.lock().unwrap().m.sim.lam(&me), have);
    let (ok, t) = type_in(&[&to, pass], "4"); println!("---- the right one\n{t}");
    let n = net.lock().unwrap(); println!("wallet {} -> {}, the owner's address {}", have, n.m.sim.lam(&me), n.m.sim.lam(&pkof(&key(77))));
    assert!(ok && t.contains("DONE")); assert_eq!((n.m.sim.lam(&me), n.m.sim.lam(&pkof(&key(77)))), (0, have - 10_000));
    // the key and the passphrase stand nowhere
    let mut sec = key(1).to_bytes().to_vec(); sec.extend(me); let (k58, raw) = (bs58::encode(&sec).into_string(), bs58::encode(key(1).to_bytes()).into_string());
    for f in std::fs::read_dir(dir).unwrap().chain(std::fs::read_dir(format!("{dir}/out")).unwrap()).flatten().filter(|f| f.path().is_file()) { let t = String::from_utf8_lossy(&std::fs::read(f.path()).unwrap()).to_string(); assert!(!t.contains(&k58) && !t.contains(&raw) && !t.contains(pass), "{:?}", f.path()); }
}); }
/// FAULT 9. He leaves, the first copies are lost, and the machine's clock is set back by a minute at that moment. Needs LPBOT_SHIM
#[test] #[ignore] fn f09_the_clock_is_set_back() { life("clock", false, |dir, net, _a| {
    if std::env::var("LPBOT_SHIM").is_err() { panic!("LPBOT_SHIM=.../shim.so is needed"); }
    net.lock().unwrap().lose = true;
    let s = op_out(net); std::thread::sleep(Duration::from_millis(100)); std::fs::write(format!("{dir}/shift"), "-60").unwrap();
    std::thread::sleep(Duration::from_millis(500)); net.lock().unwrap().lose = false;
    let o = out_after(net, s, 100); println!("clock set back by 60 s, {} copies lost: out {o:?} slots after he left", net.lock().unwrap().lost);
    assert!(o.is_some_and(|o| o < 15));
}); }
/// FAULT 10a. The ledger is broken and a deposit is open: the start in the old folder says what to do, a new folder finds the deposit and leaves it
#[test] #[ignore] fn f10_the_ledger_is_broken() { life("ledger", false, |dir, net, mut a| {
    a.0.kill().unwrap(); a.0.wait().unwrap();
    std::fs::write(format!("{dir}/out/ledger.json"), "").unwrap();
    let mut b = start(dir, 2, false); assert!(!ended(&mut b, 20).unwrap().success());
    let t = std::fs::read_to_string(format!("{dir}/stdout2.log")).unwrap(); println!("{t}"); assert!(t.contains("START NOW") && t.contains("--new-test"));
    // what START.md says: check, then the stop file and a new folder
    let (cfg, out) = (format!("{dir}/lpbot.toml"), format!("{dir}/out"));
    let (_, t) = tell(dir, &["check", "--config", &cfg, "--secs", "2", "--out", &out]); println!("{}", t.lines().filter(|l| l.contains("FAIL") || l.contains("START NOW") || l.contains("NEW folder")).collect::<Vec<_>>().join("\n"));
    assert!(t.contains("START NOW, A DEPOSIT IS OPEN") && t.contains("NEW folder"));
    std::fs::write(format!("{dir}/STOP"), "").unwrap();
    let mut c = begin(dir, 3, "test2", true, false); let s = slot(net);
    let o = out_after(net, s, 60); let e = ended(&mut c, 90); println!("the new folder: out {o:?} slots after its start; ended {e:?}");
    assert!(o.is_some() && e.is_some_and(|e| e.success()) && clean(net));
}); }
/// FAULT 11. The window is closed: SIGHUP, more than once, and the terminal is gone. It leaves and ends by itself
#[test] #[ignore] fn f11_the_window_is_closed() { life("hup", true, |_, net, mut a| {
    drop(a.0.stdout.take()); drop(a.0.stderr.take());
    for _ in 0..3 { signal(&a, "-HUP"); std::thread::sleep(Duration::from_millis(300)); }
    let s = slot(net); let o = out_after(net, s, 60); let c = ended(&mut a, 60);
    println!("SIGHUP: out {o:?} slots later, ended {c:?}, clean {}", clean(net));
    assert!(o.is_some() && c.is_some_and(|c| c.success()) && clean(net));
}); }
/// FAULT 12. `check` with an env line that is none, with the example's stop file, with a stop file in a folder that does not exist
#[test] #[ignore] fn f12_check_and_the_config() { life("config", false, |dir, net, _a| {
    let cfg = std::fs::read_to_string(format!("{dir}/lpbot.toml")).unwrap(); let _ = net;
    std::fs::write(format!("{dir}/bad.env"), "GOOD=1\nTHIS-IS-A-SECRET no equal sign\n").unwrap();
    std::fs::write(format!("{dir}/a.toml"), format!("env_file = \"{dir}/bad.env\"\n{cfg}")).unwrap();
    let (ok, t) = tell(dir, &["check", "--config", &format!("{dir}/a.toml"), "--secs", "1"]); println!("{t}"); assert!(!ok && !t.contains("SECRET") && t.contains("line 2"));
    for (p, want) in [("/PATH/TO/LPBOT_STOP", "still /PATH/TO/LPBOT_STOP"), ("/no/such/folder/STOP", "does not exist")] {
        std::fs::write(format!("{dir}/b.toml"), cfg.replace(&format!("{dir}/STOP"), p)).unwrap();
        let (_, t) = tell(dir, &["check", "--config", &format!("{dir}/b.toml"), "--secs", "1"]); let l: Vec<&str> = t.lines().filter(|l| l.contains("stop")).collect(); println!("{l:?}");
        assert!(t.lines().any(|l| l.starts_with(" FAIL ") && l.contains(want)), "{t}");
    }
}); }
/// FAULT 14a. A second program with the same wallet and another folder: refused
#[test] #[ignore] fn f14_two_folders_one_wallet() { life("two", false, |dir, _, _a| {
    let mut b = begin(dir, 2, "other", true, false); let c = ended(&mut b, 15);
    let t = std::fs::read_to_string(format!("{dir}/stdout2.log")).unwrap(); println!("the second one: {c:?} {t}");
    assert!(c.is_some_and(|c| !c.success()) && t.contains("RUNNING with this wallet"));
}); }
/// FAULT 14b, one step further. BOTH nodes stand still behind our entry and the stream is silent: nobody can know, so the program goes on looking,
/// and when the nodes are well again it finds the deposit and leaves
#[test] #[ignore] fn f14_nobody_knows() { nobody("nobody", true) }
/// the same without the stop file: a crash, the owner starts again at once, and both nodes hang
#[test] #[ignore] fn f14_nobody_knows_after_a_crash() { nobody("nobody2", false) }
fn nobody(name: &str, file: bool) { life(name, false, |dir, net, mut a| {
    a.0.kill().unwrap(); a.0.wait().unwrap();
    if file { std::fs::write(format!("{dir}/STOP"), "").unwrap(); }
    { let mut n = net.lock().unwrap(); let (s, b) = (n.slot - 900, n.bh); n.stale = Some((s, b)); n.stale2 = true; n.hide = true; n.silent = true; }
    let mut b = start(dir, 2, false); let early = ended(&mut b, 90);
    println!("both nodes stand still: after 90 s it {}, {} provider tokens of ours are in the pool", if early.is_some() { "HAD ENDED" } else { "was still looking" }, lp(net));
    net.lock().unwrap().silent = false; if !file { std::thread::sleep(Duration::from_secs(4)); } // the stream first: a silent one is a reason to leave
    { let mut n = net.lock().unwrap(); n.stale = None; n.stale2 = false; n.hide = false; }
    let mut s = slot(net);
    if !file && early.is_none() { // no stop file, the operator is still in: it is found and held again, and left when he leaves
        wait("the deposit is found again", 60, || journal(dir).iter().any(|v| v["ev"] == "deposit found at the start")); println!("found {} slots after the nodes are well", slot(net) - s);
        std::thread::sleep(Duration::from_secs(8)); assert!(lp(net) > 0, "it is held"); s = op_out(net);
    }
    let o = if early.is_none() { out_after(net, s, 60) } else { None };
    if !file { std::thread::sleep(Duration::from_secs(8)); signal(&b, "-INT"); }
    let e = ended(&mut b, 120);
    let t = std::fs::read_to_string(format!("{dir}/stdout2.log")).unwrap();
    println!("the nodes are well again: out {o:?} slots later, ended {e:?}\n{}", t.lines().take(6).collect::<Vec<_>>().join("\n"));
    assert!(early.is_none() && o.is_some() && e.is_some() && clean(net) && (!file || t.contains("IT IS NOT KNOWN WHETHER A DEPOSIT IS OPEN")));
    // and the count is right in the end: one deposit, with the wallet's own result
    let l: Value = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/out/ledger.json")).unwrap()).unwrap();
    let got = { let n = net.lock().unwrap(); n.m.sim.lam(&n.m.me) as i64 - 2_150_000_000 };
    println!("the ledger: {} deposit(s), {} lamports; the wallet: {got}", l["deposits"], l["realized"]);
    assert!(l["deposits"] == 1 && l["realized"].as_i64() == Some(got) && l["open"].as_array().unwrap().is_empty() && l["unsettled"].as_array().unwrap().is_empty(), "{l}");
}); }
/// FAULT 14b. The program was killed with a deposit open, the stop file is there, and the first node hangs behind our entry: "No deposit is open" would
/// be a guess. The start goes on, finds the deposit through the other node and leaves it
#[test] #[ignore] fn f14_the_stop_file_and_a_node_that_lags() { life("lag", false, |dir, net, mut a| {
    a.0.kill().unwrap(); a.0.wait().unwrap();
    std::fs::write(format!("{dir}/STOP"), "").unwrap();
    { let mut n = net.lock().unwrap(); let (s, b) = (n.slot - 900, n.bh); n.stale = Some((s, b)); n.hide = true; }
    let mut b = start(dir, 2, false); let s = slot(net); let o = out_after(net, s, 60); let e = ended(&mut b, 120);
    let t = std::fs::read_to_string(format!("{dir}/stdout2.log")).unwrap();
    println!("out {o:?} slots after the start, ended {e:?}\n{}", t.lines().take(6).collect::<Vec<_>>().join("\n"));
    assert!(o.is_some() && clean(net) && !t.contains("No deposit is open: "));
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
    let net: N = Arc::new(Mutex::new(Net { m, slot, idx: 0, n: 0, feed: tx.clone(), left_at: None, exit_us: vec![], got: vec![], bh: [9; 32], silent: false, hist: vec![], asked: Default::default(), bhs: Default::default(), stale: None, dead: 0, fork: None, forked: 0, want_fork: false, stale2: false, hide: false, lose: false, lost: 0, bht: Default::default() }));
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
    let a = begin(&dir, 1, "out", true, piped);
    wait("the program runs", 30, || std::path::Path::new(&format!("{dir}/out/status.txt")).exists());
    std::thread::sleep(Duration::from_millis(1500));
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
    wait("our deposit is in", 90, || journal(&dir).iter().any(|v| v["ev"] == "ours landed" && v["phase"] == "open"));
    fast.store(false, std::sync::atomic::Ordering::Relaxed);
    std::thread::sleep(Duration::from_secs(4));
    assert!(lp(&net) > 0);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| what(&dir, &net, a)));
    end.store(true, std::sync::atomic::Ordering::Relaxed); let _ = th.join();
    for (n, f) in ["stdout1.log", "stdout2.log", "stdout3.log"].iter().enumerate() { if let Ok(t) = std::fs::read_to_string(format!("{dir}/{f}")) { if !t.trim().is_empty() { println!("---- start {}\n{}", n + 1, t.lines().filter(|l| !l.starts_with("  ") || l.contains("DEPOSIT")).take(30).collect::<Vec<_>>().join("\n")); } } }
    if let Err(e) = r { std::panic::resume_unwind(e); }
}
