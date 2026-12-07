#!/bin/sh
# Build dipmon v2: a static linux/amd64 binary, reproducible (pinned toolchain + vendored modules, -trimpath, no build id),
# into OUT (default /home/it/sniper-studies/sniper-dipmon2-build/dipmon-v2) and its .sha256. The old monitor (build.sh,
# dipmon-go) is built from the same tree and is unchanged.
#   sh ops/tui-go/build2.sh            OUT=path  GO=path/to/go  GOCACHE=dir   to override
set -e
cd "$(dirname "$0")"
GO=${GO:-/home/it/tools/sdk/go/bin/go}
OUT=${OUT:-/home/it/sniper-studies/sniper-dipmon2-build/dipmon-v2}
export CGO_ENABLED=0 GOOS=linux GOARCH=amd64 GOFLAGS=-mod=vendor GOTOOLCHAIN=local GOPROXY=off GOTELEMETRY=off
export GOCACHE=${GOCACHE:-/home/it/sniper-data/tui/.gocache}
mkdir -p "$(dirname "$OUT")"
"$GO" version
"$GO" build -trimpath -ldflags "-s -w -buildid=" -o "$OUT" ./cmd/dipmon-v2
(cd "$(dirname "$OUT")" && sha256sum "$(basename "$OUT")" > "$(basename "$OUT").sha256")
ls -l "$OUT"
cat "$OUT.sha256"
