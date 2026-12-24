//! dip99: WHO STILL DELIVERS. With a second executed stream one company can go silent and the engine goes on; somebody has to be told. The
//! pure state machine (times passed in, no I/O), asked by the event loop every 20 ms or more. It exists only with two or more enabled
//! executed (yellowstone-tx) feeds: with one, nothing changes (the FEED-STALL watchdog of dip43 tells of a silent executed feed).
//!   company_silent  every stream of one company silent > SILENT_MS while another company still delivers
//!   backup_only     the MAIN executed stream (the first one listed) silent, a backup delivers: the engine runs on the backup alone
//!   exec_none       no executed stream delivers: the engine is blind (it trades nothing new; what it does with an open position: BUILD.md)
//!   backup_silent   the main stream is fine, a backup is not there (a stream that never delivered counts from GRACE_MS after the start)
//! A company = the last two labels of the feed's host (constant-k.com, erpc.global); a raw UDP feed is a company of its own. An executed stream
//! that delivers only incomplete copies (merge.rs) counts as silent.
//! The chain itself pauses now and then (14 Dec: 15 pauses of 1.5 to 2 s in a day, every stream silent at once). "Still delivers" therefore means a
//! message more than NEWER_MS after the silent one's last; and while NOTHING delivers, exec_none is written down at once but told only
//! after ALL_DEAD_MS (then it is our own line, or a long halt).
//! ALERTS: one per episode at its start and one at its end; the same kind again within AGAIN_MS waits, and is sent if it still lasts then. A
//! company whose silence IS the main executed stream's is told once (backup_only / exec_none names it); the records have both.
use crate::config::{Feed, FeedKind};

pub const SILENT_MS: u64 = 1_500;
pub const GRACE_MS: u64 = 10_000;
pub const AGAIN_MS: u64 = 60_000;
pub const NEWER_MS: u64 = 500;
pub const ALL_DEAD_MS: u64 = 5_000;
const MS: u64 = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Company, BackupOnly, ExecNone, BackupSilent }
impl Kind {
    pub fn s(self) -> &'static str { match self { Kind::Company => "company_silent", Kind::BackupOnly => "backup_only", Kind::ExecNone => "exec_none", Kind::BackupSilent => "backup_silent" } }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ev {
    pub start: bool,
    pub kind: Kind,
    /// the company / the stream it is about
    pub who: String,
    /// the silent streams, the streams that deliver
    pub silent: Vec<String>,
    pub alive: Vec<String>,
    /// the executed stream the engine runs on now (None: none)
    pub exec: Option<String>,
    pub silent_ms: u64,
    /// an end: how long the silence was, from the last message before it
    pub dur_ms: u64,
    /// tell the owner now; false: the record only
    pub alert: bool,
    /// a start told late (it began within AGAIN_MS of the last one): no second record
    pub late: bool,
}

#[derive(Clone, Default, Debug)]
struct Ep { open: bool, since: u64, told: bool, last_told: u64 }

struct F { name: String, company: usize, exec: bool }

pub struct Watch { f: Vec<F>, companies: Vec<String>, main: usize, t0: u64, co: Vec<Ep>, bk: Vec<Ep>, only: Ep, none: Ep, pub episodes: u64 }

/// "https://grpc-ams1.erpc.global:443/x" -> "erpc.global"; an address of numbers stays whole; no url: the feed's name
pub fn company(f: &Feed) -> String {
    let Some(u) = f.url.as_deref() else { return f.name.clone() };
    let h = u.split_once("://").map_or(u, |x| x.1);
    let h = h.split(['/', '?']).next().unwrap_or(h);
    let h = h.rsplit_once('@').map_or(h, |x| x.1);
    let h = h.rsplit_once(':').filter(|x| x.1.chars().all(|c| c.is_ascii_digit())).map_or(h, |x| x.0).to_ascii_lowercase();
    let v: Vec<&str> = h.split('.').collect();
    if v.len() < 2 || v[v.len() - 1].chars().all(|c| c.is_ascii_digit()) { return h; }
    v[v.len() - 2..].join(".")
}

impl Watch {
    /// `feeds`: the config's list (index = the enabled feeds' order, as `feeds::start`); `now`: ns, the clock of the feeds' last messages
    pub fn new(feeds: &[Feed], now: u64) -> Option<Watch> {
        let on: Vec<&Feed> = feeds.iter().filter(|f| f.enabled).collect();
        let ex: Vec<usize> = (0..on.len()).filter(|&i| on[i].kind == FeedKind::YellowstoneTx).collect();
        if ex.len() < 2 { return None; }
        let mut companies: Vec<String> = Vec::new();
        let f = on.iter().map(|f| {
            let c = company(f);
            let k = companies.iter().position(|x| *x == c).unwrap_or_else(|| { companies.push(c); companies.len() - 1 });
            F { name: f.name.clone(), company: k, exec: f.kind == FeedKind::YellowstoneTx }
        }).collect::<Vec<_>>();
        Some(Watch { main: ex[0], t0: now, co: vec![Ep::default(); companies.len()], bk: vec![Ep::default(); f.len()], f, companies, only: Ep::default(), none: Ep::default(), episodes: 0 })
    }
    pub fn desc(&self) -> String {
        let c = |k: usize| self.f.iter().filter(|x| x.company == k).map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ");
        format!("EXECUTED STREAMS (dip99): {} is the main one, backup {}: every transaction once, whichever brings it first | silent > {SILENT_MS} ms = a presend_live_feed_stall record and an alert | companies: {}", self.f[self.main].name,
            self.f.iter().enumerate().filter(|(i, x)| x.exec && *i != self.main).map(|(_, x)| x.name.as_str()).collect::<Vec<_>>().join(", "),
            self.companies.iter().enumerate().map(|(k, n)| format!("{n} ({})", c(k))).collect::<Vec<_>>().join(", "))
    }

    /// `last(i)`: when feed i last delivered (ns, 0 = never; an executed stream: its last complete copy)
    pub fn check(&mut self, now: u64, last: &dyn Fn(usize) -> u64) -> Vec<Ev> {
        let at: Vec<u64> = (0..self.f.len()).map(|i| last(i)).map(|t| if t == 0 { self.t0 + (GRACE_MS - SILENT_MS) * MS } else { t }).collect();
        let age = |i: usize| now.saturating_sub(at[i]) / MS;
        let ok: Vec<bool> = (0..self.f.len()).map(|i| age(i) <= SILENT_MS).collect();
        let main_ok = ok[self.main];
        let exec = if main_ok { Some(self.main) } else { (0..self.f.len()).find(|&i| self.f[i].exec && ok[i]) };
        let co_ok: Vec<bool> = (0..self.companies.len()).map(|c| (0..self.f.len()).any(|i| self.f[i].company == c && ok[i])).collect();
        let any_ok = ok.iter().any(|x| *x);
        // somebody (of `f`) delivers, and has gone on after `t`
        let goes_on = |f: &dyn Fn(usize) -> bool, t: u64| (0..self.f.len()).any(|i| f(i) && ok[i] && at[i] > t + NEWER_MS * MS);
        let names = |f: &dyn Fn(usize) -> bool| (0..self.f.len()).filter(|&i| f(i)).map(|i| self.f[i].name.clone()).collect::<Vec<_>>();
        let (silent, alive) = (names(&|i| !ok[i]), names(&|i| ok[i]));
        let exec_name = exec.map(|i| self.f[i].name.clone());
        let newest = |f: &dyn Fn(usize) -> bool| (0..self.f.len()).filter(|&i| f(i)).map(|i| at[i]).max().unwrap_or(now);
        let main_co = self.f[self.main].company;
        let mut out = Vec::new();
        let mut n = 0u64;
        // (kind, who, on, the silence's begin, may it be told)
        let mut one = |ep: &mut Ep, kind: Kind, who: &str, on: bool, since: u64, tell: bool| {
            let ev = |start: bool, since: u64, alert: bool, late: bool| Ev { start, kind, who: who.to_string(), silent: silent.clone(), alive: alive.clone(), exec: exec_name.clone(),
                silent_ms: if start { now.saturating_sub(since) / MS } else { 0 }, dur_ms: if start { 0 } else { now.saturating_sub(since) / MS }, alert, late };
            let may = |ep: &Ep| tell && (ep.last_told == 0 || now >= ep.last_told + AGAIN_MS * MS);
            if on && !ep.open {
                n += 1;
                let a = may(ep);
                (ep.open, ep.since, ep.told) = (true, since, a);
                if a { ep.last_told = now; }
                out.push(ev(true, since, a, false));
            } else if on && !ep.told && may(ep) {
                (ep.told, ep.last_told) = (true, now);
                out.push(ev(true, ep.since, true, true));
            } else if !on && ep.open {
                out.push(ev(false, ep.since, ep.told, false));
                (ep.open, ep.told) = (false, false);
            }
        };
        // no executed stream at all goes first: it ends "the backup alone"
        let ex_all = |i: usize| self.f[i].exec;
        one(&mut self.none, Kind::ExecNone, &self.f[self.main].name, exec.is_none(), newest(&ex_all), any_ok || now > newest(&|_| true) + ALL_DEAD_MS * MS);
        let only = !main_ok && exec.is_some() && (self.only.open || goes_on(&ex_all, at[self.main]));
        one(&mut self.only, Kind::BackupOnly, &self.f[self.main].name, only, at[self.main], true);
        for c in 0..self.companies.len() {
            // silent only counts against somebody who delivers; an open episode ends with the company's own next message
            let on = !co_ok[c] && (self.co[c].open || goes_on(&|i| self.f[i].company != c, newest(&|i| self.f[i].company == c)));
            let same = c == main_co && !main_ok;
            one(&mut self.co[c], Kind::Company, &self.companies[c], on, newest(&|i| self.f[i].company == c), !same);
        }
        for i in 0..self.f.len() {
            if !self.f[i].exec || i == self.main { continue; }
            let on = !ok[i] && main_ok && (self.bk[i].open || goes_on(&|j| j == self.main, at[i]));
            let told = self.co[self.f[i].company].open;
            one(&mut self.bk[i], Kind::BackupSilent, &self.f[i].name, on, at[i], !told);
        }
        self.episodes += n;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn feed(name: &str, kind: &str, url: Option<&str>, on: bool) -> Feed {
        let u = url.map(|u| format!("url = \"{u}\"\n")).unwrap_or_default();
        toml::from_str(&format!("name = \"{name}\"\nkind = \"{kind}\"\nenabled = {on}\n{u}")).unwrap()
    }
    pub fn ams(backup: bool, fra: bool) -> Vec<Feed> {
        let mut v = vec![feed("kaldera", "yellowstone-deshred", Some("https://kaldera-amsterdam.constant-k.com:8443"), true), feed("turbo-kaldera", "yellowstone-deshred", Some("https://turbo-kaldera-amsterdam.constant-k.com:443"), true),
            feed("kaldera-tx", "yellowstone-tx", Some("https://kaldera-amsterdam.constant-k.com:8443"), true), feed("erpc", "jito-entries", Some("https://shreds-ams1.erpc.global"), true),
            feed("erpc-grpc-ams", "yellowstone-tx", Some("https://grpc-ams1.erpc.global"), backup)];
        if fra { v.push(feed("kaldera-fra", "yellowstone-deshred", Some("https://kaldera-frankfurt.constant-k.com:8443"), true)); }
        v
    }
    fn ev(v: &[Ev]) -> Vec<(bool, &'static str, String, bool)> { v.iter().map(|e| (e.start, e.kind.s(), e.who.clone(), e.alert)).collect() }

    #[test]
    fn companies_and_when_it_exists() {
        let f = ams(true, true);
        assert_eq!(f.iter().map(company).collect::<Vec<_>>(), ["constant-k.com", "constant-k.com", "constant-k.com", "erpc.global", "erpc.global", "constant-k.com"]);
        assert_eq!([("http://10.1.2.3:8080/x", "10.1.2.3"), ("grpc.a.b.c", "b.c"), ("https://key@Host.Name.IO:1/p?q=1", "name.io"), ("http://localhost:1", "localhost")].map(|(u, w)| (company(&feed("x", "yellowstone-tx", Some(u), true)), w.to_string())).iter().filter(|(a, b)| a != b).count(), 0);
        assert_eq!(company(&feed("astralane-shreds", "udp", None, true)), "astralane-shreds");
        // today's config, also with a second shred location: no watch
        assert!(Watch::new(&ams(false, false), 1).is_none() && Watch::new(&ams(false, true), 1).is_none());
        let w = Watch::new(&f, 1).unwrap();
        assert_eq!((w.f[w.main].name.as_str(), w.companies.len()), ("kaldera-tx", 2));
        println!("{}", w.desc());
    }

    /// 24 Dec: all of one company dies for 69 s, the other one goes on: one alert at the start, one at the end, both records with both kinds
    #[test]
    fn the_outage_of_24_dec() {
        let mut w = Watch::new(&ams(true, true), 1_000 * MS).unwrap();
        let mut got: Vec<(u64, Ev)> = Vec::new();
        let (die, back) = (100_000u64, 169_273u64);
        let mut t = 1_000u64;
        while t < 200_000 {
            let last = |i: usize| -> u64 { let ck = i != 3 && i != 4; let x = if ck && t >= die && t < back { die } else { t }; if t < 1_200 { 0 } else { x * MS } };
            for e in w.check(t * MS, &last) { got.push((t, e)); }
            t += 20;
        }
        let v: Vec<Ev> = got.iter().map(|x| x.1.clone()).collect();
        assert_eq!(ev(&v), [(true, "backup_only", "kaldera-tx".into(), true), (true, "company_silent", "constant-k.com".into(), false), (false, "backup_only", "kaldera-tx".into(), true), (false, "company_silent", "constant-k.com".into(), false)]);
        assert_eq!((got[0].0, got[2].0), (die + 1_520, 169_280), "told 1.5 s after the last message, and at the first message back");
        assert_eq!((v[0].silent_ms, v[0].exec.as_deref(), v[0].alive.join(","), v[0].silent.len()), (1_520, Some("erpc-grpc-ams"), "erpc,erpc-grpc-ams".to_string(), 4));
        assert_eq!((v[2].dur_ms, v[2].exec.as_deref(), v[2].silent.len()), (69_280, Some("kaldera-tx"), 0));
    }

    #[test]
    fn the_other_states() {
        let mut w = Watch::new(&ams(true, false), 1_000 * MS).unwrap();
        // ages in ms per feed: kaldera, turbo, kaldera-tx, erpc, erpc-grpc-ams (u64::MAX: never)
        let mut go = |t: u64, a: [u64; 5]| -> Vec<Ev> { w.check(t * MS, &|i| if a[i] == u64::MAX { 0 } else { (t - a[i]) * MS }) };
        assert!(go(1_020, [u64::MAX; 5]).is_empty(), "the start: nothing is judged yet");
        // the backup never comes up: after the grace, a warning
        assert!(go(10_900, [1, 1, 1, 1, u64::MAX]).is_empty());
        let e = go(11_100, [1, 1, 1, 1, u64::MAX]);
        assert_eq!(ev(&e), [(true, "backup_silent", "erpc-grpc-ams".into(), true)]);
        assert_eq!(e[0].exec.as_deref(), Some("kaldera-tx"));
        assert_eq!(ev(&go(12_000, [1, 1, 1, 1, 5])), [(false, "backup_silent", "erpc-grpc-ams".into(), true)]);
        // only the main executed stream dies, its shreds go on: no company episode
        assert_eq!(ev(&go(20_000, [1, 1, 1_600, 1, 5])), [(true, "backup_only", "kaldera-tx".into(), true)]);
        // then the backup too: blind
        let e = go(21_000, [1, 1, 2_600, 1, 1_600]);
        assert_eq!(ev(&e), [(true, "exec_none", "kaldera-tx".into(), true), (false, "backup_only", "kaldera-tx".into(), true)]);
        assert_eq!((e[0].exec.clone(), e[0].silent.join(",")), (None, "kaldera-tx,erpc-grpc-ams".to_string()));
        assert_eq!(ev(&go(22_000, [1, 1, 3, 1, 5])), [(false, "exec_none", "kaldera-tx".into(), true)]);
        // again 3 s later: within the minute the record comes, the alert waits; over before the minute: nobody is told
        assert_eq!(ev(&go(25_000, [1, 1, 1_600, 1, 5])), [(true, "backup_only", "kaldera-tx".into(), false)]);
        assert_eq!(ev(&go(26_000, [1, 1, 3, 1, 5])), [(false, "backup_only", "kaldera-tx".into(), false)]);
        // ... still on after the minute: told then, without a second record
        assert_eq!(ev(&go(30_000, [1, 1, 1_600, 1, 5])), [(true, "backup_only", "kaldera-tx".into(), false)]);
        assert!(go(79_900, [1, 1, 51_500, 1, 5]).is_empty());
        let e = go(80_100, [1, 1, 51_700, 1, 5]);
        assert_eq!((ev(&e), e[0].late, e[0].silent_ms), (vec![(true, "backup_only", "kaldera-tx".into(), true)], true, 51_700));
        assert_eq!(ev(&go(90_000, [1, 1, 3, 1, 5])), [(false, "backup_only", "kaldera-tx".into(), true)]);
        // the backup's whole company dies: told once, by the company
        assert_eq!(ev(&go(300_000, [1, 1, 3, 1_600, 1_700])), [(true, "company_silent", "erpc.global".into(), true), (true, "backup_silent", "erpc-grpc-ams".into(), false)]);
        assert_eq!(ev(&go(302_000, [1, 1, 3, 1, 1])), [(false, "company_silent", "erpc.global".into(), true), (false, "backup_silent", "erpc-grpc-ams".into(), false)]);
        // everything silent: the chain pauses, or our own line is dead: no company is blamed, not even while the last streams go silent one after the
        // other (every one of these ages is of the same last moment); written down at once, told after 5 s
        assert!(go(400_000, [1_600, 1_600, 1_502, 1_499, 1_498]).is_empty());
        assert_eq!(ev(&go(400_020, [1_620, 1_620, 1_522, 1_519, 1_518])), [(true, "exec_none", "kaldera-tx".into(), false)]);
        assert!(go(403_000, [4_600, 4_600, 4_502, 4_499, 4_498]).is_empty());
        let e = go(403_600, [5_200, 5_200, 5_102, 5_099, 5_098]);
        assert_eq!((ev(&e), e[0].late), (vec![(true, "exec_none", "kaldera-tx".into(), true)], true));
        assert_eq!(ev(&go(404_000, [1, 1, 3, 1, 5])), [(false, "exec_none", "kaldera-tx".into(), true)]);
        // ... a short pause: nobody is told, neither at its start nor at its end
        assert_eq!(ev(&go(500_000, [2_000; 5])), [(true, "exec_none", "kaldera-tx".into(), false)]);
        assert_eq!(ev(&go(500_300, [1, 1, 3, 1, 5])), [(false, "exec_none", "kaldera-tx".into(), false)]);
    }
}
