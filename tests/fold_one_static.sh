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
mkdir -p "$T/prover" "$T/fold" "$T/zisk/bin" "$T/archive" "$T/remote" "$T/state"
cp "$HERE/prover/common.sh" "$HERE/prover/fold-one.sh" "$T/prover/"; cp "$HERE/PINS" "$T/"; cp "$HERE/fold/ostia_fold.toml" "$T/fold/"
cat > "$T/zisk/bin/cargo-zisk" << 'STUB'
#!/usr/bin/env bash
# remote aggregate -a <toml> --proof-a <file> --proof-b <file> -o <file> --timeout <s>: records the call and the operands' hashes, writes a
# fold stand-in that depends on both, and prints noise on stdout.
set -euo pipefail
echo "cargo-zisk $*" >> "$STUB_LOG"
[ "${1:-}" = remote ] && [ "${2:-}" = aggregate ] || exit 0
out=; a=; b=; shift 2
while [ $# -gt 0 ]; do case "$1" in -o) out=$2; shift ;; --proof-a) a=$2; shift ;; --proof-b) b=$2; shift ;; esac; shift; done
echo "operands $(sha256sum "$a" | cut -d' ' -f1) $(sha256sum "$b" | cut -d' ' -f1)" >> "$STUB_LOG"
if [ -n "${STUB_HELD:-}" ] && [ -e "$STUB_HELD" ] && [ ! -e "${STUB_RELEASED:?}" ]; then echo "ran while the lock was held" >> "$STUB_LOG"; exit 3; fi
echo "Proving recurser noise on stdout"
[ -z "${STUB_FAIL:-}" ] || exit 1
if [ -n "${STUB_EMPTY:-}" ]; then : > "$out"; exit 0; fi
if [ -n "${STUB_BIG:-}" ]; then head -c 1048577 /dev/zero > "$out"; exit 0; fi
{ echo "fold of"; cat "$a" "$b"; } > "$out"
STUB
cat > "$T/zisk/bin/curl" << 'STUB'
#!/usr/bin/env bash
# Serves $FAKE_REMOTE/<path after $FAKE_BASE>; records every call. Like a server that ignores --max-filesize.
set -euo pipefail
echo "curl $*" >> "$STUB_LOG"
out=; url=
while [ $# -gt 0 ]; do case "$1" in -o) out=$2; shift ;; --proto | --proto-redir | --max-filesize | --max-time) shift ;; -*) ;; *) url=$1 ;; esac; shift; done
f=$FAKE_REMOTE/${url#"$FAKE_BASE"/}
[ -f "$f" ] || exit 22
cp "$f" "$out"
STUB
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
    FAKE_REMOTE="$T/remote" FAKE_BASE="$BASE" CZE_PROVER_LOCK="$T/lock" "${ENVS[@]}" "$T/prover/fold-one.sh" "$@" > "$T/stdout" 2> "$T/stderr"
}
ENVS=()
reset() { rm -rf "$T/archive" "$T/remote" "$T/state" "$T/out"*; mkdir -p "$T/archive" "$T/remote" "$T/state"; ENVS=(); }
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
[[ $call == *" -a $T/fold/ostia_fold.toml "* ]] || fail "the aggregate call does not name the fold's aggregation file: $call"
[[ $call == *"--proof-a "* && $call == *"--proof-b "* && $call == *" -o "* && $call == *"--timeout "* ]] || fail "the aggregate call lacks a flag: $call"
grep -q "^operands $A1 $L1\$" "$T/log" || fail "the operands reached cargo-zisk in the wrong order or with other bytes: $(grep operands "$T/log")"
[ "$(wc -l < "$T/stdout" | tr -d ' ')" = 1 ] || fail "stdout is not one line: $(cat "$T/stdout")"
[ "$(cat "$T/stdout")" = "$(sha "$T/out")" ] || fail "the printed hash is not the SHA-256 of the output file"
[[ $(cat "$T/stdout") =~ ^[0-9a-f]{64}$ ]] || fail "the printed line is not 64 lowercase hex characters"
[ "$(cat "$T/out")" = "$(printf 'fold of\nfold accumulator bytesleaf one bytes')" ] || fail "the output file is not the aggregate's result"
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
if run "$T/out" "leaf:$L1" "leaf:$(printf '0%.0s' {1..64})"; then fail "a missing operand was accepted"; fi
[ ! -s "$T/stdout" ] && [ ! -e "$T/out" ] && [ "$(agg_calls)" = 0 ] || fail "a missing operand printed, wrote or aggregated"
grep -q "no source holds leaf:" "$T/stderr" || fail "the refusal of a missing operand does not name it: $(cat "$T/stderr")"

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
printf 'other' > "$T/state/fold-cache-decoy"
run "$T/out" "leaf:$L1" "leaf:$L2" || fail "the fold failed from the local archive"
[ "$(curl_calls)" = 0 ] || fail "curl was called although the local archive held the operands"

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
if run "$T/out" "leaf:$L1" "leaf:$L2"; then fail "bytes that do not match the hash were accepted from the read base"; fi
[ "$(agg_calls)" = 0 ] && [ ! -e "$T/out" ] && [ ! -s "$T/stdout" ] || fail "a wrong-hash operand was aggregated, written or printed"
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
if env -u CZE_PROVER_LOCK STUB_LOG="$T/log" ZISK_DIR="$T/zisk" CZE_PROVER_STATE="$T/state" CZE_ARCHIVE_DIR="$T/archive" "$T/prover/fold-one.sh" "$T/out" "leaf:$L1" "leaf:$L2" > "$T/stdout" 2> "$T/stderr"; then
  fail "a fold ran with no prover lock named"
fi
grep -q 'prover lock' "$T/stderr" || fail "the refusal does not mention the prover lock: $(cat "$T/stderr")"
: > "$T/log"
env -u CZE_PROVER_LOCK STUB_LOG="$T/log" ZISK_DIR="$T/zisk" CZE_PROVER_STATE="$T/state" CZE_ARCHIVE_DIR="$T/archive" "$T/prover/fold-one.sh" --no-prover-lock "$T/out" "leaf:$L1" "leaf:$L2" > "$T/stdout" 2> "$T/stderr" || { cat "$T/stderr" >&2; fail "--no-prover-lock did not run the fold"; }
[ "$(agg_calls)" = 1 ] || fail "--no-prover-lock did not aggregate once"
# the flag names the lock file, and the file is created
rm -f "$T/lockflag"
: > "$T/log"
env -u CZE_PROVER_LOCK STUB_LOG="$T/log" ZISK_DIR="$T/zisk" CZE_PROVER_STATE="$T/state" CZE_ARCHIVE_DIR="$T/archive" "$T/prover/fold-one.sh" --prover-lock "$T/lockflag" "$T/out" "leaf:$L1" "leaf:$L2" > "$T/stdout" 2> "$T/stderr" || { cat "$T/stderr" >&2; fail "--prover-lock <file> did not run the fold"; }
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
ENVS=("STUB_EMPTY=1")
if run "$T/out" "leaf:$L1" "leaf:$L2"; then fail "an empty fold proof was accepted"; fi
[ ! -s "$T/stdout" ] && [ ! -e "$T/out" ] || fail "an empty fold proof was printed or left"
ENVS=("STUB_BIG=1")
if run "$T/out" "leaf:$L1" "leaf:$L2"; then fail "a fold proof over 1 MiB was accepted"; fi
[ ! -s "$T/stdout" ] && [ ! -e "$T/out" ] || fail "an oversize fold proof was printed or left"
[ -z "$(find "$T" -name 'out.tmp*')" ] || fail "a partial output file was left"
ENVS=()
run "$T/out" "leaf:$L1" "leaf:$L2" || fail "the fold failed after the failure cases"

# an unusable aggregation file is refused before anything runs
mv "$T/fold/ostia_fold.toml" "$T/fold/ostia_fold.toml.off"
if run "$T/out" "leaf:$L1" "leaf:$L2"; then fail "a fold ran with no aggregation file"; fi
[ "$(agg_calls)" = 0 ] || fail "a fold ran with no aggregation file"
grep -q 'aggregation file' "$T/stderr" || fail "the refusal of a missing aggregation file is unclear: $(cat "$T/stderr")"
mv "$T/fold/ostia_fold.toml.off" "$T/fold/ostia_fold.toml"

# old files in the cache are removed
reset
mkdir -p "$T/state/fold-cache/leaf/aa"; printf old > "$T/state/fold-cache/leaf/aa/old"; touch -t 202001010000 "$T/state/fold-cache/leaf/aa/old"
printf fresh > "$T/state/fold-cache/leaf/aa/fresh"
put "$T/archive" leaf leaf1; put "$T/archive" leaf leaf2
run "$T/out" "leaf:$L1" "leaf:$L2" || fail "the fold failed with an old cache"
[ ! -e "$T/state/fold-cache/leaf/aa/old" ] || fail "an old cache file was kept"
[ -e "$T/state/fold-cache/leaf/aa/fresh" ] || fail "a fresh cache file was removed"

echo "fold_one_static: ok"
