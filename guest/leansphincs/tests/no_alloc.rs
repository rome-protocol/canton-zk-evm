// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// `verify` and `verify_claim` allocate nothing, over every vector. The allocator counts the calling thread's own allocations (the test harness's other threads are not counted).
mod common;
use core::cell::Cell;
use ostia_leansphincs::{claim::verify_claim, verify};
use std::alloc::{GlobalAlloc, Layout, System};

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: every call is passed to the system allocator as it is.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|n| n.set(n.get() + 1));
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.with(|n| n.set(n.get() + 1));
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

#[test]
fn verify_and_verify_claim_allocate_nothing() {
    let vectors = common::all();
    let claims: Vec<Vec<u8>> = vectors.iter().map(common::Vector::claim).collect();
    let before = ALLOCATIONS.with(Cell::get);
    let mut valid = 0;
    for (v, claim) in vectors.iter().zip(&claims) {
        valid += usize::from(verify(&v.key, &v.message, &v.signature));
        valid += usize::from(verify_claim(claim));
    }
    assert_eq!(ALLOCATIONS.with(Cell::get) - before, 0);
    assert_eq!(valid, 22, "11 valid vectors, each through both entries");
}
