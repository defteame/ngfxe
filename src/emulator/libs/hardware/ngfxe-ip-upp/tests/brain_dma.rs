// SPDX-License-Identifier: MPL-2.0

//! BRAIN's DMA engine against the recorded values, programmed as hw_dma_start (04.08 0x0134B68C) programs it for an
//! LCD refresh (peripheral 6, RAM → I/O, 8-bit units, destination UIFLCDTDR): one unit per request pulse and only after
//! the CPU's prime byte, the count, completion on both channels, the stop bit, the 32-bit size, and a mid-transfer
//! restore.
//!
//! The engine's bus is a [`BrainPort`] (RAM and a halfword port, decoded by address); the CPU's accesses to BRAIN go
//! through the device bracket.

mod support;

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_core::NetId;
use ngfxe_ip_upp::brain::{self, Brain, BrainPort};
use ngfxe_ip_upp::fixture;
use support::bench;

const PORT_BYTE_TICKS: u64 = 4;
const RAM_BASE: u32 = 0x0003_0000;
const PORT_BASE: u32 = 0x0601_0400;
const PORT_SIZE: u32 = 0x42;
const LCDTDR: u32 = 0x0601_041C;

/// The I/O side: a halfword port that records what it is given and, like the UIF LCD transmitter, pulses a request
/// one byte time after each write.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Port {
    last: u16,
    n: u32,
    got: [u8; 64],
    cpu_writes: u32,
    pending: bool,
    pulse_at: u64,
}

impl Port {
    const fn new() -> Port {
        Port {
            last: 0,
            n: 0,
            got: [0; 64],
            cpu_writes: 0,
            pending: false,
            pulse_at: 0,
        }
    }
    fn write(&mut self, now: u64, v: u32, dma: bool) {
        if !dma {
            self.cpu_writes += 1;
        }
        self.last = v as u16;
        if (self.n as usize) < self.got.len() {
            self.got[self.n as usize] = v as u8;
        }
        self.n += 1;
        self.pending = true;
        self.pulse_at = now + PORT_BYTE_TICKS;
    }
}

struct Bus {
    now: u64,
    ram: Box<[u8; 0x1000]>,
    port: Port,
    raised: Vec<u16>,
    line: bool,
}

impl BrainPort for Bus {
    fn now(&self) -> u64 {
        self.now
    }
    fn read8(&mut self, addr: u32) -> u8 {
        let o = addr.wrapping_sub(RAM_BASE) as usize;
        self.ram.get(o).copied().unwrap_or(0)
    }
    fn read16(&mut self, addr: u32) -> u16 {
        if addr.wrapping_sub(PORT_BASE) < PORT_SIZE {
            return 0xA5;
        }
        (u16::from(self.read8(addr)) << 8) | u16::from(self.read8(addr + 1))
    }
    fn write8(&mut self, addr: u32, v: u8) {
        let o = addr.wrapping_sub(RAM_BASE) as usize;
        if let Some(b) = self.ram.get_mut(o) {
            *b = v;
        }
    }
    fn write16(&mut self, addr: u32, v: u16) {
        if addr.wrapping_sub(PORT_BASE) < PORT_SIZE {
            let now = self.now;
            self.port.write(now, u32::from(v), true);
            return;
        }
        self.write8(addr, (v >> 8) as u8);
        self.write8(addr + 1, v as u8);
    }
    fn dreq(&mut self, io: u32, to_io: bool, since: u64, now: u64) -> bool {
        if !self.line || !to_io || io != LCDTDR {
            return false;
        }
        if !self.port.pending || self.port.pulse_at <= since || now < self.port.pulse_at {
            return false;
        }
        self.port.pending = false;
        true
    }
    fn raise(&mut self, net: NetId) {
        self.raised.push(net.0);
    }
}

struct T {
    f: Bench,
    brain: Brain,
    b: Bus,
}

fn setup() -> T {
    let f = bench("brain_dma");
    let mut brain = Brain::new(&fixture::wiring::brain());
    brain.bind_dma();
    let mut ram = Box::new([0u8; 0x1000]);
    for i in 0..32u8 {
        ram[0x100 + usize::from(i)] = 0x40 + i;
    }
    T {
        f,
        brain,
        b: Bus {
            now: 0,
            ram,
            port: Port::new(),
            raised: Vec::new(),
            line: true,
        },
    }
}

impl T {
    /// A CPU halfword store through the space: BRAIN's window or the port.
    fn w16(&mut self, a: u32, v: u16) {
        if a.wrapping_sub(PORT_BASE) < PORT_SIZE {
            self.b.port.write(self.f.cx.now, u32::from(v), false);
        } else {
            self.f.wr(&mut self.brain, a - brain::BASE, 2, u32::from(v));
        }
    }
    fn w32(&mut self, a: u32, v: u32) {
        self.f.wr(&mut self.brain, a - brain::BASE, 4, v);
    }
    fn r16(&mut self, a: u32) -> u32 {
        self.f.rd(&mut self.brain, a - brain::BASE, 2)
    }
    fn run(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.f.cx.now += 1;
            self.b.now = self.f.cx.now;
            self.brain.tick(&mut self.b);
        }
    }
    /// lcd_dma_write: hw_dma_start(ch, periph 6, dir 2, width 1, count, ram, cb, mode 1), then the CPU's prime byte.
    fn fw_dma_start(&mut self, ch: u32, count: u32, size32: bool) {
        let (b, o) = (0x0610_0000u32, if ch != 0 { 0x10u32 } else { 0 });
        self.w32(b + 0x18 + o, LCDTDR); // MIfChNIOAdR
        self.w32(b + 0x1C + o, 0x0003_0100); // MIfChNRAMAdR
        if size32 {
            self.w32(b + 0x100 + 8 * ch, count); // MIfChNSize32R
        } else {
            self.w16(b + 0x14 + o, count as u16); // MIfChNSizeR
        }
        self.w16(b + 0x10 + o, 0x0001 | 0x0100 | 0x0040 | 0x0010 | 0x0008);
        self.w16(LCDTDR, 0x3F); // the prime byte
    }
}

#[test]
fn test_lcd_refresh() {
    let mut t = setup();
    t.fw_dma_start(0, 24, false);
    assert_eq!(t.r16(0x0610_0016), 0); // nothing moved yet
    assert_eq!(t.b.port.n, 1); // only the prime so far
    t.run(PORT_BYTE_TICKS * 10);
    assert_eq!(t.b.port.n, 11); // prime + one unit per pulse
    assert_eq!(t.r16(0x0610_0016), 10); // counts up
    assert!(t.b.raised.is_empty());
    t.run(PORT_BYTE_TICKS * 20);
    assert_eq!(t.b.port.n, 25);
    assert_eq!(t.r16(0x0610_0016), 24);
    // The order: the prime byte goes first, then buf+1 onward.
    assert_eq!(t.b.port.got[0], 0x3F);
    for i in 0..24u8 {
        assert_eq!(t.b.port.got[1 + usize::from(i)], 0x40 + i); // low byte of the port
    }
    assert_eq!(t.b.port.cpu_writes, 1);
    assert_eq!(t.b.raised, [fixture::wiring::BRAIN_DMA_CH0.0]);
    assert_eq!(t.brain.dma[0].n_completed, 1);
    // Start to last unit: 24 request pulses a byte-time apart.
    assert_eq!(t.brain.dma[0].longest[1], 24 * PORT_BYTE_TICKS);
    assert_eq!(t.brain.dma[0].longest_io[1], LCDTDR);
    assert_eq!(t.brain.dma[0].longest[0], 0); // nothing came in
    t.run(100);
    assert_eq!(t.b.raised.len(), 1); // once, not per tick
}

#[test]
fn test_request_line_gates() {
    // No request line: the channel waits, forever, and says so.
    let mut t = setup();
    t.b.line = false;
    t.fw_dma_start(0, 8, false);
    t.run(200);
    assert_eq!(t.b.port.n, 1); // the prime only
    assert!(t.brain.dma[0].active);
    assert_eq!(t.brain.dma[0].n_units, 0);
    assert!(t.b.raised.is_empty());

    // A pulse older than the channel's start never counts.
    let mut t = setup();
    t.w16(LCDTDR, 0x11); // stale CPU byte
    t.run(PORT_BYTE_TICKS * 3); // its pulse is now due
    let b = 0x0610_0000u32;
    t.w32(b + 0x18, LCDTDR);
    t.w32(b + 0x1C, 0x0003_0100);
    t.w16(b + 0x14, 4);
    t.w16(b + 0x10, 0x0001 | 0x0008 | 0x0040);
    t.run(PORT_BYTE_TICKS * 10);
    assert_eq!(t.brain.dma[0].n_units, 0);
    t.w16(LCDTDR, 0x3F); // now the prime
    t.run(PORT_BYTE_TICKS * 10);
    assert_eq!(t.brain.dma[0].n_units, 4);
    assert_eq!(t.b.raised.len(), 1);
}

#[test]
fn test_stop_and_size32_and_ch1() {
    let mut t = setup();
    t.fw_dma_start(0, 30, false);
    t.run(4 * 5);
    t.w16(0x0610_0014, 0); // hw_dma_stop: SizeR <- 0
    t.w16(0x0610_0010, 0x0002); //             CtlR  <- 2
    t.run(400);
    assert_eq!(t.b.port.n, 1 + 5); // prime + 5 units, then stopped
    assert_eq!(t.brain.dma[0].n_aborted, 1);
    assert!(t.b.raised.is_empty());

    // > 0x3FFF units go through the 32-bit size register.
    let mut t = setup();
    t.fw_dma_start(0, 0x4001, true);
    assert!(t.brain.dma[0].size32);
    assert_eq!(t.brain.dma[0].total, 0x4001);

    // Channel 1 completes with hw_fiq id 0 (registered at priority 9).
    let mut t = setup();
    t.fw_dma_start(1, 3, false);
    t.run(100);
    assert_eq!(t.b.port.n, 1 + 3);
    assert_eq!(t.b.raised, [fixture::wiring::BRAIN_DMA_CH1.0]);
}

/// A transfer restored half-way into a new bench (the RAM and the port's latch carried alongside) moves the rest of
/// the buffer and completes once, like the original.
#[test]
fn test_state_roundtrip_mid_dma() {
    let mut t = setup();
    t.fw_dma_start(0, 24, false);
    t.run(PORT_BYTE_TICKS * 10);
    assert!(t.brain.dma[0].active);
    let s = ngfxe_emu_state::save("upp.brain", &mut t.brain).expect("save");
    let port = t.b.port;
    let now = t.f.cx.now;
    t.run(PORT_BYTE_TICKS * 20);
    let want = t.b.port;

    let mut t = setup(); // a new bench
    t.b.port = port;
    t.f.cx.now = now;
    t.b.now = now;
    ngfxe_emu_state::load("upp.brain", &mut t.brain, &s).expect("load consumes the section exactly");
    assert_eq!(t.r16(0x0610_0016), 10);
    t.run(PORT_BYTE_TICKS * 20);
    assert_eq!(t.b.port.n, want.n);
    assert_eq!(t.b.port.got, want.got);
    assert_eq!(t.r16(0x0610_0016), 24);
    assert_eq!(t.b.raised.len(), 1);
    assert_eq!(t.brain.dma[0].n_completed, 1);
    // and the re-save is the same stream
    let mut twin = Brain::new(&fixture::wiring::brain());
    twin.bind_dma();
    round_trip("upp.brain", &mut t.brain, &mut twin);
}
