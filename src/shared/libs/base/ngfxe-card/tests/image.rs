// SPDX-License-Identifier: MPL-2.0

//! The card's image over its edges: sizes, the file and what is wrong with one, raw images, shared pieces.

use ngfxe_bytes::ReadAt;
use ngfxe_card::{
    ADDED_MAX, CardError, FILE_MAX, Geometry, Image, PIECE, SECTOR, SECTORS_32_MB, SECTORS_MAX, SECTORS_MIN, geometry,
};

fn sector(b: u8) -> [u8; SECTOR] {
    [b; SECTOR]
}

/// A card with bytes in its first, a middle and its last sector.
fn written() -> Image {
    let mut c = Image::blank(SECTORS_32_MB).unwrap();
    for (n, b) in [(0, 1), (4097, 2), (SECTORS_32_MB - 1, 3)] {
        assert!(c.write(n, &sector(b)));
    }
    c
}

#[test]
fn a_size_is_said_by_the_card_s_register() {
    assert_eq!(geometry(SECTORS_32_MB), Some(Geometry { c_size: 3919, mult: 2 }));
    assert_eq!(geometry(SECTORS_MAX), Some(Geometry { c_size: 4095, mult: 7 }));
    assert_eq!(geometry(0), None);
    assert_eq!(geometry(SECTORS_32_MB + 1), None);
    for mult in 0..8u32 {
        let sectors = 2049u32 << (mult + 2);
        let g = geometry(sectors).unwrap();
        assert_eq!((u32::from(g.c_size) + 1) << (g.mult + 2), sectors);
    }
    assert_eq!(Image::blank(SECTORS_MIN - 4), Err(CardError::Size(1_046_528)));
    assert!(Image::blank(SECTORS_MIN).unwrap().is_blank());
}

#[test]
fn sectors_read_as_written_and_not_past_the_end() {
    let mut c = written();
    assert_eq!(c.sector(0), Some(&sector(1)));
    assert_eq!(c.sector(1), Some(&sector(0)), "beside a written one");
    assert_eq!(c.sector(4097), Some(&sector(2)));
    assert_eq!(c.sector(9000), Some(&sector(0)), "in a piece not held");
    assert_eq!(c.sector(SECTORS_32_MB), None);
    assert!(!c.write(SECTORS_32_MB, &sector(9)));
    let mut b = [0xAA; 6];
    c.read_exact_at(SECTOR as u64 - 3, &mut b).unwrap();
    assert_eq!(b, [1, 1, 1, 0, 0, 0], "across two sectors");
    assert!(c.read_exact_at(c.len() - 5, &mut b).is_err());
    assert!(c.read_exact_at(u64::MAX, &mut b).is_err());
}

#[test]
fn the_file_holds_what_is_not_empty_and_reads_back() {
    let c = written();
    let f = c.to_file();
    assert_eq!(f.len(), 40 + 3 * (4 + PIECE) + 8);
    assert_eq!(Image::open(&f), Ok(c.clone()));
    assert_eq!(Image::open(&f).unwrap().digest(), c.digest());
    let empty = Image::blank(SECTORS_32_MB).unwrap();
    assert_eq!(empty.to_file().len(), 48);
    assert_eq!(Image::open(&empty.to_file()), Ok(empty.clone()));
    // written and emptied again: the same card, the same file
    let mut again = empty.clone();
    again.write(7, &sector(5));
    assert_ne!(again, empty);
    again.write(7, &sector(0));
    assert_eq!((again.to_file(), again.digest()), (empty.to_file(), empty.digest()));
    assert_eq!(again, empty);
}

#[test]
fn a_damaged_file_is_refused() {
    let f = written().to_file();
    for cut in [0, 8, 19, 39, 47, 48, f.len() - 1] {
        assert!(Image::open(&f[..cut]).is_err(), "cut at {cut}");
    }
    for at in [12, 16, 20, 24, 40, 5000, f.len() - 1] {
        let mut bad = f.clone();
        bad[at] ^= 1;
        assert_eq!(Image::open(&bad), Err(CardError::Damaged), "changed at {at}");
    }
    let mut later = f.clone();
    later[8] = 2;
    assert_eq!(Image::open(&later), Err(CardError::Later(2)));
    // a file that says more pieces than it has bytes asks for no memory
    let mut many = f;
    many[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(Image::open(&many), Err(CardError::Damaged));
}

#[test]
fn a_raw_image_goes_in_and_out() {
    let c = written();
    let raw = c.raw();
    assert_eq!(raw.len() as u64, c.len());
    assert_eq!(c.used(), raw);
    let (file, size) = (c.to_file(), Some(32_112_640));
    assert_eq!(Image::size_in(&file[..24], file.len() as u64), size);
    assert_eq!(Image::size_in(&raw[..24], raw.len() as u64), size);
    assert_eq!(Image::size_in(b"a photo", 7), None);
    let mut short = Image::blank(SECTORS_32_MB).unwrap();
    assert!(short.used().is_empty());
    short.write(9, &sector(1));
    assert_eq!(
        short.used(),
        short.raw()[..2 * PIECE],
        "to the end of the last piece written"
    );
    assert_eq!(Image::open(&raw), Ok(c));
    // a size no register says grows by empty sectors
    let odd = vec![7u8; (SECTORS_32_MB as usize + 1) * SECTOR];
    let grown = Image::open(&odd).unwrap();
    assert_eq!(grown.sectors(), 62_736);
    assert_eq!(grown.sector(SECTORS_32_MB), Some(&sector(7)));
    assert_eq!(grown.sector(SECTORS_32_MB + 1), Some(&sector(0)));
    assert_eq!(Image::open(&raw[..raw.len() - 1]), Err(CardError::Size(32_112_639)));
    assert_eq!(Image::open(b"a photo"), Err(CardError::Size(7)));
}

#[test]
fn a_clone_shares_until_it_is_written() {
    let laid = written();
    let mut now = laid.clone();
    assert_eq!(now.changed(&laid).count(), 0);
    now.write(8, &sector(4));
    now.write(4097, &sector(0));
    assert_eq!(now.changed(&laid).collect::<Vec<_>>(), [1, 512]);
    assert_eq!(laid.sector(4097), Some(&sector(2)), "the other is left");
    let mut back = laid.clone();
    for n in now.changed(&laid) {
        assert!(back.lay(n, &now.piece(n)));
    }
    assert_eq!(back, now);
    assert!(!back.lay(u32::MAX, &[0; PIECE]));
}

#[test]
fn the_password_stays_with_the_file_and_not_with_a_raw_image() {
    let mut c = written();
    assert!(c.password().is_empty());
    assert!(c.set_password(b"1234"));
    assert_ne!(c, written());
    assert_ne!(c.digest(), written().digest());
    let back = Image::open(&c.to_file()).unwrap();
    assert_eq!((back.password(), &back), (b"1234".as_slice(), &c));
    assert_eq!(Image::open(&c.raw()), Ok(written()));
    assert!(!c.set_password(&[1; 17]));
    assert_eq!(c.password(), b"1234", "too long a one changes nothing");
    assert!(c.set_password(b""));
    assert_eq!(c, written());
}

/// The smallest card with every sector written, and as many pieces more as the largest has.
#[test]
fn the_largest_card_s_file_is_as_long_as_said() {
    let mut c = Image::blank(SECTORS_MIN).unwrap();
    for n in 0..SECTORS_MIN {
        assert!(c.write(n, &sector(1)));
    }
    let more = u64::from(SECTORS_MAX - SECTORS_MIN) / 8 * (4 + PIECE as u64);
    assert_eq!(c.to_file().len() as u64 + more + ADDED_MAX, FILE_MAX);
}
