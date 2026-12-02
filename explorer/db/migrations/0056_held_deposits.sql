-- What the gateway notes of a transfer it has not accepted (Daml 0.8.0: a HeldDeposit), from the same walk of the updates as `gateway_receipts`. The block that records the claim accepts the transfer, so the coin is not in
-- custody until then: a held deposit is listed for its recipient and is not counted into the backing check. Kept by the hash of its contract id (never stored), with the wrapped ERC-20 its token stands for and the public
-- facts of the record; the sender, the label and the instruction are never read. It is deleted when archived (settled in a block, or dropped).
create table gateway_held (
  contract_hash bytea primary key,
  erc20         bytea not null,
  deposit_id    bytea not null,
  recipient     bytea not null,
  amount        numeric not null,
  created_at    timestamptz not null
);
create index gateway_held_recipient_idx on gateway_held (recipient, created_at desc);
comment on table gateway_held is 'the gateway''s held deposits: transfers it noted and has not accepted, amounts in base units of 10 decimals';

-- The walk of the updates reads the new template too: it starts again from the first offset, so that held deposits made before this migration are read.
delete from gateway_offers;
delete from gateway_payouts;
delete from gateway_receipts;
delete from meta where key in ('status_participant', 'status_offset');
