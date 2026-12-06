// SPDX-License-Identifier: MPL-2.0

//! The DSPs' mail to the MCU: each DSP's two rings and four cursors in its API RAM, and the two MCU interrupts per DSP
//! that the mail raises ("there is mail", "the DSP took mail"), by the UPP's LLE-mode rule (`ngfxe_ip_upp::mdi::irq`)
//! with TIKU's ids.
//!
//! The ids \[C:fw: 05.50's mailbox descriptors at image `0x734514` (the C-DSP's, device `0x7C`, media `0x12`) and
//! `0x73458C` (the A-DSP's, device `0x78`, media `0x20`); the id table at `0x732418` (an id less `0x400` is a (bit,
//! bank) pair) and the bank table at `0x76D018`\]:
//!
//! | DSP | MCU handler ids | other ids in its descriptor |
//! |---|---|---|
//! | C-DSP | `0x40B` (`CTSIIIDR3` bit 10), `0x40C` (bit 9) | `0x45C` (`CTSIIIDR9` bit 9), `0x45D` (bit 8) |
//! | A-DSP | `0x41B` (`CTSIIIDR4` bit 10), `0x419` (bit 12) | `0x463` (`CTSIIIDR9` bit 2), `0x461` (bit 4) |
//!
//! Each MCU handler disables its id and signals the DSP's task (events 4 and 5 for the C-DSP, 6 and 7 for the A-DSP)
//! \[C:fw: `0x4B762F`, `0x4B7645`, `0x4B767B`, `0x4B7691`\]. That the first of a pair is "there is mail" is \[D\]:
//! TIKU's ids count as the UPP's from an offset of six (`crate::wiring`), so the C-DSP's `0x40B` is the UPP's `0x405`.
//!
//! The cursors \[C:fw, D\] ([`POST`], [`TOOK`], [`HEAD`], [`TAIL`]) start at data word `0x167F8` (the C-DSP's) or
//! `0x163E8` (the A-DSP's). Each DSP's mailbox start (the A-DSP's at `0x80D7C8`) sets its tail to the MCU's head and
//! its head to the MCU's tail; its first post writes four words and moves the third cursor by four
//! (`0x161F4`–`0x161F7`, then `0x163EA` ← 4) \[C:run: 05.50\].
//!
//! The MCU's post \[S: the UPP's, `ngfxe_ip_upp::mdi::sm`\]: an MCU write of its head that leaves mail waiting raises
//! the DSP's "there is mail", the source its descriptor names last (the C-DSP's `CTSIIIDR9` bit 8, the A-DSP's bit 4),
//! whose handler signals the mail task (`0x022A5B`, `0x0235BB`) \[C:fw\].
//!
//! The DSP's mail \[S: the UPP's rule, `ngfxe_ip_upp::mdi::irq`; how the silicon raises it is \[U\], as neither DSP
//! writes a register after posting\]: after a run in which the DSP posted (moved its head inside its ring), "there is
//! mail" is raised if mail still waits; after one in which it took mail (moved its tail inside the MCU's ring), "the
//! DSP took mail". One edge per run; the source stays pending in the CTSI until the MCU acknowledges it. A cursor moved
//! outside its ring is no post: the DSPs' RAM tests write the whole API RAM, and an MCU told of mail then reads out of
//! bounds and resets the phone \[C:run\].

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_state::{Visit, Visitor};

/// The mail's known-limitations row.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the UPP's rule
    Fidelity {
        device: "mail",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// One DSP's mailbox facts.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct MailFacts {
    /// The first cursor word, as a data word offset in the DSP's API RAM.
    pub cursors: u32,
    /// "There is mail": the MCU's source, (bank from 0, bit).
    pub d2m: (u32, u32),
    /// "The DSP took mail": the MCU's source.
    pub m2d: (u32, u32),
    /// Ring sizes in words, MCU-to-DSP then DSP-to-MCU (from the descriptor).
    pub rings: (u16, u16),
    /// "There is mail" on the DSP's side: its source, (bank from 0, bit).
    pub dsp_in: (u32, u32),
}

/// Mailbox facts, C-DSP first.
pub const MAIL: [MailFacts; 2] = [
    MailFacts {
        cursors: 0x7F8,
        d2m: (2, 10),
        m2d: (2, 9),
        rings: (0x2F8, 0x500),
        dsp_in: (8, 8),
    },
    MailFacts {
        cursors: 0x3E8,
        d2m: (3, 10),
        m2d: (3, 12),
        rings: (0x1F4, 0x1F4),
        dsp_in: (8, 4),
    },
];

/// The MCU's head of its ring to the DSP: the first cursor.
pub const POST: u32 = 0;
/// The DSP's head of its ring to the MCU: the third cursor.
pub const HEAD: u32 = 2;
/// The MCU's tail of it: the fourth.
pub const TAIL: u32 = 3;
/// The DSP's tail of the MCU's ring: the second.
pub const TOOK: u32 = 1;

/// The snapshot section of a DSP's mail lines, under its agent (`tiku.cdsp.mail`).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mail", STATE_VERSION);
/// Its version.
pub const STATE_VERSION: u32 = 1;

/// How often one DSP's runs raised each mail line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MailLines {
    /// "There is mail" raised.
    pub n_d2m: u64,
    /// "The DSP took mail" raised.
    pub n_m2d: u64,
    /// The DSP's "there is mail" raised by MCU posts.
    pub n_in: u64,
}

impl Visit for MailLines {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("n_d2m");
        v.u64(&mut self.n_d2m);
        v.field("n_m2d");
        v.u64(&mut self.n_m2d);
        v.field("n_in");
        v.u64(&mut self.n_in);
    }
}

/// Cursor `c` of the mailbox whose cursors start at word `at` of API RAM store `api` (big-endian words).
#[must_use]
pub fn cursor(api: &[u8], at: u32, c: u32) -> u16 {
    let b = (2 * (at + c)) as usize;
    api.get(b..b + 2).map_or(0, |s| u16::from_be_bytes([s[0], s[1]]))
}

/// Whether an MCU write of `width` bytes at API RAM byte `off` covers DSP word `w` (MCU halfword `2w`,
/// `crate::devs::ApiWindow`).
#[must_use]
pub const fn covers(off: u32, width: u32, w: u32) -> bool {
    off < 2 * w + 2 && off + width > 2 * w
}
