//! dip67 GRAD-DUMP in the engine: the keys, the HOLD, the refusals, the modes, a log trigger and its paper, a live fire (the signed
//! copies' bytes), the fill, the reserve guard and the timer exit, the budgets back to log, and the golden: no "gd" key (or "off") =
//! dip65's records byte for byte; "gd": "log" changes no other record
use super::*;
use super::super::dip65_tests::{ctl_file, golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use arbx::dip::TradeEvent;
use std::collections::HashMap;

const USER: Pk = [0x5Au8; 32];
const S: u64 = 1_000_000_000;
const MINT: Pk = [0x71u8; 32];
/// the mint's canonical pool (the curve's completion follows it; the CreatePool event names it)
fn pool() -> Pk { gd::canonical_pool(&MINT) }
const COIN_CREATOR: Pk = [0x73u8; 32];
const VQ: u64 = 17_558_203_519;

struct Ctx { p: PsLive, orx: crossbeam_channel::Receiver<Out>, recs: Vec<serde_json::Value>, lines: Vec<String> }
impl Ctx {
    fn new(extra: &[&str]) -> Ctx {
        let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
            "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
        a.extend(extra.iter().map(|s| s.to_string()));
        let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
        let (p, _atx, orx) = PsLive::for_test(cfg, USER);
        let mut c = Ctx { p, orx, recs: Vec::new(), lines: Vec::new() };
        c.drain();
        c
    }
    fn drain(&mut self) { for o in self.orx.try_iter() { match o { Out::Rec(v) => self.recs.push(v), Out::Line(l) => self.lines.push(l) } } let _ = self.p.take_cmds(); }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    fn apply(&mut self, j: &str) { let cur = self.p.gd67.k.clone(); self.p.gd67_apply(gd67::ctl_parse(j.as_bytes(), &cur), "test"); self.drain(); }
    /// one executed pump tx with these curve trades
    fn curve(&mut self, slot: u64, idx: u64, trades: Vec<TradeEvent>) {
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x67;
        let t = arbx::tx::Tx { sig, keys: vec![[0x99; 32], [0u8; 32]], num_signers: 1, ..Default::default() };
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates: vec![], mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true), tx: t, poh: None,
            raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        self.p.on_arrival(&a, slot);
        self.p.on_exec(&a, &x, slot, |_m: &Pk| None, &|_| false, None);
        self.drain();
    }
    fn gd(&mut self, x: arbx::feeds::grpc::GdTx, slot_now: u64) { self.p.gd67.test_slot = Some(slot_now); self.p.gd67_tx(x, slot_now); self.drain(); }
    fn tick(&mut self, slot: u64) { self.p.gd67.test_slot = Some(slot); self.p.gd67_tick(slot); self.drain(); }
}

fn sig_of(slot: u64, idx: u64, k: u8) -> [u8; 64] { let mut s = [k; 64]; s[..8].copy_from_slice(&slot.to_be_bytes()); s[8..16].copy_from_slice(&idx.to_be_bytes()); s }
fn tx(slot: u64, idx: u64, signer: Pk, ok: bool, evs: Vec<Vec<u8>>, sig: [u8; 64]) -> arbx::feeds::grpc::GdTx {
    arbx::feeds::grpc::GdTx { slot, idx, t: slot * 1_000_000 + idx, sig, signer, ok, err: None, err_ix: None, fee: 5_000, evs, pump: false, keys: vec![] }
}
fn ev_raw(e: &gd::PoolEv) -> Vec<u8> {
    let mut d = vec![0u8; 400];
    let mut put = |o: usize, v: u64| d[o..o + 8].copy_from_slice(&v.to_le_bytes());
    put(8, e.base); put(16, e.limit); put(24, e.user_base); put(40, e.pool_base); put(48, e.pool_quote); put(56, e.quote); put(64, e.lp_bps); put(72, e.lp_fee);
    put(80, e.proto_bps); put(88, e.proto_fee); put(96, e.quote_lp); put(104, e.user_quote); put(336, e.cr_bps); put(344, e.cr_fee);
    d[112..144].copy_from_slice(&e.pool); d[144..176].copy_from_slice(&e.user); d[304..336].copy_from_slice(&e.coin_creator);
    let mut v = if e.buy { gd::EV_BUY.to_vec() } else { gd::EV_SELL.to_vec() };
    v.extend(d);
    v
}
fn create_raw() -> Vec<u8> {
    let mut d = vec![0u8; 336];
    d[10..42].copy_from_slice(&gd::pool_authority(&MINT)); d[42..74].copy_from_slice(&MINT); d[74..106].copy_from_slice(&*gd::WSOL);
    d[108..116].copy_from_slice(&206_000_000_000_000u64.to_le_bytes()); d[116..124].copy_from_slice(&85_000_000_000u64.to_le_bytes());
    d[165..197].copy_from_slice(&pool()); d[293..325].copy_from_slice(&COIN_CREATOR);
    let mut v = gd::EV_CREATE_POOL.to_vec(); v.extend(d); v
}
/// the pool's constant product (Q + V) x B with the 125 bps fees of a fresh graduate, as the program computes them
struct Sim { b: u64, q: u64 }
impl Sim {
    fn st(&self) -> gd::PoolSt { gd::PoolSt { base: self.b, quote: self.q, vq: VQ, lp: 2, proto: 93, cr: 30 } }
    fn sell(&mut self, user: Pk, b: u64) -> gd::PoolEv {
        let q = ((self.q as u128 + VQ as u128) * b as u128 / (self.b as u128 + b as u128)) as u64;
        let f = |bps: u64| (q * bps).div_ceil(10_000);
        let e = gd::PoolEv { buy: false, pool: pool(), user, base: b, limit: 0, user_base: b, pool_base: self.b, pool_quote: self.q, quote: q, lp_bps: 2, lp_fee: f(2), proto_bps: 93, proto_fee: f(93),
            quote_lp: q - f(2), user_quote: q - f(2) - f(93) - f(30), proto_recipient: [0; 32], coin_creator: COIN_CREATOR, cr_bps: 30, cr_fee: f(30) };
        self.b += b; self.q -= e.quote_lp;
        e
    }
    fn buy(&mut self, user: Pk, x: u64) -> gd::PoolEv {
        let out = self.st().buy_out(x).unwrap();
        let eff = x * 10_000 / 10_125;
        let lp = (eff * 2).div_ceil(10_000);
        let e = gd::PoolEv { buy: true, pool: pool(), user, base: out, limit: x, user_base: 0, pool_base: self.b, pool_quote: self.q, quote: x, lp_bps: 2, lp_fee: lp, proto_bps: 93,
            proto_fee: (eff * 93).div_ceil(10_000), quote_lp: eff + lp, user_quote: eff, proto_recipient: [0; 32], coin_creator: COIN_CREATOR, cr_bps: 30, cr_fee: (eff * 30).div_ceil(10_000) };
        self.b -= out; self.q += e.quote_lp;
        e
    }
}
fn ddm() -> Pk { arbx::tx::pk(gd::FLEET[0]) }
fn wdk() -> Pk { arbx::tx::pk(gd::FLEET[1]) }
fn curve_buy(user: Pk, tok: u64, vsol: u64, vtok: u64) -> TradeEvent { TradeEvent { mint: MINT, sol: S, tok, buy: true, user, vsol, vtok, fbps: 95, cbps: 30 } }

/// the graduation up to his sell: a DdM curve bag, the completing buy, the migration, the pool's first trade (a buy); -> the pool
fn graduate(c: &mut Ctx, slot: u64) -> Sim {
    c.curve(slot, 10, vec![curve_buy(ddm(), 9_000_000_000_000, 90 * S, 357_000_000_000_000)]);
    c.curve(slot + 20, 11, vec![curve_buy([0x44; 32], 70_000_000_000_000, 115 * S, 279_000_000_000_000)]);
    let mut x = tx(slot + 30, 200, [0x55; 32], true, vec![create_raw()], sig_of(slot + 30, 200, 1));
    x.pump = true;
    x.keys = vec![pda::ata(&pool(), &MINT, &pda::TOKEN_2022)];
    c.gd(x, slot + 30);
    let mut sim = Sim { b: 206_000_000_000_000, q: 85_000_000_000 };
    let e = sim.buy([0x46; 32], 200_000_000);
    c.gd(tx(slot + 31, 20, [0x46; 32], true, vec![ev_raw(&e)], sig_of(slot + 31, 20, 2)), slot + 31);
    sim
}

#[test]
fn dip67_ctl_parse() {
    let d = gd67::Keys::default();
    let c = gd67::ctl_parse(br#"{"toolmark": "log"}"#, &d).unwrap();
    assert!(!c.any && c.mode == Kv::Absent && c.errs.is_empty() && c.keys == d);
    let c = gd67::ctl_parse(br#"{"gd": "live", "gd_size": 0.5, "gd_exit_slots": 50, "gd_cap": 1.03, "gd_max_ds": 4, "gd_min_sell": 1.5, "gd_late_slots": 2, "gd_max_open": 3,
        "gd_lanes": [{"lane": "speedlanding-ps", "cu_price": 200000}, {"lane": "staked-rpc", "cu_price": 500, "tip": 0}], "gd_max_fills": 7, "gd_fee_cap": 0.02, "gd_loss_cap": 0.1,
        "gd_wallets": ["sssssDdMNAWKingjpEojkTNdVuZrBe7FsJLaGtexe7d"]}"#, &d).unwrap();
    assert!(c.any && c.errs.is_empty(), "{:?}", c.errs);
    assert_eq!(c.mode, Kv::Val(Mode::Live));
    assert_eq!((c.keys.size, c.keys.exit_slots, c.keys.cap, c.keys.max_ds, c.keys.min_sell, c.keys.late, c.keys.max_open), (500_000_000, 50, 1.03, 4, 1_500_000_000, 2, 3));
    assert_eq!(c.keys.lanes[1], gd67::Lane { lane: "staked-rpc".into(), tip: Some(0), cu_price: 500 });
    assert_eq!((c.keys.max_fills, c.keys.fee_cap, c.keys.loss_cap, c.keys.wallets.len()), (7, 20_000_000, 100_000_000, 1));
    // refusals keep the CURRENT value; a misspelled gd_* key is refused aloud
    let cur = c.keys.clone();
    let c = gd67::ctl_parse(br#"{"gd": "on", "gd_size": 2.0, "gd_lanes": [], "gd_cap": 3, "gd_sizee": 1, "gd_exit_slots": 60}"#, &cur).unwrap();
    assert_eq!(c.mode, Kv::Bad);
    assert_eq!((c.keys.size, c.keys.lanes.len(), c.keys.cap, c.keys.exit_slots), (500_000_000, 2, 1.03, 60));
    let keys: Vec<&str> = c.errs.iter().map(|e| e.0.as_str()).collect();
    assert_eq!(keys, ["gd", "gd_size", "gd_cap", "gd_lanes", "gd_sizee"], "{:?}", c.errs);
    // an absent key goes back to its default
    let c = gd67::ctl_parse(br#"{"gd": "log"}"#, &cur).unwrap();
    assert_eq!(c.keys, gd67::Keys::default());
}

/// NO "gd" KEY (or "off"): nothing of GD (no core, no feed, no record, no line, no run_end part)
#[test]
fn dip67_absent_is_off() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let ctl = ctl_file("gd_absent", r#"{"pause_now": "off"}"#);
    let mut c = Ctx::new(&["--presend-live-wh-loss", "2:0.207", "--presend-live-ledger-control", &ctl]);
    c.curve(1_000, 5, vec![curve_buy(ddm(), 9_000_000_000_000, 90 * S, 357_000_000_000_000)]);
    c.tick(1_001);
    assert!(!c.p.gd67.used && c.p.gd67.core.is_none() && c.p.gd67.feed.is_none() && c.p.gd67.rx.is_none());
    assert!(c.recs.iter().all(|r| !r["ev"].as_str().unwrap_or("").starts_with("gd_") && r.get("dip67").is_none()), "{:?}", c.recs);
    assert!(!c.lines.iter().any(|l| l.contains("GD ") || l.contains("dip67")), "{:?}", c.lines);
    assert!(c.p.gd67_finish().is_none());
    c.apply(r#"{"gd": "off", "pause_now": "off"}"#);
    c.tick(1_002);
    assert!(c.p.gd67.core.is_none() && c.p.gd67.feed.is_none() && c.p.gd67_finish().is_none());
    assert!(c.recs.iter().all(|r| !r["ev"].as_str().unwrap_or("").starts_with("gd_") && r.get("dip67").is_none()), "{:?}", c.recs);
    let _ = std::fs::remove_file(&ctl);
}

/// THE HOLD through the control FILE (the first read), a bad value does not release it, "log" releases it, "live" goes live; off
/// stops the feed and drops the core; no yellowstone-tx feed = said aloud
#[test]
fn dip67_held_refused_and_modes() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let ctl = ctl_file("gd_held", r#"{"gd": "live"}"#);
    let mut c = Ctx::new(&["--presend-live-wh-loss", "2:0.207", "--presend-live-ledger-control", &ctl]);
    assert_eq!((c.p.gd67.mode, c.p.gd67.held), (Mode::Log, true));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "gd" && r["err"] == "held" && r["dip67"] == true));
    assert!(c.lines.iter().any(|l| l.contains("\"gd\" is HELD (present at the first read)")), "{:?}", c.lines);
    assert!(c.lines.iter().any(|l| l.contains("dip67: gd \"off\" -> \"log\"") && l.contains("[live HELD]")), "{:?}", c.lines);
    assert!(c.p.gd67.core.is_some() && c.p.gd67.feed.is_some());
    assert!(c.ev("gd_feed").iter().any(|r| r["ok"] == false), "no yellowstone-tx feed in a test: said so");
    c.apply(r#"{"gd": "live"}"#);
    assert_eq!((c.p.gd67.mode, c.p.gd67.held), (Mode::Log, true));
    c.apply(r#"{"gd": "go"}"#);
    assert_eq!((c.p.gd67.mode, c.p.gd67.held), (Mode::Log, true));
    assert!(c.lines.iter().any(|l| l.contains("dip67: \"gd\" REFUSED")));
    c.apply(r#"{"gd": "log"}"#);
    assert_eq!((c.p.gd67.mode, c.p.gd67.held), (Mode::Log, false));
    c.apply(r#"{"gd": "live", "gd_size": 0.2}"#);
    assert_eq!((c.p.gd67.mode, c.p.gd67.k.size), (Mode::Live, 200_000_000));
    assert!(c.lines.iter().any(|l| l.contains("gd \"log\" -> \"live\"") && l.contains("LIVE: buy 0.200 SOL")), "{:?}", c.lines);
    c.tick(5_000);
    assert_eq!(c.ev("gd_status").len(), 1);
    assert!(c.lines.iter().any(|l| l.starts_with("  GD status: LIVE")), "{:?}", c.lines);
    c.apply("{}");
    assert!(c.p.gd67.mode == Mode::Off && c.p.gd67.core.is_none() && c.p.gd67.feed.is_none());
    assert!(c.p.gd67_finish().is_some(), "used: run_end has its part");
    let _ = std::fs::remove_file(&ctl);
}

/// LOG: the bag, the migration, his sell -> the trigger (would fire, nothing sent), the paper after +400 slots, GD-P's arm
#[test]
fn dip67_log_trigger_and_paper() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&[]);
    c.p.gd67.ctl = Some(("test".into(), None, Instant::now()));
    c.apply(r#"{"gd": "log"}"#);
    let mut sim = graduate(&mut c, 2_000);
    assert_eq!(c.ev("gd_arm").len(), 1);
    assert_eq!(c.ev("gd_grad").len(), 1);
    let e = sim.sell(ddm(), 9_000_000_000_000);
    c.gd(tx(2_032, 60, ddm(), true, vec![ev_raw(&e)], sig_of(2_032, 60, 3)), 2_032);
    let t = c.ev("gd_trigger");
    assert_eq!(t.len(), 1, "{:?}", c.recs);
    assert_eq!((t[0]["mode"].as_str(), t[0]["pass"].as_bool(), t[0]["would_fire"].as_bool(), t[0]["fired"].as_bool(), t[0]["ds"].as_u64()), (Some("log"), Some(true), Some(true), Some(false), Some(1)));
    assert!(c.ev("gd_paper").is_empty());
    for s in (2_033..2_450).step_by(7) { let b = sim.buy([0x47; 32], 50_000_000); c.gd(tx(s, 5, [0x47; 32], true, vec![ev_raw(&b)], sig_of(s, 5, 4)), s); c.tick(s); }
    let p = c.ev("gd_paper");
    assert_eq!(p.len(), 1);
    let rows = p[0]["rows"].as_array().unwrap();
    assert_eq!(rows.iter().map(|r| r["row"].as_str().unwrap()).collect::<Vec<_>>(), ["pre", "s30", "s110", "n0", "n100", "n250"]);
    assert!(rows[3]["pnl1"]["x400"].as_f64().unwrap() > 0.0, "the others kept buying: the paper is up {}", rows[3]);
    c.p.gd67.last_status = None;
    c.tick(3_000);
    assert!(c.lines.iter().any(|l| l.contains("GD status: LOG") && l.contains("triggers 1 pass 1")), "{:?}", c.lines.iter().filter(|l| l.contains("GD status")).collect::<Vec<_>>());
    assert!(c.p.gd67.pend.is_empty() && c.p.gd67.pos.is_empty(), "log: nothing sent");
}

async fn test_paths() -> Arc<send::Paths> {
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![toml_of("name = \"helius-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n"),
        toml_of("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\n")];
    send::Paths::new(&pcs, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap().0
}

fn live_ctx(extra_keys: &str) -> (Ctx, tokio::runtime::Runtime) {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let paths = rt.block_on(test_paths());
    let _ = SLOT_GUARD.set((GuardEnc { disc: 15, op: 4, acct: true }, 2));
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([0x5B; 32], Instant::now(), 1_000));
    let mut c = Ctx::new(&[]);
    c.p.gd67.ctl = Some(("test".into(), None, Instant::now()));
    c.p.gd67.test_sent = Some(Vec::new());
    c.p.gd67.test_paths = Some(paths);
    c.apply(&format!(r#"{{"gd": "log"{extra_keys}}}"#));
    c.apply(&format!(r#"{{"gd": "live", "gd_lanes": [{{"lane": "helius-ps", "cu_price": 100000}}, {{"lane": "staked-rpc", "cu_price": 1000}}]{extra_keys}}}"#));
    assert_eq!(c.p.gd67.mode, Mode::Live);
    (c, rt)
}

/// LIVE: his sell -> two signed copies (bytes checked), one fills, the other's create fails (ata_exists); the reserve guard sells
/// at once; the sell lands -> the position's net; a second graduation exits on the timer; a late trigger is not sent
#[test]
fn dip67_live_fire_fill_guard_timer() {
    // dip79: this test sets and clears the process-wide blockhash cache (live_ctx): one at a time with the sender tests, which read it
    // (it cleared the cache under a running dip63_pf1_sender_base_profile_position_and_lean_interlock: that test's 0 tries in a full run)
    let _bh = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut c, rt) = live_ctx("");
    let _g = rt.enter();
    let mut sim = graduate(&mut c, 3_000);
    let e = sim.sell(ddm(), 9_000_000_000_000);
    let post = sim.st();
    c.gd(tx(3_032, 60, ddm(), true, vec![ev_raw(&e)], sig_of(3_032, 60, 3)), 3_032);
    let t = c.ev("gd_trigger");
    assert_eq!(t.len(), 1);
    assert_eq!((t[0]["fired"].as_bool(), t[0]["deadline"].as_u64(), t[0]["copies"].as_array().map(|a| a.len())), (Some(true), Some(3_033), Some(2)), "{}", t[0]);
    let sent = c.p.gd67.test_sent.clone().unwrap();
    assert_eq!(sent.len(), 2);
    // the bytes: copy 0 on helius-ps with its tip first, copy 1 on staked-rpc without a tip; the guard, the create, the buy's numbers
    // the engine's post-sell state: his sell event's vaults with V read back from it (the sim's V to the rounding of that read)
    let tp = &t[0]["post"];
    let est = gd::PoolSt { base: tp["base"].as_u64().unwrap(), quote: tp["quote"].as_u64().unwrap(), vq: tp["vq"].as_u64().unwrap(), lp: 2, proto: 93, cr: 30 };
    assert!((est.vq as f64 / post.vq as f64 - 1.0).abs() < 1e-6 && est.base == post.base && est.quote == post.quote, "{est:?} vs {post:?}");
    let want_min = gd::min_out_at_cap(&est, 100_000_000, 1.05).unwrap();
    for (i, (lane, raw)) in sent.iter().enumerate() {
        let (wire, _) = arbx::tx::parse_wire(raw).unwrap();
        let prog = |ix: &arbx::tx::Ix| b58(&wire.keys[ix.program as usize]);
        let progs: Vec<String> = wire.ixs.iter().map(prog).collect();
        let off = if i == 0 { 1 } else { 0 };
        assert_eq!(lane, if i == 0 { "helius-ps" } else { "staked-rpc" });
        if i == 0 { assert_eq!(progs[0], "11111111111111111111111111111111", "the tip first"); }
        assert_eq!(&progs[off..], ["ComputeBudget111111111111111111111111111111", "ComputeBudget111111111111111111111111111111", "L2TExMFKdjpN9kozasaurPirfHy9P8sbXoAN1qA3S95",
            "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL", "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL", "11111111111111111111111111111111", "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA",
            "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA", "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"]);
        let g = &wire.ixs[off + 2].data;
        assert_eq!(u64::from_le_bytes(g[3..11].try_into().unwrap()), 3_033, "the slot deadline: his slot + 1");
        assert_eq!(wire.ixs[off + 3].data, vec![0], "non-idempotent create");
        let b = &wire.ixs[off + 7].data;
        assert_eq!(&b[..8], &gd::DISC_BUY_EXACT_QUOTE_IN);
        assert_eq!((u64::from_le_bytes(b[8..16].try_into().unwrap()), u64::from_le_bytes(b[16..24].try_into().unwrap())), (100_000_000, want_min));
        let price = u64::from_le_bytes(wire.ixs[off + 1].data[1..9].try_into().unwrap());
        assert_eq!(price, if i == 0 { 100_000 } else { 1_000 });
        assert!(raw.len() <= 1232);
    }
    assert_eq!(c.p.gd67.pos.len(), 1);
    // copy 0 lands OK (our buy in the next slot), copy 1 fails at the create
    let sig0: [u8; 64] = sent[0].1[1..65].try_into().unwrap();
    let sig1: [u8; 64] = sent[1].1[1..65].try_into().unwrap();
    let ours = sim.buy(USER, 100_000_000);
    let entry_q = sim.q;
    c.gd(tx(3_033, 40, USER, true, vec![ev_raw(&ours)], sig0), 3_033);
    let mut f1 = tx(3_033, 90, USER, false, vec![], sig1);
    f1.err = Some(0); f1.err_ix = Some(3);
    c.gd(f1, 3_033);
    let lands = c.ev("gd_try_land");
    assert_eq!(lands.iter().map(|r| r["res"].as_str().unwrap()).collect::<Vec<_>>(), ["ok", "ata_exists"], "{lands:?}");
    assert_eq!((lands[0]["slots_after"].as_u64(), lands[0]["same_slot"].as_bool()), (Some(1), Some(false)));
    let fill = c.ev("gd_fill");
    assert_eq!(fill.len(), 1);
    assert_eq!((fill[0]["tokens"].as_u64(), fill[0]["sol_in"].as_u64()), (Some(ours.base), Some(100_000_000)));
    // the reserve guard: a big sell takes the real quote 30% under our entry -> sell at once (both sell lanes)
    let n0 = c.p.gd67.test_sent.as_ref().unwrap().len();
    let big = sim.sell([0x48; 32], 120_000_000_000_000);
    assert!((sim.q as f64) < 0.7 * entry_q as f64, "{} vs {entry_q}", sim.q);
    c.gd(tx(3_040, 7, [0x48; 32], true, vec![ev_raw(&big)], sig_of(3_040, 7, 5)), 3_040);
    let ex = c.ev("gd_exit");
    assert_eq!(ex[0]["why"], "reserve");
    let sells: Vec<(String, Vec<u8>)> = c.p.gd67.test_sent.as_ref().unwrap()[n0..].to_vec();
    assert_eq!(sells.len(), 2);
    let (w, _) = arbx::tx::parse_wire(&sells[1].1).unwrap();
    let sx = w.ixs.iter().find(|ix| w.keys[ix.program as usize] == *gd::PUMPSWAP).unwrap();
    assert_eq!(&sx.data[..8], &gd::DISC_SELL);
    assert_eq!(u64::from_le_bytes(sx.data[8..16].try_into().unwrap()), ours.base, "every token");
    let ssig: [u8; 64] = sells[0].1[1..65].try_into().unwrap();
    let sold = sim.sell(USER, ours.base);
    c.gd(tx(3_041, 12, USER, true, vec![ev_raw(&sold)], ssig), 3_041);
    let pos = c.ev("gd_position");
    assert_eq!(pos.len(), 1);
    let net = pos[0]["net"].as_i64().unwrap();
    assert_eq!(net, sold.user_quote as i64 - 100_000_000 - pos[0]["costs"].as_i64().unwrap());
    assert!(c.p.gd67.pos.is_empty());
    // a second graduation (another mint): the timer exit at his slot + 100 (sent one slot before)
    // (a trigger too late for its deadline is not sent)
    let mut c2 = live_ctx("").0;
    let mut sim2 = graduate(&mut c2, 4_000);
    let e = sim2.sell(ddm(), 9_000_000_000_000);
    c2.p.gd67.test_slot = Some(4_034);
    c2.p.gd67_tx(tx(4_032, 60, ddm(), true, vec![ev_raw(&e)], sig_of(4_032, 60, 3)), 4_034);
    c2.drain();
    assert_eq!(c2.ev("gd_trigger")[0]["not_sent"], "late");
    let mut c3 = live_ctx("").0;
    let mut sim3 = graduate(&mut c3, 5_000);
    let e = sim3.sell(ddm(), 9_000_000_000_000);
    c3.gd(tx(5_032, 60, ddm(), true, vec![ev_raw(&e)], sig_of(5_032, 60, 3)), 5_032);
    let s0: [u8; 64] = c3.p.gd67.test_sent.as_ref().unwrap()[0].1[1..65].try_into().unwrap();
    let b = sim3.buy(USER, 100_000_000);
    c3.gd(tx(5_032, 99, USER, true, vec![ev_raw(&b)], s0), 5_032);
    assert_eq!(c3.ev("gd_fill")[0]["same_slot"], true);
    assert_eq!(c3.ev("gd_fill")[0]["tx_behind"], 39);
    c3.tick(5_100);
    assert!(c3.ev("gd_exit").is_empty());
    c3.tick(5_131);
    assert_eq!(c3.ev("gd_exit")[0]["why"], "timer");
    *BLOCKHASH_CACHE.lock().unwrap() = None;
}

/// THE BUDGETS: a hit sends GD back to log by itself and holds it there; "log" then "live" releases it
#[test]
fn dip67_budgets_back_to_log() {
    // dip79: this test sets and clears the process-wide blockhash cache (live_ctx): one at a time with the sender tests, which read it
    // (it cleared the cache under a running dip63_pf1_sender_base_profile_position_and_lean_interlock: that test's 0 tries in a full run)
    let _bh = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut c, rt) = live_ctx(r#", "gd_max_fills": 1"#);
    let _g = rt.enter();
    let mut sim = graduate(&mut c, 6_000);
    let e = sim.sell(ddm(), 9_000_000_000_000);
    c.gd(tx(6_032, 60, ddm(), true, vec![ev_raw(&e)], sig_of(6_032, 60, 3)), 6_032);
    let s0: [u8; 64] = c.p.gd67.test_sent.as_ref().unwrap()[0].1[1..65].try_into().unwrap();
    let b = sim.buy(USER, 100_000_000);
    c.gd(tx(6_033, 9, USER, true, vec![ev_raw(&b)], s0), 6_033);
    assert_eq!(c.p.gd67.mode, Mode::Log);
    assert_eq!(c.p.gd67.budget, Some("max_fills"));
    assert_eq!(c.ev("gd_budget")[0]["why"], "max_fills");
    assert!(c.lines.iter().any(|l| l.contains("GD BUDGET REACHED (max_fills)")), "{:?}", c.lines);
    // the open position still exits on its timer
    c.tick(6_131);
    assert_eq!(c.ev("gd_exit")[0]["why"], "timer");
    // "live" alone stays held; "log" then "live" with a bigger cap resumes
    c.apply(r#"{"gd": "live", "gd_max_fills": 1}"#);
    assert_eq!(c.p.gd67.mode, Mode::Log);
    c.apply(r#"{"gd": "log", "gd_max_fills": 5}"#);
    c.apply(r#"{"gd": "live", "gd_max_fills": 5}"#);
    assert_eq!((c.p.gd67.mode, c.p.gd67.budget), (Mode::Live, None));
    // a loss cap: a fill sold far lower -> loss_cap
    let (mut c, rt2) = live_ctx(r#", "gd_loss_cap": 0.01"#);
    let _g2 = rt2.enter();
    let mut sim = graduate(&mut c, 7_000);
    let e = sim.sell(ddm(), 9_000_000_000_000);
    c.gd(tx(7_032, 60, ddm(), true, vec![ev_raw(&e)], sig_of(7_032, 60, 3)), 7_032);
    let s0: [u8; 64] = c.p.gd67.test_sent.as_ref().unwrap()[0].1[1..65].try_into().unwrap();
    let b = sim.buy(USER, 100_000_000);
    c.gd(tx(7_033, 9, USER, true, vec![ev_raw(&b)], s0), 7_033);
    let dump = sim.sell([0x49; 32], 150_000_000_000_000);
    c.gd(tx(7_034, 3, [0x49; 32], true, vec![ev_raw(&dump)], sig_of(7_034, 3, 6)), 7_034);
    let n = c.p.gd67.test_sent.as_ref().unwrap().len();
    let ss: [u8; 64] = c.p.gd67.test_sent.as_ref().unwrap()[n - 2].1[1..65].try_into().unwrap();
    let sold = sim.sell(USER, b.base);
    c.gd(tx(7_035, 3, USER, true, vec![ev_raw(&sold)], ss), 7_035);
    assert!(c.ev("gd_position")[0]["net"].as_i64().unwrap() < -10_000_000);
    assert_eq!(c.p.gd67.budget, Some("loss_cap"));
    *BLOCKHASH_CACHE.lock().unwrap() = None;
}

/// THE GOLDEN: the parity tapes through the probe with r124-like keys: "gd": "off" = dip65's digest (measured on dip63, kept by dip65);
/// "gd": "log" changes no other record (its own records / lines / run_end part taken out)
#[test]
fn dip67_golden_off_and_log_equal_dip65() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end_matches('}'));
    let p = golden_ra_lines(&with(r#""gd": "off""#)).expect("testdata/presend_parity.json");
    let (d, n, arms, fills) = ra_digest(&p);
    eprintln!("dip67 golden, gd off: {n} lines, {arms} re-arm arms, {fills} re-arm fills, sha256 {d}");
    assert_eq!(d, DIP63_GOLDEN_RA, "\"gd\": \"off\": the records must be dip65's");
    let p = golden_ra_lines(&with(r#""gd": "log""#)).unwrap();
    let mut gd_recs = 0usize;
    let ps: Vec<(u8, Vec<String>)> = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") {
            let v: serde_json::Value = serde_json::from_str(j).unwrap();
            if v["ev"].as_str().is_some_and(|e| e.starts_with("gd_")) || v.get("dip67").is_some() { gd_recs += 1; return None; }
            Some(l.clone())
        } else if let Some(j) = l.strip_prefix("F ") {
            Some(format!("F {}", super::super::dip65_tests::cut_key(j, "dip67").unwrap_or_else(|| j.to_string())))
        } else if l.starts_with("L ") && (l.contains("dip67") || l.contains("  GD ")) { None } else { Some(l.clone()) }
    }).collect())).collect();
    let (d2, n2, ..) = ra_digest(&ps);
    eprintln!("dip67 golden, gd log: {n2} lines after the strip ({gd_recs} GD records taken out), sha256 {d2}");
    assert!(gd_recs > 0);
    assert_eq!(d2, DIP63_GOLDEN_RA, "GD in log must not change any other record");
}

#[allow(dead_code)]
fn _unused(_: HashMap<u8, u8>) {}
