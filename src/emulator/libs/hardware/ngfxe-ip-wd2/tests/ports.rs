// SPDX-License-Identifier: MPL-2.0

//! The display port through a test double of the panel, the camera port's pictures, and the card port, a store.

use ngfxe_device_bench::Bench;
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::Effects;
use ngfxe_emu_core::NetId;
use ngfxe_ip_wd2::ccp::{self, Ccp};
use ngfxe_ip_wd2::dif::{self, DRAINED, Dif, DifPorts, FIFO, INIT1, INIT2};
use ngfxe_ip_wd2::mmc::{self, Mmc};

/// A test double of the panel: the words it was given with their set-up, and the answers it reads back.
#[derive(Default)]
struct Panel {
    words: Vec<(u32, u32)>,
    answers: Vec<u32>,
}

impl DifPorts for Panel {
    fn on_word(&mut self, init1: u32, word: u32, _: &mut Effects) {
        self.words.push((init1, word));
    }
    fn read_word(&mut self, _: u32, _: &Effects) -> Option<u32> {
        if self.answers.is_empty() {
            None
        } else {
            Some(self.answers.remove(0))
        }
    }
}

fn wr(b: &mut Bench, d: &mut Dif, p: &mut Panel, off: u32, v: u32) {
    b.wr_with(off, 4, v, |a, v, fx| d.write_with(a, v, fx, p));
}

fn rd(b: &mut Bench, d: &mut Dif, p: &mut Panel, off: u32) -> u32 {
    b.rd_with(off, 4, |a, fx| d.read_with(a, fx, p))
}

#[test]
fn a_transfer_reaches_the_panel_and_drains() {
    let mut b = Bench::new("wd2");
    let mut d = Dif::new();
    let mut p = Panel::default();
    // the port's start
    wr(&mut b, &mut d, &mut p, INIT2, 2);
    wr(&mut b, &mut d, &mut p, INIT2, 1);
    // a transfer: the set-up, sixteen words, the drained bit the driver waits on
    let setup = (16 - 1) << 14;
    wr(&mut b, &mut d, &mut p, INIT1, setup);
    for k in 0..16u32 {
        wr(&mut b, &mut d, &mut p, FIFO, 0x0101_0101 * k);
    }
    assert_eq!(rd(&mut b, &mut d, &mut p, INIT2) & DRAINED, DRAINED);
    assert_eq!(rd(&mut b, &mut d, &mut p, INIT2), 1 | DRAINED, "the latch, drained");
    assert_eq!(p.words.len(), 16);
    assert_eq!(p.words[3], (setup, 0x0303_0303));
    assert_eq!(rd(&mut b, &mut d, &mut p, INIT1), setup);
    // a read of the panel: its answers, then 0
    p.answers = vec![0x52, 0x1F];
    assert_eq!(rd(&mut b, &mut d, &mut p, FIFO), 0x52);
    assert_eq!(rd(&mut b, &mut d, &mut p, FIFO), 0x1F);
    assert_eq!(rd(&mut b, &mut d, &mut p, FIFO), 0);
    assert_eq!((d.n_words, d.n_reads), (16, 3));
    // alone, the port drains every word into nothing
    b.wr32(&mut d, FIFO, 7);
    assert_eq!(b.rd32(&mut d, INIT2) & DRAINED, DRAINED);
    assert_eq!(
        d.peek(FIFO, ngfxe_emu_core::Width::W32),
        None,
        "a FIFO read would ask the panel"
    );
    assert_eq!((dif::BASE, dif::SPAN), (0x0C3C_B000, 0x0C));
}

/// The port as the driver starts it, with no picture coming in: its latches, `+0x3C`'s strobe, an empty FIFO, and bits
/// 12–11 of the status saying so.
#[test]
fn the_camera_port_starts_with_no_picture() {
    let mut b = Bench::new("wd2");
    let mut c = Ccp::new();
    for (off, v) in [
        (ccp::BUSCLKENR, 1),
        (ccp::LNR, 0x78),
        (ccp::CLR, 0x20),
        (ccp::LSCLR, 0xFF00_0000),
        (ccp::FECLR, 0xFF00_0003),
    ] {
        b.wr32(&mut c, off, v);
        assert_eq!(b.rd32(&mut c, off), v);
    }
    assert!(c.clocked());
    let r = b.rd32(&mut c, ccp::R3C);
    b.wr32(&mut c, ccp::R3C, r | 1);
    assert_eq!(b.rd32(&mut c, ccp::R3C), 1);
    b.wr32(&mut c, ccp::R3C, r);
    b.wr32(&mut c, ccp::STATUSMASKR, 0x3FF);
    let m = b.rd32(&mut c, ccp::STATUSMASKR);
    b.wr32(&mut c, ccp::STATUSMASKR, m & !8);
    assert_eq!(
        (
            b.rd32(&mut c, ccp::STATUSR),
            b.rd32(&mut c, ccp::FIFODATAR),
            b.rd32(&mut c, ccp::STATUSMASKR)
        ),
        (ccp::BETWEEN, 0, 0x3F7)
    );
    assert_eq!((ccp::BASE, ccp::SPAN), (0x0C3C_A000, 0x40));
}

/// A picture's end is an event a read clears; the port's line is high while it waits unmasked, and the driver's handler
/// drops it by masking everything or by reading the status.
#[test]
fn a_picture_s_end_holds_the_line_while_it_waits_unmasked() {
    let mut b = Bench::new("wd2");
    let mut c = Ccp::new();
    b.wr32(&mut c, ccp::STATUSMASKR, 0x3FF);
    c.frame_start();
    assert_eq!(b.rd32(&mut c, ccp::STATUSR), ccp::FRAME_START, "a picture coming in");
    c.frame_end();
    assert!(!c.asserted(), "masked");
    b.wr32(&mut c, ccp::STATUSMASKR, 0x3F7);
    assert!(c.asserted(), "one that waits, once it is unmasked");
    assert_eq!(b.rd32(&mut c, ccp::STATUSR), ccp::BETWEEN | ccp::FRAME_END);
    assert!(!c.asserted(), "the read cleared it");
    assert_eq!(b.rd32(&mut c, ccp::STATUSR), ccp::BETWEEN);
    // the next one, masked away first
    c.frame_start();
    assert!(!c.asserted());
    c.frame_end();
    assert!(c.asserted());
    b.wr32(&mut c, ccp::STATUSMASKR, 0x3FF);
    assert!(!c.asserted());
    assert_eq!(c.n_frames, 2);
}

/// The 7610's driver unmasks a picture's start with its end: each holds the line until a read of the status clears it.
#[test]
fn the_7610_s_driver_hears_a_picture_s_start_and_its_end() {
    let mut b = Bench::new("wd2");
    let mut c = Ccp::new();
    b.wr32(&mut c, ccp::BUSCLKENR, 1);
    b.wr32(&mut c, ccp::STATUSMASKR, 0xFFE7);
    c.frame_start();
    assert!(c.asserted(), "a picture's start");
    assert_eq!(b.rd32(&mut c, ccp::STATUSR), ccp::FRAME_START);
    assert!(!c.asserted(), "the read cleared it");
    c.frame_end();
    assert!(c.asserted(), "its end");
    assert_eq!(b.rd32(&mut c, ccp::STATUSR), ccp::BETWEEN | ccp::FRAME_END);
    assert!(!c.asserted());
    assert_eq!(b.rd32(&mut c, ccp::STATUSR), ccp::BETWEEN, "nothing left");
}

/// An empty slot: a command's start bit falls as it is written, `STATUS` says no card answered, and the data's and the
/// response's interrupts are raised, in that order, at once; a write without the bit starts nothing.
#[test]
fn a_command_on_the_empty_slot_ends_at_once_with_no_response() {
    const RESPONSE: u16 = 0x48;
    const DATA: u16 = 0x46;
    let mut b = Bench::new("wd2");
    let mut m = Mmc {
        nets: mmc::MmcNets {
            response: Some(NetId(RESPONSE)),
            data: Some(NetId(DATA)),
            word: None,
        },
        ..Mmc::new()
    };
    b.wr32(&mut m, mmc::COMMAND, 1);
    b.wr32(&mut m, mmc::ARGUMENT, 0x1234);
    b.wr32(&mut m, mmc::CONTROL, 0x10);
    assert_eq!(
        (b.rd32(&mut m, mmc::STATUS), b.fab.raised().len()),
        (0, 0),
        "no start bit, no command"
    );
    b.wr32(&mut m, mmc::CONTROL, 0x10 | mmc::CONTROL_START);
    assert_eq!(
        b.rd32(&mut m, mmc::CONTROL),
        0x10,
        "the bit the driver waits on has fallen"
    );
    assert_eq!(b.rd32(&mut m, mmc::STATUS), mmc::STATUS_NO_RESPONSE);
    assert_ne!(mmc::STATUS_NO_RESPONSE & 0x6E3, 0, "a bit of the driver's error mask");
    assert_eq!(
        mmc::STATUS_NO_RESPONSE,
        1 << 6,
        "no response in time, not bit 7's no data in time"
    );
    assert_eq!(b.fab.raised(), [DATA, RESPONSE]);
}

#[test]
fn the_card_port_is_a_store() {
    let mut b = Bench::new("wd2");
    let mut m = Mmc::new();
    for off in (0..mmc::SPAN).step_by(4) {
        b.wr32(&mut m, off, 0x1000 + off);
    }
    for off in (0..mmc::SPAN).step_by(4) {
        assert_eq!(b.rd32(&mut m, off), 0x1000 + off);
    }
    assert_eq!(m.n_wr, [1; mmc::NREGS]);
    let bytes = ngfxe_emu_state::save("mmc", &mut m).expect("saved");
    let mut twin = Mmc::new();
    ngfxe_emu_state::load("mmc", &mut twin, &bytes).expect("restored");
    assert_eq!(twin, m);
    assert_eq!((mmc::BASE, mmc::SPAN), (0x0C3C_8000, 0x28));
}
