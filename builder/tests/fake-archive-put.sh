#!/usr/bin/env bash
# Stands in for the archive put command: <file> <class> <sha256>. It copies the file into $FAKE_ARCHIVE_DIR/<class>/<sha256> (the archive path of the
# class: a leaf by its hash, a block manifest at $CZE_ARCHIVE_NAME), refuses to overwrite an object with other bytes, checks the SHA-256, and logs the call to $FAKE_LOG.
# FAKE_ARCHIVE_FAILS=<n> (a file holding a count) fails the first n calls, as a store that is down.
set -euo pipefail
[ $# -eq 3 ] || { echo "usage: $0 file class sha256" >&2; exit 2; }
file=$1 cls=$2 sha=$3
echo "archive-put $cls $sha name=${CZE_ARCHIVE_NAME:-} number=${CZE_ARCHIVE_NUMBER:-}" >> "${FAKE_LOG:?}"
if [ -n "${FAKE_ARCHIVE_FAILS:-}" ] && [ -s "$FAKE_ARCHIVE_FAILS" ]; then
  left=$(cat "$FAKE_ARCHIVE_FAILS")
  if [ "$left" -gt 0 ]; then echo $((left - 1)) > "$FAKE_ARCHIVE_FAILS"; echo "the store is down" >&2; exit 1; fi
fi
[ "$(python3 -c 'import hashlib,sys;print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$file")" = "$sha" ] || { echo "hash mismatch" >&2; exit 1; }
case "$cls" in
  leaf) dest="${FAKE_ARCHIVE_DIR:?}/leaf/${sha:0:2}/$sha" ;;
  block) dest="${FAKE_ARCHIVE_DIR:?}/${CZE_ARCHIVE_NAME:?}" ;;
  fold) dest="${FAKE_ARCHIVE_DIR:?}/fold/${sha:0:2}/$sha" ;;
  shadow) dest="${FAKE_ARCHIVE_DIR:?}/shadow/${sha:0:2}/$sha" ;;
  *) echo "unknown class $cls" >&2; exit 2 ;;
esac
mkdir -p "$(dirname "$dest")"
if [ -e "$dest" ]; then cmp -s "$file" "$dest" || { echo "refusing to overwrite $dest" >&2; exit 1; }; exit 0; fi
cp "$file" "$dest"
