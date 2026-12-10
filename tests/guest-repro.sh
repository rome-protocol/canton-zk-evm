#!/usr/bin/env bash
# prover/build-guest.sh builds the guest in one fixed folder (/tmp/cze-guest-build), so that the
# folder the sources came from does not change the ELF and the programVK. ZisK is not available
# here, so this test runs the real script against stand-ins for cargo-zisk, cargo-zisk-dev and
# cargo. The stand-in cargo-zisk writes an "ELF" that holds what a real build leaves in it: the
# paths in a panic message, remapped by the --remap-path-prefix flags it was given the way rustc
# does, and a hash of the absolute path it was run in, which is what cargo does with a path
# dependency and which the flags do not change. The stand-in program-setup takes its key from that
# ELF. So this shows that the script copies the sources into the fixed folder, builds there with
# fixed CARGO_HOME and CARGO_TARGET_DIR, passes the flags, and refuses an ELF that holds a build
# path. It does not show that a real ZisK build gives the same ELF from two folders: that was shown
# on real ZisK on 2026-10-04 (guest/README.md).
set -euo pipefail
HERE=$(cd "$(dirname "$0")/.." && pwd)
fail() { echo "FAIL: $*" >&2; exit 1; }
WORK=$(mktemp -d); trap 'rm -rf "$WORK"' EXIT

# write_lock FILE [mldsa-version] [libcrux-ml-dsa-version]: a lock with the packages the ML-DSA lock check reads.
# The guest's lock holds libcrux-sha3 as the vendored copy (a path package: no source, no checksum); the other locks hold the crates.io crate.
write_lock() {
  local sha3_checksum='checksum = "90b0cf80f6519037036d7a6ccfb9e0e38364584f185c03ee53a09f593578fa32"'
  case $1 in *stateless-validator-reth*) sha3_checksum='dependencies = []' ;; esac
  printf '%s\n' '# lock' '' '[[package]]' 'name = "libcrux-ml-dsa"' "version = \"${3:-0.0.12}\"" 'source = "registry+https://github.com/rust-lang/crates.io-index"' \
    'checksum = "dd80cac96e7f4a231afcb3369332c3f0718dfba76cf03312506f4388c9de91fa"' '' '[[package]]' 'name = "libcrux-sha3"' 'version = "0.0.12"' \
    "$sha3_checksum" '' '[[package]]' 'name = "ostia-mldsa"' "version = \"${2:-0.1.0}\"" > "$1"
}

# make_tree DIR: a small copy of the repository with what build-guest.sh needs, and the stand-ins.
make_tree() {
  local d=$1 zisk=$1/zisk
  mkdir -p "$d/prover" "$d/guest/bin/guests/stateless-validator-reth/src" "$d/guest/rules/src" "$d/guest/rules/target" \
    "$d/guest/bin/guests/stateless-validator-reth/target" "$d/network" "$zisk/bin" "$zisk/provingKey/zisk"
  cp "$HERE"/prover/*.sh "$d/prover/"; cp "$HERE/PINS" "$d/"
  mkdir -p "$d/guest/mldsa" "$d/node"
  write_lock "$d/guest/mldsa/Cargo.lock"; write_lock "$d/node/Cargo.lock"; write_lock "$d/guest/bin/guests/stateless-validator-reth/Cargo.lock"
  echo "[workspace]" > "$d/guest/Cargo.toml"
  echo "fn main() {}" > "$d/guest/bin/guests/stateless-validator-reth/src/main.rs"
  echo "pub fn rules() {}" > "$d/guest/rules/src/lib.rs"
  echo '{"config":{}}' > "$d/network/genesis.json"
  echo "stale build output" > "$d/guest/rules/target/stale"
  echo "stale build output" > "$d/guest/bin/guests/stateless-validator-reth/target/stale"
  echo '{"name":"zisk"}' > "$zisk/provingKey/pilout.globalInfo.json"
  mkdir -p "$zisk/provingKey/zisk/vadcop_final"
  echo '["1","2","3","4"]' > "$zisk/provingKey/zisk/vadcop_final/vadcop_final.verkey.json"

  cat > "$zisk/bin/cargo-zisk" <<'STUB'
#!/usr/bin/env bash
# Records what the build was given and writes the ELF a real build would, remapped by the flags.
set -euo pipefail
{ echo "RUSTFLAGS=${RUSTFLAGS-<unset>}"; env | grep -E '^(CARGO_ENCODED_RUSTFLAGS|CARGO_BUILD_RUSTFLAGS|CARGO_TARGET_[A-Z0-9_]*RUSTFLAGS|CARGO_PROFILE_[A-Z0-9_]*)=' || true; } > "$STUB_LOG"
remap() { # remap PATH: the last matching --remap-path-prefix wins
  local p=$1 out=$1 f from to
  for f in ${RUSTFLAGS-}; do
    case $f in --remap-path-prefix=*) from=${f#--remap-path-prefix=}; to=${from#*=}; from=${from%%=*}
      [[ $p == "$from"* ]] && out=$to${p#"$from"} ;; esac
  done
  printf '%s' "$out"
}
[ -z "${STUB_TOUCH_LOCK:-}" ] || echo "# changed" >> Cargo.lock
out=$CARGO_TARGET_DIR/elf/riscv64ima-zisk-zkvm-elf/release
mkdir -p "$out"
{ printf 'panicked at %s\n' "$(remap "$PWD/src/main.rs")"
  printf 'panicked at %s\n' "$(remap "${CARGO_HOME:-$HOME/.cargo}/registry/src/index.crates.io-1/alloy-1.0.0/src/lib.rs")"
  # what cargo does with a path dependency: the absolute path goes into the metadata hash
  printf 'metadata %s\n' "$(printf '%s %s %s' "$PWD" "${CARGO_HOME-}" "$CARGO_TARGET_DIR" | sha256sum | cut -c1-16)"
  # what the build was run on, to show the copy is the source and nothing stale came with it
  printf 'main %s\n' "$(sha256sum < src/main.rs | cut -c1-16)"
  printf 'genesis %s\n' "$(sha256sum < ../../../../network/genesis.json | cut -c1-16)"
  printf '%s\n' "${STUB_EXTRA:-}"; } > "$out/zec-reth"
{ pwd; echo "CARGO_HOME=$CARGO_HOME"; echo "CARGO_TARGET_DIR=$CARGO_TARGET_DIR"; ls ../../../rules 2>&1 || true; ls ../../../rules/target 2>&1 || true; ls target 2>&1 || true; } > "$STUB_LOG.run"
STUB
  cat > "$zisk/bin/cargo-zisk-dev" <<'STUB'
#!/usr/bin/env bash
# program-setup -e ELF -o DIR: the key is four u64 taken from the ELF's SHA-256.
set -euo pipefail
elf=$3; out=$5
sha256sum "$elf" | cut -c1-64 | xxd -r -p > "$out/x.verkey.bin"
STUB
  # the stand-in cargo prints a hash of the genesis file that sits next to the rules crate it is given (guest/rules/Cargo.toml, genesis in network/),
  # so a rulesHash taken from the repository's genesis in place of the copied one would show
  cat > "$zisk/bin/cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
m=""
while [ $# -gt 0 ]; do [ "$1" = --manifest-path ] && m=$2; shift; done
g="$(dirname "$m")/../../network/genesis.json"
# a genesis with a bad ostiaMlDsa: the real rules-hash exits non-zero
if grep -q BAD_MLDSA "$g"; then echo "rules-hash: missing field perWord" >&2; exit 1; fi
sha256sum < "$g" | cut -c1-64
STUB
  chmod +x "$zisk"/bin/*
}

# run_build DIR [VAR=value ...]: runs build-guest.sh in DIR with a clean HOME; prints its output.
run_build() {
  local d=$1; shift
  mkdir -p "$d/home/.cargo"
  env -i PATH=/usr/bin:/bin:/opt/homebrew/bin:/usr/local/bin:"$(dirname "$(command -v xxd)")":"$(dirname "$(command -v sha256sum)")" \
    HOME="$d/home" ZISK_DIR="$d/zisk" CZE_PROVER_STATE="$d/state" STUB_LOG="$d/stub.log" "$@" \
    "$d/prover/build-guest.sh" 2>&1
}
vk() { grep '^programVK=' <<<"$1" | cut -d= -f2; }

FIXED=/tmp/cze-guest-build
make_tree "$WORK/a one"; make_tree "$WORK/b"
# 1. a source folder with a space in its name is fine, because the build does not run there.
make_tree "$WORK/a"
out_a=$(run_build "$WORK/a") || fail "build in folder a failed: $out_a"
out_b=$(run_build "$WORK/b") || fail "build in folder b failed: $out_b"
mkdir -p "$WORK/home-s"; cp -R "$WORK/a one/zisk" "$WORK/zisk-s"
out_s=$(run_build "$WORK/a one" HOME="$WORK/home-s" ZISK_DIR="$WORK/zisk-s") || fail "build from a source folder with a space failed: $out_s"
# 2. three different source folders, one ELF and one key, because the build runs in the fixed folder.
[ -n "$(vk "$out_a")" ] || fail "no programVK printed"
for o in "$out_b" "$out_s"; do
  [ "$(vk "$out_a")" = "$(vk "$o")" ] || fail "programVK depends on the source folder"
  [ "$(grep '^elf_sha256=' <<<"$out_a")" = "$(grep '^elf_sha256=' <<<"$o")" ] || fail "the ELF depends on the source folder"
done
# and the stand-in does see the difference when it runs in two different folders (the test can fail).
direct() { # runs the stand-in cargo-zisk in a given folder, without build-guest.sh
  local d=$1
  mkdir -p "$d/x/y/z/w"; echo "fn main() {}" > "$d/x/y/z/w/main.rs"
  ( cd "$d/x/y/z/w" && mkdir -p src ../../../../network && cp main.rs src/main.rs && echo '{"config":{}}' > ../../../../network/genesis.json \
    && env -i PATH="$PATH" HOME="$d/home" CARGO_TARGET_DIR="$d/t" CARGO_HOME="$d/h" STUB_LOG="$d/direct.log" "$d/zisk/bin/cargo-zisk" build --release \
    && sha256sum "$d/t/elf/riscv64ima-zisk-zkvm-elf/release/zec-reth" | cut -c1-64 )
}
[ "$(direct "$WORK/a")" != "$(direct "$WORK/b")" ] || fail "the stand-in does not depend on the folder it runs in, so the check above shows nothing"

# 3. the build ran in the fixed folder, on a copy of the sources, with CARGO_HOME and CARGO_TARGET_DIR inside it.
run_log=$(cat "$WORK/a one/stub.log.run")
grep -qx "$FIXED/src/guest/bin/guests/stateless-validator-reth" <<<"$run_log" || fail "the build did not run in the fixed folder: $run_log"
grep -qx "CARGO_HOME=$FIXED/cargo-home" <<<"$run_log" || fail "CARGO_HOME is not fixed: $run_log"
grep -qx "CARGO_TARGET_DIR=$FIXED/target" <<<"$run_log" || fail "CARGO_TARGET_DIR is not fixed: $run_log"
grep -q '^src$' <<<"$run_log" || fail "the rules crate was not copied next to the guest: $run_log"
! grep -q stale <<<"$run_log" || fail "build output of the source folder was copied into the build folder: $run_log"
# the folder is emptied each time: something left there by an earlier build is gone.
mkdir -p "$FIXED/left-over"; touch "$FIXED/left-over/x"
out=$(run_build "$WORK/a") || fail "rebuild failed: $out"
[ ! -e "$FIXED/left-over" ] || fail "the build folder was not emptied"
[ "$(vk "$out")" = "$(vk "$out_a")" ] || fail "programVK changed on a rebuild"
# a change in a source file changes the ELF, so the copy is of the current sources.
echo "fn main() { println!(); }" > "$WORK/a/guest/bin/guests/stateless-validator-reth/src/main.rs"
out=$(run_build "$WORK/a") || fail "build after an edit failed: $out"
[ "$(vk "$out")" != "$(vk "$out_a")" ] || fail "the build did not use the edited source"
echo "fn main() {}" > "$WORK/a/guest/bin/guests/stateless-validator-reth/src/main.rs"
# a build that changes Cargo.lock is refused.
out=$(run_build "$WORK/a" STUB_TOUCH_LOCK=1 || true)
grep -q 'Cargo.lock' <<<"$out" || fail "a build that changed Cargo.lock was accepted: $out"
! grep -q '^programVK=' <<<"$out" || fail "a programVK was printed after Cargo.lock changed"

# 4. a different user's settings do not reach the build, and the paths are remapped.
out=$(run_build "$WORK/a" RUSTFLAGS="-C target-cpu=native" CARGO_ENCODED_RUSTFLAGS="-Cfoo" CARGO_BUILD_RUSTFLAGS="-Cbar" \
  CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-Cbaz" CARGO_PROFILE_RELEASE_DEBUG=2 CARGO_TARGET_DIR=/elsewhere CARGO_HOME=/elsewhere/cargo) \
  || fail "build with a poisoned environment failed: $out"
[ "$(vk "$out")" = "$(vk "$out_a")" ] || fail "programVK changed with the caller's environment"
log=$(cat "$WORK/a/stub.log")
for bad in target-cpu CARGO_ENCODED CARGO_BUILD_RUSTFLAGS CARGO_TARGET_X86 CARGO_PROFILE elsewhere; do
  ! grep -q -- "$bad" <<<"$log" || fail "the build still saw $bad"
done
grep -q -- "--remap-path-prefix=$FIXED/src=/build/src" <<<"$log" || fail "the source copy is not remapped"
grep -q -- "--remap-path-prefix=$FIXED/cargo-home=/build/cargo" <<<"$log" || fail "CARGO_HOME is not remapped"
grep -q -- "--remap-path-prefix=$FIXED/target=/build/target" <<<"$log" || fail "the target folder is not remapped"

# 5. an ELF that still holds a build path is not reported.
for leak in "built in $FIXED/left" "built in $WORK/a/home/leftover" "built in $WORK/a/guest"; do
  out=$(run_build "$WORK/a" STUB_EXTRA="$leak" || true)
  grep -q 'build path' <<<"$out" || fail "an ELF with a build path was accepted ($leak): $out"
  ! grep -q '^programVK=' <<<"$out" || fail "a programVK was printed for an ELF with a build path ($leak)"
done
# 6. a genesis path: the build uses that file in place of network/genesis.json, so another genesis gives another ELF and key;
#    naming the repository's own file gives the default build; a missing file or one without a chain config is refused.
echo '{"config":{"osakaTime":1800000000}}' > "$WORK/later.json"
run_with() { local d=$1; shift; env -i PATH="$PATH" HOME="$d/home" ZISK_DIR="$d/zisk" CZE_PROVER_STATE="$d/state" STUB_LOG="$d/stub.log" "$d/prover/build-guest.sh" "$@" 2>&1; }
out_l=$(run_with "$WORK/a" "$WORK/later.json") || fail "build with a genesis path failed: $out_l"
[ "$(vk "$out_l")" != "$(vk "$out_a")" ] || fail "another genesis gave the same programVK"
out_l2=$(run_with "$WORK/a" "$WORK/later.json") || fail "the second build with a genesis path failed: $out_l2"
[ "$(vk "$out_l2")" = "$(vk "$out_l")" ] || fail "two builds from the same other genesis gave different programVKs"
rules() { grep '^rulesHash=' <<<"$1" | cut -d= -f2; }
[ -n "$(rules "$out_l")" ] || fail "no rulesHash was printed for another genesis"
[ "$(rules "$out_l")" != "$(rules "$out_a")" ] || fail "the rulesHash of another genesis is the default's: it was not taken from the genesis that was built"
[ "$(rules "$out_l2")" = "$(rules "$out_l")" ] || fail "two builds from the same other genesis gave different rulesHashes"
out_d=$(run_with "$WORK/a" "$WORK/a/network/genesis.json") || fail "build with the repository's genesis path failed: $out_d"
[ "$(vk "$out_d")" = "$(vk "$out_a")" ] || fail "naming the default genesis changed the programVK"
[ "$(rules "$out_d")" = "$(rules "$out_a")" ] || fail "naming the default genesis changed the rulesHash"
out=$(run_with "$WORK/a" "$WORK/missing.json" || true)
grep -q 'does not exist' <<<"$out" || fail "a missing genesis file was accepted: $out"
echo '{"alloc":{}}' > "$WORK/noconfig.json"
out=$(run_with "$WORK/a" "$WORK/noconfig.json" || true)
grep -q 'no chain config' <<<"$out" || fail "a genesis without a config was accepted: $out"
! grep -q '^programVK=' <<<"$out" || fail "a programVK was printed for a bad genesis"
# 7. a bad ostiaMlDsa stops the build before any programVK is printed (rules-hash fails; a failing command
#    inside echo's arguments would not stop the script).
echo '{"config":{"ostiaMlDsa":"BAD_MLDSA"}}' > "$WORK/badmldsa.json"
rc=0; out=$(run_with "$WORK/a" "$WORK/badmldsa.json") || rc=$?
[ "$rc" -ne 0 ] || fail "a genesis with a bad ostiaMlDsa was built: $out"
grep -q 'rules-hash' <<<"$out" || fail "no reason given for the stop: $out"
! grep -q '^programVK=' <<<"$out" || fail "a programVK was printed for a bad ostiaMlDsa"
! grep -q '^rulesHash=' <<<"$out" || fail "an empty rulesHash was printed for a bad ostiaMlDsa"
# 8. a lock that holds the stand-in crate (ostia-mldsa 0.0.0) is refused before anything is built.
L=$WORK/a/guest/bin/guests/stateless-validator-reth/Cargo.lock
cp "$L" "$WORK/lock.good"
rm -f "$WORK/a/stub.log" "$WORK/a/stub.log.run"
write_lock "$L" 0.0.0
rc=0; out=$(run_build "$WORK/a") || rc=$?
[ "$rc" -ne 0 ] || fail "a guest lock with the stand-in ostia-mldsa 0.0.0 was built: $out"
grep -q 'stand-in ostia-mldsa 0.0.0' <<<"$out" || fail "no reason given for refusing the stand-in: $out"
grep -q 'lock files do not hold the ML-DSA crate' <<<"$out" || fail "the build script did not stop with its own message: $out"
! grep -q '^programVK=' <<<"$out" || fail "a programVK was printed for a lock with the stand-in"
[ ! -e "$WORK/a/stub.log" ] || fail "the build started although the lock holds the stand-in"
# 9. libcrux-* packages that differ from the crate's own lock (a version, in the guest's lock or the node's) are refused.
write_lock "$L" 0.1.0 0.0.13
rc=0; out=$(run_build "$WORK/a") || rc=$?
[ "$rc" -ne 0 ] || fail "a guest lock with another libcrux-ml-dsa version was built: $out"
grep -q 'libcrux-ml-dsa 0.0.13' <<<"$out" || fail "no reason given for the libcrux difference: $out"
cp "$WORK/lock.good" "$L"
write_lock "$WORK/a/node/Cargo.lock" 0.1.0 0.0.13
rc=0; out=$(run_build "$WORK/a") || rc=$?
[ "$rc" -ne 0 ] || fail "a node lock with another libcrux-ml-dsa version was built: $out"
grep -q 'node/Cargo.lock has libcrux-ml-dsa 0.0.13' <<<"$out" || fail "no reason given for the node lock difference: $out"
[ ! -e "$WORK/a/stub.log" ] || fail "the build started with a differing lock"
# a lock with no ostia-mldsa at all is refused too, and the good locks build again.
write_lock "$WORK/a/node/Cargo.lock"
grep -v '^name = "ostia-mldsa"' "$L" > "$L.x" && mv "$L.x" "$L"
rc=0; out=$(run_build "$WORK/a") || rc=$?
[ "$rc" -ne 0 ] || fail "a guest lock without ostia-mldsa was built: $out"
cp "$WORK/lock.good" "$L"
out=$(run_build "$WORK/a") || fail "the good locks were refused: $out"
[ -n "$(vk "$out")" ] || fail "no programVK after the lock checks"
# a libcrux-* package with the crate's version and another checksum, or one the crate's lock does not list, is refused too (the lock check script on its own).
CHECK=$WORK/a/prover/check-mldsa-lock.sh; G=$WORK/a/guest/mldsa/Cargo.lock
sed 's/dd80cac96e7f/ffffffffffff/' "$L" > "$WORK/lock.badsum"
rc=0; out=$("$CHECK" "$WORK/lock.badsum" "$G" "$WORK/a/node/Cargo.lock" 2>&1) || rc=$?
[ "$rc" -ne 0 ] || fail "a guest lock with another libcrux-ml-dsa checksum passed the lock check: $out"
grep -q 'libcrux-ml-dsa 0.0.12 (ffffffffffff' <<<"$out" || fail "no reason given for the checksum difference: $out"
# the guest's lock with libcrux-sha3 from crates.io (the routing off) is refused: the guest must hold the vendored copy.
sed 's/^dependencies = \[\]$/checksum = "90b0cf80f6519037036d7a6ccfb9e0e38364584f185c03ee53a09f593578fa32"/' "$L" > "$WORK/lock.cratesio"
rc=0; out=$("$CHECK" "$WORK/lock.cratesio" "$G" "$WORK/a/node/Cargo.lock" 2>&1) || rc=$?
[ "$rc" -ne 0 ] || fail "a guest lock with the crates.io libcrux-sha3 passed the lock check: $out"
grep -q 'must hold the vendored copy' <<<"$out" || fail "no reason given for the crates.io libcrux-sha3: $out"
{ cat "$L"; printf '\n%s\n' '[[package]]' 'name = "libcrux-extra"' 'version = "0.0.1"' 'checksum = "00"'; } > "$WORK/lock.extra"
rc=0; out=$("$CHECK" "$WORK/lock.extra" "$G" "$WORK/a/node/Cargo.lock" 2>&1) || rc=$?
[ "$rc" -ne 0 ] || fail "a guest lock with an extra libcrux-* package passed the lock check: $out"
grep -q 'lists libcrux-extra, which the crate' <<<"$out" || fail "no reason given for the extra package: $out"
# 10. the lock check script on its own: the real locks of this repository agree.
if [ -f "$HERE/guest/mldsa/Cargo.lock" ] && [ -f "$HERE/node/Cargo.lock" ]; then
  "$HERE/prover/check-mldsa-lock.sh" "$HERE/guest/bin/guests/stateless-validator-reth/Cargo.lock" "$HERE/guest/mldsa/Cargo.lock" "$HERE/node/Cargo.lock" \
    || fail "the locks of this repository disagree about the ML-DSA crate"
fi
echo "guest reproducibility checks passed"
