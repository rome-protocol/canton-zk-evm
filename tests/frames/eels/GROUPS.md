# Groups of EELS's EIP-8141 tests under the Ostia fork

Written by `groups.py` from the table `groups.tsv`, which was settled by reading each test, held to EELS's sources as pinned, to the
port and to the ids both collect (it fails when they disagree). `CASES.md` is the same for each case. The groups:

1. the three verifiers' own behaviour (`0x81a1` secp256k1, `0x81a2` P-256, `0x81a3` leanSPHINCS).
2. claims to `0x81a1`, `0x81a2` and `0x81a3`: refusal tests, each beside a valid twin.
3. default-code approval: refusal tests (an account without code cannot approve), each beside a valid twin.
4. the canonical paymaster: a refusal test beside its valid twin.
5. tests that hold for any protocol verifier or any claim, pointed at `0x7713` and `0x7714`.
6. everything else, with the sender replaced.

A function is *carried* (often with cases changed), *renamed* (the same rule under another name), *dropped* (with its reason) or
*new*. Of EELS's 218 functions the port carries or renames the ones that remain, and its own tests are new.

| Group | carried | renamed | dropped | new |
|---|---|---|---|---|
| 1 | 0 | 0 | 1 | 0 |
| 2 | 0 | 0 | 0 | 1 |
| 3 | 5 | 0 | 6 | 2 |
| 4 | 1 | 0 | 0 | 0 |
| 5 | 61 | 2 | 9 | 2 |
| 6 | 111 | 0 | 22 | 1 |
| all | 178 | 2 | 38 | 6 |

EELS's sources hold 218 test functions; the port holds 186.

## Group 1: the three verifiers' own behaviour (`0x81a1` secp256k1, `0x81a2` P-256, `0x81a3` leanSPHINCS)

| File | Function | What became of it |
|---|---|---|
| `test_proof_frames.py` | `test_protocol_verifier_claims` | dropped: every case is one of the three verifiers' own variants (input layouts, signature and point rules, malleability); the ML-DSA counterpart is `test_mldsa_claims` |

## Group 2: claims to `0x81a1`, `0x81a2` and `0x81a3`: refusal tests, each beside a valid twin

| File | Function | What became of it | Refusal cases | Valid twin |
|---|---|---|---|---|
| `test_ostia_refusals.py` | `test_claim_to_the_eips_verifiers` | new: a proof frame to each of `0x81a1`, `0x81a2` and `0x81a3` with the EIP's own valid proof (AR14), beside an ML-DSA proof | `claim_to_0x81a[123]` | `mldsa65_valid_twin` |

## Group 3: default-code approval: refusal tests (an account without code cannot approve), each beside a valid twin

| File | Function | What became of it | Refusal cases | Valid twin |
|---|---|---|---|---|
| `test_approval_edges.py` | `test_default_code_approval_refusals` | carried | `payment_before_execution|second_payment_approval|second_execution_approval|execution_and_payment_after_execution` | `execution_then_payment` |
| `test_approval_edges.py` | `test_default_code_approves_only_in_verify_frame` | dropped: default code never approves in rule set 1 (an account without code reverts at `VERIFY`), so there is no mode it approves in; `test_default_code_takes_data_outside_verify_frame` keeps the other half, and the refusal is `test_codeless_sponsor_verify_frame_reverts` | `` | `` |
| `test_approval_edges.py` | `test_default_code_claim_of_frame_target` | carried | `payer_without_proof|sender_without_proof` | `sender_pays_on_one_proof|payer_pays_on_own_proof` |
| `test_approval_edges.py` | `test_default_code_refuses_explicit_digest_proof` | carried | `explicit_digest` | `sig_hash_valid_twin` |
| `test_approval_edges.py` | `test_default_code_takes_data_outside_verify_frame` | carried | `-` | `-` |
| `test_ostia_refusals.py` | `test_codeless_sponsor_verify_frame_reverts` | new: the same for a sponsor without code, beside a sponsor that approves | `codeless_payer_default_code_reverts` | `account_payer_valid_twin` |
| `test_ostia_refusals.py` | `test_eoa_verify_frame_reverts` | new: the `VERIFY` frame of an account without code reverts (`ar14-eoa-verify-reverts`), beside an account that approves | `eoa_sender_default_code_reverts` | `account_sender_valid_twin` |
| `test_proof_frames.py` | `test_default_code_claim` | dropped: default code approves only on a secp256k1 claim, which no valid transaction proves in rule set 1 (AR14); the refusal is `test_eoa_verify_frame_reverts` | `` | `` |
| `test_proof_frames.py` | `test_default_code_frame_data` | dropped: default code approves only on a secp256k1 claim, which no valid transaction proves in rule set 1 (AR14); the refusal is `test_eoa_verify_frame_reverts` | `` | `` |
| `test_proof_frames.py` | `test_default_code_gas` | dropped: default code approves only on a secp256k1 claim, which no valid transaction proves in rule set 1 (AR14); the refusal is `test_eoa_verify_frame_reverts` | `` | `` |
| `test_proof_frames.py` | `test_default_code_of_p256_account` | dropped: default code approves only on a secp256k1 claim, which no valid transaction proves in rule set 1 (AR14); the refusal is `test_eoa_verify_frame_reverts` | `` | `` |
| `test_proof_frames.py` | `test_default_code_without_proofs` | dropped: default code approves only on a secp256k1 claim, which no valid transaction proves in rule set 1 (AR14); the refusal is `test_eoa_verify_frame_reverts` | `` | `` |
| `test_target_resolution.py` | `test_default_code_entry_gas_shortfall` | carried | `one_gas_short` | `affordable` |

## Group 4: the canonical paymaster: a refusal test beside its valid twin

| File | Function | What became of it | Refusal cases | Valid twin |
|---|---|---|---|---|
| `test_proof_accounts.py` | `test_reference_paymaster_pay_path` | carried | `canonical_secp256k1|canonical_secp256k1_no_proof|no_owner_proof|other_key|other_msg|other_verifier|direct_call` | `owner_proof` |

## Group 5: tests that hold for any protocol verifier or any claim, pointed at `0x7713` and `0x7714`

| File | Function | What became of it |
|---|---|---|
| `test_block_access_lists.py` | `test_bal_atomic_batch_skipped_frame_absent` | dropped: Osaka has no block access list (EIP-7928) |
| `test_block_access_lists.py` | `test_bal_atomic_batch_write` | dropped: Osaka has no block access list (EIP-7928) |
| `test_block_access_lists.py` | `test_bal_frame_revert_write_dropped` | dropped: Osaka has no block access list (EIP-7928) |
| `test_block_access_lists.py` | `test_bal_proof_frame_accounts` | dropped: Osaka has no block access list (EIP-7928) |
| `test_block_access_lists.py` | `test_bal_protocol_verifier_target_entry_charge` | dropped: Osaka has no block access list (EIP-7928) |
| `test_block_access_lists.py` | `test_bal_protocol_verifier_touched` | dropped: Osaka has no block access list (EIP-7928) |
| `test_block_access_lists.py` | `test_bal_sponsored_payer_and_sender` | dropped: Osaka has no block access list (EIP-7928) |
| `test_block_access_lists.py` | `test_bal_unaffordable_designation_absent` | dropped: Osaka has no block access list (EIP-7928) |
| `test_fork_transition.py` | `test_protocol_verifier_address_across_the_fork` | carried |
| `test_hasclaim.py` | `test_hasclaim_after_reverted_execution` | carried |
| `test_hasclaim.py` | `test_hasclaim_claim_set` | carried |
| `test_hasclaim.py` | `test_hasclaim_gas` | carried |
| `test_hasclaim.py` | `test_hasclaim_in_frame_modes` | carried |
| `test_hasclaim.py` | `test_hasclaim_in_initcode` | carried |
| `test_hasclaim.py` | `test_hasclaim_in_nested_call` | carried |
| `test_hasclaim.py` | `test_hasclaim_operands` | carried |
| `test_hasclaim.py` | `test_hasclaim_stack` | carried |
| `test_hasclaim.py` | `test_hasclaim_verifier_of_null_target_proof` | carried |
| `test_hasclaim.py` | `test_hasclaim_without_proof_frames` | carried |
| `test_ostia_refusals.py` | `test_eips_verifier_addresses_are_ordinary` | new: `0x81a1` to `0x81a3` as ordinary accounts: the cold access, a call, `HASCLAIM` and the code size |
| `test_ostia_refusals.py` | `test_mldsa_claims` | new: the verifier cases of each ML-DSA level (wrong key hash, short or long proof, one gas short, claim over another message, the other level's proof), each beside the valid proof |
| `test_proof_accounts.py` | `test_account_attests_hash` | carried |
| `test_proof_accounts.py` | `test_account_deploys_itself` | carried |
| `test_proof_accounts.py` | `test_account_rejects_other_claims` | carried |
| `test_proof_accounts.py` | `test_eoa_migrates_to_account` | carried |
| `test_proof_accounts.py` | `test_self_destructed_new_account_replays_its_transaction` | carried |
| `test_proof_accounts.py` | `test_threshold_account_counts_signers` | carried |
| `test_proof_frames.py` | `test_committed_protocol_verifier_claim` | dropped: the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved) |
| `test_proof_frames.py` | `test_contract_verifier_wrapping_signature_precompile` | carried |
| `test_proof_frames.py` | `test_frameparam_of_proof_frames` | carried |
| `test_proof_frames.py` | `test_proof_frames_in_one_block` | carried |
| `test_proof_frames.py` | `test_protocol_verifier_charged_in_each_proof_frame` | carried |
| `test_proof_frames.py` | `test_protocol_verifier_cold_after_its_proof_frame` | carried |
| `test_proof_frames.py` | `test_protocol_verifier_gas` | carried |
| `test_proof_frames.py` | `test_protocol_verifier_in_several_transactions` | carried |
| `test_proof_frames.py` | `test_pure_context_call_to_precompile` | carried |
| `test_proof_frames.py` | `test_pure_context_staticcall` | carried |
| `test_proof_frames.py` | `test_pure_context_staticcall_to_protocol_verifier` | carried |
| `test_proof_frames.py` | `test_receipts_of_several_proof_frames` | carried |
| `test_proof_frames.py` | `test_secp256k1_claim_proved_by_two_signatures` | renamed to `test_mldsa_claim_proved_by_two_signatures`: the rule holds for any verifier: the second signature is an ML-DSA one made with a fixed hedging `rnd` (FIPS 204 `Sign_internal`), so it is reproducible |
| `test_proof_frames.py` | `test_secp256k1_proof_of_another_account` | renamed to `test_mldsa_proof_of_another_account`: the rule holds for any verifier: re-pointed with an ML-DSA key of each level (the zero `msg` never stands for the zero digest, over an ML-DSA proof) |
| `test_proof_frames.py` | `test_sig_hash_covers_proof_claims` | carried |
| `test_proof_frames.py` | `test_verifier_delegated_to_protocol_verifier` | carried |
| `test_protocol_verifier_calls.py` | `test_call_to_account_delegating_to_verifier` | carried |
| `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | carried |
| `test_protocol_verifier_calls.py` | `test_transaction_to_verifier` | carried |
| `test_protocol_verifier_calls.py` | `test_verifier_call_at_depth` | carried |
| `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_all_gas` | carried |
| `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | carried |
| `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | carried |
| `test_protocol_verifier_calls.py` | `test_verifier_call_from_initcode` | carried |
| `test_protocol_verifier_calls.py` | `test_verifier_call_in_atomic_batch` | carried |
| `test_protocol_verifier_calls.py` | `test_verifier_call_with_value` | carried |
| `test_protocol_verifier_calls.py` | `test_verify_frame_calling_verifier` | carried |
| `test_target_resolution.py` | `test_delegated_to_protocol_verifier_target` | carried |
| `test_target_resolution.py` | `test_proof_frame_verifier_next_to_the_protocol_verifiers` | carried |
| `test_target_resolution.py` | `test_protocol_verifier_neighbour` | carried |
| `test_target_resolution.py` | `test_protocol_verifier_target` | carried |
| `test_target_resolution.py` | `test_protocol_verifier_target_unrolls_batch` | carried |
| `test_target_resolution.py` | `test_verify_frame_protocol_verifier_target` | carried |
| `test_target_resolution.py` | `test_verify_frame_sender_delegated_to_protocol_verifier` | carried |
| `test_value_transfer.py` | `test_value_transfer_to_protocol_verifier` | carried |
| `test_verifier_address_state.py` | `test_call_ignores_code_at_verifier` | carried |
| `test_verifier_address_state.py` | `test_call_ignores_delegation_at_verifier` | carried |
| `test_verifier_address_state.py` | `test_proof_frame_ignores_code_at_verifier` | carried |
| `test_verifier_address_state.py` | `test_selfdestruct_to_verifier` | carried |
| `test_verifier_address_state.py` | `test_target_ignores_delegation_at_verifier` | carried |
| `test_verifier_address_state.py` | `test_verifier_address_as_sender` | carried |
| `test_verifier_address_state.py` | `test_verifier_as_coinbase_of_its_proof` | carried |
| `test_warmth.py` | `test_protocol_verifier_as_coinbase_is_warm` | carried |
| `test_warmth.py` | `test_protocol_verifier_in_access_list_is_warm` | carried |
| `test_warmth.py` | `test_protocol_verifier_is_cold` | carried |
| `test_warmth.py` | `test_verifier_call_access_charge` | carried |
| `test_warmth.py` | `test_warmth_from_failed_verifier_call` | carried |

## Group 6: everything else, with the sender replaced

| File | Function | What became of it |
|---|---|---|
| `test_admission_validity.py` | `test_admission_constraints` | carried |
| `test_admission_validity.py` | `test_block_capacity_reservations` | carried |
| `test_admission_validity.py` | `test_nonce_at_maximum` | carried |
| `test_approval_edges.py` | `test_approve_in_library_code` | carried |
| `test_approval_edges.py` | `test_approve_memory_expansion_gas` | carried |
| `test_approval_edges.py` | `test_approve_reached_through_another_contract` | carried |
| `test_approval_edges.py` | `test_approve_return_data` | carried |
| `test_approval_edges.py` | `test_code_after_approve_does_not_run` | carried |
| `test_approval_edges.py` | `test_execution_approval_refused_once_granted` | carried |
| `test_approval_edges.py` | `test_max_cost_collected_at_payment_approval` | carried |
| `test_approval_edges.py` | `test_max_cost_collected_within_approving_frame` | carried |
| `test_approval_edges.py` | `test_scope_beyond_frame_flags_refused` | carried |
| `test_approval_edges.py` | `test_second_payment_approval_refused` | carried |
| `test_approval_edges.py` | `test_sender_creation_shortfall_halts_payment_approval` | dropped: the sender has code (it approves by its own code), so it is never dead at a payment approval and the new-account charge of an absent sender is reached by no transaction (AR9 ii; the Python fork keeps the rule) |
| `test_approval_edges.py` | `test_split_approval_order` | carried |
| `test_approve_balance.py` | `test_payer_balance_covers_max_cost` | carried |
| `test_approve_balance.py` | `test_payment_approval_reads_balance_after_top_up` | carried |
| `test_approve_balance.py` | `test_payment_approval_reads_balance_after_transfer` | carried |
| `test_approve_balance.py` | `test_sender_balance_covers_max_cost` | carried |
| `test_blob_introspection.py` | `test_blob_introspection` | dropped: blob versioned hashes must be empty (P6) |
| `test_blob_introspection.py` | `test_blob_introspection_in_verify_frame` | dropped: blob versioned hashes must be empty (P6) |
| `test_blob_introspection.py` | `test_blob_transaction_with_contract_verifier` | dropped: blob versioned hashes must be empty (P6) |
| `test_blob_limits.py` | `test_frame_and_blob_txs_against_the_block_blob_limit` | dropped: blob versioned hashes must be empty (P6) |
| `test_blob_network_wrapper.py` | `test_get_blobs_of_frame_and_blob_txs` | dropped: blob versioned hashes must be empty (P6) |
| `test_blob_network_wrapper.py` | `test_get_blobs_of_frame_txs` | dropped: blob versioned hashes must be empty (P6) |
| `test_blob_network_wrapper.py` | `test_reject_frame_tx_network_wrapper_in_block` | dropped: blob versioned hashes must be empty (P6) |
| `test_contract_deployment.py` | `test_expiry_verifier_deployment` | carried |
| `test_expiry_verifier.py` | `test_expiry_verifier_as_proof_verifier` | carried |
| `test_expiry_verifier.py` | `test_expiry_verifier_frame` | carried |
| `test_fee_budget.py` | `test_escrow` | carried |
| `test_fee_budget.py` | `test_gasprice` | carried |
| `test_fee_budget.py` | `test_max_fee_boundary` | carried |
| `test_fee_budget.py` | `test_max_fee_checked_before_frames` | carried |
| `test_fee_budget.py` | `test_tip_settlement` | carried |
| `test_fork_transition.py` | `test_expiry_frame_in_first_post_fork_block` | carried |
| `test_frame_transactions.py` | `test_approve_inside_staticcall` | carried |
| `test_frame_transactions.py` | `test_approve_payment_inside_staticcall` | carried |
| `test_frame_transactions.py` | `test_atomic_batch_rollback` | carried |
| `test_frame_transactions.py` | `test_call_revert_above_approve_discards_the_approval` | carried |
| `test_frame_transactions.py` | `test_contract_sender_approves` | carried |
| `test_frame_transactions.py` | `test_eoa_paymaster` | carried |
| `test_frame_transactions.py` | `test_frame_revert_discards_the_approval_it_granted` | carried |
| `test_frame_transactions.py` | `test_refused_approval_charges_memory_expansion` | carried |
| `test_frame_transactions.py` | `test_refused_approval_reverts_only_its_call_frame` | carried |
| `test_frame_transactions.py` | `test_sender_frame_before_approval` | carried |
| `test_frame_transactions.py` | `test_verify_frame_reverts` | carried |
| `test_gas_settlement.py` | `test_batch_unroll_refill_restores_spent_gas` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| `test_gas_settlement.py` | `test_calldata_floor_with_state_gas` | carried |
| `test_gas_settlement.py` | `test_frame_revert_refill_restores_spent_gas` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| `test_gas_settlement.py` | `test_storage_refund_settlement` | carried |
| `test_introspection.py` | `test_framedatacopy` | carried |
| `test_introspection.py` | `test_framedataload` | carried |
| `test_introspection.py` | `test_frameparam` | carried |
| `test_introspection.py` | `test_frameparam_atomic_batch_set` | carried |
| `test_introspection.py` | `test_frameparam_gas_used` | carried |
| `test_introspection.py` | `test_frameparam_halts` | carried |
| `test_introspection.py` | `test_frameparam_resolved_target` | carried |
| `test_introspection.py` | `test_introspection_halts` | carried |
| `test_introspection.py` | `test_txparam` | carried |
| `test_introspection.py` | `test_txparam_sender_and_sig_hash` | carried |
| `test_introspection.py` | `test_txparam_state_gas_left` | carried |
| `test_ostia_refusals.py` | `test_no_claim_account_needs_no_proof` | new: the no-claim variant of the test account approves with no proof frame |
| `test_proof_frames.py` | `test_contract_verifier_calldata` | carried |
| `test_proof_frames.py` | `test_contract_verifier_charged_cold` | carried |
| `test_proof_frames.py` | `test_contract_verifier_outcome` | carried |
| `test_proof_frames.py` | `test_contract_verifier_without_code` | carried |
| `test_proof_frames.py` | `test_leading_proof_frames` | carried |
| `test_proof_frames.py` | `test_non_verify_frame_cannot_read_proof` | carried |
| `test_proof_frames.py` | `test_non_verify_frame_cannot_read_proof_in_nested_call` | carried |
| `test_proof_frames.py` | `test_other_precompile_as_verifier` | carried |
| `test_proof_frames.py` | `test_proof_frame_static_constraints` | carried |
| `test_proof_frames.py` | `test_proof_frame_static_constraints_transaction` | carried |
| `test_proof_frames.py` | `test_proof_frame_warms_nothing_for_later_frames` | carried |
| `test_proof_frames.py` | `test_proof_frame_warms_nothing_for_later_proofs` | carried |
| `test_proof_frames.py` | `test_pure_context_opcodes` | carried |
| `test_proof_frames.py` | `test_sender_as_verifier` | carried |
| `test_proof_frames.py` | `test_sig_hash_elides_proofs` | carried |
| `test_proof_frames.py` | `test_verify_frame_cannot_read_proof` | carried |
| `test_proof_frames.py` | `test_verify_frame_cannot_read_proof_in_nested_call` | carried |
| `test_state_gas.py` | `test_approve_creates_sender` | dropped: the sender has code (it approves by its own code), so it is never dead at a payment approval and the new-account charge of an absent sender is reached by no transaction (AR9 ii; the Python fork keeps the rule) |
| `test_state_gas.py` | `test_approve_sender_creation_unaffordable` | dropped: the sender has code (it approves by its own code), so it is never dead at a payment approval and the new-account charge of an absent sender is reached by no transaction (AR9 ii; the Python fork keeps the rule) |
| `test_state_gas.py` | `test_batch_unroll_restores_refilled_receipt` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| `test_state_gas.py` | `test_call_revert_restores_refilled_receipt` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| `test_state_gas.py` | `test_cross_frame_refill` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| `test_state_gas.py` | `test_frame_revert_restores_refilled_receipt` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| `test_state_gas.py` | `test_refill_after_intermediate_modification` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| `test_state_gas.py` | `test_reversion_restores_charge_ownership` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| `test_state_gas.py` | `test_same_frame_refill` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| `test_state_gas.py` | `test_state_gas_exhaustion` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| `test_static_validity.py` | `test_expiry_verifier_constraints` | carried |
| `test_static_validity.py` | `test_expiry_verifier_constraints_transaction` | carried |
| `test_static_validity.py` | `test_frame_constraints` | carried |
| `test_static_validity.py` | `test_frame_constraints_transaction` | carried |
| `test_static_validity.py` | `test_gas_limit_cap_exempts_state_gas` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| `test_static_validity.py` | `test_gas_limit_cap_exempts_state_gas_transaction` | dropped: one gas dimension (P1): no state gas, no refill, no state reservation |
| `test_static_validity.py` | `test_gas_limit_cap_from_calldata_floor` | carried |
| `test_static_validity.py` | `test_gas_limit_cap_from_calldata_floor_transaction` | carried |
| `test_static_validity.py` | `test_gas_limit_cap_from_frame_gas` | carried |
| `test_static_validity.py` | `test_gas_limit_cap_from_frame_gas_transaction` | carried |
| `test_static_validity.py` | `test_invalid_tx_fields` | carried |
| `test_static_validity.py` | `test_invalid_tx_fields_transaction` | carried |
| `test_static_validity.py` | `test_zero_address_sender` | carried |
| `test_static_validity.py` | `test_zero_address_sender_transaction` | carried |
| `test_target_resolution.py` | `test_dead_target_entry_charge` | carried |
| `test_target_resolution.py` | `test_delegated_target_entry_charge` | carried |
| `test_target_resolution.py` | `test_delegated_to_precompile_target` | carried |
| `test_target_resolution.py` | `test_entry_charge_halt_unrolls_batch` | carried |
| `test_target_resolution.py` | `test_frame_entry_gas_boundary` | carried |
| `test_target_resolution.py` | `test_precompile_target` | carried |
| `test_target_resolution.py` | `test_precompile_target_rejecting_its_input` | carried |
| `test_target_resolution.py` | `test_verify_frame_delegated_to_precompile_target` | carried |
| `test_target_resolution.py` | `test_verify_frame_precompile_rejecting_its_input` | carried |
| `test_target_resolution.py` | `test_verify_frame_target_above_the_precompile_gap` | carried |
| `test_target_resolution.py` | `test_verify_frame_target_inside_the_precompile_gap` | carried |
| `test_transaction_hash.py` | `test_transaction_hash_covers_proofs` | carried |
| `test_transaction_hash.py` | `test_transaction_hash_vectors` | carried |
| `test_transient_storage.py` | `test_transient_storage_discarded_after_failed_frame` | carried |
| `test_transient_storage.py` | `test_transient_storage_discarded_before_verify_frame` | carried |
| `test_transient_storage.py` | `test_transient_storage_discarded_between_atomic_batch_frames` | carried |
| `test_transient_storage.py` | `test_transient_storage_discarded_between_frames` | carried |
| `test_transient_storage.py` | `test_transient_storage_discarded_for_called_account` | carried |
| `test_value_transfer.py` | `test_value_transfer` | carried |
| `test_value_transfer.py` | `test_value_transfer_exceeding_balance` | carried |
| `test_value_transfer.py` | `test_value_transfer_exceeding_balance_to_precompile_delegate` | carried |
| `test_verify_frame_static.py` | `test_verify_frame_nested_call_is_static` | carried |
| `test_verify_frame_static.py` | `test_verify_frame_runs_as_staticcall` | carried |
| `test_warmth.py` | `test_coinbase_is_warm` | carried |
| `test_warmth.py` | `test_frame_target_entry_charge` | carried |
| `test_warmth.py` | `test_origin_warmth_by_frame_mode` | carried |
| `test_warmth.py` | `test_payer_warm_after_default_code_payment_approval` | carried |
| `test_warmth.py` | `test_precompile_is_warm` | carried |
| `test_warmth.py` | `test_sender_is_warm` | carried |
| `test_warmth.py` | `test_warmth_carry_to_next_frame` | carried |
| `test_warmth.py` | `test_warmth_from_inner_call` | carried |

## The protocol-verifier tests against `0x81a1` as an ordinary account (AR14)

Each of EELS's tests that ran against the EIP's verifiers (`with_all_protocol_verifiers`) was to run also against `0x81a1`, now an
account with no code. A carried one has the parameter `ordinary_account_0x...81a1` (or, for `test_verifier_call_consumes_all_gas`, the
case `codeless_account`, which calls `0x81a1`); one not carried has its reason.

| Function | Against `0x81a1` |
|---|---|
| `test_verifier_call_fails` | carried (`ordinary_account_`) |
| `test_verifier_call_consumes_forwarded_gas` | carried (`ordinary_account_`) |
| `test_verifier_call_consumes_all_gas` | carried (`codeless_account`) |
| `test_verify_frame_calling_verifier` | carried (`ordinary_account_`) |
| `test_verifier_call_at_depth` | carried (`ordinary_account_`) |
| `test_verifier_call_from_initcode` | carried (`ordinary_account_`) |
| `test_verifier_call_in_atomic_batch` | carried (`ordinary_account_`) |
| `test_call_to_account_delegating_to_verifier` | carried (`ordinary_account_`) |
| `test_transaction_to_account_delegating_to_verifier` | carried (`ordinary_account_`) |
| `test_protocol_verifier_is_cold` | carried (`ordinary_account_`) |
| `test_verifier_call_access_charge` | carried (`ordinary_account_`) |
| `test_warmth_from_failed_verifier_call` | carried (`ordinary_account_`) |
| `test_protocol_verifier_as_coinbase_is_warm` | carried (`ordinary_account_`) |
| `test_protocol_verifier_in_access_list_is_warm` | carried (`ordinary_account_`) |
| `test_bal_protocol_verifier_touched` | not carried: dropped with the block access list tests: Osaka has no block access list |
| `test_bal_protocol_verifier_target_entry_charge` | not carried: dropped with the block access list tests: Osaka has no block access list |
| `test_committed_protocol_verifier_claim` | not carried: dropped: the proof commit flag is gone |
| `test_protocol_verifier_charged_in_each_proof_frame` | not carried: a proof frame to an account with no code never holds its claim (AR14): `test_claim_to_the_eips_verifiers[claim_to_0x81a1]` refuses it, so there is no evaluation to charge twice |
| `test_protocol_verifier_cold_after_its_proof_frame` | not carried: a proof frame to `0x81a1` never holds its claim (AR14), so there is no evaluation after which it could be warm or cold |
| `test_protocol_verifier_in_several_transactions` | not carried: a proof frame to `0x81a1` never holds its claim (AR14): the refusal is `test_claim_to_the_eips_verifiers[claim_to_0x81a1]` |
| `test_verifier_delegated_to_protocol_verifier` | not carried: a verifier that designates an account with no code runs no code, which is `test_contract_verifier_without_code[delegated_to_*]` |
| `test_pure_context_staticcall_to_protocol_verifier` | not carried: a `STATICCALL` to an account that is no active precompile halts the pure context: `test_pure_context_staticcall[inactive_0x81a1]` and `[empty_account]` |
| `test_verifier_call_with_value` | not carried: a value call to an account with no code is Osaka's plain value transfer, not an EIP-8141 rule |
| `test_transaction_to_verifier` | not carried: a transaction of another type to an account with no code is a plain transfer, not an EIP-8141 rule |
| `test_protocol_verifier_target` | not carried: a frame that targets an account with no code succeeds: `test_protocol_verifier_neighbour` runs it at the addresses next to the verifiers |
| `test_verify_frame_protocol_verifier_target` | not carried: a `VERIFY` frame that targets an account with no code runs the default code, which reverts: `test_eoa_verify_frame_reverts` |
| `test_protocol_verifier_target_unrolls_batch` | not carried: the batch is unrolled by a frame that halts, and a frame to an account with no code does not halt: `test_protocol_verifier_neighbour` |
| `test_delegated_to_protocol_verifier_target` | not carried: a designation that names an account with no code is followed as one naming a precompile is: `test_delegated_to_precompile_target` |
| `test_verify_frame_sender_delegated_to_protocol_verifier` | not carried: a sender that designates an account with no code has a `VERIFY` frame that runs nothing and approves nothing, as with the designation of a precompile: `test_verify_frame_delegated_to_precompile_target` |
| `test_value_transfer_to_protocol_verifier` | not carried: a value transfer to an account with no code succeeds and moves the value: `test_value_transfer` |
| `test_selfdestruct_to_verifier` | not carried: a `SELFDESTRUCT` beneficiary with no code is an ordinary account (Osaka's rule); a proof frame to `0x81a1` never holds |
| `test_verifier_as_coinbase_of_its_proof` | not carried: a proof frame to `0x81a1` never holds its claim (AR14); the coinbase's warmth is `test_protocol_verifier_as_coinbase_is_warm` |
| `test_proof_frame_ignores_code_at_verifier` | not carried: code at `0x81a1` is the code of a contract verifier, which runs: `test_contract_verifier_outcome` |
| `test_call_ignores_code_at_verifier` | not carried: code at `0x81a1` is an ordinary contract's, which runs when called |
| `test_call_ignores_delegation_at_verifier` | not carried: a designation at `0x81a1` is followed as at any account: `test_call_to_account_delegating_to_verifier` |
| `test_target_ignores_delegation_at_verifier` | not carried: a designation at `0x81a1` is followed as at any account: `test_delegated_target_entry_charge` |
| `test_verifier_address_as_sender` | not carried: a sender at `0x81a1` that holds code approving everything is an ordinary contract sender: `test_contract_sender_approves` |

37 tests: 14 carried, 23 not carried.
