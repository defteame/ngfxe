// SPDX-License-Identifier: MPL-2.0

//! SCU, the serial control unit: the serial master of the RF bus to the RF die \[S: `SCUAR/LDR/HDR` address and data,
//! `HW_RFBusAccessCompleteInt`\], as the DSP drives it in LLE mode. It is named latches ([`crate::lle::Latches`]) plus
//! the transfers: a DSP write of `SCUAR` with its start bit sends a frame to the RF die behind the unit's port
//! ([`RfBusTarget`]; the node puts the board's RF die there, `ngfxe_part_rf::RfDie`), and a read's answer lands in the
//! data registers. The scheduled command, a frame the unit sends at a time ([`Scu::scheduled`]), is below; the NHM-7's
//! HAGAR takes it at the CTSI's serial compare ([`Scu::scheduled_write`]) \[C:run on NHM-7, D: the encoding\].
//!
//! Where it is \[S\]: at `0x06010700` (DSP ports `0x8380`–`0x838A`), the window the node's block table calls `RxM`. By
//! size SCU and RxM are one unordered pair over `{0x06010600, 0x06010700}` \[D\]; two facts order it:
//! - the protocol \[C: `main`'s RF initialisation, 04.08 `0x84BEB4`, the bare boot\]: poll `+0x002` bit 12 until it
//!   reads 1, write `+0x008` and an address word to `+0x002`, poll again, read a word from `+0x004`. That is the shape
//!   of `SCUAR` and `SCULDR`, not of the RX modem's data buffers (`RXMODEMDBR`, `RXMODEMSAR`) \[S\];
//! - the reset value: the first poll comes before any write to `+0x002`, so bit 12 reads 1 out of reset; ESIM's list
//!   resets `SCUAR` to `0x1000` and `RXMODEMDBR` to 0 \[R: the list's reset values are commentary, here only evidence
//!   of identity\].
//!
//! So the block at `0x06010600`, which the DSP never reaches, is RxM ([`crate::rxm`]). In HLE mode the node's table
//! names the two windows the other way round (both are scratch there); renaming them is a golden move.
//!
//! A transfer \[C unless tagged: the six builds' RF-bus routines (A 04.08 `0x840D54` reads, `0x840DE1` writes, the
//! synthesiser `0x429BF0`, the AGC `0x01D20B`, the version `0x84BEB4`) and their transfers in LLE mode, the lab's
//! `rf-traffic`\]:
//!
//! | Register | Role |
//! |---|---|
//! | `SCUAR` | bits 5–0 the frame's address field (the RF die's register in bits 5–1, bit 0 set for a read); bit 10, set in every transfer the code makes, is the start \[S\]; a write without it only latches |
//! | `SCUDLR` | the data's length less one: 15 (16 bits) or 21 (22 bits) in the measured transfers, the code's per-register table in its generic routines |
//! | `SCUHDR`:`SCULDR` | the data: `SCULDR` its low 16 bits, `SCUHDR` the bits above (a 22-bit transfer); written before the start, read after a read's |
//! | `SCUCR`, `SCURALR` | written at the RF initialisation (`SCURALR` 0) \[U: their bits\]; no transfer depends on them here |
//!
//! Only the DSP's writes start a transfer; the MCU never reaches the block \[C\]. A transfer takes no time \[S\]:
//! `SCUAR` bit 12 always reads 1 (idle), as the firmware's polls need on the six builds (04.08 polls it before its
//! first transfer and after each address; RM-37 before `main`'s first idle). A read with no die behind the port leaves
//! the data registers as they are \[S\].
//!
//! The DSP's use \[C: 04.08 reached\]: `SCUCR` 3 writes, `SCUAR` 15 reads and 11 writes, `SCULDR` 10 writes and a read,
//! `SCUHDR` 3, `SCUDLR` 14, `SCURALR`, `SCUSCAR` and `SCUSCLDR` one write each.
//!
//! The scheduled command \[C:fw: RH-19 06.31's synthesiser routine `0x42C071`–`0x42C07B`, its queue's loader
//! `0x4261F4`–`0x4262A1` and the SCSB interrupt's handler `0x019B21`; D where tagged\]: once the phone is camped, the code
//! queues its synthesiser words with a time instead of sending them. The loader writes the first frame's data to
//! `SCUSCLDR`, its address word to `SCUSCAR` and its time to the CTSI's `SCSBFTCR`; at the compare's match the unit sends
//! the frame and the CTSI raises the DSP-only IIDR6 bit 1, whose handler loads the next frame the same way, or parks the
//! compare past the frame when the queue is empty, `SCUSCAR` and `SCUSCLDR` then 0 \[D\]. The synthesiser routine forms
//! the address word as `0x1E48` with the word's bits 17–16 in its lowest bits, where its direct path forms `SCUAR`'s
//! `0x410` with them in bits 2–1 and writes `SCUDLR` 15: so `SCUSCAR` holds the register itself in bits 4–0, the length
//! less one in bits 13–9 (15) and bit 6 set in every queued word \[D\]; `SCUSCHDR` is never written (16-bit frames). The
//! frames of 06.31 on the cell: the receive dividers of its windows and the transmit divider of each burst \[C:run\].
//! The Helgo builds queue theirs the same way (RH-20 06.34: 2,577 frames by 250 M steps, receive and transmit
//! dividers) \[C:run\]. The node sends the frame at the CTSI's match ([`Scu::scheduled`]) to a die whose model takes
//! scheduled frames (`ngfxe_part_rf::RfDie::takes_scheduled`): the Mjoelner's; the Helgo's tune rules stand in for them
//! (the known limitation `ngfxe-node-upp::helgo-scheduled`).
//!
//! A die that takes whole words ([`RfBusTarget::takes_words`]: the Hugin+ of RH-64) gets 24-bit words with no address
//! field \[C:fw: RH-64 7.02\]:
//! - at once (`0x81CB4E`): `SCUDLR` 24, so a frame of 25 bits; the word's bits 15–0 in `SCULDR`, its bits 20–16 in
//!   `SCUHDR`'s bits 4–0 and its bits 23–21 in `SCUHDR`'s bits 8–6, bit 5 between them 0 ([`word_of_frame`]); then 0 to
//!   `SCUAR`, so that write alone is the start \[D\];
//! - at a time (`0x019BD9`, `0x01A766`): `SCUSCAR` holds the word's bits 23–16 in its bits 7–0 beside the length's 15,
//!   `SCUSCLDR` its bits 15–0 ([`Scu::scheduled_word`]). With nothing left to send the code sets the compare past the
//!   frame and leaves the slot as it was \[C\].

use ngfxe_emu_bus::{Device, Fidelity, Rung};
use ngfxe_emu_core::{Access, Ctx, Effects, MasterId, ResetKind, Width};
use ngfxe_emu_state::{Visit, Visitor};

use crate::lle::{Class, LatchBlock, LatchReg, Latches, SerialPort, reg};
use crate::uif::cbus::width_mask;

/// The block's first MCU byte \[C\] (the firmware's access-control table); that it is SCU's is \[S\].
pub const BASE: u32 = 0x0601_0700;
/// Its window \[C\].
pub const SIZE: u32 = 0x016;
/// `SCUAR`'s idle flag: bit 12 \[S\].
pub const AR_IDLE: u16 = 1 << 12;
/// `SCUAR`'s start bit: 10 \[S\].
pub const AR_START: u16 = 1 << 10;
/// `SCUAR`'s address field: bits 5–0 (the register in bits 5–1, bit 0 a read) \[C\].
pub const AR_ADDR: u16 = 0x3F;
/// `SCUAR`'s offset.
pub const AR: u32 = 0x002;
/// `SCULDR`'s offset.
pub const LDR: u32 = 0x004;
/// `SCUHDR`'s offset.
pub const HDR: u32 = 0x006;
/// `SCUDLR`'s offset.
pub const DLR: u32 = 0x008;
/// `SCUSCAR`'s offset: the scheduled frame's register and length.
pub const SCAR: u32 = 0x00C;
/// `SCUSCHDR`'s offset: the scheduled frame's data above its low 16 bits.
pub const SCHDR: u32 = 0x00E;
/// `SCUSCLDR`'s offset: the scheduled frame's low 16 bits.
pub const SCLDR: u32 = 0x010;
/// `SCUSCAR`'s register: bits 4–0 \[D\].
pub const SCAR_REG: u32 = 0x1F;
/// `SCUSCAR` bit 6: set in every frame the code queues \[D\]; clear, nothing is sent \[S\].
pub const SCAR_QUEUED: u32 = 1 << 6;
/// `SCUSCAR`'s length less one: bits 13–9 \[D: 15 in every queued word, `SCUDLR`'s value for the same frames; S: the
/// field's width, `SCUDLR`'s five bits\].
pub const SCAR_LEN_SHIFT: u32 = 9;
/// The unit's serial frame: `SCUAR` with its start bit, `SCUDLR`, `SCUHDR`:`SCULDR`.
pub const PORT: SerialPort = SerialPort {
    ar: AR,
    dlr: DLR,
    hdr: HDR,
    ldr: LDR,
    start: AR_START,
    addr: AR_ADDR,
};

/// The unit's frame to a die that takes whole words ([`RfBusTarget::takes_words`]): no address field, and any DSP write
/// of `SCUAR` starts it \[D\].
pub const WORD_PORT: SerialPort = SerialPort {
    start: 0,
    addr: 0,
    ..PORT
};
/// That frame's bits: the 24-bit word and the 0 the code puts after its first three \[C\].
pub const WORD_FRAME_BITS: u8 = 25;
/// `SCUSCAR`'s length field, less one, for a scheduled word: its low 16 bits \[C\].
pub const SCAR_WORD_LEN: u32 = 15;

/// The 24-bit word in a 25-bit frame's data: its bits 24–22 over its bits 20–0.
#[must_use]
pub const fn word_of_frame(data: u32) -> u32 {
    (((data >> 22) & 7) << 21) | (data & 0x1F_FFFF)
}

/// The RF bus's far end, which the unit's transfers reach (the node adapts the RF die to it).
pub trait RfBusTarget {
    /// One transfer: `addr` the frame's 6-bit address field (bit 0 set for a read), `bits` the data's length, `data`
    /// what a write carries. Returns a read's answer; `None` for a write, or when nothing answers.
    fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32>;

    /// Whether the far end takes whole 24-bit words ([`RfBusTarget::word`]) in place of frames with an address field.
    fn takes_words(&self) -> bool {
        false
    }

    /// One 24-bit word, to a far end that takes them ([`RfBusTarget::takes_words`]).
    fn word(&mut self, _: u32) {}
}

/// No RF die on the bus: every transfer goes unanswered.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct NoDie;

impl RfBusTarget for NoDie {
    fn transfer(&mut self, _: u8, _: u8, _: u32) -> Option<u32> {
        None
    }
}

/// The registers (ESIM's names \[C\]; classes \[R\]).
pub const REGS: [LatchReg; 11] = [
    reg(0x000, "SCUCR", Class::Rw),
    // bit 12 reads 1: the unit idle, every transfer done at once [S]
    LatchReg {
        ones: AR_IDLE,
        ..reg(0x002, "SCUAR", Class::Rw)
    },
    reg(0x004, "SCULDR", Class::Rw),
    reg(0x006, "SCUHDR", Class::Rw),
    reg(0x008, "SCUDLR", Class::Rw),
    reg(0x00A, "SCURALR", Class::Rw),
    reg(SCAR as u16, "SCUSCAR", Class::Rw),
    reg(SCHDR as u16, "SCUSCHDR", Class::Rw),
    reg(SCLDR as u16, "SCUSCLDR", Class::Rw),
    reg(0x012, "SCUTXSIORDR", Class::Ro),
    reg(0x014, "SCURXSIORDR", Class::Ro),
];

/// The block, with the names and offsets of ESIM's list (SCU) \[C\]. Which of the pair {SCU, RxM} it is follows from
/// the address/data protocol at +0x002/+0x004 \[C, D\] and SCUAR's reset value in ESIM's list \[R\].
pub const BLOCK: LatchBlock = LatchBlock {
    device: <Scu as Device>::FIDELITY.device,
    base: BASE,
    size: SIZE,
    regs: &REGS,
};

/// The section's leaf (LLE mode only).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("scu", "lle", crate::lle::LLE_STATE_VERSION);

/// SCU's DSP side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scu {
    /// The named latches (the block's section, [`SECTION`]).
    pub latches: Latches,
}

impl Scu {
    /// The block's latches for a node whose DSP agent is bus master `dsp`.
    #[must_use]
    pub fn new(dsp: MasterId) -> Scu {
        Scu {
            latches: Latches::new(&BLOCK, dsp),
        }
    }

    /// A write by either side with the RF bus behind the unit: the latch as [`Device::write`] keeps it, and a DSP write
    /// of `SCUAR` with its start bit sends the frame, a read's answer landing in `SCUHDR`:`SCULDR`. To a far end that
    /// takes whole words every DSP write of `SCUAR` sends one, if `SCUDLR` has a word's length ([`WORD_FRAME_BITS`]).
    pub fn write_bus(&mut self, a: &Access, value: u32, fx: &mut Effects, bus: &mut impl RfBusTarget) {
        self.latches.write(a, value, fx);
        if bus.takes_words() {
            self.latches.send_frame(&WORD_PORT, a, value, |_, bits, data| {
                if bits == WORD_FRAME_BITS {
                    bus.word(word_of_frame(data));
                }
                None
            });
            return;
        }
        self.latches
            .send_frame(&PORT, a, value, |addr, bits, data| bus.transfer(addr, bits, data));
    }

    /// The scheduled frame, which the unit sends at the CTSI's `SCSBFTCR` match: the frame's address field (the register
    /// [`SCAR_REG`] names, written), its length ([`SCAR_LEN_SHIFT`]) and its data (`SCUSCHDR`:`SCUSCLDR`, to the length);
    /// `None` when [`SCAR_QUEUED`] is clear. The latches stay as they are: the DSP's handler loads the next frame.
    #[must_use]
    pub fn scheduled(&self) -> Option<(u8, u8, u32)> {
        let ar = self.latches.peek(SCAR);
        if ar & SCAR_QUEUED == 0 {
            return None;
        }
        let reg = (ar & SCAR_REG) as u8;
        let bits = (((ar >> SCAR_LEN_SHIFT) & 0x1F) + 1) as u8;
        let data = (self.latches.peek(SCHDR) << 16) | self.latches.peek(SCLDR);
        Some((reg << 1, bits, data & width_mask(bits)))
    }

    /// The scheduled word, for a far end that takes whole words, sent at the CTSI's `SCSBFTCR` match: `SCUSCAR`'s bits
    /// 7–0 over `SCUSCLDR`; `None` when the slot holds no word's length ([`SCAR_WORD_LEN`]).
    #[must_use]
    pub fn scheduled_word(&self) -> Option<u32> {
        let ar = self.latches.peek(SCAR);
        ((ar >> SCAR_LEN_SHIFT) & 0x1F == SCAR_WORD_LEN).then(|| ((ar & 0xFF) << 16) | self.latches.peek(SCLDR))
    }

    /// Sends the scheduled frame ([`Scu::scheduled`]) to `bus` at once: the NHM-7's path at the CTSI's serial compare,
    /// whose code schedules its 16-bit register 8 writes as `0x1E48` and leaves the slot idle with zero \[C:run\].
    pub fn scheduled_write(&self, bus: &mut impl RfBusTarget) {
        if let Some((addr, bits, data)) = self.scheduled() {
            let _ = bus.transfer(addr, bits, data);
        }
    }
}

impl Visit for Scu {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.latches.visit(v);
    }
}

impl Device for Scu {
    // The transfers take no time: their time at the RF bus's 13 MHz (≈ 1.7 µs for 22 bits) and
    // HW_RFBusAccessCompleteInt are L2's. The scheduled frame goes at the compare's match, sent by the node; only its
    // writes are modelled.
    const FIDELITY: Fidelity = Fidelity {
        device: "SCU",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.latches.read(a, fx)
    }

    /// The latch alone: a transfer needs the bus behind the unit ([`Scu::write_bus`], the node's dispatch).
    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        self.latches.write(a, value, fx);
    }

    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(self.latches.peek(off))
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.latches.reset();
    }
}
