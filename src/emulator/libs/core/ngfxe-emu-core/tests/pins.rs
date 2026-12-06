// SPDX-License-Identifier: MPL-2.0

//! The pin kit's three-wire decoder over a tuner-shaped target: a five-byte write, the read frame bit by bit, a short
//! frame.

use ngfxe_emu_core::Effects;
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
