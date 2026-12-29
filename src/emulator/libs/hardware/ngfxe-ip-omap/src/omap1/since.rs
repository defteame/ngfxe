// SPDX-License-Identifier: MPL-2.0

//! State a section's version 1 did not save.

use ngfxe_emu_state::{Visit, Visitor};

/// A field new in version 2 of its section. Read from version 1 it is its default, which the block's own code takes for
/// what that version had.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SinceTwo<T>(pub T);

impl<T: Visit + Default> Visit for SinceTwo<T> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        if v.saved_version() == Some(1) {
            self.0 = T::default();
        } else {
            self.0.visit(v);
        }
    }
}
