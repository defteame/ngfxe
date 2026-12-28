// SPDX-License-Identifier: MPL-2.0

//! The port of a panel whose words are a register and its value ([`RegisterPanel`]), as the 7710's software uses it
//! \[C:fw: its loader 17.0.0 and `Videodriver.dll`, 4.10.0\]: the loader's start and the driver's, the check of the
//! status after each, the partial mode, the stop, the self-test's read, the reset line and the section.

use ngfxe_emu_state::{load, save};
use ngfxe_part_display::register::{RegisterPanel, TEST_WORD, register_panel_by_name};

fn panel() -> RegisterPanel {
    RegisterPanel::new(register_panel_by_name("4850371").expect("the 7710's panel"))
}

/// `words` in order.
fn send(p: &mut RegisterPanel, words: &[u16]) {
    for &w in words {
        p.write(w);
    }
}

/// A read as the loader does it: the register's word, then sixteen bits.
fn read(p: &mut RegisterPanel, register: u8) -> u16 {
    p.write(u16::from(register) << 8);
    p.read(16)
}

/// The words of both starts that set levels, for a panel whose id the software doesn't know.
const LEVELS: [u16; 6] = [0x3023, 0x310D, 0x3427, 0x3502, 0x3618, 0x373D];

/// The loader lights a panel it finds awake; the driver wakes it first. Each finds the status it wants.
#[test]
fn both_starts_find_the_picture_on() {
    let mut p = panel();
    p.reset_pin(false);
    p.reset_pin(true);
    assert_eq!(read(&mut p, 0x12), 0, "the id");
    send(&mut p, &LEVELS);
    assert_eq!(read(&mut p, 0x0A), 0);
    assert!(!p.lit());
    send(&mut p, &[0x6100]);
    assert_eq!(read(&mut p, 0x0A), 0x40);
    assert!(p.lit());

    // the loader's end, then the driver's start
    send(&mut p, &[0x0E00]);
    assert!(!p.lit());
    send(&mut p, &[0x0900]);
    send(&mut p, &LEVELS);
    send(&mut p, &[0x6100]);
    assert_eq!(read(&mut p, 0x0A), 0x40);
    assert!(p.lit());
    assert_eq!(p.n_unknown, 0);
}

/// The partial mode has its own status and doesn't show the lines' picture, whose words are taken. The stop ends in the
/// panel's sleep, from which the driver's start wakes it.
#[test]
fn the_partial_mode_and_the_stop() {
    let mut p = panel();
    send(&mut p, &[0x6100]);
    let on = p.generation;
    send(&mut p, &[0x0E00, 0x6200]);
    assert_eq!(read(&mut p, 0x0A), 0x20);
    assert!(!p.lit() && p.generation != on);
    send(&mut p, &[0x4B00, 0x4A9F, 0x492F, 0x9000, 0x9FFF]);
    assert_eq!(read(&mut p, 0x0A), 0x20);
    send(&mut p, &[0x6100]);
    assert!(p.lit());
    send(&mut p, &[0x0E00, 0x0800]);
    assert_eq!(read(&mut p, 0x0A), 0);
    send(&mut p, &[0x6100]);
    assert!(!p.lit(), "asleep");
    assert_eq!(read(&mut p, 0x0A), 0);
    send(&mut p, &[0x0900]);
    assert!(p.lit());
    assert_eq!(p.n_unknown, 0);
}

/// The self-test's word, an answer cut short, and a register the software doesn't use.
#[test]
fn what_a_read_tells() {
    let mut p = panel();
    assert_eq!(read(&mut p, 0x0D), TEST_WORD);
    assert_eq!((p.read(8), p.read(0)), (0xAA, 0));
    assert_eq!((read(&mut p, 0x55), p.n_unknown), (0, 1));
}

/// In its reset the panel is dark and silent, and it starts anew after it.
#[test]
fn the_reset_line_starts_it_anew() {
    let mut p = panel();
    send(&mut p, &[0x6100, 0x0D00]);
    let words = p.n_words;
    p.reset_pin(false);
    assert!(!p.lit());
    send(&mut p, &[0x6100, 0x0D00]);
    assert_eq!((p.read(16), p.n_words), (0, words));
    p.reset_pin(true);
    assert!(!p.lit());
    assert_eq!(read(&mut p, 0x0A), 0);
}

/// A saved panel goes on between a register's word and its read.
#[test]
fn the_section_holds_the_register_to_read() {
    let mut p = panel();
    send(&mut p, &[0x6100, 0x0A00]);
    let bytes = save("lcd.register", &mut p).unwrap();
    let mut q = panel();
    load("lcd.register", &mut q, &bytes).unwrap();
    assert_eq!(p, q);
    assert_eq!((q.read(16), q.lit()), (0x40, true));
}
