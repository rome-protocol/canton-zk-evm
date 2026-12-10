"""
The adapter rules AR1 across the fork, as blockchain tests: before the first rule set's time the protocol verifier addresses are ordinary accounts
and `0x14` has no precompile, from it they are claim-only. See `test_adapter_rules.py`.
"""

from typing import List

import pytest
from _pytest.mark import ParameterSet
from execution_testing import (
    Account,
    Address,
    Alloc,
    Block,
    BlockchainTestFiller,
    Fork,
    Op,
    Storage,
    Transaction,
)

from .spec import ref_spec_8141

REFERENCE_SPEC_GIT_PATH = ref_spec_8141.git_path
REFERENCE_SPEC_VERSION = ref_spec_8141.version

pytestmark = [
    pytest.mark.valid_at_transition_to("Ostia"),
    pytest.mark.pre_alloc_mutable,
]

FORK_TIMESTAMP = 15_000


def protocol_verifiers_after_the_fork(fork: Fork) -> List[ParameterSet]:
    """Return the protocol verifiers of the fork transitioned to."""
    return [pytest.param(v, id=f"protocol_verifier_{v}") for v in fork.transitions_to().protocol_verifiers()]


@pytest.mark.parametrize_by_fork("protocol_verifier", protocol_verifiers_after_the_fork)
def test_ar1_before_t(blockchain_test: BlockchainTestFiller, pre: Alloc, protocol_verifier: Address) -> None:
    """
    Before the first rule set's time the address is an ordinary account: its code runs when a contract calls it. From that time on the call halts
    and the code does not run.
    """
    pre.deploy_contract(address=protocol_verifier, code=Op.SSTORE(Op.TIMESTAMP, 1) + Op.STOP)
    storage = Storage()
    caller_code = Op.SSTORE(storage.store_next(1, "before"), Op.CALL(gas=100_000, address=protocol_verifier))
    caller_after_code = Op.SSTORE(0, Op.CALL(gas=100_000, address=protocol_verifier))
    before = pre.deploy_contract(code=caller_code)
    after = pre.deploy_contract(code=caller_after_code, storage={0: 0xBA5E})
    blocks = [
        Block(timestamp=FORK_TIMESTAMP - 1, txs=[Transaction(sender=pre.fund_eoa(), to=before, gas_limit=300_000)]),
        Block(timestamp=FORK_TIMESTAMP, txs=[Transaction(sender=pre.fund_eoa(), to=after, gas_limit=300_000)]),
    ]
    blockchain_test(
        pre=pre,
        blocks=blocks,
        post={
            before: Account(storage=storage),
            after: Account(storage={0: 0}),
            # The code ran in the block before the time, and in no later one.
            protocol_verifier: Account(storage={FORK_TIMESTAMP - 1: 1}),
        },
    )


def test_ar1_0x14_is_a_precompile(blockchain_test: BlockchainTestFiller, pre: Alloc) -> None:
    """A `CALL` to `0x14` is an ordinary call before the time (no code, no data) and a precompile after it (a word of output)."""
    code = Op.SSTORE(0, Op.CALL(gas=200_000, address=0x14)) + Op.SSTORE(1, Op.RETURNDATASIZE)
    before = pre.deploy_contract(code=code, storage={0: 0xBA5E, 1: 0xBA5E})
    after = pre.deploy_contract(code=code, storage={0: 0xBA5E, 1: 0xBA5E})
    blocks = [
        Block(timestamp=FORK_TIMESTAMP - 1, txs=[Transaction(sender=pre.fund_eoa(), to=before, gas_limit=500_000)]),
        Block(timestamp=FORK_TIMESTAMP, txs=[Transaction(sender=pre.fund_eoa(), to=after, gas_limit=500_000)]),
    ]
    blockchain_test(
        pre=pre,
        blocks=blocks,
        post={before: Account(storage={0: 1, 1: 0}), after: Account(storage={0: 1, 1: 32})},
    )
