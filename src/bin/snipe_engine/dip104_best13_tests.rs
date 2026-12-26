// =====================================================================================================================
// PLANTEST of best13.json (26 Dec 2026; sniper-landing-1226/landlaw/plans, sha256 9aa056c9...; its copy in testdata/dip104_plans/, checked here) through
// THE ENGINE'S OWN CODE. This file is the same in the dip104 worktree (the send plan's code there is dip103's, c586c1b2: the engine of r148) and in the
// dip106 worktree (the merge with dip105's "sp1_max_tries" and "gbx_fee"). Nothing is sent: the sender thread runs dry. The five questions:
//  1 the reader: accepted, its name line, warnings                                   2 the exact transactions of one BAM / Harmonic / Jito coin-slot
//  3 a window's first slots under --presend-live-front 6:12, and the spacing         4 the lanes' budgets a second (39 / 20 / 5)
//  5 the switch from beat1_free live to this file while the engine runs: the keys, the spent budget, a window that is open
// Every `PLANTEST13` line goes into /home/it/sniper-handoff/dip104/PLANTEST.md.
// =====================================================================================================================
use super::*;

const BEST13: &str = "9aa056c9d0a855656f00d71dcf6e128cf12df014e7e0244a06a9f17a368a3d8f";
fn best13() -> Plan { plan_of(&bytes_of("best13"), BEST13, &lanes148()).unwrap().0 }
/// what landlaw's FINAL.txt says a slot is: (CU price, Jito tip) x tries; the fees if every try lands and fails
fn final_says(lt: usize) -> (Vec<((u64, u64), usize)>, u64) {
    match lt {
        0 => (vec![((50_000, 0), 6)], 6 * 10_500),
        1 => (vec![((1_000, 250_000), 4), ((1_000, 2_500_000), 4), ((50_000, 0), 5)], 5 * 10_500 + 8 * 5_110),
        _ => (vec![((1_000, 0), 13)], 13 * 5_110),
    }
}

#[test]
fn dip104_best13_reader() {
    let lanes = lanes148();
    let b = bytes_of("best13");
    assert_eq!(sp::sha256_hex(&b), BEST13, "the copy in testdata is the study's file");
    let (p, id) = plan_of(&b, BEST13, &lanes).unwrap_or_else(|e| panic!("best13 REFUSED: {e}"));
    println!("PLANTEST13 reader best13.json: ACCEPTED, {} bytes, tag \"{}\"", b.len(), tag_of(&p, &id));
    println!("PLANTEST13 reader the engine's own words: {}", p.desc());
    println!("PLANTEST13 reader warnings: {}", if p.desc().contains("BELOW") { "A CU LIMIT WARNING (see the words above)" } else { "none (the reader's one warning is a CU limit below the most a fill was seen to use; this file names no CU limit)" });
    assert_eq!(p.arms.iter().map(|a| a.0.as_str()).collect::<Vec<_>>(), ["ra", "rec1", "sr1", "t2"], "bn1 and sl1 are not in the file: their tries stay today's");
    let b1 = file("beat1");
    for (n, a) in &p.arms {
        assert!(a.pass && a.first_slots == 0, "{n}");
        assert_eq!(a.cells.iter().map(|c| c.is_some()).collect::<Vec<_>>(), [n != "rec1", true, true, false, false], "{n}: Firedancer and every other client stay today's; RECON has no BAM cell");
        let h = a.cells[1].as_ref().unwrap();
        assert_eq!((h.tries, h.prices.clone(), h.floors, h.cu_limit), (Some(13), vec![(50_000, 5), (1_000, 8)], Some(6), None));
        assert_eq!(h.tips, vec![(0, 5), (250_000, 4), (2_500_000, 4)]);
        let j = a.cells[2].as_ref().unwrap();
        assert_eq!((j.tries, j.prices.clone(), j.floors, j.cu_limit, j.tips.len()), (Some(13), vec![(1_000, 13)], None, None, 0));
        for (lt, c) in [(1usize, h), (2, j)] {
            assert_eq!(count(c.lanes.as_ref().unwrap().iter().map(|s| s.as_str())), vec![("astralane-ps", 1), ("flashblock-ps", 8), ("speedlanding-ps", 4)]);
            assert_eq!(c.lanes, b1.arm(n).unwrap().cells[lt].as_ref().unwrap().lanes, "{n} {}: the lane list is beat1's, in beat1's order", LT[lt]);
        }
        if n != "rec1" {
            let c = a.cells[0].as_ref().unwrap();
            assert_eq!((c.tries, c.prices.clone(), c.floors, c.cu_limit, c.tips.len(), c.lanes.is_none()), (Some(6), vec![(50_000, 6)], None, None, 0, true));
        }
    }
    println!("PLANTEST13 reader cells: t2 / ra / sr1 = bam 6 x 50000 (NO lane list: the run's own BAM route), harmonic 13 = prices 5 x 50000 + 8 x 1000, Jito tip 5 x 0 + 4 x 250000 + 4 x 2500000, floors 6, 13 lanes; jito 13 x 1000, 13 lanes | rec1 = harmonic and jito only");
    println!("PLANTEST13 reader lanes: Harmonic and Jito = beat1's list word for word (8 flashblock-ps, 4 speedlanding-ps, 1 astralane-ps); BAM: beat1 named {:?}, best13 names none", b1.arm("t2").unwrap().cells[0].as_ref().unwrap().lanes.as_ref().unwrap());
    let mut x = b.clone(); let i = x.iter().position(|c| *c == b'6').unwrap(); x[i] = b'7';
    let e = plan_of(&x, BEST13, &lanes).unwrap_err(); assert!(e.contains("its sha256 is"), "{e}");
    let e = plan_of(&b, FILES[1].1, &lanes).unwrap_err(); assert!(e.contains("\"sp1_plan_sha256\" says"), "{e}");
    let e = plan_of(&b, BEST13, &["flashblock-ps".to_string(), "speedlanding-ps".to_string()]).unwrap_err(); assert!(e.contains("\"astralane-ps\" is not a lane of --presend-live-routes"), "{e}");
    println!("PLANTEST13 reader refused as it must be: a changed byte, beat1_free's sha256 with this file, a run without astralane-ps");
    assert_eq!((fee(110_000, 1_000), fee(110_000, 50_000)), (5_110, 10_500));
    println!("PLANTEST13 fees a failed try at CU limit 110000: price 1000 = {} lamports (with or without a Jito tip: a failed try pays no tip), price 50000 = {}", fee(110_000, 1_000), fee(110_000, 50_000));
}

/// ONE COIN-SLOT PER LEADER TYPE AND ARM with the plan live: every try is the transaction composed here from the public builders (its signature = every
/// byte), with the price and the tip the plan's own step gives its place in the slot. Printed: the order, the table against FINAL.txt's, the engine's record
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip104_best13_exact_transactions() {
    let _g = locks();
    const Z: u64 = 1_340_000;
    book(Z);
    let p = best13();
    let mut t = th148(cfg148(&[]), [None; 3]).await;
    put(&t.p.sh, Some(st104(true, Ab::Odd, &p, 2_500_000)));
    let mut turn = Turn::default();
    let mut id = 10_430_001u64;
    for (lt, cl) in [(0usize, "AgaveBam"), (1, "HarmonicFiredancer"), (2, "JitoLabs")] {
        for arm in [0u8, 1, 2 + x90::SR1 as u8, 2 + x90::REC1 as u8] {
            id += 2;
            let cell = p.arm(arm_s(arm)).and_then(|a| a.cells[lt].clone());
            let slot = at(Z, lt, 10 + arm as u64);
            let w0 = { let w = t.win(id, arm, slot, true); x90::del(id); w };
            let n = cell.as_ref().and_then(|c| c.tries).unwrap_or(12) as usize;
            let v = t.alone(id, arm, slot, true, n);
            assert!(v.iter().all(|r| r["client"] == cl && r["dry"] == true && r["slot"] == slot));
            let Some(c) = cell else {
                for r in &v {
                    let lane = turn.next(&t, r["path"].as_str().unwrap());
                    assert_eq!(r["sig"].as_str().unwrap(), want(&w0, r, 110_000, 50_000, lane, None).0, "{cl} {}: today's try", arm_s(arm));
                    assert!(r["sp1"]["why"] == "no_cell" && r["sp1"]["grp"] == "out", "{r}");
                }
                let (pr, ln, fe) = slot_table(&v);
                println!("PLANTEST13 tx {:8} {:4}: NO CELL = today's sending ({} tries shown): (price, Jito tip) x tries {pr:?}, lanes {ln:?}, fees if all fail {fe}", LT[lt], arm_s(arm), v.len());
                continue;
            };
            let mut seq = Vec::new();
            for (i, r) in v.iter().enumerate() {
                let (_, price, tip) = c.step(i as u32, true).unwrap();
                let price = price.unwrap();
                let lane_name = r["path"].as_str().unwrap();
                if let Some(l) = &c.lanes { assert_eq!(lane_name, l[(r["n"].as_u64().unwrap() as usize + id as usize) % l.len()], "{cl} try {i}: the plan's lane"); }
                let lane = turn.next(&t, lane_name);
                let jito = (tip > 0).then(|| (jt::account(r["n"].as_u64().unwrap() + id * 3), tip));
                let (sig, bytes) = want(&w0, r, 110_000, price, lane, jito);
                assert_eq!((r["sig"].as_str().unwrap(), r["bytes"].as_u64()), (&sig[..], Some(bytes as u64)), "{cl} {} try {i}: {r}", arm_s(arm));
                assert_eq!((r["cu"].as_u64(), r["cu_price"].as_u64(), r["tip"].as_u64(), r["sp1"]["tip"].as_u64().unwrap_or(0), r["sp1"]["on"].as_bool(), r["sp1"]["grp"].as_str()), (Some(110_000), Some(price), Some(MB + tip), tip, Some(true), Some("plan")), "{r}");
                assert!(r["sp1"].get("tip_capped").is_none() && r["sp1"].get("tip_no").is_none() && r["sp1"].get("late").is_none(), "{r}");
                // THE TIP'S PLACE: one transfer of 49 bytes BEHIND everything else (the same try without it is 49 bytes shorter and its other bytes are equal)
                if tip > 0 { assert_eq!(want(&w0, r, 110_000, price, lane, None).1 + 49, bytes); }
                seq.push(format!("{}{}@{}", price, if tip > 0 { format!("+tip {tip}") } else { String::new() }, lane_name.trim_end_matches("-ps")));
            }
            let (pr, ln, fe) = slot_table(&v);
            let (fp, ff) = final_says(lt);
            let s = &t.ev("sp1_slot", id)[0];
            assert_eq!((s["tries"].as_u64(), s["fee"].as_u64(), s["mode"].as_str(), s["on"].as_bool(), s["grp"].as_str(), s["lt"].as_str()), (Some(n as u64), Some(fe), Some("live"), Some(true), Some("plan"), Some(LT[lt])), "{s}");
            // a tipped try pays 5,110 if it fails, a 50,000 try 10,500: by the try's own price
            let dear_tipped = v.iter().filter(|r| r["sp1"]["tip"].as_u64().unwrap_or(0) > 0 && r["cu_price"].as_u64() != Some(1_000)).count();
            println!("PLANTEST13 tx {:8} {:4}: {} tries, CU limit 110000 | (price, Jito tip) x tries {pr:?} | lanes {ln:?} | fees if all {} fail {fe} lamports | sp1_slot: fee {}, fee_today {} for {} tries of today, extra {}, floors {}, tip_max {} | bytes {:?}",
                LT[lt], arm_s(arm), v.len(), v.len(), s["fee"], s["fee_today"], s["tries_today"], s["extra"], s["floors"], s["tip_max"], count(v.iter().map(|r| r["bytes"].as_u64().unwrap())));
            println!("PLANTEST13 claim {:8} {:4}: FINAL.txt says {fp:?} and {ff} lamports if all fail: {}{}", LT[lt], arm_s(arm),
                if (pr.clone(), fe) == (fp.clone(), ff) { "THE SAME".to_string() } else { format!("NOT THE SAME: the engine sends {pr:?}, {fe} lamports") },
                if dear_tipped > 0 { format!(" | {dear_tipped} TIPPED tries carry the 50000 price: each pays 10500 if it fails, not 5110") } else { String::new() });
            println!("PLANTEST13 order {:8} {:4} (window {id}): {}", LT[lt], arm_s(arm), seq.join(" | "));
        }
    }
    // a second and third Harmonic T2 window: is the order the same in every window?
    for k in 0..2u64 {
        id += 2;
        let c = p.arm("t2").unwrap().cells[1].clone().unwrap();
        let slot = at(Z, 1, 30 + k);
        let v = t.alone(id, 0, slot, true, 13);
        let seq: Vec<String> = v.iter().enumerate().map(|(i, r)| { let _ = turn.next(&t, r["path"].as_str().unwrap()); let (_, price, tip) = c.step(i as u32, true).unwrap(); assert_eq!((r["cu_price"].as_u64(), r["sp1"]["tip"].as_u64().unwrap_or(0)), (price, tip)); format!("{}{}@{}", price.unwrap(), if tip > 0 { format!("+tip {tip}") } else { String::new() }, r["path"].as_str().unwrap().trim_end_matches("-ps")) }).collect();
        println!("PLANTEST13 order harmonic t2   (window {id}): {}", seq.join(" | "));
    }
    // THE CONTROL: an even window under "sp1_ab": "odd" = today's transactions
    for (lt, cl, price) in [(0usize, "AgaveBam", 50_000u64), (1, "HarmonicFiredancer", 50_000), (2, "JitoLabs", 1_000)] {
        id += 1; if id % 2 == 1 { id += 1; }
        let slot = at(Z, lt, 40);
        let w0 = t.win(id, 0, slot, true);
        let v = t.alone(id, 0, slot, true, 12);
        for r in &v {
            let lane = turn.next(&t, r["path"].as_str().unwrap());
            assert_eq!(r["sig"].as_str().unwrap(), want(&w0, r, 110_000, price, lane, None).0, "{cl} even window: today's try");
            assert_eq!((r["sp1"]["grp"].as_str(), r["sp1"]["on"].as_bool(), r["tip"].as_u64()), (Some("today"), Some(false), Some(MB)), "{r}");
        }
        let (pr, ln, fe) = slot_table(&v);
        println!("PLANTEST13 tx {:8} EVEN window (the control: today's sending; 12 a slot in a window's first 6 slots, then 6): {} tries | (price, Jito tip) x tries {pr:?} | lanes {ln:?} | fees if all fail {fe} (6 tries: {})", LT[lt], v.len(), fe / 2);
    }
    t.end();
    lat::test_book(0, None);
}

/// THE REAL SIZE: a T2 try with CROWDEXIT's live set of 8 floors, as r148 sends it. The Harmonic cell says "floors": 6
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip104_best13_floors_at_the_real_size() {
    let _g = locks();
    let _h = ps79_cx2::Hold::take();
    const Z: u64 = 1_350_000;
    book(Z);
    let p = best13();
    let mut t = th148(cfg148(&[]), [None; 3]).await;
    put(&t.p.sh, Some(st104(true, Ab::Odd, &p, 2_500_000)));
    let user = key().verifying_key().to_bytes();
    let mut turn = Turn::default();
    for (k, (lt, floors)) in [(0usize, 8u64), (1, 6), (2, 8)].into_iter().enumerate() {
        let (id, slot) = (10_440_001 + 2 * k as u64, at(Z, lt, 10));
        let c = p.arm("t2").unwrap().cells[lt].clone().unwrap();
        let n = c.tries.unwrap() as usize;
        let (g, h) = (g43(8), hset(8));
        ps79_cx2::test_live_set(id, Some(Arc::new(CxLive { g: g.clone(), h, nosnap: false, ga: None })));
        let w0 = t.win(id, 0, slot, true);
        let v = t.alone(id, 0, slot, true, n);
        ps79_cx2::test_live_set(id, None);
        for (i, r) in v.iter().enumerate() {
            let (_, price, tip) = c.step(i as u32, true).unwrap();
            let nf = r["crowdexit2"]["n_floors"].as_u64().unwrap();
            assert_eq!((nf, r["sp1"]["tip"].as_u64().unwrap_or(0)), (floors, tip), "{} try {i}: {r}", LT[lt]);
            assert!(r["bytes"].as_u64().unwrap() <= 1232 && r["sp1"].get("tip_no").is_none(), "{r}");
            let lane = turn.next(&t, r["path"].as_str().unwrap());
            let gi = g.ix_ga(user, r["deadline"].as_u64().unwrap(), &h, nf as usize, None, None);
            let jito = (tip > 0).then(|| (jt::account(r["n"].as_u64().unwrap() + id * 3), tip));
            assert_eq!(r["sig"].as_str().unwrap(), want_g(&w0, r, 110_000, price.unwrap(), lane, jito, gi).0, "{} try {i}", LT[lt]);
        }
        println!("PLANTEST13 floors {:8} t2 with CROWDEXIT's 8 floors live: (floors, tipped) x tries {:?}, bytes {:?} (test token; the lookup table off; the run's loaded-data-limit instruction is not in a test try)", LT[lt],
            count(v.iter().map(|r| (r["crowdexit2"]["n_floors"].as_u64().unwrap(), r["sp1"]["tip"].as_u64().unwrap_or(0) > 0))), count(v.iter().map(|r| r["bytes"].as_u64().unwrap())));
    }
    t.end();
    lat::test_book(0, None);
}

/// T2 windows `wins` (id, leader type) that send for `slots` slots of 216 ms from now, in real time, each with the start flag's dense front
/// (--presend-live-front 6:12: 12 tries a slot in a window's first 6 slots, then 6). `mid`: at this slot the sender is given another state.
/// -> each window's tries; what was not sent, by reason; every lane's busiest second; the first slot
fn run13(t: &mut Th, base: u64, wins: &[(u64, usize)], slots: u64, mut mid: Option<(u64, State)>) -> (Vec<Vec<serde_json::Value>>, Vec<(String, u64)>, Vec<(String, usize)>, u64) {
    let sh = t.sh();
    if let Some(b) = BLOCKHASH_CACHE.lock().unwrap().as_mut() { b.1 = Instant::now(); }
    let skips0 = sh.skips.lock().unwrap().clone();
    let s0 = at(base, wins[0].1, 10);
    sh.slot.store(s0, Ordering::Relaxed);
    for (id, _) in wins {
        let w = t.win(*id, 0, s0, true);
        let now = arbx::fast::mono_ns();
        t.push(SWin { st_ns: now, en_slot: s0 + slots + 5, pace: pl::Pace::with_front(now, 6, SLOT216, Some((6, 12))), ..w });
    }
    let t0 = Instant::now();
    for k in 0..slots {
        if mid.as_ref().is_some_and(|m| m.0 == k) { put(&sh, Some(mid.take().unwrap().1)); }
        sh.slot.store(s0 + k, Ordering::Relaxed);
        while t0.elapsed() < Duration::from_nanos((k + 1) * SLOT216) { t.drain(); std::thread::sleep(Duration::from_micros(500)); }
    }
    sh.wins.lock().unwrap().clear();
    t.run(5);
    let per: Vec<Vec<serde_json::Value>> = wins.iter().map(|(id, _)| t.tries(*id)).collect();
    let skips = sh.skips.lock().unwrap().clone();
    let mut not_sent: Vec<(String, u64)> = skips.iter().map(|(k, v)| (k.to_string(), v - skips0.get(k).copied().unwrap_or(0))).filter(|x| x.1 > 0).collect();
    not_sent.sort();
    let all: Vec<&serde_json::Value> = per.iter().flatten().collect();
    let mut peak = Vec::new();
    for (l, _) in count(all.iter().map(|r| r["path"].as_str().unwrap().to_string())) {
        let mut ts: Vec<u64> = all.iter().filter(|r| r["path"] == l.as_str()).map(|r| r["t"].as_u64().unwrap()).collect();
        ts.sort();
        peak.push((l, (0..ts.len()).map(|i| ts[i..].iter().take_while(|x| **x < ts[i] + 1_000_000_000).count()).max().unwrap_or(0)));
    }
    for (id, _) in wins { x90::del(*id); }
    (per, not_sent, peak, s0)
}
/// tries a slot; the gaps between two tries that follow each other in one slot, ms: least / middle / most
fn shape(v: &[serde_json::Value], s0: u64, slots: u64) -> (Vec<usize>, String) {
    let mut gaps: Vec<f64> = Vec::new();
    let per = (0..slots).map(|k| { let mut ts: Vec<u64> = v.iter().filter(|r| r["slot"] == s0 + k).map(|r| r["t"].as_u64().unwrap()).collect(); ts.sort(); gaps.extend(ts.windows(2).map(|w| (w[1] - w[0]) as f64 / 1e6)); ts.len() }).collect();
    gaps.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (per, if gaps.is_empty() { "-".into() } else { format!("{:.1} / {:.1} / {:.1} ms", gaps[0], gaps[gaps.len() / 2], gaps[gaps.len() - 1]) })
}

/// A WINDOW'S FIRST SLOTS AND THE LANES, in real time with r148's start flags (6 a slot, front 6:12, 130 a second in all, 40 a lane entry) and the lanes'
/// own budgets a second (39 / 20 / 5: the most the journals of r145 - r148 show a lane carry in one second; the server's config is not read)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip104_best13_front_spacing_and_lanes() {
    let _g = locks();
    let was = arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed);
    arbx::feeds::entries::set_slot_us(SLOT216 / 1_000);
    const Z: u64 = 1_360_000;
    book(Z);
    let p = best13();
    let mut id = 10_450_001u64;
    for lim in [[Some(39u32), Some(20), Some(5)], [None, None, None]] {
        let mut t = th148(cfg148(&[]), lim).await;
        put(&t.p.sh, Some(st104(true, Ab::Odd, &p, 2_500_000)));
        let name = lim.map(|x| x.map_or("none".to_string(), |v| v.to_string())).join(" / ");
        for (lt, cl, want) in [(0usize, "BAM", 6usize), (1, "Harmonic", 13), (2, "Jito", 13)] {
            // ---- one plan window alone, 10 slots: its first 6 are the dense front's
            id += 2;
            let (per, ns, peak, s0) = run13(&mut t, Z, &[(id, lt)], 10, None);
            let (n, gaps) = shape(&per[0], s0, 10);
            let sent: usize = n.iter().sum();
            println!("PLANTEST13 front budgets {name} | {cl:8} ONE PLAN window, 10 slots (the first 6 = the dense front's): tries a slot {n:?} (the cell says {want}) | gaps inside a slot least / middle / most {gaps} | by lane {:?} | NOT SENT {ns:?} | most in one second {peak:?}",
                count(per[0].iter().map(|r| r["path"].as_str().unwrap().to_string())));
            assert!(sent + 1 >= 10 * want && sent <= 10 * want + 1 && ns.is_empty(), "{cl}: {sent} of {} | {ns:?}", 10 * want);
            // (a slot's first or last try can fall a moment to either side of the slot's edge)
            assert!(n.iter().all(|x| x + 1 >= want && *x <= want + 1), "{cl}: THE PLAN'S NUMBER IN EVERY SLOT, the first six too: {n:?}");
            std::thread::sleep(Duration::from_millis(1_100));
            // ---- the control: an even window, today's sending
            id += 2;
            let (per, ns, peak, s0) = run13(&mut t, Z, &[(id + 1, lt)], 10, None);
            let (n, gaps) = shape(&per[0], s0, 10);
            println!("PLANTEST13 front budgets {name} | {cl:8} a CONTROL window (today), 10 slots: tries a slot {n:?} | gaps {gaps} | by lane {:?} | NOT SENT {ns:?} | most in one second {peak:?}", count(per[0].iter().map(|r| r["path"].as_str().unwrap().to_string())));
            std::thread::sleep(Duration::from_millis(1_100));
            // ---- two plan windows on two coins at once
            id += 2;
            let (per, ns, peak, s0) = run13(&mut t, Z, &[(id, lt), (id + 2, lt)], 10, None);
            id += 2;
            let due = ns.iter().map(|x| x.1).sum::<u64>() + per.iter().map(|v| v.len() as u64).sum::<u64>();
            println!("PLANTEST13 lanes budgets {name} | {cl:8} TWO PLAN windows at once, 10 slots: tries a slot {:?} and {:?} | NOT SENT {ns:?} of {due} due | most in one second {peak:?}", shape(&per[0], s0, 10).0, shape(&per[1], s0, 10).0);
            std::thread::sleep(Duration::from_millis(1_100));
            // ---- a plan window and a control window at once
            id += 2;
            let (per, ns, peak, s0) = run13(&mut t, Z, &[(id, lt), (id + 1, lt)], 10, None);
            id += 2;
            let due = ns.iter().map(|x| x.1).sum::<u64>() + per.iter().map(|v| v.len() as u64).sum::<u64>();
            println!("PLANTEST13 lanes budgets {name} | {cl:8} a PLAN and a CONTROL window at once, 10 slots: tries a slot {:?} (plan) and {:?} (control) | NOT SENT {ns:?} of {due} due | most in one second {peak:?}", shape(&per[0], s0, 10).0, shape(&per[1], s0, 10).0);
            std::thread::sleep(Duration::from_millis(1_100));
        }
        t.end();
    }
    arbx::feeds::entries::set_slot_us(was);
    lat::test_book(0, None);
}

/// THE SWITCH WHILE RUNNING, the sender's side: a window is open and sending under beat1_free (r148's plan now) when the sender is given best13.
/// Which plan does each of its tries follow, slot by slot
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip104_best13_switch_with_a_window_open() {
    let _g = locks();
    let was = arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed);
    arbx::feeds::entries::set_slot_us(SLOT216 / 1_000);
    const Z: u64 = 1_370_000;
    book(Z);
    let (old, new) = (file("beat1_free"), best13());
    let mut t = th148(cfg148(&[]), [None; 3]).await;
    let mut id = 10_460_001u64;
    for (lt, cl) in [(0usize, "BAM"), (1, "Harmonic"), (2, "Jito")] {
        id += 2;
        put(&t.p.sh, Some(st104(true, Ab::Odd, &old, 2_500_000)));
        t.run(20);
        let (per, ns, _, s0) = run13(&mut t, Z, &[(id, lt)], 8, Some((4, st104(true, Ab::Odd, &new, 2_500_000))));
        for k in 0..8u64 {
            let v: Vec<&serde_json::Value> = per[0].iter().filter(|r| r["slot"] == s0 + k).collect();
            let plans = count(v.iter().map(|r| (r["sp1"]["plan"].as_str().unwrap_or("-").to_string(), r["sp1"]["grp"].as_str().unwrap_or("-").to_string())));
            let pr = count(v.iter().map(|r| (r["cu_price"].as_u64().unwrap(), r["sp1"]["tip"].as_u64().unwrap_or(0))));
            println!("PLANTEST13 switch {cl:8} window {id}, slot {k}{}: {} tries | plan and group {plans:?} | (price, Jito tip) x tries {pr:?}", if k == 4 { " (THE NEW PLAN IS GIVEN AT ITS START)" } else { "" }, v.len());
            // no try of one slot mixes a price of one plan with a tip of the other: every try is whole under the plan its record names
            for r in &v {
                let tag = r["sp1"]["plan"].as_str().unwrap_or("");
                if k >= 5 { assert!(tag.starts_with("best13@"), "slot {k}: {r}"); }
                if k <= 3 { assert!(tag.starts_with("beat1-free@"), "slot {k}: {r}"); }
            }
        }
        assert!(ns.is_empty(), "{ns:?}");
        std::thread::sleep(Duration::from_millis(1_100));
    }
    t.end();
    arbx::feeds::entries::set_slot_us(was);
    lat::test_book(0, None);
}

/// THE SWITCH WHILE RUNNING, the keys: r148 as the lead says it runs (beat1_free live in odd windows, tip_cap 2,500,000, sp1_fee_cap 0.30) and then the
/// new file written straight over it with "sp1": "live" still in the file. Is anything held, what happens to the budget already spent, and what does
/// FINAL.txt's "sp1_fee_cap": 0.15 do
#[test]
fn dip104_best13_switch_keys_and_budget() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5A; 32]);
    let mut c = ctx148("b13sw");
    let (bf, b13) = (copy(&c, "beat1_free"), copy(&c, "best13"));
    let k = |mode: &str, path: &str, sha: &str, cap: &str| format!("\"sp1\": \"{mode}\", \"sp1_plan\": \"{path}\", \"sp1_plan_sha256\": \"{sha}\", \"tip_cap\": 2500000, \"tip_ab\": \"off\", \"sp1_ab\": \"odd\", \"sp1_fee_cap\": {cap}");
    c.keys(&k("log", &bf, FILES[1].1, "0.3")); c.keys(&k("live", &bf, FILES[1].1, "0.3"));
    let tf = c.g().f[0].tag;
    assert_eq!((c.st(), c.g().k.cap, c.g().k.tip.cap), (Some((true, Ab::Odd, vec![tf])), 300_000_000, 2_500_000));
    assert!(tf.starts_with("beat1-free@82a1503d"));
    // money already counted under beat1_free: a Harmonic fill's 2,500,000 tip, and failed tries
    let sh_h = sp::today_share(10_500, sp::interval(SLOT216, 13), sp::interval(SLOT216, 6));
    let mut t = t94(1, 1, 950, G_PLAN, tf, 1_000, sh_h);
    (t.lt, t.x) = (1, T96 { on: true, plan: 2_500_000, tip: 2_500_000, nf: 6, ..Default::default() });
    c.tri(t);
    let mut v = serde_json::json!({"ev": "presend_live_fill", "w": 1, "n": 1}); c.p.sp1_rec(&mut v); c.p.sp1_tick(); c.drain();
    let spent = c.g().extra;
    assert_eq!(spent, 2_500_000);
    // ---- THE DIRECT SWITCH: the new path and its sha256, "live" still written, the same caps
    let n = c.lines.len();
    c.keys(&k("live", &b13, BEST13, "0.3"));
    let tb = c.g().f[0].tag;
    say(&c, n, "the new file over a live plan");
    println!("PLANTEST13 switch keys: after the new file with \"live\" still written: in force {:?}, held {}, cap reached {}, mode {}; spent before {:.6} SOL, after {:.6} SOL", c.st(), c.g().held, c.g().budget, c.g().eff.0.s(), spent as f64 / 1e9, c.g().extra as f64 / 1e9);
    assert_eq!((c.st(), c.g().held, c.g().budget, c.g().eff.0, c.g().extra), (Some((true, Ab::Odd, vec![tb])), false, false, M3::Live, spent), "live at once under the new plan; the spent budget is the run's, not the plan's");
    assert!(tb.starts_with("best13@9aa056c9"));
    // ---- a mistake in the switch: the new path with the OLD sha256: refused, the old... the plan in force stays, live
    c.keys(&k("live", &bf, FILES[1].1, "0.3"));
    let n = c.lines.len();
    c.keys(&k("live", &b13, FILES[1].1, "0.3"));
    let r = c.ev("sp1_plan").pop().unwrap();
    assert!(r["ok"] == false && r["in_use"] == tf, "{r}");
    assert_eq!(c.st(), Some((true, Ab::Odd, vec![tf])));
    say(&c, n, "the new path with the old sha256");
    c.keys(&k("live", &b13, BEST13, "0.3"));
    // ---- FINAL.txt's cap: "sp1_fee_cap": 0.15. Below what is spent: nothing happens...
    let n = c.lines.len();
    c.keys(&k("live", &b13, BEST13, "0.15"));
    assert_eq!((c.g().k.cap, c.g().eff.0, c.g().budget), (150_000_000, M3::Live, false));
    say(&c, n, "cap 0.15 with 0.0025 spent");
    // ... back to 0.30, more money counted (failed dear tries, as a BAM plan would cost) until 0.16 SOL is spent under the cap of 0.30
    c.keys(&k("live", &b13, BEST13, "0.3"));
    let share = sp::today_share(10_500, sp::interval(SLOT216, 12), sp::interval(SLOT216, 6));
    let mut i = 0u64;
    while c.g().extra < 160_000_000 { i += 1; assert!(i < 100_000); let s = c.tri(t94(1_001, i as u32, 2_000 + i / 12, G_PLAN, tb, 389_675, share)); c.fails(s, 2_001 + i / 12, i % 1_000); }
    assert_eq!((c.g().eff.0, c.g().budget), (M3::Live, false), "0.16 spent under a cap of 0.30: live");
    // ... and now the cap is lowered to 0.15 while 0.16 is spent
    let n = c.lines.len();
    c.keys(&k("live", &b13, BEST13, "0.15")); c.p.sp1_tick(); c.drain();
    say(&c, n, "cap 0.15 with 0.16 spent");
    println!("PLANTEST13 switch keys: cap lowered to 0.15 with {:.4} SOL already spent in the run: mode {}, cap reached {}, in force {:?}", c.g().extra as f64 / 1e9, c.g().eff.0.s(), c.g().budget, c.st());
    // one more counted lamport decides it if the key alone did not
    if c.g().eff.0 == M3::Live { let s = c.tri(t94(1_003, 1, 3_000, G_PLAN, tb, 389_675, share)); c.fails(s, 3_001, 7); c.p.sp1_tick(); c.drain(); println!("PLANTEST13 switch keys: after the next failed dear try: mode {}, cap reached {}", c.g().eff.0.s(), c.g().budget); }
    assert!(c.g().budget && c.g().eff.0 == M3::Log);
    c.p.bh90.sp1.status_at_zero(); c.p.sp1_tick(); c.drain();
    println!("PLANTEST13 switch keys [status] {}", c.lines.iter().rev().find(|l| l.starts_with("SP1 status")).unwrap().chars().take(300).collect::<String>());
}
