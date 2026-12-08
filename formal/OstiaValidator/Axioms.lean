-- Prints the axioms each top theorem depends on. check.sh compares this output with axioms.txt.
import OstiaValidator.Proofs

#print axioms OstiaValidator.Proof.step_frame
#print axioms OstiaValidator.Proof.change_is_ok_and_callers
#print axioms OstiaValidator.Proof.failure_keeps_state
#print axioms OstiaValidator.Proof.uninstall_reverts
#print axioms OstiaValidator.Proof.installed_stays
#print axioms OstiaValidator.Proof.install_ok_iff
#print axioms OstiaValidator.Proof.replace_ok_iff
#print axioms OstiaValidator.Proof.replace_pointer_ok_iff
#print axioms OstiaValidator.Proof.ok_sets_callers_entry
#print axioms OstiaValidator.Proof.run_untouched
#print axioms OstiaValidator.Proof.run_installed_stays
#print axioms OstiaValidator.Proof.run_own_calls_only
