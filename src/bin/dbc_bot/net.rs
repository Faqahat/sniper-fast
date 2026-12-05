//! The network side: the gRPC feed tasks (modelled on `feed_race.rs`: one task per enabled feed, reconnect forever, one dead
//! feed never stops the others) and the small JSON-RPC client (config accounts, the leader schedule) with a hard rate cap.
//! Nothing here sends a transaction. URLs and tokens never reach a log line: every error text goes through `safe`.
use crate::core::{CfgAnswer, Exec, FeedKind, FeedStats, Fetcher, LeaderSched, Msg, TxMsg};
use crate::ix;
use anyhow::{bail, Result};
use arbx::feeds::clock::real_ns as now_ns;
use arbx::feeds::entries::parse_entries_poh;
use arbx::feeds::grpc::*;
use arbx::tx::{parse_wire, Pk};
use crossbeam_channel::Sender;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tonic::codec::ProstCodec;

pub static STOP: AtomicBool = AtomicBool::new(false);

// ---------------------------------------------------------------- redaction

static SECRETS: OnceLock<Vec<String>> = OnceLock::new();

/// register every secret string once (token values, URLs with keys): `safe` removes them from any text
pub fn set_secrets(mut v: Vec<String>) {
    v.retain(|s| s.len() >= 6);
    v.sort_by_key(|s| std::cmp::Reverse(s.len()));
    v.dedup();
    let _ = SECRETS.set(v);
}

/// A text safe to log: registered secrets are replaced, any word that looks like a URL is dropped, and it is cut to 200 chars
pub fn safe(msg: &str) -> String {
    let mut s = msg.to_string();
    if let Some(sec) = SECRETS.get() { for x in sec { if s.contains(x.as_str()) { s = s.replace(x.as_str(), "***"); } } }
    let s: String = s.split_whitespace().map(|w| if w.contains("://") || w.contains("api-key") || w.contains("api_key") || w.contains("token=") { "<url>" } else { w }).collect::<Vec<_>>().join(" ");
    s.chars().take(200).collect()
}

// ---------------------------------------------------------------- feeds

#[derive(Clone)]
pub struct FeedSpec {
    pub id: u16,
    pub name: String,
    pub kind: FeedKind,
    pub url: String,
    pub token: Option<String>,
    pub token_header: Option<String>,
    pub account_include: Vec<String>,
    pub slots: bool,
    pub failed: Option<bool>,
}

fn add_token<T>(req: &mut tonic::Request<T>, token: Option<&str>, header: Option<&str>) -> Result<()> {
    if let Some(tok) = token {
        let key: tonic::metadata::MetadataKey<tonic::metadata::Ascii> = header.unwrap_or("x-token").parse().map_err(|_| anyhow::anyhow!("bad token header name"))?;
        req.metadata_mut().insert(key, tok.parse().map_err(|_| anyhow::anyhow!("the token is not a valid header value"))?);
    }
    Ok(())
}

fn idle() -> Duration { Duration::from_millis(std::env::var("FEED_IDLE_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(15_000)) }

async fn grpc_client(url: &str) -> Result<tonic::client::Grpc<tonic::transport::Channel>> {
    let ch = channel(url).await.map_err(|e| anyhow::anyhow!("connect failed: {}", safe(&format!("{e:#}"))))?;
    let mut g = tonic::client::Grpc::new(ch).max_decoding_message_size(256 * 1024 * 1024);
    g.ready().await.map_err(|_| anyhow::anyhow!("service not ready"))?;
    Ok(g)
}

struct Ctx { spec: FeedSpec, out: Sender<Msg>, st: Arc<FeedStats>, got: AtomicU64, streaming: AtomicBool }

impl Ctx {
    fn send(&self, m: Msg) { if self.out.try_send(m).is_err() { self.st.drops.fetch_add(1, Ordering::Relaxed); } }
    fn mark(&self, t: u64) {
        self.st.msgs.fetch_add(1, Ordering::Relaxed);
        self.st.last_t.store(t, Ordering::Relaxed);
        self.got.fetch_add(1, Ordering::Relaxed);
        if !self.st.connected.load(Ordering::Relaxed) { self.st.connected.store(true, Ordering::Relaxed); }
    }
}

/// One ShredStream entries message: the slot's arrival, and every non-vote transaction that names the DBC program among its
/// static keys (a transaction that reaches DBC only through a lookup table is not seen on this feed)
pub fn entries_msgs(feed: u16, slot: u64, entries: &[u8], t: u64, mut emit: impl FnMut(Msg)) {
    emit(Msg::Seen { feed, slot, t });
    let Some((txs, _, _)) = parse_entries_poh(entries) else { return };
    let key = |k: &Pk| *k == *ix::DBC;
    let table = |_: &Pk| false;
    for r in txs.iter().filter(|r| !r.is_vote) {
        let b = &entries[r.start..r.end];
        if !arbx::tx::scan(b, &key, &table).is_some_and(|s| s.hit) { continue; }
        let Some((tx, _)) = parse_wire(b) else { continue };
        emit(Msg::Tx(Box::new(TxMsg { feed, slot, t_rx: t, tx, exec: None })));
    }
}

/// One Yellowstone deshred update: a slot status and / or an unexecuted transaction
pub fn deshred_msg(feed: u16, m: SubscribeUpdateDeshred, t: u64, mut emit: impl FnMut(Msg)) {
    if let Some(s) = m.slot { emit(Msg::Status { feed, slot: s.slot, status: s.status, t }); }
    let Some(d) = m.deshred_transaction else { return };
    let Some(info) = d.transaction else { return };
    let Some(pb) = info.transaction.as_ref() else { return };
    let Some(tx) = tx_from_pb(&info.signature, info.is_vote, pb, &info.loaded_writable_addresses, &info.loaded_readonly_addresses) else { return };
    if tx.is_vote { return; }
    emit(Msg::Tx(Box::new(TxMsg { feed, slot: d.slot, t_rx: t, tx, exec: None })));
}

/// One Yellowstone transaction-stream update (processed): a slot status and / or an executed transaction with what its meta
/// adds (block index, success, fee, error, inner instructions with the program's self-CPI events)
pub fn ytx_msg(feed: u16, m: SubscribeUpdate, t: u64, mut emit: impl FnMut(Msg)) {
    if let Some(s) = m.slot { emit(Msg::Status { feed, slot: s.slot, status: s.status, t }); }
    let Some(u) = m.transaction else { return };
    let Some(info) = u.transaction else { return };
    let Some(pb) = info.transaction.as_ref() else { return };
    let (lw, lr): (&[Vec<u8>], &[Vec<u8>]) = match &info.meta { Some(mt) => (&mt.loaded_writable_addresses, &mt.loaded_readonly_addresses), None => (&[], &[]) };
    let Some(tx) = tx_from_pb(&info.signature, info.is_vote, pb, lw, lr) else { return };
    if tx.is_vote { return; }
    let exec = info.meta.as_ref().map(|mt| Exec { index: info.index, ok: mt.err.is_none(), fee: mt.fee, err: mt.err.as_ref().map(|e| arbx::rec::tx_error(&e.err)),
        cu: mt.compute_units_consumed,
        inner: mt.inner_instructions.iter().flat_map(|g| g.instructions.iter().map(move |i| (g.index, i.program_id_index as u8, i.accounts.clone(), i.data.clone(), i.stack_height.unwrap_or(2)))).collect() });
    emit(Msg::Tx(Box::new(TxMsg { feed, slot: u.slot, t_rx: t, tx, exec })));
}

async fn entries_once(c: &Ctx) -> Result<()> {
    let mut grpc = grpc_client(&c.spec.url).await?;
    c.streaming.store(true, Ordering::Relaxed);
    let mut req = tonic::Request::new(SubscribeEntriesRequest {});
    add_token(&mut req, c.spec.token.as_deref(), c.spec.token_header.as_deref())?;
    let codec: ProstCodec<SubscribeEntriesRequest, JitoEntry> = ProstCodec::default();
    let path = http::uri::PathAndQuery::from_static("/shredstream.ShredstreamProxy/SubscribeEntries");
    let mut st = grpc.server_streaming(req, path, codec).await?.into_inner();
    loop {
        if STOP.load(Ordering::Relaxed) { return Ok(()); }
        let m = match tokio::time::timeout(idle(), st.message()).await { Ok(r) => r?, Err(_) => bail!("silent for {:?}", idle()) };
        let Some(m) = m else { bail!("stream ended") };
        let t = now_ns();
        c.mark(t);
        entries_msgs(c.spec.id, m.slot, &m.entries, t, |x| c.send(x));
    }
}

/// bidi Yellowstone call: send `first`, ping every 10 s, hand each update to `on_msg`
async fn bidi<Req, Resp>(grpc: &mut tonic::client::Grpc<tonic::transport::Channel>, path: &'static str, first: Req, ping: Req, tok: Option<&str>, header: Option<&str>,
    mut on_msg: impl FnMut(Resp)) -> Result<()>
where Req: prost::Message + Clone + Default + Send + 'static, Resp: prost::Message + Default + Send + 'static {
    let (tx, rx) = tokio::sync::mpsc::channel::<Req>(16);
    tx.send(first).await.ok();
    let pinger = tokio::spawn(async move { loop { tokio::time::sleep(Duration::from_secs(10)).await; if tx.send(ping.clone()).await.is_err() { break; } } });
    let mut req = tonic::Request::new(tokio_stream::wrappers::ReceiverStream::new(rx));
    add_token(&mut req, tok, header)?;
    let codec: ProstCodec<Req, Resp> = ProstCodec::default();
    let res = async {
        let mut st = grpc.streaming(req, http::uri::PathAndQuery::from_static(path), codec).await?.into_inner();
        loop {
            if STOP.load(Ordering::Relaxed) { return Ok(()); }
            let m = match tokio::time::timeout(idle(), st.message()).await { Ok(r) => r?, Err(_) => bail!("silent for {:?}", idle()) };
            let Some(m) = m else { bail!("stream ended") };
            on_msg(m);
        }
    }.await;
    pinger.abort();
    res
}

fn slot_filter(on: bool) -> HashMap<String, FilterSlots> {
    if on { HashMap::from([("s".to_string(), FilterSlots { filter_by_commitment: None, interslot_updates: Some(true) })]) } else { HashMap::new() }
}

async fn deshred_once(c: &Ctx, slots: bool) -> Result<()> {
    let mut grpc = grpc_client(&c.spec.url).await?;
    c.streaming.store(true, Ordering::Relaxed);
    let filter = FilterDeshredTx { vote: Some(false), account_include: c.spec.account_include.clone(), ..Default::default() };
    let first = SubscribeDeshredRequest { deshred_transactions: HashMap::from([("dbc1".to_string(), filter)]), slots: slot_filter(slots), ..Default::default() };
    let ping = SubscribeDeshredRequest { ping: Some(Ping { id: 1 }), ..Default::default() };
    bidi(&mut grpc, "/geyser.Geyser/SubscribeDeshred", first, ping, c.spec.token.as_deref(), c.spec.token_header.as_deref(), |m: SubscribeUpdateDeshred| {
        let t = now_ns();
        c.mark(t);
        deshred_msg(c.spec.id, m, t, |x| c.send(x));
    }).await
}

async fn ytx_once(c: &Ctx, slots: bool) -> Result<()> {
    let mut grpc = grpc_client(&c.spec.url).await?;
    c.streaming.store(true, Ordering::Relaxed);
    let filt = FilterTx { vote: Some(false), failed: c.spec.failed, account_include: c.spec.account_include.clone(), ..Default::default() };
    let first = SubscribeRequest { transactions: HashMap::from([("dbc1".to_string(), filt)]), slots: slot_filter(slots), commitment: Some(0), ..Default::default() };
    let ping = SubscribeRequest { ping: Some(Ping { id: 1 }), ..Default::default() };
    bidi(&mut grpc, "/geyser.Geyser/Subscribe", first, ping, c.spec.token.as_deref(), c.spec.token_header.as_deref(), |m: SubscribeUpdate| {
        let t = now_ns();
        c.mark(t);
        ytx_msg(c.spec.id, m, t, |x| c.send(x));
    }).await
}

/// One feed forever: connect, stream, reconnect with backoff (1 s .. 10 s). A Yellowstone provider that takes the connection but
/// delivers nothing twice in a row (it may refuse the slot-status filter) is retried without slot statuses, and that is said;
/// if that does not help either, the bot goes back to asking for them
pub async fn feed_loop(spec: FeedSpec, out: Sender<Msg>, st: Arc<FeedStats>) {
    let c = Ctx { spec, out, st, got: AtomicU64::new(0), streaming: AtomicBool::new(false) };
    let (mut backoff, mut slots, mut dry, mut switched) = (1u64, c.spec.slots, 0u32, false);
    loop {
        if STOP.load(Ordering::Relaxed) { return; }
        let start = now_ns();
        c.got.store(0, Ordering::Relaxed);
        c.streaming.store(false, Ordering::Relaxed);
        let r = match c.spec.kind {
            FeedKind::Entries => entries_once(&c).await,
            FeedKind::Deshred => deshred_once(&c, slots).await,
            FeedKind::YTx => ytx_once(&c, slots).await,
        };
        c.st.connected.store(false, Ordering::Relaxed);
        if STOP.load(Ordering::Relaxed) { return; }
        c.st.reconnects.fetch_add(1, Ordering::Relaxed);
        let delivered = c.got.load(Ordering::Relaxed) > 0;
        let text = match r { Ok(()) => "stream closed".to_string(), Err(e) => { c.st.errors.fetch_add(1, Ordering::Relaxed); safe(&format!("{e:#}")) } };
        // only a connection that was made and then gave nothing counts against the slot-status filter
        if delivered { dry = 0; } else if c.streaming.load(Ordering::Relaxed) { dry += 1; }
        let mut note = format!("{text}; reconnecting in {backoff} s");
        if dry >= 2 && c.spec.slots && c.spec.kind != FeedKind::Entries {
            slots = !slots;
            dry = 0;
            // the first switch is always logged (the core lets "slot statuses" lines through); later ones at the usual rate
            note = if !switched { format!("{text}; two connections delivered nothing: next try WITHOUT slot statuses (it goes on trying both ways)") }
                else { format!("{text}; still nothing: next try {} the slot-status filter", if slots { "with" } else { "without" }) };
            switched = true;
        }
        c.send(Msg::FeedNote { feed: c.spec.id, fault: true, text: note });
        if now_ns().saturating_sub(start) > 60_000_000_000 { backoff = 1; }
        tokio::time::sleep(Duration::from_secs(backoff)).await;
        backoff = (backoff * 2).min(10);
    }
}

// ---------------------------------------------------------------- JSON-RPC (reads only)

/// at most `per_s` calls a second, all methods together
pub struct Gate { gap: Duration, next: Mutex<tokio::time::Instant>, pub calls: AtomicU64, pub errors: AtomicU64 }
impl Gate {
    pub fn new(per_s: f64) -> Gate { Gate { gap: Duration::from_secs_f64(1.0 / per_s.clamp(0.1, 1000.0)), next: Mutex::new(tokio::time::Instant::now()), calls: AtomicU64::new(0), errors: AtomicU64::new(0) } }
    pub async fn take(&self) {
        let at = { let mut n = self.next.lock().unwrap(); let now = tokio::time::Instant::now(); let at = (*n).max(now); *n = at + self.gap; at };
        tokio::time::sleep_until(at).await;
        self.calls.fetch_add(1, Ordering::Relaxed);
    }
}

#[derive(Clone)]
pub struct RpcLite { url: Arc<String>, http: reqwest::Client, pub gate: Arc<Gate> }

impl RpcLite {
    pub fn new(url: String, per_s: f64) -> RpcLite {
        let http = reqwest::Client::builder().tcp_nodelay(true).timeout(Duration::from_secs(30)).connect_timeout(Duration::from_secs(5)).pool_idle_timeout(Duration::from_secs(90))
            .user_agent("Mozilla/5.0").build().expect("http client");
        RpcLite { url: Arc::new(url), http, gate: Arc::new(Gate::new(per_s)) }
    }

    /// one call (rate-capped). Errors are texts that never hold the URL
    pub async fn call(&self, method: &str, params: Value) -> std::result::Result<Value, String> {
        self.gate.take().await;
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let r = async {
            let resp = self.http.post(self.url.as_str()).json(&body).send().await.map_err(|e| {
                let e = e.without_url();
                if e.is_timeout() { "timeout".to_string() } else if e.is_connect() { "connect failed".to_string() } else { safe(&format!("request failed: {e}")) }
            })?;
            let status = resp.status().as_u16();
            if status != 200 { return Err(format!("HTTP {status}")); }
            let v: Value = resp.json().await.map_err(|e| safe(&format!("bad reply: {}", e.without_url())))?;
            if let Some(e) = v.get("error").filter(|e| !e.is_null()) { return Err(safe(&format!("rpc error {} {}", e["code"], e["message"].as_str().unwrap_or("")))); }
            Ok(v.get("result").cloned().unwrap_or(Value::Null))
        }.await;
        if r.is_err() { self.gate.errors.fetch_add(1, Ordering::Relaxed); }
        r.map_err(|e| format!("{method}: {e}"))
    }

    /// one account's data (processed commitment): Ok(None) = no such account (yet)
    pub async fn account(&self, key: &Pk) -> std::result::Result<Option<Vec<u8>>, String> {
        use base64::Engine;
        let v = self.call("getAccountInfo", json!([ix::b58(key), { "encoding": "base64", "commitment": "processed" }])).await?;
        let a = &v["value"];
        if a.is_null() { return Ok(None); }
        let d = a["data"][0].as_str().ok_or("getAccountInfo: no data")?;
        base64::engine::general_purpose::STANDARD.decode(d).map(Some).map_err(|_| "getAccountInfo: bad base64".to_string())
    }

    /// up to 100 accounts (confirmed commitment), in the order asked
    pub async fn accounts(&self, keys: &[Pk]) -> std::result::Result<Vec<Option<Vec<u8>>>, String> {
        use base64::Engine;
        let ks: Vec<String> = keys.iter().map(ix::b58).collect();
        let v = self.call("getMultipleAccounts", json!([ks, { "encoding": "base64", "commitment": "confirmed" }])).await?;
        let arr = v["value"].as_array().ok_or("getMultipleAccounts: no value")?;
        Ok(arr.iter().map(|a| a["data"][0].as_str().and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok())).collect())
    }

    /// the leader schedule of the epoch the node is in
    pub async fn leaders(&self) -> std::result::Result<LeaderSched, String> {
        let ei = self.call("getEpochInfo", json!([{ "commitment": "processed" }])).await?;
        let (epoch, abs, idx, n) = (ei["epoch"].as_u64().ok_or("getEpochInfo: no epoch")?, ei["absoluteSlot"].as_u64().ok_or("getEpochInfo: no slot")?,
            ei["slotIndex"].as_u64().ok_or("getEpochInfo: no index")?, ei["slotsInEpoch"].as_u64().ok_or("getEpochInfo: no length")?);
        let first = abs - idx;
        let ls = self.call("getLeaderSchedule", json!([abs, { "commitment": "processed" }])).await?;
        let map = ls.as_object().ok_or("getLeaderSchedule: no schedule")?;
        if n > 2_000_000 { return Err("getEpochInfo: implausible epoch length".into()); }
        let mut by_slot = vec![u16::MAX; n as usize];
        let mut idents = Vec::with_capacity(map.len());
        for (id, slots) in map {
            if idents.len() >= u16::MAX as usize { break; }
            let i = idents.len() as u16;
            idents.push(id.clone());
            for s in slots.as_array().into_iter().flatten().filter_map(|x| x.as_u64()) { if let Some(e) = by_slot.get_mut(s as usize) { *e = i; } }
        }
        Ok(LeaderSched { epoch, first_slot: first, slots: n, idents, by_slot })
    }
}

/// The live fetcher: requests from the core go to a task on the runtime; answers come back as messages
pub enum Req { Config(Pk, &'static str, u64), Leaders }
pub struct LiveFetcher(pub tokio::sync::mpsc::UnboundedSender<Req>);
impl Fetcher for LiveFetcher {
    fn config(&mut self, key: Pk, why: &'static str, t_req: u64) { let _ = self.0.send(Req::Config(key, why, t_req)); }
    fn leaders(&mut self, _slot: u64) { let _ = self.0.send(Req::Leaders); }
}

/// hand a message to the core without blocking a runtime thread (the channel is large; a full one is waited out)
async fn deliver(out: &Sender<Msg>, mut m: Msg) {
    loop {
        match out.try_send(m) {
            Ok(()) => return,
            Err(crossbeam_channel::TrySendError::Full(x)) => { m = x; tokio::time::sleep(Duration::from_millis(5)).await; }
            Err(crossbeam_channel::TrySendError::Disconnected(_)) => return,
        }
    }
}

/// fetch one config with the retry ladder (ms after the request): a fresh config exists on the RPC only once its creation ran
async fn fetch_config(rpc: RpcLite, key: Pk, why: &'static str, t_req: u64, ladder: Arc<Vec<u64>>, out: Sender<Msg>) {
    let t0 = tokio::time::Instant::now();
    let (mut attempts, mut last_err) = (0u32, None);
    for (i, ms) in std::iter::once(&0u64).chain(ladder.iter()).enumerate() {
        if STOP.load(Ordering::Relaxed) { return; }
        if i > 0 { tokio::time::sleep_until(t0 + Duration::from_millis(*ms)).await; }
        attempts += 1;
        match rpc.account(&key).await {
            Ok(Some(d)) => { deliver(&out, Msg::Config(CfgAnswer { key, why, t_req, t_done: now_ns(), attempts, data: Some(d), err: None })).await; return; }
            Ok(None) => last_err = None,
            Err(e) => last_err = Some(e),
        }
    }
    deliver(&out, Msg::Config(CfgAnswer { key, why, t_req, t_done: now_ns(), attempts, data: None, err: last_err })).await;
}

/// The RPC task: seed preload (getMultipleAccounts, 100 per call), then requests
pub async fn rpc_task(rpc: RpcLite, mut rx: tokio::sync::mpsc::UnboundedReceiver<Req>, seed: Vec<Pk>, ladder: Vec<u64>, out: Sender<Msg>) {
    let ladder = Arc::new(ladder);
    if !seed.is_empty() {
        let t0 = now_ns();
        let (mut found, mut failed) = (0usize, 0usize);
        for ch in seed.chunks(100) {
            if STOP.load(Ordering::Relaxed) { return; }
            let mut r = rpc.accounts(ch).await;
            if r.is_err() { tokio::time::sleep(Duration::from_secs(2)).await; r = rpc.accounts(ch).await; }
            match r {
                Ok(v) => for (k, d) in ch.iter().zip(v) {
                    if let Some(d) = d { found += 1; deliver(&out, Msg::Config(CfgAnswer { key: *k, why: "preload", t_req: t0, t_done: now_ns(), attempts: 1, data: Some(d), err: None })).await; }
                },
                Err(e) => { failed += ch.len(); deliver(&out, Msg::Note { fault: true, text: format!("config preload: a batch of {} failed: {e}", ch.len()) }).await; }
            }
        }
        deliver(&out, Msg::Note { fault: failed > 0, text: format!("config preload done: {found} of {} seed configs fetched in {:.1} s ({failed} not asked: errors)", seed.len(),
            (now_ns() - t0) as f64 / 1e9) }).await;
    }
    while let Some(r) = rx.recv().await {
        if STOP.load(Ordering::Relaxed) { return; }
        match r {
            Req::Config(key, why, t_req) => { tokio::spawn(fetch_config(rpc.clone(), key, why, t_req, ladder.clone(), out.clone())); }
            Req::Leaders => { let (rpc, out) = (rpc.clone(), out.clone()); tokio::spawn(async move { let m = Msg::Leaders(rpc.leaders().await); deliver(&out, m).await; }); }
        }
    }
}
