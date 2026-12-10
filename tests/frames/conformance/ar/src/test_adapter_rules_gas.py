"""
The adapter rules AR9 to AR12 of rule set 1, one vector each, as state tests: the new-account charge, the atomic batch unroll, the access sets of
non-proof frames, and `GASPRICE`. See `test_adapter_rules.py`. The gas each vector spends is in the filled receipts, which the engines must give.
"""

import pytest
from execution_testing import (
    Account,
    Address,
    Alloc,
    Bytecode,
    Environment,
    Fork,
    Frame,
    Op,
    StateTestFiller,
    Storage,
    Transaction,
)

from .account import ml_sender
from .helpers import BASE_FEE, PRIORITY_FEE, fee_budget
from .spec import Spec, ref_spec_8141
from .test_adapter_rules import (
    COLD,
    GAS,
    INVALID_EXECUTION,
    access_gas,
    access_probe,
    frames_tx,
    measure_balance,
    require,
    sender_of,
    APPROVE_BOTH,
)

REFERENCE_SPEC_GIT_PATH = ref_spec_8141.git_path
REFERENCE_SPEC_VERSION = ref_spec_8141.version

pytestmark = [
    pytest.mark.valid_from("Ostia"),
    pytest.mark.pre_alloc_mutable,
]

NEW_ACCOUNT = 25_000
"""What a value sent to a dead account costs in rule set 1 (execution gas)."""


# ---- AR9: the new-account charge ----

DEAD = Address(0xDEAD0001)


@pytest.mark.parametrize(
    "target_state,value,gas_limit,sent",
    [
        pytest.param("dead", 1, COLD + NEW_ACCOUNT, True, id="value_to_dead"),
        pytest.param("live", 1, COLD, True, id="value_to_live"),
        pytest.param("dead", 0, COLD, False, id="no_value_to_dead"),
        pytest.param("dead", 1, COLD + NEW_ACCOUNT - 1, False, id="value_charge_oog"),
    ],
)
def test_ar9_value_to_an_account(
    state_test: StateTestFiller, pre: Alloc, target_state: str, value: int, gas_limit: int, sent: bool
) -> None:
    """
    A SENDER frame with a value whose target is dead is charged 25,000 execution gas after the balance check and before its code runs; one
    whose gas cannot cover it halts, and the transaction goes on. A live target and a zero value are not charged.
    """
    target = DEAD if target_state == "dead" else pre.fund_eoa(amount=1)
    tx = frames_tx(pre, Frame.sender(target=target, value=value, gas_limit=gas_limit))
    if sent:
        post = {target: Account(balance=value + (1 if target_state == "live" else 0))} if value else {}
    else:
        post = {target: Account.NONEXISTENT} if target_state == "dead" else {}
    state_test(pre=pre, tx=tx, post=post)


def test_ar9_sponsor_pays_for_a_contract_sender_at_nonce_0(state_test: StateTestFiller, pre: Alloc) -> None:
    """A sender with code, no balance and nonce 0 is not dead: a sponsor's approval of payment is not charged the new account."""
    sender = ml_sender(pre, no_claim=True, amount=0)
    payer = ml_sender(pre, no_claim=True)
    tx = Transaction(
        sender=sender,
        frames=[
            Frame.verify(flags=Spec.APPROVE_EXECUTION, gas_limit=GAS),
            Frame.verify(flags=Spec.APPROVE_PAYMENT, target=payer, gas_limit=GAS),
        ],
    )
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=1)})


@pytest.mark.exception_test
def test_ar9_a_dead_sender_cannot_approve(state_test: StateTestFiller, pre: Alloc) -> None:
    """
    The new-account charge of an `APPROVE` with payment is never taken in rule set 1: it needs a sender that is dead (no code, nonce 0, no
    balance), and that account runs the default code in its VERIFY frame, which reverts, so nothing can approve for it and the transaction is
    invalid.
    """
    sender = pre.fund_eoa(amount=0)
    tx = Transaction(sender=sender, frames=[Frame.verify(gas_limit=GAS)], error=INVALID_EXECUTION)
    state_test(pre=pre, tx=tx, post={})


# ---- AR10: the atomic batch unroll ----


def batch_member(target: Address, *, last: bool = False, **kwargs) -> Frame:  # type: ignore[no-untyped-def]
    """A SENDER frame of an atomic batch: every frame but the last carries the flag."""
    flags = 0 if last else Spec.ATOMIC_BATCH_FLAG
    return Frame.sender(target=target, gas_limit=GAS, flags=flags, **kwargs)


def test_ar10_unroll_state_and_logs(state_test: StateTestFiller, pre: Alloc) -> None:
    """When a frame of a batch fails, the state and the logs of the frames before it in the batch go back."""
    first = pre.deploy_contract(code=Op.SSTORE(0, 1) + Op.LOG0(0, 0) + Op.STOP, storage={0: 0xBA5E})
    failing = pre.deploy_contract(code=Op.REVERT(0, 0))
    tx = frames_tx(pre, batch_member(first), batch_member(failing, last=True))
    state_test(pre=pre, tx=tx, post={first: Account(storage={0: 0xBA5E})})


def test_ar10_skipped_status_2(state_test: StateTestFiller, pre: Alloc) -> None:
    """The frames of the batch after the failing one are skipped, with status 2; the ones before keep theirs."""
    ok = pre.deploy_contract(code=Op.STOP)
    failing = pre.deploy_contract(code=Op.REVERT(0, 0))
    skipped = pre.deploy_contract(code=Op.SSTORE(0, 1) + Op.STOP, storage={0: 0xBA5E})
    storage = Storage()
    reader = pre.deploy_contract(
        code=(
            Op.SSTORE(storage.store_next(1, "executed frame"), Op.FRAMEPARAM(1, 0x05))
            + Op.SSTORE(storage.store_next(0, "failing frame"), Op.FRAMEPARAM(2, 0x05))
            + Op.SSTORE(storage.store_next(2, "skipped frame"), Op.FRAMEPARAM(3, 0x05))
            + Op.STOP
        ),
        storage=storage.canary(),
    )
    tx = frames_tx(
        pre,
        batch_member(ok),
        batch_member(failing),
        batch_member(skipped, last=True),
        Frame.sender(target=reader, gas_limit=GAS),
    )
    state_test(
        pre=pre,
        tx=tx,
        post={reader: Account(storage=storage), skipped: Account(storage={0: 0xBA5E})},
    )


def test_ar10_refund_restored(state_test: StateTestFiller, pre: Alloc) -> None:
    """The refund counter goes back to its value at the batch's entry: a slot cleared in a batch that fails earns no refund."""
    clearing = pre.deploy_contract(code=Op.SSTORE(0, 0) + Op.STOP, storage={0: 1})
    failing = pre.deploy_contract(code=Op.REVERT(0, 0))
    tx = frames_tx(pre, batch_member(clearing), batch_member(failing, last=True))
    state_test(pre=pre, tx=tx, post={clearing: Account(storage={0: 1})})


def test_ar10_frame_revert_refund(state_test: StateTestFiller, pre: Alloc) -> None:
    """The same for one frame that clears a slot and reverts."""
    clearing = pre.deploy_contract(code=Op.SSTORE(0, 0) + Op.REVERT(0, 0), storage={0: 1})
    tx = frames_tx(pre, Frame.sender(target=clearing, gas_limit=GAS))
    state_test(pre=pre, tx=tx, post={clearing: Account(storage={0: 1})})


def test_ar10_refund_across_frames(state_test: StateTestFiller, pre: Alloc) -> None:
    """Two frames' refunds add up, up to the fifth of the gas used."""
    first = pre.deploy_contract(code=Op.SSTORE(0, 0) + Op.STOP, storage={0: 1})
    second = pre.deploy_contract(code=Op.SSTORE(0, 0) + Op.STOP, storage={0: 1})
    tx = frames_tx(
        pre, Frame.sender(target=first, gas_limit=GAS), Frame.sender(target=second, gas_limit=GAS)
    )
    state_test(pre=pre, tx=tx, post={first: Account(storage={0: 0}), second: Account(storage={0: 0})})


def test_ar10_unroll_access(state_test: StateTestFiller, pre: Alloc, fork: Fork) -> None:
    """What the batch warmed goes back with it: a frame after the failed batch pays the cold access again."""
    subject = pre.fund_eoa(amount=1)
    warmer = pre.deploy_contract(code=Op.POP(Op.BALANCE(subject)) + Op.STOP)
    failing = pre.deploy_contract(code=Op.REVERT(0, 0))
    probe = access_probe(pre, fork, subject, warm=False)
    tx = frames_tx(
        pre,
        batch_member(warmer),
        batch_member(failing, last=True),
        Frame.sender(target=probe, gas_limit=GAS),
    )
    state_test(pre=pre, tx=tx, post={probe: Account(storage={0: access_gas(fork, warm=False)})})


def test_ar10_unroll_keeps_earlier_warmth(state_test: StateTestFiller, pre: Alloc, fork: Fork) -> None:
    """What was warm before the batch stays warm when the batch is unrolled, though the batch touched it too."""
    subject = pre.fund_eoa(amount=1)
    toucher = pre.deploy_contract(code=Op.POP(Op.BALANCE(subject)) + Op.STOP)
    failing = pre.deploy_contract(code=Op.REVERT(0, 0))
    probe = access_probe(pre, fork, subject, warm=True)
    tx = frames_tx(
        pre,
        Frame.sender(target=toucher, gas_limit=GAS),
        batch_member(toucher),
        batch_member(failing, last=True),
        Frame.sender(target=probe, gas_limit=GAS),
    )
    state_test(pre=pre, tx=tx, post={probe: Account(storage={0: access_gas(fork, warm=True)})})


# ---- AR11: the access sets of non-proof frames ----


def test_ar11_target_cold_then_warm(state_test: StateTestFiller, pre: Alloc) -> None:
    """Two frames to one target: cold at the first entry, warm at the second (the receipts pin the gas)."""
    target = pre.deploy_contract(code=Op.STOP)
    tx = frames_tx(
        pre,
        Frame.sender(target=target, gas_limit=50_000),
        Frame.sender(target=target, gas_limit=50_000),
    )
    state_test(pre=pre, tx=tx, post={})


def test_ar11_target_entry_charge_is_from_the_frame(state_test: StateTestFiller, pre: Alloc) -> None:
    """A frame whose limit is the cold access exactly runs a contract that stops; one a gas below halts and the transaction goes on."""
    target = pre.deploy_contract(code=Op.STOP)
    short = pre.deploy_contract(code=Op.STOP)
    tx = frames_tx(
        pre,
        Frame.sender(target=target, gas_limit=COLD),
        Frame.sender(target=short, gas_limit=COLD - 1),
    )
    state_test(pre=pre, tx=tx, post={})


def test_ar11_sender_warm(state_test: StateTestFiller, pre: Alloc, fork: Fork) -> None:
    """The sender is warm from the start of the transaction."""
    sender = sender_of(pre)
    probe = access_probe(pre, fork, sender, warm=True)
    tx = Transaction(sender=sender, frames=[Frame.verify(), Frame.sender(target=probe, gas_limit=GAS)])
    state_test(pre=pre, tx=tx, post={probe: Account(storage={0: access_gas(fork, warm=True)})})


def test_ar11_coinbase_warm(state_test: StateTestFiller, env: Environment, pre: Alloc, fork: Fork) -> None:
    """The coinbase is warm from the start of the transaction (EIP-3651)."""
    probe = access_probe(pre, fork, env.fee_recipient, warm=True)
    tx = frames_tx(pre, Frame.sender(target=probe, gas_limit=GAS))
    state_test(env=env, pre=pre, tx=tx, post={probe: Account(storage={0: access_gas(fork, warm=True)})})


def test_ar11_precompile_warm(state_test: StateTestFiller, pre: Alloc, fork: Fork) -> None:
    """The active precompiles are warm."""
    probe = access_probe(pre, fork, Address(0x04), warm=True)
    tx = frames_tx(pre, Frame.sender(target=probe, gas_limit=GAS))
    state_test(pre=pre, tx=tx, post={probe: Account(storage={0: access_gas(fork, warm=True)})})


@pytest.mark.parametrize(
    "limit,valid",
    [
        pytest.param(None, True, id="default_budget"),
        pytest.param(99, False, id="below_the_entry_charge", marks=pytest.mark.exception_test),
    ],
)
def test_ar11_entry_charge_oog(state_test: StateTestFiller, pre: Alloc, limit: int | None, valid: bool) -> None:
    """A VERIFY frame whose limit is below its entry charge (the sender's warm access) halts: the transaction is invalid."""
    sender = sender_of(pre)
    frame = Frame.verify() if limit is None else Frame.verify(gas_limit=limit)
    tx = Transaction(sender=sender, frames=[frame], error=None if valid else INVALID_EXECUTION)
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=1 if valid else 0)})


def test_ar11_revert_cold_again(state_test: StateTestFiller, pre: Alloc, fork: Fork) -> None:
    """A frame that reverts takes its warmings with it: the next frame pays the cold access again."""
    subject = pre.fund_eoa(amount=1)
    warmer = pre.deploy_contract(code=Op.POP(Op.BALANCE(subject)) + Op.REVERT(0, 0))
    probe = access_probe(pre, fork, subject, warm=False)
    tx = frames_tx(
        pre,
        Frame.sender(target=warmer, gas_limit=GAS),
        Frame.sender(target=probe, gas_limit=GAS),
    )
    state_test(pre=pre, tx=tx, post={probe: Account(storage={0: access_gas(fork, warm=False)})})


def test_ar11_success_stays_warm(state_test: StateTestFiller, pre: Alloc, fork: Fork) -> None:
    """A frame that succeeds leaves what it touched warm for the next one."""
    subject = pre.fund_eoa(amount=1)
    warmer = pre.deploy_contract(code=Op.POP(Op.BALANCE(subject)) + Op.STOP)
    probe = access_probe(pre, fork, subject, warm=True)
    tx = frames_tx(
        pre,
        Frame.sender(target=warmer, gas_limit=GAS),
        Frame.sender(target=probe, gas_limit=GAS),
    )
    state_test(pre=pre, tx=tx, post={probe: Account(storage={0: access_gas(fork, warm=True)})})


# ---- AR12: GASPRICE ----


def gasprice_pair(pre: Alloc) -> tuple[Address, Address]:
    """Two contracts: the first stores `GASPRICE` in slot 0 and calls the second, which does the same."""
    inner = pre.deploy_contract(code=Op.SSTORE(0, Op.GASPRICE) + Op.STOP, storage={0: 0xBA5E})
    outer = pre.deploy_contract(
        code=Op.SSTORE(0, Op.GASPRICE) + Op.POP(Op.CALL(gas=Op.GAS, address=inner)) + Op.STOP, storage={0: 0xBA5E}
    )
    return outer, inner


@pytest.mark.parametrize("tip", ["full", "capped"])
@pytest.mark.parametrize("mode", [Spec.MODE_DEFAULT, Spec.MODE_SENDER])
def test_ar12_gasprice(state_test: StateTestFiller, pre: Alloc, fork: Fork, tip: str, mode: int) -> None:
    """
    `GASPRICE` is the base fee plus the tip the fee budget leaves, per gas of the whole budget, rounded down: the same in a DEFAULT
    and in a SENDER frame, at depths 1 and 2.
    """
    env = Environment(base_fee_per_gas=BASE_FEE)
    sender = sender_of(pre)
    outer, inner = gasprice_pair(pre)
    frames = [Frame.verify(), Frame(mode=mode, target=outer, gas_limit=GAS)]
    budget = fee_budget(fork, sender, frames, max_priority_fee_per_gas=PRIORITY_FEE)
    if tip == "full":
        max_fee, price = None, BASE_FEE + PRIORITY_FEE
    else:
        # The room for the tip is 3 gas of the budget short of a whole gas: the division rounds down to 2.
        max_fee, price = budget.required_max_fee + 3 * budget.max_gas - 1, BASE_FEE + 2
    kwargs = {} if max_fee is None else {"max_fee": max_fee}
    tx = Transaction(
        sender=sender,
        frames=frames,
        max_priority_fee_per_gas=PRIORITY_FEE,
        **kwargs,
    )
    state_test(
        env=env,
        pre=pre,
        tx=tx,
        post={outer: Account(storage={0: price}), inner: Account(storage={0: price})},
    )


@pytest.mark.parametrize("tip", ["full", "capped"])
@pytest.mark.parametrize("valid", [True, pytest.param(False, marks=pytest.mark.exception_test)])
def test_ar12_gasprice_in_a_verify_frame(state_test: StateTestFiller, pre: Alloc, fork: Fork, tip: str, valid: bool) -> None:
    """
    `GASPRICE` in a VERIFY frame, at depths 1 and 2, is the same value as in the other frames. The frame writes no state, so it reports through
    its result: the sender and the contract it calls revert unless `GASPRICE` is the price they expect, and the sender approves only when
    both held. The twin expects a price one wei higher and its frame fails.
    """
    env = Environment(base_fee_per_gas=BASE_FEE)
    frames = [Frame.verify(gas_limit=GAS)]
    # The budget does not depend on who the sender is: a contract sender adds no proof frame.
    stand_in = Address(0x5E5E5E)
    budget = fee_budget(fork, stand_in, frames, max_priority_fee_per_gas=PRIORITY_FEE)
    if tip == "full":
        max_fee, price = None, BASE_FEE + PRIORITY_FEE
    else:
        max_fee, price = budget.required_max_fee + 3 * budget.max_gas - 1, BASE_FEE + 2
    expected = price if valid else price + 1
    inner_check = require(Op.EQ(Op.GASPRICE, expected))
    inner = pre.deploy_contract(code=inner_check + Op.STOP)
    outer_check = require(Op.EQ(Op.GASPRICE, expected))
    sender = pre.fund_eoa(
        code=outer_check + require(Op.STATICCALL(gas=Op.GAS, address=inner), at=len(outer_check)) + APPROVE_BOTH, nonce=0
    )
    kwargs = {} if max_fee is None else {"max_fee": max_fee}
    tx = Transaction(
        sender=sender,
        frames=frames,
        max_priority_fee_per_gas=PRIORITY_FEE,
        error=None if valid else INVALID_EXECUTION,
        **kwargs,
    )
    state_test(env=env, pre=pre, tx=tx, post={sender: Account(nonce=1 if valid else 0)})
