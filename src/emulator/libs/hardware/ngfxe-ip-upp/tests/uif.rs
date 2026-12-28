// SPDX-License-Identifier: MPL-2.0

//! The UIF block and the PUP GenIO banks against the firmware's recorded values, driven as the firmware drives them.
//!
//! The link carries a stand-in for the LDS172 panel: no dummy byte, a repeated read re-delivers the last answer, a
//! command clears the queue, ID1/ID2/ID3 = 0x45/0x40/0x03, and a RAMWR decoder for 12-bit pixels. The panel's own
//! tests are in its crate.

mod support;

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_core::{AccessAttrs, Effects, NetId};
use ngfxe_ip_upp::fixture;
use ngfxe_ip_upp::pup::accline::{self, AccLine, AccLinePort};
use ngfxe_ip_upp::pup::{self, Pup, PupPorts};
use ngfxe_ip_upp::uif::cbus::{self, CbusConfig, CbusForm};
use ngfxe_ip_upp::uif::{self, CameraPort, PanelLink, Uif, UifConfig, UifPorts};
use support::bench;

const SLPOUT: u8 = 0x11;
const NORON: u8 = 0x13;
const CASET: u8 = 0x2A;
const PASET: u8 = 0x2B;
const RAMWR: u8 = 0x2C;
const COLMOD: u8 = 0x3A;
const RDDID1: u8 = 0xDA;
const RDDID2: u8 = 0xDB;
const RDDID3: u8 = 0xDC;

/// The LDS172 stand-in.
#[derive(Default)]
struct Panel {
    rd_q: Vec<u8>,
    rd_open: bool,
    rd_last: u8,
    cur: u8,
    params: Vec<u8>,
    col0: u8,
    page0: u8,
    pix_bytes: Vec<u8>,
    n_unknown_cmds: u64,
}

impl Panel {
    /// The RAMWR stream as 12-bit pixels, from the CASET/PASET window's first cell.
    fn pixels(&self) -> Vec<u16> {
        self.pix_bytes
            .chunks(3)
            .flat_map(|c| {
                let (b0, b1, b2) = (
                    u16::from(c[0]),
                    u16::from(*c.get(1).unwrap_or(&0)),
                    u16::from(*c.get(2).unwrap_or(&0)),
                );
                [(b0 << 4) | (b1 >> 4), ((b1 & 0xF) << 8) | b2]
            })
            .collect()
    }
}

impl PanelLink for Panel {
    fn write(&mut self, dc_data: bool, byte: u8, _: &mut Effects) {
        if !dc_data {
            // A new command ends the previous parameter run and starts a new read sequence.
            self.rd_q.clear();
            self.rd_open = false;
            self.cur = byte;
            self.params.clear();
            let answer = match byte {
                RDDID1 => Some(0x45),
                RDDID2 => Some(0x40),
                RDDID3 => Some(0x03),
                SLPOUT | NORON | CASET | PASET | RAMWR | COLMOD => None,
                _ => {
                    self.n_unknown_cmds += 1;
                    None
                }
            };
            if let Some(v) = answer {
                self.rd_q.push(v);
                self.rd_open = true;
                self.rd_last = v;
            }
            if byte == RAMWR {
                self.pix_bytes.clear();
            }
            return;
        }
        match self.cur {
            RAMWR => self.pix_bytes.push(byte),
            CASET if self.params.is_empty() => self.col0 = byte,
            PASET if self.params.is_empty() => self.page0 = byte,
            _ => {}
        }
        self.params.push(byte);
    }
    fn read(&mut self, _: &mut Effects) -> Option<u8> {
        if !self.rd_q.is_empty() {
            return Some(self.rd_q.remove(0));
        }
        self.rd_open.then_some(self.rd_last)
    }
    fn peek(&self) -> Option<u8> {
        self.rd_q.first().copied().or(self.rd_open.then_some(self.rd_last))
    }
}

/// A fake camera: records what the UIF tells it and hands out a fixed transfer, one byte per request.
#[derive(Default)]
struct FakeCam {
    cmd: Vec<u8>,
    starts: u32,
    aborts: u32,
    data: [u8; 4],
    pos: usize,
    len: usize,
    attn: bool,
}

impl CameraPort for FakeCam {
    fn command(&mut self, _: u64, byte: u8) {
        self.cmd.push(byte);
    }
    fn xfer_start(&mut self, _: u64) {
        self.starts += 1;
        self.pos = 0;
        self.len = 4;
    }
    fn xfer_abort(&mut self, _: u64) {
        self.aborts += 1;
        self.len = 0;
    }
    fn tx(&mut self, _: u64) -> Option<(u8, bool)> {
        if self.pos >= self.len {
            return None;
        }
        let b = self.data[self.pos];
        self.pos += 1;
        Some((b, self.pos == self.len))
    }
    fn attention(&mut self, _: u64) -> bool {
        core::mem::take(&mut self.attn)
    }
    /// No due time: 0, ask every step.
    fn attention_due(&self) -> u64 {
        0
    }
    fn tx_due(&self) -> u64 {
        0
    }
}

struct T {
    f: Bench,
    uif: Uif,
    lcd: Panel,
    cam: FakeCam,
    lcd_on: bool,
    cam_on: bool,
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

fn setup() -> T {
    let mut f = bench("uif");
    cbus::Cbus::register(&mut f.cx.sched, fixture::wiring::CB_CBUS).expect("the barrier registers");
    T {
        f,
        uif: new_uif(),
        lcd: Panel::default(),
        cam: FakeCam::default(),
        lcd_on: true,
        cam_on: false,
    }
}

impl T {
    fn rd(&mut self, off: u32) -> u32 {
        let (uif, lcd, cam) = (&mut self.uif, &mut self.lcd, &mut self.cam);
        let mut ports = UifPorts {
            lcd: self.lcd_on.then_some(lcd),
            cam: self.cam_on.then_some(cam),
        };
        self.f.rd_with(off, 2, |a, fx| uif.read_with(a, fx, &mut ports))
    }
    fn wr(&mut self, off: u32, v: u32) {
        let (uif, lcd, cam) = (&mut self.uif, &mut self.lcd, &mut self.cam);
        let mut ports = UifPorts {
            lcd: self.lcd_on.then_some(lcd),
            cam: self.cam_on.then_some(cam),
        };
        self.f
            .wr_with(off, 2, v, |a, v, fx| uif.write_with(a, v, fx, &mut ports));
    }
    /// lcd_write_cmd, as the firmware has it: poll, then act; false where the firmware would have given up.
    fn fw_cmd(&mut self, op: u8) -> bool {
        let mut n = 0;
        while n <= 100 && self.rd(uif::UISTR) & 1 == 0 {
            n += 1;
        }
        n = 0;
        while n <= 100 && self.rd(uif::UISTR) & 2 == 0 {
            n += 1;
        }
        if n > 100 {
            return false;
        }
        self.wr(uif::LCDCR, u32::from(op));
        true
    }
    /// lcd_read_byte: poll bit 2, then read UIFCAMRDR.
    fn fw_read(&mut self) -> Option<u8> {
        let mut n = 0;
        while n <= 100 && self.rd(uif::UISTR) & 4 == 0 {
            n += 1;
        }
        if n > 100 {
            return None;
        }
        Some(self.rd(uif::CAMRDR) as u8)
    }
    fn key(&mut self, col: u32, row: u32, down: bool) {
        self.uif.key(&mut self.f.cx.fx, col, row, down);
        self.f.cx.drain(&mut self.f.fab);
    }
    /// The firmware's idle keypad state.
    fn kbd_idle(&mut self) {
        self.wr(uif::P0DDR, 0x001F);
        self.wr(uif::P0DR, 0x00E0);
        self.wr(uif::P1DDR, 0x1F00);
        self.wr(uif::P1PUCR, 0x001F);
        self.wr(uif::P1IER, 0x1F00);
        self.wr(uif::P1IMR, 0x001F);
    }
    /// The firmware scan (04.08 0x013723DE), reduced: the scan code c*5 + r + 1 of the first key, or 0.
    fn fw_scan(&mut self) -> u32 {
        self.wr(uif::P0PUCR, 0x001F);
        for c in 0..5u32 {
            self.wr(uif::P0DDR, 0x1F00);
            self.wr(uif::P0DDR, 1 << c);
            self.wr(uif::P0DR, u32::from(!(1u16 << c)));
            let rows = self.rd(uif::P1DR) & 0x1F;
            self.wr(uif::P0DDR, (1 << c) << 8);
            if rows == 0x1F {
                continue;
            }
            for r in 0..5u32 {
                self.wr(uif::P1DDR, 1 << r);
                self.wr(uif::P1DR, u32::from(!(1u16 << r)));
                let cols = self.rd(uif::P0DR) & 0x1F;
                self.wr(uif::P1DR, 0x00FF);
                self.wr(uif::P1DDR, (1 << r) << 8);
                if rows & (1 << r) == 0 && cols & (1 << c) == 0 {
                    return c * 5 + r + 1;
                }
            }
        }
        0
    }
    /// The scan's epilogue, in the firmware's order: re-drive the columns, ack 0x40D, then unmask.
    fn fw_scan_epilogue(&mut self) {
        self.wr(uif::P0DDR, 0x001F);
        self.wr(uif::P0DR, 0x00E0);
        self.wr(uif::P0PUCR, 0x1F00);
        self.uif.kbd_ack();
        self.wr(uif::P1IMR, 0x001F);
    }
    fn raises(&self) -> usize {
        self.f.fab.log.len()
    }
}

#[test]
fn test_lcd_engine() {
    let mut t = setup();
    // Idle: both transmit-ready bits, nothing to read.
    assert_eq!(t.rd(uif::UISTR), 0x0003);
    // 04.08's probe: SLPOUT, UICR <- 0x1000, 0xDA, read, read.
    assert!(t.fw_cmd(SLPOUT));
    t.wr(uif::UICR, 0x1000);
    assert!(t.fw_cmd(RDDID1));
    assert_eq!(t.rd(uif::UISTR) & 4, 4);
    let _a = t.fw_read().expect("a byte");
    let b = t.fw_read().expect("a byte");
    assert_eq!(b, 0x45); // 04.08 compares this one
    t.wr(uif::UICR, 0x0010);
    // 06.34's probe: one read after each of 0xDA, 0xDB, 0xDC.
    assert!(t.fw_cmd(RDDID1));
    let i1 = t.fw_read().expect("a byte");
    assert!(t.fw_cmd(RDDID2));
    let _i2 = t.fw_read().expect("a byte");
    assert!(t.fw_cmd(RDDID3));
    let i3 = t.fw_read().expect("a byte");
    assert_eq!(i1, 0x45); // 06.34 compares this one
    assert_eq!(i3, 0x03);
    assert_eq!(t.uif.n_lcd_read_empty, 0);
    // A non-read command closes the read: bit 2 falls, and a read then gets the fault value and is counted.
    assert!(t.fw_cmd(NORON));
    assert_eq!(t.rd(uif::UISTR) & 4, 0);
    let _ = t.rd(uif::CAMRDR);
    assert_eq!(t.uif.n_lcd_read_empty, 1);
    // Pixels: CASET/PASET then RAMWR through UIFLCDTDR reach the panel.
    assert!(t.fw_cmd(COLMOD));
    t.wr(uif::LCDTDR, 0x03);
    assert!(t.fw_cmd(CASET));
    t.wr(uif::LCDTDR, 2);
    t.wr(uif::LCDTDR, 3);
    assert!(t.fw_cmd(PASET));
    t.wr(uif::LCDTDR, 2);
    t.wr(uif::LCDTDR, 2);
    assert!(t.fw_cmd(RAMWR));
    // two 12-bit pixels, 0xF00 and 0x0F0, packed in three bytes
    t.wr(uif::LCDTDR, 0xF0);
    t.wr(uif::LCDTDR, 0x00);
    t.wr(uif::LCDTDR, 0xF0);
    assert_eq!(
        (t.lcd.col0, t.lcd.page0),
        (2, 2),
        "the window the centred view's origin shows"
    );
    assert_eq!(t.lcd.pixels(), [0xF00, 0x0F0]);
    assert!(t.uif.n_lcd_data >= 7);
    assert_eq!(t.lcd.n_unknown_cmds, 0);
    // No panel fitted: the engine still takes bytes; a read-back is empty.
    t.lcd_on = false;
    assert!(t.fw_cmd(RDDID1));
    assert!(
        t.fw_read().is_none(),
        "no panel => bit 2 never rises => the firmware's read times out"
    );
}

#[test]
fn test_cbus_and_ports() {
    let mut t = setup();
    // CBUS: an idle master reads READY, from the master's table.
    assert_eq!(t.rd(cbus::CBAR) & u32::from(cbus::AR_READY), u32::from(cbus::AR_READY));
    let unk0 = t.f.cx.fx.counters().n_unknown_reads;
    // An input line reads 1 (pulled up); an output reads its latch.
    assert_eq!(t.rd(uif::P1DR), 0x00FF);
    t.wr(uif::P1DDR, 0x0021); // bits 0 and 5 output
    t.wr(uif::P1DR, 0x0000);
    assert_eq!(t.rd(uif::P1DR), 0x00DE);
    let v = t.rd(uif::P1DR);
    t.wr(uif::P1DR, v | 0x0020);
    assert_eq!(t.rd(uif::P1DR) & 0x21, 0x20);
    // pair registers: low byte sets, high byte clears, clear wins
    assert_eq!(t.rd(uif::P1DDR), 0xDE21);
    t.wr(uif::P1DDR, 0x0101); // set AND clear bit 0
    assert_eq!(t.rd(uif::P1DDR) & 0xFF, 0x20);
    // Every named offset answers; none of the above was an unknown access.
    assert_eq!(t.f.cx.fx.counters().n_unknown_reads, unk0);
    // +0x40, unnamed in Nokia's map, goes to the discovery hook.
    let _ = t.rd(0x40);
    assert_eq!(t.f.cx.fx.counters().n_unknown_reads, unk0 + 1);
}

#[test]
fn test_keypad() {
    let mut t = setup();
    t.kbd_idle();
    assert_eq!(t.rd(uif::P1DR) & 0x1F, 0x1F); // no key
    assert_eq!(t.raises(), 0);
    // '5' is (column 2, row 3) -> scan code 14 -> key id 0x35
    t.key(2, 3, true);
    assert_eq!(t.raises(), 1);
    assert_eq!(t.f.fab.raises(fixture::wiring::UIF_KBD.0), 1);
    assert_eq!(t.rd(uif::P1DR) & 0x1F, 0x17); // row 3 low
    assert_eq!(t.rd(uif::P1ISR) & 0x08, 0x08);
    // the ISR masks, acks (clearing the latches), scans, restores
    t.wr(uif::P1IMR, 0x1F00);
    t.uif.kbd_ack();
    assert_eq!(t.rd(uif::P1ISR), 0);
    assert_eq!(t.fw_scan(), 14);
    t.fw_scan_epilogue();
    assert_eq!(t.raises(), 1, "a held key must not re-raise after the scan");
    // release, then a second key is still seen: pair semantics hold
    t.key(2, 3, false);
    assert_eq!(t.rd(uif::P1DR) & 0x1F, 0x1F);
    t.key(1, 2, true); // '1'
    assert_eq!(t.raises(), 2);
    t.wr(uif::P1IMR, 0x1F00);
    t.uif.kbd_ack();
    assert_eq!(t.fw_scan(), 8);
    t.fw_scan_epilogue();
    t.key(1, 2, false);
    assert_eq!(t.uif.n_key_events, 4);
    // Seen and missed: both presses above were read down.
    assert_eq!(t.uif.n_keys_seen, 2);
    assert_eq!(t.uif.n_keys_missed, 0);
    // Negative: pressed and released with no read in between.
    t.key(4, 0, true);
    t.key(4, 0, false);
    assert_eq!(t.uif.n_keys_seen, 2);
    assert_eq!(t.uif.n_keys_missed, 1);
    // Negative: a read with the key's column not driven shows nothing ...
    t.wr(uif::P0DDR, 0x1F00); // all columns in
    t.key(2, 3, true);
    assert_eq!(t.rd(uif::P1DR) & 0x1F, 0x1F);
    assert_eq!(t.uif.n_keys_seen, 2);
    // ... and the scan that drives it does.
    assert_eq!(t.fw_scan(), 14);
    t.fw_scan_epilogue();
    assert_eq!(t.uif.n_keys_seen, 3);
    t.key(2, 3, false);
    assert_eq!(t.uif.n_keys_missed, 1);
}

/// The keypad's rows are the node's wiring: five by default, so a key on row 5 (port 1 line 5) joins nothing; six
/// where the node names them, so the same key pulls its row low and raises the keypad's interrupt; the block's section
/// is the same bytes either way.
#[test]
fn test_keypad_rows() {
    let mut t = setup();
    t.wr(uif::P1DDR, 0x3F00);
    t.wr(uif::P1PUCR, 0x003F);
    t.wr(uif::P1IER, 0x3F00);
    t.wr(uif::P1IMR, 0x003F);
    t.wr(uif::P0DDR, 0x001F);
    t.wr(uif::P0DR, 0x00E0);
    assert_eq!(t.uif.kbd_rows(), uif::KBD_ROWS);
    let before = ngfxe_emu_state::save(uif::SECTION.name, &mut t.uif).unwrap();
    t.key(2, 5, true);
    assert_eq!(
        (t.rd(uif::P1DR) & 0x3F, t.raises()),
        (0x3F, 0),
        "row 5 is no row of five"
    );
    t.key(2, 5, false);
    t.uif.set_kbd_rows(6);
    assert_eq!(ngfxe_emu_state::save(uif::SECTION.name, &mut t.uif).unwrap(), before);
    t.key(2, 5, true);
    assert_eq!(t.rd(uif::P1DR) & 0x3F, 0x1F, "row 5 low");
    assert_eq!(t.f.fab.raises(fixture::wiring::UIF_KBD.0), 1);
    t.key(2, 5, false);
    assert_eq!(t.rd(uif::P1DR) & 0x3F, 0x3F);
    t.uif.set_kbd_rows(99);
    assert_eq!(t.uif.kbd_rows(), uif::KBD_ROWS_MAX);
}

#[test]
fn test_dma_pulse() {
    let mut t = setup();
    t.f.cx.now = 1000;
    let now = t.f.cx.now;
    assert!(!t.uif.lcd_dreq_take(0, now));
    t.wr(uif::LCDTDR, 0x12);
    assert!(!t.uif.lcd_dreq_take(0, now)); // not yet
    t.f.cx.now += u64::from(uif::LCD_BYTE_TICKS);
    let now = t.f.cx.now;
    assert!(!t.uif.lcd_dreq_take(now, now)); // stale
    assert!(t.uif.lcd_dreq_take(999, now));
    assert!(!t.uif.lcd_dreq_take(999, now)); // consumed
}

/// The link observer: a CPU word less than a word-time after the one before is early; DMA words set the pace but
/// are never early; UISTR stays ready throughout.
#[test]
fn test_link_observer() {
    let mut t = setup();
    let w = u64::from(uif::LCD_BYTE_TICKS);
    let ready = u32::from(uif::UISTR_TX_READY0 | uif::UISTR_TX_READY1);
    t.f.cx.now = 1000;
    t.wr(uif::LCDCR, 0x2C); // first word: nothing to follow
    t.f.cx.now += w; // exactly a word later: on time
    t.wr(uif::LCDTDR, 0x11);
    assert_eq!(t.uif.n_tx_cpu, 2);
    assert_eq!(t.uif.n_tx_early, 0);
    assert_eq!(t.uif.tx_gap_min, w);
    t.f.cx.now += w - 1; // one tick too soon: early
    assert_eq!(t.rd(uif::UISTR) & ready, ready);
    t.wr(uif::LCDTDR, 0x22);
    assert_eq!(t.uif.n_tx_early, 1);
    assert_eq!(t.uif.n_tx_early_dma, 0);
    assert_eq!(t.uif.tx_gap_min, w - 1);
    // A DMA word, then a CPU word into its shift time: early, behind DMA.
    t.f.cx.now += 5 * w;
    t.f.attrs = AccessAttrs::DMA;
    t.wr(uif::LCDTDR, 0x33);
    t.f.attrs = AccessAttrs::CPU;
    assert_eq!(t.uif.n_tx_cpu, 3); // DMA words are not CPU words
    t.f.cx.now += 10;
    t.wr(uif::CAMCR, 0x1B); // a camera command shares the link
    assert_eq!(t.uif.n_tx_early, 2);
    assert_eq!(t.uif.n_tx_early_dma, 1);
    assert_eq!(t.uif.tx_gap_min, 10);
}

/// A pin observer: counts its calls and keeps the last pin and level.
#[derive(Default)]
struct PinObs {
    calls: u32,
    last_pin: u32,
    last_level: bool,
}

impl PupPorts for PinObs {
    fn on_pin(&mut self, pin: u32, level: bool, _: &mut Effects) {
        self.calls += 1;
        self.last_pin = pin;
        self.last_level = level;
    }
    fn on_pin_wiring(&mut self, _: u32, _: bool, _: &mut Pup, _: &mut Effects) {}
    fn rd_filter(&mut self, _: u32, _: u16, _: &Pup) -> Option<u16> {
        None
    }
}

fn pup_rd(f: &mut Bench, p: &mut Pup, o: &mut PinObs, off: u32) -> u32 {
    f.rd_with(off, 2, |a, fx| p.read_with(a, fx, o))
}

fn pup_wr(f: &mut Bench, p: &mut Pup, o: &mut PinObs, off: u32, v: u32) {
    f.wr_with(off, 2, v, |a, v, fx| p.write_with(a, v, fx, o));
}

#[test]
fn test_pup_genio() {
    let mut f = bench("devtest_pup");
    let mut p = Pup::new();
    let mut o = PinObs::default();
    // hw_io_set(4, 1): PUPGENIOPSR1 <- 1 << 4
    pup_wr(&mut f, &mut p, &mut o, 0x02, 0x0010);
    assert!(p.out(4));
    assert_eq!(o.calls, 1);
    assert_eq!(o.last_pin, 4);
    assert!(o.last_level);
    // the status register reads the latch: a save/restore keeps it high
    assert_eq!(pup_rd(&mut f, &mut p, &mut o, 0x0A) & 0x0010, 0x0010);
    // setting an already-set bit is not an edge
    pup_wr(&mut f, &mut p, &mut o, 0x02, 0x0010);
    assert_eq!(o.calls, 1);
    // hw_io_set(4, 0): PUPGENIOPCR1 <- 1 << 4
    pup_wr(&mut f, &mut p, &mut o, 0x04, 0x0010);
    assert!(!p.out(4));
    assert_eq!(o.calls, 2);
    assert!(!o.last_level);
    // bank 2 is GenIO 16..31 through PSR2/PCR2/PSTR2
    pup_wr(&mut f, &mut p, &mut o, 0x06, 0x8000);
    assert_eq!(o.last_pin, 31);
    assert_eq!(pup_rd(&mut f, &mut p, &mut o, 0x0C), 0x8000);
    // bank 3 is GenIO 32..33 through PSR3/PCR3/PSTR3
    pup_wr(&mut f, &mut p, &mut o, 0x2C, 0x0002);
    assert_eq!(o.last_pin, 33);
    assert_eq!(pup_rd(&mut f, &mut p, &mut o, 0x30), 0x0002);
    // a board-driven input overrides the latch on its own bit only
    p.set_input(12, true, true);
    assert!(p.level(12));
    assert_eq!(pup_rd(&mut f, &mut p, &mut o, 0x0A), 0x1000);
    p.set_input(12, false, false);
    assert_eq!(pup_rd(&mut f, &mut p, &mut o, 0x0A), 0x0000);
    // plain latches remember
    pup_wr(&mut f, &mut p, &mut o, 0x44, 0x1234);
    assert_eq!(pup_rd(&mut f, &mut p, &mut o, 0x44), 0x1234);
    let c = f.cx.fx.counters();
    assert_eq!(c.n_unknown_reads, 0);
    assert_eq!(c.n_unknown_writes, 0);
    assert_eq!(pup::PSR1, 0x02);
}

/// A clear register reads 0 in every bank: the DSP's `PUPGENIOPCR2 |= 0x0800` takes GenIO 27 down and leaves the bank's
/// other high pins as they are.
#[test]
fn test_pup_clear_reads_zero() {
    use ngfxe_emu_bus::Device;
    use pup::{PCR1, PCR2, PCR3, PSR1, PSR2, PSR3, PSTR2};
    let mut f = bench("devtest_pup_clear");
    let mut p = Pup::new();
    let mut o = PinObs::default();
    for (set, clear) in [(PSR1, PCR1), (PSR2, PCR2), (PSR3, PCR3)] {
        pup_wr(&mut f, &mut p, &mut o, set, 0x08A4);
        assert_eq!(pup_rd(&mut f, &mut p, &mut o, clear), 0, "+0x{clear:02X}");
        assert_eq!(p.peek(clear, ngfxe_emu_core::Width::W16), Some(0), "+0x{clear:02X}");
    }
    o.calls = 0;
    let v = pup_rd(&mut f, &mut p, &mut o, PCR2);
    pup_wr(&mut f, &mut p, &mut o, PCR2, v | 0x0800);
    assert_eq!((o.calls, o.last_pin, o.last_level), (1, 27, false));
    assert_eq!(pup_rd(&mut f, &mut p, &mut o, PSTR2), 0x00A4);
}

/// The MBUS USART: the released phones' pin-direct self-test raises nothing and leaves the latches as they were; the
/// NHM-7's 06.20 driver turns the USART on (the bus-idle line rises) and sends a frame byte by byte, each byte coming
/// back on the single-wire bus; the USART's line is high while a sent or received byte's case is enabled. CR2 turns the
/// enables on and off; SR's errors clear where 1 is written. An unwired PUP raises nothing, and [`Pup::mbus_hold`]
/// raises the lines that are high.
#[test]
fn test_pup_mbus_usart() {
    use ngfxe_device_bench::Cmd;
    use pup::{MBUS_CR1, MBUS_CR2, MBUS_DR, MBUS_SR, MbusNets};
    const NETS: MbusNets = MbusNets {
        usart: NetId(11),
        idle: NetId(0x40A),
    };
    let mut f = bench("devtest_pup_mbus");
    let mut o = PinObs::default();
    // the self-test (6220's 0x0127DA48): pin-direct mode, TX high, then low, then off
    let mut p = Pup::new();
    p.wire_mbus(NETS);
    pup_wr(&mut f, &mut p, &mut o, MBUS_CR2, 0x0200);
    pup_wr(&mut f, &mut p, &mut o, MBUS_SR, 0x0080);
    assert_eq!(pup_rd(&mut f, &mut p, &mut o, MBUS_SR), 0x0080);
    assert_eq!(pup_rd(&mut f, &mut p, &mut o, MBUS_CR2), 0x0200);
    for (off, v) in [(MBUS_SR, 0x0000), (MBUS_SR, 0x0000), (MBUS_CR2, 0)] {
        pup_wr(&mut f, &mut p, &mut o, off, v);
    }
    assert!(f.fab.log.is_empty());
    assert_eq!(p.reg[(MBUS_SR >> 1) as usize], 0);
    assert!(!p.mbus_on());
    // the driver's set-up (0x012D6F94): off, a command, on last; then the errors cleared and receiving on
    pup_wr(&mut f, &mut p, &mut o, MBUS_CR1, 0);
    pup_wr(&mut f, &mut p, &mut o, MBUS_CR2, 0x0003);
    pup_wr(&mut f, &mut p, &mut o, MBUS_CR2, 0x8000);
    assert_eq!(
        pup_rd(&mut f, &mut p, &mut o, MBUS_CR2),
        0,
        "the command is complete at readback"
    );
    assert!(f.fab.log.is_empty());
    pup_wr(&mut f, &mut p, &mut o, MBUS_CR1, 0x0006);
    assert_eq!(f.fab.log, [Cmd::Raise(0x40A)], "the USART on: the bus is idle");
    pup_wr(&mut f, &mut p, &mut o, MBUS_SR, 0x0007);
    assert_eq!(pup_rd(&mut f, &mut p, &mut o, MBUS_SR), 0, "writing 1 clears an error");
    pup_wr(&mut f, &mut p, &mut o, MBUS_CR2, 0x1000);
    assert_eq!(f.fab.log.len(), 1);
    // a frame's first byte (0x012D6FF6): out at once and back at once, received while receiving is on
    pup_wr(&mut f, &mut p, &mut o, MBUS_DR, 0x001F);
    assert_eq!(pup_rd(&mut f, &mut p, &mut o, MBUS_SR) & 0x0030, 0x0030);
    assert_eq!(f.fab.log[1..], [Cmd::Raise(11)]);
    assert_eq!(pup_rd(&mut f, &mut p, &mut o, MBUS_DR), 0x001F, "the echo");
    assert_eq!(f.fab.log[2..], [Cmd::Lower(11)], "read, and transmitting not on yet");
    pup_wr(&mut f, &mut p, &mut o, MBUS_CR2, 0x0800);
    assert_eq!(pup_rd(&mut f, &mut p, &mut o, MBUS_CR2), 0x1800, "both enables on");
    assert_eq!(f.fab.log[3..], [Cmd::Raise(11)]);
    // the next byte (0x012C9084) and its echo: the line stays high
    pup_wr(&mut f, &mut p, &mut o, MBUS_DR, 0x0000);
    assert_eq!(pup_rd(&mut f, &mut p, &mut o, MBUS_DR), 0x0000);
    assert_eq!(f.fab.log.len(), 4);
    // after the last byte: transmitting off, the line falls
    pup_wr(&mut f, &mut p, &mut o, MBUS_CR2, 0x0008);
    assert_eq!(pup_rd(&mut f, &mut p, &mut o, MBUS_CR2), 0x1000);
    assert_eq!(f.fab.log[4..], [Cmd::Lower(11)]);
    // an acknowledge's hold: the idle line only
    f.rd_with(MBUS_SR, 2, |_, fx| {
        p.mbus_hold(fx);
        0
    });
    assert_eq!(f.fab.log[5..], [Cmd::Raise(0x40A)]);
    // receiving off; the reset command clears SR's cases; CR1 cleared turns the idle line off
    pup_wr(&mut f, &mut p, &mut o, MBUS_CR2, 0x0010);
    assert_eq!(pup_rd(&mut f, &mut p, &mut o, MBUS_CR2), 0);
    pup_wr(&mut f, &mut p, &mut o, MBUS_CR2, 0x8000);
    assert_eq!(p.reg[(MBUS_SR >> 1) as usize] & 0x0037, 0);
    pup_wr(&mut f, &mut p, &mut o, MBUS_CR1, 0);
    assert_eq!(f.fab.log[6..], [Cmd::Lower(0x40A)]);
    // unwired: the same driver raises nothing
    let mut q = Pup::new();
    let mut g = bench("devtest_pup_mbus_unwired");
    for (off, v) in [
        (MBUS_CR1, 0x0006),
        (MBUS_CR2, 0x1000),
        (MBUS_DR, 0x001F),
        (MBUS_CR2, 0x0800),
    ] {
        g.wr_with(off, 2, v, |a, v, fx| q.write_with(a, v, fx, &mut o));
    }
    assert!(g.fab.log.is_empty());
    assert_eq!(q.mbus_lines(), (true, true));
}

/// The accessory line's engine as a board fits it at PUP, its accessory answering a measurement.
struct Fitted {
    engine: AccLine,
    acc: Measured,
}

/// An accessory that answers a measurement and nothing else.
struct Measured;

impl accline::Peer for Measured {
    fn measure(&mut self) -> Option<u16> {
        Some(0x12)
    }
    fn word(&mut self, _: u16) {}
    fn answer(&mut self) -> Option<u8> {
        None
    }
}

impl AccLinePort for Fitted {
    fn read(&self, off: u32) -> u16 {
        self.engine.read(off)
    }
    fn write(&mut self, off: u32, v: u16, now: u64, fx: &mut Effects) {
        self.engine.write(off, v, now, &mut self.acc, fx);
    }
}

/// A board around PUP with the engine fitted, or with none.
struct LineBoard(Option<Fitted>);

impl PupPorts for LineBoard {
    fn on_pin(&mut self, _: u32, _: bool, _: &mut Effects) {}
    fn on_pin_wiring(&mut self, _: u32, _: bool, _: &mut Pup, _: &mut Effects) {}
    fn rd_filter(&mut self, _: u32, _: u16, _: &Pup) -> Option<u16> {
        None
    }
    fn accline(&mut self) -> Option<&mut dyn AccLinePort> {
        self.0.as_mut().map(|e| e as &mut dyn AccLinePort)
    }
}

/// PUP hands the accessory line's engine its five registers where the board fits one, leaving PUP's latches untouched,
/// and keeps its latches for the registers beside them; with none fitted its latches answer them all.
#[test]
fn test_pup_hands_the_accessory_line_its_registers() {
    let mut f = bench("devtest_pup_accline");
    let mut p = Pup::new();
    let mut b = LineBoard(Some(Fitted {
        engine: AccLine::new(NetId(11)),
        acc: Measured,
    }));
    f.wr_with(accline::MASK, 2, 0x00FF, |a, v, fx| p.write_with(a, v, fx, &mut b));
    f.wr_with(accline::CTRL, 2, 0x0021, |a, v, fx| p.write_with(a, v, fx, &mut b));
    assert_eq!(f.rd_with(accline::CTRL, 2, |a, fx| p.read_with(a, fx, &mut b)), 0x0021);
    assert_eq!(
        p.peek_with(accline::MASK, b.0.as_ref().map(|e| e as &dyn AccLinePort)),
        0x00FF
    );
    assert_eq!(
        (
            p.reg[(accline::CTRL >> 1) as usize],
            p.reg[(accline::MASK >> 1) as usize]
        ),
        (0, 0)
    );
    assert_eq!(
        b.0.as_ref().map(|e| e.engine.counts().2),
        Some(1),
        "the measurement began"
    );
    // a register beside them is PUP's own latch
    f.wr_with(0x38, 2, 0x1234, |a, v, fx| p.write_with(a, v, fx, &mut b));
    assert_eq!(p.reg[0x38 >> 1], 0x1234);
    // no engine fitted: PUP's latches answer its registers
    let mut none = LineBoard(None);
    f.wr_with(accline::CTRL, 2, 0x0021, |a, v, fx| p.write_with(a, v, fx, &mut none));
    assert_eq!(p.reg[(accline::CTRL >> 1) as usize], 0x0021);
    assert_eq!(
        f.rd_with(accline::CTRL, 2, |a, fx| p.read_with(a, fx, &mut none)),
        0x0021
    );
    assert_eq!(p.peek_with(accline::CTRL, None), 0x0021);
}

#[test]
fn test_camera_port() {
    let mut t = setup();
    t.cam = FakeCam {
        data: [0x00, 0xFF, 0xD8, 0x42],
        ..FakeCam::default()
    };
    t.cam_on = true;
    t.uif.attach_cam();
    t.f.cx.now = 5000;
    // cam_write_byte: poll UISTR bit 1, store, poll again
    assert_ne!(t.rd(uif::UISTR) & 2, 0);
    t.wr(uif::CAMCR, 0x1B);
    t.wr(uif::CAMCR, 0xD0);
    assert_eq!(t.cam.cmd, [0x1B, 0xD0]);
    // the LCD read-probe's UICR words start nothing
    t.wr(uif::UICR, 0x1000);
    t.wr(uif::UICR, 0x0010);
    assert_eq!(t.cam.starts, 0);
    assert_eq!(t.cam.aborts, 0);
    // a transfer: the first byte a byte-time after UICR <- 0x0002
    t.wr(uif::UICR, uif::UICR_CAM_XFER);
    assert_eq!(t.cam.starts, 1);
    let now = t.f.cx.now;
    assert!(!t.uif.cam_dreq_take(now, Some(&mut t.cam))); // not yet
    t.f.cx.now += u64::from(uif::LCD_BYTE_TICKS);
    // a status poll is not a demand: bit 2 stays low, nothing is shifted in
    assert_eq!(t.rd(uif::UISTR) & u32::from(uif::UISTR_RX_READY), 0);
    assert_eq!(t.cam.pos, 0);
    let now = t.f.cx.now;
    assert!(t.uif.cam_dreq_take(now, Some(&mut t.cam))); // the DMA asks
    assert_ne!(t.rd(uif::UISTR) & u32::from(uif::UISTR_RX_READY), 0);
    assert_eq!(t.rd(uif::CAMRDR), 0x00); // status byte
    assert!(!t.uif.cam_dreq_take(now, Some(&mut t.cam))); // paced
    t.f.cx.now += u64::from(uif::LCD_BYTE_TICKS);
    assert_eq!(t.rd(uif::CAMRDR), 0xFF); // a read asks too
    t.f.cx.now += u64::from(uif::LCD_BYTE_TICKS);
    assert_eq!(t.rd(uif::CAMRDR), 0xD8);
    // abandon it: the rest never comes, and UIFCAMRDR is the panel's again
    t.wr(uif::UICR, uif::UICR_CAM_ABORT);
    assert_eq!(t.cam.aborts, 1);
    t.f.cx.now += 10 * u64::from(uif::LCD_BYTE_TICKS);
    let now = t.f.cx.now;
    assert!(!t.uif.cam_dreq_take(now, Some(&mut t.cam)));
    assert_eq!(t.uif.n_cam_rx, 3);
    // the camera's interrupt: raised from the tick, once per edge
    let before = t.raises();
    t.uif.tick(&mut t.f.cx.fx, now, Some(&mut t.cam));
    t.f.cx.drain(&mut t.f.fab);
    assert_eq!(t.raises(), before);
    t.cam.attn = true;
    t.uif.tick(&mut t.f.cx.fx, now, Some(&mut t.cam));
    t.f.cx.drain(&mut t.f.fab);
    assert_eq!(t.raises(), before + 1);
    assert_eq!(t.f.fab.raises(fixture::wiring::UIF_CAM.0), 1);
    t.uif.tick(&mut t.f.cx.fx, now, Some(&mut t.cam));
    t.f.cx.drain(&mut t.f.fab);
    assert_eq!(t.raises(), before + 1);
    // no camera fitted: CAMCR still latches, UICR still latches, nothing breaks
    t.cam_on = false;
    t.uif.attach_cam();
    t.wr(uif::CAMCR, 0x17);
    t.wr(uif::UICR, uif::UICR_CAM_XFER);
    assert_eq!(t.cam.cmd.len(), 2);
    assert!(!t.uif.cam_dreq_take::<FakeCam>(now + 1000, None));
}

/// A held key with its edge latched and a pending LCD request survive a restore into a twin UIF: the twin's scan finds
/// the key and its request pulse arrives on time. The GenIO banks likewise.
#[test]
fn test_state_roundtrip() {
    let mut t = setup();
    t.kbd_idle();
    t.key(2, 3, true);
    t.f.cx.now = 5000;
    t.wr(uif::LCDTDR, 0x12);
    let mut twin = new_uif();
    round_trip("upp.uif", &mut t.uif, &mut twin);
    let n_key_events = t.uif.n_key_events;
    t.uif = twin; // the twin, on the same fixture and panel
    assert_eq!(t.rd(uif::P1DR) & 0x1F, 0x17); // row 3 low
    assert_eq!(t.rd(uif::P1ISR) & 0x08, 0x08); // its edge
    t.wr(uif::P1IMR, 0x1F00);
    t.uif.kbd_ack();
    assert_eq!(t.fw_scan(), 14);
    let now = t.f.cx.now;
    assert!(!t.uif.lcd_dreq_take(0, now));
    t.f.cx.now += u64::from(uif::LCD_BYTE_TICKS);
    let now = t.f.cx.now;
    assert!(t.uif.lcd_dreq_take(0, now));
    assert_eq!(t.uif.n_key_events, n_key_events);

    // the GenIO banks, the same way
    let (mut pa, mut pb) = (Pup::new(), Pup::new());
    let mut o = PinObs::default();
    for off in (0..0x20u32).step_by(2) {
        pup_wr(&mut t.f, &mut pa, &mut o, off, 0x0100 | off);
    }
    round_trip("upp.pup", &mut pa, &mut pb);
    for off in (0..0x20u32).step_by(2) {
        let (a, b) = (
            pup_rd(&mut t.f, &mut pa, &mut o, off),
            pup_rd(&mut t.f, &mut pb, &mut o, off),
        );
        assert_eq!(b, a, "+0x{off:02X}");
    }
}
