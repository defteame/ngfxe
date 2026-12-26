// SPDX-License-Identifier: MPL-2.0

//! Quiet ports (`docs/architecture/machine.md#the-rule`): the DSP's I/O accesses that change nothing a step's end looks
//! at, so they neither end a run across steps nor bring a device phase. The blocks' rows are the 2G body's
//! ([`ngfxe_ip_upp::quiet`]), as on TIKU; the CTSI's are the UPP8M's registers of it ([`ctsi_port`]), at the same offsets
//! on this die.
//!
//! What an access can move besides its block's own data ([`Moves`]) is what the rule checks after it ([`marks`],
//! [`due`]): nothing for a latch, a buffer's word or a pending word read; the MFI's receive request for `MFIRXSR`; the
//! DSP's requests for a mask written; for the MFI's and the SCU's writes, before which the node hears the receive path,
//! runs the RX FSM's due entries and takes the transmit window's samples (`crate::radio`), the CTSI's pending words, the
//! MFI's two requests and the radio's due; for the CTSI's window bits and timing engine, synced to the access, the
//! CTSI's outputs and its due; for the DSP's clocks whether the codec interface has its own (`crate::codec`).
//!
//! An access is quiet when its marks are as they were, its due is at or past the quiet window's end (the other models'
//! are there already: the device phase that set the window found them so, and an access that is no quiet one touches the
//! step, which brings the next phase at its end), and it left nothing pending (`Fab::nothing_pending`). The step's end
//! then needs nothing it would not have needed without it: a model's tick before its due changes nothing, and both
//! cores' inputs are as they were. So the access gives its event back and leaves the step as touched as it was. A due
//! moved later leaves the quiet window ending sooner than it needs to: the device phase there does nothing.
//!
//! The switch [`crate::levers::QUIET_PORTS`], each row apart by its name for the tests ([`ROWS`]). Not state.

use ngfxe_emu_bus::DevId;
use ngfxe_ip_upp::ctsi::{self, GROUPS, dsp, tdma};
use ngfxe_ip_upp::quiet;
pub use ngfxe_ip_upp::quiet::{ALL_ROWS, Moves, Port, ROWS};

use crate::answer::{Answer, of_row};
use crate::devs::Devs;

/// The quiet port at byte offset `off` of block `dev` on the DSP's I/O view, for a read or a write, if any, with what
/// its access can move.
#[must_use]
pub fn port(dev: DevId, off: u32, write: bool) -> Option<(Port, Moves)> {
    let off = off & !1;
    match of_row(usize::from(dev.0))? {
        Answer::Mfi => quiet::mfi(off, write),
        Answer::Coder => quiet::coder(off, write),
        Answer::Scu => quiet::scu(off, write),
        Answer::Uif => quiet::uif(off, write),
        Answer::Rhea => Some((Port::Rhea, Moves::Nothing)),
        Answer::Ctsi => ctsi_port(off, write).map(|m| (Port::Ctsi, m)),
        _ => None,
    }
}

/// Whether an access to the CTSI's register at even byte offset `off` may be quiet ([`Port::Ctsi`]), and what it can
/// move: the DSP's masks, read (nothing) or written (the DSP's requests); an `IIDR` read (nothing: a write
/// acknowledges); the DSP's clocks `CTSIDSPCCSR2/CCCR2`, its window bits `CTSIRTC` and its latches `CTSIDSTR` and
/// `CTSIHRFTCLR` either way, and the timing engine's registers either way (`ngfxe_ip_upp::ctsi::tdma::owns`), synced to
/// the access (the CTSI's outputs and due). Not the MCU's registers, the sleep controller's (its events), the DMA
/// requests' routing, or the two-sided `CTSIDSPCCSR1/CCCR1`.
#[must_use]
pub fn ctsi_port(off: u32, write: bool) -> Option<Moves> {
    let mask = off >= dsp::dsp_imsr(0) && off <= dsp::dsp_imcr(GROUPS as u32 - 1);
    if mask {
        return Some(if write { Moves::Lines } else { Moves::Nothing });
    }
    if !write && (0..GROUPS as u32).any(|g| ctsi::iidr_off(g) == off) {
        return Some(Moves::Nothing);
    }
    let own = matches!(
        off,
        dsp::DSPCCSR2 | dsp::DSPCCCR2 | dsp::RTCSR | dsp::RTCCR | dsp::DSTR | dsp::HRFTCLR
    );
    (own || tdma::owns(off)).then_some(Moves::Ctsi)
}

/// What a quiet access must leave as it was, the fields its [`Moves`] names ([`marks`]); the others stay at their
/// defaults on both sides.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    /// The MFI's receive and transmit requests, each a line of the DSP's.
    requests: (bool, bool),
    /// The CTSI's requests to the DSP, its masks applied.
    lines: [u16; GROUPS],
    /// The interrupt sources' pending words.
    pending: [u16; GROUPS],
    /// The CTSI's outputs: the pending words, both cores' lines, the system select, the window bits, the engine's
    /// strobes, the MCU's clock.
    ctsi: ctsi::Outputs,
    /// Whether the codec interface has its clock.
    clocked: bool,
}

/// The marks of an access that can move `m`, as the node's blocks stand.
#[must_use]
#[inline]
pub fn marks(m: Moves, d: &Devs) -> Marks {
    let mut k = Marks::default();
    match m {
        Moves::Nothing => {}
        Moves::RxRequest => k.requests.0 = d.lle.as_deref().is_some_and(|l| l.mfi.rx_request()),
        Moves::Lines => k.lines = d.ctsi.dsp_requests(),
        Moves::Radio => {
            k.requests = d
                .lle
                .as_deref()
                .map_or((false, false), |l| (l.mfi.rx_request(), l.mfi.tx_request()));
            k.pending = core::array::from_fn(|g| d.ctsi.pending_of(g));
        }
        Moves::Ctsi => (k.ctsi, k.clocked) = (d.ctsi.outputs(), crate::codec::clocked(&d.ctsi)),
    }
    k
}

/// The due an access that can move `m` may have brought nearer, as the node's blocks stand: the radio's or the CTSI's;
/// none for the others. The CTSI's is its next acting tick with `edges` ([`crate::levers::CTSI_EDGES`]); on the DSP's
/// own node (`own`, `crate::second`) of that the timing engine's alone, for the MCU's timer stands there as it was when
/// the DSP went out: a match of it long moved away would hide a time the DSP sets.
#[must_use]
#[inline]
pub fn due(m: Moves, d: &Devs, edges: bool, own: bool) -> u64 {
    match m {
        Moves::Radio => d.lle.as_deref().map_or(u64::MAX, crate::devs::DspSide::radio_due),
        Moves::Ctsi if edges && own => d.ctsi.engine_due(),
        Moves::Ctsi if edges => d.ctsi.acting_due(),
        Moves::Ctsi => d.ctsi.tick_due(),
        Moves::Nothing | Moves::RxRequest | Moves::Lines => u64::MAX,
    }
}
