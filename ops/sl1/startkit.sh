#!/bin/bash
# startkit.sh [options of startkit.py]: the start files of the SELLER arm, by hand, within 24 h before a run (best: 5 minutes before).
# One 4 GB scope, low priority. It is a tape job: it waits for one of the two shared heavy locks (house rule). NOLOCK=1 startkit.sh goes on beside
# other jobs when a run is about to start; that is for whoever starts the run to decide.
S="$(cd "$(dirname "$0")" && pwd)"; L=/home/it/sniper-data/program-1224
if [ -n "$NOLOCK" ]; then
  echo "################################################################################" >&2
  echo "### NOLOCK=$NOLOCK: NO HEAVY LOCK TAKEN. This job runs beside other heavy jobs.   ###" >&2
  echo "################################################################################" >&2
else
  exec 9>>$L/heavyB.lock
  if ! flock -n 9; then exec 9>&-; exec 8>>$L/heavyA.lock; flock -n 8 || { echo "both heavy locks are busy: waiting for heavyA (NOLOCK=1 goes on without)"; flock 8; }; fi
fi
export NOLOCK PYTHONDONTWRITEBYTECODE=1 OPENBLAS_NUM_THREADS=2 OMP_NUM_THREADS=2
exec systemd-run --user --scope -q -p MemoryMax=4G -p MemorySwapMax=0 nice -n 10 python3 -W ignore "$S/startkit.py" "$@"
