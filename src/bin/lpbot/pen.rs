// WHAT THIS PROGRAM WRITES AND SAYS. A disk that is full, read-only or stuck, a terminal that was closed, a second start with the same wallet: none
// of them may touch the way out of an open deposit. So the main loop never writes to a file or a terminal itself: it hands everything to the
// threads here, which cannot end it, and hears from them when something could not be written.
use crate::live::{note_stopped, write_ledger, write_stopped};
use crate::watch::write_file;
use anyhow::{bail, Result};
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

enum Ink { Line(String), Status(String), Ledger(Value, Option<u64>), Exits(Vec<Value>), Grads(String), Stopped(String), Note(String) }
#[derive(Clone, Debug, PartialEq)]
pub enum News { /** the ledger with this number is on the disk */ Safe(u64), /** something could not be written, and what */ Bad(String) }
/// how long the disk may take for one round before it counts as broken
const STUCK: Duration = Duration::from_secs(5);
/// more than this of the journal is not kept in memory while the disk refuses it
const OWED: usize = 32 << 20;

/// the hand that writes the files of one test's folder
pub struct Pen { tx: Option<crossbeam_channel::Sender<Ink>>, back: crossbeam_channel::Receiver<News>, end: crossbeam_channel::Receiver<Vec<String>>, busy: Arc<AtomicU64>, said: bool, n: u64 }
/// milliseconds since the program began
fn ms() -> u64 { static T: LazyLock<Instant> = LazyLock::new(Instant::now); T.elapsed().as_millis() as u64 + 1 }
#[derive(Default)]
struct Work { dir: PathBuf, j: String, torn: bool, exits: String, xtorn: bool, grads: String, ledger: Option<(Value, Option<u64>)>, stopped: Option<String>, note: Option<String>, status: Option<String> }
/// append, and the next try starts on a line of its own when this one broke off in the middle
fn append(p: &Path, text: &mut String, torn: &mut bool, sync: bool) -> Result<()> {
    if text.is_empty() { return Ok(()); }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(p)?;
    if *torn { f.write_all(b"\n")?; }
    *torn = true;
    f.write_all(text.as_bytes())?;
    if sync { f.sync_all()?; }
    *torn = false;
    text.clear();
    Ok(())
}
impl Work {
    fn take(&mut self, i: Ink) {
        match i {
            Ink::Line(l) => { if self.j.len() > OWED { self.j.clear(); self.j.push_str("{\"ev\":\"lines lost: the disk took nothing for too long\"}\n"); } self.j.push_str(&l); self.j.push('\n'); }
            Ink::Status(s) => self.status = Some(s),
            Ink::Ledger(v, id) => { let old = self.ledger.take().and_then(|l| l.1); self.ledger = Some((v, id.or(old))); }
            Ink::Exits(v) => for x in v { self.exits.push_str(&x.to_string()); self.exits.push('\n'); },
            Ink::Grads(g) => self.grads.push_str(&g),
            Ink::Stopped(w) => { self.stopped.get_or_insert(w); }
            Ink::Note(w) => self.note = Some(w),
        }
    }
    /// everything that is owed, the count and the reason of a stop first -> what the disk did not take
    fn round(&mut self, back: &crossbeam_channel::Sender<News>) -> Vec<String> {
        let mut bad = Vec::new();
        let d = &self.dir;
        let mut say = |what: &str, r: Result<()>| -> bool { if let Err(e) = &r { bad.push(format!("{what}: {e:#}")); } r.is_ok() };
        if let Some((v, id)) = &self.ledger { if say("ledger.json", write_ledger(d, v, id.is_some())) { if let Some(id) = id { let _ = back.send(News::Safe(*id)); } self.ledger = None; } }
        if let Some(w) = &self.stopped { if say(crate::record::STOPPED, write_stopped(d, w)) { self.stopped = None; } }
        if let Some(w) = self.note.as_ref().filter(|_| self.stopped.is_none()) { if say(crate::record::STOPPED, note_stopped(d, w)) { self.note = None; } }
        say("exits.jsonl", append(&d.join("exits.jsonl"), &mut self.exits, &mut self.xtorn, true));
        say("journal.jsonl", append(&d.join("journal.jsonl"), &mut self.j, &mut self.torn, false));
        say("grads.jsonl", append(&d.join("grads.jsonl"), &mut self.grads, &mut false, false));
        if let Some(s) = self.status.take() { say("status.txt", write_file(&d.join("status.txt"), &s)); }
        bad
    }
}
impl Pen {
    pub fn new(dir: &Path) -> Result<Pen> {
        let ((tx, rx), (btx, back), (etx, end)) = (crossbeam_channel::unbounded::<Ink>(), crossbeam_channel::unbounded(), crossbeam_channel::bounded(1));
        let busy = Arc::new(AtomicU64::new(0));
        let (mut w, b) = (Work { dir: dir.to_path_buf(), ..Default::default() }, busy.clone());
        std::thread::Builder::new().name("lppen".into()).spawn(move || {
            let mut open = true;
            let mut owe = false;
            while open {
                match rx.recv_timeout(Duration::from_secs(1)) { Ok(i) => w.take(i), Err(crossbeam_channel::RecvTimeoutError::Timeout) => if !owe { continue }, Err(_) => open = false }
                while let Ok(i) = rx.try_recv() { w.take(i); }
                b.store(ms(), Relaxed);
                let bad = w.round(&btx);
                b.store(0, Relaxed);
                owe = !bad.is_empty();
                if owe { let _ = btx.send(News::Bad(bad.join("; "))); std::thread::sleep(Duration::from_millis(100)); }
            }
            // the last tries; what stays unwritten is told to whoever ends the program
            for _ in 0..5 { if w.round(&btx).is_empty() { break; } std::thread::sleep(Duration::from_millis(200)); }
            let mut left = Vec::new();
            if let Some((v, _)) = &w.ledger { left.push(format!("ledger.json: {v}")); }
            if let Some(s) = &w.stopped { left.push(format!("{}: {s}", crate::record::STOPPED)); }
            if !w.exits.is_empty() { left.push(format!("exits.jsonl: {}", w.exits.trim_end())); }
            let _ = etx.send(left);
        })?;
        Ok(Pen { tx: Some(tx), back, end, busy, said: false, n: 0 })
    }
    fn give(&self, i: Ink) { if let Some(t) = &self.tx { let _ = t.send(i); } }
    pub fn line(&self, v: &Value) { self.give(Ink::Line(v.to_string())); }
    pub fn status(&self, s: String) { self.give(Ink::Status(s)); }
    pub fn exits(&self, v: Vec<Value>) { if !v.is_empty() { self.give(Ink::Exits(v)); } }
    pub fn grads(&self, s: String) { if !s.is_empty() { self.give(Ink::Grads(s)); } }
    pub fn stopped(&self, why: &str) { self.give(Ink::Stopped(why.into())); }
    /// a word more in the file of `stopped`, if there is one
    pub fn note(&self, w: &str) { self.give(Ink::Note(w.into())); }
    pub fn ledger(&self, v: Value) { self.give(Ink::Ledger(v, None)); }
    /// to the disk itself, not only to the system's memory; `News::Safe` with this number says when it is there
    pub fn ledger_safe(&mut self, v: Value) -> u64 { self.n += 1; self.give(Ink::Ledger(v, Some(self.n))); self.n }
    /// what happened since the last call; a disk that does not answer at all is news too (once)
    pub fn news(&mut self) -> Vec<News> {
        let mut v: Vec<News> = self.back.try_iter().collect();
        let b = self.busy.load(Relaxed);
        if b > 0 && ms().saturating_sub(b) > STUCK.as_millis() as u64 { if !self.said { self.said = true; v.push(News::Bad(format!("the disk has not answered for {} seconds", STUCK.as_secs()))); } } else { self.said = false; }
        v
    }
    /// the end: everything written, or what could not be (after ten seconds nobody waits for a stuck disk any more)
    pub fn close(mut self) -> Vec<String> { self.tx = None; self.end.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| vec!["the disk does not answer: the last lines of all files".into()]) }
}

/// THE MOUTH. Every word this program or a library in it prints goes into a pipe; one thread always empties it, a second one passes the words on to
/// the terminal or the file behind it and does not care whether that still works. Without it a closed terminal or a full disk behind `> log` ends the
/// thread that prints, and a terminal somebody halted with Ctrl-S holds it for ever
pub struct Mouth { old: Vec<(i32, i32)>, end: Vec<crossbeam_channel::Receiver<()>> }
impl Mouth {
    pub fn open() -> Mouth {
        let mut m = Mouth { old: Vec::new(), end: Vec::new() };
        for fd in [1, 2] {
            let mut p = [0i32; 2];
            // Safety: plain descriptors of this process; every one that is not handed to a thread is closed here
            unsafe {
                let old = libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3);
                if old < 0 { continue; }
                if libc::pipe2(p.as_mut_ptr(), libc::O_CLOEXEC) != 0 { libc::close(old); continue; }
                let ((words, say), (tx, rx), r) = (crossbeam_channel::bounded::<Vec<u8>>(4096), crossbeam_channel::bounded(1), p[0]);
                let a = std::thread::Builder::new().name("lpmouth".into()).spawn(move || {
                    let mut b = [0u8; 4096];
                    loop {
                        let n = libc::read(r, b.as_mut_ptr() as *mut _, b.len());
                        if n < 0 && *libc::__errno_location() == libc::EINTR { continue; }
                        if n <= 0 { break; }
                        let _ = words.try_send(b[..n as usize].to_vec()); // nobody takes them: they are lost, and nothing waits
                    }
                    libc::close(r);
                });
                let b = std::thread::Builder::new().name("lpwords".into()).spawn(move || {
                    for w in say { let mut o = 0; while o < w.len() { let k = libc::write(old, w[o..].as_ptr() as *const _, w.len() - o); if k <= 0 { break; } o += k as usize; } }
                    let _ = tx.send(());
                });
                if a.is_ok() && b.is_ok() && libc::dup2(p[1], fd) >= 0 { m.old.push((fd, old)); m.end.push(rx); }
                libc::close(p[1]);
            }
        }
        m
    }
}
impl Drop for Mouth {
    fn drop(&mut self) {
        let _ = std::io::stdout().flush();
        for (fd, old) in &self.old { unsafe { libc::dup2(*old, *fd); } } // the pipe's last writer is gone: its thread ends
        for e in &self.end { let _ = e.recv_timeout(Duration::from_secs(2)); }
    }
}

/// ONE PROGRAM A WALLET ON THIS MACHINE, whatever folder it was given: a name in the kernel that lives as long as the program does, needs no disk and
/// leaves nothing behind after a crash. (Two machines, or two containers with a network of their own, do not see each other)
pub struct Only(#[allow(dead_code)] std::os::unix::net::UnixListener);
pub fn only(wallet: &str) -> Result<Only> {
    use std::os::linux::net::SocketAddrExt;
    let a = std::os::unix::net::SocketAddr::from_abstract_name(format!("lpbot-{wallet}"))?;
    match std::os::unix::net::UnixListener::bind_addr(&a) {
        Ok(l) => Ok(Only(l)),
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => bail!("another lpbot is RUNNING with this wallet on this machine: two would sell each other's deposits and count twice"),
        Err(e) => bail!("the lock for this wallet cannot be taken: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn dir(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("lppen_{n}_{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); d }
    fn until(p: &mut Pen, f: impl Fn(&News) -> bool) -> Vec<News> { let t = Instant::now(); let mut v = Vec::new(); while t.elapsed() < Duration::from_secs(8) { v.extend(p.news()); if v.iter().any(&f) { return v; } std::thread::sleep(Duration::from_millis(10)); } panic!("{v:?}") }
    /// a folder that takes nothing: every kind of file fails, the news says so, nothing is lost once the folder is there again
    #[test]
    fn lp_pen_on_a_disk_that_refuses() {
        let d = dir("refuse");
        let sub = d.join("gone"); // does not exist: every write fails
        let mut p = Pen::new(&sub).unwrap();
        p.line(&json!({"n": 1})); p.exits(vec![json!({"pool": "a"})]); p.stopped("why"); p.status("s".into()); p.grads("g\n".into());
        let id = p.ledger_safe(json!({"realized": -5}));
        let v = until(&mut p, |n| matches!(n, News::Bad(_)));
        let t = format!("{v:?}"); for f in ["ledger.json", "STOPPED_FOR_GOOD.txt", "exits.jsonl", "journal.jsonl", "grads.jsonl", "status.txt"] { assert!(t.contains(f), "{t}"); }
        assert!(!v.contains(&News::Safe(id)));
        p.line(&json!({"n": 2}));
        std::fs::create_dir_all(&sub).unwrap();
        until(&mut p, |n| *n == News::Safe(id));
        assert!(p.close().is_empty());
        assert_eq!(std::fs::read_to_string(sub.join("journal.jsonl")).unwrap(), "{\"n\":1}\n{\"n\":2}\n");
        assert_eq!(std::fs::read_to_string(sub.join("exits.jsonl")).unwrap(), "{\"pool\":\"a\"}\n");
        assert!(std::fs::read_to_string(sub.join("ledger.json")).unwrap().contains("-5") && sub.join("STOPPED_FOR_GOOD.txt").exists());
        // and what never could be written is handed back
        let mut p = Pen::new(&d.join("never")).unwrap(); p.ledger_safe(json!({"realized": -7}));
        let l = p.close(); assert!(l.iter().any(|l| l.contains("-7")), "{l:?}");
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn lp_one_program_a_wallet() {
        let w = format!("test-{}", std::process::id());
        let a = only(&w).unwrap();
        assert!(only(&w).err().unwrap().to_string().contains("RUNNING"));
        assert!(only(&format!("{w}x")).is_ok());
        drop(a);
        assert!(only(&w).is_ok());
    }
}
