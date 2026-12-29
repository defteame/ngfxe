// SPDX-License-Identifier: MPL-2.0

//! The node beside another on its board: what it tells the links and when, what arrives, and its reset line.

#![expect(clippy::unwrap_used, reason = "test code")]

mod support;

use ngfxe_cpu_arm::ArmBus as _;
use ngfxe_emu_core::{LinkItem, Node as _, NodeRun, Origin, PortId, RunExit, Time};
use ngfxe_emu_state::{Loader, Saver};
use ngfxe_ip_omap::omap1::clocks::{self, Clkm, enable};
use ngfxe_ip_omap::omap1::{gpio, mcsi, mpuio, uart};
use ngfxe_node_omap1::config::Start;
use ngfxe_node_omap1::links::port;
use ngfxe_node_omap1::{Omap1Node, REFERENCE_TICKS, SDRAM_BASE};
use support::{alone_node_of, bytes, joined_node_of, ms};

/// Where a program lies and starts.
const CODE: u32 = SDRAM_BASE + 0x8000;
/// Where it leaves its result.
const RESULT: u32 = SDRAM_BASE + 0x1000;
/// A character of ten bits at 12 MHz over 16 and the divisor 3.
const CHARACTER: u32 = 10 * 16 * 3 * REFERENCE_TICKS as u32;
/// GPIO8, the wake line.
const WAKE: u32 = 1 << 8;

/// A store of `.2`, `.1` bytes wide, to `.0`.
type Put = (u32, u8, u32);

/// The stores in turn, then a branch to itself.
fn program(puts: &[Put]) -> Vec<u32> {
    let mut words = Vec::new();
    let end = 3 * puts.len() + 1;
    for (n, &(_, width, _)) in puts.iter().enumerate() {
        // LDR r0, the address; LDR r1, the value; the store
        for (k, r) in [(0, 0u32), (1, 1)] {
            let at = words.len();
            let literal = end + 2 * n + k;
            words.push(0xE59F_0000 | r << 12 | ((literal - at - 2) * 4) as u32);
        }
        words.push(match width {
            1 => 0xE5C0_1000,
            2 => 0xE1C0_10B0,
            _ => 0xE580_1000,
        });
    }
    words.push(0xEAFF_FFFE);
    words.extend(puts.iter().flat_map(|&(at, _, v)| [at, v]));
    words
}

fn node(puts: &[Put], purx: bool) -> Omap1Node {
    joined_node_of(start(puts, false), purx)
}

fn start(puts: &[Put], at_reset: bool) -> Start {
    Start {
        pieces: vec![(CODE, bytes(&program(puts)))],
        entry: CODE,
        regs: Vec::new(),
        at_reset,
    }
}

/// Runs `n` to `h`: what it sent, each at the time the node returned with it.
fn run(n: &mut Omap1Node, h: Time) -> Vec<(Time, PortId, LinkItem)> {
    let mut all = Vec::new();
    loop {
        let exit = n.run_to(h);
        let at = n.now();
        let mut sent = Vec::new();
        n.take_sends(&mut sent);
        all.extend(sent.iter().map(|&(p, i)| (at, p, i)));
        match exit {
            RunExit::Limit => return all,
            RunExit::Yield => {}
            stop => panic!("{stop:?}: {:?}", n.take_halt()),
        }
    }
}

/// `sent` without its times.
fn items(sent: &[(Time, PortId, LinkItem)]) -> Vec<(PortId, LinkItem)> {
    sent.iter().map(|&(_, p, i)| (p, i)).collect()
}

fn word(n: &Omap1Node, at: u32) -> u32 {
    u32::from_le_bytes(n.fab().peek(at, 4).unwrap().try_into().unwrap())
}

/// UART2 at 250 kbit/s, ready to receive.
fn uart2() -> Vec<Put> {
    let at = |off| uart::BASES[1] + off;
    vec![
        (clocks::CLKM_BASE + clocks::IDLECT2, 2, u32::from(enable::XORPCK)),
        (at(uart::LCR), 1, 0x83),
        (at(uart::RHR), 1, 3),
        (at(uart::LCR), 1, 0x03),
        (at(uart::MCR), 1, u32::from(uart::MCR_RTS)),
        (at(uart::MDR1), 1, 0),
    ]
}

/// The first run tells the links every line's idle level and that the port receives nothing yet; then each change once,
/// in its order: the request, the character time, the wake line's pulse, a character as it starts.
#[test]
fn the_links_hear_each_change_once() {
    let mut puts = uart2();
    puts.extend([
        (gpio::BASE + gpio::DIRECTION, 2, !WAKE & 0xFFFF),
        (gpio::BASE + gpio::DATA_OUTPUT, 2, !WAKE & 0xFFFF),
        (gpio::BASE + gpio::DATA_OUTPUT, 2, 0xFFFF),
        (uart::BASES[1] + uart::RHR, 1, 0x5A),
        (RESULT, 4, 1),
    ]);
    let mut n = node(&puts, false);
    let sent = run(&mut n, ms(1));
    let level = |p, l| (p, LinkItem::Level(l));
    let time = |t| (port::DATA, LinkItem::CharTime(t));
    assert_eq!(
        items(&sent),
        [
            level(port::RTS, true),
            level(port::WAKE_OUT, true),
            time(0),
            level(port::RTS, false),
            time(CHARACTER),
            level(port::WAKE_OUT, false),
            level(port::WAKE_OUT, true),
            (port::DATA, LinkItem::char(0x5A, CHARACTER)),
        ]
    );
    assert_eq!(sent[2].0, Time::ZERO);
    assert!(
        sent[3..].windows(2).all(|w| w[0].0 < w[1].0),
        "each at its own store's time: {sent:?}"
    );
    assert_eq!(word(&n, RESULT), 1);
    assert_eq!(run(&mut n, ms(2)), []);
}

/// A run cut anywhere sends the same at the same times: the store's instruction may start before the cut and reach the
/// UART after it.
#[test]
fn a_cut_moves_no_send() {
    let mut puts = uart2();
    puts.push((uart::BASES[1] + uart::RHR, 1, 0x5A));
    let whole = run(&mut node(&puts, false), ms(1));
    let last = whole.last().unwrap().0.0;
    let half = REFERENCE_TICKS / 2;
    for cut in (0..20).map(|k| last + 2 * half - k * half) {
        let mut n = node(&puts, false);
        let mut sent = run(&mut n, Time(cut));
        sent.extend(run(&mut n, ms(1)));
        assert_eq!(sent, whole, "cut {} before the store", last as i64 - cut as i64);
    }
}

/// What arrives acts at the node's time: a character into the receive FIFO, the far end's request at UART2's clear to
/// send, its wake line at MPUIO3.
#[test]
fn what_arrives_acts_at_once() {
    let mut n = node(&uart2(), false);
    run(&mut n, ms(1));
    let d = |n: &Omap1Node| (n.fab().d.uarts[1].rx_n, n.fab().d.uarts[1].cts, n.fab().d.mpuio.input);
    assert_eq!(d(&n), (0, true, 0));
    n.deliver(port::DATA, LinkItem::char(0x41, CHARACTER));
    n.deliver(port::CTS, LinkItem::Level(false));
    n.deliver(port::WAKE_IN, LinkItem::Level(true));
    assert_eq!(d(&n), (1, false, 1 << 3));
    assert_eq!(n.now(), ms(1));
}

/// The voice bus' far end begins its frames: the voice port's word goes back at once, the far end's is there when its
/// bits have come, and the DSP's handler alone has the interrupts. A port that is off, and a node in reset, take none.
#[test]
fn a_frame_of_the_voice_bus_is_a_word_each_way() {
    const PORT: u32 = mcsi::BASES[1];
    /// The transmitter's source of the DSP's second-level handler and the receiver's.
    const SOURCES: u32 = 1 << 8 | 1 << 9;
    let puts = |on: u16| {
        [
            (PORT + mcsi::MAIN, 2, 15), // a word of 16 bits, the slave
            (PORT + mcsi::INTERRUPTS, 2, 1 << 9 | 1 << 8),
            (PORT + mcsi::TX, 2, 0x1234),
            (PORT + mcsi::CONTROL, 2, u32::from(on)),
        ]
    };
    let raised = |n: &Omap1Node| n.fab().d.side.level2.handler.itr() & SOURCES;
    let mut n = node(&puts(mcsi::ENABLE), false);
    run(&mut n, ms(1));
    n.deliver(port::VOICE, LinkItem::Word(0xFEDC));
    let sent = run(&mut n, ms(2));
    assert_eq!(sent, [(ms(1), port::VOICE, LinkItem::Word(0x1234))]);
    let voice = &n.fab().d.mcsis[1];
    assert_eq!((voice.n_frames, voice.value(mcsi::RX)), (1, 0xFEDC));
    assert_eq!(raised(&n), SOURCES);

    let mut off = node(&puts(0), false);
    run(&mut off, ms(1));
    off.deliver(port::VOICE, LinkItem::Word(0xFEDC));
    assert_eq!(run(&mut off, ms(2)), []);
    let mut held = node(&puts(mcsi::ENABLE), true);
    run(&mut held, ms(1));
    held.deliver(port::VOICE, LinkItem::Word(0xFEDC));
    assert_eq!(run(&mut held, ms(2)), []);
    for n in [&off, &held] {
        assert_eq!((n.fab().d.mcsis[1].n_frames, raised(n)), (0, 0));
    }
}

/// A state from before the voice bus: the `links` section of version 1, which ends before the voice port's word, and no
/// section of the voice ports. They are as after a reset then, whatever the node did before the load, and the software
/// opens one as it does.
#[test]
fn a_state_from_before_the_voice_bus_loads() {
    /// The bytes of the port's word.
    const WORD: usize = 3;
    const PORT: u32 = mcsi::BASES[1];
    let on = [
        (PORT + mcsi::MAIN, 2, 15),
        (PORT + mcsi::TX, 2, 0x1234),
        (PORT + mcsi::CONTROL, 2, u32::from(mcsi::ENABLE)),
    ];
    let mut then = node(&[], false);
    run(&mut then, ms(1));
    let mut n = node(&on, false);
    run(&mut n, ms(1));
    n.deliver(port::VOICE, LinkItem::Word(0xFEDC));
    let decls = then.sections().to_vec();
    for (i, d) in decls.iter().enumerate() {
        if d.name.starts_with("mcsi") {
            assert!(d.optional, "{}", d.name);
            continue;
        }
        let mut s = Saver::new(&d.name);
        then.visit_section(i, &mut s);
        let mut bytes = s.finish().unwrap();
        let mut version = d.version;
        if d.name == *"links" {
            assert_eq!((d.reads_from, d.version), (1, 2));
            bytes.truncate(bytes.len() - WORD);
            version = 1;
        }
        let mut l = Loader::new(&d.name, &bytes).of_version(version);
        n.visit_section(i, &mut l);
        assert_eq!((l.remaining(), l.into_error()), (0, None), "{}", d.name);
    }
    n.loaded();
    assert_eq!(n.fab().d.mcsis, then.fab().d.mcsis);
    assert_eq!(run(&mut n, ms(2)), [], "no word waited");
    n.deliver(port::VOICE, LinkItem::Word(0xFEDC));
    assert_eq!(run(&mut n, ms(3)), [], "the port is off");
    for (pa, _, v) in on {
        let _ = n.fab_mut().write16(pa, v as u16, &Origin::default());
    }
    n.deliver(port::VOICE, LinkItem::Word(0xFEDC));
    assert_eq!(run(&mut n, ms(4)), [(ms(3), port::VOICE, LinkItem::Word(0x1234))]);
}

/// The DSP's DMA fetches the voice port's words by the receiver's request, event 3, as Nokia's program has it set
/// \[C:fw: `_ConfigureXdnDMA`, `_EnableXdnDMA`, `_openMCSI2forDMA`\].
#[test]
fn the_dsp_s_dma_takes_the_voice_bus_words() {
    /// The DSP's program, where its boot mode 5 goes, and where the words go: its byte addresses `0x10000`, `0x12400`.
    const PROGRAM: u32 = 0xE001_0000;
    const WORDS: u32 = 0xE001_2400;
    let mut code = Vec::new();
    for (at, v) in [
        (0x0001, 1),      // IDLE stops the core alone
        (0x4004, 0x0022), // the ports' clock on
        (0x0C60, 0x000D), // channel 3: words, from the peripherals
        (0x0C62, 0),
        (0x0C64, 0x2060), // RX_REG0, by its byte address
        (0x0C65, 0x0001),
        (0x0C66, 0x2400),
        (0x0C67, 0x0001),
        (0x0C68, 4),
        (0x0C69, 1),
        (0x0C61, 0x4083), // on, the destination post-incremented, event 3
        (0x9000, 0),
        (0x9001, 0x800F), // a word of 16 bits, the slave, the receiver by DMA
        (0x9000, 1),
    ] {
        let ([vh, vl], [ph, pl]) = (u16::to_be_bytes(v), u16::to_be_bytes(at));
        code.extend([0xFB, 0x51, vh, vl, ph, pl]); // MOV #v, port(#at)
    }
    code.extend([0x4A, 0x7E]); // B to itself
    let mut s = start(&[], false);
    s.pieces.push((PROGRAM, code.into()));
    let mut n = joined_node_of(s, false);
    // the DSP's memory management unit off, boot mode 5, the DSP let go
    for (pa, v) in [(0xFFFE_D208, 1), (0xFFFE_C918, 5), (0xFFFE_CE10, 6)] {
        let _ = n.fab_mut().write16(pa, v, &Origin::default());
    }
    run(&mut n, ms(1));
    let words = [0x1111, 0x2222, 0x8333, 0x4444, 0x5555];
    for (k, word) in (0..).zip(words) {
        n.deliver(port::VOICE, LinkItem::Word(word));
        run(&mut n, Time(ms(1).0 + (k + 1) * ms(1).0 / 8));
    }
    let taken = n.fab().peek(WORDS, 10).unwrap();
    let taken = taken.chunks(2).map(|b| u32::from(u16::from_be_bytes([b[0], b[1]])));
    // four are the channel's block
    assert!(taken.eq([0x1111, 0x2222, 0x8333, 0x4444, 0]));
    assert_eq!(n.fab().d.mcsis[1].n_frames, 5);
}

/// The wake line's fall waits while the pin is masked \[C:doc: SPRU679A §2.6\], but not beyond a reset of the
/// peripherals, which the operating system's start pulses before it looks at the pin \[C:fw: the 9500's core,
/// `0x50000568` to `0x50000588`\].
#[test]
fn a_kept_wake_event_does_not_outlive_the_peripherals_reset() {
    const NEXT: u32 = CODE + 0x1000;
    let peripherals = |on: u32| (clocks::CLKM_BASE + clocks::RSTCT2, 2, on);
    for (then, kept) in [(vec![], 1 << 3), (vec![peripherals(0), peripherals(1)], 0)] {
        // the pins masked, then a wait: a jump to where the last word says, at first the jump itself
        let first = [peripherals(1), (mpuio::BASE + mpuio::GPIO_MASKIT, 2, 0xFFFF)];
        let mut words = program(&first);
        let (jump, cell) = (3 * first.len(), words.len());
        words[jump] = 0xE59F_F000 | (4 * (cell - jump - 2)) as u32; // LDR pc, [pc, #to the cell]
        words.push(CODE + 4 * jump as u32);
        let start = Start {
            pieces: vec![(CODE, bytes(&words)), (NEXT, bytes(&program(&then)))],
            entry: CODE,
            regs: Vec::new(),
            at_reset: false,
        };
        let mut n = joined_node_of(start, false);
        run(&mut n, ms(1));
        n.deliver(port::WAKE_IN, LinkItem::Level(true));
        run(&mut n, ms(2));
        n.deliver(port::WAKE_IN, LinkItem::Level(false));
        run(&mut n, ms(3));
        assert_eq!(n.fab().d.mpuio.events, 1 << 3);
        assert!(n.fab_mut().lay(CODE + 4 * cell as u32, &NEXT.to_le_bytes()));
        run(&mut n, ms(4));
        assert_eq!(n.fab().d.mpuio.events, kept);
    }
}

/// Held in reset the node passes the time and hears no character; its first rise starts the program, a fall stops it,
/// and the next rise ends the run in words.
#[test]
fn the_reset_line_holds_and_starts_the_chip() {
    let mut n = node(&[(RESULT, 4, 1)], true);
    let first = run(&mut n, ms(5));
    assert_eq!(first.len(), 3);
    assert!(first.iter().all(|s| s.0 == Time::ZERO));
    assert!(!n.agents()[0].gate().is_open());
    n.deliver(port::PURX, LinkItem::Level(false));
    n.deliver(port::DATA, LinkItem::char(0x41, CHARACTER));
    run(&mut n, ms(10));
    assert_eq!(
        (word(&n, RESULT), n.fab().d.uarts[1].n_rx + n.fab().d.uarts[1].n_lost),
        (0, 0)
    );

    n.deliver(port::PURX, LinkItem::Level(true));
    assert!(n.agents()[0].gate().is_open());
    assert_eq!(run(&mut n, ms(11)), []);
    assert_eq!(word(&n, RESULT), 1);
    assert!(n.core().local() >= ms(11));

    n.deliver(port::PURX, LinkItem::Level(false));
    let steps = n.core().counts().steps;
    assert_eq!(run(&mut n, ms(20)), []);
    assert_eq!(n.core().counts().steps, steps);
    n.deliver(port::PURX, LinkItem::Level(true));
    assert_eq!(n.run_to(ms(21)), RunExit::Stop);
    let why = n.take_halt().unwrap();
    assert!(why.starts_with("the reset line (PURX) rose a second time"), "{why}");
}

/// Built by itself, the node waits for no reset line and tells no link anything.
#[test]
fn a_node_by_itself_runs_at_once_and_sends_nothing() {
    let mut puts = uart2();
    puts.extend([(uart::BASES[1] + uart::RHR, 1, 0x5A), (RESULT, 4, 1)]);
    let mut n = alone_node_of(start(&puts, false));
    assert_eq!(run(&mut n, ms(1)), []);
    assert_eq!(word(&n, RESULT), 1);
}

/// Where the start stands in the boot device's place, the reset line's next rise makes it again as from power-on, the
/// blocks at their reset values and the lines told from there.
#[test]
fn the_reset_line_s_next_rise_starts_the_chip_again() {
    let mut puts = uart2();
    puts.push((RESULT, 4, 1));
    let mut n = joined_node_of(start(&puts, true), true);
    run(&mut n, ms(1));
    n.deliver(port::PURX, LinkItem::Level(true));
    let first = items(&run(&mut n, ms(2)));
    assert_eq!(first[0], (port::RTS, LinkItem::Level(false)));

    n.deliver(port::PURX, LinkItem::Level(false));
    let held = items(&run(&mut n, ms(3)));
    assert_eq!(held[0], (port::RTS, LinkItem::Level(true)));
    assert!(n.fab_mut().lay(RESULT, &[0; 4]));
    n.deliver(port::PURX, LinkItem::Level(true));
    let sysst = n.fab().d.clkm.sysst;
    assert_eq!(sysst, Clkm::new().sysst, "a reset by the pin");
    assert_eq!(items(&run(&mut n, ms(4))), first);
    assert_eq!(word(&n, RESULT), 1);
}
