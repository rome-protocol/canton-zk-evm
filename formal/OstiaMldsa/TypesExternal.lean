-- TRUSTED. Hand-written model of the two libcrux-ml-dsa 0.0.12 types the crate uses.
-- Mirrors libcrux-ml-dsa 0.0.12 src/types.rs lines 3-42: `struct $name<const SIZE: usize> { value: [u8; SIZE] }`.
module
public import Aeneas
@[expose] public section
open Aeneas Aeneas.Std

/-- `libcrux_ml_dsa::types::MLDSAVerificationKey<SIZE>`: a wrapper of `[u8; SIZE]`. -/
structure libcrux_ml_dsa.types.MLDSAVerificationKey (SIZE : Std.Usize) where
  value : Array Std.U8 SIZE

/-- `libcrux_ml_dsa::types::MLDSASignature<SIZE>`: a wrapper of `[u8; SIZE]`. -/
structure libcrux_ml_dsa.types.MLDSASignature (SIZE : Std.Usize) where
  value : Array Std.U8 SIZE
