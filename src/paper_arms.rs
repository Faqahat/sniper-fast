//! dip70 PAPER: how every arm plugs in. ONE description per arm kind (`PaperArm`): its exit rule, its landing group, its try validity
//! (the guard asserts its tries carry, checked on the replayed book) and, for an arm in LOG mode, the send schedule the dry sender runs.
//! An arm declares these; it writes no paper maths (fill model, landing, costs, P&L are paper.rs's, the same for all). A kind without a
//! description (a new arm) gets the default: its own name as the landing group (the pooled library until a model version measured it:
//! "borrowed"), the run's T2 exit, no extra asserts.
//!
//! The values here are the arms' code defaults (dip69's engine); the engine glue takes the run's own values from the arm's start / config
//! records when it has them (`ArmCfg`).

use crate::paper::MintTape;

/// an arm's exit, as its engine code applies it
#[derive(Clone, Debug, PartialEq)]
pub enum Exit {
    /// T2 / RA / SCH: the millisecond timer (presend_live time-ms) + the value exit (TP / SL of the spend, at every other trade)
    TimerMs { ms: u64 },
    /// a slot timer (PD7 1, PD7V4 2, DX1 1, SPLIT 1, HM1 1, WF1 2, BT2 3, MH1 23, ...)
    TimerSlots { slots: u64 },
    /// BT1: sold at the first slot with no other trade after `min_hold` slots, capped (MODELLED as its timer cap: the quiet test needs the
    /// arm's own sell landings, which no model version measured yet)
    Quiet { min_hold: u64, quiet: u64, cap: u64 },
    /// MH1: the agent-buy take-profit (x tp of the spend) or the slot timer (MODELLED as TP on the replayed curve + the timer)
    AgentBuy { tp: f64, slots: u64 },
    /// the arm trades a market paper cannot replay yet
    Unsupported,
}
impl Exit {
    pub fn json(&self) -> serde_json::Value {
        match self {
            Exit::TimerMs { ms } => serde_json::json!({"kind": "time-ms", "ms": ms}),
            Exit::TimerSlots { slots } => serde_json::json!({"kind": "time-limit", "slots": slots}),
            Exit::Quiet { min_hold, quiet, cap } => serde_json::json!({"kind": "quiet", "min_hold": min_hold, "quiet": quiet, "cap": cap}),
            Exit::AgentBuy { tp, slots } => serde_json::json!({"kind": "agent-buy", "tp": tp, "slots": slots}),
            Exit::Unsupported => serde_json::json!({"kind": "unsupported"}),
        }
    }
    /// the sell set's shift against the T2 / RA timer's set (about one slot after the buy): an N-slot timer sells N - 1 slots later
    pub fn sell_shift(&self) -> i64 {
        match self {
            Exit::TimerMs { .. } | Exit::Unsupported => 0,
            Exit::TimerSlots { slots } => *slots as i64 - 1,
            Exit::Quiet { cap, min_hold, .. } => (*min_hold.max(&1)).min(*cap) as i64 - 1,
            Exit::AgentBuy { slots, .. } => *slots as i64 - 1,
        }
    }
}

/// one guard assert a try of the arm carries (checked at its landing on the replayed book; besides the price limit and the slot deadline)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assert {
    /// the CYBER guard (snipe-guard holders mode, g1): at most `max_viol` listed holders under their floors (T2 / RA / SCH tries that carry floors)
    HolderFloors,
    /// WF1's g1 (no watched wallet holds T yet = the try fails) and g6 (the curve under B)
    Wf1Holder,
    /// PD7 / PD7V4 / PD7V6 / DX1 / SPLIT: the holder-out check (odd try: the holder's amount <= the ceiling; even try: its account closed)
    Pd7HolderOut,
    /// HM1: the check-present rule (the try never goes without its holder check; the same amount / closed checks)
    Hm1Check,
    /// CROWDEXIT floors when it is live (its set's floors on a T2 / RA try)
    CrowdexitFloors,
    /// own balance (g3: we already hold the token = the try fails)
    OwnBalance,
    /// the slot (g2: landed after the last valid slot)
    Slot,
    /// dip71 LEADCOPY: the CYBER guard's leader floors (1 whole token on each leader's token account, max_viol n - 1): valid only while at
    /// least one leader holds >= 1 token (its balance from the mint's trades on the feed)
    LeaderFloors,
}
impl Assert {
    pub fn name(&self) -> &'static str {
        match self { Assert::HolderFloors => "holder_floors", Assert::Wf1Holder => "wf1_g1_no_holder", Assert::Pd7HolderOut => "pd7_holder_out", Assert::Hm1Check => "hm1_check_present",
            Assert::CrowdexitFloors => "crowdexit_floors", Assert::OwnBalance => "own_balance", Assert::Slot => "slot", Assert::LeaderFloors => "lc_leader_floors" }
    }
}

/// how far paper supports an arm
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    /// live windows from the arm's own tries; log windows from the dry sender
    Full,
    /// no number: the record says "paper": "unsupported" and why
    Unsupported(&'static str),
}

/// the limit rule of an arm's try (the dry sender's)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lim {
    /// (1 - drop) x the curve price at the try's signing (T2 / RA / SCH: att_limit)
    Drop(f64),
    /// a fixed price
    Price(f64),
    /// r x the curve price at the try's signing (PD7 family: limit_p / ref_p; HM1 / SPLIT: (limit / curve)^2, re-priced every try)
    RatioSign(f64),
    /// r x the curve price just before the window (MH1: limit / p_ref)
    RatioBase(f64),
    /// a fixed vSOL ceiling (BT's lim_vsol, WF1's B x 1.135): fills while the curve's vSOL <= v
    Vsol(u64),
    /// dip78 MC2: the decoded E5 gate t07 on the curve at the try's signing (S): fills while vSOL <= S - max(2.0 SOL, 4.08 % of S)
    /// (the gate's V_max; the band's top 90 SOL), i.e. the limit price at V_max on the signing curve's k
    Gate07,
}

/// dip78 MC2: the gate's V_max for the signing vSOL `s` (lamports): s - max(2.0 SOL, ceil(40,800 ppm of s)), <= 90 SOL (0: none)
pub fn gate07_vmax(s: u64) -> u64 {
    let rel = (s as u128 * 40_800).div_ceil(1_000_000) as u64;
    s.checked_sub(2_000_000_000u64.max(rel)).map_or(0, |v| v.min(90_000_000_000))
}

/// an arm's caps and one-position rules (live; the dry sender applies them to its paper fills so log reads what live would have sent)
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Caps {
    /// fills per run (0 = none)
    pub max_fills: u64,
    /// positions open at once (0 = no rule)
    pub max_positions: u64,
    /// windows armed at once (0 = no rule)
    pub max_windows: u64,
    /// failed-try fee budget (lamports per run; 0 = none) and realized loss cap (lamports; 0 = none)
    pub fee_budget: u64, pub loss_cap: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PaperArm {
    /// the records' "kind" (presend_attempt / fill / ...), the display name
    pub kind: &'static str, pub name: &'static str,
    /// the landing library's group in the model (its own cells or "borrowed" from the pooled ones) and its sell set's group
    pub group: &'static str, pub sell_group: Option<&'static str>,
    pub exit: Exit,
    /// the value exit (TP, SL of the spend), None: none
    pub tpsl: Option<(f64, f64)>,
    pub asserts: &'static [Assert],
    /// the dry sender's schedule: tries per armed slot, the slot deadline (+N; 0 = the armed slot itself), the size (lamports)
    pub k: u64, pub dl: u64, pub size: u64,
    pub caps: Caps,
    pub support: Support,
    /// the log record that opens the arm's would-window (the dry sender's input); None: the arm has no log window (T2 / RA log = no window)
    pub log_window: Option<&'static str>,
}

const T2_ASSERTS: &[Assert] = &[Assert::HolderFloors, Assert::CrowdexitFloors, Assert::OwnBalance, Assert::Slot];
const PD7_ASSERTS: &[Assert] = &[Assert::Pd7HolderOut, Assert::OwnBalance, Assert::Slot];
const HM1_ASSERTS: &[Assert] = &[Assert::Hm1Check, Assert::OwnBalance, Assert::Slot];
const WF1_ASSERTS: &[Assert] = &[Assert::Wf1Holder, Assert::OwnBalance, Assert::Slot];
const PLAIN: &[Assert] = &[Assert::OwnBalance, Assert::Slot];
const LC_ASSERTS: &[Assert] = &[Assert::LeaderFloors, Assert::OwnBalance, Assert::Slot];

/// T2 / RA's exit: 125 ms + TP / SL 20 % (presend_live tp / sl; LM-v2's tpsl)
pub const T2_EXIT_MS: u64 = 125;
pub const T2_TPSL: (f64, f64) = (0.2, 0.2);

/// THE TABLE (dip69's arms; the code defaults: the run's own values come from its records)
pub fn table() -> Vec<PaperArm> {
    let a = |kind, name, group, exit, tpsl, asserts, k, dl, size, caps, log_window| PaperArm { kind, name, group, sell_group: None, exit, tpsl, asserts, k, dl, size, caps, support: Support::Full, log_window };
    let none = Caps::default();
    let mut v = vec![
        a("t2", "T2", "t2", Exit::TimerMs { ms: T2_EXIT_MS }, Some(T2_TPSL), T2_ASSERTS, 12, 1, 850_000_000, none, None),
        a("rearm", "RA", "rearm", Exit::TimerMs { ms: T2_EXIT_MS }, Some(T2_TPSL), T2_ASSERTS, 12, 1, 750_000_000, none, None),
        // dip73 RA SKIP SHADOW (log only): a skipped re-arm window on RA's rules, RA's landing library and exit; no holder floors on its
        // dry tries (the shadow record has none: PLAIN), no live stops (an upper bound); its own arm so the live RA's paper is untouched
        a("rearm_skip", "RA-SKIP", "rearm", Exit::TimerMs { ms: T2_EXIT_MS }, Some(T2_TPSL), PLAIN, 12, 1, 750_000_000, none, Some("presend_live_rearm_skip_shadow")),
        // dip75 E5F (log only; ps75_e5f.rs): the shadow arm that follows a rival's on-chain tries: its would-window [lo, hi] from the
        // slot after the rival's first try, 12 tries per slot at our 0.88 limit, 0.5 SOL, RA's landing library (borrowed); the sell one
        // slot after the landing (the study's replay: ~/sniper-studies/sniper-e5clone-1211 S1_shadow_spec A.5), no value exit
        a("e5f", "E5F", "rearm", Exit::TimerSlots { slots: 1 }, None, PLAIN, 12, 1, 500_000_000, none, Some("e5f_window")),
        // dip78 MC2 (ps78_mc2.rs): the E5-follow arm's would-window [lo, hi] (the same slot or the next as the source's first try, open while its
        // tries keep coming, + 2 slots), the record's k = the mean planned tries per slot (24 Jito / Agave, 8 batched leaders, half from window
        // slot 6), the decoded gate t07 as the limit (Lim::Gate07), mc2_size 0.25 SOL, deadline + 1, RA's landing library (borrowed), the sell one
        // slot after the landing; its live budgets 150 fills / 0.10 SOL fees / 0.15 SOL loss. A live window's own tries are the live part (dip70)
        a("mc2", "MC2", "rearm", Exit::TimerSlots { slots: 1 }, None, PLAIN, 16, 1, 250_000_000, Caps { max_fills: 150, max_positions: 2, fee_budget: 100_000_000, loss_cap: 150_000_000, ..none }, Some("mc2_window")),
        // dip90 BOUNCER (ps90_bn1.rs): a window on the RE-ARM PATH opened by the dump ledger's state rule: RA's landing library (borrowed) and
        // RA's exit (the ms timer + TP / SL); its would-window [lo, hi] is written at its end (bn1_window_end: k, size, the limit's price drop);
        // no holder floors on its dry tries (PLAIN); a live window's own tries are the live part (dip70). Budgets 100 fills / 0.30 / 0.30 SOL
        a("bn1", "BOUNCER", "rearm", Exit::TimerMs { ms: T2_EXIT_MS }, Some(T2_TPSL), PLAIN, 12, 1, 250_000_000, Caps { max_fills: 100, fee_budget: 300_000_000, loss_cap: 300_000_000, ..none }, Some("bn1_window_end")),
        // dip90 SEER (ps90_sr1.rs): BOUNCER's shape (a re-arm-path window, RA's landing library and exit), opened by the model's score; its
        // would-window [lo, hi] is written at its end (sr1_window_end: k, size, the limit's price drop). Budgets 100 fills / 0.30 / 0.30 SOL
        a("sr1", "SEER", "rearm", Exit::TimerMs { ms: T2_EXIT_MS }, Some(T2_TPSL), PLAIN, 12, 1, 250_000_000, Caps { max_fills: 100, fee_budget: 300_000_000, loss_cap: 300_000_000, ..none }, Some("sr1_window_end")),
        // dip92 RECON (ps92_rec1.rs): BOUNCER's shape (a re-arm-path window, RA's landing library and exit) on the slots listed rivals try; its
        // would-window [lo, hi] = a run of ON slots, written at its end (rec1_window_end). 0.49 SOL; budgets 80 fills / 0.60 / 0.50 SOL
        a("rec1", "RECON", "rearm", Exit::TimerMs { ms: T2_EXIT_MS }, Some(T2_TPSL), PLAIN, 12, 1, 490_000_000, Caps { max_fills: 80, fee_budget: 600_000_000, loss_cap: 500_000_000, ..none }, Some("rec1_window_end")),
        // dip93 BOTH (ps93_both.rs): RECON's shape on the slots where SEER's model and the record rule agree; its would-window [lo, hi] = a run of such
        // slots (sr1_both_window_end); its live tries are the "kind": "sr1" records. 0.49 SOL; budgets 80 fills / 0.30 / 0.50 SOL
        a("both", "BOTH", "rearm", Exit::TimerMs { ms: T2_EXIT_MS }, Some(T2_TPSL), PLAIN, 12, 1, 490_000_000, Caps { max_fills: 80, fee_budget: 300_000_000, loss_cap: 500_000_000, ..none }, Some("sr1_both_window_end")),
        // dip95 THE POOL ARM (ps95_pp1.rs): PumpSwap pools (its own stream's trades), a run of ON slots of the frozen model cut into windows of
        // pp1_split slots, written at their end (pp1_window_end); 10 tries a slot, 12 % under the price a try was made from, 0.49 SOL, sold 5
        // slots after the landing, no value exit; RA's landing library (borrowed: a landing on pools was never measured); one position per POOL
        // (paper_online's rule); budgets 100 fills / 0.60 / 0.50 SOL. The paper's fee is pump's 1.25 % a side; the pool's own is in the record
        a("pp1", "POOL", "rearm", Exit::TimerSlots { slots: 5 }, None, PLAIN, 10, 1, 490_000_000, Caps { max_fills: 100, fee_budget: 600_000_000, loss_cap: 500_000_000, ..none }, Some("pp1_window_end")),
        // SCH: T2's path and exit (ps69_sch), its would-window in log
        a("sch", "SCH", "sch", Exit::TimerMs { ms: T2_EXIT_MS }, Some(T2_TPSL), PLAIN, 12, 1, 100_000_000, Caps { max_fills: 150, fee_budget: 300_000_000, loss_cap: 150_000_000, ..none }, Some("presend_sch_would_arm")),
        // dip70a MC1 (ps68_mc1): mc1_k 12 tries per armed slot, the slot deadline + 1, base 0.5 SOL (the tiers: paper_online), the sell
        // mc1_exit 1 slot after the landing; one position (+ the cooldown), its run budgets 150 fills / 0.3 SOL fees / 0.1 SOL loss;
        // max_windows 1 and the overlap rule are applied in record order (paper_online: the window's "pre" weight)
        a("mc1", "MC1", "mc1", Exit::TimerSlots { slots: 1 }, None, PLAIN, 12, 1, 500_000_000,
            Caps { max_fills: 150, max_positions: 1, fee_budget: 300_000_000, loss_cap: 100_000_000, ..none }, Some("mc1_arm")),
        // dip88 MC3 (ps87_mc3 = MC1's arm with the retrained scorer, its own mc3* keys / records / budgets): MC1's rules and MC1's landing
        // group (the same PF1 machinery and limit tries); the run's mc3 keys come from presend_live_ledger_mode dip87.mc3
        a("mc3", "MC3", "mc1", Exit::TimerSlots { slots: 1 }, None, PLAIN, 12, 1, 500_000_000,
            Caps { max_fills: 150, max_positions: 1, fee_budget: 300_000_000, loss_cap: 100_000_000, ..none }, Some("mc3_arm")),
        // dip70a PF1 (ps63_pf1 / pf1ctl): pf1_k 12 per armed slot (create + 1 .. the creator's first sell + pf1_after_sell, <= create +
        // pf1_window_slots), deadline + 1, pf1_size 0.05 SOL, limit (1 - pf1_drop) x the latest price, sell pf1_exit 1 slot after the landing;
        // one position, pf1_max_windows 2, budgets 400 fills / 2.5 SOL fees / 0.25 SOL loss. The log window: pf1_decision (log: would_arm,
        // no gate; paper: arm)
        a("pf1", "PF1", "pf1", Exit::TimerSlots { slots: 1 }, None, PLAIN, 12, 1, 50_000_000,
            Caps { max_fills: 400, max_positions: 1, max_windows: 2, fee_budget: 2_500_000_000, loss_cap: 250_000_000 }, Some("pf1_decision")),
        // PF2 = a live PF1 window on a lean_only send profile (dip68 stage 1; its pf1_window_end carries land{} and sp): trust "unverified"
        a("pf2", "PF2", "pf1", Exit::TimerSlots { slots: 1 }, None, PLAIN, 12, 1, 50_000_000,
            Caps { max_fills: 400, max_positions: 1, max_windows: 2, fee_budget: 2_500_000_000, loss_cap: 250_000_000 }, Some("pf1_window_end")),
        a("mh1", "MH1", "mh1", Exit::AgentBuy { tp: 1.3, slots: 23 }, None, PLAIN, 3, 0, 57_000_000, Caps { max_fills: 100, max_positions: 1, ..none }, Some("presend_live_mh1")),
        a("hm1", "HM1", "hm1", Exit::TimerSlots { slots: 1 }, None, HM1_ASSERTS, 4, 1, 200_000_000, Caps { max_positions: 1, ..none }, Some("presend_live_hm1_arm")),
        a("devx", "DX1", "devx", Exit::TimerSlots { slots: 1 }, None, PD7_ASSERTS, 8, 1, 200_000_000, Caps { max_positions: 1, ..none }, Some("presend_live_devx_arm")),
        a("split", "SPLIT", "split", Exit::TimerSlots { slots: 1 }, None, PD7_ASSERTS, 7, 1, 200_000_000, Caps { max_positions: 1, ..none }, Some("presend_live_split_arm")),
        a("bt1", "BT1", "bt1", Exit::Quiet { min_hold: 3, quiet: 1, cap: 50 }, None, PLAIN, 5, 0, 200_000_000, Caps { max_fills: 100, max_positions: 1, max_windows: 3, fee_budget: 500_000_000, loss_cap: 250_000_000 }, Some("presend_live_bt_win")),
        a("bt2", "BT2", "bt2", Exit::TimerSlots { slots: 3 }, None, PLAIN, 5, 0, 200_000_000, Caps { max_fills: 100, max_positions: 1, max_windows: 3, fee_budget: 500_000_000, loss_cap: 250_000_000 }, Some("presend_live_bt_win")),
        a("predl7", "PD7", "predl7", Exit::TimerSlots { slots: 1 }, None, PD7_ASSERTS, 11, 1, 350_000_000, Caps { max_positions: 1, ..none }, Some("presend_live_predl7_arm")),
        a("pd7v4", "PD7V4", "predl7", Exit::TimerSlots { slots: 2 }, None, PD7_ASSERTS, 11, 1, 350_000_000, Caps { max_positions: 1, ..none }, Some("presend_live_pd7v4_arm")),
        a("pd7v6", "PD7V6", "pd7v6", Exit::TimerSlots { slots: 1 }, None, PD7_ASSERTS, 11, 1, 350_000_000, Caps { max_positions: 1, ..none }, Some("presend_live_pd7v6_arm")),
        a("wf1", "WF1", "wf1", Exit::TimerSlots { slots: 2 }, None, WF1_ASSERTS, 3, 1, 220_000_000, Caps { max_positions: 1, ..none }, Some("presend_live_wf1_trig")),
        // dip71 LEADCOPY (ps71_lc): T2's path, lc_k 12 tries per armed slot, deadline + 1, lc_size 0.1 SOL, the limit (1 + lc_max_up) x the latest
        // price (the record's "drop" = -lc_max_up), every try the leader-floor guard (try_valid), the lc_exit 25-slot timer, no TP / SL; one
        // position at a time (the run's), lc_max_windows 3, its budgets 150 fills / 0.3 SOL fees / 0.15 SOL loss; borrowed landing
        a("lc", "LEADCOPY", "lc", Exit::TimerSlots { slots: 25 }, None, LC_ASSERTS, 12, 1, 100_000_000,
            Caps { max_fills: 150, max_positions: 1, max_windows: 3, fee_budget: 300_000_000, loss_cap: 150_000_000 }, Some("presend_lc_would_arm")),
        // dip70a GD-P (GRAD-DUMP pre-sent; dip67 builds it log / paper only): on the PumpSwap POOL of a followed graduation (paper_tape::pool_row:
        // the pool's virtual curve Q + V over B), from the pool's first trade to its first trade + gd_max_ds 6 + gd_late_slots 1 (or his first
        // pool sell + 1), a limit at the pool-open price x gd's pre-sent cap 0.97, gd_size 0.1 SOL, the sell gd_exit_slots 100 slots later;
        // the reserve guard (sell at once when the real quote falls 30 % below the quote after our buy) MODELLED as a value stop at 0.43
        // (a 30 % real-quote drop at Q 65 / V 17.6 SOL: (1 - 0.3 x 65 / 82.6)^2 x the fees); GD's budgets; borrowed landing. The tries per
        // slot (12) are MODELLED: GD-P has no live schedule
        PaperArm { tpsl: Some((10.0, 0.43)), ..a("gdp", "GD-P", "gdp", Exit::TimerSlots { slots: 100 }, None, PLAIN, 12, 1, 100_000_000,
            Caps { max_fills: 100, max_positions: 2, fee_budget: 50_000_000, loss_cap: 150_000_000, ..none }, Some("gd_grad")) },
    ];
    let un = |kind, name, why| PaperArm { kind, name, group: kind, sell_group: None, exit: Exit::Unsupported, tpsl: None, asserts: &[], k: 0, dl: 0, size: 0, caps: Caps::default(), support: Support::Unsupported(why), log_window: None };
    v.push(un("lr1", "LR1", "reactive arm (sends after the trigger): LM-v2 has no reactive landing set (our landing after a trigger we react to was never measured)"));
    // dip70a: GD's pool is priced now (GD-P above); GD-R (the live-capable arm) is REACTIVE: it sends after his pool sell
    v.push(un("gd", "GD-R", "reactive arm (GD-R sends after his pool sell): LM-v2 has no reactive landing set (our landing behind a trigger we react to was never measured); GD-P (pre-sent) has the paper"));
    v
}

/// the description of a record kind (a kind without one: the default = a new arm on T2's path, its own group, borrowed landing)
pub fn arm_of(kind: &str) -> PaperArm {
    if let Some(a) = table().into_iter().find(|a| a.kind == kind) { return a; }
    let k: &'static str = Box::leak(kind.to_string().into_boxed_str());
    PaperArm { kind: k, name: k, group: k, sell_group: None, exit: Exit::TimerMs { ms: T2_EXIT_MS }, tpsl: Some(T2_TPSL), asserts: PLAIN, k: 12, dl: 1, size: 0, caps: Caps::default(),
        support: Support::Full, log_window: None }
}

// ------------------------------------------------------------------------------------------------ the replayed book (try validity)
/// a wallet's token balance on one mint at a position, from the trades (buys add, sells take out): relative to a base position
pub fn bal_delta(d: &MintTape, user: u32, from_pos: i64, to_pos: i64) -> i128 {
    let (a, b) = (d.lb(from_pos), d.lb(to_pos));
    let mut x = 0i128;
    for k in a..b.max(a) { if d.user[k] == user { x += if d.buy[k] { d.tok[k] as i128 } else { -(d.tok[k] as i128) }; } }
    x
}
/// the guard asserts of one try: the data they read (from the try's / window's records) and the check at a landing position
#[derive(Clone, Debug, Default)]
pub struct TryGuard {
    /// CYBER guard holder floors: (trader index, floor tokens), at most max_viol under
    pub floors: Vec<(u32, u64)>, pub max_viol: usize,
    /// PD7 / HM1 / SPLIT holder check: (holder trader index, its balance at the arm, the ceiling; closed = even try: balance 0)
    pub holder: Option<(u32, u64, u64, bool)>, pub holder_from: i64,
    /// WF1: the watched wallets (trader indices), T tokens, B lamports (curve floor), counted from the armed slot's start
    pub watched: Vec<u32>, pub wf1_t: u64, pub wf1_b: u64, pub wf1_from: i64,
    /// our wallet's trader index (own balance: a try lands while we hold = fails)
    pub own: Option<u32>,
    /// dip71 LEADCOPY: the leaders (trader indices) and the floor (raw tokens): valid while one of them holds >= it (all its trades on the feed)
    pub leaders: Vec<u32>, pub lead_t: u64, pub lead_set: bool,
}
impl TryGuard {
    pub fn is_empty(&self) -> bool { self.floors.is_empty() && self.holder.is_none() && self.watched.is_empty() && self.own.is_none() && !self.lead_set }
    /// the try (signed at `sign_pos`) valid at landing position `p`
    pub fn valid(&self, d: &MintTape, sign_pos: i64, p: i64) -> bool {
        if !self.floors.is_empty() {
            // a holder under its floor at the landing: its balance at signing (at least its floor: the floor was set below it) minus what it
            // sold since
            let viol = self.floors.iter().filter(|(u, floor)| (*floor as i128) + bal_delta(d, *u, sign_pos, p).min(0) < *floor as i128 && bal_delta(d, *u, sign_pos, p) < 0).count();
            if viol > self.max_viol { return false; }
        }
        if let Some((u, bal0, ceiling, closed)) = self.holder {
            let bal = bal0 as i128 + bal_delta(d, u, self.holder_from, p);
            if closed { if bal > 0 { return false; } } else if bal > ceiling as i128 { return false; }
        }
        if !self.watched.is_empty() {
            let held = self.watched.iter().any(|u| bal_delta(d, *u, self.wf1_from, p) >= self.wf1_t as i128);
            if !held { return false; }
            let k = d.k_before(p);
            if k >= 0 && d.vs[k as usize] < self.wf1_b { return false; }
        }
        if let Some(o) = self.own { if bal_delta(d, o, i64::MIN / 2, p) > 0 { return false; } }
        // dip71: no leader holds the floor at the landing (none of them on the feed: the guard fails as on chain, a never-created account = 0)
        if self.lead_set && !self.leaders.iter().any(|u| bal_delta(d, *u, i64::MIN / 2, p) >= self.lead_t.max(1) as i128) { return false; }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_arm_has_one_description() {
        let t = table();
        let mut kinds: Vec<&str> = t.iter().map(|a| a.kind).collect();
        kinds.sort();
        let n = kinds.len();
        kinds.dedup();
        assert_eq!(n, kinds.len(), "one description per kind");
        for k in ["t2", "rearm", "sch", "mc1", "mc3", "pf1", "pf2", "mh1", "hm1", "devx", "split", "bt1", "bt2", "predl7", "pd7v4", "pd7v6", "wf1", "gdp", "lc", "bn1", "sr1", "rec1", "both", "pp1"] {
            assert_eq!(arm_of(k).support, Support::Full, "{k}");
        }
        assert!(matches!(arm_of("lr1").support, Support::Unsupported(_)));
        assert!(matches!(arm_of("gd").support, Support::Unsupported(_)));
        // a new arm: its own group, T2's exit, borrowed landing
        let x = arm_of("zz9");
        assert_eq!((x.group, x.exit.clone(), x.support), ("zz9", Exit::TimerMs { ms: 125 }, Support::Full));
        assert_eq!(Exit::TimerSlots { slots: 23 }.sell_shift(), 22);
    }
    #[test]
    fn guard_asserts_on_the_book() {
        let mut d = MintTape::default();
        // holder 7 sells 60 of its tokens at (100, 50); wallet 9 buys 1000 at (100, 80)
        d.push(100, 10, 0, true, 1, 1, 30_000_000_000, 1_000_000, false, 3, 0, 0);
        d.push(100, 50, 0, false, 1, 60, 30_000_000_000, 1_000_000, false, 7, 0, 0);
        d.push(100, 80, 0, true, 1, 1000, 31_000_000_000, 1_000_000, false, 9, 0, 0);
        d.finish();
        let p = |i| crate::paper::pos(100, i, 0);
        let g = TryGuard { holder: Some((7, 100, 50, false)), holder_from: p(0), ..Default::default() };
        assert!(!g.valid(&d, p(5), p(40)), "the holder still holds 100 > ceiling 50");
        assert!(g.valid(&d, p(5), p(60)), "after its sell: 40 <= 50");
        let w = TryGuard { watched: vec![9], wf1_t: 500, wf1_b: 30_500_000_000, wf1_from: p(0), ..Default::default() };
        assert!(!w.valid(&d, p(5), p(60)), "no watched wallet holds T yet");
        assert!(w.valid(&d, p(5), p(90)), "the watched wallet bought, the curve above B");
        let f = TryGuard { floors: vec![(7, 90)], max_viol: 0, ..Default::default() };
        assert!(f.valid(&d, p(5), p(40)) && !f.valid(&d, p(5), p(60)), "a floor holder sold after the signing");
        // dip71 LEADCOPY: valid only once a leader holds >= the floor (wallet 9 bought 1000 at (100, 80)); no leader on the feed = never
        let l = TryGuard { leaders: vec![9, 4], lead_t: 500, lead_set: true, ..Default::default() };
        assert!(!l.valid(&d, p(5), p(60)) && l.valid(&d, p(5), p(90)), "the leader's buy opens the guard");
        let l2 = TryGuard { leaders: vec![9], lead_t: 2000, lead_set: true, ..Default::default() };
        assert!(!l2.valid(&d, p(5), p(90)), "below the floor");
        let l3 = TryGuard { leaders: vec![], lead_t: 1, lead_set: true, ..Default::default() };
        assert!(!l3.valid(&d, p(5), p(90)) && !l3.is_empty(), "no leader known: fails");
        assert_eq!(arm_of("lc").exit.sell_shift(), 24);
    }
}
