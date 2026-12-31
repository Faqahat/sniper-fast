// =====================================================================================================================
// dip116 tests: "sl3_min_sold", THE LEAST HIS SALE MUST HAVE BROUGHT (ps119_sl3live.rs `most_left`, its place in `sl3_try`)
//  * the key absent, 0, or taken out again: a coin-slot's tries are dip115's, for 137 picks recorded live in r153 (72 of them real buys; testdata/dip116/sl3_picks_r153.json: his balance, the B dip115 used, the
//    curve, the limit, the size)
//  * the amount against curve sales worked out by hand; the key while tries are out; his balance between two tries; a small bag; what is refused; what is written; nobody else reads it
// =====================================================================================================================
use super::*;
const MIN: u64 = 1_850_000_000;
/// all of a coin-slot's tries that makes their transactions, but for the time they leave
fn tx_of(s: &Shot) -> (u64, u64, Pk, u64, u64, u32, u64, Option<&'static str>, u64) { (s.slot, s.min_out, s.acct, s.b, s.lim.to_bits(), s.n, s.gap, s.stop, s.dl) }
fn bag(c: &mut Ctx, k: u8, s0: u64, bal: u64) -> Tk { let mut t = c.token(k, s0, &[]); let e = t.buy_tok(H, bal); tb(c, s0, 50, e, HA, bal); t }
fn pick_b(t: &Tk, slot: u64, bal: u64) -> Yes3 { let mut y = pick(t, slot); y.p.real = Some((HA, bal)); y }
fn last(c: &Ctx, w: u64) -> Shot { shots(c, w).shots.last().unwrap() }
/// what a sale of `q` tokens brings him before the fee
fn pays(v: u64, t: u64, q: u64) -> u64 { (v as u128 * q as u128 / (t as u128 + q as u128)) as u64 }
/// M million tokens
const MT: u64 = 1_000_000_000_000;

/// BY HAND, curve 30 SOL / 1,073 M tokens: 1.85 SOL come for 1.85 x 1073 / (30 - 1.85) = 70.516873889876 M tokens (rounded up to the raw token)
#[test]
fn dip116_min_the_amount_by_hand() {
    let (v, t) = (30 * S, 1_073 * MT); let l = |bal: u64, v, t, sol, skip| most_left(bal, (bal as f64 * SHARE).floor() as u64, v, t, sol, skip);
    // 100 M held (worth 2.5575 SOL): 29.483126110124 M may be left. The check passes at exactly that: he has had 1.85 SOL; one raw token more and he has not
    let x = l(100 * MT, v, t, MIN, false).unwrap(); assert_eq!(x, Left { b: 29_483_126_110_124, tokens: Some(70_516_873_889_876) }); assert!(pays(v, t, 100 * MT - x.b) >= MIN && pays(v, t, 100 * MT - x.b - 1) < MIN);
    // the middle of a curve (45 SOL / 715.33 M): 1.85 x 715.333333333333 / 43.15 = 30.66898416377 M; 40 M held
    let x = l(40 * MT, 45 * S, 715_333_333_333_333, MIN, true).unwrap(); assert_eq!(x, Left { b: 40 * MT - 30_668_984_163_770, tokens: Some(30_668_984_163_770) });
    // the whole bag brings less (50 M: 50 x 30 / 1123 = 1.3357 SOL): nine tenths of it must be gone; or no try
    assert_eq!(pays(v, t, 50 * MT), 1_335_707_925); assert_eq!((l(50 * MT, v, t, MIN, false), l(50 * MT, v, t, MIN, true)), (Some(Left { b: 5 * MT, tokens: None }), None));
    // to the raw token: just the whole bag = a small one; one more = one may be left
    assert_eq!((l(70_516_873_889_876, v, t, MIN, true), l(70_516_873_889_877, v, t, MIN, true).unwrap().b), (None, 1));
    // NEVER LOOSER THAN 0.99: 0.1 SOL at 80 SOL / 402.375 M is 0.50359824781 M of 100 M held, a hundredth is 1 M
    assert_eq!(l(100 * MT, 80 * S, 402_375_000_000_000, 100_000_000, false).unwrap(), Left { b: 99 * MT, tokens: Some(503_598_247_810) });
    // a curve that does not hold so much; no room for a wrong sum anywhere: 200,000 states
    assert_eq!(l(50 * MT, S, t, MIN, false).unwrap(), Left { b: 5 * MT, tokens: None }); assert_eq!((l(50 * MT, MIN, t, MIN, true), l(0, v, t, MIN, false).unwrap().b), (None, 0));
    let mut r = 0x9E37_79B9_7F4A_7C15u64; let mut n = |lo: u64, hi: u64| { r ^= r << 13; r ^= r >> 7; r ^= r << 17; lo + r % (hi - lo) }; let mut k = [0; 3];
    for _ in 0..200_000 {
        let (v, bal, sol) = (n(30 * S, 114 * S), n(1, 200 * MT), n(100_000_000, 10 * S)); let t = (32_190_000_000_000_000_000_000_000u128 / v as u128) as u64; let share = (bal as f64 * SHARE).floor() as u64; let x = most_left(bal, share, v, t, sol, false).unwrap(); assert!(x.b <= share);
        match x.tokens { Some(q) => { assert!(q < bal && pays(v, t, q) >= sol && pays(v, t, q - 1) < sol && pays(v, t, bal - x.b) >= sol); k[(x.b == share) as usize] += 1; } None => { assert!(pays(v, t, bal - 1) < sol && x.b as f64 <= bal as f64 * 0.1); k[2] += 1; } }
    }
    assert!(k.iter().all(|k| *k > 1_000), "{k:?}");
}

/// THE KEY ABSENT, 0, AND TAKEN OUT AGAIN: r153's picks give dip115's tries: the B that dip115 recorded, and everything else as its lines make it. With the key: B alone is another
#[test]
fn dip116_min_absent_is_dip115_for_recorded_picks() {
    let _acct = acct_lock(); let rec: Vec<(u64, u64, u64, u64, u64, f64, u64, bool)> = serde_json::from_str(include_str!("../../../testdata/dip116/sl3_picks_r153.json")).unwrap(); assert_eq!((rec.len(), rec.iter().filter(|r| r.7).count()), (137, 72));
    let mut out: Vec<Vec<(Shot, serde_json::Value)>> = Vec::new();
    for (tag, first, now) in [("mabs", "", ""), ("mzero", "", r#""sl3_min_sold": 0"#), ("mgone", r#""sl3_min_sold": 1.85, "sl3_min_sold_small": "skip""#, ""), ("mset", "", r#""sl3_min_sold": 1.85"#)] {
        let mut c = live(tag, first); let more = if now.is_empty() { String::new() } else { format!(", {now}") }; key(&mut c, &format!(r#""sl3_mode": "live"{more}"#)); assert!(c.p.sl3.lv.on); let mut z = c.token(200, 1000, &[]); let mut v = Vec::new();
        for (i, (bal, b0, vs, vt, v2, limit, spend, _)) in rec.iter().enumerate() {
            let s = 1_010 + 10 * i as u64; let t = bag(&mut c, i as u8 + 1, s - 4, *bal); c.clock(&mut z, s - 3, s - 2); let cv = c.p.sl3.lv.cur.get_mut(&t.mint).unwrap(); cv.v = *vs; cv.t = *vt; let fr = cv.fr;
            let mut y = pick_b(&t, s, *bal); y.p.v = *v2 as f64; y.limit = *limit; y.size = *spend as f64 / 1e9; give(&mut c, &mut z, s - 1, vec![y]); let w = *c.p.armed.get(&t.mint).unwrap_or_else(|| panic!("{tag} {i}: {}", skip(&c, &t.mint))); let x = last(&c, w);
            // dip115's own lines (ps119_sl3live.rs of 1561b193)
            let vt2 = (*vs as f64 * *vt as f64 / *v2 as f64) as u64; let (mo, lim, _) = pl::limit_min_out(*v2, vt2, *spend, fr, *limit).unwrap(); assert_eq!(*b0, (*bal as f64 * 0.99).floor() as u64, "what dip115 wrote");
            let slot_ns = match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => 400_000_000, us => us * 1_000 }; let old = Shot { slot: s, min_out: mo, acct: HA, b: *b0, lim, t0: 0, gap: slot_ns / 13, n: 13, sent: 0, stop: None, dl: 0 };
            let g = guard(GP3, None); let ix = |s: &Shot| { let x = g.ix([0x5A; 32], s.end(), &ps43_guard::HSet::default(), 0, Some((s.acct, s.b))); (x.program, x.data.clone(), x.accounts.iter().map(|a| (a.key, a.signer, a.writable)).collect::<Vec<_>>()) };
            let r = c.last("sl3_slot", &t.mint); assert_eq!((r["b"].as_u64(), r["real"].as_u64()), (Some(x.b), Some(*bal)));
            if tag != "mset" { assert_eq!(tx_of(&x), tx_of(&old), "{tag} {i}"); assert!(ix(&x) == ix(&old) && r.get("min_sold").is_none(), "{r}"); }
            else { assert_eq!(tx_of(&Shot { b: old.b, ..x }), tx_of(&old), "only B"); let q = (MIN as u128 * *vt as u128).div_ceil((*vs - MIN) as u128) as u64; assert_eq!(x.b, if q < *bal { (*bal - q).min(old.b) } else { (*bal as f64 * 0.1) as u64 }); assert!(x.b < old.b && ix(&x) != ix(&old)); assert!(q >= *bal || pays(*vs, *vt, *bal - x.b) >= MIN); assert_eq!((r["min_sold"]["sol"].as_f64(), r["min_sold"]["small"].as_bool(), r["min_sold"]["vsol"].as_u64(), r["share"].as_f64()), (Some(1.85), Some(q >= *bal), Some(*vs), Some(0.99)), "{r}"); }
            v.push((x, r)); c.clock(&mut z, s, s + 1);
        }
        // the records are the same but for clocks
        if let Some(o) = out.first().filter(|_| tag != "mset") { for (a, b) in o.iter().zip(&v) { let cut = |r: &serde_json::Value| { let mut r = r.clone(); for k in ["t", "ms_left"] { r.as_object_mut().unwrap().remove(k); } r }; assert_eq!(cut(&a.1), cut(&b.1)); } } out.push(v); done(tag);
    }
}
const GP3: Pk = [0xC7; 32];

/// ANOTHER VALUE WHILE TRIES ARE OUT: the coin-slot that has its tries keeps its B; the next one has the new; it stays live all the while. The next slot's tries ("sl3_next_slot") carry the same B
#[test]
fn dip116_min_a_change_in_flight() {
    let _acct = acct_lock(); let mut c = live("mfly", r#""sl3_next_slot": "on""#); let mut z = c.token(90, 1000, &[]); let bal = 100 * MT; let t = bag(&mut c, 1, 1000, bal); let q = |sol: u64| (sol as u128 * t.t as u128).div_ceil((t.v - sol) as u128) as u64; c.clock(&mut z, 1001, 1002);
    give(&mut c, &mut z, 1003, vec![pick_b(&t, 1004, bal)]); let w = c.p.armed[&t.mint]; let g = shots(&c, w); let b0 = 99 * MT; assert_eq!((last(&c, w).b, last(&c, w).dl), (b0, 1));
    let slot = |g: &Arc<Wn>, s: u64| { let now = arbx::fast::mono_ns() + 10_000_000_000; g.shots.take(s, now).map(|x| (x.slot, x.b)) };
    for (i, (word, b)) in [(r#", "sl3_min_sold": 1.85"#, bal - q(MIN)), (r#", "sl3_min_sold": 0.5"#, bal - q(S / 2)), ("", b0)].into_iter().enumerate() {
        let s = 1005 + i as u64; let was = last(&c, w); key(&mut c, &format!(r#""sl3_mode": "live", "sl3_next_slot": "on"{word}"#)); assert!(c.p.sl3.lv.on && c.p.armed.get(&t.mint) == Some(&w) && g.shots.alive(s - 1).is_none(), "still live, the window and its tries go on");
        assert_eq!(last(&c, w), was, "what has its tries keeps them"); give(&mut c, &mut z, s - 1, vec![pick_b(&t, s, bal)]); let x = last(&c, w); assert_eq!((x.slot, x.b, x.dl), (s, b, 1), "{i}");
    }
    // the sender takes each coin-slot's tries with the B it was made with: all of them
    let mut n = BTreeMap::new(); for _ in 0..60 { while let Some((s, b)) = slot(&g, 1006) { *n.entry((s, b)).or_insert(0u32) += 1; } std::thread::sleep(Duration::from_micros(50)); } assert!(n.keys().all(|(s, b)| *b == match s { 1006 => bal - q(S / 2), 1007 => b0, _ => 0 }) && n.len() == 2, "{n:?}");
    assert!(c.lines.iter().any(|l| l.contains("sl3_min_sold null -> 1.85")) && c.lines.iter().any(|l| l.contains("sl3_min_sold 1.85 -> 0.5")) && c.lines.iter().any(|l| l.contains("sl3_min_sold 0.5 -> null")), "{:?}", c.lines); done("mfly");
}

/// HIS BALANCE BETWEEN TWO TRIES: a small sale of his (0.9 SOL) ends nothing and moves no B; the rest of the 1.85 ends the tries. Without the key the small one ends them. A pick behind the small sale counts from what he holds then
#[test]
fn dip116_min_his_balance_between_two_tries() {
    let _acct = acct_lock(); let bal = 100 * MT;
    for on in [true, false] {
        let mut c = live("mbal", if on { r#""sl3_min_sold": 1.85"# } else { "" }); let mut z = c.token(90, 1000, &[]); let mut t = bag(&mut c, 1, 1000, bal); c.clock(&mut z, 1001, 1002); give(&mut c, &mut z, 1003, vec![pick_b(&t, 1004, bal)]); let w = c.p.armed[&t.mint]; let g = shots(&c, w); let x = last(&c, w);
        let need = bal - x.b; let e = t.sell_tok(H, 35 * MT); let got = e.sol; tb(&mut c, 1003, 906, e, HA, 65 * MT); if !on { assert!(g.shots.alive(1004).is_some() && c.p.sl3.lv.n.sales == 1); continue; }
        assert!(got < MIN && need > 35 * MT); assert_eq!((g.shots.alive(1004), last(&c, w), c.p.sl3.lv.n.sales), (None, x, 0), "he has not sold enough: the tries go on, the same B");
        // a pick made now: what it asks is counted from the 65 M he holds, at the curve as it is now
        let q = (MIN as u128 * t.t as u128).div_ceil((t.v - MIN) as u128) as u64; give(&mut c, &mut z, 1004, vec![pick_b(&t, 1005, 65 * MT)]); let y = last(&c, w); assert_eq!((y.slot, y.b), (1005, 65 * MT - q)); assert!(g.shots.alive(1004).is_none());
        // to the raw token: one short of slot 1004's B: nothing; that one: over
        let e = t.sell_tok(H, need - 35 * MT - 1); tb(&mut c, 1004, 906, e, HA, x.b + 1); assert_eq!((g.shots.alive(1004), c.p.sl3.lv.n.sales), (None, 0)); let e = t.sell_tok(H, 1); tb(&mut c, 1004, 907, e, HA, x.b); assert!(g.shots.alive(1004).is_some() && c.p.sl3.lv.n.sales == 1);
        // he had sold before the pick reached us: no try
        let mut u = bag(&mut c, 2, 1010, bal); c.clock(&mut z, 1011, 1012); let e = u.sell_tok(H, 90 * MT); tb(&mut c, 1012, 906, e, HA, 10 * MT); give(&mut c, &mut z, 1013, vec![pick_b(&u, 1014, bal)]); assert_eq!(skip(&c, &u.mint), "sale_seen");
    }
    done("mbal");
}

/// A BAG WORTH LESS THAN THE MINIMUM: nine tenths must be gone; or no try, and the next in the list has the slot
#[test]
fn dip116_min_a_small_bag() {
    let _acct = acct_lock();
    for skips in [false, true] {
        let mut c = live("msml", if skips { r#""sl3_min_sold": 1.85, "sl3_min_sold_small": "skip""# } else { r#""sl3_min_sold": 1.85"# }); let mut z = c.token(90, 1000, &[]); let (t, big_) = (bag(&mut c, 1, 1000, 50 * MT), bag(&mut c, 2, 1000, 100 * MT)); c.clock(&mut z, 1001, 1002);
        give(&mut c, &mut z, 1003, vec![pick_b(&t, 1004, 50 * MT), pick_b(&big_, 1004, 100 * MT)]);
        if skips { assert!(skip(&c, &t.mint) == "bag_small" && !c.p.armed.contains_key(&t.mint) && c.p.armed.contains_key(&big_.mint) && c.p.sl3.lv.n.skips["bag_small"] == 1); }
        else { let w = c.p.armed[&t.mint]; assert!(last(&c, w).b == 5 * MT && !c.p.armed.contains_key(&big_.mint)); let r = c.last("sl3_slot", &t.mint); assert!(r["min_sold"]["small"] == true && r["min_sold"]["tokens"].is_null() && r["min_sold"]["bag_sol"].as_f64().is_some_and(|x| x > 1.0 && x < 1.85) && r["b"] == 5 * MT, "{r}"); }
    }
    done("msml");
}

/// THE WORDS: what is refused changes nothing, aloud; the limits line, the status; nobody else reads the key
#[test]
fn dip116_min_the_words() {
    let _acct = acct_lock(); let mut c = live("mkey", r#""sl3_min_sold": 1.85, "sl3_min_sold_small": "skip""#); let k = |c: &Ctx| (c.p.sl2.k.s3.min_sold, c.p.sl2.k.s3.small_skip); assert_eq!(k(&c), (MIN, true));
    assert!(c.lines.iter().any(|l| l.contains("SELLER 3 LIVE") && l.contains("HIS SALE must have brought at least 1.85 SOL before the fee (a smaller bag: no try)"))); let j = c.p.sl3_lv_json(); assert!(j["limits"]["min_sold"] == 1.85 && j["limits"]["min_sold_small"] == "skip", "{j}");
    for (w, v) in [("sl3_min_sold", "0.09"), ("sl3_min_sold", "10.1"), ("sl3_min_sold", "-1"), ("sl3_min_sold", "\"off\""), ("sl3_min_sold", "\"1.85\""), ("sl3_min_sold", "true"), ("sl3_min_sold_small", "\"none\""), ("sl3_min_sold_small", "0.9")] {
        let n = c.recs.len(); let o = if w == "sl3_min_sold" { r#""sl3_min_sold_small": "skip""# } else { r#""sl3_min_sold": 1.85"# }; key(&mut c, &format!(r#""sl3_mode": "live", {o}, "{w}": {v}"#)); assert!(k(&c) == (MIN, true) && c.p.sl3.lv.on && c.recs[n..].iter().any(|r| r["ok"] == false && r["key"] == w), "{w} {v}: {:?} {:?}", k(&c), &c.recs[n..]);
    }
    for (v, x) in [("0.1", 100_000_000u64), ("10", 10 * S), ("0", 0), ("0.0", 0)] { key(&mut c, &format!(r#""sl3_mode": "live", "sl3_min_sold": {v}"#)); assert_eq!(k(&c), (x, false), "{v}"); }
    // without it: no word of it in the state, the status, the line
    key(&mut c, r#""sl3_mode": "live""#); let (j, m) = (c.p.sl3_lv_json(), c.p.sl3_meaning()); assert!(j["limits"].as_object().unwrap().len() == 4 && !m.contains("HIS SALE") && c.p.sl2_state().get("sl3_min_sold").is_none() && c.p.sl2_state().get("sl3_min_sold_small").is_none());
    let d = concat!(env!("CARGO_MANIFEST_DIR"), "/src/bin/snipe_engine"); let mut v: Vec<String> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()).filter(|e| std::fs::read_to_string(e).is_ok_and(|s| s.contains("sl3_min_sold") || s.contains("s3.min_sold"))).map(|e| e.file_name().unwrap().to_string_lossy().to_string()).collect(); v.sort(); assert_eq!(v, ["dip116_minsold_tests.rs", "ps111_keys.rs", "ps118_sl3.rs", "ps119_sl3live.rs"]);
    done("mkey");
}
