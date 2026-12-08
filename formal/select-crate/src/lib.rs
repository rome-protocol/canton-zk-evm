// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! `sidecar/src/select.rs`, the file the sidecar compiles as its module `select`, as a crate of its
//! own: Charon translates a crate, and the sidecar's other dependencies are not part of what is proved.
//! This crate has no code of its own and is never built into anything.
#![no_std]
#![forbid(unsafe_code)]

#[path = "../../../sidecar/src/select.rs"]
pub mod select;
