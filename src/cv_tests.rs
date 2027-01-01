// dip121 CV: the core's own tests (pure; no tape is needed: hand-made rows on the standard curve and in a pool). The parity with the study on whole tapes is
// src/bin/cv_replay.rs + tools/cv_par.py: every input of every moment of 27 and 28 Dec to the bit.
use super::*;

pub const K0: f64 = 32_190_000.0;
/// a LightGBM text of one tree: input `feat` at or under `thr` -> `lo`, else `hi`
pub fn lgb_text(feat: usize, thr: f64, lo: f64, hi: f64) -> String {
    format!("tree\nversion=v4\nnum_class=1\nnum_tree_per_iteration=1\nlabel_index=0\nmax_feature_idx=136\nobjective=regression\n\nTree=0\nnum_leaves=2\nnum_cat=0\nsplit_feature={feat}\nsplit_gain=1\nthreshold={thr:?}\ndecision_type=2\nleft_child=-1\nright_child=-2\nleaf_value={lo:?} {hi:?}\nleaf_weight=1 1\nleaf_count=1 1\ninternal_value=0\ninternal_weight=0\ninternal_count=2\nis_linear=0\nshrinkage=1\n\n\nend of trees\n\nfeature_importances:\n")
}
/// the toy models: a trade over .9 SOL forecasts +0.2, a smaller one -0.1 (the largest of the four)
pub fn toy_models() -> Vec<u8> {
    let t: Vec<String> = (0..4).map(|h| if h == 0 { lgb_text(10, 0.9, -0.1, 0.2) } else { lgb_text(10, 0.9, -0.2, 0.1) }).collect(); let m: Vec<Lgb> = t.iter().map(|x| Lgb::parse(x).unwrap()).collect();
    let rows: Vec<([f32; NX], [f64; 4])> = (0..8).map(|k| { let mut x = [0f32; NX]; x[10] = 0.3 * k as f32; let p = [m[0].predict(&x), m[1].predict(&x), m[2].predict(&x), m[3].predict(&x)]; (x, p) }).collect();
    let names = ["m_0.txt", "m_1.txt", "m_2.txt", "m_3.txt"]; let tx: Vec<(&str, &str)> = names.iter().zip(&t).map(|(n, x)| (*n, x.as_str())).collect(); Models::pack("toy", &tx, &rows)
}
pub fn toy_head(last_slot: u32) -> serde_json::Value { serde_json::json!({"asof": "20261230_0350", "last_tape": "20261229_0353", "last_slot": last_slot, "w_tapes": ["20261229_0353"], "roll_tapes": ["20261229_0353"], "group_sizes": [1, 0, 0, 0], "land": (0..64).map(|_| serde_json::json!([100, 0, 3])).collect::<Vec<_>>(), "ours": [777u64], "tips": [bs58::encode([0x77u8; 32]).into_string()]}) }
/// wallet 5: scores 1..6 (x .01), wallet 6: in group 1; wallet 7: a score and group 3
pub fn toy_rows() -> Vec<(u64, [f64; 6], u8)> { vec![(5, [0.01, 0.02, 0.03, 0.04, 0.05, 0.06], 0), (6, [0.0; 6], 1), (7, [0.1, 0.0, 0.0, 0.0, 0.5, 1.0], 3)] }
fn dir(tag: &str) -> std::path::PathBuf { let d = std::env::temp_dir().join(format!("cv-{tag}-{}", std::process::id())); std::fs::create_dir_all(&d).unwrap(); d }
pub fn core(tag: &str) -> Core { let d = dir(tag); let p = d.join("t.cvt"); Table::write(p.to_str().unwrap(), toy_head(1000), &toy_rows()).unwrap(); let mut c = Core::new(Table::load(p.to_str().unwrap(), &d).unwrap()); c.model = Some(Models::read(&toy_models()).unwrap()); c.sizes.exact = Some((0, vec![1000; 4000])); std::fs::remove_dir_all(&d).ok(); c }
/// a curve row that moves the reserve from `v0` to `v1` SOL
pub fn cr(s: u32, i: u32, coin: u64, user: u64, v0: f64, v1: f64) -> Row { Row { s, i, pool: false, bad: false, nev: 1, coin, user, fee: 5e-6, v: v1 as f32, k: K0 as f32, ds: (v1 - v0) as f32, dq: (K0 / v1 - K0 / v0) as f32, kx: 0 } }
/// a pool row: quote reserve `y0` -> `y1` SOL at K = `k`
fn pr(s: u32, i: u32, coin: u64, user: u64, y0: f64, y1: f64, k: f64) -> Row { Row { s, i, pool: true, bad: false, nev: 1, coin, user, fee: 5e-6, v: y1 as f32, k: k as f32, ds: (y1 - y0) as f32, dq: (k / y1 - k / y0) as f32, kx: 0 } }
fn launch(c: &mut Core, coin: u64, slot: u32) { c.launch(&LaunchIn { coin, slot, creator: 900 + coin, name: coin, cfee: 0.00161, nix: 12, refused: false, cre_in_day: true }); }
fn take(c: &mut Core) -> (Vec<Mom>, Vec<Out>) { (std::mem::take(&mut c.moms), std::mem::take(&mut c.out)) }

#[test]
fn cv_half_is_numpys() {
    for (x, h) in [(0.05, 0.04998779296875), (0.049999, 0.04998779296875), (0.050004, 0.050018310546875), (-0.031, -0.0310058593750000), (-9.0, -9.0), (0.3333333, 0.333251953125), (1e-5, 1.0013580322265625e-05), (0.0, 0.0), (1.0, 1.0), (0.2, 0.199951171875), (-0.1, -0.0999755859375)] { assert_eq!(half(x), h, "{x}"); }
    assert!(half(0.0500030) <= BAR_BUY && half(0.0500032) > BAR_BUY, "the study's bar after its rounding"); assert_eq!(half(70000.0), f64::INFINITY);
}
#[test]
fn cv_lightgbm_text_and_the_model_file() {
    let t = lgb_text(10, 0.9, -0.1, 0.2); let m = Lgb::parse(&t).unwrap(); assert_eq!((m.trees(), m.nodes(), m.nf), (1, 1, 137)); let mut x = [0f32; NX];
    assert_eq!(m.predict(&x), -0.1); x[10] = 0.9; assert_eq!(m.predict(&x), -0.1, "the input goes in as f64: 0.9f32 is just under the cut 0.9"); x[10] = 0.900_000_1; assert_eq!(m.predict(&x), 0.2); x[10] = f32::NAN; assert_eq!(m.predict(&x), -0.1, "no missing-value kind: a NaN is 0");
    // an input that stands exactly AT a cut goes left ("<=")
    let half_cut = Lgb::parse(&lgb_text(10, 0.5, -0.1, 0.2)).unwrap(); x[10] = 0.5; assert_eq!(half_cut.predict(&x), -0.1); x[10] = 0.500_000_06; assert_eq!(half_cut.predict(&x), 0.2);
    // two trees add up; a tree of one leaf
    let two = t.replace("\n\nend of trees", "Tree=1\nnum_leaves=1\nnum_cat=0\nleaf_value=0.5\nshrinkage=1\n\nend of trees"); let m2 = Lgb::parse(&two).unwrap(); assert_eq!(m2.trees(), 2); x[10] = 1.0; assert_eq!(m2.predict(&x), 0.2 + 0.5);
    // what the walk does not know is refused, never guessed
    for (a, b) in [("decision_type=2", "decision_type=0"), ("decision_type=2", "decision_type=10"), ("num_cat=0", "num_cat=1"), ("objective=regression", "objective=binary sigmoid:1"), ("end of trees", "end"), ("split_feature=10", "split_feature=137"), ("left_child=-1", "left_child=-3"), ("shrinkage=1\n", ""), ("leaf_value=-0.1 0.2", "leaf_value=-0.1"), ("num_class=1", "num_class=3"), ("objective=regression\n", "objective=regression\naverage_output\n")] { assert!(t.contains(a)); assert!(Lgb::parse(&t.replace(a, b)).is_err(), "{b}"); }
    // the model file: the four texts as they are, each with its sha256, and test rows that must come out to the bit
    let b = toy_models(); let m = Models::read(&b).unwrap(); assert_eq!((m.m.len(), m.tested, m.sha.len()), (4, 8, 4)); let mut x = [0f32; NX]; x[10] = 2.0; assert_eq!(m.predict(&x), [0.2, 0.1, 0.1, 0.1]);
    let at = b.windows(9).position(|w| w == b"threshold").unwrap(); let mut c = b.clone(); c[at + 10] = b'1'; assert!(Models::read(&c).err().unwrap().contains("sha256"), "a changed text");
    let mut c = b.clone(); let n = c.len(); c[n - 1] ^= 0x40; assert!(Models::read(&c).err().unwrap().contains("is not LightGBM's"), "a test row's answer"); assert!(Models::read(&b[..b.len() - 3]).is_err()); let mut c = b.clone(); c.push(0); assert!(Models::read(&c).is_err()); assert!(Models::read(b"CVM?").is_err());
    let tx = [("a", t.as_str()), ("b", t.as_str()), ("c", t.as_str())]; assert!(Models::read(&Models::pack("x", &tx, &[([0.0; NX], [0.0; 4])])).err().unwrap().contains("not 4"));
    let t136 = t.replace("max_feature_idx=136", "max_feature_idx=116"); let tx = [("a", t136.as_str()); 4]; assert!(Models::read(&Models::pack("x", &tx, &[([0.0; NX], [-0.1; 4])])).err().unwrap().contains("inputs"));
}
#[test]
fn cv_the_table_file_asleep() {
    let d = dir("tab"); let p = d.join("t.cvt"); let p = p.to_str().unwrap(); Table::write(p, toy_head(1234), &toy_rows()).unwrap(); let mut t = Table::load(p, &d).unwrap();
    assert_eq!((t.n, t.last_slot, t.land.len(), t.ours.clone()), (3, 1234, 64, vec![777])); assert_eq!(t.get(5), Some(([0.01, 0.02, 0.03, 0.04, 0.05, 0.06], 0))); assert_eq!(t.get(6), Some(([0.0; 6], 1))); assert_eq!(t.get(7).unwrap().1, 3); assert_eq!(t.get(4), None); assert_eq!(t.get(8), None); assert!(!t.sick);
    // a sleeping record that cannot be read: sick, never "a wallet nobody knows"
    t.cut_for_test(0); assert_eq!(t.get(6), None); assert!(t.sick);
    // a file that is not ours, cut, out of order, with too few landings: refused
    let b = std::fs::read(p).unwrap(); let q = d.join("bad.cvt"); let q = q.to_str().unwrap(); std::fs::write(q, &b[..b.len() - 5]).unwrap(); assert!(Table::load(q, &d).is_err()); std::fs::write(q, b"CVX\x01....").unwrap(); assert!(Table::load(q, &d).is_err());
    let mut h = toy_head(1); h["land"] = serde_json::json!([[1, 0, 1]]); Table::write(q, h, &toy_rows()).unwrap(); assert!(Table::load(q, &d).err().unwrap().contains("landings"));
    let mut c = b.clone(); let n = c.len(); c[n - 3 * REC + 48] = 9; std::fs::write(q, &c).unwrap(); assert!(Table::load(q, &d).is_err(), "a group that is none");
    // the landing draw (core.py place): the 60 tries around the trigger's place in the block, one by the row's number
    let mut l = Land::default(); for k in 0..200i64 { l.lt.push(k * 5); l.lg.push(k % 3); l.lo.push(10 + k); }
    for (s, i, k, seed) in [(500u32, 0u32, 0u64, 0i64), (500, 1234, 77, 1), (487_000_000, 433, 9_000_000, 0), (487_000_000, 999, 1, 1)] { let a = ((l.lt.iter().filter(|x| **x < i as i64).count() as i64) - 30).clamp(0, 140); let q = (a + (k as i64 * 2654435761 + s as i64 * 40503 + i as i64 * 97 + seed * 7919) % 60) as usize; assert_eq!(l.draw(s, i, k, seed), ((s as i64 + l.lg[q]) as u32, l.lo[q] + if l.lg[q] == 0 { i as i64 } else { 0 })); }
    std::fs::remove_dir_all(&d).ok();
}
#[test]
fn cv_rows_as_the_packer_makes_them() {
    let mut c = core("rows"); c.model = None; let kc = 30e9 * 1.073e15; let ev = |coin: u64, user: u64, buy: bool, v0: u64, v1: u64| { let (q0, q1) = ((kc / v0 as f64).round() as u64, (kc / v1 as f64).round() as u64); CurveEv { coin, user, buy, sol: v1.abs_diff(v0), tok: q1.abs_diff(q0), vsol: v1, vtok: q1 } };
    let g = 1_000_000_000u64; let rows = |c: &Core| c.n.rows;
    // two events of one coin in a tx are one row: the reserve after the last, the change since the row before (the first row: since before its first event), the wallet of the last
    c.all_inputs = true; c.curve_tx(100, 7, 5_000 + 100_000, 1, &[ev(41, 11, true, 30 * g, 33 * g), ev(42, 12, true, 40 * g, 41 * g), ev(41, 13, true, 33 * g, 34 * g)]); assert_eq!(rows(&c), 2);
    let m = take(&mut c).0; assert_eq!(m.len(), 2); let r = m[0].row; assert_eq!((r.coin, r.user, r.nev, r.s, r.i, r.pool, r.bad), (41, 13, 2, 100, 7, false, false)); assert_eq!((r.v, r.ds, r.fee), (34.0, 4.0, (105_000f64 / 1e9) as f32)); assert_eq!(r.k, (34e9 * (kc / 34e9).round() / 1e18) as f32); assert_eq!(r.dq, (((kc / 34e9).round() - (kc / 30e9).round()) / 1e9) as f32); assert_eq!(m[1].row.ds, 1.0);
    c.curve_tx(101, 2, 5_000, 1, &[ev(41, 14, false, 36 * g, 35 * g)]); let r = take(&mut c).0[0].row; assert_eq!((r.v, r.ds), (35.0, 1.0), "the change since the coin's row before, whatever the event says (a trade in between was not seen)");
    // a trade of ours is left out before rows are made: by its payer, by its wallet
    c.curve_tx(102, 1, 5_000, 777, &[ev(41, 15, true, 35 * g, 37 * g)]); assert_eq!((rows(&c), c.n.ours), (3, 1)); c.curve_tx(102, 2, 5_000, 1, &[ev(41, 777, true, 37 * g, 38 * g)]); assert_eq!((rows(&c), c.n.ours), (3, 2));
    c.curve_tx(103, 1, 5_000, 1, &[ev(41, 16, true, 38 * g, 39 * g)]); assert_eq!(take(&mut c).0[0].row.ds, 4.0, "the chain of the reserves runs over what was left out");
    // a reserve off the standard curve: the coin is marked from that row on (no moment ever)
    let mut off = ev(41, 17, true, 39 * g, 40 * g); off.vtok += off.vtok / 1000; c.curve_tx(104, 1, 5_000, 1, &[off]); c.curve_tx(105, 1, 5_000, 1, &[ev(41, 18, true, 40 * g, 41 * g)]); c.curve_tx(106, 1, 5_000, 1, &[ev(41, 19, true, 41 * g, 42 * g)]); assert!(take(&mut c).0.is_empty(), "and stays marked when its reserves stand on the curve again"); assert_eq!(rows(&c), 7); assert_eq!(c.n.moments, 4);
    // ---- pools: only a coin's first pool against SOL, opened with more than 50 SOL and 1e14 units
    let open = |pool: u64, coin: u64, wsol: bool, base: u64, quote: u64| PoolEv::Create { pool, coin, wsol, base, quote }; let big = 200_000_000_000_000u64;
    c.pool_tx(200, 1, 5_000, &[open(1, 50, true, big, 84 * g), open(2, 51, false, big, 84 * g), open(3, 52, true, big, 50 * g), open(4, 53, true, MIN_BASE, 84 * g), open(5, 50, true, big, 90 * g)]); assert_eq!((c.pools(), c.n.pools, c.n.pool_other), (1, 1, 4));
    let tr = |pool: u64, user: u64, buy: bool, base: u64, q: u64, y: u64, x: u64, virt: i64| PoolEv::Trade { pool, user, buy, base, q, y, x, virt, lp_bps: 20 };
    c.pool_tx(201, 3, 6_000, &[tr(1, 21, true, 1_000_000_000_000, g, big, 84 * g, 0), tr(9, 21, true, 1, g, big, 84 * g, 0), PoolEv::Bad, tr(1, 22, false, 500_000_000_000, g / 2, big - 1_000_000_000_000, 85 * g, -3 * (g as i64))]);
    let m = take(&mut c).0; assert_eq!(m.len(), 1); let r = m[0].row; let y0 = 84e9; let y1a = y0 + 1e9 * 1.002; let _ = y1a; let y1 = (85e9 - 3e9) - 0.5e9 * (1.0 - 0.002); let b1 = (big - 1_000_000_000_000) as f64 + 5e11;
    assert_eq!((r.coin, r.user, r.nev, r.pool, r.s, r.i), (50, 22, 2, true, 201, 3)); assert_eq!(r.v, (y1 / 1e9) as f32); assert_eq!(r.k, (y1 * b1 / 1e18) as f32); assert_eq!(r.ds, ((y1 - y0) / 1e9) as f32); assert_eq!(r.dq, ((b1 - big as f64) / 1e9) as f32); assert_eq!(r.fee, 6e-6);
    // a buy that takes the whole base, a pool worth under 1 SOL, a trade of ours: no row
    let n = rows(&c); c.pool_tx(202, 1, 5_000, &[tr(1, 23, true, big, g, big, 84 * g, 0)]); assert_eq!(c.n.dropped, 0, "left out before a row is made, not a row that fails"); c.pool_tx(202, 2, 5_000, &[tr(1, 23, false, 5, g, big, g, -1)]); c.pool_tx(202, 3, 5_000, &[tr(1, 777, false, 5, g, big, 84 * g, 0)]); assert_eq!(rows(&c), n);
    // a buy alone: the quote that enters the pool carries the LP's fee
    c.pool_tx(202, 9, 5_000, &[tr(1, 24, true, 1_000_000_000_000, g, big, 84 * g, 0)]); let r = take(&mut c).0.pop().unwrap().row; assert_eq!((r.v, r.ds), (((84e9 + 1e9 * 1.002) / 1e9) as f32, (1e9 * 1.002 / 1e9) as f32)); let n = rows(&c);
    c.pool_tx(202, 4, 5_000, &[tr(1, 23, false, 5, g, big, g, 1)]); assert_eq!(rows(&c), n + 1, "a sale in a pool worth just over 1 SOL is a row");
}
#[test]
fn cv_the_moment() {
    let mut c = core("mom"); let mut n = 0u64; let mut ask = |c: &mut Core, r: Row, want: bool, why: &str| { c.row(&r); let m = take(c).0; assert_eq!(m.len() == 1, want, "{why}"); if want { n += 1; } assert_eq!(c.n.moments, n); };
    launch(&mut c, 1, 100); ask(&mut c, cr(104, 1, 1, 11, 30.0, 33.0), false, "4 slots old"); ask(&mut c, cr(105, 1, 1, 11, 33.0, 34.0), true, "5 slots old"); ask(&mut c, cr(106, 1, 1, 11, 34.0, 34.1499), false, "under .15 SOL"); ask(&mut c, cr(106, 2, 1, 11, 34.0, 34.15), true, ".15 SOL"); ask(&mut c, cr(106, 3, 1, 11, 34.15, 34.0), true, "a sale");
    launch(&mut c, 2, 100); ask(&mut c, cr(110, 1, 2, 11, 30.0, 31.9), false, "V under 32"); ask(&mut c, cr(110, 2, 2, 11, 31.9, 32.0), false, "under .15"); ask(&mut c, cr(110, 3, 2, 11, 32.0, 110.0), true, "V 110"); ask(&mut c, cr(110, 4, 2, 11, 110.0, 110.5), false, "over 110 on the curve"); ask(&mut c, pr(111, 1, 2, 11, 110.5, 111.0, 9e7), true, "a pool has no ceiling"); ask(&mut c, pr(111, 2, 2, 11, 33.0, 31.0, 9e7), false, "V under 32, also in a pool");
    let mut bad = cr(112, 1, 1, 11, 34.0, 36.0); bad.bad = true; ask(&mut c, bad, false, "off the standard curve");
    c.launch(&LaunchIn { coin: 3, slot: 100, creator: 1, name: 1, cfee: 0.0, nix: 12, refused: true, cre_in_day: true }); ask(&mut c, cr(120, 1, 3, 11, 30.0, 40.0), false, "a refused launch: never");
    // a curve coin without a known launch: a moment, no forecast, the number the book compares is -9; in a pool it needs no launch
    let f0 = c.n.forecasts; c.row(&cr(130, 1, 4, 11, 40.0, 42.0)); assert!(take(&mut c).0.is_empty()); assert_eq!((c.n.moments, c.n.no_launch, c.n.forecasts), (n + 1, 1, f0)); c.row(&pr(131, 1, 4, 11, 90.0, 92.0, 9e7)); let m = take(&mut c).0; assert!(m.len() == 1 && !m[0].no && m[0].dec == half(0.2) && m[0].x[2] == 1e6 && m[0].age == 1e6);
    c.all_inputs = true; c.row(&cr(132, 1, 5, 11, 40.0, 42.0)); let m = take(&mut c).0; assert!(m[0].no && m[0].dec == -9.0 && m[0].p[0].is_nan());
    // outside the judged time (a replay of the study): -9
    c.ok_from = 200; c.row(&cr(140, 1, 1, 11, 36.0, 38.0)); assert_eq!(take(&mut c).0[0].dec, -9.0); c.row(&cr(200, 1, 1, 11, 38.0, 40.0)); assert_eq!(take(&mut c).0[0].dec, half(0.2));
}
#[test]
fn cv_the_inputs_of_a_hand_made_coin() {
    let mut c = core("inp"); c.all_inputs = true; launch(&mut c, 1, 100); let lp = |v: f64| { let v = v as f32 as f64; (v * v / K0 as f32 as f64).ln() }; let e0 = (900.0f64 / 32_190_000.0).ln();
    // slot 100: wallet 5 (scores .01 .. .06) buys 2 SOL inside the launch's first slots; slot 110: wallet 6 (a good wallet of group 1) buys 1; slot 110: wallet 5 sells half
    c.row(&cr(100, 3, 1, 5, 30.0, 32.0)); c.row(&cr(110, 1, 1, 6, 32.0, 33.0)); let h = (K0 / 30.0 - K0 / 32.0) as f32 as f64; let sell = -(h / 2.0); let mut r = cr(110, 9, 1, 5, 33.0, 32.2); r.dq = -sell as f32; r.nev = 3; r.fee = 0.0011; c.row(&r);
    let m = take(&mut c).0; assert_eq!(m.len(), 2, "the first row is too young"); let (a, x) = (&m[0].x, &m[1].x); let f = |v: f64| v as f32;
    // the second row (wallet 6 buys 1 SOL at slot 110)
    assert_eq!([a[0], a[1], a[2], a[3], a[6], a[9], a[10], a[11], a[12], a[16], a[17], a[22], a[23], a[24], a[25]], [33.0, 0.0, 10.0, 2.0, 10.0, 1.0, 1.0, f(1.0 / 33.0), 5e-6, 1.0, 0.0, 1.0, 2.0, 1.0, 10.0]);
    assert_eq!(a[4], 0.0, "at its highest price"); assert_eq!((a[7], a[8]), (10.0, 3010.0), "the last buy of .5 SOL: the first row; no sale of .5 SOL yet: 3,000 slots + the coin's age"); assert_eq!(a[26], f(lp(33.0) - lp(32.0)), "r1: against the row 10 slots back"); assert_eq!((a[28], a[29], a[32]), (f(lp(33.0) - lp(32.0)), f(lp(33.0) - e0), f(lp(33.0) - e0)), "r10: the same row; r30, r1000: no row that far back: the curve's first price");
    let d15 = (-10.0f64 / 1.5).exp(); assert_eq!((a[33], a[34], a[36], a[37]), (f(2.0 * d15 + 1.0), 0.0, f(d15 + 1.0), 0.0), "the sums of the 1.5-slot clock"); assert_eq!(a[38], f(lp(33.0) - (e0 + (lp(32.0) - e0) * (1.0 - (-1.0f64 / 1.5).exp()))), "the price against its running mean");
    let d6 = (-10.0f64 / 6.0).exp(); assert_eq!((a[69], a[73]), (f(0.01 * d6), f(2.0 * d6 + 1.0)), "the buyers' score, new buyers' SOL on the 6-slot clock"); assert_eq!(a[87], 2.0, "two holders"); assert_eq!(a[90], f(h / (h + (K0 / 32.0 - K0 / 33.0) as f32 as f64)), "bought within 2 slots of the launch");
    assert_eq!(&a[102..108], &[0.0; 6], "wallet 6 has no score"); assert_eq!([a[108], a[110], a[111], a[112]], [0.0, 0.0, 0.00161, 12.0]); assert_eq!([a[18], a[113], a[114], a[115], a[116]], [0.0; 5], "the five struck inputs");
    assert_eq!(&a[117..122], &[1.0, 0.0, 5000.0, 1.0, 0.0], "group 1: one holds, opened now, never closed, 1 SOL in"); assert_eq!(&a[122..127], &[0.0, 5000.0, 5000.0, 0.0, 0.0]);
    // the third row (wallet 5 sells half of its bag in the same slot)
    assert_eq!([x[0], x[3], x[6], x[9], x[10], x[12], x[16], x[19], x[20], x[21], x[22], x[23], x[24]], [32.2, 3.0, 0.0, -1.0, f(0.8f32 as f64), 0.0011, 0.0, 1.0, 0.0, 1.0, 1.0, 1.0, 3.0]); assert_eq!(x[14], 0.5, "sold half"); assert_eq!(x[15], f((h * (32.2f32 as f64 * 32.2f32 as f64 / K0 as f32 as f64 / 1e3) - 2.0) / 2.0), "its paper gain before the sale, at this row's price");
    assert_eq!(&x[102..108], &[0.01, 0.02, 0.03, 0.04, 0.05, 0.06]); assert_eq!(x[8], 3010.0, "a sale of .8 SOL: the last big sale is this one only for later rows"); assert_eq!(x[4], f(lp(32.2) - lp(33.0)), "under its highest"); assert_eq!(x[5], 0.0);
    // a later row sees the sale of .8 as the last big sale and the top 12 slots back
    c.row(&cr(122, 1, 1, 8, 32.2, 32.5)); let y = take(&mut c).0.remove(0).x; assert_eq!((y[8], y[5], y[7], y[6]), (12.0, 12.0, 12.0, 12.0)); assert_eq!(y[95], f(-0.8f32 as f64 / 32.5f32 as f64), "the largest sale of the last 300 slots");
}
/// a forecast only knows the rows up to and with its trigger: a stream cut anywhere gives the same moments up to the cut, to the bit
#[test]
fn cv_known_at_the_trigger() {
    let stream = |n: usize| -> Vec<Row> { let mut v = [30.0f64; 4]; let mut z = 12345u64; let mut out = Vec::new(); let mut r = || { z ^= z << 13; z ^= z >> 7; z ^= z << 17; z }; for k in 0..n { let coin = (r() % 3) as usize + 1; let up = r() % 5 != 0 || v[coin] < 31.0; let d = 0.05 + (r() % 300) as f64 / 100.0; let v1 = if up { (v[coin] + d).min(109.0) } else { (v[coin] - d).max(30.5) }; out.push(cr(200 + (k as u32 / 3) * (1 + (r() % 4) as u32 / 3), k as u32 % 3 * 7 + 1, coin as u64, 5 + r() % 6, v[coin], v1)); v[coin] = v1; } out.sort_by_key(|x| (x.s, x.i)); out };
    let run = |rows: &[Row]| -> Vec<Mom> { let mut c = core("cut"); c.all_inputs = true; for k in 1..=3 { launch(&mut c, k, 100); } let mut all = Vec::new(); for r in rows { let before = c.moms.len(); c.row(r); assert!(c.moms.len() <= before + 1); all.extend(take(&mut c).0); } all };
    let rows = stream(400); let whole = run(&rows); assert!(whole.len() > 150, "{}", whole.len());
    for cut in [1usize, 57, 200, 399] { let part = run(&rows[..cut]); assert!(part.len() <= whole.len()); for (a, b) in part.iter().zip(&whole) { assert_eq!((a.row, a.dec.to_bits(), a.id), (b.row, b.dec.to_bits(), b.id)); assert!(a.x.iter().zip(b.x.iter()).all(|(p, q)| p.to_bits() == q.to_bits()) && a.p.iter().zip(&b.p).all(|(p, q)| p.to_bits() == q.to_bits())); } if cut == 399 { assert!(part.len() + 1 >= whole.len()); } }
}
fn picks(o: &[Out]) -> Vec<u64> { o.iter().filter_map(|x| if let Out::Pick { id, .. } = x { Some(*id) } else { None }).collect() }
fn exits(o: &[Out]) -> Vec<&Out> { o.iter().filter(|x| matches!(x, Out::Exit { .. })).collect() }
/// THE BOOK: a would-buy at its trigger, bought behind the last row in front of the drawn landing; sold at the first later moment under -.031 behind the landing, .1 slot behind its draw; one bag a coin
#[test]
fn cv_the_book_buys_and_sells() {
    let mut c = core("book"); launch(&mut c, 1, 100); let x = SIZE / (1.0 + FEE); let f = |v: f64| v as f32 as f64; let k = K0 as f32 as f64;
    c.row(&cr(200, 10, 1, 11, 40.0, 41.0)); let (m, o) = take(&mut c); assert_eq!(m[0].dec, half(0.2)); assert!(matches!(o[0], Out::Pick { id: 1, coin: 1, land: (200, 13), open: 1, .. }), "{o:?}"); assert_eq!(c.open_bags, 1);
    // a row in front of the landing (place 12) moves the price we pay; a second would-buy before the landing is not a second bag
    c.row(&cr(200, 12, 1, 12, 41.0, 42.5)); assert!(take(&mut c).1.is_empty()); c.row(&cr(200, 20, 1, 13, 42.5, 42.6)); let o = take(&mut c).1;
    let tok = k * 1e3 / f(42.5) - k * 1e3 / (f(42.5) + x); assert!(matches!(&o[0], Out::Land { id: 1, j, rows_front: 1, tok: t, lost: None, .. } if (j.s, j.i) == (200, 12) && *t == tok), "{o:?}"); assert_eq!((c.n.picks, c.n.bought), (1, 1));
    // a moment under the bar that stands in front of our landing does not sell; the first behind it does. Its place: 3 behind, then .1 slot of a slot of 1,000 places
    c.row(&cr(201, 5, 1, 14, 42.6, 42.1)); let (m, o) = take(&mut c); assert_eq!(m[0].dec, half(-0.1)); assert!(matches!(&o[0], Out::Sell { id: 1, why: "forecast", mom: Some(_), .. })); assert_eq!(c.n.sells, 1);
    // (a would-buy between the sale's trigger and its landing: the bag is still open)
    c.row(&cr(201, 50, 1, 15, 42.1, 43.4)); assert!(picks(&take(&mut c).1).is_empty()); c.row(&cr(201, 107, 1, 16, 43.4, 43.5)); assert!(take(&mut c).1.is_empty(), "place 107 is in front of 108");
    c.row(&cr(201, 108, 1, 17, 43.5, 43.6)); let o = take(&mut c).1; assert!(picks(&o).is_empty(), "the row AT the sale's landing place is not behind it");
    let g = { let v = f(43.5) + x; let q = k * 1e3 / v; v - v * q / (q + tok) }; let g2 = { let t2 = k * 1e3 / f(41.0) - k * 1e3 / (f(41.0) + x); let v = f(42.1) + x; let q = k * 1e3 / v; v - v * q / (q + t2) };
    let e = exits(&o); assert_eq!(e.len(), 1); let Out::Exit { why, at, z, sold_at, net, trig_net, never, kq, .. } = e[0] else { unreachable!() }; assert_eq!((*why, *at, (z.s, z.i), sold_at.map(|r| (r.s, r.i)), *never, kq.map(|r| r.i)), ("forecast", (201, 108), (201, 107), Some((201, 107)), false, Some(5)));
    assert_eq!(*net, Some(g * (1.0 - FEE) - SIZE - FIX)); assert_eq!(*trig_net, Some(g2 * (1.0 - FEE) - SIZE - FIX)); assert_eq!((c.n.exits, c.open_bags), (1, 0));
    // the first would-buy behind the sale's landing is the next bag
    c.row(&cr(201, 109, 1, 17, 43.6, 45.1)); assert_eq!(picks(&take(&mut c).1), vec![2]);
    // what others did behind the first would-buy: 1, 3, 10 rows on and to the end of the next slot
    for i in 0..8 { c.row(&cr(203, 10 + i, 1, 18, 45.1 + 0.01 * i as f64, 45.11 + 0.01 * i as f64)); } let o = take(&mut c).1; let a: Vec<&Out> = o.iter().filter(|x| matches!(x, Out::After { id: 1, .. })).collect(); assert_eq!(a.len(), 1);
    let Out::After { marks, next_slot, rows, .. } = a[0] else { unreachable!() }; assert_eq!(marks[0], Some((1.5, 0.0)), "1 row: 1.5 SOL bought"); assert_eq!(marks[1].unwrap().1, 0.5, "3 rows: the .5 SOL sale among them"); assert_eq!((next_slot.0, *rows), (7, 10)); assert!((next_slot.1 - (1.5 + 0.1 + 1.3 + 0.1 + 0.1 + 1.5)).abs() < 1e-4 && (next_slot.2 - 0.5).abs() < 1e-5, "{next_slot:?}");
}
/// a buy that finds the curve full at its landing is lost; the rows since its trigger are looked at again (the next would-buy among them); the 1,000 slots; the pool behind a full curve; the day's turn
#[test]
fn cv_the_book_lost_late_and_the_pool() {
    let mut c = core("lost"); launch(&mut c, 1, 100);
    c.row(&cr(200, 10, 1, 11, 105.0, 108.0)); assert_eq!(picks(&take(&mut c).1), vec![1]); c.row(&cr(200, 11, 1, 12, 108.0, 106.0)); c.row(&cr(200, 12, 1, 13, 106.0, 114.6)); assert!(take(&mut c).1.is_empty());
    // place 13 is reached: V 114.6 + .5 is over 114.9: lost. The would-buy at place 11 (a sale of 2 SOL: +0.2) is looked at again: its own landing (place 14) is not reached yet
    c.row(&cr(200, 13, 1, 14, 114.6, 108.5)); let o = take(&mut c).1; assert!(matches!(&o[0], Out::Land { id: 1, lost: Some("curve_full"), tok, .. } if *tok == 0.0), "{o:?}"); assert_eq!(picks(&o), vec![2]); assert_eq!((c.n.lost, c.open_bags), (1, 1));
    c.row(&cr(200, 14, 1, 15, 108.5, 108.6)); let o = take(&mut c).1; assert!(matches!(&o[0], Out::Land { id: 2, j, lost: None, rows_front: 2, .. } if j.i == 13), "bought behind the row at place 13: {o:?}");
    // no moment under the bar for 1,000 slots: sold at the last row in front of (landing + 1,000 slots)
    c.row(&cr(700, 1, 1, 16, 108.6, 108.7)); assert!(take(&mut c).1.is_empty()); c.row(&cr(1200, 13, 1, 17, 108.7, 108.8)); assert!(take(&mut c).1.iter().any(|x| matches!(x, Out::Sell { id: 2, why: "1000_slots", mom: None, .. })));
    c.row(&cr(1200, 14, 1, 18, 108.8, 108.9)); let o = take(&mut c).1; let e = exits(&o); let Out::Exit { why, at, z, kq, .. } = e[0] else { unreachable!() }; assert_eq!((*why, *at, (z.s, z.i), kq.map(|r| r.i)), ("1000_slots", (1200, 14), (1200, 13), Some(13)));
    // ---- a full curve at the sale: the pool, and 15 slots
    let mut c = core("grad"); launch(&mut c, 2, 100); c.row(&cr(300, 10, 2, 11, 100.0, 101.0)); c.row(&cr(300, 20, 2, 12, 101.0, 101.1)); take(&mut c); c.row(&cr(301, 1, 2, 13, 101.1, 100.8));
    assert!(take(&mut c).1.iter().any(|x| matches!(x, Out::Sell { why: "forecast", .. }))); c.row(&cr(301, 50, 2, 14, 100.8, 114.8)); c.row(&cr(301, 200, 2, 15, 114.8, 114.85)); let o = take(&mut c).1; assert!(o.iter().any(|x| matches!(x, Out::Grad { what: "curve_full_waits_for_pool", at, .. } if at.i == 50)), "{o:?}"); assert!(exits(&o).is_empty());
    let kp = 9e7; c.row(&pr(400, 1, 2, 16, 84.0, 85.0, kp)); assert!(take(&mut c).1.iter().any(|x| matches!(x, Out::Grad { what: "pool_first_trade", .. }))); c.row(&pr(410, 1, 2, 17, 85.0, 86.0, kp)); c.row(&pr(415, 9, 2, 18, 86.0, 87.0, kp)); assert!(exits(&take(&mut c).1).is_empty());
    c.row(&pr(416, 1, 2, 19, 87.0, 88.0, kp)); let o = take(&mut c).1; let e = exits(&o); let Out::Exit { sold_at, net, bag, never, .. } = e[0] else { unreachable!() }; assert_eq!((sold_at.map(|r| (r.s, r.i, r.pool)), *never), (Some((415, 9, true)), false));
    let (v, kk) = (87.0f32 as f64, kp as f32 as f64); let q = kk * 1e3 / v; assert_eq!(*net, Some((v - v * q / (q + bag.tok)) * (1.0 - FEE) - SIZE - FIX), "sold in the pool: our SOL is not in it");
    // ---- no pool before the day's turn: never sold; an open bag at the turn is valued at the coin's last row
    let mut c = core("turn"); launch(&mut c, 3, 100); launch(&mut c, 4, 100); c.row(&cr(300, 10, 3, 11, 100.0, 101.0)); c.row(&cr(300, 20, 3, 12, 101.0, 101.1)); c.row(&cr(301, 1, 3, 13, 101.1, 100.8)); c.row(&cr(301, 50, 3, 14, 100.8, 114.8)); c.row(&cr(301, 200, 3, 15, 114.8, 114.85));
    c.row(&cr(302, 10, 4, 11, 50.0, 51.0)); c.row(&cr(302, 20, 4, 12, 51.0, 51.1)); take(&mut c); assert_eq!(c.open_bags, 2); c.turn(5000); let o = take(&mut c).1; let e = exits(&o); assert_eq!(e.len(), 2);
    assert!(e.iter().any(|x| matches!(x, Out::Exit { coin: 3, never: true, net: Some(n), sold_at: None, .. } if *n == -SIZE - FIX))); assert!(e.iter().any(|x| matches!(x, Out::Exit { coin: 4, why: "day_turn", never: false, sold_at: Some(r), .. } if r.i == 20)));
    assert_eq!((c.coins(), c.launches(), c.open_bags, c.since(), c.n.turns, c.n.never), (0, 0, 0, (5000, false), 1, 1));
    // after the turn the old coin's launch is not known: a moment without a forecast, never bought
    c.row(&cr(5001, 1, 4, 11, 51.1, 53.0)); assert!(take(&mut c).1.is_empty()); assert_eq!(c.n.no_launch, 1);
}
#[test]
fn cv_a_hole_and_a_late_start() {
    let mut c = core("hole"); assert_eq!(c.since(), (0, true)); launch(&mut c, 1, 100); c.row(&cr(200, 1, 1, 11, 40.0, 40.1)); assert_eq!(c.since(), (100, true), "a start in the middle of a day says so"); c.hole();
    c.row(&cr(201, 1, 1, 11, 40.1, 42.0)); let (m, o) = take(&mut c); assert!(m[0].holed && m[0].dec == half(0.2) && o.is_empty()); assert_eq!((c.n.holes, c.n.holed_buys, c.n.picks), (1, 1, 0));
    launch(&mut c, 2, 202); c.row(&cr(210, 1, 2, 11, 40.0, 42.0)); let (m, o) = take(&mut c); assert!(!m[0].holed && picks(&o) == vec![1], "a coin born behind the hole counts");
    c.day_start(300, false); assert_eq!((c.since(), c.coins()), ((300, false), 0));
    // the creator's launches and the name earlier the same day; a refused launch counts in both and has no facts of its own
    let mut c = core("la"); c.all_inputs = true; let l = |coin: u64, creator: u64, name: u64, refused: bool| LaunchIn { coin, slot: 100, creator, name, cfee: 0.5, nix: 7, refused, cre_in_day: true };
    c.launch(&l(1, 7, 50, false)); c.launch(&l(2, 7, 51, true)); c.launch(&l(3, 7, 50, false)); c.launch(&l(3, 8, 52, false)); c.launch(&l(4, 8, 50, false)); assert_eq!((c.n.launches, c.n.refused), (4, 1));
    for coin in [1u64, 3, 4] { c.row(&cr(200, coin as u32, coin, 11, 40.0, 42.0)); } let m = take(&mut c).0; let g = |k: usize| [m[k].x[108], m[k].x[109], m[k].x[110], m[k].x[111], m[k].x[112]];
    assert_eq!(g(0), [0.0, 0.5, 0.0, 0.5, 7.0], "creator 7 (own result .5 in the table), first launch"); assert_eq!(g(1), [2.0, 0.5, 1.0, 0.5, 7.0], "his third launch (the refused one counts), the name's second"); assert_eq!(g(2), [0.0, 0.0, 2.0, 0.5, 7.0]);
    c.launch(&LaunchIn { cre_in_day: false, ..l(5, 7, 60, false) }); c.row(&cr(200, 9, 5, 11, 40.0, 42.0)); assert_eq!(take(&mut c).0[0].x[109], 0.0, "the study's table: a creator who trades nowhere that day has no score");
    // the creator's own trades
    c.row(&cr(201, 1, 1, 907, 42.0, 43.0)); assert_eq!(take(&mut c).0[0].x[17], 0.0); let mut c = core("cre"); c.all_inputs = true; launch(&mut c, 1, 100); c.row(&cr(200, 1, 1, 901, 40.0, 42.0)); let m = take(&mut c).0; assert_eq!((m[0].x[17], m[0].x[89]), (1.0, 1.0), "the creator buys: he holds all");
}
#[test]
fn cv_a_replays_tape() {
    let d = dir("tape"); let p = d.join("t.cvx"); let p = p.to_str().unwrap(); let head = serde_json::to_vec(&serde_json::json!({"run": "t", "s0": 100, "counts": {"nm": 3, "la": 2, "tip": 3, "pl": 1, "pt": 3}, "turn_at": [150]})).unwrap();
    let mut b = TAPE_MAGIC.to_vec(); b.extend((head.len() as u32).to_le_bytes()); b.extend(head); for n in [500u32, 600, 700] { b.extend(n.to_le_bytes()); }
    for (coin, cs, fl) in [(1u64, 100u32, 2u8), (2, 102, 3)] { b.extend(coin.to_le_bytes()); b.extend((900 + coin).to_le_bytes()); b.extend((50 + coin).to_le_bytes()); b.extend(cs.to_le_bytes()); b.extend(7u32.to_le_bytes()); b.extend(0.25f32.to_le_bytes()); b.push(12); b.push(fl); b.extend([0u8; 2]); }
    for (s, i, t) in [(100u32, 5u32, 1000u32), (101, 2, 2000), (101, 9, 3000)] { for v in [s, i, t] { b.extend(v.to_le_bytes()); } }
    b.extend(101u32.to_le_bytes()); b.extend(4u32.to_le_bytes()); for v in [31u64, 1, 200_000_000_000_000, 84_000_000_000] { b.extend(v.to_le_bytes()); } b.push(1); b.extend([0u8; 7]);
    for (s, i, j, buy) in [(101u32, 4u32, 1u8, 1u8), (101, 8, 0, 0), (103, 1, 0, 1)] { b.extend(s.to_le_bytes()); b.extend(i.to_le_bytes()); b.push(j); b.push(buy); b.extend([0u8; 2]); for v in [31u64, 21, 1000, 2000, 3000, 4000] { b.extend(v.to_le_bytes()); } b.extend((-5i64).to_le_bytes()); b.extend(20u32.to_le_bytes()); b.extend(6000u32.to_le_bytes()); b.extend([0u8; 4]); }
    std::fs::write(p, &b).unwrap(); let mut t = Tape::open(p).unwrap(); assert_eq!((t.sizes.clone(), t.turn_at.clone()), ((100, vec![500, 600, 700]), vec![150]));
    let mut l = Vec::new(); t.launches(101, &mut |x| l.push(x)); assert_eq!(l.len(), 1); assert!(l[0].coin == 1 && l[0].creator == 901 && l[0].name == 51 && l[0].slot == 100 && l[0].cfee == 0.25 && l[0].nix == 12 && !l[0].refused && l[0].cre_in_day); t.launches(102, &mut |x| l.push(x)); assert!(l.len() == 2 && l[1].refused && l[1].cre_in_day);
    assert_eq!((t.tip(100, 5), t.tip(100, 6), t.tip(101, 9), t.tip(101, 2), t.tip(102, 1)), (1000, 0, 3000, 2000, 0));
    let mut got = Vec::new(); t.pools(101, 8, &mut |s, i, fee, e| got.push((s, i, fee, e.len()))); assert_eq!(got, vec![(101, 4, 6000, 2)], "a pool's opening and its trade in one transaction; what stands at (101, 8) is not in front of it"); t.pools(200, 0, &mut |s, i, fee, e| { assert!(matches!(e[0], PoolEv::Trade { pool: 31, user: 21, base: 1000, q: 2000, y: 3000, x: 4000, virt: -5, lp_bps: 20, .. })); got.push((s, i, fee, e.len())); }); assert_eq!(got.len(), 3);
    std::fs::write(p, &b[..b.len() - 1]).unwrap(); assert!(Tape::open(p).is_err()); std::fs::remove_dir_all(&d).ok();
}
/// the sale needs a moment BEHIND our landing: a sale forecast on the row that stands exactly AT the landing place does not sell (the buy lands there, behind the row in front of it); the next one does
#[test]
fn cv_a_moment_at_the_landing_place_does_not_sell() {
    let mut c = core("at"); launch(&mut c, 1, 100); c.row(&cr(200, 10, 1, 11, 40.0, 41.0)); assert_eq!(picks(&take(&mut c).1), vec![1]);
    c.row(&cr(200, 13, 1, 12, 41.0, 40.5)); let (m, o) = take(&mut c); assert_eq!(m[0].dec, half(-0.1)); assert!(matches!(&o[0], Out::Land { id: 1, j, lost: None, .. } if j.i == 10), "{o:?}"); assert!(!o.iter().any(|x| matches!(x, Out::Sell { .. })), "the row at place 13 is not behind place 13");
    c.row(&cr(200, 14, 1, 13, 40.5, 40.0)); assert!(take(&mut c).1.iter().any(|x| matches!(x, Out::Sell { id: 1, why: "forecast", .. })));
}
/// dip122: a coin that lay in the file gives the same inputs, forecasts and book to the bit as one that stayed in memory; holes reach it; a record that cannot be read makes the core sick
#[test]
fn cv_a_quiet_coin_sleeps_and_wakes_the_same() {
    let d = dir("bed"); let p = d.join("t.cvt"); let p = p.to_str().unwrap(); Table::write(p, toy_head(1000), &toy_rows()).unwrap();
    let mk = |on: bool| { let mut c = Core::new(Table::load(p, &d).unwrap()); c.model = Some(Models::read(&toy_models()).unwrap()); c.sizes.exact = Some((0, vec![1000; 40_000])); c.all_inputs = true; c.bed.off = !on; c };
    // 40 coins, their trades spread so that most are quiet for 3,000 slots and more between them; wallets 5, 6, 7 have scores and groups; coin 3 goes to its pool; coin 9's book is open over a quiet time
    let run = |c: &mut Core, hole: bool| { let mut o: Vec<(u64, [u64; 4], u64, Vec<u32>, bool)> = Vec::new(); let mut bk = Vec::new(); let mut v = [30.0f64; 40];
        for k in 1..40u64 { launch(c, k, 1_000 + k as u32); for u in [5, 5 + k] { c.row(&cr(1_000 + k as u32, 3 + u as u32, k, u, v[k as usize], v[k as usize] + 0.4)); v[k as usize] += 0.4; } } let mut h = 12_345u64; let mut next = || { h = h.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); h >> 33 };
        for n in 0..3_000u32 { let s = 1_100 + n * 11; let k = 1 + (next() % 6 + (n as u64 / 200) * 13) % 39; let u = 5 + next() % 60; let x = (next() % 400) as f64 / 100.0 - 1.6; let a = v[k as usize]; let b = (a + x).clamp(31.0, 109.0); if hole && n == 1_500 { c.hole(); } let r = if k == 3 && n > 900 { pr(s, next() as u32 % 900, k, u, a, b, 20_000.0) } else { cr(s, next() as u32 % 900, k, u, a, b) }; v[k as usize] = b; c.row(&r); c.clock(s);
            for m in c.moms.drain(..) { o.push((m.row.coin, m.p.map(|p| p.to_bits()), m.dec.to_bits(), m.x.iter().map(|x| x.to_bits()).collect(), m.holed)); } for x in c.out.drain(..) { bk.push(format!("{x:?}")); } } c.end_books("end"); for x in c.out.drain(..) { bk.push(format!("{x:?}")); } (o, bk) };
    for hole in [false, true] { let (mut a, mut b) = (mk(false), mk(true)); let (x, y) = (run(&mut a, hole), run(&mut b, hole)); assert!(x.0.len() > 1_000 && x.1.len() > 20, "{} {}", x.0.len(), x.1.len()); assert!(b.bed.slept > 60 && b.bed.woke > 40, "slept {} woke {}", b.bed.slept, b.bed.woke); assert_eq!(a.bed.slept, 0); assert!(x.0 == y.0, "every input, every forecast, to the bit"); assert_eq!(x.1, y.1); assert_eq!(a.coins(), b.coins()); assert!(b.awake() < a.awake() && b.bytes() < a.bytes()); assert!(!hole || y.0.iter().any(|m| m.4), "a hole reaches the sleeping coins"); assert!(b.n == a.n);
        // the day's turn empties the file; a launch told late finds the coin asleep
        b.turn(40_000); assert_eq!((b.coins(), b.bed.len(), b.bed.file_bytes()), (0, 0, 0)); assert!(!b.sick()); }
    let mut c = mk(true); c.row(&cr(2_000, 1, 77, 5, 30.0, 40.0)); let _ = take(&mut c); c.row(&cr(6_000, 1, 78, 5, 30.0, 40.0)); assert!(c.bed.len() == 1 && c.awake() == 1, "{} {}", c.bed.len(), c.awake()); launch(&mut c, 77, 1_990); assert_eq!((c.bed.len(), c.n.launch_late), (0, 1));
    let mut c = mk(true); c.row(&cr(2_000, 1, 77, 5, 30.0, 40.0)); c.row(&cr(6_000, 1, 78, 5, 30.0, 40.0)); let _ = take(&mut c); c.bed.cut_for_test(); assert!(!c.sick()); assert_eq!(c.row(&cr(6_010, 1, 77, 5, 40.0, 45.0)), None); assert!(c.sick(), "never a coin nobody knows"); std::fs::remove_dir_all(&d).ok();
}
