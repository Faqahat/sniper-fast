# MH1 (Mayhem pre-send, log-only arm kind `mh1`) — wiring notes for dip53

Branch `dip53-mh1-rule` on `dip52-predl7` (4fb55e8e). NEW files only; nothing existing is touched:

    src/mh1.rs                      the rule (pure, no I/O, no engine types; 6 tests)
    src/bin/mh1_replay.rs           offline replay / parity binary (compiles mh1.rs by path)
    testdata/mh1/tape.mh1, expect_v1.mh1, expect_alt.mh1    fixture: 14 tokens, 9,000 slots of 11-18, the Python reference's windows
    ops/strategies/mh1/mh1_ref.py   the rule a second time in Python (independent)      mh1_cmp.py   the compare
    ops/strategies/mh1/mh1_tape.py  tape flattener        mh1_fixture.py   fixture builder        mh1_preload.py   start-up book state
    ops/strategies/mh1/WIRING.md    this file

Study: ~/sniper-studies/sniper-mayhem-bots/MAYHEMBOTS.md (Rounds 2-4).

## 1. What you add (one line + a wrapper)

- `src/lib.rs`: `pub mod mh1;` (the only edit of an existing file the rule needs). `cargo test --lib mh1` then runs the same 6 tests the
  binary runs today (`cargo test --release --bin mh1_replay`).
- A wrapper next to `src/bin/snipe_engine/ps52_predl7.rs` (same shape): owns `arbx::mh1::Core` (one per parameter set: `Params::V1` = 1.3x / 23
  slots, the default; `Params::ALT` = 1.5x / 40 if you want both logged), feeds it, writes each `Rec` as one jsonl line
  (`serde_json::to_value(&rec)`; add `ev: "presend_live_mh1"`, `t`, the filter-state stamp as predl7 does). `rec.kind` is already `"mh1"`.
- Hot key `mh1`: off | log (start: log). There is no `live` in this release.

## 2. Events the core must be fed (all MEASURED needs; the order matters)

| call | when | from |
|---|---|---|
| `core.clock(slot)` | at least once per slot, BEFORE that slot's trades (every executed tx's slot is enough; `trade` calls it too). A window's armed slot starts on the reserves as they stand at this call, paper exits are priced at it | `PsLive::on_exec` top / `tick` |
| `core.trade(&Tr)` | EVERY executed pump trade of a Mayhem token, in chain order (slot, then tx index, then event order), **including the Mayhem tokens the detector drops today** (`Detector::create` returns on `mayhem`; `Detector::trade` counts them `no_hist`). Feed it from the per-trade loop of `PsLive::on_exec`, before `self.det.trade`, unconditionally of the detector | `on_exec` |
| `core.preload(mint, Book)` / `mh1::preload_json(&mut core, text)` | once at the start (section 4), and on a Mayhem create seen live: `Book { res: Res { v: 30e9, k: 1.073e15, r: 0.0 }, r_known: true, first_slot: slot, last_slot: slot, agn: 0, last_ag_slot: 0 }` | start-up; creates loop (`x.mayhem`) |
| `core.take()` | after each `trade` / `clock`: the finished windows | |
| `core.shred_check(&mint, sell, b)` | optional, log-only: an agent instruction seen before execution (section 3) | `PsLive::on_arrival` |

`Tr` fields and where they come from in `on_exec` (`a: &Arrival`, `x: &ExecInfo`, `e: &TradeEvent`):

| field | source | note |
|---|---|---|
| slot, idx | `a.slot`, `x.index as u32` | idx = the tx index in the block: the paper rows (5/10/20/40/80 positions behind the cross) are differences of it |
| mint, user, buy, sol, tok, vsol, vtok | `e.*` | reserves AFTER the trade |
| agent | `a.tx.keys.first() == AGENT_SIGNER` (or leave false: the core also tests `user == AGENT_USER`) | |
| rsol | **not in `dip::TradeEvent` today.** The pump event carries real SOL reserves at byte offset 113 (u64) right after vsol (97) / vtok (105). Either add `rsol` to `TradeEvent` (src/dip.rs `trade_event`: one more `u(113)`, `raw.len() >= 121`) and pass `Some`, or pass `None`: the book then keeps R itself (R moves by each trade's SOL), exact from a create or a preload | with `None` a token first seen mid-life and not preloaded has no real SOL: its windows still run, only `ag_b` / `x_b` / `drop_pred` stay empty |
| b | the agent tx's Mayhem instruction, when you have the tx: `mh1::parse_agent_ix(&ix.data, &accounts)` on the instruction whose program is `MAYHEM_PROGRAM`; else `None` (the core uses the b implied by the trade, MEASURED identical) | `x_b_fed` in the record says which |

Only Mayhem tokens matter. Cheapest filter: feed a trade when its mint has a book (preloaded, or created with `x.mayhem`) or its user is the
agent (first sight creates the book). Trades of non-Mayhem tokens fed by mistake cost a book each and never arm (no agent trade).

## 3. The shred hook (b before execution)

- The agent's tx: one signer `Gygj9QQby4j2jryqyqBHvLP7ctv2SaANgh4sCb69BUpA`, 3 instructions: ComputeBudget limit (400,000), ComputeBudget price
  (199,983), then the Mayhem program `MAyhSmzXzV1pTf7LsNkrNwkWKTo4ougAJ1PPg47MD4e` (no lookup tables on the 3 txs opened; no tip).
- Instruction data, 28 bytes: discriminator (Sell `33e685a4017f83ad`, Buy `66063d1201daebea`, second buy form `b817ee6167c5d33d`),
  x u64 (market cap the sender saw), u64 0, a u16 (2400), **b u16 at bytes 26..28**. Accounts: Sell: 0 signer, 3 agent user, 4 mint, 9 curve;
  Buy: 0 signer, 3 mint, 5 agent user, 9 curve (second buy form: not opened, `parse_agent_ix` gives no mint).
- Where: `PsLive::on_arrival` sees every arrival of every feed before execution (`a.executed != Some(true)`); match `a.tx.keys[0]` against
  the signer (one 32-byte compare for almost every tx), then `parse_agent_ix` on `a.tx.ixs[2]`.
- What it gives: `mh1::predict(&book.res, buy, b)` = the reserves after, the trade's SOL and tokens, the price move — MEASURED: SOL within 1
  lamport and price move exact on 149 held-out txs. `predict_drop(b)` = `(10000 - b) / 10000` is the one-line version (b <= 7000 on a Sell
  = a drop >= 30%). `core.shred_check(&mint, sell, b)` = predicted price / the armed window's limit (< 1 = this tx will cross).
- In log mode: record the shred sighting time against the executed feed's time of the same tx (the head start a live arm would have) and
  whether `shred_check` agreed with the cross. Nothing else uses it yet.

## 4. Preload

`ops/strategies/mh1/mh1_preload.py --out FILE --runs /data/tapes/collect/run_YYYYMMDD_HHMM [--last-chunks 40]` (read-only on the collector's raw
chunks; MEASURED 24 s, 31 MB, 4 workers, 40 chunks = ~3.3 h: 3,509 live Mayhem books, 0.4 MB file). Load: `mh1::preload_json(&mut core, &text)`
before the first trade. Without it the core starts blind: a token arms only after it has seen 10 agent trades and 60 slots of it itself
(~30 slots = 7 s per token at the agent's pace, so the gap is short), and real SOL is unknown for tokens first seen mid-life unless `rsol` is fed.
The file is a snapshot: trades between its newest slot and the engine's first trade are missed (R drifts by their SOL when `rsol` is not fed).
Feed `rsol` and the drift is gone at each token's next trade.

## 5. Cost (MEASURED, release build, one PKT day of the recording: 1,898,215 Mayhem trades)

| | |
|---|---|
| `core.trade` incl. the window work and the record's JSON | 847 ns per trade (906 ns on a cold 200-trade run) |
| trades to feed | ~22 per second on average (1.9M / day) |
| books | 104 bytes each; 7,745 at the peak with the 100,000-slot idle rule = 0.8 MB; 3,509 preloaded |
| open windows | tens at a time (18 at the sampled peak); `clock` walks them once per new slot |
| records | 337,718 windows a day (4 per second), ~1.4 KB each as full JSON = ~0.5 GB/day. Most are `agent_traded` / `expired` with no cross: log those as counters and write full records only for windows with a cross (22,744 a day) unless the owner wants all |

## 6. What the record means

One `Rec` per window = one arming agent trade: the arming trade (`ag_*`), the first armed slot and its reserves / limit (`arm_*`, `p_ref`, `limit`),
how it ended (`end`: cross | cross_nofill | agent_traded | expired), the crossing trade (`x_*`, b, predicted vs realised drop, reserves before /
after), who bought behind it in that slot (`buy1_idx`, `fmn_idx`, `q8_idx`, `bot_idx` + `bot`), six paper rows (`rows[j]`: our buy 5 / 10 / 20 / 40 /
80 positions behind the cross, or at the slot's end; `fill`, `exit` tp | timer, `pnl` = our tokens out of the pool at the sell, `pnl_c` = the cautious
convention), and the tries a pre-send would have paid for (`tries` at 3 and 5 per armed slot, `try_bill[fee][tries]` at 5,110 and 10,500 lamports).
A day's paper result = sum of one row's `pnl` over the windows minus one `try_bill` cell over ALL windows (crossed or not).

## 7. Parity (MEASURED)

- `mh1_replay` (Rust) vs `mh1_ref.py` (Python, written independently) on the recording of 11-18 PKT + 400 slots (24.0 h, 1,898,215 trades):
  **337,718 windows in both, 0 only in one, 0 windows with any differing field** (every field, floats to 1e-9), all six paper rows identical
  (row 5: 22,725 fills, +83.7856 SOL; row 20: 22,342 fills, +78.6737; next slot: 18,014 fills, +12.6745; cautious convention -133.1 / -131.3 / -120.8).
- The same day in the Round 4 replay (random try positions, 5 tries per slot, fee 5,110) was +41.4 SOL after try fees; here row 20 is +78.7
  before the 5-tries bill of 13.8 SOL and before asking whether a try stood behind the cross (74% at 5 tries per slot): the same order.
  The two are not the same computation (Round 4 placed tries at random positions; MH1 reports fixed position rows, as predl7 does).
- Agent crossings: drop predicted from the implied b vs realised: |difference| 0.00000 at the median and the 99th percentile of 22,376 (worst
  0.61: the 3% of agent trades that do not follow the offset rule).

## 8. What LOG mode cannot measure

1. Whether one of OUR tries would stand behind the crossing trade, and how far (the rows are assumptions; our measured first try behind a dump on
   normal tokens is 38 positions back, median). Log next to each cross the engine's own would-be send times if the pacer is run dry.
2. Send capacity: the arm wants ~1.6M (3 per slot) to 2.7M (5 per slot) tries a day; the lanes' rate caps decide how many windows can be armed.
3. Own impact on a 0.1-5 SOL pool: `pnl` and `pnl_c` bracket it (+78.7 vs -131.3 SOL on 11-18 at row 20); only real fills settle it.
4. What FMN / 8qt and the other first-behind bots do once someone is in front of them.
5. The real failed-try fee and tip needed to land in-slot on these tokens.
6. That our buy / sell instruction is accepted on a Mayhem curve at all.

## 9. LIVE would additionally need (list only; nothing built, all send-path)

- Mayhem-capable buy and sell instructions: `psrearm::launch_refusal` refuses `is_mayhem`; `snipe_build::buy_ix` / the sell do not pass what a
  Mayhem curve needs (fee recipient = one of the Mayhem program's fee accounts, by the 11-18 fee study). Read the account lists off FMN's / 8qt's
  landed txs before writing them.
- `Launch` accounts for tokens the engine never followed (bonding curve, its token account, creator vault) from the create or a background read.
- min-tokens-out at 0.7x the slot-start price on the REAL reserves (`pl::limit_min_out(vsol, vtok, ...)` already takes them), size 0.057 SOL
  capped against the pool (8qt: ~0.6x the post-sell virtual SOL, floor 0.01).
- The exit on the trade event (agent buy, price >= 1.3x entry) with no RPC in between; 23-slot timer.
- A send budget that ranks windows, cheaper fees for this arm (the bots pay 0.56-0.76 mSOL per trip, we pay ~1.27), per-lane caps.
- Stop-sending on the shred: a Buy or a Sell with b > 7000 seen for an armed token ends that slot's tries.

## 10. LIVE (dip55, branch `dip55-mh1live`): what was built, and how it differs from sections 8-9

Everything of section 9 is built in `src/bin/snipe_engine/ps55_mh1.rs` (the header of that file is the reference) + `src/mh1_ix.rs`
(the instructions). Tests: `src/bin/snipe_engine/dip55_tests.rs` (13) + `mh1_ix` (2). Tools: `ops/strategies/mh1/mh1_fetch_txs.py`
(the landed transactions of the fixture), `mh1_sim.py` + `src/bin/mh1_sim.rs` (the read-only simulation; result kept in
`testdata/mh1/mh1_sim_result.json`). `src/mh1.rs` got one read-only accessor (`Core::window_of`); the rule is untouched. Nothing of it runs without `--presend-live-mh1 on --presend-live-mh1-live-allow on`; with both the run still
STARTS AT LOG and goes live only on the hot key `"mh1": "live"` written during the run. Run sheet: `LIVE_CHECKLIST.md`.

Section 9, item by item, as the engine really works (MEASURED = on landed transactions / a read-only simulation, 11-20):

- **Instructions.** Section 9 expected a Mayhem fee account. MEASURED on 20 landed pump trades of FMN9nz2f, 8qtTJ6UP and four ordinary
  wallets on Mayhem tokens (`testdata/mh1/live_txs`, test `mh1_ix::builders_match_landed_mayhem_trades`): a Mayhem token is traded with the
  SAME `buy_exact_quote_in_v3` / `sell_v3` instructions and the same 17 accounts the engine already builds. Account 13 is one of pump's
  fee / buyback pool accounts (8 different ones seen; the engine's default A7hAgC... is one of them). The only sender-chosen account
  besides it is 9, the trader's token account: the bots pass a seed-created account of their own, the engine its associated account (as
  wallet FAuZXU does: identical to the engine's bytes in all 17 accounts). Nothing of the Mayhem program is passed.
- **Launch accounts.** No creator account is in either instruction, so the accounts come from the mint alone (`mh1_ix::launch_of`): no
  create record, no background read, no RPC anywhere between the agent trade and the send, nor before the sell.
- **The try.** `pl::limit_min_out` on the reserves after the last trade BEFORE the armed slot (kept per armed slot by the main loop, read
  by the sender), limit 0.70, size `mh1_size` capped at 0.6 x the limit pool with the 0.01 SOL floor, the slot deadline = the armed slot
  itself (plain Lighthouse; no snipe-guard floors, no curve band: a holder floor on the agent would fail exactly the buy we want). The
  ATA create is the non-idempotent one: a second fill on a held token fails at it.
  Behind an AGENT sell the pool is slightly shallower than the constant product says (the agent rule moves the offset), so the on-chain
  min-out asks a little more than the paper's "price <= limit": the try fills from ~0.69x down, not 0.70x (safe side; test
  `dip55_limit_and_size_maths`).
- **Exit.** In the main loop on the executed feed: an agent BUY in a later slot than the fill with price >= tp x (SOL in / tokens)
  starts the engine's own sell round at once ("mh1-tp": exact tokens, the accounts kept from the arm, no read first); else the slot
  timer (the engine's "time-limit") at `Params.timer` with its own wall-clock backstop (timer x 400 + 3000 ms; the run's own backstop,
  exit slots x 400 + 3000, would cut a 23-slot hold). `--presend-live-mh1-params alt` = Params::ALT (1.5x / 40) for the paper AND the
  live exits. A sell that does not land goes to the engine's UNSOLD background retry; the token account, the orphan read and the
  run's end list treat the mint as any other.
- **Stop-on-shred.** `mh1_shred`: the agent instruction is parsed on its first sighting (any feed); a Buy, or a Sell with b > 7000,
  sets the window's stop slot = that shred's slot; the sender sends nothing for a slot <= it. Its execution then ends the window.
- **Send budget.** MH1's due tries are handled last in each sender pass, need room above half of the lane's and of the global burst,
  and a token of their own tries-per-second cap. Ranking when short: the window with the fewest tries so far, then the deeper pool
  (a choice, not a measured ranking).
- **Fees.** Default = the run's pre-send recipe (CU limit, CU price, each lane's tip). Own values by flag. MEASURED on the fixture: the
  bots are REACTIVE (one try behind the sell) and pay for it: 8qt 155,000 lamports priority + 322k-928k tip per buy, FMN 191k + 263k;
  their sells 25k + 100k tip (8qt), ~70k (FMN, no tip). A blind pre-send at 3 tries per slot cannot pay that per failed try (a failed try
  costs base 5,000 + CU limit x CU price): our tries will normally stand BEHIND theirs in the block. The paper rows (5 .. 80 positions,
  end of slot) and the comparison record `presend_live_mh1_cmp` are there to settle what that is worth.

What the LIVE records answer of section 8: 1 (`presend_attempt_land.mh1`: slots / positions behind the cross, who bought in between),
3 (realized next to both paper conventions in `presend_live_mh1_cmp`), 4 (the same record over time), 5 (MH1's own failed-try fee
total), 6 (MEASURED by simulation: accepted). 2 (send capacity) is bounded by `mh1_max_windows` and `mh1_tps`.

