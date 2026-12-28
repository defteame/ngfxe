// SPDX-License-Identifier: MPL-2.0

//! `IDLE` on a chip that states its idle domains (`C55xBus::idle`): the core asks once an `IDLE`, waits where the CPU's
//! domain idles and goes on where it does not, whatever its page model's own rule says (`p_interrupt`'s
//! `idle_and_its_domains`).

mod support;

use ngfxe_cpu_c55x::{BareBus, BusFault, C55xBus, Config, CoreFacts, Lead3, Step, int_line};
use ngfxe_emu_core::{Origin, Processor};
use support::{Asm, CODE, core_with};

/// A chip on the bare bus: whether its configuration selects the CPU's domain, and the `IDLE`s it was told.
struct Chip {
    inner: BareBus,
    cpu: Option<bool>,
    idles: u32,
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
    fn idle(&mut self) -> Option<bool> {
        self.idles += 1;
        self.cpu
    }
}

impl ngfxe_emu_core::StepCrossing for Chip {}

/// `IDLE; MOV #1, AR1; NOP; NOP` on `cfg`, the chip answering `cpu`; interrupt 5 enabled, INTM set.
fn machine(cfg: Config, cpu: Option<bool>) -> (Lead3<Chip>, Chip) {
    let mut a = Asm::default();
    a.ins("01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None, &[]);
    a.ins("0011110E kkkkDDDD", &[(b'k', 1), (b'D', 9)], None, &[]);
    for _ in 0..2 {
        a.ins("0010000E", &[], None, &[]);
    }
    let (_, inner) = core_with(cfg, &a.bytes);
    let mut c = Lead3::new(cfg);
    c.force_pc(CODE);
    let r = c.regs_mut();
    // no request is taken before the program has set both stack pointers
    (r.ier[0], r.sp_init, r.ssp_init) = (1 << 5, true, true);
    (c, Chip { inner, cpu, idles: 0 })
}

#[test]
fn the_chips_domains_decide_whether_the_core_waits() {
    for cfg in [Config::rev2(), Config::lead3()] {
        // the CPU's domain not selected: the core goes on, the chip told once
        let (mut c, mut bus) = machine(cfg, Some(false));
        assert_eq!((c.step(&mut bus), c.regs().idle, bus.idles), (Step::Ran, false, 1));
        assert_eq!((c.step(&mut bus), c.regs().ar[1]), (Step::Ran, 1));
        // selected: it waits until an enabled request, and the wait asks nothing more
        let (mut c, mut bus) = machine(cfg, Some(true));
        assert_eq!((c.step(&mut bus), c.regs().idle, bus.idles), (Step::Ran, true, 1));
        assert_eq!((c.step(&mut bus), c.step(&mut bus)), (Step::Idle, Step::Idle));
        c.set_irq_inputs(int_line(5).unwrap());
        assert_eq!((c.step(&mut bus), c.regs().ar[1], bus.idles), (Step::Ran, 1, 1));
        assert!(bus.inner.ports().is_empty(), "ICR is the chip's to read");
    }
}

#[test]
fn a_chip_that_states_nothing_leaves_the_page_models_rule() {
    // the manuals' machine waits; the Lead3 reads ICR, 0 here, and goes on
    let (mut c, mut bus) = machine(Config::rev2(), None);
    assert_eq!((c.step(&mut bus), c.regs().idle), (Step::Ran, true));
    let (mut c, mut bus) = machine(Config::lead3(), None);
    assert_eq!((c.step(&mut bus), c.regs().idle), (Step::Ran, false));
    assert_eq!(bus.inner.ports()[&1].reads, 1);
}
