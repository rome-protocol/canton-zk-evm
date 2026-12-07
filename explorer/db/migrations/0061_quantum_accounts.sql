-- The post-quantum accounts and their operations (the Quantum Safe page). Both are read from `logs`, which stage 1 writes for every contract: an account is one `AccountCreated` event of the
-- account factory, an operation one `UserOperationEvent` of the ERC-4337 EntryPoint whose sender is such an account. The indexer counts them in batches of blocks from the first event of the factory,
-- with the cursor `meta.quantum_block`; nothing before the factory's first event is read. Additive: no existing table changes.
create table pq_accounts (
  account      bytea primary key,
  owner        bytea not null,
  key_hash     bytea not null,
  block_number bigint not null,
  tx_index     integer not null,
  log_index    integer not null
);
comment on table pq_accounts is 'accounts made by the post-quantum account factory, one per AccountCreated event; counted from logs up to the block in meta.quantum_block';
-- The newest accounts, in the order of the page's list.
create index pq_accounts_place_idx on pq_accounts (block_number desc, log_index desc);

create table pq_ops (
  block_number bigint not null,
  log_index    integer not null,
  tx_index     integer not null,
  user_op_hash bytea not null,
  sender       bytea not null,
  success      boolean not null,
  primary key (block_number, log_index)
);
comment on table pq_ops is 'operations of a post-quantum account the EntryPoint ran, one per UserOperationEvent; counted from logs up to the block in meta.quantum_block';
