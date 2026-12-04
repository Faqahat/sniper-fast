// ===================================================================================================================
// dip62s tests on the pre-send side (pslive): the ONE-POSITION RULE from the other direction and the LR1 blocklist rule, on the real
// probe (PsLive::for_test). An LR1 position sits in the regular book `open`, which dipmode hands to the pre-send arms as
// `reactive_open` (|m| open.contains_key(m)): with it on the token a T2 trigger does not arm ("reactive_position"); a pre-send window
// armed on a token blocks an LR1 buy (blocks_reactive "presend_armed"); the LR1 blocklist check (reg_blocklisted with the trigger's
// buyer) hits a listed buyer, a listed holder >= the threshold, and nothing else.
// ===================================================================================================================
use super::*;
use arbx::dip::{CreateEvent, TradeEvent};

const USER: Pk = [0x5Au8; 32];
const CREATOR: Pk = [0xC1u8; 32];
const S: u64 = 1_000_000_000;

fn args(extra: &[&str]) -> Vec<String> {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    a
}
fn cfg(extra: &[&str]) -> Result<Option<Cfg>> { Cfg::from_argv(&args(extra), &arbx::presend::Params::default(), true, 1_000_000_000) }
fn pct(x: f64) -> u64 { (x / 100.0 * pl::SUPPLY) as u64 }
fn w(k: u8) -> Pk { let mut x = [k; 32]; x[31] = 0x62; x }
fn list(tag: &str, ws: &[Pk]) -> String {
    let p = std::env::temp_dir().join(format!("dip62s-bl-{}-{tag}.json", std::process::id()));
    std::fs::write(&p, serde_json::json!({"version": 1, "wallets": ws.iter().map(|k| serde_json::json!({"w": b58(k), "why": "test"})).collect::<Vec<_>>()}).to_string()).unwrap();
    p.to_string_lossy().to_string()
}
struct Tk { mint: Pk, v: u64, t: u64, launch: Launch }
impl Tk {
    fn new(k: u8) -> Tk { let mint = [k; 32]; Tk { mint, v: 30 * S, t: 1_073_000_000_000_000, launch: snipe_build::launch_from_target(mint, CREATOR) } }
    fn buy(&mut self, user: Pk, sol: u64) -> TradeEvent {
        let q = (self.t as u128 * sol as u128 / (self.v + sol) as u128) as u64;
        self.v += sol; self.t -= q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: true, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    fn buy_tok(&mut self, user: Pk, q: u64) -> TradeEvent {
        let sol = ((self.v as u128 * q as u128).div_ceil((self.t - q) as u128)) as u64;
        self.v += sol; self.t -= q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: true, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    fn create(&self) -> CreateEvent { CreateEvent { mint: self.mint, bonding_curve: self.launch.bonding_curve, user: CREATOR, creator: CREATOR } }
}
/// `open`: the mints with a position in the regular book (an LR1 position is one)
struct Ctx { p: PsLive, orx: crossbeam_channel::Receiver<Out>, launches: Vec<Launch>, recs: Vec<serde_json::Value>, open: Vec<Pk> }
impl Ctx {
    fn new(extra: &[&str]) -> Ctx { let (p, _a, orx) = PsLive::for_test(cfg(extra).unwrap().unwrap(), USER); Ctx { p, orx, launches: Vec::new(), recs: Vec::new(), open: Vec::new() } }
    fn tx(&mut self, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x62;
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true),
            tx: arbx::tx::Tx { sig, keys: vec![[0x77; 32]], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        let ls = self.launches.clone();
        let open = self.open.clone();
        self.p.on_arrival(&a, slot);
        // as dipmode: the regular book's positions are the reactive positions
        self.p.reactive_open(open.len());
        self.p.on_exec(&a, &x, slot, move |m: &Pk| ls.iter().find(|l| l.mint == *m).cloned(), &|m| open.contains(m), None);
        for o in self.orx.try_iter() { if let Out::Rec(v) = o { self.recs.push(v); } }
    }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    /// T2 (dip36's scenario): a token created at 1000, a holder, others, the whale's 2 SOL buy at 1005 (a trigger)
    fn t2(&mut self, h: Pk, whale: Pk, lr1_on_token: bool) -> Tk {
        let mut tk = Tk::new(0x6A);
        self.launches.push(tk.launch.clone());
        let dev = tk.buy(CREATOR, S / 2);
        self.tx(1000, 1, vec![dev], vec![tk.create()]);
        // an LR1 buy in the create slot: from here the token has a position in the regular book
        if lr1_on_token { self.open.push(tk.mint); }
        let e = tk.buy_tok(h, pct(2.0));
        self.tx(1001, 2, vec![e], vec![]);
        let e = tk.buy(w(0x11), S / 10);
        self.tx(1003, 2, vec![e], vec![]);
        let e = tk.buy(whale, 2 * S);
        self.tx(1005, 50, vec![e], vec![]);
        tk
    }
}

/// an LR1 position on the token: the pre-send T2 arm does not arm ("reactive_position"); without it: armed, and the armed window then
/// blocks an LR1 buy on the token (blocks_reactive)
#[test]
fn dip62s_one_position_both_ways_with_presend() {
    let (h, whale) = (w(0x41), w(0xEE));
    let mut c0 = Ctx::new(&[]);
    let tk = c0.t2(h, whale, false);
    assert_eq!(c0.ev("presend_live_arm").len(), 1, "{:?}", c0.recs.iter().map(|r| r["ev"].clone()).collect::<Vec<_>>());
    assert_eq!(c0.p.blocks_reactive(&tk.mint), Some("presend_armed"), "a pre-send window armed on the token blocks an LR1 buy");
    assert_eq!(c0.p.blocks_reactive(&[0x99; 32]), None, "another token: free");
    let mut c = Ctx::new(&[]);
    c.t2(h, whale, true);
    assert!(c.ev("presend_live_arm").is_empty() && c.p.armed.is_empty(), "an LR1 position on the token: no pre-send arm");
    let skip = c.ev("presend_live_skip");
    assert!(skip.iter().any(|r| r["why"] == "reactive_position"), "{skip:?}");
}

/// the LR1 blocklist rule (reg_blocklisted with the trigger's buyer, the pre-send arms' bl_hit): a listed trigger buyer, a listed holder
/// >= the threshold, a listed launcher -> blocked; nobody listed -> free; no list -> free
#[test]
fn dip62s_lr1_blocklist_rule() {
    let (h, buyer) = (w(0x41), w(0xB0));
    let mint = [0x6A; 32];
    // no list: never
    let mut c = Ctx::new(&[]);
    c.t2(h, w(0xEE), false);
    assert!(!c.p.reg_blocklisted(&mint, &buyer));
    // the trigger's buyer listed
    let p = list("buyer", &[buyer]);
    let mut c = Ctx::new(&["--presend-live-blocklist", &p]);
    c.t2(h, w(0xEE), false);
    assert!(c.p.reg_blocklisted(&mint, &buyer));
    assert!(!c.p.reg_blocklisted(&mint, &w(0x01)), "another buyer, nobody listed holds");
    // a listed holder (2% < 3%: not a hit; at a 1.5% threshold: a hit)
    let p = list("holder", &[h]);
    let mut c = Ctx::new(&["--presend-live-blocklist", &p]);
    c.t2(h, w(0xEE), false);
    assert!(!c.p.reg_blocklisted(&mint, &buyer));
    let mut c = Ctx::new(&["--presend-live-blocklist", &p, "--presend-live-blocklist-pct", "1.5"]);
    c.t2(h, w(0xEE), false);
    assert!(c.p.reg_blocklisted(&mint, &buyer));
}
