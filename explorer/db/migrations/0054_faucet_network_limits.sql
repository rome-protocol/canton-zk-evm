-- The limits by network. A plain request keeps the AS number its client's address belongs to (null when no limit by network is on, or the address has none), so the per-network
-- count for the last hour is the same after a restart and across instances. The refusal log gets the two reasons.
alter table faucet_requests add column asn bigint;
create index faucet_requests_asn_requested_at_idx on faucet_requests (asn, requested_at desc) where asn is not null;
comment on column faucet_requests.asn is 'the AS number the request came from, kept for the per-network hourly count; null when none is known';
alter table faucet_refusals drop constraint faucet_refusals_reason_check;
alter table faucet_refusals add constraint faucet_refusals_reason_check check (reason in ('address', 'ip', 'hour', 'captcha', 'once', 'network-blocked', 'network-hour'));
comment on column faucet_refusals.reason is 'address: the same address within its window. once: the address already got its coins from the faucet (once-per-address is on). ip: the same network address within its window. hour: the hourly cap for everyone. captcha: the human check failed. network-blocked: the request came from a blocked network. network-hour: the request came from a network that had its share of the hour';
