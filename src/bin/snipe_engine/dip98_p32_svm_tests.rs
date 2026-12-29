// =====================================================================================================================
// dip98: P32'S SIGNED TRANSACTIONS IN THE REAL PUMPSWAP PROGRAM (24 Dec, the lead's order). The arm's own live thread (ps95_live.rs) signs its
// tries, sales and closes as in a run; each goes byte for byte into LiteSVM (program/pp1-svm, a child process) that holds the REAL program files
// and REAL accounts; the program's own events go back to the thread. Checked to the unit: the tokens and the SOL against the arm's forecast,
// the wallet against the arm's own result, the fee split, the pool after each trade against the state the arm holds.
//   P32_SVM=<pp1-svm binary> [P32_ONLY=name] cargo test ... dip98_p32_svm -- --ignored --nocapture
// Two program sets: October's (program/venue-harness/fixtures/programs) and the chain's of 24 Dec (program/pp1-svm/fixtures/chain-1224).
// =====================================================================================================================
use super::*;
use base64::Engine as _;
use std::collections::BTreeMap;
use std::io::{BufRead, Write};
type POut = super::Out;

const MS: u64 = 1_000_000;
const T0: u64 = 1_798_100_000_000_000_000;
const S0: u64 = 485_400_000;
const SOL: u64 = 1_000_000_000;
const SIZE: u64 = 490_000_000;
const LH: &str = "L2TExMFKdjpN9kozasaurPirfHy9P8sbXoAN1qA3S95";
fn root() -> String { format!("{}/program", env!("CARGO_MANIFEST_DIR")) }
fn hexs(b: &[u8]) -> String { if b.is_empty() { return "-".into(); } b.iter().map(|x| format!("{x:02x}")).collect() }
fn unhex(s: &str) -> Vec<u8> { if s == "-" { return vec![]; } (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect() }
fn key(i: u8) -> SigningKey { SigningKey::from_bytes(&[i; 32]) }
fn pubk(i: u8) -> Pk { key(i).verifying_key().to_bytes() }

#[derive(Clone, Debug)]
struct Acc { owner: Pk, lam: u64, data: Vec<u8> }
#[derive(Debug)]
struct Res { ok: bool, cu: u64, fee: u64, evs: Vec<Vec<u8>>, ix: Option<u8>, code: Option<u32>, err: String }
struct Vm { ch: std::process::Child, w: std::process::ChildStdin, r: std::io::BufReader<std::process::ChildStdout>, slot: u64 }
impl Drop for Vm { fn drop(&mut self) { let _ = self.ch.kill(); let _ = self.ch.wait(); } }
impl Vm {
    fn new(progs: &[(&str, String)]) -> Vm {
        let bin = std::env::var("P32_SVM").expect("P32_SVM: the pp1-svm binary");
        let mut ch = std::process::Command::new(bin).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
        let (w, r) = (ch.stdin.take().unwrap(), std::io::BufReader::new(ch.stdout.take().unwrap()));
        let mut v = Vm { ch, w, r, slot: 0 };
        for (k, f) in progs { assert!(v.ask(&format!("prog {k} {f}")).starts_with("ok")); }
        v.at(S0);
        v
    }
    fn ask(&mut self, c: &str) -> String { writeln!(self.w, "{c}").unwrap(); self.w.flush().unwrap(); let mut l = String::new(); assert!(self.r.read_line(&mut l).unwrap() > 0, "the simulator died at {}", &c[..c.len().min(120)]); l.trim_end().to_string() }
    fn at(&mut self, slot: u64) { if slot != self.slot { self.slot = slot; let t = T0 / 1_000_000_000 + (slot - S0) / 5; self.ask(&format!("slot {slot} {t}")); } }
    fn put(&mut self, k: &Pk, a: &Acc) { let c = format!("acct {} {} {} {}", b58(k), b58(&a.owner), a.lam, hexs(&a.data)); assert_eq!(self.ask(&c), "ok"); }
    fn get(&mut self, k: &Pk) -> Option<Acc> { let a = self.ask(&format!("get {}", b58(k))); if a == "none" { return None; } let f: Vec<&str> = a.split(' ').collect(); Some(Acc { owner: pk(f[0]), lam: f[1].parse().unwrap(), data: unhex(f[2]) }) }
    fn lam(&mut self, k: &Pk) -> u64 { self.get(k).map_or(0, |a| a.lam) }
    fn tok(&mut self, k: &Pk) -> u64 { self.get(k).filter(|a| a.data.len() >= 72).map_or(0, |a| u64::from_le_bytes(a.data[64..72].try_into().unwrap())) }
    fn tx(&mut self, raw: &[u8]) -> Res {
        let a = self.ask(&format!("tx {}", hexs(raw)));
        let f: Vec<&str> = a.split(' ').collect();
        let evs = if f[3] == "-" { vec![] } else { f[3].split(',').map(|e| unhex(e.split_once(':').unwrap().1)).filter(|e| e[..8] == gd::EV_CPI).map(|e| e[8..].to_vec()).collect() };
        // InstructionError(7,Custom(6040))
        let (mut ix, mut code) = (None, None);
        if let Some(x) = f[4].strip_prefix("InstructionError(") { ix = x.split(',').next().and_then(|x| x.parse().ok()); code = x.split_once("Custom(").and_then(|x| x.1.split(')').next()).and_then(|x| x.parse().ok()); }
        Res { ok: f[0] == "ok", cu: f[1].parse().unwrap(), fee: f[2].parse().unwrap(), evs, ix, code, err: format!("{} {}", f[4], f[5]) }
    }
}
/// a token account as the token program writes it (WSOL: native, its rent apart)
fn token_acc(mint: &Pk, owner: &Pk, amount: u64) -> Acc {
    const RENT: u64 = 5_080 * (165 + 128);
    let mut d = vec![0u8; 165];
    d[..32].copy_from_slice(mint); d[32..64].copy_from_slice(owner); d[64..72].copy_from_slice(&amount.to_le_bytes()); d[108] = 1;
    d[109] = 1; d[113..121].copy_from_slice(&RENT.to_le_bytes());
    Acc { owner: *arbx::pda::TOKEN_PROGRAM, lam: RENT + amount, data: d }
}

/// one pool: its accounts (real, or a real one with `edit`ed fields), what the arm would know of it
#[derive(Clone)]
struct Fx { name: String, pool: Pk, acc: BTreeMap<Pk, Acc>, made: bool }
impl Fx {
    fn p(&self) -> &[u8] { &self.acc[&self.pool].data }
    fn pk(&self, o: usize) -> Pk { self.p()[o..o + 32].try_into().unwrap() }
    fn v(&self) -> i128 { if self.p().len() < 261 { 0 } else { i128::from_le_bytes(self.p()[245..261].try_into().unwrap()) } }
    fn id(&self) -> PoolId { PoolId { pool: self.pool, mint: self.pk(43), coin_creator: self.pk(211), base_prog: self.acc[&self.pk(43)].owner, fee_to: [0; 32] } }
    fn edit(&self, name: &str, f: impl Fn(&mut Vec<u8>)) -> Fx { let mut x = self.clone(); x.name = format!("{} {name}", self.name); x.made = true; f(&mut x.acc.get_mut(&self.pool).unwrap().data); x }
}
fn b64(v: &serde_json::Value) -> Vec<u8> { base64::engine::general_purpose::STANDARD.decode(v.as_str().unwrap()).unwrap() }
/// (October's pools with their accounts, the pool of 24 Dec, the shared accounts of 24 Dec: GlobalConfig, fee config)
fn load() -> (Vec<Fx>, Fx, BTreeMap<Pk, Acc>) {
    let one = |k: &str, v: &serde_json::Value| (pk(k), Acc { owner: pk(v["owner"].as_str().unwrap()), lam: v["lamports"].as_u64().unwrap(), data: b64(&v["data"]) });
    let mut old = Vec::new();
    let mut fl: Vec<_> = std::fs::read_dir(format!("{}/venue-harness/fixtures/pools", root())).unwrap().map(|e| e.unwrap().path()).filter(|p| p.file_name().unwrap().to_str().unwrap().starts_with("PumpSwap-")).collect();
    fl.sort();
    for f in fl {
        let j: serde_json::Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
        // P32 trades WSOL-quote pools only
        if j["token1"] != b58(&gd::WSOL) { continue; }
        let acc = j["accounts"].as_array().unwrap().iter().filter(|a| !a["executable"].as_bool().unwrap_or(false)).map(|a| one(a["pubkey"].as_str().unwrap(), a)).collect();
        let p = j["pool"].as_str().unwrap();
        old.push(Fx { name: p[..4].into(), pool: pk(p), acc, made: false });
    }
    let j: serde_json::Value = serde_json::from_slice(&std::fs::read(format!("{}/pp1-svm/fixtures/chain-1224/accounts.json", root())).unwrap()).unwrap();
    let acc: BTreeMap<Pk, Acc> = j["accounts"].as_object().unwrap().iter().map(|(k, v)| one(k, v)).collect();
    let p = j["npool"].as_str().unwrap();
    let cfg = acc.iter().filter(|(k, _)| **k == *gd::GLOBAL_CONFIG || **k == *gd::FEE_CONFIG).map(|(k, v)| (*k, v.clone())).collect();
    (old, Fx { name: p[..4].into(), pool: pk(p), acc, made: false }, cfg)
}

/// the live thread with the simulator behind it
struct S { l: Lv, rx: crossbeam_channel::Receiver<POut>, r: Vec<serde_json::Value>, vm: Vm, id: PoolId, st: PoolSt, now: u64, clock: u64, idx: u32, bad: Vec<String>, note: Vec<String>, cu: BTreeMap<&'static str, u64>, chain_rc: gd::Recipients, up: u64 }
fn bh() { *BLOCKHASH_CACHE.lock().unwrap() = Some(([0x5B; 32], Instant::now(), 1_000)); }
fn at(slot: u64, ms: u64) -> u64 { T0 + ((slot - S0) * 216 + ms) * MS }
const ME: u8 = 7;
const OTHER: u8 = 8;
impl S {
    fn new(vm: Vm, fx: &Fx, keys: &str) -> S {
        // the guard as every engine start verifies it on chain: "slot <= deadline"
        let _ = SLOT_GUARD.set((GuardEnc { disc: 15, op: 5, acct: false }, 2)); bh();
        let (tx, rx) = crossbeam_channel::unbounded();
        let c = ctl_parse(format!("{{\"pp1\": \"live\", {}{keys}}}", super::dip95_live_tests::LANES).as_bytes(), &Keys::default(), SOL).unwrap();
        assert!(c.errs.is_empty(), "{:?}", c.errs);
        let sh = Arc::new(LSh::default());
        sh.live.store(true, Ordering::SeqCst);
        let l = Lv::new(c.k, pubk(ME), Arc::new(key(ME)), Arc::new(rpc::Rpc::new("http://127.0.0.1:9".into())), tx, sh, Wire::Test(super::dip95_live_tests::paths(), Vec::new()), true);
        let mut s = S { l, rx, r: Vec::new(), vm, id: fx.id(), st: PoolSt::default(), now: at(S0, 0), clock: S0, idx: 1, bad: Vec::new(), note: Vec::new(), cu: BTreeMap::new(), chain_rc: gd::Recipients::default(), up: 0 };
        let g = s.vm.get(&gd::GLOBAL_CONFIG).unwrap().data;
        s.chain_rc = gd::Recipients::from_global(&g).unwrap();
        if fx.p()[243] == 1 { s.chain_rc.protocol = (0..7).map(|i| g[418 + 32 * i..450 + 32 * i].try_into().unwrap()).collect(); }
        s.l.step(s.now, S0);
        s
    }
    /// the arm's forecast from the state before, with the fees that state's last trade paid; when the trade itself paid another tier: with those
    fn at_fees(&mut self, st: PoolSt, e: &[u8]) -> PoolSt { let Some(pool::Ev::Trade(t)) = pool::event(e) else { return st }; if (t.lp_bps, t.proto_bps, t.cr_bps) != (st.lp, st.proto, st.cr) { self.note.push(format!("FEE TIER changed at our trade: {}/{}/{} -> {}/{}/{} (the forecast is off by that)", st.lp, st.proto, st.cr, t.lp_bps, t.proto_bps, t.cr_bps)); } PoolSt { lp: t.lp_bps, proto: t.proto_bps, cr: t.cr_bps, ..st } }
    fn ck(&mut self, what: &str, got: i128, want: i128) { if got != want { self.bad.push(format!("{what}: {got}, expected {want} (off {})", got - want)); } }
    fn go(&mut self, slot: u64, ms: u64) { bh(); let t = at(slot, ms); while self.now + 2 * MS <= t { self.now += 2 * MS; self.clock = S0 + (self.now - T0) / (216 * MS); self.l.step(self.now, self.clock); } self.take(); }
    fn take(&mut self) { self.r.extend(self.rx.try_iter().filter_map(|o| o.rec())); }
    fn ev(&self, ev: &str) -> Vec<&serde_json::Value> { self.r.iter().filter(|r| r["ev"] == ev).collect() }
    fn sent(&self, i: usize) -> Vec<u8> { match &self.l.wire { Wire::Test(_, v) => v[i].1.clone(), _ => unreachable!() } }
    fn n_sent(&self) -> usize { match &self.l.wire { Wire::Test(_, v) => v.len(), _ => unreachable!() } }
    /// the program's event -> the state the arm holds, compared with the pool's accounts
    fn follow(&mut self, evs: &[Vec<u8>]) -> Option<pool::Trade> {
        let t = evs.iter().find_map(|e| match pool::event(e) { Some(pool::Ev::Trade(t)) => Some(t), _ => None })?;
        self.st = t.after();
        self.id.coin_creator = t.coin_creator;
        if t.fee_to != [0; 32] { self.id.fee_to = t.fee_to; }
        let k = gd::PoolKeys::new(self.id.pool, self.id.mint, self.id.coin_creator, self.id.base_prog);
        let (b, q) = (self.vm.tok(&k.base_vault), self.vm.tok(&k.quote_vault));
        let d = self.vm.get(&self.id.pool).unwrap().data;
        let v = if d.len() < 261 { 0 } else { i128::from_le_bytes(d[245..261].try_into().unwrap()) };
        self.ck("state after: base", self.st.base as i128, b as i128);
        self.ck("state after: quote + virtual", self.st.quote as i128 + self.st.vq as i128, q as i128 + v);
        Some(t)
    }
    /// somebody else trades: (his event) or the program's refusal
    fn other(&mut self, buy: Option<u64>, sell: u64) -> Result<pool::Trade, String> {
        let k = gd::PoolKeys::new(self.id.pool, self.id.mint, self.id.coin_creator, self.id.base_prog);
        let (u, rc) = (pubk(OTHER), self.chain_rc.clone());
        let mut ixs = match buy { Some(x) => gd::buy_tx_ixs(&k, u, &rc, x, 1, 400_000, self.idx as u64, None), None => gd::sell_tx_ixs(&k, u, &rc, sell, 1, 400_000, self.idx as u64, false) };
        if buy.is_some() { ixs[2] = build::create_ata_idempotent_ix(u, u, k.mint, k.base_prog); }
        self.idx += 1;
        let raw = build::sign(&build::compile_v0(u, &ixs, [0x5B; 32], &[], &[]).unwrap(), &key(OTHER));
        let x = self.vm.tx(&raw);
        if !x.ok { return Err(x.err); }
        let t = self.follow(&x.evs).ok_or("no readable event")?;
        let (st, cc) = (self.st, t.coin_creator);
        self.l.on_msg(LIn::St { pool: self.id.pool, st, coin_creator: cc, fee_to: t.fee_to }, self.now);
        self.take();
        Ok(t)
    }
    /// what the other wallet holds of the token
    fn his(&mut self) -> u64 { let a = arbx::pda::ata(&pubk(OTHER), &self.id.mint, &self.id.base_prog); self.vm.tok(&a) }
    /// our signed tx `i` lands in `slot`: the program's answer goes to the thread as the stream would show it
    fn land(&mut self, i: usize, slot: u64, what: &'static str) -> Res {
        self.vm.at(slot);
        let raw = self.sent(i);
        let (me, a0) = (pubk(ME), self.vm.lam(&pubk(ME)));
        let x = self.vm.tx(&raw);
        self.idx += 1;
        let e = self.cu.entry(what).or_default(); *e = (*e).max(x.cu);
        if !x.ok { let a1 = self.vm.lam(&me); self.ck(&format!("{what}: a failed one costs its fee"), a0 as i128 - a1 as i128, x.fee as i128); }
        if x.ok { self.follow(&x.evs); }
        let px = PTx { slot, idx: self.idx, t: self.now, sig: raw[1..65].try_into().unwrap(), signer: me, ok: x.ok, err: x.code, err_ix: x.ix, fee: x.fee, evs: x.evs.iter().enumerate().map(|(k, e)| (k as u8, e.clone())).collect(), keys: vec![], tmints: vec![] };
        self.l.on_msg(LIn::Own(Box::new(px)), self.now);
        self.take();
            x
    }
    fn on(&mut self, slot: u64) { let (id, st) = (self.id.clone(), self.st); self.l.on_msg(LIn::On { id, slot, st, cw: 1, new: true }, self.now); }
    /// real + virtual quote, from the accounts
    fn quote_v(&mut self) -> f64 { let k = gd::PoolKeys::new(self.id.pool, self.id.mint, self.id.coin_creator, self.id.base_prog); let d = self.vm.get(&self.id.pool).unwrap().data; self.vm.tok(&k.quote_vault) as f64 + if d.len() < 261 { 0.0 } else { i128::from_le_bytes(d[245..261].try_into().unwrap()) as f64 } }
    fn last_res(&self) -> String { self.ev("pp1_land").last().map_or(String::new(), |r| r["res"].as_str().unwrap().into()) }
}
/// the balances the fee parts go to, by the accounts our own signed tx names: (pool's quote vault, protocol, creator vault, buyback)
fn pots(s: &mut S, raw: &[u8]) -> [i128; 4] {
    let w = arbx::tx::parse_wire(raw).unwrap().0;
    let x = w.ixs.iter().find(|x| w.keys[x.program as usize] == *gd::PUMPSWAP).unwrap();
    let k: Vec<Pk> = x.accounts.iter().map(|a| w.keys[*a as usize]).collect();
    [k[8], k[10], k[17], *k.last().unwrap()].map(|a| s.vm.tok(&a) as i128)
}
/// the event's fee parts, lamports: (lp, protocol, creator, buyback)
fn parts(e: &[u8]) -> [i128; 4] {
    let u = |o: usize| u64::from_le_bytes(e[o..o + 8].try_into().unwrap()) as i128;
    let t = if e[..8] == gd::EV_BUY { 405 + u32::from_le_bytes(e[401..405].try_into().unwrap()) as usize } else { 360 };
    [u(80), u(96), u(352), u(t + 24)]
}
fn vm_for(set: &Set, fx: &Fx) -> Vm {
    let h = format!("{}/venue-harness/fixtures/programs", root());
    let of = |p: &str| if set.new { format!("{}/pp1-svm/fixtures/chain-1224/programs/{p}.so", root()) } else { format!("{h}/{p}.so") };
    let lh = format!("{}/pp1-svm/fixtures/lighthouse.so", root());
    let mut progs = vec![("pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA", of("pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA")), ("pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ", of("pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ")), (LH, lh)];
    for p in ["TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA", "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb", "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL"] { progs.push((p, format!("{h}/{p}.so"))); }
    let mut vm = Vm::new(&progs);
    // the fee recipients' WSOL accounts (made: empty; the pool's own real ones follow and replace them)
    let g = &set.cfg.get(&*gd::GLOBAL_CONFIG).or(fx.acc.get(&*gd::GLOBAL_CONFIG)).unwrap().data;
    let (rc, gc) = (gd::Recipients::default(), gd::Recipients::from_global(g).unwrap());
    let resv: Vec<Pk> = (0..7).map(|i| g[418 + 32 * i..450 + 32 * i].try_into().unwrap()).collect();
    for r in rc.protocol.iter().chain(&rc.buyback).chain(&gc.protocol).chain(&gc.buyback).chain(&resv) { vm.put(&arbx::pda::ata(r, &gd::WSOL, &arbx::pda::TOKEN_PROGRAM), &token_acc(&gd::WSOL, r, 0)); }
    if let Some(g) = &set.gva { vm.put(&gd::GLOBAL_VOLUME_ACC, g); }
    for (k, a) in &fx.acc { if a.lam > 0 { vm.put(k, a); } }
    for (k, a) in &set.cfg { vm.put(k, a); }
    let sys = *arbx::pda::SYSTEM_PROGRAM;
    vm.put(&pubk(ME), &Acc { owner: sys, lam: 10 * SOL, data: vec![] });
    vm.put(&pubk(OTHER), &Acc { owner: sys, lam: 1_000_000 * SOL, data: vec![] });
    for t in arbx::send::known_tip_accounts(arbx::config::SendKind::Helius) { vm.put(&pk(t), &Acc { owner: sys, lam: SOL, data: vec![] }); }
    vm
}
#[derive(Clone)]
struct Set { name: &'static str, new: bool, cfg: BTreeMap<Pk, Acc>, gva: Option<Acc> }

/// THE WHOLE TRADE: another wallet moves the pool; our tries: over the limit, the one that buys, the second one, a late one; the sale at
/// the timer, its second copy. `Err`: the pool cannot be traded this way at all (what the program said)
fn round(set: &Set, fx: &Fx) -> (Result<S, String>, Vec<String>) {
    let mut s = S::new(vm_for(set, fx), fx, "");
    let real0 = ACCT.realized.load(Ordering::SeqCst);
    let start = s.vm.lam(&pubk(ME));
    // somebody buys (a third up): the arm learns the pool's state and fees from his event
    let qv = s.quote_v();
    if let Err(e) = s.other(Some((qv * 0.15) as u64), 0) { return (Err(format!("another wallet's buy is refused: {e}")), s.bad); }
    let h = s.his();
    s.on(S0 + 2); s.go(S0 + 2, 100);
    let n = s.n_sent();
    if n < 4 { return (Err(format!("only {n} tries signed: {:?}", s.l.n.skips)), s.bad); }
    // 1. the price has not fallen 12 % under the one signed at: refused by the limit
    let x = s.land(0, S0 + 2, "buy over the limit");
    if s.last_res() != "limit" { s.bad.push(format!("over the limit: {} ({}) {}", s.last_res(), x.ok, x.err)); }
    // he sells 60 % of his: about 15 % down
    if let Err(e) = s.other(None, (h as f64 * 0.6) as u64) { return (Err(format!("another wallet's sale is refused: {e}")), s.bad); }
    // 2. the buy
    let raw = s.sent(1);
    let (st, a0, p0) = (s.st, s.vm.lam(&pubk(ME)), pots(&mut s, &raw));
    let ata = arbx::pda::ata(&pubk(ME), &s.id.mint, &s.id.base_prog);
    let uva_before = s.vm.lam(&gd::uva(&pubk(ME)));
    let x = s.land(1, S0 + 2, "buy");
    if !x.ok { return (Err(format!("our buy is refused: {} ({})", x.err, s.last_res())), s.bad); }
    let (got, p1) = (s.vm.tok(&ata), pots(&mut s, &raw));
    let e = x.evs.iter().find(|e| pool::is_trade(e)).unwrap().clone();
    let want = s.at_fees(st, &e).buy_out(SIZE);
    s.ck("tokens bought", got as i128, want.map_or(-1, |x| x as i128));
    let f = s.ev("pp1_fill").first().map(|r| (r["tokens"].as_u64().unwrap(), r["sol_in"].as_u64().unwrap(), r["cost"].as_u64().unwrap()));
    let Some((ft, fs, fc)) = f else { return (Err("the arm did not see its fill".into()), s.bad) };
    s.ck("tokens in the arm's record", ft as i128, got as i128);
    let uva = s.vm.lam(&gd::uva(&pubk(ME))) - uva_before;
    let ata_rent = s.vm.lam(&ata);
    let a1 = s.vm.lam(&pubk(ME));
    s.ck("SOL that left the wallet at the buy", a0 as i128 - a1 as i128, fs as i128 + fc as i128 + ata_rent as i128 + uva as i128);
    split(&mut s, "buy", &e, p0, p1, fs as i128);
    // 3. a second try in the last slot of its deadline: only the account stops it; one slot later the deadline does
    s.land(2, S0 + 3, "second buy");
    let r = s.last_res(); if r != "have_account" { s.bad.push(format!("the second buy: {r}")); }
    s.go(S0 + 4, 0);
    s.land(3, S0 + 4, "late buy");
    let r = s.last_res(); if r != "deadline" { s.bad.push(format!("the late buy: {r}")); }
    // 4. the sale at the timer
    s.go(S0 + 5, 214);
    let n0 = s.n_sent();
    s.go(S0 + 7, 4);
    let n1 = s.n_sent();
    s.ck("copies of the sale signed", n1 as i128 - n0 as i128, 2);
    let i = s.ev("pp1_exit").iter().find(|r| r["what"] == "sell").map(|r| r["close"] == true);
    if i != Some(true) { s.bad.push(format!("the sale: {i:?}")); return (Err("no sale signed".into()), s.bad); }
    let first = (0..n1).find(|i| is_sell(&s.sent(*i))).unwrap();
    let raw = s.sent(first);
    let (st, p0) = (s.st, pots(&mut s, &raw));
    let x = s.land(first, S0 + 8, "sale with close");
    if !x.ok { return (Err(format!("OUR SALE IS REFUSED: {} ({})", x.err, s.last_res())), s.bad); }
    let p1 = pots(&mut s, &raw);
    let e = x.evs.iter().find(|e| pool::is_trade(e)).unwrap().clone();
    let uq = u64::from_le_bytes(e[112..120].try_into().unwrap());
    let want = s.at_fees(st, &e).sell_out(got);
    s.ck("SOL the sale pays", uq as i128, want.map_or(-1, |x| x as i128));
    split(&mut s, "sale", &e, p0, p1, uq as i128);
    if s.vm.get(&ata).is_some() { s.bad.push("the token account is still open after the sale".into()); }
    if s.vm.get(&arbx::pda::ata(&pubk(ME), &gd::WSOL, &arbx::pda::TOKEN_PROGRAM)).is_some() { s.bad.push("the WSOL account is still open".into()); }
    s.land(first + 1, S0 + 8, "second copy of the sale");
    let net = s.l.n.realized as i128;
    let end = s.vm.lam(&pubk(ME));
    s.ck("the arm's result against the wallet (the wallet also paid the volume account's rent once)", net - uva as i128, end as i128 - start as i128);
    s.note.push(format!("bought {got}, round trip {:+.6} SOL (tries, fees, tips in it), rent kept by the volume account {uva}, token account rent {ata_rent}", net as f64 / 1e9));
    ACCT.realized.store(real0, Ordering::SeqCst);
    let b = s.bad.clone();
    (Ok(s), b)
}
fn has(raw: &[u8], d: &[u8; 8]) -> bool { arbx::tx::parse_wire(raw).unwrap().0.ixs.iter().any(|x| x.data.len() >= 8 && x.data[..8] == *d) }
fn is_sell(raw: &[u8]) -> bool { has(raw, &gd::DISC_SELL) }
/// where the SOL of one trade went: every lamport of it is in the pool, with the fee takers or with the trader
fn split(s: &mut S, what: &str, e: &[u8], p0: [i128; 4], p1: [i128; 4], user: i128) {
    let d: Vec<i128> = (0..4).map(|i| p1[i] - p0[i]).collect();
    let f = parts(e);
    let sum: i128 = d.iter().sum();
    s.ck(&format!("{what}: pool + protocol + creator + buyback"), sum, if what == "buy" { user } else { -user });
    // the buyback's part is taken out of the protocol's
    s.ck(&format!("{what}: protocol + buyback accounts"), d[1] + d[3], f[1]);
    s.ck(&format!("{what}: creator's vault"), d[2], f[2]);
    s.note.push(format!("{what} fees: lp {} protocol {} (of it buyback {}) creator {}", f[0], f[1], d[3], f[2]));
}

/// the ways out besides the timer: the stop while one of our buys could still land (the account stays open), its close later, a second
/// position after it; a floor that is broken, the repeat with a lower one
fn exits(set: &Set, fx: &Fx) -> (Result<S, String>, Vec<String>) { leave(set, fx, false) }
/// the stop's sale lands at once, while a buy of ours could still land: the account stays open, no new try, a transaction of its own closes it
fn stop(set: &Set, fx: &Fx) -> (Result<S, String>, Vec<String>) { leave(set, fx, true) }
fn leave(set: &Set, fx: &Fx, at_once: bool) -> (Result<S, String>, Vec<String>) {
    let real0 = ACCT.realized.load(Ordering::SeqCst);
    let mut s = S::new(vm_for(set, fx), fx, "");
    let start = s.vm.lam(&pubk(ME));
    let big = s.quote_v() as u64;
    if let Err(e) = s.other(Some(big), 0) { return (Err(format!("another wallet's buy is refused: {e}")), s.bad); }
    let ata = arbx::pda::ata(&pubk(ME), &s.id.mint, &s.id.base_prog);
    s.on(S0 + 2); s.go(S0 + 2, 100);
    let h = s.his();
    if let Err(e) = s.other(None, h / 10) { return (Err(format!("his first sale is refused: {e}")), s.bad); }
    let x = s.land(0, S0 + 2, "buy");
    if !x.ok { return (Err(format!("our buy is refused: {}", x.err)), s.bad); }
    let got = s.vm.tok(&ata);
    // he sells half of his: more than 30 % down -> the stop signs at once; one of our tries could still land until S0 + 3: the account stays
    let h = s.his();
    let n0 = s.n_sent();
    if let Err(e) = s.other(None, h / 2) { return (Err(format!("his sale is refused: {e}")), s.bad); }
    let w = s.ev("pp1_exit").iter().find(|r| r["what"] == "sell").map(|r| (r["close"] == true, r["floor"].as_u64().unwrap()));
    if w.map(|x| x.0) != Some(false) { s.bad.push(format!("the stop's sale: {w:?}")); return (Err("no stop".into()), s.bad); }
    let first = (n0..s.n_sent()).find(|i| is_sell(&s.sent(*i))).unwrap();
    if at_once {
        let st = s.st;
        let x = s.land(first, S0 + 3, "sale at the stop, account left open");
        if !x.ok { return (Err(format!("OUR SALE IS REFUSED: {}", x.err)), s.bad); }
        let e = x.evs.iter().find(|e| pool::is_trade(e)).unwrap().clone();
        let (want, uq) = (s.at_fees(st, &e).sell_out(got), u64::from_le_bytes(e[112..120].try_into().unwrap()));
        s.ck("SOL the stop's sale pays", uq as i128, want.map_or(-1, |x| x as i128));
        // still ON: no try while the account is there
        s.on(S0 + 4); let n = s.n_sent(); s.go(S0 + 5, 0);
        let t = (n..s.n_sent()).filter(|i| has(&s.sent(*i), &gd::DISC_BUY_EXACT_QUOTE_IN)).count();
        s.ck("tries while the account is open", t as i128, 0);
        if let Err(e) = s.other(None, h / 4) { return (Err(format!("his 2nd sale is refused: {e}")), s.bad); }
    } else {
        // he sells the rest before it lands: under its floor
        let left = s.his();
        if let Err(e) = s.other(None, left) { return (Err(format!("his 2nd sale is refused: {e}")), s.bad); }
        let x = s.land(first, S0 + 3, "sale under its floor");
        if x.ok { s.bad.push("a sale under its floor went through".into()); }
        s.note.push(format!("under its floor: error {:?} at instruction {:?}", x.code, x.ix));
        // the repeats: the second try's floor is lower, the third has none
        let n1 = s.n_sent();
        s.go(S0 + 10, 0);
        let sells: Vec<usize> = (n1..s.n_sent()).filter(|i| is_sell(&s.sent(*i))).collect();
        let st = s.st;
        let mut done = None;
        for i in sells { let x = s.land(i, S0 + 10, "repeated sale"); if x.ok { let e = x.evs.iter().find(|e| pool::is_trade(e)).unwrap().clone(); done = Some((u64::from_le_bytes(e[112..120].try_into().unwrap()), s.at_fees(st, &e).sell_out(got))); break; } }
        s.ck("SOL a repeated sale pays", done.map_or(-1, |x| x.0 as i128), done.and_then(|x| x.1).map_or(-2, |x| x as i128));
    }
    // the account is closed inside a repeat, or by its own transaction later
    let open = s.vm.get(&ata).is_some();
    let n2 = s.n_sent();
    s.go(S0 + 16, 0);
    if open {
        let c = (n2..s.n_sent()).find(|i| !is_sell(&s.sent(*i)));
        match c { None => s.bad.push("no close was signed for the account left open".into()), Some(c) => { let x = s.land(c, S0 + 16, "close"); if !x.ok { s.bad.push(format!("the close is refused: {}", x.err)); } } }
        if s.vm.get(&ata).is_some() { s.bad.push("the token account is still open after the close".into()); }
    }
    s.ck("account open after the sale", open as i128, at_once as i128);
    // the pool can be bought again
    let q = s.quote_v() as u64;
    if let Err(e) = s.other(Some(q), 0) { return (Err(format!("his second buy is refused: {e}")), s.bad); }
    s.on(S0 + 18); let n3 = s.n_sent(); s.go(S0 + 18, 30);
    let h = s.his();
    if let Err(e) = s.other(None, h / 10) { return (Err(format!("his 4th sale is refused: {e}")), s.bad); }
    let mut again = "not signed".to_string();
    if s.n_sent() > n3 { let x = s.land(n3, S0 + 18, "buy"); again = if x.ok { "ok".into() } else { x.err } }
    if again != "ok" { s.bad.push(format!("a buy after the close: {again}")); }
    // and sold with the account's close when no buy can land any more
    s.go(S0 + 23, 4);
    let last = (n3..s.n_sent()).find(|i| is_sell(&s.sent(*i)));
    if let Some(i) = last { let x = s.land(i, S0 + 24, "sale with close"); if !x.ok { s.bad.push(format!("the second position's sale: {}", x.err)); } } else { s.bad.push("no second sale".into()); }
    let (end, uva, net) = (s.vm.lam(&pubk(ME)), s.vm.lam(&gd::uva(&pubk(ME))), s.l.n.realized as i128);
    s.ck("the arm's result against the wallet", net - uva as i128, end as i128 - start as i128);
    ACCT.realized.store(real0, Ordering::SeqCst);
    let b = s.bad.clone();
    (Ok(s), b)
}

fn sets() -> (Vec<(Set, Vec<Fx>)>, Fx) {
    let (old, new, cfg) = load();
    let gva = old[0].acc[&*gd::GLOBAL_VOLUME_ACC].clone();
    let o = Set { name: "October", new: false, cfg: BTreeMap::new(), gva: Some(gva.clone()) };
    let n = Set { name: "24 Dec", new: true, cfg, gva: Some(gva) };
    let v = |x: i128| move |d: &mut Vec<u8>| d[245..261].copy_from_slice(&x.to_le_bytes());
    let made = vec![new.edit("+ V 0.5 SOL", v(500_000_000)), new.edit("+ V 0", v(0)), new.edit("+ V -3 SOL", v(-3_000_000_000)), new.edit("+ cashback", |d| d[244] = 1), new.edit("+ holder reward", |d| d[270] = 1)];
    // October's program with October's own accounts (its GlobalConfig too); the pool of 24 Dec with that day's GlobalConfig
    let mut a = old.clone(); a.push(new.clone());
    let mut b = vec![new.clone()]; b.extend(made); b.extend(old);
    (vec![(o, a), (n, b)], new)
}

#[test]
#[ignore = "needs P32_SVM (the program/pp1-svm binary)"]
fn dip98_p32_svm() {
    let _bh = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let only = std::env::var("P32_ONLY").unwrap_or_default();
    let (sets, new) = sets();
    // the recipients the arm names are in both days' GlobalConfig
    for (n, g) in [("24 Dec", &new.acc[&*gd::GLOBAL_CONFIG]), ("October", &sets[0].1[0].acc[&*gd::GLOBAL_CONFIG])] {
        let (r, d) = (gd::Recipients::from_global(&g.data).unwrap(), gd::Recipients::default());
        println!("GlobalConfig {n}: the arm's built-in fee recipients are its own: protocol {} buyback {}", r.protocol == d.protocol, r.buyback == d.buyback);
    }
    let mut fails = Vec::new();
    for (set, fxs) in &sets {
        let mut n: BTreeMap<&str, u32> = BTreeMap::new();
        for fx in fxs.iter().filter(|f| only.is_empty() || f.name.contains(&only)) {
            for (what, f) in [("trade", round as fn(&Set, &Fx) -> (Result<S, String>, Vec<String>)), ("exits", exits), ("stop ", stop)] {
                let (r, bad) = f(set, fx);
                let d = fx.p();
                let info = format!("{:7} {:22} {what} V {:+.4} cashback {} holder {} len {}{}", set.name, fx.name, fx.v() as f64 / 1e9, d[244], d.get(270).copied().unwrap_or(0), d.len(), if fx.made { " (made)" } else { "" });
                match &r {
                    Ok(s) => println!("{} {info} | fees {}/{}/{} | CU {:?}{}", if bad.is_empty() { "PASS" } else { "DIFF" }, s.st.lp, s.st.proto, s.st.cr, s.cu, s.note.iter().map(|n| format!("\n        {n}")).collect::<String>()),
                    Err(e) => println!("STOP {info} | {e}"),
                }
                for b in &bad { println!("        DIFFERS {b}"); }
                // refused before anything is bought, as it must be said to the caller: a cashback coin's trade needs accounts the arm does not name
                // (6061), and a pool that is not of a pump coin (6053: P32 follows only tokens whose launch it saw)
                let known = match &r { Err(e) if d[244] == 1 => e.starts_with("another wallet's buy is refused") && e.contains("Custom(6061)"), Err(e) if fx.name == "9qKx" => e.contains("Custom(6053)"), _ => false };
                *n.entry(if known { "refused, as known" } else if r.is_err() || !bad.is_empty() { "NOT CLEAN" } else { "clean" }).or_insert(0) += 1;
                if !known && (r.is_err() || !bad.is_empty()) { fails.push(format!("{info}: {}", r.err().unwrap_or_else(|| bad.join("; ")))); }
            }
        }
        println!("{}: {n:?}", set.name);
    }
    println!("{} not clean:\n{}", fails.len(), fails.join("\n"));
    assert!(fails.is_empty() || !only.is_empty());
}

/// OUR INSTRUCTIONS AGAINST REAL TRADES THAT LANDED (chain-1224/real_trades.json: every full copy on this disk of a v1 trade on a WSOL pool since the
/// program change of 4 Dec 2026, 34 of them of 24 Dec): the same accounts in the same order, the same rights, the same data layout; and our formulas
/// give what those traders got, to the unit
#[test]
fn dip98_p32_real_trades() {
    let j: serde_json::Value = serde_json::from_slice(&std::fs::read(format!("{}/pp1-svm/fixtures/chain-1224/real_trades.json", root())).unwrap()).unwrap();
    let rc = gd::Recipients::default();
    let mut n: BTreeMap<String, u32> = BTreeMap::new();
    for t in j.as_array().unwrap() {
        let sig = t["sig"].as_str().unwrap();
        let day = if t["day"].as_str().unwrap().starts_with("12-24") { "24 Dec" } else { "5-23 Dec" };
        let a: Vec<(Pk, bool, bool)> = t["acc"].as_array().unwrap().iter().map(|x| (pk(x[0].as_str().unwrap()), x[1] == 1, x[2] == 1)).collect();
        let (data, ev) = (unhex(t["data"].as_str().unwrap()), unhex(t["ev"].as_str().unwrap()));
        let Some(pool::Ev::Trade(e)) = pool::event(&ev) else { panic!("{sig}: event") };
        let (kind, buy) = (t["kind"].as_str().unwrap(), t["kind"] != "sell");
        assert!(e.pool == a[0].0 && e.user == a[1].0 && e.fee_to == a[9].0 && e.buy == buy, "{sig}");
        // the recipients they paid are in our list
        let bb = a[a.len() - 2].0;
        assert!(rc.protocol.contains(&a[9].0) && rc.buyback.contains(&bb), "{sig}: a recipient we do not know");
        let k = gd::PoolKeys::new(a[0].0, a[3].0, e.coin_creator, a[11].0);
        let one = gd::Recipients { protocol: vec![a[9].0], buyback: vec![bb] };
        let u = |o: usize| u64::from_le_bytes(data[o..o + 8].try_into().unwrap());
        let ours = if buy { gd::buy_ix(&k, a[1].0, &one, u(8), u(16)) } else { gd::sell_ix(&k, a[1].0, &one, u(8), u(16)) };
        assert_eq!(ours.accounts.len(), a.len(), "{sig}");
        for (i, (x, y)) in ours.accounts.iter().zip(&a).enumerate() {
            // [5] and [6], the trader's own token accounts, need not be the derived ones
            if x.key != y.0 { assert!(i == 5 || i == 6, "{sig}: account {i} {} is not {}", b58(&x.key), b58(&y.0)); *n.entry(format!("trader's own account [{i}] of another address")).or_default() += 1; }
            // a right the whole tx gives can be wider than one instruction's: never narrower than ours
            // (inside another program the seller may be that program's own address: it signs by the call, not in the tx)
            assert!((!x.signer || y.1 || t["top"] == false) && (!x.writable || y.2), "{sig}: account {i} {} rights", b58(&x.key));
        }
        // the data: ours is theirs; the last byte of a buy (count the volume) as they set it
        if kind != "buy" {
            assert_eq!(ours.data[..24], data[..24], "{sig}");
            if buy { *n.entry(format!("buy data {} bytes, last {:?}", data.len(), data.get(24))).or_default() += 1; } else { assert_eq!(data.len(), 24); }
            let (got, want) = if buy { (e.before().buy_out(u(8)), e.base) } else { (e.before().sell_out(e.base), e.user_quote) };
            assert_eq!(got, Some(want), "{sig}: our formula");
        }
        *n.entry(format!("{day} {kind}")).or_default() += 1;
    }
    println!("{n:?}");
    assert!(n["24 Dec sell"] >= 3 && n["24 Dec buy_exact_quote_in"] >= 3, "{n:?}");
}

/// who our transactions pay the protocol's fee to: the built-in list's pick, as before, while the pool's trades pay someone on it; the one the
/// newest trade paid when he is not on it (buys and sales); a v2 trade, which names nobody, changes nothing
#[test]
fn dip98_p32_pays_whom_the_chain_pays() {
    let _bh = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    super::dip95_live_tests::globals();
    let (tx, _rx) = crossbeam_channel::unbounded();
    let c = ctl_parse(format!("{{\"pp1\": \"live\", {}}}", super::dip95_live_tests::LANES).as_bytes(), &Keys::default(), SOL).unwrap();
    let sh = Arc::new(LSh::default());
    sh.live.store(true, Ordering::SeqCst);
    let mut l = Lv::new(c.k, pubk(ME), Arc::new(key(ME)), Arc::new(rpc::Rpc::new("http://127.0.0.1:9".into())), tx, sh, Wire::Test(super::dip95_live_tests::paths(), Vec::new()), true);
    let (pool, mint, st) = ([0xAA; 32], [0xBB; 32], PoolSt { base: 206_900_000_000_000, quote: 85_000_000_000, vq: 17_560_000_000, lp: 20, proto: 5, cr: 100 });
    let rc = gd::Recipients::default();
    let (mine, other) = (rc.protocol[0xAA % rc.protocol.len()], [0x77u8; 32]);
    let id = |fee_to: Pk| PoolId { pool, mint, coin_creator: [9; 32], base_prog: *arbx::pda::TOKEN_2022, fee_to };
    let paid = |l: &Lv| -> (Pk, Pk) {
        let Wire::Test(_, v) = &l.wire else { unreachable!() };
        let w = arbx::tx::parse_wire(&v.last().unwrap().1).unwrap().0;
        let x = w.ixs.iter().find(|x| w.keys[x.program as usize] == *gd::PUMPSWAP).unwrap();
        (w.keys[x.accounts[9] as usize], w.keys[x.accounts[10] as usize])
    };
    let ata = |k: &Pk| arbx::pda::ata(k, &gd::WSOL, &arbx::pda::TOKEN_PROGRAM);
    let mut slot = S0;
    let mut buy = |l: &mut Lv, first: Pk, then: Pk| { slot += 1; l.on_msg(LIn::On { id: id(first), slot, st, cw: 1, new: true }, at(slot, 0)); l.on_msg(LIn::St { pool, st, coin_creator: [9; 32], fee_to: then }, at(slot, 0)); l.step(at(slot, 1), slot); paid(l) };
    let zero = [0u8; 32];
    assert_eq!(buy(&mut l, zero, zero), (mine, ata(&mine)), "none seen: the built-in pick");
    assert_eq!(buy(&mut l, rc.protocol[1], rc.protocol[5]), (mine, ata(&mine)), "all of them on the list: the pick stays");
    assert_eq!(buy(&mut l, rc.protocol[1], other), (other, ata(&other)), "the newest trade paid a new one");
    assert_eq!(buy(&mut l, other, zero), (other, ata(&other)), "a v2 trade names none");
    // the sale names him too
    let sig: [u8; 64] = { let Wire::Test(_, v) = &l.wire else { unreachable!() }; v.last().unwrap().1[1..65].try_into().unwrap() };
    let (e, _) = arbx::pool::synth::buy(&pool, &pubk(ME), 483_950_617, 0, &st);
    l.on_msg(LIn::Own(Box::new(PTx { slot, idx: 5, t: at(slot, 2), sig, signer: pubk(ME), ok: true, err: None, err_ix: None, fee: 9_500, evs: vec![(0, e)], keys: vec![], tmints: vec![] })), at(slot, 2));
    let real0 = ACCT.realized.load(Ordering::SeqCst);
    l.sh.stop.store(true, Ordering::SeqCst); l.step(at(slot, 4), slot);
    assert!({ let Wire::Test(_, v) = &l.wire else { unreachable!() }; is_sell(&v.last().unwrap().1) });
    assert_eq!(paid(&l), (other, ata(&other)));
    // back on the list: the pick again
    let p = l.pools.get_mut(&pool).unwrap(); p.pays(&rc, rc.protocol[2]);
    assert_eq!(p.rc(&rc), rc);
    drop(l);
    ACCT.realized.store(real0, Ordering::SeqCst);
}
/// dip115 MARKHOR 2's pool buy with the seller check in it
#[path = "dip115_mk2p_svm.rs"]
mod dip115_mk2p_svm;
