"""
The adapter rules AR1 to AR14 of rule set 1, one vector each, as state tests.

Each vector tests one rule on its own, in the smallest transaction that
shows it, so that an engine that gets the rule wrong fails here and not
only inside a larger fixture. A vector that expects a refusal is an
exception test: its rule is named in `RULES.tsv` (`expectRule` in the
filled fixture), and a valid twin of the same shape runs beside it so that
it is the rule under test that refuses.

The sender of every vector is the test account that approves with no claim
(`ml_sender(pre, no_claim=True)`), so the transactions carry no ML-DSA
proof unless the rule is about one.
"""

import pytest
from execution_testing import (
    Account,
    Address,
    Alloc,
    Bytecode,
    Bytes,
    CodeGasMeasure,
    Environment,
    Fork,
    Frame,
    Op,
    StateTestFiller,
    Storage,
    Transaction,
    TransactionException,
)

from ...prague.eip7702_set_code_tx.spec import Spec as Spec7702
from .account import ml_sender
from .spec import Spec, ref_spec_8141

REFERENCE_SPEC_GIT_PATH = ref_spec_8141.git_path
REFERENCE_SPEC_VERSION = ref_spec_8141.version

pytestmark = [
    pytest.mark.valid_from("Ostia"),
    pytest.mark.pre_alloc_mutable,
]

CALL_VALUE = 1
GAS = 1_000_000
"""Gas of a frame that runs a contract and reads nothing about its cost."""

APPROVE_BOTH = Op.APPROVE(0, 0, 3)
COLD = 2_600
WARM = 100
INVALID_EXECUTION = TransactionException.TYPE_6_INVALID_FRAME_EXECUTION
INVALID_FORMAT = TransactionException.TYPE_6_INVALID_FRAME_FORMAT


def sender_of(pre: Alloc, **kwargs) -> Address:  # type: ignore[no-untyped-def]
    """Return a funded sender that approves with no claim."""
    return ml_sender(pre, no_claim=True, **kwargs)


def frames_tx(pre: Alloc, *frames: Frame, **kwargs) -> Transaction:  # type: ignore[no-untyped-def]
    """Return the frame transaction of a no-claim sender: `VERIFY`, then `frames`."""
    sender = sender_of(pre)
    return Transaction(sender=sender, frames=[Frame.verify(), *frames], **kwargs)


def call_recorder(
    pre: Alloc,
    call_opcode: Op,
    target: Address,
    *,
    value: int = 0,
    gas: int = 100_000,
    balance: int = 0,
) -> tuple[Address, Storage]:
    """
    Deploy a contract that makes one call to `target` and records the
    result and the size of the return data.
    """
    storage = Storage()
    args = {"value": value} if call_opcode in (Op.CALL, Op.CALLCODE) else {}
    code = Op.SSTORE(
        storage.store_next(0, "call result"),
        call_opcode(gas=gas, address=target, **args),
    ) + Op.SSTORE(storage.store_next(0, "return data size"), Op.RETURNDATASIZE)
    contract = pre.deploy_contract(
        code=code, storage=storage.canary(), balance=balance
    )
    return contract, storage


def measure_balance(
    fork: Fork, subject: Address, *, warm: bool, slot: int = 0
) -> Bytecode:
    """Code measuring the gas of a `BALANCE` on `subject` into storage slot `slot`."""
    measured = Op.BALANCE(address=subject, address_warm=warm)
    return CodeGasMeasure(
        code=measured,
        overhead_cost=measured.gas_cost(fork)
        - Op.BALANCE(address_warm=warm).gas_cost(fork),
        extra_stack_items=1,
        sstore_key=slot,
    )


def access_probe(pre: Alloc, fork: Fork, subject: Address, *, warm: bool) -> Address:
    """Deploy a contract measuring the gas of a `BALANCE` on `subject` into slot 0."""
    return pre.deploy_contract(code=measure_balance(fork, subject, warm=warm))


def access_gas(fork: Fork, *, warm: bool) -> int:
    """Return the gas of an account access."""
    return Op.BALANCE(address_warm=warm).gas_cost(fork)


def require(condition: Bytecode, at: int = 0) -> Bytecode:
    """
    Code that reverts unless `condition` is non-zero, and goes on after it. It sits at byte `at` of the contract that holds it (its jump
    is to an absolute offset), so the contract's first check is `require(c)` and a later one `require(c, at=len(what comes before))`.
    """
    after = at + len(Op.JUMPI(1, condition)) + len(Op.REVERT(0, 0))
    return Op.JUMPI(after, condition) + Op.REVERT(0, 0) + Op.JUMPDEST


# ---- AR1: the protocol verifier addresses are claim-only ----


@pytest.mark.with_all_protocol_verifiers
@pytest.mark.with_all_call_opcodes
@pytest.mark.parametrize("entry", ["type_2", "sender_frame"])
def test_ar1_call_kinds(
    state_test: StateTestFiller,
    pre: Alloc,
    protocol_verifier: Address,
    call_opcode: Op,
    entry: str,
) -> None:
    """
    Each of the four calls to a protocol verifier halts in the callee: the
    instruction pushes 0, no return data, and the caller carries on. Any
    value is rolled back.
    """
    value = CALL_VALUE if call_opcode in (Op.CALL, Op.CALLCODE) else 0
    contract, storage = call_recorder(
        pre, call_opcode, protocol_verifier, value=value, balance=value
    )
    if entry == "type_2":
        tx = Transaction(sender=pre.fund_eoa(), to=contract, gas_limit=GAS)
    else:
        tx = frames_tx(pre, Frame.sender(target=contract, gas_limit=GAS))
    state_test(
        pre=pre,
        tx=tx,
        post={
            contract: Account(storage=storage, balance=value),
            protocol_verifier: Account.NONEXISTENT,
        },
    )


@pytest.mark.with_all_protocol_verifiers
def test_ar1_cold_access(
    state_test: StateTestFiller,
    pre: Alloc,
    fork: Fork,
    protocol_verifier: Address,
) -> None:
    """A protocol verifier is no precompile: its access is cold."""
    probe = access_probe(pre, fork, protocol_verifier, warm=False)
    state_test(
        pre=pre,
        tx=Transaction(sender=pre.fund_eoa(), to=probe, gas_limit=GAS),
        post={probe: Account(storage={0: access_gas(fork, warm=False)})},
    )


@pytest.mark.with_all_protocol_verifiers
def test_ar1_direct_tx(
    state_test: StateTestFiller,
    pre: Alloc,
    protocol_verifier: Address,
) -> None:
    """
    A transaction of another type sent to a protocol verifier fails in
    execution, not in validation: it is included and uses all its gas.
    """
    sender = pre.fund_eoa()
    state_test(
        pre=pre,
        tx=Transaction(sender=sender, to=protocol_verifier, gas_limit=100_000),
        post={sender: Account(nonce=1)},
    )


@pytest.mark.with_all_protocol_verifiers
@pytest.mark.parametrize("mode", [Spec.MODE_DEFAULT, Spec.MODE_SENDER])
def test_ar1_nonproof_frame(
    state_test: StateTestFiller,
    pre: Alloc,
    protocol_verifier: Address,
    mode: int,
) -> None:
    """A frame that targets a protocol verifier and is no proof frame halts."""
    sender = sender_of(pre)
    tx = Transaction(
        sender=sender,
        frames=[
            Frame.verify(),
            Frame(mode=mode, target=protocol_verifier, gas_limit=100_000),
        ],
    )
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=1)})


@pytest.mark.with_all_protocol_verifiers
@pytest.mark.parametrize("affordable", [True, False], ids=["affordable", "exceeding_balance"])
def test_ar1_nonproof_frame_with_value(
    state_test: StateTestFiller,
    pre: Alloc,
    protocol_verifier: Address,
    affordable: bool,
) -> None:
    """
    A SENDER frame that sends value to a protocol verifier: when the sender can pay it the frame halts and uses its whole limit; when it cannot,
    the balance check comes first and reverts the frame for the target's access alone (2,600). The receipt pins the frame's gas, so an
    engine that halts the frame before the balance check gives another receipt.
    """
    sender = sender_of(pre)
    value = 1 if affordable else 10**30
    tx = Transaction(
        sender=sender,
        frames=[Frame.verify(), Frame.sender(target=protocol_verifier, value=value, gas_limit=100_000)],
    )
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=1), protocol_verifier: Account.NONEXISTENT})


@pytest.mark.with_all_protocol_verifiers
@pytest.mark.with_all_call_opcodes
def test_ar1_7702_delegation(
    state_test: StateTestFiller,
    pre: Alloc,
    protocol_verifier: Address,
    call_opcode: Op,
) -> None:
    """
    An EIP-7702 delegation to a protocol verifier resolves to empty code: a
    call to the delegating account succeeds and returns nothing.
    """
    delegating = pre.deploy_contract(
        code=Spec7702.delegation_designation(protocol_verifier)
    )
    contract, _ = call_recorder(pre, call_opcode, delegating)
    state_test(
        pre=pre,
        tx=Transaction(sender=pre.fund_eoa(), to=contract, gas_limit=GAS),
        post={contract: Account(storage={0: 1, 1: 0})},
    )


@pytest.mark.with_all_protocol_verifiers
@pytest.mark.with_all_call_opcodes
def test_ar1_delegation_at_the_verifier(
    state_test: StateTestFiller,
    pre: Alloc,
    protocol_verifier: Address,
    call_opcode: Op,
) -> None:
    """
    A protocol verifier is an address, not an account: a delegation held at
    its address is not followed, so the call neither reads nor charges the
    access of the delegate (the gas the call forwards, which the receipt
    pins, is that of a call to an account without a delegation), and still
    fails.
    """
    delegate = pre.deploy_contract(code=Op.MSTORE(0, 1) + Op.RETURN(0, 32))
    pre.deploy_contract(
        address=protocol_verifier,
        code=Spec7702.delegation_designation(delegate),
    )
    storage = Storage()
    args = {"value": 0} if call_opcode in (Op.CALL, Op.CALLCODE) else {}
    code = Op.SSTORE(
        storage.store_next(0, "call result"),
        call_opcode(gas=Op.GAS, address=protocol_verifier, **args),
    ) + Op.SSTORE(storage.store_next(0, "return data size"), Op.RETURNDATASIZE)
    contract = pre.deploy_contract(code=code, storage=storage.canary())
    state_test(
        pre=pre,
        tx=Transaction(sender=pre.fund_eoa(), to=contract, gas_limit=GAS),
        post={contract: Account(storage=storage)},
    )


# ---- AR2: a proof frame has its own access sets ----


def accepting_verifier(pre: Alloc) -> Address:
    """A contract verifier that accepts any claim."""
    return pre.deploy_contract(code=Op.STOP)


def proof_to(verifier: Address, gas_limit: int) -> Frame:
    """A proof frame to a contract verifier: the claim of key 1 over the signature hash."""
    return Frame(
        mode=Spec.MODE_PROOF,
        target=verifier,
        gas_limit=gas_limit,
        state_gas_limit=0,
        data=(1).to_bytes(32, "big") + bytes(32),
    )


@pytest.mark.parametrize(
    "second_limit",
    [COLD, pytest.param(COLD - 1, marks=pytest.mark.exception_test)],
)
def test_ar2_verifier_always_cold(
    state_test: StateTestFiller,
    pre: Alloc,
    second_limit: int,
) -> None:
    """
    A contract verifier is charged cold in each proof frame that targets it:
    a second proof frame with the same verifier and a limit below the cold
    access fails its claim.
    """
    verifier = accepting_verifier(pre)
    sender = sender_of(pre)
    tx = Transaction(
        sender=sender,
        frames=[proof_to(verifier, COLD), proof_to(verifier, second_limit), Frame.verify()],
        error=None if second_limit == COLD else INVALID_EXECUTION,
    )
    state_test(
        pre=pre,
        tx=tx,
        post={sender: Account(nonce=1 if second_limit == COLD else 0)},
    )


def test_ar2_no_warming_later(
    state_test: StateTestFiller,
    pre: Alloc,
    fork: Fork,
) -> None:
    """
    A proof frame warms nothing for later frames: a contract that reads the
    verifier's account in a later frame pays the cold access.
    """
    verifier = accepting_verifier(pre)
    probe = access_probe(pre, fork, verifier, warm=False)
    tx = frames_tx(pre, Frame.sender(target=probe, gas_limit=GAS))
    tx.frames = [proof_to(verifier, COLD), *tx.frames]  # type: ignore[index]
    state_test(
        pre=pre,
        tx=tx,
        post={probe: Account(storage={0: access_gas(fork, warm=False)})},
    )


@pytest.mark.parametrize("warm_elsewhere", [False, True], ids=["cold", "coinbase"])
@pytest.mark.parametrize("gas_delta", [pytest.param(-1, marks=pytest.mark.exception_test), 0], ids=["one_short", "exact"])
def test_ar2_verifier_precompile_warm(
    state_test: StateTestFiller,
    pre: Alloc,
    fork: Fork,
    gas_delta: int,
    warm_elsewhere: bool,
) -> None:
    """
    A contract verifier is charged cold against the proof frame's own access sets, even when it is the coinbase, which every other frame finds
    warm. Those sets hold the active precompiles, so its call to one is charged warm: a frame whose limit is exactly the cold entry and the
    code's cost with a warm call passes, and one a gas below fails its claim.
    """
    code = Op.POP(Op.STATICCALL(gas=0, address=0x04, address_warm=True))
    verifier = pre.deploy_contract(code=code + Op.STOP)
    sender = sender_of(pre)
    valid = gas_delta >= 0
    limit = fork.gas_costs().COLD_ACCOUNT_ACCESS + code.gas_cost(fork) + gas_delta
    tx = Transaction(sender=sender, frames=[proof_to(verifier, limit), Frame.verify()], error=None if valid else INVALID_EXECUTION)
    env = Environment(fee_recipient=verifier) if warm_elsewhere else Environment()
    state_test(env=env, pre=pre, tx=tx, post={sender: Account(nonce=1 if valid else 0)})


# ---- AR4: ORIGIN is the frame's caller at every depth ----


def origin_chain(pre: Alloc, depth: int) -> tuple[Address, list[Address]]:
    """
    Deploy a chain of `depth` contracts, each storing its `ORIGIN` in slot 0
    and calling the next; return the first and the list.
    """
    chain: list[Address] = []
    next_address: Address | None = None
    for _ in range(depth):
        code = Op.SSTORE(0, Op.ORIGIN)
        if next_address is not None:
            code += Op.POP(Op.CALL(gas=Op.GAS, address=next_address))
        next_address = pre.deploy_contract(code=code + Op.STOP, storage={0: 0xBA5E})
        chain.append(next_address)
    return chain[-1], chain


@pytest.mark.parametrize("mode", [Spec.MODE_DEFAULT, Spec.MODE_SENDER])
@pytest.mark.parametrize("depth", [1, 2, 3])
def test_ar4_origin_depth(
    state_test: StateTestFiller,
    pre: Alloc,
    mode: int,
    depth: int,
) -> None:
    """
    `ORIGIN` is `ENTRY_POINT` in a `DEFAULT` frame and the sender in a
    `SENDER` frame, at call depths 1 to 3.
    """
    sender = sender_of(pre)
    first, chain = origin_chain(pre, depth)
    tx = Transaction(
        sender=sender,
        frames=[Frame.verify(), Frame(mode=mode, target=first, gas_limit=GAS)],
    )
    origin = int.from_bytes(
        bytes(sender if mode == Spec.MODE_SENDER else Spec.ENTRY_POINT), "big"
    )
    state_test(
        pre=pre,
        tx=tx,
        post={contract: Account(storage={0: origin}) for contract in chain},
    )


@pytest.mark.parametrize("depth", [1, 2, 3])
@pytest.mark.parametrize("valid", [True, pytest.param(False, marks=pytest.mark.exception_test)])
def test_ar4_origin_in_a_verify_frame(
    state_test: StateTestFiller,
    pre: Alloc,
    depth: int,
    valid: bool,
) -> None:
    """
    `ORIGIN` is `ENTRY_POINT` in a VERIFY frame, at call depths 1 to 3. The frame writes no state, so the depths report through their result: each
    contract of a chain of static calls reverts unless its `ORIGIN` is the address it expects, and the sender approves only when every call
    succeeded. The twin expects the sender (what a SENDER frame gives) and its frame fails.
    """
    expected = int.from_bytes(bytes(Spec.ENTRY_POINT), "big") if valid else Op.TXPARAM(0x02)
    next_address: Address | None = None
    for _ in range(depth):
        check = require(Op.EQ(Op.ORIGIN, expected))
        code = check if next_address is None else check + require(Op.STATICCALL(gas=Op.GAS, address=next_address), at=len(check))
        next_address = pre.deploy_contract(code=code + Op.STOP)
    sender = pre.fund_eoa(code=require(Op.STATICCALL(gas=Op.GAS, address=next_address)) + APPROVE_BOTH, nonce=0)
    tx = Transaction(sender=sender, frames=[Frame.verify(gas_limit=GAS)], error=None if valid else INVALID_EXECUTION)
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=1 if valid else 0)})


@pytest.mark.parametrize("mode", [Spec.MODE_DEFAULT, Spec.MODE_SENDER], ids=["default", "sender"])
def test_ar4_entry_point_is_not_prewarmed(
    state_test: StateTestFiller,
    pre: Alloc,
    fork: Fork,
    mode: int,
) -> None:
    """`ENTRY_POINT` is the caller of a DEFAULT frame and the origin of one, and is not warm before a frame touches it: its access is cold."""
    probe = access_probe(pre, fork, Spec.ENTRY_POINT, warm=False)
    tx = frames_tx(pre, Frame(mode=mode, target=probe, gas_limit=GAS))
    state_test(pre=pre, tx=tx, post={probe: Account(storage={0: access_gas(fork, warm=False)})})


# ---- AR5: transient storage is cleared between frames ----


def test_ar5_tstore_next_frame(
    state_test: StateTestFiller,
    pre: Alloc,
) -> None:
    """A value stored in transient storage in one frame is gone in the next."""
    # With no data: TSTORE(0, 1). With data: SSTORE(0, TLOAD(0)).
    store = Op.TSTORE(0, 1) + Op.STOP
    load = Op.SSTORE(0, Op.TLOAD(0)) + Op.STOP
    code = Op.JUMPI(len(Op.JUMPI(0, Op.CALLDATASIZE)) + len(store), Op.CALLDATASIZE) + store + Op.JUMPDEST + load
    contract = pre.deploy_contract(code=code, storage={0: 0xBA5E})
    tx = frames_tx(
        pre,
        Frame.sender(target=contract, gas_limit=GAS),
        Frame.sender(target=contract, gas_limit=GAS, data=b"\x01"),
    )
    state_test(pre=pre, tx=tx, post={contract: Account(storage={0: 0})})


# ---- AR7: EIP-3607 is skipped for frame transactions ----


def test_ar7_contract_sender(
    state_test: StateTestFiller,
    pre: Alloc,
) -> None:
    """A sender with code sends a frame transaction."""
    sender = sender_of(pre)
    target = pre.deploy_contract(code=Op.SSTORE(0, 1) + Op.STOP)
    tx = Transaction(
        sender=sender,
        frames=[Frame.verify(), Frame.sender(target=target, gas_limit=GAS)],
    )
    state_test(
        pre=pre,
        tx=tx,
        post={sender: Account(nonce=1), target: Account(storage={0: 1})},
    )


@pytest.mark.exception_test
def test_ar7_type2_from_contract(state_test: StateTestFiller, pre: Alloc) -> None:
    """EIP-3607 still applies to every other type: a type 2 transaction from an account with code is invalid."""
    sender = sender_of(pre)
    target = pre.deploy_contract(code=Op.STOP)
    tx = Transaction(
        sender=sender,
        to=target,
        gas_limit=100_000,
        error=TransactionException.SENDER_NOT_EOA,
    )
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=0)})


# ---- AR8: no native shortcut for the expiry verifier ----


@pytest.mark.parametrize(
    "code_accepts",
    [True, pytest.param(False, marks=pytest.mark.exception_test)],
)
def test_ar8_expiry_runs_the_code(
    state_test: StateTestFiller,
    pre: Alloc,
    code_accepts: bool,
) -> None:
    """
    An expiry frame runs whatever code is at `EXPIRY_VERIFIER`, even for an
    expiry that is long past, code that accepts makes the transaction valid,
    code that reverts makes it invalid.
    """
    # The expiry verifier is in every pre-state: its code is replaced.
    pre[Spec.EXPIRY_VERIFIER] = pre[Spec.EXPIRY_VERIFIER].model_copy(
        update={"code": Bytes(Op.STOP if code_accepts else Op.REVERT(0, 0))}
    )
    sender = sender_of(pre)
    tx = Transaction(
        sender=sender,
        frames=[
            Frame.verify(),
            Frame.expiry(
                gas_limit=100_000,
                # A timestamp long past: the verifier of the EIP would reject it.
                data=(1).to_bytes(8, "big"),
            ),
        ],
        error=None if code_accepts else INVALID_EXECUTION,
    )
    state_test(
        pre=pre,
        tx=tx,
        post={sender: Account(nonce=1 if code_accepts else 0)},
    )
