// Directed cases: the keys whose rho and the signatures whose c-tilde were picked by mldsa-worst-directed, with the same layout of records as mldsa-worst-gen.
//   mldsa-worst-gen-directed OUT SEED DIR NRAND      DIR holds rho44.txt rho65.txt rho87.txt ct44.txt ct65.txt ct87.txt, each line "score hex"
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
    fn vec(&mut self, n: usize) -> Vec<u8> {
        let mut o = vec![0u8; n];
        for c in o.chunks_mut(8) {
            let v = self.next().to_le_bytes();
            c.copy_from_slice(&v[..c.len()]);
        }
        o
    }
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

fn lines(path: &str) -> Vec<(u32, Vec<u8>)> {
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|l| !l.is_empty())
        .map(|l| {
            let mut it = l.split(' ');
            (it.next().unwrap().parse().unwrap(), unhex(it.next().unwrap()))
        })
        .collect()
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut out = std::io::BufWriter::new(std::fs::File::create(&a[1]).unwrap());
    let seed: u64 = a[2].parse().unwrap();
    let dir = &a[3];
    let nrand: usize = a[4].parse().unwrap();
    let mut rec = |addr: u8, class: u8, key: u32, input: &[u8]| {
        out.write_all(&[addr, 0, class]).unwrap();
        out.write_all(&key.to_le_bytes()).unwrap();
        out.write_all(&0u32.to_le_bytes()).unwrap();
        out.write_all(&(input.len() as u32).to_le_bytes()).unwrap();
        out.write_all(input).unwrap();
    };
    for (addr, level, pk_len, ct_len) in [(0x12u8, 44, 1312usize, 32usize), (0x13, 65, 1952, 48), (0x14, 87, 2592, 64)] {
        let mut rng = Rng(seed ^ ((addr as u64) << 56));
        let k0: [u8; 32] = rng.vec(32).try_into().unwrap();
        let (pk0, sig0) = match level {
            44 => {
                let kp = ml_dsa_44::generate_key_pair(k0);
                (kp.verification_key.as_ref().to_vec(), ml_dsa_44::sign(&kp.signing_key, b"", b"", [3u8; 32]).unwrap().as_ref().to_vec())
            }
            65 => {
                let kp = ml_dsa_65::generate_key_pair(k0);
                (kp.verification_key.as_ref().to_vec(), ml_dsa_65::sign(&kp.signing_key, b"", b"", [3u8; 32]).unwrap().as_ref().to_vec())
            }
            _ => {
                let kp = ml_dsa_87::generate_key_pair(k0);
                (kp.verification_key.as_ref().to_vec(), ml_dsa_87::sign(&kp.signing_key, b"", b"", [3u8; 32]).unwrap().as_ref().to_vec())
            }
        };
        assert_eq!(pk0.len(), pk_len);
        let rhos = lines(&format!("{dir}/rho{level}.txt"));
        let cts = lines(&format!("{dir}/ct{level}.txt"));
        // class 15: a key of the given rho (the rest of the key random), the signature of another key: the check runs to its end and refuses
        let key_with = |rho: &[u8], rng: &mut Rng| -> Vec<u8> {
            let mut p = rho.to_vec();
            p.extend(rng.vec(pk_len - 32));
            p
        };
        for (score, rho) in &rhos {
            let p = key_with(rho, &mut rng);
            rec(addr, 15, *score, &[p.as_slice(), sig0.as_slice()].concat());
        }
        for i in 0..nrand {
            let rho = rng.vec(32);
            let p = key_with(&rho, &mut rng);
            rec(addr, 18, i as u32, &[p.as_slice(), sig0.as_slice()].concat());
        }
        // class 16: the signature's c-tilde replaced by a picked one
        for (score, ct) in &cts {
            let mut s = sig0.clone();
            s[..ct_len].copy_from_slice(ct);
            rec(addr, 16, *score, &[pk0.as_slice(), s.as_slice()].concat());
        }
        for i in 0..nrand {
            let ct = rng.vec(ct_len);
            let mut s = sig0.clone();
            s[..ct_len].copy_from_slice(&ct);
            rec(addr, 19, i as u32, &[pk0.as_slice(), s.as_slice()].concat());
        }
        // class 17: the best rho and the best c-tilde together
        for (rs, rho) in rhos.iter().take(10) {
            for (cs, ct) in cts.iter().take(3) {
                let p = key_with(rho, &mut rng);
                let mut s = sig0.clone();
                s[..ct_len].copy_from_slice(ct);
                rec(addr, 17, rs * 1000 + cs, &[p.as_slice(), s.as_slice()].concat());
            }
        }
    }
}
