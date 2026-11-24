# WF1 log build (dip56): open questions and the reading taken

Spec: `~/sniper-studies/sniper-presend-rivals/wf1/SPEC.md` (final 11-20), reference `wf1lib.py`, 20 golden vectors.
Each point: what is unclear or differs from the engine's reality, the SAFE reading the build took, and what changes if the
answer is the other one. Nothing here affects the equality with the reference on triggers and paper results (the golden
vectors and the synthetic stream agree on every candidate, trigger and paper value).

1. **Flag names.** SPEC 2 says `--wf1-preload FILE`; the build brief says `--presend-live-wf1 on|off` and
   `--presend-live-wf1-preload PATH`. Taken: the brief's (every pre-send flag carries the `--presend-live-` prefix).
2. **"new M <= 30" of the acceptance line (SPEC 2.2).** The preload file does not carry the number of new wallets (the builder
   only prints it). Taken: the engine's line gives wallets on / dropped / last slot / history / scored buys and judges
   N >= 60, H >= 120 h, last slot <= 30 min; "new" is left to the builder's own line. To check it in the engine the builder
   would have to write `new` into the file.
3. **Which checks stop WF1, which only mark the run.** SPEC 2: "refuse to arm when `on` is empty or `built_unix` is older than
   30 hours"; 2.2: "accept when N >= 60, H >= 120, M <= 30, last slot within 30 minutes". Taken: the first two (and an
   unreadable / foreign file) stop WF1 for the run (nothing fed, no record, the other kinds untouched). The acceptance
   conditions do NOT stop it: the line says `LOADED, NOT ACCEPTED (why)` and the start record carries `ok: false`, so such
   a run's log is not counted for the gates. The launcher refuses a preload older than 25 minutes before that.
4. **The cap of 5 armed tokens and the paper.** The reference and the golden vectors have no cap. Taken: rule A1 is evaluated
   as the reference does; when more than 5 tokens hold A1 in a slot the 5 with the most SOL bought in 100 slots stay (ties:
   the mint's bytes) and the others are `capped` for that slot. A trigger on a capped token is recorded with `armed: 1,
   capped: 1` and its paper rows, and is NOT counted in the armed triggers, fills or sums. Armed token-slots and would-send
   tries count the kept ones only (at most 15 tries a slot).
5. **`open_pos`.** "A WF1 paper position was open on the token" needs one position per token, but the paper has five rows and
   two sizes. Taken: a position is the paper fill at **+15** (the gate row and the list's score row) of the last COUNTED
   trigger on the token; it is open from that trigger's slot through that slot + 2. A later trigger in that span gets
   `open_pos: 1`, keeps its rows, and is not counted as a fill at any row. If positions should be per row, the counters
   would have to be kept per row.
6. **"A wallet triggers once per token" (SPEC 7) vs the first-crossing rule (SPEC 4, the reference).** In the reference a
   wallet that sold down and buys through T again is a trigger again. Taken: the reference (every crossing is a trigger and
   a record); the record carries `wallet_n` (1 = the wallet's first trigger on the token), so "once per token" can be read
   off the log by keeping `wallet_n == 1`.
7. **`pos_active15`: which buys make a wallet "active".** SPEC 8.1: "a buy >= 0.9 SOL on any young token in the last 4,200
   slots". The study (`w2_armrule.positions`) uses its event table, i.e. candidate buys: >= 0.9 SOL, token age 3..400, curve
   at slot start >= 33 SOL, in slots strictly before the trigger's slot. Taken: the study's (candidate buys of earlier slots).
   The engine starts cold: for its first 4,200 slots (~15 min) it has not seen the earlier buys, so wallets look less active
   than they are; those records carry `active_warm: 0`.
8. **Tokens followed.** As the reference: only tokens whose create the engine saw (after its start), up to age 412. Mayhem
   launches are followed too (the reference follows every launch; the spec does not exclude them). A token created before the
   engine started is never followed, so the first ~90 s of a run see fewer armed tokens.
9. **`other_kind` and "WF1 never arms a token on which T2 / RA / PD7 / MH1 hold a position" (SPEC 7).** Log mode: the record
   names the kind that had a window armed or a position on the token when the trigger was seen (`t2`, `rearm`, `predl7`,
   `mh1`, `wide`; a position wins over a window). The arm counters and the paper do NOT exclude such tokens (the reference
   does not know our positions); filter on `other_kind` when reading the log. The live build must exclude them at the arm.
10. **`ata_ok` (SPEC 9.3).** The trade event does not name the buyer's token account. Taken: `ata_ok: 1` when the buyer's
   associated Token-2022 account of the mint is among the trigger transaction's account keys (static keys + the loaded ones
   when the feed gives them), `0` when it is not among the keys seen. A `0` from a feed that does not resolve address tables
   is not proof; a `1` is. If the engine's true-balance book is on, a stricter check (the account that actually received)
   is possible in a later build.
11. **When the record is written.** An armed trigger's record needs the paper exit on the tape: it is written when the slot
   clock passes trigger slot + 3 (the "next" row exits in fill slot + 2 = trigger slot + 3). A run that ends earlier closes
   the open papers on what the tape holds.
12. **Record name.** SPEC 8.1 calls the record `wf1_trig`; in the run file it is `presend_live_wf1_trig` with `"kind": "wf1"`
   (every pre-send record is `presend_live_*`); the hourly counters are `presend_live_wf1_hour`, the start
   `presend_live_wf1_start`, the totals `run_end.presend_live.wf1`.

## WF1 live (dip62, 11-24; owner OK 11-24 "lets do WF1 live" + "Yes, own program")

Built in dip62, all OFF by default: `src/bin/snipe_engine/ps62_wf1.rs` (its header lists the flags, hot keys, records), the pure parts
`src/wf1_live.rs`, the v1 message `src/build.rs`, the guard program `~/sniper-wf1guard`, the owner's steps `WF1_LIVE_PLAN.md`.
(The header of `ps56_wf1.rs` still describes the log build; where it says "no live path in this build", read: without
`--presend-live-wf1-live-allow on`.)

Readings taken in the live build (say if any should be the other way):

13. **Other kinds' tokens (point 9).** A token with a window, a position, an open account or a try in flight of T2 / re-arm / PD7 /
   MH1 / BT is NOT armed by WF1 (`blocked_armed`, `blocked_position`, `blocked_ata_open`, `blocked_inflight`); a T2 / re-arm / PD7 arm
   takes an armed WF1 window over (`superseded`). SPEC 7 names positions only; the build also respects windows, as BT does. How many
   triggers this costs is unmeasured (the catch record's `window` is null for them).
14. **The exit.** The paper's: sell 2 slots after the fill slot (`Params.hold`). The engine sends the sell when its slot clock reaches
   fill slot + 2 (the paper sells after block position 99 of that slot). Hot key `wf1_exit_slots`.
15. **T and B at the try.** From the curve at the armed slot's START (the rule's reference), fixed for the slot: B = that + 1 SOL,
   T = 0.989 SOL worth at B. SPEC 4 says "the curve the builder sees"; the slot-start curve is what the paper's band uses.
16. **The split is a setting** (coordinator 11-24, sniper-wf1size/REPORT.md). The list holds up to 240 wallets with the interlock (the
   preload decides; without the interlock the log build's 80). `wf1_k` tries carry the rank blocks 1-40, 41-80, ...; wallets beyond
   k x 40 are not carried (one start line says so). The active-first try is `wf1_active_try`, default OFF. An excluded wallet (creator,
   holds >= T) is taken out of its block; the blocks do not shift. The paper's bill counts k (+ 1 with the active try) tries per armed
   token-slot at the start; a block past the end of the list sends nothing live, so with a short list the paper's bill is an upper bound.
17. **The legacy fallback** carries 9 wallets per try (measured): k rank blocks of 9.
18. **The catch rate** counts a fill for a trigger when our buy landed behind it in its slot or in the next slot. Triggers with a paper
   position already open are left out, as in the paper. Triggers seen while the mode was not live are not counted.
19. **Our own trades** (a WF1 fill, its sell) reach the token's state but no paper tape (with the interlock only).
20. **Budgets** are per engine run, not per day: `wf1_max_tries` (default 450,000 = SPEC 7's daily budget), `wf1_fee_budget`,
   `wf1_max_fills`, `wf1_loss_cap`, `wf1_minutes`.

21. **List size 120 and the daily rebuild** (owner 11-24). The builder takes `--n` (default 80: `--n 80` on r107's own history gives
   r107's list wallet for wallet; `--n 120` gives those 80 + 40). The engine re-reads the preload file when it changes: refused
   unless it passes the whole acceptance line of SPEC 2.2 AND is newer than the list in use (stricter than the start, where a list
   below the acceptance line still loads). A wallet a reload adds is no trigger and is not carried on tokens that existed at the
   reload. The 30 h rule: at the start as before (WF1 does not run on an older list); during a run LIVE arming stops on a list in
   use older than 30 h, the paper goes on (dip61 had no such stop during a run; the log mode keeps that).

Still open: v1 on each lane (the lane probe), `ata_ok` for our list, the real buy's CU in a v1 try, the try timing inside the slot.

r108 probe (11-24): all 20 v1 probe tries LANDED on chain on all four lanes (astralane, bolt, flashblock, speedlanding) [M, chain], so the lanes carry v1. The engine saw none: the probe named no account the feeds subscribe to. Fixed (probe names the pump program; live needs a probe landing SEEN by the engine in the same run; watchdogs). See `WF1_LIVE_PLAN.md` step 2.

## The token tracker (src/toktrack.rs), for the next arm kinds

One `Tracker` per rule, set by `TrackCfg { win, big_buy, max_age, recent }`: per token the creation slot and creator, the curve
after the last trade, one bucket per slot with a trade for the last `win` slots (SOL bought, SOL sold, buys, sells, the curve at
the slot's end, its high and low), the last trade's slot and the last big buy's slot at any age. Queries are "as of the start of
slot s": `age`, `curve_start`, `last_trade`, `last_big`, `bought(s, w)`, `sold(s, w)`, `n_buys`, `n_sells`, `hi_lo(s, w)` for any
window w <= `win`; `recent(s, n)` lists the tokens traded in the last n slots, so a rule with "last trade <= n slots ago" only
looks at those. A rule with other windows (BT1 / BT2) makes its own `Tracker` with its own numbers; nothing in it is WF1's.
NOT kept: a holder count (it needs a wallet set per token and a balance per wallet; WF1 keeps balances only for its listed
wallets). If a rule needs one, the cheap form is "distinct buyers in the window", one small set per token on the rule's thread.
