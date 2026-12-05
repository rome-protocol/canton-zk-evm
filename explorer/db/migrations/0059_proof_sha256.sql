-- A block proven with the plain STARK has no proof bytes in its record: the record names the proof by its SHA-256 and the proof is fetched by that hash. The hash is kept
-- with the record's other data, as the 32 bytes of the 64 hex digits the record holds. A block with a PLONK proof has null here, as every block kept before this has, and keeps its
-- row in `proofs`; a STARK block has no row in `proofs`. Additive: no existing column or row changes.
alter table block_records add column proof_sha256 bytea check (length(proof_sha256) = 32);
comment on column block_records.proof_sha256 is 'the SHA-256 of the block''s STARK proof, as the record holds it; null for a block with a PLONK proof (its bytes are in proofs)';
