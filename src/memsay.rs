//! dip115: what the C library's allocator holds for this process: in use, freed but kept, by heap. Reading it takes each heap's lock in turn and walks its free lists: for tests, replays, and a run that asks for it (--mem-say-s)
extern "C" { fn malloc_info(o: libc::c_int, f: *mut libc::FILE) -> libc::c_int; }

fn status(k: &str) -> u64 { std::fs::read_to_string("/proc/self/status").ok().and_then(|t| t.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1).and_then(|x| x.parse::<u64>().ok()))).unwrap_or(0) >> 10 }

/// (MB in use, MB freed but kept, MB of pieces that stand alone) of all heaps
pub fn sums() -> (u64, u64, u64) { let m = unsafe { libc::mallinfo2() }; (m.uordblks as u64 >> 20, m.fordblks as u64 >> 20, m.hblkhd as u64 >> 20) }
/// one line of text
pub fn now() -> String {
    let m = unsafe { libc::mallinfo2() }; format!("resident {} MB (peak {}) | heaps {} MB: in use {}, kept free {} (on top {}) | big pieces of their own {} MB in {}", status("VmRSS:"), status("VmHWM:"), m.arena >> 20, m.uordblks >> 20, m.fordblks >> 20, m.keepcost >> 20, m.hblkhd >> 20, m.hblks)
}
/// each heap: MB it holds / MB free in it
pub fn heaps() -> String {
    let x = unsafe { let (mut p, mut n) = (std::ptr::null_mut::<libc::c_char>(), 0usize); let f = libc::open_memstream(&mut p, &mut n); if f.is_null() { return String::new(); } malloc_info(0, f); libc::fclose(f); let s = String::from_utf8_lossy(std::slice::from_raw_parts(p as *const u8, n)).to_string(); libc::free(p.cast()); s };
    let num = |l: &str| l.split("size=\"").nth(1).and_then(|y| y.split('"').next()).and_then(|y| y.parse::<u64>().ok()).unwrap_or(0) >> 20;
    let v: Vec<String> = x.split("<heap nr=").skip(1).map(|h| { let h = h.split("</heap>").next().unwrap_or(""); let g = |k: &str| h.lines().filter(|l| l.contains(k)).map(num).sum::<u64>(); format!("{}/{}", g("<system type=\"current\""), g("<total type=\"fast\"") + g("<total type=\"rest\"")) }).collect(); format!(" | heaps held/free MB: {}", v.join(" "))
}
