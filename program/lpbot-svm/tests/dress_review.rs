//! THE DRESS REHEARSAL: the real `lpbot` program (release build, its own process) against a whole network on 127.0.0.1: a Yellowstone feed, an
//! RPC node and a sender, all backed by the real PumpSwap program in the simulator. Strangers trade, an operator opens a pool, the program
//! enters, is killed without warning, starts again, finds its deposit, the operator leaves, it gets out, the stop file ends it.
//!   LPBOT_BIN=…/release/lpbot LPBOT_DIR=/some/folder cargo test --test dress -- --ignored --nocapture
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

struct Net { m: Market, slot: u64, idx: u64, n: u32, feed: tokio::sync::broadcast::Sender<Vec<u8>>, left_at: Option<Instant>, exit_us: Vec<f64>, got: Vec<(String, bool)>, bh: [u8; 32], silent: bool, hist: Vec<Value>, asked: std::collections::BTreeMap<String, u32>, bhs: std::collections::HashMap<[u8; 32], u64>, stale: Option<(u64, [u8; 32])>, dead: u32, fork: Option<Instant>, forked: u32, want_fork: bool }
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
        if let (Some((s, b)), true) = (self.stale, first) { match q["method"].as_str().unwrap_or("") {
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
fn start(dir: &str, n: u32, new: bool) -> Child {
    let log = std::fs::File::create(format!("{dir}/stdout{n}.log")).unwrap();
    let mut c = std::process::Command::new(std::env::var("LPBOT_BIN").expect("LPBOT_BIN"));
    c.args(["live", "--config", &format!("{dir}/lpbot.toml"), "--out", &format!("{dir}/out"), "--start-live", "--max-sol", "2"]).args(if new { vec!["--new-test"] } else { vec![] }).current_dir(dir).stdin(std::process::Stdio::piped()).stdout(log.try_clone().unwrap()).stderr(log);
    let mut c = c.spawn().unwrap();
    c.stdin.take().unwrap().write_all(b"a passphrase only for this test\n").unwrap();
    Child(c)
}
fn journal(dir: &str) -> Vec<Value> { std::fs::read_to_string(format!("{dir}/out/journal.jsonl")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect() }
fn wait(what: &str, secs: u64, f: impl Fn() -> bool) { let t = Instant::now(); while !f() { assert!(t.elapsed().as_secs() < secs, "waited {secs} s for: {what}"); std::thread::sleep(Duration::from_millis(5)); } println!("{:6.1} s  {what}", t.elapsed().as_secs_f64()); }


#[test] #[ignore] fn stale_node() { go("stale", What::Stale); }
#[test] #[ignore] fn disk_full() { go("full", What::Full); }
#[test] #[ignore] fn check_with_a_deposit() { go("check", What::Check); }
#[test] #[ignore] fn hangup() { go("hup", What::Hup); }
#[test] #[ignore] fn dropped_block_at_the_end() { go("fork", What::Fork); }
#[derive(Clone, Copy, PartialEq)] enum What { Stale, Full, Check, Hup, Fork }
fn lp(net: &N) -> u64 { let n = net.lock().unwrap(); n.m.sim.tokens(&ata(&n.m.me, &n.m.side.lp_mint, &TOKEN_2022)) }
fn op_out(net: &N) { let mut n = net.lock().unwrap(); let (o, side) = (n.m.op, n.m.side.clone()); let l = n.m.sim.tokens(&ata(&o, &side.lp_mint, &TOKEN_2022)); n.left_at = Some(Instant::now()); n.by(2, vec![ix::withdraw(&side, o, l, 0, 0)]); }
fn go(name: &str, what: What) {
    let dir = format!("{}/{name}", std::env::var("LPBOT_DIR").expect("LPBOT_DIR"));
    let _ = std::fs::remove_dir_all(format!("{dir}/out")); let _ = std::fs::remove_file(format!("{dir}/STOP"));
    std::fs::create_dir_all(&dir).unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap();
    let (tx, _keep) = tokio::sync::broadcast::channel(100_000);
    let mut m = Market::new(1_031, 8_421, 2_150_000_000);
    let (coin, bagk) = (m.coin, pkof(&key(5)));
    m.sim.fund(&bagk, SOL); m.sim.token(&ata(&bagk, &coin, &TOKEN_2022), &coin, &bagk, BAGC, None); m.sim.token(&ata(&bagk, &wsol(), &arbx::pda::TOKEN_PROGRAM), &wsol(), &bagk, SOL, None);
    let w0 = m.sim.lam(&m.me);
    let (me, slot) = (m.me, m.slot);
    let net: N = Arc::new(Mutex::new(Net { m, slot, idx: 0, n: 0, feed: tx.clone(), left_at: None, exit_us: vec![], got: vec![], bh: [9; 32], silent: false, hist: vec![], asked: Default::default(), bhs: Default::default(), stale: None, dead: 0, fork: None, forked: 0, want_fork: false }));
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
    { // without --new-test there is no first start
        let mut x = start(&dir, 0, false); assert!(!x.0.wait().unwrap().success());
        let t = std::fs::read_to_string(format!("{dir}/stdout0.log")).unwrap(); println!("without --new-test: {}", t.trim()); let _ = t;
    }
    let mut a = start(&dir, 1, true);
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
    println!("in: {} provider tokens", lp(&net));
    let status = || std::fs::read_to_string(format!("{dir}/out/status.txt")).unwrap_or_default().lines().filter(|l| l.contains("LIVE") || l.contains("DEPOSIT") || l.contains("THE TEST")).collect::<Vec<_>>().join("\n");
    match what {
        What::Stale => {
            { let mut n = net.lock().unwrap(); let (s, b) = (n.slot, n.bh); n.stale = Some((s, b)); println!("the first node hangs at slot {s}; the second one is healthy"); }
            std::thread::sleep(Duration::from_secs(40));
            println!("40 s later: {}", status());
            op_out(&net); let t = Instant::now(); { let n = net.lock().unwrap(); println!("the operator leaves at slot {}", n.slot); }
            for _ in 0..6 { std::thread::sleep(Duration::from_secs(10)); let n = net.lock().unwrap(); println!("{:.0} s after he left: {} exits arrived with a dead blockhash, {} ran; our provider tokens still in: {}", t.elapsed().as_secs_f64(), n.dead, n.exit_us.len() - n.dead as usize, n.m.sim.tokens(&ata(&n.m.me, &n.m.side.lp_mint, &TOKEN_2022)) > 0); }
            println!("{}", status()); println!("stopped file: {:?}", std::fs::read_to_string(format!("{dir}/out/STOPPED_FOR_GOOD.txt")).ok().map(|s| s.lines().next().unwrap().to_string()));
            net.lock().unwrap().stale = None; wait("out after the first node is healthy again", 60, || lp(&net) == 0);
        }
        What::Full => {
            use std::os::unix::process::ExitStatusExt;
            println!("no file can grow any more: {:?}", std::process::Command::new("prlimit").args(["--pid", &a.0.id().to_string(), "--fsize=0:0"]).status());
            let t = Instant::now();
            let c = loop { if let Some(c) = a.0.try_wait().unwrap() { break Some(c); } if t.elapsed().as_secs() > 60 { break None; } std::thread::sleep(Duration::from_millis(20)); };
            println!("disk full: the program ended after {:.1} s: {c:?} signal {:?}; provider tokens in the pool still ours: {}; exits sent: {}", t.elapsed().as_secs_f64(), c.and_then(|c| c.signal()), lp(&net), net.lock().unwrap().got.len());
            println!("its last words: {}", std::fs::read_to_string("/home/it/sniper-data/lpbot2-review/full_words.log").unwrap().lines().rev().take(6).collect::<Vec<_>>().join(" | "));
            std::thread::sleep(Duration::from_secs(3)); println!("3 s later: provider tokens {}", lp(&net));
        }
        What::Check => {
            a.0.kill().unwrap(); a.0.wait().unwrap();
            let o = std::process::Command::new(std::env::var("LPBOT_BIN").unwrap()).args(["check", "--config", &format!("{dir}/lpbot.toml"), "--secs", "4"]).output().unwrap();
            println!("---- lpbot check after a crash with ONE deposit open\n{}{}---- exit {:?}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr), o.status);
        }
        What::Hup => {
            println!("{}", std::fs::read_to_string(format!("/proc/{}/status", a.0.id())).unwrap().lines().filter(|l| l.starts_with("SigIgn") || l.starts_with("SigCgt")).collect::<Vec<_>>().join(" "));
            std::process::Command::new("kill").args(["-HUP", &a.0.id().to_string()]).status().unwrap();
            std::thread::sleep(Duration::from_secs(2)); println!("after SIGHUP: {:?}; provider tokens {}", a.0.try_wait().unwrap(), lp(&net));
        }
        What::Fork => {
            net.lock().unwrap().want_fork = true;
            std::fs::write(format!("{dir}/STOP"), "").unwrap();
            let t = Instant::now();
            let c = loop { if let Some(c) = a.0.try_wait().unwrap() { break Some(c); } if t.elapsed().as_secs() > 180 { break None; } std::thread::sleep(Duration::from_millis(20)); };
            println!("stop file, the exit's block was dropped: the program ended after {:.1} s with {c:?}; provider tokens still ours in the pool: {}", t.elapsed().as_secs_f64(), lp(&net));
            println!("{}", std::fs::read_to_string(format!("{dir}/stdout1.log")).unwrap().lines().rev().take(40).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n"));
            for v in journal(&dir).iter().filter(|v| !["pool", "minute", "deposit", "withdrawal", "sent"].contains(&v["ev"].as_str().unwrap_or(""))) { println!("  {}", v.to_string().chars().take(330).collect::<String>()); }
        }
    }
    end.store(true, std::sync::atomic::Ordering::Relaxed); th.join().unwrap();
    let _ = (me, w0);
}
