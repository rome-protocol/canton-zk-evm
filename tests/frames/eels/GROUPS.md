# Groups of EELS's EIP-8141 tests under the Ostia fork

Written by `groups.py` from EELS's sources as pinned and the port. A function in both is carried (often with cases changed), one only
in the first is dropped (with its reason), one only in the second is new. The groups: 1 the three verifiers' own behaviour; 2 claims to
their addresses; 3 default-code approval; 4 the canonical paymaster; 5 tests for any protocol verifier or claim, pointed at `0x7713` and
`0x7714`; 6 everything else, with the sender replaced. `README.md` says what each group became.

| Group | carried | dropped | new |
|---|---|---|---|
| 1 | 0 | 4 | 0 |
| 2 | 0 | 0 | 1 |
| 3 | 11 | 6 | 2 |
| 4 | 1 | 0 | 0 |
| 5 | 64 | 8 | 3 |
| 6 | 102 | 22 | 0 |
| all | 178 | 40 | 6 |

| Group | File | Function | What became of it |
|---|---|---|---|
| 1 | `test_proof_frames.py` | `test_committed_protocol_verifier_claim` | dropped: the commit flag is gone at the pinned revision of the EIP (bit 3 is reserved) |
| 1 | `test_proof_frames.py` | `test_protocol_verifier_claims` | dropped: every case is one verifier's own variant; its ML-DSA counterpart is `test_mldsa_claims` |
| 1 | `test_proof_frames.py` | `test_secp256k1_claim_proved_by_two_signatures` | dropped: two valid signatures of one digest: the framework's ML-DSA signer is deterministic |
| 1 | `test_proof_frames.py` | `test_secp256k1_proof_of_another_account` | dropped: secp256k1's own rules |
| 2 | `test_ostia_refusals.py` | `test_claim_to_the_eips_verifiers` | new |
| 3 | `test_approval_edges.py` | `test_default_code_approval_refusals` | carried |
| 3 | `test_approval_edges.py` | `test_default_code_approves_only_in_verify_frame` | dropped: default code never approves, so there is no mode it approves in |
| 3 | `test_approval_edges.py` | `test_default_code_takes_data_outside_verify_frame` | carried |
| 3 | `test_approval_edges.py` | `test_second_payment_approval_refused` | carried |
| 3 | `test_frame_transactions.py` | `test_eoa_paymaster` | carried |
| 3 | `test_frame_transactions.py` | `test_verify_frame_reverts` | carried |
| 3 | `test_gas_settlement.py` | `test_calldata_floor_with_state_gas` | carried |
| 3 | `test_ostia_refusals.py` | `test_codeless_sponsor_verify_frame_reverts` | new |
| 3 | `test_ostia_refusals.py` | `test_eoa_verify_frame_reverts` | new |
| 3 | `test_proof_frames.py` | `test_contract_verifier_without_code` | carried |
| 3 | `test_proof_frames.py` | `test_default_code_claim` | dropped: an account without code cannot approve; the rule is `test_eoa_verify_frame_reverts` |
| 3 | `test_proof_frames.py` | `test_default_code_frame_data` | dropped: as above |
| 3 | `test_proof_frames.py` | `test_default_code_gas` | dropped: as above |
| 3 | `test_proof_frames.py` | `test_default_code_of_p256_account` | dropped: as above |
| 3 | `test_proof_frames.py` | `test_default_code_without_proofs` | dropped: as above |
| 3 | `test_target_resolution.py` | `test_default_code_entry_gas_shortfall` | carried |
| 3 | `test_target_resolution.py` | `test_precompile_target` | carried |
| 3 | `test_target_resolution.py` | `test_verify_frame_delegated_to_precompile_target` | carried |
| 3 | `test_warmth.py` | `test_payer_warm_after_default_code_payment_approval` | carried |
| 4 | `test_proof_accounts.py` | `test_reference_paymaster_pay_path` | carried |
| 5 | `test_approval_edges.py` | `test_default_code_claim_of_frame_target` | carried |
| 5 | `test_approval_edges.py` | `test_default_code_refuses_explicit_digest_proof` | carried |
| 5 | `test_block_access_lists.py` | `test_bal_atomic_batch_skipped_frame_absent` | dropped: Osaka has no block access list (EIP-7928) |
| 5 | `test_block_access_lists.py` | `test_bal_atomic_batch_write` | dropped: Osaka has no block access list (EIP-7928) |
| 5 | `test_block_access_lists.py` | `test_bal_frame_revert_write_dropped` | dropped: Osaka has no block access list (EIP-7928) |
| 5 | `test_block_access_lists.py` | `test_bal_proof_frame_accounts` | dropped: Osaka has no block access list (EIP-7928) |
| 5 | `test_block_access_lists.py` | `test_bal_protocol_verifier_target_entry_charge` | dropped: Osaka has no block access list (EIP-7928) |
| 5 | `test_block_access_lists.py` | `test_bal_protocol_verifier_touched` | dropped: Osaka has no block access list (EIP-7928) |
| 5 | `test_block_access_lists.py` | `test_bal_sponsored_payer_and_sender` | dropped: Osaka has no block access list (EIP-7928) |
| 5 | `test_block_access_lists.py` | `test_bal_unaffordable_designation_absent` | dropped: Osaka has no block access list (EIP-7928) |
| 5 | `test_fork_transition.py` | `test_protocol_verifier_address_across_the_fork` | carried |
| 5 | `test_hasclaim.py` | `test_hasclaim_after_reverted_execution` | carried |
| 5 | `test_hasclaim.py` | `test_hasclaim_claim_set` | carried |
| 5 | `test_hasclaim.py` | `test_hasclaim_gas` | carried |
| 5 | `test_hasclaim.py` | `test_hasclaim_in_frame_modes` | carried |
| 5 | `test_hasclaim.py` | `test_hasclaim_in_initcode` | carried |
| 5 | `test_hasclaim.py` | `test_hasclaim_in_nested_call` | carried |
| 5 | `test_hasclaim.py` | `test_hasclaim_operands` | carried |
| 5 | `test_hasclaim.py` | `test_hasclaim_stack` | carried |
| 5 | `test_hasclaim.py` | `test_hasclaim_verifier_of_null_target_proof` | carried |
| 5 | `test_hasclaim.py` | `test_hasclaim_without_proof_frames` | carried |
| 5 | `test_ostia_refusals.py` | `test_eips_verifier_addresses_are_ordinary` | new |
| 5 | `test_ostia_refusals.py` | `test_mldsa_claims` | new |
| 5 | `test_ostia_refusals.py` | `test_no_claim_account_needs_no_proof` | new |
| 5 | `test_proof_accounts.py` | `test_account_attests_hash` | carried |
| 5 | `test_proof_accounts.py` | `test_account_deploys_itself` | carried |
| 5 | `test_proof_accounts.py` | `test_account_rejects_other_claims` | carried |
| 5 | `test_proof_accounts.py` | `test_eoa_migrates_to_account` | carried |
| 5 | `test_proof_accounts.py` | `test_self_destructed_new_account_replays_its_transaction` | carried |
| 5 | `test_proof_accounts.py` | `test_threshold_account_counts_signers` | carried |
| 5 | `test_proof_frames.py` | `test_contract_verifier_wrapping_signature_precompile` | carried |
| 5 | `test_proof_frames.py` | `test_frameparam_of_proof_frames` | carried |
| 5 | `test_proof_frames.py` | `test_protocol_verifier_charged_in_each_proof_frame` | carried |
| 5 | `test_proof_frames.py` | `test_protocol_verifier_cold_after_its_proof_frame` | carried |
| 5 | `test_proof_frames.py` | `test_protocol_verifier_gas` | carried |
| 5 | `test_proof_frames.py` | `test_protocol_verifier_in_several_transactions` | carried |
| 5 | `test_proof_frames.py` | `test_pure_context_call_to_precompile` | carried |
| 5 | `test_proof_frames.py` | `test_pure_context_staticcall` | carried |
| 5 | `test_proof_frames.py` | `test_pure_context_staticcall_to_protocol_verifier` | carried |
| 5 | `test_proof_frames.py` | `test_receipts_of_several_proof_frames` | carried |
| 5 | `test_proof_frames.py` | `test_sig_hash_covers_proof_claims` | carried |
| 5 | `test_proof_frames.py` | `test_verifier_delegated_to_protocol_verifier` | carried |
| 5 | `test_protocol_verifier_calls.py` | `test_call_to_account_delegating_to_verifier` | carried |
| 5 | `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | carried |
| 5 | `test_protocol_verifier_calls.py` | `test_transaction_to_verifier` | carried |
| 5 | `test_protocol_verifier_calls.py` | `test_verifier_call_at_depth` | carried |
| 5 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_all_gas` | carried |
| 5 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | carried |
| 5 | `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | carried |
| 5 | `test_protocol_verifier_calls.py` | `test_verifier_call_from_initcode` | carried |
| 5 | `test_protocol_verifier_calls.py` | `test_verifier_call_in_atomic_batch` | carried |
| 5 | `test_protocol_verifier_calls.py` | `test_verifier_call_with_value` | carried |
| 5 | `test_protocol_verifier_calls.py` | `test_verify_frame_calling_verifier` | carried |
| 5 | `test_target_resolution.py` | `test_delegated_to_protocol_verifier_target` | carried |
| 5 | `test_target_resolution.py` | `test_proof_frame_verifier_next_to_the_protocol_verifiers` | carried |
| 5 | `test_target_resolution.py` | `test_protocol_verifier_neighbour` | carried |
| 5 | `test_target_resolution.py` | `test_protocol_verifier_target` | carried |
| 5 | `test_target_resolution.py` | `test_protocol_verifier_target_unrolls_batch` | carried |
| 5 | `test_target_resolution.py` | `test_verify_frame_protocol_verifier_target` | carried |
| 5 | `test_target_resolution.py` | `test_verify_frame_sender_delegated_to_protocol_verifier` | carried |
| 5 | `test_target_resolution.py` | `test_verify_frame_target_above_the_precompile_gap` | carried |
| 5 | `test_target_resolution.py` | `test_verify_frame_target_inside_the_precompile_gap` | carried |
| 5 | `test_value_transfer.py` | `test_value_transfer_to_protocol_verifier` | carried |
| 5 | `test_verifier_address_state.py` | `test_call_ignores_code_at_verifier` | carried |
| 5 | `test_verifier_address_state.py` | `test_call_ignores_delegation_at_verifier` | carried |
| 5 | `test_verifier_address_state.py` | `test_proof_frame_ignores_code_at_verifier` | carried |
| 5 | `test_verifier_address_state.py` | `test_selfdestruct_to_verifier` | carried |
| 5 | `test_verifier_address_state.py` | `test_target_ignores_delegation_at_verifier` | carried |
| 5 | `test_verifier_address_state.py` | `test_verifier_address_as_sender` | carried |
| 5 | `test_verifier_address_state.py` | `test_verifier_as_coinbase_of_its_proof` | carried |
| 5 | `test_warmth.py` | `test_protocol_verifier_as_coinbase_is_warm` | carried |
| 5 | `test_warmth.py` | `test_protocol_verifier_in_access_list_is_warm` | carried |
| 5 | `test_warmth.py` | `test_protocol_verifier_is_cold` | carried |
| 5 | `test_warmth.py` | `test_verifier_call_access_charge` | carried |
| 5 | `test_warmth.py` | `test_warmth_from_failed_verifier_call` | carried |
| 6 | `test_admission_validity.py` | `test_admission_constraints` | carried |
| 6 | `test_admission_validity.py` | `test_block_capacity_reservations` | carried |
| 6 | `test_admission_validity.py` | `test_nonce_at_maximum` | carried |
| 6 | `test_approval_edges.py` | `test_approve_in_library_code` | carried |
| 6 | `test_approval_edges.py` | `test_approve_memory_expansion_gas` | carried |
| 6 | `test_approval_edges.py` | `test_approve_reached_through_another_contract` | carried |
| 6 | `test_approval_edges.py` | `test_approve_return_data` | carried |
| 6 | `test_approval_edges.py` | `test_code_after_approve_does_not_run` | carried |
| 6 | `test_approval_edges.py` | `test_execution_approval_refused_once_granted` | carried |
| 6 | `test_approval_edges.py` | `test_max_cost_collected_at_payment_approval` | carried |
| 6 | `test_approval_edges.py` | `test_max_cost_collected_within_approving_frame` | carried |
| 6 | `test_approval_edges.py` | `test_scope_beyond_frame_flags_refused` | carried |
| 6 | `test_approval_edges.py` | `test_sender_creation_shortfall_halts_payment_approval` | dropped: the sender must have code to approve execution, so it is never dead at a payment approval (P2 ii cannot be reached) |
| 6 | `test_approval_edges.py` | `test_split_approval_order` | carried |
| 6 | `test_approve_balance.py` | `test_payer_balance_covers_max_cost` | carried |
| 6 | `test_approve_balance.py` | `test_payment_approval_reads_balance_after_top_up` | carried |
| 6 | `test_approve_balance.py` | `test_payment_approval_reads_balance_after_transfer` | carried |
| 6 | `test_approve_balance.py` | `test_sender_balance_covers_max_cost` | carried |
| 6 | `test_blob_introspection.py` | `test_blob_introspection` | dropped: blob versioned hashes must be empty (P6) |
| 6 | `test_blob_introspection.py` | `test_blob_introspection_in_verify_frame` | dropped: blob versioned hashes must be empty (P6) |
| 6 | `test_blob_introspection.py` | `test_blob_transaction_with_contract_verifier` | dropped: blob versioned hashes must be empty (P6) |
| 6 | `test_blob_limits.py` | `test_frame_and_blob_txs_against_the_block_blob_limit` | dropped: blob versioned hashes must be empty (P6) |
| 6 | `test_blob_network_wrapper.py` | `test_get_blobs_of_frame_and_blob_txs` | dropped: blob versioned hashes must be empty (P6) |
| 6 | `test_blob_network_wrapper.py` | `test_get_blobs_of_frame_txs` | dropped: blob versioned hashes must be empty (P6) |
| 6 | `test_blob_network_wrapper.py` | `test_reject_frame_tx_network_wrapper_in_block` | dropped: blob versioned hashes must be empty (P6) |
| 6 | `test_contract_deployment.py` | `test_expiry_verifier_deployment` | carried |
| 6 | `test_expiry_verifier.py` | `test_expiry_verifier_as_proof_verifier` | carried |
| 6 | `test_expiry_verifier.py` | `test_expiry_verifier_frame` | carried |
| 6 | `test_fee_budget.py` | `test_escrow` | carried |
| 6 | `test_fee_budget.py` | `test_gasprice` | carried |
| 6 | `test_fee_budget.py` | `test_max_fee_boundary` | carried |
| 6 | `test_fee_budget.py` | `test_max_fee_checked_before_frames` | carried |
| 6 | `test_fee_budget.py` | `test_tip_settlement` | carried |
| 6 | `test_fork_transition.py` | `test_expiry_frame_in_first_post_fork_block` | carried |
| 6 | `test_frame_transactions.py` | `test_approve_inside_staticcall` | carried |
| 6 | `test_frame_transactions.py` | `test_approve_payment_inside_staticcall` | carried |
| 6 | `test_frame_transactions.py` | `test_atomic_batch_rollback` | carried |
| 6 | `test_frame_transactions.py` | `test_call_revert_above_approve_discards_the_approval` | carried |
| 6 | `test_frame_transactions.py` | `test_contract_sender_approves` | carried |
| 6 | `test_frame_transactions.py` | `test_frame_revert_discards_the_approval_it_granted` | carried |
| 6 | `test_frame_transactions.py` | `test_refused_approval_charges_memory_expansion` | carried |
| 6 | `test_frame_transactions.py` | `test_refused_approval_reverts_only_its_call_frame` | carried |
| 6 | `test_frame_transactions.py` | `test_sender_frame_before_approval` | carried |
| 6 | `test_gas_settlement.py` | `test_batch_unroll_refill_restores_spent_gas` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| 6 | `test_gas_settlement.py` | `test_frame_revert_refill_restores_spent_gas` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| 6 | `test_gas_settlement.py` | `test_storage_refund_settlement` | carried |
| 6 | `test_introspection.py` | `test_framedatacopy` | carried |
| 6 | `test_introspection.py` | `test_framedataload` | carried |
| 6 | `test_introspection.py` | `test_frameparam` | carried |
| 6 | `test_introspection.py` | `test_frameparam_atomic_batch_set` | carried |
| 6 | `test_introspection.py` | `test_frameparam_gas_used` | carried |
| 6 | `test_introspection.py` | `test_frameparam_halts` | carried |
| 6 | `test_introspection.py` | `test_frameparam_resolved_target` | carried |
| 6 | `test_introspection.py` | `test_introspection_halts` | carried |
| 6 | `test_introspection.py` | `test_txparam` | carried |
| 6 | `test_introspection.py` | `test_txparam_sender_and_sig_hash` | carried |
| 6 | `test_introspection.py` | `test_txparam_state_gas_left` | carried |
| 6 | `test_proof_frames.py` | `test_contract_verifier_calldata` | carried |
| 6 | `test_proof_frames.py` | `test_contract_verifier_charged_cold` | carried |
| 6 | `test_proof_frames.py` | `test_contract_verifier_outcome` | carried |
| 6 | `test_proof_frames.py` | `test_leading_proof_frames` | carried |
| 6 | `test_proof_frames.py` | `test_non_verify_frame_cannot_read_proof` | carried |
| 6 | `test_proof_frames.py` | `test_non_verify_frame_cannot_read_proof_in_nested_call` | carried |
| 6 | `test_proof_frames.py` | `test_other_precompile_as_verifier` | carried |
| 6 | `test_proof_frames.py` | `test_proof_frame_static_constraints` | carried |
| 6 | `test_proof_frames.py` | `test_proof_frame_static_constraints_transaction` | carried |
| 6 | `test_proof_frames.py` | `test_proof_frame_warms_nothing_for_later_frames` | carried |
| 6 | `test_proof_frames.py` | `test_proof_frame_warms_nothing_for_later_proofs` | carried |
| 6 | `test_proof_frames.py` | `test_proof_frames_in_one_block` | carried |
| 6 | `test_proof_frames.py` | `test_pure_context_opcodes` | carried |
| 6 | `test_proof_frames.py` | `test_sender_as_verifier` | carried |
| 6 | `test_proof_frames.py` | `test_sig_hash_elides_proofs` | carried |
| 6 | `test_proof_frames.py` | `test_verify_frame_cannot_read_proof` | carried |
| 6 | `test_proof_frames.py` | `test_verify_frame_cannot_read_proof_in_nested_call` | carried |
| 6 | `test_state_gas.py` | `test_approve_creates_sender` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| 6 | `test_state_gas.py` | `test_approve_sender_creation_unaffordable` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| 6 | `test_state_gas.py` | `test_batch_unroll_restores_refilled_receipt` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| 6 | `test_state_gas.py` | `test_call_revert_restores_refilled_receipt` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| 6 | `test_state_gas.py` | `test_cross_frame_refill` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| 6 | `test_state_gas.py` | `test_frame_revert_restores_refilled_receipt` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| 6 | `test_state_gas.py` | `test_refill_after_intermediate_modification` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| 6 | `test_state_gas.py` | `test_reversion_restores_charge_ownership` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| 6 | `test_state_gas.py` | `test_same_frame_refill` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| 6 | `test_state_gas.py` | `test_state_gas_exhaustion` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| 6 | `test_static_validity.py` | `test_expiry_verifier_constraints` | carried |
| 6 | `test_static_validity.py` | `test_expiry_verifier_constraints_transaction` | carried |
| 6 | `test_static_validity.py` | `test_frame_constraints` | carried |
| 6 | `test_static_validity.py` | `test_frame_constraints_transaction` | carried |
| 6 | `test_static_validity.py` | `test_gas_limit_cap_exempts_state_gas` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| 6 | `test_static_validity.py` | `test_gas_limit_cap_exempts_state_gas_transaction` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| 6 | `test_static_validity.py` | `test_gas_limit_cap_from_calldata_floor` | carried |
| 6 | `test_static_validity.py` | `test_gas_limit_cap_from_calldata_floor_transaction` | carried |
| 6 | `test_static_validity.py` | `test_gas_limit_cap_from_frame_gas` | carried |
| 6 | `test_static_validity.py` | `test_gas_limit_cap_from_frame_gas_transaction` | carried |
| 6 | `test_static_validity.py` | `test_invalid_tx_fields` | carried |
| 6 | `test_static_validity.py` | `test_invalid_tx_fields_transaction` | carried |
| 6 | `test_static_validity.py` | `test_zero_address_sender` | carried |
| 6 | `test_static_validity.py` | `test_zero_address_sender_transaction` | carried |
| 6 | `test_target_resolution.py` | `test_dead_target_entry_charge` | carried |
| 6 | `test_target_resolution.py` | `test_delegated_target_entry_charge` | carried |
| 6 | `test_target_resolution.py` | `test_delegated_to_precompile_target` | carried |
| 6 | `test_target_resolution.py` | `test_entry_charge_halt_unrolls_batch` | carried |
| 6 | `test_target_resolution.py` | `test_frame_entry_gas_boundary` | carried |
| 6 | `test_target_resolution.py` | `test_precompile_target_rejecting_its_input` | carried |
| 6 | `test_target_resolution.py` | `test_verify_frame_precompile_rejecting_its_input` | carried |
| 6 | `test_transaction_hash.py` | `test_transaction_hash_covers_proofs` | carried |
| 6 | `test_transaction_hash.py` | `test_transaction_hash_vectors` | carried |
| 6 | `test_transient_storage.py` | `test_transient_storage_discarded_after_failed_frame` | carried |
| 6 | `test_transient_storage.py` | `test_transient_storage_discarded_before_verify_frame` | carried |
| 6 | `test_transient_storage.py` | `test_transient_storage_discarded_between_atomic_batch_frames` | carried |
| 6 | `test_transient_storage.py` | `test_transient_storage_discarded_between_frames` | carried |
| 6 | `test_transient_storage.py` | `test_transient_storage_discarded_for_called_account` | carried |
| 6 | `test_value_transfer.py` | `test_value_transfer` | carried |
| 6 | `test_value_transfer.py` | `test_value_transfer_exceeding_balance` | carried |
| 6 | `test_value_transfer.py` | `test_value_transfer_exceeding_balance_to_precompile_delegate` | carried |
| 6 | `test_verify_frame_static.py` | `test_verify_frame_nested_call_is_static` | carried |
| 6 | `test_verify_frame_static.py` | `test_verify_frame_runs_as_staticcall` | carried |
| 6 | `test_warmth.py` | `test_coinbase_is_warm` | carried |
| 6 | `test_warmth.py` | `test_frame_target_entry_charge` | carried |
| 6 | `test_warmth.py` | `test_origin_warmth_by_frame_mode` | carried |
| 6 | `test_warmth.py` | `test_precompile_is_warm` | carried |
| 6 | `test_warmth.py` | `test_sender_is_warm` | carried |
| 6 | `test_warmth.py` | `test_warmth_carry_to_next_frame` | carried |
| 6 | `test_warmth.py` | `test_warmth_from_inner_call` | carried |
