// SPDX-License-Identifier: MPL-2.0

//! The MCU on programs made here behind page tables made here, its DSP held or on a program of its own; and the node's
//! sections compared at points of a run.

use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_emu_core::diag::DiagEvent;
use ngfxe_emu_core::{AgentId, Node, PhoneIo, Plain, StepNode, Time};
use ngfxe_emu_state::{Visitor, load, save};
use ngfxe_node_wd2::dsp_views;
use ngfxe_node_wd2::levers::{DSP_SAMPLE, MCU_BATCH, MCU_STRETCH, MCU_WAIT, QUIET_SOURCE};
use ngfxe_node_wd2::{NOR_SLOT, TIME_BASE, Wd2Builder, Wd2Node, Wd2Options, board_facts};

use super::Quiet;
use super::asm::Asm;

const TPS: u64 = TIME_BASE.master_hz() / TIME_BASE.step_hz();
/// The dies' addresses, and the SDRAM's.
pub(crate) const DIE1: u32 = 0x0200_0000;
pub(crate) const DIE2: u32 = 0x0400_0000;
/// The fourth, on the board with four ([`Program::four_dies`]).
pub(crate) const DIE3: u32 = 0x0600_0000;
const SDRAM: u32 = 0x0A00_0000;
/// The MCU's window onto the DSP's large RAM.
const DSP_MEM: u32 = 0x0C03_0000;
/// Where the programs count, and where the abort handlers do.
pub(crate) const COUNTS: u32 = 0x0A00_1000;
pub(crate) const ABORTS: u32 = 0x0A00_2000;
/// The first-level table, and the second-level ones after it.
const TABLE: u32 = 0x0A10_0000;
/// Physical memory the programs map as they like: 1 MiB apart.
pub(crate) const SPARE: u32 = 0x0A20_0000;

/// Access bits: none for User, reads for User, all; and none written by anyone, with c1's R set.
pub(crate) const PRIVILEGED: u32 = 1;
pub(crate) const USER_READS: u32 = 2;
pub(crate) const ALL: u32 = 3;
pub(crate) const READ_ONLY: u32 = 0;

/// Every domain a client.
pub(crate) const CLIENTS: u32 = 0x5555_5555;

/// A program with its tables and what lies in the dies beside it.
#[derive(Clone, Default)]
pub(crate) struct Program {
    /// The code, at the reset vector.
    pub(crate) code: Vec<u32>,
    /// Words of the dies, by address.
    pub(crate) nor: Vec<(u32, u32)>,
    /// Words of the SDRAM, by address: the tables.
    pub(crate) sdram: Vec<(u32, u32)>,
    /// The DSP's code, entered from its reset vector ([`DSP_CODE`]); none: the DSP stays held.
    pub(crate) dsp: Vec<u8>,
    /// The MCU's clock, where the board names one; none: the default.
    pub(crate) mcu_hz: Option<u64>,
    /// The host's threads, for a translator that makes its blocks away; none: made on the node's.
    pub(crate) accel: Accel,
    /// Parts the board fits beside its own.
    pub(crate) more: Vec<&'static ngfxe_desc::Part>,
    four: bool,
    coarse: u32,
}

/// Where the DSP's code lies, as its program byte.
pub(crate) const DSP_CODE: u32 = dsp_views::LARGE_RAM + 0x100;

/// The place of the first-level entry of `va`.
pub(crate) const fn first(va: u32) -> u32 {
    TABLE + (va >> 20 << 2)
}

/// A small page's second-level entry.
pub(crate) const fn page(pa: u32, ap: u32) -> u32 {
    pa | (ap * 0x55) << 4 | 2
}

impl Program {
    /// Everything at its own address, for all, in domain 0.
    pub(crate) fn new(code: Vec<u32>) -> Program {
        let mut p = Program {
            code,
            coarse: TABLE + 0x4000,
            ..Program::default()
        };
        for (at, mb) in [(0, 16), (DIE1, 16), (DIE2, 8), (SDRAM, 16), (0x0C00_0000, 2)] {
            for k in 0..mb {
                p.section(at + (k << 20), at + (k << 20), 0);
            }
        }
        p
    }
    /// The program on the board with four dies of 8 MiB, the fourth at its own address too.
    pub(crate) fn four_dies(mut self) -> Program {
        self.four = true;
        for k in 0..8 {
            self.section(DIE3 + (k << 20), DIE3 + (k << 20), 0);
        }
        self
    }
    /// The megabyte at `va` on `pa`, for all, in `domain`.
    pub(crate) fn section(&mut self, va: u32, pa: u32, domain: u32) -> &mut Program {
        self.sdram.push((first(va), pa | ALL << 10 | domain << 5 | 2));
        self
    }
    /// The megabyte at `va` in small pages, the first ones `pages` (0: none there), in `domain`; the place of its
    /// second-level table.
    pub(crate) fn pages(&mut self, va: u32, domain: u32, pages: &[u32]) -> u32 {
        let at = self.coarse;
        self.coarse += 0x400;
        self.sdram.push((first(va), at | domain << 5 | 1));
        for (k, &p) in pages.iter().enumerate() {
            self.sdram.push((at + 4 * k as u32, p));
        }
        at
    }
    /// The node with this program.
    pub(crate) fn build(&self) -> Wd2Node {
        let r = super::board::node(self.mcu_hz, self.four, &self.more);
        let facts = board_facts(&r).unwrap();
        let mut slot = vec![0xFF; facts.nor_bytes()];
        let code = self.code.iter().enumerate().map(|(k, w)| (4 * k as u32, *w));
        for (a, w) in code.chain(self.nor.iter().copied()) {
            slot[facts.slot_offset(a).unwrap()..][..4].copy_from_slice(&w.to_le_bytes());
        }
        let mut media = LaidMedia::default();
        media.media.push(LaidMedium {
            slot: NOR_SLOT,
            bytes: slot.into_boxed_slice(),
        });
        let mut n = Wd2Builder::build(
            &r,
            &NodeBuildOptions::default(),
            &Wd2Options::default(),
            Box::new(Quiet),
            media,
            &self.accel,
        )
        .unwrap();
        let f = n.fab_mut();
        let ram = f.view.region(f.view.region_at(SDRAM).unwrap()).unwrap();
        let ram = f.mem.stores.bytes_mut(ram.backing.unwrap().store);
        for &(a, w) in &self.sdram {
            ram[(a - SDRAM) as usize..][..4].copy_from_slice(&w.to_le_bytes());
        }
        if !self.dsp.is_empty() {
            let ram = f.view.region(f.view.region_at(DSP_MEM).unwrap()).unwrap();
            let ram = f.mem.stores.bytes_mut(ram.backing.unwrap().store);
            ram[(DSP_CODE - dsp_views::LARGE_RAM) as usize..][..self.dsp.len()].copy_from_slice(&self.dsp);
            // B to it
            let to = DSP_CODE.to_be_bytes();
            ram[dsp_views::RESET_IN_RAM as usize..][..4].copy_from_slice(&[0x6A, to[1], to[2], to[3]]);
        }
        n
    }
}

/// The program's head: the vectors with their handlers, then the tables taken up under `dacr` and the MMU turned on
/// with c1's R bit. An abort is counted at [`ABORTS`], its address and status summed beside; a data abort goes on after
/// its instruction, a prefetch abort at r12. The interrupt's handler acknowledges Timer1 at r12 with r9, counts r7
/// at [`COUNTS`] + 0x20 and sums in its own r13 where it was taken.
pub(crate) fn head(dacr: u32) -> Asm {
    use ngfxe_ip_wd2::systimer::{STATE, STRIDE};
    head_with(dacr, 0xE58C_9000 | (STRIDE + STATE)) // STR r9, [r12, #STATE1]
}

/// [`head`] with the instruction `ack` for the acknowledge.
pub(crate) fn head_with(dacr: u32, ack: u32) -> Asm {
    let mut m = Asm::default();
    m.b(0xEA, "start").b(0xEA, "stay").b(0xEA, "stay").b(0xEA, "fetch");
    m.b(0xEA, "data")
        .b(0xEA, "stay")
        .b(0xEA, "irq")
        .label("stay")
        .b(0xEA, "stay");
    let count = |m: &mut Asm, at: u32, status: &[u32]| {
        m.lit(13, ABORTS)
            .op(0xE88D_0003) // STMIA r13, {r0, r1}
            .op(0xE59D_0020 | at) // LDR r0, [r13, #at]
            .op(0xE280_0001) // ADD r0, r0, #1
            .op(0xE58D_0020 | at);
        for (k, &reg) in status.iter().enumerate() {
            let at = 0x28 + 4 * k as u32;
            m.op(0xEE10_1F10 | reg << 16) // MRC p15, 0, r1, creg, c0, 0
                .op(0xE59D_0000 | at)
                .op(0xE080_0001) // ADD r0, r0, r1
                .op(0xE58D_0000 | at);
        }
        m.op(0xE89D_0003); // LDMIA r13, {r0, r1}
    };
    count(m.label("fetch"), 4, &[]);
    m.op(0xE1B0_F00C); // MOVS pc, r12
    count(m.label("data"), 0, &[5, 6]);
    m.op(0xE25E_F004); // SUBS pc, lr, #4
    m.label("irq")
        .op(0xE08D_D00E) // ADD r13, r13, lr
        .op(ack)
        .op(0xE287_7001) // ADD r7, r7, #1
        .op(0xE582_7020) // STR r7, [r2, #0x20]
        .op(0xE25E_F004)
        .label("start")
        .lit(0, TABLE)
        .op(0xEE02_0F10) // c2
        .lit(0, dacr)
        .op(0xEE03_0F10) // c3
        .op(0xEE08_0F17) // the TLB emptied
        .op(0xEE11_0F10) // MRC p15, 0, r0, c1, c0, 0
        .op(0xE380_0C02) // ORR r0, r0, #0x200
        .op(0xE380_0001) // ORR r0, r0, #1
        .op(0xEE01_0F10)
        .lit(2, COUNTS);
    for _ in 0..4 {
        m.op(0xE1A0_0000);
    }
    m
}

/// Runs to step `until` as the machine does, batches where it would ask for one and the DSP's steps where it runs.
pub(crate) fn run(n: &mut Wd2Node, until: u64) {
    run_said(n, until, &mut Vec::new());
}

/// [`run`], what the node says added to `said`.
pub(crate) fn run_said(n: &mut Wd2Node, until: u64, said: &mut Vec<DiagEvent>) {
    while n.clock().steps < until {
        let p = if n.core().waiting() || n.agents()[1].gate().is_open() {
            Plain::default()
        } else {
            n.run_plain(AgentId(0), until, &[])
        };
        if p.steps == 0 {
            let b = Time(n.clock().now.0 + TPS);
            let _ = n.run_agent(AgentId(0), b);
            if n.agents()[1].gate().is_open() {
                let _ = n.run_agent(AgentId(1), b);
            }
            n.device_phase(b);
        }
        assert_eq!((p.halt, n.take_stop()), (None, None));
        assert!(
            p.steps == 0 || p.tail || !n.core().waiting(),
            "a batch that ends asleep asks for the step's tail"
        );
        n.take_diags(said);
    }
    assert_eq!((n.clock().steps, n.clock().now.0), (until, until * TPS));
}

struct Section<'a>(&'a mut Wd2Node, usize);

impl ngfxe_emu_state::Visit for Section<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.0.visit_section(self.1, v);
    }
}

/// Every section's bytes, the dies' among them.
pub(crate) fn state(n: &mut Wd2Node) -> Vec<(String, Vec<u8>)> {
    let names: Vec<String> = n.sections().iter().map(|d| format!("{:?}", d.name)).collect();
    names
        .into_iter()
        .enumerate()
        .map(|(i, name)| (name, save("test", &mut Section(n, i)).unwrap()))
        .collect()
}

/// `state` loaded into the node.
pub(crate) fn restore(n: &mut Wd2Node, state: &[(String, Vec<u8>)]) {
    for (i, (_, bytes)) in state.iter().enumerate() {
        load("test", &mut Section(n, i), bytes).unwrap();
    }
    n.loaded();
}

/// The batch and what goes with it, without the wait's rule and with it.
const BATCH: &[&str] = &[QUIET_SOURCE, MCU_BATCH, DSP_SAMPLE];
const WAIT: &[&str] = &[QUIET_SOURCE, MCU_BATCH, DSP_SAMPLE, MCU_WAIT];

/// The node with the batch and the stretch.
pub(crate) fn stretched(p: &Program) -> Wd2Node {
    let n = with(p, WAIT);
    on(n, &[MCU_STRETCH])
}

fn on(mut n: Wd2Node, switches: &[&str]) -> Wd2Node {
    for name in switches {
        assert!(n.set_speed(name, true), "{name}");
    }
    n
}

fn with(p: &Program, switches: &[&str]) -> Wd2Node {
    on(p.build(), switches)
}

/// The node step by step; then the batch alone, and with the stretch without the wait's rule and with it.
pub(crate) fn sides(p: &Program) -> [Wd2Node; 4] {
    [
        p.build(),
        with(p, WAIT),
        on(with(p, BATCH), &[MCU_STRETCH]),
        stretched(p),
    ]
}

/// Whether two nodes are the same, section by section.
#[track_caller]
pub(crate) fn alike(want: &[(String, Vec<u8>)], n: &mut Wd2Node, what: &str) {
    for (w, g) in want.iter().zip(state(n)) {
        assert!(*w == g, "section {} differs, {what}", w.0);
    }
}

/// The program on each of the [`sides`], every section the same at each of `points`; the stretches took at least
/// `least` whole steps of them. The nodes.
#[track_caller]
pub(crate) fn same(p: &Program, points: &[u64], least: u64) -> [Wd2Node; 4] {
    let mut all = sides(p);
    for &at in points {
        level(&mut all, at);
    }
    in_stretches(&all, least);
    all
}

/// The [`sides`] run to `at`, every section the same there.
#[track_caller]
pub(crate) fn level(all: &mut [Wd2Node; 4], at: u64) {
    let [slow, others @ ..] = all;
    run(slow, at);
    let want = state(slow);
    for (i, n) in others.iter_mut().enumerate() {
        run(n, at);
        alike(&want, n, &format!("step {at}, side {}", i + 1));
    }
}

/// The stretches took at least `least` whole steps where they are on, and none elsewhere.
#[track_caller]
pub(crate) fn in_stretches(all: &[Wd2Node; 4], least: u64) {
    for (i, n) in all.iter().enumerate() {
        let (runs, steps) = n.mcu_stretches();
        if i < 2 {
            assert_eq!((runs, steps), (0, 0));
        } else {
            assert!(steps >= least, "side {i}: {steps} step(s) in {runs} stretch(es)");
        }
    }
}

/// The translator's switches: its lockstep, and on its own with and without its resume points.
pub(crate) const CHECK: &[&str] = &["mcu-xlat.here", "mcu-xlat.hot-4", "mcu-xlat.check"];
pub(crate) const ON: &[&str] = &["mcu-xlat.here", "mcu-xlat.hot-4", "mcu-xlat"];
const FLAT: &[&str] = &["mcu-xlat.here", "mcu-xlat.hot-2", "mcu-xlat.flat", "mcu-xlat"];

/// The node with the batch and `more`.
pub(crate) fn fast(p: &Program, more: &[&str]) -> Wd2Node {
    on(with(p, WAIT), more)
}

/// [`fast`] with the translator's part `off` left out.
pub(crate) fn fast_without(p: &Program, off: &str, more: &[&str]) -> Wd2Node {
    let mut n = with(p, WAIT);
    assert!(n.set_speed(off, false), "{off}");
    on(n, more)
}

/// The poll detector and the bus's counts of the MCU's side.
pub(crate) fn seen(n: &Wd2Node) -> String {
    let c = n.fab().view.counters();
    format!("{:?}, {} read(s), {} write(s)", n.fab().obs.poll, c.n_reads, c.n_writes)
}

/// The number before `what` in the translator's report.
#[track_caller]
pub(crate) fn said_count(said: &str, what: &str) -> u64 {
    let at = said.find(what).unwrap_or_else(|| panic!("no {what} in {said}"));
    said[..at].rsplit(' ').next().and_then(|v| v.parse().ok()).unwrap()
}

/// The program step by step against the stretch with the translator each way, every section the same at each of
/// `points`; the translator ran at least `least` instructions, and its lockstep found nothing. The node step by step.
#[track_caller]
pub(crate) fn same_translated(p: &Program, points: &[u64], least: u64) -> Wd2Node {
    let mut slow = p.build();
    let mut others = [CHECK, ON, FLAT].map(|more| fast(p, more));
    for &at in points {
        run(&mut slow, at);
        let want = state(&mut slow);
        let looked = seen(&slow);
        for (i, n) in others.iter_mut().enumerate() {
            run(n, at);
            if let Some((_, differ)) = n.mcu_xlat_checks() {
                assert_eq!(differ, 0, "{}", n.mcu_xlat_report().unwrap());
            }
            alike(&want, n, &format!("step {at}, run {i}"));
            assert_eq!(seen(n), looked, "step {at}, run {i}");
        }
    }
    for n in &others {
        let ran = n.mcu_xlat_ran().unwrap();
        assert!(
            ran >= least,
            "{ran} instruction(s) translated\n{}",
            n.mcu_xlat_report().unwrap()
        );
    }
    slow
}

/// The word at physical `pa`.
pub(crate) fn word(n: &Wd2Node, pa: u32) -> u32 {
    n.fab().word(pa).unwrap()
}
