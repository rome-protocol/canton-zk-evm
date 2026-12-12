-- The gas a faucet payout is signed with, when it is not 21,000: a payout to a recipient that holds code (a Quantum Safe account is a contract) takes reth's estimate with a margin.
-- Null means 21,000. It is read when the request is made and kept with the ticket, so a restart or another instance signs the payout with the same gas.
alter table faucet_requests add column gas integer;
comment on column faucet_requests.gas is 'the gas the payout is signed with; null for a plain 21,000 transfer';
