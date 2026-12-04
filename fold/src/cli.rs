// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The `zk-fold` command (`SPEC.md` section 11). The program passes it [`crate::family::FIXED`];
//! the commands that hash answer [`crate::family::HELD`] while that is `None`.

use std::io::Read;

use crate::family::HELD;
use crate::{
    free_inputs, key_words, leaf_slots, plan, prefixes, window_outputs, Family, Shape, Words,
};

pub const USAGE: &str = "usage:
  zk-fold slots <block hash>              the 64 public slots of a proof of that block
  zk-fold key <64 hex>                    a key as four field elements
  zk-fold plan chain|balanced <count>     the folds of a window: <k> <a> <b> <first> <last>
  zk-fold free-inputs chain|balanced      the free inputs of each fold: <k> <a> <b> <a's> <b's>
  zk-fold outputs <programVK> <rootC>     the 64 outputs of the window's fold
  zk-fold family                          the hash family
The last two read the window's block hashes, one a line, from standard input.";

fn bytes32(text: &str) -> Result<[u8; 32], String> {
    let hex = text.trim();
    let hex = hex.strip_prefix("0x").unwrap_or(hex);
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("not 32 bytes of hex: {text}"));
    }
    Ok(core::array::from_fn(|i| {
        u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()
    }))
}

fn key(text: &str) -> Result<Words, String> {
    key_words(&bytes32(text)?).ok_or_else(|| format!("a word of the key is not below p: {text}"))
}

fn hashes(input: &mut dyn Read) -> Result<Vec<[u8; 32]>, String> {
    let mut text = String::new();
    input.read_to_string(&mut text).map_err(|e| e.to_string())?;
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(bytes32)
        .collect()
}

fn line(xs: &[u64], sep: &str) -> String {
    xs.iter().map(u64::to_string).collect::<Vec<_>>().join(sep)
}

fn shape(name: &str) -> Result<Shape, String> {
    Shape::parse(name).ok_or_else(|| USAGE.to_owned())
}

/// Runs one command; `Ok` is what it prints, `Err` why it fails.
pub fn run(
    family: Option<&dyn Family>,
    args: &[String],
    input: &mut dyn Read,
) -> Result<String, String> {
    let held = || HELD.to_owned();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = match args[..] {
        ["slots", hash] => line(&leaf_slots(&bytes32(hash)?), " "),
        ["key", hex] => line(&key(hex)?, " "),
        ["plan", s, count] => {
            let count: usize = count.parse().map_err(|_| USAGE.to_owned())?;
            let folds = plan(shape(s)?, count).ok_or("a window holds at least two blocks")?;
            let rows = folds.iter().enumerate();
            rows.map(|(k, f)| format!("{} {} {} {} {}", k + 1, f.a, f.b, f.first, f.last))
                .collect::<Vec<_>>()
                .join("\n")
        }
        ["free-inputs", s] => {
            let s = shape(s)?;
            let family = family.ok_or_else(held)?;
            let hs = hashes(input)?;
            let folds = plan(s, hs.len()).ok_or("a window holds at least two blocks")?;
            let acc = prefixes(family, &hs);
            let rows = folds.iter().enumerate().map(|(k, f)| {
                let (a, b) = (free_inputs(&acc, f.a), free_inputs(&acc, f.b));
                format!(
                    "{} {} {} {} {}",
                    k + 1,
                    f.a,
                    f.b,
                    line(&a, ","),
                    line(&b, ",")
                )
            });
            rows.collect::<Vec<_>>().join("\n")
        }
        ["outputs", vk, root] => {
            let (vk, root) = (key(vk)?, key(root)?);
            let family = family.ok_or_else(held)?;
            let hs = hashes(input)?;
            let out = window_outputs(family, &hs, &vk, &root)
                .ok_or("a window holds at least two blocks")?;
            line(&out, " ")
        }
        ["family"] => family.ok_or_else(held)?.name().to_owned(),
        _ => return Err(USAGE.to_owned()),
    };
    Ok(out + "\n")
}
