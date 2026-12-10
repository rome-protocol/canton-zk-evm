"""
Memory in a frame transaction, as state tests: every frame starts with empty EVM memory, whatever an earlier frame left in its own. A frame is a
call from `ENTRY_POINT` (or from the sender) of its own, so `MSIZE` is 0 at its first instruction and `MLOAD` of a word it has not written
reads zero. See `test_adapter_rules.py`.
"""

import pytest
from execution_testing import (
    Account,
    Alloc,
    Frame,
    Op,
    StateTestFiller,
    Storage,
    Transaction,
)

from .spec import ref_spec_8141
from .test_adapter_rules import APPROVE_BOTH, GAS, proof_to, require

REFERENCE_SPEC_GIT_PATH = ref_spec_8141.git_path
REFERENCE_SPEC_VERSION = ref_spec_8141.version

pytestmark = [
    pytest.mark.valid_from("Ostia"),
    pytest.mark.pre_alloc_mutable,
]

DIRTY = 0x1122334455667788
"""A non-zero word, so that a frame that reads memory another frame wrote reads something other than zero."""


def test_each_frame_starts_with_empty_memory(state_test: StateTestFiller, pre: Alloc) -> None:
    """
    The VERIFY frame runs the sender's code, which writes memory at offsets 0 and 0x80 and then approves. The two SENDER frames after it run
    code that stores `MSIZE` (`59 5f 55 00`) and `MLOAD(0)` (`5f 51 5f 55 00`) into slot 0: both are 0, as in a frame that starts with no memory.
    """
    sender = pre.fund_eoa(code=Op.MSTORE(0, DIRTY) + Op.MSTORE(0x80, DIRTY) + APPROVE_BOTH, nonce=0)
    size_code = Op.MSIZE + Op.PUSH0 + Op.SSTORE + Op.STOP
    load_code = Op.PUSH0 + Op.MLOAD + Op.PUSH0 + Op.SSTORE + Op.STOP
    assert bytes(size_code) == bytes.fromhex("595f5500")
    assert bytes(load_code) == bytes.fromhex("5f515f5500")
    size_probe = pre.deploy_contract(code=size_code)
    load_probe = pre.deploy_contract(code=load_code)
    tx = Transaction(
        sender=sender,
        frames=[
            Frame.verify(gas_limit=GAS),
            Frame.sender(target=size_probe, gas_limit=GAS),
            Frame.sender(target=load_probe, gas_limit=GAS),
        ],
    )
    size_slot, load_slot = Storage(), Storage()
    size_slot.store_next(0, "MSIZE at the first instruction of a frame")
    load_slot.store_next(0, "MLOAD(0) in a frame that has written no memory")
    state_test(
        pre=pre,
        tx=tx,
        post={
            sender: Account(nonce=1),
            size_probe: Account(storage=size_slot),
            load_probe: Account(storage=load_slot),
        },
    )


def test_a_verify_frame_after_a_contract_verifier_starts_with_empty_memory(state_test: StateTestFiller, pre: Alloc) -> None:
    """
    A proof frame to a contract verifier that writes memory at offsets 0 and 0x80 and holds its claim, then a VERIFY frame whose sender code
    reverts unless `MSIZE` is 0. The transaction is valid: the verifier's memory is not the VERIFY frame's.
    """
    verifier = pre.deploy_contract(code=Op.MSTORE(0, DIRTY) + Op.MSTORE(0x80, DIRTY) + Op.STOP)
    sender = pre.fund_eoa(code=require(Op.ISZERO(Op.MSIZE)) + APPROVE_BOTH, nonce=0)
    tx = Transaction(sender=sender, frames=[proof_to(verifier, 200_000), Frame.verify(gas_limit=GAS)])
    state_test(pre=pre, tx=tx, post={sender: Account(nonce=1)})
