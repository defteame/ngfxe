// SPDX-License-Identifier: MPL-2.0

//! The 9500's board as one machine: its modem's UPP node and its application engine's OMAP1 node, joined by the board's
//! links. The application engine starts when the modem's reset line reaches it, says that it is ready, and answers what
//! the modem sends over the inter-processor UART; the run does not depend on how it is sliced or where it is saved and
//! loaded; and a request that lays the wrong nodes is refused in words.
//!
//! Neither node runs a phone's software: the application engine runs a program of a few words, and the modem stands at
//! its reset branch while the test writes its port's registers as its driver does.

use ngfxe_assembly::{
    AnyNode, Assembled, AssemblyError, BasicRunner, BesideNode, LaidImage, NodeKnobs, Request, assemble,
};
use ngfxe_catalogue::{CATALOGUE, Resolved};
use ngfxe_emu_core::build::LaidMedia;
use ngfxe_emu_core::surface::{PhoneIo as _, SoundSum, Switch};
use ngfxe_emu_machine::{Cadence, Fire, Flow, Machine, RunStop, Runner};
use ngfxe_emu_state::diff;
use ngfxe_node_omap1::config::Start;
use ngfxe_node_omap1::{Omap1Options, SDRAM_BASE};
use ngfxe_node_upp::config::UppOptions;
use ngfxe_node_upp::fabric::By;
use ngfxe_node_upp::inspect::Insides as _;

/// The board.
const BOARD: &str = "ra2-r1";
/// The 7710's, whose modem has a radio.
const RADIO_BOARD: &str = "rm12-r1";
/// Machine steps a millisecond.
const MS: u64 = 26_000;
/// Where the application engine's program lies and starts.
const CODE: u32 = SDRAM_BASE + 0x8000;
/// Where it says that it runs.
const SIGN: u32 = SDRAM_BASE + 0x1000;
/// The modem's clear to send: GenIO 18.
const CTS: u32 = 18;
/// The modem's accessory block, whose third port the application engine is on, and the port's registers: the status and
/// control pair, the divisor, the rings' data and their route (`ngfxe-ip-upp`'s `accif`).
const ACCIF: u32 = 0x0601_0500;
const LSSR: u32 = 0x72;
const LSCR: u32 = 0x74;
const LBRSR: u32 = 0x76;
const LRBTXR: u32 = 0x7A;
const LRBRXR: u32 = 0x7C;
const LRBCSR: u32 = 0x8A;
/// The rings carry the port.
const LRB_ON: u16 = 0x0006;

fn board(id: &str) -> Resolved {
    CATALOGUE.resolve_board(id).unwrap_or_else(|r| panic!("{}", r.why))
}

/// The application engine's program: UART2 at 1 Mbit/s from the 48 MHz clock, its request to send driven low, the voice
/// port on with its word, the sign; then each character received goes back with its case turned.
fn echo() -> Vec<u8> {
    const UART2: u32 = 0xFFFB_0800;
    const MCSI2: u32 = 0xE101_2000;
    let puts = [
        (0xFFFE_CE08, 2, 1 << 1),  // ARM_IDLECT2: the reference clock to the peripherals
        (0xFFFE_1080, 4, 1 << 30), // MOD_CONF_CTRL_0: UART2 on the 48 MHz clock
        (UART2 + 0x0C, 1, 0x83),   // LCR: the divisor's latches
        (UART2, 1, 3),             // DLL: 48 MHz over 16 and 3
        (UART2 + 0x0C, 1, 0x03),   // LCR: eight bits, no parity, one stop bit
        (UART2 + 0x10, 1, 0x02),   // MCR: ready to receive
        (UART2 + 0x20, 1, 0),      // MDR1: the UART on
        (MCSI2 + 0x02, 2, 15),     // MAIN_PARAMETERS_REG: a word of 16 bits, the far end's frames
        (MCSI2 + 0x40, 2, 0xFEDC), // TX_REG0
        (MCSI2, 2, 1),             // CONTROL_REG: the voice port on
        (SIGN, 4, 1),
    ];
    let end = 3 * puts.len() + 8;
    let mut words: Vec<u32> = Vec::new();
    for (n, &(_, width, _)) in puts.iter().enumerate() {
        // LDR r0, the address; LDR r1, the value; the store
        for r in 0..2 {
            let literal = end + 2 * n + r;
            words.push(0xE59F_0000 | (r as u32) << 12 | ((literal - words.len() - 2) * 4) as u32);
        }
        words.push(match width {
            1 => 0xE5C0_1000,
            2 => 0xE1C0_10B0,
            _ => 0xE580_1000,
        });
    }
    let base = end + 2 * puts.len();
    words.push(0xE59F_3000 | ((base - words.len() - 2) * 4) as u32); // LDR   r3, UART2's base
    words.extend([
        0xE5D3_2014, // LDRB  r2, [r3, #LSR]
        0xE312_0001, // TST   r2, #1
        0x0AFF_FFFC, // BEQ   the first of these
        0xE5D3_2000, // LDRB  r2, [r3, #RHR]
        0xE222_2020, // EOR   r2, r2, #0x20
        0xE5C3_2000, // STRB  r2, [r3, #THR]
        0xEAFF_FFF8, // B     the first of these
    ]);
    assert_eq!(words.len(), end);
    words.extend(puts.iter().flat_map(|&(at, _, v)| [at, v]));
    words.push(UART2);
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// The application engine, laid with [`echo`].
fn ape() -> BesideNode {
    BesideNode {
        id: "ape".into(),
        knobs: NodeKnobs::Omap1(Omap1Options {
            start: Some(Start {
                pieces: vec![(CODE, echo().into_boxed_slice())],
                entry: CODE,
                regs: Vec::new(),
                at_reset: false,
            }),
            ..Omap1Options::default()
        }),
        media: LaidMedia::default(),
    }
}

/// The board's machine with `beside` laid and without the nodes `absent`; the modem's reset branch goes to itself.
fn machine(beside: Vec<BesideNode>, absent: &[&str]) -> Result<Assembled, AssemblyError> {
    machine_with(UppOptions::default(), beside, absent)
}

/// ... the modem built with `modem`.
fn machine_with(modem: UppOptions, beside: Vec<BesideNode>, absent: &[&str]) -> Result<Assembled, AssemblyError> {
    machine_on(BOARD, modem, beside, absent)
}

/// ... of the board `id`.
fn machine_on(
    id: &str,
    modem: UppOptions,
    beside: Vec<BesideNode>,
    absent: &[&str],
) -> Result<Assembled, AssemblyError> {
    let r = board(id);
    let facts = ngfxe_node_upp::board::board_facts(r.board, r.node, r.silicon, r.companion).expect("the board's facts");
    let mut die = vec![0xFFu8; facts.flash_bytes as usize];
    let at = (facts.entry_branch_at - facts.flash_base) as usize;
    die[at..at + 4].copy_from_slice(&0xEAFF_FFFEu32.to_be_bytes());
    let laid = LaidImage {
        firmware: 0,
        code: (facts.flash_base, 0x1_0000),
    };
    let nor = LaidMedia::one(ngfxe_node_upp::surface::NOR, die.into_boxed_slice());
    let mut req = Request::new(r, nor, laid);
    req.knobs = NodeKnobs::Upp(modem);
    req.absent = absent;
    req.beside = beside;
    assemble(req)
}

fn built() -> Assembled {
    machine(vec![ape()], &[]).unwrap_or_else(|e| panic!("{e}"))
}

/// Runs to the millisecond `until` in slices of `slice` steps.
fn run(m: &mut Machine<AnyNode>, until: u64, slice: u64) {
    let mut r = BasicRunner::default();
    while m.steps() < until * MS {
        let to = (m.steps() + slice).min(until * MS);
        assert_eq!(m.run(&mut r, to), RunStop::Reached);
    }
}

/// Whether the application engine's program said that it runs.
fn signed(m: &Machine<AnyNode>) -> bool {
    let AnyNode::Omap1(n) = &m.nodes()[1] else {
        panic!("the application engine")
    };
    n.fab().peek(SIGN, 4) == Some(&[1, 0, 0, 0][..])
}

/// Whether the modem sees its clear to send.
fn clear_to_send(m: &Machine<AnyNode>) -> bool {
    let n = m.nodes()[0].upp().expect("the modem");
    !n.fab().devs().pup().level(CTS)
}

/// The modem's processor writes `v` to its third port's register `off`.
fn wr(m: &mut Machine<AnyNode>, off: u32, v: u16) {
    let n = m.nodes_mut()[0].upp_mut().expect("the modem");
    n.fab_mut().write(By::Cpu(0x0100_0100), 2, ACCIF + off, u32::from(v));
}

/// The port's set-up at 1 Mbit/s, as the modem's driver writes it.
fn set_up(m: &mut Machine<AnyNode>) {
    for (off, v) in [
        (LSSR, 0x0004),
        (LSSR, 0x0002),
        (LSCR, 0x0001),
        (LRBCSR, LRB_ON),
        (LBRSR, 0xA001),
        (LSCR, 0x0004),
    ] {
        wr(m, off, v);
    }
}

/// The two characters of the next word the modem's port received.
fn received(m: &mut Machine<AnyNode>) -> [u8; 2] {
    let n = m.nodes_mut()[0].upp_mut().expect("the modem");
    let v = n.fab_mut().read(By::Cpu(0x0100_0100), 2, ACCIF + LRBRXR);
    (v as u16).to_be_bytes()
}

/// The reset line reaches the application engine 130 ms after the modem's start: until then it runs nothing. Its
/// request reaches the modem's clear to send, and what the modem sends comes back.
#[test]
fn the_two_nodes_talk_once_the_reset_line_has_reached_the_second() {
    let mut a = built();
    assert_eq!(a.surface.nodes(), ["cmt", "ape"]);
    let m = &mut a.machine;
    run(m, 129, MS);
    assert!(!signed(m) && !clear_to_send(m), "held");
    run(m, 131, MS);
    assert!(signed(m) && clear_to_send(m), "started");

    set_up(m);
    wr(m, LRBTXR, u16::from(b'O') << 8);
    wr(m, LRBTXR, u16::from(b'k') << 8);
    run(m, 132, MS);
    assert_eq!(received(m), *b"oK");
}

/// The machine has its board's number, both lines' sum: a phone it keeps is judged by the board alone, and one written
/// by this ngfxe is not another's.
#[test]
fn the_machine_has_its_boards_number() {
    let a = built();
    assert_eq!(Some(a.behaviour()), ngfxe_assembly::board_behaviour(a.resolved.board));
    assert_eq!(a.behaviour(), ngfxe_node_upp::BEHAVIOUR + ngfxe_node_omap1::BEHAVIOUR);
}

/// The run in slices, and the same saved and loaded with characters on the line, ends as the whole run does.
#[test]
fn the_run_does_not_depend_on_its_slices() {
    let sent = |m: &mut Machine<AnyNode>| {
        run(m, 131, 131 * MS);
        set_up(m);
        for c in b"0123456789" {
            wr(m, LRBTXR, u16::from(*c) << 8);
        }
    };
    let mut whole = built().machine;
    sent(&mut whole);
    run(&mut whole, 132, MS);
    let end = whole.save().expect("the machine saves");

    for saves in [false, true] {
        let mut parts = built().machine;
        sent(&mut parts);
        for n in 0..13 {
            let to = parts.steps() + 1_009;
            assert_eq!(parts.run(&mut BasicRunner::default(), to), RunStop::Reached);
            if saves && n % 4 == 1 {
                let kept = parts.save().expect("the machine saves");
                parts = built().machine;
                parts.load(&kept).expect("its twin loads it");
            }
        }
        run(&mut parts, 132, 997);
        let state = parts.save().expect("the machine saves");
        let apart = diff::buffers(&state, &end).expect("two saves of one machine");
        assert!(apart.is_empty(), "saved between: {saves}; {apart:?}");
    }
}

/// The board's machine whose modem's DSP runs its own code (LLE mode).
#[cfg(feature = "dsp-lle")]
fn with_the_modem_s_dsp() -> Machine<AnyNode> {
    let mut modem = UppOptions {
        dsp: ngfxe_node_upp::config::DspSetup::Lle,
        ..UppOptions::default()
    };
    modem.memory = modem.dsp.memory_map(false);
    machine_with(modem, vec![ape()], &[])
        .unwrap_or_else(|e| panic!("{e}"))
        .machine
}

/// The voice bus: while the modem's DSP has its serial port started, each frame is its word at the application engine's
/// voice port and that one's back.
#[cfg(feature = "dsp-lle")]
#[test]
fn the_voice_bus_carries_a_word_each_way() {
    use ngfxe_cpu_c55x::C55xBus as _;
    use ngfxe_emu_core::Origin;

    /// The modem's serial port: the word received, the word to send, the control.
    const PORT: [u16; 3] = [0x3800, 0x3801, 0x3802];
    /// `RX_REG0`.
    const RX: u32 = 0x60;
    let mut m = with_the_modem_s_dsp();
    let ape = |m: &Machine<AnyNode>| {
        let AnyNode::Omap1(n) = &m.nodes()[1] else {
            panic!("the application engine")
        };
        let voice = &n.fab().d.mcsis[1];
        (voice.n_frames, voice.value(RX))
    };
    run(&mut m, 131, MS);
    assert!(signed(&m));
    assert_eq!(ape(&m), (0, 0));
    let cmt = |m: &mut Machine<AnyNode>, f: &mut dyn FnMut(&mut ngfxe_node_upp::fabric::Fab)| {
        f(m.nodes_mut()[0].upp_mut().expect("the modem").fab_mut());
    };
    cmt(&mut m, &mut |f| {
        for (port, v) in [(PORT[1], 0x1234), (PORT[2], 0x00E8)] {
            f.io_write(port, v, Origin::default()).expect("the port");
        }
    });
    // eight frames end within the millisecond, the last at its end and so still on the way
    run(&mut m, 132, MS);
    assert_eq!(ape(&m), (7, 0x1234));
    cmt(&mut m, &mut |f| {
        assert_eq!(f.io_read(PORT[0], Origin::default()).expect("the port"), 0xFEDC);
    });
}

/// The radio on the modem's board plays into the codec on the application engine's: a station the modem tunes to stands
/// at the codec's line inputs, left at the left one, and so it does in a machine loaded from the first. The 9500's
/// modem has no radio, and nothing is joined there.
#[test]
fn the_modem_s_radio_reaches_the_codec_s_line_inputs() {
    /// The modem's GenIO lines 0 to 15: set, and cleared 2 on.
    const SET: u32 = 0x0601_0202;
    /// The tuner's lines: its write enable, clock and data.
    const WR: u8 = 8;
    const CLK: u8 = 11;
    const DATA: u8 = 12;
    /// The first station's channels at the outputs (`ngfxe-part-wireless`'s `outputs`).
    const TUNED: [u16; 2] = [0x0101, 0x0201];

    let made = || {
        let made = machine_on(RADIO_BOARD, UppOptions::default(), vec![ape()], &[]);
        made.unwrap_or_else(|e| panic!("{e}")).machine
    };
    let at = |m: &Machine<AnyNode>| {
        let AnyNode::Omap1(n) = &m.nodes()[1] else {
            panic!("the application engine")
        };
        n.fab().d.line.as_deref().map(ngfxe_node_omap1::line::LineIn::words)
    };
    let mut m = made();
    run(&mut m, 131, MS);
    assert_eq!(at(&m), Some([0; 2]));

    let mut pin = |line: u8, level: bool| {
        let n = m.nodes_mut()[0].upp_mut().expect("the modem");
        let reg = if level { SET } else { SET + 2 };
        n.fab_mut().write(By::Cpu(0x0100_0100), 2, reg, 1 << line);
    };
    pin(WR, true);
    // 87.5 MHz as the phone's software has it, but in stereo
    for byte in [0x29u8, 0xD4, 0x31, 0x90, 0] {
        for k in (0..8).rev() {
            pin(DATA, byte >> k & 1 != 0);
            pin(CLK, true);
            pin(CLK, false);
        }
    }
    pin(WR, false);
    run(&mut m, 132, MS);
    assert_eq!(at(&m), Some(TUNED));

    let mut twin = made();
    twin.load(&m.save().expect("a snapshot")).expect("it loads");
    assert_eq!(at(&twin), Some(TUNED));
    run(&mut twin, 133, MS);
    assert_eq!(at(&twin), Some(TUNED));
    assert_eq!(at(&built().machine), None);
}

/// The switch for a DSP that leaves an instruction out is the application engine's alone: the modem's DSP ends the run
/// as it always has. The switch for one that goes on over reserved bits a later manual uses is neither's here: the
/// modem's stand-in runs no instruction.
#[test]
fn the_application_engine_s_dsp_alone_may_leave_an_instruction_out() {
    let mut m = built().machine;
    let mut took = |s: Switch| -> Vec<bool> { m.nodes_mut().iter_mut().map(|n| n.set_switch(s)).collect() };
    assert_eq!(took(Switch::DspLeavesOut(true)), [false, true]);
    assert_eq!(took(Switch::DspReadsOn(true)), [false, false]);
    let counts: Vec<Option<u64>> = m.nodes().iter().map(|n| n.left_out()).collect();
    assert_eq!(counts, [None, Some(0)]);
}

/// The switch for a DSP that goes on over reserved bits a later manual uses is the modem's alone, where its DSP runs its
/// own code.
#[cfg(feature = "dsp-lle")]
#[test]
fn the_modem_s_dsp_alone_may_go_on_over_a_later_core_s_form() {
    let mut m = with_the_modem_s_dsp();
    let took: Vec<bool> = m
        .nodes_mut()
        .iter_mut()
        .map(|n| n.set_switch(Switch::DspReadsOn(true)))
        .collect();
    assert_eq!(took, [true, false]);
}

/// What a request may lay beside the step node: each node the machine runs there, once.
#[test]
fn a_request_that_lays_the_wrong_nodes_is_refused_in_words() {
    let refused = |beside: Vec<BesideNode>, absent: &[&str]| match machine(beside, absent) {
        Ok(_) => panic!("built"),
        Err(e) => e.to_string(),
    };
    let named = |id: &str| BesideNode { id: id.into(), ..ape() };
    assert_eq!(
        refused(vec![], &[]),
        "board ra2-r1: the request lays nothing for its node 'ape', nor declares it absent"
    );
    assert_eq!(
        refused(vec![ape()], &["ape"]),
        "board ra2-r1: its node 'ape' is declared absent and laid too"
    );
    for id in ["cmt", "dsp"] {
        assert_eq!(
            refused(vec![ape(), named(id)], &[]),
            format!("board ra2-r1: it has no node '{id}' beside its step node to lay")
        );
    }
    assert!(machine(vec![], &["ape"]).is_ok(), "the modem alone");
}

/// What a person hears of a phone: its nodes' streams as one, as the session has them, left and right.
#[derive(Default)]
struct Ears {
    sum: SoundSum,
    heard: Vec<[i16; 2]>,
}

impl Runner<AnyNode> for Ears {
    fn fire(&mut self, nodes: &mut [AnyNode], f: &mut Fire<'_>) -> Flow {
        if f.cadence == Cadence::Outputs {
            self.sum.render(nodes, &mut |b, channels| {
                assert_eq!(channels, 2);
                self.heard.extend(b.chunks_exact(2).map(|p| [p[0], p[1]]));
            });
        }
        Flow::Go
    }
}

/// A phone has one loudspeaker, and what it plays is on both sides of the phone's sound, as loud on the one as on the
/// other: on either board, with the codec as its software leaves it, the left headphone output up and the right one
/// muted. A headset's two sides stay apart.
#[test]
fn a_loudspeaker_is_heard_on_both_sides() {
    use ngfxe_cpu_arm::ArmBus as _;
    use ngfxe_emu_core::pins::i2c::I2cTarget as _;
    use ngfxe_emu_core::{Effects, FaultPolicy, Origin};

    /// The codec's address and its words: on, its converter heard, the left headphone output 6 dB down, the right one
    /// muted, the port's master at 8 kHz, one word of 32 bits a frame.
    const CODEC: u8 = 0x1A;
    const WORDS: [(u16, u16); 8] = [
        (6, 0x007),
        (4, 0x012),
        (5, 0),
        (2, 0x073),
        (3, 0x030),
        (7, 0x053),
        (8, 0x00D),
        (9, 1),
    ];
    /// The DSP's peripherals' clock (`DSP_IDLECT2`) and the MPU's (`ARM_IDLECT2`); McBSP3, whose generator is the
    /// codec's master clock; McBSP1, which has its data; McBSP2, which has the amplifier's words.
    const PORTS: [(u32, u16); 14] = [
        (0xE100_8008, 1 << 1),
        (0xFFFE_CE08, 1 << 1 | 1 << 2),
        (0xE101_7000 + 0x24, 1 << 9),
        (0xE101_7000 + 0x16, 0),
        (0xE101_7000 + 0x08, 1 << 6),
        (DATA + 0x24, 3),
        (DATA + 0x12, 0x00A0),
        (DATA + 0x10, 0x0041),
        (DATA + 0x08, 1),
        (WORD + 0x24, 1 << 9),
        (WORD + 0x12, 0),
        (WORD + 0x16, 0),
        (WORD + 0x08, 1 << 6 | 1),
        (WORD + 0x06, 0),
    ];
    const DATA: u32 = 0xE101_1800;
    const WORD: u32 = 0xFFFB_1000;
    /// Machine steps of a frame at 8 kHz.
    const FRAME: u64 = MS / 8;
    /// The amplifier's words, their lowest bit first on the line: the loudspeaker; the headset's pair at 0 dB.
    const LOUDSPEAKER: u16 = 0x80;
    const HEADSET: u16 = 0x3D;

    let engine = |m: &mut Machine<AnyNode>, f: &mut dyn FnMut(&mut ngfxe_node_omap1::Omap1Node)| {
        let AnyNode::Omap1(n) = &mut m.nodes_mut()[1] else {
            panic!("the application engine")
        };
        f(n);
    };
    for id in [BOARD, RADIO_BOARD] {
        for (word, want) in [(LOUDSPEAKER, [8_019, 8_019]), (HEADSET, [16_000, -3_000])] {
            let made = machine_on(id, UppOptions::default(), vec![ape()], &[]);
            let mut m = made.unwrap_or_else(|e| panic!("{e}")).machine;
            run(&mut m, 131, MS);
            let poke = |m: &mut Machine<AnyNode>, pa: u32, v: u16| {
                engine(m, &mut |n| {
                    let bus = n.fab_mut();
                    let at = bus.now();
                    bus.instruction_ends(|| at);
                    let _ = bus.write16(pa, v, &Origin::default());
                });
            };
            engine(&mut m, &mut |n| {
                let codec = n.fab_mut().d.codec.as_mut().expect("a codec");
                let mut fx = Effects::new(FaultPolicy::Zero);
                for (number, bits) in WORDS {
                    assert!(codec.addressed(CODEC, false, &mut fx));
                    for byte in (number << 9 | bits).to_be_bytes() {
                        assert!(codec.written(byte, &mut fx));
                    }
                }
            });
            let mut ears = Ears::default();
            for (pa, v) in PORTS {
                // the ports have their clocks a while after the software's word
                let to = m.steps() + 100;
                assert_eq!(m.run(&mut ears, to), RunStop::Reached);
                poke(&mut m, pa, if pa == WORD + 0x06 { word } else { v });
            }
            for _ in 0..800 {
                poke(&mut m, DATA + 0x04, 16_000);
                poke(&mut m, DATA + 0x06, (-3_000i16).cast_unsigned());
                let to = m.steps() + FRAME;
                assert_eq!(m.run(&mut ears, to), RunStop::Reached);
            }
            let sounds: Vec<[i16; 2]> = ears.heard.into_iter().filter(|p| p[0].max(-p[1]) > 2_000).collect();
            assert!(sounds.len() > 1_000, "{id}: {} samples sound", sounds.len());
            let [left, right] = sounds[sounds.len() / 2];
            for (at, want) in [(left, want[0]), (right, want[1])] {
                assert!((at - want).abs() <= 45, "{id}, {word:#04X}: left {left}, right {right}");
            }
        }
    }
}
