// SPDX-License-Identifier: MPL-2.0

//! The receive chain's delay on this node (`ngfxe_desc::RfPart::rx_delay`, the line `ngfxe_subsys_radio::RxDelay`): the
//! C-DSP's registers open a receive window over the noise floor while both DSPs are held, so nothing else moves. The
//! window opens at its strobe with a delay or without; a block reaches the MFI's FIFO the board's delay after its last
//! sample, and nothing moves at the block's end; what is on its way goes with the phone when it is saved; the window's
//! close drops it.

mod support;

use ngfxe_cpu_c55x::C55xBus;
use ngfxe_desc::{PartRef, ResolvedNode};
use ngfxe_emu_core::{AgentId, Node, Origin, StepNode, Time, Visitor};
use ngfxe_emu_state::{Registry, SectionSource, save};
use ngfxe_ip_upp::mfi::{BLOCK_SAMPLES, BLOCK_WORDS, FIRST_SAMPLE};
use ngfxe_node_tiku::{NODE, TIME_BASE, TikuNode, TikuOptions};
use ngfxe_products_tiku::products::rh12::RH12_0660;
use support::phone::{node, run};

const TPS: u64 = TIME_BASE.master_hz() / TIME_BASE.step_hz();
/// The C-DSP's ports `CTSIFTCLR` (the frame's length), `CTSIRTR` (the receive strobe's place in it), `CTSIRTC`'s set
/// and clear words (bit 0: the receive window) and `MFIRXSR` (the FIFO).
const FTCLR: u16 = 0x4073;
const RTR: u16 = 0x405B;
const RTCSR: u16 = 0x4037;
const RTCCR: u16 = 0x4038;
const MFIRXSR: u16 = 0x448A;
/// A receive sample's machine ticks, a block's and a quarter bit's.
const SAMPLE: u64 = 48;
const BLOCK: u64 = BLOCK_SAMPLES as u64 * SAMPLE;
const QUARTER_BIT: u64 = 24;

const AT: Origin = Origin {
    pc: 0x8300C0,
    lr: 0,
    mode: 0,
};

/// The delay the board's radio part names, in machine ticks.
fn named() -> u64 {
    let r = ResolvedNode::of(&RH12_0660, NODE).unwrap();
    let fitted = r.node.parts.iter().filter_map(|p| p.fit.default_part());
    let mut delays = fitted.filter_map(|p| match p {
        PartRef::Rf(rf) => rf.rx_delay?.value(),
        _ => None,
    });
    u64::from(delays.next().expect("the board's radio part names a delay")) * QUARTER_BIT
}

/// The node, both DSPs held, the C-DSP's frame of 5,000 quarter bits set with its receive window asked for at the 200th;
/// without the delay line unless `delayed`.
fn listening(delayed: bool) -> TikuNode {
    let mut n = node(&TikuOptions::default());
    if !delayed {
        n.fab_mut().d.radio.delay = None;
    }
    write(&mut n, FTCLR, 4_999);
    write(&mut n, RTR, 200);
    write(&mut n, RTCSR, 1);
    n
}

/// The C-DSP's write of `v` to `port`.
fn write(n: &mut TikuNode, port: u16, v: u16) {
    let f = n.fab_mut();
    f.running = 1;
    C55xBus::io_write(f, port, v, AT).unwrap();
    f.running = 0;
    n.end_quiet(true);
}

/// Steps until `done`, at most `most`: the machine tick then.
fn until(n: &mut TikuNode, most: u64, done: impl Fn(&TikuNode) -> bool) -> Option<u64> {
    for _ in 0..most {
        if done(n) {
            return Some(n.clock().now.0 / TPS);
        }
        let b = Time(n.clock().now.0 + TPS);
        let _ = n.run_agent(AgentId(0), b);
        n.device_phase(b);
    }
    None
}

/// The delay line's blocks on their way and blocks dropped, where the board has the line.
fn line(n: &TikuNode) -> Option<(u64, u64)> {
    let d = n.fab().d.radio.delay.as_deref()?;
    Some((u64::from(d.n), d.n_dropped))
}

/// A window's first block comes the board's delay after its last sample, and at once without the line. The blocks the
/// window completes meanwhile are on their way, and its close drops them.
#[test]
fn a_block_reaches_the_fifo_the_receive_delay_after_its_last_sample() {
    let ticks = named();
    for (delayed, late) in [(true, ticks), (false, 0)] {
        let mut n = listening(delayed);
        assert_eq!(line(&n), delayed.then_some((0, 0)));
        until(&mut n, 200_000, |n| n.fab().d.mfi.rx.open).expect("the window opens");
        let last = n.fab().d.mfi.rx.start + (FIRST_SAMPLE + BLOCK_SAMPLES as u64 - 1) * SAMPLE;
        let first = until(&mut n, 20_000, |n| {
            n.fab().d.mfi.rx.ring.count() != 0 || n.fab().d.mfi.rx.blocks != 0
        });
        assert_eq!(first, Some(last + late), "the line there: {delayed}");
        let on_way = late / BLOCK;
        let r = &n.fab().d.mfi.rx;
        assert_eq!((usize::from(r.ring.count()), r.n_requests), (BLOCK_WORDS, 1));
        assert_eq!(r.blocks, 1 + on_way, "completed by the window");
        assert_eq!(line(&n), delayed.then_some((on_way, 0)));
        // the noise floor's words, taken by the C-DSP
        let f = n.fab_mut();
        f.running = 1;
        let mut words = (0..BLOCK_WORDS).map(|_| C55xBus::io_read(f, MFIRXSR, AT).unwrap());
        assert!(words.any(|w| w != 0));
        words.for_each(drop);
        f.running = 0;
        n.end_quiet(true);
        // the close, with blocks on their way: they are dropped and no request follows
        write(&mut n, RTCCR, 1);
        until(&mut n, 200_000, |n| !n.fab().d.mfi.rx.open).expect("the window closes");
        assert_eq!(line(&n).map(|(on_way, _)| on_way), delayed.then_some(0));
        assert!(line(&n).is_none_or(|(_, dropped)| dropped >= on_way), "{:?}", line(&n));
        // each block that ended in the window is counted: it came or it was dropped
        let d = &n.fab().d;
        let came = d
            .radio
            .delay
            .as_deref()
            .map_or(d.mfi.rx.n_blocks, |l| l.n_delivered + l.n_dropped);
        let ended = (n.clock().now.0 / TPS - d.mfi.rx.start) / SAMPLE - (FIRST_SAMPLE - 1);
        assert_eq!((came, d.mfi.rx.n_blocks), (d.mfi.rx.blocks, d.mfi.rx.blocks));
        assert!(
            ended / BLOCK_SAMPLES as u64 - d.mfi.rx.blocks <= 1,
            "{ended} samples, {} blocks",
            d.mfi.rx.blocks
        );
        let requests = n.fab().d.mfi.rx.n_requests;
        run(&mut n, ticks + 3_000);
        assert_eq!(n.fab().d.mfi.rx.n_requests, requests, "the line there: {delayed}");
    }
}

/// The node's sections as a state registry's source.
struct Source<'a>(&'a mut TikuNode);

impl SectionSource for Source<'_> {
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        self.0.visit_section(index, v);
    }
}

/// A registry of `n`'s sections.
fn registry(n: &TikuNode) -> Registry {
    let mut r = Registry::new();
    for d in n.sections() {
        let name = d.name.to_string();
        if d.optional {
            r.register_optional(&name, d.version).unwrap();
        } else {
            r.register(&name, d.version).unwrap();
        }
    }
    r
}

/// The line is a section of the phone's state, there where the board has a line: a phone saved with blocks on their way
/// goes on as the one it was saved from.
#[test]
fn blocks_on_their_way_are_saved_with_the_phone() {
    let has = |n: &TikuNode| n.sections().iter().any(|d| d.name.to_string().contains("mfi.delay"));
    let mut a = listening(true);
    assert!(has(&a));
    until(&mut a, 200_000, |n| line(n).is_some_and(|(on_way, _)| on_way == 2)).expect("two blocks on their way");
    let bytes = registry(&a).save(&mut Source(&mut a)).unwrap();
    let mut b = node(&TikuOptions::default());
    registry(&b).load(&mut Source(&mut b), &bytes).unwrap();
    b.loaded();
    assert_eq!(line(&b), Some((2, 0)));
    for _ in 0..4 {
        run(&mut a, 2_500);
        run(&mut b, 2_500);
        for i in 0..a.sections().len() {
            let name = a.sections()[i].name;
            let of = |n: &mut TikuNode| save("test", &mut At(n, i)).unwrap();
            assert!(of(&mut a) == of(&mut b), "section {name} differs");
        }
    }
    assert!(b.fab().d.radio.delay.as_deref().unwrap().n_delivered > 3);
}

/// One section of the node.
struct At<'a>(&'a mut TikuNode, usize);

impl ngfxe_emu_state::Visit for At<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.0.visit_section(self.1, v);
    }
}
