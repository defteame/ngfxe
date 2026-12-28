// SPDX-License-Identifier: MPL-2.0

//! A bus hears of each change of `MPNMC` (`C55xBus::rom_mode`), at the end of the bundle that made it, and of nothing
//! else.

mod support;

use ngfxe_cpu_c55x::{BareBus, BusFault, C55xBus, Config, CoreFacts, Lead3, Mode, Step};
use ngfxe_emu_core::Origin;
use support::{Asm, CODE, core_with};

/// A bus with a boot ROM: how often it was told.
struct Chip {
    inner: BareBus,
    told: u32,
}

impl C55xBus for Chip {
    const CORE: CoreFacts = BareBus::CORE;

    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.inner.fetch(addr, buf)
    }
    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        self.inner.read(word, at)
    }
    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        self.inner.write(word, value, at)
    }
    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        self.inner.io_read(port, at)
    }
    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        self.inner.io_write(port, value, at)
    }
    fn rom_mode(&mut self) {
        self.told += 1;
    }
}

impl ngfxe_emu_core::StepCrossing for Chip {}

#[test]
fn a_change_is_told_once_and_a_write_of_the_same_value_never() {
    let mut a = Asm::default();
    // `BSET k4, ST3_55` and `BCLR k4, ST3_55`, bit 6
    for set in [true, true, false, false, true] {
        let bits = if set { "0100011E kkkk0111" } else { "0100011E kkkk0110" };
        a.ins(bits, &[(b'k', 6)], None, &[]);
    }
    let cfg = Config::rev2();
    let (_, inner) = core_with(cfg, &a.bytes);
    let mut bus = Chip { inner, told: 0 };
    let mut c = Lead3::new(cfg);
    c.force_pc(CODE);
    let mut seen = Vec::new();
    for _ in 0..5 {
        assert_eq!(c.step(&mut bus), Step::Ran);
        seen.push((c.mode(Mode::Mpnmc), bus.told));
    }
    assert_eq!(seen, [(true, 1), (true, 1), (false, 2), (false, 2), (true, 3)]);
}
