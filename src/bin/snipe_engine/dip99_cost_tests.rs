// dip99: WHAT ONE MORE STREAM COSTS (run by hand: the two `#[ignore]` tests in two processes, logs/scripts/cost.sh). The server replays a recorded
// tape (/data/tapes: every pump transaction of 5 minutes, its real slot, index, error and events) at its own speed over real gRPC connections, each
// transaction in the shape of a real one of its kind (testdata/mh1/live_txs: accounts, instructions, inner instructions, log lines, balances); the
// client is the engine's feed layer (`start_merged`), the pre-send engine with the re-arm on and its loop. Measured: the client's CPU time and memory
use super::*;
use super::dip99_feed_tests::Rig;
use arbx::feeds::grpc::*;
use arbx::feeds::Event;
use std::io::BufRead;
use tonic::codec::ProstCodec;
use tonic::codegen::{http, Body, BoxFuture, Context, Poll, Service, StdError};

fn b58v(s: &str) -> Vec<u8> { bs58::decode(s).into_vec().unwrap() }
fn u8s(v: &serde_json::Value) -> Vec<u8> { v.as_array().map(|a| a.iter().map(|x| x.as_u64().unwrap() as u8).collect()).unwrap_or_default() }
fn strs(v: &serde_json::Value) -> Vec<Vec<u8>> { v.as_array().map(|a| a.iter().map(|x| b58v(x.as_str().unwrap())).collect()).unwrap_or_default() }
/// a getTransaction answer as the stream's message
fn shape(v: &serde_json::Value) -> Option<TxInfo> {
    let (t, m) = (&v["transaction"], &v["meta"]);
    let g = &t["message"];
    let bals = |x: &serde_json::Value| -> Vec<PbTokenBalance> { x.as_array().map(|a| a.iter().map(|b| PbTokenBalance { account_index: b["accountIndex"].as_u64().unwrap() as u32, mint: b["mint"].as_str().unwrap().into(),
        ui_token_amount: Some(PbUiAmount { decimals: b["uiTokenAmount"]["decimals"].as_u64().unwrap() as u32, amount: b["uiTokenAmount"]["amount"].as_str().unwrap().into() }), owner: b["owner"].as_str().unwrap_or("").into(),
        program_id: b["programId"].as_str().unwrap_or("").into() }).collect()).unwrap_or_default() };
    let u64s = |x: &serde_json::Value| -> Vec<u64> { x.as_array().map(|a| a.iter().map(|b| b.as_u64().unwrap()).collect()).unwrap_or_default() };
    Some(TxInfo { signature: b58v(t["signatures"][0].as_str()?), is_vote: false, index: 0,
        transaction: Some(PbTransaction { signatures: strs(&t["signatures"]), message: Some(PbMessage {
            header: Some(PbHeader { num_required_signatures: g["header"]["numRequiredSignatures"].as_u64()? as u32, num_readonly_signed_accounts: g["header"]["numReadonlySignedAccounts"].as_u64()? as u32,
                num_readonly_unsigned_accounts: g["header"]["numReadonlyUnsignedAccounts"].as_u64()? as u32 }),
            account_keys: strs(&g["accountKeys"]), recent_blockhash: b58v(g["recentBlockhash"].as_str()?),
            instructions: g["instructions"].as_array()?.iter().map(|i| PbIx { program_id_index: i["programIdIndex"].as_u64().unwrap() as u32, accounts: u8s(&i["accounts"]), data: b58v(i["data"].as_str().unwrap()) }).collect(),
            versioned: true, address_table_lookups: g["addressTableLookups"].as_array().map(|a| a.iter().map(|l| PbLookup { account_key: b58v(l["accountKey"].as_str().unwrap()), writable_indexes: u8s(&l["writableIndexes"]),
                readonly_indexes: u8s(&l["readonlyIndexes"]) }).collect()).unwrap_or_default(), config: None }) }),
        meta: Some(PbMeta { err: (!m["err"].is_null()).then(|| PbTxError { err: vec![8, 0, 0, 0, 5, 25, 0, 0, 0, 0x9a, 0x17, 0, 0] }), fee: m["fee"].as_u64()?, pre_balances: u64s(&m["preBalances"]), post_balances: u64s(&m["postBalances"]),
            inner_instructions: m["innerInstructions"].as_array().map(|a| a.iter().map(|g| PbInnerIxs { index: g["index"].as_u64().unwrap() as u32, instructions: g["instructions"].as_array().unwrap().iter().map(|i|
                PbInnerIx { program_id_index: i["programIdIndex"].as_u64().unwrap() as u32, accounts: u8s(&i["accounts"]), data: b58v(i["data"].as_str().unwrap()), stack_height: i["stackHeight"].as_u64().map(|x| x as u32) }).collect() }).collect()).unwrap_or_default(),
            log_messages: m["logMessages"].as_array()?.iter().map(|x| x.as_str().unwrap().to_string()).collect(), pre_token_balances: bals(&m["preTokenBalances"]), post_token_balances: bals(&m["postTokenBalances"]),
            loaded_writable_addresses: strs(&m["loadedAddresses"]["writable"]), loaded_readonly_addresses: strs(&m["loadedAddresses"]["readonly"]), compute_units_consumed: m["computeUnitsConsumed"].as_u64(), ..Default::default() }) })
}
/// one transaction of the tape: when (ns after the first slot), slot, index, signature, payer, failed, its pump events
struct Rec99 { at: u64, s: u64, i: u64, sig: Vec<u8>, payer: Vec<u8>, err: bool, ev: Vec<String> }
struct Tape { v: Vec<Rec99>, ok: Vec<TxInfo>, bad: Vec<TxInfo> }
fn tape(path: &str, secs: u64) -> Tape {
    let (mut ok, mut bad) = (Vec::new(), Vec::new());
    let mut fs: Vec<_> = std::fs::read_dir(format!("{}/testdata/mh1/live_txs", env!("CARGO_MANIFEST_DIR"))).unwrap().map(|x| x.unwrap().path()).collect(); fs.sort();
    for f in fs { let v: serde_json::Value = serde_json::from_slice(&std::fs::read(f).unwrap()).unwrap(); let r = if v.get("result").is_some() { &v["result"] } else { &v }; if let Some(t) = shape(r) { if r["meta"]["err"].is_null() { ok.push(t) } else { bad.push(t) } } }
    let p = std::process::Command::new("zcat").arg(path).stdout(std::process::Stdio::piped()).spawn().unwrap();
    let mut v: Vec<Rec99> = Vec::new();
    for l in std::io::BufReader::new(p.stdout.unwrap()).lines() {
        let j: serde_json::Value = serde_json::from_str(&l.unwrap()).unwrap();
        v.push(Rec99 { at: 0, s: j["s"].as_u64().unwrap(), i: j["i"].as_u64().unwrap(), sig: b58v(j["sig"].as_str().unwrap()), payer: b58v(j["signers"][0].as_str().unwrap()), err: !j["err"].is_null(),
            ev: j["ev"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|x| format!("Program data: {x}"))).collect()).unwrap_or_default() });
    }
    v.sort_by_key(|r| (r.s, r.i));
    let s0 = v[0].s;
    let mut max: HashMap<u64, u64> = HashMap::new(); for r in &v { let m = max.entry(r.s).or_default(); *m = (*m).max(r.i); }
    for r in v.iter_mut() { r.at = (r.s - s0) * 216_000_000 + 216_000_000 * r.i / (max[&r.s] + 1); }
    v.retain(|r| r.at < secs * 1_000_000_000);
    Tape { v, ok, bad }
}
impl Tape {
    fn info(&self, n: usize) -> TxInfo {
        let r = &self.v[n];
        let mut t = if r.err { self.bad[n % self.bad.len()].clone() } else { self.ok[n % self.ok.len()].clone() };
        (t.signature, t.index) = (r.sig.clone(), r.i);
        { let x = t.transaction.as_mut().unwrap(); x.signatures[0] = r.sig.clone(); x.message.as_mut().unwrap().account_keys[0] = r.payer.clone(); }
        let m = t.meta.as_mut().unwrap();
        m.log_messages.retain(|l| !l.starts_with("Program data: "));
        let at = m.log_messages.len() / 2; m.log_messages.splice(at..at, r.ev.iter().cloned());
        t
    }
}

#[derive(Clone)]
struct Srv { t: Arc<Tape>, t0: Arc<std::sync::OnceLock<Instant>>, calls: Arc<AtomicU64> }
type Out99<T> = std::pin::Pin<Box<dyn tokio_stream::Stream<Item = std::result::Result<T, tonic::Status>> + Send>>;
impl Srv {
    /// the n-th subscriber's copies come 0.4 ms x n later, every 5th transaction 3 ms earlier for the later ones than for the first
    fn play<T: Send + 'static>(&self, f: impl Fn(&Tape, usize) -> T + Send + 'static) -> Out99<T> {
        let k = self.calls.fetch_add(1, Ordering::SeqCst);
        let t0 = *self.t0.get_or_init(|| Instant::now() + Duration::from_secs(3));
        let (tx, rx) = tokio::sync::mpsc::channel(8192);
        let t = self.t.clone();
        tokio::spawn(async move {
            for n in 0..t.v.len() {
                let lag = if k == 0 { if n % 5 == 0 { 3_000_000 } else { 0 } } else { k * 400_000 };
                let due = t0 + Duration::from_nanos(t.v[n].at + lag);
                if due > Instant::now() + Duration::from_micros(200) { tokio::time::sleep_until(due.into()).await; }
                if tx.send(Ok(f(&t, n))).await.is_err() { return; }
            }
            tokio::time::sleep(Duration::from_secs(30)).await;
        });
        Box::pin(tokio_stream::wrappers::ReceiverStream::new(rx))
    }
}
impl tonic::server::NamedService for Srv { const NAME: &'static str = "geyser.Geyser"; }
impl tonic::server::StreamingService<SubscribeRequest> for Srv {
    type Response = SubscribeUpdate; type ResponseStream = Out99<SubscribeUpdate>; type Future = BoxFuture<tonic::Response<Self::ResponseStream>, tonic::Status>;
    fn call(&mut self, _: tonic::Request<tonic::Streaming<SubscribeRequest>>) -> Self::Future {
        let s = self.play(|t, n| SubscribeUpdate { transaction: Some(UpdateTx { slot: t.v[n].s, bank_id: 0, transaction: Some(t.info(n)) }), ..Default::default() });
        Box::pin(async move { Ok(tonic::Response::new(s)) })
    }
}
impl tonic::server::StreamingService<SubscribeDeshredRequest> for Srv {
    type Response = SubscribeUpdateDeshred; type ResponseStream = Out99<SubscribeUpdateDeshred>; type Future = BoxFuture<tonic::Response<Self::ResponseStream>, tonic::Status>;
    fn call(&mut self, _: tonic::Request<tonic::Streaming<SubscribeDeshredRequest>>) -> Self::Future {
        let s = self.play(|t, n| { let i = t.info(n); let m = i.meta.unwrap(); SubscribeUpdateDeshred { deshred_transaction: Some(DeshredTx { slot: t.v[n].s, transaction: Some(DeshredTxInfo { signature: i.signature, is_vote: false,
            transaction: i.transaction, loaded_writable_addresses: m.loaded_writable_addresses, loaded_readonly_addresses: m.loaded_readonly_addresses }) }), ..Default::default() } });
        Box::pin(async move { Ok(tonic::Response::new(s)) })
    }
}
impl<R> Service<http::Request<R>> for Srv where R: Body + Send + 'static, R::Error: Into<StdError> + Send + 'static {
    type Response = http::Response<tonic::body::BoxBody>; type Error = std::convert::Infallible; type Future = BoxFuture<Self::Response, Self::Error>;
    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<std::result::Result<(), Self::Error>> { Poll::Ready(Ok(())) }
    fn call(&mut self, req: http::Request<R>) -> Self::Future {
        let me = self.clone();
        if req.uri().path().ends_with("Deshred") { Box::pin(async move { Ok(tonic::server::Grpc::new(ProstCodec::<SubscribeUpdateDeshred, SubscribeDeshredRequest>::default()).streaming(me, req).await) }) }
        else { Box::pin(async move { Ok(tonic::server::Grpc::new(ProstCodec::<SubscribeUpdate, SubscribeRequest>::default()).streaming(me, req).await) }) }
    }
}
fn env(k: &str) -> String { std::env::var(k).unwrap_or_else(|_| panic!("{k}")) }

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn dip99_cost_server() {
    use prost::Message;
    let secs: u64 = env("DIP99_SECS").parse().unwrap();
    let t = Arc::new(tape(&env("DIP99_TAPE"), secs));
    let bytes: usize = (0..t.v.len()).step_by(37).map(|n| t.info(n).encoded_len()).sum::<usize>() / (t.v.len() / 37 + 1);
    let l = tokio::net::TcpListener::bind(env("DIP99_ADDR")).await.unwrap();
    println!("dip99 cost server: {} transactions in {secs} s = {:.0} a second, {} failed, {} with pump events, {bytes} bytes each on average ({:.1} MB a second and stream), {} + {} real shapes", t.v.len(), t.v.len() as f64 / secs as f64,
        t.v.iter().filter(|r| r.err).count(), t.v.iter().filter(|r| !r.ev.is_empty()).count(), bytes as f64 * t.v.len() as f64 / secs as f64 / 1e6, t.ok.len(), t.bad.len());
    let s = Srv { t, t0: Default::default(), calls: Default::default() };
    let _ = tokio::time::timeout(Duration::from_secs(secs + 12), tonic::transport::Server::builder().add_service(s).serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(l))).await;
}

/// (CPU seconds of the threads by the first letters of their name, resident MB, its high mark)
fn usage() -> (std::collections::BTreeMap<String, f64>, f64, f64) {
    let mut m = std::collections::BTreeMap::new();
    for t in std::fs::read_dir("/proc/self/task").unwrap().flatten() {
        let r = |f: &str| std::fs::read_to_string(t.path().join(f)).unwrap_or_default();
        let ns: f64 = r("schedstat").split(' ').next().and_then(|x| x.parse().ok()).unwrap_or(0.0);
        *m.entry(r("comm").trim().chars().take(4).collect::<String>()).or_insert(0.0) += ns / 1e9;
    }
    let s = std::fs::read_to_string("/proc/self/status").unwrap();
    let kb = |k: &str| s.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0) / 1e3;
    (m, kb("VmRSS"), kb("VmHWM"))
}

#[test]
#[ignore]
fn dip99_cost_client() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let secs: u64 = env("DIP99_SECS").parse().unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).thread_name("feed").enable_all().build().unwrap();
    let names = env("DIP99_FEEDS");
    let feeds: Vec<arbx::config::Feed> = names.split(',').map(|n| toml::from_str(&format!("name = \"{n}\"\nkind = \"{}\"\nurl = \"http://{}\"\nenabled = true\naccount_include = [\"6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P\"]\n",
        if ["kaldera-tx", "erpc-grpc-ams"].contains(&n) { "yellowstone-tx" } else { "yellowstone-deshred" }, env("DIP99_ADDR"))).unwrap()).collect();
    let (tx, rx) = crossbeam_channel::unbounded();
    let stop = Arc::new(AtomicBool::new(false));
    let user = [0x5Au8; 32];
    let f = arbx::feeds::start_merged(&feeds, Arc::new(arbx::snipe::pump_interest()), tx, stop.clone(), rt.handle(), &arbx::rec::Rec::off(), None, user).unwrap();
    let mut w = arbx::feeds::watch::Watch::new(&feeds, arbx::feeds::clock::now_ns());
    let log = DipLog::open(None).unwrap();
    let mut r = Rig::new("d99cost", false);
    let (mut n, mut x, mut lag) = (0u64, 0u64, Vec::new());
    // the first 10 s (connections, first tokens) are not measured
    let mut from: Option<(Instant, std::collections::BTreeMap<String, f64>, u64)> = None;
    let mut first = None::<Instant>;
    let mut at = Instant::now();
    loop {
        let e = rx.recv_timeout(Duration::from_millis(50));
        if at.elapsed() > Duration::from_millis(20) { at = Instant::now(); r.c.p.tick(r.slot_now, None); if let Some(w) = w.as_mut() { pslive::ps43::feed_round99(w, &f, Some(&r.c.p), &log, arbx::feeds::clock::now_ns()); } }
        if let Some(t) = first { if from.is_none() && t.elapsed() > Duration::from_secs(10) { from = Some((Instant::now(), usage().0, n)); } if t.elapsed() > Duration::from_secs(secs - 3) { break; } }
        let Ok(Event::Tx(a)) = e else { continue };
        first.get_or_insert_with(Instant::now);
        n += 1;
        if let Some(e) = &a.exec { x += 1; for c in &e.creates { r.c.launches.insert(c.mint, snipe_build::launch_from_target(c.mint, c.creator)); } }
        lag.push((arbx::feeds::clock::now_ns() - a.t_rx) as u32 / 1_000);
        r.step(a);
        r.c.recs.clear(); r.c.lines.clear(); r.c.cmds.clear();
    }
    let (t, u0, n0) = from.unwrap();
    let (u1, rss, hwm) = usage();
    let el = t.elapsed().as_secs_f64();
    let cpu: Vec<(String, f64)> = u1.iter().map(|(k, v)| (k.clone(), (v - u0.get(k).unwrap_or(&0.0)) / el * 100.0)).collect();
    lag.sort_unstable();
    println!("dip99 cost {names}: {:.1} % of one core in all ({}), {rss:.0} MB resident (at most {hwm:.0}), {:.0} arrivals a second to the engine ({x} with pump events in all), from the socket to the engine's loop p50 {} us p99 {} us{}",
        cpu.iter().map(|c| c.1).sum::<f64>(), cpu.iter().filter(|c| c.1 > 0.05).map(|c| format!("{} {:.1}", c.0, c.1)).collect::<Vec<_>>().join(", "), (n - n0) as f64 / el, lag[lag.len() / 2], lag[lag.len() * 99 / 100],
        f.merge.as_ref().map(|m| m.line()).unwrap_or_default());
    if let Some(m) = &f.merge { println!("dip99 cost race {}", m.record(0)); }
    for (i, c) in f.counters.iter().enumerate() { println!("dip99 cost feed {}: {} transactions, {} forwarded, {} dropped", f.names[i], c.txs.load(Ordering::Relaxed), c.forwarded.load(Ordering::Relaxed), c.channel_drops.load(Ordering::Relaxed)); }
    stop.store(true, Ordering::SeqCst);
    std::process::exit(0);
}
