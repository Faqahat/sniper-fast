#!/usr/bin/env bash
# test_local.sh: host tests + LiteSVM tests of a BUILT snipe_guard.so (default: ./target/sbf/deploy/snipe_guard.so from build_local.sh;
# SNIPE_GUARD_SO=path for another, e.g. release/snipe_guard.so). Targets in ./target and ../snipe-guard-svm/target (git-ignored);
# the cargo home is the pinned toolchain's (--offline). One job, memory-capped.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
T="${SG_TOOLCHAIN:-/home/it/sniper-data/plan1110/onchain/toolchain}"
export CARGO_HOME="$T/home/.cargo"
export SNIPE_GUARD_SO="${SNIPE_GUARD_SO:-$HERE/target/sbf/deploy/snipe_guard.so}"
RUN="systemd-run --user --scope -q -p MemoryMax=5G -p MemorySwapMax=0 nice -n 15"
echo "testing $SNIPE_GUARD_SO sha256 $(sha256sum "$SNIPE_GUARD_SO" | cut -c1-64)"
( cd "$HERE" && CARGO_TARGET_DIR="$HERE/target/host" $RUN cargo test --release --offline -j 1 -- --test-threads=1 2>&1 | grep -E "^test |test result|^error" )
cd "$HERE/../snipe-guard-svm"
CARGO_TARGET_DIR="$HERE/../snipe-guard-svm/target" $RUN cargo test --release --offline -j 1 -- --nocapture --test-threads=1 2>&1 | grep -vE "^\s+(Compiling|Downloaded|Downloading)" | tail -${TAIL:-90}
