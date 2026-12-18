// SPDX-License-Identifier: MPL-2.0

//! The pin kit's decoders: the three-wire one over a tuner-shaped target (a five-byte write, the read frame bit by bit,
//! a short frame), the I²C one over a register file (a write, a read after a second start, another part's address).

use ngfxe_emu_core::Effects;
use ngfxe_emu_core::pins::i2c::{self, I2c, I2cTarget};
use ngfxe_emu_core::pins::three_wire::{self, Config, ThreeWire, ThreeWireTarget};

// --- three-wire ------------------------------------------------------------------------------------------------------

/// A tuner-shaped target: its five registers written whole, its read frame from them.
#[derive(Default)]
struct Tuner {
    reg: [u8; 5],
    writes: Vec<Vec<u8>>,
}

impl ThreeWireTarget for Tuner {
    fn write_frame(&mut self, bytes: &[u8], _: &mut Effects) {
        self.writes.push(bytes.to_vec());
        self.reg[..bytes.len()].copy_from_slice(bytes);
    }
    fn read_frame(&mut self, out: &mut [u8]) {
        for (k, o) in out.iter_mut().enumerate() {
            *o = self.reg[k] ^ 0xF0;
        }
    }
}

/// A master clocking a write frame of `bytes` then reading `n` bits back; the bits it read.
fn three_wire_frame(b: &mut ThreeWire, t: &mut Tuner, bytes: &[u8], n: usize) -> Vec<bool> {
    let mut fx = Effects::default();
    let mut l = three_wire::Lines {
        wr: true,
        clk: false,
        data: false,
    };
    // W/R to the write level (1)
    b.edge(three_wire::Role::WriteRead, l, t, &mut fx);
    for byte in bytes {
        for k in (0..8).rev() {
            l.data = (byte >> k) & 1 != 0;
            b.edge(three_wire::Role::Data, l, t, &mut fx);
            l.clk = true;
            b.edge(three_wire::Role::Clock, l, t, &mut fx);
            l.clk = false;
            b.edge(three_wire::Role::Clock, l, t, &mut fx);
        }
    }
    // W/R back: the frame closed, the read frame's first bit on DATA
    l.wr = false;
    b.edge(three_wire::Role::WriteRead, l, t, &mut fx);
    let mut bits = Vec::new();
    for _ in 0..n {
        bits.push(b.drive().expect("the target drives DATA in a read frame"));
        l.clk = true;
        b.edge(three_wire::Role::Clock, l, t, &mut fx);
        l.clk = false;
        b.edge(three_wire::Role::Clock, l, t, &mut fx);
    }
    bits
}

#[test]
fn a_three_wire_tuner_takes_its_frames_and_reads_back() {
    let mut t = Tuner::default();
    let config = Config {
        write_level: true,
        frame: 5,
    };
    let mut b = ThreeWire::new(config, three_wire::Lines::default(), &mut t).expect("a five-byte frame");
    assert_eq!(
        b.drive(),
        Some(true),
        "idle: the read frame's first bit, the registers at 0 (0xF0's MSB)"
    );
    let bits = three_wire_frame(&mut b, &mut t, &[0x2D, 0x8F, 0x10, 0x12, 0x00], 42);
    assert_eq!(t.writes, [vec![0x2D, 0x8F, 0x10, 0x12, 0x00]]);
    // the read frame, MSB first: the registers XOR 0xF0, then 1 past its 40 bits
    let want: Vec<bool> = [0xDDu8, 0x7F, 0xE0, 0xE2, 0xF0]
        .iter()
        .flat_map(|v| (0..8).rev().map(move |k| (v >> k) & 1 != 0))
        .chain([true, true])
        .collect();
    assert_eq!(bits, want);
    // a short frame: two bytes and three bits, counted, the target given the two
    three_wire_frame(&mut b, &mut t, &[0x01, 0x02], 0);
    assert_eq!(t.writes[1], [1, 2]);
    assert_eq!((b.n_write_frames, b.n_short_frames, b.n_read_frames), (1, 1, 2));
    // a frame of nothing is refused
    assert!(
        ThreeWire::new(
            Config {
                write_level: true,
                frame: 0
            },
            three_wire::Lines::default(),
            &mut t
        )
        .is_none()
    );
}

// --- I²C -------------------------------------------------------------------------------------------------------------

/// A part with a register file at address 0x3C: the first byte written names a register, the next ones go to it and on.
struct Registers {
    reg: [u8; 4],
    at: Option<usize>,
}

impl I2cTarget for Registers {
    fn addressed(&mut self, address: u8, read: bool, _: &mut Effects) -> bool {
        if !read {
            self.at = None;
        }
        address == 0x3C
    }
    fn written(&mut self, byte: u8, _: &mut Effects) -> bool {
        match self.at {
            None => self.at = Some(usize::from(byte)),
            Some(i) => {
                let Some(r) = self.reg.get_mut(i) else { return false };
                *r = byte;
                self.at = Some(i + 1);
            }
        }
        true
    }
    fn read(&mut self) -> u8 {
        let i = self.at.unwrap_or(0);
        self.at = Some(i + 1);
        self.reg.get(i).copied().unwrap_or(0xFF)
    }
}

/// A master working the two lines by hand, one line a call.
struct Master {
    bus: I2c,
    part: Registers,
    scl: bool,
    sda: bool,
}

impl Master {
    fn scl(&mut self, level: bool) {
        self.scl = level;
        self.tell();
    }
    fn sda(&mut self, level: bool) {
        self.sda = level;
        self.tell();
    }
    fn tell(&mut self) {
        let l = i2c::Lines {
            scl: self.scl,
            sda: self.sda,
        };
        self.bus.sense(l, &mut self.part, &mut Effects::default());
    }
    fn start(&mut self) {
        self.sda(true);
        self.scl(true);
        self.sda(false);
        self.scl(false);
    }
    fn stop(&mut self) {
        self.sda(false);
        self.scl(true);
        self.sda(true);
    }
    /// A byte out; whether the part acknowledged it.
    fn send(&mut self, b: u8) -> bool {
        for k in (0..8).rev() {
            self.sda((b >> k) & 1 != 0);
            self.scl(true);
            self.scl(false);
        }
        self.sda(true);
        self.scl(true);
        let ack = !self.bus.sda();
        self.scl(false);
        ack
    }
    /// A byte in, acknowledged or not.
    fn take(&mut self, ack: bool) -> u8 {
        let mut b = 0;
        for _ in 0..8 {
            self.scl(true);
            b = (b << 1) | u8::from(self.bus.sda());
            self.scl(false);
        }
        self.sda(!ack);
        self.scl(true);
        self.scl(false);
        self.sda(true);
        b
    }
}

#[test]
fn an_i2c_part_takes_its_registers_and_reads_back() {
    let mut m = Master {
        bus: I2c::new(),
        part: Registers { reg: [0; 4], at: None },
        scl: true,
        sda: true,
    };
    // registers 1 and 2 written in one transfer
    m.start();
    assert!(m.send(0x78) && m.send(0x01) && m.send(0xA5) && m.send(0x5A));
    m.stop();
    assert_eq!(m.part.reg, [0, 0xA5, 0x5A, 0]);
    // read back: the register named by a write, then a second start and a read of two bytes
    m.start();
    assert!(m.send(0x78) && m.send(0x01));
    m.start();
    assert!(m.send(0x79));
    assert_eq!((m.take(true), m.take(false)), (0xA5, 0x5A));
    assert!(m.bus.sda(), "a byte the master does not acknowledge ends the read");
    m.stop();
    // another part's address: not acknowledged, and its bytes are not the part's
    m.start();
    assert!(!m.send(0xA0) && !m.send(0x01));
    m.stop();
    assert_eq!((m.bus.n_transfers, m.bus.n_unanswered), (3, 1));
    // the part's register past its file is not acknowledged
    m.start();
    assert!(m.send(0x78) && m.send(0x04) && !m.send(0x00));
    m.stop();
}
