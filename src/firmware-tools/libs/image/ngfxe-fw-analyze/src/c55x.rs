// SPDX-License-Identifier: MPL-2.0

//! The Lead3 DSP image, analysed: recursive descent with a C55x flow classifier ([`descent`]), per-KiB coverage and
//! the code/data classes ([`coverage`](mod@coverage)), the I/O-port, MMR and status-register census joined to the MCU's
//! block map ([`census`](mod@census)), the call graph and the MDI's rings ([`calls`]), the switch and function tables
//! ([`tables`]), TIKU's two programs ([`tiku`]), and one record of it all ([`report`](mod@report)).
//!
//! The image facts (the region, the vectors, the copied sections; TIKU's programs, hand-over and loads) are
//! `ngfxe-fw-mcu::dsp`'s and `ngfxe-fw-mcu::tiku`'s; the instructions are `ngfxe-isa-c55x`'s. Everything reported is an
//! address, a length, a count or a hash (public).

pub mod calls;
pub mod census;
pub mod coverage;
pub mod descent;
pub mod report;
pub mod tables;
pub mod tiku;

pub use calls::{CallGraph, Mdi, Ring, Root, mdi, rings};
pub use census::{Census, IsrCtsi, PortUse, StatusCensus, census, isr_ctsi, status_census};
pub use coverage::{Block, BlockClass, coverage};
pub use descent::{Options, Reach, Rules, Site, View, descend, descend_calls};
pub use report::{DspReport, MdiReport, report};
pub use tables::{Indirect, Open, Table, TableKind, descend_with_tables, indirect};
