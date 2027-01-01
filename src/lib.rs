//! arbx: an atomic, self-funded Solana DEX arbitrage bot (evolved from arb-lab). It never trades ahead of user orders,
//! never sandwiches and uses only its own capital.
//!   input       every feed at once (raw UDP shreds, DoubleZero multicast, ShredStream gRPC, Yellowstone deshred / tx)
//!   processing  follow watched pools' confirmed state, look for a profitable round trip
//!   output      shadow mode: record every decision with per-feed arrival times and our own stage timings
//!   send        one-transaction Jito bundles whose route reverts unless it is profitable
//!
//! The library holds every module; `main.rs` is the command line over it (PLAN WP-01 item 1), so integration tests,
//! offline subcommands and the verifier client can use the engine without the CLI.
pub mod accuracy;
pub mod alerts;
pub mod alts;
pub mod bands;
pub mod budget;
pub mod build;
pub mod campaign;
pub mod chainfetch;
pub mod classify;
pub mod commit;
pub mod config;
pub mod control;
pub mod crowding;
/// dip118 CREW (notes only): the frozen CREWMODEL's core, pure (src/bin/snipe_engine/ps125_crew.rs is its thread)
pub mod crew;
/// dip121 CV (Coin Value): the pure core
pub mod cv;
pub mod cv_live;
pub mod cu_table;
pub mod dip;
pub mod dip_imit;
pub mod dip_model;
pub mod dip_shred;
pub mod engine;
pub mod exec;
pub mod experiments;
pub mod fast;
pub mod feeds;
pub mod forks;
pub mod lat;
pub mod leaders;
pub mod ledger;
pub mod netcount;
pub mod notify;
/// dip24 OBSERVATORY: log-only shadow modules on their own thread (src/obs/; ops/obs/OBSERVATORY.md)
pub mod obs;
pub mod overlay;
pub mod pda;
pub mod pools;
pub mod poolrefresh;
pub mod presend;
pub mod presend_live;
pub mod presend_quiet;
// dip63: the lean try shape (pure; nothing sends it until a later dip63 part wires the "lean" send profiles)
pub mod presend_lean;
// dip52 PRE-DL7 v1: the frozen holder-dump arm rule (pure; the engine wrapper is src/bin/snipe_engine/ps52_predl7.rs)
pub mod predl7;
pub mod predl7m;
pub mod hm1;
// dip62q: the DX1 scorer (pure; the per-slot verdict of an armed DEVX window, predl7m::Core::clock)
pub mod dx1;
// dip62s LR1 (launch reaction): the create-slot trigger, the study's 35 inputs, the frozen model, the L1 rule, the paper (pure; the engine
// wrapper is src/bin/snipe_engine/lr1ctl.rs)
pub mod lr1;
// dip63: one generic tree-ensemble evaluator over a slice (PF1's; LR1 / DX1 / HM1 keep their own)
pub mod gbt;
// dip77 LWR3 (launchwatch reactive arm R3): the study's tape rows, events, 93 inputs, wallet ledger, the frozen model's trigger (pure;
// the engine wrapper is src/bin/snipe_engine/lwr3ctl.rs)
pub mod lwr3;
// dip63 PF1 (payer, first dump): the model file, the payer table, the live counts, the create facts, the decision, the window, the paper
// (pure; the engine wrapper is src/bin/snipe_engine/ps63_pf1.rs + pf1ctl.rs, the replay src/bin/pf1_replay.rs)
pub mod pf1;
// dip65 RUG GUARD: rule A (re-arm fleet / launch-wallet skip), B (small-holder floor, log), C (no history, log): the pure state and rules
// (the engine wrapper is src/bin/snipe_engine/ps65_rg.rs, the parity replay src/bin/rugguard_replay.rs)
pub mod rugguard;
// dip89 BUNDLEBAIT: the bait-dump filters of the re-arm arm (rule A the launch run, rule B the create-slot seller): the pure state and rules
// (the engine wrapper is src/bin/snipe_engine/ps89_bb.rs, the parity replay src/bin/bundlebait_replay.rs)
pub mod bundlebait;
// dip90 BOUNCER (bn1): the 7-day dump ledger, the slot-end window of the state arms (shared with SEER) and BOUNCER's pure core
// (the engine wrapper is src/bin/snipe_engine/ps90_bn1.rs, the parity replay + ledger seed tool src/bin/bn1_replay.rs)
pub mod dumpled;
// dip90 part 4: what a fill landed behind (one big sell or a run of small ones): the tag of live fills and papers
pub mod behind;
pub mod slotarm;
pub mod bouncer;
// dip90: the collector tape's reader / cache / block-order feed for the offline tools (never the engine)
pub mod tape90;
// dip90 SEER (sr1): the pure core (the 137 model inputs, the scorer, the two window tracks), its preload file and the offline driver
// (the parity replay + the seed tool: src/bin/sr1_replay.rs)
pub mod seer;
pub mod seer_pre;
pub mod seer_run;
pub mod seller;
pub mod seller_both;
pub mod seller_model;
pub mod seller_n89;
pub mod seller_live;
pub mod seller_paper;
pub mod seller_pre;
pub mod seller_tape;
// dip113 stage 2: the buyer forecast (78 inputs of who is around a coin, wallet records, two forests and a line; pure)
pub mod buyers;
pub mod seller3;
// dip115 MARKHOR 2 (mk2): a model of its own: gate, five models, step 2, choice, price, book (pure; the engine part is ps120_mk2.rs)
pub mod markhor_alt;
pub mod markhor_poolbook;
pub mod markhor_pools;
pub mod markhor_sleep;
pub mod memsay;
pub mod markhor;
#[cfg(feature = "memprof")]
pub mod memprof;
// dip112 SWEEP (sw1): the wider seller arm: inputs, sellers' records, two forests, paper (pure; the engine part is ps113_sw1.rs)
pub mod sweep;
// dip90 part 3: THE GATE TAP's pure core (the classifier by shape, the per-token ring + the window's copy, the book, the SHADOW rule on
// slotarm) and the tape side of its offline tool (src/bin/gate_replay.rs); the engine glue is ps90_gate.rs + the feed-side tap
pub mod gatetap;
pub mod tape90g;
// dip91 THE RECORD TAP's pure core (which rival txs count, the daily list, the per-token record sums REC, the readers' atomic cells);
// the engine glue is ps91_rec.rs + the feed-side tap in src/feeds, the parity replay src/bin/rec_replay.rs
pub mod rectap;
pub mod tape91;
// dip92 RECON ("rec1"): the REC arm's pure core (the frozen rule, the slot cap, the runs); the engine wrapper is ps92_rec1.rs
pub mod recon;
// dip93 BOTH (keys sr1_*): SEER's landing slots AND the rivals' record strength: the pure core; the engine wrapper is ps93_both.rs
pub mod both;
// dip94 THE SEND PLAN ("sp1"): the plan file's rules, the spread of the price steps over a slot's tries, a slot's cost (pure); the engine
// part is ps94_sp1.rs
pub mod jitotip;
pub mod sendplan;
pub mod flagsize;
/// dip104 SIZER: the buy's size decided on chain at the landing (the pure part: the table, the instruction's numbers, the list, the paper)
pub mod sizer;
/// dip104: the guard program's code hash, read the same way from a file and from the chain
pub mod guardhash;
pub mod crowdexit;
// dip79 "buy_alt": the static address lookup table of the pre-sent buy's fixed accounts (pure: the list, the table's state and checks,
// the engine's view, the lookup-table program's instructions; the engine part is src/bin/snipe_engine/ps79_alt.rs, the tool src/bin/buyalt_ops.rs)
pub mod buy_alt;
pub mod mc1;
pub mod sch;
// dip71 LEADCOPY: the tables file, the leader floors, the would-window paper (the study's sim.backrun)
pub mod lc;
// dip70 PAPER: the one paper for every arm (the pure core, the frozen landing model, the window assembler, the offline tape)
pub mod paper;
pub mod paper_model;
pub mod paper_win;
pub mod paper_tape;
pub mod paper_arms;
pub mod paper_online;
// dip53 MH1: the Mayhem pre-send rule (pure, log-only; the engine wrapper is src/bin/snipe_engine/ps53_mh1.rs)
pub mod mh1;
// dip55 MH1 LIVE: the trade instructions on a Mayhem curve, tested against landed transactions
pub mod mh1_ix;
/// dip56: per-token rolling counters for arm rules (WF1 first)
pub mod toktrack;
/// dip56: WF1 (wallet follow), the rule (log / paper only)
pub mod wf1;
// dip62: WF1 LIVE, the pure parts (guard instruction, try shape, wallet split, error classes, break-even)
pub mod wf1_live;
/// dip57: BT1 / BT2 ("busy token" dip pre-send), the rule and its paper
pub mod bt;
// dip43 A3: the true token-balance book (off unless --presend-live-tbal on)
pub mod ps43_book;
/// dip36 FP-NOBOT (log-only): the frozen no-follower-bot filter (models, inputs, chain store)
pub mod fpnb;
/// dip82 KESTREL-Lite: the 122 first-shred launch features of launchbest-1217, the frozen LightGBM model, the warm-start state and the
/// live adapter (moved from the FRA probe src/bin/apex_probe: the probe and the dip engine's "kestrel" arm share this code)
pub mod kestrel;
// dip67 GRAD-DUMP: PumpSwap events, pool math, buy / sell builders, the fleet bags, the trigger and its paper (pure)
pub mod gd;
/// dip95 THE POOL ARM (P32): pools, rivals' tries, the 32 inputs, the frozen model's decision per slot (pure)
pub mod pool;
/// dip95 (offline only): the collector's tape as the pool arm's transactions
pub mod tape95;
pub mod probe;
pub mod proglog;
pub mod provenance;
pub mod quote;
pub mod reads;
pub mod rec;
pub mod replay;
pub mod rpc;
pub mod runtime;
// dip63: the send profile file (pure: parse / validate / ladders / lane plans / A/B cells; src/bin/snipe_engine/sendctl.rs reads it)
pub mod sendprof;
#[cfg(test)]
mod scenarios;
pub mod send;
pub mod snipe;
pub mod snipe_build;
pub mod store;
pub mod store_health;
pub mod supervisor;
pub mod tip;
pub mod tx;
pub mod venues;
pub mod wallet;
pub mod watchdog;

/// the build script, included so its pure helpers (the resolved ref file of `rerun-if-changed`) are unit-tested
#[cfg(test)]
#[allow(dead_code)]
#[path = "../buildinfo.rs"]
mod buildinfo_script;
