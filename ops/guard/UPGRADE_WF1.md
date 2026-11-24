# snipe-guard v0.2 → v0.3: the WF1 instruction (upgrade of the EXISTING program)

PRIVATE. Nothing here was run against a cluster except reads and simulations (public RPC, no key). The coordinator runs the
commands; `$AUTH` = the path of the upgrade-authority keypair, `$RPC` = a mainnet RPC URL (never paste either into chat or logs).
Run from `/home/it/sniper-dip62`. `G=target/release/sg_ops` (build: `cargo build --release --bin sg_ops`).

## What changes

| | on chain today (v0.2) | after the upgrade (v0.3) |
|---|---|---|
| Program | `CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ` | the same id |
| File | `ops/guard/rollback/onchain_20261124.so` = `program/snipe-guard/release/snipe_guard.so` | `program/snipe-guard/release/snipe_guard_v03.so` |
| sha256 | `eb08c504a51b865f8590fa4aaf097ce8be01d496105f0f3b74134866913e4266` | `6837a5fbaf960e01a42d1fd7c8fbef51589520e9bec3eee4329e77c26c40ac57` |
| Size | 15,776 bytes (= the programdata's whole room) | **17,520 bytes: 1,744 more than fit** |
| Instructions | ASSERT 0x54, allowlist 0x6a / 0x37 / 0x60 / 0x3a | the same + **WF1 0x57** |

**Source proof [M 11-24].** The committed source of dip61 / dip62 (`program/snipe-guard`, unchanged since commit `220cdd76`)
rebuilt with the pinned toolchain gives `eb08c504…`; `solana program dump` of the program over public RPC gives the same 15,776
bytes (`ops/guard/rollback/onchain_20261124.so`, sha in the `.sha256` beside it); `sg_ops verify` on mainnet: PASS, authority
`7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T`. v0.3 is that source + the WF1 instruction.

**It does not fit: the programdata must be extended first.** Room 15,776, needed 17,520. The loader takes extensions of at least
10,240 bytes on current validators (agave 4.3 `MINIMUM_EXTEND_PROGRAM_BYTES`), so:

| cost | SOL |
|---|---|
| extend by 10,240 bytes: rent added to the programdata, stays locked (5,080 lamports per byte, read from chain) | **0.0520** |
| (if the cluster still accepts a small extend: 1,744 bytes) | (0.0089) |
| deploy buffer (17,520 + 165 bytes), **comes back** when the deploy finishes | 0.0898 temporary |
| fees (extend + ~20 write transactions + deploy) | < 0.001 |
| **`$AUTH` (or the fee payer) needs** | **≥ 0.16 SOL** |

## The WF1 instruction as it is on this program

- Data: `[0x57, last valid slot u64, T u64, B u64, n u8 (1..40), flags u8 (0..3)]` (27 bytes). Accounts, all read-only: n watched
  token accounts, our own token account (flags bit 0), the bonding curve (bit 1). Checks and their order: SPEC 9.2, as tested in
  the standalone wf1-guard.
- **No AUTH**: no signer, no compiled wallet, no allowlist (the AMS trading wallet is not on the list and does not need to be).
  No state, no CPI, no account written.
- **Served only with more than 20 accounts.** v0.2 answered `accounts / too_many` to everything there; v0.3 runs the WF1 walk
  there, which serves op 0x57 and gives every other op the old answer. With 20 accounts or fewer, 0x57 is an unknown op
  (`data / op`) as before. A caller with fewer than 21 accounts repeats its last account up to 21 (the engine does: one byte each).
- **Error codes on chain** (this program's opaque codes, kind 9 = wf1; `sg_ops codes`, `sg_ops decode 0x…`):

| SPEC error | meaning | code |
|---|---|---|
| 1 | no watched wallet holds T (the normal failed try) | `0x59c1c183` |
| 2 | after the last valid slot | `0x9aa0b053` |
| 3 | we already hold | `0xdb7f9f23` |
| 4 | bad data (short, n, flags) | `0x15671773` |
| 5 | fewer accounts than n + extras | `0x56460643` |
| 6 | curve under B | `0x9724f513` |

  The old codes are untouched: none of the six equals any code of kinds 1–8 (host test over all 32,768).
- The old instructions: the v0.2 entrypoint is kept as its own function behind one "more than 20 accounts?" compare.
  **Every old path costs exactly 4 CU more** (measured, all ten rows of the CU table: 330 → 334 … 2,613 → 2,617). Behaviour, codes,
  echo and the allowlist are byte-for-byte the same in the tests (the 10 host + 6 SVM tests of v0.2 pass unchanged on the v0.3 file).

## Measured (LiteSVM 0.17 on `snipe_guard_v03.so`; `bash program/snipe-guard/test_local.sh` with `SNIPE_GUARD_SO=…/release/snipe_guard_v03.so`)

| path | v0.2 on chain | v0.3 | standalone wf1-guard |
|---|---|---|---|
| deadline only (pass) | 330 | 334 | – |
| deadline + 6 floors (pass) | 1,445 | 1,449 | – |
| deadline + curve + 12 floors (pass) | 2,613 | 2,617 | – |
| deadline late (fail) / AUTH fail | 333 / 140 | 337 / 144 | – |
| WF1 fail, 40 watched, none exists | – | **925** | 891 |
| WF1 fail, 40 existing accounts under T | – | 1,025 | 991 |
| WF1 pass, 40 watched (guard part of a fill) | – | **1,107** | 1,092 |
| WF1 pass, legacy try (9 watched, padded to 21) | – | 685 | 470 |

v1 try 2,201 bytes / 60 keys (unchanged); legacy try 9 watched accounts in 1,215 of 1,232 bytes.

## Upgrade checklist

```bash
P=CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ
NEW=program/snipe-guard/release/snipe_guard_v03.so
OLD=ops/guard/rollback/onchain_20261124.so
G=target/release/sg_ops

# ---- 1. PRE-CHECKS (nothing is sent) ----
sha256sum $NEW                                   # 6837a5fbaf960e01…6c40ac57
sha256sum -c ops/guard/rollback/onchain_20261124.so.sha256      # the rollback file is intact (eb08c504…)
solana program show $P -u $RPC                   # Authority 7RbmHNNH…Ln9T, Data Length 15776, ProgramData ABmSK92c…78D9
solana-keygen pubkey $AUTH                       # must print 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T
solana balance -k $AUTH -u $RPC                  # >= 0.16 SOL
$G verify --cluster $RPC --program-id $P --so $OLD --expect-authority 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T   # VERIFY PASS: chain == rollback file
$G smoke  --cluster $RPC --program-id $P         # SMOKE PASS (v0.2 answers, before)
# a fresh dump right before the upgrade (must equal the rollback file):
solana program dump $P ops/guard/rollback/onchain_pre_upgrade.so -u $RPC && cmp ops/guard/rollback/onchain_pre_upgrade.so $OLD && echo SAME

# ---- 2. EXTEND the programdata (once; the rent stays locked) ----
solana program extend $P 10240 -k $AUTH -u $RPC
solana program show $P -u $RPC                   # Data Length 26016

# ---- 3. UPGRADE ----
solana program deploy $NEW --program-id $P --upgrade-authority $AUTH -k $AUTH -u $RPC \
  --with-compute-unit-price 10000 --max-sign-attempts 20
# stopped half way? `solana program show --buffers -k $AUTH -u $RPC`, then resume with `--buffer <BUFFER_KEYPAIR>` or
# `solana program close <BUFFER> -k $AUTH -u $RPC` (the buffer's SOL comes back) and run step 3 again. The program keeps v0.2
# until the final transaction of the deploy.

# ---- 4. POST-CHECKS ----
solana program dump $P ops/guard/rollback/onchain_post_upgrade.so -u $RPC
head -c 17520 ops/guard/rollback/onchain_post_upgrade.so | sha256sum        # 6837a5fbaf960e01…6c40ac57
tail -c +17521 ops/guard/rollback/onchain_post_upgrade.so | tr -d '\0' | wc -c   # 0
$G verify --cluster $RPC --program-id $P --so $NEW --expect-authority 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T   # VERIFY PASS
$G smoke  --cluster $RPC --program-id $P         # SMOKE PASS: the OLD instructions answer as before (pass, deadline, floors, AUTH x2)
$G smoke  --cluster $RPC --program-id $P --curve-mint <a live pump mint>    # optional: the curve band
$G allow-list --cluster $RPC --program-id $P     # the allowlist PDA GCvd3m9s… reads as before
$G smoke-wf1 --cluster $RPC --program-id $P      # SMOKE-WF1 PASS: 3 simulations, the first two abort with 0x59c1c183 (guard error 1)
# then: cp $NEW program/snipe-guard/release/snipe_guard.so and commit (the default --so of sg_ops verify follows the chain again)
```

Before the upgrade `smoke-wf1` prints `accounts / too_many: THE PROGRAM ON CHAIN IS v0.2 … NOT UPGRADED` and fails [M 11-24]:
that is the "not done yet" answer, not an error of the tool.

**r107 is live with `--presend-live-guard` on this program.** The upgrade swaps the code in one transaction; a try that lands in
the slot of the upgrade fails once ("program was deployed in this slot" delay: the new code is usable from the next slot). The old
instructions behave the same before and after (+4 CU; the tries' CU limit has > 15,000 CU of room). If that one-slot gap matters,
do it inside the run's pause window.

## Rollback

The previous bytes are `ops/guard/rollback/onchain_20261124.so` (sha `eb08c504…`, = `program/snipe-guard/release/snipe_guard.so`).
```bash
solana program deploy ops/guard/rollback/onchain_20261124.so --program-id $P --upgrade-authority $AUTH -k $AUTH -u $RPC \
  --with-compute-unit-price 10000 --max-sign-attempts 20
$G verify --cluster $RPC --program-id $P --so ops/guard/rollback/onchain_20261124.so     # VERIFY PASS
$G smoke  --cluster $RPC --program-id $P                                                 # SMOKE PASS
```
Needs the same buffer SOL for a moment (0.082). The extension stays (the extra rent is not returned by a rollback). dip62 must not
have WF1 live while v0.2 is on chain: its WF1 tries would all fail with `accounts / too_many` (class `g_other`, fees only).

## After the upgrade: the engine

`--presend-live-wf1-guard-program CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ` (dip62 builds op 0x57 and pads to 21 accounts;
`WF1_LIVE_PLAN.md`). No separate guard program is deployed; `~/sniper-wf1guard` stays as the tested reference of the checks.
