// SPDX-License-Identifier: MPL-2.0

//! The two processors at work beside one another, on programs made here: the DSP runs its own from the die, the MCU one
//! from the PDRAM, and they meet at the API RAM, at ports, at mail and at banks of the MCU's memory the DSP holds.

use ngfxe_catalogue::CATALOGUE;
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::{Accel, BootState, LaidMedia, NodeBuildOptions, Spawner};
use ngfxe_emu_core::line::Lines;
use ngfxe_emu_core::{AgentId, Node, PhoneIo, StepNode, Time};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::soft_dual::encode_memory;
use ngfxe_node_upp::config::{DspSetup, MemoryMap, UppOptions};
use ngfxe_node_upp::fabric::By;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::lle::one_fabric::{DspFabricConfig, Role};
use ngfxe_node_upp::surface::NOR;
use ngfxe_node_upp::{UppNode, pipe, serve_second};
use ngfxe_pmic_uem::reg;

use super::net::Quiet;
use super::{facts, lay, reset_cpu, sections_of, words};

const BOARD: &str = "rh20-0901";
/// Master ticks a step.
pub(crate) const TPS: u64 = 90;
/// The DSP program's first byte in its flash window, and in the die.
pub(crate) const CODE: u32 = 0x0080_0100;
const CODE_DIE: usize = 0x100;
/// The boot window as the MCU sees it, aliased at the DSP's reset page.
const BOOT: u32 = 0x007F_FF00;
const DSPMIF: u32 = 0x0600_B000;
pub(crate) const CTSI: u32 = 0x0601_0000;
const UIF: u32 = 0x0601_0400;
const DSPPLL: u32 = 0x0600_8000;
/// The MCU's pc for the accesses made here.
const MCU_PC: u32 = 0x0100_0100;

/// The API RAM's first data word.
pub(crate) const API: u32 = 0x6000;
/// The first word of the MDI's ring towards the MCU, and its head.
pub(crate) const D2M: u32 = 0x60FA;
pub(crate) const D2M_HEAD: u32 = 0x61F6;
/// The CTSI's fifth group's requests and their mask-clear, as the DSP's ports, and the audio request there: vector 4.
const CTSI_IIDR5: u32 = 0x8082;
const CTSI_DSPIMCR5: u32 = 0x8032;
const AUDIO: u32 = 1 << 5;
/// The codec interface's start (`UIFCRCR`) as the DSP's port, and the steps of its frames.
const UIFCRCR: u32 = 0x821D;
pub(crate) const FRAME_STEPS: u64 = 3_250;
/// The data word [`at_the_codec`] counts its frames in.
pub(crate) const FRAMES: u32 = 0x2010;

// an absolute data word, and a port, as operands
const ABS23: u32 = 0x31;
const PORT16: u32 = 0x51;

/// A thread for a part of the machine that asks for a processor core of its own.
#[allow(clippy::disallowed_methods, reason = "the test is the host here")]
pub(crate) fn core() -> Spawner {
    Spawner::new(|job| {
        let b = std::thread::Builder::new().stack_size(8 << 20);
        b.spawn(job).expect("a thread");
    })
}

fn ins(out: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)], ext: Option<u32>) {
    out.extend_from_slice(
        encode_bits(bits, fields, false, ext, &[])
            .unwrap_or_else(|e| panic!("{bits}: {e:?}"))
            .bytes(),
    );
}

/// `MOV #v, *(#word)`.
pub(crate) fn put(p: &mut Vec<u8>, word: u32, v: u32) {
    let bits = "11111011 MMMMMMMM KKKKKKKK KKKKKKKK";
    ins(p, bits, &[(b'M', ABS23), (b'K', v)], Some(word));
}

/// `ADD #1, *(#word)`.
pub(crate) fn add_one(p: &mut Vec<u8>, word: u32) {
    let bits = "11110111 MMMMMMMM KKKKKKKK KKKKKKKK";
    ins(p, bits, &[(b'M', ABS23), (b'K', 1)], Some(word));
}

/// `MOV *(#from), AR1`, then AR1 to `*(#to)`.
pub(crate) fn copy(p: &mut Vec<u8>, from: u32, to: u32) {
    ins(p, "1010DDDD MMMMMMMM", &[(b'D', 9), (b'M', ABS23)], Some(from));
    ins(p, "1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', ABS23)], Some(to));
}

/// `MOV #v, port(#port)`, of sixteen bits.
pub(crate) fn port16(p: &mut Vec<u8>, port: u32, v: u32) {
    let bits = "11111011 MMMMMMMM KKKKKKKK KKKKKKKK";
    ins(p, bits, &[(b'M', PORT16), (b'K', v)], Some(port));
}

/// `MOV port(#port), AR1`, then AR1 to `*(#to)`.
pub(crate) fn from_port(p: &mut Vec<u8>, port: u32, to: u32) {
    ins(p, "1010DDDD MMMMMMMM", &[(b'D', 9), (b'M', PORT16)], Some(port));
    ins(p, "1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', ABS23)], Some(to));
}

/// A loop of `n` + 1 times 16 `NOP`s: steps with nothing anyone sees.
pub(crate) fn work(p: &mut Vec<u8>, n: u32) {
    ins(p, "0001011E kkkkkkkk kkkk1001", &[(b'k', n)], None);
    ins(p, "0000111E llllllll llllllll", &[(b'l', 15)], None);
    for _ in 0..16 {
        ins(p, "0010000E", &[], None);
    }
}

/// `NOP` `n` + 1 times under one `RPT`, which fetches it once: some instructions a step.
pub(crate) fn dense(p: &mut Vec<u8>, n: u32) {
    ins(p, "0000110E kkkkkkkk kkkkkkkk", &[(b'k', n)], None);
    ins(p, "0010000E", &[], None);
}

/// `MOV #3, AR2`, then `MOV *AR2, T0 || MOV *AR2, T1`: the second member's `Ymem` at an MMR, a bus error the core goes
/// on from (`ngfxe_cpu_c55x::BusError`).
pub(crate) fn bus_error(p: &mut Vec<u8>) {
    ins(p, "0011110E kkkkDDDD", &[(b'k', 3), (b'D', 10)], None);
    let load = |t| encode_bits("1010DDDD MMMMMMMM", &[(b'D', t)], false, None, &[]).unwrap();
    p.extend_from_slice(encode_memory(&load(4), &load(5), 2 << 3, 2 << 3).unwrap().bytes());
}

/// `AMOV AR1, AR3` with one of its reserved bits set, in which a later core's manual has another instruction
/// (`ngfxe_cpu_c55x::LaterForm`).
pub(crate) fn later_form(p: &mut Vec<u8>) {
    p.extend_from_slice(&[0x14, 0x91, 0xB1]);
}

/// `B` to program byte `to`.
pub(crate) fn far(to: u32) -> [u8; 4] {
    [0x6A, (to >> 16) as u8, (to >> 8) as u8, to as u8]
}

/// `IDLE`, its CPU domain set first.
fn idle(p: &mut Vec<u8>) {
    let bits = "11100110 MMMMMMMM KKKKKKKK";
    ins(p, bits, &[(b'M', PORT16), (b'K', 1)], Some(1));
    ins(p, "01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None);
}

/// The DSP again and again at `turn`.
pub(crate) fn looped(turn: &dyn Fn(&mut Vec<u8>)) -> Vec<u8> {
    let mut p = Vec::new();
    turn(&mut p);
    p.extend_from_slice(&far(CODE));
    p
}

/// The DSP at the codec interface's frames as its firmware's handler is: the interface started, then a loop: in its
/// `IDLE` until a frame's request (vector 4, which with INTM set ends it), the request cleared, the frame counted, `turn`
/// done, and the source acknowledged.
pub(crate) fn at_the_codec(turn: &dyn Fn(&mut Vec<u8>)) -> Vec<u8> {
    let mut a = Vec::new();
    put(&mut a, 0x00, 1 << 4); // IER0: vector 4
    port16(&mut a, CTSI_DSPIMCR5, AUDIO);
    port16(&mut a, UIFCRCR, 0x3C00);
    let top = CODE + a.len() as u32;
    idle(&mut a);
    put(&mut a, 0x01, 1 << 4); // IFR0
    add_one(&mut a, FRAMES);
    turn(&mut a);
    port16(&mut a, CTSI_IIDR5, AUDIO);
    a.extend_from_slice(&far(top));
    a
}

/// ARM words with their literals after them, and branches to places by name.
#[derive(Default)]
pub(crate) struct Asm {
    words: Vec<u32>,
    literals: Vec<(usize, u32)>,
    to: Vec<(usize, &'static str)>,
    at: Vec<(&'static str, usize)>,
}

impl Asm {
    pub(crate) fn op(&mut self, w: u32) -> &mut Asm {
        self.words.push(w);
        self
    }
    /// `LDR rd, =v`.
    pub(crate) fn lit(&mut self, rd: u32, v: u32) -> &mut Asm {
        self.literals.push((self.words.len(), v));
        self.op(0xE59F_0000 | rd << 12)
    }
    /// A branch of condition and link `w` (bits 31–24) to `name`.
    pub(crate) fn b(&mut self, w: u32, name: &'static str) -> &mut Asm {
        self.to.push((self.words.len(), name));
        self.op(w << 24)
    }
    pub(crate) fn label(&mut self, name: &'static str) -> &mut Asm {
        self.at.push((name, self.words.len()));
        self
    }
    fn done(&self) -> Vec<u32> {
        let mut w = self.words.clone();
        for &(i, name) in &self.to {
            let t = self.at.iter().find(|a| a.0 == name).unwrap().1;
            w[i] |= (t as u32).wrapping_sub(i as u32 + 2) & 0x00FF_FFFF;
        }
        for &(i, v) in &self.literals {
            w[i] |= 4 * (w.len() - i - 2) as u32;
            w.push(v);
        }
        w
    }
}

/// Where a program of the MCU's finds what it meets: its own scratch words, the API RAM, and a bank the DSP holds.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Places {
    pub(crate) scratch: u32,
    pub(crate) api: u32,
    /// The bank's bytes at an MCU address, and the DSP's data word of the same.
    pub(crate) bank: (u32, u32),
}

/// The places of node `n`.
pub(crate) fn places(n: &UppNode) -> Places {
    let f = n.fab();
    let d = f.dsp_fabric().expect("the one fabric");
    let at = |r: &ngfxe_emu_bus::Region| {
        let b = r.backing?;
        let views = f.view().regions().iter();
        let m = views
            .filter(|m| m.backing.is_some_and(|m| m.store == b.store))
            .find(|m| {
                let from = m.backing.map_or(0, |b| b.offset);
                (from..from + m.size).contains(&b.offset)
            })?;
        Some((m.base + (b.offset - m.backing?.offset), r.base / 2))
    };
    let of = |role: &dyn Fn(Role) -> bool| {
        d.regions()
            .filter(|(r, x)| role(*x) && r.size >= 0x400)
            .find_map(|(r, _)| at(r))
            .expect("shared")
    };
    let api = of(&|r| r == Role::Api);
    assert_eq!(api.1, API);
    let held = of(&|r| matches!(r, Role::Bank(k) if f.devs().dspmif().dsp_owns(u32::from(k))));
    Places {
        scratch: f.pdram_base() + 0x3000,
        api: api.0,
        bank: held,
    }
}

/// A node whose DSP was released into `program` and whose MCU runs what `code` puts, on a host that lends it processor
/// cores.
pub(crate) fn build(code: &dyn Fn(&mut Asm, Places), program: &[u8]) -> UppNode {
    build_with(code, program, &options(false))
}

/// The tests' options, the DSP's code interpreted or translated.
pub(crate) fn options(dsp_xlat: bool) -> UppOptions {
    UppOptions {
        memory: MemoryMap::OneFabric(DspFabricConfig::default()),
        dsp: DspSetup::Lle,
        nor_instant: true,
        dsp_xlat,
        ..UppOptions::default()
    }
}

/// ... with options `o`.
pub(crate) fn build_with(code: &dyn Fn(&mut Asm, Places), program: &[u8], o: &UppOptions) -> UppNode {
    build_on(&Accel::default().with_core(Some(core())), code, program, o)
}

/// ... on the host `accel`.
pub(crate) fn build_on(accel: &Accel, code: &dyn Fn(&mut Asm, Places), program: &[u8], o: &UppOptions) -> UppNode {
    let bf = facts(BOARD);
    let mut die = vec![0xFFu8; bf.flash_bytes as usize];
    die[CODE_DIE..][..program.len()].copy_from_slice(program);
    let mut n = UppNode::build(
        &bf,
        &NodeBuildOptions {
            power_key_held: true,
            trace: None,
        },
        o,
        Quiet::on(),
        LaidMedia::one(NOR, die.into_boxed_slice()),
        BootState::at(MCU_PC),
        accel,
    )
    .expect("LLE mode builds");
    n.fab_mut().power_mut().on = true;
    // the stack pointers, as the firmware's handler sets them first
    let r = n.lle_mut().unwrap().agent.core_mut().regs_mut();
    (r.sp, r.ssp, r.sp_init, r.ssp_init) = (0x3000, 0x3800, true, true);
    let cpu = By::Cpu(MCU_PC);
    let f = n.fab_mut();
    // DSPPLL at 13 MHz x 15, and the rings ready
    f.write(cpu, 2, DSPPLL, u32::from(ngfxe_ip_upp::pll::pllcr_encode(15, 0, true)));
    f.write(cpu, 2, CTSI + 2, 1);
    for (k, b) in far(CODE).iter().enumerate() {
        f.write(cpu, 1, BOOT + k as u32, u32::from(*b));
    }
    f.write(cpu, 2, DSPMIF + 4, 0x50FC);
    f.write(cpu, 2, DSPMIF + 2, 0x0AA9);
    let t = Time(n.fab().ctx().now * TPS);
    n.device_phase(t);
    assert!(n.agents()[1].gate().is_open(), "the DSP running");
    let mut m = Asm::default();
    code(&mut m, places(&n));
    let base = n.fab().pdram_base() + 0x1000;
    lay(&mut n, base, &words(&m.done()));
    reset_cpu(&mut n, base);
    n.take_diags(&mut Vec::new());
    n
}

/// `n` with its codec powered and the codec interface's clock on.
pub(crate) fn sounding(mut n: UppNode) -> UppNode {
    n.fab_mut().write(By::Cpu(MCU_PC), 2, UIF + 0x3A, 0x3C00);
    // both paths, the internal microphone at MicGainCtrl 12
    n.fab_mut().devs_mut().uem_mut().reg[reg::AUDIO_CTRL] = 0x3DC7;
    n
}

/// Runs to step `until` as the machine does, batches where it would ask for one, and gives what it printed, each with
/// the step after which it was there.
pub(crate) fn run(n: &mut UppNode, until: u64) -> Vec<(u64, String)> {
    let mut lines = Vec::new();
    while n.clock().steps < until {
        let p = n.run_plain(AgentId(0), until, &[]);
        assert!(!p.tail && p.halt.is_none(), "{p:?}");
        if p.steps == 0 {
            step(n);
        }
        assert_eq!(n.take_stop(), None);
        let mut said = Vec::new();
        n.take_diags(&mut said);
        lines.extend(said.iter().map(|d| (n.clock().steps, d.to_string())));
    }
    assert_eq!(n.clock().steps, until);
    lines
}

/// One step as the machine's loop takes it: the MCU, the DSP while it runs, the device phase.
fn step(n: &mut UppNode) {
    let b = Time(n.fab().ctx().now * TPS + TPS);
    let _ = n.run_agent(AgentId(0), b);
    if n.agents()[1].gate().is_open() {
        let _ = n.run_agent(AgentId(1), b);
    }
    n.device_phase(b);
}

/// ... in steps alone.
pub(crate) fn walk(n: &mut UppNode, until: u64) -> Vec<(u64, String)> {
    let mut lines = Vec::new();
    while n.clock().steps < until {
        step(n);
        let mut said = Vec::new();
        n.take_diags(&mut said);
        lines.extend(said.iter().map(|d| (n.clock().steps, d.to_string())));
    }
    lines
}

/// Every section, as the machine saves them: what runs apart home first.
pub(crate) fn state(n: &mut UppNode) -> Vec<(String, Vec<u8>)> {
    n.settle();
    sections_of(n)
}

/// In [`switched`]'s switches: the host lends the DSP a line to memory of its own (`ngfxe_node_upp::pipe`) in place of a
/// thread beside this one's.
pub(crate) const LINE: &str = "line";
/// ... whose processor core goes after so many of its calls on the line, the number after it.
pub(crate) const GOES: &str = "line.goes.";
/// ... whose processor core others take at every so manieth question for it, the number after it.
pub(crate) const SHARED: &str = "line.shared.";

fn line(calls: u32, shared: u32) -> Lines {
    Lines::new(move || {
        // a ring of a few items, so that it fills
        let near = pipe::line_that_goes(&core(), 64, calls, |l| {
            let mut order = Vec::new();
            l.order(&mut order);
            let node = |id: &str| {
                let b = CATALOGUE.board(id)?;
                ResolvedNode::of(b, b.step_node.id)
            };
            serve_second(l, &order, node, |_| Some(Quiet::on()))
        });
        Some(if shared == 0 { near } else { pipe::shared(near, shared) })
    })
}

/// `n` with the switches `way`.
pub(crate) fn switched(mut n: UppNode, way: &[&str]) -> UppNode {
    for &name in way {
        let set = if name == LINE {
            n.lend_line(line(u32::MAX, 0))
        } else if let Some(calls) = name.strip_prefix(GOES) {
            n.lend_line(line(calls.parse().unwrap(), 0))
        } else if let Some(every) = name.strip_prefix(SHARED) {
            n.lend_line(line(u32::MAX, every.parse().unwrap()))
        } else {
            n.set_speed(name, true)
        };
        assert!(set, "{name}");
    }
    n
}

/// The DSP's data word `word`.
pub(crate) fn own(n: &UppNode, word: u32) -> u16 {
    let f = n.fab();
    let d = f.dsp_fabric().expect("the one fabric");
    let (r, _) = d
        .regions()
        .find(|(r, _)| (r.base..r.base + r.size).contains(&(2 * word)))
        .expect("a word of its memory");
    let b = r.backing.expect("memory");
    let at = (b.offset + 2 * word - r.base) as usize;
    let ram = f.stores().bytes(b.store);
    u16::from_be_bytes([ram[at], ram[at + 1]])
}
