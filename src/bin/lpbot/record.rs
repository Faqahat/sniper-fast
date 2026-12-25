// THE STORY OF ONE DEPOSIT, from the decision to the wallet's own numbers: who left when, when our exit went out, through which lanes, when it
// landed, what the wallet got, and what the replay says for the same slots. Kept in ledger.json while it is open, one line of exits.jsonl
// when it is settled, read by `lpbot report`. Pure but for `report`, which only reads.
use crate::eyes::Last;
use crate::plan::St;
use crate::rule;
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::path::Path;

/// the replay's picture of a deposit at our own entry: WATCH's formula (eyes.rs `enter`, `parts`), fed with the pool as it stood just before our
/// transaction. `l0`: the log of what one provider token stands for, sqrt(SOL x coins) / tokens; swap fees make it grow
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Rep { pub a: f64, pub v: f64, pub s0: f64, pub p0: f64, pub l0: f64 }
pub fn level(s: &St) -> f64 { ((s.base as f64 / 1e9) * (s.eff() as f64 / 1e6)).max(1e-30).ln() / 2.0 - (s.sup.max(1) as f64).ln() }
impl Rep {
    pub fn at(a: u64, s: &St) -> Option<Rep> {
        if s.base == 0 || s.eff() == 0 || s.sup == 0 { return None; }
        let (a, s0) = (a as f64 / 1e9, s.base as f64 / 1e9);
        let x = a / 2.0;
        Some(Rep { a, v: a - (x * (s.lp + s.proto + s.cr) as f64 / 1e4 + x * x / (s0 + x)), s0, p0: s.side_price(), l0: level(s) })
    }
    /// (SOL, coins in raw units) the deposit pays at the level `l` and the price `p`
    pub fn parts(&self, l: f64, p: f64) -> (f64, f64) {
        if p <= 0.0 { return (0.0, 0.0); }
        let q = ((l - self.l0) / (1.0 + self.v / (2.0 * self.s0))).exp() * self.v / 2.0 / self.p0.sqrt();
        (q * p.sqrt(), q / p.sqrt() * 1e6)
    }
    /// the gain when the coins are sold in the normal pool as it stands, costs as the replay counts them
    pub fn gain(&self, parts: (f64, f64), n: &Last) -> f64 { parts.0 + n.sell(parts.1) - self.a - rule::TX }
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Story {
    /// the number of this deposit in the test, the pool, the coin, OLD-COIN or BIG, lamports of the deposit
    pub n: u32, pub pool: String, pub coin: String, pub kind: String, pub a: u64,
    /// slot of the decision, of the landed deposit
    pub decided: u64, pub in_slot: u64,
    /// why we left, and the slot of the cause
    pub why: String, pub cause_slot: u64,
    /// the operator's withdrawal: its slot (0: he had not left before we were out), when the stream brought it (ns); `down`: he left while this
    /// program was not running
    pub his_slot: u64, pub his_seen_ns: u64, pub down: bool,
    /// our exit: handed to the senders first at (ns), waves, copies, the lanes they went to
    pub first_sent_ns: u64, pub sent_real: bool, pub waves: u32, pub copies: u32, pub lanes: Vec<String>,
    /// the exit that landed: its slot, lane, kind, wave; the slot in which the last coins were sold; seen by the node and not by the stream
    pub out_slot: u64, pub out_lane: String, pub out_tag: String, pub out_wave: u32, pub sold_slot: u64, pub by_node: bool,
    /// lamports of this deposit that are in the program's own sum already
    pub booked: i64,
    /// the program saw this deposit's whole way itself: `booked` is its result. Not: a transaction was missed, and only the wallet's own can tell
    pub summed: bool,
    /// what went in was not seen and is in no ledger: the whole stake is counted as gone in, and only the wallet's own numbers can say better
    #[serde(default)]
    pub dark: bool,
    /// the stream was silent or behind during the exit: the replay has no picture of these slots
    pub blind: bool,
    pub rep: Option<Rep>, pub rep_parts: Option<(f64, f64)>, pub rep_sol: Option<f64>,
    /// the pool just before the operator's withdrawal: (level, price)
    pub his_state: Option<(f64, f64)>,
    /// every transaction signed for this deposit
    pub sigs: Vec<String>,
    /// from the wallet's own transactions on the chain: change in lamports, landed and failed transactions, their fees
    pub wallet: Option<i64>, pub landed: u32, pub failed: u32, pub fees: u64,
    /// tips of our landed transactions
    pub tips: u64,
    pub closed_at: String,
}
impl Story {
    /// the way out as it stood in `old`: the exit that was written down since then was none
    pub fn not_out(&mut self, old: &Story) { (self.out_slot, self.out_lane, self.out_tag, self.out_wave, self.by_node, self.rep_parts, self.rep_sol) = (old.out_slot, old.out_lane.clone(), old.out_tag.clone(), old.out_wave, old.by_node, old.rep_parts, old.rep_sol); }
    /// slots between the operator's withdrawal and our landed one (None: he had not left before us, or it is not known)
    pub fn late(&self) -> Option<u64> { (self.his_slot > 0 && self.out_slot >= self.his_slot).then(|| self.out_slot - self.his_slot) }
    /// the result in lamports: the wallet's own when it is known, else the program's sum
    pub fn result(&self) -> i64 { self.wallet.unwrap_or(self.booked) }
    pub fn line(&self) -> Value {
        let a = self.a.max(1) as f64 / 1e9;
        let (w, b) = (self.wallet.map(|w| w as f64 / 1e9), self.booked as f64 / 1e9);
        let d = self.rep_sol.map(|r| w.unwrap_or(b) - r);
        let ms = (self.first_sent_ns > 0 && self.his_seen_ns > 0).then(|| (self.first_sent_ns as i64 - self.his_seen_ns as i64) as f64 / 1e6);
        json!({"ev": "exit", "deposit": self.n, "pool": self.pool, "coin": self.coin, "kind": self.kind, "sol": a, "in_slot": self.in_slot, "why": self.why,
            "operator_out_slot": if self.his_slot > 0 { json!(self.his_slot) } else { Value::Null }, "left_while_we_were_down": self.down, "cause_slot": self.cause_slot,
            "first_exit_sent_ms_after_seen": ms.map(|m| (m * 1000.0).round() / 1000.0), "our_exit_slot": self.out_slot, "slots_late": self.late(), "slots_after_cause": self.out_slot.checked_sub(self.cause_slot).filter(|_| self.cause_slot > 0),
            "coins_sold_slot": self.sold_slot, "lanes": self.lanes, "landed_lane": self.out_lane, "landed_kind": self.out_tag, "landed_wave": self.out_wave, "confirmed_by_node": self.by_node, "waves": self.waves, "copies": self.copies,
            "wallet_sol": w, "book_sol": b, "result_known": self.wallet.is_some() || self.summed, "fees_sol": self.fees as f64 / 1e9, "tips_sol": self.tips as f64 / 1e9, "transactions_landed": self.landed, "transactions_failed": self.failed,
            "replay_sol": self.rep_sol, "replay_known": self.rep_sol.is_some(), "difference_sol": d, "difference_pct": d.map(|d| 100.0 * d / a), "closed_at": self.closed_at})
    }
}

/// THE TEST'S PASS MARKS in plain words, from exits.jsonl and ledger.json
pub fn report(dir: &Path) -> Result<String> {
    let text = std::fs::read_to_string(dir.join("exits.jsonl")).unwrap_or_default();
    let mut v: Vec<Value> = Vec::new();
    for l in text.lines() { if let Ok(x) = serde_json::from_str::<Value>(l) { // a later line about the same deposit replaces the earlier one
        match v.iter_mut().find(|y| y["pool"] == x["pool"]) { Some(y) => *y = x, None => v.push(x) } } }
    let led: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("ledger.json")).with_context(|| format!("{} has no ledger.json: is this the folder of a live test?", dir.display()))?)?;
    let f = |x: &Value, k: &str| x[k].as_f64();
    let mut o = Vec::new();
    let lim = &led["limits"];
    let n = |k: &str| lim[k].as_f64().unwrap_or(0.0);
    let (max_late, used) = (n("max_exit_slots"), led["deposits"].as_u64().unwrap_or(0));
    o.push(format!("LPBOT TEST in {}", dir.display()));
    o.push(format!("Deposits: {used} of {:.0} used. {} closed, {} open (as the ledger in this folder has it; `lpbot check` asks the nodes).", n("max_deposits"), v.len(), led["open"].as_array().map_or(0, |a| a.len())));
    if v.is_empty() { o.push("No deposit is closed yet: nothing to judge.".into()); }
    let mut bad = Vec::new();
    // 1 the exits
    let left: Vec<&Value> = v.iter().filter(|x| x["operator_out_slot"].is_u64() || x["left_while_we_were_down"] == true).collect();
    let in_n = |m: f64| left.iter().filter(|x| f(x, "slots_late").is_some_and(|l| l <= m)).count();
    if !v.is_empty() {
        o.push(String::new());
        o.push("1. ARE WE OUT IN TIME after the operator leaves?".into());
        if left.is_empty() { o.push("   Not tested yet: in no closed deposit did the operator leave before us.".into()); }
        else {
            let mut l: Vec<f64> = left.iter().filter_map(|x| f(x, "slots_late")).collect(); l.sort_by(f64::total_cmp);
            let mut ms: Vec<f64> = left.iter().filter_map(|x| f(x, "first_exit_sent_ms_after_seen")).collect(); ms.sort_by(f64::total_cmp);
            o.push(format!("   Within 10 slots (2 seconds): {} of {}.", in_n(10.0), left.len()));
            o.push(format!("   Within {max_late:.0} slots ({:.0} seconds): {} of {}.   {}", max_late * 0.216, in_n(max_late), left.len(), if in_n(max_late) == left.len() { "PASS" } else { "FAIL" }));
            if !l.is_empty() { o.push(format!("   Middle {:.0} slots, slowest {:.0} slots.{}", l[l.len() / 2], l[l.len() - 1], if ms.is_empty() { String::new() } else { format!(" Our first exit went out {:.1} ms after we saw him leave (middle), {:.1} ms at worst.", ms[ms.len() / 2], ms[ms.len() - 1]) })); }
            if in_n(max_late) < left.len() { bad.push("an exit was too late"); }
        }
        let other: std::collections::BTreeMap<String, usize> = v.iter().filter(|x| !(x["operator_out_slot"].is_u64() || x["left_while_we_were_down"] == true)).fold(Default::default(), |mut m, x| { *m.entry(x["why"].as_str().unwrap_or("?").to_string()).or_default() += 1; m });
        if !other.is_empty() { o.push(format!("   We left before the operator in {}: {}.", other.values().sum::<usize>(), other.iter().map(|(w, n)| format!("{n} x {w}")).collect::<Vec<_>>().join(", "))); }
        // 2 against the replay
        let cmp: Vec<f64> = v.iter().filter_map(|x| f(x, "difference_pct")).collect();
        let good = cmp.iter().filter(|d| d.abs() <= 0.5).count();
        o.push(String::new());
        o.push("2. IS THE RESULT WHAT THE REPLAY SAYS for the same slots? (0.5 % of the deposit is allowed)".into());
        if cmp.is_empty() { o.push("   Not known: no deposit has a replayed result.".into()); }
        else {
            let mean = cmp.iter().sum::<f64>() / cmp.len() as f64;
            o.push(format!("   Within 0.5 %: {good} of {}.   {}", cmp.len(), if good == cmp.len() { "PASS" } else { "FAIL" }));
            o.push(format!("   On average we get {:+.2} % of a deposit against the replay; worst {:+.2} %.", mean, cmp.iter().copied().fold(f64::INFINITY, f64::min)));
            // the replay counts a fixed 0.0006 SOL for transactions; what is left without our real fees and tips is the maths and the timing
            let rest: Vec<f64> = v.iter().filter_map(|x| Some(100.0 * (f(x, "difference_sol")? + f(x, "fees_sol")? + f(x, "tips_sol")? - rule::TX) / f(x, "sol")?)).collect();
            if !rest.is_empty() { o.push(format!("   Without our own fees and tips the difference is {:+.2} % on average, {:+.2} % at the furthest.", rest.iter().sum::<f64>() / rest.len() as f64, rest.iter().copied().max_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap())); }
            if good < cmp.len() { bad.push("a result was more than 0.5 % off the replay"); }
        }
        if cmp.len() < v.len() { o.push(format!("   {} deposit(s) without a replay: the stream was down during the exit.", v.len() - cmp.len())); }
        // 3 the money
        let sum: f64 = v.iter().filter_map(|x| f(x, "wallet_sol").or_else(|| f(x, "book_sol"))).sum();
        let rep: f64 = v.iter().filter_map(|x| f(x, "replay_sol")).sum();
        let up = v.iter().filter(|x| f(x, "wallet_sol").or_else(|| f(x, "book_sol")).is_some_and(|g| g > 0.0)).count();
        o.push(String::new());
        o.push("3. THE MONEY (from the wallet itself)".into());
        o.push(format!("   Together {sum:+.4} SOL ({up} deposits up, {} down). {}", v.len() - up, if cmp.is_empty() { String::new() } else { let same: f64 = v.iter().filter(|x| f(x, "replay_sol").is_some()).filter_map(|x| f(x, "wallet_sol").or_else(|| f(x, "book_sol"))).sum(); format!("For the {} deposits with a replay: {same:+.4} SOL, the replay says {rep:+.4} SOL.", cmp.len()) }));
        o.push(format!("   All our transactions cost {:.4} SOL in fees and {:.4} SOL in tips (it is in the results).", v.iter().filter_map(|x| f(x, "fees_sol")).sum::<f64>(), v.iter().filter_map(|x| f(x, "tips_sol")).sum::<f64>()));
        let est = v.iter().filter(|x| x["wallet_sol"].is_null()).count();
        if est > 0 { o.push(format!("   {est} of these results are the program's own sum: the wallet could not be asked.")); }
        let lost = v.iter().filter(|x| x["result_known"] == false).count();
        if lost > 0 { o.push(format!("   {lost} result(s) NOBODY KNOWS: counted as a loss of the whole deposit until the wallet's transactions can be read.")); bad.push("a result is not known"); }
        let worst = v.iter().filter_map(|x| f(x, "wallet_sol").or_else(|| f(x, "book_sol")).map(|g| (100.0 * g / f(x, "sol").unwrap_or(1.0), x))).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((p, x)) = worst { o.push(format!("   Worst deposit: {p:+.1} % (number {}, {}).", x["deposit"], x["why"].as_str().unwrap_or("?"))); if p < -n("max_drop_pct") { bad.push("a deposit lost more than the limit"); } }
        o.push(format!("   Counted against the loss limit: {:+.4} of -{:.2} SOL.", led["realized"].as_f64().unwrap_or(0.0) / 1e9, n("loss_cap_sol")));
        o.push(String::new());
        o.push("ONE LINE PER DEPOSIT".into());
        for x in &v { o.push(format!("   {:>2}. {} {:8} {:+.4} SOL, replay {}, {} | {}", x["deposit"], x["pool"].as_str().unwrap_or("?").get(..8).unwrap_or("?"), x["kind"].as_str().unwrap_or("?"), f(x, "wallet_sol").or_else(|| f(x, "book_sol")).unwrap_or(0.0), f(x, "replay_sol").map_or("unknown".into(), |r| format!("{r:+.4}")),
            f(x, "slots_late").map_or_else(|| if x["left_while_we_were_down"] == true { "he left while we were down".into() } else { "we left first".into() }, |l| format!("{l:.0} slots after him ({}, {})", x["landed_lane"].as_str().unwrap_or("?"), x["landed_kind"].as_str().unwrap_or("?"))), x["why"].as_str().unwrap_or("?"))); }
    }
    o.push(String::new());
    let stop = std::fs::read_to_string(dir.join(STOPPED)).ok();
    if let Some(s) = &stop { o.push(format!("STOPPED FOR GOOD: {}", s.lines().next().unwrap_or("?"))); bad.push("the test was stopped for good"); }
    bad.dedup();
    let all = used as f64 >= n("max_deposits") && led["open"].as_array().is_none_or(|a| a.is_empty());
    o.push(if !bad.is_empty() { format!("VERDICT: NOT PASSED ({}).", bad.join("; ")) } else if v.is_empty() { "VERDICT: nothing to judge yet.".into() } else if all { "VERDICT: PASSED so far as these marks go: every exit in time, every result as replayed.".into() } else { "VERDICT: no mark failed yet, but the test is not finished.".into() });
    Ok(o.join("\n") + "\n")
}
/// the file that keeps a stopped test stopped, in the test's folder: only the owner deletes it
pub const STOPPED: &str = "STOPPED_FOR_GOOD.txt";
