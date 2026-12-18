// SPDX-License-Identifier: MPL-2.0

//! The memory card by its commands: the start the 6230's driver (05.50) gives it, blocks, what it refuses, its password, and
//! its state saved and laid back.

use ngfxe_card::{Image, SECTOR, SECTORS_32_MB};
use ngfxe_device_bench::round_trip_bytes;
use ngfxe_part_mem::mmc::{self, Answer, CID, MmcCard, OCR, csd, status, with_crc};

/// The address the driver gives the card, as a command's argument.
const RCA: u32 = 1 << 16;
const READY: u32 = status::READY_FOR_DATA;

fn blank() -> MmcCard {
    MmcCard::new(Image::blank(SECTORS_32_MB).unwrap())
}

/// The status in state `s`, with `more`.
fn in_state(s: u32, more: u32) -> Option<Answer> {
    Some(Answer::Status(s << 9 | READY | more))
}

/// The driver's start: 0, 1, 2, 3, 9, 7, 13.
fn start(c: &mut MmcCard) {
    c.supply(true);
    assert_eq!(c.command(0, 0), None);
    assert_eq!(c.command(1, 0x8001_8000), Some(Answer::Conditions(OCR)));
    assert_eq!(c.command(2, 0), Some(Answer::Register(with_crc(CID))));
    let locked = if c.image().password().is_empty() {
        0
    } else {
        status::LOCKED
    };
    assert_eq!(c.command(3, RCA), in_state(2, locked));
    assert_eq!(c.command(9, RCA), Some(Answer::Register(csd(SECTORS_32_MB))));
    assert_eq!(c.command(7, RCA), in_state(3, locked));
    assert_eq!(c.command(13, RCA), in_state(4, locked));
}

fn started() -> MmcCard {
    let mut c = blank();
    start(&mut c);
    c
}

/// What the driver reads out of the register: the block length, the size, the classes, the protection bits, the version.
#[test]
fn the_register_says_what_the_driver_looks_for() {
    let [w0, w1, w2, w3] = csd(SECTORS_32_MB);
    let block_len = (w1 >> 16) & 0xF;
    let c_size = (w1 & 0x3FF) << 2 | w2 >> 30;
    let mult = (w2 >> 15) & 7;
    assert_eq!(block_len, 9);
    assert_eq!((c_size + 1) << (mult + 2 + block_len), SECTORS_32_MB * SECTOR as u32);
    assert_eq!((w0 >> 30, (w0 >> 26) & 0xF), (2, 3), "blocks are counted by command 23");
    assert_eq!(
        w1 & (1 << 24 | 1 << 25),
        1 << 24 | 1 << 25,
        "written and erased, so not read-only"
    );
    assert_eq!(w3 & (1 << 13 | 1 << 12), 0, "not protected");
    // the specification's check of the checksum: 7 bits over the 120 before them, and an end bit
    assert_eq!(w3 & 1, 1);
    assert_eq!(with_crc([0; 4]), [0, 0, 0, 1]);
    assert_eq!(with_crc([0x4000_0000, 0, 0, 0])[3] & 1, 1);
}

#[test]
fn blocks_are_written_and_read_one_by_one_counted_and_until_stopped() {
    let mut c = started();
    let block = |b: u8| [b; SECTOR];
    // one
    assert_eq!(c.command(24, 512 * 5), in_state(4, 0));
    assert!(c.write_block(&block(1)));
    assert!(!c.write_block(&block(9)), "one block alone");
    // three, counted
    assert_eq!(c.command(23, 3), in_state(4, 0));
    assert_eq!(c.command(25, 512 * 6), in_state(4, 0));
    for b in 2..5 {
        assert!(c.write_block(&block(b)));
    }
    assert_eq!(c.command(13, RCA), in_state(4, 0), "back by itself");
    // until stopped
    assert_eq!(c.command(25, 512 * 9), in_state(4, 0));
    assert!(c.write_block(&block(5)) && c.write_block(&block(6)));
    assert_eq!(c.command(12, 0), in_state(6, 0));
    assert_eq!(c.command(13, RCA), in_state(4, 0));
    assert_eq!((c.n_written, c.changes()), (6, 6));
    // the same ways read
    assert_eq!(c.command(17, 512 * 5), in_state(4, 0));
    assert_eq!(c.read_block(), Some(block(1)));
    assert_eq!(c.read_block(), None);
    assert_eq!(c.command(23, 2), in_state(4, 0));
    assert_eq!(c.command(18, 512 * 6), in_state(4, 0));
    assert_eq!(
        (c.read_block(), c.read_block(), c.read_block()),
        (Some(block(2)), Some(block(3)), None)
    );
    assert_eq!(c.command(18, 512 * 8), in_state(4, 0));
    assert_eq!(
        (c.read_block(), c.read_block(), c.read_block()),
        (Some(block(4)), Some(block(5)), Some(block(6)))
    );
    assert_eq!(c.command(12, 0), in_state(5, 0));
    assert_eq!(c.read_block(), None);
    assert_eq!(c.image().sector(10), Some(&block(6)));
    assert!(c.laid().is_blank(), "as laid");
}

#[test]
fn an_error_is_told_once_and_a_command_out_of_place_not_answered() {
    let mut c = started();
    let end = SECTORS_32_MB * SECTOR as u32;
    assert_eq!(c.command(17, end), in_state(4, status::OUT_OF_RANGE));
    assert_eq!(c.command(13, RCA), in_state(4, 0), "told once");
    assert_eq!(c.command(24, 513), in_state(4, status::ADDRESS_ERROR));
    assert!(!c.write_block(&[1; SECTOR]));
    assert_eq!(c.command(16, 1024), in_state(4, status::BLOCK_LEN_ERROR));
    for (index, arg) in [(1, 0), (2, 0), (3, RCA), (6, 0), (28, 0), (55, 0), (63, 0)] {
        assert_eq!(c.command(index, arg), None, "command {index}");
    }
    assert_eq!(c.command(13, RCA), in_state(4, status::ILLEGAL_COMMAND));
    // past the end in the middle of a read
    assert_eq!(c.command(18, end - 512), in_state(4, 0));
    assert!(c.read_block().is_some() && c.read_block().is_none());
    assert_eq!(c.command(12, 0), in_state(5, status::OUT_OF_RANGE));
    // another card's address: not this one's to answer, and it lets go of the bus
    assert_eq!(c.command(13, 2 << 16), None);
    assert_eq!(c.command(7, 0), None);
    assert_eq!(c.command(13, RCA), in_state(3, 0));
    // without its supply it is not there, and after it starts anew
    c.supply(false);
    assert_eq!(c.command(13, RCA), None);
    start(&mut c);
}

#[test]
fn an_erase_empties_its_groups() {
    let mut c = started();
    for n in [31, 32, 95, 96] {
        assert!(c.command(24, n * 512).is_some() && c.write_block(&[7; SECTOR]));
    }
    assert_eq!(
        c.command(38, 0),
        in_state(4, status::ERASE_SEQ_ERROR),
        "with nothing named"
    );
    assert_eq!(c.command(35, 40 * 512), in_state(4, 0));
    assert_eq!(c.command(36, 70 * 512), in_state(4, 0));
    assert_eq!(c.command(38, 0), in_state(4, 0));
    let first = |n| c.image().sector(n).unwrap()[0];
    assert_eq!([first(31), first(32), first(95), first(96)], [7, 0, 0, 7]);
}

/// The lock command's block as the driver sends it: what, the length, the passwords.
fn lock(c: &mut MmcCard, what: u8, words: &[u8]) -> Option<Answer> {
    let block: Vec<u8> = [&[what, words.len() as u8], words].concat();
    assert!(c.command(16, block.len() as u32).is_some() && c.command(42, 0).is_some());
    assert!(c.write_block(&block));
    let told = c.command(13, RCA);
    assert!(c.command(16, SECTOR as u32).is_some());
    told
}

#[test]
fn a_password_locks_the_card_from_its_next_start() {
    let mut c = started();
    assert!(c.command(24, 0).is_some() && c.write_block(&[7; SECTOR]));
    assert_eq!(lock(&mut c, 1, b"12"), in_state(4, 0), "set");
    assert_eq!(c.image().password(), b"12");
    assert_eq!(
        lock(&mut c, 1, b"34"),
        in_state(4, status::LOCK_FAILED),
        "a new one wants the old one before it"
    );
    assert_eq!(lock(&mut c, 1, b"1234"), in_state(4, 0));
    assert_eq!(c.image().password(), b"34");
    c.supply(false);
    start(&mut c);
    assert_eq!(c.command(17, 0), None, "locked");
    assert_eq!(
        c.command(13, RCA),
        in_state(4, status::LOCKED | status::ILLEGAL_COMMAND)
    );
    assert_eq!(
        lock(&mut c, 0, b"12"),
        in_state(4, status::LOCKED | status::LOCK_FAILED)
    );
    assert_eq!(lock(&mut c, 0, b"34"), in_state(4, 0), "unlocked");
    assert!(c.command(17, 0).is_some() && c.read_block() == Some([7; SECTOR]));
    assert_eq!(lock(&mut c, 2, b"34"), in_state(4, 0), "taken away");
    assert!(c.image().password().is_empty());
    // one forgotten: the card is emptied
    assert_eq!(
        lock(&mut c, 5, b"9"),
        in_state(4, status::LOCKED),
        "set and locked at once"
    );
    assert!(c.command(16, 1).is_some() && c.command(42, 0).is_some() && c.write_block(&[8]));
    assert_eq!(c.command(13, RCA), in_state(4, 0));
    assert!(c.image().is_blank() && c.image().password().is_empty());
}

#[test]
fn its_state_and_what_changed_are_saved_and_laid_back() {
    let mut laid = Image::blank(SECTORS_32_MB).unwrap();
    laid.write(1, &[3; SECTOR]);
    let mut a = MmcCard::new(laid.clone());
    start(&mut a);
    let empty = round_trip_bytes("mmc.medium", &mut a.medium(), &mut MmcCard::new(laid.clone()).medium());
    assert_eq!(empty.len(), 33, "nothing but its facts while nothing is written");
    for n in [1, 2000, 2001] {
        assert!(a.command(24, n * 512).is_some() && a.write_block(&[n as u8; SECTOR]));
    }
    assert_eq!(lock(&mut a, 1, b"1"), in_state(4, 0));
    assert!(a.command(18, 512).is_some() && a.read_block().is_some());
    let mut b = MmcCard::new(laid.clone());
    let changes = b.changes();
    round_trip_bytes("mmc.card", &mut a, &mut b);
    let medium = round_trip_bytes("mmc.medium", &mut a.medium(), &mut b.medium());
    assert_eq!(medium.len(), 33 + 2 * (4 + 4096), "the two pieces that differ");
    assert_eq!(a.image(), b.image());
    assert_ne!(b.changes(), changes, "a load is a change");
    assert_eq!(a.read_block(), b.read_block(), "in the middle of a read");
    // the section read without a card part: over the card it was saved over, and no other; any bytes are taken
    assert_eq!(mmc::laid_in(&medium), Some((SECTORS_32_MB, laid.digest())));
    assert_eq!(mmc::card_in(&empty, &laid).as_ref(), Some(&laid));
    assert_eq!(mmc::card_in(&medium, &laid).as_ref(), Some(a.image()));
    assert_eq!(mmc::card_in(&medium, a.image()), None);
    for cut in [0, 3, 11, 12, 28, 32, medium.len() - 1] {
        assert_eq!(mmc::card_in(&medium[..cut], &laid), None, "{cut} bytes of it");
    }
}
