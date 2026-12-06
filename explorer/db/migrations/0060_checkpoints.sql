-- A checkpoint covers a window of blocks with one folded proof. The record is kept as Canton holds it, apart from the hex: the keys and the hash chain are 32 bytes, the proof its bytes.
-- The window's block hashes are not in the record; they are the indexed blocks' own (`blocks.hash`, first_number to last_number). Additive: no existing table changes.
create table checkpoints (
  first_number     bigint primary key,
  last_number      bigint not null,
  count            integer not null check (count >= 2),
  contract_id      text not null,
  update_id        text not null,
  record_time      timestamptz not null,
  start_hash_chain bytea not null check (length(start_hash_chain) = 32),
  end_hash_chain   bytea not null check (length(end_hash_chain) = 32),
  program_vk       bytea not null check (length(program_vk) = 32),
  root_c           bytea not null check (length(root_c) = 32),
  fold_root        bytea not null check (length(fold_root) = 32),
  proof            bytea not null
);
-- A block's covering checkpoint is the last one that starts at or before it (`first_number <= n`), so the primary key is the whole index.
comment on table checkpoints is 'one row per checkpoint record on Canton: a window of blocks, the keys it was folded under, and the folded proof';
