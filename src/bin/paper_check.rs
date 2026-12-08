//! dip70 PAPER — `paper_check`: scores a landing-model version against live, offline. Read-only on its inputs; no RPC, no keys, nothing
//! sent (it never builds a transaction).
//!
//!   paper_check core  --fixture F.jsonl --tape T.ptape --model M.json
//!       CORE PARITY: the prototype's own per-window inputs (the study's exp_core.py) through this build's paper core; per window f / e_net /
//!       var / cond_net against the prototype's.
//!   paper_check run   --journal J.jsonl --run rNNN --tape T.ptape --model M.json [--kinds t2,rearm] [--out O.jsonl] [--compare PP.jsonl]
//!       END TO END on one run: the journal's windows (paper_win: the study's x1 + load_run + m1_events + d9 + p1_run) -> paper per window;
//!       with --compare the prototype's per-window output (exp_pp.py) and every mismatch's class.
//!   paper_check bar   --model M.json --fit r117,.. --runs r122,.. --journal-pat P --tape-pat P [--kinds t2,rearm] [--md OUT.md]
//!       THE OWNER'S BAR per run x arm and pooled (PROOF.md section 5 / 7 / 11): TOTAL within max(0.15, 20 %) or 2 sigma, same sign and fill
//!       agreement >= the model's ideal - 5 points, fill rate +-15 % (and the refined RATE*); "{run}" in the patterns.
//!   paper_check oracle --journal J --run rNNN --tape T --model M [--kinds t2,rearm]
//!       THE ARITHMETIC FIXTURE (PROOF section 2): live's OWN landings instead of the model -> fill / no-fill and per-fill net vs live.

use arbx::paper::{self, MintTape};
use arbx::paper_model::Model;
use arbx::paper_tape::Tape;
use arbx::paper_win::{self as pw, ArmSide, BarWin, Run};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, Write};

fn arg(a: &[String], k: &str) -> Option<String> { a.iter().position(|x| x == k).and_then(|i| a.get(i + 1).cloned()) }
fn need(a: &[String], k: &str) -> String { arg(a, k).unwrap_or_else(|| { eprintln!("paper_check: {k} is required"); std::process::exit(2) }) }

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(|s| s.as_str()) {
        Some("core") => core(&a),
        Some("run") => { let r = run_one(&a, &need(&a, "--run"), &need(&a, "--journal"), &need(&a, "--tape"), true); summary(&r); }
        Some("bar") => bar_mode(&a),
        Some("oracle") => oracle(&a),
        _ => { eprintln!("usage: paper_check core|run|bar|oracle ... (see the file's header)"); std::process::exit(2) }
    }
}

fn model(a: &[String]) -> Model {
    let p = need(a, "--model");
    let m = Model::load(&p).unwrap_or_else(|e| { eprintln!("paper_check: model REFUSED: {e}"); std::process::exit(1) });
    eprintln!("model {} sha256 {} ({} cells, {} sell sets, scheme {:?}, offsets {}, dead lanes {}, tpsl {:?})", m.version, m.sha256, m.cells.len(), m.sell.len(), m.scheme, m.offset_mode, m.dead_lanes, m.tpsl);
    m
}
fn kinds(a: &[String]) -> HashSet<String> { arg(a, "--kinds").unwrap_or_else(|| "t2,rearm".into()).split(',').map(String::from).collect() }

// ------------------------------------------------------------------------------------------------ core parity
fn core(a: &[String]) {
    let m = model(a);
    let mut tape = Tape::read(&need(a, "--tape")).unwrap();
    let f = std::fs::File::open(need(a, "--fixture")).unwrap();
    let (mut n, mut eq_f, mut eq_e, mut eq_v, mut eq_c, mut exact, mut worst) = (0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0f64);
    let mut bad: Vec<String> = Vec::new();
    let mut ours_set: Option<Vec<String>> = None;
    for line in std::io::BufReader::new(f).lines() {
        let line = line.unwrap();
        let v: serde_json::Value = arbx::paper_model::json_parse(line.as_bytes()).unwrap();
        let ours: Vec<String> = v["ours"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        if ours_set.as_ref() != Some(&ours) { tape.set_ours(&ours.iter().cloned().collect()); ours_set = Some(ours); }
        let w = &v["win"];
        let li = |x: &serde_json::Value| paper::LimIn { lim: x[0].as_f64().unwrap_or(f64::NAN), dl: x[1].as_u64(), age: x[2].as_f64().unwrap_or(paper::AGE_UNKNOWN) };
        let win = paper::WinIn {
            group: w["group"].as_str().unwrap().into(), spend: w["spend"].as_u64().unwrap(), buy_cost: w["buy_cost"].as_f64().unwrap_or(110_500.0),
            tries: w["tries"].as_array().unwrap().iter().map(|t| paper::TryIn { s: t[0].as_u64().unwrap(), i: t[1].as_i64().unwrap(), fee: t[2].as_u64().unwrap() }).collect(),
            cs: w["Cs"].as_array().unwrap().iter().map(|x| paper::CrossIn { s: x["s"].as_u64().unwrap(), i: x["i"].as_i64().unwrap(), first_send_slot: x["first_send_slot"].as_u64(),
                inflight: x["inflight"].as_i64().unwrap(), lims_pre: x["lims_pre"].as_array().unwrap().iter().map(li).collect(), lims_post: x["lims_post"].as_array().unwrap().iter().map(li).collect() }).collect(),
            ..Default::default()
        };
        let mint = v["mint"].as_str().unwrap();
        let cv: Option<&MintTape> = tape.by.get(mint);
        let p = paper::paper_window(cv, &win, &m, None);
        let py = &v["py"];
        n += 1;
        let close = |x: f64, y: Option<f64>| match y { Some(y) => (x - y).abs() <= 1e-9 * y.abs().max(1.0), None => x.is_nan() };
        let (bf, be, bv) = (close(p.f, py["f"].as_f64()), close(p.e_net, py["e_net"].as_f64()), close(p.var, py["var"].as_f64()));
        let bc = match (p.cond_net, py["cond_net"].as_f64()) { (None, None) => true, (Some(x), Some(y)) => (x - y).abs() <= 1e-9 * y.abs().max(1.0), _ => false };
        eq_f += bf as usize; eq_e += be as usize; eq_v += bv as usize; eq_c += bc as usize;
        let ex = py["e_net"].as_f64() == Some(p.e_net) && py["f"].as_f64() == Some(p.f) && py["var"].as_f64() == Some(p.var);
        exact += ex as usize;
        if !ex && std::env::var("PAPER_DBG").is_ok() { eprintln!("NONEXACT paths {} {} ncross {} {} buy_cost {} | f {} {} | e_net {:e} {:e} | var {:e} {:e} | cond {:?} {} | gross {} {}", p.paths, py["paths"], p.n_cross, py["n_cross"], win.buy_cost, p.f, py["f"], p.e_net, py["e_net"].as_f64().unwrap_or(0.0), p.var, py["var"].as_f64().unwrap_or(0.0), p.cond_net, py["cond_net"], p.e_gross, py["e_gross"]); }
        worst = worst.max((p.e_net - py["e_net"].as_f64().unwrap_or(0.0)).abs());
        if !(bf && be && bv && bc) && bad.len() < 20 {
            bad.push(format!("{} {} {} | rust f {} e_net {} var {} cond {:?} cell {:?} | py f {} e_net {} var {} cond {} cell {}", v["run"], v["key"], mint, p.f, p.e_net, p.var, p.cond_net, p.cell,
                py["f"], py["e_net"], py["var"], py["cond_net"], py["cell"]));
        }
    }
    println!("CORE PARITY {}: windows {n} | f equal {eq_f} | e_net equal (1e-9 rel) {eq_e} | var equal {eq_v} | cond_net equal {eq_c} | bit-exact (f, e_net, var) {exact} | worst |d e_net| {worst:.3e} lamports",
        need(a, "--fixture"));
    for b in &bad { println!("  MISMATCH {b}"); }
}

// ------------------------------------------------------------------------------------------------ one run end to end
pub struct WinRes { pub key: String, pub kind: String, pub mint: String, pub tape: bool, pub live_net: i64, pub live_filled: bool, pub has_c: bool, pub p: Option<paper::PaperOut>, pub tx_behind: Option<u64>, pub n_tries: usize }

fn run_one(a: &[String], run: &str, journal: &str, tape_path: &str, verbose: bool) -> Vec<WinRes> {
    let m = model(a);
    let ks = kinds(a);
    let t0 = std::time::Instant::now();
    let recs = pw::read_journal(journal, &pw::EVS).unwrap_or_else(|e| { eprintln!("{e}"); std::process::exit(1) });
    let r = Run::from_records(&recs);
    drop(recs);
    let mut tape = Tape::read(tape_path).unwrap_or_else(|e| { eprintln!("{e}"); std::process::exit(1) });
    let ours = r.ours(&tape);
    tape.set_ours(&ours);
    if verbose { eprintln!("{run}: {} records, {} windows ({} run_start), tape {} mints / {} rows, ours {:?} ({:.1} s)", r.n_recs, r.wins.len(), r.run_starts, tape.by.len(), tape.rows(), ours, t0.elapsed().as_secs_f64()); }
    let mut out = Vec::new();
    for w in r.wins.iter().filter(|w| !w.tries.is_empty() && w.mint.is_some() && ks.contains(&w.kind)) {
        let mint = w.mint.clone().unwrap();
        let d = tape.by.get(&mint);
        let (net, ..) = w.live_net();
        let key = format!("[{}, \"{}\", {}]", w.sess, w.kind, w.w.map_or("null".to_string(), |x| x.to_string()));
        let Some(d) = d else {
            out.push(WinRes { key, kind: w.kind.clone(), mint, tape: false, live_net: net, live_filled: w.filled(), has_c: false, p: None, tx_behind: w.tx_behind(), n_tries: w.tries.len() });
            continue;
        };
        let cxs = pw::crossings(w, d, 3);
        let dead = |x: &pw::Att| r.dead(x.path.as_deref().unwrap_or(""), x.t.unwrap_or(0));
        let wi = pw::win_input(w, &cxs, m.dead_lanes, &dead, &ArmSide::default());
        let p = paper::paper_window(Some(d), &wi, &m, None);
        out.push(WinRes { key, kind: w.kind.clone(), mint, tape: true, live_net: net, live_filled: w.filled(), has_c: !cxs.is_empty(), p: Some(p), tx_behind: w.tx_behind(), n_tries: w.tries.len() });
    }
    if let Some(o) = arg(a, "--out") {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&o).unwrap());
        for x in &out {
            writeln!(f, "{}", serde_json::json!({"run": run, "key": x.key, "kind": x.kind, "mint": x.mint, "tape": x.tape, "live_net": x.live_net, "live_filled": x.live_filled,
                "has_C": x.has_c, "n_tries": x.n_tries, "paper": x.p.as_ref().map(|p| p.json())})).unwrap();
        }
    }
    if let Some(c) = arg(a, "--compare") { compare(&out, &c); }
    out
}

fn summary(r: &[WinRes]) {
    let mut by: BTreeMap<String, Vec<&WinRes>> = BTreeMap::new();
    for x in r.iter().filter(|x| x.p.is_some()) { by.entry(x.kind.clone()).or_default().push(x); }
    for (k, v) in by {
        let b = pw::bar(&bw(&v));
        println!("{k}: windows {} w/ C {} live fills {} paper fills {:.1} live {:+.3} paper {:+.3} diff {:+.3} sigma {:.3} z {:+.2}", b.n, b.n_c, b.live_fills, b.paper_fills, b.live, b.paper, b.diff, b.sigma, b.z);
    }
}
fn bw(v: &[&WinRes]) -> Vec<BarWin> {
    v.iter().map(|x| { let p = x.p.as_ref().unwrap(); BarWin { live_filled: x.live_filled, live_net: x.live_net as f64, f: p.f, e_net: p.e_net, cond_net: p.cond_net, var: p.var, has_c: x.has_c, sgn_impl: p.sgn_impl } }).collect()
}

/// the prototype's per-window output vs ours: keyed by (key, mint)
fn compare(out: &[WinRes], path: &str) {
    let f = std::fs::File::open(path).unwrap();
    let mut py: HashMap<(String, String), serde_json::Value> = HashMap::new();
    for line in std::io::BufReader::new(f).lines() {
        let v: serde_json::Value = arbx::paper_model::json_parse(line.unwrap().as_bytes()).unwrap();
        let k = v["key"].as_array().unwrap();
        let key = format!("[{}, \"{}\", {}]", k[0], k[1].as_str().unwrap(), if k[2].is_null() { "null".to_string() } else { k[2].to_string() });
        py.insert((key, v["mint"].as_str().unwrap_or("").to_string()), v);
    }
    let mut cls: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut ex: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    let mut n = 0usize;
    let (mut sum_r, mut sum_p) = (0f64, 0f64);
    let ours: HashSet<(String, String)> = out.iter().map(|x| (x.key.clone(), x.mint.clone())).collect();
    for k in py.keys() { if !ours.contains(k) { *cls.entry("prototype only").or_default() += 1; ex.entry("prototype only").or_default().push(format!("{} {}", k.0, k.1)); } }
    for x in out {
        n += 1;
        let Some(v) = py.get(&(x.key.clone(), x.mint.clone())) else { *cls.entry("rust only").or_default() += 1; ex.entry("rust only").or_default().push(format!("{} {}", x.key, x.mint)); continue };
        let live_eq = v["live_net"].as_i64() == Some(x.live_net) && v["live_filled"].as_bool() == Some(x.live_filled);
        let c = match (&x.p, v["paper"].is_null()) {
            (None, true) => "equal (no tape)",
            (None, false) | (Some(_), true) => "tape coverage",
            (Some(p), false) => {
                let q = &v["paper"];
                sum_r += p.e_net; sum_p += q["e_net"].as_f64().unwrap_or(0.0);
                let ef = q["f"].as_f64().unwrap_or(-1.0);
                let ee = q["e_net"].as_f64().unwrap_or(f64::NAN);
                let ev = q["var"].as_f64().unwrap_or(f64::NAN);
                if p.f == ef && p.e_net == ee && p.var == ev { "bit-exact" }
                else if (p.f - ef).abs() < 1e-12 && (p.e_net - ee).abs() <= 1e-6 * ee.abs().max(1.0) { "equal within 1e-6" }
                else if v["has_C"].as_bool() != Some(x.has_c) { "crossing differs" }
                else if p.n_tries != q["n_tries"].as_u64().unwrap_or(0) as usize { "tries differ (dead lanes)" }
                else if p.cell.as_deref() != q["cell"].as_str() { "cell differs (rebound / in-flight)" }
                else { "value differs" }
            }
        };
        let c = if !live_eq && c.starts_with("bit") { "paper equal, live differs" } else { c };
        *cls.entry(c).or_default() += 1;
        if !c.starts_with("bit") && !c.starts_with("equal") { ex.entry(c).or_default().push(format!("{} {} rust {:?} py f {} e_net {} cell {} | live {} / {}", x.key, x.mint,
            x.p.as_ref().map(|p| (p.f, p.e_net, p.cell.clone(), p.n_tries)), v["paper"]["f"], v["paper"]["e_net"], v["paper"]["cell"], x.live_net, v["live_net"])); }
    }
    println!("E2E PARITY vs {path}: windows {n} (prototype {}) | {} | paper sum rust {:+.6} prototype {:+.6} SOL", py.len(),
        cls.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", "), sum_r / 1e9, sum_p / 1e9);
    for (k, v) in ex { for e in v.iter().take(6) { println!("  [{k}] {e}"); } }
}

// ------------------------------------------------------------------------------------------------ the bar on many runs
fn pf(x: Option<bool>) -> &'static str { match x { None => "-", Some(true) => "PASS", Some(false) => "FAIL" } }
fn bar_mode(a: &[String]) {
    let fit: HashSet<String> = arg(a, "--fit").unwrap_or_default().split(',').filter(|s| !s.is_empty()).map(String::from).collect();
    let runs: Vec<String> = need(a, "--runs").split(',').map(String::from).collect();
    let (jp, tp) = (need(a, "--journal-pat"), need(a, "--tape-pat"));
    let mut md = String::new();
    let ver = model(a).version;
    md += &format!("## paper `{ver}` vs live (fit runs: {})\n\n", { let mut f: Vec<&String> = fit.iter().collect(); f.sort(); f.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(",") });
    md += "| run | arm | set | windows | w/ C | live fills | paper fills | rate rel | live ◎ | paper ◎ | diff ◎ | σ ◎ | z | TOTAL | TOTAL±2σ | same sign (ideal) | agree C (ideal) | SIGN* | AGREE* | RATE | RATE* | OWNER BAR |\n";
    md += "|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n";
    let mut pooled: BTreeMap<(String, &'static str), Vec<BarWin>> = BTreeMap::new();
    let mut per: BTreeMap<(String, &'static str), Vec<pw::Bar>> = BTreeMap::new();
    for run in &runs {
        let res = run_one(a, run, &jp.replace("{run}", run), &tp.replace("{run}", run), true);
        let mut by: BTreeMap<String, Vec<&WinRes>> = BTreeMap::new();
        for x in res.iter().filter(|x| x.p.is_some()) { by.entry(x.kind.clone()).or_default().push(x); }
        let st: &'static str = if fit.contains(run) { "fit" } else { "held-out" };
        for (k, v) in by {
            let w = bw(&v);
            let b = pw::bar(&w);
            md += &format!("| {run} | {k} | {st} | {} | {} | {} | {:.1} | {:+.0}% | {:+.3} | {:+.3} | {:+.3} | {:.3} | {:+.2} | {} | {} | {:.0}% ({:.0}%) | {:.0}% ({:.0}%) | {} | {} | {} | {} | **{}** |\n",
                b.n, b.n_c, b.live_fills, b.paper_fills, b.rate_rel * 100.0, b.live, b.paper, b.diff, b.sigma, b.z, pf(Some(b.total)), pf(Some(b.total2)), b.same_sign * 100.0, b.sign_impl * 100.0,
                b.agree_c * 100.0, b.agree_impl * 100.0, pf(b.sign2), pf(b.agree2), pf(b.rate), pf(b.rate2), if b.owner_ok { "PASS" } else { "FAIL" });
            pooled.entry((k.clone(), st)).or_default().extend(w);
            per.entry((k, st)).or_default().push(b);
        }
    }
    md += "\n### pooled per arm\n\n| arm | set | runs | windows | live fills | paper fills | live ◎ | paper ◎ | paper − live ◎ | σ ◎ | z | runs TOTAL | runs TOTAL±2σ | runs SIGN* | runs AGREE* | runs RATE | runs RATE* | runs OWNER BAR | same sign (ideal) | agree (ideal) | fill rate |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n";
    for ((k, st), w) in &pooled {
        let b = pw::bar(w);
        let L = &per[&(k.clone(), *st)];
        let cnt = |f: &dyn Fn(&pw::Bar) -> Option<bool>| { let v: Vec<bool> = L.iter().filter_map(f).collect(); format!("{}/{}", v.iter().filter(|x| **x).count(), v.len()) };
        md += &format!("| {k} | {st} | {} | {} | {} | {:.1} | {:+.3} | {:+.3} | **{:+.3}** | {:.3} | **{:+.2}** | {} | {} | {} | {} | {} | {} | {} | {:.0}% ({:.0}%) | {:.0}% ({:.0}%) | {:+.0}% |\n",
            L.len(), b.n, b.live_fills, b.paper_fills, b.live, b.paper, b.diff, b.sigma, b.z, cnt(&|x| Some(x.total)), cnt(&|x| Some(x.total2)), cnt(&|x| x.sign2), cnt(&|x| x.agree2),
            cnt(&|x| x.rate), cnt(&|x| x.rate2), cnt(&|x| Some(x.owner_ok)), b.same_sign * 100.0, b.sign_impl * 100.0, b.agree_c * 100.0, b.agree_impl * 100.0, b.rate_rel * 100.0);
    }
    md += "\nOWNER BAR (8 Dec): TOTAL within max(0.15 ◎, 20 %) OR within 2σ; same sign and fill agreement ≥ the model's ideal − 5 points (SIGN*, AGREE*); fill rate ±15 % (RATE). RATE* = PROOF §7's refined line (±max(15 %, 2 sd of the fill count)).\n";
    print!("{md}");
    if let Some(o) = arg(a, "--md") { std::fs::write(o, &md).unwrap(); }
}

// ------------------------------------------------------------------------------------------------ the arithmetic fixture
/// PROOF section 2 (d1_oracle): (A) the window's OWN landing pattern as the only library pattern -> does the fill rule reproduce the live
/// fill / no-fill; (B) the live fill position + the live sell landing replayed on our curve -> paper net vs live net per fill
fn oracle(a: &[String]) {
    let m = model(a);
    let ks = kinds(a);
    let run = need(a, "--run");
    let recs = pw::read_journal(&need(a, "--journal"), &pw::EVS).unwrap();
    let r = Run::from_records(&recs);
    drop(recs);
    let mut tape = Tape::read(&need(a, "--tape")).unwrap();
    let ours = r.ours(&tape);
    tape.set_ours(&ours);
    let (mut same, mut other, mut neither, mut lonly, mut ponly, mut nc) = (0, 0, 0, 0, 0, 0);
    let mut diffs: Vec<f64> = Vec::new();
    let (mut sp, mut sl) = (0f64, 0f64);
    let (mut nobill_p, mut nobill_l) = (0f64, 0f64);
    for w in r.wins.iter().filter(|w| !w.tries.is_empty() && w.mint.is_some() && ks.contains(&w.kind)) {
        let Some(d) = tape.by.get(w.mint.as_ref().unwrap()) else { continue };
        let cxs = pw::crossings(w, d, 3);
        let dead = |x: &pw::Att| r.dead(x.path.as_deref().unwrap_or(""), x.t.unwrap_or(0));
        let wi = pw::win_input(w, &cxs, m.dead_lanes, &dead, &ArmSide::default());
        if let Some(c) = cxs.first() {
            nc += 1;
            // our landed tries after C in landing order (the window's own pattern)
            let mut landed: Vec<(u64, i64, &pw::Att)> = w.tries.iter().filter_map(|x| { let l = w.land(&x.sig)?; if l.res.is_none() || l.res.as_deref() == Some("unseen") { return None; }
                Some((l.slot?, l.idx?, x)) }).filter(|(s, i, _)| (*s, *i) > (c.s, c.i)).collect();
            landed.sort_by_key(|x| (x.0, x.1));
            // the prototype's pattern keeps the first 60 landed tries after C (m1_events: after[:60])
            landed.truncate(60);
            let mut fill = None;
            for (s, i, x) in &landed {
                let Some(st) = d.state_before(paper::pos(*s, *i, 0)) else { continue };
                let Some(lim) = x.lim else { continue };
                if st.0 as f64 / st.1 as f64 <= lim * (1.0 + 1e-12) { fill = Some((*s, *i)); break; }
            }
            let lf = w.fill.as_ref().map(|f| (f["slot"].as_u64().unwrap_or(0), f["idx"].as_i64().unwrap_or(-1)));
            match (fill, lf) { (Some(p), Some(l)) => { if p == l { same += 1 } else { other += 1 } } (Some(_), None) => ponly += 1, (None, Some(_)) => lonly += 1, (None, None) => neither += 1 }
        } else if w.fill.is_none() {
            // no crossing: the failed-try bill alone
            let lr = m.land_rate_of(&w.kind);
            nobill_p -= lr * wi.tries.iter().map(|t| t.fee).sum::<u64>() as f64;
            nobill_l += w.live_net().0 as f64;
        }
        // (B) the live fill + the live sell landing on our curve
        let (Some(cl), Some(_)) = (w.close.as_ref(), w.fill.as_ref()) else { continue };
        let (Some(land), Some(sell)) = (cl["land"].as_array(), cl["sell_land"].as_array()) else { continue };
        if cl["rounds"].as_u64().unwrap_or(1) != 1 { continue; }
        let (bs, bi, ss, si) = (land[0].as_u64().unwrap_or(0), land[1].as_i64().unwrap_or(0), sell[0].as_u64().unwrap_or(0), sell[1].as_i64().unwrap_or(0));
        let p = paper::pos(bs, bi, 0);
        let Some(st) = d.state_before(p) else { continue };
        let spend = w.tries.first().and_then(|x| x.spend).unwrap_or(0) as i128;
        let (sol_in, tok) = paper::buy_tokens(st.0, st.1, spend);
        let k0 = d.k_before(p);
        let (vs, vt) = d.replay(k0, (st.0 + sol_in, st.1 - tok), paper::pos(ss, si, 0));
        let (sn, _) = paper::sell_net(vs, vt, tok);
        let pn = sn as f64 - spend as f64 - wi.buy_cost - 1_265_000.0 - paper::ATA_NET;
        let (_, real, rent, _) = w.live_net();
        let ln = (real + rent) as f64;
        diffs.push((pn - ln) / 1e6);
        sp += pn; sl += ln;
    }
    let n = diffs.len();
    let within = diffs.iter().filter(|x| x.abs() < 1.0).count();
    let mut s = diffs.clone();
    s.sort_by(|x, y| x.partial_cmp(y).unwrap());
    let med = if n > 0 { paper::np_median(&s) } else { f64::NAN };
    let agree = same + other + neither;
    println!("ORACLE {run}: (A) windows with a crossing {nc}: fill rule reproduces live's fill / no-fill in {agree} ({:.1}%) = {same} same position + {other} other position + {neither} neither; live only {lonly}, paper only {ponly} | (B) fills {n}: |paper - live| < 1 mSOL {within} ({:.1}%), median {med:+.3} mSOL, total paper {:+.3} live {:+.3} SOL | no-crossing bill paper {:+.4} live {:+.4} SOL",
        if nc > 0 { 100.0 * agree as f64 / nc as f64 } else { f64::NAN }, if n > 0 { 100.0 * within as f64 / n as f64 } else { f64::NAN }, sp / 1e9, sl / 1e9, nobill_p / 1e9, nobill_l / 1e9);
    println!("ORACLE_COUNTS {run} {nc} {agree} {n} {within}");
}
