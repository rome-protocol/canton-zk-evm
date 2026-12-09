#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""
Write GROUPS.md: the split of EELS's EIP-8141 test functions into the six groups of the port, with what became of each.

    python3 tests/frames/eels/groups.py EELS_TREE > tests/frames/eels/GROUPS.md

`EELS_TREE` is the tree `build.sh` made: `tests/bogota/eip8141_frame_transactions` holds EELS's sources as pinned and
`tests/ostia/eip8141_frame_transactions` the port. A function present in both is carried; one only in the first is
dropped, with the reason below; one only in the second is new.

The groups (the same words as the design):

1. the three verifiers' own behaviour (`0x81a1` secp256k1, `0x81a2` P-256, `0x81a3` leanSPHINCS): their cases and
   helpers are dropped; whole tests only where every case is one verifier's variant;
2. claims to the three addresses: refusal tests, each beside a valid twin;
3. default-code approval: refusal tests (an account without code cannot approve) beside valid twins;
4. the canonical paymaster: a refusal test beside its valid twin;
5. tests that hold for any protocol verifier or any claim, pointed at `0x7713` and `0x7714`;
6. everything else, with the sender replaced.
"""
import ast
import glob
import os
import re
import sys

# (file, function) -> (group, reason it is not carried)
DROPPED = {
    ("test_proof_frames.py", "test_protocol_verifier_claims"): (1, "every case is one verifier's own variant; its ML-DSA counterpart is `test_mldsa_claims`"),
    ("test_proof_frames.py", "test_secp256k1_proof_of_another_account"): (1, "secp256k1's own rules"),
    ("test_proof_frames.py", "test_secp256k1_claim_proved_by_two_signatures"): (1, "two valid signatures of one digest: the framework's ML-DSA signer is deterministic"),
    ("test_proof_frames.py", "test_committed_protocol_verifier_claim"): (1, "the commit flag is gone at the pinned revision of the EIP (bit 3 is reserved)"),
    ("test_proof_frames.py", "test_default_code_claim"): (3, "an account without code cannot approve; the rule is `test_eoa_verify_frame_reverts`"),
    ("test_proof_frames.py", "test_default_code_without_proofs"): (3, "as above"),
    ("test_proof_frames.py", "test_default_code_frame_data"): (3, "as above"),
    ("test_proof_frames.py", "test_default_code_of_p256_account"): (3, "as above"),
    ("test_proof_frames.py", "test_default_code_gas"): (3, "as above"),
    ("test_approval_edges.py", "test_default_code_approves_only_in_verify_frame"): (3, "default code never approves, so there is no mode it approves in"),
    ("test_approval_edges.py", "test_sender_creation_shortfall_halts_payment_approval"): (6, "the sender must have code to approve execution, so it is never dead at a payment approval (P2 ii cannot be reached)"),
}
STATE_GAS = "one gas dimension (P1): no state gas, no refill, no state reservation"
for f, names in {
    "test_state_gas.py": ["test_same_frame_refill", "test_cross_frame_refill", "test_state_gas_exhaustion", "test_approve_creates_sender", "test_approve_sender_creation_unaffordable", "test_refill_after_intermediate_modification", "test_batch_unroll_restores_refilled_receipt", "test_frame_revert_restores_refilled_receipt", "test_call_revert_restores_refilled_receipt", "test_reversion_restores_charge_ownership"],
    "test_gas_settlement.py": ["test_batch_unroll_refill_restores_spent_gas", "test_frame_revert_refill_restores_spent_gas"],
    "test_static_validity.py": ["test_gas_limit_cap_exempts_state_gas", "test_gas_limit_cap_exempts_state_gas_transaction"],
}.items():
    for n in names:
        DROPPED[(f, n)] = (6, STATE_GAS)
for f in ("test_blob_introspection.py", "test_blob_limits.py", "test_blob_network_wrapper.py"):
    DROPPED[(f, "*")] = (6, "blob versioned hashes must be empty (P6)")
DROPPED[("test_block_access_lists.py", "*")] = (5, "Osaka has no block access list (EIP-7928)")


def funcs(directory):
    out = {}
    for path in sorted(glob.glob(directory + "/test_*.py")):
        source = open(path, encoding="utf-8").read()
        for node in ast.walk(ast.parse(source)):
            if isinstance(node, ast.FunctionDef) and node.name.startswith("test_"):
                lines = source.splitlines()[node.lineno - 1:node.end_lineno]
                out[(os.path.basename(path), node.name)] = "\n".join(lines).lower()
    return out


def group_of(key, text):
    name = key[1]
    if name == "test_reference_paymaster_pay_path":
        return 4
    verifier_words = re.search(r"secp256k1|p256|leansphincs|protocol verifier|protocol_verifier", text)
    default_code = re.search(r"default code|default_code", text)
    if key[0] == "test_proof_frames.py" and name.startswith("test_default_code"):
        return 3
    if "protocol_verifier" in name or key[0] in ("test_protocol_verifier_calls.py", "test_verifier_address_state.py", "test_hasclaim.py", "test_block_access_lists.py"):
        return 5
    if key[0] == "test_proof_accounts.py" and name != "test_reference_paymaster_pay_path":
        return 5
    if verifier_words:
        return 5
    if default_code:
        return 3
    return 6


def main(tree):
    base = funcs(os.path.join(tree, "tests/bogota/eip8141_frame_transactions"))
    port = funcs(os.path.join(tree, "tests/ostia/eip8141_frame_transactions"))
    rows = []
    for key, text in sorted(base.items()):
        group = group_of(key, text)
        if key in port:
            rows.append((group, key, "carried", ""))
            continue
        reason = DROPPED.get(key) or DROPPED.get((key[0], "*"))
        if reason is None:
            raise SystemExit(f"no reason for the dropped {key}")
        rows.append((reason[0] if key not in DROPPED else DROPPED[key][0], key, "dropped", reason[1]))
    for key in sorted(port):
        if key not in base:
            group = 2 if key[1] in ("test_claim_to_the_eips_verifiers",) else 3 if "verify_frame_reverts" in key[1] else 5
            rows.append((group, key, "new", ""))
    counts = {}
    for group, _, status, _ in rows:
        counts.setdefault(group, {}).setdefault(status, 0)
        counts[group][status] += 1
    print("# Groups of EELS's EIP-8141 tests under the Ostia fork")
    print()
    print("Written by `groups.py` from EELS's sources as pinned and the port. A function in both is carried (often with cases changed), one only")
    print("in the first is dropped (with its reason), one only in the second is new. The groups: 1 the three verifiers' own behaviour; 2 claims to")
    print("their addresses; 3 default-code approval; 4 the canonical paymaster; 5 tests for any protocol verifier or claim, pointed at `0x7713` and")
    print("`0x7714`; 6 everything else, with the sender replaced. `README.md` says what each group became.")
    print()
    print("| Group | carried | dropped | new |")
    print("|---|---|---|---|")
    for group in sorted(counts):
        c = counts[group]
        print(f"| {group} | {c.get('carried', 0)} | {c.get('dropped', 0)} | {c.get('new', 0)} |")
    total = {s: sum(c.get(s, 0) for c in counts.values()) for s in ("carried", "dropped", "new")}
    print(f"| all | {total['carried']} | {total['dropped']} | {total['new']} |")
    print()
    print("| Group | File | Function | What became of it |")
    print("|---|---|---|---|")
    for group, key, status, reason in sorted(rows, key=lambda r: (r[0], r[1])):
        note = status if not reason else f"{status}: {reason}"
        print(f"| {group} | `{key[0]}` | `{key[1]}` | {note} |")


if __name__ == "__main__":
    main(sys.argv[1])
