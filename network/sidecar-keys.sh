#!/usr/bin/env bash
# The key arguments a sidecar is started with, from a chain's record (state/net/guest.txt, or the recorded session). It is sourced by
# network/external/sidecar.sh and network/restart.sh, which define fail() and the variable ROOT, so that both start a sidecar on the same keys.
#
#   sidecar_key_args <record>   sets SIDECAR_KEY_ARGS (an array) to the arguments before --listen, and exits through fail() on a record it refuses.
#
# What the record says (programVK=, rootC=, zisk= and any number of key= lines):
#   zisk=<release>[-alpha]          a PLONK key: the arguments are --program-vk, --root-c and --zisk-release, as before the STARK kind existed.
#   zisk=<release>[-alpha]-stark    a STARK key (the plain STARK proof of a block, no wrap): the arguments are one --key <programVK>:<rootC>:<release>-stark
#                                   with no range, a list of one kind, which is valid for every block (sidecar/README.md, "Kinds of key").
#   key=<programVK>:<rootC>:<release>[@<from>..<until>]
#                                   a list of keys, one line each, 64 lowercase hex digits and no 0x, exactly the text of a sidecar's --key. When the record has
#                                   any key= line the sidecar is started on those lines, in that order, and on nothing else: this is how a sidecar keeps the
#                                   two ranges of a switch (a PLONK range up to block N and a STARK range from it) across a restart. The programVK=,
#                                   rootC= and zisk= lines stay what they were: they name the guest the chain runs.
# A STARK or fold entry that carries the PLONK pair of PINS (GUEST_PROGRAM_VK, GUEST_ROOT_C), or a PLONK entry that carries the Blake3 pair
# (GUEST_PROGRAM_VK_BLAKE3, BLAKE3_ROOT_C), is refused: the two pairs differ, and a STARK range on the wrong pair refuses every block from N (a stall).
# The sidecar itself checks everything else (the release, the ranges, the rules of a list).

sidecar_pin() { sed -n "s/^$1=0x//p" "$ROOT/PINS" | head -1; }

# The kind of a --key release text: plonk, stark or fold.
sidecar_kind_of() {
  case $1 in
    *-fold+*) echo fold ;;
    *-stark) echo stark ;;
    *) echo plonk ;;
  esac
}

# Refuses an entry whose pair is the other family's. $1: the kind, $2: the program key, $3: the root (64 hex digits each, no 0x).
sidecar_check_pair() {
  local kind=$1 pvk=$2 rootc=$3 plonk_vk plonk_root blake_vk blake_root
  plonk_vk=$(sidecar_pin GUEST_PROGRAM_VK); plonk_root=$(sidecar_pin GUEST_ROOT_C)
  blake_vk=$(sidecar_pin GUEST_PROGRAM_VK_BLAKE3); blake_root=$(sidecar_pin BLAKE3_ROOT_C)
  [ -n "$plonk_vk" ] && [ -n "$plonk_root" ] && [ -n "$blake_vk" ] && [ -n "$blake_root" ] \
    || fail "PINS does not hold GUEST_PROGRAM_VK, GUEST_ROOT_C, GUEST_PROGRAM_VK_BLAKE3 and BLAKE3_ROOT_C"
  if [ "$kind" = plonk ]; then
    [ "$pvk" != "$blake_vk" ] && [ "$rootc" != "$blake_root" ] \
      || fail "a PLONK key carries the Blake3 pair (GUEST_PROGRAM_VK_BLAKE3 or BLAKE3_ROOT_C of PINS): the PLONK range has its own pair, GUEST_PROGRAM_VK and GUEST_ROOT_C"
  else
    [ "$pvk" != "$plonk_vk" ] && [ "$rootc" != "$plonk_root" ] \
      || fail "a $kind key carries the PLONK pair (GUEST_PROGRAM_VK or GUEST_ROOT_C of PINS): the STARK range has its own pair, GUEST_PROGRAM_VK_BLAKE3 and BLAKE3_ROOT_C"
  fi
}

sidecar_key_args() {
  local rec=$1 pvk rootc release kind line entries=() entry
  SIDECAR_KEY_ARGS=()
  pvk=$(sed -n 's/^programVK=0x//p' "$rec" | head -1); rootc=$(sed -n 's/^rootC=0x//p' "$rec" | head -1)
  [[ $pvk =~ ^[0-9a-f]{64}$ && $rootc =~ ^[0-9a-f]{64}$ ]] || fail "no recorded programVK and rootC in $rec"
  # The ZisK release the record was made with picks the key the sidecar checks proofs under. A record that names no release is refused;
  # any value goes to the sidecar as it is (without ZisK's "-alpha"), which stops before it listens if it does not know the release.
  release=$(sed -n 's/^zisk=//p' "$rec" | head -1)
  kind=plonk
  case $release in
    *-stark) kind=stark; release=${release%-stark} ;;
    *-fold*) fail "$rec: zisk=$release is a fold key, which a record does not name (a fold range is a key= line)" ;;
  esac
  release=${release%-alpha}
  [ -n "$release" ] || fail "$rec has no zisk= line: add the ZisK release the record's guest was built for (for example zisk=1.3.2-alpha)"
  while IFS= read -r line; do entries+=("$line"); done < <(sed -n 's/^key=//p' "$rec")
  if [ "${#entries[@]}" -gt 0 ]; then
    for entry in "${entries[@]}"; do
      [[ $entry =~ ^([0-9a-f]{64}):([0-9a-f]{64}):([0-9A-Za-z.+-]+)(@[0-9]*\.\.[0-9]*)?$ ]] \
        || fail "$rec: a key= line is not <programVK>:<rootC>:<release>[@<from>..<until>] (64 lowercase hex digits each, no 0x): $entry"
      sidecar_check_pair "$(sidecar_kind_of "${BASH_REMATCH[3]}")" "${BASH_REMATCH[1]}" "${BASH_REMATCH[2]}"
      SIDECAR_KEY_ARGS+=(--key "$entry")
    done
  elif [ "$kind" = stark ]; then
    sidecar_check_pair stark "$pvk" "$rootc"
    SIDECAR_KEY_ARGS=(--key "$pvk:$rootc:$release-stark")
  else
    SIDECAR_KEY_ARGS=(--program-vk "$pvk" --root-c "$rootc" --zisk-release "$release")
  fi
}
