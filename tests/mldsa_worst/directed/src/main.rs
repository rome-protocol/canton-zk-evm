// Directed search of the two inputs that steer the work of the ML-DSA check, counted natively:
//   rho: ExpandA draws SHAKE128(rho || column || row) for each of the k*l matrix entries in 24-byte chunks (8 candidates of 3 bytes, a candidate >= q is rejected)
//        until 256 are accepted: an entry costs one more chunk for each 8 rejections (or part). Count the chunks over the matrix.
//   c-tilde: SampleInBall reads SHAKE256(c-tilde): 8 bytes of signs, then for each of tau positions a byte j until j <= i: count the bytes drawn.
// usage: mldsa-worst-directed rho LEVEL N THREADS SEED TOP     |     mldsa-worst-directed ctilde LEVEL N THREADS SEED TOP     (LEVEL 44, 65 or 87)
use sha3::digest::{ExtendableOutput, Update, XofReader};
use sha3::{Shake128, Shake256};
use std::sync::{Arc, Mutex};

const Q: u32 = 8_380_417;

fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E3779B97F4A7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
    z ^ (z >> 31)
}

fn dims(level: u32) -> (usize, usize, usize, usize) {
    // (k, l, tau, c-tilde bytes)
    match level {
        44 => (4, 4, 39, 32),
        65 => (6, 5, 49, 48),
        _ => (8, 7, 60, 64),
    }
}

/// Chunks of 24 bytes ExpandA processes for the matrix of rho, and how many entries went past 32 chunks.
fn expand_a_chunks(rho: &[u8; 32], k: usize, l: usize) -> (usize, usize) {
    let mut total = 0;
    let mut entries_over = 0;
    for idx in 0..k * l {
        let (row, col) = (idx / l, idx % l);
        let mut seed = [0u8; 34];
        seed[..32].copy_from_slice(rho);
        seed[32] = col as u8;
        seed[33] = row as u8;
        let mut h = Shake128::default();
        h.update(&seed);
        let mut r = h.finalize_xof();
        let mut buf = [0u8; 840 * 2];
        r.read(&mut buf);
        let mut sampled = 0usize;
        let mut chunks = 0usize;
        for chunk in buf.chunks_exact(24) {
            chunks += 1;
            for t in chunk.chunks_exact(3) {
                let v = ((t[2] as u32) << 16 | (t[1] as u32) << 8 | t[0] as u32) & 0x7F_FFFF;
                if v < Q {
                    sampled += 1;
                }
            }
            if sampled >= 256 {
                break;
            }
        }
        total += chunks;
        entries_over += usize::from(chunks > 32);
    }
    (total, entries_over)
}

/// Bytes SampleInBall draws from SHAKE256(c-tilde): 8 for the signs and one for each accepted position and each rejected draw.
fn sample_in_ball_bytes(ct: &[u8], tau: usize) -> usize {
    let mut h = Shake256::default();
    h.update(ct);
    let mut r = h.finalize_xof();
    let mut buf = [0u8; 136 * 4];
    r.read(&mut buf);
    let mut pos = 8usize;
    for i in (256 - tau)..256 {
        loop {
            let j = buf[pos] as usize;
            pos += 1;
            if j <= i {
                break;
            }
        }
    }
    pos
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mode = a[1].as_str();
    let level: u32 = a[2].parse().unwrap();
    let n: u64 = a[3].parse().unwrap();
    let threads: u64 = a[4].parse().unwrap();
    let seed: u64 = a[5].parse().unwrap();
    let top: usize = a[6].parse().unwrap();
    let (k, l, tau, ctb) = dims(level);
    let best: Arc<Mutex<Vec<(usize, Vec<u8>)>>> = Arc::new(Mutex::new(Vec::new()));
    let hist: Arc<Mutex<std::collections::BTreeMap<usize, u64>>> = Arc::new(Mutex::new(Default::default()));
    let mut hs = vec![];
    for t in 0..threads {
        let best = best.clone();
        let hist = hist.clone();
        let mode = mode.to_string();
        hs.push(std::thread::spawn(move || {
            let mut st = seed ^ (t + 1).wrapping_mul(0xD1B54A32D192ED03);
            let mut local: Vec<(usize, Vec<u8>)> = Vec::new();
            let mut lh: std::collections::BTreeMap<usize, u64> = Default::default();
            let per = n / threads;
            for _ in 0..per {
                let (score, bytes) = if mode == "rho" {
                    let mut rho = [0u8; 32];
                    for c in rho.chunks_mut(8) {
                        c.copy_from_slice(&splitmix(&mut st).to_le_bytes());
                    }
                    let (chunks, _) = expand_a_chunks(&rho, k, l);
                    (chunks - 32 * k * l, rho.to_vec())
                } else {
                    let mut ct = vec![0u8; ctb];
                    for c in ct.chunks_mut(8) {
                        let v = splitmix(&mut st).to_le_bytes();
                        c.copy_from_slice(&v[..c.len()]);
                    }
                    (sample_in_ball_bytes(&ct, tau) - 8 - tau, ct)
                };
                *lh.entry(score).or_insert(0) += 1;
                if local.len() < top || score > local.last().map(|x| x.0).unwrap_or(0) {
                    local.push((score, bytes));
                    local.sort_by(|x, y| y.0.cmp(&x.0));
                    local.truncate(top);
                }
            }
            let mut b = best.lock().unwrap();
            b.extend(local);
            b.sort_by(|x, y| y.0.cmp(&x.0));
            b.truncate(top);
            let mut h = hist.lock().unwrap();
            for (k, v) in lh {
                *h.entry(k).or_insert(0) += v;
            }
        }));
    }
    for h in hs {
        h.join().unwrap();
    }
    let h = hist.lock().unwrap();
    eprintln!("{mode} level {level}: {n} tried; histogram of the score (extra chunks over {} entries, or rejected bytes): {:?}", k * l, h);
    for (s, b) in best.lock().unwrap().iter() {
        println!("{} {}", s, b.iter().map(|x| format!("{x:02x}")).collect::<String>());
    }
}
