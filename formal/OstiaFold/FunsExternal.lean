-- TRUSTED. Hand-written model of the one function of the Rust standard library that the derived `Debug` of `Refusal` calls and that Aeneas's
-- library does not model. Checked by a reviewer against the Rust source named in the comment. No decision of the proved code calls it.
module
public import Aeneas
public import OstiaFold.Types
@[expose] public section
open Aeneas Aeneas.Std Result

/-- `Formatter::debug_c_like_enum_write_str` (core/src/fmt/mod.rs): writes the name of a variant (a slice of the text of all the names, from `start`) to the formatter. Only the derived `Debug` of `Refusal`
    calls it, to print a refusal; modelled as writing nothing. -/
def core.fmt.Formatter.debug_c_like_enum_write_str (f : core.fmt.Formatter) (_names : Str) (_start : Std.Usize) :
    Result ((core.result.Result Unit core.fmt.Error) × core.fmt.Formatter) :=
  ok (core.result.Result.Ok (), f)
