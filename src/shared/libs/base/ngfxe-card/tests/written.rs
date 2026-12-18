// SPDX-License-Identifier: MPL-2.0

//! A card's file added to as a running phone writes on the card: what is read back at each moment, and after a write that was cut
//! short or changed.

use ngfxe_card::{ADDED_MAX, Image, SECTOR, SECTORS_32_MB, Written};

/// Three states of a card after the first, and the file after each addition.
fn history() -> (Vec<Image>, Vec<Vec<u8>>) {
    let mut now = Image::blank(SECTORS_32_MB).unwrap();
    now.write(1, &[1; SECTOR]);
    let (mut w, mut file) = Written::whole(&now);
    assert_eq!(file, now.to_file());
    let (mut cards, mut files) = (vec![now.clone()], vec![file.clone()]);
    let changes: [fn(&mut Image); 3] = [
        |c| {
            c.write(1, &[2; SECTOR]);
            c.write(60_000, &[3; SECTOR]);
        },
        |c| {
            c.set_password(b"1234");
        },
        // emptied again: an addition has the piece, all zero
        |c| {
            c.write(60_000, &[0; SECTOR]);
        },
    ];
    for change in changes {
        change(&mut now);
        let a = w.add(&now).expect("a little");
        assert_eq!(a.at, file.len() as u64);
        assert_eq!(a.after.to_le_bytes(), file[file.len() - 8..]);
        file.extend_from_slice(&a.bytes);
        cards.push(now.clone());
        files.push(file.clone());
        assert!(w.add(&now).unwrap().bytes.is_empty(), "nothing changed since");
    }
    (cards, files)
}

#[test]
fn the_card_is_read_with_what_was_added() {
    let (cards, files) = history();
    for (c, f) in cards.iter().zip(&files) {
        assert_eq!(Image::open(f).as_ref(), Ok(c));
        // a later start adds to it on
        let mut w = Written::of(f).expect("a whole file");
        let mut next = c.clone();
        next.write(9, &[7; SECTOR]);
        let a = w.add(&next).unwrap();
        assert_eq!(Image::open(&[f.as_slice(), &a.bytes].concat()), Ok(next));
    }
}

#[test]
fn an_addition_cut_short_or_changed_is_left_out() {
    let (cards, files) = history();
    let whole = files.last().unwrap();
    for (n, f) in files.iter().enumerate().skip(1) {
        let before = files[n - 1].len();
        for cut in [before + 1, before + 3, before + 24, f.len() - 8, f.len() - 1] {
            assert_eq!(Image::open(&f[..cut]).as_ref(), Ok(&cards[n - 1]), "{n} cut at {cut}");
            assert!(
                Written::of(&f[..cut]).is_none(),
                "its end does not hold: it is written whole"
            );
        }
        for at in [before, before + 4, before + 8, f.len() - 1] {
            let mut bad = whole.clone();
            bad[at] ^= 1;
            assert_eq!(Image::open(&bad).as_ref(), Ok(&cards[n - 1]), "{n} changed at {at}");
        }
    }
    // bytes after it that are none
    let junk = [whole.as_slice(), &[0; 9000]].concat();
    assert_eq!(
        Image::open(&junk).as_ref(),
        cards.last().ok_or(&ngfxe_card::CardError::Damaged)
    );
    assert!(Written::of(&junk).is_none() && Written::of(&cards[0].raw()).is_none());
}

#[test]
fn a_file_is_written_whole_after_much_was_added() {
    let mut now = Image::blank(SECTORS_32_MB).unwrap();
    let (mut w, _) = Written::whole(&now);
    let mut added = 0;
    let mut n = 0u32;
    while let Some(a) = {
        n += 1;
        now.write(n * 8, &[n as u8 | 1; SECTOR]);
        w.add(&now)
    } {
        added += a.bytes.len() as u64;
    }
    assert!(added <= ADDED_MAX && added > ADDED_MAX - 8192, "{added}");
    let (mut w, file) = Written::whole(&now);
    assert_eq!(Image::open(&file).as_ref(), Ok(&now));
    now.write(1, &[1; SECTOR]);
    assert_eq!(w.add(&now).map(|a| a.at), Some(file.len() as u64));
}
