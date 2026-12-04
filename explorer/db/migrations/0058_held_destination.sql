-- Where a held deposit is going, read from its label when the walk reads the HeldDeposit: the address of a route label `r1:<network>:0x<address>:<most fee>:<nonce>` (a plain address memo is held for the router, so the
-- user's address is only in the label) or the holder of a holder label `h1:0x<holder>:<nonce>`. Null where the label is neither, or does not parse: it is never guessed. The label itself is not kept. Additive: a row
-- kept before this has null until the status walk reads its HeldDeposit again (a walk from the first offset: a change of the participant or of the held setting, or a cursor set back).
alter table gateway_held add column destination bytea;
create index gateway_held_destination_idx on gateway_held (destination, created_at desc);
comment on column gateway_held.destination is 'the EVM address the held deposit is going to, from its label (r1: the route''s address, h1: the holder); null when the label does not say';
