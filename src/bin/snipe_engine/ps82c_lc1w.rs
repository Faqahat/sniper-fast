// =====================================================================================================================
// dip82c LC1'S OWN WALLET (owner, 18 Dec 2026: the owner made wallet AohekTkF.. for LC1, funded 0.3 SOL; the same wallet also serves
// the reactive twin test). START FLAGS ONLY (no hot key turns it on): --lc1-wallet ADDRESS with exactly one of --lc1-keystore PATH
// (the encrypted v3 keystore: a SECOND hidden passphrase prompt at the start, "LC1 wallet keystore passphrase") or --lc1-keypair
// PATH (a solana-keygen JSON keypair, mode 0600: the twin test's parse rules). The key's public key must be ADDRESS and must not be
// the run wallet: the start is refused otherwise. NO FLAG = dip82b BYTE FOR BYTE (nothing of this file runs: one Option test on the
// paths below).
// WITH THE WALLET:
//   * every LC1 try (catch, probe, live) is SIGNED AND PAID by it (fee payer = signer = the LC1 wallet), its own token account is the
//     one the 0x57 guard checks empty, the buys land in it; the sells / reads / closes / the run end's check of an LC1 mint use it
//     (the run's sell path, the LC1 key). LC1 tries need NO durable nonce: a v1 try is valid for ONE target slot (0x57's last valid
//     slot) on a recent blockhash (the cache, <= 20 s old), exactly as in dip82b; the sells take a fresh blockhash as every sell.
//     "lc1_nonces" (hot key, optional, absent = none) only CLAIMS a nonce-account file for LC1: the file is read and checked against
//     the twin test's (rtwin_nonces): the two may never share an account (the later one is refused aloud); nothing signs with them.
//   * the wallet's balance is read every 15 s (getBalance, off the event loop); LC1 sends nothing before a first read; "lc1" catch /
//     probe / live are REFUSED aloud while the wallet is not ready (no balance yet, below "lc1_wallet_min_sol", a refused nonce
//     file); below "lc1_wallet_min_sol" (absent 0.05) LC1 stops itself (back to log, lc1_stop "wallet_min" + Telegram); a buying try
//     also needs balance >= size + the minimum.
//   * ACCOUNTING: LC1's positions are NOT in the run's balance-based kill switch / profit lock (their cost is not in ACCT.open, their
//     realized P&L not in ACCT.realized: the run wallet's balance never moves with them); their presend_live_realized records (RUN
//     P&L in dipmon, the breaker) are written as today with "wallet": the LC1 address. lc1_state.wallet: the balance, the spend since
//     the run's first read, the minimum, the nonce file.
// =====================================================================================================================
use super::ps81_lc1::is_catch_id;
use super::*;
use serde_json::json;
use std::collections::BTreeMap;

/// LC1's own wallet (unlocked at the start)
pub struct L1Wal { pub key: Arc<SigningKey>, pub user: Pk, pub src: String, pub kind: &'static str }
impl std::fmt::Debug for L1Wal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "L1Wal({} {} {})", b58(&self.user), self.kind, self.src) }
}
/// the wallet main() unlocked (read once by PsLive::start)
pub static START: std::sync::OnceLock<Arc<L1Wal>> = std::sync::OnceLock::new();
#[cfg(test)]
thread_local! {
    /// tests: the wallet every PsLive::for_test on this thread takes (until the test clears it)
    pub static TEST_WAL: std::cell::RefCell<Option<Arc<L1Wal>>> = const { std::cell::RefCell::new(None) };
}
/// "lc1_wallet_min_sol" absent
pub const MIN_DEF: u64 = 50_000_000;
/// the balance read's period / retry after a failed read
pub const BAL_EVERY: Duration = Duration::from_secs(15);
pub const BAL_RETRY: Duration = Duration::from_secs(5);

/// where the key comes from
#[derive(Clone, Debug, PartialEq)]
pub enum Src { Keystore(String), Keypair(String) }
impl Src {
    pub fn path(&self) -> &str { match self { Src::Keystore(p) | Src::Keypair(p) => p } }
    pub fn kind(&self) -> &'static str { match self { Src::Keystore(_) => "keystore", Src::Keypair(_) => "keypair" } }
}
fn val_ok(f: &str, v: Option<String>) -> std::result::Result<Option<String>, String> {
    match v {
        None => Ok(None),
        Some(x) if x.trim().is_empty() || x.starts_with("--") => Err(format!("{f} needs a value")),
        Some(x) => Ok(Some(x)),
    }
}
/// THE START FLAGS (pure on their values): --lc1-wallet ADDRESS with exactly one of --lc1-keystore / --lc1-keypair, or none of the three
pub fn flags(keystore: Option<String>, keypair: Option<String>, wallet: Option<String>) -> std::result::Result<Option<(Src, Pk)>, String> {
    let (ks, kp, w) = (val_ok("--lc1-keystore", keystore)?, val_ok("--lc1-keypair", keypair)?, val_ok("--lc1-wallet", wallet)?);
    let src = match (ks, kp) {
        (Some(_), Some(_)) => return Err("--lc1-keystore and --lc1-keypair: give ONE of them (with --lc1-wallet)".into()),
        (Some(p), None) => Some(Src::Keystore(p)),
        (None, Some(p)) => Some(Src::Keypair(p)),
        (None, None) => None,
    };
    match (src, w) {
        (None, None) => Ok(None),
        (Some(s), None) => Err(format!("--lc1-{} needs --lc1-wallet ADDRESS (both or neither)", s.kind())),
        (None, Some(_)) => Err("--lc1-wallet needs --lc1-keystore PATH or --lc1-keypair PATH (both or neither)".into()),
        (Some(s), Some(a)) => {
            let pk: Pk = bs58::decode(a.trim()).into_vec().ok().and_then(|v| <[u8; 32]>::try_from(v).ok()).filter(|p| b58(p) == a.trim())
                .ok_or_else(|| format!("--lc1-wallet {a}: not a base58 public key"))?;
            Ok(Some((s, pk)))
        }
    }
}
/// the unlocked key against the flags (pure): its public key must be --lc1-wallet and must not be the run wallet
pub fn check_key(got: Pk, want: Pk, run: Pk) -> std::result::Result<(), String> {
    if got != want { return Err(format!("the LC1 key is {}, not --lc1-wallet {}: refusing to start", b58(&got), b58(&want))); }
    if got == run { return Err(format!("--lc1-wallet {} is the RUN wallet: LC1 needs its own wallet: refusing to start", b58(&got))); }
    Ok(())
}
/// main(): unlock LC1's key (the ONLY place that reads the key file: a run's start; never the tests) and check it
pub fn unlock(src: &Src, want: Pk, run: Pk) -> anyhow::Result<L1Wal> {
    let key = match src {
        Src::Keystore(p) => {
            arbx::wallet::harden_process();
            let blob = std::fs::read_to_string(p).map_err(|e| anyhow::anyhow!("--lc1-keystore {p}: {e}"))?;
            let pass = arbx::wallet::read_pass_prompt("LC1 wallet keystore passphrase (hidden): ")?;
            arbx::wallet::keypair(&arbx::wallet::decrypt(&blob, pass.as_bytes())?)?
        }
        Src::Keypair(p) => super::super::rtwin_keypair_file(p).map_err(|e| anyhow::anyhow!("--lc1-keypair {p}: {e:#}"))?,
    };
    check_key(key.verifying_key().to_bytes(), want, run).map_err(|e| anyhow::anyhow!(e))?;
    Ok(L1Wal { user: key.verifying_key().to_bytes(), key: Arc::new(key), src: src.path().to_string(), kind: src.kind() })
}

// ---------------------------------------------------------------------------------------------------------------- the nonce files
/// THE NONCE-ACCOUNT CLAIMS of the process: owner ("lc1" / "rtwin") -> (its file, its accounts). Two owners never share an account
static NONCE_SETS: std::sync::LazyLock<Mutex<BTreeMap<&'static str, (String, Vec<Pk>)>>> = std::sync::LazyLock::new(Default::default);
/// claim `accts` (from `path`) for `owner` (replacing its old claim); Err (nothing claimed): another owner's file has one of them
pub fn nonce_claim(owner: &'static str, path: &str, accts: &[Pk]) -> std::result::Result<(), String> {
    let mut g = NONCE_SETS.lock().unwrap_or_else(|e| e.into_inner());
    for (o, (p, v)) in g.iter() {
        if *o == owner { continue; }
        let both: Vec<String> = accts.iter().filter(|a| v.contains(a)).map(b58).collect();
        if !both.is_empty() {
            return Err(format!("{path}: {} account(s) are also in {o}'s nonce file {p} ({}{}): LC1 and the twin test must never share a durable-nonce account", both.len(),
                both.iter().take(3).cloned().collect::<Vec<_>>().join(", "), if both.len() > 3 { ", .." } else { "" }));
        }
    }
    g.insert(owner, (path.to_string(), accts.to_vec()));
    Ok(())
}
pub fn nonce_release(owner: &'static str) { NONCE_SETS.lock().unwrap_or_else(|e| e.into_inner()).remove(owner); }

// ---------------------------------------------------------------------------------------------------------------- the sender's gate
/// THE BALANCE RULE of an LC1-wallet try (pure; lamports; `bal` 0 = never read): nothing before a read, nothing below the minimum,
/// a buying try only with its size above the minimum
pub fn bal_why(bal: u64, min: u64, size: u64, catch: bool) -> Option<&'static str> {
    if bal == 0 { Some("lc1_wallet_not_ready") } else if bal < min { Some("lc1_wallet_min") } else if !catch && bal < size.saturating_add(min) { Some("lc1_wallet_balance") } else { None }
}
/// the sender's gate of an LC1-wallet try: the run's own rules (the stop, the pauses) but THE LC1 WALLET'S balance (never the run's)
#[inline]
pub(super) fn wal_gate(sh: &Shared, one_position: bool, size: u64, catch: bool) -> Option<&'static str> {
    if let Some(w) = send_gate_pre(sh, one_position) { return Some(w); }
    bal_why(sh.lc1.wal_bal.load(Ordering::Relaxed), sh.lc1.wal_min.load(Ordering::Relaxed), size, catch)
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's state
#[derive(Default)]
pub struct WState {
    /// the LC1 wallet's address (None: no --lc1-wallet: nothing of this runs)
    pub user: Option<Pk>,
    /// the balance: the run's first read, the newest, when it was asked / read, the last error, reads
    pub start_bal: Option<u64>, pub bal: Option<u64>, pub bal_at: Option<Instant>, pub asked: bool, pub bal_err: Option<String>, pub reads: u64,
    pub ch: Option<(crossbeam_channel::Sender<std::result::Result<u64, String>>, crossbeam_channel::Receiver<std::result::Result<u64, String>>)>,
    /// "lc1_nonces": the file claimed, its accounts, its error
    pub nonce_for: Option<String>, pub nonces: usize, pub nonce_err: Option<String>,
    /// LC1's live windows armed while the wallet is set (catch windows: their id space); the mints whose token account is the LC1
    /// wallet's (from the window's arm until the account is gone or another arm's fill takes the mint)
    pub wins: FxHashSet<u64>, pub mints: FxHashMap<Pk, u64>,
    pub conflicts: u64, pub min_stops: u64, pub refusals: u64,
}

impl PsLive {
    /// start / for_test: the wallet main() unlocked (tests: the thread's TEST_WAL); nothing without one
    pub(super) fn lc1w_start(&mut self) {
        #[cfg(not(test))]
        let w = START.get().cloned();
        #[cfg(test)]
        let w = TEST_WAL.with(|t| t.borrow().clone());
        let Some(w) = w else { return };
        self.l1w.user = Some(w.user);
        self.sh.lc1.set_wal(Some(w.clone()));
        self.sh.lc1.wal_min.store(MIN_DEF, Ordering::Relaxed);
        arbx::feeds::own_fail_watch3(w.user);
        self.rec(json!({"ev": "lc1_wallet", "what": "start", "wallet": b58(&w.user), "kind": w.kind, "src": w.src, "run_wallet": b58(&self.user), "min_sol": MIN_DEF as f64 / 1e9, "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  LC1 WALLET {} ({} {}): LC1's tries, buys and sells are signed and paid by it (NOT the run wallet {}); its balance is read every {} s; LC1 sends nothing before a read; \
            NOT in the run's kill switch", b58(&w.user), w.kind, w.src, b58(&self.user), BAL_EVERY.as_secs()));
    }
    /// the LC1 wallet (None: no --lc1-wallet)
    pub(super) fn lc1w(&self) -> Option<Arc<L1Wal>> { if self.l1w.user.is_none() { None } else { self.sh.lc1.wal() } }
    /// `u` is the LC1 wallet
    #[inline]
    pub(super) fn lc1w_is(&self, u: Option<&Pk>) -> bool { self.l1w.user.is_some() && u.is_some_and(|u| self.l1w.user.as_ref() == Some(u)) }
    /// window `w`'s tries are the LC1 wallet's (a live LC1 window armed with the wallet set, any catch window)
    #[inline]
    pub(super) fn lc1w_win(&self, w: u64) -> bool { self.l1w.user.is_some() && (self.l1w.wins.contains(&w) || is_catch_id(w)) }
    /// the LC1 wallet when `mint`'s token account is its (a position: by its window; else the window that armed it)
    pub(super) fn lc1w_mint(&self, m: &Pk) -> Option<Arc<L1Wal>> {
        self.l1w.user?;
        let its = match self.pos.get(m) { Some(p) => self.lc1w_win(p.w), None => self.l1w.mints.contains_key(m) };
        if its { self.lc1w() } else { None }
    }
    /// the key, the payer and "the run's books" (false: the LC1 wallet's) of `mint`'s chain work
    pub(super) fn lc1w_keys(&self, m: &Pk) -> (Arc<SigningKey>, Pk, bool) {
        match self.lc1w_mint(m) { Some(w) => (w.key.clone(), w.user, false), None => (self.key.clone(), self.user, true) }
    }
    /// the pre-send accounting of a new position: the run's (kill switch, profit lock) or none (an LC1-wallet position)
    pub(super) fn acct_open(&self, w: u64, mint: Pk, cost: u64, slot: u64) -> PsAcct { if self.lc1w_win(w) { PsAcct::ext(mint, cost) } else { PsAcct::open(mint, cost, slot) } }
    /// lc1_window: the window's payer (its token account in the guard) and its registry
    pub(super) fn lc1w_arm(&mut self, id: u64, mint: Pk) -> Pk {
        let Some(u) = self.l1w.user else { return self.user };
        if !is_catch_id(id) { self.l1w.wins.insert(id); }
        self.l1w.mints.insert(mint, id);
        u
    }
    /// a token account given up (closed / never existed): an LC1 mint without a position is forgotten
    pub(super) fn lc1w_forget(&mut self, m: &Pk) { if self.l1w.user.is_some() && !self.pos.contains_key(m) { self.l1w.mints.remove(m); } }
    /// a fill of the RUN wallet on a mint LC1 armed (its window was superseded): the mint is the run's now
    pub(super) fn lc1w_run_fill(&mut self, m: &Pk) { if self.l1w.user.is_some() { self.l1w.mints.remove(m); } }

    /// THE WALLET CONFLICT: a fill whose wallet differs from the open position's on the same mint (an LC1 try landing after a T2 / RA
    /// arm took the mint, or the reverse). Never merged (the sell of one wallet cannot sell the other's tokens): loud, and the fill's
    /// own tokens are sold at once from ITS wallet (the background UNSOLD retry). -> true: handled
    pub(super) fn lc1w_conflict(&mut self, att: &Att, t: &pl::Trade) -> bool {
        if self.l1w.user.is_none() { return false; }
        let fw = self.lc1w_win(att.w);
        let Some(pw) = self.pos.get(&t.mint).map(|p| self.lc1w_win(p.w)) else { return false };
        if pw == fw { return false; }
        self.l1w.conflicts += 1;
        let (key, user) = match (fw, self.lc1w()) { (true, Some(w)) => (w.key.clone(), w.user), _ => (self.key.clone(), self.user) };
        self.rec(json!({"ev": "lc1_wallet_conflict", "w": att.w, "mint": b58(&t.mint), "sig": bs58::encode(t.sig).into_string(), "slot": t.s, "tokens": t.tok, "fill_wallet": b58(&user),
            "position_w": self.pos.get(&t.mint).map(|p| p.w), "sold_by": "unsold_retry", "t": t.t_rx}));
        self.line(format!("  LC1 WALLET CONFLICT w{} {}: {} tokens filled from {} on a mint whose open position is the other wallet's: NOT merged; sold now from {} [WARNING]",
            att.w, b58(&t.mint), t.tok, b58(&user), b58(&user)));
        self.alert(arbx::alerts::Level::Warning, "dip_lc1_wallet_conflict", &b58(&t.mint), "⚠️", "LC1 WALLET CONFLICT: a fill on the other wallet's mint", arbx::alerts::format::Body::new()
            .raw(format!("mint {}", tg::mint_link(&t.mint))).kv("tokens", t.tok.to_string()).kv("wallet", b58(&user)).txt("not merged: sold at once from its own wallet"));
        if self.q.is_none() {
            if let Some(path) = self.path.as_ref() {
                let launch = self.launches.get(&t.mint).cloned().unwrap_or_else(|| snipe_build::launch_from_target(t.mint, t.mint));
                spawn_unsold_retry((*key).clone(), user, (*self.rpc).clone(), sp(path).clone(), launch, pda::ata(&user, &t.mint, &pda::TOKEN_2022), t.s, (t.tok, true), false, None);
            }
        }
        true
    }

    // ------------------------------------------------------------------------------------------------ the tick
    /// every LC1 tick: the minimum key, the balance (asked every 15 s off the loop; the answers), the nonce file claim
    pub(super) fn lc1w_tick(&mut self) {
        let Some(user) = self.l1w.user else { return };
        let min = self.lc1.k.wal_min.unwrap_or(MIN_DEF);
        self.sh.lc1.wal_min.store(min, Ordering::Relaxed);
        let got: Vec<std::result::Result<u64, String>> = self.l1w.ch.as_ref().map(|c| c.1.try_iter().collect()).unwrap_or_default();
        for r in got { self.lc1w_bal_in(r); }
        // the balance read (a run only: the tests hand the answers in)
        if self.q.is_none() && !self.l1w.asked && self.l1w.bal_at.is_none_or(|t| t.elapsed() >= if self.l1w.bal_err.is_some() { BAL_RETRY } else { BAL_EVERY }) {
            let tx = self.l1w.ch.get_or_insert_with(crossbeam_channel::unbounded).0.clone();
            self.l1w.asked = true;
            let rpc = self.rpc.clone();
            tokio::spawn(async move { let r = native_balance(&rpc, user).await.map_err(|e| redact(&format!("{e:#}"))); let _ = tx.send(r); });
        }
        self.lc1w_nonces();
    }
    /// one balance answer (the tests call it)
    pub(super) fn lc1w_bal_in(&mut self, r: std::result::Result<u64, String>) {
        self.l1w.asked = false;
        self.l1w.bal_at = Some(Instant::now());
        let Some(user) = self.l1w.user else { return };
        match r {
            Err(e) => {
                if self.l1w.bal_err.as_ref() != Some(&e) { self.line(format!("  LC1 WALLET {}: the balance read FAILED ({e}); tried again in {} s", b58(&user), BAL_RETRY.as_secs())); }
                self.l1w.bal_err = Some(e);
            }
            Ok(b) => {
                self.l1w.bal_err = None;
                self.l1w.reads += 1;
                let first = self.l1w.start_bal.is_none();
                if first { self.l1w.start_bal = Some(b); }
                self.l1w.bal = Some(b);
                self.sh.lc1.wal_bal.store(b.max(1), Ordering::Relaxed);
                let min = self.lc1.k.wal_min.unwrap_or(MIN_DEF);
                if first {
                    self.rec(json!({"ev": "lc1_wallet", "what": "balance", "wallet": b58(&user), "bal": b, "min": min, "t": arbx::feeds::clock::now_ns()}));
                    self.line(format!("  LC1 WALLET {}: balance {:.4} SOL (the run's start for its spend; minimum {:.4} SOL){}", b58(&user), b as f64 / 1e9, min as f64 / 1e9,
                        if b < min { " -- BELOW THE MINIMUM: LC1 cannot send" } else { "" }));
                }
                // THE MINIMUM: a sending LC1 stops itself (back to log, lc1_stop + Telegram)
                if b < min && self.lc1.mode.sends() {
                    self.l1w.min_stops += 1;
                    self.lc1_stop_now("wallet_min", format!("the LC1 wallet {} holds {:.4} SOL < lc1_wallet_min_sol {:.4}", b58(&user), b as f64 / 1e9, min as f64 / 1e9));
                }
            }
        }
    }
    /// "lc1_nonces": a new path is read and claimed (never shared with the twin test's file); absent: the claim is let go
    fn lc1w_nonces(&mut self) {
        let want = self.lc1.k.nonces.clone();
        if want == self.l1w.nonce_for { return; }
        self.l1w.nonce_for = want.clone();
        let Some(path) = want else { nonce_release("lc1"); self.l1w.nonces = 0; self.l1w.nonce_err = None; return };
        let r = std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| noncefan::parse_file(&t)).and_then(|v| nonce_claim("lc1", &path, &v).map(|_| v.len()));
        match r {
            Ok(n) => {
                self.l1w.nonces = n; self.l1w.nonce_err = None;
                self.rec(json!({"ev": "lc1_wallet", "what": "nonces", "ok": true, "file": path, "n": n, "used_for_signing": false, "t": arbx::feeds::clock::now_ns()}));
                self.line(format!("  LC1 NONCES {path}: {n} account(s) CLAIMED for LC1 (never the twin test's; LC1's tries need no durable nonce: nothing signs with them)"));
            }
            Err(e) => {
                self.l1w.nonces = 0;
                self.l1w.nonce_err = Some(e.clone());
                self.rec(json!({"ev": "lc1_wallet", "what": "nonces", "ok": false, "file": path, "err": e, "t": arbx::feeds::clock::now_ns()}));
                self.line(format!("  LC1 NONCES {path} REFUSED ({e}): LC1 catch / probe / live are refused until the file is fixed or \"lc1_nonces\" removed [WARNING]"));
            }
        }
    }
    /// may LC1 send with its wallet (Ok without a wallet): a balance read, at or above the minimum, a claimed nonce file when one is set
    pub(super) fn lc1w_ready(&self) -> std::result::Result<(), String> {
        let Some(u) = self.l1w.user else { return Ok(()) };
        let min = self.lc1.k.wal_min.unwrap_or(MIN_DEF);
        match self.l1w.bal {
            None => return Err(format!("the LC1 wallet {}'s balance is not read yet{}", b58(&u), self.l1w.bal_err.as_ref().map(|e| format!(" ({e})")).unwrap_or_default())),
            Some(b) if b < min => return Err(format!("the LC1 wallet {} holds {:.4} SOL < lc1_wallet_min_sol {:.4}", b58(&u), b as f64 / 1e9, min as f64 / 1e9)),
            _ => {}
        }
        if let (Some(p), Some(e)) = (&self.l1w.nonce_for, &self.l1w.nonce_err) { return Err(format!("lc1_nonces {p} refused: {e}")); }
        Ok(())
    }
    /// lc1_apply: a sending mode the wallet is not ready for is REFUSED aloud (kept at log) -> the mode to set
    pub(super) fn lc1w_gate_mode(&mut self, want: c1w::Mode, path: &str) -> c1w::Mode {
        if !want.sends() { return want; }
        let Err(e) = self.lc1w_ready() else { return want };
        self.l1w.refusals += 1;
        self.lc1.m.mode = Some(c1w::Mode::Log);
        let mut j = json!({"key": c1w::K_MODE, "err": "refused (lc1_wallet_not_ready)", "why": e, "kept": "log", "path": path});
        j["ev"] = "presend_live_ledger_mode".into(); j["ok"] = false.into(); j["dip81"] = true.into(); j["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(j);
        self.line(format!("  PRESEND LIVE LEDGER MODES dip81: \"lc1\": \"{}\" is REFUSED, kept at log ({e}): LC1 sends only from a ready LC1 wallet", want.s()));
        c1w::Mode::Log
    }
    /// lc1_state.wallet / run_end (None without a wallet)
    pub(super) fn lc1w_json(&self) -> Option<serde_json::Value> {
        let u = self.l1w.user?;
        let w = self.lc1w();
        let min = self.lc1.k.wal_min.unwrap_or(MIN_DEF);
        let spent = match (self.l1w.start_bal, self.l1w.bal) { (Some(a), Some(b)) => Some((a as i64 - b as i64) as f64 / 1e9), _ => None };
        Some(json!({"address": b58(&u), "kind": w.as_ref().map(|w| w.kind), "src": w.as_ref().map(|w| w.src.clone()), "bal": self.l1w.bal.map(|b| b as f64 / 1e9),
            "start_bal": self.l1w.start_bal.map(|b| b as f64 / 1e9), "spent": spent, "min_sol": min as f64 / 1e9, "ready": self.lc1w_ready().is_ok(), "not_ready": self.lc1w_ready().err(),
            "reads": self.l1w.reads, "read_err": self.l1w.bal_err, "nonces": {"file": self.l1w.nonce_for, "n": self.l1w.nonces, "err": self.l1w.nonce_err, "used_for_signing": false},
            "conflicts": self.l1w.conflicts, "min_stops": self.l1w.min_stops, "refusals": self.l1w.refusals, "kill_switch": "run wallet only"}))
    }
    /// the status line's part ("" without a wallet)
    pub(super) fn lc1w_status(&self) -> String {
        let Some(u) = self.l1w.user else { return String::new() };
        let a = b58(&u);
        format!(" | LC1 wallet {}.. {}{}", &a[..8.min(a.len())], self.l1w.bal.map_or("balance not read".to_string(), |b| format!("{:.4} SOL", b as f64 / 1e9)),
            match (self.l1w.start_bal, self.l1w.bal) { (Some(s), Some(b)) => format!(" (spent {:+.4})", (s as i64 - b as i64) as f64 / 1e9), _ => String::new() })
    }
}
use super::lc1ctl as c1w;

#[cfg(test)]
#[path = "dip82c_lc1w_tests.rs"]
mod dip82c_lc1w_tests;
