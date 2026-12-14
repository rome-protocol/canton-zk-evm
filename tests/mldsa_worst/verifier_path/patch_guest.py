# Adds the verifier-path mode KRV1 to a copy of guest/keccak-route: the frames crate's verify_claim on the routed build, keccak = alloy-primitives' (the guest's accelerator).
import re, sys


def swap(text, old, new):
    # A replacement that finds nothing to replace is an error: the lines it anchors on were edited.
    if old not in text:
        sys.exit("patch_guest.py: nothing to replace: " + old[:60])
    return text.replace(old, new)


d = sys.argv[1]
p = d + "/src/main.rs"
s = open(p).read()
s = swap(s, 'use ostia_mldsa::{run, Error, Level87, Settings};',
 'use ostia_mldsa::{run, Error, Level87, Settings};\nuse ostia_frames::{verify_claim, RuleEntry, Rules, MLDSA65_VERIFIER, MLDSA87_VERIFIER, VERIFIERS};\n\nfn keccak_parts(parts: &[&[u8]]) -> [u8; 32] {\n    let mut buf = Vec::new();\n    for p in parts {\n        buf.extend_from_slice(p);\n    }\n    alloy_primitives::keccak256(&buf).0\n}\n')
s = swap(s, '        _ => panic!("input kind"),',
'''        b"KRV1" => {
            // n u32, level u8 (65, 87 or 0x15), gas_after u64, mldsa65_gas u64, mldsa87_gas u64, base44 u64, base65 u64, base87 u64, per_word u64,
            // 0x7715's gas u64, base128s u64, base192s u64, base256s u64, SLH-DSA per_word u64 (zero for 65 and 87), data blob
            let n = r.u32();
            let level = r.u8();
            let (after, g65, g87, b44, b65, b87, pw) = (r.u64(), r.u64(), r.u64(), r.u64(), r.u64(), r.u64(), r.u64());
            let (gs, b128, b192, b256, pws) = (r.u64(), r.u64(), r.u64(), r.u64(), r.u64());
            let data = r.blob();
            let rules = Rules {
                entry: RuleEntry { rev: 1, time: 0, gas: [Some(g65), Some(g87), Some(gs)] },
                mldsa: Settings { time: 0, base44: b44, base65: b65, per_word: pw, l87: Some(Level87 { time87: 0, base87: b87 }) },
                slhdsa: (level == 0x15).then_some(SlhDsaSettings { time: 0, base128s: b128, base192s: b192, base256s: b256, per_word: pws }),
            };
            let target = match level {
                65 => MLDSA65_VERIFIER,
                87 => MLDSA87_VERIFIER,
                _ => VERIFIERS[2].address,
            };
            let mut ok = 0u32;
            for _ in 0..n {
                ok += u32::from(verify_claim(black_box(&rules), &target, black_box(data), black_box(after), keccak_parts));
            }
            assert_eq!(ok, n);
            out.extend_from_slice(&ok.to_le_bytes());
        }
        _ => panic!("input kind"),''')
open(p, "w").write(s)
c = d + "/Cargo.toml"
t = open(c).read()
t = swap(t, 'libcrux-sha3 = "=0.0.12"', 'libcrux-sha3 = "=0.0.12"\nostia-frames = { path = "../frames", default-features = false }\nalloy-primitives = { version = "1.5.6", features = ["native-keccak"] }')
open(c, "w").write(t)
