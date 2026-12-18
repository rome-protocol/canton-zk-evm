// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The leanSPHINCS (160-bit) signer, for a browser or Node.
//!
//! `lean_sphincs` does all of the scheme's work; this crate gives its key generation, signing and verification a plain C
//! interface, so the build needs only Rust's `wasm32-unknown-unknown` target (no wasm-bindgen). It adds no hash and no
//! randomness (the scheme's signing is deterministic) and keeps no global: a key is the handle `keygen` returns, which holds the
//! whole expanded key (41,244 bytes: the kept top tree, its surrogates and root, and the three seeds) in the module's memory, and its whole secret is the 32-byte seed it was made from.
//!
//! The caller copies its input into the module's memory with `alloc`, calls the function, reads its output from the memory,
//! and gives each buffer back with `dealloc`. Every length is fixed: seed 32, public key 40, message 40, signature 6,772 bytes.

use lean_sphincs::{
    LeanSphincsExpandedSecretKey, LeanSphincsPublicKey, LeanSphincsSignature, Message, SecretKey,
    PUB_KEY_SIZE, SIGNATURE_LIMIT, SIG_SIZE,
};

/// Room for `len` bytes of the caller's input or output. Give it back with `dealloc`, with the same `len`.
#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut buf = Vec::<u8>::with_capacity(len);
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr
}

/// Gives back what `alloc(len)` returned.
///
/// # Safety
/// `ptr` must come from `alloc(len)` and must not be used again.
#[no_mangle]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    drop(Vec::from_raw_parts(ptr, 0, len));
}

/// The key of the 32-byte `seed`: writes its 40-byte public key to `pk_out` and returns the key's handle, which `sign` takes and
/// `free_key` gives back.
///
/// # Safety
/// `seed` must point to 32 readable bytes and `pk_out` to 40 writable bytes.
#[no_mangle]
pub unsafe extern "C" fn keygen(
    seed: *const u8,
    pk_out: *mut u8,
) -> *mut LeanSphincsExpandedSecretKey {
    let key = Box::new(LeanSphincsExpandedSecretKey::new(
        &*(seed as *const SecretKey),
    ));
    std::ptr::copy_nonoverlapping(key.public_key().to_bytes().as_ptr(), pk_out, PUB_KEY_SIZE);
    Box::into_raw(key)
}

/// Signs the 40-byte `msg` as it is given and writes the 6,772-byte signature to `sig_out`. The key does not change: signing is
/// deterministic, and the same message gives the same signature.
///
/// # Safety
/// `key` must come from `keygen` and not have been given to `free_key`, `msg` must point to 40 readable bytes and `sig_out` to
/// 6,772 writable bytes.
#[no_mangle]
pub unsafe extern "C" fn sign(
    key: *const LeanSphincsExpandedSecretKey,
    msg: *const u8,
    sig_out: *mut u8,
) {
    let signature = (*key).sign(&*(msg as *const Message)).to_bytes();
    std::ptr::copy_nonoverlapping(signature.as_ptr(), sig_out, SIG_SIZE);
}

/// 1 when the signature signs the message under the public key, else 0.
///
/// # Safety
/// `pk` must point to 40 readable bytes, `msg` to 40 and `sig` to 6,772.
#[no_mangle]
pub unsafe extern "C" fn verify(pk: *const u8, msg: *const u8, sig: *const u8) -> u32 {
    let pk = LeanSphincsPublicKey::from_bytes(&*(pk as *const [u8; PUB_KEY_SIZE]));
    let signature = LeanSphincsSignature::from_bytes(&*(sig as *const [u8; SIG_SIZE]));
    u32::from(lean_sphincs::verify(
        &pk,
        &*(msg as *const Message),
        &signature,
    ))
}

/// Drops the key, and `lean_sphincs` wipes its seed (best effort).
///
/// # Safety
/// `key` must come from `keygen` and must not be used again.
#[no_mangle]
pub unsafe extern "C" fn free_key(key: *mut LeanSphincsExpandedSecretKey) {
    drop(Box::from_raw(key));
}

/// The most signing requests a key may take (`lean_sphincs::SIGNATURE_LIMIT`). It counts requests, so a repeat counts; the module
/// does not count them.
#[no_mangle]
pub extern "C" fn signature_limit() -> u64 {
    SIGNATURE_LIMIT
}
