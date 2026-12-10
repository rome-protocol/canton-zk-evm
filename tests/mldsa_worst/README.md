# The worst-case search of the ML-DSA prices

The prices of the EIP-8141 release (`guest/mldsa/README.md`, "Gas by block time") are the cost of one check in ZisK's emulator on the build with libcrux-sha3's Keccak-f routed to the
accelerator (`guest/README.md`), divided by 2,669.6 cost units per gas, plus a margin. The margin comes from this search: the highest cost found above the price at the input's
length (the 0 B figure plus 6 gas for each message word), converted to gas and rounded up, plus 16 gas for one more accelerated permutation (41,513 units), plus a tail allowance
for what a longer key search would find (below): 40 + 16 + 15 = 71 at ML-DSA-44, 50 + 16 + 15 = 81 at -65 and 84 + 16 + 30 = 130 at -87, so the prices are 23,906, 37,277 and 56,738.

`run.sh` runs it; it needs ZisK and the work folder of `tests/keccak_route_zisk.sh --measure` (the routed build). What it does:

| Step | What | Files |
|---|---|---|
| keys and signatures | random keys with valid signatures at 0 and 32 B (class 1); valid signatures at 41 message lengths around the SHAKE block boundaries, 0 to 100 KB (class 2); six keys with 300 more signatures each (class 13); the largest hint section a signature can hold (class 14) | `gen/src/main.rs` |
| invalid forms | for each of 80 keys at 0, 32 and 1,024 B: a flipped bit in the challenge, in z, in the hint section, in the key; random challenges; another message; random bytes; all zeros and all ones; z replaced by zeros (classes 3 to 12) | `gen/src/main.rs` |
| directed search | what the check does depends on the key's seed (the matrix is drawn from SHAKE128 of it by rejection sampling: one more 24-byte chunk for a draw that is rejected) and on the signature's challenge (SampleInBall draws from SHAKE256 by rejection). `directed` counts both natively, for random seeds and challenges, and keeps the highest counts | `directed/src/main.rs` |
| directed cases | a key of the best seed with the signature of another key (class 15), random seeds as the control (18), the best challenges (16) and random challenges (19), the best seed and challenge together (17) | `gen/src/directed.rs` |
| the emulator | each case is run for 1 check and for 2 checks in the routed guest's measuring mode and the cost is the difference of the two totals, so the read of the input cancels | `search.py` |
| tables | the highest excess over the price by level, class and message length, and the margin with the tail allowance (`analyze.py` reads the three case files together) | `analyze.py`, `analyze_directed.py` |
| tail allowance | the histograms of the directed search extrapolated to 2^40 tries | `tail.py`, `data/` |

The case file of `gen` is a list of records: address, expected word, class, key number, message length, input length and the input.

`verifier_path/` measures the work of a protocol verifier (the hash of the key, the compare, the copy and the check) on the same build: `patch_guest.py` adds a mode that runs the frame crate's `verify_claim` to a copy of `guest/keccak-route`, and `claim_input.py` writes its input from a vector of `guest/mldsa/vectors/mldsa.json`.

## The tail allowance

The search is a measurement: a longer search over key seeds finds a key that costs a little more. The allowance is what a search of 2^40 tries would add to the highest cost the search found, so that no key a search could realistically find is cheaper to prove per gas than the rule allows. `directed` writes, for each level and each input, a histogram of the score of every try (`rho<level>.hist`: the extra 24-byte SHAKE128 chunks ExpandA draws over the k x l matrix entries of a random key seed; `ctilde<level>.hist`: the bytes SampleInBall rejects for a random challenge); the ones the prices were made from are in `data/`. `tail.py [DIR]` works the allowance out:

1. the tail of each histogram, from its mode up and over the scores with at least 100 tries, is fitted by a parabola in the logarithm of the count (weights = the counts, the variance of the log of a Poisson count being 1 / count): the tail of a sum of many small rejection counts is normal in shape, and a parabola in the log is that shape;
2. the expected count of each score in 2^40 tries is the fitted count times 2^40 / tries; the highest score whose expected tail count is at least 1 is what a search of that size finds: 17, 24 and 36 extra chunks for the key seeds at -44, -65 and -87 against the 14, 21 and 30 the search found (3, 3 and 6 steps), and no more than found for the challenges;
3. a step is priced at the cost slope of the directed run: 12,300 cost units for an extra chunk (12,081, 7,951 and 12,233 measured at the three levels; one chunk in seven costs an accelerated permutation, 5,930 units of it) and 1,300 for a rejected challenge byte (106, 1,189 and 206 measured), at 2,669.6 units per gas: 13.8, 13.8 and 27.6 gas;
4. the allowance is rounded up to the next multiple of 5 gas: **15, 15 and 30**.

`analyze.py` holds the three figures (`TAIL`) and prints the margin and the price from them. A longer search than the one in `data/` (or a better fit) that moves the extrapolated figure past the allowance moves the prices; the figures are not a proof, and one step is 4.6 gas.

Results are in `guest/mldsa/README.md`.
