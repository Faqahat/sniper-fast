//! dip104 SIZER ("sz1"), the pure part: THE BUY'S SIZE DECIDED ON CHAIN AT THE LANDING (sniper-famcheck-1226 PLAN.md stage 3; the design:
//! sniper-handoff/dip104/DESIGN.md). The engine side (keys, the list's file, the hooks, the records) is src/bin/snipe_engine/ps104_sz1.rs; the
//! instruction itself is program/snipe-guard (v0.6, `logic::size_cell`: the program and this log run the SAME function).
//!
//! THE RULE (frozen in PLAN.md 4.2; its numbers are constants here and no key changes them):
//!   SOLD  = the ONE named holder's token account holds at most 75 % of his bag (`LEFT`)
//!   DEPTH = the SOL of buying that still fits between the price where we land and our limit: the limit state's virtual SOL less the curve's
//!   TOP    = sold AND depth >= 0.75 SOL            -> the top size ("sz1_top", it starts at 0.49)
//!   MIDDLE = sold, OR depth >= 1.5 SOL (not TOP)   -> 0.49
//!   LOW    = neither                               -> 0.25
//! WHO IS NAMED ("sz1_who"): "top" = the biggest holder of the 16 biggest, whoever he is (the column the plan's table was really computed with);
//!   "paid" = the paid dumper with the biggest bag among the 16 biggest whose bag is worth >= 1 SOL of push (PLAN.md's words). The log carries both.
//! HIS BAG = what he holds when the try is SIGNED: the number the 75 % is taken from and the only one the instruction can carry.
use crate::build::{self, Ix, Meta};
use crate::presend_live as pl;
use crate::snipe::Launch;
use crate::snipe_build;
use crate::tx::Pk;
use rustc_hash::FxHashMap;
use serde_json::Value;
pub use snipe_guard::logic::SizeArgs;
use snipe_guard::{client as sgc, logic as sg};

pub const SOL: u64 = 1_000_000_000;
/// the frozen numbers
pub const LEFT: f64 = 0.75;
pub const D1: u64 = 750_000_000;
pub const D2: u64 = 1_500_000_000;
pub const PUSH: f64 = 1.0;
pub const MID: u64 = 490_000_000;
pub const LOW: u64 = 250_000_000;
pub const TOP_DEF: u64 = 490_000_000;
/// the holders looked at
pub const TOP_N: usize = 16;
/// pump's fee on a trade, as the study's replay takes it
pub const FEE: f64 = 0.0125;
/// the cells' names by the pair they buy
pub const CELLS: [&str; 3] = ["TOP", "MIDDLE", "LOW"];
/// cell = 3 x sold + depth class -> the pair (0 top, 1 middle, 2 low): the frozen table
pub const MAP: [u8; 6] = [2, 2, 1, 1, 0, 0];

/// who the one name is
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Who { #[default] Top, Paid }
impl Who {
    pub fn s(self) -> &'static str { match self { Who::Top => "top", Who::Paid => "paid" } }
    pub fn parse(s: &str) -> Option<Who> { match s { "top" => Some(Who::Top), "paid" => Some(Who::Paid), _ => None } }
}

// ---------------------------------------------------------------------------------------------------------------- the paid-dumper list
/// THE PAID-DUMPER LIST of one tape day (sniper-mc3fix-1226 src/ledger_build.py: wallets with >= 3 sales in the 7 tape days before that each cut the
/// price >= 10 % and took >= 2 SOL out, behind which a 0.49 SOL buy first in line, sold one slot later, earned on average)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ledger { pub day: String, pub built_unix: u64, pub from: Vec<String>, pub n_sellers: u64, pub paid: FxHashMap<Pk, (u32, f64)> }
impl Ledger {
    /// the builder's file. Err: why it is refused (a count that does not match its list, a wallet that is no key, a mean that is not above 0)
    pub fn parse(b: &[u8]) -> Result<Ledger, String> {
        let v: Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
        let o = v.as_object().ok_or("not an object")?;
        let day = o.get("day").and_then(|x| x.as_str()).filter(|s| !s.is_empty()).ok_or("no \"day\"")?.to_string();
        let built_unix = o.get("built_unix").and_then(|x| x.as_u64()).filter(|t| *t > 1_600_000_000).ok_or("no \"built_unix\"")?;
        let from: Vec<String> = o.get("built_from").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        if from.len() != 7 { return Err(format!("\"built_from\" names {} tape days (the list is built from the 7 before its day)", from.len())); }
        let p = o.get("paid").and_then(|x| x.as_object()).ok_or("no \"paid\"")?;
        let mut paid = FxHashMap::default();
        for (k, x) in p {
            let key: Pk = bs58::decode(k).into_vec().ok().and_then(|b| b.try_into().ok()).ok_or_else(|| format!("paid: \"{k}\" is not a wallet"))?;
            let (n, m) = (x.get(0).and_then(|y| y.as_u64()), x.get(1).and_then(|y| y.as_f64()));
            match (n, m) { (Some(n), Some(m)) if n >= 3 && m > 0.0 && m.is_finite() => { paid.insert(key, (n as u32, m)); } _ => return Err(format!("paid: \"{k}\": {x} (at least 3 sales and a mean above 0)")) }
        }
        if o.get("n_paid").and_then(|x| x.as_u64()) != Some(paid.len() as u64) { return Err(format!("\"n_paid\" is {:?}, the list holds {}", o.get("n_paid"), paid.len())); }
        if paid.is_empty() { return Err("the list is empty".into()); }
        Ok(Ledger { day, built_unix, from, n_sellers: o.get("n_sellers").and_then(|x| x.as_u64()).unwrap_or(0), paid })
    }
    pub fn is_paid(&self, w: &Pk) -> bool { self.paid.contains_key(w) }
    /// hours since it was built
    pub fn age_h(&self, now_unix: u64) -> f64 { now_unix.saturating_sub(self.built_unix) as f64 / 3600.0 }
}

// ---------------------------------------------------------------------------------------------------------------- the name
/// the SOL a holder's whole bag would push out of the curve if he sold it at (vsol, vtok): v - k / (t + bag)
pub fn push_sol(vsol: u64, vtok: u64, bag: u64) -> f64 {
    if vsol == 0 || vtok == 0 { return 0.0; }
    let (v, t) = (vsol as f64, vtok as f64);
    (v - v * t / (t + bag as f64)) / 1e9
}
/// the two names of a try: positions in `holders` (the biggest first, our own wallet not among them, at most TOP_N looked at)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Names { pub top: Option<usize>, pub paid: Option<usize>, /// paid dumpers among them with a bag worth >= `push` SOL
    pub pd_n: u32 }
/// `holders`: (wallet, bag) sorted by the bag, the largest first. "top": the first. "paid": the first that is on the list AND whose bag is worth `push`
/// SOL or more at the signing state (vsol, vtok)
pub fn name(holders: &[(Pk, u64)], vsol: u64, vtok: u64, led: Option<&Ledger>, push: f64) -> Names {
    let h = &holders[..holders.len().min(TOP_N)];
    let mut n = Names { top: (!h.is_empty()).then_some(0), ..Default::default() };
    let Some(l) = led else { return n };
    for (i, (w, bag)) in h.iter().enumerate() {
        if l.is_paid(w) && push_sol(vsol, vtok, *bag) >= push { n.pd_n += 1; if n.paid.is_none() { n.paid = Some(i); } }
    }
    n
}
impl Names { pub fn of(&self, w: Who) -> Option<usize> { match w { Who::Top => self.top, Who::Paid => self.paid } } }

// ---------------------------------------------------------------------------------------------------------------- the instruction
/// the three sizes in lamports: top, middle, low
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sizes(pub [u64; 3]);
impl Default for Sizes { fn default() -> Sizes { Sizes([TOP_DEF, MID, LOW]) } }
impl Sizes {
    /// a size the instruction can carry: a whole number of its unit (0.0001 SOL), at most 6.5535 SOL
    pub fn fits(x: u64) -> bool { x > 0 && x % sg::SZ_SPEND_UNIT == 0 && x / sg::SZ_SPEND_UNIT <= u16::MAX as u64 }
    pub fn max(&self) -> u64 { self.0.into_iter().max().unwrap_or(0) }
}
/// his ceiling in the instruction's unit: 75 % of his bag in WHOLE tokens, rounded UP: a holder who sold exactly a quarter must read as sold (2 of the
/// 141 real fills of r144-r147 stand exactly on that line; rounded down they read "not sold"). At most one token looser than 75 %
pub fn ceil_of(bag: u64) -> u32 { ((bag as u128 * 3 / 4) as u64).div_ceil(sg::UNIT).min(u32::MAX as u64) as u32 }
/// THE INSTRUCTION'S NUMBERS for a try: the bag of the named holder at signing; `vl` = the limit state's virtual SOL (presend_live::limit_min_out); the
/// three sizes with the least tokens each must buy (raw; rounded UP to whole tokens: never a looser limit than today's). None: a size or the limit
/// does not fit the instruction's fields
pub fn args(bag: u64, vl: u64, sizes: &Sizes, min_out: [u64; 3]) -> Option<SizeArgs> {
    if !sizes.0.into_iter().all(Sizes::fits) || vl <= D2 { return None; }
    let q1 = (vl - D1) >> sg::SZ_V_SHIFT;
    let q2 = (vl - D2) >> sg::SZ_V_SHIFT;
    if q1 > 0xff_ffff || q1 - q2 > u16::MAX as u64 { return None; }
    let mo = min_out.map(|m| m.div_ceil(sg::UNIT));
    if mo.iter().any(|m| *m == 0 || *m > u32::MAX as u64) { return None; }
    Some(SizeArgs { ceil: ceil_of(bag), v1: q1 as u32, dv: (q1 - q2) as u16, map: sgc::size_map(MAP), spend: sizes.0.map(|s| (s / sg::SZ_SPEND_UNIT) as u16), min_out: mo.map(|m| m as u32) })
}
/// the limit state's virtual SOL of a try from what its record holds: the limit price and the curve it was signed on (vl = sqrt(limit x k))
pub fn vl_of(lim: f64, vsol: u64, vtok: u64) -> u64 { (lim * vsol as f64 * vtok as f64).sqrt() as u64 }
/// the least tokens of the three sizes at the limit state, as the engine works a try's min-out out today (presend_live::limit_min_out's own lines)
pub fn min_outs(vl: u64, vsol: u64, vtok: u64, sizes: &Sizes, fr: f64) -> [u64; 3] {
    let tl = vsol as f64 * vtok as f64 / vl.max(1) as f64;
    sizes.0.map(|s| { let x = s as f64 / (1.0 + fr); (tl * x / (vl as f64 + x)).floor().max(0.0) as u64 })
}
/// THE PICK at a landing: what the instruction would read -> (cell 0..=5, the pair 0..=2). The program's own function
pub fn pick(a: &SizeArgs, held: u64, vsol: u64) -> (u8, u8) { sg::size_cell(a, held, vsol) }
/// the SIZE instruction: pump's buy's accounts as the engine's own buy lists them, then his token account
pub fn size_ix(program: Pk, user: Pk, l: &Launch, holder: Pk, a: &SizeArgs) -> Ix {
    let mut accounts = snipe_build::buy_ix(user, l, 1, 1, true).accounts;
    debug_assert_eq!(accounts.len(), sg::SIZE_ACCOUNTS - 1);
    accounts.push(Meta { key: holder, signer: false, writable: false });
    Ix { program, accounts, data: sgc::size_data(a) }
}
/// ONE TRY with the size picked on chain: presend_live::attempt_ixs with SIZE in the buy's place (the same order, the same roles: "buy" = SIZE)
#[allow(clippy::too_many_arguments)]
pub fn attempt_ixs(user: Pk, l: &Launch, cu_limit: u32, cu_price: u64, guard: Ix, size: Ix, tip: Option<(Pk, u64)>) -> (Vec<Ix>, pl::Roles) {
    let (mut v, r) = pl::attempt_ixs(user, l, 1, 1, cu_limit, cu_price, guard, tip);
    let b = r.buy.expect("attempt_ixs names its buy") as usize;
    v[b] = size;
    (v, r)
}
/// is it a SIZE instruction of `program`
pub fn is_size(ix: &Ix, program: &Pk) -> bool { ix.program == *program && ix.data.first() == Some(&sg::OP_SIZE) }

// ---------------------------------------------------------------------------------------------------------------- the study's numbers
/// THE DEPTH of a fill as the plan's table took it (plan/src/fills2.py), from the fill's own record: the reserve where we landed
/// v = sol_in / (sqrt(p_post / p_pre) - 1), and D = v x sqrt(lim / p_pre) - v. -> (v, D) in SOL
pub fn depth_of_fill(sol_in: u64, p_pre: f64, p_post: f64, lim: f64) -> Option<(f64, f64)> {
    if !(p_pre > 0.0 && p_post > p_pre && lim > 0.0) || sol_in == 0 { return None; }
    let v = sol_in as f64 / 1e9 / ((p_post / p_pre).sqrt() - 1.0);
    Some((v, v * (lim / p_pre).sqrt() - v))
}
/// the plan's cell from (sold, D): its own lines (plan/src/pd_size2.py table()). -> the pair 0 top, 1 middle, 2 low
pub fn cell_of(sold: bool, d: f64) -> u8 { if sold && d >= D1 as f64 / 1e9 { 0 } else if sold || d >= D2 as f64 / 1e9 { 1 } else { 2 } }
/// a fill for the paper: what it really was
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fill { /// SOL that reached the curve, tokens bought, the reserve where we landed (SOL), what our sale brought (SOL, after pump's fee), the real result
    pub s: f64, pub tok: f64, pub v: f64, pub sell: f64, pub pnl: f64 }
/// THE PAPER RESULT AT ANOTHER SIZE (plan/src/pd_size2.py pnl_at, line for line): the same landing, the same exit moment. `spend` in SOL. plain: the others'
/// trades between our buy and our sale stay as they were. cautious: what others bought behind us shrinks one for one with our bigger buy.
/// -> (plain, cautious)
pub fn pnl_at(f: &Fill, spend: f64) -> (f64, f64) {
    if spend <= 0.0 { return (0.0, 0.0); }
    let out0 = f.sell / (1.0 - FEE);
    let t = f.tok * (f.v + f.s) / f.s;
    let k = f.v * t;
    let v2 = (out0 * f.tok + (out0 * out0 * f.tok * f.tok + 4.0 * f.tok * out0 * k).sqrt()) / (2.0 * f.tok);
    let flow = v2 - f.v - f.s;
    let s = spend / (1.0 + FEE);
    let tk = t * s / (f.v + s);
    let one = |v2n: f64| { let out = v2n - k / (k / v2n + tk); f.pnl + (out - out0) * (1.0 - FEE) - (s - f.s) * (1.0 + FEE) };
    (one(f.v + s + flow), one(if flow > 0.0 { v2.max(f.v + s) } else { f.v + s + flow }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn led(paid: &[Pk]) -> Ledger { Ledger { day: "d".into(), built_unix: 1_800_000_000, from: vec![], n_sellers: 9, paid: paid.iter().map(|k| (*k, (3, 0.01))).collect() } }

    #[test]
    fn sizer_ledger_file() {
        let k = |b: u8| bs58::encode([b; 32]).into_string();
        let days: Vec<String> = (0..7).map(|i| format!("run_2026122{i}")).collect();
        let j = serde_json::json!({"day": "run_20261228_0340", "built_from": days, "built_unix": 1_798_000_000u64, "n_sellers": 3, "n_paid": 2, "paid": {k(1): [3, 0.004], k(2): [9, 0.02]}, "known": {k(3): [4, -0.01]}});
        let l = Ledger::parse(j.to_string().as_bytes()).unwrap();
        assert!(l.is_paid(&[1; 32]) && l.is_paid(&[2; 32]) && !l.is_paid(&[3; 32]) && l.paid.len() == 2 && l.day == "run_20261228_0340" && l.from.len() == 7);
        assert!((l.age_h(1_798_000_000 + 7_200) - 2.0).abs() < 1e-9 && l.age_h(5) == 0.0);
        let bad = |f: &dyn Fn(&mut Value), w: &str| { let mut x = j.clone(); f(&mut x); let e = Ledger::parse(x.to_string().as_bytes()).unwrap_err(); assert!(e.contains(w), "{e}"); };
        bad(&|x| x["n_paid"] = 3.into(), "\"n_paid\" is");
        bad(&|x| x["paid"]["not-a-key"] = serde_json::json!([3, 0.1]), "is not a wallet");
        bad(&|x| x["paid"][k(1)] = serde_json::json!([3, -0.1]), "a mean above 0");
        bad(&|x| x["paid"][k(1)] = serde_json::json!([2, 0.1]), "at least 3 sales");
        bad(&|x| { x.as_object_mut().unwrap().remove("built_unix"); }, "built_unix");
        bad(&|x| x["built_from"] = serde_json::json!(["a"]), "names 1 tape days");
        bad(&|x| { x["paid"] = serde_json::json!({}); x["n_paid"] = 0.into(); }, "empty");
        assert!(Ledger::parse(b"[").unwrap_err().contains("bad JSON"));
    }

    #[test]
    fn sizer_names() {
        // the standard curve at 40 SOL (804.75 M tokens beside it): a bag of 30 M tokens pushes 40 x 30 / 834.75 = 1.4376 SOL, one of 20 M 0.9700
        let (v, t) = (40 * SOL, (30e9 * 1.073e15 / 40e9) as u64);
        assert!((push_sol(v, t, 30_000_000_000_000) - 1.4376).abs() < 1e-3 && (push_sol(v, t, 20_000_000_000_000) - 0.9700).abs() < 1e-3, "{} {}", push_sol(v, t, 30_000_000_000_000), push_sol(v, t, 20_000_000_000_000));
        assert_eq!((push_sol(0, t, 5), push_sol(v, 0, 5), push_sol(v, t, 0)), (0.0, 0.0, 0.0));
        let h = |bags: &[u64]| bags.iter().enumerate().map(|(i, b)| ([i as u8 + 1; 32], *b)).collect::<Vec<_>>();
        let m = 1_000_000_000_000u64;
        let hs = h(&[50 * m, 40 * m, 30 * m, 20 * m]);
        // the biggest holder whoever he is; the biggest PAID one with >= 1 SOL of push; none paid: no "paid" name
        assert_eq!(name(&hs, v, t, Some(&led(&[[2; 32], [3; 32]])), PUSH), Names { top: Some(0), paid: Some(1), pd_n: 2 });
        assert_eq!(name(&hs, v, t, Some(&led(&[[4; 32]])), PUSH), Names { top: Some(0), paid: None, pd_n: 0 }, "20 M tokens push 0.97 SOL: under the line");
        assert_eq!(name(&hs, v, t, Some(&led(&[[4; 32]])), 0.9), Names { top: Some(0), paid: Some(3), pd_n: 1 });
        assert_eq!(name(&hs, v, t, None, PUSH), Names { top: Some(0), paid: None, pd_n: 0 }, "no list: the paid name is not there, the top one is");
        assert_eq!(name(&[], v, t, Some(&led(&[[1; 32]])), PUSH), Names::default());
        // only the 16 biggest are looked at
        let many = h(&[40 * m; 20]);
        assert_eq!(name(&many, v, t, Some(&led(&[[17; 32]])), PUSH).paid, None);
        assert_eq!(name(&many, v, t, Some(&led(&[[16; 32]])), PUSH).paid, Some(15));
        assert_eq!((Who::parse("top"), Who::parse("paid"), Who::parse("both"), Who::default().s()), (Some(Who::Top), Some(Who::Paid), None, "top"));
    }

    #[test]
    fn sizer_args_and_pick_are_the_table() {
        let (bag, vl) = (10_000_000u64 * sg::UNIT, 50 * SOL);
        let sz = Sizes([750_000_000, MID, LOW]);
        let a = args(bag, vl, &sz, [13_000_000_000_001, 8_600_000_000_000, 4_400_000_000_000]).unwrap();
        // the program's host test `v06_size_data_bytes` holds the same 30 bytes (but for the first min-out, rounded UP here by one token)
        assert_eq!(a, SizeArgs { ceil: 7_500_000, v1: 751_495, dv: 11_444, map: 0x5a, spend: [7_500, 4_900, 2_500], min_out: [13_000_001, 8_600_000, 4_400_000] });
        assert_eq!(sgc::size_data(&SizeArgs { min_out: [13_000_000, 8_600_000, 4_400_000], ..a }).iter().map(|b| format!("{b:02x}")).collect::<String>(), "5be070720087770bb42c5a004c1d2413c409405dc600c039830080234300");
        // every cell: the instruction's pick = the plan's table on (sold, depth)
        let mut seen = [0u32; 6];
        for held in [0, bag / 2, bag * 3 / 4, bag * 3 / 4 + sg::UNIT, bag, 2 * bag] {
            for dm in [-2_000i64, 0, 100, 740, 760, 1_000, 1_490, 1_510, 3_000, 40_000] {
                let vsol = (vl as i64 - dm * 1_000_000) as u64;
                let (cell, i) = pick(&a, held, vsol);
                let (sold, d) = (held <= bag * 3 / 4, dm as f64 / 1e3);
                assert_eq!(i, cell_of(sold, d), "held {held} depth {d}");
                assert_eq!(cell, sold as u8 * 3 + (d >= 0.75) as u8 + (d >= 1.5) as u8);
                seen[cell as usize] += 1;
            }
        }
        assert!(seen.iter().all(|n| *n > 0), "{seen:?}");
        // what does not fit the instruction's fields is refused, never rounded: a size off its unit, above 6.5535 SOL, 0; a limit too low
        assert!(Sizes::fits(490_000_000) && Sizes::fits(6_553_500_000) && !Sizes::fits(490_000_001) && !Sizes::fits(6_553_600_000) && !Sizes::fits(0));
        assert!(args(bag, vl, &Sizes([490_000_001, MID, LOW]), [9, 9, 9]).is_none() && args(bag, D2, &sz, [9, 9, 9]).is_none() && args(bag, vl, &sz, [9, 0, 9]).is_none());
        assert_eq!((ceil_of(0), ceil_of(1_999_999), ceil_of(4_000_000), ceil_of(u64::MAX)), (0, 2, 3, u32::MAX));
        // exactly a quarter sold (r144 w908: 94,676,470,588,236 held, 71,007,352,941,177 left): sold; a whole token more left: not
        let (b, a2) = (94_676_470_588_236u64, |bag: u64| args(bag, vl, &sz, [9_000_000; 3]).unwrap());
        assert_eq!((pick(&a2(b), 71_007_352_941_177, vl).0 >= 3, pick(&a2(b), 71_007_354_000_000, vl).0 >= 3, LEFT), (true, false, 0.75));
        assert_eq!((Sizes::default().0, Sizes::default().max(), sz.max()), ([TOP_DEF, MID, LOW], 490_000_000, 750_000_000));
    }

    #[test]
    fn sizer_limit_state_and_min_outs_are_todays() {
        // a try signed at 40 SOL with a limit 12 % under the price: limit_min_out's own state and min-out come back
        let (v, t, fr) = (40 * SOL, (30e9 * 1.073e15 / 40e9) as u64, 0.0125);
        let (q, lim, vl) = pl::limit_min_out(v, t, MID, fr, 0.12).unwrap();
        assert!(vl_of(lim, v, t).abs_diff(vl) <= 2, "{} {vl}", vl_of(lim, v, t));
        let m = min_outs(vl, v, t, &Sizes([750_000_000, MID, LOW]), fr);
        assert!(m[1].abs_diff(q) <= 1_000 && m[0] > m[1] && m[1] > m[2], "{m:?} {q}");
        for (i, s) in [750_000_000u64, MID, LOW].into_iter().enumerate() { assert!(m[i].abs_diff(pl::limit_min_out(v, t, s, fr, 0.12).unwrap().0) <= 1_000); }
    }

    #[test]
    fn sizer_try_is_todays_with_size_in_the_buys_place() {
        let l = snipe_build::launch_from_target([7; 32], [8; 32]);
        let (user, prog, holder) = ([1; 32], [2; 32], [3; 32]);
        let a = args(10_000_000 * sg::UNIT, 50 * SOL, &Sizes::default(), [9_000_000, 9_000_000, 5_000_000]).unwrap();
        let g = build::transfer_ix(user, user, 1);
        let sx = size_ix(prog, user, &l, holder, &a);
        let (v, r) = attempt_ixs(user, &l, 110_000, 1_000, g.clone(), sx.clone(), Some(([9; 32], 5)));
        let (v0, r0) = pl::attempt_ixs(user, &l, MID, 1, 110_000, 1_000, g, Some(([9; 32], 5)));
        assert_eq!((v.len(), r), (v0.len(), r0));
        let b = r.buy.unwrap() as usize;
        for i in (0..v.len()).filter(|i| *i != b) { assert_eq!((v[i].program, &v[i].data), (v0[i].program, &v0[i].data)); }
        // SIZE: our program, pump's 17 accounts with pump's flags, then his account read-only; 30 bytes
        assert!(is_size(&v[b], &prog) && !is_size(&v0[b], &prog));
        assert_eq!((v[b].accounts.len(), v[b].data.len(), v[b].accounts[17].key, v[b].accounts[17].writable, v[b].accounts[17].signer), (18, 30, holder, false, false));
        for i in 0..17 { let (x, y) = (&v[b].accounts[i], &v0[b].accounts[i]); assert_eq!((x.key, x.signer, x.writable), (y.key, y.signer, y.writable)); }
        assert_eq!((v[b].accounts[sg::SZ_PUMP].key, v[b].accounts[sg::SZ_USER].key, v[b].accounts[sg::SZ_MINT].key, v[b].accounts[sg::SZ_CURVE].key), (sg::PUMP, user, l.mint, l.bonding_curve));
        assert_eq!(*crate::snipe::PUMP, sg::PUMP);
        assert_eq!(snipe_build::BUY_EXACT_QUOTE_IN_V3_DISC, sg::PUMP_BUY);
    }

    #[test]
    fn sizer_paper_is_the_studys() {
        // at the size it really was the paper is the real result, in both views
        let f = Fill { s: 0.484, tok: 4_400_000.0, v: 43.1, sell: 0.52, pnl: 0.021 };
        let (a, c) = pnl_at(&f, f.s * (1.0 + FEE));
        assert!((a - f.pnl).abs() < 1e-9 && (c - f.pnl).abs() < 1e-9, "{a} {c}");
        // a winner (others bought behind us): bigger = more in the plain view, less than that in the cautious one; a loser loses more with size in both
        let (p75, c75) = pnl_at(&f, 0.75);
        let (p25, c25) = pnl_at(&f, 0.25);
        assert!(p75 > f.pnl && c75 < p75 && p25 < f.pnl && c25 > p25 - 1e-12 && pnl_at(&f, 0.0) == (0.0, 0.0), "{p75} {c75} {p25} {c25}");
        let g = Fill { sell: 0.44, pnl: -0.055, ..f };
        let (p, c) = pnl_at(&g, 0.75);
        assert!(p < g.pnl && (p - c).abs() < 1e-12 && pnl_at(&g, 0.25).0 > g.pnl);
        // the depth from a fill's own record: a buy of 0.484 at a reserve of 43.1 moves the price by ((43.1 + 0.484) / 43.1)^2; a limit 5 % above the landing price
        let (v, d) = depth_of_fill(484_000_000, 1.0, ((43.1f64 + 0.484) / 43.1).powi(2), 1.05).unwrap();
        assert!((v - 43.1).abs() < 1e-9 && (d - 43.1 * (1.05f64.sqrt() - 1.0)).abs() < 1e-9);
        assert_eq!((depth_of_fill(0, 1.0, 1.1, 1.0), depth_of_fill(5, 1.0, 1.0, 1.0)), (None, None));
        assert_eq!((cell_of(true, 0.75), cell_of(true, 0.7499), cell_of(false, 1.5), cell_of(false, 1.4999), cell_of(false, 0.0), cell_of(true, -3.0)), (0, 1, 1, 2, 2, 1));
    }
}
