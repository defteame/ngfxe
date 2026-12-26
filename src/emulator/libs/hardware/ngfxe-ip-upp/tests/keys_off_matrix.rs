// SPDX-License-Identifier: MPL-2.0

//! Keys off the keypad's matrix: a key on a GenIO pin, through the PUP's GenIO interrupt lines as the 3220's keypad and
//! cover drivers and the 2300's keypad driver set them, and a key on one line of a UIF port.

mod support;

use ngfxe_device_bench::{Bench, round_trip, round_trip_bytes};
use ngfxe_emu_core::Effects;
use ngfxe_ip_upp::fixture;
use ngfxe_ip_upp::pup::{self, LINES, MODE_EDGES, MODE_FALL, MODE_RISE, Pup, PupPorts};
use ngfxe_ip_upp::uif::cbus::{self, CbusConfig, CbusForm};
use ngfxe_ip_upp::uif::{self, Uif, UifConfig, UifLines, UifPorts};
use support::bench;

/// No board around the pins.
struct NoObs;

impl PupPorts for NoObs {
    fn on_pin(&mut self, _: u32, _: bool, _: &mut Effects) {}
    fn on_pin_wiring(&mut self, _: u32, _: bool, _: &mut Pup, _: &mut Effects) {}
    fn rd_filter(&mut self, _: u32, _: u16, _: &Pup) -> Option<u16> {
        None
    }
}

fn pup_wr(f: &mut Bench, p: &mut Pup, off: u32, v: u32) {
    f.wr_with(off, 2, v, |a, v, fx| p.write_with(a, v, fx, &mut NoObs));
}

fn pup_rd(f: &mut Bench, p: &mut Pup, off: u32) -> u32 {
    f.rd_with(off, 2, |a, fx| p.read_with(a, fx, &mut NoObs))
}

/// The board drives `pin` to `level`; what it raised reaches the fabric.
fn drive(f: &mut Bench, p: &mut Pup, pin: u32, level: bool) {
    p.drive(pin, level, &mut f.cx.fx);
    f.cx.drain(&mut f.fab);
}

/// The 3220's select key on GenIO 0: the keypad's pin driver routes line 5 to it (selector 14, `PUPGENIOPISR2` bits
/// 4–7) in mode 2 (`PUPGENIOESR` bits 6–7), as 04.94 writes them. Mode 2 is either edge: a press raises CTSI `0x413`
/// once, a held pin nothing more, a release once more (the keyboard server reads the pin's level on each raise, and
/// sees the release only that way).
#[test]
fn the_select_key_raises_its_genio_line() {
    let mut f = bench("genio-lines");
    let mut p = Pup::new();
    p.wire_lines(fixture::wiring::GENIO_LINES);
    // the board holds the key's pin high while released
    drive(&mut f, &mut p, 0, true);
    assert!(p.level(0));
    // 04.94's writes, in its order (+0x1A <- 0x00E0, +0x16 <- 0x0080)
    pup_wr(&mut f, &mut p, pup::PISR2, 0x00E0);
    pup_wr(&mut f, &mut p, pup::ESR, 0x0080);
    assert_eq!(p.line_pin(5), Some(0));
    assert_eq!(p.line_mode(5), Some(MODE_EDGES));
    assert_eq!(f.fab.log.len(), 0, "routing raises nothing");
    drive(&mut f, &mut p, 0, false);
    assert_eq!(f.fab.raises(0x413), 1);
    assert_eq!(f.fab.log.len(), 1);
    // the status reads the pin low: the driver's level test
    assert_eq!(pup_rd(&mut f, &mut p, pup::PSTR1) & 1, 0);
    // held: no edge, no raise; released: the rise raises too, and the pin reads high
    drive(&mut f, &mut p, 0, false);
    assert_eq!(f.fab.log.len(), 1);
    drive(&mut f, &mut p, 0, true);
    assert_eq!(f.fab.raises(0x413), 2);
    assert_eq!(pup_rd(&mut f, &mut p, pup::PSTR1) & 1, 1);
    // a second press, a third raise
    drive(&mut f, &mut p, 0, false);
    assert_eq!(f.fab.raises(0x413), 3);
}

/// The cover's line 6 on GenIO 25 (selector 1, mode at bits 8–9), beside line 5: each raises its own source.
#[test]
fn two_lines_each_raise_their_own_source() {
    let mut f = bench("genio-lines-2");
    let mut p = Pup::new();
    p.wire_lines(fixture::wiring::GENIO_LINES);
    for pin in [0, 25] {
        drive(&mut f, &mut p, pin, true);
    }
    // 04.94's cover driver after the keypad's: +0x16 <- 0x0280, +0x1A <- 0x01E0
    pup_wr(&mut f, &mut p, pup::PISR2, 0x01E0);
    pup_wr(&mut f, &mut p, pup::ESR, 0x0280);
    assert_eq!((p.line_pin(5), p.line_pin(6)), (Some(0), Some(25)));
    drive(&mut f, &mut p, 25, false);
    assert_eq!((f.fab.raises(0x412), f.fab.raises(0x413)), (1, 0));
    drive(&mut f, &mut p, 0, false);
    assert_eq!((f.fab.raises(0x412), f.fab.raises(0x413)), (1, 1));
    drive(&mut f, &mut p, 25, true);
    assert_eq!((f.fab.raises(0x412), f.fab.raises(0x413)), (2, 1));
}

/// The push-to-talk key's line 7 on GenIO 2 (selector 8, mode at bits 10–11), beside the select key's line 5, as the
/// 6020's 05.22 writes them: each key raises its own source.
#[test]
fn the_push_to_talk_key_raises_line_7() {
    let mut f = bench("genio-lines-ptt");
    let mut p = Pup::new();
    p.wire_lines(fixture::wiring::GENIO_LINES);
    for pin in [0, 2] {
        drive(&mut f, &mut p, pin, true);
    }
    // 05.22's writes: +0x1A <- 0x80E0, +0x16 <- 0x0880
    pup_wr(&mut f, &mut p, pup::PISR2, 0x80E0);
    pup_wr(&mut f, &mut p, pup::ESR, 0x0880);
    assert_eq!((p.line_pin(5), p.line_pin(7)), (Some(0), Some(2)));
    assert_eq!((p.line_mode(5), p.line_mode(7)), (Some(MODE_EDGES), Some(MODE_EDGES)));
    drive(&mut f, &mut p, 2, false);
    assert_eq!((f.fab.raises(0x411), f.fab.raises(0x413)), (1, 0));
    drive(&mut f, &mut p, 0, false);
    assert_eq!((f.fab.raises(0x411), f.fab.raises(0x413)), (1, 1));
    drive(&mut f, &mut p, 2, true);
    assert_eq!((f.fab.raises(0x411), f.fab.raises(0x413)), (2, 1));
    assert_eq!(f.fab.log.len(), 3);
}

/// The selectors' candidates against the firmware's own table of them (the same in every build read): eight rows of
/// sixteen pins.
#[test]
fn the_candidates_are_the_firmwares_table() {
    #[rustfmt::skip]
    const TABLE: [[u32; 16]; LINES] = [
        [ 0,  1,  2,  3,  4,  5,  6,  7,  8,  9, 10, 11, 12, 13, 14, 15],
        [ 4,  5,  6,  7,  8,  9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19],
        [ 8,  9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23],
        [12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27],
        [16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31],
        [20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33,  0,  1],
        [24, 25, 26, 27, 28, 29, 30, 31, 32, 33,  0,  1,  2,  3,  4,  5],
        [28, 29, 30, 31, 32, 33,  0,  1,  2,  3,  4,  5,  6,  7,  8,  9],
    ];
    let mut f = bench("genio-lines-table");
    let mut p = Pup::new();
    for (line, row) in TABLE.iter().enumerate() {
        for (slot, pin) in (0u16..).zip(row) {
            assert_eq!(pup::route(line, slot), *pin, "line {line}, selector {slot}");
            // through the registers: four lines to a selector register, 4 bits a line
            let (off, shift) = if line < 4 {
                (pup::PISR1, 4 * line)
            } else {
                (pup::PISR2, 4 * (line - 4))
            };
            pup_wr(&mut f, &mut p, off, u32::from(slot) << shift);
            assert_eq!(p.line_pin(line), Some(*pin), "line {line}, selector {slot}");
        }
    }
    assert_eq!(p.line_pin(LINES), None);
}

/// The 2300's six keys on GenIO pins, as its 8.11 sets their lines: each press raises its line's own source once, and a
/// release none, since its mode takes the fall alone.
#[test]
fn six_keys_on_pins_raise_when_they_fall() {
    let mut f = bench("genio-lines-fall");
    let mut p = Pup::new();
    p.wire_lines(fixture::wiring::GENIO_LINES);
    // the engine chapter's keyboard table: #, *, Up, 0, 1 and the left soft key on lines 2 to 7
    let keys = [(2, 20), (3, 21), (4, 25), (5, 1), (6, 27), (7, 28)];
    for (_, pin) in keys {
        drive(&mut f, &mut p, pin, true);
    }
    // 8.11's writes
    pup_wr(&mut f, &mut p, pup::PISR1, 0x9C00);
    pup_wr(&mut f, &mut p, pup::PISR2, 0x03F9);
    pup_wr(&mut f, &mut p, pup::ESR, 0x0555);
    for (line, pin) in keys {
        assert_eq!(p.line_pin(line), Some(pin), "line {line}");
        assert_eq!(p.line_mode(line), Some(MODE_FALL), "line {line}");
        let source = 0x418 - line as u16;
        drive(&mut f, &mut p, pin, false);
        assert_eq!(f.fab.raises(source), 1, "line {line}: the press");
        drive(&mut f, &mut p, pin, true);
        assert_eq!(f.fab.raises(source), 1, "line {line}: the release");
    }
    assert_eq!(f.fab.log.len(), 6);
}

/// Mode 0 raises on the rise alone, and only where the node says so ([`Pup::wire_rise`]).
#[test]
fn mode_0_raises_on_the_rise_where_the_node_says_so() {
    let mut f = bench("genio-lines-rise");
    let mut p = Pup::new();
    p.wire_lines(fixture::wiring::GENIO_LINES);
    p.wire_rise();
    pup_wr(&mut f, &mut p, pup::PISR2, 0x00E0);
    assert_eq!((p.line_pin(5), p.line_mode(5)), (Some(0), Some(MODE_RISE)));
    for n in 1..=2 {
        drive(&mut f, &mut p, 0, true);
        assert_eq!(f.fab.raises(0x413), n);
        drive(&mut f, &mut p, 0, false);
    }
    assert_eq!(f.fab.log.len(), 2);
}

/// A line routed to another pin, a mode not read, lines 0 and 1, an unwired block, a pin no line watches: no raise. The
/// model raises only in the modes that were measured.
#[test]
fn what_was_not_read_raises_nothing() {
    let mut f = bench("genio-lines-3");
    let mut p = Pup::new();
    p.wire_lines(fixture::wiring::GENIO_LINES);
    drive(&mut f, &mut p, 0, true);
    // line 5 on selector 13: GenIO 33
    pup_wr(&mut f, &mut p, pup::PISR2, 0x00D0);
    pup_wr(&mut f, &mut p, pup::ESR, 0x0080);
    assert_eq!(p.line_pin(5), Some(33));
    drive(&mut f, &mut p, 0, false);
    assert_eq!(f.fab.log.len(), 0);
    // routed, but in modes 0 and 3
    drive(&mut f, &mut p, 0, true);
    pup_wr(&mut f, &mut p, pup::PISR2, 0x00E0);
    for mode in [0u32, 3] {
        pup_wr(&mut f, &mut p, pup::ESR, mode << 6);
        drive(&mut f, &mut p, 0, false);
        drive(&mut f, &mut p, 0, true);
    }
    assert_eq!(f.fab.log.len(), 0);
    // lines 0 and 1 have no mode read
    assert_eq!((p.line_mode(0), p.line_mode(1)), (None, None));
    assert_eq!(p.line_mode(LINES), None);
    // a pin the board does not drive is no key's; another pin moves with no line on it
    pup_wr(&mut f, &mut p, pup::ESR, 0x0080);
    drive(&mut f, &mut p, 3, true);
    drive(&mut f, &mut p, 3, false);
    assert_eq!(f.fab.log.len(), 0);
    // an unwired block raises nothing
    let mut q = Pup::new();
    pup_wr(&mut f, &mut q, pup::PISR2, 0x00E0);
    pup_wr(&mut f, &mut q, pup::ESR, 0x0080);
    drive(&mut f, &mut q, 0, true);
    drive(&mut f, &mut q, 0, false);
    assert_eq!(f.fab.log.len(), 0);
    // the routing and the modes are latches the section keeps, and a twin raises as the original does
    let mut twin = Pup::new();
    twin.wire_lines(fixture::wiring::GENIO_LINES);
    let _ = round_trip("upp.pup", &mut p, &mut twin);
    drive(&mut f, &mut twin, 0, true);
    drive(&mut f, &mut twin, 0, false);
    assert_eq!(
        f.fab.raises(0x413),
        1,
        "the twin's pin high as the original's: its fall alone"
    );
}

/// Lines 0 and 1, whose mode is unknown, raise on either edge on a node that says so: the 7610's Bluetooth driver routes
/// line 1 to GenIO 10 (selector 6) and writes no mode for it.
#[test]
fn the_low_lines_raise_on_either_edge_where_the_node_says_so() {
    for told in [false, true] {
        let mut f = bench("genio-low-lines");
        let mut p = Pup::new();
        p.wire_lines(fixture::wiring::GENIO_LINES);
        if told {
            p.wire_low_edges();
        }
        pup_wr(&mut f, &mut p, pup::PISR1, 0x0060);
        assert_eq!((p.line_pin(1), p.line_mode(1)), (Some(10), None));
        for (level, raises) in [(true, 1), (true, 1), (false, 2), (true, 3)] {
            drive(&mut f, &mut p, 10, level);
            assert_eq!(f.fab.raises(0x417), if told { raises } else { 0 });
        }
    }
}

struct T {
    f: Bench,
    uif: Uif,
}

fn new_uif() -> Uif {
    Uif::new(&UifConfig {
        cbus: CbusConfig {
            cb: fixture::wiring::CB_CBUS,
            inst_id: 0,
            bit_ticks: 4,
            form: CbusForm::Upp,
        },
        kbd_irq: fixture::wiring::UIF_KBD,
        cam_irq: fixture::wiring::UIF_CAM,
    })
    .expect("a bit period")
}

impl T {
    fn new() -> T {
        let mut f = bench("uif-lines");
        cbus::Cbus::register(&mut f.cx.sched, fixture::wiring::CB_CBUS).expect("the barrier registers");
        T { f, uif: new_uif() }
    }
    fn rd(&mut self, off: u32) -> u32 {
        let uif = &mut self.uif;
        let mut ports = UifPorts::none();
        self.f.rd_with(off, 2, |a, fx| uif.read_with(a, fx, &mut ports))
    }
    fn wr(&mut self, off: u32, v: u32) {
        let uif = &mut self.uif;
        let mut ports = UifPorts::none();
        self.f
            .wr_with(off, 2, v, |a, v, fx| uif.write_with(a, v, fx, &mut ports));
    }
    fn ground(&mut self, port: u32, bit: u32, down: bool) {
        self.uif.ground(&mut self.f.cx.fx, port, bit, down);
        self.f.cx.drain(&mut self.f.fab);
    }
    /// The keypad idle as the 6220's firmware leaves it, with port 1 bit 5 and port 0 bit 0 (the lines Left and Right
    /// ground) inputs whose falls latch and interrupt.
    fn idle_with_lines(&mut self) {
        self.wr(uif::P0DDR, 0x001E | 0x0100);
        self.wr(uif::P0DR, 0x00E0);
        self.wr(uif::P0IER, 0x0100);
        self.wr(uif::P0IMR, 0x0001);
        self.wr(uif::P1DDR, 0x3F00);
        self.wr(uif::P1PUCR, 0x003F);
        self.wr(uif::P1IER, 0x3F00);
        self.wr(uif::P1IMR, 0x003F);
    }
}

/// Left grounds port 1 bit 5 and Right port 0 bit 0: held, the line reads low whatever the other port drives, its fall
/// latches and raises 0x40D once; released, it reads high again.
#[test]
fn a_key_on_one_port_line() {
    let mut t = T::new();
    // without the lines a board gives, a grounding is nothing
    t.idle_with_lines();
    t.ground(1, 5, true);
    assert_eq!(t.rd(uif::P1DR) & 0x20, 0x20);
    assert!(t.uif.lines().is_none());
    t.uif.attach_lines();
    assert_eq!(t.uif.lines(), Some(&UifLines::default()));
    // Left
    assert_eq!(t.rd(uif::P1DR) & 0x3F, 0x3F);
    t.ground(1, 5, true);
    assert_eq!(t.rd(uif::P1DR) & 0x3F, 0x1F);
    assert_eq!(t.rd(uif::P1ISR) & 0x20, 0x20);
    assert_eq!(t.f.fab.raises(fixture::wiring::UIF_KBD.0), 1);
    t.uif.kbd_ack();
    t.ground(1, 5, false);
    assert_eq!(t.rd(uif::P1DR) & 0x3F, 0x3F);
    assert_eq!(
        t.f.fab.raises(fixture::wiring::UIF_KBD.0),
        1,
        "a release raises nothing"
    );
    // Right: port 0 bit 0, an input while the other columns drive
    t.ground(0, 0, true);
    assert_eq!(t.rd(uif::P0DR) & 0x01, 0);
    assert_eq!(t.rd(uif::P0ISR) & 0x01, 0x01);
    assert_eq!(t.f.fab.raises(fixture::wiring::UIF_KBD.0), 2);
    // an output line a key grounds reads its latch
    t.wr(uif::P0DDR, 0x0001);
    t.wr(uif::P0DR, 0x00E1);
    assert_eq!(t.rd(uif::P0DR) & 0x01, 0x01);
    t.wr(uif::P0DDR, 0x0100);
    assert_eq!(t.rd(uif::P0DR) & 0x01, 0);
    t.ground(0, 0, false);
    assert_eq!(t.uif.lines().map(|l| l.n_events), Some(4));
    // past the ports: nothing
    t.ground(2, 0, true);
    t.ground(1, 8, true);
    assert_eq!(t.uif.lines().map(|l| (l.held, l.n_events)), Some(([0, 0], 4)));
}

/// The held lines are their own section; `upp.uif` saves the same bytes with them or without, and a twin restored from
/// both reads the line held.
#[test]
fn the_held_lines_are_a_section_of_their_own() {
    let mut t = T::new();
    t.idle_with_lines();
    let mut bare = new_uif();
    let before = ngfxe_emu_state::save("upp.uif", &mut t.uif).expect("the save");
    t.uif.attach_lines();
    assert_eq!(ngfxe_emu_state::save("upp.uif", &mut t.uif).expect("the save"), before);
    t.ground(1, 5, true);
    // the twin: both sections
    let mut twin = new_uif();
    twin.attach_lines();
    let _ = round_trip_bytes("upp.uif", &mut t.uif, &mut twin);
    let held = t.uif.lines_mut().expect("the lines");
    let mut twin_lines = UifLines::default();
    let s = round_trip("upp.uif.lines", held, &mut twin_lines);
    assert_eq!(s.len(), 2 + 8);
    *twin.lines_mut().expect("the twin's lines") = twin_lines;
    t.uif = twin;
    assert_eq!(t.rd(uif::P1DR) & 0x20, 0);
    assert_eq!(uif::LINES_SECTION.name, "uif");
    assert_eq!(uif::LINES_SECTION.sub, "lines");
    assert_eq!(uif::LINES_SECTION.version, uif::LINES_STATE_VERSION);
    // a block never given the lines saves the same length
    assert_eq!(
        ngfxe_emu_state::save("upp.uif", &mut bare).expect("the save").len(),
        before.len()
    );
}

/// The keyboard's acknowledge clears the ports' matrix lines 0–4, so a fall on port 1's line 5 stays latched and
/// re-raises the interrupt when the handler restores the masks. With line 5 named to the acknowledge
/// ([`Uif::set_ack_lines`]) it clears: the restore raises nothing, and the next press raises again.
#[test]
fn an_acknowledge_clears_the_lines_it_names() {
    let mut t = T::new();
    t.idle_with_lines();
    t.uif.attach_lines();
    let raises = |t: &T| t.f.fab.raises(fixture::wiring::UIF_KBD.0);
    // the matrix's lines only: the latch stays, and a restore of the masks raises it again
    t.ground(1, 5, true);
    assert_eq!(raises(&t), 1);
    t.uif.kbd_ack();
    assert_eq!(t.rd(uif::P1ISR) & 0x20, 0x20, "line 5 is no matrix line");
    t.ground(1, 5, false);
    t.wr(uif::P1IMR, 0x3F00);
    t.wr(uif::P1IMR, 0x003F);
    t.f.cx.drain(&mut t.f.fab);
    assert_eq!(raises(&t), 2, "the stale latch, raised at the restore");
    // line 5 named: cleared, the restore quiet, the next press raising once
    t.uif.set_ack_lines([0x1F, 0x3F]);
    t.uif.kbd_ack();
    assert_eq!(t.rd(uif::P1ISR) & 0x3F, 0);
    t.wr(uif::P1IMR, 0x3F00);
    t.wr(uif::P1IMR, 0x003F);
    t.f.cx.drain(&mut t.f.fab);
    assert_eq!(raises(&t), 2, "nothing latched");
    t.ground(1, 5, true);
    assert_eq!(raises(&t), 3);
    assert_eq!(uif::KBD_ACK_LINES, 0x1F, "the UPP's acknowledge: the matrix's lines");
}

/// A set IER bit selects the line's rising edge ([`Uif::latch_rises_on_ier`]): a press's fall raises the interrupt;
/// once the handler sets the line's IER bit, the release's rise latches and raises it again; with the bit cleared the
/// next press does. A block not told so, or a line not named, latches no edge where its bit is set.
#[test]
fn a_set_edge_bit_latches_the_release_where_the_node_says_so() {
    for rises in [false, true] {
        let mut t = T::new();
        t.idle_with_lines();
        t.uif.attach_lines();
        t.uif.set_ack_lines([0x1F, 0x3F]);
        if rises {
            // port 1's line 5 named; port 0's line 0 not
            t.uif.latch_rises_on_ier([0x00, 0x20]);
        }
        let raises = |t: &T| t.f.fab.raises(fixture::wiring::UIF_KBD.0);
        t.ground(1, 5, true);
        assert_eq!(raises(&t), 1, "the press");
        // the handler: the line to its release, the acknowledge clearing its latch
        t.wr(uif::P1IER, 0x0020);
        t.uif.kbd_ack();
        t.ground(1, 5, false);
        assert_eq!(raises(&t), if rises { 2 } else { 1 }, "the release, rises {rises}");
        assert_eq!(t.rd(uif::P1ISR) & 0x20, if rises { 0x20 } else { 0 });
        // back to the press
        t.wr(uif::P1IER, 0x2000);
        t.uif.kbd_ack();
        t.ground(1, 5, true);
        assert_eq!(raises(&t), if rises { 3 } else { 2 }, "the next press, rises {rises}");
        // port 0's line 0, not named: its release with its bit set latches nothing either way
        t.uif.kbd_ack();
        let before = raises(&t);
        t.ground(0, 0, true);
        assert_eq!(raises(&t), before + 1, "line 0's press");
        t.wr(uif::P0IER, 0x0001);
        t.uif.kbd_ack();
        t.ground(0, 0, false);
        assert_eq!(raises(&t), before + 1, "line 0's release, not named");
        assert_eq!(t.rd(uif::P0ISR) & 0x01, 0);
    }
}
