//! Output files of one run directory: per UTC day `dbc1_rx_YYYYMMDD.tsv` (receive-time tape), `dbc1_slots_YYYYMMDD.tsv` (slot
//! timeline), `dbc1_events_YYYYMMDD.jsonl` (events) and `dbc1_YYYYMMDD.log` (the human log). Files are opened in append mode,
//! rotated when the UTC day of a record's time changes, and flushed about once a second by the core loop.
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

/// (year, month, day) of a Unix time in seconds (civil-from-days, proleptic Gregorian)
pub fn ymd(unix_s: u64) -> (u32, u32, u32) {
    let z = (unix_s / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    ((if m <= 2 { y + 1 } else { y }) as u32, m as u32, d as u32)
}

pub fn day_tag(t_ns: u64) -> String { let (y, m, d) = ymd(t_ns / 1_000_000_000); format!("{y:04}{m:02}{d:02}") }

/// `HH:MM:SS.mmm` UTC of a time in ns (the human log's stamp)
pub fn hms(t_ns: u64) -> String {
    let s = t_ns / 1_000_000_000;
    format!("{:02}:{:02}:{:02}.{:03}", s / 3600 % 24, s / 60 % 60, s % 60, t_ns / 1_000_000 % 1000)
}

/// One per-day file
pub struct DayFile {
    dir: PathBuf,
    prefix: &'static str,
    ext: &'static str,
    day: u64,
    w: Option<BufWriter<File>>,
    /// written once at the top of every new file (and after every reopen), if any
    pub header: Option<String>,
    pub lines: u64,
    pub bytes: u64,
    pub errors: u64,
}

impl DayFile {
    pub fn new(dir: &Path, prefix: &'static str, ext: &'static str) -> DayFile {
        DayFile { dir: dir.to_path_buf(), prefix, ext, day: u64::MAX, w: None, header: None, lines: 0, bytes: 0, errors: 0 }
    }

    pub fn path_for(&self, t_ns: u64) -> PathBuf { self.dir.join(format!("{}_{}.{}", self.prefix, day_tag(t_ns), self.ext)) }

    /// append `line` (a newline is added) to the file of `t_ns`'s UTC day. Returns false when the write failed (counted)
    pub fn line(&mut self, t_ns: u64, line: &str) -> bool {
        let day = t_ns / 86_400_000_000_000;
        if day != self.day || self.w.is_none() {
            if let Some(mut w) = self.w.take() { let _ = w.flush(); }
            self.day = day;
            match OpenOptions::new().create(true).append(true).open(self.path_for(t_ns)) {
                Ok(f) => {
                    let mut w = BufWriter::with_capacity(1 << 16, f);
                    if let Some(h) = &self.header { let _ = w.write_all(h.as_bytes()); let _ = w.write_all(b"\n"); }
                    self.w = Some(w);
                }
                Err(_) => { self.errors += 1; return false; }
            }
        }
        let w = self.w.as_mut().unwrap();
        if w.write_all(line.as_bytes()).and_then(|_| w.write_all(b"\n")).is_err() { self.errors += 1; self.w = None; return false; }
        self.lines += 1;
        self.bytes += line.len() as u64 + 1;
        true
    }

    pub fn flush(&mut self) { if let Some(w) = self.w.as_mut() { if w.flush().is_err() { self.errors += 1; self.w = None; } } }
}

/// free bytes of the filesystem holding `dir` (statvfs); None when it cannot be read
pub fn free_bytes(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    // SAFETY: a valid NUL-terminated path and a zeroed out-struct of the right type
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut s) != 0 { return None; }
        Some(s.f_bavail as u64 * s.f_frsize as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn civil_dates() {
        assert_eq!(ymd(0), (1970, 1, 1));
        assert_eq!(ymd(1_796_472_419), (2026, 12, 5));
        assert_eq!(ymd(951_782_400), (2000, 2, 29));
        assert_eq!(day_tag(1_796_472_419_000_000_000), "20261205");
        assert_eq!(hms(1_796_472_419_123_000_000), "12:06:59.123");
    }
}
