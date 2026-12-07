#!/bin/zsh
# dip66 parity: the engine's MH3 code over every December tape run (--mh2-only-replay, {"mh3": "log"}), one at a time, 4G cap.
# The run still being written (run_20261206_2315) skips its newest chunk.
B=/home/it/sniper-dip66/target/release/snipe_engine
O=/home/it/sniper-handoff/dip66/scratch/parity
for d in /data/tapes/collect/run_202612*(/); do
  n=$(basename $d)
  files=$(ls $d/txs | wc -l)
  extra=()
  if [ "$n" = run_20261206_2315 ]; then extra=(--mh2-replay-files $((files - 1))); fi
  systemd-run --user --scope -q -p MemoryMax=4G nice -n 10 $B --mh2-only-replay $d --mh2-replay-keys '{"mh3": "log"}' --dip-log $O/replay_$n.jsonl $extra > $O/replay_$n.log 2>&1
  echo "$n exit $? files $files" >> $O/replay_done.txt
done
echo ALL >> $O/replay_done.txt
