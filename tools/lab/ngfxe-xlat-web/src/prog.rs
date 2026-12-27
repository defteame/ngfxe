// SPDX-License-Identifier: MPL-2.0

//! What the program legs share (`copr`, `mmr`, `rptcc`): a small generator and the encoder's rows appended to a
//! program; for the front end's legs (`mmr`, `rptcc`) a bus of the A-DSP's RAM alone and the lockstep of a case over the
//! browser executor against a shadow interpreter, after every block and step.

use ngfxe_cpu_c55x::{BusError, BusFault, C55xBus, Lead3, Step};
use ngfxe_emu_core::Origin;
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::table::Qual;
use ngfxe_xlat_c55x::dispatch::{DispatchOptions, Dispatcher, Ram};
use ngfxe_xlat_c55x::front::{FrontOptions, Unit};
use ngfxe_xlat_c55x::{C55x, NoPorts, Ports, Ram80K};
use ngfxe_xlat_testkit::replay::regs_diff;
use ngfxe_xlat_wasm::exec::{Waiting, WasmExec, WasmOptions};
use ngfxe_xlat_wasm::js::JsHost;

/// A small generator: xorshift64*.
pub(crate) struct Rng(pub(crate) u64);

impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub(crate) fn bits(&mut self, n: u32) -> u32 {
        (self.next() >> (64 - n)) as u32
    }
    /// One of 0 and 1.
    pub(crate) fn bit(&mut self) -> u32 {
        self.bits(1)
    }
}

/// Appends a row's encoding.
pub(crate) fn ins(out: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)], e: bool, quals: &[Qual]) {
    let enc = encode_bits(bits, fields, e, None, quals).unwrap_or_else(|err| panic!("{bits}: {err:?}"));
    out.extend_from_slice(enc.bytes());
}

/// A bus of the A-DSP's RAM alone, its 80 K words in the window: no ports.
#[derive(Clone)]
pub(crate) struct RamBus {
    pub(crate) ram: Vec<u8>,
    ports: NoPorts,
    /// The bus errors the core went on from, since last taken.
    pub(crate) bus_errors: Vec<BusError>,
}

impl RamBus {
    pub(crate) fn new(ram: Vec<u8>) -> RamBus {
        RamBus {
            ram,
            ports: NoPorts,
            bus_errors: Vec::new(),
        }
    }
}

impl C55xBus for RamBus {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        for (i, b) in buf.iter_mut().enumerate() {
            *b = self.ram.get((addr as usize + i) & 0xFF_FFFF).copied().unwrap_or(0);
        }
        buf.len()
    }
    fn read(&mut self, word: u32, _: Origin) -> Result<u16, BusFault> {
        let a = (word & 0x7F_FFFF) as usize * 2;
        match self.ram.get(a..a + 2) {
            Some(b) => Ok(u16::from_be_bytes([b[0], b[1]])),
            None => Err(BusFault::Unmapped),
        }
    }
    fn write(&mut self, word: u32, value: u16, _: Origin) -> Result<(), BusFault> {
        let a = (word & 0x7F_FFFF) as usize * 2;
        match self.ram.get_mut(a..a + 2) {
            Some(b) => {
                b.copy_from_slice(&value.to_be_bytes());
                Ok(())
            }
            None => Err(BusFault::Unmapped),
        }
    }
    fn io_read(&mut self, _: u16, _: Origin) -> Result<u16, BusFault> {
        Err(BusFault::Unmapped)
    }
    fn io_write(&mut self, _: u16, _: u16, _: Origin) -> Result<(), BusFault> {
        Err(BusFault::Unmapped)
    }
    fn bus_error(&mut self, e: &BusError) -> Result<(), BusFault> {
        self.bus_errors.push(*e);
        Ok(())
    }
}

impl Ram for RamBus {
    fn with_parts(&mut self, f: &mut dyn FnMut(&mut [u8], &mut dyn Ports)) {
        f(&mut self.ram, &mut self.ports);
    }
}

impl ngfxe_emu_core::StepCrossing for RamBus {}

/// What a leg's cases did.
#[derive(Default)]
pub(crate) struct Tally {
    pub(crate) cases: u64,
    /// The bundles run, to each case's end or stop.
    pub(crate) steps: u64,
    /// Those blocks ran.
    pub(crate) in_blocks: u64,
    /// The cases that stopped (alike on both sides).
    pub(crate) stopped: u64,
    /// The bus errors raised (alike on both sides).
    pub(crate) bus_errors: u64,
}

/// Case `k` (its core and bus from `world`, made twice: the shadow's and the translator's) over the browser executor for
/// `steps` bundles, in lockstep with the interpreter: where no block runs both step; after every block and step the
/// registers, the counts, the cycles, the local time, the tripwires, the memory and the bus errors compared. A stop
/// ends the case, the same stop on both sides. The dispatcher's options vary by case as the native suites vary them.
pub(crate) fn lockstep(
    k: u64,
    steps: u64,
    world: &dyn Fn() -> (Box<Lead3<RamBus>>, RamBus),
    t: &mut Tally,
) -> Result<(), String> {
    let host = JsHost::<C55x<Ram80K>>::new().map_err(|e| format!("no browser executor here: {e:?}"))?;
    let exec = WasmExec::new(
        host,
        WasmOptions {
            batch: 1,
            waiting: Waiting::Interpret,
            ..WasmOptions::default()
        },
    );
    let options = DispatchOptions {
        hot: 1,
        chain: k.is_multiple_of(2),
        front: FrontOptions {
            segment: [8, 2, 1, 0][(k / 4 % 4) as usize],
            unit: if k % 3 == 2 { Unit::Cycles } else { Unit::Bundles },
            resumes: !k.is_multiple_of(5),
            link_rechecks: k / 3 % 2 == 1,
            ..FrontOptions::default()
        },
        ..DispatchOptions::default()
    };
    let mut xl = Dispatcher::<_, Ram80K>::of(exec, options);
    let (mut a, mut ba) = world();
    let (mut b, mut bb) = world();
    t.cases += 1;
    let mut i = 0;
    while i < steps {
        let ran = xl.try_run(&mut b, &mut bb, steps - i, None).unwrap_or(0);
        if ran > 0 {
            t.in_blocks += ran;
            for _ in 0..ran {
                let _ = a.step(&mut ba);
            }
        } else {
            let (sa, sb) = (a.step(&mut ba), b.step(&mut bb));
            if sa != sb {
                return Err(format!("case {k}: outcomes {sa:?} / {sb:?} at bundle {i}"));
            }
            if sa == Step::Stopped {
                if a.stopped() != b.stopped() {
                    return Err(format!("case {k}: stops {:?} / {:?}", a.stopped(), b.stopped()));
                }
                t.stopped += 1;
                t.steps += i + 1;
                return Ok(());
            }
        }
        i += ran.max(1);
        let [ea, eb] = [&mut ba, &mut bb].map(|x| core::mem::take(&mut x.bus_errors));
        t.bus_errors += eb.len() as u64;
        if ea != eb
            || a.regs() != b.regs()
            || a.instret() != b.instret()
            || a.cycles() != b.cycles()
            || a.local() != b.local()
            || a.tripwires() != b.tripwires()
            || ba.ram != bb.ram
        {
            return Err(format!(
                "case {k}: parted from the interpreter at bundle {i}, pc {:06X} ({}): {:?}; instret {}/{}, cycles \
                 {}/{}, the memory the same: {}, bus errors {eb:?}/{ea:?}",
                b.regs().pc,
                if ran > 0 { "after a block" } else { "after a step" },
                regs_diff(b.regs(), a.regs()),
                b.instret(),
                a.instret(),
                b.cycles(),
                a.cycles(),
                ba.ram == bb.ram
            ));
        }
    }
    t.steps += steps;
    Ok(())
}
