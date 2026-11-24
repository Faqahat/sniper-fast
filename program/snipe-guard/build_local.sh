#!/usr/bin/env bash
# build_local.sh: the same pinned build as build_sbf.sh (agave v4.4.0 tools, platform-tools v1.57, SBPF v3, --locked) with the
# output in ./target (git-ignored) and NOTHING copied to release/: prints the sha256 of ./target/sbf/deploy/snipe_guard.so.
# One job, memory-capped. Used to prove a source tree against a known sha before it is released.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
T="${SG_TOOLCHAIN:-/home/it/sniper-data/plan1110/onchain/toolchain}"
[ -x "$T/solana-release/bin/cargo-build-sbf" ] || { echo "no toolchain in $T (run build_sbf.sh once)"; exit 1; }
export HOME="$T/home" CARGO_HOME="$T/home/.cargo"
export PATH="$T/solana-release/bin:$T/home/.cache/solana/v1.57/platform-tools/rust/bin:/home/it/.rustup/toolchains/stable-x86_64-unknown-linux-gnu/bin:/usr/bin:/bin"
OUT="$HERE/target/sbf"
cd "$HERE"
CARGO_TARGET_DIR="$OUT" systemd-run --user --scope -q -p MemoryMax=5G -p MemorySwapMax=0 nice -n 15 cargo-build-sbf --no-rustup-override --tools-version v1.57 --arch v3 --sbf-out-dir "$OUT/deploy" -j 1 -- --locked 2>&1 | tail -4
sha256sum "$OUT/deploy/snipe_guard.so"
echo "size: $(stat -c %s "$OUT/deploy/snipe_guard.so") bytes"
