#!/usr/bin/env bash
# Translates the proved Rust to Lean. Usage:
#   formal/translate.sh <folder of the Aeneas release bundle (aeneas, charon, charon-driver, rust-toolchain)> <existing folder for the output> [mldsa|select|frames|fold ...]
# The output is <folder>/OstiaMldsa/{Types,Funs}.lean, <folder>/OstiaSelect/{Types,Funs}.lean, <folder>/OstiaFramesProved/{Types,Funs}.lean and <folder>/OstiaFold/{Types,Funs}.lean; nothing is written under the repository. After a change of the Rust, make
# the translations again and copy them: `OUT=$(mktemp -d); formal/translate.sh <bundle> "$OUT" && cp -r "$OUT"/Ostia* formal/` (only Types.lean and Funs.lean are in it).
# What is translated: the files of four crates: guest/frames-proved (every file of its src/, which holds only the proved files, made of its pinned Cargo.toml and Cargo.lock and the files of formal/OstiaFramesProved/SOURCE), guest/mldsa/src/lib.rs (in the crate ostia-mldsa, made of its pinned Cargo.toml and Cargo.lock) sidecar/src/select.rs (in a crate of formal/select-crate) and fold/acc/src/lib.rs (in the crate zk-fold-acc, made of its pinned Cargo.toml and Cargo.lock),
# each with no features, in the dev profile, for the host. The node, the sidecar and the guest build them in others (ostia-mldsa with the feature `config`, which adds src/config.rs to the
# crate, the release profile, the guest for riscv64, the explorer's browser module for wasm32). Before anything is fetched formal/config-scan.py refuses code in the four proved files that is written to
# mean something else in another configuration (cfg, cfg_attr, cfg!, debug_assert*, env!, option_env!, include*!, file!, module_path!, target-dependent names, catching a panic), except the pinned lines of
# formal/CONFIG; both are in formal/TRUSTED. The check covers those four files in that one configuration. It does not cover the other files compiled with them in the builds that run them, or targets other
# than the host (the guest's riscv64 build and the browser module's wasm32 build among them). formal/README.md, "What the translation is of", says it in full.
# Charon runs cargo, and cargo runs code: the build script of the crate (build.rs, or the file a `build = "..."` of Cargo.toml names), the build scripts and procedural macros of
# the crate's dependencies, a program named in .cargo/config.toml. Code that a pull request controls must not run, so no file of the pull request reaches cargo but the pinned ones:
#   1. each crate is translated from a fresh copy made of its pinned files only: its Cargo.toml and Cargo.lock (SHA-256 in formal/TRUSTED), its src/lib.rs, and, for the select
#      crate, sidecar/src/select.rs (SHA-256 in formal/OstiaMldsa/SOURCE, formal/OstiaSelect/SOURCE and formal/OstiaFold/SOURCE). The copy is checked against those hashes before anything is
#      fetched or run. A build.rs, a .cargo/config.toml, a rust-toolchain file or any other file of the crate's folder is not in the copy. The files of src/bin and benches
#      that Cargo.toml names are empty stand-ins (cargo wants to see them; no target of the translation uses them);
#   2. each crate has a CARGO_HOME and a target folder of its own, new and empty, and nothing is shared between the crates or with the user's ~/.cargo. `cargo fetch --locked`
#      downloads the locked packages into that CARGO_HOME, outside a sandbox; it reads only Cargo.toml and Cargo.lock and runs no code of any package;
#   3. Charon runs in a sandbox of its own (formal/sandbox.sh, built like the one of `lake comparator`, whose build, export and kernel steps cover /home, /root, /tmp, /run and /var; here they are covered with an empty tmpfs so the
#      Docker socket and the user's session bus are gone, every namespace unshared so there is no network and no other process, a new session, a cleared environment): it reads
#      the copy, the bundle and the Rust toolchain, writes its crate's CARGO_HOME, target folder and a folder for its LLBC file, and nothing else. It does not see the output folder;
#   4. Aeneas runs alone in a second sandbox of the same shape: it reads the LLBC file and writes a folder of its own. This script then checks the externals Aeneas asks for, and
#      copies Types.lean and Funs.lean (regular files) into the output folder.
# What still runs in the first sandbox is the code of the dependencies that the pinned Cargo.lock locks: their build scripts and procedural macros (libcrux-macros and the
# build scripts of the others), and Charon with its Rust toolchain. They are trusted, as the pinned tools are. A program in the sandbox can write its own CARGO_HOME, target
# folder and LLBC file, and so can change the LLBC file Aeneas reads; it cannot reach the repository, the tools, the output folder, another crate's folders, HOME, or any socket.
# formal/check.sh compares the output with the committed Types.lean and Funs.lean. Needs bwrap (bubblewrap) on PATH or in COMPARATOR_BWRAP, and cargo with rustup on PATH.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd -P)
# shellcheck source=/dev/null
. "$ROOT/formal/sandbox.sh"
fail() { echo "FAIL: $*" >&2; exit 1; }
[ $# -ge 2 ] || { echo "usage: formal/translate.sh <aeneas bundle folder> <output folder> [mldsa|select|frames|fold ...]" >&2; exit 64; }
A=$(cd "$1" && pwd -P)
OUT=$(cd "$2" && pwd -P)
shift 2
[ $# -gt 0 ] || set -- mldsa select frames fold
TC=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$A/rust-toolchain")
[ -n "$TC" ] || fail "$A/rust-toolchain names no channel"
command -v "${COMPARATOR_BWRAP:-bwrap}" > /dev/null || fail "bwrap (bubblewrap) is needed: the translation runs the build scripts of the crates' dependencies, and runs them in a sandbox"
command -v cargo > /dev/null || fail "cargo is needed"
command -v python3 > /dev/null || fail "python3 is needed: formal/config-scan.py reads the proved files before anything is fetched"
for t in "$@"; do case $t in mldsa | select | frames | fold) ;; *) echo "unknown target $t" >&2; exit 64 ;; esac; done

W=$(mktemp -d)
trap 'rm -rf "$W"' EXIT
regular() { { [ -f "$1" ] && [ ! -L "$1" ]; } || fail "$2 is not a regular file"; }
take() { # repo-relative-path copy: the file of the repository, regular, into the copy
  regular "$ROOT/$1" "$1"
  mkdir -p "$(dirname "$2")"
  cp "$ROOT/$1" "$2"
}
sha() { sha256sum "$1" | cut -d' ' -f1; }
pinned() { # repo-relative-path copy: the copy is the file formal/TRUSTED pins
  local want
  want=$(awk -v f="$1" '$2 == f { print $1 }' "$ROOT/formal/TRUSTED")
  [[ $want =~ ^[0-9a-f]{64}$ ]] || fail "$1 is not in formal/TRUSTED"
  [ "$(sha "$2")" = "$want" ] || fail "$1 is not the pinned file (formal/TRUSTED): a change to it is a change to what cargo runs, and it needs the reviewer's reading, then a new formal/TRUSTED"
}
source_of() { # SOURCE file, copy of the file it names: the copy is the file the proof is about
  local f=$ROOT/formal/$1/SOURCE
  [ "$(sed 's/^[0-9a-f]*  //' "$f")" = "$2" ] || fail "formal/$1/SOURCE does not name $2"
  [ "$(sha "$3")" = "$(sed 's/  .*//' "$f")" ] || fail "$2 is not the source the proof is about (formal/$1/SOURCE)"
}

# The proved files are read in one configuration only (no features, the dev profile, the host), and the node, the sidecar and the guest build them in others. So before anything is
# fetched or run, formal/config-scan.py refuses code in them that means something else in another configuration (formal/README.md, "What the translation is of"); the only lines it
# excuses are the pinned ones of formal/CONFIG. The scanner and the list are pinned in formal/TRUSTED, and the scan reads the copy that the SOURCE hash has just been checked on.
source_each() { # SOURCE file: every file it lists is the file the proof is about (the copy of it, under the crate folder $2, is checked and scanned)
  local f=$ROOT/formal/$1/SOURCE hash name
  [ -s "$f" ] || fail "formal/$1/SOURCE is missing or empty"
  while read -r hash name; do
    [[ $hash =~ ^[0-9a-f]{64}$ ]] || fail "formal/$1/SOURCE has a line that is not a SHA-256 and a path: $hash $name"
    take "$name" "$2/src/${name##*/}"
    [ "$(sha "$2/src/${name##*/}")" = "$hash" ] || fail "$name is not the source the proof is about (formal/$1/SOURCE)"
    config_free "$name" "$2/src/${name##*/}"
  done < "$f"
}
config_free() { # repo-relative-path copy: the copy of a proved file holds no configuration-dependent code
  pinned formal/config-scan.py "$ROOT/formal/config-scan.py"
  pinned formal/CONFIG "$ROOT/formal/CONFIG"
  python3 -I "$ROOT/formal/config-scan.py" "$ROOT/formal/CONFIG" "$1" "$2" || fail "$1 holds code that depends on the build configuration"
}

# 1. a fresh copy of each crate, of its pinned files only (checked against their hashes before anything is fetched or run)
for t in "$@"; do
  D=$W/$t
  mkdir -p "$D/crate" "$D/cargo-home" "$D/target" "$D/tmp" "$D/llbc" "$D/aeneas"
  case $t in
    mldsa)
      C=$D/crate
      for f in Cargo.toml Cargo.lock src/lib.rs; do take "guest/mldsa/$f" "$C/$f"; done
      pinned guest/mldsa/Cargo.toml "$C/Cargo.toml"
      pinned guest/mldsa/Cargo.lock "$C/Cargo.lock"
      source_of OstiaMldsa guest/mldsa/src/lib.rs "$C/src/lib.rs"
      config_free guest/mldsa/src/lib.rs "$C/src/lib.rs"
      # the targets Cargo.toml names, which cargo wants to find though none is built (their features are off)
      while IFS= read -r p; do mkdir -p "$C/$(dirname "$p")"; echo 'fn main() {}' > "$C/$p"; done < <(sed -n 's/^path = "\(.*\)"$/\1/p' "$C/Cargo.toml"; echo benches/native.rs)
      ;;
    frames)
      C=$D/crate
      for f in Cargo.toml Cargo.lock; do take "guest/frames-proved/$f" "$C/$f"; pinned "guest/frames-proved/$f" "$C/$f"; done
      mkdir -p "$C/src"
      source_each OstiaFramesProved "$C"
      ;;
    fold)
      C=$D/crate
      for f in Cargo.toml Cargo.lock src/lib.rs; do take "fold/acc/$f" "$C/$f"; done
      pinned fold/acc/Cargo.toml "$C/Cargo.toml"
      pinned fold/acc/Cargo.lock "$C/Cargo.lock"
      source_of OstiaFold fold/acc/src/lib.rs "$C/src/lib.rs"
      config_free fold/acc/src/lib.rs "$C/src/lib.rs"
      ;;
    select)
      C=$D/crate/formal/select-crate
      for f in Cargo.toml Cargo.lock src/lib.rs; do take "formal/select-crate/$f" "$C/$f"; pinned "formal/select-crate/$f" "$C/$f"; done
      take sidecar/src/select.rs "$D/crate/sidecar/src/select.rs"
      source_of OstiaSelect sidecar/src/select.rs "$D/crate/sidecar/src/select.rs"
      config_free sidecar/src/select.rs "$D/crate/sidecar/src/select.rs"
      ;;
  esac
done

# 2. the locked packages, into a CARGO_HOME of each crate's own (no package code runs: cargo reads Cargo.toml and Cargo.lock, and downloads)
crate_dir() { case $1 in mldsa) echo "$W/mldsa/crate" ;; select) echo "$W/select/crate/formal/select-crate" ;; frames) echo "$W/frames/crate" ;; fold) echo "$W/fold/crate" ;; esac; }
for t in "$@"; do
  (cd "$(crate_dir "$t")" && env -i PATH="$PATH" HOME="${HOME:-/nonexistent}" LANG=C RUSTUP_HOME="${RUSTUP_HOME:-${HOME:-/nonexistent}/.rustup}" RUSTUP_TOOLCHAIN="$TC" \
    CARGO_HOME="$W/$t/cargo-home" cargo fetch --locked)
done

# The externals Aeneas asks for must be the ones TypesExternal.lean and FunsExternal.lean of the target model, no more and no fewer.
names() { if [ -f "$1" ]; then sed -n 's/^axiom \([^ ]*\).*/\1/p' "$1" | sort; fi; }
modelled() { for f in "$@"; do if [ -f "$f" ]; then sed -n 's/^\(structure\|def\) \(libcrux_ml_dsa\.[^ ]*\|core\.[^ ]*\|Bool\.[^ ]*\).*/\2/p' "$f"; fi; done | sort; }

for t in "$@"; do
  D=$W/$t
  case $t in mldsa) llbc=ostia_mldsa; name=OstiaMldsa ;; select) llbc=ostia_select; name=OstiaSelect ;; frames) llbc=ostia_frames_proved; name=OstiaFramesProved ;; fold) llbc=ostia_fold; name=OstiaFold ;; esac
  # 3. Charon, in its sandbox
  sb_charon "$A" "$D" --chdir "$(crate_dir "$t")" -- "$A/charon" cargo --preset=aeneas --dest-file "$D/llbc/$llbc.llbc" -- --locked
  regular "$D/llbc/$llbc.llbc" "the LLBC file of $t"
  # 4. Aeneas, alone in a sandbox of the same shape
  sb_aeneas "$A" "$D" -- "$A/aeneas" -backend lean -split-files -dest "$D/aeneas/$llbc" "$D/llbc/$llbc.llbc"
  want=$(cat <(names "$D/aeneas/$llbc/TypesExternal_Template.lean") <(names "$D/aeneas/$llbc/FunsExternal_Template.lean") | sort)
  have=$(modelled "$ROOT/formal/$name/TypesExternal.lean" "$ROOT/formal/$name/FunsExternal.lean")
  [ "$want" = "$have" ] || { printf '%s: externals asked for:\n%s\nexternals modelled:\n%s\n' "$t" "$want" "$have" >&2; exit 1; }
  mkdir -p "$OUT/$name"
  for f in Types Funs; do
    regular "$D/aeneas/$llbc/$f.lean" "the translation $name/$f.lean"
    cp "$D/aeneas/$llbc/$f.lean" "$OUT/$name/$f.lean"
  done
done
