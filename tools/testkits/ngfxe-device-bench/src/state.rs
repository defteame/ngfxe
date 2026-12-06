// SPDX-License-Identifier: MPL-2.0

//! The state round trip a model's test ends with.

use core::fmt::Debug;
use ngfxe_emu_state::Visit;

/// The state round trip: `a` saved as the section `what`, the stream loaded into its twin `b` (built the same way),
/// `b` saved again; the load consumes the section exactly, the two streams are byte-identical, and the twins are
/// equal. Returns the saved bytes.
pub fn round_trip<T: Visit + PartialEq + Debug>(what: &str, a: &mut T, b: &mut T) -> Vec<u8> {
    let sa = round_trip_bytes(what, a, b);
    assert_eq!(a, b, "{what}: the state differs after the restore");
    sa
}

/// [`round_trip`] for a model without equality (a context, a section over borrowed parts): the load consumes the
/// section exactly and the twin saves the same bytes.
pub fn round_trip_bytes<T: Visit + ?Sized>(what: &str, a: &mut T, b: &mut T) -> Vec<u8> {
    let sa = ngfxe_emu_state::save(what, a).unwrap_or_else(|e| panic!("{what}: save failed: {e:?}"));
    ngfxe_emu_state::load(what, b, &sa).unwrap_or_else(|e| panic!("{what}: load failed: {e:?}"));
    let sb = ngfxe_emu_state::save(what, b).unwrap_or_else(|e| panic!("{what}: re-save failed: {e:?}"));
    assert_eq!(sa, sb, "{what}: the twin saves differently");
    sa
}
