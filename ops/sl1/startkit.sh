#!/bin/bash
# startkit.sh [options of startkit.py]: the start files of the SELLER arm, by hand, within 24 h before a run (best: 5 minutes before).
# One 4 GB scope, low priority. Takes a shared heavy lock when one is free within 3 minutes; a run that is about to start does not wait longer.
S="$(cd "$(dirname "$0")" && pwd)"; L=/home/it/sniper-data/program-1224
exec 9>>$L/heavyB.lock; if ! flock -n 9; then exec 8>>$L/heavyA.lock; flock -w 180 8 || echo "note: both heavy locks are busy, going on beside them"; fi
export PYTHONDONTWRITEBYTECODE=1 OPENBLAS_NUM_THREADS=2 OMP_NUM_THREADS=2
exec systemd-run --user --scope -q -p MemoryMax=4G -p MemorySwapMax=0 nice -n 10 python3 -W ignore "$S/startkit.py" "$@"
