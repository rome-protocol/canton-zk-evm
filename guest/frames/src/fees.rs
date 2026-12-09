// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The fee budget, the settlement, the block-gas comparison and the new-account test (in `ostia-frames-proved`).

pub use ostia_frames_proved::fees::{
    block_gas_used, fees, fits_block, is_dead, settle, value_charge, Fees, Settlement,
};
