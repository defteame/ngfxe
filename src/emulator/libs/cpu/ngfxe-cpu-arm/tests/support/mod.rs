// SPDX-License-Identifier: MPL-2.0

//! Test support: environment variables, scratch reports, text reads and a flat bus.
//!
//! These tests' only host access is here, with the library policy's lints allowed item by item; the rest (the
//! SingleStepTests dataset, stderr, other reads, digests) comes from `ngfxe-testkit`.

#![allow(dead_code, unreachable_pub)]

use std::path::Path;

use ngfxe_cpu_arm::mgba::{MgbaBus, TapKind};
use ngfxe_cpu_arm::{Ack, ArmBus, Data, FetchRegion, SourceBuf, WaitStates};
use ngfxe_emu_core::Origin;

/// A text file, if present, with CRLF normalised to LF.
#[allow(clippy::disallowed_methods)]
pub fn read_text(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|s| s.replace("\r\n", "\n"))
}

/// Writes a scratch report for a human, never read back.
#[allow(clippy::disallowed_methods)]
pub fn write_text(path: &Path, text: &str) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, text);
}

/// Whether a variable is set to a non-empty value.
#[allow(clippy::disallowed_methods)]
pub fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// An MMIO device of the fixtures.
#[derive(Debug, Clone)]
pub enum Dev {
    /// A counting device: a read answers `answer` masked to its width; every op is logged.
    Counter {
        /// What a read returns.
        answer: u32,
        /// The operations in order: kind `'R'`/`'W'`, size, offset, value.
        log: Vec<(char, u8, u32, u32)>,
    },
    /// A halfword-only device of 32 registers.
    Lane {
        /// The registers.
        reg: [u16; 32],
        /// The last read's offset and size.
        last_read: (u32, u8),
        /// The last write's offset, size and value.
        last_write: (u32, u8, u32),
        /// Reads.
        n_read: u32,
        /// Writes.
        n_write: u32,
    },
}

/// Lays big-endian ARM words in `ram` from `at`.
pub fn lay_arm(ram: &mut [u8], at: u32, words: &[u32]) {
    for (i, w) in words.iter().enumerate() {
        let a = at as usize + 4 * i;
        ram[a..a + 4].copy_from_slice(&w.to_be_bytes());
    }
}

/// Lays big-endian Thumb halfwords in `ram` from `at`.
pub fn lay_thumb(ram: &mut [u8], at: u32, halves: &[u16]) {
    for (i, h) in halves.iter().enumerate() {
        let a = at as usize + 2 * i;
        ram[a..a + 2].copy_from_slice(&h.to_be_bytes());
    }
}

/// The tests' fixture bus: executable RAM at 0 (power-of-two size) with BE-32 lanes (a halfword or word read truncates
/// to its aligned unit), an optional MMIO device, counts, an optional abort window (like a chipset's `bus_fault`) and
/// a tap.
#[derive(Debug)]
pub struct FlatBus {
    /// The RAM, bytes in guest order.
    pub ram: Vec<u8>,
    /// The MMIO window (never executable): base, size, device, halfword-only.
    pub mmio: Option<(u32, u32, Dev, bool)>,
    /// Undecoded accesses abort (with `source`) instead of reading 0 and dropping the write.
    pub refuse_undecoded: bool,
    /// The abort source.
    pub source: &'static str,
    /// Reads that decoded.
    pub n_reads: u64,
    /// Writes that decoded.
    pub n_writes: u64,
    /// Accesses nothing decodes.
    pub n_unmapped: u64,
    /// Accesses of a width the region refuses.
    pub n_width_violations: u64,
    /// The tap's records.
    pub taps: Vec<(char, u8, u32, u32)>,
    /// The RAM's wait states (the fetch window charges them).
    pub waits: WaitStates,
    /// It reports every write to its code (`MgbaBus::code_writes_reported`), so the block cache may hold its code.
    pub code_writes: bool,
    /// Every data access is refused, inside the RAM too (a fixture whose programs make none).
    pub refuse_data: bool,
    /// The tap keeps its records in `taps` (on as built; off for a long run).
    pub record_taps: bool,
}

enum Target {
    Ram(usize),
    Mmio(u32),
    Undecoded,
    Width,
}

impl FlatBus {
    /// A bus with `size` bytes of RAM at 0.
    pub fn new(size: usize) -> Self {
        Self {
            ram: vec![0; size],
            mmio: None,
            refuse_undecoded: false,
            source: "",
            n_reads: 0,
            n_writes: 0,
            n_unmapped: 0,
            n_width_violations: 0,
            taps: vec![],
            waits: WaitStates::ZERO,
            code_writes: false,
            refuse_data: false,
            record_taps: true,
        }
    }

    /// Lays a big-endian word.
    pub fn be32(&mut self, at: u32, v: u32) {
        self.ram[at as usize..at as usize + 4].copy_from_slice(&v.to_be_bytes());
    }

    /// Lays big-endian ARM words from `at`.
    pub fn lay_arm(&mut self, at: u32, words: &[u32]) {
        lay_arm(&mut self.ram, at, words);
    }

    /// Lays big-endian Thumb halfwords from `at`.
    pub fn lay_thumb(&mut self, at: u32, halves: &[u16]) {
        lay_thumb(&mut self.ram, at, halves);
    }

    /// Reads a big-endian word of RAM (a debugger's peek: no count, no device).
    pub fn word(&self, at: u32) -> u32 {
        let a = at as usize;
        u32::from_be_bytes([self.ram[a], self.ram[a + 1], self.ram[a + 2], self.ram[a + 3]])
    }

    /// The device, when there is one.
    pub fn dev(&self) -> &Dev {
        match &self.mmio {
            Some((_, _, d, _)) => d,
            None => panic!("no MMIO device"),
        }
    }

    fn decode(&mut self, pa: u32, size: u8) -> Target {
        if (pa as usize) < self.ram.len() {
            return Target::Ram(pa as usize);
        }
        if let Some((base, len, _, half_only)) = &self.mmio
            && pa.wrapping_sub(*base) < *len
        {
            if *half_only && size != 2 {
                self.n_width_violations += 1;
                return Target::Width;
            }
            return Target::Mmio(pa - *base);
        }
        self.n_unmapped += 1;
        Target::Undecoded
    }

    fn dev_read(&mut self, off: u32, size: u8) -> u32 {
        let Some((_, _, dev, _)) = &mut self.mmio else { return 0 };
        match dev {
            Dev::Counter { answer, log } => {
                let v = match size {
                    4 => *answer,
                    2 => *answer & 0xFFFF,
                    _ => *answer & 0xFF,
                };
                log.push(('R', size, off, v));
                v
            }
            Dev::Lane {
                reg, last_read, n_read, ..
            } => {
                *last_read = (off, size);
                *n_read += 1;
                reg.get((off >> 1) as usize).map_or(0, |&r| u32::from(r))
            }
        }
    }

    fn dev_write(&mut self, off: u32, size: u8, v: u32) {
        let Some((_, _, dev, _)) = &mut self.mmio else { return };
        match dev {
            Dev::Counter { log, .. } => log.push(('W', size, off, v)),
            Dev::Lane {
                reg,
                last_write,
                n_write,
                ..
            } => {
                *last_write = (off, size, v);
                *n_write += 1;
                if let Some(r) = reg.get_mut((off >> 1) as usize) {
                    *r = v as u16;
                }
            }
        }
    }

    fn read(&mut self, pa: u32, size: u8) -> Data {
        if self.refuse_data {
            return Data::aborted(0);
        }
        match self.decode(pa, size) {
            Target::Ram(a) => {
                self.n_reads += 1;
                let v = match size {
                    4 => {
                        let a = a & !3;
                        u32::from_be_bytes([self.ram[a], self.ram[a + 1], self.ram[a + 2], self.ram[a + 3]])
                    }
                    2 => {
                        let a = a & !1;
                        u32::from(u16::from_be_bytes([self.ram[a], self.ram[a + 1]]))
                    }
                    _ => u32::from(self.ram[a]),
                };
                Data::ok(v)
            }
            Target::Mmio(off) => {
                self.n_reads += 1;
                Data::ok(self.dev_read(off, size))
            }
            Target::Width => Data::ok(0),
            Target::Undecoded => Data {
                value: 0,
                abort: self.refuse_undecoded,
            },
        }
    }

    fn write(&mut self, pa: u32, size: u8, v: u32) -> Ack {
        if self.refuse_data {
            return Ack::ABORT;
        }
        match self.decode(pa, size) {
            Target::Ram(a) => {
                self.n_writes += 1;
                match size {
                    4 => self.ram[a & !3..(a & !3) + 4].copy_from_slice(&v.to_be_bytes()),
                    2 => self.ram[a & !1..(a & !1) + 2].copy_from_slice(&(v as u16).to_be_bytes()),
                    _ => self.ram[a] = v as u8,
                }
                Ack::OK
            }
            Target::Mmio(off) => {
                self.n_writes += 1;
                self.dev_write(off, size, v);
                Ack::OK
            }
            Target::Width => Ack::OK,
            Target::Undecoded => Ack {
                abort: self.refuse_undecoded,
            },
        }
    }
}

impl ArmBus for FlatBus {
    fn fetch_region(&mut self, pa: u32) -> Option<FetchRegion> {
        ((pa as usize) < self.ram.len()).then(|| FetchRegion {
            base: 0,
            mask: self.ram.len() as u32 - 1,
            id: 0,
            waits: self.waits,
        })
    }

    fn fetch32(&mut self, _id: u32, off: u32) -> [u8; 4] {
        let o = off as usize;
        core::array::from_fn(|k| self.ram.get(o + k).copied().unwrap_or(0))
    }

    fn fetch16(&mut self, _id: u32, off: u32) -> [u8; 2] {
        let o = off as usize;
        core::array::from_fn(|k| self.ram.get(o + k).copied().unwrap_or(0))
    }

    fn read32(&mut self, pa: u32, _ctx: &Origin) -> Data {
        self.read(pa, 4)
    }

    fn read16(&mut self, pa: u32, _ctx: &Origin) -> Data {
        self.read(pa, 2)
    }

    fn read8(&mut self, pa: u32, _ctx: &Origin) -> Data {
        self.read(pa, 1)
    }

    fn write32(&mut self, pa: u32, value: u32, _ctx: &Origin) -> Ack {
        self.write(pa, 4, value)
    }

    fn write16(&mut self, pa: u32, value: u16, _ctx: &Origin) -> Ack {
        self.write(pa, 2, u32::from(value))
    }

    fn write8(&mut self, pa: u32, value: u8, _ctx: &Origin) -> Ack {
        self.write(pa, 1, u32::from(value))
    }

    fn abort_source(&mut self, out: &mut SourceBuf) {
        out.set(self.source);
    }

    fn fetch_fault_source(&mut self, _pa: u32, _size: u8, _ctx: &Origin, out: &mut SourceBuf) {
        out.set(if self.refuse_undecoded {
            self.source
        } else {
            "no executable region decodes it"
        });
    }
}

impl ngfxe_emu_core::StepCrossing for FlatBus {}

impl MgbaBus for FlatBus {
    const TAP: bool = true;

    fn code_writes_reported(&self, _id: u32) -> bool {
        self.code_writes
    }

    fn tap(&mut self, kind: TapKind, size: u8, addr: u32, value: u32) {
        if self.record_taps {
            self.taps.push((kind.tag() as char, size, addr, value));
        }
    }
}
