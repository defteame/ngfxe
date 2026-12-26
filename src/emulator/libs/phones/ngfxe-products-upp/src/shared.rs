// SPDX-License-Identifier: MPL-2.0

//! What the family's products share: literals, and the variants of one product built from their private pieces (the
//! 3220's and the 5140's key sets from the 22's matrix, their covers' contacts from the same four GenIO lines).
//!
//! Each literal names the boards that take it and the measurement that justifies the sharing: a board reuses another
//! board's keymap or self-test wiring only with a comment naming the firmware table that proves it. An unmeasured board
//! says so, with its tag and basis; so does a stand-in nothing measures; a rule names its source.
//!
//! Every board literal here was first read on the RH-20 (schematic, builds 04.08 and 06.34). The RM-37 reuses it: the
//! firmware tables that encode each fact are byte-identical in its build 03.10, and every test that exercises it passes
//! unforced. The later boards (the 7250i's, the 3220's, the 5140's) reuse what each literal says. [`builds`] holds how
//! the products write their verified builds.

pub mod accessories;
pub mod accessory_ids;
pub mod audio;
pub mod builds;
pub mod clocks;
pub mod connectors;
pub mod content;
pub mod dsp;
pub mod keypad;
pub mod rf;
pub mod selftest;
pub mod settings;
pub mod uem;
pub mod volume;

/// The receive tuning the factory makes, by the board's RF die.
pub use ngfxe_parts::rx_tuning as tuning;
