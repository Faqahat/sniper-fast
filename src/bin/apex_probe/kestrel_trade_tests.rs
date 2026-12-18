//! KESTREL LIVE tests: the start refusals (every required flag, the state's age, the model's sha256), the size table and the
//! per-pick guard in the signed bytes (2.25% create-slot fee), the legs rules, every budget / auto-stop, one buy per mint, the
//! exit timing and the DNS lane check.
use super::kestrel_trade::*;
use super::kestrel_trade::{gate, guard};
use super::logic::*;
use super::*;
use arbx::tx::parse_wire;
use std::collections::HashMap;

const MODEL: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/ops/apex_probe/kestrel_model_B_EVh_1217.txt");
/// test scratch under the repo's target dir (never /tmp)
fn scratch(name: &str) -> String {
    let d = concat!(env!("CARGO_MANIFEST_DIR"), "/target/kestrel-live-tests");
    std::fs::create_dir_all(d).unwrap();
    format!("{d}/{name}")
}
/// a state file with only the header + meta (what the age check reads before the passphrase)
fn fake_state(name: &str, last_launch_bt: Option<i64>) -> String {
    let p = scratch(name);
    let meta = match last_launch_bt { Some(b) => serde_json::json!({ "last_launch_bt": b, "last_launch_slot": 1 }), None => serde_json::json!({ "last_launch_slot": 1 }) };
    let m = serde_json::to_vec(&meta).unwrap();
    let mut b = arbx::kestrel::SNAP_MAGIC.to_vec();
    b.extend((m.len() as u64).to_le_bytes());
    b.extend(&m);
    b.extend(b"KSTRLEND");
    std::fs::write(&p, b).unwrap();
    p
}

const FULL: &[&str] = &["apex_probe", "--mode", "live", "--select", "kestrel", "--kestrel-live-ack", "I-UNDERSTAND", "--kill-below", "10.4", "--max-runtime-min", "360",
    "--max-spend-sol", "0.75", "--max-buys", "60"];

fn req_of(argv: &[&str]) -> Option<String> {
    let am = <Args as clap::CommandFactory>::command().try_get_matches_from(argv).unwrap();
    let a = <Args as clap::FromArgMatches>::from_arg_matches(&am).unwrap();
    live_refusal(&kestrel_live_req(&a, &am, a.mode == "live"))
}
/// FULL without the flag `f` (and its value)
fn without(f: &str) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = Vec::new();
    let mut i = 0;
    while i < FULL.len() { if FULL[i] == f { i += 2; continue; } v.push(FULL[i]); i += 1; }
    v
}

#[test]
fn live_refused_without_each_required_flag() {
    assert_eq!(req_of(FULL), None, "every required flag given: allowed");
    for (f, needle) in [("--kestrel-live-ack", "--kestrel-live-ack"), ("--kill-below", "--kill-below"), ("--max-runtime-min", "--max-runtime-min"),
        ("--max-spend-sol", "--max-spend-sol"), ("--max-buys", "--max-buys")] {
        let r = req_of(&without(f)).unwrap_or_else(|| panic!("{f} missing must be refused"));
        assert!(r.contains(needle), "{f}: {r}");
    }
    // the ack must be exactly I-UNDERSTAND
    let mut v = FULL.to_vec(); v[6] = "yes";
    assert!(req_of(&v).unwrap().contains("I-UNDERSTAND"));
    let mut v = FULL.to_vec(); v[6] = "i-understand";
    assert!(req_of(&v).is_some());
    // first-or-revert, the slot deadline create + 1 and the slot guard are not optional live
    let mut v = FULL.to_vec(); v.push("--no-first-or-revert");
    assert!(req_of(&v).unwrap().contains("FIRST-OR-REVERT"));
    let mut v = FULL.to_vec(); v.extend(["--max-slot-delta", "2"]);
    assert!(req_of(&v).unwrap().contains("--max-slot-delta 1"));
    let mut v = FULL.to_vec(); v.push("--no-slot-guard");
    assert!(req_of(&v).unwrap().contains("slot guard"));
    // the same flags at their DEFAULT values are not "given" (the watchlist probe's 20 buys / 1.5 SOL are not a KESTREL budget)
    let mut v = without("--max-buys"); v.extend(["--size-sol", "0.25"]);
    assert!(req_of(&v).unwrap().contains("--max-buys"));
    // shadow and watchlist-live never reach these refusals
    let mut v = without("--kestrel-live-ack"); v[2] = "shadow";
    assert_eq!(req_of(&v), None);
    let mut v = without("--kestrel-live-ack"); v[4] = "watchlist";
    assert_eq!(req_of(&v), None);
}

fn args_of(extra: &[&str], state: &str) -> (Args, Caps) {
    let mut v: Vec<String> = FULL.iter().map(|s| s.to_string()).collect();
    v.extend(["--kestrel-state".to_string(), state.to_string()]);
    if !extra.contains(&"--kestrel-model") { v.extend(["--kestrel-model".to_string(), MODEL.to_string()]); }
    v.extend(extra.iter().map(|s| s.to_string()));
    let am = <Args as clap::CommandFactory>::command().try_get_matches_from(&v).unwrap();
    let a = <Args as clap::FromArgMatches>::from_arg_matches(&am).unwrap();
    let caps = validate_caps_max(&CapArgs { live: true, size_sol: a.size_sol, max_buys: a.max_buys, max_spend_sol: a.max_spend_sol, kill_below_sol: a.kill_below,
        max_runtime_min: a.max_runtime_min, max_open: a.max_open, buy_guard: a.buy_guard, sell_guard: a.sell_guard, hold_ms: a.hold_ms }, KESTREL_MAX_SIZE_SOL).unwrap();
    (a, caps)
}

#[test]
fn live_cfg_state_age_model_sha_and_limits() {
    let now = entry::now_bt();
    let fresh = fake_state("fresh.kst", Some(now - 10 * 60));
    let (a, caps) = args_of(&["--kestrel-size-table", "[[-1,0.25],[0,0.25],[3,0.25]]", "--kestrel-thr", "-1.0"], &fresh);
    let k = kestrel_live_cfg(&a, &caps).expect("fresh state, the frozen model, every flag");
    assert_eq!(k.lim, Limits { max_buys: 60, max_spend: 750_000_000, max_open: 2, loss_cap: 500_000_000, revert_budget: 200_000_000, stop_after_fills: 60, kill_below: 10_400_000_000 });
    assert_eq!(k.table.as_deref(), Some(&[(-1.0, 250_000_000), (0.0, 250_000_000), (3.0, 250_000_000)][..]));
    assert_eq!(k.lu, Lu::Skip);
    assert_eq!(k.exit_slots, 3);
    assert!((k.state_age_min - 10.0).abs() < 0.2, "{}", k.state_age_min);
    // older than --kestrel-state-max-age-min (30 default): REFUSED; a wider max takes it
    let old = fake_state("old.kst", Some(now - 31 * 60));
    let (a, caps) = args_of(&[], &old);
    assert!(kestrel_live_cfg(&a, &caps).unwrap_err().contains("min old"));
    let (a, caps) = args_of(&["--kestrel-state-max-age-min", "45"], &old);
    assert!(kestrel_live_cfg(&a, &caps).is_ok());
    // no age in the meta / not a state / missing: REFUSED
    let (a, caps) = args_of(&[], &fake_state("noage.kst", None));
    assert!(kestrel_live_cfg(&a, &caps).unwrap_err().contains("unknown"));
    let bad = scratch("bad.kst"); std::fs::write(&bad, b"not a snapshot at all").unwrap();
    let (a, caps) = args_of(&[], &bad);
    assert!(kestrel_live_cfg(&a, &caps).unwrap_err().contains("magic"));
    let (a, caps) = args_of(&[], &scratch("missing.kst"));
    assert!(kestrel_live_cfg(&a, &caps).is_err());
    // a changed model: REFUSED (sha256)
    let m2 = scratch("model_changed.txt");
    let mut t = std::fs::read_to_string(MODEL).unwrap(); t.push('\n');
    std::fs::write(&m2, t).unwrap();
    let (a, caps) = args_of(&["--kestrel-model", &m2], &fresh);
    assert!(kestrel_live_cfg(&a, &caps).unwrap_err().contains("sha256"));
    // flag ranges
    for (f, v) in [("--kestrel-legs-unknown", "maybe"), ("--kestrel-exit-slots", "0"), ("--kestrel-exit-slots", "41"), ("--kestrel-max-open", "4"),
        ("--kestrel-loss-cap", "0"), ("--kestrel-revert-budget", "0"), ("--kestrel-revert-budget", "6"), ("--kestrel-stop-after-fills", "0"), ("--kestrel-size-table", "[[0,1.5]]"),
        ("--kestrel-size-table", "[[1,0.25],[0,0.5]]"), ("--kestrel-size-table", "[]")] {
        let (a, caps) = args_of(&[f, v], &fresh);
        assert!(kestrel_live_cfg(&a, &caps).is_err(), "{f} {v} must be refused");
    }
}

#[test]
fn size_cap_is_one_sol_for_kestrel_only() {
    let ca = |size: f64| CapArgs { live: true, size_sol: size, max_buys: 60, max_spend_sol: 3.0, kill_below_sol: Some(1.0), max_runtime_min: Some(60.0), max_open: 2,
        buy_guard: 0.2, sell_guard: 0.5, hold_ms: 2000 };
    assert!(validate_caps(&ca(0.26)).is_err(), "the watchlist probe keeps 0.25");
    assert!(validate_caps(&ca(0.25)).is_ok());
    assert!(validate_caps_max(&ca(1.0), KESTREL_MAX_SIZE_SOL).is_ok());
    assert!(validate_caps_max(&ca(1.01), KESTREL_MAX_SIZE_SOL).is_err());
    assert_eq!(validate_caps(&ca(0.3)), validate_caps_max(&ca(0.3), MAX_SIZE_SOL));
    // the table's sizes: <= 1 SOL
    assert!(parse_table("[[-1,0.25],[0,0.5],[3,1.0]]", KESTREL_MAX_SIZE_SOL).is_ok());
    assert!(parse_table("[[-1,0.25],[3,1.01]]", KESTREL_MAX_SIZE_SOL).is_err());
}

#[test]
fn size_table_bands() {
    let t = parse_table("[[-1,0.25],[0,0.5],[3,1.0]]", 1.0).unwrap();
    assert_eq!(t, vec![(-1.0, 250_000_000), (0.0, 500_000_000), (3.0, 1_000_000_000)]);
    let sz = |s: f64| size_for(Some(&t), 50_000_000, s);
    assert_eq!(sz(-1.0), (250_000_000, Some(Band { i: 0, min: -1.0, size: 250_000_000 })));
    assert_eq!(sz(-0.0001).0, 250_000_000);
    assert_eq!(sz(0.0).0, 500_000_000, "0 is in the 0..3 band");
    assert_eq!(sz(2.9999).0, 500_000_000);
    assert_eq!(sz(3.0).0, 1_000_000_000);
    assert_eq!(sz(57.0).0, 1_000_000_000);
    assert_eq!(sz(-7.0), (250_000_000, Some(Band { i: 0, min: -1.0, size: 250_000_000 })), "below the lowest band = the lowest band");
    assert_eq!(sz(f64::NAN).0, 250_000_000);
    assert_eq!(size_for(None, 50_000_000, 9.0), (50_000_000, None), "no table = the flat --size-sol");
    assert_eq!(sz(1.0).1.unwrap().label(), "b1 >=0 0.5");
    assert_eq!(table_s(&t), "-1:0.25 0:0.5 3:1");
    // the start sheet's first-test table: 0.25 everywhere
    let t1 = parse_table("[[-1,0.25],[0,0.25],[3,0.25]]", 1.0).unwrap();
    for s in [-5.0, -1.0, 0.0, 2.0, 3.0, 40.0] { assert_eq!(size_for(Some(&t1), 50_000_000, s).0, 250_000_000); }
    // refusals: unsorted, equal, too many, bad pairs, sizes out of range, not JSON
    for bad in ["[[0,0.25],[0,0.5]]", "[[1,0.25],[0,0.5]]", "[[0,0.25],[1,0.25],[2,0.25],[3,0.25],[4,0.25],[5,0.25],[6,0.25],[7,0.25],[8,0.25]]",
        "[[0]]", "[[0,0.005]]", "[[0,\"x\"]]", "[[200,0.25]]", "{}", "nope", "[]"] {
        assert!(parse_table(bad, 1.0).is_err(), "{bad}");
    }
}

fn ix_data(tx: &arbx::tx::Tx, program: &Pk) -> Vec<u8> { tx.ixs.iter().find(|ix| tx.keys[ix.program as usize] == *program).expect("ix").data.clone() }
fn u64_at(d: &[u8], o: usize) -> u64 { u64::from_le_bytes(d[o..o + 8].try_into().unwrap()) }

/// the guard of a pick at ITS size: pump's exact-in at the 225-bps create-slot fee (195 protocol + 30 creator), each fee rounded
/// up, computed by hand here; then the signed buy (lib build, fast build, template at that size) carries spend = the size and
/// min_tokens_out = the guard's, byte for byte
#[test]
fn per_pick_guard_at_225bps_in_the_signed_bytes() {
    let dev = vec![(true, 1_000_000_000u64, 0u64, arbx::kestrel::live::PROTO_FEE_CREATOR_BPS)]; // a 1 SOL creator dev buy in the create tx
    let bundle = vec![(true, 400_000_000u64, 0u64)]; // one bundled wallet's 0.4 SOL buy in the window
    let t = parse_table("[[-1,0.25],[0,0.5],[3,1.0]]", 1.0).unwrap();
    // by hand: the curve after the legs, then our exact-in
    let fee_x = |x: u128, fb: u128, cb: u128| x + (x * fb).div_ceil(10_000) + (x * cb).div_ceil(10_000);
    let budget = |a: u64, fb: u128| { let mut x = a as u128 * 10_000 / (10_000 + fb + 30) + 2; while x > 0 && fee_x(x, fb, 30) > a as u128 { x -= 1; } x };
    let leg = |vq: u128, vt: u128, a: u64, fb: u128| { let x = budget(a, fb); let t = vt - (vq * vt).div_ceil(vq + x - 1); (vq + x, vt - t, t) };
    let (vq0, vt0) = (snipe::CURVE_VQ0 as u128, snipe::CURVE_VT0 as u128);
    let (q1, t1, _) = leg(vq0, vt0, 1_000_000_000, 95);
    let (q2, t2, _) = leg(q1, t1, 400_000_000, 195);
    let key = SigningKey::from_bytes(&[21u8; 32]);
    let user = key.verifying_key().to_bytes();
    let stop = Arc::new(AtomicBool::new(false));
    let fx = fastbuild::FastCtx::new(&key, user, None);
    let l = snipe_build::launch_from_target([0x71u8; 32], [0x72u8; 32]);
    let mut prev_mo = 0u64;
    for (score, want) in [(-0.5, 250_000_000u64), (1.2, 500_000_000), (4.0, 1_000_000_000)] {
        let (size, band) = size_for(Some(&t), 50_000_000, score);
        assert_eq!(size, want);
        let (vq, exp, mo) = guard(Some(&dev), 0, &bundle, 225, size, 0.01).unwrap();
        let (_, _, tk) = leg(q2, t2, size, 195);
        assert_eq!(vq as u128, q2, "the curve after the create's leg (1.25%) and the bundle leg (2.25%)");
        assert_eq!(exp as u128, tk, "expected tokens at the 2.25% create-slot fee, size {size}");
        assert_eq!(mo, ((exp as f64) * 0.99).floor() as u64);
        // the 1.25% price would promise ~1% more tokens: the 2.25% guard is the looser one by about the fee gap
        let (_, _, exp125) = leg(q2, t2, size, 95);
        assert!(exp125 > tk && (exp125 - tk) as f64 / (tk as f64) > 0.009 && (exp125 - tk) as f64 / (tk as f64) < 0.011, "{exp125} vs {tk}");
        assert!(mo > prev_mo, "a bigger band buys more tokens");
        prev_mo = mo;
        // the signed bytes: spend = the pick's size, min_out = the guard's (lib build, fast build, template compiled at the size)
        let cfgb = BuyCfg { user, spend: size, min_out: mo, cu_limit: 100_000, cu_price: 5_000_000, guard: Some((GUARD_DEFAULT, 9_000_001)) };
        let ln = LaneCopy { pi: 0, tip: Some(([0x44u8; 32], 2_000_000)), prio: 2_000_000 };
        let n = ([0x55u8; 32], [0x66u8; 32]);
        let lib = build_lane_copies(&key, &cfgb, &l, n, std::slice::from_ref(&ln)).unwrap().remove(0);
        let k = fx.keys(&l);
        let fast = fx.lane_copy(&cfgb, &k, n, &ln).unwrap();
        let tp = fx.template(size, 100_000, Some(2_000_000), 2_000_000, Some(GUARD_DEFAULT)).unwrap();
        let mut buf = Vec::new();
        let tpl = fx.lane_copy_tpl(&tp, &k, n, &ln, mo, Some(9_000_001), &mut buf).unwrap();
        for (name, cp) in [("lib", &lib), ("fast", &fast), ("template", &tpl)] {
            let (p, _) = parse_wire(&cp.raw).unwrap();
            let d = ix_data(&p, &snipe::PUMP);
            assert_eq!(u64_at(&d, 8), size, "{name}: spend = the band's size ({:?})", band);
            assert_eq!(u64_at(&d, 16), mo, "{name}: min_tokens_out = the 2.25% guard");
        }
        assert_eq!(fast.raw[65..], tpl.raw[65..], "template at the band's size == the fast full build");
        // a template compiled for ANOTHER size must not be used: its spend is baked in
        let other = fx.template(50_000_000, 100_000, Some(2_000_000), 2_000_000, Some(GUARD_DEFAULT)).unwrap();
        let wrong = fx.lane_copy_tpl(&other, &k, n, &ln, mo, Some(9_000_001), &mut buf).unwrap();
        let (p, _) = parse_wire(&wrong.raw).unwrap();
        assert_ne!(u64_at(&ix_data(&p, &snipe::PUMP), 8), size);
    }
    // an unreadable create (buy mode): the dev buy as one creator leg = the readable-create price of the same leg
    let a = guard(None, 1_000_000_000, &bundle, 225, 250_000_000, 0.01).unwrap();
    let b = guard(Some(&dev), 0, &bundle, 225, 250_000_000, 0.01).unwrap();
    assert_eq!(a, b);
    // a leg that would fail: no guard
    assert!(guard(Some(&[(false, snipe::CURVE_VT0 + 1, 0, 95)]), 0, &[], 225, 250_000_000, 0.01).is_none());
    // the lib's kestrel_guard is what the shadow records: the same numbers at the same size
    assert_eq!(guard(Some(&dev), 0, &bundle, 225, 250_000_000, 0.01), arbx::kestrel::live::kestrel_guard(&dev, &bundle, 225, 250_000_000, 0.01));
    stop.store(true, Ordering::Relaxed);
}

#[test]
fn legs_modes() {
    // known legs: every mode buys, exact
    for lu in [Lu::Skip, Lu::Wait, Lu::Buy] { assert_eq!(legs_decide(lu, true, true), Ok(true)); }
    // unknown: skip and wait never buy; buy buys priced on what is readable (not exact), or skips when nothing prices
    assert_eq!(legs_decide(Lu::Skip, false, true), Err("legs_unknown"));
    assert_eq!(legs_decide(Lu::Wait, false, true), Err("legs_unknown"));
    assert_eq!(legs_decide(Lu::Buy, false, true), Ok(false));
    assert_eq!(legs_decide(Lu::Buy, false, false), Err("legs_unpriceable"));
    assert_eq!(legs_decide(Lu::Skip, false, false), Err("legs_unknown"));
    // the window: wait = one more --bundle-wait-us; skip / buy = the shadow's window
    assert_eq!(extra_wait_us(Lu::Wait, 2000), 2000);
    assert_eq!(extra_wait_us(Lu::Skip, 2000), 0);
    assert_eq!(extra_wait_us(Lu::Buy, 2000), 0);
    assert_eq!(Lu::parse("skip"), Ok(Lu::Skip));
    assert_eq!(Lu::parse("wait"), Ok(Lu::Wait));
    assert_eq!(Lu::parse("buy"), Ok(Lu::Buy));
    assert!(Lu::parse("Skip").is_err());
}

fn caps() -> Caps { Caps { size: 250_000_000, max_buys: 60, max_spend: 750_000_000, kill_below: Some(10_000_000_000), max_runtime_s: Some(3600), max_open: 1, buy_guard: 0.2, sell_guard: 0.5, hold_ms: 2000 } }
fn lim() -> Limits { Limits { max_buys: 60, max_spend: 750_000_000, max_open: 2, loss_cap: 500_000_000, revert_budget: 200_000_000, stop_after_fills: 60, kill_below: 10_000_000_000 } }

#[test]
fn budgets_and_every_auto_stop() {
    let (c, lm) = (caps(), lim());
    let w = 270_000_000u64; // one 0.25 pick's worst case
    let bal = Some(12_000_000_000u64);
    let l0 = Ledger::default();
    let b0 = Book::default();
    assert_eq!(gate(&c, &lm, &l0, &b0, w, bal, 10, false), Gate::Go);
    assert_eq!(gate(&c, &lm, &l0, &b0, w, bal, 10, true), Gate::Skip("stopping"));
    assert_eq!(gate(&c, &lm, &l0, &b0, w, bal, 3600, false), Gate::Stop("max_runtime"));
    // --max-buys
    assert_eq!(gate(&c, &lm, &Ledger { buys_fired: 59, ..l0.clone() }, &b0, w, bal, 10, false), Gate::Go);
    assert_eq!(gate(&c, &lm, &Ledger { buys_fired: 60, ..l0.clone() }, &b0, w, bal, 10, false), Gate::Stop("max_buys"));
    // --max-spend = the worst-case OPEN exposure (+ this pick): realized losses do not count here (the loss cap does)
    let open2 = Ledger { open: 1, open_worst: 480_000_000, buys_fired: 2, realized: -300_000_000 };
    assert_eq!(gate(&c, &lm, &open2, &b0, w, bal, 10, false), Gate::Go, "0.48 open + 0.27 = 0.75 <= 0.75; a 0.3 realized loss does not count here");
    assert_eq!(gate(&c, &lm, &Ledger { open_worst: 480_000_001, ..open2.clone() }, &b0, w, bal, 10, false), Gate::Skip("max_spend_open"));
    let open3 = Ledger { open: 2, open_worst: 2 * w, buys_fired: 2, realized: 0 };
    assert_eq!(gate(&c, &lm, &open3, &b0, w, bal, 10, false), Gate::Skip("max_spend_open"));
    assert_eq!(gate(&c, &lm, &Ledger::default(), &b0, 800_000_000, bal, 10, false), Gate::Skip("max_spend_pick"));
    // max open (2)
    let lm_big = Limits { max_spend: 5_000_000_000, ..lm.clone() };
    assert_eq!(gate(&c, &lm_big, &Ledger { open: 2, open_worst: 2 * w, ..l0.clone() }, &b0, w, bal, 10, false), Gate::Skip("max_open"));
    assert_eq!(gate(&c, &lm_big, &Ledger { open: 1, open_worst: w, ..l0.clone() }, &b0, w, bal, 10, false), Gate::Go);
    // kill-below
    assert_eq!(gate(&c, &lm, &l0, &b0, w, Some(9_999_999_999), 10, false), Gate::Stop("kill_below"));
    assert_eq!(gate(&c, &lm, &l0, &b0, w, Some(10_100_000_000), 10, false), Gate::Skip("would_cross_kill_below"));
    assert_eq!(gate(&c, &lm, &l0, &b0, w, None, 10, false), Gate::Skip("balance_unknown"));
    // the realized loss cap (0.5)
    assert_eq!(auto_stop(&lm, -499_999_999, &b0), None);
    assert_eq!(auto_stop(&lm, -500_000_000, &b0), Some("loss_cap"));
    assert_eq!(gate(&c, &lm, &Ledger { realized: -500_000_000, ..l0.clone() }, &b0, w, bal, 10, false), Gate::Stop("loss_cap"));
    // the revert-fee budget (0.2): reverts' fees from their P&L
    let mut b = Book::default();
    for _ in 0..99 { b.closed("flat", Outcome::Reverted, -2_000_000, false); }
    assert_eq!(b.all.revert_fees, 198_000_000);
    assert_eq!(auto_stop(&lm, 10_000_000, &b), None);
    b.closed("flat", Outcome::Reverted, -2_000_000, false);
    assert_eq!(auto_stop(&lm, 10_000_000, &b), Some("revert_budget"));
    assert_eq!(gate(&c, &lm, &l0, &b, w, bal, 10, false), Gate::Stop("revert_budget"));
    // realized P&L <= 0 after 60 fills
    let mut b = Book::default();
    for i in 0..59 { b.closed("b0 >=-1 0.25", Outcome::Filled, if i % 2 == 0 { 5_000_000 } else { -6_000_000 }, true); }
    assert_eq!(auto_stop(&lm, -29_000_000, &b), None, "59 fills: not yet");
    b.closed("b0 >=-1 0.25", Outcome::Filled, 1_000_000, true);
    assert_eq!(b.all.fills, 60);
    assert_eq!(auto_stop(&lm, -28_000_000, &b), Some("no_profit_after_fills"));
    assert_eq!(auto_stop(&lm, 0, &b), Some("no_profit_after_fills"), "exactly 0 stops too");
    assert_eq!(auto_stop(&lm, 1, &b), None, "positive after 60 fills: keep going");
    // the book: tries / outcomes / by band
    let mut b = Book::default();
    b.tried("b0"); b.tried("b1"); b.tried("b1");
    b.closed("b0", Outcome::Filled, 30_000_000, true);
    b.closed("b1", Outcome::NotLanded, 0, false);
    b.closed("b1", Outcome::Filled, -10_000_000, false);
    b.skipped("legs_unknown"); b.skipped("legs_unknown"); b.skipped("max_open");
    assert_eq!(b.all, Tally { tries: 3, fills: 2, reverts: 0, not_landed: 1, pnl: 20_000_000, revert_fees: 0, unsold: 1 });
    assert_eq!(b.band["b1"].tries, 2);
    assert_eq!(b.band["b1"].pnl, -10_000_000);
    assert_eq!(b.skips["legs_unknown"], 2);
    assert_eq!(b.json()["all"]["fills"], 2);
}

#[test]
fn one_buy_per_mint() {
    let mut o = OncePerMint::default();
    let (m1, m2) = ([1u8; 32], [2u8; 32]);
    assert!(!o.taken(&m1));
    assert!(o.take(m1));
    assert!(o.taken(&m1));
    assert!(!o.take(m1), "a second buy of the same mint is refused");
    assert!(o.take(m2));
    // nothing sent (a skip after the gate): the mint is given back
    o.give_back(&m2);
    assert!(!o.taken(&m2));
    assert!(o.take(m2));
    assert_eq!(o.len(), 2);
}

#[test]
fn exit_timing() {
    // land in slot 100, exit 3: the sell is decided at the first sight of slot 103
    assert!(!exit_due(100, 3, 100));
    assert!(!exit_due(100, 3, 102));
    assert!(exit_due(100, 3, 103));
    assert!(exit_due(100, 3, 110));
    assert!(exit_due(100, 1, 101));
    assert_eq!(exit_fallback_ms(3), 2400);
}

#[test]
fn dns_failing_lane_is_dropped() {
    assert_eq!(url_host("https://fra.bolt.example.com/api/v1?x=1").as_deref(), Some("fra.bolt.example.com"));
    assert_eq!(url_host("http://user:pw@10.0.0.1:8899").as_deref(), Some("10.0.0.1"));
    assert_eq!(url_host("fra.example.net:11000").as_deref(), Some("fra.example.net"));
    assert_eq!(url_host("https://[2001:db8::1]:443/x").as_deref(), Some("2001:db8::1"));
    assert_eq!(url_host(""), None);
    // the real resolver: an IP literal resolves, a .invalid name never does (RFC 6761)
    assert!(resolves("127.0.0.1"));
    assert!(!resolves("bolt-lane.invalid"));
    let mut spec = parse_lanes(LANES_DEFAULT).unwrap();
    let hosts: HashMap<String, Option<String>> = [("bolt", Some("bolt-lane.invalid")), ("nozomi", Some("127.0.0.1")), ("helius-swqos", Some("127.0.0.1")),
        ("staked-rpc", Some("127.0.0.1")), ("jito-bundle", Some("127.0.0.1")), ("astralane", None)].into_iter().map(|(a, b)| (a.to_string(), b.map(String::from))).collect();
    let bad = drop_unresolved(&mut spec, &hosts, resolves).unwrap();
    assert_eq!(bad, vec![("bolt".to_string(), "bolt-lane.invalid".to_string())]);
    assert!(spec.values().flatten().all(|l| l.path != "bolt"), "bolt left out of every class");
    assert_eq!(spec["default"].iter().map(|l| l.path.as_str()).collect::<Vec<_>>(), vec!["nozomi", "helius-swqos", "staked-rpc"]);
    assert!(spec.contains_key("fd"), "an unknown host (astralane: no URL known) is kept");
    // a class whose every lane fails is removed (its leaders use default); default emptied = an error
    let mut s2 = parse_lanes("harmonic=bolt;default=nozomi").unwrap();
    let bad = drop_unresolved(&mut s2, &hosts, resolves).unwrap();
    assert_eq!(bad.len(), 1);
    assert!(!s2.contains_key("harmonic") && s2.contains_key("default"));
    let mut s3 = parse_lanes("default=bolt").unwrap();
    assert!(drop_unresolved(&mut s3, &hosts, resolves).is_err());
    // nothing failing: untouched
    let mut s4 = parse_lanes(LANES_DEFAULT).unwrap();
    let before = s4.clone();
    assert!(drop_unresolved(&mut s4, &hosts, |_| true).unwrap().is_empty());
    assert_eq!(s4, before);
}

#[test]
fn state_meta_peek() {
    let p = fake_state("peek.kst", Some(1_766_000_000));
    let m = peek_state_meta(&p).unwrap();
    assert_eq!(m["last_launch_bt"], 1_766_000_000);
    assert_eq!(state_age_min(&m, 1_766_000_000 + 600), Some(10.0));
    assert_eq!(state_age_refusal(true, Some(29.9), 30.0), None);
    assert!(state_age_refusal(true, Some(30.1), 30.0).is_some());
    assert!(state_age_refusal(true, None, 30.0).is_some());
    assert_eq!(state_age_refusal(false, Some(600.0), 30.0), None, "shadow takes any age");
}
