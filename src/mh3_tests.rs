// dip66 mh3::tests: decide_o on REAL tape cases (the study's extraction r1206 / r1205tail through its own lib3.load: the pool before the
// dump = the token's previous trade's pool; the dump's own post-trade reserves; age / agent trades as the study counts them;
// ~/sniper-handoff/dip66/scratch/parity/fixtures.py), each gate failing, the limit's math, the agent and our own wallet ignored;
// the paper (rows, the sale model by hand, the chain, the expectation, the actual landing); the budgets.
use super::*;
use crate::mh2::{Book, Ledger, Tr};

const AGENT: &str = "BwWK17cbHxwWBKZkUYvzxLcNQ1YVyaFezduWbtm2de6s";
const FEE: f64 = 0.0125;

/// (name, mint, seller, slot, idx, first_slot, agent trades, v0, k0, sol, tok, vsol, vtok, rsol, the study's drop1, the study's rtv)
type Case = (&'static str, &'static str, &'static str, u64, u32, u64, u32, f64, f64, u64, u64, u64, u64, u64, f64, f64);
const CASES: [Case; 7] = [
    ("r1206 pass", "BhNxuiJLbGZjqjZW9rEW72mkFrtLBvhJX9ZDLjTFpump", "ABbLdY622fKCPEKeDjWaHnNPF6Fr6FkNig3bohXMwTFN", 478374769, 14, 478374030, 166, 516126862.0, 534519482346173.0, 137608033, 194321045752119, 378518829, 728840528098292, 156660935, 0.46214891355816101, 0.61596537348118974),
    ("r1205tail pass", "FrevniX1Ey4oCCtUhUf5drVrPRubm4FnWnnrvPpNpump", "3Tv44pwsG7CpBA3JH6NNxYAFHXKumvFvnFXSFtExGBYi", 478330387, 409, 478329469, 127, 560302768.0, 462948423448775.0, 185792167, 229665571787868, 374510601, 692613995236643, 249382168, 0.55323134660359519, 0.59587879840001279),
    ("r1206 drop", "Af4T8KbjjQNadyiUmHJRgUTjTfT26rU5VfTTJ3PBw1uk", "DzdbZ96S213SFfiPHvo3BFiLpMUt2Ses6AFb9NiLTGfC", 478377680, 643, 478377205, 144, 714034814.0, 613318268631896.0, 119764188, 123602886824943, 594270626, 736921155456839, 287795397, 0.30732461661593191, 0.62017646266854454),
    ("r1206 band_lo", "5MvH5niYtMzh671N18kQetJrn442YAYg7juKYtE7pump", "bVXSGLb26tcECrQzc4QGgFSMJthMe4TTb4MfVrnY28R", 478372887, 351, 478372579, 86, 249140218.0, 1114621569370630.0, 105605591, 820082742387025, 143534627, 1934704311757655, 9575604, 0.66808591044413501, 0.855326729620138),
    ("r1206 band_hi", "8o1iQYPURYbeHiWRQs7Zs73MotLbpKS1sk1iqtscpump", "bVXSGLb26tcECrQzc4QGgFSMJthMe4TTb4MfVrnY28R", 478373046, 136, 478372793, 97, 4510374869.0, 389646719351907.0, 1900113057, 283639294844567, 2610261812, 673286014196474, 19336127, 0.66507862784454852, 0.58427771541631734),
    ("r1205tail reserve", "Cd63kAsnRZfUrs7fRgUsDM5nzpoLDqGX964xtECDpump", "4FXjhrKUPBqiNdXKsE9CyzUjFVZMW9CQypsz1pe8zjyo", 478332981, 76, 478326007, 79, 990999007.0, 289275624593309.0, 202531646, 74305508755944, 788467361, 363581133349253, 650178968, 0.36697479613693651, 0.23015807387582349),
    ("r1206 agent_seller", "3ZhXZGThLbaf1z6ZR72MMeWbbbdTyKbkJtrvWj7npump", AGENT, 478372460, 526, 478371658, 260, 1527218071.0, 499978329245664.0, 197671512, 74334721273598, 1071254805, 574313050519262, 352179708, 0.3893473804789932, 0.5126351390640872),
];
fn case(name: &str) -> Case { *CASES.iter().find(|c| c.0 == name).unwrap() }
/// the book as it stood before the dump, and the dump as the executed feed shows it
fn book_tr(c: &Case) -> (Book, Tr) {
    let mint = m1::pk(c.1).unwrap();
    let agent = c.2 == AGENT;
    let r0 = (c.13 + c.9) as f64;
    let mut bk = Book::new(Res { v: c.7, k: c.8, r: r0 }, true, c.5, c.3, c.6, c.3);
    bk.fr = FEE;
    (bk, Tr { slot: c.3, idx: c.4, mint, agent, ours: false, buy: false, sol: c.9, tok: c.10, vsol: c.11, vtok: c.12, rsol: Some(c.13), fr: FEE })
}

#[test]
fn mh3_decide_o_on_tape_cases() {
    let p = Params::O;
    assert_eq!((p.drop, p.limit_post, p.size, p.v_lo, p.v_hi, p.reserve_min, p.min_age, p.min_agn, p.exit_slots, p.tp, p.cost_fill, p.cost_nofill),
        (0.35, 1.02, 20_000_000, 0.25e9, 2.4e9, 0.30, 60, 10, 12, 1.0, 55_100.0, 5_100.0));
    // PASS: two real O35 dumps; drop1 and rtv are the study's to the last digits
    for name in ["r1206 pass", "r1205tail pass"] {
        let c = case(name);
        let (bk, t) = book_tr(&c);
        let d = decide_o(&bk, &t, &p, None);
        assert!(d.trigger && d.pass && d.why.is_empty(), "{name}: {d:?}");
        assert!((d.f.drop - c.14).abs() < 1e-12 && (d.f.rtv - c.15).abs() < 1e-12, "{name}: {} vs {}, {} vs {}", d.f.drop, c.14, d.f.rtv, c.15);
        assert_eq!((d.f.age, d.f.agn, d.f.v1, d.f.size, d.f.slot, d.f.idx), (c.3 - c.5, c.6, c.11 as f64, 20_000_000, c.3, c.4));
        // the non-agent dump is constant product: the book's pool minus the sold SOL = the event's virtual SOL
        assert!((c.7 - c.9 as f64 - c.11 as f64).abs() <= 1.0, "{name}");
        // the limit: min out = what 0.02 SOL buys at 1.02 x p_after on the post-dump curve
        let (mo, lim, _) = pl::limit_min_out(c.11, c.12, 20_000_000, FEE, -0.02).unwrap();
        assert_eq!(d.f.min_out, mo);
        assert!((lim / (1.02 * c.11 as f64 / c.12 as f64) - 1.0).abs() < 1e-12 && (d.f.limit_p / 1e9 - lim).abs() < 1e-15);
    }
    // EACH GATE on its own real case
    for (name, why, trigger) in [("r1206 drop", "drop", false), ("r1206 band_lo", "band", true), ("r1206 band_hi", "band", true), ("r1205tail reserve", "reserve", true)] {
        let c = case(name);
        let (bk, t) = book_tr(&c);
        let d = decide_o(&bk, &t, &p, None);
        assert_eq!((d.trigger, d.pass, d.why), (trigger, false, why), "{name}: {d:?}");
        assert!((d.f.drop - c.14).abs() < 1e-12, "{name}");
    }
    // the agent's own sell (a 39% drop on a pool in the band): never a trigger
    let (bk, t) = book_tr(&case("r1206 agent_seller"));
    assert!(t.agent);
    assert_eq!((decide_o(&bk, &t, &p, None).trigger, decide_o(&bk, &t, &p, None).why), (false, "agent_seller"));
    // OUR OWN wallet's sell of a passing case: never a trigger
    let (bk, t) = book_tr(&case("r1206 pass"));
    assert_eq!(decide_o(&bk, &Tr { ours: true, ..t }, &p, None).why, "our_wallet");
    // a BUY is not a dump
    assert_eq!(decide_o(&bk, &Tr { buy: true, ..t }, &p, None).why, "buy");
    // young token / few agent trades (the passing case's book seen 59 slots / 9 agent trades)
    let y = Book { first_slot: t.slot - 59, ..bk.clone() };
    assert_eq!(decide_o(&y, &t, &p, None).why, "young");
    assert!(decide_o(&Book { first_slot: t.slot - 60, ..bk.clone() }, &t, &p, None).pass);
    let a = Book { agn: 9, ..bk.clone() };
    assert_eq!(decide_o(&a, &t, &p, None).why, "few_agent_trades");
    // a complete curve; a trade older than the book's newest slot (feed order broken)
    assert_eq!(decide_o(&Book { complete: true, ..bk.clone() }, &t, &p, None).why, "complete");
    assert_eq!(decide_o(&Book { last_slot: t.slot + 1, ..bk.clone() }, &t, &p, None).why, "stale_slot");
    // the keys move the gates: drop 0.50 refuses the 46% dump; the pool band; the reserve guard off; the probe size
    assert_eq!(decide_o(&bk, &t, &Params { drop: 0.50, ..p }, None).why, "drop");
    assert_eq!(decide_o(&bk, &t, &Params { v_lo: 0.40e9, ..p }, None).why, "band");
    let (rb, rt) = book_tr(&case("r1205tail reserve"));
    assert!(decide_o(&rb, &rt, &Params { reserve_min: 0.0, ..p }, None).pass);
    assert_eq!(decide_o(&bk, &t, &p, Some(5_000_000)).f.size, 5_000_000);
}

/// THE LIMIT: the min out fills the buy iff the price where it lands is at or under 1.02 x p_after (the same curve); anyone who
/// buys first by more than that makes it fail (pump's 6042)
#[test]
fn mh3_limit_refuses_when_someone_bought_first() {
    let c = case("r1206 pass");
    let (bk, t) = book_tr(&c);
    let d = decide_o(&bk, &t, &Params::O, None);
    let post = Res { v: c.11 as f64, k: c.12 as f64, r: c.13 as f64 };
    let x = 20_000_000.0 / (1.0 + FEE);
    let out = |r: &Res| (r.k * x / (r.v + x)).floor() as u64;
    // nobody before us: fills
    assert!(out(&post) >= d.f.min_out);
    // a buyer before us who lifts the price 1.5%: still fills; 2.5%: refused
    let lift = |m: f64| { let sol = post.v * (m.sqrt() - 1.0); post.after_buy(sol).0 };
    assert!((lift(1.015).price() / post.price() - 1.015).abs() < 1e-9);
    assert!(out(&lift(1.015)) >= d.f.min_out, "1.5% above p_after fills");
    assert!(out(&lift(1.025)) < d.f.min_out, "2.5% above p_after is refused (6042)");
    // the exact edge: 1.02 x p_after on the same curve buys the min out
    let e = lift(1.02);
    assert!((out(&e) as i64 - d.f.min_out as i64).abs() <= 1);
    // a seller after the dump (the price lower still): fills, more tokens
    assert!(out(&post.after_sell(1e13).0) > out(&post));
}

fn tr(t: &Tr, slot: u64, idx: u32, agent: bool, buy: bool, post: &Res) -> Tr { Tr { slot, idx, agent, buy, ours: false, vsol: post.v as u64, vtok: post.k as u64, ..*t } }
fn pool(r: &Res) -> Pool { Pool { v: r.v, k: r.k, r: r.r } }

/// THE PAPER BY HAND: nothing trades after the dump: every row fills at the same pool; the timer sells 12 slots after the fill into
/// that pool: the round trip returns x less pump's fee
#[test]
fn mh3_paper_timer_by_hand() {
    let c = case("r1206 pass");
    let (bk, t) = book_tr(&c);
    let d = decide_o(&bk, &t, &Params::O, None);
    let post = Res { v: c.11 as f64, k: c.12 as f64, r: c.13 as f64 };
    let mut pp = Paper::new(PaperP::of(&Params::O));
    pp.open(7, t.mint, t.slot, t.idx, pool(&post), 20_000_000, FEE, d.f.min_out, false, true);
    assert!(pp.chain_open(&t.mint, t.slot + 500), "blocked until the chain row decides");
    pp.clock(t.slot + 2 + 12);
    assert!(pp.take().is_empty(), "slot + 2's row sells after slot + 14");
    pp.clock(t.slot + 2 + 12 + 3);
    let r = pp.take().pop().unwrap();
    let size = 20_000_000.0;
    let x = size / (1.0 + FEE);
    let want = x * (1.0 - FEE) - size;
    for row in r.rows.iter().chain(r.grid.iter()) {
        assert!(row.fill && row.exit == "timer" && row.held == 12, "{row:?}");
        assert!((row.curve * 1e9 - want).abs() < 1.0, "{} {want}", row.curve * 1e9);
        assert!((row.pnl - (want - 55_100.0) / 1e9).abs() < 1e-12);
    }
    assert_eq!(r.rows.iter().map(|x| x.row).collect::<Vec<_>>(), ["30", "60", "110", "next"]);
    // the expectation: every grid row filled at the same curve: f = 1, net = curve - the fill cost; CAL = B x curve (a loss) - KF x fill cost - (1 - KF) x no-fill cost
    assert!((r.exp.f - 1.0).abs() < 1e-12 && (r.exp.curve - want / 1e9).abs() < 1e-12 && (r.exp.net - (want - 55_100.0) / 1e9).abs() < 1e-12);
    assert!((r.exp.cal - (CAL_B * want / 1e9 - CAL_KF * 55_100e-9 - (1.0 - CAL_KF) * 5_100e-9)).abs() < 1e-12);
    // the chain row (n50) decided at its timer: slot + 1 + 12; free after it
    assert!(pp.chain_open(&t.mint, t.slot + 13) && !pp.chain_open(&t.mint, t.slot + 14));
    assert!((PROBE_1K.iter().sum::<f64>() - 1.0).abs() < 1e-12);
}

/// THE PAPER'S FILLS AND EXITS: a buyer 25 tx behind the dump lifts the price 5%: rows behind it do not fill (the limit), rows before
/// it do; an agent BUY two slots later that leaves the price with our tokens in >= entry sells (tp) at the lag model's positions;
/// the reserve guard
#[test]
fn mh3_paper_fills_and_exits() {
    let c = case("r1206 pass");
    let (bk, t) = book_tr(&c);
    let d = decide_o(&bk, &t, &Params::O, None);
    let mut post = Res { v: c.11 as f64, k: c.12 as f64, r: c.13 as f64 };
    let mut pp = Paper::new(PaperP::of(&Params::O));
    pp.open(9, t.mint, t.slot, t.idx, pool(&post), 20_000_000, FEE, d.f.min_out, false, true);
    // another wallet buys 25 tx behind: +5% price
    let (p2, _) = post.after_buy(post.v * (1.05f64.sqrt() - 1.0));
    post = p2;
    pp.trade(&tr(&t, t.slot, t.idx + 26, false, true, &post), pool(&post));
    // the agent buys in slot + 2, a big lift: tp for the filled rows (s20 is in front of the buyer: filled)
    let (p3, ..) = m1::predict(&post, true, 2000).unwrap();
    post = p3;
    pp.trade(&tr(&t, t.slot + 2, 40, true, true, &post), pool(&post));
    pp.clock(t.slot + 20);
    let r = pp.take().pop().unwrap();
    let g = |n: &str| *r.grid.iter().chain(r.rows.iter()).find(|x| x.row == n).unwrap();
    assert!(g("s20").fill && !g("s45").fill && !g("30").fill && !g("next").fill && !g("n2100").fill, "{:?}", r.grid);
    let s20 = g("s20");
    assert_eq!((s20.exit, s20.exit_slot, s20.held), ("tp", t.slot + 2, 2));
    // by hand: the agent buy's pool for every lag point (no trade after it): (V + x) n / K, pump's fee
    let x = 20_000_000.0 / (1.0 + FEE);
    let pre = Res { v: c.11 as f64, k: c.12 as f64, r: 0.0 };
    let n = pre.k * x / (pre.v + x);
    let y = ((post.v + x) * n / post.k).min(post.r + x) * (1.0 - FEE);
    assert!((s20.out * 1e9 - y).abs() < 1.0 && s20.curve > 0.0, "{} {y}", s20.out * 1e9);
    assert!(r.same_n == 1 && r.next_n == 0);
    // the expectation counts only the filled grid points: s20's weight
    assert!((r.exp.f - PROBE_1K[0]).abs() < 1e-12);
    // the chain row n50 did not fill but is followed: its decision is the agent buy (slot + 2): the token is free after it
    assert!(!pp.chain_open(&t.mint, t.slot + 3));
    // THE RESERVE GUARD: a buy that leaves real / virtual tokens (with ours out) under 0.30 sells at once ("reserve")
    let mut pp = Paper::new(PaperP::of(&Params::O));
    let post = Res { v: c.11 as f64, k: c.12 as f64, r: c.13 as f64 };
    pp.open(10, t.mint, t.slot, t.idx, pool(&post), 20_000_000, FEE, d.f.min_out, false, false);
    let want_k = m1::TOK_FLOOR / 0.75;
    let (p4, _) = post.after_buy(post.v * (post.k - want_k) / want_k);
    pp.trade(&tr(&t, t.slot + 1, 400, false, true, &p4), pool(&p4));
    pp.clock(t.slot + 30);
    let r = pp.take().pop().unwrap();
    assert!(r.grid.iter().filter(|x| x.fill).all(|x| x.exit == "reserve"), "{:?}", r.grid);
    assert!(!r.chain && !pp.chain_open(&t.mint, t.slot));
}

/// THE ACTUAL LANDING (probe / live): our real fill's row (real tokens, the pool with our buy in the tape) and a 6042 landing
#[test]
fn mh3_paper_actual_landing() {
    let c = case("r1205tail pass");
    let (bk, t) = book_tr(&c);
    let d = decide_o(&bk, &t, &Params::O, None);
    let post = Res { v: c.11 as f64, k: c.12 as f64, r: c.13 as f64 };
    let mut pp = Paper::new(PaperP::of(&Params::O));
    pp.open(11, t.mint, t.slot, t.idx, pool(&post), 20_000_000, FEE, d.f.min_out, true, true);
    // our buy lands 12 tx behind: the actual row first, then the tape takes our trade
    let x = 20_000_000.0 / (1.0 + FEE);
    let (withus, tok) = post.after_buy(x);
    pp.land_fill(11, t.slot, t.idx + 13, tok as u64, x as u64);
    pp.trade(&Tr { ours: true, ..tr(&t, t.slot, t.idx + 13, false, true, &withus) }, pool(&withus));
    // the window waits for nothing more; the timer sells
    pp.clock(t.slot + 20);
    let r = pp.take().pop().unwrap();
    let a = r.act.clone().unwrap();
    assert_eq!((a.slot, a.idx, a.res.as_str(), a.paper_fill, a.r.fill, a.r.exit), (t.slot, t.idx + 13, "ok", true, true, "timer"));
    // sold into the tape's pool with our buy in it: V n / (K + n) = x back, less the fee
    assert!((a.r.out * 1e9 - (withus.v * tok / (withus.k + tok)).min(withus.r) * (1.0 - FEE)).abs() < 2.0, "{a:?}");
    assert!(r.fired);
    // a 6042 landing: no fill, the no-fill cost; the window does not wait for it any more
    let mut pp = Paper::new(PaperP::of(&Params::O));
    pp.open(12, t.mint, t.slot, t.idx, pool(&post), 20_000_000, FEE, d.f.min_out, true, false);
    let (lifted, _) = post.after_buy(post.v * 0.03);
    pp.trade(&tr(&t, t.slot, t.idx + 5, false, true, &lifted), pool(&lifted));
    pp.land_fail(12, t.slot, t.idx + 40, "6042");
    pp.clock(t.slot + 20);
    let a = pp.take().pop().unwrap().act.unwrap();
    assert_eq!((a.res.as_str(), a.paper_fill, a.r.fill), ("6042", false, false));
    assert!((a.r.pnl + 5_100e-9).abs() < 1e-15);
    // a fired window whose landing never comes is given up 64 slots after the dump
    let mut pp = Paper::new(PaperP::of(&Params::O));
    pp.open(13, t.mint, t.slot, t.idx, pool(&post), 20_000_000, FEE, d.f.min_out, true, false);
    pp.clock(t.slot + 30);
    assert!(pp.take().is_empty());
    pp.clock(t.slot + 70);
    assert!(pp.take().pop().unwrap().act.is_none());
}

#[test]
fn mh3_budgets_from_the_run_ledger() {
    let b = Budgets::PROBE;
    assert_eq!((b.max_fills, b.loss_cap, b.fee_cap, b.sell_fail_max), (300, 100_000_000, 100_000_000, 3));
    let mut l = Ledger::default();
    l.roll(20_000 * 86_400);
    assert!(budget_hit(&b, 0, &l, 0).is_none());
    assert_eq!(budget_hit(&b, 300, &l, 0).map(|x| x.0), Some("max_fills"));
    // the loss cap reads the RUN total (a new UTC day does not reset it)
    l.open(1, -60_000_000, true); l.settle(1, 0, true);
    l.roll(20_001 * 86_400);
    l.open(2, -45_000_000, true); l.settle(2, 0, true);
    assert_eq!(budget_hit(&b, 2, &l, 0).map(|x| x.0), Some("loss_cap"));
    // failed-transaction fees of the run (they are a wallet loss too: with equal caps the loss cap says it first)
    let mut l = Ledger::default();
    for _ in 0..19_608 { l.failed_try(5_100); }
    assert_eq!(budget_hit(&b, 0, &l, 0).map(|x| x.0), Some("loss_cap"));
    assert_eq!(budget_hit(&Budgets { loss_cap: 1_000_000_000, ..b }, 0, &l, 0).map(|x| x.0), Some("fee_cap"));
    assert_eq!(budget_hit(&b, 0, &Ledger::default(), 3).map(|x| x.0), Some("sell_failed"));
}
