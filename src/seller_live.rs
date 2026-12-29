// =====================================================================================================================
// dip101 SELLER (sl1), parts 3 to 5, THE PURE PARTS (no engine, no sending; used by src/bin/snipe_engine/ps101_sl1live.rs):
//   Caps     what the arm spent in this RUN: fills, fees of failed tries, realized money, positions still open. One small file beside the run's journal,
//            written whole and renamed: a restart of the engine within the run goes on with the same counts. FAIL CLOSED: a file that is there but cannot be
//            read = no live. A position that was open when the engine died and whose result never came counts as lost in full.
//            dip109 `CapKeys::peak`: the loss cap counts from the best point of the run's result instead of from its start
//            dip110 `OFF`: a cap that never stops the arm. Everything is counted on as before: a number put back counts from the true totals
//   Quiet    the exit: sold when 2 whole slots passed without a buy of somebody else, `cap` slots after our own buy at the latest
//   Shots    the coin-slots the arm may try, each with its fixed limit, the holder's token account, B, and the times of its tries. The sender reads it:
//            no entry, a stopped entry, a closed window or a lock that is busy = no try
// =====================================================================================================================
use crate::tx::Pk;
use std::sync::RwLock;

// ---------------------------------------------------------------------------------------------------------------- the caps
/// dip110 "off": this cap never stops the arm. More than any count can reach, and it fits the signed sums below (u64::MAX would be -1 in them: a loss cap
/// that is always reached)
pub const OFF: u64 = i64::MAX as u64;
/// dip114: a day of `Caps::day`, seconds
pub const DAY_S: u64 = 86_400;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CapKeys { pub fills: u64, pub fees: u64, pub loss: u64, /// dip109 "sl1_loss_from": false = "sum" (the net loss since the run's start: what it won makes room), true = "peak" (what it gave back from its best point)
    pub peak: bool }
impl Default for CapKeys { fn default() -> CapKeys { CapKeys { fills: 60, fees: 300_000_000, loss: 500_000_000, peak: false } } }
/// lamports, except `fills` and `starts` (engines that went on with this file)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Caps { pub fills: u64, pub fees: u64, pub realized: i64, pub starts: u64, pub open: Vec<(Pk, u64)>, /// spent on positions an engine before this one left open: counted as lost
    pub orphan: u64, /// dip109: THE BEST POINT of the run's result (realized less what an earlier engine left open), 0 at the start: kept in memory always, in the file
    /// only while `keep` (the key "sl1_loss_from" was "peak" in this run): without it the file is the one it always was
    pub best: i64, pub keep: bool, /// dip114 SELLER 3 alone: when it bought in the last 24 hours (unix seconds); no other arm writes such a line
    pub buys: Vec<u64> }
fn sum(s: &str) -> u64 { s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)) }
impl Caps {
    pub fn text(&self) -> String {
        let mut s = format!("sl1caps 1\nfills {}\nfees {}\nrealized {}\nstarts {}\norphan {}\n", self.fills, self.fees, self.realized, self.starts, self.orphan);
        if self.keep { s.push_str(&format!("best {}\n", self.best)); }
        for (m, x) in &self.open { s.push_str(&format!("open {} {x}\n", bs58::encode(m).into_string())); }
        for t in &self.buys { s.push_str(&format!("buy {t}\n")); }
        let e = sum(&s);
        s.push_str(&format!("end {e:016x}\n"));
        s
    }
    pub fn parse(t: &str) -> Result<Caps, String> {
        let at = t.rfind("end ").ok_or("no end line: the file is cut off")?;
        if t[at..].trim() != format!("end {:016x}", sum(&t[..at])) { return Err("damaged: its check sum is wrong".into()); }
        let mut l = t[..at].lines();
        if l.next() != Some("sl1caps 1") { return Err("not a caps file of this arm".into()); }
        let mut c = Caps::default();
        let mut seen = 0u32;
        for x in l {
            let v: Vec<&str> = x.split(' ').collect();
            let bad = || format!("a line it does not know: {x:?}");
            match v.as_slice() {
                ["fills", n] => { c.fills = n.parse().map_err(|_| bad())?; seen |= 1; }
                ["fees", n] => { c.fees = n.parse().map_err(|_| bad())?; seen |= 2; }
                ["realized", n] => { c.realized = n.parse().map_err(|_| bad())?; seen |= 4; }
                ["starts", n] => { c.starts = n.parse().map_err(|_| bad())?; seen |= 8; }
                ["orphan", n] => { c.orphan = n.parse().map_err(|_| bad())?; seen |= 16; }
                ["best", n] if !c.keep => { c.best = n.parse().ok().filter(|b| *b >= 0).ok_or_else(bad)?; c.keep = true; }
                ["buy", n] => c.buys.push(n.parse().map_err(|_| bad())?),
                ["open", m, n] => c.open.push((bs58::decode(m).into_vec().ok().and_then(|b| b.try_into().ok()).ok_or_else(bad)?, n.parse().map_err(|_| bad())?)),
                _ => return Err(bad()),
            }
        }
        if seen != 31 { return Err("a count is missing".into()); }
        // (a file without the line: the best point known is where the run stands now, or its start)
        c.best = c.best.max(c.now());
        Ok(c)
    }
    /// an engine starts: no file = a new run; a file = its counts, whatever was open counts as lost. Err: no live on this file
    pub fn start(path: &str) -> Result<Caps, String> {
        let mut c = match std::fs::read_to_string(path) {
            Ok(t) => Caps::parse(&t).map_err(|e| format!("{path}: {e}"))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Caps::default(),
            Err(e) => return Err(format!("{path}: {e}")),
        };
        c.starts += 1;
        c.orphan += c.open.drain(..).map(|x| x.1).sum::<u64>();
        c.save(path)?;
        Ok(c)
    }
    /// written beside it and renamed: the file is always a whole one
    pub fn save(&self, path: &str) -> Result<(), String> {
        let tmp = format!("{path}.new");
        std::fs::write(&tmp, self.text()).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| format!("{path}: {e}"))
    }
    pub fn failed(&mut self, fee: u64) { self.fees += fee; }
    /// dip114: a buy at `now` (unix seconds); those of more than 24 hours ago are forgotten
    pub fn bought(&mut self, now: u64) { self.buys.retain(|t| t + DAY_S > now); self.buys.push(now); }
    /// dip114: the buys of the 24 hours before `now`
    pub fn day(&self, now: u64) -> u64 { self.buys.iter().filter(|t| **t + DAY_S > now).count() as u64 }
    pub fn fill(&mut self, mint: &Pk, spend: u64) { self.fills += 1; self.open.push((*mint, spend)); }
    /// a position's result: its money always counts. One nobody told us of (false) is a fill as well
    pub fn result(&mut self, mint: &Pk, pnl: i64) -> bool {
        let i = self.open.iter().position(|x| x.0 == *mint);
        if let Some(i) = i { self.open.remove(i); } else { self.fills += 1; }
        self.realized += pnl;
        self.best = self.best.max(self.now());
        i.is_some()
    }
    /// the run's result as far as we know (a position left open by an earlier engine: all of it lost)
    pub fn now(&self) -> i64 { self.realized - self.orphan as i64 }
    /// money gone as far as we know since the run's start (below zero: won)
    pub fn lost(&self) -> i64 { -self.now() }
    /// what counts against the loss cap: `lost`, or (dip109 "peak") what the run gave back from its best point. Never below `lost`
    pub fn gone(&self, k: &CapKeys) -> i64 { if k.peak { self.best.max(0) + self.lost() } else { self.lost() } }
    /// the words behind an amount that counts from the best point ("" with "sum")
    fn from(&self, k: &CapKeys) -> String { if k.peak { format!(" from the run's best point {:+.4}", self.best.max(0) as f64 / 1e9) } else { String::new() } }
    /// the cap that is reached
    pub fn hit(&self, k: &CapKeys) -> Option<(&'static str, String)> {
        let sol = |x: i64| x as f64 / 1e9;
        if self.fills >= k.fills { return Some(("sl1_max_fills", format!("{} fills >= {}", self.fills, k.fills))); }
        if self.fees >= k.fees { return Some(("sl1_fee_cap", format!("fees of failed tries {:.4} >= {:.4} SOL", sol(self.fees as i64), sol(k.fees as i64)))); }
        if self.gone(k) >= k.loss as i64 { return Some(("sl1_loss_cap", format!("lost {:.4}{} >= {:.4} SOL ({:.4} of it: positions an earlier engine left open)", sol(self.gone(k)), self.from(k), sol(k.loss as i64), sol(self.orphan as i64)))); }
        None
    }
    /// the run is over for the arm: a cap is reached, or no further position of `spend` fits under the loss cap. While one is open its result can make
    /// room again: waited for
    pub fn over(&self, k: &CapKeys, spend: u64) -> Option<(&'static str, String)> {
        let sol = |x: i64| x as f64 / 1e9;
        self.hit(k).or_else(|| (self.open.is_empty() && !self.room(k, spend)).then(|| ("sl1_loss_cap", format!("lost {:.4}{} of {:.4} SOL: a further buy of {:.4} does not fit under it", sol(self.gone(k)), self.from(k), sol(k.loss as i64), sol(spend as i64)))))
    }
    /// may one more position of `spend` open? Every open one is taken as lost: the loss cap holds also when all of them go to nothing
    pub fn room(&self, k: &CapKeys, spend: u64) -> bool { self.hit(k).is_none() && self.fills < k.fills && self.gone(k) + (self.open.iter().map(|x| x.1).sum::<u64>() + spend) as i64 <= k.loss as i64 }
}

// ---------------------------------------------------------------------------------------------------------------- the exit
/// our position: bought in slot `land`; `last` = the newest slot with a buy of somebody else behind ours (ours itself at first)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quiet { pub land: u64, pub last: u64, pub quiet: u64, pub cap: u64 }
impl Quiet {
    pub fn new(land: u64, quiet: u64, cap: u64) -> Quiet { Quiet { land, last: land, quiet, cap } }
    pub fn buy(&mut self, slot: u64) { self.last = self.last.max(slot); }
    /// asked when slot `now` has begun (now - 1 is over): why the sale goes out now
    pub fn due(&self, now: u64) -> Option<&'static str> {
        if now > self.last + self.quiet { Some("sl1-quiet") } else if now >= self.land + self.cap { Some("sl1-cap") } else { None }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the tries
/// one coin-slot's tries
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    /// the slot the tries are for (their deadline); the fixed limit as tokens for our SOL; his token account and B
    pub slot: u64, pub min_out: u64, pub acct: Pk, pub b: u64, /// the limit as SOL a token (the records)
    pub lim: f64,
    /// ns: the first try leaves, one more every `gap`, `n` in all
    pub t0: u64, pub gap: u64, pub n: u32,
    pub sent: u32, pub stop: Option<&'static str>,
    /// dip108 "sl1_deadline_slots": this many slots longer than `slot` the tries may still land (0: in `slot` at the latest)
    pub dl: u64,
}
impl Shot {
    /// the last slot a try of this coin-slot can land in: the guard's deadline
    pub fn end(&self) -> u64 { self.slot + self.dl }
}
/// a live window's shots (slots follow each other: 4 are enough)
#[derive(Debug, Default)]
pub struct Shots { r: RwLock<([Option<Shot>; 4], bool)> }
impl Shots {
    /// main loop: slot `s.slot` may be tried. False: B 0, no try or no account = refused, or the window is over
    pub fn put(&self, s: Shot) -> bool {
        if s.b == 0 || s.n == 0 || s.min_out == 0 || s.acct == [0u8; 32] { return false; }
        let mut g = self.r.write().unwrap_or_else(|e| e.into_inner());
        if g.1 { return false; }
        let i = (s.slot % 4) as usize;
        if g.0[i].is_some_and(|o| o.slot >= s.slot) { return false; }
        g.0[i] = Some(s);
        true
    }
    /// main loop: his sale was seen in slot `seen`: nothing more for the slots it can count for (seen, seen + 1)
    pub fn sale(&self, acct: &Pk, seen: u64) -> u32 {
        let mut g = self.r.write().unwrap_or_else(|e| e.into_inner());
        let mut n = 0;
        for s in g.0.iter_mut().flatten() { if s.acct == *acct && (s.slot == seen || s.slot == seen + 1) && s.stop.is_none() { s.stop = Some("sale_seen"); n += 1; } }
        n
    }
    /// dip112 SWEEP: he sold something in slot `seen`: nothing (more) for the slot behind it
    pub fn sale_next(&self, acct: &Pk, seen: u64) -> u32 {
        let mut n = 0;
        for s in self.r.write().unwrap_or_else(|e| e.into_inner()).0.iter_mut().flatten() { if s.acct == *acct && s.slot == seen + 1 && s.stop.is_none() { s.stop = Some("sale_seen"); n += 1; } }
        n
    }
    pub fn close(&self) { self.r.write().unwrap_or_else(|e| e.into_inner()).1 = true; }
    /// the sender: a try due at `now` while our clock is in slot `clock` (the tries of slot s leave in s - 1 and s); it is counted as sent. One a call, never
    /// waits: a busy lock = none this time. A try that is late is skipped over, not sent in a bunch
    pub fn take(&self, clock: u64, now: u64) -> Option<Shot> { self.take_n(clock, now, |_| None) }
    /// `take` with another number of tries for a slot (`n`: a send plan's, asked once, before the slot's first try; None: the shot's own), over the
    /// same stretch of time
    pub fn take_n(&self, clock: u64, now: u64, mut n: impl FnMut(&Shot) -> Option<u32>) -> Option<Shot> {
        let mut g = self.r.try_write().ok()?;
        if g.1 { return None; }
        for s in g.0.iter_mut().flatten() {
            if s.stop.is_some() || !(s.slot == clock || s.slot == clock + 1) || now < s.t0 { continue; }
            if s.sent == 0 { if let Some(k) = n(s).filter(|k| *k > 0 && *k != s.n) { s.gap = s.gap * s.n as u64 / k as u64; s.n = k; } }
            let due = ((now - s.t0) / s.gap.max(1)).min(u32::MAX as u64 - 1) as u32 + 1; // how many should be out by now
            if s.sent >= s.n || due <= s.sent { continue; }
            s.sent = s.sent.max((due - 1).min(s.n - 1)) + 1;
            return Some(*s);
        }
        None
    }
    /// the sender, right before it signs a try it took earlier in its pass: may a try for `slot` still go? A busy lock = no
    pub fn alive(&self, slot: u64) -> Option<&'static str> {
        let Ok(g) = self.r.try_read() else { return Some("sl1_busy") };
        if g.1 { return Some("sl1_ended"); }
        match g.0.iter().flatten().find(|s| s.slot == slot) { None => Some("sl1_ended"), Some(s) => s.stop.map(|_| "sl1_sale_seen") }
    }
    /// the newest coin-slot (the main loop's records)
    pub fn last(&self) -> Option<Shot> { self.r.read().unwrap_or_else(|e| e.into_inner()).0.iter().flatten().max_by_key(|s| s.slot).copied() }
    /// dip108: the most slots a coin-slot's tries here are good for beyond their own
    pub fn dl(&self) -> u64 { self.r.read().unwrap_or_else(|e| e.into_inner()).0.iter().flatten().map(|s| s.dl).max().unwrap_or(0) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn m(k: u8) -> Pk { [k; 32] }
    #[test]
    fn caps_hold_across_a_restart() {
        let dir = std::env::temp_dir().join(format!("sl1caps_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("r.sl1caps"); let f = f.to_str().unwrap();
        let _ = std::fs::remove_file(f);
        let k = CapKeys::default();
        let mut c = Caps::start(f).unwrap();
        assert_eq!((c.starts, c.fills, c.hit(&k)), (1, 0, None));
        for i in 0..58u8 { c.fill(&m(i), 250_000_000); assert!(c.result(&m(i), -1_000_000)); }
        c.failed(299_999_999); c.save(f).unwrap();
        // a position nobody told the caps of: a fill and its money
        let mut u = c.clone(); assert!(!u.result(&m(77), -240_000_000)); assert_eq!((u.fills, u.realized, u.lost() - c.lost()), (c.fills + 1, c.realized - 240_000_000, 240_000_000));
        // the engine dies with nothing open: the next one goes on where it stood
        let mut d = Caps::start(f).unwrap();
        assert_eq!((d.starts, d.fills, d.fees, d.realized, d.orphan), (2, 58, 299_999_999, -58_000_000, 0));
        assert!(d.hit(&k).is_none() && d.room(&k, 250_000_000));
        d.failed(1); assert_eq!(d.hit(&k).unwrap().0, "sl1_fee_cap");
        d.fees = 0; d.fill(&m(100), 250_000_000); d.save(f).unwrap();
        // it dies with a position open: all of it counts as lost
        let mut e = Caps::start(f).unwrap();
        assert_eq!((e.fills, e.orphan, e.open.len(), e.lost()), (59, 250_000_000, 0, 308_000_000));
        assert!(!e.room(&k, 250_000_000), "one more could go over the loss cap"); assert!(e.room(&k, 100_000_000));
        // (its result does not come back to this engine: no window of that name here)
        e.fill(&m(101), 100_000_000); assert_eq!(e.hit(&k).unwrap().0, "sl1_max_fills");
        e.fills = 5; e.result(&m(101), -192_000_000); assert_eq!(e.hit(&k).unwrap().0, "sl1_loss_cap");
        // a new run = a new journal = a new file
        assert_eq!(Caps::start(&format!("{f}2")).unwrap().fills, 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// no further buy fits under the loss cap: over, but only once nothing is open (its result can make room again)
    #[test]
    fn no_room_is_the_end_once_nothing_is_open() {
        let (k, x) = (CapKeys::default(), 250_000_000);
        let mut c = Caps { realized: -250_000_000, ..Default::default() };
        assert!(c.room(&k, x) && c.over(&k, x).is_none(), "0.25 lost, 0.25 more: exactly the cap");
        c.realized -= 1;
        let (w, t) = c.over(&k, x).unwrap(); assert!(w == "sl1_loss_cap" && t.contains("does not fit") && c.hit(&k).is_none(), "{t}");
        assert!(c.over(&k, 100_000_000).is_none(), "a smaller buy does");
        c.fill(&m(1), x); assert!(!c.room(&k, x) && c.over(&k, x).is_none(), "one is open: wait for its result");
        let mut d = c.clone(); assert!(d.result(&m(1), 1)); assert!(d.over(&k, x).is_none(), "a win of a lamport makes room");
        assert!(c.result(&m(1), 0)); assert_eq!(c.over(&k, x).unwrap().0, "sl1_loss_cap");
        // a cap that IS reached does not wait for an open position; what an engine before left open is lost, not open
        c.fill(&m(2), x); c.realized = -500_000_000; assert_eq!(c.over(&k, x), c.hit(&k));
        assert_eq!(Caps { orphan: 260_000_000, ..Default::default() }.over(&k, x).unwrap().0, "sl1_loss_cap");
        assert_eq!(Caps::default().over(&CapKeys { loss: 200_000_000, ..k }, x).unwrap().0, "sl1_loss_cap", "a buy larger than the cap: never");
    }
    /// dip109 THE LOSS CAP IN NUMBERS (BUILD.md), 0.49 a buy under a cap of 0.70: how far down one more buy still fits, and the worst the run can end at
    #[test]
    fn the_loss_cap_from_the_sum_and_from_the_peak() {
        const M: i64 = 1_000_000;
        let (sum, peak) = (CapKeys { loss: 700_000_000, ..Default::default() }, CapKeys { loss: 700_000_000, peak: true, ..Default::default() });
        // (won first, the rule) -> the last result at which one more buy fits; that buy lost whole
        for (top, k, last, worst) in [(0i64, &sum, -210i64, -700i64), (0, &peak, -210, -700), (450, &sum, -210, -700), (450, &peak, 240, -250)] {
            let x = 490_000_000u64;
            let mut c = Caps::default(); if top > 0 { c.fill(&m(1), x); c.result(&m(1), top * M); }
            c.fill(&m(2), x); c.result(&m(2), (last - top) * M);
            assert!(c.realized == last * M && c.best == top * M && c.room(k, x) && c.over(k, x).is_none(), "{top} {}: one more fits at {last}", k.peak);
            let mut d = c.clone(); d.fill(&m(3), 0); d.result(&m(3), -1); assert!(!d.room(k, x) && d.over(k, x).unwrap().0 == "sl1_loss_cap" && d.hit(k).is_none(), "a lamport less: over");
            c.fill(&m(4), x); assert!(c.over(k, x).is_none() && !c.room(k, 1)); c.result(&m(4), -(x as i64));
            assert_eq!((c.realized, c.hit(k).unwrap().0, c.gone(k)), (worst * M, "sl1_loss_cap", 700 * M), "the cap to the lamport, never more");
        }
        // the best point never goes down, never under zero; what an engine before left open is a loss, not a lower best point; "peak" is never looser than "sum"
        let mut c = Caps { orphan: 100, ..Default::default() }; c.result(&m(9), 60); assert_eq!((c.best, c.now(), c.gone(&peak)), (0, -40, 40));
        c.result(&m(9), 90); assert_eq!((c.best, c.gone(&peak), c.gone(&sum)), (50, 0, -50)); c.result(&m(9), -70); assert_eq!((c.best, c.gone(&peak), c.gone(&sum)), (50, 70, 20));
        for r in [-300i64, 0, 200, 700] { for b in [0i64, 200, 900] { let c = Caps { realized: r * M, best: b * M, ..Default::default() }; assert!(c.gone(&peak) >= c.gone(&sum)); } }
    }
    /// the best point in the file: only once the rule was asked for; a file without it is the old one to the letter; a damaged one is refused
    #[test]
    fn the_best_point_in_the_file() {
        let mut c = Caps { fills: 7, fees: 12, realized: 300, starts: 1, best: 450, ..Default::default() };
        let old = c.text(); assert!(!old.contains("best"));
        let p = Caps::parse(&old).unwrap(); assert_eq!((p.best, p.keep, p.text() == old), (300, false, true), "not known: where the run stands is the best that is known");
        assert_eq!(Caps::parse(&Caps { realized: -300, ..c.clone() }.text()).unwrap().best, 0);
        c.keep = true; let t = c.text(); assert!(t.contains("\nbest 450\n") && Caps::parse(&t).unwrap() == c);
        let end = |b: String| { let e = sum(&b); format!("{b}end {e:016x}\n") }; let body = t[..t.rfind("end ").unwrap()].to_string();
        assert_eq!(Caps::parse(&end(body.clone())).unwrap(), c);
        for bad in [body.replace("best 450", "best -1"), body.replace("best 450", "best x"), body.replace("best 450\n", "best 450\nbest 451\n")] { assert!(Caps::parse(&end(bad.clone())).is_err(), "{bad}"); }
        // a best point under the run's own result cannot be: the result is taken
        assert_eq!(Caps::parse(&end(body.replace("best 450", "best 10"))).unwrap().best, 300);
        let f = std::env::temp_dir().join(format!("sl1caps_b{}", std::process::id())); let f = f.to_str().unwrap();
        c.open.push((m(4), 100)); c.save(f).unwrap(); let d = Caps::start(f).unwrap(); assert_eq!((d.best, d.keep, d.now(), d.starts), (450, true, 200, 2)); std::fs::remove_file(f).unwrap();
    }
    /// a file that is there but not whole never starts at zero
    #[test]
    fn caps_damaged_is_refused() {
        let mut c = Caps { fills: 7, fees: 12, realized: -3, starts: 1, open: vec![(m(4), 9)], orphan: 0, ..Default::default() };
        assert_eq!(Caps::parse(&c.text()).unwrap(), c);
        c.realized = 5; let t = c.text();
        for n in 0..t.len() - 1 { assert!(Caps::parse(&t[..n]).is_err(), "cut at {n}"); }
        for (a, b) in [("fills 7", "fills 1"), ("open ", "opex "), ("sl1caps 1", "sl1caps 2")] { assert!(Caps::parse(&t.replace(a, b)).is_err()); }
        let dir = std::env::temp_dir().join(format!("sl1caps_d{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("x"); std::fs::write(&f, &t[..20]).unwrap();
        assert!(Caps::start(f.to_str().unwrap()).is_err() && std::fs::read_to_string(&f).unwrap() == t[..20], "and it is not written over");
        assert!(Caps::start(dir.to_str().unwrap()).is_err() && Caps::start("/nonexistent/x").is_err(), "a place it cannot write: no live");
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// as the paper's `hold`: the sale lands 3 slots behind the last buy, 25 behind ours at most
    #[test]
    fn exit_after_two_quiet_slots() {
        let mut q = Quiet::new(100, 2, 25);
        assert_eq!((q.due(101), q.due(102), q.due(103)), (None, None, Some("sl1-quiet")));
        q.buy(102); assert_eq!((q.due(104), q.due(105)), (None, Some("sl1-quiet")));
        q.buy(101); assert_eq!(q.last, 102);
        for s in 103..130 { q.buy(s); if s < 125 { assert_eq!(q.due(s), None); } else { assert_eq!(q.due(s), Some("sl1-cap")); } }
    }
    #[test]
    fn shots() {
        let s = Shot { slot: 500, min_out: 9, acct: m(1), b: 5, lim: 0.0, t0: 1_000, gap: 10, n: 8, sent: 0, stop: None, dl: 0 };
        let w = Shots::default();
        assert!(!w.put(Shot { b: 0, ..s }) && !w.put(Shot { min_out: 0, ..s }) && !w.put(Shot { acct: [0; 32], ..s }) && !w.put(Shot { n: 0, ..s }));
        assert!(w.take(499, 5_000).is_none());
        assert!(w.put(s) && !w.put(s), "a slot once");
        // 8 tries, 10 ns apart, in slots 499 and 500 only
        assert!(w.take(499, 999).is_none() && w.take(498, 1_000).is_none() && w.take(501, 1_000).is_none());
        let t: Vec<u64> = (990..1_200).filter(|t| w.take(499, *t).is_some()).collect();
        assert_eq!(t, (0..8).map(|i| 1_000 + 10 * i).collect::<Vec<_>>());
        // a sender that comes late sends one, not all it missed
        assert!(w.put(Shot { slot: 501, ..s }));
        assert_eq!((w.take(500, 1_035).unwrap().sent, w.take(500, 1_035).is_none(), w.take(500, 1_040).unwrap().sent), (4, true, 5));
        assert!(w.take(500, 9_000).is_some_and(|x| x.sent == 8) && w.take(500, 9_999).is_none());
        // a plan's number of tries: the same stretch of time, another step; a plan that asks for the shot's own number changes nothing
        assert!(w.put(Shot { slot: 506, ..s }) && w.put(Shot { slot: 507, ..s }));
        let t: Vec<u64> = (990..1_200).filter(|t| w.take_n(505, *t, |s| (s.slot == 506).then_some(16)).is_some()).collect();
        assert_eq!(t, (0..16).map(|i| 1_000 + 5 * i).collect::<Vec<_>>());
        assert!(w.take_n(505, 5_000, |_| panic!("asked once a slot, before its first try")).is_none());
        let t: Vec<u64> = (990..1_200).filter(|t| w.take_n(506, *t, |s| (s.slot == 507).then_some(8)).is_some_and(|x| x.slot == 507)).collect();
        assert_eq!(t, (0..8).map(|i| 1_000 + 10 * i).collect::<Vec<_>>());
        assert_eq!((w.alive(507), w.alive(508), w.last().unwrap().slot), (None, Some("sl1_ended"), 507));
        let w = Shots::default();
        // his sale in 502 stops 502 and 503, somebody else's nothing; a closed window sends nothing and takes nothing
        for i in 502..505 { assert!(w.put(Shot { slot: i, ..s })); }
        assert_eq!((w.sale(&m(2), 502), w.sale(&m(1), 502), w.sale(&m(1), 502)), (0, 2, 0));
        assert!(w.take(502, 1_000).is_none() && w.take(503, 1_000).is_some_and(|x| x.slot == 504));
        assert_eq!((w.alive(502), w.alive(504)), (Some("sl1_sale_seen"), None));
        w.close();
        assert!(w.alive(504) == Some("sl1_ended") && w.take(503, 2_000).is_none() && !w.put(Shot { slot: 505, ..s }));
        // a busy lock: none this time
        let w = Shots::default(); w.put(s); let g = w.r.read().unwrap(); assert!(w.take(500, 2_000).is_none()); drop(g); assert!(w.take(500, 2_000).is_some());
        // dip109 (review 108): tries good for a slot longer are still not taken in that slot: the clock in s + 1 = nothing leaves, with and without the longer deadline
        for dl in [0u64, 1] {
            let w = Shots::default(); let z = Shot { slot: 600, t0: 1_000, gap: 10, n: 8, sent: 0, stop: None, dl, ..s };
            assert!(w.put(z)); assert!(w.take(599, 1_000).is_some() && w.take(600, 1_010).is_some()); assert_eq!((w.take(601, 1_020), w.take(602, 1_030)), (None, None), "dl {dl}");
            assert!(w.take(600, 1_040).is_some(), "(it was the clock, nothing else)");
        }
    }
}
