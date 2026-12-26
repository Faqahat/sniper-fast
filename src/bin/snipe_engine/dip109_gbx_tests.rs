// =====================================================================================================================
// dip109 engine tests: what the independent review of dip107 (review 107) asked for in GBX's book of copies (ps105_gbx.rs, send/gbx.rs)
//  (a) "NOT KNOWN" COUNTS ONLY FROM A NODE THAT HAS REACHED THE COPY'S SLOT + 150: from a node behind that, or an answer without its slot, the fee
//      stays held, the copy stays in the book, it is asked again; what such a node DOES know still counts. The same for the probe's verdict
//  (b) TWO AND MORE RESTARTS: a copy nobody has an answer for goes on from engine to engine; its failed landing is the alarm under any of them,
//      its fee is counted once; one that is answered leaves the file
// =====================================================================================================================
use super::dip105_gbx_tests::{handler, keys, lane, list, mock, ONE};
use super::dip107_gbxlive_tests::{book_copy, buy, dir, exec_at, failed, main_loop, mode, open, out, settle, sig, walk, USER};
use super::*;
use mock::Reply;
use prost::Message;

const ROOMY: &str = r#"{"gbx": "live", "gbx_fee": 2200000, "gbx_run_fee_cap": 0.02, "gbx_max_fills": 9}"#;
fn l1() -> Vec<Lane> { vec![lane("gbx-test", "http://127.0.0.1:9", "fra", 5, 0x91)] }
fn on(p: &mut PsLive) { keys(p, r#"{"gbx": "log"}"#); keys(p, ROOMY); }
/// the main loop asks once and has its answer
fn once(p: &mut PsLive) {
    let (n, t0) = (p.bh90.gbx.asks.0 + p.bh90.gbx.asks.1, Instant::now());
    p.bh90.gbx.ask_next = None;
    while p.bh90.gbx.asks.0 + p.bh90.gbx.asks.1 == n { p.gbx_tick(); assert!(t0.elapsed() < Duration::from_secs(4), "no answer"); std::thread::sleep(Duration::from_millis(2)); }
}
/// a JSON-RPC server on this machine: `f(request)` = the answer's body
async fn rpc_mock(f: impl Fn(&str) -> String + Send + Sync + 'static) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let f = Arc::new(f);
    tokio::spawn(async move { loop {
        let Ok((mut c, _)) = l.accept().await else { return };
        let f = f.clone();
        tokio::spawn(async move {
            let mut b: Vec<u8> = Vec::new();
            loop {
                let (head, len) = loop {
                    if let Some(i) = b.windows(4).position(|w| w == b"\r\n\r\n") {
                        let h = String::from_utf8_lossy(&b[..i]).to_lowercase();
                        let len = h.lines().find_map(|x| x.strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap())).unwrap_or(0);
                        if b.len() >= i + 4 + len { break (i + 4, len); }
                    }
                    let mut t = [0u8; 8192];
                    match c.read(&mut t).await { Ok(0) | Err(_) => return, Ok(k) => b.extend_from_slice(&t[..k]) }
                };
                let r = f(&String::from_utf8_lossy(&b[head..head + len]));
                b.drain(..head + len);
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{r}", r.len()).as_bytes()).await;
            }
        });
    } });
    url
}

#[test]
fn dip109_final_no() {
    assert_eq!((HOLD, BH_LIFE), (300, 150));
    for (ctx, slot, yes) in [(Some(1_149), 1_000u64, false), (Some(1_150), 1_000, true), (Some(9_999), 1_000, true), (Some(0), 1_000, false), (Some(1_000), 1_000, false), (None, 1_000, false), (None, 0, false), (Some(u64::MAX), 1_000, true)] { assert_eq!(final_no(ctx, slot), yes, "{ctx:?} {slot}"); }
}

/// (a) the main loop with the chain as the test plays it
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip109_gbx_not_known_from_a_node_that_is_behind() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let d = dir("d109behind");
    let s0 = 6_100_000u64;
    let ctx = Arc::new(Mutex::new(Some(s0 - 1_000)));
    let mk = |name: &str| {
        let (mut p, atx, orx) = main_loop(l1(), &d.join(name).display().to_string());
        let c = ctx.clone(); p.bh90.gbx.probe.ctx = Some(Arc::new(move || *c.lock().unwrap()));
        on(&mut p); assert_eq!(mode(&p), 2);
        exec_at(&mut p, s0 - 1);
        (p, atx, orx)
    };
    let (mut p, atx, orx) = mk("a.gbxcaps");
    book_copy(&mut p, &atx, 61, [0x61; 32], sig(0x61), s0, 2_200_000);
    walk(&mut p, s0 - 1, s0 + HOLD + 1);
    p.tick(s0 + HOLD + 1, None); let _ = out(&orx);
    // a node 1,000 slots behind, one a slot short of the copy's life, an answer that does not say its slot: the fee stays held, the copy in the book, asked for again
    for c in [Some(s0 - 1_000), Some(s0 + BH_LIFE - 1), None] {
        *ctx.lock().unwrap() = c; once(&mut p); p.tick(s0 + HOLD + 1, None);
        let x = &p.bh90.gbx.copies[&sig(0x61)];
        assert_eq!((open(&p), x.ask > 0, x.fin, mode(&p)), ((1, 0, 2_200_000), true, true, 2), "{c:?}");
    }
    // ... said once, not at every answer (again every 30)
    let (r, l) = out(&orx);
    assert_eq!((l.iter().filter(|x| x.contains("the node that answers our reads is BEHIND (it stands at slot 6099000")).count(), l.iter().filter(|x| x.contains("BEHIND")).count(), p.bh90.gbx.ask_old), (1, 1, 3), "{l:?}");
    assert!(r.iter().any(|x| x["ev"] == "gbx_chain" && x["ctx_slot"] == s0 - 1_000 && x["read_ok"] == true) && r.iter().any(|x| x["ev"] == "gbx_chain" && x["ctx_slot"].is_null()));
    for _ in 3..31 { once(&mut p); } assert_eq!(out(&orx).1.iter().filter(|x| x.contains("BEHIND")).count(), 1, "said again after 30");
    // the node gets there: now the answer is final, the fee is given back
    *ctx.lock().unwrap() = Some(s0 + BH_LIFE); once(&mut p); p.tick(s0 + HOLD + 1, None);
    assert_eq!((open(&p), p.bh90.gbx.copies.len(), p.bh90.gbx.ask_old), ((0, 0, 0), 0, 0));
    // A GAP OF THE FEED while the copy is young: a node at the tip cannot vouch yet; the window's place and the fee stay; no word about a node that is behind
    let s1 = s0 + 1_000; walk(&mut p, s0 + HOLD + 1, s1);
    book_copy(&mut p, &atx, 62, [0x62; 32], sig(0x62), s1, 2_200_000);
    p.stall43(true, 5); p.tick(s1 + 20, None); let _ = out(&orx);
    assert!(p.bh90.gbx.copies[&sig(0x62)].ask > 0);
    *ctx.lock().unwrap() = Some(s1 + 20); once(&mut p); p.tick(s1 + 20, None);
    assert_eq!((open(&p), p.bh90.gbx.copies[&sig(0x62)].ask > 0, out(&orx).1.iter().any(|x| x.contains("BEHIND"))), ((1, 1, 2_200_000), true, false));
    // WHAT A NODE KNOWS COUNTS WHEREVER IT STANDS: the same node now has it, FAILED: the alarm
    p.bh90.gbx.probe.reader = Some(Arc::new(move |s, _| (Some(0), Some(s.iter().map(|_| Some((s1 + 9, false))).collect()))));
    once(&mut p);
    let c = p.bh90.gbx.caps.clone().unwrap(); assert_eq!((c.failed, c.fees, mode(&p)), (1, 2_200_000, 1));
    let _ = std::fs::remove_dir_all(&d);
}

/// (a) THE REAL READ (JSON-RPC, the answer's own context.slot): review 107's case "[null], node 1,000 slots behind the copy", and the same node when it is there
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dip109_gbx_the_real_read_looks_at_the_nodes_slot() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let s0 = 6_200_000u64;
    let body = |c: Option<u64>| format!(r#"{{"jsonrpc":"2.0","id":1,"result":{{"context":{{{}}},"value":[null]}}}}"#, c.map_or(r#""apiVersion":"2.1""#.to_string(), |c| format!(r#""apiVersion":"2.1","slot":{c}"#)));
    for (k, (c, freed)) in [(Some(s0 - 1_000), false), (Some(s0 + BH_LIFE - 1), false), (None, false), (Some(s0 + BH_LIFE), true)].into_iter().enumerate() {
        let d = dir(&format!("d109rpc{k}"));
        let (mut p, atx, orx) = main_loop(l1(), &d.join("a.gbxcaps").display().to_string());
        let b = body(c); let asked = Arc::new(Mutex::new(String::new())); let a2 = asked.clone();
        let url = rpc_mock(move |q| { *a2.lock().unwrap() = q.to_string(); b.clone() }).await;
        p.bh90.gbx.probe.reader = None;
        p.rpc = Arc::new(rpc::Rpc::race(vec![rpc::Endpoint { name: format!("d109-{k}"), url, bearer: None }]));
        on(&mut p);
        exec_at(&mut p, s0 - 1);
        book_copy(&mut p, &atx, 61, [0x61; 32], sig(0x61), s0, 2_200_000);
        walk(&mut p, s0 - 1, s0 + HOLD + 1); p.tick(s0 + HOLD + 1, None);
        once(&mut p); p.tick(s0 + HOLD + 1, None);
        assert!(asked.lock().unwrap().contains("getSignatureStatuses") && asked.lock().unwrap().contains("searchTransactionHistory"), "{}", asked.lock().unwrap());
        assert_eq!((open(&p).2, p.bh90.gbx.copies.len(), p.bh90.gbx.asks), (if freed { 0 } else { 2_200_000 }, !freed as usize, (1, 0)), "{c:?}");
        assert_eq!(out(&orx).1.iter().any(|x| x.contains("BEHIND")), !freed, "{c:?}");
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// (a) THE PROBE'S LAST READ: "the chain knows none of them" from a node that is behind is no pass
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip109_gbx_a_probe_read_by_a_node_that_is_behind_is_no_pass() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    const Z: u64 = 9_910_000;
    let m = mock::start(handler(|_| Reply::ok(arbx::send::jito::SendBundleResponse { uuid: "u".into() }.encode_to_vec()))).await;
    // (the node's slot, what it knows of the probe) -> the verdict; both probes are for slot Z + 2, the next connected one
    for (k, (ctx, known, want)) in [(Some(Z + 2 + BH_LIFE - 1), false, "unconfirmed"), (None, false, "unconfirmed"), (Some(Z + 2 + BH_LIFE), false, "pass"), (Some(Z + 1), true, "LANDED")].into_iter().enumerate() {
        let d = dir(&format!("d109probe{k}"));
        let (mut p, _atx, orx) = main_loop(vec![lane("gbx-test", &m.url, "fra", 5, 0x92)], &d.join("a.gbxcaps").display().to_string());
        let pr = &mut p.bh90.gbx.probe;
        (pr.guard, pr.watch) = (Some(GuardEnc { disc: 15, op: 5, acct: false }), Some(Duration::from_millis(50)));
        pr.reader = Some(Arc::new(move |s, end| (Some(1), end.then(|| s.iter().map(|_| known.then_some((Z + 2, false))).collect()))));
        pr.ctx = Some(Arc::new(move || ctx));
        *BLOCKHASH_CACHE.lock().unwrap() = Some(([0x5A; 32], Instant::now(), 1_000));
        p.sh.slot.store(Z, Ordering::Relaxed);
        list(&p.sh, Z, &[(Z + 2, "fra"), (Z + 3, "fra")], unix_ms(), None);
        keys(&mut p, r#"{"gbx": "log"}"#); keys(&mut p, r#"{"gbx": "probe", "gbx_probe_n": 2}"#);
        let t0 = Instant::now();
        let v = loop { p.gbx_tick(); if let Some(x) = out(&orx).0.into_iter().find(|x| x["ev"] == "gbx_probe_result") { break x; } assert!(t0.elapsed() < Duration::from_secs(6)); std::thread::sleep(Duration::from_millis(5)); };
        assert_eq!((v["verdict"].as_str(), p.bh90.gbx.eff, p.bh90.gbx.held, p.bh90.gbx.caps.as_ref().unwrap().failed > 0), (Some(want), Mode::Log, true, known), "{ctx:?}: {v}");
        let _ = std::fs::remove_dir_all(&d);
    }
    *BLOCKHASH_CACHE.lock().unwrap() = None;
}

/// (b) review 107's case: engine 1 sends copies; engines 2 and 3 open the file and die; engine 4 is the one that sees them land FAILED
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip109_gbx_two_and_three_restarts() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let d = dir("d109two");
    let s0 = 60_000_000_000u64;
    let file = |p: &str| gbx::Caps::parse(&std::fs::read_to_string(p).unwrap()).unwrap();
    let names = |v: &[gbx::OutCopy]| v.iter().map(|o| (o.sig[0], o.slot, o.w)).collect::<Vec<_>>();
    for engines in [2u64, 3, 4] {
        let caps = d.join(format!("a{engines}.gbxcaps")).display().to_string();
        { let (mut p, atx, _o) = main_loop(l1(), &caps); on(&mut p); book_copy(&mut p, &atx, 81, [0x81; 32], sig(0x81), s0, 2_200_000); book_copy(&mut p, &atx, 82, [0x82; 32], sig(0x82), s0 + 1, 2_200_000); }
        for e in 2..engines { let (mut p, _a, _o) = main_loop(l1(), &caps); p.sh.slot.store(s0 + 10 * e, Ordering::Relaxed); on(&mut p);
            assert_eq!((names(&file(&caps).ghosts), file(&caps).fees, mode(&p)), (vec![(0x81, s0, 81), (0x82, s0 + 1, 82)], 4_400_000, 1)); }
        let (mut p, _a, orx) = main_loop(l1(), &caps);
        // (the chain cannot be asked here: the feed alone shows it)
        p.bh90.gbx.probe.reader = Some(Arc::new(|_, _| (None, None)));
        p.sh.slot.store(s0 + 40, Ordering::Relaxed); on(&mut p);
        assert_eq!((p.bh90.gbx.copies.len(), p.bh90.gbx.caps.as_ref().unwrap().starts, p.bh90.gbx.caps.as_ref().unwrap().fees), (2, engines, 4_400_000), "{engines}: known, each fee counted once");
        let fees0 = p.st.fees;
        failed(&mut p, sig(0x81), s0 + 60, 2_205_000); failed(&mut p, sig(0x81), s0 + 60, 2_205_000);
        let (r, l) = out(&orx);
        let c = p.bh90.gbx.caps.clone().unwrap();
        assert_eq!((c.failed, c.fees, p.st.fees - fees0, r.iter().filter(|x| x["ev"] == "gbx_failed" && x["ghost"] == true).count()), (1, 4_400_000, 2_205_000, 1), "{engines}");
        assert!(l.iter().any(|x| x.contains("failed_on_chain")));
        // the one that is answered left the file; the other one is still there; and no live in this run
        assert_eq!((names(&file(&caps).ghosts), file(&caps).failed), (vec![(0x82, s0 + 1, 82)], 1));
        p.sh.slot.store(s0 + 302, Ordering::Relaxed); on(&mut p); assert_eq!((mode(&p), p.bh90.gbx.held), (1, true), "{engines}: no live in this run");
    }
    // WHAT EVERY ENGINE HAD OUT IS THERE UNDER THE NEXT ONES, each fee once: engine 1's copy, then engine 2's own (live again after 300 slots)
    let caps = d.join("b.gbxcaps").display().to_string();
    { let (mut p, atx, _o) = main_loop(l1(), &caps); on(&mut p); book_copy(&mut p, &atx, 81, [0x81; 32], sig(0x81), s0, 2_200_000); }
    { let (mut p, atx, _o) = main_loop(l1(), &caps); p.bh90.gbx.probe.reader = Some(Arc::new(|_, _| (None, None))); p.sh.slot.store(s0 + 400, Ordering::Relaxed); on(&mut p); assert_eq!(mode(&p), 2);
      book_copy(&mut p, &atx, 91, [0x91; 32], sig(0x91), s0 + 401, 1_000_000);
      let f = file(&caps); assert_eq!((names(&f.out), names(&f.ghosts), f.fees), (vec![(0x91, s0 + 401, 91)], vec![(0x81, s0, 81)], 2_200_000)); }
    let (mut p, _a, _o) = main_loop(l1(), &caps); p.sh.slot.store(s0 + 410, Ordering::Relaxed); on(&mut p);
    let f = file(&caps); assert_eq!((f.out.len(), names(&f.ghosts), f.fees, f.starts), (0, vec![(0x81, s0, 81), (0x91, s0 + 401, 91)], 3_200_000, 3));
    // ANSWERED FOR (the chain, a node far enough, knows neither): at their end they leave the book AND the file; the next engine has nothing to carry
    exec_at(&mut p, s0 + 409); walk(&mut p, s0 + 409, s0 + 401 + HOLD + 1); p.tick(s0 + 401 + HOLD + 1, None); settle(&mut p); p.bh90.gbx.ask_next = None; p.tick(s0 + 401 + HOLD + 1, None);
    settle(&mut p); p.tick(s0 + 401 + HOLD + 1, None);
    let f = file(&caps); assert_eq!((p.bh90.gbx.copies.len(), f.ghosts.len(), f.fees), (0, 0, 3_200_000), "the fees stay counted as paid");
    let (mut p, _a, _o) = main_loop(l1(), &caps); p.sh.slot.store(s0 + 900, Ordering::Relaxed); on(&mut p);
    assert_eq!((p.bh90.gbx.copies.len(), p.bh90.gbx.caps.as_ref().unwrap().fees, mode(&p)), (0, 3_200_000, 2));
    // a copy that FILLED under a later engine is one fill more, its fee once, and it leaves the file
    let caps = d.join("c.gbxcaps").display().to_string();
    { let (mut p, atx, _o) = main_loop(l1(), &caps); on(&mut p); book_copy(&mut p, &atx, 84, [0x84; 32], sig(0x84), s0, 2_200_000); }
    { let (mut p, _a, _o) = main_loop(l1(), &caps); p.sh.slot.store(s0 + 20, Ordering::Relaxed); on(&mut p); }
    let (mut p, _a, _o) = main_loop(l1(), &caps); p.bh90.gbx.probe.reader = Some(Arc::new(move |s, _| (Some(0), Some(vec![Some((s0, true)); s.len()]))));
    p.sh.slot.store(s0 + 40, Ordering::Relaxed); on(&mut p); once(&mut p);
    let f = file(&caps); assert_eq!((f.fills, f.fees, f.ghosts.len(), f.failed), (1, 2_200_000, 0, 0));
    let _ = buy;
    let _ = std::fs::remove_dir_all(&d);
}
