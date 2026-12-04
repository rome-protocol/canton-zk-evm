-- A block that was undone because a held deposit in it was taken back by its sender is not a fault of the chain: the soft-confirmation row counts it apart from the undone blocks it
-- counts as unplanned. The builder's last line of such an attempt names the held-deposit transactions that were taken back (`held_taken_back`), and the line of a block that was cancelled
-- because an earlier one did not commit names that earlier attempt (`depends_on`).
alter table block_attempts
  add column held_taken_back boolean not null default false,
  add column depends_on_seq integer;
comment on column block_attempts.held_taken_back is 'the builder said a held deposit in the block was taken back, which is why the block did not commit';
comment on column block_attempts.depends_on_seq is 'for a cancelled attempt: the attempt (of the same run) of the earlier block whose failure cancelled it';

-- The attempts already kept were written before the builder said it. A block that was proven and then dropped before the Advance (no submit), and whose rebuild, the next attempt for the
-- same number, left one of its transactions out for a held deposit whose transfer is not active, was dropped for that deposit.
update block_attempts a set held_taken_back = true
 where a.outcome = 'failed' and a.tx_count > 0 and a.block_hash is not null and a.proof_outcome = 'ok' and a.submitted_at is null
   and exists (
     select 1
       from attempt_transactions t
       join block_attempts n on n.run_id = a.run_id and n.number = a.number
                            and n.attempt_seq = (select min(m.attempt_seq) from block_attempts m where m.run_id = a.run_id and m.number = a.number and m.attempt_seq > a.attempt_seq)
       join attempt_transactions o on o.attempt_id = n.attempt_id and o.tx_hash = t.tx_hash
      where t.attempt_id = a.attempt_id and t.left_out_reason is null
        and o.left_out_reason like 'the held deposit''s transfer % is not active, or not visible to the builder');

-- A block cancelled in the same run, cut while such an attempt was in flight and cancelled when it failed, was cancelled by it.
update block_attempts c set depends_on_seq = (
    select max(a.attempt_seq) from block_attempts a
     where a.run_id = c.run_id and a.held_taken_back and a.attempt_seq < c.attempt_seq and a.cut_at < c.cut_at
       and a.answered_at >= c.cut_at and a.answered_at < c.cut_at + interval '30 minutes')
 where c.outcome = 'cancelled' and c.depends_on_seq is null
   and exists (select 1 from block_attempts a where a.run_id = c.run_id and a.held_taken_back and a.attempt_seq < c.attempt_seq);
