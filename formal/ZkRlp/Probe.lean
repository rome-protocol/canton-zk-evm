-- Needs no review (see Proofs.lean). Prints what the Aeneas library says of the specifications this directory's proofs use. Not part of the proofs.
import ZkRlp.Funs
open Aeneas Aeneas.Std Result ControlFlow

#print Aeneas.Std.WP.spec
#check @Aeneas.Std.WP.spec_ok
#check @Aeneas.Std.WP.spec_bind
#check @Aeneas.Std.WP.spec_mono
#check @Aeneas.Std.WP.spec_equiv_exec
#check @Aeneas.Std.alloc.vec.Vec.push_spec
#check @Aeneas.Std.alloc.vec.Vec.index_usize_spec
#check @Aeneas.Std.Vec.index_usize_spec
#check @Aeneas.Std.Slice.index_usize_spec
#check @Aeneas.Std.core.slice.index.Slice.index_RangeUsize_spec
#check @Aeneas.Std.alloc.vec.Vec.index_RangeFrom_spec
#check @Aeneas.Std.core.array.TryFromArrayCopySlice.try_from_spec
#check @Aeneas.Std.alloc.vec.Vec.extend_from_slice_spec
#print Aeneas.Std.List.slice
#check @Aeneas.Std.alloc.vec.Vec.index_RangeFrom
#print Aeneas.Std.alloc.vec.Vec.extend_from_slice
