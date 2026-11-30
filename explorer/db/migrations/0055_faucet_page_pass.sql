-- The page pass: a one-time pass the Faucet page is given when it opens, which a claim must carry. A used pass is kept here until it is past its time, so no instance and no restart takes it twice.
-- The refusal log gets its own reason.
create table faucet_page_passes (
  pass text primary key,
  expires_at timestamptz not null
);
create index faucet_page_passes_expires_at_idx on faucet_page_passes (expires_at);
comment on table faucet_page_passes is 'one-time page passes that were used, by the random part of the pass; a row is removed once the pass is too old to be accepted anyway';
alter table faucet_refusals drop constraint faucet_refusals_reason_check;
alter table faucet_refusals add constraint faucet_refusals_reason_check check (reason in ('address', 'ip', 'hour', 'captcha', 'once', 'network-blocked', 'network-hour', 'visit'));
comment on column faucet_refusals.reason is 'address: the same address within its window. once: the address already got its coins from the faucet (once-per-address is on). ip: the same network address within its window. hour: the hourly cap for everyone. captcha: the human check failed. network-blocked: the request came from a blocked network. network-hour: the request came from a network that had its share of the hour. visit: the claim did not come from a visit to the page, because it had no valid page pass';
