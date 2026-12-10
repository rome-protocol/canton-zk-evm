# The worst-case search of the ML-DSA prices

The prices of the EIP-8141 release (`guest/mldsa/README.md`, "Gas by block time") are the cost of one check in ZisK's emulator on the build with libcrux-sha3's Keccak-f routed to the
accelerator (`guest/README.md`), divided by 2,669.6 cost units per gas, plus a margin. The margin comes from this search: the highest cost found above the price at the input's
length (the 0 B figure plus 6 gas for each message word), converted to gas and rounded up, plus 16 gas for one more accelerated permutation (41,513 units).

`run.sh` runs it; it needs ZisK and the work folder of `tests/keccak_route_zisk.sh --measure` (the routed build). What it does:

| Step | What | Files |
|---|---|---|
| keys and signatures | random keys with valid signatures at 0 and 32 B (class 1); valid signatures at 41 message lengths around the SHAKE block boundaries, 0 to 100 KB (class 2); six keys with 300 more signatures each (class 13); the largest hint section a signature can hold (class 14) | `gen/src/main.rs` |
| invalid forms | for each of 80 keys at 0, 32 and 1,024 B: a flipped bit in the challenge, in z, in the hint section, in the key; random challenges; another message; random bytes; all zeros and all ones; z replaced by zeros (classes 3 to 12) | `gen/src/main.rs` |
| directed search | what the check does depends on the key's seed (the matrix is drawn from SHAKE128 of it by rejection sampling: one more 24-byte chunk for a draw that is rejected) and on the signature's challenge (SampleInBall draws from SHAKE256 by rejection). `directed` counts both natively, for random seeds and challenges, and keeps the highest counts | `directed/src/main.rs` |
| directed cases | a key of the best seed with the signature of another key (class 15), random seeds as the control (18), the best challenges (16) and random challenges (19), the best seed and challenge together (17) | `gen/src/directed.rs` |
| the emulator | each case is run for 1 check and for 2 checks in the routed guest's measuring mode and the cost is the difference of the two totals, so the read of the input cancels | `search.py` |
| tables | the highest excess over the price by level, class and message length | `analyze.py`, `analyze_directed.py` |

The case file of `gen` is a list of records: address, expected word, class, key number, message length, input length and the input.

`verifier_path/` measures the work of a protocol verifier (the hash of the key, the compare, the copy and the check) on the same build: `patch_guest.py` adds a mode that runs the frame crate's `verify_claim` to a copy of `guest/keccak-route`, and `claim_input.py` writes its input from a vector of `guest/mldsa/vectors/mldsa.json`.

Results are in `guest/mldsa/README.md`.
