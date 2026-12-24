//! shreder_relay: TEST ONLY, local stand-in for the three Shreder services. Reads a real shred-entries feed and serves its
//! transactions on 127.0.0.1 in Shreder's message formats: preconf = true at once and only in half of the slots, the
//! binary source 5 ms later, the decoded service 8 ms later. `--deny-secs N`: refuses with PermissionDenied for the first
//! N seconds (as an address that is not on the allow list yet). Sends nothing to any other machine.
use arbx::feeds::grpc::*;
use arbx::tx::{parse_wire, Tx};
use prost::Message;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::broadcast;
use tonic::codec::ProstCodec;
use tonic::{Request, Response, Status, Streaming};

#[derive(Clone, PartialEq, Message)]
struct Filt { #[prost(string, repeated, tag = "3")] inc: Vec<String>, #[prost(string, repeated, tag = "4")] exc: Vec<String>, #[prost(string, repeated, tag = "6")] req: Vec<String>, #[prost(bool, tag = "7")] preconf: bool }
#[derive(Clone, PartialEq, Message)]
struct Req { #[prost(map = "string, message", tag = "3")] transactions: HashMap<String, Filt> }
#[derive(Clone, PartialEq, Message)]
struct BinTx { #[prost(bytes = "vec", repeated, tag = "1")] sigs: Vec<Vec<u8>>, #[prost(bytes = "vec", tag = "3")] raw: Vec<u8> }
/// one message for both answers: binary uses 3 (bytes) inside BinTx, decoded the structured transaction
#[derive(Clone, PartialEq, Message)]
struct BinUpd { #[prost(message, optional, tag = "1")] tx: Option<BinTx>, #[prost(uint64, tag = "2")] slot: u64, #[prost(bool, tag = "3")] preconf: bool }
#[derive(Clone, PartialEq, Message)]
struct BinResp { #[prost(string, repeated, tag = "1")] filters: Vec<String>, #[prost(message, optional, tag = "4")] tx: Option<BinUpd>, #[prost(message, optional, tag = "11")] at: Option<PbTimestamp> }
#[derive(Clone, PartialEq, Message)]
struct DecUpd { #[prost(message, optional, tag = "1")] tx: Option<PbTransaction>, #[prost(uint64, tag = "2")] slot: u64 }
#[derive(Clone, PartialEq, Message)]
struct DecResp { #[prost(string, repeated, tag = "1")] filters: Vec<String>, #[prost(message, optional, tag = "4")] tx: Option<DecUpd>, #[prost(message, optional, tag = "11")] at: Option<PbTimestamp> }

#[derive(Clone)]
struct Item { t: Instant, slot: u64, raw: Arc<Vec<u8>>, tx: Arc<Tx>, pb: Arc<PbTransaction> }
#[derive(Clone)]
struct Ctx { bus: broadcast::Sender<Item>, start: Instant, deny: Duration }

fn wanted(f: &Filt, t: &Tx) -> bool { t.keys.iter().any(|k| f.inc.contains(&bs58::encode(k).into_string())) }
fn stamp() -> Option<PbTimestamp> { let n = arbx::feeds::clock::now_ns(); Some(PbTimestamp { seconds: (n / 1_000_000_000) as i64, nanos: (n % 1_000_000_000) as i32 }) }

type Out<T> = tokio_stream::wrappers::ReceiverStream<Result<T, Status>>;
fn serve<T: Send + 'static>(c: &Ctx, f: Filt, delay: Duration, half: bool, mut inbound: Streaming<Req>, mk: impl Fn(&Item, bool) -> T + Send + 'static) -> Out<T> {
    let (tx, rx) = tokio::sync::mpsc::channel(20_000);
    let mut bus = c.bus.subscribe();
    tokio::spawn(async move { loop {
        tokio::select! {
            // a second request on the stream would replace the filter at the real service: say so loudly
            m = inbound.message() => { eprintln!("relay: the client sent another message or closed: {}", matches!(m, Ok(Some(_)))); return; }
            i = bus.recv() => {
                let Ok(i) = i else { continue };
                if half && i.slot % 8 < 4 { continue; }
                if !wanted(&f, &i.tx) { continue; }
                tokio::time::sleep_until((i.t + delay).into()).await;
                if tx.send(Ok(mk(&i, half))).await.is_err() { return; }
            }
        }
    }});
    tokio_stream::wrappers::ReceiverStream::new(rx)
}

#[derive(Clone)] struct Bin(Ctx);
#[derive(Clone)] struct Dec(Ctx);
async fn first(c: &Ctx, r: Request<Streaming<Req>>) -> Result<(Filt, Streaming<Req>), Status> {
    if c.start.elapsed() < c.deny { return Err(Status::permission_denied("Access denied for IP")); }
    let mut s = r.into_inner();
    let m = s.message().await?.ok_or_else(|| Status::invalid_argument("no request"))?;
    let f = m.transactions.into_values().next().ok_or_else(|| Status::invalid_argument("no filter"))?;
    if f.preconf && !f.exc.is_empty() { return Err(Status::invalid_argument("account_exclude with preconf")); }
    Ok((f, s))
}
impl tonic::server::StreamingService<Req> for Bin {
    type Response = BinResp; type ResponseStream = Out<BinResp>;
    type Future = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Response<Self::ResponseStream>, Status>> + Send>>;
    fn call(&mut self, r: Request<Streaming<Req>>) -> Self::Future {
        let c = self.0.clone();
        Box::pin(async move {
            let (f, s) = first(&c, r).await?;
            let pre = f.preconf;
            Ok(Response::new(serve(&c, f, Duration::from_millis(if pre { 0 } else { 5 }), pre, s, |i, p| BinResp { filters: vec!["race".into()], at: stamp(),
                tx: Some(BinUpd { slot: i.slot, preconf: p, tx: Some(BinTx { sigs: vec![i.tx.sig.to_vec()], raw: i.raw.to_vec() }) }) })))
        })
    }
}
impl tonic::server::StreamingService<Req> for Dec {
    type Response = DecResp; type ResponseStream = Out<DecResp>;
    type Future = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Response<Self::ResponseStream>, Status>> + Send>>;
    fn call(&mut self, r: Request<Streaming<Req>>) -> Self::Future {
        let c = self.0.clone();
        Box::pin(async move {
            let (f, s) = first(&c, r).await?;
            Ok(Response::new(serve(&c, f, Duration::from_millis(8), false, s, |i, _| DecResp { filters: vec!["race".into()], at: stamp(),
                tx: Some(DecUpd { slot: i.slot, tx: Some((*i.pb).clone()) }) })))
        })
    }
}
macro_rules! svc { ($t:ident, $name:literal, $resp:ty) => {
    impl tonic::server::NamedService for $t { const NAME: &'static str = $name; }
    impl tonic::codegen::Service<http::Request<tonic::body::BoxBody>> for $t {
        type Response = http::Response<tonic::body::BoxBody>; type Error = std::convert::Infallible;
        type Future = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Self::Response, Self::Error>> + Send>>;
        fn poll_ready(&mut self, _: &mut std::task::Context<'_>) -> std::task::Poll<Result<(), Self::Error>> { std::task::Poll::Ready(Ok(())) }
        fn call(&mut self, r: http::Request<tonic::body::BoxBody>) -> Self::Future {
            let me = self.clone();
            Box::pin(async move { Ok(tonic::server::Grpc::new(ProstCodec::<$resp, Req>::default()).streaming(me, r).await) })
        }
    }
}}
svc!(Bin, "shreder_binary.ShrederBinaryService", BinResp);
svc!(Dec, "shredstream.ShrederService", DecResp);

/// wire bytes of a legacy / v0 transaction (v1 is left out)
fn wire(t: &PbTransaction) -> Option<Vec<u8>> {
    fn n(o: &mut Vec<u8>, mut v: usize) { loop { let b = (v & 0x7f) as u8; v >>= 7; if v == 0 { o.push(b); return; } o.push(b | 0x80); } }
    let m = t.message.as_ref()?; let h = m.header.as_ref()?;
    let mut o = Vec::with_capacity(4096);
    if let Some(c) = &m.config { // SIMD-0385: signatures at the end, header words for the settings that are present
        let mut mask = 0u32; let mut w: Vec<u32> = Vec::new();
        if let Some(f) = c.priority_fee { mask |= 0b11; w.push(f as u32); w.push((f >> 32) as u32); }
        for (b, v) in [(2, c.compute_unit_limit), (3, c.loaded_accounts_data_size_limit), (4, c.heap_size)] { if let Some(v) = v { mask |= 1 << b; w.push(v); } }
        o.extend_from_slice(&[0x81, h.num_required_signatures as u8, h.num_readonly_signed_accounts as u8, h.num_readonly_unsigned_accounts as u8]);
        o.extend_from_slice(&mask.to_le_bytes()); o.extend_from_slice(&m.recent_blockhash);
        o.push(m.instructions.len() as u8); o.push(m.account_keys.len() as u8);
        for k in &m.account_keys { o.extend_from_slice(k); }
        for x in w { o.extend_from_slice(&x.to_le_bytes()); }
        for i in &m.instructions { o.push(i.program_id_index as u8); o.push(i.accounts.len() as u8); o.extend_from_slice(&(i.data.len() as u16).to_le_bytes()); }
        for i in &m.instructions { o.extend_from_slice(&i.accounts); o.extend_from_slice(&i.data); }
        for s in &t.signatures { o.extend_from_slice(s); }
        return Some(o);
    }
    n(&mut o, t.signatures.len()); for s in &t.signatures { o.extend_from_slice(s); }
    if m.versioned { o.push(0x80); }
    o.extend_from_slice(&[h.num_required_signatures as u8, h.num_readonly_signed_accounts as u8, h.num_readonly_unsigned_accounts as u8]);
    n(&mut o, m.account_keys.len()); for k in &m.account_keys { o.extend_from_slice(k); }
    o.extend_from_slice(&m.recent_blockhash);
    n(&mut o, m.instructions.len());
    for i in &m.instructions { o.push(i.program_id_index as u8); n(&mut o, i.accounts.len()); o.extend_from_slice(&i.accounts); n(&mut o, i.data.len()); o.extend_from_slice(&i.data); }
    if m.versioned {
        n(&mut o, m.address_table_lookups.len());
        for l in &m.address_table_lookups { o.extend_from_slice(&l.account_key); n(&mut o, l.writable_indexes.len()); o.extend_from_slice(&l.writable_indexes); n(&mut o, l.readonly_indexes.len()); o.extend_from_slice(&l.readonly_indexes); }
    }
    Some(o)
}
async fn source(url: String, tok: String, bus: broadcast::Sender<Item>) {
    loop {
        let r: anyhow::Result<()> = async {
            let mut g = tonic::client::Grpc::new(channel(&url).await?).max_decoding_message_size(256 << 20);
            g.ready().await?;
            let inc = ["6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P", "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA"].map(String::from).to_vec();
            let first = SubscribeDeshredRequest { deshred_transactions: HashMap::from([("t".to_string(), FilterDeshredTx { vote: Some(false), account_include: inc, ..Default::default() })]), ..Default::default() };
            let (tx, rx) = tokio::sync::mpsc::channel(4); tx.send(first).await.ok();
            let mut req = Request::new(tokio_stream::wrappers::ReceiverStream::new(rx)); req.metadata_mut().insert("x-token", tok.parse()?);
            let codec: ProstCodec<SubscribeDeshredRequest, SubscribeUpdateDeshred> = ProstCodec::default();
            let mut st = g.streaming(req, http::uri::PathAndQuery::from_static("/geyser.Geyser/SubscribeDeshred"), codec).await?.into_inner();
            eprintln!("relay: source connected");
            let (mut ok, mut bad) = (0u64, 0u64);
            while let Some(m) = st.message().await? {
                let t = Instant::now();
                let Some(d) = m.deshred_transaction else { continue };
                let Some(pb) = d.transaction.and_then(|i| i.transaction) else { continue };
                let Some(raw) = wire(&pb) else { continue };
                match parse_wire(&raw) { Some((tx, n)) if n == raw.len() => { ok += 1; let _ = bus.send(Item { t, slot: d.slot, raw: Arc::new(raw), tx: Arc::new(tx), pb: Arc::new(pb) }); } _ => bad += 1 }
                if (ok + bad) % 20_000 == 0 { eprintln!("relay: {ok} passed on, {bad} not rebuilt"); }
            }
            Ok(())
        }.await;
        eprintln!("relay: source ended ({}), again in 2 s", r.err().map(|e| e.to_string().chars().filter(|c| *c != '/').take(80).collect::<String>()).unwrap_or_default());
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let arg = |k: &str| a.iter().position(|x| x == k).and_then(|i| a.get(i + 1).cloned());
    let port: u16 = arg("--port").and_then(|v| v.parse().ok()).unwrap_or(19991);
    let deny = Duration::from_secs(arg("--deny-secs").and_then(|v| v.parse().ok()).unwrap_or(0));
    let (bus, _) = broadcast::channel(100_000);
    let (file, key) = (arg("--env-file").unwrap_or_default(), arg("--token-env").unwrap_or_default());
    let tok = dotenvy::from_path_iter(&file)?.filter_map(|x| x.ok()).find(|(k, _)| *k == key).map(|(_, v)| v).ok_or_else(|| anyhow::anyhow!("token name not in the env file"))?;
    tokio::spawn(source(arg("--source").ok_or_else(|| anyhow::anyhow!("--source URL"))?, tok, bus.clone()));
    let c = Ctx { bus, start: Instant::now(), deny };
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    eprintln!("relay: listening on {addr}");
    tonic::transport::Server::builder().tcp_nodelay(true).add_service(Bin(c.clone())).add_service(Dec(c)).serve(addr).await?;
    Ok(())
}
