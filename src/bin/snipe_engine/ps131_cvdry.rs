// =====================================================================================================================
// dip122, THE REPLAY TOOL AND THE TESTS ONLY (--sl1-replay .. --sl1-replay-live --sl1-replay-cv-live): A SMALL MODEL OF A CHAIN for CV's transactions. In a dry run nothing may leave this machine, so
// nothing would ever land; here each signed transaction of CV is TAKEN APART AGAIN FROM ITS BYTES and played: a buy or a sale lands so many slots behind its send, on what the tape's curve / pool
// stands at then, and the answer comes back as our own stream would bring it. So the whole way is driven by the engine's own code: pick, limits, lock, nonce, build, sign, fill seen, sale's word,
// sale, retry, the wait for a pool, the account's close, the books.
// WHAT IS CHECKED OF EVERY TRANSACTION, from its bytes: the nonce it names and the value it was built on (used once: every other copy is dead), our guard with its slot (landed later: fails), the create
//   of the coin's account (there already: fails), the curve / the pool and the coin it names, SOL in, least tokens out (fewer there: fails), tokens sold (not what we hold: fails), least SOL out, which
//   account is closed. A full curve takes nothing (6005).
// MODELLED, and every record of it says so: the landing ("land" slots), no pressure of ours in the price, pump's rounding. `lose`: every n-th transaction never lands; `dark`: every n-th lands and the
//   stream does not show it (our account must be asked).
// Nothing here runs in a run: `Sim::of` is None unless the replay tool (or a test) has set it up.
// =====================================================================================================================
use super::ps129_cvlive::{OwnTx, Said};
use super::*;
use arbx::cv::V_FULL;
use arbx::cv_live::PoolI;
use arbx::gd::{self, PoolSt};
use arbx::snipe_build as sb;

#[derive(Clone)]
pub struct Params { pub land: u64, pub lose: u64, pub dark: u64, pub alt: Option<Arc<build::Alt>>, /// `--sl1-replay-cv-port`: every copy ALSO goes the real way out, to the dry run's lanes (closed ports of this machine, checked at the start): for the times alone
    pub port: Option<tokio::runtime::Handle>, /// from handing a copy over to its task's first step, us
    pub step: Arc<Mutex<Vec<f32>>>, /// `--sl1-replay-cv-stuck N` / `-cv-never N`: every sale of one coin in N fails on chain / never lands at all
    pub stuck: u64, pub never: u64, /// where each coin's curve stands on the tape (only behind a restart: nobody tells the live thread of a coin it finds again)
    pub tape: Option<Arc<Mutex<FxHashMap<Pk, (u64, u64)>>>> }
static SET: Mutex<Option<Params>> = Mutex::new(None);
pub fn set(p: Option<Params>) { *SET.lock().unwrap_or_else(|e| e.into_inner()) = p; }
pub fn params() -> Option<Params> { SET.lock().unwrap_or_else(|e| e.into_inner()).clone() }
const RENT: i64 = crate::T22_ATA_RENT as i64;
#[derive(Clone, Copy, Debug, Default)]
struct Coin { curve: (u64, u64), v: f64, pool: Option<(PoolI, PoolSt)>, slot: u64 }
/// one transaction as its bytes say it
#[derive(Clone, Debug)]
pub struct Read { pub sig: [u8; 64], pub signer: Pk, pub hash: [u8; 32], pub nonce: Option<Pk>, pub tip: u64, pub tips: u64, pub cu_limit: u64, pub cu_price: u64, pub deadline: Option<u64>, pub create: Option<Pk>, pub close: Vec<Pk>, /// (a buy, in the pool, the coin, curve or pool account, amount in, least out, its place)
    pub trade: Option<(bool, bool, Pk, Pk, u64, u64, u8)>, pub i_guard: u8, pub i_create: u8, pub words: Vec<serde_json::Value>, pub bytes: usize }
/// the bytes, taken apart
pub fn read(raw: &[u8], user: &Pk, guard: &ps43_guard::G43, alt: Option<&build::Alt>, slot: u64) -> std::result::Result<Read, String> {
    let (tx, n) = arbx::tx::parse_wire(raw).ok_or("not a transaction")?; if n != raw.len() { return Err("bytes behind it".into()); } let mut keys = tx.keys.clone();
    for w in [true, false] { for l in &tx.lookups { let a = alt.filter(|a| a.key == l.table).ok_or("a lookup table nobody knows")?; for i in if w { &l.writable } else { &l.readonly } { keys.push(a.index.iter().find(|x| x.1 == i).map(|x| *x.0).ok_or("an index the table does not have")?); } } }
    // (the recent blockhash stands behind the static keys: 1 signature, the version byte, the header)
    let at = 65 + 1 + 3 + if tx.keys.len() > 127 { 2 } else { 1 } + 32 * tx.keys.len(); let hash: [u8; 32] = raw.get(at..at + 32).and_then(|b| b.try_into().ok()).ok_or("no hash")?;
    let mut r = Read { sig: tx.sig, signer: keys[0], hash, bytes: raw.len(), nonce: None, tip: 0, tips: 0, cu_limit: 0, cu_price: 0, deadline: None, create: None, close: Vec::new(), trade: None, i_guard: 0, i_create: 0, words: Vec::new() }; let u = |d: &[u8], o: usize| d.get(o..o + 8).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap()));
    for (i, x) in tx.ixs.iter().enumerate() {
        let p = keys[x.program as usize]; let d = &x.data; let k = |j: usize| x.accounts.get(j).map_or([0; 32], |a| keys[*a as usize]); let i = i as u8;
        let w = if p == [0; 32] && d.get(..4) == Some(&[4, 0, 0, 0]) { r.nonce = Some(k(0)); serde_json::json!({"what": "advance_nonce", "account": b58(&k(0))}) }
            else if p == [0; 32] && d.get(..4) == Some(&[2, 0, 0, 0]) { if r.trade.is_none() && r.create.is_none() && r.cu_limit == 0 { r.tip += u(d, 4); r.tips += 1; serde_json::json!({"what": "tip", "lamports": u(d, 4), "to": b58(&k(1))}) } else { serde_json::json!({"what": "wrap", "lamports": u(d, 4), "to": b58(&k(1))}) } }
            else if p == arbx::tx::COMPUTE_BUDGET && d.first() == Some(&2) { r.cu_limit = d.get(1..5).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()) as u64); serde_json::json!({"what": "cu_limit", "units": r.cu_limit}) }
            else if p == arbx::tx::COMPUTE_BUDGET && d.first() == Some(&3) { r.cu_price = u(d, 1); serde_json::json!({"what": "cu_price", "micro_lamports": r.cu_price}) }
            else if p == guard.program { r.i_guard = i; r.deadline = (slot.saturating_sub(2)..slot + 12).find(|s| guard.ix(*user, *s, &ps43_guard::HSet::default(), 0, None).data == *d); serde_json::json!({"what": "our_guard", "lands_at_or_before": r.deadline, "program": b58(&p)}) }
            else if p == *pda::ATA_PROGRAM { let idem = d.first() == Some(&1); if !idem { r.create = Some(k(3)); r.i_create = i; } serde_json::json!({"what": if idem { "create_account_if_missing" } else { "create_account" }, "coin": b58(&k(3)), "owner": b58(&k(2)), "account": b58(&k(1))}) }
            else if d.len() == 1 && d[0] == 9 { r.close.push(k(0)); serde_json::json!({"what": "close_account", "account": b58(&k(0))}) } else if d.len() == 1 && d[0] == 17 { serde_json::json!({"what": "sync"}) }
            else if p == *snipe::PUMP && d.starts_with(&sb::BUY_EXACT_QUOTE_IN_V3_DISC) { r.trade = Some((true, false, k(1), k(5), u(d, 8), u(d, 16), i)); serde_json::json!({"what": "curve_buy", "coin": b58(&k(1)), "curve": b58(&k(5)), "user": b58(&k(8)), "sol_in": u(d, 8), "least_tokens": u(d, 16)}) }
            else if p == *snipe::PUMP && d.starts_with(&sb::SELL_V3_DISC) { r.trade = Some((false, false, k(1), k(5), u(d, 8), u(d, 16), i)); serde_json::json!({"what": "curve_sale", "coin": b58(&k(1)), "curve": b58(&k(5)), "user": b58(&k(8)), "tokens": u(d, 8), "least_sol": u(d, 16)}) }
            else if p == *gd::PUMPSWAP && d.starts_with(&gd::DISC_BUY_EXACT_QUOTE_IN) { r.trade = Some((true, true, k(3), k(0), u(d, 8), u(d, 16), i)); serde_json::json!({"what": "pool_buy", "coin": b58(&k(3)), "pool": b58(&k(0)), "user": b58(&k(1)), "sol_in": u(d, 8), "least_tokens": u(d, 16)}) }
            else if p == *gd::PUMPSWAP && d.starts_with(&gd::DISC_SELL) { r.trade = Some((false, true, k(3), k(0), u(d, 8), u(d, 16), i)); serde_json::json!({"what": "pool_sale", "coin": b58(&k(3)), "pool": b58(&k(0)), "user": b58(&k(1)), "tokens": u(d, 8), "least_sol": u(d, 16)}) }
            else { return Err(format!("instruction {i}: {} with {} bytes: not one of ours", b58(&p), d.len())) }; r.words.push(w);
    }
    Ok(r)
}
#[derive(Clone, Debug, Default)]
pub struct SimN { pub sent: u64, pub copies: u64, pub bought: u64, pub sold: u64, pub failed: u64, pub dead: u64, pub lost: u64, pub dark: u64, pub bad: Vec<String>, /// what the wallet's SOL changed by, all in
    pub wallet: i64 }
/// is the coin one of the N-th ones?
fn one_in(m: &Pk, n: u64) -> bool { n > 0 && u64::from_le_bytes(m[8..16].try_into().unwrap()) % n == 0 }
/// the tape's trades, for a bag found again at a start
pub fn trades(v: &[arbx::dip::TradeEvent]) { if let Some(t) = params().and_then(|p| p.tape) { let mut m = t.lock().unwrap_or_else(|e| e.into_inner()); for x in v { m.insert(x.mint, (x.vsol, x.vtok)); } } }
pub struct Sim { p: Params, user: Pk, g: ps43_guard::G43, nonces: Option<Arc<noncefan::Pool>>, vals: FxHashMap<Pk, [u8; 32]>, coins: FxHashMap<Pk, Coin>, /// our accounts: tokens in them
    have: FxHashMap<Pk, u64>, q: Vec<(u64, Read)>, sigs: FxHashSet<[u8; 64]>, asked: Vec<(u64, u64, Pk, bool)>, pub recs: Vec<serde_json::Value>, pub n: SimN, k: u64, slot: u64, /// a sale that failed at its floor: what it would have brought, its floor
    would: Option<(u64, u64)> }
impl Sim {
    pub fn of(user: Pk, nonces: Option<Arc<noncefan::Pool>>, g: (Pk, Option<Pk>)) -> Option<Sim> { let p = params()?; let g = super::ps101_sl1live::guard(g.0, g.1); Some(Sim { p, user, g, nonces, vals: FxHashMap::default(), coins: FxHashMap::default(), have: FxHashMap::default(), q: Vec::new(), sigs: FxHashSet::default(), asked: Vec::new(), recs: Vec::new(), n: SimN::default(), k: 0, slot: 0, would: None }) }
    /// a bag an earlier engine left: its tokens are in the model's wallet; its pool, when the bags file names one, stands at a MADE-UP state (as pools open: nobody has shown it to this engine)
    pub fn holds(&mut self, m: Pk, tokens: u64, pool: Option<PoolI>) { self.have.insert(m, tokens); if let Some(p) = pool { self.coins.entry(m).or_default().pool = Some((p, PoolSt { base: 206_900_000_000_000, quote: 85_000_000_000, vq: 0, lp: 20, proto: 5, cr: 95 })); } }
    pub fn sees(&mut self, m: Pk, curve: Option<(u64, u64)>, pool: Option<(PoolI, PoolSt)>, v: f64, slot: u64) { let c = self.coins.entry(m).or_default(); if let Some(x) = curve { c.curve = x; c.v = v; } if pool.is_some() { c.pool = pool; } c.slot = slot; }
    pub fn sent(&mut self, lane: &str, raw: &[u8], clock: u64) {
        self.n.copies += 1; let r = match read(raw, &self.user, &self.g, self.p.alt.as_deref(), clock) { Ok(r) => r, Err(e) => { self.n.bad.push(e.clone()); self.recs.push(serde_json::json!({"ev": "cv_dry_tx", "lane": lane, "err": e})); return } };
        // (a sale is one transaction over several lanes)
        if !self.sigs.insert(r.sig) { return; } self.k += 1; self.n.sent += 1;
        self.recs.push(serde_json::json!({"ev": "cv_dry_tx", "label": "DRY", "lane": lane, "sig": bs58::encode(&r.sig).into_string(), "bytes": r.bytes, "clock": clock, "tip": r.tip, "deadline": r.deadline, "instructions": r.words})); let lost = self.p.lose > 0 && self.k % self.p.lose == 0 || r.trade.is_some_and(|t| !t.0 && one_in(&t.2, self.p.never)); if lost { self.n.lost += 1; return; } self.q.push((clock + self.p.land, r));
    }
    pub fn ask(&mut self, n: u64, m: Pk, chain: bool) { self.asked.push((self.slot + 2, n, m, chain)); }
    /// a coin we hold that no stream has shown this engine: where the tape says its curve stands
    fn from_tape(&mut self) { let Some(m) = &self.p.tape else { return }; let m = m.lock().unwrap_or_else(|e| e.into_inner()); for k in self.have.keys() { if let Some(c) = m.get(k) { let w = self.coins.entry(*k).or_default(); if w.pool.is_none() && w.slot == 0 { w.curve = *c; w.v = c.0 as f64 / 1e9; } } } }
    fn value(&self, k: &Pk) -> Option<[u8; 32]> { self.vals.get(k).copied() }
    /// what has landed by slot `c`, and the answers a node would give
    pub fn due(&mut self, c: u64) -> (Vec<OwnTx>, Vec<Said>) {
        if c <= self.slot { return (Vec::new(), Vec::new()); } self.slot = c; self.from_tape(); let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.q).into_iter().partition(|x| x.0 <= c); self.q = later; let mut own = Vec::new();
        for (slot, r) in now { if let Some((x, dark)) = self.land(slot, &r) { if dark { self.n.dark += 1; } else { own.push(x); } } }
        let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.asked).into_iter().partition(|x| x.0 <= c && (!x.3 || x.0 + 200 <= c || self.coins.contains_key(&x.2))); self.asked = later;
        let said = now.into_iter().map(|(_, n, m, chain)| { let w = self.coins.get(&m).copied().unwrap_or_default(); Said { n, tokens: Some(Some(self.have.get(&m).copied().unwrap_or(0))), curve: chain.then_some((w.curve.0, w.curve.1, w.v > V_FULL)).filter(|x| x.0 > 0), pool: w.pool.filter(|_| chain) } }).collect(); (own, said)
    }
    fn land(&mut self, slot: u64, r: &Read) -> Option<(OwnTx, bool)> {
        // a durable nonce: good while the account has the value the transaction was built on; landed (or failed on chain) it has another
        if let Some(k) = r.nonce { let v = self.value(&k).unwrap_or(r.hash); if v != r.hash { self.n.dead += 1; return None; } let mut w = r.hash; w[24..].copy_from_slice(&(slot ^ self.k << 20 ^ 0x5A).to_le_bytes()); self.vals.insert(k, w);
            if let Some(p) = &self.nonces { if let Some(i) = p.keys.iter().position(|x| *x == k) { let _ = p.observe(i, slot, Ok(w)); } } }
        let fee = 5_000 + (r.cu_limit * r.cu_price).div_ceil(1_000_000); let mut x = OwnTx { sig: r.sig, slot, idx: 40, ok: false, err: None, err_ix: None, fee, delta: Some(-(fee as i64)), trade: None, t: now_ns() };
        let dark = self.p.dark > 0 && self.k % self.p.dark == 0; let mut no = |x: &mut OwnTx, i: u8, e: u32| { x.err = Some(e); x.err_ix = Some(i); };
        if r.signer != self.user { self.n.bad.push("not signed by our wallet".into()); return None; }
        if r.deadline.is_some_and(|d| slot > d) { no(&mut x, r.i_guard, 1); } else if let Some(m) = r.create.filter(|m| self.have.contains_key(m)) { let _ = m; no(&mut x, r.i_create, 0); }
        else if let Some((buy, in_pool, m, acct, amt, least, i)) = r.trade {
            let w = self.coins.get(&m).copied().unwrap_or_default(); let tips = r.tip as i64;
            if in_pool { match w.pool { None => { self.n.bad.push("a pool nobody saw".into()); no(&mut x, i, 3012); } Some((p, _)) if p.pool != acct => { self.n.bad.push("another coin's pool".into()); no(&mut x, i, 2006); } Some((_, st)) => if buy { match st.buy_out(amt) { Some(t) if t >= least => { self.have.insert(m, t); x.ok = true; x.trade = Some((acct, true, t, amt)); x.delta = Some(-(amt as i64) - fee as i64 - tips - RENT); } _ => no(&mut x, i, gd::ERR_BUY_CAP) } } else { self.sale(&mut x, r, m, acct, amt, least, i, st.sell_out(amt).unwrap_or(0), fee as i64 + tips, &mut no); } } }
            else { if acct != sb::bonding_curve(&m) { self.n.bad.push("not the coin's curve".into()); no(&mut x, i, 2006); } else if w.v > V_FULL { no(&mut x, i, super::ps129_cvlive::E_FULL); } else if buy { let t = arbx::cv_live::curve_out(w.curve.0 as f64, w.curve.1 as f64, amt, 125) as u64; if t >= least { self.have.insert(m, t); x.ok = true; x.trade = Some((m, true, t, amt)); x.delta = Some(-(amt as i64) - fee as i64 - tips - RENT); } else { no(&mut x, i, 6042); } }
                else { let o = (arbx::dip::sell_sol_out(w.curve.0, w.curve.1, amt) as f64 * 0.9875) as u64; self.sale(&mut x, r, m, m, amt, least, i, o, fee as i64 + tips, &mut no); } }
        } else if let Some(a) = r.close.first() {
            // the close of an empty account alone
            match self.have.iter().find(|(m, _)| [*pda::TOKEN_2022, *pda::TOKEN_PROGRAM].iter().any(|p| pda::ata(&self.user, m, p) == *a)).map(|(m, t)| (*m, *t)) { Some((m, 0)) => { self.have.remove(&m); x.ok = true; x.delta = Some(RENT - fee as i64 - r.tip as i64); } _ => no(&mut x, 2, 11) }
        }
        if x.ok { match x.trade { Some((_, true, ..)) => self.n.bought += 1, Some(_) => self.n.sold += 1, None => {} } } else { self.n.failed += 1; } self.n.wallet += x.delta.unwrap_or(0);
        self.recs.push(serde_json::json!({"ev": "cv_dry_land", "label": "MODELLED", "sig": bs58::encode(&x.sig).into_string(), "slot": slot, "ok": x.ok, "err": x.err, "err_ix": x.err_ix, "trade": x.trade.map(|t| serde_json::json!([b58(&t.0), t.1, t.2, t.3])), "delta": x.delta, "dark": dark, "under_its_floor": self.would.take()})); Some((x, dark))
    }
    #[allow(clippy::too_many_arguments)]
    fn sale(&mut self, x: &mut OwnTx, r: &Read, m: Pk, id: Pk, amt: u64, least: u64, i: u8, out: u64, paid: i64, no: &mut dyn FnMut(&mut OwnTx, u8, u32)) {
        if one_in(&m, self.p.stuck) { no(x, i, 6003); return; } let have = self.have.get(&m).copied(); if have.is_none() { no(x, i, 3012); return; } if have != Some(amt) && amt > have.unwrap_or(0) { no(x, i, 1); return; } if out < least { self.would = Some((out, least)); no(x, i, 6004); return; }
        let ours = r.close.iter().any(|a| [*pda::TOKEN_2022, *pda::TOKEN_PROGRAM].iter().any(|p| pda::ata(&self.user, &m, p) == *a)); let left = have.unwrap() - amt; if ours && left > 0 { no(x, i + 1, 11); return; }
        if ours { self.have.remove(&m); } else { self.have.insert(m, left); } x.ok = true; x.trade = Some((id, false, amt, out)); x.delta = Some(out as i64 - paid + if ours { RENT } else { 0 });
    }
    /// the real way out, to a closed port of this machine
    pub fn port(&self, path: &Arc<send::Path>, raw: &Arc<Vec<u8>>) { let Some(h) = &self.p.port else { return }; let (path, raw, s, t) = (path.clone(), raw.clone(), self.p.step.clone(), Instant::now()); h.spawn(async move { { let mut v = s.lock().unwrap_or_else(|e| e.into_inner()); if v.len() < 100_000 { v.push(t.elapsed().as_secs_f32() * 1e6); } } let _ = path.send_prepaid(&raw, None).await; }); }
    pub fn json(&self) -> serde_json::Value { let n = &self.n; let mut v = self.p.step.lock().unwrap_or_else(|e| e.into_inner()).clone(); v.sort_by(f32::total_cmp); let q = |x: f64| v.get((v.len() as f64 * x) as usize).copied(); serde_json::json!({"label": "MODELLED", "transactions": n.sent, "copies": n.copies, "bought": n.bought, "sold": n.sold, "failed": n.failed, "dead_copies": n.dead, "lost": n.lost, "dark": n.dark, "not_ours": n.bad, "wallet": n.wallet, "accounts_left": self.have.len(), "us_handed_over_to_its_tasks_first_step": [q(0.5), q(0.99), v.len()], "land": self.p.land}) }
}
fn now_ns() -> u64 { arbx::feeds::clock::now_ns() }

// ---------------------------------------------------------------------------------------------------------------- where the main loop stands in a run
/// THE REPLAY TOOL's stand-in for the main loop: it takes CV's questions for a coin from the queue the loop would take them from and hands them to the same code (`cv_ask`). `--sl1-replay-cv-live`; `-land N`
/// (a transaction lands N slots behind its send, default 1), `-lose N`, `-dark N` (every N-th transaction never lands / lands unseen)
pub struct Pump { mrx: tokio::sync::mpsc::UnboundedReceiver<Msg>, alt: build::Alt, pub asks: u64, /// `--sl1-replay-cv-stop N`: the program ends itself on the spot, nothing wound down, once CV has N bags open (the proof of a restart)
    stop: u64 }
impl Pump {
    pub fn start(p: &mut PsLive, lanes: &Arc<send::Paths>, outp: &str, argv: &[String]) -> anyhow::Result<Pump> {
        let arg = |k: &str, d: u64| argv.iter().position(|x| x == k).and_then(|i| argv.get(i + 1)).and_then(|x| x.parse().ok()).unwrap_or(d); if !p.cfg.dry { anyhow::bail!("--sl1-replay-cv-live: only in a dry run (--sl1-replay-live)"); } let user = p.user;
        let nonces: Vec<(Pk, [u8; 32])> = (0..16u8).map(|i| { let (mut a, mut v) = ([0xD0u8; 32], [0x1Eu8; 32]); a[0] = i; v[0] = i; (a, v) }).collect(); let _ = noncefan::POOL.set(Arc::new(noncefan::Pool::new(&nonces)));
        let list: Vec<Pk> = arbx::markhor_alt::list(&user, p.cx68.allowlist).into_iter().map(|e| e.key).collect(); let alt = build::Alt::new([0xA7; 32], &list);
        if let Some(spec) = argv.iter().position(|x| x == "--sl1-replay-cv-routes").and_then(|i| argv.get(i + 1)) { let r = lat::parse_routes(spec, lanes)?; let _ = lat::ROUTES.set(r); }
        set(Some(Params { land: arg("--sl1-replay-cv-land", 1), lose: arg("--sl1-replay-cv-lose", 0), dark: arg("--sl1-replay-cv-dark", 0), alt: Some(Arc::new(build::Alt::new([0xA7; 32], &list))), step: Default::default(), stuck: arg("--sl1-replay-cv-stuck", 0), never: arg("--sl1-replay-cv-never", 0), tape: argv.iter().any(|x| x == "--sl1-replay-caps-on").then(Default::default), port: if argv.iter().any(|x| x == "--sl1-replay-cv-port") { if let Some(l) = lanes.list.iter().find(|l| !l.host().starts_with("127.0.0.1")) { anyhow::bail!("--sl1-replay-cv-port: lane {} is not on this machine", l.name); } Some(tokio::runtime::Handle::try_current()?) } else { None } }));
        let (mtx, mrx) = tokio::sync::mpsc::unbounded_channel::<Msg>(); p.mtx = mtx; p.path = lanes.list.first().cloned(); let f = format!("{outp}.cvbook"); if !argv.iter().any(|x| x == "--sl1-replay-caps-on") { let _ = std::fs::remove_file(&f); } p.cv.lv.path = Some(f); p.cv_start();
        eprintln!("sl1 replay: CV's dry chain is on: a transaction lands {} slot(s) behind its send (MODELLED); lanes {}", arg("--sl1-replay-cv-land", 1), lanes.list.iter().map(|l| l.name.as_str()).collect::<Vec<_>>().join("+")); Ok(Pump { mrx, alt, asks: 0, stop: arg("--sl1-replay-cv-stop", 0) })
    }
    pub fn msgs(&mut self, p: &mut PsLive) {
        if self.stop > 0 && p.cvl_open() as u64 >= self.stop { eprintln!("sl1 replay: STOPPED HARD at slot {} with {} of CV's bags open", p.sh.slot.load(Ordering::Relaxed), p.cvl_open()); std::process::exit(9); }
        while let Ok(m) = self.mrx.try_recv() { if let Msg::Cv(a) = m { self.asks += 1; p.cv_ask(*a, &|_| false); } }
        if p.cv.lv.k.alt.is_some() && p.cv.on && p.cv.lv.sh.alt.lock().unwrap_or_else(|e| e.into_inner()).is_none() { let a = build::Alt { key: self.alt.key, index: self.alt.index.clone() }; p.cvl_alt_is(Some(a)); }
    }
    /// as fast as the tape goes: both of CV's threads have taken what this slot gave them
    pub fn keep_up(&mut self, p: &mut PsLive) { let t = Instant::now(); while (p.cv.tap.as_ref().is_some_and(|t| !t.is_empty()) || p.cv.lv.tx.as_ref().is_some_and(|t| !t.is_empty())) && t.elapsed() < Duration::from_secs(30) { self.msgs(p); std::thread::sleep(Duration::from_micros(20)); } self.msgs(p); }
}
