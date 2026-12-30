// SPDX-License-Identifier: MPL-2.0

//! The DiskOnChip G3, driven as the 9500's driver drives it.

use ngfxe_bytes::ReadAt as _;
use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_core::{Time, Timed};
use ngfxe_part_mem::docg3::array::{self, CELL, PAGES};
use ngfxe_part_mem::docg3::ecc::{bch, hamming};
use ngfxe_part_mem::docg3::{
    BOOT, DATA, DocG3, DocG3Config, ECC_BCH, ECC_ERROR, ECC_HAMMING, ECC_READ, ECC_WRITTEN, ERASE_US, ONE_BYTE,
    PROGRAM_US, READ_US, READY, REG_BASE, SEQUENCE_ERROR, SHORT_US, reg,
};

/// A master of 10 ticks a microsecond.
const US: u64 = 10;

struct Doc {
    b: Bench,
    d: DocG3,
}

impl Doc {
    fn new(floors: u8) -> Doc {
        let mut t = Doc {
            b: Bench::new("doc"),
            d: DocG3::new(DocG3Config {
                name: "doc",
                floors,
                ticks_per_us: US,
            }),
        };
        t.mode(1);
        t
    }

    fn wr8(&mut self, r: u32, v: u8) {
        self.b.wr(&mut self.d, REG_BASE + r, 1, v.into());
    }

    fn wr16(&mut self, r: u32, v: u16) {
        self.b.wr16(&mut self.d, REG_BASE + r, v.into());
    }

    fn rd8(&mut self, r: u32) -> u8 {
        self.wr16(reg::READ_ADDRESS, (REG_BASE + r) as u16);
        self.b.rd(&mut self.d, REG_BASE + r, 1) as u8
    }

    fn rd16(&mut self, r: u32) -> u16 {
        self.b.rd16(&mut self.d, REG_BASE + r) as u16
    }

    fn mode(&mut self, m: u8) {
        self.wr8(reg::MODE, m | 4);
        self.wr8(reg::MODE_CONFIRM, !(m | 4));
        self.wr8(reg::NOP, 0);
    }

    /// Waits until the flash is ready; how long it took, µs.
    fn wait(&mut self) -> u64 {
        let due = self.d.next_due();
        let from = self.b.t;
        if due != Time::NEVER {
            assert_eq!(self.rd8(reg::CONTROL) & READY, 0);
            self.b.advance(&mut self.d, due.0);
            self.b.t = due.0;
        }
        assert_eq!(self.rd8(reg::CONTROL) & (READY | SEQUENCE_ERROR), READY);
        (self.b.t - from) / US
    }

    fn seq(&mut self, s: u8, commands: &[u8]) {
        self.wr8(reg::SEQUENCE, s);
        for c in commands {
            self.wr8(reg::COMMAND, *c);
        }
    }

    fn begin(&mut self, floor: u8) {
        self.wr8(reg::FLOOR, floor);
        let c = self.rd8(reg::CONTROL);
        self.wr8(reg::CONTROL, c & 0xDF | 0x10);
        self.seq(0, &[0xFF]);
        assert_eq!(self.wait(), SHORT_US);
    }

    fn address(&mut self, page: u32) {
        for k in 0..3 {
            self.wr8(reg::ADDRESS, (page >> (8 * k)) as u8);
        }
    }

    /// Opens the read of `blocks` at `page` from `column`, whose half the sequence before it chose.
    fn open(&mut self, blocks: [u32; 2], page: u32, column: u8) {
        self.wr8(reg::SEQUENCE, 0x12);
        for b in blocks {
            self.wr8(reg::COMMAND, 0x60);
            self.address(b << 6 | page);
        }
        self.wr8(reg::COMMAND, 0x30);
        assert_eq!(self.wait(), READ_US);
        self.wr8(reg::COMMAND, 0x05);
        self.wr8(reg::ADDRESS, column);
        self.wr8(reg::COMMAND, 0xE0);
    }

    fn codes(&mut self, bits: u16, n: usize) {
        self.wr16(reg::ECC0, bits | n as u16);
    }

    fn take(&mut self, n: usize) -> Vec<u8> {
        self.wr16(reg::READ_ADDRESS, 0x0800);
        let mut out = Vec::new();
        for _ in 0..n / 2 {
            out.extend((self.b.rd16(&mut self.d, DATA) as u16).to_le_bytes());
        }
        if !n.is_multiple_of(2) {
            self.wr16(reg::READ_ADDRESS, 0x4800);
            out.push(self.b.rd(&mut self.d, DATA, 1) as u8);
        }
        out
    }

    fn give(&mut self, bytes: &[u8]) {
        self.wr16(reg::READ_ADDRESS, 0x0800);
        let mut words = bytes.chunks_exact(2);
        for w in &mut words {
            self.b.wr16(&mut self.d, DATA, u16::from_le_bytes([w[0], w[1]]).into());
        }
        for b in words.remainder() {
            self.wr16(reg::READ_ADDRESS, 0x4800);
            self.b.wr(&mut self.d, DATA, 1, u32::from(*b));
        }
    }

    /// A page's data and information with the codes the chip computes, as the driver writes them.
    fn give_page(&mut self, data: &[u8], info: &[u8; 7]) {
        self.codes(ECC_HAMMING | ECC_BCH, 0x20F);
        self.give(data);
        self.give(info);
        let h = self.rd8(reg::HAMMING);
        self.give(&[h]);
        let p: Vec<u8> = (0..7).map(|k| self.rd8(reg::BCH + k)).collect();
        self.give(&p);
        self.give(&[0xFF]);
    }

    /// Programs a page on each of `blocks`.
    fn program(&mut self, floor: u8, blocks: [u32; 2], page: u32, data: [&[u8]; 2], info: &[u8; 7]) {
        self.begin(floor);
        self.seq(0x0E, &[0x00]);
        self.wr8(reg::SEQUENCE, 0x1D);
        self.wr8(reg::COMMAND, 0x80);
        self.wr8(reg::ADDRESS, 0);
        self.address(blocks[0] << 6 | page);
        self.wr8(reg::COMMAND, 0x11);
        assert_eq!(self.wait(), SHORT_US);
        self.wr8(reg::COMMAND, 0x80);
        self.wr8(reg::ADDRESS, 0);
        self.address(blocks[1] << 6 | page);
        for d in data {
            self.give_page(d, info);
        }
        self.wr8(reg::DATA_END, 0);
        self.wr16(reg::INT_CTRL, 0xC101);
        self.wr8(reg::COMMAND, 0x10);
        assert!(!self.d.take_pulse(), "not before it ends");
        assert_eq!(self.wait(), PROGRAM_US);
        assert!(self.d.take_pulse());
        assert_eq!(self.outcome(), 0);
    }

    fn erase(&mut self, floor: u8, blocks: &[u32]) {
        self.begin(floor);
        self.wr8(reg::SEQUENCE, 0x27);
        for b in blocks {
            self.wr8(reg::COMMAND, 0x60);
            self.address(b << 6);
        }
        self.wr16(reg::INT_CTRL, 0xC101);
        self.wr8(reg::COMMAND, 0xD0);
        assert_eq!(self.wait(), ERASE_US);
        assert!(self.d.take_pulse());
        assert_eq!(self.outcome(), 0);
    }

    fn outcome(&mut self) -> u8 {
        self.seq(0x31, &[0x71]);
        self.codes(ECC_READ, 1);
        let v = self.take(1)[0];
        self.wr8(reg::DATA_END, 0);
        v
    }

    fn whole(&mut self, floor: u8, blocks: [u32; 2], page: u32) -> [Vec<u8>; 2] {
        self.begin(floor);
        self.seq(0x0E, &[0x00]);
        self.open(blocks, page, 0);
        [0, 1].map(|_| {
            self.codes(ECC_READ | ECC_HAMMING | ECC_BCH, 0x20F);
            self.take(CELL)
        })
    }
}

fn data(seed: u8) -> Vec<u8> {
    (0..512u32).map(|i| (i.wrapping_mul(37) >> 3) as u8 ^ seed).collect()
}

#[test]
fn the_probe_finds_the_chip_and_its_floors() {
    let mut t = Doc::new(2);
    assert_eq!((t.rd16(reg::CHIP_ID), t.rd16(reg::CHIP_ID_INVERSE)), (0x0200, 0xFDFF));
    assert_ne!(t.rd8(reg::CONFIG) & 0x80, 0, "a 16-bit bus");
    t.wr8(reg::TEST, 0x11);
    assert_eq!(t.rd8(reg::TEST), 0x11);
    assert_eq!(t.rd8(reg::UNNAMED_70) & 0x4A, 0);
    for (floor, id) in [(1, 0x0200), (2, 0), (3, 0), (0, 0x0200)] {
        t.wr8(reg::FLOOR, floor);
        assert_eq!(t.rd16(reg::CHIP_ID), id, "floor {floor}");
    }
}

#[test]
fn a_mode_needs_its_complement_at_once() {
    let mut t = Doc::new(1);
    t.wr8(reg::MODE, 4);
    t.wr8(reg::MODE_CONFIRM, !5);
    assert_eq!(t.rd16(reg::CHIP_ID), 0x0200, "another value's complement");
    t.wr8(reg::MODE, 4);
    t.wr8(reg::NOP, 0);
    t.wr8(reg::MODE_CONFIRM, !4);
    assert_eq!(t.rd16(reg::CHIP_ID), 0x0200, "a cycle between the two");
    t.wr8(reg::TEST, 0x22);
    t.mode(0);
    assert_eq!((t.rd16(reg::CHIP_ID), t.rd8(reg::MODE) & 3), (0, 0));
    t.wr8(reg::TEST, 0x33);
    t.mode(1);
    assert_eq!(t.rd8(reg::TEST), 0, "a reset clears the registers");
    // the power-down, and the four reads that end it
    assert_ne!(t.rd8(reg::POWER) & 0x80, 0);
    t.mode(2);
    assert_ne!(t.rd16(reg::CHIP_ID), 0x0200);
    for _ in 0..4 {
        t.b.rd(&mut t.d, 0x1FFF, 1);
    }
    assert_eq!(t.rd16(reg::CHIP_ID), 0x0200);
}

/// The driver lays a chip to sleep that sleeps already: it takes what the bus still holds, the address it has just
/// written, for the register's word that the chip can power down.
#[test]
fn a_chip_asleep_leaves_the_bus_as_it_was() {
    let mut t = Doc::new(2);
    t.wr8(reg::TEST, 0x11);
    t.mode(2);
    for _ in 0..2 {
        assert_eq!(t.rd8(reg::POWER), 0x7C);
        assert_eq!(t.b.rd(&mut t.d, REG_BASE + reg::POWER + 1, 1), 0x10);
        assert_eq!((t.rd16(reg::CHIP_ID), t.rd16(reg::MODE)), (0x107C, 0x107C));
    }
    assert_eq!(t.b.rd(&mut t.d, DATA, 4), 0x107C_107C);
    // a write passes over the bus and changes no register
    t.wr8(reg::TEST, 0x22);
    assert_eq!(t.rd16(reg::TEST), 0x1022);
    t.mode(2);
    t.mode(1);
    assert_eq!((t.rd8(reg::TEST), t.rd8(reg::MODE) & 3), (0x11, 1));
}

/// A section of version 1 lacks what last passed over the window: a chip asleep reads as 0, as it did then.
#[test]
fn a_section_of_version_1_loads() {
    let mut t = Doc::new(1);
    t.wr8(reg::TEST, 0x11);
    t.mode(2);
    t.wr16(reg::READ_ADDRESS, 0x107C);
    let mut then = ngfxe_emu_state::save("docg3", &mut t.d).expect("saved");
    let at = then
        .windows(2)
        .position(|w| w == [0x7C, 0x10])
        .expect("the address is saved");
    then.drain(at..at + 2);
    let mut old = Doc::new(1);
    let mut l = ngfxe_emu_state::Loader::new("docg3", &then).of_version(1);
    ngfxe_emu_state::Visit::visit(&mut old.d, &mut l);
    assert_eq!((l.remaining(), l.into_error()), (0, None));
    assert_eq!(old.rd16(reg::POWER), 0);
    old.mode(1);
    assert_eq!(old.rd8(reg::TEST), 0x11);
}

#[test]
fn a_page_programmed_reads_back_with_good_codes() {
    let mut t = Doc::new(2);
    let (a, b) = (data(1), data(0x5A));
    let info = [1, 2, 3, 4, 5, 6, 7];
    t.program(1, [10, 13], 5, [&a, &b], &info);
    let [x, y] = t.whole(1, [10, 13], 5);
    assert_eq!((&x[..512], &y[..512], &x[512..519]), (&a[..], &b[..], &info[..]));
    let covered: Vec<u8> = a.iter().copied().chain(info).chain([hamming(&info)]).collect();
    assert_eq!(
        (x[519], &x[520..527], x[527]),
        (hamming(&info), &bch(&covered)[..], 0xFF)
    );
    // the second page's outcome stands
    assert_eq!(t.rd8(reg::ECC1) & (ECC_ERROR | ECC_WRITTEN), ECC_WRITTEN);
    assert_eq!(t.rd8(reg::HAMMING), 0);
    assert_eq!((0..7).map(|k| t.rd8(reg::BCH + k)).collect::<Vec<_>>(), [0; 7]);
    // the other floor, and the pages beside it, are erased
    let [x, _] = t.whole(0, [10, 13], 5);
    assert!(x.iter().all(|v| *v == 0xFF));
    assert_eq!(t.d.array.held(), 2 + 2, "beside each floor's first block");
}

#[test]
fn the_spare_bytes_of_either_page_are_read_alone() {
    let mut t = Doc::new(1);
    let (a, b) = (data(1), data(2));
    let info = [9, 8, 7, 6, 5, 4, 3];
    t.program(0, [0, 1], 0, [&a, &b], &info);
    for (half, column) in [([0x0E, 0x00], 0x80), ([0x10, 0x50], 4)] {
        t.begin(0);
        t.seq(half[0], &half[1..]);
        t.open([0, 1], 0, column);
        t.codes(ECC_READ | ECC_HAMMING, 8);
        assert_eq!(t.take(8)[..7], info);
        t.wr8(reg::DATA_END, 0);
        assert_eq!(t.rd8(reg::HAMMING), 0);
        assert_eq!(t.rd8(reg::ECC1) & ECC_WRITTEN, ECC_WRITTEN);
    }
}

/// The flash loader's way with an odd count: each byte in a halfword of its own, the chip told so before each.
#[test]
fn a_halfword_passes_one_byte_where_the_chip_is_told_so() {
    let mut t = Doc::new(1);
    let bytes: Vec<u8> = (1..=23).collect();
    t.begin(0);
    t.seq(0x0E, &[0x00]);
    t.seq(0x1D, &[0x80]);
    t.wr8(reg::ADDRESS, 0);
    t.address(6 << 6);
    t.codes(ECC_BCH, bytes.len());
    t.give(&bytes[..16]);
    for b in &bytes[16..] {
        t.wr16(reg::READ_ADDRESS, DATA as u16 | ONE_BYTE);
        t.b.wr16(&mut t.d, DATA, u32::from(*b));
    }
    t.wr8(reg::DATA_END, 0);
    t.wr8(reg::COMMAND, 0x10);
    assert_eq!(t.wait(), PROGRAM_US);
    let mut cell = [0; CELL];
    t.d.array.read(6 * PAGES, &mut cell);
    assert_eq!((&cell[..23], &cell[23..32]), (&bytes[..], &[0xFF; 9][..]));

    t.begin(0);
    t.seq(0x0E, &[0x00]);
    t.open([6, 7], 0, 0);
    t.wr16(reg::READ_ADDRESS, DATA as u16 | ONE_BYTE);
    let read: Vec<u32> = (0..3).map(|_| t.b.rd16(&mut t.d, DATA)).collect();
    assert_eq!(read, [1, 2, 3]);
}

#[test]
fn a_flipped_bit_is_told_by_what_the_software_corrects_by() {
    let mut t = Doc::new(1);
    let good = data(3);
    t.program(0, [2, 3], 0, [&good, &good], &[0; 7]);
    // a bit that fell since: programmed over
    let mut fallen = [0xFF; CELL];
    let bit = good[40] & good[40].wrapping_neg();
    fallen[40] = !bit;
    assert!(t.d.array.program(2 * PAGES, &fallen));
    let mut covered: Vec<u8> = good.iter().copied().chain([0; 7]).chain([hamming(&[0; 7])]).collect();
    let stored = bch(&covered);
    covered[40] ^= bit;
    let now = bch(&covered);
    t.begin(0);
    t.seq(0x0E, &[0x00]);
    t.open([2, 3], 0, 0);
    t.codes(ECC_READ | ECC_HAMMING | ECC_BCH, 0x20F);
    t.take(CELL);
    assert_eq!(t.rd8(reg::ECC1) & (ECC_ERROR | ECC_WRITTEN), ECC_ERROR | ECC_WRITTEN);
    for k in 0..7 {
        assert_eq!(t.rd8(reg::BCH + k as u32), stored[k] ^ now[k]);
    }
}

#[test]
fn an_erased_page_is_not_written_and_its_code_does_not_fit() {
    let mut t = Doc::new(1);
    t.whole(0, [100, 101], 63);
    assert_eq!(t.rd8(reg::ECC1) & (ECC_ERROR | ECC_WRITTEN), ECC_ERROR);
    // what the phone's own routine answers "more than 4 bits" to
    let told: Vec<u8> = (0..7).map(|k| t.rd8(reg::BCH + k)).collect();
    assert_eq!(told, [0xCF, 0x72, 0xFC, 0x1B, 0xA9, 0xC7, 0xB9]);
    // its spare bytes alone run no such code
    t.begin(0);
    t.seq(0x0E, &[0x00]);
    t.open([100, 101], 63, 0x80);
    t.codes(ECC_READ | ECC_HAMMING, 8);
    t.take(8);
    assert_eq!(t.rd8(reg::ECC1) & (ECC_ERROR | ECC_WRITTEN), 0);
    assert_ne!(t.rd8(reg::HAMMING), 0);
}

/// As the phone's driver asks, in the fast mode: page 4 of a floor's first block, then the first 32 bytes of its page 0.
#[test]
fn a_new_chip_tells_its_good_blocks_on_each_floor() {
    let mut t = Doc::new(2);
    for floor in 0..2 {
        for (page, bytes, codes) in [(4, 512, ECC_READ | ECC_HAMMING | ECC_BCH), (0, 32, ECC_READ | ECC_BCH)] {
            t.begin(floor);
            t.seq(0x0E, &[0x00]);
            t.seq(0x05, &[0xA2]);
            t.open([0, 1], page, 0);
            // the data, then 7 bytes of information and their code beside a whole page, then the BCH code and one byte
            let spare = if bytes == 512 { 8 } else { 0 };
            t.codes(codes, bytes + spare + 7);
            assert_eq!(t.take(bytes), vec![0xFF; bytes], "floor {floor}, page {page}");
            t.take(spare + 8);
            assert_eq!(t.rd8(reg::ECC1) & (ECC_ERROR | ECC_WRITTEN), ECC_WRITTEN);
        }
    }
}

#[test]
fn an_erase_empties_its_blocks_and_counts() {
    let mut t = Doc::new(1);
    t.program(0, [4, 5], 0, [&data(1), &data(2)], &[0; 7]);
    t.erase(0, &[4]);
    t.erase(0, &[4, 5]);
    let [x, y] = t.whole(0, [4, 5], 0);
    assert!(x.iter().chain(&y).all(|v| *v == 0xFF));
    assert_eq!((t.d.array.held(), t.d.array.erases(4), t.d.array.erases(5)), (1, 2, 1));
    // the extra bytes: a mark on each plane and the counts, inverted
    t.begin(0);
    t.seq(0x10, &[0x50]);
    t.seq(0x03, &[0x3C]);
    t.open([4, 5], 0, 8);
    t.codes(ECC_READ, 8);
    assert_eq!(t.take(8), [0xAA, !2, 0xAA, !1, 0xFF, 0xFF, 0xFF, 0xFF]);
}

#[test]
fn in_the_paired_modes_a_page_and_its_neighbour_hold_the_same() {
    let mut t = Doc::new(1);
    t.begin(0);
    t.seq(0x05, &[0xA2]);
    t.wr8(reg::SEQUENCE, 0x1D);
    for (k, block) in [6, 7].into_iter().enumerate() {
        t.wr8(reg::COMMAND, 0x80);
        t.wr8(reg::ADDRESS, 0);
        t.address(block << 6 | 2);
        if k == 0 {
            t.wr8(reg::COMMAND, 0x11);
            t.wait();
        }
    }
    t.give(&[1, 2, 3, 4]);
    t.wr8(reg::COMMAND, 0x10);
    t.wait();
    for page in [2, 3] {
        assert_eq!(t.whole(0, [6, 7], page)[0][..5], [1, 2, 3, 4, 0xFF], "page {page}");
    }
}

#[test]
fn a_command_out_of_its_sequence_is_an_error_until_the_reset() {
    let mut t = Doc::new(1);
    t.begin(0);
    t.seq(0x12, &[0x30]);
    assert_ne!(t.rd8(reg::CONTROL) & SEQUENCE_ERROR, 0, "a read with no page named");
    t.begin(0);
    t.seq(0x27, &[0x10]);
    assert_ne!(t.rd8(reg::CONTROL) & SEQUENCE_ERROR, 0);
    t.begin(0);
    assert_eq!((t.d.n_unmodelled, t.b.said().len()), (2, 1), "announced once");
}

#[test]
fn a_program_with_its_source_held_off_tells_nobody() {
    let mut t = Doc::new(1);
    t.erase(0, &[8]);
    t.begin(0);
    t.wr16(reg::INT_CTRL, 0xC100);
    t.wr8(reg::SEQUENCE, 0x27);
    t.wr8(reg::COMMAND, 0x60);
    t.address(8 << 6);
    t.wr8(reg::COMMAND, 0xD0);
    t.wait();
    assert!(!t.d.take_pulse());
    assert_eq!(t.rd8(reg::INT_STATUS), 0);
    // the level kind holds its output until the source is held off
    t.wr16(reg::INT_CTRL, 0x8101);
    t.wr8(reg::SEQUENCE, 0x27);
    t.wr8(reg::COMMAND, 0x60);
    t.address(8 << 6);
    t.wr8(reg::COMMAND, 0xD0);
    t.wait();
    assert!(t.d.asks() && !t.d.take_pulse());
    t.wr16(reg::INT_CTRL, 0x8100);
    assert!(!t.d.asks());
}

#[test]
fn the_boot_block_is_there_in_every_mode_from_both_ends() {
    let mut t = Doc::new(2);
    let boot: Vec<u8> = (0..2 * BOOT).map(|i| (i / 7) as u8).collect();
    t.d.set_boot(&boot);
    let at = |i: usize| u32::from_le_bytes([boot[i], boot[i + 1], boot[i + 2], boot[i + 3]]);
    assert_eq!(t.b.rd32(&mut t.d, 0x20), at(0x20));
    assert_eq!(
        t.b.rd32(&mut t.d, 0x1820),
        at(0x20),
        "one floor until the software names the highest"
    );
    t.wr8(reg::CONFIG, 0x10);
    assert_eq!(t.b.rd32(&mut t.d, 0x1820), at(BOOT + 0x20));
    t.mode(0);
    assert_eq!(t.b.rd32(&mut t.d, 0x7FC), at(0x7FC));
    assert_eq!((t.b.rd32(&mut t.d, 0x800), t.b.rd32(&mut t.d, 0x1000)), (0, 0));
}

#[test]
fn the_reset_mode_leaves_what_the_flash_holds() {
    let mut t = Doc::new(1);
    let (a, b) = (data(1), data(0x5A));
    t.program(0, [10, 13], 5, [&a, &b], &[0; 7]);
    let held = t.d.array.clone();
    t.mode(0);
    t.mode(1);
    assert!(t.d.array == held);
    let [x, y] = t.whole(0, [10, 13], 5);
    assert_eq!((&x[..512], &y[..512]), (&a[..], &b[..]));
    assert_eq!(t.d.n_programs, 1, "and the counts");
}

#[test]
fn it_saves_in_the_middle_of_a_program() {
    let mut t = Doc::new(1);
    t.begin(0);
    t.wr8(reg::SEQUENCE, 0x1D);
    for block in [6, 7] {
        t.wr8(reg::COMMAND, 0x80);
        t.wr8(reg::ADDRESS, 0);
        t.address(block << 6);
    }
    t.codes(ECC_HAMMING | ECC_BCH, 0x20F);
    t.give(&data(9)[..100]);
    let array = t.d.array.clone();
    let mut twin = DocG3::new(t.d.cfg);
    twin.array = array;
    round_trip("docg3", &mut t.d, &mut twin);
    let mut fresh = DocG3::new(t.d.cfg).array;
    assert!(t.d.array.erase(9) && t.d.array.program(9 * PAGES, &[0; CELL]));
    round_trip("medium", &mut t.d.array, &mut fresh);
    assert_eq!(fresh.held(), 2);
}

#[test]
fn a_medium_laid_reads_back_and_holds_only_what_is_written() {
    let mut a = DocG3::new(Doc::new(1).d.cfg).array;
    let len = a.len() as usize;
    assert_eq!(len, 2048 * PAGES * CELL);
    let mut medium = vec![0xFF; len];
    let at = 5 * PAGES * CELL + 3 * CELL + 20;
    medium[at] = 0x12;
    assert!(a.lay(&medium[1..]).is_err(), "a medium of another size");
    assert!(a.lay(&[&medium[..], &medium[..]].concat()).is_err(), "another chip's");
    a.lay(&medium).unwrap();
    assert_eq!(a.held(), 1);
    let mut cell = [0; CELL];
    a.read(5 * PAGES + 3, &mut cell);
    assert_eq!((cell[19], cell[20], cell[21]), (0xFF, 0x12, 0xFF));
    let mut back = vec![0; len];
    a.read_exact_at(0, &mut back).unwrap();
    assert!(back == medium);
    assert_eq!(a.read_at(len as u64, &mut cell).unwrap(), 0);
}

/// A snapshot of the array holds the blocks that differ from the chip as made, however they came to: written, erased, or
/// written where nothing was. A block erased and written back is none of them.
#[test]
fn a_snapshot_holds_what_differs_from_the_chip_as_made() {
    let mut a = DocG3::new(Doc::new(1).d.cfg).array;
    let mut medium = vec![0xFF; a.len() as usize];
    let block = PAGES * CELL;
    for n in 0..40 {
        medium[n * block..][..CELL].fill(n as u8);
    }
    a.lay(&medium).unwrap();
    let mut twin = a.clone();
    let before = round_trip("medium", &mut a, &mut twin).len();

    assert!(a.erase(3) && a.program(3 * PAGES, &[3; CELL]), "written back");
    let len = round_trip("medium", &mut a, &mut twin).len();
    assert_eq!(len, before, "nothing differs but an erase count");

    assert!(a.program(5 * PAGES + 9, &[0; CELL]) && a.erase(7) && a.program(90 * PAGES, &[1; CELL]));
    assert_eq!((a.held(), a.erases(3), a.erases(7)), (40, 1, 1));
    let saved = round_trip("medium", &mut a, &mut twin);
    assert_eq!(
        saved.len(),
        before + 3 * 5 + 2 * block,
        "blocks 5 and 90 whole, block 7 erased"
    );
    assert!(twin == a);

    // a phone kept from then on, started from its file, takes a snapshot from before: what it wrote since is gone
    let mut kept = DocG3::new(Doc::new(1).d.cfg).array;
    kept.lay(&a.disk().to_file()).unwrap();
    assert!(kept.disk() == a.disk());
    let mut early = DocG3::new(Doc::new(1).d.cfg).array;
    early.lay(&medium).unwrap();
    let saved = ngfxe_emu_state::save("medium", &mut early).unwrap();
    let changes = kept.changes();
    ngfxe_emu_state::load("medium", &mut kept, &saved).unwrap();
    assert!(kept == early && kept.changes() != changes);
    let mut read = vec![0; medium.len()];
    kept.read_exact_at(0, &mut read).unwrap();
    assert!(read == medium);
}

/// A snapshot loads on a phone made with the same chip alone; on another nothing is changed. It is read over that chip's
/// file without a machine too.
#[test]
fn a_snapshot_of_another_chip_is_refused() {
    let cfg = Doc::new(1).d.cfg;
    let mut a = DocG3::new(cfg).array;
    let mut medium = vec![0xFF; a.len() as usize];
    medium[7] = 0;
    a.lay(&medium).unwrap();
    assert!(a.program(3 * PAGES, &[0; CELL]) && a.program(4 * PAGES, &[0; CELL]));
    let mut saved = ngfxe_emu_state::save("medium", &mut a).unwrap();
    assert_eq!(array::made_in(&saved), Some(a.disk().made()));
    assert!(array::disk_of(&saved, &medium).unwrap() == *a.disk());

    medium[7] = 1;
    let mut other = DocG3::new(cfg).array;
    other.lay(&medium).unwrap();
    assert!(other.program(PAGES, &[0; CELL]) && other.erase(2));
    let was = other.clone();
    let why = ngfxe_emu_state::load("medium", &mut other, &saved).unwrap_err();
    assert!(
        format!("{why:?}").contains("the DiskOnChip the phone was made with"),
        "{why:?}"
    );
    assert!(other == was);
    assert_eq!(
        array::disk_of(&saved, &medium).unwrap_err(),
        "it was not taken on a phone made with this DiskOnChip"
    );
    assert!(array::disk_of(&saved, &medium[1..]).is_err());

    // cut short, or a block out of its place
    for bad in [&saved[..saved.len() - 1], &saved[..20]] {
        assert!(ngfxe_emu_state::load("medium", &mut a.clone(), bad).is_err());
    }
    let second = saved.len() - PAGES * CELL - 5;
    assert_eq!(saved[second..][..4], [4, 0, 0, 0]);
    saved[second] = 3;
    let why = ngfxe_emu_state::load("medium", &mut a, &saved).unwrap_err();
    assert!(format!("{why:?}").contains("out of its place"), "{why:?}");
}

/// A host is told that the array changed, and not of a write or an erase that changed nothing.
#[test]
fn a_host_is_told_that_the_array_changed() {
    let mut a = DocG3::new(Doc::new(1).d.cfg).array;
    assert!(a.program(4 * PAGES, &[0; CELL]));
    let look = a.changes();
    let _ = ngfxe_emu_state::save("medium", &mut a).unwrap();
    assert!(a.program(4 * PAGES + 1, &[0xFF; CELL]) && a.erase(100));
    assert!(!a.program(a.pages(), &[0; CELL]) && !a.erase(2048));
    assert_eq!(a.changes(), look);
    assert!(a.erase(4));
    assert_ne!(a.changes(), look);
}
