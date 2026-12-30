// SPDX-License-Identifier: MPL-2.0

//! Quiet ports (`docs/architecture/machine.md#the-rule`): the DSP's I/O accesses that change nothing a step's end looks
//! at, so they neither end a run-ahead run nor bring a device phase and the agents' sampling. In a call they are over
//! half of the DSP's I/O accesses \[C: the DSP's I/O accesses counted in a call\]: the burst's samples through the
//! MFI's FIFOs and the codec's words, in tight loops.
//!
//! Each register's access acts on its own device's data alone:
//!
//! | Register | What a step's end could see change |
//! |---|---|
//! | the MFI's `MFIRXSR`, read (`ngfxe_ip_upp::mfi::MfiRx::read`) | the receive request, which the first read after a block takes down |
//! | the MFI's FSM program (`MFIFPRAR`, `MFITXPTR`, `MFIRXPTR`), written (`ngfxe_ip_upp::mfi::fsm::Fsm::write`) | nothing, unless a due or a request moved |
//! | the MFI's `MFITXSR`, written ([`crate::lle::LleDevs`]'s write) | the transmit request, taken down past the FIFO's threshold, and its due, later for a fuller FIFO (`ngfxe_ip_upp::mfi::tx::MfiTx::due`) |
//! | the MFI's other named registers, read by the DSP as latches ([`mfi_latch`], `ngfxe_ip_upp::lle::Latches::read`) | nothing |
//! | the coder's `CODERCR`, read by the DSP: the fire code unit's status at the access's time (`ngfxe_ip_upp::coder`) | nothing: the unit raises no line at its command's end |
//! | the codec interface's `UIFCTDB` read, `UIFCRDB` written: the frame's words (`ngfxe_ip_upp::uif::codec::UifCodec`) | nothing: the frame's end is its due |
//! | the codec interface's `UIFCSTR`, read: bit 2 the frame sync, a function of the time (`UifCodec::sync`) | nothing |
//! | the RHEA bridge's registers, either way (`ngfxe_ip_lead3::rhea::Rhea`) | nothing |
//! | a PLL's registers, read by the DSP (`ngfxe_ip_upp::pll::Pll`'s DSP rows) | nothing |
//! | the CTSI's DSP-side registers ([`ctsi_port`]), the timing engine's with the block synced to the access first (`ngfxe_ip_upp::ctsi::Ctsi`'s `tdma_rd`, `tdma_wr`) | its outputs (the interrupt words, the window bits in `CTSIRTC`, the engine's strobes, the system select, the MCU's clock) and, after a sync, the block's due |
//! | the CTSI's `IIDR`s and `CTSIMCUIMCR`s, read by the MCU ([`mcu_port`]) | as the DSP's reads of the CTSI |
//! | the CTSI's MCU-side registers ([`mcu_ctsi`]): the reset latch, the interrupt depths and the timer's prescaler load, read; its counts, read, with the block synced to the access first; the depths, written | the lines a depth gates, which are among the CTSI's outputs; else as the DSP's accesses of the CTSI |
//! | the trace window, either way by the MCU (`ngfxe_part_trace::osmo`) | nothing: a message closed leaves the line it prints and its record pending |
//! | the NOR die, read by the MCU (`ngfxe_part_mem::nor`) | nothing another model reads; a read that flips the window's kind leaves an effect, and an unmodelled identifier word prints |
//!
//! An access is quiet when, checked after it, it moved no line, brought no due earlier ([`kept`]) and left nothing
//! pending (`Fab::nothing_pending`). The step's end then needs nothing it would not have needed without it: a model's
//! tick before its due changes nothing (rule 2 of `ngfxe_emu_machine`'s full audit), the inputs a device phase polls
//! belong to other devices, and the agents' inputs are as they were. So the access is no event and does not touch the
//! step: run-ahead crosses the step's end (`ngfxe_emu_core::StepCrossing::cross_step`), and the batch's step takes no
//! device phase unless something else asks for one. Not under `Shadow` (`--dsp shadow`), whose predictor follows the
//! device phases.
//!
//! Exact \[C\]: the CLI's end states are byte-identical with and without (the call, the search, the tune, the idle
//! screens), and the full audit and the LLE test runs pass. A run-time switch
//! ([`crate::node::UppNode::set_quiet_ports`], on as built); not state.
//!
//! The last two rows of the MCU's, the trace window and the CTSI's MCU side, have a switch of their own
//! ([`crate::node::UppNode::set_mcu_quiet`]). They are nine tenths of a modem's register accesses while it talks to an
//! application processor \[C: the MCU's accesses counted at a key and at a touch\]: its system takes and leaves an
//! interrupt lock around each short step and writes a trace of what it does, whether or not anything listens.

use ngfxe_emu_bus::DevId;
use ngfxe_emu_core::Width;
use ngfxe_ip_upp::coder;
use ngfxe_ip_upp::ctsi::{self, GROUPS, dsp, tdma};
use ngfxe_ip_upp::mfi;
use ngfxe_ip_upp::uif::codec;

use crate::devs::{Devs, id};

/// A register whose access may be quiet, with the marks checked after it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Port {
    /// `MFIRXSR`, read: the receive request.
    RxFifo,
    /// `MFITXSR`, written: the transmit request and its due.
    TxFifo,
    /// The FSMs' program written (`MFIFPRAR`, `MFITXPTR`, `MFIRXPTR`): every mark.
    MfiProgram,
    /// `UIFCTDB` or `UIFCSTR` read, `UIFCRDB` written: the frame's due.
    Codec,
    /// The RHEA bridge's latches: no marks.
    Rhea,
    /// A PLL's registers, read by the DSP: no marks.
    PllRead,
    /// The CTSI's quiet registers ([`ctsi_port`], [`mcu_port`]): its outputs, and the block's due when the access
    /// syncs it.
    Ctsi {
        /// The handler syncs the block to the access first (the timing engine's registers).
        sync: bool,
    },
    /// The NOR die, read by the MCU. No marks: [`crate::fabric::Fab`]'s quiet read checks the effect a read that flips
    /// the window's kind leaves (`ngfxe_part_mem::nor::NorAttach`'s `sync`, a `BusChange`) and the line an unmodelled
    /// identifier or CFI word prints.
    Nor,
    /// A register of the CTSI's MCU side ([`mcu_ctsi`]): marks as [`Port::Ctsi`]'s.
    McuCtsi {
        /// The handler syncs the block to the access first (the timer's counts).
        sync: bool,
    },
    /// The trace window, by the MCU. No marks: its messages are its own, and what a closed one prints or records is
    /// pending (`Fab::nothing_pending`).
    Trace,
    /// An MFI register the DSP reads as its latch alone ([`mfi_latch`]): no marks.
    MfiLatch,
    /// `CODERCR`, read by the DSP (`ngfxe_ip_upp::coder::CoderUnit::cr`): no marks, since the unit raises nothing at
    /// its command's end.
    CoderStatus,
}

impl Port {
    /// Whether the access brings the CTSI to its time first, which may move the block's due later.
    #[must_use]
    pub(crate) const fn synced(self) -> bool {
        matches!(self, Port::Ctsi { sync: true } | Port::McuCtsi { sync: true })
    }
}

/// What a quiet access must leave as it was: of the lines and dues only those the port's handler can move ([`marks`]).
/// A debug build takes the CTSI's whole outputs beside them, and [`kept`] checks the one against the other.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct Marks {
    of: Of,
    #[cfg(debug_assertions)]
    ctsi: Option<(ctsi::Outputs, u64)>,
}

/// The marks by what an access can move.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Of {
    /// Nothing: a latch read.
    Nothing,
    /// The MFI's requests, received and transmitted.
    Requests(bool, bool),
    /// ... with the dues of the receive path, the transmitter and the codec's frame.
    Dues {
        requests: (bool, bool),
        rx: u64,
        tx: u64,
        codec: u64,
    },
    /// The codec's frame's due.
    Codec(u64),
    /// The CTSI's outputs (as the CTSI-only phase takes them), and its due where the access synced it (else 0): a
    /// register written.
    Ctsi(ctsi::Outputs, u64),
    /// What the CTSI's sync moves (`Ctsi::ticked`), and its due: a synced register read, whose handler then only
    /// answers.
    Synced(ctsi::Ticked, u64),
    /// The MCU's IRQ and FIQ, the only lines an interrupt depth gates: a depth written.
    Depth(bool, bool),
}

/// The quiet port at byte offset `off` of the block `dev` on the DSP's I/O view, for a read or a write, if any.
#[must_use]
pub(crate) fn port(dev: DevId, off: u32, write: bool) -> Option<Port> {
    let off = off & !1;
    match (dev, write) {
        (id::LLE_MFI, false) if off == mfi::RXSR => Some(Port::RxFifo),
        (id::LLE_MFI, true) if off == mfi::tx::TXSR => Some(Port::TxFifo),
        (id::LLE_MFI, true) if off == mfi::fsm::FPRAR || off == mfi::fsm::TXPTR || off == mfi::fsm::RXPTR => {
            Some(Port::MfiProgram)
        }
        (id::UIF, false) if off == codec::CTDB || off == codec::CSTR => Some(Port::Codec),
        (id::UIF, true) if off == codec::CRDB => Some(Port::Codec),
        (id::LLE_MFI, false) if mfi_latch(off) => Some(Port::MfiLatch),
        (id::LLE_CODER, false) if off == coder::CR => Some(Port::CoderStatus),
        (id::LLE_RHEA, _) => Some(Port::Rhea),
        (d, false) if id::PLL.contains(&d) => Some(Port::PllRead),
        (id::CTSI, write) => ctsi_port(off, write),
        _ => None,
    }
}

/// Whether the DSP's read of the MFI register at even byte offset `off` reads its latch alone ([`Port::MfiLatch`]): a
/// named register, not `MFIRXSR` or `MFIFSMCR` (`ngfxe_ip_upp::mfi::Mfi` answers those two otherwise), not write-only.
#[must_use]
pub(crate) fn mfi_latch(off: u32) -> bool {
    off != mfi::RXSR
        && off != mfi::fsm::FSMCR
        && mfi::REGS
            .iter()
            .any(|r| u32::from(r.off) == off && r.class != ngfxe_ip_upp::lle::Class::Wo)
}

/// The quiet port of an MCU access of `w` to `dev` at `off`, if any: a read's ([`mcu_read_port`]); with `more`
/// ([`crate::node::UppNode::set_mcu_quiet`]) also the trace window's, either way, and a halfword's of the CTSI's MCU
/// side ([`mcu_ctsi`]).
#[must_use]
pub(crate) fn mcu_port(dev: DevId, off: u32, w: Width, write: bool, more: bool) -> Option<Port> {
    let read = if write { None } else { mcu_read_port(dev, off) };
    if read.is_some() || !more {
        return read;
    }
    match dev {
        id::OSMO => Some(Port::Trace),
        id::CTSI if w == Width::W16 => mcu_ctsi(off, write),
        _ => None,
    }
}

/// The CTSI's MCU-side registers whose access may be quiet ([`Port::McuCtsi`]): read, `CTSIARR`, the interrupt depths
/// `CTSIMCUIMMCVR` and `CTSIMCUFMMCVR`, and the timer's prescaler load, latches all, and its two counts (synced);
/// written, the depths' commands `CTSIMCUIMMR` and `CTSIMCUFMMR`, whose lines are among the block's outputs.
fn mcu_ctsi(off: u32, write: bool) -> Option<Port> {
    match (off, write) {
        (ctsi::ARR | ctsi::IMMCVR | ctsi::FMMCVR | ctsi::MTPLR, false) | (ctsi::IMMR | ctsi::FMMR, true) => {
            Some(Port::McuCtsi { sync: false })
        }
        (ctsi::MTPCR | ctsi::MTCR, false) => Some(Port::McuCtsi { sync: true }),
        _ => None,
    }
}

/// The quiet port of an MCU read of `dev` at `off`, if any: the CTSI's IIDRs and `CTSIMCUIMCR<n>` ([`Port::Ctsi`]),
/// which change only the CTSI's counts, and the NOR die ([`Port::Nor`]), whose status no other model reads (the DSP's
/// reads ask the die itself). The 3220's flash driver reads both at every pass of its wait while the die erases
/// (`IIDR3..7` against `IMCR3..7`: a source to serve suspends the erase).
#[must_use]
fn mcu_read_port(dev: DevId, off: u32) -> Option<Port> {
    if dev == id::NOR {
        return Some(Port::Nor);
    }
    let off = off & !1;
    let read_only = (0..GROUPS as u32).any(|g| ctsi::iidr_off(g) == off || ctsi::imcr(g) == off);
    (dev == id::CTSI && read_only).then_some(Port::Ctsi { sync: false })
}

/// The CTSI's registers whose DSP-side access may be quiet ([`Port::Ctsi`]): `CTSIDSPCCSR2/CCCR2`, the DSP's masks and
/// `CTSIRTC` either way, the IIDRs read (a write acknowledges), the DSP's latches `CTSIDSTR` and `CTSIHRFTCLR`, and the
/// timing engine's registers either way (synced). Not the MCU's registers, the sleep controller's (RET, SCC: its
/// events), the DMA-request routing (BRAIN reads it), or the two-sided `CTSIDSPCCSR1/CCCR1` (the MCU's FBUS and IrDA
/// clocks).
#[must_use]
pub(crate) fn ctsi_port(off: u32, write: bool) -> Option<Port> {
    let iidr = (0..GROUPS as u32).any(|g| ctsi::iidr_off(g) == off);
    match off {
        dsp::DSPCCSR2 | dsp::DSPCCCR2 | dsp::RTCSR | dsp::RTCCR | dsp::DSTR | dsp::HRFTCLR => {
            Some(Port::Ctsi { sync: false })
        }
        o if (dsp::dsp_imsr(0)..=dsp::dsp_imcr(GROUPS as u32 - 1)).contains(&o) => Some(Port::Ctsi { sync: false }),
        _ if iidr && !write => Some(Port::Ctsi { sync: false }),
        // the timing engine's registers: what the CTSI's `tdma_rd` and `tdma_wr` serve in LLE mode's table
        o if tdma::owns(o) => Some(Port::Ctsi { sync: true }),
        _ => None,
    }
}

/// The marks an access to `p`, a write where `write`, must keep, as the node's blocks stand; `None` outside LLE mode. A
/// write of `MFITXSR` or of the FSMs' program checks every mark of the MFI: the node first brings the receive path and
/// the transmit window to the access's time.
#[must_use]
pub(crate) fn marks(p: Port, write: bool, d: &Devs) -> Option<Marks> {
    let l = d.lle.as_deref()?;
    let c = &d.ctsi;
    let of = match p {
        Port::RxFifo => Of::Requests(l.mfi.rx_request(), l.mfi.tx_request()),
        Port::TxFifo | Port::MfiProgram => {
            let net = l.cell.as_deref().and_then(|c| c.bts.next_due()).unwrap_or(u64::MAX);
            let delay = l
                .rx_delay
                .as_deref()
                .and_then(crate::lle::air::RxDelay::next_due)
                .unwrap_or(u64::MAX);
            Of::Dues {
                requests: (l.mfi.rx_request(), l.mfi.tx_request()),
                rx: l
                    .mfi
                    .rx
                    .due()
                    .min(l.mfi.fsm.next().unwrap_or(u64::MAX))
                    .min(net)
                    .min(delay),
                tx: l.mfi.tx.due(),
                codec: l.codec_due(),
            }
        }
        Port::Codec => Of::Codec(l.codec_due()),
        Port::Rhea | Port::PllRead | Port::Nor | Port::Trace | Port::MfiLatch | Port::CoderStatus => Of::Nothing,
        // read, these answer a latch or the pending words
        Port::Ctsi { sync: false } | Port::McuCtsi { sync: false } if !write => Of::Nothing,
        Port::Ctsi { sync: true } | Port::McuCtsi { sync: true } if !write => Of::Synced(c.ticked(), c.tick_due()),
        // the depths' commands are the only registers of the MCU's side among the quiet writes (`mcu_ctsi`)
        Port::McuCtsi { .. } => Of::Depth(c.irq_active(), c.fiq_active()),
        Port::Ctsi { sync } => Of::Ctsi(c.outputs(), if sync { c.tick_due() } else { 0 }),
    };
    Some(Marks {
        of,
        #[cfg(debug_assertions)]
        ctsi: matches!(p, Port::Ctsi { .. } | Port::McuCtsi { .. })
            .then(|| (c.outputs(), if p.synced() { c.tick_due() } else { 0 })),
    })
}

/// The transmit due a write of `MFITXSR` moved later, as it was before: the node's record of the other models'
/// earliest due may hold it (`crate::fabric::StepCache::others_due`). The CTSI's device phase finds its own again.
#[must_use]
pub(crate) fn later_due(p: Port, before: &Marks, after: &Marks) -> Option<u64> {
    match (before.of, after.of) {
        (Of::Dues { tx: was, .. }, Of::Dues { tx, .. }) if p == Port::TxFifo && tx > was => Some(was),
        _ => None,
    }
}

/// Whether an access to `p` moved no line and brought no due earlier, from its marks `before` and `after`: every mark
/// as it was, but the transmit due after a write of `MFITXSR` and the CTSI's due after a synced access may come later.
#[must_use]
pub(crate) fn kept(p: Port, before: &Marks, after: &Marks) -> bool {
    let later = |was: u64, is: u64, may: bool| is == was || (may && is > was);
    let kept = match (before.of, after.of) {
        (
            Of::Dues {
                requests,
                rx,
                tx: was,
                codec,
            },
            Of::Dues {
                requests: r,
                rx: x,
                tx,
                codec: c,
            },
        ) => r == requests && x == rx && c == codec && later(was, tx, p == Port::TxFifo),
        (Of::Ctsi(o, was), Of::Ctsi(n, due)) => n == o && later(was, due, p.synced()),
        (Of::Synced(o, was), Of::Synced(n, due)) => n == o && later(was, due, true),
        (was, is) => is == was,
    };
    #[cfg(debug_assertions)]
    if let (Some((o, was)), Some((n, due))) = (before.ctsi, after.ctsi) {
        let whole = n == o && later(was, due, p.synced());
        assert_eq!(
            kept, whole,
            "{p:?}: the CTSI moved where its marks do not look: {before:?} {after:?}"
        );
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quiet_registers_are_the_fifos_the_codecs_words_and_the_bridge() {
        assert_eq!(port(id::LLE_MFI, mfi::RXSR, false), Some(Port::RxFifo));
        assert_eq!(port(id::LLE_MFI, mfi::RXSR + 1, false), Some(Port::RxFifo));
        assert_eq!(
            port(id::LLE_MFI, mfi::RXSR, true),
            None,
            "a write of MFIRXSR is the latch's"
        );
        assert_eq!(port(id::LLE_MFI, mfi::tx::TXSR, true), Some(Port::TxFifo));
        assert_eq!(
            port(id::LLE_MFI, mfi::tx::TXSR, false),
            Some(Port::MfiLatch),
            "a read of MFITXSR is its latch's"
        );
        assert_eq!(port(id::LLE_MFI, mfi::fsm::FPRAR, true), Some(Port::MfiProgram));
        assert_eq!(port(id::LLE_MFI, mfi::fsm::RXPTR, true), Some(Port::MfiProgram));
        assert_eq!(
            port(id::LLE_MFI, mfi::fsm::FSMCR, true),
            None,
            "the FSMs' control starts and stops them"
        );
        assert_eq!(
            port(id::LLE_MFI, 0x01C, false),
            Some(Port::MfiLatch),
            "MFIUPPDONSR read"
        );
        assert_eq!(port(id::LLE_MFI, 0x020, false), Some(Port::MfiLatch), "MFISIOAAR read");
        assert_eq!(port(id::LLE_MFI, 0x01C, true), None, "a latch written is no read");
        assert_eq!(
            port(id::LLE_MFI, mfi::fsm::FSMCR, false),
            None,
            "MFIFSMCR's bit 10 is the RX FSM's"
        );
        assert_eq!(
            port(id::LLE_MFI, mfi::fsm::FPRAR, false),
            None,
            "a write-only register's read is refused"
        );
        assert_eq!(port(id::LLE_MFI, 0x05C, false), None, "no register there");
        assert_eq!(
            port(id::LLE_CODER, coder::CR, false),
            Some(Port::CoderStatus),
            "CODERCR read"
        );
        assert_eq!(
            port(id::LLE_CODER, coder::CR, true),
            None,
            "CODERCR written starts a command"
        );
        assert_eq!(port(id::LLE_CODER, 0x002, false), None, "CODERDR read takes a word");
        assert_eq!(port(id::UIF, codec::CTDB, false), Some(Port::Codec));
        assert_eq!(port(id::UIF, codec::CSTR, false), Some(Port::Codec));
        assert_eq!(port(id::UIF, codec::CSTR, true), None);
        assert_eq!(port(id::UIF, codec::CRDB, true), Some(Port::Codec));
        assert_eq!(port(id::UIF, codec::CTDB, true), None);
        assert_eq!(port(id::LLE_RHEA, 2, true), Some(Port::Rhea));
        assert_eq!(port(id::PLL[0], 0, false), Some(Port::PllRead));
        assert_eq!(port(id::PLL[1], 0x26, false), Some(Port::PllRead));
        assert_eq!(port(id::PLL[0], 0, true), None, "a PLLCR write restarts the settle");
        assert_eq!(
            port(id::CTSI, 0x104, true),
            None,
            "the CTSI's registers move lines and dues"
        );
    }

    /// Marks with no whole outputs beside them.
    fn only(of: Of) -> Marks {
        Marks {
            of,
            #[cfg(debug_assertions)]
            ctsi: None,
        }
    }

    #[test]
    fn a_request_moved_or_a_due_brought_forward_is_not_quiet() {
        let dues = |requests, rx, tx, codec| {
            only(Of::Dues {
                requests,
                rx,
                tx,
                codec,
            })
        };
        let m = dues((true, false), 70, 100, 50);
        assert!(kept(Port::TxFifo, &m, &m) && kept(Port::MfiProgram, &m, &m));
        assert!(
            !kept(Port::TxFifo, &m, &dues((true, false), 80, 100, 50)),
            "the receive path's due as it was"
        );
        let later = dues((true, false), 70, 120, 50);
        assert!(kept(Port::TxFifo, &m, &later), "a later due is kept");
        assert_eq!(later_due(Port::TxFifo, &m, &later), Some(100));
        assert!(!kept(Port::TxFifo, &m, &dues((true, false), 70, 90, 50)));
        assert!(!kept(Port::TxFifo, &m, &dues((true, true), 70, 100, 50)));
        assert!(!kept(Port::TxFifo, &m, &dues((true, false), 70, 100, 49)));
        assert!(!kept(Port::MfiProgram, &m, &later), "only MFITXSR's due may come later");
        assert_eq!(later_due(Port::MfiProgram, &m, &later), None);
        let r = only(Of::Requests(true, false));
        assert!(kept(Port::RxFifo, &r, &r));
        assert!(!kept(Port::RxFifo, &r, &only(Of::Requests(false, false))));
        assert!(!kept(Port::Codec, &only(Of::Codec(50)), &only(Of::Codec(49))));
    }

    #[test]
    fn the_ctsis_quiet_registers_are_the_dsps_own() {
        let quiet = Some(Port::Ctsi { sync: false });
        let synced = Some(Port::Ctsi { sync: true });
        for w in [false, true] {
            assert_eq!(port(id::CTSI, dsp::DSPCCSR2, w), quiet, "CTSIDSPCCSR2");
            assert_eq!(port(id::CTSI, dsp::DSPCCCR2, w), quiet, "CTSIDSPCCCR2");
            assert_eq!(port(id::CTSI, dsp::RTCSR, w), quiet, "CTSIRTCSR");
            assert_eq!(port(id::CTSI, dsp::RTCCR, w), quiet, "CTSIRTCCR");
            for g in 0..GROUPS as u32 {
                assert_eq!(port(id::CTSI, dsp::dsp_imsr(g), w), quiet, "CTSIDSPIMSR{}", g + 1);
                assert_eq!(port(id::CTSI, dsp::dsp_imcr(g), w), quiet, "CTSIDSPIMCR{}", g + 1);
            }
            for off in [
                tdma::FTC,
                tdma::FC,
                tdma::FTCITR,
                tdma::SCSBFTCR,
                tdma::PSFTCWCR,
                tdma::FCCR,
                tdma::TASTR,
            ] {
                assert_eq!(port(id::CTSI, off, w), synced, "the engine's +0x{off:03X}");
            }
            // the sleep controller (its events), the DMA-request routing (BRAIN reads it), the two-sided clock control
            // (the MCU's FBUS and IrDA clocks), the MCU's own registers
            for off in [
                0x000,
                0x002,
                0x008,
                0x022,
                0x038,
                0x03C,
                0x03E,
                0x040,
                0x042,
                dsp::DSPCCSR1,
                dsp::DSPCCCR1,
                0x0FE,
                0x10A,
                0x112,
            ] {
                assert_eq!(port(id::CTSI, off, w), None, "+0x{off:03X}");
            }
        }
        for g in 0..GROUPS as u32 {
            let off = ctsi::iidr_off(g);
            assert_eq!(port(id::CTSI, off, false), quiet, "an IIDR read");
            assert_eq!(port(id::CTSI, off, true), None, "an IIDR written acknowledges");
        }
    }

    #[test]
    fn the_mcu_s_quiet_reads_are_the_ctsi_s_pending_words_and_masks_and_the_die() {
        let ctsi = Some(Port::Ctsi { sync: false });
        let read = |dev, off| mcu_port(dev, off, Width::W16, false, false);
        for g in 0..GROUPS as u32 {
            assert_eq!(read(id::CTSI, ctsi::iidr_off(g)), ctsi, "IIDR{}", g + 1);
            assert_eq!(read(id::CTSI, ctsi::imcr(g)), ctsi, "CTSIMCUIMCR{}", g + 1);
            assert_eq!(read(id::CTSI, ctsi::imsr(g)), None, "CTSIMCUIMSR{}", g + 1);
        }
        for off in [0, 2, 0x8000, 0x00FF_FFFE] {
            assert_eq!(read(id::NOR, off), Some(Port::Nor), "the die at +0x{off:X}");
        }
        assert_eq!(read(id::UIF, codec::CSTR), None, "the codec interface is the DSP's");
        assert_eq!(read(id::CTSI, ctsi::ARR), None, "the switch off");
        assert_eq!(read(id::OSMO, 0), None, "the switch off");
    }

    #[test]
    fn the_mcu_s_further_quiet_accesses_are_the_trace_and_its_side_of_the_ctsi() {
        let at = |dev, off, w, write| mcu_port(dev, off, w, write, true);
        let (latch, count) = (Some(Port::McuCtsi { sync: false }), Some(Port::McuCtsi { sync: true }));
        for w in [Width::W8, Width::W16, Width::W32] {
            for write in [false, true] {
                assert_eq!(at(id::OSMO, 0x00FD_0000, w, write), Some(Port::Trace));
                assert_eq!(at(id::BRAIN, 0x10, w, write), None);
            }
        }
        for off in 0..0x126 {
            let read = match off {
                ctsi::ARR | ctsi::IMMCVR | ctsi::FMMCVR | ctsi::MTPLR => latch,
                ctsi::MTPCR | ctsi::MTCR => count,
                _ => mcu_read_port(id::CTSI, off),
            };
            let write = matches!(off, ctsi::IMMR | ctsi::FMMR).then_some(Port::McuCtsi { sync: false });
            assert_eq!(at(id::CTSI, off, Width::W16, false), read, "+0x{off:03X} read");
            assert_eq!(at(id::CTSI, off, Width::W16, true), write, "+0x{off:03X} written");
            assert_eq!(
                at(id::CTSI, off, Width::W32, true),
                None,
                "a word's reaches the register beside it too"
            );
        }
    }

    /// The engine's registers are the DSP's latches, counters and captures of LLE mode's table but the DMA-request
    /// routing and the two latches no model reads.
    #[test]
    fn the_engines_registers_are_its_rows() {
        for row in &dsp::ROWS {
            let off = u32::from(row.off);
            let engine = row.owner == dsp::Owner::Dsp
                && matches!(
                    row.rule,
                    dsp::Rule::Latch { .. } | dsp::Rule::Counter | dsp::Rule::Capture
                )
                && !matches!(off, 0x03C | 0x03E | dsp::DSTR | dsp::HRFTCLR);
            assert_eq!(tdma::owns(off), engine, "{} +0x{off:03X}", row.name);
        }
    }

    #[test]
    fn a_ctsi_access_that_moved_a_word_or_brought_its_due_forward_is_not_quiet() {
        let o = ctsi::Outputs {
            pending: [1, 2, 3, 4, 5, 6, 7],
            requests: [0, 0, 1, 0, 0, 0, 0],
            mcu: (false, false, false),
            sssr: 0x41,
            rtc: 5,
            engine: (2, [10, 20]),
        };
        let marks = |ctsi, due| Marks {
            of: Of::Ctsi(ctsi, due),
            #[cfg(debug_assertions)]
            ctsi: Some((ctsi, due)),
        };
        let m = marks(o, 1_000);
        let with = |ctsi| marks(ctsi, 1_000);
        let sync = Port::Ctsi { sync: true };
        let latch = Port::Ctsi { sync: false };
        assert!(kept(sync, &m, &m) && kept(latch, &m, &m));
        let mut p = o.pending;
        p[4] |= 0x10;
        assert!(
            !kept(latch, &m, &with(ctsi::Outputs { pending: p, ..o })),
            "a source raised"
        );
        assert!(
            !kept(
                latch,
                &m,
                &with(ctsi::Outputs {
                    requests: [0; GROUPS],
                    ..o
                })
            ),
            "a request taken"
        );
        assert!(
            !kept(
                latch,
                &m,
                &with(ctsi::Outputs {
                    mcu: (true, false, false),
                    ..o
                })
            ),
            "the MCU's IRQ"
        );
        assert!(
            !kept(latch, &m, &with(ctsi::Outputs { rtc: 4, ..o })),
            "a window closed"
        );
        assert!(
            !kept(
                latch,
                &m,
                &with(ctsi::Outputs {
                    engine: (2, [11, 20]),
                    ..o
                })
            ),
            "a strobe pulsed"
        );
        assert!(
            !kept(latch, &m, &with(ctsi::Outputs { sssr: 0x40, ..o })),
            "the system select"
        );
        assert!(kept(sync, &m, &marks(o, 1_200)), "a sync took an edge: the due later");
        assert!(!kept(sync, &m, &marks(o, 900)), "a compare brought forward");
        assert!(
            !kept(latch, &m, &marks(o, 1_200)),
            "only a synced access's due may come later"
        );
        // a synced read's marks, and a depth's
        let read = |pending, engine, due| only(Of::Synced((pending, Some(engine)), due));
        let r = read(o.pending, o.engine, 1_000);
        assert!(kept(sync, &r, &r) && kept(sync, &r, &read(o.pending, o.engine, 1_200)));
        assert!(!kept(sync, &r, &read(o.pending, o.engine, 900)), "the due forward");
        assert!(!kept(sync, &r, &read(p, o.engine, 1_000)), "a source raised");
        assert!(!kept(sync, &r, &read(o.pending, (3, [10, 20]), 1_000)), "a strobe");
        let depth = Port::McuCtsi { sync: false };
        let lines = |irq, fiq| only(Of::Depth(irq, fiq));
        assert!(kept(depth, &lines(false, true), &lines(false, true)));
        assert!(
            !kept(depth, &lines(false, false), &lines(true, false)),
            "the IRQ let through"
        );
    }
}
