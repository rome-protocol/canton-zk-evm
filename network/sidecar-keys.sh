#!/usr/bin/env bash
# The key arguments a sidecar is started with, from a chain's record (state/net/guest.txt, or the recorded session). It is sourced by
# network/external/sidecar.sh and network/restart.sh, which define fail() and the variable ROOT, so that both start a sidecar on the same keys.
#
#   sidecar_key_args <record>   sets SIDECAR_KEY_ARGS (an array) to the arguments before --listen, and exits through fail() on a record it refuses.
#                               It also sets SIDECAR_NEEDS_PROOFS to 1 when the record has a STARK or fold key (0 for a PLONK record).
#   sidecar_proof_args          after sidecar_key_args: sets SIDECAR_PROOF_ARGS (an array, empty when no setting is given) to the proof arguments that
#                               follow --listen, from the settings below, and exits through fail() on a setting it refuses or when the record needs
#                               a proof store and the settings give none. The settings are variables of the shell that starts the sidecar:
#                                 CZE_PROOF_STORE=<dir> and CZE_PROOF_STORE_CAP=<bytes>    --proof-store, --proof-store-cap (together)
#                                 CZE_PROOF_PUT_LISTEN=<private ip:port> and CZE_PROOF_PUT_TOKEN_FILE=<path>   --proof-put-listen, --proof-put-token-file (together)
#                                 CZE_PROOF_SERVE=1                                          --serve-proofs
#                                 CZE_PROOF_PUT_RATE=<n>, CZE_PROOF_FETCH_BUDGET_MS=<n>, CZE_PROOF_RETENTION=<24h, 90m, 3600s>   the three tuning flags
#                                 CZE_PROOF_SOURCES="<https url with {sha}> ..."             one --proof-source each, in this order (a space between)
#                               The token file is given as a path and the script never reads it: the sidecar does.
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
# The pairs of PINS are the default genesis guest's; a chain with a guest of its own has other program keys, so an entry is also refused when its program
# key is the record's own programVK= of the other kind (a PLONK record's program key on a STARK or fold entry, a STARK record's on a PLONK entry).
# A record with a STARK or fold key is refused when no proof store and no put listener or source is given: a sidecar with no proof flag has no source of
# proofs and answers "no the proof is not available" for every block from N (a stall). The sidecar itself checks everything else (the release, the ranges,
# the rules of a list and of the proof flags).

sidecar_pin() { sed -n "s/^$1=0x//p" "$ROOT/PINS" | head -1; }

# The kind of a --key release text: plonk, stark or fold.
sidecar_kind_of() {
  case $1 in
    *-fold+*) echo fold ;;
    *-stark) echo stark ;;
    *) echo plonk ;;
  esac
}

# Refuses an entry whose pair is the other family's. $1: the kind, $2: the program key, $3: the root (64 hex digits each, no 0x), $4: the kind
# of the record's own programVK= (plonk or stark), $5: that program key.
sidecar_check_pair() {
  local kind=$1 pvk=$2 rootc=$3 reckind=$4 recpvk=$5 plonk_vk plonk_root blake_vk blake_root
  plonk_vk=$(sidecar_pin GUEST_PROGRAM_VK); plonk_root=$(sidecar_pin GUEST_ROOT_C)
  blake_vk=$(sidecar_pin GUEST_PROGRAM_VK_BLAKE3); blake_root=$(sidecar_pin BLAKE3_ROOT_C)
  [ -n "$plonk_vk" ] && [ -n "$plonk_root" ] && [ -n "$blake_vk" ] && [ -n "$blake_root" ] \
    || fail "PINS does not hold GUEST_PROGRAM_VK, GUEST_ROOT_C, GUEST_PROGRAM_VK_BLAKE3 and BLAKE3_ROOT_C"
  if [ "$kind" = plonk ]; then
    [ "$pvk" != "$blake_vk" ] && [ "$rootc" != "$blake_root" ] \
      || fail "a PLONK key carries the Blake3 pair (GUEST_PROGRAM_VK_BLAKE3 or BLAKE3_ROOT_C of PINS): the PLONK range has its own pair, GUEST_PROGRAM_VK and GUEST_ROOT_C"
    [ "$reckind" != stark ] || [ "$pvk" != "$recpvk" ] \
      || fail "a PLONK key carries the program key of the record's own STARK pair (programVK= of a zisk=...-stark record): the PLONK range has its own program key"
  else
    [ "$pvk" != "$plonk_vk" ] && [ "$rootc" != "$plonk_root" ] \
      || fail "a $kind key carries the PLONK pair (GUEST_PROGRAM_VK or GUEST_ROOT_C of PINS): the STARK range has its own pair, GUEST_PROGRAM_VK_BLAKE3 and BLAKE3_ROOT_C"
    [ "$reckind" != plonk ] || [ "$pvk" != "$recpvk" ] \
      || fail "a $kind key carries the program key of the record's own PLONK pair (programVK= of the record): the STARK range has its own program key, the chain's guest under the Blake3 key"
  fi
}

sidecar_key_args() {
  local rec=$1 pvk rootc release kind ekind line entries=() entry
  SIDECAR_KEY_ARGS=(); SIDECAR_NEEDS_PROOFS=0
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
      ekind=$(sidecar_kind_of "${BASH_REMATCH[3]}")
      sidecar_check_pair "$ekind" "${BASH_REMATCH[1]}" "${BASH_REMATCH[2]}" "$kind" "$pvk"
      [ "$ekind" = plonk ] || SIDECAR_NEEDS_PROOFS=1
      SIDECAR_KEY_ARGS+=(--key "$entry")
    done
  elif [ "$kind" = stark ]; then
    sidecar_check_pair stark "$pvk" "$rootc" "$kind" "$pvk"
    SIDECAR_NEEDS_PROOFS=1
    SIDECAR_KEY_ARGS=(--key "$pvk:$rootc:$release-stark")
  else
    SIDECAR_KEY_ARGS=(--program-vk "$pvk" --root-c "$rootc" --zisk-release "$release")
  fi
}

# The proof arguments of the settings in the header.
sidecar_proof_args() {
  local store=${CZE_PROOF_STORE:-} cap=${CZE_PROOF_STORE_CAP:-} put=${CZE_PROOF_PUT_LISTEN:-} token=${CZE_PROOF_PUT_TOKEN_FILE:-}
  local serve=${CZE_PROOF_SERVE:-0} rate=${CZE_PROOF_PUT_RATE:-} budget=${CZE_PROOF_FETCH_BUDGET_MS:-} retention=${CZE_PROOF_RETENTION:-} src sources=()
  SIDECAR_PROOF_ARGS=()
  read -r -a sources <<<"${CZE_PROOF_SOURCES:-}"
  if [ "$SIDECAR_NEEDS_PROOFS" = 1 ] && { [ -z "$store" ] || { [ -z "$put" ] && [ "${#sources[@]}" = 0 ]; }; }; then
    fail "the record has a STARK or fold key, and the sidecar has no proof store or no way to get a proof (it would refuse every block from the switch): set CZE_PROOF_STORE and CZE_PROOF_STORE_CAP, and CZE_PROOF_PUT_LISTEN with CZE_PROOF_PUT_TOKEN_FILE or CZE_PROOF_SOURCES (network/README.md, \"Switching the proof kind\", step 1)"
  fi
  [ -z "$store" ] || [[ $cap =~ ^[0-9]+$ ]] || fail "CZE_PROOF_STORE needs CZE_PROOF_STORE_CAP, a number of bytes"
  [ -n "$store" ] || { [ -z "$cap" ] && [ -z "$put" ] && [ -z "$token" ] && [ "$serve" = 0 ] && [ -z "$rate" ] && [ -z "$budget" ] && [ -z "$retention" ] && [ "${#sources[@]}" = 0 ]; } \
    || fail "the proof settings need CZE_PROOF_STORE and CZE_PROOF_STORE_CAP"
  [ -n "$store" ] || return 0
  [ "$serve" = 0 ] || [ "$serve" = 1 ] || fail "CZE_PROOF_SERVE is 0 or 1, not '$serve'"
  [ -n "$put" ] || [ -z "$token" ] || fail "CZE_PROOF_PUT_TOKEN_FILE needs CZE_PROOF_PUT_LISTEN"
  [ -n "$put" ] || [ "$serve" = 0 ] || fail "CZE_PROOF_SERVE needs CZE_PROOF_PUT_LISTEN"
  [ -n "$put" ] || [ -z "$rate" ] || fail "CZE_PROOF_PUT_RATE needs CZE_PROOF_PUT_LISTEN"
  [ -z "$put" ] || [ -n "$token" ] || fail "CZE_PROOF_PUT_LISTEN needs CZE_PROOF_PUT_TOKEN_FILE (the path of the file that holds the bearer token)"
  [ -z "$put" ] || [[ $put =~ ^[]0-9A-Za-z.:[-]+:[0-9]{2,5}$ ]] || fail "not an address:port: CZE_PROOF_PUT_LISTEN '$put'"
  [ -z "$token" ] || [ -f "$token" ] || fail "CZE_PROOF_PUT_TOKEN_FILE is not a file (it is the path of the token file, never the token): $token"
  [ -z "$rate" ] || [[ $rate =~ ^[0-9]+$ ]] || fail "CZE_PROOF_PUT_RATE is a number, not '$rate'"
  [ -z "$budget" ] || [[ $budget =~ ^[0-9]+$ ]] || fail "CZE_PROOF_FETCH_BUDGET_MS is a number of milliseconds, not '$budget'"
  [ "${#sources[@]}" -gt 0 ] || [ -z "$budget" ] || fail "CZE_PROOF_FETCH_BUDGET_MS needs CZE_PROOF_SOURCES"
  [ -z "$retention" ] || [[ $retention =~ ^[0-9]+[smh]$ ]] || fail "CZE_PROOF_RETENTION is a length of time such as 24h, 90m or 3600s, not '$retention'"
  for src in ${sources[@]+"${sources[@]}"}; do [[ $src == https://* ]] || fail "a CZE_PROOF_SOURCES entry is an https address: $src"; done
  SIDECAR_PROOF_ARGS=(--proof-store "$store" --proof-store-cap "$cap")
  if [ -n "$put" ]; then
    SIDECAR_PROOF_ARGS+=(--proof-put-listen "$put" --proof-put-token-file "$token")
    [ "$serve" = 0 ] || SIDECAR_PROOF_ARGS+=(--serve-proofs)
    [ -z "$rate" ] || SIDECAR_PROOF_ARGS+=(--proof-put-rate-per-minute "$rate")
  fi
  for src in ${sources[@]+"${sources[@]}"}; do SIDECAR_PROOF_ARGS+=(--proof-source "$src"); done
  [ -z "$budget" ] || SIDECAR_PROOF_ARGS+=(--proof-fetch-budget-ms "$budget")
  [ -z "$retention" ] || SIDECAR_PROOF_ARGS+=(--proof-retention-after-checkpoint "$retention")
  return 0
}
