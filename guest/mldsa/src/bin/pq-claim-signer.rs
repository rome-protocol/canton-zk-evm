// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The signer tool of the post-quantum claim issuer (`rwa/src/PqClaimIssuer.sol`).
//!
//! It builds the claim message (224 bytes) and the admin message (256 bytes) exactly as the contract
//! does, signs them with ML-DSA-65 (empty context, libcrux-ml-dsa, the check at 0x13) and prints the
//! message, the call input and the claim form. Its `vectors` command writes `vectors/claims.json`
//! from fixed public seeds (the file the contract's tests read; CI makes it again and compares).
//!
//! ```text
//! pq-claim-signer pubkey --seed-file F
//! pq-claim-signer claim  --seed-file F --chain-id N --issuer 0xA --identity 0xA --topic N
//!                        --serial N --issued-at T --payload 0xHEX
//! pq-claim-signer admin  --seed-file F --chain-id N --issuer 0xA --action N --nonce N --deadline N
//!                        (--argument 0xW | --new-key-seed-file F)
//! pq-claim-signer vectors
//! ```
//! A seed file holds the 32-byte seed as 64 hex characters and must not be readable by group or
//! other (mode 600). The tool prints no seed and no signing key.
use libcrux_ml_dsa::ml_dsa_65;
use sha3::{Digest, Keccak256};
use std::fmt::Write as _;
use std::io::Read as _;

const KEY_LEN: usize = 1952;
const SIG_LEN: usize = 3309;
/// ERC-735's scheme for "check by calling the issuer contract" (decided: 3).
const SCHEME: u64 = 3;

type Word = [u8; 32];

fn keccak(data: &[u8]) -> Word {
    Keccak256::digest(data).into()
}

fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(2 + b.len() * 2);
    s.push_str("0x");
    for x in b {
        write!(s, "{x:02x}").unwrap();
    }
    s
}

fn unhex(s: &str) -> Result<Vec<u8>, String> {
    let s = s.strip_prefix("0x").unwrap_or(s);
    if !s.len().is_multiple_of(2) {
        return Err("odd number of hex digits".into());
    }
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}

fn word_u64(n: u64) -> Word {
    let mut w = [0u8; 32];
    w[24..].copy_from_slice(&n.to_be_bytes());
    w
}

fn word_u128(n: u128) -> Word {
    let mut w = [0u8; 32];
    w[16..].copy_from_slice(&n.to_be_bytes());
    w
}

fn word_addr(a: &[u8; 20]) -> Word {
    let mut w = [0u8; 32];
    w[12..].copy_from_slice(a);
    w
}

fn parse_addr(s: &str) -> Result<[u8; 20], String> {
    unhex(s)?
        .try_into()
        .map_err(|_| "an address is 20 bytes".to_string())
}

fn parse_word(s: &str) -> Result<Word, String> {
    unhex(s)?
        .try_into()
        .map_err(|_| "a word is 32 bytes".to_string())
}

/// A uint256 argument: decimal (up to 128 bits) or 0x-hex of up to 32 bytes.
fn parse_u256(s: &str) -> Result<Word, String> {
    if let Some(h) = s.strip_prefix("0x") {
        let b = unhex(h)?;
        if b.len() > 32 {
            return Err("more than 32 bytes".into());
        }
        let mut w = [0u8; 32];
        w[32 - b.len()..].copy_from_slice(&b);
        Ok(w)
    } else {
        s.parse::<u128>().map(word_u128).map_err(|e| e.to_string())
    }
}

fn claim_tag() -> Word {
    keccak(b"Rome PQ claim v1")
}

fn admin_tag() -> Word {
    keccak(b"Rome PQ claim admin v1")
}

struct Signer {
    pk: Vec<u8>,
    key_id: Word,
    kp: ml_dsa_65::MLDSA65KeyPair,
}

impl Signer {
    fn from_seed(seed: [u8; 32]) -> Signer {
        let kp = ml_dsa_65::generate_key_pair(seed);
        let pk = kp.verification_key.as_ref().to_vec();
        assert_eq!(pk.len(), KEY_LEN);
        Signer {
            key_id: keccak(&pk),
            pk,
            kp,
        }
    }

    fn sign(&self, message: &[u8], randomness: [u8; 32]) -> Vec<u8> {
        let sig = ml_dsa_65::sign(&self.kp.signing_key, message, b"", randomness)
            .expect("ML-DSA-65 sign");
        let sig = sig.as_ref().to_vec();
        assert_eq!(sig.len(), SIG_LEN);
        sig
    }
}

/// The claim message: seven words, 224 bytes.
fn claim_message(
    chain_id: u64,
    issuer: &[u8; 20],
    identity: &[u8; 20],
    topic: &Word,
    data: &[u8],
    key_id: &Word,
) -> Vec<u8> {
    [
        claim_tag(),
        word_u64(chain_id),
        word_addr(issuer),
        word_addr(identity),
        *topic,
        keccak(data),
        *key_id,
    ]
    .concat()
}

/// The admin message: eight words, 256 bytes.
fn admin_message(
    chain_id: u64,
    issuer: &[u8; 20],
    action: u64,
    argument: &Word,
    signer: &Word,
    nonce: u64,
    deadline: u64,
) -> Vec<u8> {
    [
        admin_tag(),
        word_u64(chain_id),
        word_addr(issuer),
        word_u64(action),
        *argument,
        *signer,
        word_u64(nonce),
        word_u64(deadline),
    ]
    .concat()
}

fn pad32(len: usize) -> usize {
    len.div_ceil(32) * 32
}

fn push_bytes_tail(out: &mut Vec<u8>, b: &[u8]) {
    out.extend_from_slice(&word_u64(b.len() as u64));
    out.extend_from_slice(b);
    out.resize(out.len() + pad32(b.len()) - b.len(), 0);
}

fn selector(sig: &str) -> [u8; 4] {
    keccak(sig.as_bytes())[..4].try_into().unwrap()
}

/// `attest(address,uint256,bytes,bytes32,bytes)` call input.
fn attest_calldata(
    identity: &[u8; 20],
    topic: &Word,
    data: &[u8],
    key_id: &Word,
    signature: &[u8],
) -> Vec<u8> {
    let mut out = selector("attest(address,uint256,bytes,bytes32,bytes)").to_vec();
    out.extend_from_slice(&word_addr(identity));
    out.extend_from_slice(topic);
    out.extend_from_slice(&word_u64(160));
    out.extend_from_slice(key_id);
    out.extend_from_slice(&word_u64((160 + 32 + pad32(data.len())) as u64));
    push_bytes_tail(&mut out, data);
    push_bytes_tail(&mut out, signature);
    out
}

/// `manage(uint256,bytes32,bytes32,uint256,uint256,bytes,bytes)` call input.
fn manage_calldata(
    action: u64,
    argument: &Word,
    signer: &Word,
    nonce: u64,
    deadline: u64,
    new_key: &[u8],
    signature: &[u8],
) -> Vec<u8> {
    let mut out = selector("manage(uint256,bytes32,bytes32,uint256,uint256,bytes,bytes)").to_vec();
    out.extend_from_slice(&word_u64(action));
    out.extend_from_slice(argument);
    out.extend_from_slice(signer);
    out.extend_from_slice(&word_u64(nonce));
    out.extend_from_slice(&word_u64(deadline));
    out.extend_from_slice(&word_u64(224));
    out.extend_from_slice(&word_u64((224 + 32 + pad32(new_key.len())) as u64));
    push_bytes_tail(&mut out, new_key);
    push_bytes_tail(&mut out, signature);
    out
}

fn urandom() -> [u8; 32] {
    let mut r = [0u8; 32];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut r))
        .expect("read /dev/urandom");
    r
}

fn read_seed(path: &str) -> Result<[u8; 32], String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(path)
            .map_err(|e| format!("{path}: {e}"))?
            .permissions()
            .mode();
        if mode & 0o077 != 0 {
            return Err(format!(
                "{path}: a seed file must be mode 600 (it is {:o})",
                mode & 0o777
            ));
        }
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    unhex(text.trim())?
        .try_into()
        .map_err(|_| format!("{path}: the seed is 32 bytes (64 hex characters)"))
}

// ---- JSON output (strings only; every value is hex or a short name) ----

fn kv(k: &str, v: &str) -> String {
    format!("\"{k}\": \"{v}\"")
}

fn kn(k: &str, v: u64) -> String {
    format!("\"{k}\": {v}")
}

fn obj(fields: &[String], indent: &str) -> String {
    let inner: Vec<String> = fields.iter().map(|f| format!("{indent}  {f}")).collect();
    format!("{{\n{}\n{indent}}}", inner.join(",\n"))
}

// ---- Commands ----

fn arg<'a>(args: &'a [String], name: &str) -> Result<&'a str, String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
        .ok_or_else(|| format!("missing {name}"))
}

fn opt<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    arg(args, name).ok()
}

fn num(args: &[String], name: &str) -> Result<u64, String> {
    arg(args, name)?
        .parse::<u64>()
        .map_err(|e| format!("{name}: {e}"))
}

fn claim_form(issuer: &[u8; 20], topic: &Word, key_id: &Word, data: &[u8]) -> String {
    obj(
        &[
            format!("\"topic\": \"{}\"", hex(topic)),
            kn("scheme", SCHEME),
            kv("issuer", &hex(issuer)),
            kv("signature", &hex(key_id)),
            kv("data", &hex(data)),
            kv("uri", ""),
        ],
        "  ",
    )
}

/// The claim's data as the design adopts it: abi.encode(serial, issuedAt, payload). The tool always
/// builds it, so every claim carries an issue serial (a revoked claim can then be issued again).
fn claim_data_from_args(args: &[String]) -> Result<Vec<u8>, String> {
    let serial = num(args, "--serial")?;
    let issued_at = num(args, "--issued-at")?;
    let payload = unhex(arg(args, "--payload")?)?;
    Ok(lead_data(serial, issued_at, &payload))
}

fn cmd_claim(args: &[String]) -> Result<String, String> {
    let s = Signer::from_seed(read_seed(arg(args, "--seed-file")?)?);
    let chain_id = num(args, "--chain-id")?;
    let issuer = parse_addr(arg(args, "--issuer")?)?;
    let identity = parse_addr(arg(args, "--identity")?)?;
    let topic = parse_u256(arg(args, "--topic")?)?;
    let data = claim_data_from_args(args)?;
    let message = claim_message(chain_id, &issuer, &identity, &topic, &data, &s.key_id);
    let signature = s.sign(&message, urandom());
    Ok(obj(
        &[
            kv("keyId", &hex(&s.key_id)),
            kv("message", &hex(&message)),
            kv("attestationId", &hex(&keccak(&message))),
            kv("signature", &hex(&signature)),
            kv(
                "attestCalldata",
                &hex(&attest_calldata(
                    &identity, &topic, &data, &s.key_id, &signature,
                )),
            ),
            format!(
                "\"addClaim\": {}",
                claim_form(&issuer, &topic, &s.key_id, &data)
            ),
        ],
        "",
    ))
}

fn cmd_admin(args: &[String]) -> Result<String, String> {
    let s = Signer::from_seed(read_seed(arg(args, "--seed-file")?)?);
    let chain_id = num(args, "--chain-id")?;
    let issuer = parse_addr(arg(args, "--issuer")?)?;
    let action = num(args, "--action")?;
    let nonce = num(args, "--nonce")?;
    let deadline = num(args, "--deadline")?;
    let (argument, new_key) = match (opt(args, "--argument"), opt(args, "--new-key-seed-file")) {
        (Some(a), None) if !matches!(action, 1 | 4) => (parse_word(a)?, Vec::new()),
        (None, Some(f)) if matches!(action, 1 | 4) => {
            let k = Signer::from_seed(read_seed(f)?);
            (k.key_id, k.pk)
        }
        _ => {
            return Err(
                "actions 1 and 4 take --new-key-seed-file; 2, 3 and 5 take --argument".into(),
            )
        }
    };
    let message = admin_message(
        chain_id, &issuer, action, &argument, &s.key_id, nonce, deadline,
    );
    let signature = s.sign(&message, urandom());
    Ok(obj(
        &[
            kv("signer", &hex(&s.key_id)),
            kv("argument", &hex(&argument)),
            kv("message", &hex(&message)),
            kv("signature", &hex(&signature)),
            kv("added", &hex(&new_key)),
            kv(
                "manageCalldata",
                &hex(&manage_calldata(
                    action, &argument, &s.key_id, nonce, deadline, &new_key, &signature,
                )),
            ),
        ],
        "",
    ))
}

fn cmd_pubkey(args: &[String]) -> Result<String, String> {
    let s = Signer::from_seed(read_seed(arg(args, "--seed-file")?)?);
    Ok(obj(
        &[kv("keyId", &hex(&s.key_id)), kv("publicKey", &hex(&s.pk))],
        "",
    ))
}

// ---- The vector file ----

const VECTOR_CHAIN_ID: u64 = 31337;
const VECTOR_DEADLINE: u64 = 2_000_000_000;
const VECTOR_KYC_TOPIC: u64 = 1;

/// A public test seed: nothing here is secret, and the file holds no signing key.
fn test_seed(name: &str) -> [u8; 32] {
    keccak(format!("Rome PQ claim test seed v1 {name}").as_bytes())
}

fn test_addr(name: &str) -> [u8; 20] {
    keccak(format!("Rome PQ claim test address v1 {name}").as_bytes())[12..]
        .try_into()
        .unwrap()
}

/// Deterministic signing randomness for the vector file (FIPS 204 allows it), from the seed and the message.
fn test_rnd(seed: &[u8; 32], message: &[u8]) -> [u8; 32] {
    keccak(
        &[
            b"Rome PQ claim test rnd v1".as_slice(),
            seed.as_slice(),
            message,
        ]
        .concat(),
    )
}

/// The address of the first contract the deployer creates (nonce 0): keccak(rlp([deployer, 0]))[12..].
fn create_address_nonce0(deployer: &[u8; 20]) -> [u8; 20] {
    let mut rlp = vec![0xd6, 0x94];
    rlp.extend_from_slice(deployer);
    rlp.push(0x80);
    keccak(&rlp)[12..].try_into().unwrap()
}

fn lead_data(serial: u64, issued_at: u64, payload: &[u8]) -> Vec<u8> {
    // abi.encode(uint256 serial, uint256 issuedAt, bytes payload)
    let mut d = Vec::new();
    d.extend_from_slice(&word_u64(serial));
    d.extend_from_slice(&word_u64(issued_at));
    d.extend_from_slice(&word_u64(96));
    push_bytes_tail(&mut d, payload);
    d
}

fn cmd_vectors() -> String {
    let names = ["mgmt0", "mgmt1", "claim0", "claim1"];
    let seeds: Vec<[u8; 32]> = names.iter().map(|n| test_seed(n)).collect();
    let signers: Vec<Signer> = seeds.iter().map(|s| Signer::from_seed(*s)).collect();
    let by = |n: &str| names.iter().position(|x| *x == n).unwrap();
    let deployer = test_addr("deployer");
    let issuer = create_address_nonce0(&deployer);

    let keys: Vec<String> = names
        .iter()
        .zip(&signers)
        .map(|(n, s)| {
            format!(
                "    \"{n}\": {}",
                obj(
                    &[kv("keyId", &hex(&s.key_id)), kv("publicKey", &hex(&s.pk))],
                    "    "
                )
            )
        })
        .collect();

    // Claims: (name, identity, serial, key)
    let topic = word_u64(VECTOR_KYC_TOPIC);
    let mut attestation_of = std::collections::HashMap::new();
    let mut claims = Vec::new();
    for (name, ident, serial, key) in [
        ("kyc-1", "identity-1", 1u64, "claim0"),
        ("kyc-2", "identity-2", 2, "claim0"),
        ("kyc-1-by-claim1", "identity-1", 3, "claim1"),
    ] {
        let identity = test_addr(ident);
        let data = lead_data(serial, 1_700_000_000 + serial, b"kyc");
        let s = &signers[by(key)];
        let message = claim_message(
            VECTOR_CHAIN_ID,
            &issuer,
            &identity,
            &topic,
            &data,
            &s.key_id,
        );
        let signature = s.sign(&message, test_rnd(&seeds[by(key)], &message));
        let attestation_id = keccak(&message);
        attestation_of.insert(name, attestation_id);
        claims.push(format!(
            "    {}",
            obj(
                &[
                    kv("name", name),
                    kv("identity", &hex(&identity)),
                    format!("\"topic\": {VECTOR_KYC_TOPIC}"),
                    kv("data", &hex(&data)),
                    kv("key", key),
                    kv("keyId", &hex(&s.key_id)),
                    kv("message", &hex(&message)),
                    kv("attestationId", &hex(&attestation_id)),
                    kv("signature", &hex(&signature)),
                    kv(
                        "attestCalldata",
                        &hex(&attest_calldata(
                            &identity, &topic, &data, &s.key_id, &signature
                        ))
                    ),
                ],
                "    "
            )
        ));
    }

    // Admin actions, in the order the tests apply them (nonces 0 to 5), then four that the contract must refuse at nonce 6.
    // (name, action, argument source, signer)
    enum Arg<'a> {
        NewKey(&'a str),
        Word(Word),
    }
    let a = |n: &str| signers[by(n)].key_id;
    let admin_list: Vec<(&str, u64, Arg, &str, u64)> = vec![
        ("add-claim-key-claim0", 1, Arg::NewKey("claim0"), "mgmt0", 0),
        (
            "add-management-key-mgmt1",
            4,
            Arg::NewKey("mgmt1"),
            "mgmt0",
            1,
        ),
        ("add-claim-key-claim1", 1, Arg::NewKey("claim1"), "mgmt1", 2),
        (
            "revoke-claim-key-claim1",
            2,
            Arg::Word(a("claim1")),
            "mgmt0",
            3,
        ),
        (
            "revoke-attestation-kyc-2",
            3,
            Arg::Word(attestation_of["kyc-2"]),
            "mgmt1",
            4,
        ),
        (
            "remove-management-key-mgmt0",
            5,
            Arg::Word(a("mgmt0")),
            "mgmt1",
            5,
        ),
        (
            "remove-last-management-key",
            5,
            Arg::Word(a("mgmt1")),
            "mgmt1",
            6,
        ),
        (
            "by-removed-management-key",
            3,
            Arg::Word(attestation_of["kyc-1"]),
            "mgmt0",
            6,
        ),
        (
            "add-removed-management-key-again",
            4,
            Arg::NewKey("mgmt0"),
            "mgmt1",
            6,
        ),
        (
            "add-revoked-claim-key-again",
            1,
            Arg::NewKey("claim1"),
            "mgmt1",
            6,
        ),
    ];
    let mut admin = Vec::new();
    for (name, action, argument, signer, nonce) in admin_list {
        let (argument, new_key) = match argument {
            Arg::NewKey(k) => (signers[by(k)].key_id, signers[by(k)].pk.clone()),
            Arg::Word(w) => (w, Vec::new()),
        };
        let s = &signers[by(signer)];
        let message = admin_message(
            VECTOR_CHAIN_ID,
            &issuer,
            action,
            &argument,
            &s.key_id,
            nonce,
            VECTOR_DEADLINE,
        );
        let signature = s.sign(&message, test_rnd(&seeds[by(signer)], &message));
        admin.push(format!(
            "    {}",
            obj(
                &[
                    kv("name", name),
                    kn("action", action),
                    kv("argument", &hex(&argument)),
                    kv("signer", &hex(&s.key_id)),
                    kn("nonce", nonce),
                    kn("deadline", VECTOR_DEADLINE),
                    kv("added", &hex(&new_key)),
                    kv("message", &hex(&message)),
                    kv("signature", &hex(&signature)),
                    kv(
                        "manageCalldata",
                        &hex(&manage_calldata(
                            action,
                            &argument,
                            &s.key_id,
                            nonce,
                            VECTOR_DEADLINE,
                            &new_key,
                            &signature
                        ))
                    ),
                ],
                "    "
            )
        ));
    }

    format!(
        "{{\n  {},\n  {},\n  {},\n  {},\n  \"keys\": {{\n{}\n  }},\n  \"claims\": [\n{}\n  ],\n  \"admin\": [\n{}\n  ]\n}}\n",
        kn("chainId", VECTOR_CHAIN_ID),
        kv("deployer", &hex(&deployer)),
        kv("issuer", &hex(&issuer)),
        kv("claimTag", &hex(&claim_tag())) + &format!(",\n  {}", kv("adminTag", &hex(&admin_tag()))),
        keys.join(",\n"),
        claims.join(",\n"),
        admin.join(",\n"),
    )
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("claim") => cmd_claim(&args),
        Some("admin") => cmd_admin(&args),
        Some("pubkey") => cmd_pubkey(&args),
        Some("vectors") => Ok(cmd_vectors()),
        _ => Err("usage: pq-claim-signer pubkey|claim|admin|vectors (see the top of src/bin/pq-claim-signer.rs)".into()),
    };
    match result {
        Ok(out) => println!("{}", out.trim_end()),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_match_the_design() {
        assert_eq!(
            hex(&claim_tag()),
            "0xe8378b74c0c612637685d70c40b98004038823e377f8d477d68781d191c6a588"
        );
        assert_eq!(
            hex(&admin_tag()),
            "0x94785a0e64b470055fe22a8d20f822ee2a57ee4a5421f815223dcafdaaae4b15"
        );
    }

    #[test]
    fn selectors() {
        assert_eq!(
            hex(&selector("isClaimValid(address,uint256,bytes,bytes)")),
            "0xc0969a6e"
        );
    }

    #[test]
    fn message_sizes() {
        let m = claim_message(1, &[1; 20], &[2; 20], &word_u64(1), b"x", &[3; 32]);
        assert_eq!(m.len(), 224);
        let m = admin_message(1, &[1; 20], 1, &[2; 32], &[3; 32], 0, 9);
        assert_eq!(m.len(), 256);
    }

    #[test]
    fn signature_checks_through_libcrux_and_binds_the_message() {
        let s = Signer::from_seed(test_seed("claim0"));
        let m = claim_message(31337, &[1; 20], &[2; 20], &word_u64(1), b"x", &s.key_id);
        let sig = ml_dsa_65::sign(&s.kp.signing_key, &m, b"", [7; 32]).unwrap();
        assert!(ml_dsa_65::verify(&s.kp.verification_key, &m, b"", &sig).is_ok());
        let other = claim_message(31338, &[1; 20], &[2; 20], &word_u64(1), b"x", &s.key_id);
        assert!(ml_dsa_65::verify(&s.kp.verification_key, &other, b"", &sig).is_err());
    }

    #[test]
    fn every_vector_signature_verifies() {
        let text = cmd_vectors();
        // Each message and signature in the file, with the key that its name or signer id points at.
        let find = |s: &str, key: &str| -> Vec<String> {
            let mut out = Vec::new();
            let mut rest = s;
            let pat = format!("\"{key}\": \"0x");
            while let Some(i) = rest.find(&pat) {
                rest = &rest[i + pat.len()..];
                let j = rest.find('"').unwrap();
                out.push(format!("0x{}", &rest[..j]));
                rest = &rest[j..];
            }
            out
        };
        let messages = find(&text, "message");
        let signatures = find(&text, "signature");
        assert_eq!(messages.len(), 3 + 10);
        assert_eq!(messages.len(), signatures.len());
        let key_ids: Vec<(Word, Signer)> = ["mgmt0", "mgmt1", "claim0", "claim1"]
            .iter()
            .map(|n| {
                let s = Signer::from_seed(test_seed(n));
                (s.key_id, s)
            })
            .collect();
        for (m, g) in messages.iter().zip(&signatures) {
            let m = unhex(m).unwrap();
            let g = unhex(g).unwrap();
            // The signing key id is the last word of a claim message and the sixth word of an admin message.
            let id: Word = if m.len() == 224 {
                m[192..224].try_into().unwrap()
            } else {
                m[160..192].try_into().unwrap()
            };
            let (_, s) = key_ids.iter().find(|(k, _)| *k == id).expect("known key");
            let sig = ml_dsa_65::MLDSA65Signature::new(g.try_into().unwrap());
            assert!(ml_dsa_65::verify(&s.kp.verification_key, &m, b"", &sig).is_ok());
        }
    }

    #[test]
    fn claim_data_is_abi_encoded_serial_issued_at_payload() {
        let a: Vec<String> = [
            "--serial",
            "7",
            "--issued-at",
            "1700000007",
            "--payload",
            "0x6b7963",
        ]
        .iter()
        .map(|x| x.to_string())
        .collect();
        let got = claim_data_from_args(&a).unwrap();
        // abi.encode(uint256 7, uint256 1700000007, bytes "kyc"): head 3 words, then length and padded bytes
        let mut want = Vec::new();
        want.extend_from_slice(&word_u64(7));
        want.extend_from_slice(&word_u64(1_700_000_007));
        want.extend_from_slice(&word_u64(96));
        want.extend_from_slice(&word_u64(3));
        let mut tail = [0u8; 32];
        tail[..3].copy_from_slice(b"kyc");
        want.extend_from_slice(&tail);
        assert_eq!(got, want);
        assert_eq!(got, lead_data(7, 1_700_000_007, b"kyc"));
        // each option is required
        assert!(claim_data_from_args(&a[2..]).is_err());
        assert!(claim_data_from_args(&a[..4]).is_err());
    }

    #[test]
    fn calldata_layout() {
        let cd = attest_calldata(&[1; 20], &word_u64(1), &[9; 40], &[3; 32], &[7; SIG_LEN]);
        // selector, 5 head words, data (length + 2 words), signature (length + padded)
        assert_eq!(cd.len(), 4 + 5 * 32 + 32 + 64 + 32 + pad32(SIG_LEN));
        let cd = manage_calldata(1, &[2; 32], &[3; 32], 0, 9, &[5; KEY_LEN], &[7; SIG_LEN]);
        assert_eq!(cd.len(), 4 + 7 * 32 + 32 + KEY_LEN + 32 + pad32(SIG_LEN));
    }
}
