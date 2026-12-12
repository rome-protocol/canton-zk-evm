-- The ML-DSA frame transactions (the Quantum Safe page): each successful type 0x06 transaction that carries an ML-DSA proof frame (to 0x7713 or 0x7714) over its own signature hash. The frames are not in `logs` or in any column, so the
-- indexer reads them from the transaction's bytes in `block_records.txs` (server/indexer/quantum.ts `frameOnce`), in batches of blocks from the first block, with the cursor `meta.frame_block`; the hash is the one of `transactions` at the same place,
-- as for `pq_accounts`. Additive: no existing table changes.
create table pq_frame_txs (
  block_number bigint  not null,
  tx_index     integer not null,
  sender       bytea   not null,
  scheme       text    not null,
  primary key (block_number, tx_index)
);
comment on table pq_frame_txs is 'successful frame transactions with an ML-DSA proof frame over their own signature hash, one per transaction; counted up to the block in meta.frame_block. scheme is ML-DSA-65 or ML-DSA-87 (the first such proof''s)';
-- The first transaction of each sender, in the order of the page's list.
create index pq_frame_txs_sender_idx on pq_frame_txs (sender, block_number, tx_index);

-- The standard accounts' count (server/indexer/standard-accounts.ts) now leaves out frame transactions, which have no ECDSA signature of its own. It is a counter derived from `transactions`, so its three keys are removed here and the next
-- passes count it again from the first block (as a reindex does, `resetQuantum`). No indexed row is deleted.
delete from meta where key in ('standard_accounts', 'standard_accounts_block', 'standard_accounts_ready');
