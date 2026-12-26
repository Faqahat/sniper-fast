//! dip105 tests: a mock GBX endpoint on this machine. A plain HTTP/2 server (h2) that answers unary gRPC calls from a closure and keeps
//! every request it got (path, bearer token, the message's bytes, when). It knows no message type: the tests encode and decode. Included
//! by the library's tests (send/gbx.rs) and by the engine's (dip105_gbx_tests.rs), so it names nothing of either crate.
#![allow(dead_code)]
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// one call as the server saw it
#[derive(Clone, Debug)]
pub struct Seen { pub path: String, pub bearer: Option<String>, pub body: Vec<u8>, pub at: Instant }
/// the answer to one call: after `delay`, the message's bytes or a gRPC status (code, message)
pub struct Reply { pub delay: Duration, pub result: Result<Vec<u8>, (u32, String)> }
impl Reply {
    pub fn ok(b: Vec<u8>) -> Reply { Reply { delay: Duration::ZERO, result: Ok(b) } }
    pub fn err(code: u32, msg: &str) -> Reply { Reply { delay: Duration::ZERO, result: Err((code, msg.to_string())) } }
    pub fn after(mut self, d: Duration) -> Reply { self.delay = d; self }
}
pub type Handler = Arc<dyn Fn(&Seen) -> Reply + Send + Sync>;

pub struct Mock { pub url: String, pub seen: Arc<Mutex<Vec<Seen>>> }
impl Mock {
    /// the calls of one path so far
    pub fn calls(&self, path: &str) -> Vec<Seen> { self.seen.lock().unwrap().iter().filter(|s| s.path == path).cloned().collect() }
    /// wait (the test's own thread / task) until `n` calls of `path` came, at most `ms`
    pub async fn wait_calls(&self, path: &str, n: usize, ms: u64) -> Vec<Seen> {
        let t = Instant::now();
        loop {
            let c = self.calls(path);
            if c.len() >= n || t.elapsed() > Duration::from_millis(ms) { return c; }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }
}

/// start the server on 127.0.0.1 (a free port), on the current runtime
pub async fn start(h: Handler) -> Mock {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let seen: Arc<Mutex<Vec<Seen>>> = Default::default();
    let s2 = seen.clone();
    tokio::spawn(async move {
        loop {
            let Ok((sock, _)) = l.accept().await else { return };
            let _ = sock.set_nodelay(true);
            let (h, seen) = (h.clone(), s2.clone());
            tokio::spawn(async move {
                let Ok(mut conn) = h2::server::handshake(sock).await else { return };
                while let Some(Ok((req, mut respond))) = conn.accept().await {
                    let (h, seen) = (h.clone(), seen.clone());
                    tokio::spawn(async move {
                        let path = req.uri().path().to_string();
                        let bearer = req.headers().get("authorization").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).map(str::to_string);
                        let mut body = req.into_body();
                        let mut buf: Vec<u8> = Vec::new();
                        while let Some(Ok(c)) = body.data().await { let _ = body.flow_control().release_capacity(c.len()); buf.extend_from_slice(&c); }
                        // the gRPC frame: 1 byte "compressed", 4 bytes length, the message
                        let msg = if buf.len() >= 5 { buf[5..].to_vec() } else { Vec::new() };
                        let s = Seen { path, bearer, body: msg, at: Instant::now() };
                        seen.lock().unwrap().push(s.clone());
                        let r = h(&s);
                        if !r.delay.is_zero() { tokio::time::sleep(r.delay).await; }
                        let head = |extra: &[(&str, String)], end: bool, respond: &mut h2::server::SendResponse<bytes::Bytes>| {
                            let mut b = http::Response::builder().status(200).header("content-type", "application/grpc");
                            for (k, v) in extra { b = b.header(*k, v.as_str()); }
                            respond.send_response(b.body(()).unwrap(), end)
                        };
                        match r.result {
                            Ok(m) => {
                                let Ok(mut out) = head(&[], false, &mut respond) else { return };
                                let mut f = vec![0u8];
                                f.extend((m.len() as u32).to_be_bytes());
                                f.extend(m);
                                let _ = out.send_data(f.into(), false);
                                let mut t = http::HeaderMap::new();
                                t.insert("grpc-status", "0".parse().unwrap());
                                let _ = out.send_trailers(t);
                            }
                            Err((code, m)) => { let _ = head(&[("grpc-status", code.to_string()), ("grpc-message", m)], true, &mut respond); }
                        }
                    });
                }
            });
        }
    });
    Mock { url, seen }
}
