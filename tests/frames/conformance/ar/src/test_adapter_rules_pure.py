"""
The adapter rules AR3, AR6, AR13 and AR14 of rule set 1, one vector each, as state tests: the pure context of a contract verifier, the approval
context, the six opcodes, and the EIP's three verifier addresses as ordinary accounts. See `test_adapter_rules.py`.
"""

from typing import List

import pytest
from execution_testing import (
    Account,
    Address,
    Alloc,
    Bytecode,
    Bytes,
    Fork,
    Frame,
    Op,
    StateTestFiller,
    Storage,
    Transaction,
)

from ...prague.eip7702_set_code_tx.spec import Spec as Spec7702
from .account import ml_sender
from .spec import Spec, ref_spec_8141
from .test_adapter_rules import (
    GAS,
    INVALID_EXECUTION,
    INVALID_FORMAT,
    access_gas,
    access_probe,
    frames_tx,
    proof_to,
    sender_of,
)

REFERENCE_SPEC_GIT_PATH = ref_spec_8141.git_path
REFERENCE_SPEC_VERSION = ref_spec_8141.version

pytestmark = [
    pytest.mark.valid_from("Ostia"),
    pytest.mark.pre_alloc_mutable,
]

EIP_VERIFIERS = [
    pytest.param(Spec.SECP256K1_VERIFIER, id="0x81a1"),
    pytest.param(Spec.P256_VERIFIER, id="0x81a2"),
    pytest.param(Spec.LEANSPHINCS_VERIFIER, id="0x81a3"),
]

APPROVE_ALL = Op.APPROVE(0, 0, 3)


def refused(valid: bool) -> List[pytest.MarkDecorator]:
    """The mark of a vector that expects its transaction to be invalid."""
    return [] if valid else [pytest.mark.exception_test]


def verifier_tx(pre: Alloc, verifier_code: Bytecode, *, valid: bool) -> tuple[Transaction, Address, Address]:
    """A transaction with a proof frame to a contract verifier running `verifier_code`."""
    verifier = pre.deploy_contract(code=verifier_code)
    sender = sender_of(pre)
    tx = Transaction(
        sender=sender,
        frames=[proof_to(verifier, 200_000), Frame.verify()],
        error=None if valid else INVALID_EXECUTION,
    )
    return tx, sender, verifier


# ---- AR3: the pure context of a contract verifier ----

BANNED = {
    "ADDRESS": Op.POP(Op.ADDRESS),
    "BALANCE": Op.POP(Op.BALANCE(0)),
    "ORIGIN": Op.POP(Op.ORIGIN),
    "CALLER": Op.POP(Op.CALLER),
    "GASPRICE": Op.POP(Op.GASPRICE),
    "EXTCODESIZE": Op.POP(Op.EXTCODESIZE(0)),
    "EXTCODECOPY": Op.EXTCODECOPY(0, 0, 0, 0),
    "EXTCODEHASH": Op.POP(Op.EXTCODEHASH(0)),
    "BLOCKHASH": Op.POP(Op.BLOCKHASH(0)),
    "COINBASE": Op.POP(Op.COINBASE),
    "TIMESTAMP": Op.POP(Op.TIMESTAMP),
    "NUMBER": Op.POP(Op.NUMBER),
    "PREVRANDAO": Op.POP(Op.PREVRANDAO),
    "GASLIMIT": Op.POP(Op.GASLIMIT),
    "CHAINID": Op.POP(Op.CHAINID),
    "SELFBALANCE": Op.POP(Op.SELFBALANCE),
    "BASEFEE": Op.POP(Op.BASEFEE),
    "BLOBHASH": Op.POP(Op.BLOBHASH(0)),
    "BLOBBASEFEE": Op.POP(Op.BLOBBASEFEE),
    "SLOAD": Op.POP(Op.SLOAD(0)),
    "TLOAD": Op.POP(Op.TLOAD(0)),
    "APPROVE": Op.APPROVE(0, 0, 3),
    "TXPARAM": Op.POP(Op.TXPARAM(0)),
    "FRAMEDATALOAD": Op.POP(Op.FRAMEDATALOAD(0, 0)),
    "FRAMEDATACOPY": Op.FRAMEDATACOPY(0, 0, 0, 0),
    "FRAMEPARAM": Op.POP(Op.FRAMEPARAM(0, 0)),
    "HASCLAIM": Op.POP(Op.HASCLAIM(0, 0, 0)),
}


@pytest.mark.parametrize("opcode", [pytest.param(name, marks=pytest.mark.exception_test) for name in BANNED])
def test_ar3_banned_opcodes(state_test: StateTestFiller, pre: Alloc, opcode: str) -> None:
    """A contract verifier that runs an instruction that reads its context halts: the claim fails."""
    tx, sender, _ = verifier_tx(pre, BANNED[opcode] + Op.STOP, valid=False)
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=0)})


def test_ar3_twin_allowed(state_test: StateTestFiller, pre: Alloc) -> None:
    """The valid twin of the banned opcodes: a verifier that only computes."""
    tx, sender, _ = verifier_tx(pre, Op.POP(Op.ADD(1, 2)) + Op.POP(Op.CALLDATASIZE) + Op.STOP, valid=True)
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=1)})


@pytest.mark.parametrize(
    "call",
    [
        pytest.param(Op.POP(Op.CALL(gas=50_000, address=0x04)), id="call", marks=pytest.mark.exception_test),
        pytest.param(Op.POP(Op.CALLCODE(gas=50_000, address=0x04)), id="callcode", marks=pytest.mark.exception_test),
        pytest.param(Op.POP(Op.DELEGATECALL(gas=50_000, address=0x04)), id="delegatecall", marks=pytest.mark.exception_test),
    ],
)
def test_ar3_calls(state_test: StateTestFiller, pre: Alloc, call: Bytecode) -> None:
    """`CALL`, `CALLCODE` and `DELEGATECALL` halt a contract verifier, even to a precompile."""
    tx, sender, _ = verifier_tx(pre, call + Op.STOP, valid=False)
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=0)})


@pytest.mark.parametrize(
    "target,valid",
    [
        pytest.param(0x01, True, id="ecrecover"),
        pytest.param(0x04, True, id="identity"),
        pytest.param(0x13, True, id="mldsa65"),
        pytest.param(0x14, True, id="mldsa87"),
        pytest.param("contract", False, id="contract", marks=pytest.mark.exception_test),
    ],
)
def test_ar3_staticcall_precompiles(state_test: StateTestFiller, pre: Alloc, target: object, valid: bool) -> None:
    """`STATICCALL` is allowed to an active precompile and halts the verifier to anything else."""
    address = pre.deploy_contract(code=Op.STOP) if target == "contract" else Address(target)  # type: ignore[arg-type]
    tx, sender, _ = verifier_tx(pre, Op.POP(Op.STATICCALL(gas=50_000, address=address)) + Op.STOP, valid=valid)
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=1 if valid else 0)})


@pytest.mark.parametrize("kind", ["precompile", "delegated", "no_code"])
@pytest.mark.exception_test
def test_ar3_verifier_kinds(state_test: StateTestFiller, pre: Alloc, kind: str) -> None:
    """A verifier that is an active precompile, a delegated account, or has no code fails its claim."""
    if kind == "precompile":
        verifier = Address(0x04)
    elif kind == "delegated":
        verifier = pre.deploy_contract(code=Spec7702.delegation_designation(pre.deploy_contract(code=Op.STOP)))
    else:
        verifier = Address(0x1234567)
    sender = sender_of(pre)
    tx = Transaction(sender=sender, frames=[proof_to(verifier, 200_000), Frame.verify()], error=INVALID_EXECUTION)
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=0)})


# ---- AR6: the approval context is journaled ----


def approving_library(pre: Alloc, scope: int = 3) -> Address:
    """A contract whose code approves with `scope` and returns."""
    return pre.deploy_contract(code=Op.APPROVE(0, 0, scope))


def sender_with_code(pre: Alloc, code: Bytecode) -> Address:
    """A funded contract account at nonce 0 that runs `code`."""
    return pre.fund_eoa(code=code, nonce=0)


@pytest.mark.parametrize(
    "shape,valid",
    [
        pytest.param("delegatecall", True, id="delegatecall"),
        pytest.param("enclosing_revert", False, id="enclosing_revert", marks=pytest.mark.exception_test),
        pytest.param("frame_revert", False, id="frame_revert", marks=pytest.mark.exception_test),
        pytest.param("sstore", False, id="sstore_in_verify", marks=pytest.mark.exception_test),
    ],
)
def test_ar6_journaled_approval(state_test: StateTestFiller, pre: Alloc, shape: str, valid: bool) -> None:
    """
    `APPROVE` reached through a nested `DELEGATECALL` in the static VERIFY frame takes effect; a revert of an
    enclosing call or of the frame discards it; a state write in a VERIFY frame halts it.
    """
    lib = approving_library(pre)
    if shape == "delegatecall":
        code = Op.POP(Op.DELEGATECALL(gas=Op.GAS, address=lib)) + Op.STOP
    elif shape == "enclosing_revert":
        middle = pre.deploy_contract(code=Op.POP(Op.DELEGATECALL(gas=Op.GAS, address=lib)) + Op.REVERT(0, 0))
        code = Op.POP(Op.DELEGATECALL(gas=Op.GAS, address=middle)) + Op.STOP
    elif shape == "frame_revert":
        code = Op.POP(Op.DELEGATECALL(gas=Op.GAS, address=lib)) + Op.REVERT(0, 0)
    else:
        code = Op.SSTORE(0, 1) + APPROVE_ALL
    sender = sender_with_code(pre, code)
    tx = Transaction(
        sender=sender,
        frames=[Frame.verify(gas_limit=GAS)],
        error=None if valid else INVALID_EXECUTION,
    )
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=1 if valid else 0)})


# ---- AR13: the six opcodes ----

SIX = {
    "APPROVE": Op.APPROVE(0, 0, 0),
    "TXPARAM": Op.POP(Op.TXPARAM(0)),
    "FRAMEDATALOAD": Op.POP(Op.FRAMEDATALOAD(0, 0)),
    "FRAMEDATACOPY": Op.FRAMEDATACOPY(0, 0, 0, 0),
    "FRAMEPARAM": Op.POP(Op.FRAMEPARAM(0, 0)),
    "HASCLAIM": Op.POP(Op.HASCLAIM(0, 0, 0)),
}


def probe_call(pre: Alloc, callee_code: Bytecode) -> tuple[Address, Storage]:
    """A contract that calls a contract running `callee_code` and records the result."""
    callee = pre.deploy_contract(code=callee_code + Op.STOP)
    storage = Storage()
    caller = pre.deploy_contract(
        code=Op.SSTORE(storage.store_next(0, "result"), Op.CALL(gas=100_000, address=callee)),
        storage=storage.canary(),
    )
    return caller, storage


@pytest.mark.parametrize("opcode", list(SIX))
def test_ar13_outside_frame_tx(state_test: StateTestFiller, pre: Alloc, opcode: str) -> None:
    """Each of the six opcodes halts in a transaction of any other type."""
    caller, storage = probe_call(pre, SIX[opcode])
    state_test(
        pre=pre,
        tx=Transaction(sender=pre.fund_eoa(), to=caller, gas_limit=GAS),
        post={caller: Account(storage=storage)},
    )


@pytest.mark.parametrize(
    "param",
    [
        pytest.param(0x05, id="txparam_0x05"),
        pytest.param(0x06, id="txparam_0x06"),
        pytest.param(0x0C, id="txparam_0x0c"),
        pytest.param(0xFF, id="txparam_0xff"),
    ],
)
def test_ar13_txparam_undefined(state_test: StateTestFiller, pre: Alloc, param: int) -> None:
    """A `TXPARAM` value that is not defined halts."""
    caller, storage = probe_call(pre, Op.POP(Op.TXPARAM(param)))
    tx = frames_tx(pre, Frame.sender(target=caller, gas_limit=GAS))
    state_test(pre=pre, tx=tx, post={caller: Account(storage=storage)})


def test_ar13_txparam_each(state_test: StateTestFiller, pre: Alloc) -> None:
    """Each defined `TXPARAM`, and the zero of the two dimensions rule set 1 has not."""
    sender = sender_of(pre)
    storage = Storage()
    code = Bytecode()
    expected = {
        0x00: 6,
        0x01: 0,
        0x02: int.from_bytes(bytes(sender), "big"),
        0x03: 3,
        0x04: 10**9,
        0x07: 0,
        0x09: 3,
        0x0A: 2,
        0x0B: 0,
    }
    for param, value in expected.items():
        code += Op.SSTORE(storage.store_next(value, f"txparam {param:#x}"), Op.TXPARAM(param))
    contract = pre.deploy_contract(code=code + Op.STOP, storage=storage.canary())
    tx = Transaction(
        sender=sender,
        max_priority_fee_per_gas=3,
        max_fee=10**9,
        frames=[Frame.verify(), Frame.default(target=contract, gas_limit=GAS), Frame.sender(target=contract, gas_limit=GAS)],
    )
    # The frame at index 2 is the last to run: its values are the ones left in storage.
    storage = Storage()
    for param, value in expected.items():
        storage.store_next(value if param != 0x0A else 2, f"txparam {param:#x}")
    state_test(pre=pre, tx=tx, post={contract: Account(storage=storage)})


def test_ar13_frameparam_each(state_test: StateTestFiller, pre: Alloc) -> None:
    """Each `FRAMEPARAM` of the VERIFY frame, read from the frame after it."""
    sender = sender_of(pre)
    storage = Storage()
    code = Bytecode()
    expected = {
        0x00: int.from_bytes(bytes(sender), "big"),
        0x01: GAS,
        0x02: 1,
        0x03: 3,
        0x04: 0,
        0x05: 1,
        0x06: 3,
        0x07: 0,
        0x08: 0,
        0x09: 0,
        0x0B: 0,
    }
    for param, value in expected.items():
        code += Op.SSTORE(storage.store_next(value, f"frameparam {param:#x}"), Op.FRAMEPARAM(0, param))
    contract = pre.deploy_contract(code=code + Op.STOP, storage=storage.canary())
    tx = Transaction(
        sender=sender,
        frames=[Frame.verify(gas_limit=GAS), Frame.sender(target=contract, gas_limit=GAS)],
    )
    state_test(pre=pre, tx=tx, post={contract: Account(storage=storage)})


@pytest.mark.parametrize(
    "read",
    [
        pytest.param(Op.POP(Op.FRAMEPARAM(99, 0)), id="index_out_of_range"),
        pytest.param(Op.POP(Op.FRAMEPARAM(0, 0x0C)), id="undefined_param"),
        pytest.param(Op.POP(Op.FRAMEPARAM(1, 0x05)), id="status_of_the_current_frame"),
        pytest.param(Op.POP(Op.FRAMEPARAM(2, 0x05)), id="status_of_a_later_frame"),
        pytest.param(Op.POP(Op.FRAMEPARAM(1, 0x0A)), id="gas_used_of_the_current_frame"),
        pytest.param(Op.POP(Op.FRAMEDATALOAD(0, 99)), id="framedataload_index_out_of_range"),
        pytest.param(Op.FRAMEDATACOPY(0, 0, 0, 99), id="framedatacopy_index_out_of_range"),
    ],
)
def test_ar13_frameparam_halts(state_test: StateTestFiller, pre: Alloc, read: Bytecode) -> None:
    """An index out of range, an undefined value, and the status or gas of the current or a later frame halt."""
    callee = pre.deploy_contract(code=read + Op.STOP)
    storage = Storage()
    caller = pre.deploy_contract(
        code=Op.SSTORE(storage.store_next(0, "result"), Op.CALL(gas=100_000, address=callee)), storage=storage.canary()
    )
    # The reading frame is at index 1, and a later frame, at index 2, holds nothing.
    idle = pre.deploy_contract(code=Op.STOP)
    tx = frames_tx(pre, Frame.sender(target=caller, gas_limit=GAS), Frame.sender(target=idle, gas_limit=GAS))
    state_test(pre=pre, tx=tx, post={caller: Account(storage=storage)})


def test_ar13_framedatacopy(state_test: StateTestFiller, pre: Alloc) -> None:
    """`FRAMEDATALOAD` and `FRAMEDATACOPY` read another frame's data."""
    data = bytes(range(1, 65))
    storage = Storage()
    code = (
        Op.SSTORE(storage.store_next(int.from_bytes(data[:32], "big"), "load"), Op.FRAMEDATALOAD(0, 2))
        + Op.FRAMEDATACOPY(0, 32, 32, 2)
        + Op.SSTORE(storage.store_next(int.from_bytes(data[32:], "big"), "copy"), Op.MLOAD(0))
        + Op.STOP
    )
    contract = pre.deploy_contract(code=code, storage=storage.canary())
    tx = frames_tx(
        pre,
        Frame.sender(target=contract, gas_limit=GAS),
        Frame.sender(target=Address(0x04), gas_limit=GAS, data=data),
    )
    state_test(pre=pre, tx=tx, post={contract: Account(storage=storage)})


@pytest.mark.exception_test
def test_ar13_framedata_in_a_proof_frame(state_test: StateTestFiller, pre: Alloc) -> None:
    """A contract verifier that reads frame data, even a proof frame's own, halts: the claim fails."""
    sender = sender_of(pre)
    verifier = pre.deploy_contract(code=Op.POP(Op.FRAMEDATALOAD(0, 0)) + Op.STOP)
    tx = Transaction(sender=sender, frames=[proof_to(verifier, 200_000), Frame.verify()], error=INVALID_EXECUTION)
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=0)})


def test_ar13_read_of_a_proof_frame(state_test: StateTestFiller, pre: Alloc) -> None:
    """A later frame reading a proof frame's data halts."""
    verifier = pre.deploy_contract(code=Op.STOP)
    callee = pre.deploy_contract(code=Op.POP(Op.FRAMEDATALOAD(0, 0)) + Op.STOP)
    storage = Storage()
    caller = pre.deploy_contract(
        code=Op.SSTORE(storage.store_next(0, "result"), Op.CALL(gas=100_000, address=callee)), storage=storage.canary()
    )
    sender = sender_of(pre)
    tx = Transaction(
        sender=sender,
        frames=[proof_to(verifier, 200_000), Frame.verify(), Frame.sender(target=caller, gas_limit=GAS)],
    )
    state_test(pre=pre, tx=tx, post={caller: Account(storage=storage)})


def test_ar13_hasclaim_upper_bytes(state_test: StateTestFiller, pre: Alloc) -> None:
    """`HASCLAIM` takes whole words: a verifier word with any of its upper 12 bytes set matches nothing."""
    sender = ml_sender(pre)
    key = bytes(sender.proof_signer)  # type: ignore[attr-defined]
    exact = int.from_bytes(bytes(Spec.MLDSA65_VERIFIER), "big")
    storage = Storage()
    contract = pre.deploy_contract(
        code=(
            Op.SSTORE(storage.store_next(1, "exact"), Op.HASCLAIM(exact, Op.PUSH32[key], Op.TXPARAM(8)))
            + Op.SSTORE(storage.store_next(0, "upper"), Op.HASCLAIM(exact | (1 << 200), Op.PUSH32[key], Op.TXPARAM(8)))
            + Op.STOP
        ),
        storage=storage.canary(),
    )
    tx = Transaction(
        sender=sender,
        frames=[Frame.proof(sender), Frame.verify(), Frame.sender(target=contract, gas_limit=GAS)],
    )
    state_test(pre=pre, tx=tx, post={contract: Account(storage=storage)})


# AR13: APPROVE

APPROVE_CASES = [
    # scope in the code, flags of the frame, whether the transaction is valid
    pytest.param(3, 3, True, id="both"),
    pytest.param(0, 3, False, id="scope_0", marks=pytest.mark.exception_test),
    pytest.param(4, 3, False, id="scope_not_in_flags", marks=pytest.mark.exception_test),
    pytest.param(2, 3, False, id="execution_only_no_payer", marks=pytest.mark.exception_test),
    pytest.param(1, 3, False, id="payment_before_execution", marks=pytest.mark.exception_test),
]


@pytest.mark.parametrize("scope,flags,valid", APPROVE_CASES)
def test_ar13_approve_scopes(state_test: StateTestFiller, pre: Alloc, scope: int, flags: int, valid: bool) -> None:
    """`APPROVE` with a scope of 0, one the flags do not allow, one without a payer, or payment first."""
    sender = sender_with_code(pre, Op.APPROVE(0, 0, scope))
    tx = Transaction(
        sender=sender,
        frames=[Frame.verify(gas_limit=GAS, flags=flags)],
        error=None if valid else INVALID_EXECUTION,
    )
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=1 if valid else 0)})


@pytest.mark.parametrize(
    "flags,valid",
    [
        pytest.param(Spec.APPROVE_PAYMENT, True, id="sponsor_pays"),
        pytest.param(Spec.APPROVE_EXECUTION, False, id="execution", marks=pytest.mark.exception_test),
        pytest.param(3, False, id="execution_and_payment", marks=pytest.mark.exception_test),
    ],
)
def test_ar13_approve_by_a_non_sender(state_test: StateTestFiller, pre: Alloc, flags: int, valid: bool) -> None:
    """
    Execution is approved by the sender alone. A frame whose flags allow it must target the sender (a static rule of the transaction, so an `APPROVE`
    that is not the sender's never gets to run): the transaction whose VERIFY frame targets another account with that scope is invalid. The twin
    has the sender approve execution and the other account approve payment only.
    """
    sender = sender_with_code(pre, Op.APPROVE(0, 0, Spec.APPROVE_EXECUTION))
    other = sender_with_code(pre, Op.APPROVE(0, 0, flags))
    frames = [Frame.verify(gas_limit=GAS, target=other, flags=flags)]
    if valid:
        frames.insert(0, Frame.verify(gas_limit=GAS, flags=Spec.APPROVE_EXECUTION))
    tx = Transaction(sender=sender, frames=frames, error=None if valid else INVALID_FORMAT)
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=1 if valid else 0)})


@pytest.mark.parametrize("shape", ["second_payer", "second_execution"])
@pytest.mark.exception_test
def test_ar13_second_approval(state_test: StateTestFiller, pre: Alloc, shape: str) -> None:
    """A scope that is already approved is refused: a second payer, or execution approved a second time, reverts its frame and the transaction is invalid."""
    if shape == "second_payer":
        sender = sender_with_code(pre, APPROVE_ALL)
        second = sender_with_code(pre, Op.APPROVE(0, 0, Spec.APPROVE_PAYMENT))
        frames = [Frame.verify(gas_limit=GAS), Frame.verify(gas_limit=GAS, target=second, flags=Spec.APPROVE_PAYMENT)]
    else:
        sender = sender_with_code(pre, Op.APPROVE(0, 0, Spec.APPROVE_EXECUTION))
        frames = [Frame.verify(gas_limit=GAS, flags=Spec.APPROVE_EXECUTION), Frame.verify(gas_limit=GAS, flags=Spec.APPROVE_EXECUTION)]
    tx = Transaction(sender=sender, frames=frames, error=INVALID_EXECUTION)
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=0)})


@pytest.mark.parametrize(
    "shape,valid",
    [
        pytest.param("direct", True, id="direct"),
        pytest.param("through_a_call", False, id="through_a_call", marks=pytest.mark.exception_test),
    ],
)
def test_ar13_approve_not_target(state_test: StateTestFiller, pre: Alloc, shape: str, valid: bool) -> None:
    """`APPROVE` reached through a `CALL` runs where `ADDRESS` is not the frame's target: it reverts."""
    if shape == "direct":
        code = APPROVE_ALL
    else:
        code = Op.POP(Op.CALL(gas=Op.GAS, address=approving_library(pre))) + Op.STOP
    sender = sender_with_code(pre, code)
    tx = Transaction(sender=sender, frames=[Frame.verify(gas_limit=GAS)], error=None if valid else INVALID_EXECUTION)
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=1 if valid else 0)})


@pytest.mark.parametrize(
    "length,valid",
    [
        pytest.param(32, True, id="a_word"),
        pytest.param(1 << 22, False, id="beyond_the_gas", marks=pytest.mark.exception_test),
    ],
)
def test_ar13_approve_memory_gas(state_test: StateTestFiller, pre: Alloc, length: int, valid: bool) -> None:
    """`APPROVE` pays the memory of its return region, as `RETURN` does: one the frame cannot pay halts it."""
    sender = sender_with_code(pre, Op.APPROVE(0, length, 3))
    tx = Transaction(sender=sender, frames=[Frame.verify(gas_limit=100_000)], error=None if valid else INVALID_EXECUTION)
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=1 if valid else 0)})


# ---- AR14: the EIP's three verifier addresses are ordinary accounts ----


@pytest.mark.parametrize("verifier", EIP_VERIFIERS)
@pytest.mark.exception_test
def test_ar14_claim(state_test: StateTestFiller, pre: Alloc, verifier: Address) -> None:
    """A proof frame to one of the EIP's addresses dispatches to the default code, whose proof branch reverts: invalid."""
    sender = sender_of(pre)
    frame = Frame(
        mode=Spec.MODE_PROOF,
        target=verifier,
        gas_limit=100_000,
        state_gas_limit=0,
        data=(1).to_bytes(32, "big") + bytes(32) + bytes(65),
    )
    tx = Transaction(sender=sender, frames=[frame, Frame.verify()], error=INVALID_EXECUTION)
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=0)})


@pytest.mark.parametrize("verifier", EIP_VERIFIERS)
def test_ar14_hasclaim_zero(state_test: StateTestFiller, pre: Alloc, verifier: Address) -> None:
    """`HASCLAIM` with one of them as `verifier` is 0 in a valid transaction."""
    storage = Storage()
    contract = pre.deploy_contract(
        code=Op.SSTORE(storage.store_next(0, "claim"), Op.HASCLAIM(int.from_bytes(bytes(verifier), "big"), 1, 0)) + Op.STOP,
        storage=storage.canary(),
    )
    tx = frames_tx(pre, Frame.sender(target=contract, gas_limit=GAS))
    state_test(pre=pre, tx=tx, post={contract: Account(storage=storage)})


@pytest.mark.parametrize("verifier", EIP_VERIFIERS)
@pytest.mark.parametrize("call", [Op.CALL, Op.STATICCALL])
def test_ar14_call_empty(state_test: StateTestFiller, pre: Alloc, verifier: Address, call: Op) -> None:
    """A call to one of them from a SENDER frame succeeds with no data."""
    storage = Storage()
    contract = pre.deploy_contract(
        code=Op.SSTORE(storage.store_next(1, "result"), call(gas=50_000, address=verifier))
        + Op.SSTORE(storage.store_next(0, "size"), Op.RETURNDATASIZE)
        + Op.STOP,
        storage=storage.canary(),
    )
    tx = frames_tx(pre, Frame.sender(target=contract, gas_limit=GAS))
    state_test(pre=pre, tx=tx, post={contract: Account(storage=storage)})


@pytest.mark.parametrize("verifier", EIP_VERIFIERS)
def test_ar14_cold_access(state_test: StateTestFiller, pre: Alloc, fork: Fork, verifier: Address) -> None:
    """Their access is cold, and a proof frame's access sets do not hold them."""
    probe = access_probe(pre, fork, verifier, warm=False)
    tx = frames_tx(pre, Frame.sender(target=probe, gas_limit=GAS))
    state_test(pre=pre, tx=tx, post={probe: Account(storage={0: access_gas(fork, warm=False)})})


@pytest.mark.parametrize("valid", [True, pytest.param(False, marks=pytest.mark.exception_test)])
def test_ar14_eoa_verify_reverts(state_test: StateTestFiller, pre: Alloc, valid: bool) -> None:
    """An account without code runs the default code in its VERIFY frame, which reverts: the transaction is invalid."""
    sender = sender_of(pre) if valid else pre.fund_eoa()
    tx = Transaction(sender=sender, frames=[Frame.verify()], error=None if valid else INVALID_EXECUTION)
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=1 if valid else 0)})
