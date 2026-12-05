// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol

// AggregatePublics (fold/SPEC.md section 8): A then B, each a normalized leaf or the outputs of a
// fold, as one proof of the leaves of both. B must start where A ends and carry A's program key
// and root; the result starts where A starts, ends where B ends and counts the leaves of both.
// It hashes nothing and uses no free value.
template AggregatePublics(nFreeInputs, nPublicsAgg) {
    signal output aggregated_publics[nPublicsAgg];
    signal input a_publics[ZISK_PUBLICS()];
    signal input b_publics[ZISK_PUBLICS()];
    signal input free_inputs_a[nFreeInputs];
    signal input free_inputs_b[nFreeInputs];

    assert(nFreeInputs == 4);
    assert(nPublicsAgg == 17);

    // Outputs 0 to 3 accIn, 4 to 7 accOut, 8 count, 9 to 12 programVK, 13 to 16 rootC (SPEC.md 7).
    for (var i = 0; i < 4; i++) {
        a_publics[4 + i] === b_publics[i];
        a_publics[9 + i] === b_publics[9 + i];
        a_publics[13 + i] === b_publics[13 + i];
    }

    for (var i = 0; i < 4; i++) {
        aggregated_publics[i] <== a_publics[i];
        aggregated_publics[4 + i] <== b_publics[4 + i];
        aggregated_publics[9 + i] <== a_publics[9 + i];
        aggregated_publics[13 + i] <== a_publics[13 + i];
    }
    aggregated_publics[8] <== a_publics[8] + b_publics[8];

    for (var i = 0; i < ZISK_PUBLICS(); i++) {
        _ <== a_publics[i];
        _ <== b_publics[i];
    }
    for (var i = 0; i < nFreeInputs; i++) {
        _ <== free_inputs_a[i];
        _ <== free_inputs_b[i];
    }
}
