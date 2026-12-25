#!/bin/bash
# THE ALARM BESIDE LPBOT. It looks at the test's folder every 10 seconds and calls YOUR command when something is wrong: again and again until it is
# well. It reads only: it never starts, stops or changes the program, opens no key and knows no secret.
#   ./lpbot-alarm.sh [alarm.conf]          watch (until Ctrl-C)
#   ./lpbot-alarm.sh test [alarm.conf]     call the command once, to see whether it reaches you
#   ./lpbot-alarm.sh look FOLDER           what it sees, a few lines, and nothing else (this is what a second copy on another machine asks for)
export LC_ALL=C
OLD=30          # seconds: an older status.txt means that the program hangs or is gone

# the facts, all from this machine and its clock
look() {
  cd "$1" 2>/dev/null || { echo "folder no"; return 1; }
  local t i; t=$(stat -c %Y status.txt 2>/dev/null)
  echo "folder yes"
  echo "age $([ -n "$t" ] && echo $(( $(date +%s) - t )) || echo none)"
  # the program holds a lock on running.lock as long as it lives; the kernel's list shows it, and nothing is touched
  i=$(stat -c %i running.lock 2>/dev/null)
  if [ -n "$i" ] && grep -q ":$i " /proc/locks; then echo "runs yes"; else echo "runs no"; fi
  # open deposits as the ledger has them: it is written before an entry goes out, status.txt every 2 seconds. A broken one: nobody knows
  if [ -e ledger.json ]; then case "$(tail -c 2 ledger.json)" in *"}") echo "open $(grep -o '"lp_mint":' ledger.json | wc -l)";; *) echo "open ?";; esac; else echo "open 0"; fi
  echo "over $(head -1 status.txt 2>/dev/null | grep -q '^LPBOT HAS ENDED, NOTHING IS OPEN' && echo yes || echo no)"
  [ -e STOPPED_FOR_GOOD.txt ] && echo "stopped $(head -1 STOPPED_FOR_GOOD.txt | cut -c1-200)"
  echo "end"
}
if [ "$1" = look ]; then look "$2"; exit; fi

T=; if [ "$1" = test ]; then T=1; shift; fi
CONF=${1:-alarm.conf}
[ -r "$CONF" ] || { echo "there is no $CONF: cp alarm.conf.example alarm.conf, and fill it in"; exit 1; }
get() { sed -n "s/^[[:space:]]*$1[[:space:]]*=[[:space:]]*//p" "$CONF" | sed 's/[[:space:]]*$//' | head -1; }
COMMAND=$(get command); FOLDER=$(get folder); LOOK=$(get look); EVERY=$(get every); EVERY=${EVERY:-60}
case $COMMAND in ''|*'FILL IN'*) echo "$CONF: the line \"command =\" is not filled in: nothing could reach you"; exit 1;; esac
case $EVERY in *[!0-9]*) echo "$CONF: every = $EVERY is not a number of seconds"; exit 1;; esac
if [ -z "$T" ] && [ -z "$LOOK" ] && [ ! -d "$FOLDER" ]; then echo "$CONF: folder = $FOLDER is not there. Start the program first"; exit 1; fi
say() { echo "$(TZ=PKT-5 date '+%F %T') PKT  $*"; }
# the text is the command's "$1". It gets 30 seconds; when it fails, that is said here, and it is called again 10 seconds later
ring() { say "$1"; timeout 30 sh -c "$COMMAND" lpbot-alarm "$1" </dev/null; local r=$?; [ $r = 0 ] || say "YOUR COMMAND FAILED (exit $r): nobody was reached"; return $r; }
if [ -n "$T" ]; then ring "TEST of the lpbot alarm: nothing is wrong" && { say "the command ended well. Did it reach you?"; exit 0; }; exit 1; fi

# what is wrong now ('' = nothing), out of the facts
wrong() {
  local f=$1 v; v() { sed -n "s/^$1 //p" <<<"$f" | head -1; }
  if [ "$(tail -1 <<<"$f")" != end ]; then [ "$(v folder)" = no ] && echo "the test's folder is not there" || echo "NO ANSWER: the server or the way to it is down. If a deposit is open, nobody may be watching it"; return; fi
  local age open runs s; age=$(v age); open=$(v open); runs=$(v runs); s=$(v stopped)
  # a word that is only seconds old was written by somebody who lives
  [ "$runs" = no ] && [ "$age" != none ] && [ "$age" -le 6 ] && [ "$(v over)" = no ] && runs=yes
  # money first: nobody watches an open deposit
  if [ "$runs" = no ] && [ "$(v over)" = no ] && [ "${open:-?}" = '?' ]; then echo "THE PROGRAM IS GONE and its ledger is broken: a deposit may be open. START.md, step 6"; return; fi
  if [ "$runs" = no ] && [ "${open:-0}" != 0 ]; then echo "THE PROGRAM IS GONE AND $open DEPOSIT(S) WERE OPEN. START IT NOW, with the same folder"; return; fi
  if [ "$runs" = yes ] && [ "$age" = none ]; then echo "THE PROGRAM RUNS but has written no status.txt yet"; return; fi
  if [ "$runs" = yes ] && [ "$age" -gt $OLD ]; then echo "THE PROGRAM HANGS or waits for something: its last word is $age seconds old, $open deposit(s) open"; return; fi
  [ -n "$s" ] && { echo "STOPPED FOR GOOD: $s. Run: lpbot check"; return; }
  [ "$runs" = yes ] || [ "$(v over)" = yes ] && return
  if [ "$age" = none ]; then echo "THE PROGRAM IS NOT THERE and never wrote anything"; elif [ "$age" -gt $OLD ]; then echo "THE PROGRAM IS GONE (its last word is $age seconds old, its ledger names no open deposit). Run: lpbot check"; fi
}
say "the alarm watches ${LOOK:-$FOLDER} (Ctrl-C ends it)"
last=; at=0; deaf=0; quiet=
while :; do
  if [ -n "$LOOK" ]; then f=$(timeout 25 sh -c "$LOOK" </dev/null 2>/dev/null); else f=$(look "$FOLDER"); fi
  # one lost connection is no alarm; three in a row are
  if [ -n "$LOOK" ] && [ -z "$f" ]; then deaf=$((deaf + 1)); [ $deaf -lt 3 ] && { sleep 10; continue; }; else deaf=0; fi
  w=$(wrong "$f"); k=${w%%[:.(]*}; now=$(date +%s)
  if [ -n "$w" ]; then
    # something new at once, the same again every EVERY seconds
    if [ "$k" != "$last" ] || [ $((now - at)) -ge "$EVERY" ]; then if ring "LPBOT ALARM: $w"; then at=$now; else at=$((now - EVERY)); fi; last=$k; fi
    quiet=
  else
    if [ -n "$last" ] && ring "LPBOT is well again"; then last=; fi
    if grep -q '^over yes' <<<"$f" && [ -z "$quiet" ]; then say "the program has ended and nothing is open. This alarm goes on watching; Ctrl-C ends it"; quiet=1; fi
  fi
  sleep 10
done
