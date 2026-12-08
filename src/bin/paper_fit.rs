//! dip70 PAPER — `paper_fit`: builds a landing-model version from live journals + tapes (the study's m1_events + m2_model, ported), and
//! picks a model scheme by leave-one-run-out on the fit runs only (DESIGN section 4, PROOF section 4). Read-only on its inputs; no RPC,
//! no keys, nothing sent.
//!
//!   paper_fit fit  --version vN --runs r117,..,r121 --journal-pat P --tape-pat P --out M.json
//!                  [--scheme rb,flb] [--offset ratio] [--sell-bk] [--sell-pos] [--dead-lanes] [--tpsl 0.2] [--kinds t2,rearm] [--nlib 50] [--min-cell 40]
//!       the model file, written as the study's json.dumps(M, sort_keys=True) (byte-identical on the same inputs: its sha256 is the version's id)
//!   paper_fit loro --runs r117,..,r121 --journal-pat P --tape-pat P --variants "D2=ratio:rb,flb:bk;V2c=ratio:rb,flb:bk,pos,dead,tpsl"
//!       LEAVE ONE RUN OUT: each fit run scored by a model fitted on the others; per variant the pooled z of each arm and Σ|z| (the
//!       criterion: smallest Σ|z| over T2 + RA; tie-break: runs inside TOTAL ± 2σ)

use arbx::paper::{self, MintTape};
use arbx::paper_model::Model;
use arbx::paper_tape::Tape;
use arbx::paper_win::{self as pw, ArmSide, Run, Tc};
use std::collections::{BTreeMap, HashMap, HashSet};

fn arg(a: &[String], k: &str) -> Option<String> { a.iter().position(|x| x == k).and_then(|i| a.get(i + 1).cloned()) }
fn need(a: &[String], k: &str) -> String { arg(a, k).unwrap_or_else(|| { eprintln!("paper_fit: {k} is required"); std::process::exit(2) }) }
fn has(a: &[String], k: &str) -> bool { a.iter().any(|x| x == k) }

// ------------------------------------------------------------------------------------------------ Python's json.dumps(sort_keys=True)
#[derive(Clone, Debug)]
enum Py { Int(i64), F(f64), B(bool), S(String), N, L(Vec<Py>), D(BTreeMap<String, Py>) }
/// float.__repr__: the shortest round-trip digits; fixed notation for 1e-4 <= |x| < 1e16, else d.ddde±XX
fn py_float(x: f64) -> String {
    if x.is_nan() { return "NaN".into(); }
    if x.is_infinite() { return if x > 0.0 { "Infinity".into() } else { "-Infinity".into() }; }
    if x == 0.0 { return if x.is_sign_negative() { "-0.0".into() } else { "0.0".into() }; }
    let e = format!("{:e}", x.abs());
    let (m, ex) = e.split_once('e').unwrap();
    let ex: i32 = ex.parse().unwrap();
    let digits: String = m.chars().filter(|c| *c != '.').collect();
    let sign = if x < 0.0 { "-" } else { "" };
    if (-4..16).contains(&ex) {
        if ex >= 0 {
            let ip = ex as usize + 1;
            let (a, b) = if digits.len() > ip { (digits[..ip].to_string(), digits[ip..].to_string()) } else { (format!("{digits}{}", "0".repeat(ip - digits.len())), String::new()) };
            format!("{sign}{a}.{}", if b.is_empty() { "0".to_string() } else { b })
        } else {
            format!("{sign}0.{}{digits}", "0".repeat((-ex - 1) as usize))
        }
    } else {
        let mm = if digits.len() > 1 { format!("{}.{}", &digits[..1], &digits[1..]) } else { digits.clone() };
        format!("{sign}{mm}e{}{:02}", if ex < 0 { "-" } else { "+" }, ex.abs())
    }
}
fn dump(v: &Py, o: &mut String) {
    match v {
        Py::Int(i) => o.push_str(&i.to_string()),
        Py::F(x) => o.push_str(&py_float(*x)),
        Py::B(b) => o.push_str(if *b { "true" } else { "false" }),
        Py::N => o.push_str("null"),
        Py::S(s) => o.push_str(&serde_json::to_string(s).unwrap()),
        Py::L(l) => { o.push('['); for (k, x) in l.iter().enumerate() { if k > 0 { o.push_str(", "); } dump(x, o); } o.push(']'); }
        Py::D(d) => { o.push('{'); for (k, (key, x)) in d.iter().enumerate() { if k > 0 { o.push_str(", "); } o.push_str(&serde_json::to_string(key).unwrap()); o.push_str(": "); dump(x, o); } o.push('}'); }
    }
}
/// Python's round(x, 2)
fn round2(x: f64) -> f64 { format!("{x:.2}").parse().unwrap() }

// ------------------------------------------------------------------------------------------------ the fit's events (m1_events)
/// one T2 / RA window's facts for the fit
struct Ev {
    kind: String, has_tape: bool, n_landed: usize, n_tries: usize,
    /// the first crossing: (slot, idx), p_pre, p_post, tC, first send slot, reb, nb, n60, the landed tries after C (s, i, lim, pre, age)
    c: Option<(u64, i64, Option<f64>, f64, Option<Tc>, Option<u64>, Option<i64>, i64, i64, Vec<(u64, i64, Option<f64>, bool, Option<f64>)>)>,
    close: Option<serde_json::Value>,
}

fn events(run: &str, jp: &str, tp: &str, ks: &HashSet<String>) -> (Vec<Ev>, Run, Tape) {
    let recs = pw::read_journal(&jp.replace("{run}", run), &pw::EVS).unwrap_or_else(|e| { eprintln!("{e}"); std::process::exit(1) });
    let r = Run::from_records(&recs);
    drop(recs);
    let mut tape = Tape::read(&tp.replace("{run}", run)).unwrap_or_else(|e| { eprintln!("{e}"); std::process::exit(1) });
    let ours = r.ours(&tape);
    tape.set_ours(&ours);
    let mut out = Vec::new();
    for w in r.wins.iter().filter(|w| !w.tries.is_empty() && w.mint.is_some() && ks.contains(&w.kind)) {
        let landed: Vec<(u64, i64, &pw::Att)> = w.tries.iter().filter_map(|a| {
            let l = w.land(&a.sig)?;
            if l.res.is_none() || l.res.as_deref() == Some("unseen") || l.slot.unwrap_or(0) == 0 { return None; }
            Some((l.slot?, l.idx?, a))
        }).collect();
        let d = tape.by.get(w.mint.as_ref().unwrap());
        let mut ev = Ev { kind: w.kind.clone(), has_tape: d.is_some(), n_landed: landed.len(), n_tries: w.tries.len(), c: None, close: w.close.clone() };
        if let Some(d) = d {
            let cxs = pw::crossings(w, d, 1);
            if let Some(c) = cxs.first() {
                let pc = paper::pos(c.s, c.i, 0);
                let pc9 = paper::pos(c.s, c.i, 9);
                let _ = pc9;
                let mut after: Vec<&(u64, i64, &pw::Att)> = landed.iter().filter(|(s, i, _)| (*s, *i) > (c.s, c.i)).collect();
                after.sort_by_key(|x| (x.0, x.1));
                after.truncate(60);
                let la: Vec<(u64, i64, Option<f64>, bool, Option<f64>)> = after.iter().map(|(s, i, a)| {
                    let pre = a.pos.is_some_and(|p| paper::pos(p.0, p.1, 9) < pc);
                    let age = match (c.tc, a.t.filter(|t| *t != 0)) { (Some(tc), Some(t)) => Some(tc.age_ms(t)), _ => None };
                    (*s, *i, a.lim, pre, age)
                }).collect();
                // the market after C: the latest try signed before C with a limit (send order)
                let lim0 = w.tries.iter().rev().find(|a| a.pos.is_some_and(|p| paper::pos(p.0, p.1, 9) < pc) && a.lim.is_some_and(|l| l != 0.0)).and_then(|a| a.lim);
                let (reb, nb) = paper::contest(d, c.s, c.i, lim0, 2);
                let n60 = match c.tc { Some(tc) => w.tries.iter().filter(|a| a.pos.is_some()).filter(|a| a.t.is_some_and(|t| t != 0 && (0.0..=60.0).contains(&tc.age_ms(t)))).count() as i64, None => 0 };
                ev.c = Some((c.s, c.i, c.p_pre, c.p_post, c.tc, c.first_send_slot, reb, nb, n60, la));
            }
        }
        out.push(ev);
    }
    (out, r, tape)
}

#[derive(Clone, Debug)]
struct Variant { name: String, offmode: String, scheme: Vec<String>, sellbk: bool, sellpos: bool, deadl: bool, tpsl: Option<f64> }

/// THE FIT (m2_model): the frozen model's JSON bytes
fn fit(version: &str, fit_runs: &[String], evs: &[&Ev], v: &Variant, ks: &HashSet<String>, nlib: usize, min_cell: usize) -> Vec<u8> {
    const INF: i64 = 1_000_000_000;
    let mut pats: BTreeMap<String, Vec<(i64, Vec<Py>)>> = BTreeMap::new();
    let mut pats_order: Vec<String> = Vec::new();
    for e in evs.iter().filter(|e| e.has_tape) {
        let Some((cs, ci, pp, pq, tc, fss, reb, nb, n60, la)) = &e.c else { continue };
        let mut pat: Vec<Py> = Vec::new();
        let mut x1 = INF;
        for (s, i, lim, pre, age) in la {
            let Some(age) = age else { continue };
            let pp_ok = pp.is_some_and(|x| x != 0.0);
            if *s > cs + 2 || lim.is_none() || !pp_ok || *pq == 0.0 { continue; }
            let off = match v.offmode.as_str() {
                "ratio" => match reb { Some(rb) if *s == *cs && 0 < *rb && *rb < 100_000 => 2_000_000 + paper::py_round(1000.0 * (i - ci) as f64 / *rb as f64), _ => if *s == *cs { i - ci } else { (s - cs) as i64 * 100_000 + i } },
                "reb" => match reb { Some(rb) if *s == *cs && *rb < 100_000 => 1_000_000 + (i - ci) - rb, _ => if *s == *cs { i - ci } else { (s - cs) as i64 * 100_000 + i } },
                _ => if *s == *cs { i - ci } else { (s - cs) as i64 * 100_000 + i },
            };
            if pat.is_empty() { x1 = off; }
            let l = lim.unwrap();
            pat.push(Py::L(vec![Py::Int(off), Py::B(*pre), Py::F(round2(*age)), Py::F(l / pp.unwrap()), Py::F(l / pq)]));
            if pat.len() >= 30 { break; }
        }
        if tc.is_none() { continue; }
        let f = paper::features(&e.kind, *cs, *ci, *fss, *n60, *reb, *nb);
        for k in paper::cell_keys(&v.scheme, &f) {
            if !pats.contains_key(&k) { pats_order.push(k.clone()); }
            pats.entry(k).or_default().push((x1, pat.clone()));
        }
    }
    let mut cells = BTreeMap::new();
    let mut cell_n = BTreeMap::new();
    for (k, l) in &pats {
        cell_n.insert(k.clone(), Py::Int(l.len() as i64));
        if l.len() < min_cell && !k.starts_with('*') { continue; }
        let mut l = l.clone();
        l.sort_by_key(|t| (t.0, t.1.len()));
        let n = l.len();
        let m = nlib.min(n);
        let sel: Vec<Py> = (0..m).map(|j| Py::L(l[(((j as f64) + 0.5) * n as f64 / m as f64) as usize].1.clone())).collect();
        cells.insert(k.clone(), Py::L(sel));
    }
    // the sell landing sets
    let mut sell: BTreeMap<String, Vec<(i64, i64)>> = BTreeMap::new();
    for e in evs.iter().filter(|e| e.has_tape) {
        let Some(c) = &e.close else { continue };
        let (Some(land), Some(sl)) = (c.get("land").and_then(|x| x.as_array()).filter(|a| a.len() >= 2), c.get("sell_land").and_then(|x| x.as_array()).filter(|a| a.len() >= 2)) else { continue };
        if (e.kind == "t2" || e.kind == "rearm") && c.get("exit_why").and_then(|x| x.as_str()) != Some("time-ms") { continue; }
        let (bs, bi, ss, si) = (land[0].as_i64().unwrap_or(0), land[1].as_i64().unwrap_or(0), sl[0].as_i64().unwrap_or(0), sl[1].as_i64().unwrap_or(0));
        let cap = if e.kind == "t2" || e.kind == "rearm" { 4 } else { 60 };
        if cap < ss - bs { continue; }
        let ds = ss - bs;
        if ds < 0 { continue; }
        let ent = (ds, if ds == 0 { si - bi } else { si });
        sell.entry(e.kind.clone()).or_default().push(ent); sell.entry("*".into()).or_default().push(ent);
        if v.sellbk {
            let bk = if bi < 150 { "b0" } else if bi < 400 { "b1" } else { "b2" };
            sell.entry(format!("{}|{bk}", e.kind)).or_default().push(ent);
            if v.sellpos {
                sell.entry(format!("{}|{bk}|p{}", e.kind, bs.rem_euclid(4))).or_default().push(ent);
                sell.entry(format!("*|{bk}|p{}", bs.rem_euclid(4))).or_default().push(ent);
            }
        }
    }
    let mut sells = BTreeMap::new();
    let mut sell_n = BTreeMap::new();
    for (k, l) in &sell {
        sell_n.insert(k.clone(), Py::Int(l.len() as i64));
        if k.contains('|') && l.len() < min_cell { continue; }
        let mut l = l.clone();
        l.sort();
        let n = l.len();
        let m = nlib.min(n);
        sells.insert(k.clone(), Py::L((0..m).map(|j| { let x = l[(((j as f64) + 0.5) * n as f64 / m as f64) as usize]; Py::L(vec![Py::Int(x.0), Py::Int(x.1)]) }).collect()));
    }
    // landed share of sent tries; the sell cost
    let (mut land, mut sent): (BTreeMap<String, usize>, BTreeMap<String, usize>) = (BTreeMap::new(), BTreeMap::new());
    for e in evs.iter().filter(|e| e.has_tape) { *land.entry(e.kind.clone()).or_default() += e.n_landed; *sent.entry(e.kind.clone()).or_default() += e.n_tries; }
    let mut land_rate = BTreeMap::new();
    for (k, s) in &sent { if *s > 0 { land_rate.insert(k.clone(), Py::F(land[k] as f64 / *s as f64)); } }
    land_rate.insert("*".into(), Py::F(land.values().sum::<usize>() as f64 / (sent.values().sum::<usize>().max(1)) as f64));
    let mut sc: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for e in evs.iter().filter(|e| e.has_tape) {
        let Some(c) = &e.close else { continue };
        for sg in c.get("sell_sigs").and_then(|x| x.as_array()).map(|a| a.as_slice()).unwrap_or(&[]) {
            let Some(a) = sg.as_array() else { continue };
            let ok = a.get(1).is_some_and(|x| x.as_bool().unwrap_or(false) || x.as_i64().is_some_and(|i| i != 0) || x.as_str().is_some_and(|s| !s.is_empty()));
            if a.len() > 2 && ok { let tip = a[2].as_f64().unwrap_or(0.0); sc.entry(e.kind.clone()).or_default().push(65000.0 + tip.trunc()); sc.entry("*".into()).or_default().push(65000.0 + tip.trunc()); }
        }
    }
    let mut sell_cost = BTreeMap::new();
    for (k, v) in &sc { if !v.is_empty() { sell_cost.insert(k.clone(), Py::Int(paper::np_median(v) as i64)); } }
    sell_cost.entry("*".into()).or_insert(Py::Int(1_265_000));
    let mut kinds: Vec<&String> = ks.iter().collect();
    kinds.sort();
    let n_windows = evs.iter().filter(|e| e.has_tape).count();
    let n_with_c = evs.iter().filter(|e| e.has_tape && e.c.is_some()).count();
    let mut m = BTreeMap::new();
    let s = |x: &str| Py::S(x.to_string());
    m.insert("version".into(), s(version));
    m.insert("fit_runs".into(), Py::L(fit_runs.iter().map(|r| s(r)).collect()));
    m.insert("scheme".into(), Py::L(v.scheme.iter().map(|x| s(x)).collect()));
    m.insert("offset_mode".into(), s(&v.offmode));
    m.insert("sell_by_buy_idx".into(), Py::B(v.sellbk));
    m.insert("sell_by_slot_pos".into(), Py::B(v.sellpos));
    m.insert("dead_lanes".into(), Py::B(v.deadl));
    m.insert("tpsl".into(), match v.tpsl { Some(t) => { let mut d = BTreeMap::new(); d.insert("tp".into(), Py::F(t)); d.insert("sl".into(), Py::F(t)); Py::D(d) } None => Py::N });
    m.insert("kinds".into(), Py::L(kinds.iter().map(|k| s(k)).collect()));
    m.insert("nlib".into(), Py::Int(nlib as i64));
    m.insert("min_cell".into(), Py::Int(min_cell as i64));
    m.insert("n_windows".into(), Py::Int(n_windows as i64));
    m.insert("n_with_C".into(), Py::Int(n_with_c as i64));
    m.insert("cells".into(), Py::D(cells));
    m.insert("cell_n".into(), Py::D(cell_n));
    m.insert("sell".into(), Py::D(sells));
    m.insert("sell_n".into(), Py::D(sell_n));
    m.insert("land_rate".into(), Py::D(land_rate));
    m.insert("sell_cost".into(), Py::D(sell_cost));
    m.insert("rules".into(), s("offsets after the crossing C (the first trade after a try's signing position at or below its limit); fill = the first pattern try whose limit >= the price at its landing; exits = the sell set replayed on our curve; costs = the arm's fees"));
    let _ = pats_order;
    let mut o = String::new();
    dump(&Py::D(m), &mut o);
    o.into_bytes()
}

fn variant_of(name: &str, spec: &str) -> Variant {
    // "offmode:scheme1,scheme2:flags" flags = bk,pos,dead,tpsl
    let p: Vec<&str> = spec.split(':').collect();
    let fl: HashSet<&str> = p.get(2).map(|x| x.split(',').collect()).unwrap_or_default();
    Variant { name: name.into(), offmode: p.first().copied().unwrap_or("ratio").into(), scheme: p.get(1).copied().unwrap_or("rb,flb").split(',').map(String::from).collect(),
        sellbk: fl.contains("bk"), sellpos: fl.contains("pos"), deadl: fl.contains("dead"), tpsl: fl.contains("tpsl").then_some(0.2) }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let ks: HashSet<String> = arg(&a, "--kinds").unwrap_or_else(|| "t2,rearm".into()).split(',').map(String::from).collect();
    let runs: Vec<String> = need(&a, "--runs").split(',').map(String::from).collect();
    let (jp, tp) = (need(&a, "--journal-pat"), need(&a, "--tape-pat"));
    let nlib: usize = arg(&a, "--nlib").and_then(|x| x.parse().ok()).unwrap_or(50);
    let min_cell: usize = arg(&a, "--min-cell").and_then(|x| x.parse().ok()).unwrap_or(40);
    match a.get(1).map(|s| s.as_str()) {
        Some("fit") => {
            let v = Variant { name: "fit".into(), offmode: arg(&a, "--offset").unwrap_or_else(|| "tx".into()), scheme: arg(&a, "--scheme").unwrap_or_else(|| "lead,cib,flb".into()).split(',').map(String::from).collect(),
                sellbk: has(&a, "--sell-bk"), sellpos: has(&a, "--sell-pos"), deadl: has(&a, "--dead-lanes"), tpsl: arg(&a, "--tpsl").and_then(|x| x.parse().ok()) };
            let mut evs = Vec::new();
            for r in &runs { let (e, ..) = events(r, &jp, &tp, &ks); eprintln!("{r}: {} windows ({} with a crossing)", e.len(), e.iter().filter(|x| x.c.is_some()).count()); evs.extend(e); }
            let refs: Vec<&Ev> = evs.iter().collect();
            let b = fit(&need(&a, "--version"), &runs, &refs, &v, &ks, nlib, min_cell);
            let out = need(&a, "--out");
            std::fs::write(&out, &b).unwrap();
            let m = Model::from_bytes(&b).unwrap_or_else(|e| { eprintln!("paper_fit: the new file does not pass the model checks: {e}"); std::process::exit(1) });
            println!("{out}: version {} sha256 {} | {} bytes | {} cells, {} sell sets | land_rate {:?}", m.version, m.sha256, b.len(), m.cells.len(), m.sell.len(), m.land_rate);
        }
        Some("loro") => loro(&a, &runs, &jp, &tp, &ks, nlib, min_cell),
        _ => { eprintln!("usage: paper_fit fit|loro ... (see the file's header)"); std::process::exit(2) }
    }
}

/// LEAVE ONE RUN OUT on the fit runs: per variant, each run scored by the model fitted on the others
fn loro(a: &[String], runs: &[String], jp: &str, tp: &str, ks: &HashSet<String>, nlib: usize, min_cell: usize) {
    let vs: Vec<Variant> = need(a, "--variants").split(';').filter(|s| !s.is_empty()).map(|x| { let (n, s) = x.split_once('=').unwrap_or((x, x)); variant_of(n, s) }).collect();
    let mut data: Vec<(String, Vec<Ev>, Run, Tape)> = Vec::new();
    for r in runs { let (e, run, tape) = events(r, jp, tp, ks); eprintln!("{r}: {} windows", e.len()); data.push((r.clone(), e, run, tape)); }
    println!("| variant | arm | live ◎ | paper ◎ | z | runs inside TOTAL±2σ |\n|---|---|---|---|---|---|");
    for v in &vs {
        let mut pooled: BTreeMap<String, Vec<pw::BarWin>> = BTreeMap::new();
        let mut inside: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        for (k, (run, _, r, tape)) in data.iter().enumerate() {
            let others: Vec<&Ev> = data.iter().enumerate().filter(|(j, _)| *j != k).flat_map(|(_, d)| d.1.iter()).collect();
            let fit_runs: Vec<String> = data.iter().enumerate().filter(|(j, _)| *j != k).map(|(_, d)| d.0.clone()).collect();
            let b = fit(&format!("loro-{}-{run}", v.name), &fit_runs, &others, v, ks, nlib, min_cell);
            let m = Model::from_bytes(&b).unwrap();
            let mut by: BTreeMap<String, Vec<pw::BarWin>> = BTreeMap::new();
            for w in r.wins.iter().filter(|w| !w.tries.is_empty() && w.mint.is_some() && ks.contains(&w.kind)) {
                let Some(d): Option<&MintTape> = tape.by.get(w.mint.as_ref().unwrap()) else { continue };
                let cxs = pw::crossings(w, d, 3);
                let dead = |x: &pw::Att| r.dead(x.path.as_deref().unwrap_or(""), x.t.unwrap_or(0));
                let wi = pw::win_input(w, &cxs, m.dead_lanes, &dead, &ArmSide::default());
                let p = paper::paper_window(Some(d), &wi, &m, None);
                by.entry(w.kind.clone()).or_default().push(pw::BarWin { live_filled: w.filled(), live_net: w.live_net().0 as f64, f: p.f, e_net: p.e_net, cond_net: p.cond_net, var: p.var, has_c: !cxs.is_empty(), sgn_impl: p.sgn_impl });
            }
            for (kind, ws) in by {
                let b = pw::bar(&ws);
                let e = inside.entry(kind.clone()).or_default();
                e.1 += 1; if b.total2 { e.0 += 1; }
                pooled.entry(kind).or_default().extend(ws);
            }
        }
        let mut sz = 0.0;
        for (kind, ws) in &pooled {
            let b = pw::bar(ws);
            sz += b.z.abs();
            let (i, n) = inside[kind];
            println!("| {} | {kind} | {:+.3} | {:+.3} | {:+.2} | {i}/{n} |", v.name, b.live, b.paper, b.z);
        }
        println!("| **{}** | Σ\\|z\\| | | | **{sz:.2}** | |", v.name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn python_float_repr() {
        for (x, s) in [(0.2, "0.2"), (1265000.0, "1265000.0"), (1e16, "1e+16"), (1e15, "1000000000000000.0"), (0.0001, "0.0001"), (0.00001, "1e-05"), (9.180317123857897e-05, "9.180317123857897e-05"),
            (-26.62, "-26.62"), (0.968402814474624, "0.968402814474624"), (123.0, "123.0"), (1.5e-7, "1.5e-07"), (2.5e20, "2.5e+20")] {
            assert_eq!(py_float(x), s);
        }
        assert_eq!(round2(26.618624), 26.62);
        let mut o = String::new();
        let mut d = BTreeMap::new();
        d.insert("b".to_string(), Py::L(vec![Py::Int(1), Py::B(true), Py::F(0.5)]));
        d.insert("a".to_string(), Py::N);
        dump(&Py::D(d), &mut o);
        assert_eq!(o, r#"{"a": null, "b": [1, true, 0.5]}"#);
    }
}
