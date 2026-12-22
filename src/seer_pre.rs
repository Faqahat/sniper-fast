// =====================================================================================================================
// dip90 SEER: THE PRELOAD FILE "sr1_tables" (format v1; pure: bytes in, bytes out). Key `sr1_preload` (default
// /root/dip/sr1_tables.bin). Built by the seed tool (src/bin/sr1_replay.rs `seed`: `Preload::make` on a core that replayed the
// tape, the same replay that makes BOUNCER's ledger file), read by the engine at the start and again when the file's mtime changes.
//
// WHAT IT CARRIES (everything SEER's inputs need from before the engine's own feed):
//   days      the first slot of each PKT day (the newest ~16)
//   events    every RESOLVED dump event of the last 3,300,000 slots (wallet, slot, outcome bits O0 / GLUED / F3 / O3 / ONE, the f32
//             bounce, the hold): the SHARED ledger's content (src/dumpled.rs). BOUNCER's own file carries only [slot, bounced].
//   dip       the dip-buy counts per (wallet, PKT day) of the last 8 days, and the (wallet, token) pairs of the file's own day
//   creators  per creator: its launches that had traded by the file's slot, and whether the wallet was seen trading;
//             the launches of the last day that had not traded yet
//   r83       the static bot list (bd100 / listed_hold)
// THE FILE: MAGIC | u32 header length | header (JSON: v, kind, t, slot, day, t_slot, rule, n, body_len, body_sha256) | body.
//   A file whose magic, version, kind, RULE CONSTANTS, body length or body sha256 differ, or whose body does not parse to its end,
//   is REFUSED as a whole (`from_bytes` -> Err(reason)): the engine then keeps empty tables and SEER stays in LOG.
// WHICH DAY: an input uses the tables of the PKT day of its slot (the decision's for the prior-7-day dump sums, the trade row's
//   for the dip flag), each made from the seven PKT days BEFORE that day. The core rolls its own day tables at PKT midnight from
//   these cells plus what it counted itself; a reloaded file replaces the days before the file's own day.
// =====================================================================================================================
use crate::dumpled::{self as dl, Ev, Ledger};
use crate::seer::{self as sr, Cr, Tables};
use crate::tx::Pk;

pub const MAGIC: &[u8; 8] = b"SR1TBL1\n";
pub const KIND: &str = "sr1_tables";
pub const VERSION: u64 = 1;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preload {
    /// when it was made (ns), its newest slot (the watermark), the PKT day and unix time of that slot
    pub t_ns: u64, pub slot: u64, pub day: i64, pub t_slot: f64,
    pub days: Vec<(i64, u64)>,
    pub events: Vec<(Pk, Ev)>,
    pub dip: Vec<(Pk, Vec<(i32, u32, u32)>)>,
    pub dip_today: Vec<u64>,
    /// (creator, launches traded by the watermark, seen trading)
    pub creators: Vec<(Pk, u32, bool)>,
    /// (mint, creator, position)
    pub untraded: Vec<(Pk, Pk, u64)>,
    pub r83: Vec<Pk>,
}

struct Rd<'a> { b: &'a [u8], o: usize }
impl<'a> Rd<'a> {
    fn take(&mut self, n: usize, what: &str) -> Result<&'a [u8], String> {
        if self.b.len() < self.o + n { return Err(format!("the body ends inside {what} (at byte {})", self.o)); }
        let s = &self.b[self.o..self.o + n];
        self.o += n;
        Ok(s)
    }
    fn u8(&mut self, w: &str) -> Result<u8, String> { Ok(self.take(1, w)?[0]) }
    fn u32(&mut self, w: &str) -> Result<u32, String> { Ok(u32::from_le_bytes(self.take(4, w)?.try_into().unwrap())) }
    fn i32(&mut self, w: &str) -> Result<i32, String> { Ok(i32::from_le_bytes(self.take(4, w)?.try_into().unwrap())) }
    fn u64(&mut self, w: &str) -> Result<u64, String> { Ok(u64::from_le_bytes(self.take(8, w)?.try_into().unwrap())) }
    fn i64(&mut self, w: &str) -> Result<i64, String> { Ok(i64::from_le_bytes(self.take(8, w)?.try_into().unwrap())) }
    fn f32(&mut self, w: &str) -> Result<f32, String> { Ok(f32::from_le_bytes(self.take(4, w)?.try_into().unwrap())) }
    fn pk(&mut self, w: &str) -> Result<Pk, String> { Ok(self.take(32, w)?.try_into().unwrap()) }
    /// a count that the rest of the body can hold (each item at least `min` bytes)
    fn count(&mut self, min: usize, w: &str) -> Result<usize, String> {
        let n = self.u32(w)? as usize;
        if n.saturating_mul(min) > self.b.len() - self.o { return Err(format!("{w}: {n} items do not fit in the body")); }
        Ok(n)
    }
}

impl Preload {
    /// the rule constants of the file (a file made with other values is refused)
    pub fn rule_json() -> serde_json::Value {
        serde_json::json!({"drop": dl::DROP * 100.0, "bounce": 1.0 + dl::BOUNCE, "resolve_slots": dl::RESOLVE, "look_back_slots": dl::LOOK_BACK, "seat": dl::SEAT,
            "dip_drop": sr::DIP_DROP * 100.0, "dip_flag1": [sr::DIP_N[0], sr::DIP_M[0]], "dip_flag2": [sr::DIP_N[1], sr::DIP_M[1]], "days_back": sr::DAYS_BACK, "tz_s": sr::TZ as i64,
            "cr_nprev": "launches of the creator that traded by now"})
    }
    pub fn counts_json(&self) -> serde_json::Value {
        let wallets: rustc_hash::FxHashSet<&Pk> = self.events.iter().map(|e| &e.0).collect();
        serde_json::json!({"days": self.days.len(), "events": self.events.len(), "wallets": wallets.len(), "dip_wallets": self.dip.len(), "dip_cells": self.dip.iter().map(|d| d.1.len()).sum::<usize>(),
            "dip_today": self.dip_today.len(), "creators": self.creators.len(), "untraded": self.untraded.len(), "r83": self.r83.len()})
    }

    /// THE PRELOAD of a core (and the shared ledger) that replayed the tape up to the core's clock
    pub fn make(core: &sr::Core, led: &Ledger, t_ns: u64) -> Preload {
        let tb = &core.tables;
        let slot = core.clock;
        let lo = slot.saturating_sub(dl::KEEP);
        let mut events: Vec<(Pk, Ev)> = Vec::new();
        for (w, v) in led.iter() { for e in v { if e.slot >= lo { events.push((*w, *e)); } } }
        events.sort_by(|a, b| (a.0, a.1.slot).cmp(&(b.0, b.1.slot)));
        // (a wallet's cells older than 7 days may still sit in the table: they are not written)
        let dmin = tb.days.cur - sr::DAYS_BACK;
        let mut dip: Vec<(Pk, Vec<(i32, u32, u32)>)> = tb.dip.cells.iter().map(|(w, c)| (*w, c.iter().filter(|x| x.0 as i64 >= dmin).copied().collect::<Vec<_>>())).filter(|x| !x.1.is_empty()).collect();
        dip.sort_by(|a, b| a.0.cmp(&b.0));
        let mut dip_today: Vec<u64> = tb.dip.today.iter().copied().collect();
        dip_today.sort_unstable();
        let mut creators: Vec<(Pk, u32, bool)> = tb.cr.m.iter().map(|(k, c)| (*k, c.base + c.own.len() as u32, c.key)).filter(|x| x.1 > 0 || x.2).collect();
        creators.sort_by(|a, b| a.0.cmp(&b.0));
        let mut untraded: Vec<(Pk, Pk, u64)> = tb.cr.untraded.iter().map(|(m, v)| (*m, v.0, v.1)).collect();
        untraded.sort_by(|a, b| a.0.cmp(&b.0));
        let mut r83: Vec<Pk> = tb.r83.iter().copied().collect();
        r83.sort();
        Preload { t_ns, slot, day: tb.days.cur, t_slot: core.clock_t, days: tb.days.starts.clone(), events, dip, dip_today, creators, untraded, r83 }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b: Vec<u8> = Vec::with_capacity(64 + self.events.len() * 49 + self.dip.len() * 50 + self.creators.len() * 37 + self.untraded.len() * 72 + self.r83.len() * 32);
        let n32 = |b: &mut Vec<u8>, n: usize| b.extend_from_slice(&(n as u32).to_le_bytes());
        n32(&mut b, self.days.len());
        for d in &self.days { b.extend_from_slice(&d.0.to_le_bytes()); b.extend_from_slice(&d.1.to_le_bytes()); }
        n32(&mut b, self.events.len());
        for (w, e) in &self.events { b.extend_from_slice(w); b.extend_from_slice(&e.slot.to_le_bytes()); b.push(e.fl); b.extend_from_slice(&e.b32.to_le_bytes()); b.extend_from_slice(&e.hold.to_le_bytes()); }
        n32(&mut b, self.dip.len());
        for (w, c) in &self.dip {
            b.extend_from_slice(w); n32(&mut b, c.len());
            for x in c { b.extend_from_slice(&x.0.to_le_bytes()); b.extend_from_slice(&x.1.to_le_bytes()); b.extend_from_slice(&x.2.to_le_bytes()); }
        }
        n32(&mut b, self.dip_today.len());
        for x in &self.dip_today { b.extend_from_slice(&x.to_le_bytes()); }
        n32(&mut b, self.creators.len());
        for (k, n, key) in &self.creators { b.extend_from_slice(k); b.extend_from_slice(&n.to_le_bytes()); b.push(*key as u8); }
        n32(&mut b, self.untraded.len());
        for (m, c, p) in &self.untraded { b.extend_from_slice(m); b.extend_from_slice(c); b.extend_from_slice(&p.to_le_bytes()); }
        n32(&mut b, self.r83.len());
        for k in &self.r83 { b.extend_from_slice(k); }
        let head = serde_json::json!({"v": VERSION, "kind": KIND, "t": self.t_ns, "slot": self.slot, "day": self.day, "t_slot": self.t_slot, "rule": Self::rule_json(), "n": self.counts_json(),
            "body_len": b.len(), "body_sha256": sr::sha256_hex(&b)}).to_string();
        let mut out: Vec<u8> = Vec::with_capacity(12 + head.len() + b.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&(head.len() as u32).to_le_bytes());
        out.extend_from_slice(head.as_bytes());
        out.extend_from_slice(&b);
        out
    }

    /// THE FILE's bytes -> the preload. Err(reason): nothing is taken
    pub fn from_bytes(b: &[u8]) -> Result<Preload, String> {
        if b.len() < 12 || &b[..8] != MAGIC { return Err("not an sr1_tables v1 file (magic)".into()); }
        let hl = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize;
        if b.len() < 12 + hl { return Err("the header is cut".into()); }
        let h: serde_json::Value = serde_json::from_slice(&b[12..12 + hl]).map_err(|e| format!("bad header JSON: {e}"))?;
        if h["v"].as_u64() != Some(VERSION) || h["kind"].as_str() != Some(KIND) { return Err(format!("not an {KIND} v{VERSION} file (v {}, kind {})", h["v"], h["kind"])); }
        let want = Self::rule_json();
        for (k, v) in want.as_object().unwrap() {
            let a = &h["rule"][k];
            let same = match (a.as_f64(), v.as_f64()) { (Some(x), Some(y)) => (x - y).abs() <= 1e-9, _ => a == v };
            if !same { return Err(format!("rule.{k} is {a} (this engine: {v})")); }
        }
        let body = &b[12 + hl..];
        if h["body_len"].as_u64() != Some(body.len() as u64) { return Err(format!("the body is {} bytes (the header says {})", body.len(), h["body_len"])); }
        let sha = sr::sha256_hex(body);
        if h["body_sha256"].as_str() != Some(sha.as_str()) { return Err(format!("the body's sha256 is {sha} (the header says {})", h["body_sha256"])); }
        let (Some(slot), Some(day), Some(t_slot)) = (h["slot"].as_u64(), h["day"].as_i64(), h["t_slot"].as_f64()) else { return Err("the header has no slot / day / t_slot".into()) };
        if !t_slot.is_finite() || sr::pkt_day(t_slot) != day { return Err(format!("the header's day {day} is not the PKT day of its t_slot {t_slot}")); }
        let mut r = Rd { b: body, o: 0 };
        let mut p = Preload { t_ns: h["t"].as_u64().unwrap_or(0), slot, day, t_slot, ..Default::default() };
        for _ in 0..r.count(16, "days")? { let d = (r.i64("days")?, r.u64("days")?); if p.days.last().is_some_and(|l| l.0 >= d.0 || l.1 > d.1) { return Err("days: not ascending".into()); } p.days.push(d); }
        if p.days.last().is_some_and(|l| l.0 > day) { return Err("days: a day after the file's own day".into()); }
        let n = r.count(49, "events")?;
        p.events.reserve(n);
        for _ in 0..n {
            let (w, s, fl, b32, hold) = (r.pk("events")?, r.u64("events")?, r.u8("events")?, r.f32("events")?, r.i32("events")?);
            if !b32.is_finite() || fl > 31 || s > slot { return Err(format!("events: a bad event (slot {s}, bits {fl}, bounce {b32})")); }
            p.events.push((w, Ev { slot: s, fl, b32, hold }));
        }
        let n = r.count(36, "dip")?;
        p.dip.reserve(n);
        for _ in 0..n {
            let w = r.pk("dip")?;
            let k = r.count(12, "dip cells")?;
            let mut c = Vec::with_capacity(k);
            for _ in 0..k { let x = (r.i32("dip cells")?, r.u32("dip cells")?, r.u32("dip cells")?); if c.last().is_some_and(|l: &(i32, u32, u32)| l.0 >= x.0) || x.0 as i64 > day { return Err("dip: a wallet's days are not ascending / after the file's day".into()); } c.push(x); }
            p.dip.push((w, c));
        }
        for _ in 0..r.count(8, "dip_today")? { p.dip_today.push(r.u64("dip_today")?); }
        let n = r.count(37, "creators")?;
        p.creators.reserve(n);
        for _ in 0..n { let (k, c, key) = (r.pk("creators")?, r.u32("creators")?, r.u8("creators")?); if key > 1 { return Err("creators: a bad flag".into()); } p.creators.push((k, c, key == 1)); }
        for _ in 0..r.count(72, "untraded")? { p.untraded.push((r.pk("untraded")?, r.pk("untraded")?, r.u64("untraded")?)); }
        for _ in 0..r.count(32, "r83")? { p.r83.push(r.pk("r83")?); }
        if r.o != body.len() { return Err(format!("{} bytes after the last section", body.len() - r.o)); }
        Ok(p)
    }

    /// INTO THE TABLES. `first`: the engine's first load (before its first clock): everything is taken. Else a HOT RELOAD into
    /// running tables: the bot list and the day starts are replaced; the dip cells of the days before min(the file's day, the
    /// tables' day) are replaced by the file's, the later days keep what the core counted. THE CREATOR HISTORY IS NOT TOUCHED by a
    /// reload: from its start the core counts every launch and first trade itself (a walk over ~370,000 creators would stall the
    /// engine's loop for ~30 ms and change nothing but the few launches between the first file's slot and the engine's start).
    /// A reload is NOT needed for the day roll: the core rolls its own day tables at PKT midnight.
    pub fn apply_tables(&self, tb: &mut Tables, first: bool) {
        tb.r83 = self.r83.iter().copied().collect();
        if first {
            tb.days.starts = self.days.clone();
            tb.days.cur = self.day;
            tb.dip.cells = self.dip.iter().cloned().collect();
            tb.dip.today = self.dip_today.iter().copied().collect();
            tb.dip.day = self.day;
            tb.cr.m = self.creators.iter().map(|(k, n, key)| (*k, Cr { base: *n, own: Vec::new(), key: *key })).collect();
            tb.cr.untraded = self.untraded.iter().map(|(m, c, p)| (*m, (*c, *p))).collect();
        } else {
            let cur = tb.days.cur;
            let mut st: Vec<(i64, u64)> = self.days.iter().filter(|d| d.0 <= cur).copied().collect();
            for d in &tb.days.starts { if !st.iter().any(|x| x.0 == d.0) { st.push(*d); } }
            st.sort();
            tb.days.starts = st;
            let cut = self.day.min(cur);
            for c in tb.dip.cells.values_mut() { c.retain(|x| (x.0 as i64) >= cut); }
            for (w, c) in &self.dip {
                let mine = tb.dip.cells.entry(*w).or_default();
                let mut v: Vec<(i32, u32, u32)> = c.iter().filter(|x| (x.0 as i64) < cut).copied().collect();
                v.extend(mine.iter().copied());
                *mine = v;
            }
            tb.dip.cells.retain(|_, c| !c.is_empty());
        }
        tb.dip.reflag();
        tb.wm_slot = self.slot;
        tb.loaded = true;
        tb.reserve(1 << 16);
    }

    /// INTO THE SHARED LEDGER: the file's events replace the ledger's resolved events before `own_from` (the first slot the
    /// engine's own feed resolved events for; u64::MAX at the first load: then only events newer than the file's slot stay).
    /// The pending (unresolved) events and the counters of the running ledger stay. -> (events taken from the file, events kept)
    pub fn apply_ledger(&self, led: &mut Ledger, own_from: u64) -> (usize, usize) {
        let mut new = Ledger::default();
        let (mut taken, mut kept) = (0usize, 0usize);
        for (w, e) in &self.events { if e.slot < own_from { new.push(*w, *e); taken += 1; } }
        for (w, v) in led.iter() { for e in v { if e.slot >= own_from || e.slot > self.slot { new.push(*w, *e); kept += 1; } } }
        let st = led.st;
        new.pend = std::mem::take(&mut led.pend);
        new.newest = new.newest.max(led.newest);
        new.log = led.log.take();
        new.st.events = st.events; new.st.dropped_pending = st.dropped_pending; new.st.pruned = st.pruned;
        new.st.ovf_wallets += st.ovf_wallets; new.st.ovf_events += st.ovf_events;
        *led = new;
        (taken, kept)
    }
}
