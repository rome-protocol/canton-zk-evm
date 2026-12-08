-- TRUSTED. Hand-written models of the two standard-library functions that the derived `PartialEq` and `Debug` of `Key` call
-- (its `until_block` is an `Option<u64>`) and that Aeneas's library does not model. Checked by a reviewer against the Rust
-- source named in each comment. No decision of select.rs calls either of them: it compares ranges with `match`.
module
public import Aeneas
public import OstiaSelect.Types
@[expose] public section
open Aeneas Aeneas.Std Result

/-- `<Option<T> as PartialEq>::eq` (core/src/option.rs): two `None`s are equal, two `Some`s are equal when their contents are,
    and a `None` and a `Some` are not. -/
def core.option.Option.Insts.CoreCmpPartialEqOption.eq {T : Type _} (cmpPartialEqInst : core.cmp.PartialEq T T) :
    Option T → Option T → Result Bool
  | none, none => ok true
  | some a, some b => cmpPartialEqInst.eq a b
  | _, _ => ok false

/-- `<Option<T> as Debug>::fmt` (core/src/option.rs): writes the text of the value to the formatter. Only the derived
    `Debug` of `Key` calls it, to print an error message; modelled as writing nothing. -/
def core.option.Option.Insts.CoreFmtDebug.fmt {T : Type _} (_fmtDebugInst : core.fmt.Debug T) :
    Option T → core.fmt.Formatter → Result ((core.result.Result Unit core.fmt.Error) × core.fmt.Formatter)
  | _, f => ok (core.result.Result.Ok (), f)
