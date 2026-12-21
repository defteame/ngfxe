// SPDX-License-Identifier: MPL-2.0

//! **The 9500-shaped toy pair**: two toy nodes joined as the Nokia 9500's (RA-2) two processors are, for a joined
//! machine's run (`ngfxe-emu-machine`'s `Machine::joined`, its `tests/pair.rs`). Neither runs code: each node's
//! firmware is a small state machine ([`Traffic`]), so what a run costs is the machine's work and the hand-offs between
//! the two.
//!
//! - [`Modem`], the step node: the modem's MCU, a step of 90 ticks of the 2.34 GHz master at 26 MHz ([`TIME`]).
//! - [`Engine`], beside it: the application engine's MPU at 150 MHz, a cycle of 78/5 master ticks ([`MPU_HZ`]).
//! - [`links`]: the nets that cross between them, as the RA-2 sketch in `ngfxe-products-sketches` lists the board's:
//!   XBUS, a UART at 1 Mbit/s with RTS/CTS flow control; a wake line each way; PURX, the modem's release of the
//!   engine's reset; XABUS, PCM words each way. The 32 kHz sleep clock the modem's UEM gives the engine crosses nothing
//!   here: each node keeps it from master time.
//!
//! **What crossed is recorded** ([`Record`]): every item a node sends, at the time the machine stamps it with, and
//! every item it is given, at its time then, in a digest of all and a list of the first [`LOG`]. Both are state, so
//! equal saves mean equal runs, and a test checks each item's crossing against the latencies.
//!
//! **Values and their basis**: each constant says where its value comes from; the firmware's own sizes and times (a
//! message's bytes, the computing on it) are the toy's \[S\].

mod ends;
mod engine;
mod firmware;
mod modem;

pub use ends::{Ends, Record, Uart};
pub use engine::{ACTION, Engine};
pub use firmware::{ENGINE_WORK, Firmware, MODEM_WORK, MSG, TICK_WORK, Traffic};
pub use modem::Modem;

use ngfxe_emu_core::{
    AgentId, AgentInfo, Jump, LinkItem, Node, NodeClock, NodeId, NodeRun, Plain, PortId, PowerMode, PowerNote,
    PowerWake, ResetNote, RunExit, SectionDecl, StepNode, Time, TimeBase, Visitor,
};
use ngfxe_links::{BoardLinks, End, Latency, LinkSpec, UartEnd};

/// The master clock and the modem's step: 26 MHz steps of 90 ticks of a 2.34 GHz master \[S: the UPP boards' base,
/// which the RA-2 sketch keeps for its modem; its 26 MHz reference is the modem's VCTCXO\].
pub const TIME: TimeBase = match TimeBase::new(2_340_000_000, 26_000_000) {
    Some(t) => t,
    None => panic!("whole ticks a step"),
};

/// Master ticks a step: 90.
pub const TPS: u64 = TIME.ticks_per_step();

/// The engine's MPU clock: 150 MHz \[C:hw: the RA-2's HAL gives a CPU speed of 150,000 kHz, 9500 bench
/// `2026-12-17/172738Z-fw-05.22-link-s-a`, `info.json`\], so a cycle is 78/5 master ticks \[D\].
pub const MPU_HZ: u64 = 150_000_000;

/// XBUS's character, in master ticks: ten bits at 1 Mbit/s, 10 µs \[D\]. The rate is UART2's divisor 3 on its 48 MHz
/// clock \[C:fw: the RA-2's XBUS driver, `XbusDma.pdd`\]; ten bits a character (8N1) are supposed \[S\].
pub const CHAR: u32 = 23_400;

/// A UART FIFO's bytes, each way: 64 \[C:doc: SPRU676, UART2\]. The modem's end, the UPP's LPRF UART, takes the
/// engine's numbers \[S\].
pub const FIFO: usize = 64;

/// The receive FIFO's level at which RTS falls: `TCR`'s halt field 13 \[C:fw: `XbusDma.pdd`\], in fours \[D: a 4-bit
/// field spans the 64-byte FIFO\].
pub const HALT: usize = 52;

/// The receive FIFO's level at which RTS rises again: `TCR`'s start field 2 \[C:fw: `XbusDma.pdd`\], in fours \[D\].
pub const START: usize = 8;

/// The flow-control lines' latency: a character \[S: a transmitter looks at CTS before each character, so a change
/// counts from the next\].
pub const FLOW: u64 = CHAR as u64;

/// The modem's wake line to the engine (its P11 to the engine's MPUIO3): one period of the 32 kHz clock, 2.34 GHz /
/// 32,768 rounded up \[D: an MPUIO input is sampled on the 32 kHz clock, SPRU679A §2.4\].
pub const WAKE_ENGINE: u64 = 71_412;

/// The engine's wake line to the modem (its GPIO8 to the modem's P13): a character \[S: how the modem samples it is
/// unknown\].
pub const WAKE_MODEM: u64 = CHAR as u64;

/// PURX, the modem's release of the engine's reset, reaches the engine 130 ms later \[S: the RA-2 sketch's delay\].
pub const PURX: u64 = 304_200_000;

/// XABUS: a word each way every 125 µs, each arriving a frame later \[S: an 8 kHz voice frame\].
pub const FRAME: u64 = 292_500;

/// The engine's OS tick: 64 Hz, 15,625 µs \[C:hw: the RA-2's HAL tick, 15,625 µs, 9500 bench
/// `2026-12-17/172738Z-fw-05.22-link-s-a`; 2,514,606 ticks in 39,292.7 s of the PC's time, 63.997 a second,
/// `2026-12-20/231331Z-fw-05.22-session-9-night`\].
pub const TICK: u64 = 36_562_500;

/// The records each node lists; the digest takes them all.
pub const LOG: usize = 1024;

/// The modem's index in the machine.
pub const MODEM: NodeId = NodeId(0);

/// The engine's index in the machine.
pub const ENGINE: NodeId = NodeId(1);

/// The ports each node's ends use.
pub mod port {
    use ngfxe_emu_core::PortId;

    /// XBUS's data: characters out and in.
    pub const XBUS: PortId = PortId(0);
    /// XBUS's RTS, out.
    pub const RTS: PortId = PortId(1);
    /// XBUS's CTS, in.
    pub const CTS: PortId = PortId(2);
    /// The wake line the node drives.
    pub const WAKE_OUT: PortId = PortId(3);
    /// The wake line that wakes the node.
    pub const WAKE_IN: PortId = PortId(4);
    /// PURX: the modem's output, the engine's reset input.
    pub const PURX: PortId = PortId(5);
    /// XABUS's words, out and in.
    pub const XABUS: PortId = PortId(6);
}

/// The nets that cross between the pair's nodes, in the board's order: XBUS, the two wake lines, PURX, XABUS.
///
/// # Panics
///
/// Never: the links are well formed.
#[must_use]
pub fn links() -> BoardLinks {
    let uart = |node| UartEnd {
        node,
        data: port::XBUS,
        rts: Some(port::RTS),
        cts: Some(port::CTS),
    };
    let end = |node, port| End { node, port };
    let specs = [
        LinkSpec::Uart {
            id: "xbus",
            name: "XBUS",
            a: uart(MODEM),
            b: uart(ENGINE),
            least_char: Latency {
                ticks: u64::from(CHAR),
                basis: "a character at 1 Mbit/s, ten bits (8N1 supposed)",
            },
            flow: Latency {
                ticks: FLOW,
                basis: "a character: a transmitter looks at CTS before each [S]",
            },
        },
        LinkSpec::Net {
            id: "wake-engine",
            name: "the modem's P11 to the engine's MPUIO3",
            from: end(MODEM, port::WAKE_OUT),
            to: end(ENGINE, port::WAKE_IN),
            latency: Latency {
                ticks: WAKE_ENGINE,
                basis: "a period of the 32 kHz clock that samples an MPUIO input",
            },
        },
        LinkSpec::Net {
            id: "wake-modem",
            name: "the engine's GPIO8 to the modem's P13",
            from: end(ENGINE, port::WAKE_OUT),
            to: end(MODEM, port::WAKE_IN),
            latency: Latency {
                ticks: WAKE_MODEM,
                basis: "a character [S]",
            },
        },
        LinkSpec::Net {
            id: "purx",
            name: "PURX",
            from: end(MODEM, port::PURX),
            to: end(ENGINE, port::PURX),
            latency: Latency {
                ticks: PURX,
                basis: "about 130 ms [S]",
            },
        },
        LinkSpec::Pcm {
            id: "xabus",
            name: "XABUS",
            a: end(MODEM, port::XABUS),
            b: end(ENGINE, port::XABUS),
            latency: Latency {
                ticks: FRAME,
                basis: "a frame of 8 kHz [S]",
            },
        },
    ];
    BoardLinks::new(2, &specs).expect("the pair's links are well formed")
}

/// The pair's nodes with `traffic`'s firmware, in the machine's order: the modem, then the engine.
#[must_use]
pub fn nodes(traffic: Traffic) -> Vec<Pair> {
    vec![Pair::Modem(Modem::new(traffic)), Pair::Engine(Engine::new(traffic))]
}

static SECTIONS: [SectionDecl; 1] = [ngfxe_emu_core::section!("pair", 1)];

/// A node of the pair: the machine's node type.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Pair {
    /// The step node.
    Modem(Modem),
    /// The node beside it.
    Engine(Engine),
}

impl Pair {
    /// The modem.
    ///
    /// # Panics
    ///
    /// On the engine.
    #[must_use]
    pub fn modem(&self) -> &Modem {
        match self {
            Pair::Modem(m) => m,
            Pair::Engine(_) => panic!("the engine is not the modem"),
        }
    }

    /// The engine.
    ///
    /// # Panics
    ///
    /// On the modem.
    #[must_use]
    pub fn engine(&self) -> &Engine {
        match self {
            Pair::Engine(e) => e,
            Pair::Modem(_) => panic!("the modem is not the engine"),
        }
    }

    fn modem_mut(&mut self) -> &mut Modem {
        match self {
            Pair::Modem(m) => m,
            Pair::Engine(_) => panic!("the engine is not the step node"),
        }
    }

    fn engine_mut(&mut self) -> &mut Engine {
        match self {
            Pair::Engine(e) => e,
            Pair::Modem(_) => panic!("the modem does not run beside the step node"),
        }
    }
}

impl Node for Pair {
    fn agents(&self) -> &[AgentInfo] {
        match self {
            Pair::Modem(m) => m.agents(),
            Pair::Engine(e) => e.agents(),
        }
    }

    fn run_agent(&mut self, _a: AgentId, limit: Time) -> RunExit {
        match self {
            Pair::Modem(m) => {
                m.step();
                RunExit::Limit
            }
            Pair::Engine(e) => e.run_to(limit),
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Pair::Modem(_) => "toy-modem",
            Pair::Engine(_) => "toy-engine",
        }
    }

    fn device_phase(&mut self, now: Time) {
        if let Pair::Modem(m) = self {
            m.device_phase(now);
        }
    }

    fn next_due(&self) -> Time {
        match self {
            Pair::Modem(m) => m.next_due(),
            Pair::Engine(e) => e.next_due(),
        }
    }

    fn sections(&self) -> &[SectionDecl] {
        &SECTIONS
    }

    fn visit_section(&mut self, _index: usize, v: &mut dyn Visitor) {
        match self {
            Pair::Modem(m) => m.visit(v),
            Pair::Engine(e) => e.visit(v),
        }
    }

    fn loaded(&mut self) {
        match self {
            Pair::Modem(m) => m.loaded(),
            Pair::Engine(e) => e.loaded(),
        }
    }

    fn take_sends(&mut self, out: &mut Vec<(PortId, LinkItem)>) {
        match self {
            Pair::Modem(m) => m.take_sends(out),
            Pair::Engine(e) => e.take_sends(out),
        }
    }

    fn deliver(&mut self, port: PortId, item: LinkItem) {
        match self {
            Pair::Modem(m) => m.deliver(port, item),
            Pair::Engine(e) => e.deliver(port, item),
        }
    }
}

impl StepNode for Pair {
    fn clock(&self) -> NodeClock {
        self.modem().clock()
    }

    fn run_plain(&mut self, a: AgentId, until_step: u64, _events: &[u16]) -> Plain {
        if a != AgentId(0) {
            return Plain::default();
        }
        Plain {
            steps: self.modem_mut().run_plain(until_step),
            tail: false,
            halt: None,
        }
    }

    fn end_quiet(&mut self, _lines_stale: bool) {
        self.modem_mut().end_quiet();
    }

    fn may_sleep(&self) -> bool {
        self.modem().may_sleep()
    }

    fn jump(&mut self, k: u64, _why: Jump) {
        self.modem_mut().jump(k);
    }

    fn powered(&self) -> bool {
        true
    }

    fn power_mode(&self) -> PowerMode {
        PowerMode::On
    }

    fn power_wake(&self) -> PowerWake {
        PowerWake::Never
    }

    fn off_tick(&mut self) -> Option<&'static str> {
        None
    }

    fn power_off(&mut self) -> PowerNote {
        PowerNote::default()
    }

    fn sw_reset(&mut self) -> Option<ResetNote> {
        None
    }

    fn take_stop(&mut self) -> Option<String> {
        None
    }
}

impl NodeRun for Pair {
    fn now(&self) -> Time {
        self.engine().now()
    }

    fn run_to(&mut self, h: Time) -> RunExit {
        self.engine_mut().run_to(h)
    }
}
