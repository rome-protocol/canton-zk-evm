-- Prints the axioms each top theorem depends on. check.sh compares this output with axioms.txt.
import OstiaSelect.Proofs

#print axioms ostia_select.Proof.check_keys_spec
#print axioms ostia_select.Proof.pinned_spec
#print axioms ostia_select.Proof.covered_by_spec
#print axioms ostia_select.Proof.range_check_spec
#print axioms ostia_select.Proof.select_fold_spec
#print axioms ostia_select.Proof.leaf_gate_spec
#print axioms ostia_select.Proof.fold_gate_spec
#print axioms ostia_select.Proof.leaf_disjoint
#print axioms ostia_select.Proof.plonk_stark_disjoint
#print axioms ostia_select.Proof.pinned_accepts
#print axioms ostia_select.Proof.select_fold_accepts
#print axioms ostia_select.Proof.fold_window_inside
#print axioms ostia_select.Proof.gates_exclusive
