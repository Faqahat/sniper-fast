// =====================================================================================================================
// dip102 `--sl1-replay-live`: SELLER'S SENDING PART IN A DRY RUN over a recorded hour. The real sender thread runs with `dry` on: it builds and signs
// every try (T2 / RA / BOTH / SELLER) with a made-up key and sends nothing (its only lane is 127.0.0.1, port 1; nothing is written to it either). What the
// chain would have done with SELLER's tries is worked out here from the tape and handed to the engine as the feed would show it, so that its position,
// its exit and its caps run too (SIMULATOR; every such record carries "sim"):
//   A TRY CAN LAND     one built at least LEAD_MS before the moment (measured on r145 / r146: 160 .. 200 ms into slot S = S + 1 in 87 %)
//   IT BUYS            in its slot, once the named holder's balance is <= B and our fixed number of tokens is there: `place` txs behind the tx that made
//                      both true (the paper's place 40), if it still is there then
//   A SLOT LATE (dip108)  --sl1-replay-late PCT (0, the default: never): in PCT % of the coin-slots whose tries are good for a slot longer ("sl1_deadline_slots": 1) and
//                      that did not buy, the last try lands in the slot after (r148: 24.8 % of all tries did), by the same rule
//   THE COIN AFTERWARDS (dip103) goes on from our buy: the tape's later trades of it are worked out again on the curve with our trades in it (a buy brings
//                      the same SOL, a sale the same tokens), so its stream adds up for every arm; before, the coin was broken for them after our buy
//   THE SELL           `place` txs behind the engine's order, on that curve, 1.25 % fee; the feed shows it; the round trip's fixed cost as the paper's
// T2's and RA's tries are built too (they compete for the lanes) and never fill.
// dip111: SELLER2's coin-slots ("sl2_slot") the same way, counted apart ("sl2" in the last record, there only when it had one).
// dip112: SWEEP's ("sw1_slot", "sw1") likewise.
// =====================================================================================================================
use super::*;
use std::io::Write as _;

pub const LEAD_MS: u64 = 50;
/// slots from the sale to the moment the engine knows our token account closed (measured on 265 closes of r141 .. r146: middle 11, 90 % 12): a dry engine
/// neither reads nor closes it, so its coin would stay blocked for good
pub const CLOSE_SLOTS: u64 = 11;
type Oq = crossbeam_channel::Receiver<Out>;
#[derive(Clone)]
struct Cs { arm: usize, w: u64, spend: u64, mint: Pk, holder: Pk, slot: u64, b: u64, min_out: u64, /// when each try was built, its signature
    tries: Vec<(u64, [u8; 64])>, open: Option<u32>, over: Option<&'static str>, /// dip108: slots its tries are good for beyond their own; the slot it is worked out in
    dl: u64, at: u64, /// dip113: the try that bought
    won: Option<[u8; 64]> }
struct Pos { arm: usize, w: u64, spend: u64, tok: u64, place: u32, slot: u64, sell_at: Option<(u64, u32, u64, u32)>, why: String }
#[derive(Default)]
pub struct Sim { cs: Vec<Cs>, pos: FxHashMap<Pk, Pos>, msgs: Vec<(u64, PsMsg)>, close: Vec<(u64, Pk)>, /// the coins we traded: their curve with our trades in it
    own: FxHashMap<Pk, (u64, u64)>, cv: FxHashMap<Pk, (u64, u64)>, place: u32, seq: u32, /// the clock (unix ns) of a slot; 0: made up
    pub epoch: (u64, u64), /// dip108: PCT, the coin-slots given a late try, the buys of it
    pub late: (u64, u64, u64), pub fills: Vec<serde_json::Value>, pub ends: BTreeMap<&'static str, u64>, pub n_tries: BTreeMap<String, u64>, pub net: i64, pub fees: i64, /// dip111: SELLER2's own: its coin-slots' ends, fills, result, failed tries' fees
    pub other: [Option<(BTreeMap<&'static str, u64>, u64, i64, i64)>; ARMS.len() - 1] }
/// dip111 SELLER2 and dip112 SWEEP: 1, 2 (SELLER: 0); dip114 SELLER 3: 3
const ARMS: [&str; 5] = ["sl1", "sl2", "sw1", "sl3", "mk2"];
const SL3: usize = 3;
/// dip115 MARKHOR 2: 4
const MK2: usize = 4;

fn pk(v: &serde_json::Value) -> Pk { v.as_str().and_then(pk_b58).unwrap_or_default() }
impl Sim {
    pub fn new(place: u32) -> Sim { Sim { place, ..Default::default() } }
    /// every record the engine wrote goes through here (its journal as it is; SELLER's coin-slots and tries are noted)
    pub fn take(&mut self, orx: &Oq, out: &mut impl std::io::Write, lg: &mut impl std::io::Write, n: &mut u64) -> std::io::Result<()> {
        for o in orx.try_iter() { match o {
            Out::Rec(v) => {
                *n += 1;
                match v["ev"].as_str() {
                    Some(e @ ("sl1_slot" | "sl2_slot" | "sw1_slot" | "sl3_slot" | "mk2_slot")) => self.cs.push(Cs { arm: ARMS.iter().position(|a| e.starts_with(a)).unwrap(), w: v["w"].as_u64().unwrap_or(0), spend: (v["size"].as_f64().unwrap_or(0.25) * 1e9).round() as u64, mint: pk(&v["mint"]), holder: pk(&v["holder"]), slot: v["slot"].as_u64().unwrap_or(0), b: v["b"].as_u64().unwrap_or(0), min_out: v["min_out"].as_u64().unwrap_or(u64::MAX), tries: vec![], open: None, over: None, dl: v["dl"].as_u64().or(v["late"].as_u64()).unwrap_or(0), at: v["slot"].as_u64().unwrap_or(0), won: None }),
                    Some("presend_attempt") => {
                        *self.n_tries.entry(v["kind"].as_str().unwrap_or("t2").to_string()).or_default() += 1;
                        if let Some(k) = v["kind"].as_str().filter(|k| ARMS.contains(k)) { if let Some(c) = self.cs.iter_mut().find(|c| Some(c.w) == v["w"].as_u64() && Some(c.slot) == v[k]["for"].as_u64()) {
                            let mut s = [0u8; 64]; if let Some(b) = v["sig"].as_str().and_then(|s| bs58::decode(s).into_vec().ok()).filter(|b| b.len() == 64) { s.copy_from_slice(&b); }
                            c.tries.push((v["t"].as_u64().unwrap_or(0), s));
                        } }
                    }
                    _ => {}
                }
                writeln!(out, "{v}")?
            }
            // (at once: a script that changes the control file in the moment a window or a position is open reads these)
            Out::Line(l) => { writeln!(lg, "{l}")?; lg.flush()?; }
        } }
        Ok(())
    }
    fn can(&self, c: &Cs, bal: &FxHashMap<(Pk, Pk), u64>) -> bool {
        bal.get(&(c.mint, c.holder)).copied().unwrap_or(0) <= c.b && self.cv.get(&c.mint).is_some_and(|q| pl::buy_out(q.0, q.1, c.spend, 0.0125) >= c.min_out)
    }
    /// before the tape's tx `idx` of slot `s` (u32::MAX: the slot is over): our buys and sells whose place came
    #[allow(clippy::too_many_arguments)]
    pub fn before(&mut self, p: &mut PsLive, atx: &crossbeam_channel::Sender<Att>, s: u64, idx: u32, bal: &FxHashMap<(Pk, Pk), u64>, launch: &impl Fn(&Pk) -> Option<Launch>) {
        let sells: Vec<Pk> = self.pos.iter().filter(|(_, q)| q.sell_at.is_some_and(|a| a.0 < s || (a.0 == s && a.1 <= idx))).map(|(m, _)| *m).collect();
        for m in sells {
            let q = self.pos.remove(&m).unwrap();
            let (at, place, pid, round) = q.sell_at.unwrap();
            let (v, t) = self.own.get(&m).copied().unwrap_or((1, 1));
            let sol = (q.tok as u128 * v as u128 / (t as u128 + q.tok as u128)) as u64;
            let got = (sol as f64 * 0.9875) as i64;
            self.own.insert(m, (v - sol, t + q.tok)); self.cv.insert(m, (v - sol, t + q.tok));
            self.seq += 1;
            let mut sig = [0x5Au8; 64]; sig[..4].copy_from_slice(&self.seq.to_le_bytes());
            self.show(p, s, place, sig, TradeEvent { mint: m, user: p.user, buy: false, sol, tok: q.tok, vsol: v - sol, vtok: t + q.tok, fbps: 95, cbps: 30 }, launch);
            let net = got - q.spend as i64 - 2_100_000;
            if q.arm > 0 { self.other[q.arm - 1].get_or_insert_default().2 += net; } else { self.net += net; }
            self.fills.push(serde_json::json!({"mint": b58(&m), "w": q.w, "slot": q.slot, "place": q.place, "tokens": q.tok, "exit_slot": at, "exit_place": place, "held": at - q.slot, "why": q.why, "net": net as f64 / 1e9}));
            if q.arm > 0 { self.fills.last_mut().unwrap()["arm"] = ARMS[q.arm].into(); }
            p.on_msg(PsMsg::Sold(m, pid, round, crate::SellOut { sold_at: Some(at), sigs: vec![("sim".into(), true, 0)], last: None, attempts: 1, last_qty: (q.tok, true), first_send_us: None }), &|_| false);
            if let Some(t) = p.x90_rz(q.w) { let _ = t.send((q.w, net)); }
            self.close.push((at + CLOSE_SLOTS, m));
        }
        // (as the engine: not while a window is armed or a position is open on it)
        let due: Vec<(u64, Pk)> = self.close.extract_if(.., |c| c.0 <= s && !p.armed.contains_key(&c.1) && !p.pos.contains_key(&c.1)).collect();
        for (_, m) in due {
            if p.atas.remove(&m).is_some() { p.rec(serde_json::json!({"ev": "presend_live_ata", "mint": b58(&m), "state": "closed_by_us", "sig": "sim", "slot": s, "sim": true})); }
        }
        let now = now_ns();
        for i in 0..self.cs.len() {
            let c = self.cs[i].clone();
            if c.over.is_some() || c.at != s { continue; }
            let Some(i0) = c.open else { continue };
            if i0.saturating_add(self.place) > idx { continue; }
            let Some((_, sig)) = (if s > c.slot { c.tries.last() } else { c.tries.iter().find(|t| t.0 + LEAD_MS * 1_000_000 <= now) }).copied() else { self.cs[i].over = Some("no try in time"); continue };
            if !self.can(&c, bal) { self.cs[i].over = Some("price back at our place"); continue; }
            // (dip114: a try that left before our other buy was known fills on the chain all the same: SELLER 3 may have two coins in the air)
            if p.pos.values().any(|q| (c.arm != SL3 && c.arm != MK2) || q.mint == c.mint) { self.cs[i].over = Some("a position is open"); continue; }
            self.cs[i].over = Some("filled"); self.cs[i].won = Some(sig);
            if s > c.slot { self.late.2 += 1; }
            let (v, t) = self.cv[&c.mint];
            let (tok, vin) = (pl::buy_out(v, t, c.spend, 0.0125), (c.spend as f64 / 1.0125).round() as u64);
            let place = i0 + self.place;
            self.own.insert(c.mint, (v + vin, t - tok)); self.cv.insert(c.mint, (v + vin, t - tok));
            if c.arm > 0 { self.other[c.arm - 1].get_or_insert_default().1 += 1; }
            self.pos.insert(c.mint, Pos { arm: c.arm, w: c.w, spend: c.spend, tok, place, slot: s, sell_at: None, why: String::new() });
            self.seq += 1;
            let _ = atx.send(Att { sp: None, w: c.w, n: self.seq, mint: c.mint, sig, tag: pl::PS_TAG | (0x5133 << 32) | self.seq as u64, path: "sim".into(), client: String::new(), slot: s, deadline: c.slot + c.dl, lim: 1.0, min_out: c.min_out, p_sign: 1.0, sign_pos: (s, 0, 0), t_send: now,
                roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) }, tip: 0, wst: "sim", ob6: 0.0, grd: Grd::default(), fa: None, bd: None, x46: Default::default(), rf: None, rg: None, rv7: None });
            p.drain_atts();
            self.show(p, s, place, sig, TradeEvent { mint: c.mint, user: p.user, buy: true, sol: vin, tok, vsol: v + vin, vtok: t - tok, fbps: 95, cbps: 30 }, launch);
        }
        // the account's reads and its close answer some slots later (measured on r141 .. r146: 9 to 13 slots behind the sale)
        let d: Vec<PsMsg> = { let (a, b): (Vec<_>, Vec<_>) = std::mem::take(&mut self.msgs).into_iter().partition(|m| m.0 <= s); self.msgs = b; a.into_iter().map(|m| m.1).collect() };
        for m in d { p.on_msg(m, &|_| false); }
    }
    /// a trade of ours as the feed shows it
    fn show(&self, p: &mut PsLive, s: u64, place: u32, sig: [u8; 64], e: TradeEvent, launch: &impl Fn(&Pk) -> Option<Launch>) {
        let x = arbx::feeds::ExecInfo { index: place as u64, fee: 10_500, ok: true, trades: vec![e], creates: vec![], mayhem: false };
        let t = if self.epoch.0 > 0 { self.epoch.0 + (s - self.epoch.1) * 216_000_000 } else { s * 216_000_000 } + place as u64 * 100_000;
        let a = arbx::feeds::Arrival { feed: 0, slot: s, t_rx: t, t_decoded: t, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![p.user], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        p.on_arrival(&a, s);
        p.on_exec(&a, &x, s, launch, &|_| false, None);
    }
    /// the tape's trades of a coin we traded, on the curve with our trades in it
    pub fn shift(&mut self, tr: &mut [TradeEvent]) {
        if self.own.is_empty() { return; }
        for e in tr.iter_mut().filter(|e| e.vsol > 0) {
            let Some((v, t)) = self.own.get_mut(&e.mint) else { continue };
            if e.buy { e.tok = (e.sol as u128 * *t as u128 / (*v as u128 + e.sol as u128)) as u64; *v += e.sol; *t -= e.tok; }
            else { e.sol = (e.tok as u128 * *v as u128 / (*t as u128 + e.tok as u128)) as u64; *v -= e.sol; *t += e.tok; }
            (e.vsol, e.vtok) = (*v, *t);
        }
    }
    /// behind the tape's tx: the curve, and whether a coin-slot is open now
    pub fn after(&mut self, s: u64, idx: u32, tr: &[TradeEvent], bal: &FxHashMap<(Pk, Pk), u64>) {
        for t in tr.iter().filter(|t| t.vsol > 0) { self.cv.insert(t.mint, (t.vsol, t.vtok)); }
        for i in 0..self.cs.len() {
            let c = &self.cs[i];
            if c.at == s && c.open.is_none() && c.over.is_none() && tr.iter().any(|t| t.mint == c.mint) && self.can(c, bal) { self.cs[i].open = Some(idx); }
        }
    }
    /// the engine's orders
    pub fn cmds(&mut self, p: &mut PsLive, s: u64, idx: u32) {
        for c in p.take_cmds() { match c {
            Cmd::Sell { mint, pid, round, .. } => {
                let why = p.pos.get(&mint).and_then(|q| q.exit).map_or("", |e| e.0).to_string();
                if let Some(q) = self.pos.get_mut(&mint) { q.sell_at = Some((s, idx.saturating_add(self.place), pid, round)); q.why = why; }
            }
            Cmd::Read { mint, min_slot, why, n } => self.msgs.push((s + 5, PsMsg::Read(mint, why, min_slot, n, crate::Tok::Amount(0, s + 5)))),
            Cmd::Close { mint } => self.msgs.push((s + 5, PsMsg::Closed(mint, "sim".into(), Some(s + 5), "sim".into()))),
            _ => {}
        } }
    }
    /// the slot is over: what became of its coin-slots; the failed tries' fees
    pub fn end_slot(&mut self, p: &mut PsLive, s: u64) {
        let (now, old): (Vec<Cs>, Vec<Cs>) = std::mem::take(&mut self.cs).into_iter().partition(|c| c.at > s);
        self.cs = now;
        for mut c in old {
            // (dip108: its last try is still on the way; open at the slot's end = open from the next one's first tx on)
            if c.over.is_none() && c.dl > 0 && c.at == c.slot && !c.tries.is_empty() && (c.slot * 7_919 + c.mint[0] as u64) % 100 < self.late.0 { c.at += 1; c.open = c.open.map(|_| 0); self.late.1 += 1; self.cs.push(c); continue; }
            let why = c.over.unwrap_or(if c.tries.is_empty() { "no try built" } else { "not open" });
            *(if c.arm > 0 { &mut self.other[c.arm - 1].get_or_insert_default().0 } else { &mut self.ends }).entry(why).or_default() += 1;
            let failed = c.tries.len() as u64 - (why == "filled") as u64;
            // (dip113: which of them were extra ones, as the engine tells them apart at a real landing)
            if let Some(m) = p.sh.f47.more([ps90_x::SL1, ps90_x::SL2, ps90_x::SW1, ps90_x::SL3, ps90_x::MK2][c.arm]).filter(|m| m.is_on()) { for t in c.tries.iter().filter(|t| c.won != Some(t.1)) { m.failed(&t.1, 10_500); } }
            for _ in 0..failed { p.x90_failed(c.w, 10_500); }
            if c.arm > 0 { self.other[c.arm - 1].get_or_insert_default().3 += failed as i64 * 10_500; } else { self.fees += failed as i64 * 10_500; }
        }
    }
    pub fn json(&self) -> serde_json::Value { let mut j = self.json0(); if self.late.0 > 0 { j["late"] = serde_json::json!({"pct": self.late.0, "coin_slots": self.late.1, "fills": self.late.2}); }
        for (i, t) in self.other.iter().enumerate().filter_map(|(i, t)| t.as_ref().map(|t| (i, t))) { j[ARMS[i + 1]] = serde_json::json!({"coin_slots": t.0, "fills": t.1, "net": t.2 as f64 / 1e9, "fees": t.3 as f64 / 1e9}); j["fills"] = (self.fills.iter().filter(|f| f.get("arm").is_none()).count()).into(); }
        j }
    fn json0(&self) -> serde_json::Value { serde_json::json!({"ev": "sl1_sim", "place": self.place, "lead_ms": LEAD_MS, "coin_slots": self.ends, "tries_built": self.n_tries, "fills": self.fills.len(), "open": self.pos.len(), "net": self.net as f64 / 1e9, "fees": self.fees as f64 / 1e9, "list": self.fills}) }
}

/// the real sender thread, dry: one lane to nowhere, a made-up key, a made-up blockhash
pub async fn sender_dry(p: &PsLive, key: SigningKey, cfg: Cfg, lanes: Option<Arc<crate::send::Paths>>) -> anyhow::Result<(std::thread::JoinHandle<()>, crossbeam_channel::Receiver<Att>)> {
    if !cfg.dry { anyhow::bail!("the replay's sender runs dry only"); }
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    let rp = |path: &Arc<crate::send::Path>, cfg: &Cfg| RouteP { path: path.clone(), fast: None, bucket: crate::send::TokenBucket::new(cfg.path_max_per_sec as f64, (cfg.path_max_per_sec as u32 / 4).max(1)) };
    match lanes {
        // dip106: a run's own lanes (--sl1-replay-paths) and the routes its flags name
        Some(paths) => {
            for (class, names) in ps62g::routes_of(&cfg.routes) {
                let mut v = Vec::new();
                for n in &names { v.push(rp(paths.list.iter().find(|p| p.name == *n).ok_or_else(|| anyhow::anyhow!("--presend-live-routes: no lane {n} in --sl1-replay-paths"))?, &cfg)); }
                routes.insert(class, v);
            }
            if !routes.contains_key("default") { anyhow::bail!("--presend-live-routes has no default class"); }
            // dip113: the extra tries' own lanes
            ps116_more::apart(ps116_more::opened(), routes.values().flatten().map(|r| r.path.name.as_str())).map_err(anyhow::Error::msg)?;
            let v = ps116_more::opened().iter().map(|n| paths.list.iter().find(|p| p.name == *n).map(|p| rp(p, &cfg)).ok_or_else(|| anyhow::anyhow!("{}: no lane {n} in --sl1-replay-paths", ps116_more::FLAG))).collect::<anyhow::Result<Vec<_>>>()?;
            for r in &v { ps116_more::may(&r.path.name, Some((r.path.kind, r.path.host()))).map_err(anyhow::Error::msg)?; }
            if !v.is_empty() { routes.insert(ps116_more::CLASS.into(), v); }
        }
        None => {
            let pc: arbx::config::SendPath = toml::from_str("name = \"helius-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 1000000\n")?;
            let (paths, _) = crate::send::Paths::new(&[pc], crate::send::PathsOpts::default(), arbx::rec::Rec::off(), false).await?;
            // (as many lanes as r146's route has: three)
            routes.insert("default".into(), vec![rp(&paths.list[0], &cfg), rp(&paths.list[0], &cfg), rp(&paths.list[0], &cfg)]);
        }
    }
    let sc = SCfg { user: key.verifying_key().to_bytes(), key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None, cfg };
    let (sh, out) = (p.sh.clone(), p.out.clone());
    let (atx, arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    Ok((std::thread::Builder::new().name("ps-sender".into()).spawn(move || sender(sh, sc, out, atx))?, arx))
}
