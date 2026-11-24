#!/bin/sh
# dip61: the engine's test suite under the host's memory cap (one heavy job, nice'd). Usage: sh scripts/run_tests_dip61.sh [filter]
cd "$(dirname "$0")/.."
mkdir -p target/tmp-tests
TMPDIR="$PWD/target/tmp-tests" nice -n 15 systemd-run --user --scope -q -p MemoryMax=5G -p MemorySwapMax=0 \
  cargo test --release -j 1 --config profile.release.package.arbx.debug=0 --config profile.release.package.arbx.codegen-units=16 \
  --bin snipe_engine -- --test-threads=1 "$@"
