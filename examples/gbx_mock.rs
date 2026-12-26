//! dip106: A GBX ENDPOINT ON THIS MACHINE for a dry run (the tests' mock server, src/send/gbx_mock.rs, as a program). It answers the two keyless
//! queries (GetRegions, GetConnectedLeadersRegioned) from a list file and refuses everything else; it keeps every request it gets and writes what
//! it saw (path, with a token or not, bytes) to --out every 5 seconds, so a run can show what left the engine. It is no part of the engine.
//!   cargo build --release --example gbx_mock
//!   gbx_mock --list FILE --region fra --out SEEN.txt        (prints its url on the first line)
//!   FILE: lines "region validator first_slot n_slots"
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
    let m = mock::start(Arc::new(move |s: &Seen| match s.path.as_str() {
        gbx::GET_REGIONS => Reply::ok(regs.clone()),
        gbx::GET_LEADERS_REGIONED => Reply::ok(leaders.clone()),
        _ => Reply::err(12, "unimplemented: this mock answers the two keyless list queries only"),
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
