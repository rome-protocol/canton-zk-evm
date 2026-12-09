#!/usr/bin/env bash
# The test of the checker: `lake comparator --paranoid` (Lean's kernel and the five other checkers the release bundles) must reject every sample in
# tests/attacks/Attack/, each for the reason listed below. Each sample is a small stand-in for a Proofs.lean that tries to pass a theorem it does not prove
# (the tricks found in review: an instance, the same instance added by run_meta, a #print axioms that prints nothing, an elaborator or a notation that
# changes what `≤` means, sorry, a weaker statement, an axiom, a declaration added with the kernel's check off, a redefined spec constant, `native_decide`
# on an `implemented_by`). Run by `formal/check.sh proof` after the real proofs were accepted, from formal/, with lake and bwrap on PATH.
set -euo pipefail
cd "$(dirname "$0")/.."
MISMATCH="Challenge and solution theorem statement do not match"
SORRY="Illegal axiom detected: 'sorryAx'"
# sample | challenge module | theorem | what the rejection must say
cases=(
  "LeInstance|OstiaMldsa.Challenge|ostia_mldsa.gas_monotone|$MISMATCH"
  "AddInstance|OstiaMldsa.Challenge|ostia_mldsa.gas_monotone|$MISMATCH"
  "PrintAxioms|OstiaMldsa.Challenge|ostia_mldsa.gas_monotone|$SORRY"
  "Binrel|OstiaMldsa.Challenge|ostia_mldsa.gas_monotone|$MISMATCH"
  "Notation3|OstiaMldsa.Challenge|ostia_mldsa.gas_monotone|$MISMATCH"
  "Sorry|OstiaMldsa.Challenge|ostia_mldsa.gas_monotone|$SORRY"
  "ExtraHypothesis|OstiaMldsa.Challenge|ostia_mldsa.gas_monotone|$MISMATCH"
  "Axiom|OstiaMldsa.Challenge|ostia_mldsa.gas_monotone|Challenge and solution constant kind don't match"
  "SelectTrue|OstiaSelect.Challenge|ostia_select.Proof.gates_exclusive|$MISMATCH"
  "SkipKernelTC|OstiaMldsa.Challenge|ostia_mldsa.gas_monotone|type mismatch in theorem ostia_mldsa.gas_monotone"
  "RedefinedSpec|OstiaMldsa.Challenge|ostia_mldsa.gas_monotone|Const does not match between challenge and target 'ostia_mldsa.Spec.gas'"
  "NativeDecide|OstiaMldsa.Challenge|ostia_mldsa.gas_monotone|Illegal axiom detected"
)
listed=$(printf '%s\n' "${cases[@]}" | cut -d'|' -f1 | sort)
present=$(find tests/attacks/Attack -maxdepth 1 -name '*.lean' -exec basename {} .lean \; | sort)
[ "$listed" = "$present" ] || { echo "FAIL: the samples in tests/attacks/Attack/ are not the ones this test lists" >&2; exit 1; }
cfg=$(mktemp); out=$(mktemp); trap 'rm -f "$cfg" "$out"' EXIT
failed=0
for c in "${cases[@]}"; do
  IFS='|' read -r sample challenge thm want <<< "$c"
  printf '{"challenge_module": "%s", "solution_module": "Attack.%s", "theorem_names": ["%s"], "permitted_axioms": ["propext", "Classical.choice", "Quot.sound"]}\n' \
    "$challenge" "$sample" "$thm" > "$cfg"
  rc=0
  lake comparator --paranoid --config "$cfg" > "$out" 2>&1 || rc=$?
  if [ "$rc" = 1 ] && grep -qF "$want" "$out"; then
    echo "rejected, as it must be: Attack.$sample ($want)"
  else
    echo "FAIL: Attack.$sample: exit $rc, and the output does not say \"$want\":" >&2
    tail -n 20 "$out" >&2
    failed=1
  fi
done
[ "$failed" = 0 ] || exit 1
echo "attacks: every sample rejected for its reason"
