// =====================================================================================================================
// dip83 PATH0 tests (rtwinctl.rs / rtwin.rs / lwr3ctl.rs / fastfire::Fast::fire_par):
//  * every dip83 key parsed, every bad value refused under "dip83" (the old value stays); absent = Keys::defaults (P0::default) and NO dip83
//    record; the dip80 records / recipes / cell draw unchanged when absent (the default golden)
//  * the position gate's min_out maths (gate_min_out), pct = quote_min_out, the deadline slot (deadline_of / prep_slot) and the twins' real
//    bytes (the Lighthouse deadline in the tx = trigger + slack; min_out in the buy = the gate's)
//  * fire_par: the same writes as fire(), async lanes first; fire() untouched
//  * trades_ahead (pos_after_trigger_trades); LWR3's gate keys + lw_min_out (absent = lr1ctl::min_out)
// =====================================================================================================================
use super::rtwin::*;
use super::rtwinctl::*;
use super::pslive::ps55_mh1::Kv;
use arbx::tx::Pk;
use ed25519_dalek::SigningKey;
use std::sync::Arc;

const SOL: u64 = 1_000_000_000;

#[test]
fn dip83_keys_parse_refuse_default() {
    // absent: every dip83 Kv absent, the keys = defaults, today's options
    let c = ctl_parse(br#"{"rtwin": "log"}"#, SOL).unwrap();
    assert_eq!((c.dl.clone(), c.slipm.clone(), c.par.clone(), c.xw.clone()), (Kv::Absent, Kv::Absent, Kv::Absent, Kv::Absent));
    let mut r = RtCtl::new(true, SOL, None);
    let out = r.apply(ctl_parse(br#"{"rtwin": "log"}"#, SOL), "f");
    assert!(out.iter().all(|o| o.rec.get("dip83").is_none() && o.rec.get("was").and_then(|w| w.get("dip83")).is_none()), "absent: no dip83 record");
    assert_eq!(r.k.p0, P0::default());
    assert!(r.k.p0.base().is_default() && r.k.p0.x_opt().is_default());
    // every key
    let all = br#"{"rtwin": "log", "rtwin_deadline_slack": 0, "rtwin_ps_deadline_slack": 1, "rtwin_slip_mode": "gate", "rtwin_gate_buys": 1,
        "rtwin_gate_buy_sol": 0.4, "rtwin_gate_tol": 0.01, "rtwin_parallel_writes": true, "rtwin_cell_x": 50,
        "rtwin_x": {"deadline_slack": 1, "slip_mode": "pct", "gate_buys": 2, "parallel_writes": false, "lanes": ["direct", "nozomi"]}}"#;
    let out = r.apply(ctl_parse(all, SOL), "f");
    let p = &r.k.p0;
    assert_eq!((p.dl, p.ps_dl, p.slip_mode, p.gate_buys, p.gate_sol, p.gate_tol, p.par, p.x_w), (Some(0), Some(1), SlipMode::Gate, 1, 400_000_000, 0.01, true, 50));
    assert_eq!(p.x, XOv { dl: Some(1), slip_mode: Some(SlipMode::Pct), gate_buys: Some(2), par: Some(false), lanes: vec!["direct".into(), "nozomi".into()] });
    assert_eq!(p.base(), Opt { dl: Some(0), gate: Some(1), par: true });
    assert_eq!(p.x_opt(), Opt { dl: Some(1), gate: None, par: false });
    let rec = out.iter().find(|o| o.rec.get("dip83").is_some()).expect("one dip83 change record");
    assert_eq!(rec.rec["dip83"]["rtwin_deadline_slack"], 0);
    assert!(out.iter().all(|o| o.rec.get("dip80").is_none_or(|d| d.get("rtwin_slip_mode").is_none())), "the dip80 record never carries dip83 keys");
    // bad values: refused under dip83, the old value stays
    for (k, v) in [("rtwin_deadline_slack", "5"), ("rtwin_deadline_slack", "-1"), ("rtwin_ps_deadline_slack", "\"x\""), ("rtwin_slip_mode", "\"limit\""),
        ("rtwin_gate_buys", "6"), ("rtwin_gate_buy_sol", "0.001"), ("rtwin_gate_buy_sol", "21"), ("rtwin_gate_tol", "0.3"), ("rtwin_parallel_writes", "1"),
        ("rtwin_cell_x", "1001"), ("rtwin_x", r#"{"bogus": 1}"#), ("rtwin_x", r#"{"lanes": ["astralane-ps"]}"#), ("rtwin_x", r#"{"deadline_slack": 9}"#), ("rtwin_x", "[]")] {
        let j = format!(r#"{{"rtwin": "log", "rtwin_deadline_slack": 0, "rtwin_ps_deadline_slack": 1, "rtwin_slip_mode": "gate", "rtwin_gate_buys": 1,
            "rtwin_gate_buy_sol": 0.4, "rtwin_gate_tol": 0.01, "rtwin_parallel_writes": true, "rtwin_cell_x": 50,
            "rtwin_x": {{"deadline_slack": 1, "slip_mode": "pct", "gate_buys": 2, "parallel_writes": false, "lanes": ["direct", "nozomi"]}}, "{k}": {v}}}"#);
        let before = r.k.p0.clone();
        let out = r.apply(ctl_parse(j.as_bytes(), SOL), "f");
        let bad = out.iter().find(|o| o.rec["ok"] == false).unwrap_or_else(|| panic!("{k}: {v} must be refused"));
        assert_eq!((bad.rec["key"].as_str(), bad.rec["dip83"].as_bool()), (Some(k), Some(true)), "{k} {v}");
        assert_eq!(r.k.p0, before, "{k} {v}: the old value stays");
    }
    // back to absent: defaults again (one dip83 record saying so)
    let out = r.apply(ctl_parse(br#"{"rtwin": "log"}"#, SOL), "f");
    assert_eq!(r.k.p0, P0::default());
    assert!(out.iter().any(|o| o.rec.get("dip83").is_some()));
}

#[test]
fn dip83_default_golden_recipes_cells_records() {
    // the dip80 recipes / their JSON / the cell draw with every dip83 key absent = dip82c's
    let k = Keys::defaults(SOL);
    for cell in [Cell::L, Cell::F, Cell::P] {
        let [a, b] = recipes(cell, &k, &["JitoLabs"]);
        for r in [&a, &b] {
            let j = r.json();
            let keys: Vec<&String> = j.as_object().unwrap().keys().collect();
            assert_eq!(keys, ["cu_limit", "cu_price", "extra_lanes", "recipe", "total_fee"], "default recipe JSON = dip80's fields only");
        }
    }
    for r in 0..10_000u64 { let x = mix(r); assert_eq!(cell_draw_x(x, k.cells, 0), cell_draw(x, k.cells)); }
    // pct: twin_min_out == quote_min_out exactly
    for (vs, vt) in [(30_000_000_000u64, 1_073_000_000_000_000u64), (55_000_000_000, 585_000_000_000_000), (80_000_000_000, 402_000_000_000_000)] {
        assert_eq!(twin_min_out(&Opt::default(), &k, vs, vt, 95, 30), quote_min_out(k.size, vs, vt, 95, 30, k.slip));
    }
    // deadline: absent slack = the run's N; the prepare's slot = the trigger's
    assert_eq!(deadline_of(1000, None, Some(1)), Some(1001));
    assert_eq!(prep_slot(1000, None, Some(1)), 1000);
    assert_eq!(prep_slot(1000, Some(0), None), 1000, "guard off: nothing moves");
    // cell X drawn only with its weight; its share
    let mut n = [0u32; 4];
    for i in 0..100_000u64 { match cell_draw_x(mix(i), [0, 0, 1], 9) { Cell::L => n[0] += 1, Cell::F => n[1] += 1, Cell::P => n[2] += 1, Cell::X => n[3] += 1 } }
    assert_eq!((n[0], n[1]), (0, 0));
    assert!((88_000..92_000).contains(&n[3]), "{n:?}");
}

#[test]
fn dip83_gate_min_out_maths() {
    let (size, vs, vt, f, c) = (10_000_000u64, 30_000_000_000u64, 1_073_000_000_000_000u64, 95u64, 30u64);
    // N = 0, tol 0: the plain quote
    let (q0, m0) = gate_min_out(size, vs, vt, f, c, 0, 500_000_000, 0.0);
    assert_eq!(q0, quote_min_out(size, vs, vt, f, c, 0.15).0);
    assert_eq!(m0, q0);
    // by hand: N = 1 of 0.5 SOL
    let fr = 125.0 / 1e4;
    let ahead = (500_000_000f64 / (1.0 + fr)) as u128;
    let vs2 = vs as u128 + ahead;
    let vt2 = vt as u128 * vs as u128 / vs2;
    let xin = (size as f64 / (1.0 + fr)) as u128;
    let q1 = (vt2 * xin / (vs2 + xin)) as u64;
    let (g1, m1) = gate_min_out(size, vs, vt, f, c, 1, 500_000_000, 0.005);
    assert_eq!(g1, q1);
    assert_eq!(m1, (q1 as f64 * 0.995).floor() as u64);
    // monotone: more buys allowed = lower min_out; the gate is far tighter than 15% pct for a small N
    let m2 = gate_min_out(size, vs, vt, f, c, 2, 500_000_000, 0.005).1;
    assert!(m0 > m1 && m1 > m2);
    assert!(m1 > quote_min_out(size, vs, vt, f, c, 0.15).1);
    // the fill condition: the curve after exactly N buys of B still gives >= min_out; after N buys + one more 0.1 SOL it does not
    let buy = |vs: u128, vt: u128, sol: u64| { let x = (sol as f64 / (1.0 + fr)) as u128; (vs + x, vt - vt * x / (vs + x)) };
    let (a, b) = buy(vs as u128, vt as u128, 500_000_000);
    let out = |vs: u128, vt: u128| (vt * xin / (vs + xin)) as u64;
    assert!(out(a, b) >= m1, "exactly one typical buy ahead: fills");
    let (a2, b2) = buy(a, b, 100_000_000);
    assert!(out(a2, b2) < m1, "one typical + 0.1 SOL more ahead: fails on chain");
    assert!(out(vs as u128, vt as u128) >= m1, "nothing ahead: fills");
    // the twin with the gate on uses it
    let mut k = Keys::defaults(SOL);
    k.p0.gate_sol = 500_000_000;
    let (q, m) = twin_min_out(&Opt { dl: None, gate: Some(1), par: false }, &k, vs, vt, f, c);
    assert_eq!((q, m), (quote_min_out(k.size, vs, vt, f, c, k.slip).0, m1));
    // never 0
    assert_eq!(gate_min_out(1, vs, vt, f, c, 5, 20 * SOL, 0.2).1, 1);
}

#[test]
fn dip83_deadline_slot() {
    assert_eq!(deadline_of(5000, Some(0), Some(1)), Some(5000));
    assert_eq!(deadline_of(5000, Some(3), Some(1)), Some(5003));
    assert_eq!(deadline_of(5000, Some(0), None), None);
    // prep_slot + the run's N = trigger + slack
    for n in 0..4u64 { for d in 0..5u64 { assert_eq!(prep_slot(5000, Some(d), Some(n)) + n, 5000 + d); } }
}

#[test]
fn dip83_trades_ahead() {
    // tape: (slot, idx, buy, own)
    let (u1, u2) = ([1u8; 32], [2u8; 32]);
    let tape = vec![(100, 3, true, false, u1), (100, 5, true, false, u1), (100, 6, false, false, u2), (100, 7, true, true, [9u8; 32]), (100, 9, true, false, u2), (101, 1, true, false, u1), (101, 4, true, false, u1)];
    assert_eq!(trades_ahead(&tape, (100, 3), (100, Some(8))), (2, 1, false), "idx 5 buy + idx 6 sell; the trigger and our own twin not counted");
    assert_eq!(trades_ahead(&tape, (100, 3), (101, Some(2))), (4, 3, false), "spill: the rest of the trigger slot + slot 101 before us");
    assert_eq!(trades_ahead(&tape, (100, 3), (101, None)), (3, 2, true), "no index: every trade before the slot, partial");
    assert_eq!(trades_ahead(&[], (100, 3), (100, Some(4))), (0, 0, false));
    let c = contest(&tape, (100, 3), (101, Some(2)));
    assert_eq!((c["ok_buys"].as_u64(), c["ok_sells"].as_u64(), c["wallets"].as_u64(), c["contested"].as_bool()), (Some(3), Some(1), Some(2), Some(true)));
    assert!(c["failed"].is_null(), "failed rival txs are not on the executed feed");
    assert_eq!(contest(&tape, (100, 3), (100, Some(6)))["contested"], false);
}

/// the dip80 tests' lanes (local URLs: nothing written) + one "slow" lane (kind tpu stand-in: an async send; here "rpc" is the fast HTTP kind)
async fn lanes83() -> Arc<arbx::send::Paths> {
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![
        toml_of("name = \"nozomi\"\nkind = \"nozomi\"\nurl = \"http://127.0.0.1:1/?c=t83\"\ntip_lamports = 1000000\n"),
        toml_of("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\n"),
    ];
    let (p, notes) = arbx::send::Paths::new(&pcs, arbx::send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    assert_eq!(p.list.len(), 2, "{notes:?}");
    p
}

fn lighthouse_deadline(raw: &[u8]) -> Option<u64> {
    let (t, _) = arbx::tx::parse_wire(raw).unwrap();
    t.ixs.iter().find(|ix| t.keys[ix.program as usize] == *super::LIGHTHOUSE).map(|ix| u64::from_le_bytes(ix.data[3..11].try_into().unwrap()))
}
fn buy_min_out(raw: &[u8]) -> u64 {
    let (t, _) = arbx::tx::parse_wire(raw).unwrap();
    let ix = t.ixs.iter().find(|ix| ix.data.starts_with(&arbx::snipe_build::BUY_EXACT_QUOTE_IN_V3_DISC)).unwrap();
    u64::from_le_bytes(ix.data[16..24].try_into().unwrap())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip83_twin_bytes_deadline_gate_par() {
    // the slot guard as dip67's tests set it (a process-wide OnceLock: whichever test set it first; its N is read back)
    let _ = super::SLOT_GUARD.set((super::GuardEnc { disc: 15, op: 4, acct: true }, 2));
    let n = super::SLOT_GUARD.get().unwrap().1;
    let paths = lanes83().await;
    let main = SigningKey::from_bytes(&[0x83; 32]);
    let mu: Pk = main.verifying_key().to_bytes();
    let tk = SigningKey::from_bytes(&[0x84; 32]);
    let tu: Pk = tk.verifying_key().to_bytes();
    let fm = super::fastfire::for_test(&main, mu, &paths.list);
    let f = fm.twin_fast(&tk, tu);
    let fan: Vec<Arc<arbx::send::Path>> = paths.list.clone();
    let mut mint = [0x83u8; 32];
    mint[31] = 0x17;
    let launch = arbx::snipe_build::launch_from_target(mint, [0xC8; 32]);
    let (n1, n2) = (([0xA3u8; 32], [0x13u8; 32]), ([0xB4u8; 32], [0x24u8; 32]));
    let meta = super::lat::Meta { route: "dip83-test".into(), ..Default::default() };
    let mut k = Keys::defaults(SOL);
    let (vs, vt) = (30_000_000_000u64, 1_073_000_000_000_000u64);
    let trig = 7_000u64;
    // GOLDEN: absent keys -> build_pair_opt with today's slot / min_out == build_pair byte for byte (every variant's message)
    let rs = recipes(Cell::P, &k, &[]);
    let (_, mo) = quote_min_out(k.size, vs, vt, 95, 30, k.slip);
    let mut g0 = build_pair(&f, &launch, trig, mo, k.size, [0; 6], [n1, n2], &rs, [fan.clone(), fan.clone()], &meta).unwrap();
    let mut g1 = build_pair_opt(&f, &launch, [prep_slot(trig, rs[0].opt.dl, Some(n)), prep_slot(trig, rs[1].opt.dl, Some(n))],
        [twin_min_out(&rs[0].opt, &k, vs, vt, 95, 30).1, twin_min_out(&rs[1].opt, &k, vs, vt, 95, 30).1], k.size, [0; 6], [n1, n2], &rs, [fan.clone(), fan.clone()], &meta).unwrap();
    for i in 0..2 {
        f.nv_sign_all(&mut g0[i]); f.nv_sign_all(&mut g1[i]);
        let (a, b) = (g0[i].nonce.as_ref().unwrap(), g1[i].nonce.as_ref().unwrap());
        assert_eq!(a.vars.len(), b.vars.len());
        for (x, y) in a.vars.iter().zip(&b.vars) { assert_eq!(x.msg, y.msg, "absent keys: the same message"); assert_eq!(x.raw, y.raw); }
        assert_eq!(g0[i].deadline, Some(trig + n));
        assert_eq!(lighthouse_deadline(&a.vars[0].raw), Some(trig + n), "today: the trigger slot + N");
    }
    // cell X: B = deadline 0 + gate <= 1; A = today
    k.p0.x_w = 1;
    k.p0.x = XOv { dl: Some(0), slip_mode: Some(SlipMode::Gate), gate_buys: Some(1), par: Some(true), lanes: vec![] };
    let rs = recipes(Cell::X, &k, &[]);
    assert_eq!((rs[0].opt, rs[1].opt), (Opt::default(), Opt { dl: Some(0), gate: Some(1), par: true }));
    assert_eq!(rs[1].json()["deadline_slack"], 0);
    let mos = [twin_min_out(&rs[0].opt, &k, vs, vt, 95, 30).1, twin_min_out(&rs[1].opt, &k, vs, vt, 95, 30).1];
    assert_eq!(mos[1], gate_min_out(k.size, vs, vt, 95, 30, 1, k.p0.gate_sol, k.p0.gate_tol).1);
    let mut pp = build_pair_opt(&f, &launch, [prep_slot(trig, rs[0].opt.dl, Some(n)), prep_slot(trig, rs[1].opt.dl, Some(n))], mos, k.size, [0; 6], [n1, n2], &rs,
        [fan.clone(), fan.clone()], &meta).unwrap();
    for (i, p) in pp.iter_mut().enumerate() {
        f.nv_sign_all(p);
        let want_dl = if i == 0 { trig + n } else { trig };
        assert_eq!(p.deadline, Some(want_dl), "twin {i}");
        for v in &p.nonce.as_ref().unwrap().vars {
            assert_eq!(lighthouse_deadline(&v.raw), Some(want_dl), "twin {i}: the Lighthouse deadline in the tx");
            assert_eq!(buy_min_out(&v.raw), mos[i], "twin {i}: the buy's min_out");
            assert_eq!(arbx::tx::parse_wire(&v.raw).unwrap().0.keys[0], tu);
        }
    }
    // the tipless variant (what the direct lane writes): staked-rpc's
    let raw = tipless_raw(&pp[1]).expect("a tipless variant");
    assert_eq!(&raw, &pp[1].nonce.as_ref().unwrap().vars.iter().find(|v| v.tip.is_none()).unwrap().raw);
    // fire_par vs fire: the same lanes written (nothing reaches the network: 127.0.0.1:1), the order async-first
    let r0 = f.fire(&mut g0[0]);
    let r1 = f.fire_par(&mut g1[0]);
    let names = |r: &super::fastfire::FireRec| { let mut v: Vec<String> = r.w.iter().map(|w| w.0.clone()).collect(); v.sort(); v };
    assert_eq!(names(&r0), names(&r1), "the same lanes");
    let pos = |r: &super::fastfire::FireRec, kind: &str| r.w.iter().position(|w| w.1 == kind);
    if let (Some(a), Some(h)) = (pos(&r1, "async"), pos(&r1, "http")) { assert!(a < h, "parallel: async before http"); }
    if let (Some(a), Some(h)) = (pos(&r0, "async"), pos(&r0, "http")) { assert!(h < a, "fire(): http before async (today)"); }
}

#[test]
fn dip83_lwr3_gate_keys() {
    use super::lwr3ctl as lw;
    let mut l = lw::Lwr3::new(true, SOL, None);
    let out = l.apply(lw::ctl_parse(br#"{"lwr3": "log"}"#, SOL), "f");
    assert!(out.iter().all(|o| o.rec.get("dip83").is_none()), "absent: no dip83 record");
    assert_eq!(l.k.gate, None);
    let (size, vs, vt) = (200_000_000u64, 30_000_000_000u64, 1_073_000_000_000_000u64);
    for probe in [false, true] {
        assert_eq!(lw::lw_min_out(probe, &l.k, size, vs, vt, 95, 30), super::lr1ctl::min_out(probe, size, vs, vt, 95, 30, l.k.guard), "absent: today's min_out");
    }
    let out = l.apply(lw::ctl_parse(br#"{"lwr3": "log", "lwr3_slip_mode": "gate", "lwr3_gate_buys": 1, "lwr3_gate_buy_sol": 0.5, "lwr3_gate_tol": 0.01}"#, SOL), "f");
    assert!(out.iter().any(|o| o.rec.get("dip83").is_some()));
    assert_eq!(l.k.gate, Some(1));
    assert_eq!(lw::lw_min_out(false, &l.k, size, vs, vt, 95, 30), gate_min_out(size, vs, vt, 95, 30, 1, 500_000_000, 0.01).1);
    assert_eq!(lw::lw_min_out(true, &l.k, size, vs, vt, 95, 30), u64::MAX, "probe never fills");
    for (k, v) in [("lwr3_slip_mode", "\"pct\""), ("lwr3_gate_buys", "6"), ("lwr3_gate_buy_sol", "0"), ("lwr3_gate_tol", "0.5")] {
        let j = format!(r#"{{"lwr3": "log", "lwr3_slip_mode": "gate", "lwr3_gate_buys": 1, "lwr3_gate_buy_sol": 0.5, "lwr3_gate_tol": 0.01, "{k}": {v}}}"#);
        let out = l.apply(lw::ctl_parse(j.as_bytes(), SOL), "f");
        let bad = out.iter().find(|o| o.rec["ok"] == false).unwrap_or_else(|| panic!("{k} {v}"));
        assert_eq!(bad.rec["dip83"], true);
        assert_eq!(l.k.gate, Some(1));
    }
    l.apply(lw::ctl_parse(br#"{"lwr3": "log"}"#, SOL), "f");
    assert_eq!(l.k.gate, None, "absent again: today");
}
