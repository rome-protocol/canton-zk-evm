#!/usr/bin/env bash
# The template and choice coverage of one package's Daml Script tests, and the check that no choice that has tests loses them.
#   daml/coverage/run.sh canton-zk-evm|ostia-twin|otc-venue|ostia-seat  OUT_DIR  [--write-baseline]
# test.sh runs the tests against the package's DAR (a data-dependency of the test package), and `dpm test --show-coverage` counts only the templates
# of the test package itself. So the coverage run compiles the package's source (and its stub-form sidecar module) into the test package, beside the tests:
# the same tests on the same source, counted. It is a second run of the tests, not a replacement for test.sh.
# Writes OUT_DIR/<package>.txt (the whole output of dpm test) and OUT_DIR/<package>.summary.txt, and exits 1 when a baseline choice has lost its tests.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
pkg=${1:?usage: run.sh PACKAGE OUT_DIR [--write-baseline]}
out=${2:?usage: run.sh PACKAGE OUT_DIR [--write-baseline]}
shift 2
mkdir -p "$out"
dars=$root/daml/dars
case $pkg in
  canton-zk-evm)
    "$root/daml/build.sh" stub >&2
    dir=$root/daml; srcdirs=("$dir/src"); sidecar=$dir/sidecar/stub.daml; sidecar_to=Zk/Sidecar.daml; extra=()
    seat=$dir/dist/ostia-seat-stub.dar; twin=$root/apps/twin/dist/ostia-twin-0.1.0.dar ;;
  ostia-twin)
    dir=$root/apps/twin; srcdirs=("$dir/src"); sidecar=; sidecar_to=; extra=(); seat=; twin= ;;
  otc-venue)
    dir=$root/apps/otc; srcdirs=("$dir/src"); sidecar=; sidecar_to=; extra=(); seat=; twin= ;;
  ostia-seat)
    dir=$root/daml-seat; srcdirs=("$dir/src"); sidecar=$dir/sidecar/stub.daml; sidecar_to=Ostia/SeatSidecar.daml; extra=("$dir/caller/src"); seat=; twin= ;;
  *) echo "unknown package $pkg" >&2; exit 2 ;;
esac
t=$dir/build/coverage
rm -rf "$t"; mkdir -p "$t/src"
for s in "${srcdirs[@]}" "$dir/test/src" ${extra[@]+"${extra[@]}"}; do cp -r "$s/." "$t/src/"; done
if [ -n "$sidecar" ]; then mkdir -p "$t/src/$(dirname "$sidecar_to")"; cp "$sidecar" "$t/src/$sidecar_to"; fi
# The test package's own daml.yaml, without the package's DAR: its source is in the package now.
grep -v '__DAR__' "$dir/test/daml.yaml" | sed "s|__DARS__|$dars|; s|__SEAT__|$seat|; s|__TWIN__|$twin|" > "$t/daml.yaml"
(cd "$t" && dpm test --show-coverage) 2>&1 | tee "$out/$pkg.txt"
python3 -I "$here/check.py" "$pkg" "$out/$pkg.txt" "$here/$pkg.covered" "${srcdirs[@]}" "$@" | tee "$out/$pkg.summary.txt"
