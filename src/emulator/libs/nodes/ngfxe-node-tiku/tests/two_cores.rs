// SPDX-License-Identifier: MPL-2.0

//! The A-DSP on a processor core of its own (`ngfxe_node_tiku::beside`) against the node by turns, on programs made
//! here: every section's bytes are the same at each of several points, wherever the second node is set back and however
//! far it runs ahead. The programs do what a first guess gets wrong: words the C-DSP moves under the A-DSP, mail both
//! ways, code others write, a hold in the middle of the work.

// the tests are the host here: they lend the thread and the clock
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod support;

use std::collections::VecDeque;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ngfxe_bluetooth::air::{Body, Frame};
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_bus::Bus;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions, Spawner};
use ngfxe_emu_core::inspect::{Inspect, Inspection, names};
use ngfxe_emu_core::line::{FarLine, Lines, Look, NearLine, Until};
use ngfxe_emu_core::surface::{PhoneIo, Switch};
use ngfxe_emu_core::{AccessCtx, AgentId, Node, Plain, StepNode, Time};
use ngfxe_emu_state::{Loader, Visitor, save};
use ngfxe_ip_lead3::dspsio::{DRR, DXR, SPC};
use ngfxe_ip_tiku::xfer::{self, Xfer, reg};
use ngfxe_ip_upp::ctsi::dsp::RTC_TX;
use ngfxe_ip_upp::ctsi::tdma::LINE_TX;
use ngfxe_ip_upp::pup;
use ngfxe_ip_wd2::brain::{self, Row};
use ngfxe_ip_wd2::{icv, sdma, timer};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::soft_dual::encode_memory;
use ngfxe_node_tiku::levers::{DSP_MOVES, TWO_CORES};
use ngfxe_node_tiku::line::{ITEM_WORDS, serve};
use ngfxe_node_tiku::mail::{DSPS, HEAD, MAIL, TAIL, TOOK};
use ngfxe_node_tiku::map::ADSP_LO;
use ngfxe_node_tiku::{
    ENTRY, NODE, NOR_SLOT, TIME_BASE, TikuBuilder, TikuNode, TikuOptions, TwoCoresStats, board_facts,
};
use ngfxe_part_wireless::BlueCore2;
use ngfxe_pmic_uem::uemek::{CODEC_MIC, CODEC_REG, CODEC_SOUND, INPUT_REG, INPUT_SHIFT, MIC_GAIN_SHIFT};
use ngfxe_products_tiku::products::rh12::RH12_0660;
use ngfxe_xlat_c55x::phone_profile::{entries_of, phone_profile_parts};

const TPS: u64 = TIME_BASE.master_hz() / TIME_BASE.step_hz();
/// Where each DSP's program lies in its block, and the program byte it is there.
const CODE_IN_BLOCK: usize = 0x100;
const CODE: u32 = 0x0080_0100;
/// The reset vector's page in the block.
const VECTOR_IN_BLOCK: usize = 0xFF00;
/// The CTSI through the MCU's window, and the interface registers that hold the C-DSP and the A-DSP.
const CTSI: u32 = 0x0C34_8000;
const HOLD: [u32; 2] = [0x0C30_5504, 0x0C34_5504];
/// The cursor of the C-DSP's mail to the MCU, as a data word of its API RAM.
const TO_MCU: u32 = 0x1_6000 + MAIL[0].cursors + HEAD;
/// Timer4's count: some 3,800 steps from a start to its interrupt.
const TICK: u32 = 2_999;
/// Each DSP's bits of `CTSIIIDR9`: the other's mail, and its own taken.
const C_MAIL: u16 = 0xC0;
const A_MAIL: u16 = 0x03;
/// MFI's transmit FIFO, a port of the C-DSP's.
const MFITXSR: u32 = 0x4488;
/// The RAM the DSPs share, as a data word, and as a program byte.
const SHARED: u32 = 0x20_0000;
const SHARED_CODE: u32 = 0x40_0000;
/// The codec interface's microphone word and its start, ports of the A-DSP's, and the acknowledge of its line.
const UIFCTDB: u32 = 0x421B;
const UIFCRCR: u32 = 0x421D;
const CTSI_IIDR5: u32 = 0x4082;
/// The A-DSP's own serial port, its ports in the order of `ngfxe_ip_lead3::dspsio`; its mask clear and its request's
/// bank.
const DSPSIO: u32 = 0x2B80;
const ADSP_IMCR6: u32 = 0x40BD;
const CTSI_IIDR6: u32 = 0x4083;
/// Where [`listener`] keeps the words it heard, as a data word.
const HEARD: u32 = 0x3100;

// an absolute data word, and a port, as operands
const ABS23: u32 = 0x31;
const PORT16: u32 = 0x51;

fn ins(out: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)], ext: Option<u32>) {
    out.extend_from_slice(
        encode_bits(bits, fields, false, ext, &[])
            .unwrap_or_else(|e| panic!("{bits}: {e:?}"))
            .bytes(),
    );
}

/// `MOV #v, *(#word)`.
fn put(p: &mut Vec<u8>, word: u32, v: u32) {
    ins(
        p,
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', ABS23), (b'K', v)],
        Some(word),
    );
}

/// `ADD #1, *(#word)`.
fn count(p: &mut Vec<u8>, word: u32) {
    ins(
        p,
        "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', ABS23), (b'K', 1)],
        Some(word),
    );
}

/// `MOV *(#from), AR1`, then AR1 to data word `to`.
fn copy(p: &mut Vec<u8>, from: u32, to: u32) {
    ins(p, "1010DDDD MMMMMMMM", &[(b'D', 9), (b'M', ABS23)], Some(from));
    ins(p, "1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', ABS23)], Some(to));
}

/// `MOV #v, port(#port)`.
fn port(p: &mut Vec<u8>, port: u32, v: u32) {
    ins(
        p,
        "11100110 MMMMMMMM KKKKKKKK",
        &[(b'M', PORT16), (b'K', v)],
        Some(port),
    );
}

/// `MOV #v, port(#port)` with a 16-bit `v`.
fn port16(p: &mut Vec<u8>, port: u32, v: u32) {
    ins(
        p,
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', PORT16), (b'K', v)],
        Some(port),
    );
}

/// `MOV port(#port), AR1`, then AR1 to data word `word`.
fn read_port(p: &mut Vec<u8>, port: u32, word: u32) {
    ins(p, "1010DDDD MMMMMMMM", &[(b'D', 9), (b'M', PORT16)], Some(port));
    ins(p, "1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', ABS23)], Some(word));
}

/// `MOV #3, AR2`, then `MOV *AR2, T0 || MOV *AR2, T1`: the second member's `Ymem` at an MMR, a bus error the core goes
/// on from (`ngfxe_cpu_c55x::BusError`).
fn bus_error(p: &mut Vec<u8>) {
    ins(p, "0011110E kkkkDDDD", &[(b'k', 3), (b'D', 10)], None);
    let load = |t| encode_bits("1010DDDD MMMMMMMM", &[(b'D', t)], false, None, &[]).unwrap();
    p.extend_from_slice(encode_memory(&load(4), &load(5), 2 << 3, 2 << 3).unwrap().bytes());
}

/// `AMOV AR1, AR3` with one of its reserved bits set, in which a later core's manual has another instruction
/// (`ngfxe_cpu_c55x::LaterForm`).
fn later_form(p: &mut Vec<u8>) {
    p.extend_from_slice(&[0x14, 0x91, 0xB1]);
}

/// `n` `NOP`s.
fn nops(p: &mut Vec<u8>, n: u32) {
    for _ in 0..n {
        ins(p, "0010000E", &[], None);
    }
}

/// A loop of `n` + 1 times 16 `NOP`s: some hundred steps with nothing anyone sees.
fn work(p: &mut Vec<u8>, n: u32) {
    ins(p, "0001011E kkkkkkkk kkkk1001", &[(b'k', n)], None);
    ins(p, "0000111E llllllll llllllll", &[(b'l', 15)], None);
    nops(p, 16);
}

/// `B` to program byte `to`.
fn far(to: u32) -> [u8; 4] {
    [0x6A, (to >> 16) as u8, (to >> 8) as u8, to as u8]
}

/// `MOV #7000h, SP` and `MOV #7400h, SSP`: without both no request is taken, and none ends an `IDLE`.
fn stacks(p: &mut Vec<u8>) {
    ins(p, "01111000 kkkkkkkk kkkkkkkk xxx1000x", &[(b'k', 0x7000)], None);
    ins(p, "01111000 kkkkkkkk kkkkkkkk xxx0001x", &[(b'k', 0x7400)], None);
}

/// `IDLE`, its CPU domain set first.
fn idle(p: &mut Vec<u8>) {
    port(p, 1, 1);
    ins(p, "01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None);
}

/// The MCU releases both DSPs, starts Timer4, unmasks the C-DSP's mail and stops its clock. The timer or the mail wakes
/// it: it acknowledges both, starts the count again, stores the next of `turns` in the A-DSP's hold register and stops
/// its clock.
fn mcu(turns: [u32; 2]) -> Vec<u32> {
    let mut literals = Vec::new();
    let mut w = Vec::new();
    let mut lit = |w: &mut Vec<u32>, rd: u32, v: u32| {
        literals.push((w.len(), v));
        w.push(0xE59F_0000 | rd << 12);
    };
    for (at, v) in [
        (HOLD[0], 0x0400u32),
        (HOLD[1], 0x0400),
        (CTSI + 2, 0x0401),
        (CTSI + 0x12, 0x0400), // CTSIMCUIMCR3: the C-DSP's mail to the MCU unmasked
    ] {
        lit(&mut w, 0, at);
        lit(&mut w, 1, v);
        w.push(0xE1C0_10B0); // STRH r1, [r0]
    }
    lit(&mut w, 0, brain::BASE + Row::Ccr.offset() + 8);
    lit(&mut w, 1, brain::CCR_MCU_STOP);
    lit(&mut w, 2, timer::base(timer::TICK));
    lit(&mut w, 3, TICK);
    lit(&mut w, 4, icv::IRQ_BASE);
    lit(&mut w, 6, 0x0C00_0080); // Timer4's bit of bank 0, the CTSI's two cascades
    lit(&mut w, 8, CTSI + 0x100); // CTSIIIDR3
    lit(&mut w, 9, 0x0400);
    lit(&mut w, 10, HOLD[1]);
    lit(&mut w, 11, turns[0]);
    lit(&mut w, 12, turns[1]);
    w.push(0xE3A0_7001); // MOV r7, #1
    w.push(0xE584_6008); // STR r6, [r4, #8]: enabled
    w.push(0xE582_3010); // STR r3, [r2, #0x10]: the count
    w.push(0xE582_7004); // STR r7, [r2, #4]: it runs
    let stop = w.len();
    w.push(0xE580_1000); // STR r1, [r0]: the clock stops
    w.push(0xE1C8_90B0); // STRH r9, [r8]: the mail acknowledged
    w.push(0xE584_6010); // STR r6, [r4, #0x10]: and the controller's lines
    w.push(0xE582_3010); // STR r3, [r2, #0x10]
    w.push(0xE1CA_B0B0); // STRH r11, [r10]: the A-DSP held or released
    w.push(0xE1A0_500B); // MOV r5, r11
    w.push(0xE1A0_B00C); // MOV r11, r12
    w.push(0xE1A0_C005); // MOV r12, r5: the other one next
    let back = (stop as i32 - w.len() as i32 - 2) as u32 & 0x00FF_FFFF;
    w.push(0xEA00_0000 | back);
    for (i, v) in literals {
        w[i] |= 4 * (w.len() - i - 2) as u32;
        w.push(v);
    }
    w
}

/// A word of the A-DSP's block, as its data word and in the MCU's space, where each 32-bit cell has its high half first.
const fn in_block(word: u32) -> (u32, u32) {
    (0x40_0000 + word, ADSP_LO + 2 * (word ^ 1))
}

/// The MCU's program that releases both DSPs, makes `stores` (words), loads `regs` (from r4 on) and runs `turn` again
/// and again.
fn turns_of(stores: &[(u32, u32)], regs: &[u32], turn: &[u32]) -> Vec<u32> {
    let (mut w, mut literals) = (Vec::new(), Vec::new());
    let mut lit = |w: &mut Vec<u32>, rd: usize, v: u32| {
        literals.push((w.len(), v));
        w.push(0xE59F_0000 | (rd as u32) << 12); // LDR rd, [pc, #..]
    };
    for (at, v) in [(HOLD[0], RELEASED), (HOLD[1], RELEASED), (CTSI + 2, 0x0401)] {
        lit(&mut w, 0, at);
        lit(&mut w, 1, v);
        w.push(0xE1C0_10B0); // STRH r1, [r0]
    }
    for &(at, v) in stores {
        lit(&mut w, 0, at);
        lit(&mut w, 1, v);
        w.push(0xE580_1000); // STR r1, [r0]
    }
    for (k, &v) in regs.iter().enumerate() {
        lit(&mut w, 4 + k, v);
    }
    w.extend(turn);
    w.push(0xEA00_0000 | (-(turn.len() as i32) - 2) as u32 & 0x00FF_FFFF); // B
    for (i, v) in literals {
        w[i] |= 4 * (w.len() - i - 2) as u32;
        w.push(v);
    }
    w
}

const RELEASED: u32 = 0x0400;
const HELD: u32 = 0x06AA;

/// What a test runs: the MCU's turns at the A-DSP's hold, the C-DSP's program, the A-DSP's, and bytes laid in the
/// shared RAM.
struct Work {
    turns: [u32; 2],
    /// The MCU's program, where it is another than [`mcu`]'s.
    mcu: Option<Vec<u32>>,
    programs: [Vec<u8>; 2],
    shared: Vec<(usize, Vec<u8>)>,
    /// MFI's transmit window open from the start.
    sends: bool,
    /// The thread lent for the second node starts once this is up.
    core: Arc<(Mutex<bool>, Condvar)>,
    /// What a phone that listens hears; the codec's line then unmasked for the A-DSP.
    sound: Option<Vec<i16>>,
    /// The Bluetooth module has a link to a headset ([`with_a_headset`]).
    headset: bool,
    /// What the host does, by the step.
    host: Vec<(u64, Say)>,
    /// The steps the ways are compared at.
    points: Vec<u64>,
    /// The cores told to go on where a later core's manual has another instruction (`Switch::DspReadsOn`).
    reads_on: bool,
}

/// What a host does between two steps.
#[derive(Clone, Copy)]
enum Say {
    /// The phone listens to its own microphone (MIC1 at 20 dB, the second amplifier's code 15, as in a call), or no
    /// more.
    Listen(bool),
    /// The phone's own sound while it listens, or that sound's end.
    Plays(bool),
    /// A live microphone allowed, or taken away.
    Live(bool),
    /// Its next samples, so many from this one on, each one more.
    Push(i16, i16),
    /// The headset takes the voice link asked for, or ends it.
    Voice(bool),
}

impl Say {
    fn act(self, n: &mut TikuNode) {
        match self {
            Say::Listen(on) => {
                let ek = n.fab_mut().d.uem.uemek_mut().expect("the 6230's power chip");
                ek.reg[INPUT_REG] = 3 << INPUT_SHIFT;
                ek.reg[CODEC_REG] = 15 << MIC_GAIN_SHIFT | if on { CODEC_MIC } else { 0 };
            }
            Say::Plays(on) => {
                let ek = n.fab_mut().d.uem.uemek_mut().expect("the 6230's power chip");
                ek.reg[CODEC_REG] = 15 << MIC_GAIN_SHIFT | CODEC_MIC | if on { CODEC_SOUND } else { 0 };
            }
            Say::Live(on) => assert!(n.set_mic_live(0, on)),
            Say::Push(from, k) => {
                let samples: Vec<i16> = (from..from + k).map(|s| s * 64).collect();
                assert!(n.mic_push(0, &samples, 12));
            }
            Say::Voice(up) => {
                let body = if up { Body::VoiceIs(0) } else { Body::VoiceEnd(0x13) };
                let f = from_headset(body);
                assert_eq!(n.port_send(BT_PORT, &f), f.len());
                // as the runner has it after a port's bytes
                n.end_quiet(false);
            }
        }
    }
}

impl Work {
    fn of(c: Vec<u8>, a: Vec<u8>) -> Work {
        Work {
            turns: [RELEASED; 2],
            mcu: None,
            programs: [c, a],
            shared: Vec::new(),
            sends: false,
            core: Arc::new((Mutex::new(true), Condvar::new())),
            sound: None,
            headset: false,
            host: Vec::new(),
            points: POINTS.to_vec(),
            reads_on: false,
        }
    }

    /// Runs to step `until`, the host doing its part on the way.
    fn run(&self, n: &mut TikuNode, until: u64, lines: &mut Vec<String>) {
        let from = n.clock().steps;
        for (at, say) in self.host.iter().filter(|(at, _)| (from..until).contains(at)) {
            run(n, *at, lines);
            say.act(n);
        }
        run(n, until, lines);
    }

    #[allow(clippy::disallowed_methods)] // the host's threads, a test's own here
    fn build(&self) -> TikuNode {
        let spawner = Spawner::new(|job| {
            let b = std::thread::Builder::new().stack_size(8 << 20);
            b.spawn(job).expect("a thread");
        });
        let (threads, up) = (spawner.clone(), Arc::clone(&self.core));
        let core = Spawner::new(move |job| {
            let up = Arc::clone(&up);
            threads.spawn(Box::new(move || {
                let (up, bell) = &*up;
                drop(bell.wait_while(up.lock().unwrap(), |up| !*up).unwrap());
                job();
            }));
        });
        self.build_on(&Accel::new(Some(spawner)).with_core(Some(core)))
    }

    /// Built on `host`, what a host lends it.
    fn build_on(&self, host: &Accel) -> TikuNode {
        let r = ResolvedNode::of(&RH12_0660, NODE).unwrap();
        let mut die = vec![0xFF; board_facts(&r).unwrap().nor_bytes];
        for (k, w) in self.mcu.clone().unwrap_or_else(|| mcu(self.turns)).iter().enumerate() {
            die[ENTRY as usize + 4 * k..][..4].copy_from_slice(&w.to_le_bytes());
        }
        let mut media = LaidMedia::default();
        media.media.push(LaidMedium {
            slot: NOR_SLOT,
            bytes: die.into_boxed_slice(),
        });
        let mut n = TikuBuilder::build(
            &r,
            &NodeBuildOptions::default(),
            &TikuOptions::default(),
            support::Quiet::off(),
            media,
            host,
        )
        .unwrap();
        let f = n.fab_mut();
        // each DSP's sources of the mailbox between them unmasked on its side, their PLL locked
        f.d.ctsi.part.cdsp_mask[8] = !C_MAIL;
        f.d.ctsi.part.adsp_mask[8] = !A_MAIL;
        f.d.pll[0].locked = true;
        for (store, p) in [f.ids.cdsp, f.ids.adsp].into_iter().zip(&self.programs) {
            let b = f.stores.bytes_mut(store);
            b[CODE_IN_BLOCK..][..p.len()].copy_from_slice(p);
            b[VECTOR_IN_BLOCK..][..4].copy_from_slice(&far(CODE));
        }
        for (at, p) in &self.shared {
            f.stores.bytes_mut(f.ids.dsp_shared)[*at..][..p.len()].copy_from_slice(p);
        }
        if self.sends {
            let half = f.d.ctsi.ctsi.dsp_half_mut().expect("the CTSI's DSP half");
            half.rtc |= RTC_TX;
            half.tdma.lines |= 1 << LINE_TX;
        }
        if let Some(sound) = &self.sound {
            f.d.ctsi.part.adsp_mask[4] = !(1 << 5);
            f.d.mic.load_looped(sound, 0);
        }
        if self.headset {
            let bt = f.d.bt.as_deref_mut().expect("the module fitted");
            with_a_headset(&mut bt.chip);
            // the host's lines as the module has them: out of its reset, its wake-up line high
            let (lines, ac) = (1 << bt.pins.reset | 1 << bt.pins.wake, AccessCtx::harness(Time::ZERO));
            let mut bus = Bus {
                views: core::slice::from_mut(&mut f.view),
                view: 0,
                stores: &mut f.stores,
                devs: &mut *f.d,
                ctx: &mut f.cx,
                obs: &mut f.obs,
            };
            bus.write16(&ac, PUP + pup::PSR1, lines);
        }
        assert!(n.set_switch(Switch::DspReadsOn(self.reads_on)));
        n
    }
}

/// The Bluetooth module's host port, and PUP through the MCU's window.
const BT_PORT: usize = 2;
const PUP: u32 = 0x0C34_8200;
/// The phone's address, made up here, and the headset's.
const PHONE: [u8; 6] = [0x33, 0x44, 0x11, 0x55, 0x77, 0x88];
const HEADSET: [u8; 6] = [9; 6];

/// `body` from the headset to the phone.
fn from_headset(body: Body<'_>) -> Vec<u8> {
    let (to, from) = (PHONE, HEADSET);
    Frame { to, from, body }.write().to_vec()
}

/// Starts the new module `m` as the phone's stack starts it, with a link to a headset, which has been asked for a voice
/// link.
fn with_a_headset(m: &mut BlueCore2) {
    let mut now = 1;
    m.lines(true, true, now);
    // the phone takes every packet at once
    m.set_rts(false);
    let mut goes_on = |m: &mut BlueCore2| {
        for _ in 0..40 {
            now += TIME_BASE.step_hz() / 1_000;
            m.advance(now);
            while m.take(now).is_some() {}
            m.taken(now);
        }
        now
    };
    let mut at = goes_on(m);
    // the address, a persistent key
    let key = [
        0x01, 0x00, 0xFC, 0x19, 0xC2, 0x02, 0x00, 0x0C, 0x00, 0x00, 0x00, 0x03, 0x70, 0x00, 0x00, 0x01, 0x00, 0x04,
        0x00, 0x08, 0x00, 0x11, 0x00, 0x33, 0x44, 0x55, 0x00, 0x77, 0x88,
    ];
    let warm_reset = [
        0x01, 0x00, 0xFC, 0x13, 0xC2, 0x02, 0x00, 0x09, 0x00, 0x00, 0x00, 0x02, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    let page = from_headset(Body::Page {
        class: [0x04, 0x04, 0x20],
        version: [1, 0, 0, 0, 0],
        features: [0xFF; 8],
    });
    let from_the_phone: [&[u8]; 7] = [
        // the link's configuration, its sleep
        &[0x06, 0x08, 0x00, 0x27, 0x01, 0x00, 0x00, 0x44, 0x90, 0x65],
        &[0x07, 0x02, 0x55, 0x00],
        &key,
        &warm_reset,
        // Write Scan Enable, both on
        &[0x01, 0x1A, 0x0C, 0x01, 0x03],
        // Accept Connection Request, as a slave
        &[0x01, 0x09, 0x04, 0x07, 9, 9, 9, 9, 9, 9, 1],
        // Add SCO Connection
        &[0x01, 0x07, 0x04, 0x04, 1, 0, 0x80, 0],
    ];
    for (k, p) in from_the_phone.into_iter().enumerate() {
        if k == 5 {
            assert_eq!(m.controller.air_in(&page), page.len());
            at = goes_on(m);
        }
        for &b in p {
            m.give(b, at);
        }
        at = goes_on(m);
    }
    while m.controller.air_out(&mut [0; 64]) != 0 {}
    assert!(m.started() && m.controller.on_air() && !m.voice());
}

/// Runs to step `until` as the machine does, batches where it would ask for one, the node's printed lines taken after
/// each into `lines`.
fn run(n: &mut TikuNode, until: u64, lines: &mut Vec<String>) {
    let mut out = Vec::new();
    while n.clock().steps < until {
        let mcu = n.agents()[0].gate().is_open();
        let dsp = n.agents()[1..].iter().find(|a| a.gate().is_open()).map(|a| a.id);
        let p = match (mcu, dsp) {
            (false, Some(a)) => n.run_plain(a, until, &[]),
            (true, None) => n.run_plain(AgentId(0), until, &[]),
            _ => Plain::default(),
        };
        if p.steps == 0 {
            let b = Time(n.clock().now.0 + TPS);
            let _ = n.run_agent(AgentId(0), b);
            for a in [AgentId(1), AgentId(2)] {
                if n.agents()[usize::from(a.0)].gate().is_open() {
                    let _ = n.run_agent(a, b);
                }
            }
            n.device_phase(b);
        }
        assert_eq!((p.halt, n.take_stop()), (None, None));
        n.take_diags(&mut out);
        lines.extend(out.drain(..).map(|d| format!("{d:?}")));
    }
    assert_eq!((n.clock().steps, n.clock().now.0), (until, until * TPS));
}

struct Section<'a>(&'a mut TikuNode, usize);

impl ngfxe_emu_state::Visit for Section<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.0.visit_section(self.1, v);
    }
}

/// The node's sections, as the machine saves them: what runs apart home first.
fn state(n: &mut TikuNode) -> Vec<(String, Vec<u8>)> {
    n.settle();
    let names: Vec<String> = n.sections().iter().map(|d| format!("{:?}", d.name)).collect();
    (names.into_iter().enumerate())
        .map(|(i, name)| {
            let bytes = save("test", &mut Section(n, i)).unwrap();
            (name, bytes)
        })
        .collect()
}

/// What is on a line whose ends share nothing else, as a page's two workers do: one order at a time, a ring of a few
/// items, so that it fills.
struct Held {
    order: Option<Vec<u8>>,
    words: VecDeque<u32>,
    body: Option<Vec<u8>>,
    taken: u32,
    step: u32,
    waits: bool,
    closed: bool,
    /// The far end's thread has ended.
    gone: bool,
    /// Items there is room for.
    room: usize,
    /// How far the second node is goes lost until it has rested so many times with the machine's node waiting.
    lost: u32,
}

/// One end, and when it was made.
struct End(Arc<(Mutex<Held>, Condvar)>, Instant);

impl End {
    /// The host's time in nanoseconds.
    fn ns(&self) -> u64 {
        self.1.elapsed().as_nanos() as u64
    }

    /// `f` on what is held, again and again until it gives something.
    fn until<R>(&self, mut f: impl FnMut(&mut Held) -> Option<R>) -> R {
        let (m, bell) = &*self.0;
        // an end that failed over it is said to be gone, by the other one
        let mut h = m.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some(r) = f(&mut h) {
                bell.notify_all();
                return r;
            }
            let slept = bell.wait_timeout(h, Duration::from_millis(100));
            h = slept.unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

struct Near(End);

impl Drop for Near {
    fn drop(&mut self) {
        self.0.until(|h| {
            h.closed = true;
            Some(())
        });
    }
}

impl NearLine for Near {
    fn order(&mut self, order: &[u8]) {
        self.0
            .until(|h| (h.gone || h.order.is_none()).then(|| h.order = Some(order.to_vec())));
    }
    fn last(&mut self, order: &[u8]) -> bool {
        let from = Instant::now();
        self.0.until(|h| {
            if h.gone || h.order.is_none() {
                h.order = Some(order.to_vec());
                return Some(!h.gone);
            }
            (from.elapsed() > Duration::from_secs(1)).then_some(false)
        })
    }
    fn passed(&mut self, taken: u32, step: u32) {
        self.0.until(|h| {
            (h.taken, h.step) = (taken, step);
            Some(())
        });
    }
    fn take(&mut self, out: &mut [u32], wait: bool) -> usize {
        let from = Instant::now();
        self.0.until(|h| {
            assert!(from.elapsed() < Duration::from_secs(60), "both ends wait");
            if h.lost != 0 {
                // all but the fronts, and those where the core halted
                let all: Vec<u32> = h.words.drain(..).collect();
                let kept = all.chunks(ITEM_WORDS).filter(|w| w[5] >> 16 & 7 != 6 || w[2] & 1 != 0);
                h.words.extend(kept.flatten());
            }
            let n = h.words.len().min(out.len());
            h.waits = n == 0 && wait && !h.gone;
            for (o, w) in out.iter_mut().zip(h.words.drain(..n)) {
                *o = w;
            }
            (!h.waits).then_some(n)
        })
    }
    fn body(&mut self, out: &mut Vec<u8>) {
        *out = self.0.until(|h| h.body.take().or(h.gone.then(Vec::new)));
    }
    fn clock(&mut self) -> u64 {
        self.0.ns()
    }
}

/// When the far end's core is gone.
#[derive(Copy, Clone, Debug)]
enum Gone {
    Never,
    /// Before it has made a node.
    BeforeItIsMade,
    /// At its first look with the machine at this step or past it.
    At(u32),
    /// With the A-DSP on its way home.
    OnTheWayHome,
    /// Never, but it stands still: it takes no order.
    StandsStill,
}

/// The far end, and when its core is gone.
struct Far(End, Gone);

impl Far {
    fn is_gone() -> ! {
        std::panic::resume_unwind(Box::new("gone"));
    }
}

impl Drop for Far {
    fn drop(&mut self) {
        self.0.until(|h| {
            h.gone = true;
            Some(())
        });
    }
}

impl FarLine for Far {
    fn look(&mut self) -> Look {
        let look = self.0.until(|h| {
            Some(Look {
                taken: h.taken,
                step: h.step,
                waits: h.waits,
                order: h.order.is_some() || h.closed,
            })
        });
        if matches!(self.1, Gone::At(step) if look.step >= step) {
            Far::is_gone();
        }
        look
    }
    fn order(&mut self, out: &mut Vec<u8>) {
        if matches!(self.1, Gone::StandsStill) {
            loop {
                std::thread::park();
            }
        }
        *out = self.0.until(|h| h.order.take().or(h.closed.then(Vec::new)));
    }
    fn put(&mut self, words: &[u32]) -> usize {
        self.0.until(|h| {
            let n = words.len().min(h.room * ITEM_WORDS - h.words.len());
            h.words.extend(&words[..n]);
            Some(n)
        })
    }
    fn body(&mut self, body: &[u8]) {
        if matches!(self.1, Gone::OnTheWayHome) {
            Far::is_gone();
        }
        self.0.until(|h| {
            h.body = Some(body.to_vec());
            Some(())
        });
    }
    fn clock(&mut self) -> u64 {
        self.0.ns()
    }
    fn rest(&mut self, until: Until) {
        let (m, bell) = &*self.0.0;
        let h = m.lock().unwrap();
        let there = match until {
            Until::Step(s) => h.step.wrapping_sub(s) as i32 >= 0,
            Until::Room => h.words.len() < h.room * ITEM_WORDS,
            Until::Order => false,
        };
        if h.order.is_none() && !h.closed && !there {
            let mut h = bell.wait_timeout(h, Duration::from_millis(20)).unwrap().0;
            h.lost = h.lost.saturating_sub(u32::from(h.waits && h.words.is_empty()));
        }
    }
}

/// A line's near end, its far end served on a thread; the first `lost` words of how far it is go lost.
fn line(lost: u32) -> Box<dyn NearLine> {
    line_with(lost, 64, Gone::Never)
}

/// The same with room for `room` items, its far end gone at `gone`.
fn line_with(lost: u32, room: usize, gone: Gone) -> Box<dyn NearLine> {
    let held = Held {
        order: None,
        words: VecDeque::new(),
        body: None,
        taken: 0,
        step: 0,
        waits: false,
        closed: false,
        gone: false,
        room,
        lost,
    };
    let held = Arc::new((Mutex::new(held), Condvar::new()));
    let mut far = Far(End(Arc::clone(&held), Instant::now()), gone);
    std::thread::spawn(move || {
        let known = !matches!(gone, Gone::BeforeItIsMade);
        while serve(&mut far, |id| {
            (known && id == RH12_0660.id).then(|| ResolvedNode::of(&RH12_0660, NODE))?
        }) {}
    });
    Box::new(Near(End(held, Instant::now())))
}

const POINTS: [u64; 4] = [2_001, 10_007, 10_008, 20_011];

/// How the second node is driven: by turns and on a thread as built; set back at every place, less far ahead, for each
/// set-back runs all of that again; at every third, at places two seeds choose; home again and again; hardly ahead at
/// all, with its kept points close; home for a rest again and again, as on a full host; far ahead, with its kept points
/// far apart and the microphone's sound a few samples at a time; at the far end of a line; and with its translator begun
/// anew as often as it can be.
const WAYS: [&[&str]; 17] = [
    &["turns"],
    &["stay"],
    &["turns", "back.1", "every.300", "lead.13000"],
    &["stay", "back.3", "every.1000"],
    &["stay", "random.1", "every.1000"],
    &["stay", "random.77", "home.31", "every.700"],
    &["stay", "home.401", "every.1000"],
    &["turns", "lead.1", "every.1"],
    &["turns", "rest.500"],
    &["stay", "rest.1777", "every.1000"],
    &["stay", "lead.2000", "every.5000", "back.5", "hear.4"],
    &["line", "stay"],
    &["line", "stay", "back.3", "every.1000"],
    &["line", "stay", "random.5", "home.401"],
    &["turns", "places.1", "every.300"],
    &["stay", "places.1", "back.3", "every.1000"],
    &["line", "stay", "places.1", "random.9", "every.700"],
];

/// [`WAYS`] by what they do to the second node, by their numbers. A program that takes long has a test for each group
/// ([`in_every_group`]), so that they run side by side.
const GROUPS: [&[usize]; 8] = [
    &[0, 1],
    &[2],
    &[3, 4, 5],
    &[6, 8, 9],
    &[7],
    &[10],
    &[11, 12, 13],
    &[14, 15, 16],
];

/// A module beside the function `$test`, with a test for each of [`GROUPS`] that gives it the group's numbers.
macro_rules! in_every_group {
    ($test:ident) => {
        mod $test {
            use super::{GROUPS, $test};

            in_every_group! { $test: as_built 0, set_back_at_every_place 1, set_back_now_and_then 2,
                home_again_and_again 3, hardly_ahead 4, far_ahead 5, on_a_line 6, with_a_translator_begun_anew 7 }
        }
    };
    ($test:ident: $($group:ident $k:literal),*) => {
        const _: () = assert!(GROUPS.len() == [$($k),*].len());

        $(#[test]
        fn $group() {
            $test(GROUPS[$k]);
        })*
    };
}

#[test]
fn every_way_is_in_one_group() {
    let mut all = GROUPS.concat();
    all.sort_unstable();
    assert!(all.into_iter().eq(0..WAYS.len()));
}

/// In a way of [`same_in`]'s: the A-DSP is home where it has nothing to do, as built.
const HOME_IDLE: &str = "home where it idles";

/// `w` by turns on one node, against the A-DSP on a core of its own in every way: what each did.
fn same(w: &Work) -> Vec<TwoCoresStats> {
    same_in(w, &WAYS)
}

/// The same in the ways of these numbers alone, each with its own.
fn same_of(w: &Work, ways: &[usize]) -> Vec<(usize, TwoCoresStats)> {
    let names: Vec<_> = ways.iter().map(|&k| WAYS[k]).collect();
    ways.iter().copied().zip(same_in(w, &names)).collect()
}

fn same_in(w: &Work, ways: &[&[&str]]) -> Vec<TwoCoresStats> {
    let mut one = w.build();
    // each iteration of a repeated copy a step of its own
    assert!(one.set_speed(DSP_MOVES, false));
    let mut said = Vec::new();
    let want: Vec<_> = (w.points.iter())
        .map(|&p| {
            w.run(&mut one, p, &mut said);
            (said.len(), state(&mut one))
        })
        .collect();
    assert_eq!(one.two_cores_stats().outs, 0, "off as built");
    let of = |way: &[&str]| {
        let mut two = w.build();
        for name in way.iter().filter(|n| **n != HOME_IDLE) {
            if let Some((lost, room)) = match *name {
                "line" => Some((0, 64)),
                "narrow line" => Some((0, 1)),
                "line that loses" => Some((2, 64)),
                "line that loses all" => Some((u32::MAX, 64)),
                _ => None,
            } {
                two.lend_line(line_with(lost, room, Gone::Never));
                continue;
            }
            let (part, on) = name.strip_prefix('-').map_or((*name, true), |off| (off, false));
            assert!(two.set_speed(&format!("{TWO_CORES}.{part}"), on), "{name}");
        }
        // so that it is out from the first step on
        let out = !way.contains(&HOME_IDLE);
        assert!(two.set_speed(&format!("{TWO_CORES}.idle"), out));
        assert!(two.set_speed(&format!("{TWO_CORES}.silent"), true));
        assert!(two.set_speed(TWO_CORES, true));
        let mut says = Vec::new();
        for (&p, (lines, want)) in w.points.iter().zip(&want) {
            w.run(&mut two, p, &mut says);
            assert_eq!(said[..*lines], says, "{way:?}: the lines by step {p}");
            for (w, g) in want.iter().zip(state(&mut two)) {
                assert!(*w == g, "{way:?}: section {} differs at step {p}", w.0);
            }
        }
        let s = two.two_cores_stats();
        assert!(s.outs > 0, "{way:?}: the A-DSP went out: {:?}", two.two_cores_lines());
        s
    };
    ways.iter().map(|w| of(w)).collect()
}

/// Each bus error either core goes on from is counted by the machine, the first eight a line in their step: the A-DSP,
/// out, comes home before the step, which the machine takes.
fn bus_errors_are_said_in_their_step(ways: &[usize]) {
    let turn = |n: u32| {
        let mut p = Vec::new();
        work(&mut p, n);
        bus_error(&mut p);
        count(&mut p, 0x3000);
        p.extend_from_slice(&far(CODE));
        p
    };
    let w = Work::of(turn(25), turn(40));
    let mut one = w.build();
    let mut lines = Vec::new();
    w.run(&mut one, POINTS[3], &mut lines);
    let of = |who: &str| {
        lines
            .iter()
            .filter(|l| l.contains(&format!("{who} bus error at ")))
            .count()
    };
    assert_eq!([of("cdsp"), of("adsp")], [8, 8], "{lines:?}");
    let met = one.fab().dsps.iter().map(|d| d.bus_errors.clone());
    assert!(
        met.clone().all(|m| matches!(m[..], [(_, 21..)])),
        "{:?}",
        met.collect::<Vec<_>>()
    );
    for (k, s) in same_of(&w, ways) {
        assert!(s.homes[4] > 0, "{:?}: {s:?}", WAYS[k]);
    }
}
in_every_group!(bus_errors_are_said_in_their_step);

/// An instruction a later core's manual has another for, which both cores were told to go on at: the machine says so once
/// for each, in its step, and the A-DSP comes home for it each turn.
fn a_later_core_s_form_is_said_in_its_step(ways: &[usize]) {
    let turn = |n: u32| {
        let mut p = Vec::new();
        work(&mut p, n);
        later_form(&mut p);
        count(&mut p, 0x3000);
        p.extend_from_slice(&far(CODE));
        p
    };
    let mut w = Work::of(turn(25), turn(40));
    w.reads_on = true;
    let mut one = w.build();
    let mut lines = Vec::new();
    w.run(&mut one, POINTS[3], &mut lines);
    let of = |who: &str| {
        lines
            .iter()
            .filter(|l| l.contains(&format!("{who} goes on at ")))
            .count()
    };
    assert_eq!([of("cdsp"), of("adsp")], [1, 1], "{lines:?}");
    for (k, s) in same_of(&w, ways) {
        assert!(s.homes[4] > 1, "{:?}: {s:?}", WAYS[k]);
    }
}
in_every_group!(a_later_core_s_form_is_said_in_its_step);

/// A host that lends lines and no thread: it is asked where the A-DSP may go out, again where it had none to lend yet,
/// and not once there is one.
#[test]
fn a_line_the_host_lends_is_taken() {
    let mut c = Vec::new();
    work(&mut c, 40);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    work(&mut a, 40);
    count(&mut a, 0x3000);
    a.extend_from_slice(&far(CODE));
    let w = Work::of(c, a);
    let asked = Arc::new(Mutex::new(0));
    let lines = Lines::new({
        let asked = Arc::clone(&asked);
        move || {
            let mut n = asked.lock().unwrap();
            *n += 1;
            (*n == 3).then(|| line(0))
        }
    });
    let (mut one, mut two) = (w.build(), w.build_on(&Accel::default().with_line(Some(lines))));
    assert!(two.set_speed(&format!("{TWO_CORES}.stay"), true));
    // out whenever it may be: this phone sends nothing
    assert!(two.set_speed(&format!("{TWO_CORES}.idle"), true));
    assert!(two.set_speed(TWO_CORES, true));
    for p in POINTS {
        for n in [&mut one, &mut two] {
            run(n, p, &mut Vec::new());
        }
        assert!(state(&mut one) == state(&mut two), "at {p}");
    }
    assert!(two.two_cores_stats().outs > 0, "{:?}", two.two_cores_lines());
    assert_eq!(*asked.lock().unwrap(), 3);
}

/// An A-DSP with much work goes out for it within some 60 ms, though the phone sends nothing and its other cores sleep;
/// without that part only the three cores' work together sends it, looked at every 250 ms.
#[test]
fn its_own_work_sends_it_out_soon() {
    let mut c = Vec::new();
    stacks(&mut c);
    idle(&mut c);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    // one repeat, which needs no fetch: an instruction a cycle
    ins(&mut a, "0000110E kkkkkkkk kkkkkkkk", &[(b'k', 60_000)], None);
    nops(&mut a, 1);
    a.extend_from_slice(&far(CODE));
    let w = Work::of(c, a);
    let outs = |early: bool| {
        let mut n = w.build();
        // the DSPs' clock at which this loop runs some five instructions a step, as a film's decoder does
        let pll = n.fab_mut().d.pll[0].lle.as_deref_mut().expect("the PLL's DSP side");
        (pll.rate_num, pll.rate_den) = (5 * u64::from(pll.ref_hz), 1);
        for (part, on) in [("turns", true), ("early", early)] {
            assert!(n.set_speed(&format!("{TWO_CORES}.{part}"), on), "{part}");
        }
        assert!(n.set_speed(TWO_CORES, true));
        run(&mut n, 1_700_000, &mut Vec::new());
        n.two_cores_stats().outs
    };
    let (with, without) = (outs(true), outs(false));
    assert!(with > 0 && without == 0, "out {with} and {without} time(s)");
}

/// A host whose second node cannot be made, for want of memory or anything else: the A-DSP never goes out, and the
/// phone runs on one core.
#[test]
fn a_node_that_cannot_be_made_leaves_the_a_dsp_at_home() {
    let mut c = Vec::new();
    work(&mut c, 3);
    count(&mut c, SHARED + 0x1000);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    work(&mut a, 40);
    count(&mut a, 0x3000);
    a.extend_from_slice(&far(CODE));
    let w = Work::of(c, a);
    let (mut one, mut two) = (w.build(), w.build());
    two.lend_line(line_with(0, 64, Gone::BeforeItIsMade));
    assert!(two.set_speed(&format!("{TWO_CORES}.idle"), true));
    assert!(two.set_speed(TWO_CORES, true));
    for p in POINTS {
        for n in [&mut one, &mut two] {
            w.run(n, p, &mut Vec::new());
        }
        assert!(state(&mut one) == state(&mut two), "at {p}");
    }
    assert_eq!(two.two_cores_stats().outs, 0, "{:?}", two.two_cores_lines());
}

/// A core that is there and does nothing: the phone runs on one, and its end does not wait for the other for ever.
#[test]
fn a_core_that_stands_still_does_not_hold_the_phone_s_end_up() {
    let mut c = Vec::new();
    work(&mut c, 3);
    count(&mut c, SHARED + 0x1000);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    work(&mut a, 40);
    count(&mut a, 0x3000);
    a.extend_from_slice(&far(CODE));
    let (done, came) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let w = Work::of(c, a);
        let (mut one, mut two) = (w.build(), w.build());
        two.lend_line(line_with(0, 64, Gone::StandsStill));
        assert!(two.set_speed(&format!("{TWO_CORES}.idle"), true));
        assert!(two.set_speed(TWO_CORES, true));
        for p in POINTS {
            for n in [&mut one, &mut two] {
                w.run(n, p, &mut Vec::new());
            }
            assert!(state(&mut one) == state(&mut two), "at {p}");
        }
        assert_eq!(two.two_cores_stats().outs, 0, "{:?}", two.two_cores_lines());
        drop(two);
        done.send(()).unwrap();
    });
    let ended = came.recv_timeout(Duration::from_secs(60));
    assert_eq!(ended, Ok(()), "it failed, or its end waits");
}

/// A word lost between the two nodes: the second says again how far it is, and where that is lost too the A-DSP comes
/// home. Without it both would wait for ever.
#[test]
fn a_standstill_ends_with_the_a_dsp_at_home() {
    let mut c = Vec::new();
    work(&mut c, 3);
    count(&mut c, SHARED + 0x1000);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    work(&mut a, 40);
    count(&mut a, 0x3000);
    a.extend_from_slice(&far(CODE));
    let s = same_in(
        &Work::of(c, a),
        &[
            &["line that loses", "stay"],
            &["line that loses all", "stay", "lead.2000", "every.1000"],
        ],
    );
    assert_eq!(s[0].homes[10], 0, "said again: {:?}", s[0]);
    assert_eq!(s[1].homes[10], 1, "given home: {:?}", s[1]);
}

/// `n` words copied from data word `from` to `to` by a repeated `MOV *AR2+, *AR5+`, the pages MDP05 and MDP67.
fn copying(p: &mut Vec<u8>, from: u32, to: u32, n: u32) {
    pages(p, from >> 16, to >> 16);
    // MOV #from, AR2; MOV #to, AR5
    for (x, word) in [(0xA, from & 0xFFFF), (0xD, to & 0xFFFF)] {
        ins(
            p,
            "01110110 KKKKKKKK KKKKKKKK DDDD10xx",
            &[(b'K', word), (b'D', x)],
            None,
        );
    }
    ins(p, "0000110E kkkkkkkk kkkkkkkk", &[(b'k', n - 1)], None);
    ins(p, "10000000 mmmmmmnn nnnn01xx", &[(b'm', 0x11), (b'n', 0x29)], None);
    pages(p, 0, 0);
}

/// `MOV #from, MDP05` and `MOV #to, MDP67`: the pages of AR0 to AR4 and of AR5 to AR7.
fn pages(p: &mut Vec<u8>, from: u32, to: u32) {
    ins(p, "0001011E xxxxxkkk kkkk0001", &[(b'k', from)], None);
    ins(p, "0001011E xxxxxkkk kkkk0010", &[(b'k', to)], None);
}

/// Both DSPs copy where they share memory by a repeated instruction, each from words the other counts in while it
/// copies: each core makes the copies in one loop, and ends where every iteration a step of its own ends. The two ways
/// that run most of it again and again are thinned: they go back at every 23rd place, over the whole run.
fn both_dsps_copy_what_the_other_changes(ways: &[usize]) {
    both_dsps_copy(ways, true);
}

/// The same with no way thinned: set back at every place, and at every fifth with the second node far ahead.
#[test]
#[ignore = "the full size: the long tier's two-cores-heavy step (cargo xtask validate --tier long)"]
fn both_dsps_copy_what_the_other_changes_at_every_place() {
    both_dsps_copy(&[2, 10], false);
}

fn both_dsps_copy(ways: &[usize], thinned: bool) {
    let program = |mine: u32, others: u32| {
        let mut p = Vec::new();
        stacks(&mut p);
        copying(&mut p, SHARED + others, SHARED + mine, 100);
        count(&mut p, SHARED + mine + 0x40);
        work(&mut p, 2);
        copying(&mut p, SHARED + mine, 0x3000, 40);
        p.extend_from_slice(&far(CODE));
        p
    };
    let mut w = Work::of(program(0x1000, 0x1200), program(0x1200, 0x1000));
    // every copy made more than once by then
    w.points = vec![2_001, 8_009];
    let names: Vec<Vec<&str>> = (ways.iter())
        .map(|&k| {
            let thin = |n| match n {
                "back.1" | "back.5" if thinned => "back.23",
                n => n,
            };
            WAYS[k].iter().copied().map(thin).collect()
        })
        .collect();
    let names: Vec<&[&str]> = names.iter().map(Vec::as_slice).collect();
    for (way, s) in names.iter().zip(same_in(&w, &names)) {
        let forced: u64 = s.backs[3..].iter().sum();
        // set back at every nth place, n times the count is about the number of places: 9,586 where none is left out,
        // 9,568 at every 23rd
        if let Some(n) = way.iter().find_map(|n| n.strip_prefix("back.")) {
            let n: u64 = n.parse().unwrap();
            assert!(n * forced > 9_000, "{way:?}: set back {forced} times");
        }
    }
}

in_every_group!(both_dsps_copy_what_the_other_changes);

/// A line that is full at every item: what follows a set-back comes a word at a time, and how far the second node was
/// before it says nothing of the records after it.
#[test]
fn a_full_line_brings_every_record() {
    let mut c = Vec::new();
    work(&mut c, 3);
    count(&mut c, SHARED + 0x1000);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    work(&mut a, 3);
    copy(&mut a, SHARED + 0x1000, 0x3000);
    copy(&mut a, 0x3000, SHARED + 0x1002);
    a.extend_from_slice(&far(CODE));
    let s = same_in(
        &Work {
            points: vec![2_001, 4_003],
            ..Work::of(c, a)
        },
        &[
            &["narrow line", "stay"],
            &["narrow line", "stay", "random.5", "home.41", "every.1000"],
        ],
    );
    assert!(s[0].backs[0] > 0, "set back: {:?}", s[0]);
}

/// An A-DSP that does nothing but read the RAM both DSPs share makes more records in one run than the ring to its
/// thread holds. The machine's node goes on to the step the ring is whole to, and what waited follows as it makes
/// room: else each would wait for the other for ever.
#[test]
fn more_reads_than_the_ring_holds() {
    let mut c = Vec::new();
    work(&mut c, 40);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    for _ in 0..64 {
        ins(
            &mut a,
            "1010DDDD MMMMMMMM",
            &[(b'D', 9), (b'M', ABS23)],
            Some(SHARED + 0x1000),
        );
    }
    a.extend_from_slice(&far(CODE));
    let w = Work {
        points: vec![2_001, 90_011],
        ..Work::of(c, a)
    };
    let (done, came) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send(same_in(&w, &[&["turns"], &["line", "stay"], &["stay"]])));
    let s = came.recv_timeout(Duration::from_secs(120)).expect("both ends wait");
    // a run is 65,000 steps long, and the ring holds 16,384 records
    let fills = |s: &TwoCoresStats| s.accesses * 65_000 > 16_384 * s.steps_out;
    assert!(s.iter().all(fills), "{s:?}");
    assert_eq!(
        s.iter().map(|s| s.full > 0).collect::<Vec<_>>(),
        [false, false, true],
        "{s:?}"
    );
}

/// A core that is gone, while it runs ahead or as the A-DSP is to come home from it: the run ends, and says why. It
/// would wait for ever.
#[test]
fn a_core_that_is_gone_ends_the_run() {
    let mut c = Vec::new();
    work(&mut c, 3);
    count(&mut c, SHARED + 0x1000);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    work(&mut a, 10);
    copy(&mut a, SHARED + 0x1000, 0x3000);
    a.extend_from_slice(&far(CODE));
    let w = Arc::new(Work::of(c, a));
    for (gone, home) in [
        (Gone::At(0), 0),
        (Gone::At(1_000), 0),
        (Gone::At(4_000), 0),
        (Gone::At(4_000), 3),
        (Gone::OnTheWayHome, 3),
    ] {
        let (done, came) = std::sync::mpsc::channel::<()>();
        let w = Arc::clone(&w);
        let run = std::thread::spawn(move || {
            let _done = done;
            let mut n = w.build();
            n.lend_line(line_with(0, 64, gone));
            for name in [
                "stay",
                "idle",
                "silent",
                "lead.400",
                "every.1000",
                &format!("home.{home}"),
            ] {
                assert!(n.set_speed(&format!("{TWO_CORES}.{name}"), true), "{name}");
            }
            assert!(n.set_speed(TWO_CORES, true));
            w.run(&mut n, 20_011, &mut Vec::new());
            // the A-DSP home at the end, where nothing was asked of the far end since
            n.settle();
        });
        let ended = came.recv_timeout(Duration::from_secs(60));
        assert_eq!(ended, Err(RecvTimeoutError::Disconnected), "{gone:?}: it waits");
        let why = run.join().expect_err("the core is gone");
        let why = why
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or(why.downcast_ref().cloned());
        assert_eq!(why.as_deref(), Some("the A-DSP's processor core is gone"), "{gone:?}");
    }
}

/// No lead at all: the second node has nothing to do before the machine's node goes on, which waits for its step. On a
/// thread too the A-DSP comes home.
#[test]
fn a_standstill_ends_on_a_thread() {
    let mut c = Vec::new();
    work(&mut c, 3);
    count(&mut c, SHARED + 0x1000);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    work(&mut a, 40);
    count(&mut a, 0x3000);
    a.extend_from_slice(&far(CODE));
    let (done, came) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send(same_in(&Work::of(c, a), &[&["stay", "lead.0"]])));
    let s = came.recv_timeout(Duration::from_secs(60)).expect("both ends wait");
    assert_eq!(s[0].homes[10], 1, "given home: {:?}", s[0]);
}

/// The C-DSP counts in the RAM both share, and the A-DSP keeps the count as it finds it, now and again: a count read
/// ahead of time is an old one.
fn words_that_move_under_the_a_dsp_set_it_back(ways: &[usize]) {
    let mut c = Vec::new();
    work(&mut c, 3);
    count(&mut c, SHARED + 0x1000);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    work(&mut a, 40);
    copy(&mut a, SHARED + 0x1000, 0x3000);
    count(&mut a, SHARED + 0x1001);
    count(&mut a, 0x3000); // what follows depends on it
    copy(&mut a, 0x3000, SHARED + 0x1002);
    read_port(&mut a, 0x401D, 0x3003); // CTSISCCLR: the sleep clock's count at its own step
    copy(&mut a, 0x3003, SHARED + 0x1003);
    a.extend_from_slice(&far(CODE));
    for (k, s) in same_of(&Work::of(c, a), ways) {
        assert!(s.backs[0] > 20, "{:?}: values set it back: {s:?}", WAYS[k]);
        assert!(k != 2 || s.backs[3] > 50, "and every place it could go back to: {s:?}");
    }
}

in_every_group!(words_that_move_under_the_a_dsp_set_it_back);

/// Mail both ways between the DSPs, the A-DSP idle between: each line it is given wakes it in the step the other posts,
/// and its own mail wakes the C-DSP for the next.
#[test]
fn mail_wakes_each_dsp_in_its_step() {
    let cursor = SHARED + DSPS.cursors;
    let mut c = Vec::new();
    for head in [1, 2] {
        work(&mut c, 50);
        put(&mut c, cursor, head);
        put(&mut c, SHARED + 0x80, head);
        work(&mut c, 30);
        put(&mut c, cursor + TAIL, head); // taken
        port(&mut c, 0x4094, u32::from(C_MAIL)); // CTSIIIDR9: its line down again
        put(&mut c, TO_MCU, head);
    }
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    stacks(&mut a);
    put(&mut a, 0, 1 << 14); // IER0: the mail's vector
    let top = CODE + a.len() as u32;
    for head in [1, 2] {
        idle(&mut a);
        work(&mut a, 4);
        copy(&mut a, SHARED + 0x80, SHARED + 0x90);
        put(&mut a, cursor + HEAD, head);
        work(&mut a, 6);
        put(&mut a, cursor + TOOK, head);
        port(&mut a, 0x4094, u32::from(A_MAIL));
        put(&mut a, 1, 1 << 14); // IFR0
        count(&mut a, SHARED + 0x1001);
    }
    a.extend_from_slice(&far(top));
    let s = same(&Work::of(c, a));
    assert!(s.iter().all(|s| s.backs[1] > 5), "its lines set it back: {s:?}");
}

/// The A-DSP calls code in the RAM both share while the C-DSP rewrites it: a page it has never run brings it home, and
/// so does a write into one it runs.
#[test]
fn code_another_master_writes_is_run_at_home() {
    let at = 0x2000usize;
    // MOV #1, *(#3000h); RET, the constant's low byte rewritten by the C-DSP
    let mut code = Vec::new();
    put(&mut code, 0x3000, 1);
    ins(&mut code, "0100100E xxxxx100", &[], None);
    let mut c = Vec::new();
    for v in [0x1111, 0x2222] {
        work(&mut c, 160);
        put(&mut c, SHARED + 0x2100 / 2, v); // beside the code, on another page
        work(&mut c, 160);
        put(&mut c, SHARED + (at as u32 + 2) / 2, v); // the constant itself
    }
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    stacks(&mut a);
    work(&mut a, 20);
    let to = SHARED_CODE + at as u32;
    a.extend_from_slice(&[0x6C, (to >> 16) as u8, (to >> 8) as u8, to as u8]); // CALL P24
    copy(&mut a, 0x3000, SHARED + 0x1002);
    a.extend_from_slice(&far(CODE));
    let mut w = Work::of(c, a);
    w.shared.push((at, code));
    let s = same(&w);
    assert!(s.iter().all(|s| s.homes[1] > 0), "a new page brought it home: {s:?}");
    // but where it was home on its rest by then
    assert!(
        s.iter().all(|s| s.homes[7] + s.homes[8] > 0),
        "and a write into it: {s:?}"
    );
}

/// `n` words moved by channel `ch` of the A-DSP's transfer block, as its transfer task starts it: between the internal
/// RAM's data word `internal` (from `0x8000` on) and data word `external`, out of the internal RAM or into it.
fn transfer(p: &mut Vec<u8>, ch: usize, n: u32, internal: u32, external: u32, out: bool) {
    let way = if out { xfer::TO_EXTERNAL } else { 0 };
    let at = |r| u32::from(Xfer::channel_port(ch, r));
    port16(p, at(reg::COUNT), n);
    port16(p, at(reg::CONTROL), u32::from(way));
    port16(p, at(reg::INTERNAL), internal - 0x8000);
    port16(p, at(reg::EXTERNAL_HI), external >> 16);
    port16(p, at(reg::EXTERNAL_LO), external & 0xFFFF);
    port16(p, at(reg::CONTROL), u32::from(way | xfer::START));
}

/// Where the ways of a program that moves words are compared: a set-back moves them all again, so it runs less far.
const MOVED: [u64; 3] = [2_001, 5_003, 8_009];

/// The A-DSP's transfer block while it is out: words into the SDRAM, a table from the flash, and words from the RAM the
/// C-DSP writes in the same steps. The A-DSP counts in the words it sends, so a set-back moves them again, and the
/// channels' ports are set anew each time, so it moves what the channel stood for then.
fn its_transfer_block_moves_words_out_there(ways: &[usize]) {
    let mut c = Vec::new();
    count(&mut c, SHARED + 0x1000);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    for turn in 0..2 {
        count(&mut a, 0x3000);
        copy(&mut a, 0x3000, 0xB000 + turn);
        work(&mut a, 10);
        copy(&mut a, SHARED + 0x1000, 0xB002);
        transfer(&mut a, 0, 24 + turn, 0xB000 + turn, 0x60_1000 + 0x100 * turn, true);
        transfer(&mut a, 1, 12, 0xB100, 0x70_0000 + 8 * turn, false);
        transfer(&mut a, 0, 5, 0xB202, SHARED + 0x1000 - turn, false);
        copy(&mut a, 0xB203, 0xB003);
        copy(&mut a, 0xB101, SHARED + 0x1003);
        read_port(&mut a, u32::from(xfer::port::DONE), 0xB004);
        copy(&mut a, 0xB004, SHARED + 0x1004);
    }
    a.extend_from_slice(&far(CODE));
    let mut w = Work::of(c, a);
    w.points = MOVED.to_vec();
    for (k, s) in same_of(&w, ways) {
        assert_eq!(s.homes[3], 0, "{:?}: it stays out: {s:?}", WAYS[k]);
        assert!(s.backs[0] > 20, "{:?}: values set it back: {s:?}", WAYS[k]);
    }
}

in_every_group!(its_transfer_block_moves_words_out_there);

/// The same moves with the switch off: each is the machine's.
#[test]
fn without_its_part_each_transfer_brings_it_home() {
    let mut a = Vec::new();
    count(&mut a, 0x3000);
    copy(&mut a, 0x3000, 0xB000);
    transfer(&mut a, 0, 4, 0xB000, 0x60_1000, true);
    work(&mut a, 10);
    a.extend_from_slice(&far(CODE));
    let mut c = Vec::new();
    copy(&mut c, 0x60_1000, SHARED + 0x1001);
    c.extend_from_slice(&far(CODE));
    let s = same_in(&Work::of(c, a), &[&["turns"], &["turns", "-transfers"]]);
    assert_eq!(s[0].homes[3], 0, "{s:?}");
    assert!(s[1].homes[3] > 0, "{s:?}");
}

/// Words the C-DSP writes to the SDRAM in the same steps, one on each side of a page's edge a move crosses, and one the
/// A-DSP wrote there itself before the move: what the move read shows in the RAM the two share.
fn moves_from_the_sdram() -> Work {
    let mut c = Vec::new();
    for word in [0x60_107D, 0x60_1081] {
        count(&mut c, word);
    }
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    for turn in 0..2 {
        work(&mut a, 10);
        count(&mut a, 0x3000);
        copy(&mut a, 0x3000, 0x60_107C);
        transfer(&mut a, 2, 7 + turn, 0xB000, 0x60_107C, false);
        for (from, to) in [(0xB000, 0x1000), (0xB001, 0x1001), (0xB005, 0x1002)] {
            copy(&mut a, from, SHARED + to + 8 * turn);
        }
        // the words moved go out again
        transfer(&mut a, 0, 7, 0xB000, 0x60_2000 + 0x100 * turn, true);
    }
    a.extend_from_slice(&far(CODE));
    let mut w = Work::of(c, a);
    w.points = MOVED.to_vec();
    w
}

/// The A-DSP's transfer block reads the SDRAM while it is out: the words others wrote set it back, and it stays out.
fn its_transfer_block_reads_the_sdram_out_there(ways: &[usize]) {
    for (k, s) in same_of(&moves_from_the_sdram(), ways) {
        assert_eq!(s.homes[3], 0, "{:?}: it stays out: {s:?}", WAYS[k]);
        // where every place sets it back, it reads each word again before one can differ
        let every = WAYS[k].contains(&"back.1");
        assert!(every || s.backs[0] > 20, "{:?}: words set it back: {s:?}", WAYS[k]);
    }
}

in_every_group!(its_transfer_block_reads_the_sdram_out_there);

/// The same with the switch off: such a move is the machine's.
#[test]
fn without_its_part_a_move_from_the_sdram_brings_it_home() {
    let s = same_in(&moves_from_the_sdram(), &[&["turns"], &["turns", "-moves-in"]]);
    assert_eq!(s[0].homes[3], 0, "{s:?}");
    assert!(s[1].homes[3] > 0, "{s:?}");
}

/// The MCU holds the A-DSP and releases it in turns: a hold is the machine's, and brings it home.
fn a_hold_brings_it_home(ways: &[usize]) {
    let mut c = Vec::new();
    idle(&mut c);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    work(&mut a, 30);
    count(&mut a, SHARED + 0x1001);
    a.extend_from_slice(&far(CODE));
    let mut w = Work::of(c, a);
    w.turns = [HELD, RELEASED];
    for (k, s) in same_of(&w, ways) {
        assert!(s.homes[6] > 0, "{:?}: {s:?}", WAYS[k]);
    }
}

in_every_group!(a_hold_brings_it_home);

/// The MCU meets the A-DSP's block at every turn of a short loop, while the A-DSP counts there and keeps what the MCU
/// leaves: `mcu` is its program, given where the count lies and where it leaves a word. The block is as it was when the
/// A-DSP left, so each access has it home first.
fn an_access_to_its_block(mcu: impl Fn(u32, u32) -> Vec<u32>) {
    let (counted, left, kept) = (in_block(0x1000), in_block(0x1001), in_block(0x1002));
    let mut c = Vec::new();
    idle(&mut c);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    nops(&mut a, 5);
    count(&mut a, counted.0);
    copy(&mut a, left.0, kept.0);
    copy(&mut a, left.0, SHARED + 0x1002);
    a.extend_from_slice(&far(CODE));
    let mut w = Work::of(c, a);
    w.mcu = Some(mcu(counted.1, left.1));
    let s = same(&w);
    assert!(s.iter().all(|s| s.homes[9] > 0), "{s:?}");
    let mut n = w.build();
    run(&mut n, 20_011, &mut Vec::new());
    let f = n.fab_mut();
    let word = &f.stores.bytes(f.ids.adsp)[0x2004..0x2006];
    assert!(word != [0; 2], "the A-DSP kept nothing of the MCU's");
}

/// The MCU adds the count up and stores the sum.
#[test]
fn an_access_to_its_block_brings_it_home() {
    an_access_to_its_block(|counted, left| {
        // LDRH r7, [r4]; ADD r6, r6, r7; STRH r6, [r5]
        turns_of(&[], &[counted, left, 0], &[0xE1D4_70B0, 0xE086_6007, 0xE1C5_60B0])
    });
}

/// The MCU polls the count.
#[test]
fn a_poll_of_its_block_brings_it_home() {
    an_access_to_its_block(|counted, left| {
        // LDRH r7, [r4]; TST r7, #16; BEQ to the first; ADD r6, r6, r7; STRH r6, [r5], then until the bit is down
        let turn = [
            0xE1D4_70B0,
            0xE317_0010,
            0x0AFF_FFFC,
            0xE086_6007,
            0xE1C5_60B0,
            0xE1D4_70B0,
            0xE317_0010,
            0x1AFF_FFFC,
        ];
        turns_of(&[], &[counted, left, 0], &turn)
    });
}

/// A DMA channel moves the count: channel 1, one half-word a start, by the display port's request.
#[test]
fn a_dma_of_its_block_brings_it_home() {
    an_access_to_its_block(|counted, left| {
        let on = sdma::BASE + sdma::CHANNEL;
        turns_of(
            &[
                (brain::BASE + Row::Drsr.offset(), 7 << 4),
                (on + sdma::reg::SRCP, counted),
                (on + sdma::reg::SRCI, 0),
                (on + sdma::reg::SRCS, 16),
                (on + sdma::reg::DSTP, left),
                (on + sdma::reg::DSTI, 0),
                (on + sdma::reg::DSTS, 16),
                (on + sdma::reg::COUNT, 0),
            ],
            &[on + sdma::reg::COMMAND, sdma::START],
            &[0xE584_5000], // STR r5, [r4]
        )
    });
}

/// The C-DSP refills MFI's transmit FIFO at each of its requests and sleeps until the next, while it now and again
/// rewrites code the A-DSP runs, which brings that one home for a rest. A refill in a window of its own brings the next
/// request's due nearer than the blocks' other dues, though not nearer than the rest's end: the phase at that due stays.
#[test]
fn a_due_brought_nearer_during_a_rest_is_kept() {
    let mut code = Vec::new();
    put(&mut code, 0x3000, 1);
    ins(&mut code, "0100100E xxxxx100", &[], None); // RET
    let at = 0x2000usize;
    let mut c = Vec::new();
    stacks(&mut c);
    put(&mut c, 0, 1 << 3); // IER0: MFI's transmit request alone
    for k in 0..32 {
        port(&mut c, MFITXSR, k); // the FIFO's other half, so that the request falls and rises again
    }
    let top = CODE + c.len() as u32;
    for v in [0x1111, 0x2222] {
        for _ in 0..4 {
            work(&mut c, 2);
            for k in 0..32 {
                port(&mut c, MFITXSR, k);
            }
            put(&mut c, 1, 1 << 3); // IFR0: the request taken
            idle(&mut c);
        }
        put(&mut c, SHARED + (at as u32 + 2) / 2, v);
    }
    c.extend_from_slice(&far(top));
    let mut a = Vec::new();
    stacks(&mut a);
    work(&mut a, 20);
    let to = SHARED_CODE + at as u32;
    a.extend_from_slice(&[0x6C, (to >> 16) as u8, (to >> 8) as u8, to as u8]); // CALL P24
    count(&mut a, SHARED + 0x1001);
    a.extend_from_slice(&far(CODE));
    let mut w = Work::of(c, a);
    w.shared.push((at, code));
    w.sends = true;
    w.points = vec![5_003, 20_011, 40_009, 60_013];
    let s = same(&w);
    assert!(s[0].homes[7] > 1, "written code brings it home: {:?}", s[0]);
}

/// The C-DSP refills MFI's transmit FIFO, its last word in the step in which the A-DSP lets its mail's line down, and
/// the A-DSP's next access, one that touches no block, falls on the step the refill's due comes to: that due is the
/// blocks' own, not the A-DSP's. Two waits of the A-DSP, a little longer each time, find the two steps.
#[test]
fn a_due_on_the_step_of_the_next_access_is_kept() {
    let cursor = SHARED + DSPS.cursors;
    let refill = |c: &mut Vec<u8>| {
        for k in 0..32 {
            port(c, MFITXSR, k);
        }
    };
    let mut c = Vec::new();
    stacks(&mut c);
    put(&mut c, 0, 1 << 3); // IER0: MFI's transmit request alone
    refill(&mut c);
    let top = CODE + c.len() as u32;
    for head in [1, 2] {
        idle(&mut c);
        put(&mut c, 1, 1 << 3); // IFR0: the request taken
        put(&mut c, cursor, head);
        refill(&mut c);
        idle(&mut c);
        put(&mut c, 1, 1 << 3);
        refill(&mut c);
    }
    c.extend_from_slice(&far(top));
    let mut a = Vec::new();
    stacks(&mut a);
    put(&mut a, 0, 1 << 14); // IER0: the mail's vector
    let top = CODE + a.len() as u32;
    let mut head = 1;
    for to_line in 66..69 {
        for to_access in 11..19 {
            idle(&mut a);
            put(&mut a, 1, 1 << 14);
            put(&mut a, cursor + TOOK, head);
            nops(&mut a, to_line);
            port(&mut a, 0x4094, 1); // CTSIIIDR9 bit 0
            work(&mut a, 53);
            nops(&mut a, to_access);
            copy(&mut a, SHARED + 0x1000, 0x3003);
            head = 3 - head;
        }
    }
    a.extend_from_slice(&far(top));
    let mut w = Work::of(c, a);
    w.sends = true;
    w.points = vec![15_013, 30_011, 45_007];
    let s = same(&w);
    assert!(s[0].slots > 100, "the A-DSP woke for each: {:?}", s[0]);
}

/// The switch turned off and on in the middle, by turns and on a thread: the A-DSP is home at once, with nothing lost.
#[test]
fn the_switch_can_move_at_any_step() {
    let mut c = Vec::new();
    work(&mut c, 3);
    count(&mut c, SHARED + 0x1000);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    work(&mut a, 10);
    copy(&mut a, SHARED + 0x1000, 0x3000);
    copy(&mut a, 0x3000, SHARED + 0x1002);
    a.extend_from_slice(&far(CODE));
    let w = Work::of(c, a);
    let (mut one, mut two) = (w.build(), w.build());
    let (mut said, mut says) = (Vec::new(), Vec::new());
    for (k, p) in (1..36u64).map(|k| k * 577 + k * k % 13).enumerate() {
        assert!(two.set_speed(&format!("{TWO_CORES}.idle"), true));
        assert!(two.set_speed(TWO_CORES, k % 3 != 0));
        assert!(two.set_speed(&format!("{TWO_CORES}.turns"), k % 2 != 0));
        assert!(two.set_speed(&format!("{TWO_CORES}.stay"), true));
        run(&mut one, p, &mut said);
        run(&mut two, p, &mut says);
        if k % 7 == 0 {
            for (w, g) in state(&mut one).iter().zip(state(&mut two)) {
                assert!(*w == g, "section {} differs at step {p}", w.0);
            }
        }
    }
    assert_eq!(said, says);
    assert!(two.two_cores_stats().outs > 10, "{:?}", two.two_cores_lines());
}

/// The A-DSP of a phone that listens: it sleeps until each codec frame's request and keeps the frame's word, one after
/// another from [`HEARD`].
fn listener() -> Vec<u8> {
    let mut a = Vec::new();
    stacks(&mut a);
    put(&mut a, 0, 1 << 4); // IER0: the codec's vector
    put(&mut a, 0x3001, HEARD);
    ins(&mut a, "1010DDDD MMMMMMMM", &[(b'D', 10), (b'M', ABS23)], Some(0x3001)); // MOV *(#0x3001), AR2
    port16(&mut a, UIFCRCR, 0x3C00);
    idle(&mut a);
    let top = CODE + a.len() as u32;
    put(&mut a, 1, 1 << 4); // IFR0
    ins(&mut a, "1010DDDD MMMMMMMM", &[(b'D', 9), (b'M', PORT16)], Some(UIFCTDB)); // MOV port(#UIFCTDB), AR1
    ins(&mut a, "1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', 0x43)], None); // MOV AR1, *AR2+
    port16(&mut a, CTSI_IIDR5, 1 << 5);
    idle(&mut a);
    a.extend_from_slice(&far(top));
    a
}

/// [`listener`] that acknowledges each frame and clears its flag at once and then, `delay` + 1 cycles later and a cycle
/// more each turn, writes `IFR0`'s flags back as 05.50's voice port's start does (`OR #20h, mmap(@IFR0)`): past the next
/// frame's end that clears its flag, and the frame after asks anew (`ngfxe_node_tiku::dsp::lines`).
fn listener_writing_flags_back(delay: u32) -> Vec<u8> {
    let mut a = Vec::new();
    stacks(&mut a);
    put(&mut a, 0, 1 << 4); // IER0: the codec's vector
    put(&mut a, 0x3B, delay); // CSR
    put(&mut a, 0x3001, HEARD);
    ins(&mut a, "1010DDDD MMMMMMMM", &[(b'D', 10), (b'M', ABS23)], Some(0x3001)); // MOV *(#0x3001), AR2
    port16(&mut a, UIFCRCR, 0x3C00);
    idle(&mut a);
    let top = CODE + a.len() as u32;
    ins(&mut a, "1010DDDD MMMMMMMM", &[(b'D', 9), (b'M', PORT16)], Some(UIFCTDB)); // MOV port(#UIFCTDB), AR1
    ins(&mut a, "1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', 0x43)], None); // MOV AR1, *AR2+
    port16(&mut a, CTSI_IIDR5, 1 << 5);
    put(&mut a, 1, 1 << 4); // IFR0
    ins(&mut a, "0100100E xxxxx000", &[], None); // RPT CSR
    ins(&mut a, "0010000E", &[], None);
    count(&mut a, 0x3B);
    // OR #20h, *(#1): IFR0
    ins(
        &mut a,
        "11110101 MMMMMMMM kkkkkkkk kkkkkkkk",
        &[(b'M', ABS23), (b'k', 0x20)],
        Some(1),
    );
    idle(&mut a);
    a.extend_from_slice(&far(top));
    a
}

/// The words [`listener`] kept in `n`, `count` of them.
fn heard(n: &TikuNode, count: usize) -> Vec<u16> {
    let f = n.fab();
    let at = 2 * HEARD as usize;
    let words = f.stores.bytes(f.ids.adsp_iram)[at..][..2 * count].chunks_exact(2);
    words.map(|w| u16::from_be_bytes([w[0], w[1]])).collect()
}

fn listening(host: &[(u64, Say)], points: &[u64]) -> Work {
    let mut c = Vec::new();
    idle(&mut c);
    c.extend_from_slice(&far(CODE));
    let mut w = Work::of(c, listener());
    // a sound louder from sample to sample
    w.sound = Some((1..=400).map(|k| k * 16).collect());
    w.host = host.to_vec();
    w.points = points.to_vec();
    w
}

/// By turns, on a thread and at the far end of a line, nothing asked for: [`WAYS`]' own numbers.
const PLAIN: [usize; 3] = [0, 1, 11];

/// The phone listens to a sound: the second node hears it ahead, so no word of it sets the A-DSP back but where the
/// phone starts to listen.
#[test]
fn the_second_node_hears_the_microphone_s_sound() {
    let w = listening(&[(9_002, Say::Listen(true))], &[39_011, 98_013]);
    let mut one = w.build();
    w.run(&mut one, 98_013, &mut Vec::new());
    let words = heard(&one, 28);
    assert!(
        words[4..].is_sorted_by(|a, b| a < b),
        "each frame's own word: {words:?}"
    );
    let s = same(&w);
    for k in PLAIN {
        assert!(s[k].ears[1] <= 2, "{:?}: {:?}", WAYS[k], s[k]);
        assert!(s[k].steps_out > 90_000, "{:?}: {:?}", WAYS[k], s[k]);
    }
}

/// The phone's own tone ends while it listens: the sound is heard from its start again, by the second node too.
#[test]
fn the_microphone_s_sound_starts_again_after_the_phone_s_own() {
    let tone = [
        (9_002, Say::Listen(true)),
        (30_004, Say::Plays(true)),
        (60_001, Say::Plays(false)),
    ];
    let w = listening(&tone, &[39_011, 98_013]);
    let mut one = w.build();
    w.run(&mut one, 98_013, &mut Vec::new());
    let words = heard(&one, 28);
    let again: Vec<usize> = (5..28).filter(|&k| words[k] < words[k - 1]).collect();
    assert_eq!(again.len(), 1, "once, after the tone: {words:?}");
    let s = same(&w);
    for k in PLAIN {
        assert!(s[k].steps_out > 85_000, "{:?}: {:?}", WAYS[k], s[k]);
    }
}

/// A codec frame whose flag the A-DSP cleared before it served it: the frame after asks anew, on the A-DSP's own core
/// as by turns, wherever it is set back.
#[test]
fn a_frame_after_a_cleared_flag_asks_anew_on_a_core_of_its_own() {
    let mut w = listening(&[(9_002, Say::Listen(true))], &[39_011, 130_013]);
    let cycles = {
        let mut n = w.build();
        w.run(&mut n, 100, &mut Vec::new());
        let k = *n.dsp_agents().unwrap()[1].agent.core().clock();
        TIME_BASE.master_hz() / ngfxe_ip_upp::uif::codec::FRAME_HZ * k.den / k.num
    };
    w.programs[1] = listener_writing_flags_back(cycles as u32 - 60);
    let mut one = w.build();
    w.run(&mut one, 130_013, &mut Vec::new());
    let turns = u64::from(one.dsp_agents().unwrap()[1].agent.core().regs().csr) - (cycles - 60);
    // of 40 frames, each until the store meets the next one's flag, then every other one
    assert!((15..35).contains(&turns), "{turns} turns");
    let s = same(&w);
    for k in PLAIN {
        assert!(s[k].steps_out > 100_000, "{:?}: {:?}", WAYS[k], s[k]);
    }
    // the A-DSP asleep with the codec's vector off: each frame's request wakes it for no bundle
    let mut a = Vec::new();
    port16(&mut a, UIFCRCR, 0x3C00);
    idle(&mut a);
    idle(&mut a);
    a.extend_from_slice(&far(CODE));
    w.programs[1] = a;
    let _ = same_of(&w, &PLAIN);
}

/// A live microphone in a call: allowed after the answer and taken away before the end, its samples pushed unevenly and
/// in the middle of a frame, once so late that its queue ran dry, once so many that the oldest go. The second node takes
/// the same sample in each frame, also where a push comes after it ran past it, and the A-DSP stays out meanwhile.
#[test]
fn the_second_node_hears_a_live_microphone() {
    let call = [
        (9_002, Say::Listen(true)),
        (15_000, Say::Live(true)),
        (15_000, Say::Push(300, 12)),
        (24_111, Say::Push(312, 3)),
        (24_500, Say::Push(315, 1)),
        (37_003, Say::Push(316, 9)),
        // dry from about step 96,000
        (126_007, Say::Push(330, 5)),
        (131_000, Say::Push(335, 40)),
        (166_001, Say::Live(false)),
        (179_000, Say::Listen(false)),
    ];
    let w = listening(&call, &[60_013, 110_007, 195_009]);
    let mut one = w.build();
    w.run(&mut one, 195_009, &mut Vec::new());
    let words = heard(&one, 58);
    let quiet = words[6..50].iter().filter(|w| **w == 0).count();
    assert!((4..30).contains(&quiet), "the gap is heard: {words:?}");
    let s = same(&w);
    for k in PLAIN {
        assert!(s[k].ears[0] >= 7, "each push is sent on: {:?}: {:?}", WAYS[k], s[k]);
        // a push it ran past sets it back, once
        assert!((1..=12).contains(&s[k].ears[1]), "{:?}: {:?}", WAYS[k], s[k]);
        assert!(s[k].steps_out > 185_000, "{:?}: {:?}", WAYS[k], s[k]);
    }
    // and where the split is given up while the phone listens
    for s in same_in(&w, &[&["stay", "deaf"], &["line", "stay", "deaf"]]) {
        assert!((10_000..40_000).contains(&s.steps_out), "{s:?}");
    }
}

/// The A-DSP of a phone in a call through a Bluetooth headset, as 05.50's: its own serial port started with the frame
/// sync left to the module, the frame's request unmasked. Each frame's word is kept, one after another from [`HEARD`],
/// and said back.
fn talker() -> Vec<u8> {
    let mut a = Vec::new();
    stacks(&mut a);
    put(&mut a, 0, 1 << 5); // IER0: the port's vector
    put(&mut a, 0x3001, HEARD);
    ins(&mut a, "1010DDDD MMMMMMMM", &[(b'D', 10), (b'M', ABS23)], Some(0x3001)); // MOV *(#0x3001), AR2
    port16(&mut a, DSPSIO + SPC / 2, 0x0008);
    port16(&mut a, ADSP_IMCR6, 1 << 14);
    port16(&mut a, DSPSIO + SPC / 2, 0x00C8);
    idle(&mut a);
    let top = CODE + a.len() as u32;
    put(&mut a, 1, 1 << 5); // IFR0
    let (drr, dxr) = (Some(DSPSIO + DRR / 2), Some(DSPSIO + DXR / 2));
    ins(&mut a, "1010DDDD MMMMMMMM", &[(b'D', 9), (b'M', PORT16)], drr); // MOV port(#DSPSIODRR), AR1
    ins(&mut a, "1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', 0x43)], None); // MOV AR1, *AR2+
    ins(&mut a, "1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', PORT16)], dxr); // MOV AR1, port(#DSPSIODXR)
    port16(&mut a, CTSI_IIDR6, 1 << 14);
    idle(&mut a);
    a.extend_from_slice(&far(top));
    a
}

/// A call through a Bluetooth headset: frames come only while the voice link stands, each with the microphone's next
/// sample in the pins' thirteen bits, and the second node hears them ahead; the link's rise and fall alone set it back.
#[test]
fn the_second_node_hears_a_headset() {
    const FRAME: u64 = 26_000_000 / 8_000;
    let (up, down) = (15_000, 120_007);
    let mut w = listening(&[(up, Say::Voice(true)), (down, Say::Voice(false))], &[]);
    w.programs[1] = talker();
    w.headset = true;
    w.points = vec![12_000, 60_011, 130_013];
    let mut one = w.build();
    w.run(&mut one, 130_013, &mut Vec::new());
    let words = heard(&one, 40);
    let n = ((down - up) / FRAME) as usize;
    // the sound's sample k is 2 k in those bits, the headset's own noise takes one off at most
    let sound: Vec<u16> = words[..n].iter().map(|w| w.div_ceil(2)).collect();
    let want: Vec<u16> = (1..=n as u16).collect();
    assert_eq!((sound, words[n]), (want, 0), "{words:?}");
    let s = same(&w);
    for k in PLAIN {
        assert!(s[k].ears[1] <= 2, "{:?}: {:?}", WAYS[k], s[k]);
        assert!(s[k].steps_out > 120_000, "{:?}: {:?}", WAYS[k], s[k]);
    }
}

/// The phone goes on by turns while the second node is made on its thread, and the A-DSP goes out once it is.
#[test]
fn the_phone_goes_on_while_the_second_node_is_made() {
    let mut c = Vec::new();
    idle(&mut c);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    work(&mut a, 10);
    count(&mut a, SHARED + 0x1001);
    a.extend_from_slice(&far(CODE));
    let mut w = Work::of(c, a);
    let mut one = w.build();
    w.core = Arc::new((Mutex::new(false), Condvar::new()));
    let mut two = w.build();
    assert!(two.set_speed(&format!("{TWO_CORES}.idle"), true));
    assert!(two.set_speed(TWO_CORES, true));
    // a run that waited for the thread would be let go on after a while, and is found out below
    let up = Arc::clone(&w.core);
    let let_go = move || {
        *up.0.lock().unwrap() = true;
        up.1.notify_all();
    };
    let late = let_go.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(20));
        late();
    });
    let mut same_at = |step: u64, two: &mut TikuNode| {
        let (mut said, mut says) = (Vec::new(), Vec::new());
        run(&mut one, step, &mut said);
        run(two, step, &mut says);
        assert_eq!(said, says);
        for (w, g) in state(&mut one).iter().zip(state(two)) {
            assert!(*w == g, "section {} differs at step {step}", w.0);
        }
    };
    same_at(40_009, &mut two);
    assert_eq!(two.two_cores_stats().outs, 0, "nothing to go out to yet");
    let_go();
    let mut step = 40_009;
    while two.two_cores_stats().outs == 0 {
        std::thread::sleep(Duration::from_millis(5));
        step += 5_003;
        assert!(step < 20_000_000, "it goes out once the second node is made");
        same_at(step, &mut two);
    }
    same_at(step + 30_011, &mut two);
}

/// The A-DSP goes out where it works, at home while it idles: there a core of its own gains nothing.
#[test]
fn an_idle_a_dsp_stays_home() {
    let mut c = Vec::new();
    work(&mut c, 40);
    c.extend_from_slice(&far(CODE));
    let mut idles = Vec::new();
    stacks(&mut idles);
    idle(&mut idles);
    let mut works = Vec::new();
    work(&mut works, 40);
    works.extend_from_slice(&far(CODE));
    let outs = |a: Vec<u8>, part: Option<&str>| {
        let w = Work::of(c.clone(), a);
        let mut n = w.build();
        for name in ["turns"].into_iter().chain(part) {
            assert!(n.set_speed(&format!("{TWO_CORES}.{name}"), true), "{name}");
        }
        assert!(n.set_speed(TWO_CORES, true));
        w.run(&mut n, 60_000, &mut Vec::new());
        n.two_cores_stats().outs
    };
    assert_eq!(outs(idles.clone(), Some("silent")), 0, "idle: at home");
    assert_eq!(outs(works.clone(), Some("silent")), 1, "at work: out");
    assert_eq!(
        outs(works.clone(), None),
        0,
        "at work, but the phone sends nothing: at home"
    );
    assert_eq!(
        outs(works.clone(), Some("load.1")),
        1,
        "with much work in the phone: out, though it sends nothing"
    );
    assert_eq!(outs(works, Some("load.9")), 0, "with less than that: at home");
    assert_eq!(
        outs(idles.clone(), Some("load.1")),
        0,
        "and idle at home, whatever the others do"
    );
    assert_eq!(outs(idles, Some("idle")), 1, "and out idle where a test asks for it");
}

/// A run may end with the A-DSP out: its steps out there count all the same, in the counts and in the report.
#[test]
fn the_steps_of_a_trip_under_way_count() {
    let mut c = Vec::new();
    work(&mut c, 40);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    work(&mut a, 40);
    count(&mut a, 0x3000);
    a.extend_from_slice(&far(CODE));
    let w = Work::of(c, a);
    let mut n = w.build();
    for name in ["turns", "idle"] {
        assert!(n.set_speed(&format!("{TWO_CORES}.{name}"), true), "{name}");
    }
    assert!(n.set_speed(TWO_CORES, true));
    w.run(&mut n, 60_000, &mut Vec::new());
    let (s, lines) = (n.two_cores_stats(), n.two_cores_lines());
    assert_eq!((s.outs, s.homes.iter().sum::<u64>()), (1, 0), "still out: {lines:?}");
    assert!((50_000..=60_000).contains(&s.steps_out), "{lines:?}");
    assert!(
        lines[0].contains(&format!("two-cores out 1 time(s), {} steps;", s.steps_out)),
        "{lines:?}"
    );
}

/// How long the A-DSP was out is read while the phone runs, a trip under way included; listed only once it went out.
#[test]
fn the_time_on_the_second_core_is_listed_once_it_went_out() {
    let mut c = Vec::new();
    work(&mut c, 40);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    work(&mut a, 40);
    count(&mut a, 0x3000);
    a.extend_from_slice(&far(CODE));
    let w = Work::of(c, a);
    let listed = |n: &TikuNode| {
        let mut all = Vec::new();
        n.inspectors(&mut all);
        all.iter()
            .filter(|i| i.name == names::SECOND_CORE)
            .map(|i| i.at)
            .collect::<Vec<_>>()
    };
    let mut n = w.build();
    w.run(&mut n, 60_000, &mut Vec::new());
    assert_eq!(
        (listed(&n), n.inspect("tiku.adsp", names::SECOND_CORE)),
        (vec![], None),
        "never out"
    );
    let mut n = w.build();
    for name in ["turns", "idle"] {
        assert!(n.set_speed(&format!("{TWO_CORES}.{name}"), true), "{name}");
    }
    assert!(n.set_speed(TWO_CORES, true));
    w.run(&mut n, 60_000, &mut Vec::new());
    let s = n.two_cores_stats();
    assert_eq!((s.outs, s.homes.iter().sum::<u64>()), (1, 0), "still out");
    assert_eq!(listed(&n), ["tiku.adsp"]);
    // 26,000 steps are a millisecond, and most of the run's 60,000 were out there
    let ms = s.steps_out / 26_000;
    assert!((1..=2).contains(&ms), "{s:?}");
    assert_eq!(
        n.inspect("tiku.adsp", names::SECOND_CORE),
        Some(Inspection::Counters(vec![(names::SECOND_CORE_MS, ms)]))
    );
    assert_eq!(n.inspect("tiku.cdsp", names::SECOND_CORE), None, "the A-DSP's alone");
}

/// While the A-DSP is out, the sections here are of an earlier step: a save that didn't bring it home first is refused.
#[test]
fn a_save_with_the_a_dsp_out_is_refused() {
    let mut c = Vec::new();
    work(&mut c, 40);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    work(&mut a, 40);
    count(&mut a, 0x3000);
    a.extend_from_slice(&far(CODE));
    let w = Work::of(c, a);
    let mut n = w.build();
    for name in ["turns", "idle"] {
        assert!(n.set_speed(&format!("{TWO_CORES}.{name}"), true), "{name}");
    }
    assert!(n.set_speed(TWO_CORES, true));
    let mut step = 0;
    while n.two_cores_stats().outs == n.two_cores_stats().homes.iter().sum::<u64>() {
        step += 1_000;
        assert!(step < 60_000, "it never went out: {:?}", n.two_cores_lines());
        w.run(&mut n, step, &mut Vec::new());
    }
    let sections = n.sections().len();
    for k in 0..sections {
        let e = save("test", &mut Section(&mut n, k)).unwrap_err();
        assert!(e.why.contains("the A-DSP is out"), "section {k}: {}", e.why);
    }
    n.settle();
    for k in 0..sections {
        assert!(save("test", &mut Section(&mut n, k)).is_ok(), "section {k}");
    }
}

/// The machine's audit saves and restores the sections at every skip it checks: under it the A-DSP is home and stays
/// there, and goes out again after it.
#[test]
fn under_the_audit_it_stays_home() {
    let mut c = Vec::new();
    work(&mut c, 40);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    work(&mut a, 40);
    count(&mut a, 0x3000);
    a.extend_from_slice(&far(CODE));
    let w = Work::of(c, a);
    let (mut one, mut two) = (w.build(), w.build());
    for name in ["turns", "idle"] {
        assert!(two.set_speed(&format!("{TWO_CORES}.{name}"), true), "{name}");
    }
    assert!(two.set_speed(TWO_CORES, true));
    let mut seen = Vec::new();
    for (step, whole) in [(20_000, false), (40_000, true), (60_000, false)] {
        two.keep_whole(whole);
        for n in [&mut one, &mut two] {
            w.run(n, step, &mut Vec::new());
        }
        seen.push(two.two_cores_stats().outs);
        if whole {
            // as the audit saves: no settle before it
            let sections = two.sections().len();
            assert!((0..sections).all(|k| save("test", &mut Section(&mut two, k)).is_ok()));
        }
        // the first stop leaves it out, for the audit to bring home
        if step > 20_000 {
            assert!(state(&mut one) == state(&mut two), "at {step}");
        }
    }
    assert!(
        seen[0] > 0 && seen[1] == seen[0] && seen[2] > seen[1],
        "{seen:?}: {:?}",
        two.two_cores_lines()
    );
}

/// An A-DSP that works a while and then sleeps for good, in `way`: what it did.
fn nothing_more_to_do(way: &[&str]) -> TwoCoresStats {
    let mut c = Vec::new();
    work(&mut c, 40);
    count(&mut c, SHARED + 0x1000);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    stacks(&mut a);
    for _ in 0..3 {
        work(&mut a, 4_095);
        copy(&mut a, SHARED + 0x1000, SHARED + 0x1001);
    }
    idle(&mut a);
    let mut w = Work::of(c, a);
    w.points = vec![60_011, 800_001];
    same_in(&w, &[way])[0]
}

/// It goes out for its work, and comes home ten milliseconds of the phone's time after it.
mod an_a_dsp_with_nothing_more_to_do_comes_home {
    use super::{HOME_IDLE, nothing_more_to_do};

    fn home(way: &[&str]) {
        let s = nothing_more_to_do(way);
        assert_eq!(s.homes[11], 1, "{s:?}");
        assert!((20_000..600_000).contains(&s.steps_out), "{s:?}");
    }

    #[test]
    fn by_turns() {
        home(&["turns", HOME_IDLE]);
    }

    #[test]
    fn on_a_thread() {
        home(&["stay", HOME_IDLE]);
    }

    #[test]
    fn set_back_now_and_then() {
        home(&["stay", "back.3", "every.1000", HOME_IDLE]);
    }

    #[test]
    fn on_a_line() {
        home(&["line", "stay", HOME_IDLE]);
    }

    #[test]
    fn but_not_where_a_test_asks_for_it() {
        let s = nothing_more_to_do(&["turns"]);
        assert_eq!(s.homes[11], 0, "out all the same: {s:?}");
    }
}

/// The second node's translator begins with what this one's knows, a kept profile among it, so that it makes its blocks at
/// their first meeting; and what it makes comes home and is in the profile the phone keeps.
#[test]
fn the_two_nodes_know_each_other_s_blocks() {
    let mut c = Vec::new();
    work(&mut c, 40);
    c.extend_from_slice(&far(CODE));
    // no loop inside: some hundred steps from one meeting of its blocks to the next
    let mut a = Vec::new();
    stacks(&mut a); // without them no block is made
    nops(&mut a, 400);
    count(&mut a, 0x3000);
    a.extend_from_slice(&far(CODE));
    let w = Work::of(c, a);
    // the blocks made on the thread that meets them, so that each is there when it is counted
    let run_to = |way: &str, profile: Option<&[u8]>, until: u64| {
        let (mut one, mut two) = (w.build_on(&Accel::default()), w.build_on(&Accel::default()));
        if let Some(p) = profile {
            assert!(two.warm_dsp_xlat(p));
        }
        if way == "line" {
            two.lend_line(line(0));
        } else {
            assert!(two.set_speed(&format!("{TWO_CORES}.turns"), true));
        }
        for name in ["stay", "idle", "lead.200", "every.1000"] {
            assert!(two.set_speed(&format!("{TWO_CORES}.{name}"), true), "{name}");
        }
        assert!(two.set_speed(TWO_CORES, true));
        for n in [&mut one, &mut two] {
            run(n, until, &mut Vec::new());
        }
        assert!(state(&mut one) == state(&mut two), "{way}: at {until}");
        let kept = two.dsp_xlat_profile().unwrap();
        let f = two.fab_mut();
        let firmware = f.stores.bytes(f.ids.nor)[..0x1_0000].to_vec();
        let [_, a] = phone_profile_parts::<2>(&kept, &firmware).unwrap();
        (two.two_cores_stats(), u64::from(entries_of(&a)), kept)
    };
    for way in ["turns", "line"] {
        let (s, ..) = run_to(way, None, 3_001);
        assert_eq!((s.outs, s.blocks), (1, [0, 0]), "{way}: too few meetings: {s:?}");
        let (s, known, kept) = run_to(way, None, 60_013);
        assert!(s.blocks[1] > 0, "{way}: blocks made out there: {s:?}");
        assert_eq!(known, s.blocks[1], "{way}: and kept");
        let (s, again, _) = run_to(way, Some(&kept), 3_001);
        assert_eq!(s.blocks[0], known, "{way}: the kept ones told: {s:?}");
        assert!(s.blocks[1] > 0, "{way}: made at the first meeting: {s:?}");
        assert!(again >= known, "{way}: none lost: {again} of {known}");
    }
}

/// The second node's translator begins anew once it has taken its places, and so never holds many more: nothing of the
/// phone shows it, and the blocks are made again.
#[test]
fn a_full_translator_begins_anew() {
    let mut c = Vec::new();
    work(&mut c, 40);
    c.extend_from_slice(&far(CODE));
    // loops one after the other: their blocks are made in turn
    let mut a = Vec::new();
    stacks(&mut a);
    for k in 0..40 {
        work(&mut a, 255);
        count(&mut a, 0x3000 + k);
    }
    a.extend_from_slice(&far(CODE));
    let w = Work::of(c, a);
    let run_to = |way: &str, places: Option<u64>| {
        // the blocks made on the thread that meets them, so that each is there when it is counted
        let (mut one, mut two) = (w.build_on(&Accel::default()), w.build_on(&Accel::default()));
        if way == "line" {
            two.lend_line(line(0));
        } else {
            assert!(two.set_speed(&format!("{TWO_CORES}.turns"), true));
        }
        for name in ["stay", "idle", "every.500"] {
            assert!(two.set_speed(&format!("{TWO_CORES}.{name}"), true), "{name}");
        }
        if let Some(n) = places {
            assert!(two.set_speed(&format!("{TWO_CORES}.places.{n}"), true));
        }
        assert!(two.set_speed(TWO_CORES, true));
        for until in [100_003, 300_001] {
            for n in [&mut one, &mut two] {
                run(n, until, &mut Vec::new());
            }
            assert!(state(&mut one) == state(&mut two), "{way}: at {until}");
        }
        two.two_cores_stats()
    };
    for way in ["turns", "line"] {
        let s = run_to(way, None);
        let [all, anew] = s.places;
        assert!(all > 40 && anew == 0, "{way}: a place at least for each block: {s:?}");
        let s = run_to(way, Some(all / 2));
        assert!(s.places[1] > 1, "{way}: begun anew: {s:?}");
        assert!(
            s.places[0] < all * 3 / 4,
            "{way}: full at {}, all are {all}: {s:?}",
            all / 2
        );
        assert!(s.blocks[1] > 10, "{way}: its blocks made: {s:?}");
    }
}

/// A state from an earlier step is loaded: whether the A-DSP works is looked at from there on.
#[test]
fn it_goes_out_after_an_earlier_state_is_loaded() {
    let mut c = Vec::new();
    idle(&mut c);
    c.extend_from_slice(&far(CODE));
    let mut a = Vec::new();
    work(&mut a, 40);
    count(&mut a, 0x3000);
    a.extend_from_slice(&far(CODE));
    let mut n = Work::of(c, a).build();
    assert!(n.set_speed(&format!("{TWO_CORES}.turns"), true));
    assert!(n.set_speed(&format!("{TWO_CORES}.silent"), true));
    assert!(n.set_speed(TWO_CORES, true));
    let mut said = Vec::new();
    run(&mut n, 5_003, &mut said);
    let early = state(&mut n);
    for step in [200_003, 300_007] {
        run(&mut n, step, &mut said);
        n.settle();
    }
    run(&mut n, 300_103, &mut said);
    let outs = n.two_cores_stats().outs;
    assert!(outs > 1, "{:?}", n.two_cores_lines());
    for (i, (name, bytes)) in early.iter().enumerate() {
        let mut l = Loader::new("test", bytes);
        n.visit_section(i, &mut l);
        assert!(l.into_error().is_none(), "{name}");
    }
    n.loaded();
    assert_eq!(n.clock().steps, 5_003);
    run(&mut n, 80_009, &mut said);
    assert!(n.two_cores_stats().outs > outs, "{:?}", n.two_cores_lines());
}

/// The apps turn it on where nothing else is set; the node as built has it off.
#[test]
fn the_apps_have_it_on() {
    let mut n = Work::of(Vec::new(), Vec::new()).build();
    assert_eq!(n.app_speed_switches(), [TWO_CORES]);
    assert!(n.set_speed(TWO_CORES, true));
}
