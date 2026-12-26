//! dip106: A GBX ENDPOINT ON THIS MACHINE for a dry run (the tests' mock server, src/send/gbx_mock.rs, as a program). It answers the two keyless
//! queries (GetRegions, GetConnectedLeadersRegioned) from a list file and refuses everything else; it keeps every request it gets and writes what
//! it saw (path, with a token or not, bytes) to --out every 5 seconds, so a run can show what left the engine. It is no part of the engine.
//!   cargo build --release --example gbx_mock
//!   gbx_mock --list FILE --region fra --out SEEN.txt        (prints its url on the first line)
//!   FILE: lines "region validator first_slot n_slots"
//! dip107: with --bundles FILE it is a whole GBX endpoint for a dry run with "gbx": "live": it gives a token to any key whose challenge is signed
//! right (the token lives --token-s seconds, 600 without it), takes every SendBundle after --delay-ms and writes one line a bundle to FILE:
//! "unix_ms slot signature cu_price bytes_of_tx token|no-token sha256_of_request targets"
#[path = "../src/send/gbx_mock.rs"]
mod mock;
use arbx::send::gbx;
use mock::{Reply, Seen};
use prost::Message;
use std::sync::Arc;

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() {
    let argv: Vec<String> = std::env::args().collect();
    let arg = |k: &str| argv.iter().position(|x| x == k).and_then(|i| argv.get(i + 1)).cloned();
    let (list, region, out) = (arg("--list").expect("--list FILE"), arg("--region").unwrap_or_else(|| "fra".into()), arg("--out").expect("--out FILE"));
    let mut resp = gbx::ConnectedLeadersRegionedResponse::default();
    let (mut regions, mut n) = (Vec::<String>::new(), 0usize);
    for l in std::fs::read_to_string(&list).expect("the list file").lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 4 || f[0].starts_with('#') { continue; }
        let (s, k): (u64, u64) = (f[2].parse().expect("first_slot"), f[3].parse().expect("n_slots"));
        resp.connected_validators.entry(f[0].into()).or_default().connected_validators.entry(f[1].into()).or_default().slots.extend(s..s + k);
        if !regions.iter().any(|r| r == f[0]) { regions.push(f[0].into()); }
        n += k as usize;
    }
    if !regions.iter().any(|r| *r == region) { regions.push(region.clone()); }
    let (leaders, regs) = (resp.encode_to_vec(), gbx::GetRegionsResponse { current_region: region, available_regions: regions }.encode_to_vec());
    let bundles = arg("--bundles").map(|f| std::sync::Mutex::new(std::fs::File::create(f).expect("--bundles FILE")));
    let (delay, life) = (arg("--delay-ms").and_then(|x| x.parse::<u64>().ok()).unwrap_or(0), arg("--token-s").and_then(|x| x.parse::<i64>().ok()).unwrap_or(600));
    let logins = std::sync::atomic::AtomicU64::new(0);
    let m = mock::start(Arc::new(move |s: &Seen| match s.path.as_str() {
        gbx::GET_REGIONS => Reply::ok(regs.clone()),
        gbx::GET_LEADERS_REGIONED => Reply::ok(leaders.clone()),
        gbx::AUTH_CHALLENGE if bundles.is_some() => Reply::ok(arbx::send::jito::GenerateAuthChallengeResponse { challenge: "mock-challenge".into() }.encode_to_vec()),
        gbx::AUTH_TOKENS if bundles.is_some() => {
            use arbx::send::jito;
            let Ok(r) = jito::GenerateAuthTokensRequest::decode(&s.body[..]) else { return Reply::err(3, "bad message") };
            let ok = <[u8; 32]>::try_from(&r.client_pubkey[..]).ok().and_then(|pk| ed25519_dalek::VerifyingKey::from_bytes(&pk).ok().map(|vk| (pk, vk))).is_some_and(|(pk, vk)| r.challenge == format!("{}-mock-challenge", bs58::encode(pk).into_string())
                && ed25519_dalek::Signature::from_slice(&r.signed_challenge).is_ok_and(|sg| vk.verify_strict(r.challenge.as_bytes(), &sg).is_ok()));
            if !ok { return Reply::err(16, "the challenge is not signed by that key"); }
            let k = logins.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            let exp = |x: i64| Some(jito::Timestamp { seconds: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64 + x, nanos: 0 });
            Reply::ok(jito::GenerateAuthTokensResponse { access_token: Some(jito::Token { value: format!("mock-access-{k}"), expires_at_utc: exp(life) }), refresh_token: Some(jito::Token { value: format!("mock-refresh-{k}"), expires_at_utc: exp(1) }) }.encode_to_vec())
        }
        gbx::SEND_BUNDLE if bundles.is_some() => {
            let Some(b) = gbx::SendBundleRequest::decode(&s.body[..]).ok().and_then(|r| r.bundle) else { return Reply::err(3, "bad message") };
            if s.bearer.as_deref().is_none_or(|t| !t.starts_with("mock-access-")) { return Reply::err(16, "no token") }
            let tx = b.packets.first().and_then(|p| arbx::tx::parse_wire(&p.data)).map(|x| x.0);
            let line = format!("{} {} {} {} {} token {} {}\n", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis(), b.slot.unwrap_or(0), tx.as_ref().map_or("?".into(), |t| bs58::encode(&t.sig).into_string()),
                tx.as_ref().and_then(|t| t.cu_price_micro).unwrap_or(0), b.packets.first().map_or(0, |p| p.data.len()), gbx::digest(&s.body), b.target_accounts.len());
            use std::io::Write;
            if let Some(f) = &bundles { let _ = f.lock().unwrap().write_all(line.as_bytes()); }
            Reply::ok(arbx::send::jito::SendBundleResponse { uuid: gbx::digest(&s.body)[..32].to_string() }.encode_to_vec()).after(std::time::Duration::from_millis(delay))
        }
        _ => Reply::err(12, "unimplemented in this mock"),
    })).await;
    println!("{}", m.url);
    eprintln!("gbx_mock: {n} slots of {} validators at {}", resp.connected_validators.values().map(|v| v.connected_validators.len()).sum::<usize>(), m.url);
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        let seen = m.seen.lock().unwrap();
        let mut by: std::collections::BTreeMap<String, (usize, usize, usize)> = Default::default();
        for s in seen.iter() { let e = by.entry(s.path.clone()).or_default(); e.0 += 1; e.1 += s.bearer.is_some() as usize; e.2 += s.body.len(); }
        let mut t = format!("requests {} (with a token {})\n", seen.len(), seen.iter().filter(|s| s.bearer.is_some()).count());
        for (p, (c, b, z)) in by { t += &format!("{p}: {c} requests, {b} with a token, {z} bytes of message in all\n"); }
        let _ = std::fs::write(&out, t);
    }
}
