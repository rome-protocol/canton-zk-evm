// Case generator of the worst-case search: keys, signatures and the corrupted forms of them, as records of
//   addr u8, expected u8, class u8, key u32, msg_len u32, input_len u32, input bytes
use libcrux_ml_dsa::{ml_dsa_44, ml_dsa_65, ml_dsa_87};
use std::io::Write;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    fn bytes<const N: usize>(&mut self) -> [u8; N] {
        let mut o = [0u8; N];
        for c in o.chunks_mut(8) {
            let v = self.next().to_le_bytes();
            c.copy_from_slice(&v[..c.len()]);
        }
        o
    }
    fn vec(&mut self, n: usize) -> Vec<u8> {
        let mut o = vec![0u8; n];
        for c in o.chunks_mut(8) {
            let v = self.next().to_le_bytes();
            c.copy_from_slice(&v[..c.len()]);
        }
        o
    }
}

enum Sk {
    L44(ml_dsa_44::MLDSA44SigningKey),
    L65(ml_dsa_65::MLDSA65SigningKey),
    L87(ml_dsa_87::MLDSA87SigningKey),
}
struct Key {
    addr: u8,
    pk: Vec<u8>,
    sk: Sk,
}

fn keygen(addr: u8, rng: &mut Rng) -> Key {
    let seed: [u8; 32] = rng.bytes();
    match addr {
        0x12 => {
            let kp = ml_dsa_44::generate_key_pair(seed);
            Key { addr, pk: kp.verification_key.as_ref().to_vec(), sk: Sk::L44(kp.signing_key) }
        }
        0x13 => {
            let kp = ml_dsa_65::generate_key_pair(seed);
            Key { addr, pk: kp.verification_key.as_ref().to_vec(), sk: Sk::L65(kp.signing_key) }
        }
        _ => {
            let kp = ml_dsa_87::generate_key_pair(seed);
            Key { addr, pk: kp.verification_key.as_ref().to_vec(), sk: Sk::L87(kp.signing_key) }
        }
    }
}

fn sign(k: &Key, msg: &[u8], rng: &mut Rng) -> Vec<u8> {
    let r: [u8; 32] = rng.bytes();
    match &k.sk {
        Sk::L44(s) => ml_dsa_44::sign(s, msg, b"", r).unwrap().as_ref().to_vec(),
        Sk::L65(s) => ml_dsa_65::sign(s, msg, b"", r).unwrap().as_ref().to_vec(),
        Sk::L87(s) => ml_dsa_87::sign(s, msg, b"", r).unwrap().as_ref().to_vec(),
    }
}

fn ctilde(addr: u8) -> usize {
    match addr {
        0x12 => 32,
        0x13 => 48,
        _ => 64,
    }
}

struct Out<W: Write> {
    w: W,
    n: usize,
}
impl<W: Write> Out<W> {
    fn rec(&mut self, addr: u8, expected: u8, class: u8, key: u32, msg_len: usize, input: &[u8]) {
        self.w.write_all(&[addr, expected, class]).unwrap();
        self.w.write_all(&key.to_le_bytes()).unwrap();
        self.w.write_all(&(msg_len as u32).to_le_bytes()).unwrap();
        self.w.write_all(&(input.len() as u32).to_le_bytes()).unwrap();
        self.w.write_all(input).unwrap();
        self.n += 1;
    }
}

const LENGTHS: [usize; 41] = [
    0, 1, 2, 31, 32, 33, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 100, 135, 136, 137, 200, 205, 206, 207, 208, 271, 272, 273, 341, 342, 343, 500, 1000, 1023, 1024,
    1025, 2048, 4096, 10000, 102400,
];

fn main() {
    let a: Vec<String> = std::env::args().collect();
    // gen OUT SEED KEYS_PER_LEVEL LENGTH_KEYS INVALID_KEYS
    let out = std::fs::File::create(&a[1]).unwrap();
    let seed: u64 = a[2].parse().unwrap();
    let nkeys: usize = a[3].parse().unwrap();
    let nlen: usize = a[4].parse().unwrap();
    let ninv: usize = a[5].parse().unwrap();
    // signature variance: for the first `nsigkeys` keys, `nsig` more signatures at 0 B and the crafted maximal-hint forms
    let nsigkeys: usize = a.get(6).map(|x| x.parse().unwrap()).unwrap_or(0);
    let nsig: usize = a.get(7).map(|x| x.parse().unwrap()).unwrap_or(0);
    let mut o = Out { w: std::io::BufWriter::new(out), n: 0 };
    for addr in [0x12u8, 0x13, 0x14] {
        let mut rng = Rng(seed ^ ((addr as u64) << 56));
        let (pk_len, sig_len) = match addr {
            0x12 => (1312, 2420),
            0x13 => (1952, 3309),
            _ => (2592, 4627),
        };
        for ki in 0..nkeys {
            let key = keygen(addr, &mut rng);
            assert_eq!(key.pk.len(), pk_len);
            let k = ki as u32;
            // class 1: valid signature, 0 and 32 byte messages (key spread)
            for len in [0usize, 32] {
                let msg = rng.vec(len);
                let sig = sign(&key, &msg, &mut rng);
                assert_eq!(sig.len(), sig_len);
                let input = [key.pk.as_slice(), sig.as_slice(), msg.as_slice()].concat();
                o.rec(addr, 1, 1, k, len, &input);
            }
            // class 2: valid signature over the length list
            if ki < nlen {
                for &len in &LENGTHS {
                    let msg = rng.vec(len);
                    let sig = sign(&key, &msg, &mut rng);
                    let input = [key.pk.as_slice(), sig.as_slice(), msg.as_slice()].concat();
                    o.rec(addr, 1, 2, k, len, &input);
                }
            }
            if ki < nsigkeys {
                let (omega, kk) = match addr {
                    0x12 => (80usize, 4usize),
                    0x13 => (55, 6),
                    _ => (75, 8),
                };
                for _ in 0..nsig {
                    // class 13: another valid signature of the same key (the randomness differs), 0 B
                    let sig = sign(&key, &[], &mut rng);
                    o.rec(addr, 1, 13, k, 0, &[key.pk.as_slice(), sig.as_slice()].concat());
                }
                // class 14: a valid signature whose hint section is replaced by the most hints a hint section can hold (omega of them, spread over the k polynomials, strictly increasing
                // positions in each), at 0 B: the signature is wrong, and the check runs to the end
                for step in [1usize, 3, 7] {
                    let sig = sign(&key, &[], &mut rng);
                    let mut s = sig.clone();
                    let h = sig_len - (omega + kk);
                    for b in &mut s[h..] {
                        *b = 0;
                    }
                    let mut at = 0;
                    for j in 0..kk {
                        let upto = omega * (j + 1) / kk;
                        let mut pos = 0usize;
                        while at < upto {
                            s[h + at] = pos as u8;
                            pos += step;
                            at += 1;
                        }
                        s[h + omega + j] = upto as u8;
                    }
                    o.rec(addr, 0, 14, k, 0, &[key.pk.as_slice(), s.as_slice()].concat());
                }
            }
            // classes 3..: invalid forms of a valid signature
            if ki < ninv {
                for len in [0usize, 32, 1024] {
                    let msg = rng.vec(len);
                    let sig = sign(&key, &msg, &mut rng);
                    let mk = |pk: &[u8], sg: &[u8], m: &[u8]| [pk, sg, m].concat();
                    let ct = ctilde(addr);
                    // 3: flipped bit in c-tilde
                    let mut s = sig.clone();
                    s[0] ^= 1;
                    o.rec(addr, 0, 3, k, len, &mk(&key.pk, &s, &msg));
                    // 4: random c-tilde (the SampleInBall seed): 8 per key and length
                    for _ in 0..8 {
                        let mut s = sig.clone();
                        let c: Vec<u8> = rng.vec(ct);
                        s[..ct].copy_from_slice(&c);
                        o.rec(addr, 0, 4, k, len, &mk(&key.pk, &s, &msg));
                    }
                    // 5: flipped bit in z (middle of the signature)
                    let mut s = sig.clone();
                    let mid = ct + (sig_len - ct) / 4;
                    s[mid] ^= 0x10;
                    o.rec(addr, 0, 5, k, len, &mk(&key.pk, &s, &msg));
                    // 6: flipped bit in the hint part (last byte, and the byte before)
                    let mut s = sig.clone();
                    s[sig_len - 1] ^= 1;
                    o.rec(addr, 0, 6, k, len, &mk(&key.pk, &s, &msg));
                    let mut s = sig.clone();
                    s[sig_len - 80] ^= 1;
                    o.rec(addr, 0, 6, k, len, &mk(&key.pk, &s, &msg));
                    // 7: flipped bit in the key's t1
                    let mut p = key.pk.clone();
                    p[pk_len / 2] ^= 1;
                    o.rec(addr, 0, 7, k, len, &mk(&p, &sig, &msg));
                    // 8: other message
                    let mut m = msg.clone();
                    if m.is_empty() {
                        m.push(1);
                    } else {
                        m[0] ^= 1;
                    }
                    o.rec(addr, 0, 8, k, len, &mk(&key.pk, &sig, &m));
                    // 9: random key and signature bytes (a random rho too)
                    let p = rng.vec(pk_len);
                    let sg = rng.vec(sig_len);
                    o.rec(addr, 0, 9, k, len, &mk(&p, &sg, &msg));
                    // 10: random key (random rho), the valid signature of another key
                    let p = rng.vec(pk_len);
                    o.rec(addr, 0, 10, k, len, &mk(&p, &sig, &msg));
                    // 11: all zero, all ones
                    o.rec(addr, 0, 11, k, len, &mk(&vec![0u8; pk_len], &vec![0u8; sig_len], &msg));
                    o.rec(addr, 0, 11, k, len, &mk(&vec![0xffu8; pk_len], &vec![0xffu8; sig_len], &msg));
                    // 12: the valid signature with its z replaced by zeros (norm check passes), c-tilde and hint kept
                    let mut s = sig.clone();
                    for b in &mut s[ct..sig_len - 80] {
                        *b = 0;
                    }
                    o.rec(addr, 0, 12, k, len, &mk(&key.pk, &s, &msg));
                }
            }
        }
    }
    o.w.flush().unwrap();
    eprintln!("{} cases", o.n);
}
