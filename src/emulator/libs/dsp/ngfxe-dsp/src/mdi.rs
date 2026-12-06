// SPDX-License-Identifier: MPL-2.0

//! The MDI as a DSP implementation reaches it: [`MdiPort`], the HLE's port onto the API RAM and the mailbox's record
//! operations, and [`WindowPort`], the port over a codec's window and a buffer (tests, tools, the predictor's private
//! mailbox). The codec is `ngfxe_mdi`; the machine's window over its API RAM store is `ngfxe_ip_upp::mdi`'s.

use ngfxe_emu_core::{DspImpl, Effects, NetId};
use ngfxe_mdi::{MdiResult, Ring, Window, mdit};

/// `HW_D2MInt`, raised per record the DSP posts to d2m ("mailbox full" from the mailbox's side: there is mail).
pub const IRQ_D2M: NetId = NetId(0x405);
/// `HW_M2DInt`, raised per record the DSP drains from m2d.
pub const IRQ_M2D: NetId = NetId(0x406);

/// The mode a transcript's header names (`ngfxe_mdi::mdit`'s byte 6) for the implementation behind the mailbox: what a
/// node's slot holds ([`DspSlot::kind`](crate::DspSlot::kind)).
#[must_use]
pub const fn transcript_mode(kind: DspImpl) -> mdit::Mode {
    match kind {
        DspImpl::Null => mdit::Mode::Null,
        DspImpl::Hle => mdit::Mode::Hle,
        DspImpl::Replay => mdit::Mode::Replay,
        DspImpl::Lle => mdit::Mode::Lle,
        DspImpl::Shadow => mdit::Mode::Shadow,
    }
}

/// The MDI as a DSP implementation reaches it in HLE mode: the API RAM itself (the HLE reads the cursors and writes the
/// frame counter directly, bypassing the bus) and the two record operations, whose interrupt edges the HLE raises
/// itself. The machine implements it over its API RAM store and its MDI window (`ngfxe-ip-upp::mdi`); [`WindowPort`]
/// over a codec's [`Window`] and a buffer.
pub trait MdiPort {
    /// The API RAM.
    fn ram(&self) -> &[u8];
    /// The API RAM, writable (the HLE's frame-counter cells).
    fn ram_mut(&mut self) -> &mut [u8];
    /// Folds a guest address into [`MdiPort::ram`].
    fn mask(&self) -> u32;
    /// The MCU → DSP ring's geometry.
    fn m2d(&self) -> Ring;
    /// The DSP → MCU ring's geometry.
    fn d2m(&self) -> Ring;
    /// Takes one m2d record into `dst`, counted, raising `0x406` into `fx` when the window raises interrupts. Returns
    /// the result and the bytes copied.
    fn m2d_take(&mut self, fx: &mut Effects, dst: &mut [u8]) -> (MdiResult, usize);
    /// Posts `msg` into d2m, counted, raising `0x405` into `fx` when the window raises interrupts.
    fn d2m_post(&mut self, fx: &mut Effects, msg: &[u8]) -> MdiResult;
}

/// A codec's [`Window`] and its buffer, lent to a DSP implementation as its [`MdiPort`]: the window's interrupts are
/// [`IRQ_M2D`] and [`IRQ_D2M`], raised where [`Window::edge`] says (`MDI_SEND_TASK` counts chunks and stops after 5
/// without an ack, `0x01356FB8` \[D\]; the receive ISR masks the source and drains everything before unmasking,
/// `0x01356F1C`, so an edge only on empty → non-empty could be lost \[C\]).
#[derive(Debug)]
pub struct WindowPort<'a> {
    /// The window.
    pub win: &'a mut Window,
    /// Its buffer: the API RAM.
    pub ram: &'a mut [u8],
}

impl MdiPort for WindowPort<'_> {
    fn ram(&self) -> &[u8] {
        self.ram
    }
    fn ram_mut(&mut self) -> &mut [u8] {
        self.ram
    }
    fn mask(&self) -> u32 {
        self.win.mask
    }
    fn m2d(&self) -> Ring {
        self.win.m2d
    }
    fn d2m(&self) -> Ring {
        self.win.d2m
    }
    fn m2d_take(&mut self, fx: &mut Effects, dst: &mut [u8]) -> (MdiResult, usize) {
        let got = self.win.m2d_take(self.ram, dst);
        if self.win.edge(got.0) {
            fx.raise(IRQ_M2D);
        }
        got
    }
    fn d2m_post(&mut self, fx: &mut Effects, msg: &[u8]) -> MdiResult {
        let rc = self.win.d2m_post(self.ram, msg);
        if self.win.edge(rc) {
            fx.raise(IRQ_D2M);
        }
        rc
    }
}
