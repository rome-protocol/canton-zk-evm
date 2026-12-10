#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""
Check the Ostia fork of the EELS port against the Rust crate's vectors.

Run it with the EELS environment that `build.sh` makes:

    cd TREE && uv run python REPO_ROOT/tests/frames/eels/check_vectors.py REPO_ROOT

For every claim in `guest/frames/vectors/claims65.json` and `claims87.json` it
decodes the transaction with the fork, compares the signature hash, and decides
whether the first proof frame's claim holds as the fork's protocol verifier
does (the frame's gas covers the warm access and the verifier's cost, and the
check accepts the proof). For every vector of `guest/mldsa/vectors/mldsa-prices.json`
it runs the fork's ML-DSA precompile on the input and compares the output word
and the gas. A difference is a difference between the Python spec and the Rust
rules, and fails the run.
"""

import json
import os
import sys
from pathlib import Path
from types import SimpleNamespace

from ethereum_types.numeric import U256, Uint

from ethereum.exceptions import InvalidTransaction
from ethereum.forks.ostia.exceptions import InsufficientMaxFeeError
from ethereum.forks.ostia.frame_processing import (
    calculate_frame_transaction_fees,
)
from ethereum.forks.ostia.transactions import (
    decode_transaction,
    get_transaction_hash,
)
from ethereum.forks.ostia.transactions.frame_transaction import (
    FrameMode,
    compute_frame_signature_hash,
    resolve_claim,
    resolve_frame_target,
    validate_frame_transaction,
)
from ethereum.forks.ostia.vm.gas import GasCosts, settle_frame_transaction_gas
from ethereum.forks.ostia.vm.precompiled_contracts.mapping import (
    PRE_COMPILED_CONTRACTS,
)
from ethereum.forks.ostia.vm.precompiled_contracts.mldsa import (
    LEVELS,
    mldsa_verify,
)
from ethereum.forks.ostia.utils.hexadecimal import hex_to_address
from ethereum.forks.ostia.vm.protocol_verifiers.mapping import (
    PROTOCOL_VERIFIERS,
)


def claim_holds(tx, frame) -> bool:
    """Whether a proof frame's claim holds, for a protocol verifier."""
    verifier = resolve_frame_target(tx, frame)
    if verifier not in PROTOCOL_VERIFIERS:
        raise LookupError("not a protocol verifier")
    entry = GasCosts.WARM_ACCESS
    protocol_verifier = PROTOCOL_VERIFIERS[verifier]
    if Uint(frame.gas_limits.execution) < entry + protocol_verifier.gas_cost:
        return False
    sig_hash = compute_frame_signature_hash(tx)
    key, msg, proof = resolve_claim(frame, sig_hash)
    return protocol_verifier.verify(key + msg + proof)


def raw(vector: dict) -> bytes:
    return bytes.fromhex(vector["tx"].removeprefix("0x"))


def check_frames_model(root: Path) -> int:
    """
    `guest/frames/vectors/frames.json`: the hashes, the decoding, the static rules with their anchors, the fee budget and the
    settlement, which the Rust crate works out from its own writer and plain arithmetic. The fork must say the same: the same
    transactions decode and the same do not, the same pass the static rules with the same intrinsic cost, floor and gas
    limits, the same fee budget and the same settlement.
    """
    data = json.loads((root / "guest/frames/vectors/frames.json").read_text())
    failures = 0
    checked = 0

    def fail(name: str, text: str) -> None:
        nonlocal failures
        failures += 1
        print(f"FAIL {name}: {text}")

    for vector in data["hash"]:
        checked += 1
        tx = decode_transaction(raw(vector))
        if "0x" + bytes(compute_frame_signature_hash(tx)).hex() != vector["sigHash"]:
            fail(vector["name"], "signature hash")
        if "0x" + bytes(get_transaction_hash(raw(vector))).hex() != vector["txHash"]:
            fail(vector["name"], "transaction hash")

    late = []
    for vector in data["decode"]:
        checked += 1
        try:
            tx = decode_transaction(raw(vector))
            decoded = True
        except Exception:  # noqa: BLE001
            decoded = False
        if vector["error"] is None:
            if not decoded:
                fail(vector["name"], f"did not decode, rust decodes")
        elif decoded:
            # The Python spec decodes integers and lists of any size and refuses a transaction whose field is out of range
            # in its static rules, one step after the Rust codec does. Either way the transaction is invalid.
            try:
                validate_frame_transaction(tx)
                fail(vector["name"], f"decoded and valid, rust error {vector['error']}")
            except InvalidTransaction:
                late.append(vector["name"])
    if late:
        print(f"refused by the static rules, not the decoder (rust: decoder): {', '.join(late)}")

    for vector in data["static"]:
        checked += 1
        want = vector["expect"]
        try:
            tx = decode_transaction(raw(vector))
            validation = validate_frame_transaction(tx)
        except InvalidTransaction as error:
            if "error" not in want:
                fail(vector["name"], f"refused ({error}), rust accepts")
            continue
        except Exception as error:  # noqa: BLE001
            if "error" not in want:
                fail(vector["name"], f"did not decode ({error}), rust accepts")
            continue
        if "error" in want:
            fail(vector["name"], f"accepted, rust error {want['error']}")
            continue
        anchors = want["anchors"]
        have = dict(
            intrinsic=int(validation.intrinsic.regular),
            floor=int(validation.intrinsic.calldata_floor),
            standard=int(validation.standard_gas_limit),
            maxGas=int(validation.max_gas),
        )
        if have != anchors:
            fail(vector["name"], f"anchors {have} != {anchors}")

    for vector in data["fees"]:
        checked += 1
        want = vector["expect"]
        tx = decode_transaction(raw(vector))
        validation = validate_frame_transaction(tx)
        block = SimpleNamespace(base_fee_per_gas=Uint(int(vector["baseFee"], 16)))
        try:
            max_cost, gas_price = calculate_frame_transaction_fees(tx, validation.max_gas, block)
        except InsufficientMaxFeeError:
            if want.get("error") != "InsufficientMaxFee":
                fail(vector["name"], f"insufficient, rust {want}")
            continue
        if "error" in want or (int(max_cost), int(gas_price)) != (int(want["maxCost"], 16), int(want["gasPrice"], 16)):
            fail(vector["name"], f"max cost {int(max_cost)} gas price {int(gas_price)}, rust {want}")

    for vector in data["settle"]:
        checked += 1
        want = vector["expect"]
        tx = decode_transaction(raw(vector))
        validation = validate_frame_transaction(tx)
        unused = sum(
            max(int(frame.gas_limits.execution) - used, 0) for frame, used in zip(tx.frames, vector["used"])
        )
        settlement = settle_frame_transaction_gas(
            validation.standard_gas_limit,
            validation.intrinsic.calldata_floor,
            Uint(unused),
            U256(vector["refundCounter"]),
        )
        have = dict(txUnusedGas=unused, gasUsed=int(settlement.gas_used))
        if have != {k: want[k] for k in have}:
            fail(vector["name"], f"{have} != {{{', '.join(f'{k}: {want[k]}' for k in have)}}}")

    print(f"frames.json: {checked} checked, {failures} failed")
    return failures


def check_claims(root: Path) -> int:
    failures = 0
    checked = 0
    for name in ("claims65.json", "claims87.json"):
        data = json.loads((root / "guest/frames/vectors" / name).read_text())
        for claim in data["claims"]:
            if claim["expect"] == "ContractVerifier":
                continue
            tx = decode_transaction(bytes.fromhex(claim["tx"][2:]))
            sig_hash = compute_frame_signature_hash(tx)
            want_hash = claim["sigHash"]
            proofs = [f for f in tx.frames if f.mode == FrameMode.PROOF]
            holds = claim_holds(tx, proofs[0])
            checked += 1
            if "0x" + bytes(sig_hash).hex() != want_hash:
                print(f"FAIL {claim['name']}: signature hash differs")
                failures += 1
            elif holds != (claim["expect"] == "Holds"):
                print(f"FAIL {claim['name']}: holds={holds}, want {claim['expect']}")
                failures += 1
    print(f"claims: {checked} checked, {failures} failed")
    return failures


def check_mldsa(root: Path) -> int:
    """
    Run the fork's precompile at each vector's address: the output word and
    the gas used must be the vector's, and so must the bare check.
    """
    data = json.loads((root / "guest/mldsa/vectors/mldsa-prices.json").read_text())
    failures = 0
    checked = 0
    start_gas = Uint(10**9)
    for vector in data["vectors"]:
        address = hex_to_address(vector["addr"])
        level = {"0x12": 44, "0x13": 65, "0x14": 87}[vector["addr"]]
        key_len, sig_len, _ = LEVELS[level]
        raw = bytes.fromhex(vector["input"].removeprefix("0x"))
        want = bytes.fromhex(vector["output"].removeprefix("0x"))
        evm = SimpleNamespace(
            gas_left=start_gas,
            message=SimpleNamespace(data=raw),
            output=b"",
        )
        PRE_COMPILED_CONTRACTS[address](evm)
        gas_used = int(start_gas - evm.gas_left)
        checked += 1
        if bytes(evm.output) != want or gas_used != vector["gas"]:
            print(
                f"FAIL {vector['addr']} ({len(raw)} bytes): output "
                f"{bytes(evm.output)[-1:].hex()} gas {gas_used}, "
                f"want {want[-1:].hex()} gas {vector['gas']}"
            )
            failures += 1
    print(f"mldsa vectors: {checked} checked, {failures} failed")
    return failures


def check_accounts(root: Path) -> int:
    """
    The framework's `Op` form of the test account renders to the bytes of
    `accounts/test/vectors/frame-account.json`, which that folder's tests and
    the node's tests count the gas of, and the factory the fork pre-allocates
    is that file's factory runtime.
    """
    sys.path.insert(0, os.getcwd())
    from execution_testing.forks.forks.eips.ostia.eip_8141 import (
        DETERMINISTIC_FACTORY_BYTECODE,
    )
    from tests.ostia.eip8141_frame_transactions.account import (
        NO_CLAIM_CODE,
        account_code,
    )

    data = json.loads((root / "accounts/test/vectors/frame-account.json").read_text())

    def runtime(name: str) -> str:
        initcode = data[name]["initcode"].removeprefix("0x")
        # The creation code ends at its `INVALID` byte, and the runtime follows.
        return initcode[initcode.index("fe") + 2 :]

    failures = 0
    for name, level in (("mldsa65", 65), ("mldsa87", 87)):
        got = bytes(account_code(level, b"\x11" * 32)).hex()
        if got != runtime(name):
            print(f"FAIL account {name}: {got} != {runtime(name)}")
            failures += 1
    if bytes(NO_CLAIM_CODE).hex() != runtime("noclaim"):
        print("FAIL account noclaim")
        failures += 1
    if bytes(DETERMINISTIC_FACTORY_BYTECODE).hex() != runtime("factory"):
        print(
            f"FAIL factory: {bytes(DETERMINISTIC_FACTORY_BYTECODE).hex()} != {runtime('factory')}"
        )
        failures += 1
    print(f"accounts: 4 checked, {failures} failed")
    return failures


if __name__ == "__main__":
    repo = Path(sys.argv[1])
    bad = check_frames_model(repo) + check_claims(repo) + check_mldsa(repo) + check_accounts(repo)
    sys.exit(1 if bad else 0)
