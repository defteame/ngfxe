// SPDX-License-Identifier: MPL-2.0

//! The NOR flash: the die ([`Nor`]), its register-like planes ([`planes`]), its attachment to a view
//! ([`NorAttach`], [`NorDev`]) and the `nor` section ([`NorSection`]).

pub mod attach;
pub mod cmd;
pub mod die;
pub mod geometry;
pub mod planes;
pub mod state;

pub use attach::{NEVER, NorAttach, NorAttachConfig, NorDev, NorFetch, ReadMark, cmdset_for_mfr};
pub use die::{CellOrder, Cmdset, Nor, NorConfig, NorError, NorJedec, PollKey, ReadsKey};
pub use geometry::{NorGeometry, NorRegion, NorTiming, sector_of};
pub use state::{NorDieSection, NorSection};
