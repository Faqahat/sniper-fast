# snipe-guard v0.4 → v0.5: 16 floors and a second threshold over the first floors (upgrade of the EXISTING program)

PRIVATE. Nothing here was run against mainnet / devnet / testnet: built and tested on this host (LiteSVM, and a local-only
`solana-test-validator` with throwaway keys). The lead runs the commands; `$AUTH` = the path of the upgrade-authority keypair, `$PAYER`
= a funded fee-payer keypair (can be `$AUTH`; never a trading keystore), `$RPC` = a mainnet RPC URL (never paste any of them into chat
or logs). Run from the worktree root (`/home/it/sniper-dip79`). `G=target/release/sg_ops` (build: `cargo build --release --bin sg_ops`).

## Why

CROWDEXIT (8 biggest holders of 0.5-3 %, abort at 3 below) is the program's ASSERT op 0x54 with one threshold over at most 12 floors.
The sell waves of the recent rugs are made of smaller wallets (study `~/sniper-studies/sniper-bigloss-1216/FINDINGS.md` 6.3 / 6.4). A wider
set needs (1) more floors than 12 and (2) BOTH rules at once: one threshold over 16 floors ("4 of 16") REPLACES today's "3 of 8" and
loses its "exactly 3 of the 8" catches (REPLAY: −0.52 SOL in-sample as a swap, +0.40 on top when both rules run).

## What changes

| | on chain today (v0.4) | after the upgrade (v0.5) |
|---|---|---|
| Program | `CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ` | the same id |
| File | `program/snipe-guard/release/snipe_guard_v04.so` | `program/snipe-guard/release/snipe_guard_v05.so` |
| sha256 | `58767be5acd845bb33f24486add9a7c8529d333ea8f095d00d96d0d7c6f34b52` | **`b49c36f8d4dd4448585b30170804423f17c8db8264e5d27c960e15fc7f3934ce`** |
| Size | 17,616 bytes | **20,904 bytes (+3,288)** |
| Room in the programdata | 26,016 bytes | 20,904 fit: **5,112 bytes spare, no extend** |
| Floors in one ASSERT | at most 12 | **at most 16** (wallet + curve + 16 floors + allowlist = 19 accounts ≤ 20: the old path) |
| Thresholds | one: more than `max_viol` of all n floors below → `floors` | the same, **+ optional group A**: more than `max_viol_a` of the FIRST `n_a` floors below → `floors_a` (checked first) |
| Compiled wallets, AUTH, allowlist, curve band, deadline, admin ops, WF1 | – | unchanged |

**The new form (backward compatible).** Instruction data, v0.4: `[0x54, flags, (deadline u64)?, (lo u64, hi u64)?, (n u8, max_viol u8,
n × floor u32)?]`. v0.5 adds ONE flag bit and ONE byte: with flag **0x08** (only together with the floors bit 0x04) one byte `ga`
follows `max_viol`: low nibble `n_a` (1..15, `n_a <= n`; 0 = no group A, then the high nibble must be 0), high nibble `max_viol_a`
(`< n_a`). "3 of today's 8 OR 4 of all 16" = `n 16, max_viol 3, ga 0x28`.
- **An instruction without bit 0x08 is parsed and checked as v0.4 did**: the same bytes, the same answers, the same codes (its
  compute units: +0..48, below). The only other thing a v0.4-format instruction can notice is that 13..16 floors are now accepted
  instead of `data / n`.
- **v0.4 refuses the new form** (`data / flags`): an engine that sends it before the upgrade fails closed (the buy does not happen).
  The engine does not rely on that: going live with a group A, or with more than 12 floors, is checked by simulation first.
- New abort kind **`floors_a`** (10): idx = the worst holder of group A, cnt = how many of group A are below; new refusal
  **`data / group`** (the group byte: `n_a > n`, `max_viol_a >= n_a`, `n_a` 0 with a threshold, or the bit without floors). Codes:
  `ops/guard/codes.md`.
- The echo's n nibble is `n & 15`: 16 floors echo 0 (n = 0 is refused, so 0 can only mean 16).

**Source change** (`program/snipe-guard/src/lib.rs`): `MAX_FLOORS` 12 → 16; `F_GROUP_A`, `K_FLOORS_A`, `D_GROUP`;
`logic::assert_checks` now only looks at the flag bit and calls `assert_checks_one` (v0.4's checks) or `assert_checks_ga` (the same
checks + the group byte; group A's count is taken after its last floor); the client's `Guard.group_a`.

**How the old form stays v0.4's.** The first v0.5 build put the group byte into v0.4's loop: it worked, but every old instruction
paid for the extra counters (8 floors 1,775 → 2,089 CU; curve + 12 floors 3,047, over `svm.rs`'s own 3,000 limit). A second one
(the grouped loop in its own function, branched from inside v0.4's) still cost +108 CU at 8 floors. The released build keeps v0.4's
function as it was (`assert_checks_one`: v0.4's lines but for `MAX_FLOORS`) and puts the two-threshold check into its OWN function
(`assert_checks_ga`, entered only when the flags carry 0x08). Measured on the 900-case differential: an old-format instruction costs
**0 to 48 CU more** than on v0.4 (the dispatch on the flag byte and the compiler's register choices; +36 at most on a passing floors
check; 8 floors +28..34, 12 floors +36..44), with the same answer and the same code on every one.
**ELF change** (`llvm-objdump` / `llvm-readelf` on the two files): `.text` grows from 17,048 to 20,336 bytes = **411 instructions
more** (2,131 → 2,542): the second check function (a copy of the deadline / curve / floors checks with the group byte) and the
dispatch; `.rodata` (48 bytes) is unchanged; the same 7 syscalls (the same hashes) as v0.4, all registered on mainnet
(`elf_syscalls_registered_on_mainnet`). No new syscall, no allocation, no CPI, no new account read.

**Reproducible.** Built by `build_sbf.sh` (`--arch v3`, `--locked`, platform-tools v1.57 / Rust 1.95.0). The pinned toolchain
folder of the older builds (`/home/it/sniper-data/plan1110/onchain/toolchain`) is gone from this host; the build used the host's
installed agave tools through `SG_TOOLCHAIN` (a folder of links: `~/.local/share/solana/install/active_release`, whose
`cargo-build-sbf` reports 4.4.0 where the pinned tarball's reported 4.5.0, and `~/.cache/solana/v1.57` = the same platform-tools) and a cargo home with the crates of the two `Cargo.lock`
files fetched from crates.io. **Check of that toolchain: the UNCHANGED v0.4 source (`git archive dip78 program/snipe-guard`) built on
it gives `58767be5…6f34b52` = the v0.4 file = the chain**, so v0.5 = v0.4 + exactly this change. v0.5 built three times (the script
+ two more target dirs): the same `b49c36f8…`. Strings scan: PASS (only `.text .shstrtab .rodata` and three 4-byte runs).

```bash
SG_TOOLCHAIN=<toolchain folder> SG_RELEASE_AS=snipe_guard_v05.so SG_TARGET=<a target dir> \
  systemd-run --user --scope -q -p MemoryMax=5G nice -n 10 bash program/snipe-guard/build_sbf.sh   # -> release/snipe_guard_v05.so + .sha256
```

## Tests

All on this host, nothing on a public cluster. Logs: `/home/it/sniper-handoff/dip79/scratch/logs/svm_v05.log`, `rehearsal_v05.out`.

**Host unit tests** (`program/snipe-guard`, `cargo test --release`): **15 passed / 0 failed** (v0.4's 13 + `v05_old_format_is_v04`:
every old-format instruction of a random sweep gives v0.4's answer; 13..16 floors accepted, 17 refused, the unknown flag 0x10
refused; + `v05_group_a_two_thresholds`: both branches, the boundary counts, n_a = 0 = no group A, the refusals of the group byte).

**LiteSVM** (`program/snipe-guard-svm`, the BUILT `snipe_guard_v05.so` executed by the SVM, `SNIPE_GUARD_SO=…/snipe_guard_v05.so`):
**23 passed / 0 failed**: `svm.rs` 6 and `wf1.rs` 8 ON THE v0.5 FILE; `v04.rs` 4 and `v04_lc.rs` 1 on their own v0.4 / v0.3 files
(they still pass with the host reference at v0.5); 4 new in `tests/v05.rs`. With the v0.5 file standing in for v0.4 in the older
tests (`SNIPE_GUARD_SO_V04=…/snipe_guard_v05.so`): the dip71 LEADCOPY guard passes and aborts as before (pass 1,408 CU, abort 1,387; on
v0.4 1,378 / 1,364), the auth and the k-of-n tests pass, and the only two failures are those tests' "CU must be EQUAL to v0.3"
assertions (deadline only: 334 → 345): **v0.5 gives v0.4's answers, not v0.4's exact compute units**.
`svm.rs::compute_units_table` asserts that the worst one-threshold shape (curve + 12 floors, compiled wallet) stays under 3,000 CU:
2,667 on v0.5 (the first, unsplit v0.5 build failed exactly this with 3,047 and was reworked).


| test | what it proves |
|---|---|
| `sixteen_floors_and_the_group_a_threshold` | 16 floors pass; 17 = `data / n`; "more than max_viol of all" aborts `floors` at exactly max_viol + 1 (and passes at max_viol); group A: exactly max_viol_a below among the first n_a passes, one more aborts `floors_a` with group A's own worst holder and count; a seller OUTSIDE group A never counts for it; both thresholds exceeded = `floors_a` (checked first); n_a = 0 = no group A (the byte must be 0x00); n_a > n, max_viol_a >= n_a, the bit without floors = `data / group`; the compiled wallet and a listed wallet |
| `v04_v05_same_answers_on_the_old_format` | 900 random old-format instructions (ASSERT shapes, damaged data, wrong accounts, WF1) on the v0.4 file and the v0.5 file: **the same answer and code on every one** except the 6 with 13..16 floors (v0.4 `data / n`, v0.5 checks them); 469 compiled-wallet ASSERTs also equal the host reference; CU v0.5 − v0.4 between 0 and 48 |
| `v05_new_format_is_the_reference` | 1,500 random new-format instructions on the v0.5 file = the host reference (the code the engine links): 275 pass, 671 `floors_a`, 248 `floors`, 207 `data / group`, 99 other refusals: all equal |
| `compute_units_table_v05` | the table below; the budget line |

**WF1 (0x57) unchanged**: the 8 `wf1.rs` tests pass on v0.5 with v0.4's numbers (fail 925 / 1,025, pass 1,107, legacy 685 CU; the legacy
try 9 watched in 1,215 bytes; the v1 fixture 2,201 bytes). `strings_scan_no_revealing_words`: PASS.

**Local validator** (`solana-test-validator` 4.3.2 on 127.0.0.1, THROWAWAY keys made by the script, the CYBER id loaded with v0.4 and
mainnet's 26,016-byte room): `bash ops/guard/rehearse_v05_localnet.sh` → **REHEARSAL PASS**, transcript
`ops/guard/rehearsal_v05_localnet.txt`. Rehearsed there, for real: the pre-checks on v0.4 (`verify` PASS, `smoke` PASS, `smoke-v05`
FAIL as it must); the allowlist init + add (a wallet that is NOT compiled in, as today's AMS wallet); **the upgrade transaction
itself** (`solana program deploy … --no-auto-extend`: no extend, Data Length stays 26,016, the buffer's rent came back: the payer paid
0.00025 SOL of fees); the post-checks (dump = `b49c36f8…` + zeros, `verify` PASS / against v0.4 FAIL, `smoke` for the compiled and the
listed wallet, `smoke-wf1`, **`smoke-v05` PASS** for both); **the rollback to v0.4** (verify PASS, smoke PASS, smoke-v05 FAIL again)
and forward again; then the buy's lookup table (BUY_ALT.md) and the guard in v0 transactions that name the table, SENT and executed
(12 floors, 16 floors, 16 floors + group A, the listed wallet signing, the allowlist account loaded from the table: all passed).
NOT rehearsed: mainnet's own state (the real allowlist account, the real authority), the real pump buy next to the guard.


## Compute units (LiteSVM, the guard instruction only)

`compute_units_table_v05` (pass path unless said; "listed" = a wallet that is not compiled in and passes the allowlist account, as
**today's AMS wallet does**):

| shape | v0.4, 4th compiled wallet | v0.5, 1st compiled | v0.5, 4th compiled | **v0.5, listed wallet** | v0.4, listed wallet |
|---|---|---|---|---|---|
| deadline only | 340 | 345 | 351 | 1,996 | 1,983 |
| deadline + 8 floors | 1,781 | 1,809 | 1,815 | 3,460 | 3,424 |
| deadline + 12 floors | 2,469 | 2,505 | 2,511 | **4,156** | 4,112 |
| deadline + 14 floors | – | 2,853 | 2,859 | 4,504 | – |
| deadline + 15 floors | – | 3,027 | 3,033 | 4,678 | – |
| deadline + 16 floors | – | 3,201 | 3,207 | **4,852** | – |
| deadline + 12 floors + group A (8, max_viol 2) | – | 2,749 | 2,755 | 4,400 | – |
| deadline + 14 floors + group A | – | 3,129 | 3,135 | 4,780 | – |
| deadline + 15 floors + group A | – | 3,319 | 3,325 | 4,970 | – |
| deadline + 16 floors + group A | – | 3,509 | 3,515 | **5,160** | – |
| 16 floors + group A, 3 of the first 8 below (abort `floors_a`) | – | 3,513 | 3,519 | 5,164 | – |
| 16 floors, 16 below (abort `floors`) | – | 3,243 | 3,249 | 4,894 | – |
| 12 floors, 12 below (abort `floors`) | 2,504 | 2,533 | 2,539 | 4,184 | 4,147 |

About **174 CU per floor**, the group A **+19 per floor** (+244 at 12, +308 at 16), the allowlist read **+1,645**.

**The buy's CU limit (110,000).** The docs' figure for the buy is max 102,200 CU including Lighthouse's ~400 (onchain REPORT, 425
fills; NOT re-measured here: the journal has no CU field). 102,200 − 400 + the worst guard shape:

| guard on the try (listed wallet) | guard CU | buy + guard | spare of 110,000 |
|---|---|---|---|
| today: 8 floors (v0.4) | 3,424 | 105,224 | 4,776 |
| 12 floors (v0.5) | 4,156 | 105,956 | 4,044 |
| 16 floors (v0.5) | 4,852 | 106,652 | 3,348 |
| 16 floors + group A, abort path (the worst) | 5,164 | 106,964 | **3,036** |

It fits, with about 3,000 CU to spare on the worst shape. The spare was 4,776 with today's 8 floors: **check the real CU of a few
guard tries after the upgrade** (`computeUnitsConsumed` of a landed try) before trusting 110,000 for good; raising the profile's
`cu_limit` costs priority fee in proportion.


## Transaction bytes

The guard's bytes in a transaction (UPGRADE_V04.md's formula): **48 + 37 n** for n floors (deadline only: 46), **+ 1** with a group A,
+ 33 through the allowlist account (today's AMS wallet is listed, not compiled in). What fits next to our buy (engine test
`dip79_buy_bytes_table`, exact bytes of the run's shape):

| floors carried | no lookup table | with the buy's table ("buy_alt") | table + the launch's buyback recipient in it |
|---|---|---|---|
| 8 | 1,231 | 986 | 955 |
| 12 (v0.4's limit) | 1,379 (no) | **1,134** | 1,103 |
| 14 | no | **1,208** (1,209 with a group A) | 1,177 |
| 15 | no | 1,245 (no) | **1,214** (1,215 with a group A) |
| 16 | no | 1,282 (no) | 1,251 (no) |

**16 floors never fit a v0 transaction next to our buy.** The program takes 16; the engine carries the 14 (15) biggest and says
`dropped`. v0.5 is still what makes 13-15 floors and the two thresholds possible.

## Upgrade checklist

```bash
P=CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ
NEW=program/snipe-guard/release/snipe_guard_v05.so
OLD=program/snipe-guard/release/snipe_guard_v04.so
G=target/release/sg_ops
AL=GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp          # the allowlist account (today's AMS wallet is listed in it)
W=<today's AMS trading wallet>

# ---- 1. PRE-CHECKS (nothing is sent) ----
sha256sum $NEW $OLD                              # b49c36f8…7f3934ce / 58767be5…6f34b52
stat -c %s $NEW                                  # 20,904
solana program show $P -u $RPC -k $PAYER         # Authority 7RbmHNNH…Ln9T, Data Length 26016
solana-keygen pubkey $AUTH                       # must print 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T
solana balance -k $PAYER -u $RPC                 # >= 0.16 SOL (the buffer's rent 0.11-0.15, it comes back)
solana program dump $P ops/guard/rollback/onchain_pre_v05.so -u $RPC
head -c 17616 ops/guard/rollback/onchain_pre_v05.so | sha256sum            # 58767be5…6f34b52 (= v0.4 = $OLD)
tail -c +17617 ops/guard/rollback/onchain_pre_v05.so | tr -d '\0' | wc -c  # 0
$G verify --cluster $RPC --program-id $P --so $OLD --expect-authority 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T   # VERIFY PASS
$G smoke  --cluster $RPC --program-id $P --wallet $W --allowlist $AL --payer 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T   # SMOKE PASS (v0.4)
$G smoke-v05 --cluster $RPC --program-id $P --wallet $W --allowlist $AL --payer 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T
#   BEFORE: SMOKE-V05 FAIL, "data / n" and "data / flags" = THE PROGRAM ON CHAIN IS v0.4: NOT UPGRADED (expected)

# ---- 2. UPGRADE (no extend: 20,904 <= 26,016) ----
solana program deploy $NEW --program-id $P --upgrade-authority $AUTH -k $PAYER -u $RPC \
  --with-compute-unit-price 10000 --max-sign-attempts 20 --no-auto-extend
# --no-auto-extend: the file fits the room; if the CLI ever wants to extend, stop and look (an extend adds at least 10,240 bytes).
# stopped half way? `solana program show --buffers -k $PAYER -u $RPC`, then resume with `--buffer <BUFFER_KEYPAIR>` or
# `solana program close <BUFFER> -k $PAYER -u $RPC` (the buffer's SOL comes back) and run step 2 again. The program keeps v0.4
# until the final transaction of the deploy.

# ---- 3. POST-CHECKS ----
solana program dump $P ops/guard/rollback/onchain_post_v05.so -u $RPC
head -c 20904 ops/guard/rollback/onchain_post_v05.so | sha256sum            # b49c36f8…7f3934ce
tail -c +20905 ops/guard/rollback/onchain_post_v05.so | tr -d '\0' | wc -c   # 0
$G verify --cluster $RPC --program-id $P --so $NEW --expect-authority 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T   # VERIFY PASS
$G smoke  --cluster $RPC --program-id $P --wallet $W --allowlist $AL --payer 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T   # SMOKE PASS: today's wallet as before
$G smoke  --cluster $RPC --program-id $P --payer 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T                             # the compiled wallets as before
$G smoke-wf1 --cluster $RPC --program-id $P --payer 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T                          # SMOKE-WF1 PASS
$G smoke-v05 --cluster $RPC --program-id $P --wallet $W --allowlist $AL --payer 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T
#   SMOKE-V05 PASS: 16 floors pass; 4 of 16 below -> floors; 3 of the first 8 below -> floors_a; a bad group byte -> data / group
$G allow-list --cluster $RPC --program-id $P     # the allowlist as before (admin, today's wallet)
# then: cp $NEW program/snipe-guard/release/snipe_guard.so and commit (sg_ops verify's default --so and test_svm.sh follow the chain;
#       today that file is still v0.3's)

# ---- 4. THE ENGINE (hot keys of the ledger control file; START_dip79.md) ----
#   "guard_max_floors": 16          the engine may now carry up to 16 floors (bytes still decide: 14-15 with the buy's table)
#   a two-threshold set, e.g.       "crowdexit2_base": "cx", "crowdexit2_n": 16, "crowdexit2_k": 4, "crowdexit2_k_a": 3, "crowdexit2_n_a": 8
#   "crowdexit2": "live"            the engine simulates the floors and the group form against the program first (fail closed)
```

`--payer` on the smokes: simulations only (no key, nothing signed); the payer just has to exist with lamports.

**SOL needed (estimate)**: the deploy writes a buffer of 20904 + 37 header bytes, rent-exempt = (bytes + 128) × lamports per byte:
at 6,960 lamports per byte (3,480 × 2, the default genesis; the local validator charged it): **0.1466 SOL**; at 5,080 lamports per
byte (the figure of the 11-10 / 11-24 deploy notes, DEPLOY.md / UPGRADE_WF1.md, not re-measured): **0.1070 SOL**; **the buffer SOL comes back** when the upgrade completes (or on `solana program close <BUFFER>`); nothing new stays locked;
fees for the ~18-20 write transactions + the upgrade < 0.001 SOL at `--with-compute-unit-price 10000`. **Have >= 0.16 SOL on `$PAYER`** (confirm the buffer's rent with `solana rent 20941 -u $RPC`).

**Live runs**: the upgrade swaps the code in one transaction; a try that lands in that slot fails once (the new code is usable from
the next slot). Every v0.4-format instruction behaves identically afterwards (the differential test). Do it in a pause window if that
one slot matters. **Order**: upgrade first, then `guard_max_floors` / the group keys. The other way round is refused by the engine's own
check, not by luck.

## Rollback

```bash
solana program deploy $OLD --program-id $P --upgrade-authority $AUTH -k $PAYER -u $RPC \
  --with-compute-unit-price 10000 --max-sign-attempts 20                    # v0.4 back (17,616 bytes, the same room)
$G verify --cluster $RPC --program-id $P --so $OLD --expect-authority 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T   # VERIFY PASS
$G smoke  --cluster $RPC --program-id $P --wallet $W --allowlist $AL --payer 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T   # SMOKE PASS
```
**BEFORE rolling back: take the wide guard off the tries** (`"crowdexit2": "log"`, and delete `"guard_max_floors"`): a try with more
than 12 floors or a group A fails on v0.4 (`data / n`, `data / flags`: the buy does not happen, the fee is paid). CROWDEXIT's own tries
(at most 12 floors, one threshold) are the same on both versions. Instant engine-side rollback without touching the chain: the same two
control-file lines.

## Notes for the engine / tools

- The host crate (`snipe_guard::logic`, linked into the engine) IS v0.5: `MAX_FLOORS` 16 bounds the engine's key `guard_max_floors`
  (1..16, default 12). Nothing in the engine sends more than 12 floors or a group byte unless the keys say so AND the simulation against
  the program on chain passed.
- `sg_ops smoke-v05` (new): the post-upgrade check above. `sg_ops`'s reason text names `floors_a` holders as it does `floors`.
- `program/snipe-guard-svm/tests/v04.rs` compares the v0.4 file with the host reference: instructions whose flags carry the new bit
  0x08 (by the test's own damage step) are left to its v0.3 / v0.4 comparison; `tests/v05.rs` compares v0.5 with the reference on both forms.
- `bash program/snipe-guard/test_svm.sh` defaults to `release/snipe_guard.so`, which in the repo is still the v0.3 FILE (sha
  `6837a5fb…`: the `cp` after the v0.4 upgrade was never committed). Give it `SNIPE_GUARD_SO=…/release/snipe_guard_v05.so`.
