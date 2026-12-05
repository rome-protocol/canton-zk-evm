// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The proof store: the cap, what is never evicted, the block index, retention, a restart, and the
//! source that `verify3` reads from.

mod common;
mod proofs_common;

use common::hex;
use proofs_common::*;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use zk_sidecar::fetch::{Fetcher, Template, Transport};
use zk_sidecar::store::{PutError, Store, StoreConfig, StoreSource, Stored};
use zk_sidecar::{http, verify3, ProofSource};

const BEARER: &[u8] = b"a-bearer-made-up-for-the-tests";

#[test]
fn a_put_is_kept_and_read_back() {
    let dir = Scratch::new();
    let (store, ..) = store_in(dir.path(), 10_000, 3600);
    let bytes = payload(100, 1);
    assert_eq!(store.put(&sha(&bytes), &bytes), Ok(Stored::New));
    assert_eq!(store.get(&sha(&bytes)), Some(bytes.clone()));
    assert_eq!(store.put(&sha(&bytes), &bytes), Ok(Stored::Held));
    assert_eq!(store.stats().held, 1);
    assert_eq!(store.stats().used, 100);
}

#[test]
fn bytes_that_do_not_hash_to_the_name_store_nothing() {
    let dir = Scratch::new();
    let (store, ..) = store_in(dir.path(), 10_000, 3600);
    let (a, b) = (payload(100, 1), payload(100, 2));
    assert_eq!(store.put(&sha(&a), &b), Err(PutError::HashMismatch));
    assert_eq!(store.put(&sha(&[]), &[]), Err(PutError::BadSize));
    let big = payload(MIB + 1, 3);
    assert_eq!(store.put(&sha(&big), &big), Err(PutError::BadSize));
    assert_eq!(store.stats().held, 0);
    assert!(!store.holds(&sha(&a)));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn an_uncovered_proof_is_never_evicted_and_a_covered_one_goes_first() {
    let dir = Scratch::new();
    let (store, now, told) = store_in(dir.path(), 250, 3600);
    let proofs: Vec<Vec<u8>> = (1..=4).map(|i| payload(100, i)).collect();
    let blocks: Vec<[u8; 32]> = (1..=4).map(|i| [i; 32]).collect();
    for (p, b) in proofs.iter().zip(&blocks).take(2) {
        assert_eq!(store.put(&sha(p), p), Ok(Stored::New));
        store.index(&sha(p), b);
    }
    // Two held, both uncovered: a third does not fit and nothing is removed.
    assert_eq!(store.put(&sha(&proofs[2]), &proofs[2]), Err(PutError::Full));
    assert!(store.holds(&sha(&proofs[0])) && store.holds(&sha(&proofs[1])));
    assert_eq!(told.lock().unwrap().len(), 1);
    assert!(told.lock().unwrap()[0].contains("full of uncovered"));
    // The first is covered by a checkpoint: the third takes its room, the second stays.
    assert_eq!(store.mark_covered(&[blocks[0]]), 1);
    assert_eq!(store.put(&sha(&proofs[2]), &proofs[2]), Ok(Stored::New));
    assert!(!store.holds(&sha(&proofs[0])));
    assert!(store.holds(&sha(&proofs[1])) && store.holds(&sha(&proofs[2])));
    // Both left are uncovered again: the fourth does not fit.
    assert_eq!(store.put(&sha(&proofs[3]), &proofs[3]), Err(PutError::Full));
    // Time passing does not make an uncovered proof removable.
    now.fetch_add(10_000_000, Ordering::SeqCst);
    assert_eq!(store.sweep(), 0);
    assert_eq!(store.stats().held, 2);
}

#[test]
fn the_oldest_covered_proofs_go_first_and_only_as_many_as_needed() {
    let dir = Scratch::new();
    let (store, now, _) = store_in(dir.path(), 300, 3600);
    let proofs: Vec<Vec<u8>> = (1..=4).map(|i| payload(100, i)).collect();
    for (i, p) in proofs.iter().take(3).enumerate() {
        store.put(&sha(p), p).unwrap();
        store.index(&sha(p), &[i as u8 + 1; 32]);
    }
    // Block 3 is covered first, then block 1: the oldest covered is the third proof.
    store.mark_covered(&[[3; 32]]);
    now.fetch_add(5, Ordering::SeqCst);
    store.mark_covered(&[[1; 32]]);
    assert_eq!(store.put(&sha(&proofs[3]), &proofs[3]), Ok(Stored::New));
    assert!(!store.holds(&sha(&proofs[2])), "the oldest covered went");
    assert!(store.holds(&sha(&proofs[0])), "the newer covered stayed");
    assert!(store.holds(&sha(&proofs[1])));
}

#[test]
fn a_proof_bigger_than_the_cap_is_refused_and_removes_nothing() {
    let dir = Scratch::new();
    let (store, ..) = store_in(dir.path(), 150, 3600);
    let a = payload(100, 1);
    store.put(&sha(&a), &a).unwrap();
    store.index(&sha(&a), &[1; 32]);
    store.mark_covered(&[[1; 32]]);
    let big = payload(200, 2);
    assert_eq!(store.put(&sha(&big), &big), Err(PutError::Full));
    assert!(
        store.holds(&sha(&a)),
        "a covered proof is not removed for a put that cannot fit"
    );
}

#[test]
fn a_covered_proof_is_removed_after_the_margin_and_not_before() {
    let dir = Scratch::new();
    let (store, now, _) = store_in(dir.path(), 10_000, 3600);
    let bytes = payload(100, 1);
    let name = hex(&sha(&bytes));
    store.put(&sha(&bytes), &bytes).unwrap();
    store.index(&sha(&bytes), &[9; 32]);
    assert_eq!(store.sweep(), 0, "not covered");
    store.mark_covered(&[[9; 32]]);
    now.fetch_add(3599, Ordering::SeqCst);
    assert_eq!(store.sweep(), 0, "inside the margin");
    assert!(dir.join(&format!("{name}.proof")).exists());
    now.fetch_add(1, Ordering::SeqCst);
    assert_eq!(store.sweep(), 1);
    assert_eq!(store.stats().held, 0);
    assert!(store.proofs_of(&[9; 32]).is_empty());
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        0,
        "the files are gone"
    );
}

#[test]
fn marking_covers_every_proof_of_a_block_and_ignores_blocks_it_does_not_know() {
    let dir = Scratch::new();
    let (store, ..) = store_in(dir.path(), 10_000, 3600);
    let (a, b) = (payload(100, 1), payload(100, 2));
    for p in [&a, &b] {
        store.put(&sha(p), p).unwrap();
        store.index(&sha(p), &[7; 32]);
    }
    assert_eq!(store.proofs_of(&[7; 32]).len(), 2);
    assert_eq!(store.mark_covered(&[[7; 32], [8; 32]]), 2);
    assert_eq!(store.mark_covered(&[[7; 32]]), 0, "already covered");
    assert_eq!(store.stats().covered, 2);
}

#[test]
fn what_is_held_its_block_and_its_cover_survive_a_restart() {
    let dir = Scratch::new();
    let (store, _, _) = store_in(dir.path(), 10_000, 3600);
    let (a, b) = (payload(100, 1), payload(100, 2));
    for (p, blk) in [(&a, [1u8; 32]), (&b, [2u8; 32])] {
        store.put(&sha(p), p).unwrap();
        store.index(&sha(p), &blk);
    }
    store.mark_covered(&[[1; 32]]);
    drop(store);
    // A put that never finished, and a record with no proof.
    std::fs::write(dir.join(&format!("{}.tmp", hex(&[3; 32]))), b"half").unwrap();
    std::fs::write(dir.join(&format!("{}.meta", hex(&[4; 32]))), b"block 00\n").unwrap();
    let (store, ..) = store_in(dir.path(), 10_000, 3600);
    assert_eq!(store.stats().held, 2);
    assert_eq!(store.stats().covered, 1);
    assert_eq!(store.stats().used, 200);
    assert_eq!(store.proofs_of(&[1; 32]), vec![sha(&a)]);
    assert_eq!(store.proofs_of(&[2; 32]), vec![sha(&b)]);
    assert_eq!(store.get(&sha(&a)), Some(a));
    let names: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.iter().all(|n| !n.ends_with(".tmp")), "{names:?}");
    assert!(!names.contains(&format!("{}.meta", hex(&[4; 32]))));
}

#[test]
fn a_file_that_no_longer_matches_its_name_is_not_served() {
    let dir = Scratch::new();
    let (store, _, told) = store_in(dir.path(), 10_000, 3600);
    let bytes = payload(100, 1);
    store.put(&sha(&bytes), &bytes).unwrap();
    std::fs::write(
        dir.join(&format!("{}.proof", hex(&sha(&bytes)))),
        payload(100, 9),
    )
    .unwrap();
    assert_eq!(store.get(&sha(&bytes)), None);
    assert!(!store.holds(&sha(&bytes)));
    assert_eq!(told.lock().unwrap().len(), 1);
}

#[test]
fn a_put_and_a_read_race_without_a_torn_read() {
    let dir = Scratch::new();
    let (store, ..) = store_in(dir.path(), 100 << 20, 3600);
    let bytes = Arc::new(payload(MIB, 5));
    let name = sha(&bytes);
    let mut handles = Vec::new();
    for _ in 0..8 {
        let (s, b) = (Arc::clone(&store), Arc::clone(&bytes));
        handles.push(std::thread::spawn(move || s.put(&name, &b).unwrap()));
        let (s, b) = (Arc::clone(&store), Arc::clone(&bytes));
        handles.push(std::thread::spawn(move || {
            for _ in 0..50 {
                if let Some(got) = s.get(&name) {
                    assert_eq!(got, *b, "a read saw part of a proof");
                }
            }
            Stored::Held
        }));
    }
    let stored: Vec<Stored> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    // Eight puts and eight readers (who return Held): exactly one put created the proof.
    assert_eq!(stored.iter().filter(|s| **s == Stored::New).count(), 1);
    assert_eq!(store.get(&name), Some((*bytes).clone()));
    assert_eq!(store.stats().held, 1);
    assert_eq!(store.stats().used, MIB as u64);
}

/// A transport that has one answer for every URL.
struct Fixed(Option<Vec<u8>>);

impl Transport for Fixed {
    fn get(&self, _: &str, _: std::time::Duration, _: usize) -> Result<Vec<u8>, String> {
        self.0.clone().ok_or_else(|| "miss".to_string())
    }
}

fn fetcher_of(bytes: Option<Vec<u8>>) -> Fetcher {
    Fetcher::new(
        vec![Template::parse("https://source.example/{sha}").unwrap()],
        std::time::Duration::from_secs(3),
        Box::new(Fixed(bytes)),
    )
}

#[test]
fn at_the_cap_with_only_uncovered_proofs_the_check_still_runs_and_an_alarm_is_raised() {
    let (b, proof, digest, line) = stand_in_of_block();
    let dir = Scratch::new();
    // Room for exactly one 96-byte proof, which is already held and uncovered.
    let (store, _, told) = store_in(dir.path(), 100, 3600);
    let other = payload(96, 1);
    store.put(&sha(&other), &other).unwrap();
    let source = StoreSource::new(Arc::clone(&store), Some(fetcher_of(Some(proof))));
    assert_eq!(verify3(&switch(b.number), &source, &line), ok_line(&b));
    assert!(!store.holds(&digest), "not stored: there was no room");
    assert!(store.holds(&sha(&other)), "the uncovered proof stayed");
    let told = told.lock().unwrap();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("full of uncovered"), "{told:?}");
}

#[test]
fn a_proof_found_at_a_source_is_kept_and_then_served_from_the_store() {
    let (b, proof, digest, line) = stand_in_of_block();
    let dir = Scratch::new();
    let (store, ..) = store_in(dir.path(), 10_000, 3600);
    let source = StoreSource::new(Arc::clone(&store), Some(fetcher_of(Some(proof.clone()))));
    assert!(store.get(&digest).is_none());
    assert_eq!(verify3(&switch(b.number), &source, &line), ok_line(&b));
    assert_eq!(store.get(&digest), Some(proof.clone()));
    // The source goes away: the store answers.
    let offline = StoreSource::new(Arc::clone(&store), Some(fetcher_of(None)));
    assert_eq!(verify3(&switch(b.number), &offline, &line), ok_line(&b));
}

#[test]
fn a_source_that_hands_over_the_wrong_bytes_is_not_believed_or_kept() {
    let (b, _, digest, line) = stand_in_of_block();
    let dir = Scratch::new();
    let (store, ..) = store_in(dir.path(), 10_000, 3600);
    let source = StoreSource::new(Arc::clone(&store), Some(fetcher_of(Some(payload(96, 7)))));
    assert_eq!(verify3(&switch(b.number), &source, &line), NOT_AVAILABLE);
    assert!(!store.holds(&digest));
    assert_eq!(store.stats().held, 0);
}

#[test]
fn no_store_hit_and_no_source_is_not_available() {
    let (b, _, _, line) = stand_in_of_block();
    let dir = Scratch::new();
    let (store, ..) = store_in(dir.path(), 10_000, 3600);
    let source = StoreSource::new(store, None);
    assert_eq!(verify3(&switch(b.number), &source, &line), NOT_AVAILABLE);
}

#[test]
fn an_ok_answer_indexes_the_block_and_a_no_answer_does_not() {
    let (b, proof, digest, line) = stand_in_of_block();
    let dir = Scratch::new();
    let (store, ..) = store_in(dir.path(), 10_000, 3600);
    store.put(&digest, &proof).unwrap();
    let source = StoreSource::new(Arc::clone(&store), None);
    let call = |cfg: &zk_sidecar::Config, line: &str| {
        http::route_with(
            cfg,
            &source,
            "POST",
            "/api/v1/external-call",
            Some("verify3"),
            line.as_bytes(),
        )
    };
    // A block before the switch is refused: the proof is not indexed.
    let (status, answer) = call(&switch(b.number + 1), &line);
    assert_eq!(status, 200);
    assert!(common::unhex(&answer).starts_with(b"no "));
    assert!(store.proofs_of(&b.hash).is_empty());
    // At the switch it is accepted, and the block hash from the answer is indexed.
    let (_, answer) = call(&switch(b.number), &line);
    assert_eq!(common::unhex(&answer), ok_line(&b).into_bytes());
    assert_eq!(store.proofs_of(&b.hash), vec![digest]);
    // A checkpoint over the block marks its proof.
    assert_eq!(store.mark_covered(&[b.hash]), 1);
}

#[test]
fn the_store_is_opened_in_a_new_folder_and_refuses_one_it_cannot_use() {
    let dir = Scratch::new();
    let nested = dir.join("a/b");
    let cfg = |p: std::path::PathBuf| StoreConfig {
        dir: p,
        cap_bytes: 1000,
        retention: std::time::Duration::from_secs(1),
    };
    assert!(Store::open(cfg(nested.clone())).is_ok());
    assert!(nested.is_dir());
    std::fs::write(dir.join("file"), b"x").unwrap();
    assert!(Store::open(cfg(dir.join("file/inside"))).is_err());
}

#[test]
fn the_store_source_hands_over_what_the_store_holds() {
    let dir = Scratch::new();
    let (store, ..) = store_in(dir.path(), 10_000, 3600);
    let bytes = payload(100, 1);
    store.put(&sha(&bytes), &bytes).unwrap();
    let source = StoreSource::new(store, None);
    assert_eq!(source.get(&sha(&bytes)), Some(bytes));
    assert_eq!(source.get(&[0; 32]), None);
}

#[test]
fn a_put_the_full_store_refused_is_still_checked_from_memory_with_no_source() {
    let (b, proof, digest, line) = stand_in_of_block();
    let dir = Scratch::new();
    let (store, _, told) = store_in(dir.path(), 100, 3600);
    let other = payload(96, 1);
    store.put(&sha(&other), &other).unwrap();
    // The builder's push only: a put listener over the store, and no source behind verify3.
    let routes = zk_sidecar::put::PutRoutes::new(Arc::clone(&store), BEARER, 60, false);
    let reply = routes.handle(
        "PUT",
        &format!("/api/v1/proof/{}", hex(&digest)),
        Some("Bearer a-bearer-made-up-for-the-tests"),
        Some(proof.len() as u64),
        &mut std::io::Cursor::new(proof.clone()),
        std::time::Instant::now(),
    );
    assert_eq!(reply.status, 507);
    assert!(!store.holds(&digest), "not on disk");
    assert!(told
        .lock()
        .unwrap()
        .iter()
        .any(|m| m.contains("full of uncovered")));
    let source = StoreSource::new(Arc::clone(&store), None);
    assert_eq!(verify3(&switch(b.number), &source, &line), ok_line(&b));
    assert!(store.holds(&sha(&other)), "the uncovered proof stayed");
}

#[test]
fn the_holding_area_is_bounded_and_lets_the_oldest_go() {
    let dir = Scratch::new();
    let (store, ..) = store_in(dir.path(), 100, 3600);
    let first = payload(96, 1);
    store.put(&sha(&first), &first).unwrap();
    let refused: Vec<Vec<u8>> = (0..=zk_sidecar::store::OVERFLOW_PROOFS as u8)
        .map(|i| payload(96, 10 + i))
        .collect();
    for p in &refused {
        assert_eq!(store.put(&sha(p), p), Err(PutError::Full));
    }
    assert!(
        store.held_over(&sha(&refused[0])).is_none(),
        "the oldest went"
    );
    assert_eq!(
        store.held_over(&sha(refused.last().unwrap())),
        refused.last().cloned()
    );
}

#[test]
fn a_read_error_keeps_the_proof_and_a_gone_file_drops_it() {
    let dir = Scratch::new();
    let (store, _, told) = store_in(dir.path(), 10_000, 3600);
    let bytes = payload(100, 1);
    let name = sha(&bytes);
    store.put(&name, &bytes).unwrap();
    let path = dir.join(&format!("{}.proof", hex(&name)));
    // A directory where the file was: reading it fails, and not with "not found".
    std::fs::rename(&path, dir.join("aside")).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert_eq!(store.get(&name), None);
    assert!(store.holds(&name), "a read error does not evict");
    assert_eq!(store.stats().used, 100);
    assert!(told
        .lock()
        .unwrap()
        .iter()
        .any(|m| m.contains("cannot read")));
    std::fs::remove_dir(&path).unwrap();
    std::fs::rename(dir.join("aside"), &path).unwrap();
    assert_eq!(store.get(&name), Some(bytes.clone()));
    // A file that is really gone is dropped.
    std::fs::remove_file(&path).unwrap();
    assert_eq!(store.get(&name), None);
    assert!(!store.holds(&name));
}

#[test]
fn a_delete_the_disk_refuses_frees_nothing_and_the_proof_stays_counted() {
    let dir = Scratch::new();
    let (store, now, told) = store_in(dir.path(), 200, 10);
    let (a, b, c) = (payload(100, 1), payload(100, 2), payload(100, 3));
    store.put(&sha(&a), &a).unwrap();
    store.put(&sha(&b), &b).unwrap();
    store.index(&sha(&a), &[1; 32]);
    assert_eq!(store.mark_covered(&[[1; 32]]), 1);
    // The first proof's file is now a directory: the disk will not delete it with `remove_file`.
    let path = dir.join(&format!("{}.proof", hex(&sha(&a))));
    std::fs::rename(&path, dir.join("aside")).unwrap();
    std::fs::create_dir(&path).unwrap();
    // A put that needs the room of the covered proof cannot have it: the delete failed, so no
    // bytes were freed, and the store does not claim room it does not have.
    assert_eq!(store.put(&sha(&c), &c), Err(PutError::Full));
    assert!(store.holds(&sha(&a)));
    assert_eq!(store.stats().used, 200);
    assert_eq!(store.stats().held, 2);
    assert!(told
        .lock()
        .unwrap()
        .iter()
        .any(|m| m.contains("cannot delete")));
    // The sweep past the margin removes nothing and does not count it as removed.
    now.fetch_add(11, Ordering::SeqCst);
    assert_eq!(store.sweep(), 0);
    assert_eq!(store.stats().used, 200);
    // Once the disk lets go, the next sweep removes it and the bytes are freed.
    std::fs::remove_dir(&path).unwrap();
    std::fs::rename(dir.join("aside"), &path).unwrap();
    assert_eq!(store.sweep(), 1);
    assert!(!store.holds(&sha(&a)));
    assert_eq!(store.stats().used, 100);
    assert_eq!(store.put(&sha(&c), &c), Ok(Stored::New));
}
