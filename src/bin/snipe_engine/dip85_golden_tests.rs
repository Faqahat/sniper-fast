// =====================================================================================================================
// dip85 GOLDEN: with no "rtwin_tip_*" key and no "T" in rtwin_cells, the twin test's OWN outputs are dip82b's byte for byte:
//  * every ledger-mode record / line of a sequence of control files (every key, live held, refusals, the fee combo, a stop),
//  * the recipes' records of L / F / P, the worst case, the gate's answers,
//  * a pair's whole life (rtwin_land, rtwin_sell_land, rtwin_pair with its budget), the 60 s status part, the run_end part.
// Volatile fields (clock "t", "held_s", "hist", the budget's "created" / "updated") are dropped; everything else is hashed.
// This file compiles unchanged on dip82b (4833b318): its digest there is DIP82B_RTWIN_DIGEST (measured by running this test on a
// dip82b worktree; see ~/sniper-handoff/dip85/BUILD.md).
// =====================================================================================================================
use super::rtwin::*;
use super::rtwinctl::*;
use arbx::tx::Pk;
use std::sync::Arc;

const SOL: u64 = 1_000_000_000;
/// the digest of this test's canonical text on dip82b 4833b318
pub(super) const DIP82B_RTWIN_DIGEST: &str = "17361b2b8a4f0ebe69651f9a97ac6c6a43859b581543567bc4ff085fbe07160d";

fn strip(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Object(m) => {
            for k in ["t", "held_s", "hist", "created", "updated"] { m.remove(k); }
            for x in m.values_mut() { strip(x); }
        }
        serde_json::Value::Array(a) => { for x in a.iter_mut() { strip(x); } }
        _ => {}
    }
}

fn side(rec: Recipe, tid: u64, nonce: Pk, sig: [u8; 64], tip: u64, lanes: &[&str]) -> Side {
    let v = super::Var { sig: bs58::encode(sig).into_string(), sig_b: sig, tip, tip_acct: (tip > 0).then_some([0x71; 32]), paths: lanes.iter().map(|s| s.to_string()).collect() };
    Side { recipe: rec, twin_id: tid, nonce, prep_id: tid, sig: v.sig.clone(), vars: vec![v], fan: lanes.iter().map(|s| s.to_string()).collect(), bytes: 900, deadline: Some(1002),
        t_fire: 1_001_000_000, writes: serde_json::json!([]), land: None, ok: None, via: "", err: None, tokens: 0, fee: None, landed: None, polled: false, covered: false }
}

/// the canonical text of the twin test's outputs without any dip85 key
pub(super) fn canonical_no_tip() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let push_outs = |out: &mut Vec<String>, o: Vec<Out>| for x in o { let mut r = x.rec.clone(); strip(&mut r); out.push(r.to_string()); out.push(x.line.clone()); };
    let mu = [9u8; 32];
    let mut r = Rtwin::new(true, SOL, mu, None);
    let all = r#""rtwin_size": 0.01, "rtwin_slippage": 0.15, "rtwin_cells": {"L": 70, "F": 15, "P": 15},
        "rtwin_lanes": {"JitoLabs": ["jito-tx-tt", "astralane-tt", "speedlanding-tt", "tpu-direct-tt"], "AgaveBam": ["jito-bundle-tt", "speedlanding-tt"], "other": ["tpu-direct-tt", "astralane-tt"]},
        "rtwin_drop": ["helius-swqos"], "rtwin_cu_limit": 100000, "rtwin_cu_price": 5000000, "rtwin_fee_total": 2005000, "rtwin_max_per_hour": 20, "rtwin_stop_pairs": 60,
        "rtwin_loss_cap": 0.4, "rtwin_max_open": 1, "rtwin_lane_gap_ms": 1000, "rtwin_yield": {"astralane-tt": "astralane-ps"}, "rtwin_yield_room": 2, "rtwin_exit": 1,
        "rtwin_wallet": "/x/rtwin_wallet.json", "rtwin_nonces": "/x/rtwin_nonces.txt", "rtwin_budget": "/x/rtwin_budget.json""#;
    let files: Vec<String> = vec![
        "{}".into(),
        format!("{{\"rtwin\": \"live\", {all}}}"),
        format!("{{\"rtwin\": \"log\", {all}}}"),
        format!("{{\"rtwin\": \"live\", {all}}}"),
        r#"{"rtwin": "live", "rtwin_cells": {"L": 10, "F": 20, "P": 30}, "rtwin_size": 0.02, "rtwin_exit": 2}"#.into(),
        r#"{"rtwin": "live", "rtwin_cells": {"L": 0, "F": 0, "P": 0}, "rtwin_fee_total": 100000}"#.into(),
        r#"{"rtwin": "live", "rtwin_cells": {"X": 1}, "rtwin_cu_limit": 20000, "rtwin_cu_price": 0, "rtwin_fee_total": 20000000}"#.into(),
        r#"{"rtwin": "probe", "rtwin_size": 0.06, "rtwin_lanes": {"JitoLabs": ["astralane-ps"]}}"#.into(),
        r#"{"rtwin": "live", "rtwin_cells": {"L": 1}, "rtwin_lanes": {"FireBAM": ["astralane-tt"]}, "rtwin_drop": [], "rtwin_loss_cap": 1.5}"#.into(),
    ];
    for f in &files {
        let o = r.c.apply(ctl_parse(f.as_bytes(), SOL), "ctl");
        push_outs(&mut out, o);
        out.push(r.line());
        let mut j = r.json().unwrap_or(serde_json::Value::Null);
        strip(&mut j);
        out.push(j.to_string());
    }
    let o = r.c.stop("loss_cap", "x".into(), serde_json::json!({"a": 1}));
    push_outs(&mut out, o);
    out.push(r.line());
    // the recipes, the worst case, the gate
    let k = r.c.k.clone();
    for cell in [Cell::L, Cell::F, Cell::P] {
        for clients in [&["JitoLabs"][..], &["FireBAM", "Firedancer"][..], &[][..]] {
            let rs = recipes(cell, &k, clients);
            out.push(format!("{} {} {} {}", cell.s(), cell.b(), rs[0].json(), rs[1].json()));
        }
    }
    let kd = Keys::defaults(SOL);
    out.push(format!("worst {} {}", k.pair_worst(), kd.pair_worst()));
    let ok = Gate { accepted: true, launch: Some((true, true)), ready: true, nonces_ready: 4, bal: Some(SOL), live: true, can_fire: true, pair_worst: kd.pair_worst(), ..Default::default() };
    for sp in [0i64, 300_000_000, 340_000_000, 360_000_000, 400_000_000] {
        let mut g = ok.clone();
        g.spent = sp;
        out.push(format!("gate {sp} {:?}", gate_why(&g, &kd)));
    }
    for c in 0..300u64 { out.push(format!("{}", cell_draw(mix(c), k.cells).s())); }
    // a pair's life
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let dir = std::env::temp_dir().join(format!("dip85_golden_{}_{}", std::process::id(), arbx::feeds::clock::now_ns()));
    std::fs::create_dir_all(&dir).unwrap();
    let logp = dir.join("dip.jsonl");
    let log = super::DipLog::open(Some(logp.to_string_lossy().into())).unwrap();
    let bp = dir.join("budget.json").to_string_lossy().to_string();
    let rpc = Arc::new(arbx::rpc::Rpc::new("http://127.0.0.1:1".into()));
    let (mtx, _mrx) = tokio::sync::mpsc::unbounded_channel();
    let mut r = Rtwin::new(true, SOL, mu, None);
    r.c.apply(ctl_parse(br#"{"rtwin": "log"}"#, SOL), "ctl");
    r.c.apply(ctl_parse(br#"{"rtwin": "live"}"#, SOL), "ctl");
    let mut b = Budget::new("TESTWALLET", 1);
    b.pairs = 1;
    b.spent = 380_000_000;
    r.test_budget(b, Some(bp));
    let k = r.c.k.clone();
    let mint = [0x66u8; 32];
    for (pid, cell, first, (sa, sb)) in [(1u64, Cell::L, 1usize, ([0xA5u8; 64], [0xB5u8; 64])), (2, Cell::F, 0, ([0xC5; 64], [0xD5; 64])), (3, Cell::P, 0, ([0xE5; 64], [0xF5; 64]))] {
        let [ra, rb] = recipes(cell, &k, &["JitoLabs"]);
        r.add_pair(Pair { id: pid, lwr3_id: 76 + pid, mint, launch: arbx::snipe_build::launch_from_target(mint, [0xC8; 32]), cell, first,
            trig: (format!("TRIG{pid}"), 1000 * pid, 40, 1_000_000_000 * pid), leader: "L".into(), client: "JitoLabs".into(), next_client: "AgaveBam".into(), size: 10_000_000,
            quote: 1000, min_out: 850, worst: k.pair_worst(), t_fire: 1_001_000_000 * pid, fired_at: std::time::Instant::now(),
            sides: [side(ra, 2 * pid, [0xA1; 32], sa, 1_000_000, &["nozomi"]), side(rb, 2 * pid + 1, [0xB2; 32], sb, if cell == Cell::F { 0 } else { 1_000_000 }, &["astralane-tt", "staked-rpc"])],
            sell_inflight: false, sells: Vec::new(), sell_sol: 0, sell_fee: 0, sold_at: None, unsold: false, shadow: serde_json::Value::Null, bal_before: Some(7), skipped: vec![("speedlanding-tt".into(), "lane_gap")] });
        r.on_trade(&sa, &mint, true, 1000 * pid, 50, 1_002_000_000 * pid, 400_000, 10_000_000, 505_000, &log);
        if pid == 1 { r.on_failed(&sb, 1000 * pid + 1, &log); } else { r.on_trade(&sb, &mint, true, 1000 * pid, 44, 1_002_100_000 * pid, 300_000, 10_000_000, 2_005_000, &log); }
        out.push(r.line());
        {
            let p = r.pairs.get_mut(&pid).unwrap();
            for s in p.sides.iter_mut() { s.covered = true; }
            p.sold_at = Some(std::time::Instant::now() - std::time::Duration::from_secs(3));
        }
        r.on_trade(&[0x5E; 64], &mint, false, 1000 * pid + 2, 7, 1_003_000_000 * pid, 0, 9_000_000, 5_000, &log);
        let o = r.test_closes(&rpc, &mtx, &log);
        push_outs(&mut out, o);
        out.push(r.line());
    }
    drop(log);
    for l in std::fs::read_to_string(&logp).unwrap().lines() {
        let mut v: serde_json::Value = serde_json::from_str(l).unwrap();
        strip(&mut v);
        out.push(v.to_string());
    }
    let mut j = r.json().unwrap();
    strip(&mut j);
    out.push(j.to_string());
    let _ = std::fs::remove_dir_all(&dir);
    out
}

pub(super) fn digest(lines: &[String]) -> String {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    for l in lines { h.update(l.as_bytes()); h.update(b"\n"); }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn dip85_golden_no_tip_keys_rtwin_outputs_are_dip82b() {
    let c = canonical_no_tip();
    let d = digest(&c);
    if let Ok(p) = std::env::var("DIP85_GOLDEN_DUMP") { std::fs::write(p, c.join("\n")).unwrap(); }
    eprintln!("dip85 golden: {} lines, sha256 {d}", c.len());
    assert!(c.len() > 300);
    assert_eq!(d, DIP82B_RTWIN_DIGEST, "no rtwin_tip_* key and no T: the twin test's records / lines / run_end are dip82b's");
}
