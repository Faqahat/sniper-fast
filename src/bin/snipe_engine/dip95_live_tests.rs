// =====================================================================================================================
// dip95 stage 2 tests: THE POOL ARM'S LIVE PATH (ps95_live.rs). No network: the signed bytes go to a list, the stream's side is played by
// the test. What only a server can show (that PumpSwap takes these transactions, how they land) is NOT shown here.
// =====================================================================================================================
use super::*;
use arbx::pool::synth;
type POut = pslive::Out;

const USER: Pk = [0x5Au8; 32];
const MS: u64 = 1_000_000;
const P: Pk = [0xAA; 32];
const M: Pk = [0xBB; 32];
const T0: u64 = 1_798_100_000_000_000_000;
const S0: u64 = 5_000;
const SLOT: u64 = 216;
fn st0() -> PoolSt { PoolSt { base: 206_900_000_000_000, quote: 85_000_000_000, vq: 17_560_000_000, lp: 20, proto: 5, cr: 100 } }
fn id_of(p: Pk, m: Pk) -> PoolId { PoolId { pool: p, mint: m, coin_creator: [9; 32], base_prog: *arbx::pda::TOKEN_2022, fee_to: [0; 32] } }
fn at(slot: u64, ms: u64) -> u64 { T0 + ((slot - S0) * SLOT + ms) * MS }

pub(super) fn paths() -> Arc<send::Paths> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let one = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let v = vec![one("name = \"helius-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n"), one("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\n")];
    rt.block_on(send::Paths::new(&v, send::PathsOpts::default(), arbx::rec::Rec::off(), false)).unwrap().0
}
pub(super) const LANES: &str = r#""pp1_lanes": [{"lane": "helius-ps", "cu_price": 25000}, {"lane": "staked-rpc", "cu_price": 25000}], "pp1_sell_lanes": [{"lane": "helius-ps", "cu_price": 25000}, {"lane": "staked-rpc", "cu_price": 25000}]"#;
/// the process-wide things a send reads: the slot guard, a blockhash
pub(super) fn globals() { let _ = SLOT_GUARD.set((GuardEnc { disc: 15, op: 4, acct: true }, 2)); *BLOCKHASH_CACHE.lock().unwrap() = Some(([0x5B; 32], Instant::now(), 1_000)); }

struct L { l: Lv, rx: crossbeam_channel::Receiver<POut>, st: PoolSt, r: Vec<serde_json::Value>, now: u64, clock: u64, idx: u32 }
impl L {
    fn new(keys: &str) -> L {
        globals();
        let (tx, rx) = crossbeam_channel::unbounded();
        let c = ctl_parse(format!("{{\"pp1\": \"live\", {LANES}{keys}}}").as_bytes(), &Keys::default(), 1_000_000_000).unwrap();
        assert!(c.errs.is_empty(), "{:?}", c.errs);
        let sh = Arc::new(LSh::default());
        sh.live.store(true, Ordering::SeqCst);
        let l = Lv::new(c.k, USER, Arc::new(SigningKey::from_bytes(&[7; 32])), Arc::new(rpc::Rpc::new("http://127.0.0.1:9".into())), tx, sh, Wire::Test(paths(), Vec::new()), true);
        let mut l = L { l, rx, st: st0(), r: Vec::new(), now: at(S0, 0), clock: S0, idx: 100 };
        l.l.step(l.now, S0);
        l
    }
    /// the time to `ms` into `slot`, a step each 2 ms (the clock can be held: `hold`)
    fn go(&mut self, slot: u64, ms: u64) { let t = at(slot, ms); while self.now + 2 * MS <= t { self.now += 2 * MS; self.clock = S0 + (self.now - T0) / (SLOT * MS); self.l.step(self.now, self.clock); } self.take(); }
    fn take(&mut self) { self.r.extend(self.rx.try_iter().filter_map(|o| o.rec())); }
    fn on(&mut self, slot: u64, new: bool) { let id = id_of(P, M); let st = self.st; self.l.on_msg(LIn::On { id, slot, st, cw: 1, new }, self.now); }
    fn sent(&self) -> &Vec<(String, Vec<u8>)> { match &self.l.wire { Wire::Test(_, v) => v, _ => unreachable!() } }
    fn sig(&self, i: usize) -> [u8; 64] { self.sent()[i].1[1..65].try_into().unwrap() }
    fn own(&mut self, sig: [u8; 64], slot: u64, ok: bool, evs: Vec<Vec<u8>>, err: Option<u32>, err_ix: Option<u8>) {
        self.idx += 1;
        let x = PTx { slot, idx: self.idx, t: self.now, sig, signer: USER, ok, err, err_ix, fee: 9_500, evs: evs.into_iter().map(|e| (0u8, e)).collect(), keys: vec![], tmints: vec![] };
        self.l.on_msg(LIn::Own(Box::new(x)), self.now);
        self.take();
    }
    /// others sell `f` of the price away; the live thread is told
    fn dump(&mut self, base: u64) { let (_, s) = synth::sell(&P, &[1; 32], base, 0, &self.st); self.st = s; self.l.on_msg(LIn::St { pool: P, st: s, coin_creator: [9; 32], fee_to: [0; 32] }, self.now); }
    /// our try `i` fills in `slot`: 0.49 SOL into the pool as it is now -> the tokens
    fn fill(&mut self, i: usize, slot: u64) -> u64 { let (e, s) = synth::buy(&P, &USER, 483_950_617, 0, &self.st); self.st = s; let n = u64::from_le_bytes(e[16..24].try_into().unwrap()); let g = self.sig(i); self.own(g, slot, true, vec![e], None, None); n }
    fn sale(&mut self, i: usize, slot: u64, tokens: u64) -> u64 { let (e, s) = synth::sell(&P, &USER, tokens, 0, &self.st); self.st = s; let q = u64::from_le_bytes(e[112..120].try_into().unwrap()); let g = self.sig(i); self.own(g, slot, true, vec![e], None, None); q }
    fn ev(&self, ev: &str) -> Vec<&serde_json::Value> { self.r.iter().filter(|r| r["ev"] == ev).collect() }
    fn skips(&self, w: &str) -> u64 { self.l.n.skips.get(w).copied().unwrap_or(0) }
}
fn wire(raw: &[u8]) -> (Vec<String>, Vec<Vec<u8>>, Vec<Vec<Pk>>) {
    let (w, _) = arbx::tx::parse_wire(raw).unwrap();
    (w.ixs.iter().map(|x| b58(&w.keys[x.program as usize])[..8].to_string()).collect(), w.ixs.iter().map(|x| x.data.clone()).collect(), w.ixs.iter().map(|x| x.accounts.iter().map(|a| w.keys[*a as usize]).collect()).collect())
}
fn u(d: &[u8], o: usize) -> u64 { u64::from_le_bytes(d[o..o + 8].try_into().unwrap()) }
macro_rules! locks { () => { let _bh = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner()); let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); } }

#[test]
fn dip95_live_keys() {
    let cap = 1_000_000_000;
    let d = LKeys::default();
    assert_eq!((d.lanes.len(), d.cu_limit, d.sell_cu, d.dl, d.slot_ms, d.per_sec, d.max_open, d.sell_lead), (0, 180_000, 140_000, 1, 216, 60, 3, 1));
    assert_eq!((d.reserve, d.slip, d.stop, d.max_fills, d.fee_cap, d.loss_cap, d.max_windows, d.sell_fail_max), (0.5, 0.25, 0.30, 40, 600_000_000, 500_000_000, 3_000, 3));
    assert_eq!(d.state().iter().map(|x| x.0).collect::<Vec<_>>(), KEYS_L.to_vec());
    let j = format!(r#"{{{LANES}, "pp1_sell_lanes": [{{"lane": "helius-ps", "cu_price": 500000, "tip": 200000}}], "pp1_cu_limit": 200000, "pp1_sell_cu_limit": 150000, "pp1_deadline_slots": 0, "pp1_slot_ms": 400, "pp1_max_per_sec": 30, "pp1_reserve": 0.7,
        "pp1_max_open": 1, "pp1_sell_lead": 2, "pp1_sell_slip": 0.4, "pp1_stop": 0, "pp1_max_fills": 5, "pp1_fee_cap": 0.1, "pp1_loss_cap": 0.2, "pp1_max_windows": 9, "pp1_sell_fail_max": 1}}"#);
    let c = ctl_parse(j.as_bytes(), &Keys::default(), cap).unwrap();
    assert!(c.errs.is_empty() && c.any, "{:?}", c.errs);
    let k = c.k.l.clone();
    assert_eq!((k.lanes.len(), k.sell_lanes().len(), k.sell_lanes()[0].tip, k.cu_limit, k.sell_cu, k.dl, k.slot_ms, k.per_sec), (2, 1, Some(200_000), 200_000, 150_000, 0, 400, 30));
    assert_eq!((k.reserve, k.max_open, k.sell_lead, k.slip, k.stop, k.max_fills, k.fee_cap, k.loss_cap, k.max_windows, k.sell_fail_max), (0.7, 1, 2, 0.4, 0.0, 5, 100_000_000, 200_000_000, 9, 1));
    // every key: a bad value is refused by name and the value in force stays
    for key in KEYS_L {
        let e = ctl_parse(format!("{{\"{key}\": \"x\"}}").as_bytes(), &c.k, cap).unwrap();
        let v = |k: &Keys| k.state().into_iter().find(|x| x.0 == key).unwrap().1;
        assert!(e.errs.len() == 1 && e.errs[0].0 == key && v(&e.k) == v(&c.k), "{key}: {:?}", e.errs);
    }
    assert!(ctl_parse(br#"{"pp1_max_fill": 3}"#, &Keys::default(), cap).unwrap().errs[0].1.contains("unknown"));
}

/// the tries of one ON slot: when, how many, what is signed; the fill ends them; the timer sale; the result and the run's accounting
#[test]
fn dip95_live_buy_and_timer_sale() {
    locks!();
    let (open0, real0) = (ACCT.open.load(Ordering::SeqCst), ACCT.realized.load(Ordering::SeqCst));
    let mut l = L::new("");
    l.on(S0 + 2, true);
    l.go(S0 + 1, 214);
    assert!(l.sent().is_empty(), "nothing before the slot");
    l.go(S0 + 2, 100);
    let first = gd::min_out_at_cap(&l.st, 490_000_000, 0.88).unwrap();
    l.dump(4_000_000_000_000);
    let second = gd::min_out_at_cap(&l.st, 490_000_000, 0.88).unwrap();
    assert!(second > first * 101 / 100);
    l.go(S0 + 3, 100);
    assert_eq!(l.sent().len(), 10, "ten tries in the slot, none in the next: {:?}", l.l.n.skips);
    let t: Vec<u64> = l.ev("pp1_try").iter().map(|r| (r["t"].as_u64().unwrap() - at(S0 + 2, 0)) / MS).collect();
    for (i, t) in t.iter().enumerate() { let due = i as f64 * 21.6; assert!((*t as f64) >= due - 0.5 && (*t as f64) < due + 3.0, "try {i} at {t} ms"); }
    let sigs: std::collections::HashSet<[u8; 64]> = (0..10).map(|i| l.sig(i)).collect();
    assert_eq!(sigs.len(), 10, "no two tries are the same tx");
    for (i, (lane, raw)) in l.sent().iter().enumerate() {
        let (progs, data, acc) = wire(raw);
        let o = (lane == "helius-ps") as usize;
        assert_eq!(lane, ["staked-rpc", "helius-ps"][(i % 2 == 0) as usize], "the lanes in turn");
        assert_eq!(&progs[o..], ["ComputeB", "ComputeB", "L2TExMFK", "ATokenGP", "ATokenGP", "11111111", "TokenkegQfe"[..8].to_string().as_str(), "pAMMBay6", "TokenkegQfe"[..8].to_string().as_str()]);
        assert_eq!((u(&data[o + 2], 3), data[o + 3].clone()), (S0 + 3, vec![0]), "deadline = the slot + 1; a create that fails when the account exists");
        assert_eq!((u(&data[o + 7], 8), u(&data[o + 7], 16)), (490_000_000, if i <= 4 { first } else { second }), "try {i}: 12 % under the newest price");
        assert_eq!(u(&data[o + 1], 1), 25_000 + i as u64 + 1);
        assert!(acc[o + 7].contains(&arbx::pda::ata(&USER, &M, &arbx::pda::TOKEN_2022)) && raw.len() <= 1232);
    }
    // try 3 lands in the next slot and fills; two others fail: at the limit before it, at the account after it
    l.own(l.sig(1), S0 + 2, false, vec![], Some(6040), Some(7));
    assert_eq!(l.l.n.realized, -9_500);
    let tokens = l.fill(3, S0 + 3);
    assert_eq!((l.ev("pp1_fill").len(), l.l.pos.len(), l.l.sh.open.load(Ordering::SeqCst)), (1, 1, 1));
    let sol_in = l.ev("pp1_fill")[0]["sol_in"].as_u64().unwrap();
    assert_eq!(ACCT.open.load(Ordering::SeqCst) - open0, sol_in, "at cost in the kill switch's sum");
    l.own(l.sig(4), S0 + 3, false, vec![], Some(0), Some(4));
    assert_eq!(l.ev("pp1_land").iter().map(|r| r["res"].as_str().unwrap()).collect::<Vec<_>>(), ["limit", "ok", "have_account"]);
    // still ON: no try while holding
    l.on(S0 + 4, false); l.go(S0 + 5, 0);
    assert!(l.sent().len() == 10 && l.skips("holding") == 10);
    // fill + 5 - 1
    l.go(S0 + 6, 214);
    assert!(l.ev("pp1_exit").is_empty());
    l.go(S0 + 7, 4);
    assert_eq!((l.sent().len(), l.ev("pp1_exit")[0]["why"].as_str(), l.ev("pp1_exit")[0]["held"].as_u64()), (12, Some("timer"), Some(4)));
    let (progs, data, _) = wire(&l.sent()[11].1);
    let k = progs.iter().position(|p| p == "pAMMBay6").unwrap();
    assert_eq!((&data[k][..8], u(&data[k], 8)), (&gd::DISC_SELL[..], tokens), "every token");
    assert_eq!(u(&data[k], 16), (l.st.sell_out(tokens).unwrap() as f64 * 0.75).floor() as u64);
    assert_eq!(data.iter().filter(|d| **d == vec![9]).count(), 2, "both accounts closed inside the sale (rent back)");
    l.sale(10, S0 + 8, tokens);
    l.own(l.sig(11), S0 + 8, false, vec![], Some(3012), Some(3));
    let q = l.ev("pp1_position");
    assert_eq!(q.len(), 1);
    let (o, c, net) = (q[0]["sol_out"].as_i64().unwrap(), q[0]["costs"].as_i64().unwrap(), q[0]["net"].as_i64().unwrap());
    // the winning buy (its tip too), the try that failed at the account, the sale and its tip (lane helius-ps)
    let tip3 = 0; // try 3 went through staked-rpc
    assert_eq!((c, net), (9_500 * 3 + tip3 + 100_000, o - sol_in as i64 - c));
    assert_eq!(l.l.n.realized, net - 9_500 * 2, "the failed tries outside the position are in the result too");
    assert_eq!(l.ev("pp1_land").last().unwrap()["run_net"].as_i64(), Some(l.l.n.realized), "what the monitor adds to the RUN P&L");
    assert_eq!((ACCT.open.load(Ordering::SeqCst), ACCT.realized.load(Ordering::SeqCst) - real0), (open0, l.l.n.realized));
    assert_eq!(l.l.sh.open.load(Ordering::SeqCst), 0);
    // the tries the stream never showed are asked about once (one question for the pool) and then forgotten: idle
    l.go(S0 + 12, 0);
    assert!(l.l.asks == vec![P] && !idle(&l.l.sh));
    l.l.answer(P, Some(0)); l.go(S0 + 12, 4);
    assert!(idle(&l.l.sh));
    // these records are the monitor's test data (ops/tui-go/internal/core/testdata/d95live.jsonl)
    if let Ok(f) = std::env::var("DIP95_DUMP") {
        let mut v: Vec<String> = l.r.iter().map(|r| r.to_string()).collect();
        v.push(serde_json::json!({"ev": "pp1_status", "mode": "live", "live": l.l.json(), "t": l.now}).to_string());
        std::fs::write(f, v.join("\n") + "\n").unwrap();
    }
    // sold: the pool can be bought again
    l.on(S0 + 14, true); l.go(S0 + 15, 0);
    assert_eq!(l.sent().len(), 22);
    ACCT.realized.fetch_sub(l.l.n.realized, Ordering::SeqCst);
}

/// the other ways out: the stop, the run's end, a slot clock that stands still; a gap / a late decision / a step missed: nothing sent late
#[test]
fn dip95_live_stops_and_gaps() {
    locks!();
    let real0 = ACCT.realized.load(Ordering::SeqCst);
    let run = |keys: &str| { let mut l = L::new(keys); l.on(S0 + 2, true); l.go(S0 + 2, 100); let n = l.fill(0, S0 + 2); (l, n) };
    let (mut l, _) = run("");
    l.go(S0 + 4, 0); l.dump(30_000_000_000_000);
    l.take();
    assert!(l.ev("pp1_exit").is_empty(), "-24 %: above the stop");
    l.dump(16_000_000_000_000); l.take();
    assert_eq!((l.ev("pp1_exit")[0]["why"].as_str(), l.ev("pp1_exit")[0]["slot"].as_u64()), (Some("stop"), Some(S0 + 4)), "the same message sends the sale");
    let (mut l, _) = run(r#", "pp1_stop": 0"#);
    l.go(S0 + 4, 0); l.dump(150_000_000_000_000); l.take();
    assert!(l.ev("pp1_exit").is_empty(), "0 = no stop");
    // the run stops: sold at once, no more tries
    let (mut l, _) = run("");
    l.l.sh.stop.store(true, Ordering::SeqCst); l.go(S0 + 2, 104);
    assert_eq!(l.ev("pp1_exit")[0]["why"], "run_end");
    // the slot clock stands still: the wall clock sells (5 slots x 450 ms + 3 s)
    let (mut l, _) = run("");
    for _ in 0..3_000 { l.now += 2 * MS; l.l.step(l.now, S0 + 2); }
    l.take();
    let e = l.ev("pp1_exit")[0].clone();
    assert!(e["why"] == "timer_wall" && ((e["t"].as_u64().unwrap() - at(S0 + 2, 100)) / MS).abs_diff(5_250) < 5, "{e}");
    // a gap of the stream: what is armed is not sent
    let mut l = L::new("");
    l.on(S0 + 2, true); l.l.on_msg(LIn::Gap, l.now); l.go(S0 + 3, 0);
    assert!(l.sent().is_empty());
    // a decision 100 ms into its slot: only what is still due; one after its slot: nothing
    l.go(S0 + 4, 100); l.on(S0 + 4, true); l.go(S0 + 5, 10);
    assert!(l.sent().len() == 6 && l.skips("behind") == 4, "{} {:?}", l.sent().len(), l.l.n.skips);
    l.on(S0 + 4, false); l.go(S0 + 6, 0);
    assert!(l.sent().len() == 6 && l.skips("late_decision") == 1);
    ACCT.realized.store(real0, Ordering::SeqCst);
}

/// a sale that does not land: again every 3 slots with a lower floor, then none; the cap on failed sales; an empty account ends it; an
/// account left open is closed later and holds back new tries until then
#[test]
fn dip95_live_sale_repeats_and_account() {
    locks!();
    let real0 = ACCT.realized.load(Ordering::SeqCst);
    let mut l = L::new(r#", "pp1_sell_fail_max": 2, "pp1_sell_lanes": [{"lane": "staked-rpc", "cu_price": 25000}]"#);
    l.on(S0 + 2, true); l.go(S0 + 2, 100);
    let tokens = l.fill(0, S0 + 2);
    let n0 = l.sent().len();
    l.go(S0 + 13, 0);
    let s: Vec<(u64, u64, u64, bool)> = l.ev("pp1_exit").iter().filter(|r| r["what"] == "sell").map(|r| (r["slot"].as_u64().unwrap() - S0, r["try"].as_u64().unwrap(), r["floor"].as_u64().unwrap(), r["close"].as_bool().unwrap())).collect();
    let est = l.st.sell_out(tokens).unwrap() as f64;
    assert_eq!(s, vec![(6, 1, (est * 0.75).floor() as u64, true), (9, 2, (est * 0.5).floor() as u64, true), (12, 3, 1, false)]);
    let sigs: std::collections::HashSet<[u8; 64]> = (n0..n0 + 3).map(|i| l.sig(i)).collect();
    assert_eq!(sigs.len(), 3);
    assert_eq!((l.ev("pp1_budget")[0]["why"].as_str(), l.l.sh.live.load(Ordering::SeqCst), *l.l.sh.budget.lock().unwrap()), (Some("sell_fail"), false, Some("sell_fail")));
    assert!(l.l.asks.iter().filter(|p| **p == P).count() >= 2);
    // the third sale landed, the stream did not show it: the account is empty: closed at the pool's price, said to be an estimate
    l.l.answer(P, Some(0)); l.go(S0 + 13, 4);
    let q = l.ev("pp1_position")[0].clone();
    assert!(q["out_estimated"] == true && q["sol_out"].as_u64() == Some(est as u64) && l.l.pos.is_empty(), "{q}");
    // the same, but no answer comes and the run stops: 20 quick tries, then given up aloud: the run can end, the loss is in the result
    {
        let (o0, r0) = (ACCT.open.load(Ordering::SeqCst), ACCT.realized.load(Ordering::SeqCst));
        let mut l = L::new(r#", "pp1_sell_fail_max": 50"#);
        l.on(S0 + 2, true); l.go(S0 + 2, 100); l.fill(0, S0 + 2);
        l.go(S0 + 75, 0);
        assert_eq!(l.l.pos[&P].tries, 20, "slots 6, 9 .. 63");
        l.go(S0 + 115, 0);
        assert!(l.l.pos[&P].tries == 21 && l.l.pos.len() == 1, "every 50 slots now, never dropped while the run goes on");
        l.l.sh.stop.store(true, Ordering::SeqCst); l.go(S0 + 120, 0);
        let q = l.ev("pp1_position")[0].clone();
        assert!(q["exit"] == "UNSOLD" && l.l.sh.open.load(Ordering::SeqCst) == 0 && ACCT.open.load(Ordering::SeqCst) == o0 && ACCT.realized.load(Ordering::SeqCst) - r0 < -490_000_000, "{q}");
    }
    // that sale left the token account open: new tries wait for the close
    l.l.sh.live.store(true, Ordering::SeqCst); *l.l.sh.budget.lock().unwrap() = None; l.l.sh.cap.store(false, Ordering::SeqCst); l.l.n.sell_fail = 0;
    let n1 = l.sent().len();
    l.go(S0 + 14, 4);
    let c = l.ev("pp1_exit").iter().find(|r| r["what"] == "close").cloned().cloned().unwrap();
    assert_eq!((c["slot"].as_u64(), l.sent().len()), (Some(S0 + 14), n1 + 1));
    let (progs, data, acc) = wire(&l.sent()[n1].1);
    assert!(progs == ["ComputeB", "ComputeB", "TokenzQd"] && data[2] == vec![9] && acc[2][0] == arbx::pda::ata(&USER, &M, &arbx::pda::TOKEN_2022) && acc[2][1] == USER);
    l.on(S0 + 15, true); l.go(S0 + 16, 0);
    assert!(l.sent().len() == n1 + 1 && l.skips("account_open") == 10);
    // the first close fails (someone's tokens in it): again 5 slots later, at most 5 times; this one lands
    l.own(l.sig(n1), S0 + 16, false, vec![], Some(11), Some(2));
    l.go(S0 + 19, 4);
    assert_eq!(l.sent().len(), n1 + 2);
    l.own(l.sig(n1 + 1), S0 + 19, true, vec![], None, None);
    l.on(S0 + 21, false); l.go(S0 + 22, 0);
    assert_eq!(l.sent().len(), n1 + 12);
    ACCT.realized.store(real0, Ordering::SeqCst);
}

/// a buy that landed without the stream showing it: found by the question after the deadline, or at once by a try that says the account
/// exists; sold at once. An account that is there and stays empty is not ours to use: the pool is left alone
#[test]
fn dip95_live_a_fill_nobody_showed() {
    locks!();
    let (open0, real0) = (ACCT.open.load(Ordering::SeqCst), ACCT.realized.load(Ordering::SeqCst));
    let mut l = L::new("");
    l.on(S0 + 2, true); l.go(S0 + 6, 214);
    assert!(l.l.asks.is_empty());
    l.go(S0 + 7, 4);
    assert_eq!(l.l.asks, vec![P], "one question for ten tries");
    l.l.answer(P, Some(777_000)); l.go(S0 + 7, 8);
    let f = l.ev("pp1_fill")[0].clone();
    assert!(f["via"] == "rpc" && f["tokens"] == 777_000 && f["sol_in"] == 490_000_000 && l.ev("pp1_exit")[0]["why"] == "unseen_fill" && l.l.n.unseen_fills == 1);
    assert_eq!(ACCT.open.load(Ordering::SeqCst) - open0, 490_000_000);
    drop(l);
    assert_eq!(ACCT.open.load(Ordering::SeqCst), open0, "a dropped position leaves the sum");
    // the same answer, but another arm of the wallet holds the token: never sold by this one, the pool is left alone
    let mut l = L::new("");
    l.on(S0 + 2, true); l.go(S0 + 7, 4);
    let mut other = PsAcct::open(M, 1_000, S0);
    l.l.answer(P, Some(777_000)); l.go(S0 + 7, 8);
    other.sold(S0);
    assert!(l.l.pos.is_empty() && l.ev("pp1_exit").len() == 1 && l.ev("pp1_exit")[0]["what"] == "not_ours" && l.ev("pp1_exit")[0]["other_arm"] == true);
    let n = l.sent().len();
    l.on(S0 + 9, true); l.go(S0 + 10, 0);
    assert!(l.sent().len() == n && l.skips("account_not_ours") == 10);
    // a position we know of: an answer ends the tries still open, they no longer hold the run's end
    let mut l = L::new("");
    l.on(S0 + 2, true); l.go(S0 + 3, 100); let k = l.fill(2, S0 + 3); l.go(S0 + 7, 4);
    assert!(l.l.sh.pend.load(Ordering::SeqCst) == 9 && l.l.asks == vec![P]);
    l.l.answer(P, Some(k)); l.go(S0 + 7, 8);
    assert!(l.l.sh.pend.load(Ordering::SeqCst) == 0 && l.l.pos.len() == 1 && l.ev("pp1_fill").len() == 1);
    drop(l);
    // "the account exists" and we hold nothing: asked at once, no try until the answer
    let mut l = L::new("");
    for (i, a) in [Some(0), Some(0), Some(0)].into_iter().enumerate() {
        let s = S0 + 2 + 3 * i as u64;
        l.go(s, 0); l.on(s, i == 0); l.go(s, 100);
        let n = l.sent().len();
        l.own(l.sig(n - 1), s, false, vec![], Some(0), Some(3 + (l.sent()[n - 1].0 == "helius-ps") as u8));
        assert!(l.l.asks.len() > i && l.l.pools[&P].doubt, "asked at once");
        l.go(s + 1, 0);
        assert_eq!(l.sent().len(), n, "no try while it is not known");
        l.l.answer(P, a); l.go(s + 1, 4);
    }
    let n = l.sent().len();
    l.on(S0 + 12, false); l.go(S0 + 13, 0);
    assert!(l.sent().len() == n && l.skips("account_not_ours") == 10);
    ACCT.realized.store(real0, Ordering::SeqCst);
}

/// the caps and the gates
#[test]
fn dip95_live_caps_and_gates() {
    locks!();
    let real0 = ACCT.realized.load(Ordering::SeqCst);
    let cap = |l: &L| l.ev("pp1_budget").first().map(|r| r["why"].as_str().unwrap().to_string());
    // one fill allowed: its position still leaves
    let mut l = L::new(r#", "pp1_max_fills": 1"#);
    l.on(S0 + 2, true); l.on(S0 + 3, false); l.go(S0 + 2, 100); l.fill(0, S0 + 2);
    assert!(cap(&l).as_deref() == Some("max_fills") && !l.l.sh.live.load(Ordering::SeqCst));
    let n = l.sent().len();
    l.go(S0 + 6, 4);
    assert_eq!((l.sent().len(), l.ev("pp1_exit")[0]["why"].as_str()), (n + 2, Some("timer")));
    // the failed tries' fees
    let mut l = L::new("");
    l.l.k.l.fee_cap = 95_000;
    l.on(S0 + 2, true); l.go(S0 + 3, 0);
    for i in 0..10 { l.own(l.sig(i), S0 + 3, false, vec![], Some(6040), None); }
    assert!(cap(&l).as_deref() == Some("fee_cap") && l.l.n.fees_failed == 95_000);
    // the loss: a position sold after a deep fall
    let mut l = L::new(r#", "pp1_loss_cap": 0.05"#);
    l.on(S0 + 2, true); l.go(S0 + 2, 60); let k = l.fill(0, S0 + 2); l.go(S0 + 4, 0); l.dump(60_000_000_000_000); let n = l.sent().len(); l.sale(n - 2, S0 + 5, k);
    assert!(cap(&l).as_deref() == Some("loss_cap") && l.l.n.realized < -50_000_000, "{:?}", l.l.n.realized);
    // the windows
    let mut l = L::new(r#", "pp1_max_windows": 2"#);
    for i in 0..3 { l.on(S0 + 2 + i, true); }
    l.take();
    assert_eq!(cap(&l).as_deref(), Some("max_windows"));
    // max_open: a second pool gets no try while the first could fill or is held
    let mut l = L::new(r#", "pp1_max_open": 1"#);
    let second = |l: &mut L, s: u64| { let st = l.st; l.l.on_msg(LIn::On { id: id_of([0xCC; 32], [0xDD; 32]), slot: s, st, cw: 2, new: true }, l.now); };
    l.on(S0 + 2, true); l.go(S0 + 2, 50); second(&mut l, S0 + 3); l.go(S0 + 3, 214);
    assert!(l.skips("max_open") == 10 && l.sent().len() == 10);
    // the wallet, a stopped run, not live, the arm's own rate
    let mut l = L::new(r#", "pp1_max_per_sec": 8"#);
    l.on(S0 + 2, true); l.go(S0 + 3, 0);
    assert!((2..=4).contains(&l.sent().len()) && l.skips("rate") >= 6, "{} {:?}", l.sent().len(), l.l.n.skips);
    let mut l = L::new("");
    let b0 = ACCT.bal.swap(515_000_000, Ordering::SeqCst);
    l.on(S0 + 2, true); l.go(S0 + 3, 0);
    ACCT.bal.store(b0, Ordering::SeqCst);
    assert!(l.sent().is_empty() && l.skips("balance") == 10);
    l.l.sh.live.store(false, Ordering::SeqCst);
    l.on(S0 + 4, true); l.go(S0 + 5, 0);
    assert!(l.sent().is_empty() && l.skips("not_live") == 10);
    // no fresh blockhash: nothing is sent
    l.l.sh.live.store(true, Ordering::SeqCst);
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    l.on(S0 + 6, true); l.go(S0 + 7, 0);
    assert!(l.sent().is_empty() && l.skips("no_blockhash") == 10);
    ACCT.realized.store(real0, Ordering::SeqCst);
}

/// THE SWITCH: refused without lanes, with an unknown lane, in a dry run; held at the first read; log then live; a cap brings it back to log
/// and holds it; the core thread hands over the ON slots, the watched pools' trades and our own txs, only while live
#[test]
fn dip95_live_switch() {
    locks!();
    globals();
    let ap = |p: &mut PsLive, j: &str| p.pp1_apply(ctl_parse(j.as_bytes(), &p.pp1.k.clone(), 1_000_000_000), "t");
    let (mut p, rx) = super::super::dip95_pp1_tests::engine(&[]);
    p.pp1.test_paths = Some(paths());
    let err = |rx: &crossbeam_channel::Receiver<POut>| rx.try_iter().filter_map(|o| o.rec()).filter(|r| r["ok"] == false).map(|r| r["err"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>();
    ap(&mut p, &format!(r#"{{"pp1": "live", {LANES}}}"#));
    assert!(p.pp1.held && p.pp1.mode == M3::Log && p.pp1.l_tx.is_none() && err(&rx) == ["held"]);
    ap(&mut p, &format!(r#"{{"pp1": "live", "pp1_k": 9, {LANES}}}"#));
    assert!(p.pp1.held && p.pp1.mode == M3::Log, "still held: another key does not release it");
    ap(&mut p, r#"{"pp1": "log"}"#); err(&rx);
    ap(&mut p, r#"{"pp1": "live"}"#);
    assert!(p.pp1.mode == M3::Log && err(&rx) == ["pp1_lanes names no lane"]);
    ap(&mut p, r#"{"pp1": "log"}"#);
    ap(&mut p, r#"{"pp1": "live", "pp1_lanes": [{"lane": "helius-ps"}]}"#);
    assert!(p.pp1.mode == M3::Log && err(&rx) == ["pp1_sell_lanes names no lane"], "a sale never leaves at the buys' price by accident");
    ap(&mut p, r#"{"pp1": "log"}"#);
    ap(&mut p, r#"{"pp1": "live", "pp1_lanes": [{"lane": "helius-ps"}], "pp1_sell_lanes": [{"lane": "nope"}]}"#);
    assert!(p.pp1.mode == M3::Log && err(&rx)[0].contains("lane nope"));
    p.cfg.dry = true;
    ap(&mut p, r#"{"pp1": "log"}"#); ap(&mut p, &format!(r#"{{"pp1": "live", {LANES}}}"#));
    assert!(p.pp1.mode == M3::Log && err(&rx) == ["a dry run"]);
    p.cfg.dry = false;
    // the GD arm trades the same pools from the same token accounts: never both
    p.gd67.mode = super::super::super::ps52_predl7::Mode::Live;
    ap(&mut p, r#"{"pp1": "log"}"#); ap(&mut p, &format!(r#"{{"pp1": "live", {LANES}}}"#));
    assert!(p.pp1.mode == M3::Log && err(&rx)[0].contains("GD arm"));
    p.gd67.mode = super::super::super::ps52_predl7::Mode::Log;
    assert!(p.pp1.l_tx.is_none() && p.pp1_idle(), "nothing of the live path exists before the first live");
    ap(&mut p, r#"{"pp1": "log"}"#); ap(&mut p, &format!(r#"{{"pp1": "live", {LANES}}}"#));
    assert!(p.pp1.mode == M3::Live && p.pp1.l_sh.live.load(Ordering::SeqCst) && p.pp1.test_lv.is_some());
    let r: Vec<_> = rx.try_iter().filter_map(|o| o.rec()).collect();
    assert!(r.iter().any(|r| r["ok"] == true && r["dip95"]["pp1"] == "live" && r["was"]["dip95"]["pp1"] == "log"));
    // a cap: the next tick writes the log mode and holds; "live" alone does not come back; log then live does
    *p.pp1.l_sh.budget.lock().unwrap() = Some("fee_cap"); p.pp1.l_sh.live.store(false, Ordering::SeqCst);
    p.pp1_tick();
    assert!(p.pp1.mode == M3::Log && p.pp1.held);
    let b = p.pp1.k.clone();
    p.pp1_apply(ctl_parse(format!(r#"{{"pp1": "live", "pp1_k": 8, {LANES}}}"#).as_bytes(), &b, 1_000_000_000), "t");
    assert!(p.pp1.mode == M3::Log && !p.pp1.l_sh.live.load(Ordering::SeqCst));
    ap(&mut p, &format!(r#"{{"pp1": "log", {LANES}}}"#)); ap(&mut p, &format!(r#"{{"pp1": "live", {LANES}}}"#));
    assert!(p.pp1.mode == M3::Live && p.pp1.l_sh.budget.lock().unwrap().is_none());
    p.gd67.mode = super::super::super::ps52_predl7::Mode::Live; p.pp1_tick();
    assert!(p.pp1.mode == M3::Log && p.pp1.held && !p.pp1.l_sh.live.load(Ordering::SeqCst), "GD goes live: this arm gives way");
    p.gd67.mode = super::super::super::ps52_predl7::Mode::Log;
    ap(&mut p, &format!(r#"{{"pp1": "log", {LANES}}}"#)); ap(&mut p, &format!(r#"{{"pp1": "live", {LANES}}}"#));
    assert!(p.pp1.mode == M3::Live);
    // "off" with a position open: no buys, but the stream and the core stay until it is sold
    p.pp1.l_sh.open.store(1, Ordering::SeqCst);
    ap(&mut p, "{}");
    assert!(p.pp1.mode == M3::Off && !p.pp1.l_sh.live.load(Ordering::SeqCst) && p.pp1.tap.is_some());
    p.pp1_tick();
    assert!(p.pp1.tap.is_some());
    p.pp1.l_sh.open.store(0, Ordering::SeqCst); p.pp1_tick();
    assert!(p.pp1.tap.is_none());
    ap(&mut p, &format!(r#"{{"pp1": "log", {LANES}}}"#)); ap(&mut p, &format!(r#"{{"pp1": "live", {LANES}}}"#));
    assert!(p.pp1.mode == M3::Live && p.pp1.tap.is_some());
    // what is open holds the run's end; the run's stop reaches the thread
    p.pp1.l_sh.open.store(1, Ordering::SeqCst);
    assert!(!p.pp1_idle() && p.pp1_open() == 1 && !p.idle() && p.not_idle_why().contains("POOL: 1 position"));
    p.stopped = Some("kill_switch"); p.pp1_tick();
    assert!(p.pp1.l_sh.stop.load(Ordering::SeqCst));
    // the live thread dies while it holds: said with the mint, no more buys, the run can end
    *p.pp1.l_sh.held.lock().unwrap() = vec![(P, M, 5)];
    let h = std::thread::spawn(|| {}); while !h.is_finished() { std::thread::sleep(Duration::from_millis(1)); }
    p.pp1.l_h = Some(h); p.cfg.dry = true; p.pp1_tick();
    let r: Vec<_> = rx.try_iter().filter_map(|o| o.rec()).collect();
    assert!(p.pp1.l_dead && p.pp1.mode == M3::Log && p.pp1_idle() && r.iter().any(|r| r["what"] == "live thread died" && r["held"][0].as_str().unwrap().contains(&b58(&M))));
}

/// the real thread: its core goes away while it holds a position: the sale still leaves on the slot clock, and the thread ends by itself
#[test]
fn dip95_live_thread_outlives_its_core() {
    locks!();
    let real0 = ACCT.realized.load(Ordering::SeqCst);
    let (p, _rx) = super::super::dip95_pp1_tests::engine(&[]);
    let clock = p.sh.clone();
    let base = clock.cur_slot().max(1_000) + 10;
    clock.slot.store(base, Ordering::SeqCst);
    let l = L::new("");
    let (mut lv, rx, st) = (l.l, l.rx, l.st);
    lv.clock = 0;
    let sh = lv.sh.clone();
    let (tx, r) = crossbeam_channel::bounded(64);
    let c2 = clock.clone();
    let h = std::thread::spawn(move || live_thread(lv, r, c2));
    tx.send(LIn::On { id: id_of(P, M), slot: base + 1, st, cw: 1, new: true }).unwrap();
    std::thread::sleep(Duration::from_millis(30));
    clock.slot.store(base + 1, Ordering::SeqCst);
    let t0 = Instant::now();
    let mut v: Vec<serde_json::Value> = Vec::new();
    while !v.iter().any(|r| r["ev"] == "pp1_try") { assert!(t0.elapsed() < Duration::from_secs(5)); std::thread::sleep(Duration::from_millis(2)); v.extend(rx.try_iter().filter_map(|o| o.rec())); }
    let sig: [u8; 64] = bs58::decode(v.iter().find(|r| r["ev"] == "pp1_try").unwrap()["sig"].as_str().unwrap()).into_vec().unwrap().try_into().unwrap();
    let (e, _) = synth::buy(&P, &USER, 483_950_617, 0, &st);
    tx.send(LIn::Own(Box::new(PTx { slot: base + 1, idx: 9, t: now_ns(), sig, signer: USER, ok: true, err: None, err_ix: None, fee: 9_500, evs: vec![(0, e)], keys: vec![], tmints: vec![] }))).unwrap();
    drop(tx); // the core thread is gone
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(sh.open.load(Ordering::SeqCst), 1);
    for s in 2..=5 { clock.slot.store(base + s, Ordering::SeqCst); std::thread::sleep(Duration::from_millis(20)); }
    v.extend(rx.try_iter().filter_map(|o| o.rec()));
    let ex: Vec<_> = v.iter().filter(|r| r["ev"] == "pp1_exit" && r["why"] == "timer").collect();
    assert!(ex.len() == 1 && ex[0]["slot"].as_u64() == Some(base + 5) && !h.is_finished(), "{ex:?}");
    // the sale never shows: at 20 tries it stops trying; the thread stays with the position and the run's end is not held by it for ever (can_end's grace)
    sh.stop.store(true, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(20));
    assert!(!h.is_finished() && sh.open.load(Ordering::SeqCst) == 1);
    ACCT.realized.store(real0, Ordering::SeqCst);
}

/// WHO GETS THE LANES when P32 and a 14-try plan window (dip94) run at the same time: the real [[send]] budgets (a count per lane over the last
/// second, shared by every arm), in real time. The plan's side is played as BUILD.md of dip94 states it: 14 tries evenly over 216 ms, its lane
/// order 9 / 4 / 1, a full lane = the next one of its list, none = the try is not sent. Prints the table for BUILD.md
#[test]
fn dip95_live_shares_lanes_with_a_plan() {
    locks!();
    let one = |n: &str, r: u32| -> arbx::config::SendPath { toml::from_str(&format!("name = \"{n}\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\nmax_per_sec = {r}\n")).unwrap() };
    const F: &str = "flashblock-ps"; const S: &str = "speedlanding-ps"; const A: &str = "astralane-ps";
    let order = [F, S, F, F, S, F, F, S, F, F, S, F, F, A];
    let slot = 216 * MS;
    // (P32 from slot, plan from slot): 14 slots = 3 s; -> tries sent per second of each side
    let run = |p32: Option<u64>, plan: Option<u64>, reserve: f64| -> ([u64; 3], [u64; 3], BTreeMap<&'static str, u64>, [u64; 14]) {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let ps = rt.block_on(send::Paths::new(&[one(F, 40), one(S, 20), one(A, 5)], send::PathsOpts::default(), arbx::rec::Rec::off(), false)).unwrap().0;
        let mut l = L::new(&format!(r#", "pp1_reserve": {reserve}, "pp1_lanes": [{{"lane": "{F}"}}, {{"lane": "{S}"}}, {{"lane": "{A}"}}]"#));
        l.l.wire = Wire::Test(ps.clone(), Vec::new());
        *BLOCKHASH_CACHE.lock().unwrap() = Some(([0x5B; 32], Instant::now(), 1_000));
        let (t0, mut mine, mut theirs, mut next, mut n0) = (Instant::now(), [0u64; 3], [0u64; 3], 0u64, 0usize);
        for s in 1..=14u64 { if p32.is_some_and(|f| s >= f) { let id = id_of(P, M); let st = l.st; l.l.on_msg(LIn::On { id, slot: S0 + s, st, cw: 1, new: s == 1 }, T0); } }
        while t0.elapsed() < Duration::from_nanos(slot * 14) {
            let dt = t0.elapsed().as_nanos() as u64;
            let sec = ((dt / (1_000 * MS)) as usize).min(2);
            if let Some(f) = plan {
                while dt >= (f - 1) * slot + next * slot / 14 {
                    let i = (next % 14) as usize; next += 1;
                    let ok = (0..14).map(|d| order[(i + d) % 14]).fold(Vec::new(), |mut v: Vec<&str>, x| { if !v.contains(&x) { v.push(x); } v }).into_iter().any(|x| ps.list[ps.index(x).unwrap()].fast_budget());
                    if ok { theirs[sec] += 1; }
                }
            }
            l.l.step(T0 + dt, S0 + 1 + dt / slot);
            let n = l.sent().len(); mine[sec] += (n - n0) as u64; n0 = n;
            std::thread::sleep(Duration::from_micros(300));
        }
        l.take();
        let mut per = [0u64; 14];
        for x in l.ev("pp1_try") { per[(x["slot"].as_u64().unwrap() - S0 - 1) as usize] += 1; }
        (mine, theirs, l.l.n.skips.clone(), per)
    };
    let sum = |v: &[u64; 3]| v.iter().sum::<u64>();
    let show = |what: &str, r: &([u64; 3], [u64; 3], BTreeMap<&'static str, u64>, [u64; 14])| println!("LANES {what}: P32 {:?} = {} of 140, plan {:?} = {} of 196 | P32 not sent {:?} | P32 by slot {:?}", r.0, sum(&r.0), r.1, sum(&r.1), r.2, r.3);
    let a = run(Some(1), None, 0.5); show("P32 alone, reserve 0.5", &a);
    let b = run(None, Some(1), 0.5); show("the plan alone", &b);
    let c = run(Some(1), Some(1), 0.5); show("both from the start, reserve 0.5", &c);
    let d = run(Some(1), Some(6), 0.5); show("P32 first, the plan 5 slots later, reserve 0.5", &d);
    let e = run(Some(6), Some(1), 0.5); show("the plan first, P32 5 slots later, reserve 0.5", &e);
    let f = run(Some(1), Some(1), 0.0); show("both from the start, reserve 0 (P32 gives nothing up)", &f);
    let g = run(Some(1), None, 0.2); show("P32 alone, reserve 0.2", &g);
    // never more than the lanes allow, together
    for r in [&a, &b, &c, &d, &e, &f, &g] { assert!((0..3).all(|k| r.0[k] + r.1[k] <= 2 * 65) && sum(&r.0) + sum(&r.1) <= 4 * 65); }
    // P32 alone never takes a lane past its reserve; with the plan already running it gets next to nothing and takes next to nothing from it
    assert!(a.0[1] <= 33 && a.2["lane_reserve"] > 0, "{a:?}");
    assert!(sum(&e.1) + 6 >= sum(&b.1) && sum(&e.0) <= 10, "{e:?} against {b:?}");
    assert!(sum(&f.1) < sum(&c.1), "the reserve is what protects the plan");
}

/// lanes with a limit a second and no queue, as the pre-send lanes have
fn limited(v: &[(&str, u32)]) -> Arc<send::Paths> {
    let v: Vec<arbx::config::SendPath> = v.iter().map(|(n, r)| toml::from_str(&format!("name = \"{n}\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\nmax_per_sec = {r}\n")).unwrap()).collect();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(send::Paths::new(&v, send::PathsOpts::default(), arbx::rec::Rec::off(), false)).unwrap().0
}
fn drain(ps: &send::Paths, lane: &str) -> u64 { let p = &ps.list[ps.index(lane).unwrap()]; let mut n = 0; while p.fast_budget() { n += 1; } n }
/// a filled position on lanes "a" (40 a second) and "b" (20), its sale due in slot S0 + 5
fn held() -> (L, Arc<send::Paths>) {
    let mut l = L::new(r#", "pp1_lanes": [{"lane": "a", "cu_price": 25000}], "pp1_sell_lanes": [{"lane": "a", "cu_price": 25000}, {"lane": "b", "cu_price": 25000}]"#);
    let ps = limited(&[("a", 40), ("b", 20)]);
    l.l.wire = Wire::Test(ps.clone(), Vec::new());
    l.on(S0 + 1, true);
    l.go(S0 + 1, 10);
    assert!(!l.sent().is_empty());
    l.fill(0, S0 + 1);
    (l, ps)
}

/// A SALE NEXT TO FULL LANES: a copy whose lane is full is said not to be sent (it never disappears); with every lane full the sale waits as the
/// SAME try and leaves at the first step with room; three slots without room count as a failed sale
#[test]
fn dip95_live_sale_waits_for_a_lane() {
    locks!();
    // one lane of two full: the other one takes the sale, the full one is named
    let (mut l, ps) = held();
    let n0 = l.sent().len();
    assert!(drain(&ps, "a") > 0);
    l.go(S0 + 5, 20);
    assert_eq!(l.sent().len(), n0 + 1); assert_eq!(l.sent()[n0].0, "b");
    { let e = l.ev("pp1_exit"); let x = e.iter().find(|x| x["what"] == "sell").unwrap(); assert_eq!((x["sends"][0]["not_sent"].as_str(), x["try"].as_u64(), x["waited_ms"].as_f64()), (Some("lane_rate"), Some(1), Some(0.0))); assert!(x["sends"][1]["sig"].is_string()); }
    // both full: nothing leaves, one record; then room: the same try leaves, both copies
    let (mut l, ps) = held();
    let n0 = l.sent().len();
    drain(&ps, "a"); drain(&ps, "b");
    l.go(S0 + 5, 100);
    assert_eq!(l.sent().len(), n0);
    assert_eq!(l.ev("pp1_exit").iter().filter(|x| x["what"] == "sell_waits").count(), 1);
    assert_eq!((l.l.n.sell_fail, l.skips("sell_waits")), (0, 1));
    std::thread::sleep(Duration::from_millis(1_005));
    l.go(S0 + 5, 104);
    assert_eq!(l.sent().len(), n0 + 2);
    { let e = l.ev("pp1_exit"); let x = e.iter().find(|x| x["what"] == "sell").unwrap(); assert_eq!(x["try"], 1); assert!(x["waited_ms"].as_f64().unwrap() > 50.0, "{x}"); }
    l.go(S0 + 5, 120);
    assert_eq!(l.sent().len(), n0 + 2, "once");
}

/// full for good (the test's slots pass faster than the lanes' second): each three slots are a failed sale = the arm goes back to log; and the run
/// can still end: the position is called out, not waited for
#[test]
fn dip95_live_sale_no_lane_for_good() {
    locks!();
    let (mut l, ps) = held();
    let n0 = l.sent().len();
    let mut full = |l: &mut L, slot: u64| { while l.clock < slot { drain(&ps, "a"); drain(&ps, "b"); let t = l.now + 40 * MS; l.go(S0 + (t - T0) / (SLOT * MS), ((t - T0) % (SLOT * MS)) / MS); } };
    full(&mut l, S0 + 15);
    assert_eq!(l.sent().len(), n0);
    assert_eq!(l.l.sh.budget.lock().unwrap().as_deref(), Some("sell_fail"));
    l.l.sh.stop.store(true, Ordering::SeqCst);
    full(&mut l, S0 + 90);
    assert!(l.l.pos.is_empty(), "given up");
    assert_eq!(l.ev("pp1_position").last().unwrap()["exit"], "UNSOLD");
    assert_eq!(l.sent().len(), n0);
}

/// THE SALE AGAINST A RUNNING 14-TRY PLAN, in real time on the real budgets: how long it waits. Prints the number for BUILD.md
#[test]
fn dip95_live_sale_next_to_a_plan() {
    locks!();
    const F: &str = "flashblock-ps"; const S: &str = "speedlanding-ps"; const A: &str = "astralane-ps";
    let order = [F, S, F, F, S, F, F, S, F, F, S, F, F, A];
    let run = |sell: &[&str]| -> Vec<f64> {
        let mut w = Vec::new();
        for k in 0..6u64 {
            let ps = limited(&[(F, 40), (S, 20), (A, 5)]);
            let lanes: Vec<String> = sell.iter().map(|n| format!("{{\"lane\": \"{n}\", \"cu_price\": 25000}}")).collect();
            let mut l = L::new(&format!(r#", "pp1_lanes": [{{"lane": "{F}", "cu_price": 25000}}], "pp1_sell_lanes": [{}]"#, lanes.join(",")));
            l.l.wire = Wire::Test(ps.clone(), Vec::new());
            l.on(S0 + 1, true); l.go(S0 + 1, 10); l.fill(0, S0 + 1);
            let (t0, mut next, base, due, n0) = (Instant::now(), 0u64, l.now, 1_300 + k * 37, l.sent().len());
            // the clock of the test stands before the sale until the plan has run for `due` ms
            let clock = l.clock;
            while l.sent().len() == n0 && t0.elapsed() < Duration::from_secs(4) {
                let dt = t0.elapsed().as_nanos() as u64;
                while dt >= next * 216 * MS / 14 { let i = (next % 14) as usize; next += 1; let _ = (0..14).map(|d| order[(i + d) % 14]).any(|x| ps.list[ps.index(x).unwrap()].fast_budget()); }
                l.l.step(base + dt, if dt < due * MS { clock } else { S0 + 5 });
                std::thread::sleep(Duration::from_micros(300));
            }
            l.take();
            let e = l.ev("pp1_exit"); let x = e.iter().find(|x| x["what"] == "sell").expect("the sale left");
            assert_eq!(x["try"], 1);
            w.push(x["waited_ms"].as_f64().unwrap());
        }
        w.sort_by(|a, b| a.partial_cmp(b).unwrap());
        w
    };
    for (n, v) in [("flashblock only", vec![F]), ("flashblock + speedlanding", vec![F, S])] {
        let w = run(&v);
        println!("SALE next to a running 14-try plan, sale lanes {n}: waits ms {w:?}");
        assert!(w[5] < 250.0, "{n}: {w:?}");
    }
}
