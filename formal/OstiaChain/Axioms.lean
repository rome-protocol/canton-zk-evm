-- Prints the axioms each top theorem depends on. check.sh compares this output with axioms.txt.
import OstiaChain.Proofs

#print axioms OstiaChain.ratchet
#print axioms OstiaChain.never_unset
#print axioms OstiaChain.never_unset_steps
#print axioms OstiaChain.addSeat_needs_chain
#print axioms OstiaChain.seats_after_chain
#print axioms OstiaChain.log_iff_chain
#print axioms OstiaChain.inv_reachable
#print axioms OstiaChain.link_recurrence
#print axioms OstiaChain.chain_links
#print axioms OstiaChain.chain_inj
#print axioms OstiaChain.histories_agree
#print axioms OstiaChain.histories_agree_same_chain
#print axioms OstiaChain.window_iff
#print axioms OstiaChain.checkpoint_binds
#print axioms OstiaChain.window_complete
