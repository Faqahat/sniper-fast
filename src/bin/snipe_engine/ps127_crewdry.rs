// =====================================================================================================================
// dip120, THE REPLAY TOOL ONLY (--sl1-replay .. --sl1-replay-live --sl1-replay-crew-live): A PUMP FOR CREW'S MESSAGES IN A DRY RUN. The replay tool has no main loop; this stands where the
// loop's arm stands: it takes CREW's messages and hands them to the SAME code the engine's loop calls (`ps126_crewlive::on_msg` -> the gates -> dipmode's `fire_exec` -> the fast
// sender -> the run's lanes, which in a dry run all end at a closed port), keeps the loop's map of reactive positions, calls the loop's own `on_msg` for a landing / a close and the
// loop's own `time_exits`, and tells the pre-send engine how many reactive positions are open (the one-position rule), as the loop does.
// WHAT IS PLAYED (a dry run has no chain; each said in its records, MODELLED):
//   the run's durable nonces: 16 made-up accounts, given a new value two slots after a buy took them;
//   a buy's LANDING: `--sl1-replay-crew-land N` slots behind the loop's slot at the fire (default 1): FAILED if that is behind the guard's deadline, FAILED if the tape's reserve of the
//     coin then gives fewer tokens than the buy's least, else FILLED with the tokens the size buys there; told through the loop's own land message;
//   a SALE: the engine's own sale runs for real against the closed port (its lines say so) and can never be confirmed; one slot behind the sale's word the position is closed here with
//     the SOL the tape's reserve pays then, and that result is handed to CREW's realized hook ("dry-sim").
// THE BUILT TRANSACTIONS, DECODED (`crew_dry_tx`): each copy of a buy is built AGAIN here from the fire's own numbers and signed; its signature is the sent copy's, so these are the
//   sent bytes; the instructions are written out (nonce, CU limit, CU price, guard and its deadline, SOL in, least tokens out, tip).
// Nothing here runs in a run: only the replay tool calls it.
// =====================================================================================================================
use super::*;
use super::super::super::ps126_crewlive::{self as lv, CrewMsg, LoopCx};
use ed25519_dalek::Signer as _;

struct SimPos { fired: u64, sold: bool, sale_seen: Option<u64> }
#[derive(Default)]
struct DryN { picks: u64, buys: u64, copies: u64, matched: u64, filled: u64, failed_deadline: u64, failed_limit: u64, sold: u64, sales: u64, paused_slots: u64, slots: u64, pnl: i64 }
pub struct Dry {
    fast: &'static fastfire::Fast, pool: &'static Arc<noncefan::Pool>, nonces: Vec<(Pk, [u8; 32])>, mrx: tokio::sync::mpsc::UnboundedReceiver<Msg>, mtx: tokio::sync::mpsc::UnboundedSender<Msg>,
    open: HashMap<Pk, LivePos>, pend: Vec<Pend>, log: Arc<DipLog>, rpc: Arc<rpc::Rpc>, key: Arc<SigningKey>, user: Pk, path: Arc<send::Path>, reg: regctl::Reg, lr1: lr1ctl::Lr1, lwr3: lwr3ctl::Lwr3,
    first_seen: rustc_hash::FxHashMap<u64, (u64, u16)>, names: Vec<String>, toks: HashMap<Pk, Tok>, held: Held, curve: FxHashMap<Pk, (u64, u64)>, sim: FxHashMap<Pk, SimPos>,
    land_slots: u64, max_inflight: usize, closed: u64, slot: u64, sim_slot: u64, n: DryN,
}
impl Dry {
    /// the pump of a dry run: the fast sender on the run's lanes (no connection of its own: every write is the async send to the lane's closed port), the made-up nonces, the guard
    pub fn start(p: &mut PsLive, key: &SigningKey, lanes: &Arc<send::Paths>, outp: &str, argv: &[String]) -> anyhow::Result<Dry> {
        let arg = |k: &str, d: u64| argv.iter().position(|x| x == k).and_then(|i| argv.get(i + 1)).and_then(|x| x.parse().ok()).unwrap_or(d);
        if !p.cfg.dry { anyhow::bail!("--sl1-replay-crew-live: only in a dry run (--sl1-replay-live)"); }
        let path = lanes.list.first().cloned().ok_or_else(|| anyhow::anyhow!("--sl1-replay-crew-live: no lane in --sl1-replay-paths"))?;
        let user: Pk = key.verifying_key().to_bytes();
        let _ = SLOT_GUARD.set((GuardEnc { disc: 15, op: 4, acct: true }, arg("--sl1-replay-crew-n", 1)));
        let fast: &'static fastfire::Fast = Box::leak(Box::new(fastfire::for_test(key, user, &lanes.list)));
        let nonces: Vec<(Pk, [u8; 32])> = (0..16u8).map(|i| { let (mut a, mut v) = ([0xD0u8; 32], [0x1Eu8; 32]); a[0] = i; v[0] = i; (a, v) }).collect();
        let pool = Arc::new(noncefan::Pool::new(&nonces)); let _ = noncefan::POOL.set(pool.clone()); let pool: &'static Arc<noncefan::Pool> = Box::leak(Box::new(pool));
        // --sl1-replay-crew-routes SPEC: the reactive path's own table of lanes by the leader's client (a run's --route-by-client), so that a dry run shows the routing and the lanes taken out
        if let Some(spec) = argv.iter().position(|x| x == "--sl1-replay-crew-routes").and_then(|i| argv.get(i + 1)) { let r = lat::parse_routes(spec, lanes)?; let _ = lat::ROUTES.set(r); }
        lv::dry_path_on();
        // CREW's way into "the loop" is this pump's queue: its thread (if the control file started it already) is started again so that its handle holds it
        let (mtx, mrx) = tokio::sync::mpsc::unbounded_channel::<Msg>();
        p.mtx = mtx.clone();
        if p.crew.tap.is_some() { p.crew_thread_stop(); p.crew_thread_start(); }
        let f = format!("{outp}.crewloop.jsonl"); let _ = std::fs::remove_file(&f); let _ = std::fs::remove_file(format!("{outp}.crewcaps"));
        p.crew.lv.caps_path = Some(format!("{outp}.crewcaps"));
        let log = Arc::new(DipLog::open(Some(f.clone()))?);
        eprintln!("sl1 replay: CREW's dry pump is on: the loop's own records of its buys -> {f}; lane {} (+ the run's routing); guard N {}; a buy lands {} slot(s) behind its fire (MODELLED)", path.name, SLOT_GUARD.get().map_or(0, |g| g.1), arg("--sl1-replay-crew-land", 1));
        Ok(Dry { fast, pool, nonces, mrx, mtx, open: HashMap::new(), pend: Vec::new(), log, rpc: Arc::new(rpc::Rpc::new("http://127.0.0.1:9".into())), key: Arc::new(key.clone()), user, path,
            reg: regctl::Reg::new("off", 1_000_000_000, 1_000_000_000, None), lr1: lr1ctl::Lr1::new(false, 1_000_000_000, user, None), lwr3: lwr3ctl::Lwr3::new(false, 1_000_000_000, None),
            first_seen: Default::default(), names: Vec::new(), toks: HashMap::new(), held: Held { on: false, v: std::cell::RefCell::new(Vec::new()) }, curve: FxHashMap::default(), sim: FxHashMap::default(),
            land_slots: arg("--sl1-replay-crew-land", 1), max_inflight: arg("--sl1-replay-crew-inflight", 1) as usize, closed: 0, slot: 0, sim_slot: 0, n: DryN::default() })
    }
    /// the reactive "loop" holds a position on this coin (the pre-send arms ask, as they ask the real loop)
    pub fn holds(&self, m: &Pk) -> bool { self.open.contains_key(m) }
    /// a tx of the tape: the reserve of the coins a buy of CREW is out on
    pub fn trades(&mut self, tr: &[arbx::dip::TradeEvent]) { if self.sim.is_empty() { return; } for t in tr { if self.sim.contains_key(&t.mint) { self.curve.insert(t.mint, (t.vsol, t.vtok)); } } }
    /// THE MESSAGES, as the loop takes them: CREW's to its own code, a landing / a close to the loop's own `on_msg`; then the one-position word to the pre-send engine
    pub fn msgs(&mut self, p: &mut PsLive) {
        while let Ok(m) = self.mrx.try_recv() {
            match m {
                Msg::Crew(m) => {
                    if matches!(*m, CrewMsg::Pick(_)) { self.n.picks += 1; }
                    let env = FireEnv { f: self.fast, npool: Some(self.pool), defer: true, wclock: false, first_seen: &self.first_seen, feed_names: &self.names, held: &self.held, log: &self.log, rpc: &self.rpc, mtx: &self.mtx, user: self.user };
                    lv::on_msg(*m, p, &LoopCx { env: Some(&env), toks: &self.toks, path: &self.path, max_inflight: self.max_inflight, slot_now: self.slot, key: &self.key, user: self.user, rpc: &self.rpc, mtx: &self.mtx, log: &self.log }, &mut self.open, &mut self.pend);
                    let new: Vec<Pk> = self.open.keys().filter(|k| !self.sim.contains_key(*k)).copied().collect();
                    for k in new { self.sim.insert(k, SimPos { fired: self.slot, sold: false, sale_seen: None }); self.curve.insert(k, (self.open[&k].dump_vsol, self.open[&k].dump_vtok)); self.n.buys += 1; self.decode(p, &k); }
                }
                m @ (Msg::Land(..) | Msg::Sold(..)) => crate::dipmode::on_msg(m, &mut self.open, &self.log, &mut self.closed, &self.rpc, &mut self.reg, &mut self.lr1, &mut self.lwr3, Some(p)),
                // (the pre-send engine's own messages had no reader in the replay tool before this pump, and have none now)
                _ => {}
            }
        }
        p.reactive_open(self.open.len());
    }
    /// once a tx of the tape and in every wait: the messages; once a slot: the landings and sales that are played, the loop's time limit, the nonces
    pub fn pump(&mut self, p: &mut PsLive, slot: u64) {
        self.slot = self.slot.max(slot);
        self.msgs(p);
        if self.slot <= self.sim_slot { return; }
        self.sim_slot = self.slot; self.n.slots += 1; if !self.open.is_empty() { self.n.paused_slots += 1; }
        let s = self.slot; let (n, same) = (SLOT_GUARD.get().map_or(0, |g| g.1), p.crew.lv.k.same_slot);
        let mints: Vec<Pk> = self.sim.keys().copied().collect();
        for m in mints {
            // (what the loop's position says now; nothing of it is held across the loop's own calls below)
            let Some((in_air, dump_slot, spend, min_out, ref_v, buy_sig, exit, tokens, tips, land0)) = self.open.get(&m).map(|o| (o.land.is_none() && o.buy_ok.is_none(), o.dump_slot, o.spend, o.min_out, o.dump_vsol, o.buy_sig.clone(), o.exit, o.tokens, o.tips, o.land.map(|l| l.0)))
                else { self.sim.remove(&m); self.curve.remove(&m); continue };
            let (vs, vt) = self.curve.get(&m).copied().unwrap_or((ref_v, 1));
            let (fired, sold, sale_seen) = { let sp = &self.sim[&m]; (sp.fired, sp.sold, sp.sale_seen) };
            if in_air && s >= fired + self.land_slots {
                let land = fired + self.land_slots; let deadline = if same { dump_slot } else { dump_slot + n };
                let xin = (spend as f64 / 1.0125) as u128; let q = (vt as u128 * xin / (vs as u128 + xin)) as u64;
                let (ok, why) = if land > deadline { self.n.failed_deadline += 1; (false, "behind the guard's deadline") } else if q < min_out { self.n.failed_limit += 1; (false, "the reserve there gives fewer tokens than the least") } else { self.n.filled += 1; (true, "filled") };
                let l = Landed { sig: buy_sig.clone(), send_slot: fired, land_slot: Some(land), ok, t_seen: None, via: "status", last_valid: 0, err: (!ok).then(|| serde_json::json!({"InstructionError": [3, {"Custom": if land > deadline { 6001 } else { 6042 }}]})), roles: (None, None), tokens: ok.then_some(q), t_sent: None, tips: 0, fan: Vec::new() };
                p.rec(serde_json::json!({"ev": "crew_dry_land", "label": "MODELLED", "mint": b58(&m), "buy_sig": buy_sig, "fired_slot": fired, "land_slot": land, "deadline": deadline, "group_slot": dump_slot, "result": why, "reserve_then": vs, "reserve_ref": ref_v, "ratio": vs as f64 / ref_v.max(1) as f64, "tokens": q, "min_out": min_out, "t": now_ns()}));
                crate::dipmode::on_msg(Msg::Land(m, l), &mut self.open, &self.log, &mut self.closed, &self.rpc, &mut self.reg, &mut self.lr1, &mut self.lwr3, Some(p));
                continue;
            }
            let Some((why, xs, _, _)) = exit else { continue }; if sold { continue; }
            match sale_seen {
                None => { self.sim.get_mut(&m).unwrap().sale_seen = Some(s); self.n.sales += 1; }
                Some(at) if s > at => {
                    self.sim.get_mut(&m).unwrap().sold = true;
                    let out = (arbx::dip::sell_sol_out(vs, vt, tokens) as f64 * 0.9875) as i64; let fees = (p.crew.lv.k.fee() + tips + 5_000 + 300_000) as i64; let pnl = out - spend as i64 - fees; self.n.sold += 1; self.n.pnl += pnl;
                    p.rec(serde_json::json!({"ev": "crew_dry_sale", "label": "MODELLED", "mint": b58(&m), "why": why, "asked_slot": xs, "closed_slot": s, "land": land0, "tokens": tokens, "reserve_then": vs, "sol_out": out, "spend": spend, "fees": fees, "pnl": pnl, "t": now_ns()}));
                    crate::dipmode::on_msg(Msg::Sold(m, SellOut { sold_at: Some(s), sigs: Vec::new(), last: None, attempts: 1, last_qty: (tokens, true), first_send_us: None }), &mut self.open, &self.log, &mut self.closed, &self.rpc, &mut self.reg, &mut self.lr1, &mut self.lwr3, Some(p));
                    let _ = lv::rz_hook(&m, pnl, "dry-sim");
                }
                _ => {}
            }
        }
        // the loop's own time limit (CREW's 200 slots ride in its position)
        time_exits(&mut self.open, s, 6, &self.log, &self.key, self.user, &self.rpc, &self.path, &self.mtx);
        // the nonces: an account a buy took has a new value in the next slot (as if its buy had landed or was seen failed); the copies are decoded at the fire, before this
        for i in 0..self.nonces.len() { let mut v = self.nonces[i].1; v[1..9].copy_from_slice(&s.to_le_bytes()); if self.pool.observe(i, s, Ok(v)).is_some() { self.nonces[i].1 = v; } }
        p.reactive_open(self.open.len());
    }
    /// a buy's copies, BUILT AGAIN from the fire's numbers and signed: the same signature = the same bytes. Then its instructions, written out
    fn decode(&mut self, p: &mut PsLive, mint: &Pk) {
        let Some(o) = self.open.get(mint) else { return }; let k = p.crew.lv.k.clone(); let Some((g, n)) = SLOT_GUARD.get().copied() else { return };
        let deadline = if k.same_slot { o.dump_slot } else { o.dump_slot + n };
        let (_cu, _sp) = (cu_scope(Some(k.cu_price)), sp_scope(Some(k.cu_limit), None));
        let copies: Vec<(String, u64, Option<Pk>, Vec<String>)> = if o.vars.is_empty() { vec![(o.buy_sig.clone(), o.tips, None, vec![])] } else { o.vars.iter().map(|v| (v.sig.clone(), v.tip, v.tip_acct, v.paths.clone())).collect() };
        let mut out = Vec::new();
        for (sig, tip, tip_acct, lanes) in copies {
            self.n.copies += 1; let tp = tip_acct.filter(|_| tip > 0).map(|a| (a, tip)); let mut hit = None;
            for (acct, val) in &self.nonces {
                let ixs = fastfire::nonce_variant_ixs(self.user, &o.launch, *acct, tp, o.spend, o.min_out, Some((g, deadline)));
                let Ok(msg) = build::compile_v0(self.user, &ixs, *val, &[], &[]) else { continue };
                if bs58::encode(self.key.sign(&msg.bytes).to_bytes()).into_string() == sig { hit = Some((*acct, *val, ixs, msg.bytes.len() + 65)); break; }
            }
            match hit {
                Some((acct, val, ixs, bytes)) => { self.n.matched += 1;
                    let gx = guard_ix_enc(g, deadline);
                    let said: Vec<serde_json::Value> = ixs.iter().map(|ix| {
                        let d = &ix.data; let u64at = |o: usize| d.get(o..o + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()));
                        if ix.program == [0u8; 32] && d.get(..4) == Some(&[4, 0, 0, 0]) { serde_json::json!({"what": "advance_nonce", "account": b58(&ix.accounts[0].key)}) }
                        else if ix.program == [0u8; 32] && d.get(..4) == Some(&[2, 0, 0, 0]) { serde_json::json!({"what": "tip", "lamports": u64at(4), "to": ix.accounts.get(1).map(|a| b58(&a.key))}) }
                        else if ix.program == arbx::tx::COMPUTE_BUDGET && d.first() == Some(&2) { serde_json::json!({"what": "cu_limit", "units": d.get(1..5).map(|b| u32::from_le_bytes(b.try_into().unwrap()))}) }
                        else if ix.program == arbx::tx::COMPUTE_BUDGET && d.first() == Some(&3) { serde_json::json!({"what": "cu_price", "micro_lamports": u64at(1)}) }
                        else if ix.program == arbx::tx::COMPUTE_BUDGET { serde_json::json!({"what": "compute_budget_other", "tag": d.first()}) }
                        else if ix.program == gx.program && *d == gx.data { serde_json::json!({"what": "slot_guard", "lands_at_or_before": deadline, "program": b58(&ix.program)}) }
                        else if d.starts_with(&arbx::snipe_build::BUY_EXACT_QUOTE_IN_V3_DISC) { serde_json::json!({"what": "buy", "sol_in": u64at(8), "min_tokens_out": u64at(16), "program": b58(&ix.program)}) }
                        else { serde_json::json!({"what": "other", "program": b58(&ix.program), "data_bytes": d.len()}) }
                    }).collect();
                    out.push(serde_json::json!({"sig": sig, "same_signature": true, "lanes": lanes, "bytes": bytes, "nonce_account": b58(&acct), "nonce_value": b58(&val), "instructions": said})); }
                None => out.push(serde_json::json!({"sig": sig, "same_signature": false, "lanes": lanes})),
            }
        }
        p.rec(serde_json::json!({"ev": "crew_dry_tx", "mint": b58(mint), "buy_sig": o.buy_sig, "group_slot": o.dump_slot, "size": o.spend, "min_out": o.min_out, "deadline": deadline, "cu_limit": k.cu_limit, "cu_price": k.cu_price, "copies": out,
            "how": "each copy built again from the fire's numbers and signed here: the same signature = the sent bytes", "t": now_ns()}));
    }
    /// the end of the replay: what the pump saw
    pub fn finish(&mut self, p: &mut PsLive) {
        let n = &self.n;
        let j = serde_json::json!({"ev": "crew_dry_end", "label": "DRY, landings and sales MODELLED", "picks": n.picks, "buys_sent": n.buys, "copies": n.copies, "copies_same_signature": n.matched, "filled": n.filled, "failed_behind_deadline": n.failed_deadline, "failed_at_the_limit": n.failed_limit,
            "sales_asked": n.sales, "sold": n.sold, "pnl_modelled": n.pnl, "slots": n.slots, "slots_with_a_crew_buy_out": n.paused_slots, "open_at_the_end": self.open.len(), "land_slots": self.land_slots, "t": now_ns()});
        eprintln!("sl1 replay, CREW dry: {j}"); p.rec(j);
    }
}
