#!/usr/bin/env bash
# prover/fold-one.sh: the command side of the builder's --fold-cmd contract, `fold-one.sh <out> <a> <b>`, each operand `leaf:<sha256>` or
# `fold:<sha256>`. ZisK is not available here, so the real script runs against stand-ins for cargo-zisk and curl that record what they are
# given. This shows what the script asks of them and what it writes; it does not show that a real ZisK accepts the aggregate call
# (fold/README.md says what is checked on a real prover).
set -euo pipefail
HERE=$(cd "$(dirname "$0")/.." && pwd)
fail() { echo "FAIL: $*" >&2; exit 1; }
command -v flock > /dev/null || fail "flock is not installed"
WORK=$(mktemp -d); trap 'rm -rf "$WORK"' EXIT
sha() { sha256sum "$1" | cut -d' ' -f1; }

# A small copy of the repository with the script, and the stand-ins in the ZisK folder that common.sh puts first on PATH.
T=$WORK/tree
# $T/progs is the fold setup's <programs> folder as prover/fold-setup.sh leaves it.
PROGS=$T/progs
AGG=$PROGS/aggregations/ostia_fold.toml
mkdir -p "$T/prover" "$T/zisk/bin" "$T/archive" "$T/remote" "$T/state" "$PROGS/aggregations/circuits" "$PROGS/target/elf/riscv64ima-zisk-zkvm-elf/release"
cp "$HERE/prover/common.sh" "$HERE/prover/fold-one.sh" "$T/prover/"; cp "$HERE/PINS" "$T/"; cp "$HERE/fold/ostia_fold.toml" "$AGG"
printf '[package]\nname = "p"\n' > "$PROGS/Cargo.toml"; : > "$PROGS/target/elf/riscv64ima-zisk-zkvm-elf/release/zec-reth"
FREE_A=7,8,9,18446744073709551615; FREE_B=0,0,0,0
REAL_SHA=$(command -v sha256sum); export REAL_SHA
cat > "$T/zisk/bin/cargo" << 'STUB'
#!/usr/bin/env bash
exit 0
STUB
# Hashes like the real one, and notes a hash taken while another process can no longer take the lock after the aggregate call (the lock must
# be let go before the script's own work on the result).
cat > "$T/zisk/bin/sha256sum" << 'STUB'
#!/usr/bin/env bash
if [ -n "${STUB_AGG_DONE:-}" ] && [ -e "$STUB_AGG_DONE" ] && [ -n "${CZE_PROVER_LOCK:-}" ] && ! flock -n "$CZE_PROVER_LOCK" true; then
  echo "hashed while the lock was held" >> "$STUB_LOG"
fi
exec "$REAL_SHA" "$@"
STUB
cat > "$T/zisk/bin/cargo-zisk" << 'STUB'
#!/usr/bin/env bash
# remote aggregate -a <toml> --proof-a <file> --proof-b <file> --free-inputs-a <4> --free-inputs-b <4> -o <file> --timeout <s> --request-timeout <s>:
# refuses a call without four free inputs per side, records the call and the operands' hashes, writes a fold stand-in that depends on both,
# and prints noise on stdout.
set -euo pipefail
echo "cargo-zisk $*" >> "$STUB_LOG"
echo "where $PWD target=[${CARGO_TARGET_DIR:-}] build_target=[${CARGO_BUILD_TARGET_DIR:-}]" >> "$STUB_LOG"
[ "${1:-}" = remote ] && [ "${2:-}" = aggregate ] || exit 0
out=; a=; b=; fa=; fb=; shift 2
while [ $# -gt 0 ]; do case "$1" in -o) out=$2; shift ;; --proof-a) a=$2; shift ;; --proof-b) b=$2; shift ;; --free-inputs-a) fa=$2; shift ;; --free-inputs-b) fb=$2; shift ;; esac; shift; done
for f in "$fa" "$fb"; do
  [[ $f =~ ^[0-9]+(,[0-9]+){3}$ ]] || { echo "the recurser consumes exactly 4 free inputs per side, got '$f'" >&2; exit 2; }
done
echo "free $fa $fb" >> "$STUB_LOG"
echo "operands $(sha256sum "$a" | cut -d' ' -f1) $(sha256sum "$b" | cut -d' ' -f1)" >> "$STUB_LOG"
if [ -n "${STUB_HELD:-}" ] && [ -e "$STUB_HELD" ] && [ ! -e "${STUB_RELEASED:?}" ]; then echo "ran while the lock was held" >> "$STUB_LOG"; exit 3; fi
echo "Proving recurser noise on stdout"
[ -z "${STUB_FAIL:-}" ] || exit 1
if [ -n "${STUB_LEAK:-}" ]; then ( sleep 6 ) > /dev/null 2>&1 & fi
if [ -n "${STUB_AGG_DONE:-}" ]; then : > "$STUB_AGG_DONE"; fi
if [ -n "${STUB_FAIL_AFTER:-}" ]; then echo "partial" > "$out"; exit 1; fi
if [ -n "${STUB_EMPTY:-}" ]; then : > "$out"; exit 0; fi
if [ -n "${STUB_BIG:-}" ]; then head -c 1048577 /dev/zero > "$out"; exit 0; fi
{ echo "fold of"; cat "$a" "$b"; } > "$out"
STUB
cat > "$T/zisk/bin/curl" << 'STUB'
#!/usr/bin/env bash
# Serves $FAKE_REMOTE/<path after $FAKE_BASE> with status 200, 404 for a file it has not, and prints the status for -w like curl does (no -f:
# an error status is not an exit code). Like a server that ignores --max-filesize. STUB_CURL: a status for every request, "timeout" (exit 28,
# status 000) or "toobig" (exit 63).
set -euo pipefail
echo "curl $*" >> "$STUB_LOG"
out=; url=; w=; fflag=
while [ $# -gt 0 ]; do case "$1" in -o) out=$2; shift ;; -w) w=$2; shift ;; --proto | --proto-redir | --max-filesize | --max-time) shift ;; --*) ;; -*f*) fflag=1 ;; -*) ;; *) url=$1 ;; esac; shift; done
# -f makes an error status an exit 22 (404 and 500 alike), which is why the script must not use it.
say() { [ -z "$w" ] || printf '%s' "$1"; if [ -n "$fflag" ] && [ "$1" -ge 400 ] 2> /dev/null; then exit 22; fi; }
case "${STUB_CURL:-}" in
  timeout) say 000; exit 28 ;;
  toobig) head -c 100 /dev/zero > "$out"; say 200; exit 63 ;;
  "") ;;
  *) echo "server error" > "$out"; say "$STUB_CURL"; exit 0 ;;
esac
f=$FAKE_REMOTE/${url#"$FAKE_BASE"/}
if [ ! -f "$f" ]; then echo "not found" > "$out"; say 404; exit 0; fi
cp "$f" "$out"
say 200
STUB
# Record where the script writes with cp and mv (the stand-ins' folder is first on PATH).
for tool in cp mv; do
  cat > "$T/zisk/bin/$tool" << STUB
#!/usr/bin/env bash
echo "$tool \$*" >> "\${STUB_LOG:-/dev/null}"
exec "$(command -v "$tool")" "\$@"
STUB
done
chmod +x "$T"/zisk/bin/*
BASE=https://archive.example.test/ostia

make_proof() { # make_proof NAME CONTENT: a file of the tree's scratch folder and its hash in $SHA
  printf '%s' "$2" > "$WORK/$1"; SHA=$(sha "$WORK/$1")
}
put() { # put DIR KIND NAME: the proof in the archive layout under DIR (leaf/<sha2>/<sha>)
  local s; s=$(sha "$WORK/$3"); mkdir -p "$1/$2/${s:0:2}"; cp "$WORK/$3" "$1/$2/${s:0:2}/$s"
}
run() { # run ARGS...: fold-one.sh with the tree's settings; stdout in $T/stdout, stderr in $T/stderr, the stand-ins' log in $T/log
  : > "$T/log"
  env STUB_LOG="$T/log" ZISK_DIR="$T/zisk" CZE_PROVER_STATE="$T/state" CZE_ARCHIVE_DIR="$T/archive" CZE_ARCHIVE_READ_BASE="$BASE" \
    FAKE_REMOTE="$T/remote" FAKE_BASE="$BASE" CZE_PROVER_LOCK="$T/lock" CZE_FOLD_AGG_TOML="$AGG" REAL_SHA="$REAL_SHA" STUB_AGG_DONE="$T/aggdone" \
    "${ENVS[@]}" "$T/prover/fold-one.sh" "${FREE[@]}" "$@" > "$T/stdout" 2> "$T/stderr"
}
ENVS=()
FREE=(--free-a "$FREE_A" --free-b "$FREE_B")
reset() { rm -rf "$T/archive" "$T/remote" "$T/state" "$T/out"* "$T/aggdone"; FREE=(--free-a "$FREE_A" --free-b "$FREE_B"); mkdir -p "$T/archive" "$T/remote" "$T/state"; ENVS=(); }
curl_calls() { grep -c '^curl ' "$T/log" || true; }
agg_calls() { grep -c '^cargo-zisk remote aggregate' "$T/log" || true; }

make_proof leaf1 "leaf one bytes"; L1=$SHA
make_proof leaf2 "leaf two bytes"; L2=$SHA
make_proof acc1 "fold accumulator bytes"; A1=$SHA

# ---- the contract: operands from the local archive, one line of stdout, the output file ------------------------------------------------
reset
put "$T/archive" fold acc1; put "$T/archive" leaf leaf1
run "$T/out" "fold:$A1" "leaf:$L1" || { cat "$T/stderr" >&2; fail "the fold failed with both operands in the local archive"; }
[ "$(curl_calls)" = 0 ] || fail "curl was called although the local archive held both operands"
[ "$(agg_calls)" = 1 ] || fail "not exactly one aggregate call: $(cat "$T/log")"
call=$(grep '^cargo-zisk remote aggregate' "$T/log")
[[ $call == *" -a $AGG "* ]] || fail "the aggregate call does not name the fold's aggregation file: $call"
[[ $call == *"--proof-a "* && $call == *"--proof-b "* && $call == *" -o "* && $call == *"--timeout "* ]] || fail "the aggregate call lacks a flag: $call"
[[ $call == *"--timeout 60 --request-timeout 60"* ]] || fail "the upload and submit are not bounded by the call's timeout: $call"
grep -q "^free $FREE_A $FREE_B\$" "$T/log" || fail "the free inputs did not reach cargo-zisk per side: $(grep '^free' "$T/log")"
grep -q "^operands $A1 $L1\$" "$T/log" || fail "the operands reached cargo-zisk in the wrong order or with other bytes: $(grep operands "$T/log")"
[ "$(wc -l < "$T/stdout" | tr -d ' ')" = 1 ] || fail "stdout is not one line: $(cat "$T/stdout")"
[ "$(cat "$T/stdout")" = "$(sha "$T/out")" ] || fail "the printed hash is not the SHA-256 of the output file"
[[ $(cat "$T/stdout") =~ ^[0-9a-f]{64}$ ]] || fail "the printed line is not 64 lowercase hex characters"
[ "$(cat "$T/out")" = "$(printf 'fold of\nfold accumulator bytesleaf one bytes')" ] || fail "the output file is not the aggregate's result"
grep -q "^where $PROGS target=\[\] build_target=\[\]\$" "$T/log" || fail "the call does not run from the setup's programs folder with the cargo target directories unset: $(grep '^where' "$T/log")"
[[ $call == *" -a $PROGS/aggregations/ostia_fold.toml "* ]] || fail "the aggregation path is not absolute: $call"
# a caller with the cargo target directories set gets the same call
ENVS=("CARGO_TARGET_DIR=/elsewhere" "CARGO_BUILD_TARGET_DIR=/elsewhere2")
run "$T/out" "fold:$A1" "leaf:$L1" || fail "the fold failed with the cargo target directories set"
grep -q "^where $PROGS target=\[\] build_target=\[\]\$" "$T/log" || fail "the cargo target directories reached cargo-zisk: $(grep '^where' "$T/log")"
ENVS=()
# a relative aggregation path (from another folder) is made absolute
( cd "$PROGS/.." && ENVS=("CZE_FOLD_AGG_TOML=progs/aggregations/ostia_fold.toml") && run "$T/out" "fold:$A1" "leaf:$L1" ) || fail "a relative CZE_FOLD_AGG_TOML failed"
[[ $(grep '^cargo-zisk remote' "$T/log") == *" -a $PROGS/aggregations/ostia_fold.toml "* ]] || fail "a relative aggregation path reached cargo-zisk as is: $(grep '^cargo-zisk' "$T/log")"
# <out> is written through a temporary file and moved into place, never in place
run "$T/out" "fold:$A1" "leaf:$L1" || fail "the fold failed"
grep -q "^mv .* $T/out\$" "$T/log" || fail "<out> was not moved into place: $(grep '^mv\|^cp' "$T/log")"
! grep -q "^cp .* $T/out\$" "$T/log" || fail "<out> was written in place"
# the order is kept when the operands are swapped
run "$T/out" "leaf:$L1" "fold:$A1" || fail "the swapped fold failed"
grep -q "^operands $L1 $A1\$" "$T/log" || fail "swapped operands were reordered"

# ---- bad calls: nothing runs, nothing is printed, no output file ---------------------------------------------------------------------
reset
put "$T/archive" leaf leaf1; put "$T/archive" leaf leaf2
for bad in "" "leaf:$L1" "leaf:$L1 leaf:$L2 leaf:$L2" "leaf:xyz leaf:$L2" "blob:$L1 leaf:$L2" "leaf:${L1^^} leaf:$L2" "leaf:${L1:0:63} leaf:$L2" "$L1 leaf:$L2"; do
  # shellcheck disable=SC2086  # the words of $bad are the arguments
  if run "$T/out" $bad; then fail "a call with the operands '$bad' was accepted"; fi
  [ ! -s "$T/stdout" ] && [ ! -e "$T/out" ] && [ "$(agg_calls)" = 0 ] || fail "a refused call ('$bad') printed, wrote or aggregated"
done
if run; then fail "a call with no arguments was accepted"; fi
# the free inputs: four decimal u64 per side, both given
for bad in "" "1,2,3" "1,2,3,4,5" "1,2,3,x" "1,2,3,-4" "1 2 3 4" "1,2,3,18446744073709551616" "1,2,3,99999999999999999999999" "1,2,3,100000000000000000000" "1,2,3,"; do
  FREE=(--free-a "$bad" --free-b "$FREE_B")
  if run "$T/out" "leaf:$L1" "leaf:$L2"; then fail "--free-a '$bad' was accepted"; fi
  FREE=(--free-a "$FREE_A" --free-b "$bad")
  if run "$T/out" "leaf:$L1" "leaf:$L2"; then fail "--free-b '$bad' was accepted"; fi
  [ ! -s "$T/stdout" ] && [ ! -e "$T/out" ] && [ "$(agg_calls)" = 0 ] || fail "a call with the free inputs '$bad' printed, wrote or aggregated"
done
FREE=(--free-b "$FREE_B"); if run "$T/out" "leaf:$L1" "leaf:$L2"; then fail "a call without --free-a was accepted"; fi
FREE=(--free-a "$FREE_A"); if run "$T/out" "leaf:$L1" "leaf:$L2"; then fail "a call without --free-b was accepted"; fi
FREE=(--free-a "$FREE_A" --free-b "$FREE_B")
# the largest u64 and leading zeros are fine
FREE=(--free-a "18446744073709551615,0,00,1" --free-b "0000000000000000000000,0,0,0"); run "$T/out" "leaf:$L1" "leaf:$L2" || { cat "$T/stderr" >&2; fail "valid free inputs were refused"; }
FREE=(--free-a "$FREE_A" --free-b "$FREE_B")
run_rc() { rc=0; run "$@" || rc=$?; }
ZERO=$(printf '0%.0s' {1..64})
ONE=$(printf '1%.0s' {1..64})
# an operand in no copy: `missing` on stdout, exit 4, nothing aggregated
run_rc "$T/out" "leaf:$L1" "leaf:$ZERO"
[ "$rc" = 4 ] || fail "a missing operand did not exit 4 (exit $rc)"
[ "$(cat "$T/stdout")" = "missing leaf:$ZERO" ] || fail "stdout is not the missing line: $(cat "$T/stdout")"
[ ! -e "$T/out" ] && [ "$(agg_calls)" = 0 ] || fail "a missing operand wrote or aggregated"
grep -q "no source holds leaf:" "$T/stderr" || fail "the refusal of a missing operand does not name it: $(cat "$T/stderr")"
# both operands in no copy: both are named, in order
run_rc "$T/out" "fold:$ONE" "leaf:$ZERO"
[ "$rc" = 4 ] || fail "two missing operands did not exit 4 (exit $rc)"
[ "$(cat "$T/stdout")" = "$(printf 'missing fold:%s\nmissing leaf:%s' "$ONE" "$ZERO")" ] || fail "stdout is not both missing lines: $(cat "$T/stdout")"
[ ! -e "$T/out" ] && [ "$(agg_calls)" = 0 ] || fail "two missing operands wrote or aggregated"
# the left one missing, the right one held: only the left is named
run_rc "$T/out" "leaf:$ZERO" "leaf:$L1"
[ "$rc" = 4 ] && [ "$(cat "$T/stdout")" = "missing leaf:$ZERO" ] || fail "a missing left operand: exit $rc, stdout $(cat "$T/stdout")"
# no read base: a miss is certain too
ENVS=("CZE_ARCHIVE_READ_BASE=")
run_rc "$T/out" "leaf:$L1" "leaf:$ZERO"
[ "$rc" = 4 ] && [ "$(cat "$T/stdout")" = "missing leaf:$ZERO" ] || fail "a missing operand with no read base: exit $rc, stdout $(cat "$T/stdout")"
ENVS=()
# a read base that does not answer 404 leaves the question open: exit 1, no missing line, nothing aggregated
for mode in 500 503 403 timeout; do
  ENVS=("STUB_CURL=$mode")
  run_rc "$T/out" "leaf:$L1" "leaf:$ZERO"
  [ "$rc" = 1 ] || fail "a read base answering '$mode' did not exit 1 (exit $rc)"
  ! grep -q '^missing' "$T/stdout" && [ ! -s "$T/stdout" ] && [ ! -e "$T/out" ] && [ "$(agg_calls)" = 0 ] || fail "a read base answering '$mode' printed, wrote or aggregated: $(cat "$T/stdout")"
  # both operands asked of the read base: still exit 1 and nothing named
  run_rc "$T/out" "leaf:$ZERO" "leaf:$ONE"
  [ "$rc" = 1 ] && [ ! -s "$T/stdout" ] || fail "an operand not known beside one not known gave exit $rc, stdout $(cat "$T/stdout")"
done
ENVS=()
# a wrong-bytes copy and an oversize copy count as missing
ENVS=("STUB_CURL=toobig")
run_rc "$T/out" "leaf:$L1" "leaf:$ZERO"
[ "$rc" = 4 ] && [ "$(cat "$T/stdout")" = "missing leaf:$ZERO" ] || fail "an oversize copy at the read base: exit $rc, stdout $(cat "$T/stdout")"
ENVS=()

# ---- the order of the sources: local archive, then the cache, then the read base -----------------------------------------------------
reset
mkdir -p "$T/state/fold-cache"
put "$T/state/fold-cache" leaf leaf1
put "$T/remote" leaf leaf2
run "$T/out" "leaf:$L1" "leaf:$L2" || { cat "$T/stderr" >&2; fail "the fold failed with one operand in the cache and one at the read base"; }
[ "$(curl_calls)" = 1 ] || fail "curl was called for an operand the cache held: $(grep '^curl' "$T/log")"
url=$(grep '^curl ' "$T/log")
[[ $url == *" $BASE/leaf/${L2:0:2}/$L2" ]] || fail "the read base's address is not <base>/leaf/<sha2>/<sha>: $url"
[[ $url == *"--proto =https"* && $url == *"--proto-redir =https"* ]] || fail "the fetch does not allow https only: $url"
[[ $url == *"--max-filesize 1048576"* ]] || fail "the fetch has no 1 MiB cap: $url"
# a fetched operand is kept in the cache: the next fold needs no fetch
rm -rf "$T/remote"
run "$T/out" "leaf:$L1" "leaf:$L2" || fail "the second fold needed the read base again"
[ "$(curl_calls)" = 0 ] || fail "a fetched operand was not cached"
# a fold operand is asked for under fold/
reset
put "$T/remote" fold acc1; put "$T/archive" leaf leaf1
run "$T/out" "fold:$A1" "leaf:$L1" || { cat "$T/stderr" >&2; fail "the fold failed with a fold operand at the read base"; }
grep -q " $BASE/fold/${A1:0:2}/$A1\$" "$T/log" || fail "a fold operand is not asked for under fold/: $(grep '^curl' "$T/log")"
# the local archive wins over the cache and the read base
reset
mkdir -p "$T/state/fold-cache"
put "$T/archive" leaf leaf1; put "$T/archive" leaf leaf2
mkdir -p "$T/state/fold-cache/leaf/${L1:0:2}"; printf 'other' > "$T/state/fold-cache/leaf/${L1:0:2}/$L1"
run "$T/out" "leaf:$L1" "leaf:$L2" || fail "the fold failed from the local archive"
[ "$(curl_calls)" = 0 ] || fail "curl was called although the local archive held the operands"
! grep -q '^warning' "$T/stderr" || fail "the cache was looked at although the local archive held the operand: $(cat "$T/stderr")"

# ---- a source with the wrong bytes is not trusted ---------------------------------------------------------------------------------------
reset
mkdir -p "$T/archive/leaf/${L1:0:2}" "$T/state/fold-cache/leaf/${L1:0:2}"
printf 'corrupt' > "$T/archive/leaf/${L1:0:2}/$L1"; printf 'corrupt' > "$T/state/fold-cache/leaf/${L1:0:2}/$L1"
put "$T/remote" leaf leaf1; put "$T/archive" leaf leaf2
run "$T/out" "leaf:$L1" "leaf:$L2" || { cat "$T/stderr" >&2; fail "the fold did not fall through corrupt local copies to the read base"; }
grep -q "^operands $L1 $L2\$" "$T/log" || fail "corrupt bytes reached cargo-zisk"
# the read base answers other bytes for the hash: refused, not cached, nothing aggregated
reset
mkdir -p "$T/remote/leaf/${L1:0:2}"; printf 'not the proof' > "$T/remote/leaf/${L1:0:2}/$L1"
put "$T/archive" leaf leaf2
run_rc "$T/out" "leaf:$L1" "leaf:$L2"
[ "$rc" = 4 ] && [ "$(cat "$T/stdout")" = "missing leaf:$L1" ] || fail "bytes that do not match the hash at the read base: exit $rc, stdout $(cat "$T/stdout")"
[ "$(agg_calls)" = 0 ] && [ ! -e "$T/out" ] || fail "a wrong-hash operand was aggregated or written"
[ -z "$(find "$T/state" -type f 2> /dev/null)" ] || fail "a wrong-hash operand was cached: $(find "$T/state" -type f)"
# bytes over 1 MiB are refused even when the hash is right and the server ignores the cap
reset
head -c 1048577 /dev/zero > "$WORK/big"; bigsha=$(sha "$WORK/big")
mkdir -p "$T/remote/leaf/${bigsha:0:2}"; cp "$WORK/big" "$T/remote/leaf/${bigsha:0:2}/$bigsha"
put "$T/archive" leaf leaf2
if run "$T/out" "leaf:$bigsha" "leaf:$L2"; then fail "an operand over 1 MiB was accepted"; fi
[ "$(agg_calls)" = 0 ] || fail "an operand over 1 MiB was aggregated"
# the read base must be https
reset
put "$T/archive" leaf leaf1; put "$T/archive" leaf leaf2
for base in http://archive.example.test/x ftp://archive.example.test/x archive.example.test; do
  ENVS=("CZE_ARCHIVE_READ_BASE=$base")
  if run "$T/out" "leaf:$L1" "leaf:$L2"; then fail "the read base '$base' was accepted"; fi
  grep -q 'must start with https://' "$T/stderr" || fail "the refusal of '$base' is unclear: $(cat "$T/stderr")"
  [ "$(agg_calls)" = 0 ] || fail "a fold ran with the read base '$base'"
done
# no read base at all is fine when the other sources hold the operands
ENVS=("CZE_ARCHIVE_READ_BASE=")
run "$T/out" "leaf:$L1" "leaf:$L2" || fail "the fold needs a read base although the local archive holds the operands"

# ---- the prover lock ---------------------------------------------------------------------------------------------------------------------------
reset
put "$T/archive" leaf leaf1; put "$T/archive" leaf leaf2
# no lock named: refused, unless the caller says so
if env -u CZE_PROVER_LOCK STUB_LOG="$T/log" ZISK_DIR="$T/zisk" CZE_PROVER_STATE="$T/state" CZE_ARCHIVE_DIR="$T/archive" CZE_FOLD_AGG_TOML="$AGG" "$T/prover/fold-one.sh" "${FREE[@]}" "$T/out" "leaf:$L1" "leaf:$L2" > "$T/stdout" 2> "$T/stderr"; then
  fail "a fold ran with no prover lock named"
fi
grep -q 'prover lock' "$T/stderr" || fail "the refusal does not mention the prover lock: $(cat "$T/stderr")"
: > "$T/log"
env -u CZE_PROVER_LOCK STUB_LOG="$T/log" ZISK_DIR="$T/zisk" CZE_PROVER_STATE="$T/state" CZE_ARCHIVE_DIR="$T/archive" CZE_FOLD_AGG_TOML="$AGG" "$T/prover/fold-one.sh" "${FREE[@]}" --no-prover-lock "$T/out" "leaf:$L1" "leaf:$L2" > "$T/stdout" 2> "$T/stderr" || { cat "$T/stderr" >&2; fail "--no-prover-lock did not run the fold"; }
[ "$(agg_calls)" = 1 ] || fail "--no-prover-lock did not aggregate once"
# the flag names the lock file, and the file is created
rm -f "$T/lockflag"
: > "$T/log"
env -u CZE_PROVER_LOCK STUB_LOG="$T/log" ZISK_DIR="$T/zisk" CZE_PROVER_STATE="$T/state" CZE_ARCHIVE_DIR="$T/archive" CZE_FOLD_AGG_TOML="$AGG" "$T/prover/fold-one.sh" "${FREE[@]}" --prover-lock "$T/lockflag" "$T/out" "leaf:$L1" "leaf:$L2" > "$T/stdout" 2> "$T/stderr" || { cat "$T/stderr" >&2; fail "--prover-lock <file> did not run the fold"; }
[ -e "$T/lockflag" ] || fail "--prover-lock did not use the named file"

# a fold waits for a holder of the lock (a leaf job), and runs after it lets go
rm -f "$T/held" "$T/released" "$T/lock"
( exec 9>> "$T/lock"; flock 9; : > "$T/held"; sleep 2; : > "$T/released" ) &
holder=$!
for _ in $(seq 1 50); do [ -e "$T/held" ] && break; sleep 0.1; done
[ -e "$T/held" ] || fail "the test's lock holder did not start"
ENVS=("STUB_HELD=$T/held" "STUB_RELEASED=$T/released")
run "$T/out" "leaf:$L1" "leaf:$L2" || { cat "$T/stderr" "$T/log" >&2; fail "the fold failed behind a lock holder"; }
wait "$holder"
grep -q 'ran while the lock was held' "$T/log" && fail "the fold ran while another process held the lock"
[ -e "$T/released" ] || fail "the holder never let go"
[ "$(agg_calls)" = 1 ] || fail "the fold behind a holder did not aggregate once"
# the lock is let go after the fold: another process takes it at once
flock -n "$T/lock" true || fail "the lock is still held after the fold"
# the lock is let go before the script's own work, and a child the call leaves behind does not keep it
reset
put "$T/archive" leaf leaf1; put "$T/archive" leaf leaf2
ENVS=("STUB_LEAK=1")
run "$T/out" "leaf:$L1" "leaf:$L2" || fail "the fold failed with a lingering child"
flock -n "$T/lock" true || fail "a child left by the aggregate call kept the lock"
if grep -q 'hashed while the lock was held' "$T/log"; then fail "the lock was held after the aggregate call, while the result was hashed"; fi
ENVS=()
# a wait that runs out is a failure, and nothing runs
rm -f "$T/held" "$T/released"
( exec 9>> "$T/lock"; flock 9; : > "$T/held"; sleep 4 ) &
holder=$!
for _ in $(seq 1 50); do [ -e "$T/held" ] && break; sleep 0.1; done
ENVS=("CZE_PROVER_LOCK_WAIT=1")
if run "$T/out" "leaf:$L1" "leaf:$L2"; then fail "the fold ran although the lock was held longer than its wait"; fi
kill "$holder" 2> /dev/null || true; wait "$holder" 2> /dev/null || true
[ "$(agg_calls)" = 0 ] && [ ! -s "$T/stdout" ] && [ ! -e "$T/out" ] || fail "a fold that timed out waiting for the lock ran, printed or wrote"
grep -q 'prover lock' "$T/stderr" || fail "the lock timeout is unclear: $(cat "$T/stderr")"

# ---- failures of the aggregate call ------------------------------------------------------------------------------------------------------------
reset
put "$T/archive" leaf leaf1; put "$T/archive" leaf leaf2
printf 'old result' > "$T/out"
ENVS=("STUB_FAIL=1")
if run "$T/out" "leaf:$L1" "leaf:$L2"; then fail "a failed aggregate call exited 0"; fi
[ ! -s "$T/stdout" ] && [ ! -e "$T/out" ] || fail "a failed aggregate call printed a hash or left an output file (even an old one)"
ENVS=("STUB_FAIL_AFTER=1")
if run "$T/out" "leaf:$L1" "leaf:$L2"; then fail "a call that failed after writing its file exited 0"; fi
[ ! -s "$T/stdout" ] && [ ! -e "$T/out" ] || fail "a call that failed after writing its file printed a hash or left an output"
ENVS=("STUB_EMPTY=1")
if run "$T/out" "leaf:$L1" "leaf:$L2"; then fail "an empty fold proof was accepted"; fi
[ ! -s "$T/stdout" ] && [ ! -e "$T/out" ] || fail "an empty fold proof was printed or left"
ENVS=("STUB_BIG=1")
if run "$T/out" "leaf:$L1" "leaf:$L2"; then fail "a fold proof over 1 MiB was accepted"; fi
[ ! -s "$T/stdout" ] && [ ! -e "$T/out" ] || fail "an oversize fold proof was printed or left"
[ -z "$(find "$T" -name 'out.tmp*')" ] || fail "a partial output file was left"
ENVS=()
run "$T/out" "leaf:$L1" "leaf:$L2" || fail "the fold failed after the failure cases"

# the aggregation file has to be the fold setup's own: set, and laid out as it leaves it
bad_agg() { # bad_agg WHY PATH: refused before anything runs, with a message about the aggregation file
  ENVS=("CZE_FOLD_AGG_TOML=$2")
  if run "$T/out" "leaf:$L1" "leaf:$L2"; then fail "a fold ran with $1"; fi
  [ "$(agg_calls)" = 0 ] && [ ! -e "$T/out" ] || fail "a fold ran or wrote with $1"
  grep -q 'CZE_FOLD_AGG_TOML\|aggregation file' "$T/stderr" || fail "the refusal of $1 is unclear: $(cat "$T/stderr")"
  ENVS=()
}
reset
put "$T/archive" leaf leaf1; put "$T/archive" leaf leaf2
env -u CZE_FOLD_AGG_TOML STUB_LOG="$T/log" ZISK_DIR="$T/zisk" CZE_PROVER_STATE="$T/state" CZE_ARCHIVE_DIR="$T/archive" CZE_PROVER_LOCK="$T/lock" \
  "$T/prover/fold-one.sh" "${FREE[@]}" "$T/out" "leaf:$L1" "leaf:$L2" > "$T/stdout" 2> "$T/stderr" && fail "a fold ran with no CZE_FOLD_AGG_TOML"
grep -q 'CZE_FOLD_AGG_TOML' "$T/stderr" || fail "the refusal of an unset CZE_FOLD_AGG_TOML is unclear: $(cat "$T/stderr")"
mkdir -p "$T/repo-like/fold"; cp "$AGG" "$T/repo-like/fold/ostia_fold.toml"
bad_agg "a toml beside no workspace (like the repository's own)" "$T/repo-like/fold/ostia_fold.toml"
bad_agg "a missing file" "$PROGS/aggregations/nope.toml"
cp "$AGG" "$PROGS/aggregations/other.toml"; bad_agg "another file name" "$PROGS/aggregations/other.toml"
mv "$PROGS/Cargo.toml" "$PROGS/Cargo.toml.off"; bad_agg "no Cargo.toml in the workspace" "$AGG"; mv "$PROGS/Cargo.toml.off" "$PROGS/Cargo.toml"
mv "$PROGS/aggregations/circuits" "$PROGS/aggregations/circuits.off"; bad_agg "no circuits folder" "$AGG"; mv "$PROGS/aggregations/circuits.off" "$PROGS/aggregations/circuits"
mv "$PROGS/target" "$PROGS/target.off"; bad_agg "no guest ELF" "$AGG"; mv "$PROGS/target.off" "$PROGS/target"
run "$T/out" "leaf:$L1" "leaf:$L2" || { cat "$T/stderr" >&2; fail "the fold failed with the setup's layout restored"; }
# no cargo on the calling machine: refused (the CLI runs cargo metadata)
mv "$T/zisk/bin/cargo" "$T/zisk/bin/cargo.off"
mkdir -p "$T/nohome"
ENVS=("HOME=$T/nohome" "PATH=$T/zisk/bin:/usr/bin:/bin:$(dirname "$(command -v flock)")")
if run "$T/out" "leaf:$L1" "leaf:$L2"; then fail "a fold ran with no cargo"; fi
{ [ "$(agg_calls)" = 0 ] && grep -q 'cargo is not installed' "$T/stderr"; } || fail "the refusal of a missing cargo is unclear: $(cat "$T/stderr")"
ENVS=()
mv "$T/zisk/bin/cargo.off" "$T/zisk/bin/cargo"

# old files in the cache are removed
reset
mkdir -p "$T/state/fold-cache/leaf/aa"; printf old > "$T/state/fold-cache/leaf/aa/old"; touch -t 202001010000 "$T/state/fold-cache/leaf/aa/old"
printf fresh > "$T/state/fold-cache/leaf/aa/fresh"
printf young > "$T/state/fold-cache/leaf/aa/young"; touch -t "$(date -d '47 hours ago' +%Y%m%d%H%M 2> /dev/null || date -v-47H +%Y%m%d%H%M)" "$T/state/fold-cache/leaf/aa/young"
printf aged > "$T/state/fold-cache/leaf/aa/aged"; touch -t "$(date -d '49 hours ago' +%Y%m%d%H%M 2> /dev/null || date -v-49H +%Y%m%d%H%M)" "$T/state/fold-cache/leaf/aa/aged"
put "$T/archive" leaf leaf1; put "$T/archive" leaf leaf2
run "$T/out" "leaf:$L1" "leaf:$L2" || fail "the fold failed with an old cache"
[ ! -e "$T/state/fold-cache/leaf/aa/old" ] || fail "an old cache file was kept"
[ -e "$T/state/fold-cache/leaf/aa/fresh" ] || fail "a fresh cache file was removed"
[ -e "$T/state/fold-cache/leaf/aa/young" ] || fail "a cache file under 2 days old was removed"
[ ! -e "$T/state/fold-cache/leaf/aa/aged" ] || fail "a cache file over 2 days old was kept (the README says 2 days)"

echo "fold_one_static: ok"
