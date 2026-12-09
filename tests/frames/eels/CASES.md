# Cases of EELS's EIP-8141 tests under the Ostia fork

Written by `groups.py cases` from the test ids both forks collect (`ids-base.txt`: EELS's sources under the Bogota fork;
`ids-port.txt`: the port under the Ostia fork), in the native test format of each (`state_test`, `blockchain_test`,
`transaction_test`); the same cases in other formats are the same cases. A case id is its parameters with the fork and the
format left out. The groups are those of `GROUPS.md`.

- *carried*: the port has the case under the same id.
- *re-pointed*: the port has the case with a verifier of its profile in the place of one of the EIP's (`0x81a1` is now `0x7713`,
  `0x81a2` is `0x7714`, `secp256k1` is `mldsa65`, `p256` is `mldsa87`), listed as a rule with its count.
- *renamed*: the port has the case under another name only (the proof commit flag is gone, the EIP's vectors are named by what the
  proof signs), listed as a rule with its count.
- *dropped*: the port does not have the case; each is listed with its group and reason. The cases of a function dropped whole are
  counted, not listed (the reason is in `GROUPS.md`).
- *new*: the port has a case no case of EELS's maps to, each listed.

| EELS's cases (Bogota) | |
|---|---|
| in the native formats | 1434 |
| carried | 765 |
| re-pointed | 323 |
| renamed | 20 |
| dropped, in a function the port carries | 185 |
| dropped, in a function dropped whole | 141 |

The port has 1253 cases in the native formats: 1113 are cases of EELS's (carried, re-pointed or
renamed; a function that became two, one for each ML-DSA level, gives two) and 140 are new.

The automatic frame variants of the framework (EELS's `*_frame_tx` formats of every legacy state test) are off for the Ostia fork
and are not cases of these sources.

## Re-pointed and renamed cases, by function

| File | Function | carried | re-pointed | renamed |
|---|---|---|---|---|
| `test_approval_edges.py` | `test_default_code_refuses_explicit_digest_proof` | 0 | 0 | 3 |
| `test_fork_transition.py` | `test_protocol_verifier_address_across_the_fork` | 0 | 2 | 0 |
| `test_gas_settlement.py` | `test_calldata_floor_with_state_gas` | 4 | 4 | 0 |
| `test_hasclaim.py` | `test_hasclaim_operands` | 9 | 10 | 0 |
| `test_proof_accounts.py` | `test_account_attests_hash` | 1 | 7 | 0 |
| `test_proof_accounts.py` | `test_account_deploys_itself` | 2 | 4 | 0 |
| `test_proof_accounts.py` | `test_account_rejects_other_claims` | 2 | 4 | 0 |
| `test_proof_accounts.py` | `test_eoa_migrates_to_account` | 1 | 2 | 0 |
| `test_proof_frames.py` | `test_non_verify_frame_cannot_read_proof` | 0 | 0 | 6 |
| `test_proof_frames.py` | `test_proof_frames_in_one_block` | 1 | 1 | 0 |
| `test_proof_frames.py` | `test_protocol_verifier_charged_in_each_proof_frame` | 0 | 4 | 0 |
| `test_proof_frames.py` | `test_protocol_verifier_cold_after_its_proof_frame` | 0 | 2 | 0 |
| `test_proof_frames.py` | `test_protocol_verifier_gas` | 0 | 8 | 0 |
| `test_proof_frames.py` | `test_protocol_verifier_in_several_transactions` | 0 | 4 | 0 |
| `test_proof_frames.py` | `test_pure_context_call_to_precompile` | 3 | 3 | 0 |
| `test_proof_frames.py` | `test_pure_context_staticcall_to_protocol_verifier` | 0 | 4 | 0 |
| `test_proof_frames.py` | `test_secp256k1_claim_proved_by_two_signatures` | 0 | 0 | 1 |
| `test_proof_frames.py` | `test_secp256k1_proof_of_another_account` | 0 | 0 | 4 |
| `test_proof_frames.py` | `test_sig_hash_elides_proofs` | 0 | 0 | 2 |
| `test_proof_frames.py` | `test_verifier_delegated_to_protocol_verifier` | 0 | 2 | 0 |
| `test_protocol_verifier_calls.py` | `test_call_to_account_delegating_to_verifier` | 0 | 8 | 0 |
| `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | 0 | 20 | 0 |
| `test_protocol_verifier_calls.py` | `test_transaction_to_verifier` | 0 | 20 | 0 |
| `test_protocol_verifier_calls.py` | `test_verifier_call_at_depth` | 0 | 2 | 0 |
| `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_all_gas` | 0 | 16 | 0 |
| `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | 0 | 24 | 0 |
| `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | 0 | 24 | 0 |
| `test_protocol_verifier_calls.py` | `test_verifier_call_from_initcode` | 0 | 4 | 0 |
| `test_protocol_verifier_calls.py` | `test_verifier_call_in_atomic_batch` | 0 | 2 | 0 |
| `test_protocol_verifier_calls.py` | `test_verifier_call_with_value` | 0 | 4 | 0 |
| `test_protocol_verifier_calls.py` | `test_verify_frame_calling_verifier` | 0 | 8 | 0 |
| `test_target_resolution.py` | `test_delegated_to_protocol_verifier_target` | 0 | 18 | 0 |
| `test_target_resolution.py` | `test_protocol_verifier_target` | 0 | 8 | 0 |
| `test_target_resolution.py` | `test_protocol_verifier_target_unrolls_batch` | 0 | 2 | 0 |
| `test_target_resolution.py` | `test_verify_frame_protocol_verifier_target` | 0 | 2 | 0 |
| `test_target_resolution.py` | `test_verify_frame_sender_delegated_to_protocol_verifier` | 0 | 2 | 0 |
| `test_transaction_hash.py` | `test_transaction_hash_covers_proofs` | 1 | 0 | 2 |
| `test_transaction_hash.py` | `test_transaction_hash_vectors` | 3 | 0 | 2 |
| `test_value_transfer.py` | `test_value_transfer_to_protocol_verifier` | 0 | 4 | 0 |
| `test_verifier_address_state.py` | `test_call_ignores_code_at_verifier` | 0 | 8 | 0 |
| `test_verifier_address_state.py` | `test_call_ignores_delegation_at_verifier` | 0 | 8 | 0 |
| `test_verifier_address_state.py` | `test_proof_frame_ignores_code_at_verifier` | 0 | 4 | 0 |
| `test_verifier_address_state.py` | `test_selfdestruct_to_verifier` | 0 | 2 | 0 |
| `test_verifier_address_state.py` | `test_target_ignores_delegation_at_verifier` | 0 | 4 | 0 |
| `test_verifier_address_state.py` | `test_verifier_address_as_sender` | 0 | 2 | 0 |
| `test_verifier_address_state.py` | `test_verifier_as_coinbase_of_its_proof` | 0 | 4 | 0 |
| `test_warmth.py` | `test_protocol_verifier_as_coinbase_is_warm` | 0 | 2 | 0 |
| `test_warmth.py` | `test_protocol_verifier_in_access_list_is_warm` | 0 | 4 | 0 |
| `test_warmth.py` | `test_protocol_verifier_is_cold` | 0 | 24 | 0 |
| `test_warmth.py` | `test_verifier_call_access_charge` | 0 | 8 | 0 |
| `test_warmth.py` | `test_warmth_from_failed_verifier_call` | 0 | 24 | 0 |

## Dropped cases of carried functions

| Group | File | Function | Case | Reason |
|---|---|---|---|---|
| 6 | `test_admission_validity.py` | `test_block_capacity_reservations` | `state_reservation_above_limit` | no state reservation: one gas dimension (P1) |
| 6 | `test_admission_validity.py` | `test_block_capacity_reservations` | `state_reservation_at_limit` | no state reservation: one gas dimension (P1) |
| 6 | `test_fee_budget.py` | `test_gasprice` | `one_blob-full_tip` | blob versioned hashes must be empty (P6) |
| 6 | `test_fee_budget.py` | `test_gasprice` | `one_blob-no_headroom` | blob versioned hashes must be empty (P6) |
| 6 | `test_fee_budget.py` | `test_gasprice` | `one_blob-one_wei_per_gas` | blob versioned hashes must be empty (P6) |
| 6 | `test_fee_budget.py` | `test_gasprice` | `one_blob-surplus_budget` | blob versioned hashes must be empty (P6) |
| 6 | `test_fee_budget.py` | `test_max_fee_boundary` | `one_blob-exact` | blob versioned hashes must be empty (P6) |
| 6 | `test_fee_budget.py` | `test_max_fee_boundary` | `one_blob-one_below` | blob versioned hashes must be empty (P6) |
| 1 | `test_fork_transition.py` | `test_protocol_verifier_address_across_the_fork` | `protocol_verifier_0x00000000000000000000000000000000000081a3` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 6 | `test_gas_settlement.py` | `test_storage_refund_settlement` | `floor_just_above_pre_refund` | EIP-7778 (the block counts gas before the refund) is not in Osaka: the block counts what the payer is charged |
| 6 | `test_gas_settlement.py` | `test_storage_refund_settlement` | `floor_just_below_pre_refund` | EIP-7778 (the block counts gas before the refund) is not in Osaka: the block counts what the payer is charged |
| 1 | `test_proof_accounts.py` | `test_account_attests_hash` | `scheme_p256-case_valid` | the P-256 scheme has no counterpart: the schemes are the two ML-DSA levels and a contract |
| 1 | `test_proof_accounts.py` | `test_account_deploys_itself` | `scheme_leansphincs-sponsored_False` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_proof_accounts.py` | `test_account_deploys_itself` | `scheme_leansphincs-sponsored_True` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_proof_accounts.py` | `test_account_rejects_other_claims` | `scheme_leansphincs-forger_other_key` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_proof_accounts.py` | `test_account_rejects_other_claims` | `scheme_leansphincs-forger_other_verifier` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_proof_accounts.py` | `test_eoa_migrates_to_account` | `scheme_leansphincs-proof_eoa_key` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_proof_accounts.py` | `test_eoa_migrates_to_account` | `scheme_leansphincs-proof_owner` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 5 | `test_proof_frames.py` | `test_non_verify_frame_cannot_read_proof` | `committed-framedatacopy-mode_default` | the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved) |
| 5 | `test_proof_frames.py` | `test_non_verify_frame_cannot_read_proof` | `committed-framedatacopy-sender` | the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved) |
| 5 | `test_proof_frames.py` | `test_non_verify_frame_cannot_read_proof` | `committed-framedatacopy_zero_length-mode_default` | the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved) |
| 5 | `test_proof_frames.py` | `test_non_verify_frame_cannot_read_proof` | `committed-framedatacopy_zero_length-sender` | the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved) |
| 5 | `test_proof_frames.py` | `test_non_verify_frame_cannot_read_proof` | `committed-framedataload-mode_default` | the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved) |
| 5 | `test_proof_frames.py` | `test_non_verify_frame_cannot_read_proof` | `committed-framedataload-sender` | the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved) |
| 5 | `test_proof_frames.py` | `test_proof_frame_static_constraints` | `commit_and_reserved_flag` | the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved): the reserved-flag cases (`reserved_flag_8_on_*`) take their place |
| 5 | `test_proof_frames.py` | `test_proof_frame_static_constraints` | `commit_explicit_msg` | the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved): the reserved-flag cases (`reserved_flag_8_on_*`) take their place |
| 5 | `test_proof_frames.py` | `test_proof_frame_static_constraints` | `commit_flag_on_default` | the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved): the reserved-flag cases (`reserved_flag_8_on_*`) take their place |
| 5 | `test_proof_frames.py` | `test_proof_frame_static_constraints` | `commit_flag_on_verify` | the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved): the reserved-flag cases (`reserved_flag_8_on_*`) take their place |
| 5 | `test_proof_frames.py` | `test_proof_frame_static_constraints` | `commit_over_sig_hash` | the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved): the reserved-flag cases (`reserved_flag_8_on_*`) take their place |
| 5 | `test_proof_frames.py` | `test_proof_frame_static_constraints_transaction` | `commit_and_reserved_flag` | the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved): the reserved-flag cases (`reserved_flag_8_on_*`) take their place |
| 5 | `test_proof_frames.py` | `test_proof_frame_static_constraints_transaction` | `commit_explicit_msg` | the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved): the reserved-flag cases (`reserved_flag_8_on_*`) take their place |
| 5 | `test_proof_frames.py` | `test_proof_frame_static_constraints_transaction` | `commit_flag_on_default` | the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved): the reserved-flag cases (`reserved_flag_8_on_*`) take their place |
| 5 | `test_proof_frames.py` | `test_proof_frame_static_constraints_transaction` | `commit_flag_on_verify` | the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved): the reserved-flag cases (`reserved_flag_8_on_*`) take their place |
| 5 | `test_proof_frames.py` | `test_proof_frame_static_constraints_transaction` | `commit_over_sig_hash` | the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved): the reserved-flag cases (`reserved_flag_8_on_*`) take their place |
| 1 | `test_proof_frames.py` | `test_protocol_verifier_charged_in_each_proof_frame` | `protocol_verifier_0x00000000000000000000000000000000000081a3-exact` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_proof_frames.py` | `test_protocol_verifier_charged_in_each_proof_frame` | `protocol_verifier_0x00000000000000000000000000000000000081a3-one_short` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_proof_frames.py` | `test_protocol_verifier_cold_after_its_proof_frame` | `protocol_verifier_0x00000000000000000000000000000000000081a3` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_proof_frames.py` | `test_protocol_verifier_gas` | `exact-leansphincs` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_proof_frames.py` | `test_protocol_verifier_gas` | `no_budget-leansphincs` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_proof_frames.py` | `test_protocol_verifier_gas` | `one_short-leansphincs` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_proof_frames.py` | `test_protocol_verifier_gas` | `surplus-leansphincs` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_proof_frames.py` | `test_protocol_verifier_in_several_transactions` | `protocol_verifier_0x00000000000000000000000000000000000081a3-evaluated_only` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_proof_frames.py` | `test_protocol_verifier_in_several_transactions` | `protocol_verifier_0x00000000000000000000000000000000000081a3-then_called` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 5 | `test_proof_frames.py` | `test_pure_context_opcodes` | `allowed-DUPN` | DUPN, SWAPN and EXCHANGE (EIP-8024) are not opcodes of Osaka |
| 5 | `test_proof_frames.py` | `test_pure_context_opcodes` | `allowed-EXCHANGE` | DUPN, SWAPN and EXCHANGE (EIP-8024) are not opcodes of Osaka |
| 5 | `test_proof_frames.py` | `test_pure_context_opcodes` | `allowed-SWAPN` | DUPN, SWAPN and EXCHANGE (EIP-8024) are not opcodes of Osaka |
| 5 | `test_proof_frames.py` | `test_pure_context_opcodes` | `halts-SLOTNUM` | SLOTNUM (EIP-7843) is not an opcode of Osaka |
| 5 | `test_proof_frames.py` | `test_pure_context_staticcall` | `inactive_0x12` | 0x12 is active on Ostia (it is the ML-DSA-44 check of EIP-8355, not a verifier), so a `STATICCALL` to it is valid, not a refusal; the inactive-precompile rule is `inactive_0x15` |
| 1 | `test_proof_frames.py` | `test_pure_context_staticcall_to_protocol_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-delegated_to_protocol_verifier` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_proof_frames.py` | `test_pure_context_staticcall_to_protocol_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-protocol_verifier` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 5 | `test_proof_frames.py` | `test_sig_hash_elides_proofs` | `nonzero_proof-commit_True` | the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved) |
| 5 | `test_proof_frames.py` | `test_sig_hash_elides_proofs` | `zero_proof-commit_True` | the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved) |
| 1 | `test_proof_frames.py` | `test_verifier_delegated_to_protocol_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_call_to_account_delegating_to_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALL` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_call_to_account_delegating_to_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALLCODE` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_call_to_account_delegating_to_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_DELEGATECALL` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_call_to_account_delegating_to_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_STATICCALL` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `tx_type_0-protocol_verifier_0x00000000000000000000000000000000000081a3-non_zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `tx_type_0-protocol_verifier_0x00000000000000000000000000000000000081a3-zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `tx_type_1-protocol_verifier_0x00000000000000000000000000000000000081a3-non_zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `tx_type_1-protocol_verifier_0x00000000000000000000000000000000000081a3-zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `tx_type_2-protocol_verifier_0x00000000000000000000000000000000000081a3-non_zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `tx_type_2-protocol_verifier_0x00000000000000000000000000000000000081a3-zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `tx_type_3-protocol_verifier_0x00000000000000000000000000000000000081a3-non_zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `tx_type_3-protocol_verifier_0x00000000000000000000000000000000000081a3-zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `tx_type_4-protocol_verifier_0x00000000000000000000000000000000000081a3-non_zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `tx_type_4-protocol_verifier_0x00000000000000000000000000000000000081a3-zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_verifier` | `tx_type_0-protocol_verifier_0x00000000000000000000000000000000000081a3-non_zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_verifier` | `tx_type_0-protocol_verifier_0x00000000000000000000000000000000000081a3-zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_verifier` | `tx_type_1-protocol_verifier_0x00000000000000000000000000000000000081a3-non_zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_verifier` | `tx_type_1-protocol_verifier_0x00000000000000000000000000000000000081a3-zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_verifier` | `tx_type_2-protocol_verifier_0x00000000000000000000000000000000000081a3-non_zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_verifier` | `tx_type_2-protocol_verifier_0x00000000000000000000000000000000000081a3-zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_verifier` | `tx_type_3-protocol_verifier_0x00000000000000000000000000000000000081a3-non_zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_verifier` | `tx_type_3-protocol_verifier_0x00000000000000000000000000000000000081a3-zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_verifier` | `tx_type_4-protocol_verifier_0x00000000000000000000000000000000000081a3-non_zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_transaction_to_verifier` | `tx_type_4-protocol_verifier_0x00000000000000000000000000000000000081a3-zero_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_at_depth` | `protocol_verifier_0x00000000000000000000000000000000000081a3` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_all_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALL-codeless_account` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_all_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALL-protocol_verifier` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_all_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALLCODE-codeless_account` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_all_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALLCODE-protocol_verifier` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_all_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_DELEGATECALL-codeless_account` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_all_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_DELEGATECALL-protocol_verifier` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_all_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_STATICCALL-codeless_account` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_all_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_STATICCALL-protocol_verifier` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALL-cost` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALL-no_gas` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALL-surplus` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALLCODE-cost` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALLCODE-no_gas` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALLCODE-surplus` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_DELEGATECALL-cost` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_DELEGATECALL-no_gas` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_DELEGATECALL-surplus` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_STATICCALL-cost` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_STATICCALL-no_gas` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_STATICCALL-surplus` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALL-call_input_accepted_proof` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALL-call_input_no_input` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALL-call_input_rejected_proof` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALLCODE-call_input_accepted_proof` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALLCODE-call_input_no_input` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALLCODE-call_input_rejected_proof` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_DELEGATECALL-call_input_accepted_proof` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_DELEGATECALL-call_input_no_input` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_DELEGATECALL-call_input_rejected_proof` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_STATICCALL-call_input_accepted_proof` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_STATICCALL-call_input_no_input` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_STATICCALL-call_input_rejected_proof` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_from_initcode` | `protocol_verifier_0x00000000000000000000000000000000000081a3-create_opcode_CREATE` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_from_initcode` | `protocol_verifier_0x00000000000000000000000000000000000081a3-create_opcode_CREATE2` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_in_atomic_batch` | `protocol_verifier_0x00000000000000000000000000000000000081a3` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_with_value` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALL` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verifier_call_with_value` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALLCODE` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verify_frame_calling_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALL` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verify_frame_calling_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALLCODE` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verify_frame_calling_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_DELEGATECALL` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_protocol_verifier_calls.py` | `test_verify_frame_calling_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_STATICCALL` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_target_resolution.py` | `test_delegated_to_protocol_verifier_target` | `protocol_verifier_0x00000000000000000000000000000000000081a3-budget_cold_delegate-default_mode` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_target_resolution.py` | `test_delegated_to_protocol_verifier_target` | `protocol_verifier_0x00000000000000000000000000000000000081a3-budget_cold_delegate-sender_mode` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_target_resolution.py` | `test_delegated_to_protocol_verifier_target` | `protocol_verifier_0x00000000000000000000000000000000000081a3-budget_cold_delegate-sender_mode_with_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_target_resolution.py` | `test_delegated_to_protocol_verifier_target` | `protocol_verifier_0x00000000000000000000000000000000000081a3-budget_one_gas_short-default_mode` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_target_resolution.py` | `test_delegated_to_protocol_verifier_target` | `protocol_verifier_0x00000000000000000000000000000000000081a3-budget_one_gas_short-sender_mode` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_target_resolution.py` | `test_delegated_to_protocol_verifier_target` | `protocol_verifier_0x00000000000000000000000000000000000081a3-budget_one_gas_short-sender_mode_with_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_target_resolution.py` | `test_delegated_to_protocol_verifier_target` | `protocol_verifier_0x00000000000000000000000000000000000081a3-budget_warm_delegate-default_mode` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_target_resolution.py` | `test_delegated_to_protocol_verifier_target` | `protocol_verifier_0x00000000000000000000000000000000000081a3-budget_warm_delegate-sender_mode` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_target_resolution.py` | `test_delegated_to_protocol_verifier_target` | `protocol_verifier_0x00000000000000000000000000000000000081a3-budget_warm_delegate-sender_mode_with_value` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_target_resolution.py` | `test_protocol_verifier_target` | `protocol_verifier_0x00000000000000000000000000000000000081a3-entry_access_budget-default_mode` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_target_resolution.py` | `test_protocol_verifier_target` | `protocol_verifier_0x00000000000000000000000000000000000081a3-entry_access_budget-sender_mode` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_target_resolution.py` | `test_protocol_verifier_target` | `protocol_verifier_0x00000000000000000000000000000000000081a3-surplus_budget-default_mode` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_target_resolution.py` | `test_protocol_verifier_target` | `protocol_verifier_0x00000000000000000000000000000000000081a3-surplus_budget-sender_mode` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_target_resolution.py` | `test_protocol_verifier_target_unrolls_batch` | `protocol_verifier_0x00000000000000000000000000000000000081a3` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_target_resolution.py` | `test_verify_frame_protocol_verifier_target` | `protocol_verifier_0x00000000000000000000000000000000000081a3` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_target_resolution.py` | `test_verify_frame_sender_delegated_to_protocol_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 5 | `test_transaction_hash.py` | `test_transaction_hash_covers_proofs` | `committed_proof_replaced` | the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved) |
| 1 | `test_value_transfer.py` | `test_value_transfer_to_protocol_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-affordable` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_value_transfer.py` | `test_value_transfer_to_protocol_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-exceeding_balance` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_verifier_address_state.py` | `test_call_ignores_code_at_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALL` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_verifier_address_state.py` | `test_call_ignores_code_at_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALLCODE` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_verifier_address_state.py` | `test_call_ignores_code_at_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_DELEGATECALL` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_verifier_address_state.py` | `test_call_ignores_code_at_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_STATICCALL` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_verifier_address_state.py` | `test_call_ignores_delegation_at_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALL` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_verifier_address_state.py` | `test_call_ignores_delegation_at_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALLCODE` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_verifier_address_state.py` | `test_call_ignores_delegation_at_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_DELEGATECALL` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_verifier_address_state.py` | `test_call_ignores_delegation_at_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_STATICCALL` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_verifier_address_state.py` | `test_proof_frame_ignores_code_at_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-invalid_proof_accepting_code` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_verifier_address_state.py` | `test_proof_frame_ignores_code_at_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-valid_proof_rejecting_code` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_verifier_address_state.py` | `test_selfdestruct_to_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_verifier_address_state.py` | `test_target_ignores_delegation_at_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-entry_frame` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_verifier_address_state.py` | `test_target_ignores_delegation_at_verifier` | `protocol_verifier_0x00000000000000000000000000000000000081a3-entry_transaction` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_verifier_address_state.py` | `test_verifier_address_as_sender` | `protocol_verifier_0x00000000000000000000000000000000000081a3` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_verifier_address_state.py` | `test_verifier_as_coinbase_of_its_proof` | `protocol_verifier_0x00000000000000000000000000000000000081a3-no_tip` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_verifier_address_state.py` | `test_verifier_as_coinbase_of_its_proof` | `protocol_verifier_0x00000000000000000000000000000000000081a3-tip` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_protocol_verifier_as_coinbase_is_warm` | `protocol_verifier_0x00000000000000000000000000000000000081a3` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_protocol_verifier_in_access_list_is_warm` | `tx_type_1-protocol_verifier_0x00000000000000000000000000000000000081a3` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_protocol_verifier_in_access_list_is_warm` | `tx_type_2-protocol_verifier_0x00000000000000000000000000000000000081a3` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_protocol_verifier_is_cold` | `protocol_verifier_0x00000000000000000000000000000000000081a3-default_frame-opcode_BALANCE` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_protocol_verifier_is_cold` | `protocol_verifier_0x00000000000000000000000000000000000081a3-default_frame-opcode_EXTCODECOPY` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_protocol_verifier_is_cold` | `protocol_verifier_0x00000000000000000000000000000000000081a3-default_frame-opcode_EXTCODEHASH` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_protocol_verifier_is_cold` | `protocol_verifier_0x00000000000000000000000000000000000081a3-default_frame-opcode_EXTCODESIZE` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_protocol_verifier_is_cold` | `protocol_verifier_0x00000000000000000000000000000000000081a3-sender_frame-opcode_BALANCE` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_protocol_verifier_is_cold` | `protocol_verifier_0x00000000000000000000000000000000000081a3-sender_frame-opcode_EXTCODECOPY` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_protocol_verifier_is_cold` | `protocol_verifier_0x00000000000000000000000000000000000081a3-sender_frame-opcode_EXTCODEHASH` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_protocol_verifier_is_cold` | `protocol_verifier_0x00000000000000000000000000000000000081a3-sender_frame-opcode_EXTCODESIZE` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_protocol_verifier_is_cold` | `protocol_verifier_0x00000000000000000000000000000000000081a3-verify_frame-opcode_BALANCE` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_protocol_verifier_is_cold` | `protocol_verifier_0x00000000000000000000000000000000000081a3-verify_frame-opcode_EXTCODECOPY` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_protocol_verifier_is_cold` | `protocol_verifier_0x00000000000000000000000000000000000081a3-verify_frame-opcode_EXTCODEHASH` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_protocol_verifier_is_cold` | `protocol_verifier_0x00000000000000000000000000000000000081a3-verify_frame-opcode_EXTCODESIZE` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_verifier_call_access_charge` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALL` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_verifier_call_access_charge` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALLCODE` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_verifier_call_access_charge` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_DELEGATECALL` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_verifier_call_access_charge` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_STATICCALL` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALL-child_reverts` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALL-frame_reverts` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALL-frame_succeeds` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALLCODE-child_reverts` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALLCODE-frame_reverts` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_CALLCODE-frame_succeeds` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_DELEGATECALL-child_reverts` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_DELEGATECALL-frame_reverts` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_DELEGATECALL-frame_succeeds` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_STATICCALL-child_reverts` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_STATICCALL-frame_reverts` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |
| 1 | `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `protocol_verifier_0x00000000000000000000000000000000000081a3-call_opcode_STATICCALL-frame_succeeds` | the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers |

## Cases of functions dropped whole

| File | Function | Cases |
|---|---|---|
| `test_approval_edges.py` | `test_default_code_approves_only_in_verify_frame` | 3 |
| `test_approval_edges.py` | `test_sender_creation_shortfall_halts_payment_approval` | 1 |
| `test_blob_introspection.py` | `test_blob_introspection` | 2 |
| `test_blob_introspection.py` | `test_blob_introspection_in_verify_frame` | 1 |
| `test_blob_introspection.py` | `test_blob_transaction_with_contract_verifier` | 2 |
| `test_blob_limits.py` | `test_frame_and_blob_txs_against_the_block_blob_limit` | 4 |
| `test_blob_network_wrapper.py` | `test_reject_frame_tx_network_wrapper_in_block` | 1 |
| `test_block_access_lists.py` | `test_bal_atomic_batch_skipped_frame_absent` | 1 |
| `test_block_access_lists.py` | `test_bal_atomic_batch_write` | 2 |
| `test_block_access_lists.py` | `test_bal_frame_revert_write_dropped` | 1 |
| `test_block_access_lists.py` | `test_bal_proof_frame_accounts` | 1 |
| `test_block_access_lists.py` | `test_bal_protocol_verifier_target_entry_charge` | 9 |
| `test_block_access_lists.py` | `test_bal_protocol_verifier_touched` | 18 |
| `test_block_access_lists.py` | `test_bal_sponsored_payer_and_sender` | 1 |
| `test_block_access_lists.py` | `test_bal_unaffordable_designation_absent` | 1 |
| `test_gas_settlement.py` | `test_batch_unroll_refill_restores_spent_gas` | 1 |
| `test_gas_settlement.py` | `test_frame_revert_refill_restores_spent_gas` | 1 |
| `test_proof_frames.py` | `test_committed_protocol_verifier_claim` | 6 |
| `test_proof_frames.py` | `test_default_code_claim` | 9 |
| `test_proof_frames.py` | `test_default_code_frame_data` | 13 |
| `test_proof_frames.py` | `test_default_code_gas` | 2 |
| `test_proof_frames.py` | `test_default_code_of_p256_account` | 1 |
| `test_proof_frames.py` | `test_default_code_without_proofs` | 2 |
| `test_proof_frames.py` | `test_protocol_verifier_claims` | 41 |
| `test_state_gas.py` | `test_approve_creates_sender` | 2 |
| `test_state_gas.py` | `test_approve_sender_creation_unaffordable` | 2 |
| `test_state_gas.py` | `test_batch_unroll_restores_refilled_receipt` | 1 |
| `test_state_gas.py` | `test_call_revert_restores_refilled_receipt` | 1 |
| `test_state_gas.py` | `test_cross_frame_refill` | 1 |
| `test_state_gas.py` | `test_frame_revert_restores_refilled_receipt` | 1 |
| `test_state_gas.py` | `test_refill_after_intermediate_modification` | 1 |
| `test_state_gas.py` | `test_reversion_restores_charge_ownership` | 3 |
| `test_state_gas.py` | `test_same_frame_refill` | 1 |
| `test_state_gas.py` | `test_state_gas_exhaustion` | 2 |
| `test_static_validity.py` | `test_gas_limit_cap_exempts_state_gas` | 1 |
| `test_static_validity.py` | `test_gas_limit_cap_exempts_state_gas_transaction` | 1 |

## New cases

| File | Function | Case |
|---|---|---|
| `test_approval_edges.py` | `test_default_code_refuses_explicit_digest_proof` | `execution-sig_hash_valid_twin` |
| `test_approval_edges.py` | `test_default_code_refuses_explicit_digest_proof` | `execution_and_payment-sig_hash_valid_twin` |
| `test_approval_edges.py` | `test_default_code_refuses_explicit_digest_proof` | `payment-sig_hash_valid_twin` |
| `test_ostia_refusals.py` | `test_claim_to_the_eips_verifiers` | `claim_to_0x81a1` |
| `test_ostia_refusals.py` | `test_claim_to_the_eips_verifiers` | `claim_to_0x81a2` |
| `test_ostia_refusals.py` | `test_claim_to_the_eips_verifiers` | `claim_to_0x81a3` |
| `test_ostia_refusals.py` | `test_claim_to_the_eips_verifiers` | `mldsa65_valid_twin` |
| `test_ostia_refusals.py` | `test_codeless_sponsor_verify_frame_reverts` | `account_payer_valid_twin` |
| `test_ostia_refusals.py` | `test_codeless_sponsor_verify_frame_reverts` | `codeless_payer_default_code_reverts` |
| `test_ostia_refusals.py` | `test_eips_verifier_addresses_are_ordinary` | `0x81a1` |
| `test_ostia_refusals.py` | `test_eips_verifier_addresses_are_ordinary` | `0x81a2` |
| `test_ostia_refusals.py` | `test_eips_verifier_addresses_are_ordinary` | `0x81a3` |
| `test_ostia_refusals.py` | `test_eoa_verify_frame_reverts` | `account_sender_valid_twin` |
| `test_ostia_refusals.py` | `test_eoa_verify_frame_reverts` | `eoa_sender_default_code_reverts` |
| `test_ostia_refusals.py` | `test_mldsa_claims` | `other_levels_proof-level_65` |
| `test_ostia_refusals.py` | `test_mldsa_claims` | `other_levels_proof-level_87` |
| `test_ostia_refusals.py` | `test_mldsa_claims` | `other_message-level_65` |
| `test_ostia_refusals.py` | `test_mldsa_claims` | `other_message-level_87` |
| `test_ostia_refusals.py` | `test_mldsa_claims` | `overlong_proof-level_65` |
| `test_ostia_refusals.py` | `test_mldsa_claims` | `overlong_proof-level_87` |
| `test_ostia_refusals.py` | `test_mldsa_claims` | `short_proof-level_65` |
| `test_ostia_refusals.py` | `test_mldsa_claims` | `short_proof-level_87` |
| `test_ostia_refusals.py` | `test_mldsa_claims` | `too_little_gas-level_65` |
| `test_ostia_refusals.py` | `test_mldsa_claims` | `too_little_gas-level_87` |
| `test_ostia_refusals.py` | `test_mldsa_claims` | `valid-level_65` |
| `test_ostia_refusals.py` | `test_mldsa_claims` | `valid-level_87` |
| `test_ostia_refusals.py` | `test_mldsa_claims` | `wrong_key_hash-level_65` |
| `test_ostia_refusals.py` | `test_mldsa_claims` | `wrong_key_hash-level_87` |
| `test_ostia_refusals.py` | `test_no_claim_account_needs_no_proof` | `(no parameters)` |
| `test_proof_accounts.py` | `test_eoa_migrates_to_account` | `scheme_mldsa65-proof_eoa_proof` |
| `test_proof_accounts.py` | `test_reference_paymaster_pay_path` | `case_canonical_secp256k1` |
| `test_proof_accounts.py` | `test_reference_paymaster_pay_path` | `case_canonical_secp256k1_no_proof` |
| `test_proof_frames.py` | `test_other_precompile_as_verifier` | `precompile_0x0000000000000000000000000000000000000012` |
| `test_proof_frames.py` | `test_other_precompile_as_verifier` | `precompile_0x0000000000000000000000000000000000000013` |
| `test_proof_frames.py` | `test_other_precompile_as_verifier` | `precompile_0x0000000000000000000000000000000000000014` |
| `test_proof_frames.py` | `test_proof_frame_static_constraints` | `reserved_flag_8_on_default` |
| `test_proof_frames.py` | `test_proof_frame_static_constraints` | `reserved_flag_8_on_proof` |
| `test_proof_frames.py` | `test_proof_frame_static_constraints` | `reserved_flag_8_on_verify` |
| `test_proof_frames.py` | `test_proof_frame_static_constraints_transaction` | `reserved_flag_8_on_default` |
| `test_proof_frames.py` | `test_proof_frame_static_constraints_transaction` | `reserved_flag_8_on_proof` |
| `test_proof_frames.py` | `test_proof_frame_static_constraints_transaction` | `reserved_flag_8_on_verify` |
| `test_proof_frames.py` | `test_pure_context_call_to_precompile` | `mldsa87_verifier-call_op_CALL` |
| `test_proof_frames.py` | `test_pure_context_call_to_precompile` | `mldsa87_verifier-call_op_CALLCODE` |
| `test_proof_frames.py` | `test_pure_context_call_to_precompile` | `mldsa87_verifier-call_op_DELEGATECALL` |
| `test_proof_frames.py` | `test_pure_context_staticcall` | `inactive_0x15` |
| `test_proof_frames.py` | `test_pure_context_staticcall` | `inactive_0x81a1` |
| `test_proof_frames.py` | `test_pure_context_staticcall` | `mldsa44_precompile` |
| `test_proof_frames.py` | `test_pure_context_staticcall` | `mldsa65_precompile` |
| `test_proof_frames.py` | `test_pure_context_staticcall` | `mldsa87_precompile` |
| `test_protocol_verifier_calls.py` | `test_call_to_account_delegating_to_verifier` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALL` |
| `test_protocol_verifier_calls.py` | `test_call_to_account_delegating_to_verifier` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALLCODE` |
| `test_protocol_verifier_calls.py` | `test_call_to_account_delegating_to_verifier` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_DELEGATECALL` |
| `test_protocol_verifier_calls.py` | `test_call_to_account_delegating_to_verifier` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_STATICCALL` |
| `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `ordinary_account_0x00000000000000000000000000000000000081a1-tx_type_0-non_zero_value` |
| `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `ordinary_account_0x00000000000000000000000000000000000081a1-tx_type_0-zero_value` |
| `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `ordinary_account_0x00000000000000000000000000000000000081a1-tx_type_1-non_zero_value` |
| `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `ordinary_account_0x00000000000000000000000000000000000081a1-tx_type_1-zero_value` |
| `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `ordinary_account_0x00000000000000000000000000000000000081a1-tx_type_2-non_zero_value` |
| `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `ordinary_account_0x00000000000000000000000000000000000081a1-tx_type_2-zero_value` |
| `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `ordinary_account_0x00000000000000000000000000000000000081a1-tx_type_3-non_zero_value` |
| `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `ordinary_account_0x00000000000000000000000000000000000081a1-tx_type_3-zero_value` |
| `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `ordinary_account_0x00000000000000000000000000000000000081a1-tx_type_4-non_zero_value` |
| `test_protocol_verifier_calls.py` | `test_transaction_to_account_delegating_to_verifier` | `ordinary_account_0x00000000000000000000000000000000000081a1-tx_type_4-zero_value` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_at_depth` | `ordinary_account_0x00000000000000000000000000000000000081a1` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALL-cost` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALL-no_gas` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALL-surplus` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALLCODE-cost` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALLCODE-no_gas` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALLCODE-surplus` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_DELEGATECALL-cost` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_DELEGATECALL-no_gas` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_DELEGATECALL-surplus` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_STATICCALL-cost` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_STATICCALL-no_gas` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_consumes_forwarded_gas` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_STATICCALL-surplus` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALL-call_input_accepted_proof` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALL-call_input_no_input` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALL-call_input_rejected_proof` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALLCODE-call_input_accepted_proof` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALLCODE-call_input_no_input` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALLCODE-call_input_rejected_proof` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_DELEGATECALL-call_input_accepted_proof` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_DELEGATECALL-call_input_no_input` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_DELEGATECALL-call_input_rejected_proof` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_STATICCALL-call_input_accepted_proof` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_STATICCALL-call_input_no_input` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_fails` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_STATICCALL-call_input_rejected_proof` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_from_initcode` | `ordinary_account_0x00000000000000000000000000000000000081a1-create_opcode_CREATE` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_from_initcode` | `ordinary_account_0x00000000000000000000000000000000000081a1-create_opcode_CREATE2` |
| `test_protocol_verifier_calls.py` | `test_verifier_call_in_atomic_batch` | `ordinary_account_0x00000000000000000000000000000000000081a1` |
| `test_protocol_verifier_calls.py` | `test_verify_frame_calling_verifier` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALL` |
| `test_protocol_verifier_calls.py` | `test_verify_frame_calling_verifier` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALLCODE` |
| `test_protocol_verifier_calls.py` | `test_verify_frame_calling_verifier` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_DELEGATECALL` |
| `test_protocol_verifier_calls.py` | `test_verify_frame_calling_verifier` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_STATICCALL` |
| `test_static_validity.py` | `test_invalid_tx_fields` | `nonce_keys_not_empty` |
| `test_static_validity.py` | `test_invalid_tx_fields` | `one_blob_hash` |
| `test_static_validity.py` | `test_invalid_tx_fields` | `state_gas_limit_one` |
| `test_static_validity.py` | `test_invalid_tx_fields_transaction` | `nonce_keys_not_empty` |
| `test_static_validity.py` | `test_invalid_tx_fields_transaction` | `one_blob_hash` |
| `test_static_validity.py` | `test_invalid_tx_fields_transaction` | `state_gas_limit_one` |
| `test_target_resolution.py` | `test_verify_frame_sender_delegated_to_protocol_verifier` | `protocol_verifier_0x0000000000000000000000000000000000007713-approving_account_valid_twin` |
| `test_target_resolution.py` | `test_verify_frame_sender_delegated_to_protocol_verifier` | `protocol_verifier_0x0000000000000000000000000000000000007714-approving_account_valid_twin` |
| `test_value_transfer.py` | `test_value_transfer_exceeding_balance_to_precompile_delegate` | `precompile_0x0000000000000000000000000000000000000012` |
| `test_value_transfer.py` | `test_value_transfer_exceeding_balance_to_precompile_delegate` | `precompile_0x0000000000000000000000000000000000000013` |
| `test_value_transfer.py` | `test_value_transfer_exceeding_balance_to_precompile_delegate` | `precompile_0x0000000000000000000000000000000000000014` |
| `test_warmth.py` | `test_precompile_is_warm` | `precompile_0x0000000000000000000000000000000000000012` |
| `test_warmth.py` | `test_precompile_is_warm` | `precompile_0x0000000000000000000000000000000000000013` |
| `test_warmth.py` | `test_precompile_is_warm` | `precompile_0x0000000000000000000000000000000000000014` |
| `test_warmth.py` | `test_protocol_verifier_as_coinbase_is_warm` | `ordinary_account_0x00000000000000000000000000000000000081a1` |
| `test_warmth.py` | `test_protocol_verifier_in_access_list_is_warm` | `ordinary_account_0x00000000000000000000000000000000000081a1-tx_type_1` |
| `test_warmth.py` | `test_protocol_verifier_in_access_list_is_warm` | `ordinary_account_0x00000000000000000000000000000000000081a1-tx_type_2` |
| `test_warmth.py` | `test_protocol_verifier_is_cold` | `ordinary_account_0x00000000000000000000000000000000000081a1-default_frame-opcode_BALANCE` |
| `test_warmth.py` | `test_protocol_verifier_is_cold` | `ordinary_account_0x00000000000000000000000000000000000081a1-default_frame-opcode_EXTCODECOPY` |
| `test_warmth.py` | `test_protocol_verifier_is_cold` | `ordinary_account_0x00000000000000000000000000000000000081a1-default_frame-opcode_EXTCODEHASH` |
| `test_warmth.py` | `test_protocol_verifier_is_cold` | `ordinary_account_0x00000000000000000000000000000000000081a1-default_frame-opcode_EXTCODESIZE` |
| `test_warmth.py` | `test_protocol_verifier_is_cold` | `ordinary_account_0x00000000000000000000000000000000000081a1-sender_frame-opcode_BALANCE` |
| `test_warmth.py` | `test_protocol_verifier_is_cold` | `ordinary_account_0x00000000000000000000000000000000000081a1-sender_frame-opcode_EXTCODECOPY` |
| `test_warmth.py` | `test_protocol_verifier_is_cold` | `ordinary_account_0x00000000000000000000000000000000000081a1-sender_frame-opcode_EXTCODEHASH` |
| `test_warmth.py` | `test_protocol_verifier_is_cold` | `ordinary_account_0x00000000000000000000000000000000000081a1-sender_frame-opcode_EXTCODESIZE` |
| `test_warmth.py` | `test_protocol_verifier_is_cold` | `ordinary_account_0x00000000000000000000000000000000000081a1-verify_frame-opcode_BALANCE` |
| `test_warmth.py` | `test_protocol_verifier_is_cold` | `ordinary_account_0x00000000000000000000000000000000000081a1-verify_frame-opcode_EXTCODECOPY` |
| `test_warmth.py` | `test_protocol_verifier_is_cold` | `ordinary_account_0x00000000000000000000000000000000000081a1-verify_frame-opcode_EXTCODEHASH` |
| `test_warmth.py` | `test_protocol_verifier_is_cold` | `ordinary_account_0x00000000000000000000000000000000000081a1-verify_frame-opcode_EXTCODESIZE` |
| `test_warmth.py` | `test_verifier_call_access_charge` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALL` |
| `test_warmth.py` | `test_verifier_call_access_charge` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALLCODE` |
| `test_warmth.py` | `test_verifier_call_access_charge` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_DELEGATECALL` |
| `test_warmth.py` | `test_verifier_call_access_charge` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_STATICCALL` |
| `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALL-child_reverts` |
| `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALL-frame_reverts` |
| `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALL-frame_succeeds` |
| `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALLCODE-child_reverts` |
| `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALLCODE-frame_reverts` |
| `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_CALLCODE-frame_succeeds` |
| `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_DELEGATECALL-child_reverts` |
| `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_DELEGATECALL-frame_reverts` |
| `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_DELEGATECALL-frame_succeeds` |
| `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_STATICCALL-child_reverts` |
| `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_STATICCALL-frame_reverts` |
| `test_warmth.py` | `test_warmth_from_failed_verifier_call` | `ordinary_account_0x00000000000000000000000000000000000081a1-call_opcode_STATICCALL-frame_succeeds` |
