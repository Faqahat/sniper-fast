// dip90 PART 3, THE GATE TAP: THE OFFLINE TOOL (reads files; nothing is sent, no RPC, no key). It runs the ENGINE's pure core
// (arbx::gatetap: the classifier by shape, the per-token ring / book, the SHADOW rule on arbx::slotarm) on the collector tape's
// gate-try candidates (arbx::tape90g).
//
// usage (run on the research host; every command under `systemd-run --user --scope -p MemoryMax=5G`):
//   gate_replay extract --cache DIR [--tape /data/tapes/collect] [--from run_YYYYMMDD_HHMM] [--to run_..] [--workers 6]
//       the candidate cache of those runs' tape files (only new / changed tape files are decoded)
//   gate_replay counts --cache DIR --out FILE.csv [--signers FILE.csv] [RANGE] [RULE]
//       per (token, slot) the gate tries by kind (mint,slot,noop,fail), read from the book at the slot clock exactly as the engine's
//       SHADOW arm gets them; --signers: per signer its tries by kind, first / last slot, tokens, gate programs
//   gate_replay shadow --cache DIR --out FILE.csv [--min 3] [--hold 3] [RANGE] [RULE]
//       the SHADOW windows (every ON state with no window opens one: no gate, no position, no fill)
//   gate_replay points --cache DIR --points FILE --out FILE.csv [--rows FILE.csv] [RANGE] [RULE]
//       FILE: one point per line "mint slot [idx] [anything...]" (spaces or commas). For each: the book's read at that slot
//       (n20 / n5 = tries in the 20 / 5 slots BEFORE it, w = distinct signers in the 20), the same by kind, and n0 = the tries in the
//       point's own slot (with idx: those before that block index). --rows: every candidate row (any rule) on a point's token in
//       the 20 slots before the point and in its slot, with its shape fields (the rule-variant tables of the compare scripts)
//   gate_replay dump --cache DIR --out PREFIX [--all] [RANGE]
//       every candidate row that has a ComputeBudget instruction (--all: the others too; no rule takes them), with all its shape
//       fields, flat binary (PREFIX.rows.bin + PREFIX.keys.bin) for the compare scripts
//   gate_replay bench
//       the core's cost on this host: ns per shape_of + classify (a feed-thread tx), per Book::add_keys, per Snap read, per Snap copy
//   gate_replay feedcheck FILE.jsonl ... [RULE]
//       (phase 2) stored RPC txs ({"kind": the study's label, "rpc": getTransaction's JSON}) through arbx::feeds::gate_tap_check, the
//       function the engine's gRPC stream calls: the study's label against the feed side's verdict
//   RANGE: [--tape ..] [--from run_..] [--to run_..] [--lo SLOT] [--hi SLOT]
//   RULE:  [--rule default|tipped|broad] [--noop-cu N] [--fail-cu N] [--cul-min N] [--cul-max N] [--noop-no-sys 0|1] [--fail-ix-min N]
//          [--fail-ix-max N] [--fail-sys 0|1] [--need-lp 0|1] [--kinds all|fail|noop] [--multi-mint] [--user WALLET]
//          (a tx naming more than one tracked mint is not counted, as the engine's Book::add_keys; --multi-mint counts it on each)
use arbx::gatetap::{self as gt, Book, Kind, Rule, ShCore, ShOut, ShParams, SlotN};
use arbx::tape90::{self as tp, b58, pk_of};
use arbx::tape90g::{self as tg, Feed, GRow};
use arbx::tx::Pk;
use rustc_hash::{FxHashMap, FxHashSet};
use std::io::Write;

fn arg(a: &[String], k: &str) -> Option<String> { a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned() }
fn argn(a: &[String], k: &str, d: u64) -> u64 { arg(a, k).map_or(d, |x| x.parse().unwrap_or_else(|_| panic!("{k}: a number"))) }
fn need(a: &[String], k: &str) -> String { arg(a, k).unwrap_or_else(|| panic!("{k} is required")) }

fn feed(a: &[String]) -> Feed {
    let tape = arg(a, "--tape").unwrap_or_else(|| tp::TAPE.to_string());
    let runs = tp::runs(&tape, arg(a, "--from").as_deref(), arg(a, "--to").as_deref());
    assert!(!runs.is_empty(), "no tape run in that range");
    Feed { tape, cache: need(a, "--cache"), runs, lo: argn(a, "--lo", 0), hi: argn(a, "--hi", u64::MAX) }
}
fn rule(a: &[String]) -> Rule {
    let mut r = match arg(a, "--rule").as_deref() { None | Some("default") => Rule::default(), Some("tipped") => Rule::tipped(), Some("broad") => Rule::broad(), Some(x) => panic!("--rule {x}: default | tipped | broad") };
    r.noop_cu_max = argn(a, "--noop-cu", r.noop_cu_max as u64) as u32;
    r.fail_cu_max = argn(a, "--fail-cu", r.fail_cu_max as u64) as u32;
    r.cul_min = argn(a, "--cul-min", r.cul_min as u64) as u32;
    r.cul_max = argn(a, "--cul-max", r.cul_max as u64) as u32;
    r.noop_no_sys = argn(a, "--noop-no-sys", r.noop_no_sys as u64) != 0;
    r.fail_ix_min = argn(a, "--fail-ix-min", r.fail_ix_min as u64) as u8;
    r.fail_ix_max = argn(a, "--fail-ix-max", r.fail_ix_max as u64) as u8;
    r.fail_sys = argn(a, "--fail-sys", r.fail_sys as u64) != 0;
    r.need_limit_price = argn(a, "--need-lp", r.need_limit_price as u64) != 0;
    r
}
/// which kinds are fed (the "failed tries only" tables)
fn kinds(a: &[String]) -> (bool, bool) {
    match arg(a, "--kinds").as_deref() { None | Some("all") => (true, true), Some("fail") => (false, true), Some("noop") => (true, false), Some(x) => panic!("--kinds {x}: all | fail | noop") }
}
fn user(a: &[String]) -> Pk { arg(a, "--user").map_or([0u8; 32], |s| pk_of(&s).expect("--user: a wallet")) }
fn out_file(p: &str) -> std::io::BufWriter<std::fs::File> {
    if let Some(d) = std::path::Path::new(p).parent() { let _ = std::fs::create_dir_all(d); }
    std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(p).unwrap_or_else(|e| panic!("{p}: {e}")))
}
fn head(what: &str, f: &Feed, r: &Rule, k: (bool, bool)) {
    println!("gate_replay {what}: runs {} .. {} ({}), slots {}..{}, rule {r:?}, kinds noop {} fail {}", f.runs.first().unwrap(), f.runs.last().unwrap(), f.runs.len(), f.lo,
        if f.hi == u64::MAX { "end".to_string() } else { f.hi.to_string() }, k.0, k.1);
}

/// the engine's feeding of the book: the slot clock first (every slot before the row's is complete), then the try
struct Run { book: Book, rule: Rule, kinds: (bool, bool), multi: bool, slots: Vec<SlotN>, n_cand: u64, n_none: u64, n_kind_out: u64, n_multi: u64 }
impl Run {
    fn new(a: &[String]) -> Run { Run { book: Book::new(user(a)), rule: rule(a), kinds: kinds(a), multi: a.iter().any(|x| x == "--multi-mint"), slots: Vec::new(), n_cand: 0, n_none: 0, n_kind_out: 0, n_multi: 0 } }
    /// -> (the clock moved to this slot (the complete slots' counts are in `slots`), the row's kind when it was counted)
    fn row(&mut self, t: &GRow) -> (Option<u64>, Option<Kind>) {
        self.n_cand += 1;
        let mut moved = None;
        if t.slot > self.book.clock {
            self.slots.clear();
            // every waiting slot is before the old clock + 1: reported there, then the clock jumps on
            let c = self.book.clock;
            self.book.clock(c + 1, &mut self.slots);
            self.book.clock(t.slot, &mut self.slots);
            moved = Some(c + 1);
            if t.slot % 4096 == 0 { self.book.prune(t.slot); }
        }
        let Some(k) = gt::classify(&t.shape, &self.rule) else { self.n_none += 1; return (moved, None) };
        if (k == Kind::Noop && !self.kinds.0) || (k == Kind::Fail && !self.kinds.1) { self.n_kind_out += 1; return (moved, None); }
        if t.n_mints != 1 && !self.multi { self.n_multi += 1; return (moved, None); }
        (moved, self.book.add(&t.mint, t.slot, k, &t.signer).then_some(k))
    }
    fn end(&mut self) { self.slots.clear(); let c = self.book.clock; self.book.clock(c + 1, &mut self.slots); }
    fn tail(&self, st: &tg::FeedStats, secs: f64) {
        println!("  feed: files {} rows {} dups {} late {} missing cache files {} | slots {}..{} (tape {}..{}) | {:.0} s", st.files, st.rows, st.dups, st.late, st.missing_cache, st.first_slot, st.last_slot,
            st.tape_lo, st.tape_hi, secs);
        println!("  candidate rows {} | not a gate try by the rule {} | kind left out {} | gate tries naming more than one tracked mint (rows, not counted) {} | book {}", self.n_cand, self.n_none, self.n_kind_out, self.n_multi,
            self.book.status(self.book.clock));
    }
}

fn cmd_extract(a: &[String]) {
    let tape = arg(a, "--tape").unwrap_or_else(|| tp::TAPE.to_string());
    let cache = need(a, "--cache");
    let runs = tp::runs(&tape, arg(a, "--from").as_deref(), arg(a, "--to").as_deref());
    let t0 = std::time::Instant::now();
    println!("gate_replay extract: {} runs ({} .. {}) -> {cache}", runs.len(), runs.first().map_or("-", |s| s.as_str()), runs.last().map_or("-", |s| s.as_str()));
    let st = tg::extract(&tape, &cache, &runs, argn(a, "--workers", 6) as usize, &|s| println!("  {s}"));
    let f = &st.st;
    println!("extract done: tape files {} | made {} kept {} failed {} | lines {} | no named instruction {} | bad JSON {} | not one signer {} | programs out {} | big success {} | other error {} | no mint {} | candidate txs {} rows {} | cache written {:.3} GB | {:.0} s",
        st.files, st.made, st.kept, st.failed, f.lines, f.ixn0, f.bad_json, f.multi_signer, f.progs_out, f.ok_big, f.err_other, f.no_mint, f.txs, f.rows, st.bytes as f64 / 1e9, t0.elapsed().as_secs_f64());
}

#[derive(Default)]
struct SigStat { noop: u64, fail: u64, first: u64, last: u64, mints: FxHashSet<Pk>, gates: FxHashSet<Pk>, code: FxHashMap<u32, u64> }

fn cmd_counts(a: &[String]) {
    let f = feed(a);
    let mut run = Run::new(a);
    head("counts", &f, &run.rule, run.kinds);
    let mut w = out_file(&need(a, "--out"));
    writeln!(w, "mint,slot,noop,fail").unwrap();
    let sig_out = arg(a, "--signers");
    let mut sigs: FxHashMap<Pk, SigStat> = FxHashMap::default();
    let (mut n_ts, mut n_noop, mut n_fail) = (0u64, 0u64, 0u64);
    let t0 = std::time::Instant::now();
    let mut flush = |slots: &[SlotN], w: &mut std::io::BufWriter<std::fs::File>| {
        for s in slots { n_ts += 1; n_noop += s.noop as u64; n_fail += s.fail as u64; writeln!(w, "{},{},{},{}", b58(&s.mint), s.slot, s.noop, s.fail).unwrap(); }
    };
    let st = f.run(&mut |t| {
        let (moved, k) = run.row(t);
        if moved.is_some() { flush(&run.slots, &mut w); }
        if let (Some(k), true) = (k, sig_out.is_some()) {
            let e = sigs.entry(t.signer).or_default();
            if e.first == 0 { e.first = t.slot; }
            e.last = t.slot;
            match k { Kind::Noop => e.noop += 1, Kind::Fail => { e.fail += 1; if e.code.len() < 64 { *e.code.entry(t.shape.custom.unwrap_or(0)).or_default() += 1; } } }
            if e.mints.len() < 100_000 { e.mints.insert(t.mint); }
            if e.gates.len() < 1000 { e.gates.insert(t.shape.progs.gate); }
        }
    });
    run.end();
    flush(&run.slots, &mut w);
    w.flush().unwrap();
    run.tail(&st, t0.elapsed().as_secs_f64());
    println!("counts: token-slots with a gate try {n_ts} | tries noop {n_noop} fail {n_fail} (book: noop {} fail {})", run.book.n.noop, run.book.n.fail);
    if let Some(p) = sig_out {
        let mut w = out_file(&p);
        writeln!(w, "signer,noop,fail,first_slot,last_slot,mints,gates,gate,top_code").unwrap();
        let mut v: Vec<(&Pk, &SigStat)> = sigs.iter().collect();
        v.sort_by_key(|(k, s)| (std::cmp::Reverse(s.noop + s.fail), **k));
        for (k, s) in &v {
            let top = s.code.iter().max_by_key(|(c, n)| (**n, **c)).map_or(String::new(), |(c, _)| c.to_string());
            let mut g: Vec<&Pk> = s.gates.iter().collect(); g.sort();
            writeln!(w, "{},{},{},{},{},{},{},{},{}", b58(k), s.noop, s.fail, s.first, s.last, s.mints.len(), s.gates.len(), g.first().map_or(String::new(), |x| b58(x)), top).unwrap();
        }
        w.flush().unwrap();
        println!("signers: {} -> {p}", v.len());
    }
}

fn cmd_shadow(a: &[String]) {
    let f = feed(a);
    let mut run = Run::new(a);
    let p = ShParams { min: argn(a, "--min", 3) as u32, hold: argn(a, "--hold", 3), ..ShParams::default() };
    p.valid().unwrap_or_else(|e| panic!("{e}"));
    head("shadow", &f, &run.rule, run.kinds);
    println!("  SHADOW: ON at the end of a slot with >= {} gate tries in it; armed from the next slot, {} slots after the last ON slot", p.min, p.hold);
    let mut core = ShCore::new(p);
    let mut w = out_file(&need(a, "--out"));
    writeln!(w, "mint,id,open_slot,armed_slot,last_on,en_slot,states,n_open,n_sum,why,end_slot").unwrap();
    let mut outs: Vec<ShOut> = Vec::new();
    let (mut n_win, mut n_armed) = (0u64, 0u64);
    let t0 = std::time::Instant::now();
    let mut step = |core: &mut ShCore, clock: u64, slots: &[SlotN], outs: &mut Vec<ShOut>, w: &mut std::io::BufWriter<std::fs::File>| {
        core.clock(clock, slots, outs);
        // every candidate opens (no gate, no position); an opened window can only end at a later clock
        let mut k = 0;
        while k < outs.len() {
            if let ShOut::Cand { mint, .. } = &outs[k] { let m = *mint; let _ = core.open(&m); }
            k += 1;
        }
        for o in outs.drain(..) {
            if let ShOut::End { mint, win, why, slot } = o {
                n_win += 1; n_armed += win.en_slot() + 1 - win.armed_slot.min(win.en_slot() + 1);
                writeln!(w, "{},{},{},{},{},{},{},{},{},{},{}", b58(&mint), win.id, win.open_slot, win.armed_slot, win.last_on, win.en_slot(), win.states, win.x.n_open, win.x.n_sum, why, slot).unwrap();
            }
        }
    };
    let st = f.run(&mut |t| {
        let (moved, _) = run.row(t);
        if let Some(c) = moved {
            // the complete slots' states at the clock right after them, then the clock jumps to the row's slot
            step(&mut core, c, &run.slots, &mut outs, &mut w);
            if t.slot > c { step(&mut core, t.slot, &[], &mut outs, &mut w); }
            if t.slot % 4096 == 0 { core.retire(); }
        }
    });
    run.end();
    let c = run.book.clock;
    step(&mut core, c, &run.slots, &mut outs, &mut w);
    step(&mut core, c + 64, &[], &mut outs, &mut w);
    w.flush().unwrap();
    run.tail(&st, t0.elapsed().as_secs_f64());
    println!("shadow: windows {n_win} | armed token-slots {n_armed} | states {} on {} candidates {} stays {} cool {} stale {} | ends {:?}", core.n.states, core.n.on, core.n.cands, core.n.stays, core.n.cool, core.n.stale, core.n.ends);
}

struct Point { mint: Pk, slot: u64, idx: Option<u32>, line: String }

fn cmd_points(a: &[String]) {
    let f = feed(a);
    let mut run = Run::new(a);
    head("points", &f, &run.rule, run.kinds);
    let src = need(a, "--points");
    let mut pts: Vec<Point> = Vec::new();
    for l in std::fs::read_to_string(&src).unwrap_or_else(|e| panic!("{src}: {e}")).lines() {
        let v: Vec<&str> = l.split(|c: char| c == ',' || c.is_whitespace()).filter(|s| !s.is_empty()).collect();
        if v.len() < 2 { continue; }
        let (Some(mint), Ok(slot)) = (pk_of(v[0]), v[1].parse::<u64>()) else { continue };
        pts.push(Point { mint, slot, idx: v.get(2).and_then(|x| x.parse().ok()), line: v.join(",") });
    }
    pts.sort_by_key(|p| p.slot);
    println!("  points {} (slots {}..{})", pts.len(), pts.first().map_or(0, |p| p.slot), pts.last().map_or(0, |p| p.slot));
    let mut w = out_file(&need(a, "--out"));
    writeln!(w, "n20,n5,w,n20_noop,n20_fail,n5_fail,n0,in_tape,point").unwrap();
    // --rows: the candidate rows around each point
    let mut rows_w = arg(a, "--rows").map(|p| out_file(&p));
    let mut by_mint: FxHashMap<Pk, Vec<(u64, usize)>> = FxHashMap::default();
    if let Some(rw) = rows_w.as_mut() {
        writeln!(rw, "point,pslot,slot,idx,signer,gate,ok,custom,code,err_ix,cu,cul,cup,fee,sys,cb,n_mints,kind").unwrap();
        for (k, p) in pts.iter().enumerate() { by_mint.entry(p.mint).or_default().push((p.slot, k)); }
    }
    // the classified tries of the newest slot fed (for n0)
    let mut cur: (u64, Vec<(Pk, u32)>) = (0, Vec::new());
    let mut next = 0usize;
    let (lo_tape, mut n_out) = (std::cell::Cell::new(0u64), 0u64);
    let t0 = std::time::Instant::now();
    // a point is read once every row of its own slot was fed: the ring's slots before it are untouched by its own slot
    let mut emit = |upto: u64, run: &Run, cur: &(u64, Vec<(Pk, u32)>), w: &mut std::io::BufWriter<std::fs::File>, next: &mut usize| {
        while *next < pts.len() && pts[*next].slot < upto {
            let p = &pts[*next];
            let r = run.book.read(&p.mint, p.slot);
            let (a20, f20) = run.book.nk(&p.mint, p.slot, 20);
            let (_, f5) = run.book.nk(&p.mint, p.slot, 5);
            let n0 = if cur.0 == p.slot { cur.1.iter().filter(|(m, i)| *m == p.mint && p.idx.is_none_or(|x| *i < x)).count() } else { 0 };
            let in_tape = (p.slot >= lo_tape.get() + 20) as u8;
            writeln!(w, "{},{},{},{},{},{},{},{},{}", r.n20, r.n5, r.w, a20, f20, f5, n0, in_tape, p.line).unwrap();
            n_out += 1; *next += 1;
        }
    };
    let st = f.run(&mut |t| {
        if lo_tape.get() == 0 { lo_tape.set(t.slot); }
        if t.slot > cur.0 { emit(t.slot, &run, &cur, &mut w, &mut next); cur.0 = t.slot; cur.1.clear(); }
        if let (Some(rw), Some(v)) = (rows_w.as_mut(), by_mint.get(&t.mint)) {
            let s = &t.shape;
            let kd = match gt::classify(s, &run.rule) { None => "", Some(k) => k.name() };
            for (ps, pi) in v {
                if t.slot + 20 < *ps || t.slot > *ps { continue; }
                writeln!(rw, "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}", pts[*pi].line.replace(',', " "), ps, t.slot, t.idx, b58(&t.signer), b58(&s.progs.gate), s.ok as u8, s.custom.is_some() as u8, s.custom.unwrap_or(0), s.err_ix,
                    s.cu, s.cu_limit.map_or(-1, |x| x as i64), s.cu_price.map_or(-1, |x| x.min(i64::MAX as u64) as i64), t.fee, s.progs.sys as u8, s.progs.cb as u8, t.n_mints, kd).unwrap();
            }
        }
        let (_, k) = run.row(t);
        if k.is_some() { cur.1.push((t.mint, t.idx)); }
    });
    emit(u64::MAX, &run, &cur, &mut w, &mut next);
    w.flush().unwrap();
    if let Some(rw) = rows_w.as_mut() { rw.flush().unwrap(); }
    run.tail(&st, t0.elapsed().as_secs_f64());
    println!("points: {n_out} written (in_tape 0 = the point is before the first candidate row + 20 slots of this feed)");
}

fn cmd_dump(a: &[String]) {
    let f = feed(a);
    let (rd, rb) = (Rule::default(), Rule::broad());
    let pre = need(a, "--out");
    let mut w = out_file(&format!("{pre}.rows.bin"));
    let mut keys: Vec<Pk> = Vec::new();
    let mut ix: FxHashMap<Pk, u32> = FxHashMap::default();
    let mut id = |k: &Pk, keys: &mut Vec<Pk>| -> u32 { *ix.entry(*k).or_insert_with(|| { keys.push(*k); keys.len() as u32 - 1 }) };
    let kd = |k: Option<Kind>| -> u8 { match k { None => 0, Some(Kind::Noop) => 1, Some(Kind::Fail) => 2 } };
    let all = a.iter().any(|x| x == "--all");
    let mut n_nocb = 0u64;
    let t0 = std::time::Instant::now();
    let st = f.run(&mut |t| {
        let s = &t.shape;
        if !s.progs.cb { n_nocb += 1; if !all { return; } }
        let flags = (s.ok as u8) | (s.custom.is_some() as u8) << 1 | (s.progs.cb as u8) << 2 | (s.progs.sys as u8) << 3 | (s.cu_limit.is_some() as u8) << 4 | (s.cu_price.is_some() as u8) << 5;
        let mut b = [0u8; 53];
        b[0..8].copy_from_slice(&t.slot.to_le_bytes()); b[8..12].copy_from_slice(&t.idx.to_le_bytes());
        b[12..16].copy_from_slice(&id(&t.signer, &mut keys).to_le_bytes()); b[16..20].copy_from_slice(&id(&t.mint, &mut keys).to_le_bytes()); b[20..24].copy_from_slice(&id(&s.progs.gate, &mut keys).to_le_bytes());
        b[24..28].copy_from_slice(&s.cu.to_le_bytes()); b[28..32].copy_from_slice(&s.cu_limit.unwrap_or(0).to_le_bytes()); b[32..40].copy_from_slice(&s.cu_price.unwrap_or(0).to_le_bytes());
        b[40..44].copy_from_slice(&t.fee.to_le_bytes()); b[44..48].copy_from_slice(&s.custom.unwrap_or(0).to_le_bytes());
        b[48] = flags; b[49] = s.err_ix; b[50] = t.n_mints; b[51] = kd(gt::classify(s, &rd)); b[52] = kd(gt::classify(s, &rb));
        w.write_all(&b).unwrap();
    });
    w.flush().unwrap();
    let mut k = out_file(&format!("{pre}.keys.bin"));
    for x in &keys { k.write_all(x).unwrap(); }
    k.flush().unwrap();
    println!("dump: candidate rows {} (without a ComputeBudget instruction {n_nocb}{}) dups {} late {} | keys {} | slots {}..{} | {:.0} s -> {pre}.rows.bin (53 bytes a row: s u64, i u32, signer u32, mint u32, gate u32, cu u32, cul u32, cup u64, fee u32, code u32, flags u8 [1 ok, 2 custom, 4 cb, 8 sys, 16 cul, 32 cup], err_ix u8, n_mints u8, kind default u8, kind broad u8 [0 none, 1 noop, 2 fail])",
        st.rows, if all { ", written too" } else { ", left out" }, st.dups, st.late, keys.len(), st.first_slot, st.last_slot, t0.elapsed().as_secs_f64());
}

/// the core's cost per call on this host (synthetic inputs of the family's shape; best of 5 rounds)
fn cmd_bench() {
    use std::hint::black_box;
    let best = |f: &mut dyn FnMut() -> u64, n: u64| -> f64 {
        let mut b = f64::MAX;
        for _ in 0..5 { let t = std::time::Instant::now(); let x = f(); black_box(x); b = b.min(t.elapsed().as_nanos() as f64 / n as f64); }
        b
    };
    let pk = |b: u8| -> Pk { [b; 32] };
    let n = 2_000_000u64;
    let rule = Rule::default();
    // a gate try as the feed thread holds it: 3 ComputeBudget instructions + the gate (+ a tip), 9 log lines, the error bytes
    let logs: Vec<String> = ["Program ComputeBudget111111111111111111111111111111 invoke [1]", "Program ComputeBudget111111111111111111111111111111 success", "Program ComputeBudget111111111111111111111111111111 invoke [1]",
        "Program ComputeBudget111111111111111111111111111111 success", "Program ComputeBudget111111111111111111111111111111 invoke [1]", "Program ComputeBudget111111111111111111111111111111 success",
        "Program 6NWKK39qTpRzgtUq5LyJYw1VMGpiPV8RPG2bqVvdR3bM invoke [1]", "Program 6NWKK39qTpRzgtUq5LyJYw1VMGpiPV8RPG2bqVvdR3bM consumed 3286 of 64878 compute units", "Program 6NWKK39qTpRzgtUq5LyJYw1VMGpiPV8RPG2bqVvdR3bM failed: custom program error: 0xb"].iter().map(|s| s.to_string()).collect();
    let progs = [gt::COMPUTE_BUDGET, gt::COMPUTE_BUDGET, gt::COMPUTE_BUDGET, pk(0xA1), gt::SYSTEM];
    let mut err = Vec::new();
    err.extend_from_slice(&8u32.to_le_bytes()); err.push(3); err.extend_from_slice(&25u32.to_le_bytes()); err.extend_from_slice(&11u32.to_le_bytes());
    let t_gate = best(&mut || { let mut k = 0u64; for i in 0..n { let s = gt::shape_of(1, Some(black_box(&err[..])), Some(3286), Some(64_878 + (i & 7) as u32), Some(1288), black_box(&logs), progs.iter()); if s.and_then(|s| gt::classify(&s, &rule)).is_some() { k += 1; } } k }, n);
    // a pump trade (a named instruction in its 3rd log line): the early out
    let trade: Vec<String> = ["Program ComputeBudget111111111111111111111111111111 invoke [1]", "Program ComputeBudget111111111111111111111111111111 success", "Program 6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P invoke [1]", "Program log: Instruction: Buy"].iter().map(|s| s.to_string()).collect();
    let t_trade = best(&mut || { let mut k = 0u64; for _ in 0..n { if gt::shape_of(1, None, Some(60_000), Some(110_000), Some(50_000), black_box(&trade), progs.iter()).is_some() { k += 1; } } k }, n);
    let t_multi = best(&mut || { let mut k = 0u64; for _ in 0..n { if gt::shape_of(black_box(2), None, Some(60_000), Some(110_000), Some(50_000), &trade, progs.iter()).is_some() { k += 1; } } k }, n);
    // the main loop: 22 account keys, one followed mint
    let keys: Vec<Pk> = (0..22u8).map(|i| pk(0x30 + i)).collect();
    let mint = keys[9];
    let mut book = Book::new(pk(0xEE));
    let t_add = best(&mut || { let mut k = 0u64; for i in 0..n { if book.add_keys(black_box(&keys), |x| *x == mint, 1000 + i / 16, Kind::Fail, &pk(7)).is_some() { k += 1; } } k }, n);
    let snap = book.snap(&mint);
    let top = book.clock.max(snap.newest);
    let t_read = best(&mut || { let mut k = 0u64; for i in 0..n { k += black_box(&snap).n(top - (i & 3), 20) as u64; } k }, n);
    let t_read3 = best(&mut || { let mut k = 0u64; for i in 0..n { let r = black_box(&snap).read(top - (i & 3)); k += (r.n20 + r.n5 + r.w) as u64; } k }, n);
    let mut dst = gt::Snap::default();
    let t_copy = best(&mut || { for _ in 0..n { dst = *black_box(&snap); black_box(&dst); } dst.newest }, n);
    println!("gate_replay bench (this host, release build, {n} calls, best of 5): feed thread per tx: a gate try (shape_of + classify) {t_gate:.0} ns | a pump trade (named instruction: early out) {t_trade:.0} ns | a tx with 2 signers {t_multi:.1} ns");
    println!("  main loop per gate try: Book::add_keys (22 keys, one followed) {t_add:.0} ns | sender: Snap::n(slot, 20) {t_read:.0} ns, Snap::read (n20 + n5 + w) {t_read3:.0} ns | a window's copy ({} bytes) {t_copy:.0} ns", std::mem::size_of::<gt::Snap>());
}

/// phase 2: THE FEED SIDE on real txs. FILEs = the study's stored RPC answers (one JSON line per tx: {"kind": the study's label,
/// "s", "i", "rpc": getTransaction's JSON}). Each is turned into what the engine's feed thread holds (the decoded `Tx` + the
/// meta's error bytes, CU used, log lines, inner program indices) and given to `arbx::feeds::gate_tap_check`, the function the
/// gRPC stream calls. The study's "noop" / "fail" must come out as Noop / Fail, everything else as nothing.
fn cmd_feedcheck(a: &[String]) {
    use serde_json::Value;
    let rule = rule(a);
    let mut tab: std::collections::BTreeMap<(String, &'static str), u64> = Default::default();
    let (mut n, mut bad_parse, mut wrong) = (0u64, 0u64, Vec::<String>::new());
    // every tx's inputs kept for the timing below: (the decoded tx, error bytes, CU, logs, inner program indices, a gate try?)
    let mut all: Vec<(arbx::tx::Tx, Option<Vec<u8>>, Option<u64>, Vec<String>, Vec<u32>, bool)> = Vec::new();
    let files: Vec<&String> = a.iter().skip(2).filter(|x| x.ends_with(".jsonl")).collect();
    for f in &files {
        for l in std::fs::read_to_string(f).unwrap_or_else(|e| panic!("{f}: {e}")).lines() {
            let Ok(d) = serde_json::from_str::<Value>(l) else { bad_parse += 1; continue };
            let (label, r) = (d["kind"].as_str().unwrap_or("?").to_string(), &d["rpc"]);
            let (msg, meta) = (&r["transaction"]["message"], &r["meta"]);
            let pk = |v: &Value| v.as_str().and_then(pk_of);
            let keys: Option<Vec<Pk>> = msg["accountKeys"].as_array().map(|x| x.iter().filter_map(pk).collect());
            let Some(keys) = keys.filter(|k| !k.is_empty() && Some(k.len()) == msg["accountKeys"].as_array().map(|x| x.len())) else { bad_parse += 1; continue };
            let mut tx = arbx::tx::Tx { keys, num_signers: msg["header"]["numRequiredSignatures"].as_u64().unwrap_or(0) as u8, ..Default::default() };
            if let Some(sg) = r["transaction"]["signatures"][0].as_str().and_then(|s| bs58::decode(s).into_vec().ok()).filter(|v| v.len() == 64) { tx.sig.copy_from_slice(&sg); }
            tx.ixs = msg["instructions"].as_array().map(|x| x.iter().map(|i| arbx::tx::Ix { program: i["programIdIndex"].as_u64().unwrap_or(255) as u8,
                accounts: i["accounts"].as_array().map(|v| v.iter().filter_map(|b| b.as_u64().map(|b| b as u8)).collect()).unwrap_or_default(),
                data: i["data"].as_str().and_then(|s| bs58::decode(s).into_vec().ok()).unwrap_or_default() }).collect()).unwrap_or_default();
            let la = |k: &str| -> Vec<Pk> { meta["loadedAddresses"][k].as_array().map(|x| x.iter().filter_map(pk).collect()).unwrap_or_default() };
            let (lw, lr) = (la("writable"), la("readonly"));
            if !lw.is_empty() || !lr.is_empty() { tx.loaded = Some((lw, lr)); }
            // the ComputeBudget values as the engine's feed decodes them (tx_from_pb -> tx::finish)
            let Some(tx) = arbx::tx::finish(tx) else { bad_parse += 1; continue };
            // the error as the feed delivers it: the bincode TransactionError bytes (InstructionError(ix, Custom(code)) = 8u32, ix u8, 25u32, code u32)
            let err: Option<Vec<u8>> = match &meta["err"] {
                Value::Null => None,
                e => Some(match (e["InstructionError"][0].as_u64(), e["InstructionError"][1]["Custom"].as_u64()) {
                    (Some(ix), Some(code)) => { let mut b = vec![8u8, 0, 0, 0, ix as u8, 25, 0, 0, 0]; b.extend((code as u32).to_le_bytes()); b }
                    _ => vec![1u8, 0, 0, 0],
                }),
            };
            let logs: Vec<String> = meta["logMessages"].as_array().map(|x| x.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default();
            let inner: Vec<u32> = meta["innerInstructions"].as_array().map(|g| g.iter().flat_map(|x| x["instructions"].as_array().cloned().unwrap_or_default()).filter_map(|i| i["programIdIndex"].as_u64().map(|p| p as u32)).collect()).unwrap_or_default();
            let got = arbx::feeds::gate_tap_check(d["s"].as_u64().unwrap_or(0), d["i"].as_u64().unwrap_or(0), &tx, err.as_deref(), meta["computeUnitsConsumed"].as_u64(), &logs, inner.iter().copied(), &rule);
            let g = match got.as_ref().map(|g| g.kind) { Some(Kind::Noop) => "Noop", Some(Kind::Fail) => "Fail", None => "-" };
            let want = match label.as_str() { "noop" => "Noop", "fail" => "Fail", _ => "-" };
            n += 1;
            *tab.entry((label.clone(), g)).or_default() += 1;
            if g != want && wrong.len() < 12 { wrong.push(format!("{} label {label} -> {g} (signers {}, cu {:?}, cul {:?}, cup {:?}, err {}, {} top-level ix, {} inner)", d["sig"].as_str().unwrap_or("?"), tx.num_signers,
                meta["computeUnitsConsumed"].as_u64(), tx.cu_limit, tx.cu_price_micro, meta["err"], tx.ixs.len(), inner.len())); }
            if let Some(g) = &got { assert!(g.payer == tx.keys[0] && g.keys.len() >= tx.keys.len()); }
            all.push((tx, err, meta["computeUnitsConsumed"].as_u64(), logs, inner, got.is_some()));
        }
    }
    println!("gate_replay feedcheck: {} file(s), {n} txs through arbx::feeds::gate_tap_check (the feed thread's function), rule {rule:?}; {bad_parse} line(s) not parsed", files.len());
    println!("  the study's label -> the feed side's verdict: count");
    let (mut ok, mut miss, mut extra) = (0u64, 0u64, 0u64);
    for ((label, g), c) in &tab {
        let want = match label.as_str() { "noop" => "Noop", "fail" => "Fail", _ => "-" };
        println!("  {label:>10} -> {g:<5} {c:>5}{}", if *g == want { "" } else { "   <-- differs" });
        if *g == want { ok += c; } else if want != "-" { miss += c; } else { extra += c; }
    }
    println!("  same as the study's label: {ok} of {n} | a labelled gate try not found (or as the other kind): {miss} | another tx taken for a gate try: {extra}");
    for w in &wrong { println!("  e.g. {w}"); }
    // THE FEED THREAD'S COST on these real txs (this host): ns per call of gate_tap_check, for a gate try (the shape, the classifier,
    // the keys' copy) and for every other tx (the early outs)
    for (what, gate) in [("a gate try (shape + classify + the keys' copy)", true), ("any other tx (the early outs)", false)] {
        let v: Vec<_> = all.iter().filter(|x| x.5 == gate).collect();
        if v.is_empty() { continue; }
        let (reps, mut k) = (2_000usize, 0usize);
        let t0 = std::time::Instant::now();
        for _ in 0..reps { for x in &v { if arbx::feeds::gate_tap_check(1, 1, &x.0, x.1.as_deref(), x.2, &x.3, x.4.iter().copied(), &rule).is_some() { k += 1; } } }
        println!("  cost of gate_tap_check, {what}: {:.0} ns per tx ({} txs x {reps}; {k} taken)", t0.elapsed().as_nanos() as f64 / (v.len() * reps) as f64, v.len());
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(|s| s.as_str()) {
        Some("extract") => cmd_extract(&a),
        Some("counts") => cmd_counts(&a),
        Some("shadow") => cmd_shadow(&a),
        Some("points") => cmd_points(&a),
        Some("dump") => cmd_dump(&a),
        Some("bench") => cmd_bench(),
        Some("feedcheck") => cmd_feedcheck(&a),
        _ => { eprintln!("usage: gate_replay extract | counts | shadow | points | dump | bench | feedcheck (see the head of src/bin/gate_replay.rs)"); std::process::exit(2); }
    }
}
