# dip52 S-ARM (presend10 "A2-d12-s2-th30-W20") — engine port: scorer, parity, Mayhem check, integration design

Branch `dip52-sarm` on 208ba31d (dip51b). NEW files only; pslive.rs and every existing engine file are untouched; nothing is wired,
deployed or started. Labels: MEASURED (with counts) / INFERRED / NOT DONE. All P&L is PAPER.

## 0. Read this first: the Mayhem paper edge is priced on a curve those tokens are not on

MEASURED on the shadow's own decoded tape, slots 470684744..471108067 (25.4 h, 5,022,692 trade rows; `mayhem_reprice.py`,
`results/mayhem_reprice.md`):

- The shadow (and presend10) price every token from the virtual TOKEN reserves alone on pump's standard constant product
  (price ~ 1/vtok^2, reserve SOL = K/vtok). The trade events also carry the virtual SOL reserves. On Mayhem tokens
  **1.0% of 1,317,656 trade rows are on the standard K**; vsol x vtok / K is 0.0055 / 0.109 / 1.04 (p10 / p50 / p90).
- At the 8,751 frozen th30 Mayhem arms the REAL reserve is **0.36 SOL median (p10 0.10, p90 2.01)**; the shadow assumed 29..117 SOL.
  **0 of 8,751** windows were armed on a standard-K curve.
- The agent (event user BwWK17cb.., tx signer Gygj9QQb..) makes 63.5% of Mayhem trade rows on 7,291 of 7,303 Mayhem mints. Its sells
  move the token reserves by 1.65% (median, what the shadow sees) but the REAL price by 18.7%; the reserve SOL changes by a median
  -0.71 SOL beyond the trade's own SOL. Its buys lift the real price by 18.6% (other wallets' buys: 1.85%). Every trade is priced by
  constant product on the previous row's REPORTED reserves (median ratio 1.0000), so the reported reserves are the real pricing state.
  Why the reserve jumps on agent trades is NOT understood (NOT DONE).
- So the shadow's +168.5 / +90.9 / +30.7 SOL (25 / 50 / 90 ms, 0.8 SOL) on Mayhem is not an estimate of what a 0.8 SOL buy would
  earn: a 0.8 SOL buy is about twice the whole real reserve. Re-priced on the real reserves (same windows, crossing and fill on the
  real price, 2-slot exit, the shadow's own-impact convention, which is itself unverified on these pools):

  | frozen th30, Mayhem | fills | 0.05 SOL: net / mSOL per fill / median / win | without top 1% and after 5,110-lamport tries | 0.2 SOL: net / median |
  |---|---|---|---|---|
  | 25 ms | 4,276 | +9.0 / +2.1 / -0.8 / 47% | +2.8 | +137.9 / +4.6 |
  | 50 ms | 4,108 | +3.0 / +0.7 / -3.2 / 41% | -2.9 | +91.5 / -6.8 |
  | 90 ms | 3,955 | -1.2 / -0.3 / -3.3 / 39% | -6.9 | +75.0 / -7.0 |

  The median fill loses; the sums are tail-driven (the agent's next random trade moves the price ~18%) and the 0.2 SOL rows put more
  than half the real reserve into the pool, where the exit formula is not trustworthy. The real price does move up after the
  would-fills at fast landing (median +6.6% at 25 ms, +3.1% at 50 ms, 0.0% at 90 ms) — that is the only part of the edge the tape supports.
- Also MEASURED: 52.1% of normal-token trade rows carry vsol = 0 in the event (not examined further; NOT DONE).

Consequence for the build: LOG mode must record the REAL reserves and do its paper P&L on them (section 6), and the size flag cannot
default to 0.8 SOL. Whether the rule is worth a live arm is not decided by the shadow's numbers.

## 1. The model

| | |
|---|---|
| what | scikit-learn 1.7.2 `HistGradientBoostingRegressor` (squared error, max_depth 5, lr 0.06, 250 iterations, min leaf 200, L2 10, seed 0), key `A2_s2` of `presend10/data/final_models.pkl`, 75,835 training rows |
| size | 250 trees, 9,446 nodes, 4,848 leaves, depth <= 5; no categorical splits; baseline -15.808286962091561 |
| inputs | 40 float32 values, NaN = missing (order = FROZEN.json `primary.features` = pickle key `G4`) |
| output | baseline + one leaf per tree = predicted **mSOL per fill at 0.8 SOL** (target `p_ms12_s2 x 1000` clipped to [-400, 300]: a buy landing 12 ms after the dump, 2-slot timer exit + 70 ms) |
| "th30" | score >= 30.0 (FROZEN.json `primary.theta`), together with: top holder >= 3% and a >= 3% dump within the last 20 slots |
| export | `data/sarm52/sarm_a2s2.bin` (265,516 bytes, little-endian, layout in `export_model.py`), sha256 `34cf8d8f86322fe9e959cfcbadae45108e1fdcdb2b20bf5dbb68ae185a531dc4`; `sarm_a2s2.meta.json` |
| regenerate | `python3 ops/strategies/sarm52/export_model.py` — refuses unless the pickle's sha256 equals FROZEN.json `data_sha256.final_models` (391211e4..9831); output is byte-identical on a re-run (MEASURED twice) |

## 2. Rust inference and parity (MEASURED)

`src/bin/snipe_engine/ps52_sarm.rs` (`Model`), embedded bytes with the sha256 pinned by a test.

- 250,000 scored candidate rows sampled from the shadow window (53,454 with at least one NaN input; 19,031 armed):
  max |Rust - sklearn| = **0.0** (bit-exact on 250,000 / 250,000); th30 and th20 decisions agree on **100%**; 3.5 microseconds per score.
- In-repo test: 20,000 of those rows (`testdata/sarm52/parity_20k.binz`), same result.

## 3. Features

`Book` (one token, fed with its trades in chain order) + `Ledger` + the `Env` trait the integrator fills. MEASURED against the Python
kernels on recorded tapes (`sarm_parity feats`, `results/rust_feats_big.txt.md`): 120 mints (60 Mayhem), 63,454 tape rows, 29,189 queries:
candidate (top holder, balance, holder count) identical on all; **all 31 tape features max difference 0.0**; the 40 float32 inputs
bit-equal except 1 value of `crefol_ev` (4.7e-10); score difference 0.0; th30 decision 29,189 / 29,189; 8,277 ledger dump events
reproduced with outcome difference 0.0. In-repo test: 7 mints, 767 queries.

What the engine keeps today: for Mayhem tokens NOTHING — `Detector::create` (src/presend_live.rs) returns early on a Mayhem create
and `Detector::trade` counts their trades as `no_hist`. So on Mayhem every tape feature comes from the new `Book`, fed from the trade
loop of `PsLive::on_exec`. The existing structures named below are the nearest ones for normal tokens and are NOT reused.
Cost: one `Book::push` per trade (a hash-map update + a ring push); `decide()` = 4.7 microseconds per candidate token-slot (MEASURED,
release build, features + priors + score).

| # | input | definition (state = every trade of slots < s0; study clock 214 ms) | engine source | cost |
|---|---|---|---|---|
| 0 | V_pre | K / vtok of the newest trade, SOL (standard-K reserve, NOT the real vsol) | missing on Mayhem: `Book.last_t` (normal tokens: `SWin.vtok`, armed windows only) | O(1) |
| 1 | age | s0 - slot of the token's first trade | `Book.first_slot` (`Detector::create_slot` is the create slot; equal when the create carries a buy) | O(1) |
| 2 | bal_pct_s | top holder's net on-curve tokens / 1e13 | missing on Mayhem: `Book.wal` (normal: `Detector` `Wal.bal`, `holders_at_least`) | O(wallets) scan per candidate slot |
| 3 | sfirst_age_s | holder's first buy slot - token first slot | `Book.wal.fbuy` (normal: `Wal.fb`) | O(1) |
| 4 | shold_s | s0 - holder's first buy slot | same | O(1) |
| 5 | is_creator | holder == creator (study: first trade's wallet when it is a buy) | create event `c.creator` (on_exec) | O(1) |
| 6 | sn_buys_s | holder's buy count | missing everywhere: `Book.wal.nbuys` (`Wal.n` counts buys + sells) | O(1) |
| 35 | sbuysol_s | holder's buy SOL | missing everywhere: `Book.wal.buysol` | O(1) |
| 7, 8, 28, 29 | n20_s, sells20_s, buysol20_s, sellsol20_s | trades / sells / buy SOL / sell SOL in slots s0-20..s0-1 | missing: `Book.ring` (`PsLive.tapes` keeps 256 trades of ARMED tokens only) | one pass over the 100-slot ring (largest seen 704 rows) |
| 9, 10 | n100_s, sells100_s | trades / sells in slots s0-100..s0-1 | `Book.ring` | same pass |
| 11 | buyers100_s | distinct buyers, 100 slots | `Book.ring` | same pass + a set |
| 12, 30 | bots100_s, nonbot_b20_s | distinct listed-bot buyers (100 slots); buys by non-listed wallets (20 slots) | list: `--presend-live-botdepth-list` (psbd.rs loads the study's botdepth_wallets.json); counts: `Book.ring` | set lookups |
| 13, 25 | fleet100_s, fl_buy2_s | distinct fleet-wallet buyers (100 slots); fleet-wallet buys in s0-2..s0-1 | missing: needs the wallet file push4-audit/fleet_wallets.csv as a set (ps45_fleet.rs recognises the fleet by tx SHAPE, not by wallet) | set lookups |
| 14, 31 | ndump_prior_s, nd12_s | sells with a single-trade drop >= 3% / >= 12% (on vtok), 100 slots | `Book.ring` (`dd` kept per row) | same pass |
| 15 | lastgap_s | (s0 x 214 - time of the newest trade) / 214; 9999 if none in 100 slots | `Book.ring`; needs the trade's position inside its slot (below) | O(1) |
| 16 | ppre_vs_hi_s | price now / highest price of the 100 slots (prices as 1/vtok^2) | `Book.ring` | same pass |
| 17 | dsell20_s | distinct sellers, 20 slots | `Book.ring` | same pass + a set |
| 18 | hour | PKT hour of the slot's block time | wall clock at slot start | O(1) |
| 26, 27 | n5_s, buysol5_s | trades / buy SOL in slots s0-5..s0-1 | `Book.ring` | same pass |
| 32, 33, 34 | fol3_prior, dump_gap_s, fol3_ratio_prior | newest >= 3% dump of the 100 slots: buy SOL in the 3 slots after it; its age in slots; that SOL / the dump's SOL | `Book.ring`; in-slot position needed | short forward scan |
| 23, 24 | fl_fail2, fl_fail8 | FAILED txs signed by a fleet wallet naming this mint, slots s0-2..s0-1 / s0-8..s0-1 | missing: `on_arrival` sees failed txs (`a.executed == Some(false)`); needs the wallet set + the mint among the tx's static keys (mints behind lookup tables are missed). MEASURED: non-zero on 0.0% of 2,814,775 candidate rows in this window, zeroing them changes 0 decisions | counter per mint |
| 19, 20, 38 | sel_ev, sel_n, selfol_ev | ledger: the scored holder as a past dump SELLER on any token: mean outcome, log1p(count), mean follow-up SOL, events up to slot s0-10 | missing: `Ledger` + events from `Book::push` on EVERY pump token + a seed file (the dumper ledger psdl.rs keeps >= 3% BUYS and their fast dumps, another quantity) | hash lookup + binary search |
| 21, 22 | tok_ev, tok_n | same, this token's past dump events | missing: `Ledger` | same |
| 36, 37, 39 | cre_ev, cre_n, crefol_ev | same, this token's creator on any token | missing: `Ledger` | same |

Summary: 40 inputs. From state the engine already keeps for a Mayhem token: **2** (hour, is_creator). Computable from the trade
stream the engine already receives, with the new `Book` and no new feed: **26**. Missing and needing something new: **12** —
the 8 ledger priors (a persistent, seeded ledger of dump events over all pump tokens), fleet100_s / fl_buy2_s (fleet wallet file),
fl_fail2 / fl_fail8 (failed-tx counter; currently dead inputs).

What the decision actually needs (MEASURED on the 250,000 rows, 19,031 armed; `results/ledger_sens.txt.md`):

| degraded input | armed rows left | of them also armed exactly |
|---|---|---|
| no seller ledger | 2,994 | 2,357 |
| no token ledger | 13,330 | 13,203 |
| no creator ledger | 16,499 | 14,614 |
| no ledger at all | 311 | 243 |
| no bot / fleet lists | 11,150 | 11,089 |
| every trade at mid-slot (no in-slot position), all 2,814,775 rows | 212,378 of 215,225 | decision agreement 99.56% (Mayhem rows 99.61%) |

On Mayhem tokens an empty ledger leaves 114 of 109,710 armed token-slots. **The rule is the ledger**: without a seeded, continuously
fed seller ledger the engine arms almost nothing. Note the ledger's outcome `y` is itself a paper trade on the token-reserve price
model of section 0.

Not reproducible in the engine (INFERRED, small): the study removes our own trades from the tape and adds our holdings back to vtok;
`arm_slots` needs a mint to have >= 3 rows in the whole tape (future rows included); slot-start state in the study is complete, in
the engine a trade of slot s0-1 can arrive after the slot-start score (log it: section 6).

## 4. Mayhem gate (no RPC on the hot path)

- Already there: `ExecInfo.mayhem` (src/feeds/mod.rs; set in src/feeds/grpc.rs from the create tx's log line
  "Instruction: InitializeMayhemState" via `dip::logs_have_mayhem`) reaches `PsLive::on_exec` with the creates
  (`self.det.create(c.mint, a.slot, c.creator, c.user, x.mayhem)`). The create_v2 instruction data also carries `is_mayhem_mode`
  (`snipe::Launch.is_mayhem`, readable pre-execution from shreds). So a token created while the engine runs is flagged at its create
  for free.
- To add: (1) a `FxHashSet<Pk>` of Mayhem mints kept by the new module (the detector drops the flag: it only declines to follow);
  (2) tokens created BEFORE the engine started (they trade for 24 h): a start-up preload file (mint list from the collector's
  launches.jsonl `mayhem` field, the same field `dip_imit::LaunchInfo` reads) plus a background task that reads bonding-curve byte 81
  for unknown mints with trades (off the hot path, result cached; unknown = not armed).
- psdl.rs already uses a tape heuristic "vtok > 1.0731e15 = a mayhem curve"; it is one-sided, not a gate.

## 5. Mayhem-only check of the rule (shadow price model; PAPER, 0.8 SOL, 25.4 h, 5 tries per armed slot)

`mayhem_cmp.py`, full table (more rules, normal tokens, hour-by-hour) in `results/mayhem_cmp.md`. My replay of the shadow reproduces
it (frozen th30, all tokens: 26,735 windows; Mayhem +168.5 SOL at 25 ms on 3,738 fills).

| rule (Mayhem only) | landing | windows | armed slots | fills | net SOL | mSOL/fill | win | net w/o top 5 | tries/fill | net after 5,110-lamport tries | after 10,500 |
|---|---|---|---|---|---|---|---|---|---|---|---|
| frozen th30 | 25 ms | 8,751 | 59,158 | 3,738 | +168.5 | +45.1 | 60% | +167.0 | 79 | +167.0 | +165.4 |
| | 50 ms | | | 3,354 | +90.9 | +27.1 | 52% | +89.4 | 88 | +89.4 | +87.8 |
| | 90 ms | | | 3,064 | +30.7 | +10.0 | 46% | +29.2 | 97 | +29.2 | +27.6 |
| th20 | 25 ms | 10,456 | 80,573 | 4,534 | +193.7 | +42.7 | 59% | +192.2 | 89 | +191.6 | +189.4 |
| | 50 ms | | | 4,058 | +101.8 | +25.1 | 51% | +100.3 | 99 | +99.7 | +97.5 |
| | 90 ms | | | 3,671 | +31.1 | +8.5 | 44% | +29.6 | 110 | +29.0 | +26.8 |
| always arm the top holder (>= 3%, dump <= 20 slots, no model) | 25 ms | 34,564 | 740,083 | 11,964 | +290.0 | +24.2 | 45% | +288.5 | 309 | +271.1 | +251.1 |
| | 50 ms | | | 10,762 | +122.2 | +11.4 | 38% | +120.7 | 344 | +103.2 | +83.3 |
| | 90 ms | | | 9,830 | -1.5 | -0.2 | 31% | -3.0 | 376 | -20.4 | -40.3 |
| no model: holder >= 12% and dump <= 5 slots ago | 25 ms | 28,634 | 172,706 | 9,486 | +316.7 | +33.4 | 53% | +315.2 | 91 | +312.3 | +307.7 |
| | 50 ms | | | 8,500 | +158.3 | +18.6 | 46% | +156.8 | 102 | +153.9 | +149.2 |
| | 90 ms | | | 7,727 | +41.9 | +5.4 | 41% | +40.4 | 112 | +37.5 | +32.9 |

Verdict in the shadow's own terms: the model is a good SELECTOR (best per fill at every delay, +10.0 mSOL/fill at 90 ms where
"always" is -0.2; positive hours 23/26 at 90 ms vs 9/26), but it does not earn its complexity on Mayhem: a two-number rule (holder
>= 12%, dump within 5 slots) makes more SOL at every delay with the same tries per fill and needs no ledger, no lists, no seed file.
On normal tokens every rule loses or is flat (th30 +2.4 / -7.2 / -13.5), as the shadow found.
On the REAL reserves (section 0, `results/mayhem_reprice.md` part C, 0.05 SOL) the order per fill is kept (th30 +2.1 mSOL/fill at
25 ms, th0 +1.5, holder12+gap5 +0.9, always -0.7) but every rule's median fill loses and nothing survives 90 ms.

Who dumps on the Mayhem would-fills (th30, 25 ms, 3,738 fills, 220 distinct sellers): the agent wallet BwWK17cb is the crossing
seller on **2,808 fills (75.1%, 1,130 mints, +122.2 of +168.5 SOL)**; 7 wallets that cross on >= 20 mints make 84.0% of fills; all
other wallets 598 fills (+74.5 mSOL/fill, win 66%, vs +39.5 on the agent-like ones). The crossing seller is the SCORED top holder on
only 9.7% of fills (362), so "arm on the agent's holdings" is not what the rule does: the agent's balance on the curve tape is
negative (median -4.9%: its tokens were minted, not bought) and it is never the top holder; the scored holders are 453 ordinary
wallets with a median 30% position. Later buyers exist but are tiny: buy SOL in the 3 slots after the crossing sell median 0.019,
mean 0.04, some buy on 87% of fills, >= 0.5 SOL on 0%, median 1 buyer.

## 6. Integration design (not implemented)

New files only, one `mod` line and one flag-name constant in pslive.rs (the start-up flag check reads known flags from pslive.rs's
source, as `D51FLAGS` does): `#[path = "ps52_sarm.rs"] pub mod ps52_sarm;` + `#[path = "ps52_wire.rs"] mod ps52_wire;` and
`pub const D52FLAGS: [&str; 9]`. All state in one `Option<Sarm52>` field of `PsLive` (None unless `--presend-live-sarm on`: nothing
of it exists otherwise, the house rule).

Arm kind `"sarm"` (records' `kind`, next to `"rearm"`). Control key `sarm` = off | log | live, default **log**, in psctl47.rs `KEYS`
/ `Vals` (absent key = the start flag's value; bad value keeps the old one). `live` is refused unless the Mayhem send path exists
(below) and the start flags allow it.

| flag | default | meaning |
|---|---|---|
| `--presend-live-sarm on\|off` | off | build the books, ledgers, scoring; with the key at `log` nothing is sent |
| `--presend-live-sarm-size-sol` | 0.05 | window size; refused above 0.2 (real reserves: section 0) |
| `--presend-live-sarm-mayhem-only on\|off` | on | score only tokens in the Mayhem set (books and ledger events still cover every token) |
| `--presend-live-sarm-thr` | 30 | theta (mSOL) |
| `--presend-live-sarm-k` | 5 | tries per armed slot (`pl::Pace`) |
| `--presend-live-sarm-ledger PATH` | none | ledger state: preloaded at start, saved every ~10 min and at the end (atomic), as the dumper ledger's state; missing file = empty ledger + a loud warning (the rule arms ~nothing) |
| `--presend-live-sarm-fleet PATH` | none | fleet wallet file (fleet100_s, fl_buy2_s, fl_fail*); missing = zeros |
| `--presend-live-sarm-mayhem-list PATH` | none | Mayhem mints created before the start |
| `--presend-live-sarm-real on\|off` | on | arm only when the REAL price limit can be computed (vsol > 0) and log the real reserves |

Hooks (file: function):

1. `pslive.rs: PsLive::on_exec`, creates loop (next to `self.det.create(...)`): `sarm.create(c.mint, a.slot, c.creator, x.mayhem)`.
2. `pslive.rs: PsLive::on_exec`, per-trade loop, right before `self.det.trade(&t, &mut evs)`: `sarm.trade(&t)` -> `Book::push` for
   the mint (every pump token: the seller / creator ledgers need all dump events), finished `DumpEvent`s into the three ledgers,
   `Win52::trade` for an armed Mayhem token (a would-fill crossing -> the LOG record / in live nothing: the pre-sent tries do the
   buying).
3. Slot start: `pslive.rs: PsLive::on_exec` top, where `rearm_slot(a.slot, ...)` is called for dip26, and `PsLive::tick` (the feed
   can be silent at a slot change): `sarm.slot(slot_now)` once per new slot: `drain_events`, then for every token in the HOT set
   (last >= 3% dump within 20 slots; maintained by `trade`) and in the Mayhem set: `ps52_sarm::decide` -> `Win52::slot_start` ->
   arm / stay / end.
4. Arm (live only): the same path as `trigger_kind` (pslive.rs) with kind "sarm": `launch_of(&mint)`, a `SWin` with
   `en_slot = slot` (one slot; re-issued each armed slot), `vsol` / `vtok` = the latest REAL reserves, `spend` = the sarm size.
   Disarm: `PsLive::disarm(id, "sarm_end" | "sarm_cross" | "sarm_cool")` from the slot hook; `tick`'s `slot_now > w.en_slot`
   expiry is the backstop.
5. `PsLive::tick`: ledger save / prune; `PsLive::finish`: save + the run summary.
6. `pslive.rs: PsLive::on_arrival`: failed txs of fleet wallets -> per-mint fail counters (optional; dead input today).

CPU per slot (MEASURED load of the shadow window + MEASURED 4.7 microseconds per decide): candidates per slot all tokens mean 6.65,
p99 14, max 24; Mayhem only mean 2.17, p99 6, max 12 -> **~10 microseconds mean, ~30 p99, ~60 worst per slot** for Mayhem-only scoring
(all tokens: 31 / 66 / 113). Per trade: one `Book::push` (sub-microsecond; ~12 trades per slot in this tape). Memory: one `Book`
per token with trades in the last 24 h (the window had 49,940 mints; largest ring 704 rows, most wallets on one token 1,018); retire
a book idle for 6 h as the detector does. The engine's detector reserves 8,192 tokens; the Mayhem set was 7,303 mints in 25 h.

What LOG mode must record (so that after a day we know windows, would-fills, paper P&L by delay, tries):

- `presend_live_sarm {stage: "arm"}`: mint, slot, t, score, top holder, holder %, holders >= 3%, dump_gap, the 40 inputs,
  ledger sizes, REAL vsol / vtok at the slot start, limit (real min-out at 0.88 x real price for the size), late rows
  (trades of slots < s0 that arrived after the score), launch refusal reason if any.
- `{stage: "slot"}` per further armed slot: score, tries that WOULD be sent (k, minus what `send_gate` / caps / one-position
  would refuse: run the real gate functions, count the refusals by reason).
- `{stage: "cross"}`: the crossing sell (sig, slot, idx, seller, is-agent, SOL), real reserves before / after, armed slots, and
  the tape for the next 3 slots (every trade with real vsol / vtok and t_rx).
- `{stage: "paper"}` 4 slots later: for landing delays 12 / 25 / 50 / 90 ms after the crossing sell's t_rx AND by tx index
  (next trade, +3): fill yes/no on the real min-out, paper net at the size on REAL reserves and on the study's token-only model
  (both, to see the gap of section 0), exit at 2 slots and at `exit_ms`.
- `{stage: "end"}`: window ended without a crossing (armed slots, would-be tries).
- status line + run_end: windows, armed slots, crossings, would-fills and net per delay, would-be tries and their fee at
  `cfg.fail_fee()`, ledger keys / events, books, hot set size, decide microseconds p50 / p99, agreement counters
  (score vs a mid-slot-clock score).

Forced changes to existing send paths:

- **LOG mode: none.**
- **LIVE mode: yes, and it is not small.** `psrearm::launch_refusal` refuses `is_mayhem` launches ("mayhem"), and
  `snipe::Launch`'s own comment says a Mayhem launch needs accounts the buy does not pass; `pl::attempt_ixs` ->
  `snipe_build::buy_ix` and the pre-send sell must be made Mayhem-capable and verified on chain first (owner approval needed:
  send-path change). `pl::limit_min_out` already prices on the real vsol / vtok, but `UNTRADE_V` and the sizes assume normal pools.

## 7. Effort and risks

- Wire LOG mode: about 1.5 days (ps52_wire.rs with the hooks above, flags + key, ledger state file + a Python seed exporter from
  the shadow's event list, Mayhem preload, records, tests on a recorded tape) + half a day to compare one LOG day against the
  shadow on the same slots.
- LIVE: after the Mayhem buy / sell path is built and proven (separate task), and only if LOG's real-reserve paper is positive.

Open risks, most important first:
1. Section 0: the Mayhem edge is unproven; the price model the rule, its ledger and its paper results use does not hold on Mayhem.
2. The rule depends on the seller ledger (2,994 of 19,031 armed rows without it): cold start, a stale seed or a restart gap
   silently turns the arm off. The ledger's outcomes inherit risk 1.
3. A simpler rule beats it on Mayhem in the shadow's own terms; the model may not be the thing to port.
4. Capacity: real reserves 0.1..2 SOL at the arm; rivals already work these tokens at 0.005..0.07 SOL (memory mayhem-1118).
5. Engine-side inputs differ slightly from the study's (in-slot clock 99.6% agreement; late trades at slot start not measured;
   our own trades stay in the tape).
6. The agent's rules are pump's and can change without notice; only 25 h of data, one day.

## 8. Files and how to re-run

    ops/strategies/sarm52/export_model.py      model export + sha check
    ops/strategies/sarm52/sarm_re.py           read-only replay of the shadow window (parity rows, policy windows, tape fixtures)
    ops/strategies/sarm52/fetch_flags.py       Mayhem flags of the replayed mints (venv python with solders)
    ops/strategies/sarm52/make_testdata.py     packs the Rust test data
    ops/strategies/sarm52/mayhem_cmp.py        section 5        ops/strategies/sarm52/mayhem_reprice.py   section 0
    ops/strategies/sarm52/ledger_sens.py       section 3 table  ops/strategies/sarm52/load_stats.py       section 6 load
    src/bin/snipe_engine/ps52_sarm.rs          the scorer (Model, Book, Ledger, Env, decide, Win52)
    src/bin/snipe_engine/dip52_sarm_tests.rs   7 tests
    src/bin/sarm_parity.rs                     standalone binary: info | parity <rows> | feats <fixture>
    nice -n 10 cargo test --release --bin sarm_parity -j 3
Scratch outputs: ~/sniper-studies/sniper-sarm-shadow/engine_port/out/.
