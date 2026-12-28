// dip112 SWEEP: the arm's core over recorded tapes (offline; reads files, sends nothing). The same library as the engine.
//   sweep_replay rows  RUNS.txt FROM TO MODEL.sw1m OUT_PREFIX [state=X.sw1s] [ntx=true|seen] [idle]   every row of tape TO (inputs, chance, worth) -> OUT_PREFIX.rows; every sale's record -> .evs; tapes FROM .. TO are walked for the sellers' records
//   sweep_replay state RUNS.txt FROM TO MODEL.sw1m OUT.sw1s [upto=SLOT]                               the start file: the sellers' records at the end of tape TO
//   sweep_replay picks RUNS.txt FROM TO MODEL.sw1m OUT.tsv [state=..] [ntx=..] [h=..] [v=..] [size=..] [late=..] [quiet=..] [cap=..] [refuse=FILE: coins whose launch the live gate refuses, one a line]   what SWEEP names on tape TO and its paper
//   sweep_replay look X.sw1s MODEL.sw1m                                                              both files read by the engine's own readers
// RUNS.txt: run, tape prefix, -, -, the next tape's first slot (0: none). ntx=true (default): the slots' real number of txs from the tape; seen: the highest place of a pump trade, as the engine knows it.
use arbx::seller_tape as st;
use arbx::sweep::book::{Book, Fact, Set};
use arbx::sweep::model::{Model, NF};
use arbx::sweep::{rec, Core};
use arbx::tx::{b58, pk};
use std::io::Write;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    if a.len() == 4 && a[1] == "look" {
        let ((r, h), m) = (rec::load(&a[2]).map_err(anyhow::Error::msg)?, Model::load(&a[3], None).map_err(anyhow::Error::msg)?);
        println!("{} sales of {} wallets up to slot {} | model {} {} ({} trees, bars {} / {}, late {} quiet {} cap {})", h.n, r.wallets(), h.slot, m.name, &m.sha256[..12], m.trees(), m.rule.h, m.rule.v, m.rule.late, m.rule.quiet, m.rule.cap);
        return Ok(());
    }
    if a.len() < 7 { anyhow::bail!("see the top of src/bin/sweep_replay.rs"); }
    let (what, mut runs, from, to, out) = (a[1].as_str(), st::runs(&a[2])?, &a[3], &a[4], &a[6]);
    // (no launch list is needed: a coin is born where its first trade starts from 30 SOL)
    for r in &mut runs { r.lau.clear(); }
    let m = Model::load(&a[5], None).map_err(anyhow::Error::msg)?;
    let opt = |k: &str| a[7..].iter().find_map(|x| x.strip_prefix(k).and_then(|x| x.strip_prefix('=')));
    let num = |k: &str, d: f64| opt(k).map_or(d, |x| x.parse().unwrap());
    let own: Vec<_> = st::OWN.iter().map(|w| pk(w)).collect();
    let recs = match opt("state") { Some(p) => { let (r, h) = rec::load(p).map_err(anyhow::Error::msg)?; eprintln!("start file {p}: {} sales of {} wallets up to slot {}", h.n, r.wallets(), h.slot); r } None => rec::Recs::default() };
    let mut c = Core::new(recs, m.sub.clone(), &own);
    c.keep = !a.iter().any(|x| x == "idle");
    let (seen, upto) = (opt("ntx") == Some("seen"), num("upto", 0.0) as u32);
    let list: Vec<&st::RunLine> = runs.iter().filter(|r| r.run >= *from && r.run <= *to).collect();
    let set = Set { h: num("h", m.rule.h) as f32, v: num("v", m.rule.v) as f32, size: (num("size", 0.49) * 1e9) as u64, drop: 0.08, share: 0.501, late: num("late", m.rule.late as f64) as u32, quiet: num("quiet", m.rule.quiet as f64) as u32, cap: num("cap", m.rule.cap as f64) as u32 };
    let refuse: std::collections::HashSet<_> = match opt("refuse") { Some(p) => std::fs::read_to_string(p)?.split_whitespace().map(pk).collect(), None => Default::default() };
    let mut last = 0;
    for r in &list {
        let t0 = std::time::Instant::now();
        let me = r.run == *to;
        let tape = st::load(r, false)?;
        let sl: Vec<(u32, u32)> = std::fs::read(format!("{}.sl.bin", r.prefix))?.chunks_exact(12).map(|b| (u32::from_le_bytes(b[..4].try_into().unwrap()), u32::from_le_bytes(b[4..8].try_into().unwrap()))).filter(|x| r.next == 0 || x.0 < r.next).collect();
        let (s0, mut s1) = (sl.iter().map(|x| x.0).min().unwrap(), sl.iter().map(|x| x.0).max().unwrap());
        if upto > 0 { s1 = s1.min(upto); }
        let mut n = vec![0u32; (s1 - s0) as usize + 64];
        for x in &sl { if x.0 <= s1 { n[(x.0 - s0) as usize] = x.1; } }
        // each tape for itself, as the study: its coins are known from it alone, the sellers' records go on
        c.forget(); c.t = 0;
        let mut evs = std::io::BufWriter::new(if me && what == "rows" { Some(std::fs::File::create(format!("{out}.evs"))?) } else { None }.map_or_else(|| Box::new(std::io::sink()) as Box<dyn Write>, |f| Box::new(f)));
        let mut rf = std::io::BufWriter::with_capacity(1 << 20, match (me, what) { (true, "rows") => Box::new(std::fs::File::create(format!("{out}.rows"))?) as Box<dyn Write>, (true, "picks") => Box::new(std::fs::File::create(out)?), _ => Box::new(std::io::sink()) });
        if me && what == "picks" { writeln!(rf, "S\tmint\tholder\tm\tg\tbag\tvref\th\tv\tnth\tof\twhy\tsold1\tsold\tsold2\tf\tplain\tcautious\tdraw")?; }
        if me && what == "rows" { c.evs = Some(Vec::new()); }
        let (mut o, mut w, mut b, mut i, mut us, mut slots) = (Vec::new(), Vec::new(), Book::default(), 0usize, Vec::new(), 0u64);
        for s in s0..=s1 + 40 {
            // (the slots behind the tape's end only let the last results come in: the study cuts its rows at the last slot)
            if !seen && s <= s1 { c.count(s, n[(s - s0) as usize]); }
            while i < tape.rows.len() && tape.rows[i].slot <= s && s <= s1 { c.trade(&tape.rows[i]); i += 1; }
            let t1 = std::time::Instant::now();
            c.close(s, &mut o);
            if s > s1 { o.clear(); }
            slots += 1;
            if !me { continue; }
            if what == "rows" {
                for x in o.iter().filter(|x| x.s <= s1) {
                    let (h, v) = m.both(&x.x);
                    rf.write_all(&x.m.to_le_bytes())?; rf.write_all(&x.g.to_le_bytes())?; rf.write_all(&x.s.to_le_bytes())?; rf.write_all(&h.to_le_bytes())?; rf.write_all(&v.to_le_bytes())?; rf.write_all(&0u32.to_le_bytes())?; rf.write_all(&x.bag.to_le_bytes())?; rf.write_all(&x.vref.to_le_bytes())?;
                    for y in x.x { rf.write_all(&y.to_le_bytes())?; }
                }
                for e in c.evs.as_mut().unwrap().drain(..) { for y in [e.g, e.m] { evs.write_all(&y.to_le_bytes())?; } evs.write_all(&e.s.to_le_bytes())?; for y in [e.f, e.p, e.a, e.q] { evs.write_all(&y.to_le_bytes())?; } evs.write_all(&e.kind.to_le_bytes())?; evs.write_all(&e.gap.to_le_bytes())?; }
            }
            if what == "picks" {
                let v = b.name(&m, &mut o, set, false);
                us.push(t1.elapsed().as_nanos() as f64 / 1e3);
                b.put(v.into_iter().filter(|x| x.r.s <= s1).collect());
                b.done(s, &c, &m, |_, n| Fact { launch: refuse.contains(&n.r.mint).then_some("mayhem"), ..Default::default() }, &mut w);
                for x in &w { let r = &x.n.r; writeln!(rf, "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.4}\t{:.4}\t{:.4}\t{:.6}\t{:.9}\t{:.9}\t{}", r.s, b58(&r.mint), b58(&r.holder), r.m, r.g, r.bag, r.vref, x.n.h, x.n.v, x.n.nth, x.n.of, x.why.unwrap_or("tried"), x.sold[0], x.sold[1], x.sold[2], x.f, x.plain, x.cautious, x.draw.map_or(String::new(), |g| format!("{:.6},{:.6},{},{}", g.plain, g.cautious, g.buy, g.exit)))?; }
            }
        }
        rf.flush()?; evs.flush()?;
        last = s1;
        eprintln!("{} slots {s0}..{s1} ({slots}) {} trades | {:?} | records {} of {} wallets | {:.1} s", r.run, tape.rows.len(), c.n, c.recs.len(), c.recs.wallets(), t0.elapsed().as_secs_f64());
        if what == "picks" && me { us.sort_by(f64::total_cmp); let q = |p: f64| us[((us.len() - 1) as f64 * p) as usize]; let z = b.sum; let (np, nc) = z.net();
            eprintln!("named {} in {} slots | tried {} buys {:.1} net {np:+.3} / {nc:+.3} | drawn: {} buys net {:+.3} / {:+.3} | not tried {:?} | a slot {:.0} us, 99 % {:.0}, most {:.0} | {} coins {} wallets | refused launches, apart: {} tried {:.1} buys net {:+.3} / {:+.3}", b.named, b.slots, z.slots, z.buys, z.fills, z.d_plain - z.fees(), z.d_cautious - z.fees(), b.no, q(0.5), q(0.99), q(1.0), c.coins(), c.wallets(), b.refused.slots, b.refused.buys, b.refused.net().0, b.refused.net().1); }
    }
    if what == "state" { let (n, by) = rec::save(out, &c.recs, last, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs(), serde_json::json!({"by": "sweep_replay", "tapes": list.iter().map(|r| r.run.clone()).collect::<Vec<_>>(), "model": m.name}))?; println!("{out}: {n} sales, {by} bytes, up to slot {last}"); }
    let _ = NF;
    Ok(())
}
