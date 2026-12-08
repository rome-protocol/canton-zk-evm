-- TRUSTED. Hand-written models of the functions the crate calls that Aeneas's library does not model.
-- Each one is checked by a reviewer against the Rust source named in its comment.
module
public import Aeneas
public import OstiaMldsa.Types
@[expose] public section
open Aeneas Aeneas.Std Result
open ostia_mldsa

/-- `core::num::{u64}::saturating_mul`: the product, capped at `u64::MAX`. Never panics.
    Written exactly as Aeneas's own model of `saturating_add` (Aeneas/Std/Scalar/SaturatingOps.lean). -/
def core.num.U64.saturating_mul (x y : Std.U64) : Result Std.U64 :=
  ok ⟨BitVec.ofNat _ (Min.min (UScalar.max .U64) (x.val * y.val))⟩

/-- `MLDSAVerificationKey::<SIZE>::new(value)`: `Self { value }` (libcrux-ml-dsa 0.0.12 src/types.rs line 18). -/
def libcrux_ml_dsa.types.MLDSAVerificationKey.new {SIZE : Std.Usize} (value : Array Std.U8 SIZE) :
    Result (libcrux_ml_dsa.types.MLDSAVerificationKey SIZE) :=
  ok ⟨value⟩

/-- `MLDSASignature::<SIZE>::new(value)`: `Self { value }` (libcrux-ml-dsa 0.0.12 src/types.rs line 18). -/
def libcrux_ml_dsa.types.MLDSASignature.new {SIZE : Std.Usize} (value : Array Std.U8 SIZE) :
    Result (libcrux_ml_dsa.types.MLDSASignature SIZE) :=
  ok ⟨value⟩

-- The two models below are in the namespace of the crate: the sidecar's translation asks for the same two functions, and the pinned statements of both
-- targets are loaded together (`Challenge.lean`), where one root name cannot be declared twice. The translation resolves the names inside `namespace ostia_mldsa`.
namespace ostia_mldsa

/-- `<Option<T> as PartialEq>::eq` (core/src/option.rs line 2441): two `None`, or two `Some` whose contents are equal by `T`'s `eq`.
    Reached only through the derived `PartialEq` of `Settings`, which no theorem is about. -/
def core.option.Option.Insts.CoreCmpPartialEqOption.eq {T : Type _} (cmpPartialEqInst : core.cmp.PartialEq T T) :
    Option T → Option T → Result Bool
  | none, none => ok true
  | some a, some b => cmpPartialEqInst.eq a b
  | _, _ => ok false

/-- `<Option<T> as Debug>::fmt` (core/src/option.rs line 592): formatting only. Modelled as Aeneas's library models its own `Debug`
    helpers (`Aeneas/Std/Core/Fmt.lean`): it returns `Ok` and the formatter. Reached only through the derived `Debug` of `Settings`. -/
def core.option.Option.Insts.CoreFmtDebug.fmt {T : Type _} (fmtDebugInst : core.fmt.Debug T) :
    Option T → core.fmt.Formatter → Result ((core.result.Result Unit core.fmt.Error) × core.fmt.Formatter) :=
  fun _ f => ok (core.result.Result.Ok (), f)

end ostia_mldsa

namespace Libcrux

instance : Inhabited (core.result.Result Unit libcrux_ml_dsa.types.VerificationError) := ⟨.Ok ()⟩

/-- ML-DSA-44 `Verify(pk, message, context, signature)` of libcrux-ml-dsa 0.0.12 (src/ml_dsa_44.rs line 279).
    Left unspecified: no theorem here depends on what it computes. Modelling it as a function says that it
    returns for every input (no panic) and that its result depends only on its four inputs. -/
opaque verify44 : Array Std.U8 1312#usize → Slice Std.U8 → Slice Std.U8 → Array Std.U8 2420#usize →
  core.result.Result Unit libcrux_ml_dsa.types.VerificationError

/-- ML-DSA-65 `Verify(pk, message, context, signature)` of libcrux-ml-dsa 0.0.12 (src/ml_dsa_65.rs line 279). Same terms as `verify44`. -/
opaque verify65 : Array Std.U8 1952#usize → Slice Std.U8 → Slice Std.U8 → Array Std.U8 3309#usize →
  core.result.Result Unit libcrux_ml_dsa.types.VerificationError

/-- ML-DSA-87 `Verify(pk, message, context, signature)` of libcrux-ml-dsa 0.0.12 (src/ml_dsa_87.rs line 279). Same terms as `verify44`. -/
opaque verify87 : Array Std.U8 2592#usize → Slice Std.U8 → Slice Std.U8 → Array Std.U8 4627#usize →
  core.result.Result Unit libcrux_ml_dsa.types.VerificationError

end Libcrux

/-- `libcrux_ml_dsa::ml_dsa_44::verify`: `verify(verification_key.as_ref(), message, context, signature.as_ref())`. -/
def libcrux_ml_dsa.ml_dsa_44.verify
    (vk : libcrux_ml_dsa.types.MLDSAVerificationKey 1312#usize) (message context : Slice Std.U8)
    (sig : libcrux_ml_dsa.types.MLDSASignature 2420#usize) :
    Result (core.result.Result Unit libcrux_ml_dsa.types.VerificationError) :=
  ok (Libcrux.verify44 vk.value message context sig.value)

/-- `libcrux_ml_dsa::ml_dsa_65::verify`: as `ml_dsa_44::verify`, for ML-DSA-65. -/
def libcrux_ml_dsa.ml_dsa_65.verify
    (vk : libcrux_ml_dsa.types.MLDSAVerificationKey 1952#usize) (message context : Slice Std.U8)
    (sig : libcrux_ml_dsa.types.MLDSASignature 3309#usize) :
    Result (core.result.Result Unit libcrux_ml_dsa.types.VerificationError) :=
  ok (Libcrux.verify65 vk.value message context sig.value)

/-- `libcrux_ml_dsa::ml_dsa_87::verify`: as `ml_dsa_44::verify`, for ML-DSA-87. -/
def libcrux_ml_dsa.ml_dsa_87.verify
    (vk : libcrux_ml_dsa.types.MLDSAVerificationKey 2592#usize) (message context : Slice Std.U8)
    (sig : libcrux_ml_dsa.types.MLDSASignature 4627#usize) :
    Result (core.result.Result Unit libcrux_ml_dsa.types.VerificationError) :=
  ok (Libcrux.verify87 vk.value message context sig.value)
