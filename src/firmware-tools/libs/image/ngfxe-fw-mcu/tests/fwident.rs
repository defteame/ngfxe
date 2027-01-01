// SPDX-License-Identifier: MPL-2.0

//! The identity block with its expected values: every shape the corpus carries, the near misses a lax parser would
//! take, and the span rule that keeps a die's language-pack banner out of the decision. (Its corpus leg, the identity
//! blocks' addresses on the corpus, is in `corpus.rs`.)

use ngfxe_fw_mcu::ident::{FwIdent, IdentError, Rule, identify, identify_with};

const BASE: u32 = 0x0100_0000;

/// A 4 KiB image of filler with `text` at `off`.
fn ident_at(text: &str, off: usize) -> Result<FwIdent, IdentError> {
    let mut img: Vec<u8> = (0..4096u32).map(|i| (0x80 | (i.wrapping_mul(37))) as u8).collect();
    img[off..off + text.len()].copy_from_slice(text.as_bytes());
    identify(&img, BASE)
}

#[test]
fn shapes() {
    // 5 fields, the version letter kept (RH-20 04.08, 0x016E08AC)
    let id = ident_at("V a4.08\n03-11-03\nRH-20\n6220\n(c) Nokia.", 0x100).unwrap();
    assert_eq!(id.version, "a4.08");
    assert_eq!(id.date, "03-11-03");
    assert_eq!(id.product, "RH-20");
    assert_eq!(id.va, BASE + 0x100);

    // 4 fields, no letter (RM-37 03.10, 0x015E3B68)
    let id = ident_at("V 3.10\n26-03-04\nRM-37\n(c) Nokia.", 0x40).unwrap();
    assert_eq!(id.version, "3.10");
    assert_eq!(id.product, "RM-37");

    // a two-letter prefix and a lettered designator (NHL-4 builds: V pi3.34)
    let id = ident_at("V pi3.34\n10-10-03\nNHL-4JX\n(c)", 0x10).unwrap();
    assert_eq!(id.version, "pi3.34");
    assert_eq!(id.product, "NHL-4JX");

    // the shared 3200 build names two types, verbatim
    let id = ident_at("V 3.12\n19-11-03\nRH-30/31\n3200", 0x10).unwrap();
    assert_eq!(id.product, "RH-30/31");

    // space padding INSIDE the version field is trimmed (RH-12)
    let id = ident_at("V 03.00      \n13-02-04\nRH-12\nGSM P1", 0x10).unwrap();
    assert_eq!(id.version, "03.00");

    // a two-node phone's modem image: three numbers, the year in full (RA-2's 4.55.01, 0x0124660C)
    let id = ident_at("V 4.55.01\n06-10-2005\nRA-2\n(c) Nokia.", 0x60C).unwrap();
    assert_eq!(
        (id.version.as_str(), id.date.as_str(), id.product.as_str()),
        ("4.55.01", "06-10-2005", "RA-2")
    );
    // the 9500's earlier ones: a third number of one digit, the year in two (3.39.0, 0x01240784)
    let id = ident_at("V 3.39.0\n30-11-04\nRA-2\n(c) Nokia.", 0x784).unwrap();
    assert_eq!(
        (id.version.as_str(), id.date.as_str(), id.product.as_str()),
        ("3.39.0", "30-11-04", "RA-2")
    );

    // the 7710's modem images: no space after the V, a second number of three digits (4.10.0's, 0x01243AD8), the
    // earliest with a letter
    for (text, version, date) in [
        ("V2.300\n08-06-05\nRM-12\n7710\n(c) Nokia.", "2.300", "08-06-05"),
        ("Vp2.200\n03-11-04\nRM-12\n7710\n(c) Nokia.", "p2.200", "03-11-04"),
    ] {
        let id = ident_at(text, 0xAD8).unwrap();
        assert_eq!(
            (id.version.as_str(), id.date.as_str(), id.product.as_str(), id.va),
            (version, date, "RM-12", BASE + 0xAD8)
        );
    }
}

#[test]
fn near_misses() {
    // nothing at all
    assert_eq!(ident_at("", 0), Err(IdentError::NotFound));
    // a date that is not DD-MM-YY
    assert_eq!(ident_at("V 4.08\n2003-11-03\nRH-20\n", 0x10), Err(IdentError::NotFound));
    // a year of three digits, and one of five
    for date in ["06-10-200", "06-10-20055"] {
        let text = format!("V 4.55.01\n{date}\nRA-2\n");
        assert_eq!(ident_at(&text, 0x10), Err(IdentError::NotFound), "{date}");
    }
    // a third number of three digits, or missing, and a fourth number
    for version in ["4.55.011", "4.55.", "4.55.01.02"] {
        let text = format!("V {version}\n06-10-2005\nRA-2\n");
        assert_eq!(ident_at(&text, 0x10), Err(IdentError::NotFound), "{version}");
    }
    // a second number of four digits, one of three with a third number after it, two spaces, a small v
    for start in ["V2.3000", "V2.300.01", "V  2.300", "v2.300"] {
        let text = format!("{start}\n08-06-05\nRM-12\n");
        assert_eq!(ident_at(&text, 0x10), Err(IdentError::NotFound), "{start}");
    }
    // a version without its dot
    assert_eq!(ident_at("V 408\n03-11-03\nRH-20\n", 0x10), Err(IdentError::NotFound));
    // a designator without its dash
    assert_eq!(ident_at("V 4.08\n03-11-03\nRH20\n", 0x10), Err(IdentError::NotFound));
    // a designator not ended by a newline (a truncated banner)
    assert_eq!(
        ident_at("V 4.08\n03-11-03\nRH-20", 4096 - 21),
        Err(IdentError::NotFound)
    );
    // (a null argument has no Rust counterpart: a slice is never null)
    assert_eq!(identify(&[], BASE), Err(IdentError::NotFound));
}

#[test]
fn two_blocks() {
    let mut img = vec![0u8; 4096];
    let a = b"V a4.08\n03-11-03\nRH-20\n";
    let b = b"V 3.10\n26-03-04\nRM-37\n";

    // the same product twice: one identity, the first
    img[0x100..0x100 + a.len()].copy_from_slice(a);
    img[0x800..0x800 + a.len()].copy_from_slice(a);
    assert_eq!(identify(&img, BASE).unwrap().va, BASE + 0x100);

    // two different products: the image does not say which it is
    img[0x800..0x800 + b.len()].copy_from_slice(b);
    assert_eq!(
        identify(&img, BASE),
        Err(IdentError::TwoProducts {
            first: "RH-20".into(),
            second: "RM-37".into()
        })
    );

    // ... unless the caller's span ends before the second -- which is how the runner keeps a whole die's
    // language-pack banner out of the decision
    let id = identify(&img[..0x800], BASE).unwrap();
    assert_eq!(id.product, "RH-20");
}

#[test]
fn grammar_edges() {
    // three letters and two digits are the most a version takes; four letters are not a version
    assert!(ident_at("V abc12.34\n01-02-03\nAB-1\n", 0x20).is_ok());
    assert_eq!(
        ident_at("V abcd1.34\n01-02-03\nAB-1\n", 0x20),
        Err(IdentError::NotFound)
    );
    // a designator needs two capitals, and a '/' needs digits after it
    assert_eq!(ident_at("V 1.34\n01-02-03\nA-1\n", 0x20), Err(IdentError::NotFound));
    assert_eq!(ident_at("V 1.34\n01-02-03\nAB-1/\n", 0x20), Err(IdentError::NotFound));
    let id = ident_at("V 1.34\n01-02-03\nABCD-123XYZ/999\n", 0x20).unwrap();
    assert_eq!(id.product, "ABCD-123XYZ/999", "the longest designator, 15 characters");
    // the date's newline must exist: a banner cut right after the date is no banner
    let mut img = vec![0u8; 64];
    let t = b"V 1.34\n01-02-03";
    img[64 - t.len()..].copy_from_slice(t);
    assert_eq!(identify(&img, BASE), Err(IdentError::NotFound));
}

/// A 4 KiB image of filler with `text` at `off`, under the BB5 rule.
fn bb5_at(text: &str, off: usize) -> Result<FwIdent, IdentError> {
    let mut img: Vec<u8> = (0..4096u32).map(|i| (0x80 | (i.wrapping_mul(37))) as u8).collect();
    img[off..off + text.len()].copy_from_slice(text.as_bytes());
    identify_with(&img, BASE, Rule::Bb5)
}

#[test]
fn bb5_shapes() {
    // an S40 cellular image (the BB5 corpus)
    let id = bb5_at("V 06.21\n03-04-09\nRM-443\n(c) Nokia", 0x80).unwrap();
    assert_eq!(
        (id.version.as_str(), id.date.as_str(), id.product.as_str()),
        ("06.21", "03-04-09", "RM-443")
    );
    assert_eq!(id.va, BASE + 0x80);
    // an S60 2nd-edition cellular image: a week-numbered version
    let id = bb5_at("V 05wk07v48.6\n19-01-10\nRM-84\n(c) Nokia.   ", 0x10).unwrap();
    assert_eq!(id.version, "05wk07v48.6");
    // an S60 5th-edition sw.txt, and its earliest builds' four-digit year
    let id = bb5_at("V 30.0.011\n29-06-09\nRM-356\n(C) NMP", 0x10).unwrap();
    assert_eq!((id.version.as_str(), id.date.as_str()), ("30.0.011", "29-06-09"));
    let id = bb5_at("V 10.0.010\n04-11-2008\nRM-356\n(C) NMP", 0x10).unwrap();
    assert_eq!(id.date, "04-11-2008");
    // one S60 2nd-edition build's sw.txt: a dotted date
    let id = bb5_at("V 5.0624.2.1.2\n14.06.06\nRM-84\n(C)Nokia\r\n", 0x10).unwrap();
    assert_eq!((id.version.as_str(), id.date.as_str()), ("5.0624.2.1.2", "14.06.06"));
    // DCT-4's rule takes none of the wider shapes, and BB5's still takes DCT-4's
    assert_eq!(
        ident_at("V 30.0.011\n29-06-09\nRM-356\n", 0x10),
        Err(IdentError::NotFound)
    );
    assert_eq!(
        ident_at("V 05wk07v48.6\n19-01-10\nRM-84\n", 0x10),
        Err(IdentError::NotFound)
    );
    assert_eq!(
        bb5_at("V a4.08\n03-11-03\nRH-20\n6220\n", 0x100).unwrap().version,
        "a4.08"
    );
}

#[test]
fn bb5_near_misses() {
    // no dot, a leading dot, no digit, a three-digit year, mixed separators, a 25-character version, no space after
    // the V
    for text in [
        "V 0621\n03-04-09\nRM-443\n",
        "V .621\n03-04-09\nRM-443\n",
        "V wk.v\n03-04-09\nRM-443\n",
        "V 06.21\n03-04-200\nRM-443\n",
        "V 06.21\n03-04.09\nRM-443\n",
        "V 0123456789.012345678901234\n03-04-09\nRM-443\n",
        "V06.21\n03-04-09\nRM-443\n",
    ] {
        assert_eq!(bb5_at(text, 0x10), Err(IdentError::NotFound), "{text:?}");
    }
    // two products
    let mut img = vec![0u8; 256];
    img[..24].copy_from_slice(b"V 06.21\n03-04-09\nRM-443\n");
    img[100..124].copy_from_slice(b"V 06.21\n03-04-09\nRM-444\n");
    assert!(matches!(
        identify_with(&img, 0, Rule::Bb5),
        Err(IdentError::TwoProducts { .. })
    ));
    // never a panic at the end of the buffer
    for n in 0..24 {
        let _ = identify_with(&b"V 06.21\n03-04-09\nRM-443\n"[..n], 0, Rule::Bb5);
    }
}
