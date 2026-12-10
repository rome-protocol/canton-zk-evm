#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# Packs the inputs of the blocks of some classes of a checked run (OUT/prove/, made by `diff.py check`) into a folder DEST that prove.sh takes as it is, with the hash of every input.
#
#   tests/frames/differential/pack-prove.sh OUT DEST [CLASS...]      (default classes: load65 load87 call14 mixed, the 100 load blocks of the final run)
#
# DEST/guest.elf, DEST/prove/<block>.bin, DEST/prove/index.tsv (the lines of the classes, in the run's order), DEST/prove/ELF.sha256, and
#   DEST/prove/inputs.sha256         one `sha256  prove/<block>.bin` line for each input, and `sha256  guest.elf`, in `sha256sum -c` form, run from DEST
#   DEST/prove/inputs.sha256.sha256  the SHA-256 of that file
# prove.sh checks them before it proves the first block. The script writes only inside DEST, which must not exist.
set -euo pipefail
fail() { echo "FAIL: $*" >&2; exit 1; }
OUT=$(cd "${1:?usage: pack-prove.sh OUT DEST [CLASS...]}" && pwd)
DEST=${2:?usage: pack-prove.sh OUT DEST [CLASS...]}
shift 2
CLASSES=("$@")
[ "${#CLASSES[@]}" -gt 0 ] || CLASSES=(load65 load87 call14 mixed)
[ -s "$OUT/prove/index.tsv" ] || fail "no $OUT/prove/index.tsv: run diff.py check first"
[ -s "$OUT/guest.elf" ] || fail "no $OUT/guest.elf"
[ ! -e "$DEST" ] || fail "$DEST exists"
want=$(tr -d '[:space:]' < "$OUT/prove/ELF.sha256")
have=$(sha256sum "$OUT/guest.elf" | cut -d' ' -f1)
[ "$want" = "$have" ] || fail "guest.elf is not the ELF the run was made for"
mkdir -p "$DEST/prove"
cp "$OUT/guest.elf" "$DEST/guest.elf"
cp "$OUT/prove/ELF.sha256" "$DEST/prove/ELF.sha256"
: > "$DEST/prove/index.tsv"
while IFS=$'\t' read -r file number hash class; do
  keep=0
  for c in "${CLASSES[@]}"; do [ "$class" = "$c" ] && keep=1; done
  [ "$keep" = 1 ] || continue
  cp "$OUT/prove/$file" "$DEST/prove/$file"
  printf '%s\t%s\t%s\t%s\n' "$file" "$number" "$hash" "$class" >> "$DEST/prove/index.tsv"
done < "$OUT/prove/index.tsv"
[ -s "$DEST/prove/index.tsv" ] || fail "no block of the classes ${CLASSES[*]}"
(
  cd "$DEST"
  { cut -f1 prove/index.tsv | sed 's|^|prove/|' | xargs sha256sum; sha256sum guest.elf; } > prove/inputs.sha256
  sha256sum prove/inputs.sha256 | cut -d' ' -f1 > prove/inputs.sha256.sha256
  sha256sum --quiet -c prove/inputs.sha256
)
echo "packed $(wc -l < "$DEST/prove/index.tsv" | tr -d ' ') blocks of ${CLASSES[*]} into $DEST: index sha256 $(cat "$DEST/prove/inputs.sha256.sha256")"
