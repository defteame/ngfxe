// SPDX-License-Identifier: MPL-2.0

//! The bare harness: a [`C55xBus`] of flat stores and a log-and-latch I/O space, to run the core without a machine
//! (the unit tests, the bare boot, the ISR runs). A test's, never shipped: only the crate's own tests and the feature
//! `harness` build it, with [`crate::Lead3::peek`] and [`crate::Lead3::poke`].
//!
//! Stores are program-byte ranges of RAM or ROM, holding data words as [`crate::bus`] lays them out. The first store
//! that covers an address serves it, so a small store mapped first shadows a large one (the boot window over the
//! flash). An address no store covers is [`BusFault::Unmapped`]; a write to ROM is [`BusFault::Refused`].
//!
//! I/O never refuses: every port is a latch (a read returns the last write, 0 at first), its first access recorded with
//! its pc as in the MCU side's scratch census. The log keeps the first [`IO_LOG_CAP`] accesses; the ports count all.
//! Rules from [`periph`] ([`BareBus::with_peripherals`]) change what reads of their ports return.
//!
//! A die's layout (DSP map, polled ports, the kernel call's trampoline) is data in the test kit: `ngfxe-c55x-kit`'s
//! `dct4` for the DCT-4 die.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_emu_core::Origin;

use crate::bus::{BusFault, C55xBus};
use crate::facts::VectorReturn;
use crate::stop::{BusError, LaterForm};

pub mod periph;

use periph::PortRule;

/// How many I/O accesses the log keeps.
pub const IO_LOG_CAP: usize = 4096;

/// One store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Store {
    /// Its name.
    pub name: String,
    /// Its first program byte.
    pub base: u32,
    /// Its bytes.
    pub bytes: Vec<u8>,
    /// Whether the core may write it.
    pub writable: bool,
}

impl Store {
    fn covers(&self, addr: u32) -> bool {
        addr >= self.base && ((addr - self.base) as usize) < self.bytes.len()
    }
}

/// One I/O access.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IoAccess {
    /// The port.
    pub port: u16,
    /// The value read or written.
    pub value: u16,
    /// A write.
    pub write: bool,
    /// The instruction's address.
    pub pc: u32,
}

/// One port's latch and counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Port {
    /// The latched value.
    pub value: u16,
    /// Reads.
    pub reads: u64,
    /// Writes.
    pub writes: u64,
    /// The first access's pc.
    pub first_pc: u32,
    /// Whether the first access was a write.
    pub first_write: bool,
}

/// A peripheral rule's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct RuleState {
    /// Reads of the port since its last write (`None` before the first write).
    pub since_write: Option<u32>,
    /// Reads the rule answered.
    pub answered: u64,
}

/// The bare harness bus.
#[derive(Clone, Debug, Default)]
pub struct BareBus {
    stores: Vec<Store>,
    ports: BTreeMap<u16, Port>,
    log: Vec<IoAccess>,
    rules: &'static [PortRule],
    rule_state: Vec<RuleState>,
    /// The die's return for the Lead3's vector bits `10`, where it was told one ([`BareBus::with_vector_return`]).
    vector_return: Option<VectorReturn>,
    /// The bus errors the core went on from, in order.
    pub bus_errors: Vec<BusError>,
    /// Whether the core goes on at an instruction whose reserved bits a later manual gives a meaning
    /// ([`C55xBus::reads_on`]).
    pub goes_on: bool,
    /// Where it did, in order.
    pub went_on: Vec<LaterForm>,
}

impl BareBus {
    /// An empty bus: nothing mapped.
    #[must_use]
    pub fn new() -> BareBus {
        BareBus::default()
    }

    /// Maps `len` bytes of zeroed RAM at program byte `base`.
    pub fn map_ram(&mut self, name: &str, base: u32, len: usize) {
        self.stores.push(Store {
            name: String::from(name),
            base,
            bytes: vec![0; len],
            writable: true,
        });
    }

    /// Maps `bytes` as ROM at program byte `base`.
    pub fn map_rom(&mut self, name: &str, base: u32, bytes: Vec<u8>) {
        self.stores.push(Store {
            name: String::from(name),
            base,
            bytes,
            writable: false,
        });
    }

    /// This bus with the peripheral rules `rules` answering their ports' reads ([`periph`]); each rule starts in its
    /// state before its port's first write.
    #[must_use]
    pub fn with_peripherals(mut self, rules: &'static [PortRule]) -> BareBus {
        self.rules = rules;
        self.rule_state = vec![RuleState::default(); rules.len()];
        self
    }

    /// The peripheral rules in force.
    #[must_use]
    pub fn peripherals(&self) -> &'static [PortRule] {
        self.rules
    }

    /// This bus answering `ret` for the die's return for the Lead3's vector bits `10` ([`C55xBus::vector_return`]):
    /// the harness hosts dies of both kinds, so its host says which die it lays out, as a machine's bus answers for
    /// its own die. Untold, it answers the reference's.
    #[must_use]
    pub fn with_vector_return(mut self, ret: VectorReturn) -> BareBus {
        self.vector_return = Some(ret);
        self
    }

    /// The reads of `port` its rule answered (0 for a port no rule answers).
    #[must_use]
    pub fn answered(&self, port: u16) -> u64 {
        periph::rule(self.rules, port).map_or(0, |(i, _)| self.rule_state[i].answered)
    }

    /// The stores.
    #[must_use]
    pub fn stores(&self) -> &[Store] {
        &self.stores
    }

    fn find(&self, addr: u32) -> Option<usize> {
        self.stores.iter().position(|s| s.covers(addr))
    }

    /// Copies `bytes` into the stores at program byte `addr`, RAM and ROM alike (the harness's write, not the core's).
    /// Bytes no store covers are dropped. The caller invalidates the core's pre-decoded code.
    pub fn load(&mut self, addr: u32, bytes: &[u8]) {
        for (i, &b) in bytes.iter().enumerate() {
            let a = addr.wrapping_add(i as u32);
            if let Some(s) = self.find(a) {
                let st = &mut self.stores[s];
                st.bytes[(a - st.base) as usize] = b;
            }
        }
    }

    /// Writes `words` to the data words from `word` on, by [`BareBus::load`]'s rules (the harness's synthetic inputs).
    pub fn put_words(&mut self, word: u32, words: &[u16]) {
        for (i, w) in words.iter().enumerate() {
            self.load((word.wrapping_add(i as u32)) << 1, &w.to_be_bytes());
        }
    }

    /// The program byte at `addr`, if mapped.
    #[must_use]
    pub fn byte(&self, addr: u32) -> Option<u8> {
        let s = self.stores.iter().find(|s| s.covers(addr))?;
        s.bytes.get((addr - s.base) as usize).copied()
    }

    /// The data word at `word`, if mapped.
    #[must_use]
    pub fn word(&self, word: u32) -> Option<u16> {
        let hi = self.byte(word << 1)?;
        let lo = self.byte((word << 1) | 1)?;
        Some(u16::from_be_bytes([hi, lo]))
    }

    /// The ports accessed, in port order.
    #[must_use]
    pub fn ports(&self) -> &BTreeMap<u16, Port> {
        &self.ports
    }

    /// The I/O accesses, in order (the first [`IO_LOG_CAP`]).
    #[must_use]
    pub fn io_log(&self) -> &[IoAccess] {
        &self.log
    }

    fn io(&mut self, port: u16, value: Option<u16>, pc: u32) -> u16 {
        let p = self.ports.entry(port).or_insert(Port {
            first_pc: pc,
            first_write: value.is_some(),
            ..Port::default()
        });
        let v = match value {
            Some(v) => {
                p.value = v;
                p.writes += 1;
                v
            }
            None => {
                p.reads += 1;
                p.value
            }
        };
        let v = match periph::rule(self.rules, port) {
            Some((i, r)) => {
                let st = &mut self.rule_state[i];
                if value.is_some() {
                    st.since_write = Some(0);
                    v
                } else {
                    let a = r.answer.apply(v, st.since_write);
                    st.since_write = st.since_write.map(|n| n.saturating_add(1));
                    st.answered += 1;
                    a
                }
            }
            None => v,
        };
        if self.log.len() < IO_LOG_CAP {
            self.log.push(IoAccess {
                port,
                value: v,
                write: value.is_some(),
                pc,
            });
        }
        v
    }
}

impl C55xBus for BareBus {
    fn vector_return(&self) -> VectorReturn {
        self.vector_return.unwrap_or(Self::CORE.vector_return)
    }

    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        let mut n = 0;
        while n < buf.len() {
            let a = (addr + n as u32) & 0x00FF_FFFF;
            let Some(s) = self.find(a) else {
                break;
            };
            let st = &self.stores[s];
            let off = (a - st.base) as usize;
            let take = (st.bytes.len() - off).min(buf.len() - n);
            buf[n..n + take].copy_from_slice(&st.bytes[off..off + take]);
            n += take;
        }
        n
    }

    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        let _ = at;
        let a = word << 1;
        let s = self.find(a).ok_or(BusFault::Unmapped)?;
        let st = &self.stores[s];
        let off = (a - st.base) as usize;
        match (st.bytes.get(off), st.bytes.get(off + 1)) {
            (Some(&hi), Some(&lo)) => Ok(u16::from_be_bytes([hi, lo])),
            _ => Err(BusFault::Unmapped),
        }
    }

    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        let _ = at;
        let a = word << 1;
        let s = self.find(a).ok_or(BusFault::Unmapped)?;
        let st = &mut self.stores[s];
        if !st.writable {
            return Err(BusFault::Refused);
        }
        let off = (a - st.base) as usize;
        if off + 1 >= st.bytes.len() {
            return Err(BusFault::Unmapped);
        }
        st.bytes[off..off + 2].copy_from_slice(&value.to_be_bytes());
        Ok(())
    }

    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        Ok(self.io(port, None, at.pc))
    }

    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        self.io(port, Some(value), at.pc);
        Ok(())
    }

    fn bus_error(&mut self, e: &BusError) -> Result<(), BusFault> {
        self.bus_errors.push(*e);
        Ok(())
    }

    fn reads_on(&mut self, f: &LaterForm) -> Result<bool, BusFault> {
        if self.goes_on {
            self.went_on.push(*f);
        }
        Ok(self.goes_on)
    }
}

impl ngfxe_emu_core::StepCrossing for BareBus {}
