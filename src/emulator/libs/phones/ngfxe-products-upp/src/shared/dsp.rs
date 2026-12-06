// SPDX-License-Identifier: MPL-2.0

//! The DSP program of a UPP8M build: the slot that runs it, where its image holds it, its identity and how it lays out
//! the MDI. The identity (a digest and a length) is the library census's, copied from the build's row in the product
//! catalog's `builds.yaml` (the descriptors read no knowledge table) and held to it by the product catalog test; no
//! firmware byte is here.
//!
//! The products share it because the rule is the image platform's, measured on all six builds: a DCT-4 MCU image holds
//! its Lead3's program from flash `0x104`, the byte after the boot ROM's branch, to the byte before the MCU's entry
//! (`survey:dsp`: `0x01000104..0x01090000` on the two RH-20 builds, `..0x01080000` on the four RM-37 ones; the census's
//! rule `entry`).
//!
//! The verified builds' programs lay out two 250-element rings ([`MAILBOX_RINGS_250_250`]). A later generation (five of
//! 34 DCT-4 images read, whose programs copy a section to the DSP's top bank) lays out a d2m ring of 500, which moves
//! the cursors and every cell after the rings 500 bytes on ([`MAILBOX_RINGS_250_500`]).

use ngfxe_desc::{CodeId, DspPlace, DspProgram, Ev, Fact, MailboxLayout, SlotPath};

/// The DSP slot of a UPP8M board: node `upp`, its die's Lead3.
pub const SLOT: SlotPath = SlotPath("upp.dsp");

/// The MDI as the verified builds' programs lay it out: m2d and d2m 250 elements each, the cursors from `+0x3E8`, the
/// frame counter at `+0x650`, the window `0x7F0` bytes.
pub const MAILBOX_RINGS_250_250: Fact<MailboxLayout> = Fact::c(
    MailboxLayout {
        m2d_slots: 250,
        d2m_slots: 250,
        cursors: 0x3E8,
        frame_counter: 0x650,
        window: 0x7F0,
    },
    "survey:dsp: the DSP's code sets up its two 250-word rings at data words 0x6000 and 0x60FA and writes the \
     m2d tail and the d2m head at words 0x61F5 and 0x61F6 (MCU +0x3EA, +0x3EC) [C]; survey:dossiers: the MCU's MDI \
     descriptor names the cursors at 0x050003E8-0x050003EE and the frame counter at 0x05000650/0x05000652, its ring \
     sizes 250 and 250, in 29 of 34 DCT-4 images [C:fw]; the Lead3 running in the machine posts through that ring and \
     moves that head on the verified builds (survey:dsp) [C:run]; the window 0x7F0, the descriptor's +0x48 \
     (survey:boards) [D]",
);

/// The MDI as the later DSP generation's programs lay it out: the d2m ring 500 elements, the cursors from `+0x5DC`,
/// the frame counter at `+0x844`, the window `0x9E4` bytes (`0x7F0` plus the longer ring's 500).
pub const MAILBOX_RINGS_250_500: Fact<MailboxLayout> = Fact::c(
    MailboxLayout {
        m2d_slots: 250,
        d2m_slots: 500,
        cursors: 0x5DC,
        frame_counter: 0x844,
        window: 0x9E4,
    },
    "survey:dossiers: the DSP's code sets up its d2m ring of 500 at word 0x60FA and keeps its cursors at words \
     0x62EE-0x62F1 (MCU +0x5DC-+0x5E2) and its frame counter at 0x6422/0x6423 (+0x844/+0x846); the MCU's descriptor \
     names the same cells and ring sizes 250 and 500 in five of 34 DCT-4 images [C:fw]; the machine with this layout \
     completes the power-on dialogue on them [C:run]; the window: the cells reach +0x898 [C:fw], 0x9E4 the first \
     layout's 0x7F0 with every cell after the rings 500 bytes on [D], the silicon's size [U] (the window is the layout's)",
);

/// The DSP program in [`SLOT`] with identity `code` (64 hex digits) and length `bytes`, from the build's catalog row
/// for its slot `dsp`, with the verified builds' MDI ([`MAILBOX_RINGS_250_250`]).
pub const fn program(code: &'static str, bytes: u32) -> DspProgram {
    program_with(code, bytes, MAILBOX_RINGS_250_250)
}

/// [`program`] with the MDI laid out as `mailbox` says.
pub const fn program_with(code: &'static str, bytes: u32, mailbox: Fact<MailboxLayout>) -> DspProgram {
    DspProgram {
        slot: SLOT,
        place: Fact::c(
            DspPlace {
                flash: 0x104,
                bytes: Some(bytes),
            },
            "survey:dsp (the DSP region from 0x01000104 to the byte before the MCU's entry, on the six builds); \
             its length the library census's (census:dct4, rule `entry`)",
        ),
        code: Fact::c(
            CodeId::of_hex(code),
            "census:dct4: the library census's row of the build's decrypted MCU image, the SHA-256 of the \
             region's bytes; its first 16 digits are survey:dsp's",
        ),
        mailbox,
        ev: Ev::c(
            "survey:dsp: the image's one DSP region, whose reset handler the die's one Lead3 runs (the \
             boot walker reads it on all six builds)",
        ),
    }
}
