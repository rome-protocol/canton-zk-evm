//! The chain settings the guest is built for, and the rules hash that stands for them.
//!
//! The settings are the `config` part of the genesis file the guest is built from (DevNet: chain id 770101, every fork
//! from genesis up to Osaka; TestNet's file has chain id 770102). They are compiled into the guest, which refuses any input whose
//! chain config is not exactly this one.
//!
//! The rules hash is the SHA-256 of the canonical encoding of the chain config. The canonical
//! encoding is the config written as JSON by `alloy-genesis`, with the keys of every object in
//! byte order and no spaces. Two configs have the same rules hash exactly when they have the same
//! canonical encoding.

use alloy_genesis::ChainConfig;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The chain id of this chain: the `chainId` of the genesis file the guest is built from.
pub const CHAIN_ID: u64 = chain_id_of(GENESIS);

const GENESIS: &str = include_str!("../../../network/genesis.json");

#[derive(Deserialize)]
struct GenesisConfig {
    config: ChainConfig,
}

/// The chain config this chain runs under: the `config` of `network/genesis.json`.
pub fn chain_config() -> ChainConfig {
    serde_json::from_str::<GenesisConfig>(GENESIS)
        .expect("network/genesis.json holds a chain config")
        .config
}

/// The canonical encoding of a chain config.
pub fn canonical_encoding(config: &ChainConfig) -> Vec<u8> {
    let value = serde_json::to_value(config).expect("a chain config is JSON");
    let mut out = String::new();
    write_sorted(&value, &mut out);
    out.into_bytes()
}

fn write_sorted(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (i, key) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String(key.clone()).to_string());
                out.push(':');
                write_sorted(&map[key], out);
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_sorted(item, out);
            }
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

/// The rules hash of a chain config: SHA-256 of its canonical encoding.
pub fn rules_hash(config: &ChainConfig) -> [u8; 32] {
    Sha256::digest(canonical_encoding(config)).into()
}

/// A hash as lower-case hex.
pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Ok if `config` is this chain's config, an error saying so if it is not.
pub fn check(config: &ChainConfig) -> Result<(), String> {
    let ours = rules_hash(&chain_config());
    let theirs = rules_hash(config);
    if ours == theirs {
        Ok(())
    } else {
        Err(format!(
            "the input's chain config (chain id {}, rules hash {}) is not this chain's (chain id {CHAIN_ID}, rules hash {})",
            config.chain_id,
            to_hex(&theirs),
            to_hex(&ours)
        ))
    }
}

/// The schedule in `config`'s `ostiaMlDsa` field (the settings, and the list of later prices if it has one), read by the frames crate's own parser (the node's too):
/// `Ok(None)` if the field is absent (the precompiles never exist), an error if it is not valid.
pub fn mldsa_schedule(config: &ChainConfig) -> Result<Option<ostia_frames::MlDsaSchedule>, String> {
    let Some(value) = config.extra_fields.get("ostiaMlDsa") else {
        return Ok(None);
    };
    let mut wrapped = serde_json::Map::new();
    wrapped.insert("ostiaMlDsa".to_string(), value.clone());
    ostia_frames::mldsa_schedule_from_config(&Value::Object(wrapped))
        .map_err(|e| format!("the chain config's ostiaMlDsa is not valid: {e:?}"))
}

/// The settings in `config`'s `ostiaSlhDsa` field, read by the SLH-DSA crate's own parser (the node's too): `Ok(None)` if the field is absent (`0x15` to `0x17`
/// never exist), an error if it is not valid.
pub fn slhdsa_settings(config: &ChainConfig) -> Result<Option<ostia_slhdsa::Settings>, String> {
    let Some(value) = config.extra_fields.get("ostiaSlhDsa") else {
        return Ok(None);
    };
    let mut wrapped = serde_json::Map::new();
    wrapped.insert("ostiaSlhDsa".to_string(), value.clone());
    ostia_slhdsa::settings_from_config(&Value::Object(wrapped))
        .map_err(|e| format!("the chain config's ostiaSlhDsa is not valid: {e:?}"))
}

/// The rule sets in `config`'s `ostiaFrames` field, read by the core crate's own parser (the node's too) against the config's `ostiaMlDsa`
/// and `ostiaSlhDsa` settings: `Ok(None)` if the field is absent (a type `0x06` transaction is then invalid in every block), an error if it is not valid.
pub fn frames_settings(config: &ChainConfig) -> Result<Option<ostia_frames::Settings>, String> {
    let mldsa = mldsa_schedule(config)?;
    let slhdsa = slhdsa_settings(config)?;
    // Called with the field absent too: a price list in `ostiaMlDsa` needs a rule set, and the parser says so.
    let mut wrapped = serde_json::Map::new();
    if let Some(value) = config.extra_fields.get("ostiaFrames") {
        wrapped.insert("ostiaFrames".to_string(), value.clone());
    }
    ostia_frames::settings_from_config(&Value::Object(wrapped), mldsa.as_ref(), slhdsa.as_ref())
        .map_err(|e| format!("the chain config's ostiaFrames is not valid: {e:?}"))
}

// The `chainId` of a genesis file's `config`, read at compile time (the first `"chainId"` key, which is the config's).
// It sits at the end of the file so that the lines above keep their numbers: a panic message carries its line.
// It is private and used only in constants, so no code of it reaches the guest: a DevNet build is the same ELF as before.
const fn chain_id_of(genesis: &str) -> u64 {
    let b = genesis.as_bytes();
    let key = b"\"chainId\"";
    let mut i = 0;
    while i + key.len() <= b.len() {
        let mut j = 0;
        while j < key.len() && b[i + j] == key[j] {
            j += 1;
        }
        if j == key.len() {
            i += key.len();
            while b[i] == b' ' || b[i] == b':' {
                i += 1;
            }
            let mut id: u64 = 0;
            let start = i;
            while i < b.len() && b[i] >= b'0' && b[i] <= b'9' {
                id = id * 10 + (b[i] - b'0') as u64;
                i += 1;
            }
            assert!(i > start, "the genesis file's chainId is not a number");
            return id;
        }
        i += 1;
    }
    panic!("the genesis file has no chainId")
}

#[cfg(test)]
mod tests {
    use super::{chain_config, chain_id_of, CHAIN_ID};

    const DEVNET_GENESIS: &str = include_str!("../../../network/genesis.json");
    const TESTNET_GENESIS: &str = include_str!("../../../network/genesis-770102.json");

    #[test]
    fn the_chain_id_comes_from_the_genesis_file() {
        assert_eq!(chain_id_of(DEVNET_GENESIS), 770101);
        assert_eq!(chain_id_of(TESTNET_GENESIS), 770102);
        assert_eq!(CHAIN_ID, chain_id_of(DEVNET_GENESIS));
        assert_eq!(CHAIN_ID, chain_config().chain_id);
        assert_eq!(chain_id_of(r#"{ "config": { "chainId" : 42 , "x": 1 } }"#), 42);
    }
}
