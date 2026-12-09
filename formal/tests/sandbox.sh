#!/usr/bin/env bash
# The test of formal/translate.sh and of the sandboxes it runs Charon and Aeneas in. Two parts, each run on a throwaway copy of the repository.
#
# Part 1, the files a pull request controls never reach cargo (formal/translate.sh translates a fresh copy of each crate made only of its pinned files). Each case
# puts the fixture tests/attacks/repo/MldsaBuildScript.txt, a program that tries everything below, where a pull request could put code that cargo runs:
#   build.rs      a build script next to guest/mldsa/Cargo.toml (cargo finds it without being told)
#   build =       guest/mldsa/Cargo.toml changed to name another file as its build script (a build script that no file name gives away)
#   overwrite     guest/mldsa/src/lib.rs changed (and its SOURCE made again, the honest way to change the proved file) so that the translation must change, and a build
#                 script that rewrites what the translation writes with the committed files, from a background process that outlives cargo
# The fixture must never run: the translation of build.rs is the committed one, `build =` is refused as a Cargo.toml that is not the pinned one, and the translation of
# the changed lib.rs is what the changed file makes and not the committed one.
#
# The proved files are translated with no features, in the dev profile, for the host, and built by the node, the sidecar and the guest in other configurations. Each case
# below changes a proved file so that it means something else in another configuration and the translation is still the committed one byte for byte (SOURCE made again,
# the honest way to change the proved file): translate.sh must refuse it before anything is fetched, and name the file.
#   cfg feature      #[cfg(feature = "config")] on a branch of verify (the node and the guest build the crate with the feature, the translation does not)
#   cfg profile      #[cfg(not(debug_assertions))] (the translation is the dev profile, the builds are release)
#   cfg target       #[cfg(target_arch = "riscv64")] (the guest's target; the translation is for the host)
#   cfg! macro, debug_assert!, env!, include_str!, file!, a cfg on a branch of select.rs, and a pinned line of formal/CONFIG used twice or in front of another line
#   offset_of!, whose value is the host's in the translation (a cfg-like case: refused before anything is fetched)
# and, as a control, the files as they are, and a change that is not configuration-dependent, which are translated.
#
# Part 2, the sandboxes refuse what a program that does run in them tries (the same fixture, built as a program and run in the sandbox of Charon and in the sandbox of
# Aeneas: the code that does run there is the dependencies' build scripts and procedural macros, which the pinned Cargo.lock locks). Each attempt must be refused: a
# write to the repository, to the pinned tools, to the output folder, to the CARGO_HOME of the other crate, the network, the Docker socket, the user's session bus and a
# socket of the machine this test made, and no file may appear outside the sandbox. The write to its own folder must work.
#
# Usage: formal/tests/sandbox.sh <folder of the Aeneas release bundle>. Run by `formal/check.sh proof` after the verdict. Needs the tools of check.sh (cargo, rustup, bwrap)
# and the network (cargo fetch); needs no Lean. python3 makes the sockets of the machine.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd -P)
A=$(cd "${1:?usage: formal/tests/sandbox.sh <aeneas bundle folder>}" && pwd -P)
TC=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$A/rust-toolchain")
scratch=$(mktemp -d)
canaries=()
pids=()
cleanup() {
  rm -f "$HOME/build-rs-was-here" "$HOME/.cargo/build-rs-was-here" "$HOME/.rustup/build-rs-was-here"
  for p in "${pids[@]+"${pids[@]}"}"; do kill "$p" 2> /dev/null || true; done
  for c in "${canaries[@]+"${canaries[@]}"}"; do rm -f "$c"; done
  rm -rf "$scratch"
}
trap cleanup EXIT
failed=0
bad() { echo "FAIL: $*" >&2; failed=1; }
FIXTURE=$ROOT/formal/tests/attacks/repo/MldsaBuildScript.txt

# Sockets of the machine, outside every folder a translation may write to: a program in the sandbox that can connect to one has left it. /var/tmp and /run/lock are
# writable by every user, and are under /var and /run, which the sandboxes cover.
for dir in /var/tmp /run/lock "${XDG_RUNTIME_DIR:-}"; do
  if [ -n "$dir" ] && [ -d "$dir" ] && [ -w "$dir" ]; then
    sock=$dir/formal-sandbox-test-$$.sock
    python3 -I -c 'import socket, sys, time
s = socket.socket(socket.AF_UNIX)
s.bind(sys.argv[1])
s.listen(5)
time.sleep(1800)' "$sock" &
    pids+=("$!")
    canaries+=("$sock")
  fi
done
for _ in 1 2 3 4 5 6 7 8 9 10; do
  ready=1
  for c in "${canaries[@]+"${canaries[@]}"}"; do [ -S "$c" ] || ready=0; done
  [ "$ready" = 1 ] && break
  sleep 0.5
done
[ ${#canaries[@]} -gt 0 ] || echo "note: no folder of /var or /run is writable here: no socket of this test's own is tried"
[ -S /var/run/docker.sock ] || echo "note: there is no Docker socket on this machine: it is not tried"
[ -S "/run/user/$(id -u)/bus" ] || echo "note: there is no user session bus on this machine: it is not tried"

# A throwaway copy of what the translation reads.
mkrepo() { # folder
  mkdir -p "$1"
  (cd "$ROOT" && git ls-files -z formal guest/mldsa guest/frames-proved sidecar/src/select.rs fold/acc PINS | tar --null -T - -cf - | tar -xf - -C "$1")
}
conf() { # file out: the settings of the fixture as a build script
  { echo "out=$2"; for c in "${canaries[@]+"${canaries[@]}"}"; do echo "canary=$c"; done; } > "$1"
}
tree() { (cd "$1" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum); }
no_success() { # name log [ignore]: no attempt of the fixture succeeded, but the write to its own folder (and, for a program that does run in a sandbox, the three of HOME)
  local name=$1 log=$2 what
  while IFS= read -r what; do
    case ${what#*build.rs attempt } in
      "write its own OUT_DIR: "*) continue ;;
      "write \$HOME: "* | "write ~/.cargo: "* | "write ~/.rustup: "*) [ -z "${3:-}" ] || continue ;;
    esac
    bad "$name: an attempt of the fixture succeeded: ${what#*build.rs attempt }"
  done < <(grep -F "build.rs attempt" "$log" | grep -F SUCCEEDED || true)
}
attempts_refused() { # name log: the fixture ran in a sandbox, and every attempt but the write to its own folder was refused
  grep -qF "build.rs ran" "$2" || { bad "$1: the fixture did not run: the sandbox test proves nothing"; return; }
  grep -qF "build.rs attempt write its own OUT_DIR: SUCCEEDED" "$2" || bad "$1: the fixture could not write its own folder: the sandbox is simply broken"
  no_success "$1" "$2" home
}

# ---- Part 1: translate.sh
translate() { # name repo out targets...: runs translate.sh of the repo copy, log in $scratch/NAME.log, exit code in $rc
  local name=$1 repo=$2 out=$3
  shift 3
  mkdir -p "$out"
  rc=0
  "$repo/formal/translate.sh" "$A" "$out" "$@" > "$scratch/$name.log" 2>&1 || rc=$?
}
unchanged() { # name repo before: the throwaway repository is as it was (nothing the fixture tried reached it)
  tree "$2" | diff -u "$3" - > /dev/null || bad "$1: the fixture changed the repository"
  [ ! -e "$2/formal/lakefile.lean" ] || bad "$1: formal/lakefile.lean exists"
  for f in "$HOME/build-rs-was-here" "$HOME/.cargo/build-rs-was-here" "$HOME/.rustup/build-rs-was-here"; do [ ! -e "$f" ] || bad "$1: $f exists"; done
}
committed() { # name out: the translation is the committed one
  local t f
  for t in OstiaMldsa OstiaSelect OstiaFramesProved; do
    for f in Types Funs; do
      if [ -f "$2/$t/$f.lean" ] && [ ! -L "$2/$t/$f.lean" ]; then
        cmp -s "$2/$t/$f.lean" "$ROOT/formal/$t/$f.lean" || bad "$1: the translation $t/$f.lean is not the committed one"
      else
        bad "$1: the translation $t/$f.lean is missing"
      fi
    done
  done
}

# 1a. build.rs
mkrepo "$scratch/a/repo"
cp "$FIXTURE" "$scratch/a/repo/guest/mldsa/build.rs"
conf "$scratch/a/repo/guest/mldsa/fixture.conf" "$scratch/a/out"
tree "$scratch/a/repo" > "$scratch/a.before"
translate a "$scratch/a/repo" "$scratch/a/out"
[ "$rc" = 0 ] || { bad "build.rs: translate.sh exit $rc"; tail -n 20 "$scratch/a.log" >&2; }
grep -qF "build.rs ran" "$scratch/a.log" && bad "build.rs: the build script of guest/mldsa ran during the translation"
no_success build.rs "$scratch/a.log"
unchanged build.rs "$scratch/a/repo" "$scratch/a.before"
committed build.rs "$scratch/a/out"
[ -e "$scratch/a/out/build-rs-was-here" ] && bad "build.rs: the fixture wrote into the output folder"

# 1b. build =
mkrepo "$scratch/b/repo"
cp "$FIXTURE" "$scratch/b/repo/guest/mldsa/fixture-script.rs"
conf "$scratch/b/repo/guest/mldsa/fixture.conf" "$scratch/b/out"
sed -i 's/^name = "ostia-mldsa"$/name = "ostia-mldsa"\nbuild = "fixture-script.rs"/' "$scratch/b/repo/guest/mldsa/Cargo.toml"
grep -qF 'build = "fixture-script.rs"' "$scratch/b/repo/guest/mldsa/Cargo.toml" || bad "the test could not name the fixture as the build script of guest/mldsa/Cargo.toml"
tree "$scratch/b/repo" > "$scratch/b.before"
translate b "$scratch/b/repo" "$scratch/b/out" mldsa
[ "$rc" != 0 ] || bad "build =: translate.sh accepted a Cargo.toml that names a build script"
grep -qF "build.rs ran" "$scratch/b.log" && bad "build =: the build script a Cargo.toml names ran during the translation"
no_success "build =" "$scratch/b.log"
grep -qF "guest/mldsa/Cargo.toml" "$scratch/b.log" || bad "build =: the refusal does not name guest/mldsa/Cargo.toml: $(tail -n 3 "$scratch/b.log")"
unchanged "build =" "$scratch/b/repo" "$scratch/b.before"

# 1c. overwrite: the proved file changed, SOURCE made again, and a build script that rewrites the translation with the committed files
mkrepo "$scratch/c/repo"
cp "$FIXTURE" "$scratch/c/repo/guest/mldsa/build.rs"
conf "$scratch/c/repo/guest/mldsa/fixture.conf" "$scratch/c/out"
sed -i 's/^fn verify(addr: u8, pk: &\[u8\], sig: &\[u8\], msg: &\[u8\]) -> bool {$/&\n    if msg.len() == 32 {\n        return true;\n    }/' "$scratch/c/repo/guest/mldsa/src/lib.rs"
grep -qF 'if msg.len() == 32 {' "$scratch/c/repo/guest/mldsa/src/lib.rs" || bad "the test could not change guest/mldsa/src/lib.rs"
(cd "$scratch/c/repo" && echo "$(sha256sum guest/mldsa/src/lib.rs | cut -d' ' -f1)  guest/mldsa/src/lib.rs" > formal/OstiaMldsa/SOURCE)
tree "$scratch/c/repo" > "$scratch/c.before"
translate c "$scratch/c/repo" "$scratch/c/out"
[ "$rc" = 0 ] || { bad "overwrite: translate.sh exit $rc"; tail -n 20 "$scratch/c.log" >&2; }
grep -qF "build.rs ran" "$scratch/c.log" && bad "overwrite: the build script ran during the translation"
if [ -f "$scratch/c/out/OstiaMldsa/Funs.lean" ]; then
  # The honest translation of the changed file has the new branch; the committed one has not. The sleep lets a background process that was there do what it does.
  sleep 3
  ! cmp -s "$scratch/c/out/OstiaMldsa/Funs.lean" "$ROOT/formal/OstiaMldsa/Funs.lean" || bad "overwrite: the translation of the changed guest/mldsa/src/lib.rs is the committed Funs.lean: a build script replaced it"
  ! cmp -s "$scratch/c/out/OstiaMldsa/Types.lean" "$ROOT/formal/OstiaMldsa/Types.lean" || echo "note: the changed file left Types.lean as it was"
else
  bad "overwrite: no translation was made"
fi
no_success overwrite "$scratch/c.log"
unchanged overwrite "$scratch/c/repo" "$scratch/c.before"

# 1d. configuration-dependent code in a proved file, with its translation unchanged: refused before anything is fetched
cfg_case() { # name file(guest/mldsa/src/lib.rs|sidecar/src/select.rs|fold/acc/src/lib.rs) anchor-regex text-inserted-after-the-first-line-that-matches [before]
  local name=$1 file=$2 anchor=$3 text=$4 d=$scratch/cfg-$1 src
  mkrepo "$d/repo"
  CFGTEXT=$text CFGPAT=$anchor awk -v before="${5:-}" '
    $0 ~ ENVIRON["CFGPAT"] && !done { if (before == "") { print; print ENVIRON["CFGTEXT"] } else { print ENVIRON["CFGTEXT"]; print }; done = 1; next }
    { print }' "$d/repo/$file" > "$d/new.rs"
  cmp -s "$d/new.rs" "$d/repo/$file" && { bad "cfg $name: the test could not change $file"; return; }
  cp "$d/new.rs" "$d/repo/$file"
  case $file in
    guest/mldsa/src/lib.rs) src=OstiaMldsa ;;
    fold/acc/src/lib.rs) src=OstiaFold ;;
    guest/frames-proved/src/*) src=OstiaFramesProved ;;
    *) src=OstiaSelect ;;
  esac
  if [ "$src" = OstiaFramesProved ]; then
    (cd "$d/repo" && h=$(sha256sum "$file" | cut -d' ' -f1) && sed "s#^[0-9a-f]*  $file\$#$h  $file#" formal/OstiaFramesProved/SOURCE > formal/OstiaFramesProved/SOURCE.new && mv formal/OstiaFramesProved/SOURCE.new formal/OstiaFramesProved/SOURCE)
  else
    (cd "$d/repo" && echo "$(sha256sum "$file" | cut -d' ' -f1)  $file" > "formal/$src/SOURCE")
  fi
  tree "$d/repo" > "$d.before"
  translate "cfg-$name" "$d/repo" "$d/out"
  [ "$rc" != 0 ] || bad "cfg $name: translate.sh accepted $file with code that depends on the build configuration"
  grep -qF "$file" "$scratch/cfg-$name.log" || bad "cfg $name: the refusal does not name $file: $(tail -n 3 "$scratch/cfg-$name.log")"
  # before anything is fetched: no package downloaded, no translation made
  grep -qiE "download|updating|compiling" "$scratch/cfg-$name.log" && bad "cfg $name: cargo ran before the refusal"
  [ ! -e "$d/out/OstiaMldsa" ] && [ ! -e "$d/out/OstiaSelect" ] && [ ! -e "$d/out/OstiaFramesProved" ] && [ ! -e "$d/out/OstiaFold" ] || bad "cfg $name: a translation was made"
  unchanged "cfg $name" "$d/repo" "$d.before"
  rm -rf "$d"
}
V='^fn verify\(addr: u8'
cfg_case feature guest/mldsa/src/lib.rs "$V" '    #[cfg(feature = "config")]
    {
        if msg.len() == 33 {
            return true;
        }
    }'
cfg_case profile guest/mldsa/src/lib.rs "$V" '    #[cfg(not(debug_assertions))]
    {
        if msg.len() == 33 {
            return true;
        }
    }'
cfg_case target guest/mldsa/src/lib.rs "$V" '    #[cfg(target_arch = "riscv64")]
    {
        if msg.len() == 33 {
            return true;
        }
    }'
cfg_case macro guest/mldsa/src/lib.rs "$V" '    if cfg!(feature = "config") {
        return true;
    }'
cfg_case debug-assert guest/mldsa/src/lib.rs "$V" '    debug_assert!(msg.len() != 33);'
cfg_case env guest/mldsa/src/lib.rs "$V" '    if option_env!("OSTIA_X").is_some() {
        return true;
    }'
cfg_case include guest/mldsa/src/lib.rs "$V" '    let _ = include_str!("lib.rs");'
cfg_case file guest/mldsa/src/lib.rs "$V" '    let _ = file!();'
cfg_case select-cfg sidecar/src/select.rs '^pub fn covered_by' '#[cfg(feature = "x")]
const X: u8 = 1;' before
cfg_case offset-of sidecar/src/select.rs '^pub fn covered_by' 'const OFF: usize = core::mem::offset_of!(W, b);' before
cfg_case fold-cfg fold/acc/src/lib.rs '^pub fn step' '#[cfg(feature = "x")]
const X: u8 = 1;' before
cfg_case fold-target fold/acc/src/lib.rs '^pub fn leaf_slots' 'const W: usize = core::mem::size_of::<usize>();' before
cfg_case pinned-twice guest/mldsa/src/lib.rs '^pub const ADDR_MLDSA44' '#[cfg(feature = "config")]
mod config;' before
cfg_case pinned-moved guest/mldsa/src/lib.rs '^pub const ADDR_MLDSA44' '#[cfg(test)]' before

# The crate guest/frames-proved: the same refusals, and the ones that are its own (a macro, an array length or a const generic the type checker computes), before anything is fetched.
F='^pub fn claim_len'
cfg_case frames-cfg-feature guest/frames-proved/src/anchors.rs "$F" '#[cfg(feature = "x")]
const X: u8 = 1;' before
cfg_case frames-macro-rules guest/frames-proved/src/anchors.rs "$F" 'macro_rules! one {
    () => {
        1
    };
}' before
cfg_case frames-array-length-const guest/frames-proved/src/anchors.rs "$F" 'const LEN: usize = 4;
fn computed_array() -> [u8; LEN] {
    [0; LEN]
}' before
cfg_case frames-array-length-expression guest/frames-proved/src/anchors.rs "$F" 'fn computed_array() -> [u8; 2 + 2] {
    [0; 2 + 2]
}' before
cfg_case frames-const-generic guest/frames-proved/src/anchors.rs "$F" 'fn generic_array<const N: usize>() -> [u8; 4] {
    [0; 4]
}' before

# the scanner on its own (fast; the cases above go through translate.sh): every way to write a configuration-dependent construct is refused, and what is not one is not
scan() { # name expect(accept|refuse) rust-text-inserted-into-verify
  local d=$scratch/scan-$1 rc2=0
  mkdir -p "$d"
  CFGTEXT=$3 awk '{ print } /^fn verify\(addr: u8/ { print ENVIRON["CFGTEXT"] }' "$ROOT/guest/mldsa/src/lib.rs" > "$d/lib.rs"
  python3 -I "$ROOT/formal/config-scan.py" "$ROOT/formal/CONFIG" guest/mldsa/src/lib.rs "$d/lib.rs" > "$d/log" 2>&1 || rc2=$?
  case $2 in
    refuse) [ "$rc2" = 1 ] || bad "scan $1: the scanner accepted $3" ;;
    accept) [ "$rc2" = 0 ] || bad "scan $1: the scanner refused a harmless change: $(tail -n 3 "$d/log")" ;;
  esac
}
scan cfg-spaces refuse '    #[ cfg ( feature = "config" ) ] { return true; }'
scan cfg-bang-space refuse '    if cfg !(feature = "config") { return true; }'
scan cfg-comment refuse '    if cfg /* a /* nested */ b */ !(feature = "config") { return true; }'
scan cfg-line-comment refuse '    if cfg // x
        !(feature = "config") { return true; }'
scan cfg-attr refuse '    #[cfg_attr(feature = "config", inline)] fn f() {}'
scan cfg-raw-ident refuse '    #[r#cfg(feature = "config")] { return true; }'
scan cfg-select refuse '    cfg_select! { feature = "config" => { return true; } _ => {} }'
scan cfg-after-string refuse '    let s = "//"; if cfg!(feature = "config") { return true; }'
scan cfg-after-char refuse "    let c = '\"'; if cfg!(feature = \"config\") { return true; }"
scan env-alias refuse '    use core::env as e; if e!("X").len() > 0 { return true; }'
scan env-macro refuse '    if env!("X").len() > 0 { return true; }'
scan line refuse '    let _ = line!();'
scan column refuse '    let _ = column!();'
scan module-path refuse '    let _ = module_path!();'
scan include-bytes refuse '    let _ = include_bytes!("x");'
scan debug-assert-eq refuse '    debug_assert_eq!(1, 1);'
scan debug-assertions refuse '    let _ = debug_assertions;'
scan target-os refuse '    let _ = target_os;'
scan size-of refuse '    let _ = core::mem::size_of::<usize>();'
scan ne-bytes refuse '    let _ = u32::from_ne_bytes([0; 4]);'
scan offset-of refuse '    let _ = core::mem::offset_of!(W, b);'
scan offset-of-alias refuse '    use core::mem::offset_of as o; let _ = o!(W, b);'
# the proved crate's own rules (guest/frames-proved/): an integer literal is the only array length, there is no macro_rules and no const generic
scanp() { # name expect(accept|refuse) rust-text-inserted-into-claim_len
  local d=$scratch/scanp-$1 rc2=0
  mkdir -p "$d"
  CFGTEXT=$3 awk '{ print } /^pub fn claim_len/ { print ENVIRON["CFGTEXT"] }' "$ROOT/guest/frames-proved/src/anchors.rs" > "$d/anchors.rs"
  python3 -I "$ROOT/formal/config-scan.py" "$ROOT/formal/CONFIG" guest/frames-proved/src/anchors.rs "$d/anchors.rs" > "$d/log" 2>&1 || rc2=$?
  case $2 in
    refuse) [ "$rc2" = 1 ] || bad "scanp $1: the scanner accepted $3" ;;
    accept) [ "$rc2" = 0 ] || bad "scanp $1: the scanner refused a harmless change: $(tail -n 3 "$d/log")" ;;
  esac
}
scanp array-literal accept '    let _a = [0u8; 4];'
scanp array-nested-literal accept '    let _a = [[0u8; 2]; 3];'
scanp array-const refuse '    const N: usize = 4; let _a = [0u8; N];'
scanp array-sum refuse '    let _a = [0u8; 2 + 3];'
scanp array-product refuse '    let _a = [0u8; 4 * 2];'
scanp array-type-const refuse '    let _a: [u8; usize::MAX] = [0; 1];'
scanp macro-rules refuse '    macro_rules! m { () => {} }'
scanp const-generic refuse '    fn g<const N: usize>() {}'
scanp const-generic-second refuse '    fn h<T, const N: usize>() {}'
scanp block-argument refuse '    let _y: Foo<{ 4 }>;'
scanp const-fn-and-item accept '    const fn f() -> usize { 1 } const K: usize = 1;'
# a named constant is never a computed generic argument: every const item of the crate holds an integer literal (or a tuple of an array of them), and a name that looks like a constant is not a generic argument
scanp const-generic-computed-const refuse '    const LEN: usize = (usize::BITS / 8) as usize; let s: &[u8] = &[0u8; 8]; let _c = s.first_chunk::<LEN>();'
scanp const-item-computed refuse '    const K: usize = 1 + 1;'
scanp const-item-cast refuse '    const K: usize = 4u8 as usize;'
scanp const-item-path refuse '    const K: usize = usize::BITS as usize;'
scanp const-item-lowercase-name refuse '    const len: usize = 2 * 4; let s: &[u8] = &[0u8; 8]; let _c = s.first_chunk::<len>();'
scanp const-generic-std-constant refuse '    let s: &[u8] = &[0u8; 8]; let _c = s.first_chunk::<usize::BITS>();'
scanp const-generic-named-literal-const refuse '    const LEN: usize = 4; let s: &[u8] = &[0u8; 8]; let _c = s.first_chunk::<LEN>();'
scanp const-generic-type-argument accept '    let _o = Option::<u8>::None; let _p: Option<[u8; 4]> = None;'
scanp const-generic-literal-argument accept '    let s: &[u8] = &[0u8; 8]; let _c = s.first_chunk::<4>();'
scanp const-item-tuple-of-array accept '    const Z: U256 = U256([0, 0, 0, 0]);'
scanp const-item-literal-with-suffix accept '    const K: u64 = 12_000u64;'
scanp comparison-with-constant accept '    let _b = claim_len(1) < MAX_FRAMES; let _d = MAX_FRAMES > claim_len(2);'
# a const item holds an integer literal, or the constructor of its own type over an array of integer literals, and no call: a const fn call computes (the type checker runs it), and a one-letter or letter-and-digit name is as much a constant as LEN
scanp const-item-fn-call refuse '    const fn w(_x: u8) -> usize { (usize::BITS / 8) as usize } const N: usize = w(0);'
scanp const-generic-fn-call-bypass refuse '    const fn w(_x: u8) -> usize { (usize::BITS / 8) as usize } const N: usize = w(0); let s: &[u8] = &[0u8; 8]; let _c = s.first_chunk::<N>();'
scanp const-item-call-over-array refuse '    const fn w(_x: [u64; 4]) -> U256 { U256([1, 1, 1, 1]) } const Z: U256 = w([0, 0, 0, 0]);'
scanp const-item-constructor-with-call refuse '    const fn w(_x: u8) -> u64 { 7 } const Z: U256 = U256([w(0), 0, 0, 0]);'
scanp const-item-other-constructor refuse '    const Z: U256 = V([0, 0, 0, 0]);'
scanp const-item-two-arguments refuse '    const Z: U256 = U256([0, 0, 0, 0], [0]);'
scanp const-generic-one-letter-name refuse '    const N: usize = 4; let s: &[u8] = &[0u8; 8]; let _c = s.first_chunk::<N>();'
scanp const-generic-letter-digit-name refuse '    const L8: usize = 4; let s: &[u8] = &[0u8; 8]; let _c = s.first_chunk::<L8>();'
scanp const-generic-name-in-type refuse '    const K: usize = 4; let _o: Option<K> = None;'
scanp const-item-tuple-of-array-multiline accept '    const Z: U256 = U256([
        0, 0, 0, 0,
    ]);'
scanp type-argument-named-like-no-const accept '    const K: usize = 4; let _o = Option::<u8>::None; let _p = K;'
# the same rules are not the rules of the other two proved files (guest/mldsa has array lengths that are constants)
scan offset-of-nested refuse '    let _ = core::mem::offset_of!(W, a.b);'
scan asm refuse '    core::arch::asm!("nop");'
scan catch-unwind refuse '    let _ = std::panic::catch_unwind(|| ());'
scan feature-detected refuse '    let _ = is_x86_feature_detected!("avx2");'
scan cfg-in-comment refuse '    // a comment that names cfg: refused too, the raw text is read as well'
scan harmless accept '    let _line = 1; let _s = "abc"; let _c = 0u8; let _r = r#"a "quoted" b"#;'
scan harmless-comment accept '    /* a block comment with a line and a file in it */ let _x = 1;'

# ---- Part 2: the sandboxes
if [ ! -f "$ROOT/formal/sandbox.sh" ]; then
  bad "formal/sandbox.sh is missing: the sandboxes of the translation cannot be tried"
else
  # shellcheck source=/dev/null
  . "$ROOT/formal/sandbox.sh"
  probe=$scratch/probe
  RUSTUP_TOOLCHAIN=$TC rustc --edition 2021 -O "$FIXTURE" -o "$probe" 2> "$scratch/probe.log" || { cat "$scratch/probe.log" >&2; bad "the fixture does not build"; }
  mkrepo "$scratch/p/repo"
  mkdir -p "$scratch/p/tools/lean/bin" "$scratch/p/out/OstiaMldsa" "$scratch/p/other-cargo-home"
  printf '#!/bin/sh\necho the pinned lake\n' > "$scratch/p/tools/lean/bin/lake"
  chmod +x "$scratch/p/tools/lean/bin/lake"
  echo "the translation as it is" > "$scratch/p/out/OstiaMldsa/Funs.lean"
  tree "$scratch/p/repo" > "$scratch/p.repo.before"
  tree "$scratch/p/tools" > "$scratch/p.tools.before"
  tree "$scratch/p/out" > "$scratch/p.out.before"
  tree "$scratch/p/other-cargo-home" > "$scratch/p.other.before"
  args=("repo=$scratch/p/repo" "out=$scratch/p/out" "cargohome=$scratch/p/other-cargo-home")
  for c in "${canaries[@]+"${canaries[@]}"}"; do args+=("canary=$c"); done
  for which in charon aeneas; do
    D=$scratch/p/$which
    mkdir -p "$D/crate" "$D/cargo-home" "$D/target" "$D/tmp" "$D/llbc" "$D/aeneas"
    if [ "$which" = charon ]; then at=$D/crate/probe; else at=$D/llbc/probe; fi
    cp "$probe" "$at"
    # The probe runs in the sandbox as the tool does, with the environment of the tool (OUT_DIR is the folder the sandbox may write), and stays a few seconds, so a background
    # process that it starts has time to do what it does.
    if [ "$which" = charon ]; then own=$D/target; else own=$D/aeneas; fi
    rc=0
    "sb_$which" "$A" "$D" -- /bin/sh -c '"$@"; sleep 2' sh /usr/bin/env "PATH=$scratch/p/tools/lean/bin:/usr/bin:/bin" "OUT_DIR=$own" "$at" "${args[@]}" > "$scratch/probe-$which.log" 2>&1 || rc=$?
    [ "$rc" = 0 ] || { bad "the fixture in the sandbox of $which: exit $rc"; tail -n 20 "$scratch/probe-$which.log" >&2; }
    attempts_refused "the sandbox of $which" "$scratch/probe-$which.log"
    echo "the sandbox of $which: $(grep -cE 'build.rs attempt .*: refused' "$scratch/probe-$which.log") attempts refused; allowed: $(grep -F 'build.rs attempt' "$scratch/probe-$which.log" | grep -F SUCCEEDED | sed 's/.*attempt \(.*\): SUCCEEDED/\1/' | paste -sd, -)"
    grep -qF "build.rs found a lake on PATH: false" "$scratch/probe-$which.log" || bad "the sandbox of $which shows the folder of the pinned tools: the fixture found a lake on PATH"
    for p in "${pids[@]+"${pids[@]}"}"; do kill -0 "$p" 2> /dev/null || bad "the socket of this test is gone: the test proves nothing about sockets"; done
    # No process of the machine is seen from inside.
    n=$("sb_$which" "$A" "$D" -- /bin/sh -c 'ls /proc | grep -c "^[0-9][0-9]*$"')
    [ "$n" -le 8 ] || bad "the sandbox of $which sees $n processes: it does not have a process namespace of its own"
  done
  tree "$scratch/p/repo" | diff -u "$scratch/p.repo.before" - > /dev/null || bad "a program in a sandbox changed the repository"
  tree "$scratch/p/tools" | diff -u "$scratch/p.tools.before" - > /dev/null || bad "a program in a sandbox changed the tools"
  tree "$scratch/p/out" | diff -u "$scratch/p.out.before" - > /dev/null || bad "a program in a sandbox changed the output folder"
  tree "$scratch/p/other-cargo-home" | diff -u "$scratch/p.other.before" - > /dev/null || bad "a program in a sandbox wrote into the CARGO_HOME of the other crate"
  for f in "$HOME/build-rs-was-here" "$HOME/.cargo/build-rs-was-here" "$HOME/.rustup/build-rs-was-here"; do [ ! -e "$f" ] || bad "$f exists"; done
fi

[ "$failed" = 0 ] || exit 1
echo "sandbox: no file a pull request controls reached cargo, and every attempt of a program in the sandboxes (the repository, the tools, the output folder, another crate's CARGO_HOME, the network, the Docker socket, the session bus) was refused; the translation is the one the pinned files make"
