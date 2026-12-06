#!/usr/bin/env bash
# The command side of the builder's --fold-cmd contract: one fold of two proofs on the prover, taking the operands by hash.
#
# Usage: fold-one.sh [--prover-lock <file> | --no-prover-lock] --free-a <w,x,y,z> --free-b <w,x,y,z> <out> <a> <b>
# Exit: 0 done; 1 failed, or not known whether an operand exists (a fetch failed in a way a retry can mend: retry); 4 an operand is certainly in
# no copy (in neither local source, and the read base answered 404 or none is set, or its copy is the wrong bytes): `missing <operand>` on
# stdout for each such operand, nothing aggregated, no <out>. Exit 4 is only given when no fetch left the question open.
#   <a>, <b>   leaf:<sha256> or fold:<sha256>; <a> is the left operand (the accumulator of a left chain is a fold:).
#   --free-a, --free-b  the four free inputs of each operand, four decimal u64 comma-separated (fold/SPEC.md section 10: acc_(i-1) for leaf:i,
#              0,0,0,0 for a fold). The caller that knows the window gives them; ZisK refuses a side without exactly four.
#   <out>      where the fold proof is written. Exit 0 only after <out> holds it; stdout is its SHA-256 and nothing else.
#              (On exit 4 stdout holds the `missing` lines instead.)
#
# Each operand is looked for, in this order, in the local archive (CZE_ARCHIVE_DIR, laid out as leaf/<sha2>/<sha> and fold/<sha2>/<sha>), in the
# cache (CZE_FOLD_CACHE, default <state>/fold-cache), and at the archive's read base (CZE_ARCHIVE_READ_BASE, https:// only, the same layout under
# it). Every copy is checked against its hash, at most 1 MiB, and a copy that fails is not used. A fetched operand is kept in the cache.
#
# The aggregate call runs under the prover lock, an flock on the file named by --prover-lock or CZE_PROVER_LOCK (the file the builder's
# --prover-lock names), so that a fold never meets a leaf proof on the one GPU. The lock is held for the call only, one fold per hold.
# A call with no lock named is refused unless --no-prover-lock says the prover is idle.
#
# The caller must not hold the prover lock itself: this script takes it, and a second open of the file waits on its caller. Any leaf-priority
# gate beside the lock file belongs to the caller too: this script does not look at it, and the fetches run before it takes the lock.
#
# Settings: CZE_FOLD_AGG_TOML (required: <programs>/aggregations/ostia_fold.toml in the fold setup's own folder, see fold/README.md),
# CZE_PROVER_LOCK_WAIT (seconds to wait for the lock, default 600), CZE_FOLD_TIMEOUT (default 60 seconds, given to each of the upload, the
# submit and the job wait, so the call can take a few times that), CZE_FOLD_FETCH_TIMEOUT (default 60), CZE_FOLD_CACHE_DAYS (default 2).
set -euo pipefail
# shellcheck disable=SC1091
. "$(dirname "$0")/common.sh"

CAP=1048576
lock=${CZE_PROVER_LOCK:-}
nolock=0
fa='' fb=''
while [ $# -gt 0 ]; do
  case $1 in
    --prover-lock) [ $# -ge 2 ] || fail "--prover-lock needs a file"; lock=$2; shift 2 ;;
    --no-prover-lock) nolock=1; shift ;;
    --free-a) [ $# -ge 2 ] || fail "--free-a needs four values"; fa=$2; shift 2 ;;
    --free-b) [ $# -ge 2 ] || fail "--free-b needs four values"; fb=$2; shift 2 ;;
    --) shift; break ;;
    -*) fail "unknown option $1" ;;
    *) break ;;
  esac
done
[ $# -eq 3 ] || fail "usage: $0 [--prover-lock <file> | --no-prover-lock] --free-a <w,x,y,z> --free-b <w,x,y,z> <out> <leaf:|fold:><sha256> <leaf:|fold:><sha256>"
out=$1 a=$2 b=$3
for op in "$a" "$b"; do
  [[ $op =~ ^(leaf|fold):[0-9a-f]{64}$ ]] || fail "an operand is leaf:<sha256> or fold:<sha256> (64 lowercase hex), not '$op'"
done
# free_ok VALUES: four comma-separated decimal u64.
free_ok() {
  local v max=18446744073709551615
  [[ $1 =~ ^[0-9]+(,[0-9]+){3}$ ]] || return 1
  for v in ${1//,/ }; do
    v=${v#"${v%%[!0]*}"}
    [ ${#v} -le 20 ] || return 1
    # shellcheck disable=SC2071  # equal lengths: the string order is the numeric order
    [ ${#v} -lt 20 ] || [[ ! $v > $max ]] || return 1
  done
}
free_ok "$fa" || fail "--free-a is four decimal u64 values, comma-separated (the operand's free inputs), not '$fa'"
free_ok "$fb" || fail "--free-b is four decimal u64 values, comma-separated (the operand's free inputs), not '$fb'"
if [ "$nolock" = 1 ]; then lock=; elif [ -z "$lock" ]; then
  fail "no prover lock named (--prover-lock <file> or CZE_PROVER_LOCK); a fold outside the lock can hold a leaf proof, --no-prover-lock if the prover is idle"
fi

base=${CZE_ARCHIVE_READ_BASE:-}
[ -z "$base" ] || [[ $base == https://* ]] || fail "CZE_ARCHIVE_READ_BASE must start with https://"
# The CLI resolves the fold on this machine: the toml's grandparent is the guest workspace (cargo metadata, the guest's ELF), and it has to be
# the setup's own folder (prover/fold-setup.sh leaves it at <out>/run-1/programs), so that the circuit is the one the prover was set up with.
agg=${CZE_FOLD_AGG_TOML:-}
[ -n "$agg" ] || fail "CZE_FOLD_AGG_TOML is not set: it is <programs>/aggregations/ostia_fold.toml of the fold setup's folder (fold/README.md)"
progs=$(dirname "$(dirname "$agg")")
[ -f "$agg" ] && [ "$(basename "$agg")" = ostia_fold.toml ] && [ "$(basename "$(dirname "$agg")")" = aggregations ] &&
  [ -f "$progs/Cargo.toml" ] && [ -d "$(dirname "$agg")/circuits" ] && [ -f "$progs/target/elf/riscv64ima-zisk-zkvm-elf/release/zec-reth" ] ||
  fail "the aggregation file $agg is not laid out as the fold setup leaves it: <programs>/aggregations/ostia_fold.toml with <programs>/Cargo.toml, aggregations/circuits and the guest's ELF under target/elf/riscv64ima-zisk-zkvm-elf/release/zec-reth"
agg=$(cd "$(dirname "$agg")" && pwd)/ostia_fold.toml
progs=$(dirname "$(dirname "$agg")")
command -v cargo > /dev/null || fail "cargo is not installed (the aggregate call runs cargo metadata on $progs)"
command -v cargo-zisk > /dev/null || fail "cargo-zisk is not installed (ZISK_DIR=$ZISK_DIR)"
[ -z "$lock" ] || command -v flock > /dev/null || fail "flock is not installed"

cache=${CZE_FOLD_CACHE:-$STATE/fold-cache}
[ ! -d "$cache" ] || find "$cache" -type f -mmin +"$((${CZE_FOLD_CACHE_DAYS:-2} * 1440))" -delete

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
rm -f "$out"

sha() { sha256sum "$1" | cut -d' ' -f1; }
# ok FILE SHA: the file is at most 1 MiB and has this SHA-256.
ok() { [ -f "$1" ] && [ "$(wc -c < "$1" | tr -d ' ')" -le "$CAP" ] && [ "$(sha "$1")" = "$2" ]; }

# get KIND SHA DEST: the operand's bytes in DEST, from the first source whose copy checks. Returns 0 found; 4 certainly in no copy (the read
# base answered 404 or none is set, or gave the wrong bytes); 1 not known (the fetch timed out, did not connect, or answered other than 200/404).
get() {
  local kind=$1 s=$2 dest=$3 rel src code rc=0
  rel=$kind/${s:0:2}/$s
  for src in "${CZE_ARCHIVE_DIR:+$CZE_ARCHIVE_DIR/$rel}" "$cache/$rel"; do
    [ -n "$src" ] && [ -f "$src" ] || continue
    cp "$src" "$dest"
    if ok "$dest" "$s"; then return 0; fi
    echo "warning: $src is not $kind:$s, not used" >&2
  done
  if [ -n "$base" ]; then
    code=$(curl -sS --proto '=https' --proto-redir '=https' --max-filesize "$CAP" --max-time "${CZE_FOLD_FETCH_TIMEOUT:-60}" \
      -o "$dest" -w '%{http_code}' "${base%/}/$rel") || rc=$?
    # 63: a copy over the cap, which is not the operand.
    if [ "$rc" != 0 ] && [ "$rc" != 63 ]; then
      echo "warning: the read base could not be asked for $kind:$s (curl exit $rc, status $code)" >&2
      rm -f "$dest"; return 1
    fi
    if [ "$rc" = 0 ] && [ "$code" = 200 ] && ok "$dest" "$s"; then
      mkdir -p "$cache/$kind/${s:0:2}"
      cp "$dest" "$cache/$rel.tmp.$$" && mv "$cache/$rel.tmp.$$" "$cache/$rel"
      return 0
    fi
    if [ "$rc" = 63 ] || [ "$code" = 200 ] || [ "$code" = 404 ]; then
      echo "warning: the read base gave no valid $kind:$s (status $code)" >&2
    else
      echo "warning: the read base answered status $code for $kind:$s" >&2
      rm -f "$dest"; return 1
    fi
  fi
  rm -f "$dest"
  return 4
}
ra=0 rb=0
get "${a%%:*}" "${a#*:}" "$work/a" || ra=$?
get "${b%%:*}" "${b#*:}" "$work/b" || rb=$?
[ "$ra" != 1 ] && [ "$rb" != 1 ] || fail "could not tell whether every operand exists (a fetch failed); nothing aggregated, retry"
if [ "$ra" = 4 ] || [ "$rb" = 4 ]; then
  [ "$ra" != 4 ] || echo "missing $a"
  [ "$rb" != 4 ] || echo "missing $b"
  echo "no source holds ${a} / ${b} with that hash (the ones named on stdout)" >&2
  exit 4
fi

if [ -n "$lock" ]; then
  exec 9>> "$lock"
  flock -w "${CZE_PROVER_LOCK_WAIT:-600}" 9 || fail "the prover lock ($lock) was not free within ${CZE_PROVER_LOCK_WAIT:-600} s"
fi
# stdout of cargo-zisk goes to stderr: this script's stdout is the hash. It runs as the fold setup does: from <programs>, with the cargo
# target directory unset, so that the guest's ELF is found where the setup left it. fd 9 stays open for it, so that a call that outlives
# this script (killed on a timeout) keeps the lock while it holds the GPU; on the normal path the flock -u below lets it go.
rc=0
( cd "$progs" && exec env -u CARGO_TARGET_DIR -u CARGO_BUILD_TARGET_DIR cargo-zisk remote aggregate -a "$agg" --proof-a "$work/a" --proof-b "$work/b" \
  --free-inputs-a "$fa" --free-inputs-b "$fb" -o "$work/fold" --timeout "${CZE_FOLD_TIMEOUT:-60}" --request-timeout "${CZE_FOLD_TIMEOUT:-60}" ) >&2 || rc=$?
if [ -n "$lock" ]; then flock -u 9; fi
[ "$rc" = 0 ] || fail "cargo-zisk remote aggregate failed (exit $rc)"

[ -s "$work/fold" ] || fail "the aggregate call left no fold proof"
[ "$(wc -c < "$work/fold" | tr -d ' ')" -le "$CAP" ] || fail "the fold proof is over 1 MiB"
result=$(sha "$work/fold")
mkdir -p "$(dirname "$out")"
cp "$work/fold" "$out.tmp.$$" && mv "$out.tmp.$$" "$out"
printf '%s\n' "$result"
