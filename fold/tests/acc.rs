// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The layout, the accumulator, the circuit's two templates, the verifier's check and the order of
//! the folds (`SPEC.md` sections 2 to 10). The checks that hash run over the fold's family,
//! BLAKE3, and over a stand-in (`common`), so the structure holds for any hash.

mod common;

use common::*;
use zk_fold::*;

#[test]
fn a_leaf_carries_0x20_then_its_hash_little_endian_then_zeros() {
    let h: [u8; 32] = core::array::from_fn(|i| i as u8 + 1);
    let s = leaf_slots(&h);
    assert_eq!(s[0], 0x20 | 1 << 8 | 2 << 16 | 3 << 24);
    assert_eq!(s[1], 4 | 5 << 8 | 6 << 16 | 7 << 24);
    assert_eq!(s[7], 28 | 29 << 8 | 30 << 16 | 31 << 24);
    assert_eq!(s[8], 32);
    assert!(s[9..].iter().all(|&x| x == 0));
    assert!(s.iter().all(|&x| x <= u64::from(u32::MAX)));
}

#[test]
fn every_byte_of_the_hash_reaches_the_slots() {
    let base = [0u8; 32];
    for at in 0..32 {
        let mut h = base;
        h[at] = 0x80;
        assert_ne!(leaf_slots(&h), leaf_slots(&base), "byte {at}");
    }
}

#[test]
fn a_key_is_four_big_endian_words_below_p() {
    let mut bytes = [0u8; 32];
    for (i, w) in PVK.iter().enumerate() {
        bytes[8 * i..8 * i + 8].copy_from_slice(&w.to_be_bytes());
    }
    assert_eq!(key_words(&bytes), Some(PVK));
    assert_eq!(key_bytes(&PVK), bytes);
    for at in 0..4 {
        let mut b = bytes;
        b[8 * at..8 * at + 8].copy_from_slice(&P.to_be_bytes());
        assert_eq!(key_words(&b), None, "word {at} = p");
        b[8 * at..8 * at + 8].copy_from_slice(&(P - 1).to_be_bytes());
        assert!(key_words(&b).is_some(), "word {at} = p - 1");
    }
}

/// Outputs made by hand, for the checks that hash nothing.
fn made(acc_in: u64, acc_out: u64, count: u64) -> Outputs {
    outputs(&[acc_in; 4], &[acc_out; 4], count, &PVK, &ROOT)
}

#[test]
fn a_fold_joins_two_consecutive_proofs_without_hashing() {
    let a = made(10, 20, 3);
    let b = made(20, 30, 4);
    assert_eq!(aggregate(&a, &b), Ok(made(10, 30, 7)));
    let out = aggregate(&a, &b).unwrap();
    assert!(out[N_PUBLICS_AGG..].iter().all(|&x| x == 0));
    // The count is a field element.
    let wrap = aggregate(&made(1, 2, P - 1), &made(2, 3, 2)).unwrap();
    assert_eq!(wrap[COUNT], 1);
}

#[test]
fn a_fold_refuses_proofs_that_are_not_consecutive_or_have_other_keys() {
    let a = made(10, 20, 3);
    assert_eq!(
        aggregate(&a, &made(21, 30, 1)),
        Err(Refusal::NotConsecutive)
    );
    assert_eq!(
        aggregate(&made(20, 30, 1), &a),
        Err(Refusal::NotConsecutive)
    );
    for at in 0..4 {
        let mut b = made(20, 30, 1);
        b[ACC_IN.start + at] ^= 1;
        assert_eq!(
            aggregate(&a, &b),
            Err(Refusal::NotConsecutive),
            "accIn word {at}"
        );
        let mut b = made(20, 30, 1);
        b[PROGRAM_VK.start + at] ^= 1;
        assert_eq!(
            aggregate(&a, &b),
            Err(Refusal::OtherKeys),
            "programVK word {at}"
        );
        let mut b = made(20, 30, 1);
        b[ROOT_C.start + at] ^= 1;
        assert_eq!(
            aggregate(&a, &b),
            Err(Refusal::OtherKeys),
            "rootC word {at}"
        );
    }
}

#[test]
fn every_plan_folds_each_operand_once_in_order_and_ends_with_the_window() {
    for shape in [Shape::Chain, Shape::Balanced] {
        assert_eq!(plan(shape, 0), None);
        assert_eq!(plan(shape, 1), None);
        for n in 2..=70 {
            let folds = plan(shape, n).unwrap();
            assert_eq!(folds.len(), n - 1, "{shape:?} {n}");
            let mut used_leaves = vec![false; n + 1];
            let mut used_folds = vec![false; n];
            let range = |o: Operand, folds: &[Fold]| match o {
                Operand::Leaf(i) => (i, i),
                Operand::Fold(k) => (folds[k - 1].first, folds[k - 1].last),
            };
            for (k, f) in folds.iter().enumerate() {
                for o in [f.a, f.b] {
                    match o {
                        Operand::Leaf(i) => {
                            assert!(!used_leaves[i], "{shape:?} {n}: leaf {i} twice");
                            used_leaves[i] = true;
                        }
                        Operand::Fold(j) => {
                            assert!(j <= k, "{shape:?} {n}: fold {} uses fold {j}", k + 1);
                            assert!(!used_folds[j], "{shape:?} {n}: fold {j} twice");
                            used_folds[j] = true;
                        }
                    }
                }
                let (a, b) = (range(f.a, &folds), range(f.b, &folds));
                assert_eq!(
                    a.1 + 1,
                    b.0,
                    "{shape:?} {n}: fold {} is not consecutive",
                    k + 1
                );
                assert_eq!((f.first, f.last), (a.0, b.1));
            }
            assert!(
                used_leaves[1..].iter().all(|&u| u),
                "{shape:?} {n}: a leaf is left out"
            );
            assert_eq!((folds[n - 2].first, folds[n - 2].last), (1, n));
        }
    }
}

/// The tree shape ZisK's recursion analysis requires (`SPEC.md` section 10): every fold has two
/// children, each a leaf of the window or an earlier fold, and each covering at least one leaf.
#[test]
fn every_fold_has_two_non_null_children() {
    for shape in [Shape::Chain, Shape::Balanced] {
        for n in (2..=70).chain([600, 2400]) {
            let folds = plan(shape, n).unwrap();
            for (k, f) in folds.iter().enumerate() {
                let leaves = |o: Operand| match o {
                    Operand::Leaf(i) => {
                        assert!((1..=n).contains(&i), "{shape:?} {n}: leaf {i}");
                        1
                    }
                    Operand::Fold(j) => {
                        assert!((1..=k).contains(&j), "{shape:?} {n}: fold {j}");
                        let g = folds[j - 1];
                        assert!(g.first <= g.last, "{shape:?} {n}: fold {j} is empty");
                        g.last - g.first + 1
                    }
                };
                assert_ne!(f.a, f.b, "{shape:?} {n}: fold {} folds one operand", k + 1);
                let (a, b) = (leaves(f.a), leaves(f.b));
                assert!(a >= 1 && b >= 1, "{shape:?} {n}: fold {}", k + 1);
                assert_eq!(f.last - f.first + 1, a + b, "{shape:?} {n}: fold {}", k + 1);
            }
        }
    }
}

#[test]
fn the_chain_folds_each_block_in_and_the_balanced_tree_is_shallow() {
    let chain = plan(Shape::Chain, 4).unwrap();
    let expect = [
        (Operand::Leaf(1), Operand::Leaf(2)),
        (Operand::Fold(1), Operand::Leaf(3)),
        (Operand::Fold(2), Operand::Leaf(4)),
    ];
    assert_eq!(chain.iter().map(|f| (f.a, f.b)).collect::<Vec<_>>(), expect);
    let balanced = plan(Shape::Balanced, 5).unwrap();
    let expect = [
        (Operand::Leaf(1), Operand::Leaf(2)),
        (Operand::Leaf(3), Operand::Leaf(4)),
        (Operand::Fold(1), Operand::Fold(2)),
        (Operand::Fold(3), Operand::Leaf(5)),
    ];
    assert_eq!(
        balanced.iter().map(|f| (f.a, f.b)).collect::<Vec<_>>(),
        expect
    );
    fn depth(folds: &[Fold], o: Operand) -> usize {
        match o {
            Operand::Leaf(_) => 0,
            Operand::Fold(k) => 1 + depth(folds, folds[k - 1].a).max(depth(folds, folds[k - 1].b)),
        }
    }
    for n in [2usize, 3, 8, 9, 600, 2400] {
        let folds = plan(Shape::Balanced, n).unwrap();
        let log2 = usize::BITS as usize - (n - 1).leading_zeros() as usize;
        assert_eq!(depth(&folds, Operand::Fold(n - 1)), log2, "{n}");
    }
}

#[test]
fn a_leaf_s_free_inputs_are_the_accumulator_before_it_and_a_fold_s_are_zeros() {
    let acc: Vec<Words> = (0..5u64).map(|i| [i, i + 1, i + 2, i + 3]).collect();
    assert_eq!(free_inputs(&acc, Operand::Leaf(1)), acc[0]);
    assert_eq!(free_inputs(&acc, Operand::Leaf(4)), acc[3]);
    assert_eq!(free_inputs(&acc, Operand::Fold(2)), [0; 4]);
}

#[test]
fn the_refusals_have_their_texts() {
    assert_eq!(
        Refusal::TooFewLeaves.to_string(),
        "a window holds at least two blocks"
    );
    assert_eq!(
        Refusal::OtherBlocks.to_string(),
        "the folded proof is not the fold of these block hashes"
    );
}

/// Every check that hashes, for one family.
macro_rules! suite {
    ($name:ident, $family:expr) => {
        mod $name {
            use super::*;

            fn f() -> &'static dyn Family {
                &$family
            }

            fn norm(hs: &[[u8; 32]], acc: &[Words], i: usize) -> Outputs {
                normalize(f(), &leaf_slots(&hs[i - 1]), &acc[i - 1], &PVK, &ROOT)
            }

            /// The outputs of every binary tree of folds over leaves `lo` to `hi`.
            fn trees(hs: &[[u8; 32]], acc: &[Words], lo: usize, hi: usize) -> Vec<Outputs> {
                if lo == hi {
                    return vec![norm(hs, acc, lo)];
                }
                let mut out = Vec::new();
                for mid in lo..hi {
                    for a in trees(hs, acc, lo, mid) {
                        for b in trees(hs, acc, mid + 1, hi) {
                            out.push(aggregate(&a, &b).expect("consecutive leaves fold"));
                        }
                    }
                }
                out
            }

            /// The folds of a plan, each operand given the free inputs `free_inputs` names.
            fn run(shape: Shape, hs: &[[u8; 32]]) -> Vec<Outputs> {
                let acc = prefixes(f(), hs);
                let mut done: Vec<Outputs> = Vec::new();
                for fold in plan(shape, hs.len()).unwrap() {
                    let operand = |o: Operand, done: &[Outputs]| match o {
                        Operand::Leaf(i) => {
                            let free = free_inputs(&acc, o);
                            normalize(f(), &leaf_slots(&hs[i - 1]), &free, &PVK, &ROOT)
                        }
                        Operand::Fold(k) => done[k - 1],
                    };
                    let (a, b) = (operand(fold.a, &done), operand(fold.b, &done));
                    done.push(aggregate(&a, &b).expect("a planned fold folds"));
                }
                done
            }

            #[test]
            fn the_accumulator_is_a_chain_of_steps_from_zero() {
                let hs = window(5);
                let acc = prefixes(f(), &hs);
                assert_eq!(acc.len(), 6);
                assert_eq!(acc[0], ACC_0);
                for i in 1..=5 {
                    let slots = leaf_slots(&hs[i - 1]);
                    assert_eq!(acc[i], step(f(), &acc[i - 1], &slots));
                    let mut input = acc[i - 1].to_vec();
                    input.extend_from_slice(&slots);
                    assert_eq!(input.len(), STEP_INPUT);
                    assert_eq!(acc[i], f().linear_hash(&input));
                    assert!(acc[i].iter().all(|&x| x < P));
                }
                assert_eq!(accumulator(f(), &hs), acc[5]);
            }

            #[test]
            fn a_window_of_2_of_600_and_of_the_cap() {
                for n in [2, 600, 2400] {
                    let hs = window(n);
                    let out = window_outputs(f(), &hs, &PVK, &ROOT).unwrap();
                    assert_eq!(out[ACC_IN], ACC_0, "{n}");
                    assert_eq!(out[ACC_OUT], accumulator(f(), &hs), "{n}");
                    assert_eq!(out[COUNT], n as u64, "{n}");
                    assert_eq!(out[PROGRAM_VK], PVK, "{n}");
                    assert_eq!(out[ROOT_C], ROOT, "{n}");
                    assert!(out[N_PUBLICS_AGG..].iter().all(|&x| x == 0), "{n}");
                    assert_eq!(check_window(f(), &out, &hs, &PVK, &ROOT), Ok(()), "{n}");
                }
                assert_eq!(window_outputs(f(), &[], &PVK, &ROOT), None);
                assert_eq!(window_outputs(f(), &window(1), &PVK, &ROOT), None);
            }

            #[test]
            fn a_changed_hash_anywhere_changes_the_accumulator() {
                let hs = window(8);
                let acc = accumulator(f(), &hs);
                for at in 0..8 {
                    for byte in 0..32 {
                        let mut changed = hs.clone();
                        changed[at][byte] ^= 1;
                        assert_ne!(accumulator(f(), &changed), acc, "leaf {at}, byte {byte}");
                    }
                }
                let hs = window(600);
                let acc = accumulator(f(), &hs);
                for at in [0, 299, 599] {
                    for byte in [0, 31] {
                        let mut changed = hs.clone();
                        changed[at][byte] ^= 0x80;
                        assert_ne!(accumulator(f(), &changed), acc, "leaf {at}, byte {byte}");
                    }
                }
            }

            #[test]
            fn order_and_length_change_the_accumulator() {
                let hs = window(600);
                let acc = accumulator(f(), &hs);
                let mut swapped = hs.clone();
                swapped.swap(299, 300);
                assert_ne!(accumulator(f(), &swapped), acc);
                assert_ne!(accumulator(f(), &hs[..599]), acc);
                let mut longer = hs.clone();
                longer.push(leaf(601));
                assert_ne!(accumulator(f(), &longer), acc);
            }

            #[test]
            fn every_tree_of_folds_gives_the_window_s_outputs() {
                for n in 2..=6 {
                    let hs = window(n);
                    let acc = prefixes(f(), &hs);
                    let expect = window_outputs(f(), &hs, &PVK, &ROOT).unwrap();
                    let all = trees(&hs, &acc, 1, n);
                    assert!(!all.is_empty());
                    assert!(all.iter().all(|o| *o == expect), "{n}");
                }
            }

            #[test]
            fn both_plans_give_the_window_s_outputs_and_each_fold_its_range_s() {
                for n in [2, 3, 5, 8, 64] {
                    let hs = window(n);
                    let acc = prefixes(f(), &hs);
                    let expect = window_outputs(f(), &hs, &PVK, &ROOT).unwrap();
                    for shape in [Shape::Chain, Shape::Balanced] {
                        let done = run(shape, &hs);
                        assert_eq!(*done.last().unwrap(), expect, "{shape:?} {n}");
                        for (fold, out) in plan(shape, n).unwrap().iter().zip(&done) {
                            let (a, b) = (fold.first, fold.last);
                            let range =
                                outputs(&acc[a - 1], &acc[b], (b - a + 1) as u64, &PVK, &ROOT);
                            assert_eq!(*out, range, "{shape:?} {n}: leaves {a} to {b}");
                        }
                    }
                }
            }

            #[test]
            fn in_a_chain_every_free_input_is_the_start_or_the_left_operand_s_end() {
                let hs = window(9);
                let acc = prefixes(f(), &hs);
                let done = run(Shape::Chain, &hs);
                for (k, fold) in plan(Shape::Chain, 9).unwrap().iter().enumerate() {
                    let left_end: Words = match fold.a {
                        Operand::Leaf(1) => step(f(), &ACC_0, &leaf_slots(&hs[0])),
                        Operand::Fold(j) => done[j - 1][ACC_OUT].try_into().unwrap(),
                        Operand::Leaf(i) => panic!("leaf {i} on the left of fold {}", k + 1),
                    };
                    assert_eq!(free_inputs(&acc, fold.b), left_end, "fold {}", k + 1);
                    if fold.a == Operand::Leaf(1) {
                        assert_eq!(free_inputs(&acc, fold.a), ACC_0);
                    }
                }
            }

            #[test]
            fn a_leaf_given_the_wrong_free_input_does_not_join() {
                let hs = window(3);
                let acc = prefixes(f(), &hs);
                let a = norm(&hs, &acc, 1);
                let wrong = normalize(f(), &leaf_slots(&hs[1]), &ACC_0, &PVK, &ROOT);
                assert_eq!(aggregate(&a, &wrong), Err(Refusal::NotConsecutive));
                let skipped = norm(&hs, &acc, 3);
                assert_eq!(aggregate(&a, &skipped), Err(Refusal::NotConsecutive));
            }

            #[test]
            fn the_check_takes_the_fold_of_the_window_and_nothing_else() {
                let hs = window(8);
                let good = window_outputs(f(), &hs, &PVK, &ROOT).unwrap();
                let check = |o: &Outputs, hs: &[[u8; 32]]| check_window(f(), o, hs, &PVK, &ROOT);
                assert_eq!(check(&good, &hs[..]), Ok(()));
                assert_eq!(check(&good, &hs[..1]), Err(Refusal::TooFewLeaves));
                assert_eq!(check(&good, &hs[..0]), Err(Refusal::TooFewLeaves));
                assert_eq!(check(&good, &hs[..7]), Err(Refusal::OtherCount));
                let mut more = hs.clone();
                more.push(leaf(9));
                assert_eq!(check(&good, &more[..]), Err(Refusal::OtherCount));
                for at in [0, 3, 4, 7] {
                    let mut changed = hs.clone();
                    changed[at][17] ^= 1;
                    assert_eq!(
                        check(&good, &changed[..]),
                        Err(Refusal::OtherBlocks),
                        "leaf {at}"
                    );
                }
                let mut swapped = hs.clone();
                swapped.swap(3, 4);
                assert_eq!(check(&good, &swapped[..]), Err(Refusal::OtherBlocks));
                for (at, why) in [
                    (ACC_IN.start, Refusal::NotFromStart),
                    (ACC_OUT.start + 3, Refusal::OtherBlocks),
                    (COUNT, Refusal::OtherCount),
                    (PROGRAM_VK.start + 1, Refusal::OtherKeys),
                    (ROOT_C.start + 2, Refusal::OtherKeys),
                    (N_PUBLICS_AGG, Refusal::OutsideLayout),
                    (63, Refusal::OutsideLayout),
                ] {
                    let mut bad = good;
                    bad[at] = (bad[at] + 1) % P;
                    assert_eq!(check(&bad, &hs[..]), Err(why), "slot {at}");
                }
                let mut other = PVK;
                other[0] ^= 1;
                assert_eq!(
                    check_window(f(), &good, &hs, &other, &ROOT),
                    Err(Refusal::OtherKeys)
                );
                assert_eq!(
                    check_window(f(), &good, &hs, &PVK, &other),
                    Err(Refusal::OtherKeys)
                );
            }

            #[test]
            fn a_fold_in_another_order_or_from_another_start_is_refused() {
                let hs = window(3);
                // Leaves 2 then 1, the first from the start: a fold of the window [2, 1].
                let acc21 = prefixes(f(), &[hs[1], hs[0]]);
                let a = normalize(f(), &leaf_slots(&hs[1]), &acc21[0], &PVK, &ROOT);
                let b = normalize(f(), &leaf_slots(&hs[0]), &acc21[1], &PVK, &ROOT);
                let back = aggregate(&a, &b).unwrap();
                let check = |o: &Outputs, hs: &[[u8; 32]]| check_window(f(), o, hs, &PVK, &ROOT);
                assert_eq!(check(&back, &[hs[1], hs[0]][..]), Ok(()));
                assert_eq!(check(&back, &hs[..2]), Err(Refusal::OtherBlocks));
                // Leaves 2 and 3 of the window, from the accumulator after leaf 1.
                let acc = prefixes(f(), &hs);
                let tail = aggregate(&norm(&hs, &acc, 2), &norm(&hs, &acc, 3)).unwrap();
                // It ends at the window's accumulator, so only its start and count refuse it.
                assert_eq!(&tail[ACC_OUT], &acc[3][..]);
                assert_eq!(check(&tail, &hs[1..]), Err(Refusal::NotFromStart));
                assert_eq!(check(&tail, &hs[..]), Err(Refusal::OtherCount));
            }

            #[test]
            fn normalize_takes_any_publics_a_fold_s_included() {
                let hs = window(5);
                let fold = window_outputs(f(), &hs, &PVK, &ROOT).unwrap();
                let n = normalize(f(), &fold, &[1, 2, 3, 4], &PVK, &ROOT);
                assert_eq!(n[COUNT], 1);
                let big: Outputs = core::array::from_fn(|i| P - 1 - i as u64);
                let n = normalize(f(), &big, &[P - 1; 4], &PVK, &ROOT);
                assert!(n.iter().all(|&x| x < P));
                let h = leaf(1);
                let x = [5, 6, 7, 8];
                let n = normalize(f(), &leaf_slots(&h), &x, &PVK, &ROOT);
                assert_eq!(
                    n,
                    outputs(&x, &step(f(), &x, &leaf_slots(&h)), 1, &PVK, &ROOT)
                );
            }

            #[test]
            fn a_value_and_the_same_value_plus_p_are_one_element() {
                let hs = window(2);
                let mut good = window_outputs(f(), &hs, &PVK, &ROOT).unwrap();
                assert_eq!(
                    step(f(), &[P, 0, 0, 0], &leaf_slots(&hs[0])),
                    step(f(), &ACC_0, &leaf_slots(&hs[0]))
                );
                good[ACC_IN.start] = P;
                assert_eq!(check_window(f(), &good, &hs, &PVK, &ROOT), Ok(()));
            }
        }
    };
}

suite!(stand_in, StandIn);
suite!(blake3, zk_fold::family::Blake3);
