// SPDX-License-Identifier: MPL-2.0

//! The synthetic bus: the memory's ports, `SynthBus` as the core's bus and the dispatcher's RAM, and a block's ports.

use super::*;

impl MemPorts {
    fn io_read(&mut self, port: u16, at: u32) -> u16 {
        let v = self.0.io_word(u32::from(port));
        self.1.push((false, port, v, at));
        self.3 += port_wait(port);
        v
    }
    fn io_write(&mut self, port: u16, value: u16, at: u32) {
        self.0.set_io(u32::from(port), value);
        self.1.push((true, port, value, at));
        self.3 += port_wait(port);
    }
}

impl Ports for MemPorts {
    fn read(&mut self, port: u16, at: u32) -> (u16, Access) {
        self.2 += 1;
        let v = self.io_read(port, at);
        (
            v,
            if port_wait(port) == 0 {
                Access::Done
            } else {
                Access::Waited
            },
        )
    }
    fn write(&mut self, port: u16, value: u16, at: u32) -> Access {
        self.2 += 1;
        self.io_write(port, value, at);
        if port_wait(port) == 0 {
            Access::Done
        } else {
            Access::Waited
        }
    }
    fn take_wait(&mut self) -> u64 {
        core::mem::take(&mut self.3)
    }
}

impl SynthBus {
    pub(super) fn new(mem: &Memory) -> SynthBus {
        SynthBus::sized(
            mem,
            Wide {
                words: 0x1_0000,
                lent: RAM_BYTES,
                whole: false,
            },
        )
    }

    /// A bus over `mem` whose internal RAM is `wide`'s.
    pub(super) fn sized(mem: &Memory, wide: Wide) -> SynthBus {
        let mut ram = vec![0u8; (wide.words as usize * 2).max(wide.lent)];
        for w in 0..wide.words {
            let [hi, lo] = mem.data_word(w).to_be_bytes();
            ram[(w as usize) * 2] = hi;
            ram[(w as usize) * 2 + 1] = lo;
        }
        SynthBus {
            ram,
            words: wide.words,
            lent: wide.lent,
            whole: wide.whole,
            far_ram: 0,
            far_refused: 0,
            fast_reads: 0,
            fast_writes: 0,
            mem: MemPorts(mem.clone(), Vec::new(), 0, 0, 0),
            log: Vec::new(),
            reads: 0,
            writes: 0,
            cache: None,
            word_wait: 0,
            copr: None,
            bus_errors: Vec::new(),
            went_on: None,
        }
    }

    pub(super) fn word(&self, w: u32) -> u16 {
        let w = w & 0x7F_FFFF;
        if w < self.words {
            u16::from_be_bytes([self.ram[w as usize * 2], self.ram[w as usize * 2 + 1]])
        } else {
            self.mem.0.data_word(w)
        }
    }
}

impl C55xBus for SynthBus {
    const CORE: ngfxe_cpu_c55x::CoreFacts = core_facts();
    const PLAIN_FETCH: Option<(u32, u32, u32)> = Some((0, 1 << 24, cache::WORD_WAIT));

    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        for (i, b) in buf.iter_mut().enumerate() {
            let a = (addr + i as u32) & 0xFF_FFFF;
            *b = if a < self.words * 2 {
                self.ram[a as usize]
            } else {
                self.mem.0.prog_byte(a)
            };
        }
        buf.len()
    }

    fn read(&mut self, word: u32, _: Origin) -> Result<u16, BusFault> {
        self.reads += 1;
        Ok(self.word(word))
    }

    fn write(&mut self, word: u32, value: u16, _: Origin) -> Result<(), BusFault> {
        self.writes += 1;
        let w = word & 0x7F_FFFF;
        if w < self.words {
            let [hi, lo] = value.to_be_bytes();
            self.ram[w as usize * 2] = hi;
            self.ram[w as usize * 2 + 1] = lo;
        } else {
            self.mem.0.set_data(w, value);
        }
        self.log.push(w);
        Ok(())
    }

    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        Ok(self.mem.io_read(port, at.pc))
    }

    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        self.mem.io_write(port, value, at.pc);
        Ok(())
    }

    fn bus_error(&mut self, e: &ngfxe_cpu_c55x::BusError) -> Result<(), BusFault> {
        self.bus_errors.push(*e);
        Ok(())
    }

    fn reads_on(&mut self, f: &ngfxe_cpu_c55x::LaterForm) -> Result<bool, BusFault> {
        Ok(self.went_on.as_mut().map(|told| told.push(*f)).is_some())
    }

    fn take_wait(&mut self) -> u64 {
        core::mem::take(&mut self.mem.3)
    }

    fn cacheable(&mut self, _: u32) -> bool {
        self.cache.is_some()
    }

    fn cache_burst(&mut self) -> u8 {
        self.cache.unwrap_or(0)
    }

    fn fill_wait(&mut self, addr: u32, bytes: u32) -> u64 {
        fill_ticks(addr, bytes)
    }

    /// Memory that waits where the code is cached and [`WAITS`] is set (then a bundle's set-up fetches and a return's
    /// loop context matter to the translation), else none.
    fn fetch_wait(&mut self, addr: u32, len: u32) -> u64 {
        if self.word_wait != 0 {
            u64::from(self.word_wait) * u64::from(len.div_ceil(2))
        } else if self.cache.is_some() && WAITS.get() {
            fill_ticks(addr, len)
        } else {
            0
        }
    }

    /// The case's coprocessor, if it has one (`copr`'s cases).
    fn copr(&mut self, op: &ngfxe_cpu_c55x::copr::CoprOp) -> Option<ngfxe_cpu_c55x::copr::CoprResult> {
        self.copr.as_mut().map(|c| c.run(op))
    }
}

impl ngfxe_emu_core::StepCrossing for SynthBus {}

impl Ram for SynthBus {
    fn with_parts(&mut self, f: &mut dyn FnMut(&mut [u8], &mut dyn Ports)) {
        let end = self.ram.len();
        let (near, far) = self.ram.split_at_mut(self.lent);
        let mut ports = SynthPorts {
            mem: &mut self.mem,
            cache: self.cache,
            far: (!self.whole).then_some(&*far),
            lent: self.lent,
            end: (self.words as usize * 2).min(end),
            far_ram: 0,
            far_refused: 0,
            copr: &mut self.copr,
        };
        f(near, &mut ports);
        self.far_ram += ports.far_ram;
        self.far_refused += ports.far_refused;
        // another page's words a block read: bus reads
        self.reads += core::mem::take(&mut self.mem.4);
    }

    fn counted(&mut self, reads: u64, writes: u64) {
        self.reads += reads;
        self.writes += writes;
        self.fast_reads += reads;
        self.fast_writes += writes;
    }
}

impl Ports for SynthPorts<'_> {
    fn read(&mut self, port: u16, at: u32) -> (u16, Access) {
        self.mem.read(port, at)
    }
    fn write(&mut self, port: u16, value: u16, at: u32) -> Access {
        self.mem.write(port, value, at)
    }
    fn take_wait(&mut self) -> u64 {
        self.mem.take_wait()
    }
    fn data_read(&mut self, word: u32, _: u32) -> (u16, Access) {
        let w = word & 0x7F_FFFF;
        let byte = w as usize * 2;
        let in_ram = (self.lent..self.end).contains(&byte);
        if in_ram && self.far.is_none() {
            self.far_refused += 1;
            return (0, Access::Refused);
        }
        self.mem.2 += 1;
        self.mem.4 += 1;
        if in_ram && let Some(far) = self.far {
            self.far_ram += 1;
            let at = byte - self.lent;
            return (u16::from_be_bytes([far[at], far[at + 1]]), Access::Done);
        }
        (self.mem.0.data_word(w), Access::Done)
    }
    fn cache_burst(&mut self) -> u8 {
        self.cache.unwrap_or(0)
    }
    fn fill(&mut self, addr: u32, bytes: u32) -> Option<u64> {
        self.cache.map(|_| fill_ticks(addr, bytes))
    }
    /// The bus's coprocessor, as the core's call reaches it (`C55xBus::copr`).
    fn copr(&mut self, op: &ngfxe_cpu_c55x::copr::CoprOp) -> Option<ngfxe_cpu_c55x::copr::CoprResult> {
        self.copr.as_mut().map(|c| c.run(op))
    }
}
