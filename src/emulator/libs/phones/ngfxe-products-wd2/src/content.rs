// SPDX-License-Identifier: MPL-2.0

//! The family's flat caps index (`ngfxe_desc::content`): every registered build's [`ContentCaps`]. No build of the
//! family has its content measured yet, so the index is empty; once one is, it is made from the builds as the other
//! families' indexes are.

use ngfxe_desc::content::ContentCaps;

/// Every registered build's caps, in the catalogue's order: none yet.
pub static CAPS: &[&ContentCaps] = &[];
