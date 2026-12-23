// SPDX-License-Identifier: MPL-2.0

//! Quiet ports (`docs/architecture/machine.md#the-rule`): the radio blocks', the coder's and the codec interface's
//! registers whose access by a DSP acts on its own block's data alone, so it changes nothing a step's end looks at but
//! what it can move ([`Moves`]). The nodes on whose DSP side these blocks are ask here, by the block and the offset; the
//! CTSI's registers lie differently on each die, so its rows are the node's.
//!
//! | Row | Registers | What a step's end could see change |
//! |---|---|---|
//! | `rx-fifo` | the MFI's `MFIRXSR`, read (`crate::mfi::MfiRx::read`) | the receive request, which the first read after a block takes down |
//! | `tx-fifo` | the MFI's `MFITXSR`, written (the node hears and takes the windows' samples to the access first) | the transmit request, taken down past the FIFO's half, and its due, later for a fuller FIFO |
//! | `mfi-program` | the FSMs' program (`MFITXPTR`, `MFIRXPTR`, `MFIFPRAR`) and the latches written before a start (`MFITXCR`, `MFITXIOFFR`, `MFITXQOFFR`, `MFISIOALDR`, `MFISIOADLR`), written | the receive path's requests and dues, as the node hears to the access first |
//! | `mfi-latch` | the MFI's named registers read as latches, not `MFIRXSR`, `MFIFSMCR`, `MFIRXFSMPCR` or `MFIFSMIIDR` | nothing |
//! | `coder-scu` | the coder's `CODERCR` read (the unit's status); the SCU's `SCUAR` read (its idle flag) and its data latches written (`SCULDR`, `SCUHDR`, `SCUDLR`, `SCUSCAR`, `SCUSCLDR`) | nothing, but what hearing to the access moves |
//! | `codec` | the codec interface's `UIFCTDB` and `UIFCSTR` read, `UIFCRDB` written | nothing: the frame's end is its due |
//! | `ctsi` | the node's rows of the CTSI | the node's |
//! | `rhea` | the RHEA bridge's latches either way (`ngfxe_ip_lead3::rhea`) | nothing |
//!
//! `MFIRXFSMPCR` is a latch only where the receive sequencer's program counter is none of its registers
//! (`crate::mfi::fsm::RxPc`), so it is no row here.

use crate::lle::Class;
use crate::uif::codec;
use crate::{coder, mfi, scu};

/// A register whose access may be quiet, by its row of the table (the module doc).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Port {
    /// `MFIRXSR`, read.
    RxFifo,
    /// `MFITXSR`, written.
    TxFifo,
    /// The FSMs' program and the latches written before a start.
    MfiProgram,
    /// An MFI register read as its latch.
    MfiLatch,
    /// `CODERCR` read; `SCUAR` read and the SCU's data latches written.
    CoderScu,
    /// The codec interface's words and status.
    Codec,
    /// The CTSI's quiet registers.
    Ctsi,
    /// The RHEA bridge.
    Rhea,
}

impl Port {
    /// Its bit in a set of rows.
    #[must_use]
    pub const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// What an access to a quiet port can move besides its block's own data, so what the node checks after it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Moves {
    /// Nothing: its block's latches, buffers and counts alone.
    Nothing,
    /// The MFI's receive request (`MFIRXSR` read).
    RxRequest,
    /// The DSP's lines (a mask written).
    Lines,
    /// The radio's paths (the MFI's and the SCU's writes): the pending words, the MFI's requests, the radio's due.
    Radio,
    /// The CTSI's window bits and timing engine: its outputs and its due.
    Ctsi,
}

/// The rows by name.
pub const ROWS: [(&str, Port); 8] = [
    ("rx-fifo", Port::RxFifo),
    ("tx-fifo", Port::TxFifo),
    ("mfi-program", Port::MfiProgram),
    ("mfi-latch", Port::MfiLatch),
    ("coder-scu", Port::CoderScu),
    ("codec", Port::Codec),
    ("ctsi", Port::Ctsi),
    ("rhea", Port::Rhea),
];

/// Every row.
pub const ALL_ROWS: u8 = 0xFF;

/// A bit a halfword of a block's first 128 bytes: the registers at `offs`.
const fn halfwords(offs: &[u32]) -> u64 {
    let (mut bits, mut i) = (0, 0);
    while i < offs.len() {
        bits |= 1 << (offs[i] / 2);
        i += 1;
    }
    bits
}

/// Whether the halfword at `off` is in `bits`.
const fn among(bits: u64, off: u32) -> bool {
    off < 128 && bits >> (off / 2) & 1 != 0
}

/// The MFI's registers whose write is [`Port::MfiProgram`]'s.
const MFI_PROGRAM: u64 = halfwords(&[
    mfi::fsm::TXPTR,
    mfi::fsm::RXPTR,
    mfi::fsm::FPRAR,
    0x012, // MFITXCR
    0x040, // MFITXIOFFR
    0x042, // MFITXQOFFR
    mfi::SIOALDR,
    mfi::SIOADLR,
]);

/// The MFI's registers a DSP reads as latches alone: the named ones but those that answer otherwise (`MFIRXSR`,
/// `MFIFSMCR`, `MFIRXFSMPCR`, and `MFIFSMIIDR`, the FSMs' events) and the write-only ones, whose read is refused.
const MFI_LATCHES: u64 = {
    let (mut bits, mut i) = (0, 0);
    while i < mfi::REGS.len() {
        let r = &mfi::REGS[i];
        if !matches!(r.class, Class::Wo) {
            bits |= 1 << (r.off / 2);
        }
        i += 1;
    }
    bits & !halfwords(&[mfi::RXSR, mfi::fsm::FSMCR, mfi::fsm::RXPCR, mfi::FSMIIDR])
};

/// The SCU's data latches, written before a frame's start: `SCULDR`, `SCUHDR`, `SCUDLR`, `SCUSCAR`, `SCUSCLDR`.
const SCU_LATCHES: u64 = halfwords(&[scu::LDR, scu::HDR, scu::DLR, 0x00C, 0x010]);

/// Whether a DSP's read of the MFI register at even byte offset `off` reads its latch alone.
#[must_use]
#[inline]
pub const fn mfi_latch(off: u32) -> bool {
    among(MFI_LATCHES, off)
}

/// The quiet port at even byte offset `off` of the MFI, for a read or a write, if any, with what its access can move.
#[must_use]
#[inline]
pub const fn mfi(off: u32, write: bool) -> Option<(Port, Moves)> {
    match (off, write) {
        (mfi::RXSR, false) => Some((Port::RxFifo, Moves::RxRequest)),
        (mfi::tx::TXSR, true) => Some((Port::TxFifo, Moves::Radio)),
        (_, true) if among(MFI_PROGRAM, off) => Some((Port::MfiProgram, Moves::Radio)),
        (_, false) if mfi_latch(off) => Some((Port::MfiLatch, Moves::Nothing)),
        _ => None,
    }
}

/// The coder's, as [`mfi()`]: `CODERCR` read.
#[must_use]
#[inline]
pub const fn coder(off: u32, write: bool) -> Option<(Port, Moves)> {
    match (off, write) {
        (coder::CR, false) => Some((Port::CoderScu, Moves::Nothing)),
        _ => None,
    }
}

/// The SCU's, as [`mfi()`]: `SCUAR` read and the data latches written.
#[must_use]
#[inline]
pub const fn scu(off: u32, write: bool) -> Option<(Port, Moves)> {
    match (off, write) {
        (scu::AR, false) => Some((Port::CoderScu, Moves::Nothing)),
        (_, true) if among(SCU_LATCHES, off) => Some((Port::CoderScu, Moves::Radio)),
        _ => None,
    }
}

/// The codec interface's in the UIF, as [`mfi()`]: the frame's words and its status.
#[must_use]
#[inline]
pub const fn uif(off: u32, write: bool) -> Option<(Port, Moves)> {
    match (off, write) {
        (codec::CTDB | codec::CSTR, false) | (codec::CRDB, true) => Some((Port::Codec, Moves::Nothing)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The named register `n` of the MFI, by its offset.
    fn named(off: u32) -> bool {
        mfi::REGS.iter().any(|r| u32::from(r.off) == off)
    }

    #[test]
    fn each_block_s_rows_by_the_register() {
        for off in (0..0x100).step_by(2) {
            let read = match off {
                mfi::RXSR => Some((Port::RxFifo, Moves::RxRequest)),
                mfi::fsm::FSMCR | mfi::fsm::RXPCR | mfi::FSMIIDR | mfi::fsm::FPRAR => None,
                _ if named(off) => Some((Port::MfiLatch, Moves::Nothing)),
                _ => None,
            };
            let refused = mfi::REGS
                .iter()
                .any(|r| u32::from(r.off) == off && r.class == Class::Wo);
            assert_eq!(
                mfi(off, false),
                read.filter(|_| !refused),
                "the MFI's +0x{off:03X} read"
            );
            let written = match off {
                mfi::tx::TXSR => Some((Port::TxFifo, Moves::Radio)),
                mfi::fsm::TXPTR
                | mfi::fsm::RXPTR
                | mfi::fsm::FPRAR
                | 0x012
                | 0x040
                | 0x042
                | mfi::SIOALDR
                | mfi::SIOADLR => Some((Port::MfiProgram, Moves::Radio)),
                _ => None,
            };
            assert_eq!(mfi(off, true), written, "the MFI's +0x{off:03X} written");
            assert_eq!(
                coder(off, false),
                (off == coder::CR).then_some((Port::CoderScu, Moves::Nothing))
            );
            assert_eq!(coder(off, true), None, "a command starts there, or a word goes in");
            assert_eq!(
                scu(off, false),
                (off == scu::AR).then_some((Port::CoderScu, Moves::Nothing))
            );
            assert_eq!(
                scu(off, true),
                [scu::LDR, scu::HDR, scu::DLR, 0x00C, 0x010]
                    .contains(&off)
                    .then_some((Port::CoderScu, Moves::Radio)),
                "the SCU's +0x{off:03X} written"
            );
            assert_eq!(
                uif(off, false),
                [codec::CTDB, codec::CSTR]
                    .contains(&off)
                    .then_some((Port::Codec, Moves::Nothing))
            );
            assert_eq!(
                uif(off, true),
                (off == codec::CRDB).then_some((Port::Codec, Moves::Nothing))
            );
        }
    }

    #[test]
    fn each_row_has_its_name_and_bit() {
        let mut bits = 0u8;
        for (k, (name, p)) in ROWS.iter().enumerate() {
            assert_eq!(p.bit(), 1 << k, "{name}");
            bits |= p.bit();
        }
        assert_eq!(bits, ALL_ROWS);
    }
}
