// SPDX-License-Identifier: MPL-2.0

//! The Lead3 megacell's own peripherals: the RHEA bridge, private I/O pages, DMA, API control words, timer and serial
//! port. They are TI IP inside the DSP subsystem, modelled as far as the firmware shows them. The serial port's frames
//! are [`pcm`]'s.
//!
//! Each block answers the DSP's I/O view (the RHEA bus, `o = 2p`) and the MCU's, counts each access by side and saves
//! its own section. The UPP node builds the bridge, the pages and the DMA in LLE mode only; the bridge's base on its
//! MCU bus is [`rhea::MCU_BASE`], which the node holds equal to its own. TIKU's die places the bridge, the API control
//! words, the timer and the serial port once per DSP, each at the base its node's map states \[C:fw: Nokia's register
//! tool\]. The node turns `ngfxe_desc::DspFacts` into this crate's configuration (the DSP agent's bus master).

#![no_std]

pub mod dma;
pub mod latches;
pub mod pages;
pub mod pcm;
pub mod rhea;

// TIKU's die, one per DSP
pub mod api;
pub mod dspsio;
pub mod dsptimer;
