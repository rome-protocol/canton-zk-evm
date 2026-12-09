-- TRUSTED. Hand-written models of the functions the crate calls that Aeneas's library does not model.
-- Each one is reached only through a derived `Clone`, `PartialEq`, `Default` or `Debug` of a type of the crate, and each is checked by a reviewer
-- against the Rust source named in its comment. No decision of the crate calls one.
module
public import Aeneas
public import OstiaFramesProved.Types
@[expose] public section
open Aeneas Aeneas.Std Result
open ostia_frames_proved

-- All of them are in the namespace of the crate: the pinned statements of every target are loaded together (`Challenge.lean`), where one root name cannot
-- be declared twice, and the translations of the other crates ask for some of the same functions.
namespace ostia_frames_proved

/-- `<bool as PartialEq>::ne` (core/src/cmp.rs line 2166): the two differ. -/
def Bool.Insts.CoreCmpPartialEqBool.ne (a b : Bool) : Result Bool := ok (a != b)

/-- `Formatter::debug_c_like_enum_write_str` (core/src/fmt/mod.rs line 2669): formatting only. Modelled as Aeneas's library models its own `Debug`
    helpers (`Aeneas/Std/Core/Fmt.lean`): it returns `Ok` and the formatter. -/
def core.fmt.Formatter.debug_c_like_enum_write_str (f : core.fmt.Formatter) (_ : Str) (_ : Std.Usize) :
    Result ((core.result.Result Unit core.fmt.Error) × core.fmt.Formatter) :=
  ok (core.result.Result.Ok (), f)

/-- `<Option<T> as Debug>::fmt` (core/src/option.rs line 592): formatting only, as above. -/
def core.option.Option.Insts.CoreFmtDebug.fmt {T : Type _} (_ : core.fmt.Debug T) :
    Option T → core.fmt.Formatter → Result ((core.result.Result Unit core.fmt.Error) × core.fmt.Formatter) :=
  fun _ f => ok (core.result.Result.Ok (), f)

/-- `<Option<T> as Clone>::clone` (core/src/option.rs line 2278): `None`, or `Some` of the clone of the contents. -/
def core.option.Option.Insts.CoreCloneClone.clone {T : Type _} (cloneInst : core.clone.Clone T) :
    Option T → Result (Option T)
  | none => ok none
  | some a => do
    let b ← cloneInst.clone a
    ok (some b)

/-- `<Option<T> as Default>::default` (core/src/option.rs line 2314): `None`. -/
def core.option.Option.Insts.CoreDefaultDefault.default (T : Type _) : Result (Option T) := ok none

/-- `<Option<T> as PartialEq>::eq` (core/src/option.rs line 2441): two `None`, or two `Some` whose contents are equal by `T`'s `eq`. -/
def core.option.Option.Insts.CoreCmpPartialEqOption.eq {T : Type _} (cmpPartialEqInst : core.cmp.PartialEq T T) :
    Option T → Option T → Result Bool
  | none, none => ok true
  | some a, some b => cmpPartialEqInst.eq a b
  | _, _ => ok false

end ostia_frames_proved
