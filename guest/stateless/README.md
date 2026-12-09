# stateless

A copy of the `stateless` crate of [paradigmxyz/stateless](https://github.com/paradigmxyz/stateless), commit `e5480e71a8031641ff471cad9dc482a7a14b32d5`, the one the guest was built against. Upstream's code is licensed under MIT or Apache-2.0, at your option; the two licence files in this folder are upstream's.

It is a copy because the crate takes Ethereum's own block, transaction and receipt types, and the guest runs a block whose transactions can also be of type `0x06` (frame transactions). The change is small, about 90 lines changed or added in `src/recover_block.rs`, `src/validation.rs` and `src/lib.rs` and nothing else:

- `stateless_validation_recovered_with_trie` is generic over the primitives of the EVM configuration (`E::Primitives`): the block, its transactions and its receipts are that configuration's, and its header is Ethereum's `Header`. `StatelessValidationOutput` is generic over the receipt, with Ethereum's as the default, so the other entry points keep their signatures.
- `StatelessSender` is a trait with one method, `verify_sender`, that takes the transaction and an optional public key. Its impl for Ethereum's `TransactionSigned` is the check the crate already did (a key and a valid signature are needed); the guest's own transaction type implements it as well, and a frame transaction names its sender in a field, takes no key and refuses one.
- `recover_block_with_optional_keys` recovers a block of any transactions that implement `StatelessSender`, from one optional key for each. `recover_block_with_public_keys` is unchanged.

The dependency list is upstream's workspace file written out (the crate is built in the guest's workspace, not upstream's), with the same versions and features. `tries` stays a git dependency at the same revision.
