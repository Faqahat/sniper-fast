// =====================================================================================================================
// dip85 tests: the twin test's TIP cell (T): twin A = today's A (its tipped copies at rtwin_tip_a when set), twin B = A's exact lanes / CU
// limit / CU price with every TIPPED copy at rtwin_tip_b; untipped copies untipped.
//  * the keys: rtwin_cells with "T", rtwin_tip_a / rtwin_tip_b parsed, ranges refused, a tip under the route lanes' largest kind minimum
//    REFUSED (old value stays), a T weight without rtwin_tip_b REFUSED (old cells stay), the state / run_end / LIVE line show them
//  * the cell draw with T (T = 0: cell_draw exactly), the recipes of T, the worst case with the raised tips (the gate's loss cap)
//  * THE TWINS' BYTES in cell T: the same lanes, CU limit, CU price, size, min_out; only the tip transfers differ (A at tip_a or the lanes'
//    own, B at tip_b); the tipless variant has no tip in both; the scope is restored after the prepare (nothing else is ever tipped)
//  * a T pair's record: cell "T", b_recipe "B-tip", each twin's recipe tip, the variants' tips, tip_paid, the round trip with B's tip
// =====================================================================================================================
use super::pslive::ps55_mh1::Kv;
use super::rtwin::*;
use super::rtwinctl::*;
use arbx::tx::Pk;
use ed25519_dalek::SigningKey;
use std::sync::Arc;

const SOL: u64 = 1_000_000_000;

#[test]
fn dip85_keys_parse_refusals_floor_and_state() {
    // parsing
    let c = ctl_parse(br#"{"rtwin_cells": {"L": 0, "F": 0, "P": 0, "T": 100}, "rtwin_tip_a": 1000000, "rtwin_tip_b": 5000000}"#, SOL).unwrap();
    assert!(c.errs.is_empty(), "{:?}", c.errs);
    assert!(c.any);
    assert_eq!((c.cells, c.cell_t, c.tipa, c.tipb), (Kv::Val([0, 0, 0]), Kv::Val(100), Kv::Val(1_000_000), Kv::Val(5_000_000)));
    let c = ctl_parse(br#"{"rtwin_cells": {"L": 70, "F": 15, "P": 15}}"#, SOL).unwrap();
    assert_eq!((c.cells, c.cell_t, c.tipa, c.tipb), (Kv::Val([70, 15, 15]), Kv::Val(0), Kv::Absent, Kv::Absent), "absent T = 0");
    assert!(ctl_parse(br#"{"rtwin_tip_b": 5000000}"#, SOL).unwrap().any, "a tip key alone uses the test");
    assert_eq!(ctl_parse(br#"{"rtwin_tip_b": 20000000}"#, SOL).unwrap().tipb, Kv::Val(20_000_000), "0.02 SOL is the top");
    for (k, v) in [("rtwin_tip_a", "20000001"), ("rtwin_tip_b", "-1"), ("rtwin_tip_b", "\"x\""), ("rtwin_tip_a", "1.5"), ("rtwin_cells", r#"{"T": 1001}"#),
        ("rtwin_cells", r#"{"L": 0, "T": 0}"#), ("rtwin_cells", r#"{"T": -1}"#)] {
        let c = ctl_parse(format!("{{\"{k}\": {v}}}").as_bytes(), SOL).unwrap();
        assert!(c.errs.iter().any(|(x, _)| *x == k), "{k}: {v} must be refused ({:?})", c.errs);
    }
    // a bad cells value is Bad for both the L/F/P part and T (the old cells stay whole)
    let c = ctl_parse(br#"{"rtwin_cells": {"T": 1001}}"#, SOL).unwrap();
    assert_eq!((c.cells, c.cell_t), (Kv::Bad, Kv::Bad));

    // apply: the floor, the T-needs-tip_b rule
    let mu = [9u8; 32];
    let mut r = Rtwin::new(true, SOL, mu, None);
    r.c.tip_floor = 1_000_000;
    // T without tip_b: the cells change is REFUSED (the defaults stay)
    let o = r.c.apply(ctl_parse(br#"{"rtwin": "log", "rtwin_cells": {"L": 0, "F": 0, "P": 0, "T": 100}}"#, SOL), "ctl");
    assert!(o.iter().any(|x| x.rec["ok"] == false && x.rec["key"] == K_CELLS && x.line.contains("REFUSED")), "{:?}", o.iter().map(|x| x.line.clone()).collect::<Vec<_>>());
    assert_eq!((r.c.k.cells, r.c.k.cell_t, r.c.k.tip_b), ([70, 15, 15], 0, None));
    // with tip_b: accepted; the change record shows T and both tips
    let o = r.c.apply(ctl_parse(br#"{"rtwin": "log", "rtwin_cells": {"L": 0, "F": 0, "P": 0, "T": 100}, "rtwin_tip_a": 1000000, "rtwin_tip_b": 5000000}"#, SOL), "ctl");
    assert_eq!((r.c.k.cells, r.c.k.cell_t, r.c.k.tip_a, r.c.k.tip_b), ([0, 0, 0], 100, Some(1_000_000), Some(5_000_000)));
    let ch = o.iter().find(|x| x.rec["ok"] == true).expect("a change record");
    assert_eq!(ch.rec["dip80"]["rtwin_cells"], serde_json::json!({"L": 0, "F": 0, "P": 0, "T": 100}));
    assert_eq!((ch.rec["dip80"]["rtwin_tip_a"].as_u64(), ch.rec["dip80"]["rtwin_tip_b"].as_u64()), (Some(1_000_000), Some(5_000_000)));
    assert!(ch.rec["was"]["dip80"]["rtwin_tip_b"].is_null());
    assert!(ch.line.contains("rtwin_tip_b null -> 5000000"), "{}", ch.line);
    // a tip under the floor: REFUSED, the old value stays
    let o = r.c.apply(ctl_parse(br#"{"rtwin": "log", "rtwin_cells": {"T": 100}, "rtwin_tip_a": 999999, "rtwin_tip_b": 5000000}"#, SOL), "ctl");
    assert!(o.iter().any(|x| x.rec["ok"] == false && x.rec["key"] == K_TIPA && x.line.contains("below 1000000")));
    assert_eq!((r.c.k.tip_a, r.c.k.tip_b), (Some(1_000_000), Some(5_000_000)));
    // the file drops tip_b but keeps T: tip_b would be gone -> the cells are refused and the old cells + old tip_b stay
    let o = r.c.apply(ctl_parse(br#"{"rtwin": "log", "rtwin_cells": {"L": 5, "T": 100}, "rtwin_tip_a": 1000000}"#, SOL), "ctl");
    assert!(o.iter().any(|x| x.rec["ok"] == false && x.rec["key"] == K_CELLS));
    assert_eq!((r.c.k.cells, r.c.k.cell_t, r.c.k.tip_b), ([0, 0, 0], 100, Some(5_000_000)));
    // a bad tip_b value (out of range): Bad -> the old value
    r.c.apply(ctl_parse(br#"{"rtwin": "log", "rtwin_cells": {"T": 100}, "rtwin_tip_a": 1000000, "rtwin_tip_b": 30000000}"#, SOL), "ctl");
    assert_eq!(r.c.k.tip_b, Some(5_000_000));
    // the engine's floor from the route lanes (lower): a smaller tip is taken
    r.c.tip_floor = 1_000;
    r.c.apply(ctl_parse(br#"{"rtwin": "log", "rtwin_cells": {"T": 100}, "rtwin_tip_a": 5000, "rtwin_tip_b": 20000000}"#, SOL), "ctl");
    assert_eq!((r.c.k.tip_a, r.c.k.tip_b, r.c.k.cells, r.c.k.cell_t), (Some(5_000), Some(20_000_000), [0, 0, 0], 100));
    // run_end shows both tips and T
    let j = r.json().unwrap();
    assert_eq!((j["keys"]["rtwin_tip_a"].as_u64(), j["keys"]["rtwin_tip_b"].as_u64(), j["keys"]["rtwin_cells"]["T"].as_u64()), (Some(5_000), Some(20_000_000), Some(100)));
    // the LIVE line names cell T and its tips; the status part counts T
    r.c.apply(ctl_parse(br#"{"rtwin": "log", "rtwin_cells": {"L": 1, "T": 3}, "rtwin_tip_b": 5000000}"#, SOL), "ctl");
    let o = r.c.apply(ctl_parse(br#"{"rtwin": "live", "rtwin_cells": {"L": 1, "T": 3}, "rtwin_tip_b": 5000000}"#, SOL), "ctl");
    assert!(o.iter().any(|x| x.line.contains("cells L/F/P 1/0/0 T 3 (tips A own B 5000000 lamports)")), "{:?}", o.iter().map(|x| x.line.clone()).collect::<Vec<_>>());
    assert!(r.line().contains("(L/F/P 0/0/0 T 0)"), "{}", r.line());
    // T back to 0 and the tip keys removed: the run_end keys object has no tip key, cells no T
    r.c.apply(ctl_parse(br#"{"rtwin": "log"}"#, SOL), "ctl");
    let j = r.json().unwrap();
    assert!(j["keys"].get("rtwin_tip_a").is_none() && j["keys"].get("rtwin_tip_b").is_none());
    assert!(j["keys"]["rtwin_cells"].get("T").is_none());
    assert_eq!(r.c.k.cell_t, 0);
    // without fastfire the floor stays the safe default
    assert_eq!(Rtwin::new(true, SOL, mu, None).c.tip_floor, tip_floor_of_routes().unwrap_or(TIP_FLOOR_DEF));
}

#[test]
fn dip85_cell_draw_with_t() {
    let w = [70u32, 15, 15];
    for r in 0..20_000u64 { assert_eq!(cell_draw4(mix(r), w, 0), cell_draw(mix(r), w), "T = 0: dip82b's draw"); }
    for r in 0..1_000u64 { assert_eq!(cell_draw4(mix(r), [0, 0, 0], 100), Cell::T, "T only"); }
    let mut n = std::collections::BTreeMap::new();
    for r in 0..200u64 { *n.entry(cell_draw4(r, w, 100)).or_insert(0) += 1; }
    assert_eq!((n[&Cell::L], n[&Cell::F], n[&Cell::P], n[&Cell::T]), (70, 15, 15, 100), "exact shares over one cycle");
    let mut m = std::collections::BTreeMap::new();
    for r in 0..100_000u64 { *m.entry(cell_draw4(mix(r), [0, 0, 50], 50)).or_insert(0u32) += 1; }
    assert!((49_000..51_000).contains(&m[&Cell::T]) && (49_000..51_000).contains(&m[&Cell::P]), "{m:?}");
    assert_eq!((Cell::T.s(), Cell::T.b()), ("T", "B-tip"));
}

#[test]
fn dip85_recipes_and_worst_case() {
    let mut k = Keys::defaults(SOL);
    k.tip_a = Some(1_000_000);
    k.tip_b = Some(5_000_000);
    let [a, b] = recipes(Cell::T, &k, &["JitoLabs"]);
    assert_eq!((a.name, a.cu_limit, a.cu_price, a.tip, a.extra.len()), ("A", 100_000, 5_000_000, Some(1_000_000), 0));
    assert_eq!((b.name, b.cu_limit, b.cu_price, b.tip, b.extra.len()), ("B-tip", 100_000, 5_000_000, Some(5_000_000), 0), "only the tip differs");
    assert_eq!(a.total_fee(), b.total_fee());
    assert_eq!((a.json()["tip"].as_u64(), b.json()["tip"].as_u64()), (Some(1_000_000), Some(5_000_000)));
    // the other cells: no tip on either twin, no "tip" in their records (dip82b's)
    for cell in [Cell::L, Cell::F, Cell::P] {
        let [a, b] = recipes(cell, &k, &["JitoLabs"]);
        assert!(a.tip.is_none() && b.tip.is_none() && a.json().get("tip").is_none() && b.json().get("tip").is_none(), "{cell:?}");
        assert_eq!(k.pair_worst_for(cell), k.pair_worst(), "{cell:?}: dip82b's worst case");
    }
    // without rtwin_tip_a: A's copies at the lanes' own tips
    k.tip_a = None;
    let [a, _] = recipes(Cell::T, &k, &[]);
    assert!(a.tip.is_none());
    // the worst case: both sizes + both fees (the larger recipe's, as before) + A's tip (tip_a or 0.01) + B's tip
    let fee = total_fee(k.cu_limit, k.cu_price.max(fee_price(k.fee_total, k.cu_limit)));
    assert_eq!(k.pair_worst_for(Cell::T), 2 * (k.size + fee) + 10_000_000 + 5_000_000);
    k.tip_a = Some(1_000_000);
    assert_eq!(k.pair_worst_for(Cell::T), 2 * (k.size + fee) + 1_000_000 + 5_000_000);
    k.tip_b = Some(20_000_000);
    assert_eq!(k.pair_worst_for(Cell::T), 2 * (k.size + fee) + 1_000_000 + 20_000_000);
    assert!(k.pair_worst_for(Cell::T) < k.pair_worst() + 20_000_000);
    // the gate's loss cap with the raised tip: a spend where an L pair still goes but a T pair at 0.02 SOL tip does not
    k.tip_a = None;
    let ok = Gate { accepted: true, launch: Some((true, true)), ready: true, nonces_ready: 4, bal: Some(SOL), live: true, can_fire: true, ..Default::default() };
    let spent = k.loss_cap as i64 - k.pair_worst() as i64;
    let g_l = Gate { spent, pair_worst: k.pair_worst_for(Cell::L), ..ok.clone() };
    let g_t = Gate { spent, pair_worst: k.pair_worst_for(Cell::T), ..ok.clone() };
    assert_eq!(gate_why(&g_l, &k), None);
    assert_eq!(gate_why(&g_t, &k), Some("loss_cap"), "B's 0.02 SOL tip counts in the worst case");
    // through the engine's gate: the reservation of an open T pair uses its own worst case
    let mut r = Rtwin::new(true, SOL, [9u8; 32], None);
    r.c.tip_floor = 1_000;
    r.c.apply(ctl_parse(br#"{"rtwin": "log", "rtwin_cells": {"T": 1}, "rtwin_tip_b": 20000000}"#, SOL), "ctl");
    assert_eq!(r.gate(ok.clone(), Cell::T).pair_worst, r.c.k.pair_worst_for(Cell::T));
    assert_eq!(r.gate(ok.clone(), Cell::L).pair_worst, r.c.k.pair_worst());
}

/// the twin test's lanes (dip80's set): two tip families in A (nozomi 1M, jito-tx-tt 5,000) and an untipped lane
async fn lanes85() -> Arc<arbx::send::Paths> {
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![
        toml_of("name = \"nozomi\"\nkind = \"nozomi\"\nurl = \"http://127.0.0.1:1/?c=t85\"\ntip_lamports = 1000000\n"),
        toml_of("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\n"),
        toml_of("name = \"jito-tx-tt\"\nkind = \"jito-tx\"\nurl = \"http://127.0.0.1:1/api/v1/transactions\"\ntip_lamports = 5000\nmax_per_sec = 1\n"),
    ];
    let (p, notes) = arbx::send::Paths::new(&pcs, arbx::send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    assert_eq!(p.list.len(), 3, "{notes:?}");
    p
}

fn ixs_of(raw: &[u8]) -> (arbx::tx::Tx, Vec<(Pk, Vec<Pk>, Vec<u8>)>) {
    let (t, n) = arbx::tx::parse_wire(raw).unwrap();
    assert_eq!(n, raw.len());
    let r = t.ixs.iter().map(|ix| (t.keys[ix.program as usize], ix.accounts.iter().map(|a| t.keys[*a as usize]).collect(), ix.data.clone())).collect();
    (t, r)
}

/// every tip transfer of a variant's tx: (to, lamports)
fn tips_of(ixs: &[(Pk, Vec<Pk>, Vec<u8>)]) -> Vec<(Pk, u64)> {
    ixs.iter().filter(|x| x.0 == [0u8; 32] && x.2.len() == 12 && x.2[..4] == 2u32.to_le_bytes()).map(|x| (x.1[1], u64::from_le_bytes(x.2[4..12].try_into().unwrap()))).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip85_tip_cell_twins_bytes_only_tips_differ() {
    let paths = lanes85().await;
    let main = SigningKey::from_bytes(&[0x85; 32]);
    let mu: Pk = main.verifying_key().to_bytes();
    let tk = SigningKey::from_bytes(&[0x86; 32]);
    let tu: Pk = tk.verifying_key().to_bytes();
    let fm = super::fastfire::for_test(&main, mu, &paths.list);
    let f = fm.twin_fast(&tk, tu);
    let fan: Vec<Arc<arbx::send::Path>> = paths.list.clone();
    let mut mint = [0x85u8; 32];
    mint[31] = 0x17;
    let launch = arbx::snipe_build::launch_from_target(mint, [0xC8; 32]);
    let (n1, n2) = (([0xA1u8; 32], [0x11u8; 32]), ([0xB2u8; 32], [0x22u8; 32]));
    let meta = super::lat::Meta { route: "dip85-test".into(), ..Default::default() };
    let buy_disc = arbx::snipe_build::BUY_EXACT_QUOTE_IN_V3_DISC;
    let mut k = Keys::defaults(SOL);
    let (_, mo) = quote_min_out(k.size, 30_000_000_000, 1_073_000_000_000_000, 95, 30, k.slip);
    // (tip_a, tip_b) cases: a 2-level ladder 0.001 vs 0.005, and tip_a absent (A at each lane's own tip)
    for (ta, tb) in [(Some(1_000_000u64), 5_000_000u64), (None, 2_000_000)] {
        k.tip_a = ta;
        k.tip_b = Some(tb);
        k.cell_t = 100;
        let rs = recipes(Cell::T, &k, &["JitoLabs"]);
        let mut pp = build_pair(&f, &launch, 1000, mo, k.size, [0; 6], [n1, n2], &rs, [fan.clone(), fan.clone()], &meta).unwrap();
        assert_eq!(super::twin_tip(), None, "the scope is restored after the prepare");
        // per twin: (lanes, cu limit, cu price, buy data, tipless lanes, [tip per tipped variant with its lanes])
        let mut shape: Vec<(Vec<String>, Option<u32>, Option<u64>, Vec<u8>, Vec<String>)> = Vec::new();
        for (i, p) in pp.iter_mut().enumerate() {
            f.nv_sign_all(p);
            let nf = p.nonce.as_ref().unwrap();
            assert_eq!(nf.acct, if i == 0 { n1.0 } else { n2.0 });
            assert_eq!(nf.vars.len(), 3, "nozomi, jito-tx-tt, the tipless one");
            let mut tipless = Vec::new();
            let (mut lim0, mut price0, mut buy0) = (None, None, Vec::new());
            for v in &nf.vars {
                let (t, ixs) = ixs_of(&v.raw);
                assert_eq!(t.keys[0], tu, "the TEST wallet");
                let cb: Vec<&Vec<u8>> = ixs.iter().filter(|x| x.0 == arbx::tx::COMPUTE_BUDGET).map(|x| &x.2).collect();
                lim0 = cb.iter().find(|d| d[0] == 2).map(|d| u32::from_le_bytes(d[1..5].try_into().unwrap()));
                price0 = cb.iter().find(|d| d[0] == 3).map(|d| u64::from_le_bytes(d[1..9].try_into().unwrap()));
                buy0 = ixs.iter().find(|x| x.2.starts_with(&buy_disc)).unwrap().2.clone();
                let lanes: Vec<&Arc<arbx::send::Path>> = v.paths.iter().map(|&j| &p.fan[j]).collect();
                let tt = tips_of(&ixs);
                match v.tip {
                    None => { assert!(tt.is_empty(), "untipped stays untipped"); tipless.extend(lanes.iter().map(|l| l.name.clone())); }
                    Some((acct, amt)) => {
                        assert_eq!(tt, vec![(acct, amt)], "one tip transfer, the variant's own");
                        let own = lanes.iter().map(|l| l.tip_lamports_cfg()).max().unwrap();
                        let want = if i == 1 { tb } else { ta.unwrap_or(own) };
                        assert_eq!(amt, want.max(lanes.iter().map(|l| l.kind.min_tip()).max().unwrap()), "twin {i} lanes {:?}", lanes.iter().map(|l| &l.name).collect::<Vec<_>>());
                        assert!(lanes.iter().all(|l| l.tip_accounts().contains(&acct)));
                        // every lane's own send check accepts the copy
                        for l in &lanes { assert!(l.check(&v.raw).is_ok(), "{} refuses its copy", l.name); }
                    }
                }
            }
            shape.push((p.fan.iter().map(|x| x.name.clone()).collect(), lim0, price0, buy0, tipless));
        }
        assert_eq!(shape[0], shape[1], "cell T: same lanes, CU limit, CU price, buy (size / min_out) and untipped lanes in both twins");
        assert_eq!((shape[0].1, shape[0].2), (Some(k.cu_limit), Some(k.cu_price)));
        assert_eq!(shape[0].4, ["staked-rpc"]);
        // the prepare's own record of the most it can tip: B's tip
        assert_eq!(pp[1].meta.tips, tb);
        // the variants the records carry (rtwin_fire / rtwin_pair "variants"): A's and B's tips per copy
        let va = pp[0].variants();
        let vb = pp[1].variants();
        assert!(vb.iter().filter(|v| !v.4.contains(&"staked-rpc".to_string())).all(|v| v.2 == tb));
        assert!(vb.iter().filter(|v| v.4.contains(&"staked-rpc".to_string())).all(|v| v.2 == 0));
        if let Some(a) = ta { assert!(va.iter().filter(|v| v.2 > 0).all(|v| v.2 == a)); }
        else { assert_eq!(va.iter().map(|v| v.2).filter(|x| *x > 0).collect::<std::collections::BTreeSet<_>>(), [5_000u64, 1_000_000].into_iter().collect()); }
    }
    // the other cells are untouched by the tip keys: their twins carry each lane's own tip
    k.tip_a = Some(3_000_000);
    k.tip_b = Some(7_000_000);
    for cell in [Cell::F, Cell::P] {
        let rs = recipes(cell, &k, &[]);
        let mut pp = build_pair(&f, &launch, 1000, mo, k.size, [0; 6], [n1, n2], &rs, [fan.clone(), fan.clone()], &meta).unwrap();
        for p in pp.iter_mut() {
            f.nv_sign_all(p);
            let own: std::collections::BTreeSet<u64> = p.variants().iter().map(|v| v.2).collect();
            assert_eq!(own, [0u64, 5_000, 1_000_000].into_iter().collect(), "{cell:?}: the lanes' own tips");
        }
    }
    // and the main Fast's prepare outside any scope: the lanes' own tips
    let mut pm = fm.prepare_nonce_route(&launch, 1000, mo, [0; 6], Some(k.size), n1, fan.clone(), meta.clone(), None).unwrap();
    fm.nv_sign_all(&mut pm);
    assert_eq!(pm.variants().iter().map(|v| v.2).collect::<std::collections::BTreeSet<_>>(), [0u64, 5_000, 1_000_000].into_iter().collect());
}

fn side(rec: Recipe, tid: u64, sig: [u8; 64], tip: u64, lanes: &[&str]) -> Side {
    let v = super::Var { sig: bs58::encode(sig).into_string(), sig_b: sig, tip, tip_acct: (tip > 0).then_some([0x71; 32]), paths: lanes.iter().map(|s| s.to_string()).collect() };
    Side { recipe: rec, twin_id: tid, nonce: [tid as u8; 32], prep_id: tid, sig: v.sig.clone(), vars: vec![v], fan: lanes.iter().map(|s| s.to_string()).collect(), bytes: 900,
        deadline: Some(1002), t_fire: 1_001_000_000, writes: serde_json::json!([]), land: None, ok: None, via: "", err: None, tokens: 0, fee: None, landed: None, polled: false,
        covered: false }
}

#[test]
fn dip85_t_pair_record_tips_and_landing() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let dir = std::env::temp_dir().join(format!("dip85_pair_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let logp = dir.join("dip.jsonl");
    let _ = std::fs::remove_file(&logp);
    let log = super::DipLog::open(Some(logp.to_string_lossy().into())).unwrap();
    let rpc = Arc::new(arbx::rpc::Rpc::new("http://127.0.0.1:1".into()));
    let (mtx, _mrx) = tokio::sync::mpsc::unbounded_channel();
    let mut r = Rtwin::new(true, SOL, [9u8; 32], None);
    r.c.tip_floor = 1_000_000;
    r.c.apply(ctl_parse(br#"{"rtwin": "log", "rtwin_cells": {"T": 1}, "rtwin_tip_a": 1000000, "rtwin_tip_b": 5000000}"#, SOL), "ctl");
    r.test_budget(Budget::new("TESTWALLET", 1), Some(dir.join("budget.json").to_string_lossy().to_string()));
    let k = r.c.k.clone();
    let [ra, rb] = recipes(Cell::T, &k, &["JitoLabs"]);
    let (sa, sb, sa2) = ([0xA5u8; 64], [0xB5u8; 64], [0xA6u8; 64]);
    let mint = [0x68u8; 32];
    let mut a = side(ra, 2, sa, 1_000_000, &["nozomi"]);
    a.vars.push(super::Var { sig: bs58::encode(sa2).into_string(), sig_b: sa2, tip: 0, tip_acct: None, paths: vec!["staked-rpc".into()] });
    a.fan.push("staked-rpc".into());
    r.add_pair(Pair { id: 1, lwr3_id: 5, mint, launch: arbx::snipe_build::launch_from_target(mint, [0xC8; 32]), cell: Cell::T, first: 0,
        trig: ("TRIG".into(), 1000, 40, 1_000_000_000), leader: "L".into(), client: "JitoLabs".into(), next_client: "JitoLabs".into(), size: 10_000_000, quote: 1000,
        min_out: 850, worst: k.pair_worst_for(Cell::T), t_fire: 1_001_000_000, fired_at: std::time::Instant::now(),
        sides: [a, side(rb, 3, sb, 5_000_000, &["nozomi"])],
        sell_inflight: false, sells: Vec::new(), sell_sol: 0, sell_fee: 0, sold_at: None, unsold: false, shadow: serde_json::Value::Null, bal_before: None, skipped: Vec::new() });
    // B (0.005 tip) lands in the trigger slot at idx 42, A lands via its UNTIPPED copy at idx 60
    r.on_trade(&sb, &mint, true, 1000, 42, 1_002_000_000, 300_000, 10_000_000, 505_000, &log);
    r.on_trade(&sa2, &mint, true, 1000, 60, 1_002_500_000, 290_000, 10_000_000, 505_000, &log);
    {
        let p = r.pairs.get_mut(&1).unwrap();
        for s in p.sides.iter_mut() { s.covered = true; }
        p.sold_at = Some(std::time::Instant::now() - std::time::Duration::from_secs(3));
    }
    r.on_trade(&[0x5E; 64], &mint, false, 1001, 7, 1_003_000_000, 0, 19_000_000, 5_000, &log);
    r.test_closes(&rpc, &mtx, &log);
    assert!(r.pairs.is_empty());
    assert_eq!(r.n.cells.get("T"), None, "fired counts are on_pick's (not this test's)");
    assert!(r.line().contains(" T 0)"), "{}", r.line());
    drop(log);
    let recs: Vec<serde_json::Value> = std::fs::read_to_string(&logp).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let pr = recs.iter().find(|x| x["ev"] == "rtwin_pair").unwrap();
    assert_eq!((pr["cell"].as_str(), pr["b_recipe"].as_str()), (Some("T"), Some("B-tip")));
    assert_eq!((pr["sides"][0]["recipe"]["tip"].as_u64(), pr["sides"][1]["recipe"]["tip"].as_u64()), (Some(1_000_000), Some(5_000_000)));
    assert_eq!(pr["sides"][0]["recipe"]["cu_price"], pr["sides"][1]["recipe"]["cu_price"]);
    assert_eq!(pr["sides"][0]["variants"][0]["tip"], 1_000_000);
    assert_eq!(pr["sides"][0]["variants"][1]["tip"], 0, "the untipped copy");
    assert_eq!(pr["sides"][1]["variants"][0]["tip"], 5_000_000);
    assert_eq!((pr["sides"][0]["tip_paid"].as_u64(), pr["sides"][1]["tip_paid"].as_u64()), (Some(0), Some(5_000_000)), "A landed untipped: no tip; B paid 0.005");
    assert_eq!((pr["sides"][0]["pos_after_trigger"].as_i64(), pr["sides"][1]["pos_after_trigger"].as_i64()), (Some(20), Some(2)), "trades behind the trigger");
    assert_eq!(pr["landed_first"], "B");
    assert_eq!(pr["b_minus_a_idx"], -18);
    assert_eq!(pr["round_trip"]["tips"], 5_000_000);
    assert_eq!(pr["round_trip"]["pnl"], 19_000_000i64 - 20_000_000 - 1_010_000 - 5_000_000 - 5_000);
    let lb = recs.iter().find(|x| x["ev"] == "rtwin_land" && x["side"] == "B").unwrap();
    assert_eq!((lb["cell"].as_str(), lb["tip"].as_u64(), lb["pos_after_trigger"].as_i64()), (Some("T"), Some(5_000_000), Some(2)));
    let _ = std::fs::remove_dir_all(&dir);
}
