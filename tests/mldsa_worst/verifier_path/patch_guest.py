# Adds the verifier-path mode KRV1 to a copy of guest/keccak-route: the frames crate's verify_claim on the routed build, keccak = alloy-primitives' (the guest's accelerator).
import re, sys
d = sys.argv[1]
p = d + "/src/main.rs"
s = open(p).read()
s = s.replace('use ostia_mldsa::{run, Error, Level87, Settings};',
 'use ostia_mldsa::{run, Error, Level87, Settings};\nuse ostia_frames::{verify_claim, RuleEntry, Rules, Verifier};\n\nfn keccak_parts(parts: &[&[u8]]) -> [u8; 32] {\n    let mut buf = Vec::new();\n    for p in parts {\n        buf.extend_from_slice(p);\n    }\n    alloy_primitives::keccak256(&buf).0\n}\n')
s = s.replace('        _ => panic!("input kind"),',
'''        b"KRV1" => {
            // n u32, level u8 (65 or 87), gas_after u64, mldsa65_gas u64, mldsa87_gas u64, base44 u64, base65 u64, base87 u64, per_word u64, data blob
            let n = r.u32();
            let level = r.u8();
            let (after, g65, g87, b44, b65, b87, pw) = (r.u64(), r.u64(), r.u64(), r.u64(), r.u64(), r.u64(), r.u64());
            let data = r.blob();
            let rules = Rules {
                entry: RuleEntry { rev: 1, time: 0, mldsa65_gas: g65, mldsa87_gas: g87 },
                mldsa: Settings { time: 0, base44: b44, base65: b65, per_word: pw, l87: Some(Level87 { time87: 0, base87: b87 }) },
            };
            let v = if level == 65 { Verifier::MlDsa65 } else { Verifier::MlDsa87 };
            let mut ok = 0u32;
            for _ in 0..n {
                ok += u32::from(verify_claim(black_box(&rules), v, black_box(data), black_box(after), keccak_parts));
            }
            assert_eq!(ok, n);
            out.extend_from_slice(&ok.to_le_bytes());
        }
        _ => panic!("input kind"),''')
open(p, "w").write(s)
c = d + "/Cargo.toml"
t = open(c).read()
t = t.replace('libcrux-sha3 = "=0.0.12"', 'libcrux-sha3 = "=0.0.12"\nostia-frames = { path = "../frames", default-features = false }\nalloy-primitives = { version = "1.5.6", features = ["native-keccak"] }')
open(c, "w").write(t)
