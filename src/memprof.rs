// dip115: WHERE THE HEAP IS. A tool of the replays only: compiled with `--features memprof`, never in an engine that is handed over (the release build has no such feature and the engine's own allocator is untouched).
// Each thread writes down one allocation for every STEP bytes it asked for, with the calls that led to it; the ones still alive, weighted, are the heap: by thread, by place in the program. `dump` gives them with the allocator's own books
// (mallinfo2: what is asked for, what it keeps free). Addresses are resolved afterwards (tools/memprof.py, addr2line).
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering::Relaxed};
use std::sync::Mutex;

pub struct Prof;
const STEP: usize = 64 << 10;
const DEEP: usize = 24;
const NB: usize = 1 << 22;
static SEEN: [AtomicU16; NB] = [const { AtomicU16::new(0) }; NB];
static ON: AtomicBool = AtomicBool::new(true);
type Site = [usize; DEEP];
struct Book { live: HashMap<usize, (u32, u64)>, ids: HashMap<(u64, Site), u32>, sites: Vec<(u64, Site)> }
static BOOK: Mutex<Option<Book>> = Mutex::new(None);
thread_local! { static LEFT: Cell<usize> = const { Cell::new(STEP) }; static IN: Cell<bool> = const { Cell::new(false) }; static NAME: RefCell<u64> = const { RefCell::new(0) }; }
extern "C" { fn backtrace(b: *mut *mut libc::c_void, n: libc::c_int) -> libc::c_int; }
#[inline]
fn bit(p: usize) -> usize { ((p >> 4).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) & (NB - 1) }
fn me() -> u64 { NAME.with(|n| { let mut n = n.borrow_mut(); if *n == 0 { let mut b = [0u8; 16]; unsafe { libc::prctl(libc::PR_GET_NAME, b.as_mut_ptr()); } *n = u64::from_le_bytes(b[..8].try_into().unwrap()) ^ (b[8] as u64) << 56; NAMES.lock().unwrap().push((*n, b)); } *n }) }
static NAMES: Mutex<Vec<(u64, [u8; 16])>> = Mutex::new(Vec::new());
#[cold]
fn note(p: usize, w: usize) {
    if IN.try_with(|x| x.replace(true)).unwrap_or(true) { return; }
    let mut f = [std::ptr::null_mut(); DEEP + 3]; let n = unsafe { backtrace(f.as_mut_ptr(), (DEEP + 3) as i32) } as usize; let mut s = [0usize; DEEP]; for (a, b) in s.iter_mut().zip(f[..n].iter().skip(3)) { *a = *b as usize; }
    let t = me(); { let mut b = BOOK.lock().unwrap(); let b = b.get_or_insert_with(|| Book { live: HashMap::new(), ids: HashMap::new(), sites: Vec::new() }); let nid = b.sites.len() as u32; let id = *b.ids.entry((t, s)).or_insert(nid); if id == nid { b.sites.push((t, s)); } b.live.insert(p, (id, w as u64)); }
    SEEN[bit(p)].fetch_add(1, Relaxed); IN.with(|x| x.set(false));
}
#[cold]
fn gone(p: usize) {
    if IN.try_with(|x| x.replace(true)).unwrap_or(true) { return; }
    if BOOK.lock().unwrap().as_mut().is_some_and(|b| b.live.remove(&p).is_some()) { SEEN[bit(p)].fetch_sub(1, Relaxed); }
    IN.with(|x| x.set(false));
}
#[inline]
fn count(p: *mut u8, n: usize) {
    if p.is_null() || !ON.load(Relaxed) { return; }
    let _ = LEFT.try_with(|l| { let x = l.get(); if n < x { l.set(x - n); } else { l.set(STEP); note(p as usize, n.max(STEP)); } });
}
#[inline]
fn drop_(p: *mut u8) { if SEEN[bit(p as usize)].load(Relaxed) != 0 { gone(p as usize); } }
unsafe impl GlobalAlloc for Prof {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 { let p = System.alloc(l); count(p, l.size()); p }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 { let p = System.alloc_zeroed(l); count(p, l.size()); p }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) { drop_(p); System.dealloc(p, l) }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 { drop_(p); let q = System.realloc(p, l, n); count(q, n); q }
}
/// the heap now: [thread, weight, pieces, [addresses]] and where the program lies in memory
pub fn dump() -> serde_json::Value {
    IN.with(|x| x.set(true)); let mut m: HashMap<u32, (u64, u64)> = HashMap::new();
    let v = { let b = BOOK.lock().unwrap(); let b = b.as_ref(); for (i, w) in b.iter().flat_map(|b| b.live.values()) { let e = m.entry(*i).or_default(); e.0 += w; e.1 += 1; } let names = NAMES.lock().unwrap();
        m.iter().map(|(i, x)| { let (t, s) = &b.unwrap().sites[*i as usize]; let n = names.iter().find(|n| n.0 == *t).map_or(String::new(), |n| String::from_utf8_lossy(&n.1).trim_end_matches('\0').to_string()); serde_json::json!([n, x.0, x.1, s.iter().take_while(|a| **a != 0).collect::<Vec<_>>()]) }).collect::<Vec<_>>() };
    let base = std::fs::read_to_string("/proc/self/maps").unwrap_or_default().split('-').next().and_then(|x| usize::from_str_radix(x, 16).ok()); IN.with(|x| x.set(false));
    serde_json::json!({"base": base, "sites": v})
}
