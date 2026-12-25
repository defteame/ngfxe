// SPDX-License-Identifier: MPL-2.0

//! The 8-bit 8080-style parallel transport: eight data lines, write and read strobes and a D/C line, beside the 9-bit
//! serial link the UIF engine drives. It reaches a controller through the same `(dc_data, byte)` seam ([`LinkTarget`]):
//! [`Lcd`], or the WD2 boards' [`Dcs16`].
//!
//! It takes what the PDA generation's display port hands its panel (`ngfxe_ip_wd2::dif::DifPorts`): a 32-bit `FIFO`
//! word with the transfer's set-up word (`INIT1`) beside it, and a `FIFO` read. The set-up word is the port's register,
//! decoded here because the port passes it on raw. Its layout as the 6230's driver writes it (05.50
//! `0x0AE5A4`–`0x0AE74C`, 04.44 `hw_lcd_gen_dif.c`) \[C:fw\]:
//!
//! | Bits | What |
//! |---|---|
//! | 0–17 | the chunk's byte count less one ([`COUNT`]) |
//! | 18 | the D/C line: clear a command, set data ([`DC_DATA`]) |
//! | 23 | a read ([`READ`]) |
//! | 26 | of a write: twelve-bit pixels, packed ([`PIXELS_12`]) |
//! | 31 | a chunk after the first of a transfer ([`MORE`]) |
//! | 19–21, 24–25, 27 | constant in every write set-up \[U: strobes or timing\] |
//!
//! \[D\]: the driver's command, data, word and read routines differ in exactly these bits. A word carries up to four of
//! the chunk's bytes, bits 0–7 first \[D: the byte routine packs `buf[i]` into bits 0–7\]; a chunk's last word carries
//! what is left. A read returns the panel's next byte in bits 0–7; the driver reads twice and keeps the second, the
//! controller's dummy byte coming first ([`crate::PanelDesc::dummy_read`]).
//!
//! WD2's display drivers send pixels of 12 bits under set-up words of their own, `0x8C240000`, `0x8E240000` and
//! `0x84340000` with the count below, where 16 bits take `0x082C0000`, `0x092C0000` and `0x032C0000` \[C:fw: `lcd.ldd` on
//! 5.53.0, `0x503F2D34` and `0x503F2D5C`, and on 4.0421.4, `0x5040BC4C` and `0x5040BC74`\]. A word then holds two pixels,
//! red highest, the first in bits 0–11 and the second in bits 16–27, as the screen buffer does, and the count is 264 bytes
//! for a row of 176 pixels \[C:fw: 5.53.0 `0x503F2B94`, `0x503F3A00`, `0x503F36C4`\]: the port packs a word into three
//! bytes. Bit 26 stands for it here \[D: it is set in these alone of the write set-ups; bit 31 is set and bit 19 clear in
//! them too\], and the bytes' order is the controllers' for 12 bits on eight lines: red and green, blue and the next red,
//! its green and blue \[R: ST7735S V1.1 §9.8.2; C:fw: 5.53.0's write of one pixel, `0x503F35F8`–`0x503F3640`, gives two
//! bytes and puts the next pixel's red into bits 24–27\].
//!
//! The model holds the chunk's set-up word and the bytes it has left. A word with nothing left, or under another set-up
//! word than its chunk's, starts a chunk from its own set-up word; a chunk cut short is counted. The state is the
//! `lcd.bus` section ([`SECTION`]).

use ngfxe_emu_core::{Effects, Fidelity, Rung};
use ngfxe_emu_state::{Visit, Visitor};

use crate::dcs16::Dcs16;
use crate::lcd::Lcd;

/// The set-up word's byte count, less one.
pub const COUNT: u32 = 0x0003_FFFF;
/// The set-up word's D/C line: set for data.
pub const DC_DATA: u32 = 1 << 18;
/// The set-up word's read.
pub const READ: u32 = 1 << 23;
/// The set-up word's twelve-bit pixels, in a write: two to a word, three bytes on the lines.
pub const PIXELS_12: u32 = 1 << 26;
/// The set-up word's later-chunk bit.
pub const MORE: u32 = 1 << 31;

/// The `lcd.bus` section's version.
pub const STATE_VERSION: u32 = 1;
/// The transport's section leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lcd.bus", STATE_VERSION);

/// What a link's bytes reach: a controller's command decoder and its read-back queue.
pub trait LinkTarget {
    /// One byte: `dc_data` false a command, true an operand or a pixel.
    fn write(&mut self, dc_data: bool, byte: u8);
    /// The next read-back byte: `(true, byte)` when one is queued; otherwise the machine's fault value, counted as
    /// starved.
    fn read(&mut self, fx: &Effects) -> (bool, u8);
}

impl LinkTarget for Lcd {
    fn write(&mut self, dc_data: bool, byte: u8) {
        Lcd::write(self, dc_data, byte);
    }
    fn read(&mut self, fx: &Effects) -> (bool, u8) {
        Lcd::read(self, fx)
    }
}

impl LinkTarget for Dcs16 {
    fn write(&mut self, dc_data: bool, byte: u8) {
        Dcs16::write(self, dc_data, byte);
    }
    fn read(&mut self, fx: &Effects) -> (bool, u8) {
        Dcs16::read(self, fx)
    }
}

/// The 8080 transport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Parallel8080 {
    /// The current chunk's set-up word.
    pub setup: u32,
    /// The chunk's bytes still to come.
    pub left: u32,
    /// Words written.
    pub n_words: u64,
    /// Bytes handed to the panel.
    pub n_bytes: u64,
    /// Words read.
    pub n_reads: u64,
    /// Chunks cut short by a word with another set-up word.
    pub n_cut: u64,
}

impl Parallel8080 {
    /// The transport's fidelity: every byte reaches the panel in order, at once. The panel's pace is the port's
    /// known-limitations row (`ngfxe-ip-wd2::pda.dif`).
    pub const FIDELITY: Fidelity = Fidelity {
        device: "lcd.bus",
        rung: Rung::L1,
        target: Rung::L1,
    };

    /// The transport with no chunk open.
    #[must_use]
    pub const fn new() -> Parallel8080 {
        Parallel8080 {
            setup: 0,
            left: 0,
            n_words: 0,
            n_bytes: 0,
            n_reads: 0,
            n_cut: 0,
        }
    }

    /// A word written into the port's FIFO under the set-up word `setup`: its bytes, bits 0–7 first, or the three its two
    /// twelve-bit pixels pack into ([`PIXELS_12`]), as many as the chunk has left, to `lcd` with the set-up word's D/C
    /// line.
    pub fn write_word<L: LinkTarget + ?Sized>(&mut self, lcd: &mut L, setup: u32, word: u32) {
        self.n_words = self.n_words.wrapping_add(1);
        if self.left != 0 && setup != self.setup {
            self.n_cut = self.n_cut.wrapping_add(1);
            self.left = 0;
        }
        if self.left == 0 {
            self.setup = setup;
            self.left = (setup & COUNT) + 1;
        }
        let dc_data = setup & DC_DATA != 0;
        let (bytes, of) = if setup & (PIXELS_12 | READ) == PIXELS_12 {
            (packed(word), 3)
        } else {
            (word, 4)
        };
        let n = self.left.min(of);
        for k in 0..n {
            lcd.write(dc_data, (bytes >> (8 * k)) as u8);
        }
        self.n_bytes = self.n_bytes.wrapping_add(n.into());
        self.left -= n;
    }

    /// A word read from the port's FIFO: the panel's next byte in bits 0–7 (a starved read is the machine's fault
    /// value, [`LinkTarget::read`]). A read ends any chunk being written.
    pub fn read_word<L: LinkTarget + ?Sized>(&mut self, lcd: &mut L, fx: &Effects) -> u32 {
        self.n_reads = self.n_reads.wrapping_add(1);
        self.left = 0;
        u32::from(lcd.read(fx).1)
    }
}

/// The three bytes of `word`'s two twelve-bit pixels, the first on the lines in bits 0–7.
const fn packed(word: u32) -> u32 {
    let (a, b) = (word & 0xFFF, (word >> 16) & 0xFFF);
    (a >> 4) | ((a & 0xF) << 12) | ((b >> 8) << 8) | ((b & 0xFF) << 16)
}

impl Visit for Parallel8080 {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("b->setup");
        v.u32(&mut self.setup);
        v.field("b->left");
        v.u32(&mut self.left);
        v.field("b->n_words");
        v.u64(&mut self.n_words);
        v.field("b->n_bytes");
        v.u64(&mut self.n_bytes);
        v.field("b->n_reads");
        v.u64(&mut self.n_reads);
        v.field("b->n_cut");
        v.u64(&mut self.n_cut);
    }
}
