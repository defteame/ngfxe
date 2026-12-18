// SPDX-License-Identifier: MPL-2.0

//! The mGBA core: the ARM7TDMI interpreter every UPP phone runs.
//!
//! [`Arm7tdmi<V, B>`] reproduces mGBA's ARM7TDMI core with its DCT-4 deltas and the binding around it:
//!
//! - The pipeline: two prefetched words. Between steps `r15` leads the pending instruction by one width (4 ARM,
//!   2 Thumb), during an instruction by two. Fetches read the fetch window's backing directly,
//!   `activeRegion + (pc & activeMask)`, through the variant's byte order ([`Endian`](crate::Endian)). The window is
//!   re-derived only when the PC is written, so a sequential run past a region's end wraps. A fetch nothing executable
//!   backs parks on a page of `B .` and latches a prefetch abort, taken at the next boundary in place of the
//!   instruction.
//! - The 14 corners mGBA fails SingleStepTests on, reproduced: R15 operands (+ 12 for a register-shifted operand and
//!   a stored R15), the MSR masks (`0xF00000EF`, `s`/`x` ignored, SPSR bit 4 forced), `MRS SPSR` in User/System, the
//!   multiply flags (Thumb `MUL` keeps C; ARM `MULS`/`MLAS` set C from `shifterCarryOut`; long multiplies keep C),
//!   BLX(2) and the `1101 1110` slot undefined, `NV` never executed, BKPT undefined, SWI taken.
//! - The binding: LDM/STM word by word through the single-word bus path; the base-updated data-abort model; the
//!   exception entry order; the latches and counters the `cpu` section saves ([`Binding`]); the tripwire
//!   ([`Tripwire`]); the LST1 records ([`lst1`]).
//! - The cycles: mGBA's `cycles` and `nextEvent` ([`MgbaCore`]) at the fetch window's wait states
//!   ([`WaitStates`](crate::WaitStates)), cached per window as mGBA caches them.
//!
//! The dispatch tables are built at construction from `ngfxe-isa-arm`'s decode classes, which equal mGBA's tables
//! index for index (`tests/decode_classes.rs` there). Nothing allocates in [`Arm7tdmi::step`].
//!
//! The machine drives it through `ngfxe-emu-core`'s [`Processor`](ngfxe_emu_core::Processor) and
//! [`RunOn<B>`](ngfxe_emu_core::RunOn) ([`processor`]), or step by step through [`Arm7tdmi::traced_step`] and
//! [`Arm7tdmi::deliver`]. The `cpu` section keeps its wire format byte for byte ([`state`]). LST1 has a writer, a
//! reader and a replayer ([`lst1`]), and two traces compare to their first difference ([`lst1cmp`]).
//!
//! Porting note: the instruction semantics are a port of mGBA's `arm.c`, `isa-arm.c`, `isa-thumb.c` and `isa-inlines.h`
//! — MPL-2.0, Copyright (c) 2013-2014 Jeffrey Pfau — with the DCT-4 deltas; the files that port them say so:
//! `cpu.rs`, `exec_arm.rs` and `exec_thumb.rs` carry that copyright line.

pub mod blocks;
mod bus;
pub mod code;
pub(crate) mod count;
pub(crate) mod cpu;
mod exec_arm;
mod exec_thumb;
mod lead;
pub mod lst1;
pub mod lst1cmp;
mod mem;
pub mod processor;
mod records;
mod resume;
pub mod state;
pub mod tripwire;

pub use self::bus::{MgbaBus, TapKind};
pub use self::count::CountLoop;
pub use self::cpu::{Arm7tdmi, BRANCH_SELF, Binding, CYCLE_REBASE_AT, MgbaCore};
pub use self::lead::LeadMark;
pub use self::records::{SWI_IMMS, SwiEvent};
pub use self::resume::{Landing, TripCounts};
pub use self::state::{SECTION, STATE_VERSION};
pub use self::tripwire::{TRIP_N, TripForm, TripHit, Tripwire};
