// =====================================================================================================================
// dip68 MC1 (a copy of rival MCMC5fP2's dip arm; study ~/sniper-studies/sniper-mcmc1to1-1207, reference data + the exact feature definitions
// ~/sniper-studies/sniper-dip68-build/mc1ref/FEATURES.md, ref_stream.py). PURE (no I/O): the 29 arm features at the end of each slot of a
// young bonding-curve token, the frozen replica scorer (arm_gbm.json: sklearn HistGradientBoosting, 80 trees), the 6-slot windows, the
// gate's PAPER (the decoded MCMC gate at our measured landing, the study's u1_ours / u2_agg) for log mode.
//   the arm      score >= thr at the end of slot t (gate: age 0..3000 slots, 30.5 <= vSOL < 110, not Mayhem) arms slots t+1 ..= t+6; a fire
//                at t <= the window's end extends it to t+6 (a3_eval.score); a fire at end+1 opens a new window at t+2
//   the gate     a try buys only when vSOL fell >= drop (4.5%) since the previous observation (live: a limit try at latest x (1 - drop));
//                tiers: size 0.5 / 0.75 / 1.0 SOL at a vSOL drop >= 4.5% / 8% / 11%
//   the paper    every dump in a window (a sell >= 0.5 SOL, not ours, cutting vSOL >= 4.5% in one trade; the window covers the slot before
//                and the dump's slot; one per mint per 2 slots): our try at 20 landing offsets behind it (MEASURED, landing_ours.json),
//                gate X <= (1 - drop) x the pre-dump vSOL, the tier by the drop there, the later trades of the slot and the next replayed
//                on our curve, the sell last in the next slot; pump fee 1.25% per side; x psome (a try lands in the dump slot at all)
//                dip88: the dump's 4.5% is Params::paper_dump (MC1: 4.5% always; MC3: its lowest mc3_tiers drop)
// The per-trade values are rounded to f32 exactly as the study's compact tape (FEATURES.md 1 / 6); every feature in f64 in its order.
// =====================================================================================================================
use crate::tx::Pk;
use rustc_hash::FxHashMap;

pub const NF: usize = 29;
pub const NAMES: [&str; NF] = ["age", "v_end", "move", "mb", "ms", "bs", "ss", "nt", "crs", "cr_hold", "bigh", "gap", "peak_dd", "nslots", "c_prior", "p_prior", "c_is_p", "host",
    "suffix", "route", "name_len", "led_buyer", "led_seller", "led_creator", "pd_max", "pd_fresh", "n45", "pd_cr", "n_holders"];
pub const MODEL_JSON: &str = include_str!("../testdata/dip68/mc1_arm_gbm.json");
pub const HOSTS_JSON: &str = include_str!("../testdata/dip68/mc1_hosts.json");
pub const LANDING_JSON: &str = include_str!("../testdata/dip68/mc1_landing_ours.json");
/// dip87 MC3: the retrained scorer (study ~/sniper-studies/sniper-mc1retrain-1221, candidate A_trail: 81 trees, the same 29 features in the
/// same order, sha256 bf60f317..); MC1 keeps MODEL_JSON above
pub const MC3_MODEL_JSON: &str = include_str!("../testdata/dip87/mc3_arm_gbm.json");
/// MCMC5fP2 (left out of mb / ms / bs / ss / crs / bigh, as our wallet)
pub const MCMC: &str = "MCMC5fP21WjKE7PUGZ78gBvUc63yRGjwviUk1s8FZEh";
pub const FEE: f64 = 0.0125;
const NEVER: i64 = -1_000_000_000;

// ---------------------------------------------------------------------------------------------------------------- the model
struct Tree { value: Vec<f64>, feat: Vec<u16>, thr: Vec<f64>, mleft: Vec<bool>, left: Vec<u32>, right: Vec<u32>, leaf: Vec<bool>, cat: Vec<bool>, bidx: Vec<u32>, cats: Vec<Vec<i64>> }
pub struct Model { base: f64, trees: Vec<Tree>, known: Vec<i64> }
impl Model {
    pub fn from_json(b: &str) -> Result<Model, String> {
        let j: serde_json::Value = serde_json::from_str(b).map_err(|e| e.to_string())?;
        let names: Vec<&str> = j["feature_names"].as_array().ok_or("feature_names")?.iter().filter_map(|x| x.as_str()).collect();
        if names != NAMES { return Err("feature names differ".into()); }
        let f64s = |v: &serde_json::Value| -> Vec<f64> { v.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()).unwrap_or_default() };
        let u = |v: &serde_json::Value| -> Vec<u64> { v.as_array().map(|a| a.iter().map(|x| x.as_u64().unwrap_or(0)).collect()).unwrap_or_default() };
        let mut trees = Vec::new();
        for t in j["trees"].as_array().ok_or("trees")? {
            let cats = t["cat_left_raw"].as_array().map(|a| a.iter().map(|c| c.as_array().map(|x| x.iter().filter_map(|v| v.as_i64()).collect()).unwrap_or_default()).collect()).unwrap_or_default();
            trees.push(Tree { value: f64s(&t["value"]), feat: u(&t["feature_idx"]).into_iter().map(|x| x as u16).collect(), thr: f64s(&t["num_threshold"]),
                mleft: u(&t["missing_go_to_left"]).into_iter().map(|x| x != 0).collect(), left: u(&t["left"]).into_iter().map(|x| x as u32).collect(),
                right: u(&t["right"]).into_iter().map(|x| x as u32).collect(), leaf: u(&t["is_leaf"]).into_iter().map(|x| x != 0).collect(),
                cat: u(&t["is_categorical"]).into_iter().map(|x| x != 0).collect(), bidx: u(&t["bitset_idx"]).into_iter().map(|x| x as u32).collect(), cats });
        }
        let known = j["host_known_raw"].as_array().ok_or("host_known_raw")?.iter().filter_map(|x| x.as_i64()).collect();
        Ok(Model { base: j["baseline"].as_f64().ok_or("baseline")?, trees, known })
    }
    pub fn embedded() -> Model { Model::from_json(MODEL_JSON).expect("the embedded MC1 model") }
    /// dip87: MC3's embedded model (the retrained candidate)
    pub fn embedded_mc3() -> Model { Model::from_json(MC3_MODEL_JSON).expect("the embedded MC3 model") }
    pub fn n_trees(&self) -> usize { self.trees.len() }
    /// the log-odds (x before or after nan_to_num: NaN -> -1 here)
    pub fn raw(&self, x: &[f64; NF]) -> f64 {
        let mut x2 = *x;
        for v in x2.iter_mut() { if v.is_nan() { *v = -1.0; } }
        let mut r = self.base;
        for t in &self.trees {
            let mut n = 0usize;
            loop {
                if t.leaf[n] { r += t.value[n]; break; }
                let v = x2[t.feat[n] as usize];
                n = if t.cat[n] {
                    let h = v as i64;
                    if t.cats[t.bidx[n] as usize].contains(&h) { t.left[n] } else if self.known.contains(&h) { t.right[n] } else if t.mleft[n] { t.left[n] } else { t.right[n] }
                } else if v <= t.thr[n] { t.left[n] } else { t.right[n] } as usize;
            }
        }
        r
    }
    pub fn predict(&self, x: &[f64; NF]) -> f64 { 1.0 / (1.0 + (-self.raw(x)).exp()) }
}

// ---------------------------------------------------------------------------------------------------------------- the inputs
/// one trade as the study's compact tape holds it (f32 values: amt SOL, tok whole tokens, qr post vSOL SOL, br post vTok whole tokens; ubal the
/// user's net-trade balance BEFORE it, whole tokens), its order key (slot, tx index, event index)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row { pub user: Pk, pub s: u64, pub i: u64, pub j: u32, pub buy: bool, pub amt: f32, pub tok: f32, pub qr: f32, pub br: f32, pub ubal: f32, pub tok_unrounded: f64 }
impl Row {
    /// from a pump TradeEvent's raw integers (ubal filled in by the core in live mode)
    pub fn of_event(user: Pk, s: u64, i: u64, j: u32, buy: bool, sol: u64, tok: u64, vsol: u64, vtok: u64) -> Row {
        Row { user, s, i, j, buy, amt: (sol as f64 / 1e9) as f32, tok: (tok as f64 / 1e6) as f32, qr: (vsol as f64 / 1e9) as f32, br: (vtok as f64 / 1e6) as f32, ubal: f32::NAN,
            tok_unrounded: tok as f64 / 1e6 }
    }
}

/// a launch as the core needs it
#[derive(Clone, Debug, Default)]
pub struct LaunchIn { pub slot: u64, pub creator: Pk, pub user: Pk, pub payer: Pk, pub uri: String, pub name: String, pub route_v2: bool, pub mayhem: bool }

/// the preloaded history: launches per creator / payer before the cutoff, the dumper ledger, the frozen host list
#[derive(Clone, Debug, Default)]
pub struct Hist { pub creator: FxHashMap<Pk, u32>, pub payer: FxHashMap<Pk, u32>, pub ledger: FxHashMap<Pk, u32>, pub hosts: Vec<String>, pub cutoff_slot: u64, pub built_unix: u64 }
impl Hist {
    /// mc1_preload.py's JSON
    pub fn from_json(b: &[u8]) -> Result<Hist, String> {
        let j: serde_json::Value = serde_json::from_slice(b).map_err(|e| e.to_string())?;
        let m = |k: &str| -> Result<FxHashMap<Pk, u32>, String> {
            let o = j[k].as_object().ok_or(format!("\"{k}\" missing"))?;
            let mut out = FxHashMap::with_capacity_and_hasher(o.len(), Default::default());
            for (a, n) in o { if let Some(p) = bs58::decode(a).into_vec().ok().and_then(|v| <[u8; 32]>::try_from(v).ok()) { out.insert(p, n.as_u64().unwrap_or(0) as u32); } }
            Ok(out)
        };
        let hosts: Vec<String> = j["hosts"].as_array().ok_or("\"hosts\" missing")?.iter().filter_map(|x| x.as_str().map(String::from)).collect();
        if hosts.len() != 60 { return Err(format!("hosts: {} (60 wanted)", hosts.len())); }
        Ok(Hist { creator: m("creator_counts")?, payer: m("payer_counts")?, ledger: m("ledger")?, hosts, cutoff_slot: j["cutoff_slot"].as_u64().unwrap_or(0), built_unix: j["built_unix"].as_u64().unwrap_or(0) })
    }
    pub fn frozen_hosts() -> Vec<String> { serde_json::from_str(HOSTS_JSON).expect("the embedded hosts") }
}

/// the host of a uri (FEATURES.md 3b): split('/')[2] when there are >= 2 '/', else the first 12 code points
pub fn host_of(uri: &str) -> String {
    if uri.matches('/').count() >= 2 { uri.split('/').nth(2).unwrap_or("").to_string() } else { uri.chars().take(12).collect() }
}

// ---------------------------------------------------------------------------------------------------------------- the params
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    pub thr: f64, pub win_slots: u64, pub age_max: f64, pub v_lo: f64, pub v_hi: f64,
    /// the gate's vSOL drop and the tiers [(vSOL drop, SOL)], ascending
    pub drop: f64, pub tiers: Vec<(f64, f64)>,
    /// the paper's landing offsets (tx behind the dump) and the share of dumps a try lands in at all
    pub off: Vec<u64>, pub psome: f64,
    /// dip88: the paper's dump definition, the smallest vSOL cut of one sell (MC1: 4.5% always; MC3: its lowest tier's drop)
    pub paper_dump: f64,
}
impl Default for Params {
    fn default() -> Params {
        let l: serde_json::Value = serde_json::from_str(LANDING_JSON).unwrap();
        Params { thr: 0.7, win_slots: 6, age_max: 3000.0, v_lo: 30.5, v_hi: 110.0, drop: 0.045, tiers: vec![(0.045, 0.5), (0.08, 0.75), (0.11, 1.0)],
            off: l["OFF_ours"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap()).collect(), psome: l["psome_ours"].as_f64().unwrap(), paper_dump: 0.045 }
    }
}
impl Params {
    /// the tier at a vSOL drop (the largest whose threshold is reached; the first otherwise)
    pub fn size_at(&self, dr: f64) -> f64 { self.tiers.iter().rev().find(|t| dr >= t.0).or(self.tiers.first()).map_or(0.0, |t| t.1) }
}

// ---------------------------------------------------------------------------------------------------------------- the core
#[derive(Clone, Debug)]
pub struct Window { pub lo: u64, pub hi: u64, pub fires: u32, pub max_score: f64, pub first_fire: u64, pub id: u64 }

/// what the core says
#[derive(Clone, Debug)]
pub enum Out {
    /// a slot row scored (only rows in the gate: `ok`), x = its features
    Row { mint: Pk, slot: u64, score: f64, fire: bool, x: Box<[f64; NF]> },
    /// a window opened / extended (hi moved)
    Arm { mint: Pk, w: Window, x: Box<[f64; NF]>, new: bool },
    /// a window's last slot passed
    End { mint: Pk, w: Window },
    /// a dump inside a window, paper done (the slot after it complete)
    Paper(Box<Paper>),
}
#[derive(Clone, Debug)]
pub struct Paper { pub mint: Pk, pub w: u64, pub s: u64, pub i: u64, pub seller: Pk, pub amt: f64, pub vdrop: f64, pub vpre: f64, pub fills: f64, pub gross: f64, pub size_mean: f64,
    pub cells: Vec<(u64, bool, f64, f64)> }

#[derive(Default)]
struct MintSt {
    skip: bool, launch_slot: u64, creator: Pk, user: Pk, tf: [f64; 7], tf_set: bool, led_cr: Option<f64>,
    s_prev: i64, v_prev_end: f64, cr_hold: f64, peak: f64, nslots: u64,
    bal: FxHashMap<Pk, f64>, lastb: FxHashMap<Pk, i64>, order: Vec<Pk>, cr: Option<Pk>, usum: FxHashMap<Pk, f64>,
    pend: Vec<Row>, last_closed: u64, rows2: Vec<Row>,
    win: Option<Window>, last_kept: Option<u64>, papers: Vec<(u64, u64, u32, u64)>,
}

pub struct Core {
    pub model: Model, pub hist: Hist, pub p: Params,
    host_ix: FxHashMap<String, usize>,
    mints: FxHashMap<Pk, MintSt>,
    creates: Vec<(u64, Pk, LaunchIn)>,
    dirty: Vec<Pk>,
    pub excl: [Pk; 2],
    /// replay: the rows carry the tape's ubal (live: the core sums it)
    pub tape_ubal: bool,
    next_id: u64,
    pub n_rows: u64, pub n_ok: u64, pub n_fires: u64, pub n_windows: u64, pub n_papers: u64,
}

impl Core {
    pub fn new(model: Model, hist: Hist, p: Params, ours: Pk) -> Core {
        let hosts = if hist.hosts.len() == 60 { hist.hosts.clone() } else { Hist::frozen_hosts() };
        let host_ix = hosts.iter().enumerate().map(|(i, h)| (h.clone(), i)).collect();
        Core { model, hist, p, host_ix, mints: FxHashMap::default(), creates: Vec::new(), dirty: Vec::new(), excl: [crate::tx::pk(MCMC), ours], tape_ubal: false, next_id: 0,
            n_rows: 0, n_ok: 0, n_fires: 0, n_windows: 0, n_papers: 0 }
    }
    pub fn mints(&self) -> usize { self.mints.len() }
    pub fn windows_open(&self) -> usize { self.mints.values().filter(|m| m.win.is_some()).count() }
    pub fn window_of(&self, mint: &Pk) -> Option<&Window> { self.mints.get(mint).and_then(|m| m.win.as_ref()) }
    /// the ledger count of a wallet
    pub fn led(&self, w: &Pk) -> u32 { self.hist.ledger.get(w).copied().unwrap_or(0) }

    /// a create on the feed (a successful create tx): the token is followed from now; its token features at the end of its slot
    pub fn create(&mut self, mint: Pk, l: LaunchIn) {
        let st = self.mints.entry(mint).or_default();
        st.skip = l.mayhem;
        st.launch_slot = l.slot; st.creator = l.creator; st.user = l.user;
        st.s_prev = -1; st.v_prev_end = -1.0; st.tf = [f64::NAN; 7];
        self.creates.push((l.slot, mint, l));
    }
    /// replay: a mint whose first create attempt failed (the study's tape: token features NaN, not counted)
    pub fn untf(&mut self, mint: &Pk) { if let Some(c) = self.creates.iter_mut().find(|c| c.1 == *mint) { c.2.slot = u64::MAX; } }
    /// the token features of the creates of slots < `slot` (sorted by mint b58 within a slot), counts incremented
    fn take_creates(&mut self, slot: u64) {
        if self.creates.iter().all(|c| c.0 >= slot) { return; }
        let mut due: Vec<(u64, String, Pk, LaunchIn)> = Vec::new();
        let mut keep = Vec::new();
        for c in self.creates.drain(..) { if c.0 < slot { due.push((c.0, bs58::encode(c.1).into_string(), c.1, c.2)); } else { keep.push(c); } }
        self.creates = keep;
        due.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        for (_, s58, mint, l) in due {
            if l.slot == u64::MAX { continue; }
            let cp = self.hist.creator.get(&l.creator).copied().unwrap_or(0);
            let pp = self.hist.payer.get(&l.payer).copied().unwrap_or(0);
            let hx = self.host_ix.get(&host_of(&l.uri)).copied().unwrap_or(60);
            let tf = [cp as f64, pp as f64, (l.creator == l.payer) as u8 as f64, hx as f64, s58.ends_with("pump") as u8 as f64, l.route_v2 as u8 as f64, l.name.chars().count() as f64];
            *self.hist.creator.entry(l.creator).or_default() += 1;
            *self.hist.payer.entry(l.payer).or_default() += 1;
            if let Some(m) = self.mints.get_mut(&mint) { m.tf = tf; m.tf_set = true; }
        }
    }

    /// the study's "fake" filter, live: the token is dropped from now (a buy above 20 SOL while the curve was under 35 vSOL)
    pub fn drop_mint(&mut self, mint: &Pk) { if let Some(st) = self.mints.get_mut(mint) { st.skip = true; st.pend.clear(); st.win = None; } }
    /// one trade of a followed mint (any order inside a slot; the slot is closed by `clock`)
    pub fn trade(&mut self, mint: &Pk, r: Row) {
        let Some(st) = self.mints.get_mut(mint) else { return };
        if st.skip { return; }
        if st.pend.is_empty() { self.dirty.push(*mint); }
        st.pend.push(r);
    }

    /// THE CLOCK: the executed feed entered `slot`: every mint's open slot < `slot` is complete -> its row, the score, the window; papers due
    pub fn clock(&mut self, slot: u64, out: &mut Vec<Out>) {
        self.take_creates(slot);
        let dirty = std::mem::take(&mut self.dirty);
        let mut keep = Vec::new();
        for m in dirty {
            let due = self.mints.get(&m).is_some_and(|st| st.pend.iter().any(|r| r.s < slot));
            if !due { if self.mints.get(&m).is_some_and(|st| !st.pend.is_empty()) { keep.push(m); } continue; }
            self.close_mint(&m, slot, out);
            if self.mints.get(&m).is_some_and(|st| !st.pend.is_empty()) { keep.push(m); }
        }
        self.dirty = keep;
        // windows past their last slot; papers whose next slot is complete
        let mut ends = Vec::new();
        let mut paps: Vec<(Pk, (u64, u64, u32), u64)> = Vec::new();
        for (m, st) in self.mints.iter_mut() {
            if let Some(w) = &st.win { if w.hi < slot { ends.push((*m, w.clone())); st.win = None; } }
            st.papers.retain(|p| if p.0 + 1 < slot { paps.push((*m, (p.0, p.1, p.2), p.3)); false } else { true });
        }
        for (m, w) in ends { out.push(Out::End { mint: m, w }); }
        for (m, key, wid) in paps { if let Some(p) = self.paper(&m, key, wid) { self.n_papers += 1; out.push(Out::Paper(Box::new(p))); } }
        // memory: tokens past the gate's age and idle leave
        if slot % 64 == 0 {
            let amax = self.p.age_max as u64 + 64;
            self.mints.retain(|_, st| st.win.is_some() || !st.pend.is_empty() || !st.papers.is_empty() || st.launch_slot + amax >= slot);
        }
    }

    fn close_mint(&mut self, m: &Pk, slot: u64, out: &mut Vec<Out>) {
        let excl = self.excl;
        let Some(st) = self.mints.get_mut(m) else { return };
        let mut rows: Vec<Row> = Vec::new();
        st.pend.retain(|r| if r.s < slot { rows.push(*r); false } else { true });
        rows.sort_by(|a, b| a.s.cmp(&b.s).then(a.i.cmp(&b.i)).then(a.j.cmp(&b.j)));
        // the slots in order (normally one)
        let mut k = 0usize;
        while k < rows.len() {
            let s0 = rows[k].s;
            let mut e = k;
            while e < rows.len() && rows[e].s == s0 { e += 1; }
            let sl = &mut rows[k..e];
            // live: the user's net-trade balance before each trade (f64 sum of the unrounded amounts, stored as f32)
            if !self.tape_ubal {
                for r in sl.iter_mut() {
                    let b = st.usum.entry(r.user).or_insert(0.0);
                    r.ubal = *b as f32;
                    *b += if r.buy { r.tok_unrounded } else { -r.tok_unrounded };
                }
            }
            let sl: Vec<Row> = sl.to_vec();
            let row = Self::slot_row(st, &sl, &excl, &self.hist);
            st.last_closed = s0;
            // the paper's rows (this slot and the one before)
            st.rows2.retain(|r| r.s + 3 >= s0);
            st.rows2.extend_from_slice(&sl);
            k = e;
            if let Some((x, ok)) = row {
                self.n_rows += 1;
                // dumps in this slot inside a window covering the slot before (the paper), decided before this slot's fire
                for (ri, r) in sl.iter().enumerate() {
                    if r.buy || (r.amt as f64) < 0.5 || excl[1] == r.user { continue; }
                    let (tok, br, qr) = (r.tok as f64, r.br as f64, r.qr as f64);
                    let ypre = br - tok;
                    if ypre <= 1.0 || qr >= 110.0 { continue; }
                    let vdrop = 1.0 - ypre / br;
                    if vdrop < self.p.paper_dump { continue; }
                    let Some(w) = &st.win else { continue };
                    if !(w.lo < s0 && s0 <= w.hi) { continue; }
                    if st.last_kept.is_some_and(|ls| s0 <= ls + 1) { continue; }
                    st.last_kept = Some(s0);
                    let _ = ri;
                    st.papers.push((s0, r.i, r.j, w.id));
                }
                if !ok { continue; }
                self.n_ok += 1;
                let score = self.model.predict(&x);
                let fire = score >= self.p.thr;
                out.push(Out::Row { mint: *m, slot: s0, score, fire, x: Box::new(x) });
                if !fire { continue; }
                self.n_fires += 1;
                let ws = self.p.win_slots;
                match st.win.as_mut() {
                    Some(w) if s0 <= w.hi => {
                        let hi = w.hi.max(s0 + ws);
                        let moved = hi != w.hi;
                        w.hi = hi; w.fires += 1; w.max_score = w.max_score.max(score);
                        if moved { out.push(Out::Arm { mint: *m, w: w.clone(), x: Box::new(x), new: false }); }
                    }
                    _ => {
                        if let Some(w) = st.win.take() { out.push(Out::End { mint: *m, w }); }
                        self.next_id += 1; self.n_windows += 1;
                        let w = Window { lo: s0 + 1, hi: s0 + ws, fires: 1, max_score: score, first_fire: s0, id: self.next_id };
                        st.win = Some(w.clone());
                        out.push(Out::Arm { mint: *m, w, x: Box::new(x), new: true });
                    }
                }
            }
        }
    }

    /// one slot row's features (None: a mint not scored at all), FEATURES.md 3
    fn slot_row(st: &mut MintSt, rows: &[Row], excl: &[Pk; 2], hist: &Hist) -> Option<([f64; NF], bool)> {
        let s0 = rows[0].s as i64;
        let age_of = |s: u64| -> f64 { ((s as i64 - st.launch_slot as i64) as f32) as f64 };
        let r0 = &rows[0];
        let (q0, b0, t0) = (r0.qr as f64, r0.br as f64, r0.tok as f64);
        let yp = if r0.buy { b0 + t0 } else { b0 - t0 };
        let v_start = if yp > 1.0 { q0 * b0 / yp } else { q0 };
        let (mut mb, mut ms, mut bs, mut ss, mut crs, mut bigh) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
        let (mut lb, mut ls) = (0.0f64, 0.0f64);
        let mut nt = 0u64;
        for r in rows {
            let u = r.user;
            let iscr = u == st.creator || u == st.user;
            let post = r.ubal as f64 + if r.buy { r.tok as f64 } else { -(r.tok as f64) };
            let amt = r.amt as f64;
            if u != excl[0] && u != excl[1] {
                if r.buy { bs += amt; if amt > mb { mb = amt; } if post / 1e7 > bigh { bigh = post / 1e7; } }
                else { ss += amt; if amt > ms { ms = amt; } if iscr { crs += amt; } }
            }
            if iscr { st.cr_hold = post / 1e7; }
            let l = hist.ledger.get(&u).copied().unwrap_or(0) as f64;
            if r.buy { if l > lb { lb = l; } } else if l > ls { ls = l; }
            if st.bal.get(&u).copied().unwrap_or(0.0) == 0.0 && st.lastb.get(&u).copied().unwrap_or(NEVER) == NEVER { st.order.push(u); }
            let b = st.bal.entry(u).or_insert(0.0);
            if r.buy { *b += r.tok as f64; st.lastb.insert(u, r.s as i64); } else { *b -= r.tok as f64; }
            if iscr { st.cr = Some(u); if st.led_cr.is_none() { st.led_cr = Some(hist.ledger.get(&u).copied().unwrap_or(0) as f64); } }
            nt += 1;
        }
        let last = rows.last().unwrap();
        let v_end = last.qr as f64;
        let y = last.br as f64;
        let age = age_of(last.s);
        let vp = if st.s_prev >= s0 - 3 { st.v_prev_end } else { v_start };
        let gap = if st.s_prev >= 0 { s0 - st.s_prev } else { 9999 };
        if v_end > st.peak { st.peak = v_end; }
        st.nslots += 1;
        let (mut mx, mut mf, mut c45) = (0.0f64, 0.0f64, 0u64);
        for u in &st.order {
            let b = st.bal.get(u).copied().unwrap_or(0.0);
            if b <= 1.0 { continue; }
            let pd = b / (y + b);
            if pd > mx { mx = pd; }
            if s0 - st.lastb.get(u).copied().unwrap_or(NEVER) <= 20 && pd > mf { mf = pd; }
            if pd >= 0.045 { c45 += 1; }
        }
        let pdcr = match st.cr { Some(c) => { let b = st.bal.get(&c).copied().unwrap_or(0.0); if b > 1.0 { b / (y + b) } else { 0.0 } } None => 0.0 };
        let led_cr = st.led_cr.unwrap_or_else(|| hist.ledger.get(&st.creator).copied().unwrap_or(0) as f64);
        let tf = if st.tf_set { st.tf } else { [f64::NAN; 7] };
        let x = [age, v_end, v_end / vp - 1.0, mb, ms, bs, ss, nt as f64, crs, st.cr_hold, bigh, gap.min(999) as f64, 1.0 - v_end / st.peak, st.nslots as f64,
            tf[0], tf[1], tf[2], tf[3], tf[4], tf[5], tf[6], lb, ls, led_cr, mx, mf, c45 as f64, pdcr, st.order.len() as f64];
        st.v_prev_end = v_end; st.s_prev = s0;
        let ok = (0.0..=3000.0).contains(&age) && v_end >= 30.5 && v_end < 110.0;
        Some((x, ok))
    }

    /// THE PAPER of one dump (u1_ours): our try at the 20 offsets, the gate, the tier, the next slot replayed, the sell last in it
    fn paper(&self, m: &Pk, key: (u64, u64, u32), wid: u64) -> Option<Paper> {
        let st = self.mints.get(m)?;
        let s = key.0;
        let rows: Vec<&Row> = st.rows2.iter().filter(|r| r.s >= s && r.s <= s + 1).collect();
        let kk = rows.iter().position(|r| r.s == key.0 && r.i == key.1 && r.j == key.2)?;
        let t = rows[kk];
        let (tok, br, qr) = (t.tok as f64, t.br as f64, t.qr as f64);
        let ypre = br - tok;
        let vpre = qr * br / ypre;
        let (mut fills, mut gross, mut szs) = (0.0, 0.0, 0.0);
        let mut cells = Vec::new();
        for &off in &self.p.off {
            let pos = t.i + off;
            let mut a = kk;
            let mut j = kk + 1;
            while j < rows.len() && rows[j].s == s && rows[j].i < pos { a = j; j += 1; }
            let (x0, y0) = (rows[a].qr as f64, rows[a].br as f64);
            let dr = 1.0 - x0 / vpre;
            let gate = x0 <= (1.0 - self.p.drop) * vpre;
            let sz = self.p.size_at(dr);
            let dx = sz / (1.0 + FEE);
            let q = y0 * dx / (x0 + dx);
            let (mut x, mut y) = (x0 + dx, y0 - q);
            for r in &rows[j..] {
                if r.buy { let d = r.amt as f64; y -= y * d / (x + d); x += d; } else { let tk = r.tok as f64; let o = x * tk / (y + tk); x -= o; y += tk; }
            }
            let pnl = x * q / (y + q) * (1.0 - FEE) - sz;
            if gate { fills += 1.0; gross += pnl; szs += sz; }
            cells.push((off, gate, sz, pnl));
        }
        let n = self.p.off.len() as f64;
        Some(Paper { mint: *m, w: wid, s, i: t.i, seller: t.user, amt: t.amt as f64, vdrop: 1.0 - ypre / br, vpre, fills: fills / n * self.p.psome, gross: gross / n * self.p.psome,
            size_mean: if fills > 0.0 { szs / fills } else { 0.0 }, cells })
    }
}

#[cfg(test)]
#[path = "mc1_tests.rs"]
mod mc1_tests;
