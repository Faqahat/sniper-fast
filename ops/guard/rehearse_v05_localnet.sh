#!/usr/bin/env bash
# rehearse_v05_localnet.sh (dip79): the snipe-guard v0.4 -> v0.5 upgrade (the transaction itself, the rollback, the checks of
# UPGRADE_V05.md) and the buy's lookup table (BUY_ALT.md) against a LOCAL-ONLY solana-test-validator, with THROWAWAY keys generated
# under $WORK (never a trading keystore, never a public cluster: every URL below is 127.0.0.1). Transcript on stdout.
#   bash ops/guard/rehearse_v05_localnet.sh        (builds nothing: needs target/release/sg_ops, target/release/buyalt_ops and
#                                                    program/snipe-guard/release/snipe_guard_v04.so / snipe_guard_v05.so)
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
WORK="${WORK:-/home/it/sniper-handoff/dip79/scratch/localnet}"
S="${SOLANA_BIN:-/home/it/.local/share/solana/install/active_release/bin}"
PORT="${PORT:-18979}"
C="http://127.0.0.1:$PORT"
P=CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ
OLD="$ROOT/program/snipe-guard/release/snipe_guard_v04.so"
NEW="$ROOT/program/snipe-guard/release/snipe_guard_v05.so"
G="$ROOT/target/release/sg_ops"
T="$ROOT/target/release/buyalt_ops"
ROOM=26016                                   # the programdata's room on mainnet (UPGRADE_V04.md)
EPYK=EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x   # a compiled-in wallet (the 4th)
export HOME="$WORK/home"                     # the solana CLI's config stays in the work folder
rm -rf "$WORK"; mkdir -p "$WORK/keys" "$WORK/home"
for k in auth payer wallet; do "$S/solana-keygen" new --no-bip39-passphrase -s -f -o "$WORK/keys/$k.json" >/dev/null; done
pubk() { "$S/solana-keygen" pubkey "$WORK/keys/$1.json"; }
AUTH=$(pubk auth); PAYER=$(pubk payer); WALLET=$(pubk wallet)
echo "== THROWAWAY keys: upgrade authority $AUTH | payer $PAYER | a trading wallet that is NOT compiled in $WALLET"
echo "== v0.4 $(sha256sum < "$OLD" | cut -c1-64) $(stat -c %s "$OLD") bytes | v0.5 $(sha256sum < "$NEW" | cut -c1-64) $(stat -c %s "$NEW") bytes"
# the programdata as on mainnet: v0.4 in the first bytes, zeros behind it up to the room of 26,016 bytes (the test validator allocates
# exactly the file it is given; `solana program extend` cannot add fewer than 10,240 bytes, so the room is made here)
cp "$OLD" "$WORK/v04_room.so"; truncate -s "$ROOM" "$WORK/v04_room.so"
"$S/solana-test-validator" --ledger "$WORK/ledger" --reset --quiet --bind-address 127.0.0.1 --rpc-port "$PORT" --faucet-port $((PORT + 1000)) --gossip-port $((PORT + 5)) \
  --dynamic-port-range $((PORT + 10))-$((PORT + 40)) --mint "$PAYER" --upgradeable-program "$P" "$WORK/v04_room.so" "$AUTH" > "$WORK/validator.out" 2>&1 &
VPID=$!
trap 'kill $VPID 2>/dev/null || true' EXIT
for i in $(seq 1 60); do "$S/solana" cluster-version -u "$C" >/dev/null 2>&1 && break; sleep 1; done
echo "== local validator $("$S/solana" cluster-version -u "$C") on $C (pid $VPID)"
sol() { "$S/solana" -u "$C" "$@"; }
sol transfer --allow-unfunded-recipient -k "$WORK/keys/payer.json" "$AUTH" 5 >/dev/null
sol transfer --allow-unfunded-recipient -k "$WORK/keys/payer.json" "$WALLET" 5 >/dev/null
sol transfer --allow-unfunded-recipient -k "$WORK/keys/payer.json" "$EPYK" 1 >/dev/null
echo; echo "== 1. PRE-CHECKS on v0.4"
sol program show "$P" -k "$WORK/keys/payer.json"
"$G" verify --cluster "$C" --program-id "$P" --so "$OLD" --expect-authority "$AUTH"
"$G" smoke --cluster "$C" --program-id "$P" --wallet "$EPYK" --payer "$PAYER"
echo "-- smoke-v05 BEFORE the upgrade must FAIL (v0.4 on chain)"
"$G" smoke-v05 --cluster "$C" --program-id "$P" --wallet "$EPYK" --payer "$PAYER" && exit 1 || echo "(failed as expected: not upgraded)"
echo; echo "== 2. the allowlist (as on mainnet: the upgrade authority initialised it, today's AMS wallet is LISTED, not compiled in)"
"$G" allow-init --cluster "$C" --program-id "$P" --payer "$WORK/keys/payer.json" --authority "$WORK/keys/auth.json" --admin "$AUTH" --yes
"$G" allow-add --cluster "$C" --program-id "$P" --admin "$WORK/keys/auth.json" --wallet "$WALLET" --yes
PDA=$("$G" allow-list --cluster "$C" --program-id "$P" | awk '/allowlist PDA/{print $3}')
"$G" allow-list --cluster "$C" --program-id "$P"
"$G" smoke --cluster "$C" --program-id "$P" --wallet "$WALLET" --allowlist "$PDA" --payer "$PAYER"
echo; echo "== 3. THE UPGRADE v0.4 -> v0.5 (no extend: $(stat -c %s "$NEW") <= $ROOM)"
BAL0=$(sol balance "$PAYER" | cut -d' ' -f1)
sol program deploy "$NEW" --program-id "$P" --upgrade-authority "$WORK/keys/auth.json" -k "$WORK/keys/payer.json" --max-sign-attempts 20 --no-auto-extend
BAL1=$(sol balance "$PAYER" | cut -d' ' -f1)
echo "payer balance before $BAL0 SOL, after $BAL1 SOL (the buffer's rent came back; the difference is fees)"
echo; echo "== 4. POST-CHECKS on v0.5"
sol program show "$P" -k "$WORK/keys/payer.json"
sol program dump "$P" "$WORK/dump_v05.so" >/dev/null
N=$(stat -c %s "$NEW"); echo "dump: first $N bytes sha256 $(head -c "$N" "$WORK/dump_v05.so" | sha256sum | cut -c1-64), non-zero bytes behind them: $(tail -c +$((N + 1)) "$WORK/dump_v05.so" | tr -d '\0' | wc -c)"
"$G" verify --cluster "$C" --program-id "$P" --so "$NEW" --expect-authority "$AUTH"
echo "-- verify against v0.4 must FAIL"
"$G" verify --cluster "$C" --program-id "$P" --so "$OLD" && exit 1 || echo "(failed as expected)"
"$G" smoke --cluster "$C" --program-id "$P" --wallet "$EPYK" --payer "$PAYER"
"$G" smoke --cluster "$C" --program-id "$P" --wallet "$WALLET" --allowlist "$PDA" --payer "$PAYER"
"$G" smoke-wf1 --cluster "$C" --program-id "$P" --payer "$PAYER"
"$G" smoke-v05 --cluster "$C" --program-id "$P" --wallet "$EPYK" --payer "$PAYER"
"$G" smoke-v05 --cluster "$C" --program-id "$P" --wallet "$WALLET" --allowlist "$PDA" --payer "$PAYER"
"$G" allow-list --cluster "$C" --program-id "$P"
echo; echo "== 5. ROLLBACK to v0.4 and forward again"
sol program deploy "$OLD" --program-id "$P" --upgrade-authority "$WORK/keys/auth.json" -k "$WORK/keys/payer.json" --max-sign-attempts 20 --no-auto-extend
"$G" verify --cluster "$C" --program-id "$P" --so "$OLD" --expect-authority "$AUTH"
"$G" smoke --cluster "$C" --program-id "$P" --wallet "$WALLET" --allowlist "$PDA" --payer "$PAYER"
"$G" smoke-v05 --cluster "$C" --program-id "$P" --wallet "$EPYK" --payer "$PAYER" && exit 1 || echo "(v0.4 again: smoke-v05 fails as expected)"
sol program deploy "$NEW" --program-id "$P" --upgrade-authority "$WORK/keys/auth.json" -k "$WORK/keys/payer.json" --max-sign-attempts 20 --no-auto-extend
"$G" verify --cluster "$C" --program-id "$P" --so "$NEW" --expect-authority "$AUTH"
echo; echo "== 6. THE BUY'S LOOKUP TABLE for the wallet $WALLET (BUY_ALT.md)"
"$T" list --wallet "$WALLET" --allowlist "$PDA"
echo "-- create: DRY RUN (a public key only: nothing can be sent)"
"$T" create --cluster "$C" --wallet "$WALLET" --allowlist "$PDA" --payer "$PAYER"
echo "-- create: the real send (LOCAL validator only)"
"$T" create --cluster "$C" --wallet "$WALLET" --allowlist "$PDA" --payer-keypair "$WORK/keys/payer.json" --send | tee "$WORK/create.out"
TABLE=$(awk '/^TABLE ADDRESS/{print $3}' "$WORK/create.out")
echo
echo "-- THE TRAP (measured here): the table is created and extended, a SIMULATION that names it passes at once, but a transaction"
echo "   that names it is DROPPED by the block producer until the extension is rooted. The engine's check says so:"
"$T" show --cluster "$C" --table "$TABLE" --wallet "$WALLET" --allowlist "$PDA" && exit 1 || echo "(not usable yet: as expected)"
echo "   slots now: processed $(sol slot --commitment processed), finalized $(sol slot --commitment finalized)"
"$T" probe --cluster "$C" --table "$TABLE" --payer "$PAYER" --early
"$T" guard-probe --cluster "$C" --table "$TABLE" --program-id "$P" --wallet-keypair "$WORK/keys/wallet.json" --allowlist "$PDA" --floors 12 --early --send && exit 1 || echo "(dropped without a trace although its preflight passed: as expected)"
echo
echo "-- the same once the extension is rooted long enough (the engine's rule: FINALIZED read + 32 slots)"
"$T" show --wait --cluster "$C" --table "$TABLE" --wallet "$WALLET" --allowlist "$PDA"
echo "   slots now: processed $(sol slot --commitment processed), finalized $(sol slot --commitment finalized)"
"$T" probe --cluster "$C" --table "$TABLE" --payer "$PAYER"
"$T" probe --cluster "$C" --table "$TABLE" --payer-keypair "$WORK/keys/payer.json" --send
echo "-- a table of ANOTHER wallet is refused by the engine's check"
"$T" show --cluster "$C" --table "$TABLE" --wallet "$EPYK" && exit 1 || echo "(refused as expected)"
echo "-- extend with one more buyback fee recipient: the table stays usable with what it held; the new address joins 32 final slots later"
"$T" extend --cluster "$C" --table "$TABLE" --payer-keypair "$WORK/keys/payer.json" --add 5YxQFdt3Tr9zJLvkFccqXVUwhdTWJQc1fFg2YPbxvxEu --send
"$T" show --wait --cluster "$C" --table "$TABLE" --wallet "$WALLET" --allowlist "$PDA" | tail -3
echo; echo "== 7. THE GUARD IN A TRANSACTION THAT NAMES THE TABLE (the listed wallet signs; the allowlist account comes by index)"
"$T" guard-probe --cluster "$C" --table "$TABLE" --program-id "$P" --wallet "$WALLET" --allowlist "$PDA" --floors 12
"$T" guard-probe --cluster "$C" --table "$TABLE" --program-id "$P" --wallet "$WALLET" --allowlist "$PDA" --floors 16 --group-a 8,2
echo "-- sent and executed for real on the local validator: 12 floors, 16 floors, 16 floors + group A"
"$T" guard-probe --cluster "$C" --table "$TABLE" --program-id "$P" --wallet-keypair "$WORK/keys/wallet.json" --allowlist "$PDA" --floors 12 --send
"$T" guard-probe --cluster "$C" --table "$TABLE" --program-id "$P" --wallet-keypair "$WORK/keys/wallet.json" --allowlist "$PDA" --floors 16 --send
"$T" guard-probe --cluster "$C" --table "$TABLE" --program-id "$P" --wallet-keypair "$WORK/keys/wallet.json" --allowlist "$PDA" --floors 16 --group-a 8,2 --send
echo; echo "== 8. freeze (dry run, then for real), and nothing can change it afterwards"
"$T" freeze --cluster "$C" --table "$TABLE" --payer "$PAYER"
"$T" freeze --cluster "$C" --table "$TABLE" --payer-keypair "$WORK/keys/payer.json" --send && exit 1 || echo "(--send without --freeze-forever refused as expected)"
"$T" freeze --cluster "$C" --table "$TABLE" --payer-keypair "$WORK/keys/payer.json" --send --freeze-forever
echo "-- the engine's (finalized) read sees the freeze once it is final"
for i in $(seq 1 30); do "$T" show --wait --cluster "$C" --table "$TABLE" --wallet "$WALLET" --allowlist "$PDA" > "$WORK/show.out" || true; grep -q 'FROZEN (it can never' "$WORK/show.out" && break; sleep 2; done
grep -E '^table|^USABLE' "$WORK/show.out"
"$T" extend --cluster "$C" --table "$TABLE" --payer-keypair "$WORK/keys/payer.json" --add 11111111111111111111111111111112 --send && exit 1 || echo "(a frozen table cannot be extended: refused as expected)"
echo "-- keystore paths are refused (a COPY of the throwaway payer under a folder named like the real one: no real key is named here)"
mkdir -p "$WORK/sniper-keys"; cp "$WORK/keys/payer.json" "$WORK/sniper-keys/program-payer.json"
"$T" create --cluster "$C" --wallet "$WALLET" --payer-keypair "$WORK/sniper-keys/program-payer.json" --send && exit 1 || echo "(refused as expected)"
echo; echo "== REHEARSAL PASS"
