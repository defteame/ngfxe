// SPDX-License-Identifier: MPL-2.0

//! Quiet ports (`docs/architecture/machine.md#the-rule`): the DSPs' I/O accesses that change nothing a step's end looks
//! at, so they neither end a run across steps nor bring a device phase and the DSPs' sampling. The UPP node's rule (its
//! `quiet` module) on TIKU's two DSPs. In a call they are nine in ten of the DSPs' port accesses \[C: the census of a
//! held call on 05.50, the run report's `dsp-runs` section\]: the bursts' samples through MFI's FIFOs, the codec's words,
//! the timing engine's counter read in loops, the masks, the bridges' idle configuration.
//!
//! Each register's access acts on its own block's data alone ([`Port`]):
//!
//! | Row | Registers | What a step's end could see change |
//! |---|---|---|
//! | `rx-fifo` | MFI's `MFIRXSR`, read (`ngfxe_ip_upp::mfi::MfiRx::read`) | the receive request, which the first read after a block takes down |
//! | `tx-fifo` | MFI's `MFITXSR`, written (the node hears and takes the windows' samples to the access first) | the transmit request, taken down past the FIFO's half, and its due, later for a fuller FIFO |
//! | `mfi-program` | the FSMs' program (`MFITXPTR`, `MFIRXPTR`, `MFIFPRAR`) and the latches written before a start (`MFITXCR`, `MFITXIOFFR`, `MFITXQOFFR`, `MFISIOALDR`, `MFISIOADLR`), written | the receive path's requests and dues, as the node hears to the access first |
//! | `mfi-latch` | MFI's named registers read as latches, not `MFIRXSR`, `MFIFSMCR`, `MFIRXFSMPCR` or `MFIFSMIIDR` | nothing |
//! | `coder-scu` | the coder's `CODERCR` read (the unit's status); the SCU's `SCUAR` read (its idle flag) and its data latches written (`SCULDR`, `SCUHDR`, `SCUDLR`, `SCUSCAR`, `SCUSCLDR`) | nothing, but what hearing to the access moves |
//! | `codec` | the codec interface's `UIFCTDB` and `UIFCSTR` read, `UIFCRDB` written (through the stereo fold) | nothing: the frame's end is its due |
//! | `ctsi` | the CTSI's: each DSP's masks either way, the `IIDR`s read, `CTSIRTCSR`/`CTSIRTCCR` either way, the OS timers' `OSTCR` stores read, the timing engine's registers either way (synced to the access first) | the lines, the window bits, the engine's strobes, and its due |
//! | `rhea` | the RHEA bridges' latches either way (`ngfxe_ip_lead3::rhea`) | nothing |
//!
//! What an access can move besides its block's own data ([`Moves`]) is what the rule checks after it: nothing for a
//! latch, a buffer's word, a pending word or a store read; MFI's receive request for `MFIRXSR`; the DSPs' lines for a mask
//! written; for MFI's and the SCU's writes, before which the node hears the receive path, runs the RX FSM's due entries
//! and takes the transmit window's samples, the interrupt sources' pending words, MFI's two requests and the radio's due;
//! for the CTSI's window bits and timing engine, synced to the access, the CTSI's outputs (the pending words, the
//! system select, the window bits, the engine's strobes, the MCU's lines) and its due.
//!
//! An access is quiet when its marks ([`Marks`]) are as they were, its due is at or past the quiet window's end (the
//! other models' are there already: the device phase that set the window found them so, and an access that is no
//! quiet one touches the step, which brings the next phase at its end), and it left nothing pending
//! (`Fab::nothing_pending`). The step's end then needs nothing it would not have needed without
//! it: a model's tick before its due changes nothing (rule 2 of the machine's full audit), and the agents' inputs are as
//! they were. So the access gives its event back and leaves the step as touched as it was: a run across steps goes on,
//! and the batch's step takes no device phase or sampling unless something else asks for one. A due moved later leaves
//! the quiet window ending sooner than it needs to: the device phase there does nothing.
//!
//! The switch [`crate::levers::QUIET_PORTS`], each row apart by its name for the tests ([`ROWS`]). Not state.

use ngfxe_emu_bus::DevId;
use ngfxe_emu_core::IrqInputs;
use ngfxe_ip_upp::ctsi::{self, tdma, tiku};
use ngfxe_ip_upp::mfi;
use ngfxe_ip_upp::uif::codec;

use crate::devs::{Devs, id};
use crate::map::{Answer, BLOCKS};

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
    /// The RHEA bridges.
    Rhea,
}

impl Port {
    /// Its bit in a set of rows ([`crate::levers::Levers`]).
    #[must_use]
    pub const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// What an access to a quiet port can move besides its block's own data, so what the rule checks after it (the module
/// doc).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Moves {
    /// Nothing: its block's latches, buffers and counts alone.
    Nothing,
    /// MFI's receive request (`MFIRXSR` read).
    RxRequest,
    /// The DSPs' lines (a DSP's mask written).
    Lines,
    /// The radio's paths (MFI's and the SCU's writes): the pending words, MFI's requests, the radio's due.
    Radio,
    /// The CTSI's window bits and timing engine: its outputs and its due.
    Ctsi,
}

/// The rows by name, for the switch's names `quiet-ports.NAME` ([`crate::levers::QUIET_PORTS`]).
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

/// MFI's registers whose write is [`Port::MfiProgram`]'s: the FSMs' program and the latches written before a start.
const MFI_PROGRAM: [u32; 8] = [
    mfi::fsm::TXPTR,
    mfi::fsm::RXPTR,
    mfi::fsm::FPRAR,
    0x012, // MFITXCR
    0x040, // MFITXIOFFR
    0x042, // MFITXQOFFR
    mfi::SIOALDR,
    mfi::SIOADLR,
];

/// The SCU's data latches, written before a frame's start: `SCULDR`, `SCUHDR`, `SCUDLR`, `SCUSCAR`, `SCUSCLDR`.
const SCU_LATCHES: [u32; 5] = [
    ngfxe_ip_upp::scu::LDR,
    ngfxe_ip_upp::scu::HDR,
    ngfxe_ip_upp::scu::DLR,
    0x00C,
    0x010,
];

/// The quiet port at byte offset `off` of block `dev` on a DSP's I/O view, for a read or a write, if any, with what its
/// access can move.
#[must_use]
pub fn port(dev: DevId, off: u32, write: bool) -> Option<(Port, Moves)> {
    let off = off & !1;
    if dev == id::RHEA_ADSP {
        return Some((Port::Rhea, Moves::Nothing));
    }
    match (BLOCKS.get(usize::from(dev.0))?.answer, write) {
        (Answer::Mfi, false) if off == mfi::RXSR => Some((Port::RxFifo, Moves::RxRequest)),
        (Answer::Mfi, true) if off == mfi::tx::TXSR => Some((Port::TxFifo, Moves::Radio)),
        (Answer::Mfi, true) if MFI_PROGRAM.contains(&off) => Some((Port::MfiProgram, Moves::Radio)),
        (Answer::Mfi, false) if mfi_latch(off) => Some((Port::MfiLatch, Moves::Nothing)),
        (Answer::Coder, false) if off == ngfxe_ip_upp::coder::CR => Some((Port::CoderScu, Moves::Nothing)),
        (Answer::Scu, false) if off == ngfxe_ip_upp::scu::AR => Some((Port::CoderScu, Moves::Nothing)),
        (Answer::Scu, true) if SCU_LATCHES.contains(&off) => Some((Port::CoderScu, Moves::Radio)),
        (Answer::Uif, false) if off == codec::CTDB || off == codec::CSTR => Some((Port::Codec, Moves::Nothing)),
        (Answer::Uif, true) if off == codec::CRDB => Some((Port::Codec, Moves::Nothing)),
        (Answer::Rhea(_), _) => Some((Port::Rhea, Moves::Nothing)),
        (Answer::Ctsi, write) => ctsi_port(off, write).map(|m| (Port::Ctsi, m)),
        _ => None,
    }
}

/// Whether a DSP's read of the MFI register at even byte offset `off` reads its latch alone: a named register, not
/// `MFIRXSR`, `MFIFSMCR` or `MFIRXFSMPCR` (`ngfxe_ip_upp::mfi::Mfi` answers those otherwise), not `MFIFSMIIDR` (the
/// FSMs' events), not write-only.
#[must_use]
pub fn mfi_latch(off: u32) -> bool {
    off != mfi::RXSR
        && off != mfi::fsm::FSMCR
        && off != mfi::fsm::RXPCR
        && off != mfi::FSMIIDR
        && mfi::REGS
            .iter()
            .any(|r| u32::from(r.off) == off && r.class != ngfxe_ip_upp::lle::Class::Wo)
}

/// Whether an access to the CTSI's register at even byte offset `off` of TIKU's window may be quiet ([`Port::Ctsi`]),
/// and what it can move: each DSP's masks, read (nothing) or written (the lines); an `IIDR` read (nothing: a write
/// acknowledges); a read of the OS timers' `OSTCR` stores (nothing); `CTSIRTCSR`/`CTSIRTCCR` either way and the timing
/// engine's registers either way (`ngfxe_ip_upp::ctsi::tdma::owns`, but `+0x0F0`, a store on TIKU), synced to the
/// access (the CTSI's outputs and due). Not the MCU's registers, the sleep controller's, the system select, or the
/// two-sided `CTSIDSPCCSR1/CCCR1`.
#[must_use]
pub fn ctsi_port(off: u32, write: bool) -> Option<Moves> {
    // first the timing engine's, which a DSP asks the time again and again; none of them is one of the others
    if off == ctsi::dsp::RTCSR || off == ctsi::dsp::RTCCR || (tdma::owns(off) && off != 0x0F0) {
        return Some(Moves::Ctsi);
    }
    let mask = (tiku::cdsp_imsr(0)..=tiku::cdsp_imsr(6) + 2).contains(&off)
        || (tiku::cdsp_imsr(7)..=tiku::cdsp_imsr(8) + 2).contains(&off)
        || (tiku::adsp_imsr(0)..=tiku::adsp_imsr(8) + 2).contains(&off);
    let iidr = (0..tiku::BANKS as u32).any(|b| tiku::iidr_off(b) == off);
    let ostcr = (0x142..=0x148).contains(&off);
    if mask {
        Some(if write { Moves::Lines } else { Moves::Nothing })
    } else if (iidr || ostcr) && !write {
        Some(Moves::Nothing)
    } else {
        None
    }
}

/// What a quiet access must leave as it was, the fields its [`Moves`] names ([`marks`]); the others stay at their
/// defaults on both sides.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    /// MFI's receive and transmit requests (each the C-DSP's line).
    requests: (bool, bool),
    /// Each DSP's interrupt lines (`crate::dsp::lines`), C-DSP first.
    lines: [IrqInputs; 2],
    /// The interrupt sources' pending words, the nine banks.
    pending: [u16; tiku::BANKS],
    /// The CTSI's outputs: the seven banks' pending words, the system select, the window bits, the engine's strobes,
    /// the MCU's lines and clock.
    ctsi: ctsi::Outputs,
}

/// The marks of an access that can move `m`, as the node's blocks stand.
#[must_use]
#[inline]
pub fn marks(m: Moves, d: &Devs) -> Marks {
    let mut k = Marks::default();
    match m {
        Moves::Nothing => {}
        Moves::RxRequest => k.requests.0 = d.mfi.rx_request(),
        Moves::Lines => k.lines = [crate::dsp::lines(d, 0), crate::dsp::lines(d, 1)],
        Moves::Radio => {
            k.requests = (d.mfi.rx_request(), d.mfi.tx_request());
            k.pending = core::array::from_fn(|b| d.ctsi.pending_word(b));
        }
        Moves::Ctsi => k.ctsi = d.ctsi.ctsi.outputs(),
    }
    k
}

/// The due an access that can move `m` may have brought nearer, as the node's blocks stand: the radio's, or the CTSI's
/// (its next acting tick where the node skips the others, `acting`); none for the others.
#[must_use]
#[inline]
pub fn due(m: Moves, d: &Devs, acting: bool) -> u64 {
    match m {
        Moves::Radio => d.radio_due(),
        Moves::Ctsi if acting => d.ctsi.ctsi.acting_due(),
        Moves::Ctsi => d.ctsi.ctsi.tick_due(),
        Moves::Nothing | Moves::RxRequest | Moves::Lines => u64::MAX,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A block's id by its row's name in the map.
    fn dev(name: &str) -> DevId {
        DevId(BLOCKS.iter().position(|b| b.name == name).unwrap() as u16)
    }

    /// The row of a quiet port's access, if any.
    fn row(dev: DevId, off: u32, write: bool) -> Option<Port> {
        port(dev, off, write).map(|p| p.0)
    }

    /// What an access can move.
    fn moves(dev: DevId, off: u32, write: bool) -> Option<Moves> {
        port(dev, off, write).map(|p| p.1)
    }

    #[test]
    fn each_access_is_checked_for_what_it_can_move() {
        let (m, c, s, u) = (dev("MFI"), dev("CTSI"), dev("SCU"), dev("UIF"));
        assert_eq!(moves(m, mfi::RXSR, false), Some(Moves::RxRequest));
        assert_eq!(
            moves(m, mfi::tx::TXSR, true),
            Some(Moves::Radio),
            "heard to the write first"
        );
        assert_eq!(moves(m, mfi::fsm::TXPTR, true), Some(Moves::Radio));
        assert_eq!(moves(m, mfi::SIOALDR, false), Some(Moves::Nothing), "a latch read");
        assert_eq!(
            moves(s, ngfxe_ip_upp::scu::LDR, true),
            Some(Moves::Radio),
            "heard to the write first"
        );
        assert_eq!(moves(s, ngfxe_ip_upp::scu::AR, false), Some(Moves::Nothing));
        assert_eq!(
            moves(dev("CODER"), ngfxe_ip_upp::coder::CR, false),
            Some(Moves::Nothing)
        );
        assert_eq!(
            moves(u, codec::CRDB, true),
            Some(Moves::Nothing),
            "the frame's end is its due"
        );
        assert_eq!(moves(c, tiku::cdsp_imsr(6), true), Some(Moves::Lines));
        assert_eq!(moves(c, tiku::adsp_imsr(4) + 2, true), Some(Moves::Lines));
        assert_eq!(moves(c, tiku::cdsp_imsr(6), false), Some(Moves::Nothing), "a mask read");
        assert_eq!(moves(c, tiku::iidr_off(5), false), Some(Moves::Nothing));
        assert_eq!(moves(c, 0x142, false), Some(Moves::Nothing), "ADSPOSTCR1 read");
        assert_eq!(
            moves(c, tdma::FTC, false),
            Some(Moves::Ctsi),
            "synced: a compare may fire"
        );
        assert_eq!(moves(c, ctsi::dsp::RTCSR, true), Some(Moves::Ctsi), "a window opened");
        assert_eq!(moves(dev("RHEA.CDSP"), 2, true), Some(Moves::Nothing));
    }

    #[test]
    fn the_quiet_registers_are_the_fifos_the_codec_s_words_and_the_latches() {
        let m = dev("MFI");
        assert_eq!(row(m, mfi::RXSR, false), Some(Port::RxFifo));
        assert_eq!(row(m, mfi::RXSR + 1, false), Some(Port::RxFifo));
        assert_eq!(row(m, mfi::RXSR, true), None, "a write of MFIRXSR is its latch's");
        assert_eq!(row(m, mfi::tx::TXSR, true), Some(Port::TxFifo));
        assert_eq!(
            row(m, mfi::tx::TXSR, false),
            Some(Port::MfiLatch),
            "a read of MFITXSR is its latch's"
        );
        assert_eq!(row(m, mfi::fsm::FPRAR, true), Some(Port::MfiProgram));
        assert_eq!(row(m, 0x012, true), Some(Port::MfiProgram), "MFITXCR written");
        assert_eq!(row(m, mfi::SIOALDR, true), Some(Port::MfiProgram));
        assert_eq!(row(m, mfi::SIOAAR, true), None, "SIO-A's frame starts there");
        assert_eq!(row(m, mfi::SIOAAR, false), Some(Port::MfiLatch), "its idle flag");
        assert_eq!(
            row(m, mfi::fsm::FSMCR, true),
            None,
            "the FSMs' control starts and stops them"
        );
        assert_eq!(row(m, mfi::fsm::FSMCR, false), None, "its bit 10 is the RX FSM's");
        assert_eq!(row(m, mfi::fsm::RXPCR, false), None, "the RX FSM's program counter");
        assert_eq!(row(m, mfi::fsm::RXPCR, true), None);
        assert_eq!(row(m, mfi::FSMIIDR, false), None, "the FSMs' events");
        assert_eq!(
            row(m, mfi::fsm::FPRAR, false),
            None,
            "a write-only register's read is refused"
        );
        assert_eq!(row(m, 0x00A, true), None, "MFIRCSR written flushes the TX FIFO");
        assert_eq!(row(m, 0x00A, false), Some(Port::MfiLatch), "MFIRCSR read");
        let c = dev("CODER");
        assert_eq!(row(c, ngfxe_ip_upp::coder::CR, false), Some(Port::CoderScu));
        assert_eq!(
            row(c, ngfxe_ip_upp::coder::CR, true),
            None,
            "CODERCR written starts a command"
        );
        assert_eq!(
            row(c, ngfxe_ip_upp::coder::DR, false),
            None,
            "CODERDR read takes a word"
        );
        let s = dev("SCU");
        assert_eq!(row(s, ngfxe_ip_upp::scu::AR, false), Some(Port::CoderScu));
        assert_eq!(row(s, ngfxe_ip_upp::scu::AR, true), None, "a frame starts there");
        assert_eq!(row(s, ngfxe_ip_upp::scu::LDR, true), Some(Port::CoderScu));
        assert_eq!(row(s, 0x00C, true), Some(Port::CoderScu), "SCUSCAR");
        let u = dev("UIF");
        assert_eq!(row(u, codec::CTDB, false), Some(Port::Codec));
        assert_eq!(row(u, codec::CSTR, false), Some(Port::Codec));
        assert_eq!(row(u, codec::CRDB, true), Some(Port::Codec));
        assert_eq!(row(u, codec::CRDB, false), None);
        assert_eq!(row(u, codec::CTDB, true), None);
        assert_eq!(row(u, codec::CRCR, true), None, "the MCU's start");
        assert_eq!(row(dev("RHEA.CDSP"), 2, true), Some(Port::Rhea));
        assert_eq!(row(id::RHEA_ADSP, 2, false), Some(Port::Rhea));
        assert_eq!(row(dev("DSPPLL"), 0, false), None, "the PLLs are not the DSPs' own");
    }

    #[test]
    fn the_ctsi_s_quiet_registers_are_the_dsps_own() {
        let c = dev("CTSI");
        for w in [false, true] {
            for b in 0..tiku::BANKS as u32 {
                assert_eq!(
                    row(c, tiku::cdsp_imsr(b), w),
                    Some(Port::Ctsi),
                    "the C-DSP's IMSR{}",
                    b + 1
                );
                assert_eq!(
                    row(c, tiku::cdsp_imsr(b) + 2, w),
                    Some(Port::Ctsi),
                    "the C-DSP's IMCR{}",
                    b + 1
                );
                assert_eq!(
                    row(c, tiku::adsp_imsr(b), w),
                    Some(Port::Ctsi),
                    "the A-DSP's IMSR{}",
                    b + 1
                );
                assert_eq!(
                    row(c, tiku::adsp_imsr(b) + 2, w),
                    Some(Port::Ctsi),
                    "the A-DSP's IMCR{}",
                    b + 1
                );
                assert_eq!(row(c, tiku::imsr(b), w), None, "the MCU's IMSR{}", b + 1);
            }
            assert_eq!(row(c, ctsi::dsp::RTCSR, w), Some(Port::Ctsi));
            assert_eq!(row(c, ctsi::dsp::RTCCR, w), Some(Port::Ctsi));
            for off in [tdma::FTC, tdma::FTCITR, tdma::SCSBFTCR, tdma::TASTR, 0x0B6, 0x0C4] {
                assert_eq!(row(c, off, w), Some(Port::Ctsi), "the engine's +0x{off:03X}");
            }
            // the system select and the sleep controller, the two-sided clock control, TIKU's store at +0x0F0
            for off in [0x000, 0x002, 0x004, 0x038, 0x040, 0x042, 0x04A, 0x04C, 0x0F0] {
                assert_eq!(row(c, off, w), None, "+0x{off:03X}");
            }
        }
        for b in 0..tiku::BANKS as u32 {
            let off = tiku::iidr_off(b);
            assert_eq!(row(c, off, false), Some(Port::Ctsi), "IIDR{} read", b + 1);
            assert_eq!(row(c, off, true), None, "IIDR{} written acknowledges", b + 1);
        }
        assert_eq!(row(c, 0x142, false), Some(Port::Ctsi), "ADSPOSTCR1 read");
        assert_eq!(row(c, 0x146, true), None, "an OSTCR written");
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
