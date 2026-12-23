// SPDX-License-Identifier: MPL-2.0

//! **A loop over the machine's steps**: a bus of the internal RAM and one port whose word names the step it is read in,
//! and a loop that reads it in some of its bundles. The translator runs ahead over the steps
//! ([`Dispatcher::try_run_to`]), its links leading into blocks that reach the port, beside an interpreter that takes a
//! bundle at a time: a port read in another step than the interpreter's reads another word. The steps' length goes
//! from one cycle up, so that a step begins at every bundle of every block, the first and the last among them.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_cpu_c55x::{BusFault, C55xBus, Config, Lead3, Step};
use ngfxe_emu_core::{Origin, StepCrossing};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::table::Qual;
use ngfxe_xlat::exec::{Access, Executor};
use ngfxe_xlat_c55x::dispatch::{DispatchOptions, Dispatcher, Ram};
use ngfxe_xlat_c55x::frame::RAM_BYTES;
use ngfxe_xlat_c55x::front::{FrontOptions, IoMode, Unit};
use ngfxe_xlat_c55x::{C55x, Ports};

use crate::replay::{regs_diff, start_regs};

/// Where the loop lies (program bytes).
const CODE: u32 = 0x8000;
/// The steps' lengths, in cycles: from 1 to this.
const LONGEST: u64 = 24;
/// The bundles a case runs.
const BUNDLES: u64 = 400;

/// The machine's steps, all of one length, and the port beside them.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Steps {
    /// A step's length, in master ticks.
    len: u64,
    /// The step the machine is in.
    now: u64,
    /// The port's reads so far.
    reads: u64,
    /// Whether a run may cross to the next step.
    cross: bool,
}

impl Steps {
    /// The machine moves to the step holding `local`.
    const fn at(&mut self, local: u64) {
        self.now = local / self.len;
    }

    /// The current step's end.
    const fn end(&self) -> u64 {
        (self.now + 1) * self.len
    }

    /// The port's word: the step it is read in and the reads before.
    const fn word(&mut self) -> u16 {
        self.reads += 1;
        (self.now.wrapping_mul(0x101) + self.reads) as u16
    }

    fn crossed(&mut self, local: u64) -> Option<u64> {
        self.cross.then(|| {
            self.at(local);
            self.end()
        })
    }
}

impl Ports for Steps {
    fn read(&mut self, _: u16, _: u32) -> (u16, Access) {
        (self.word(), Access::Done)
    }
    fn write(&mut self, _: u16, _: u16, _: u32) -> Access {
        Access::Refused
    }
    fn yield_after_step(&mut self) -> bool {
        false
    }
    fn cross_step(&mut self, local: u64) -> Option<u64> {
        self.crossed(local)
    }
}

/// The bus: the internal RAM and the steps with their port.
struct StepBus {
    ram: Vec<u8>,
    steps: Steps,
}

impl C55xBus for StepBus {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        for (i, b) in buf.iter_mut().enumerate() {
            *b = self.ram.get(addr as usize + i).copied().unwrap_or(0);
        }
        buf.len()
    }
    fn read(&mut self, word: u32, _: Origin) -> Result<u16, BusFault> {
        let a = (word as usize & 0xFFFF) * 2;
        Ok(u16::from_be_bytes([self.ram[a], self.ram[a + 1]]))
    }
    fn write(&mut self, word: u32, value: u16, _: Origin) -> Result<(), BusFault> {
        let a = (word as usize & 0xFFFF) * 2;
        self.ram[a..a + 2].copy_from_slice(&value.to_be_bytes());
        Ok(())
    }
    fn io_read(&mut self, _: u16, _: Origin) -> Result<u16, BusFault> {
        Ok(self.steps.word())
    }
    fn io_write(&mut self, _: u16, _: u16, _: Origin) -> Result<(), BusFault> {
        Err(BusFault::Unmapped)
    }
}

impl StepCrossing for StepBus {
    fn cross_step(&mut self, local: u64) -> Option<u64> {
        self.steps.crossed(local)
    }
    fn may_cross(&mut self) -> bool {
        self.steps.cross
    }
}

impl Ram for StepBus {
    fn with_parts(&mut self, f: &mut dyn FnMut(&mut [u8], &mut dyn Ports)) {
        f(&mut self.ram, &mut self.steps);
    }
}

/// The loop, and where each of its bundles starts: port reads into T0 and T1, their sum in AC0 among plain additions,
/// a branch back.
fn program() -> (Vec<u8>, Vec<u32>) {
    const LOAD: &str = "1010DDDD MMMMMMMM";
    const ADD: &str = "0010010E SSSSDDDD";
    const ADD_K4: &str = "0100000E kkkkDDDD";
    const B_L7: &str = "0100101E 0LLLLLLL";
    // *AR1
    const PORT: u32 = 0x21;
    let (mut code, mut starts) = (Vec::new(), Vec::new());
    let mut ins = |bits: &str, fields: &[(u8, u32)], quals: &[Qual]| {
        starts.push(CODE + code.len() as u32);
        let enc = encode_bits(bits, fields, false, None, quals).unwrap_or_else(|e| panic!("{bits}: {e:?}"));
        code.extend_from_slice(enc.bytes());
        code.len() as u32
    };
    ins(LOAD, &[(b'D', 4), (b'M', PORT)], &[Qual::PortRead]);
    ins(ADD, &[(b'S', 4), (b'D', 0)], &[]);
    ins(ADD_K4, &[(b'k', 1), (b'D', 0)], &[]);
    ins(LOAD, &[(b'D', 5), (b'M', PORT)], &[Qual::PortRead]);
    ins(LOAD, &[(b'D', 4), (b'M', PORT)], &[Qual::PortRead]);
    ins(ADD, &[(b'S', 5), (b'D', 0)], &[]);
    ins(ADD_K4, &[(b'k', 2), (b'D', 0)], &[]);
    ins(ADD_K4, &[(b'k', 3), (b'D', 0)], &[]);
    let at = ins(ADD, &[(b'S', 4), (b'D', 0)], &[]);
    ins(B_L7, &[(b'L', 0x80 - (at + 2))], &[]);
    (code, starts)
}

/// What the cases did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stepped {
    /// The cases.
    pub cases: u64,
    /// Their bundles, and those blocks ran.
    pub bundles: u64,
    /// See [`Stepped::bundles`].
    pub in_blocks: u64,
    /// The links followed ([`ngfxe_xlat::frame::Head::hops`]).
    pub hops: u64,
    /// The steps crossed inside the runs.
    pub crossed: u64,
}

/// The loop's cases over `make`'s executors ([the module](self)): the registers, the counts, the time and the port's
/// reads as the interpreter's after every run, and a step begun at every bundle of the loop. `after` sees each case's
/// executor at its end.
///
/// # Errors
/// Where a case parted from the interpreter; a bundle no step began at.
pub fn check<E: Executor<C55x>>(make: &dyn Fn() -> E, after: &mut dyn FnMut(&E)) -> Result<Stepped, String> {
    let (code, starts) = program();
    let mut out = Stepped::default();
    let mut begun = alloc::vec![false; starts.len()];
    for cycles in 1..=LONGEST {
        for cross in [false, true] {
            for max_bundles in [2, 3, 64] {
                let case = Case {
                    cycles,
                    cross,
                    max_bundles,
                };
                let exec = case
                    .run(make(), &code, &starts, &mut begun, &mut out)
                    .map_err(|why| format!("{case:?}: {why}"))?;
                after(&exec);
            }
        }
    }
    match begun.iter().position(|b| !b) {
        Some(k) => Err(format!("no step began at {:06X}", starts[k])),
        None => Ok(out),
    }
}

/// A case: the steps' length in cycles, whether a run may cross them, the most bundles of a block.
#[derive(Clone, Copy, Debug)]
struct Case {
    cycles: u64,
    cross: bool,
    max_bundles: u32,
}

impl Case {
    fn world(self, code: &[u8]) -> (Box<Lead3<StepBus>>, StepBus) {
        let mut ram = alloc::vec![0u8; RAM_BYTES];
        ram[CODE as usize..CODE as usize + code.len()].copy_from_slice(code);
        let mut core: Box<Lead3<StepBus>> = Box::new(Lead3::new(Config::lead3()));
        start_regs(core.regs_mut());
        core.force_pc(CODE);
        let steps = Steps {
            len: self.cycles * core.clock().num,
            now: 0,
            reads: 0,
            cross: self.cross,
        };
        (core, StepBus { ram, steps })
    }

    fn run<E: Executor<C55x>>(
        self,
        exec: E,
        code: &[u8],
        starts: &[u32],
        begun: &mut [bool],
        out: &mut Stepped,
    ) -> Result<E, String> {
        let mut xl = Dispatcher::new(
            exec,
            DispatchOptions {
                hot: 1,
                min_start: 1,
                front: FrontOptions {
                    io: IoMode::FirstBundle,
                    unit: Unit::Cycles,
                    max_bundles: self.max_bundles,
                    ..FrontOptions::default()
                },
                ..DispatchOptions::default()
            },
        );
        let (mut a, mut ba) = self.world(code);
        let (mut b, mut bb) = self.world(code);
        out.cases += 1;
        let mut done = 0;
        while done < BUNDLES {
            let clock = *b.clock();
            bb.steps.at(clock.local);
            // the runs' limits fall anywhere in the loop too
            let limit = clock.local + (17 + done % 50) * clock.num;
            let edge = bb.steps.end().min(limit);
            let ran = xl.try_run_to(&mut b, &mut bb, limit, edge, None).unwrap_or(0);
            if ran == 0 && b.step(&mut bb) == Step::Stopped {
                return Err(format!("stopped: {:?}", b.stopped()));
            }
            for _ in 0..ran.max(1) {
                let local = a.clock().local;
                ba.steps.at(local);
                if local.is_multiple_of(ba.steps.len)
                    && let Some(k) = starts.iter().position(|&s| s == a.regs().pc)
                {
                    begun[k] = true;
                }
                let _ = a.step(&mut ba);
            }
            done += ran.max(1);
            out.in_blocks += ran;
            if a.regs() != b.regs()
                || a.instret() != b.instret()
                || a.cycles() != b.cycles()
                || a.clock() != b.clock()
                || ba.steps.reads != bb.steps.reads
                || ba.ram != bb.ram
            {
                return Err(format!(
                    "parted from the interpreter within {ran} bundle(s) to {done}: {:?}; the port's reads {} and {}",
                    regs_diff(b.regs(), a.regs()),
                    bb.steps.reads,
                    ba.steps.reads
                ));
            }
        }
        out.bundles += done;
        out.hops += xl.stats.hops;
        out.crossed += xl.stats.crossed;
        Ok(xl.exec)
    }
}
