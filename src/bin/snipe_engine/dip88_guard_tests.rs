// =====================================================================================================================
// dip88 guard tests (the dip84 --guard-program / --guard-expect port onto dip87; ps84_guardcfg.rs). With dip84_guardcfg_tests.rs:
//  * --guard-program CYBER.. + its matching --guard-expect = the transcript of no flags (dip87), except the hot keys that name ANOTHER
//    program (refused by design: one guard per run)
//  * another program: every guard user's instruction carries it (CROWDEXIT / CROWDEXIT2 / LEADCOPY / LC1 / --presend-live-guard / WF1)
//  * THE START CHECK over a mock JSON-RPC (loader v3 program -> programdata): the right image passes, a wrong --guard-expect is refused
// =====================================================================================================================
use super::*;
use super::ps84_guardcfg as gc;

#[path = "dip84_golden_body.rs"]
mod body;

const CY: &str = "CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ";
const NEWG: &str = "75hbt6uvDqjPZ9WgFtMhBnTeyHw7cinoHiz4FD2vEz2d";
const V04_LEN: usize = 17_616;
const V04_SHA: &str = "58767be5acd845bb33f24486add9a7c8529d333ea8f095d00d96d0d7c6f34b52";
const W: &str = "8dhWiET8JZY57gnUNcpfdQJGHHRxvtKteTP2LJR2VCEA";

fn td(name: &str) -> Vec<u8> { std::fs::read(format!("{}/testdata/guard84/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap() }
fn st(v: &[&str]) -> Option<gc::St> {
    let has = |x: &str| v.contains(&x);
    let arg = |x: &str| v.iter().position(|y| *y == x).and_then(|i| v.get(i + 1)).map(|s| s.to_string());
    gc::parse(&arg, &has).unwrap()
}

#[test]
fn dip88_cyber_with_its_expect_equals_no_flags() {
    gc::set(None);
    let none = body::golden84();
    assert_eq!(arbx::provenance::sha256_hex(none.as_bytes()), super::dip84_guardcfg_tests::DIP83_GOLDEN.trim(), "no flags = dip87");
    gc::set(st(&["--guard-program", CY, "--guard-expect", &format!("sha:{V04_LEN}:{V04_SHA}")]));
    let cy = body::golden84();
    gc::set(None);
    // by design: "--presend-live-guard deadline" WITHOUT a program flag now takes the run's guard (CYBER..): no longer the error, it is
    // exactly the case with "--presend-live-guard-program CYBER.." given (the same G43 and the same check_wallet answers)
    let cut = |t: &str| -> (Vec<String>, Vec<String>) {
        let (mut keep, mut blk) = (Vec::new(), Vec::new());
        let mut inb = false;
        for l in t.lines() {
            if l.starts_with(r#"g43 ["--presend-live-guard", "deadline"] ->"#) { inb = true; blk.push(l.to_string()); continue; }
            if inb && l.starts_with("  check_wallet") { blk.push(l.to_string()); continue; }
            inb = false; keep.push(l.to_string());
        }
        (keep, blk)
    };
    let ((a, ab), (b, bb)) = (cut(&none), cut(&cy));
    assert!(ab.len() == 1 && ab[0].contains("Err") && ab[0].contains("needs --presend-live-guard-program"), "{ab:?}");
    let explicit: Vec<&str> = none.lines().skip_while(|l| !l.starts_with(&format!(r#"g43 ["--presend-live-guard", "deadline", "--presend-live-guard-program", "{CY}"]"#))).take(3).collect();
    assert_eq!(bb.len(), 3, "{bb:?}");
    assert_eq!(bb[0].split_once(" -> ").unwrap().1, explicit[0].split_once(" -> ").unwrap().1, "the same G43 as with the program flag");
    assert_eq!(&bb[1..], &explicit[1..].iter().map(|s| s.to_string()).collect::<Vec<_>>()[..]);
    let (a, b): (Vec<&str>, Vec<&str>) = (a.iter().map(|s| s.as_str()).collect(), b.iter().map(|s| s.as_str()).collect());
    assert_eq!(a.len(), b.len());
    let mut diff: Vec<(&str, &str)> = a.iter().zip(&b).filter(|(x, y)| x != y).map(|(x, y)| (*x, *y)).collect();
    // by design too: WF1 live without --presend-live-wf1-guard-program takes the run's guard = the answer with that flag given
    let wf1x = a.iter().find(|l| l.starts_with(&format!(r#"wf1 ["--presend-live-wf1-live-allow", "on", "--presend-live-wf1-guard-program", "{CY}"]"#))).unwrap();
    let wi = diff.iter().position(|(x, _)| x.starts_with(r#"wf1 ["--presend-live-wf1-live-allow", "on"] ->"#)).expect("the WF1 line");
    let (x, y) = diff.remove(wi);
    assert!(x.ends_with("Ok(None)") && y.split_once(" -> ").unwrap().1 == wf1x.split_once(" -> ").unwrap().1, "{x} | {y}");
    // only the three hot keys naming ANOTHER program (crowdexit_program / lc_program / lc1_guard_program): refused now, one guard per run
    assert_eq!(diff.len(), 3, "{diff:#?}");
    for (x, y) in &diff {
        assert!(x.contains(NEWG) && y.contains(NEWG), "{x} | {y}");
        assert!(y.contains("one guard per run"), "{y}");
    }
    // every default, every instruction, every check_wallet answer: the same
    for l in a.iter().filter(|l| !l.contains(NEWG) && **l != x) { assert!(b.contains(l), "{l}"); }
}

#[test]
fn dip88_other_program_in_every_guard_instruction() {
    gc::set(st(&["--guard-program", NEWG, "--guard-expect", &format!("tpl:4:18368:296:{V04_SHA}")]));
    let g = arbx::tx::pk(NEWG);
    let user = arbx::tx::pk(W);
    let gd = snipe_guard::client::Guard { deadline: Some(77), floors: vec![([7u8; 32], 5)], max_viol: 0, ..Default::default() };
    // CROWDEXIT (its live check simulates this same instruction: ps43_guard::verify(g.program)) and CROWDEXIT2
    let cx = ps68_cx::Cx68::default().guard();
    let cx2 = ps79_cx2::Cx2::default().guard();
    // --presend-live-guard without a program (PF1 / MC1 / MC3 / T2 / RA live tries)
    let f = ["--presend-live-guard", "deadline"];
    let has = |x: &str| f.contains(&x);
    let arg = |x: &str| f.iter().position(|y| *y == x).and_then(|i| f.get(i + 1)).map(|s| s.to_string());
    let g43 = ps43_guard::G43::from_flags(&has, &arg).unwrap().unwrap();
    for (who, p) in [("crowdexit", cx.program), ("crowdexit2", cx2.program), ("presend-live-guard", g43.program), ("leadcopy", ps71_lc::Keys::defaults().program)] {
        let ix = ps43_guard::guard_ix(p, &gd, user, None);
        assert_eq!(ix.program, g, "{who}");
    }
    // LC1 and WF1 (the 0x57 instruction)
    let lc1 = lc1ctl::Keys::defaults(1_000_000_000).program;
    let argv: Vec<String> = ["snipe_engine", "--presend-live-wf1-live-allow", "on"].iter().map(|s| s.to_string()).collect();
    let wf1 = ps62_wf1::LiveCfg::from_argv(&argv, &D62FLAGS, true, 1_000_000_000, true, 40).unwrap().guard.unwrap();
    for (who, p) in [("lc1", lc1), ("wf1", wf1)] {
        let ix = arbx::wf1_live::guard_ix(p, 100, 1, 1, &[[0x46; 32]], None, None).unwrap();
        assert_eq!(ix.program, g, "{who}");
    }
    gc::set(None);
    assert_eq!(ps43_guard::guard_ix(ps68_cx::Cx68::default().guard().program, &gd, user, None).program, arbx::tx::pk(CY), "no flag: CYBER..");
}

/// a JSON-RPC mock: getAccountInfo answers from `accts` (base58 -> (owner, executable, data)); every request is answered on its connection
fn mock_rpc(accts: std::collections::HashMap<String, (String, bool, Vec<u8>)>) -> String {
    use std::io::{Read, Write};
    use base64::Engine as _;
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let accts = Arc::new(accts);
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { break };
            let accts = accts.clone();
            std::thread::spawn(move || {
                let mut buf: Vec<u8> = Vec::new();
                let mut tmp = [0u8; 65536];
                loop {
                    // one request: the head, then Content-Length bytes
                    let he = loop {
                        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") { break p; }
                        match s.read(&mut tmp) { Ok(0) | Err(_) => return, Ok(n) => buf.extend_from_slice(&tmp[..n]) }
                    };
                    let head = String::from_utf8_lossy(&buf[..he]).to_ascii_lowercase();
                    let cl: usize = head.lines().find_map(|l| l.strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0))).unwrap_or(0);
                    while buf.len() < he + 4 + cl { match s.read(&mut tmp) { Ok(0) | Err(_) => return, Ok(n) => buf.extend_from_slice(&tmp[..n]) } }
                    let req: serde_json::Value = serde_json::from_slice(&buf[he + 4..he + 4 + cl]).unwrap_or_default();
                    buf.drain(..he + 4 + cl);
                    let key = req["params"][0].as_str().unwrap_or("").to_string();
                    let value = match accts.get(&key) {
                        Some((owner, ex, data)) => serde_json::json!({"owner": owner, "executable": ex, "lamports": 1, "rentEpoch": 0, "space": data.len(),
                            "data": [base64::engine::general_purpose::STANDARD.encode(data), "base64"]}),
                        None => serde_json::Value::Null,
                    };
                    let body = serde_json::json!({"jsonrpc": "2.0", "id": req["id"].clone(), "result": {"context": {"slot": 1}, "value": value}}).to_string();
                    let r = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
                    if s.write_all(r.as_bytes()).is_err() { return; }
                }
            });
        }
    });
    format!("http://127.0.0.1:{port}")
}
/// a loader-v3 program `prog` whose programdata holds `elf` (+ zero padding)
fn chain(prog: &str, elf: &[u8]) -> std::collections::HashMap<String, (String, bool, Vec<u8>)> {
    const LDR: &str = "BPFLoaderUpgradeab1e11111111111111111111111";
    let pd = [0x3Du8; 32];
    let mut pa = vec![2u8, 0, 0, 0]; pa.extend_from_slice(&pd);
    let mut pdd = vec![3u8, 0, 0, 0]; pdd.extend_from_slice(&[0u8; 9]); pdd.extend_from_slice(&[0x11u8; 32]); pdd.extend_from_slice(elf); pdd.extend(vec![0u8; 512]);
    [(prog.to_string(), (LDR.to_string(), true, pa)), (b58(&pd), (LDR.to_string(), false, pdd))].into_iter().collect()
}

#[tokio::test(flavor = "current_thread")]
async fn dip88_start_check_on_a_mock_chain_refuses_a_wrong_expect() {
    let user = arbx::tx::pk(W);
    let elf = td("cyber_onchain_20261219.so");
    let url = mock_rpc(chain(CY, &elf[..V04_LEN]));
    let rpc = arbx::rpc::Rpc::new(url);
    // no flags: no check, nothing read
    gc::set(None);
    assert_eq!(gc::start_check(&rpc, user).await.unwrap(), None);
    // CYBER.. + its real hash: verified
    gc::set(st(&["--guard-program", CY, "--guard-expect", &format!("sha:{V04_LEN}:{V04_SHA}")]));
    let ok = gc::start_check(&rpc, user).await.unwrap().unwrap();
    assert!(ok.contains("verified on chain") && ok.contains(V04_SHA), "{ok}");
    // a wrong --guard-expect: refused at start (fail closed)
    gc::set(st(&["--guard-program", CY, "--guard-expect", &format!("sha:{V04_LEN}:{}", "ab".repeat(32))]));
    let e = gc::start_check(&rpc, user).await.unwrap_err().to_string();
    assert!(e.contains("CHECK FAILED") && e.contains("refusing to start"), "{e}");
    gc::set(st(&["--guard-program", CY, "--guard-expect", &format!("sha:{}:{V04_SHA}", V04_LEN - 1)]));
    assert!(gc::start_check(&rpc, user).await.unwrap_err().to_string().contains("refusing to start"));
    // a program that is not on this chain: refused
    gc::set(st(&["--guard-program", NEWG, "--guard-expect", &format!("sha:{V04_LEN}:{V04_SHA}")]));
    assert!(gc::start_check(&rpc, user).await.unwrap_err().to_string().contains("no such account"));
    // a rotation guard (the template with our wallet): verified, and our wallet then counts as compiled in
    let mut t = td("snipe_guard_v04t_template.so");
    let off = t.windows(8).position(|x| x == gc::MAGIC).unwrap() + 16;
    let mut z = t.clone();
    for b in &mut z[off..off + 32] { *b = 0; }
    t[off..off + 32].copy_from_slice(&user);
    let spec = format!("tpl:4:{}:{off}:{}", t.len(), arbx::provenance::sha256_hex(&z));
    let url = mock_rpc(chain(NEWG, &t));
    let rpc = arbx::rpc::Rpc::new(url);
    gc::set(st(&["--guard-program", NEWG, "--guard-expect", &spec]));
    assert!(!gc::is_compiled(&user));
    let ok = gc::start_check(&rpc, user).await.unwrap().unwrap();
    assert!(ok.contains("template iface 4") && gc::is_compiled(&user), "{ok}");
    // the same guard for another wallet: refused
    gc::set(st(&["--guard-program", NEWG, "--guard-expect", &spec]));
    let e = gc::start_check(&rpc, arbx::tx::pk(NEWG)).await.unwrap_err().to_string();
    assert!(e.contains("compiled for wallet") && e.contains("refusing to start"), "{e}");
    gc::set(None);
}
