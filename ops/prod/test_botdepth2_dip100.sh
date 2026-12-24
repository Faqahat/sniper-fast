#!/bin/bash
# dip100: the launcher's block for the second bot-depth list, run alone on fake values (no root, no engine, nothing sent).  bash ops/prod/test_botdepth2_dip100.sh
set -u
L="$(dirname "$0")/run_dip_prod.sh.dip100"
BLOCK=$(sed -n '/^  # dip100 the second bot-depth list/,/^  fi$/p' "$L"); [ -n "$BLOCK" ] || { echo "block not found"; exit 1; }
FAILS=0
run() { ( die() { echo "DIE: $*"; exit 3; }; declare -A PSV=(); for kv in "$@"; do PSV[${kv%%=*}]=${kv#*=}; done; eval "$BLOCK"; echo "OK" ) 2>&1; }
check() { local name=$1 want=$2 got=$3; if [[ "$got" == *"$want"* ]]; then echo "PASS $name"; else echo "FAIL $name: want '$want' got '$got'"; FAILS=$((FAILS+1)); fi; }
P=--presend-live; A=("$P-botdepth=3:100" "$P-ledger-control=/x" "$P-botdepth2=8:100")
[ "$(run)" = OK ] && echo "PASS no flag, no word" || { echo "FAIL no flag"; FAILS=$((FAILS+1)); }
[ "$(run "${A[@]}" "$P-botdepth2-list=$L")" = OK ] && echo "PASS all given" || { echo "FAIL all given"; FAILS=$((FAILS+1)); }
check "bad numbers" "DIE: $P-botdepth2 MIN:SLOTS" "$(run "$P-botdepth2=8")"
check "no list" "needs $P-botdepth2-list" "$(run "${A[@]}")"
check "no first gate" "the first list's gate" "$(run "$P-botdepth2=8:100" "$P-botdepth2-list=$L" "$P-ledger-control=/x")"
check "no control file" "needs $P-ledger-control" "$(run "$P-botdepth2=8:100" "$P-botdepth2-list=$L" "$P-botdepth=3:100")"
check "missing file warns" "WARNING: /none does not exist" "$(run "${A[@]}" "$P-botdepth2-list=/none")"
check "age alone" "needs $P-botdepth2 MIN:SLOTS" "$(run "$P-botdepth2-max-age-h=48")"
# the three flags are taken from the command line, and the two that are no numbers are left out of the number check
for f in botdepth2 botdepth2-list botdepth2-max-age-h; do grep -q -- "|$P-$f[|)].*PSV\[\"\$1\"\]=\$2" "$L" && echo "PASS taken: $f" || { echo "FAIL taken: $f"; FAILS=$((FAILS+1)); }; done
grep -q -- "|$P-botdepth2|$P-botdepth2-list) ;; \*) num" "$L" && echo "PASS number check" || { echo "FAIL number check"; FAILS=$((FAILS+1)); }
exit $((FAILS>0))
