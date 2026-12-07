// ===================================================================================================================
// dip66 MH3-O, THE ENGINE SIDE (owner OK 7 Dec 2026 ~8 AM PKT; spec ~/sniper-studies/sniper-mh3-1207/MH3_SPEC.md; the rule src/mh3.rs;
// the keys mh3ctl.rs; the docs ~/sniper-handoff/dip66/). A child of mh2arm.rs: MH3 USES THE MH2-R ARM'S MACHINERY (the Mayhem books,
// the copies' build / registration / writes, the landings, the fill, the position, the agent-buy exit at shred sight, the slot timer,
// the reserve guard, the sell loop with the close inside and dip64's 6005 / 6024 / failed-sell rules, the wallet deltas, the HELD rule,
// the control file) with ITS OWN keys, ledger, budgets, caps, stats and records (kind "mh3"), so MH2 can stay in log in the same run.
// NOTHING HERE RUNS until the "mh3" key first leaves "off": absent / "off" = dip64d byte for byte (dip66_golden_tests.rs).
//
// THE TRIGGER'S PATH (the event loop's thread, no RPC, no wait): the executed feed's TradeEvent of another wallet's SELL on a Mayhem
//   book -> mh3::decide_o on the book BEFORE it takes the trade -> the caps / one position per token / (log) the paper chain -> probe /
//   live FIRE at once (one separately signed copy per lane of "mh3_send": CU limit, CU price, the Lighthouse slot deadline = the dump's
//   slot + the profile's deadline_slots, the NON-idempotent token-account create, the WSOL account, buy_exact_quote_in_v3(size, min out
//   at 1.02 x the post-dump price), the lane's tip, the run's loaded-data limit last) -> the book takes the trade -> mh3_trigger,
//   the paper window.
// RECORDS (kind "mh3"): mh3_trigger, mh3_fire, mh3_copy (tx behind the dump, buys by others before our landing), mh3_fire_end,
//   mh3_fill, mh3_exit, mh3_sell_land, mh3_position (wallet deltas), mh3_unsold, mh3_wallet, mh3_paper, mh3_hour, mh3_day, mh3_status,
//   mh3_budget, mh3_recipe, mh3_start, run_end.mh3; the line "MH3 status:".
// ===================================================================================================================
use super::*;
use super::super::mh3ctl;
use arbx::mh3;

/// MH3's fire / position ids carry this bit (MH2's come from mh2::Core's counter; the lane probe's impossible fill has bit 62)
pub const M3_BIT: u64 = 1 << 61;
/// first sightings of unexecuted txs kept for the trigger's lead_ms (sig8 -> t_rx, feed)
const SEEN3_MAX: usize = 65_536;
const LEAD_MAX: usize = 20_000;

/// the paper sums (an hour's and the run's)
#[derive(Default, Clone)]
pub struct PSum {
    pub n: u64, pub fills: [u64; mh3::ND], pub pnl: [f64; mh3::ND],
    pub exp_f: f64, pub exp_curve: f64, pub exp_net: f64, pub exp_cal: f64, pub exp_cal_f: f64,
    pub act_n: u64, pub act_fills: u64, pub act_paper_fills: u64, pub act_pnl: f64, pub act_curve: f64,
}
impl PSum {
    fn add(&mut self, r: &mh3::PaperRec) {
        self.n += 1;
        for (j, row) in r.rows.iter().enumerate().take(mh3::ND) { if row.fill { self.fills[j] += 1; } self.pnl[j] += row.pnl; }
        self.exp_f += r.exp.f; self.exp_curve += r.exp.curve; self.exp_net += r.exp.net; self.exp_cal += r.exp.cal; self.exp_cal_f += r.exp.cal_f;
        if let Some(a) = &r.act { self.act_n += 1; if a.r.fill { self.act_fills += 1; } if a.paper_fill { self.act_paper_fills += 1; } self.act_pnl += a.r.pnl; self.act_curve += a.r.curve; }
    }
    fn json(&self) -> serde_json::Value {
        let per = |x: f64, n: f64| if n > 0.0 { Some(x / n * 1e3) } else { None };
        serde_json::json!({"n": self.n, "rows": mh3::ROWS[..mh3::ND].iter().enumerate().map(|(j, r)| serde_json::json!({"row": r.name, "fills": self.fills[j], "pnl": self.pnl[j]})).collect::<Vec<_>>(),
            "exp": {"fills": self.exp_f, "curve": self.exp_curve, "net": self.exp_net, "cal": self.exp_cal, "cal_fills": self.exp_cal_f,
                    "net_per_fill_msol": per(self.exp_net, self.exp_f), "cal_per_fill_msol": per(self.exp_cal, self.exp_cal_f)},
            "act": {"n": self.act_n, "fills": self.act_fills, "paper_fills": self.act_paper_fills, "pnl": self.act_pnl, "curve": self.act_curve}})
    }
}

/// the MH3-O arm's own state inside the MH2-R arm
pub struct M3 {
    pub ctl: mh3ctl::State,
    pub paper: mh3::Paper,
    pub led: mh2::Ledger,
    pub(super) st: Stats,
    pub(super) hour: Hour, pub(super) tot: Hour,
    pub ph: PSum, pub pt: PSum,
    pub fills: u64, pub sell_failed_max: u32,
    pub fps: mh2::Bucket,
    /// the exit settings in mh2::Params' shape (mh2::exit_on_trade / exit_on_clock read reserve_min, tp, exit_slots)
    pub xp: mh2::Params,
    /// the paper's fixed costs (the recipe's; else one copy at CU 100,000 x 1,000 + the 50,000 sell)
    pub cost: (f64, f64),
    pub(super) next: u64,
    pub(super) seen: FxHashMap<u64, (u64, u16)>, pub(super) seen_q: VecDeque<u64>,
    pub(super) lead: Vec<f64>, pub(super) lead_n: u64, pub(super) lead_seen: u64,
    pub(super) started: bool, pub(super) last_recipe_err: Option<&'static str>,
    /// mints whose latest position was MH3's (the late wallet deltas' ledger)
    pub mints: FxHashSet<Pk>,
    pub test_recipe: Option<Recipe>,
}
impl M3 {
    pub fn new(can_send: bool, cap: u64, ctl: Option<String>) -> M3 {
        let st = mh3ctl::State::new(can_send, cap, ctl);
        let p = st.k.p;
        M3 { ctl: st, paper: mh3::Paper::new(mh3::PaperP::of(&p)), led: mh2::Ledger::default(), st: Stats::default(), hour: Hour::default(), tot: Hour::default(), ph: PSum::default(), pt: PSum::default(),
            fills: 0, sell_failed_max: 0, fps: mh2::Bucket::new(mh3ctl::FPS_DEF), xp: xp_of(&p), cost: (p.cost_fill, p.cost_nofill), next: 0, seen: FxHashMap::default(), seen_q: VecDeque::new(),
            lead: Vec::new(), lead_n: 0, lead_seen: 0, started: false, last_recipe_err: None, mints: FxHashSet::default(), test_recipe: None }
    }
    fn next_id(&mut self) -> u64 { self.next += 1; M3_BIT | self.next }
    /// an unexecuted arrival's first sighting (the trigger's lead_ms)
    #[inline]
    pub fn seen_note(&mut self, sig: &[u8; 64], t_rx: u64, feed: u16) {
        let k = sig8(sig);
        if self.seen.contains_key(&k) { return; }
        self.seen.insert(k, (t_rx, feed));
        self.seen_q.push_back(k);
        while self.seen_q.len() > SEEN3_MAX { if let Some(o) = self.seen_q.pop_front() { self.seen.remove(&o); } }
    }
}
/// the exit settings as mh2::Params (only reserve_min, tp, exit_slots are read by the exit rules)
fn xp_of(p: &mh3::Params) -> mh2::Params { mh2::Params { reserve_min: p.reserve_min, tp: p.tp, exit_slots: p.exit_slots, ..mh2::Params::V1 } }

/// which arm a fire / position id belongs to
#[inline]
pub fn arm_of(id: u64) -> Arm { if id & M3_BIT != 0 && id & (1u64 << 62) == 0 { Arm::Mh3 } else { Arm::Mh2 } }

/// what the trigger decided before the book took the dump (mh3_sell -> mh3_after)
pub struct T3 { id: u64, d: mh3::Decision, would: bool, why: &'static str, fired: Option<usize>, not_sent: Option<&'static str>, chain_free: bool, seller: Pk, t_dec: u64, size: u64 }

impl Mh2 {
    /// MH3 follows the tape or has something left to finish
    #[inline]
    pub fn m3_active(&self) -> bool { self.m3.ctl.used && (self.m3.ctl.on() || self.pos.values().any(|p| arm_of(p.id) == Arm::Mh3) || self.fires.keys().any(|id| arm_of(*id) == Arm::Mh3)) }
    /// MH3's open positions and fires in flight (its caps)
    fn m3_open(&self) -> usize { self.pos.values().filter(|p| arm_of(p.id) == Arm::Mh3).count() + self.fires.keys().filter(|id| arm_of(**id) == Arm::Mh3).count() }
    /// MH3's open positions' cost (the run's kill switch adds it)
    pub fn m3_open_cost(&self) -> u64 { self.m3.led.open_cost() }

    fn emit3(&mut self, outs: Vec<mh3ctl::Out>) {
        for o in outs {
            if let Some((why, what)) = &o.alert {
                self.exec(Cmd::Alert { level: arbx::alerts::Level::Warning, kind: "dip_mh3_budget", key: why.to_string(), icon: "⏸️", title: "MH3 back to LOG: a budget was reached".into(),
                    body: vec![("budget".into(), why.to_string()), ("what".into(), what.clone()), ("fills".into(), self.m3.fills.to_string()), ("MH3 wallet net (run)".into(), format!("{:+.4} SOL", solf(self.m3.led.total.net())))] });
            }
            self.rec(o.rec);
            self.line(o.line);
        }
    }

    /// the control file's MH3 keys (every ~10 s on its mtime; `force`: now)
    pub(super) fn m3_check(&mut self, force: bool) {
        if !force && !self.m3.ctl.due() { return; }
        let was = (self.m3.ctl.mode, self.m3.ctl.k.clone());
        let outs = self.m3.ctl.check(force);
        self.emit3(outs);
        self.m3_after_keys(was);
    }
    /// the tests: the keys as a parsed control file
    pub(super) fn m3_apply(&mut self, text: &str) {
        let was = (self.m3.ctl.mode, self.m3.ctl.k.clone());
        let outs = self.m3.ctl.apply(mh3ctl::ctl_parse(text.as_bytes(), self.m3.ctl.cap), "test");
        self.emit3(outs);
        self.m3_after_keys(was);
    }
    fn m3_after_keys(&mut self, was: (mh3ctl::Mode, mh3ctl::Keys)) {
        if !self.m3.ctl.used { return; }
        let k = self.m3.ctl.k.clone();
        if !self.m3.started {
            self.m3.started = true;
            arbx::dip::rsol_on();
            arbx::feeds::own_fail_watch(self.user);
            let line = format!("DIP66 MH3-O (Mayhem arm on ANOTHER wallet's executed dump; nothing runs until its mode leaves off): trigger = an executed SELL by a wallet that is neither the agent nor ours with a single-trade drop >= {:.0}% on a Mayhem book; pools {:.2}-{:.2} SOL after it, reserve >= {:.2}, seen >= {} slots, >= {} agent trades | buy {:.4} SOL, limit {:.2}x the post-dump price | exit: the agent's next buy (a later slot than the dump) at >= {}x entry, else {} slots, the reserve guard | caps {} positions, {} fires/s | control key \"{}\": off | log | probe | live (probe / live at the first read HELD)",
                k.p.drop * 100.0, k.p.v_lo / 1e9, k.p.v_hi / 1e9, k.p.reserve_min, k.p.min_age, k.p.min_agn, solf(k.p.size as i64), k.p.limit_post, k.p.tp, k.p.exit_slots, k.max_pos, k.fps, mh3ctl::K_MODE);
            self.rec(serde_json::json!({"ev": "mh3_start", "mode": self.m3.ctl.mode.s(), "keys": self.m3.ctl.keys_json(), "can_send": self.m3.ctl.can_send, "guard": self.guard.is_some(), "mh2_only": mh2_only(), "loaded_limit": self.ll}));
            self.line(line);
        }
        if k.fps != was.1.fps { self.m3.fps = mh2::Bucket::new(k.fps); }
        self.m3.xp = xp_of(&k.p);
        let (cf, cn) = self.m3.cost;
        self.m3.paper.p = mh3::PaperP { tp: k.p.tp, exit_slots: k.p.exit_slots, reserve_min: k.p.reserve_min, cost_fill: cf, cost_nofill: cn };
        if self.m3.ctl.on() && (k.send != was.1.send || k.copies != was.1.copies || k.tip_max != was.1.tip_max || k.sell_fee != was.1.sell_fee || self.m3.ctl.mode != was.0) { self.m3_recipe_note(); }
        if self.m3.ctl.mode.sends() && !was.0.sends() { self.m3_budget_check(); }
    }

    /// the recipe of the next MH3 fire (the tests' own; else the profile file's "mh3_send")
    fn recipe3(&self) -> std::result::Result<Recipe, &'static str> {
        if let Some(r) = &self.m3.test_recipe { return Ok(r.clone()); }
        let Some(name) = self.m3.ctl.k.send.as_deref() else { return Err("no_profile") };
        let snap = sendctl::snapshot();
        let Some(p) = snap.file.get(name) else { return Err("profile_missing") };
        recipe_of(p, snap.file.id, self.m3.ctl.k.copies, self.m3.ctl.k.tip_max, &|n| {
            let ps = ALL_PATHS.get()?;
            let path = ps.list[ps.index(n)?].clone();
            Some(LaneT { name: n.to_string(), tip: path.tip(0), path: Some(path) })
        })
    }
    fn m3_recipe_note(&mut self) {
        let sell_fee = self.m3.ctl.k.sell_fee;
        match self.recipe3() {
            Ok(r) => {
                let (cf, cn) = r.costs(sell_fee);
                self.m3.cost = (cf, cn); self.m3.paper.p.cost_fill = cf; self.m3.paper.p.cost_nofill = cn;
                self.m3.last_recipe_err = None;
                let mut j = r.json();
                j["ev"] = "mh3_recipe".into(); j["ok"] = true.into(); j["cost_fill"] = cf.into(); j["cost_nofill"] = cn.into(); j["sell_fee"] = sell_fee.into(); j["loaded_limit"] = self.ll.into();
                self.rec(j);
                self.line(format!("  MH3 SEND RECIPE: profile {} | {} copy(ies) on {} | CU limit {} x price {} = {} lamports per failed copy | tips {} | deadline the dump's slot + {} | {}{} | paper costs: a filled trip {:.6} SOL, a fire that does not fill {:.6} SOL",
                    r.name, r.lanes.len(), r.lanes.iter().map(|l| l.name.as_str()).collect::<Vec<_>>().join(" + "), r.cu_limit, r.cu_price, fail_fee(r.cu_limit, r.cu_price),
                    r.lanes.iter().map(|l| l.tip.map_or("none".to_string(), |t| t.1.to_string())).collect::<Vec<_>>().join(" / "), r.deadline_slots, self.ll_text(),
                    if r.dropped.is_empty() { String::new() } else { format!(" | LEFT OUT: {}", r.dropped.iter().map(|d| format!("{} ({})", d.0, d.1)).collect::<Vec<_>>().join(", ")) }, cf / 1e9, cn / 1e9));
            }
            Err(e) => {
                if self.m3.last_recipe_err != Some(e) || self.m3.ctl.mode.sends() {
                    self.rec(serde_json::json!({"ev": "mh3_recipe", "ok": false, "err": e, "mh3_send": self.m3.ctl.k.send}));
                    self.line(format!("  MH3 SEND RECIPE: NONE ({e}; \"{}\": {}): {}", mh3ctl::K_SEND, self.m3.ctl.k.send.as_deref().unwrap_or("absent"),
                        if self.m3.ctl.mode.sends() { "NOTHING CAN FIRE until it names a reactive profile of the profile file with a lane whose tip is <= mh3_tip_max" } else { "the paper uses one copy at CU 100,000 x 1,000 + the 50,000 sell" }));
                }
                self.m3.last_recipe_err = Some(e);
            }
        }
    }

    // ---- the trigger -------------------------------------------------------------------------------------------------------------

    /// ANOTHER WALLET'S EXECUTED SELL on a Mayhem book (called BEFORE the book takes it): the rule, the caps, the fire
    pub(super) fn mh3_sell(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, e: &arbx::dip::TradeEvent, blocked: &dyn Fn(&Pk) -> Option<&'static str>) -> Option<T3> {
        let tr = mh2::Tr { slot: a.slot, idx: x.index as u32, mint: e.mint, agent: false, ours: false, buy: false, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok, rsol: None,
            fr: arbx::presend::fee_rate(e.fbps, e.cbps) };
        let d = { let bk = self.core.books.get(&e.mint)?; mh3::decide_o(bk, &tr, &self.m3.ctl.k.p, self.m3.ctl.size_over()) };
        self.m3.st.sells_seen += 1;
        if !d.trigger { return None; }
        let id = self.m3.next_id();
        let mint = e.mint;
        let chain_free = !self.m3.paper.chain_open(&mint, a.slot);
        let mode = self.m3.ctl.mode;
        let (mut would, mut why) = (d.pass, d.why);
        if would {
            let now = arbx::fast::mono_ns();
            let on_mint = self.pos.contains_key(&mint) || self.inflight.contains_key(&mint);
            let open = self.m3_open();
            if self.bags.contains(&mint) { would = false; why = "bag_held"; }
            else if let Some(w) = blocked(&mint) { would = false; why = w; }
            else if let Err(w) = mh2::cap_check(open, on_mint, self.m3.ctl.k.max_pos, &mut self.m3.fps, now) { would = false; why = w; }
            // log: one PAPER position per token (the study's chain)
            else if !mode.sends() && !chain_free { would = false; why = "paper_open"; }
        }
        let (mut fired, mut not_sent) = (None, None);
        if would && mode.sends() { match self.fire3(a, x, id, mint, &d) { Ok(n) => fired = Some(n), Err(w) => { not_sent = Some(w); *self.m3.st.not_sent.entry(w).or_default() += 1; } } }
        self.m3.st.triggers += 1;
        if d.pass { self.m3.st.pass += 1; }
        if would { self.m3.st.would += 1; } else { *self.m3.st.skips.entry(why).or_default() += 1; if why == "reserve" { self.m3.st.reserve_skips += 1; } }
        for h in [&mut self.m3.hour, &mut self.m3.tot] { h.triggers += 1; if d.pass { h.pass += 1; } if would { h.would += 1; } }
        Some(T3 { id, d, would, why, fired, not_sent, chain_free, seller: e.user, t_dec: arbx::feeds::clock::now_ns(), size: d.f.size })
    }

    /// after the book took the dump: the paper window, the trigger's record
    pub(super) fn mh3_after(&mut self, t: T3, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, e: &arbx::dip::TradeEvent, out: &mh2::TradeOut) {
        let d = t.d;
        let (rk, fr) = self.core.books.get(&e.mint).map_or((false, mh2::FEE), |b| (b.r_known, b.fee()));
        let paper = d.pass && (t.fired.is_some() || t.chain_free);
        if paper {
            let post = mh3::Pool { v: out.post.v, k: out.post.k, r: if rk { out.post.r } else { f64::NAN } };
            self.m3.paper.open(t.id, e.mint, a.slot, x.index as u32, post, t.size, fr, d.f.min_out, t.fired.is_some(), t.chain_free);
        }
        // the dump's first sighting before execution (shreds / entries): how far the executed feed trails it
        let first = self.m3.seen.get(&sig8(&a.tx.sig)).copied();
        let lead = first.map(|f| (a.t_rx as i64 - f.0 as i64) as f64 / 1e6);
        if d.pass {
            self.m3.lead_n += 1;
            if let Some(l) = lead { self.m3.lead_seen += 1; if self.m3.lead.len() < LEAD_MAX { self.m3.lead.push(l); } }
        }
        let f = &d.f;
        self.rec(serde_json::json!({"ev": "mh3_trigger", "kind": "mh3", "id": t.id, "mint": b58(&e.mint), "src": "exec", "slot": a.slot, "idx": x.index, "sig": s58(&a.tx.sig), "seller": b58(&t.seller),
            "t": a.t_rx, "feed": a.feed, "lead_ms": lead, "seen_first": first.is_some(), "feed_first": first.map(|f| f.1), "decision_us": (t.t_dec as i64 - a.t_rx as i64) as f64 / 1e3,
            "mode": self.m3.ctl.mode.s(), "sol": f.sol, "tok": f.tok, "drop1": f.drop, "p_before": f.p_before, "p_after": f.p_after, "v_before": f.v0 / 1e9, "v_after": f.v1 / 1e9, "k_before": f.k0, "k_after": f.k1,
            "r_after": if rk { Some(out.post.r / 1e9) } else { None }, "rtv": f.rtv, "age": f.age, "agn": f.agn, "act20": f.act20, "size": f.size, "min_out": f.min_out, "limit_p": f.limit_p,
            "pass": d.pass, "would_fire": t.would, "why": if t.would { serde_json::Value::Null } else { t.why.into() }, "paper": paper, "chain_free": t.chain_free, "fired": t.fired, "not_sent": t.not_sent}));
    }

    /// FIRE: the copies of MH3 trigger `id` on `mint` (the dump at a.slot, block index x.index). Err: not sent, why
    fn fire3(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, id: u64, mint: Pk, d: &mh3::Decision) -> std::result::Result<usize, &'static str> {
        if let Some(w) = self.run_stopped() { return Err(w); }
        let Some(guard) = self.guard else { return Err("no_slot_guard") };
        let recipe = self.recipe3()?;
        let Some((bh, age)) = self.blockhash() else { return Err("no_blockhash") };
        if age > Duration::from_secs(20) { return Err("blockhash_old"); }
        let f = &d.f;
        if f.size > self.m3.ctl.cap { return Err("size_over_max_sol"); }
        let bal = if self.q.is_some() { 0 } else { ACCT.bal.load(Ordering::SeqCst) };
        if bal > 0 && bal < f.size + 10_000_000 + ACCT.reserved.load(Ordering::SeqCst) { return Err("balance"); }
        if !self.m3.fps.take(arbx::fast::mono_ns()) { return Err("cap_fps"); }
        let deadline = a.slot + recipe.deadline_slots;
        let copies = build_copies(self.user, &self.key, mint, f.size, f.min_out, recipe.cu_limit, recipe.cu_price, deadline, guard, bh, &recipe.lanes, self.ll).map_err(|_| "build_error")?;
        for (i, c) in copies.iter().enumerate() { self.by_sig.insert(c.sig, Own::Copy(id, i as u8)); }
        self.inflight.insert(mint, id);
        let t_send = arbx::feeds::clock::now_ns();
        let mut cs = Vec::with_capacity(copies.len());
        for (i, c) in copies.iter().enumerate() {
            let w = self.write(&recipe.lanes[i], &c.raw, id.wrapping_mul(16) + i as u64);
            cs.push(CopyS { lane: c.lane.clone(), sig: c.sig, cu_price: c.cu_price, tip: c.tip, roles: c.roles, t_send, w, res: None, emitted: false, buys: 0 });
        }
        let t_done = arbx::feeds::clock::now_ns();
        let probe = self.m3.ctl.mode == Mode::Probe;
        let n = cs.len();
        let rec = serde_json::json!({"ev": "mh3_fire", "id": id, "mint": b58(&mint), "slot": a.slot, "idx": x.index, "mode": self.m3.ctl.mode.s(), "t_exec": a.t_rx, "feed": a.feed,
            "decision_us": (t_send as i64 - a.t_rx as i64) as f64 / 1e3, "write_us": (t_done as i64 - t_send as i64) as f64 / 1e3, "bh_age_ms": age.as_secs_f64() * 1e3,
            "pool": {"v_after": f.v1 / 1e9, "v_before": f.v0 / 1e9, "rtv": f.rtv}, "drop1": f.drop, "size": f.size, "min_out": f.min_out, "limit_p": f.limit_p, "deadline": deadline,
            "sp": recipe.name, "sp_file": format!("{:016x}", recipe.file), "cu_limit": recipe.cu_limit, "loaded_limit": self.ll,
            "copies": cs.iter().enumerate().map(|(i, c)| serde_json::json!({"copy": i, "lane": c.lane, "cu_price": c.cu_price, "tip": c.tip, "tip_acct": copies[i].tip_acct.map(|a| b58(&a)), "sig": s58(&c.sig), "w": c.w, "bytes": copies[i].raw.len()})).collect::<Vec<_>>()});
        self.fires.insert(id, Fire { mint, slot: a.slot, deadline, size: f.size, min_out: f.min_out, probe, cu_limit: recipe.cu_limit, copies: cs, x: Some((a.slot, x.index)), filled: false, swept: false, t_fire: t_send, buys: 0 });
        self.m3.led.fire();
        self.m3.st.fires += 1; self.m3.st.copies += n as u64;
        for h in [&mut self.m3.hour, &mut self.m3.tot] { h.fires += 1; h.copies += n as u64; }
        self.rec(rec);
        Ok(n)
    }

    /// every trade of a book (after the book took it): our MH3 fill's actual paper row, the contest count of an MH3 fire in flight,
    /// the paper windows
    pub(super) fn mh3_paper_trade(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, e: &arbx::dip::TradeEvent, agent: bool, ours: bool, out: &mh2::TradeOut) {
        if ours && e.buy {
            if let Some(Own::Copy(id, _)) = self.by_sig.get(&a.tx.sig).copied() { if arm_of(id) == Arm::Mh3 { self.m3.paper.land_fill(id, a.slot, x.index as u32, e.tok, e.sol); } }
        }
        // buys by other wallets that executed between the dump and our copy's landing (the copy record's "buys_before")
        if !agent && !ours && e.buy {
            if let Some(&fid) = self.inflight.get(&e.mint) {
                if arm_of(fid) == Arm::Mh3 { if let Some(f) = self.fires.get_mut(&fid) { if f.copies.iter().any(|c| c.res.is_none()) { f.buys += 1; } } }
            }
        }
        let rk = self.core.books.get(&e.mint).is_some_and(|b| b.r_known);
        let tr = mh2::Tr { slot: a.slot, idx: x.index as u32, mint: e.mint, agent, ours, buy: e.buy, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok, rsol: None, fr: 0.0 };
        self.m3.paper.trade(&tr, mh3::Pool { v: out.post.v, k: out.post.k, r: if rk { out.post.r } else { f64::NAN } });
    }

    /// a finished paper window: its record, the sums
    pub(super) fn m3_paper_done(&mut self, r: mh3::PaperRec) {
        self.m3.ph.add(&r); self.m3.pt.add(&r);
        let Ok(mut j) = serde_json::to_value(&r) else { return };
        j["ev"] = "mh3_paper".into();
        self.rec(j);
    }

    /// the slot clock's MH3 part (Mh2::tick): the paper's clock, the day / hour, the budgets
    pub(super) fn m3_tick(&mut self, slot: u64) {
        let pslot = slot.saturating_sub(1).max(self.exec_slot);
        if pslot > self.m3.paper.cur_slot { self.m3.paper.clock(pslot); for r in self.m3.paper.take() { self.m3_paper_done(r); } }
        let now_s = arbx::feeds::clock::now_ns() / 1_000_000_000;
        if let Some(old) = self.m3.led.roll(now_s) {
            let mut j = serde_json::to_value(old).unwrap_or_default();
            j["ev"] = "mh3_day".into(); j["net"] = old.net().into(); j["net_sol"] = solf(old.net()).into(); j["failed_fees"] = old.failed_fees().into();
            self.rec(j);
        }
        let hk = now_s / 3600;
        if self.m3.hour.key == 0 { self.m3.hour.key = hk; }
        if self.m3.hour.key != hk {
            self.m3_hour_rec();
            self.m3.hour = Hour { key: hk, ..Default::default() };
            self.m3.ph = PSum::default();
        }
        self.m3_budget_check();
    }
    fn m3_hour_rec(&mut self) {
        let mut j = self.m3.hour.json();
        j["ev"] = "mh3_hour".into(); j["hour_utc"] = self.m3.hour.key.into(); j["mode"] = self.m3.ctl.mode.s().into();
        j["paper"] = self.m3.ph.json();
        j["wallet_run"] = serde_json::to_value(self.m3.led.total).unwrap_or_default(); j["wallet_run_net"] = self.m3.led.total.net().into(); j["open_cost"] = self.m3.led.open_cost().into();
        self.rec(j);
    }

    /// MH3'S BUDGETS (after a fill, a failed copy, a settled position, a key change, every tick): reached -> back to LOG by itself
    pub fn m3_budget_check(&mut self) {
        if !self.m3.ctl.mode.sends() { return; }
        let Some((why, what)) = mh3::budget_hit(&self.m3.ctl.k.bud, self.m3.fills, &self.m3.led, self.m3.sell_failed_max) else { return };
        let facts = serde_json::json!({"fills": self.m3.fills, "wallet_run": self.m3.led.total, "wallet_run_net": self.m3.led.total.net(), "failed_fees_run": self.m3.led.total.failed_fees(),
            "sell_failed_max": self.m3.sell_failed_max, "open_cost": self.m3.led.open_cost(), "open": self.m3_open()});
        let outs = self.m3.ctl.trip(why, what, facts);
        if why == "sell_failed" { self.m3.sell_failed_max = 0; }
        self.emit3(outs);
    }

    fn lead_p50(&self) -> Option<f64> {
        if self.m3.lead.is_empty() { return None; }
        let mut v = self.m3.lead.clone();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        Some(v[v.len() / 2])
    }

    /// the "MH3 status:" line and its mh3_status record ("" until MH3's mode first left off)
    pub fn m3_status(&mut self) -> String {
        if !self.m3.ctl.used { return String::new(); }
        let j = self.m3_status_json();
        let (t, k) = (&self.m3.tot, &self.m3.ctl.k);
        let mut b = t.behind.clone();
        let med = mh2::median(&mut b);
        let landed = t.landed.max(1) as f64;
        let st = &self.m3.st;
        let pt = &self.m3.pt;
        let line = format!("  MH3 status: {}{} | non-agent sells on books {} triggers {} pass {} would-fire {} | fires {} copies {} landed {} fills {} ({:.0}% of fires) | same slot {:.0}% tx behind the dump p50 {} | exits {} | wallet (MH3 run): net {:+.6} SOL (positions {:+.6} over {}, {} wins; failed copies {:.6}, failed sells {:.6}), open cost {:.6} | paper n {} rows {} | expected (probe-weighted) fills {:.1} net {:+.4} CAL {:+.4} SOL{} | lead_ms p50 {} (seen first {}/{}) | budgets: fills {}/{} loss {:.4}/{:.4} fees {:.4}/{:.4} | positions now {}/{} | reserve guard {:.2}: skips {} exits {} | graduated {} unsold {}{}{}{}",
            self.m3.ctl.mode.s().to_uppercase(), if self.m3.ctl.held && !self.m3.ctl.mode.sends() { " (probe/live HELD)" } else { "" }, st.sells_seen, st.triggers, st.pass, st.would,
            st.fires, st.copies, st.landed, st.fills, if st.fires > 0 { st.fills as f64 / st.fires as f64 * 100.0 } else { 0.0 }, t.same_slot as f64 / landed * 100.0, if b.is_empty() { "-".to_string() } else { med.to_string() },
            if st.exits.is_empty() { "{}".to_string() } else { format!("{{{}}}", st.exits.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")) },
            solf(self.m3.led.total.net()), solf(st.positions_net), st.closed, st.wins, solf(-self.m3.led.total.failed_tries), solf(-self.m3.led.total.failed_sells), solf(self.m3.led.open_cost() as i64),
            pt.n, mh3::ROWS[..mh3::ND].iter().enumerate().map(|(i, r)| format!("{}:{:+.4}", r.name, pt.pnl[i])).collect::<Vec<_>>().join(" "),
            pt.exp_f, pt.exp_net, pt.exp_cal, if pt.exp_cal_f > 0.0 { format!(" ({:+.3} mSOL per CAL fill)", pt.exp_cal / pt.exp_cal_f * 1e3) } else { String::new() },
            self.lead_p50().map_or("-".to_string(), |x| format!("{x:.2}")), self.m3.lead_seen, self.m3.lead_n,
            self.m3.fills, k.bud.max_fills, solf((-self.m3.led.total.net()).max(0)), solf(k.bud.loss_cap as i64), solf(self.m3.led.total.failed_fees() as i64), solf(k.bud.fee_cap as i64),
            self.m3_open(), k.max_pos, k.p.reserve_min, st.reserve_skips, st.reserve_exits, st.graduated, st.unsold,
            self.m3.ctl.latch.map(|l| format!(" | BUDGET REACHED: {l}")).unwrap_or_default(),
            if st.skips.is_empty() { String::new() } else { format!(" | not-fired {{{}}}", st.skips.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")) },
            if st.not_sent.is_empty() { String::new() } else { format!(" | NOT SENT {{{}}}", st.not_sent.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")) });
        self.rec(j);
        line
    }

    fn m3_status_json(&self) -> serde_json::Value {
        let st = &self.m3.st;
        let mut j = self.m3.tot.json();
        j["ev"] = "mh3_status".into(); j["kind"] = "mh3".into(); j["loaded_limit"] = self.ll.into(); j["mode"] = self.m3.ctl.mode.s().into(); j["held"] = self.m3.ctl.held.into();
        j["latch"] = self.m3.ctl.latch.into(); j["trips"] = self.m3.ctl.trips.into();
        j["books"] = self.core.books.len().into(); j["sells_seen"] = st.sells_seen.into();
        j["paper"] = self.m3.pt.json(); j["open_paper"] = self.m3.paper.open_n().into();
        j["lead_ms_p50"] = self.lead_p50().into(); j["lead_n"] = self.m3.lead_n.into(); j["lead_seen"] = self.m3.lead_seen.into();
        j["unseen"] = st.unseen.into(); j["dropped"] = st.dropped.into(); j["results"] = serde_json::to_value(&st.results).unwrap_or_default();
        j["per_lane"] = serde_json::Value::Object(st.per_lane.iter().map(|(k, v)| (k.clone(), serde_json::json!({"landed": v[0], "fills": v[1], "failed": v[2], "not_seen": v[3]}))).collect());
        j["skips"] = map_json(&st.skips); j["not_sent"] = map_json(&st.not_sent); j["exits"] = map_json(&st.exits);
        j["reserve_min"] = self.m3.ctl.k.p.reserve_min.into(); j["reserve_skips"] = st.reserve_skips.into(); j["reserve_exits"] = st.reserve_exits.into();
        j["graduated"] = st.graduated.into(); j["unsold"] = st.unsold.into(); j["closed"] = st.closed.into(); j["wins"] = st.wins.into(); j["positions_net"] = st.positions_net.into(); j["rpc_fills"] = st.rpc_fills.into();
        j["open"] = self.m3_open().into(); j["max_pos"] = self.m3.ctl.k.max_pos.into();
        j["open_list"] = self.pos.values().filter(|p| arm_of(p.id) == Arm::Mh3).map(|p| serde_json::json!({"mint": b58(&p.mint), "sol_in": p.pos.sol_in, "fill_slot": p.pos.fill_slot, "exit": p.exit.map(|x| x.why), "bg": p.bg})).collect::<Vec<_>>().into();
        j["wallet_run"] = serde_json::to_value(self.m3.led.total).unwrap_or_default(); j["wallet_run_net"] = self.m3.led.total.net().into(); j["open_cost"] = self.m3.led.open_cost().into();
        j["budgets"] = serde_json::json!({"fills": self.m3.fills, "max_fills": self.m3.ctl.k.bud.max_fills, "loss": (-self.m3.led.total.net()).max(0), "loss_cap": self.m3.ctl.k.bud.loss_cap,
            "failed_fees": self.m3.led.total.failed_fees(), "fee_cap": self.m3.ctl.k.bud.fee_cap, "sell_fail_max": self.m3.ctl.k.bud.sell_fail_max});
        j["send"] = self.m3.ctl.k.send.clone().into(); j["size"] = self.m3.ctl.size_over().unwrap_or(self.m3.ctl.k.p.size).into(); j["mh2_only"] = mh2_only().into();
        j
    }

    /// run_end's MH3 part (None until MH3's mode first left off): the paper windows closed, the open hour, the last records
    pub fn finish3(&mut self) -> Option<serde_json::Value> {
        if !self.m3.ctl.used { return None; }
        let open: Vec<u64> = self.fires.keys().copied().filter(|id| arm_of(*id) == Arm::Mh3).collect();
        for id in open { self.copies_emit(id, true); }
        self.m3.paper.finish();
        for r in self.m3.paper.take() { self.m3_paper_done(r); }
        if self.m3.hour.key == 0 { self.m3.hour.key = arbx::feeds::clock::now_ns() / 3_600_000_000_000; }
        self.m3_hour_rec();
        let mut j = self.m3_status_json();
        j.as_object_mut().map(|o| o.remove("ev"));
        j["keys"] = self.m3.ctl.keys_json(); j["ctl_changes"] = self.m3.ctl.ctl_changes.into(); j["ctl_errors"] = self.m3.ctl.ctl_errors.into(); j["ctl_hist"] = serde_json::to_value(&self.m3.ctl.hist).unwrap_or_default();
        j["held_at_end"] = self.pos.values().filter(|p| arm_of(p.id) == Arm::Mh3).map(|p| serde_json::json!({"mint": b58(&p.mint), "tokens": p.pos.tokens, "sol_in": p.pos.sol_in, "state": p.done})).collect::<Vec<_>>().into();
        Some(j)
    }

    // ---- the position (MH2's machinery with MH3's ledger, stats, keys and records) -----------------------------------------------

    /// an MH3 position opens (the feed's fill, or the sweep's): Mh2::open_pos's MH3 branch
    #[allow(clippy::too_many_arguments)]
    pub(super) fn m3_open_pos(&mut self, id: u64, ci: usize, mint: Pk, tokens: u64, sol_in: u64, slot: u64, idx: Option<u64>, fee: u64, fr: f64, via: &'static str, sig: String) {
        let (trig_slot, deadline, size, min_out, probe, lane, tip, x, cu_price, buys) = match self.fires.get(&id) {
            Some(f) => { let c = &f.copies[ci.min(f.copies.len() - 1)]; (f.slot, f.deadline, f.size, f.min_out, f.probe, c.lane.clone(), c.tip, f.x, c.cu_price, f.buys) }
            None => (slot, slot, sol_in, 0, self.m3.ctl.mode == Mode::Probe, String::new(), 0, None, 0, 0),
        };
        let est = -((sol_in as f64 * (1.0 + fr)) as i64 + fee as i64 + tip as i64 + mh2::ATA_RENT as i64);
        let pos = mh2::Pos { trig_slot, fill_slot: slot, fill_idx: idx.map_or(u32::MAX, |i| i as u32), tokens, sol_in };
        let (same, behind) = match (x, idx) { (Some(x), Some(i)) => mh2::landing((x.0, x.1 as u32), (slot, i as u32)), _ => (x.is_some_and(|x| x.0 == slot), None) };
        self.m3.led.open(id, est, false);
        self.m3.fills += 1; self.m3.st.fills += 1;
        if via == "rpc" { self.m3.st.rpc_fills += 1; }
        for h in [&mut self.m3.hour, &mut self.m3.tot] { h.fills += 1; }
        if self.my_mints.len() > 50_000 { self.my_mints.clear(); }
        if self.my_mints.insert(mint) { mayhem_wallet_watch(mint); }
        if self.m3.mints.len() > 50_000 { self.m3.mints.clear(); }
        self.m3.mints.insert(mint);
        sell_cap_set(mint, Some((self.m3.ctl.k.bud.sell_fail_max, SELL_FAIL_FEE)));
        let fill = serde_json::json!({"ev": "mh3_fill", "id": id, "mint": b58(&mint), "copy": ci, "lane": lane, "cu_price": cu_price, "via": via, "sig": sig, "slot": slot, "idx": idx, "tokens": tokens, "sol_in": sol_in,
            "p_entry": pos.pe() * 1e9, "fee": fee, "tip": tip, "size": size, "min_out": min_out, "dump_slot": trig_slot, "dump_idx": x.map(|x| x.1), "same_slot": same, "tx_behind": behind, "buys_before": buys,
            "mode": if probe { "probe" } else { "live" }, "est_buy_delta": est, "open_now": self.m3_open() + 1});
        if self.q.is_none() { ACCT.open.fetch_add((-est).max(0) as u64, Ordering::SeqCst); acct_bump(); acct_slot(slot); }
        self.pos.insert(mint, LPos { id, mint, pos, deadline, size, lane, buy_sig: sig, fee, tip, est_buy: est, probe, opened: Instant::now(), exit: None, keep_ata: false, left: 0, exit_ref: None, sell_land: None, sells: Vec::new(),
            bg: false, done: None });
        self.rec(fill);
        self.line(format!("  MH3 FILL {} {:.4} SOL{} | {} | slot {slot}{} | MH3 positions {}/{}", b58(&mint), solf(sol_in as i64), if probe { " [probe]" } else { "" },
            self.pos.get(&mint).map_or("", |p| p.lane.as_str()), behind.map(|b| format!(", {b} tx behind the dump")).unwrap_or_else(|| if same { String::new() } else { " (a later slot)".into() }), self.m3_open(), self.m3.ctl.k.max_pos));
        self.budget_check();
    }

    /// the wallet deltas of a finished MH3 position (Mh2::settle's MH3 branch: ACCT already done there)
    pub(super) fn m3_settle(&mut self, mint: Pk, p: LPos, buy: TxD, sells: Vec<(String, TxD)>, close: Option<(String, TxD)>, abandoned: bool) {
        let id = p.id;
        if let Some((d, _, _)) = buy { self.m3.led.buy_exact(id, d); }
        let (mut sell_delta, mut failed_fee, mut failed_n) = (0i64, 0u64, 0u32);
        let mut sj = Vec::new();
        for (s, d) in &sells {
            match d {
                Some((delta, fee, true)) => { self.m3.led.sell(id, *delta); sell_delta += delta; sj.push(serde_json::json!({"sig": s, "delta": delta, "fee": fee, "ok": true})); }
                Some((delta, fee, false)) => { self.m3.led.failed_sell((-*delta).max(0) as u64); failed_fee += (-*delta).max(0) as u64; failed_n += 1; sj.push(serde_json::json!({"sig": s, "delta": delta, "fee": fee, "ok": false})); }
                None => sj.push(serde_json::json!({"sig": s, "delta": null})),
            }
        }
        for h in [&mut self.m3.hour, &mut self.m3.tot] { h.failed_fees += failed_fee; h.positions += 1; }
        self.m3.sell_failed_max = self.m3.sell_failed_max.max(failed_n);
        let close_delta = close.as_ref().and_then(|c| c.1).map_or(0, |d| d.0);
        let (net, exact) = self.m3.led.settle(id, close_delta, abandoned).unwrap_or((0, false));
        let net_all = net - failed_fee as i64;
        self.m3.st.closed += 1; self.m3.st.positions_net += net_all;
        if net_all > 0 { self.m3.st.wins += 1; }
        for h in [&mut self.m3.hour, &mut self.m3.tot] { h.net += net_all; }
        let buy_delta = buy.map_or(p.est_buy, |b| b.0);
        let ex = p.exit;
        self.rec(serde_json::json!({"ev": "mh3_position", "id": id, "mint": b58(&mint), "result": p.done, "mode": if p.probe { "probe" } else { "live" }, "lane": p.lane, "size": p.size, "tokens": p.pos.tokens, "sol_in": p.pos.sol_in,
            "fill_slot": p.pos.fill_slot, "fill_idx": if p.pos.fill_idx == u32::MAX { None } else { Some(p.pos.fill_idx) }, "dump_slot": p.pos.trig_slot,
            "exit": ex.map(|x| x.why), "exit_src": ex.map(|x| x.src), "exit_slot": ex.map(|x| x.slot), "exit_t": ex.map(|x| x.t), "slots_held": ex.map(|x| x.slot as i64 - p.pos.fill_slot as i64),
            "buy_fee": p.fee, "buy_tip": p.tip,
            "sell_land": p.sell_land.map(|s| serde_json::json!({"slot": s.0, "idx": s.1, "sol_out": s.2})), "slots_held_to_sale": p.sell_land.map(|s| s.0 as i64 - p.pos.fill_slot as i64),
            "sell_slots_after_exit": match (p.sell_land, ex) { (Some(s), Some(x)) => Some(s.0 as i64 - x.slot as i64), _ => None },
            "buy_delta": buy_delta, "buy_src": if exact { "rpc" } else { "est" }, "sells": sj, "sell_delta": sell_delta, "failed_sells": failed_n, "failed_sell_fee": failed_fee,
            "close": close.as_ref().map(|c| serde_json::json!({"sig": c.0, "delta": c.1.map(|d| d.0)})), "close_delta": close_delta, "kept_ata": p.keep_ata, "left": p.left,
            "net": net_all, "net_sol": solf(net_all), "held_s": p.opened.elapsed().as_secs_f64(), "background_retry": p.bg, "wallet_run_net": self.m3.led.total.net()}));
        self.line(format!("  MH3 POSITION {} {} | wallet deltas: buy {:+.6} sells {:+.6}{}{} = {:+.6} SOL{} | MH3 run net {:+.6} SOL", b58(&mint), p.done.unwrap_or("?"), solf(buy_delta), solf(sell_delta),
            if close_delta != 0 { format!(" close {:+.6}", solf(close_delta)) } else { String::new() }, if failed_fee > 0 { format!(" failed sells -{:.6}", solf(failed_fee as i64)) } else { String::new() }, solf(net_all),
            if exact { "" } else { " (the buy's delta is an estimate: its transaction was not read)" }, solf(self.m3.led.total.net())));
        if !abandoned && p.keep_ata && close.as_ref().is_none_or(|c| c.1.is_none()) { self.bags.insert(mint); }
        self.budget_check();
    }
}
