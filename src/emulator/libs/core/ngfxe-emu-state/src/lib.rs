// SPDX-License-Identifier: MPL-2.0

//! Machine state: the visitors, the section registry, the D4SN snapshot file, the rewind ring, and `#[derive(Visit)]`.
//!
//! **Own visitors and file format, not serde: snapshots keep the reference D4SN layout byte for byte.** Every primitive
//! is little-endian at its declared width. A reference snapshot loads and saves back identically, and the HLE machine
//! writes the reference's sections, order and versions.
//!
//! **One visit per model serves save and load.** A model implements [`Visit`] with `#[derive(Visit)]`, or by hand,
//! call for call as the reference visits, where its saved form is not a field list. The derive takes **exactly one
//! classification attribute on every field**; a field without one does not compile:
//!
//! | attribute | meaning |
//! |---|---|
//! | `#[state]` | saved and restored; the field's type implements [`Visit`] |
//! | `#[whole]` | a fixed buffer saved whole, its stale tail past a live count included |
//! | `#[fact("why")]` | a build fact: saved as `u64`, compared on load, never written |
//! | `#[skip(wiring \| derived \| transient \| input)]` | named, not saved |
//!
//! Two modifiers: `#[wire(…)]` with `#[state]` or `#[fact]` picks the wire encoding (`u8` … `i64`, `int` (i32),
//! `size` (u64), `bool8` (a one-byte bool), `enum8`/`enum16`/`enum32` (an enum of that width, stored as `u32`), and
//! for a fact `bytes` (`fact_bytes`: a length and an FNV-1a-64)); `#[mark(0x…)]` emits a drift mark before the field.
//! Fields are visited in declaration order, which must be the saved order.
//!
//! Models import [`Visit`], [`Visitor`], [`Skip`], [`Fact`], [`Wire`] and the rest from here; only framework crates
//! import them from `ngfxe-emu-core`.
//!
//! ```
//! use ngfxe_emu_state::{Visit, save, load};
//!
//! #[derive(Visit, Default)]
//! struct Uart {
//!     #[fact("the FIFO depth from the silicon descriptor")]
//!     depth: u16,
//!     #[state]
//!     count: u32,
//!     #[whole]
//!     fifo: [u8; 8],
//!     #[state]
//!     #[wire(bool8)]
//!     enabled: bool,
//!     #[skip(derived)]
//!     cached_level: u8,
//! }
//!
//! let mut a = Uart { depth: 8, count: 3, fifo: *b"abcXXXXX", enabled: true, cached_level: 7 };
//! let bytes = save("uart", &mut a).unwrap();
//! assert_eq!(bytes.len(), 8 + 4 + 8 + 1); // the fact as u64, the count, the whole FIFO, the bool
//! let mut b = Uart { depth: 8, ..Uart::default() };
//! load("uart", &mut b, &bytes).unwrap();
//! assert_eq!((b.count, &b.fifo, b.enabled, b.cached_level), (3, b"abcXXXXX", true, 0));
//! ```

#![no_std]

extern crate alloc;

pub mod d4sn;
pub mod diff;
pub mod packed;
pub mod registry;
pub mod rewind;
pub mod schema;
pub mod visitors;

pub use d4sn::{SnapId, SnapInfo};
pub use ngfxe_emu_core::visit::{Fact, Skip, Visit, VisitElem, VisitError, Visitor, WholeBuffer, Wire};
pub use ngfxe_emu_state_derive::Visit;
pub use packed::Packed;
pub use registry::{Entry, Framed, Framing, Registry, SectionSource};
pub use rewind::{Rewind, Slot, SlotRef};
pub use visitors::{Hasher, Loader, Saver, Sizer, hash, load, save};

/// What `#[derive(Visit)]` expands to; not a stable interface.
#[doc(hidden)]
pub mod __derive {
    pub use ngfxe_emu_core::visit::{
        Skip, Visit, VisitElem, Visitor, visit_enum, visit_fact, visit_fact_as, visit_fact_bytes, visit_skip,
        visit_whole, visit_wire, visit_wire_int, visit_wire_size,
    };
}
