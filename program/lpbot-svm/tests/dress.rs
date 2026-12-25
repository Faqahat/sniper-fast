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

struct Net { m: Market, slot: u64, idx: u64, n: u32, feed: tokio::sync::broadcast::Sender<Vec<u8>>, left_at: Option<Instant>, exit_us: Vec<f64>, got: Vec<(String, bool)>, bh: [u8; 32], silent: bool, hist: Vec<Value>, asked: std::collections::BTreeMap<String, u32> }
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
    fn answer(&mut self, q: &Value) -> Value {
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
                let r = self.run(&raw);
                self.got.push((bs58::encode(&raw[1..65]).into_string(), r.err.is_none()));
                json!(bs58::encode(&raw[1..65]).into_string())
            }
            m => { println!("the node was asked for {m}"); Value::Null }
        }
    }
}
type N = Arc<Mutex<Net>>;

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
async fn rpc_server(l: tokio::net::TcpListener, net: N) {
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
                let r = match serde_json::from_slice::<Value>(&body) { Ok(q) => { let v = net.lock().unwrap().answer(&q); json!({"jsonrpc": "2.0", "id": q["id"], "result": v}).to_string() } Err(_) => "{}".into() };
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

/// the operator takes his liquidity out
#[test]
#[ignore]
fn dress_rehearsal() { rehearse("he-leaves", Mode::Leaves); }
/// a holder of one of his equal bags sells it while the operator's pool stays open (uFXk2XvX, 23 Dec)
#[test]
#[ignore]
fn dress_rehearsal_dump() { rehearse("dump", Mode::Dump); }
/// both streams fall silent while the deposit is open (24 Dec, 69 seconds), and stay silent: out within seconds, all of it confirmed by the node
#[test]
#[ignore]
fn dress_rehearsal_dead_streams() { rehearse("dead", Mode::Dead); }
/// stopped for good with a deposit open: the program is killed, and the next start only leaves
#[test]
#[ignore]
fn dress_rehearsal_stopped_for_good() { rehearse("stopped", Mode::Stopped); }
#[derive(Clone, Copy, PartialEq)]
enum Mode { Leaves, Dump, Dead, Stopped }
fn rehearse(name: &str, mode: Mode) {
    let dump = mode == Mode::Dump;
    let dir = format!("{}/{name}", std::env::var("LPBOT_DIR").expect("LPBOT_DIR"));
    let _ = std::fs::remove_dir_all(format!("{dir}/out")); let _ = std::fs::remove_file(format!("{dir}/STOP"));
    std::fs::create_dir_all(&dir).unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap();
    let (tx, _keep) = tokio::sync::broadcast::channel(100_000);
    let mut m = Market::new(1_031, 8_421, 3 * SOL);
    let (coin, bagk) = (m.coin, pkof(&key(5)));
    m.sim.fund(&bagk, SOL); m.sim.token(&ata(&bagk, &coin, &TOKEN_2022), &coin, &bagk, BAGC, None); m.sim.token(&ata(&bagk, &wsol(), &arbx::pda::TOKEN_PROGRAM), &wsol(), &bagk, SOL, None);
    let w0 = m.sim.lam(&m.me);
    let (me, slot) = (m.me, m.slot);
    let net: N = Arc::new(Mutex::new(Net { m, slot, idx: 0, n: 0, feed: tx.clone(), left_at: None, exit_us: vec![], got: vec![], bh: [9; 32], silent: false, hist: vec![], asked: Default::default() }));
    let (lf, lr) = rt.block_on(async { (tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(), tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap()) });
    let (pf, pr) = (lf.local_addr().unwrap().port(), lr.local_addr().unwrap().port());
    rt.spawn(feed_server(lf, tx)); rt.spawn(rpc_server(lr, net.clone()));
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
rpc_backup_url = "http://127.0.0.1:{pr}"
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
url = "http://127.0.0.1:{pr}"
[[live.send]]
name = "node-b"
kind = "rpc"
url = "http://127.0.0.1:{pr}"
"#, b58(&me), if mode == Mode::Dump { "30.0" } else { "5.0" })).unwrap();
    { // without --new-test there is no first start
        let mut x = start(&dir, 0, false); assert!(!x.0.wait().unwrap().success());
        let t = std::fs::read_to_string(format!("{dir}/stdout0.log")).unwrap(); println!("without --new-test: {}", t.trim()); assert!(t.contains("--new-test"));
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
        n.slot += 1; n.idx = 0; i += 1; let s = n.slot; n.m.sim.slot(s, 1_797_000_000 + (i / 5) as i64); n.bh = [(i % 250) as u8 + 1; 32];
        if n.left_at.is_none() && i % 12 == 0 { let b = n.high(); n.swap(12 * SOL, b); }
        if i % 3 == 0 { n.norm(SOL / 50); }
    } }) };
    wait("our deposit is in", 90, || journal(&dir).iter().any(|v| v["ev"] == "ours landed" && v["phase"] == "open"));
    fast.store(false, std::sync::atomic::Ordering::Relaxed);
    std::thread::sleep(Duration::from_secs(5));
    println!("{}", std::fs::read_to_string(format!("{dir}/out/status.txt")).unwrap());
    // killed without warning, and started again
    a.0.kill().unwrap(); a.0.wait().unwrap();
    if mode == Mode::Stopped { std::fs::write(format!("{dir}/out/STOPPED_FOR_GOOD.txt"), "written by the rehearsal\n").unwrap(); net.lock().unwrap().left_at = Some(Instant::now()); }
    let mut b = start(&dir, 2, false);
    wait("the deposit is found again", 30, || journal(&dir).iter().any(|v| v["ev"] == "deposit found at the start"));
    if mode != Mode::Stopped { std::thread::sleep(Duration::from_secs(4)); }
    println!("{}", std::fs::read_to_string(format!("{dir}/out/status.txt")).unwrap());
    if mode == Mode::Leaves { // the owner's check, beside the running program
        let o = std::process::Command::new(std::env::var("LPBOT_BIN").unwrap()).args(["check", "--config", &format!("{dir}/lpbot.toml"), "--secs", "4"]).output().unwrap();
        println!("---- lpbot check\n{}{}----", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        assert!(o.status.success() && !String::from_utf8_lossy(&o.stdout).contains(" FAIL "));
    }
    // he leaves
    if mode == Mode::Dead { let mut n = net.lock().unwrap(); n.silent = true; n.left_at = Some(Instant::now()); }
    if matches!(mode, Mode::Leaves | Mode::Dump) {
        let mut n = net.lock().unwrap();
        let (o, side) = (n.m.op, n.m.side.clone());
        let lp = n.m.sim.tokens(&ata(&o, &side.lp_mint, &TOKEN_2022));
        n.left_at = Some(Instant::now());
        if dump { let nm = n.m.norm.clone(); n.by(5, vec![ix::sell_v2(&nm, bagk, ix::buyback(0), BAGC, 1)]); } else { n.by(2, vec![ix::withdraw(&side, o, lp, 0, 0)]); }
    }
    wait("the deposit is closed", 30, || journal(&dir).iter().any(|v| v["ev"] == "deposit closed"));
    if mode != Mode::Stopped { std::thread::sleep(Duration::from_secs(8)); std::fs::write(format!("{dir}/STOP"), "").unwrap(); } // the emptied accounts first
    let t = Instant::now();
    let code = loop { if let Some(c) = b.0.try_wait().unwrap() { break c; } assert!(t.elapsed().as_secs() < 60, "it does not stop"); std::thread::sleep(Duration::from_millis(20)); };
    end.store(true, std::sync::atomic::Ordering::Relaxed); th.join().unwrap();
    let n = net.lock().unwrap();
    let mut us = n.exit_us.clone(); us.sort_by(|a, b| a.total_cmp(b));
    println!("the program ended {:.1} s after it was told to; the node was asked: {:?}", t.elapsed().as_secs_f64(), n.asked);
    println!("from the {} put on the feed (its execution in the simulator included) to our first exit at the sender: {:.0} us; all {} sends of the exit: up to {:.0} us", match mode { Mode::Dump => "bag's sale", Mode::Dead => "last message (silence)", Mode::Stopped => "restart", Mode::Leaves => "withdrawal" }, us[0], us.len(), us[us.len() - 1]);
    println!("transactions of ours that reached the network: {} landed, {} failed", n.got.iter().filter(|x| x.1).count(), n.got.iter().filter(|x| !x.1).count());
    let gain = n.m.sim.lam(&me) as i64 - w0 as i64;
    println!("the wallet: {:+} lamports; exit code {code}", gain);
    for v in journal(&dir).iter().filter(|v| ["start", "decision", "entry sent", "ours landed", "deposit found at the start", "sign", "equal bags", "accounts read", "programs", "leaving", "deposit closed", "stop", "end"].contains(&v["ev"].as_str().unwrap_or(""))) { println!("  {v}"); }
    for k in [ata(&me, &n.m.side.lp_mint, &TOKEN_2022), ata(&me, &n.m.coin, &TOKEN_2022)] { assert!(n.m.sim.get(&k).is_none(), "a token account is left"); }
    assert!(code.success() && gain.abs() < if dump { 100_000_000 } else { 15_000_000 });
    let rec: Vec<Value> = std::fs::read_to_string(format!("{dir}/out/exits.jsonl")).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    println!("{}", rec[0]);
    assert_eq!(rec.len(), 1); assert!((rec[0]["wallet_sol"].as_f64().unwrap() * 1e9 - gain as f64).abs() < 1.5, "the record is the wallet's own number");
    let led: Value = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/out/ledger.json")).unwrap()).unwrap();
    assert!((led["deposits"] == 1) && led["realized"].as_i64().unwrap() == gain && led["open"].as_array().unwrap().is_empty() && led["unsettled"].as_array().unwrap().is_empty(), "{led}");
    println!("{}", std::fs::read_to_string(format!("{dir}/stdout2.log")).unwrap());
    if mode == Mode::Stopped { // and a third start does nothing at all, without asking for the key
        drop(n);
        // (the chain goes on: nodes that stand still are no proof that nothing is open, and the program would go on looking)
        let go = net.clone(); std::thread::spawn(move || loop { std::thread::sleep(Duration::from_millis(216)); go.lock().unwrap().slot += 1; });
        let mut x = start(&dir, 3, false); assert!(!x.0.wait().unwrap().success());
        let t = std::fs::read_to_string(format!("{dir}/stdout3.log")).unwrap(); println!("third start: {}", t.trim()); assert!(t.contains("nothing is started"));
    }
    if mode == Mode::Stopped { return; }
    let why = journal(&dir).iter().find(|v| v["ev"] == "leaving").unwrap()["why"].to_string();
    assert!(why.contains(match mode { Mode::Dump => "equal bags", Mode::Dead => "the feed is silent", _ => "operator left" }), "{why}");
}

/// WATCH AS IT WILL RUN: the real program on a (mock) live feed that brings a recorded day, two connections at once
///   LPBOT_LINES=…/ex/20261223_0350.jsonl
#[test]
#[ignore]
fn watch_on_a_recorded_feed() {
    let dir = std::env::var("LPBOT_DIR").expect("LPBOT_DIR");
    let _ = std::fs::remove_dir_all(format!("{dir}/watch"));
    std::fs::create_dir_all(&dir).unwrap();
    let file = std::env::var("LPBOT_LINES").expect("LPBOT_LINES");
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap();
    let l = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
    let port = l.local_addr().unwrap().port();
    let sent = Arc::new(std::sync::atomic::AtomicU64::new(0));
    {
        let sent = sent.clone();
        rt.spawn(async move { while let Ok((s, _)) = l.accept().await {
            let (file, sent) = (file.clone(), sent.clone());
            tokio::spawn(async move {
                let Ok(mut c) = h2::server::Builder::new().initial_window_size(1 << 20).handshake::<_, bytes::Bytes>(s).await else { return };
                while let Some(Ok((req, mut resp))) = c.accept().await {
                    let (file, sent) = (file.clone(), sent.clone());
                    tokio::spawn(async move {
                        let _body = req.into_body();
                        let mut st = resp.send_response(http::Response::builder().status(200).header("content-type", "application/grpc").body(()).unwrap(), false).unwrap();
                        let (tx, mut rx) = tokio::sync::mpsc::channel::<Vec<u8>>(1_000);
                        std::thread::spawn(move || {
                            use std::io::BufRead;
                            for l in std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(&file).unwrap()).lines() {
                                let v: Value = serde_json::from_str(&l.unwrap()).unwrap();
                                let evs: Vec<Vec<u8>> = v["ev"].as_array().unwrap().iter().filter_map(|e| base64::engine::general_purpose::STANDARD.decode(e.as_str()?).ok()).filter(|e| e.len() > 200).collect();
                                let mut u = synth(v["s"].as_u64().unwrap(), v["i"].as_u64().unwrap(), arbx::tx::pk(v["signers"][0].as_str().unwrap()), true, None, 5_000, &[], &evs);
                                u.transaction.as_mut().unwrap().signature = bs58::decode(v["sig"].as_str().unwrap()).into_vec().unwrap();
                                let mut b = SubscribeUpdate { transaction: Some(u), ..Default::default() }.encode_to_vec();
                                let mut f = vec![0u8]; f.extend((b.len() as u32).to_be_bytes()); f.append(&mut b);
                                if tx.blocking_send(f).is_err() { return; }
                            }
                        });
                        while let Some(b) = rx.recv().await {
                            st.reserve_capacity(b.len());
                            while st.capacity() < b.len() { if !matches!(std::future::poll_fn(|cx| st.poll_capacity(cx)).await, Some(Ok(_))) { return; } }
                            if st.send_data(bytes::Bytes::from(b), false).is_err() { return; }
                            sent.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        }
                        std::future::pending::<()>().await;
                    });
                }
            });
        } });
    }
    std::fs::write(format!("{dir}/watch.toml"), format!("[[feed]]\nname = \"a\"\nkind = \"yellowstone-tx\"\nurl = \"http://127.0.0.1:{port}\"\n[[feed]]\nname = \"b\"\nkind = \"yellowstone-tx\"\nurl = \"http://127.0.0.1:{port}\"\n")).unwrap();
    let mut c = Child(std::process::Command::new(std::env::var("LPBOT_BIN").unwrap()).args(["watch", "--feed", &format!("{dir}/watch.toml"), "--out", &format!("{dir}/watch")]).spawn().unwrap());
    let (mut last, mut still) = (0, 0);
    while still < 16 { std::thread::sleep(Duration::from_millis(500)); let n = sent.load(std::sync::atomic::Ordering::Relaxed); if n == last && n > 0 { still += 1; } else { still = 0; } last = n; }
    println!("{last} messages over two connections\n{}", std::fs::read_to_string(format!("{dir}/watch/status.txt")).unwrap());
    let mem = std::fs::read_to_string(format!("/proc/{}/status", c.0.id())).unwrap_or_default();
    println!("{}", mem.lines().find(|l| l.starts_with("VmHWM")).unwrap_or("?"));
    std::process::Command::new("kill").args(["-INT", &c.0.id().to_string()]).status().unwrap();
    assert!(c.0.wait().unwrap().success());
    println!("journal {} bytes", std::fs::metadata(format!("{dir}/watch/journal.jsonl")).unwrap().len());
}
