// =====================================================================================================================
// dip62l (owner 11-30; study ~/sniper-studies/sniper-bundlerug1130 FINDINGS.md §2-3A): THE TOOLMARK FILTER "toolmark".
// One operator spreads a launch's supply over many wallets with a bundling tool, then moves every bag into one wallet and dumps it in
// a single slot (r116 HxV65vnh -0.421 SOL: 22 wallets, 46% of supply). No holder balance shows it before the dump; the TOOL does: its
// buys carry a fixed transaction mark. Two marks, both read from the executed feed's own transactions (no RPC):
//   W100k  >= 3 distinct wallets bought the token with a single-signer tx at CU price exactly 100,000, no tip transfer, CU limit
//          156,000..164,000 (the tool randomises the limit, so the fee is never identical)
//   P755   the create is followed at consecutive block indices by >= 2 buys of other wallets (a create-slot bundle chain that starts
//          in the create tx itself: the dev's own buy at the create's index) whose most common (CU price, CU limit) is
//          (5,000,000, 150,000) or (100,000, 120,000)
//   --presend-live-toolmark log          the filter runs in LOG ("off" / absent = off = dip62k; "live" at the start is REFUSED: it
//                                        goes live by the hot key only)
//   hot key "toolmark": off | log | live (the ledger control file; absent = log). A "live" in the file at the run's FIRST read is HELD
//                                        at log (said once) until the key reads something else: write "log", then "live".
// log:  a marked token is recorded once (presend_live_toolmark {mint, tool, n, slot, age}); every arm that live WOULD refuse is counted
//       per kind ("would"); a fill on a marked token carries "toolmark" {tool, n}. Nothing is skipped.
// live: no new window arms on a marked token, for every arm kind (T2 / wide: skip "toolmark"; re-arm: "rearm_toolmark"; PD7 and its
//       variants, BT, WF1: not armed live "toolmark"), and a window already armed when the mark appears ends "toolmark". An open
//       position exits as usual.
// The marks are transaction settings: a transaction the feed delivers without its instructions cannot be judged (counted "no_cu"; the
// status part shows the share, so a feed without them is visible). Our own wallet is never counted.
// OFF (no flag) = every record, line, try and filter-state hash is dip62k's.
// =====================================================================================================================
use super::*;
use super::ps52_predl7::Mode;
use super::ps55_mh1::Kv;

pub const KEY: &str = "toolmark";
pub const FLAG: &str = "--presend-live-toolmark";
pub const W_CUP: u64 = 100_000;
pub const W_CUL: (u32, u32) = (156_000, 164_000);
pub const W_N: usize = 3;
pub const P_KEYS: [(u64, u32); 2] = [(5_000_000, 150_000), (100_000, 120_000)];
pub const P_MIN: usize = 2;
/// an unmarked token's state is dropped this many slots after it was first seen; a marked one is kept this long
pub const TRACK_SLOTS: u64 = 3_000;
pub const KEEP_SLOTS: u64 = 40_000;
/// the arm kinds' counters: t2, rearm, predl7 (and its variants), bt, wf1
pub const KINDS: [&str; 5] = ["t2", "rearm", "predl7", "bt", "wf1"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool { W100k, P755 }
impl Tool { pub fn s(self) -> &'static str { match self { Tool::W100k => "w100k", Tool::P755 => "p755" } } }

/// the start flag: Ok(on)
pub fn flag_parse(argv: &[String]) -> Result<bool> {
    let has = argv.iter().skip(1).any(|x| x == FLAG);
    let arg = argv.iter().position(|x| x == FLAG).and_then(|i| argv.get(i + 1)).cloned();
    if !has { return Ok(false); }
    match arg.as_deref() {
        None => bail!("{FLAG} needs a value"),
        Some(v) if v.starts_with("--") => bail!("{FLAG} needs a value"),
        Some("off") => Ok(false),
        Some("log") => Ok(true),
        Some("live") => bail!("{FLAG} live: refused (the filter starts at log; it goes live by the hot key \"{KEY}\" only)"),
        Some(x) => bail!("{FLAG} {x}: off | log"),
    }
}

/// the control file's key (pure). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8]) -> std::result::Result<(Kv<Mode>, Option<String>), String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    Ok(match o.get(KEY).filter(|x| !x.is_null()) {
        None => (Kv::Absent, None),
        Some(x) => match x.as_str().and_then(Mode::parse) { Some(m) => (Kv::Val(m), None), None => (Kv::Bad, Some(format!("\"{KEY}\": {x} (off | log | live)"))) },
    })
}

/// a transaction's own tip: a top-level System transfer to a known tip account (pure)
pub fn has_tip(tx: &arbx::tx::Tx) -> bool {
    const SYS: Pk = [0u8; 32];
    let tips = arbx::classify::tip_map();
    // an account index past the static keys: the feed's resolved lookups (writable, then readonly), when it gave them
    let key = |i: usize| tx.keys.get(i).or_else(|| tx.loaded.as_ref().and_then(|(w, r)| { let j = i.checked_sub(tx.keys.len())?; w.get(j).or_else(|| r.get(j.checked_sub(w.len())?)) }));
    tx.ixs.iter().any(|ix| key(ix.program as usize) == Some(&SYS) && ix.data.len() >= 12 && ix.data[..4] == [2, 0, 0, 0]
        && ix.accounts.get(1).and_then(|a| key(*a as usize)).is_some_and(|to| tips.get(to).is_some()))
}

/// what the mark needs of a buy's transaction: (CU price, CU limit) when both are set, the signers, a tip
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TxMark { pub cu: Option<(u64, u32)>, pub nsig: u8, pub tip: bool }
impl TxMark {
    pub fn of(tx: &arbx::tx::Tx) -> TxMark {
        let cu = if tx.v1 { None } else { match (tx.cu_price_micro, tx.cu_limit) { (Some(p), Some(l)) => Some((p, l)), _ => None } };
        TxMark { cu, nsig: tx.num_signers, tip: has_tip(tx) }
    }
    /// the W100k buy template
    pub fn w100k(&self) -> bool { self.nsig == 1 && !self.tip && self.cu.is_some_and(|(p, l)| p == W_CUP && (W_CUL.0..=W_CUL.1).contains(&l)) }
}

struct MintSt {
    first: u64,
    /// the create: (slot, block index, the create's signer = the dev buy's wallet); the bundle chain: its last index, still open, the other wallets' buys' (price, limit)
    create: Option<(u64, u64, Pk)>, chain_last: Option<u64>, chain_open: bool, members: Vec<(u64, u32)>,
    /// distinct wallets with a W100k buy
    tw: Vec<Pk>,
    flag: Option<(Tool, usize, u64)>,
}

/// THE MARKS' STATE (pure: unit-tested)
#[derive(Default)]
pub struct Core {
    m: FxHashMap<Pk, MintSt>,
    q: VecDeque<(u64, Pk)>,
    /// tokens marked per tool [w100k, p755]; buys seen / without CU settings
    pub n_flag: [u64; 2], pub buys: u64, pub no_cu: u64,
}
impl Core {
    fn st(&mut self, mint: Pk, slot: u64) -> &mut MintSt {
        if !self.m.contains_key(&mint) { self.q.push_back((slot, mint)); }
        self.m.entry(mint).or_insert(MintSt { first: slot, create: None, chain_last: None, chain_open: false, members: Vec::new(), tw: Vec::new(), flag: None })
    }
    pub fn create(&mut self, mint: Pk, slot: u64, idx: u64, creator: Pk) {
        let s = self.st(mint, slot);
        if s.create.is_none() { s.create = Some((slot, idx, creator)); s.chain_open = true; }
    }
    fn p755_close(s: &mut MintSt, slot: u64) -> Option<Tool> {
        if !s.chain_open { return None; }
        s.chain_open = false;
        if s.flag.is_some() || s.members.len() < P_MIN { return None; }
        let mut c: FxHashMap<(u64, u32), usize> = FxHashMap::default();
        for k in &s.members { *c.entry(*k).or_default() += 1; }
        // the most common template (a tie: the one seen first, as the study's counter)
        let top = s.members.iter().max_by_key(|k| (c[*k], std::cmp::Reverse(s.members.iter().position(|x| x == *k)))).copied()?;
        if !P_KEYS.contains(&top) { return None; }
        s.flag = Some((Tool::P755, s.members.len(), slot));
        Some(Tool::P755)
    }
    /// ONE TRADE of `mint` (never ours). -> the tool whose mark this trade completes (the token's first mark only)
    #[allow(clippy::too_many_arguments)]
    pub fn trade(&mut self, mint: Pk, slot: u64, idx: u64, user: Pk, buy: bool, m: TxMark) -> Option<Tool> {
        if buy { self.buys += 1; if m.cu.is_none() { self.no_cu += 1; } }
        let s = self.st(mint, slot);
        let mut out = None;
        // P755: the create-slot bundle chain
        if s.chain_open {
            let Some((s0, i0, cr)) = s.create else { unreachable!("open without a create") };
            let next = match s.chain_last { None => idx == i0, Some(l) => idx == l || idx == l + 1 };
            if slot == s0 && buy && next {
                s.chain_last = Some(idx);
                if user != cr { s.members.push(m.cu.unwrap_or((0, 0))); }
            } else { out = Core::p755_close(s, slot); }
        }
        // W100k: distinct template wallets
        if buy && m.w100k() && !s.tw.contains(&user) && s.tw.len() < 64 {
            s.tw.push(user);
            if s.flag.is_none() && s.tw.len() >= W_N { s.flag = Some((Tool::W100k, s.tw.len(), slot)); out = Some(Tool::W100k); }
        }
        if let Some(t) = out { self.n_flag[if t == Tool::W100k { 0 } else { 1 }] += 1; }
        out
    }
    /// the token's mark now (`slot`: the feed's clock; a chain still open after its create slot is closed here)
    pub fn check(&mut self, mint: &Pk, slot: u64) -> Option<(Tool, usize)> {
        let s = self.m.get_mut(mint)?;
        if s.chain_open && s.create.is_some_and(|c| slot > c.0) {
            if Core::p755_close(s, slot).is_some() { self.n_flag[1] += 1; }
        }
        let s = self.m.get(mint)?;
        s.flag.map(|(t, _, _)| (t, if t == Tool::W100k { s.tw.len() } else { s.members.len() }))
    }
    /// tokens whose bundle chain closed by the clock alone (no later trade): their marks now. -> the newly marked
    pub fn sweep(&mut self, slot: u64) -> Vec<(Pk, Tool)> {
        let mut out = Vec::new();
        for (k, s) in self.m.iter_mut() {
            if s.chain_open && s.create.is_some_and(|c| slot > c.0) && Core::p755_close(s, slot).is_some() { out.push((*k, Tool::P755)); }
        }
        self.n_flag[1] += out.len() as u64;
        // old state out: an unmarked token after TRACK_SLOTS, a marked one after KEEP_SLOTS
        while let Some(&(first, k)) = self.q.front() {
            if slot < first + TRACK_SLOTS { break; }
            self.q.pop_front();
            match self.m.get(&k) {
                Some(s) if s.flag.is_some() && slot < s.first + KEEP_SLOTS => self.q.push_back((s.first + KEEP_SLOTS - TRACK_SLOTS, k)),
                Some(_) => { self.m.remove(&k); }
                None => {}
            }
        }
        out
    }
    pub fn mints(&self) -> usize { self.m.len() }
    pub fn age_of(&self, mint: &Pk, slot: u64) -> Option<u64> { self.m.get(mint).map(|s| slot.saturating_sub(s.create.map_or(s.first, |c| c.0))) }
}

/// the filter's state
pub struct Tm62 {
    pub on: bool,
    pub mode: Mode,
    pub held: bool,
    first_done: bool,
    pub core: Core,
    swept: u64,
    /// per arm kind (KINDS): arms refused live / counted in log; windows ended by a new mark; fills on a marked token
    pub skipped: [u64; 5], pub would: [u64; 5], pub disarmed: u64, pub fills: u64,
    pub ctl_changes: u64, pub ctl_errors: u64,
}
impl Tm62 {
    pub fn new(on: bool) -> Tm62 {
        Tm62 { on, mode: if on { Mode::Log } else { Mode::Off }, held: false, first_done: false, core: Core::default(), swept: 0, skipped: [0; 5], would: [0; 5], disarmed: 0, fills: 0, ctl_changes: 0, ctl_errors: 0 }
    }
    pub fn active(&self) -> bool { self.on && self.mode != Mode::Off }
}
fn kind_ix(kind: &str) -> usize { KINDS.iter().position(|k| *k == kind).unwrap_or(0) }

impl PsLive {
    /// the start: the flag's line (nothing without the flag)
    pub(super) fn tm62_start(&mut self) {
        if !self.tm62.on { return; }
        self.line(format!("DIP62L TOOLMARK FILTER: LOG at the start (hot key \"{KEY}\": off | log | live) | a token is MARKED when >= {W_N} wallets bought it with the W100k template (1 signer, CU price {W_CUP}, no tip, CU limit {}..{}) or its create-slot bundle (>= {P_MIN} chain buys) uses the P755 template (CU price / limit 5000000 / 150000 or 100000 / 120000) | log: marked tokens and would-skips recorded, nothing skipped | live: no arm of any kind on a marked token, an armed window ends \"toolmark\"",
            W_CUL.0, W_CUL.1));
    }

    /// ONE EXECUTED TX (on_exec): the creates and the trades' transaction marks (nothing with the filter off)
    pub(super) fn tm62_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo) {
        if !self.tm62.active() || !x.ok { return; }
        for c in &x.creates { self.tm62.core.create(c.mint, a.slot, x.index, c.user); }
        if !x.trades.is_empty() {
            let m = TxMark::of(&a.tx);
            let user = self.user;
            let mut hits: Vec<(Pk, Tool)> = Vec::new();
            for e in x.trades.iter().filter(|e| e.tok != 0 && e.user != user) {
                if let Some(t) = self.tm62.core.trade(e.mint, a.slot, x.index, e.user, e.buy, m) { hits.push((e.mint, t)); }
            }
            for (mint, t) in hits { self.tm62_marked(mint, t, a.slot); }
        }
        // the chains the clock alone closes, the old state (every 32 slots)
        if a.slot >= self.tm62.swept + 32 {
            self.tm62.swept = a.slot;
            for (mint, t) in self.tm62.core.sweep(a.slot) { self.tm62_marked(mint, t, a.slot); }
        }
    }

    /// a token got its mark: the record and line; live: its armed window ends
    fn tm62_marked(&mut self, mint: Pk, tool: Tool, slot: u64) {
        let (n, age) = (self.tm62.core.check(&mint, slot).map_or(0, |x| x.1), self.tm62.core.age_of(&mint, slot));
        let mode = self.tm62.mode;
        let armed = self.armed.get(&mint).copied();
        self.rec(serde_json::json!({"ev": "presend_live_toolmark", "mint": b58(&mint), "tool": tool.s(), "n": n, "slot": slot, "age": age, "mode": mode.s(), "armed": armed, "t": arbx::feeds::clock::now_ns()}));
        if let Some(id) = armed {
            self.line(format!("  PRESEND LIVE TOOLMARK ({}) {} marked {} ({n} wallets, age {}) with window w{id} armed -> {}", mode.s(), b58(&mint), tool.s(), age.unwrap_or(0),
                if mode == Mode::Live { "the window ends" } else { "would end the window (log)" }));
            if mode == Mode::Live { self.tm62.disarmed += 1; self.disarm(id, "toolmark"); }
        }
    }

    /// AN ARM of `kind` on `mint` is about to be made: true = refused (live). Log: counted, never refused
    pub(super) fn tm62_block(&mut self, mint: &Pk, kind: &'static str) -> bool {
        if !self.tm62.active() { return false; }
        let slot = self.sh.cur_slot();
        let Some((tool, n)) = self.tm62.core.check(mint, slot) else { return false };
        let i = kind_ix(kind);
        if self.tm62.mode == Mode::Live { self.tm62.skipped[i] += 1; return true; }
        self.tm62.would[i] += 1;
        self.rec(serde_json::json!({"ev": "presend_live_toolmark_would", "mint": b58(mint), "kind": kind, "tool": tool.s(), "n": n, "slot": slot, "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  PRESEND LIVE TOOLMARK WOULD SKIP (log) {} {kind}: marked {} ({n} wallets)", b58(mint), tool.s()));
        false
    }

    /// a fill's record: the token's mark (None: not marked / the filter off)
    pub(super) fn tm62_fill(&mut self, mint: &Pk) -> Option<serde_json::Value> {
        if !self.tm62.active() { return None; }
        let slot = self.sh.cur_slot();
        let (tool, n) = self.tm62.core.check(mint, slot)?;
        self.tm62.fills += 1;
        Some(serde_json::json!({"tool": tool.s(), "n": n, "mode": self.tm62.mode.s()}))
    }

    /// the control file's key (its own reader; every ~10 s on the file's mtime; nothing without the flag)
    pub(super) fn tm62_ctl_apply(&mut self, got: std::result::Result<(Kv<Mode>, Option<String>), String>, path: &str) {
        if !self.tm62.on { return; }
        let first = !self.tm62.first_done;
        self.tm62.first_done = true;
        let Ok((kv, err)) = got else { return };
        let now = arbx::feeds::clock::now_ns();
        let was = self.tm62.mode;
        let mut want = match kv {
            Kv::Absent => Mode::Log,
            Kv::Val(m) => m,
            Kv::Bad => {
                self.tm62.ctl_errors += 1;
                let e = err.unwrap_or_default();
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY, "err": e, "kept": was.s(), "path": path, "dip62l": true, "t": now}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip62l: \"{KEY}\" REFUSED ({e}): stays {}", was.s()));
                return;
            }
        };
        if kv == Kv::Val(Mode::Live) {
            if first {
                self.tm62.held = true;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY, "err": "held", "kept": "log", "path": path, "dip62l": true, "t": now}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip62l: \"{KEY}\": \"live\" HELD at log: it was in the control file when the run started (write \"log\", then \"live\")"));
            }
            if self.tm62.held { want = Mode::Log; }
        } else { self.tm62.held = false; }
        if want == was { return; }
        self.tm62.mode = want; self.tm62.ctl_changes += 1;
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62l": {KEY: want.s()}, "was": {"dip62l": {KEY: was.s()}}, "path": path, "t": now}));
        self.line(format!("  PRESEND LIVE LEDGER MODES dip62l: {KEY} {} -> {} ({path}){}", was.s(), want.s(),
            match want { Mode::Live => " | LIVE: no arm of any kind on a marked token; an armed window ends when its token is marked", Mode::Log => " | LOG: marks and would-skips recorded, nothing skipped", Mode::Off => " | OFF: nothing tracked" }));
    }
    pub(super) fn tm62_ctl_check(&mut self, force: bool) {
        if !self.tm62.on { return; }
        let Some((path, mt0, at)) = self.tm62_ctl.clone() else { return };
        if !force && at.elapsed() < Duration::from_secs(10) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.tm62_ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.tm62_ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
        self.tm62_ctl_apply(got, &path);
    }

    /// the filter state's part (None without the flag)
    pub(super) fn tm62_fs(&self) -> Option<serde_json::Value> { self.tm62.on.then(|| self.tm62.mode.s().into()) }
    /// the 60 s status line's part ("" without the flag)
    pub(super) fn tm62_status(&self) -> String {
        if !self.tm62.on { return String::new(); }
        let t = &self.tm62;
        let per = |v: &[u64; 5]| KINDS.iter().zip(v).filter(|(_, n)| **n > 0).map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ");
        format!(" | DIP62L TOOLMARK {}{}: tokens tracked {} marked w100k {} p755 {} | buys seen {} (without CU settings {}) | refused {{{}}} would {{{}}} | windows ended {} | fills on marked {}{}", t.mode.s().to_uppercase(),
            if t.held { " (live HELD)" } else { "" }, t.core.mints(), t.core.n_flag[0], t.core.n_flag[1], t.core.buys, t.core.no_cu, per(&t.skipped), per(&t.would), t.disarmed, t.fills,
            if t.ctl_errors > 0 { format!(" (control errors {})", t.ctl_errors) } else { String::new() })
    }
    /// run_end's part (None without the flag)
    pub(super) fn tm62_finish(&self) -> Option<serde_json::Value> {
        if !self.tm62.on { return None; }
        let t = &self.tm62;
        let per = |v: &[u64; 5]| serde_json::Value::Object(KINDS.iter().zip(v).map(|(k, n)| (k.to_string(), serde_json::json!(n))).collect());
        Some(serde_json::json!({KEY: t.mode.s(), "marked": {"w100k": t.core.n_flag[0], "p755": t.core.n_flag[1]}, "buys": t.core.buys, "no_cu": t.core.no_cu, "refused": per(&t.skipped), "would": per(&t.would),
            "windows_ended": t.disarmed, "fills_on_marked": t.fills, "ctl_changes": t.ctl_changes, "ctl_errors": t.ctl_errors}))
    }
}
