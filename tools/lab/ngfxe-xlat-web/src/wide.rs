// SPDX-License-Identifier: MPL-2.0

//! **The 80 K preset's browser leg**: a window past page 0 over the browser executor — blocks lowered to wasm with the
//! preset's mask, attribute table and mirror, compiled by the engine that runs this module and called through its
//! function table (`JsHost<C55x<Ram80K>>`), each held to a shadow interpreter after every block. Three loops: a read and
//! a write of page 1, which blocks make through the lent bytes; the same over the window's words past the RAM, left to
//! the interpreter by their attributes; code past page 0 that rewrites itself on every pass. No recorded world: nothing
//! else runs on this preset, so no firmware is needed.

use ngfxe_cpu_c55x::{BusFault, C55xBus, Config, Lead3};
use ngfxe_emu_core::Origin;
use ngfxe_xlat_c55x::dispatch::{DispatchOptions, Dispatcher, Ram};
use ngfxe_xlat_c55x::{C55x, Geometry, NoPorts, Ports, Ram80K};
use ngfxe_xlat_testkit::replay::start_regs;
use ngfxe_xlat_wasm::exec::{Waiting, WasmExec, WasmOptions};
use ngfxe_xlat_wasm::js::JsHost;
use wasm_bindgen::prelude::wasm_bindgen;

/// The bundles a loop runs.
const STEPS: u64 = 4_000;

/// `MOV *AR0 << #16, AC0; MOV T0, *AR1; ADD #1, T0; B` back.
const DATA: &[u8] = &[0xB0, 0x01, 0xC4, 0x21, 0x40, 0x14, 0x4A, 0x78, 0x20, 0x20];

/// `XOR T1, T0; MOV T0, *AR0; NOP; NOP; ADD #1, AC0; B` back: `AR0` that `ADD`'s word, T0 alternating between it and
/// `ADD #1, AC3`, so that the passes run the two in turn.
const REWRITE: &[u8] = &[0x2C, 0x54, 0xC4, 0x01, 0x20, 0x20, 0x40, 0x10, 0x4A, 0x76, 0x20, 0x20];

/// A loop: where it lies, its code, its pointers in page 1 and its T0 and T1; whether blocks are to reach its data
/// through the lent bytes.
struct Case {
    name: &'static str,
    at: u32,
    code: &'static [u8],
    ar: [u16; 2],
    t: [u16; 2],
    fast: bool,
}

const CASES: [Case; 3] = [
    Case {
        name: "page 1 read and written",
        at: 0x8000,
        code: DATA,
        ar: [0x1000, 0x1001],
        t: [1, 0],
        fast: true,
    },
    Case {
        name: "the words past the RAM",
        at: 0x8000,
        code: DATA,
        ar: [0x4100, 0x4101],
        t: [1, 0],
        fast: false,
    },
    Case {
        name: "code past page 0, rewritten by itself",
        at: 0x2_0200,
        code: REWRITE,
        ar: [0x0103, 0],
        t: [0x4010, 3],
        fast: false,
    },
];

/// A bus of an 80 K-word RAM in its window, and the words the window holds past it.
#[derive(Clone)]
struct Bus {
    ram: Vec<u8>,
    past: Vec<u16>,
    ports: NoPorts,
    fast_reads: u64,
    fast_writes: u64,
}

impl Bus {
    fn word(&self, w: u32) -> u16 {
        let w = w & 0x7F_FFFF;
        if w < Ram80K::RAM_WORDS {
            let a = w as usize * 2;
            u16::from_be_bytes([self.ram[a], self.ram[a + 1]])
        } else {
            self.past[w as usize & 0xFFFF]
        }
    }
}

impl C55xBus for Bus {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        for (i, b) in buf.iter_mut().enumerate() {
            *b = self.ram.get((addr as usize + i) & 0xFF_FFFF).copied().unwrap_or(0);
        }
        buf.len()
    }
    fn read(&mut self, word: u32, _: Origin) -> Result<u16, BusFault> {
        Ok(self.word(word))
    }
    fn write(&mut self, word: u32, value: u16, _: Origin) -> Result<(), BusFault> {
        let w = word & 0x7F_FFFF;
        if w < Ram80K::RAM_WORDS {
            let a = w as usize * 2;
            self.ram[a..a + 2].copy_from_slice(&value.to_be_bytes());
        } else {
            self.past[w as usize & 0xFFFF] = value;
        }
        Ok(())
    }
    fn io_read(&mut self, _: u16, _: Origin) -> Result<u16, BusFault> {
        Err(BusFault::Unmapped)
    }
    fn io_write(&mut self, _: u16, _: u16, _: Origin) -> Result<(), BusFault> {
        Err(BusFault::Unmapped)
    }
}

impl Ram for Bus {
    fn with_parts(&mut self, f: &mut dyn FnMut(&mut [u8], &mut dyn Ports)) {
        f(&mut self.ram, &mut self.ports);
    }
    fn counted(&mut self, reads: u64, writes: u64) {
        self.fast_reads += reads;
        self.fast_writes += writes;
    }
}

impl ngfxe_emu_core::StepCrossing for Bus {}

/// `c`'s core and bus.
fn world(c: &Case) -> (Box<Lead3<Bus>>, Bus) {
    let mut ram = vec![0u8; Ram80K::WINDOW_BYTES];
    let at = c.at as usize;
    ram[at..at + c.code.len()].copy_from_slice(c.code);
    let mut core: Box<Lead3<Bus>> = Box::new(Lead3::new(Config::lead3()));
    {
        let r = core.regs_mut();
        start_regs(r);
        r.mdp05 = 1;
        r.ar[0] = c.ar[0];
        r.ar[1] = c.ar[1];
        r.t[0] = c.t[0];
        r.t[1] = c.t[1];
    }
    core.force_pc(c.at);
    let bus = Bus {
        ram,
        past: vec![0; 0x1_0000],
        ports: NoPorts,
        fast_reads: 0,
        fast_writes: 0,
    };
    (core, bus)
}

/// `c` over the browser executor, in lockstep with the interpreter: what it did, as a line.
fn lockstep(c: &Case) -> Result<String, String> {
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
        ..DispatchOptions::default()
    };
    let mut xl = Dispatcher::<_, Ram80K>::of(exec, options);
    let (mut a, mut ba) = world(c);
    let (mut b, mut bb) = world(c);
    let (mut i, mut ran) = (0, 0);
    while i < STEPS {
        let n = xl.try_run(&mut b, &mut bb, STEPS - i, None).unwrap_or(0);
        ran += n;
        if n == 0 {
            let _ = b.step(&mut bb);
        }
        for _ in 0..n.max(1) {
            let _ = a.step(&mut ba);
        }
        i += n.max(1);
        if a.regs() != b.regs() || a.cycles() != b.cycles() || ba.ram != bb.ram || ba.past != bb.past {
            return Err(format!(
                "{}: parted from the interpreter at bundle {i}, pc {:06X}",
                c.name,
                b.regs().pc
            ));
        }
    }
    let (reads, writes) = (bb.fast_reads, bb.fast_writes);
    if c.fast && (reads < 900 || writes < 900) {
        return Err(format!(
            "{}: {reads} reads, {writes} writes through the lent bytes",
            c.name
        ));
    }
    if !c.fast && reads != 0 {
        return Err(format!("{}: {reads} reads through the lent bytes", c.name));
    }
    if ran == 0 {
        return Err(format!("{}: no block ran", c.name));
    }
    Ok(format!(
        "{}: exact; {ran} of {STEPS} bundles in blocks, {reads} reads and {writes} writes through the lent bytes",
        c.name
    ))
}

/// The loops over the wasm executor, as a JSON line `{"kind":"wide","ok":…,"lines":[…],"failed":…}`.
#[wasm_bindgen]
#[allow(unreachable_pub, reason = "a wasm-bindgen export: the module's, not the crate's")]
#[must_use]
pub fn wide_gate() -> String {
    let mut lines = Vec::new();
    let mut failed = None;
    for c in &CASES {
        match lockstep(c) {
            Ok(l) => lines.push(l),
            Err(why) => {
                failed = Some(why);
                break;
            }
        }
    }
    crate::gate_json("wide", &lines, failed.as_deref())
}
