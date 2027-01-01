// dip118 CREW: the core's own tests (pure; no tape is needed: a made-up stream on the standard curve)
use super::*;

fn pk(n: u32, kind: u8) -> Pk { let mut p = [kind; 32]; p[..4].copy_from_slice(&n.to_le_bytes()); p[8..12].copy_from_slice(&(n ^ 0x5bd1_e995).to_le_bytes()); p }
/// a trade that leaves the reserve at `v` SOL
fn tr(s: u32, i: u32, coin: u32, user: u32, buy: bool, sol: f64, v: f64) -> Tr {
    let vsol = (v * 1e9) as u64; Tr { s, i, j: 0, buy, mint: pk(coin, 1), user: pk(user, 2), payer: pk(user, 2), sol: (sol * 1e9) as u64, tok: (sol * 3.0e13) as u64, vsol, vtok: (3.219e25 / vsol as f64) as u64, fee: 5_000 + user, tip: if user % 2 == 0 { 100_000 } else { 0 }, fbp: 125, nev: 1 }
}
/// a coin born at slot `s0` (first buy at 30 SOL), then a group of `w` wallets at slot `s`, places `i0`, `i0 + step`, ..
fn group(c: &mut Core, coin: u32, s0: u32, s: u32, i0: u32, step: u32, w: &[u32]) {
    c.row(&tr(s0, 1, coin, 900 + coin, true, 1.0, 31.0), true, 0.0);
    let mut v = 31.0; for (k, u) in w.iter().enumerate() { v += 0.5; c.row(&tr(s, i0 + step * k as u32, coin, *u, true, 0.5, v), true, 0.0); }
}
fn finals(c: &mut Core) -> Vec<Box<Eval>> { c.out.drain(..).filter_map(|o| match o { Out::Final(e) => Some(e), Out::Step(_) => None }).collect() }

#[test]
fn crew_key_and_curve() {
    assert_eq!(fm(0), 0); assert_ne!(key(&pk(1, 1)), key(&pk(2, 1))); assert_eq!(key(&[0u8; 32]), 1, "a number of nought becomes one, as in the builder");
    assert!(standard(30_000_000_000, 1_073_000_000_000_000)); assert!(standard(30_050_000_000, 1_073_000_000_000_000)); assert!(!standard(30_070_000_000, 1_073_000_000_000_000), "0.2 % off the curve");
    assert_eq!(NAMES.len(), 117); assert_eq!(INPUTS.len(), 60); let mut u = INPUTS.to_vec(); u.sort(); u.dedup(); assert_eq!(u.len(), 60); for n in INPUTS { let _ = col(n); }
    assert_eq!((col("w"), col("hour"), col("pn"), col("lbsh2")), (0, 46, 47, 116));
}
#[test]
fn crew_a_group_is_an_event() {
    // 2 wallets, neighbours 3 places apart, coin 30 slots old
    let mut c = Core::new(); group(&mut c, 1, 100, 130, 10, 3, &[1, 2]); assert!(finals(&mut c).is_empty(), "nobody knows yet that the group is whole");
    c.row(&tr(131, 0, 2, 7, true, 1.0, 31.0), true, 0.0); let f = finals(&mut c); assert_eq!(f.len(), 1); let e = &f[0];
    assert_eq!((e.slot, e.x_i, e.y_i, e.rows, e.nw), (130, 10, 13, 2, 2)); assert_eq!(e.feat[col("w")], 2.0); assert_eq!(e.feat[col("span")], 3.0); assert_eq!(e.feat[col("age")], 30.0); assert_eq!(e.feat[col("R0")], 31.0); assert_eq!(e.feat[col("R1")], 32.0); assert_eq!(e.feat[col("born")], 1.0); assert_eq!(e.feat[col("ntr")], 1.0); assert!(e.whole);
    assert_eq!(e.feat[col("tipmax")], (100_000f64 + 1.0).log10() as f32); assert_eq!(e.feat[col("pn")], 0.0); assert!(!e.ground, "no record yet: not on the ground");
    // 4 places apart: no group. The same wallet twice: no group. 29 slots old: no group. A sale between: no group
    for (coin, s, step, w) in [(3u32, 130u32, 4u32, [1u32, 2]), (4, 130, 1, [1, 1]), (5, 129, 1, [1, 2])] { let mut c = Core::new(); group(&mut c, coin, 100, s, 10, step, &w); c.tick(200); assert!(finals(&mut c).is_empty(), "{coin}"); }
    let mut c = Core::new(); c.row(&tr(100, 1, 6, 906, true, 1.0, 31.0), true, 0.0); c.row(&tr(130, 5, 6, 1, true, 0.5, 31.5), true, 0.0); c.row(&tr(130, 6, 6, 3, false, 0.2, 31.3), true, 0.0); c.row(&tr(130, 7, 6, 2, true, 0.5, 31.8), true, 0.0); c.tick(200); assert!(finals(&mut c).is_empty());
    // the next slot is another group; more than 100 SOL behind it: none; 13 wallets: none; 12: one
    let mut c = Core::new(); c.row(&tr(100, 1, 7, 907, true, 1.0, 31.0), true, 0.0); c.row(&tr(130, 5, 7, 1, true, 0.5, 31.5), true, 0.0); c.row(&tr(131, 0, 7, 2, true, 0.5, 32.0), true, 0.0); c.tick(200); assert!(finals(&mut c).is_empty());
    let mut c = Core::new(); c.row(&tr(100, 1, 8, 908, true, 1.0, 31.0), true, 0.0); c.row(&tr(130, 5, 8, 1, true, 40.0, 71.0), true, 0.0); c.row(&tr(130, 6, 8, 2, true, 30.0, 100.5), true, 0.0); c.tick(200); assert!(finals(&mut c).is_empty());
    let w: Vec<u32> = (1..=13).collect(); let mut c = Core::new(); group(&mut c, 9, 100, 130, 10, 1, &w); c.tick(200); assert!(finals(&mut c).is_empty());
    let mut c = Core::new(); group(&mut c, 9, 100, 130, 10, 1, &w[..12]); c.tick(200); let f = finals(&mut c); assert_eq!((f.len(), f[0].nw, f[0].rows), (1, 12, 12));
    // outside the tape's window: no event, but the coin's rows count
    let mut c = Core::new(); c.row(&tr(100, 1, 1, 901, true, 1.0, 31.0), false, 0.0); c.row(&tr(130, 5, 1, 1, true, 0.5, 31.5), false, 0.0); c.row(&tr(130, 6, 1, 2, true, 0.5, 32.0), false, 0.0); c.row(&tr(140, 5, 1, 3, true, 0.5, 32.5), true, 0.0); c.row(&tr(140, 6, 1, 4, true, 0.5, 33.0), true, 0.0); c.tick(200);
    let f = finals(&mut c); assert_eq!(f.len(), 1); assert_eq!((f[0].slot, f[0].feat[col("ntr")], f[0].feat[col("nbuyers")]), (140, 3.0, 3.0));
}
#[test]
fn crew_each_step_is_the_event_so_far_and_known_at_its_buy() {
    // a group of 4: a step at the 2nd, 3rd and 4th buy; the last step is the event. Records make it stand on the ground (a pair that met before)
    let run = |cut: usize| -> (Vec<Box<Eval>>, Vec<Box<Eval>>) {
        let mut c = Core::new(); c.steps = true; let mut rows = Vec::new(); for s in 141..=146 { c.size_exact(s, 500); }
        for coin in 1..=3u32 { rows.push(tr(100 + coin, 1, coin, 900 + coin, true, 1.0, 31.0)); rows.push(tr(140 + coin, 5, coin, 1, true, 0.5, 31.5)); rows.push(tr(140 + coin, 6, coin, 2, true, 0.5, 32.0)); rows.push(tr(141 + coin, 9, coin, 5, true, 4.0, 36.0)); }
        rows.push(tr(400, 1, 4, 904, true, 1.0, 31.0)); for (k, u) in [1u32, 2, 3, 4].iter().enumerate() { rows.push(tr(450, 20 + k as u32, 4, *u, true, 0.5, 31.5 + 0.5 * k as f64)); } rows.push(tr(450, 40, 4, 9, false, 0.1, 33.0)); rows.push(tr(451, 1, 5, 8, true, 1.0, 31.0)); rows.sort_by_key(|r| (r.s, r.i));
        let (mut st, mut fi) = (Vec::new(), Vec::new()); for r in rows.iter().take(cut) { c.row(r, true, 3600.0); for o in c.out.drain(..) { match o { Out::Step(e) => st.push(e), Out::Final(e) => fi.push(e) } } } (st, fi) };
    let (st, fi) = run(usize::MAX); let s4: Vec<&Box<Eval>> = st.iter().filter(|e| e.slot == 450).collect(); assert_eq!(s4.iter().map(|e| e.rows).collect::<Vec<_>>(), vec![2, 3, 4], "a step at each buy that lengthens the group");
    let e = fi.iter().find(|e| e.slot == 450).unwrap(); assert!(e.ground && e.feat[col("pn")] == 3.0, "wallets 1 and 2 met in three coins before"); assert_eq!(e.feat[..], s4[2].feat[..], "the event is the last step, number for number"); assert_ne!(s4[0].feat[..], s4[1].feat[..]);
    assert_eq!(e.feat[col("hour")], 6.0, "01:00 UTC is 6 in Pakistan");
    // a stream cut right behind the group's last buy gives that step with the same numbers: nothing of it waits for a later trade
    let (st2, fi2) = run(17); let l = st2.iter().rfind(|e| e.slot == 450).unwrap(); assert_eq!(l.rows, 4); assert_eq!(l.feat[..], e.feat[..]); assert!(fi2.iter().all(|e| e.slot != 450), "the event itself is not out before a later row shows the group is whole");
    for cut in [5usize, 9, 13, 16] { let (a, b) = run(cut); assert!(a.len() <= st.len() && a.iter().zip(&st).all(|(x, y)| x.feat[..] == y.feat[..] && x.seqx == y.seqx), "{cut}"); assert!(b.iter().zip(&fi).all(|(x, y)| x.feat[..] == y.feat[..]), "{cut}"); }
}
#[test]
fn crew_records_enter_65_slots_later_and_the_fused_mean() {
    let mut c = Core::new(); group(&mut c, 1, 100, 130, 10, 1, &[1, 2]); c.row(&tr(131, 0, 1, 3, true, 0.5, 33.0), true, 0.0); c.row(&tr(195, 0, 2, 7, true, 1.0, 31.0), true, 0.0);
    assert_eq!(c.open_events(), 1, "65 slots later is not yet more than 65"); assert!(c.pairs.is_empty());
    c.row(&tr(196, 0, 2, 8, true, 1.0, 32.0), true, 0.0); assert_eq!(c.open_events(), 0); assert_eq!(c.pairs.len(), 1); let g = c.pairs.values().next().unwrap(); assert_eq!((g.rec.n, g.rec.np, g.rec.first, g.rec.last), (1, 1, 130, 130)); assert_eq!(g.ring.len(), 1);
    assert_eq!(c.prints.len(), 3); assert_eq!(c.wrec.len(), 2); assert_eq!(c.launch.len(), 2, "each coin's first buyer at 30 SOL has a record"); assert!(c.mk != 0.0 && c.mq != 0.0);
    // the running means are the fused ones of the frozen binary; the same coin twice counts once, a coin of an earlier day again
    let mut r = Rec::default(); upd(&mut r, 10, 7, 0.013, 0.1, 5.0, 0.011, 0); assert_eq!((r.ew, r.ew2, r.n, r.np, r.win), (0.013, 0.011, 1, 1, 1)); upd(&mut r, 20, 7, -0.004, 0.0, 61.0, 0.002, 0);
    assert_eq!(r.ew, 0.013f32.mul_add(0.8, -0.004f32 * 0.2)); assert_eq!(r.ew2, 0.011f32.mul_add(0.8, 0.002f32 * 0.2)); assert_eq!((r.n, r.np, r.win, r.last, r.first), (1, 2, 1, 20, 10));
    upd(&mut r, 30, 8, f32::NAN, 0.0, 61.0, 0.5, 0); assert_eq!((r.n, r.np, r.sum2), (2, 2, 0.011 + 0.002), "a refused paper buy counts the coin, not the money");
    upd(&mut r, 40, 8, 0.001, 0.0, 61.0, 0.0, 35); assert_eq!(r.n, 3, "the coin's last time was before this day's first slot");
    assert_eq!(stat(&Rec::default()), [0.0, 0.0, 0.0, 0.35]);
}
#[test]
fn crew_the_start_file_gives_the_same_core() {
    let dir = std::env::temp_dir().join(format!("crew-test-{}", std::process::id())); std::fs::create_dir_all(&dir).unwrap(); let p = dir.join("a.crws"); let p = p.to_str().unwrap();
    let feed = |c: &mut Core, from: u32, to: u32| -> Vec<Box<Eval>> { let mut f = Vec::new(); for k in from..to { let s = 100 + 80 * k; c.size_exact(s + 40, 500); c.size_exact(s + 41, 500); group(c, 1 + k % 5 + 10 * (k / 5), s, s + 40, 10, 1, &[1 + k % 3, 2 + k % 3, 40 + k % 4]); c.row(&tr(s + 42, 0, 1 + k % 5 + 10 * (k / 5), 77, true, 3.0, 35.5), true, 0.0); f.extend(finals(c)); } f };
    let mut a = Core::new(); let fa = feed(&mut a, 0, 20); assert!(fa.len() >= 15); a.tape_end(100 + 80 * 20); let h = a.save(p, 100 + 80 * 20, serde_json::json!({"upto": "test"})).unwrap(); assert_eq!(h["wallets"], a.wal.len()); assert_eq!(h["pairs"], a.pairs.len());
    let (mut b, hb) = Core::load(p, &dir).unwrap(); assert_eq!(hb, h); assert_eq!((b.wal.len(), b.prints.len(), b.launch.len(), b.pairs.len(), b.mk.to_bits()), (a.wal.len(), a.prints.len(), a.launch.len(), a.pairs.len(), a.mk.to_bits())); assert!(b.wal.w.is_empty(), "nobody is awake at the start");
    a.tape_start(100 + 80 * 20); b.tape_start(100 + 80 * 20); b.hole = 0; let (x, y) = (feed(&mut a, 20, 40), feed(&mut b, 20, 40)); assert_eq!(x.len(), y.len()); assert!(x.iter().any(|e| e.ground)); for (e, f) in x.iter().zip(&y) { assert_eq!(e.feat[..], f.feat[..]); }
    assert!(b.wal.w.len() < 60 && b.bytes() > 0);
    // the day's turn with a save: everybody back to sleep, the same numbers go on; a second save of the sleeping records is the first one's bytes
    a.turn(100 + 80 * 40); b.turn(100 + 80 * 40); let p2 = dir.join("b.crws"); let p2 = p2.to_str().unwrap(); b.save(p2, 100 + 80 * 40, serde_json::json!({})).unwrap(); b.resleep(p2, &dir).unwrap(); assert!(b.wal.w.is_empty() && b.prints.awake.is_empty());
    let p3 = dir.join("c.crws"); let p3 = p3.to_str().unwrap(); b.save(p3, 100 + 80 * 40, serde_json::json!({})).unwrap(); assert_eq!(std::fs::read(p2).unwrap(), std::fs::read(p3).unwrap());
    let (x, y) = (feed(&mut a, 40, 60), feed(&mut b, 40, 60)); assert_eq!(x.len(), y.len()); for (e, f) in x.iter().zip(&y) { assert_eq!(e.feat[..], f.feat[..]); }
    // a file that is cut, or not ours, is refused; a sleeping file that cannot be read makes the core sick, never a wallet nobody knows
    let bytes = std::fs::read(p).unwrap(); let pc = dir.join("cut.crws"); std::fs::write(&pc, &bytes[..bytes.len() - 7]).unwrap(); assert!(Core::load(pc.to_str().unwrap(), &dir).is_err()); std::fs::write(&pc, b"SL2S....").unwrap(); assert!(Core::load(pc.to_str().unwrap(), &dir).is_err());
    let (mut s, _) = Core::load(p, &dir).unwrap(); s.wal.asleep.as_ref().unwrap().cut_for_test(16); let _ = s.wal.id(key(&pk(2, 2))); assert!(s.sick());
    std::fs::remove_dir_all(&dir).ok();
}
#[test]
fn crew_late_twice_and_off_the_curve() {
    let mut c = Core::new(); group(&mut c, 1, 100, 130, 10, 1, &[1, 2]); c.row(&tr(130, 11, 1, 2, true, 0.5, 32.0), true, 0.0); assert_eq!(c.n.dup, 1, "the same row twice"); c.row(&tr(130, 9, 1, 5, true, 0.5, 32.5), true, 0.0); assert_eq!(c.n.late, 1);
    c.row(&tr(129, 3, 2, 5, true, 0.5, 31.0), true, 0.0); assert_eq!(c.n.late, 2, "a slot that is over");
    c.tick(140); let f = finals(&mut c); assert_eq!(f.len(), 1); assert!(!f[0].whole, "a coin whose row came out of order is not whole any more");
    let mut t = tr(141, 1, 1, 7, true, 0.5, 33.0); t.vtok /= 2; c.row(&t, true, 0.0); assert_eq!(c.n.bad_rows, 1); c.row(&tr(141, 2, 1, 8, true, 0.5, 33.5), true, 0.0); c.row(&tr(141, 3, 1, 9, true, 0.5, 34.0), true, 0.0); c.tick(150); assert!(finals(&mut c).is_empty(), "off the curve once: no group of that coin for the day");
    // a hole: coins born before it are not whole, the next ones are
    let mut c = Core::new(); c.row(&tr(100, 1, 1, 901, true, 1.0, 31.0), true, 0.0); c.hole_at(105); c.row(&tr(110, 1, 2, 902, true, 1.0, 31.0), true, 0.0); for (coin, s) in [(1u32, 140u32), (2, 150)] { c.row(&tr(s, 5, coin, 1, true, 0.5, 31.5), true, 0.0); c.row(&tr(s, 6, coin, 2, true, 0.5, 32.0), true, 0.0); } c.tick(160); let f = finals(&mut c); assert_eq!(f.iter().map(|e| e.whole).collect::<Vec<_>>(), vec![false, true]);
    // a coin first seen in the middle of its life (its first row is not the buy at 30): never whole
    let mut c = Core::new(); c.row(&tr(100, 1, 1, 5, true, 1.0, 40.0), true, 0.0); c.row(&tr(140, 1, 1, 1, true, 0.5, 40.5), true, 0.0); c.row(&tr(140, 2, 1, 2, true, 0.5, 41.0), true, 0.0); c.tick(150); let f = finals(&mut c); assert_eq!((f[0].whole, f[0].feat[col("known")]), (false, 0.0));
}
#[test]
fn crew_block_sizes_place_the_paper_buy() {
    // 105 places behind the group's last buy: with blocks of 200 it stands in the same slot, with blocks of 50 two slots on (behind the big buy that lifts the price over the limit)
    let run = |size: u32, exact: bool| -> (u32, bool) { let mut c = Core::new(); group(&mut c, 1, 100, 130, 10, 1, &[1, 2]); c.row(&tr(132, 3, 1, 5, true, 6.0, 38.0), true, 0.0);
        for s in 130..=132 { if exact { c.size_exact(s, size); } else { c.saw(s, size - 1); } } c.row(&tr(200, 0, 2, 8, true, 1.0, 31.0), true, 0.0); (c.pairs.values().next().unwrap().rec.np, c.n.approx > 0) };
    assert_eq!(run(200, true), (1, false)); assert_eq!(run(50, true), (0, false), "refused: the reserve rose by more than 8 %"); assert_eq!(run(50, false), (0, true), "a guessed block size is counted");
}
#[test]
fn crew_forest_and_model_file() {
    let node = |v: f64, r: u32, f: u16, g: u16| { let mut b = v.to_le_bytes().to_vec(); b.extend(r.to_le_bytes()); b.extend(f.to_le_bytes()); b.extend(g.to_le_bytes()); b };
    let forest = |nodes: &[Vec<u8>], first: &[u32], div: u32, base: f64| { let mut b = Vec::new(); for x in [first.len() as u32, nodes.len() as u32, 60, div] { b.extend(x.to_le_bytes()); } b.extend(base.to_le_bytes()); for f in first { b.extend(f.to_le_bytes()); } for n in nodes { b.extend(n); } b };
    // two trees: x[0] <= 1.5 ? 10 : 20 (a missing value goes left) and x[3] <= -2 ? 1 : (x[0] <= 0 ? 2 : 3)
    let nd = vec![node(1.5, 2, 0, 1), node(10.0, 0, 65535, 0), node(20.0, 0, 65535, 0), node(-2.0, 2, 3, 0), node(1.0, 0, 65535, 0), node(0.0, 4, 0, 0), node(2.0, 0, 65535, 0), node(3.0, 0, 65535, 0)];
    let fb = forest(&nd, &[0, 3], 1, 0.5); let (f, n) = Forest::read(&fb, 60).unwrap(); assert_eq!(n, fb.len()); let mut x = [0f32; 60];
    assert_eq!(f.eval(&x), 0.5 + 10.0 + 2.0); x[0] = 1.5; assert_eq!(f.eval(&x), 0.5 + 10.0 + 3.0); x[0] = 1.5000001; assert_eq!(f.eval(&x), 0.5 + 20.0 + 3.0); x[0] = f32::NAN; assert_eq!(f.eval(&x), 0.5 + 10.0 + 3.0); x[3] = -2.0; assert_eq!(f.eval(&x), 0.5 + 10.0 + 1.0);
    let fr = forest(&nd, &[0, 3], 2, 0.0); let (r, _) = Forest::read(&fr, 60).unwrap(); let x0 = [0f32; 60]; assert_eq!(r.eval(&x0), 6.0, "the random trees' mean");
    for bad in [forest(&[node(1.0, 1, 0, 0), node(1.0, 0, 65535, 0)], &[0], 1, 0.0), forest(&[node(1.0, 2, 60, 0), node(1.0, 0, 65535, 0), node(1.0, 0, 65535, 0)], &[0], 1, 0.0), forest(&[node(1.0, 5, 0, 0), node(1.0, 0, 65535, 0), node(1.0, 0, 65535, 0)], &[0], 1, 0.0), forest(&nd, &[0, 3], 0, 0.0), forest(&nd, &[3, 0], 1, 0.0)] { assert!(Forest::read(&bad, 60).is_err()); }
    assert!(Forest::read(&fb[..fb.len() - 1], 60).is_err()); assert!(Forest::read(&fb, 59).is_err());
    // the model file: head, both forests, its own test rows
    let file = |inputs: &[&str], rows: usize, wrong: bool| { let head = serde_json::to_vec(&serde_json::json!({"inputs": inputs, "slot": 777, "test_rows": rows})).unwrap(); let mut b = MODEL_MAGIC.to_vec(); b.extend((head.len() as u32).to_le_bytes()); b.extend(head); b.extend(&fb); b.extend(&fr);
        for t in 0..rows { let mut x = [0f32; 60]; x[0] = t as f32 * 0.1 - 3.0; x[3] = (t % 7) as f32 - 3.0; for v in x { b.extend(v.to_le_bytes()); } b.extend((f.eval(&x) + if wrong && t == 50 { 1e-12 } else { 0.0 }).to_le_bytes()); b.extend(r.eval(&x).to_le_bytes()); } b };
    let m = Model::read(&file(&INPUTS, 120, false)).unwrap(); assert_eq!((m.slot, m.tested, m.boost.trees(), m.rand.nodes()), (777, 120, 2, 8));
    let mut ft = [0f32; NF]; ft[col("w")] = 2.0; let s = m.score(&ft); assert_eq!(s, (0.5 + 20.0 + 3.0, 11.5, (23.5f32 + 11.5) / 2.0)); assert_eq!(inputs(&ft)[0], 2.0);
    assert!(Model::read(&file(&INPUTS, 120, true)).err().unwrap().contains("test row 50")); assert!(Model::read(&file(&INPUTS, 99, false)).is_err(), "too few test rows"); let mut other = INPUTS; other.swap(0, 1); assert!(Model::read(&file(&other, 120, false)).is_err(), "other inputs");
    let g = file(&INPUTS, 120, false); assert!(Model::read(&g[..g.len() - 3]).is_err()); assert!(Model::read(b"SL3M\x01\0\0\0....").is_err());
}
#[test]
fn crew_ground_blocks_and_paper() {
    let mut f = [0f32; NF]; assert!(!ground(&f)); f[col("pn")] = 2.0; assert!(ground(&f), "a pair that met twice and lost under 2 m"); f[col("mxsh2")] = -2.0; assert!(!ground(&f)); f[col("mxsh")] = 1.01; assert!(ground(&f));
    let mut f = [0f32; NF]; f[col("q1n")] = 1.01; assert!(ground(&f)); f[col("q1sh2")] = -1.0; assert!(!ground(&f)); let mut f = [0f32; NF]; f[col("wp2max")] = 0.1; f[col("jump")] = 0.021; assert!(ground(&f)); f[col("jump")] = 0.02; assert!(!ground(&f));
    // the block table: a signal over .002 on a coin that is not blocked starts a block of 200 slots, bought or not; we buy only the one that starts it, over .003
    let mut b = Blocks::default(); let v = |blocked, starts, would_buy| Verdict { blocked, starts, would_buy };
    assert_eq!(b.signal(1, 1000, 0.002), v(false, false, false)); assert_eq!(b.signal(1, 1000, f32::NAN), v(false, false, false)); assert_eq!(b.signal(1, 1000, 0.0025), v(false, true, false)); assert_eq!(b.signal(1, 1100, 0.9), v(true, false, false)); assert_eq!(b.signal(1, 1199, 0.9), v(true, false, false));
    assert_eq!(b.signal(1, 1200, 0.0031), v(false, true, true)); assert_eq!(b.signal(2, 1200, 0.003), v(false, true, false), "the bar itself is not over it"); assert_eq!(b.signal(1, 1399, 0.01), v(true, false, false)); assert_eq!(b.len(), 2); b.forget(1201); assert!(b.is_empty());
    // the paper: where we stand, when the sale is decided, what it makes
    let r = |s, i, buy, v| PRow { s, i, j: 0, buy, v }; let rows = vec![r(100, 10, true, 40.0), r(100, 14, true, 40.3), r(101, 2, true, 40.5), r(103, 0, false, 40.2), r(106, 1, true, 41.0)];
    assert_eq!((land_row(&rows, (100, 10)), land_row(&rows, (100, 13)), land_row(&rows, (100, 14)), land_row(&rows, (100, u32::MAX)), land_row(&rows, (101, 1)), land_row(&rows, (999, 0))), (0, 0, 1, 1, 1, 4));
    assert_eq!(sale_slot(&rows, 0, 100), 104, "the buy in slot 101 moves it; slots 102 and 103 have none"); assert_eq!(sale_slot(&rows, 2, 101), 104); assert_eq!(sale_slot(&rows, 3, 103), 106, "our landing slot counts as a slot with a buy; a buy in the slot of the decision does not call it off"); assert_eq!(sale_slot(&rows[..1], 0, 100), 103);
    let many: Vec<PRow> = (0..400).map(|k| r(100 + k, 0, true, 40.0 + k as f64 * 0.01)).collect(); assert_eq!(sale_slot(&many, 0, 100), 300, "200 slots at most");
    // bought and sold at once behind the same row: the two fees and the price we moved ourselves
    let (n, c) = money(&rows, 0, 0, 0.49); let q = 0.49 / 1.0125; let tok = K / 40.0 - K / (40.0 + q); let back = ((40.0 + q) - K / (K / (40.0 + q) + tok)) * 0.9875 - 0.49; assert!((n - back).abs() < 1e-12 && (c - back).abs() < 1e-12 && n < -0.0119 && n > -0.0123, "{n}");
    // sold behind later buys: normal keeps their SOL on top of ours, cautious is sold at the recorded reserve
    let (n, c) = money(&rows, 0, 2, 0.49); assert!(n > c && c < 0.0, "{n} {c}"); let w = 40.0 + q + 0.5; assert!((n - ((w - K / (K / w + tok)) * 0.9875 - 0.49)).abs() < 1e-12); assert!((c - ((40.5 - K / (K / 40.5 + tok)) * 0.9875 - 0.49)).abs() < 1e-12);
    let (n3, _) = money(&rows, 0, 3, 0.49); assert!(n3 < n, "a sale in front of ours takes from it");
    assert_eq!((TRIP_COST, REFUSED_COST, LIMIT, SIZE, GAP, BAR_BLOCK, BAR_BUY, QUIET, HOLD_MAX, CLOSE), (0.0035, 0.0006, 1.02, 0.49, 200, 0.002, 0.003, 2, 200, 65), "the frozen form's numbers");
}
/// dip121 (a fault run found the line unguarded): a sleeping record of a TABLE (wallets' records, fee prints, launchers, old coins) that cannot be read makes the core SICK, by each of the
/// three ways a table is asked; it is never taken for "a key nobody knows". (A key in front of the file's first needs no read: that one is simply unknown.) The engine's thread is ready
/// only while the core is not sick (ps125_crew.rs `ready`; dip118_crew_a_table_that_cannot_be_read_gives_no_pick)
#[test]
fn crew_a_table_whose_sleeping_record_cannot_be_read_makes_the_core_sick() {
    let dir = std::env::temp_dir().join(format!("crew-tab-{}", std::process::id())); std::fs::create_dir_all(&dir).unwrap(); let p = dir.join("a.crws"); let p = p.to_str().unwrap();
    let mut a = Core::new(); let mut n = 0; for k in 0..20u32 { let s = 100 + 80 * k; a.size_exact(s + 40, 500); a.size_exact(s + 41, 500); group(&mut a, 1 + k % 5 + 10 * (k / 5), s, s + 40, 10, 1, &[1 + k % 3, 2 + k % 3, 40 + k % 4]); a.row(&tr(s + 42, 0, 1 + k % 5 + 10 * (k / 5), 77, true, 3.0, 35.5), true, 0.0); n += finals(&mut a).len(); }
    assert!(n >= 15); a.tape_end(100 + 80 * 20); a.save(p, 100 + 80 * 20, serde_json::json!({"upto": "test"})).unwrap();
    let mut seen = 0;
    for which in 0..3 { for ask in 0..3 {
        let (mut s, _) = Core::load(p, &dir).unwrap(); assert!(!s.sick());
        { let t = match which { 0 => &mut s.wrec, 1 => &mut s.prints, _ => &mut s.launch }; assert!(t.asleep.as_ref().is_some_and(|x| !x.is_empty()), "table {which} has sleeping records"); assert!(t.awake.is_empty());
          assert!(t.peek(0).is_none() && !t.sick, "a key in front of the file's first: unknown, and no read"); t.asleep.as_ref().unwrap().cut_for_test(0);
          match ask { 0 => assert!(t.peek(u64::MAX).is_none()), 1 => assert!(!t.has(u64::MAX)), _ => { let _ = t.entry(u64::MAX); } }
          assert!(t.sick, "table {which}, asked in way {ask}: the read failed and it is not sick"); }
        assert!(s.sick(), "table {which}, way {ask}: the core is not sick"); seen += 1;
    } }
    assert_eq!(seen, 9);
    // the old coins' table (another record length): the same line
    let (mut s, _) = Core::load(p, &dir).unwrap(); if s.old.asleep.as_ref().is_some_and(|x| !x.is_empty()) { s.old.asleep.as_ref().unwrap().cut_for_test(0); assert!(!s.old.has(u64::MAX)); assert!(s.old.sick && s.sick()); }
    // a record that is there and can be read leaves it healthy
    let (mut s, _) = Core::load(p, &dir).unwrap(); let (k, _) = s.prints.asleep.as_ref().unwrap().rows(0, 1).unwrap(); assert!(s.prints.has(k[0]) && !s.prints.sick && !s.sick() && s.prints.awake.len() == 1);
    std::fs::remove_dir_all(&dir).ok();
}
