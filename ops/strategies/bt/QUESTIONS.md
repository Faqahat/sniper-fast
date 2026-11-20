# BT1 / BT2 build (dip57): open questions and the reading taken

Spec: `~/sniper-studies/sniper-w3qvu2/bt/SPEC.md` (11-20), reference `btref.py`, golden vectors `testdata/bt/golden` (24 tokens,
430 states, 300 score rows). Each point: what is unclear or differs from the engine's reality, the SAFE reading the build took,
and what changes if the answer is the other one. None of them touches the agreement with the reference: every golden state,
score, limit, window end, paper cell and position sequence is reproduced (`bt::tests::bt_golden_vectors`), and the engine's own
path gives the same records as the rule on all 24 tokens (`dip57_engine_path_equals_the_rule_on_golden`).

Labels: MEASURED = run and seen here; INFERRED = read from code or spec, not measured.

## Flags, keys, modes

1. **Flag names.** SPEC 2 proposes one flag `--presend-live-bt on`; the build brief says `--presend-live-bt1 on|off`,
   `--presend-live-bt2 on|off`, `--presend-live-bt-preload`, `--presend-live-bt-live-allow`. Taken: the brief's.
   `--presend-live-bt` is not a flag of this build (the start-up flag check refuses it).
2. **Budgets: per kind or one set.** SPEC 2 has one set of keys (`bt_max_fills`, `bt_fee_budget`, `bt_loss_cap`); the brief
   says "budgets per kind, each switching that kind back to LOG by itself". Taken: ONE set of limits (the keys), counted PER
   KIND. BT2 reaching 100 fills goes back to log alone; BT1 has its own 100. If one shared budget is wanted, the sum of both
   kinds would have to be compared instead (smaller total risk; today the worst case of the first step is 2 x each budget
   when both kinds are live).
3. **Which kind a live window belongs to.** SPEC 2: a state armed by both rules is one window, tagged `bt2` when BT2 armed
   it. With BT2 in log and BT1 live such a window is live because of BT1 only. Taken: the paper records keep the spec's tag;
   the LIVE records and budgets are booked to the live rule that armed it (BT2 when BT2 is live and armed it, else BT1). So
   a budget can never be drained by a kind that is not live.
4. **Extra keys.** `bt_tps` (BT's own tries per second, default 25, never above the run's cap), `bt_minutes` (0 = none),
   `bt_night` (the brief). `paper_pos_k`, `opens_pos`, `own_trades` and `noted` are extra record fields.
5. **A kind without its start flag / BT2 without a model** cannot be switched on by key (refused with a record and a line).

## Timing (SPEC 6)

6. **"Slot n-1 is complete" = the EXECUTED feed entered slot n** (an executed-feed arrival of slot >= n was processed by the
   main loop). The shred feed cannot be the signal: it carries no reserves. The token's close is judged at that moment on
   the bt thread, and NO try for slot n is signed before it (`bt_ref_wait` counts the due tries not sent). INFERRED: on a
   processed-commitment feed this is tens of ms after the slot starts on our clock, so the first of the 5 tries of a slot is
   often skipped, not sent early. MEASURED only by a run: `ref_wait_ms` on every window record, p50 / p90 in dipmon.
   If the owner prefers tries from the first ms of the slot on the reference "as far as known", the guard would have to go:
   the spec's own table says that costs 1.2% of BT2 states a wrong fill (-0.5 SOL / 24 h if all filled). Not done.
7. **A second executed source / a hole in the feed.** If a trade of slot n-1 arrives after the feed entered n, the live
   window is silenced at once on the main loop and the thread sends the new plan (same state, new reference) or a cancel
   (`late_state`). A try signed in the few ms between is on the old reference. Counted: `late.n`, `late.ms`.
8. **Order inside a slot.** The "last trade of a slot" is the one with the highest (tx index, event index), not the last one
   delivered. Balances and the holder count are updated in delivery order.
9. **Block time.** The trade feed carries none. The `hour` input uses the receive time (PKT hour); it can differ from the
   block time's hour only within about a second of an hour change.
10. **Fee rate.** The rule and the golden vectors use 0.0125 as a 64-bit number; the engine's other kinds use a 32-bit
    rounded value (0.012500000186). BT's tries use the 64-bit one (min-out exact to the vectors; the difference is 2e-10).

## Live window (SPEC 7, 8)

11. **One live window per token, moved on in place.** A token that stays armed slot after slot keeps ONE engine window
    (new reference and slots at every armed state) instead of a new window per state: one disarm record and one token
    account check per stretch instead of per slot. The window stays one slot (silent) after its last armed slot so the next
    state can move it on; then it ends "expired". The per-state truth is in `presend_live_bt_win`.
12. **Cap of 3 windows: no eviction.** "BT2-armed before BT1-only, then the higher score" orders the states judged in the
    same slot. A BT1-only window armed earlier is not thrown out for a later BT2 state. SPEC: the cap costs 0.007 .. 0.03%.
13. **Re-arm after our sell.** SPEC 8: no cooldown, the close of the sell's slot can arm again. The engine keeps our token
    account open after the sell until no try can land, reads it and closes it; while it is open the token is refused
    (`blocked_ata_open`). INFERRED: a few slots plus one RPC read and the close. The spec's table says a 10-slot gap costs
    BT2 about 9%. Only a live run shows the real gap (`live_skip` counts). Removing it needs the sell to close the account
    in its own tx: a send-path change, not done.
14. **Fee tier.** The run's fee tier (`--presend-live-fee-tier`) is a T2 / re-arm rule; BT tries pay the run's base CU price
    (the paper's 5,110 lamports a failed try at CU limit 110,000). If BT lands too far behind the dump (gate L2), the lever
    is `--presend-live-bt-cu-price-micro` (and `bt_k`).
15. **The other kinds' position pause.** With `--presend-live-one-position` semantics on, a T2 / re-arm / PD7 position
    pauses BT's tries (the sender's gate; counted `paused_presend_position`); a BT position pauses nobody.
16. **T2 on a token where BT holds.** A T2 trigger on a token with a BT POSITION (or our account still open) is refused as
    for any position of ours (`blocked_position` / `blocked_ata_open`): two fills on one account are impossible. So live BT
    can cost T2 a trigger on that token for about 2 s. The log shows how often (`other_fill`; paper: 5.8% of BT2 fills are
    on a token we really filled within 10 slots).

## Paper (SPEC 10)

17. **`paper_pos`** = the either-rule sequence, as the spec and the vectors. `paper_pos_k` adds each rule's own sequence;
    dipmon's "BT1 alone" / "BT2 alone" rows use those, "both together" uses `paper_pos`.
18. **The paper position's size** = the 0.35 or the 0.5 column, whichever is nearer to `bt_size`.
19. **Our own trades.** A live fill and its sell are real trades: they are in the token's state. They are NOT in a paper
    tape (never a dump, never a follower). The paper cells of a state we filled are still moved a little by our position
    (later reserves contain it). For the price gate dipmon shows `price_check`: our tokens against the paper's formula at
    the level we really landed on.
20. **`tries` on the window record** = `k` x armed slots (the paper's bill), not the tries really sent.
21. **A state written without the main loop's half** (`noted: false`): only when its two armed slots were already over when
    it was judged (the executed feed jumped). It is recorded as expired.
22. **Token universe at the start.** Tokens created before the engine started are never armed (the spec). For the first
    7,200 slots of a run the universe is still filling.

## Model (SPEC 11)

23. **Age.** BT2 "live" is refused with a model built more than 72 h ago, and a live BT2 goes back to LOG by itself when its
    model passes 72 h (as a budget: `model_age`). The preload file is re-read when it changes (10 s check); a file whose
    model is refused leaves the model in use untouched. The launcher refuses a BT preload built more than 25 min ago.
24. **Self-test.** Any of the 20 rows off by more than 1e-9: BT2 is off for the run (`bt2_selftest`), BT1 runs on the
    preload's four numbers (or the built-in ones when the file has none).

## Found on the way (not changed: owner's call)

25. **The T2 rival gate on PD7 / MH1 windows.** INFERRED from the code: `rg49_drain` refreshes the rival snapshot of ANY armed
    window that is not a re-arm or wide one, so a PD7 or MH1 window gets the T2 rival gate after a rival's failed tx on its
    mint (its tries can then be withheld and are counted in the T2 gate's numbers). BT windows are kept out of it in the
    sender. PD7 / MH1 are left exactly as dip56 (no change to another kind's send path without the owner).
26. **`--presend-live-ledger-control`** is refused by the engine unless one of the ledgers it switches is on (wh-loss,
    holder-loss, botdepth, dumper-ledger). r101's command has them; a BT-only test command needs one.
27. **The control file is read every 10 s.** "Write log, then live" needs the engine's line for the first before the second
    is written, or the first is never seen.
