// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Prints this chain's rules hash.
fn main() {
    // A build from a genesis with a bad `ostiaMlDsa` would make a guest that stops on every block: stop here instead.
    if let Err(e) = cze_rules::mldsa_schedule(&cze_rules::chain_config()) {
        eprintln!("{e}");
        std::process::exit(1);
    }
    // The same for `ostiaSlhDsa`.
    if let Err(e) = cze_rules::slhdsa_settings(&cze_rules::chain_config()) {
        eprintln!("{e}");
        std::process::exit(1);
    }
    // The same for `ostiaFrames`.
    if let Err(e) = cze_rules::frames_settings(&cze_rules::chain_config()) {
        eprintln!("{e}");
        std::process::exit(1);
    }
    println!("{}", cze_rules::to_hex(&cze_rules::rules_hash(&cze_rules::chain_config())));
}
