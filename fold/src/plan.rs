// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The order of the folds of a window and the free inputs of each (`SPEC.md` section 10).

use core::fmt;

use crate::{Words, MIN_LEAVES};

/// The shape of the tree of folds over a window. Both give the same outputs (`SPEC.md` 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Each block folded in as it comes: (1, 2), then (that, 3), and so on.
    Chain,
    /// Neighbours paired level by level, an odd last one carried up.
    Balanced,
}

impl Shape {
    /// The shape named `chain` or `balanced`.
    pub fn parse(name: &str) -> Option<Shape> {
        match name {
            "chain" => Some(Shape::Chain),
            "balanced" => Some(Shape::Balanced),
            _ => None,
        }
    }
}

/// An operand of a fold: the window's leaf `i` or the plan's fold `k`, both counted from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operand {
    Leaf(usize),
    Fold(usize),
}

impl fmt::Display for Operand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Operand::Leaf(i) => write!(f, "leaf:{i}"),
            Operand::Fold(k) => write!(f, "fold:{k}"),
        }
    }
}

/// One fold of a plan: `a` then `b`, covering the window's leaves `first` to `last`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fold {
    pub a: Operand,
    pub b: Operand,
    pub first: usize,
    pub last: usize,
}

/// The folds of a window of `count` leaves, in an order in which each fold's operands exist
/// before it: `count - 1` folds, the last covering every leaf. `None` below two leaves.
pub fn plan(shape: Shape, count: usize) -> Option<Vec<Fold>> {
    if count < MIN_LEAVES {
        return None;
    }
    let mut level: Vec<(Operand, usize, usize)> =
        (1..=count).map(|i| (Operand::Leaf(i), i, i)).collect();
    let mut folds = Vec::with_capacity(count - 1);
    let join = |folds: &mut Vec<Fold>, a: (Operand, usize, usize), b: (Operand, usize, usize)| {
        folds.push(Fold {
            a: a.0,
            b: b.0,
            first: a.1,
            last: b.2,
        });
        (Operand::Fold(folds.len()), a.1, b.2)
    };
    match shape {
        Shape::Chain => {
            let mut acc = level[0];
            for &leaf in &level[1..] {
                acc = join(&mut folds, acc, leaf);
            }
        }
        Shape::Balanced => {
            while level.len() > 1 {
                let mut next = Vec::with_capacity(level.len().div_ceil(2));
                for pair in level.chunks(2) {
                    next.push(match pair {
                        [a, b] => join(&mut folds, *a, *b),
                        [odd] => *odd,
                        _ => unreachable!(),
                    });
                }
                level = next;
            }
        }
    }
    Some(folds)
}

/// The free inputs of an operand, given the window's accumulators `acc_0` to `acc_n`
/// ([`crate::prefixes`]): the accumulator before the leaf for a leaf, zeros for a fold, whose
/// free inputs the circuit does not use.
pub fn free_inputs(prefixes: &[Words], operand: Operand) -> Words {
    match operand {
        Operand::Leaf(i) => prefixes[i - 1],
        Operand::Fold(_) => [0; 4],
    }
}
