# The worst-case search of the ML-DSA prices

The prices of the EIP-8141 release (`guest/mldsa/README.md`, "Gas by block time") are the cost of one check in ZisK's emulator on the build with libcrux-sha3's Keccak-f routed to the
accelerator (`guest/README.md`), divided by 2,669.6 cost units per gas, plus a margin. The margin comes from this search: the highest cost found above the price at the input's
length (the 0 B figure plus 6 gas for each message word), converted to gas and rounded up, plus 16 gas for one more accelerated permutation (41,513 units), plus a tail allowance
for what a longer key search would find (below): 40 + 16 + 15 = 71 at ML-DSA-44, 50 + 16 + 25 = 91 at -65 and 84 + 16 + 35 = 135 at -87, so the search gives 23,906, 37,287 and 56,743. The prices of the release are 24,057, 37,380 and 56,743 (raised where one call in a real block cost more, see `../../guest/mldsa/README.md`), and `test_tail.py` checks they are at or above the search's.

`run.sh` runs it; it needs ZisK and the work folder of `tests/keccak_route_zisk.sh --measure` (the routed build). What it does:

| Step | What | Files |
|---|---|---|
| keys and signatures | random keys with valid signatures at 0 and 32 B (class 1); valid signatures at 41 message lengths around the SHAKE block boundaries, 0 to 100 KB (class 2); six keys with 300 more signatures each (class 13); the largest hint section a signature can hold (class 14) | `gen/src/main.rs` |
| invalid forms | for each of 80 keys at 0, 32 and 1,024 B: a flipped bit in the challenge, in z, in the hint section, in the key; random challenges; another message; random bytes; all zeros and all ones; z replaced by zeros (classes 3 to 12) | `gen/src/main.rs` |
| directed search | what the check does depends on the key's seed (the matrix is drawn from SHAKE128 of it by rejection sampling: one more 24-byte chunk for a draw that is rejected) and on the signature's challenge (SampleInBall draws from SHAKE256 by rejection). `directed` counts both natively, for random seeds and challenges, and keeps the highest counts | `directed/src/main.rs` |
| directed cases | a key of the best seed with the signature of another key (class 15), random seeds as the control (18), the best challenges (16) and random challenges (19), the best seed and challenge together (17) | `gen/src/directed.rs` |
| the emulator | each case is run for 1 check and for 2 checks in the routed guest's measuring mode and the cost is the difference of the two totals, so the read of the input cancels | `search.py` |
| tables | the highest excess over the price by level, class and message length, and the margin with the tail allowance (`analyze.py` reads the three case files together) | `analyze.py`, `analyze_directed.py` |
| tail allowance | the exact distributions of the two scores, taken to 2^40 tries, the histograms of the directed search as their check | `tail.py`, `test_tail.py`, `data/` |

The case file of `gen` is a list of records: address, expected word, class, key number, message length, input length and the input.

`verifier_path/` measures the work of a protocol verifier (the hash of the key, the compare, the copy and the check) on the same build: `patch_guest.py` adds a mode that runs the frame crate's `verify_claim` to a copy of `guest/keccak-route`, and `claim_input.py` writes its input from a vector of `guest/mldsa/vectors/mldsa.json`, or at level `slh128s` (`0x7715`) from one of `guest/slhdsa/vectors/slhdsa.json`; `patch_guest.py`'s mode then takes the SLH-DSA settings and `0x7715`'s gas from the record.

## The tail allowance

The search is a measurement: a longer search over key seeds and challenges finds one that costs a little more. The allowance is what a search of 2^40 tries would add to the highest cost the search found, so that no key a search could realistically find is cheaper to prove per gas than the rule allows. `directed` writes, for each level and each input, a histogram of the score of every try (`rho<level>.hist`: the extra 24-byte SHAKE128 chunks ExpandA draws over the k x l matrix entries of a random key seed; `ctilde<level>.hist`: the bytes SampleInBall rejects for a random challenge); the ones the prices were made from are in `data/`. Both scores have an exact distribution, and `tail.py [DIR]` works the allowance out from it:

1. A matrix entry draws 24-byte chunks (eight 23-bit candidates each) until 256 candidates are below q = 8,380,417; a candidate is rejected with probability 8191 / 2^23. The entry needs m extra chunks or fewer with probability P(Bin(256 + 8m, 8191 / 2^23) <= 8m), and the score of a key seed is that distribution convolved k x l times (16, 30 and 56 entries): about a binomial of k x l tries with probability 0.221271. SampleInBall draws a byte for each i from 256 - tau to 255 and rejects it when it is above i, so the rejected bytes of one i are a geometric count with rejection probability (255 - i) / 256; the score of a challenge is the sum over the tau values of i (39, 49 and 60);
2. S_40, the highest score a search of 2^40 tries is expected to find, is the highest score whose probability of that score or above, times 2^40, is at least 1: 16, 25 and 37 extra chunks for the key seeds at -44, -65 and -87 against the 14, 21 and 30 the search found (2, 4 and 7 steps), and 26, 33 and 41 rejected bytes for the challenges against the 22, 29 and 36 found (4, 4 and 5 steps);
3. a step is priced at the cost slope of the directed run: 12,300 cost units for an extra chunk (12,081, 7,951 and 12,233 measured at the three levels; one chunk in seven costs an accelerated permutation, 5,930 units of it) and 1,300 for a rejected challenge byte (106, 1,189 and 206 measured), at 2,669.6 units per gas: 11.16, 20.38 and 34.69 gas;
4. the allowance is rounded up to the next multiple of 5 gas: **15, 25 and 35**;
5. the histograms are the check: every bin with 1,000 or more expected tries is within 5 standard deviations (Poisson) of the exact distribution, and `tail.py` stops otherwise (the largest is 3.5).

`analyze.py` takes its allowance (`TAIL`) from `tail.py` and prints the margin and the price from it. `test_tail.py` holds the figures and the prices made from them (`guest/mldsa/vectors/mldsa-prices.json`), and `tests/static.sh` runs it. A search that finds a score above S_40 moves the prices; the figures are not a proof, and one key-seed step is 4.6 gas.

Results are in `guest/mldsa/README.md`.
