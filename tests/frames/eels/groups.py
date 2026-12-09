#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""
Write GROUPS.md and CASES.md: the split of EELS's EIP-8141 tests into the six groups of the port, and what became of each
test function and each case.

    python3 tests/frames/eels/groups.py groups EELS_TREE IDS_DIR > tests/frames/eels/GROUPS.md
    python3 tests/frames/eels/groups.py cases  EELS_TREE IDS_DIR > tests/frames/eels/CASES.md

`EELS_TREE` is the tree `build.sh` made: `tests/bogota/eip8141_frame_transactions` holds EELS's sources as pinned and
`tests/ostia/eip8141_frame_transactions` the port. `IDS_DIR` holds `ids-base.txt` (the test ids EELS's own sources
collect under the Bogota fork) and `ids-port.txt` (the port's under the Ostia fork), which `collect.sh` writes.

The split of functions is written down in `groups.tsv`, one row for each of EELS's 218 test functions and for each new
one, settled by reading the tests (the old file came from a keyword search). This program holds that table to the
sources and to the collected ids, and fails when they disagree:

- every function of EELS's sources has one row, and its status (carried, renamed, dropped) is what the port holds;
- every function only the port holds has a row of status `new`;
- every function of groups 2 to 4 that the port holds names its refusal cases and its valid twin (regular expressions on
  the case ids), and both are among the collected ids; `-` marks a function whose cases are all valid.

A case is of a base function; its id is the parameters with the fork and the test format left out. It is carried when
the port has the same id, re-pointed or renamed when it has the id the rules below give (a verifier of the profile in the
place of one of the EIP's, a parameter without the proof commit flag), and dropped otherwise; a dropped case needs a rule
that gives its reason, and a rule that matches no case is an error. A case only the port has is new.
"""
import ast
import collections
import glob
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
TESTS = "tests/{}/eip8141_frame_transactions"
NATIVE = {"state_test", "blockchain_test", "transaction_test"}
A1 = "0x00000000000000000000000000000000000081a1"
A2 = "0x00000000000000000000000000000000000081a2"
A3 = "0x00000000000000000000000000000000000081a3"
V65 = "0x0000000000000000000000000000000000007713"
V87 = "0x0000000000000000000000000000000000007714"

GROUP_NAMES = {
    1: "the three verifiers' own behaviour (`0x81a1` secp256k1, `0x81a2` P-256, `0x81a3` leanSPHINCS)",
    2: "claims to `0x81a1`, `0x81a2` and `0x81a3`: refusal tests, each beside a valid twin",
    3: "default-code approval: refusal tests (an account without code cannot approve), each beside a valid twin",
    4: "the canonical paymaster: a refusal test beside its valid twin",
    5: "tests that hold for any protocol verifier or any claim, pointed at `0x7713` and `0x7714`",
    6: "everything else, with the sender replaced",
}

THIRD = "the EIP's third verifier (leanSPHINCS, `0x81a3`) has no counterpart: Ostia has two protocol verifiers"
FLAG = "the proof commit flag is gone at the EIP revision rule set 1 follows (bit 3 is reserved)"

# (function regex, base case id regex, group, reason): the cases the port does not carry.
DROPPED_CASES = [
    (r".*", re.escape("protocol_verifier_" + A3), 1, THIRD),
    (r"test_protocol_verifier_gas", r"-leansphincs$", 1, THIRD),
    (r"test_account_(deploys_itself|rejects_other_claims)|test_eoa_migrates_to_account", r"^scheme_leansphincs", 1, THIRD),
    (r"test_account_attests_hash", r"^scheme_p256", 1, "the P-256 scheme has no counterpart: the schemes are the two ML-DSA levels and a contract"),
    (r"test_block_capacity_reservations", r"^state_reservation", 6, "no state reservation: one gas dimension (P1)"),
    (r"test_(gasprice|max_fee_boundary)", r"^one_blob", 6, "blob versioned hashes must be empty (P6)"),
    (r"test_storage_refund_settlement", r"pre_refund$", 6, "EIP-7778 (the block counts gas before the refund) is not in Osaka: the block counts what the payer is charged"),
    (r"test_pure_context_opcodes", r"^allowed-(DUPN|SWAPN|EXCHANGE)$", 5, "DUPN, SWAPN and EXCHANGE (EIP-8024) are not opcodes of Osaka"),
    (r"test_pure_context_opcodes", r"^halts-SLOTNUM$", 5, "SLOTNUM (EIP-7843) is not an opcode of Osaka"),
    (r"test_pure_context_staticcall", r"^inactive_0x12$", 5, "0x12 is active on Ostia (it is the ML-DSA-44 check of EIP-8355, not a verifier), so a `STATICCALL` to it is valid, not a refusal; the inactive-precompile rule is `inactive_0x15`"),
    (r"test_non_verify_frame_cannot_read_proof", r"^committed-", 5, FLAG),
    (r"test_proof_frame_static_constraints(_transaction)?", r"^commit_", 5, FLAG + ": the reserved-flag cases (`reserved_flag_8_on_*`) take their place"),
    (r"test_sig_hash_elides_proofs", r"-commit_True$", 5, FLAG),
    (r"test_transaction_hash_covers_proofs", r"^committed_proof_replaced$", 5, FLAG),
]

# (function regex, text in the base id, text in the port id, kind): how a base case id becomes a port case id.
REWRITES = [
    (r".*", "protocol_verifier_" + A1, "protocol_verifier_" + V65, "re-pointed"),
    (r".*", "protocol_verifier_" + A2, "protocol_verifier_" + V87, "re-pointed"),
    (r"test_protocol_verifier_gas", "-secp256k1", "-mldsa65", "re-pointed"),
    (r"test_protocol_verifier_gas", "-p256", "-mldsa87", "re-pointed"),
    (r"test_hasclaim_operands", "verifier_secp256k1", "verifier_mldsa65", "re-pointed"),
    (r"test_account_(deploys_itself|rejects_other_claims)|test_eoa_migrates_to_account", "scheme_secp256k1", "scheme_mldsa65", "re-pointed"),
    (r"test_account_(deploys_itself|rejects_other_claims)|test_eoa_migrates_to_account", "scheme_p256", "scheme_mldsa87", "re-pointed"),
    (r"test_account_attests_hash", "scheme_secp256k1", "scheme_mldsa65", "re-pointed"),
    (r"test_account_attests_hash", "scheme_leansphincs", "scheme_mldsa87", "re-pointed"),
    (r"test_proof_frames_in_one_block", "secp256k1_sig_hash", "mldsa65_sig_hash", "re-pointed"),
    (r"test_pure_context_call_to_precompile", "secp256k1_verifier", "mldsa65_verifier", "re-pointed"),
    (r"test_calldata_floor_with_state_gas", "eoa_sender", "no_claim_account_sender", "re-pointed"),
    (r"test_non_verify_frame_cannot_read_proof", "uncommitted-", "", "renamed"),
    (r"test_sig_hash_elides_proofs", "-uncommitted", "", "renamed"),
    (r"test_transaction_hash_covers_proofs", "uncommitted_proof", "proof", "renamed"),
    (r"test_transaction_hash_vectors", "name_replace-uncommitted", "name_replace-sighash-proof", "renamed"),
    (r"test_transaction_hash_vectors", "name_replace-committed", "name_replace-explicit-proof", "renamed"),
]
# Functions whose port cases carry one more parameter value than the base's.
EXTRA_TOKENS = {
    "test_default_code_refuses_explicit_digest_proof": "explicit_digest",
    "test_verify_frame_sender_delegated_to_protocol_verifier": "protocol_verifier",
}
# Base functions that became another, whose cases are looked up under the new name and for each verifier of the profile.
FUNCTION_RENAMES = {
    "test_secp256k1_proof_of_another_account": "test_mldsa_proof_of_another_account",
    "test_secp256k1_claim_proved_by_two_signatures": "test_mldsa_claim_proved_by_two_signatures",
}

# The ordinary-account cases of the protocol-verifier tests (AR14): `0x81a1` as an account with no code.
# function -> (carried?, case-id regex the port's ids must hold, or the reason it is not carried).
ORDINARY = {
    "test_verifier_call_fails": (True, "ordinary_account_"),
    "test_verifier_call_consumes_forwarded_gas": (True, "ordinary_account_"),
    "test_verifier_call_consumes_all_gas": (True, "codeless_account"),
    "test_verify_frame_calling_verifier": (True, "ordinary_account_"),
    "test_verifier_call_at_depth": (True, "ordinary_account_"),
    "test_verifier_call_from_initcode": (True, "ordinary_account_"),
    "test_verifier_call_in_atomic_batch": (True, "ordinary_account_"),
    "test_call_to_account_delegating_to_verifier": (True, "ordinary_account_"),
    "test_transaction_to_account_delegating_to_verifier": (True, "ordinary_account_"),
    "test_protocol_verifier_is_cold": (True, "ordinary_account_"),
    "test_verifier_call_access_charge": (True, "ordinary_account_"),
    "test_warmth_from_failed_verifier_call": (True, "ordinary_account_"),
    "test_protocol_verifier_as_coinbase_is_warm": (True, "ordinary_account_"),
    "test_protocol_verifier_in_access_list_is_warm": (True, "ordinary_account_"),
    "test_bal_protocol_verifier_touched": (False, "dropped with the block access list tests: Osaka has no block access list"),
    "test_bal_protocol_verifier_target_entry_charge": (False, "dropped with the block access list tests: Osaka has no block access list"),
    "test_committed_protocol_verifier_claim": (False, "dropped: the proof commit flag is gone"),
    "test_protocol_verifier_charged_in_each_proof_frame": (False, "a proof frame to an account with no code never holds its claim (AR14): `test_claim_to_the_eips_verifiers[claim_to_0x81a1]` refuses it, so there is no evaluation to charge twice"),
    "test_protocol_verifier_cold_after_its_proof_frame": (False, "a proof frame to `0x81a1` never holds its claim (AR14), so there is no evaluation after which it could be warm or cold"),
    "test_protocol_verifier_in_several_transactions": (False, "a proof frame to `0x81a1` never holds its claim (AR14): the refusal is `test_claim_to_the_eips_verifiers[claim_to_0x81a1]`"),
    "test_verifier_delegated_to_protocol_verifier": (False, "a verifier that designates an account with no code runs no code, which is `test_contract_verifier_without_code[delegated_to_*]`"),
    "test_pure_context_staticcall_to_protocol_verifier": (False, "a `STATICCALL` to an account that is no active precompile halts the pure context: `test_pure_context_staticcall[inactive_0x81a1]` and `[empty_account]`"),
    "test_verifier_call_with_value": (False, "a value call to an account with no code is Osaka's plain value transfer, not an EIP-8141 rule"),
    "test_transaction_to_verifier": (False, "a transaction of another type to an account with no code is a plain transfer, not an EIP-8141 rule"),
    "test_protocol_verifier_target": (False, "a frame that targets an account with no code succeeds: `test_protocol_verifier_neighbour` runs it at the addresses next to the verifiers"),
    "test_verify_frame_protocol_verifier_target": (False, "a `VERIFY` frame that targets an account with no code runs the default code, which reverts: `test_eoa_verify_frame_reverts`"),
    "test_protocol_verifier_target_unrolls_batch": (False, "the batch is unrolled by a frame that halts, and a frame to an account with no code does not halt: `test_protocol_verifier_neighbour`"),
    "test_delegated_to_protocol_verifier_target": (False, "a designation that names an account with no code is followed as one naming a precompile is: `test_delegated_to_precompile_target`"),
    "test_verify_frame_sender_delegated_to_protocol_verifier": (False, "a sender that designates an account with no code has a `VERIFY` frame that runs nothing and approves nothing, as with the designation of a precompile: `test_verify_frame_delegated_to_precompile_target`"),
    "test_value_transfer_to_protocol_verifier": (False, "a value transfer to an account with no code succeeds and moves the value: `test_value_transfer`"),
    "test_selfdestruct_to_verifier": (False, "a `SELFDESTRUCT` beneficiary with no code is an ordinary account (Osaka's rule); a proof frame to `0x81a1` never holds"),
    "test_verifier_as_coinbase_of_its_proof": (False, "a proof frame to `0x81a1` never holds its claim (AR14); the coinbase's warmth is `test_protocol_verifier_as_coinbase_is_warm`"),
    "test_proof_frame_ignores_code_at_verifier": (False, "code at `0x81a1` is the code of a contract verifier, which runs: `test_contract_verifier_outcome`"),
    "test_call_ignores_code_at_verifier": (False, "code at `0x81a1` is an ordinary contract's, which runs when called"),
    "test_call_ignores_delegation_at_verifier": (False, "a designation at `0x81a1` is followed as at any account: `test_call_to_account_delegating_to_verifier`"),
    "test_target_ignores_delegation_at_verifier": (False, "a designation at `0x81a1` is followed as at any account: `test_delegated_target_entry_charge`"),
    "test_verifier_address_as_sender": (False, "a sender at `0x81a1` that holds code approving everything is an ordinary contract sender: `test_contract_sender_approves`"),
}


def functions(directory):
    result = {}
    for path in sorted(glob.glob(directory + "/test_*.py")):
        for node in ast.parse(open(path, encoding="utf-8").read()).body:
            if isinstance(node, ast.FunctionDef) and node.name.startswith("test_"):
                result[(os.path.basename(path), node.name)] = " ".join((ast.get_docstring(node) or "").split())
    return result


def read_table():
    rows = []
    for line in open(os.path.join(HERE, "groups.tsv"), encoding="utf-8").read().splitlines():
        if not line.strip():
            continue
        parts = line.split("\t")
        assert len(parts) == 8, line
        rows.append(dict(zip(("file", "function", "group", "status", "port", "refusal", "twin", "note"), parts)))
        rows[-1]["group"] = int(rows[-1]["group"])
    return rows


def read_ids(path):
    """Return {(file, function): [case id, ...]} for the native test formats; the id has no fork and no format."""
    result = collections.OrderedDict()
    for line in open(path, encoding="utf-8"):
        match = re.match(r"tests/\w+/eip8141_frame_transactions/(.*?)::(\w+)\[(.*)\]$", line.strip())
        if not match:
            continue
        pieces = match.group(3).split("-")
        if not NATIVE.intersection(pieces):
            continue
        rest = "-".join(t for t in pieces if not t.startswith("fork_") and t not in NATIVE)
        cases = result.setdefault((match.group(1), match.group(2)), [])
        if rest not in cases:
            cases.append(rest)
    return result


def key(case):
    """A case id as a set of its parameters: the order of the parameters is not the same in the two forks' ids."""
    return tuple(sorted(case.split("-"))) if case else ()


def port_case(file, function, case):
    """Return (port function, port id, kind) of a base case, kind being carried, re-pointed or renamed."""
    kind = "carried"
    for pattern, old, new, what in REWRITES:
        if re.fullmatch(pattern, function) and old in case:
            case = case.replace(old, new)
            kind = what if kind == "carried" or what == "re-pointed" else kind
    if function in EXTRA_TOKENS:
        case = (case + "-" if case else "") + EXTRA_TOKENS[function]
        kind = "renamed" if kind == "carried" else kind
    return case.strip("-"), kind


def check(condition, message):
    if not condition:
        raise SystemExit(message)


def load(tree, ids_dir):
    base = functions(os.path.join(tree, TESTS.format("bogota")))
    port = functions(os.path.join(tree, TESTS.format("ostia")))
    rows = read_table()
    names = collections.Counter((r["file"], r["function"]) for r in rows)
    for row_key, count in names.items():
        check(count == 1, f"groups.tsv: {row_key} twice")
    base_ids = read_ids(os.path.join(ids_dir, "ids-base.txt"))
    port_ids = read_ids(os.path.join(ids_dir, "ids-port.txt"))
    # The table against the sources.
    in_table = {(r["file"], r["function"]): r for r in rows}
    for k in base:
        check(k in in_table, f"groups.tsv has no row for EELS's {k}")
        check(in_table[k]["status"] in ("carried", "renamed", "dropped"), f"{k}: status {in_table[k]['status']}")
    for k, row in in_table.items():
        if row["status"] == "new":
            check(k in port and k not in base, f"{k} is `new` and must be only in the port")
        elif row["status"] == "dropped":
            check(k in base and k not in port, f"{k} is `dropped` and must be only in EELS's sources")
        elif row["status"] == "carried":
            check(k in base and k in port, f"{k} is `carried` and must be in both")
        elif row["status"] == "renamed":
            check(k in base and k not in port and (k[0], row["port"]) in port, f"{k} is `renamed` to {row['port']}")
            check(FUNCTION_RENAMES.get(k[1]) == row["port"], f"{k}: FUNCTION_RENAMES says another name")
        else:
            raise SystemExit(f"{k}: status {row['status']}")
    port_rows = {(r["file"], r["port"]) for r in rows if r["status"] != "dropped"}
    for k in port:
        check(k in port_rows, f"the port's {k} has no row in groups.tsv")
    # Groups 2 to 4: refusal cases and valid twin, which the collected ids hold.
    for row in rows:
        if row["group"] in (2, 3, 4) and row["status"] != "dropped":
            check(row["refusal"] and row["twin"], f"{row['function']} (group {row['group']}) names no refusal and twin")
            if row["refusal"] == "-":
                continue
            ids = port_ids.get((row["file"], row["port"]), [])
            check(any(re.search(row["refusal"], i) for i in ids), f"{row['function']}: no case matches the refusal {row['refusal']}")
            check(any(re.search(row["twin"], i) for i in ids), f"{row['function']}: no case matches the twin {row['twin']}")
    return base, port, rows, in_table, base_ids, port_ids


def cases_of(rows, in_table, base_ids, port_ids):
    """Sort every base case and every port case: carried, re-pointed, renamed, dropped (with its group and reason), new."""
    result = collections.OrderedDict()
    used_rules = set()
    matched_port = set()
    for (file, function), cases in base_ids.items():
        row = in_table.get((file, function))
        if row is None:
            continue
        port_function = row["port"] if row["status"] != "dropped" else None
        entry = result.setdefault((file, function), {"carried": [], "re-pointed": [], "renamed": [], "dropped": [], "whole": 0, "new": []})
        if port_function is None:
            entry["whole"] = len(cases)
            continue
        port_keys = {key(i): i for i in port_ids.get((file, port_function), [])}
        for case in cases:
            targets = []
            if row["status"] == "renamed":
                kind = "renamed"
                for verifier in (V65, V87):
                    targets.append((port_case(file, function, case)[0] + "-protocol_verifier_" + verifier).strip("-"))
            else:
                mapped, kind = port_case(file, function, case)
                targets.append(mapped)
            found = [port_keys[key(t)] for t in targets if key(t) in port_keys]
            if found:
                for t in found:
                    matched_port.add((file, port_function, t))
                entry[kind if row["status"] != "renamed" else "renamed"].append(case)
                continue
            reason = None
            for index, (pattern, case_pattern, group, text) in enumerate(DROPPED_CASES):
                if re.fullmatch(pattern, function) and re.search(case_pattern, case):
                    used_rules.add(index)
                    reason = (group, text)
                    break
            check(reason is not None, f"no rule gives a reason for the dropped case {function}[{case}]")
            entry["dropped"].append((case, reason))
    for index, rule in enumerate(DROPPED_CASES):
        check(index in used_rules, f"the dropped-case rule {rule[:2]} matches no case")
    for (file, function), cases in port_ids.items():
        entry = result.setdefault((file, function), {"carried": [], "re-pointed": [], "renamed": [], "dropped": [], "whole": 0, "new": []})
        for case in cases:
            if (file, function, case) not in matched_port:
                entry["new"].append(case)
    return result


def print_groups(tree, ids_dir):
    base, port, rows, in_table, base_ids, port_ids = load(tree, ids_dir)
    counts = collections.OrderedDict((g, collections.Counter()) for g in range(1, 7))
    for row in rows:
        counts[row["group"]][row["status"]] += 1
    print("# Groups of EELS's EIP-8141 tests under the Ostia fork")
    print()
    print("Written by `groups.py` from the table `groups.tsv`, which was settled by reading each test, held to EELS's sources as pinned, to the")
    print("port and to the ids both collect (it fails when they disagree). `CASES.md` is the same for each case. The groups:")
    print()
    for g, name in GROUP_NAMES.items():
        print(f"{g}. {name}.")
    print()
    print("A function is *carried* (often with cases changed), *renamed* (the same rule under another name), *dropped* (with its reason) or")
    print("*new*. Of EELS's 218 functions the port carries or renames the ones that remain, and its own tests are new.")
    print()
    print("| Group | carried | renamed | dropped | new |")
    print("|---|---|---|---|---|")
    total = collections.Counter()
    for g, c in counts.items():
        print(f"| {g} | {c['carried']} | {c['renamed']} | {c['dropped']} | {c['new']} |")
        total.update(c)
    print(f"| all | {total['carried']} | {total['renamed']} | {total['dropped']} | {total['new']} |")
    print()
    print(f"EELS's sources hold {len(base)} test functions; the port holds {len(port)}.")
    print()
    for g, name in GROUP_NAMES.items():
        print(f"## Group {g}: {name}")
        print()
        if g in (2, 3, 4):
            print("| File | Function | What became of it | Refusal cases | Valid twin |")
            print("|---|---|---|---|---|")
        else:
            print("| File | Function | What became of it |")
            print("|---|---|---|")
        for row in sorted((r for r in rows if r["group"] == g), key=lambda r: (r["file"], r["function"])):
            note = row["status"]
            if row["status"] == "renamed":
                note = f"renamed to `{row['port']}`: {row['note']}"
            elif row["note"]:
                note = f"{row['status']}: {row['note']}"
            extra = f" | `{row['refusal']}` | `{row['twin']}`" if g in (2, 3, 4) else ""
            print(f"| `{row['file']}` | `{row['function']}` | {note}{extra} |")
        print()
    print("## The protocol-verifier tests against `0x81a1` as an ordinary account (AR14)")
    print()
    print("Each of EELS's tests that ran against the EIP's verifiers (`with_all_protocol_verifiers`) was to run also against `0x81a1`, now an")
    print("account with no code. A carried one has the parameter `ordinary_account_0x...81a1` (or, for `test_verifier_call_consumes_all_gas`, the")
    print("case `codeless_account`, which calls `0x81a1`); one not carried has its reason.")
    print()
    print("| Function | Against `0x81a1` |")
    print("|---|---|")
    functions_with_marker = {}
    for function, (carried, detail) in ORDINARY.items():
        keys = [k for k in in_table if k[1] == function]
        check(len(keys) == 1, f"ORDINARY names {function}, which is not one function of the table")
        file = keys[0][0]
        check(in_table[keys[0]]["group"] in (5, 6), f"{function}: group")
        ids = port_ids.get((file, function), [])
        if carried:
            check(any(re.search(detail, i) for i in ids), f"{function} has no case matching {detail}")
            if detail == "codeless_account":
                check(any("codeless_account" in i for i in ids), function)
            print(f"| `{function}` | carried (`{detail}`) |")
        else:
            check(not any("ordinary_account_" in i for i in ids), f"{function} is listed as not carried but has the ordinary case")
            print(f"| `{function}` | not carried: {detail} |")
        functions_with_marker[function] = carried
    carried_count = sum(1 for c in functions_with_marker.values() if c)
    print()
    print(f"{len(functions_with_marker)} tests: {carried_count} carried, {len(functions_with_marker) - carried_count} not carried.")
    # Every port function with the ordinary case must be in the table.
    for (file, function), ids in port_ids.items():
        if any("ordinary_account_" in i for i in ids):
            check(function in ORDINARY and ORDINARY[function][0], f"{function} has the ordinary case but is not in ORDINARY")


def print_cases(tree, ids_dir):
    base, port, rows, in_table, base_ids, port_ids = load(tree, ids_dir)
    result = cases_of(rows, in_table, base_ids, port_ids)
    totals = collections.Counter()
    for entry in result.values():
        for name in ("carried", "re-pointed", "renamed", "dropped", "new"):
            totals[name] += len(entry[name])
        totals["whole"] += entry["whole"]
    base_total = sum(len(v) for v in base_ids.values())
    port_total = sum(len(v) for v in port_ids.values())
    print("# Cases of EELS's EIP-8141 tests under the Ostia fork")
    print()
    print("Written by `groups.py cases` from the test ids both forks collect (`ids-base.txt`: EELS's sources under the Bogota fork;")
    print("`ids-port.txt`: the port under the Ostia fork), in the native test format of each (`state_test`, `blockchain_test`,")
    print("`transaction_test`); the same cases in other formats are the same cases. A case id is its parameters with the fork and the")
    print("format left out. The groups are those of `GROUPS.md`.")
    print()
    print("- *carried*: the port has the case under the same id.")
    print("- *re-pointed*: the port has the case with a verifier of its profile in the place of one of the EIP's (`0x81a1` is now `0x7713`,")
    print("  `0x81a2` is `0x7714`, `secp256k1` is `mldsa65`, `p256` is `mldsa87`), listed as a rule with its count.")
    print("- *renamed*: the port has the case under another name only (the proof commit flag is gone, the EIP's vectors are named by what the")
    print("  proof signs), listed as a rule with its count.")
    print("- *dropped*: the port does not have the case; each is listed with its group and reason. The cases of a function dropped whole are")
    print("  counted, not listed (the reason is in `GROUPS.md`).")
    print("- *new*: the port has a case no case of EELS's maps to, each listed.")
    print()
    print("| EELS's cases (Bogota) | |")
    print("|---|---|")
    print(f"| in the native formats | {base_total} |")
    print(f"| carried | {totals['carried']} |")
    print(f"| re-pointed | {totals['re-pointed']} |")
    print(f"| renamed | {totals['renamed']} |")
    print(f"| dropped, in a function the port carries | {totals['dropped']} |")
    print(f"| dropped, in a function dropped whole | {totals['whole']} |")
    print()
    print(f"The port has {port_total} cases in the native formats: {port_total - totals['new']} are cases of EELS's (carried, re-pointed or")
    print(f"renamed; a function that became two, one for each ML-DSA level, gives two) and {totals['new']} are new.")
    print()
    print("The automatic frame variants of the framework (EELS's `*_frame_tx` formats of every legacy state test) are off for the Ostia fork")
    print("and are not cases of these sources.")
    print()
    print("## Re-pointed and renamed cases, by function")
    print()
    print("| File | Function | carried | re-pointed | renamed |")
    print("|---|---|---|---|---|")
    for (file, function), entry in sorted(result.items()):
        if entry["re-pointed"] or entry["renamed"]:
            print(f"| `{file}` | `{function}` | {len(entry['carried'])} | {len(entry['re-pointed'])} | {len(entry['renamed'])} |")
    print()
    print("## Dropped cases of carried functions")
    print()
    print("| Group | File | Function | Case | Reason |")
    print("|---|---|---|---|---|")
    for (file, function), entry in sorted(result.items(), key=lambda item: item[0]):
        for case, (group, reason) in sorted(entry["dropped"]):
            print(f"| {group} | `{file}` | `{function}` | `{case}` | {reason} |")
    print()
    print("## Cases of functions dropped whole")
    print()
    print("| File | Function | Cases |")
    print("|---|---|---|")
    for (file, function), entry in sorted(result.items(), key=lambda item: item[0]):
        if entry["whole"]:
            print(f"| `{file}` | `{function}` | {entry['whole']} |")
    print()
    print("## New cases")
    print()
    print("| File | Function | Case |")
    print("|---|---|---|")
    for (file, function), entry in sorted(result.items(), key=lambda item: item[0]):
        for case in sorted(entry["new"]):
            print(f"| `{file}` | `{function}` | `{case or '(no parameters)'}` |")


def main(argv):
    if len(argv) != 4 or argv[1] not in ("groups", "cases"):
        raise SystemExit(__doc__)
    (print_groups if argv[1] == "groups" else print_cases)(argv[2], argv[3])


if __name__ == "__main__":
    main(sys.argv)
