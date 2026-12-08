#!/usr/bin/env bash
# The sandboxes of the translation, sourced by formal/translate.sh and by formal/tests/sandbox.sh (which tries them). Not run on its own.
# Every sandbox is a bubblewrap (`bwrap`, or COMPARATOR_BWRAP) built like the one `lake comparator` builds its own in (which covers /home, /root, /tmp and /run/user), and covering /run and /var
# as well: the root is bound read-only and /home, /root, /tmp, /run and /var are
# covered with an empty tmpfs (so the user's files, the machine's Unix sockets -- the Docker daemon in /var/run, the session bus in /run/user -- and every other user's temporary
# files are gone), then only what the program reads is bound back read-only and only what it writes is bound writable; every namespace is unshared (no network, no process of the
# machine is seen, no shared memory or IPC), a new session (no terminal), a cleared environment, and the sandbox dies with its parent.
#   sb_run [--ro PATH]... [--rw PATH]... [--env NAME=VALUE]... [--chdir DIR] -- COMMAND...    the sandbox, whatever it is for
#   sb_charon BUNDLE WORK [--chdir DIR] -- COMMAND...    Charon: reads WORK/crate (read-only) and the bundle, the Rust toolchain and the folder of cargo (read-only), writes WORK/cargo-home,
#                                                        WORK/target, WORK/tmp and WORK/llbc. Nothing else of the machine is visible: not the output folder, not the other crate's folders
#   sb_aeneas BUNDLE WORK -- COMMAND...                  Aeneas: reads WORK/llbc (read-only) and the bundle, writes WORK/aeneas
sb_run() {
  local -a pre=(--die-with-parent --new-session --unshare-all --ro-bind / / --tmpfs /home --tmpfs /root --tmpfs /tmp --tmpfs /run --tmpfs /var --dev /dev --proc /proc --clearenv)
  local -a post=()
  while [ $# -gt 0 ]; do
    case $1 in
      --ro) pre+=(--ro-bind "$2" "$2"); shift 2 ;;
      --rw) pre+=(--bind "$2" "$2"); shift 2 ;;
      --env) post+=(--setenv "${2%%=*}" "${2#*=}"); shift 2 ;;
      --chdir) post+=(--chdir "$2"); shift 2 ;;
      --) shift; break ;;
      *) echo "sb_run: unknown argument $1" >&2; return 64 ;;
    esac
  done
  "${COMPARATOR_BWRAP:-bwrap}" "${pre[@]}" ${post[@]+"${post[@]}"} -- "$@"
}

sb_charon() {
  local bundle=$1 work=$2 chdir=
  shift 2
  if [ "${1:-}" = --chdir ]; then chdir=$2; shift 2; fi
  [ "${1:-}" = -- ] && shift
  local tc cargo_dir rustup_home
  tc=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$bundle/rust-toolchain")
  cargo_dir=$(dirname "$(command -v cargo)")
  rustup_home=${RUSTUP_HOME:-${HOME:-/nonexistent}/.rustup}
  sb_run --ro "$bundle" --ro "$rustup_home" --ro "$cargo_dir" --ro "$work/crate" \
    --rw "$work/cargo-home" --rw "$work/target" --rw "$work/tmp" --rw "$work/llbc" \
    --env "PATH=$bundle:$cargo_dir:/usr/local/bin:/usr/bin:/bin" --env "HOME=$work/tmp" --env LANG=C --env "TMPDIR=$work/tmp" \
    --env "CARGO_HOME=$work/cargo-home" --env "CARGO_TARGET_DIR=$work/target" --env CARGO_NET_OFFLINE=true \
    --env "RUSTUP_HOME=$rustup_home" --env "RUSTUP_TOOLCHAIN=$tc" --chdir "${chdir:-$work/crate}" -- "$@"
}

sb_aeneas() {
  local bundle=$1 work=$2
  shift 2
  [ "${1:-}" = -- ] && shift
  sb_run --ro "$bundle" --ro "$work/llbc" --rw "$work/aeneas" \
    --env "PATH=$bundle:/usr/local/bin:/usr/bin:/bin" --env HOME=/tmp --env LANG=C --env TMPDIR=/tmp --chdir /tmp -- "$@"
}
