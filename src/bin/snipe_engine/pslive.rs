// =====================================================================================================================
// PRE-SEND LIVE (--presend-live; owner GO 10-25 ~07:05 PKT "ok lets do the real test"; ops/strategies/presend/LIVE.md).
// A small, capped LIVE probe of the study's pre-sent conditional buy (trigger T2 "whale buy"). Its job is to MEASURE where
// cheap pre-sent attempts land relative to the dump (ms after the crossing trade, block position, ahead of / behind the
// "instant" bots), the real fill rate, costs per fill and P&L, next to the shadow's rows a / b / c (--presend-shadow, needed).
//   * ARMING: the shadow's T2 rules (arbx::presend_live::Detector), decided on the live feed as trades arrive (the shadow works
//     2 slots late, sorted); every trigger is matched with the shadow's presend_arm (presend_live_parity records). The window:
//     from trigger + --presend-live-ms (50) to the trigger's block-clock slot + --presend-window-slots (10), or 30 ms after the
//     whale's first sell, or a fill. Create-slot triggers (the create's signer in its own create tx) are skipped unless
//     --presend-live-create-slot on. One window per token; none while we hold the token, nor until our sell + 300 ms.
//   * ATTEMPTS (a sender THREAD: never the event loop): k per slot, evenly spaced; each a separately signed tx on a recent cached
//     blockhash: CU limit + price, the Lighthouse slot deadline (min(slot + N, the window's last slot)), a NON-idempotent
//     Token-2022 ATA create (double-fill guard), the WSOL ATA (idempotent), the pump buy (spend = size, min tokens out at the
//     latest price x (1 - drop)), one tip to that attempt's path (reverted with a failed attempt). Paths per leader client
//     (--presend-live-routes), separate [[send]] entries from every reactive / sell path (refused otherwise), a global and a
//     per-path rate cap; LOWEST priority: paused while a reactive position is open (--presend-live-one-position on).
//   * FILLS: our buy TradeEvent with an attempt's signature (executed feed) opens a position; the window stops; the reactive bot
//     skips the token while it is held (and while attempts are armed / in flight on it). Exit the shadow's way: sell when the
//     feed reaches entry slot + --presend-exit-slots (2), or at once on a +--presend-tp / -(--presend-sl) value; the engine's
//     sell loop (sell_until_zero). An unexpected fill (any attempt's signature) is tracked and exited the same way; a window
//     whose attempts were not all seen is checked on the token account (RPC) and a held balance is sold.
//   * CAPS (refused without): --presend-live-max-fills N, --presend-live-fee-budget-sol X (fees of failed attempts); the run's
//     kill switch sees every lamport (balance based) and stops the stream with the reactive bot.
//   * RECORDS (--dip-log): presend_live_arm / _skip / _disarm / _parity, presend_attempt (each send), presend_attempt_land (each
//     attempt's result: ok / 6042 / deadline / ata_exists / other / unseen, fee, slot, block index, ms after the crossing trade
//     and the dump on the feed clock, the block-position clock and PoH, the trades between the dump and our tx, the instant
//     bots), presend_live_fill / _exit / _sell_land / _close / _realized / _tape; totals in the 60 s status line and run_end.
//   * dip19 (10-26 PKT; FRA run 22 w51, MEASURED: fill A in slot 461415576, a same-slot stop-loss sold it AND CLOSED the token
//     account, attempt B of the next slot then passed its NON-idempotent ATA create and bought 11.8T tokens again; B was merged into
//     the position whose sell was already done, the Sold message closed it, B's tokens were never sold; realized counted A's buy
//     only (-0.084 SOL vs about -0.48 real); a FILLED window was never re-checked):
//       1. every pre-send sell KEEPS the token account open (SellOpts::keep_ata: sells the whole balance, no close): it is the
//          attempts' double-fill guard. It is closed later (rent back) only after a CONFIRMED 0 read, once no attempt of the mint
//          can land (its quiet slot = the last deadline, incl. an attempt built as its window was disarmed, + 2 slots), with no
//          window armed and no position open on it; a balance there instead = an ORPHAN (2). While it is open no window arms on
//          the mint ("blocked_ata_open": every attempt would fail at its ATA create);
//       2. a fill on a position whose exit has started is never merged into the sell under way: it is that position's next sell
//          ROUND (its own sell once the round under way finishes; a buy that landed at or before that round's confirmed-0 read
//          was sold with it). EVERY window (filled or not) gets a confirmed balance read once it settles: tokens with no
//          position open = ORPHAN (log + record + Telegram critical, a recovery position sold at once); an unreadable balance
//          is retried, never read as 0;
//       3. a position's realized P&L counts every buy (each buy tx's payer delta: spend, fees, tips, rent) and every sell of
//          every round; the curve P&L the same way (all buys' SOL in, all sells' SOL out); the records list every buy signature;
//       4. the run's end (end_drain): every mint pre-send filled / found holding / left open / never read definitely gets a
//          CONFIRMED read: a balance is sold (the drain), an empty account closed, anything left HELD-AT-EXIT (Telegram,
//          --sell-held command), as the reactive bot's EXIT CHECK.
//     The chain work (sells, reads, closes, realized lookups, Telegram) goes through Cmd: spawned at once in a run; queued in the
//     tests, which play the chain's answers back (dip19_tests.rs). Nothing changes without --presend-live.
//   * dip20 QUIET (owner 10-27 ~13:30 PKT "implement QUIET in engine"; research ops/strategies/presend/filter/REPORT.md, pure parts in
//     src/presend_quiet.rs). Every part is OFF unless its flag is given; with none of them nothing of it runs (`qt` None):
//       --presend-live-quiet-stop N:M (owner 6:2): per trigger, the trades by any wallet but the whale's and ours after it ("others",
//         the feed's order); once the slot clock (the attempts' own: max(feed, TPU)) reaches trigger slot + N with others < M, the
//         armed window is disarmed "quiet" (no more attempts). Counted in the trade-ingest path, decided in tick(): never between an
//         attempt's decision and its send (the sender thread is not touched)
//       --presend-live-quiet-skip on: a trigger that would arm is skipped "quiet" when all four signals hold (since_last >= 1, no
//         cohort wallet (--dip-cohort) holding it, < 2 follower bots (--presend-live-fbots FILE) ever on it, the whale's dumps of the
//         last --presend-live-quiet-hist-h hours (24) drew < --presend-live-quiet-fol (2.24) buyers, or none); the whale DumpBook is
//         fed every trade (O(1)); the arm rule waits --presend-live-quiet-warmup-min (60) after the start (the book starts empty),
//         less what --presend-live-quiet-preload DIR|current_run brought in (the 24/7 raw recording, read in a background thread)
//       records: presend_live_arm / _skip / _disarm get "quiet" (the signals) and quiet_skip / quiet_stop; the shadow's presend_arm
//         and presend_disarm get what QUIET would have decided ("quiet"); the status line and run_end get the counters
//   * dip23 QUIET v2 (owner OK 10-28 23:35 PKT; ops/strategies/presend/filter/QUIET2.md §5.2, pure part pq::V2Ring): LOG-ONLY.
//       --presend-live-quiet-v2-log: every pre-send live ARM and SKIP record (and the shadow's presend_arm when QUIET is on) gets
//         "v2": {n_tr_60s, at_120s_high, maxdd_120s, skip, n_120s, ring_s} = the study's candidate rule at the trigger (trades of the
//         token in the last 60 s, the trigger's pre-trade price within 0.1% of the 120 s high, the drawdown from that high; skip =
//         n_tr_60s <= 6 AND at the high), computed from a per-token 120 s ring of (feed arrival time, post-trade price) fed AFTER each
//         trade's trigger decision (causal: only trades strictly before the trigger). NEVER acted on: no arm, skip, attempt or exit
//         changes; the status line and run_end count the arms / skips with v2.skip true / false. Without the flag: no ring, no field
//         (dip22's records byte for byte).
//   * dip24 LIMITS (owner 10-29 02:10 PKT "remove any hard limits on fills, run time etc. - we can afford week-long runs"):
//       --presend-live-max-fills is optional: absent or 0 = unlimited (a given N still stops the stream at N fills, as before);
//       --presend-live-fee-budget-sol X is optional (default 1.0) and is now a ROLLING 24 h budget of failed-attempt fees: when the fees of
//         the last 24 h (feed clock) reach X the sender PAUSES (no new attempts; windows still arm and are recorded; a loud line and a
//         presend_live_fee_pause record), and resumes when the rolling sum falls back under X (presend_live_fee_resume). It never stops
//         the run (dip23 stopped the stream for good at X). Range (0, 100] SOL.
//   * dip26 LIVE RE-ARM (owner 10-29 19:35 PKT "add re-arm in the engine"; psrearm.rs has the rule): --presend-live-rearm on arms a
//       window on a followed token <= 141 slots old after a single >= 6% sell, when another wallet still holds >= 6% at the end of slot
//       dump + 2 (the observatory's rule R0, src/obs/rearm.rs); the T2 machinery does the rest (sender, caps, fee budget, one position,
//       exits, the dip19 account guard). --presend-live-rearm-size-sol X (default: the pre-send size; <= --max-sol),
//       --presend-live-rearm-gap-slots G (20), --presend-live-rearm-quiet-stop N:M (6:2), --presend-live-rearm-r5-skip on|off (off; needs
//       --presend-live-quiet-skip on). Off: nothing of it runs and every record is dip25's (golden test, dip26_tests.rs).
// =====================================================================================================================
use super::*;
use arbx::presend_live as pl;
use arbx::presend_quiet as pq;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;
use std::sync::atomic::AtomicU64;
use std::sync::Mutex;

/// every --presend-live-* flag (a stray one without --presend-live is refused)
const FLAGS: [&str; 40] = ["--presend-live-dry", "--presend-live-size-sol", "--presend-live-k", "--presend-live-drop", "--presend-live-deadline-slots",
    "--presend-live-cu-limit", "--presend-live-cu-price-micro", "--presend-live-tip-lamports", "--presend-live-routes", "--presend-live-max-per-sec",
    "--presend-live-path-max-per-sec", "--presend-live-max-fills", "--presend-live-fee-budget-sol", "--presend-live-create-slot", "--presend-live-one-position",
    "--presend-live-exit-ms", "--presend-live-quiet-v2-log", "--presend-live-min-age-slots", "--presend-live-lone-whale-slots", "--presend-live-ann",
    "--presend-live-deep-drop", "--presend-live-holds-state", "--presend-live-breaker", "--presend-live-cr-unfollowed", "--presend-live-cr-loss",
    "--presend-live-creator-state", "--presend-live-f3-log", "--presend-live-tag-wallets", "--presend-live-quiet3a", "--presend-live-exact-exit",
    "--presend-live-cr-earn-log", "--presend-live-seen-log", "--presend-live-eqgrp-log", "--presend-live-q4-log", "--presend-live-fam-log",
    "--presend-live-fam-thr", "--presend-live-fam-rpc", "--presend-live-cr-log", "--presend-live-blocklist", "--presend-live-blocklist-pct"];

/// dip20 QUIET: its flags (each needs --presend-live; the history / threshold / warm-up / fbots / preload ones need
/// --presend-live-quiet-skip on)
const QFLAGS: [&str; 10] = ["--presend-live-quiet-stop", "--presend-live-quiet-skip", "--presend-live-quiet-hist-h", "--presend-live-quiet-fol",
    "--presend-live-quiet-warmup-min", "--presend-live-fbots", "--presend-live-quiet-preload", "--presend-live-quiet-state", "--presend-live-quiet-state-max-gap-min",
    "--presend-live-quiet-book"];

/// dip36 FP-NOBOT (log-only): its flags (each needs --presend-live; the paths need --presend-fpnb-log on)
const FPFLAGS: [&str; 9] = ["--presend-fpnb-log", "--presend-fpnb-bots", "--presend-fpnb-preload", "--presend-skip2-log", "--presend-skip2-seed", "--presend-fpnb-live",
    "--presend-fpnb-control", "--presend-fpnb-stale-hold", "--presend-skip2-live"];

/// dip37 WHALE / DUMPER LOSS LEDGER: its flags (each needs --presend-live; the mode and the state need --presend-live-wh-loss; pswh.rs)
const WHFLAGS: [&str; 6] = ["--presend-live-wh-loss", "--presend-live-wh-loss-mode", "--presend-live-whale-state", "--presend-live-wh-learn", "--presend-live-wh-split",
    "--presend-live-wh-kinds"];

/// dip37 HOLDER LEDGER + the ledgers' control file: its flags (each needs --presend-live; pshl.rs)
const HLFLAGS: [&str; 4] = ["--presend-live-holder-loss", "--presend-live-holder-state", "--presend-live-holder-learn", "--presend-live-ledger-control"];

/// dip37 HYBRID-2 inputs: its flags (each needs --presend-live; psh2.rs)
const H2FLAGS: [&str; 2] = ["--presend-live-m2seen-log", "--presend-live-m2seen-gate"];

/// dip37 FEE A/B: its flags (each needs --presend-live; the parameters after the first need --presend-live-fee-ab on; psfeeab.rs)
/// dip37c: the per-send blocklist's flag (needs --presend-live-blocklist)
/// dip114: these (ps116_more::FLAG, ps119_sl3live::FLAG; dip115: ps122_mk2plive::FLAG) are written out: check_flags reads every "--flag" literal of this file's source; with the names of the constants here a real start was refused
/// dip118: ps126_crewlive::FLAG likewise
const BLSFLAGS: [&str; 6] = ["--presend-live-blocklist-send", "--presend-live-extra-lanes", "--presend-live-seller3", "--presend-live-markhor2-pools", "--presend-live-markhor2-curve", "--presend-live-crew"];
/// dip122: CV's start option (needs --presend-live; ps129_cvlive.rs)
const CVLFLAGS: [&str; 1] = ["--presend-live-cv"];

const FABFLAGS: [&str; 6] = ["--presend-live-fee-ab", "--presend-live-ab-cu-price-micro", "--presend-live-ab-cu-limit", "--presend-live-ab-tip-lamports",
    "--presend-live-ab-clients", "--presend-live-ab-split"];

/// dip26 RE-ARM: its flags (each needs --presend-live; the parameters after the first need --presend-live-rearm on)
/// dip38 ANTI-BAIT: the blocklist's launcher match (LIVE, needs --presend-live-blocklist) and the log-only insider / family / shape flags
/// (each needs --presend-live; the resolver's / ledgers' parameters need their log on; pslog38.rs, psfund.rs)
const D38FLAGS: [&str; 8] = ["--presend-live-blocklist-launcher", "--presend-live-insider-log", "--presend-live-fund-rpc", "--presend-live-fund-rps", "--presend-live-fund-state",
    "--presend-live-family-state", "--presend-live-shape-log", "--presend-live-shape-state"];

/// dip38 PSM12-S1: its flags (each needs --presend-live; the live gate and the parts need --presend-live-s1-log on; pss1.rs)
const S1FLAGS: [&str; 3] = ["--presend-live-s1-log", "--presend-live-s1", "--presend-live-s1-parts"];

/// dip39 BOT DEPTH: its flags (each needs --presend-live; the list and the mode need --presend-live-botdepth; psbd.rs)
const BDFLAGS: [&str; 6] = ["--presend-live-botdepth", "--presend-live-botdepth-list", "--presend-live-botdepth-mode", "--presend-live-botdepth-source",
    "--presend-live-botdepth-organic", "--presend-live-botdepth-state"];

/// dip41 DUMPER LEDGER + WIDE-DUMPER tier: its flags (each needs --presend-live; the others need --presend-live-dumper-ledger on; psdl.rs)
const DLFLAGS: [&str; 8] = ["--presend-live-dumper-ledger", "--presend-live-dumper-state", "--presend-live-wide-dumper", "--presend-live-wide-dumper-mode",
    "--presend-live-wide-size-sol", "--presend-live-qf2", "--presend-live-qf2-filters", "--presend-live-qf2-mode"];

/// dip42 FAM2 (the 2NUM family's presence on our windows; LOG ONLY): its flags (each needs --presend-live; the wallets / slots need
/// --presend-live-fam2 on; psfam2.rs)
const F2FLAGS: [&str; 3] = ["--presend-live-fam2", "--presend-live-fam2-wallets", "--presend-live-fam2-slots"];

/// dip43 C2 snipe-guard flags (ps43_guard.rs; named here so the start-up flag check knows them)
const G43FLAGS: [&str; 8] = ["--presend-live-guard", "--presend-live-guard-program", "--presend-live-guard-holders", "--presend-live-guard-ab",
    "--presend-live-guard-allowlist", "--presend-live-guard-max-age-ms", "--presend-live-guard-curve-deep", "--presend-live-guard-floor-kinds"];

/// dip42 Q1 (the quiet-token fresh-wallet big-buy shadow; LOG ONLY): its flags (each needs --presend-live: the probe's feed hook; the
/// others need --q1-log on; psq1.rs)
const Q1FLAGS: [&str; 11] = ["--q1-log", "--q1-bots", "--q1-fresh-state", "--q1-min-sol", "--q1-age-slots", "--q1-bot-slots", "--q1-dip-slots", "--q1-fresh-max",
    "--q1-gap-slots", "--q1-size-sol", "--q1-fresh-hours"];

/// dip43 Builder A (ps43.rs, ps43_stall.rs): its flags (each needs --presend-live; all off / log by default)
const A43FLAGS: [&str; 17] = ["--presend-live-dump-exit", "--presend-live-tbal-src", "--presend-live-stall-mode", "--presend-live-stall", "--presend-live-deadman", "--presend-live-deadman-ms", "--presend-live-tbal",
    "--presend-live-cascade", "--presend-live-fanout", "--presend-live-fanout-mode", "--presend-live-mint-ledger", "--presend-live-mint-ledger-mode",
    "--presend-live-shadow-exit", "--presend-live-acct", "--presend-live-botdepth-allow-log", "--presend-live-shadows43", "--presend-live-fpnb-strict"];
/// dip43 BUILDER B (send path + exits; ps43_b.rs): its flags (each needs --presend-live; every one OFF by default = dip42)
/// dip45 FLEET SIGNAL shadow (LOG ONLY; ps45_fleet.rs): its flags (each needs --presend-live; the signature file needs --presend-live-fleet-log on)
const F45FLAGS: [&str; 2] = ["--presend-live-fleet-log", "--presend-live-fleet-sig"];

const B43FLAGS: [&str; 12] = ["--presend-live-reroute", "--presend-live-single-token", "--presend-live-skip-clients", "--presend-live-fee-tier", "--presend-live-start-ms",
    "--presend-live-exit-lots", "--presend-live-exit-lots-ab", "--presend-live-exit-lots-kinds", "--presend-live-lot2-cu-price-micro", "--presend-live-timer-sell-cu-price-micro",
    "--presend-live-timer-sell-ab", "--presend-live-exit-ab"];

const RFLAGS: [&str; 5] = ["--presend-live-rearm", "--presend-live-rearm-size-sol", "--presend-live-rearm-gap-slots", "--presend-live-rearm-quiet-stop",
    "--presend-live-rearm-r5-skip"];

// dip26 LIVE RE-ARM: the rule's state machine (off without --presend-live-rearm on)
#[path = "psrearm.rs"]
mod psrearm;

// dip34 LOG-ONLY annotations (seen whale, equal-size groups, QUIET4 fields; each off unless its flag is given)
#[path = "pslog34.rs"]
mod pslog34;
use pslog34::L34;

// dip35 LOG-ONLY "fam" (the bundle family's holding from a background holders read at every arm; off unless its flag is given)
#[path = "pslog35.rs"]
mod pslog35;
use pslog35::{FamReq, FamRes, L35};

// dip36 LIVE wallet blocklist (arm-time skips; off unless --presend-live-blocklist PATH)
#[path = "psblock.rs"]
mod psblock;

// dip36 LOG-ONLY FP-NOBOT (the frozen no-follower-bot filter scored at every arm / send slot / fill on its own thread; off unless its flag)
#[path = "pslog36.rs"]
mod pslog36;

// dip37 FEE A/B (a per-window priority-fee A/B on the attempts; off unless --presend-live-fee-ab on)
#[path = "psfeeab.rs"]
pub mod psfeeab;

// dip37 LIVE whale / dumper loss ledger (arm-time skips; off unless --presend-live-wh-loss N:SOL)
#[path = "pswh.rs"]
pub mod pswh;

// dip37 HYBRID-2 inputs: nd / m2max per arm (log only) and the m2_unseen gate (off unless its flags)
#[path = "psh2.rs"]
pub mod psh2;

// dip37 LIVE holder ledger and the ledgers' hot control file (off unless their flags)
#[path = "pshl.rs"]
pub mod pshl;

// dip38 the funding resolver (a background task; off unless --presend-live-insider-log on)
#[path = "psfund.rs"]
pub mod psfund;

// dip38 ANTI-BAIT LOG: launcher record, INSIDER / FAMILY / FAMILY LEDGER, SHAPE LEDGER (log-only; off unless their flags)
#[path = "pslog38.rs"]
pub mod pslog38;

// dip38 PSM12-S1 arm filter: LOG ONLY (--presend-live-s1-log on); its live gate built, off unless --presend-live-s1 / the control file's "s1"
#[path = "pss1.rs"]
pub mod pss1;

// dip39 BOT DEPTH pre-send gate (withholds an attempt with < MIN listed bot wallets trading the mint in the last SLOTS slots; off unless
// --presend-live-botdepth MIN:SLOTS; log mode by default)
#[path = "psbd.rs"]
pub mod psbd;

// dip41 WHALE FAST-DUMP LEDGER + WIDE-DUMPER arming tier (3..6% whales that dump fast; off unless --presend-live-dumper-ledger on; the tier
// in log mode by default: nothing sent)
#[path = "psdl.rs"]
pub mod psdl;

// dip42 FAM2: the 2NUM family's presence on the pre-send windows' records (LOG ONLY; off unless --presend-live-fam2 on)
#[path = "psfam2.rs"]
pub mod psfam2;

// dip43 C2 the on-chain guard program snipe-guard on the pre-send tries (DEFAULT OFF = dip42's Lighthouse deadline byte for byte)
#[path = "ps43_guard.rs"]
pub mod ps43_guard;

// dip42 Q1: the quiet-token fresh-wallet big-buy reactive trigger as a shadow log (LOG ONLY, its own thread; off unless --q1-log on)
#[path = "psq1.rs"]
pub mod psq1;

// dip45 FLEET SIGNAL shadow: fleet-shape tries on the pre-exec feeds, flags on our arms / fills (LOG ONLY, its own thread; off unless --presend-live-fleet-log on)
#[path = "ps45_fleet.rs"]
pub mod ps45_fleet;

// dip43 Builder A: the feed-stall watchdog / dead-man (ps43_stall.rs) and the safety / control / shadow items (ps43.rs); off / log by default
#[path = "ps43_stall.rs"]
pub mod ps43_stall;
#[path = "ps43.rs"]
pub mod ps43;
// dip43 A12: the react-watch recorder (LOG ONLY; off unless --react-watch FILE)
#[path = "ps43_react.rs"]
pub mod ps43_react;
// dip43 BUILDER B: cap / re-route / single token / skip clients (B1), fee tier (B2), two-lot exit (B3), cheap timer sells (B4), window
// start (B5); every item OFF by default (= dip42)
#[path = "ps43_b.rs"]
pub mod ps43_b;
// dip46: PROBE TRIES for windows a live filter blocks + FILTER A/B by parity (both OFF by default = dip43g)
#[path = "psprobe46.rs"]
pub mod psprobe46;
/// dip46's flags (psprobe46.rs; named here so the start-up flag check knows them)
const D46FLAGS: [&str; 5] = ["--presend-live-probe", "--presend-live-probe-max-per-sec", "--presend-live-probe-kinds", "--presend-live-probe-max-windows",
    "--presend-live-filter-ab"];
// dip47: GRPSIGN, the group-holder-risk metric at SIGNING (LOG ONLY; off by default = dip46)
#[path = "psgrp47.rs"]
pub mod psgrp47;
const D47FLAGS: [&str; 8] = ["--presend-live-grpsign-log", "--presend-rearm-max-per-mint", "--presend-live-pause-window", "--presend-live-rearm-fleet",
    "--presend-live-rearm-fleet-mode", "--presend-live-funder-log", "--presend-live-funder-rpc", "--presend-live-funder-rps"];
const D48FLAGS: [&str; 3] = ["--presend-live-flow-log", "--presend-live-fresh-skip", "--presend-live-fresh-skip-mode"];
// dip47: hot control keys (sizes, thresholds, exits, floors, grp_t2) + the versioned FILTER STATE stamped on decision records
#[path = "psctl47.rs"]
pub mod psctl47;
// dip47: the RE-ARM FLEET rule (per-send gate on re-arm windows; log by default) and the FUNDER-CLUSTER log (log only)
#[path = "psrfleet47.rs"]
pub mod psrfleet47;
#[path = "psfunder47.rs"]
pub mod psfunder47;
// dip48: the FOLLOWER-FLOW log (log only; off by default = dip47)
#[path = "psflow48.rs"]
pub mod psflow48;
// dip49: the T2 RIVAL GATE (per try; log / live) and the re-arm fresh-holders f1 definition
#[path = "psrival49.rs"]
pub mod psrival49;

// dip51 DENSE FRONT (more tries per slot in a window's first slots; off unless --presend-live-front SLOTS:K)
#[path = "ps51.rs"]
pub mod ps51;
/// dip51 flags (here, not in ps51.rs: check_flags reads every "--flag" literal of this file's source; r94 start refused them)
pub const D51FLAGS: [&str; 2] = ["--presend-live-front", "--presend-live-front-kinds"];
// dip52 PRE-DL7: the frozen holder-dump arm rule as a third arm kind "predl7" (off unless --presend-live-predl7 on; the control key
// "predl7": off | log | live, log at the start)
#[path = "ps52_predl7.rs"]
pub mod ps52_predl7;
/// dip52 flags (here, not in ps52_predl7.rs: check_flags reads every "--flag" literal of this file's source)
pub const D52FLAGS: [&str; 7] = ["--presend-live-predl7", "--presend-live-predl7-size-sol", "--presend-live-predl7-state", "--presend-live-predl7-preload", "--presend-live-predl7-k",
    "--presend-live-predl7-unguarded", "--presend-live-predl7-exit-slots"];      // dip54: -exit-slots N (a live PD7 position's slot timer, 1..40; hot key "predl7_exit_slots")
// dip53 MH1: the Mayhem pre-send rule as a LOG-ONLY arm kind "mh1" on its own thread (off unless --presend-live-mh1 on)
// dip58 PD7 GROUP RISK gate: the dip30 group-risk test BEFORE a PD7 buy (at the arm and every armed slot; off unless
// --presend-live-pd7-grp log | live; hot key "pd7_grp")
#[path = "ps58_pd7grp.rs"]
pub mod ps58_pd7grp;
/// dip58 flags (here: check_flags reads every "--flag" literal of this file's source)
pub const D58FLAGS: [&str; 5] = ["--presend-live-pd7-grp", "--presend-live-pd7-grp-min-pct", "--presend-live-pd7-grp-risk", "--presend-live-pd7-grp-hz3", "--presend-live-pd7-grp-sum-pct"];
#[path = "ps53_mh1.rs"]
pub mod ps53_mh1;
/// dip53 flags (here: check_flags reads every "--flag" literal of this file's source)
pub const D53FLAGS: [&str; 2] = ["--presend-live-mh1", "--presend-live-mh1-preload"];
// dip56 WF1 (wallet follow): a LOG-ONLY arm kind "wf1" on its own thread (off unless --presend-live-wf1 on; no live path in this build)
#[path = "ps56_wf1.rs"]
pub mod ps56_wf1;
/// dip56 flags (here: check_flags reads every "--flag" literal of this file's source)
pub const D56FLAGS: [&str; 2] = ["--presend-live-wf1", "--presend-live-wf1-preload"];
// dip62 WF1 LIVE: the wallet-follow rule with a real trade path behind an interlock (off unless --presend-live-wf1-live-allow on: dip61)
#[path = "ps62_wf1.rs"]
pub mod ps62_wf1;
pub const D62FLAGS: [&str; 24] = ["--presend-live-wf1-live-allow", "--presend-live-wf1-guard-program", "--presend-live-wf1-size-sol", "--presend-live-wf1-k", "--presend-live-wf1-exit-slots", "--presend-live-wf1-max-windows",
    "--presend-live-wf1-max-positions", "--presend-live-wf1-max-per-sec", "--presend-live-wf1-max-fills", "--presend-live-wf1-fee-budget-sol", "--presend-live-wf1-loss-cap-sol", "--presend-live-wf1-minutes", "--presend-live-wf1-max-tries",
    "--presend-live-wf1-deadline-slots", "--presend-live-wf1-format", "--presend-live-wf1-cu-limit", "--presend-live-wf1-cu-price-micro", "--presend-live-wf1-tip-lamports", "--presend-live-wf1-lanes",
    "--presend-live-wf1-sell-cu-price-micro", "--presend-live-wf1-lane-probe", "--presend-live-wf1-lane-probe-confirm", "--presend-live-wf1-active-try", "--presend-live-wf1-loaded-data-limit"];
// dip57 BT1 / BT2 (busy-token dip pre-send): arm kinds "bt1" / "bt2", log on their own thread; a live path behind
// --presend-live-bt-live-allow on (off unless --presend-live-bt1 on / --presend-live-bt2 on)
#[path = "ps57_bt.rs"]
pub mod ps57_bt;
// dip59: the BT entry limit per kind (curve fraction of the close, 0.85..0.99; default 0.96 = dip58). Need --presend-live-bt1 / -bt2 on
// dip59 exit (per kind): timer (today's, default) | quiet; the quiet rule's slots / minimum hold / cap
pub const D59FLAGS: [&str; 10] = ["--presend-live-bt1-limit", "--presend-live-bt2-limit", "--presend-live-bt1-exit", "--presend-live-bt2-exit", "--presend-live-bt1-quiet-slots", "--presend-live-bt2-quiet-slots",
    "--presend-live-bt1-min-hold", "--presend-live-bt2-min-hold", "--presend-live-bt1-exit-cap", "--presend-live-bt2-exit-cap"];
// dip60: the BT holder skip per kind (% of the supply, slots; 0 = off = dip59). Need --presend-live-bt1 / -bt2 on
pub const D60FLAGS: [&str; 12] = ["--presend-live-bt1-max-holder-pct", "--presend-live-bt1-max-bundle-pct", "--presend-live-bt1-min-age-slots", "--presend-live-bt2-max-holder-pct", "--presend-live-bt2-max-bundle-pct",
    "--presend-live-bt2-min-age-slots",
    // dip60 (btfilt2): the BT bot-depth gate (FP-NOBOT cohort bots in the window; needs --presend-fpnb-bots), its window, the BT creator ledger per kind (N:SOL), its state file
    "--presend-live-bt1-min-fpnb-bots", "--presend-live-bt2-min-fpnb-bots", "--presend-live-bt-fpnb-slots", "--presend-live-bt1-cr-loss", "--presend-live-bt2-cr-loss", "--presend-live-bt-creator-state"];
// dip61: BT try timing (gap / lead / deadline), per-kind tries (bt1_k / bt2_k / rearm_k), per-kind CU price (ps61.rs; all off by default = dip60)
#[path = "ps61.rs"]
pub mod ps61;
// dip62f: the re-arm positions' own exit (ps62f.rs; off by default = dip62e)
#[path = "ps62f.rs"]
pub mod ps62f;
// dip62g: the "lanes_off" hot key (ps62g.rs; absent = dip62f)
#[path = "ps62g.rs"]
pub mod ps62g;
// dip62h: the BT creator-exit annotation "bt_crexit" (ps62h.rs; log only; absent = dip62g)
#[path = "ps62h.rs"]
pub mod ps62h;
/// dip62h: its flag (the name lives here for the start-up flag check; ps57_bt.rs parses it): needs --presend-live-bt1 / -bt2 on
pub const D62HFLAGS: [&str; 1] = ["--presend-live-bt-crexit"];
// dip62i: the PD7 rival gate "pd7_rival" (ps62i.rs; log at the start, live by the hot key; absent = dip62h)
#[path = "ps62i.rs"]
pub mod ps62i;
// dip62l: the TOOLMARK filter "toolmark" (ps62l.rs; log at the start, live by the hot key; absent = dip62k)
#[path = "ps62l.rs"]
pub mod ps62l;
/// dip62l: its flag (ps62l.rs parses it)
/// (written out here: the start-up flag check reads the flag names from this file's text)
pub const D62LFLAGS: [&str; 1] = ["--presend-live-toolmark"];
// dip62k: the PD7 value-list arms "pd7v6" / "pd7v4" (ps62k.rs; off without --presend-live-pd7v-list = dip62j)
#[path = "ps62k.rs"]
pub mod ps62k;
/// dip62k: its flags (ps62k.rs parses them): need --presend-live-predl7 on
pub const D62KFLAGS: [&str; 2] = ["--presend-live-pd7v-list", "--presend-live-pd7v-size-sol"];
// dip62m: the kill switch's and profit lock's hot keys (ps62n.rs; no key = the start flags for the whole run)
#[path = "ps62n.rs"]
pub mod ps62n;
// dip62m: the SPLIT / DEVX arm kinds on the PD7 machinery (ps62m.rs; the rules: src/predl7m.rs; off without their list flags = dip62l)
#[path = "ps62m.rs"]
pub mod ps62m;
/// dip62m: its flags (ps62m.rs parses them; written out here: the start-up flag check reads the flag names from this file's text): need
/// --presend-live-predl7 on
pub const D62MFLAGS: [&str; 6] = ["--presend-live-split-list", "--presend-live-split-size-sol", "--presend-live-split-k", "--presend-live-devx-list", "--presend-live-devx-size-sol", "--presend-live-devx-k"];
// dip62n: the HM1 arm kind (the HOLDER MODEL) on the PD7 machinery (pshm1.rs; the rule: src/hm1.rs; off without its preload flag = dip62m)
#[path = "pshm1.rs"]
pub mod pshm1;
// dip62q: four hot-key switches on HM1 and DEVX (ps62q.rs; the DX1 scorer: src/dx1.rs; no key in the control file = dip62p)
#[path = "ps62q.rs"]
pub mod ps62q;
/// dip62n: its flags (pshm1.rs parses them; written out here: the start-up flag check reads the flag names from this file's text): need
/// --presend-live-predl7 on
pub const D62NFLAGS: [&str; 3] = ["--presend-live-hm1-preload", "--presend-live-hm1-size-sol", "--presend-live-hm1-k"];
// dip62j: the circuit breaker's percent threshold and its hot spec key "breaker_spec" (ps62j.rs; unused = dip62i)
#[path = "ps62j.rs"]
pub mod ps62j;
/// dip62i: its flags (ps62i.rs parses them): need --presend-live-predl7 on and --presend-live-rival-gate
pub const D62IFLAGS: [&str; 2] = ["--presend-live-pd7-rival", "--presend-live-pd7-rival-max"];
/// dip62f: its flags (the names live here for the start-up flag check; ps62f.rs parses them); both need --presend-live-rearm on
pub const D62FFLAGS: [&str; 2] = ["--presend-rearm-exit-slots", "--presend-rearm-exit-ms"];
/// dip61: its flags (the names live here for the start-up flag check; ps61.rs parses them): the three BT timing values and the two
/// per-kind k need --presend-live-bt1 / -bt2 on; the last two --presend-live-rearm on
pub const D61FLAGS: [&str; 7] = ["--presend-live-bt-gap-ms", "--presend-live-bt-lead-ms", "--presend-live-bt-deadline-slots", "--presend-live-bt1-k", "--presend-live-bt2-k", "--presend-rearm-k",
    "--presend-rearm-cu-price-micro"];
/// dip57: its flags (the names live here for the start-up flag check; ps57_bt.rs parses them)
pub const D57FLAGS: [&str; 20] = ["--presend-live-bt1", "--presend-live-bt2", "--presend-live-bt-preload", "--presend-live-bt-live-allow", "--presend-live-bt-size-sol", "--presend-live-bt-k", "--presend-live-bt-exit-slots",
    "--presend-live-bt-max-windows", "--presend-live-bt-max-positions", "--presend-live-bt-max-per-sec", "--presend-live-bt-max-fills", "--presend-live-bt-fee-budget-sol", "--presend-live-bt-loss-cap-sol", "--presend-live-bt-minutes",
    "--presend-live-bt-night", "--presend-live-bt-cu-limit", "--presend-live-bt-cu-price-micro", "--presend-live-bt-tip-lamports", "--presend-live-bt-lanes", "--presend-live-bt-sell-cu-price-micro"];
// dip55 SELL TIP A/B + sell landing stats (off unless --sell-tip-lamports N / --sell-land-stats on)
#[path = "ps55_sell.rs"]
pub mod ps55_sell;
/// dip73: the sell profile (lanes added to a pre-send position's sell; hot keys sell_profile / _ab / _cap_sol)
pub mod ps73_sell;
/// dip73 part 4: the RA skip shadow (log only; hot key rearm_skip_shadow)
pub mod ps73_rss;
/// dip75: "tbal_prune": a largest-accounts read clears from the true-balance book what it proves gone (hot key; off | log | on)
pub mod ps75_prune;
/// dip75: SIZE TIERS: "size_t2_tier" / "size_rearm_tier" (hot keys; a T2 / re-arm window whose arm passes the tier rule is armed larger)
pub mod ps75_tier;
/// dip75: E5F, the LOG-ONLY shadow arm that follows a rival's on-chain tries ("e5f": off | log; nothing is ever sent)
pub mod ps75_e5f;
/// dip78: MC2 "E5-follow", the arm that follows the E5 family's on-chain tries with their decoded gate ("mc2": off | log | probe | live;
/// every mc2 key absent = dip77 byte for byte): its control reader and the arm
pub mod mc2ctl;
pub mod ps78_mc2;
/// dip81: LC1 "Leader Copy 1", the arm that pre-sends guarded v1 tries behind a listed leader's buy on create-armed mints ("lc1": off |
/// log | catch | probe | live; every lc1 key absent = dip80 byte for byte): its control reader / pure rules and the arm
pub mod lc1ctl;
pub mod ps81_lc1;
/// dip82: KESTREL-Lite, the launch sniper with model selection ("kestrel": off | log | probe | live; every kestrel key absent = dip81
/// byte for byte): its control reader / pure rules and the arm (the frozen launchbest-1217 model on its own thread)
pub mod kesctl;
pub mod ps82_kestrel;
/// dip79: CROWDEXIT2, the wide holder set next to CROWDEXIT ("crowdexit2": off | log | live; "guard_max_floors"), and "buy_alt" /
/// "buy_alt_ab", the buy's static lookup table and its landing A/B (every dip79 key absent = dip78 byte for byte)
pub mod ps79_cx2;
pub mod ps79_alt;
/// dip55 sell flags (here: check_flags reads every "--flag" literal of this file's source)
pub const D55SFLAGS: [&str; 3] = ["--sell-tip-lamports", "--sell-tip-mode", "--sell-land-stats"];
// dip55 MH1 LIVE: the real trade path of the Mayhem rule behind an interlock (nothing of it runs without --presend-live-mh1-live-allow on)
#[path = "ps55_mh1.rs"]
pub mod ps55_mh1;
// dip63 part 2: the send profiles on the pre-send sender (nothing of it runs while every arm is on "base")
#[path = "pssend63.rs"]
pub mod pssend63;
// dip63 part 3: PF1 (payer, first dump) at the create: its hot keys / files / budgets and the arm itself (nothing of it runs until a PF1
// key is in the ledger control file)
#[path = "pf1ctl.rs"]
pub mod pf1ctl;
#[path = "ps63_pf1.rs"]
pub mod ps63_pf1;
// dip65 RUG GUARD (rule A re-arm fleet skip off | log | live, rule B small-holder floor log, rule C no-history log): nothing of it runs
// until a dip65 key is in the ledger control file
#[path = "ps65_rg.rs"]
pub mod ps65_rg;
// dip67 GRAD-DUMP: the PumpSwap pool arm (its keys, its own feed thread, its sends; src/gd.rs is the pure part)
#[path = "gd67.rs"]
pub mod gd67;
// dip68 CROWDEXIT: the small-holder crowd floors (log, and live = our snipe-guard on chain; src/crowdexit.rs is the pure part)
#[path = "ps68_cx.rs"]
pub mod ps68_cx;
// dip68 MC1: the copy of MCMC5fP2's dip arm (log: the scorer, windows, paper; live: windows on the PF1 machinery; src/mc1.rs is the pure part)
#[path = "ps68_mc1.rs"]
pub mod ps68_mc1;
/// dip87 MC3: the MC1 arm with the retrained scorer, its own mc3* keys / records / budgets ("mc3" absent or off = dip82b byte for byte)
#[path = "ps87_mc3.rs"]
pub mod ps87_mc3;
/// dip90: the state arms' live window on the re-arm path (shared by BOUNCER and SEER; nothing until one of them armed a live window)
#[path = "ps90_x.rs"]
pub mod ps90_x;
/// dip90 BOUNCER (bn1): the dump-ledger arm ("bn1" absent or off and no "bn1_ra_mult" = dip89 byte for byte)
#[path = "ps90_bn1.rs"]
pub mod ps90_bn1;
/// dip90 SEER (sr1): the model arm, LOG-ONLY in this build ("sr1" absent or off = the engine without it byte for byte)
#[path = "ps90_sr1.rs"]
pub mod ps90_sr1;
/// dip90 part 4: the "behind" tag of live fills and papers ("behind_tag" absent or off = nothing)
#[path = "ps90_bh.rs"]
pub mod ps90_bh;
/// dip90 part 3: THE GATE TAP in the engine, log only ("gate_tap" / "ra_gate"; no key of it = nothing)
#[path = "ps90_gate.rs"]
pub mod ps90_gate;
/// dip91: trade only where a rival with a good recent record is trying (the rec_* / ra_rec_* / ra_nobounce* / t2_min_wh_n* keys; no key of
/// it = dip90 byte for byte); src/rectap.rs is the pure part
#[path = "ps91_rec.rs"]
pub mod ps91_rec;
/// dip92 RECON (rec1): the REC arm: any standard token while listed rivals try it ("rec1" absent or off = nothing); src/recon.rs is the pure part
#[path = "ps92_rec1.rs"]
pub mod ps92_rec1;
/// dip93 BOTH (keys sr1_*): SEER's live window, only where the rivals' record rule agrees; src/both.rs is the pure part
#[path = "ps93_both.rs"]
pub mod ps93_both;
/// dip94 THE SEND PLAN ("sp1"): prices, tries a slot and lanes per arm and leader type, from a plan file ("sp1" absent or off = dip92 byte
/// for byte); src/sendplan.rs is the pure part
#[path = "ps94_sp1.rs"]
pub mod ps94_sp1;
// dip105 GBX: a try's copy as a one-transaction bundle through Astralane's Gravity Block Exchange on connected leaders' slots (log only in
// this build: live is refused; nothing without the key "gbx")
pub mod ps105_gbx;
#[path = "ps96_tip.rs"]
pub mod ps96_tip;
/// dip94 "fd_sell_tip": a position's first sell with one lane's tip or none at a plain Firedancer leader (absent or off = nothing)
#[path = "ps94_fdsell.rs"]
pub mod ps94_fdsell;
/// dip95 THE POOL ARM (pp1, P32): PumpSwap pools on its own feed and core threads ("pp1" absent or off = nothing); src/pool.rs is the pure part
#[path = "ps95_pp1.rs"]
pub mod ps95_pp1;
/// dip100 SELLER (sl1): buys behind a named holder's sale; scores and logs only, on its own thread ("sl1" absent or off = nothing)
#[path = "ps100_sl1.rs"]
pub mod ps100_sl1;
/// dip102 SELLER, the sending part ("sl1": "live" is refused in every run that sends): its windows, tries, exit and caps
#[path = "ps101_sl1live.rs"]
pub mod ps101_sl1live;
/// dip111 SELLER2 (sl2): the second score's arm beside SELLER, on a thread of its own behind SELLER's; scores and logs ("sl2" absent or off = nothing)
#[path = "ps111_keys.rs"]
pub mod ps111_keys;
#[path = "ps111_sl2.rs"]
pub mod ps111_sl2;
/// dip111 SELLER2, the sending part (nothing until "sl2" was live once)
#[path = "ps112_sl2live.rs"]
pub mod ps112_sl2live;
/// dip112 SWEEP (sw1): the arm that names holders on coins of any age, on a thread of its own, whatever SELLER and SELLER2 do; names and logs ("sw1" absent or off = nothing)
#[path = "ps113_keys.rs"]
pub mod ps113_keys;
#[path = "ps113_sw1.rs"]
pub mod ps113_sw1;
/// dip115 MARKHOR 2 (mk2), notes only: a model of its own over a copy of the feed of its own ("mk2_mode" absent or off = nothing)
pub mod ps120_mk2;
pub mod ps125_crew;
/// dip118 CREW, the sending part (nothing unless the engine was started with --presend-live-crew on and "crew_mode" is live)
pub mod ps126_crewlive;
/// dip121 CV, Coin Value: forecasts and a paper book, notes only (nothing until "cv_mode" leaves off; it has no sending part)
pub mod ps128_cv;
/// dip122 CV, its buying and selling (nothing unless the engine was started with --presend-live-cv on and "cv_mode" is live), and the same-coin lock every arm asks
pub mod ps129_cvlive;
pub mod ps130_cvlock;
pub mod ps131_cvdry;
/// dip115 MARKHOR 2, its pools part, notes only: threads, stream, files and keys of its own ("mk2_pools" absent or off = nothing)
pub mod ps121_mk2p;
/// dip115 MARKHOR 2, the pools' buying and selling (nothing of it runs without its own start option and "mk2_pools": "live")
pub mod ps122_mk2plive;
#[path = "ps123_mk2ptab.rs"]
pub mod ps123_mk2ptab;
/// dip115 MARKHOR 2, the curve part's buying and selling (nothing until "mk2_mode" was live once, which needs its start option)
#[path = "ps124_mk2live.rs"]
pub mod ps124_mk2live;
pub mod ps121_rep;
/// dip112 SWEEP, the sending part (nothing until "sw1" was live once)
#[path = "ps114_sw1live.rs"]
pub mod ps114_sw1live;
#[path = "ps115_launch.rs"]
pub mod ps115_launch;
#[path = "ps116_more.rs"]
pub mod ps116_more;
#[path = "ps117_fcst.rs"]
pub mod ps117_fcst;
#[path = "ps118_sl3.rs"]
pub mod ps118_sl3;
/// dip114 SELLER 3, the sending part (nothing until "sl3_mode" was live once, which needs its start option)
#[path = "ps119_sl3live.rs"]
pub mod ps119_sl3live;
/// dip119: SELLER 3's sending plan 2 (four parts, each behind a key of its own)
pub mod ps125_sl3plan2;
/// dip98 SIZE BY FLAGS on T2 / RE-ARM tries ("flag_size" absent or off = nothing), E1's log; src/flagsize.rs is its pure core
#[path = "ps98_fsz.rs"]
pub mod ps98_fsz;
// dip104 SIZER (ps104_sz1.rs): the size decided on chain at the landing, LOG only in this build; nothing without its keys
#[path = "ps104_sz1.rs"]
pub mod ps104_sz1;
/// dip89 BUNDLEBAIT: the bait-dump filters of the re-arm arm ("bundlebait" rule A the launch run, "bundlebait_b" rule B the create-slot
/// seller; each off | log | live; both absent or off = dip88 byte for byte); src/bundlebait.rs is the pure part
#[path = "ps89_bb.rs"]
pub mod ps89_bb;
// dip69 SCH: the scheduled-dumper arm (ps69_sch.rs; nothing until "sch" leaves off)
#[path = "ps69_sch.rs"]
pub mod ps69_sch;
// dip71 LEADCOPY: the leader back-run arm (ps71_lc.rs; nothing until "leadcopy" leaves off)
#[path = "ps71_lc.rs"]
pub mod ps71_lc;
// dip84: the guard program from --guard-program (absent = CYBER.., dip83) + the on-chain --guard-expect start check
pub mod ps84_guardcfg;
// dip70 PAPER: the one paper for every arm (ps70_paper.rs; nothing until "paper" reads on: no thread, no record)
#[path = "ps70_paper.rs"]
pub mod ps70_paper;
/// dip55 flags (here: check_flags reads every "--flag" literal of this file's source)
pub const D55FLAGS: [&str; 16] = ["--presend-live-mh1-live-allow", "--presend-live-mh1-size-sol", "--presend-live-mh1-k", "--presend-live-mh1-max-windows", "--presend-live-mh1-max-positions",
    "--presend-live-mh1-max-per-sec", "--presend-live-mh1-max-fills", "--presend-live-mh1-fee-budget-sol", "--presend-live-mh1-loss-cap-sol", "--presend-live-mh1-minutes", "--presend-live-mh1-cu-limit",
    "--presend-live-mh1-cu-price-micro", "--presend-live-mh1-tip-lamports", "--presend-live-mh1-lanes", "--presend-live-mh1-params", "--presend-live-mh1-sell-cu-price-micro"];
const D49FLAGS: [&str; 6] = ["--presend-live-rival-gate", "--presend-live-rival-gate-mode", "--presend-live-rival-gate-slots", "--presend-live-fresh-skip-ra-def",
    "--presend-live-devage-rpc", "--presend-live-devage-fallback"];

/// dip26 RE-ARM's parameters (off by default)
#[derive(Clone, Debug, PartialEq)]
pub struct RearmCfg {
    /// --presend-live-rearm on
    pub on: bool,
    /// --presend-live-rearm-size-sol (lamports; default: the pre-send size)
    pub spend: u64,
    /// --presend-live-rearm-gap-slots G (20): the window's last slot = dump + 3 + G
    pub gap: u64,
    /// --presend-live-rearm-quiet-stop N:M (6:2): at the first slot >= the arm slot + N, fewer than M trades by anyone but us
    pub stop: pq::QStop,
    /// --presend-live-rearm-r5-skip on: no window when all four QUIET arm signals hold for the largest remaining holder
    pub r5_skip: bool,
}

impl RearmCfg {
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"on": self.on, "spend": self.spend, "gap": self.gap, "quiet_stop": format!("{}:{}", self.stop.n, self.stop.m), "r5_skip": self.r5_skip,
            "big_pct": psrearm::RE_BIG as f64 / pl::SUPPLY * 100.0, "max_age_slots": psrearm::RE_MAX_AGE, "wait_slots": psrearm::RE_WAIT, "untradeable_sol": psrearm::RE_UNTRADE / 1_000_000_000,
            "stop_ms": WHALE_SELL_MS})
    }
}

/// dip20 QUIET's parameters (all off by default)
#[derive(Clone, Debug, PartialEq)]
pub struct QuietCfg {
    /// --presend-live-quiet-stop N:M
    pub stop: Option<pq::QStop>,
    /// --presend-live-quiet-skip on
    pub skip: bool,
    /// --presend-live-quiet-hist-h (24), --presend-live-quiet-fol (2.24), --presend-live-quiet-warmup-min (60)
    pub hist_h: f64, pub fol: f64, pub warmup_min: f64,
    /// --presend-live-fbots FILE (needed by the skip), --presend-live-quiet-preload DIR | current_run file
    pub fbots: Option<String>, pub preload: Option<String>,
    /// dip21: --presend-live-quiet-state FILE (the whale history's journal), --presend-live-quiet-state-max-gap-min (30)
    pub state: Option<String>, pub state_max_gap_min: f64,
    /// dip21: --presend-live-quiet-book FILE (the host's book of the whale history, pushed to the node; read at the start)
    pub book: Option<String>,
}

impl Default for QuietCfg {
    fn default() -> QuietCfg { QuietCfg { stop: None, skip: false, hist_h: 24.0, fol: 2.24, warmup_min: 60.0, fbots: None, preload: None, state: None, state_max_gap_min: 30.0, book: None } }
}

impl QuietCfg {
    pub fn on(&self) -> bool { self.stop.is_some() || self.skip }
    pub fn json(&self) -> serde_json::Value {
        let mut j = serde_json::json!({"stop": self.stop.map(|q| format!("{}:{}", q.n, q.m)), "skip": self.skip, "hist_h": self.hist_h, "fol": self.fol, "warmup_min": self.warmup_min,
            "fbots": self.fbots, "preload": self.preload});
        // dip21: only with the journal / the book (without them: dip20's record)
        if self.state.is_some() { j["state"] = self.state.clone().into(); }
        if self.book.is_some() { j["book"] = self.book.clone().into(); }
        if self.state.is_some() || self.book.is_some() { j["state_max_gap_min"] = self.state_max_gap_min.into(); }
        j
    }
}

/// the default CU limit of an attempt: MEASURED 10-25 in simulation on live tokens (LIVE.md): a filled attempt used 71.5k..88.6k CU,
/// a 6042 one 55k..72k; 120k = ~35% above the highest (a failed attempt's priority fee is charged on the limit: 120 lamports at 1,000 uL)
pub const CU_DEFAULT: u64 = 120_000;
/// a fill blocks the token until our sell + this (the shadow's MARGIN)
const MARGIN_MS: u64 = 300;
/// the whale's first sell ends the window this much later (the shadow's 30 ms)
const WHALE_SELL_MS: u64 = 30;

/// the probe's parameters
#[derive(Clone, Debug)]
pub struct Cfg {
    pub dry: bool,
    pub spend: u64,
    pub k: u64,
    pub drop: f64,
    pub deadline_slots: u64,
    pub cu_limit: u32,
    pub cu_price: u64,
    /// None: each path's own configured tip
    pub tip: Option<u64>,
    pub routes: String,
    pub max_per_sec: u64,
    pub path_max_per_sec: u64,
    pub max_fills: u64,
    pub fee_budget: u64,
    pub create_slot: bool,
    pub one_position: bool,
    /// --presend-live-min-age-slots N (0 = off, the default): skip a trigger whose token is younger than N slots (trigger slot −
    /// create slot < N; "young_age"). 2 = also skip age 1 (10-29 loss study: age-1 whales lose; 24-run check ops/strategies/presend/losses/verify)
    pub min_age_slots: u64,
    /// dip27 --presend-live-lone-whale-slots N (0 = off, the default; 1..=64): skip a trigger when the whale is the token's only buyer in
    /// its last N slots (the trigger's slot and the N - 1 before it, the trigger's own buy counted, ours never): "lone_whale". Decided
    /// LAST (after QUIET): only a trigger that would arm is skipped. 50 = the 10-30 loss study's rule (ops/strategies/presend/prevent:
    /// STATE nbuyers50 <= 1, verified; ~+0.6 SOL/day, 20 of 24 runs helped)
    pub lone_whale_slots: u64,
    /// dip27 --presend-live-ann on (off by default): LOG-ONLY annotations ("ann") for the 10-30 loss study's leads: the trigger's
    /// buyers in its last 50 slots and the token's creator / its holding (arm and skip records; the bad-creator list is scored
    /// offline), each attempt's largest other holder at signing (`ob6`), and at a fill: its depth, "ctx85" (another wallet >= 6% at
    /// signing and a drop < 15%: the deeper-limit lead's would-skip) and the holders >= 2% with their hold clocks (the sell-timer
    /// lead). Never changes a decision
    pub ann: bool,
    /// dip28 --presend-live-deep-drop D (0 = off, the default; D in (drop, 0.5]): an attempt's limit drop is D instead of `drop` while,
    /// at its signing, a wallet but the window's whale / re-arm dumper and ours holds >= DEEP_OB6 % of supply (T2 AND re-arm windows).
    /// 0.15 = the 10-30 loss study's "deeper limit" (GUARDS ctx lead; run 37 replay with re-arm: +1.08 SOL alone, +1.29 with the
    /// lone-whale skip; ops/strategies/presend/prevent, sniper-data/multiarm/flt_summary.json)
    pub deep_drop: f64,
    /// dip28 --presend-live-holds-state PATH (needs --presend-live-ann on): the hold clocks are preloaded from PATH at the start (if it
    /// exists) and saved to it at the run's end (the next run continues them; the safe sell-timer check's log needs a long history)
    pub holds_state: Option<String>,
    /// dip31 --presend-live-breaker N:L:W:P (off by default): the CIRCUIT BREAKER (owner 11-03 ~07:45 PKT, after the 11-02 10:29 bait
    /// attack: 13 tokens with one holder template, 4 x ~24 SOL dumps into our holds, -2.1 SOL in 7 min). When N realized losses of at least
    /// L SOL come within W minutes, no new buys for P minutes: T2 triggers skip "breaker", re-arm checks skip "rearm_breaker", armed
    /// windows send nothing ("paused_breaker"). Replay on runs 37-46 real fills (ops/strategies/presend/prevent/breaker): 2:0.2:10:30
    /// fired only in run 42 (+1.54 SOL saved, no other run touched); 1:0.15:10:30 +2.69, 6 runs helped, 1 hurt (-0.14)
    pub breaker: Breaker,
    /// dip32 CREATOR GATE (FILTERS-3, owner 11-03 ~10:00 PKT "do that"; ops/strategies/presend/filters3, verified on the r43-46 holdout):
    /// each of OUR closed positions goes into its token creator's history (realized P&L, FOLLOWED = another wallet, not us / the
    /// trigger whale / the re-arm's holders, bought between our first buy and our last sell landing). At every arm (T2 and re-arm):
    /// --presend-live-cr-unfollowed K:H: skip "cr_unfollowed" when the creator's last <= K positions known in the last H hours were ALL
    ///   not followed (QUIET3-B: DEV +0.68, VAL +0.77, holdout +0.57 SOL); off by default
    pub cr_unf: Option<(usize, u64)>,
    /// --presend-live-cr-loss N:SOL: skip "cr_loss" when the creator has >= N of our earlier positions and their realized sum is
    ///   <= -SOL (the BAD CREATOR ledger, kept across runs, kept positions only, checked at the arm; FILTERS-3 tune 2:0.05 = DEV +0.87,
    ///   VAL w/o the attack +1.70, holdout +0.54 SOL, positive without the top 5 in all three); off by default (cr_loss 0)
    pub cr_loss_n: u32,
    pub cr_loss: i64,
    /// dip35 --presend-live-cr-log on|off (default off; needs --presend-live-cr-loss / -cr-unfollowed): the creator gate LOG-ONLY: the
    ///   ledger is kept and saved as live, its verdict goes on the records as cr.would ("loss" / "unfollowed"), nothing is skipped
    pub cr_log: bool,
    /// --presend-live-creator-state FILE: the creator histories preloaded at the start (the seed / the last run's) and saved back (every
    ///   ~10 min and at the run's end)
    pub cr_state: Option<String>,
    /// --presend-live-f3-log (log-only): the arm / skip records get "f3": {q3a (QUIET3-A: T2, the 120 s ring's trades <= 15 and the
    ///   whale's dumps <= 3, QUIET's rule on), fresh / fresh_n (holders >= 2% with <= 1 hold on record, not the whale / dumper: TAIL G3
    ///   fires at >= 35%)}
    pub f3_log: bool,
    /// dip32 --presend-live-tag-wallets W,W,... (log-only, <= 8; needs --presend-live-f3-log): the T2 arm / skip and re-arm arm records
    ///   get "tags": {wallet prefix: {n: its trades on the token, hold: holds it now, rt: bought before and holds nothing now}} for the
    ///   listed wallets that traded the token (9pQQ study 11-03: "9pQQ round-tripped this token before" = our trips +15..+30 mSOL vs
    ///   -2..+12), and the T2 records get "r41": the trigger's tx ran program 41Pr4XqE (it draws 9pQQ's buys 8-14x)
    pub tag_wallets: Vec<Pk>,
    /// dip33 --presend-live-quiet3a on (owner 11-03 ~13:05 PKT "turn it on live"): QUIET3-A LIVE — a T2 trigger that would arm is skipped
    ///   "quiet3_a" when the token had <= 15 trades in the 120 s ring AND the whale has <= 3 dumps in QUIET's 24 h history (QUIET's rule
    ///   on). Needs --presend-live-quiet-v2-log and the QUIET skip. Real-fill replay: r37 +0.68, r40 +0.41, r42 +2.59 (attack +2.03, 9 of
    ///   its T2 trades), r43 -0.01, r44 +0.38, r48 +0.23; verifier holdout +0.44
    pub q3a_live: bool,
    /// dip34 --presend-live-exact-exit on|off (default on; owner 11-03 ~21:55 PKT "make that update in engine"): the time-ms exit fires on
    ///   the clock. Before, tick() ran only on a feed trade (any token) or after 500 ms of feed silence, so the exit came a median 21 ms
    ///   late (p90 84, max 373 ms; filters3/exitpick: exact timing ~+0.3 SOL/day at 125 ms). The loop now waits at most until the
    ///   earliest open position's exit is due (next_exit_in). off = dip33's timing
    pub exact_exit: bool,
    /// dip34 --presend-live-cr-earn-log K (LOG-ONLY; 0 = off, the default; K in (0, 1]; needs --presend-live-cr-loss). CR-EARNBACK (owner
    ///   11-03 ~22:30 PKT "let them earn back"): a T2 trigger skipped "cr_loss" is still armed by the SHADOW; when the shadow's row c exits
    ///   that window, K x its net (cheap fees, scaled to the live size) is credited to the creator's PAPER column (ps / pn, kept in the
    ///   state file) and written as presend_live_cr_paper; the arm / skip records' "cr" get "earn": {ps, pn, trade = the earn-back rule
    ///   (n >= N and sum + ps <= -SOL is still a block) would trade it}. The live decision NEVER changes: the r39-r50 replay
    ///   (ops/strategies/presend/filters3/crearn) found no earn-back variant positive on DEV, VAL and holdout (A k=0.5: -0.13 / -0.02 /
    ///   -0.11 SOL), so it is collected forward first
    pub cr_earn: f64,
    /// dip34 --presend-live-seen-log [H] (LOG-ONLY; 0 = off, the default; H hours in (0, 48], 3 when given without a value): "seen" on the
    ///   T2 arm / skip (and re-arm arm) records = the whale had a cr_loss / quiet3_a / rearm_cr_loss skip in the last H hours (pslog34.rs)
    pub seen_h: f64,
    /// dip34 --presend-live-eqgrp-log (LOG-ONLY): "eqgrp" (equal-size holder groups >= 2%) on the arm / skip / fill records (pslog34.rs)
    pub eqgrp_log: bool,
    /// dip34 --presend-live-q4-log (LOG-ONLY): "q4" (QUIET4: wh_l10, repeat hold-sellers, wh_unf1h) on the arm / skip records (pslog34.rs)
    pub q4_log: bool,
    /// dip35 --presend-live-fam-log (LOG-ONLY): at every presend_live_arm a background holders read (getProgramAccounts) -> the
    ///   presend_live_fam record (fam = create-slot owners + transfer recipients, % of supply; pslog35.rs)
    pub fam_log: bool,
    /// dip35 --presend-live-fam-thr X (default 26.825, the frozen threshold): only the record's "hit"
    pub fam_thr: f64,
    /// dip35 --presend-live-fam-rpc URL (`${VAR}` expanded from the environment; never printed): the read's RPC (default: rpc_url)
    pub fam_rpc: Option<String>,
    /// dip36 --presend-live-blocklist PATH (LIVE; off when not given): skip an arm whose T2 whale / re-arm dumper / holder >= blocklist_pct %
    ///   is a listed wallet ("blocklist" / "rearm_blocklist"); the file hot-reloads (psblock.rs)
    pub blocklist: Option<String>,
    /// dip36 --presend-live-blocklist-pct X (default 3.0; (0, 100]): the holder role's threshold (% of supply)
    pub blocklist_pct: f64,
    /// dip37c --presend-live-blocklist-send on|off (default on with the blocklist): every send of an armed window is withheld while a listed wallet
    /// holds >= blocklist_pct % of the mint (the window stays armed); the ledger control file's "blocklist_send": "live"|"log" flips it
    pub blocklist_send: bool,
    /// dip36 --presend-fpnb-log on|off (default off; LOG-ONLY): FP-NOBOT scored at every pre-send arm, send slot and fill on its own
    ///   thread (pslog36.rs, src/fpnb.rs): presend_live_fpnb records; never a decision
    pub fpnb_log: bool,
    /// dip36 --presend-fpnb-bots FILE (needed with the log): the follower-bot list (registry engine view or cohort_full_b58.json), hot-reloaded
    pub fpnb_bots: Option<String>,
    /// dip36 --presend-skip2-log on|off (default off; LOG-ONLY; needs --presend-fpnb-log on): the SKIP-2 per-send logistic score on the
    ///   FP-NOBOT records ("skip2"); --presend-skip2-seed FILE seeds its creator / whale / mint ledgers (s2_seed.py)
    pub skip2_log: bool,
    /// dip37b --presend-skip2-live t2,rearm | t2 | rearm | off (default off; LIVE; needs --presend-skip2-log on): the SKIP-2 per-send gate's start
    /// mode (a send whose skip2 verdict says skip is withheld, FP-NOBOT's way); the ledger control file's "skip2" key overrides it
    pub skip2_live: u64,
    pub skip2_seed: Option<String>,
    /// dip36 --presend-fpnb-live t2,rearm | t2 | rearm | off (default off; LIVE; needs --presend-fpnb-log on): the FP-NOBOT send gate's start
    ///   mode (bit 0 T2, bit 1 re-arm); --presend-fpnb-control FILE ({"live": [...]}, re-read every ~10 s) overrides it
    pub fpnb_live: u64,
    pub fpnb_control: Option<String>,
    /// dip36 --presend-fpnb-preload FILE (optional): the 24 h whale history + our earlier results (fp_preload.py); without it they warm up
    pub fpnb_preload: Option<String>,
    /// the shadow's T2 / exit parameters (--presend-*): the same rules
    pub whale_pct: f64, pub window_slots: u64, pub live_ms: f64, pub exit_slots: u64, pub tp: f64, pub sl: f64,
    /// dip22 (--presend-live-exit-ms N; 0 = off, the default): sell N ms after our fill is seen, before the slot limit. The "sell
    /// earlier" exit verified on live fills (ops/strategies/haqq_dissect/verify/REPORT.md: ~200 ms after the fill beat the 2-slot exit)
    pub exit_ms: u64,
    /// dip20 QUIET (default: all off)
    pub quiet: QuietCfg,
    /// dip23 (--presend-live-quiet-v2-log; off by default): the QUIET v2 candidate's features written into the arm / skip records
    /// (log-only; a per-token 120 s price ring is kept only with it)
    pub quiet_v2_log: bool,
    /// dip26 RE-ARM (default: off)
    pub rearm: RearmCfg,
    /// dip37 FEE A/B (default: off; psfeeab.rs)
    pub fab: psfeeab::FeeAbCfg,
    /// dip37 --presend-live-wh-loss N:SOL (LIVE; wh_loss 0 = off): skip an arm whose T2 whale / re-arm dumper has >= N realized positions with us
    /// summing to <= -SOL (pswh.rs); --presend-live-wh-loss-mode mean: sum / n <= -SOL instead; --presend-live-whale-state PATH: preload + save
    pub wh_loss_n: u32,
    pub wh_loss: i64,
    pub wh_mean: bool,
    /// dip43e --presend-live-wh-kinds t2|rearm|all (all): which arms the whale ledger's LIVE rule may block (11-11 replay: re-arm dumpers
    /// lose at every threshold, T2 whales with >= 2 positions summing <= -0.30 pay); the verdict fields are recorded on every arm either way
    pub wh_kinds: u8,
    /// dip43e --presend-live-dump-exit S:C:X (off): an open pre-send position is sold at once when another wallet sells >= S SOL in one trade
    /// (S 0 = off), or the sells into the hold sum >= C SOL (C 0 = off), in both cases only when the position's value is <= 1 - X (X 0 = any);
    /// hot control key "dump_exit" live | log; LOG by default (11-11 replay: no early exit pays), the would-exit recorded once per position
    pub dump_exit: Option<(u64, u64, f64)>,
    pub wh_state: Option<String>,
    /// dip37 --presend-live-wh-learn paper: a "wh_loss"-skipped T2 trigger's shadow row c is added to the whale's ledger (paper position)
    pub wh_learn: bool,
    /// dip37 --presend-live-wh-split on: separate T2 / re-arm ledgers (the same rule)
    pub wh_split: bool,
    /// dip37 --presend-fpnb-stale-hold N (0 = off, the default): with no fresh FP-NOBOT verdict, a send is withheld when the window's last
    /// verdict blocked and is <= N slots old (pslog36::gate_withhold_why); else fail open as dip36
    pub fpnb_stale_hold: u64,
    /// dip37 --presend-live-m2seen-log on (LOG ONLY): nd / m2max / h2_keep / h2_size on the arm and skip records (psh2.rs)
    pub m2seen_log: bool,
    /// dip37 --presend-live-m2seen-gate on (LIVE): skip an arm with nd = 0 ("m2_unseen" / "rearm_m2_unseen"); the counter runs with it
    pub m2seen_gate: bool,
    /// dip37 --presend-live-holder-loss PCT:SOL:WIN (LIVE; hl_loss 0 = off): skip an arm with a holder >= PCT% whose positions with us sum
    /// <= -SOL and never had one >= +WIN (pshl.rs); --presend-live-holder-state PATH; --presend-live-holder-learn paper
    pub hl_pct: f64, pub hl_loss: i64, pub hl_win: i64,
    pub hl_state: Option<String>,
    pub hl_learn: bool,
    /// dip37 --presend-live-ledger-control PATH: {"whale": live|log, "holder": live|log}, re-read every ~10 s
    pub ledger_ctl: Option<String>,
    /// dip38 --presend-live-blocklist-launcher on|off (LIVE; default on WITH the blocklist, off without it): the blocklist also matches the
    /// token's launcher (its create tx's fee payer) at the arm (role "launcher") and in the per-send check
    pub blocklist_launcher: bool,
    /// dip38 --presend-live-insider-log on|off (LOG ONLY; default off): launcher fields, the funding resolver, INSIDER / FAMILY / FAMILY LEDGER
    /// on presend_live_insider records at arm / send / fill / realize (pslog38.rs)
    pub insider_log: bool,
    /// dip38 --presend-live-fund-rpc URL (`${VAR}` expanded from the environment; never printed; default the public mainnet endpoint),
    /// --presend-live-fund-rps X (RPC calls per second, (0, 50], default 3), --presend-live-fund-state FILE (wallet -> chain, hot-reloaded),
    /// --presend-live-family-state FILE (the family ledger)
    pub fund_rpc: Option<String>,
    pub fund_rps: f64,
    pub fund_state: Option<String>,
    pub family_state: Option<String>,
    /// dip38 --presend-live-shape-log on|off (LOG ONLY; default off): the SHAPE ledger on presend_live_shape records; --presend-live-shape-state FILE
    pub shape_log: bool,
    pub shape_state: Option<String>,
    /// dip38 --presend-live-s1-log on|off (LOG ONLY; default off): the PSM12-S1 verdict on every arm, its fill and realized (pss1.rs)
    pub s1_log: bool,
    /// dip38 --presend-live-s1 off|t2|rearm|t2,rearm (LIVE; default off, NOT used now): skip an arm S1 would skip; the control file's "s1" overrides
    pub s1_live: u64,
    /// dip38 --presend-live-s1-parts nd,age,whale,cold (default all): the parts the live gate acts on
    pub s1_parts: u8,
    /// dip39 the BOT DEPTH gate (None = off, the default; psbd.rs): --presend-live-botdepth-source list (default: --presend-live-botdepth
    /// MIN:SLOTS + --presend-live-botdepth-list PATH) | organic (--presend-live-botdepth-organic DMIN:QMIN[:TRIPS[:HOURS]], default 2:2:10:2;
    /// --presend-live-botdepth-state PATH optional); --presend-live-botdepth-mode log|live (default log: nothing withheld); the control
    /// file's "botdepth" overrides the mode
    pub bd: Option<psbd::Gate>,
    pub bd_list: Option<String>,
    pub bd_live: bool,
    pub bd_state: Option<String>,
    /// dip41 the whale FAST-DUMP LEDGER (--presend-live-dumper-ledger on|off, default off; psdl.rs) and its state file
    /// (--presend-live-dumper-state PATH); the WIDE-DUMPER tier with it: --presend-live-wide-dumper N:SCORE (default 3:0.8),
    /// --presend-live-wide-dumper-mode log|live (default log: records only), --presend-live-wide-size-sol X (default the T2 size); the control
    /// file's "widedumper" flips the mode
    pub dl_on: bool,
    pub dl_state: Option<String>,
    pub wd: psdl::WdCfg,
    pub wd_live: bool,
    pub wd_size: u64,
    /// dip41 QF2 (with the ledger; None = off): --presend-live-qf2 N:SCORE[:WIN], --presend-live-qf2-filters SOLMIN:SOLMAX:CURVEMIN:CURVEMAX:AGEMAX
    /// (default 2:8:36:70:300), --presend-live-qf2-mode log|live (default log); the control file's "qf2" flips the mode
    pub qf: Option<psdl::QfCfg>,
    pub qf_filt: psdl::QfFilt,
    pub qf_live: bool,
    /// dip42 FAM2 (LOG ONLY; None = off): --presend-live-fam2 on, --presend-live-fam2-wallets W1,W2,.. (default the 2NUM family's 4),
    /// --presend-live-fam2-slots N (300): "fam2" on every arm / skip / fill / realized record (psfam2.rs)
    pub f2: Option<psfam2::F2Cfg>,
    /// dip42 Q1 (LOG ONLY; None = off): --q1-log on, --q1-bots FILE, --q1-fresh-state FILE and the rule's thresholds (psq1.rs)
    pub q1: Option<psq1::Q1Cfg>,
    /// dip45 FLEET SIGNAL shadow (LOG ONLY; None = off, the default): --presend-live-fleet-log on, --presend-live-fleet-sig FILE
    pub fleet: Option<ps45_fleet::FleetCfg>,
    /// dip43 Builder A's options (ps43.rs; all off / log by default)
    pub c43: ps43::Cfg43,
    /// dip43 BUILDER B's items (ps43_b.rs; Default = all off = dip42)
    pub b43: ps43_b::B43Cfg,
    /// dip51 dense front (off: D51Cfg::default() with front None)
    pub d51: ps51::D51Cfg,
    /// dip52 PRE-DL7 (off: Pd7Cfg::off(); nothing of it runs)
    pub pd7: ps52_predl7::Pd7Cfg,
    /// dip58 the PD7 group-risk gate (off = dip57)
    pub g58: ps58_pd7grp::GrpCfg,
    /// dip62i: the PD7 rival gate's start flags (ps62i.rs; off = dip62h)
    pub rv62: ps62i::RvCfg,
    /// dip62k: the PD7 value-list arms' start flags (ps62k.rs; off = dip62j)
    pub v62: ps62k::VCfg,
    /// dip62m: the SPLIT / DEVX arm kinds' start flags (ps62m.rs; off = dip62l)
    pub m62: ps62m::MCfg,
    /// dip62n: the HM1 arm kind's start flags (pshm1.rs; off = dip62m)
    pub hm1: pshm1::HCfg,
    /// dip62l: --presend-live-toolmark log (the TOOLMARK filter; off = dip62k)
    pub toolmark: bool,
    /// dip53 MH1 (off: Mh1Cfg::off(); nothing of it runs)
    pub mh1: ps53_mh1::Mh1Cfg,
    /// dip55 MH1 LIVE (off: LiveCfg::off(): the interlock flag was not given, nothing of it runs)
    pub mh1x: ps55_mh1::LiveCfg,
    /// dip55 SELL TIP A/B + sell landing stats (off: SellCfg::off())
    pub sell55: ps55_sell::SellCfg,
    /// dip56 WF1 log (off: Wf1Cfg::off(); nothing of it runs)
    pub wf1: ps56_wf1::Wf1Cfg,
    /// dip62 WF1 LIVE (off unless --presend-live-wf1-live-allow on)
    pub wf1x: ps62_wf1::LiveCfg,
    /// dip57 BT1 / BT2 (off: BtCfg::off(); nothing of it runs)
    pub bt: ps57_bt::BtCfg,
    /// dip61: the BT timing / per-kind tries and fees' start values (all off = dip60)
    pub d61: ps61::V61,
    /// dip43 C2 snipe-guard (None = off, the default: the Lighthouse deadline as dip42)
    pub g43: Option<ps43_guard::G43>,
    /// dip46 probe tries + filter A/B (psprobe46.rs; Default = off = dip43g)
    pub p46: psprobe46::Cfg46,
    /// dip47 GRPSIGN log (psgrp47.rs; false = off = dip46)
    pub grpsign: bool,
    /// dip47 filter state: the run's money limits as given (read-only; dipmode enforces them)
    pub limits47: serde_json::Value,
    /// dip62f: the hot size keys' ceiling (size_t2 / size_rearm / predl7_size): --max-sol when the run sends, never above 2 SOL
    pub size_cap: u64,
    /// dip62f: the re-arm positions' own exit at the start (--presend-rearm-exit-slots / --presend-rearm-exit-ms; None = the run's)
    pub rx62: ps62f::Rx,
    /// dip47 --presend-rearm-max-per-mint N: re-arm FILLS per mint before no new re-arm window arms on it (0 = no cap)
    pub rearm_cap47: u32,
    /// dip47 --presend-live-pause-window "HH:MM-HH:MM[,...]" in PKT (UTC+5): no new arms inside (none by default)
    pub pause47: ([(u16, u16); 4], u8),
    /// dip47 --presend-live-rearm-fleet N:SLOTS (None = off) and its mode (false = log)
    pub rearm_fleet: Option<(u32, u64)>,
    pub rearm_fleet_live: bool,
    /// dip47 --presend-live-funder-log on (LOG ONLY), its RPC (None: the FAM log's) and calls per second
    pub funder_log: bool,
    pub funder_rpc: Option<String>,
    pub funder_rps: u32,
    /// dip48 --presend-live-flow-log on (LOG ONLY)
    pub flow_log: bool,
    /// dip48 --presend-live-fresh-skip T2PCT:RAPCT (None = off; a lane's 0 = off for it) and its mode (false = log)
    pub fresh_skip: Option<(f64, f64)>,
    pub fresh_live: bool,
    /// dip49 RIVAL GATE: R0:R2:AGE_H (None = off), live, the slots window; the re-arm fresh-holders definition (true = f1)
    pub rival_gate: Option<(u32, u32, f64)>,
    pub rival_live: bool,
    pub rival_slots: u64,
    pub fresh_ra_f1: bool,
    /// dip49b --presend-live-devage-rpc URL (None: the funder log's setting); never printed
    pub devage_rpc: Option<String>,
    /// dip49c --presend-live-devage-fallback payer|none (payer): an EMPTY creator history falls back to the create's fee payer (both empty:
    /// age 0); none = dip49b (an empty creator = unknown, the rugdet replay's treatment)
    pub devage_payer: bool,
}

/// dip43e --presend-live-dump-exit S:C:X -> (S lamports, C lamports, X fraction): S, C in [0, 50] SOL (0 = that trigger off, not both 0),
/// X in [0, 0.5]
pub fn dump_exit_parse(s: &str) -> Result<(u64, u64, f64)> {
    let bad = || anyhow::anyhow!("--presend-live-dump-exit S:C:X (S = one sell >= S SOL, C = sells into the hold >= C SOL, 0 = off; X = only when the position is down >= X, 0..0.5), e.g. 1.0:0:0.05; got '{s}'");
    let v: Vec<&str> = s.split(':').collect();
    if v.len() != 3 { return Err(bad()); }
    let f = |x: &str| x.trim().parse::<f64>().ok().filter(|y| y.is_finite() && *y >= 0.0);
    let (a, b, c) = (f(v[0]).ok_or_else(bad)?, f(v[1]).ok_or_else(bad)?, f(v[2]).ok_or_else(bad)?);
    if a > 50.0 || b > 50.0 || c > 0.5 || (a == 0.0 && b == 0.0) { return Err(bad()); }
    Ok(((a * 1e9).round() as u64, (b * 1e9).round() as u64, c))
}

impl Cfg {
    /// dip37: the holder ledger is on
    pub fn hl_on(&self) -> bool { self.hl_loss > 0 }
    /// dip37: the HYBRID-2 counter runs (its log or its gate)
    pub fn m2seen_on(&self) -> bool { self.m2seen_log || self.m2seen_gate || self.s1_log }
    /// dip37: the whale / dumper loss ledger is on
    pub fn wh_on(&self) -> bool { self.wh_loss > 0 }
    /// dip43e: may the whale ledger's live rule block this arm kind?
    pub fn wh_kind_ok(&self, rearm: bool) -> bool { self.wh_kinds & if rearm { 2 } else { 1 } != 0 }
    /// dip37: its rule as given ("2:0.05 sum")
    pub fn wh_spec(&self) -> String {
        format!("{}:{} {}{}{}", self.wh_loss_n, self.wh_loss as f64 / 1e9, if self.wh_mean { "mean" } else { "sum" }, if self.wh_split { " split" } else { "" },
            if self.wh_learn { " learn-paper" } else { "" })
    }

    /// dip32: the creator gate is on (either rule)
    pub fn cr_on(&self) -> bool { self.cr_unf.is_some() || self.cr_loss > 0 }

    /// the flags (None: --presend-live absent; every --presend-live-* flag then refused). `live`: the run sends (--live);
    /// `cap`: its per-buy cap (--max-sol, lamports)
    pub fn from_args(sh: &arbx::presend::Params, live: bool, cap: u64) -> Result<Option<Cfg>> { Cfg::from_argv(&std::env::args().collect::<Vec<_>>(), sh, live, cap) }

    /// `from_args` on a given command line (unit-tested). The readers below are named as the engine's own (arg_u64 / arg_f64 ...),
    /// so the start-up flag check (check_flags: the source's `arg_u64("--...` calls) knows which flags must be numbers
    pub fn from_argv(argv: &[String], sh: &arbx::presend::Params, live: bool, cap: u64) -> Result<Option<Cfg>> {
        let has = |f: &str| argv.iter().skip(1).any(|x| x == f);
        let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
        let arg_u64 = |f: &str, d: u64| arg(f).and_then(|s| s.parse::<u64>().ok()).unwrap_or(d);
        let arg_u64_opt = |f: &str| arg(f).and_then(|s| s.parse::<u64>().ok());
        let arg_f64 = |f: &str, d: f64| arg(f).and_then(|s| s.parse::<f64>().ok()).unwrap_or(d);
        // dip43 B: its flags need --presend-live too
        ps43_b::needs_presend_live(argv)?;
        ps51::needs_presend_live(argv)?;
        if !has("--presend-live") {
            if let Some(f) = FLAGS.iter().chain(QFLAGS.iter()).chain(RFLAGS.iter()).chain(FPFLAGS.iter()).chain(FABFLAGS.iter()).chain(WHFLAGS.iter()).chain(H2FLAGS.iter()).chain(HLFLAGS.iter()).chain(BLSFLAGS.iter()).chain(CVLFLAGS.iter()).chain(D38FLAGS.iter()).chain(S1FLAGS.iter()).chain(BDFLAGS.iter()).chain(DLFLAGS.iter()).chain(F2FLAGS.iter()).chain(Q1FLAGS.iter()).chain(A43FLAGS.iter()).chain(G43FLAGS.iter()).chain(D46FLAGS.iter()).chain(F45FLAGS.iter()).chain(D48FLAGS.iter()).chain(D49FLAGS.iter()).chain(D47FLAGS.iter()).chain(D51FLAGS.iter()).chain(D52FLAGS.iter()).chain(D53FLAGS.iter()).chain(D55FLAGS.iter()).chain(D55SFLAGS.iter()).chain(D56FLAGS.iter()).chain(D57FLAGS.iter()).chain(D58FLAGS.iter()).chain(D59FLAGS.iter()).chain(D60FLAGS.iter()).chain(D61FLAGS.iter()).chain(D62FLAGS.iter()).chain(D62FFLAGS.iter()).chain(D62HFLAGS.iter()).chain(D62IFLAGS.iter()).chain(D62KFLAGS.iter()).chain(D62LFLAGS.iter()).chain(D62MFLAGS.iter()).chain(D62NFLAGS.iter()).find(|f| has(f)) { bail!("{f} needs --presend-live"); }
            return Ok(None);
        }
        if !has("--presend-shadow") { bail!("--presend-live needs --presend-shadow (its records are the comparison)"); }
        let dry = has("--presend-live-dry");
        if !dry && !live { bail!("--presend-live sends real attempts: it needs --live (or --presend-live-dry: build, sign and log every attempt, never send)"); }
        let onoff = |f: &str, d: bool| -> Result<bool> { match arg(f).as_deref() { None => Ok(d), Some("on") => Ok(true), Some("off") => Ok(false), Some(x) => bail!("{f} {x}: on | off") } };
        // dip24: optional; 0 / absent = unlimited
        let max_fills = arg_u64("--presend-live-max-fills", 0);
        // dip24: optional (1.0); SOL of failed-attempt fees per ROLLING 24 h (the sender pauses above it, never stops)
        let fee_sol = arg_f64("--presend-live-fee-budget-sol", 1.0);
        if !(fee_sol > 0.0) { bail!("REFUSED: --presend-live-fee-budget-sol must be > 0 SOL (failed-attempt fees per rolling 24 h)"); }
        let spend = (arg_f64("--presend-live-size-sol", sh.size_sol) * 1e9).round() as u64;
        let quiet = Cfg::quiet_from(&has, &arg, &arg_f64, &onoff)?;
        let one_position = onoff("--presend-live-one-position", true)?;
        // dip26: the re-arm's flags (off: RearmCfg { on: false, .. }, nothing of it runs)
        let rearm = Cfg::rearm_from(&has, &arg, &arg_u64, &arg_f64, &onoff, spend, quiet.skip, one_position)?;
        // dip37: the fee A/B's flags (off: FeeAbCfg::default(), nothing of it runs)
        let fab = Cfg::fab_from(&has, &arg, &arg_u64_opt, &onoff)?;
        let mut c = Cfg {
            dry,
            spend,
            k: arg_u64("--presend-live-k", 4),
            drop: arg_f64("--presend-live-drop", sh.drop),
            deadline_slots: arg_u64("--presend-live-deadline-slots", 1),
            cu_limit: arg_u64("--presend-live-cu-limit", CU_DEFAULT).min(u32::MAX as u64) as u32,
            cu_price: arg_u64("--presend-live-cu-price-micro", 1_000),
            tip: arg_u64_opt("--presend-live-tip-lamports"),
            routes: arg("--presend-live-routes").context("--presend-live needs --presend-live-routes \"class=path+path;...;default=path\" (its own [[send]] entries)")?,
            max_per_sec: arg_u64("--presend-live-max-per-sec", 20),
            path_max_per_sec: arg_u64("--presend-live-path-max-per-sec", 10),
            max_fills,
            fee_budget: (fee_sol * 1e9).round() as u64,
            create_slot: onoff("--presend-live-create-slot", false)?,
            one_position,
            min_age_slots: arg_u64("--presend-live-min-age-slots", 0),
            lone_whale_slots: arg_u64("--presend-live-lone-whale-slots", 0),
            ann: onoff("--presend-live-ann", false)?,
            deep_drop: arg_f64("--presend-live-deep-drop", 0.0),
            holds_state: arg("--presend-live-holds-state").filter(|p| !p.starts_with("--")),
            breaker: match arg("--presend-live-breaker") { Some(s) => Breaker::parse(&s)?, None => Breaker::default() },
            cr_unf: match arg("--presend-live-cr-unfollowed") { Some(s) => Some(cr_unf_parse(&s)?), None => None },
            cr_loss_n: match arg("--presend-live-cr-loss") { Some(s) => cr_loss_parse(&s)?.0, None => 0 },
            cr_loss: match arg("--presend-live-cr-loss") { Some(s) => cr_loss_parse(&s)?.1, None => 0 },
            cr_state: arg("--presend-live-creator-state").filter(|p| !p.starts_with("--")),
            cr_log: onoff("--presend-live-cr-log", false)?,
            f3_log: has("--presend-live-f3-log"),
            tag_wallets: match arg("--presend-live-tag-wallets") { Some(s) => tag_parse(&s)?, None => Vec::new() },
            q3a_live: onoff("--presend-live-quiet3a", false)?,
            exact_exit: onoff("--presend-live-exact-exit", true)?,
            cr_earn: match arg("--presend-live-cr-earn-log") { Some(s) => cr_earn_parse(&s)?, None if has("--presend-live-cr-earn-log") => cr_earn_parse("")?, None => 0.0 },
            // dip34 (log-only)
            seen_h: if has("--presend-live-seen-log") { seen_parse(arg("--presend-live-seen-log").as_deref())? } else { 0.0 },
            eqgrp_log: has("--presend-live-eqgrp-log"),
            q4_log: has("--presend-live-q4-log"),
            // dip35 (log-only)
            fam_log: has("--presend-live-fam-log"),
            fam_thr: arg_f64("--presend-live-fam-thr", pslog35::FAM_THR),
            fam_rpc: arg("--presend-live-fam-rpc").filter(|u| !u.starts_with("--")),
            // dip36 LIVE blocklist
            blocklist: arg("--presend-live-blocklist").filter(|p| !p.starts_with("--")),
            blocklist_pct: arg_f64("--presend-live-blocklist-pct", psblock::BL_PCT),
            blocklist_send: onoff("--presend-live-blocklist-send", true)? && arg("--presend-live-blocklist").is_some(),
            // dip36 (log-only)
            fpnb_log: onoff("--presend-fpnb-log", false)?,
            fpnb_bots: arg("--presend-fpnb-bots").filter(|p| !p.starts_with("--")),
            fpnb_preload: arg("--presend-fpnb-preload").filter(|p| !p.starts_with("--")),
            skip2_log: onoff("--presend-skip2-log", false)?,
            skip2_live: match arg("--presend-skip2-live") { Some(s) => pslog36::mode_parse(&s).map_err(|e| anyhow::anyhow!("--presend-skip2-live {e}"))?, None => 0 },
            skip2_seed: arg("--presend-skip2-seed").filter(|p| !p.starts_with("--")),
            fpnb_live: match arg("--presend-fpnb-live") { Some(s) => pslog36::mode_parse(&s).map_err(|e| anyhow::anyhow!("--presend-fpnb-live {e}"))?, None => 0 },
            fpnb_control: arg("--presend-fpnb-control").filter(|p| !p.starts_with("--")),
            whale_pct: sh.whale_pct, window_slots: sh.window_slots, live_ms: sh.live_ms, exit_slots: sh.exit_slots, tp: sh.tp, sl: sh.sl,
            exit_ms: arg_u64("--presend-live-exit-ms", 0),
            quiet,
            quiet_v2_log: has("--presend-live-quiet-v2-log"),
            rearm,
            fab,
            // dip37 the whale / dumper loss ledger (LIVE) and the FP-NOBOT stale hold
            wh_loss_n: match arg("--presend-live-wh-loss") { Some(s) => pswh::wh_loss_parse(&s)?.0, None => 0 },
            wh_loss: match arg("--presend-live-wh-loss") { Some(s) => pswh::wh_loss_parse(&s)?.1, None => 0 },
            wh_mean: match arg("--presend-live-wh-loss-mode").as_deref() { None | Some("sum") => false, Some("mean") => true, Some(x) => bail!("--presend-live-wh-loss-mode {x}: sum | mean") },
            wh_kinds: match arg("--presend-live-wh-kinds").as_deref() { None | Some("all") => 3, Some("t2") => 1, Some("rearm") => 2, Some(x) => bail!("--presend-live-wh-kinds {x}: t2 | rearm | all") },
            dump_exit: match arg("--presend-live-dump-exit") { None => None, Some(s) => Some(dump_exit_parse(&s)?) },
            wh_state: arg("--presend-live-whale-state").filter(|p| !p.starts_with("--")),
            wh_learn: match arg("--presend-live-wh-learn").as_deref() { None | Some("off") => false, Some("paper") => true, Some(x) => bail!("--presend-live-wh-learn {x}: paper | off") },
            wh_split: onoff("--presend-live-wh-split", false)?,
            fpnb_stale_hold: arg_u64("--presend-fpnb-stale-hold", 0),
            m2seen_log: onoff("--presend-live-m2seen-log", false)?,
            m2seen_gate: onoff("--presend-live-m2seen-gate", false)?,
            hl_pct: match arg("--presend-live-holder-loss") { Some(s) => pshl::hl_parse(&s)?.0, None => 0.0 },
            hl_loss: match arg("--presend-live-holder-loss") { Some(s) => pshl::hl_parse(&s)?.1, None => 0 },
            hl_win: match arg("--presend-live-holder-loss") { Some(s) => pshl::hl_parse(&s)?.2, None => 0 },
            hl_state: arg("--presend-live-holder-state").filter(|p| !p.starts_with("--")),
            hl_learn: match arg("--presend-live-holder-learn").as_deref() { None | Some("off") => false, Some("paper") => true, Some(x) => bail!("--presend-live-holder-learn {x}: paper | off") },
            ledger_ctl: arg("--presend-live-ledger-control").filter(|p| !p.starts_with("--")),
            // dip38: the blocklist's launcher match (LIVE, default on with the blocklist) and the anti-bait logs (off by default)
            blocklist_launcher: onoff("--presend-live-blocklist-launcher", true)? && arg("--presend-live-blocklist").is_some(),
            insider_log: onoff("--presend-live-insider-log", false)?,
            fund_rpc: arg("--presend-live-fund-rpc").filter(|u| !u.starts_with("--")),
            fund_rps: arg_f64("--presend-live-fund-rps", psfund::FUND_RPS),
            fund_state: arg("--presend-live-fund-state").filter(|p| !p.starts_with("--")),
            family_state: arg("--presend-live-family-state").filter(|p| !p.starts_with("--")),
            shape_log: onoff("--presend-live-shape-log", false)?,
            shape_state: arg("--presend-live-shape-state").filter(|p| !p.starts_with("--")),
            // dip38 PSM12-S1 (log only; the live gate off by default)
            s1_log: onoff("--presend-live-s1-log", false)?,
            s1_live: match arg("--presend-live-s1") { Some(s) if !s.starts_with("--") => pslog36::mode_parse(&s).map_err(|e| anyhow::anyhow!("--presend-live-s1 {e}"))?, _ => 0 },
            s1_parts: match arg("--presend-live-s1-parts") { Some(s) if !s.starts_with("--") => pss1::parts_parse(&s)?, _ => pss1::P_ALL },
            // dip39 BOT DEPTH (off unless its flag; log mode by default)
            bd: None,
            bd_list: arg("--presend-live-botdepth-list").filter(|p| !p.starts_with("--")),
            bd_live: match arg("--presend-live-botdepth-mode") { Some(s) if !s.starts_with("--") => psbd::mode_parse(&s)?, _ => false },
            bd_state: arg("--presend-live-botdepth-state").filter(|p| !p.starts_with("--")),
            // dip41 the dumper ledger + the WIDE-DUMPER tier (off unless --presend-live-dumper-ledger on; the tier's mode log by default)
            dl_on: onoff("--presend-live-dumper-ledger", false)?,
            dl_state: arg("--presend-live-dumper-state").filter(|p| !p.starts_with("--")),
            wd: match arg("--presend-live-wide-dumper") { Some(s) if !s.starts_with("--") => psdl::wd_parse(&s)?, _ => psdl::WdCfg::default() },
            wd_live: match arg("--presend-live-wide-dumper-mode") { Some(s) if !s.starts_with("--") => psdl::mode_parse("--presend-live-wide-dumper-mode", &s)?, _ => false },
            qf: match arg("--presend-live-qf2") { Some(s) if !s.starts_with("--") => Some(psdl::qf_parse(&s)?), _ => None },
            qf_filt: match arg("--presend-live-qf2-filters") { Some(s) if !s.starts_with("--") => psdl::qf_filt_parse(&s)?, _ => psdl::QfFilt::default() },
            qf_live: match arg("--presend-live-qf2-mode") { Some(s) if !s.starts_with("--") => psdl::mode_parse("--presend-live-qf2-mode", &s)?, _ => false },
            wd_size: match arg("--presend-live-wide-size-sol") {
                Some(v) if !v.starts_with("--") => {
                    let x: f64 = v.parse().ok().filter(|x: &f64| x.is_finite()).with_context(|| format!("--presend-live-wide-size-sol {v}: not a number (SOL)"))?;
                    (x * 1e9).round().max(0.0) as u64
                }
                _ => spend,
            },
            // dip42 (LOG ONLY; set below)
            f2: None,
            q1: None,
            fleet: None,
            // dip43 (ps43.rs)
            c43: ps43::Cfg43::parse(argv)?,
            // dip43 B (every item off unless its flag)
            b43: ps43_b::B43Cfg::from_argv(argv)?,
            d51: ps51::D51Cfg::from_argv(argv, arg_u64("--presend-live-k", 4))?,
            // dip52 (off unless --presend-live-predl7 on)
            pd7: ps52_predl7::Pd7Cfg::from_argv(argv, &D52FLAGS, spend, cap, live)?,
            // dip58 (off unless --presend-live-pd7-grp log | live; set below: it needs the PD7 and ann switches)
            g58: ps58_pd7grp::GrpCfg::off(),
            // dip62i (set below: it needs the PD7 switch and the rival tap)
            rv62: ps62i::RvCfg::off(),
            // dip62k (set below: it needs the PD7 switch)
            v62: ps62k::VCfg::default(),
            // dip62m (set below: it needs the PD7 switch)
            m62: ps62m::MCfg::default(),
            // dip62n (set below: it needs the PD7 switch)
            hm1: pshm1::HCfg::default(),
            toolmark: ps62l::flag_parse(argv)?,
            // dip53 (off unless --presend-live-mh1 on)
            mh1: ps53_mh1::Mh1Cfg::from_argv(argv, &D53FLAGS)?,
            // dip56 (off unless --presend-live-wf1 on)
            wf1: ps56_wf1::Wf1Cfg::from_argv(argv, &D56FLAGS)?,
            wf1x: ps62_wf1::LiveCfg::from_argv(argv, &D62FLAGS, ps56_wf1::Wf1Cfg::from_argv(argv, &D56FLAGS)?.on, cap, live, arg_u64("--presend-live-max-per-sec", 20))?,
            // dip57 (off unless --presend-live-bt1 on / --presend-live-bt2 on)
            bt: ps57_bt::BtCfg::from_argv(argv, &D57FLAGS, cap, live, arg_u64("--presend-live-max-per-sec", 20))?,
            // dip61 (off unless its flags are given; filled below: it needs the BT and the re-arm settings)
            d61: ps61::V61::default(),
            // dip55 (off unless --sell-tip-lamports N / --sell-land-stats on)
            sell55: ps55_sell::SellCfg::from_argv(argv, &D55SFLAGS)?,
            // dip55 (off unless --presend-live-mh1-live-allow on)
            mh1x: ps55_mh1::LiveCfg::from_argv(argv, &D55FLAGS, ps53_mh1::Mh1Cfg::from_argv(argv, &D53FLAGS)?.on, cap, live, arg_u64("--presend-live-max-per-sec", 20))?,
            // dip43 C2 (set below)
            g43: None,
            // dip46 (every item off unless its flag)
            p46: psprobe46::Cfg46::parse(argv)?,
            // dip47 (log only)
            grpsign: onoff(psgrp47::FLAG, false)?,
            rearm_cap47: match arg("--presend-rearm-max-per-mint") { None => 0, Some(v) => v.parse::<u32>().ok().filter(|n| *n <= 10)
                .with_context(|| format!("--presend-rearm-max-per-mint {v}: re-arm fills per mint 0..10 (0 = no cap)"))? },
            pause47: match arg("--presend-live-pause-window") { None => ([(0, 0); 4], 0),
                Some(v) => psctl47::pause_parse(&v).map_err(|e| anyhow::anyhow!("--presend-live-pause-window {v}: {e} (\"HH:MM-HH:MM[,HH:MM-HH:MM]\" in PKT = UTC+5; 23:00-02:00 crosses midnight)"))? },
            rearm_fleet: match arg(psrfleet47::FLAG) { None => None, Some(v) => Some(psrfleet47::spec_parse(&v).map_err(|e| anyhow::anyhow!("{} {e}", psrfleet47::FLAG))?) },
            rearm_fleet_live: match arg(psrfleet47::FLAG_MODE).as_deref() { None | Some("log") => false, Some("live") => true, Some(x) => bail!("{} {x}: log | live", psrfleet47::FLAG_MODE) },
            funder_log: onoff("--presend-live-funder-log", false)?,
            flow_log: onoff(psflow48::FLAG, false)?,
            fresh_skip: match arg("--presend-live-fresh-skip") { None => None, Some(v) => Some(psctl47::fresh_parse(&v).map_err(|e| anyhow::anyhow!("--presend-live-fresh-skip {e}"))?) },
            rival_gate: match arg(psrival49::FLAG) { None => None, Some(v) => Some(psrival49::spec_parse(&v).map_err(|e| anyhow::anyhow!("{} {e}", psrival49::FLAG))?) },
            rival_live: match arg(psrival49::FLAG_MODE).as_deref() { None | Some("log") => false, Some("live") => true, Some(x) => bail!("{} {x}: log | live", psrival49::FLAG_MODE) },
            rival_slots: match arg(psrival49::FLAG_SLOTS) { None => 20, Some(v) => v.parse::<u64>().ok().filter(|n| (1..=60).contains(n)).with_context(|| format!("{} {v}: slots 1..60", psrival49::FLAG_SLOTS))? },
            devage_rpc: arg(psrival49::FLAG_RPC).filter(|u| !u.starts_with("--")),
            devage_payer: match arg("--presend-live-devage-fallback").as_deref() { None | Some("payer") => true, Some("none") => false, Some(x) => bail!("--presend-live-devage-fallback {x}: payer | none") },
            fresh_ra_f1: match arg(psrival49::FLAG_RADEF).as_deref() { None | Some("f3") => false, Some("f1") => true, Some(x) => bail!("{} {x}: f1 | f3", psrival49::FLAG_RADEF) },
            fresh_live: match arg("--presend-live-fresh-skip-mode").as_deref() { None | Some("log") => false, Some("live") => true, Some(x) => bail!("--presend-live-fresh-skip-mode {x}: log | live") },
            funder_rpc: arg("--presend-live-funder-rpc").filter(|u| !u.starts_with("--")),
            funder_rps: match arg("--presend-live-funder-rps") { None => 15, Some(v) => v.parse::<u32>().ok().filter(|n| (1..=40).contains(n))
                .with_context(|| format!("--presend-live-funder-rps {v}: RPC calls per second 1..40 (default 15)"))? },
            limits47: serde_json::json!({"max_sol": arg("--max-sol"), "kill_switch_sol": arg("--max-loss-sol"), "profit_lock": {"min_sol": arg("--profit-lock-min-sol"), "frac": arg("--profit-lock-frac")}}),
            size_cap: if live { cap.min(2_000_000_000) } else { 2_000_000_000 },
            rx62: ps62f::Rx::default(),
        };
        // dip47: the hold clocks it reads are kept only with the annotations on
        if has(psrival49::FLAG_RPC) && c.devage_rpc.is_none() { bail!("{} needs a URL (${{VAR}} expanded)", psrival49::FLAG_RPC); }
        if c.rival_gate.is_none() { if let Some(f) = [psrival49::FLAG_MODE, psrival49::FLAG_SLOTS, psrival49::FLAG_RPC, "--presend-live-devage-fallback"].iter().find(|f| has(f)) { bail!("{f} needs {} R0:R2:AGE_H", psrival49::FLAG); } }
        if has(psrival49::FLAG_RADEF) && c.fresh_skip.is_none() { bail!("{} needs --presend-live-fresh-skip T2PCT:RAPCT", psrival49::FLAG_RADEF); }
        if has("--presend-live-fresh-skip-mode") && c.fresh_skip.is_none() { bail!("--presend-live-fresh-skip-mode needs --presend-live-fresh-skip T2PCT:RAPCT"); }
        if c.fresh_skip.is_some() && !c.f3_log { bail!("--presend-live-fresh-skip needs --presend-live-f3-log (the fresh-holders metric it acts on is computed there)"); }
        if has(psrfleet47::FLAG_MODE) && c.rearm_fleet.is_none() { bail!("{} needs {} N:SLOTS", psrfleet47::FLAG_MODE, psrfleet47::FLAG); }
        if !c.funder_log { if let Some(f) = ["--presend-live-funder-rpc", "--presend-live-funder-rps"].iter().find(|f| has(f)) { bail!("{f} needs --presend-live-funder-log on"); } }
        if has("--presend-live-funder-rpc") && c.funder_rpc.is_none() { bail!("--presend-live-funder-rpc needs a URL"); }
        c.g58 = ps58_pd7grp::GrpCfg::from_argv(argv, &D58FLAGS, c.pd7.on, c.ann)?;
        c.rv62 = ps62i::RvCfg::from_argv(argv, &D62IFLAGS, c.pd7.on, c.rival_gate.is_some())?;
        c.v62 = ps62k::VCfg::from_argv(argv, &D62KFLAGS, c.pd7.on, cap, live)?;
        c.m62 = ps62m::MCfg::from_argv(argv, &D62MFLAGS, c.pd7.on, cap, live)?;
        c.hm1 = pshm1::HCfg::from_argv(argv, &D62NFLAGS, c.pd7.on, cap, live)?;
        if c.grpsign && !c.ann { bail!("{} on needs --presend-live-ann on (the hold clocks are kept only with it)", psgrp47::FLAG); }
        // dip43: the true balances and the fan-out come from dip35's fam read at the arm (verifier 11-10: the feeds carry no plain transfers)
        if (c.c43.tbal || c.c43.fanout.is_some()) && !c.fam_log { bail!("--presend-live-tbal / --presend-live-cascade / --presend-live-fanout need --presend-live-fam-log (its RPC read at the arm is their source)"); }
        if c.c43.fp_strict.is_some() && !c.fpnb_log { bail!("--presend-live-fpnb-strict needs --presend-fpnb-log on (the score it thresholds)"); }
        // dip42 FAM2 + Q1 (both LOG ONLY; off unless their switch): every value given; the parameters need their switch
        for f in F2FLAGS.iter().chain(Q1FLAGS.iter()) { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        let f2_on = onoff("--presend-live-fam2", false)?;
        if !f2_on { if let Some(f) = F2FLAGS[1..].iter().find(|f| has(f)) { bail!("{f} needs --presend-live-fam2 on"); } }
        let f2_wallets = match arg("--presend-live-fam2-wallets") { Some(s) => psfam2::wallets_parse(&s)?, None => psfam2::default_wallets() };
        if f2_on {
            if has("--presend-live-fam2-slots") && arg_u64_opt("--presend-live-fam2-slots").is_none() { bail!("--presend-live-fam2-slots N: a whole number of slots"); }
            let slots = arg_u64("--presend-live-fam2-slots", psfam2::F2_SLOTS);
            if !(1..=psfam2::F2_SLOTS_MAX).contains(&slots) { bail!("--presend-live-fam2-slots must be 1..{} slots", psfam2::F2_SLOTS_MAX); }
            c.f2 = Some(psfam2::F2Cfg { wallets: f2_wallets.clone(), slots });
        }
        let q1_on = onoff("--q1-log", false)?;
        if !q1_on { if let Some(f) = Q1FLAGS[1..].iter().find(|f| has(f)) { bail!("{f} needs --q1-log on"); } }
        if q1_on {
            let bots = arg("--q1-bots").context("--q1-log on needs --q1-bots FILE (the bot registry / a list of bot wallets: \"quiet\" = none of them on the token)")?;
            for f in ["--q1-bot-slots", "--q1-dip-slots", "--q1-fresh-max", "--q1-gap-slots"] { if has(f) && arg_u64_opt(f).is_none() { bail!("{f}: a whole number"); } }
            for f in ["--q1-min-sol", "--q1-size-sol", "--q1-fresh-hours"] { if has(f) && !arg(f).is_some_and(|v| v.parse::<f64>().is_ok_and(|x| x.is_finite())) { bail!("{f}: a number"); } }
            let (min_sol, size, hours) = (arg_f64("--q1-min-sol", 0.5), arg_f64("--q1-size-sol", 0.5), arg_f64("--q1-fresh-hours", 48.0));
            let age = match arg("--q1-age-slots") { Some(s) => psq1::age_parse(&s)?, None => (3, 80) };
            let (bot_slots, dip_slots, fresh_max, gap) = (arg_u64("--q1-bot-slots", 100), arg_u64("--q1-dip-slots", 200), arg_u64("--q1-fresh-max", 2), arg_u64("--q1-gap-slots", 30));
            if !(min_sol >= 0.01 && min_sol <= 100.0) { bail!("--q1-min-sol must be 0.01..100 SOL"); }
            if !(size >= 0.01 && size <= 10.0) { bail!("--q1-size-sol must be 0.01..10 SOL (the paper trade's size)"); }
            if !(hours >= 1.0 && hours <= 240.0) { bail!("--q1-fresh-hours must be 1..240 hours (a wallet idle that long is forgotten)"); }
            if !(1..=psq1::Q1_FREQ_AGE).contains(&bot_slots) || !(1..=psq1::Q1_FREQ_AGE).contains(&dip_slots) { bail!("--q1-bot-slots / --q1-dip-slots must be 1..{} slots", psq1::Q1_FREQ_AGE); }
            if fresh_max as usize > psq1::Q1_K - 2 { bail!("--q1-fresh-max must be 0..{} earlier tokens", psq1::Q1_K - 2); }
            if gap > 100_000 { bail!("--q1-gap-slots must be 0..100000 slots"); }
            c.q1 = Some(psq1::Q1Cfg { min_sol: (min_sol * 1e9).round() as u64, age, bot_slots, dip_slots, fresh_max: fresh_max as u32, gap, size: (size * 1e9).round() as u64,
                fresh_ns: (hours * 3.6e12).round() as u64, bots, state: arg("--q1-fresh-state"), fam: f2_wallets });
        }
        // dip45 FLEET SIGNAL (LOG ONLY; off unless --presend-live-fleet-log on); the signature file needs the switch
        for f in F45FLAGS { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        if onoff("--presend-live-fleet-log", false)? {
            let sig = arg("--presend-live-fleet-sig");
            if let Some(p) = &sig { ps45_fleet::Sig::parse(&std::fs::read(p).map_err(|e| anyhow::anyhow!("--presend-live-fleet-sig {p}: {e}"))?).map_err(|e| anyhow::anyhow!("--presend-live-fleet-sig {p}: {e}"))?; }
            c.fleet = Some(ps45_fleet::FleetCfg { sig });
        } else if has("--presend-live-fleet-sig") { bail!("--presend-live-fleet-sig needs --presend-live-fleet-log on"); }
        // dip47: the re-arm fleet rule reads the fleet detector
        if c.rearm_fleet.is_some() && c.fleet.is_none() { bail!("{} needs --presend-live-fleet-log on (the fleet detector it reads); without it the rule would withhold every re-arm try", psrfleet47::FLAG); }
        if c.rearm_fleet.is_some() && !c.rearm.on { bail!("{} needs --presend-live-rearm on (it gates re-arm windows only)", psrfleet47::FLAG); }
        // dip41: every value given; the state / the tier's flags need the ledger
        for f in DLFLAGS { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        if !c.dl_on { if let Some(f) = DLFLAGS[1..].iter().find(|f| has(f)) { bail!("{f} needs --presend-live-dumper-ledger on"); } }
        if c.qf.is_none() { if let Some(f) = DLFLAGS[6..].iter().find(|f| has(f)) { bail!("{f} needs --presend-live-qf2 N:SCORE[:WIN]"); } }
        // dip39 BOT DEPTH: every value given; the list source needs MIN:SLOTS and the list, the organic one refuses them; each source's flags
        // need it; the mode needs a gate
        for f in BDFLAGS { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        let organic = match arg("--presend-live-botdepth-source").as_deref() { None | Some("list") => false, Some("organic") => true,
            Some(x) => bail!("--presend-live-botdepth-source {x}: list | organic") };
        if organic {
            if let Some(f) = ["--presend-live-botdepth", "--presend-live-botdepth-list"].iter().find(|f| has(f)) {
                bail!("{f} is the list source's: --presend-live-botdepth-source organic uses --presend-live-botdepth-organic DMIN:QMIN");
            }
            c.bd = Some(psbd::Gate::Org(match arg("--presend-live-botdepth-organic") { Some(s) => psbd::org_parse(&s)?, None => psbd::OrgCfg::default() }));
        } else {
            if let Some(f) = ["--presend-live-botdepth-organic", "--presend-live-botdepth-state"].iter().find(|f| has(f)) { bail!("{f} needs --presend-live-botdepth-source organic"); }
            if let Some(s) = arg("--presend-live-botdepth") { let (min, slots) = psbd::spec_parse(&s)?; c.bd = Some(psbd::Gate::List { min, slots }); }
            if c.bd.is_none() { if let Some(f) = ["--presend-live-botdepth-list", "--presend-live-botdepth-mode"].iter().find(|f| has(f)) { bail!("{f} needs --presend-live-botdepth MIN:SLOTS"); } }
            if c.bd.is_some() && c.bd_list.is_none() { bail!("--presend-live-botdepth needs --presend-live-botdepth-list FILE (the listed bot wallets)"); }
        }
        // dip38 PSM12-S1: every value given; the live gate and the parts need the log; the log needs the whale ledger (its history)
        for f in S1FLAGS { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        if c.s1_live != 0 && !c.s1_log { bail!("--presend-live-s1 needs --presend-live-s1-log on (the verdict it acts on)"); }
        if has("--presend-live-s1-parts") && !c.s1_log { bail!("--presend-live-s1-parts needs --presend-live-s1-log on"); }
        if c.s1_log && !c.wh_on() { bail!("--presend-live-s1-log on needs --presend-live-wh-loss N:SOL (S1 reads the whale / dumper ledger's history)"); }
        // dip38: every value given; the blocklist's launcher match needs the blocklist, the resolver's / ledgers' parameters their log
        for f in D38FLAGS { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        if has("--presend-live-blocklist-launcher") && arg("--presend-live-blocklist").is_none() { bail!("--presend-live-blocklist-launcher needs --presend-live-blocklist PATH"); }
        if !c.insider_log { if let Some(f) = D38FLAGS[2..6].iter().find(|f| has(f)) { bail!("{f} needs --presend-live-insider-log on"); } }
        if has("--presend-live-shape-state") && !c.shape_log { bail!("--presend-live-shape-state needs --presend-live-shape-log on"); }
        if let Some(v) = arg("--presend-live-fund-rps") { if !v.parse::<f64>().is_ok_and(|x| x > 0.0 && x <= 50.0) { bail!("--presend-live-fund-rps must be in (0, 50] calls per second"); } }
        for f in HLFLAGS { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        if !c.hl_on() { if let Some(f) = HLFLAGS[1..3].iter().find(|f| has(f)) { bail!("{f} needs --presend-live-holder-loss PCT:SOL:WIN"); } }
        if c.ledger_ctl.is_some() && !c.hl_on() && !c.wh_on() && c.bd.is_none() && !c.dl_on { bail!("--presend-live-ledger-control needs --presend-live-wh-loss, --presend-live-holder-loss, --presend-live-botdepth or --presend-live-dumper-ledger (what it switches)"); }
        // dip37: the ledger's flags need a value and the rule; the stale hold needs the live gate
        for f in WHFLAGS { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        if !c.wh_on() { if let Some(f) = WHFLAGS[1..].iter().find(|f| has(f)) { bail!("{f} needs --presend-live-wh-loss N:SOL"); } }
        if has("--presend-fpnb-stale-hold") && arg("--presend-fpnb-stale-hold").is_none_or(|v| v.parse::<u64>().is_err()) { bail!("--presend-fpnb-stale-hold N: a whole number of slots (0 = off)"); }
        if c.fpnb_stale_hold > 20 { bail!("--presend-fpnb-stale-hold must be 0 (off) or 1..20 slots"); }
        if c.fpnb_stale_hold > 0 && c.fpnb_live == 0 && c.fpnb_control.is_none() { bail!("--presend-fpnb-stale-hold needs the FP-NOBOT live gate (--presend-fpnb-live / --presend-fpnb-control)"); }
        if has("--presend-live-fam-rpc") && c.fam_rpc.is_none() { bail!("--presend-live-fam-rpc needs a URL ({}VAR{} expanded from the environment)", "${", "}"); }
        if (has("--presend-live-fam-thr") || has("--presend-live-fam-rpc")) && !c.fam_log { bail!("--presend-live-fam-thr / --presend-live-fam-rpc need --presend-live-fam-log"); }
        // dip36: the FP-NOBOT paths need a value and the log on; the log needs the bot list
        for f in ["--presend-fpnb-bots", "--presend-fpnb-preload"] {
            if has(f) && arg(f).is_none_or(|p| p.starts_with("--")) { bail!("{f} needs a path"); }
            if has(f) && !c.fpnb_log { bail!("{f} needs --presend-fpnb-log on"); }
        }
        if has("--presend-live-blocklist") && c.blocklist.is_none() { bail!("--presend-live-blocklist needs a path"); }
        if has("--presend-live-blocklist-pct") && c.blocklist.is_none() { bail!("--presend-live-blocklist-pct needs --presend-live-blocklist PATH"); }
        if has("--presend-live-blocklist-send") && c.blocklist.is_none() { bail!("--presend-live-blocklist-send needs --presend-live-blocklist PATH"); }
        if !(c.blocklist_pct > 0.0 && c.blocklist_pct <= 100.0) { bail!("--presend-live-blocklist-pct must be in (0, 100] (% of supply)"); }
        if has("--presend-skip2-seed") && c.skip2_seed.is_none() { bail!("--presend-skip2-seed needs a path"); }
        if has("--presend-fpnb-control") && c.fpnb_control.is_none() { bail!("--presend-fpnb-control needs a path"); }
        if has("--presend-fpnb-live") && arg("--presend-fpnb-live").is_none_or(|v| v.starts_with("--")) { bail!("--presend-fpnb-live needs t2,rearm | t2 | rearm | off"); }
        if (c.fpnb_live != 0 || c.fpnb_control.is_some()) && !c.fpnb_log { bail!("--presend-fpnb-live / --presend-fpnb-control need --presend-fpnb-log on (the scores they act on)"); }
        if c.skip2_log && !c.fpnb_log { bail!("--presend-skip2-log on needs --presend-fpnb-log on (it reuses FP-NOBOT's per-send inputs)"); }
        if c.skip2_seed.is_some() && !c.skip2_log { bail!("--presend-skip2-seed needs --presend-skip2-log on"); }
        if has("--presend-skip2-live") && arg("--presend-skip2-live").is_none_or(|v| v.starts_with("--")) { bail!("--presend-skip2-live needs t2,rearm | t2 | rearm | off"); }
        if c.skip2_live != 0 && !c.skip2_log { bail!("--presend-skip2-live needs --presend-skip2-log on (the verdict it acts on)"); }
        if c.fpnb_log && c.fpnb_bots.is_none() { bail!("--presend-fpnb-log on needs --presend-fpnb-bots FILE (the follower-bot list)"); }
        c.check(live, cap)?;
        // dip43 C2 snipe-guard (off unless --presend-live-guard deadline | holders)
        c.g43 = ps43_guard::G43::from_flags(&|f| has(f), &|f| arg(f))?;
        // dip43 merge: the holder floors come only from the true-balance book (A3); without it every try would sign the deadline only
        if c.g43.as_ref().is_some_and(|g| g.mode == ps43_guard::Mode::Holders) && !c.c43.tbal {
            bail!("--presend-live-guard holders needs --presend-live-tbal on (and --presend-live-fam-log): the floors come from the true-balance book");
        }
        // dip46: an A/B of a filter that is off is refused
        psprobe46::check(&c)?;
        // dip61: the BT timing / per-kind tries and fees (off unless its flags are given)
        c.d61 = ps61::V61::from_argv(argv, c.bt.any(), c.rearm.on, c.bt.cu_price)?;
        c.bt.t61 = c.d61;
        // dip62f: the re-arm exit's start flags (off: nothing)
        c.rx62 = ps62f::Rx::from_argv(argv, c.rearm.on)?;
        Ok(Some(c))
    }

    /// dip37 FEE A/B's flags. Refused: a value missing / not a whole number / not on|off / not arm|hour, a parameter without
    /// --presend-live-fee-ab on, the A/B on without arm B's CU price, an unknown leader client; the ranges in check()
    fn fab_from(has: &dyn Fn(&str) -> bool, arg: &dyn Fn(&str) -> Option<String>, arg_u64_opt: &dyn Fn(&str) -> Option<u64>,
                onoff: &dyn Fn(&str, bool) -> Result<bool>) -> Result<psfeeab::FeeAbCfg> {
        for f in FABFLAGS { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        let on = onoff("--presend-live-fee-ab", false)?;
        if !on {
            if let Some(f) = FABFLAGS[1..].iter().find(|f| has(f)) { bail!("{f} needs --presend-live-fee-ab on"); }
            return Ok(psfeeab::FeeAbCfg::default());
        }
        for f in &FABFLAGS[1..4] {
            if let Some(v) = arg(f) { if v.parse::<u64>().is_err() { bail!("{f} {v}: not a whole number"); } }
        }
        let cu_price = arg_u64_opt("--presend-live-ab-cu-price-micro").context("--presend-live-fee-ab on needs --presend-live-ab-cu-price-micro N (arm B's CU price)")?;
        let cu_limit = arg_u64_opt("--presend-live-ab-cu-limit").map(|x| x.min(u32::MAX as u64) as u32);
        let tip = arg_u64_opt("--presend-live-ab-tip-lamports");
        let clients = match arg("--presend-live-ab-clients") { Some(s) => psfeeab::clients_parse(&s)?, None => psfeeab::FeeAbCfg::default().clients };
        let split = match arg("--presend-live-ab-split").as_deref() {
            None | Some("arm") => psfeeab::Split::Arm,
            Some("hour") => psfeeab::Split::Hour,
            Some(x) => bail!("--presend-live-ab-split {x}: arm | hour"),
        };
        Ok(psfeeab::FeeAbCfg { on, split, cu_price, cu_limit, tip, clients })
    }

    /// dip26 RE-ARM's flags. Refused: a value missing or not a number / not on|off / not N:M, a parameter without --presend-live-rearm
    /// on, the R5 skip without the QUIET arm rule (--presend-live-quiet-skip on: its whale history, cohort and follower-bot lists), the
    /// re-arm with --presend-live-one-position off (never two positions at once); the ranges and the per-buy cap in check()
    #[allow(clippy::too_many_arguments)]
    fn rearm_from(has: &dyn Fn(&str) -> bool, arg: &dyn Fn(&str) -> Option<String>, arg_u64: &dyn Fn(&str, u64) -> u64, arg_f64: &dyn Fn(&str, f64) -> f64,
                  onoff: &dyn Fn(&str, bool) -> Result<bool>, spend: u64, quiet_skip: bool, one_position: bool) -> Result<RearmCfg> {
        for f in RFLAGS { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        let on = onoff("--presend-live-rearm", false)?;
        if !on { if let Some(f) = RFLAGS[1..].iter().find(|f| has(f)) { bail!("{f} needs --presend-live-rearm on"); } }
        if let Some(v) = arg("--presend-live-rearm-size-sol") { if !v.parse::<f64>().is_ok_and(|x| x.is_finite()) { bail!("--presend-live-rearm-size-sol {v}: not a number (SOL)"); } }
        if let Some(v) = arg("--presend-live-rearm-gap-slots") { if v.parse::<u64>().is_err() { bail!("--presend-live-rearm-gap-slots {v}: not a whole number of slots"); } }
        let size = match arg("--presend-live-rearm-size-sol") { Some(_) => (arg_f64("--presend-live-rearm-size-sol", 0.0) * 1e9).round().max(0.0) as u64, None => spend };
        let stop = match arg("--presend-live-rearm-quiet-stop") {
            Some(s) => pq::QStop::parse(&s).map_err(|e| anyhow::anyhow!("--presend-live-rearm-quiet-stop {e}"))?,
            None => pq::QStop { n: 6, m: 2 },
        };
        let r5_skip = onoff("--presend-live-rearm-r5-skip", false)?;
        if on && r5_skip && !quiet_skip {
            bail!("--presend-live-rearm-r5-skip on needs --presend-live-quiet-skip on (the QUIET arm rule's whale dump history, cohort and follower-bot lists)");
        }
        if on && !one_position { bail!("REFUSED: --presend-live-rearm on needs --presend-live-one-position on (never two positions at once)"); }
        Ok(RearmCfg { on, spend: size, gap: arg_u64("--presend-live-rearm-gap-slots", 20), stop, r5_skip })
    }

    /// dip20 QUIET's flags (refused: a bad N:M, a skip parameter without --presend-live-quiet-skip on, the skip without its
    /// follower-bot list, values out of range)
    fn quiet_from(has: &dyn Fn(&str) -> bool, arg: &dyn Fn(&str) -> Option<String>, arg_f64: &dyn Fn(&str, f64) -> f64, onoff: &dyn Fn(&str, bool) -> Result<bool>) -> Result<QuietCfg> {
        let d = QuietCfg::default();
        let stop = match arg("--presend-live-quiet-stop") {
            Some(s) => Some(pq::QStop::parse(&s).map_err(|e| anyhow::anyhow!("--presend-live-quiet-stop {e}"))?),
            None if has("--presend-live-quiet-stop") => bail!("--presend-live-quiet-stop needs N:M (e.g. 6:2)"),
            None => None,
        };
        let skip = onoff("--presend-live-quiet-skip", false)?;
        if !skip {
            if let Some(f) = QFLAGS[2..].iter().find(|f| has(f)) { bail!("{f} needs --presend-live-quiet-skip on"); }
        }
        let q = QuietCfg { stop, skip, hist_h: arg_f64("--presend-live-quiet-hist-h", d.hist_h), fol: arg_f64("--presend-live-quiet-fol", d.fol),
            warmup_min: arg_f64("--presend-live-quiet-warmup-min", d.warmup_min), fbots: arg("--presend-live-fbots"), preload: arg("--presend-live-quiet-preload"),
            state: arg("--presend-live-quiet-state"), state_max_gap_min: arg_f64("--presend-live-quiet-state-max-gap-min", d.state_max_gap_min),
            book: arg("--presend-live-quiet-book") };
        if has("--presend-live-quiet-state") && q.state.as_deref().is_none_or(|p| p.starts_with("--")) { bail!("--presend-live-quiet-state needs a path"); }
        if has("--presend-live-quiet-book") && q.book.as_deref().is_none_or(|p| p.starts_with("--")) { bail!("--presend-live-quiet-book needs a path"); }
        if has("--presend-live-quiet-state-max-gap-min") && q.state.is_none() && q.book.is_none() {
            bail!("--presend-live-quiet-state-max-gap-min needs --presend-live-quiet-state FILE or --presend-live-quiet-book FILE");
        }
        if !(q.state_max_gap_min >= 0.0 && q.state_max_gap_min <= 1440.0) { bail!("--presend-live-quiet-state-max-gap-min must be 0..1440"); }
        if q.skip && q.fbots.is_none() { bail!("--presend-live-quiet-skip on needs --presend-live-fbots FILE (the follower-bot list, e.g. /root/dip/fbots_frozen.json)"); }
        if !(q.hist_h > 0.0 && q.hist_h <= 48.0) { bail!("--presend-live-quiet-hist-h must be in (0, 48] hours"); }
        if !(q.fol > 0.0 && q.fol <= 100.0) { bail!("--presend-live-quiet-fol must be in (0, 100]"); }
        if !(q.warmup_min >= 0.0 && q.warmup_min <= 1440.0) { bail!("--presend-live-quiet-warmup-min must be 0..1440"); }
        if has("--presend-live-quiet-preload") && q.preload.as_deref().is_none_or(|p| p.starts_with("--")) { bail!("--presend-live-quiet-preload needs a path"); }
        if has("--presend-live-fbots") && q.fbots.as_deref().is_none_or(|p| p.starts_with("--")) { bail!("--presend-live-fbots needs a path"); }
        Ok(q)
    }

    /// the ranges (pure: unit-tested)
    pub fn check(&self, live: bool, cap: u64) -> Result<()> {
        if self.spend == 0 || self.spend > 2_000_000_000 { bail!("--presend-live-size-sol must be in (0, 2]"); }
        if live && self.spend > cap { bail!("REFUSED: --presend-live-size-sol {:.3} exceeds --max-sol (the per-buy cap)", self.spend as f64 / 1e9); }
        if !(1..=20).contains(&self.k) { bail!("--presend-live-k must be 1..20 attempts per slot"); }
        if !(self.drop > 0.0 && self.drop <= 0.5) { bail!("--presend-live-drop must be in (0, 0.5]"); }
        if !(1..=8).contains(&self.deadline_slots) { bail!("--presend-live-deadline-slots must be 1..8"); }
        if !(20_000..=400_000).contains(&self.cu_limit) { bail!("--presend-live-cu-limit must be 20000..400000"); }
        // dip37: arm B's ranges (off: nothing)
        self.fab.check()?;
        if self.cu_price > 1_000_000 { bail!("--presend-live-cu-price-micro above 1,000,000 (a failed attempt would cost > 0.0001 SOL in priority): refusing"); }
        if self.tip.is_some_and(|t| t > 10_000_000) { bail!("--presend-live-tip-lamports above 0.01 SOL: refusing"); }
        if !(1..=200).contains(&self.max_per_sec) || !(1..=200).contains(&self.path_max_per_sec) { bail!("--presend-live-max-per-sec / --presend-live-path-max-per-sec must be 1..200"); }
        // dip24: --presend-live-max-fills any N (0 = unlimited); the fee budget is per rolling 24 h, (0, 100] SOL
        if self.fee_budget == 0 || self.fee_budget > 100_000_000_000 { bail!("--presend-live-fee-budget-sol must be in (0, 100] SOL per rolling 24 h"); }
        if self.exit_ms != 0 && !(50..=10_000).contains(&self.exit_ms) { bail!("--presend-live-exit-ms must be 0 (off) or 50..10000"); }
        // dip27: the lone-whale window within the recent buys a token keeps
        if self.lone_whale_slots > pl::RB_SLOTS { bail!("--presend-live-lone-whale-slots must be 0 (off) or 1..{}", pl::RB_SLOTS); }
        // dip28: the deeper limit is deeper than the normal one; the holds state needs the clocks (the annotations)
        if self.deep_drop != 0.0 && !(self.deep_drop > self.drop && self.deep_drop <= 0.5) { bail!("--presend-live-deep-drop must be 0 (off) or in ({}, 0.5] (deeper than --presend-live-drop)", self.drop); }
        if self.q3a_live && !(self.quiet_v2_log && self.quiet.skip) { bail!("--presend-live-quiet3a on needs --presend-live-quiet-v2-log and the QUIET skip (its inputs)"); }
        if !self.tag_wallets.is_empty() && !self.f3_log { bail!("--presend-live-tag-wallets needs --presend-live-f3-log (log-only fields)"); }
        if self.cr_earn > 0.0 && self.cr_loss == 0 { bail!("--presend-live-cr-earn-log needs --presend-live-cr-loss (it credits the loss ledger's blocked creators)"); }
        if self.cr_log && !self.cr_on() { bail!("--presend-live-cr-log on needs --presend-live-cr-loss or --presend-live-cr-unfollowed (the rule it logs)"); }
        if self.cr_state.is_some() && !self.cr_on() { bail!("--presend-live-creator-state needs --presend-live-cr-unfollowed or --presend-live-cr-loss (the histories are kept only with the gate)"); }
        if !(self.fam_thr > 0.0 && self.fam_thr <= 100.0) { bail!("--presend-live-fam-thr must be in (0, 100] (% of supply)"); }
        if self.holds_state.is_some() && !self.ann { bail!("--presend-live-holds-state needs --presend-live-ann on (the hold clocks are kept only with it)"); }
        // dip41: the wide windows' size as the pre-send size (and within the per-buy cap)
        if self.dl_on {
            if self.wd_size == 0 || self.wd_size > 2_000_000_000 { bail!("--presend-live-wide-size-sol must be in (0, 2]"); }
            if live && self.wd_size > cap { bail!("REFUSED: --presend-live-wide-size-sol {:.3} exceeds --max-sol (the per-buy cap)", self.wd_size as f64 / 1e9); }
        }
        // dip26 RE-ARM: its size as the pre-send size (and within the per-buy cap), its window length
        if self.rearm.on {
            if self.rearm.spend == 0 || self.rearm.spend > 2_000_000_000 { bail!("--presend-live-rearm-size-sol must be in (0, 2]"); }
            if live && self.rearm.spend > cap { bail!("REFUSED: --presend-live-rearm-size-sol {:.3} exceeds --max-sol (the per-buy cap)", self.rearm.spend as f64 / 1e9); }
            if !(1..=60).contains(&self.rearm.gap) { bail!("--presend-live-rearm-gap-slots must be 1..60 (the window's last slot = dump + 3 + G)"); }
        }
        Ok(())
    }

    /// a failed attempt's fee: 5,000 base + CU limit x price (the priority fee is charged on the limit)
    pub fn fail_fee(&self) -> u64 { 5_000 + (self.cu_limit as u64 * self.cu_price).div_ceil(1_000_000) }

    pub fn json(&self) -> serde_json::Value {
        let mut j = serde_json::json!({"dry": self.dry, "spend": self.spend, "k": self.k, "drop": self.drop, "deadline_slots": self.deadline_slots, "cu_limit": self.cu_limit,
            "cu_price": self.cu_price, "tip": self.tip, "routes": self.routes, "max_per_sec": self.max_per_sec, "path_max_per_sec": self.path_max_per_sec,
            "max_fills": self.max_fills, "fee_budget": self.fee_budget, "create_slot": self.create_slot, "one_position": self.one_position, "min_age_slots": self.min_age_slots,
            "whale_pct": self.whale_pct, "window_slots": self.window_slots, "live_ms": self.live_ms, "exit_slots": self.exit_slots, "exit_ms": self.exit_ms, "tp": self.tp, "sl": self.sl,
            "fail_fee": self.fail_fee(), "margin_ms": MARGIN_MS, "whale_sell_ms": WHALE_SELL_MS});
        if self.d51.front.is_some() { j["d51"] = self.d51.json(); }   // dip51: only when on (the no-flag records stay dip49c's)
        if self.pd7.on { j["predl7"] = self.pd7.json(); }             // dip52: only when on (the no-flag records stay dip51b's)
        if self.g58.on() { j["pd7_grp"] = self.g58.json(); }          // dip58: only when on (the no-flag records stay dip57's)
        if self.rv62.on { j["pd7_rival"] = self.rv62.json(); }        // dip62i: only when on (the no-flag records stay dip62h's)
        if self.v62.on() { j["pd7v"] = self.v62.json(); }             // dip62k: only when on (the no-flag records stay dip62j's)
        if self.toolmark { j["toolmark"] = "log".into(); }            // dip62l: only when on (the no-flag records stay dip62k's)
        if self.hm1.on() { j["dip62n"] = self.hm1.json(); }          // dip62n: only when on (the no-flag records stay dip62m's)
        if self.m62.on() { j["dip62m"] = self.m62.json(); }           // dip62m: only when on (the no-flag records stay dip62l's)
        if self.mh1.on { j["mh1"] = self.mh1.json(); }                // dip53: only when on
        if self.mh1x.allow { j["mh1_live"] = self.mh1x.json(); }      // dip55: only with the interlock
        if self.sell55.on() { j["sell55"] = self.sell55.json(); }     // dip55: only with a sell flag
        if self.wf1.on { j["wf1"] = self.wf1.json(); }                // dip56: only when on
        if self.wf1x.allow { j["wf1_live"] = self.wf1x.json(); }       // dip62: only with the interlock
        if self.bt.any() { j["bt"] = self.bt.json(); }                // dip57: only when on
        // dip20: only when a QUIET flag is on (flags off: dip19's record)
        if self.quiet.on() { j["quiet"] = self.quiet.json(); }
        // dip23: only with the v2 log flag
        if self.quiet_v2_log { j["quiet_v2_log"] = true.into(); }
        // dip26: only with the re-arm on (off: dip25's record)
        if self.rearm.on { j["rearm"] = self.rearm.json(); }
        // dip27: only when on (off: dip26's record)
        if self.lone_whale_slots > 0 { j["lone_whale_slots"] = self.lone_whale_slots.into(); }
        if self.ann { j["ann"] = true.into(); }
        // dip31: only when on (off: dip30's record)
        if self.breaker.on() { j["breaker"] = self.breaker.spec().into(); }
        // dip32: only when on (off: dip31's record)
        if let Some((k, h)) = self.cr_unf { j["cr_unfollowed"] = format!("{k}:{}", h / 3_600_000_000_000).into(); }
        if self.cr_loss > 0 { j["cr_loss"] = format!("{}:{}", self.cr_loss_n, self.cr_loss as f64 / 1e9).into(); }
        if let Some(p) = &self.cr_state { j["creator_state"] = p.clone().into(); }
        if self.cr_log { j["cr_log"] = true.into(); }
        if self.f3_log { j["f3_log"] = true.into(); }
        if self.q3a_live { j["quiet3a"] = true.into(); }
        if self.exit_ms > 0 { j["exact_exit"] = self.exact_exit.into(); }
        // dip34: only when on (off: dip33's record)
        if self.cr_earn > 0.0 { j["cr_earn_log"] = self.cr_earn.into(); }
        if self.seen_h > 0.0 { j["seen_log"] = self.seen_h.into(); }
        if self.eqgrp_log { j["eqgrp_log"] = true.into(); }
        if self.q4_log { j["q4_log"] = true.into(); }
        // dip35: only when on (off: dip34's record; the URL never)
        if self.fam_log { j["fam_log"] = serde_json::json!({"thr": self.fam_thr, "rpc": if self.fam_rpc.is_some() { "--presend-live-fam-rpc" } else { "rpc_url" }}); }
        // dip36: only when on (off: dip35's record)
        if let Some(p) = &self.blocklist { j["blocklist"] = serde_json::json!({"path": p, "holder_pct": self.blocklist_pct}); }
        // dip37c: the per-send check (only with the blocklist; dip36's record otherwise)
        if self.blocklist.is_some() { j["blocklist"]["send"] = self.blocklist_send.into(); }
        if self.fpnb_log { j["fpnb_log"] = serde_json::json!({"bots": self.fpnb_bots, "preload": self.fpnb_preload, "thr_t2": arbx::fpnb::THR_T2, "thr_rearm": arbx::fpnb::THR_REARM}); }
        if self.skip2_log { j["skip2_log"] = serde_json::json!({"seed": self.skip2_seed}); }
        if self.fpnb_live != 0 || self.fpnb_control.is_some() { j["fpnb_live"] = serde_json::json!({"mode": pslog36::mode_str(self.fpnb_live), "control": self.fpnb_control}); }
        if !self.tag_wallets.is_empty() { j["tag_wallets"] = self.tag_wallets.iter().map(b58).collect::<Vec<_>>().into(); }
        // dip28: only when on (off: dip27's record)
        if self.deep_drop > 0.0 { j["deep_drop"] = self.deep_drop.into(); j["deep_ob6"] = DEEP_OB6.into(); }
        if let Some(p) = &self.holds_state { j["holds_state"] = p.clone().into(); }
        // dip37: only when on (off: dip36's record)
        if self.wh_on() { j["wh_loss"] = self.wh_spec().into(); if let Some(p) = &self.wh_state { j["whale_state"] = p.clone().into(); } }
        if self.fpnb_stale_hold > 0 { j["fpnb_stale_hold"] = self.fpnb_stale_hold.into(); }
        if self.hl_on() { j["holder_loss"] = format!("{}:{}:{}", self.hl_pct, self.hl_loss as f64 / 1e9, self.hl_win as f64 / 1e9).into(); j["holder_state"] = self.hl_state.clone().into(); j["holder_learn"] = self.hl_learn.into(); }
        if let Some(p) = &self.ledger_ctl { j["ledger_control"] = p.clone().into(); }
        if self.skip2_live != 0 { j["skip2_live"] = pslog36::mode_str(self.skip2_live).into(); }
        if self.m2seen_on() { j["m2seen"] = serde_json::json!({"log": self.m2seen_log, "gate": self.m2seen_gate, "age": psh2::H2_AGE, "m2": psh2::H2_M2}); }
        if self.fab.on { j["fee_ab"] = self.fab.json(self.cu_limit, self.cu_price, self.tip); }
        // dip38: only when on (off: dip37c's record; the URL never)
        if self.blocklist_launcher { j["blocklist"]["launcher"] = true.into(); }
        if self.insider_log { j["insider_log"] = serde_json::json!({"rpc": if self.fund_rpc.is_some() { "--presend-live-fund-rpc" } else { "public" }, "rps": self.fund_rps,
            "fund_state": self.fund_state, "family_state": self.family_state, "pct": pslog38::AB_PCT, "fl": [pslog38::FL_WIN_NS / 3_600_000_000_000, pslog38::FL_LOSS, pslog38::FL_WIN]}); }
        if self.s1_log { j["s1"] = serde_json::json!({"log": true, "live": pslog36::mode_str(self.s1_live), "parts": pss1::parts_str(self.s1_parts), "nd": pss1::S1_ND,
            "age": pss1::S1_AGE, "wh_loss": pss1::S1_WH_LOSS as f64 / 1e9, "cold_nd": pss1::S1_COLD_ND, "spec": "PSM12-S1"}); }
        if self.shape_log { j["shape_log"] = serde_json::json!({"shape_state": self.shape_state, "sh": [pslog38::SH_WIN_NS / 3_600_000_000_000, pslog38::SH_LOSS, pslog38::SH_WIN]}); }
        // dip39: only when on (off: dip38's record)
        match self.bd {
            Some(psbd::Gate::List { min, slots }) => { j["botdepth"] = serde_json::json!({"src": "list", "min": min, "slots": slots, "list": self.bd_list, "mode": psbd::mode_str(self.bd_live)}); }
            Some(psbd::Gate::Org(o)) => { j["botdepth"] = serde_json::json!({"src": "organic", "dmin": o.dmin, "qmin": o.qmin, "trips": o.trips, "hours": o.hours(),
                "state": self.bd_state, "mode": psbd::mode_str(self.bd_live)}); }
            None => {}
        }
        // dip41: only when on (off: dip39's record)
        if self.dl_on {
            j["widedumper"] = serde_json::json!({"ledger": true, "state": self.dl_state, "n": self.wd.n, "score": self.wd.score, "win": self.wd.win, "frac": self.wd.frac,
                "mode": psdl::mode_str(self.wd_live), "size": self.wd_size});
            if let Some(q) = self.qf {
                j["widedumper"]["qf2"] = serde_json::json!({"n": q.n, "score": q.score, "win": q.win, "filters": self.qf_filt.spec(), "mode": psdl::mode_str(self.qf_live)});
            }
        }
        // dip42: only when on (off: dip41's record)
        if let Some(f) = &self.f2 { j["fam2"] = f.json(); }
        if let Some(q) = &self.q1 { j["q1"] = q.json(); }
        // dip45: only when on (off: dip43g's record)
        if let Some(f) = &self.fleet { j["fleet"] = f.json(); }
        // dip43: only when an option is given (off: dip42's record)
        if self.c43.any() { j["dip43"] = self.c43.json(); }
        // dip43 B: only when an item is on (off: dip42's record)
        if self.b43.any_on() { j["b43"] = self.b43.json(); }
        // dip46: only when on (off: dip43g's record)
        if self.p46.any() { j["dip46"] = self.p46.json(); }
        // dip47: only when on (off: dip46's record)
        if self.grpsign { j["dip47"] = serde_json::json!({"grpsign_log": true, "t2_pct": psgrp47::T2_PCT}); }
        if let Some((n, k)) = self.rearm_fleet { j["rearm_fleet"] = serde_json::json!({"min": n, "slots": k, "mode": if self.rearm_fleet_live { "live" } else { "log" }}); }
        if self.flow_log { j["flow_log"] = true.into(); }
        if let Some((a, b)) = self.fresh_skip { j["fresh_skip"] = serde_json::json!({"t2": a, "rearm": b, "mode": if self.fresh_live { "live" } else { "log" }}); if self.fresh_ra_f1 { j["fresh_skip"]["ra_def"] = "f1".into(); } }
        if let Some((a, b, c)) = self.rival_gate { j["rival_gate"] = serde_json::json!({"r0": a, "r2": b, "age_h": c, "slots": self.rival_slots, "mode": if self.rival_live { "live" } else { "log" }}); }
        if self.funder_log { j["funder_log"] = serde_json::json!({"rps": self.funder_rps, "rpc": if self.funder_rpc.is_some() { "--presend-live-funder-rpc" } else { "fam" }}); }
        j
    }
}

/// dip26: the re-arm's config for the start-up line's end (none of the words the monitors parse from that line's earlier parts)
fn rearm_desc(cfg: &Cfg) -> String {
    let r = &cfg.rearm;
    format!("REARM ON: after a single sell >= {:.0}% of supply on a followed token <= {} slots old (curve < {} SOL), every other wallet >= {:.0}% at the end of slot dump+{} \
             -> window from then to slot dump+{}+{} (tries as T2, size {:.3} SOL) | ends: the next >= {:.0}% sell / no holder >= {:.0}% left (+{} ms), QUIET {}:{} since the arm, \
             a T2 window takes over | waits while our position / token account is open on the token | R5 skip {}",
        psrearm::RE_BIG as f64 / pl::SUPPLY * 100.0, psrearm::RE_MAX_AGE, psrearm::RE_UNTRADE / 1_000_000_000, psrearm::RE_BIG as f64 / pl::SUPPLY * 100.0, psrearm::RE_WAIT - 1,
        psrearm::RE_WAIT, r.gap, r.spend as f64 / 1e9, psrearm::RE_BIG as f64 / pl::SUPPLY * 100.0, psrearm::RE_BIG as f64 / pl::SUPPLY * 100.0, WHALE_SELL_MS, r.stop.n, r.stop.m,
        if r.r5_skip { "on (all 4 QUIET signals of the largest holder; not during the QUIET warm-up)" } else { "off" })
}

/// every send path a reactive buy or a sell can use (incl. --sell-fanout; an attempt path must be none of them: its own rate budget)
pub fn reactive_paths(main: &Arc<send::Path>) -> Vec<String> {
    let mut v = vec![main.name.clone()];
    for p in [ALSO_PATH.get(), SELL_PATH.get(), SELL_FALLBACK.get(), FALLBACK_PATH.get()].into_iter().flatten() { v.push(p.name.clone()); }
    if let Some(m) = lat::MULTI.get() { v.extend(m.iter().map(|p| p.name.clone())); }
    if let Some(m) = SELL_FANOUT.get() { v.extend(m.iter().map(|p| p.name.clone())); }
    if let Some(r) = lat::ROUTES.get() { for ps in r.values() { v.extend(ps.iter().map(|p| p.name.clone())); } }
    v.sort(); v.dedup();
    v
}

/// one attempt path: the path, its fast connection (when FAST built one), its own rate bucket
struct RouteP { path: Arc<send::Path>, fast: Option<(Arc<arbx::fast::FastConn>, bool)>, bucket: send::TokenBucket }

/// --presend-live-routes against the built paths: class -> paths (the reactive paths refused; a tip override below a path
/// kind's minimum refused; classes need the leader book)
pub fn parse_routes(spec: &str, paths: &send::Paths, reactive: &[String], tip: Option<u64>) -> Result<FxHashMap<String, Vec<Arc<send::Path>>>> {
    let r = lat::parse_routes(spec, paths).context("--presend-live-routes")?;
    refuse_empty_classes(&r)?;
    let mut out = FxHashMap::default();
    for (c, ps) in r {
        for p in &ps {
            if reactive.contains(&p.name) {
                bail!("--presend-live-routes: path {} is also a reactive buy / sell path: give the attempts their own [[send]] entry (e.g. a helius-ps copy of helius-swqos with its own max_per_sec)", p.name);
            }
            if let (Some(t), Some(_)) = (tip, p.tip(0)) {
                if t < p.kind.min_tip() { bail!("--presend-live-tip-lamports {t}: below {}'s minimum tip {} ({:?})", p.name, p.kind.min_tip(), p.kind); }
            }
        }
        out.insert(c, ps);
    }
    Ok(out)
}

/// dip15: an empty class (e.g. "jito=") panicked the sender on its first attempt there (a modulo by zero): refused at start
fn refuse_empty_classes<T>(r: &std::collections::HashMap<String, Vec<T>>) -> Result<()> {
    let mut empty: Vec<&String> = r.iter().filter(|(_, v)| v.is_empty()).map(|(c, _)| c).collect();
    empty.sort();
    if let Some(c) = empty.first() { bail!("--presend-live-routes: class '{c}' has no paths: give it at least one (e.g. {c}=helius-ps) or leave it out (it then uses default)"); }
    Ok(())
}

/// an armed window as the sender sees it. dip26: `spend` = what its attempts buy with (the pre-send size; a re-arm window's own size),
/// `rearm` = a re-arm window (its attempt records say so)
#[derive(Clone)]
struct SWin { id: u64, mint: Pk, launch: Launch, st_ns: u64, stop_ns: u64, en_slot: u64, vsol: u64, vtok: u64, fr: f64, pos: (u64, u32, i32), pace: pl::Pace, n: u32, done: bool,
              spend: u64, rearm: bool, ob6: f32, grd: Grd,
              /// dip36 live gate: the window's FP-NOBOT verdict (None: --presend-fpnb-log off)
              fpg: Option<Arc<pslog36::Gate>>,
              /// dip37 the window's fee arm (0 A, 1 B; None: the fee A/B off)
              fab: Option<u8>,
              /// dip37c the window's largest listed holder >= the blocklist threshold now (wallet, %), kept by the main loop; None: none / off
              blk: Option<(Pk, f32)>,
              /// dip39 the window's copy of its mint's listed traders, kept by the main loop (None: the bot depth gate off / no good list)
              bd: Option<psbd::Snap>,
              /// dip43 C2 the window's holder floors (snipe-guard holders mode; empty otherwise), kept by the main loop
              g43: ps43_guard::HSet,
              /// dip46: Some(the blocking filter) = an arm-time PROBE window (every try a probe); None = a real window
              p46: Option<&'static str>,
              /// dip47 re-arm fleet rule: the mint's fleet tries per slot, kept by the main loop (re-arm windows; zero otherwise)
              rfl: psrfleet47::FlSnap,
              /// dip49 RIVAL GATE: the T2 window's rival payers + dev age, kept by the main loop (off: a re-arm / wide window, the rule off)
              rg: psrival49::RgSnap,
              /// dip52: Some = a PRE-DL7 window (its tries carry the rule's own limit); None = every other window (dip51b)
              pd7: Option<ps52_predl7::Pd7W>,
              /// dip55: Some = a live MH1 window (its tries only in its armed slots, its own limit / size / caps); None = every other window
              mh1: Option<ps55_mh1::Mh1W>,
              /// dip57: Some = a live BT window (its tries only in its armed slots, on the reference of the complete previous slot)
              bt: Option<ps57_bt::BtW>,
              /// dip62: Some = a live WF1 window (its tries only in its armed slot: the guard first, its slice of the watched wallets)
              wf1: Option<ps62_wf1::Wf1W> }

/// dip28: the deeper limit's holder threshold (% of supply)
pub const DEEP_OB6: f32 = 6.0;

/// dip28: an attempt's limit drop: the deeper one while another wallet holds >= DEEP_OB6 % at signing (the window's `ob6`), else the
/// normal one (pure: the sender's)
/// dip90: a state arm's window (BOUNCER / SEER: a re-arm-path window) signs at its own limit (one relaxed load for a re-arm window while none is live)
fn att_drop(w: &SWin, cfg: &Cfg) -> f64 {
    if w.rearm { if let Some(x) = ps90_x::get(w.id) { return x.drop; } }
    if cfg.deep_drop > 0.0 && w.ob6 >= DEEP_OB6 { cfg.deep_drop } else { cfg.drop }
}

/// dip27 (log-only): the largest holding of `mint` now by a wallet but `whale` and `user` (% of supply); 0 with the annotations off
fn ob6_pct(det: &pl::Detector, on: bool, mint: &Pk, whale: &Pk, user: &Pk) -> f32 {
    if !on { return 0.0; }
    det.max_other(mint, whale, user).map_or(0.0, |b| (b as f64 / pl::SUPPLY * 100.0) as f32)
}

/// dip30 LANDING GUARD (log-only; owner 10-31 ~01:05 PKT "design it, replay it and lets start with logging ... proper at landing"): the
/// on-chain check's account set, chosen at SIGNING: the risky holders (>= 2%, >= 5 holds at risk, hz3 >= 0.3; ours never) of the
/// token, the top GRD_K by holding, with their holdings then. At our landing the check sums their holdings (sold out / closed = 0) and
/// fails the buy at >= GRD_PCT % (replay 20 runs: K 4 = no cap, +4.27 SOL, 15/20 runs). Copy: no allocation on the sender's path
pub const GRD_K: usize = 4;
pub const GRD_PCT: f64 = 6.0;
#[derive(Clone, Copy, Default, Debug)]
pub struct Grd { pub n: u8, pub w: [(Pk, i64); GRD_K] }
fn grd_set(det: &pl::Detector, on: bool, mint: &Pk, user: &Pk, slot: u64) -> Grd {
    let mut g = Grd::default();
    if !on { return g; }
    for h in det.holder_clocks(mint, (0.02 * pl::SUPPLY) as i64, user, slot, 12).into_iter().filter(|h| h.risk >= 5 && h.hz3 >= 0.3).take(GRD_K) {
        g.w[g.n as usize] = (h.w, h.bal); g.n += 1;
    }
    g
}

/// dip27 (log-only): an arm's / a skip's annotation: the token's distinct buyers in the 50 slots up to `slot` (ours never), its
/// creator and the creator's holding now (% of supply)
fn ann_arm(det: &pl::Detector, user: &Pk, mint: &Pk, slot: u64) -> serde_json::Value {
    let nb50 = det.buyers_since(mint, slot.saturating_sub(49), user);
    let (cr, bal) = det.creator_bal(mint).map_or((None, 0), |(c, b)| (Some(b58(&c)), b));
    let pct = bal as f64 / pl::SUPPLY * 100.0;
    // dip34 (coordinator 11-04): cr_hold = the creator's holding now (= cr_pct), cr_big = >= 20% (r50 9rgBypb1: the creator's 33.9%)
    serde_json::json!({"nb50": nb50, "creator": cr, "cr_pct": pct, "cr_hold": pct, "cr_big": pct >= CR_BIG_PCT})
}

/// dip34 (ann): the creator's holding flagged "cr_big" from this % of supply
pub const CR_BIG_PCT: f64 = 20.0;

/// dip28: the hold clocks' state file: {"v": 1, "slot": the save's slot, "w": {wallet: [holds, oldest first]}}. -> wallets loaded
fn holds_load(det: &mut pl::Detector, path: &str) -> Result<usize> {
    let txt = std::fs::read_to_string(path).with_context(|| format!("read {path}"))?;
    let j: serde_json::Value = serde_json::from_str(&txt).with_context(|| format!("parse {path}"))?;
    let last = j["slot"].as_u64().unwrap_or(0);
    let mut n = 0usize;
    for (w, v) in j["w"].as_object().context("no \"w\" object")? {
        let Ok(pk) = bs58::decode(w).into_vec() else { continue };
        let Ok(pk) = <[u8; 32]>::try_from(pk) else { continue };
        let hs: Vec<u32> = v.as_array().map(|a| a.iter().filter_map(|x| x.as_u64()).map(|x| x.min(u32::MAX as u64) as u32).collect()).unwrap_or_default();
        if hs.is_empty() { continue; }
        det.clock_preload(pk, pl::Holds::from_holds(&hs, last));
        n += 1;
    }
    Ok(n)
}

/// dip28: save every hold clock (written to PATH.tmp, then renamed). -> wallets saved
fn holds_save(det: &pl::Detector, path: &str, slot: u64) -> Result<usize> {
    let mut w = serde_json::Map::new();
    for (k, h) in det.clocks_iter() { w.insert(b58(k), h.all().iter().copied().collect::<Vec<u32>>().into()); }
    let n = w.len();
    let tmp = format!("{path}.tmp");
    std::fs::write(&tmp, serde_json::to_vec(&serde_json::json!({"v": 1, "slot": slot, "w": w}))?).with_context(|| format!("write {tmp}"))?;
    std::fs::rename(&tmp, path).with_context(|| format!("rename {tmp}"))?;
    Ok(n)
}

/// dip26: an attempt's min tokens out and limit at its window's latest curve state, for the WINDOW's spend (the sender's; pure).
/// None: untradeable
fn att_limit(w: &SWin, drop: f64) -> Option<(u64, f64, u64)> { pl::limit_min_out(w.vsol, w.vtok, w.spend, w.fr, drop) }

/// dip26: an attempt's instructions (presend_live::attempt_ixs) for the WINDOW's spend (the sender's; pure). dip37: the run's own CU values
/// (the tests' reference; the sender builds with att_ixs_fee)
#[cfg(test)]
fn att_ixs(user: Pk, w: &SWin, min_out: u64, cfg: &Cfg, guard: build::Ix, tip: Option<(Pk, u64)>) -> (Vec<build::Ix>, pl::Roles) {
    att_ixs_fee(user, w, min_out, cfg.cu_limit, cfg.cu_price, guard, tip)
}

/// dip37: the same with THIS attempt's CU limit / price (psfeeab::att_fee: the run's own with the fee A/B off)
#[allow(clippy::too_many_arguments)]
fn att_ixs_fee(user: Pk, w: &SWin, min_out: u64, cu_limit: u32, cu_price: u64, guard: build::Ix, tip: Option<(Pk, u64)>) -> (Vec<build::Ix>, pl::Roles) {
    pl::attempt_ixs(user, &w.launch, w.spend, min_out, cu_limit, cu_price, guard, tip)
}

/// the last RING samples (µs), for p50 / p99
#[derive(Default)]
pub struct Ring { v: Vec<f32>, i: usize }
const RING: usize = 4096;
impl Ring {
    pub fn add(&mut self, x: f32) { if self.v.len() < RING { self.v.push(x); } else { self.v[self.i] = x; self.i = (self.i + 1) % RING; } }
    pub fn pct(&self) -> (f32, f32) {
        let mut v = self.v.clone(); v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let q = |p: f64| v.get(((v.len().max(1) - 1) as f64 * p).round() as usize).copied().unwrap_or(0.0);
        (q(0.5), q(0.99))
    }
}

/// the main loop <-> sender state
struct Shared {
    wins: Mutex<Vec<SWin>>,
    /// no new attempts any more (caps / run end)
    stop: AtomicBool,
    /// a reactive position is open / a pre-send position is open (one position per server)
    pause_reactive: AtomicBool,
    pause_pos: AtomicBool,
    /// dip24: the rolling 24 h failed-attempt fee budget is spent (no new attempts until it rolls back under)
    pause_fee: AtomicBool,
    /// dip31 the circuit breaker: no new buys before this mono ns (0 = never); the recent big losses' times; trips so far
    brk_until: AtomicU64,
    brk_losses: Mutex<VecDeque<u64>>,
    brk_trips: AtomicU64,
    /// dip62j: the breaker's rule in force (the start flag, then the hot key "breaker_spec")
    brk_cur: Mutex<Breaker>,
    /// dip37c the per-send blocklist: live (true) or log (the control file's "blocklist_send"); its withheld / would-withhold sends [T2, re-arm]
    bl_send_live: AtomicBool, bl_withheld: [AtomicU64; 2], bl_would: [AtomicU64; 2],
    /// dip39 the bot depth gate's mode and counts (psbd.rs; idle without it)
    bd: psbd::BdShared,
    /// dip32 the creator gate's histories (empty without it): filled by the realized task, read at every arm
    cr: Mutex<FxHashMap<Pk, CrHist>>,
    /// dip37 the whale / dumper loss ledger (empty without it): filled by the realized task, read at every arm (pswh.rs)
    wh: Mutex<pswh::WhMaps>,
    /// dip37 the holder ledger (empty without it; pshl.rs)
    hl: Mutex<FxHashMap<Pk, pshl::HlHist>>,
    /// the feed's newest slot (the main loop's)
    slot: AtomicU64,
    seq: AtomicU64,
    sent: AtomicU64,
    dry: AtomicU64,
    /// the sender left its loop (after a stop): nothing more can be sent
    exited: AtomicBool,
    skips: Mutex<FxHashMap<&'static str, u64>>,
    build_us: Mutex<Ring>,
    /// dip43 Builder A's main loop <-> sender state (ps43.rs; idle by default)
    g43: ps43::Sh43,
    /// dip46 probes / A/B (psprobe46.rs; idle by default)
    p46: psprobe46::Sh46,
    /// dip47: the hot keys the sender applies (psctl47.rs)
    f47: psctl47::Sh47,
    /// dip47 re-arm fleet rule (psrfleet47.rs; off = spec 0)
    rf: psrfleet47::ShRf,
    /// dip49 RIVAL GATE (psrival49.rs; spec 0 = off)
    rg: psrival49::ShRg,
    /// dip62i: the PD7 rival gate's values for the sender (ps62i.rs; spec 0 = off)
    rv7: ps62i::ShRv,
    /// dip63: the send profiles' sender <-> main loop part (idle while every arm is on base)
    sp63: pssend63::Sh63,
    /// dip63 part 3: the live PF1 windows' values by window id, PF1's open positions and send counts (empty while PF1 has no live window)
    pf1: ps63_pf1::Sh1,
    /// dip78 MC2: its probe / live windows by id, the executed slot, its sender keys / rate bucket / counts (idle while MC2 has no window)
    m2: ps78_mc2::Sh2,
    /// dip81 LC1's sender registry (idle while LC1 has no sender window)
    lc1: ps81_lc1::Sh1,
    /// dip82 KESTREL's sender registry (idle while KESTREL has no window)
    kes: ps82_kestrel::ShK,
}

impl Shared {
    fn skip(&self, why: &'static str) { *self.skips.lock().unwrap().entry(why).or_default() += 1; ps43::acct_skip(&self.g43, why); }
    fn cur_slot(&self) -> u64 { self.slot.load(Ordering::Relaxed).max(send::tpu::SLOT.load(Ordering::Relaxed)) }
}

/// one sent (or dry) attempt, as the main loop registers it
#[derive(Clone, Debug)]
pub struct Att {
    /// dip63: a profile window's try / setup, or a base A/B cell's try (its records carry the fields); None: every other try
    pub sp: Option<Arc<pssend63::SpTry>>,
    pub w: u64, pub n: u32, pub mint: Pk, pub sig: [u8; 64], pub tag: u64, pub path: String, pub client: String, pub slot: u64, pub deadline: u64, pub lim: f64,
    pub min_out: u64, pub p_sign: f64, pub sign_pos: (u64, u32, i32), pub t_send: u64, pub roles: pl::Roles, pub tip: u64, pub wst: &'static str,
    /// dip27 (log-only, --presend-live-ann on; else 0): the window's largest holding of a wallet but its whale and ours at signing (% of supply)
    pub ob6: f32,
    /// dip30 (log-only, --presend-live-ann on; else empty): the landing guard's account set at this attempt's signing
    pub grd: Grd,
    /// dip37 the attempt's fee arm, leader group and signed CU values (None: the fee A/B off)
    pub fa: Option<psfeeab::AttFee>,
    /// dip39 the bot depth gate's verdict at this attempt; None: the gate off
    pub bd: Option<psbd::BdV>,
    /// dip46: a probe (never a fill) / the A/B filters this try bypassed (Default: a real try, nothing bypassed)
    pub x46: psprobe46::X46,
    /// dip47 re-arm fleet rule: this re-arm try's verdict (None: the rule off / not a re-arm window)
    pub rf: Option<psrfleet47::RfV>,
    /// dip49 the T2 rival gate's verdict at this try (None: off / not a T2 window)
    pub rg: Option<psrival49::RgV>,
    /// dip62i the PD7 rival gate's verdict at this try (None: off / not a PD7 window)
    pub rv7: Option<ps62i::Rv7>,
}

/// what the sender needs
struct SCfg { cfg: Cfg, user: Pk, key: SigningKey, guard: GuardEnc, routes: FxHashMap<String, Vec<RouteP>>, handle: tokio::runtime::Handle,
    /// dip36 FP-NOBOT live gate's mode / counters (None: --presend-fpnb-log off)
    fpg: Option<Arc<pslog36::GateShared>> }

/// log records and terminal lines go to a writer thread (no write on the event loop)
pub enum Out { Rec(serde_json::Value), Line(String) }
impl Out {
    /// dip24 (tests): the record, if this is one
    #[cfg(test)]
    pub fn rec(self) -> Option<serde_json::Value> { match self { Out::Rec(v) => Some(v), Out::Line(_) => None } }
}

fn spawn_writer(log: Arc<DipLog>) -> crossbeam_channel::Sender<Out> {
    let (tx, rx) = crossbeam_channel::unbounded::<Out>();
    std::thread::Builder::new().name("ps-log".into()).spawn(move || {
        while let Ok(o) = rx.recv() {
            let mut recs = Vec::new(); let mut lines = String::new();
            let mut add = |o: Out| match o { Out::Rec(v) => recs.push(v), Out::Line(l) => { lines.push_str(&l); lines.push('\n'); } };
            add(o);
            let mut n = 1;
            while let Ok(o) = rx.try_recv() { add(o); n += 1; if n > 256 { break; } }
            if !lines.is_empty() { eprint!("{lines}"); }
            // dip47: the sender's probe / A/B records take the filter state's version here (off the send path)
            for r in recs.iter_mut() { psctl47::writer_stamp(r); }
            // dip70 PAPER: the records it reads, copied after the stamp (one relaxed load while paper is off)
            ps70_paper::tee(&recs);
            log.w_all(recs);
        }
    }).expect("ps-log thread");
    tx
}

/// THE SENDER (its own thread): the armed windows' attempts, k per slot, evenly spaced
fn sender(sh: Arc<Shared>, mut sc: SCfg, out: crossbeam_channel::Sender<Out>, atx: crossbeam_channel::Sender<Att>) {
    let mut global = send::TokenBucket::new(sc.cfg.max_per_sec as f64, (sc.cfg.max_per_sec as u32 / 4).max(1));
    // dip43 B2: the fee tier's per window-slot try counter (unused with the tier off)
    let mut tctr = ps43_b::TierCtr::default();
    let (mut body, mut req) = (Vec::with_capacity(2048), Vec::with_capacity(2400));
    let mut warned: FxHashMap<String, u64> = FxHashMap::default();
    // dip39 the bot depth gate's record limiter (window -> the slot of its last withheld record)
    let mut bd_last: FxHashMap<u64, u64> = FxHashMap::default();
    // dip46 the probes' rate / per-window-slot limiter and the A/B's record limiter (idle with its flags off)
    let mut s46 = psprobe46::Send46::new(&sc.cfg.p46);
    // dip47: the hot keys' version the sender applied (botdepth gate, CURVE band D, floors on re-arm windows)
    let mut f47v = 0u64;
    // dip47 re-arm fleet rule: the per-window counts for its summary (empty with the rule off)
    let mut srf = psrfleet47::SendRf::default();
    let mut srg = psrival49::SendRg::default();
    let mut srv7 = ps62i::SendRv::default();
    // dip61: the BT windows' burst states (gap mode; unused while "bt_gap_ms" is 0)
    let mut p61 = ps61::SendPace::default();
    // dip62g: each route lane's "lanes_off" bit (the bit order = the routes' lane names sorted; read only while a lane is off)
    let names62g = ps62g::names_of(&ps62g::routes_of(&sc.cfg.routes));
    let bits62g: FxHashMap<String, Vec<u64>> = sc.routes.iter().map(|(c, v)| (c.clone(), v.iter().map(|r| ps62g::bit(&names62g, &r.path.name)).collect())).collect();
    // dip63: the send profiles (idle while every arm is on base: one version load per pass)
    let mut s63 = pssend63::Snd63::new(&sc);
    // dip78 MC2: its windows' per-slot pace (idle while MC2 has no probe / live window)
    let mut m2s = ps78_mc2::SendM2::default();
    // dip81 LC1: its windows' per-slot timing (idle while LC1 has no sender window)
    let mut l1s = ps81_lc1::SendL1::default();
    // dip82 KESTREL: its own queue (worked after every other arm's due tries, LC1's included; idle while KESTREL has no window)
    let mut kq: Vec<ps82_kestrel::Job> = Vec::new();
    // dip102 SELLER: its due tries
    let mut slq: Vec<ps101_sl1live::Job> = Vec::new();
    let mut slq2: Vec<ps101_sl1live::Job> = Vec::new(); // dip111 SELLER2's
    let mut slqw: Vec<ps101_sl1live::Job> = Vec::new(); // dip112 SWEEP's
    let mut slq3: Vec<ps101_sl1live::Job> = Vec::new(); // dip114 SELLER 3's
    let mut slqm: Vec<ps101_sl1live::Job> = Vec::new(); // dip115 MARKHOR 2's
    // dip94 SEND PLAN: the plan in force, its windows' slots, its lane lists (no "sp1" key: one load per pass, every try as before)
    let mut sp94 = ps94_sp1::Snd94::default();
    sp94.user = sc.user;
    let mut l94: ps94_sp1::Lanes = Vec::new();
    // dip105 GBX: the windows' GBX tries of the slot (idle without the key "gbx": one relaxed load per sent try)
    let mut g105 = ps105_gbx::Snd105::default();
    loop {
        if sh.stop.load(Ordering::Relaxed) && sh.wins.lock().unwrap().is_empty() { break; }
        psctl47::sender_sync(&sh.f47, &mut f47v, &mut sc.cfg);
        srf.flush(&out, arbx::fast::mono_ns(), false);
        srg.flush_e(&out, arbx::fast::mono_ns(), false, Some(&sh.rg));
        srv7.flush(&out, arbx::fast::mono_ns(), false);
        let now = arbx::fast::mono_ns();
        let slot = sh.cur_slot();
        let mut due: Vec<SWin> = Vec::new();
        let mut any = false;
        // dip63: the snapshot in force; while any arm is off base, every window is resolved at its first sight (lean setups due after the lock)
        s63.sync(&sh);
        let act63 = s63.active();
        let act94 = sp94.sync(&sh, &sc.routes, &names62g, sc.cfg.path_max_per_sec as u64, &mut l94);
        let mut setups63: Vec<SWin> = Vec::new();
        if act63 { s63.begin(); }
        // dip78 MC2: its due windows (sent after every other due try of the pass); its keys read once per pass when it has a window
        let mut due2: Vec<(SWin, ps78_mc2::M2W)> = Vec::new();
        let mut m2k: Option<ps78_mc2::SKeys> = None;
        // dip81 LC1: its due tries go into its OWN queue (l1s.q), worked after every other due try of the pass (MC2's included), one try
        // per pass; its keys read once per pass when it has a window; the slot's start as this thread sees it
        let mut l1k: Option<ps81_lc1::SKeys> = None;
        let mut l1len = 0u64;
        if sh.lc1.n_wins() > 0 { l1s.clock(slot, now); }
        {
            let mut g = sh.wins.lock().unwrap();
            // dip111 GIVE WAY: does an arm that comes before SELLER2 have an armed window now? (one load while SELLER2 has none)
            let others2 = (sh.f47.sl2.any() || sh.f47.sw1.any() || sh.f47.sl3.any() || sh.f47.more1.is_on()) && g.iter().any(|w| ps112_sl2live::comes_first(&sh, w, slot, now));
            // dip115: the same for MARKHOR 2 (asked apart: the answer above stays what it is)
            let othersm = sh.f47.mk2.any() && g.iter().any(|w| ps112_sl2live::comes_first(&sh, w, slot, now));
            for w in g.iter_mut() {
                if w.done { continue; }
                any = true;
                // dip122: a coin CV has gets no try of anybody (one load while CV has none)
                if ps130_cvlock::has(&w.mint) { sh.skip("cv_has_the_coin"); continue; }
                // dip78 MC2: its own pace (per-slot tries by the slot leader's client), never a send profile (one relaxed load while MC2 has no window;
                // the main loop registers a window before it pushes it and removes it before it unregisters it: never seen half-registered)
                if let Some(m) = sh.m2.get(w.id) {
                    if now < w.st_ns || now >= w.stop_ns || slot > w.en_slot || slot < m.lo { continue; }
                    let k2 = *m2k.get_or_insert_with(|| sh.m2.keys());
                    let slot_ns = match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => 400_000_000, us => us * 1_000 };
                    if m2s.due(w, &m, &k2, slot, now, slot_ns) { w.n += 1; due2.push((w.clone(), m)); }
                    continue;
                }
                // dip78: a window in MC2's probe id space never takes any other path
                if ps78_mc2::is_probe_id(w.id) { continue; }
                // dip81 LC1: its own timing (lc1_k tries per TARGET slot at their send times), never any other path (one relaxed load while LC1 has no
                // window; the main loop registers a window before it pushes it and removes it before it unregisters it)
                if let Some(l) = sh.lc1.get(w.id) {
                    // (its tries are aimed at TARGET slots lo ..= hi: the first leaves lc1_lead_ms before slot lo starts)
                    if now < w.st_ns || now >= w.stop_ns || slot > l.hi || slot + 1 < l.lo { continue; }
                    let k1 = *l1k.get_or_insert_with(|| sh.lc1.keys());
                    let slot_ns = lc1ctl::slot_len_ns(k1.slot_ms, l1s.measured_ns().unwrap_or_else(|| arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000));
                    l1len = slot_ns;
                    if let Some((tgt, off)) = l1s.due(w.id, l.lo, l.hi, &k1, slot, now, slot_ns) { w.n += 1; l1s.q.push(ps81_lc1::Job { w: w.clone(), l, tgt, off, t_due: now }); }
                    continue;
                }
                // dip81: a window in LC1's catch id space never takes any other path
                if ps81_lc1::is_catch_id(w.id) { continue; }
                // dip82 KESTREL: its own due rule (kestrel_tries tries, one per pass), never any other path (one relaxed load while KESTREL has no window;
                // the main loop registers a window before it pushes it and removes it before it unregisters it)
                if let Some(k) = sh.kes.get(w.id) {
                    if now < w.st_ns || now >= w.stop_ns || slot > k.hi { continue; }
                    if let Some(i) = sh.kes.due(w.id, now) { w.n += 1; kq.push(ps82_kestrel::Job { w: w.clone(), k, i }); }
                    continue;
                }
                // dip102 SELLER: its own due rule (a coin-slot's tries), its own sender function, never any other path (one relaxed load while it has no window)
                if let Some(x) = sh.f47.sl1.get(w.id) {
                    let m1 = &sh.f47.more1;
                    // (dip113: a number by the kind of leader; without its key the plan's, as ever)
                    if let Some(s) = x.shots.take_n(slot, now, |s| m1.seller(s.slot, if act94 { sp94.look(&sh, w, s.slot, now) } else { None }, others2)) {
                        if m1.is_on() { if m1.extra(s.sent) { m1.note_due(); } if m1.cut(s.slot, s.sent, s.n, others2) { continue; } }
                        w.n += 1; slq.push(ps101_sl1live::Job { w: w.clone(), x, s, arm: ps90_x::SL1 }); }
                    continue;
                }
                // dip111 SELLER2: the same way, behind SELLER's in the queue; its number of tries has its own top, and gives way (ps112_sl2live.rs)
                if let Some(x) = sh.f47.sl2.get(w.id) {
                    let k2 = &sh.f47.sw2;
                    if let Some(s) = x.shots.take_n(slot, now, |s| k2.tries(s.n, { let p = if act94 { sp94.look(&sh, w, s.slot, now) } else { None }; sh.f47.more2.number(s.slot).or(p) }, others2)) {
                        let ex = sh.f47.more2.extra(s.sent); if ex { sh.f47.more2.note_due(); }
                        if k2.cut(s.sent, s.n, others2) { sh.f47.sl2.skip("gave_way"); if ex { sh.f47.more2.leave("gave_way"); } continue; }
                        w.n += 1; slq2.push(ps101_sl1live::Job { w: w.clone(), x, s, arm: ps90_x::SL2 });
                    }
                    continue;
                }
                // dip112 SWEEP: the same way, with its own numbers (ps114_sw1live.rs)
                if let Some(x) = sh.f47.sw1.get(w.id) {
                    let k2 = &sh.f47.sww.k;
                    if let Some(s) = x.shots.take_n(slot, now, |s| k2.tries(s.n, if act94 { sp94.look(&sh, w, s.slot, now) } else { None }, others2)) {
                        if k2.cut(s.sent, s.n, others2) { sh.f47.sw1.skip("gave_way"); continue; }
                        w.n += 1; slqw.push(ps101_sl1live::Job { w: w.clone(), x, s, arm: ps90_x::SW1 });
                    }
                    continue;
                }
                // dip114 SELLER 3: the same way; the frozen rule's 13 tries whatever the plan's cell says of its number, those over 8 are extra ones (ps119_sl3live.rs)
                if let Some(x) = sh.f47.sl3.get(w.id) {
                    let k2 = &sh.f47.sw3;
                    if let Some(s) = x.shots.take_n(slot, now, |s| { if act94 { sp94.look(&sh, w, s.slot, now); } k2.tries(s.n, None, others2) }) {
                        let ex = sh.f47.more3.extra(s.sent); if ex { sh.f47.more3.note_due(); }
                        if k2.cut(s.sent, s.n, others2) { sh.f47.sl3.skip("gave_way"); if ex { sh.f47.more3.leave("gave_way"); } continue; }
                        w.n += 1; slq3.push(ps101_sl1live::Job { w: w.clone(), x, s, arm: ps90_x::SL3 });
                    }
                    continue;
                }
                // dip115 MARKHOR 2's curve part: as SELLER 3's, with its own numbers (ps124_mk2live.rs)
                if let Some(x) = sh.f47.mk2.get(w.id) {
                    let k2 = &sh.f47.swm;
                    if let Some(s) = x.shots.take_n(slot, now, |s| { if act94 { sp94.look(&sh, w, s.slot, now); } k2.tries(s.n, None, othersm) }) {
                        let ex = sh.f47.morem.extra(s.sent); if ex { sh.f47.morem.note_due(); }
                        if k2.cut(s.sent, s.n, othersm) { sh.f47.mk2.skip("gave_way"); if ex { sh.f47.morem.leave("gave_way"); } continue; }
                        w.n += 1; slqm.push(ps101_sl1live::Job { w: w.clone(), x, s, arm: ps90_x::MK2 });
                    }
                    continue;
                }
                if ps124_mk2live::is_mk2_id(w.id) { sh.f47.mk2.skip("mk2_no_part"); continue; }
                // dip103: a SELLER window without its own part is never sent by the path below (it knows neither his balance nor the coin-slot)
                if w.rearm && ps90_x::get(w.id).is_some_and(|x| x.arm as usize == ps90_x::SL1) { sh.f47.sl1.skip("sl1_no_part"); continue; }
                if w.rearm && ps90_x::get(w.id).is_some_and(|x| x.arm as usize == ps90_x::SL2) { sh.f47.sl2.skip("sl2_no_part"); continue; }
                if w.rearm && ps90_x::get(w.id).is_some_and(|x| x.arm as usize == ps90_x::SW1) { sh.f47.sw1.skip("sw1_no_part"); continue; }
                if w.rearm && ps90_x::get(w.id).is_some_and(|x| x.arm as usize == ps90_x::SL3) { sh.f47.sl3.skip("sl3_no_part"); continue; }
                if act63 && s63.see(w, &sh) { setups63.push(w.clone()); }
                if now < w.st_ns || now >= w.stop_ns || slot > w.en_slot { continue; }
                // dip55: an MH1 window is silent until its first armed slot (its first try goes the moment the slot clock reaches it)
                if w.mh1.as_ref().is_some_and(|m| slot < m.lo) { continue; }
                // dip57: a BT window is silent outside its armed slots (one slot of grace keeps it for the token's next armed state)
                if w.bt.as_ref().is_some_and(|b| slot < b.lo || slot > b.hi) { continue; }
                // dip62: a WF1 window is silent outside its armed slot (one slot of grace keeps it for the token's next armed slot)
                if w.wf1.as_ref().is_some_and(|x| slot != x.slot) { continue; }
                // dip63 part 3: a PF1 window is silent before its create slot + 1 (one relaxed load while PF1 has no live window)
                if sh.pf1.get(w.id).is_some_and(|p| slot < p.lo) { continue; }
                // dip61: a BT window in gap mode paces by its own burst rule (gap 0 / every other window: the pace, as before)
                // dip63: a profile window by its profile's pace (intents per slot); every other window as before
                let sp_due = if act63 { s63.due(w.id, now) } else { None };
                let is_due = if let Some(d) = sp_due { d } else { match w.bt.as_ref().map(|b| (b, b.sh.t61.gap_ns())) {
                    Some((b, gap)) if gap > 0 => match p61.due(w.id, b.s, slot, now, gap, b.sh.t61.k(b.kind as usize), ps57_bt::ref_open(b, slot, now)) {
                        ps61::Due::Yes => true, ps61::Due::No => false, ps61::Due::RefWait => { b.sh.skip("bt_ref_wait"); false } },
                    // dip94: a T2 / RE-ARM / state-arm window with the SEND PLAN on (every slot the plan does not send: the pace itself)
                    _ if act94 => sp94.due(&sh, w, slot, now),
                    _ => w.pace.due(now),
                } };
                if is_due { w.n += 1; due.push(w.clone()); }
            }
        }
        // dip63: windows gone leave; a lean window's setup at its first sight (the send gate first: a paused sender tries again next pass)
        if act63 {
            s63.end(&sh);
            for w in &setups63 { pssend63::send_setup(&sh, &sc, &mut s63, &out, &atx, w, slot, &mut body, &mut req, &mut warned); }
        }
        // dip55: MH1's due tries LAST in the pass (nothing moves when none is due: every other kind's order is dip54's)
        // dip57: with a BT try due: T2 / re-arm / PD7 first (their order), then BT, then MH1 (no BT try due: exactly the dip55 order below)
        if due.iter().any(|w| w.bt.is_some()) {
            ps57_bt::order_due(&mut due, |w| match (&w.bt, &w.mh1) { (Some(b), _) => ps57_bt::due_key(b, w.n), (_, Some(m)) => (2, w.n as u64, u64::MAX - m.refs[(slot.saturating_sub(m.lo) as usize).min(ps55_mh1::NREF - 1)].0), _ => (0, 0, 0) });
        } else {
        ps55_mh1::order_due(&mut due, |w| w.mh1.as_ref().map(|m| (w.n, m.refs[(slot.saturating_sub(m.lo) as usize).min(ps55_mh1::NREF - 1)].0)));
        }
        // dip62: WF1's due tries LAST of all (a stable sort: nothing moves when none is due)
        if due.iter().any(|w| w.wf1.is_some()) { due.sort_by_key(|w| w.wf1.is_some()); }
        'due: for mut w in due {
            let t0 = arbx::fast::mono_ns();
            // dip62 WF1 (None for every other window: nothing): the global gate and the rule's own decision BEFORE any rate token
            let mut lim62: Option<(u64, f64, u64)> = None;
            let mut slice62 = 0usize;
            if let Some(x) = w.wf1.clone() {
                if let Some(why) = send_gate(&sh, sc.cfg.one_position, w.spend) { x.sh.skip(why); continue; }
                match ps62_wf1::att_plan(&x, slot, w.n, now) {
                    Ok((spend, min_out, lim, vl, i)) => { w.spend = spend; lim62 = Some((min_out, lim, vl)); slice62 = i; }
                    Err(why) => { x.sh.skip(why); continue; }
                }
            }
            // dip55 MH1 (None for every other window: nothing): the global gate and the rule's own decision for this slot BEFORE any rate
            // token: its size (capped against the pool) and its limit; a try not sent goes to MH1's own counts
            let mut lim55: Option<(u64, f64, u64)> = None;
            if let Some(m) = w.mh1.clone() {
                if let Some(why) = send_gate(&sh, sc.cfg.one_position, w.spend) { m.sh.skip(why); continue; }
                match ps55_mh1::att_plan(&m, slot, w.fr, now) {
                    Ok((spend, min_out, lim, vl)) => { w.spend = spend; lim55 = Some((min_out, lim, vl)); }
                    Err(why) => { m.sh.skip(why); continue; }
                }
            }
            // dip57 BT (None for every other window: nothing): the global gate, the per-send blocklist and the rule's own decision for this
            // slot BEFORE any rate token: the STALE-REFERENCE GUARD (the executed feed must have entered this slot), its caps, its limit
            let mut lim57: Option<(u64, f64, u64)> = None;
            // dip61: this BT try is signed inside the lead (before the executed feed entered its slot)
            let mut lead61 = false;
            if let Some(b) = w.bt.clone() {
                if let Some(why) = send_gate(&sh, sc.cfg.one_position, w.spend) { b.sh.skip(why); continue; }
                if w.blk.take().is_some() && sh.bl_send_live.load(Ordering::Relaxed) { b.sh.skip("blocklist_withheld"); continue; }
                match ps57_bt::att_plan(&b, slot, now) {
                    Ok((spend, min_out, lim, vl)) => { w.spend = spend; lim57 = Some((min_out, lim, vl)); lead61 = b.sh.exec_slot.load(Ordering::Relaxed) < slot; }
                    Err(why) => { b.sh.skip(why); continue; }
                }
            }
            // dip68 MC1: a live MC1 window's try takes its tier (try n: tier n mod the tiers) as its size and its limit's drop (nothing for every
            // other window: one relaxed load while MC1 has none)
            // dip87 MC3: its windows ride the same path (its own registry: one more relaxed load while MC3 has none)
            let m1t = ps68_mc1::tier_of(w.id, w.n).or_else(|| ps87_mc3::tier_of(w.id, w.n));
            if let Some(t) = m1t { w.spend = t.spend; }
            // dip91 (one relaxed load with every rec key absent; None: not a T2 / RE-ARM window of the part, a probe): the RECORD rules' verdict on
            // this slot, from what is known now (atomics the main loop keeps; no wait), and the try's spend ("rec_size_mult")
            let mut v91 = if sh.f47.rec.on.load(Ordering::Relaxed) && w.p46.is_none() { ps91_rec::judge(&sh, &w, slot, t0) } else { None };
            if let Some(j) = &v91 { w.spend = j.spend; }
            // dip98 (one relaxed load without "flag_size"; None: not a T2 / RE-ARM window it knows): the flags of this slot, and with "live" the spend
            // they give (never below the line above; atomics only)
            let f98 = if sh.f47.fs98.on() && w.p46.is_none() { sh.f47.fs98.judge(w.id, w.n, slot, w.rearm, w.spend, ps98_fsz::room) } else { None };
            if let Some(t) = &f98 { w.spend = t.used; }
            let w = w;
            // dip63 part 3: a live PF1 window's values (None for every other window: one relaxed load while PF1 has none)
            let p1 = sh.pf1.get(w.id).map(|p| m1t.map_or(p, |t| ps63_pf1::P1W { lo: p.lo, drop: t.drop }));
            // dip71: a live LC window's guard set (None: not an LC window: one relaxed load while the run has had none); its limit is ABOVE the
            // latest price ((1 + lc_max_up) x: a leader's buy lifts the price) and every try carries the leader floors (below); T2's bot-depth
            // and rival gates are not its gates (the leaders' copy bots arrive only after the leader's buy)
            let lc71 = ps71_lc::live_set(w.id);
            // dip90: a live state-arm window (BOUNCER / SEER; None for every other window: one relaxed load for a re-arm window while none is live)
            let x90 = if w.rearm { ps90_x::get(w.id) } else { None };
            // dip92 RECON: its live window sends only in the slots the main loop approved, and never once it has ended (one load for a re-arm
            // window while RECON has had none, nothing for the rest)
            if w.rearm && !ps92_rec1::send_ok(&sh.f47.rec1, w.id, slot, x90.is_some_and(|x| x.arm as usize == ps90_x::REC1)) { sh.skip(ps92_rec1::SK_OFF); continue; }
            // dip93: a try of ANY state arm's window that has ended is never sent; SEER's live window sends only in its approved slots
            if w.rearm { if let Some(k) = ps93_both::send_no(&sh.f47.both, w.id, slot, x90) { sh.skip(k); continue; } }
            let skp = |sh: &Shared, probe: Option<&'static str>, why: &'static str| if p1.is_some() { sh.pf1.skip(why) } else { match (&w.mh1, &w.bt, &w.wf1) { (Some(m), _, _) => m.sh.skip(why), (_, Some(b), _) => b.sh.skip(why), (_, _, Some(x)) => x.sh.skip(why), _ => skp(sh, probe, why) } };
            // dip46: Some(filter) = this try is a PROBE (an arm-time probe window's, or a real window's try a live filter withheld below):
            // built as the real try, signed with min_out u64::MAX (never a fill); `ab46` = the A/B'd filters this real try bypasses
            let mut probe: Option<&'static str> = w.p46;
            let mut ab46: u32 = 0;
            // dip47 re-arm fleet rule: this try's verdict (None: off / a T2 or wide window / a probe)
            let mut rfv: Option<psrfleet47::RfV> = None;
            let mut rgv: Option<psrival49::RgV> = None;
            // dip62i PD7 rival gate: this try's verdict (None: off / not a PD7 window / a probe)
            let mut rv7: Option<ps62i::Rv7> = None;
            // dip43 A8 (--presend-live-acct on; nothing otherwise): this window's due try (its refusals are charged by Shared::skip)
            if probe.is_none() && w.mh1.is_none() && w.bt.is_none() && w.wf1.is_none() && p1.is_none() { ps43::cur_set(&sh.g43, w.id, slot); }
            // why not now (each counted); dip26: the same gate for every window (send_gate: unit-tested), at the window's own spend
            if let Some(why) = send_gate(&sh, sc.cfg.one_position, w.spend) { skp(&sh, probe, why); continue; }
            // dip63 part 3: one PF1 position at a time (a PF1 position open: no PF1 try); its own limit (pf1_drop from the latest curve)
            if p1.is_some() && m1t.is_none() && sh.pf1.open_pos.load(Ordering::Relaxed) > 0 { skp(&sh, probe, "pf1_position_open"); continue; }
            // dip68 MC1: no MC1 try while an MC1 position is open, nor inside the cooldown after an MC1 fill
            // dip87: an MC3 window's try: MC3's own position / cooldown rule
            if let Some(why) = m1t.and_then(|_| if ps87_mc3::is_win(w.id) { ps87_mc3::blocked(slot) } else { ps68_mc1::blocked(slot) }) { skp(&sh, probe, why); continue; }
            let lim63 = match p1 { None => None, Some(p) => match att_limit(&w, p.drop) { Some(v) => Some(v), None => { skp(&sh, probe, "untradeable"); continue; } } };
            // dip52 PRE-DL7 (None for every other window: nothing): the rule's own limit, decided before any rate token is taken (its cap, a
            // dump too small now: not sent, counted)
            let lim52 = match &w.pd7 { None => None, Some(x) => match ps52_predl7::att_limit(x, w.vsol, w.vtok, w.spend, w.fr) { Ok(v) => Some(v), Err(why) => { skp(&sh, probe, why); continue; } } };
            // dip46: a probe window's try: its first in this slot and a global probe token
            if probe.is_some() && !s46.want_win(&sh.p46, w.id, slot, now) { continue; }
            let mut leak43: Option<&'static str> = None;
            let mut bdv: Option<psbd::BdV> = None;
            'gates: {
                if probe.is_some() { break 'gates; }
                // dip36 FP-NOBOT LIVE GATE (--presend-fpnb-live / --presend-fpnb-control; off: never): this slot's verdict blocks -> withheld (one
                // atomic load; no fresh verdict -> fail open)
                if let (Some(g), Some(gs)) = (&w.fpg, &sc.fpg) {
                    if let Some(stale) = pslog36::gate_withhold_why(g, gs, slot, w.rearm) {
                        // dip46 A/B (fpnb A/B'd): odd windows send anyway (logged); even ones as today
                        if psprobe46::Send46::bypass(&sh.p46, psprobe46::AB_FPNB, w.id) {
                            ab46 |= psprobe46::AB_FPNB; s46.ab_rec(&out, &sh.p46, psprobe46::AB_FPNB, &w, slot, true);
                        } else {
                            let why = if stale { "fpnb_withheld_stale" } else { "fpnb_withheld" };
                            sh.skip(why);
                            let vs = g.v.load(Ordering::Relaxed) >> 2;
                            let mut r = serde_json::json!({"ev": "presend_live_fpnb_withheld", "w": w.id, "n": w.n, "mint": b58(&w.mint), "slot": slot,
                                "kind": if w.rearm { "rearm" } else { "T2" }, "verdict_slot": vs, "t": arbx::feeds::clock::now_ns()});
                            // dip37 --presend-fpnb-stale-hold: a held send on the window's last (blocking, not fresh) verdict says so
                            if stale { r["stale"] = true.into(); r["age"] = slot.saturating_sub(vs).into(); }
                            let _ = out.send(Out::Rec(r));
                            s46.ab_rec(&out, &sh.p46, psprobe46::AB_FPNB, &w, slot, false);
                            if let Some(p) = s46.want(&sh.p46, why, w.id, slot, now) { probe = Some(p); break 'gates; }
                            continue 'due;
                        }
                    }
                    // dip43 A10 (log only; --presend-live-shadows43 on): the FP-NOBOT leak fix's / sticky block's would-hold, kept for the fill record
                    leak43 = ps43::leak_why(&sh.g43, g, gs, slot, w.rearm);
                    // dip37b SKIP-2 LIVE GATE (--presend-skip2-live / the ledger control file's "skip2"; off: never): the same rule on the skip2 verdict
                    if let Some(stale) = pslog36::skip2_withhold_why(g, gs, slot, w.rearm) {
                        let why = if stale { "skip2_withheld_stale" } else { "skip2_withheld" };
                        sh.skip(why);
                        let vs = g.v2.load(Ordering::Relaxed) >> 2;
                        let mut r = serde_json::json!({"ev": "presend_live_skip2_withheld", "w": w.id, "n": w.n, "mint": b58(&w.mint), "slot": slot,
                            "kind": if w.rearm { "rearm" } else { "T2" }, "verdict_slot": vs, "t": arbx::feeds::clock::now_ns()});
                        if stale { r["stale"] = true.into(); r["age"] = slot.saturating_sub(vs).into(); }
                        let _ = out.send(Out::Rec(r));
                        if let Some(p) = s46.want(&sh.p46, why, w.id, slot, now) { probe = Some(p); break 'gates; }
                        continue 'due;
                    }
                }
                // dip37c PER-SEND BLOCKLIST: a listed wallet holds >= the threshold now (the main loop's cache: no work here) -> withheld (live) or
                // counted (log); the window stays armed (nothing without the blocklist)
                // dip110: `ra` = RE-ARM's own window: a state arm's (BOTH's, BOUNCER's, RECON's) has `rearm` too, and its arm in `x90` (read above, once: a window
                // that ended since is no RE-ARM's)
                let ra = w.rearm && x90.is_none();
                if let Some((bw, bp, live)) = bl_send_check(&sh, &w, ra) {
                    // dip46 A/B (blocklist_send A/B'd): odd windows send anyway, counted as would (not withheld)
                    let byp = live && psprobe46::Send46::bypass(&sh.p46, psprobe46::AB_BLS, w.id);
                    if byp { let k = w.rearm as usize; sh.bl_withheld[k].fetch_sub(1, Ordering::Relaxed); sh.bl_would[k].fetch_add(1, Ordering::Relaxed); }
                    let mut r = serde_json::json!({"ev": "presend_live_blocklist_withheld", "w": w.id, "n": w.n, "mint": b58(&w.mint), "slot": slot,
                        "kind": if w.rearm { "rearm" } else { "T2" }, "wallet": b58(&bw), "pct": ((bp as f64) * 1000.0).round() / 1000.0, "t": arbx::feeds::clock::now_ns()});
                    if !live { r["log"] = true.into(); }
                    if byp { r["log"] = true.into(); r["ab46"] = "bypass".into(); }
                    if ra && sh.f47.bl_send_ra().is_some() { r["key"] = "blocklist_send_ra".into(); }
                    let _ = out.send(Out::Rec(r));
                    if byp { ab46 |= psprobe46::AB_BLS; s46.ab_rec(&out, &sh.p46, psprobe46::AB_BLS, &w, slot, true); }
                    else if live {
                        sh.skip("blocklist_withheld");
                        s46.ab_rec(&out, &sh.p46, psprobe46::AB_BLS, &w, slot, false);
                        if let Some(p) = s46.want(&sh.p46, "blocklist_withheld", w.id, slot, now) { probe = Some(p); break 'gates; }
                        continue 'due;
                    }
                }
                // dip39 BOT DEPTH: fewer than MIN listed bot wallets traded the mint in the last SLOTS slots (the window's copy, kept by the main
                // loop: a count over <= 16 slots here) -> withheld (live) or counted (log); no good list: fail open (counted). Nothing with it off
                // dip90: a state arm's window with "<arm>_botdepth": off (the default): the verdict for the record only (no counter, never withheld);
                // "run": the re-arm lane's gate exactly
                bdv = sc.cfg.bd.as_ref().filter(|_| w.pd7.is_none() && w.mh1.is_none() && w.bt.is_none() && w.wf1.is_none() && p1.is_none() && lc71.is_none())
                    .map(|g| if x90.is_some_and(|x| !x.bd_run) { psbd::peek(g, w.bd.as_ref(), slot) } else { psbd::check(&sh.bd, g, w.bd.as_ref(), slot, w.rearm) });
                // dip91 "rec_release": live: a slot bot depth would hold is sent anyway when listed rivals are trying and it passes the rules (None / log
                // / off: the gate exactly as before; log: counted)
                if bdv.is_some_and(|v| v.withhold()) && v91.as_mut().is_some_and(|j| j.release_bd(&sh.f47.rec)) { sh.bd.withheld[w.rearm as usize].fetch_sub(1, Ordering::Relaxed); }
                else if let Some(v) = bdv.filter(|v| v.ok && v.block && !x90.is_some_and(|x| !x.bd_run)) {
                    let first = psbd::rec_due(&mut bd_last, w.id, slot);
                    if first == Some(true) { let c = if v.live { &sh.bd.wins_held } else { &sh.bd.wins_would }; c.fetch_add(1, Ordering::Relaxed); }
                    // dip46 A/B (botdepth A/B'd): odd windows send anyway (logged); even ones as today
                    if v.withhold() && psprobe46::Send46::bypass(&sh.p46, psprobe46::AB_BD, w.id) {
                        ab46 |= psprobe46::AB_BD; s46.ab_rec(&out, &sh.p46, psprobe46::AB_BD, &w, slot, true);
                    } else if v.withhold() {
                        sh.skip("botdepth_withheld");
                        if first.is_some() {
                            let mut r = serde_json::json!({"ev": "presend_live_botdepth_withheld", "w": w.id, "n": w.n, "mint": b58(&w.mint), "slot": slot,
                                "kind": if let Some(x) = x90 { ps90_x::KINDS[x.arm as usize] } else if w.rearm { "rearm" } else { "T2" }, "first": first == Some(true), "t": arbx::feeds::clock::now_ns()});
                            match sc.cfg.bd { Some(psbd::Gate::List { min, slots }) => { r["depth"] = v.n.into(); r["min"] = min.into(); r["slots"] = slots.into(); }
                                Some(psbd::Gate::Org(o)) => { r["src"] = "organic".into(); r["dipb"] = v.n.into(); r["qt"] = v.q.into(); r["dmin"] = o.dmin.into(); r["qmin"] = o.qmin.into(); }
                                None => {} }
                            if let Some(j) = &v91 { r["rec"] = j.bd_json(); }
                            let _ = out.send(Out::Rec(r));
                        }
                        s46.ab_rec(&out, &sh.p46, psprobe46::AB_BD, &w, slot, false);
                        if let Some(p) = s46.want(&sh.p46, "botdepth_withheld", w.id, slot, now) { probe = Some(p); break 'gates; }
                        continue 'due;
                    }
                }
            }
            // dip47 RE-ARM FLEET rule (re-arm windows only; never a probe): fewer than N fleet-shape tries on the mint in the last SLOTS slots ->
            // withheld (live) / counted (log); fail open without detector data. Lock-free: the window's copy + 4 relaxed loads
            // dip90: never a state arm's window (an RA rule: design section 3)
            rfv = psrfleet47::gate(&sh.rf, w.rearm && x90.is_none(), probe.is_some(), &w.rfl, slot, now);
            if let Some(v) = rfv { srf.note(w.id, w.mint, &v, now); if v.withhold() { sh.skip("rearm_fleet_withheld"); continue 'due; } }
            // dip49 T2 RIVAL GATE (T2 windows' real tries only): no / few rivals failing on the mint (and a young dev) -> withheld (live) /
            // counted (log); fail open on a stale fail stream / a blind feed. Lock-free: the window's copy + 5 relaxed loads
            // dip57: never a BT window's (the main loop refreshes `rg` on any armed window of a mint a rival failed on)
            // dip90: a state arm's window carries the gate's copy too: the verdict without the T2 counters; a blocked try is withheld only with
            // "<arm>_rivalgate": run (the default) and the run's gate live
            rgv = if let Some(x) = x90 { if probe.is_some() { None } else { psrival49::peek(&sh.rg, &w.rg, slot, now) }.inspect(|v| { if v.withhold() && x.rg_run { sh.skip("rival_gate_withheld"); } }) }
                else { psrival49::gate(&sh.rg, &w.rg, probe.is_some() || w.bt.is_some() || w.wf1.is_some() || p1.is_some() || lc71.is_some(), slot, now) };
            if let (Some(v), Some(x)) = (rgv, x90) { if v.withhold() && x.rg_run { continue 'due; } }
            else if let Some(v) = rgv { srg.note(w.id, w.mint, &v, now); if v.withhold() { sh.skip("rival_gate_withheld"); continue 'due; } }
            // dip62i PD7 RIVAL GATE (PD7 windows' real tries only; nothing with its flag off): rivals <= max on the mint -> counted (log) /
            // withheld (live, by the hot key only); fail open on a stale fail stream / a blind feed. Lock-free: the window's copy + 4 relaxed loads
            if let Some(x) = &w.pd7 {
                rv7 = ps62i::gate(&sh.rv7, &sh.rg, &x.rv, probe.is_some(), slot, now);
                if let Some(v) = rv7 { srv7.note(w.id, w.mint, &v, now); if v.withhold() { sh.skip(ps62i::SKIP); continue 'due; } }
            }
            // dip91 THE RECORD RULES (T2 / RE-ARM windows' real tries only; nothing with their keys absent): the slot's record; live: a slot with no
            // listed rival trying / no bounce / of a window only the release armed that does not pass now: nothing is sent
            if let Some(j) = v91.as_ref().filter(|_| probe.is_none()) { if let Some(why) = ps91_rec::slot_gate(&sh.f47.rec, j, &out, w.n, t0) { sh.skip(why); continue 'due; } }
            // dip55: an MH1 try's deadline is its armed slot itself (its limit is that slot's)
            // dip57: so is a BT try's (a fill one slot after the dump loses: the slot deadline is not optional)
            // dip61: a BT try's deadline = its armed slot + "bt_deadline_slots" (0 = dip60)
            // dip62: a WF1 try's last valid slot = its armed slot + "wf1_deadline_slots" (in the guard's data)
            let deadline = if w.mh1.is_some() { slot } else if let Some(b) = &w.bt { slot + b.sh.t61.dl() } else if let Some(x) = &w.wf1 { slot + x.dl } else { (slot + sc.cfg.deadline_slots).min(w.en_slot) };
            if deadline < slot { skp(&sh, probe, "window_over"); continue; }
            let (leader, client) = lat::leader_of(slot).unwrap_or_default();
            // dip43 B1: no pre-send try for a listed leader client (empty list: never)
            if sc.cfg.b43.skip_client(&client) { skp(&sh, probe, "skip_client"); continue; }
            // dip63: a profile window's intent: its copies (own lanes, prices, rate, shape); a probe (and every other window) goes on below
            if probe.is_none() && act63 && s63.is_prof(w.id) {
                let x = pssend63::Ix63 { w: &w, slot, now, t0, leader: &leader, client: &client, lim: lim52.or(lim55).or(lim57).or(lim62).or(lim63), ab46, leak43, bdv, rfv, rgv, rv7, lead61, p61_i: p61.i(w.id), f98 };
                pssend63::send_intent(&sh, &sc, &mut s63, &mut global, &out, &atx, x, &mut body, &mut req, &mut warned);
                continue;
            }
            let class = lat::class(&client);
            let rkey = if sc.routes.contains_key(class) { class } else { "default" };
            // dip94: a try the SEND PLAN sends on its own lanes (None: today's route; also when every lane of the plan's list is off)
            let r94 = if act94 && probe.is_none() { sp94.lanes_of(w.id, slot).filter(|i| ps94_sp1::usable(&l94, *i, sh.f47.lanes_off.load(Ordering::Acquire))) } else { None };
            let (rs, bits94) = match r94 {
                Some(i) => { let x = &mut l94[i]; (&mut x.0, &x.1[..]) }
                None => { let Some(rs) = sc.routes.get_mut(rkey) else { skp(&sh, probe, "no_route"); continue }; (rs, bits62g.get(rkey).map_or(&[][..], |v| v.as_slice())) }
            };
            if rs.is_empty() { skp(&sh, probe, "no_route"); continue; }            // parse_routes refuses empty classes; never a modulo by zero
            // dip62g: the lanes switched off ("lanes_off") are left out of the pick: it runs over the route's lanes that are on, in route
            // order, with the same rotation; none off (the key never set: one relaxed load): exactly dip62f's pick over every lane
            let off62g = sh.f47.lanes_off.load(Ordering::Acquire);
            let act62g = if off62g == 0 { None } else { ps62g::active(off62g, bits94) };
            if act62g.as_ref().is_some_and(|a| a.is_empty()) { skp(&sh, probe, "lanes_off"); continue; }      // refused by the key; never a modulo by zero
            let (rn, rk0) = ps62g::plan(&act62g, rs.len(), w.n as usize + w.id as usize);
            let at = |j: usize| ps62g::at(&act62g, j);
            let ri0 = at(rk0);
            if act62g.is_some() && bits94.get((w.n as usize + w.id as usize) % rs.len()).is_some_and(|b| b & off62g != 0) { sh.f47.lanes_moved.fetch_add(1, Ordering::Relaxed); }
            // dip43 B1: re-route OFF = exactly take_rate on the planned lane (dip42); ON: a lane-refused try takes the class's next lane with room
            let ri = if let Some(m) = &w.mh1 {
                // dip55: an MH1 try takes a lane only where it may send AND room is left above the reserve (lane and global); then its own
                // tries-per-second token. The other kinds' tokens are never the last ones it takes
                match ps55_mh1::pick(rn, rk0, |j| { let r = &mut rs[at(j)]; if !m.sh.lane_ok(&r.path.name) { return Err("mh1_lane"); } ps55_mh1::rate_ok(&global, &r.bucket, now)?;
                    take_rate(&mut global, &mut r.bucket, now, || r.path.fast_budget()) }) {
                    Ok(i) => { m.sh.tps.lock().unwrap().try_take(now); at(i) }
                    Err(why) => { skp(&sh, probe, why); continue; } }
            } else if let Some(b) = &w.bt {
                // dip57: a BT try the same way (its lanes, room above the reserve in the lane and the global bucket, then its own tps token)
                match ps57_bt::pick(rn, rk0, |j| { let r = &mut rs[at(j)]; if !b.sh.lane_ok(&r.path.name) { return Err("bt_lane"); } ps57_bt::rate_ok(&global, &r.bucket, now)?;
                    take_rate(&mut global, &mut r.bucket, now, || r.path.fast_budget()) }) {
                    Ok(i) => { b.sh.tps.lock().unwrap().try_take(now); at(i) }
                    Err(why) => { skp(&sh, probe, why); continue; } }
            } else if p1.is_some() {
                // dip63 part 3: a base PF1 try takes a lane only with room ABOVE the T2 / re-arm reserve (lane and global bucket); every lane of the
                // class's route in order from the planned one
                match ps63_pf1::pick(rn, rk0, |j| { let r = &mut rs[at(j)]; ps63_pf1::rate_ok(&global, &r.bucket, now)?; take_rate(&mut global, &mut r.bucket, now, || r.path.fast_budget()) }) {
                    Ok(i) => at(i), Err(why) => { sh.pf1.rate_skip(w.id, why); skp(&sh, probe, why); continue; } } // dip68 PF2: + the window's own rate_skip
            } else if let Some(x) = &w.wf1 {
                // dip62: a WF1 try the same way (its lanes, room above the reserve in the lane and the global bucket, then its own tps token)
                match ps62_wf1::pick(rn, rk0, |j| { let r = &mut rs[at(j)]; if !x.sh.lane_ok(&r.path.name) { return Err("wf1_lane"); } ps62_wf1::rate_ok(&global, &r.bucket, now)?;
                    take_rate(&mut global, &mut r.bucket, now, || r.path.fast_budget()) }) {
                    Ok(i) => { x.sh.tps.lock().unwrap().try_take(now); at(i) }
                    Err(why) => { skp(&sh, probe, why); continue; } }
            } else { match ps43_b::pick_route(rn, rk0, sc.cfg.b43.reroute || r94.is_some(), |j| { let r = &mut rs[at(j)]; take_rate(&mut global, &mut r.bucket, now, || r.path.fast_budget()) }) {
                Ok((i, _)) => at(i), Err(why) => { skp(&sh, probe, why); continue; } } };
            let path0 = (ri != ri0).then(|| rs[ri0].path.name.clone());
            let r = &mut rs[ri];
            // dip28: the deeper limit while another big holder is in (off: dip27's drop)
            let drop = match &lc71 { Some(l) => -l.up, None => att_drop(&w, &sc.cfg) };
            let Some((min_out, lim, _)) = lim52.or(lim55).or(lim57).or(lim62).or(lim63).or_else(|| att_limit(&w, drop)) else { skp(&sh, probe, "untradeable"); continue };
            // dip46: a probe signs the impossible min_out (the real try's stays in its record as would_min_out)
            let min_sig = if probe.is_some() { psprobe46::PROBE_MIN_OUT } else { min_out };
            // dip37: this attempt's CU limit / price / tip: its window's fee arm, the client rule on this attempt's leader (off: the run's own)
            // dip55: an MH1 try's own values over the run's recipe (no fee arm, no tier); every other window: dip54's two lines
            // dip57: a BT try likewise (the run's recipe unless its own flags are given)
            let (cu_limit, cu_price, tip, fa) = match (&w.mh1, &w.bt, &w.wf1) {
                (Some(m), _, _) => { let (l, p, t) = m.sh.fee(sc.cfg.cu_limit, sc.cfg.cu_price, sc.cfg.tip, r.path.tip(0)); (l, p, t, None) }
                (_, Some(b), _) => { let (l, p, t) = b.sh.fee(sc.cfg.cu_limit, sc.cfg.cu_price, sc.cfg.tip, r.path.tip(0)); (l, p, t, None) }
                // dip62: a WF1 try likewise (the run's recipe unless its own flags are given)
                (_, _, Some(x)) => { let (l, p, t) = x.sh.fee(sc.cfg.cu_limit, sc.cfg.cu_price, sc.cfg.tip, r.path.tip(0)); (l, p, t, None) }
                _ => psfeeab::att_fee(&sc.cfg, w.fab, &client, r.path.tip(0)),
            };
            // dip43 B2: the fee tier (off: the values above unchanged)
            let (cu_price, fa, tier) = if w.mh1.is_some() || w.bt.is_some() || w.wf1.is_some() || p1.is_some() { (cu_price, fa, None) } else { ps43_b::tier_apply(&sc.cfg.b43, &mut tctr, w.id, slot, &client, cu_price, fa) };
            // dip61: a re-arm try's own CU price ("rearm_cu_price" not set: nothing)
            let (cu_price, fa, over61) = ps61::rearm_fee(&sh.f47.rearm_cu, w.rearm, cu_price, fa);
            // dip62p: a DEVX try's own CU price on a fee-tier leader ("devx_cu_price" not set: nothing, dip62o's bytes)
            let (cu_price, fa, over62) = ps62m::devx_fee(w.pd7.as_ref().is_some_and(|x| x.var == arbx::predl7m::DEVX), tier.is_some_and(|t| t.on), cu_price, fa);
            let over61 = over61 || over62;
            // dip94: the SEND PLAN's price for this try (None: not a window of its part, a slot it does not send: the price above)
            let mut p94 = if act94 && probe.is_none() { sp94.sign(&w, slot, now, cu_price, cu_limit) } else { None };
            let (cu_price, fa) = ps94_sp1::price_of(p94.as_ref(), cu_price, fa);
            // dip96: the plan cell's CU limit and the try's Jito tip (a cell without these fields: today's, none)
            let (cu_limit, fa) = ps96_tip::limit_of(p94.as_ref(), cu_limit, fa);
            let tip96 = ps96_tip::want(p94.as_mut(), bits94.get(ri).is_some_and(|b| b & sh.f47.sp1.tip_off.load(Ordering::Acquire) != 0));
            let (no96, memo96) = (std::cell::Cell::new(""), ps96_tip::Memo::default());
            let Some((bh, bh_age)) = (*BLOCKHASH_CACHE.lock().unwrap()).map(|(h, t, _)| (h, t.elapsed())) else { skp(&sh, probe, "no_blockhash"); continue };
            if bh_age > Duration::from_secs(20) { skp(&sh, probe, "blockhash_old"); continue; }
            // dip43 C2 (ps43_guard::try_ixs): the guard at index 2 = dip42's Lighthouse deadline (guard off / the A/B's Lighthouse arm: exactly the
            // instructions below, nothing else) or snipe-guard (floors dropped from the tail if the try would exceed one packet)
            // dip16 C1 (--loaded-data-limit): the limit LAST (the roles' guard / ATA / buy / tip indices stay dip15's); nothing without it
            // dip43d: the CURVE band (live: on every window's try; "log" by the control key: the bound only recorded; off without the flag)
            // dip55: never on an MH1 try (a deep dump of the pool is what it buys behind)
            let band = sc.cfg.g43.as_ref().and_then(|g| g.curve_deep).filter(|_| w.mh1.is_none() && w.bt.is_none() && w.wf1.is_none() && p1.is_none() && w.launch.assoc_bonding_curve != [0u8; 32] && w.vtok > 0)
                .map(|d| (w.launch.assoc_bonding_curve, ps43_guard::curve_hi(w.vtok, d)));
            let band_live = band.filter(|_| !sh.g43.curve_log.load(Ordering::Relaxed));
            // dip46 A/B (holder_floors A/B'd): odd windows carry snipe-guard deadline + band, no floors (off: try_ixs_k exactly)
            let nofloors = psprobe46::Send46::bypass(&sh.p46, psprobe46::AB_FLOORS, w.id);
            // dip55: an MH1 try carries the plain Lighthouse deadline (guard config None: no snipe-guard, no holder floors)
            // dip68 CROWDEXIT live: a T2 / re-arm try whose set can fail carries OUR snipe-guard with its floors (None: today's try, one atomic)
            let cx_kind = sc.cfg.g43.is_none() && probe.is_none() && w.pd7.is_none() && w.mh1.is_none() && w.bt.is_none() && w.wf1.is_none() && p1.is_none() && lc71.is_none();
            // dip79 CROWDEXIT2 live: the WIDE set wins on the try (None: not live / no wide set that can fail: one atomic, then dip78's line)
            let cx79 = if cx_kind { ps79_cx2::live_set(w.id) } else { None };
            let is79 = cx79.is_some();
            let cx68 = if is79 { cx79 } else if cx_kind { ps68_cx::live_set(w.id) } else { None };
            let nofloors = nofloors && cx68.is_none();
            // dip79: a CROWDEXIT / CROWDEXIT2 try carries at most "guard_max_floors" floors (12: the program on chain); every other try: no cap
            let cap79 = if cx68.is_some() { ps79_cx2::max_floors() } else { usize::MAX };
            // dip79 "buy_alt": a T2 / re-arm try compiled with the buy's static lookup table (None: no table in use, one atomic: dip78's
            // bytes; a try of another kind never; the A/B's other half and a too-small loaded-data limit: marked, without the table)
            let a79 = ps79_alt::for_try(w.id, speed16::loaded_limit(), || probe.is_none() && w.pd7.is_none() && w.mh1.is_none() && w.bt.is_none() && w.wf1.is_none() && p1.is_none() && lc71.is_none() && !ps69_sch::is_win(w.id));
            let alt79 = a79.as_ref().and_then(|t| t.alt(&w.launch.buyback_fee_recipient));
            let alts79: &[&build::Alt] = match &alt79 { Some(a) => std::slice::from_ref(a), None => &[] };
            // the tip account stays a static key whatever a table holds (block engines read the tip from the static keys only)
            let keep96 = [tip.map_or([0; 32], |t| t.0), tip96.map_or([0; 32], |t| t.0)];
            let keep79: &[Pk] = match (&alt79, &tip, &tip96) { (Some(_), Some(_), None) => &keep96[..1], (Some(_), None, Some(_)) => &keep96[1..], (Some(_), Some(_), Some(_)) => &keep96[..], _ => &[] };
            let gt = if let Some(l) = &lc71 {
                // dip71: an LC try = OUR snipe-guard ASSERT (deadline + one 1-token floor per leader, max_viol n - 1) at index 2, no band
                ps43_guard::try_ixs_k46(Some(&l.g), w.id, false, false, &l.h, t0, sc.user, deadline, bh, None, |d| guard_ix_enc(sc.guard, d), |gix| {
                    let (mut ixs, roles) = att_ixs_fee(sc.user, &w, min_sig, cu_limit, cu_price, gix, tip);
                    speed16::add_ll(&mut ixs, speed16::loaded_limit());
                    (ixs, roles)
                })
            } else {
            // dip96: built through ps96_tip::build: a planned tip last of all, floors dropped for it; every other try: exactly one call, as before
            ps96_tip::build(p94.as_mut(), cap79, tip96, sp94.min_floors(), &no96, |g| build::compile_v0(sc.user, &g.ixs, bh, alts79, keep79).is_ok_and(|m| m.bytes.len() + 65 <= 1232), |cap79, tip96|
            ps43_guard::try_ixs_k79(cx68.as_ref().map(|c| &c.g).or(sc.cfg.g43.as_ref().filter(|_| w.mh1.is_none() && w.bt.is_none() && w.wf1.is_none() && p1.is_none())), w.id, w.rearm, nofloors, cx68.as_ref().map_or(&w.g43, |c| &c.h), t0, sc.user, deadline, bh, band_live, cap79, cx68.as_ref().and_then(|c| c.ga), alts79, keep79, |d| guard_ix_enc(sc.guard, d), |gix| {
                let (mut ixs, roles) = ps96_tip::body(&memo96, tip96.is_some(), gix, |gix| {
                    let (mut ixs, mut roles) = att_ixs_fee(sc.user, &w, min_sig, cu_limit, cu_price, gix, tip);
                    // dip52b: a PRE-DL7 window's holder check right after the guard (every other window: nothing, dip51b's bytes)
                    ps52_predl7::add_holder(w.pd7.as_ref(), w.n, &mut ixs, &mut roles);
                    speed16::add_ll(&mut ixs, speed16::loaded_limit());
                    (ixs, roles)
                });
                ps96_tip::put(&mut ixs, sc.user, tip96, &no96);
                (ixs, roles)
            }))
            };
            // dip71: an LC try goes out only with EVERY leader floor (a try that cannot carry them all would buy without the leader check)
            if lc71.as_ref().is_some_and(|l| !gt.used || gt.nf != l.h.n as usize) { skp(&sh, probe, "lc_guard_size"); continue; }
            let (ixs, roles) = (&gt.ixs, gt.roles);
            // dip62n: an HM1 try never goes out without its holder check instruction (nothing for every other window)
            if w.pd7.as_ref().is_some_and(|x| x.h.is_some()) && !pshm1::has_check(ixs, w.pd7.as_ref().and_then(|x| x.hold).map(|h| h.0)) { skp(&sh, probe, "hm1_no_check"); continue; }
            // dip62: a WF1 try's own bytes: OUR guard first with this try's slice of the watched accounts, then the creation / buy / tip, as
            // a v1 transaction (or the legacy fallback). Every other window: the lines of dip61 in the else arm
            let (raw, roles, sig) = if let Some(x) = &w.wf1 {
                match ps62_wf1::build_try(x, sc.user, &sc.key, &w.launch, slice62, w.spend, min_sig, cu_limit, cu_price, tip, bh, x.loaded) {
                    Ok(v) => v, Err(e) => { skp(&sh, probe, "build_error"); warn_once(&out, &mut warned, "wf1_build", &e); continue; } }
            } else {
            let raw = match build::compile_v0(sc.user, ixs, bh, alts79, keep79) { Ok(m) => build::sign(&m, &sc.key), Err(e) => { skp(&sh, probe, "build_error"); warn_once(&out, &mut warned, "build", &e); continue; } };
            if raw.len() > 1232 { skp(&sh, probe, "too_big"); warn_once(&out, &mut warned, "size", &format!("{} bytes", raw.len())); continue; }
            let mut sig = [0u8; 64]; sig.copy_from_slice(&raw[1..65]);
            (raw, roles, sig)
            };
            if let Err(e) = r.path.check(&raw) { skp(&sh, probe, "path_check"); warn_once(&out, &mut warned, &r.path.name, &format!("{e:#}")); continue; }
            // dip43d: a Lighthouse-arm try carrying snipe-guard (the band): noted before it is registered, so its guard failure is decoded
            if gt.l_arm { ps43_guard::sg_l_note(&sig); }
            // dip68: a CROWDEXIT try's guard failure is decoded at its landing (as the band's)
            if cx68.is_some() && gt.used { ps43_guard::sg_l_note(&sig); }
            // dip71: an LC try's guard failure (no leader holds: "floors") is decoded at its landing too
            if lc71.is_some() && gt.used { ps43_guard::sg_l_note(&sig); }
            let seq = sh.seq.fetch_add(1, Ordering::Relaxed) + 1;
            let tag = pl::PS_TAG | seq;
            let t_send = arbx::feeds::clock::now_ns();
            let t1 = arbx::fast::mono_ns();
            let x46 = psprobe46::X46 { probe, ab: ab46, spend: w.spend, fr: w.fr, sv: w.vsol, st: w.vtok, min: min_out };
            // dip63: a base cell of an A/B carries its cell (None: every other try, dip62s's record)
            let sp63 = if act63 && probe.is_none() { s63.base_tag(w.id) } else { None };
            let mut a = Att { sp: sp63, w: w.id, n: w.n, mint: w.mint, sig, tag, path: r.path.name.clone(), client: client.clone(), slot, deadline, lim, min_out: min_sig, p_sign: w.vsol as f64 / w.vtok.max(1) as f64,
                sign_pos: w.pos, t_send, roles, tip: tip.map_or(0, |t| t.1) + p94.as_ref().map_or(0, |t| t.t.x.tip), wst: "dry", ob6: w.ob6, grd: w.grd, fa, bd: bdv, x46, rf: rfv, rg: rgv, rv7 };
            // registered BEFORE the write: the main loop knows the signature before its landing can arrive
            // dip43 B2: a tiered try's failed fee for the main loop's fallback (nothing with the tier off)
            // dip94: a planned try's too; and the try's part of the plan BEFORE the try itself is registered (nothing with the plan off)
            if let Some(t) = &p94 { let _ = sh.f47.sp1.tx.send(t.t); }
            // dip98: the try's flags and size likewise (nothing without its keys)
            if let Some(t) = f98.as_ref().filter(|_| probe.is_none()) { let _ = sh.f47.fs98.tx.send(*t); }
            if tier.is_some_and(|t| t.on) || over61 || p94.as_ref().is_some_and(|t| t.price.is_some() || t.t.x.cu > 0) { ps43_b::tier_fee_note(&sig, psfeeab::fail_fee(cu_limit, cu_price)); }
            if !sc.cfg.dry {
                let _ = atx.send(a.clone());
                // dip43 B1 --presend-live-single-token on: the async send takes no second rate token (off: dip42's send_one)
                a.wst = if sc.cfg.b43.single_token { ps43_b::send_one_prepaid(r, &raw, tag, &sc.handle, &mut body, &mut req) } else { send_one(r, &raw, tag, &sc.handle, &mut body, &mut req) };
                if let Some(m) = &w.mh1 { m.sh.sent.fetch_add(1, Ordering::Relaxed); } else if let Some(b) = &w.bt { b.sh.sent[(b.kind & 1) as usize].fetch_add(1, Ordering::Relaxed); } else if let Some(x) = &w.wf1 { x.sh.sent.fetch_add(1, Ordering::Relaxed); } else if p1.is_some() { sh.pf1.sent.fetch_add(1, Ordering::Relaxed); } else if probe.is_none() { sh.sent.fetch_add(1, Ordering::Relaxed); } else { sh.p46.sent.fetch_add(1, Ordering::Relaxed); }
            } else if let Some(m) = &w.mh1 { m.sh.dry.fetch_add(1, Ordering::Relaxed); } else if let Some(b) = &w.bt { b.sh.dry[(b.kind & 1) as usize].fetch_add(1, Ordering::Relaxed); } else if let Some(x) = &w.wf1 { x.sh.dry.fetch_add(1, Ordering::Relaxed); } else if p1.is_some() { sh.pf1.dry.fetch_add(1, Ordering::Relaxed); } else if probe.is_none() { sh.dry.fetch_add(1, Ordering::Relaxed); } else { sh.p46.dry.fetch_add(1, Ordering::Relaxed); }
            // dip43 (nothing with their flags off): A8 the window's try went out; A10 its would-hold (never a probe's)
            if probe.is_none() && w.mh1.is_none() && w.bt.is_none() && w.wf1.is_none() && p1.is_none() { ps43::acct_sent(&sh.g43); }
            if let (Some(why), None) = (leak43, probe) { ps43::leak_note(&sh.g43, &a.sig, why); }
            let t2 = arbx::fast::mono_ns();
            sh.build_us.lock().unwrap().add(((t1 - t0) as f64 / 1e3) as f32);
            let mut rec = serde_json::json!({"ev": "presend_attempt", "w": a.w, "n": a.n, "mint": b58(&a.mint), "sig": bs58::encode(&a.sig).into_string(), "tag": seq,
                "path": a.path, "client": a.client, "leader": leader.chars().take(8).collect::<String>(), "slot": slot, "deadline": deadline, "en_slot": w.en_slot,
                "vsol": w.vsol, "vtok": w.vtok, "p": a.p_sign, "lim": lim, "min_out": min_out, "spend": w.spend, "tip": a.tip, "cu": cu_limit, "cu_price": cu_price,
                "pos": [w.pos.0, w.pos.1, w.pos.2], "t": t_send, "w_status": a.wst, "dry": sc.cfg.dry, "build_us": (t1 - t0) as f64 / 1e3, "write_us": (t2 - t1) as f64 / 1e3,
                "bh_age_ms": bh_age.as_secs_f64() * 1e3, "bytes": raw.len()});
            // dip26: a re-arm window's attempt says so (T2 attempts: dip25's record)
            // dip90: a state arm's window (a re-arm-path window) says its own kind
            if w.rearm { rec["kind"] = (match x90 { Some(x) => ps90_x::KINDS[x.arm as usize], None => "rearm" }).into(); }
            // dip69: an SCH window's try says so (one relaxed load while SCH has no live window)
            else if ps69_sch::is_win(w.id) { rec["kind"] = "sch".into(); }
            // dip71: an LC window's try says so, with the guard it carried
            else if let Some(l) = &lc71 { rec["kind"] = "lc".into(); rec["lc"] = ps71_lc::try_json(l, gt.nf, raw.len()); }
            // dip52: a PRE-DL7 window's try says so, with the reference it signed on
            if let Some(x) = &w.pd7 { rec["kind"] = arbx::predl7::KINDS[x.var as usize].into(); rec["predl7"] = serde_json::json!({"ref_vsol": x.ref_vsol, "holder_bal": x.bal,
                "check": x.hold.map(|_| ps52_predl7::check_of(w.n)), "ceiling": x.hold.map(|h| h.1), "holder_acct": x.hold.map(|h| b58(&h.0))}); }
            // dip55: an MH1 window's try says so, with the armed slot and the slot-start reference it signed on
            if let Some(m) = &w.mh1 { let rf = m.refs[(slot.saturating_sub(m.lo) as usize).min(ps55_mh1::NREF - 1)];
                rec["kind"] = "mh1".into(); rec["mh1"] = serde_json::json!({"armed": [m.lo, m.hi], "armed_slot": slot, "ref_vsol": rf.0, "ref_vtok": rf.1, "size": m.size, "limit": m.limit}); }
            // dip57: a BT window's try says so, with the state, the armed slot and the reference it signed on
            if let Some(b) = &w.bt { rec["kind"] = ps57_bt::KEY[(b.kind & 1) as usize].into();
                rec["bt"] = serde_json::json!({"state": b.s, "armed": [b.lo, b.hi], "armed_slot": slot, "ref_vsol": b.rf.0, "ref_vtok": b.rf.1, "fr": b.fr, "size": b.size, "exec_slot": b.sh.exec_slot.load(Ordering::Relaxed)});
                // dip61: only what is set (nothing set: dip60's record)
                if deadline > slot { rec["bt"]["dl"] = (deadline - slot).into(); }
                if b.sh.t61.gap_ns() > 0 { rec["bt"]["gap_ms"] = (b.sh.t61.gap_ns() / 1_000_000).into(); rec["bt"]["i"] = p61.i(w.id).into(); }
                if lead61 { rec["bt"]["lead"] = true.into(); b.sh.t61.lead_sent.fetch_add(1, Ordering::Relaxed); } }
            if over61 { rec["cu_over"] = (if over62 { "devx" } else { "rearm" }).into(); }
            // dip62: a WF1 window's try says so, with the armed slot, the guard's values and the slice it carries
            if let Some(x) = &w.wf1 { rec["kind"] = "wf1".into();
                rec["wf1"] = serde_json::json!({"armed_slot": x.slot, "last_valid": deadline, "ref_vsol": x.rf.0, "ref_vtok": x.rf.1, "B": x.b, "T": x.t, "fr": x.fr, "size": x.size, "try": slice62, "of": x.slices.len(),
                    "watched": x.slices.get(slice62).map_or(0, |v| v.len()), "active_try": x.active && slice62 + 1 == x.slices.len(), "format": if x.legacy { "legacy" } else { "v1" }}); }
            // dip63 part 3: a PF1 window's try says so, with its first slot and its own drop
            if let (Some(t), Some(p)) = (m1t, p1) { let k = if ps87_mc3::is_win(w.id) { "mc3" } else { "mc1" }; rec["kind"] = k.into(); rec[k] = serde_json::json!({"first_slot": p.lo, "tier": t.i, "drop": t.drop, "size": w.spend}); }
            else if let Some(p) = p1 { rec["kind"] = "pf1".into(); rec["pf1"] = serde_json::json!({"first_slot": p.lo, "drop": p.drop, "size": w.spend}); }
            // dip28: the drop used, only with the deeper limit on
            else if sc.cfg.deep_drop > 0.0 { rec["drop"] = drop.into(); rec["ob6"] = (w.ob6 as f64).into(); }
            // dip37: only with the fee A/B on
            if let Some(f) = &a.fa { f.put(&mut rec, a.tip); }
            // dip39: the bot depth verdict (only with the gate on; "ok": false = no list, sent)
            if let (Some(v), Some(g)) = (bdv, sc.cfg.bd.as_ref()) { rec["botdepth"] = v.json(g); }
            // dip47: the re-arm fleet rule's verdict (only with the rule on, re-arm windows)
            if let Some(v) = rfv { rec["rearm_fleet"] = v.json(); }
            if let Some(v) = rgv { rec["rival_gate"] = v.json(); }
            // dip62i: the PD7 rival gate's verdict (only with the gate on, PD7 windows)
            if let Some(v) = rv7 { rec["pd7_rival"] = v.json(); }
            // dip43 B1 / B2: only when re-routed / with the tier on
            if let Some(p0) = path0 { rec["path_orig"] = p0.into(); }
            if let Some(t) = tier { rec["tier"] = t.json(); }
            // dip43 C2: which guard, floors carried / why none (only with --presend-live-guard deadline | holders)
            if let Some(g) = sc.cfg.g43.as_ref().filter(|_| w.mh1.is_none() && w.bt.is_none() && w.wf1.is_none() && p1.is_none()) {
                let mut j = if gt.l_arm { serde_json::json!({"mode": "deadline", "arm": "L", "n_floors": 0}) }
                    else if gt.rearm_nf { serde_json::json!({"mode": "deadline", "arm": "R", "n_floors": 0, "why": "rearm_no_floors"}) }
                    else { g.rec(gt.used, &w.g43, gt.nf, gt.dropped, &gt.ixs[roles.guard.unwrap_or(2) as usize], t0) };
                // dip43d: the band's bound on the curve's token account (curve_hi = carried; curve_would_hi = control key "log")
                match (gt.curve_hi, band) { (Some(hi), _) => { j["curve_hi"] = hi.into(); } (None, Some((_, hi))) => { j["curve_would_hi"] = hi.into(); } _ => {} }
                // dip46: a holder_floors A/B bypass (odd window: deadline + band, no floors)
                if gt.ab_nf { j["ab46"] = "bypass".into(); j["n_floors"] = 0.into(); j["reason"] = "ab46_bypass".into(); }
                rec["guard"] = j;
            }
            // dip68 CROWDEXIT live: the guard this try carried (nothing for any other try)
            if let Some(c) = &cx68 {
                // dip79: a try that carried the WIDE set's guard says so (its own field; CROWDEXIT's try field only on its own tries)
                if is79 { rec["crowdexit2"] = ps79_cx2::try_json(c, gt.nf, gt.dropped); ps79_cx2::note_try(&sig, gt.nf, gt.dropped); }
                else { rec["crowdexit"] = ps68_cx::try_json(c, gt.nf, gt.dropped); ps68_cx::note_try(gt.nf, gt.dropped); }
            }
            // dip79 "buy_alt": the try's mark (only with a table in use)
            if let Some(t) = &a79 { t.note(&sig, &mut rec); }
            // dip46: a real try that bypassed A/B'd filters says which; a PROBE's record is presend_live_probe (the real try's limit and min_out kept)
            if ab46 != 0 { rec["ab46"] = psprobe46::ab_names(ab46).into(); }
            // dip63: a base A/B cell's try (nothing for every other try)
            if let Some(st) = &a.sp { st.put(&mut rec); sh.sp63.cnt.add(&st.key(), pssend63::C_TRIES, 1); }
            // dip90 part 3 GATE TAP (one relaxed load with the tap off; the try is already with its lane): a T2 / RA try's record gets the token's
            // gate tries ("gate"); with "ra_gate": log an RA try's would-verdict ("ra_gate"). Nothing is withheld in this build
            if probe.is_none() && sh.f47.gate.on.load(Ordering::Relaxed) { ps90_gate::att_rec(&sh.f47.gate, &mut rec, w.id, w.n, &w.mint, slot, t2); }
            // dip91 (one relaxed load with every rec key absent; the try is already with its lane): its record verdict ("rec")
            if probe.is_none() && sh.f47.rec.on.load(Ordering::Relaxed) { ps91_rec::att_rec(&sh.f47.rec, &mut rec, w.id, w.n); }
            // dip98: its flags and size (nothing without its keys)
            if let Some(t) = f98.as_ref().filter(|_| probe.is_none()) { rec["fsz"] = t.json(); }
            // dip93: SEER's try: its slot's score and record numbers
            if x90.is_some() { ps93_both::att_rec(&sh.f47.both, &mut rec, w.id, slot); }
            // dip94 (the try is already with its lane): its part of the SEND PLAN ("sp1"), and once per covered slot what the plan sends there
            if let Some(t) = &p94 { sp94.note(&out, &mut rec, t, &client, if let Some(x) = x90 { ps90_x::KINDS[x.arm as usize] } else if w.rearm { "rearm" } else { "T2" }); }
            if let Some(p) = probe {
                rec["ev"] = "presend_live_probe".into(); rec["filter"] = p.into(); rec["kind"] = (if w.rearm { "rearm" } else { "T2" }).into();
                rec["would_limit"] = lim.into(); rec["would_min_out"] = min_out.into(); rec["min_out"] = psprobe46::PROBE_MIN_OUT.into();
                if let Some(k) = psprobe46::kind_of(p) { *sh.p46.by_kind.lock().unwrap().entry(k).or_default() += 1; }
            }
            let _ = out.send(Out::Rec(rec));
            // dip105 GBX (one relaxed load without the key "gbx"; the normal try is with its lane and recorded): on a connected leader's slot the
            // try's copy as a one-transaction bundle, built and recorded (dip107: and SENT while "gbx" is live). Only a plain T2 / RE-ARM / state-arm try
            if ps105_gbx::Snd105::on(&sh) && probe.is_none() && w.mh1.is_none() && w.bt.is_none() && w.wf1.is_none() && w.pd7.is_none() && p1.is_none() && lc71.is_none() {
                g105.twin(&sh, &sc, &out, &atx, ps105_gbx::Try { w: &w, att: &a, slot, leader: &leader, ixs, bh, alts: alts79, keep: keep79, own: None }, |i| p94.as_ref().and_then(|t| sp94.gbx_fee(t, i)));
            }
        }
        // dip78 MC2: its due tries LAST of the pass (lowest priority: the shared buckets only above their reserve, then its own cap)
        for (w, m) in due2 { ps78_mc2::send_try(&sh, &mut sc, &mut global, &mut tctr, &out, &atx, &w, m, slot, arbx::fast::mono_ns(), &bits62g, &mut body, &mut req, &mut warned); }
        if sh.m2.n_wins() > 0 { m2s.gc(&sh.m2); }
        // dip81 LC1: its queue LAST of all (the shared buckets only above their reserve, its own hard cap, ONE try built per pass)
        if !l1s.q.is_empty() { ps81_lc1::send_pass(&sh, &mut sc, &mut global, &out, &atx, &mut l1s.q, l1len, &bits62g, &mut body, &mut req, &mut warned); }
        if sh.lc1.n_wins() > 0 { l1s.gc(&sh.lc1); sh.lc1.note_n("lc1_late_offset", l1s.take_late()); }
        // dip82 KESTREL: its queue LAST of all (after LC1's), one try per pass
        if !kq.is_empty() { ps82_kestrel::send_pass(&sh, &mut sc, &mut global, &out, &atx, &mut kq, &bits62g, &mut body, &mut req, &mut warned); }
        // dip102 SELLER: the very last, one try per pass
        if !slq.is_empty() { ps101_sl1live::send_pass(&sh, &mut g105, &mut sc, &mut global, &out, &atx, &mut slq, if act94 { Some((&mut sp94, &mut l94)) } else { None }, &bits62g, &mut body, &mut req, &mut warned); }
        // dip112: SWEEP's: only in a pass without a due try of SELLER's
        else if !slqw.is_empty() { ps101_sl1live::send_pass(&sh, &mut g105, &mut sc, &mut global, &out, &atx, &mut slqw, if act94 { Some((&mut sp94, &mut l94)) } else { None }, &bits62g, &mut body, &mut req, &mut warned); }
        // dip111: SELLER2's: only in a pass without a due try of SELLER's
        else if !slq2.is_empty() { ps101_sl1live::send_pass(&sh, &mut g105, &mut sc, &mut global, &out, &atx, &mut slq2, if act94 { Some((&mut sp94, &mut l94)) } else { None }, &bits62g, &mut body, &mut req, &mut warned); }
        // dip114: SELLER 3's: only in a pass without a due try of the three
        else if !slq3.is_empty() { ps101_sl1live::send_pass(&sh, &mut g105, &mut sc, &mut global, &out, &atx, &mut slq3, if act94 { Some((&mut sp94, &mut l94)) } else { None }, &bits62g, &mut body, &mut req, &mut warned); }
        // dip115: MARKHOR 2's, last
        else if !slqm.is_empty() { ps101_sl1live::send_pass(&sh, &mut g105, &mut sc, &mut global, &out, &atx, &mut slqm, if act94 { Some((&mut sp94, &mut l94)) } else { None }, &bits62g, &mut body, &mut req, &mut warned); }
        // idle: 5 ms steps; armed: 0.5 ms (the pace's resolution)
        std::thread::sleep(if any { Duration::from_micros(500) } else { Duration::from_millis(5) });
    }
    sh.exited.store(true, Ordering::SeqCst);
}

/// dip46: a due try not sent, why: a real try's into the not-sent counts (Shared::skip, dip43g's), a probe's into the probe's own
#[inline]
fn skp(sh: &Shared, probe: Option<&'static str>, why: &'static str) { if probe.is_none() { sh.skip(why) } else { psprobe46::refused(&sh.p46, why) } }

/// dip37c the per-send blocklist's check of a due send (the window's cached listed holder; counted): Some((wallet, %, live)) = withhold when
/// live, log only otherwise; None = no listed holder (or the blocklist / its per-send check off). dip110 `ra`: RE-ARM's own window (no state arm's): its own key
/// "blocklist_send_ra" decides once it is set
#[inline]
fn bl_send_check(sh: &Shared, w: &SWin, ra: bool) -> Option<(Pk, f32, bool)> {
    let (bw, bp) = w.blk?;
    let live = sh.f47.bl_send_ra().filter(|_| ra).unwrap_or_else(|| sh.bl_send_live.load(Ordering::Relaxed));
    let k = w.rearm as usize;
    if live { sh.bl_withheld[k].fetch_add(1, Ordering::Relaxed); } else { sh.bl_would[k].fetch_add(1, Ordering::Relaxed); }
    Some((bw, bp, live))
}

/// dip31 the circuit breaker's setting (see Cfg::breaker): `n` losses of at least `loss` lamports within `win_ns`, then `pause_ns` without
/// new buys; n = 0: off. dip62j: `bps` > 0 = the loss threshold is that share of the position's COST (basis points; `loss` is then 0)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Breaker { pub n: u32, pub loss: i64, pub win_ns: u64, pub pause_ns: u64, pub bps: u32 }
impl Breaker {
    pub fn on(&self) -> bool { self.n > 0 }
    /// "N:L:W:P" = losses, SOL (dip62j: or a percent of the position's cost, "14%"), minutes, minutes
    pub fn parse(s: &str) -> Result<Breaker> {
        let v: Vec<&str> = s.split(':').collect();
        let bad = || anyhow::anyhow!("--presend-live-breaker N:L:W:P (losses 1..10, loss SOL in (0, 1] or a percent of the position's cost in (0, 100] with %, window minutes 1..240, pause minutes 1..1440), e.g. 2:0.2:10:30 or 2:14%:30:45; got '{s}'");
        if v.len() != 4 { return Err(bad()); }
        let n: u32 = v[0].parse().map_err(|_| bad())?;
        let (w, p): (u64, u64) = (v[2].parse().map_err(|_| bad())?, v[3].parse().map_err(|_| bad())?);
        if !(1..=10).contains(&n) || !(1..=240).contains(&w) || !(1..=1440).contains(&p) { return Err(bad()); }
        // dip62j: a trailing % = percent of the position's cost
        if let Some(pc) = v[1].strip_suffix('%') {
            let x: f64 = pc.parse().map_err(|_| bad())?;
            let bps = (x * 100.0).round();
            if !(x.is_finite() && x > 0.0 && x <= 100.0) || bps < 1.0 { return Err(bad()); }
            return Ok(Breaker { n, loss: 0, win_ns: w * 60_000_000_000, pause_ns: p * 60_000_000_000, bps: bps as u32 });
        }
        let l: f64 = v[1].parse().map_err(|_| bad())?;
        if !(l > 0.0 && l <= 1.0) { return Err(bad()); }
        Ok(Breaker { n, loss: (l * 1e9).round() as i64, win_ns: w * 60_000_000_000, pause_ns: p * 60_000_000_000, bps: 0 })
    }
    /// the threshold as the flag writes it: SOL, or the percent with %
    pub fn thr(&self) -> String { if self.bps > 0 { format!("{}%", self.bps as f64 / 100.0) } else { format!("{}", self.loss as f64 / 1e9) } }
    pub fn spec(&self) -> String { format!("{}:{}:{}:{}", self.n, self.thr(), self.win_ns / 60_000_000_000, self.pause_ns / 60_000_000_000) }
    /// dip62j: the rule in words (the lines)
    pub fn desc(&self) -> String {
        if !self.on() { return "off".into(); }
        format!("{} losses of >= {} within {} min -> no new buys for {} min", self.n, if self.bps > 0 { format!("{} of the position's cost", self.thr()) } else { format!("{} SOL", self.thr()) },
            self.win_ns / 60_000_000_000, self.pause_ns / 60_000_000_000)
    }
    /// dip62j: this realized P&L counts as a loss of the rule (`cost` = the position's cost, lamports; a percent rule never counts without it)
    pub fn hit(&self, pnl: i64, cost: u64) -> bool {
        if self.bps > 0 { cost > 0 && pnl < 0 && (pnl.unsigned_abs() as u128) * 10_000 >= (self.bps as u128) * (cost as u128) } else { pnl <= -self.loss }
    }
}

/// dip31: no new buys now (the breaker's pause runs)
#[inline]
fn breaker_paused(sh: &Shared) -> bool { arbx::fast::mono_ns() < sh.brk_until.load(Ordering::Relaxed) && !sh.g43.brk_log.load(Ordering::Relaxed) }

/// dip31: a realized P&L (lamports) into the breaker at `now` (mono ns): Some(losses in the window) when it trips now (the pause
/// then runs to now + pause; the window starts empty again)
fn breaker_note(sh: &Shared, b: &Breaker, pnl: i64, now: u64) -> Option<usize> { breaker_note_c(sh, b, pnl, 0, now) }
/// dip62j: the same with the position's cost (lamports; what a percent rule measures the loss against)
fn breaker_note_c(sh: &Shared, b: &Breaker, pnl: i64, cost: u64, now: u64) -> Option<usize> {
    if !b.on() || !b.hit(pnl, cost) { return None; }
    let mut q = sh.brk_losses.lock().unwrap();
    q.push_back(now);
    while q.front().is_some_and(|t| now.saturating_sub(*t) > b.win_ns) { q.pop_front(); }
    if q.len() < b.n as usize { return None; }
    let n = q.len();
    q.clear();
    sh.brk_until.fetch_max(now + b.pause_ns, Ordering::SeqCst);
    sh.brk_trips.fetch_add(1, Ordering::SeqCst);
    Some(n)
}

/// dip32 --presend-live-cr-unfollowed K:H -> (K, H in ns): K 1..10 positions, H 1..168 hours
fn cr_unf_parse(s: &str) -> Result<(usize, u64)> {
    let bad = || anyhow::anyhow!("--presend-live-cr-unfollowed K:H (last K positions 1..10 within H hours 1..168), e.g. 3:24; got '{s}'");
    let (k, h) = s.split_once(':').ok_or_else(bad)?;
    let (k, h): (usize, u64) = (k.parse().map_err(|_| bad())?, h.parse().map_err(|_| bad())?);
    if !(1..=10).contains(&k) || !(1..=168).contains(&h) { return Err(bad()); }
    Ok((k, h * 3_600_000_000_000))
}

/// dip32 --presend-live-tag-wallets W,W,... -> the wallets (1..8 base58 keys)
fn tag_parse(s: &str) -> Result<Vec<Pk>> {
    let v: Vec<Pk> = s.split(',').filter(|x| !x.is_empty()).map(|x| bs58::decode(x).into_vec().ok().and_then(|b| <[u8; 32]>::try_from(b).ok())
        .ok_or_else(|| anyhow::anyhow!("--presend-live-tag-wallets: '{x}' is not a wallet"))).collect::<Result<_>>()?;
    if v.is_empty() || v.len() > 8 { bail!("--presend-live-tag-wallets takes 1..8 wallets, comma-separated"); }
    Ok(v)
}

/// dip32 (tag log): the program 41Pr4XqEcmgV1PqZF9yccpuFvxF7PpKLGfTD9jWJBn1q (9pQQ study: trades routed through it draw 9pQQ's buys)
pub const P41: Pk = [44, 172, 228, 135, 168, 166, 182, 194, 127, 108, 185, 187, 34, 123, 88, 184, 191, 180, 103, 124, 128, 239, 230, 73, 232, 186, 96, 78, 16, 4, 16, 196];

/// dip32 (tag log): the listed wallets' history on `mint` (only those that traded it); None when none did
fn tags_json(det: &pl::Detector, mint: &Pk, ws: &[Pk]) -> Option<serde_json::Value> {
    let mut m = serde_json::Map::new();
    for w in ws {
        if let Some((n, bal, fb)) = det.wal_hist(mint, w) {
            if n == 0 { continue; }
            m.insert(b58(w)[..8].to_string(), serde_json::json!({"n": n, "hold": bal > 0, "rt": fb > 0 && bal <= 0}));
        }
    }
    (!m.is_empty()).then_some(serde_json::Value::Object(m))
}

/// dip32 --presend-live-cr-loss N:SOL -> (N, SOL in lamports): N 1..20 positions, SOL in (0, 5]
fn cr_loss_parse(s: &str) -> Result<(u32, i64)> {
    let bad = || anyhow::anyhow!("--presend-live-cr-loss N:SOL (positions 1..20, realized sum SOL in (0, 5]), e.g. 2:0.05; got '{s}'");
    let (n, v) = s.split_once(':').ok_or_else(bad)?;
    let (n, v): (u32, f64) = (n.parse().map_err(|_| bad())?, v.parse().map_err(|_| bad())?);
    if !(1..=20).contains(&n) || !(v > 0.0 && v <= 5.0) { return Err(bad()); }
    Ok((n, (v * 1e9).round() as i64))
}

/// dip34 --presend-live-cr-earn-log K -> K (the paper credit's factor, in (0, 1])
fn cr_earn_parse(s: &str) -> Result<f64> {
    match s.parse::<f64>() {
        Ok(k) if k > 0.0 && k <= 1.0 => Ok(k),
        _ => bail!("--presend-live-cr-earn-log K (the paper credit's factor in (0, 1], e.g. 0.5); got '{s}'"),
    }
}

/// dip34 --presend-live-seen-log [H] -> H hours in (0, 48]; no value (absent, or the next flag) = 3
fn seen_parse(s: Option<&str>) -> Result<f64> {
    match s {
        None => Ok(3.0),
        Some(x) if x.starts_with("--") => Ok(3.0),
        Some(x) => match x.parse::<f64>() {
            Ok(h) if h > 0.0 && h <= 48.0 => Ok(h),
            _ => bail!("--presend-live-seen-log [H] (hours in (0, 48], default 3); got '{x}'"),
        },
    }
}

/// dip32: the most positions a creator's history keeps (the K of the unfollowed rule is <= 10); the realized sum counts them all
pub const CR_KEEP: usize = 10;
/// dip32: the creator state's save period (slots, ~10 min)
pub const CR_SAVE_SLOTS: u64 = 1500;

/// dip32: one creator's history: the realized sum and count over ALL our positions on its tokens, and the last CR_KEEP of them as
/// (known at: epoch ns, realized lamports, followed). dip34 (--presend-live-cr-earn-log): `ps` / `pn` = the PAPER credits of its
/// cr_loss-skipped windows (lamports, count; 0 without the flag; never part of `sum` / `n`)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CrHist { pub sum: i64, pub n: u32, pub h: VecDeque<(u64, i64, bool)>, pub ps: i64, pub pn: u32 }
impl CrHist {
    /// dip34 the earn-back rule (log-only): would the loss ledger with the paper credits counted still block? -> trade = !block
    pub fn earn_trade(&self, n_min: u32, loss: i64) -> bool { !(self.n >= n_min && self.sum + self.ps <= -loss) }
    pub fn add(&mut self, t: u64, pnl: i64, followed: bool) {
        self.sum += pnl;
        self.n += 1;
        self.h.push_back((t, pnl, followed));
        while self.h.len() > CR_KEEP { self.h.pop_front(); }
    }
    /// QUIET3-B: the last <= k positions known before `t0` and not older than `h_ns` were ALL not followed (none: false)
    pub fn unfollowed(&self, t0: u64, k: usize, h_ns: u64) -> bool {
        let mut v: Vec<&(u64, i64, bool)> = self.h.iter().filter(|e| e.0 < t0 && e.0.saturating_add(h_ns) >= t0).collect();
        v.sort_by_key(|e| e.0);
        let last = &v[v.len().saturating_sub(k)..];
        !last.is_empty() && last.iter().all(|e| !e.2)
    }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"n": self.n, "sum": self.sum as f64 / 1e9, "last": self.h.iter().rev().take(3).map(|e| serde_json::json!([e.1 as f64 / 1e9, e.2])).collect::<Vec<_>>()})
    }
}

/// dip32: the creator gate at an arm (T2: `t0` = the trigger's arrival; re-arm: the check's): Some(the skip: "loss" / "unfollowed")
/// and the creator's history for the records (None: no creator / no history)
fn cr_gate(sh: &Shared, cfg: &Cfg, creator: Option<Pk>, t0: u64) -> (Option<&'static str>, Option<serde_json::Value>) {
    let Some(c) = creator else { return (None, None) };
    let g = sh.cr.lock().unwrap();
    let Some(h) = g.get(&c) else { return (None, None) };
    let why = if cfg.cr_loss > 0 && h.n >= cfg.cr_loss_n && h.sum <= -cfg.cr_loss { Some("loss") }
        else if cfg.cr_unf.is_some_and(|(k, hn)| h.unfollowed(t0, k, hn)) { Some("unfollowed") } else { None };
    // QUIET3-B as a log-only verdict (the last <= 3 in 24 h all not followed), whether or not its live flag is on
    let mut j = h.json();
    j["unf3"] = h.unfollowed(t0, 3, 24 * 3_600_000_000_000).into();
    // dip34 CR-EARNBACK (log-only): the paper credits and the earn-back rule's verdict (the decision above is unchanged)
    if cfg.cr_earn > 0.0 { j["earn"] = serde_json::json!({"ps": h.ps as f64 / 1e9, "pn": h.pn, "trade": h.earn_trade(cfg.cr_loss_n, cfg.cr_loss)}); }
    // dip35 --presend-live-cr-log: the verdict only on the records (cr.would), never a skip
    if cfg.cr_log { if let Some(w) = why { j["would"] = w.into(); } return (None, Some(j)); }
    (why, Some(j))
}

/// dip32: was our position FOLLOWED: a buy on the token's tape by a wallet that is not us, not the trigger whale / re-arm dumper, not
/// one of `excl` (the re-arm's holders) after our first buy (slot, idx) and at or before our last sell landing (slot, idx)
fn followed(tape: &VecDeque<pl::Trade>, user: &Pk, whale: Option<&Pk>, excl: &[Pk], first: (u64, u64), last: (u64, u64)) -> bool {
    tape.iter().any(|t| t.buy && t.user != *user && whale != Some(&t.user) && !excl.contains(&t.user)
        && (t.s, t.i as u64) > first && (t.s, t.i as u64) <= last)
}

/// dip32: the creator state file: {"v": 1, "c": {creator: {"sum": lamports, "n": positions, "h": [[known ns, lamports, followed]]}}}
/// (dip34: optional "ps": paper lamports, "pn": paper credits per creator; files without them load as 0)
fn cr_load(path: &str) -> Result<FxHashMap<Pk, CrHist>> {
    let txt = std::fs::read_to_string(path).with_context(|| format!("read {path}"))?;
    let j: serde_json::Value = serde_json::from_str(&txt).with_context(|| format!("parse {path}"))?;
    let mut m = FxHashMap::default();
    for (c, v) in j["c"].as_object().context("no \"c\" object")? {
        let Ok(pk) = bs58::decode(c).into_vec() else { continue };
        let Ok(pk) = <[u8; 32]>::try_from(pk) else { continue };
        // dip34: ps / pn optional (dip32/33 files have none: 0)
        let mut h = CrHist { sum: v["sum"].as_i64().unwrap_or(0), n: v["n"].as_u64().unwrap_or(0) as u32, h: VecDeque::new(),
            ps: v["ps"].as_i64().unwrap_or(0), pn: v["pn"].as_u64().unwrap_or(0) as u32 };
        for e in v["h"].as_array().into_iter().flatten() {
            if let (Some(t), Some(p), Some(f)) = (e[0].as_u64(), e[1].as_i64(), e[2].as_bool()) { h.h.push_back((t, p, f)); }
        }
        while h.h.len() > CR_KEEP { h.h.pop_front(); }
        m.insert(pk, h);
    }
    Ok(m)
}

/// dip32: save the creator histories (PATH.tmp, then renamed). -> creators saved. dip34: + "ps" / "pn" when a creator has paper credits
fn cr_save(m: &FxHashMap<Pk, CrHist>, path: &str) -> Result<usize> {
    let c: serde_json::Map<String, serde_json::Value> = m.iter().map(|(k, h)| {
        let mut j = serde_json::json!({"sum": h.sum, "n": h.n, "h": h.h.iter().map(|e| serde_json::json!([e.0, e.1, e.2])).collect::<Vec<_>>()});
        // dip34: the paper credits only when there are some (else dip32's entry, byte for byte)
        if h.pn > 0 { j["ps"] = h.ps.into(); j["pn"] = h.pn.into(); }
        (b58(k), j)
    }).collect();
    let tmp = format!("{path}.tmp");
    std::fs::write(&tmp, serde_json::json!({"v": 1, "c": c}).to_string()).with_context(|| format!("write {tmp}"))?;
    std::fs::rename(&tmp, path).with_context(|| format!("rename {tmp}"))?;
    Ok(m.len())
}

/// dip34 CR-EARNBACK (log-only): a cr_loss-skipped trigger is remembered this long (ns) for the shadow's arm; at most CE_MAX of
/// each map (a full map takes nothing new: counted in `full`)
pub const CE_KEEP_NS: u64 = 600_000_000_000;
pub const CE_MAX: usize = 4096;

/// dip34 CR-EARNBACK (--presend-live-cr-earn-log K, log-only): the T2 triggers skipped "cr_loss" (signature -> creator, mint, skip
/// time ns) and the shadow windows armed on them (window id -> signature, row c sol_in once filled); credits written / their lamports
#[derive(Default, Debug)]
pub struct CrEarn {
    skipped: FxHashMap<String, (Pk, Pk, u64)>,
    w: FxHashMap<u64, (String, Option<f64>)>,
    credits: u64,
    credit_sum: i64,
    full: u64,
}

/// dip32 (--presend-live-f3-log) QUIET3-A's thresholds (log-only): the 120 s ring's trades and the whale's dumps
pub const F3_N120: u64 = 15;
pub const F3_WHD: u64 = 3;

/// dip32 (--presend-live-f3-log): the fresh holders of a token at `slot`: holders >= 2% (not us, not `not`: the whale / dumper) with
/// <= 1 hold on record, summed (% of supply) and counted (TAIL G3 fires at >= 35%)
fn f3_fresh(det: &pl::Detector, mint: &Pk, user: &Pk, not: &Pk, slot: u64) -> (f64, usize) {
    let v: Vec<_> = det.holder_clocks(mint, (0.02 * pl::SUPPLY) as i64, user, slot, 16).into_iter().filter(|h| h.w != *not && h.n <= 1).collect();
    (v.iter().map(|h| h.bal as f64 / pl::SUPPLY * 100.0).sum(), v.len())
}

/// why the sender sends no attempt of a window now (None: it may). Every window the same (T2 and dip26 re-arm windows): the stop (caps,
/// run end) or no new buys (kill switch, profit lock: DIP_NO_FIRE), the one-position pause (a reactive / pre-send position open), the
/// rolling 24 h fee budget's pause (dip24), the blockhash / balance-read pause, a balance below the window's spend (dip26: its own
/// spend: a re-arm window's size) + 0.03 SOL + what is reserved. The sender's own order (dip25's code, moved here unchanged)
#[inline]
fn send_gate(sh: &Shared, one_position: bool, spend: u64) -> Option<&'static str> {
    if sh.stop.load(Ordering::Relaxed) || DIP_NO_FIRE.load(Ordering::Relaxed) { Some("stopped") }
    else if one_position && sh.pause_reactive.load(Ordering::Relaxed) { Some("paused_reactive_position") }
    else if one_position && sh.pause_pos.load(Ordering::Relaxed) { Some("paused_presend_position") }
    // dip24: the rolling 24 h fee budget is spent (resumes when it rolls back under)
    else if sh.pause_fee.load(Ordering::Relaxed) { Some("paused_fee_budget") }
    // dip31: the circuit breaker's pause (0 = never set)
    else if breaker_paused(sh) { Some("paused_breaker") }
    // dip43 A1: the executed feed is blind (only with --presend-live-stall-mode live / the control file's "stall": "live")
    else if sh.g43.pause_stall.load(Ordering::Relaxed) { Some("paused_stall") }
    else if fires_paused() { Some("paused_blockhash_or_balance_read") }
    else {
        let bal = ACCT.bal.load(Ordering::SeqCst);
        if bal > 0 && bal < spend + 30_000_000 + ACCT.reserved.load(Ordering::SeqCst) { Some("paused_balance") } else { None }
    }
}

/// the attempt rate caps (pure apart from `config`: the path's own [[send]] max_per_sec): this path's bucket, the global one,
/// then the path's configured budget; a refused attempt takes no token
fn take_rate(global: &mut send::TokenBucket, path: &mut send::TokenBucket, now: u64, config: impl FnOnce() -> bool) -> std::result::Result<(), &'static str> {
    if !path.peek(now) { return Err("rate_path"); }
    if !global.peek(now) { return Err("rate_global"); }
    if !config() { return Err("rate_path_config"); }
    path.try_take(now);
    global.try_take(now);
    Ok(())
}

fn warn_once(out: &crossbeam_channel::Sender<Out>, seen: &mut FxHashMap<String, u64>, k: &str, e: &str) {
    let n = seen.entry(k.to_string()).or_default();
    *n += 1;
    if *n == 1 || *n % 1000 == 0 { let _ = out.send(Out::Line(format!("  PRESEND LIVE attempt refused before sending ({k}, #{n}): {}", redact(e).chars().take(200).collect::<String>()))); }
}

/// dip107 tests: what `send_one` was handed (lane, the signed bytes)
#[cfg(test)]
pub static SEND_TAP: Mutex<Option<Vec<(String, Vec<u8>)>>> = Mutex::new(None);
/// write one attempt: the path's own fast connection (one syscall, this thread), else the path's async send on the runtime
fn send_one(r: &RouteP, raw: &[u8], tag: u64, handle: &tokio::runtime::Handle, body: &mut Vec<u8>, req: &mut Vec<u8>) -> &'static str {
    // dip107 tests: every transaction handed to a normal lane (None: not kept)
    #[cfg(test)]
    if let Some(v) = SEND_TAP.lock().unwrap().as_mut() { v.push((r.path.name.clone(), raw.to_vec())); }
    if let Some((conn, json)) = &r.fast {
        if *json { arbx::fast::json_send_body(raw, body); conn.frame(&body[..], req); } else { conn.frame(raw, req); }
        if conn.write_req(req, tag).is_ok() { return "written"; }
    }
    let (p, raw) = (r.path.clone(), raw.to_vec());
    handle.spawn(async move {
        let t = Instant::now();
        let res = p.send(&raw, send::Prio::default(), None).await;
        pl::note_ack(tag, match &res { Ok(rep) => rep.status.or(Some(200)), Err(e) => e.status }, t.elapsed().as_secs_f64() * 1e3);
    });
    if r.fast.is_some() { "conn_down_async" } else { "async" }
}

/// dip19 (fix 1): close our (confirmed EMPTY) Token-2022 account of `mint`: CloseAccount (rent to the wallet) at CLOSE_CU x the
/// attempts' CU price, through the sell path alone (its own tip only when it has one: staked-rpc has none), landing polled 8 s; its
/// payer delta (the rent back minus the fee) into the run's realized total. A close can never take tokens: the token program refuses
/// to close an account with a balance (the tx then fails: its fee only). -> (signature, Some(slot) = landed OK, why not)
async fn close_ata(key: &SigningKey, user: Pk, rpc: &rpc::Rpc, path: &Arc<send::Path>, mint: &Pk, price: u64, out: &crossbeam_channel::Sender<Out>) -> (String, Option<u64>, String) {
    let ixs = close_ixs(user, mint, price);
    match send_and_poll(key, user, rpc, sp(path), &ixs, Duration::from_secs(8)).await {
        Ok(l) => match (l.land_slot, l.ok) {
            (Some(s), true) => {
                let d = tx_payer(rpc, &l.sig, 8).await;
                if let Some((v, _, _)) = d { ACCT.realized.fetch_add(v, Ordering::SeqCst); }
                let _ = out.send(Out::Rec(serde_json::json!({"ev": "presend_live_ata_close", "mint": b58(mint), "sig": l.sig, "slot": s, "ok": true, "delta": d.map(|x| x.0), "fee": d.map(|x| x.1)})));
                let _ = out.send(Out::Line(format!("  PRESEND LIVE ATA CLOSED {} (slot {s}){}", b58(mint), d.map(|x| format!(": {:+.6} SOL back", x.0 as f64 / 1e9)).unwrap_or_default())));
                (l.sig, Some(s), String::new())
            }
            (Some(_), false) => (l.sig, None, format!("landed failed: {}", l.err.map(|e| e.to_string()).unwrap_or_default())),
            (None, _) => (l.sig, None, "not seen".into()),
        },
        Err(e) => (String::new(), None, redact(&format!("{e:#}")).chars().take(160).collect()),
    }
}

/// dip19: the close's instructions (pure: unit-tested): CU limit, CU price, Token-2022 CloseAccount of our account of `mint` (rent to us)
fn close_ixs(user: Pk, mint: &Pk, price: u64) -> Vec<build::Ix> {
    vec![build::cu_limit_ix(CLOSE_CU), build::cu_price_ix(price), build::close_account_ix(pda::ata(&user, mint, &pda::TOKEN_2022), user, user, *pda::TOKEN_2022)]
}

// ---- the event loop's side ------------------------------------------------------------------------------------------

/// one live window (the main loop's)
struct Win {
    id: u64, mint: Pk, whale: Pk, trig_slot: u64, en_slot: u64, armed_at: Instant, stop_at: Option<Instant>,
    /// attempts sent / resolved; the last attempt's deadline
    sent: u32, resolved: u32, unseen: u32, last_deadline: u64,
    disarmed: Option<&'static str>, filled: bool, checked: bool,
    /// dip19: set at the disarm: the sender's slot then + the deadline slots (an attempt built just before the disarm, registered
    /// after it, has a deadline at or below this)
    quiet: u64,
    /// dip20 QUIET (None without it): the arm's signals (its records' "quiet"), the trigger's key (its stop watch), the "other" trades
    /// counted when the stop rule decided (None: not decided yet)
    qj: Option<serde_json::Value>, qkey: Option<u64>, q_others: Option<u32>,
    /// dip29 (the deeper limit on): (largest other holder seen %, highest price seen, deepest drop from it) since the arm
    dl: Option<(f32, f64, f64)>,
    /// dip32: the re-arm's holders at the check (a T2 window: none): never counted as followers of our position
    excl: Vec<Pk>,
}

// ---- dip20 QUIET (src/presend_quiet.rs; all off without its flags) --------------------------------------------------------

/// one trigger's stop watch (every trigger, armed or not: the live window's stop and the shadow's paper both read it)
struct QWatch { id: u64, whale: Pk, trig_slot: u64, others: u32, win: Option<u64> }

/// a trigger's QUIET view, kept until the shadow's records of it passed: (trigger key, the arm signals record, the stop decision
/// (stop, slot, others), the slot it was made in)
struct QTrig { key: (String, String, i64), arm: serde_json::Value, stop: Option<(bool, u64, u32)>, slot: u64, v2: Option<serde_json::Value> }

/// the preload's state: off, running (its thread), done, failed
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PreSt { Off, Running, Done, Failed }

/// the QUIET state of the probe
struct Quiet {
    cfg: QuietCfg,
    /// the arm rule (--presend-live-quiet-skip on): the whale dump history, the cohort and follower-bot sets
    book: Option<pq::DumpBook>, coh: FxHashSet<Pk>, fb: FxHashSet<Pk>,
    /// the arm rule's schedule: the start (unix ns), the warm-up, what a preload brought in
    start_ns: u64, warm_ns: u64, covered_ns: u64,
    /// the preload: its thread's answer, the cut slot it needs (the live book's first slot + 1, set at its first trade)
    pre_rx: Option<crossbeam_channel::Receiver<std::result::Result<pq::PreloadOut, String>>>, cut: Arc<AtomicU64>, pre: PreSt, pre_info: serde_json::Value,
    /// the stop watches (mint -> the undecided ones) and every trigger's view (id -> it), the shadow's window ids -> trigger id
    watch: FxHashMap<Pk, Vec<QWatch>>, trigs: FxHashMap<u64, QTrig>, by_key: FxHashMap<(String, String, i64), u64>, shadow_w: FxHashMap<u64, (u64, u64)>,
    qid: u64, last_slot: u64,
    /// trigger views are kept this many slots (the shadow's records of them come by then; a replay keeps them all)
    keep_slots: u64,
    /// the slot clock of the stop: max(feed, TPU) in a run (the attempts' own clock); the feed only in the tests
    tpu_clock: bool,
    /// counters: skips, stops, triggers whose four signals held during the warm-up (not skipped), signals computed; times (µs)
    skips: u64, stops: u64, warm_would: u64, signals: u64, sig_us: Ring, merge_us: f64,
    /// dip21 (--presend-live-quiet-state FILE): the journal writer's channel, thread and counters; the sessions the file had (the
    /// history's coverage); what the load found; this session's first slot; the last heartbeat (data time); the loaded dumps until the
    /// preload thread takes them
    jtx: Option<crossbeam_channel::Sender<pq::JMsg>>, jthread: Option<std::thread::JoinHandle<()>>, jstats: Arc<Mutex<pq::JStats>>,
    sessions: Vec<pq::Sess>, state_info: serde_json::Value, c0: u64, last_beat_t: u64, journal: Vec<pq::JDump>,
}

impl Quiet {
    /// `cohort`: the engine's --dip-cohort list (base58); `fbots`: the follower-bot list (loaded by the caller)
    fn new(cfg: &QuietCfg, cohort: &std::collections::HashSet<String>, fb: FxHashSet<Pk>, start_ns: u64, tpu_clock: bool) -> Quiet {
        let coh: FxHashSet<Pk> = if cfg.skip { cohort.iter().filter_map(|s| bs58::decode(s).into_vec().ok().and_then(|v| <[u8; 32]>::try_from(v).ok())).collect() } else { FxHashSet::default() };
        Quiet { cfg: cfg.clone(), book: cfg.skip.then(|| pq::DumpBook::new((cfg.hist_h * 3.6e12) as u64)), coh, fb, start_ns, warm_ns: (cfg.warmup_min * 6e10) as u64, covered_ns: 0,
            pre_rx: None, cut: Arc::new(AtomicU64::new(0)), pre: PreSt::Off, pre_info: serde_json::Value::Null, watch: FxHashMap::default(), trigs: FxHashMap::default(),
            by_key: FxHashMap::default(), shadow_w: FxHashMap::default(), qid: 0, last_slot: 0, keep_slots: 1_500, tpu_clock, skips: 0, stops: 0, warm_would: 0, signals: 0,
            sig_us: Ring::default(), merge_us: 0.0, jtx: None, jthread: None, jstats: Arc::new(Mutex::new(pq::JStats::default())), sessions: Vec::new(),
            state_info: serde_json::Value::Null, c0: 0, last_beat_t: 0, journal: Vec::new() }
    }

    /// dip21: the whale history at the start (`now_ns`: the engine's start), from the host's BOOK (--presend-live-quiet-book, pushed
    /// to the node) and the engine's own JOURNAL (--presend-live-quiet-state), merged by dump identity (the book's version kept): history
    /// at once; journaling on (with the journal); the arm rule's schedule from the merged history's continuity (`pq::coverage`: the gap
    /// between the history's end and the start is tolerated up to max-gap and not counted). Fallback order: a fresh book, the journal,
    /// (later) the preload, the warm-up; a missing / damaged / stale source counts for what it holds and never stops the start. -> the
    /// log line, the record, the compacted MERGED history for the journal writer (None: no journal). None: neither flag (or the skip off)
    fn open_state(&mut self, now_ns: u64) -> Option<(String, serde_json::Value, Option<Vec<pq::JRec>>)> {
        if self.cfg.state.is_none() && self.cfg.book.is_none() { return None; }
        let hist = (self.cfg.hist_h * 3.6e12) as u64;
        let gap_ns = (self.cfg.state_max_gap_min * 6e10) as u64;
        let t0 = Instant::now();
        let lb = self.cfg.book.as_ref().map(|p| pq::load_state(std::path::Path::new(p), now_ns, hist));
        let lj = self.cfg.state.as_ref().map(|p| pq::load_state(std::path::Path::new(p), now_ns, hist));
        let m = pq::merge_loaded(lb.as_ref(), lj.as_ref());
        let dumps: Vec<pq::JDump> = m.dumps.iter().map(|x| x.0).collect();
        let warm = self.warm_ns;
        let b = self.book.as_mut()?;
        b.load_finalized(&dumps);
        if self.cfg.state.is_some() { b.journal_on(); }
        let sellers = b.sellers();
        self.sessions = m.sessions.clone();
        let spans = |l: &pq::Loaded| -> Vec<(u64, u64)> { l.sessions.iter().map(|x| (x.t0, x.t1)).collect() };
        let cov = pq::coverage(&spans(&m), now_ns, gap_ns);
        let covb = lb.as_ref().map(|l| pq::coverage(&spans(l), now_ns, gap_ns));
        let covj = lj.as_ref().map(|l| pq::coverage(&spans(l), now_ns, gap_ns));
        self.covered_ns = cov.covered_ns;
        let on = self.arm_on(now_ns);
        let enough = |c: &Option<pq::Cov>| c.is_some_and(|c| c.covered_ns >= warm);
        let source = if !on { "none" } else if warm == 0 { "no warm-up" } else if enough(&covb) { "book" } else if enough(&covj) { "journal" } else { "book+journal" };
        let load_ms = t0.elapsed().as_secs_f64() * 1e3;
        let gap_s = |c: &pq::Cov| if c.gap_ns == u64::MAX { "none".to_string() } else { format!("{:.1} min", c.gap_ns as f64 / 6e10) };
        let desc = |name: &str, path: &str, l: &pq::Loaded, c: &pq::Cov| -> String {
            if l.missing { return format!("{name} {path}: {}", if name == "journal" { "no file yet (a first start)" } else { "MISSING" }); }
            if let Some(e) = &l.err { return format!("{name} {path}: UNREADABLE ({e})"); }
            let issues = if l.bad + l.truncated_tail as u64 + l.dups > 0 || l.skipped_bytes > 0 {
                format!(" [WARNING: skipped {} bad line(s){}{}{}]", l.bad, if l.truncated_tail { ", a truncated last line" } else { "" },
                    if l.dups > 0 { format!(", {} duplicate(s)", l.dups) } else { String::new() }, if l.skipped_bytes > 0 { format!(", the first {} MB", l.skipped_bytes >> 20) } else { String::new() })
            } else { String::new() };
            format!("{name} {path}: {} dumps, {} session(s), continuous {:.2} h{}, gap {}{}{issues}", l.dumps.len(), l.sessions.len(), c.covered_ns as f64 / 3.6e12,
                if c.to > 0 { format!(" to {}", ts_pkt(c.to)) } else { String::new() }, gap_s(c), if c.covered_ns == 0 && c.to > 0 { " (TOO OLD for the arm rule)" } else { "" })
        };
        let parts: Vec<String> = [lb.as_ref().zip(covb.as_ref()).zip(self.cfg.book.as_ref()).map(|((l, c), p)| desc("book", p, l, c)),
                                  lj.as_ref().zip(covj.as_ref()).zip(self.cfg.state.as_ref()).map(|((l, c), p)| desc("journal", p, l, c))].into_iter().flatten().collect();
        let line = format!("  QUIET history at the start: {} | merged {} dumps / {} sellers, {} session(s), continuous {:.2} h{}, gap {} ({} old, {:.0} ms) | arm rule {}",
            parts.join(" | "), dumps.len(), sellers, self.sessions.len(), cov.covered_ns as f64 / 3.6e12, if cov.to > 0 { format!(" to {}", ts_pkt(cov.to)) } else { String::new() },
            gap_s(&cov), m.old, load_ms,
            if on { format!("ON now (source: {source})") } else { format!("warming up until {} (needs {} min continuous ending within {} min of the start{})", ts_pkt(self.arm_at()),
                self.cfg.warmup_min, self.cfg.state_max_gap_min, if self.cfg.preload.is_some() { "; the preload may turn it on sooner" } else { "" }) });
        let src_json = |l: &Option<pq::Loaded>, c: &Option<pq::Cov>, p: &Option<String>| -> serde_json::Value {
            match (l, c, p) {
                (Some(l), Some(c), Some(p)) => serde_json::json!({"path": p, "dumps": l.dumps.len(), "sessions": l.sessions.len(), "covered_h": c.covered_ns as f64 / 3.6e12, "to": c.to,
                    "gap_min": if c.gap_ns == u64::MAX { serde_json::Value::Null } else { (c.gap_ns as f64 / 6e10).into() }, "missing": l.missing, "err": l.err, "bad": l.bad,
                    "truncated_tail": l.truncated_tail, "dups": l.dups, "old": l.old, "bytes": l.bytes}),
                _ => serde_json::Value::Null,
            }
        };
        self.state_info = serde_json::json!({"dumps": dumps.len(), "sellers": sellers, "sessions": self.sessions.len(), "covered_h": cov.covered_ns as f64 / 3.6e12, "from": cov.from,
            "to": cov.to, "gap_min": if cov.gap_ns == u64::MAX { serde_json::Value::Null } else { (cov.gap_ns as f64 / 6e10).into() }, "arm_on": on, "source": source,
            "arm_rule_on_at": self.arm_at(), "load_ms": load_ms, "book": src_json(&lb, &covb, &self.cfg.book), "journal": src_json(&lj, &covj, &self.cfg.state)});
        let mut rec = self.state_info.clone();
        rec["ev"] = "presend_live_quiet_state".into();
        rec["t"] = arbx::feeds::clock::now_ns().into();
        let compacted = self.cfg.state.is_some().then(|| pq::compact(&m));
        self.journal = dumps;
        Some((line, rec, compacted))
    }

    /// dip21: the journal writer thread (lowest CPU priority, idle I/O): it first rewrites the journal compacted, then appends what the
    /// event loop sends (never waited for); a thread that cannot start = no journal (warned)
    fn spawn_journal(&mut self, compacted: Vec<pq::JRec>) -> Option<String> {
        let path = self.cfg.state.clone()?;
        let (tx, rx) = crossbeam_channel::unbounded();
        let st = self.jstats.clone();
        match std::thread::Builder::new().name("ps-quiet-jrnl".into()).spawn(move || {
            unsafe {
                let tid = libc::syscall(libc::SYS_gettid);
                libc::setpriority(libc::PRIO_PROCESS, tid as libc::id_t, 19);
                libc::syscall(libc::SYS_ioprio_set, 1 /* IOPRIO_WHO_PROCESS */, tid, 3 << 13 /* IOPRIO_CLASS_IDLE */);
            }
            pq::journal_writer(std::path::PathBuf::from(path), Some(compacted), rx, st);
        }) {
            Ok(h) => { self.jtx = Some(tx); self.jthread = Some(h); None }
            Err(e) => Some(format!("  QUIET state: the journal writer did not start ({e}): NOTHING IS SAVED this run"))
        }
    }

    /// dip21, the run's end: the journal's last dumps (windows past their 2 slots; the others dropped), the stop marker; the writer
    /// drains, syncs and exits (waited for up to `wait`, never longer). -> (dumps saved now, dropped)
    fn close_journal(&mut self, wait: Duration) -> (usize, u64) {
        let Some(tx) = self.jtx.take() else { return (0, 0) };
        let mut r = (0, 0);
        if let Some(b) = self.book.as_mut() {
            let (v, dropped) = b.finalize_on_shutdown();
            r = (v.len(), dropped);
            if !v.is_empty() { let _ = tx.send(pq::JMsg::Dumps(v)); }
            if self.c0 != 0 { let _ = tx.send(pq::JMsg::Stop { t: b.max_t(), s: b.max_slot() }); }
        }
        drop(tx);
        if let Some(h) = self.jthread.take() {
            let t = Instant::now();
            while !h.is_finished() && t.elapsed() < wait { std::thread::sleep(Duration::from_millis(5)); }
            if h.is_finished() { let _ = h.join(); }
        }
        r
    }
    /// the preload thread (--presend-live-quiet-preload with the skip on): background, lowest CPU priority, never the event loop; its
    /// answer comes back through `pre_rx` (tick merges it); a thread that cannot start = a failed preload (the plain warm-up)
    fn spawn_preload(&mut self, timeout: Duration) {
        let (true, Some(p)) = (self.cfg.skip, self.cfg.preload.clone()) else { return };
        let (ptx, prx) = crossbeam_channel::bounded(1);
        // dip21: the journal's loaded dumps go with it (joined with the recording's by identity in that thread)
        let pc = pq::PreloadCfg { path: std::path::PathBuf::from(&p), hist_ns: (self.cfg.hist_h * 3.6e12) as u64, start_unix_ns: self.start_ns, timeout,
            journal: std::mem::take(&mut self.journal) };
        let cut = self.cut.clone();
        match std::thread::Builder::new().name("ps-quiet-pre".into()).spawn(move || {
            // the lowest CPU priority and the idle I/O class for this thread (and the gzip it starts: both are inherited)
            unsafe {
                let tid = libc::syscall(libc::SYS_gettid);
                libc::setpriority(libc::PRIO_PROCESS, tid as libc::id_t, 19);
                libc::syscall(libc::SYS_ioprio_set, 1 /* IOPRIO_WHO_PROCESS */, tid, 3 << 13 /* IOPRIO_CLASS_IDLE */);
            }
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pq::preload(&pc, &cut))).unwrap_or_else(|_| Err("the preload thread panicked".into()));
            let _ = ptx.send(r);
        }) {
            Ok(_) => { self.pre_rx = Some(prx); self.pre = PreSt::Running; }
            Err(e) => { self.pre = PreSt::Failed; self.pre_info = serde_json::json!({"ok": false, "err": format!("thread: {e}")}); }
        }
    }
    /// is the arm rule on now (the warm-up less what a preload brought in; while a preload runs it is still off)
    fn arm_on(&self, now_ns: u64) -> bool { pq::arm_on(now_ns, self.start_ns, self.warm_ns, self.covered_ns) }
    /// when the arm rule turns on (unix ns)
    fn arm_at(&self) -> u64 { self.start_ns.saturating_add(self.warm_ns.saturating_sub(self.covered_ns)) }
}

/// the follower-bot list (a JSON array of base58 wallets): refused when unreadable, empty or with a bad entry
pub fn load_fbots(path: &str) -> Result<FxHashSet<Pk>> {
    let v: Vec<String> = serde_json::from_str(&std::fs::read_to_string(path).with_context(|| format!("--presend-live-fbots {path}"))?).with_context(|| format!("--presend-live-fbots {path}: not a JSON list"))?;
    let mut s = FxHashSet::default();
    for w in &v { s.insert(<[u8; 32]>::try_from(bs58::decode(w).into_vec().map_err(|_| anyhow::anyhow!("--presend-live-fbots: bad wallet {w}"))?).map_err(|_| anyhow::anyhow!("--presend-live-fbots: bad wallet {w}"))?); }
    if s.is_empty() { bail!("--presend-live-fbots {path}: empty"); }
    Ok(s)
}

fn ts_pkt(ns: u64) -> String {
    let s = (ns / 1_000_000_000) as i64 + 5 * 3600;
    format!("{:02}:{:02} PKT", (s / 3600) % 24, (s / 60) % 60)
}

/// a landed (or never seen) attempt waiting for its record (the tape around it is complete 2 slots later)
struct Land { att: Att, res: String, err: String, fee: u64, slot: u64, idx: Option<u64>, t_rx: u64, at: Instant }

/// dip19 (fix 2/3): one buy of a pre-send position: a fill on the feed, or the balance a confirmed read found (`sig` empty: its tx
/// is not known; `cost` then the spend, an estimate). `round` = the sell round that covers it (0: none yet: the next round sells it).
/// `cost` = what the kill switch values it at while held (spend + fee + tip + the ATA rent: every fill creates the account)
/// dip62e: an orphan smaller than this many raw tokens per lamport of the window's spend is DUST. A pump curve's top price is
/// ~4.1e-4 lamports per raw token (115 SOL / ~279M tokens at graduation), so a real buy gets >= ~2,440 raw tokens per lamport;
/// the line is a tenth of 2,000 (a margin both ways). A spend under 0.05 SOL counts as 0.05.
pub const DUST_PER_LAMPORT: u128 = 200;
pub const DUST_MIN_SPEND: u64 = 50_000_000;
pub fn dust_line(spend: u64) -> u64 { (spend.max(DUST_MIN_SPEND) as u128 * DUST_PER_LAMPORT).min(u64::MAX as u128) as u64 }
pub fn is_dust(tokens: u64, spend: u64) -> bool { tokens < dust_line(spend) }

#[derive(Clone, Debug)]
struct Buy { sig: String, w: u64, slot: u64, idx: u64, t_rx: u64, tokens: u64, sol_in: u64, fee: u64, tip: u64, cost: u64, round: u32, via: &'static str }

/// one pre-send position: every buy on the mint from its first fill until its last sell round sold them all
struct PPos {
    /// dip19: the position's id (a sell round's answer names it)
    pid: u64,
    w: u64, mint: Pk, launch: Launch,
    /// dip19: `launch` was derived from the mint (its accounts are resolved from the create tx before the sell)
    derived: bool,
    /// dip19: every buy (the first one opened it): `merged` of them came before its exit, `late` after its exit started
    buys: Vec<Buy>,
    /// the first buy's landing (slot, idx, t_rx): the exit clock
    land: (u64, u64, u64),
    /// the tokens the exit values (the buys before the exit: TP / SL)
    tokens: u64, spend: u64, att: Option<Att>,
    exit: Option<(&'static str, u64, f64, u64)>,
    /// dip19: every sell landing the feed showed (slot, idx, t_rx, curve SOL out) and every sell tx of every round
    sell_lands: Vec<(u64, u64, u64, u64)>, sells: Vec<(String, bool, u64)>,
    /// dip19: sell rounds started (0: no exit yet); a round's sell is under way while `selling`
    round: u32, selling: bool,
    opened: Instant, acct: PsAcct, merged: u32, late: u32, via: &'static str,
    /// dip26: opened by a re-arm window's fill (its records carry "kind":"rearm", its lines " [rearm]")
    rearm: bool,
}

impl PPos {
    fn sol_in(&self) -> u64 { self.buys.iter().map(|b| b.sol_in).sum() }
    fn sol_out(&self) -> u64 { self.sell_lands.iter().map(|s| s.3).sum() }
    fn tokens_all(&self) -> u64 { self.buys.iter().map(|b| b.tokens).sum() }
    fn fees(&self) -> u64 { self.buys.iter().map(|b| b.fee).sum() }
    fn tips(&self) -> u64 { self.buys.iter().map(|b| b.tip).sum() }
    /// the first buy's signature (dip18's record field)
    fn buy_sig(&self) -> String { self.buys.first().map(|b| b.sig.clone()).unwrap_or_default() }
    /// the curve P&L: every sell's SOL out (as the feed showed them) - every buy's SOL in; None before any sell landing was seen
    fn curve_pnl(&self) -> Option<i64> { (!self.sell_lands.is_empty()).then(|| self.sol_out() as i64 - self.sol_in() as i64) }
    fn buys_json(&self) -> serde_json::Value {
        serde_json::json!(self.buys.iter().map(|b| serde_json::json!({"sig": b.sig, "w": b.w, "slot": b.slot, "idx": b.idx, "t": b.t_rx, "tokens": b.tokens, "sol_in": b.sol_in,
            "fee": b.fee, "tip": b.tip, "cost": b.cost, "round": b.round, "via": b.via})).collect::<Vec<_>>())
    }
}

/// a pre-send position in the run's accounting (the kill switch values it at cost while open; no reactive buy budget used)
struct PsAcct { mint: Pk, cost: u64, open: bool }
impl PsAcct {
    fn open(mint: Pk, cost: u64, slot: u64) -> PsAcct {
        let a = &*ACCT;
        a.inflight.fetch_add(1, Ordering::SeqCst);
        a.open.fetch_add(cost, Ordering::SeqCst);
        a.open_pos.lock().unwrap().insert(mint, cost);
        acct_slot(slot);
        acct_bump();
        PsAcct { mint, cost, open: true }
    }
    fn add(&mut self, more: u64) {
        if !self.open { return; }
        ACCT.open.fetch_add(more, Ordering::SeqCst);
        self.cost += more;
        ACCT.open_pos.lock().unwrap().insert(self.mint, self.cost);
        acct_bump();
    }
    fn sold(&mut self, ctx: u64) {
        if !self.open { return; }
        ACCT.open.fetch_sub(self.cost, Ordering::SeqCst);
        ACCT.open_pos.lock().unwrap().remove(&self.mint);
        acct_slot(ctx);
        acct_bump();
        self.open = false;
    }
    /// dip19: a sell round confirmed (at `ctx`) the buys worth `part`: that part leaves the open total, the rest stays open (a
    /// later round sells it); all of it = sold
    fn sold_part(&mut self, part: u64, ctx: u64) {
        if !self.open { return; }
        if part >= self.cost { self.sold(ctx); return; }
        ACCT.open.fetch_sub(part, Ordering::SeqCst);
        self.cost -= part;
        ACCT.open_pos.lock().unwrap().insert(self.mint, self.cost);
        acct_slot(ctx);
        acct_bump();
    }
}
impl Drop for PsAcct {
    fn drop(&mut self) {
        if self.open { ACCT.open.fetch_sub(self.cost, Ordering::SeqCst); ACCT.open_pos.lock().unwrap().remove(&self.mint); }
        ACCT.inflight.fetch_sub(1, Ordering::SeqCst);
        acct_bump();
    }
}

/// messages back to the event loop (sells, token-account reads, closes)
pub enum PsMsg {
    /// a sell round finished: (mint, position id, round, its sells)
    Sold(Pk, u64, u32, SellOut),
    /// dip19: a CONFIRMED token-account read: (mint, what for, the slot it had to reach, how many reads so far, the answer;
    /// Unknown = unreadable: retried, never read as 0)
    Read(Pk, Why, u64, u32, crate::Tok),
    /// dip19: a close of a kept-open token account: (mint, its signature, Some(slot) = landed OK / None = failed or not seen, why)
    Closed(Pk, String, Option<u64>, String),
    /// dip19: the background UNSOLD retry of a pre-send position ended (true: sold, the account confirmed empty)
    UnsoldDone(Pk, bool),
    /// dip35 (log-only): a fam holders read answered
    Fam(Box<FamRes>),
    /// dip38 (log-only): the funding resolver's answer
    Fund(Box<psfund::FundOut>),
    /// dip43 A2: a blind try's status read answered
    Status(Box<ps43::StatusRes>),
    /// dip43c: a largest-accounts read answered
    Largest(Box<ps43::LargestRes>),
    /// dip63: a setup's RPC status poll answered: Some((slot, ok, err)) / None (not seen by its deadline)
    Setup63([u8; 64], Option<(u64, bool, String)>),
    /// dip82: KESTREL's thread answered (a load, a score, the live checks)
    Kes(Box<ps82_kestrel::KOut>),
}

/// dip19: what a token-account read is for
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// window w settled (every attempt resolved, its quiet slot + 2 passed): a balance with no position open is an ORPHAN
    Window(u64),
    /// a sold position's kept-open account, before its close: 0 = close it, a balance = an ORPHAN
    Close,
}

/// dip19: the probe's chain work (the answers come back to on_msg as PsMsg). A run spawns each at once on the engine's runtime;
/// the tests queue them and answer them (no RPC, no send, no Telegram)
#[derive(Clone, Debug)]
pub enum Cmd {
    /// sell round `round` of position `pid`: `known` exact tokens (else a `guess`), confirmed reads from `land_slot` on;
    /// `keep_ata`: the account stays open (every pre-send sell); `read_first`: a confirmed read before the first send (never set by
    /// the probe: its sells go out at once, M4-1); `derived`: the launch's accounts are resolved from the create tx first
    Sell { mint: Pk, pid: u64, round: u32, launch: Launch, derived: bool, known: Option<u64>, guess: u64, land_slot: u64, read_first: bool, keep_ata: bool,
        /// dip43 B3 / B4: a lot's part / an exit's own CU price (None: dip42's sell)
        x43: Option<SellX>,
        /// dip55: the LOW tip this round's first send carries (None: the lanes' own tips = dip54's sell)
        tip55: Option<u64>,
        /// dip73: the sell profile's added lanes / CU price for every send of this round (None: dip72's sell)
        sx73: Option<Arc<Sell73>>,
        /// dip94: the first send carries one lane's tip or none (None: dip92's sell)
        fd94: Option<Fd94> },
    /// a CONFIRMED read of our token account of `mint` from a node at slot >= `min_slot`; `n` = reads of it so far
    Read { mint: Pk, min_slot: u64, why: Why, n: u32 },
    /// dip63: a lean window's setup tx's RPC status poll (the answer: PsMsg::Setup63)
    Setup63 { #[allow(dead_code)] w: u64, sig: [u8; 64], deadline: u64 },
    /// close our (confirmed empty) token account of `mint`: the rent back
    Close { mint: Pk },
    /// a position's realized P&L from its transactions: every buy (sig, cost estimate when not found) and every sell
    /// (dip26 `rearm`: a re-arm position's: its record and line say so, its P&L goes to the re-arm side of the split)
    /// dip32 `cr`: (the token's creator, followed) when the creator gate is on
    Realized { pid: u64, w: u64, mint: Pk, buys: Vec<(String, u64)>, sells: Vec<(String, bool, u64)>, rearm: bool, cr: Option<(Pk, bool)>,
        /// dip37: the position's fee arm / group / values (None: the fee A/B off)
        ab: Option<psfeeab::RzAb>,
        /// dip37: the position's window's whale / dumper and its kind (re-arm) for the loss ledger (None: the ledger off or unknown)
        wh: Option<(Pk, bool)>,
        /// dip37: the position's holder keys for the holder ledger (empty: off)
        hl: Vec<Pk>,
        /// dip38 (log-only): the position's anti-bait view (the family / shape ledgers learn its P&L; None: the logs off)
        l38: Option<Box<pslog38::Rz38>>,
        /// dip38 (log-only): the window's PSM12-S1 verdict ({keep, why, ...}) for the realized record (None: the log off / unknown)
        s1: Option<serde_json::Value>,
        /// dip41: a WIDE-DUMPER / QF2 window's position: (kind, field, the whale's ledger values) for the realized record (None: neither)
        wd: Option<(&'static str, &'static str, serde_json::Value)>,
        /// dip42 (log-only): the position's fill "fam2" object for the realized record (None: the flag off / no fill kept)
        f2: Option<serde_json::Value>,
        /// dip63: the opening fill's profile fields for the realized record (None: a base try)
        sp: Option<serde_json::Value> },
    /// the background UNSOLD retry of a position (its sells keep the account open; PsMsg::UnsoldDone at its end)
    Unsold { mint: Pk, launch: Launch, land_slot: u64, last_qty: (u64, bool) },
    /// a Telegram alert (the tests keep its title; a run raises it at once, never through this)
    #[allow(dead_code)]
    Alert { level: arbx::alerts::Level, title: String },
    /// dip35 (log-only): a fam holders read (the answer: PsMsg::Fam; not a task the run's end waits for)
    Fam(Box<FamReq>),
    /// dip43 A2 (--presend-live-deadman live): a blind try's getSignatureStatuses + our token account at processed (the answer: PsMsg::Status)
    Status(Box<ps43::StatusReq>),
    /// dip43c (--presend-live-tbal-src largest): the arm's largest-accounts read on the primary rpc (the answer: PsMsg::Largest)
    Largest(Box<ps43::LargestReq>),
}

/// dip19 (fix 1): our token account of a mint, from the fill that created it until a read shows it closed
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AtaSt {
    /// a position holds it (or its background UNSOLD retry)
    Held,
    /// sold, empty, KEPT OPEN (the attempts' double-fill guard): read (then closed on a confirmed 0) once close_due
    Idle,
    /// its read or close is under way
    Busy,
    /// CLOSE_TRIES closes failed: left open (the run's end tries once more)
    GaveUp,
}
#[derive(Clone, Copy, Debug)]
struct Ata { st: AtaSt, not_before: Option<Instant>, min_slot: u64, reads: u32, closes: u32 }
/// closes of one account before it is left to the run's end
const CLOSE_TRIES: u32 = 3;
/// the close: Token-2022 CloseAccount only (a few thousand CU); the attempts' CU price (it is not urgent)
const CLOSE_CU: u32 = 20_000;

/// dip19 (fix 1): may a kept-open token account be read for its close now: no attempt of the mint can land any more (`quiet` =
/// its last deadline, incl. one built as its window was disarmed) for 2 slots, no window armed on it, no position open on it
pub fn close_due(slot_now: u64, quiet: u64, armed: bool, pos_open: bool) -> bool { !armed && !pos_open && slot_now > quiet + 2 }

/// dip22: a position's time exit (pure; unit-tested). `held_ms`: since our fill was seen. --presend-live-exit-ms N > 0 sells first,
/// N ms after the fill ("time-ms"); then the slot limit (entry slot + exit_slots) and the wall-clock backstop (the feed stalled), as before
pub fn time_exit_due(slot_now: u64, land_slot: u64, exit_slots: u64, held_ms: u64, exit_ms: u64) -> Option<&'static str> {
    time_exit_due_w(slot_now, land_slot, exit_slots, held_ms, exit_ms, exit_slots * 400 + 3_000)
}

/// dip43 A2: the same with the wall-clock backstop given (ms; dip42's exit_slots x 400 + 3000 unless --presend-live-deadman live)
pub fn time_exit_due_w(slot_now: u64, land_slot: u64, exit_slots: u64, held_ms: u64, exit_ms: u64, wall_ms: u64) -> Option<&'static str> {
    if exit_ms > 0 && held_ms >= exit_ms { return Some("time-ms"); }
    if slot_now >= land_slot + exit_slots { return Some("time-limit"); }
    if held_ms > wall_ms { return Some("time-limit-wall"); }
    None
}

/// dip19 (fix 3): a position's realized P&L from its transactions: every buy's payer delta (its spend, fees, tips and the ATA
/// rent), a buy whose tx is not found (or not known: a balance a read found) at minus its cost estimate, plus every sell's payer
/// delta (a sell not found: 0, as dip18). `buys` = (tx answer, cost), `sells` = tx answers. -> (pnl, buys found, sells found)
pub fn pnl_of(buys: &[(Option<(i64, u64, bool)>, u64)], sells: &[Option<(i64, u64, bool)>]) -> (i64, usize, usize) {
    let (mut pnl, mut nb, mut ns) = (0i64, 0usize, 0usize);
    for (b, cost) in buys { match b { Some((d, _, _)) => { pnl += d; nb += 1; } None => pnl -= *cost as i64 } }
    for s in sells.iter().flatten() { pnl += s.0; ns += 1; }
    (pnl, nb, ns)
}

/// dip19 (fix 3): a position's realized record and log line from its buys' and sells' tx answers (pure: unit-tested; dip26 moved it out
/// of the realized task unchanged). dip26 `rearm`: the record gets "kind":"rearm", the line ends with " [rearm]" (its prefix unchanged)
#[allow(clippy::too_many_arguments)]
pub fn realized_out(w: u64, pid: u64, mint: &Pk, pnl: i64, buys: &[(String, u64)], bs: &[(Option<(i64, u64, bool)>, u64)], nb: usize, ns: usize, n_sells: usize, rearm: bool)
    -> (serde_json::Value, String) {
    let src = if nb == buys.len() { "tx" } else if nb > 0 || ns > 0 { "tx+estimate" } else { "estimate" };
    let found: Vec<(i64, u64)> = bs.iter().filter_map(|(b, _)| b.map(|x| (x.0, x.1))).collect();
    let mut rec = serde_json::json!({"ev": "presend_live_realized", "w": w, "pid": pid, "mint": b58(mint), "pnl": pnl, "src": src,
        "buy_delta": (!found.is_empty()).then(|| found.iter().map(|x| x.0).sum::<i64>()), "buy_fee": (!found.is_empty()).then(|| found.iter().map(|x| x.1).sum::<u64>()),
        "buys": buys.iter().zip(bs).map(|((s, c), (b, _))| serde_json::json!({"sig": s, "delta": b.map(|x| x.0), "fee": b.map(|x| x.1), "found": b.is_some(), "cost_est": c})).collect::<Vec<_>>(),
        "buys_found": nb, "sells_found": ns, "sells": n_sells});
    if rearm { rec["kind"] = "rearm".into(); }
    let line = format!("  PRESEND LIVE REALIZED {} {:+.6} SOL ({src}: {nb}/{} buy tx(s), {ns}/{} sell tx(s)){}", b58(mint), pnl as f64 / 1e9, buys.len(), n_sells,
        if rearm { " [rearm]" } else { "" });
    (rec, line)
}

/// dip19 (fix 4): what the run's end does with a mint after its confirmed read
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndAct { Nothing, Sell(u64), Close, Unreadable }
pub fn end_act(t: crate::Tok) -> EndAct {
    match t { crate::Tok::Amount(n, _) if n > 0 => EndAct::Sell(n), crate::Tok::Amount(..) => EndAct::Close, crate::Tok::Closed(_) => EndAct::Nothing, crate::Tok::Unknown => EndAct::Unreadable }
}

/// per path / per leader client: [sent, ok, 6042, deadline, ata_exists, other, unseen]
type Cnt = [u64; 7];

#[derive(Default)]
struct Stats {
    triggers: u64, armed: u64, skips: FxHashMap<&'static str, u64>, disarms: FxHashMap<&'static str, u64>, fills: u64, late_fills: u64, unexpected: u64, fees: u64, fee_fills: u64,
    tips: u64, exits: u64, closed: u64, unsold: u64, landed: FxHashMap<String, u64>, per_path: FxHashMap<String, Cnt>,
    per_client: FxHashMap<String, Cnt>, parity_matched: u64, parity_live_only: u64, parity_shadow_only: u64, held_checks: u64, held_found: u64, us: Ring,
    /// dip19: fills on a position whose exit had started, its follow-up sell rounds, orphans found (sold), unreadable reads (retried),
    /// kept-open accounts closed / close reads / closes failed
    after_exit: u64, follow_ups: u64, orphans: u64, unreadable: u64, ata_closed: u64, ata_reads: u64, ata_close_fail: u64,
    /// dip62e: orphans that were dust (someone else's tokens in our open account), booked at cost 0
    dust: u64,
    /// dip23 (--presend-live-quiet-v2-log): arms / skips whose v2 candidate said skip (true) or keep (false)
    v2_arm: [u64; 2], v2_skip: [u64; 2],
    /// dip27 (--presend-live-ann on): fills the deeper-limit lead would have skipped (log-only)
    ann_ctx85: u64,
    /// dip28 (--presend-live-ann on): fills the safe sell-timer check would have blocked (log-only)
    ann_st: u64,
    /// dip30: fills the GROUP RISK rule (log-only) would have blocked
    ann_grp: u64,
    /// dip30: fills the LANDING GUARD (log-only) would have failed
    ann_guard: u64,
}

fn cnt_add(m: &mut FxHashMap<String, Cnt>, k: &str, i: usize) { m.entry(k.to_string()).or_default()[i] += 1; }

/// the probe in the event loop
pub struct PsLive {
    pub cfg: Cfg,
    det: pl::Detector,
    wins: FxHashMap<u64, Win>,
    armed: FxHashMap<Pk, u64>,
    wid: u64,
    sh: Arc<Shared>,
    arx: crossbeam_channel::Receiver<Att>,
    atts: FxHashMap<[u8; 64], (Att, bool)>,
    order: VecDeque<(u64, [u8; 64], Instant)>,
    lands: Vec<Land>,
    tapes: FxHashMap<Pk, (VecDeque<pl::Trade>, u64)>,
    pos: FxHashMap<Pk, PPos>,
    free_at: FxHashMap<Pk, Instant>,
    last_deadline: FxHashMap<Pk, u64>,
    /// the launch accounts of every token armed lately (its fills / held checks are sold with them)
    launches: FxHashMap<Pk, Launch>,
    last_sweep: u64,
    /// dip32: the slot of the creator state's last save
    cr_saved: u64,
    /// dip32 (f3 log): the tx being ingested ran program 41Pr4XqE (set per executed tx, read by the T2 trigger's records)
    cur_r41: bool,
    /// dip34 CR-EARNBACK (log-only, --presend-live-cr-earn-log): the cr_loss-skipped T2 triggers waiting for the shadow's row c
    ce: CrEarn,
    /// token-account checks under way (their answer may open a position: the run waits for them)
    checks: u64,
    /// parity with the shadow: live triggers waiting for the shadow's presend_arm (key: mint, signature, event index)
    par: FxHashMap<(String, String, i64), (u64, serde_json::Value)>,
    st: Stats,
    out: crossbeam_channel::Sender<Out>,
    thread: Option<std::thread::JoinHandle<()>>,
    user: Pk, key: Arc<SigningKey>, rpc: Arc<rpc::Rpc>, path: Option<Arc<send::Path>>, mtx: tokio::sync::mpsc::UnboundedSender<Msg>, allow_holder: bool,
    stopped: Option<&'static str>,
    /// when stop() ran (dip15: the run ends a grace period after it even when the bookkeeping never goes idle)
    stopped_at: Option<Instant>,
    /// dip19: the tests' queue of the chain work (None: a run spawns it at once)
    q: Option<Vec<Cmd>>,
    /// dip19: the last position id
    pid: u64,
    /// dip19 (fix 1): our token accounts the attempts created (or a read found), until one is seen closed
    atas: FxHashMap<Pk, Ata>,
    /// dip19 (fix 1): per mint, the slot after which no attempt can land any more (every deadline; a disarm's sender slot +
    /// the deadline slots)
    quiet: FxHashMap<Pk, u64>,
    /// dip19 (fix 4): every mint the run's end must read (filled, found holding, read unreadable): the slot the read must reach
    ends: FxHashMap<Pk, u64>,
    /// dip19 (fix 2): unreadable reads waiting for their retry (when, the read)
    retry: Vec<(Instant, Cmd)>,
    /// dip19 (fix 4): the window reads under way (mint -> the slot each must reach): the run's end reads these mints too
    reading: FxHashMap<Pk, u64>,
    /// dip19: the probe's spawned sells / reads / closes still running (the run's end waits for them)
    tasks: Arc<AtomicU64>,
    /// dip20 QUIET (None: every QUIET flag off, nothing of it runs)
    qt: Option<Quiet>,
    /// dip23 (--presend-live-quiet-v2-log; None without it): the per-token 120 s price ring of the QUIET v2 annotation (log-only)
    v2: Option<pq::V2Ring>,
    /// dip24: the failed-attempt fees of the last 24 h per second of the feed clock ((unix s, lamports)), their sum, the pause state,
    /// pauses so far, the feed's latest arrival time (the rolling window's clock)
    fee_q: VecDeque<(u64, u64)>, fee_24h: u64, fee_paused: bool, fee_pauses: u64, last_t: u64,
    /// dip26 LIVE RE-ARM (None: --presend-live-rearm off, nothing of it runs)
    rm: Option<psrearm::Rearm>,
    /// dip34 LOG-ONLY annotations' state (pslog34.rs; empty with their flags off)
    l34: L34,
    /// dip35 LOG-ONLY fam reads' state (pslog35.rs; no client with the flag off)
    l35: L35,
    /// dip36 LOG-ONLY FP-NOBOT (pslog36.rs; None with the flag off: nothing sent, no thread)
    fp: Option<pslog36::Fp>,
    /// dip36 LIVE blocklist (psblock.rs; None without --presend-live-blocklist)
    bl: Option<psblock::Blocklist>,
    /// dip37 FEE A/B's counters (psfeeab.rs; None with it off: nothing of it runs)
    fab: Option<psfeeab::FabSt>,
    /// dip37 the whale / dumper ledger's window wallets, save slot, skips (pswh.rs; empty with it off)
    whs: pswh::WhSt,
    /// dip37 HYBRID-2's per-mint scored-dump counter (None with its flags off)
    h2: Option<psh2::H2>,
    /// dip37 the holder ledger's window keys / counters and the ledgers' control file (pshl.rs)
    hls: pshl::HlSt,
    /// dip38 the launchers, chains, windows, ledgers of the anti-bait log (pslog38.rs; empty and idle with its flags off)
    l38: pslog38::L38,
    /// dip38 PSM12-S1's live mode, armed windows' verdicts, counts (pss1.rs; idle with its log off)
    s1: pss1::S1St,
    /// dip39 the bot depth gate's list and book (psbd.rs; None with it off)
    bd: Option<psbd::Bd>,
    /// dip41 the dumper ledger + the WIDE-DUMPER tier (None = off, the default; psdl.rs)
    wd: Option<psdl::Wd>,
    /// dip42 FAM2 (LOG ONLY): the family's trades per mint (None = off, the default; psfam2.rs)
    f2: Option<psfam2::Fam2>,
    /// dip42 Q1 (LOG ONLY): the handle of its thread (None = off, the default; psq1.rs)
    q1: Option<psq1::Q1Tap>,
    /// dip45 FLEET SIGNAL shadow (LOG ONLY): the handle of its thread (None = off, the default; ps45_fleet.rs)
    fleet: Option<ps45_fleet::FleetTap>,
    /// dip43 Builder A's state (ps43.rs; idle by default)
    d43: ps43::D43,
    /// dip43 B: the lots exits under way, the lots mode, counters (empty with its flags off)
    b43: ps43_b::B43St,
    /// dip46 probes / A/B (psprobe46.rs; idle with its flags off)
    p46: psprobe46::P46,
    /// dip47 GRPSIGN snapshots (psgrp47.rs; idle with its flag off)
    g47: psgrp47::G47,
    /// dip47 hot keys + filter state (psctl47.rs)
    f47: psctl47::F47,
    /// dip47 re-arm fleet rule: the mints' fleet tries (empty with the rule off)
    rf47: psrfleet47::Rf47,
    /// dip47 FUNDER-CLUSTER log (LOG ONLY; None = off)
    fu47: Option<psfunder47::Funder>,
    /// dip48 FOLLOWER-FLOW log (LOG ONLY; None = off)
    fl48: Option<psflow48::Flow48>,
    /// dip49 RIVAL GATE's main-loop side (None = off)
    rg49: Option<psrival49::Rg49>,
    /// dip52 PRE-DL7 (None = off, the default; ps52_predl7.rs)
    pd7: Option<ps52_predl7::Pd7>,
    /// dip53 MH1 (None = off, the default; ps53_mh1.rs)
    mh1: Option<ps53_mh1::Mh1>,
    /// dip55 SELL TIP A/B + sell landing stats (None = off, the default; ps55_sell.rs)
    ss55: Option<ps55_sell::Ss>,
    /// dip56 WF1 log (None = off, the default; ps56_wf1.rs)
    wf1: Option<ps56_wf1::Wf1>,
    /// dip62 WF1 LIVE (None without the interlock; ps62_wf1.rs)
    wf1l: Option<ps62_wf1::Live>,
    /// dip57 BT1 / BT2 (None = off, the default; ps57_bt.rs)
    bt: Option<ps57_bt::Bt>,
    /// dip61: the BT timing / per-kind tries and fees now (ps61.rs; all off = dip60)
    d61: ps61::D61,
    /// dip62f: the re-arm positions' own exit (ps62f.rs; off = dip62e)
    d62f: ps62f::D62F,
    /// dip62g: the lanes switched off ("lanes_off"; ps62g.rs; none = dip62f)
    d62g: ps62g::D62G,
    /// dip62h: the BT creator-exit annotation (ps62h.rs; off = dip62g)
    d62h: ps62h::D62H,
    /// dip62i: the PD7 rival gate (ps62i.rs; off = dip62h)
    d62i: ps62i::D62I,
    /// dip62j: the circuit breaker's hot spec key (ps62j.rs; unused = dip62i)
    d62j: ps62j::D62J,
    /// dip62l: the TOOLMARK filter (ps62l.rs; off = dip62k) and its control file reader
    tm62: ps62l::Tm62,
    tm62_ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    /// dip62m: the current executed tx's post token balances as the true-balance book took them (None: no book / the tx came without
    /// them); only kept with a SPLIT / DEVX list flag (did a watched wallet's sale close its token account)
    tb62: Option<Vec<arbx::feeds::TokBal>>,
    /// dip62n: the HM1 worker's answers waiting for the main loop (a test run's inline engine; empty in a run)
    hm1_q: Vec<pshm1::WOut>,
    /// dip62m: the kill switch's / profit lock's hot keys (ps62n.rs)
    r62: ps62n::R62,
    /// dip63: the send profiles' main-loop side (setups, lean accounts, the PF1 trigger hook; empty while every arm is on base)
    sp63: pssend63::Main63,
    /// dip63 part 3: PF1 (idle until a PF1 key is in the control file)
    pf1: ps63_pf1::Pf1,
    /// dip65 the rug guard (its keys, rule A's state, the counters; nothing until a dip65 key is in the control file)
    rg65: ps65_rg::Rg65,
    /// dip89 BUNDLEBAIT (ps89_bb.rs): its keys, the create-slot state, the counters
    bb89: ps89_bb::Bb89,
    /// dip75: "tbal_prune" (the key, its counters)
    pr75: ps75_prune::Pr75,
    /// dip75: the size tiers (the keys, the windows armed under them, the counters)
    tr75: ps75_tier::Tr75,
    /// dip75: E5F (log only): its keys, the open shadow windows, the counters
    e5f: ps75_e5f::E5f,
    /// dip78 MC2 (ps78_mc2.rs; idle until "mc2" leaves off)
    mc2: ps78_mc2::Mc2,
    /// dip81 LC1 (ps81_lc1.rs; idle until "lc1" leaves off)
    lc1: ps81_lc1::Lc1,
    /// dip82 KESTREL (ps82_kestrel.rs; idle until "kestrel" leaves off)
    kes: ps82_kestrel::Kes,
    /// dip79 CROWDEXIT2 (nothing until a crowdexit2 key / "guard_max_floors" is in the control file)
    pub(crate) cx2: ps79_cx2::Cx2,
    /// dip79 "buy_alt" / "buy_alt_ab" (nothing until one of them is in the control file)
    pub(crate) alt79: ps79_alt::Alt79,
    /// dip67 GRAD-DUMP (nothing while "gd" was never in the control file)
    pub(crate) gd67: gd67::Gd67,
    /// dip68 CROWDEXIT (nothing until a crowdexit key is in the control file)
    pub(crate) cx68: ps68_cx::Cx68,
    /// dip68 MC1 (nothing until "mc1" leaves off)
    pub(crate) mc68: ps68_mc1::Mc68,
    /// dip87 MC3 (nothing until "mc3" leaves off)
    pub(crate) mc3: ps87_mc3::Mc87,
    /// dip90: the state arms' live windows (nothing until BOUNCER / SEER armed one) and BOUNCER (nothing until "bn1" leaves off)
    pub(crate) x90: ps90_x::X90,
    pub(crate) bn1: ps90_bn1::Bn1,
    /// dip90 SEER (nothing until "sr1" leaves off)
    pub(crate) sr1: ps90_sr1::Sr1,
    /// dip92 RECON (nothing until "rec1" leaves off)
    pub(crate) rec1: ps92_rec1::Rec1,
    /// dip95 THE POOL ARM (nothing until "pp1" leaves off)
    pub(crate) pp1: ps95_pp1::Pp1,
    /// dip100 SELLER (nothing until "sl1" leaves off)
    sl1: ps100_sl1::Sl1,
    /// dip111 SELLER2, and the thread the two share (nothing until "sl1" or "sl2" leaves off)
    sl2: ps111_sl2::Sl2, slt: ps111_sl2::Slt,
    /// dip112 SWEEP (nothing until "sw1" leaves off)
    sw1: ps113_sw1::Sw1,
    /// dip115 MARKHOR 2 (nothing until "mk2_mode" leaves off)
    mk2: ps120_mk2::Mk2,
    /// dip118 CREW, notes only (nothing until "crew_mode" leaves off)
    crew: ps125_crew::Crew,
    /// dip121 CV, notes only (nothing until "cv_mode" leaves off)
    cv: ps128_cv::Cv,
    /// dip115 MARKHOR 2, pools (nothing until "mk2_pools" leaves off)
    mk2p: ps121_mk2p::Mk2p,
    /// dip114 SELLER 3, the sending part (nothing until "sl3_mode" was live once)
    sl3: ps119_sl3live::Sl3,
    /// dip90 part 4: the "behind" tag (nothing until "behind_tag" is on)
    pub(crate) bh90: ps90_bh::Bh90,
    /// dip99: the signatures booked as fills in this run (a second copy of one is never booked again)
    fills99: rustc_hash::FxHashSet<[u8; 64]>,
    /// dip69 SCH (nothing until "sch" leaves off)
    pub(crate) sch69: ps69_sch::Sch69,
    /// dip71 LEADCOPY (nothing until "leadcopy" leaves off)
    pub(crate) lc71: ps71_lc::Lc71,
    /// dip73: the sell profile's keys and decisions (nothing without a dip73 key in the control file)
    pub(crate) ps73: ps73_sell::Ps73,
    /// dip73 part 4: the RA skip shadow's keys and counts (nothing without its key)
    pub(crate) rss73: ps73_rss::Rss73,
    pub(crate) pp70: ps70_paper::Pp70,
}

impl PsLive {
    /// start the probe: the routes, the writer and sender threads; the feed's failed-transaction side channel for our wallet
    #[allow(clippy::too_many_arguments)]
    pub fn start(cfg: Cfg, key: Arc<SigningKey>, user: Pk, rpc: &Arc<rpc::Rpc>, path: &Arc<send::Path>, log: &Arc<DipLog>, mtx: tokio::sync::mpsc::UnboundedSender<Msg>,
                 allow_holder: bool, cohort: &std::collections::HashSet<String>) -> Result<PsLive> {
        let guard = SLOT_GUARD.get().map(|g| g.0).context("--presend-live needs --buy-max-slot-delta N (the on-chain slot deadline, verified at start)")?;
        // dip20 QUIET: the follower-bot list is read (and refused when bad) before any thread starts
        let fbots = match (&cfg.quiet.fbots, cfg.quiet.skip) { (Some(f), true) => load_fbots(f)?, _ => FxHashSet::default() };
        let paths = ALL_PATHS.get().context("--presend-live: the send paths are not built")?;
        let reactive = reactive_paths(path);
        let rmap = parse_routes(&cfg.routes, paths, &reactive, cfg.tip)?;
        // dip37: arm B's tip override is held to every attempt path's minimum tip as A's (nothing with the A/B off or no B tip)
        if cfg.fab.on && cfg.fab.tip.is_some() { parse_routes(&cfg.routes, paths, &reactive, cfg.fab.tip).context("--presend-live-ab-tip-lamports")?; }
        // dip55: MH1's own lanes must be lanes of the run's routes; its own tip is held to every lane's minimum it may use
        cfg.bt.check_routes(&rmap.values().flat_map(|ps| ps.iter().map(|p| (p.name.clone(), p.tip(0).map(|_| p.kind.min_tip())))).collect::<Vec<_>>())?;
        cfg.wf1x.check_routes(&rmap.values().flat_map(|ps| ps.iter().map(|p| (p.name.clone(), p.tip(0).map(|_| p.kind.min_tip())))).collect::<Vec<_>>())?;
        cfg.mh1x.check_routes(&rmap.values().flat_map(|ps| ps.iter().map(|p| (p.name.clone(), p.tip(0).map(|_| p.kind.min_tip())))).collect::<Vec<_>>())?;
        if rmap.keys().any(|c| c != "default") && lat::BOOK.read().unwrap().is_none() { bail!("--presend-live-routes by leader class needs the leader book: add --route-by-client (or use default=... only)"); }
        let fast = fastfire::get();
        let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
        let mut desc = Vec::new();
        for (c, ps) in &rmap {
            let v: Vec<RouteP> = ps.iter().map(|p| {
                let f = fast.and_then(|f| f.fps.iter().find(|x| x.path.name == p.name)).and_then(|x| match &x.kind { fastfire::Kind::Http { conn, json } => Some((conn.clone(), *json)), _ => None });
                RouteP { path: p.clone(), fast: f, bucket: send::TokenBucket::new(cfg.path_max_per_sec as f64, (cfg.path_max_per_sec as u32 / 4).max(1)) }
            }).collect();
            desc.push(format!("{c}={}", v.iter().map(|r| format!("{}{}", r.path.name, if r.fast.is_some() { "(fast)" } else { "(async)" })).collect::<Vec<_>>().join("+")));
            routes.insert(c.clone(), v);
        }
        // dip113: lanes for SELLER's / SELLER2's extra tries alone (absent = none; no leader's route has them). Held to the same rules as every lane of a route
        if let Some(l) = crate::arg(ps116_more::FLAG) {
            let names = ps116_more::asked(&l).map_err(anyhow::Error::msg)?;
            ps116_more::apart(&names, routes.values().flatten().map(|r| r.path.name.as_str())).map_err(anyhow::Error::msg)?;
            let v = parse_routes(&format!("default={}", names.join("+")), paths, &reactive, cfg.tip).context(ps116_more::FLAG)?.remove("default").unwrap_or_default();
            for p in &v { ps116_more::may(&p.name, Some((p.kind, p.host()))).map_err(anyhow::Error::msg)?; }
            let v: Vec<RouteP> = v.iter().map(|p| {
                let f = fast.and_then(|f| f.fps.iter().find(|x| x.path.name == p.name)).and_then(|x| match &x.kind { fastfire::Kind::Http { conn, json } => Some((conn.clone(), *json)), _ => None });
                RouteP { path: p.clone(), fast: f, bucket: send::TokenBucket::new(cfg.path_max_per_sec as f64, (cfg.path_max_per_sec as u32 / 4).max(1)) }
            }).collect();
            desc.push(format!("extra tries only (off until \"sl1_extra_lanes\" / \"sl2_extra_lanes\" name them)={}", names.join("+")));
            routes.insert(ps116_more::CLASS.into(), v);
            ps116_more::open(names);
        }
        // dip114: SELLER 3 may be made live in this run (never by itself: ps119_sl3live.rs says what else it takes)
        if ps119_sl3live::open(crate::arg(ps119_sl3live::FLAG).as_deref()).map_err(anyhow::Error::msg)? { desc.push("SELLER 3 can be made live in this run".into()); }
        if ps124_mk2live::open(crate::arg(ps124_mk2live::FLAG).as_deref()).map_err(anyhow::Error::msg)? { desc.push("MARKHOR 2's curve part can be made live in this run".into()); }
        if ps122_mk2plive::open(crate::arg(ps122_mk2plive::FLAG).as_deref()).map_err(anyhow::Error::msg)? { desc.push("MARKHOR 2's pools can be made live in this run".into()); }
        // dip118: CREW may be made live in this run (never by itself: ps126_crewlive.rs says what else it takes)
        if ps126_crewlive::open(crate::arg(ps126_crewlive::FLAG).as_deref()).map_err(anyhow::Error::msg)? { desc.push("CREW can be made live in this run".into()); }
        // dip122: CV may be made live in this run (never by itself: ps129_cvlive.rs says what else it takes)
        if ps129_cvlive::open(crate::arg(ps129_cvlive::FLAG).as_deref()).map_err(anyhow::Error::msg)? { desc.push("CV can be made live in this run".into()); }
        desc.sort();
        let slot_ns = arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000;
        let out = spawn_writer(log.clone());
        // dip36 (log-only): the FP-NOBOT thread (refused here, before the sender starts, when its bot list is bad; None with the flag off)
        let fp = pslog36::Fp::start(&cfg, user, &out, false)?;
        // dip36 LIVE blocklist (a bad / missing file refuses the start; None without the flag)
        let bl = cfg.blocklist.as_deref().map(psblock::Blocklist::load).transpose()?;
        if let Some(b) = &bl {
            eprintln!("DIP PRESEND LIVE BLOCKLIST (dip36, LIVE): {} wallets from {} (version {}); an arm is skipped when the T2 whale / re-arm dumper / a holder >= {}% is listed; re-read on change",
                b.set.len(), b.path, b.ver, cfg.blocklist_pct);
        }
        let (atx, arx) = crossbeam_channel::unbounded::<Att>();
        let sh = Arc::new(Shared { wins: Mutex::new(Vec::new()), stop: AtomicBool::new(false), pause_reactive: AtomicBool::new(false), pause_pos: AtomicBool::new(false), pause_fee: AtomicBool::new(false),
            brk_until: AtomicU64::new(0), brk_losses: Mutex::new(VecDeque::new()), brk_trips: AtomicU64::new(0), brk_cur: Default::default(), bl_send_live: AtomicBool::new(true), bl_withheld: Default::default(), bl_would: Default::default(), bd: Default::default(), cr: Mutex::new(FxHashMap::default()), wh: Mutex::new(Default::default()), hl: Mutex::new(FxHashMap::default()),
            slot: AtomicU64::new(0), seq: AtomicU64::new(0), sent: AtomicU64::new(0), dry: AtomicU64::new(0), exited: AtomicBool::new(false), skips: Mutex::new(FxHashMap::default()), build_us: Mutex::new(Ring::default()), g43: Default::default(), p46: Default::default(), f47: Default::default(), rf: Default::default(), rg: Default::default(), rv7: Default::default(),
            sp63: pssend63::Sh63::run(), pf1: Default::default(), m2: Default::default(), lc1: Default::default(), kes: Default::default() });
        // dip39 BOT DEPTH: the start mode and the list (a bad / missing list: FAIL OPEN, a warning; None with it off)
        sh.bd.live.store(cfg.bd_live, Ordering::SeqCst);
        let bd = cfg.bd.map(|g| psbd::Bd::open(g, cfg.bd_list.as_deref(), cfg.bd_state.as_deref(), &user));
        if let Some(b) = &bd {
            let src = match (&b.gate, &b.org) {
                (psbd::Gate::List { .. }, _) => format!("list {}: {}", b.path, match &b.err { None => format!("{} wallets (re-read on change)", b.n_list()),
                    Some(e) => format!("NOT LOADED ({e}): FAIL OPEN, nothing withheld until a good list is read") }),
                (_, _) => format!("organic warm-up: FAIL OPEN until the quick-trip history covers the hours | state {}", match (&cfg.bd_state, &b.err) {
                    (None, _) => "none".to_string(), (Some(p), None) => format!("{p} (used if saved <= 30 min before the first trade)"), (Some(p), Some(e)) => format!("{p} NOT read: {e}") }),
            };
            eprintln!("DIP PRESEND LIVE BOT DEPTH (dip39, {}): a pre-send attempt (T2 + re-arm) failing {} is {} | {src} | the control file's \"botdepth\": live|log flips it",
                if cfg.bd_live { "LIVE" } else { "LOG ONLY" }, b.gate.desc(), if cfg.bd_live { "WITHHELD (the window stays armed)" } else { "logged (never withheld)" });
        }
        // dip41 the dumper ledger + the WIDE-DUMPER tier (its state preloaded; None with it off)
        let wd = cfg.dl_on.then(|| psdl::Wd::open(cfg.wd, cfg.wd_live, cfg.qf, cfg.qf_filt, cfg.qf_live, cfg.wd_size, cfg.dl_state.as_deref()));
        if let Some(w) = &wd {
            eprintln!("DIP PRESEND LIVE WIDE DUMPER (dip41, {}): fast-dump ledger of every >= 3% buy (dumped = >= 30% sold within {} slots, counted after {} slots, last {} per wallet) | \
                a whale's first crossing into [3%, {}%) at age >= {} slot(s) whose whale has >= {} resolved buys and >= {:.0}% dumped, one window per token: {} | size {:.3} SOL | state {} | the control file's \"widedumper\": live|log flips it",
                if cfg.wd_live { "LIVE" } else { "LOG ONLY" }, cfg.wd.win, psdl::DL_RESOLVE_SLOTS, psdl::DL_KEEP, cfg.whale_pct, cfg.min_age_slots.max(1), cfg.wd.n, cfg.wd.score * 100.0,
                if cfg.wd_live { "a T2-path window (every live filter, kind \"wide\")" } else { "logged (presend_live_widedumper), nothing sent" }, cfg.wd_size as f64 / 1e9,
                match (&cfg.dl_state, &w.err, w.loaded) { (None, _, _) => "none (empty ledger)".to_string(), (Some(p), Some(e), _) => format!("{p} NOT read ({e}): EMPTY ledger"),
                    (Some(p), None, Some(0)) => format!("{p} (not there yet: empty ledger)"), (Some(p), None, n) => format!("{p}: {} wallets preloaded", n.unwrap_or(0)) });
            if let Some(q) = cfg.qf {
                eprintln!("DIP PRESEND LIVE QF2 (dip41, {}): a whale's first >= 3% crossing whose whale has >= {} resolved >= 3% buys and sold within {} slots on >= {:.0}% of them, \
                    filters {} (SOL in, curve vSOL after, age slots): 3..{}% -> {} ; >= {}% (T2) -> annotated only | the control file's \"qf2\": live|log flips it",
                    if cfg.qf_live { "LIVE" } else { "LOG ONLY" }, q.n, q.win, q.score * 100.0, cfg.qf_filt.spec(), cfg.whale_pct,
                    if cfg.qf_live { "a T2-path window (kind \"qf2\")" } else { "logged (presend_live_qf2), nothing sent" }, cfg.whale_pct);
            }
        }
        // dip42 FAM2 + Q1 (both LOG ONLY; None with them off): FAM2's book; Q1's own thread (its lists read, its start record)
        let f2 = cfg.f2.clone().map(psfam2::Fam2::new);
        if let Some(f) = &f2 {
            eprintln!("DIP PRESEND LIVE FAM2 (dip42, LOG ONLY): \"fam2\" on every arm / skip / fill / realized record = the 2NUM family's wallets ({}) that traded the token in the last {} slots; nothing is withheld",
                f.cfg.wallets.iter().map(|w| b58(w)[..8].to_string()).collect::<Vec<_>>().join(", "), f.cfg.slots);
        }
        let q1 = cfg.q1.clone().map(|c| psq1::Q1Tap::start(c, user, &out, false));
        // dip45 (LOG ONLY; None with it off): the fleet shadow's own thread
        let fleet = cfg.fleet.clone().map(|c| ps45_fleet::FleetTap::start(c, user, &out, false));
        arbx::feeds::own_fail_watch(user);
        // dip32: the creator histories' preload (the offline seed / the last run's state)
        if let Some(p) = &cfg.cr_state {
            match cr_load(p) {
                Ok(m) => { eprintln!("DIP PRESEND LIVE CREATOR GATE: preloaded {} creators from {p} (saved back every ~10 min and at the run's end)", m.len()); *sh.cr.lock().unwrap() = m; }
                Err(e) => eprintln!("DIP PRESEND LIVE CREATOR GATE: no preload from {p} ({e:#}); the histories start empty"),
            }
        }
        // dip37: the whale / dumper ledger (LIVE) and its preload (a missing file: an empty ledger)
        if cfg.wh_on() {
            let n = match &cfg.wh_state {
                Some(p) if std::path::Path::new(p).exists() => {
                    let m = pswh::wh_load(p)?;
                    let s = format!("{} wallets preloaded from {p} (T2 {}, re-arm {}){}", m.all.len(), m.t2.len(), m.re.len(),
                        if cfg.wh_split && m.t2.is_empty() && m.re.is_empty() { ": NOTE the file has no split ledgers: with --presend-live-wh-split on they start EMPTY" } else { "" });
                    *sh.wh.lock().unwrap() = m;
                    s
                }
                Some(p) => format!("NOTE: {p} does not exist: the ledger starts EMPTY (saved there every ~10 min and at the run's end)"),
                None => "no state file: the ledger starts empty and is not saved".to_string(),
            };
            eprintln!("DIP PRESEND LIVE WHALE LEDGER (dip37, LIVE): skip an arm whose T2 whale / re-arm dumper has rule {} with us | {n}", cfg.wh_spec());
        }
        // dip37: the holder ledger (LIVE) and its preload (a missing file: an empty ledger)
        if cfg.hl_on() {
            let n = match &cfg.hl_state {
                Some(p) if std::path::Path::new(p).exists() => { let m = pshl::hl_load(p)?; let s = format!("{} wallets preloaded from {p}", m.len()); *sh.hl.lock().unwrap() = m; s }
                Some(p) => format!("NOTE: {p} does not exist: the ledger starts EMPTY (saved there every ~10 min and at the run's end)"),
                None => "no state file: the ledger starts empty and is not saved".to_string(),
            };
            eprintln!("DIP PRESEND LIVE HOLDER LEDGER (dip37, LIVE): skip an arm with a holder >= {}% whose positions with us sum <= -{} SOL and never won >= {} SOL{} | {n}",
                cfg.hl_pct, cfg.hl_loss as f64 / 1e9, cfg.hl_win as f64 / 1e9, if cfg.hl_learn { " | learns from the shadow's paper on its T2 skips" } else { "" });
        }
        let sc = SCfg { cfg: cfg.clone(), user, key: (*key).clone(), guard, routes, handle: tokio::runtime::Handle::current(), fpg: fp.as_ref().map(|f| f.gs.clone()) };
        let fee1 = cfg.fail_fee();
        let line = format!("DIP PRESEND LIVE{} | T2 whale >= {}% -> window {} slots from +{} ms (create-slot triggers {}) | {} attempts per slot ({:.0} ms apart), {:.3} SOL, limit = latest price x {:.2}, \
            deadline slot + {} | CU {} x {} uL (a failed attempt {} lamports) | routes {} | caps: {} fills, fees {:.4} SOL per rolling 24 h (pause), {} attempts/s ({} per path) | one position {} | exit {} slots{} / TP +{:.0}% / SL -{:.0}% | min token age {}",
            if cfg.dry { " DRY (builds + signs + logs; NEVER sends)" } else { " (REAL attempts)" }, cfg.whale_pct, cfg.window_slots, cfg.live_ms, if cfg.create_slot { "on" } else { "skipped" },
            cfg.k, slot_ns as f64 / 1e6 / cfg.k as f64, cfg.spend as f64 / 1e9, 1.0 - cfg.drop, cfg.deadline_slots, cfg.cu_limit, cfg.cu_price, fee1, desc.join(";"), if cfg.max_fills == 0 { "unlimited".to_string() } else { cfg.max_fills.to_string() },
            cfg.fee_budget as f64 / 1e9, cfg.max_per_sec, cfg.path_max_per_sec, if cfg.one_position { "on" } else { "off" }, cfg.exit_slots,
            if cfg.exit_ms > 0 { format!(" or {} ms after the fill (dip22, first)", cfg.exit_ms) } else { String::new() }, cfg.tp * 100.0, cfg.sl * 100.0,
            if cfg.min_age_slots == 0 { "off".to_string() } else { format!("{} slots (younger skipped)", cfg.min_age_slots) });
        // dip26: the re-arm's config at the END of the start-up line, only when on (the monitors read the line's earlier parts; a line of its
        // own starting "DIP PRESEND LIVE" would replace dipmon's parse of this one)
        let line = if cfg.rearm.on { format!("{line} | {}", rearm_desc(&cfg)) } else { line };
        // dip51: the dense front, at the END, only when on
        let line = format!("{line}{}", cfg.d51.desc());
        // dip27: also at the END, only when on
        let line = if cfg.lone_whale_slots > 0 { format!("{line} | LONE WHALE SKIP ON: a trigger whose whale is the only buyer in the last {} slots is skipped (after QUIET)", cfg.lone_whale_slots) } else { line };
        let line = if cfg.ann { format!("{line} | ANN ON (log-only): buyers/creator at arm, other holder at signing, ctx85 + holder clocks at fills") } else { line };
        // dip28: also at the END, only when on
        let line = if cfg.cr_on() { format!("{line} | CREATOR GATE {}:{}{}", if cfg.cr_log { "LOG ONLY (verdict as cr.would on the records, never a skip)" } else { "ON" }, cfg.cr_unf.map(|(k, h)| format!(" skip when the creator's last {k} positions in {} h were all not followed;", h / 3_600_000_000_000)).unwrap_or_default(),
            if cfg.cr_loss > 0 { format!(" skip when >= {} of our positions on its tokens realized <= -{} SOL", cfg.cr_loss_n, cfg.cr_loss as f64 / 1e9) } else { String::new() }) } else { line };
        let line = if cfg.f3_log { format!("{line} | F3 LOG (QUIET3-A, fresh holders) ON") } else { line };
        // dip34: the log-only annotations, only when on
        let l34d: Vec<String> = [(cfg.seen_h > 0.0).then(|| format!("seen whale {} h", cfg.seen_h)), cfg.eqgrp_log.then(|| "equal-size groups".to_string()),
            cfg.q4_log.then(|| "QUIET4 fields".to_string())].into_iter().flatten().collect();
        let line = if l34d.is_empty() { line } else { format!("{line} | DIP34 LOG ({})", l34d.join(", ")) };
        // dip35: only when on
        let line = if cfg.fam_log { format!("{line} | DIP35 FAM LOG (holders read at every arm via {}, <= {} at once; hit = fam >= {}%)",
            if cfg.fam_rpc.is_some() { "--presend-live-fam-rpc" } else { "rpc_url" }, pslog35::FAM_INFLIGHT, cfg.fam_thr) } else { line };
        let line = if cfg.breaker.on() { format!("{line} | CIRCUIT BREAKER ON: {}", cfg.breaker.desc()) } else { line };
        let line = if cfg.deep_drop > 0.0 { format!("{line} | DEEP LIMIT ON: limit {:.2}x (drop {}) while another wallet holds >= {DEEP_OB6}% at signing (T2 + re-arm)", 1.0 - cfg.deep_drop, cfg.deep_drop) } else { line };
        // dip37: also at the END, only when on
        let line = if cfg.fab.on { format!("{line} | {}", cfg.fab.desc(cfg.cu_limit, cfg.cu_price, cfg.tip)) } else { line };
        // dip38: also at the END, only when on
        let line = if cfg.blocklist_launcher { format!("{line} | BLOCKLIST LAUNCHER MATCH ON (the create tx's fee payer listed -> skip)") } else { line };
        let line = if cfg.insider_log || cfg.shape_log { format!("{line} | DIP38 ANTI-BAIT LOG ({}{})", if cfg.insider_log { format!("launcher + funding resolver {} rps{} + INSIDER / FAMILY / FAMILY LEDGER {}h <= -{} SOL",
            cfg.fund_rps, if cfg.fund_rpc.is_some() { " via --presend-live-fund-rpc" } else { " via public RPC" }, pslog38::FL_WIN_NS / 3_600_000_000_000, pslog38::FL_LOSS as f64 / 1e9) } else { String::new() },
            if cfg.shape_log { format!("{}SHAPE LEDGER {}h <= -{} SOL", if cfg.insider_log { "; " } else { "" }, pslog38::SH_WIN_NS / 3_600_000_000_000, pslog38::SH_LOSS as f64 / 1e9) } else { String::new() }) } else { line };
        // dip39: also at the END, only when on
        let line = match &cfg.bd { Some(g) => format!("{line} | BOT DEPTH {} {}", if cfg.bd_live { "LIVE" } else { "LOG" }, g.desc()), None => line };
        // dip43 B: one line per item (on or off), before the main line
        for l in cfg.b43.desc_lines(cfg.max_per_sec, cfg.path_max_per_sec, cfg.live_ms) { eprintln!("{l}"); }
        eprintln!("{line}");
        // dip43: one line per Builder A feature (lines of their own, after the start-up line: the monitors parse that one)
        for l in cfg.c43.banner(cfg.fpnb_log) { eprintln!("{l}"); }
        // dip43e: the dump exit and the whale ledger's kinds (lines of their own)
        eprintln!("DIP43E DUMP EXIT: {}", match cfg.dump_exit { Some((s, c, x)) => format!("ON, LOG ONLY unless the control key dump_exit = live: would sell at once when another wallet sells >= {:.2} SOL in one trade{} into an open position{}",
            s as f64 / 1e9, if c > 0 { format!(" or the sells into the hold sum >= {:.2} SOL", c as f64 / 1e9) } else { String::new() }, if x > 0.0 { format!(", only when the position is down >= {:.0}%", x * 100.0) } else { String::new() }), None => "off".into() });
        if cfg.wh_on() { eprintln!("DIP43E WHALE LEDGER KINDS: the live rule blocks {}", match cfg.wh_kinds { 1 => "T2 whales only", 2 => "re-arm dumpers only", _ => "T2 whales and re-arm dumpers" }); }
        // dip43 C2: its own line (never starting "DIP PRESEND LIVE"): the guard's mode and settings, "off" by default
        eprintln!("{}", cfg.g43.as_ref().map_or_else(|| "GUARD (dip43 snipe-guard) off: every try carries the Lighthouse slot deadline (dip42)".to_string(), |g| g.desc()));
        // dip46: its lines (never starting "DIP PRESEND LIVE")
        for l in PsLive::banner46(&cfg) { eprintln!("{l}"); }
        let thread = {
            let (sh, out) = (sh.clone(), out.clone());
            std::thread::Builder::new().name("ps-send".into()).spawn(move || sender(sh, sc, out, atx)).context("ps-send thread")?
        };
        if !cfg.dry {
            let mut body = arbx::alerts::format::Body::new()
                .kv("size", format!("{:.3} SOL", cfg.spend as f64 / 1e9)).kv("attempts", format!("{} per slot, {} lamports each when failed", cfg.k, fee1))
                .kv("caps", format!("{} fills, {:.4} SOL fees per rolling 24 h", if cfg.max_fills == 0 { "unlimited".to_string() } else { cfg.max_fills.to_string() }, cfg.fee_budget as f64 / 1e9));
            // dip26: only with the re-arm on
            if cfg.rearm.on { body = body.kv("re-arm", format!("ON, {:.3} SOL, window to dump + 3 + {}, QUIET {}:{}, R5 skip {}", cfg.rearm.spend as f64 / 1e9, cfg.rearm.gap,
                cfg.rearm.stop.n, cfg.rearm.stop.m, if cfg.rearm.r5_skip { "on" } else { "off" })); }
            tg::raise(arbx::alerts::Level::Info, "dip_presend_live", "start", "🧪", "PRESEND LIVE probe ON", body, false);
        }
        let mut det = pl::Detector::new(cfg.whale_pct);
        det.idle_slots = 6 * 3600 * 1000 / 212;
        // dip27: the hold clocks only with the annotations on
        det.track = cfg.ann;
        // dip28: the hold clocks' preload (the last run's saved state / the offline seed)
        if let Some(p) = &cfg.holds_state {
            match holds_load(&mut det, p) {
                Ok(n) => eprintln!("DIP PRESEND LIVE HOLD CLOCKS: preloaded {n} wallets from {p} (saved back at the run's end)"),
                Err(e) => eprintln!("DIP PRESEND LIVE HOLD CLOCKS: no preload from {p} ({e:#}); they start empty and are saved at the run's end"),
            }
        }
        // dip20 QUIET: its state (None without its flags), the preload thread (background, lowest CPU priority; its answer is merged
        // in tick())
        // dip21: the state journal first (its dumps are history at once and go with the preload), its writer, then the preload
        let (mut qstate, mut qrec): (Vec<String>, Option<serde_json::Value>) = (Vec::new(), None);
        let qt = cfg.quiet.on().then(|| {
            let mut q = Quiet::new(&cfg.quiet, cohort, fbots, arbx::feeds::clock::now_ns(), true);
            if let Some((line, rec, compacted)) = q.open_state(q.start_ns) {
                qstate.push(line);
                qrec = Some(rec);
                if let Some(w) = compacted.and_then(|c| q.spawn_journal(c)) { qstate.push(w); }
            }
            q.spawn_preload(Duration::from_secs(25 * 60));
            q
        });
        if let Some(q) = &qt {
            eprintln!("DIP PRESEND LIVE QUIET: stop {} | skip {}{}", q.cfg.stop.map(|s| format!("at trigger + {} slots with < {} other trades", s.n, s.m)).unwrap_or("off".into()),
                if q.cfg.skip { format!("on: all 4 signals (since_last >= 1, no cohort holder ({} wallets), < 2 follower bots ({} wallets), whale's dumps of the last {} h drew < {} buyers or none)",
                    q.coh.len(), q.fb.len(), q.cfg.hist_h, q.cfg.fol) } else { "off".into() },
                if q.cfg.skip { format!(" | arm rule from {} (warm-up {} min){}", ts_pkt(q.arm_at()), q.cfg.warmup_min,
                    match q.pre { PreSt::Running => format!("; preload of {} h from {} RUNNING (the arm rule turns on when it is merged)", q.cfg.hist_h, q.cfg.preload.as_deref().unwrap_or("")),
                                  PreSt::Failed => format!("; preload FAILED to start: {}", q.pre_info), _ => String::new() }) } else { String::new() });
        }
        for l in &qstate { eprintln!("{l}"); }
        // dip23: the v2 annotation (log-only) and its ring
        let v2_log = cfg.quiet_v2_log;
        if v2_log { eprintln!("DIP PRESEND LIVE QUIET v2 LOG: every arm / skip record gets \"v2\" (trades in 60 s, at the 120 s high, drawdown, candidate skip = <= {} trades AND at the high); LOG ONLY, nothing acts on it", pq::V2_N_MAX); }
        // dip26: the re-arm's state (None when off)
        let rm = cfg.rearm.on.then(|| psrearm::Rearm::new(cfg.rearm.clone()));
        // dip34: the log-only annotations' books (None with their flags off)
        let l34 = L34::new(&cfg);
        // dip35: the holders-read client (None with the flag off)
        let l35 = L35::new(&cfg)?;
        // dip38: the anti-bait log's state and its funding resolver task (nothing with its flags off)
        let l38 = pslog38::L38::new(&cfg, Some(mtx.clone()))?;
        let fab_on = cfg.fab.on;
        // dip37 HYBRID-2: the dump notes from dipmode's M2 path (only with its flags)
        let h2_on = cfg.m2seen_on();
        if h2_on {
            psh2::M2SEEN.store(true, Ordering::SeqCst);
            eprintln!("DIP PRESEND LIVE HYBRID-2 (dip37): nd / m2max / h2_keep / h2_size on every arm and skip record (LOG ONLY){}",
                if cfg.m2seen_gate { " | M2-UNSEEN GATE LIVE: an arm with no M2-scored dump of its mint before the trigger is skipped" } else { "" });
        }
        // dip38 PSM12-S1 (nothing with its log off)
        let s1 = pss1::S1St::new(&cfg);
        if cfg.s1_log {
            eprintln!("DIP PRESEND LIVE PSM12-S1 (dip38): keep iff nd >= {} AND (re-arm OR T2 age >= {}) AND NOT whale ledger (n >= 1, sum <= -{} SOL) AND NOT cold (n == 0, nd < {}) | {}",
                pss1::S1_ND, pss1::S1_AGE, pss1::S1_WH_LOSS as f64 / 1e9, pss1::S1_COLD_ND,
                if cfg.s1_live == 0 { "LOG ONLY (\"s1\" on every arm, fill, realized)".to_string() } else { format!("LIVE GATE {} on parts {}", pslog36::mode_str(cfg.s1_live), pss1::parts_str(cfg.s1_parts)) });
        }
        let d61 = ps61::D61::new(&cfg.d61);
        let d62f = ps62f::D62F::new(&cfg.rx62);
        let d62g = ps62g::D62G::new(&cfg.routes);
        let d62i = ps62i::D62I::new(&cfg.rv62);
        let mut p = PsLive { cfg, det, wins: FxHashMap::default(), armed: FxHashMap::default(), wid: 0, sh, arx, atts: FxHashMap::default(), order: VecDeque::new(), lands: Vec::new(),
            tapes: FxHashMap::default(), pos: FxHashMap::default(), free_at: FxHashMap::default(), last_deadline: FxHashMap::default(), launches: FxHashMap::default(), last_sweep: 0, cr_saved: 0, cur_r41: false, ce: CrEarn::default(), checks: 0,
            par: FxHashMap::default(),
            st: Stats::default(), out, thread: Some(thread), user, key, rpc: rpc.clone(), path: Some(path.clone()), mtx, allow_holder, stopped: None, stopped_at: None,
            q: None, pid: 0, atas: FxHashMap::default(), quiet: FxHashMap::default(), ends: FxHashMap::default(), retry: Vec::new(), reading: FxHashMap::default(),
            tasks: Arc::new(AtomicU64::new(0)), qt, v2: v2_log.then(pq::V2Ring::new), fee_q: VecDeque::new(), fee_24h: 0, fee_paused: false, fee_pauses: 0, last_t: 0, rm, l34, l35, fp, bl,
            fab: fab_on.then(psfeeab::FabSt::default), whs: pswh::WhSt::default(), h2: h2_on.then(psh2::H2::default), hls: pshl::HlSt::default(), l38, s1, bd, wd, f2, q1, fleet,
            d43: Default::default(), b43: ps43_b::B43St::default(), p46: Default::default(), g47: Default::default(), f47: Default::default(), fills99: Default::default(), rf47: Default::default(), fu47: None, fl48: None, rg49: None,
            pd7: None, mh1: None, ss55: None, wf1: None, wf1l: None, bt: None, d61, d62f, d62g, d62h: Default::default(), d62i, d62j: Default::default(), tm62: ps62l::Tm62::new(false), tm62_ctl: None, tb62: None, hm1_q: Vec::new(), r62: Default::default(), sp63: Default::default(), pf1: Default::default(), rg65: Default::default(), bb89: Default::default(), gd67: Default::default(), cx68: Default::default(), mc68: Default::default(), mc3: Default::default(), x90: Default::default(), bn1: Default::default(), sr1: Default::default(), rec1: Default::default(), pp1: Default::default(), sl1: Default::default(), sl2: Default::default(), slt: Default::default(), sw1: Default::default(), mk2: Default::default(), crew: Default::default(), cv: Default::default(), mk2p: Default::default(), sl3: Default::default(), bh90: Default::default(), sch69: Default::default(), lc71: Default::default(), pp70: Default::default(), ps73: Default::default(), rss73: Default::default(), pr75: Default::default(), tr75: Default::default(), e5f: Default::default(), mc2: Default::default(), cx2: Default::default(), alt79: Default::default(), lc1: Default::default(), kes: Default::default() };
        // dip52: the rule's state (the saved list + the preload; its saver thread); None without the flag
        if p.cfg.pd7.on { p.pd7 = Some(ps52_predl7::Pd7::open_v(&p.cfg.pd7, true, &p.cfg.v62)); }
        // dip62m: the SPLIT / DEVX kinds' state (off without their list flags)
        if let Some(d) = p.pd7.as_mut() { d.m = ps62m::M62::new(&p.cfg.m62); d.h = pshm1::H1::new(&p.cfg.hm1); }
        // dip53: the MH1 rule on its own thread (the preload read here); None without the flag
        if p.cfg.mh1.on { p.mh1 = Some(ps53_mh1::Mh1::open55(&p.cfg.mh1, &p.cfg.mh1x, &p.out, true)); }
        // dip56: WF1 log on its own thread (the preload is read and judged here)
        if p.cfg.wf1.on && p.cfg.wf1x.allow {
            // dip62: the live state, then the wf1 thread with its ends of it
            let (mut lv, on, up) = ps62_wf1::Live::new(&p.cfg.wf1x);
            let d = ps56_wf1::Wf1::open_link(&p.cfg.wf1, &p.out, true, ps56_wf1::unix_now(), Some((on, up, p.cfg.wf1x.paper_tries())));
            lv.n_list = d.listed_n();
            p.wf1l = Some(lv);
            p.wf1 = Some(d);
            p.wf1l_probe_init(rmap.values().flat_map(|ps| ps.iter().cloned()).collect());
        } else
        if p.cfg.wf1.on { p.wf1 = Some(ps56_wf1::Wf1::open(&p.cfg.wf1, &p.out, true)); }
        // dip57: BT1 / BT2 on their own thread (the preload is read and its model self-tested here)
        if p.cfg.bt.any() { p.bt = Some(ps57_bt::Bt::open(&p.cfg.bt, &p.out, true)); }
        if let Some(r) = qrec { p.rec(r); }
        // dip37: the ledgers' control file decides the start modes (nothing without it)
        p.ledger_ctl_open();
        // dip39: the bot depth gate's start record (after the control file: its mode is the start mode; nothing with it off)
        p.bd_start();
        // dip41: the dumper ledger's start record (after the control file; nothing with it off)
        p.wd_start();
        // dip42: FAM2's start record (nothing with it off)
        p.f2_start();
        // dip43: the modes, the book, the taps, the control file's dip43 keys (a record only when an option is given)
        p.d43_start();
        // dip43 B: the control file's "exit_lots", its start record (nothing with its items off)
        p.b43_start();
        // dip46: the probe / A/B modes and the control file's "ab46" / "probe46" (a record only with its flags)
        p.p46_start();
        // dip52: the rule's start record, its mode from the control file (nothing without the flag; before the filter state fv 0)
        // dip62i: the PD7 rival gate's sender values and line, before the PD7 control file's first read (nothing without its flag)
        p.rv62_start();
        p.pd7_start();
        p.mh1_start();
        p.wf1l_start();
        p.wf1_start();
        p.bt_start();
        p.d61_start();
        p.rx62_start();
        p.lo62_start();
        p.cx62_start();
        // dip62j: the breaker's rule in force and its hot key's first read
        p.bk62_start();
        // dip62l: the TOOLMARK filter's line and its control key's first read (nothing without its flag)
        p.tm62 = ps62l::Tm62::new(p.cfg.toolmark);
        p.tm62_start();
        p.tm62_ctl = p.cfg.ledger_ctl.clone().map(|x| (x, None, Instant::now()));
        p.tm62_ctl_check(true);
        // dip63 part 3: PF1's first read of the control file (nothing without a PF1 key in it; a "live" there is HELD)
        p.pf1_start();
        // dip65: the rug guard's first read of the control file (nothing without a dip65 key in it; a "live" there is HELD)
        p.rg65_start();
        // dip89: BUNDLEBAIT's first read of the control file (nothing until a mode key reads log / live; a "live" there is HELD)
        p.bb89_start();
        p.gd67_start();
        p.cx68_start();
        p.mc68_start();
        p.mc3_start();
        p.x90_start();
        p.bn1_start();
        p.sr1_start();
        p.bh90_start();
        p.gate90_start();
        p.rec91_start();
        p.rec1_start();
        p.b93_start();
        p.sp1_start();
        // dip105 / dip107 GBX: its first read of the control file (nothing without a "gbx" key in it; a "live" or "probe" at this first read is HELD at log)
        p.gbx_start();
        p.fd94_start();
        p.fs98_start();
        p.sz1_start();
        // dip104: the guard program's check reads through this run's own read RPC (a test or a replay engine has no reader)
        p.sz1_reader_rpc();
        p.pp1_start();
        p.sl1_start();
        p.sl2_start();
        p.sw1_start();
        p.mk2_start();
        p.crew_start();
        p.cv_start();
        p.mk2p_start();
        p.sch69_start();
        // dip71 LEADCOPY: its first read of the control file (nothing without a "leadcopy" / lc_* key in it; a "live" there is HELD)
        p.lc71_start();
        // dip73 SELL PROFILE: its first read of the control file (nothing without a dip73 key in it; a "sell_profile" there is HELD)
        p.ps73_start();
        // dip73 part 4: the RA skip shadow's first read (nothing without its key)
        p.rss73_start();
        // dip75: "tbal_prune"'s first read (nothing without the key)
        p.pr75_start();
        // dip75: the size tiers' first read (nothing without their keys)
        p.tr75_start();
        // dip75: E5F's first read (nothing without its key)
        p.e5f_start();
        // dip78: MC2's first read (nothing without its key; a "probe" / "live" there is HELD)
        p.mc2_start();
        // dip81: LC1's first read of the control file (nothing without an lc1 key)
        p.lc1_start();
        // dip82: KESTREL's first read of the control file (nothing without a kestrel key)
        p.kes_start();
        // dip79: CROWDEXIT2's and the buy table's first read (nothing without their keys; a "crowdexit2": "live" there is HELD)
        p.cx2_start();
        p.alt79_start();
        // dip70 PAPER: its control keys' first read (nothing without "paper": "on"); the writer thread tees its records
        p.pp70_start(false);
        // dip55: the sell tip A/B / the sell landing stats (nothing without their flags)
        if p.cfg.sell55.on() { p.ss55 = Some(ps55_sell::Ss::new(&p.cfg.sell55)); p.ss55_start(); }
        // dip47: the hot keys' start values, the control file's first read, the filter state fv 0
        p.f47_start();
        // dip47 FUNDER-CLUSTER log (log only; None with the flag off)
        p.fu47 = PsLive::fu47_open(&p.cfg);
        // dip48 FOLLOWER-FLOW log (log only)
        if p.cfg.flow_log { p.fl48 = Some(psflow48::Flow48::new(&p.cfg.tag_wallets)); }
        // dip49 RIVAL GATE: the feed's fail tap and the dev-age workers (the funder log's RPC setting; never printed)
        if p.cfg.rival_gate.is_some() {
            let url = match p.cfg.devage_rpc.as_ref().or(p.cfg.funder_rpc.as_ref()).or(p.cfg.fam_rpc.as_ref()) { Some(u) => config::expand(u), None => PRIMARY_URL.get().cloned() };
            let src = if p.cfg.devage_rpc.is_some() { psrival49::FLAG_RPC } else if p.cfg.funder_rpc.is_some() { "--presend-live-funder-rpc" } else if p.cfg.fam_rpc.is_some() { "--presend-live-fam-rpc" } else { "rpc_url" };
            if url.is_none() { eprintln!("DIP49 RIVAL GATE: no RPC for the dev-age lookups ({src} empty / its variable missing): every dev age is UNKNOWN (only rivals <= R0 can block)"); }
            else { eprintln!("DIP49 RIVAL GATE: DEVAGE rpc host {} ({src}) | getSignaturesForAddress(creator, limit 1000) -> the create's payer when the creator is empty ({}) | retries after 1 / 3 / 8 s, one more at the T2 trigger",
                psrival49::url_host(url.as_deref().unwrap_or("")), if p.cfg.devage_payer { "on" } else { "off" }); }
            p.rg49 = psrival49::Rg49::start(url, p.cfg.funder_rps);
            eprintln!("DIP49 RIVAL GATE ({}): T2 tries withheld when rivals <= R0 or (rivals <= R2 and dev age < AGE_H h), {:?}, rivals in the last {} slots", if p.cfg.rival_live { "LIVE" } else { "log" }, p.cfg.rival_gate.unwrap(), p.cfg.rival_slots);
        }
        Ok(p)
    }

    fn rec(&mut self, mut v: serde_json::Value) {
        // dip90: a record of a state arm's window (BOUNCER / SEER) says its kind (one branch until one armed a live window)
        if self.x90.any { self.x90_rec(&mut v); }
        // dip48 (log only): an exit closes its fill's flow (its record first); a realized record gets the compact flow
        if self.fl48.is_some() { self.fl48_on_rec(&mut v); }
        // dip49: the realized record of a window gets its fill's rival-gate verdict
        if v["ev"] == "presend_live_realized" { if let Some(j) = self.rg49.as_ref().and_then(|r| v["w"].as_u64().and_then(|w| r.done.get(&w).cloned())) { v["rival_gate"] = j; } }
        // dip90 part 3 (only with the GATE TAP on: one branch otherwise): a T2 / RA arm or fill record gets the token's gate tries ("gate"; log only)
        if self.bh90.gate.on { self.gate90_rec(&mut v); }
        // dip91 (one branch with every rec key absent): a T2 / RA arm record gets the token's REC, a fill the filling try's verdict ("rec")
        if self.bh90.rec.on { self.rec91_rec(&mut v); }
        // dip100 SELLER (one branch with the arm off): an arm record gets its coin's newest scores ("sl1"; a try_lock, never a wait)
        if self.sl1.tap.is_some() { self.sl1_rec(&mut v); }
        // dip94 (one branch without its keys): a fill / exit of a window the SEND PLAN's part knows says how its filling try was sent ("sp1")
        if self.bh90.sp1.used { self.sp1_rec(&mut v); }
        // dip123 (one branch without its keys): a fill of SELLER 3 says the factor of its price limit
        if !self.sl3.lx.is_empty() { self.sl3_lx_rec(&mut v); }
        // dip107 (one branch without its keys): a fill through a GBX copy says so ("gbx": lane, fee, the run's counts)
        if self.bh90.gbx.used { self.gbx_rec(&mut v); }
        // dip98 (one branch without its keys): a T2 / RA fill / exit says its try's flags and size; the fill's trades are followed from here
        if self.bh90.fs98.used { self.fs98_rec(&mut v); }
        // dip104 (one branch without its keys): a landed try / a fill / a result of T2, RE-ARM or BOTH says the cell and size the on-chain table would have had
        if self.bh90.sz1.used { self.sz1_rec(&mut v); }
        // dip62i: the realized record of a PD7 window gets its fill's PD7 rival verdict (nothing with the gate off)
        if self.d62i.cfg.on && v["ev"] == "presend_live_realized" { if let Some(j) = v["w"].as_u64().and_then(|w| self.rv62_realized(w)) { v["pd7_rival"] = j; } }
        // dip62n: an HM1 position's realized result counts to HM1's own loss cap (nothing without its flag / for any other kind)
        if v["ev"] == "presend_live_realized" && v["kind"] == pshm1::KEY { if let Some(pnl) = v["pnl"].as_i64() { self.hm1_realized(pnl); } }
        // dip62q: and carries its window's read class / fallback / tier / sale-seen (nothing until a dip62q key was in the control file)
        if v["ev"] == "presend_live_realized" && v["kind"] == pshm1::KEY { if let Some(j) = v["w"].as_u64().and_then(|w| self.hm1_q_tag(w)) { v["hm1"] = j; } }
        // dip47: the filter state's version on the decision records (fill / realized: the window's ARM state in full)
        self.stamp47(&mut v);
        // dip36 skip2 (log-only): its history sees the skips and disarms (nothing without the flag)
        // dip55: never an MH1 window's (thousands of Mayhem windows must not move the T2 / re-arm filters' history)
        // dip57: nor a BT window's
        // dip90: nor a state arm's window's (BOUNCER / SEER)
        if let Some(f) = self.fp.as_ref() { if v["kind"] != "mh1" && v["kind"] != "bt1" && v["kind"] != "bt2" && v["kind"] != pshm1::KEY && v["kind"] != "bn1" && v["kind"] != "sr1" && v["kind"] != "rec1" && v["kind"] != "sl1" && v["kind"] != "sl2" && v["kind"] != "sw1" && v["kind"] != "sl3" && v["kind"] != "mk2" { f.on_rec(&v); } }
        // dip45 (log-only): our arms and fills get the fleet flags (nothing with it off)
        if let Some(f) = self.fleet.as_mut() { f.on_rec(&v); }
        // dip70 PAPER (the tests' PsLive only: no writer thread): its copy
        if self.pp70.mode_on && self.pp70.tee_in_rec { self.pp70_rec(&v); }
        let _ = self.out.send(Out::Rec(v));
    }
    fn line(&self, l: String) { let _ = self.out.send(Out::Line(l)); }

    /// the attempts the sender registered
    fn drain_atts(&mut self) {
        while let Ok(a) = self.arx.try_recv() {
            // dip94: the try's note was sent before the try (one branch without the SEND PLAN's keys)
            if self.bh90.sp1.used { self.sp1_drain(); }
            // dip98: the same for its flags and size
            if self.bh90.fs98.used { self.fs98_drain(); }
            // dip63: a lean window's setup tx (not a try: its own book; nothing while every arm is on base)
            if a.sp.as_ref().is_some_and(|s| s.setup) { self.setup_reg63(a); continue; }
            // dip46: a probe goes to its own book (none of the real tries' counts, quiet slots, accounting); a real try's A/B bypasses tag its window
            // dip78: an MC2 probe goes to MC2's own book (its own id space)
            if ps78_mc2::is_probe_id(a.w) { self.mc2_probe_reg(&a); continue; }
            // dip81: an LC1 catch try goes to LC1's own book (its own id space)
            if ps81_lc1::is_catch_id(a.w) { self.lc1_catch_reg(&a); continue; }
            if a.x46.probe.is_some() { self.p46_reg(a); continue; }
            if a.x46.ab != 0 { self.p46_ab_send(a.w, a.x46.ab); }
            if let Some(w) = self.wins.get_mut(&a.w) { w.sent += 1; w.last_deadline = w.last_deadline.max(a.deadline); }
            // dip111: the load SELLER2 counts on log (nothing without its key)
            self.sl2_other_try(a.w, a.slot);
            // dip47 (log only): the window's first try's group at its signing (nothing with the flag off)
            // dip57: a BT try (about 100,000 a day when live) takes none of the T2 / re-arm per-try logs below
            let bt_att = self.bt_w(a.w) || self.wf1l_w(a.w) || self.pf1_w(a.w);
            if self.cfg.grpsign && !bt_att { self.g47_att(&a); }
            let e = self.last_deadline.entry(a.mint).or_default(); *e = (*e).max(a.deadline);
            // (dip109: a SELLER try with "sl1_inflight": "free" is marked apart: it keeps no window waiting, only our account's close)
            if !self.sl1_mark(a.w, &a.mint, a.deadline) && !self.sl2_mark(a.w, &a.mint, a.deadline) && !self.sw1_mark(a.w, &a.mint, a.deadline) && !self.sl3_mark(a.w, &a.mint, a.deadline) && !self.mk2_mark(a.w, &a.mint, a.deadline) { let q = self.quiet.entry(a.mint).or_default(); *q = (*q).max(a.deadline); }
            // dip55: an MH1 try goes to MH1's own counts (the T2 per-path / per-client tables never see it)
            // dip57: a BT try to BT's own counts
            if self.mh1_w(a.w) { self.mh1_att(&a); } else if self.bt_w(a.w) { self.bt_att(&a); } else if self.wf1l_w(a.w) { self.wf1l_att(&a); } else if self.pf1_w(a.w) { self.pf1_att(&a); } else {
            // dip107: a GBX copy is not in the lanes' and clients' tables (a dropped bundle is its normal end: GBX's own counts); it goes
            // into GBX's own book, where it stays HOLD slots whatever the sweep below does with it
            if a.wst == ps105_gbx::WST { self.gbx_reg(&a); } else {
            cnt_add(&mut self.st.per_path, &a.path, 0);
            cnt_add(&mut self.st.per_client, &a.client, 0);
            }
            }
            // dip37: the fee A/B's count (nothing with it off)
            if let (Some(fs), Some(f)) = (self.fab.as_mut(), a.fa.as_ref()) { fs.cell(f).att += 1; }
            // dip26: the re-arm's own count (nothing without it)
            // dip90: a state arm's try goes to its arm's own count (never the re-arm's)
            if self.x90.any && self.x90_att(a.w) { self.b93_att(a.w, a.slot); } else if let Some(rm) = self.rm.as_mut() { if rm.is_win(a.w) { rm.st.sent += 1; } }
            // dip91 "rec_size_mult": a T2 / re-arm try with a bigger spend (one branch with every rec key absent)
            if self.bh90.rec.on { self.rec91_att(&a); }
            // dip98: a try enlarged by its flags likewise (one branch without its keys)
            if self.bh90.fs98.used { self.fs98_att(&a); }
            // dip104 (one branch without its keys): the names and the limit state its window's tries of this slot are signed with
            if self.bh90.sz1.used { self.sz1_att(&a); }
            // dip69: an SCH try's own count (nothing for any other window)
            self.sch69_att(&a);
            // dip71: an LC try's own count (nothing for any other window)
            self.lc71_att(&a);
            // dip36 (log-only): the attempt's send slot for FP-NOBOT's per-send score (nothing without the flag)
            if let Some(f) = self.fp.as_ref() { if !bt_att && self.x90_arm_of(a.w).is_none() { f.send(pslog36::FpMsg::Send { w: a.w, n: a.n, slot: a.slot }); } }
            // dip38 (log-only): the window slot's first attempt = its stage "send" (nothing without its flags)
            if self.l38_on() && !bt_att { self.l38_send(a.w, a.slot); }
            self.order.push_back((a.deadline, a.sig, Instant::now()));
            // dip43 A5 (--presend-live-cascade on): the try's holder set at its signing
            if self.cfg.c43.cascade && !bt_att { self.sign43(&a); }
            // dip68 CROWDEXIT: the try's set at its signing (nothing with it off)
            if !bt_att && self.cx68.on() { self.cx68_sign(&a); }
            // dip79 CROWDEXIT2: the try's WIDE set at its signing (nothing with it off)
            if !bt_att && self.cx2.on() { self.cx2_sign(&a); }
            // dip70 PAPER (the tests' PsLive only: there the test plays the sender and writes no presend_attempt): the try as its record
            if self.pp70.mode_on && self.pp70.tee_in_rec { self.pp70_att(&a); }
            self.atts.insert(a.sig, (a, false));
        }
    }

    /// the reactive bot must not buy `mint` now (a pre-send position on it / any while one is open with one position per server /
    /// attempts armed or in flight on it): the reason
    pub fn blocks_reactive(&self, mint: &Pk) -> Option<&'static str> {
        if ps130_cvlock::has(mint) { return Some("cv_has_the_coin"); }
        if self.pos.contains_key(mint) { return Some("presend_position"); }
        // dip55: an MH1 position is not in the one-position rule (without the interlock: any open position, dip54)
        if self.cfg.one_position && self.mh1_other_pos_open() { return Some("presend_position_open"); }
        if self.armed.contains_key(mint) || self.last_deadline.get(mint).is_some_and(|&d| d >= self.sh.slot.load(Ordering::Relaxed)) { return Some("presend_armed"); }
        None
    }

    /// dip62r: a hot live regular buy's extra wait on top of blocks_reactive (the T2 trigger's own rule): our token account of the mint
    /// still open after a pre-send sell (an attempt could still land) / the token's cool-down after a pre-send position
    pub fn reg_blocks_more(&self, mint: &Pk) -> Option<&'static str> {
        if self.atas.contains_key(mint) { return Some("presend_ata_open"); }
        if self.free_at.get(mint).is_some_and(|f| Instant::now() < *f) { return Some("presend_cooldown"); }
        None
    }

    /// the reactive bot's open positions now (one position per server: the attempts pause while it holds one)
    pub fn reactive_open(&self, n: usize) { self.sh.pause_reactive.store(n > 0, Ordering::Relaxed); }

    /// nothing left to do (positions closed, attempts resolved, records written)
    pub fn idle(&self) -> bool {
        // after a stop the sender must have left its loop (an attempt built at that moment is still registered and watched)
        (self.stopped.is_none() || self.sh.exited.load(Ordering::SeqCst)) && self.arx.is_empty() && self.pos.is_empty() && self.checks == 0
            && self.atts.values().all(|x| x.1) && self.lands.is_empty() && self.wins.values().all(|w| w.disarmed.is_some() && w.resolved >= w.sent) && self.gd67.idle() && self.pp1_idle() && self.mk2pl_idle() && self.cvl_idle()
    }

    /// the run may end: idle, or no pre-send position open and `grace` since the stop. dip15 fix: AMS run 17 (10-25) sent 3,429
    /// attempts, resolved 3,420 and never went idle, so the engine never exited; finish() resolves what is left as unseen
    pub fn can_end(&self, grace: Duration) -> bool {
        self.idle() || (self.pos.is_empty() && self.gd67.pos.is_empty() && self.pp1_open() == 0 && self.mk2pl_open() == 0 && self.cvl_open() == 0 && self.stopped_at.is_some_and(|t| t.elapsed() >= grace))
    }

    /// which idle() condition still holds the run (the forced end's log line)
    pub fn not_idle_why(&self) -> String {
        let mut v: Vec<String> = Vec::new();
        if !(self.stopped.is_none() || self.sh.exited.load(Ordering::SeqCst)) { v.push("sender thread still in its loop".into()); }
        if !self.arx.is_empty() { v.push("attempt registrations queued".into()); }
        if !self.pos.is_empty() { v.push(format!("{} position(s) open", self.pos.len())); }
        if !self.gd67.idle() { v.push(format!("GD: {} position(s) open, {} send(s) unresolved", self.gd67.pos.len(), self.gd67.pend.values().filter(|c| !c.done).count())); }
        if !self.pp1_idle() { v.push(self.pp1_why()); }
        if !self.mk2pl_idle() { v.push(self.mk2pl_why()); }
        if !self.cvl_idle() { v.push(self.cvl_why()); }
        if self.checks != 0 { v.push(format!("{} token-account check(s) pending", self.checks)); }
        let un = self.atts.values().filter(|x| !x.1).count();
        if un > 0 { v.push(format!("{un} attempt(s) unresolved")); }
        if !self.lands.is_empty() { v.push(format!("{} landing record(s) pending", self.lands.len())); }
        let ws: Vec<String> = self.wins.values().filter(|w| !(w.disarmed.is_some() && w.resolved >= w.sent))
            .map(|w| format!("w{} sent {} resolved {}{}", w.id, w.sent, w.resolved, if w.disarmed.is_none() { " armed" } else { "" })).collect();
        if !ws.is_empty() { v.push(format!("window(s) not settled: {}", ws.join(", "))); }
        if v.is_empty() { "nothing".into() } else { v.join("; ") }
    }

    /// every executed or unexecuted arrival, before its pump events: our failed attempts (no pump event, so no ExecInfo)
    pub fn on_arrival(&mut self, a: &arbx::feeds::Arrival, slot_now: u64) {
        // dip91 (one branch with every rec key absent): the listed rivals' tries the feed handed over before this executed tx, into the record book
        if self.bh90.rec.tap && a.executed.is_some() { self.rec91_drain(); }
        // dip67 GRAD-DUMP: its own feed's transactions first (a try_recv; nothing with GD off)
        if self.gd67.rx.is_some() { self.gd67_drain(slot_now); }
        // dip45 (log-only): the slot clock and the fleet-shape test, every feed (nothing with it off)
        if let Some(h) = self.fleet.as_mut().and_then(|f| f.arrival(a)) { if self.cfg.rearm_fleet.is_some() { self.rf47_hit(h.0, h.1, h.2); } }
        // dip53 MH1 (log only): the agent's tx first seen before execution (nothing without the flag)
        if self.mh1.is_some() { self.mh1_arrival(a); }
        self.sh.slot.store(slot_now, Ordering::Relaxed);
        // dip82 KESTREL (one branch while "kestrel" is off): a create's first shred, its bundle window, the waiting picks
        if self.kes.on { self.kes_arrival(a); }
        // dip78 MC2 (one branch while "mc2" is off): its slot clock, the executed slot (S freshness); a source's OK try (before E5F: the
        // tap's index of a try E5F also follows is read, not taken, by MC2)
        if self.mc2.on && a.executed.is_some() { self.mc2_arrival(a); }
        // dip75 E5F (log only; one branch while "e5f" is off): the arm's slot clock; a source signer's executed OK tx = a try
        if self.e5f.on && a.executed == Some(true) { self.e5f_arrival(a); }
        // dip57 BT: our slot clock's changes; the executed feed entering a new slot (nothing without the flags)
        if self.bt.is_some() { self.bt_arrival(a, slot_now); }
        self.last_t = self.last_t.max(a.t_rx);
        // dip63 part 3: a FAILED create tx's creates count in PF1's live counts (nothing without a PF1 key / a control file)
        if a.executed == Some(false) { if let Some(x) = a.exec.as_ref().filter(|x| !x.creates.is_empty()) { self.pf1_failed_create(a, x); } }
        // dip63: a lean window's setup executed OK (no pump event: only here; nothing while no setup is in flight)
        if a.executed == Some(true) && !self.sp63.setups.is_empty() && a.tx.keys.first() == Some(&self.user) {
            self.drain_atts();
            self.setup_seen63(&a.tx.sig, a.slot, a.exec.as_ref().map_or(0, |x| x.index), a.t_rx);
        }
        // dip107: while a GBX probe is watched, any transaction of our wallet in a block is looked at (one branch otherwise)
        if self.bh90.gbx.probe.on && a.executed.is_some() && a.tx.keys.first() == Some(&self.user) { self.gbx_probe_seen(a); }
        if a.executed != Some(false) || a.tx.keys.first() != Some(&self.user) { return; }
        self.drain_atts();
        // dip62: a WF1 lane probe try's landing (its own book; nothing without the probe flags)
        if self.wf1l.as_ref().is_some_and(|l| l.probe.is_some()) && self.wf1l_probe_arrival(a) { return; }
        // dip78: an MC2 probe's landing (its own book; nothing with no MC2 probe try registered)
        if !self.mc2.patts.is_empty() && self.mc2_probe_arrival(a) { return; }
        // dip81: an LC1 catch try's landing (its own book; nothing with no catch try registered)
        if !self.lc1.catts.is_empty() && self.lc1_catch_arrival(a) { return; }
        // dip46: a probe's landing (its own book; nothing of the real tries' fees / budget / counts)
        if !self.p46.atts.is_empty() && self.p46_arrival(a) { return; }
        // dip107 (review 1): a GBX copy that the sweep closed as dropped and that lands FAILED later (it can, for as long as its blockhash
        // lives) is still a landing: GBX's own book knows it for HOLD slots (one map lookup, and only while a copy is in that book)
        let late = !self.bh90.gbx.copies.is_empty() && self.gbx_unlanded(&a.tx.sig);
        // (a copy of the engine before a restart, known from the caps file: no try of this engine, but its failed landing is the alarm
        // all the same, and its fee goes into the run's books)
        if late && !self.atts.contains_key(&a.tx.sig) {
            let fee = arbx::feeds::own_fail_take(&a.tx.sig).map(|f| f.fee).or_else(|| a.exec.as_ref().map(|x| x.fee)).unwrap_or(5_000);
            self.st.fees += fee;
            self.gbx_failed_sig(a.tx.sig, None, fee, "failed", a.slot);
            self.fee_add(a.t_rx, fee);
            return;
        }
        let Some((att, done)) = self.atts.get_mut(&a.tx.sig) else { return };
        if *done && !late { return; }
        // dip63: a failed setup (its own book)
        if att.sp.as_ref().is_some_and(|s| s.setup) { let of = arbx::feeds::own_fail_take(&a.tx.sig); self.setup_failed63(&a.tx.sig, of, a.slot, a.t_rx); return; }
        *done = true;
        let att = att.clone();
        let of = arbx::feeds::own_fail_take(&a.tx.sig);
        // dip37: an attempt signed with arm B's values is charged on them (off: the run's own, dip36's)
        // dip43 B2: a tiered try (the fee A/B off) on its signed price (nothing noted with the tier off)
        let ff = att.fa.as_ref().map_or_else(|| ps43_b::tier_fail_fee(&att.sig).unwrap_or_else(|| self.cfg.fail_fee()), |f| f.fail_fee());
        // dip55: a failed MH1 try: its own fee values, its own counts and its own fee budget (never the run's fees / 24 h budget)
        let mh = self.mh1_w(att.w);
        // dip57: a failed BT try the same way (its kind's own fee budget)
        let bt = !mh && self.bt_w(att.w);
        // dip62: a failed WF1 try the same way (its own fee budget); its result is the guard's error class
        let wf = !mh && !bt && self.wf1l_w(att.w);
        let ff = if mh { self.mh1_fail_fee() } else if bt { self.bt_fail_fee() } else if wf { self.wf1l_fail_fee() } else { ff };
        // dip63 part 3: a failed PF1 try: its own fee budgets (never the run's 24 h budget)
        let pf = !mh && !bt && !wf && self.pf1_w(att.w);
        let (idx, fee, err) = match &of { Some(f) => (Some(f.index), f.fee, f.err.clone()), None => (None, ff, "?".to_string()) };
        // dip81: a failed LC1 live try (a v1 try with the WF1 guard first): its result is the guard's error class too
        let l1 = pf && self.pf1_l1(att.w);
        // dip82: a failed KESTREL try (a revert): its own revert-fee budget
        let ks = pf && self.pf1_ks(att.w);
        let res = if of.is_some() { if wf || l1 { arbx::wf1_live::classify(&err, &att.roles).to_string() } else { pl::classify(&err, &att.roles) } } else { "failed_unknown".to_string() };
        // dip63: a lean try's result by its own instruction indices (every other try: unchanged)
        let res = if of.is_some() { Self::res63(&att, &err, res) } else { res };
        // dip107 THE ALARM: a GBX copy seen FAILED in a block landed outside its bundle and paid its dear fee: GBX stops for the run (the fee
        // itself is booked below as any failed try's)
        if att.wst == ps105_gbx::WST { self.gbx_failed(&att, fee, &res, a.slot); }
        if wf {
            self.resolve(&att, &res);
            self.lands.push(Land { att, res, err, fee, slot: a.slot, idx, t_rx: a.t_rx, at: Instant::now() });
            self.wf1l_failed(fee);
            return;
        }
        if pf {
            self.resolve(&att, &res);
            self.pf1_landed(att.w, a.slot, idx, false); // dip68 PF2: the window's landing (pf1_window_end "land")
            let m1 = self.mc68_w(att.w);
            let m3 = self.pf1_m3(att.w);
            let m2 = self.pf1_m2(att.w);
            // dip81: LC1's own fee budget and its lc1_try record
            if l1 { self.lc1_failed(&att, &res, &err, fee, a.slot, idx); }
            if ks { self.kes_failed(&att, &res, &err, fee, a.slot, idx); }
            self.lands.push(Land { att, res, err, fee, slot: a.slot, idx, t_rx: a.t_rx, at: Instant::now() });
            if l1 || ks {} else if m2 { self.mc2_fee(fee, a.t_rx); } else if m1 { self.mc68_fee(fee); } else if m3 { self.mc3_fee(fee); } else { self.pf1_fee(fee, a.t_rx); }
            return;
        }
        if mh {
            self.resolve(&att, &res);
            self.lands.push(Land { att, res, err, fee, slot: a.slot, idx, t_rx: a.t_rx, at: Instant::now() });
            self.mh1_failed(fee);
            return;
        }
        if bt {
            self.resolve(&att, &res);
            let w = att.w;
            self.lands.push(Land { att, res, err, fee, slot: a.slot, idx, t_rx: a.t_rx, at: Instant::now() });
            self.bt_failed(w, fee);
            return;
        }
        // dip43 A5 (cascade on): a later try failing ata_exists gets its own set's verdict at its position
        self.land_note43(&a.tx.sig, &att.mint, &res);
        // dip68 CROWDEXIT: a later try failing ata_exists (live: a try the guard aborted) gets its own set's verdict at its position
        if self.cx68.on() { self.cx68_land_note(&a.tx.sig, &att.mint, &res, &err); }
        // dip79 CROWDEXIT2: the same landings get the wide set's verdict (nothing with it off)
        if self.cx2.on() { self.cx2_land_note(&a.tx.sig, &att.mint, &res, &err); }
        // dip43 C2: a snipe-guard try's failure at the guard, decoded ("deadline" stays; any other kind "guard_abort"; nothing with it off)
        let (res, _) = ps43_guard::reclassify_sg(self.cfg.g43.as_ref(), att.w, ps43_guard::sg_l_has(&att.sig), res, &err);
        // dip52b: a PRE-DL7 try that failed at its holder check (nothing for any other try)
        let res = if self.pd7_w(att.w) { ps52_predl7::holder_result(&err, &att.roles).map_or(res, |r| r.to_string()) } else { res };
        self.st.fees += fee;
        // dip62n: a failed HM1 try's fee ALSO counts to HM1's own fee budget (nothing for any other window; the run's accounting below is unchanged)
        self.hm1_failed(att.w, fee);
        // dip69: a failed SCH try's fee ALSO counts to SCH's own per-day fee budget (the run's accounting below is unchanged)
        self.sch69_failed(att.w, fee, a.t_rx);
        // dip71: a failed LC try's fee ALSO counts to LC's own per-day fee budget (the run's accounting below is unchanged)
        self.lc71_failed(att.w, fee, a.t_rx);
        // dip37: the fee A/B's share (nothing with it off)
        if let (Some(fs), Some(f)) = (self.fab.as_mut(), att.fa.as_ref()) { let c = fs.cell(f); c.fail += 1; c.fail_fee += fee; }
        // dip26: the re-arm's share of the failed-attempt fees (the 24 h budget below is shared)
        // dip90: a state arm's failed try: its arm's own count and budget (never the re-arm's)
        // dip113: an extra try's fee apart from the usual ones' (nothing without its keys)
        self.more_failed(att.w, &att.sig, fee);
        if self.x90.any && self.x90_failed(att.w, fee) { self.b93_failed(att.w, att.slot, fee, (a.slot, idx.map(|i| i as u64))); } else if let Some(rm) = self.rm.as_mut() { if rm.is_win(att.w) { rm.st.fees += fee; } }
        // dip91 (one branch with every rec key absent): the fee under the try's record verdict (a released try's: the release's budget too)
        if self.bh90.rec.on { self.rec91_failed(att.w, att.n, fee); }
        // dip94 (one branch without its keys): the fee under the try's group and price step; a planned try's extra into "sp1_fee_cap"
        if self.bh90.sp1.used { self.sp1_failed(att.w, att.n, fee); }
        // dip98 (one branch without its keys): the fee under the try's flags
        if self.bh90.fs98.used { self.fs98_failed(att.w, att.n, fee); }
        // dip104 (one branch without its keys): what the size instruction would have read where this try landed
        if self.bh90.sz1.used { self.sz1_failed(att.w, att.n); }
        self.resolve(&att, &res);
        self.lands.push(Land { att, res, err, fee, slot: a.slot, idx, t_rx: a.t_rx, at: Instant::now() });
        // dip24: the rolling 24 h budget (pauses the sender, never stops the stream)
        self.fee_add(a.t_rx, fee);
    }

    /// dip24: a failed attempt's fee into the ROLLING 24 h budget; at the budget the sender pauses (loudly) until the sum rolls back
    /// under it; the stream is never stopped by it
    fn fee_add(&mut self, t: u64, fee: u64) {
        let s = t / 1_000_000_000;
        match self.fee_q.back_mut() { Some(b) if b.0 == s => b.1 += fee, _ => self.fee_q.push_back((s, fee)) }
        self.fee_24h += fee;
        self.last_t = self.last_t.max(t);
        self.fee_roll();
        if !self.fee_paused && self.fee_24h >= self.cfg.fee_budget {
            self.fee_paused = true;
            self.fee_pauses += 1;
            self.sh.pause_fee.store(true, Ordering::SeqCst);
            self.line(format!("  PRESEND LIVE PAUSED (fee budget): failed-attempt fees of the last 24 h {:.6} SOL >= {:.6} SOL: NO NEW ATTEMPTS until they roll back under \
                (pause #{}; the run goes on)", self.fee_24h as f64 / 1e9, self.cfg.fee_budget as f64 / 1e9, self.fee_pauses));
            self.rec(serde_json::json!({"ev": "presend_live_fee_pause", "t": t, "fees_24h": self.fee_24h, "budget": self.cfg.fee_budget, "fees_total": self.st.fees, "n": self.fee_pauses}));
            if !self.cfg.dry && self.q.is_none() {
                tg::raise(arbx::alerts::Level::Warning, "dip_presend_fee_pause", "pause", "⏸️", "PRESEND LIVE paused: 24 h fee budget", arbx::alerts::format::Body::new()
                    .kv("fees 24 h", format!("{:.4} SOL", self.fee_24h as f64 / 1e9)).kv("budget", format!("{:.4} SOL", self.cfg.fee_budget as f64 / 1e9)), false);
            }
        }
    }

    /// dip24: the fees older than 24 h (feed clock) leave the rolling sum; a paused sender resumes under the budget
    fn fee_roll(&mut self) {
        let lo = (self.last_t / 1_000_000_000).saturating_sub(24 * 3600);
        while self.fee_q.front().is_some_and(|x| x.0 < lo) { let (_, f) = self.fee_q.pop_front().unwrap(); self.fee_24h = self.fee_24h.saturating_sub(f); }
        if self.fee_paused && self.fee_24h < self.cfg.fee_budget {
            self.fee_paused = false;
            self.sh.pause_fee.store(false, Ordering::SeqCst);
            self.line(format!("  PRESEND LIVE RESUMED (fee budget): failed-attempt fees of the last 24 h {:.6} SOL < {:.6} SOL", self.fee_24h as f64 / 1e9, self.cfg.fee_budget as f64 / 1e9));
            self.rec(serde_json::json!({"ev": "presend_live_fee_resume", "t": self.last_t, "fees_24h": self.fee_24h, "budget": self.cfg.fee_budget}));
        }
    }

    /// dip24 (tests): the sender is paused by the fee budget
    #[cfg(test)]
    pub fn fee_paused(&self) -> bool { self.fee_paused && self.sh.pause_fee.load(Ordering::SeqCst) }

    fn resolve(&mut self, att: &Att, res: &str) {
        // dip107: a GBX copy: its window's count (the window can close) and GBX's own counts; never an unseen try of its window, lane or client
        if att.wst == ps105_gbx::WST { return self.gbx_resolved(att, res); }
        if let Some(w) = self.wins.get_mut(&att.w) { w.resolved += 1; if res == "unseen" { w.unseen += 1; } }
        // dip55: an MH1 try's result goes to MH1's own counts
        if self.mh1_w(att.w) { return self.mh1_resolved(att, res); }
        if self.bt_w(att.w) { return self.bt_resolved(att, res); }
        if self.wf1l_w(att.w) { return self.wf1l_resolved(att, res); }
        if self.pf1_w(att.w) { return self.pf1_resolved(att, res); }
        let i = match res { "ok" => 1, "6042" => 2, "deadline" => 3, "ata_exists" => 4, "unseen" => 6, _ => 5 };
        cnt_add(&mut self.st.per_path, &att.path, i);
        cnt_add(&mut self.st.per_client, &att.client, i);
        *self.st.landed.entry(res.to_string()).or_default() += 1;
        // dip37 (nothing with the fee A/B off)
        if res == "unseen" { if let (Some(fs), Some(f)) = (self.fab.as_mut(), att.fa.as_ref()) { fs.cell(f).unseen += 1; } }
    }

    /// stop the stream for good (caps / run end): every window disarmed, no new ones
    pub fn stop(&mut self, why: &'static str) {
        if self.stopped.is_some() { return; }
        self.stopped = Some(why);
        self.stopped_at = Some(Instant::now());
        self.sh.stop.store(true, Ordering::SeqCst);
        let ids: Vec<u64> = self.wins.iter().filter(|(_, w)| w.disarmed.is_none()).map(|(k, _)| *k).collect();
        for id in ids { self.disarm(id, "stopped"); }
        // dip26: the re-arm's candidates and waiting windows end (nothing without it)
        self.rearm_stop_all();
        // dip90: BOUNCER's would-windows end (its live ones were disarmed above; nothing with it off)
        self.bn1_end_all("stopped");
        self.sr1_end_all("stopped");
        self.rec1_end_all("stopped");
        // dip78: MC2's probe windows end (nothing without one)
        if !self.mc2.pby.is_empty() { self.mc2_end_probes("stopped"); }
        // dip81: LC1's catch windows end (nothing without one; its live windows were disarmed above)
        if !self.lc1.cw.is_empty() { self.lc1_end_windows("stopped"); }
        self.line(format!("  PRESEND LIVE STOPPED ({why}): no new attempts; open positions finish their exit | fills {} / {} | failed-attempt fees {:.6} / {:.6} SOL", self.st.fills, self.cfg.max_fills,
            self.st.fees as f64 / 1e9, self.cfg.fee_budget as f64 / 1e9));
        self.rec(serde_json::json!({"ev": "presend_live_stop", "why": why, "t": arbx::feeds::clock::now_ns(), "fills": self.st.fills, "fees": self.st.fees}));
        if !self.cfg.dry && why != "run_end" {
            tg::raise(arbx::alerts::Level::Info, "dip_presend_live", "stop", "🧪", &format!("PRESEND LIVE stopped: {why}"), arbx::alerts::format::Body::new()
                .kv("fills", self.st.fills.to_string()).kv("failed-attempt fees", format!("{:.4} SOL", self.st.fees as f64 / 1e9)), false);
        }
    }

    fn disarm(&mut self, id: u64, why: &'static str) {
        // dip57: a BT window's tries carry their own armed slot as the deadline: none can land after its last armed slot
        let bt_hi = self.bt_hi(id).or_else(|| self.wf1l_hi(id)).or_else(|| self.lc1_hi(id)).or_else(|| self.kes_hi(id)).or_else(|| self.sl1_hi(id)).or_else(|| self.sl2_hi(id)).or_else(|| self.sw1_hi(id)).or_else(|| self.sl3_hi(id)).or_else(|| self.mk2_hi(id));
        let late = self.sl1_dl(id).max(self.sl2_dl(id)).max(self.sw1_dl(id)).max(self.sl3_dl(id));
        let Some(w) = self.wins.get_mut(&id) else { return };
        if w.disarmed.is_some() { return; }
        w.disarmed = Some(why);
        // dip19: an attempt the sender took before this disarm can still be registered after it; its deadline is at most the
        // sender's slot now + the deadline slots (the sender reads its slot before it takes the windows)
        // (dip108: + the slot a SELLER try is good for beyond its own: 0 for every other window)
        w.quiet = self.sh.cur_slot() + self.cfg.deadline_slots + late;
        if let Some(h) = bt_hi { w.quiet = w.quiet.min(h.max(w.last_deadline)); }
        // (dip102: not a SELLER window's with "sl1_inflight": "free"; dip109: that one's mark goes apart, for our account's close)
        let (m, q) = (w.mint, w.quiet);
        if !self.sl1_mark(id, &m, q) && !self.sl2_mark(id, &m, q) && !self.sw1_mark(id, &m, q) && !self.sl3_mark(id, &m, q) && !self.mk2_mark(id, &m, q) { let x = self.quiet.entry(m).or_default(); *x = (*x).max(q); }
        let Some(w) = self.wins.get_mut(&id) else { return };
        if self.armed.get(&w.mint) == Some(&id) { self.armed.remove(&w.mint); }
        { let mut g = self.sh.wins.lock().unwrap(); g.retain(|x| x.id != id); }
        if self.bh90.rec.on { self.rec91_end(id); }
        if self.bh90.fs98.used { self.fs98_end(id); }
        // dip26: a re-arm window's end goes to the re-arm's own counters and its record says so (T2 windows: dip25's)
        let re = self.rm.as_mut().and_then(|rm| rm.end(id, why));
        // dip52: a PRE-DL7 window's end goes to its own counters too (None without the flag / for every other window)
        let pd = self.pd7.as_mut().and_then(|d| d.end(id, why));
        // dip58: the gate's summary of a live PD7 window (None with the flag off)
        let pd = pd.map(|mut j| { if let Some(g) = self.g58_end(id) { j["pd7_grp"] = g; } j });
        // dip55: a live MH1 window's end goes to MH1's own counters (None without the interlock / for every other window)
        let mh = self.mh1_end(id, why);
        // dip57: a live BT window's end goes to its kind's own counters
        let bt = self.bt_end(id, why);
        // dip62: a live WF1 window's end goes to WF1's own counters
        let wf = self.wf1l_end(id, why);
        // dip63 part 3: a live PF1 window's end (its pf1_window_end record)
        let pf = self.pf1_end(id, why);
        // dip69: a live SCH window's end (its would-window learns it)
        let sc = self.sch69_end(id, why);
        // dip71: a live LC window's end (its would-window learns it; its guard set leaves the sender)
        let lc = self.lc71_end(id, why);
        // dip90: a state arm's live window's end (BOUNCER / SEER: its own counters; None for every other window)
        let xe = if self.x90.any { self.x90_end(id, why) } else { None };
        let Some(w) = self.wins.get(&id) else { return };
        let is_re = re.is_some() || pd.is_some() || mh.is_some() || bt.is_some() || wf.is_some() || pf.is_some() || sc.is_some() || lc.is_some() || xe.is_some();
        if !is_re { *self.st.disarms.entry(why).or_default() += 1; }
        let mut r = serde_json::json!({"ev": "presend_live_disarm", "w": id, "mint": b58(&w.mint), "why": why, "t": arbx::feeds::clock::now_ns(), "trig_slot": w.trig_slot, "en_slot": w.en_slot,
            "slot": self.sh.slot.load(Ordering::Relaxed), "armed_ms": w.armed_at.elapsed().as_secs_f64() * 1e3, "attempts": w.sent, "filled": w.filled});
        if let Some(x) = re { r["kind"] = "rearm".into(); r["rearm"] = x; }
        if let Some(x) = pd { r["kind"] = self.pd7_kind(id).into(); r["predl7"] = x; }
        if let Some(x) = mh { r["kind"] = "mh1".into(); r["mh1"] = x; }
        if let Some((k, x)) = bt { r["kind"] = k.into(); r["bt"] = x; }
        if let Some(x) = wf { r["kind"] = "wf1".into(); r["wf1"] = x; }
        if let Some(x) = pf { let k = self.pf1_kname(id); r["kind"] = k.into(); r[k] = x; }
        if let Some(x) = sc { r["kind"] = "sch".into(); r["sch"] = x; }
        if let Some(x) = lc { r["kind"] = "lc".into(); r["lc"] = x; }
        if let Some((a, _, x)) = &xe { r["kind"] = ps90_x::KINDS[*a].into(); r[ps90_x::KINDS[*a]] = x.clone(); if why == "expired" { r["why"] = "lapsed".into(); } }
        // dip41: a wide window's end
        if let Some((k, v)) = self.wd.as_ref().and_then(|d| d.wins.get(&id)) { r["kind"] = k.key().into(); r[k.field()] = v.json(*k); }
        // dip29: a window that ran under the deeper limit and never filled: what the normal limit would have done (approx: the deepest
        // drop from the highest price since the arm)
        if self.cfg.deep_drop > 0.0 && !w.filled {
            if let Some((m6, _, md)) = w.dl.filter(|d| d.0 >= DEEP_OB6) {
                let would = md >= self.cfg.drop;
                r["deep"] = serde_json::json!({"ob6_max": m6, "max_drop": md, "would_fill_088": would});
                let line = format!("  PRESEND LIVE DEEP-LIMIT NO-FILL w{id} {} | other holder up to {:.1}% | deepest dip {:.1}% -> {}{}", b58(&w.mint), m6, md * 100.0,
                    if would { "BLOCKED (0.88x would have filled)" } else { "no dip deep enough for 0.88x either" }, if is_re { " [rearm]" } else { "" });
                let _ = self.out.send(Out::Line(line));
            }
        }
        // dip20 QUIET (only with it): the stop's verdict, the "other" trades counted (at the stop's decision, or so far when the window
        // ended before it), the arm's signals. dip26: not on a re-arm window's (its own QUIET count is in "rearm")
        if let (Some(qs), false) = (self.qt.as_ref(), is_re) {
            let others = w.q_others.or_else(|| w.qkey.and_then(|k| qs.watch.get(&w.mint).and_then(|v| v.iter().find(|x| x.id == k)).map(|x| x.others)));
            let mut j = w.qj.clone().unwrap_or_else(|| serde_json::json!({}));
            j["others"] = others.into();
            j["decided"] = w.q_others.is_some().into();
            r["quiet"] = j;
            r["quiet_stop"] = (why == "quiet").into();
        }
        // dip43 A8 (--presend-live-acct on): the window's tries not sent, by reason
        self.acct_disarm43(&mut r, id);
        self.rec(r);
        // dip90: the arm's would-window ends with its live window
        if let Some((a, mint, _)) = xe { if a == ps90_x::BN1 { self.bn1_live_ended(&mint, id, why); } else if a == ps90_x::REC1 { self.rec1_live_ended(&mint, id, why); } else if a == ps90_x::SL1 { self.sl1_live_ended(&mint, id, why); } else if a == ps90_x::SL2 { self.sl2_live_ended(&mint, id); } else if a == ps90_x::SW1 { self.sw1_live_ended(&mint, id); } else if a == ps90_x::SL3 { self.sl3_live_ended(id); } else if a == ps90_x::MK2 { self.mk2_live_ended(id); } else { self.sr1_live_ended(&mint, id, why); } }
    }

    /// an executed tx with pump events (after the reactive bot's decisions and sends of it): creates, triggers, the windows'
    /// prices, our fills, the positions' exits
    #[allow(clippy::too_many_arguments)]
    pub fn on_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, slot_now: u64, launch_of: impl Fn(&Pk) -> Option<Launch>,
                   reactive_open: &dyn Fn(&Pk) -> bool, first: Option<&FxHashMap<u64, (u64, u16)>>) {
        let t0 = Instant::now();
        // dip122: "does another book of this wallet hold the coin?" is answered with CV's coins too (one load while CV has none)
        let with_cv = |m: &Pk| reactive_open(m) || ps130_cvlock::has(m); let reactive_open: &dyn Fn(&Pk) -> bool = &with_cv;
        // dip63: the executed feed's slot (an RPC-landed setup flips once the feed passed its slot; nothing while none waits)
        if a.slot > self.sp63.exec_slot { self.exec_slot63(a.slot); }
        // dip107: the same for GBX's book of copies, guarded (one branch while the book is empty)
        if !self.bh90.gbx.copies.is_empty() { self.gbx_feed(a.slot, slot_now); }
        // dip45 (log-only): the watched tokens' trades to the fleet shadow, before anything decides on this tx (nothing with it off)
        if let Some(f) = self.fleet.as_mut() { f.exec(a, x); }
        self.sh.slot.store(slot_now, Ordering::Relaxed);
        // dip78 MC2: the windows waiting for their probe / live part get it now, before anything arms on this tx (nothing while none waits)
        if !self.mc2.arm_q.is_empty() { self.mc2_arm_pend(&launch_of, reactive_open); }
        // dip37 HYBRID-2: the dumps dipmode recorded (this tx's and earlier) into the counter, before any trigger of this tx (nothing without it)
        if let Some(h) = self.h2.as_mut() { h.drain(); h.prune(&self.det, slot_now); }
        // dip26 RE-ARM: the executed feed's slot clock first (a new slot: the re-arm windows' stops, the candidates' holders checks), as
        // the observatory's (nothing without it)
        if self.rm.is_some() { self.rearm_slot(a.slot, a.t_rx, &launch_of, reactive_open); }
        // dip91 (one branch with every rec key absent): this tx's creates (known tokens); a new slot: the windows the RECORD release holds
        if self.bh90.rec.tap { self.rec91_exec(x, &launch_of, reactive_open); }
        // dip94 (one branch without the SEND PLAN's keys): this tx's place, for the places its slot has
        if self.bh90.sp1.used { self.sp1_seen(a.slot, x.index as u32); }
        // dip98 (one branch without its keys): the same for its followed fills; those that are over get their records
        if self.bh90.fs98.used { self.fs98_seen(a.slot, x.index as u32); }
        // dip69 SCH: its clock (the candidates due are judged at the end of their slot a - 1; nothing with it off)
        if self.sch69.on() { self.sch69_slot(a.slot, a.t_rx, &launch_of, reactive_open); }
        // dip71 LEADCOPY: its clock (the would-windows' last slots, the finished windows' paper; nothing with it off)
        if self.lc71.on() { self.lc71_slot(a.slot, a.t_rx); }
        // dip70 PAPER: a copy of this tx's trades to its thread (nothing with paper off)
        if self.pp70.mode_on { self.pp70_exec(a, x); }
        for c in &x.creates { self.det.create(c.mint, a.slot, c.creator, c.user, x.mayhem); }
        // dip81 LC1 (one branch while "lc1" is off): the executed slot clock, the arm decision of each create
        if self.lc1.on { self.lc1_exec(a, x, &launch_of, reactive_open); }
        // dip82 KESTREL (one branch while "kestrel" is off): the history to its thread, the exec-only creates, the picks' tapes
        if self.kes.on { self.kes_exec(a, x, &launch_of); }
        // dip62l TOOLMARK: this tx's creates and trades into the marks, before anything arms on it (nothing with the filter off)
        self.tm62_exec(a, x);
        // dip65 RULE A: this tx's creates and trades into its state, before anything arms on it (nothing with rule A off)
        self.rg65_exec(a, x);
        // dip89 BUNDLEBAIT: this tx's creates and create-slot trades into its state, before anything arms on it (nothing with both rules off)
        self.bb89_exec(a, x);
        // dip67 GRAD-DUMP: this tx's curve trades into the fleet bags; GD's feed drained (nothing with GD off)
        self.gd67_exec(a, x);
        // dip49 RIVAL GATE: a followed token's creator age, looked up once (nothing with the gate off)
        if self.rg49.is_some() && !x.mayhem {
            // dip49c: the create tx's fee payer (the creator's fallback when the creator never signed)
            let payer = a.tx.keys.first().copied().unwrap_or_default();
            let fb = self.cfg.devage_payer;
            for c in &x.creates { if let Some(r) = self.rg49.as_mut() { r.create_p(c.mint, c.creator, if payer == [0u8; 32] { c.user } else { payer }, a.tx.sig, a.t_rx as f64 / 1e9, fb); } }
        }
        // dip42 Q1 (log-only): the creates to its thread (nothing with it off)
        if let Some(q) = self.q1.as_mut() { for c in &x.creates { q.create(c.mint, a.slot, x.mayhem); } }
        // dip38: the launchers (the create tx's fee payer; nothing with the blocklist's launcher match and the logs off)
        if !x.creates.is_empty() && self.l38_launch_on() { self.l38_creates(&x.creates, a.tx.keys.first().copied(), a.slot); }
        // dip36 (log-only): FP-NOBOT's chain store takes the creates, then the trades, before any trigger decision (nothing without the flag)
        if let Some(f) = self.fp.as_ref() {
            for c in &x.creates { f.send(pslog36::FpMsg::Create(c.mint, a.slot)); }
            for (j, e) in x.trades.iter().enumerate() {
                f.send(pslog36::FpMsg::Trade(e.mint, arbx::fpnb::Row { s: a.slot, i: x.index as u32, j: j as i32, buy: e.buy, user: e.user, sol: e.sol, tok: e.tok, vsol: e.vsol }));
            }
        }
        let mut evs: Vec<pl::Det> = Vec::new();
        // dip32 (f3 log): did this tx run program 41Pr4XqE (a static key; program ids never come from lookup tables)
        if self.cfg.f3_log { self.cur_r41 = a.tx.ixs.iter().any(|ix| a.tx.keys.get(ix.program as usize) == Some(&P41)); }
        for (j, e) in x.trades.iter().enumerate() {
            let t = pl::Trade { mint: e.mint, s: a.slot, i: x.index as u32, j: j as i32, sig: a.tx.sig, user: e.user, buy: e.buy, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok,
                fbps: e.fbps, cbps: e.cbps, t_rx: a.t_rx };
            // dip98 (one branch without its keys): the last slots' trades, the followed fills' ones
            if self.bh90.fs98.used { self.fs98_trade(&t); }
            // dip104 (one branch without its keys): the curve after each trade of a coin we have a try on
            if self.bh90.sz1.used { self.sz1_trade(&t); }
            // dip63 part 3: PF1's paper tapes and the creator's first sell (one branch while PF1 follows no token)
            self.pf1_trade(a.slot, x.index as u32, e);
            // dip75 E5F (log only; one branch while "e5f" is off): the mint's newest curve state; a shadow window's tape and verdicts
            if self.e5f.on { self.e5f_trade(&t); }
            // dip78 MC2 (one branch while "mc2" is off): the mint's newest curve, R1, a window's tape and verdicts, a probe's curve
            if self.mc2.on { self.mc2_trade(&t); }
            // dip81 LC1 (one branch while "lc1" is off): an armed mint's curve and leader balances, a listed leader's buy = an event
            if self.lc1.on { self.lc1_trade(&t); }
            // our own trades: a pre-sent attempt filled / our pre-send sell landed
            if e.user == self.user {
                if e.buy {
                    self.drain_atts();
                    if self.atts.contains_key(&a.tx.sig) { self.fill(&t, x.fee, reactive_open(&e.mint)); }
                    // dip46: a probe can never fill (min_out u64::MAX); if one ever did, it is never booked as a fill (orphan path, loud)
                    else if !self.p46.atts.is_empty() && self.p46_impossible_fill(&t) {}
                    // dip78: an MC2 probe likewise (nothing with no MC2 probe try registered)
                    else if !self.mc2.patts.is_empty() && self.mc2_impossible_fill(&t) {}
                    // dip81: an LC1 catch try likewise (nothing with no catch try registered)
                    else if !self.lc1.catts.is_empty() { self.lc1_impossible_fill(&t); }
                } else if let Some(p) = self.pos.get_mut(&e.mint) {
                    // dip19: every sell landing is kept (a round's remainder sell, a follow-up round's): the curve P&L sums them all
                    p.sell_lands.push((a.slot, x.index, a.t_rx, e.sol));
                    let mut r = serde_json::json!({"ev": "presend_live_sell_land", "w": p.w, "mint": b58(&e.mint), "sig": bs58::encode(&a.tx.sig).into_string(), "slot": a.slot, "idx": x.index,
                        "t": a.t_rx, "sol": e.sol, "fee": x.fee, "pid": p.pid, "round": p.round});
                    if p.rearm { r["kind"] = "rearm".into(); }
                    else if self.pd7.as_ref().is_some_and(|d| d.is_win(p.w)) { r["kind"] = arbx::predl7::KINDS[self.pd7.as_ref().map_or(0, |d| d.var_of(p.w)) as usize].into(); }
                    else if self.mh1.as_ref().and_then(|d| d.lv.as_ref()).is_some_and(|l| l.is_win(p.w)) { r["kind"] = "mh1".into(); }
                    else if let Some(k) = self.bt.as_ref().and_then(|d| d.kind_of(p.w)) { r["kind"] = k.into(); }
                    else if self.wf1l.as_ref().is_some_and(|l| l.is_win(p.w)) { r["kind"] = "wf1".into(); }
                    else if self.sch69.is_w(p.w) { r["kind"] = "sch".into(); }
                    else if self.lc71.is_w(p.w) { r["kind"] = "lc".into(); }
                    let pid55 = p.pid;
                    // dip43 B3: which lot (only a lots exit's position)
                    if !self.b43.lots.is_empty() { if let Some(l) = self.b43_land_lot(&e.mint, e.tok) { r["lot"] = l.into(); } }
                    // dip55: slots and ms from the exit decision to this landing (nothing without the sell flags)
                    self.ss55_land(pid55, a.slot, x.index, a.t_rx, &mut r);
                    self.rec(r);
                    // dip43 A7 (shadow exit on): the flow after our sell
                    self.sell_land43(&e.mint, a.slot, a.t_rx);
                }
            }
            // dip43 A6 / A7 (their flags on): the paper landings and the exit shadows see every trade
            self.trade43(&t);
            // dip46: the probe mints' tapes and the probe windows' curve (nothing with probes off)
            if self.cfg.p46.probe { self.p46_trade(&t); }
            // the tape of tokens with a window / attempts / a position
            if let Some((tp, _)) = self.tapes.get_mut(&e.mint) { tp.push_back(t.clone()); if tp.len() > 256 { tp.pop_front(); } }
            if self.pos.contains_key(&e.mint) {
                self.rec(serde_json::json!({"ev": "presend_live_tape", "mint": b58(&e.mint), "sig": bs58::encode(&a.tx.sig).into_string(), "slot": a.slot, "idx": x.index, "j": j,
                    "t": a.t_rx, "user": b58(&e.user), "buy": e.buy, "sol": e.sol, "tok": e.tok, "vsol": e.vsol, "vtok": e.vtok}));
            }
            // the armed window's latest curve state (the next attempt's limit)
            if let Some(&id) = self.armed.get(&e.mint) {
                let mut g = self.sh.wins.lock().unwrap();
                if let Some(w) = g.iter_mut().find(|w| w.id == id) { w.vsol = e.vsol; w.vtok = e.vtok; w.fr = t.fr(); w.pos = t.pos(); }
            }
            // dip20 QUIET: the whale dump history takes every trade (its first one sets the preload's cut: that slot + 1); the stop
            // watches count the "other" trades (a trigger's own trade never: its watch is made below, in trigger())
            if let Some(q) = self.qt.as_mut() {
                if let Some(b) = q.book.as_mut() {
                    if q.cut.load(Ordering::Relaxed) == 0 {
                        q.cut.store(a.slot + 1, Ordering::SeqCst);
                        // dip21: this session's first slot (the journal's start marker: its coverage begins here)
                        q.c0 = a.slot;
                        if let Some(tx) = &q.jtx { let _ = tx.send(pq::JMsg::Start { t: a.t_rx, s: a.slot }); }
                    }
                    b.ingest(e, a.slot, x.index as u32, j as i32, a.t_rx);
                }
                if !q.watch.is_empty() {
                    if let Some(v) = q.watch.get_mut(&e.mint) { for w in v.iter_mut() { if pq::QStop::other(&e.user, &w.whale, &self.user) { w.others += 1; } } }
                }
            }
            // dip39 BOT DEPTH: a listed wallet's trade into the book and the armed window's copy, before any trigger of it (nothing with it off)
            if self.bd.is_some() { self.bd_trade(&e.mint, &e.user, e.buy, e.sol, e.tok, a.slot, a.t_rx); }
            // dip41 the dumper ledger: every trade (before the detector: a trigger's lookup sees the buys resolved by its slot; nothing with it off)
            if self.wd.is_some() { self.wd_trade(e, a.slot, a.t_rx); }
            // dip42 (log-only; nothing with them off): a family wallet's trade into FAM2's book (before any record of this trade); every
            // trade to Q1's thread
            if self.f2.is_some() { self.f2_trade(&e.mint, &e.user, a.slot); }
            if let Some(q) = self.q1.as_mut() {
                q.trade(psq1::Q1Trade { mint: e.mint, user: e.user, buy: e.buy, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok, slot: a.slot, idx: x.index as u32, j: j as i32,
                    sig: a.tx.sig, t: a.t_rx });
            }
            evs.clear();
            self.det.trade(&t, &mut evs);
            // dip47 FUNDER-CLUSTER log (log only): first buys noted, a holder at >= 0.5% queued (nothing with it off)
            if self.fu47.is_some() { self.fu47_trade(&t); }
            // dip48 FOLLOWER-FLOW log (log only; one map lookup per trade; nothing with it off)
            if self.fl48.is_some() { self.fl48_trade(&t, &a.tx); }
            // dip37c: the per-send blocklist's cached listed holder (a listed wallet's trade only; nothing without the flag)
            if self.cfg.blocklist_send { self.bl_send_refresh(&e.mint, Some(&e.user)); }
            // dip38 (log-only): the launcher's trades, the shape's slot deltas, a new >= 3% buyer of an armed token queued (nothing with it off)
            if self.l38_launch_on() { self.l38_trade(&t); }
            for ev in evs.drain(..) {
                match ev {
                    pl::Det::Trigger { whale, pct, bal, age_slots } => {
                        // dip41 QF2: a T2 trigger's annotation record (nothing with QF2 off)
                        if self.wd.is_some() { self.wd_t2(&t, whale, pct, bal, age_slots); }
                        self.trigger(&t, whale, pct, bal, age_slots, &launch_of, reactive_open)
                    }
                    pl::Det::WhaleSell { whale } => {
                        // dip46: a probe window stops as a real one would (nothing without probe windows)
                        if !self.p46.by_mint.is_empty() { self.p46_whale_sell(&e.mint, &whale); }
                        // dip26: never a re-arm window's (its own stops: rearm_trade)
                        // dip52: nor a PRE-DL7 window's (its holder's sells are the rule's own: the window stops at half sold)
                        if let Some(id) = self.armed.get(&e.mint).copied().filter(|id| !self.rearm_w(*id) && !self.pd7_w(*id) && !self.mh1_w(*id) && !self.bt_w(*id) && !self.wf1l_w(*id) && !self.pf1_w(*id) && !self.sch69_w(*id) && !self.lc71_w(*id)) {
                            if let Some(w) = self.wins.get_mut(&id) {
                                if w.whale == whale && w.stop_at.is_none() {
                                    let at = Instant::now() + Duration::from_millis(WHALE_SELL_MS);
                                    w.stop_at = Some(at);
                                    let stop_ns = arbx::fast::mono_ns() + WHALE_SELL_MS * 1_000_000;
                                    let mut g = self.sh.wins.lock().unwrap();
                                    if let Some(s) = g.iter_mut().find(|s| s.id == id) { s.stop_ns = s.stop_ns.min(stop_ns); }
                                }
                            }
                        }
                    }
                    pl::Det::Gone => { if let Some(&id) = self.armed.get(&e.mint) { self.disarm(id, "token_gone"); } if !self.p46.by_mint.is_empty() { self.p46_end_mint(&e.mint, "token_gone"); } }
                    // dip41 the WIDE-DUMPER tier (nothing with the ledger off)
                    pl::Det::Below { whale, pct, bal, age_slots } => if self.wd.is_some() { self.wd_below(&t, whale, pct, bal, age_slots, &launch_of, reactive_open) },
                }
            }
            // dip27 (log-only) / dip28 (the deeper limit): the armed window's largest other holder after this trade (the next attempt's `ob6`)
            // dip57: not a BT window's (none of these is in its try; its tokens trade every slot)
            if self.cfg.ann || self.cfg.deep_drop > 0.0 {
                // dip69: nor an SCH window's (its limit is the plain (1 - drop); no holder floors)
                if let Some(id) = self.armed.get(&e.mint).copied().filter(|id| !self.bt_w(*id) && !self.wf1l_w(*id) && !self.pf1_w(*id) && !self.sch69_w(*id) && !self.lc71_w(*id)) {
                    let o6 = self.wins.get(&id).map_or(0.0, |w| ob6_pct(&self.det, true, &e.mint, &w.whale, &self.user));
                    // dip29: the window's deeper-limit trace (its end line says what the 0.88x limit would have done)
                    if self.cfg.deep_drop > 0.0 {
                        if let Some(w) = self.wins.get_mut(&id) {
                            let (m6, pm, md) = w.dl.unwrap_or((0.0, 0.0, 0.0));
                            let pm = pm.max(t.p_pre());
                            let dr = if pm > 0.0 { 1.0 - t.p() / pm } else { 0.0 };
                            w.dl = Some((m6.max(o6), pm, md.max(dr)));
                        }
                    }
                    let mut g = self.sh.wins.lock().unwrap();
                    // dip30: the landing guard's set as of this trade (the next attempt signs with it)
                    let gs = grd_set(&self.det, self.cfg.ann, &e.mint, &self.user, t.s);
                    // dip43 C2: the holder floors as of this trade (empty unless the guard's holders mode)
                    let hs = self.g43_set(&e.mint);
                    if let Some(w) = g.iter_mut().find(|w| w.id == id) { w.ob6 = o6; w.grd = gs; w.g43 = hs; }
                }
            }
            // dip47 (log only): the armed window's group as of this trade (the next try signs with this state; nothing with the flag off)
            if self.cfg.grpsign { if let Some(id) = self.armed.get(&e.mint).copied().filter(|id| !self.bt_w(*id) && !self.wf1l_w(*id) && !self.pf1_w(*id)) { self.g47_snap(id, &e.mint, t.pos(), t.s); } }
            // dip26 RE-ARM: this trade for the re-arm (its windows' stops and QUIET count, a new candidate; nothing without it)
            if self.rm.is_some() { self.rearm_trade(&t); }
            // dip91 (one branch with every rec key absent): the curve SOL the bounce rule reads; the held windows' stops
            if self.bh90.rec.on { self.rec91_trade(&t); }
            // dip69 SCH: the crossings, the candidates' and the would-windows' trades (nothing with it off)
            if self.sch69.on() { self.sch69_trade(&t); }
            // dip71 LEADCOPY: the precursors' first buys, the would-windows' trades and the leaders' buys (nothing with it off)
            if self.lc71.on() { self.lc71_trade(&t, &launch_of, reactive_open); }
            // dip23 v2 (log-only): the ring takes the trade AFTER its trigger decision (the features of a trigger see only the trades
            // before it)
            if let Some(v) = self.v2.as_mut() { v.push(&e.mint, a.t_rx, t.p()); }
            // a pre-send position's exit on this price (take-profit / stop-loss: at once)
            if e.user != self.user {
                if let Some(p) = self.pos.get_mut(&e.mint) {
                    // dip52: a PRE-DL7 position has no price exit (the rule's exit is its 1-slot timer)
                    // dip55: nor an MH1 position (its take-profit is the rule's: an agent buy at >= tp x entry, ps55_mh1.rs)
                    if p.exit.is_none() && p.tokens > 0 && !self.pd7.as_ref().is_some_and(|d| d.is_win(p.w)) && !self.mh1.as_ref().and_then(|d| d.lv.as_ref()).is_some_and(|l| l.is_win(p.w))
                        // dip57: nor a BT position (timer only)
                        && !self.bt.as_ref().is_some_and(|d| d.is_win(p.w))
                        // dip62: nor a WF1 position (the paper's 2-slot timer only)
                        && !self.wf1l.as_ref().is_some_and(|l| l.is_win(p.w))
                        // dip63 part 3: nor a PF1 position (its slot timer only)
                        && !self.pf1.is_win(p.w)
                        // dip71: nor an LC position (its lc_exit slot timer only: the study's 25-slot exit)
                        && !self.lc71.is_w(p.w)
                        // dip102: nor a SELLER position (its own exit: ps101_sl1live.rs; one branch until it was live once)
                        && !(self.sl1.lv.run && self.x90.arms[ps90_x::SL1].live.contains_key(&p.w))
                        // dip111: nor a SELLER2 position
                        && !(self.sl2.lv.run && self.x90.arms[ps90_x::SL2].live.contains_key(&p.w))
                        // dip112: nor a SWEEP position
                        && !(self.sw1.lv.run && self.x90.arms[ps90_x::SW1].live.contains_key(&p.w))
                        // dip114: nor a SELLER 3 position
                        && !(self.sl3.lv.run && self.x90.arms[ps90_x::SL3].live.contains_key(&p.w))
                        // dip115: nor a MARKHOR 2 position
                        && !(self.mk2.lv.run && self.x90.arms[ps90_x::MK2].live.contains_key(&p.w)) {
                        let v = pl::value(e.vsol, e.vtok, p.tokens, t.fr(), p.spend);
                        // dip47: the position's take-profit / stop-loss at its opening (the start's without a tp / sl key)
                        let (_, tp, sl) = self.f47.px.get(&p.pid).copied().unwrap_or((self.cfg.exit_ms, self.cfg.tp, self.cfg.sl));
                        let why = if tp > 0.0 && v >= 1.0 + tp { Some("take-profit") } else if sl > 0.0 && v <= 1.0 - sl { Some("stop-loss") } else { None };
                        // dip43e: a sell into the hold (nothing without --presend-live-dump-exit)
                        let why = why.or_else(|| self.dump_exit_check(&e.mint, &t, v, a.slot));
                        if let Some(why) = why { let m = e.mint; self.exit(&m, why, a.slot, v, a.t_rx); }
                    }
                }
                // dip43 B3: a stop-loss value while lot 2 waits sells lot 2 at once (nothing without a lots exit under way)
                if !self.b43.lots.is_empty() { self.b43_lot2_stop(&e.mint, e.vsol, e.vtok, t.fr(), a.slot); }
            }
        }
        // dip43 A3 (--presend-live-tbal on): this tx's creates and post balances into the book (after its trades: a fill saw the state before it)
        if self.d43.book.is_some() { self.book43(a, x); }
        // dip68 CROWDEXIT: the armed T2 / re-arm windows of this tx's mints take their set now (nothing with it off)
        if self.cx68.on() { self.cx68_exec(x); }
        if self.cx2.on() { self.cx2_exec(x); }
        // dip68 MC1: the scorer's feed (the clock at a new slot, the creates, the trades); nothing until its preload is in
        if self.mc68.core.is_some() { self.mc68_exec(a, x, &launch_of); }
        if self.mc3.core.is_some() { self.mc3_exec(a, x, &launch_of); }
        // dip52 PRE-DL7: the rule on this tx, AFTER T2 / wide / re-arm decided on it (nothing without the flag / with the key "off")
        if self.pd7.is_some() { self.pd7_exec(a, x, &launch_of, reactive_open); }
        // dip53 MH1 (log only): this tx's Mayhem trades queued for the mh1 thread (a set lookup per trade; nothing without the flag)
        if self.mh1.is_some() { self.mh1_exec(a, x, reactive_open); }
        // dip56 WF1 (log only): the creates and the followed tokens' trades queued for the wf1 thread (nothing without the flag)
        if self.wf1.is_some() { self.wf1_exec(a, x); }
        // dip57 BT: the creates and the followed tokens' trades queued for the bt thread; a live window's cut; the thread's plans
        if self.bt.is_some() { self.bt_exec(a, x, &launch_of, reactive_open); }
        // dip62 WF1 LIVE: the wf1 thread's plans and trigger summaries (nothing without the interlock)
        if self.wf1l.is_some() { self.wf1l_exec(x, &launch_of, reactive_open); }
        // dip63 part 3: PF1 scores this tx's creates (after its trades went through; nothing without a PF1 key)
        if !x.creates.is_empty() { self.pf1_creates(a, x, &launch_of, reactive_open); }
        // dip90 BOUNCER: LAST (after every T2 / RA decision and send of this tx): the slot clock's states and windows, then this tx's creates and
        // trades into its ledger and token states (nothing until its ledger is loaded)
        if self.bn1.core.is_some() { self.bn1_exec(a, x, &launch_of, reactive_open); }
        // dip90 SEER: after BOUNCER (the shared dump ledger advances first), LAST as well: the slot clock's states / scores / would-windows, then
        // this tx's creates and trades into its token states (nothing until its tables are loaded)
        if self.sr1.core.is_some() { self.sr1_exec(a, x, &launch_of, reactive_open); }
        // dip90 part 4 ("behind_tag": on): this tx's trade events into the per-token rings, LAST as well (one branch with the key off)
        if self.bh90.on || self.bh90.force { self.bh90_exec(a, x); }
        // dip92 RECON (one branch until "rec1" is log / live): LAST as well: the curves; at a new slot of our clock its slots and windows
        if self.rec1.core.is_some() { self.rec1_exec(a, x, &launch_of, reactive_open); }
        // dip95 THE POOL ARM (one branch until "pp1" is on): this tx's launches and curve trades to its own thread (a try_send, never a wait)
        if self.pp1.tap.is_some() { self.pp1_exec(x); }
        // dip100 SELLER (one branch until "sl1" is on): this tx's creates and trades to its own thread (a try_send, never a wait)
        // dip112: SWEEP's copy of them to its own (it needs neither of the two)
        if self.sl1.tap.is_some() || self.sl2.tap.is_some() || self.sw1.tap.is_some() { self.sl1_exec(a.slot, x); }
        // dip102: its sending part (one branch until "sl1" was live once: a dry run or a test): his sale, its position's exit, the picks
        if self.sl1.lv.run { self.sl1_lv_exec(a.slot, x, &launch_of, reactive_open); }
        // dip112: SWEEP's, behind SELLER's (one branch until "sw1" was live once)
        if self.sw1.lv.run { self.sw1_lv_exec(a.slot, x, &launch_of, reactive_open); }
        // dip111: SELLER2's, behind SELLER's (one branch until "sl2" was live once)
        if self.sl2.lv.run { self.sl2_lv_exec(a.slot, x, &launch_of, reactive_open); }
        // dip114: SELLER 3's, last (one branch until it was live once)
        if self.sl3.lv.run { self.sl3_lv_exec(a.slot, x, &launch_of, reactive_open); }
        // dip115: MARKHOR 2's, last (one branch until it was live once)
        if self.mk2.lv.run { self.mk2_lv_exec(a.slot, x, &launch_of, reactive_open); }
        // dip112: the launches the papers of SELLER2 and SWEEP ask about (nothing that sends reads the answer)
        // dip115: MARKHOR 2's own copy of this tx to its thread, behind every arm's work (one branch while "mk2_mode" is off)
        if self.mk2.tap.is_some() { self.mk2_exec(a.slot, x); }
        // dip118: CREW's own copy of this tx to its thread, behind every arm's work (one branch while "crew_mode" is off)
        if self.crew.tap.is_some() { self.crew_exec(a, x, &launch_of); }
        // dip121: CV's own copy of this tx to its thread, behind every arm's work (one branch while "cv_mode" is off)
        if self.cv.tap.is_some() { self.cv_exec(a, x, &launch_of); }
        if self.mk2p.tap.is_some() { self.mk2p_exec(a.slot, x); if self.mk2p.sh.accts.due() { self.mk2p.sh.accts.answer(self.d43.book.as_ref()); } if self.mk2p.lv.sh.bl.due() { self.mk2pl_block(); } }
        if self.sl2.tap.is_some() || self.sw1.tap.is_some() || self.mk2.tap.is_some() || self.mk2p.tap.is_some() { self.launch115(&launch_of); }
        // dip90 part 3 GATE TAP (only with the tap on: one branch otherwise): the feed's gate tries into the per-token book, LAST as well
        if self.bh90.gate.on { self.gate90_drain(slot_now); }
        self.tick(slot_now, first);
        self.st.us.add((t0.elapsed().as_secs_f64() * 1e6) as f32);
    }

    #[allow(clippy::too_many_arguments)]
    fn trigger(&mut self, t: &pl::Trade, whale: Pk, pct: f64, bal: i64, age_slots: u64, launch_of: &impl Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        self.trigger_kind(t, whale, pct, bal, age_slots, launch_of, reactive_open, None)
    }

    /// a T2 trigger (`wide` None) or dip41 a WIDE-DUMPER tier's live window (`wide`: the whale's ledger values): the same path, the same live
    /// filters; a wide one's records say "kind": "wide" + "widedumper", its size is --presend-live-wide-size-sol, it is not in T2's counts
    /// nor in the shadow parity (the main shadow never arms a 3..6% whale)
    #[allow(clippy::too_many_arguments)]
    pub(super) fn trigger_kind(&mut self, t: &pl::Trade, whale: Pk, pct: f64, bal: i64, age_slots: u64, launch_of: &impl Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool,
                               wide: Option<(psdl::Kind, psdl::WdV)>) {
        // dip46 FILTER A/B (arm-time filters A/B'd; off / a wide window: dip43g's path exactly): odd T2 triggers run with the A/B'd filters
        // in log mode (their verdicts recorded as would), even ones as today; the modes are restored right after
        // dip47 pause window / manual pause: no new arm (counted "pause_window", no record per trigger; nothing without the flag / key)
        if self.paused47() { return; }
        let ab = self.sh.p46.ab.load(Ordering::Relaxed) & psprobe46::AB_ARM;
        if ab == 0 || wide.is_some() { return self.trigger_kind0(t, whale, pct, bal, age_slots, launch_of, reactive_open, wide); }
        self.p46.ab_n += 1;
        let bypass = self.p46.ab_n % 2 == 1;
        let saved = (self.d43.g, self.hls.live);
        if bypass {
            let g = &mut self.d43.g;
            if ab & psprobe46::AB_QUIET != 0 { g.quiet = false; }
            if ab & psprobe46::AB_Q3A != 0 { g.quiet3a = false; }
            if ab & psprobe46::AB_CREATE != 0 { g.create_slot = false; }
            if ab & psprobe46::AB_YOUNG != 0 { g.young_age = false; }
            if ab & psprobe46::AB_LONE != 0 { g.lone_whale = false; }
            if ab & psprobe46::AB_CR != 0 { g.cr_loss = false; }
            if ab & psprobe46::AB_BL != 0 { g.blocklist_arm = false; }
            if ab & psprobe46::AB_WH != 0 { self.hls.live[0] = false; }
            if ab & psprobe46::AB_HL != 0 { self.hls.live[1] = false; }
        }
        self.p46.ab_cur = Some(bypass);
        self.trigger_kind0(t, whale, pct, bal, age_slots, launch_of, reactive_open, wide);
        self.p46.ab_cur = None;
        // only the A/B's own changes are undone (a control-file change made meanwhile cannot happen: one thread)
        (self.d43.g, self.hls.live) = saved;
    }

    #[allow(clippy::too_many_arguments)]
    fn trigger_kind0(&mut self, t: &pl::Trade, whale: Pk, pct: f64, bal: i64, age_slots: u64, launch_of: &impl Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool,
                     wide: Option<(psdl::Kind, psdl::WdV)>) {
        // dip20 QUIET: the window's start is taken BEFORE the QUIET work, so it never moves an attempt (without QUIET: dip19's moment)
        let t_top = self.qt.as_ref().map(|_| arbx::fast::mono_ns());
        // dip91: Some only while the RECORD release arms a create-slot window it held (rec91_arm): a trigger that was counted, recorded and
        // refused at its own time; what is asked again now: the safety gates and every filter but create_slot / young_age / lone_whale / QUIET
        let rel91 = if self.bh90.rec.on { self.bh90.rec.rel_now.as_ref().map(|r| (r.qkey, r.qj.clone(), r.cur)) } else { None };
        if wide.is_none() && rel91.is_none() { self.st.triggers += 1; }
        let (mint_s, sig_s) = (b58(&t.mint), bs58::encode(&t.sig).into_string());
        let trig = serde_json::json!({"mint": mint_s, "wallet": b58(&whale), "pct": pct, "bal": bal, "sig": sig_s, "slot": t.s, "idx": t.i, "j": t.j, "t": t.t_rx, "a": t.a(),
            "age_slots": age_slots, "sol": t.sol, "tok": t.tok, "vsol": t.vsol, "vtok": t.vtok});
        if wide.is_none() && rel91.is_none() { self.par.insert((mint_s.clone(), sig_s.clone(), t.j as i64), (t.s, trig.clone())); }
        // dip41: the wide window's size (T2: the pre-send size)
        let spend = match wide { Some((k, _)) => self.wd.as_ref().map_or(self.cfg.spend, |w| w.size_of(k)), None => self.size_t2_47() };
        // dip75 SIZE TIER (None without "size_t2_tier": dip74): a T2 trigger whose whale has wh_n >= N ledger positions and whose buy is
        // >= B SOL takes the tier's size, here, for everything below (its paper43 row, its window, its records)
        let tier75 = if wide.is_none() { self.tr75_t2(&whale, t.sol) } else { None };
        let spend = match tier75 { Some((true, s)) => s, _ => spend };
        let launch = launch_of(&t.mint);
        // dip43 A9: the create-slot / young-age gates' control keys ("log": the verdict is kept in would43, the trigger goes on; live: dip42)
        let (cs_hit, ya_hit) = if rel91.is_some() { (false, false) } else { (age_slots == 0 && !self.cfg.create_slot, age_slots < self.cfg.min_age_slots) };
        let mut would43: Vec<&'static str> = Vec::new();
        if cs_hit && !self.d43.g.create_slot { would43.push("create_slot"); }
        if ya_hit && !self.d43.g.young_age { would43.push("young_age"); }
        let mut why: Option<&'static str> = if self.stopped.is_some() || DIP_NO_FIRE.load(Ordering::Relaxed) { Some("stopped") }
            else if cs_hit && self.d43.g.create_slot { Some("create_slot") }
            else if ya_hit && self.d43.g.young_age { Some("young_age") }
            // dip26: a re-arm window armed on the token does not block a T2 trigger: the T2 window takes the token over (below)
            // dip52: nor a PRE-DL7 window (it gives the token up, below)
            // dip57: nor a BT window
            // dip68: nor an MC1 window (overlap "skip": it gives the token up, below)
            else if self.armed.get(&t.mint).is_some_and(|id| !self.rearm_w(*id) && !self.pd7_w(*id) && !self.mh1_w(*id) && !self.bt_w(*id) && !self.wf1l_w(*id) && !(self.mc68_w(*id) && !self.mc68_keeps(*id)) && !(self.mc3_w(*id) && !self.mc3_keeps(*id)) && !self.sch69_w(*id) && !self.lc71_w(*id) && !self.lc1_w(*id) && !self.kes_w(*id)) { Some("blocked_armed") }
            // dip62q "devx_keep_on_t2": on = a live DEVX window on the token is NOT given up: this trigger does not arm (off: dip62p)
            else if self.devx_keep_t2(&t.mint) { Some("devx_keep_on_t2") }
            else if self.pos.contains_key(&t.mint) || self.free_at.get(&t.mint).is_some_and(|f| Instant::now() < *f) { Some("blocked_position") }
            // dip19: our token account of the mint is still open (sold and kept open until no attempt can land, then closed; or an
            // UNSOLD retry holds it): every attempt would fail at its ATA create
            else if self.atas.contains_key(&t.mint) { Some("blocked_ata_open") }
            else if reactive_open(&t.mint) { Some("reactive_position") }
            // no / legacy / mayhem / non-vanilla launch accounts (dip26: the rule shared with the re-arm, unchanged)
            else { psrearm::launch_refusal(launch.as_ref(), self.allow_holder) };
        // dip78: a live MC2 window holds the token: recorded as MC2's overlap (one branch; nothing else changes)
        if why == Some("blocked_armed") { self.mc2_blocked_note(&t.mint, "t2"); }
        // dip23 v2 (log-only): the candidate's features at this trigger (the ring holds the token's trades before it), for the records
        let v2 = if rel91.is_some() { None } else { self.v2.as_mut().map(|r| r.feats(&t.mint, t.t_rx, t.p_pre()).json()) };
        // dip20 QUIET: the four signals (skip on; every trigger, for the records and the shadow's paper), the ARM RULE (last: only a
        // trigger that would arm can be skipped "quiet"; off during the warm-up), the trigger's stop watch (stop on)
        let (mut qj, mut qkey): (Option<serde_json::Value>, Option<u64>) = (None, None);
        if let Some(r) = &rel91 { (qkey, qj) = (r.0, r.1.clone()); } else if let Some(q) = self.qt.as_mut() {
            let mut j = serde_json::json!({});
            if q.cfg.skip {
                let t0 = Instant::now();
                let sig = pq::arm_signals(&self.det, q.book.as_ref(), &t.mint, &whale, t.s, t.tok, t.t_rx, &q.coh, &q.fb);
                q.sig_us.add((t0.elapsed().as_secs_f64() * 1e6) as f32);
                q.signals += 1;
                // the schedule on the trigger's own arrival time (the feed's clock = now, live; a replay's time in a replay)
                let on = q.arm_on(t.t_rx);
                match sig {
                    Some(sg) => {
                        j = sg.json(q.cfg.fol);
                        j["rule_on"] = on.into();
                        if why.is_none() && sg.quiet(q.cfg.fol) {
                            // dip43 A9 "quiet": "log" keeps the verdict in would43
                            if on && !self.d43.g.quiet { would43.push("quiet"); }
                            else if on { why = Some("quiet"); q.skips += 1; } else { q.warm_would += 1; j["would_skip"] = true.into(); }
                        }
                    }
                    None => { j["err"] = "token not followed".into(); }
                }
            }
            if let Some(stop) = q.cfg.stop { j["stop"] = format!("{}:{}", stop.n, stop.m).into(); }
            q.qid += 1;
            let id = q.qid;
            if q.cfg.stop.is_some() { q.watch.entry(t.mint).or_default().push(QWatch { id, whale, trig_slot: t.s, others: 0, win: None }); }
            let key = (mint_s.clone(), sig_s.clone(), t.j as i64);
            q.by_key.insert(key.clone(), id);
            q.trigs.insert(id, QTrig { key, arm: j.clone(), stop: None, slot: t.s, v2: v2.clone() });
            qkey = Some(id);
            qj = Some(j);
        }
        // dip27 LONE WHALE (decided LAST: only a trigger that would arm is skipped "lone_whale"; the detector took its buy already)
        let lw = self.cfg.lone_whale_slots;
        let nb = if lw > 0 { self.det.buyers_since(&t.mint, t.s.saturating_sub(lw - 1), &self.user) } else { None };
        if why.is_none() && rel91.is_none() && nb.is_some_and(|n| n <= 1) { if self.d43.g.lone_whale { why = Some("lone_whale"); } else { would43.push("lone_whale"); } }
        // dip31 the circuit breaker's pause (decided last, like the lone whale: only a trigger that would arm is skipped "breaker")
        if why.is_none() && breaker_paused(&self.sh) { why = Some("breaker"); }
        // dip62l TOOLMARK (decided last, as the breaker: only a trigger that would arm): live = skipped "toolmark"; log = counted
        if why.is_none() && self.tm62_block(&t.mint, "t2") { why = Some("toolmark"); }
        // dip32 the creator gate (decided last, like the lone whale: only a trigger that would arm is skipped "cr_loss" / "cr_unfollowed")
        let (crw, crj) = if self.cfg.cr_on() { cr_gate(&self.sh, &self.cfg, self.det.creator_bal(&t.mint).map(|c| c.0), t.t_rx) } else { (None, None) };
        if why.is_none() { if let Some(w) = crw { if self.d43.g.cr_loss { why = Some(if w == "loss" { "cr_loss" } else { "cr_unfollowed" }); } else { would43.push(if w == "loss" { "cr_loss" } else { "cr_unfollowed" }); } } }
        // dip37 the whale ledger (LIVE; with the arm-time skips, right after the creator gate; None with it off)
        let whg = pswh::wh_gate(&self.sh, &self.cfg, &whale, false);
        // dip37 the control file: in "log" mode the whale verdict is logged (wh_would), never a skip
        let wh_would = whg.is_some_and(|g| g.0) && !self.hls.live[0];
        if why.is_none() && whg.is_some_and(|g| g.0) && self.hls.live[0] { why = Some("wh_loss"); }
        // dip37 the holder ledger (LIVE; with the arm-time skips; "log" mode: hl_would on the record)
        let hlg = self.hl_gate(&t.mint, &whale);
        let hl_would = hlg.is_some() && !self.hls.live[1];
        if why.is_none() && hlg.is_some() && self.hls.live[1] { why = Some("holder_loss"); }
        // dip37 HYBRID-2: the mint's scored dumps before this trigger (chain order); the m2_unseen gate (LIVE only with its flag)
        let h2v = self.h2.as_ref().map(|h| h.view(&t.mint, t.s, t.i));
        if why.is_none() && self.cfg.m2seen_gate && h2v.is_some_and(|v| v.0 == 0) { why = Some("m2_unseen"); }
        // dip36 LIVE blocklist (with the arm-time skips: only a trigger that would arm; nothing without the flag)
        let blh = if why.is_none() && self.bl.is_some() { self.bl_hit(&t.mint, &whale, "whale", Some(bal)) } else { None };
        let blh = if blh.is_some() && !self.d43.g.blocklist_arm { would43.push("blocklist"); None } else { blh };
        if blh.is_some() { why = Some("blocklist"); }
        // dip32/33 QUIET3-A: the 120 s ring's trades <= 15 and the whale's dumps <= 3 (QUIET's rule on); dip33: LIVE with --presend-live-quiet3a
        let n120 = v2.as_ref().and_then(|v| v["n_120s"].as_u64());
        let whd = qj.as_ref().and_then(|q| q["wh_dumps"].as_u64());
        let q_on = qj.as_ref().is_none_or(|q| q["rule_on"] != false);
        let q3a = q_on && n120.is_some_and(|n| n <= F3_N120) && whd.is_some_and(|d| d <= F3_WHD);
        if why.is_none() && self.cfg.q3a_live && q3a { if self.d43.g.quiet3a { why = Some("quiet3_a"); } else { would43.push("quiet3_a"); } }
        // dip43 (each nothing with its flag off): A1 live a stale trigger after a blind feed; A4 a fan-out mint; A6 the mint ledger
        if why.is_none() && self.stale43(t.s) { why = Some("stale_trigger"); }
        if why.is_none() && self.fan_skip43(&t.mint) { why = Some("fanout"); }
        let mlv = self.ml_view43(&t.mint);
        if why.is_none() && mlv.is_some_and(|v| v.2) { if self.cfg.c43.ml_live { self.d43.ml_skips += 1; why = Some("mint_ledger"); } else { self.d43.ml_would += 1; } }
        if wide.is_none() && rel91.is_none() { self.paper43(t, why, spend); }
        // dip38 PSM12-S1 (log only; LIVE only with its gate on for T2): decided LAST, on a trigger that would arm (None with the log off)
        let s1v = if why.is_none() { self.s1_view(false, h2v.map(|v| v.0), age_slots, &whale) } else { None };
        if let Some(w) = s1v.as_ref().and_then(|v| self.s1_skip_why(v)) { why = Some(w); }
        // dip47 grp_t2 "live" (control key; never re-arm / wide): the GRPSIGN group at the arm >= the threshold (the state the first try signs with)
        let grp47 = if why.is_none() && wide.is_none() {
            self.grp_t2_47().map(|(thr, whale_in)| { let sn = psgrp47::snap_of(&self.det, &t.mint, &self.user, t.s); (if whale_in { sn.pct } else { sn.without(&whale).0 }, thr) })
        } else { None };
        if grp47.is_some_and(|(p, thr)| p >= thr) { why = Some("grp_t2"); self.f47.grp_skips += 1; }
        // dip32 (log-only): QUIET3-A and the fresh holders
        let mut fr48: Option<(f64, usize)> = None;
        let f3 = self.cfg.f3_log.then(|| {
            let (fresh, fresh_n) = f3_fresh(&self.det, &t.mint, &self.user, &whale, t.s);
            fr48 = Some((fresh, fresh_n));
            serde_json::json!({"q3a": q3a, "n_120s": n120, "wh_dumps": whd, "fresh": fresh, "fresh_n": fresh_n, "r41": self.cur_r41})
        });
        // dip48 FRESH-HOLDERS skip (T2 lane; never wide): the logged f3.fresh >= the lane's threshold -> skipped (live) / would (log)
        let fs48 = if wide.is_none() { fr48.and_then(|(p, n)| self.fresh48(false, p, n)) } else { None };
        if why.is_none() && fs48.as_ref().is_some_and(|x| x.3) { why = Some("fresh_holders"); }
        // dip91 "t2_min_wh_n" (decided LAST: only a trigger that would arm; nothing with the key absent): a whale with fewer than N positions in
        // the whale ledger: live = skipped "wh_new" (its paper result still teaches the ledger: below); log = "rec_wh" on the arm record
        let wn91 = if wide.is_none() { self.rec91_wh(whg.map(|g| g.1.n)) } else { None };
        if why.is_none() { if let Some((_, _, live)) = wn91 { if live { why = Some(ps91_rec::WHY_WH); self.bh90.rec.n.wh_skip += 1; } else { self.bh90.rec.n.wh_would += 1; } } }
        let tags = (self.cfg.f3_log && !self.cfg.tag_wallets.is_empty()).then(|| tags_json(&self.det, &t.mint, &self.cfg.tag_wallets)).flatten();
        // dip27 (log-only): the annotations
        let ann = self.cfg.ann.then(|| ann_arm(&self.det, &self.user, &t.mint, t.s));
        // dip46 A/B: this trigger's log-mode verdicts (empty unless an arm-time filter is A/B'd)
        let w46: Vec<&'static str> = if self.p46.ab_cur.is_some() {
            let mut v = would43.clone(); if wh_would { v.push("wh_loss"); } if hlg.is_some() && !self.hls.live[1] { v.push("holder_loss"); } v
        } else { Vec::new() };
        if let Some(why) = why {
            if wide.is_none() { *self.st.skips.entry(why).or_default() += 1; }
            let mut r = serde_json::json!({"ev": "presend_live_skip", "why": why, "trig": trig});
            if let Some((p, thr)) = grp47.filter(|_| why == "grp_t2") { r["grp_t2"] = serde_json::json!({"pct": p, "thr": thr}); }
            if let Some((n, min, _)) = wn91.filter(|_| why == ps91_rec::WHY_WH) { r["rec_wh"] = serde_json::json!({"n": n, "min": min}); }
            if let Some(x) = fs48.as_ref().filter(|_| why == "fresh_holders") { r["fresh"] = x.0.into(); r["fresh_n"] = x.1.into(); r["thr"] = x.2.into(); }
            // dip41: a wide window's skip says so; a T2 skip carries the whale's dumper ledger values (each only with the ledger on)
            if let Some((k, v)) = wide { r["kind"] = k.key().into(); r[k.field()] = v.json(k); } else { self.wd_t2_fields(&mut r, &whale, t, age_slots); }
            if let Some(j) = &qj { r["quiet"] = j.clone(); r["quiet_skip"] = (why == "quiet").into(); }
            if let Some(v) = v2 { self.st.v2_skip[if v["skip"] == true { 0 } else { 1 }] += 1; r["v2"] = v; }
            if let Some(n) = nb { r["nb"] = n.into(); }
            if let Some(a) = ann { r["ann"] = a; }
            if let Some(j) = &crj { r["cr"] = j.clone(); }
            if let Some((_, h)) = &whg { pswh::wh_fields(&mut r, &self.cfg, &whale, h); }
            if wh_would { r["wh_would"] = true.into(); }
            if let Some(h) = &hlg { PsLive::hl_fields(&mut r, h); if hl_would { r["hl_would"] = true.into(); } }
            if let Some((nd, mx)) = h2v { psh2::fields(&mut r, nd, mx, false, age_slots, self.cfg.spend); }
            if let Some(h) = &blh { PsLive::bl_fields(&mut r, h); }
            if let Some(v) = &s1v { r["s1"] = v.json(self.cfg.s1_parts, self.s1_live(false), self.cfg.spend, t.vsol, t.p()); }
            // dip39 (only with the gate on): the depth at the trigger's slot
            if let Some(j) = self.bd_json(&t.mint, t.s) { r["botdepth"] = j; }
            // dip42 (log-only; only with the flag on): the 2NUM family on the token at the trigger's slot
            if let Some(j) = self.f2_json(true, &t.mint, t.s) { r["fam2"] = j; }
            // dip43 (only with their flags / keys): the mint ledger, the fan-out flag, the gates in log mode
            if let Some(v) = mlv { r["mint_ledger"] = PsLive::ml_json43(v); }
            if let Some(j) = self.fan_json43(&t.mint, None) { r["fanout"] = j; }
            if !would43.is_empty() { r["would43"] = would43.clone().into(); }
            if let Some(f) = &f3 { r["f3"] = f.clone(); }
            if let Some(g) = &tags { r["tags"] = g.clone(); }
            // dip34 (log-only): seen / eqgrp / q4 (each only with its flag); then this skip into the seen book (cr_loss / quiet3_a)
            self.log34(&mut r, &t.mint, &whale, t.s, t.t_rx);
            // dip46 (only with its flags): the A/B's arm and records; the trigger for a probe window
            if wide.is_none() && self.p46.ab_cur.is_some() { self.ab46_trig(&mut r, Some(why), &w46, None, &t.mint); }
            let trig46 = (wide.is_none() && self.cfg.p46.probe).then(|| r["trig"].clone());
            self.rec(r);
            if let Some(tj) = trig46 { self.p46_skip(why, t, whale, launch.as_ref(), spend, &tj); }
            // dip41: a wide window withheld by a live filter: counted and a line; none of the T2 skip's ledger / paper notes (no shadow row)
            if let Some((k, _)) = wide {
                self.wd_skipped(k, why);
                self.line(format!("  PRESEND LIVE {} SKIP ({why}) {} whale {} {:.1}%", k.name(), b58(&t.mint), &b58(&whale)[..8], pct));
                return;
            }
            self.seen_note(why, whale, t.t_rx, t.mint);
            if why == "wh_loss" {
                if let Some((_, h)) = whg { self.wh_skip_line(&t.mint, &whale, &h, false); }
                // --presend-live-wh-learn paper: the shadow's row c on this trigger will be added to the whale's ledger
                self.wh_paper_note(sig_s.clone(), whale, t.mint, t.t_rx);
            }
            // dip91: a skipped NEW whale keeps teaching the whale ledger the same way ("wh_new" exists only with "t2_min_wh_n" live)
            if why == ps91_rec::WHY_WH {
                self.wh_paper_note(sig_s.clone(), whale, t.mint, t.t_rx);
                self.line(format!("  PRESEND LIVE NEW-WHALE SKIP {} whale {} {:.1}% ({:.2} SOL) | {} position(s) in the whale ledger (needs {})", b58(&t.mint), &b58(&whale)[..8], pct,
                    t.sol as f64 / 1e9, wn91.map_or(0, |x| x.0), wn91.map_or(0, |x| x.1)));
            }
            if why == "holder_loss" {
                if let Some(h) = hlg { self.hl_note(&t.mint, &h, false, true); }
                // --presend-live-holder-learn paper: the shadow's row c on this trigger will be added to its holders' ledger
                let keys: Vec<Pk> = self.hl_holders(&t.mint, &whale).into_iter().map(|h| h.0).collect();
                self.hl_paper_note(sig_s.clone(), keys, t.mint, t.t_rx);
            }
            if let (Some(v), true) = (&s1v, why.starts_with("s1_")) { self.s1_skip_note(&t.mint, &whale, v); }
            if why == "quiet3_a" {
                self.line(format!("  PRESEND LIVE QUIET3-A SKIP {} whale {} {:.1}% ({:.2} SOL) | trades in 120 s {}, whale's dumps {}", b58(&t.mint), &b58(&whale)[..8], pct,
                    t.sol as f64 / 1e9, n120.unwrap_or(0), whd.unwrap_or(0)));
            }
            // dip34 CR-EARNBACK (log-only): the shadow's row c on this trigger will be credited to the creator's paper column
            if why == "cr_loss" && self.cfg.cr_earn > 0.0 {
                if let Some(c) = self.det.creator_bal(&t.mint).map(|c| c.0) { self.ce_note(sig_s.clone(), c, t.mint, t.t_rx); }
            }
            if why == "cr_loss" || why == "cr_unfollowed" {
                self.line(format!("  PRESEND LIVE CREATOR SKIP ({why}) {} whale {} {:.1}% ({:.2} SOL) | creator {} history {}", b58(&t.mint), &b58(&whale)[..8], pct,
                    t.sol as f64 / 1e9, self.det.creator_bal(&t.mint).map(|c| b58(&c.0)[..8].to_string()).unwrap_or_default(), crj.as_ref().map(|j| j.to_string()).unwrap_or_default()));
            }
            if let Some(h) = blh.as_ref().filter(|_| why == "blocklist") {
                if let Some(b) = self.bl.as_mut() { b.skips += 1; }
                self.line(format!("  PRESEND LIVE BLOCKLIST SKIP {} whale {} {:.1}% | listed {} ({}, {:.2}%): {}", b58(&t.mint), &b58(&whale)[..8], pct, &b58(&h.0)[..8], h.1, h.2, h.3));
            }
            if why == "lone_whale" {
                self.line(format!("  PRESEND LIVE LONE-WHALE SKIP {} whale {} {:.1}% ({:.2} SOL) | buyers in the last {lw} slots: {}", b58(&t.mint), &b58(&whale)[..8], pct,
                    t.sol as f64 / 1e9, nb.unwrap_or(0)));
            }
            if why == "quiet" {
                let j = qj.as_ref().unwrap();
                self.line(format!("  PRESEND LIVE QUIET SKIP {} whale {} {:.1}% ({:.2} SOL) | since last trade {} slots, cohort holders {}, follower bots {}, whale's dumps drew {:.2} ({})",
                    b58(&t.mint), &b58(&whale)[..8], pct, t.sol as f64 / 1e9, j["since_last"], j["coh_hold"], j["fb_n"], j["wh_fol"].as_f64().unwrap_or(-1.0), j["wh_dumps"]));
            }
            // dip91 "rec_release" (one branch with it off): a create-slot window is kept while its slots may still be sent
            if why == "create_slot" && launch.is_some() && psrearm::launch_refusal(launch.as_ref(), self.allow_holder).is_none() && self.rec91_holding() {
                let wi = arbx::rectap::WinIn { ra: false, wh_ok: whg.is_some_and(|g| g.1.n >= self.bh90.rec.k.wh_need()), hist_ok: true };
                let en = ((t.a() + self.cfg.live_ms + self.cfg.window_slots as f64 * pl::SMS) / pl::SMS).floor() as u64;
                let win = ps91_rec::HWin::T2(Box::new(ps91_rec::HT2 { t: t.clone(), whale, pct, bal, age: age_slots, qkey, qj }));
                self.rec91_hold(t.mint, win, wi, t.s, t.vsol, (t.vsol, t.vtok, t.fr(), t.pos()), t.s + 1, en);
            }
            return;
        }
        let launch = launch.expect("checked");
        // dip46: a probe window on the token ends (the real window takes over; nothing without probe windows)
        self.p46_real_arm(&t.mint);
        // dip26: the T2 window takes the token over: its armed re-arm window is disarmed "superseded", its waiting ones end (nothing
        // without the re-arm)
        // dip90: a state arm's LIVE window on the token ends "superseded" (one branch until one armed a live window)
        if self.x90.any { self.x90_take_over(&t.mint); }
        if self.rm.is_some() { self.rearm_take_over(&t.mint); }
        // dip52: an armed PRE-DL7 window on the token ends "superseded" (nothing without the flag)
        self.pd7_take_over(&t.mint);
        // dip55: an armed MH1 window on the token ends "superseded" too (nothing without the interlock)
        self.mh1_take_over(&t.mint);
        // dip57: and an armed BT window
        self.bt_take_over(&t.mint);
        self.wf1l_take_over(&t.mint);
        self.mc68_take_over(&t.mint);
        self.mc3_take_over(&t.mint);
        // dip69: and an armed SCH window ("superseded": T2 wins)
        self.sch69_take_over(&t.mint);
        // dip71: and an armed LC window ("superseded": T2 wins)
        self.lc71_take_over(&t.mint);
        // dip78: and an MC2 PROBE window (a live MC2 window is in `armed`: this trigger was blocked_armed)
        self.mc2_take_over(&t.mint);
        self.launches.insert(t.mint, launch.clone());
        self.wid += 1;
        let id = self.wid;
        // the window's last slot on the block-position clock (the shadow's en0 = trigger + live_ms + W slots)
        let en_slot = ((t.a() + self.cfg.live_ms + self.cfg.window_slots as f64 * pl::SMS) / pl::SMS).floor() as u64;
        // dip43 B5 --presend-live-start-ms: the first try's offset (off: --presend-live-ms, dip42); the end slot above unchanged
        let st_ns = t_top.unwrap_or_else(arbx::fast::mono_ns) + (self.cfg.b43.start_ms.unwrap_or(self.cfg.live_ms) * 1e6) as u64;
        // dip91: a held window armed now is late already: its tries start at once, on the token's curve now
        let st_ns = if rel91.is_some() { arbx::fast::mono_ns() } else { st_ns };
        let slot_ns = arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000;
        // dip36 live gate: the window's verdict cell (shared with the FP thread; None without the log)
        let fpg = self.fp.as_ref().map(|_| Arc::new(pslog36::Gate::default()));
        // dip37: the window's fee arm, once, now (None with the A/B off)
        let fab = self.fab_assign(id);
        let sw = SWin { id, mint: t.mint, launch, st_ns, stop_ns: u64::MAX, en_slot, vsol: t.vsol, vtok: t.vtok, fr: t.fr(), pos: t.pos(), pace: pl::Pace::with_front(st_ns, self.cfg.k, slot_ns, self.cfg.d51.front_for(false)), n: 0, done: false,
            spend, rearm: false, ob6: ob6_pct(&self.det, self.cfg.ann || self.cfg.deep_drop > 0.0, &t.mint, &whale, &self.user),
            grd: grd_set(&self.det, self.cfg.ann, &t.mint, &self.user, t.s), fpg: fpg.clone(), fab, blk: self.bl_send_hit(&t.mint), bd: self.bd_snap(&t.mint), g43: self.g43_set(&t.mint), p46: None, rfl: Default::default(), rg: self.rg49_snap(&t.mint, wide.is_none()), pd7: None, mh1: None, bt: None, wf1: None };
        let sw = match &rel91 { Some(r) => SWin { vsol: r.2 .0, vtok: r.2 .1, fr: r.2 .2, pos: r.2 .3, ..sw }, None => sw };
        // dip91 (one branch with every rec key absent): the RECORD rules know the window before the sender can see it
        if self.bh90.rec.on && wide.is_none() { self.rec91_reg(id, false, t.mint, t.s, t.vsol, (t.s, t.vsol), whg.map(|g| g.1.n), true); }
        // dip98 (one branch without its keys): so does SIZE BY FLAGS
        if self.bh90.fs98.used && wide.is_none() { self.fs98_reg(id, false, t.mint); }
        // dip49b: a failed dev-age lookup: one more at the trigger; its error text for the window's summary (nothing with the gate off)
        if wide.is_none() { if let Some(r) = self.rg49.as_mut() { r.trigger(&t.mint); if let Some(e) = r.err_of(&t.mint) { psrival49::Rg49::note_err(&self.sh.rg, id, e); } } }
        self.sh.wins.lock().unwrap().push(sw);
        self.armed.insert(t.mint, id);
        self.f47_arm(id);
        // dip62f: a T2 window at a size that is not the start's keeps it (nothing without the "size_t2" key)
        if wide.is_none() { self.f47_t2_size(id, spend); }
        // dip75: the window's tier verdict, for its fill / realized records and the counters (nothing without "size_t2_tier")
        self.tr75_arm(id, false, tier75);
        // dip47 FUNDER-CLUSTER log (log only; nothing with it off)
        let _ = self.fu47_event(id, &t.mint, "arm", t.s);
        // dip47 (log only): the window's group at its arm (the first tries' state until the next trade; nothing with the flag off)
        if self.cfg.grpsign { self.g47_snap(id, &t.mint, t.pos(), t.s); }
        self.tapes.entry(t.mint).or_insert_with(|| (VecDeque::new(), 0)).0.push_back(t.clone());
        self.wins.insert(id, Win { id, mint: t.mint, whale, trig_slot: t.s, en_slot, armed_at: Instant::now(), stop_at: None, sent: 0, resolved: 0, unseen: 0,
            last_deadline: 0, disarmed: None, filled: false, checked: false, quiet: 0, qj: qj.clone(), qkey, q_others: None, dl: None, excl: Vec::new() });
        // dip20 QUIET: the trigger's stop watch knows its window now
        if let (Some(q), Some(k)) = (self.qt.as_mut(), qkey) {
            if let Some(w) = q.watch.get_mut(&t.mint).and_then(|v| v.iter_mut().find(|w| w.id == k)) { w.win = Some(id); }
        }
        if wide.is_none() { self.st.armed += 1; }
        let mut r = serde_json::json!({"ev": "presend_live_arm", "w": id, "trig": trig, "en_slot": en_slot, "k": self.cfg.k, "spend": spend, "drop": self.cfg.drop,
            "lim0": t.p() * (1.0 - self.cfg.drop), "dry": self.cfg.dry});
        // dip51: the dense front this window paces at (absent when off)
        if let Some((fs, fk)) = self.cfg.d51.front_for(false) { r["front"] = serde_json::json!([fs, fk]); }
        // dip75 (only with "size_t2_tier"): tier true|false ("spend" above = the window's size)
        if let Some((tr, _)) = tier75 { r["tier"] = tr.into(); }
        // dip48 fresh-holders skip (log mode / below the threshold): its verdict on the arm record; kept for the fill record
        if let Some(x) = fs48.as_ref() { let j = psctl47::fresh_json(x); r["fresh_skip"] = j.clone(); self.f47.fresh_w.insert(id, j); }
        // dip91 "t2_min_wh_n": log: a new whale's window says so
        if let Some((n, min, _)) = wn91 { r["rec_wh"] = serde_json::json!({"n": n, "min": min, "would_skip": true}); }
        // dip41: a wide window says so (its values kept for its fill / realized); a T2 arm carries the whale's dumper ledger values
        if let Some((k, v)) = wide { r["kind"] = k.key().into(); r[k.field()] = v.json(k); self.wd_armed(id, k, v); } else { self.wd_t2_fields(&mut r, &whale, t, age_slots); }
        // dip90 (only while "bn1" is log / live; after the window was handed to the sender): BOUNCER's ledger on the trigger whale ("bn1"; log
        // only), and its would-window on the token ends "superseded"
        if self.bn1.core.is_some() { self.bn1_note_t2(&mut r, &whale, t.s); self.bn1_superseded(&t.mint); }
        if self.sr1.core.is_some() { self.sr1_superseded(&t.mint); }
        if self.rec1.core.is_some() { self.rec1_superseded(&t.mint); }
        if let Some(j) = qj { r["quiet"] = j; r["quiet_skip"] = false.into(); }
        if let Some(v) = v2 { self.st.v2_arm[if v["skip"] == true { 0 } else { 1 }] += 1; r["v2"] = v; }
        // dip27: only when on (off: dip26's record)
        if let Some(n) = nb { r["nb"] = n.into(); }
        if let Some(a) = ann { r["ann"] = a; }
        if let Some(j) = crj { r["cr"] = j; }
        if let Some(f) = f3 { r["f3"] = f; }
        if let Some(g) = tags { r["tags"] = g; }
        // dip37: the window's fee arm and its values (only with the A/B on); the whale ledger's view (only with it on)
        self.fab_arm_rec(&mut r, fab);
        if let Some((_, h)) = &whg { pswh::wh_fields(&mut r, &self.cfg, &whale, h); }
        if wh_would { r["wh_would"] = true.into(); }
        if let Some(h) = &hlg { PsLive::hl_fields(&mut r, h); r["hl_would"] = true.into(); }
        if let Some((nd, mx)) = h2v { psh2::fields(&mut r, nd, mx, false, age_slots, self.cfg.spend); }
        // dip38 PSM12-S1 (log only): the verdict on the arm; the window keeps it for its fill / realize
        if let Some(v) = s1v { r["s1"] = v.json(self.cfg.s1_parts, self.s1_live(false), self.cfg.spend, t.vsol, t.p()); self.s1_arm(id, v); }
        // dip39 (only with the gate on): the depth at the trigger's slot (the first attempts' view)
        if let Some(j) = self.bd_json(&t.mint, t.s) { r["botdepth"] = j; }
        // dip42 (log-only; only with the flag on): the 2NUM family on the token at the trigger's slot
        if let Some(j) = self.f2_json(false, &t.mint, t.s) { r["fam2"] = j; }
        // dip43 (only with their flags / keys): the mint ledger, the fan-out flag, the gates in log mode; A5 the window's first holder set
        if let Some(v) = mlv { r["mint_ledger"] = PsLive::ml_json43(v); }
        if let Some(j) = self.fan_json43(&t.mint, None) { r["fanout"] = j; }
        if !would43.is_empty() { r["would43"] = would43.into(); }
        if self.cfg.c43.cascade { self.wset43(id, &t.mint); }
        // dip68 CROWDEXIT: the window's first set (nothing with it off)
        self.cx68_wset(id, &t.mint);
        // dip79 CROWDEXIT2: the window's first WIDE set (nothing with it off)
        self.cx2_wset(id, &t.mint);
        self.wh_arm(id, whale);
        self.hl_arm(id, &t.mint, &whale);
        if let Some(h) = &hlg { self.hl_note(&t.mint, h, false, false); }
        // dip34 (log-only): seen / eqgrp / q4 (each only with its flag)
        self.log34(&mut r, &t.mint, &whale, t.s, t.t_rx);
        // dip46 (only with --presend-live-filter-ab): the window's arms and the bypassed filters that would have blocked it
        if wide.is_none() && self.cfg.p46.ab_flag { self.ab46_trig(&mut r, None, &w46, Some(id), &t.mint); }
        // dip36 (log-only): FP-NOBOT's copy of the arm record (only with its flag)
        let fpr = self.fp.is_some().then(|| r.clone());
        self.rec(r);
        // dip35 (log-only): the fam holders read (nothing without its flag)
        self.fam_arm(id, t.mint, false, t.s);
        // dip38 (log-only): the anti-bait stage "arm" (nothing without its flags)
        self.l38_arm(id, t.mint, whale, false, t.s, t.t_rx);
        // dip36 (log-only): FP-NOBOT at the arm (its thread; nothing without the flag)
        if let Some(r) = fpr { self.fpnb_arm(id, false, t.mint, t, whale, t.s, Vec::new(), &r, en_slot, fpg); }
        self.line(format!("  PRESEND LIVE ARM w{id} {} whale {} {:.1}% ({:.2} SOL) age {} slots | until slot {en_slot} | {} attempts/slot, limit {:.2}x{}", b58(&t.mint),
            &b58(&whale)[..8], pct, t.sol as f64 / 1e9, age_slots, self.cfg.k, 1.0 - self.cfg.drop,
            wide.map(|(k, v)| format!(" [{}: {}/{} {}, {:.3} SOL]", k.key(), v.hits(k), v.n, if k == psdl::Kind::Wide { "dumped" } else { "sold fast" }, spend as f64 / 1e9)).unwrap_or_default()));
    }

    /// one of our attempts filled (its buy TradeEvent)
    fn fill(&mut self, t: &pl::Trade, fee: u64, reactive_on_mint: bool) {
        // dip99: a signature is booked ONCE, whatever the feeds do (r124, 5 Dec: the same landing booked twice = a sale of 2x the tokens). A
        // second copy leaves a line and a record, nothing else. Two different signatures that both fill go on as ever (merged below)
        if self.fills99.contains(&t.sig) {
            self.line(format!("  PRESEND LIVE FILL AGAIN {}: the same transaction delivered a second time (slot {}): booked once already", b58(&t.mint), t.s));
            self.rec(serde_json::json!({"ev": "presend_live_fill_again", "mint": b58(&t.mint), "sig": bs58::encode(&t.sig).into_string(), "slot": t.s, "idx": t.i, "t": t.t_rx}));
            return;
        }
        let w_fp = self.atts.get(&t.sig).map(|(a, _)| a.w);
        self.fill_inner(t, fee, reactive_on_mint);
        // dip38 (log-only): the anti-bait stage "fill" (the holders at our landing; the detector has not taken our buy yet)
        // dip57: never a BT fill (the anti-bait ledgers learn from T2 / re-arm fills only)
        // dip90: nor a state arm's fill (BOUNCER / SEER)
        let w_fp = w_fp.filter(|w| self.x90_arm_of(*w).is_none());
        if let (Some(w), true) = (w_fp.filter(|w| !self.bt_w(*w) && !self.wf1l_w(*w) && !self.pf1_w(*w)), self.l38_on()) { self.l38_fill(w, t.mint, t.s, t.t_rx); }
        // dip36 (log-only): FP-NOBOT's decided send (t = fill slot - 1) for this fill (nothing without the flag)
        if let (Some(w), true) = (w_fp.filter(|w| !self.mh1_w(*w) && !self.bt_w(*w) && !self.wf1l_w(*w) && !self.pf1_w(*w)), self.fp.is_some()) {
            let pid = self.pos.get(&t.mint).map(|p| p.pid);
            if let Some(f) = self.fp.as_ref() { f.send(pslog36::FpMsg::Fill { w, pid, mint: t.mint, slot: t.s }); }
        }
    }

    fn fill_inner(&mut self, t: &pl::Trade, fee: u64, reactive_on_mint: bool) {
        // dip43 A2: a fill a status read opened already (the feed was blind): its buy gets the feed's values, never a second open
        if self.fill_dedupe43(t, fee) { self.fills99.insert(t.sig); return; }
        let Some((att, done)) = self.atts.get_mut(&t.sig) else { return };
        let first = !*done;
        *done = true;
        self.fills99.insert(t.sig);
        let att = att.clone();
        // dip107: the fill came through a GBX copy: the run's GBX caps and its part of the record (everything else below is any fill's).
        // (review 3) Also when the tries' sweep closed the copy before the feed showed its fill: GBX's book counts each copy once
        if att.wst == ps105_gbx::WST { self.gbx_fill(&att, fee, t.s); }
        if first { self.resolve(&att, "ok"); }
        self.lands.push(Land { att: att.clone(), res: "ok".into(), err: String::new(), fee, slot: t.s, idx: Some(t.i as u64), t_rx: t.t_rx, at: Instant::now() });
        // dip55: an MH1 fill counts in MH1's own totals (never toward --presend-live-max-fills / the run's fill fees and tips)
        let mh = self.mh1_w(att.w);
        // dip57: a BT fill counts in its kind's own totals too; a fill of any other kind is told to the bt thread (the paper's `other_fill`)
        let btk = self.bt_kind(att.w);
        // dip62: a WF1 fill counts in WF1's own totals too
        let wfk = self.wf1l_w(att.w);
        // dip63 part 3: a PF1 fill counts in PF1's own totals too (its budget after the records below)
        let pfk = self.pf1_w(att.w);
        let own = mh || btk.is_some() || wfk || pfk;
        if self.bt.is_some() && btk.is_none() { self.bt_our_fill(&t.mint, t.s, att.w); }
        if !own {
        self.st.fills += 1;
        self.st.fee_fills += fee;
        self.st.tips += att.tip;
        }
        // dip37 (nothing with the fee A/B off)
        if let (Some(fs), Some(f)) = (self.fab.as_mut(), att.fa.as_ref()) { let c = fs.cell(f); c.fills += 1; c.fill_fee += fee; c.tips += att.tip; }
        // dip37 holder ledger: the holders at our landing join the window's keys (nothing with it off)
        // dip90: a state arm's fill (BOUNCER / SEER): its arm's own count; it does not teach the holder ledger
        let xfill = if self.x90.any { self.b93_fill(att.w, att.slot, &t.mint, (t.s, Some(t.i as u64))); self.x90_fill(att.w) } else { None };
        if self.cfg.hl_on() && !own && xfill.is_none() { let wh = self.wins.get(&att.w).map_or(self.user, |w| w.whale); self.hl_fill(att.w, &t.mint, &wh); }
        // dip26: a re-arm window's fill (its size; its records and lines say so; the re-arm's own count)
        let (rearm, spend) = (self.rearm_w(att.w), self.w_spend(att.w));
        // dip55: an MH1 try's size is its own (capped against the pool at its signing)
        let spend = if own { att.x46.spend } else { spend };
        // dip91 "rec_size_mult": the filling try's own spend (nothing without a bigger try signed in this window)
        let spend = if self.rec91_spend(att.w).is_some() { att.x46.spend } else { spend };
        if rearm && xfill.is_none() { if let Some(rm) = self.rm.as_mut() { rm.st.fills += 1; } *self.f47.rfills.entry(t.mint).or_default() += 1; }
        // a fill while its window was still armed, or a late one (an attempt in flight when the window ended)
        let window_open = self.wins.get(&att.w).is_some_and(|w| w.disarmed.is_none());
        if !window_open && !own { self.st.late_fills += 1; }
        let mh_fill = self.mh1_fill(&att, t, fee, window_open);
        let bt_fill = self.bt_fill(&att, t, fee, window_open);
        let wf_fill = self.wf1l_fill(&att, t, fee, window_open);
        let pf_fill = self.pf1_fill(&att, t, fee, window_open);
        // dip69: an SCH window's fill (its record part; its own count; it counts in the run's fills as T2's)
        let sch_fill = self.sch69_fill(&att, t, fee);
        // dip71: an LC window's fill (its record part: where it stands behind the leader's buy; it counts in the run's fills as T2's)
        let lc_fill = self.lc71_fill(&att, t, fee);
        if let Some(w) = self.wins.get_mut(&att.w) { w.filled = true; }
        self.disarm(att.w, "filled");
        // every fill created our token account (its NON-idempotent create passed): the ATA rent is in its cost
        let cost = spend + fee + att.tip + T22_ATA_RENT;
        let trig_slot = self.wins.get(&att.w).map(|w| w.trig_slot).unwrap_or(0);
        // dip19 (fix 2): a fill on a position whose exit has started (w51's attempt B): never merged into the sell under way
        let after_exit = self.pos.get(&t.mint).is_some_and(|p| p.round > 0);
        let mut rec = serde_json::json!({"ev": "presend_live_fill", "w": att.w, "n": att.n, "mint": b58(&t.mint), "sig": bs58::encode(&t.sig).into_string(), "slot": t.s, "idx": t.i,
            "t": t.t_rx, "tokens": t.tok, "sol_in": t.sol, "fee": fee, "tip": att.tip, "path": att.path, "client": att.client, "p_sign": att.p_sign, "lim": att.lim, "min_out": att.min_out,
            "p_entry_post": t.p(), "p_entry_pre": t.p_pre(), "slots_after_trigger": t.s.saturating_sub(trig_slot), "slots_after_send": t.s.saturating_sub(att.slot),
            "ms_send_to_rx": (t.t_rx as i64 - att.t_send as i64) as f64 / 1e6, "window_open": window_open, "reactive_on_mint": reactive_on_mint, "after_exit": after_exit});
        if rearm { rec["kind"] = "rearm".into(); rec["spend"] = spend.into(); }
        // dip90: a state arm's fill: the arm's part (its kind is written in rec())
        if let Some((a, j)) = &xfill { rec[ps90_x::KINDS[*a]] = j.clone(); }
        // dip62f: a T2 window armed at a size that is not the start's says its size (dipmon reads a fill's "spend")
        else if self.f47.ws.contains_key(&att.w) { rec["spend"] = spend.into(); }
        // dip75 size tiers (only a window armed while its arm's size key was set): the fill says its tier and its size
        if let Some(tr) = self.tr75_fill(att.w) { rec["tier"] = tr.into(); rec["spend"] = spend.into(); }
        // dip41: a wide window's fill (its size, the whale's ledger values at the arm)
        if let Some((k, v)) = self.wd_win(att.w) { rec["kind"] = k.key().into(); rec["spend"] = spend.into(); rec[k.field()] = v.json(k); }
        // dip52: a PRE-DL7 window's fill (its size, its holder)
        if let Some(j) = self.pd7_tag(att.w) { rec["kind"] = self.pd7_kind(att.w).into(); rec["spend"] = spend.into(); rec["predl7"] = j; }
        // dip62n: an HM1 window's fill counts to HM1's own budget (nothing for any other window)
        // dip62q: its record part (the read's class, the fallback account, the tier, was the holder's sale seen first); None before a dip62q key
        if let Some(j) = self.hm1_fill(att.w, t.s, t.i as u32) { rec["hm1"] = j; }
        // dip58: the PD7 group-risk gate's verdict at the window's last check (only with its flag)
        if let Some(j) = self.g58_fill(att.w) { rec["pd7_grp"] = j; }
        // dip62i: the filling try's PD7 rival verdict (only with the gate on)
        if let Some(v) = att.rv7 { rec["pd7_rival"] = v.json(); self.rv62_fill(att.w, &v); }
        // dip62l: a fill on a marked token says so (only with the filter on)
        if let Some(j) = self.tm62_fill(&att.mint) { rec["toolmark"] = j; }
        // dip55: an MH1 window's fill (its size, its armed slot, where it stands behind the crossing trade, who bought in between)
        if let Some(j) = mh_fill { rec["kind"] = "mh1".into(); rec["spend"] = spend.into(); rec["mh1"] = j; }
        // dip57: a BT window's fill (its size, its state, where it stands behind the crossing sell)
        if let Some((k, j)) = bt_fill { rec["kind"] = k.into(); rec["spend"] = spend.into(); rec["bt"] = j; }
        if let Some(j) = wf_fill { rec["kind"] = "wf1".into(); rec["spend"] = spend.into(); rec["wf1"] = j; }
        if let Some(j) = pf_fill { let k = self.pf1_kname(att.w); rec["kind"] = k.into(); rec["spend"] = spend.into(); rec[k] = j; }
        if let Some(j) = sch_fill { rec["kind"] = "sch".into(); rec["spend"] = spend.into(); rec["sch"] = j; }
        if let Some(j) = lc_fill { rec["kind"] = "lc".into(); rec["spend"] = spend.into(); rec["lc"] = j; }
        // dip38 PSM12-S1 (log only): the window's verdict at its arm (nothing with the log off)
        if let Some(j) = self.s1_fill(att.w, true) { rec["s1"] = j; }
        // dip39 (only with the gate on): the filling attempt's verdict at its send, the depth at the fill's slot
        if let Some(j) = self.bd_fill_json(att.bd, &t.mint, t.s) { rec["botdepth"] = j; }
        // dip42 (log-only; only with the flag on): the 2NUM family on the token before our fill (kept for the realized record)
        if btk.is_none() && !pfk { if let Some(j) = self.f2_fill_json(att.w, t) { rec["fam2"] = j; } }
        // dip37: the filling attempt's fee arm and values (only with the A/B on)
        if let Some(f) = &att.fa { f.put(&mut rec, att.tip); }
        // dip46: the window's A/B arms and the bypassed filters that would have blocked it (only with --presend-live-filter-ab)
        if let Some(j) = self.p46_fill_tag(&att) { rec["ab46"] = j; }
        // dip27 (log-only): the deeper-limit lead's would-skip (T2: another wallet >= 6% at signing and a drop < 15% from the signing
        // price to the price just before our buy) and the holders >= 2% at our landing with their hold clocks (the detector has not
        // taken our buy yet: the holders just before it)
        // dip28: the fill's try used the deeper limit (only with it on)
        if self.cfg.deep_drop > 0.0 { rec["deep"] = (att.ob6 >= DEEP_OB6).into(); }
        // dip57: the T2 annotations and their counters are not a BT fill's (its own story is in "bt" / presend_live_bt_cmp)
        if self.cfg.ann && btk.is_none() && !pfk {
            let depth = if att.p_sign > 0.0 { 1.0 - t.p_pre() / att.p_sign } else { 0.0 };
            let ctx85 = !rearm && att.ob6 >= 6.0 && depth < 0.15;
            if ctx85 { self.st.ann_ctx85 += 1; }
            // dip30: up to 12 holders (6 cut groups of 2-6% holders short: 62 of run 40's 290 fills had 6)
            let hc = self.det.holder_clocks(&t.mint, (0.02 * pl::SUPPLY) as i64, &self.user, t.s, 12);
            // dip28 (log-only): the SAFE sell-timer check's would-block: a holder >= 6% (the whale too) still holding at our landing whose
            // hold clock gives a first sell within 3 slots a hazard >= 0.3 with >= 5 holds at risk (TIMING a2 X6 t0.3)
            let st = hc.iter().any(|h| h.bal as f64 >= 0.06 * pl::SUPPLY && h.risk >= 5 && h.hz3 >= 0.3);
            if st { self.st.ann_st += 1; }
            // dip30 GROUP RISK (log-only; owner 10-30 ~23:55 PKT): the safe check's per-holder test (>= 5 holds at risk, hz3 >= 0.3) on
            // holders of ANY size (>= 2%) still holding at our landing, their holdings summed >= 6% (replay 20 runs: +4.27 SOL, 15/20 runs)
            let grp: Vec<&pl::HolderClock> = hc.iter().filter(|h| h.risk >= 5 && h.hz3 >= 0.3).collect();
            let grp_pct: f64 = grp.iter().map(|h| h.bal as f64 / pl::SUPPLY * 100.0).sum();
            let grp_block = grp_pct >= 6.0;
            if grp_block { self.st.ann_grp += 1; }
            // dip30 LANDING GUARD (log-only): the set chosen at this fill's signing, their holdings NOW (our landing, before our buy) summed
            let gl: Vec<(Pk, i64, i64)> = att.grd.w[..att.grd.n as usize].iter().map(|(w, b)| (*w, *b, self.det.bal(&t.mint, w))).collect();
            let gd_pct: f64 = gl.iter().map(|(_, _, b)| *b as f64 / pl::SUPPLY * 100.0).sum();
            let gd_block = gd_pct >= GRD_PCT;
            if gd_block { self.st.ann_guard += 1; }
            // dip29: one plain line per fill with what every filter / log-only rule said
            let due: Vec<String> = hc.iter().filter(|h| h.bal as f64 >= 0.06 * pl::SUPPLY && h.risk >= 5 && h.hz3 >= 0.3).map(|h| format!("{} {:.1}% hz {:.2}", &b58(&h.w)[..8], h.bal as f64 / pl::SUPPLY * 100.0, h.hz3)).collect();
            self.line(format!("  PRESEND LIVE FLAGS w{} {}: dip {:.1}% | other holder {:.1}% -> deeper limit {} | safe sell timer {} | group risk {} | landing guard {}{}", att.w, b58(&t.mint), depth * 100.0, att.ob6,
                if self.cfg.deep_drop > 0.0 { if att.ob6 >= DEEP_OB6 { "USED" } else { "not needed" } } else if ctx85 { "WOULD SKIP (log)" } else { "no" },
                if st { format!("WOULD BLOCK (log): {}", due.join(", ")) } else { "no".to_string() },
                if grp_block { format!("WOULD BLOCK (log): {:.1}% = {}", grp_pct, grp.iter().map(|h| format!("{} {:.1}%", &b58(&h.w)[..8], h.bal as f64 / pl::SUPPLY * 100.0)).collect::<Vec<_>>().join(" + ")) }
                else { format!("no ({grp_pct:.1}%)") },
                if gd_block { format!("WOULD BLOCK (log): {:.1}% still held by {}", gd_pct, gl.iter().map(|(w, s, b)| format!("{} {:.1}->{:.1}%", &b58(w)[..8], *s as f64 / pl::SUPPLY * 100.0, *b as f64 / pl::SUPPLY * 100.0)).collect::<Vec<_>>().join(", ")) }
                else { format!("no ({} wallets, {gd_pct:.1}%)", gl.len()) }, if rearm { self.re_tag(att.w) } else { "" }));
            rec["ann"] = serde_json::json!({"ob6": att.ob6, "depth": depth, "ctx85": ctx85, "st_block": st, "grp_block": grp_block, "grp_pct": grp_pct,
                "guard": {"block": gd_block, "pct": gd_pct, "set": gl.iter().map(|(w, s, b)| serde_json::json!({"w": b58(w), "sign_pct": *s as f64 / pl::SUPPLY * 100.0, "land_pct": *b as f64 / pl::SUPPLY * 100.0})).collect::<Vec<_>>()},
                "holders": hc.iter().map(|h| serde_json::json!({"w": b58(&h.w),
                "pct": h.bal as f64 / pl::SUPPLY * 100.0, "age": h.age, "n": h.n, "p25": h.p25, "p50": h.p50, "p75": h.p75, "h3": h.h3, "risk": h.risk, "hz3": h.hz3})).collect::<Vec<_>>()});
        }
        // dip34 (--presend-live-eqgrp-log, log-only): equal-size holder groups at our landing (the window's whale / dumper out)
        if self.cfg.eqgrp_log && btk.is_none() && !pfk {
            let wh = self.wins.get(&att.w).map_or(self.user, |w| w.whale);
            self.eqgrp_fill(&mut rec, &t.mint, &wh);
        }
        // dip43 (each only with its flag): A5 cascade, A6 mint ledger, A4 fan-out, A10 shadows, A7 the exit shadow's start
        // dip57: none of them for a BT fill (the mint ledger, the shadows' counts and the exit shadow are T2 / re-arm inputs)
        if btk.is_none() && !pfk { self.fill43(&mut rec, &att, t); }
        // dip65 (only with its keys): rule B's small_floor (a T2 / re-arm fill with a cascade verdict), a re-arm fill's rule A verdict at its arm
        self.rg65_fill(&mut rec, att.w, rearm);
        // dip89: a re-arm fill carries its window's BUNDLEBAIT verdicts (nothing with both rules off)
        self.bb89_fill(&mut rec, att.w, rearm);
        // dip68 CROWDEXIT: the filling T2 / re-arm try's verdict at our buy's position (nothing with it off)
        if btk.is_none() && !pfk { self.cx68_fill(&mut rec, &att, &t.mint); }
        // dip79: CROWDEXIT2's verdict next to it; the filling try's "alt" mark (nothing with their keys off)
        if btk.is_none() && !pfk { self.cx2_fill(&mut rec, &att, &t.mint); self.alt79_fill(&mut rec, &att.sig); }
        // dip47 (log only): the filling try's group at its signing (nothing with the flag off)
        if btk.is_none() && !pfk { if let Some(j) = self.g47_fill(&att) { rec["grpsign"] = j; } }
        // dip47: the filling re-arm try's fleet verdict (only with the rule on)
        if let Some(v) = att.rf { rec["rearm_fleet"] = v.json(); }
        // dip49: the filling T2 try's rival-gate verdict (only with the gate on)
        if let Some(v) = att.rg { rec["rival_gate"] = v.json(); self.rg49_fill(att.w, &v); }
        // dip48: the window's fresh-holders verdict at its arm (only with the skip's flag)
        if let Some(j) = self.f47.fresh_w.get(&att.w) { rec["fresh_skip"] = j.clone(); }
        // dip47 FUNDER-CLUSTER log (log only; nothing with it off)
        if btk.is_none() && !pfk { if let Some(j) = self.fu47_event(att.w, &t.mint, "fill", t.s) { rec["funder"] = j; } }
        // dip48 FOLLOWER-FLOW log (log only; nothing with it off)
        if btk.is_none() && !pfk { self.fl48_fill(att.w, t); }
        // dip63: every fill's tx_behind / trigger; a profile try's fields
        self.fill63(&mut rec, &att, t);
        // dip90 part 4 ("behind_tag": on; every arm): what our buy landed behind (one big sell or a run of small ones; log only)
        if self.bh90.on || (self.bh90.force && self.x90_arm_of(att.w).is_some_and(|a| a != ps90_x::BN1)) { self.bh90_fill(&mut rec, t); }
        self.rec(rec);
        let sig = bs58::encode(&t.sig).into_string();
        let buy = Buy { sig: sig.clone(), w: att.w, slot: t.s, idx: t.i as u64, t_rx: t.t_rx, tokens: t.tok, sol_in: t.sol, fee, tip: att.tip, cost, round: 0, via: "feed" };
        // dip19: the run's end reads this mint's account (fix 4); our account of it exists now (fix 1)
        let e = self.ends.entry(t.mint).or_default(); *e = (*e).max(t.s);
        self.ata_held(t.mint, t.s);
        // (pid, round, a read's estimated buy replaced) of a fill after the exit
        let mut late: Option<(u64, u32, bool)> = None;
        match self.pos.get_mut(&t.mint) {
            Some(p) if p.round == 0 => {
                // a second fill before the position's exit (the ATA guard should make this impossible): sold with it, in its first round
                p.tokens += t.tok; p.merged += 1; p.acct.add(cost); p.buys.push(buy);
                self.line(format!("  PRESEND LIVE FILL MERGED w{} {}: a second fill on a held token before its exit (+{} tokens; sold with it)", att.w, b58(&t.mint), t.tok));
            }
            Some(p) => {
                // dip19 (fix 2): its exit has started. NOT merged into the sell under way (that sell knows only its own tokens and its
                // confirmed-0 read can come before this landing: w51). This buy waits for the position's next sell round: its own sell
                // once the round under way finishes (a buy that landed before that round's confirmed-0 read is sold with it)
                // A recovery position's estimated buy (the balance a read found before the feed showed its fill): this fill is it
                let est = p.buys.iter().position(|b| b.sig.is_empty() && b.via == "rpc_read" && t.s <= b.slot);
                match est {
                    Some(i) => {
                        let old = p.buys[i].cost;
                        if cost > old { p.acct.add(cost - old); }
                        let b = &mut p.buys[i];
                        b.sig = sig.clone(); b.fee = fee; b.tip = att.tip; b.sol_in = t.sol; b.cost = b.cost.max(cost); b.via = "rpc_read+feed";
                    }
                    None => { p.late += 1; p.acct.add(cost); p.buys.push(buy); }
                }
                late = Some((p.pid, p.round, est.is_some()));
            }
            None => {
                // dip19: without the launch accounts (never expected: kept while the mint is ours) the accounts are derived from the
                // mint and resolved from its create tx before the sell (dip18: "SELL BY HAND")
                let (launch, derived) = match self.launches.get(&t.mint).cloned() { Some(l) => (l, false), None => (snipe_build::launch_from_target(t.mint, t.mint), true) };
                self.pid += 1;
                let acct = PsAcct::open(t.mint, cost, t.s);
                self.pos.insert(t.mint, PPos { pid: self.pid, w: att.w, mint: t.mint, launch, derived, buys: vec![buy], land: (t.s, t.i as u64, t.t_rx), tokens: t.tok, spend,
                    att: Some(att.clone()), exit: None, sell_lands: Vec::new(), sells: Vec::new(), round: 0, selling: false, opened: Instant::now(), acct, merged: 0, late: 0, via: "feed",
                    rearm });
                self.f47_pos_open(self.pid);
                // dip55: an MH1 position never pauses the other kinds' tries (its own cap counts it)
                // dip57: nor a BT position
                if mh { self.mh1_pos_sync(); } else if btk.is_some() { self.bt_pos_sync(); } else if wfk { self.wf1l_pos_sync(); } else if pfk { self.pf1_pos_sync(); } else { self.sh.pause_pos.store(true, Ordering::Relaxed); }
                self.tapes.entry(t.mint).or_insert_with(|| (VecDeque::new(), 0));
            }
        }
        if let Some((pid, round, matched)) = late {
            self.st.after_exit += 1;
            self.line(format!("  PRESEND LIVE FILL AFTER THE EXIT w{} {}: +{} tokens on a token whose sell (round {round}) is under way: NOT merged into it; {}", att.w, b58(&t.mint), t.tok,
                if matched { "it is the balance a read found (its recovery sell covers it)".to_string() } else { format!("its own sell (round {}) when that one finishes", round + 1) }));
            let mut r = serde_json::json!({"ev": "presend_live_late_fill", "w": att.w, "pid": pid, "round": round, "mint": b58(&t.mint), "sig": sig, "slot": t.s, "idx": t.i, "tokens": t.tok,
                "sol_in": t.sol, "fee": fee, "tip": att.tip, "matched_read": matched});
            if rearm { r["kind"] = "rearm".into(); }
            if self.sch69_w(att.w) { r["kind"] = "sch".into(); }
            if self.lc71_w(att.w) { r["kind"] = "lc".into(); }
            self.rec(r);
            self.alert(arbx::alerts::Level::Warning, "dip_presend_late_fill", &b58(&t.mint), "⚠️", "PRESEND LIVE: a fill after the exit (its own sell next)", arbx::alerts::format::Body::new()
                .raw(format!("mint {}", tg::mint_link(&t.mint))).kv("tokens", t.tok.to_string()).kv("window", format!("w{}", att.w)).txt("not merged into the sell under way: sold by the next round"));
        }
        self.line(format!("  PRESEND LIVE FILL w{} {} {:.3} SOL -> {} tokens | slot {} (+{} after the send, {:.0} ms send->seen) | path {} ({}) | fills {}/{}{}", att.w, b58(&t.mint),
            t.sol as f64 / 1e9, t.tok, t.s, t.s.saturating_sub(att.slot), (t.t_rx as i64 - att.t_send as i64) as f64 / 1e6, att.path, att.client, if mh { self.mh1.as_ref().and_then(|d| d.lv.as_ref()).map_or(0, |l| l.fills()) } else if let Some(k) = btk { self.bt.as_ref().map_or(0, |d| d.fills((k == "bt2") as usize)) } else { self.st.fills },
            if mh { self.mh1.as_ref().and_then(|d| d.lv.as_ref()).map_or(0, |l| l.v.max_fills) } else if btk.is_some() { self.bt.as_ref().map_or(0, |d| d.v.max_fills) } else { self.cfg.max_fills },
            if rearm { self.re_tag(att.w).to_string() } else if mh { " [mh1]".to_string() } else if let Some(k) = btk { format!(" [{k}]") } else if pfk { format!(" [{}]", self.pf1_kname(att.w)) } else if self.sch69_w(att.w) { " [sch]".to_string() } else if self.lc71_w(att.w) { " [lc]".to_string() } else { String::new() }));
        // dip90: a state arm's fill: its budgets (nothing for any other window)
        if let Some((a, _)) = xfill { self.x90_budget(a); }
        if mh { self.mh1_budget_check(); return; }
        if btk.is_some() { self.bt_budget_check(); return; }
        if wfk { self.wf1l_budget_check(); return; }
        if pfk { if self.pf1_ks(att.w) { self.kes_fill_budget(); } else if self.pf1_l1(att.w) { self.lc1_fill_budget(); } else if self.pf1_m2(att.w) { self.mc2_fill_budget(); } else if self.mc68_w(att.w) { self.mc68_fill_budget(); } else if self.mc3_w(att.w) { self.mc3_fill_budget(); } else { self.pf1_fill_budget(); } return; }
        // dip69: an SCH fill: its budgets / stops (nothing for any other window)
        if self.sch69_w(att.w) { self.sch69_fill_done(); }
        // dip71: an LC fill: its budgets / stops (nothing for any other window)
        if self.lc71_w(att.w) { self.lc71_fill_done(); }
        if self.cfg.max_fills > 0 && self.st.fills >= self.cfg.max_fills { self.stop("max_fills"); }
    }

    /// dip19 (fix 1): our token account of `mint` exists and a position (or its UNSOLD retry) holds it; a read of it must reach `slot`
    fn ata_held(&mut self, mint: Pk, slot: u64) {
        let a = self.atas.entry(mint).or_insert(Ata { st: AtaSt::Held, not_before: None, min_slot: 0, reads: 0, closes: 0 });
        a.st = AtaSt::Held;
        a.not_before = None;
        a.min_slot = a.min_slot.max(slot);
    }

    /// sell a pre-send position (the dip engine's sell loop): its exit decision, then its first sell round
    fn exit(&mut self, mint: &Pk, why: &'static str, slot: u64, val: f64, t: u64) {
        // dip82: a KESTREL position (its window id, looked up before the position is borrowed)
        let ksk = self.pos.get(mint).is_some_and(|p| self.kes_w(p.w));
        // dip90: a state arm's position (BOUNCER / SEER): its line's tail, its arm's exit count (looked up before the position is borrowed)
        let retag = self.pos.get(mint).map_or(" [rearm]", |p| self.re_tag(p.w));
        if self.x90.any { if let Some(w) = self.pos.get(mint).filter(|p| p.exit.is_none()).map(|p| p.w) { self.x90_exit_note(w, why); } }
        let Some(p) = self.pos.get_mut(mint) else { return };
        if p.exit.is_some() { return; }
        p.exit = Some((why, slot, val, t));
        self.st.exits += 1;
        let mut r = serde_json::json!({"ev": "presend_live_exit", "w": p.w, "mint": b58(mint), "why": why, "slot": slot, "value": if val.is_nan() { serde_json::Value::Null } else { serde_json::json!(val) },
            "t": t, "slots_held": slot as i64 - p.land.0 as i64, "pid": p.pid, "round": 1, "tokens": p.tokens});
        // dip26: a re-arm position's exit says so (the line's end: its prefix unchanged)
        if p.rearm { r["kind"] = "rearm".into(); if let Some(x) = self.d62f.px.get(&p.pid) { r["rearm_exit"] = x.json(); } /* dip62f: its own exit (null = the run's), only when one was set at its opening */ }
        else if self.pd7.as_ref().is_some_and(|d| d.is_win(p.w)) { r["kind"] = arbx::predl7::KINDS[self.pd7.as_ref().map_or(0, |d| d.var_of(p.w)) as usize].into(); }
        // dip55: an MH1 position's exit says so; its sell is the plain sell round (never a lots exit / a cheap timer sell arm)
        let mh = self.mh1.as_ref().and_then(|d| d.lv.as_ref()).is_some_and(|l| l.is_win(p.w));
        if mh { r["kind"] = "mh1".into(); }
        // dip57: a BT position's exit says so; its sell is the plain sell round too
        let btk = self.bt.as_ref().and_then(|d| d.kind_of(p.w));
        if let Some(k) = btk { r["kind"] = k.into(); }
        // dip62: a WF1 position's exit says so; its sell is the plain sell round too
        let wfk = self.wf1l.as_ref().is_some_and(|l| l.is_win(p.w));
        if wfk { r["kind"] = "wf1".into(); }
        // dip63 part 3: a PF1 position's exit says so; its sell is the plain sell round
        let pfk = self.pf1.is_win(p.w);
        let m1k = !self.mc68.live.is_empty() && self.mc68.live.contains_key(&p.w);
        let m3k = pfk && !self.mc3.live.is_empty() && self.mc3.live.contains_key(&p.w);
        let m2k = pfk && !self.mc2.live.is_empty() && self.mc2.live.contains_key(&p.w);
        let l1k = pfk && !self.lc1.lw.is_empty() && self.lc1.lw.contains_key(&p.w);
        let ksk = pfk && ksk;
        if pfk { r["kind"] = (if ksk { "kestrel" } else if l1k { "lc1" } else if m2k { "mc2" } else if m1k { "mc1" } else if m3k { "mc3" } else { "pf1" }).into(); }
        // dip69: an SCH position's exit says so (its exit is T2's)
        let schk = self.sch69.is_w(p.w);
        if schk { r["kind"] = "sch".into(); }
        // dip71: an LC position's exit says so (its exit is its own slot timer)
        let lck = self.lc71.is_w(p.w);
        if lck { r["kind"] = "lc".into(); }
        let (pid, pw, held) = (p.pid, p.w, slot as i64 - p.land.0 as i64);
        let l = format!("  PRESEND LIVE EXIT {} {why} slot {slot} (held {} slots){}{}", b58(mint), slot as i64 - p.land.0 as i64, if val.is_nan() { String::new() } else { format!(" value x{val:.3}") },
            if p.rearm { retag.to_string() } else if mh { " [mh1]".to_string() } else if let Some(k) = btk { format!(" [{k}]") } else if wfk { " [wf1]".to_string() } else if pfk { (if ksk { " [kestrel]" } else if l1k { " [lc1]" } else if m2k { " [mc2]" } else if m1k { " [mc1]" } else if m3k { " [mc3]" } else { " [pf1]" }).to_string() } else if schk { " [sch]".to_string() } else if lck { " [lc]".to_string() } else { String::new() });
        if mh { self.mh1_exit_note(pw, why, slot, val, held); }
        if schk { self.sch69_exit_note(pw, why); }
        if lck { self.lc71_exit_note(pw, why); }
        if btk.is_some() { self.bt_exit_note(pw, why, slot, val, held); }
        if wfk { self.wf1l_exit_note(pw, why, slot, val, held); }
        if pfk { self.pf1_exit_note(pw, why); }
        // dip73: the position's sell profile, decided before its first sell round (nothing without a dip73 key)
        self.ps73_exit(pid, slot, &mut r);
        // dip94 "fd_sell_tip": after the sell profile (nothing without a key of it)
        self.fd94_exit(pid, slot, &mut r);
        // dip43 B3 / B4: lot 1 of a two-lot exit / a cheap timer sell (false with their flags off: dip42's sell_round)
        if mh { let x = self.mh1_sell_x(); self.sell_round_x(mint, x); } else if btk.is_some() { let x = self.bt_sell_x(); self.sell_round_x(mint, x); } else if wfk { let x = self.wf1l_sell_x(); self.sell_round_x(mint, x); } else if pfk { match self.mc68_sell_x(pw).or_else(|| self.mc3_sell_x(pw)) { Some(x) => self.sell_round_x(mint, Some(x)), None => self.sell_round(mint) } } else if !self.b43_exit(mint, why, slot, &mut r) { self.sell_round(mint); }
        // dip55: the decision for the sell landing stats; the record's "sell_tip" (nothing without the sell flags)
        if self.ss55.is_some() { let kind = if mh { "mh1" } else if let Some(k) = btk { k } else if pfk { "pf1" } else if schk { "sch" } else if lck { "lc" } else if self.rearm_w(pw) { "rearm" } else if self.pd7_w(pw) { self.pd7_kind(pw) } else { "t2" }; self.ss55_exit(pid, pw, kind, why, slot, t, &mut r); }
        self.rec(r);
        self.line(l);
        // dip43 A7 (shadow exit on): the real exit and the stop shadow
        if btk.is_none() && !pfk { self.exit43(mint, why, slot, val, t, pid); }
    }

    /// dip19 (fix 1/2): the position's next sell round: every buy no round covers yet, sold as one (exact tokens; confirmed reads from
    /// the latest of their landings), the token account KEPT OPEN (the attempts' guard). Every round sends at once from its decision
    /// (no RPC first: M4-1): a buy left for a follow-up round landed after the previous round's last confirmed read, so that round
    /// never saw (nor sold) its tokens
    fn sell_round(&mut self, mint: &Pk) { self.sell_round_x(mint, None) }

    /// `sell_round` with dip43's per-exit sell options (`x` None: dip42's round)
    fn sell_round_x(&mut self, mint: &Pk, x: Option<SellX>) {
        let Some(p) = self.pos.get_mut(mint) else { return };
        p.round += 1;
        let round = p.round;
        let (mut tokens, mut land) = (0u64, 0u64);
        for b in p.buys.iter_mut().filter(|b| b.round == 0) { b.round = round; tokens += b.tokens; land = land.max(b.slot); }
        p.selling = true;
        let (pid, launch, derived) = (p.pid, p.launch.clone(), p.derived);
        // dip55: this position's sell-tip arm (None with the feature off / in the base arm)
        let tip55 = self.ss55_tip(pid);
        // dip73: the position's sell profile (None without one: dip72's sell)
        let sx73 = self.ps73.sx(pid);
        let c = Cmd::Sell { mint: *mint, pid, round, launch, derived, known: (tokens > 0).then_some(tokens), guess: tokens, land_slot: land,
            read_first: false, keep_ata: true, x43: x, tip55, sx73, fd94: self.bh90.fd94.sx(pid, round) };
        self.exec(c);
    }

    /// a message back from a sell round / a token-account read / a close (`reactive_open`: the reactive bot holds this mint)
    pub fn on_msg(&mut self, m: PsMsg, reactive_open: &dyn Fn(&Pk) -> bool) {
        let with_cv = |m: &Pk| reactive_open(m) || ps130_cvlock::has(m); let reactive_open: &dyn Fn(&Pk) -> bool = &with_cv;
        match m {
            PsMsg::Sold(mint, pid, round, out) => self.on_sold(mint, pid, round, out),
            PsMsg::Read(mint, why, min_slot, n, crate::Tok::Unknown) => {
                // dip19: UNREADABLE is never read as 0: the read again, 2 .. 10 s later; the run's end reads the mint too
                self.st.unreadable += 1;
                let e = self.ends.entry(mint).or_default(); *e = (*e).max(min_slot);
                if n == 1 || n % 10 == 0 {
                    self.line(format!("  PRESEND LIVE READ {} ({why:?}): token account UNREADABLE ({n} confirmed read round(s) failed): retrying, never read as 0", b58(&mint)));
                }
                let at = Instant::now() + Duration::from_secs((2 * n as u64).min(10));
                match why {
                    // still a check under way (`checks` unchanged): its answer may open a position
                    Why::Window(_) => self.retry.push((at, Cmd::Read { mint, min_slot, why, n })),
                    Why::Close => {
                        self.checks = self.checks.saturating_sub(1);
                        if let Some(a) = self.atas.get_mut(&mint) { if a.st == AtaSt::Busy { a.st = AtaSt::Idle; a.not_before = Some(at); } }
                    }
                }
            }
            PsMsg::Read(mint, why, _, _, t) => {
                self.checks = self.checks.saturating_sub(1);
                match why {
                    Why::Window(w) => { self.reading.remove(&mint); self.on_window_read(mint, w, t, reactive_open) }
                    Why::Close => self.on_close_read(mint, t, reactive_open),
                }
            }
            PsMsg::Closed(mint, sig, slot, err) => self.on_closed(mint, sig, slot, err),
            PsMsg::Fam(r) => self.fam_done(*r),
            PsMsg::Largest(r) => self.largest_done(*r),
            PsMsg::Fund(o) => self.l38_fund(*o),
            PsMsg::Status(r) => self.on_status43(*r),
            PsMsg::Setup63(sig, r) => self.setup_polled63(sig, r),
            PsMsg::Kes(o) => self.kes_msg(*o),
            PsMsg::UnsoldDone(mint, sold) => {
                // the background retry ended: sold = an empty account (closed later, as any), else (given up at the run's end) left to the end check
                if self.pos.contains_key(&mint) { return; }
                if let Some(a) = self.atas.get_mut(&mint) { if a.st == AtaSt::Held { a.st = if sold { AtaSt::Idle } else { AtaSt::GaveUp }; } }
            }
        }
    }

    /// dip19 (fix 2): a sell round of position `pid` finished
    fn on_sold(&mut self, mint: Pk, pid: u64, round: u32, out: SellOut) {
        // dip43 B3: a lots exit's answers (lot 1's / lot 2's while lot 1's loop runs) are taken there; nothing without a lots exit under way
        let (round, out) = if self.b43.lots.is_empty() { (round, out) } else { match self.b43_sold(mint, pid, round, out) { Some(x) => x, None => return } };
        let Some(p) = self.pos.get_mut(&mint).filter(|p| p.pid == pid && p.round == round && p.selling) else {
            // never expected (one sell per position at a time, rounds in order): recorded, nothing changes
            self.rec(serde_json::json!({"ev": "presend_live_sold_stale", "mint": b58(&mint), "pid": pid, "round": round, "sold_at": out.sold_at, "sell_sigs": out.sigs}));
            return;
        };
        p.selling = false;
        p.sells.extend(out.sigs.iter().cloned());
        // dip26: a re-arm position's follow-up exit says so
        let rearm = p.rearm;
        let mut next: Option<(u32, u64, u64, u64)> = None;
        match out.sold_at {
            Some(c) => {
                // this round's buys are sold, and so is a buy no round covered yet that landed at or before this confirmed-0 read (the
                // sell loop sells the confirmed balance until it reads 0)
                let mut part = 0;
                for b in p.buys.iter_mut() {
                    if b.round == 0 && b.slot <= c { b.round = round; }
                    if b.round == round { part += b.cost; }
                }
                let (n, toks) = p.buys.iter().filter(|b| b.round == 0).fold((0u32, 0u64), |a, b| (a.0 + 1, a.1 + b.tokens));
                if n > 0 {
                    // buys that landed after it (w51's B): the position's next round, their own sell; this round's part is no longer open
                    p.acct.sold_part(part, c);
                    next = Some((n, toks, c, p.w));
                } else {
                    p.acct.sold(c);
                }
            }
            None => {
                // UNSOLD: the background retry sells the confirmed balance (every buy)
                for b in p.buys.iter_mut().filter(|b| b.round == 0) { b.round = round; }
                self.st.unsold += 1;
            }
        }
        if let Some((n, toks, c, w)) = next {
            self.st.follow_ups += 1;
            let mut r = serde_json::json!({"ev": "presend_live_exit", "w": w, "mint": b58(&mint), "why": "follow-up", "slot": self.sh.slot.load(Ordering::Relaxed), "value": null,
                "t": arbx::feeds::clock::now_ns(), "pid": pid, "round": round + 1, "tokens": toks, "buys": n, "after_sold_at": c});
            if rearm { r["kind"] = "rearm".into(); }
            self.rec(r);
            self.line(format!("  PRESEND LIVE FOLLOW-UP SELL {}: round {round} sold (a confirmed 0 at slot {c}); {n} buy(s) landed after it ({toks} tokens): round {}, its own sell",
                b58(&mint), round + 1));
            self.sell_round(&mint);
            return;
        }
        let p = self.pos.remove(&mint).expect("checked above");
        self.close_pos(p, out);
    }

    /// the position is done (every buy sold, or UNSOLD): its record (every buy, every sell), its token account's next state, its realized P&L
    fn close_pos(&mut self, p: PPos, out: SellOut) {
        let mint = p.mint;
        // dip55: the position's sell stat record (nothing without the sell flags)
        self.ss55_close(&p, &out);
        // dip55: MH1 positions are not in the one-position pause (without the interlock: !self.pos.is_empty(), dip54)
        self.sh.pause_pos.store(self.mh1_other_pos_open(), Ordering::Relaxed);
        let mh = self.mh1_w(p.w);
        // dip57: a BT position's close goes to its kind's own counts
        let btk = self.bt_kind(p.w);
        let wfk = self.wf1l_w(p.w);
        let pfk = self.pf1_w(p.w);
        if !mh && btk.is_none() && !wfk && !pfk { self.st.closed += 1; }
        // dip26: the re-arm's own count
        let sold = out.sold_at.is_some();
        // dip90: a state arm's position: its arm's own count (never the re-arm's)
        let xk = self.x90.any && self.x90_closed(p.w, sold);
        if p.rearm && !xk { if let Some(rm) = self.rm.as_mut() { rm.st.closed += 1; } }
        self.free_at.insert(mint, Instant::now() + Duration::from_millis(MARGIN_MS));
        // dip19 (fix 1): the account stays open (every pre-send sell keeps it): closed once no attempt can land (tick); an UNSOLD
        // position's background retry holds it
        let last = p.buys.iter().map(|b| b.slot).max().unwrap_or(p.land.0).max(out.sold_at.unwrap_or(0));
        if sold {
            let a = self.atas.entry(mint).or_insert(Ata { st: AtaSt::Idle, not_before: None, min_slot: 0, reads: 0, closes: 0 });
            a.st = AtaSt::Idle; a.not_before = None; a.min_slot = a.min_slot.max(last);
        } else { self.ata_held(mint, last); }
        let (why, xslot, xval, _) = p.exit.unwrap_or(("?", 0, f64::NAN, 0));
        let feed_pnl = p.curve_pnl();
        let r = serde_json::json!({"ev": "presend_live_close", "w": p.w, "pid": p.pid, "mint": b58(&mint), "result": if sold { "sold" } else { "UNSOLD" }, "buy_sig": p.buy_sig(),
            "buy_sigs": p.buys.iter().map(|b| b.sig.clone()).collect::<Vec<_>>(), "buys": p.buys_json(), "land": [p.land.0, p.land.1, p.land.2],
            "exit_why": why, "exit_slot": xslot, "exit_value": if xval.is_nan() { serde_json::Value::Null } else { serde_json::json!(xval) }, "sell_land": p.sell_lands.last(),
            "sell_lands": p.sell_lands, "sell_sigs": p.sells, "rounds": p.round, "sol_in_curve": p.sol_in(), "sol_out_curve": (!p.sell_lands.is_empty()).then(|| p.sol_out()), "curve_pnl": feed_pnl,
            "tokens": p.tokens_all(), "fee": p.fees(), "tips": p.tips(), "spend": p.spend, "path": p.att.as_ref().map(|a| a.path.clone()), "client": p.att.as_ref().map(|a| a.client.clone()),
            "held_s": p.opened.elapsed().as_secs_f64(), "merged": p.merged, "late": p.late, "via": p.via});
        let mut r = r;
        if p.rearm { r["kind"] = "rearm".into(); }
        if mh { r["kind"] = "mh1".into(); }
        if let Some(k) = btk { r["kind"] = k.into(); }
        if pfk { r["kind"] = self.pf1_kname(p.w).into(); }
        let schk = self.sch69_w(p.w);
        if schk { r["kind"] = "sch".into(); self.sch69_close(p.w, sold); }
        let lck = self.lc71_w(p.w);
        if lck { r["kind"] = "lc".into(); self.lc71_close(p.w, sold); }
        self.rec(r);
        self.line(format!("  PRESEND LIVE CLOSED {} {} via {why}; curve PnL {}{}{}", b58(&mint), if sold { "sold" } else { "UNSOLD (retrying in the background)" },
            feed_pnl.map(|v| format!("{:+.4} SOL", v as f64 / 1e9)).unwrap_or("?".into()),
            if p.buys.len() > 1 || p.round > 1 { format!(" ({} buys, {} sell round(s), every one in the P&L)", p.buys.len(), p.round) } else { String::new() },
            if p.rearm { self.re_tag(p.w).to_string() } else if mh { " [mh1]".to_string() } else if let Some(k) = btk { format!(" [{k}]") } else if pfk { format!(" [{}]", self.pf1_kname(p.w)) } else if schk { " [sch]".to_string() } else if lck { " [lc]".to_string() } else { String::new() }));
        if mh { self.mh1_close(&p, sold); }
        if btk.is_some() { self.bt_close(&p, sold); }
        if wfk { self.wf1l_close(&p, sold); }
        if pfk { self.pf1_close(&p, sold); }
        if !sold { self.exec(Cmd::Unsold { mint, launch: p.launch.clone(), land_slot: last, last_qty: out.last_qty }); }
        // dip32 the creator gate: the position's creator and whether another wallet followed us (the token's tape), into its history
        // dip57: never a BT position's result (the creator gate's history stays T2 / re-arm / PD7 / MH1 as before)
        // dip90: nor a state arm's (BOUNCER / SEER)
        let cr = (self.cfg.cr_on() && btk.is_none() && !pfk && !xk).then(|| self.det.creator_bal(&mint).map(|c| c.0)).flatten().map(|c| {
            let (wh, ex) = self.wins.get(&p.w).map(|w| (Some(w.whale), w.excl.clone())).unwrap_or((None, Vec::new()));
            let first = p.buys.iter().map(|b| (b.slot, b.idx)).min().unwrap_or((p.land.0, p.land.1));
            let lastl = p.sell_lands.iter().map(|x| (x.0, x.1)).max().unwrap_or((first.0 + 3, u64::MAX));
            let fol = self.tapes.get(&mint).is_some_and(|(tp, _)| followed(tp, &self.user, wh.as_ref(), &ex, first, lastl));
            (c, fol)
        });
        // dip34 QUIET4 (--presend-live-q4-log, log-only): the position's whale / dumper, followed (dip32's rule, the same hold window) and
        // its hold tape's sellers into the rolling maps (nothing without the flag)
        if self.cfg.q4_log && btk.is_none() && !pfk {
            let (wh, ex) = self.wins.get(&p.w).map(|w| (Some(w.whale), w.excl.clone())).unwrap_or((None, Vec::new()));
            let first = p.buys.iter().map(|b| (b.slot, b.idx)).min().unwrap_or((p.land.0, p.land.1));
            let lastl = p.sell_lands.iter().map(|x| (x.0, x.1)).max().unwrap_or((first.0 + 3, u64::MAX));
            let (fol, sellers) = match self.tapes.get(&mint) {
                Some((tp, _)) => (followed(tp, &self.user, wh.as_ref(), &ex, first, lastl), pslog34::hold_sellers(tp, &self.user, first, lastl)),
                None => (false, Vec::new()),
            };
            self.q4_note(arbx::feeds::clock::now_ns(), wh, fol, &sellers);
        }
        // dip43 A6 / A7 (their flags on): the landing's result into the mint ledger, the exit shadow may finish
        // dip57: never a BT position's (the mint ledger is a T2 / re-arm filter input)
        if btk.is_none() && !pfk { self.close43(p.pid, mint, feed_pnl, p.fees(), p.tips()); }
        // dip36 (log-only): the position into FP-NOBOT's own-result book (its P&L follows; nothing without the flag)
        // dip55: never an MH1 position (FP-NOBOT's own-result inputs stay T2 / re-arm / PD7 only)
        if !mh && btk.is_none() && !pfk { self.fpnb_close(&p); }
        self.realized(&p, cr);
    }

    /// dip19 (fix 2): a settled window's confirmed read
    fn on_window_read(&mut self, mint: Pk, w: u64, t: crate::Tok, reactive_open: &dyn Fn(&Pk) -> bool) {
        self.st.held_checks += 1;
        let (tokens, ctx) = match t { crate::Tok::Amount(a, c) => (a, c), crate::Tok::Closed(c) => (0, c), crate::Tok::Unknown => return };
        // dip62: a WF1 window's check is in (nothing without the interlock): a balance nobody explains = a fill the engine did not see
        if self.wf1l.is_some() { let ex = self.pos.contains_key(&mint) || reactive_open(&mint) || self.atas.get(&mint).is_some_and(|a| a.st == AtaSt::Held); self.wf1l_window_read(w, tokens, ex); }
        if tokens == 0 {
            // an empty account of ours nobody tracks (one an earlier run's pre-send sell left open): closed as the others
            if matches!(t, crate::Tok::Amount(..)) && !self.atas.contains_key(&mint) && !self.pos.contains_key(&mint) && !reactive_open(&mint) {
                self.atas.insert(mint, Ata { st: AtaSt::Idle, not_before: None, min_slot: ctx, reads: 0, closes: 0 });
            }
            return;
        }
        // a position on it: its sell rounds sell the balance (a buy it does not know is caught by the read before the account's close)
        if self.pos.contains_key(&mint) { return; }
        // the reactive bot bought this token since (its own position, its own exit)
        if reactive_open(&mint) { self.rec(serde_json::json!({"ev": "presend_live_held", "w": w, "mint": b58(&mint), "tokens": tokens, "ctx_slot": ctx, "skipped": "reactive_position"})); return; }
        // the background UNSOLD retry of its position sells it
        if self.atas.get(&mint).is_some_and(|a| a.st == AtaSt::Held) { self.rec(serde_json::json!({"ev": "presend_live_held", "w": w, "mint": b58(&mint), "tokens": tokens, "ctx_slot": ctx, "skipped": "unsold_retry"})); return; }
        self.st.held_found += 1;
        self.orphan(mint, tokens, ctx, w, "window_read");
    }

    /// dip19 (fix 1): the read before a kept-open account's close: closed already / 0 (close it now) / a balance (an ORPHAN)
    fn on_close_read(&mut self, mint: Pk, t: crate::Tok, reactive_open: &dyn Fn(&Pk) -> bool) {
        let Some(st) = self.atas.get(&mint).map(|a| a.st) else { return };
        if st != AtaSt::Busy { return; }
        let busy_again = self.armed.contains_key(&mint) || self.pos.contains_key(&mint) || reactive_open(&mint);
        let later = |a: &mut Ata| { a.st = AtaSt::Idle; a.not_before = Some(Instant::now() + Duration::from_secs(2)); };
        match t {
            crate::Tok::Closed(c) => {
                // closed already (the reactive bot's sell closes it; a close of ours landed though its answer was missed)
                self.atas.remove(&mint);
                self.closed63(&mint, false);
                self.rec(serde_json::json!({"ev": "presend_live_ata", "mint": b58(&mint), "state": "closed", "ctx_slot": c}));
            }
            crate::Tok::Amount(0, c) => {
                // a window / a position / the reactive bot came since the read was sent: later
                if busy_again { if let Some(a) = self.atas.get_mut(&mint) { later(a); } return; }
                let n = match self.atas.get_mut(&mint) { Some(a) => { a.closes += 1; a.closes } None => return };
                self.rec(serde_json::json!({"ev": "presend_live_ata", "mint": b58(&mint), "state": "close_sent", "ctx_slot": c, "try": n}));
                self.exec(Cmd::Close { mint });
            }
            crate::Tok::Amount(n, c) => {
                if self.pos.contains_key(&mint) { if let Some(a) = self.atas.get_mut(&mint) { a.st = AtaSt::Held; } return; }
                if reactive_open(&mint) { if let Some(a) = self.atas.get_mut(&mint) { later(a); } return; }
                // tokens in an account whose position is done: a fill that landed after its last confirmed-0 read and the feed missed
                self.orphan(mint, n, c, 0, "close_read");
            }
            crate::Tok::Unknown => {}
        }
    }

    /// dip19 (fix 1): a close's answer: landed (the account is gone) / failed or not seen (read again later; CLOSE_TRIES, then left)
    fn on_closed(&mut self, mint: Pk, sig: String, slot: Option<u64>, err: String) {
        let held = self.pos.contains_key(&mint);
        let Some(a) = self.atas.get_mut(&mint) else { return };
        match slot {
            Some(s) => {
                // a position on it since (it would need the account closed in between): it holds the new one
                if held { a.st = AtaSt::Held; } else { self.atas.remove(&mint); }
                self.st.ata_closed += 1;
                // dip63: a lean window's account: its close's fee to the window's arm
                self.closed63(&mint, true);
                self.rec(serde_json::json!({"ev": "presend_live_ata", "mint": b58(&mint), "state": "closed_by_us", "sig": sig, "slot": s}));
            }
            None => {
                let gave_up = a.closes >= CLOSE_TRIES;
                a.st = if held { AtaSt::Held } else if gave_up { AtaSt::GaveUp } else { AtaSt::Idle };
                a.not_before = Some(Instant::now() + Duration::from_secs(3));
                self.st.ata_close_fail += 1;
                self.rec(serde_json::json!({"ev": "presend_live_ata", "mint": b58(&mint), "state": "close_failed", "sig": sig, "err": err, "gave_up": gave_up}));
                if gave_up { self.line(format!("  PRESEND LIVE ATA {}: {CLOSE_TRIES} closes failed ({err}): left open (the run's end tries again)", b58(&mint))); }
            }
        }
    }

    /// dip19 (fix 2): tokens in our account of `mint` and no position open on it (a fill the feed did not show, or one that landed
    /// after its position's last confirmed-0 read): ORPHAN. Logged, recorded, Telegram critical; a recovery position sells it now
    fn orphan(&mut self, mint: Pk, tokens: u64, ctx: u64, w: u64, from: &'static str) {
        // dip103: found by the read before the account's close (no window named): SELLER's, when its window was the last to try on the coin
        let w = if w == 0 && self.sl1.lv.run { self.sl1_lv_whose(&mint) } else { w };
        let w = if w == 0 && self.sl2.lv.run { self.sl2_lv_whose(&mint) } else { w };
        let w = if w == 0 && self.sw1.lv.run { self.sw1_lv_whose(&mint) } else { w };
        let w = if w == 0 && self.sl3.lv.run { self.sl3_lv_whose(&mint) } else { w };
        let w = if w == 0 && self.mk2.lv.run { self.mk2_lv_whose(&mint) } else { w };
        self.st.orphans += 1;
        self.st.unexpected += 1;
        let (launch, derived) = match self.launches.get(&mint).cloned() { Some(l) => (l, false), None => (snipe_build::launch_from_target(mint, mint), true) };
        self.line(format!("  PRESEND LIVE ORPHAN {}: our token account holds {tokens} tokens with no position open ({from}{}, slot {ctx}): selling", b58(&mint),
            if w > 0 { format!(", window w{w}") } else { String::new() }));
        // dip26: a re-arm window's (its size, its records say so)
        let (rearm, spend) = (self.rearm_w(w), self.w_spend(w));
        // dip62e (owner 11-24 "Yes, build the fix"; r112 55RwtHpo: 1,000 tokens sent into our open account were booked as a
        // 0.198 SOL BT1 buy and a -0.20 SOL loss): far fewer tokens than any real buy of the window's spend = DUST, not our fill
        let dust = is_dust(tokens, spend);
        if dust { self.st.dust += 1; self.line(format!("  PRESEND LIVE DUST {}: {tokens} tokens are below any real buy of {:.3} SOL (< {}): someone else's \
            tokens in our open account; sold to clear it, booked at cost 0", b58(&mint), spend as f64 / 1e9, dust_line(spend))); }
        let mut r = serde_json::json!({"ev": "presend_live_orphan", "w": w, "mint": b58(&mint), "tokens": tokens, "ctx_slot": ctx, "from": from, "launch": if derived { "derived" } else { "create" }});
        if rearm { r["kind"] = "rearm".into(); }
        if dust { r["dust"] = true.into(); r["dust_line"] = dust_line(spend).into(); }
        self.rec(r);
        // dip107 (review 3): a fill nobody saw, with a GBX copy of that window in the book: counted in GBX's caps (nothing while the book is empty)
        if !dust && !self.bh90.gbx.copies.is_empty() { self.gbx_orphan(w, &mint, ctx); }
        if dust {
            self.alert(arbx::alerts::Level::Warning, "dip_presend_dust", &b58(&mint), "🧹", "PRESEND LIVE DUST: someone else's tokens in our account, sold at cost 0", arbx::alerts::format::Body::new()
                .raw(format!("mint {}", tg::mint_link(&mint))).kv("tokens", tokens.to_string()).kv("found by", from).code("mint", b58(&mint)));
        } else {
            self.alert(arbx::alerts::Level::Critical, "dip_presend_orphan", &b58(&mint), "🚨", "PRESEND LIVE ORPHAN: selling", arbx::alerts::format::Body::new()
                .raw(format!("mint {}", tg::mint_link(&mint))).kv("tokens", tokens.to_string()).kv("found by", from).txt("a recovery position sells it now; by hand: --sell-held").code("mint", b58(&mint)));
        }
        let e = self.ends.entry(mint).or_default(); *e = (*e).max(ctx);
        let now_ns = arbx::feeds::clock::now_ns();
        self.pid += 1;
        // its buy's tx is not known: valued at the spend (dip18's held-check), replaced by the fill if the feed shows it later.
        // dip62e: dust has no buy of ours: its buy costs 0 (the position keeps the window's spend only for its value ratios)
        let acct = PsAcct::open(mint, spend, ctx);
        let paid = if dust { 0 } else { spend };
        let buy = Buy { sig: String::new(), w, slot: ctx, idx: 0, t_rx: now_ns, tokens, sol_in: paid, fee: 0, tip: 0, cost: paid, round: 0, via: if dust { "dust" } else { "rpc_read" } };
        self.pos.insert(mint, PPos { pid: self.pid, w, mint, launch, derived, buys: vec![buy], land: (ctx, 0, now_ns), tokens, spend, att: None, exit: None,
            sell_lands: Vec::new(), sells: Vec::new(), round: 0, selling: false, opened: Instant::now(), acct, merged: 0, late: 0, via: "rpc_read", rearm });
        self.f47_pos_open(self.pid);
        self.ata_held(mint, ctx);
        if self.mh1_w(w) { self.mh1_pos_sync(); } else if self.bt_w(w) { self.bt_pos_sync(); } else if self.wf1l_w(w) { self.wf1l_pos_sync(); } else if self.pf1_w(w) { self.pf1_pos_sync(); } else { self.sh.pause_pos.store(true, Ordering::Relaxed); }
        self.tapes.entry(mint).or_insert_with(|| (VecDeque::new(), 0));
        // dip103: SELLER's caps know a fill the feed did not show
        if self.sl1.lv.run && !dust { self.sl1_lv_read(w); }
        if self.sl2.lv.run && !dust { self.sl2_lv_read(w); }
        if self.sw1.lv.run && !dust { self.sw1_lv_read(w); }
        if self.sl3.lv.run && !dust { self.sl3_lv_read(w); }
        if self.mk2.lv.run && !dust { self.mk2_lv_read(w); }
        let s = self.sh.slot.load(Ordering::Relaxed);
        self.exit(&mint, "orphan", s, f64::NAN, now_ns);
    }

    /// dip19 (fix 3): the position's realized P&L from its own transactions: EVERY buy's payer delta (spend, fees, tips, the ATA
    /// rent) and EVERY sell's of every round, into the run's realized total (the kill switch's realized rule) and the log
    fn realized(&mut self, p: &PPos, cr: Option<(Pk, bool)>) {
        let buys: Vec<(String, u64)> = p.buys.iter().map(|b| (b.sig.clone(), b.cost)).collect();
        // dip37: the position's arm (its filling attempt's; an orphan's: its window's, group "other"); None with the A/B off
        // dip57: never a BT position (no fee arm)
        let ab = self.fab.as_ref().filter(|_| !self.bt_w(p.w) && !self.wf1l_w(p.w) && !self.pf1_w(p.w)).and_then(|fs| match p.att.as_ref().and_then(|a| a.fa.map(|f| (f, a.tip))) {
            Some((f, tip)) => Some(psfeeab::RzAb { arm: f.arm, grp: f.grp, fee: Some(f), tip }),
            None => fs.arm_of(p.w).map(|arm| psfeeab::RzAb { arm, grp: 2, fee: None, tip: 0 }),
        });
        // dip37: the window's arm wallet (the ledger on)
        let wh = self.cfg.wh_on().then(|| self.whs.win.get(&p.w).map(|k| (*k, p.rearm))).flatten();
        // dip37: the window's holder keys (the holder ledger on; empty otherwise)
        let hl = if self.cfg.hl_on() { self.hls.keys.get(&p.w).cloned().unwrap_or_default() } else { Vec::new() };
        // dip38 (log-only): the fill's anti-bait view for the ledgers (None with its flags off)
        let l38 = self.l38_realize(p.w, p.pid, p.rearm);
        // dip38 PSM12-S1 (log only): the window's verdict on the realized record (None with the log off)
        let s1 = self.s1_fill(p.w, false);
        // dip41: a wide window's position (its record says so; the values kept until now are let go)
        let wd = self.wd.as_mut().and_then(|d| d.wins.remove(&p.w)).map(|(k, v)| (k.key(), k.field(), v.json(k)));
        // dip52: a PRE-DL7 window's position (the same tag: "kind": "predl7")
        let wd = wd.or_else(|| self.pd7_tag(p.w).map(|j| (self.pd7_kind(p.w), "predl7", j)));
        // dip55: an MH1 window's position ("kind": "mh1")
        let wd = wd.or_else(|| self.mh1_tag(p.w).map(|j| ("mh1", "mh1", j)));
        // dip57: a BT window's position ("kind": "bt1" / "bt2")
        let wd = wd.or_else(|| self.bt_tag(p.w));
        // dip62: a WF1 window's position ("kind": "wf1")
        let wd = wd.or_else(|| self.wf1l_tag(p.w));
        // dip63 part 3: a PF1 window's position ("kind": "pf1")
        let wd = wd.or_else(|| self.pf1_tag(p.w));
        // dip69: an SCH window's position ("kind": "sch")
        let wd = wd.or_else(|| self.sch69_tag(p.w));
        // dip71: an LC window's position ("kind": "lc")
        let wd = wd.or_else(|| self.lc71_tag(p.w));
        // dip90: a state arm's position ("kind": "bn1" / "sr1"; its line ends with the kind; never "rearm")
        let x90 = self.x90_arm_of(p.w).is_some();
        let wd = wd.or_else(|| self.x90_tag(p.w));
        // dip42 (log-only): the fill's family view (None with the flag off)
        let f2 = self.f2_realized(p.w);
        // dip63: the opening fill's profile fields (None: a base try)
        let sp = p.att.as_ref().and_then(|a| a.sp.as_ref()).map(|s| s.json());
        self.exec(Cmd::Realized { pid: p.pid, w: p.w, mint: p.mint, buys, sells: p.sells.clone(), rearm: p.rearm && !x90, cr, ab, wh, hl, l38, s1, wd, f2, sp });
    }

    /// dip19: a Telegram alert (the tests keep its title instead: no raise while another test traps them)
    fn alert(&mut self, level: arbx::alerts::Level, kind: &'static str, key: &str, icon: &'static str, title: &str, body: arbx::alerts::format::Body) {
        if let Some(q) = self.q.as_mut() { q.push(Cmd::Alert { level, title: title.to_string() }); return; }
        tg::raise(level, kind, key, icon, title, body, false);
    }

    /// dip19: the chain work: queued (the tests) or spawned at once on the engine's runtime (a run); every answer comes back as a PsMsg
    fn exec(&mut self, c: Cmd) {
        if let Some(q) = self.q.as_mut() { q.push(c); return; }
        let (user, tasks) = (self.user, self.tasks.clone());
        match c {
            Cmd::Sell { mint, pid, round, launch, derived, known, guess, land_slot, read_first, keep_ata, x43, tip55, sx73, fd94 } => {
                let Some(path) = self.path.clone() else { self.line(format!("  PRESEND LIVE {}: NO SEND PATH: sell by hand (--sell-held {})", b58(&mint), b58(&mint))); return };
                let (key, rpc, mtx) = (self.key.clone(), self.rpc.clone(), self.mtx.clone());
                tasks.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let ata = pda::ata(&user, &mint, &pda::TOKEN_2022);
                    let launch = if derived { resolve_launch(&rpc, &mint).await.0 } else { launch };
                    let mut o = SellOpts::main();
                    o.read_first = read_first;
                    o.keep_ata = keep_ata;
                    let out = sell_until_zero_t94(&key, user, &rpc, &path, &launch, &ata, known, guess, land_slot, o, x43, tip55, sx73, fd94).await;
                    let _ = mtx.send(Msg::Ps(PsMsg::Sold(mint, pid, round, out)));
                    tasks.fetch_sub(1, Ordering::SeqCst);
                });
            }
            Cmd::Read { mint, min_slot, why, n } => {
                let (rpc, mtx) = (self.rpc.clone(), self.mtx.clone());
                tasks.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let t = tok_read_retry(&rpc, &pda::ata(&user, &mint, &pda::TOKEN_2022), "confirmed", min_slot, 3).await;
                    let _ = mtx.send(Msg::Ps(PsMsg::Read(mint, why, min_slot, n, t)));
                    tasks.fetch_sub(1, Ordering::SeqCst);
                });
            }
            Cmd::Setup63 { w: _, sig, deadline } => {
                let (rpc, mtx) = (self.rpc.clone(), self.mtx.clone());
                tokio::spawn(async move {
                    let r = pssend63::setup_poll(&rpc, sig, deadline).await;
                    let _ = mtx.send(Msg::Ps(PsMsg::Setup63(sig, r)));
                });
            }
            Cmd::Close { mint } => {
                let Some(path) = self.path.clone() else { return };
                let (key, rpc, mtx, out, price) = (self.key.clone(), self.rpc.clone(), self.mtx.clone(), self.out.clone(), self.cfg.cu_price);
                tasks.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let (sig, slot, err) = close_ata(&key, user, &rpc, &path, &mint, price, &out).await;
                    let _ = mtx.send(Msg::Ps(PsMsg::Closed(mint, sig, slot, err)));
                    tasks.fetch_sub(1, Ordering::SeqCst);
                });
            }
            Cmd::Realized { pid, w, mint, buys, sells, rearm, cr, ab, wh, hl, l38, s1, wd, f2, sp } => {
                let (rpc, out) = ((*self.rpc).clone(), self.out.clone());
                // dip31: the circuit breaker sees every realized P&L (off: nothing)
                // dip62j: the rule in force now (the start flag, then the hot key "breaker_spec")
                let (sh, brk) = (self.sh.clone(), self.bk62_cur());
                // dip26: the realized split by kind (only with the re-arm on)
                // dip90: a state arm's result is its arm's own (neither side of the T2 / re-arm split)
                let x90 = self.x90_arm_of(w).is_some();
                let rz = if x90 { None } else { self.rz() };
                // dip36 (log-only): the P&L to FP-NOBOT's book (None without the flag)
                let fpx = self.fp.as_ref().filter(|_| !self.mh1_w(w) && !self.bt_w(w) && !self.wf1l_w(w) && !self.pf1_w(w) && !x90).and_then(|f| f.tx.clone());
                // dip37: the realized split by fee arm x group (None with the A/B off); the whale ledger's split
                let frz = self.fab.as_ref().map(|f| f.rz.clone());
                let whsplit = self.cfg.wh_split;
                // dip55: an MH1 position's result back to the main loop (its own totals, its loss cap; None for every other window)
                // dip57: a BT position's likewise
                let mhz = self.mh1_rz(w).or_else(|| self.bt_rz(w)).or_else(|| self.wf1l_rz(w)).or_else(|| self.pf1_rz(w)).or_else(|| self.sch69_rz(w)).or_else(|| self.lc71_rz(w)).or_else(|| self.x90_rz(w));
                // dip55: the result into its sell arms' totals (None with the sell stats off)
                let ssz = self.ss55_rz();
                // dip75 size tiers: a window armed while its arm's size key was set: its tier on the record, its result counted (None else)
                let t75 = self.tr75_rz(w);
                // dip90 part 3 (only with the GATE TAP on): the fill's gate tries for the realized record (None: no annotated T2 / RA fill)
                let g90 = if self.bh90.gate.on { self.gate90_done(w) } else { None };
                // dip91 (only while a rec rule runs): the filling try's record verdict
                let r91 = if self.bh90.rec.on { self.rec91_done(w) } else { None };
                // dip94 (only once a key of the SEND PLAN was there): how the filling try was sent
                let r94 = if self.bh90.sp1.used { self.sp1_done(w) } else { None };
                // dip98 (only once a key of SIZE BY FLAGS was there): the filling try's flags and size
                let r98 = if self.bh90.fs98.used { self.fs98_done(w) } else { None };
                REALIZED_INFLIGHT.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let mut bs = Vec::with_capacity(buys.len());
                    for (sig, cost) in &buys { bs.push((if sig.is_empty() { None } else { tx_payer(&rpc, sig, 8).await }, *cost)); }
                    let mut ss = Vec::with_capacity(sells.len());
                    for (s, seen, _) in &sells { ss.push(tx_payer(&rpc, s, if *seen { 8 } else { 2 }).await); }
                    let (pnl, nb, ns) = pnl_of(&bs, &ss);
                    if let Some(tx) = &fpx { let _ = tx.send(pslog36::FpMsg::Realized { pid, pnl, mint, w, t: arbx::feeds::clock::now_ns() }); }
                    ACCT.realized.fetch_add(pnl, Ordering::SeqCst);
                    if let Some(z) = &mhz { let _ = z.send((w, pnl)); }
                    if let Some(z) = &ssz { let _ = z.send((pid, pnl)); }
                    if let Some(z) = &rz { z.add(rearm, pnl); }
                    let (mut rec, line) = realized_out(w, pid, &mint, pnl, &buys, &bs, nb, ns, sells.len(), rearm);
                    // dip75 size tiers (only a window armed under its arm's size key)
                    if let Some((z, re, tier)) = &t75 { z.add(*re, *tier, pnl); rec["tier"] = (*tier).into(); }
                    // dip90 part 3 (only with the GATE TAP on): "gate" (and the filling RA try's "ra_gate"); an RA result into its band's totals
                    if let Some(d) = &g90 { d.put(&mut rec, &sh.f47.gate, pnl); }
                    if let Some(d) = &r91 { ps91_rec::realized(d, &mut rec, &sh.f47.rec, pnl); }
                    if let Some(d) = &r94 { ps94_sp1::realized(d, &mut rec, &sh.f47.sp1, pnl); }
                    if let Some(d) = &r98 { ps98_fsz::realized(d, &mut rec, &sh.f47.fs98, pnl); }
                    // dip38 PSM12-S1 (log only): the window's verdict
                    if let Some(j) = s1 { rec["s1"] = j; }
                    // dip41: a wide window's position
                    // dip52b: such a position's REALIZED line ends with its kind, as a re-arm's does (" [predl7]"; T2 lines stay untagged)
                    let line = ps52_predl7::kind_line(line, wd.as_ref().map(|x| x.0));
                    if let Some((k, f, j)) = wd { rec["kind"] = k.into(); rec[f] = j; }
                    // dip42 (log-only): the fill's family view
                    if let Some(j) = f2 { rec["fam2"] = j; }
                    // dip63: the opening fill's profile fields
                    if let Some(serde_json::Value::Object(m)) = sp { for (k, v) in m { rec[k] = v; } }
                    // dip37 (nothing with the fee A/B off)
                    if let (Some(z), Some(a)) = (&frz, &ab) { z.add(a.arm, a.grp, pnl); a.put(&mut rec); }
                    // dip37 the whale / dumper ledger: this position into its arm wallet's history (nothing with the ledger off)
                    if let Some((k, re)) = wh {
                        let h = sh.wh.lock().unwrap().add(whsplit, re, k, pnl, false);
                        rec["wh"] = serde_json::json!({"wallet": b58(&k), "n": h.n, "sum": h.sum as f64 / 1e9});
                    }
                    // dip37 the holder ledger: this position into each of its holder keys (nothing with it off)
                    if !hl.is_empty() {
                        { let mut g = sh.hl.lock().unwrap(); for k in &hl { g.entry(*k).or_default().add(pnl, false); } }
                        rec["hl"] = hl.iter().map(b58).collect::<Vec<_>>().into();
                    }
                    // dip32 the creator gate: this position into its creator's history (known from now on)
                    if let Some((c, fol)) = cr {
                        sh.cr.lock().unwrap().entry(c).or_default().add(arbx::feeds::clock::now_ns(), pnl, fol);
                        rec["cr"] = serde_json::json!({"creator": b58(&c), "followed": fol});
                    }
                    let _ = out.send(Out::Rec(rec));
                    let _ = out.send(Out::Line(line));
                    // dip38 (log-only): the family / shape ledgers learn this P&L; their realize records (nothing with the logs off)
                    if let Some(z) = &l38 { for r in z.learn(pnl, arbx::feeds::clock::now_ns()) { let _ = out.send(Out::Rec(r)); } }
                    // dip62j: the position's cost (a percent rule's base); the record says the rule and the mode; the line says when nothing is paused
                    let cost = ps62j::cost_of(&bs);
                    if let Some(n) = breaker_note_c(&sh, &brk, pnl, cost, arbx::fast::mono_ns()) {
                        let log = sh.g43.brk_log.load(Ordering::Relaxed);
                        let mut r = serde_json::json!({"ev": "presend_live_breaker", "losses": n, "last_mint": b58(&mint), "last_pnl": pnl,
                            "pause_min": brk.pause_ns / 60_000_000_000, "trips": sh.brk_trips.load(Ordering::SeqCst), "spec": brk.spec(), "mode": if log { "log" } else { "live" }});
                        if brk.bps > 0 && cost > 0 { r["last_pct"] = ((pnl as f64 / cost as f64 * 1e4).round() / 100.0).into(); }
                        let _ = out.send(Out::Rec(r));
                        let _ = out.send(Out::Line(format!("  PRESEND LIVE CIRCUIT BREAKER TRIPPED: {n} losses of >= {} within {} min (last {} {:+.4}{}) -> no new buys for {} min{}",
                            if brk.bps > 0 { format!("{} of the position's cost", brk.thr()) } else { format!("{} SOL", brk.thr()) }, brk.win_ns / 60_000_000_000, b58(&mint), pnl as f64 / 1e9,
                            if brk.bps > 0 && cost > 0 { format!(" = {:.1}%", pnl as f64 / cost as f64 * 100.0) } else { String::new() }, brk.pause_ns / 60_000_000_000,
                            if log { " | LOG MODE: recorded only, NOTHING IS PAUSED" } else { "" })));
                    }
                    REALIZED_INFLIGHT.fetch_sub(1, Ordering::SeqCst);
                });
            }
            Cmd::Unsold { mint, launch, land_slot, last_qty } => {
                let Some(path) = self.path.as_ref() else { return };
                let mtx = self.mtx.clone();
                let done: UnsoldDone = Box::new(move |sold| { let _ = mtx.send(Msg::Ps(PsMsg::UnsoldDone(mint, sold))); });
                spawn_unsold_retry((*self.key).clone(), user, (*self.rpc).clone(), sp(path).clone(), launch, pda::ata(&user, &mint, &pda::TOKEN_2022), land_slot, last_qty, true, Some(done));
            }
            Cmd::Alert { .. } => {}
            // dip43 A2: the blind try's status + our token account (processed), off the event loop; a sell after it never waits on it
            Cmd::Status(req) => {
                let (rpc, mtx) = (self.rpc.clone(), self.mtx.clone());
                tokio::spawn(async move {
                    let t0 = Instant::now();
                    let ss = [bs58::encode(&req.sig).into_string()];
                    let ata = pda::ata(&user, &req.mint, &pda::TOKEN_2022);
                    let (st, tk) = tokio::join!(call2(&rpc, "getSignatureStatuses", serde_json::json!([ss, { "searchTransactionHistory": false }])), tok_read(&rpc, &ata, "processed", 0));
                    let st = match st { Ok(v) => v["value"].get(0).filter(|x| !x.is_null()).map(|x| (x["slot"].as_u64().unwrap_or(0), x["err"].is_null())), Err(_) => None };
                    let tokens = match tk { crate::Tok::Amount(a, _) => Some(a), crate::Tok::Closed(_) => Some(0), crate::Tok::Unknown => None };
                    let _ = mtx.send(Msg::Ps(PsMsg::Status(Box::new(ps43::StatusRes { req: *req, st, tokens, ms: t0.elapsed().as_secs_f64() * 1e3 }))));
                });
            }
            // dip43c: the largest-accounts read on the primary rpc; its own in-flight count, never `tasks`
            Cmd::Largest(req) => {
                let (rpc, mtx) = (self.rpc.clone(), self.mtx.clone());
                ps43::LARGEST_INFLIGHT.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let (read, top) = ps43::largest_read(&rpc, &req.mint).await;
                    let ms = req.at.elapsed().as_secs_f64() * 1e3;
                    let _ = mtx.send(Msg::Ps(PsMsg::Largest(Box::new(ps43::LargestRes { req: *req, read, ms, top }))));
                    ps43::LARGEST_INFLIGHT.fetch_sub(1, Ordering::SeqCst);
                });
            }
            // dip35 (log-only): the holders read on the runtime; its own in-flight count (FAM_INFLIGHT), never `tasks`
            Cmd::Fam(req) => {
                let Some(rpc) = self.l35.rpc.clone() else { return };
                let (mtx, inf) = (self.mtx.clone(), self.l35.inflight.clone());
                inf.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let (prog, read) = pslog35::fam_read(&rpc, &req.mint, req.t22).await;
                    let _ = mtx.send(Msg::Ps(PsMsg::Fam(Box::new(FamRes { req: *req, prog, read }))));
                    inf.fetch_sub(1, Ordering::SeqCst);
                });
            }
        }
    }

    /// dip34 exact exit: how long until the earliest open position's time-ms exit is due (zero = due now); None = no such exit pending
    /// (no position, the exit is off, or --presend-live-exact-exit off). The engine loop waits at most this long for the feed
    pub fn next_exit_in(&self) -> Option<Duration> {
        // dip43 B6: a position's own ms timer (off: cfg.exit_ms for every position, dip42)
        // dip62f: an open re-arm position with its own ms timer keeps the wake-up on without the run's ms timer too
        if !self.cfg.exact_exit || (self.cfg.exit_ms == 0 && self.cfg.b43.exit_ab.is_none() && !self.rx62_ms_open()) { return None; }
        // dip55: an MH1 position has no ms timer (its exits: the agent's buy, the slot timer): it never shortens the feed wait (held past
        // the run's exit ms it would otherwise turn the wait into a zero-wait spin for the rest of its 23 slots)
        // dip56: nor a PD7 position (its exit is its slot timer: with a hold longer than the run's exit ms the wait became a zero-wait spin)
        self.pos.values().filter(|p| p.exit.is_none() && self.mh1_exit(p.w).is_none() && self.pd7_exit(p.w).is_none() && self.bt_exit(p.w).is_none() && self.wf1l_exit(p.w).is_none() && self.pf1_exit(p.w).is_none() && self.lc71_exit(p.w).is_none()).filter_map(|p| { let ms = self.rx62_exit(p.pid).map_or_else(|| self.b43_exit_ms(p.pid), |x| x.1); (ms > 0).then(|| Duration::from_millis(ms).saturating_sub(p.opened.elapsed())) }).min()
    }

    /// the clock: windows end, positions' time exits, attempts never seen, landing records whose tape is complete. `first`: the
    /// first sighting of a signature on any feed (sig8 -> rx ns, feed), when the caller has it
    pub fn tick(&mut self, slot_now: u64, first: Option<&FxHashMap<u64, (u64, u16)>>) {
        // dip63 part 3: PF1's control file / files / realized results / paper (nothing without a control file)
        if self.pf1.c.ctl.is_some() { self.pf1_tick(slot_now); }
        // dip65: the rug guard's control file / tip map / state sweep (nothing without a control file)
        if self.rg65.ctl.is_some() { self.rg65_tick(slot_now); }
        // dip89: BUNDLEBAIT's control file / state sweep (nothing without a control file)
        if self.bb89.ctl.is_some() { self.bb89_tick(slot_now); }
        // dip67: GRAD-DUMP's control file / feed / slot clock / exits / status (nothing without a control file)
        if self.gd67.ctl.is_some() { self.gd67_tick(slot_now); }
        if self.cx68.ctl.is_some() { self.cx68_tick(); }
        if self.mc68.ctl.is_some() { self.mc68_tick(); }
        if self.mc3.ctl.is_some() { self.mc3_tick(); }
        // dip90 BOUNCER: its control file / ledger file / realized results / status (nothing without a control file)
        if self.bn1.ctl.is_some() { self.bn1_tick(slot_now); }
        if self.sr1.ctl.is_some() { self.sr1_tick(slot_now); }
        if self.bh90.ctl.is_some() { self.bh90_ctl_check(false); }
        // dip90 part 3 GATE TAP: its control keys / a drain without executed txs / its status (nothing without a control file and with the tap off)
        if self.bh90.gate.ctl.is_some() || self.bh90.gate.on { self.gate90_tick(slot_now); }
        // dip98 SIZE BY FLAGS: its keys / results / stops / status (nothing without a control file); before dip91's, whose size it replaces
        if self.bh90.fs98.ctl.is_some() || self.bh90.fs98.used { self.fs98_tick(); }
        if self.bh90.sz1.ctl.is_some() || self.bh90.sz1.used { self.sz1_tick(); }
        // dip91: the RECORD rules' keys / list / a drain / the release's budget / its status (nothing without a control file and with them off)
        if self.bh90.rec.ctl.is_some() || self.bh90.rec.tap { self.rec91_tick(); }
        // dip92 RECON: its keys / realized results / budgets / status (nothing without a control file)
        if self.rec1.ctl.is_some() || self.rec1.used { self.rec1_tick(); }
        // dip94 SEND PLAN: its keys / file / results / cap / status (nothing without a control file)
        if self.bh90.sp1.ctl.is_some() || self.bh90.sp1.used { self.sp1_tick(); }
        // dip105 GBX: its keys / the helpers' notes / its status (nothing without a control file)
        if self.bh90.gbx.ctl.is_some() || self.bh90.gbx.used { self.gbx_tick(); }
        // dip107: GBX's book of copies. Its clock is the SMALLER of the executed feed's own newest slot (kept by the book) and the engine's
        // slot clock: a late or dead executed feed gives nothing back, so nothing new goes out; a wrong slot far ahead moves nothing
        // (nothing while the book is empty)
        if !self.bh90.gbx.copies.is_empty() { self.gbx_sweep(slot_now); }
        // dip95 THE POOL ARM: its keys, its threads' life (nothing without a control file)
        if self.pp1.ctl.is_some() || self.pp1.used { self.pp1_tick(); }
        // dip100 SELLER: its keys, its thread's life (nothing without a control file)
        if self.sl1.ctl.is_some() || self.sl1.used { self.sl1_tick(); }
        if self.sl2.ctl.is_some() || self.sl2.used { self.sl2_tick(); }
        // dip112 SWEEP: its keys, its thread's life, once a slot what it is told of the other arms (nothing without a control file)
        if self.sw1.ctl.is_some() || self.sw1.used { self.sw1_tick(); }
        if self.mk2.ctl.is_some() || self.mk2.used { self.mk2_tick(); }
        if self.crew.ctl.is_some() || self.crew.used { self.crew_tick(); }
        if self.cv.ctl.is_some() || self.cv.used { self.cv_tick(); }
        if self.mk2p.ctl.is_some() || self.mk2p.used { self.mk2p_tick(); }
        // dip69 SCH: its control file / ledger / realized results / budgets / status (nothing without a control file)
        if self.sch69.ctl.is_some() { self.sch69_tick(); }
        // dip71 LEADCOPY: its control file / tables / guard check / realized results / budgets / status (nothing without a control file)
        if self.lc71.ctl.is_some() { self.lc71_tick(); }
        // dip73: the sell profile's keys (nothing without the control file)
        if self.ps73.ctl.is_some() { self.ps73_ctl_check(false); }
        if self.bh90.fd94.ctl.is_some() { self.fd94_ctl_check(false); }
        if self.rss73.ctl.is_some() { self.rss73_ctl_check(false); }
        // dip75: "tbal_prune"'s key (nothing without the control file)
        if self.pr75.ctl.is_some() { self.pr75_ctl_check(false); }
        // dip75: the size tiers' keys (nothing without the control file)
        if self.tr75.ctl.is_some() { self.tr75_ctl_check(false); }
        // dip75: E5F's keys (nothing without the control file)
        if self.e5f.ctl.is_some() { self.e5f_ctl_check(false); }
        // dip78: MC2's keys / realized results / probe landings / status (nothing without the control file)
        if self.mc2.ctl.is_some() || self.mc2.used { self.mc2_tick(slot_now); }
        // dip81 LC1: its control file, lists, stops, its state record (nothing without a control file / an lc1 key)
        if self.lc1.ctl.is_some() || self.lc1.used { self.lc1_tick(slot_now); }
        // dip82 KESTREL: its control file, stops, realized results, its state record (nothing without a control file / a kestrel key)
        if self.kes.ctl.is_some() || self.kes.used { self.kes_tick(slot_now); }
        // dip79: CROWDEXIT2's keys / live check, the buy table's keys / reads (nothing without a control file)
        if self.cx2.ctl.is_some() { self.cx2_tick(); }
        if self.alt79.ctl.is_some() { self.alt79_tick(); }
        // dip70 PAPER: its control keys / its thread's slot clock / its drift warnings (nothing without a control file)
        if self.pp70.ctl.is_some() { self.pp70_tick(slot_now); }
        // dip39: the bot depth book's prune and its list's reload check (nothing with it off)
        if self.bd.is_some() { self.bd_tick(slot_now); }
        // dip41: the dumper ledger's prunes and its state (nothing with it off)
        if self.wd.is_some() { self.wd_tick(slot_now); }
        // dip42: FAM2's prune (nothing with it off)
        if self.f2.is_some() { self.f2_tick(slot_now); }
        // dip36: the blocklist's reload check (a stat every ~10 s; nothing without the flag)
        if let Some(r) = self.bl.as_mut().and_then(|b| b.check(false)) {
            self.line(format!("  PRESEND LIVE BLOCKLIST {} {}", if r["ok"] == true { "reloaded:" } else { "NOT reloaded (the last good list stays):" }, r));
            self.rec(r);
            // dip37c: a new list -> every armed window's listed holder again
            let ms: Vec<Pk> = self.armed.keys().copied().collect();
            for m in ms { self.bl_send_refresh(&m, None); }
        }
        // dip24: the rolling 24 h fee budget (a paused sender resumes when the old fees roll out)
        if self.fee_paused || !self.fee_q.is_empty() { self.fee_roll(); }
        self.drain_atts();
        let now = Instant::now();
        // windows: the last slot passed / the whale sold 30 ms ago
        let ends: Vec<(u64, &'static str)> = self.wins.values().filter(|w| w.disarmed.is_none())
            .filter_map(|w| if slot_now > w.en_slot { Some((w.id, "expired")) } else if w.stop_at.is_some_and(|t| now >= t) { Some((w.id, "whale_sold")) } else { None }).collect();
        for (id, why) in ends {
            // dip26: a re-arm window's 30 ms stop has its own reason (whale_dump / no_holder); T2 windows unchanged
            let why = if why == "whale_sold" { self.rearm_stop_why(id).unwrap_or(why) } else { why };
            // dip90: a state arm's window past its last slot "lapsed" (its arm's word)
            let why = if why == "expired" && self.x90_arm_of(id).is_some() { "lapsed" } else { why };
            self.disarm(id, why);
        }
        // dip20 QUIET: the preload's answer, the stop's decisions (once per slot), housekeeping. AFTER the regular ends: a window due to
        // end now (a late tick: a stalled feed) ends as it would without QUIET, the stop only acts on a window still running
        if self.qt.is_some() { self.quiet_tick(slot_now); }
        // dip23 v2: tokens idle for 120 s leave the ring (at most once per 10 s of feed time)
        if let Some(v) = self.v2.as_mut() { v.sweep(); }
        // positions: time exit at entry slot + exit_slots; the wall-clock backstop (the feed stalled)
        // dip43 A2: the backstop is dip42's (exit_slots x 400 + 3000 ms) unless the dead-man is live (x 215 + 600); the dead-man sell during a
        // long blind episode (live) / its would-records (log)
        let wall = self.wall43();
        let due: Vec<(Pk, &'static str)> = self.pos.values().filter(|p| p.exit.is_none()).filter_map(|p| {
            // dip43 B6: the position's ms timer (off: cfg.exit_ms, dip42); A2: the wall backstop (dead-man live only)
            // dip52: a PRE-DL7 position's own slot timer (1 slot, no ms timer); every other position: the run's (dip51b)
            // dip55: an MH1 position's own slot timer (the rule's 23 / 40 slots, no ms timer) and its own wall-clock backstop
            // dip57: a BT position's own slot timer (6 slots, no ms timer) and its own wall-clock backstop
            // dip62f: a re-arm position's own slot / ms timer when one was set at its opening (ps62f.rs; else the run's, as before)
            let (xs, xms) = self.pd7_exit(p.w).or_else(|| self.mh1_exit(p.w)).or_else(|| self.bt_exit(p.w)).or_else(|| self.wf1l_exit(p.w)).or_else(|| self.pf1_exit(p.w)).or_else(|| self.lc71_exit(p.w)).or_else(|| self.rx62_exit(p.pid))
                // dip62m: the slot timer of the position's opening when "t2_exit_slots" had moved it (else the run's, as before)
                .unwrap_or_else(|| (self.f47.pxs.get(&p.pid).copied().unwrap_or(self.cfg.exit_slots), self.b43_exit_ms(p.pid)));
            time_exit_due_w(slot_now, p.land.0, xs, p.opened.elapsed().as_millis() as u64, xms, self.mh1_wall(p.w).or_else(|| self.pd7_wall(p.w)).or_else(|| self.bt_wall(p.w)).or_else(|| self.wf1l_wall(p.w)).or_else(|| self.pf1_wall(p.w)).or_else(|| self.lc71_wall(p.w)).or_else(|| self.rx62_wall(p.pid))
                // dip62m: a longer own hold is not sold early by the run's wall-clock backstop
                .or_else(|| self.f47.pxs.get(&p.pid).map(|s| ps52_predl7::pd7_wall_ms(wall, *s, self.d43.deadman_live))).unwrap_or(wall)).map(|w| (p.mint, w))
        }).collect();
        for (m, why) in due { self.exit(&m, why, slot_now, f64::NAN, arbx::feeds::clock::now_ns()); }
        if self.d43.blind.is_some() { self.deadman43(slot_now); }
        if !self.pos.is_empty() && !self.d43.deadman_live && self.d43.blind.is_some() {
            let w: Vec<(u64, Pk, u64)> = self.pos.values().filter(|p| p.exit.is_none()).map(|p| (p.pid, p.mint, p.opened.elapsed().as_millis() as u64)).collect();
            for (pid, m, ms) in w { self.wall_would43(pid, &m, ms); }
        }
        // dip43 B3: lot 2 of the lots exits whose slot came; the control file's "exit_lots" (nothing without --presend-live-exit-lots)
        if self.cfg.b43.lots.is_some() { self.b43_tick(slot_now); }
        // attempts not seen by their deadline + 3 slots (or 6 s on the wall clock: the feed may be down)
        while let Some(&(dl, sig, at)) = self.order.front() {
            if !(slot_now > dl + 3 || at.elapsed() > Duration::from_secs(6)) { break; }
            self.order.pop_front();
            let Some((att, done)) = self.atts.get_mut(&sig) else { continue };
            if *done { continue; }
            // dip63: a setup never seen by its deadline + 3 (its own book)
            if att.sp.as_ref().is_some_and(|s| s.setup) { self.setup_unseen63(&sig); continue; }
            *done = true;
            let att = att.clone();
            self.resolve(&att, "unseen");
            // dip107: a GBX copy that never shows in a block is a dropped bundle (what it normally ends as): counted by GBX (resolve), never a
            // fee booked for it, and no landing record (its records are gbx_request / gbx_answer)
            if att.wst == ps105_gbx::WST { continue; }
            // dip43 A8 (--presend-live-acct on): its fee booked as a failed try's (the run's own records keep fee 0)
            self.acct_unseen43(&att);
            self.lands.push(Land { att, res: "unseen".into(), err: String::new(), fee: 0, slot: 0, idx: None, t_rx: 0, at: now });
        }
        // landing records once the tape around them is complete (2 slots later, or 2 s)
        if !self.lands.is_empty() {
            let mut keep = Vec::new();
            for l in std::mem::take(&mut self.lands) {
                if l.res == "unseen" || slot_now >= l.slot + 2 || l.at.elapsed() > Duration::from_secs(2) { let mut r = self.land_rec(&l, first); self.land_rec43(&mut r, &l.att.sig); self.mh1_land_rec(&mut r, &l); self.bt_land_rec(&mut r, &l); self.wf1l_land_rec(&mut r, &l); self.pf1_land_rec(&mut r, &l); self.mc68_land(&mut r, &l); self.mc3_land(&mut r, &l); self.mc2_land(&mut r, &l); self.lc1_land(&mut r, &l); self.kes_land(&mut r, &l); self.sch69_land(&mut r, &l); self.lc71_land(&mut r, &l); self.land_rec63(&mut r, &l); self.rg65_land(&mut r); self.cx68_land(&mut r, &l.att.sig); self.cx2_land(&mut r, &l.att.sig); self.alt79_land(&mut r, &l.att.sig); self.rec(r); } else { keep.push(l); }
            }
            self.lands = keep;
        }
        // dip46: probe windows' ends, probes never seen, their landing records, the control keys (nothing with its flags off)
        if self.p46_on() { self.p46_tick(slot_now); }
        // windows over with every attempt resolved and no attempt able to land any more (its quiet slot + 2): a CONFIRMED read of
        // our token account. dip19 (fix 2): EVERY window with an attempt sent, filled or not (dip18: only an unfilled one with an
        // attempt never seen; w51 was filled, so B was never caught)
        let mut chk = Vec::new();
        for w in self.wins.values_mut() {
            let quiet = w.last_deadline.max(w.quiet);
            if w.disarmed.is_some() && !w.checked && w.resolved >= w.sent && slot_now > quiet + 2 {
                w.checked = true;
                if w.sent > 0 && !self.cfg.dry { chk.push((w.mint, w.id, quiet)); }
            }
        }
        for (mint, w, q) in chk {
            self.checks += 1;
            let e = self.reading.entry(mint).or_default(); *e = (*e).max(q);
            self.exec(Cmd::Read { mint, min_slot: q, why: Why::Window(w), n: 1 });
        }
        // dip19: the unreadable reads again (2 .. 10 s later: never read as 0)
        if self.retry.iter().any(|(t, _)| now >= *t) {
            let (due, keep): (Vec<(Instant, Cmd)>, Vec<(Instant, Cmd)>) = std::mem::take(&mut self.retry).into_iter().partition(|(t, _)| now >= *t);
            self.retry = keep;
            for (_, c) in due { if let Cmd::Read { mint, min_slot, why, n } = c { self.exec(Cmd::Read { mint, min_slot, why, n: n + 1 }); } }
        }
        // dip19 (fix 1): our kept-open token accounts: a CONFIRMED read once no attempt of the mint can land any more, with no window
        // armed and no position on it (close_due); on_msg closes the account on a 0, sells a balance (an ORPHAN)
        if !self.atas.is_empty() && !self.cfg.dry {
            // (dip109: `sl1_last_out` = `quiet` and SELLER's own mark with "sl1_inflight": "free")
            let (armed, pos) = (&self.armed, &self.pos);
            let due: Vec<(Pk, u64)> = self.atas.iter().filter(|(m, a)| a.st == AtaSt::Idle && a.not_before.is_none_or(|t| now >= t)
                && close_due(slot_now, self.sl1_last_out(m), armed.contains_key(*m), pos.contains_key(*m)))
                .map(|(m, a)| (*m, a.min_slot.max(self.sl1_last_out(m)))).collect();
            for (m, min_slot) in due {
                if let Some(a) = self.atas.get_mut(&m) { a.st = AtaSt::Busy; a.reads += 1; }
                self.st.ata_reads += 1;
                self.checks += 1;
                self.exec(Cmd::Read { mint: m, min_slot, why: Why::Close, n: 1 });
            }
        }
        // dip37: the whale ledger's state, every ~10 min (nothing without it)
        self.wh_tick(slot_now);
        // dip37: the holder ledger's state and the ledgers' control file (nothing without them)
        self.hl_tick(slot_now);
        // dip52: the control key "predl7", the cap's flag, the list's save (nothing without the flag)
        self.pd7_tick(slot_now);
        self.mh1_tick();
        self.ss55_tick();
        self.wf1_tick();
        self.bt_tick();
        // dip61: its control keys (nothing changes while none is in the file)
        self.d61_ctl_check(false);
        // dip62f: the re-arm exit's keys (nothing changes while none is in the file)
        self.rx62_ctl_check(false);
        // dip62g: "lanes_off" (nothing changes while it is not in the file)
        self.lo62_ctl_check(false);
        // dip62h: "bt_crexit" (nothing changes while it is not in the file)
        self.cx62_ctl_check(false);
        // dip62j: "breaker_spec" (nothing changes while it is not in the file)
        self.bk62_ctl_check(false);
        // dip62l: "toolmark" (nothing changes while it is not in the file)
        self.tm62_ctl_check(false);
        // dip62m: "max_loss_sol" / "profit_lock_min_sol" / "profit_lock_frac" (nothing changes while none is in the file)
        self.r62_ctl_check(false);
        // dip47: the control file's new keys; the filter state (a change by any control reader -> a new fv now; ~1 s auto check)
        self.ctl47_check(false);
        // dip48: the followed fills whose fill+3 passed (nothing with the log off)
        if self.fl48.is_some() { self.fl48_close(slot_now, None); }
        // dip49: the feed's slippage fails and the dev-age answers (nothing with the gate off)
        if self.rg49.is_some() { self.rg49_drain(); }
        self.pause47_tick();
        self.fs_tick();
        // dip38 (log-only): housekeeping and the ledgers' saves (nothing without its flags)
        self.l38_tick(slot_now);
        // dip32: the creator state, every ~10 min (written off the event loop)
        if let Some(p) = self.cfg.cr_state.clone() {
            if slot_now >= self.cr_saved + CR_SAVE_SLOTS {
                if self.cr_saved > 0 {
                    let m = self.sh.cr.lock().unwrap().clone();
                    std::thread::spawn(move || { if let Err(e) = cr_save(&m, &p) { eprintln!("DIP PRESEND LIVE CREATOR GATE: NOT saved to {p}: {e:#}"); } });
                }
                self.cr_saved = slot_now;
            }
        }
        // forget finished windows, old attempts, idle tapes
        let done: Vec<u64> = self.wins.values().filter(|w| w.disarmed.is_some() && w.checked && w.resolved >= w.sent).map(|w| w.id).collect();
        for id in done { self.wins.remove(&id); self.acct_forget43(id); }
        if self.atts.len() > 4096 { self.atts.retain(|_, (a, d)| !*d || a.deadline + 300 > slot_now); }
        if slot_now >= self.last_sweep + 4 {
            self.last_sweep = slot_now;
            let (armed, pos, ld) = (&self.armed, &self.pos, &self.last_deadline);
            self.tapes.retain(|m, _| armed.contains_key(m) || pos.contains_key(m) || ld.get(m).is_some_and(|&d| d + 8 >= slot_now));
            let tapes = &self.tapes;
            // dip19: the launch accounts of every mint we may still sell (an open account, the run's end check) are kept
            let (atas, ends) = (&self.atas, &self.ends);
            self.launches.retain(|m, _| armed.contains_key(m) || pos.contains_key(m) || tapes.contains_key(m) || ld.get(m).is_some_and(|&d| d + 300 >= slot_now)
                || atas.contains_key(m) || ends.contains_key(m));
            self.last_deadline.retain(|_, d| *d + 300 >= slot_now);
            let atas = &self.atas;
            self.quiet.retain(|m, d| *d + 300 >= slot_now || atas.contains_key(m));
            self.sl1_out_sweep(slot_now);
            self.sl2_out_sweep(slot_now);
            self.sw1_out_sweep(slot_now);
            self.sl3_out_sweep(slot_now);
            self.mk2_out_sweep(slot_now);
            self.free_at.retain(|_, t| now < *t);
            let (armed, pos) = (&self.armed, &self.pos);
            self.det.retire(slot_now, |m| armed.contains_key(m) || pos.contains_key(m));
        }
        // dip26 RE-ARM: the waiting windows whose position / token account cleared arm now (nothing without it)
        if self.rm.is_some() { self.rearm_tick(slot_now); }
        // dip43: papers, shadows, the book's retire, the control file's dip43 keys (each nothing with its flag off)
        self.tick43(slot_now);
    }

    /// dip20 QUIET's part of the tick: (1) the preload's answer, merged into the live book (once; the arm rule's schedule moves up by
    /// the history it brought in) or a failure (the plain warm-up stays); (2) the stop: each trigger's watch is decided once the slot
    /// clock reaches its trigger slot + N: an armed window with fewer than M other trades is disarmed "quiet"; (3) old trigger views
    fn quiet_tick(&mut self, slot_now: u64) {
        let (mut lines, mut recs, mut decided): (Vec<String>, Vec<serde_json::Value>, Vec<(u64, bool, u32, u64)>) = (Vec::new(), Vec::new(), Vec::new());
        let tpu = self.sh.cur_slot();
        let Some(q) = self.qt.as_mut() else { return };
        if let Some(rx) = &q.pre_rx {
            let got = match rx.try_recv() { Ok(r) => Some(r), Err(crossbeam_channel::TryRecvError::Empty) => None, Err(_) => Some(Err("the preload thread ended without an answer".into())) };
            if let Some(r) = got {
                q.pre_rx = None;
                match r {
                    Ok(mut out) => {
                        let t0 = Instant::now();
                        let mut live = q.book.take().unwrap_or_else(|| pq::DumpBook::new((q.cfg.hist_h * 3.6e12) as u64));
                        let (cut, covered) = (out.cut, out.covered_ns);
                        // dip21: the journal's pending dumps go out first (the merged book journals from here on)
                        if let Some(tx) = q.jtx.as_ref() { let p = live.take_finalized(); if !p.is_empty() { let _ = tx.send(pq::JMsg::Dumps(p)); } }
                        // dip21: with the journal's dumps in the preload (ids): the base (recording + journal, by identity) takes this session's
                        // dumps; the old book (the journal's copy) is dropped off the event loop. Without: dip20's merge
                        let mut merged = match out.ids.take() {
                            Some(ids) => {
                                let (m, old) = pq::merge_base(out.book, &ids, live);
                                let _ = std::thread::Builder::new().name("ps-quiet-drop".into()).spawn(move || drop((old, ids)));
                                m
                            }
                            None => pq::merge_preload(out.book, live),
                        };
                        if q.jtx.is_some() { merged.journal_on(); }
                        q.merge_us = t0.elapsed().as_secs_f64() * 1e6;
                        // dip21: the coverage = the journal's sessions and the recording's span, joined (the continuity rule); dip20: the span
                        q.covered_ns = if q.cfg.state.is_some() || q.cfg.book.is_some() {
                            let mut spans: Vec<(u64, u64)> = q.sessions.iter().map(|x| (x.t0, x.t1)).collect();
                            if out.bt_cut > out.bt_first { spans.push((out.bt_first.max(0) as u64 * 1_000_000_000, out.bt_cut.max(0) as u64 * 1_000_000_000)); }
                            pq::coverage(&spans, q.start_ns, (q.cfg.state_max_gap_min * 6e10) as u64).covered_ns
                        } else { covered };
                        q.pre = PreSt::Done;
                        q.pre_info = serde_json::json!({"ok": true, "secs": out.secs, "dumps": merged.dumps(), "sellers": merged.sellers(), "mem_mb": merged.mem_bytes() as f64 / 1e6,
                            "chunks": out.st.chunks, "gz_bytes": out.st.bytes_gz, "lines": out.st.lines, "txs": out.st.txs, "trades": out.st.trades, "bad_lines": out.st.bad_lines,
                            "partial_tails": out.st.partial_tails, "truncated": out.st.truncated.len(), "dups": out.st.dups, "cut": cut, "bt_first": out.bt_first, "bt_cut": out.bt_cut,
                            "covered_h": covered as f64 / 3.6e12, "waited_cut_s": out.waited_cut_s, "waited_tail_s": out.waited_tail_s, "merge_us": q.merge_us,
                            "dropped_at_cut": merged.st.dropped_at_cut, "arm_rule_on_at": q.arm_at()});
                        // dip21: only with the journal / the book (dip20's record otherwise)
                        if q.cfg.state.is_some() || q.cfg.book.is_some() { q.pre_info["journal_added"] = out.journal_added.into(); q.pre_info["journal_dup"] = out.journal_dup.into(); }
                        lines.push(format!("  QUIET preload done: {} dumps, {} sellers, {:.0} s ({} chunks {:.2} GB, {} trades, {:.1} h of history to slot {}; merged in {:.0} us; ~{:.1} MB) | arm rule on {}",
                            merged.dumps(), merged.sellers(), out.secs, out.st.chunks, out.st.bytes_gz as f64 / 1e9, out.st.trades, covered as f64 / 3.6e12, cut, q.merge_us,
                            merged.mem_bytes() as f64 / 1e6, if q.arm_on(arbx::feeds::clock::now_ns()) {
                                if q.cfg.state.is_some() || q.cfg.book.is_some() { format!("now (source: {})", if q.state_info["arm_on"] == true { q.state_info["source"].as_str().unwrap_or("?").to_string() } else { "preload".into() }) } else { "now".to_string() }
                            } else { format!("at {}", ts_pkt(q.arm_at())) }));
                        q.book = Some(merged);
                    }
                    Err(e) => {
                        q.pre = PreSt::Failed;
                        q.pre_info = serde_json::json!({"ok": false, "err": e, "arm_rule_on_at": q.arm_at()});
                        lines.push(format!("  QUIET preload FAILED: {e} | the arm rule warms up {} min from the start (on at {})", q.cfg.warmup_min, ts_pkt(q.arm_at())));
                    }
                }
                let mut r = q.pre_info.clone();
                r["ev"] = "presend_live_quiet_preload".into();
                r["t"] = arbx::feeds::clock::now_ns().into();
                recs.push(r);
            }
        }
        // dip21: the dumps finalized since the last tick go to the journal writer (one channel send; the writer formats); a heartbeat
        // every FLUSH_S of data time (the session's coverage so far: a crash keeps it)
        if let (Some(tx), Some(b)) = (q.jtx.as_ref(), q.book.as_mut()) {
            if b.has_finalized() { let _ = tx.send(pq::JMsg::Dumps(b.take_finalized())); }
            if q.c0 != 0 && b.max_t() >= q.last_beat_t.saturating_add(pq::FLUSH_S * 1_000_000_000) {
                q.last_beat_t = b.max_t();
                let _ = tx.send(pq::JMsg::Beat { t: b.max_t(), s: b.max_slot() });
            }
        }
        let cur = if q.tpu_clock { tpu.max(slot_now) } else { slot_now };
        if cur > q.last_slot {
            let prev = q.last_slot;
            q.last_slot = cur;
            if let (Some(stop), false) = (q.cfg.stop, q.watch.is_empty()) {
                let trigs = &mut q.trigs;
                q.watch.retain(|_, v| {
                    v.retain(|w| match stop.due(cur, w.trig_slot, w.others) {
                        None => true,
                        Some(s) => {
                            if let Some(tg) = trigs.get_mut(&w.id) { tg.stop = Some((s, cur, w.others)); }
                            if let Some(win) = w.win { decided.push((win, s, w.others, w.trig_slot)); }
                            false
                        }
                    });
                    !v.is_empty()
                });
            }
            // the trigger views: kept ~1,500 slots (the shadow's records of a window come by then)
            if cur / 256 != prev / 256 {
                let lim = cur.saturating_sub(q.keep_slots);
                let old: Vec<u64> = q.trigs.iter().filter(|(_, t)| t.slot < lim).map(|(k, _)| *k).collect();
                for k in old { if let Some(t) = q.trigs.remove(&k) { q.by_key.remove(&t.key); } }
                q.shadow_w.retain(|_, (_, s)| *s >= lim);
            }
        }
        for (win, stop, others, trig_slot) in decided {
            let Some(w) = self.wins.get_mut(&win) else { continue };
            w.q_others = Some(others);
            if stop && w.disarmed.is_none() {
                let (n, m) = self.qt.as_ref().and_then(|q| q.cfg.stop).map(|x| (x.n, x.m)).unwrap_or((0, 0));
                let mint = w.mint;
                self.disarm(win, "quiet");
                if let Some(q) = self.qt.as_mut() { q.stops += 1; }
                lines.push(format!("  PRESEND LIVE QUIET STOP w{win} {}: {others} other trade(s) since the trigger by slot +{} (needs {m} by +{n}): no more attempts",
                    b58(&mint), self.qt.as_ref().map(|q| q.last_slot).unwrap_or(0).saturating_sub(trig_slot)));
            }
        }
        for r in recs { self.rec(r); }
        for l in lines { self.line(l); }
    }

    /// dip20 QUIET: the SHADOW's records of a tx (before they are written) get what QUIET would have decided, without changing the
    /// shadow: a presend_arm gets "quiet" (the live trigger's signals and arm-rule verdict; {"live_trigger": false} when the live
    /// detector had no such trigger), a presend_disarm gets "quiet_stop" (the stop's verdict for that trigger: stop, slot, others;
    /// stop null = not decided yet: the window ended before trigger + N). Nothing without QUIET
    pub fn annotate_shadow(&mut self, evs: &mut [arbx::presend::Ev]) {
        // dip47: the shadow's attempts carry the filter state's version (fv only: they are many)
        if let Some(fv) = self.f47.fs.as_ref().map(|f| f.fv) { for e in evs.iter_mut().filter(|e| e.rec["ev"] == "presend_attempt") { e.rec["fv"] = fv.into(); } }
        let Some(q) = self.qt.as_mut() else { return };
        for e in evs.iter_mut() {
            match e.rec["ev"].as_str() {
                Some("presend_arm") => {
                    let key = (e.rec["mint"].as_str().unwrap_or("").to_string(), e.rec["sig"].as_str().unwrap_or("").to_string(), e.rec["j"].as_i64().unwrap_or(-1));
                    match q.by_key.get(&key).copied() {
                        Some(id) => {
                            e.rec["quiet"] = q.trigs.get(&id).map(|t| t.arm.clone()).unwrap_or(serde_json::Value::Null);
                            // dip23: the live trigger's v2 features (only with --presend-live-quiet-v2-log)
                            if let Some(v) = q.trigs.get(&id).and_then(|t| t.v2.clone()) { e.rec["v2"] = v; }
                            if let Some(w) = e.rec["w"].as_u64() { q.shadow_w.insert(w, (id, e.rec["slot"].as_u64().unwrap_or(0))); }
                        }
                        None => { e.rec["quiet"] = serde_json::json!({"live_trigger": false}); }
                    }
                }
                Some("presend_disarm") => {
                    let Some((id, _)) = e.rec["w"].as_u64().and_then(|w| q.shadow_w.remove(&w)) else { continue };
                    e.rec["quiet_stop"] = match q.trigs.get(&id).and_then(|t| t.stop) {
                        Some((s, slot, n)) => serde_json::json!({"stop": s, "slot": slot, "others": n}),
                        None => {
                            let mint: Option<Pk> = e.rec["mint"].as_str().and_then(|m| bs58::decode(m).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok());
                            let n = mint.and_then(|m| q.watch.get(&m)).and_then(|v| v.iter().find(|w| w.id == id)).map(|w| w.others);
                            serde_json::json!({"stop": null, "others": n})
                        }
                    };
                }
                _ => {}
            }
        }
    }

    /// an attempt's landing record: where it landed vs the crossing trade / the dump / the other bots (the tape around it)
    fn land_rec(&self, l: &Land, first: Option<&FxHashMap<u64, (u64, u16)>>) -> serde_json::Value {
        let a = &l.att;
        let k8 = |s: &[u8; 64]| u64::from_be_bytes(s[..8].try_into().unwrap());
        let first_rx = |s: &[u8; 64]| first.and_then(|f| f.get(&k8(s)).map(|x| x.0));
        let poh = |s: &[u8; 64]| arbx::feeds::poh_index().get_sig(s).and_then(|(p, _)| p.ms().map(|ms| (p.slot, ms)));
        let slot_ms = arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) as f64 / 1000.0;
        let mut j = serde_json::json!({"ev": "presend_attempt_land", "w": a.w, "n": a.n, "mint": b58(&a.mint), "sig": bs58::encode(&a.sig).into_string(), "path": a.path, "client": a.client,
            "res": l.res, "err": l.err, "fee": l.fee, "send_slot": a.slot, "deadline": a.deadline, "t_send": a.t_send, "lim": a.lim, "p_sign": a.p_sign});
        if let Some((s, ms)) = pl::ack_of(a.tag) { j["ack"] = serde_json::json!(s); j["ack_ms"] = serde_json::json!(ms); }
        if let Some(f) = first_rx(&a.sig) { j["first_rx"] = serde_json::json!(f); j["ms_send_to_first_rx"] = serde_json::json!((f as i64 - a.t_send as i64) as f64 / 1e6); }
        // dip26: a re-arm window's attempt says so (T2 attempts: dip25's record)
        if self.rearm_w(a.w) { j["kind"] = "rearm".into(); }
        // dip52b: a PRE-DL7 try's landing says so
        else if self.pd7_w(a.w) { j["kind"] = self.pd7_kind(a.w).into(); }
        // dip94 (one branch without its keys): how the try was sent
        if self.bh90.sp1.used { if let Some(t) = self.sp1_try(a.w, a.n) { j["sp1"] = t.json(); } }
        // dip37: only with the fee A/B on
        if let Some(f) = &a.fa { f.put(&mut j, a.tip); }
        // dip43 C2: the guard's decoded abort {kind, idx, cnt, gap_bucket, ...} (a snipe-guard try that failed at the guard; nothing with it off)
        if matches!(l.res.as_str(), "deadline" | "guard_abort" | "guard_other") {
            if let (_, Some(x)) = ps43_guard::reclassify_sg(self.cfg.g43.as_ref(), a.w, ps43_guard::sg_l_has(&a.sig), "deadline".into(), &l.err) { j["guard_abort"] = x; }
        }
        if l.res == "unseen" { return j; }
        let idx = l.idx.unwrap_or(u32::MAX as u64) as u32;
        let a_ours = arbx::dip_model::arrival(l.slot, idx.min(10_000));
        j["slot"] = serde_json::json!(l.slot); j["idx"] = serde_json::json!(l.idx); j["t"] = serde_json::json!(l.t_rx);
        if l.idx.is_some() { j["a"] = serde_json::json!(a_ours); }
        j["slots_after_send"] = serde_json::json!(l.slot as i64 - a.slot as i64);
        j["ms_send_to_rx"] = serde_json::json!((l.t_rx as i64 - a.t_send as i64) as f64 / 1e6);
        let our_poh = poh(&a.sig);
        if let Some(p) = our_poh { j["poh"] = serde_json::json!(p); }
        let Some((tp, _)) = self.tapes.get(&a.mint) else { return j };
        let mut v: Vec<&pl::Trade> = tp.iter().collect();
        v.sort_by_key(|t| t.pos());
        v.dedup_by_key(|t| t.pos());
        let ours = (l.slot, idx);
        // dip94: where it landed against the dump (one branch without the SEND PLAN's keys)
        if l.idx.is_some() && j["sp1"].is_object() { if let Some(x) = self.sp1_land(&v, l.slot, idx) { j["sp1"]["land"] = x; } }
        // dip37: a landed try's slot, every trade of the mint in it (full addresses: the rivals' in-slot order); only with the A/B on
        if a.fa.is_some() && (l.res == "ok" || l.res == "6042") {
            j["slot_tr"] = psfeeab::slot_tr(&v, l.slot, idx).into();
        }
        let before: Vec<&pl::Trade> = v.iter().copied().filter(|t| (t.s, t.i) < ours).collect();
        let after: Vec<&pl::Trade> = v.iter().copied().filter(|t| (t.s, t.i) > ours && t.s <= l.slot + 1).collect();
        // x: the first trade after the signing state, before our tx, at or below the attempt's limit (it made the attempt fillable)
        let x = before.iter().copied().find(|t| t.pos() > a.sign_pos && t.p() <= a.lim);
        // d: the dump = the biggest one-trade price drop (>= 2%) among the sells in the 2 slots before our tx
        let d = before.iter().copied().filter(|t| !t.buy && t.s + 2 >= l.slot).map(|t| (t, 1.0 - t.p() / t.p_pre())).filter(|(_, dr)| *dr >= 0.02)
            .max_by(|p, q| p.1.partial_cmp(&q.1).unwrap_or(std::cmp::Ordering::Equal));
        let ti = |t: &pl::Trade| serde_json::json!({"sig8": bs58::encode(&t.sig[..8]).into_string(), "slot": t.s, "idx": t.i, "j": t.j, "t": t.t_rx, "a": t.a(), "user": b58(&t.user)[..8].to_string(),
            "buy": t.buy, "sol": t.sol, "p_rel": t.p() / a.p_sign, "first_rx": first_rx(&t.sig), "poh": poh(&t.sig)});
        let gaps = |t: &pl::Trade| -> (f64, f64, Option<f64>, Option<f64>) {
            let rx = (l.t_rx as i64 - t.t_rx as i64) as f64 / 1e6;
            let ab = if l.idx.is_some() { a_ours - t.a() } else { f64::NAN };
            let fr = match (first_rx(&a.sig), first_rx(&t.sig)) { (Some(o), Some(x)) => Some((o as i64 - x as i64) as f64 / 1e6), _ => None };
            let ph = match (our_poh, poh(&t.sig)) { (Some((os, om)), Some((xs, xm))) => Some((os as f64 - xs as f64) * slot_ms + (om - xm)), _ => None };
            (rx, ab, fr, ph)
        };
        if let Some(x) = x {
            let (rx, ab, fr, ph) = gaps(x);
            j["x"] = ti(x); j["ms_after_x_rx"] = serde_json::json!(rx); j["ms_after_x_a"] = serde_json::json!(ab); j["ms_after_x_first"] = serde_json::json!(fr); j["ms_after_x_poh"] = serde_json::json!(ph);
        }
        if let Some((dt, dr)) = d {
            let (rx, ab, fr, ph) = gaps(dt);
            let mut dj = ti(dt); dj["drop_pct"] = serde_json::json!(dr * 100.0);
            j["d"] = dj; j["ms_after_d_rx"] = serde_json::json!(rx); j["ms_after_d_a"] = serde_json::json!(ab); j["ms_after_d_first"] = serde_json::json!(fr); j["ms_after_d_poh"] = serde_json::json!(ph);
            // the trades between the dump and our tx, and right after us: the instant bots = buys within 1 ms (feed) of the dump
            let between: Vec<&pl::Trade> = before.iter().copied().filter(|t| t.pos() > dt.pos()).collect();
            let near = |t: &pl::Trade| t.buy && (t.t_rx as i64 - dt.t_rx as i64).abs() <= 1_000_000;
            j["n_between"] = serde_json::json!(between.len());
            j["between"] = serde_json::json!(between.iter().take(8).map(|t| ti(t)).collect::<Vec<_>>());
            j["after"] = serde_json::json!(after.iter().take(4).map(|t| ti(t)).collect::<Vec<_>>());
            let ib: Vec<String> = between.iter().filter(|t| near(t)).map(|t| b58(&t.user)[..8].to_string()).collect();
            let ia: Vec<String> = after.iter().filter(|t| near(t)).map(|t| b58(&t.user)[..8].to_string()).collect();
            j["instant_before_us"] = serde_json::json!(ib);
            j["instant_after_us"] = serde_json::json!(ia);
            j["ahead_of_instant"] = if ib.is_empty() && ia.is_empty() { serde_json::Value::Null } else { serde_json::json!(ib.is_empty()) };
        }
        j
    }

    /// dip34 CR-EARNBACK (log-only): remember a cr_loss-skipped T2 trigger (signature) for the shadow's window on it
    fn ce_note(&mut self, sig: String, creator: Pk, mint: Pk, t: u64) {
        let ce = &mut self.ce;
        if ce.skipped.len() >= CE_MAX { ce.skipped.retain(|_, v| v.2.saturating_add(CE_KEEP_NS) >= t); }
        if ce.skipped.len() >= CE_MAX { ce.full += 1; return; }
        ce.skipped.insert(sig, (creator, mint, t));
    }

    /// dip34 CR-EARNBACK (log-only; nothing without --presend-live-cr-earn-log): every SHADOW record of a tx. A presend_arm on a
    /// cr_loss-skipped trigger is followed; its row c fill gives sol_in; its row c exit credits K x net_cheap x (live size / sol_in)
    /// to the creator's paper column (ps / pn) and writes presend_live_cr_paper; a window that ends without a row c fill is dropped.
    /// The creator gate's decision never reads the paper column
    pub fn on_shadow_rec(&mut self, rec: &serde_json::Value) {
        // dip45 (log-only): the shadow's paper arms / would-fills get the fleet flags (nothing with it off)
        if let Some(f) = self.fleet.as_mut() { f.on_shadow(rec); }
        // dip36 (log-only): the shadow's row c for FP-NOBOT's s_* inputs (nothing without the flag)
        if self.fp.is_some() { self.fpnb_shadow(rec); }
        // dip37 --presend-live-wh-learn paper: a wh_loss-skipped trigger's row c into the whale's ledger (nothing without it)
        self.wh_on_shadow(rec);
        if self.cfg.cr_earn <= 0.0 { return; }
        let Some(w) = rec["w"].as_u64() else { return };
        match rec["ev"].as_str() {
            Some("presend_arm") => {
                let Some(sig) = rec["sig"].as_str() else { return };
                if !self.ce.skipped.contains_key(sig) { return; }
                if self.ce.w.len() >= CE_MAX { self.ce.full += 1; return; }
                self.ce.w.insert(w, (sig.to_string(), None));
            }
            Some("presend_fill") => {
                if rec["row"].as_str().unwrap_or("c") != "c" { return; }
                if let Some(e) = self.ce.w.get_mut(&w) { if e.1.is_none() { e.1 = rec["entry"]["sol_in"].as_f64().filter(|x| *x > 0.0); } }
            }
            Some("presend_disarm") => {
                if self.ce.w.get(&w).is_some_and(|e| e.1.is_none()) { if let Some((sig, _)) = self.ce.w.remove(&w) { self.ce.skipped.remove(&sig); } }
            }
            Some("presend_exit") => {
                if rec["row"] != "c" { return; }
                let Some((sig, sol_in)) = self.ce.w.remove(&w) else { return };
                let Some((creator, mint, _)) = self.ce.skipped.remove(&sig) else { return };
                let Some(sol_in) = sol_in else { return };
                let net = rec["net_cheap"].as_f64().or_else(|| rec["pnl"].as_f64()).unwrap_or(0.0);
                let credit = (self.cfg.cr_earn * net * self.cfg.spend as f64 / sol_in * 1e9).round() as i64;
                let (n, sum, ps, pn, trade) = {
                    let mut g = self.sh.cr.lock().unwrap();
                    let h = g.entry(creator).or_default();
                    h.ps += credit;
                    h.pn += 1;
                    (h.n, h.sum, h.ps, h.pn, h.earn_trade(self.cfg.cr_loss_n, self.cfg.cr_loss))
                };
                self.ce.credits += 1;
                self.ce.credit_sum += credit;
                self.rec(serde_json::json!({"ev": "presend_live_cr_paper", "creator": b58(&creator), "mint": b58(&mint), "sig": sig, "w": w, "net_cheap": net,
                    "sol_in": sol_in, "k": self.cfg.cr_earn, "credit": credit as f64 / 1e9, "n": n, "sum": sum as f64 / 1e9, "ps": ps as f64 / 1e9, "pn": pn, "trade": trade}));
                self.line(format!("  PRESEND LIVE CREATOR EARN (log only) {} creator {} | shadow {:+.4} SOL -> credit {:+.4} | ledger {:+.4} over {} + paper {:+.4} ({}) -> {}",
                    b58(&mint), &b58(&creator)[..8], net, credit as f64 / 1e9, sum as f64 / 1e9, n, ps as f64 / 1e9, pn, if trade { "would trade" } else { "still blocked" }));
            }
            _ => {}
        }
    }

    /// dip45: the feed names for the fleet shadow's records (nothing with it off)
    pub fn fleet_feeds(&mut self, names: &[String]) { if let Some(f) = self.fleet.as_mut() { f.feeds(names.to_vec()); } }

    /// the shadow's presend_arm records of this tx (parity with the live triggers)
    pub fn on_shadow_arm(&mut self, rec: &serde_json::Value) {
        let k = (rec["mint"].as_str().unwrap_or("").to_string(), rec["sig"].as_str().unwrap_or("").to_string(), rec["j"].as_i64().unwrap_or(-1));
        if self.par.remove(&k).is_some() { self.st.parity_matched += 1; return; }
        self.st.parity_shadow_only += 1;
        self.rec(serde_json::json!({"ev": "presend_live_parity", "kind": "shadow_only", "mint": k.0, "sig": k.1, "j": k.2, "slot": rec["slot"], "idx": rec["idx"], "pct": rec["pct"]}));
    }

    /// the shadow has processed every slot <= `done` (it works >= 2 slots late, sorted): a live trigger of those slots it did not
    /// report is live-only
    pub fn shadow_done(&mut self, done: Option<u64>) { if let Some(d) = done { self.parity_sweep(d); } }

    /// live triggers of slots <= `upto` the shadow did not report: live-only
    fn parity_sweep(&mut self, upto: u64) {
        let old: Vec<(String, String, i64)> = self.par.iter().filter(|(_, (s, _))| *s <= upto).map(|(k, _)| k.clone()).collect();
        for k in old {
            if let Some((_, trig)) = self.par.remove(&k) {
                self.st.parity_live_only += 1;
                self.rec(serde_json::json!({"ev": "presend_live_parity", "kind": "live_only", "trig": trig}));
            }
        }
    }

    /// the 60 s status line's part
    pub fn status(&mut self) -> String {
        // dip63 part 3: PF1's own status line ("PF1 status: ..."; nothing until a PF1 key was in the control file)
        self.pf1_status();
        // dip26: the re-arm's part last ("" without it)
        let qs = self.quiet_status() + &self.v2_status() + &self.fee_status() + &self.rearm_status() + &self.ann_status() + &self.breaker_status() + &self.cr_status() + &self.wh_status() + &self.hl_status() + &self.bl_send_status() + &self.fp.as_ref().map(|f| f.status()).unwrap_or_default()
            + &self.fab.as_ref().map(|f| f.status()).unwrap_or_default() + &self.l38_status() + &self.s1_status() + &self.bd_status() + &self.wd_status()
            + &self.f2_status() + &self.q1.as_ref().map(|q| q.status()).unwrap_or_default() + &self.fleet.as_ref().map(|f| f.status()).unwrap_or_default() + &self.fu47.as_ref().map(|f| f.status()).unwrap_or_default() + &self.fl48_status() + &self.rg49_status() + &self.status43() + &self.b43_status() + &self.status46() + &self.pd7_status() + &self.g58_status() + &self.mh1_status() + &self.ss55_status() + &self.wf1_status() + &self.wf1l_status() + &self.bt_status() + &self.d61_status() + &self.rx62_status() + &self.lo62_status() + &self.cx62_status() + &self.rv62_status() + &self.v62_status() + &self.tm62_status() + &self.m62_status() + &self.hm1_status() + &self.q62_status() + &self.status63() + &self.rg65_status() + &self.cx68_status() + &self.mc68_status() + &self.mc3_status() + &self.bn1_status() + &self.sr1_status() + &self.sch69_status() + &self.lc71_status() + &self.ps73_status() + &self.fd94_status() + &self.rss73_status() + &self.pr75_status() + &self.tr75_status() + &self.e5f_status() + &self.mc2_status() + &self.cx2_status() + &self.alt79_status() + &self.lc1_status() + &self.kes_status() + &self.bb89_status();
        let (u50, u99) = self.st.us.pct();
        // dip90 part 3: the GATE TAP's part ("" with the tap off)
        let qs = qs + &self.gate90_status();
        let (b50, b99) = self.sh.build_us.lock().unwrap().pct();
        let mut lands: Vec<_> = self.st.landed.iter().collect(); lands.sort();
        let pp = |m: &FxHashMap<String, Cnt>| { let mut v: Vec<String> = m.iter().map(|(k, c)| format!("{k} {}/{}/{}/{}/{}/{}/{}", c[0], c[1], c[2], c[3], c[4], c[5], c[6])).collect(); v.sort(); v.join(", ") };
        format!(" | PRESEND LIVE{}{}: triggers {} armed {} (now {}) skips {:?} | attempts sent {} dry {} not-sent {:?} | results {:?} | per path sent/ok/6042/deadline/ata/other/unseen {} \
                 | per client {} | fills {}/{} (late {} unexpected {}) exits {} closed {} unsold {} | failed-attempt fees {:.6}/{:.6} SOL, fill fees {:.6}, tips {:.6} | acks {:?} | parity matched {} live-only {} shadow-only {} \
                 | held checks {} found {} | dip19: fills after an exit {} follow-up sells {} orphans {} unreadable reads {} | accounts kept open {} closed {} (close reads {} failed closes {}) \
                 | loop {:.1}/{:.1} us p50/p99, build {:.0}/{:.0} us{qs}",
            if self.cfg.dry { " DRY" } else { "" }, self.stopped.map(|w| format!(" STOPPED ({w})")).unwrap_or_default(), self.st.triggers, self.st.armed, self.armed.len(), self.st.skips,
            self.sh.sent.load(Ordering::Relaxed), self.sh.dry.load(Ordering::Relaxed), self.sh.skips.lock().unwrap(), lands, pp(&self.st.per_path), pp(&self.st.per_client), self.st.fills,
            self.cfg.max_fills, self.st.late_fills, self.st.unexpected, self.st.exits, self.st.closed, self.st.unsold, self.st.fees as f64 / 1e9, self.cfg.fee_budget as f64 / 1e9, self.st.fee_fills as f64 / 1e9,
            self.st.tips as f64 / 1e9, pl::ack_counts(), self.st.parity_matched, self.st.parity_live_only, self.st.parity_shadow_only, self.st.held_checks, self.st.held_found,
            self.st.after_exit, self.st.follow_ups, self.st.orphans, self.st.unreadable, self.atas.len(), self.st.ata_closed, self.st.ata_reads, self.st.ata_close_fail,
            u50, u99, b50, b99)
    }

    /// dip20 QUIET's part of the status line ("" without it: dip19's line)
    fn quiet_status(&self) -> String {
        let Some(q) = self.qt.as_ref() else { return String::new() };
        let (s50, s99) = q.sig_us.pct();
        let now = arbx::feeds::clock::now_ns();
        let rule = if !q.cfg.skip { "off".to_string() } else if q.arm_on(now) { "on".to_string() } else if q.pre == PreSt::Running { format!("off (preload running; warm-up until {})", ts_pkt(q.arm_at())) }
            else { format!("off (warm-up until {})", ts_pkt(q.arm_at())) };
        format!(" | QUIET: skips {} (would-skip in the warm-up {}) stops {} | arm rule {rule} | signals {} ({s50:.1}/{s99:.1} us p50/p99){}{} | watches {}",
            q.skips, q.warm_would, q.stops, q.signals,
            q.book.as_ref().map(|b| format!(" | book {} dumps {} sellers ~{:.1} MB", b.dumps(), b.sellers(), b.mem_bytes() as f64 / 1e6)).unwrap_or_default(),
            match q.pre { PreSt::Off => String::new(), PreSt::Running => " | preload running".into(), PreSt::Done => format!(" | preload done ({:.0} s, {:.1} h)", q.pre_info["secs"].as_f64().unwrap_or(0.0), q.covered_ns as f64 / 3.6e12),
                PreSt::Failed => " | preload FAILED (warm-up)".into() },
            q.watch.values().map(|v| v.len()).sum::<usize>())
            // dip21: only with the book / the journal (dip20's line otherwise)
            + &q.cfg.book.as_ref().filter(|_| q.cfg.state.is_none()).map(|_| format!(" | history: book loaded {} (source {})", q.state_info["dumps"].as_u64().unwrap_or(0),
                q.state_info["source"].as_str().unwrap_or("?"))).unwrap_or_default()
            + &q.cfg.state.as_ref().map(|_| {
                let j = q.jstats.lock().unwrap_or_else(|e| e.into_inner());
                format!(" | state: loaded {} saved {} ({} flushes){}", q.state_info["dumps"].as_u64().unwrap_or(0), j.dumps, j.flushes,
                    if j.errors > 0 { format!(" WRITE ERRORS {} ({})", j.errors, j.first_err.clone().unwrap_or_default()) } else { String::new() })
            }).unwrap_or_default()
    }

    /// dip24: the rolling fee budget's part of the status line
    fn fee_status(&self) -> String {
        format!(" | fees 24 h {:.4}/{:.4} SOL{}{}", self.fee_24h as f64 / 1e9, self.cfg.fee_budget as f64 / 1e9, if self.fee_paused { " PAUSED" } else { "" },
            if self.fee_pauses > 0 { format!(" (pauses {})", self.fee_pauses) } else { String::new() })
    }

    /// dip27's part of the status line, LAST ("" without --presend-live-ann on; the lone-whale skips are in the skips map)
    /// dip32 the creator gate's part of the status line ("" when off)
    fn cr_status(&self) -> String {
        if !self.cfg.cr_on() { return String::new(); }
        let sk = |w: &str| self.st.skips.get(w).copied().unwrap_or(0);
        let earn = if self.cfg.cr_earn > 0.0 { format!(", earn-log credits {} ({:+.3} SOL)", self.ce.credits, self.ce.credit_sum as f64 / 1e9) } else { String::new() };
        format!(" | CREATORS {}: skips loss {} unfollowed {}{earn}", self.sh.cr.lock().unwrap().len(), sk("cr_loss"), sk("cr_unfollowed"))
    }

    /// dip31 the circuit breaker's part of the status line ("" when off)
    fn breaker_status(&self) -> String {
        if !self.cfg.breaker.on() { return String::new(); }
        let left = self.sh.brk_until.load(Ordering::Relaxed).saturating_sub(arbx::fast::mono_ns());
        format!(" | BREAKER {}: trips {}{}", self.bk62_cur().spec(), self.sh.brk_trips.load(Ordering::Relaxed),
            if left > 0 { format!(", PAUSED {:.1} min more", left as f64 / 60e9) } else { String::new() })
    }

    fn ann_status(&self) -> String {
        if !self.cfg.ann { return String::new(); }
        format!(" | ANN (log-only): ctx85 would-skip fills {} | st-safe would-block fills {} | group-risk would-block fills {} | landing-guard would-fail fills {} | hold clocks {} wallets",
                self.st.ann_ctx85, self.st.ann_st, self.st.ann_grp, self.st.ann_guard, self.det.clocks())
    }

    /// dip23 v2's part of the status line ("" without --presend-live-quiet-v2-log)
    fn v2_status(&self) -> String {
        let Some(v) = self.v2.as_ref() else { return String::new() };
        format!(" | QUIET v2 (log-only): arms skip/keep {}/{} skips skip/keep {}/{} | ring {} tokens {} trades", self.st.v2_arm[0], self.st.v2_arm[1], self.st.v2_skip[0], self.st.v2_skip[1],
            v.tokens(), v.entries())
    }

    /// dip23 v2's totals for run_end (None without it)
    fn v2_json(&self) -> Option<serde_json::Value> {
        let v = self.v2.as_ref()?;
        Some(serde_json::json!({"arm_skip": self.st.v2_arm[0], "arm_keep": self.st.v2_arm[1], "skip_skip": self.st.v2_skip[0], "skip_keep": self.st.v2_skip[1],
            "ring_tokens": v.tokens(), "ring_trades": v.entries(), "rule": {"n_max": pq::V2_N_MAX, "high_tol": pq::V2_HIGH_TOL}}))
    }

    /// dip20 QUIET's totals for run_end (None without it)
    fn quiet_json(&self) -> Option<serde_json::Value> {
        let q = self.qt.as_ref()?;
        let (s50, s99) = q.sig_us.pct();
        let mut j = serde_json::json!({"cfg": q.cfg.json(), "skips": q.skips, "stops": q.stops, "warm_would": q.warm_would, "signals": q.signals, "sig_us_p50": s50, "sig_us_p99": s99,
            "arm_rule_on_at": q.arm_at(), "covered_ns": q.covered_ns, "preload": q.pre_info, "book": q.book.as_ref().map(|b| serde_json::json!({"dumps": b.dumps(), "sellers": b.sellers(),
            "mem_mb": b.mem_bytes() as f64 / 1e6, "stats": format!("{:?}", b.st)})), "cohort": q.coh.len(), "fbots": q.fb.len()});
        // dip21: only with the journal / the book (dip20's totals otherwise)
        if q.cfg.state.is_some() || q.cfg.book.is_some() { j["state"] = q.state_info.clone(); }
        Some(j)
    }

    /// the run's end: the sender stopped, unresolved attempts resolved as unseen, the records written; the totals (run_end)
    pub fn finish(&mut self, slot_now: u64, first: Option<&FxHashMap<u64, (u64, u16)>>) -> serde_json::Value {
        self.stop("run_end");
        // dip63 part 3: PF1's paper windows still open are written with the tape so far
        self.pf1_finish();
        // dip37: the whale ledger for the next run (and its counts for run_end)
        let whj = self.wh_finish();
        let hlj = self.hl_finish();
        // dip32: the creator histories for the next run
        if let Some(p) = self.cfg.cr_state.clone() {
            let m = self.sh.cr.lock().unwrap().clone();
            match cr_save(&m, &p) {
                Ok(n) => self.line(format!("  PRESEND LIVE CREATOR GATE: {n} creators saved to {p}")),
                Err(e) => self.line(format!("  PRESEND LIVE CREATOR GATE: NOT saved to {p}: {e:#}")),
            }
        }
        // dip28: the hold clocks for the next run (after the stop: no trade waits on it)
        if let Some(p) = self.cfg.holds_state.clone() {
            match holds_save(&self.det, &p, slot_now) {
                Ok(n) => self.line(format!("  PRESEND LIVE HOLD CLOCKS: {n} wallets saved to {p}")),
                Err(e) => self.line(format!("  PRESEND LIVE HOLD CLOCKS: NOT saved to {p}: {e:#}")),
            }
        }
        self.sh.stop.store(true, Ordering::SeqCst);
        // dip15: never block the run's end on the sender thread (up to 2 s for it to leave its loop, else it is not joined)
        if let Some(h) = self.thread.take() {
            let t = Instant::now();
            while !self.sh.exited.load(Ordering::SeqCst) && t.elapsed() < Duration::from_secs(2) { std::thread::sleep(Duration::from_millis(10)); }
            if self.sh.exited.load(Ordering::SeqCst) { let _ = h.join(); }
            else { self.line("  PRESEND LIVE: the sender thread had not left its loop at the run end (not joined; the process exit ends it)".into()); }
        }
        self.drain_atts();
        let pend: Vec<[u8; 64]> = self.atts.iter().filter(|(_, (_, d))| !*d).map(|(k, _)| *k).collect();
        for sig in pend {
            // dip63: a setup left over: its own book
            if self.atts.get(&sig).is_some_and(|(a, _)| a.sp.as_ref().is_some_and(|s| s.setup)) { self.setup_unseen63(&sig); continue; }
            if let Some((att, done)) = self.atts.get_mut(&sig) { *done = true; let att = att.clone(); self.resolve(&att, "unseen"); self.lands.push(Land { att, res: "unseen".into(), err: String::new(), fee: 0, slot: 0, idx: None, t_rx: 0, at: Instant::now() }); }
        }
        for l in std::mem::take(&mut self.lands) { let mut r = self.land_rec(&l, first); self.land_rec63(&mut r, &l); self.rec(r); }
        // dip46: the probes' last records (nothing with its flags off)
        self.p46_flush();
        self.parity_sweep(u64::MAX);
        let _ = slot_now;
        let line = self.status();
        eprintln!("=== DIP PRESEND LIVE:{line}");
        let mut fin = serde_json::json!({"cfg": self.cfg.json(), "triggers": self.st.triggers, "armed": self.st.armed, "skips": self.st.skips, "disarms": self.st.disarms, "sent": self.sh.sent.load(Ordering::Relaxed),
            "dry": self.sh.dry.load(Ordering::Relaxed), "not_sent": *self.sh.skips.lock().unwrap(), "results": self.st.landed, "per_path": self.st.per_path, "per_client": self.st.per_client,
            "fills": self.st.fills, "late_fills": self.st.late_fills, "unexpected": self.st.unexpected, "exits": self.st.exits, "closed": self.st.closed, "unsold": self.st.unsold, "fees_failed": self.st.fees,
            "fees_fills": self.st.fee_fills, "tips": self.st.tips, "acks": pl::ack_counts(), "parity": {"matched": self.st.parity_matched, "live_only": self.st.parity_live_only,
            "shadow_only": self.st.parity_shadow_only}, "held_checks": self.st.held_checks, "held_found": self.st.held_found, "stopped": self.stopped,
            "dip19": {"after_exit": self.st.after_exit, "follow_ups": self.st.follow_ups, "orphans": self.st.orphans, "unreadable": self.st.unreadable, "ata_open": self.atas.len(),
                "ata_closed": self.st.ata_closed, "ata_reads": self.st.ata_reads, "ata_close_fail": self.st.ata_close_fail}});
        // dip62e: dust orphans, only when one was seen (the record is dip62d's otherwise)
        if self.st.dust > 0 { fin["dip19"]["dust"] = self.st.dust.into(); }
        // dip63: only once a profile / A/B try or a setup went out
        if let Some(j) = self.json63() { fin["send63"] = j; }
        // dip20: only with QUIET (dip19's totals otherwise)
        // dip21: the journal's last records and stop marker; the writer drains and exits (up to 3 s: the run's end never waits longer)
        let jr = self.qt.as_mut().filter(|q| q.jtx.is_some()).map(|q| q.close_journal(Duration::from_secs(3)));
        if let Some(mut j) = self.quiet_json() {
            if let (Some((saved, dropped)), Some(q)) = (jr, self.qt.as_ref()) {
                let st = q.jstats.lock().unwrap_or_else(|e| e.into_inner()).clone();
                j["state"]["end"] = serde_json::json!({"saved_at_end": saved, "dropped_open_windows": dropped, "lines": st.lines, "dumps": st.dumps, "bytes": st.bytes,
                    "flushes": st.flushes, "syncs": st.syncs, "errors": st.errors, "first_err": st.first_err, "writer_done": st.done, "compacted": st.compacted,
                    "compact_lines": st.compact_lines, "compact_bytes_before": st.compact_bytes_before, "compact_bytes_after": st.compact_bytes_after, "compact_ms": st.compact_ms});
                self.line(format!("  QUIET state: {} dumps saved this run ({} at the end; {} windows still open dropped), {} flushes{}", st.dumps, saved, dropped, st.flushes,
                    if st.errors > 0 { format!(", WRITE ERRORS {}: {}", st.errors, st.first_err.unwrap_or_default()) } else { String::new() }));
            }
            fin["quiet"] = j;
        }
        // dip23: only with the v2 log flag
        if let Some(j) = self.v2_json() { fin["quiet_v2"] = j; }
        // dip26: only with the re-arm on (its realized split is completed in run_end once the realized lookups are in: dipmode)
        if let Some(j) = self.rearm_json() { fin["rearm"] = j; }
        // dip34: only with a log flag on
        if let Some(j) = self.l34_json() { fin["dip34_log"] = j; }
        // dip35: only with the fam log on
        if let Some(j) = self.l35_json() { fin["dip35_log"] = j; }
        // dip36: only with the FP-NOBOT log on / the blocklist
        if let Some(f) = self.fp.as_mut() { fin["dip36_fpnb"] = f.finish(); }
        if let Some(j) = whj { fin["wh_ledger"] = j; }
        if let Some(j) = hlj { fin["hl_ledger"] = j; }
        if let Some(b) = &self.bl {
            fin["blocklist"] = b.json();
            // dip37c: the per-send check's counts (only with it)
            if self.cfg.blocklist_send {
                let a = |x: &[AtomicU64; 2]| serde_json::json!({"t2": x[0].load(Ordering::Relaxed), "rearm": x[1].load(Ordering::Relaxed)});
                fin["blocklist"]["send"] = serde_json::json!({"live": self.sh.bl_send_live.load(Ordering::Relaxed), "withheld": a(&self.sh.bl_withheld), "would": a(&self.sh.bl_would)});
                // dip110: only while "blocklist_send_ra" is set
                if let Some(x) = self.sh.f47.bl_send_ra() { fin["blocklist"]["send"]["ra"] = if x { "live" } else { "log" }.into(); }
            }
        }
        // dip37: only with the fee A/B on (its realized part is completed in run_end once the realized lookups are in: dipmode)
        if let Some(f) = &self.fab { fin["fee_ab"] = f.json(); }
        // dip38: only with its logs on (the chains / ledgers saved)
        if let Some(j) = self.l38_finish() { fin["dip38_log"] = j; }
        if let Some(j) = self.s1_finish() { fin["s1"] = j; }
        if let Some(j) = self.bd_finish() { fin["botdepth"] = j; }
        if let Some(j) = self.wd_finish() { fin["widedumper"] = j; }
        // dip42: only with them on (Q1: its thread saves the wallet history and answers)
        if let Some(j) = self.f2_finish() { fin["fam2"] = j; }
        if let Some(j) = self.q1.as_mut().and_then(|q| q.finish()) { fin["q1"] = j; }
        // dip45 (log-only)
        if let Some(j) = self.fleet.as_mut().and_then(|f| f.finish()) { fin["fleet"] = j; }
        // dip43: only when an option is given / something happened (the exit shadows still open are written)
        if let Some(j) = self.finish43() { fin["dip43"] = j; }
        // dip43 B: only with an item on
        if let Some(j) = self.b43_finish() { fin["b43"] = j; }
        // dip46: only with its flags (probe totals by kind, probe fees, the A/B's counts)
        if let Some(j) = self.finish46() { fin["dip46"] = j; }
        // dip52: only with the flag (the open windows' records, the list's last save)
        if let Some(j) = self.pd7_finish() { fin["predl7"] = j; }
        // dip53: only with the flag (the mh1 thread's last hour and totals)
        if let Some(j) = self.mh1_finish() { fin["mh1"] = j; }
        // dip55: only with a sell flag (the sell arms' landing shares, ms and realized P&L)
        if let Some(j) = self.ss55_finish() { fin["sell_stats"] = j; }
        // dip56: only with the flag (the wf1 thread's last hour and totals)
        // dip62: the live totals first (its last tick drains the thread's messages); only with the interlock
        if let Some(j) = self.wf1l_finish() { fin["wf1_live"] = j; }
        if let Some(j) = self.wf1_finish() { fin["wf1"] = j; }
        // dip57: only with its flags (the bt thread's last hour and totals; the live totals per kind)
        if let Some(j) = self.bt_finish() { fin["bt"] = j; }
        // dip61: only once one of its values is or was set
        if let Some(j) = self.d61_finish() { fin["dip61"] = j; }
        // dip62f: only once a re-arm exit value is or was set
        if let Some(j) = self.rx62_finish() { fin["dip62f"] = j; }
        // dip62g: only once "lanes_off" is or was set
        if let Some(j) = self.lo62_finish() { fin["dip62g"] = j; }
        // dip62h: only once the creator-exit annotation is or was on
        if let Some(j) = self.cx62_finish() { fin["dip62h"] = j; }
        // dip62i: only with the PD7 rival gate's flag
        if let Some(j) = self.rv62_finish() { fin["dip62i"] = j; }
        // dip62j: only once the hot key changed the breaker's rule
        if let Some(j) = self.bk62_finish() { fin["dip62j"] = j; }
        // dip62k: only with the value-list flag
        if let Some(j) = self.v62_finish() { fin["dip62k"] = j; }
        // dip62l: only with the TOOLMARK flag
        if let Some(j) = self.tm62_finish() { fin["dip62l"] = j; }
        // dip65: the rug guard's totals (only once a dip65 key was in the control file)
        if let Some(j) = self.rg65_finish() { fin["dip65"] = j; }
        // dip89: BUNDLEBAIT's totals (only once a mode key read log / live)
        if let Some(j) = self.bb89_finish() { fin["dip89_bundlebait"] = j; }
        if let Some(j) = self.cx68_finish() { fin["dip68_crowdexit"] = j; }
        if let Some(j) = self.mc68_finish() { fin["dip68_mc1"] = j; }
        if let Some(j) = self.mc3_finish() { fin["dip87_mc3"] = j; }
        if let Some(j) = self.bn1_finish() { fin["dip90_bouncer"] = j; }
        if let Some(j) = self.sr1_finish() { fin["dip90_seer"] = j; }
        if let Some(j) = self.bh90_finish() { fin["dip90_behind"] = j; }
        if let Some(j) = self.gate90_finish() { fin["dip90_gate"] = j; }
        if let Some(j) = self.rec91_finish() { fin["dip91_rec"] = j; }
        if let Some(j) = self.rec1_finish() { fin["dip92_recon"] = j; }
        if let Some(j) = self.sp1_finish() { fin["dip94_sp1"] = j; }
        if let Some(j) = self.fd94_finish() { fin["dip94_fd_sell"] = j; }
        if let Some(j) = self.pp1_finish() { fin["dip95_pool"] = j; }
        if let Some(j) = self.sl1_finish() { fin["dip100_seller"] = j; }
        if let Some(j) = self.sl2_finish() { fin["dip111_seller2"] = j; }
        if let Some(j) = self.sw1_finish() { fin["dip112_sweep"] = j; }
        if let Some(j) = self.mk2_finish() { fin["dip115_markhor2"] = j; }
        if let Some(j) = self.crew_finish() { fin["dip118_crew"] = j; }
        if let Some(j) = self.cv_finish() { fin["dip121_cv"] = j; }
        if let Some(j) = self.mk2p_finish() { fin["dip115_markhor2_pools"] = j; }
        if let Some(j) = self.fs98_finish() { fin["dip98_flag_size"] = j; }
        if let Some(j) = self.sz1_finish() { fin["dip104_sizer"] = j; }
        if let Some(j) = self.sch69_finish() { fin["dip69_sch"] = j; }
        if let Some(j) = self.lc71_finish() { fin["dip71_lc"] = j; }
        if let Some(j) = self.ps73_finish() { fin["dip73_sell"] = j; }
        if let Some(j) = self.rss73_finish() { fin["dip73_rss"] = j; }
        if let Some(j) = self.pr75_finish() { fin["dip75_prune"] = j; }
        if let Some(j) = self.tr75_finish() { fin["dip75_tier"] = j; }
        // dip75 E5F: its open shadow windows end here (their records before the paper's final settle)
        if let Some(j) = self.e5f_finish() { fin["dip75_e5f"] = j; }
        // dip78 MC2: its open windows end here (their records before the paper's final settle)
        if let Some(j) = self.mc2_finish() { fin["dip78_mc2"] = j; }
        if let Some(j) = self.lc1_finish() { fin["dip81_lc1"] = j; }
        if let Some(j) = self.kes_finish_run() { fin["dip82_kestrel"] = j; }
        // dip79: only once their keys were in the control file
        if let Some(j) = self.cx2_finish() { fin["dip79_crowdexit2"] = j; }
        if let Some(j) = self.alt79_finish() { fin["dip79_buy_alt"] = j; }
        // dip70 PAPER: its final settle and per-arm numbers (only once a paper key was in the control file)
        if let Some(j) = self.pp70_finish() { fin["dip70_paper"] = j; }
        if let Some(j) = self.gd67_finish() { fin["dip67"] = j; }
        // dip62m: only with a SPLIT / DEVX list flag
        if let Some(j) = self.m62_finish() { fin["dip62m"] = j; }
        // dip62n: the HM1 kind (only with its preload flag)
        if let Some(j) = self.hm1_finish() { fin["dip62n"] = j; }
        if let Some(j) = self.q62_finish() { fin["dip62q"] = j; }
        // dip62m: the risk keys, only once one was read
        if let Some(j) = self.r62_finish() { fin["dip62m_risk"] = j; }
        fin
    }

    /// dip37: the fee A/B's realized P&L per arm (x group) once the realized lookups are in, and its summary line (None with it off)
    pub fn fee_ab_end(&self) -> Option<(serde_json::Value, String)> { self.fab.as_ref().map(|f| (f.realized_json(), f.end_line())) }

    /// dip37: a window's fee arm at its arm (None with the A/B off; the arm is remembered for its positions' realized lookups)
    fn fab_assign(&mut self, id: u64) -> Option<u8> {
        let fs = self.fab.as_mut()?;
        let a = self.cfg.fab.assign(id, arbx::feeds::clock::now_ns());
        fs.armed[a as usize] += 1;
        fs.wins.insert(id, a);
        Some(a)
    }

    /// dip37: an arm record's fee fields: the window's arm and that arm's values (B's apply only on its listed leaders; nothing when off)
    fn fab_arm_rec(&self, r: &mut serde_json::Value, arm: Option<u8>) {
        let Some(a) = arm else { return };
        let f = &self.cfg.fab;
        r["fee_arm"] = psfeeab::ARMS[a as usize].into();
        if a == 1 {
            r["cu_price"] = f.cu_price.into(); r["cu_limit"] = f.cu_limit.unwrap_or(self.cfg.cu_limit).into(); r["tip"] = f.tip.or(self.cfg.tip).into();
            r["ab_clients"] = f.clients.clone().into();
        } else {
            r["cu_price"] = self.cfg.cu_price.into(); r["cu_limit"] = self.cfg.cu_limit.into(); r["tip"] = self.cfg.tip.into();
        }
    }

    /// dip19 (fix 4): the mints the run's end reads: every mint pre-send filled or found holding, every account of ours still open,
    /// every read left unreadable or unanswered, every window that never settled; with the slot the read must reach (its last fill /
    /// read, its quiet slot) and its launch when known
    fn end_list(&self) -> Vec<(Pk, u64, Option<Launch>)> {
        let mut m: FxHashMap<Pk, u64> = self.ends.clone();
        for (k, a) in &self.atas { let e = m.entry(*k).or_default(); *e = (*e).max(a.min_slot); }
        for (_, c) in &self.retry { if let Cmd::Read { mint, min_slot, .. } = c { let e = m.entry(*mint).or_default(); *e = (*e).max(*min_slot); } }
        // a window read whose answer never came, a window that never settled (the run stopped first): a fill the feed missed there
        for (k, s) in &self.reading { let e = m.entry(*k).or_default(); *e = (*e).max(*s); }
        for w in self.wins.values().filter(|w| w.sent > 0) { let e = m.entry(w.mint).or_default(); *e = (*e).max(w.last_deadline.max(w.quiet)); }
        let mut v: Vec<(Pk, u64, Option<Launch>)> = m.into_iter().map(|(k, s)| (k, s.max(self.sl1_last_out(&k)), self.launches.get(&k).cloned())).collect();
        v.sort_by_key(|x| x.0);
        v
    }

    /// dip19 (fix 4): the run's end, after finish() (the sender stopped, no position open): every mint of end_list gets one CONFIRMED
    /// read (a node at its slot), all at once: a balance is sold now (one last sell, 15 s, the account closed with it: no attempt can
    /// land any more), an empty account closed (rent back); anything still held or unreadable is HELD-AT-EXIT (Telegram critical,
    /// the --sell-held command), as the reactive bot's EXIT CHECK. First: the probe's reads / closes under way (<= 20 s), the
    /// UNSOLD retries (<= 30 s, then they give up: <= 40 s), every attempt's deadline passed (<= 10 s). -> its JSON (run_end)
    pub async fn end_drain(&mut self) -> serde_json::Value {
        let list = self.end_list();
        if self.cfg.dry || list.is_empty() { return serde_json::json!({"mints": 0}); }
        if self.q.is_some() { return serde_json::json!({"mints": list.len(), "test": true}); }
        let Some(path) = self.path.clone() else { return serde_json::json!({"mints": list.len(), "error": "no send path"}) };
        eprintln!("  PRESEND LIVE END CHECK: {} mint(s) (filled / found holding / left open / unread): a confirmed read each, a balance sold, an empty account closed ...", list.len());
        let t = Instant::now();
        while self.tasks.load(Ordering::SeqCst) > 0 && t.elapsed() < Duration::from_secs(20) { tokio::time::sleep(Duration::from_millis(200)).await; }
        if UNSOLD_BG.load(Ordering::SeqCst) > 0 {
            eprintln!("  PRESEND LIVE END CHECK: {} UNSOLD retry(ies) still running: up to 30 s more, then they give up", UNSOLD_BG.load(Ordering::SeqCst));
            let t = Instant::now();
            while UNSOLD_BG.load(Ordering::SeqCst) > 0 && t.elapsed() < Duration::from_secs(30) { tokio::time::sleep(Duration::from_millis(500)).await; }
            SELL_GIVEUP.store(true, Ordering::SeqCst);
            let t = Instant::now();
            while UNSOLD_BG.load(Ordering::SeqCst) > 0 && t.elapsed() < Duration::from_secs(40) { tokio::time::sleep(Duration::from_millis(250)).await; }
        }
        let need = list.iter().map(|x| x.1).max().unwrap_or(0) + 3;
        let t = Instant::now();
        while self.sh.cur_slot() < need && t.elapsed() < Duration::from_secs(10) { tokio::time::sleep(Duration::from_millis(200)).await; }
        let mut set = tokio::task::JoinSet::new();
        for (m, min, launch) in list {
            let (key, rpc, path, out, user, price) = (self.key.clone(), self.rpc.clone(), path.clone(), self.out.clone(), self.user, self.cfg.cu_price);
            set.spawn(async move { end_one(key, user, rpc, path, m, min, launch, price, out).await });
        }
        let (mut n, mut sold, mut closed, mut held, mut unread, mut close_failed) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
        while let Some(r) = set.join_next().await {
            let Ok((m, first, act, last)) = r else { continue };
            n += 1;
            match act { "sold" => sold += 1, "closed" => closed += 1, "close_failed" => close_failed += 1, _ => {} }
            self.rec(serde_json::json!({"ev": "presend_live_end_check", "mint": b58(&m), "read": first.show(), "action": act, "after": last.show()}));
            match last {
                t if t.zero_at().is_some() => {}
                crate::Tok::Unknown => {
                    unread += 1;
                    eprintln!("  HELD-AT-EXIT? (pre-send) mint={} tokens=UNREADABLE (confirmed reads failed) — check by hand, sell with --sell-held {}", b58(&m), b58(&m));
                    tg::raise(arbx::alerts::Level::Critical, "snipe_held_at_exit", &b58(&m), "🚨", "HELD-AT-EXIT? (pre-send, unreadable)", arbx::alerts::format::Body::new()
                        .raw(format!("mint {}", tg::mint_link(&m))).code("sell by hand: --sell-held", b58(&m)), false);
                }
                t => {
                    held += 1;
                    eprintln!("  HELD-AT-EXIT (pre-send) mint={} tokens={} — sell by hand: --sell-held {}", b58(&m), t.show(), b58(&m));
                    tg::raise(arbx::alerts::Level::Critical, "snipe_held_at_exit", &b58(&m), "🚨", "HELD-AT-EXIT (pre-send)", arbx::alerts::format::Body::new()
                        .raw(format!("mint {}", tg::mint_link(&m))).kv("tokens", t.show()).code("sell by hand: --sell-held", b58(&m)), false);
                }
            }
        }
        eprintln!("  PRESEND LIVE END CHECK: {n} mint(s) read at confirmed: {sold} sold now, {closed} empty account(s) closed{}, {held} held / {unread} unreadable",
            if close_failed > 0 { format!(" ({close_failed} close(s) failed: rent only)") } else { String::new() });
        serde_json::json!({"mints": n, "sold": sold, "closed": closed, "close_failed": close_failed, "held": held, "unreadable": unread})
    }
}

/// dip19 (fix 4): one mint at the run's end: its confirmed read, then (end_act) one last sell (the account closed with it) / the
/// close of an empty account / nothing; -> (mint, the read, what was done, the account after it)
#[allow(clippy::too_many_arguments)]
async fn end_one(key: Arc<SigningKey>, user: Pk, rpc: Arc<rpc::Rpc>, path: Arc<send::Path>, m: Pk, min: u64, launch: Option<Launch>, price: u64, out: crossbeam_channel::Sender<Out>)
    -> (Pk, crate::Tok, &'static str, crate::Tok) {
    let ata = pda::ata(&user, &m, &pda::TOKEN_2022);
    let first = tok_read_retry(&rpc, &ata, "confirmed", min, 6).await;
    match end_act(first) {
        EndAct::Nothing => (m, first, "none", first),
        EndAct::Unreadable => (m, first, "unreadable", first),
        EndAct::Close => {
            let (_, slot, _) = close_ata(&key, user, &rpc, &path, &m, price, &out).await;
            match slot { Some(s) => (m, first, "closed", crate::Tok::Closed(s)), None => (m, first, "close_failed", first) }
        }
        EndAct::Sell(n) => {
            let launch = match launch { Some(l) => l, None => resolve_launch(&rpc, &m).await.0 };
            eprintln!("  PRESEND LIVE EXIT-SELL mint={} tokens={n} — one last sell before the exit (the account closed with it: no attempt can land any more)", b58(&m));
            let o = SellOpts { read_first: false, wait: Duration::from_secs(2), deadline: Duration::from_secs(15), bg: false, t_decision: None, keep_ata: false };
            let s = sell_until_zero(&key, user, &rpc, &path, &launch, &ata, Some(n), n, min, o).await;
            // what these sells returned, into the run's realized total (a position's buys were booked when it closed)
            let mut back = 0i64;
            for (sig, seen, _) in &s.sigs { if let Some((d, _, _)) = tx_payer(&rpc, sig, if *seen { 6 } else { 2 }).await { back += d; } }
            if back != 0 { ACCT.realized.fetch_add(back, Ordering::SeqCst); }
            let _ = out.send(Out::Rec(serde_json::json!({"ev": "presend_live_end_sell", "mint": b58(&m), "tokens": n, "sold_at": s.sold_at, "sell_sigs": s.sigs, "back": back})));
            match s.sold_at {
                Some(c) => (m, first, "sold", crate::Tok::Closed(c)),
                None => { let after = tok_read_retry(&rpc, &ata, "confirmed", min, 3).await; (m, first, "sell_failed", after) }
            }
        }
    }
}


// dip70: also paper_replay's engine mode (ps70_paper::replay_main): the same probe, no sender thread, no send path, no RPC
#[cfg_attr(not(test), allow(dead_code))]
impl PsLive {
    /// tests: the probe without its threads, send path or RPC; the attempts are injected (as the sender registers them), the
    /// records read back from the writer's channel
    fn for_test(cfg: Cfg, user: Pk) -> (PsLive, crossbeam_channel::Sender<Att>, crossbeam_channel::Receiver<Out>) {
        let cfg_quiet = cfg.quiet.clone();
        let v2_log = cfg.quiet_v2_log;
        let fab_on = cfg.fab.on;
        let h2_on = cfg.m2seen_on();
        // dip26: the re-arm as its flags say
        let rearm = cfg.rearm.on.then(|| psrearm::Rearm::new(cfg.rearm.clone()));
        let l34 = L34::new(&cfg);
        let (out, orx) = crossbeam_channel::unbounded();
        // dip36: FP-NOBOT inline (every message handled at once; no thread, no tap)
        let fp = pslog36::Fp::start(&cfg, user, &out, true).unwrap();
        let bl = cfg.blocklist.as_deref().map(|p| psblock::Blocklist::load(p).unwrap());
        // dip39: the bot depth gate's list (fail open on a bad one, as a run)
        let bd = cfg.bd.map(|g| psbd::Bd::open(g, cfg.bd_list.as_deref(), cfg.bd_state.as_deref(), &user));
        // dip41: the dumper ledger + the WIDE-DUMPER tier (as a run)
        let wd = cfg.dl_on.then(|| psdl::Wd::open(cfg.wd, cfg.wd_live, cfg.qf, cfg.qf_filt, cfg.qf_live, cfg.wd_size, cfg.dl_state.as_deref()));
        // dip42: FAM2's book; Q1 inline (every message handled at once; no thread)
        let f2 = cfg.f2.clone().map(psfam2::Fam2::new);
        let q1 = cfg.q1.clone().map(|c| psq1::Q1Tap::start(c, user, &out, true));
        let fleet = cfg.fleet.clone().map(|c| ps45_fleet::FleetTap::start(c, user, &out, true));
        // dip38: the anti-bait log with the tests' queue (no task, no RPC)
        let l38 = pslog38::L38::new(&cfg, None).unwrap();
        let (atx, arx) = crossbeam_channel::unbounded();
        let (mtx, _) = tokio::sync::mpsc::unbounded_channel();
        let sh = Arc::new(Shared { wins: Mutex::new(Vec::new()), stop: AtomicBool::new(false), pause_reactive: AtomicBool::new(false), pause_pos: AtomicBool::new(false), pause_fee: AtomicBool::new(false),
            brk_until: AtomicU64::new(0), brk_losses: Mutex::new(VecDeque::new()), brk_trips: AtomicU64::new(0), brk_cur: Default::default(), bl_send_live: AtomicBool::new(true), bl_withheld: Default::default(), bl_would: Default::default(), bd: Default::default(), cr: Mutex::new(FxHashMap::default()), wh: Mutex::new(Default::default()), hl: Mutex::new(FxHashMap::default()),
            slot: AtomicU64::new(0), seq: AtomicU64::new(0), sent: AtomicU64::new(0), dry: AtomicU64::new(0), exited: AtomicBool::new(true), skips: Mutex::new(FxHashMap::default()),
            build_us: Mutex::new(Ring::default()), g43: Default::default(), p46: Default::default(), f47: Default::default(), rf: Default::default(), rg: Default::default(), rv7: Default::default(),
            sp63: pssend63::Sh63::test(), pf1: Default::default(), m2: Default::default(), lc1: Default::default(), kes: Default::default() });
        sh.bd.live.store(cfg.bd_live, Ordering::SeqCst);
        let mut det = pl::Detector::new(cfg.whale_pct);
        // dip27: the hold clocks only with the annotations on (as a run)
        det.track = cfg.ann;
        let s1 = pss1::S1St::new(&cfg);
        let d61 = ps61::D61::new(&cfg.d61);
        let d62f = ps62f::D62F::new(&cfg.rx62);
        let d62g = ps62g::D62G::new(&cfg.routes);
        let d62i = ps62i::D62I::new(&cfg.rv62);
        let mut p = PsLive { cfg, det, wins: FxHashMap::default(), armed: FxHashMap::default(), wid: 0, sh, arx, atts: FxHashMap::default(), order: VecDeque::new(), lands: Vec::new(),
            tapes: FxHashMap::default(), pos: FxHashMap::default(), free_at: FxHashMap::default(), last_deadline: FxHashMap::default(), launches: FxHashMap::default(), last_sweep: 0, cr_saved: 0, cur_r41: false, ce: CrEarn::default(),
            checks: 0, par: FxHashMap::default(), st: Stats::default(), out, thread: None, user, key: Arc::new(SigningKey::from_bytes(&[1u8; 32])),
            rpc: Arc::new(rpc::Rpc::new("http://127.0.0.1:9".into())), path: None, mtx, allow_holder: false, stopped: None, stopped_at: None,
            // dip19: the chain work is queued: a test answers it (no RPC, no send, no Telegram)
            q: Some(Vec::new()), pid: 0, atas: FxHashMap::default(), quiet: FxHashMap::default(), ends: FxHashMap::default(), retry: Vec::new(), reading: FxHashMap::default(),
            tasks: Arc::new(AtomicU64::new(0)),
            // dip20: QUIET as its flags say, the arm rule on from the start (no warm-up: a test sets start_ns / warm_ns), the feed's slot
            // clock; the tests set its lists
            qt: cfg_quiet.on().then(|| { let mut q = Quiet::new(&cfg_quiet, &std::collections::HashSet::new(), FxHashSet::default(), 0, false); q.warm_ns = 0; q }),
            v2: v2_log.then(pq::V2Ring::new), fee_q: VecDeque::new(), fee_24h: 0, fee_paused: false, fee_pauses: 0, last_t: 0, rm: rearm, l34, l35: L35::default(), fp, bl,
            fab: fab_on.then(psfeeab::FabSt::default), whs: pswh::WhSt::default(), h2: h2_on.then(psh2::H2::default), hls: pshl::HlSt::default(), l38, s1, bd, wd, f2, q1, fleet, d43: Default::default(),
            b43: ps43_b::B43St::default(), p46: Default::default(), g47: Default::default(), f47: Default::default(), fills99: Default::default(), rf47: Default::default(), fu47: None, fl48: None, rg49: None, pd7: None, mh1: None, ss55: None, wf1: None, wf1l: None, bt: None, d61, d62f, d62g, d62h: Default::default(), d62i, d62j: Default::default(), tm62: ps62l::Tm62::new(false), tm62_ctl: None, tb62: None, hm1_q: Vec::new(), r62: Default::default(), sp63: Default::default(), pf1: Default::default(), rg65: Default::default(), bb89: Default::default(), gd67: Default::default(), cx68: Default::default(), mc68: Default::default(), mc3: Default::default(), x90: Default::default(), bn1: Default::default(), sr1: Default::default(), rec1: Default::default(), pp1: Default::default(), sl1: Default::default(), sl2: Default::default(), slt: Default::default(), sw1: Default::default(), mk2: Default::default(), crew: Default::default(), cv: Default::default(), mk2p: Default::default(), sl3: Default::default(), bh90: Default::default(), sch69: Default::default(), lc71: Default::default(), pp70: Default::default(), ps73: Default::default(), rss73: Default::default(), pr75: Default::default(), tr75: Default::default(), e5f: Default::default(), mc2: Default::default(), cx2: Default::default(), alt79: Default::default(), lc1: Default::default(), kes: Default::default() };
        // dip52: the rule without its saver thread (the tests save inline)
        if p.cfg.pd7.on { p.pd7 = Some(ps52_predl7::Pd7::open_v(&p.cfg.pd7, false, &p.cfg.v62)); }
        if let Some(d) = p.pd7.as_mut() { d.m = ps62m::M62::new(&p.cfg.m62); d.h = pshm1::H1::new(&p.cfg.hm1); }
        // dip53: MH1 inline (no thread)
        if p.cfg.mh1.on { p.mh1 = Some(ps53_mh1::Mh1::open55(&p.cfg.mh1, &p.cfg.mh1x, &p.out, false)); }
        // dip56: WF1 inline (no thread)
        if p.cfg.wf1.on && p.cfg.wf1x.allow {
            let (mut lv, on, up) = ps62_wf1::Live::new(&p.cfg.wf1x);
            let d = ps56_wf1::Wf1::open_link(&p.cfg.wf1, &p.out, false, ps56_wf1::unix_now(), Some((on, up, p.cfg.wf1x.paper_tries())));
            lv.n_list = d.listed_n();
            p.wf1l = Some(lv);
            p.wf1 = Some(d);
        } else
        if p.cfg.wf1.on { p.wf1 = Some(ps56_wf1::Wf1::open(&p.cfg.wf1, &p.out, false)); }
        // dip57: BT inline (no thread)
        if p.cfg.bt.any() { p.bt = Some(ps57_bt::Bt::open(&p.cfg.bt, &p.out, false)); }
        // dip46: its modes (nothing with its flags off)
        p.p46_start();
        // dip62i: the PD7 rival gate's sender values and line, before the PD7 control file's first read (nothing without its flag)
        p.rv62_start();
        p.pd7_start();
        p.mh1_start();
        p.wf1l_start();
        p.wf1_start();
        p.bt_start();
        p.d61_start();
        p.rx62_start();
        p.lo62_start();
        p.cx62_start();
        // dip62j: the breaker's rule in force and its hot key's first read
        p.bk62_start();
        // dip62l: the TOOLMARK filter's line and its control key's first read (nothing without its flag)
        p.tm62 = ps62l::Tm62::new(p.cfg.toolmark);
        p.tm62_start();
        p.tm62_ctl = p.cfg.ledger_ctl.clone().map(|x| (x, None, Instant::now()));
        p.tm62_ctl_check(true);
        // dip63 part 3: PF1's first read of the control file (nothing without a PF1 key in it; a "live" there is HELD)
        p.pf1_start();
        // dip65: the rug guard's first read of the control file (nothing without a dip65 key in it; a "live" there is HELD)
        p.rg65_start();
        // dip89: BUNDLEBAIT's first read of the control file (nothing until a mode key reads log / live; a "live" there is HELD)
        p.bb89_start();
        p.gd67_start();
        p.cx68_start();
        p.mc68_start();
        p.mc3_start();
        p.x90_start();
        p.bn1_start();
        p.sr1_start();
        p.bh90_start();
        p.gate90_start();
        p.rec91_start();
        p.rec1_start();
        p.b93_start();
        p.sp1_start();
        // dip105 / dip107 GBX: its first read of the control file (nothing without a "gbx" key in it; a "live" or "probe" at this first read is HELD at log)
        p.gbx_start();
        p.fd94_start();
        p.fs98_start();
        p.sz1_start();
        p.pp1_start();
        p.sl1_start();
        p.sl2_start();
        p.sw1_start();
        p.mk2_start();
        p.crew_start();
        p.cv_start();
        p.mk2p_start();
        p.sch69_start();
        p.lc71_start();
        p.ps73_start();
        p.rss73_start();
        // dip75: "tbal_prune"'s first read (nothing without the key)
        p.pr75_start();
        // dip75: the size tiers' first read (nothing without their keys)
        p.tr75_start();
        // dip75: E5F's first read (nothing without its key)
        p.e5f_start();
        // dip78: MC2's first read (nothing without its key; a "probe" / "live" there is HELD)
        p.mc2_start();
        // dip81: LC1's first read of the control file (nothing without an lc1 key)
        p.lc1_start();
        // dip82: KESTREL's first read of the control file (nothing without a kestrel key)
        p.kes_start();
        // dip79: CROWDEXIT2's and the buy table's first read (nothing without their keys; a "crowdexit2": "live" there is HELD)
        p.cx2_start();
        p.alt79_start();
        // dip70 PAPER: no writer thread here: rec() tees its records (nothing without "paper": "on")
        p.pp70_start(true);
        // dip55: the sell tip A/B / the sell landing stats (nothing without their flags)
        if p.cfg.sell55.on() { p.ss55 = Some(ps55_sell::Ss::new(&p.cfg.sell55)); p.ss55_start(); }
        // dip47: the hot keys' start values, the control file's first read, the filter state fv 0
        p.f47_start();
        // dip47: the funder log without workers (the tests pump its queue)
        if p.cfg.funder_log { p.fu47 = Some(psfunder47::Funder::idle()); }
        if p.cfg.flow_log { p.fl48 = Some(psflow48::Flow48::new(&p.cfg.tag_wallets)); }
        if p.cfg.rival_gate.is_some() { p.rg49 = Some(psrival49::Rg49::idle()); }
        (p, atx, orx)
    }

    /// dip19 tests: the chain work queued so far (taken)
    fn take_cmds(&mut self) -> Vec<Cmd> { self.q.as_mut().map(std::mem::take).unwrap_or_default() }

    /// dip24 tests (outside this module): the probe without threads (for_test) with a wallet of our own
    pub fn test_probe(cfg: Cfg) -> (PsLive, crossbeam_channel::Sender<Att>, crossbeam_channel::Receiver<Out>) { PsLive::for_test(cfg, [0x5Au8; 32]) }
    /// dip24 tests: a failed attempt's fee at feed time `t`; the feed clock moved to `t`
    pub fn test_fee(&mut self, t: u64, fee: u64) { self.fee_add(t, fee); }
    pub fn test_clock(&mut self, t: u64) { self.last_t = self.last_t.max(t); self.fee_roll(); }
}

/// dip19 tests: the tests that open pre-send positions move the process-wide ACCT counters (one asserts they come back): one at a time
#[cfg(test)]
static ACCT_TESTS: Mutex<()> = Mutex::new(());
/// dip78: the tests that switch the feed's process-wide E5F tap (E5F's and MC2's) run one at a time
#[cfg(test)]
static TAP_TESTS: Mutex<()> = Mutex::new(());

// dip19 (10-26 PKT): the w51 regression (FRA run 22), the kept-open account's close rules, the P&L over every buy, the run's end list,
// the golden bytes with --presend-live off. Declared here (not at the crate root as dip16-18's) to reach the probe's state machine
#[cfg(test)]
#[path = "dip19_tests.rs"]
mod dip19_tests;

// dip20 (10-27 PKT): QUIET's flags, the stop, the arm rule, the shadow's annotation, the preload thread; flags off = dip19 (they only ADD)
#[cfg(test)]
#[path = "dip20_tests.rs"]
mod dip20_tests;

// dip21 (10-27 PKT): the QUIET state journal (restarts without the recorder), its flags, the preload merged with it, the restarts harness
#[cfg(test)]
#[path = "dip21_tests.rs"]
mod dip21_tests;

// dip22 (10-28 PKT): the pre-send "sell earlier" exit (--presend-live-exit-ms; off by default = dip21)
#[cfg(test)]
#[path = "dip22_tests.rs"]
mod dip22_tests;

// dip23 (10-28 PKT): the QUIET v2 log-only annotation (--presend-live-quiet-v2-log; off by default = dip22)
#[cfg(test)]
#[path = "dip23_tests.rs"]
mod dip23_tests;

// dip26 (10-29 PKT): the LIVE RE-ARM (--presend-live-rearm on; off by default = dip25, golden)
#[cfg(test)]
#[path = "dip26_tests.rs"]
mod dip26_tests;

// dip34 (11-03 PKT): CR-EARNBACK, the creator ledger's paper credits (--presend-live-cr-earn-log; log-only, off by default = dip33)
#[cfg(test)]
#[path = "dip34_cr_tests.rs"]
mod dip34_cr_tests;

// dip34 (11-04 PKT): the log-only seen / eqgrp / q4 annotations and ann.cr_hold (pslog34.rs; off by default = dip33's records)
#[cfg(test)]
#[path = "dip34_log_tests.rs"]
mod dip34_log_tests;

// dip35 (11-04 PKT): the log-only fam holders read (pslog35.rs; off by default = dip34's records, nothing spawned)
#[cfg(test)]
#[path = "dip35_fam_tests.rs"]
mod dip35_fam_tests;

// dip36 (11-05 PKT): the log-only FP-NOBOT (pslog36.rs, src/fpnb.rs; off by default = dip35's records, no thread)
#[cfg(test)]
#[path = "dip36_fpnb_tests.rs"]
mod dip36_fpnb_tests;

// dip36 (11-05 PKT): the LIVE wallet blocklist (psblock.rs; off by default)
#[cfg(test)]
#[path = "dip36_blocklist_tests.rs"]
mod dip36_blocklist_tests;
#[cfg(test)]
// dip62s (12-04): the one-position rule from the pre-send side and the LR1 blocklist rule on the real probe (dip62s_ps_tests.rs)
#[path = "dip62s_ps_tests.rs"]
mod dip62s_ps_tests;

// dip37 (11-04): the per-window priority-fee A/B on the pre-send attempts (psfeeab.rs; off by default = dip36's bytes and records)
#[cfg(test)]
#[path = "dip37_feeab_tests.rs"]
mod dip37_feeab_tests;

// dip37 (11-04): the LIVE whale / dumper loss ledger (pswh.rs) and the FP-NOBOT stale hold (pslog36.rs); off by default = dip36
#[cfg(test)]
#[path = "dip37_wh_tests.rs"]
mod dip37_wh_tests;

// dip37 (11-05): the HYBRID-2 inputs (psh2.rs: nd / m2max log, the m2_unseen gate); off by default = dip36
#[cfg(test)]
#[path = "dip37_h2_tests.rs"]
mod dip37_h2_tests;

// dip38 (11-05): the blocklist's launcher match (LIVE) and the anti-bait log (launcher, funding resolver, INSIDER / FAMILY / ledgers, SHAPE)
#[cfg(test)]
#[path = "dip38_tests.rs"]
mod dip38_tests;
// dip38 (11-05): PSM12-S1 arm filter, log only (pss1.rs); the live gate off by default
#[cfg(test)]
#[path = "dip38_s1_tests.rs"]
mod dip38_s1_tests;
// dip39 (11-05): the BOT DEPTH pre-send gate (psbd.rs); off by default = dip38
#[cfg(test)]
#[path = "dip39_bd_tests.rs"]
mod dip39_bd_tests;

// dip41 (11-06 PKT): the whale fast-dump ledger + the WIDE-DUMPER tier (--presend-live-dumper-ledger on; off by default = dip39)
#[cfg(test)]
#[path = "dip41_wd_tests.rs"]
mod dip41_wd_tests;

// dip42 (11-06 PKT): FAM2 (the 2NUM family on our windows' records) and the Q1 shadow log; both LOG ONLY, off by default = dip41
#[cfg(test)]
#[path = "dip42_tests.rs"]
mod dip42_tests;
// dip43 Builder A (11-10 PKT): the feed-stall watchdog, blind-fill recovery / dead-man, control keys, accounting and shadows; off / log by
// default = dip42 (golden)
#[cfg(test)]
#[path = "dip43a_tests.rs"]
mod dip43a_tests;

// dip43 BUILDER B (11-10): cap / re-route / single token / skip clients, fee tier, two-lot exit, cheap timer sells, window start
// (ps43_b.rs); off by default = dip42
#[cfg(test)]
#[path = "dip43_b_tests.rs"]
mod dip43_b_tests;

// dip43 C2 (11-10 PKT): the snipe-guard program on the tries (ps43_guard.rs); off by default = dip42 byte for byte
#[cfg(test)]
#[path = "dip43_guard_tests.rs"]
mod dip43_guard_tests;
// dip46 (11-11): probe tries + filter A/B (psprobe46.rs); off by default = dip43g byte for byte
#[cfg(test)]
#[path = "dip46_tests.rs"]
mod dip46_tests;
// dip47 (11-11): GRPSIGN log + hot keys + filter state (psgrp47.rs, psctl47.rs); off / no key = dip46's decisions
#[cfg(test)]
#[path = "dip47_tests.rs"]
mod dip47_tests;
// dip48 (11-12): the follower-flow log (psflow48.rs); off by default = dip47
#[cfg(test)]
#[path = "dip48_tests.rs"]
mod dip48_tests;
// dip49 (11-12): the T2 rival gate + the re-arm f1 definition (psrival49.rs)
#[cfg(test)]
#[path = "dip49_tests.rs"]
mod dip49_tests;
#[cfg(test)]
#[path = "dip51_tests.rs"]
mod dip51_tests;
// dip52 tests: PRE-DL7 (the list, the arm rule, the limit, the windows, the cap, the control key, off = dip51b)
#[cfg(test)]
#[path = "dip52_tests.rs"]
mod dip52_tests;
// dip53 tests: MH1 (flags, the control key, the feed filter, the records, the queue, off = dip52b)
#[cfg(test)]
#[path = "dip53_tests.rs"]
mod dip53_tests;
#[cfg(test)]
#[path = "dip55_tests.rs"]
mod dip55_tests;
// dip73 (12-10): the SELL PROFILE (hot keys, hold, A/B bit 3, leader clients, cap; absent = dip72; the sell profiles of the profile file)
#[cfg(test)]
#[path = "dip73_tests.rs"]
mod dip73_tests;
// dip73 part 4 (12-10): the RA SKIP SHADOW (keys, sampling, absent / off = dip72, log never sends, the reasons tagged)
#[cfg(test)]
#[path = "dip73_rss_tests.rs"]
mod dip73_rss_tests;
// dip74 (12-11): FRESHWHALE (rule C) and HOLDFLOOR (rule B) LIVE: the keys, the first-read hold, rule C's live skip, rule B's live try
// bytes, the control file's reload; the goldens (the keys at their dip73 values = dip73's lines, measured on 6f9b2e16)
#[cfg(test)]
#[path = "dip74_tests.rs"]
mod dip74_tests;
#[cfg(test)]
#[path = "dip56_tests.rs"]
mod dip56_tests;
// dip57 (BT1 / BT2: the flags, the interlock, the hot keys, the preload, the engine path against the golden vectors, log and live)
#[cfg(test)]
#[path = "dip57_tests.rs"]
mod dip57_tests;
// dip62 (WF1 LIVE: the flags, the interlock, the hot keys, the split and the exclusions, the try's bytes, the live window, the
// budgets, the catch rate, the lane probe; off = dip61)
#[cfg(test)]
#[path = "dip62_tests.rs"]
mod dip62_tests;

// dip63 (12-05): THE GOLDEN FIXTURE of the dip62s send bytes (pre-send tries of every arm kind, the sender thread itself, the reactive
// buy template / fan / nonce fan-out): testdata/dip63/golden_*.json; with no dip63 key every transaction must stay byte-identical
#[cfg(test)]
#[path = "dip63_golden_tests.rs"]
mod dip63_golden_tests;

// dip65 (12-07): the RUG GUARD (rule A re-arm fleet skip, rule B small-holder floor log, rule C no-history log) and its golden
// (written on dip63 4be3ee44 before any dip65 change: no dip65 key = dip63's records)
#[cfg(test)]
#[path = "dip65_tests.rs"]
mod dip65_tests;
// dip97 (12-24): P32 (dip95), the send plan with Jito tips (dip94 / dip96) and BOTH (dip93) in ONE engine, all at log: the golden, the sender thread
#[cfg(test)]
#[path = "dip97_all_log_tests.rs"]
mod dip97_all_log_tests;
// dip99 (12-24): a second executed stream (feeds/merge.rs): every transaction once, whichever stream brings it first
#[cfg(test)]
#[path = "dip99_feed_tests.rs"]
mod dip99_feed_tests;
#[cfg(test)]
#[path = "dip99_cost_tests.rs"]
mod dip99_cost_tests;
// dip89 (12-22): BUNDLEBAIT (rule A the launch run, rule B the create-slot seller): the keys, the holds, the live skips and their
// records, the earlier filters' skip records, the golden (absent / off = dip88), the parity with the study on real windows
#[cfg(test)]
#[path = "dip89_bb_tests.rs"]
mod dip89_bb_tests;
#[cfg(test)]
#[path = "dip77_golden_tests.rs"]
mod dip77_golden_tests;
#[cfg(test)]
#[path = "dip78_golden_tests.rs"]
mod dip78_golden_tests;
#[cfg(test)]
#[path = "dip81_golden_tests.rs"]
mod dip81_golden_tests;
#[cfg(test)]
#[path = "dip82_golden_tests.rs"]
mod dip82_golden_tests;
#[cfg(test)]
#[path = "dip80_golden_tests.rs"]
mod dip80_golden_tests;
// dip84 (12-20): the guard program from --guard-program / --guard-expect (test only; the golden body is shared with dip83)
#[cfg(test)]
#[path = "dip84_guardcfg_tests.rs"]
mod dip84_guardcfg_tests;
// dip88 (12-22): the guard config on dip87 (CYBER + its check = no flags, another program in every instruction, the start check on a mock chain)
#[cfg(test)]
#[path = "dip88_guard_tests.rs"]
mod dip88_guard_tests;

// dip45 (11-11 PKT): the FLEET SIGNAL shadow (ps45_fleet.rs; LOG ONLY, off by default = dip43g)
#[cfg(test)]
#[path = "dip45_tests.rs"]
mod dip45_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;

    fn v(a: &[&str]) -> Vec<String> { a.iter().map(|s| s.to_string()).collect() }

    #[test]
    fn presend_live_dip15_end_grace_and_empty_routes() {
        // (1) an empty route class is refused at start (it panicked the sender: a modulo by zero)
        let mut r: std::collections::HashMap<String, Vec<u8>> = std::collections::HashMap::new();
        r.insert("default".into(), vec![1]);
        assert!(refuse_empty_classes(&r).is_ok());
        r.insert("jito".into(), vec![]);
        let e = refuse_empty_classes(&r).unwrap_err().to_string();
        assert!(e.contains("'jito' has no paths"), "{e}");
        // (2) the run's end never waits forever on the pre-send bookkeeping (AMS run 17, 10-25: 9 attempts never resolved)
        let user = [0x5Bu8; 32];
        let cfg = Cfg::from_argv(&v(&BASE), &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
        let (mut p, atx, _orx) = PsLive::for_test(cfg, user);
        let mut sg = [0u8; 64]; sg[0] = 0xD1; sg[1] = 0x5F;
        let roles = pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) };
        atx.send(Att { sp: None, w: 999, n: 1, mint: [7u8; 32], sig: sg, tag: pl::PS_TAG | 1, path: "helius-ps".into(), client: "JitoLabs".into(), slot: 100, deadline: 101,
            lim: 1.0, min_out: 1, p_sign: 1.0, sign_pos: (100, 0, 0), t_send: 0, roles, tip: 0, wst: "written", ob6: 0.0, grd: Grd::default(), fa: None, bd: None, x46: Default::default(), rf: None, rg: None, rv7: None }).unwrap();
        p.drain_atts();
        assert!(!p.idle(), "an unresolved attempt keeps the probe busy");
        assert!(!p.can_end(Duration::ZERO), "never before the stop");
        p.stop("run_end");      // the run end's own stop: no Telegram (another test traps raises while the suite runs in parallel)
        assert!(!p.can_end(Duration::from_secs(3600)), "not before the grace period");
        assert!(p.can_end(Duration::ZERO), "after the grace, no position open");
        assert!(p.not_idle_why().contains("1 attempt(s) unresolved"), "{}", p.not_idle_why());
        let end = p.finish(200, None);
        assert_eq!(end["results"]["unseen"], 1, "finish resolves the leftover attempt as unseen: {end}");
    }
    const BASE: [&str; 11] = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "20",
        "--presend-live-fee-budget-sol", "0.03"];
    fn with(extra: &[&str]) -> Vec<String> { let mut x = v(&BASE); x.extend(extra.iter().map(|s| s.to_string())); x }
    /// BASE with flag `f` set to `x` (replaced when BASE has it)
    fn set(f: &str, x: &str) -> Vec<String> {
        let mut y = v(&BASE);
        match y.iter().position(|a| a == f) { Some(i) => y[i + 1] = x.to_string(), None => { y.push(f.to_string()); y.push(x.to_string()); } }
        y
    }
    /// dip32 the creator gate: the flags (parse, refusals, start record), the history (sum over all, the last CR_KEEP kept), QUIET3-B
    /// (the last <= K known before the trigger within H hours, all not followed), the gate's order (loss first), FOLLOWED on a tape
    /// (not us / the whale / the re-arm's holders; after our first buy, up to our last sell landing) and the state file round trip
    #[test]
    fn presend_live_dip32_creator_gate() {
        let p = arbx::presend::Params { whale_pct: 6.0, ..Default::default() };
        let c = Cfg::from_argv(&with(&["--presend-live-cr-unfollowed", "3:24", "--presend-live-cr-loss", "2:0.05", "--presend-live-creator-state", "/tmp/x.json", "--presend-live-f3-log"]),
            &p, true, 1_000_000_000).unwrap().unwrap();
        assert!(c.cr_on() && c.f3_log && c.cr_unf == Some((3, 24 * 3_600_000_000_000)) && (c.cr_loss_n, c.cr_loss) == (2, 50_000_000));
        assert!(c.json()["cr_unfollowed"] == "3:24" && c.json()["cr_loss"] == "2:0.05" && c.json()["creator_state"] == "/tmp/x.json" && c.json()["f3_log"] == true);
        let cl = Cfg::from_argv(&with(&["--presend-live-cr-loss", "2:0.05"]), &p, true, 1_000_000_000).unwrap().unwrap();
        assert!(cl.cr_on() && cl.cr_unf.is_none(), "the ledger alone");
        let c0 = Cfg::from_argv(&v(&BASE), &p, true, 1_000_000_000).unwrap().unwrap();
        assert!(!c0.cr_on() && !c0.f3_log && ["cr_unfollowed", "cr_loss", "creator_state", "f3_log"].iter().all(|k| c0.json().get(*k).is_none()), "off: dip31's start record");
        for (f, x) in [("--presend-live-cr-unfollowed", "0:24"), ("--presend-live-cr-unfollowed", "3"), ("--presend-live-cr-unfollowed", "3:200"), ("--presend-live-cr-loss", "2:0"),
            ("--presend-live-cr-loss", "2:9"), ("--presend-live-cr-loss", "0:0.05"), ("--presend-live-cr-loss", "0.05"), ("--presend-live-cr-loss", "x:y")] {
            assert!(Cfg::from_argv(&set(f, x), &p, true, 1_000_000_000).is_err(), "{f} {x}");
        }
        assert!(Cfg::from_argv(&set("--presend-live-creator-state", "/tmp/x.json"), &p, true, 1_000_000_000).is_err(), "the state needs a rule");
        // the tag wallets (log-only; need the f3 log), the program constant
        let ct = Cfg::from_argv(&with(&["--presend-live-f3-log", "--presend-live-tag-wallets", "9pQQc1xyqwPzYdHztDHEYkgNucYWSQsZTrzNRzdCrRdN,8PgC4ngpx6zUG3KFQAQHqSeePDFA7kGyEaA2yMoZ4HUk"]),
            &p, true, 1_000_000_000).unwrap().unwrap();
        assert_eq!(ct.tag_wallets.len(), 2);
        assert!(ct.json()["tag_wallets"][1] == "8PgC4ngpx6zUG3KFQAQHqSeePDFA7kGyEaA2yMoZ4HUk" && c0.json().get("tag_wallets").is_none());
        assert!(Cfg::from_argv(&set("--presend-live-tag-wallets", "9pQQc1xyqwPzYdHztDHEYkgNucYWSQsZTrzNRzdCrRdN"), &p, true, 1_000_000_000).is_err(), "needs the f3 log");
        assert!(tag_parse("notawallet").is_err() && tag_parse("").is_err());
        assert_eq!(b58(&P41), "41Pr4XqEcmgV1PqZF9yccpuFvxF7PpKLGfTD9jWJBn1q");
        // dip33 QUIET3-A live: needs its inputs (QUIET v2 log + QUIET skip); off by default
        assert!(!c0.q3a_live && c0.json().get("quiet3a").is_none());
        assert!(Cfg::from_argv(&set("--presend-live-quiet3a", "on"), &p, true, 1_000_000_000).is_err(), "no inputs: refused");
        // the history
        let h_ns = 24 * 3_600_000_000_000u64;
        let mut h = CrHist::default();
        assert!(!h.unfollowed(100, 3, h_ns), "no history: never");
        h.add(10, -30_000_000, false);
        assert!(h.unfollowed(11, 3, h_ns) && !h.unfollowed(10, 3, h_ns), "known before the trigger only");
        assert!(!h.unfollowed(10 + h_ns + 1, 3, h_ns), "older than H: forgotten");
        h.add(20, 40_000_000, true);
        assert!(!h.unfollowed(30, 3, h_ns), "one of the last 3 followed");
        h.add(30, -20_000_000, false); h.add(40, -20_000_000, false); h.add(50, -20_000_000, false);
        assert!(h.unfollowed(60, 3, h_ns) && !h.unfollowed(60, 4, h_ns), "the last 3 not followed; the last 4 hold a follow");
        for i in 0..20 { h.add(100 + i, 1, true); }
        assert_eq!((h.h.len(), h.n, h.sum), (CR_KEEP, 25, -50_000_000 + 20), "sum and count over all, the last CR_KEEP kept");
        // the gate (loss first, then unfollowed), its record
        let sh = Shared { wins: Mutex::new(Vec::new()), stop: AtomicBool::new(false), pause_reactive: AtomicBool::new(false), pause_pos: AtomicBool::new(false),
            pause_fee: AtomicBool::new(false), brk_until: AtomicU64::new(0), brk_losses: Mutex::new(VecDeque::new()), brk_trips: AtomicU64::new(0), brk_cur: Default::default(), bl_send_live: AtomicBool::new(true), bl_withheld: Default::default(), bl_would: Default::default(), bd: Default::default(), cr: Mutex::new(FxHashMap::default()), wh: Mutex::new(Default::default()), hl: Mutex::new(FxHashMap::default()),
            slot: AtomicU64::new(0), seq: AtomicU64::new(0), sent: AtomicU64::new(0), dry: AtomicU64::new(0), exited: AtomicBool::new(true),
            skips: Mutex::new(FxHashMap::default()), build_us: Mutex::new(Ring::default()), g43: Default::default(), p46: Default::default(), f47: Default::default(), rf: Default::default(), rg: Default::default(), rv7: Default::default(), sp63: Default::default(), pf1: Default::default(), m2: Default::default(), lc1: Default::default(), kes: Default::default() };
        let (ca, cb, cc) = ([1u8; 32], [2u8; 32], [3u8; 32]);
        {
            let mut g = sh.cr.lock().unwrap();
            g.entry(ca).or_default().add(9, -10_000_000, true);
            g.entry(ca).or_default().add(10, -150_000_000, true);
            g.entry(cb).or_default().add(10, -20_000_000, false);
            g.entry(cc).or_default().add(10, 80_000_000, false);
            g.entry(cc).or_default().add(11, 20_000_000, true);
        }
        assert_eq!(cr_gate(&sh, &c, Some(ca), 20).0, Some("loss"), "2 positions, -0.16");
        assert!(cr_gate(&sh, &c, Some(cb), 20).1.unwrap()["unf3"] == true && cr_gate(&sh, &c, Some(ca), 20).1.unwrap()["unf3"] == false, "QUIET3-B logged");
        assert_eq!(cr_gate(&sh, &cl, Some(cb), 20).0, None, "1 position: not the ledger's; unfollowed only logged");
        assert_eq!(cr_gate(&sh, &c, Some(cb), 20).0, Some("unfollowed"));
        assert_eq!(cr_gate(&sh, &c, Some(cc), 20).0, None);
        assert_eq!(cr_gate(&sh, &c, Some([9u8; 32]), 20), (None, None), "unknown creator");
        assert_eq!(cr_gate(&sh, &c, None, 20), (None, None));
        assert!(cr_gate(&sh, &c, Some(cb), 20).1.unwrap()["n"] == 1);
        // dip35 --presend-live-cr-log on: the verdict as "would", never a skip; off: no "would"
        let mut clog = c.clone(); clog.cr_log = true;
        let (w, j) = cr_gate(&sh, &clog, Some(ca), 20);
        assert!(w.is_none() && j.as_ref().unwrap()["would"] == "loss", "log-only: no skip, the verdict recorded");
        assert!(cr_gate(&sh, &clog, Some(cc), 20).1.unwrap().get("would").is_none(), "no verdict: no would");
        assert!(cr_gate(&sh, &c, Some(ca), 20).1.unwrap().get("would").is_none(), "live: no would field");
        // FOLLOWED on a tape
        let (us, whale, holder, other) = ([5u8; 32], [6u8; 32], [7u8; 32], [8u8; 32]);
        let tr = |u: Pk, buy: bool, s: u64, i: u32| pl::Trade { mint: [0; 32], s, i, j: 0, sig: [0; 64], user: u, buy, sol: 1, tok: 1, vsol: 1, vtok: 1, fbps: 0, cbps: 0, t_rx: 0 };
        let tape: VecDeque<pl::Trade> = [tr(us, true, 100, 5), tr(whale, true, 100, 9), tr(holder, true, 101, 1), tr(other, false, 101, 2), tr(us, false, 102, 3)].into_iter().collect();
        assert!(!followed(&tape, &us, Some(&whale), &[holder], (100, 5), (102, 3)), "only us, the whale, a holder and a sell");
        assert!(followed(&tape, &us, None, &[holder], (100, 5), (102, 3)), "the whale unknown: its buy counts");
        let mut t2 = tape.clone(); t2.push_back(tr(other, true, 102, 3));
        assert!(followed(&t2, &us, Some(&whale), &[holder], (100, 5), (102, 3)), "a buy at our last sell landing counts");
        let mut t3 = tape.clone(); t3.push_back(tr(other, true, 100, 4)); t3.push_back(tr(other, true, 102, 4));
        assert!(!followed(&t3, &us, Some(&whale), &[holder], (100, 5), (102, 3)), "before our buy / after our last sell: never");
        // the state file
        let path = std::env::temp_dir().join(format!("dip32-cr-{}.json", std::process::id()));
        let ps = path.to_str().unwrap();
        let m = sh.cr.lock().unwrap().clone();
        assert_eq!(cr_save(&m, ps).unwrap(), 3);
        assert_eq!(cr_load(ps).unwrap(), m);
        let _ = std::fs::remove_file(&path);
    }

    /// dip31 the circuit breaker: the flag's parse / refusals / start record, the trip rule (N losses of >= L within W, then a P pause;
    /// smaller losses, wins and old losses never count; the window empties at a trip) and the sender's gate during the pause
    #[test]
    fn presend_live_dip31_breaker() {
        let b = Breaker::parse("2:0.2:10:30").unwrap();
        assert_eq!(b, Breaker { n: 2, loss: 200_000_000, win_ns: 600_000_000_000, pause_ns: 1_800_000_000_000, bps: 0 });
        assert_eq!(b.spec(), "2:0.2:10:30");
        for s in ["2:0.2:10", "0:0.2:10:30", "11:0.2:10:30", "2:0:10:30", "2:1.5:10:30", "2:0.2:0:30", "2:0.2:10:0", "2:x:10:30"] { assert!(Breaker::parse(s).is_err(), "{s}"); }
        let p = arbx::presend::Params { whale_pct: 6.0, ..Default::default() };
        let c = Cfg::from_argv(&set("--presend-live-breaker", "1:0.15:10:30"), &p, true, 1_000_000_000).unwrap().unwrap();
        assert!(c.breaker.on() && c.json()["breaker"] == "1:0.15:10:30");
        let c0 = Cfg::from_argv(&v(&BASE), &p, true, 1_000_000_000).unwrap().unwrap();
        assert!(!c0.breaker.on() && c0.json().get("breaker").is_none(), "off: dip30's start record");
        assert!(Cfg::from_argv(&set("--presend-live-breaker", "2:0.2"), &p, true, 1_000_000_000).is_err());
        let sh = Shared { wins: Mutex::new(Vec::new()), stop: AtomicBool::new(false), pause_reactive: AtomicBool::new(false), pause_pos: AtomicBool::new(false),
            pause_fee: AtomicBool::new(false), brk_until: AtomicU64::new(0), brk_losses: Mutex::new(VecDeque::new()), brk_trips: AtomicU64::new(0), brk_cur: Default::default(), bl_send_live: AtomicBool::new(true), bl_withheld: Default::default(), bl_would: Default::default(), bd: Default::default(), cr: Mutex::new(FxHashMap::default()), wh: Mutex::new(Default::default()), hl: Mutex::new(FxHashMap::default()),
            slot: AtomicU64::new(0), seq: AtomicU64::new(0), sent: AtomicU64::new(0), dry: AtomicU64::new(0), exited: AtomicBool::new(true),
            skips: Mutex::new(FxHashMap::default()), build_us: Mutex::new(Ring::default()), g43: Default::default(), p46: Default::default(), f47: Default::default(), rf: Default::default(), rg: Default::default(), rv7: Default::default(), sp63: Default::default(), pf1: Default::default(), m2: Default::default(), lc1: Default::default(), kes: Default::default() };
        let m = 60_000_000_000u64;
        let t0 = 1_000 * m;
        assert_eq!(breaker_note(&sh, &b, -300_000_000, t0), None, "one big loss: not yet");
        assert_eq!(breaker_note(&sh, &b, -100_000_000, t0 + m), None, "a small loss never counts");
        assert_eq!(breaker_note(&sh, &b, 500_000_000, t0 + m), None, "a win never counts");
        assert_eq!(breaker_note(&sh, &b, -250_000_000, t0 + 11 * m), None, "the first big loss is out of the 10 min window");
        assert_eq!(breaker_note(&sh, &b, -200_000_000, t0 + 15 * m), Some(2), "two of >= 0.2 within 10 min: trips");
        assert_eq!((sh.brk_until.load(Ordering::SeqCst), sh.brk_trips.load(Ordering::SeqCst)), (t0 + 45 * m, 1));
        assert_eq!(breaker_note(&sh, &b, -200_000_000, t0 + 16 * m), None, "the window starts empty after a trip");
        assert_eq!(breaker_note(&Shared { brk_until: AtomicU64::new(0), ..sh }, &Breaker::default(), -900_000_000, t0), None, "off: never");
        // the sender's gate while the pause runs (mono clock), then not after it
        let sh2 = Shared { wins: Mutex::new(Vec::new()), stop: AtomicBool::new(false), pause_reactive: AtomicBool::new(false), pause_pos: AtomicBool::new(false),
            pause_fee: AtomicBool::new(false), brk_until: AtomicU64::new(arbx::fast::mono_ns() + 60 * m), brk_losses: Mutex::new(VecDeque::new()), brk_trips: AtomicU64::new(1), brk_cur: Default::default(), bl_send_live: AtomicBool::new(true), bl_withheld: Default::default(), bl_would: Default::default(), bd: Default::default(), cr: Mutex::new(FxHashMap::default()), wh: Mutex::new(Default::default()), hl: Mutex::new(FxHashMap::default()),
            slot: AtomicU64::new(0), seq: AtomicU64::new(0), sent: AtomicU64::new(0), dry: AtomicU64::new(0), exited: AtomicBool::new(true),
            skips: Mutex::new(FxHashMap::default()), build_us: Mutex::new(Ring::default()), g43: Default::default(), p46: Default::default(), f47: Default::default(), rf: Default::default(), rg: Default::default(), rv7: Default::default(), sp63: Default::default(), pf1: Default::default(), m2: Default::default(), lc1: Default::default(), kes: Default::default() };
        assert!(breaker_paused(&sh2));
        sh2.brk_until.store(arbx::fast::mono_ns().saturating_sub(1), Ordering::SeqCst);
        assert!(!breaker_paused(&sh2));
    }

    fn without(drop: &[&str]) -> Vec<String> {
        let mut x = v(&BASE);
        for d in drop { if let Some(i) = x.iter().position(|y| y == d) { x.drain(i..i + 2); } }
        x
    }

    /// every new flag passes the start-up check with its value; a misspelled one (built at run time: a literal would itself
    /// become a known flag) and a non-number are refused; the probe's own refusals: no caps, no shadow, real attempts without
    /// --live, a stray --presend-live-* flag, out-of-range values; FLAGS OFF: None
    #[test]
    fn presend_live_flags_and_refusals() {
        let all = with(&["--presend-live-dry", "--presend-live-size-sol", "0.2", "--presend-live-k", "4", "--presend-live-drop", "0.12", "--presend-live-deadline-slots", "1",
            "--presend-live-cu-limit", "90000", "--presend-live-cu-price-micro", "1000", "--presend-live-tip-lamports", "200000", "--presend-live-max-per-sec", "20",
            "--presend-live-path-max-per-sec", "10", "--presend-live-create-slot", "off", "--presend-live-one-position", "on", "--presend-live-exit-ms", "200",
            "--presend-live-quiet-v2-log", "--presend-live-min-age-slots", "2", "--presend-live-lone-whale-slots", "50", "--presend-live-ann", "on",
            "--presend-live-deep-drop", "0.15", "--presend-live-holds-state", "/tmp/dip28-test-holds.json", "--presend-live-breaker", "2:0.2:10:30",
            "--presend-live-cr-unfollowed", "3:24", "--presend-live-cr-loss", "2:0.05", "--presend-live-creator-state", "/tmp/dip32-test-cr.json", "--presend-live-f3-log",
            "--presend-live-tag-wallets", "9pQQc1xyqwPzYdHztDHEYkgNucYWSQsZTrzNRzdCrRdN", "--presend-live-quiet3a", "off", "--presend-live-exact-exit", "on",
            "--presend-live-cr-earn-log", "0.5", "--presend-live-seen-log", "3", "--presend-live-eqgrp-log", "--presend-live-q4-log",
            "--presend-live-fam-log", "--presend-live-fam-thr", "26.825", "--presend-live-fam-rpc", "https://rpc.example", "--presend-live-cr-log", "off",
            "--presend-live-blocklist", "/root/dip/blocklist_ams.json", "--presend-live-blocklist-pct", "3"]);
        assert!(check_flags(&all).is_ok(), "{:?}", check_flags(&all));
        for f in FLAGS { assert!(all.iter().any(|a| a == f), "{f} in the test line"); }
        let wrong = ["-", "-presend-live-kk"].concat();
        assert!(check_flags(&v(&["snipe_engine", "--dip", &wrong, "4"])).is_err());
        let wrong2 = ["-", "-presend-lve"].concat();
        assert!(check_flags(&v(&["snipe_engine", "--dip", &wrong2])).is_err());
        for (f, x) in [("--presend-live-k", "x"), ("--presend-live-k", "1.5"), ("--presend-live-fee-budget-sol", "-1"), ("--presend-live-size-sol", "abc"), ("--presend-live-max-fills", "-3")] {
            assert!(check_flags(&set(f, x)).is_err(), "{f} {x}");
        }
        let p = arbx::presend::Params::default();
        let cap = 1_000_000_000;
        let c = Cfg::from_argv(&v(&BASE), &p, true, cap).unwrap().unwrap();
        assert_eq!((c.k, c.drop, c.deadline_slots, c.max_fills, c.fee_budget, c.create_slot, c.one_position, c.dry, c.spend, c.cu_limit as u64, c.cu_price, c.tip),
            (4, 0.12, 1, 20, 30_000_000, false, true, false, 550_000_000, CU_DEFAULT, 1_000, None));
        assert_eq!(c.fail_fee(), 5_000 + (CU_DEFAULT * 1_000).div_ceil(1_000_000));
        let c = Cfg::from_argv(&all, &p, true, cap).unwrap().unwrap();
        assert_eq!((c.dry, c.spend, c.tip, c.max_per_sec, c.path_max_per_sec), (true, 200_000_000, Some(200_000), 20, 10));
        // dip27: the lone-whale window and the annotations (off by default; the window at most the recent buys kept)
        assert_eq!((c.lone_whale_slots, c.ann), (50, true));
        let c0 = Cfg::from_argv(&v(&BASE), &p, true, cap).unwrap().unwrap();
        assert_eq!((c0.lone_whale_slots, c0.ann), (0, false));
        assert!(c0.json().get("lone_whale_slots").is_none() && c0.json().get("ann").is_none(), "off: dip26's start record");
        assert!(Cfg::from_argv(&set("--presend-live-lone-whale-slots", "65"), &p, true, cap).unwrap_err().to_string().contains("lone-whale"));
        assert_eq!(Cfg::from_argv(&set("--presend-live-lone-whale-slots", "64"), &p, true, cap).unwrap().unwrap().lone_whale_slots, 64);
        assert!(Cfg::from_argv(&set("--presend-live-ann", "maybe"), &p, true, cap).is_err());
        // dip28: the deeper limit (deeper than the drop, <= 0.5) and the holds state (needs the annotations)
        assert_eq!((c.deep_drop, c.holds_state.as_deref()), (0.15, Some("/tmp/dip28-test-holds.json")));
        assert_eq!((c0.deep_drop, c0.holds_state.is_none()), (0.0, true));
        assert!(c0.json().get("deep_drop").is_none() && c0.json().get("holds_state").is_none(), "off: dip27's start record");
        for bad in ["0.10", "0.12", "0.6"] {
            assert!(Cfg::from_argv(&set("--presend-live-deep-drop", bad), &p, true, cap).unwrap_err().to_string().contains("deep-drop"), "{bad}");
        }
        assert!(Cfg::from_argv(&set("--presend-live-holds-state", "/tmp/x.json"), &p, true, cap).unwrap_err().to_string().contains("needs --presend-live-ann on"));
        // flags off: None; a stray --presend-live-* flag refused
        assert!(Cfg::from_argv(&v(&["snipe_engine", "--dip", "--presend-shadow"]), &p, true, cap).unwrap().is_none());
        assert!(Cfg::from_argv(&v(&["snipe_engine", "--dip"]), &p, false, cap).unwrap().is_none());
        for f in FLAGS {
            let e = Cfg::from_argv(&v(&["snipe_engine", "--dip", "--presend-shadow", f, "1"]), &p, true, cap).unwrap_err().to_string();
            assert!(e.contains("needs --presend-live"), "{f}: {e}");
        }
        // the shadow's own --presend-live-ms is not one of ours
        assert!(Cfg::from_argv(&v(&["snipe_engine", "--dip", "--presend-shadow", "--presend-live-ms", "50"]), &p, true, cap).unwrap().is_none());
        // dip24 (owner 10-29 "remove any hard limits"): the fill cap and the fee budget are optional: absent = unlimited fills, 1.0 SOL
        // of failed-attempt fees per rolling 24 h; the routes stay required
        let c = Cfg::from_argv(&without(&["--presend-live-max-fills"]), &p, true, cap).unwrap().unwrap();
        assert_eq!(c.max_fills, 0, "absent = unlimited");
        let c = Cfg::from_argv(&without(&["--presend-live-fee-budget-sol"]), &p, true, cap).unwrap().unwrap();
        assert_eq!(c.fee_budget, 1_000_000_000, "absent = 1.0 SOL per rolling 24 h");
        assert_eq!(Cfg::from_argv(&set("--presend-live-max-fills", "0"), &p, true, cap).unwrap().unwrap().max_fills, 0);
        assert_eq!(Cfg::from_argv(&set("--presend-live-max-fills", "20000"), &p, true, cap).unwrap().unwrap().max_fills, 20_000);
        assert_eq!(Cfg::from_argv(&set("--presend-live-fee-budget-sol", "2"), &p, true, cap).unwrap().unwrap().fee_budget, 2_000_000_000);
        assert!(Cfg::from_argv(&without(&["--presend-live-routes"]), &p, true, cap).is_err());
        // the shadow is needed; real attempts need --live (a dry run does not)
        let mut no_sh = v(&BASE); no_sh.retain(|x| x != "--presend-shadow");
        assert!(Cfg::from_argv(&no_sh, &p, true, cap).unwrap_err().to_string().contains("--presend-shadow"));
        let mut no_live = v(&BASE); no_live.retain(|x| x != "--live");
        assert!(Cfg::from_argv(&no_live, &p, false, cap).unwrap_err().to_string().contains("--live"));
        no_live.push("--presend-live-dry".into());
        assert!(Cfg::from_argv(&no_live, &p, false, cap).unwrap().unwrap().dry);
        // ranges
        for (f, x) in [("--presend-live-k", "0"), ("--presend-live-k", "21"), ("--presend-live-drop", "0"), ("--presend-live-drop", "0.6"), ("--presend-live-deadline-slots", "0"),
                       ("--presend-live-deadline-slots", "9"), ("--presend-live-cu-limit", "10000"), ("--presend-live-cu-price-micro", "2000000"),
                       ("--presend-live-fee-budget-sol", "0"), ("--presend-live-fee-budget-sol", "101"), ("--presend-live-max-per-sec", "0"), ("--presend-live-tip-lamports", "20000000"), ("--presend-live-create-slot", "yes")] {
            assert!(Cfg::from_argv(&set(f, x), &p, true, cap).is_err(), "{f} {x} should be refused");
        }
        // the size within the per-buy cap (live)
        assert!(Cfg::from_argv(&set("--presend-live-size-sol", "0.6"), &p, true, 500_000_000).unwrap_err().to_string().contains("--max-sol"));
        assert!(Cfg::from_argv(&set("--presend-live-size-sol", "0.4"), &p, true, 500_000_000).is_ok());
        // dip26 RE-ARM: its flags pass the start-up check (with --presend-live-rearm on); each needs --presend-live, a parameter needs
        // --presend-live-rearm on; numbers checked at the start; its size within the per-buy cap; off by default (dip25's config)
        let re = with(&["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.4", "--presend-live-rearm-gap-slots", "20", "--presend-live-rearm-quiet-stop", "6:2",
            "--presend-live-rearm-r5-skip", "off"]);
        assert!(check_flags(&re).is_ok(), "{:?}", check_flags(&re));
        for f in RFLAGS { assert!(re.iter().any(|a| a == f), "{f} in the test line"); }
        let c = Cfg::from_argv(&re, &p, true, cap).unwrap().unwrap();
        assert_eq!((c.rearm.on, c.rearm.spend, c.rearm.gap, c.rearm.stop, c.rearm.r5_skip), (true, 400_000_000, 20, pq::QStop { n: 6, m: 2 }, false));
        assert!(!Cfg::from_argv(&v(&BASE), &p, true, cap).unwrap().unwrap().rearm.on, "off by default");
        for f in RFLAGS {
            let e = Cfg::from_argv(&v(&["snipe_engine", "--dip", "--presend-shadow", f, "on"]), &p, true, cap).unwrap_err().to_string();
            assert!(e.contains("needs --presend-live"), "{f}: {e}");
        }
        assert!(Cfg::from_argv(&with(&["--presend-live-rearm-gap-slots", "20"]), &p, true, cap).unwrap_err().to_string().contains("needs --presend-live-rearm on"));
        let e = Cfg::from_argv(&with(&["--presend-live-size-sol", "0.4", "--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.6"]), &p, true, 500_000_000).unwrap_err().to_string();
        assert!(e.contains("REFUSED: --presend-live-rearm-size-sol 0.600 exceeds --max-sol"), "{e}");
        for (f, x) in [("--presend-live-rearm-gap-slots", "x"), ("--presend-live-rearm-gap-slots", "1.5"), ("--presend-live-rearm-size-sol", "abc")] {
            assert!(check_flags(&with(&["--presend-live-rearm", "on", f, x])).is_err(), "{f} {x}");
        }
        for (f, x) in [("--presend-live-rearm", "yes"), ("--presend-live-rearm-gap-slots", "61"), ("--presend-live-rearm-quiet-stop", "6")] {
            let mut a = with(&["--presend-live-rearm", "on"]);
            match a.iter().position(|y| y == f) { Some(i) => a[i + 1] = x.to_string(), None => { a.push(f.to_string()); a.push(x.to_string()); } }
            assert!(Cfg::from_argv(&a, &p, true, cap).is_err(), "{f} {x} should be refused");
        }
    }

    /// the rate caps: one window at k = 4 (~19 a second) against 10 a second per path and 20 global; two windows on two paths
    /// against the global cap; the path's configured budget refuses without taking a token
    #[test]
    fn presend_live_rate_caps() {
        let (mut g, mut pa, mut pb) = (send::TokenBucket::new(20.0, 5), send::TokenBucket::new(10.0, 2), send::TokenBucket::new(10.0, 2));
        let slot_ns = 212_000_000u64;
        let (mut w1, mut w2) = (pl::Pace::new(0, 4, slot_ns), pl::Pace::new(26_000_000, 4, slot_ns));
        let (mut sent1, mut sent2, mut ticks) = (0u64, 0u64, 0u64);
        let mut t = 0u64;
        while t < 10_000_000_000 {
            if w1.due(t) { ticks += 1; if take_rate(&mut g, &mut pa, t, || true).is_ok() { sent1 += 1; } }
            t += 500_000;
        }
        // ~189 due ticks in 10 s; the path cap lets ~10 a second through (+ its burst)
        assert!((185..=192).contains(&ticks), "{ticks}");
        assert!((95..=105).contains(&sent1), "{sent1}");
        // two windows on two paths: 2 x ~19 a second offered, 2 x 10 a second path cap, 20 a second global
        let (mut g, mut s, mut t) = (send::TokenBucket::new(20.0, 5), 0u64, 0u64);
        let (mut w1, mut a1, mut a2) = (pl::Pace::new(0, 4, slot_ns), send::TokenBucket::new(10.0, 2), send::TokenBucket::new(10.0, 2));
        while t < 10_000_000_000 {
            if w1.due(t) && take_rate(&mut g, &mut a1, t, || true).is_ok() { s += 1; }
            if w2.due(t) && take_rate(&mut g, &mut a2, t, || true).is_ok() { sent2 += 1; }
            t += 500_000;
        }
        assert!((185..=210).contains(&(s + sent2)), "{s} + {sent2}");
        // a refused configured budget takes no token (the next attempt still goes)
        let (mut g, mut p) = (send::TokenBucket::new(1.0, 1), send::TokenBucket::new(1.0, 1));
        assert_eq!(take_rate(&mut g, &mut p, 1, || false), Err("rate_path_config"));
        assert_eq!(take_rate(&mut g, &mut p, 2, || true), Ok(()));
        assert_eq!(take_rate(&mut g, &mut p, 3, || true), Err("rate_path"));
        let _ = &mut pb;
    }

    /// the attempt with the engine's real Lighthouse encoding: one packet, accepted by a Helius Sender path's own check (CU price
    /// + a tip to one of its accounts) and by a Jito path's; the deadline is the guard's slot
    #[test]
    fn presend_live_attempt_tx_checks() {
        let user = pk("2g7rYv7yCQuNsxUfr5B61LBfkhYzHMhYTZkcZ6e2iTLE");
        let l = snipe_build::launch_from_target(pk("7oeUduY1zhUwQ3YdSP9CGDYF8nYzfRdhgqtc6wAbpump"), pk("3tNPvytXB9yTZLgh5RGdjrXVxHp89vGeCiwx9juqgp7q"));
        let key = SigningKey::from_bytes(&[7u8; 32]);
        for g in [GuardEnc { disc: 14, op: 5, acct: false }, GuardEnc { disc: 15, op: 4, acct: true }] {
            let helius: Vec<Pk> = send::known_tip_accounts(config::SendKind::Helius).iter().map(|a| pk(a)).collect();
            let (ixs, r) = pl::attempt_ixs(user, &l, 200_000_000, 1_234_567, 90_000, 1_000, guard_ix_enc(g, 461_000_123), Some((helius[3], 200_000)));
            assert_eq!(r.guard, Some(2));
            assert_eq!(u64::from_le_bytes(ixs[2].data[3..11].try_into().unwrap()), 461_000_123, "the deadline slot in the guard");
            let raw = build::sign(&build::compile_v0(user, &ixs, [9u8; 32], &[], &[]).unwrap(), &key);
            assert!(raw.len() <= 1232, "{} bytes", raw.len());
            assert!(send::verify_copy(&raw, config::SendKind::Helius, &helius, "helius-ps").is_ok());
            // the same tip below the Sender's minimum, or without a CU price: refused before sending
            let (ixs2, _) = pl::attempt_ixs(user, &l, 200_000_000, 1, 90_000, 1_000, guard_ix_enc(g, 1), Some((helius[0], 4_999)));
            assert!(send::verify_copy(&build::sign(&build::compile_v0(user, &ixs2, [9u8; 32], &[], &[]).unwrap(), &key), config::SendKind::Helius, &helius, "x").is_err());
            let jito: Vec<Pk> = send::known_tip_accounts(config::SendKind::JitoBundle).iter().map(|a| pk(a)).collect();
            let (ixs3, _) = pl::attempt_ixs(user, &l, 200_000_000, 1, 90_000, 1_000, guard_ix_enc(g, 1), Some((jito[1], 1_000)));
            assert!(send::verify_copy(&build::sign(&build::compile_v0(user, &ixs3, [9u8; 32], &[], &[]).unwrap(), &key), config::SendKind::JitoBundle, &jito, "x").is_ok());
            // the roles read back from the signed tx: the guard, the ATA create and the buy at their indices
            assert_eq!(ix_roles(&raw), (r.guard, r.buy));
        }
    }

    fn pk32(s: &str) -> Pk { bs58::decode(s).into_vec().unwrap().try_into().unwrap() }

    /// the parity tokens' executed txs in chain order: one ExecInfo per (slot, tx index) across the tokens (a tx's events in their
    /// own order; a create not in a trade tx in its own tx): (slot, idx, sig, ExecInfo), and the launches
    fn tape(n: usize) -> Option<(Vec<(u64, u64, [u8; 64], arbx::feeds::ExecInfo)>, HashMap<Pk, Launch>)> {
        let root = env!("CARGO_MANIFEST_DIR");
        let par: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(format!("{root}/testdata/presend_parity.json")).ok()?).ok()?;
        // (slot, idx) -> (sig, [(j, trade)], creates)
        let mut by: std::collections::BTreeMap<(u64, u64), ([u8; 64], Vec<(i64, arbx::dip::TradeEvent)>, Vec<arbx::dip::CreateEvent>)> = Default::default();
        let mut launches = HashMap::new();
        for tk in par["tokens"].as_array().unwrap().iter().take(n) {
            let mint = pk32(tk["mint"].as_str().unwrap());
            let users: Vec<Pk> = tk["users"].as_array().unwrap().iter().map(|u| pk32(u.as_str().unwrap())).collect();
            let la = &tk["launch"];
            let signer = pk32(la["user"].as_str().unwrap());
            let creator = la["creator"].as_str().map(pk32).unwrap_or(signer);
            let (cs, ci) = (la["slot"].as_u64().unwrap(), la["idx"].as_u64().unwrap_or(0));
            for r in tk["trades"].as_array().unwrap() {
                let (s, i, j) = (r[0].as_u64().unwrap(), r[1].as_u64().unwrap(), r[2].as_i64().unwrap());
                let sig: [u8; 64] = bs58::decode(r[3].as_str().unwrap()).into_vec().unwrap().try_into().unwrap();
                by.entry((s, i)).or_insert_with(|| (sig, Vec::new(), Vec::new())).1.push((j, arbx::dip::TradeEvent { mint, sol: r[6].as_u64().unwrap(), tok: r[7].as_u64().unwrap(),
                    buy: r[5].as_u64().unwrap() == 1, user: users[r[4].as_u64().unwrap() as usize], vsol: r[8].as_u64().unwrap(), vtok: r[9].as_u64().unwrap(),
                    fbps: r[10].as_u64().unwrap_or(0), cbps: r[11].as_u64().unwrap_or(0) }));
            }
            by.entry((cs, ci)).or_insert_with(|| ([1; 64], Vec::new(), Vec::new())).2.push(arbx::dip::CreateEvent { mint, bonding_curve: [0; 32], user: signer, creator });
            launches.insert(mint, snipe_build::launch_from_target(mint, creator));
        }
        let all = by.into_iter().map(|((s, i), (sig, mut tr, cr))| {
            tr.sort_by_key(|x| x.0);
            (s, i, sig, arbx::feeds::ExecInfo { index: i, fee: 5000, ok: true, trades: tr.into_iter().map(|x| x.1).collect(), creates: cr, mayhem: false })
        }).collect();
        Some((all, launches))
    }

    fn arrival(slot: u64, sig: [u8; 64], payer: Pk, ok: bool, exec: Option<arbx::feeds::ExecInfo>, t_rx: u64) -> arbx::feeds::Arrival {
        let tx = arbx::tx::Tx { sig, keys: vec![payer], ..Default::default() };
        arbx::feeds::Arrival { feed: 0, slot, t_rx, t_decoded: t_rx, executed: Some(ok), tx, poh: None, raw: arbx::feeds::RawTx::None, exec: exec.map(Arc::new) }
    }

    fn recs(orx: &crossbeam_channel::Receiver<Out>) -> Vec<serde_json::Value> { orx.try_iter().filter_map(|o| match o { Out::Rec(v) => Some(v), Out::Line(_) => None }).collect() }

    /// THE WIRING on the parity tapes, as the event loop calls it (on_arrival, on_exec, the shadow's presend_tx_live, tick):
    ///  * every live trigger is matched by the shadow's presend_arm (chain order: no live-only / shadow-only);
    ///  * a window arms on each non-create-slot trigger (create-slot ones are skipped, as the flag's default), blocked while one is
    ///    armed on the token;
    ///  * injected attempts resolve from the feed: a failed one through the failed-tx side channel (6042 at the buy index, its
    ///    fee), a fill from our buy TradeEvent (a position, the token blocked for the reactive bot, the attempts paused with one
    ///    position per server, its exit at entry slot + 2);
    ///  * the max-fills cap (scenario A) and the fee budget (scenario B) stop the stream; the records carry what the evaluator reads
    #[test]
    fn presend_live_wiring_on_parity_tapes() {
        let Some((txs, launches)) = tape(120) else { eprintln!("presend_parity.json missing: skipped"); return };
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _g = rt.enter();
        // dip19: the tests that open pre-send positions (the process-wide ACCT counters) run one at a time
        let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let inflight0 = ACCT.inflight.load(Ordering::SeqCst);
        // the feed's failed-tx side channel watches our (test) wallet
        arbx::feeds::own_fail_watch([0x5Au8; 32]);
        for scenario in ["A: fills, max 2", "B: no fills, fee budget 20 failed attempts"] {
            let user = [0x5Au8; 32];
            let mut cfg = Cfg::from_argv(&v(&BASE), &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
            let fills_on = scenario.starts_with('A');
            cfg.max_fills = if fills_on { 2 } else { 100 };
            cfg.fee_budget = if fills_on { 1_000_000_000 } else { 20 * cfg.fail_fee() };
            let fail_fee = cfg.fail_fee();
            let cfg_json = cfg.json();
            let (mut p, atx, orx) = PsLive::for_test(cfg, user);
            // PRESEND_LIVE_RECORDS_OUT=FILE: scenario A's records (the shadow's and the probe's) for the evaluator's plumbing test
            let out_file = std::env::var("PRESEND_LIVE_RECORDS_OUT").ok().filter(|_| fills_on);
            if let Some(f) = &out_file { let _ = std::fs::remove_file(f); }
            let log = DipLog::open(out_file.clone()).unwrap();
            log.w(serde_json::json!({"ev": "run_start", "t": 1_792_900_000_000_000_000u64, "presend_live": cfg_json, "synthetic": true}));
            let mut ps = arbx::presend::Shadow::new(arbx::presend::Params::default());
            let launch_of = |m: &Pk| launches.get(m).cloned();
            let (mut seq, mut n_fail, mut n_fill) = (0u64, 0u64, 0u64);
            let roles = pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) };
            let err6042 = [8u8, 0, 0, 0, 5, 25, 0, 0, 0, 0x9a, 0x17, 0, 0];
            let mut slot_now = 0;
            for (s, idx, sig, x) in &txs {
                slot_now = slot_now.max(*s);
                let a = arrival(*s, *sig, [3u8; 32], true, Some(x.clone()), *s * 1_000_000);
                p.on_arrival(&a, slot_now);
                p.on_exec(&a, x, slot_now, launch_of, &|_| false, None);
                let marks: Vec<[u64; 5]> = (0..=x.trades.len()).map(|_| [0u64; 5]).collect();
                presend_tx_live(&mut ps, *s, slot_now, x, sig, *s, &marks, &log, Some(&mut p));
                // the sender's part: one attempt per armed window per tx, registered; most fail (6042), every 7th fills (scenario A)
                let armed: Vec<(Pk, u64)> = p.armed.iter().map(|(m, w)| (*m, *w)).collect();
                // dip24: a paused sender (the rolling fee budget) sends nothing
                let armed = if p.sh.pause_fee.load(Ordering::Relaxed) { Vec::new() } else { armed };
                for (m, w) in armed {
                    seq += 1;
                    let mut sg = [0u8; 64]; sg[..8].copy_from_slice(&seq.to_be_bytes()); sg[8] = 0xA7; sg[9] = fills_on as u8;
                    let att = Att { sp: None, w, n: 1, mint: m, sig: sg, tag: pl::PS_TAG | seq, path: "helius-ps".into(), client: "JitoLabs".into(), slot: *s, deadline: *s + 1, lim: 1.0,
                        min_out: 1, p_sign: 1.0, sign_pos: (*s, *idx as u32, 0), t_send: *s * 1_000_000, roles, tip: 200_000, wst: "written", ob6: 0.0, grd: Grd::default(), fa: None, bd: None, x46: Default::default(), rf: None, rg: None, rv7: None };
                    atx.send(att).unwrap();
                    assert!(p.blocks_reactive(&m).is_some(), "an armed token is not for the reactive bot");
                    if fills_on && seq % 7 == 0 {
                        // our buy at the window's latest curve state (the size at that price)
                        let (wv, wt) = p.sh.wins.lock().unwrap().iter().find(|x| x.id == w).map(|x| (x.vsol, x.vtok)).unwrap();
                        let tok = pl::buy_out(wv, wt, 550_000_000, 0.0125);
                        let ev = arbx::dip::TradeEvent { mint: m, sol: 543_209_876, tok, buy: true, user, vsol: wv + 543_209_876, vtok: wt - tok, fbps: 95, cbps: 30 };
                        let xf = arbx::feeds::ExecInfo { index: 50, fee: 5_090, ok: true, trades: vec![ev], creates: Vec::new(), mayhem: false };
                        let af = arrival(*s, sg, user, true, Some(xf.clone()), *s * 1_000_000 + 40_000_000);
                        p.on_arrival(&af, slot_now);
                        p.on_exec(&af, &xf, slot_now, launch_of, &|_| false, None);
                        n_fill += 1;
                        assert_eq!(p.blocks_reactive(&m), Some("presend_position"));
                        let other = [0x99u8; 32];
                        assert_eq!(p.blocks_reactive(&other), Some("presend_position_open"), "one position per server");
                        assert!(p.sh.pause_pos.load(Ordering::Relaxed), "attempts paused while it is held");
                    } else {
                        arbx::feeds::own_fail_note(&sg, Some(&user[..]), *s, 60, fail_fee, &err6042);
                        let af = arrival(*s, sg, user, false, None, *s * 1_000_000 + 30_000_000);
                        p.on_arrival(&af, slot_now);
                        n_fail += 1;
                    }
                }
            }
            // the shadow's last slots (it works 2 slots late), then the run's end
            ps.complete();
            for e in ps.drain() { if e.rec["ev"] == "presend_arm" { p.on_shadow_arm(&e.rec); } }
            p.tick(slot_now + 50, None);
            let end = p.finish(slot_now + 50, None);
            let r = recs(&orx);
            if out_file.is_some() { log.w_all(r.iter().cloned()); log.w(serde_json::json!({"ev": "run_end", "t": 1_792_903_600_000_000_000u64, "presend_live": end.clone()})); }
            let ev = |k: &str| r.iter().filter(|x| x["ev"] == k).count();
            eprintln!("presend live wiring [{scenario}]: {} txs | triggers {} armed {} skips {:?} | attempts {seq} (failed {n_fail}, fills {n_fill}) | records arm {} disarm {} land {} fill {} \
                       exit {} stop {:?} parity {} | results {}", txs.len(), p.st.triggers, p.st.armed, p.st.skips, ev("presend_live_arm"), ev("presend_live_disarm"),
                ev("presend_attempt_land"), ev("presend_live_fill"), ev("presend_live_exit"), p.stopped, ev("presend_live_parity"), end["results"]);
            // parity: every live trigger matched by the shadow's presend_arm, none on either side alone
            assert!(p.st.triggers > 50);
            assert_eq!((p.st.parity_live_only, p.st.parity_shadow_only, p.st.parity_matched), (0, 0, p.st.triggers));
            // arming: create-slot triggers skipped by default; every other trigger armed or blocked (no other reason here)
            assert!(p.st.skips.get("create_slot").copied().unwrap_or(0) > 0);
            assert_eq!(p.st.armed + p.st.skips.values().sum::<u64>(), p.st.triggers);
            assert_eq!(ev("presend_live_arm") as u64, p.st.armed);
            // every attempt resolved and recorded; the failed ones as 6042 through the side channel, with their fee and block index
            assert_eq!(ev("presend_attempt_land") as u64, seq);
            let lands: Vec<&serde_json::Value> = r.iter().filter(|x| x["ev"] == "presend_attempt_land").collect();
            assert_eq!(lands.iter().filter(|x| x["res"] == "6042").count() as u64, n_fail);
            assert!(lands.iter().filter(|x| x["res"] == "6042").all(|x| x["fee"] == fail_fee && x["idx"] == 60 && x["slot"].is_u64() && x["a"].is_f64()));
            assert_eq!(p.st.fees, n_fail * fail_fee);
            if fills_on {
                assert_eq!((p.st.fills, n_fill), (2, 2));
                assert_eq!(ev("presend_live_fill"), 2);
                assert_eq!(lands.iter().filter(|x| x["res"] == "ok").count(), 2);
                assert_eq!(p.stopped, Some("max_fills"));
                    // their exits: at entry slot + 2 or on a +10% / -20% value (no send path in the test: "sell by hand")
                assert_eq!(ev("presend_live_exit"), 2);
                assert!(r.iter().filter(|x| x["ev"] == "presend_live_exit").all(|x| ["time-limit", "time-ms", "take-profit", "stop-loss"].contains(&x["why"].as_str().unwrap())
                    && (x["why"] != "time-limit" || x["slots_held"].as_i64().unwrap() >= 2)));
            } else {
                assert_eq!(p.st.fills, 0);
                // dip24: the rolling 24 h budget PAUSES the sender at 20 failed attempts (synthetic feed clock: < 24 h, so it never rolls
                // back under); the stream is not stopped
                assert_eq!(p.stopped, Some("run_end"), "only the run's end stops it");
                assert!(p.fee_paused());
                assert_eq!(n_fail, 20, "the sender paused at the fee budget");
            }
            let whys = ["expired", "whale_sold", "filled", "stopped", "token_gone"];
            assert!(r.iter().filter(|x| x["ev"] == "presend_live_disarm").all(|x| whys.contains(&x["why"].as_str().unwrap())));
            assert_eq!(ev("presend_live_disarm") as u64, p.st.armed, "every armed window disarmed once");
            drop(p);
        }
        assert_eq!(ACCT.inflight.load(Ordering::SeqCst), inflight0, "the positions' accounting released");
    }

    /// a simulation / status error as the feed's text (`rec::tx_error` style) for `classify`
    fn err_text(e: &serde_json::Value) -> String {
        if e.is_null() { return String::new(); }
        if let Some(ie) = e.get("InstructionError") {
            let i = ie[0].as_u64().unwrap_or(99);
            if let Some(c) = ie[1].get("Custom").and_then(|x| x.as_u64()) { return format!("ix{i}:custom:0x{c:x}"); }
            return format!("ix{i}:{}", ie[1].as_str().map(|x| x.to_string()).unwrap_or_else(|| ie[1].to_string()));
        }
        format!("tx:{e}")
    }

    /// READ-ONLY ON-CHAIN CHECK (zero cost: simulateTransaction with sigVerify off and replaceRecentBlockhash; nothing is signed by
    /// the wallet, nothing is sent). Run by hand:
    ///   PRESEND_SIM_MINTS=mint,mint,... cargo test --release --bin snipe_engine presend_live_sim -- --ignored --nocapture
    /// The RPC URL is read from ~/.config/sniper/ck_rpc_url (never printed). Each live pump token (create_v2, bonding curve at
    /// 25..100 SOL, not complete): an attempt AS our prod wallet (a funded system account) with the engine's own instruction list
    /// (Lighthouse deadline verified on chain as the engine does at start, the NON-idempotent T22 ATA create, the WSOL ATA, the
    /// buy, a Helius tip): (a) 6042 above the limit and a fill below it, and both sides of a +-0.05% limit; (b) the ATA already
    /// there (an idempotent create of it first, and as a real holder) fails at the create; (c) a passed deadline fails at the
    /// guard; the CU of the successful attempt
    #[test]
    #[ignore]
    fn presend_live_sim_onchain() {
        let home = std::env::var("HOME").unwrap();
        let url = std::fs::read_to_string(format!("{home}/.config/sniper/ck_rpc_url")).expect("~/.config/sniper/ck_rpc_url").trim().to_string();
        let mints: Vec<Pk> = std::env::var("PRESEND_SIM_MINTS").expect("PRESEND_SIM_MINTS=mint,mint").split(',').filter(|x| !x.is_empty()).map(|x| pk(x.trim())).collect();
        let spends: Vec<u64> = std::env::var("PRESEND_SIM_SPENDS").ok().map(|x| x.split(',').filter_map(|y| y.trim().parse().ok()).collect()).unwrap_or(vec![200_000_000]);
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        rt.block_on(async move {
            let rpc = rpc::Rpc::new(url);
            let user = pk("2g7rYv7yCQuNsxUfr5B61LBfkhYzHMhYTZkcZ6e2iTLE");
            let key = SigningKey::from_bytes(&[42u8; 32]); // not the wallet's key: sigVerify is off
            let bal = rpc.call("getBalance", serde_json::json!([b58(&user)])).await.unwrap()["value"].as_u64().unwrap();
            println!("SIM as {} (balance {:.4} SOL; its signature is not checked, nothing is sent)", b58(&user), bal as f64 / 1e9);
            let (g, _) = verify_slot_guard(&rpc, &key, user).await.expect("the Lighthouse slot deadline (as the engine verifies it at start)");
            let helius: Vec<Pk> = send::known_tip_accounts(config::SendKind::Helius).iter().map(|a| pk(a)).collect();
            let sim = |ixs: Vec<build::Ix>, payer: Pk| { let rpc = &rpc; let key = &key; async move {
                let bh = rpc.latest_blockhash().await.map(|x| x.0).unwrap_or([0u8; 32]);
                let raw = build::sign(&build::compile_v0(payer, &ixs, bh, &[], &[]).unwrap(), key);
                let b64 = base64::engine::general_purpose::STANDARD.encode(&raw);
                let v = rpc.call("simulateTransaction", serde_json::json!([b64, { "sigVerify": false, "replaceRecentBlockhash": true, "encoding": "base64", "commitment": "processed" }])).await.unwrap();
                let val = v["value"].clone();
                (err_text(&val["err"]), val["unitsConsumed"].as_u64().unwrap_or(0), raw.len(), v["context"]["slot"].as_u64().unwrap_or(0),
                 val["logs"].as_array().map(|a| a.iter().rev().take(4).filter_map(|x| x.as_str().map(|s| s.to_string())).collect::<Vec<_>>()).unwrap_or_default())
            } };
            let (mut cu_ok, mut n_tok) = (Vec::new(), 0);
            let mut fails = Vec::new();
            for mint in &mints {
                let bc = snipe_build::bonding_curve(mint);
                let ai = rpc.call("getAccountInfo", serde_json::json!([b58(&bc), { "encoding": "base64", "commitment": "processed" }])).await.unwrap();
                let Some(d) = ai["value"]["data"][0].as_str().and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok()) else { println!("{}: no bonding curve", b58(mint)); continue };
                if d.len() < 49 { continue; }
                let (vt, vs, complete) = (u64::from_le_bytes(d[8..16].try_into().unwrap()), u64::from_le_bytes(d[16..24].try_into().unwrap()), d[48] != 0);
                let mi = rpc.call("getAccountInfo", serde_json::json!([b58(mint), { "encoding": "base64", "dataSlice": { "offset": 0, "length": 0 } }])).await.unwrap();
                let t22 = mi["value"]["owner"].as_str() == Some("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb");
                if complete || !t22 || !(25_000_000_000..100_000_000_000).contains(&vs) { println!("{}: skipped (complete {complete}, token-2022 {t22}, curve {:.1} SOL)", b58(mint), vs as f64 / 1e9); continue; }
                // the token's own fee rate: its latest trade's TradeEvent (protocol + creator bps), as the engine reads it from the feed
                let sg = rpc.call("getSignaturesForAddress", serde_json::json!([b58(mint), { "limit": 5 }])).await.unwrap();
                let (mut fr, mut fees) = (arbx::presend::fee_rate(0, 0), (0, 0));
                for x in sg.as_array().into_iter().flatten() {
                    let Ok(t) = rpc.call("getTransaction", serde_json::json!([x["signature"], { "encoding": "json", "maxSupportedTransactionVersion": 0 }])).await else { continue };
                    let logs: Vec<String> = t["meta"]["logMessages"].as_array().map(|a| a.iter().filter_map(|y| y.as_str().map(String::from)).collect()).unwrap_or_default();
                    if let Some(e) = arbx::dip::trade_events(&logs).into_iter().find(|e| e.mint == *mint) { fr = arbx::presend::fee_rate(e.fbps, e.cbps); fees = (e.fbps, e.cbps); break; }
                }
                n_tok += 1;
                let l = snipe_build::launch_from_target(*mint, *mint);
                let slot = rpc.slot().await.unwrap();
                println!("\n{} curve {:.2} SOL, price {:.4e}, fee rate {:.4} (event fee bps {:?}), slot {slot}", b58(mint), vs as f64 / 1e9, vs as f64 / vt as f64, fr, fees);
                // the curve right now (an active token moves between two simulations: each case reads it again)
                let curve = || { let rpc = &rpc; let bc = bc; async move {
                    let ai = rpc.call("getAccountInfo", serde_json::json!([b58(&bc), { "encoding": "base64", "commitment": "processed" }])).await.ok()?;
                    let d = base64::engine::general_purpose::STANDARD.decode(ai["value"]["data"][0].as_str()?).ok()?;
                    Some((u64::from_le_bytes(d[8..16].try_into().ok()?), u64::from_le_bytes(d[16..24].try_into().ok()?)))
                } };
                for &spend in &spends {
                    let att = |drop: f64, deadline: u64, (vt, vs): (u64, u64)| {
                        let (mo, _, _) = pl::limit_min_out(vs, vt, spend, fr, drop).unwrap();
                        pl::attempt_ixs(user, &l, spend, mo, CU_DEFAULT as u32, 1_000, guard_ix_enc(g, deadline), Some((helius[0], 200_000)))
                    };
                    let c0 = curve().await.unwrap_or((vt, vs));
                    let mut cases: Vec<(&str, Vec<build::Ix>, pl::Roles, Pk, Option<&str>)> = Vec::new();
                    let (x, r) = att(0.12, slot + 5, c0); cases.push(("a above the limit (limit = price x 0.88)", x, r, user, Some("6042")));
                    let (x, r) = att(-0.03, slot + 5, c0); cases.push(("a below the limit (limit = price x 1.03)", x, r, user, Some("ok")));
                    let (x, r) = att(0.0005, slot + 5, c0); cases.push(("a boundary: limit = price x 0.9995", x, r, user, None));
                    let (x, r) = att(-0.0005, slot + 5, c0); cases.push(("a boundary: limit = price x 1.0005", x, r, user, None));
                    // (b) the ATA already there: an idempotent create of it first; the attempt's own Create then fails
                    let (mut x, mut r) = att(-0.03, slot + 5, c0);
                    x.insert(2, build::create_ata_idempotent_ix(user, user, *mint, *pda::TOKEN_2022));
                    for f in [&mut r.guard, &mut r.ata, &mut r.buy, &mut r.tip] { if let Some(i) = f.as_mut() { *i += 1; } }
                    cases.push(("b ATA exists (created first in the same tx)", x, r, user, Some("ata_exists")));
                    // (c) the deadline passed
                    let (x, r) = att(-0.03, slot.saturating_sub(3), c0); cases.push(("c deadline passed (slot - 3)", x, r, user, Some("deadline")));
                    let (x, r) = att(-0.03, slot, c0); cases.push(("c deadline = the slot read just before", x, r, user, None));
                    println!("  spend {:.3} SOL:", spend as f64 / 1e9);
                    for (name, ixs, roles, payer, want) in cases {
                        // the price cases at the curve of this moment (the others do not depend on it)
                        let ixs = match name.split(':').next().unwrap_or("") {
                            _ if name.starts_with("a ") => {
                                let c = curve().await.unwrap_or(c0);
                                let drop = if name.contains("0.88") { 0.12 } else if name.contains("1.03") { -0.03 } else if name.contains("0.9995") { 0.0005 } else { -0.0005 };
                                att(drop, slot + 5, c).0
                            }
                            _ => ixs,
                        };
                        let (err, cu, bytes, ctx, logs) = sim(ixs, payer).await;
                        let res = pl::classify(&err, &roles);
                        let ok = want.is_none_or(|w| w == res);
                        if !ok { fails.push(format!("{} {name}: {res} ({err}) want {want:?}", b58(mint))); }
                        if res == "ok" { cu_ok.push(cu); }
                        println!("    {name:44} -> {res:10} {err:24} CU {cu:6} | {bytes} bytes, sim slot {ctx}{}", if ok { "" } else { "   <-- UNEXPECTED" });
                        if !ok { for lg in logs.iter().rev() { println!("        {lg}"); } }
                    }
                }
                // (b) as a REAL holder of the token (its Token-2022 ATA exists): the attempt fails at the create
                let la = rpc.call("getTokenLargestAccounts", serde_json::json!([b58(mint)])).await.unwrap();
                let curve_ata = snipe_build::assoc_bonding_curve(&bc, mint);
                for e in la["value"].as_array().into_iter().flatten().take(12) {
                    let acc = pk(e["address"].as_str().unwrap());
                    if acc == curve_ata { continue; }
                    let p = rpc.call("getAccountInfo", serde_json::json!([b58(&acc), { "encoding": "jsonParsed" }])).await.unwrap();
                    let Some(owner) = p["value"]["data"]["parsed"]["info"]["owner"].as_str().map(pk) else { continue };
                    if snipe_build::assoc_user(&owner, mint) != acc { continue; }
                    let o = rpc.call("getAccountInfo", serde_json::json!([b58(&owner), { "encoding": "base64", "dataSlice": { "offset": 0, "length": 0 } }])).await.unwrap();
                    if o["value"]["owner"].as_str() != Some("11111111111111111111111111111111") || o["value"]["lamports"].as_u64().unwrap_or(0) < 10_000_000 { continue; }
                    let (mo, _, _) = pl::limit_min_out(vs, vt, 1_000_000, fr, -0.03).unwrap();
                    let (x, r) = pl::attempt_ixs(owner, &l, 1_000_000, mo, 90_000, 1_000, guard_ix_enc(g, slot + 5), Some((helius[0], 200_000)));
                    let (err, cu, _, _, _) = sim(x, owner).await;
                    let res = pl::classify(&err, &r);
                    println!("  b as a real holder ({}..., its T22 ATA exists): {res} ({err}) CU {cu}", &b58(&owner)[..8]);
                    if res != "ata_exists" { fails.push(format!("{} holder: {res} ({err})", b58(mint))); }
                    break;
                }
            }
            cu_ok.sort();
            println!("\nSUMMARY: {n_tok} live tokens simulated; successful attempts' CU: min {:?} median {:?} max {:?} (limit used in the sim {})",
                cu_ok.first(), cu_ok.get(cu_ok.len() / 2), cu_ok.last(), CU_DEFAULT);
            for f in &fails { println!("UNEXPECTED: {f}"); }
            assert!(n_tok >= 1, "no live token to simulate on");
            assert!(fails.is_empty(), "{} unexpected result(s)", fails.len());
        });
    }
}
