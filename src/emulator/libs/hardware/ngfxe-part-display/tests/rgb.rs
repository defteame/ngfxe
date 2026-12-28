// SPDX-License-Identifier: MPL-2.0

//! The command port of a panel without a RAM ([`RgbPanel`]), as the 9500's driver uses it \[C:fw: 05.22's
//! `VideoDriver.dll`\]: the start and the check of the status after it, the gamma curves, the id, the self-test's three
//! reads, the reset line and the section.

use ngfxe_emu_state::{load, save};
use ngfxe_part_display::dcs16::{op, status};
use ngfxe_part_display::rgb::{RDBLUE, RDGREEN, RDRED, RGB_PANELS, RgbPanel, rgb_panel_by_name};

fn panel() -> RgbPanel {
    RgbPanel::new(rgb_panel_by_name("4850839").expect("the 9500's inner panel"))
}

/// A command and its operands.
fn cmd(p: &mut RgbPanel, op: u8, args: &[u8]) {
    p.write(false, op, 0);
    for &a in args {
        p.write(true, a, 0);
    }
}

/// An answer of `bits` bits as the driver clocks it in (`0x50057930`): what is over sixteen first, then sixteen at a
/// time, each bit after the last.
fn answer(p: &mut RgbPanel, bits: u32) -> u64 {
    let first = if bits.is_multiple_of(16) { 16 } else { bits % 16 };
    let mut v = u64::from(p.read(first as u8));
    for _ in 0..(bits - first) / 16 {
        v = v << 16 | u64::from(p.read(16));
    }
    v
}

/// The driver's start (`0x50057080`), then its status: an empty clock before 32 bits, the display on, the curve that was
/// asked for in bits 8 to 6.
#[test]
fn the_status_tells_the_display_and_its_curve() {
    let mut p = panel();
    p.reset_pin(false);
    p.reset_pin(true);
    assert!(!p.lit());
    for (data, curve) in [(8, 3), (4, 2), (2, 1), (1, 0)] {
        cmd(&mut p, op::SLPOUT, &[]);
        cmd(&mut p, op::NORON, &[]);
        cmd(&mut p, op::GAMSET, &[data]);
        cmd(&mut p, op::DISPON, &[]);
        assert!(p.lit());
        cmd(&mut p, op::RDDST, &[]);
        let v = answer(&mut p, 33);
        assert_eq!(v >> 32, 0, "the empty clock");
        let v = v as u32;
        assert_eq!(v, p.status());
        let on = status::DISON | status::SLPOUT;
        assert_eq!(v & on, on);
        assert_eq!(v >> status::GCS_SHIFT & 7, curve);
        assert_eq!(p.read(16), 0, "past the answer's end");
    }
    cmd(&mut p, op::GAMSET, &[3]);
    assert_eq!(p.curve, 0, "no such curve");
    assert_eq!(p.n_unknown_cmds, 0);
    cmd(&mut p, 0x99, &[1, 2]);
    assert_eq!((p.n_unknown_cmds, p.lit()), (1, true));
}

/// The id is 24 bits after an empty clock; another command ends an answer under way.
#[test]
fn the_id_follows_an_empty_clock() {
    let mut p = panel();
    let id = p.panel().id;
    cmd(&mut p, op::RDDID, &[]);
    assert_eq!(
        answer(&mut p, 25),
        u64::from(u32::from_be_bytes([0, id[0], id[1], id[2]]))
    );
    cmd(&mut p, op::RDDST, &[]);
    cmd(&mut p, op::NORON, &[]);
    assert_eq!(answer(&mut p, 33), 0);
    assert!(RGB_PANELS.iter().all(|x| rgb_panel_by_name(x.name) == Some(x)));
    assert_eq!(rgb_panel_by_name("amazon"), None);
}

/// The driver's self-test: a picture of one value, and the bits of each colour that came over the lines
/// (`0x500569EC`).
#[test]
fn the_colours_of_the_first_pixel_are_as_the_lines_have_them() {
    let mut p = panel();
    for (pixel, want) in [(0xAAAA, [0x15, 0x15, 0x0A]), (0x5555, [0x0A, 0x2A, 0x15])] {
        let got = [RDRED, RDGREEN, RDBLUE].map(|op| {
            p.write(false, op, pixel);
            p.read(8)
        });
        assert_eq!(got, want);
    }
}

/// Held in reset the panel is dark, hears nothing and answers nothing, and starts anew; each change of the glass counts.
#[test]
fn the_reset_line_starts_it_anew() {
    let mut p = panel();
    let mut seen = vec![p.generation];
    cmd(&mut p, op::SLPOUT, &[]);
    seen.push(p.generation);
    cmd(&mut p, op::GAMSET, &[8]);
    assert_eq!(p.generation, seen[1], "the curve moves no pixel");
    cmd(&mut p, op::DISPON, &[]);
    seen.push(p.generation);
    p.reset_pin(true);
    assert_eq!(p.generation, seen[2], "no edge");
    p.reset_pin(false);
    seen.push(p.generation);
    assert!(!p.lit());
    cmd(&mut p, op::SLPOUT, &[]);
    cmd(&mut p, op::RDDST, &[]);
    assert_eq!((p.read(16), p.sleep_out, p.n_cmds), (0, false, 3));
    p.reset_pin(true);
    seen.push(p.generation);
    assert_eq!((p.curve, p.display_on, p.lit()), (0, false, false));
    assert!(seen.windows(2).all(|w| w[0] < w[1]), "{seen:?}");
}

/// A saved panel goes on in the middle of an answer.
#[test]
fn the_section_holds_an_answer_under_way() {
    let mut p = panel();
    cmd(&mut p, op::SLPOUT, &[]);
    cmd(&mut p, op::DISPON, &[]);
    cmd(&mut p, op::RDDST, &[]);
    p.read(1);
    let bytes = save("lcd.rgb", &mut p).unwrap();
    let mut q = panel();
    load("lcd.rgb", &mut q, &bytes).unwrap();
    assert_eq!(p, q);
    assert_eq!(answer(&mut q, 32), u64::from(q.status()));
}
