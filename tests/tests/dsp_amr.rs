// SPDX-License-Identifier: MPL-2.0

//! The DSP's AMR encoder and decoder, taken from the LLE machine where the voice recorder opens them and run alone on
//! the bare harness, held bit for bit to the 3GPP reference on the TS 26.074 test sequences (firmware trials on family
//! A's dies; each skipped without its die or the oracle). Family B's dies are not registered: no client of the speech
//! server opens the codec there (`lle_speech`'s docs).
//!
//! `NGFXE_ORACLE_AMR`: the 26.074 test sequences' `seq` folder, outside the tree: `T_INP/Tnn.INP` (the input, 16-bit
//! PCM), `T_<mode>/Tnn_<mode>.COD` (the reference encoder's frames: 250 words a frame, the TX type, 244 bit words, the
//! mode, four more) and `.OUT` (the reference decoder's speech). Read at run time; nothing of it is copied.
//!
//! The drivers \[C: the firmware's code, read; the machine's runs\]: the voice recorder's speech server calls an encode
//! driver five times for each 20 ms frame, phase 0–4 in `*SP(6)`: the frame's LPC analysis and its four subframes, the
//! bits packed at the last (each parameter's bits most significant first, the stream in 16-bit words from bit 0 up).
//! Its flags word (`*SP(5)`) holds the mode in bits 12–14 (3GPP's `enum Mode`), bit 7 the phased call, bit 0 the open.
//! The decode driver runs once a frame over the same packing: the mode in bits 12–14, the frame type in bits 4–6, bit 1
//! the open. Both home the codec as 26.073 does. A mode's tables are an overlay that the speech server's mode switch
//! (the mode in AR1) has the megacell's DMA copy into the DSP's RAM (`ngfxe_ip_lead3::dma`).
//!
//! The trial runs the machine (`--dsp lle --net off`, the recorder's [`KEYS`]) to each driver's first call and keeps
//! the core's registers and the DSP's RAM there. The harness then calls them as the server does (for each sequence and
//! mode the switch, then the open), with the megacell's DMA done at once (`DmaBus`; the firmware's `HW_DSPDMAInt`
//! handler completes each transfer). Entry points: RH-20 04.08 encode `0x01F8AB`, decode `0x01FB61`, switch `0x85187C`;
//! 06.34 `0x01F8E9`, `0x01FB9F`, `0x84F847`. The drivers mask their 160 samples to 13 bits (`RPT #9Fh; AND #0FFF8h,
//! *AR1+`) and pack the bits; the switch calls the overlay loader with the speech server's buffers.
//!
//! Checked (default tier: T00, 285 frames, and T22, the homing frame, in the eight modes; `--ignored`: T00–T20 and
//! T22): every encoder frame equals the reference encoder's over its mode's bits (95, 103, 118, 134, 148, 159, 204,
//! 244) after a homing frame (26.073's reset), and every decoder frame equals the reference decoder's 160 samples.
//! MR475's encoder is pinned as measured: called in phases, it leaves the reference from the fourth to the twelfth
//! frame of every sequence (T00: the fourth); the other seven modes and the decoder in all eight are exact.
//!
//! Why \[C: the image's code, read; the harness's runs; the 26.073 reference built outside the tree as a black box\]:
//! the image's encoder (26.073's `cod_amr`, compiled, 04.08 `0x436417`, 06.34 `0x4364E5`) runs one phase a call, and
//! its entry zeroes its locals as 26.073's initialisers do, among them `T0_sf0`, `T0_frac_sf0` and `i_subfr_sf0` (`MOV
//! #0, *SP(#18h)`, `*SP(#19h)`, `*SP(#1Ah)` at `cod_amr` + 0Bh, 0Eh, 11h), which MR475 alone carries from a pair's even
//! subframe to its odd one. So every odd subframe's call rebuilds the pair's first subframe with lag 0, fraction 0, at
//! the frame's first subframe; in T00 the first parameter off the reference is the fourth frame's second subframe's
//! pitch lag, by a third of a sample. With the three stores skipped in the odd subframes' calls (the pair's words kept,
//! as 26.073's one call a frame keeps them), MR475's encoder matches the reference too; the trial checks that beside
//! the pin. The core is not at fault (the reference CPU replayed the phased frames without a divergence). Whether the
//! phone ever runs MR475 in phases (no client of the speech server asks for it) is \[U\].
//!
//! It prints counts, frame numbers and instruction counts: no firmware byte, no frame, no sample.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ngfxe_assembly::Assembled;
use ngfxe_cpu_c55x::{BareBus, BusFault, C55xBus, Config, Lead3, Regs, Step};
use ngfxe_emu_core::{IrqInputs, Origin, Processor};
use ngfxe_emu_machine::RunStop;
use ngfxe_isa_c55x::{Disasm, Modes};
use ngfxe_node_upp::fabric::Fab;
use ngfxe_node_upp::lle::one_fabric::DspAccess;
use ngfxe_node_upp::lle::{DspObserver, DspStep};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::builds::upp::Amr;
use ngfxe_tests::die;
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{Rig, press, runner, upp};

/// A build and its codec's entry points (`ngfxe_tests::builds::upp::Amr`).
type Build = ngfxe_tests::With<Amr>;

/// The tested `upp` builds whose DSP program runs on the emulated Lead3 and whose AMR entry points are known;
/// `NGFXE_BUILDS` and `NGFXE_AMR_BUILDS` narrow them.
fn builds() -> Vec<Build> {
    ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .selected()
        .named_by("NGFXE_AMR_BUILDS")
        .having(|f| f.amr.as_ref())
}

/// `cod_amr`'s stores of 0 into `T0_sf0`, `T0_frac_sf0` and `i_subfr_sf0`: their offset from its entry, the offset of
/// the instruction after them, and their text.
const PAIR_INIT: (u32, u32) = (0x0B, 0x14);
const PAIR_INIT_TEXT: [&str; 3] = ["MOV #0, *SP(#18h)", "MOV #0, *SP(#19h)", "MOV #0, *SP(#1Ah)"];

/// A mode: its name in the oracle's folders, 3GPP's `enum Mode`, its bits a frame.
#[derive(Clone, Copy)]
struct Mode {
    name: &'static str,
    number: u16,
    bits: usize,
}

const MODES: [Mode; 8] = [
    Mode {
        name: "475",
        number: 0,
        bits: 95,
    },
    Mode {
        name: "515",
        number: 1,
        bits: 103,
    },
    Mode {
        name: "59",
        number: 2,
        bits: 118,
    },
    Mode {
        name: "67",
        number: 3,
        bits: 134,
    },
    Mode {
        name: "74",
        number: 4,
        bits: 148,
    },
    Mode {
        name: "795",
        number: 5,
        bits: 159,
    },
    Mode {
        name: "102",
        number: 6,
        bits: 204,
    },
    Mode {
        name: "122",
        number: 7,
        bits: 244,
    },
];

/// The sequences: the default tier's, and the long tier's. T22 is one homing frame (the encoder only: the reference
/// has no decoder output for it).
const SHORT: [&str; 2] = ["T00", "T22"];
const LONG: [&str; 22] = [
    "T00", "T01", "T02", "T03", "T04", "T05", "T06", "T07", "T08", "T09", "T10", "T11", "T12", "T13", "T14", "T15",
    "T16", "T17", "T18", "T19", "T20", "T22",
];

/// The first frame of each sequence T00–T20 where MR475's phased encoder leaves the reference (RH-20 04.08; frames
/// counted from 1).
const MR475_FIRST_DIFF: [usize; 21] = [4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 5, 4, 5, 10, 12, 5];

/// A frame: 160 samples, 20 ms.
const L_FRAME: usize = 160;
/// An oracle frame: the TX type, 244 bit words, the mode, four more words.
const SERIAL: usize = 250;
/// The encoder's homing frame (26.073).
const HOMING: [u16; L_FRAME] = [0x0008; L_FRAME];
/// The DSP's RAM by program-byte range: the internal RAM, PDRAM banks 3–6, banks 8, 7 and 2.
const RAMS: [(u32, u32); 3] = [(0x00_0000, 0x02_0000), (0x04_0000, 0x04_8000), (0x40_0000, 0x44_0000)];
/// A call's budget, instructions.
const CALL_BUDGET: u64 = 5_000_000;
/// The stack words restored before each call: the encoder's arguments and its caller's frame; the decoder's
/// arguments only (its packed bits are the caller's frame's, at `*SP(9)`).
const ENCODE_STACK: u32 = 32;
const DECODE_STACK: u32 = 9;

/// The recorder's keys (`lle_speech`'s timing): Menu › Media › Voice recorder, Record, Stop ~6 s later, Replay last.
const KEYS: [(&str, u64); 15] = [
    ("lsk", 350_000_000),
    ("down", 382_000_000),
    ("down", 414_000_000),
    ("down", 446_000_000),
    ("down", 478_000_000),
    ("down", 510_000_000),
    ("lsk", 542_000_000),
    ("down", 614_000_000),
    ("down", 646_000_000),
    ("lsk", 678_000_000),
    ("lsk", 750_000_000),
    ("rsk", 910_000_000),
    ("down", 1_022_000_000),
    ("down", 1_054_000_000),
    ("lsk", 1_086_000_000),
];
/// Where the observer starts: just before Record.
const WATCH_FROM: u64 = 740_000_000;
/// The machine's budget: past the replay's first frame.
const MACHINE_BUDGET: u64 = 1_200_000_000;

/// The oracle's `seq` folder (`NGFXE_ORACLE_AMR`), when it holds the test sequences.
fn oracle() -> Option<PathBuf> {
    ngfxe_host::roots::env_path("NGFXE_ORACLE_AMR").filter(|p| p.join("T_INP").join("T00.INP").is_file())
}

// ---------------------------------------------------------------------------------------------------------------
// The capture

/// A driver's first call: the core's registers at its entry and the DSP's RAM.
struct Capture {
    regs: Regs,
    ram: Vec<(u32, Vec<u8>)>,
}

#[derive(Default)]
struct Captures {
    encode: Option<Capture>,
    decode: Option<Capture>,
}

struct Watch {
    encode: u32,
    decode: u32,
    got: Arc<Mutex<Captures>>,
}

fn ram_of(fab: &Fab) -> Vec<(u32, Vec<u8>)> {
    RAMS.iter()
        .map(|&(a, b)| {
            let mut v = vec![0u8; (b - a) as usize];
            let mut at = 0usize;
            while at < v.len() {
                // a peek stops at a region's end: go on from there (an unmapped word stays 0)
                let n = fab.dsp_peek_program(a + at as u32, &mut v[at..]);
                at += if n == 0 { 2 } else { n };
            }
            (a, v)
        })
        .collect()
}

impl DspObserver<Fab> for Watch {
    fn step(&mut self, core: &Lead3<Fab>, fab: &Fab, _: &[DspAccess], how: DspStep) {
        if how != DspStep::Ran {
            return;
        }
        let pc = core.regs().pc;
        if pc != self.encode && pc != self.decode {
            return;
        }
        let mut g = self.got.lock().unwrap();
        let slot = if pc == self.encode {
            &mut g.encode
        } else {
            &mut g.decode
        };
        if slot.is_none() {
            *slot = Some(Capture {
                regs: *core.regs(),
                ram: ram_of(fab),
            });
        }
    }
}

/// The machine: LLE mode, no network, the recorder's keys pushed.
fn machine(image: &[u8]) -> Result<Box<Assembled>, Failed> {
    let mut a = Rig::lle().machine(image)?;
    for (name, at) in KEYS {
        press(&mut a, name, at, 3_000_000)?;
    }
    Ok(a)
}

/// The machine to the replay's first frame: both drivers' first calls captured.
fn capture(image: &[u8], b: Build) -> Result<(Capture, Capture), Failed> {
    let mut a = machine(image)?;
    let got = Arc::new(Mutex::new(Captures::default()));
    let mut r = runner();
    let mut at = 0u64;
    let mut watching = false;
    loop {
        if !watching && at >= WATCH_FROM {
            let _ = upp(&mut a).observe_dsp(Some(Box::new(Watch {
                encode: b.encode,
                decode: b.decode,
                got: Arc::clone(&got),
            })));
            watching = true;
        }
        at += 1_000_000;
        let s = a.machine.run(&mut r, at);
        r.lines.clear();
        let done = {
            let g = got.lock().unwrap();
            g.encode.is_some() && g.decode.is_some()
        };
        if done || !matches!(s, RunStop::Reached) || at >= MACHINE_BUDGET {
            break;
        }
    }
    let mut g = got.lock().unwrap();
    match (g.encode.take(), g.decode.take()) {
        (Some(e), Some(d)) => Ok((e, d)),
        (e, d) => Err(fail(format!(
            "the machine to step {at}: the encode driver {} and the decode driver {} called",
            if e.is_some() { "was" } else { "was not" },
            if d.is_some() { "was" } else { "was not" }
        ))),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The harness

/// The bare harness with the megacell's DMA done at once (`ngfxe_ip_lead3::dma` in its simplest form): a channel's
/// start copies its words and sets its done bit, which holds v6's line until the done bits are read.
struct DmaBus {
    inner: BareBus,
    regs: [u16; 80],
    done: u16,
    transfers: u64,
}

impl C55xBus for DmaBus {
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
        if (0x1800..0x1850).contains(&port) {
            let i = usize::from(port - 0x1800);
            return Ok(match i {
                2 => core::mem::take(&mut self.done),
                4 => 0,
                i if i >= 16 && (i - 16) % 16 == 1 => 0,
                i => self.regs[i],
            });
        }
        self.inner.io_read(port, at)
    }
    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        if (0x1800..0x1850).contains(&port) {
            let i = usize::from(port - 0x1800);
            self.regs[i] = value;
            if i >= 16 && (i - 16) % 16 == 0 && value & 1 != 0 && value & 6 == 0 {
                let c = (i - 16) / 16;
                let r = |k: usize| self.regs[16 + 16 * c + k];
                // the local side's word address: 0x0000-0x1FFF at 0x4000, the rest at 0x7000 (the DSP's view)
                let local = u32::from(r(4));
                let local = if local < 0x2000 { local + 0x4000 } else { local + 0x5000 };
                let ext = (u32::from(r(5)) << 16 | u32::from(r(6))) & 0x00FF_FFFF;
                let (src, dst) = if value & 0x40 != 0 { (local, ext) } else { (ext, local) };
                for k in 0..u32::from(r(2)) {
                    let v = self.inner.read(src + k, at).unwrap_or(0);
                    let _ = self.inner.write(dst + k, v, at);
                }
                self.done |= 1 << c;
                self.transfers += 1;
            }
            return Ok(());
        }
        self.inner.io_write(port, value, at)
    }
}

impl ngfxe_emu_core::StepCrossing for DmaBus {}

/// A capture in the harness: the die's layout with the captured DSP RAM, and a core that calls the codec's functions
/// as the speech server does.
struct Harness {
    core: Lead3<DmaBus>,
    bus: DmaBus,
    regs: Regs,
    /// The stack's words from SP (the return address first), restored before each call.
    stack: Vec<u16>,
    /// Where each call returns: the caller's pc, its SP.
    back: (u32, u16),
}

impl Harness {
    fn new(image: &[u8], c: &Capture, stack: u32) -> Harness {
        let mut inner = ngfxe_c55x_kit::dct4::die(image);
        for (base, bytes) in &c.ram {
            inner.load(*base, bytes);
        }
        let sp = u32::from(c.regs.sp);
        let words: Vec<u16> = (0..stack)
            .map(|k| inner.read(sp + k, Origin::default()).unwrap())
            .collect();
        let hi = inner.read(u32::from(c.regs.ssp), Origin::default()).unwrap();
        let back = (
            (u32::from(hi) & 0xFF) << 16 | u32::from(words[0]),
            c.regs.sp.wrapping_add(1),
        );
        Harness {
            core: Lead3::new(Config::lead3()),
            bus: DmaBus {
                inner,
                regs: [0; 80],
                done: 0,
                transfers: 0,
            },
            regs: c.regs,
            stack: words,
            back,
        }
    }

    /// A data word of the capture's page (MDP05's: the drivers' pointers are AR1 and AR2).
    fn word(&self, w: u16) -> u32 {
        u32::from(self.regs.mdp05) << 16 | u32::from(w)
    }

    /// The flags word the capture's call had.
    fn flags(&self) -> u16 {
        self.stack[5]
    }

    /// Calls `entry` with the captured registers, `ar1` in AR1 when given, and the captured stack with `flags` at
    /// `*SP(5)` and `phase` at `*SP(6)` when given: the instructions it ran, or why it did not return.
    fn call(&mut self, entry: u32, ar1: Option<u16>, flags: Option<u16>, phase: Option<u16>) -> Result<u64, String> {
        self.call_keeping(entry, ar1, flags, phase, None)
    }

    /// [`Harness::call`]; when `keep` names `cod_amr`, its three stores of the MR475 pair's words are skipped (from
    /// `cod_amr` + [`PAIR_INIT`]'s first offset the core goes on at its second).
    fn call_keeping(
        &mut self,
        entry: u32,
        ar1: Option<u16>,
        flags: Option<u16>,
        phase: Option<u16>,
        keep: Option<u32>,
    ) -> Result<u64, String> {
        let sp = u32::from(self.regs.sp);
        self.bus.inner.put_words(sp, &self.stack);
        if let Some(f) = flags {
            self.bus.inner.put_words(sp + 5, &[f]);
        }
        if let Some(p) = phase {
            self.bus.inner.put_words(sp + 6, &[p]);
        }
        *self.core.regs_mut() = self.regs;
        self.core.regs_mut().idle = false;
        if let Some(a) = ar1 {
            self.core.regs_mut().ar[1] = a;
        }
        self.core.force_pc(entry);
        let i0 = self.core.instret();
        loop {
            let line = if self.bus.done != 0 {
                IrqInputs(1 << 6)
            } else {
                IrqInputs::NONE
            };
            self.core.set_irq_inputs(line);
            if let Some(c) = keep
                && self.core.regs().pc == c + PAIR_INIT.0
            {
                self.core.force_pc(c + PAIR_INIT.1);
            }
            match self.core.step(&mut self.bus) {
                Step::Ran => {}
                Step::Idle => return Err(format!("idle at {:06X}", self.core.regs().pc)),
                Step::Stopped => return Err(format!("stop {:?}", self.core.take_stop())),
            }
            if self.core.regs().pc == self.back.0 && self.core.regs().sp == self.back.1 {
                return Ok(self.core.instret() - i0);
            }
            if self.core.instret() - i0 > CALL_BUDGET {
                return Err(format!("the budget spent at {:06X}", self.core.regs().pc));
            }
        }
    }

    fn read(&mut self, w: u32) -> u16 {
        self.bus.inner.read(w, Origin::default()).unwrap_or(0)
    }

    /// The text of the `n` instructions at program byte address `at` in the harness's memory (the overlays in place).
    fn text(&mut self, mut at: u32, n: usize) -> Vec<String> {
        let modes = Modes {
            c54cm: false,
            arms: true,
            cpl: true,
        };
        (0..n)
            .map(|_| {
                let mut buf = [0u8; 16];
                let got = self.bus.inner.fetch(at, &mut buf);
                let insn = ngfxe_isa_c55x::decode(&buf[..got]);
                let s = format!("{}", Disasm::new(&insn, at, modes));
                at += u32::from(insn.len.max(1));
                s
            })
            .collect()
    }
}

fn read_words(path: &Path) -> Result<Vec<u16>, Failed> {
    let b = std::fs::read(path).map_err(|e| fail(format!("{}: {e}", path.display())))?;
    Ok(b.chunks(2)
        .map(|x| u16::from_le_bytes([x[0], x.get(1).copied().unwrap_or(0)]))
        .collect())
}

/// A sequence's run in one mode: frames compared, frames equal, the first that differs, instructions.
struct Tally {
    frames: usize,
    same: usize,
    first_diff: Option<usize>,
    insns: u64,
}

impl Tally {
    fn line(&self, what: &str) -> String {
        format!(
            "{what} {} of {}{} ({} instructions a frame)",
            self.same,
            self.frames,
            self.first_diff
                .map_or_else(String::new, |f| format!(", the first to differ {f}")),
            self.insns / self.frames.max(1) as u64
        )
    }
}

/// The encoder on sequence `t` in mode `m`: the switch, the open on a homing frame (26.073's reset), then each frame
/// in its five phases, its packed bits against the reference's (frames counted from 1); with `keep`, the odd
/// subframes' calls (phases 2 and 4) skip `cod_amr`'s three stores of the MR475 pair's words.
fn encode(h: &mut Harness, b: Build, seq: &Path, t: &str, m: Mode, keep: bool) -> Result<Tally, Failed> {
    let inp = read_words(&seq.join("T_INP").join(format!("{t}.INP")))?;
    let cod = read_words(&seq.join(format!("T_{}", m.name)).join(format!("{t}_{}.COD", m.name)))?;
    let speech = h.word(h.regs.ar[1]);
    let bits = h.word(h.regs.ar[2]);
    let flags = (h.flags() & !0x7001) | m.number << 12;
    h.call(b.switch, Some(m.number), None, None)
        .map_err(|e| fail(format!("{t} MR{}: the switch: {e}", m.name)))?;
    let frames = inp.len() / L_FRAME;
    let mut tally = Tally {
        frames,
        same: 0,
        first_diff: None,
        insns: 0,
    };
    for k in 0..=frames {
        let frame = if k == 0 {
            &HOMING[..]
        } else {
            &inp[(k - 1) * L_FRAME..k * L_FRAME]
        };
        h.bus.inner.put_words(speech, frame);
        for phase in 0..5 {
            let open = u16::from(k == 0 && phase == 0);
            let skip = (keep && phase % 2 == 0 && phase > 0).then_some(b.cod_amr);
            let n = h
                .call_keeping(b.encode, None, Some(flags | open), Some(phase), skip)
                .map_err(|e| fail(format!("{t} MR{} frame {k} phase {phase}: {e}", m.name)))?;
            if k > 0 {
                tally.insns += n;
            }
        }
        if k == 0 {
            continue;
        }
        let got: Vec<u16> = (0..16).map(|j| h.read(bits + j)).collect();
        let rec = &cod[(k - 1) * SERIAL..k * SERIAL];
        if (0..m.bits).all(|i| (got[i / 16] >> (i % 16)) & 1 == rec[1 + i]) {
            tally.same += 1;
        } else if tally.first_diff.is_none() {
            tally.first_diff = Some(k);
        }
    }
    Ok(tally)
}

/// The decoder on the reference's frames of sequence `t` in mode `m`: the switch, the open on the first frame, each
/// frame's 160 samples against the reference decoder's (frames counted from 1).
fn decode(h: &mut Harness, b: Build, seq: &Path, t: &str, m: Mode) -> Result<Tally, Failed> {
    let dir = seq.join(format!("T_{}", m.name));
    let cod = read_words(&dir.join(format!("{t}_{}.COD", m.name)))?;
    let want = read_words(&dir.join(format!("{t}_{}.OUT", m.name)))?;
    let bits = h.word(h.regs.ar[1]);
    let out = h.word(h.regs.ar[2]);
    // every T sequence's frame is TX_SPEECH_GOOD, received as RX_SPEECH_GOOD (the frame type 0)
    let flags = (h.flags() & !0x7072) | m.number << 12;
    h.call(b.switch, Some(m.number), None, None)
        .map_err(|e| fail(format!("{t} MR{}: the decoder's switch: {e}", m.name)))?;
    let frames = cod.len() / SERIAL;
    let mut tally = Tally {
        frames,
        same: 0,
        first_diff: None,
        insns: 0,
    };
    for k in 0..frames {
        let rec = &cod[k * SERIAL..(k + 1) * SERIAL];
        let mut packed = [0u16; 16];
        for i in 0..244 {
            if rec[1 + i] != 0 {
                packed[i / 16] |= 1 << (i % 16);
            }
        }
        h.bus.inner.put_words(bits, &packed);
        let open = if k == 0 { 2 } else { 0 };
        tally.insns += h
            .call(b.decode, None, Some(flags | open), None)
            .map_err(|e| fail(format!("{t} MR{} frame {}: {e}", m.name, k + 1)))?;
        let equal = (0..L_FRAME).all(|j| h.read(out + j as u32) == want[k * L_FRAME + j]);
        if equal {
            tally.same += 1;
        } else if tally.first_diff.is_none() {
            tally.first_diff = Some(k + 1);
        }
    }
    Ok(tally)
}

fn one_build(b: Build, long: bool, c: &mut Checks) -> Result<(), Failed> {
    let seq = oracle().ok_or_else(|| fail("the oracle vanished"))?;
    let image = read_image(b.name)?;
    let t0 = std::time::Instant::now();
    let (enc, dec) = capture(&image, b)?;
    let mut out = format!(
        "{}: the recorder's encoder and the replay's decoder taken from the machine in {:.0} s",
        b.name,
        t0.elapsed().as_secs_f64()
    );
    let seqs: &[&str] = if long { &LONG } else { &SHORT };
    let mut e = Harness::new(&image, &enc, ENCODE_STACK);
    let mut d = Harness::new(&image, &dec, DECODE_STACK);
    let (mut enc_frames, mut dec_frames) = (0usize, 0usize);
    let mut enc_bad = Vec::new();
    let mut dec_bad = Vec::new();
    let mut mr475 = Vec::new();
    let mut kept_bad = Vec::new();
    let mut kept_frames = 0usize;
    let mut pair_init = Vec::new();
    for m in MODES {
        for t in seqs {
            let te = encode(&mut e, b, &seq, t, m, false)?;
            let _ = write!(out, "\n  {t} MR{}: {}", m.name, te.line("the encoder"));
            if m.number == 0 && *t != "T22" {
                mr475.push((*t, te.first_diff));
            } else if te.same != te.frames {
                enc_bad.push(format!("{t} MR{}", m.name));
            }
            enc_frames += te.frames;
            if m.number == 0 {
                // the pair's words kept across the phase calls; the stores' text read once the overlay is in place
                if pair_init.is_empty() {
                    pair_init = e.text(b.cod_amr + PAIR_INIT.0, 3);
                }
                let tk = encode(&mut e, b, &seq, t, m, true)?;
                let _ = write!(out, "; {}", tk.line("the pair's words kept"));
                if tk.same != tk.frames {
                    kept_bad.push(format!("{t} MR{}", m.name));
                }
                kept_frames += tk.frames;
            }
            if *t == "T22" {
                continue;
            }
            let td = decode(&mut d, b, &seq, t, m)?;
            let _ = write!(out, "; {}", td.line("the decoder"));
            if td.same != td.frames {
                dec_bad.push(format!("{t} MR{}", m.name));
            }
            dec_frames += td.frames;
        }
    }
    let _ = write!(
        out,
        "\n  {enc_frames} frame(s) encoded, {dec_frames} decoded; the harness's DMA {} + {} transfer(s); {:.0} s in all",
        e.bus.transfers,
        d.bus.transfers,
        t0.elapsed().as_secs_f64()
    );
    say(&out);
    c.ok(
        &format!(
            "every frame of the encoder the reference's in MR515 to MR122, and the homing frame's in every mode \
             (differing: {enc_bad:?})"
        ),
        enc_bad.is_empty(),
    )?;
    c.ok(
        &format!("every frame of the decoder the reference's in the eight modes (differing: {dec_bad:?})"),
        dec_bad.is_empty(),
    )?;
    let pinned: Vec<(&str, Option<usize>)> = mr475
        .iter()
        .map(|&(t, _)| {
            let n = t.get(1..).and_then(|n| n.parse::<usize>().ok());
            (t, n.and_then(|n| MR475_FIRST_DIFF.get(n).copied()))
        })
        .collect();
    c.eq(
        "MR475's encoder in phased calls leaves the reference where it did (the image's cod_amr zeroing the pair's \
         words at each call, pinned)",
        mr475,
        pinned,
    )?;
    c.eq(
        &format!(
            "cod_amr + {:X}h: the three stores of the MR475 pair's words (T0_sf0, T0_frac_sf0, i_subfr_sf0)",
            PAIR_INIT.0
        ),
        pair_init,
        PAIR_INIT_TEXT.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>(),
    )?;
    c.ok(
        &format!(
            "with the three stores skipped in the odd subframes' calls, every frame of MR475's encoder the reference's \
             ({kept_frames} frame(s); differing: {kept_bad:?})"
        ),
        kept_bad.is_empty(),
    )
}

fn main() {
    let mut trials = Vec::new();
    for b in builds() {
        for long in [false, true] {
            let name = format!(
                "dsp_amr {}{}: the DSP's AMR encoder and decoder in the kernel harness against 3GPP TS 26.074 ({})",
                if long { "all " } else { "" },
                b.name,
                if long { "T00-T20 and T22" } else { "T00 and T22" }
            );
            if die(b.name).is_some() && oracle().is_none() {
                trials.push(trial::absent(
                    &name,
                    "NGFXE_ORACLE_AMR (the 26.074 test sequences' seq folder) is not set",
                ));
            } else {
                trials.push(trial::on_die(&name, b.name, long, move |c| one_build(b, long, c)));
            }
        }
    }
    trial::run_within_jobs(trials);
}
