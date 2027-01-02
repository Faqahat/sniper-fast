// dip123 engine tests, THE SENDING SIDE of SELLER 3's price limit (ps119_sl3live.rs): only the smallest amount of tokens differs, in the coin-slot and in the bytes of the transaction; the records; a fill says its coin-slot's side
use super::*;
use arbx::seller3::Lx;
fn with(mut y: Yes3, x: f64, side: Option<&'static str>) -> Yes3 { y.limit = y.p.limit * x; y.lx = Lx { x, side }; y }
fn cut(r: &serde_json::Value, k: &[&str]) -> serde_json::Value { let mut r = r.clone(); for k in k { r.as_object_mut().unwrap().remove(*k); } r }

/// one pick through the main loop with each factor: the same window, tries, size, account, times; only the price limit and its words differ; without a key nothing is written down for a fill
#[test]
fn dip123_live_only_the_limit_differs() {
    let _acct = acct_lock(); let keys = [("", ""), (r#""sl3_limit_x": 1.275"#, "x 1.275 for every pick"), (r#""sl3_limit_x": 1.275, "sl3_limit_split": "half""#, "in HALF of the slots")]; let mut v = Vec::new();
    for (i, (x, side)) in [(1.5, None), (1.275, Some("all")), (1.275, Some("new")), (1.5, Some("old"))].into_iter().enumerate() {
        let tag = format!("lx{i}"); let (k, word) = keys[i.min(2)]; let mut c = live(&tag, k); let l = c.lines.iter().find(|l| l.contains("SELLER 3 LIVE")).unwrap().clone(); assert!(l.contains("THE PRICE LIMIT") == (i > 0) && l.contains(word), "{l}");
        let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 1, 1000, &[]); c.clock(&mut z, 1001, 1002); give(&mut c, &mut z, 1003, vec![with(pick(&t, 1004), x, side)]); let w = c.p.armed[&t.mint]; let s = shots(&c, w).shots.last().unwrap();
        let want = pl::limit_min_out(t.v, t.t, 490_000_000, arbx::presend::fee_rate(95, 30), 0.10 * x).unwrap().0; assert!(s.min_out.abs_diff(want) <= 2, "{} {want}", s.min_out); let r = c.last("sl3_slot", &t.mint); assert!(r["limit_x"].as_f64() == side.map(|_| x) && r["limit_side"].as_str() == side && r["limit"] == 0.10 * x && r["min_out"] == s.min_out, "{r}"); assert_eq!(c.p.sl3.lx.len(), side.is_some() as usize);
        let a = c.ev("presend_live_arm").pop().unwrap(); assert!(!a.to_string().contains("limit_x") && a["seller3"]["limit"] == 0.10 * x);
        v.push((s.min_out, (s.slot, s.acct, s.b, s.gap, s.n, s.dl, s.sent, s.stop), cut(&r, &["t", "ms_left", "limit", "min_out", "lim_vsol", "limit_x", "limit_side"]))); done(&tag);
    }
    assert!(v[1].0 == v[2].0 && v[0].0 == v[3].0 && v[1].0 < v[0].0, "{v:?}"); for x in &v[1..] { assert_eq!((x.1, &x.2), (v[0].1, &v[0].2)); }
}

/// A FILL SAYS THE SIDE OF THE COIN-SLOT WHOSE TRY FILLED: one window that holds a slot of each side; without a key, and where it cannot be told, nothing is written
#[test]
fn dip123_live_a_fill_says_its_side() {
    let _acct = acct_lock();
    // (which coin-slot's try fills; the side it must say)
    for (i, (which, land)) in [(0usize, 1004u64), (0, 1003), (1, 1004), (1, 1005), (2, 1005), (3, 1005)].into_iter().enumerate() {
        let tag = format!("lf{i}"); let mut c = live(&tag, r#""sl3_limit_x": 1.275, "sl3_limit_split": "half""#); let mut z = c.token(90, 1000, &[]); let mut t = coin(&mut c, 1, 1000, &[]); c.clock(&mut z, 1001, 1002); let none = which == 3; let (a, b) = if none { (None, None) } else { (Some("new"), Some("old")) };
        give(&mut c, &mut z, 1003, vec![with(pick(&t, 1004), if none { 1.5 } else { 1.275 }, a)]); let w = c.p.armed[&t.mint]; let m0 = shots(&c, w).shots.last().unwrap().min_out; if land > 1003 { give(&mut c, &mut z, 1004, vec![with(pick(&t, 1005), 1.5, b)]); } assert_eq!(c.p.armed[&t.mint], w); let m1 = shots(&c, w).shots.last().unwrap().min_out;
        c.seq += 1; let mut sg = [0u8; 64]; sg[..8].copy_from_slice(&c.seq.to_be_bytes()); sg[8] = 0x93; sg[9] = 0xA7; let m = [m0, m1, 1, m1][which];
        c.atx.send(Att { sp: None, w, n: 3, mint: t.mint, sig: sg, tag: pl::PS_TAG | (0xD93A << 32) | c.seq, path: "helius-ps".into(), client: "JitoLabs".into(), slot: land - 1, deadline: 1005, lim: 1.0, min_out: m, p_sign: 1.0, sign_pos: (land - 1, 0, 0), t_send: 1, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) },
            tip: 0, wst: "written", ob6: 0.0, grd: pslive::Grd::default(), fa: None, bd: None, x46: Default::default(), rf: None, rg: None, rv7: None }).unwrap(); c.p.drain_atts();
        let e = t.sell_tok(H, pct(5.0)); tb(&mut c, land, 5, e, HA, 0); c.fill(&mut t, sg, land, 9, 480_000_000); c.drain(); let r = c.last("presend_live_fill", &t.mint); assert!(r["w"] == w && r["kind"] == "sl3" && r["min_out"] == m, "{r}");
        let said = (r["limit_x"].as_f64(), r["limit_side"].as_str(), r["limit_used"].as_f64(), r["limit_slot"].as_u64());
        assert_eq!(said, match which { 0 => (Some(1.275), Some("new"), Some(0.10 * 1.275), Some(1004)), 1 => (Some(1.5), Some("old"), Some(0.10 * 1.5), Some(1005)), _ => (None, None, None, None) }, "{which} {land}: {r}"); done(&tag);
    }
    // another arm's fill, or one in another window, with the same amount: not touched
    let mut c = live("lfo", r#""sl3_limit_x": 1.275"#); let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 1, 1000, &[]); c.clock(&mut z, 1001, 1002); give(&mut c, &mut z, 1003, vec![with(pick(&t, 1004), 1.275, Some("all"))]); let w = c.p.armed[&t.mint]; let m = shots(&c, w).shots.last().unwrap().min_out;
    for (ev, dw, s, n) in [("presend_live_fill", 0, 1004u64, 1), ("presend_live_fill", 1, 1004, 0), ("presend_live_fill", 0, 1005, 0), ("presend_live_fill", 0, 1002, 0), ("presend_attempt_land", 0, 1004, 0)] { let mut v = serde_json::json!({"ev": ev, "w": w + dw, "slot": s, "min_out": m}); let was = v.clone(); c.p.sl3_lx_rec(&mut v); assert_eq!(v != was, n == 1, "{v}"); }
    // two coin-slots that fit, of two sides: it cannot be told, so nothing is said; of one side: it is
    let x = c.p.sl3.lx[0]; for (o, n) in [(Lx { x: 1.5, side: Some("old") }, false), (x.lx, true)] { c.p.sl3.lx.push_back(LxShot { lx: o, ..x }); let mut v = serde_json::json!({"ev": "presend_live_fill", "w": w, "slot": 1004, "min_out": m}); c.p.sl3_lx_rec(&mut v); assert_eq!(v.get("limit_x").is_some(), n, "{v}"); c.p.sl3.lx.pop_back(); }
    for _ in 0..300 { let x = c.p.sl3.lx[0]; c.p.sl3.lx.push_back(x); } let s = c.p.sh.cur_slot() + 4; c.clock(&mut z, 1004, s); give(&mut c, &mut z, s, vec![with(pick(&t, s + 1), 1.275, Some("all"))]); assert!(c.p.sl3.lx.len() == 301, "bounded: one in, one out"); done("lfo");
}

/// THE BYTES, from the real sender function: two picks that differ in the factor alone make transactions that differ in the 8 bytes of the smallest amount of tokens (and the signature) alone; 1.5 by the key = no key, byte for byte
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip123_live_the_bytes() {
    let _g = locks(); const Z: u64 = 11_700_000; t94::book(Z); let mut t = t94::Th::new(t94::cfg_of(&[]), [None; 3]).await; let sh = t.sh(); set(&sh); std::env::set_var("ARB_TEST_DIP94_KEY", "t94-not-a-key");
    // (a lane turns through its tip accounts from try to try: each round gets lanes of its own, at their beginning)
    let lane: arbx::config::SendPath = toml::from_str("name = \"flashblock-ps\"\nkind = \"flash-block\"\nurl = \"https://127.0.0.1:1/\"\ntoken_env = \"ARB_TEST_DIP94_KEY\"\ntip_lamports = 1000000\n").unwrap(); let mut scs = Vec::new();
    for _ in 0..3 { let (paths, _) = send::Paths::new(&[lane.clone()], send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap(); let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default(); routes.insert("default".into(), paths.list.iter().map(|p| RouteP { path: p.clone(), fast: None, bucket: send::TokenBucket::new(400.0, 100) }).collect());
        let sk = SigningKey::from_bytes(&[0x63; 32]); scs.push(SCfg { cfg: t.cfg.clone(), user: sk.verifying_key().to_bytes(), key: sk, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None }); }
    let slot = t94::at(Z, 0, 10); let id = 123_000_000u64; sh.slot.store(slot, Ordering::Relaxed); let (v0, t0) = (60_000_000_000u64, 536_500_000_000_000u64);
    let mut go = |x: f64| -> (u64, Vec<Vec<u8>>, Vec<serde_json::Value>) {
        let mut sc = scs.pop().unwrap(); let (w, wn) = win_of(&mut t, id, slot, ID3); let min_out = pl::limit_min_out(v0, t0, 490_000_000, 0.0125, 0.10 * x).unwrap().0; let s = Shot { min_out, ..shot(slot + 1, 0, 1, 13, 1) }; assert!(wn.shots.put(s)); let ((out, orx), (atx, _arx)) = (crossbeam_channel::unbounded(), crossbeam_channel::unbounded());
        *ps82_kestrel::test_raw::KEEP.lock().unwrap() = Some(Vec::new()); let mut global = send::TokenBucket::new(400.0, 100); let mut g105 = Default::default();
        for i in 1..=13 { let mut w = w.clone(); w.n = i - 1; let mut q = vec![Job { w, x: wn.clone(), s: Shot { sent: i, ..s }, arm: SL3 }]; send_pass(&sh, &mut g105, &mut sc, &mut global, &out, &atx, &mut q, None, &FxHashMap::default(), &mut Vec::new(), &mut Vec::new(), &mut FxHashMap::default()); }
        x90::del(id); let raw = ps82_kestrel::test_raw::KEEP.lock().unwrap().take().unwrap().into_iter().filter(|r| r.0 == id).map(|r| r.2).collect(); (min_out, raw, orx.try_iter().filter_map(pslive::Out::rec).filter(|r| r["ev"] == "presend_attempt").collect())
    };
    let (a, b, c) = (go(1.5), go(1.275), go(Lx::of(1.5, false, 7).x)); assert!(a.1.len() == 13 && b.1.len() == 13 && b.0 < a.0, "{} {}", a.1.len(), b.1.len()); assert!(a.1 == c.1, "1.5 by the key: the same bytes, signature and all");
    for (x, y) in a.1.iter().zip(&b.1) {
        assert_eq!(x.len(), y.len()); let at: Vec<usize> = x.windows(8).enumerate().filter(|(_, w)| *w == a.0.to_le_bytes()).map(|x| x.0).collect(); assert_eq!(at.len(), 1, "the amount stands once"); let p = at[0]; assert_eq!(y[p..p + 8], b.0.to_le_bytes());
        for i in (0..x.len()).filter(|i| !(1..65).contains(i) && !(p..p + 8).contains(i)) { assert_eq!(x[i], y[i], "byte {i}"); } assert_ne!(x[1..65], y[1..65]);
    }
    for (x, y) in a.2.iter().zip(&b.2) { for k in ["spend", "tip", "cu", "cu_price", "path", "deadline", "bytes", "lim", "sl3"] { if k == "sl3" { assert_eq!(cut(&x[k], &["late_ms"]), cut(&y[k], &["late_ms"])); } else { assert_eq!(x[k], y[k], "{k}"); } } assert!(x["min_out"] == a.0 && y["min_out"] == b.0); }
    t.end(); lat::test_book(0, None);
}
