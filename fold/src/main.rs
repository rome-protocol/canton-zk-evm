// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! `zk-fold`: the reference's values from the command line (`SPEC.md` section 11).

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match zk_fold::cli::run(zk_fold::family::FIXED, &args, &mut std::io::stdin()) {
        Ok(out) => {
            print!("{out}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
