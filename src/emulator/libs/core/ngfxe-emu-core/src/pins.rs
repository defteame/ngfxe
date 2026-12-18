// SPDX-License-Identifier: MPL-2.0

//! The pin kit: the buses a block's pins carry, as transactions a part answers once, wherever its pins are.
//!
//! **Targets** are what a part implements: one call per completed transaction, with the data whole (a three-wire
//! target's frames, [`three_wire::ThreeWireTarget`]; CBUS's target in `ngfxe-ip-upp` has the same shape). They take
//! the access's [`Effects`](crate::Effects), not the context: a decoder runs inside the register access that moved a
//! pin.
//!
//! **Decoders** turn a bus's pin edges into its target's transactions ([`three_wire::ThreeWire`], [`i2c::I2c`]). A
//! decoder knows its pins by **role** (W/R, CLOCK, DATA; SCL, SDA) and never reaches a block. The node maps a block's
//! lines (a GPIO bank's port, a GenIO bank's) to roles, passes each decoder the level the master leaves on a line
//! (`edge`), and passes the block what the target drives (`drive`). A line may be in two decoders' lists. A decoder's
//! bit state is its own section (its [`Leaf`](crate::Leaf)), so a snapshot taken mid-frame resumes it; the target's
//! state is the part's section.
//!
//! The kit holds the three-wire and the I²C decoders; a functional cover's I²C side, with its 10-bit address, is the
//! cover's own (`ngfxe-part-input`). No chip is named here (the chip-names rule).

pub mod i2c;
pub mod three_wire;
