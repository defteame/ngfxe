// SPDX-License-Identifier: MPL-2.0

//! The DSPs' mail to the MCU: each DSP's two rings and four cursors in its API RAM, and the two MCU interrupts per DSP
//! that the mail raises ("there is mail", "the DSP took mail"), by the UPP's LLE-mode rule (`ngfxe_ip_upp::mdi::irq`)
//! with TIKU's ids. The DSPs' mail to each other ([`DSPS`]) takes the same shape in their shared RAM.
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
    // the UPP's rule, for the MCU's mailboxes and the DSPs' one
    Fidelity {
        device: "mail",
        rung: Rung::L1,
        target: Rung::L2,
    },
    // the C-DSP's awake flag as a doorbell, and a doorbell's acknowledge as its answer (`DSPS`)
    Fidelity {
        device: "sleep-answer",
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

/// The mailbox between the DSPs, in the shared RAM \[C:fw: 05.50's C-DSP posts at `0x022913` (into the ring at data
/// word `0x200080`, moving `0x200468`) and takes at `0x022945` (from the ring at `0x200274`, moving `0x20046B`); it
/// measures the rings against `0x200469` and `0x20046A` (`0x02286D`, `0x0228A3`), 500 words each, and clears them at
/// `0x022977` and `0x02299C`\]. The C-DSP is its client, as the MCU is an API RAM mailbox's, and the A-DSP its server:
/// the cursors in the same order ([`POST`], [`TOOK`], [`HEAD`], [`TAIL`]).
///
/// Its lines \[C:fw: the A-DSP's bank 9 handler, `0x02357B`, signals events `0x100` and `0x101` for `CTSIIIDR9` bits 0
/// and 1, beside its MCU mail's bits 4 and 2 (events `0xFE`, `0xFF`); the C-DSP's, `0x022A2B`, events `0x10A` and
/// `0x10B` for bits 7 and 6, beside its MCU mail's 8 and 9 (`0x105`, `0x106`)\]. Which of a pair is "there is mail" is
/// \[D\], by the MCU pairs' order (its event first).
///
/// They are a doorbell each way and its answer \[S: derived from the firmware, not measured on a 6230; known-limitations
/// row `ngfxe-node-tiku::sleep-answer`\]. A DSP rings its peer's "there is mail" by a post (while mail
/// waits), and the C-DSP also by a change of its awake flag, the word after the cursors ([`AWAKE`]); neither DSP writes
/// a register after either \[C:fw\]. The peer's acknowledge of that line answers the ringer: its "the peer took it".
/// The flag's doorbell is read from the C-DSP's deep sleep: it clears the flag, acknowledges its answer's line, and
/// waits for the line to come up again with its interrupts off (`0x025890`–`0x0258AE`) \[C:fw\]. While the A-DSP
/// plays a sound its idle loop does not read the flag (`0x80ED7D`), and told of mail with none waiting it writes only
/// the line's mask and its acknowledge (`0x80E385`) \[C:fw, C:run\]: that acknowledge is all that can end the wait,
/// which would else last as long as the sound (the start-up tune's 4.4 s), and the sleep clock's calibration, the
/// timing after the next deep sleep and the cell would be lost with it \[C:run\].
pub const DSPS: DspsFacts = DspsFacts {
    cursors: 0x468,
    rings: (0x1F4, 0x1F4),
    a_in: (8, 0),
    a_took: (8, 1),
    c_in: (8, 7),
    c_took: (8, 6),
};

/// The DSPs' mailbox's facts ([`DSPS`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct DspsFacts {
    /// The first cursor word, as a data word offset in the shared RAM.
    pub cursors: u32,
    /// Ring sizes in words, the C-DSP's to the A-DSP then the A-DSP's to the C-DSP.
    pub rings: (u16, u16),
    /// The A-DSP's "there is mail", (bank from 0, bit).
    pub a_in: (u32, u32),
    /// The A-DSP's "the C-DSP took mail".
    pub a_took: (u32, u32),
    /// The C-DSP's "there is mail".
    pub c_in: (u32, u32),
    /// The C-DSP's "the A-DSP took mail".
    pub c_took: (u32, u32),
}

/// The C-DSP's awake flag, counted with the cursors: 1 while it runs, 0 in its deep sleep \[C:fw: `0x0229C9`\].
pub const AWAKE: u32 = 4;

/// One DSP's side of the DSPs' mailbox: the cursor its posts move, its own doorbell's line and the peer's lines.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct DspsSide {
    /// The cursor its posts move.
    pub post: u32,
    /// Its ring's size, in words.
    pub ring_out: u16,
    /// The peer's tail of that ring.
    pub peer_take: u32,
    /// The awake flag ([`AWAKE`]) is its own.
    pub flag: bool,
    /// Its own "there is mail", whose acknowledge answers the peer.
    pub own_in: (u32, u32),
    /// The peer's "there is mail".
    pub peer_in: (u32, u32),
    /// The peer's "took mail".
    pub peer_took: (u32, u32),
}

impl DspsSide {
    /// Whether the DSP's run rings the peer: it moved its head from `posted.0` to `posted.1`, inside its ring, and mail
    /// waits past the peer's tail `taken`; or it changed its awake flag (`awake`, before and after; the C-DSP's alone).
    #[must_use]
    pub const fn rings(&self, posted: (u16, u16), taken: u16, awake: (u16, u16)) -> bool {
        (posted.0 != posted.1 && posted.1 < self.ring_out && posted.1 != taken) || (self.flag && awake.0 != awake.1)
    }
}

impl DspsFacts {
    /// DSP `k`'s side (the C-DSP's for 0, the client's; the A-DSP's for 1, the server's).
    #[must_use]
    pub const fn side(&self, k: usize) -> DspsSide {
        if k == 0 {
            DspsSide {
                post: POST,
                ring_out: self.rings.0,
                peer_take: TOOK,
                flag: true,
                own_in: self.c_in,
                peer_in: self.a_in,
                peer_took: self.a_took,
            }
        } else {
            DspsSide {
                post: HEAD,
                ring_out: self.rings.1,
                peer_take: TAIL,
                flag: false,
                own_in: self.a_in,
                peer_in: self.c_in,
                peer_took: self.c_took,
            }
        }
    }
}

/// The snapshot section of a DSP's lines on the DSPs' mailbox, under its agent (`tiku.cdsp.mail.dsps`).
pub const DSPS_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mail.dsps", DSPS_VERSION);
/// Its version.
pub const DSPS_VERSION: u32 = 1;

/// How often one DSP raised the peer's lines on the DSPs' mailbox.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DspsLines {
    /// The peer's "there is mail" raised.
    pub n_in: u64,
    /// The peer's "took mail" raised.
    pub n_took: u64,
}

impl Visit for DspsLines {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("n_in");
        v.u64(&mut self.n_in);
        v.field("n_took");
        v.u64(&mut self.n_took);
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

#[cfg(test)]
mod tests {
    use super::DSPS;

    #[test]
    fn a_post_and_the_c_dsps_awake_flag_ring_the_peer() {
        let (c, a) = (DSPS.side(0), DSPS.side(1));
        for s in [c, a] {
            assert!(!s.rings((3, 3), 0, (1, 1)), "nothing moved");
            assert!(s.rings((3, 5), 3, (1, 1)), "a post");
            assert!(!s.rings((3, 5), 5, (1, 1)), "a post the peer has taken");
            assert!(!s.rings((3, 0x1F4), 3, (1, 1)), "a head outside the ring");
        }
        assert!(
            c.rings((3, 3), 3, (1, 0)) && c.rings((3, 3), 3, (0, 1)),
            "the C-DSP's flag"
        );
        assert!(!a.rings((3, 3), 3, (1, 0)), "the flag is not the A-DSP's");
    }
}
