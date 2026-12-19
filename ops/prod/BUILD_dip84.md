# dip84 BUILD: the guard program from a config (wallet + guard rotation, prerequisite 1). NOT installed.

Branch `dip84-guardcfg` in `/home/it/sniper-dip84`, from dip83 `22f82aea`; commit `b969cf7d`.

## Artifacts
| file | how | sha256 |
|---|---|---|
| `snipe_engine_dip84` | `cargo build --release --bin snipe_engine -j 3` at `b969cf7d` (MemoryMax=8G) | `c30613e04fd614f412b26d99a5d2dc048c11123a6c020d877eb4e640051a89b1` |
| `run_dip_prod.sh.dip84` | dip83 launcher + the guard-config block, `--guard-config`, `B=` line, the engine call gets `${GUARDARGS[@]}`, the start line gets `$GUARDDESC` (empty without the file) | `289dcd538a43c07baa8218cace1c8ea7daf1437de8db37e87b584fff1b9b1132` |
| `test_guardconf_dip84.sh` | the launcher block's own test (fake files, no root) | |

## What changed
- NEW `src/bin/snipe_engine/ps84_guardcfg.rs`: `--guard-program PUBKEY` and `--guard-expect SPEC`.
  - `--guard-program` = the default guard of every user that had the CYBER constant: CROWDEXIT / CROWDEXIT2 (`ps68_cx` / `ps79_cx2`
    `crowdexit_program`), LEADCOPY (`ps71_lc` `lc_program`), LC1 (`lc1ctl` `lc1_guard_program`), and `--presend-live-guard-program` /
    `--presend-live-wf1-guard-program` when they are not given. Non-test uses of `CYBERjpcr…` were exactly these (the `PROGRAM_DEF`
    constants of ps68_cx / ps71_lc / lc1ctl, ps79_cx2 via ps68_cx); `wf1_live.rs:625` is inside `mod tests`.
  - One guard per run: a start flag naming another program refuses the start; a hot key naming another program is refused (the
    old value stays, the existing "refused key" line). A program other than CYBER.. without `--guard-expect` refuses the start.
  - `--guard-expect sha:LEN:SHA256` (any image, e.g. CYBER: `sha:17616:58767be5…`) or `tpl:IFACE:LEN:OFF:SHA256` (a rotation
    template): checked ON CHAIN first thing in the dip run (read-only RPC: program account -> programdata; fail closed): image hash,
    zero padding after LEN, and for tpl: the template id block's MAGIC, INTERFACE VERSION (must be IFACE and one this engine supports:
    {4}), the 32 wallet bytes = OUR wallet, and sha256 of the image with the wallet zeroed. A tpl pass records our wallet as compiled
    in: the guard instructions then carry no allowlist account and `check_wallet` passes without one.
  - Absent check = today (no check). Both flags absent = dip83 (nothing read, nothing printed).
- `ps43_guard::check_wallet` / `guard_ix`: "compiled in" also covers a wallet the tpl check proved (`ps84_guardcfg::is_compiled`;
  without the flags = snipe-guard's own `is_compiled`, the same answer as before).
- `dipmode::run_dip`: `init_from_args` + `start_check` before anything else; prints one `GUARD PROGRAM ...` line only with the flags.
- Launcher: `/root/prod/guard_<region>.conf` (root 600; `GUARD_PROGRAM=`, `GUARD_EXPECT=`, `GUARD_WALLET=` + `#` comments only;
  GUARD_WALLET must be the region's wallet) -> the two engine flags; a kit guard flag naming another program is refused; WF1 live
  without its guard flag takes GUARD_PROGRAM. No file = dip83.

## Proof
| check | dip83 | dip84 |
|---|---|---|
| engine suite `cargo test --release --bin snipe_engine -j 3 -- --test-threads 8` | 808 / 0 / 17 | **815 passed / 0 failed / 17 ignored** (`logs/engine_full_84.log`): the 808 + 7 new |
| lib suite | | not re-run: no lib file changed (`git diff 22f82aea --stat`: `src/bin/snipe_engine*`, `ops/prod/`, `testdata/guard84/`) |
| launcher block `test_guardconf_dip84.sh` | | 13 / 13 PASS (`logs/launcher_guardconf_84.log`) |
| GOLDEN `dip84_golden_absent_equals_dip83` | digest `5ad2698b…` printed by dip83 `22f82aea` (throwaway worktree `/home/it/sniper-dip84-gold`, test `dip84_gold_print`, `logs/gold_83.log`) | PASS: the same digest with both flags absent |

The golden body (`dip84_golden_body.rs`, compiled unchanged into both) is a transcript of every input the change touches: the four
default programs, `crowdexit_program` / `crowdexit_allowlist` / `lc_program` / `lc1_guard_program` hot keys (same, other, bad, null),
`--presend-live-guard(-program, -allowlist)` parsing and `check_wallet` for a compiled and a non-compiled wallet, the guard
instruction's accounts (compiled / not, with / without an allowlist) and `--presend-live-wf1-guard-program`.
New tests (`dip84_guardcfg_tests.rs`): flag parsing and refusals; the flags are known to `check_flags`; `sha:` check on the REAL
on-chain CYBER bytes (dump of 19 Dec, `testdata/guard84/cyber_onchain_20261219.so`; == `program/snipe-guard/release/snipe_guard_v04.so`)
incl. wrong hash / short / non-zero tail / no id block; `tpl:` check on the real template patched with a wallet (another wallet,
a changed code byte, a changed interface version all refused); the override drives every default and refuses other programs; the
proved-compiled wallet drops the allowlist account.

## Open points
- The on-chain start check was tested on recorded chain bytes and the template, not against a live RPC (no install, nothing sent).
- The guard of a rotation is the template "v04t" (sniper-rotate/guard): its ASSERT costs ~150-200 CU more than v0.4 (volatile
  id-block read; LiteSVM table in sniper-rotate/guard/TEST_LOG.txt): deadline only 487 vs 340, 8 floors 1,985 vs 1,781.
- After a rotation the control file must not name CYBER in `crowdexit_program` / `lc_program` / `lc1_guard_program` (refused, old value
  kept = the new guard) and `crowdexit_allowlist` is ignored for the compiled wallet.
