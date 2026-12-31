// =====================================================================================================================
// dip119 SELLER 3, SENDING PLAN 2 (1 Jan 2027): HOW its tries leave, in four parts. EACH PART HAS A KEY OF ITS OWN, EACH IS OFF WHEN THE KEY IS ABSENT, each can be on in the
// windows with an odd id only (as "sp1_ab": "odd"). None of the keys = dip116 byte for byte. No pick, score, size, limit or sale rule is touched; no other arm sends anything other
// than before (SELLER2, SWEEP, SELLER and MARKHOR 2 keep the plan cells and the start they have).
//   1 "sl3_start" off | odd | on    THE START BY LEADER AND BY THE SLOT'S PLACE IN THE LEADER'S TURN OF 4, from a table: "sl3_start_table" + "sl3_start_table_sha256" (a CSV, below),
//                                   "sl3_start_min_slots" (a row taught on fewer slots is not used) and "sl3_start_age_h" (an older table is not used). The last two have NO default:
//                                   without them the table is not used. The shared "sl2_start_ms" / "sl2_gap_ms" stay what they are for every arm; the gap of SELLER 3's tries too.
//                                   TODAY'S START ("sl2_start_ms") whenever the table gives no answer: no table, a wrong sha256, an old one, no leader known for the slot, a leader
//                                   it does not hold, a row that fits more than one leader or a leader that fits more than one row, too few slots, a leader that runs another
//                                   kind of client than the row says. NEVER BEFORE THE PICK IS READY: a table start that is over when the pick comes begins at once (today's start
//                                   is not moved: its late tries are passed over as ever).
//   2 "sl3_plan_bam" off | odd | on        on a BAM leader SELLER 3 takes the send plan's arm "sl3", cell "bam" (its prices in turn)
//   3 "sl3_plan_harmonic" off | odd | on   on a Harmonic leader the arm "sl3", cell "harmonic" (its Jito tips in turn; a tip is paid only by a try that buys)
//                                   The numbers are the plan file's ("sp1_plan"; sendplan.rs), and the plan must send the window ("sp1": "live", "sp1_ab"). The arm "sl3" may hold only
//                                   these two cells: nothing of it reaches a Jito leader or any other. A file without the arm, or a key that is off: SELLER2's cell as in dip114.
//   4 "sl3_all13" off | odd | on    its tries 9 to 13 do not ask "extra_keeps_half" (ps116_more.rs). Never more than 13 tries: the number is not touched. A try this key lets out
//                                   never takes a Nozomi or a Helius lane. Every other rule of a try stays (the reserve of the buckets, the lane's own limit, giving way).
// THE TABLE (CSV; lines with # in front are its head: name, gap_ms, centre, slot = the last slot it was taught on):
//   leader,kind,slots,start_1st,start_2nd,start_3rd,start_4th      leader: the full key, or its first letters (8 at least); kind: BAM | Harmonic | Jito | rest; start: ms into
//   the slot before, as "sl2_start_ms". A short row counts for the one leader of the engine's book whose key begins so; two such leaders: the row is refused.
// RECORDS (only while a key is there): sl3_slot + "start" {by: table | default, why, leader, turn, ms, moved_ms}; presend_attempt's "sl3" part + "plan2" {start, leader, turn,
//   start_ms, cell, all13}; sl3_live_status + "plan2"; sl3_plan2 (the table: taken or not, said once).
// =====================================================================================================================
use super::ps111_keys::Fl;
use super::ps111_sl2::{age_err, read_sha};
use super::*;
use arbx::feeds::clock::now_ns;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicU8;

pub const KEYS: [&str; 8] = ["sl3_start", "sl3_start_table", "sl3_start_table_sha256", "sl3_start_min_slots", "sl3_start_age_h", "sl3_plan_bam", "sl3_plan_harmonic", "sl3_all13"];
/// SELLER 3's own arm in a plan file, and the only cells it may hold (the plan's order of leader types: 0 bam, 1 harmonic)
pub const ARM: &str = "sl3";
pub const CELLS: [usize; 2] = [0, 1];
/// the kinds of a table row, as the study wrote them
pub const KINDS: [&str; 4] = ["BAM", "Harmonic", "Jito", "rest"];
pub const MAX_ROWS: usize = 20_000;
/// a start in ms into the slot before
pub const MS: (i64, i64) = (-1_000, 1_000);

/// which windows a part is on in
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum W { #[default] Off, Odd, On }
impl W {
    pub fn parse(x: &serde_json::Value) -> std::result::Result<W, String> { match x.as_str() { Some("off") => Ok(W::Off), Some("odd") => Ok(W::Odd), Some("on") => Ok(W::On), _ => Err("off | odd | on".into()) } }
    pub fn s(self) -> &'static str { match self { W::Off => "off", W::Odd => "odd", W::On => "on" } }
    /// is the part on for the window `w`?
    #[inline]
    pub fn of(self, w: u64) -> bool { match self { W::Off => false, W::Odd => w & 1 == 1, W::On => true } }
    fn n(self) -> u8 { match self { W::Off => 0, W::Odd => 1, W::On => 2 } }
    fn from(n: u8) -> W { match n { 1 => W::Odd, 2 => W::On, _ => W::Off } }
}
/// the keys as the control file says them
#[derive(Clone, Debug, Default, PartialEq)]
pub struct K2 { pub start: W, pub table: Fl, pub min_slots: Option<u32>, pub age_h: Option<f64>, pub bam: W, pub harm: W, pub all13: W }
impl K2 {
    pub fn any(&self) -> bool { *self != K2::default() }
    /// one key (Err: refused)
    pub fn set(&mut self, key: &str, x: &serde_json::Value) -> std::result::Result<(), String> {
        let txt = |x: &serde_json::Value| x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from).ok_or_else(|| "a text".to_string());
        match key {
            "sl3_start" => self.start = W::parse(x)?, "sl3_plan_bam" => self.bam = W::parse(x)?, "sl3_plan_harmonic" => self.harm = W::parse(x)?, "sl3_all13" => self.all13 = W::parse(x)?,
            "sl3_start_table" => self.table.path = Some(txt(x)?),
            "sl3_start_table_sha256" => self.table.sha = Some(txt(x)?.to_ascii_lowercase()).filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).map(Some).ok_or("64 hex digits")?,
            "sl3_start_min_slots" => self.min_slots = Some(x.as_u64().filter(|v| (1..=1_000_000).contains(v)).ok_or("an integer 1..1000000")? as u32),
            "sl3_start_age_h" => self.age_h = Some(x.as_f64().filter(|v| *v >= 0.1 && *v <= 2_400.0).ok_or("a number 0.1..2400")?),
            _ => return Err("unknown key".into()),
        }
        Ok(())
    }
    /// only what differs from "absent" stands in the state
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let v = |k: &K2| -> [serde_json::Value; 8] { [k.start.s().into(), k.table.path.clone().into(), k.table.sha.clone().into(), k.min_slots.into(), k.age_h.into(), k.bam.s().into(), k.harm.s().into(), k.all13.s().into()] };
        KEYS.into_iter().zip(v(self)).zip(v(&K2::default())).filter(|x| x.0 .1 != x.1).map(|x| x.0).collect()
    }
    /// for the line a person reads before he says yes ("" without a key)
    pub fn words(&self) -> String {
        if !self.any() { return String::new(); }
        let w = |m: W| match m { W::Off => "off", W::Odd => "ODD windows", W::On => "ALL windows" };
        format!("; SENDING PLAN 2: start by the leader's table {} (rows of {} slots or more, at most {} h old), the plan's own arm \"{ARM}\" on BAM {} and on Harmonic {}, tries 9 to 13 without the half rule {}",
            w(self.start), self.min_slots.map_or("?".into(), |n| n.to_string()), self.age_h.map_or("?".into(), |h| h.to_string()), w(self.bam), w(self.harm), w(self.all13))
    }
}

// ---------------------------------------------------------------------------------------------------------------- part 1: the table
#[derive(Clone, Debug, PartialEq)]
pub struct Row { pub leader: String, pub kind: u8, pub slots: u32, pub ms: [i64; 4] }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table { pub name: String, pub sha: String, pub gap_ms: f64, pub centre: f64, /// the last slot it was taught on
    pub slot: u32, pub rows: Vec<Row>, /// rows that are not used: (leader as written, why)
    pub refused: Vec<(String, &'static str)> }
/// the kind of a leader by its client, as the table's rows name it
pub fn kind_of(client: &str) -> u8 { match lat::class(client) { "bam" => 0, "harmonic" => 1, "jito" => 2, _ => 3 } }
fn b58_text(s: &str) -> bool { !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() && !matches!(b, b'0' | b'O' | b'I' | b'l')) }
/// the file's text -> the table. Err: the whole file is refused (today's start for every slot). A row that stands there twice, or whose leader is the beginning of another row's, is
/// left out and named (`refused`): which of the two the slot's leader means cannot be told
pub fn parse_table(b: &[u8], sha: &str) -> std::result::Result<Table, String> {
    let text = std::str::from_utf8(b).map_err(|_| "not text".to_string())?;
    let mut t = Table { sha: sha.to_string(), gap_ms: f64::NAN, centre: f64::NAN, ..Table::default() };
    let (mut head, mut slot) = (false, None);
    let mut rows: Vec<Row> = Vec::new();
    for (i, l) in text.lines().enumerate() {
        let (l, at) = (l.trim(), i + 1);
        if l.is_empty() { continue; }
        if let Some(c) = l.strip_prefix('#') {
            if let Some((k, v)) = c.split_once('=') {
                let (k, v) = (k.trim(), v.trim());
                let num = |lo: f64, hi: f64| v.parse::<f64>().ok().filter(|x| x.is_finite() && *x >= lo && *x <= hi).ok_or_else(|| format!("line {at}: {k} = {v} ({lo}..{hi})"));
                match k { "name" => t.name = v.chars().take(60).collect(), "gap_ms" => t.gap_ms = num(1.0, 200.0)?, "centre" => t.centre = num(0.0, 1.0)?, "slot" => slot = Some(v.parse::<u32>().ok().filter(|s| *s > 0).ok_or_else(|| format!("line {at}: slot = {v}"))?), _ => {} }
            }
            continue;
        }
        let f: Vec<&str> = l.split(',').map(str::trim).collect();
        if !head { if f != ["leader", "kind", "slots", "start_1st", "start_2nd", "start_3rd", "start_4th"] { return Err(format!("line {at}: the columns must be leader,kind,slots,start_1st,start_2nd,start_3rd,start_4th")); } head = true; continue; }
        if f.len() != 7 { return Err(format!("line {at}: {} columns, 7 wanted", f.len())); }
        if !b58_text(f[0]) || f[0].len() < 8 || f[0].len() > 44 { return Err(format!("line {at}: \"{}\" is no leader key (base58, 8 letters at least)", f[0])); }
        let kind = KINDS.iter().position(|k| *k == f[1]).ok_or_else(|| format!("line {at}: kind \"{}\" ({})", f[1], KINDS.join(" | ")))? as u8;
        let slots = f[2].parse::<u32>().ok().filter(|n| *n >= 1).ok_or_else(|| format!("line {at}: slots \"{}\"", f[2]))?;
        let mut ms = [0i64; 4];
        for k in 0..4 { ms[k] = f[3 + k].parse::<i64>().ok().filter(|v| (MS.0..=MS.1).contains(v)).ok_or_else(|| format!("line {at}: start \"{}\" (a whole number {}..{} ms)", f[3 + k], MS.0, MS.1))?; }
        if rows.len() >= MAX_ROWS { return Err(format!("more than {MAX_ROWS} rows")); }
        rows.push(Row { leader: f[0].to_string(), kind, slots, ms });
    }
    if !head { return Err("no line with the columns".into()); }
    if t.name.is_empty() || t.gap_ms.is_nan() || t.centre.is_nan() { return Err("its head must say # name=, # gap_ms=, # centre= and # slot=".into()); }
    t.slot = slot.ok_or("its head must say # slot= (the last slot it was taught on)")?;
    // two rows one leader could mean: none of them is used
    let mut bad = vec![false; rows.len()];
    let mut ix: Vec<usize> = (0..rows.len()).collect();
    ix.sort_by(|a, b| rows[*a].leader.cmp(&rows[*b].leader));
    for p in 0..ix.len() { let mut q = p + 1; while q < ix.len() && rows[ix[q]].leader.starts_with(&rows[ix[p]].leader) { bad[ix[p]] = true; bad[ix[q]] = true; q += 1; } }
    for (i, r) in rows.into_iter().enumerate() { if bad[i] { t.refused.push((r.leader, "two_rows")); } else { t.rows.push(r); } }
    Ok(t)
}
impl Table {
    pub fn tag(&self) -> String { format!("{}@{}", self.name, &self.sha[..self.sha.len().min(8)]) }
    /// THE ROW OF A LEADER (his full key). `like`: how many leaders the engine knows whose key begins with these letters. Err: why there is none
    pub fn row_of(&self, leader: &str, like: &dyn Fn(&str) -> usize) -> std::result::Result<&Row, &'static str> {
        let mut it = self.rows.iter().filter(|r| leader.starts_with(r.leader.as_str()));
        let Some(r) = it.next() else { return Err("unknown_leader") };
        if it.next().is_some() { return Err("ambiguous"); }
        if r.leader.len() < leader.len() && like(&r.leader) != 1 { return Err("ambiguous"); }
        Ok(r)
    }
}
/// what a coin-slot's start is: the table's or today's, and why
#[derive(Clone, Debug, PartialEq)]
pub struct St { pub table: bool, pub why: &'static str, /// the first 8 letters, as the try's record has it
    pub leader: String, /// the slot's place in his turn of 4: 1..4 (0: no leader known)
    pub turn: u8, /// the start used, ms into the slot before
    pub ms: i64, /// how far "never before the pick is ready" moved it (ms)
    pub moved: f64 }
/// PART 1, pure: the start of the coin-slot of window `w` for `slot` (`today`: "sl2_start_ms"). `tab`: (the table, the least slots of a row, None: it is too old)
pub fn start_of(mode: W, tab: Option<(&Table, u32, bool)>, w: u64, slot: u64, leader: Option<(String, String)>, like: &dyn Fn(&str) -> usize, today: u64) -> St {
    let mut s = St { table: false, why: "", leader: String::new(), turn: 0, ms: today as i64, moved: 0.0 };
    if let Some((l, _)) = &leader { s.leader = l.chars().take(8).collect(); s.turn = (slot % 4) as u8 + 1; }
    let (mut table, mut ms) = (false, today as i64);
    s.why = (|| {
        if !mode.of(w) { return if mode == W::Off { "off" } else { "even_window" }; }
        let Some((t, min, fresh)) = tab else { return "no_table" };
        if !fresh { return "old_table"; }
        let Some((l, client)) = &leader else { return "no_leader" };
        let r = match t.row_of(l, like) { Ok(r) => r, Err(e) => return e };
        if r.slots < min { return "few_slots"; }
        if r.kind != kind_of(client) { return "other_kind"; }
        table = true; ms = r.ms[(slot % 4) as usize];
        "table"
    })();
    s.table = table; s.ms = ms;
    s
}
/// the first try's time (ns on the sender's clock). `base`: when the slot before began; `today_t0`: today's start, never moved. The table's start is never before `now`
pub fn t0_of(s: &mut St, base: u64, today_t0: u64, now: u64) -> u64 {
    if !s.table { return today_t0; }
    let want = base as i128 + s.ms as i128 * 1_000_000;
    let t0 = want.max(now as i128);
    s.moved = ((t0 - want) as f64 / 1e4).round() / 1e2;
    t0 as u64
}

// ---------------------------------------------------------------------------------------------------------------- what the sender reads
/// the main loop writes it at every read of the control file; the sender asks with one relaxed load while no key is there
#[derive(Default)]
pub struct Sh2 { any: AtomicBool, bam: AtomicU8, harm: AtomicU8, all13: AtomicU8, /// tries the half rule would have left out and part 4 let out; tries sent by the plan's own arm (bam, harmonic)
    pub let_out: AtomicU64, pub own: [AtomicU64; 2], /// part 4 on, and the only lanes with room were Nozomi or Helius
    pub never: AtomicU64, starts: Mutex<FxHashMap<(u64, u64), St>> }
impl Sh2 {
    pub fn set(&self, k: &K2) {
        self.bam.store(k.bam.n(), Ordering::Relaxed); self.harm.store(k.harm.n(), Ordering::Relaxed); self.all13.store(k.all13.n(), Ordering::Relaxed);
        self.any.store(k.any(), Ordering::Release);
    }
    #[inline]
    pub fn any(&self) -> bool { self.any.load(Ordering::Acquire) }
    /// PARTS 2 AND 3: SELLER 3's window `w`, a leader of the plan's type `lt`: its own arm's cell?
    #[inline]
    pub fn own_cell(&self, w: u64, lt: u8) -> bool {
        if !self.any() { return false; }
        match lt { 0 => W::from(self.bam.load(Ordering::Relaxed)).of(w), 1 => W::from(self.harm.load(Ordering::Relaxed)).of(w), _ => false }
    }
    /// PART 4: do the tries 9 to 13 of SELLER 3's window `w` leave without the half rule?
    #[inline]
    pub fn all13(&self, w: u64) -> bool { self.any() && W::from(self.all13.load(Ordering::Relaxed)).of(w) }
    pub fn note_start(&self, w: u64, slot: u64, s: St) {
        let mut g = self.starts.lock().unwrap_or_else(|e| e.into_inner());
        if g.len() > 2_048 { g.retain(|k, _| k.1 + 64 >= slot); }
        g.insert((w, slot), s);
    }
    pub fn start(&self, w: u64, slot: u64) -> Option<St> { self.starts.lock().unwrap_or_else(|e| e.into_inner()).get(&(w, slot)).cloned() }
    /// the "plan2" part of a try's record. `own`: the plan's own arm priced it; `out`: the half rule would have left it out
    pub fn rec(&self, w: u64, slot: u64, lt: &str, own: bool, out: bool) -> serde_json::Value {
        let mut j = serde_json::json!({"cell": if own { serde_json::Value::from(format!("{ARM}.{lt}")) } else { serde_json::Value::Null }, "all13": out});
        match self.start(w, slot) {
            Some(s) => { j["start"] = if s.table { "table" } else { "default" }.into(); j["why"] = s.why.into(); j["leader"] = s.leader.into(); j["turn"] = s.turn.into(); j["start_ms"] = s.ms.into(); }
            None => { j["start"] = "default".into(); j["why"] = "off".into(); }
        }
        j
    }
}
/// PART 4: a lane a try let out by "sl3_all13" never takes: Nozomi (no SELLER 3 try ever does) and Helius
pub fn never_lane(p: &crate::send::Path) -> bool {
    let he = |s: &str| s.to_ascii_lowercase().contains("helius");
    super::ps119_sl3live::lane_no(&p.name, p.kind, p.host()) || p.kind == arbx::config::SendKind::Helius || he(&p.name) || he(p.host())
}
/// PARTS 2 AND 3, the file: the arm "sl3" may hold the cells "bam" and "harmonic" only, with "when": "all"; none of its lanes is Nozomi or Helius by name. (pure)
pub fn plan_ok(p: &arbx::sendplan::Plan) -> std::result::Result<(), String> {
    let Some(a) = p.arm(ARM) else { return Ok(()) };
    if a.pass { return Err(format!("{ARM}: \"when\": \"all\" (no record rule picks SELLER 3's slots)")); }
    if a.first_slots != 0 { return Err(format!("{ARM}: \"first_slots\" has no meaning for SELLER 3")); }
    for (i, c) in a.cells.iter().enumerate() {
        let Some(c) = c else { continue };
        if !CELLS.contains(&i) { return Err(format!("{ARM}.{}: SELLER 3's own arm may hold \"bam\" and \"harmonic\" only (no price or tip change on any other leader)", arbx::sendplan::LT[i])); }
        if c.tries.is_some_and(|n| n != arbx::seller3::TRIES as u32) { return Err(format!("{ARM}.{}: \"tries\" {} (SELLER 3 sends {}, whatever a plan says: leave it out)", arbx::sendplan::LT[i], c.tries.unwrap_or(0), arbx::seller3::TRIES)); }
        if let Some(l) = c.lanes.as_ref().and_then(|v| v.iter().find(|l| { let l = l.to_ascii_lowercase(); l.contains("nozomi") || l.contains("temporal") || l.contains("helius") })) { return Err(format!("{ARM}.{}: lane \"{l}\": Nozomi and Helius never carry SELLER 3's tries", arbx::sendplan::LT[i])); }
    }
    Ok(())
}
/// the arms a plan FILE may name: the sender's eight and SELLER 3's own
pub fn file_arms() -> Vec<arbx::sendplan::ArmDef> { let mut v = super::ps94_sp1::arms(); v.push(arbx::sendplan::ArmDef { name: ARM, pass: false }); v }

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
#[derive(Default)]
pub struct Main { pub tab: Option<Table>, asked: Option<(Fl, Option<u32>, Option<f64>)>, said: Option<String>, old: bool, /// coin-slots by what their start was
    pub n: BTreeMap<&'static str, u64>, gap_said: bool }
impl PsLive {
    fn p2_rec(&mut self, ok: bool, what: &str, mut j: serde_json::Value, l: String) { j["ev"] = "sl3_plan2".into(); j["what"] = what.into(); j["ok"] = ok.into(); j["t"] = now_ns().into(); self.rec(j); self.line(l); }
    fn p2_no(&mut self, e: String) {
        self.sl3.p2.tab = None;
        if self.sl3.p2.said.as_ref() == Some(&e) { return; }
        self.sl3.p2.said = Some(e.clone());
        self.p2_rec(false, "table", serde_json::json!({"err": e}), format!("  SL3 PLAN 2: the start table is NOT used ({e}): today's start for every slot"));
    }
    /// the control file was read: the keys for the sender, the table once for each new name
    pub(super) fn p2_apply(&mut self) {
        let k = self.sl2.k.s3.p2.clone();
        self.sh.f47.p2.set(&k);
        if k.start == W::Off { if self.sl3.p2.asked.is_some() { self.sl3.p2 = Main { n: std::mem::take(&mut self.sl3.p2.n), ..Main::default() }; } return; }
        let key = (k.table.clone(), k.min_slots, k.age_h);
        if self.sl3.p2.asked.as_ref() == Some(&key) { return; }
        self.sl3.p2.asked = Some(key); self.sl3.p2.old = false; self.sl3.p2.gap_said = false;
        let need: Vec<&str> = [("sl3_start_min_slots", k.min_slots.is_none()), ("sl3_start_age_h", k.age_h.is_none())].iter().filter(|x| x.1).map(|x| x.0).collect();
        if !need.is_empty() { return self.p2_no(format!("\"sl3_start\" needs {} (no defaults)", need.iter().map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(" and "))); }
        match read_sha(&k.table, "sl3_start_table").and_then(|(p, b)| parse_table(&b, k.table.sha.as_deref().unwrap_or("")).map_err(|e| format!("{p}: {e}"))) {
            Err(e) => self.p2_no(e),
            Ok(t) => {
                let min = k.min_slots.unwrap_or(u32::MAX);
                let (used, few) = (t.rows.iter().filter(|r| r.slots >= min).count(), t.rows.iter().filter(|r| r.slots < min).count());
                self.p2_rec(true, "table", serde_json::json!({"table": t.tag(), "path": k.table.path, "sha256": t.sha, "gap_ms": t.gap_ms, "centre": t.centre, "slot": t.slot, "rows": t.rows.len(), "rows_used": used, "rows_too_few_slots": few, "min_slots": min,
                    "refused": t.refused.iter().map(|r| serde_json::json!([r.0, r.1])).collect::<Vec<_>>()}),
                    format!("  SL3 PLAN 2: start table {} taken: {} rows, {used} with {min} slots or more ({few} with fewer: today's start), {} refused as two rows for one leader; written for a gap of {} ms and the centre {}, taught up to slot {}",
                        t.tag(), t.rows.len(), t.refused.len(), t.gap_ms, t.centre, t.slot));
                self.sl3.p2.tab = Some(t); self.sl3.p2.said = None;
            }
        }
    }
    /// PART 1 for the pick of window `w` and slot `s` (None: the key is absent or off, nothing of this runs). `t0`: today's first try
    pub(super) fn p2_start(&mut self, w: u64, s: u64, today_ms: u64, t0: u64, gap: u64) -> Option<(u64, St)> {
        let k = &self.sl2.k.s3.p2;
        if k.start == W::Off { return None; }
        let (mode, min, age) = (k.start, k.min_slots, k.age_h);
        let fresh = match (self.sl3.p2.tab.as_ref(), age) { (Some(t), Some(h)) => age_err(s as u32, t.slot, h, "sl3_start_age_h"), _ => None };
        if let (Some(e), false) = (&fresh, self.sl3.p2.old) { self.sl3.p2.old = true; let e = e.clone(); self.p2_rec(false, "table", serde_json::json!({"err": e}), format!("  SL3 PLAN 2: the start table is too old ({e}): today's start for every slot")); }
        // the table was written for another gap than the one in force: said once, nothing else
        if let Some(t) = self.sl3.p2.tab.as_ref().filter(|t| !self.sl3.p2.gap_said && (t.gap_ms - gap as f64 / 1e6).abs() > 0.5) {
            let (g, tag) = (t.gap_ms, t.tag()); self.sl3.p2.gap_said = true;
            self.p2_rec(true, "gap", serde_json::json!({"table": tag, "gap_ms_table": g, "gap_ms": gap as f64 / 1e6}), format!("  SL3 PLAN 2: the start table {tag} was written for a gap of {g} ms; the gap in force is {:.2} ms (the table's starts are used as they are)", gap as f64 / 1e6));
        }
        let tab = self.sl3.p2.tab.as_ref().zip(min).map(|(t, m)| (t, m, fresh.is_none()));
        let mut st = start_of(mode, tab, w, s, lat::leader_of(s), &lat::leaders_like, today_ms);
        let t0 = t0_of(&mut st, t0.saturating_sub(today_ms * 1_000_000), t0, arbx::fast::mono_ns());
        Some((t0, st))
    }
    /// the coin-slot went to the sender with this start
    pub(super) fn p2_note(&mut self, w: u64, s: u64, st: &St) -> serde_json::Value {
        *self.sl3.p2.n.entry(st.why).or_default() += 1;
        self.sh.f47.p2.note_start(w, s, st.clone());
        serde_json::json!({"by": if st.table { "table" } else { "default" }, "why": st.why, "leader": st.leader, "turn": st.turn, "ms": st.ms, "moved_ms": st.moved, "table": self.sl3.p2.tab.as_ref().map(|t| t.tag())})
    }
    /// the status' part (None: no key was ever there)
    pub(super) fn p2_json(&self) -> Option<serde_json::Value> {
        let (k, m, s, o) = (&self.sl2.k.s3.p2, &self.sl3.p2, &self.sh.f47.p2, Ordering::Relaxed);
        if !k.any() && m.n.is_empty() && s.let_out.load(o) == 0 && s.own[0].load(o) + s.own[1].load(o) == 0 { return None; }
        Some(serde_json::json!({"keys": k.state().into_iter().map(|(a, b)| (a.to_string(), b)).collect::<serde_json::Map<_, _>>(), "table": m.tab.as_ref().map(|t| t.tag()), "table_why_not": m.said, "starts": m.n,
            "own_arm_tries": {"bam": s.own[0].load(o), "harmonic": s.own[1].load(o)}, "all13_let_out": s.let_out.load(o), "all13_never_lane": s.never.load(o)}))
    }
}

#[cfg(test)]
#[path = "dip119_plan2_tests.rs"]
mod dip119_plan2_tests;
