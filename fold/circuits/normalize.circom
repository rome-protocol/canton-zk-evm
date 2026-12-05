// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
include "hash/blake3/linearhash.circom";

// NormalizePublics (fold/SPEC.md section 8): a leaf with public slots P and free inputs X as a
// window of one block: accIn = X, accOut = H(X || P), count = 1, the program key and the root,
// zeros after. ZisK's recurser computes it for a fold's outputs as well and keeps it only for a
// leaf, so no constraint here can fail. Its free outputs are zeros: AggregatePublics uses none.
template NormalizePublics(nFreeInputs) {
    signal input publics[ZISK_PUBLICS()];
    signal input free_inputs[nFreeInputs];
    signal output recurser_publics[ZISK_PUBLICS()];
    signal output free_outputs[nFreeInputs];

    assert(nFreeInputs == 4);

    // The one key on the allow-list (fold/PINS FOLD_PROGRAM_VK) and the root of the release's final
    // circuit that the recurser checks a leaf under (FOLD_LEAF_ROOT_C), four words each (SPEC.md 4).
    var PROGRAM_VK[4] = [370857447299442985, 8242914788735805591, 17048545573118486147, 18343014878869722409];
    var ROOT_C[4] = [17146226293136250724, 16833344589786796689, 10321050178608571017, 2095991909911874349];

    // H of SPEC.md section 5 over the 68 elements X || P, as ZisK's recurser example calls it.
    component h = LinearHash(68, 2, 1);
    for (var i = 0; i < 4; i++) {
        h.in[i][0] <== free_inputs[i];
    }
    for (var i = 0; i < 64; i++) {
        h.in[4 + i][0] <== publics[i];
    }

    for (var i = 0; i < 4; i++) {
        recurser_publics[i] <== free_inputs[i];
        recurser_publics[4 + i] <== h.out[i];
        recurser_publics[9 + i] <== PROGRAM_VK[i];
        recurser_publics[13 + i] <== ROOT_C[i];
        free_outputs[i] <== 0;
    }
    recurser_publics[8] <== 1;
    for (var i = 17; i < ZISK_PUBLICS(); i++) {
        recurser_publics[i] <== 0;
    }
}
