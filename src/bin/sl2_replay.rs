// dip111 SELLER2 (sl2): the offline tool. The engine's own second score (src/seller2*.rs) over the study's tapes. Reads files, sends nothing, no RPC.
//   pack EDGES.f32 RUN.mod INPUTS.txt OUTS(comma) OUT.sl2m [NAME] [FIRST_TAPE LAST_TAPE [LAST_SLOT]]        the study's fit -> one model file
//   run RUNS.txt [--from RUN] [--to RUN] [--check-from RUN] [--in PREFIX | --wallets WS.bin] [--out PREFIX] [--mods DIR --edges F --inputs F --outs LIST]
//        [--ux DIR] [--f DIR] [--gold FILE] [--dump DIR] [--full RUN,RUN] [--each-row] [--records WS.bin] [--live [--tries DIR]] [--late SHARE] [--start SLOT] [--time --model FILE --p NAME --money NAME]
//        the tapes in order. From --check-from on every row is compared: --ux the study's raw inputs of its thinned rows (UM_ / UX_), --f its complete rows'
//        chance and values (F_<run>.bin; the models from --mods), --gold the hand-over's golden rows (inputs, bins, outputs). --dump: every row with a chance.
//        --live: the live rules (a coin must be seen born, it is dropped at its first trade off the curve, not as a whole); --tries DIR: the tries of EVERY
//        coin (A_<run>.bin of `rule`) instead of the tape's table, which holds none of the coins that ever leave the curve
//   rule PREFIX LAUNCHES.jsonl GT.npy [--out A_RUN.bin] [--by-slot FILE] [--born-from SLOT] [--need-pump] [--by-prog FILE] [--drop-sets FILE] < raw collector lines          the live tap's own rule over a raw recording against the study's tries table
//   seller3 RUNS.txt --run RUN --start ST.bfs1 --model M.sl3m --ask ASK.bin --ntx NTX.bin --out OUT.bin [--live] [--draws N] [--save ST.bfs1] [--most SOL [--own-slot]] [--asleep DIR]     dip114: SELLER 3 (src/seller3.rs) for the study's list of a tape; --most: with the sending part's bound on what is out at once
//        ASK row: slot u32, leader kind u32 (+ 256: a refused launch), coin u64, holder u64, V3's score f32, limit f32. OUT row: known u32, st1_V, f49, f98, f1 f32, size i32 (-1 not bought), part of the 240 patterns
//        that buys, that buys in s+1, plain, cautious a buy (f32; 0 for a row it does not try), the same four with the tries that really leave
//   desk RUNS.txt --run RUN (--in PREFIX | --wallets WS.bin) --leads LEADS.bin --v NAME=MODEL.sl2m,TABLE.json[,SIZE_MAX[,PICKS.csv[,BAR[,CUT]]]] [--v ..] [--each-row] [--no-tries] [--live --tries DIR] [--start SLOT]
//        [--gold ROWS.bin GOLD12.bin] [--k 8,8,8,8] [--lanes 1,1,1,1] [--rates 130,40] [--cap SOL] [--csv OUT_PREFIX] [--all OUT.csv [--own PICKS.csv]] [--ours WALLET,..]
//        --versions OUT.csv [--ntx FILE of u32 slot, u32 txs]: dip113, the versions side by side (seller2_vers.rs) on the first --v: every priced coin-slot, and their books
//        --all: what EVERY offer of the first version would have paid (tried or not, both ways), for a book of positions outside; --own: SELLER's picks beside them (slot,mint8,holder8),
//        with the table's own limit, share and size
//        THE ENGINE'S OWN DESK over one tape (`Desk::score_all`, `offers`, `done`), a desk for each --v: its picks against the study's list (PICKS.csv: every offer), with
//        SELLER's own picks from that list; the golden rows' twelve outputs, score, limit and size; the time a slot; the paper of both ways and the load. LEADS: u32 slot,
//        u32 leader kind
//   buyers RUNS.txt --run RUN --start IN.bfs1 [--model M.bfm1] --ask ASK.bin --out OUT.bin [--save END.bfs1] [--live] [--from SLOT] [--idle SLOTS] [--asleep DIR]      dip113 stage 2: the buyer forecast's own core (src/buyers.rs) over a tape; ASK (32
//        bytes, by slot: u32 slot, u32 leader kind, u64 coin, u64 holder, f32 score, f32 limit) is answered at the end of slot - 2; OUT: u32 known, f32 forecast %, 78 f32
//   picks TABLE.json CANDS.bin OUT.bin          the ranking of every slot (CANDS: rows of `picks_in`)
use arbx::seller::two::{self, model::Model2, pick, Two, Wt, Wts, NF2};
use arbx::seller::{self as sl, Core, Named};
use arbx::{seller_pre, seller_tape};
use rustc_hash::{FxHashMap, FxHashSet};
use std::io::{BufRead, Write};
use std::time::Instant;

fn arg(a: &[String], k: &str) -> Option<String> { a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned() }
fn has(a: &[String], k: &str) -> bool { a.iter().any(|x| x == k) }
fn u4(b: &[u8], o: usize) -> u32 { u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }
fn u8_(b: &[u8], o: usize) -> u64 { u64::from_le_bytes(b[o..o + 8].try_into().unwrap()) }
fn f4(b: &[u8], o: usize) -> f32 { f32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }
fn e(s: String) -> anyhow::Error { anyhow::Error::msg(s) }
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(|s| s.as_str()) {
        Some("pack") => pack(&a[1..]),
        Some("run") => run(&a[1..]),
        Some("rule") => rule(&a[1..]),
        Some("picks") => picks(&a[1..]),
        Some("desk") => desk(&a[1..]),
        Some("buyers") => buyers(&a[1..]),
        Some("seller3") => seller3(&a[1..]),
        _ => anyhow::bail!("pack | run | desk | rule | picks | buyers | seller3 (see the head of src/bin/sl2_replay.rs)"),
    }
}
fn lines(p: &str) -> anyhow::Result<Vec<String>> { Ok(std::fs::read_to_string(p)?.lines().filter_map(|l| l.split_whitespace().last().map(String::from)).collect()) }
fn pack(a: &[String]) -> anyhow::Result<()> {
    let names = lines(&a[2])?;
    let outs: Vec<String> = a[3].split(',').map(String::from).collect();
    let mut more = serde_json::json!({"name": a.get(5), "train": a.get(6..8)});
    // the last slot it was trained on: "sl2_model_age_h" counts from it
    if let Some(x) = a.get(8) { more["slot"] = x.parse::<u32>()?.into(); }
    let b = two::model::pack(&std::fs::read(&a[0])?, &std::fs::read(&a[1])?, &names, &outs, more).map_err(e)?;
    let m = Model2::from_bytes(&b, None, &two::input_names2()).map_err(e)?;
    let t: Vec<_> = two::input_names2().into_iter().enumerate().filter(|(i, _)| ((two::FIRST_TRY..two::FIRST_TRY + two::NT).contains(i) || *i == NF2 - 1) && m.uses(*i)).map(|x| x.1).collect();
    println!("inputs of others' tries its trees ask for: {}", if t.is_empty() { "none".into() } else { t.join(" ") });
    std::fs::write(&a[4], &b)?;
    println!("{} sha256 {} | {} inputs, {} edges each | {}", a[4], m.sha256, m.at.len(), m.edges, m.outs.iter().map(|o| format!("{} {} trees x {} nodes", o.name, o.trees, o.nodes)).collect::<Vec<_>>().join(", "));
    Ok(())
}

/// the study's tries table: (slot, n, coin, signer) in the file's order
fn tries(p: &str) -> anyhow::Result<Vec<(u32, u32, u64, u64)>> {
    let g = std::fs::read(p)?;
    if !p.ends_with(".npy") { return Ok(g.chunks_exact(24).map(|b| (u4(b, 0), u4(b, 4), u8_(b, 8), u8_(b, 16))).collect()); }
    let o = 10 + u16::from_le_bytes([g[8], g[9]]) as usize;
    let z = if String::from_utf8_lossy(&g[..o]).contains("'prog'") { 40 } else { 24 };
    Ok(g[o..].chunks_exact(z).map(|b| (u4(b, 0), u16::from_le_bytes([b[4], b[5]]) as u32, u8_(b, 8), u8_(b, 16))).collect())
}
/// the study's wallet records at a tape's start (28 numbers each, struct WS of yxf.cpp) -> both kinds of records
fn study_wallets(p: &str) -> anyhow::Result<(sl::Wallets, Wts)> {
    let b = std::fs::read(p)?;
    let (mut w, mut t) = (sl::Wallets::new(2 << 20), Wts::with_room(1 << 20));
    for r in b.chunks_exact(8 + 112) {
        let (k, f) = (u8_(r, 0), |i: usize| f4(r, 8 + 4 * i));
        // nbuyc nsold shold smult pnl nclose nwin nfol sfol nd sb1 sb10 nb1 nb10 ncre scremax ncremax tn tv1 tv10 tslot usF us1 us10 usn nu nfr sfr
        let g = w.id(k);
        *w.mt(g) = sl::Ws::from_arr(&[f(0), f(1), f(2), f(3), f(4), f(5), f(7), f(8), f(9), f(10), f(11), f(12), f(13), f(14), f(15), f(16), f(21), f(22), f(23), f(24), f(25), f(27)]);
        let x = Wt { tn: f(17), tv1: f(18), tv10: f(19), slot: u4(r, 8 + 80) };
        if x.slot != 0 { t.put(k, x); }
    }
    Ok((w, t))
}

const UM: usize = 84;
#[derive(Default)]
struct Chk {
    /// rows of the study's file / met / not met / ours that it should have and has not
    want: usize, rows: usize, extra: usize, holder: usize, head: usize,
    raw_rows: usize, raw_eq: usize, bin_rows: usize, bin_eq: usize, bad: Vec<(u64, u64, f64)>,
    out_n: usize, out_eq: usize, out_worst: f64, ex: Vec<String>,
}
impl Chk {
    fn new(n: usize) -> Chk { Chk { want: n, bad: vec![(0, 0, 0.0); NF2], ..Default::default() } }
    fn ex(&mut self, s: String) { if self.ex.len() < 10 { self.ex.push(s); } }
    fn inputs(&mut self, r: &[f32; NF2], b: &[u8; NF2], raw: &[u8], bins: Option<&[u8]>, m: &Model2, who: &str) {
        let (mut re, mut be) = (true, true);
        for i in 0..NF2 {
            let w = f4(raw, 4 * i);
            let wb = bins.map_or_else(|| m.bin(i, w), |b| b[i]);
            if w.to_bits() != r[i].to_bits() && !(w.is_nan() && r[i].is_nan()) {
                re = false;
                let d = if w.is_finite() && r[i].is_finite() { (w as f64 - r[i] as f64).abs() / (w.abs() as f64).max(1e-6) } else { f64::INFINITY };
                self.bad[i].0 += 1; self.bad[i].2 = self.bad[i].2.max(d);
                self.ex(format!("{who} {}: study {w:e} ours {:e}", two::input_names2()[i], r[i]));
            }
            if wb != b[i] { be = false; self.bad[i].1 += 1; }
        }
        self.raw_rows += 1; self.raw_eq += re as usize; self.bin_rows += 1; self.bin_eq += be as usize;
    }
    fn outs(&mut self, w: &[u8], ours: &[f32]) {
        for (i, o) in ours.iter().enumerate() { let x = f4(w, 4 * i); self.out_n += 1; if x.to_bits() == o.to_bits() { self.out_eq += 1; } self.out_worst = self.out_worst.max((x as f64 - *o as f64).abs()); }
    }
    fn say(&self, what: &str) {
        println!("  {what}: study rows {} | met {} missing {} | ours too many {} | other holder {} | other age / SOL / price fall {}", self.want, self.rows, self.want - self.rows, self.extra, self.holder, self.head);
        if self.raw_rows > 0 { println!("     inputs compared on {} rows x {NF2}: rows with all bits equal {} , rows with all bins equal {}", self.raw_rows, self.raw_eq, self.bin_eq); }
        let n = two::input_names2();
        for (i, b) in self.bad.iter().enumerate().filter(|b| b.1.0 + b.1.1 > 0) { println!("     {}: other value on {} rows (largest relative difference {:.1e}), other bin on {}", n[i], b.0, b.2, b.1); }
        if self.out_n > 0 { println!("     outputs compared {} , bit-equal {} , largest difference {:.1e}", self.out_n, self.out_eq, self.out_worst); }
        for x in &self.ex { println!("       {x}"); }
    }
}
type Key = (u64, u32, u8);
fn index(b: &[u8], z: usize) -> FxHashMap<Key, usize> { b.chunks_exact(z).enumerate().map(|(i, r)| ((u8_(r, 0), u4(r, 8), r[18]), i)).collect() }
fn pct(us: &mut [f32]) -> String { us.sort_by(|a, b| a.total_cmp(b)); let q = |p: f64| us[((us.len() - 1) as f64 * p) as usize]; format!("mean {:.0} p50 {:.0} p99 {:.0} p99.9 {:.0} max {:.0}", us.iter().map(|x| *x as f64).sum::<f64>() / us.len() as f64, q(0.5), q(0.99), q(0.999), q(1.0)) }

fn run(a: &[String]) -> anyhow::Result<()> {
    let rl = seller_tape::runs(&a[0])?;
    let gts: FxHashMap<String, String> = std::fs::read_to_string(&a[0])?.lines().map(|l| { let p: Vec<&str> = l.split_whitespace().collect(); (p[0].to_string(), p[2].to_string()) }).collect();
    let (from, to, chk_from) = (arg(a, "--from").unwrap_or_default(), arg(a, "--to").unwrap_or("~".into()), arg(a, "--check-from").unwrap_or_default());
    let (live, time) = (has(a, "--live"), has(a, "--time"));
    let (w, t2) = match (arg(a, "--in"), arg(a, "--wallets")) {
        (Some(p), _) => { let t0 = Instant::now(); let (w, h) = seller_pre::load(&format!("{p}.sl1s"), 1 << 20).map_err(e)?; let (t, s, _) = two::pre::load(&format!("{p}.sl2s"), 1 << 19).map_err(e)?; anyhow::ensure!(s == h.slot, "the two start files end at other slots");
            println!("start files {p}: slot {s}, {} wallets ({} MB) and {} triers ({} MB), read in {:.0} ms", h.n, w.bytes() >> 20, t.len(), t.bytes() >> 20, t0.elapsed().as_secs_f64() * 1e3); (w, t) }
        (_, Some(p)) => { let (w, t) = study_wallets(&p)?; println!("the study's records {p}: {} wallets, {} triers", w.len(), t.len()); (w, t) }
        _ => (sl::Wallets::new(2 << 20), Wts::with_room(1 << 20)),
    };
    let own: Vec<_> = seller_tape::OWN.iter().map(|s| arbx::tx::pk(s)).collect();
    let mut c = Core::new(None, w, &own, live);
    let mut t2 = Two::new(t2, &own);
    // --each-row: as the study counts a wallet its table holds twice (never the live rule)
    t2.each_row = has(a, "--each-row");
    let tm = if time { let m = Model2::load(&arg(a, "--model").unwrap(), None, &two::input_names2()).map_err(e)?; let (p, v) = (m.out(&arg(a, "--p").unwrap()).unwrap(), m.out(&arg(a, "--money").unwrap()).unwrap()); println!("model {}: {} trees, {} KB in memory", m.name, m.trees(), m.bytes() >> 10); Some((m, p, v)) } else { None };
    let mut last = 0;
    for r in rl.iter().filter(|r| r.run >= from && r.run <= to) {
        let tl = Instant::now();
        let t = seller_tape::load(r, !live)?;
        c.new_tape(); t2.forget(); c.last_slot = t.s1;
        let by: FxHashMap<u64, usize> = t.keys.iter().enumerate().map(|(i, k)| (sl::id8(k), i)).collect();
        let born = |c: &mut Core, l: &seller_tape::Launch| if let Some(&i) = by.get(&l.0) { let mut u = [0u8; 32]; u[..8].copy_from_slice(&l.1.to_le_bytes()); c.create(&t.keys[i], l.2, &u, l.3); };
        let mut la = t.launches.clone(); la.sort_by_key(|l| l.2);
        if !live { for l in &t.launches { born(&mut c, l); } }
        let late: f64 = arg(a, "--late").map_or(Ok(0.0), |x| x.parse())?;
        let g = match arg(a, "--tries") { Some(d) => tries(&format!("{d}/A_{}.bin", r.run))?, None => tries(&gts[&r.run])? };
        let load_s = tl.elapsed().as_secs_f64();
        let chk = r.run >= chk_from;
        // --full RUN,RUN: the complete rows and the dump only for these (every row needs all its trees: minutes a tape); the others: the thinned rows' inputs
        let full = arg(a, "--full").is_none_or(|l| l.split(',').any(|x| x == r.run));
        let file = |k: &str, p: String| -> anyhow::Result<Option<Vec<u8>>> { match arg(a, k) { Some(d) if chk && (full || k == "--ux") => { let p = if p.is_empty() { d } else { format!("{d}/{p}") }; if std::path::Path::new(&p).exists() { Ok(Some(std::fs::read(p)?)) } else { println!("  no {p}"); Ok(None) } } _ => Ok(None) } };
        let (um, ux, ff, gd) = (file("--ux", format!("UM_{}.bin", r.run))?, file("--ux", format!("UX_{}.f32", r.run))?, file("--f", format!("F_{}.bin", r.run))?, file("--gold", String::new())?);
        let m = match (arg(a, "--mods"), chk) { (Some(d), true) => { let outs: Vec<String> = arg(a, "--outs").unwrap_or("p_c,c49,c100,c200,ct".into()).split(',').map(String::from).collect();
            // (a tape without a model of its own: any model of the folder; only its bin edges count then)
            let md = format!("{d}/{}.mod", r.run);
            let md = if std::path::Path::new(&md).exists() { md } else { let mut v: Vec<_> = std::fs::read_dir(&d)?.filter_map(|x| x.ok()).map(|x| x.path().to_string_lossy().into_owned()).filter(|x| x.ends_with(".mod")).collect(); v.sort(); println!("  no model of its own: only bins are compared"); v[0].clone() };
            Some(Model2::from_bytes(&two::model::pack(&std::fs::read(arg(a, "--edges").unwrap())?, &std::fs::read(&md)?, &lines(&arg(a, "--inputs").unwrap())?, &outs, serde_json::json!({"name": r.run})).map_err(e)?, None, &two::input_names2()).map_err(e)?) } _ => None };
        const FR: usize = UM + 20; const GR: usize = UM + 20 + NF2 * 5;
        let (ui, fi, gi_) = (um.as_ref().map(|b| index(b, UM)), ff.as_ref().map(|b| index(b, FR)), gd.as_ref().map(|b| index(b, GR)));
        // (the thinned tables may carry more columns than the 156: UX's row length from the file)
        let uz = um.as_ref().zip(ux.as_ref()).map_or(0, |(m, x)| x.len() / (m.len() / UM));
        let (mut cu, mut cf, mut cg) = (Chk::new(ui.as_ref().map_or(0, |x| x.len())), Chk::new(fi.as_ref().map_or(0, |x| x.len())), Chk::new(gi_.as_ref().map_or(0, |x| x.len())));
        let mut dump = match arg(a, "--dump") { Some(d) if chk && full => Some(std::io::BufWriter::new(std::fs::File::create(format!("{d}/D_{}.bin", r.run))?)), _ => None };
        let work = m.is_some();
        c.keep_x = (work || time).then(Vec::new);
        // --start SLOT: an engine that starts there: nothing before it is seen (the records stand as the start files left them)
        let s0 = t.s0.max(arg(a, "--start").map_or(Ok(0), |x| x.parse())?);
        let (mut z, mut gi, mut li) = (t.rows.partition_point(|x| x.slot < s0), g.partition_point(|x| x.0 < s0), if live { la.partition_point(|l| l.2 < s0) } else { 0 });
        let (mut out, mut us, mut us1, mut us2, mut sc): (Vec<Named>, Vec<f32>, Vec<f32>, Vec<f32>, Vec<two::Scored>) = Default::default();
        let (mut nrow, mut nval) = (0u64, 0u64);
        let (n0, k0, t0) = (t2.n.clone(), c.n.clone(), Instant::now());
        for s in s0..=t.s1 {
            let t1 = Instant::now();
            if live { while li < la.len() && la[li].2 <= s { let l = la[li]; li += 1; born(&mut c, &l); } }
            while z < t.rows.len() && t.rows[z].slot == s { c.trade(&t.rows[z]); z += 1; }
            out.clear();
            if let Some(k) = c.keep_x.as_mut() { k.clear(); }
            c.close(s, &mut out);
            let d1 = t1.elapsed();
            // (--late SHARE: a random share of the closing slot's tries is told only after the slot was judged, as those that reach us late)
            let mut held: Vec<(u32, u32, u64, u64)> = Vec::new();
            while gi < g.len() && g[gi].0 <= s {
                let x = g[gi];
                if late > 0.0 && x.0 == s && ((x.2 ^ x.3.rotate_left(21) ^ x.0 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) as f64 / (1u64 << 24) as f64 <= late { held.push((x.0, x.1, x.2, x.3)); } else { t2.tries_n(x.0, x.2, x.3, x.1); }
                gi += 1;
            }
            t2.close(s, &c);
            for x in held { t2.tries_n(x.0, x.2, x.3, x.1); }
            let d2 = t1.elapsed();
            if let Some((m, p, v)) = &tm { sc.clear(); two::score(&t2, &c, &out, c.keep_x.as_ref().unwrap(), m, *p, *v, 1e-4, &mut sc); nrow += sc.len() as u64; }
            let d3 = t1.elapsed();
            us.push(d1.as_secs_f32() * 1e6); us1.push((d2 - d1).as_secs_f32() * 1e6); us2.push((d3 - d2).as_secs_f32() * 1e6);
            let Some(m) = m.as_ref() else { continue };
            for (o, x) in out.iter().zip(c.keep_x.as_ref().unwrap()) {
                let mk = u8_(&o.mint, 0);
                let k: Key = (mk, o.slot, o.rank);
                let (iu, jf, ig) = (ui.as_ref().and_then(|m| m.get(&k)), fi.as_ref().and_then(|m| m.get(&k)), gi_.as_ref().and_then(|m| m.get(&k)));
                if fi.is_none() && iu.is_none() && ig.is_none() && dump.is_none() { continue; }
                let (mut row, mut b, mut pv) = ([0f32; NF2], [0u8; NF2], [0f32; 5]);
                t2.row(&c, o, x, &mut row);
                m.bins(&row, &mut b);
                nrow += 1;
                pv[0] = m.outs[0].eval(&b);
                let mut best = -1f32;
                if pv[0] > 1e-4 || jf.is_some() || ig.is_some() { nval += 1; for q in 1..m.outs.len().min(5) { pv[q] = m.outs[q].eval(&b); if q > 0 { best = best.max(pv[0] * (pv[q] - 0.0023)); } } }
                let who = || format!("{} slot {} holder {}", bs58::encode(o.mint).into_string(), o.slot, o.rank);
                let head = |k: &mut Chk, w: &[u8]| { k.rows += 1; if u8_(w, 20) != o.holder { k.holder += 1; k.ex(format!("{}: other holder", who())); } if f4(w, 28) != o.age as f32 || (f4(w, 32) - (o.v / 1e9) as f32).abs() > 1e-5 || (f4(w, 36) - o.xd as f32).abs() > 1e-6 { k.head += 1; k.ex(format!("{}: age {} SOL {} fall {} ours {} {} {}", who(), f4(w, 28), f4(w, 32), f4(w, 36), o.age, o.v / 1e9, o.xd)); } };
                if let Some(&i) = iu { let w = &um.as_ref().unwrap()[i * UM..]; head(&mut cu, w); cu.inputs(&row, &b, &ux.as_ref().unwrap()[i * uz..], None, m, &who()); }
                if let Some(&i) = ig { let w = &gd.as_ref().unwrap()[i * GR..]; head(&mut cg, w); cg.outs(&w[UM..], &pv); cg.inputs(&row, &b, &w[UM + 20..], Some(&w[UM + 20 + NF2 * 4..]), m, &who()); }
                if fi.is_some() { match jf {
                    // (in the study's file: a sale of his in that slot, or worth more than 33e-6; the values of the others are not written there)
                    Some(&i) => { let w = &ff.as_ref().unwrap()[i * FR..]; head(&mut cf, w); cf.outs(&w[UM..], &pv); if best <= 33e-6 && w[16] == 0 { cf.extra += 1; cf.ex(format!("{}: in the study's file, ours is worth {best:e}", who())); } }
                    None => if pv[0] > 1e-4 && best > 33e-6 { cf.extra += 1; cf.ex(format!("{}: ours is worth {best:e}, not in the study's file", who())); }
                } }
                if let Some(d) = dump.as_mut() { if pv[0] > 1e-4 { let mut q = Vec::with_capacity(48); q.extend_from_slice(&mk.to_le_bytes()); q.extend_from_slice(&o.slot.to_le_bytes()); q.extend_from_slice(&(o.rank as u32).to_le_bytes()); q.extend_from_slice(&o.holder.to_le_bytes()); for v in &pv[..2] { q.extend_from_slice(&v.to_le_bytes()); } q.extend_from_slice(&two::row_hash(&row).to_le_bytes()); q.extend_from_slice(&xxhash_rust::xxh3::xxh3_64(&b).to_le_bytes()); d.write_all(&q)?; } }
            }
        }
        last = t.s1;
        println!("{} slots {} ({} trades, {} tries) coin-slots {} holder rows {} | triers {} | loaded in {load_s:.1} s, run {:.1} s{}", r.run, us.len(), t.rows.len(), t2.n.tries - n0.tries, c.n.coin_slots - k0.coin_slots, nrow, t2.w.len(), t0.elapsed().as_secs_f64(), if live { format!(" | LIVE rules: dropped off the curve {}", c.n.nonstd - k0.nonstd) } else { String::new() });
        let d = |x: u64, y: u64| x - y;
        println!("  tries: our own {} , on a coin that is not followed {} , too late {} , late {} ; rows {} , records written {} , of them behind a fall of 8 % {} ; rows with values {nval}", d(t2.n.ours, n0.ours), d(t2.n.no_coin, n0.no_coin), d(t2.n.too_late, n0.too_late), d(t2.n.late, n0.late), d(t2.n.rows, n0.rows), d(t2.n.written, n0.written), d(t2.n.falls, n0.falls));
        println!("  coins that leave the standard curve {} ; trades of coins already on it that leave it {}", t.bad_coins, t.late_bad);
        if time { println!("  microseconds a slot: YOUNG's core {} | the tries {} | rows, bins, trees {} | tries' records {} MB, core's wallets {} MB", pct(&mut us), pct(&mut us1), pct(&mut us2), t2.w.bytes() >> 20, c.w.bytes() >> 20); }
        if ui.is_some() { cu.say("thinned rows, raw inputs (UX)"); }
        if fi.is_some() { cf.say("complete rows, outputs (F)"); }
        if gi_.is_some() { cg.say("golden rows, inputs + bins + outputs"); }
        std::io::stdout().flush()?;
    }
    if let Some(p) = arg(a, "--out") {
        let (x, _) = seller_pre::save(&format!("{p}.sl1s"), &c.w, last, 0, serde_json::json!({"by": "sl2_replay"}))?;
        let (y, by) = two::pre::save(&format!("{p}.sl2s"), &t2.w, last, 0, serde_json::json!({"by": "sl2_replay"}))?;
        println!("start files {p}.sl1s / .sl2s: slot {last}, {x} wallets / {y} triers ({} MB)", by >> 20);
    }
    // --save-check WS.bin: our records against the study's at the same moment
    if let Some(p) = arg(a, "--records") {
        let (w, t) = study_wallets(&p)?;
        let (mut n, mut eq, mut no, mut worst) = (0, 0, 0, 0f64);
        for (k, x) in t.iter() { n += 1; let y = t2.w.get(k); if *x == y { eq += 1; } else if y.slot == 0 { no += 1; } else { worst = worst.max(((x.tn - y.tn) as f64).abs() / x.tn.max(1e-6) as f64).max((x.tv1 - y.tv1).abs() as f64).max((x.tv10 - y.tv10).abs() as f64); } }
        let more = t2.w.iter().filter(|(k, x)| x.slot != 0 && t.get(*k).slot == 0).count();
        println!("triers' records against {p}: study {n}, equal {eq}, missing {no}, ours too many {more}, largest difference {worst:.1e}");
        let (mut n, mut eq) = (0, 0);
        for (k, x) in w.iter().filter(|x| !x.1.is_empty()) { n += 1; if c.w.find(k).is_some_and(|g| c.w.get(g) == x) { eq += 1; } }
        println!("holders' records: study {n}, equal {eq}");
    }
    Ok(())
}

/// THE LIVE TAP'S RULE OVER A RAW RECORDING. Every collector line (one executed tx that names a coin of the window) goes through feeds::try_tap_check with the log
/// lines and keys it had, then through two::coins_of with the coins born so far; summed per (slot, coin, payer) and compared with the study's table
fn rule(a: &[String]) -> anyhow::Result<()> {
    let h8 = |s: &str| -> Option<u64> { let v = bs58::decode(s).into_vec().ok()?; (v.len() == 32).then(|| u64::from_le_bytes(v[..8].try_into().unwrap())) };
    // every launch in the window with its slot (the collector follows a failed create too)
    let mut born: FxHashMap<u64, u32> = FxHashMap::default();
    let mut failed: FxHashSet<u64> = FxHashSet::default();
    for l in std::fs::read(&a[1])?.split(|c| *c == b'\n') {
        let Ok(d) = serde_json::from_slice::<serde_json::Value>(l) else { continue };
        let (Some(m), Some(s)) = (d["mint"].as_str().and_then(h8), d["slot"].as_u64()) else { continue };
        if !d["err"].is_null() { failed.insert(m); }
        if s < arg(a, "--born-from").map_or(Ok(0), |x| x.parse())? { continue; }
        born.entry(m).and_modify(|x| *x = (*x).min(s as u32)).or_insert(s as u32);
    }
    // the coins the study keeps: their first signs are its table's own; what else the tap hands over is counted apart
    let g = tries(&a[2])?;
    let need = has(a, "--need-pump");
    // (and the slot in which each one's curve was full: from then on it is not followed)
    let mut full: FxHashMap<u64, u32> = FxHashMap::default();
    let kept: FxHashSet<u64> = { let t = seller_tape::load(&seller_tape::RunLine { run: "x".into(), prefix: a[0].clone(), lau: String::new(), next: 0 }, true)?; for r in t.rows.iter().filter(|r| r.vsol as f64 >= sl::V_HI) { full.entry(sl::id8(&r.mint)).or_insert(r.slot); } t.rows.iter().map(|r| sl::id8(&r.mint)).collect() };
    println!("coins born {} ({} by a failed launch), coins the study keeps by their curve {}, its table {} rows", born.len(), failed.len(), kept.len(), g.len());
    let mut m: FxHashMap<(u32, u64, u64), u32> = FxHashMap::default();
    // --by-slot FILE: tries by the rule that count for 1 or 2 coins / name 3 or more, per slot (to hold against a live run's own counters)
    let mut by: std::collections::BTreeMap<u32, [u32; 3]> = Default::default();
    // which of them a stream of the pump program's txs may not show: the program is not among the ones the tx calls (it can still be named by an account key: the
    // collector keeps no keys). [the study keeps the coin][the coin is at most 300 slots old][pump is called]: tries
    let mut what = [[[0u64; 2]; 2]; 2];
    let mut who: FxHashMap<String, [u64; 2]> = FxHashMap::default();
    // --by-prog FILE: tries for 1 or 2 coins per slot and set of called programs (all / on followed coins: kept, up to 300 slots old, the curve not full); FILE.names: the sets
    let (mut sets, mut per): (FxHashMap<String, u32>, FxHashMap<(u32, u32), [u32; 2]>) = Default::default();
    let by_prog = arg(a, "--by-prog");
    // --drop-sets FILE: tries of these sets of programs stay out of --out (what the live streams do not show)
    let drop: FxHashSet<String> = arg(a, "--drop-sets").map(std::fs::read_to_string).transpose()?.map(|x| x.lines().map(String::from).collect()).unwrap_or_default();
    let mut dropped = 0u64;
    // --need-pump: only tries that call the pump program go into --out
    let (mut n, mut ok_named, mut tr, mut none, mut many, mut early) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    let (mut lo, mut hi) = (u32::MAX, 0u32);
    let mut buf = Vec::new();
    let si = std::io::stdin();
    let mut f = std::io::BufReader::with_capacity(1 << 22, si.lock());
    let nl = |b: &[u8], p: &[u8]| memchr::memmem::find(b, p);
    while { buf.clear(); f.read_until(b'\n', &mut buf)? } > 0 {
        n += 1;
        let Some(ix) = nl(&buf, b"\"ixn\":[") else { continue };
        let end = ix + buf[ix..].iter().position(|c| *c == b']').unwrap_or(0) + 1;
        let (Some(er), Some(sg), Some(mi), Some(pr)) = (nl(&buf, b"\"err\":"), nl(&buf, b"\"signers\":["), nl(&buf, b"\"mints\":["), nl(&buf, b"\"progs\":[")) else { continue };
        let num = |k: &[u8]| -> u32 { let o = nl(&buf, k).unwrap() + k.len(); buf[o..].iter().take_while(|c| c.is_ascii_digit()).fold(0, |s, c| s * 10 + (*c - b'0') as u32) };
        let slot = num(b"\"s\":");
        if lo == u32::MAX { lo = slot; }
        hi = hi.max(slot);
        let ok = buf[er + 6..].starts_with(b"null");
        let names: Vec<String> = serde_json::from_slice(&buf[ix + 6..end])?;
        if ok && !names.is_empty() { ok_named += 1; }
        let logs: Vec<String> = names.iter().map(|x| format!("Program log: Instruction: {x}")).collect();
        let list = |o: usize, z: usize| -> Vec<Vec<u8>> { buf[o..z].split(|c| *c == b'"').filter(|x| x.len() > 30).filter_map(|x| bs58::decode(x).into_vec().ok()).collect() };
        let z = sg + buf[sg..].iter().position(|c| *c == b']').unwrap();
        let mut keys = list(sg + 10, z);
        keys.extend(list(mi + 8, pr));
        let Some(x) = arbx::feeds::try_tap_check(slot as u64, num(b"\"i\":") as u64, ok, &logs, &keys, (&[], &[]), std::iter::empty()) else { continue };
        tr += 1;
        let Some((c, k)) = two::coins_of(&x.keys, |k| born.get(&k).is_some_and(|s| *s <= slot)) else { many += 1; by.entry(slot).or_default()[1] += 1; continue };
        if k == 0 { none += 1; if x.keys.iter().any(|k| born.contains_key(k)) { early += 1; } }
        let pump = nl(&buf[pr..ix], b"6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P").is_some();
        if k > 0 { let q = by.entry(slot).or_default(); q[0] += 1; q[2] += pump as u32; }
        let mut in_scope = false;
        for c in &c[..k] { let y = slot - born[c] <= 300; let z = kept.contains(c); in_scope |= y && z && full.get(c).is_none_or(|f| slot <= *f); what[z as usize][y as usize][pump as usize] += 1; }
        let mut set = String::new();
        if in_scope || by_prog.is_some() || !drop.is_empty() {
            let q = String::from_utf8_lossy(&buf[pr + 9..ix]).split('"').filter(|x| x.len() > 30 && !x.starts_with("ComputeBudget") && !x.starts_with("111111111") && !x.starts_with("Token") && !x.starts_with("ATokenG")).map(|x| x[..6].to_string()).collect::<Vec<_>>().join("+");
            if by_prog.is_some() && k > 0 { let n = sets.len() as u32; let z = *sets.entry(q.clone()).or_insert(n); let r = per.entry((slot, z)).or_default(); r[0] += 1; r[1] += in_scope as u32; }
            if in_scope { who.entry(q.clone()).or_default()[pump as usize] += 1; }
            set = q;
        }
        if need && !pump { continue; }
        if !drop.is_empty() && drop.contains(&set) { dropped += 1; continue; }
        for c in &c[..k] { *m.entry((slot, *c, x.payer)).or_default() += 1; }
    }
    println!("lines {n} (slots {lo} to {hi}), successes with a named instruction {ok_named}, tries by the tap's rule {tr}: no coin born yet {none} ({early} name one that is born later), three coins or more {many}");
    if !drop.is_empty() { println!("  left out by their programs ({} sets): {dropped} tries", drop.len()); }
    for (z, n) in ["coins the study leaves out", "coins the study keeps"].iter().enumerate() { for (y, a) in ["older than 300 slots", "at most 300 slots old"].iter().enumerate() { let q = what[z][y]; println!("  {n}, {a}: {} tries, {} of them do not call the pump program", q[0] + q[1], q[0]); } }
    let mut v: Vec<_> = who.into_iter().collect(); v.sort_by_key(|x| std::cmp::Reverse(x.1[0] + x.1[1]));
    println!("  programs of the tries on followed coins (kept, up to 300 slots old, the curve not full; all / without pump): {}", v.iter().take(25).map(|(k, n)| format!("{} {}/{}", if k.is_empty() { "none" } else { k }, n[0] + n[1], n[0])).collect::<Vec<_>>().join(", "));
    let mut w: FxHashMap<(u32, u64, u64), u32> = FxHashMap::default();
    // (whole slots only: the first and last of the piece read may be cut)
    for x in g.iter().filter(|x| x.0 > lo && x.0 < hi) { *w.entry((x.0, x.2, x.3)).or_default() += x.1; }
    let gk: FxHashSet<u64> = g.iter().map(|x| x.2).collect();
    let (mut eq, mut other, mut miss, mut extra, mut out_kept, mut out_n) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    let (mut xc, mut ex): (FxHashSet<u64>, Vec<String>) = Default::default();
    for (k, v) in &w { match m.get(k) { Some(x) if x == v => eq += 1, Some(x) => { other += 1; if ex.len() < 8 { ex.push(format!("slot {} coin {:x} payer {:x}: study {v} tap {x}", k.0, k.1, k.2)); } } None => { miss += 1; if ex.len() < 8 { ex.push(format!("slot {} coin {:x} payer {:x}: study {v}, tap none", k.0, k.1, k.2)); } } } }
    for (k, v) in m.iter().filter(|x| x.0.0 > lo && x.0.0 < hi && !w.contains_key(x.0)) {
        if gk.contains(&k.1) || kept.contains(&k.1) { extra += 1; if gk.contains(&k.1) && ex.len() < 16 { ex.push(format!("slot {} coin {:x} payer {:x}: tap {v}, study none", k.0, k.1, k.2)); } if !gk.contains(&k.1) { out_kept += 1; } } else { out_n += 1; xc.insert(k.1); }
    }
    println!("study's rows in these slots {} : same number {eq} , other number {other} , not in the tap's {miss} | the tap's rows on the study's coins that the study has not {extra} ({out_kept} on coins its table never names) | on coins the study leaves out as a whole (Mayhem, off the curve): {out_n} rows, {} coins", w.len(), xc.len());
    for x in ex { println!("   {x}"); }
    if let Some(p) = by_prog {
        let mut v: Vec<_> = sets.into_iter().map(|(k, n)| (n, k)).collect(); v.sort();
        std::fs::write(format!("{p}.names"), v.iter().map(|x| format!("{}\n", x.1)).collect::<String>())?;
        let mut f = std::io::BufWriter::new(std::fs::File::create(p)?);
        for ((s, z), [x, y]) in &per { for v in [s, z, x, y] { f.write_all(&v.to_le_bytes())?; } }
    }
    if let Some(p) = arg(a, "--by-slot") { let mut f = std::io::BufWriter::new(std::fs::File::create(p)?); for (s, [x, y, z]) in &by { for v in [s, x, y, z] { f.write_all(&v.to_le_bytes())?; } } }
    if let Some(p) = arg(a, "--out") {
        let mut v: Vec<_> = m.into_iter().map(|(k, n)| (k.0, k.1, k.2, n)).collect();
        v.sort_unstable();
        let mut f = std::io::BufWriter::new(std::fs::File::create(&p)?);
        for (s, c, w, n) in &v { f.write_all(&s.to_le_bytes())?; f.write_all(&n.to_le_bytes())?; f.write_all(&c.to_le_bytes())?; f.write_all(&w.to_le_bytes())?; }
        println!("{p}: {} rows", v.len());
    }
    Ok(())
}

/// CANDS: rows of 40 bytes (u32 slot, u32 leader kind, u64 coin, u64 holder, f32 p, f32 money, u32 SELLER's own pick, u32 0), sorted by slot; OUT: 56 bytes an offer
/// (u32 slot, u32 place in the slot's order, u64 coin, u64 holder, u32 own, u32 1 = the one tried when nothing fills, f64 score, limit, size)
fn picks(a: &[String]) -> anyhow::Result<()> {
    let t = pick::Table::load(&a[0], None).map_err(e)?.with(&pick::Rules { size_max: arg(a, "--size-max").map_or(Ok(2.0), |x| x.parse())?, ..Default::default() });
    let b = std::fs::read(&a[1])?;
    let mut f = std::io::BufWriter::new(std::fs::File::create(&a[2])?);
    let r: Vec<&[u8]> = b.chunks_exact(40).collect();
    let mk = |k: u64| { let mut p = [0u8; 32]; p[..8].copy_from_slice(&k.to_le_bytes()); p };
    let (mut i, mut n, mut book) = (0, 0, pick::Book::default());
    while i < r.len() {
        let s = u4(r[i], 0);
        let mut j = i;
        while j < r.len() && u4(r[j], 0) == s { j += 1; }
        let c: Vec<pick::Cand> = r[i..j].iter().filter(|x| f4(x, 24) > 0.0).map(|x| { let mut v = [f32::NAN; pick::OUTS]; v[0] = f4(x, 24); v[1] = f4(x, 28); let q = t.answer(&v, u4(x, 4) as usize); pick::Cand { mint: mk(u8_(x, 8)), holder: u8_(x, 16), score: q.score, at: q.at, big: false } }).collect();
        let own: Vec<_> = r[i..j].iter().filter(|x| u4(x, 32) == 1).map(|x| (mk(u8_(x, 8)), u8_(x, 16))).collect();
        let o = pick::rank(&t, &c, &own, false);
        let w = book.choose(s, &o);
        for (k, o) in o.iter().enumerate() {
            n += 1;
            for x in [s, k as u32] { f.write_all(&x.to_le_bytes())?; }
            f.write_all(&o.mint[..8])?; f.write_all(&o.holder.to_le_bytes())?;
            for x in [o.own as u32, (w == Some(k)) as u32] { f.write_all(&x.to_le_bytes())?; }
            for x in [o.score, o.limit, o.size] { f.write_all(&x.to_le_bytes())?; }
        }
        i = j;
    }
    println!("table {} ({}): {n} offers", t.name, &t.sha256[..12]);
    Ok(())
}

/// one version of the arm over the tape
struct Ver { name: String, m: Model2, t: pick::Table, at: Vec<usize>, k: pick::Rules, d: two::book::Desk, load: [two::load::Load; 2], /// the study's offers: (slot, coin) -> (own, holder, limit, size, score in m)
    want: FxHashMap<(u32, u64), (bool, u64, f64, f64, f64)>, own: FxHashMap<u32, Vec<(u64, u64)>>, us: Vec<f32>, csv: Option<std::io::BufWriter<std::fs::File>>,
    /// both have it / of them the same holder, limit, size; the largest gap of the score (m); only ours; own / of the study's found; fees of the tried slots
    both: usize, same: [usize; 4], gap: f64, only: usize, own_n: usize, ex: Vec<String>, first: [usize; 2], only_first: usize }
/// THE ENGINE'S DESK over one tape
fn desk(a: &[String]) -> anyhow::Result<()> {
    let run = arg(a, "--run").unwrap_or_default();
    let rl = seller_tape::runs(&a[0])?;
    let r = rl.iter().find(|r| r.run == run).ok_or(e(format!("no {run} in {}", a[0])))?;
    let gt = std::fs::read_to_string(&a[0])?.lines().map(|l| l.split_whitespace().map(String::from).collect::<Vec<_>>()).find(|p| p[0] == run).unwrap()[2].clone();
    let (live, no_tries) = (has(a, "--live"), has(a, "--no-tries"));
    let (w, t2) = match (arg(a, "--in"), arg(a, "--wallets")) {
        (Some(p), _) => { let (w, h) = seller_pre::load(&format!("{p}.sl1s"), 1 << 20).map_err(e)?; let (t, _, _) = two::pre::load(&format!("{p}.sl2s"), 1 << 19).map_err(e)?; println!("start files {p}: slot {}, {} wallets, {} triers", h.slot, h.n, t.len()); (w, t) }
        (_, Some(p)) => { let (w, t) = study_wallets(&p)?; println!("the study's records {p}: {} wallets, {} triers", w.len(), t.len()); (w, t) }
        _ => anyhow::bail!("--in or --wallets"),
    };
    let four = |k: &str, d: [u32; 4]| -> anyhow::Result<[u32; 4]> { match arg(a, k) { None => Ok(d), Some(x) => { let v: Vec<u32> = x.split(',').map(|x| x.parse()).collect::<Result<_, _>>()?; v.try_into().map_err(|_| e(format!("{k}: four numbers"))) } } };
    let rates: Vec<f64> = arg(a, "--rates").unwrap_or("130,40".into()).split(',').map(|x| x.parse()).collect::<Result<_, _>>()?;
    let cap = two::load::Cap { k: four("--k", [8; 4])?, lanes: four("--lanes", [1; 4])?, rate: rates[0], lane_rate: rates[1], give_way: two::load::GW_TRUE, fee_cap: arg(a, "--cap").map_or(Ok(f64::INFINITY), |x| x.parse())? };
    let mut vs: Vec<Ver> = Vec::new();
    for (i, _) in a.iter().enumerate().filter(|x| x.1 == "--v") {
        let (n, f) = a[i + 1].split_once('=').ok_or(e("--v NAME=MODEL,TABLE,..".into()))?;
        let f: Vec<&str> = f.split(',').collect();
        let k = pick::Rules { size_max: f.get(2).map_or(Ok(2.0), |x| x.parse())?, bar: f.get(4).map(|x| x.parse()).transpose()?, cut: f.get(5).map(|x| x.parse()).transpose()?, ..Default::default() };
        let (m, t) = (Model2::load(f[0], None, &two::input_names2()).map_err(e)?, pick::Table::load(f[1], None).map_err(e)?);
        let at = t.fit(&m).map_err(e)?;
        let raw = t.clone(); let t = t.with(&k);
        let (mut want, mut own): (FxHashMap<_, _>, FxHashMap<u32, Vec<(u64, u64)>>) = Default::default();
        if let Some(p) = f.get(3).filter(|p| !p.is_empty()) { for l in std::fs::read_to_string(p)?.lines().skip(1) {
            let c: Vec<&str> = l.split(',').collect();
            let (o, s, mi, h) = (c[0] == "SELLER", c[1].parse::<u32>()?, c[2].parse::<u64>()?, c[3].parse::<u64>()?);
            want.insert((s, mi), (o, h, c[5].parse::<f64>()? / 100.0, c[6].parse()?, c[4].parse().unwrap_or(f64::NAN)));
            if o { own.entry(s).or_default().push((mi, h)); }
        } }
        println!("{n}: model {} ({} trees in {} outputs), table {}: {} outputs asked for = {} trees, {} ways to buy, size at most {} | the tries inputs it reads: {} | the study's offers {} ({} SELLER's own)", m.name, m.trees(), m.outs.len(), t.name, at.len(), at.iter().map(|i| m.outs[*i].trees).sum::<usize>(), t.ways(), k.size_max,
            m.tries_read(), want.len(), own.values().map(|v| v.len()).sum::<usize>());
        let mut load = [two::load::Load::default(), two::load::Load::default()]; for l in &mut load { l.cap(cap); }
        let csv = match arg(a, "--csv") { Some(p) => { let mut f = std::io::BufWriter::new(std::fs::File::create(format!("{p}_{n}.csv"))?); writeln!(f, "who,slot,mint8,holder8,score_m,limit,size,leader")?; Some(f) } None => None };
        vs.push(Ver { name: n.into(), m, t, at, k, d: { let mut d = two::book::Desk::default(); d.alt_t = (has(a, "--versions") && vs.is_empty()).then(|| raw.with(&pick::Rules { bar: Some(0.0), cut: Some(two::vers::CUT), ..k })); d }, load, want, own, us: Vec::new(), csv, both: 0, same: [0; 4], gap: 0.0, only: 0, own_n: 0, ex: Vec::new(), first: [0; 2], only_first: 0 });
    }
    let first_v = vs.first().map(|v| v.name.clone()).unwrap_or_default();
    let gold = match a.iter().position(|x| x == "--gold") { Some(i) => Some((std::fs::read(&a[i + 1])?, std::fs::read(&a[i + 2])?)), None => None };
    const GR: usize = UM + 20 + NF2 * 5; const G12: usize = 172;
    let gi_ = gold.as_ref().map(|g| { assert_eq!(g.0.len() / GR, g.1.len() / G12); index(&g.0, GR) });
    // (golden: rows met; outputs compared / over 1e-6 apart / the largest gap; rows to buy: ours, theirs, the same answer, of those limit and size the same; the score's largest gap)
    let mut gn = vec![(0usize, 0usize, 0usize, 0f64, [0usize; 5], 0f64); vs.len()];
    let leads: FxHashMap<u32, u8> = match arg(a, "--leads") { Some(p) => std::fs::read(p)?.chunks_exact(8).map(|b| (u4(b, 0), u4(b, 4) as u8)).collect(), None => Default::default() };
    let own_w: Vec<_> = seller_tape::OWN.iter().map(|s| s.to_string()).chain(arg(a, "--ours").iter().flat_map(|x| x.split(',').map(String::from).collect::<Vec<_>>())).map(|s| arbx::tx::pk(&s)).collect();
    let mut c = Core::new(None, w, &own_w, live);
    let mut t2 = Two::new(t2, &own_w);
    t2.each_row = has(a, "--each-row");
    let t = seller_tape::load(r, !live)?;
    c.new_tape(); t2.forget(); c.last_slot = t.s1; c.keep_x = Some(Vec::new());
    let by: FxHashMap<u64, usize> = t.keys.iter().enumerate().map(|(i, k)| (sl::id8(k), i)).collect();
    let born = |c: &mut Core, l: &seller_tape::Launch| if let Some(&i) = by.get(&l.0) { let mut u = [0u8; 32]; u[..8].copy_from_slice(&l.1.to_le_bytes()); c.create(&t.keys[i], l.2, &u, l.3); };
    let mut la = t.launches.clone(); la.sort_by_key(|l| l.2);
    if !live { for l in &t.launches { born(&mut c, l); } }
    let g = if no_tries { Vec::new() } else { match arg(a, "--tries") { Some(d) => tries(&format!("{d}/A_{run}.bin"))?, None => tries(&gt)? } };
    let s0 = t.s0.max(arg(a, "--start").map_or(Ok(0), |x| x.parse())?);
    let (mut z, mut gi, mut li) = (t.rows.partition_point(|x| x.slot < s0), g.partition_point(|x| x.0 < s0), if live { la.partition_point(|l| l.2 < s0) } else { 0 });
    let (mut out, mut done): (Vec<Named>, Vec<two::book::Would2>) = Default::default();
    // --all: (due, slot, own, coin, holder, bag, coin's SOL, limit, share, size, score, leader kind, why not)
    type Wait = (u32, u32, bool, arbx::tx::Pk, u64, f64, f64, f64, f64, f64, f64, u8, &'static str);
    let mut every = match arg(a, "--all") { Some(p) => { let mut f = std::io::BufWriter::new(std::fs::File::create(p)?); writeln!(f, "own,slot,mint8,holder8,mint,score_m,limit,size,leader,no,trig,early,at,plain,cautious,exit,f,f_plain,f_cautious,next,n_plain,n_cautious,n_exit")?; Some(f) } None => None };
    let mut own_list: FxHashMap<u32, Vec<(u64, u64)>> = Default::default();
    if let Some(p) = arg(a, "--own") { for l in std::fs::read_to_string(p)?.lines().skip(1) { let c: Vec<&str> = l.split(',').collect(); own_list.entry(c[0].parse()?).or_default().push((c[1].parse()?, c[2].parse()?)); } }
    let (mut wait, mut own_miss, mut own_n): (std::collections::VecDeque<Wait>, usize, usize) = Default::default();
    let t0 = Instant::now();
    let mut ver = match arg(a, "--versions") { Some(p) => { let mut f = std::io::BufWriter::new(std::fs::File::create(p)?); writeln!(f, "slot,mint8,holder8,own,lists,limit,sc,early,f1,txs,leader,opened,a_f,a_plain,a_cautious,c_f,c_plain,c_cautious,e_f,e_plain,e_cautious")?; Some((two::vers::Vers::default(), two::vers::Ntx::default(), f)) } None => None };
    let known: Option<FxHashMap<u32, u32>> = match arg(a, "--ntx") { Some(p) => Some(std::fs::read(p)?.chunks_exact(8).map(|b| (u4(b, 0), u4(b, 4))).collect()), None => None };
    let (mut vus, mut vrows) = (Vec::<f32>::new(), Vec::new());
    for s in s0..=t.s1 {
        if live { while li < la.len() && la[li].2 <= s { let l = la[li]; li += 1; born(&mut c, &l); } }
        while z < t.rows.len() && t.rows[z].slot == s { if let Some(v) = ver.as_mut() { v.1.seen(s, t.rows[z].idx); } c.trade(&t.rows[z]); z += 1; }
        if let (Some(v), Some(n)) = (ver.as_mut(), known.as_ref().and_then(|k| k.get(&s))) { v.1.count(s, *n); }
        out.clear(); c.keep_x.as_mut().unwrap().clear();
        c.close(s, &mut out);
        while gi < g.len() && g[gi].0 <= s { let x = g[gi]; t2.tries_n(x.0, x.2, x.3, x.1); gi += 1; }
        t2.close(s, &c);
        let (slot, lead) = (s + 2, leads.get(&(s + 2)).copied().unwrap_or(3));
        for v in vs.iter_mut() {
            let own: Vec<two::book::OwnPick> = v.own.get(&slot).into_iter().flatten().filter_map(|(mi, h)| { let n = out.iter().find(|n| u8_(&n.mint, 0) == *mi && n.holder == *h)?; Some(two::book::OwnPick { mint: n.mint, holder: *h, holder_pk: n.holder_pk, bag: n.bag, v: n.v, age: n.age, xd: n.xd, broken: n.broken }) }).collect();
            let t1 = Instant::now();
            v.d.score_all(&t2, &c, &out, &v.m, &v.at, &v.t, lead, &own);
            let o = v.d.offers(&t2, &c, &out, &own, &v.t, &v.k, lead, false, slot, None);
            v.us.push(t1.elapsed().as_secs_f32() * 1e6);
            if every.is_some() && v.name == first_v {
                for p in &o { wait.push_back((slot + 27, slot, false, p.mint, p.holder, p.bag, p.v, p.limit, p.share, p.size, p.sc, lead, p.no.unwrap_or(""))); }
                for (mi, h) in own_list.get(&slot).into_iter().flatten() {
                    let Some(n) = out.iter().find(|n| u8_(&n.mint, 0) == *mi && n.holder == *h) else { own_miss += 1; continue }; own_n += 1;
                    let w = &v.t.own; let no = if n.broken { "broken" } else if n.v >= arbx::seller_paper::START_MAX { "near_end" } else { "" };
                    wait.push_back((slot + 27, slot, true, n.mint, *h, n.bag, n.v, w.limit.unwrap(), w.share.unwrap(), w.size.unwrap(), f64::NAN, lead, no));
                }
            }
            for (i, p) in o.iter().enumerate() {
                v.own_n += p.own as usize;
                let mi = u8_(&p.mint, 0);
                if let Some(f) = v.csv.as_mut() { writeln!(f, "{},{slot},{mi},{},{:.3},{},{},{lead}", if p.own { "SELLER" } else { "score" }, p.holder, p.sc * 1e3, p.limit * 100.0, p.size)?; }
                match v.want.remove(&(slot, mi)) {
                    Some((w, h, l, z, sc)) => {
                        v.both += 1;
                        let q = [h == p.holder, (l - p.limit).abs() < 1e-9, (z - p.size).abs() < 1e-6, w == p.own];
                        for (n, x) in v.same.iter_mut().zip(q) { *n += x as usize; }
                        if h == p.holder && !w { v.gap = v.gap.max((sc - p.sc * 1e3).abs()); }
                        if q.contains(&false) && v.ex.len() < 6 { v.ex.push(format!("slot {slot} coin {mi:x}: study holder {h} limit {l} size {z} score {sc}, ours {} {} {} {:.3}", p.holder, p.limit, p.size, p.sc * 1e3)); }
                        if i == 0 { v.first[0] += 1; }
                    }
                    None => { v.only += 1; if i == 0 { v.only_first += 1; } if v.ex.len() < 6 { v.ex.push(format!("slot {slot} coin {mi:x}: ours only, holder {} limit {} size {} score {:.3}", p.holder, p.limit, p.size, p.sc * 1e3)); } }
                }
            }
            v.first[1] += !o.is_empty() as usize;
            if let Some((x, ntx, f)) = ver.as_mut().filter(|_| v.name == first_v) {
                let t1 = Instant::now();
                let b = v.d.offers_alt(1, &t2, &c, &out, &own, &v.k, lead, false, slot, None);
                x.put(slot, lead, [o.clone(), b, Vec::new()]);
                x.done(s, &c, ntx, v.t.cost, |_| None, |_| None, &mut vrows);
                vus.push(t1.elapsed().as_secs_f32() * 1e6);
                for r in &vrows { let (p, m) = (&r.pick, |k: usize| if r.p.to[k].is_empty() { if r.p.st.is_empty() { "0,0,0".into() } else { ",,".to_string() } } else { let (f, a, b) = r.p.mean(k); format!("{f:.9},{a:.12},{b:.12}") });
                    writeln!(f, "{},{},{},{},{},{},{:.9},{},{:.9},{},{},{},{},{},{}", p.slot, u8_(&p.mint, 0), p.holder, p.own as u8, r.lists, p.limit * 100.0, p.sc, r.p.early as u8, r.p.f1, r.ntx, p.lead, !r.p.st.is_empty() as u8, m(0), m(1), m(2))?; }
            }
            v.d.put(o, v.k.place);
            v.d.done(s, &c, |l| v.t.try_fee[l.min(3) as usize], v.t.cost, |_| None, &mut done);
            for w in v.d.went.drain(..) { for y in 0..2 { let no = w.no[y].map(|n| match n { pick::No::Busy => 0, pick::No::Tries => 1, pick::No::Same => 2, pick::No::Launch => 3 }); v.load[y].slot(w.slot, w.lead, no, 0.216, 0, false, v.t.try_fee[w.lead.min(3) as usize]); } }
        }
        while let (Some(f), true) = (every.as_mut(), wait.front().is_some_and(|w| w.0 <= s)) {
            let (_, sl, own, mint, h, bag, v0, limit, share, size, sc, lead, no) = wait.pop_front().unwrap();
            let q = c.wallet(h).map(|g| arbx::seller_paper::Ask { s: sl, g, bag, b_max: (bag * share).floor(), v_ref: v0, drop: limit, size: size * 1e9, place: 40, cost: vs[0].t.cost, fresh_only: false, ends: true });
            let r = q.and_then(|q| c.paper(&mint, &q).map(|r| (r, if r.at.is_none() { c.paper_next(&mint, &q) } else { None })));
            write!(f, "{},{sl},{},{h},{},{:.3},{limit},{size},{lead},{},", own as u8, u8_(&mint, 0), bs58::encode(mint).into_string(), sc * 1e3, if r.is_none() { "lost" } else { no })?;
            let Some((r, n)) = r else { writeln!(f, ",,,,,,,,,,,,")?; continue };
            let a = r.at.unwrap_or_default(); let b = n.map(|n| n.2).unwrap_or_default();
            writeln!(f, "{},{},{},{:.6},{:.6},{},{:.4},{:.6},{:.6},{},{:.6},{:.6},{}", r.trig.map_or(-1, |t| t.0 as i64), r.early as u8, r.at.is_some() as u8, a.pnl, a.cautious, a.exit, r.f, r.pnl, r.cautious, n.is_some() as u8, b.pnl, b.cautious, b.exit)?;
        }
        if let (Some(ix), Some(gb)) = (gi_.as_ref(), gold.as_ref()) {
            for (o, x) in out.iter().zip(c.keep_x.as_ref().unwrap()) {
                let Some(&i) = ix.get(&(u8_(&o.mint, 0), o.slot, o.rank)) else { continue };
                let (mut row, mut b) = ([0f32; NF2], [0u8; NF2]);
                t2.row(&c, o, x, &mut row);
                let y = &gb.1[i * G12..(i + 1) * G12];
                for (v, n) in vs.iter().zip(gn.iter_mut()) {
                    // the version's columns: its model's twelve outputs, its score, limit, size
                    let (o12, at) = match v.name.as_str() { "V1" => (25, 73), "V3" => (25, 83), "V2" => (93, 141), "V2_49" => (93, 151), _ => continue };
                    v.m.bins(&row, &mut b);
                    n.0 += 1;
                    let q: Vec<f32> = v.m.outs.iter().map(|o| o.eval(&b)).collect();
                    for (k, q) in q.iter().enumerate() { let d = (f4(y, o12 + 4 * k) as f64 - *q as f64).abs(); n.1 += 1; n.2 += (d > 1e-6) as usize; n.3 = n.3.max(d); }
                    let mut u = [f32::NAN; pick::OUTS]; for (k, a) in v.at.iter().enumerate() { u[k] = q[*a]; }
                    let r = v.t.answer(&u, y[20] as usize);
                    let (sc, l, z) = (f4(y, at), y[at + 4], f4(y, at + 5));
                    n.4[0] += r.at.is_some() as usize; n.4[1] += (l > 0) as usize; n.4[2] += (r.at.is_some() == (l > 0)) as usize;
                    if let (Some(q), true) = (r.at, l > 0) { n.4[3] += 1; n.4[4] += ((q.0 * 100.0 - l as f64).abs() < 1e-6 && (q.1 - z as f64).abs() < 1e-6) as usize; n.5 = n.5.max((r.score - sc as f64).abs()); }
                }
            }
        }
    }
    if every.is_some() { println!("--all: SELLER's own picks found {own_n}, not among the named holders {own_miss}, not judged at the tape's end {}", wait.len()); }
    let days = (t.s1 - s0) as f64 * 0.216 / 86400.0;
    if let Some((x, _, _)) = &ver { println!("{}\n{}\nmicroseconds a slot, versions: {}", x.line(), x.json(), pct(&mut vus)); }
    println!("{run}: slots {} ({days:.2} days), {:.0} s", t.s1 - s0 + 1, t0.elapsed().as_secs_f64());
    for (v, n) in vs.iter_mut().zip(&gn) {
        println!("{}:", v.name);
        if n.0 > 0 { println!("  golden rows {}: outputs compared {}, over 1e-6 apart {}, largest gap {:.1e} | rows to buy ours {} theirs {}, the same answer on {} rows | bought by both {}, of them limit and size the same {}, largest gap of the score {:.1e}", n.0, n.1, n.2, n.3, n.4[0], n.4[1], n.4[2], n.4[3], n.4[4], n.5); }
        let miss = v.want.len();
        let early = v.want.keys().filter(|k| k.0 < s0 + 302).count();
        println!("  picks: ours {} ({} SELLER's own) in {} slots | in both {} : same holder {} limit {} size {} own {} , largest gap of the score {:.1e} m | only the study's {miss} ({early} in the first 300 slots), only ours {} | slots whose first offer is in the study's list {} of {}", v.both + v.only, v.own_n, v.first[1], v.both, v.same[0], v.same[1], v.same[2], v.same[3], v.gap, v.only, v.first[0], v.first[1]);
        for x in &v.ex { println!("     {x}"); }
        for (k, x) in v.want.iter().filter(|k| k.0.0 >= s0 + 302).take(4) { println!("     slot {} coin {:x}: the study's only {x:?}", k.0, k.1); }
        println!("  microseconds a slot, score + rank: {} | rows {}", pct(&mut v.us), v.d.cnt.rows);
        for (y, w) in v.d.way.iter().enumerate() {
            let q = &w.money.all;
            println!("  paper, tries good for {}: tried slots {} fills {} wins {} plain {:+.3} cautious {:+.3} fees {:.3} -> net {:+.3} / {:+.3} | SELLER's own {} slots {} fills {:+.3} | not tried {:?}", ["S only", "S and S+1"][y], q.slots, q.fills, q.wins, q.plain, q.cautious, q.fees, q.plain - q.fees, q.cautious - q.fees, w.money.own.slots, w.money.own.fills, w.money.own.plain - w.money.own.fees, w.no);
            let l = &v.load[y].sum;
            println!("    load a day: wanted {:.0} tried {:.0} (open {:.0}, another coin's tries {:.0}, just sold {:.0}, over the lanes {:.0} slots / {:.0} tries, over the fee cap {:.0}) tries {:.0} fees {:.3}", l.wanted as f64 / days, l.sent as f64 / days, l.open as f64 / days, l.other as f64 / days, l.sold as f64 / days, l.lanes as f64 / days, l.dropped as f64 / days, l.fee_cap as f64 / days, l.tries as f64 / days, l.fees / days);
        }
    }
    Ok(())
}
/// THE BUYER FORECAST over one tape: its inputs and answers for the study's own questions
fn buyers(a: &[String]) -> anyhow::Result<()> {
    use arbx::buyers::{Core as BC, Model, Start, NX};
    let need = |k: &str| arg(a, k).ok_or(e(format!("{k} is missing")));
    let run = need("--run")?; let rl = seller_tape::runs(&a[0])?; let r = rl.iter().find(|r| r.run == run).ok_or(e(format!("no {run}")))?;
    let gt = std::fs::read_to_string(&a[0])?.lines().map(|l| l.split_whitespace().map(String::from).collect::<Vec<_>>()).find(|p| p[0] == run).unwrap()[2].clone();
    let st = Start::from_bytes(&std::fs::read(need("--start")?)?, None).map_err(e)?; println!("start: {} wallets, slot {}", st.key.len(), st.slot);
    let m = arg(a, "--model").map(|p| std::fs::read(&p).map_err(|x| x.to_string()).and_then(|b| Model::from_bytes(&b, None))).transpose().map_err(e)?;
    let ask = std::fs::read(need("--ask")?)?; let n = ask.len() / 32; let mut out = std::io::BufWriter::new(std::fs::File::create(need("--out")?)?);
    let own: Vec<_> = seller_tape::OWN.iter().map(|s| arbx::tx::pk(s)).collect();
    let t = seller_tape::load(r, !has(a, "--live"))?; let mut c = match arg(a, "--asleep") { Some(d) => { let (c, bad) = BC::asleep(&own, st, std::path::Path::new(&d)); if let Some(x) = bad { return Err(e(x)); } c } None => BC::new(&own, st) }; for l in &t.launches { c.create(l.0, l.2, l.3); } if let Some(x) = arg(a, "--idle") { c.idle = x.parse()?; }
    let g = tries(&gt)?; let (mut z, mut gi, mut q) = (0, g.partition_point(|x| x.0 < t.s0), 0); let (mut us, mut ua) = (Vec::<f32>::new(), Vec::<f32>::new()); let t0 = Instant::now(); let mut x = [0f32; NX]; let mut known = 0u64; let mut mb = 0usize;
    // --from SLOT: an engine that starts in the middle of the tape
    let from: u32 = arg(a, "--from").map_or(Ok(t.s0), |x| x.parse())?; z = t.rows.partition_point(|r| r.slot < from); gi = gi.max(g.partition_point(|x| x.0 < from));
    for s in t.s0.max(from)..=t.s1 {
        let b = Instant::now();
        while z < t.rows.len() && t.rows[z].slot == s { c.trade(&t.rows[z]); z += 1; }
        while gi < g.len() && g[gi].0 == s { c.tries_n(s, g[gi].2, g[gi].3, g[gi].1); gi += 1; }
        c.close(s); us.push(b.elapsed().as_nanos() as f32 / 1e3);
        while q < n && u4(&ask, 32 * q) <= s + 2 {
            let k = &ask[32 * q..32 * q + 32]; q += 1; let b = Instant::now(); let ok = u4(k, 0) == s + 2 && c.ask(u8_(k, 8), u8_(k, 16), &mut x); known += ok as u64;
            let f = match m.as_ref() { Some(m) if ok && f4(k, 24).is_finite() => m.say(&x, f4(k, 24), f4(k, 28), u4(k, 4) as u8), _ => f32::NAN }; ua.push(b.elapsed().as_nanos() as f32 / 1e3);
            out.write_all(&(ok as u32).to_le_bytes())?; out.write_all(&f.to_le_bytes())?; for y in &x { out.write_all(&y.to_le_bytes())?; }
        }
        if s % 20_000 == 0 { mb = mb.max(c.bytes() >> 20); }
    }
    while q < n { q += 1; out.write_all(&0u32.to_le_bytes())?; for _ in 0..NX + 1 { out.write_all(&f32::NAN.to_le_bytes())?; } }
    out.flush()?; if let Some(p) = arg(a, "--save") { std::fs::write(&p, c.start().to_bytes())?; std::fs::write(format!("{p}.now"), c.save_now())?; } if let Some(x) = &c.sick { return Err(e(x.clone())); } println!("wallets awake {}, looks (n, median, 99 %, longest us) {:?}, {} MB", c.awake(), c.wake_us(), c.bytes() >> 20);
    println!("{run}: slots {} trades {} tries {} | questions {n}, known {known} | {:?} | wallets {} coins {} at most {mb} MB | {:.0} s", t.s1 - t.s0 + 1, z, gi, c.n, c.wallets(), c.coins(), t0.elapsed().as_secs_f64());
    println!("us a slot: {} | us a question: {}", pct(&mut us), pct(&mut ua)); Ok(())
}
/// SELLER 3 over one tape, for the study's own list: its forecasts, choices, prices and its two books
fn seller3(a: &[String]) -> anyhow::Result<()> {
    use arbx::buyers::{Core as BC, Start, NX}; use arbx::seller3::*;
    let need = |k: &str| arg(a, k).ok_or(e(format!("{k} is missing")));
    let run = need("--run")?; let rl = seller_tape::runs(&a[0])?; let r = rl.iter().find(|r| r.run == run).ok_or(e(format!("no {run}")))?;
    let gt = std::fs::read_to_string(&a[0])?.lines().map(|l| l.split_whitespace().map(String::from).collect::<Vec<_>>()).find(|p| p[0] == run).unwrap()[2].clone();
    let st = Start::from_bytes(&std::fs::read(need("--start")?)?, None).map_err(e)?; println!("start: {} wallets, slot {}", st.key.len(), st.slot);
    let m = Model3::from_bytes(&std::fs::read(need("--model")?)?, None).map_err(e)?; let pl = Places3::embedded(); println!("model {} {}, {} trees; places {}", m.name, m.sha256, m.trees(), pl.sha256);
    let ask = std::fs::read(need("--ask")?)?; let n = ask.len() / 32; let ntx: FxHashMap<u32, u32> = std::fs::read(need("--ntx")?)?.chunks_exact(8).map(|b| (u4(b, 0), u4(b, 4))).collect(); let nt = |s: u32| ntx.get(&s).copied().unwrap_or(0);
    let own: Vec<_> = seller_tape::OWN.iter().map(|s| arbx::tx::pk(s)).collect(); let t = seller_tape::load(r, !has(a, "--live"))?; let mut c = match arg(a, "--asleep") { Some(d) => { let (c, bad) = BC::asleep(&own, st, std::path::Path::new(&d)); if let Some(x) = bad { return Err(e(x)); } c } None => BC::new(&own, st) }; for l in &t.launches { c.create(l.0, l.2, l.3); }
    let g = tries(&gt)?; let (mut z, mut gi, mut q, mut w) = (0, g.partition_point(|x| x.0 < t.s0), 0, 0); let mut x = [0f32; NX]; let mut o = vec![[0u32; 14]; n]; for y in &mut o { y[5] = u32::MAX; }
    let (mut us, mut up) = (Vec::<f32>::new(), Vec::<f32>::new()); let mut b = Books::new(arg(a, "--draws").map_or(Ok(12), |x| x.parse())?);
    if let Some(m) = arg(a, "--most") { b = b.most(m.parse()?, !has(a, "--own-slot")); println!("the sending part's bound: {m} SOL out at once, tries good for {}", if has(a, "--own-slot") { "their own slot" } else { "the next slot too" }); }
    let mut k = [0u64; 6]; let t0 = Instant::now();
    for s in t.s0..=t.s1 {
        while z < t.rows.len() && t.rows[z].slot == s { c.trade(&t.rows[z]); z += 1; }
        while gi < g.len() && g[gi].0 == s { c.tries_n(s, g[gi].2, g[gi].3, g[gi].1); gi += 1; }
        c.close(s);
        while q < n && u4(&ask, 32 * q) <= s + 2 {
            let y = &ask[32 * q..32 * q + 32]; q += 1; if u4(y, 0) != s + 2 { continue; } k[0] += 1; let i = Instant::now(); let ok = c.ask(u8_(y, 8), u8_(y, 16), &mut x);
            let v = if ok { m.say(&x, f4(y, 24), f4(y, 28), u4(y, 4) as u8) } else { continue }; us.push(i.elapsed().as_nanos() as f32 / 1e3);
            let buy = v.size.filter(|_| f4(y, 24) > CUT && u4(y, 4) < 256); k[1] += 1; k[2] += (v.size.is_some() && f4(y, 24) > CUT) as u64; k[3] += buy.is_some() as u64; k[4] += (buy == Some(1)) as u64;
            o[q - 1][..6].copy_from_slice(&[1, v.st1.to_bits(), v.f[0].to_bits(), v.f[1].to_bits(), 0, buy.map_or(u32::MAX, |z| z as u32)]);
        }
        // slot s - WAIT is over for good: its offers are priced and booked
        let mut f = Vec::new(); let l = s - WAIT.min(s);
        while w < q && u4(&ask, 32 * w) <= l {
            let y = &ask[32 * w..32 * w + 32]; w += 1; if u4(y, 0) != l || o[w - 1][5] == u32::MAX { continue; } let i = Instant::now();
            let size = o[w - 1][5] as u8; let lead = u4(y, 4) as u8; let limit = (f4(y, 28) as f64 * 100.0).round() / 100.0;
            let Some(p) = price_of(&c, u8_(y, 8), u8_(y, 16), l, limit, LIMIT_X, lead as usize, [nt(l - 1), nt(l), nt(l + 1)], pl) else { k[5] += 1; continue }; up.push(i.elapsed().as_nanos() as f32 / 1e3);
            o[w - 1][4] = p.f1.to_bits(); for h in 0..2 { for (j, v) in p.mean(h, size as usize).iter().enumerate() { o[w - 1][6 + 4 * h + j] = (*v as f32).to_bits(); } }
            f.push(Offer { s: l, m8: u8_(y, 8), g8: u8_(y, 16), score: f4(y, 24), lead, size, p });
        }
        if !f.is_empty() { b.slot(l, &mut f, pl); }
    }
    std::fs::write(need("--out")?, o.iter().flatten().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())?; if let Some(p) = arg(a, "--save") { std::fs::write(&p, c.start().to_bytes())?; std::fs::write(format!("{p}.now"), c.save_now())?; } if let Some(x) = &c.sick { return Err(e(x.clone())); } println!("wallets awake {}, looks (n, median, 99 %, longest us) {:?}, {} MB", c.awake(), c.wake_us(), c.bytes() >> 20);
    println!("{run}: slots {} questions {} known {} | over 6 m and worth it {} | not refused {}, at 0.98 {} | not priced {} | {:.0} s", t.s1 - t.s0 + 1, k[0], k[1], k[2], k[3], k[4], k[5], t0.elapsed().as_secs_f64());
    println!("us a forecast: {} | us a price: {}", pct(&mut us), pct(&mut up));
    for (h, nm) in SETS.iter().enumerate() { for j in 0..3 { println!("book {nm} from {} on: {:?}", KNOWN[j], b.money_at(h, j)); } println!("book {nm}, the worst: {:?}", b.money(h)); }
    Ok(())
}
