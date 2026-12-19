// ===================================================================================================================
// dip80 THE REACTIVE LWR3 TWIN LANDING TEST: the engine side (the keys and the pure rules: rtwinctl.rs; spec
// ~/sniper-handoff/dip80/SPEC_reactive_twin.md; the hand-off START_dip80.md).
//   * THE WALLET: the test's OWN wallet (rtwin_wallet: a solana-keygen JSON, mode 0600, never the trading wallet), its durable-nonce
//     accounts (rtwin_nonces; authority = that wallet; checked on chain, then their own refresher as the trading wallet's pool), its own
//     budget file (rtwin_budget: the spend across runs). Loaded on a task when the test is on (log or live) and its paths change; a bad
//     load is said aloud and keeps the test from sending. A second Fast (fastfire::Fast::twin_fast) signs for it on the SAME send paths.
//   * PER ACCEPTED LWR3 PICK (lwr3ctl::on_pick calls on_pick here after LWR3's own decision): the cell (L / F / P by rtwin_cells), the write
//     order (a coin flip), the two recipes (rtwinctl::recipes), the lanes (A = the run's route for the trigger slot minus rtwin_drop; B-lanes
//     = A + the client's test lanes that are built, rested (rtwin_lane_gap_ms) and not yielding); the gate (rtwinctl::gate_why); log: the
//     plan only (rtwin_plan); live: two prepares on two nonce accounts (each twin: one variant per tip family, every copy the same nonce),
//     then the two fires back to back from this thread, then the records, the timing records (Pend "rtwin": the acks per lane with
//     --log-route-headers, the feeds' first sightings), the land polls.
//   * LANDINGS: the executed feed (our twin wallet's TradeEvent: slot, block index, tokens; a failed twin: the failed-tx side channel of the
//     second watched payer) or the land poll (signature statuses). A landed twin is SOLD (sell_until_zero, the run's sell path; the twin
//     wallet's whole token account) rtwin_exit slots after its landing; one sell at a time per pair (both twins share the wallet's token
//     account: a sell takes whatever landed by then, a later landing gets its own).
//   * THE PAIR closes when both twins are resolved and sold: rtwin_pair (cell, order, leader, both twins' landing / block index / unseen /
//     spill / own-twin signature / lanes / tips / fees, the round trip, the spend); the budget file is written; the hard stop and the
//     stop-and-read marker are checked (rtwinctl::stop_why) and the wallet's balance is read again (the balance check).
// NOTHING of this runs while no "rtwin*" key was in the control file (one Option test per executed trade / failed tx once loaded).
// ===================================================================================================================
use super::rtwinctl::{self as rc, Budget, Cell, Gate, Out, Recipe};
use super::*;
use std::collections::{BTreeMap, VecDeque};

/// what reaches the event loop for the test (Msg::Rt)
pub enum RtMsg {
    /// a twin's land poll (its twin id)
    Land(u64, Landed),
    /// a pair's sell loop ended (the pair id)
    Sold(u64, SellOut),
    /// the wallet / nonces load finished
    Loaded(Box<std::result::Result<Loaded, String>>),
    /// a balance read of the test wallet (lamports)
    Bal(std::result::Result<u64, String>),
}

/// a finished wallet load: the key, the nonce accounts (key, value) checked on chain at `slot`, the balance, the paths it came from
pub struct Loaded { pub key: SigningKey, pub user: Pk, pub accts: Vec<(Pk, [u8; 32])>, pub slot: u64, pub bal: u64, pub wal: String, pub nonces: String }

/// the loaded wallet
pub struct Wal {
    pub key: Arc<SigningKey>, pub user: Pk, pub fast: Option<&'static fastfire::Fast>, pub pool: Arc<noncefan::Pool>, pub wal: String, pub nonces: String,
    stop: Arc<AtomicBool>,
}

/// the solana-keygen JSON keypair (64 numbers: secret then public) of a file that only its owner can read (mode & 0o077 == 0) (pure on the bytes
/// and the mode)
pub fn parse_keypair(bytes: &[u8], mode: Option<u32>) -> std::result::Result<SigningKey, String> {
    if let Some(m) = mode { if m & 0o077 != 0 { return Err(format!("mode {:o}: group / others can read it (chmod 600)", m & 0o777)); } }
    let v: Vec<u64> = serde_json::from_slice(bytes).map_err(|_| "not a solana-keygen JSON keypair (an array of 64 numbers)".to_string())?;
    if v.len() != 64 || v.iter().any(|x| *x > 255) { return Err(format!("{} numbers: not a 64-byte keypair", v.len())); }
    let b: Vec<u8> = v.iter().map(|x| *x as u8).collect();
    let key = SigningKey::from_bytes(b[..32].try_into().unwrap());
    if key.verifying_key().as_bytes()[..] != b[32..] { return Err("its public half does not match its secret".into()); }
    Ok(key)
}

/// one twin of a pair
pub struct Side {
    pub recipe: Recipe, pub twin_id: u64, pub nonce: Pk, pub prep_id: u64, pub sig: String, pub vars: Vec<Var>, pub fan: Vec<String>, pub bytes: usize,
    pub deadline: Option<u64>, pub t_fire: u64, pub writes: serde_json::Value,
    /// its landing (slot, block index, feed time), ok, how it was seen, its error, tokens, its fee, the variant that landed
    pub land: Option<(u64, Option<u64>, Option<u64>)>, pub ok: Option<bool>, pub via: &'static str, pub err: Option<String>, pub tokens: u64, pub fee: Option<u64>,
    pub landed: Option<usize>,
    /// the land poll answered; a sell took its tokens
    pub polled: bool, pub covered: bool,
}
impl Side {
    fn resolved(&self) -> bool { self.polled || self.land.is_some() }
    fn landed_ok(&self) -> bool { self.ok == Some(true) && self.land.is_some() }
    fn tip_paid(&self) -> u64 { if self.landed_ok() { self.landed.and_then(|i| self.vars.get(i)).map_or(0, |v| v.tip) } else { 0 } }
    fn fee_paid(&self) -> u64 { if self.land.is_some() { self.fee.unwrap_or_else(|| self.recipe.total_fee()) } else { 0 } }
}

/// one pair (two twins on one trigger)
pub struct Pair {
    pub id: u64, pub lwr3_id: u64, pub mint: Pk, pub launch: Launch, pub cell: Cell, pub first: usize, pub trig: (String, u64, u64, u64), pub leader: String, pub client: String,
    pub next_client: String, pub size: u64, pub quote: u64, pub min_out: u64, pub worst: u64, pub t_fire: u64, pub fired_at: Instant, pub sides: [Side; 2],
    pub sell_inflight: bool, pub sells: Vec<serde_json::Value>, pub sell_sol: u64, pub sell_fee: u64, pub sold_at: Option<Instant>, pub unsold: bool,
    pub shadow: serde_json::Value, pub bal_before: Option<u64>, pub skipped: Vec<(String, &'static str)>,
}

#[derive(Default)]
pub struct Counts {
    pub picks: u64, pub planned: u64, pub fired: u64, pub closed: u64, pub gated: BTreeMap<&'static str, u64>, pub cells: BTreeMap<&'static str, u64>,
    /// per side A / B: [landed ok, landed failed, unseen]
    pub side: [[u64; 3]; 2], pub spill: [u64; 2], pub a_first: u64, pub b_first: u64, pub same_slot: u64,
    pub lane_sent: BTreeMap<String, u64>, pub lane_landed: BTreeMap<String, u64>, pub lane_skips: BTreeMap<String, u64>, pub unsold: u64, pub prep_failed: u64,
}

pub struct Rtwin {
    pub c: rc::RtCtl,
    main_user: Pk,
    pub wal: Option<Wal>,
    load_for: Option<(String, String)>, loading: bool, pub load_err: Option<String>, load_after: Option<Instant>,
    pub budget: Option<Budget>, budget_path: Option<String>, pub budget_err: Option<String>,
    pub pairs: BTreeMap<u64, Pair>, by_sig: HashMap<[u8; 64], (u64, usize, usize)>, by_twin: HashMap<u64, (u64, usize)>,
    next_id: u64, hour: VecDeque<u64>, lane_last: HashMap<String, Instant>,
    bal_at: Option<Instant>, bal_asked: bool, pub bal: Option<u64>,
    /// the run's send path (the sells: sell_until_zero sends through the run's sell path)
    path: Option<Arc<send::Path>>,
    pub n: Counts,
    /// dip83: each open pair's token tape (p0::Row), kept only once a PATH0 key was in the file (the rtwin_contest record); else empty
    tapes: HashMap<u64, Vec<super::p0::Row>>,
}

impl Rtwin {
    pub fn new(can_send: bool, cap: u64, main_user: Pk, ctl: Option<String>) -> Rtwin {
        Rtwin { c: rc::RtCtl::new(can_send, cap, ctl), main_user, wal: None, load_for: None, loading: false, load_err: None, load_after: None, budget: None, budget_path: None, budget_err: None,
            pairs: BTreeMap::new(), by_sig: HashMap::new(), by_twin: HashMap::new(), next_id: 0, hour: VecDeque::new(), lane_last: HashMap::new(), bal_at: None,
            bal_asked: false, bal: None, path: None, n: Counts::default(), tapes: HashMap::new() }
    }
    #[inline]
    pub fn on(&self) -> bool { self.c.on() }
    /// the test wallet (once loaded): its trades on the executed feed are the twins'
    #[inline]
    pub fn user(&self) -> Option<Pk> { self.wal.as_ref().map(|w| w.user) }
    /// a signature of a twin in flight (or of a closed pair: a late landing is still counted)
    #[inline]
    pub fn watching(&self, sig: &[u8; 64]) -> bool { !self.by_sig.is_empty() && self.by_sig.contains_key(sig) }
    pub fn open_pairs(&self) -> u32 { self.pairs.len() as u32 }
    /// a fired pair: its twins' signatures and ids are watched (the feed's landings, the land polls)
    pub fn add_pair(&mut self, p: Pair) {
        for (s, x) in p.sides.iter().enumerate() {
            for (vi, v) in x.vars.iter().enumerate() { self.by_sig.insert(v.sig_b, (p.id, s, vi)); }
            self.by_twin.insert(x.twin_id, (p.id, s));
        }
        self.pairs.insert(p.id, p);
    }
    /// dip80 tests: a budget book and its file, as a load gives them
    #[cfg(test)]
    pub fn test_budget(&mut self, b: Budget, path: Option<String>) { self.budget = Some(b); self.budget_path = path; }
    /// dip80 tests: the closes and the stop checks (closes is the tick's)
    #[cfg(test)]
    pub fn test_closes(&mut self, rpc: &Arc<rpc::Rpc>, mtx: &tokio::sync::mpsc::UnboundedSender<Msg>, log: &DipLog) -> Vec<Out> { self.closes(rpc, mtx, log) }
    /// the wallet, its nonces, the budget file and (live) the twin Fast + the slot guard: the test can send
    pub fn ready(&self) -> bool { self.wal.as_ref().is_some_and(|w| w.fast.is_some()) && self.budget.is_some() && SLOT_GUARD.get().is_some() }
    fn reserved(&self) -> u64 { self.pairs.values().map(|p| p.worst).sum() }
    fn spent(&self) -> i64 { self.budget.as_ref().map_or(0, |b| b.spent) }

    // ---- the control file, the wallet load, the balance, the exits (the event loop, every iteration; cheap when nothing is due) ----
    #[allow(clippy::too_many_arguments)]
    pub fn tick(&mut self, slot_now: u64, rpc: &Arc<rpc::Rpc>, path: &Arc<send::Path>, mtx: &tokio::sync::mpsc::UnboundedSender<Msg>, log: &DipLog) -> Vec<Out> {
        let mut out = self.c.check(false);
        if !self.c.on() && self.pairs.is_empty() { return out; }
        if self.path.is_none() { self.path = Some(path.clone()); }
        // the wallet: (re)load when its paths changed (one load at a time; a failed load is tried again every 30 s; never while a pair of
        // the loaded wallet is open: its sells sign with it)
        let want = (self.c.k.wallet.clone(), self.c.k.nonces.clone());
        if self.c.on() && !self.loading && self.load_for.as_ref() != Some(&want) && (self.wal.is_none() || self.pairs.is_empty())
            && self.load_after.is_none_or(|t| Instant::now() >= t) {
            self.load_for = Some(want.clone());
            self.loading = true;
            spawn_load(want.0, want.1, self.main_user, rpc.clone(), mtx.clone());
        }
        // the budget file follows its key (a new path is read at once; the wallet must match)
        if self.wal.is_some() && self.budget_path.as_deref() != Some(self.c.k.budget.as_str()) { self.load_budget(log); }
        // the balance: every 30 s while on with a wallet
        if self.c.on() && !self.bal_asked && self.bal_at.is_none_or(|t| t.elapsed() > Duration::from_secs(30)) {
            if let Some(w) = &self.wal { self.bal_asked = true; spawn_bal(w.user, rpc.clone(), mtx.clone()); }
        }
        // the exits and the closes
        self.exits(slot_now, rpc, path, mtx, log);
        out.extend(self.closes(rpc, mtx, log));
        // a stop the budget calls for (also when it was already over at the load)
        if self.c.live() { out.extend(self.stop_check()); }
        out
    }

    fn stop_check(&mut self) -> Vec<Out> {
        let Some(b) = self.budget.as_ref() else { return Vec::new() };
        let Some((why, what)) = rc::stop_why(b, &self.c.k) else { return Vec::new() };
        let st = b.json();
        let o = self.c.stop(why, what, st);
        if !o.is_empty() { if let Some(b) = self.budget.as_mut() { b.stop = Some(why.to_string()); } self.save_budget(); }
        o
    }

    fn load_budget(&mut self, log: &DipLog) {
        let Some(w) = self.wal.as_ref() else { return };
        let p = self.c.k.budget.clone();
        self.budget_path = Some(p.clone());
        let user = b58(&w.user);
        let now_s = arbx::feeds::clock::now_ns() / 1_000_000_000;
        let got = match std::fs::read(&p) {
            Ok(b) => Budget::from_json(&b).and_then(|b| if b.wallet == user { Ok(b) } else { Err(format!("it is the budget of wallet {}, not of the test wallet {user}", b.wallet)) }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Budget::new(&user, now_s)),
            Err(e) => Err(format!("read: {e}")),
        };
        match got {
            Ok(mut b) => {
                if b.start_bal.is_none() { b.start_bal = self.bal; }
                if self.bal.is_some() { b.last_bal = self.bal; }
                log.w(serde_json::json!({"ev": "rtwin_budget", "ok": true, "path": p, "budget": b.json(), "t": arbx::feeds::clock::now_ns()}));
                eprintln!("  RTWIN BUDGET {p}: pairs {} spent {:+.4} SOL (cap {:.2}), balance drop {:+.4}{}", b.pairs, b.spent as f64 / 1e9, self.c.k.loss_cap as f64 / 1e9,
                    b.bal_drop() as f64 / 1e9, b.stop.as_ref().map(|s| format!(" | STOPPED before: {s}")).unwrap_or_default());
                self.budget = Some(b); self.budget_err = None;
                self.save_budget();
            }
            Err(e) => {
                log.w(serde_json::json!({"ev": "rtwin_budget", "ok": false, "path": p, "err": e, "t": arbx::feeds::clock::now_ns()}));
                eprintln!("  RTWIN BUDGET {p} REFUSED ({e}): the test cannot send");
                self.budget = None; self.budget_err = Some(e);
            }
        }
    }

    /// the budget file, whole (tmp + rename); an error is said, the test goes on with its in-memory book
    fn save_budget(&mut self) {
        let (Some(b), Some(p)) = (self.budget.as_mut(), self.budget_path.as_ref()) else { return };
        b.updated = arbx::feeds::clock::now_ns() / 1_000_000_000;
        let tmp = format!("{p}.tmp");
        let r = serde_json::to_vec_pretty(&b.json()).map_err(|e| e.to_string())
            .and_then(|by| std::fs::write(&tmp, by).map_err(|e| e.to_string())).and_then(|_| std::fs::rename(&tmp, p).map_err(|e| e.to_string()));
        if let Err(e) = r { eprintln!("  RTWIN BUDGET {p} NOT written ({e})"); self.budget_err = Some(format!("write: {e}")); }
    }

    // ---- messages ------------------------------------------------------------------------------------------------------------------
    pub fn on_msg(&mut self, m: RtMsg, rpc: &Arc<rpc::Rpc>, stop: &Arc<AtomicBool>, log: &DipLog) -> Vec<Out> {
        match m {
            RtMsg::Loaded(r) => { self.loading = false; self.on_loaded(*r, rpc, stop, log); Vec::new() }
            RtMsg::Bal(r) => {
                self.bal_asked = false; self.bal_at = Some(Instant::now());
                match r {
                    Ok(b) => {
                        self.bal = Some(b);
                        if let Some(bd) = self.budget.as_mut() { if bd.start_bal.is_none() { bd.start_bal = Some(b); } bd.last_bal = Some(b); }
                        log.w(serde_json::json!({"ev": "rtwin_balance", "bal": b, "drop": self.budget.as_ref().map(|x| x.bal_drop()), "t": arbx::feeds::clock::now_ns()}));
                        self.save_budget();
                        if self.c.live() { self.stop_check() } else { Vec::new() }
                    }
                    Err(e) => { eprintln!("  RTWIN balance read failed ({e}): kept {:?}", self.bal); Vec::new() }
                }
            }
            RtMsg::Land(tid, l) => { self.on_land(tid, l, log); Vec::new() }
            RtMsg::Sold(pid, o) => self.on_sold(pid, o, rpc, log),
        }
    }

    fn on_loaded(&mut self, r: std::result::Result<Loaded, String>, rpc: &Arc<rpc::Rpc>, stop: &Arc<AtomicBool>, log: &DipLog) {
        let now = arbx::feeds::clock::now_ns();
        match r {
            Err(e) => {
                // said once per new error (the retry every 30 s stays quiet while the error is the same)
                if self.load_err.as_ref() != Some(&e) {
                    log.w(serde_json::json!({"ev": "rtwin_wallet", "ok": false, "err": e, "wallet_file": self.c.k.wallet, "nonce_file": self.c.k.nonces, "t": now}));
                    eprintln!("  RTWIN WALLET NOT loaded ({e}): {} (tried again every 30 s)", if self.wal.is_some() { "the old one stays" } else { "the test cannot send" });
                }
                self.load_err = Some(e);
                // the same paths are read again in 30 s (a file fixed in place, an RPC hiccup)
                self.load_for = None;
                self.load_after = Some(Instant::now() + Duration::from_secs(30));
            }
            Ok(l) => {
                if let Some(old) = self.wal.take() { old.stop.store(true, Ordering::SeqCst); }
                let pool = Arc::new(noncefan::Pool::new(&l.accts));
                let st = Arc::new(AtomicBool::new(false));
                // the refresher stops with the run or when another wallet / nonce file replaces this one
                let (st2, run) = (st.clone(), stop.clone());
                tokio::spawn(async move { while !st2.load(Ordering::Relaxed) && !run.load(Ordering::Relaxed) { tokio::time::sleep(Duration::from_millis(500)).await; } st2.store(true, Ordering::SeqCst); });
                noncefan::start_refresher(pool.clone(), rpc.clone(), l.user, st.clone());
                let fast = fastfire::get().map(|f| &*Box::leak(Box::new(f.twin_fast(&l.key, l.user))));
                arbx::feeds::own_fail_watch2(l.user);
                if arbx::feeds::OWN_FAIL_PAYER2.get() != Some(&l.user) { eprintln!("  RTWIN: the failed-tx side channel watches another wallet already (a wallet change in this run): failed twins are seen by their land poll only"); }
                self.bal = Some(l.bal);
                log.w(serde_json::json!({"ev": "rtwin_wallet", "ok": true, "wallet": b58(&l.user), "wallet_file": l.wal, "nonce_file": l.nonces, "nonces": l.accts.len(),
                    "checked_slot": l.slot, "bal": l.bal, "fast": fast.is_some(), "slot_guard": SLOT_GUARD.get().is_some(), "t": now}));
                eprintln!("  RTWIN WALLET loaded: {} ({:.4} SOL) | {} durable-nonce account(s) of it from {} (checked at slot {}) | {}{}", b58(&l.user), l.bal as f64 / 1e9,
                    l.accts.len(), l.nonces, l.slot, if fast.is_some() { "signs on the run's send paths" } else { "NO FAST path in this run: plans only" },
                    if SLOT_GUARD.get().is_none() { " | NO slot guard (--buy-max-slot-delta): plans only" } else { "" });
                self.wal = Some(Wal { key: Arc::new(l.key), user: l.user, fast, pool, wal: l.wal, nonces: l.nonces, stop: st });
                self.load_err = None;
                self.budget_path = None;
                self.load_budget(log);
            }
        }
    }

    // ---- the executed feed ---------------------------------------------------------------------------------------------------------
    /// a TradeEvent of the test wallet: a twin's buy (by its signature) or a pair's sell (by the mint)
    #[allow(clippy::too_many_arguments)]
    pub fn on_trade(&mut self, sig: &[u8; 64], mint: &Pk, buy: bool, slot: u64, idx: u64, t_rx: u64, tok: u64, sol: u64, fee: u64, log: &DipLog) {
        if buy {
            let Some(&(pid, s, vi)) = self.by_sig.get(sig) else { return };
            let Some(p) = self.pairs.get_mut(&pid) else {
                log.w(serde_json::json!({"ev": "rtwin_late", "pair": pid, "side": side_name(s), "sig": bs58::encode(sig).into_string(), "slot": slot, "ok": true, "t": t_rx}));
                return;
            };
            let side = &mut p.sides[s];
            if side.land.is_some() { return; }
            side.land = Some((slot, Some(idx), Some(t_rx))); side.ok = Some(true); side.via = "exec"; side.tokens = tok; side.fee = Some(fee); side.landed = Some(vi);
            log.w(land_rec(p, s, Some(sol)));
            land_line(p, s);
        } else {
            let Some(p) = self.pairs.values_mut().find(|p| p.mint == *mint) else { return };
            p.sell_sol += sol; p.sell_fee += fee;
            log.w(serde_json::json!({"ev": "rtwin_sell_land", "pair": p.id, "mint": b58(mint), "sig": bs58::encode(sig).into_string(), "slot": slot, "idx": idx, "sol": sol, "fee": fee, "t": t_rx}));
        }
    }
    /// the TAPE of a pair's token while the pair is open (every executed OK trade of its mint: who, where in the block, buy / sell, SOL):
    /// the paper side counts the rivals ahead of each twin from it (rtwin_ahead.py; failed rival txs are not on this feed: the analysis
    /// host's tape adds them). One map test per trade while no pair is open
    #[allow(clippy::too_many_arguments)]
    pub fn tape(&mut self, sig: &[u8; 64], mint: &Pk, slot: u64, idx: u64, j: usize, user: &Pk, buy: bool, sol: u64, tok: u64, t_rx: u64, log: &DipLog) {
        let Some(p) = self.pairs.values().find(|p| p.mint == *mint) else { return };
        if slot < p.trig.1 { return; }
        let own = self.wal.as_ref().is_some_and(|w| w.user == *user);
        // dip83: the rows for the rtwin_contest record (only once a PATH0 key was in the file)
        if self.c.p0.used { self.tapes.entry(p.id).or_default().push((slot, idx, buy, own, *user)); }
        log.w(serde_json::json!({"ev": "rtwin_tape", "pair": p.id, "mint": b58(mint), "sig": bs58::encode(sig).into_string(), "slot": slot, "idx": idx, "j": j,
            "user": b58(user), "buy": buy, "sol": sol, "tok": tok, "own": own, "t_rx": t_rx}));
    }
    /// a failed executed tx of a twin (the side channel: its block index, fee, error)
    pub fn on_failed(&mut self, sig: &[u8; 64], slot: u64, log: &DipLog) {
        let Some(&(pid, s, vi)) = self.by_sig.get(sig) else { return };
        let of = arbx::feeds::own_fail_take(sig);
        let Some(p) = self.pairs.get_mut(&pid) else { return };
        let side = &mut p.sides[s];
        if side.land.is_some() { return; }
        side.land = Some((of.as_ref().map_or(slot, |o| o.slot), of.as_ref().map(|o| o.index), None)); side.ok = Some(false); side.via = "exec_fail";
        side.fee = of.as_ref().map(|o| o.fee); side.err = of.map(|o| o.err); side.landed = Some(vi);
        log.w(land_rec(p, s, None));
        land_line(p, s);
    }
    fn on_land(&mut self, tid: u64, l: Landed, log: &DipLog) {
        let Some(&(pid, s)) = self.by_twin.get(&tid) else { return };
        let Some(p) = self.pairs.get_mut(&pid) else { return };
        let side = &mut p.sides[s];
        side.polled = true;
        if side.land.is_some() { return; }
        let vi = bs58::decode(&l.sig).into_vec().ok().and_then(|b| <[u8; 64]>::try_from(b).ok()).and_then(|b| side.vars.iter().position(|v| v.sig_b == b));
        match l.land_slot {
            Some(ls) => {
                side.land = Some((ls, None, None)); side.ok = Some(l.ok); side.via = "rpc_poll"; side.landed = vi.or(Some(0));
                side.err = l.err.as_ref().map(|e| e.to_string());
                side.tokens = l.tokens.unwrap_or(0);
                log.w(land_rec(p, s, None));
                land_line(p, s);
            }
            None => {
                side.err = l.err.as_ref().map(|e| e.to_string());
                log.w(serde_json::json!({"ev": "rtwin_unseen", "pair": pid, "side": side_name(s), "twin_id": tid, "recipe": side.recipe.name, "sig": side.sig,
                    "lanes": side.fan, "variants": side.vars.iter().map(var_json).collect::<Vec<_>>(), "err": side.err, "t": arbx::feeds::clock::now_ns()}));
                eprintln!("  RTWIN {} pair {pid} twin {} ({}) did not land", b58(&p.mint), side_name(s), side.recipe.name);
            }
        }
    }

    // ---- the exits -------------------------------------------------------------------------------------------------------------------
    fn exits(&mut self, slot_now: u64, rpc: &Arc<rpc::Rpc>, path: &Arc<send::Path>, mtx: &tokio::sync::mpsc::UnboundedSender<Msg>, log: &DipLog) {
        let Some(w) = self.wal.as_ref() else { return };
        let exit = self.c.k.exit;
        for p in self.pairs.values_mut() {
            if p.sell_inflight || p.unsold { continue; }
            let due: Vec<usize> = (0..2).filter(|&s| { let x = &p.sides[s]; x.landed_ok() && !x.covered && {
                let ls = x.land.map(|l| l.0).unwrap_or(0);
                slot_now + 1 >= ls + exit || p.fired_at.elapsed() > Duration::from_millis(exit * 400 + 3_000) } }).collect();
            if due.is_empty() { continue; }
            // every landed twin not yet sold (both twins share the wallet's token account: the sell takes them together)
            let take: Vec<usize> = (0..2).filter(|&s| p.sides[s].landed_ok() && !p.sides[s].covered).collect();
            let known: u64 = take.iter().map(|&s| p.sides[s].tokens).sum();
            let all_known = take.iter().all(|&s| p.sides[s].tokens > 0);
            let land_slot = take.iter().filter_map(|&s| p.sides[s].land.map(|l| l.0)).min().unwrap_or(slot_now);
            for &s in &take { p.sides[s].covered = true; }
            p.sell_inflight = true;
            let why = format!("time-limit {} slot(s)", exit);
            log.w(serde_json::json!({"ev": "rtwin_exit", "pair": p.id, "mint": b58(&p.mint), "sides": take.iter().map(|&s| side_name(s)).collect::<Vec<_>>(), "tokens": known,
                "exact": all_known, "slot": slot_now, "land_slot": land_slot, "why": why, "t": arbx::feeds::clock::now_ns()}));
            eprintln!("  RTWIN EXIT {} pair {} ({}) {} tokens slot {slot_now}", b58(&p.mint), p.id, take.iter().map(|&s| side_name(s)).collect::<Vec<_>>().join("+"), known);
            let (key, user, rpc, path, mtx, launch, mint, pid) = (w.key.clone(), w.user, rpc.clone(), path.clone(), mtx.clone(), p.launch.clone(), p.mint, p.id);
            tokio::spawn(async move {
                let ata = pda::ata(&user, &mint, &pda::TOKEN_2022);
                let out = sell_until_zero(&key, user, &rpc, &path, &launch, &ata, (all_known && known > 0).then_some(known), known, land_slot, SellOpts::main()).await;
                let _ = mtx.send(Msg::Rt(RtMsg::Sold(pid, out)));
            });
        }
    }
    fn on_sold(&mut self, pid: u64, o: SellOut, rpc: &Arc<rpc::Rpc>, log: &DipLog) -> Vec<Out> {
        let Some(p) = self.pairs.get_mut(&pid) else { return Vec::new() };
        p.sell_inflight = false;
        p.sold_at = Some(Instant::now());
        let sold = o.sold_at.is_some();
        let r = serde_json::json!({"ev": "rtwin_sell", "pair": pid, "mint": b58(&p.mint), "sold": sold, "sold_at": o.sold_at, "sigs": o.sigs, "attempts": o.attempts,
            "last_qty": o.last_qty, "t": arbx::feeds::clock::now_ns()});
        log.w(r.clone());
        p.sells.push(r);
        if sold { return Vec::new(); }
        // UNSOLD: the background retry keeps selling; the test stops (one open position per twin: nothing new while it holds tokens)
        p.unsold = true;
        self.n.unsold += 1;
        if let (Some(w), Some(path)) = (self.wal.as_ref(), self.path.as_ref()) {
            let ata = pda::ata(&w.user, &p.mint, &pda::TOKEN_2022);
            let land = p.sides.iter().filter_map(|s| s.land.map(|l| l.0)).min().unwrap_or(0);
            spawn_unsold_retry((*w.key).clone(), w.user, (**rpc).clone(), path.clone(), p.launch.clone(), ata, land, o.last_qty, false, None);
        }
        eprintln!("  RTWIN UNSOLD {} pair {pid}: the background retry keeps selling", b58(&p.mint));
        self.c.stop("unsold", format!("pair {pid} {} UNSOLD after its sell loop (the background retry goes on)", b58(&p.mint)), serde_json::json!({"pair": pid}))
    }

    /// pairs whose twins are resolved and sold: rtwin_pair, the budget, the stop checks
    fn closes(&mut self, rpc: &Arc<rpc::Rpc>, mtx: &tokio::sync::mpsc::UnboundedSender<Msg>, log: &DipLog) -> Vec<Out> {
        let done: Vec<u64> = self.pairs.values().filter(|p| pair_done(p)).map(|p| p.id).collect();
        let mut out = Vec::new();
        for pid in done {
            let Some(p) = self.pairs.remove(&pid) else { continue };
            self.by_twin.retain(|_, v| v.0 != pid);
            let rec = pair_rec(&p, &mut self.n);
            let pnl = rec["round_trip"]["pnl"].as_i64().unwrap_or(0);
            if let Some(b) = self.budget.as_mut() {
                b.spent -= pnl;
                b.fees += rec["round_trip"]["fees"].as_u64().unwrap_or(0) + rec["round_trip"]["sell_fees"].as_u64().unwrap_or(0);
                b.tips += rec["round_trip"]["tips"].as_u64().unwrap_or(0);
                b.buys += rec["round_trip"]["buys"].as_u64().unwrap_or(0);
                b.sells += rec["round_trip"]["sells"].as_u64().unwrap_or(0);
                b.landed += p.sides.iter().filter(|s| s.landed_ok()).count() as u64;
            }
            // dip83: the CONTEST record (log only; only once a PATH0 key was in the file)
            if let Some(tape) = self.tapes.remove(&pid) { log.w(contest_rec(&p, &tape, pnl)); } else if self.c.p0.used { log.w(contest_rec(&p, &[], pnl)); }
            let mut rec = rec;
            rec["budget"] = self.budget.as_ref().map(|b| b.json()).unwrap_or(serde_json::Value::Null);
            rec["cap"] = serde_json::json!({"loss_cap": self.c.k.loss_cap, "stop_pairs": self.c.k.stop_pairs});
            log.w(rec);
            self.n.closed += 1;
            self.save_budget();
            eprintln!("  RTWIN PAIR {pid} closed {} cell {}: A {} | B {} | round trip {:+.5} SOL | test spend {:+.4} / {:.2} SOL, pairs {}", b58(&p.mint), p.cell.s(),
                side_short(&p.sides[0], p.trig.1), side_short(&p.sides[1], p.trig.1), pnl as f64 / 1e9, self.spent() as f64 / 1e9, self.c.k.loss_cap as f64 / 1e9,
                self.budget.as_ref().map_or(0, |b| b.pairs));
            // the balance after the pair (the balance check), the stops
            if let Some(w) = &self.wal { if !self.bal_asked { self.bal_asked = true; spawn_bal(w.user, rpc.clone(), mtx.clone()); } }
            if self.c.live() { out.extend(self.stop_check()); }
        }
        // a closed pair's signatures are kept a while (a late landing is still counted), bounded
        if !self.tapes.is_empty() { let open: Vec<u64> = self.pairs.keys().copied().collect(); self.tapes.retain(|k, _| open.contains(k)); }
        if self.by_sig.len() > 4_096 { let open: Vec<u64> = self.pairs.keys().copied().collect(); self.by_sig.retain(|_, v| open.contains(&v.0)); }
        out
    }

    // ---- one LWR3 pick ---------------------------------------------------------------------------------------------------------------
    /// the gate's input from the engine (the caller computes the token / run parts as LWR3's live checks do)
    pub fn gate(&mut self, base: Gate) -> Gate {
        let now = arbx::feeds::clock::now_ns();
        let w = self.wal.as_ref();
        Gate { ready: self.ready(), nonces_ready: w.map_or(0, |w| w.pool.counts().0), open_pairs: self.open_pairs(), hour_n: rc::hour_count(&mut self.hour, now),
            pairs: self.budget.as_ref().map_or(0, |b| b.pairs), spent: self.spent(), reserved: self.reserved(), pair_worst: self.c.k.pair_worst(),
            bal_drop: self.budget.as_ref().map_or(0, |b| b.bal_drop()), bal: self.bal, live: self.c.live(), ..base }
    }
    /// the test lanes B-lanes adds for these clients: (kept, left out with why), by the lanes built in this run (`lookup`)
    pub fn extras(&self, clients: &[&str], lookup: &dyn Fn(&str) -> Option<Arc<send::Path>>, fan_a: &[Arc<send::Path>]) -> (Vec<Arc<send::Path>>, Vec<(String, &'static str)>) {
        let k = &self.c.k;
        let (mut kept, mut skip) = (Vec::new(), Vec::new());
        for l in rc::b_lanes(&k.lanes, clients, &k.drop) {
            if fan_a.iter().any(|p| p.name == l) { skip.push((l, "in_route")); continue; }
            let p = lookup(&l);
            let ago = self.lane_last.get(&l).map(|t| t.elapsed().as_millis() as u64);
            let room = k.yld.get(&l).and_then(|live| lookup(live)).and_then(|lp| lp.budget_room());
            match rc::lane_skip(p.is_some(), ago, k.lane_gap_ms, room, k.yield_room) {
                // a lane whose configured tip is under its kind's minimum would be refused by its own send check: left out, said
                None if p.as_ref().is_some_and(|x| x.kind.min_tip() > x.tip_lamports_cfg()) => skip.push((l, "tip_below_min")),
                None => kept.push(p.unwrap()),
                Some(w) => skip.push((l, w)),
            }
        }
        (kept, skip)
    }
}

/// a pair is closed when both twins are resolved (landed / failed on the feed, or their land poll answered) and every landed one was
/// sold (its sell loop ended 2 s ago: the sell's own TradeEvent is in by then) or is UNSOLD; a pair 120 s old with no sell running closes
/// anyway ("forced": a stop / the run's end never waits on it)
pub fn pair_done(p: &Pair) -> bool {
    if p.sell_inflight { return false; }
    if p.fired_at.elapsed() > Duration::from_secs(120) { return true; }
    p.sides.iter().all(|s| s.resolved()) && p.sides.iter().all(|s| !s.landed_ok() || s.covered)
        && (p.unsold || p.sold_at.is_none_or(|t| t.elapsed() > Duration::from_secs(2)))
        && (p.sold_at.is_some() || p.sides.iter().all(|s| !s.landed_ok()))
}

pub fn side_name(s: usize) -> &'static str { if s == 0 { "A" } else { "B" } }
fn side_short(s: &Side, trig_slot: u64) -> String {
    match (s.land, s.ok) {
        (Some((sl, i, _)), Some(true)) => format!("+{} slot idx {}", sl as i64 - trig_slot as i64, i.map_or("?".into(), |x| x.to_string())),
        (Some((sl, _, _)), _) => format!("FAILED +{} slot", sl as i64 - trig_slot as i64),
        _ => "unseen".into(),
    }
}

fn land_rec(p: &Pair, s: usize, sol: Option<u64>) -> serde_json::Value {
    let x = &p.sides[s];
    let (slot, idx, t_rx) = x.land.unwrap_or((0, None, None));
    let v = x.landed.and_then(|i| x.vars.get(i));
    serde_json::json!({"ev": "rtwin_land", "pair": p.id, "side": side_name(s), "twin_id": x.twin_id, "recipe": x.recipe.name, "cell": p.cell.s(), "mint": b58(&p.mint),
        "ok": x.ok, "via": x.via, "sig": v.map(|v| v.sig.clone()), "slot": slot, "idx": idx, "t_rx": t_rx, "slots_after": slot as i64 - p.trig.1 as i64,
        "pos_after_trigger": idx.filter(|_| slot == p.trig.1 && p.trig.2 != u64::MAX).map(|i| i as i64 - p.trig.2 as i64), "spill": slot > p.trig.1,
        "ms_after_trigger": t_rx.map(|t| (t as i64 - p.trig.3 as i64) as f64 / 1e6), "ms_fire_to_seen": t_rx.map(|t| (t as i64 - x.t_fire as i64) as f64 / 1e6),
        "tokens": x.tokens, "sol": sol, "fee": x.fee, "err": x.err, "tip": v.map(|v| v.tip), "tip_acct": v.and_then(|v| v.tip_acct.map(|a| b58(&a))),
        "lanes": v.map(|v| v.paths.clone()), "t": arbx::feeds::clock::now_ns()})
}
fn land_line(p: &Pair, s: usize) {
    let x = &p.sides[s];
    eprintln!("  RTWIN {} pair {} twin {} ({}) {} | {}", b58(&p.mint), p.id, side_name(s), x.recipe.name, if x.ok == Some(true) { "LANDED" } else { "landed FAILED" }, side_short(x, p.trig.1));
}

/// the pair's closing record (and its counts): both twins, who landed first, the round trip
fn pair_rec(p: &Pair, n: &mut Counts) -> serde_json::Value {
    let ts = p.trig.1;
    let sig_of = |x: &Side| x.landed.and_then(|i| x.vars.get(i)).map(|v| v.sig.clone());
    let side = |s: usize, n: &mut Counts| {
        let x = &p.sides[s];
        let o = &p.sides[1 - s];
        let k = match (x.land.is_some(), x.ok) { (true, Some(true)) => 0, (true, _) => 1, _ => 2 };
        n.side[s][k] += 1;
        if x.land.is_some_and(|l| l.0 > ts) { n.spill[s] += 1; }
        let lv = x.landed.and_then(|i| x.vars.get(i)).filter(|_| x.land.is_some());
        for l in &x.fan { *n.lane_sent.entry(l.clone()).or_default() += 1; }
        if let Some(v) = lv { for l in &v.paths { *n.lane_landed.entry(l.clone()).or_default() += 1; } }
        serde_json::json!({"side": side_name(s), "twin_id": x.twin_id, "tag": x.prep_id, "recipe": x.recipe.json(), "written_first": p.first == s, "nonce": b58(&x.nonce), "bytes": x.bytes,
            "deadline": x.deadline, "lanes": x.fan, "variants": x.vars.iter().map(var_json).collect::<Vec<_>>(),
            "result": match k { 0 => "landed", 1 => "landed_failed", _ => "unseen" }, "via": x.via, "sig": sig_of(x), "own_twin_sig": sig_of(o),
            "landed": x.land.map(|(sl, i, t)| serde_json::json!({"slot": sl, "idx": i, "t_rx": t})), "slots_after": x.land.map(|l| l.0 as i64 - ts as i64),
            "pos_after_trigger": x.land.and_then(|(sl, i, _)| i.filter(|_| sl == ts && p.trig.2 != u64::MAX).map(|i| i as i64 - p.trig.2 as i64)),
            "spill": x.land.map(|l| l.0 > ts), "winning_lanes": lv.map(|v| v.paths.clone()), "tip_acct": lv.and_then(|v| v.tip_acct.map(|a| b58(&a))),
            "tip_paid": x.tip_paid(), "fee_paid": x.fee_paid(), "fee_src": if x.fee.is_some() { "feed" } else if x.land.is_some() { "recipe" } else { "none" },
            "tokens": x.tokens, "err": x.err, "t_fire": x.t_fire, "writes": x.writes})
    };
    let (a, b) = (side(0, n), side(1, n));
    // who landed first: the earlier slot; the same slot: the lower block index; landed beats unseen / failed counts as landed (it was
    // in the block); both unseen: none
    let key = |x: &Side| x.land.map(|(sl, i, _)| (sl, i));
    let first = match (key(&p.sides[0]), key(&p.sides[1])) {
        (Some((sa, ia)), Some((sb, ib))) => {
            if sa != sb { Some(if sa < sb { 0 } else { 1 }) } else {
                n.same_slot += 1;
                match (ia, ib) { (Some(x), Some(y)) => Some(if x < y { 0 } else { 1 }), _ => None }
            }
        }
        (Some(_), None) => Some(0),
        (None, Some(_)) => Some(1),
        (None, None) => None,
    };
    match first { Some(0) => n.a_first += 1, Some(_) => n.b_first += 1, None => {} }
    let buys: u64 = p.sides.iter().filter(|s| s.landed_ok()).map(|_| p.size).sum();
    let fees: u64 = p.sides.iter().map(|s| s.fee_paid()).sum();
    let tips: u64 = p.sides.iter().map(|s| s.tip_paid()).sum();
    let pnl = p.sell_sol as i64 - buys as i64 - fees as i64 - tips as i64 - p.sell_fee as i64;
    let idx_diff = match (p.sides[0].land, p.sides[1].land) { (Some((sa, Some(ia), _)), Some((sb, Some(ib), _))) if sa == sb => Some(ib as i64 - ia as i64), _ => None };
    serde_json::json!({"ev": "rtwin_pair", "pair": p.id, "lwr3_id": p.lwr3_id, "mint": b58(&p.mint), "cell": p.cell.s(), "b_recipe": p.cell.b(),
        "written_first": side_name(p.first), "trigger": {"sig": p.trig.0, "slot": p.trig.1, "idx": if p.trig.2 == u64::MAX { None } else { Some(p.trig.2) }, "t_rx": p.trig.3},
        "leader": p.leader, "client": p.client, "next_client": p.next_client, "tpu": tpu_of(p.trig.1),
        "size": p.size, "quote": p.quote, "t_fire": p.t_fire, "bal_before": p.bal_before, "min_out": p.min_out, "sides": [a, b], "landed_first": first.map(side_name), "both_landed": p.sides.iter().all(|s| s.land.is_some()),
        "b_minus_a_idx": idx_diff, "skipped_lanes": p.skipped.iter().map(|(l, w)| serde_json::json!([l, w])).collect::<Vec<_>>(), "shred_shadow": p.shadow,
        "round_trip": {"buys": buys, "sells": p.sell_sol, "fees": fees, "tips": tips, "sell_fees": p.sell_fee, "pnl": pnl, "unsold": p.unsold,
            "src": if p.sells.is_empty() || p.sell_sol > 0 || buys == 0 { "feed" } else { "feed_partial" }},
        "sells": p.sells, "held_s": p.fired_at.elapsed().as_secs_f64(), "forced": !(p.sides.iter().all(|s| s.resolved()) && p.sides.iter().all(|s| !s.landed_ok() || s.covered)),
        "t": arbx::feeds::clock::now_ns()})
}

/// the TPU address of the trigger slot's leader (the leader book's, when this run installed one; the dip engine does not: null)
fn tpu_of(slot: u64) -> serde_json::Value {
    arbx::leaders::installed().and_then(|b| b.next_leaders(slot, 1).into_iter().next()).map(|(_, a)| serde_json::json!({"addr": a.to_string(), "port": a.port()})).unwrap_or(serde_json::Value::Null)
}

/// the wallet + nonce accounts load (a task: file reads, one getMultipleAccounts, one getBalance)
fn spawn_load(wal: String, nonces: String, main_user: Pk, rpc: Arc<rpc::Rpc>, mtx: tokio::sync::mpsc::UnboundedSender<Msg>) {
    tokio::spawn(async move {
        let r = load(&wal, &nonces, main_user, &rpc).await;
        let _ = mtx.send(Msg::Rt(RtMsg::Loaded(Box::new(r))));
    });
}
async fn load(wal: &str, nonces: &str, main_user: Pk, rpc: &rpc::Rpc) -> std::result::Result<Loaded, String> {
    use std::os::unix::fs::PermissionsExt;
    let meta = std::fs::metadata(wal).map_err(|e| format!("{wal}: {e}"))?;
    let bytes = std::fs::read(wal).map_err(|e| format!("{wal}: {e}"))?;
    let key = parse_keypair(&bytes, Some(meta.permissions().mode())).map_err(|e| format!("{wal}: {e}"))?;
    let user: Pk = key.verifying_key().to_bytes();
    if user == main_user { return Err(format!("{wal} is the TRADING wallet {}: the test needs its own", b58(&user))); }
    let keys = std::fs::read_to_string(nonces).map_err(|e| e.to_string()).and_then(|t| noncefan::parse_file(&t)).map_err(|e| format!("{nonces}: {e}"))?;
    if keys.len() < 2 { return Err(format!("{nonces}: {} account(s): a pair needs 2 (4+ advised: an account rests until its value changes)", keys.len())); }
    let (slot, vals) = noncefan::read_raw(rpc, &keys).await.map_err(|e| format!("{nonces}: the accounts cannot be read: {}", redact(&format!("{e:#}"))))?;
    let (mut accts, mut bad) = (Vec::new(), Vec::new());
    for (k, v) in keys.iter().zip(&vals) {
        match noncefan::check_account(v, &user) { Ok(val) => accts.push((*k, val)), Err(e) => bad.push(format!("{} ({e})", b58(k))) }
    }
    if !bad.is_empty() { return Err(format!("{nonces}: {} of {} are not initialized durable-nonce accounts of the test wallet {}: {}", bad.len(), keys.len(), b58(&user), bad.join(", "))); }
    // dip82c: never an account of LC1's nonce file ("lc1_nonces"): the later file is refused aloud (nothing claimed without an LC1 file)
    super::pslive::ps82c_lc1w::nonce_claim("rtwin", nonces, &keys)?;
    let bal = native_balance(rpc, user).await.map_err(|e| format!("getBalance: {}", redact(&format!("{e:#}"))))?;
    Ok(Loaded { key, user, accts, slot, bal, wal: wal.to_string(), nonces: nonces.to_string() })
}
fn spawn_bal(user: Pk, rpc: Arc<rpc::Rpc>, mtx: tokio::sync::mpsc::UnboundedSender<Msg>) {
    tokio::spawn(async move {
        let r = native_balance(&rpc, user).await.map_err(|e| redact(&format!("{e:#}")));
        let _ = mtx.send(Msg::Rt(RtMsg::Bal(r)));
    });
}

/// what a pick's twins need of the trigger (the caller's)
pub struct PickCx<'a> {
    pub lwr3_id: u64, pub mint: Pk, pub launch: Option<Launch>, pub trig_user: Pk, pub trig_sol: f64, pub vsol: u64, pub vtok: u64, pub fbps: u64, pub cbps: u64,
    pub base: Gate, pub cx: &'a super::lr1ctl::TrigCx<'a>,
}

/// the two preps of a pair (pure on the Fast, the leases and the fans: the tests build them with fastfire::for_test): each twin on its
/// own nonce, under its recipe's CU limit / price; Err: why (no lease is consumed: the caller gives both back)
#[allow(clippy::too_many_arguments)]
pub fn build_pair(f: &fastfire::Fast, launch: &Launch, slot: u64, min_out: u64, size: u64, cr: [u64; 6], leases: [(Pk, [u8; 32]); 2], recipes: &[Recipe; 2],
                  fans: [Vec<Arc<send::Path>>; 2], meta: &lat::Meta) -> std::result::Result<[fastfire::Prep; 2], String> {
    let mut v = Vec::with_capacity(2);
    for (i, fan) in fans.into_iter().enumerate() {
        let r = &recipes[i];
        let p = {
            let _cu = cu_scope(Some(r.cu_price));
            let _sp = sp_scope(Some(r.cu_limit), None);
            f.prepare_nonce_route(launch, slot, min_out, cr, Some(size), leases[i], fan, meta.clone(), None)
        };
        v.push(p.map_err(|e| format!("twin {} ({}): {e:#}", side_name(i), r.name))?);
    }
    let b = v.pop().unwrap();
    let a = v.pop().unwrap();
    Ok([a, b])
}

/// dip83: the rtwin_contest record of a closed pair: per twin its landing, pos_after_trigger (same slot: block index - the trigger's) and the
/// CONTEST between the trigger and its landing (p0::contest); the pair's round trip (P&L split contested / uncontested in dipmon)
pub fn contest_rec(p: &Pair, tape: &[super::p0::Row], pnl: i64) -> serde_json::Value {
    let ts = p.trig.1;
    let side = |s: usize| {
        let x = &p.sides[s];
        let c = match x.land { Some((sl, i, _)) if p.trig.2 != u64::MAX => super::p0::contest(tape, (ts, p.trig.2), (sl, i)), _ => serde_json::Value::Null };
        serde_json::json!({"side": side_name(s), "recipe": x.recipe.name, "result": match (x.land.is_some(), x.ok) { (true, Some(true)) => "landed", (true, _) => "landed_failed", _ => "unseen" },
            "slots_after": x.land.map(|l| l.0 as i64 - ts as i64), "pos_after_trigger": x.land.and_then(|(sl, i, _)| i.filter(|_| sl == ts && p.trig.2 != u64::MAX).map(|i| i as i64 - p.trig.2 as i64)),
            "deadline": x.deadline, "contest": c})
    };
    let a = side(0);
    let b = side(1);
    let contested = [&a, &b].iter().any(|x| x["contest"]["contested"].as_bool() == Some(true));
    serde_json::json!({"ev": "rtwin_contest", "pair": p.id, "mint": b58(&p.mint), "cell": p.cell.s(), "trigger": {"slot": ts, "idx": if p.trig.2 == u64::MAX { None } else { Some(p.trig.2) }},
        "client": p.client, "sides": [a, b], "contested": contested, "pnl": pnl, "tape_rows": tape.len(), "t": arbx::feeds::clock::now_ns()})
}

/// dip83: `build_pair` with each twin's OWN prepare slot (p0::prep_slot: its deadline) and min_out (cell X's B: the PATH0 keys); the same
/// prepare as build_pair (build_pair itself is unchanged and stays every other cell's)
#[allow(clippy::too_many_arguments)]
pub fn build_pair_x(f: &fastfire::Fast, launch: &Launch, slots: [u64; 2], min_out: [u64; 2], size: u64, cr: [u64; 6], leases: [(Pk, [u8; 32]); 2], recipes: &[Recipe; 2],
                    fans: [Vec<Arc<send::Path>>; 2], meta: &lat::Meta) -> std::result::Result<[fastfire::Prep; 2], String> {
    let mut v = Vec::with_capacity(2);
    for (i, fan) in fans.into_iter().enumerate() {
        let r = &recipes[i];
        let p = {
            let _cu = cu_scope(Some(r.cu_price));
            let _sp = sp_scope(Some(r.cu_limit), None);
            f.prepare_nonce_route(launch, slots[i], min_out[i], cr, Some(size), leases[i], fan, meta.clone(), None)
        };
        v.push(p.map_err(|e| format!("twin {} ({}): {e:#}", side_name(i), r.name))?);
    }
    let b = v.pop().unwrap();
    let a = v.pop().unwrap();
    Ok([a, b])
}
/// dip83: B-path0's direct copy (the tipless tx on B's nonce, its deadline, its min_out) under B's recipe
pub fn direct_tx(f: &fastfire::Fast, launch: &Launch, r: &Recipe, nonce: (Pk, [u8; 32]), size: u64, min_out: u64, deadline: Option<u64>) -> std::result::Result<(Vec<u8>, [u8; 64]), String> {
    let _cu = cu_scope(Some(r.cu_price));
    let _sp = sp_scope(Some(r.cu_limit), None);
    f.p0_tipless(launch, nonce, size, min_out, deadline)
}

/// one ACCEPTED or gapped LWR3 pick (after LWR3's own decision): the plan, the gate, and in live the two twins
pub(super) fn on_pick(rt: &mut Rtwin, pc: PickCx, pend: &mut Vec<Pend>, log: &DipLog) {
    if !rt.c.on() { return; }
    rt.n.picks += 1;
    // the spec's trigger: an ACCEPTED pick (a pick within LWR3's gap of the token's last one is counted, not planned)
    if !pc.base.accepted { *rt.n.gated.entry("gap").or_default() += 1; return; }
    let cx = pc.cx;
    let a = cx.a;
    let t0 = arbx::feeds::clock::now_ns();
    let k = rt.c.k.clone();
    // the route of the trigger slot (A's lanes), its leader and the next one's client
    let (fan, meta) = lat::buy_paths(cx.path, ALSO_PATH.get(), Some(a.slot));
    let next_client = lat::leader_of(a.slot + 1).map(|x| x.1).unwrap_or_default();
    let fan_a: Vec<Arc<send::Path>> = fan.into_iter().filter(|p| !k.drop.contains(&p.name)).collect();
    let r = rc::mix(t0 ^ (rt.next_id + 1).rotate_left(17) ^ u64::from_le_bytes(a.tx.sig[..8].try_into().unwrap()));
    // dip83: cell X only with "rtwin_cell_x" > 0 (0 / absent: cell_draw exactly)
    let p0k = rt.c.p0.k.clone();
    let cell = rc::cell_draw_x(r, k.cells, p0k.cell_x);
    let first = (rc::mix(r) & 1) as usize;
    let clients: Vec<&str> = [meta.client.as_str(), next_client.as_str()].into_iter().filter(|c| !c.is_empty()).collect();
    let recipes = rc::recipes(cell, &k, &clients);
    let lookup = |n: &str| ALL_PATHS.get().and_then(|p| p.index(n).map(|i| p.list[i].clone()));
    let (extra, mut skipped) = if cell == Cell::L { rt.extras(&clients, &lookup, &fan_a) } else { (Vec::new(), Vec::new()) };
    let mut fan_b: Vec<Arc<send::Path>> = fan_a.iter().cloned().chain(extra.iter().cloned()).collect();
    let (quote, min_out) = rc::quote_min_out(k.size, pc.vsol, pc.vtok, pc.fbps, pc.cbps, k.slip);
    // dip83 cell X: B-path0's lanes (the map for the trigger slot's leader client, else A's route), direct copy, min_out, prepare slot
    let xc = cell == Cell::X;
    let mut direct = false;
    if xc {
        fan_b = fan_a.clone();
        if let Some((v, d, sk)) = super::p0::resolve(&p0k, &meta.client, &lookup) { fan_b = v; direct = d; skipped.extend(sk); }
    }
    let min_out_b = if xc { super::p0::min_out_of(p0k.slip_none, min_out) } else { min_out };
    let run_n = SLOT_GUARD.get().map(|g| g.1);
    let slot_b = if xc { super::p0::prep_slot(a.slot, p0k.dl, run_n) } else { a.slot };
    let g = rt.gate(pc.base.clone());
    let mut why = rc::gate_why(&g, &k);
    if why.is_none() && fan_a.is_empty() { why = Some("no_route"); }
    if why.is_none() && cell == Cell::L && extra.is_empty() { why = Some("no_extra_lane"); }
    if why.is_none() && xc && fan_b.is_empty() { why = Some("no_map_lane"); }
    rt.n.planned += 1;
    let would = why.is_none();
    if let Some(w) = why { *rt.n.gated.entry(w).or_default() += 1; }
    for (l, _) in &skipped { *rt.n.lane_skips.entry(l.clone()).or_default() += 1; }
    let names = |v: &[Arc<send::Path>]| v.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
    // the shred-fire SHADOW: the trigger's first sighting on any feed vs the executed feed's (the would-be time saved); never fires
    let shadow = cx.env.map(|e| {
        let k8 = u64::from_be_bytes(a.tx.sig[..8].try_into().unwrap());
        match e.first_seen.get(&k8) {
            Some(&(t, f)) => serde_json::json!({"first_rx": t, "first_feed": e.feed_names.get(f as usize).cloned().unwrap_or_else(|| f.to_string()), "exec_rx": a.t_rx,
                "would_save_ms": (a.t_rx as i64 - t as i64) as f64 / 1e6, "fires": false}),
            None => serde_json::json!({"first_rx": null, "exec_rx": a.t_rx, "would_save_ms": null, "fires": false}),
        }
    }).unwrap_or(serde_json::Value::Null);
    let pid = rt.next_id + 1;
    let mut plan = serde_json::json!({"ev": "rtwin_plan", "pair": if would && rt.c.live() { Some(pid) } else { None }, "lwr3_id": pc.lwr3_id, "mint": b58(&pc.mint), "mode": rt.c.mode.s(),
        "trigger": {"sig": cx.sig, "slot": a.slot, "idx": cx.idx, "t_rx": a.t_rx, "user": b58(&pc.trig_user), "sol": pc.trig_sol},
        "cell": cell.s(), "written_first": side_name(first), "recipes": [recipes[0].json(), recipes[1].json()],
        "lanes": {"A": names(&fan_a), "B": names(if cell == Cell::L || xc { &fan_b } else { &fan_a })}, "skipped_lanes": skipped.iter().map(|(l, w)| serde_json::json!([l, w])).collect::<Vec<_>>(),
        "leader": meta.leader, "client": meta.client, "next_client": next_client, "route": meta.route, "size": k.size, "quote": quote, "min_out": min_out,
        "would_fire": would, "why_not": why, "shred_shadow": shadow, "t": arbx::feeds::clock::now_ns()});
    // dip83: cell X's PATH0 plan (only in cell X)
    if xc {
        plan["dip83"] = serde_json::json!({"keys": p0k.json(&super::p0::RT), "min_out_b": min_out_b, "prep_slot_b": slot_b, "deadline_b": run_n.map(|n| slot_b + n),
            "direct_b": direct, "parallel_b": p0k.par, "map_client": meta.client});
    }
    if !(would && rt.c.live()) { log.w(plan); return; }
    // ---- LIVE: the two twins
    let (Some(env), Some(launch), Some(w)) = (cx.env, pc.launch.clone(), rt.wal.as_ref()) else { plan["why_not"] = "run_not_live".into(); plan["pair"] = serde_json::Value::Null; log.w(plan); return };
    let Some(f) = w.fast else { plan["why_not"] = "no_fast".into(); plan["pair"] = serde_json::Value::Null; log.w(plan); return };
    let (l1, l2) = (w.pool.take(), w.pool.take());
    let (Some(l1), Some(l2)) = (l1, l2) else {
        for l in [l1, l2].into_iter().flatten() { w.pool.give_back(&l); }
        *rt.n.gated.entry("no_nonce").or_default() += 1;
        plan["why_not"] = "no_nonce".into(); plan["pair"] = serde_json::Value::Null; log.w(plan); return;
    };
    let cr = [a.t_rx, a.t_decoded, t0, t0, t0, t0];
    let fans = [fan_a.clone(), if cell == Cell::L || xc { fan_b.clone() } else { fan_a.clone() }];
    let built = if xc { build_pair_x(f, &launch, [a.slot, slot_b], [min_out, min_out_b], k.size, cr, [(l1.key, l1.value), (l2.key, l2.value)], &recipes, fans, &meta) }
                else { build_pair(f, &launch, a.slot, min_out, k.size, cr, [(l1.key, l1.value), (l2.key, l2.value)], &recipes, fans, &meta) };
    let mut preps = match built {
        Ok(p) => p,
        Err(e) => {
            w.pool.give_back(&l1); w.pool.give_back(&l2);
            rt.n.prep_failed += 1;
            eprintln!("  RTWIN {} prepare failed: {e}", b58(&pc.mint));
            plan["why_not"] = "prepare_failed".into(); plan["err"] = e.into(); plan["pair"] = serde_json::Value::Null; log.w(plan); return;
        }
    };
    // the writes: back to back from this thread, the coin flip's order
    let order = if first == 0 { [0usize, 1] } else { [1, 0] };
    let mut recs: [Option<(fastfire::FireRec, u64)>; 2] = [None, None];
    // dip83 cell X: B's direct copy (built before either write), then B written by fire_par (rtwin_parallel_writes) or fire
    let dtx = if xc && direct { Some(direct_tx(f, &launch, &recipes[1], (l2.key, l2.value), k.size, min_out_b, preps[1].deadline)) } else { None };
    let mut dvar: Option<Var> = None;
    let mut derr: Option<String> = None;
    let mut dtx = dtx;
    for &i in &order {
        if xc && i == 1 {
            let mut dw = None;
            match dtx.take() {
                Some(Ok((raw, s))) => {
                    let t = arbx::fast::mono_ns();
                    let sig58 = bs58::encode(&s).into_string();
                    let st = super::p0::send_direct(raw, sig58.clone(), "rtwin", pid);
                    dw = Some((t, arbx::fast::mono_ns(), st));
                    if st == "spawned" { dvar = Some(Var { sig: sig58, sig_b: s, tip: 0, tip_acct: None, paths: vec![super::p0::DIRECT.to_string()] }); }
                }
                Some(Err(e)) => derr = Some(e),
                None => {}
            }
            let mut r = if p0k.par { f.fire_par(&mut preps[i]) } else { f.fire(&mut preps[i]) };
            if let Some((t, t1, st)) = dw { r.w.insert(0, (super::p0::DIRECT.to_string(), "quic", t, t1, st)); }
            recs[i] = Some((r, arbx::feeds::clock::now_ns()));
        } else {
            let r = f.fire(&mut preps[i]); recs[i] = Some((r, arbx::feeds::clock::now_ns()));
        }
    }
    // ---- after the writes
    w.pool.fired(&l1, preps[0].deadline);
    w.pool.fired(&l2, preps[1].deadline);
    let now_i = Instant::now();
    for p in &extra { rt.lane_last.insert(p.name.clone(), now_i); }
    rt.next_id = pid;
    rt.n.fired += 1;
    *rt.n.cells.entry(cell.s()).or_default() += 1;
    rt.hour.push_back(t0);
    let win = env.wclock.then(|| speed16::window_json(a.slot, env.first_seen.get(&u64::from_be_bytes(a.tx.sig[..8].try_into().unwrap())).map(|x| x.0), a.t_rx, Some(t0),
        recs[order[0]].as_ref().and_then(|r| speed16::first_write_rt(&r.0.w)), env.feed_names));
    let user = w.user;
    let mut sides: Vec<Side> = Vec::with_capacity(2);
    for (i, p) in preps.iter().enumerate() {
        let (rec, t_fire) = recs[i].take().unwrap();
        let mut vars: Vec<Var> = p.variants().into_iter().map(|(sig, sig_b, tip, tip_acct, paths)| Var { sig, sig_b, tip, tip_acct, paths }).collect();
        // dip83: B-path0's direct copy is one more variant of B (same nonce: at most one of them lands)
        if xc && i == 1 { if let Some(v) = dvar.take() { vars.push(v); } }
        let tid = pid * 2 + i as u64;
        let writes = serde_json::json!(rec.w.iter().map(|(n, k, a0, a1, st)| serde_json::json!({"path": n, "kind": k, "t0": a0, "t1": a1, "st": st})).collect::<Vec<_>>());
        let nonce = p.nonce.as_ref().map(|n| n.acct).unwrap_or_default();
        let mut fj = serde_json::json!({"ev": "rtwin_fire", "pair": pid, "side": side_name(i), "twin_id": tid, "cell": cell.s(), "recipe": recipes[i].json(), "written_first": first == i,
            "mint": b58(&pc.mint), "wallet": b58(&user), "nonce": b58(&nonce), "deadline": p.deadline, "bytes": p.raw.len(), "sig": p.meta.sig, "tag": p.id,
            "lanes": p.fan.iter().map(|x| x.name.clone()).collect::<Vec<_>>(), "variants": vars.iter().map(var_json).collect::<Vec<_>>(), "writes": writes, "t_fire": t_fire,
            "decision_us": (t_fire as i64 - a.t_rx as i64) as f64 / 1e3, "min_out": min_out, "size": k.size, "t": arbx::feeds::clock::now_ns()});
        // dip83: B-path0's fire (cell X's twin B only)
        if xc && i == 1 {
            fj["dip83"] = serde_json::json!({"min_out": min_out_b, "prep_slot": slot_b, "trigger_slot": a.slot, "parallel": p0k.par, "direct": direct, "direct_err": derr.clone(),
                "keys": p0k.json(&super::p0::RT)});
        }
        log.w(fj);
        // the timing record: the feeds' first sightings, PoH / block clocks, every lane's answer (--log-route-headers)
        pend.push(Pend { kind: "rtwin", mint: b58(&pc.mint), buy_sig: p.meta.sig.clone(), dump_sig_b: a.tx.sig, buy_sig_b: p.sig, t_dump_rx: a.t_rx, t_fire,
            due: Instant::now() + Duration::from_secs(3), more: vars.iter().skip(1).map(|v| v.sig_b).collect(), via: "", win: win.clone(), tag: if speed16::route_on() { p.id } else { 0 } });
        // the land poll (signature statuses: the token account is shared by the two twins)
        {
            let all: Vec<(String, [u8; 64])> = vars.iter().map(|v| (v.sig.clone(), v.sig_b)).collect();
            let (rpc2, mtx2, slot) = (env.rpc.clone(), env.mtx.clone(), a.slot);
            tokio::spawn(async move {
                let to = Duration::from_millis(arg_u64("--land-timeout-ms", 8_000));
                let l = poll_land_any(&rpc2, all, slot, to, Watch::None).await;
                let _ = mtx2.send(Msg::Rt(RtMsg::Land(tid, l)));
            });
        }
        sides.push(Side { recipe: recipes[i].clone(), twin_id: tid, nonce, prep_id: p.id, sig: p.meta.sig.clone(), vars, fan: p.fan.iter().map(|x| x.name.clone()).collect(),
            bytes: p.raw.len(), deadline: p.deadline, t_fire, writes, land: None, ok: None, via: "", err: None, tokens: 0, fee: None, landed: None, polled: false, covered: false });
    }
    let b = sides.pop().unwrap();
    let s0 = sides.pop().unwrap();
    plan["pair"] = pid.into();
    log.w(plan);
    if let Some(bd) = rt.budget.as_mut() { bd.pairs += 1; bd.twins += 2; }
    rt.save_budget();
    eprintln!("  RTWIN FIRE {} pair {pid} cell {} ({} first) | A {} | B {} {} | leader {} ({}) | min_out {} ({:.0}% under the quote)", b58(&pc.mint), cell.s(), side_name(first),
        s0.fan.join("+"), recipes[1].name, b.fan.join("+"), &meta.leader[..8.min(meta.leader.len())], meta.client, min_out, k.slip * 100.0);
    rt.add_pair(Pair { id: pid, lwr3_id: pc.lwr3_id, mint: pc.mint, launch, cell, first, trig: (cx.sig.to_string(), a.slot, cx.idx, a.t_rx), leader: meta.leader.clone(),
        client: meta.client.clone(), next_client, size: k.size, quote, min_out, worst: k.pair_worst(), t_fire: t0, fired_at: Instant::now(), sides: [s0, b],
        sell_inflight: false, sells: Vec::new(), sell_sol: 0, sell_fee: 0, sold_at: None, unsold: false, shadow, bal_before: rt.bal, skipped });
    if preps.iter().any(|p| p.nonce.is_some()) && f.verify_on() { for p in preps { tokio::spawn(async move { f.trace_prep(&p) }); } }
}

impl Rtwin {
    /// the 60 s status line's part ("" until an rtwin key was in the control file)
    pub fn line(&self) -> String {
        if !self.c.used { return String::new(); }
        let n = &self.n;
        let b = self.budget.as_ref();
        format!(" | RTWIN {}{}{}: picks {} fired {} (L/F/P {}/{}/{}) open {} closed {} | A landed {} failed {} unseen {} | B landed {} failed {} unseen {} | spill A {} B {} | first A {} B {} | spend {:+.4}/{:.2} SOL pairs {}/{} bal {}{}{}{}",
            self.c.mode.s().to_uppercase(), if self.c.held && !self.c.live() { " (live HELD)" } else { "" },
            if self.c.live() && !self.ready() { " (waiting: wallet / nonces / budget / FAST / slot guard)" } else { "" },
            n.picks, n.fired, n.cells.get("L").unwrap_or(&0), n.cells.get("F").unwrap_or(&0), n.cells.get("P").unwrap_or(&0), self.pairs.len(), n.closed,
            n.side[0][0], n.side[0][1], n.side[0][2], n.side[1][0], n.side[1][1], n.side[1][2], n.spill[0], n.spill[1], n.a_first, n.b_first,
            self.spent() as f64 / 1e9, self.c.k.loss_cap as f64 / 1e9, b.map_or(0, |b| b.pairs), self.c.k.stop_pairs, self.bal.map_or("-".into(), |x| format!("{:.4}", x as f64 / 1e9)),
            self.c.latch.map(|l| format!(" | STOPPED: {l}")).unwrap_or_default(),
            if n.gated.is_empty() { String::new() } else { format!(" | not fired {{{}}}", n.gated.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ")) },
            self.load_err.as_ref().or(self.budget_err.as_ref()).map(|e| format!(" | ERROR {e}")).unwrap_or_default())
    }
    /// run_end's part "dip80_rtwin" (None until an rtwin key was in the control file)
    pub fn json(&self) -> Option<serde_json::Value> {
        let n = &self.n;
        self.c.used.then(|| serde_json::json!({"mode": self.c.mode.s(), "held": self.c.held, "latch": self.c.latch, "trips": self.c.trips,
            "keys": serde_json::Value::Object(self.c.state().into_iter().map(|(k, v)| (k.to_string(), v)).collect()), "ready": self.ready(),
            "wallet": self.wal.as_ref().map(|w| b58(&w.user)), "wallet_file": self.wal.as_ref().map(|w| w.wal.clone()), "nonce_file": self.wal.as_ref().map(|w| w.nonces.clone()),
            "nonces": self.wal.as_ref().map(|w| w.pool.line()), "bal": self.bal,
            "budget": self.budget.as_ref().map(|b| b.json()), "errors": {"wallet": self.load_err, "budget": self.budget_err},
            "picks": n.picks, "planned": n.planned, "fired": n.fired, "closed": n.closed, "open": self.pairs.len(), "cells": n.cells, "not_fired": n.gated,
            "A": {"landed": n.side[0][0], "failed": n.side[0][1], "unseen": n.side[0][2], "spill": n.spill[0]},
            "B": {"landed": n.side[1][0], "failed": n.side[1][1], "unseen": n.side[1][2], "spill": n.spill[1]},
            "first": {"A": n.a_first, "B": n.b_first, "same_slot": n.same_slot}, "lanes": {"sent": n.lane_sent, "landed": n.lane_landed, "skipped": n.lane_skips},
            "unsold": n.unsold, "prepare_failed": n.prep_failed, "ctl_changes": self.c.ctl_changes, "ctl_errors": self.c.ctl_errors, "hist": self.c.hist}))
    }
}

/// dip80: the main loop's outputs of the test (records, lines, a stop's Telegram alert)
pub fn emit(outs: Vec<Out>, log: &DipLog) {
    for o in outs {
        log.w(o.rec);
        eprintln!("{}", o.line);
        if let Some((why, what)) = o.alert {
            tg::raise(arbx::alerts::Level::Warning, "dip_rtwin_stop", why, "⏸️", "TWIN TEST back to LOG: a stop was reached", arbx::alerts::format::Body::new().kv("stop", why.to_string()).kv("what", what), false);
        }
    }
}
