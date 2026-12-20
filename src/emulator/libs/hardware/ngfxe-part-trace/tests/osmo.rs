// SPDX-License-Identifier: MPL-2.0

//! The OSMO sink's device tests against the recorded values, taken on the UPP boards' window ([`WINDOW`]), with a
//! second board's window ([`OTHER`]); and what the runner does with each message.
//!
//! The fixture drives the sink through the device bracket with bus writes at window offsets from the formatted print's
//! call site; the runner's emit is the capture taken after each write ([`Osmo::take_closed`]).

use ngfxe_device_bench::Bench;
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{Diag, ResetKind, Stream, Time, Width};
use ngfxe_emu_state::{load, save};
use ngfxe_part_trace::osmo::{
    self, BadBinding, Osmo, OsmoConfig, OsmoMsg, TEXT_TYPES_MAX, TextForm, channel, class, text_basis,
};

/// The window the recorded values were taken on, the UPP boards': `1 << 26`, 256 ports of 64 KiB, 90 master ticks a
/// node tick \[C\].
const WINDOW: OsmoConfig = OsmoConfig::new(0x0400_0000, 0x0001_0000, 256, 90).expect("the recorded window");
/// A second board's window: TIKU's geometry \[C:fw\] on a tick of 65 master ticks.
const OTHER: OsmoConfig = OsmoConfig::new(0x0C40_0000, 0x0400, 256, 65).expect("a second window");
/// A window that declares two text types of its own beside `0xC0`, a C string and a format string, as the WD2 node
/// declares the cellular software's: the UPP boards' geometry at another base.
const DECLARING: OsmoConfig = match OsmoConfig::new(0x0D00_0000, 0x0001_0000, 256, 90) {
    Some(c) => match c.with_text(0xC3, TextForm::CString) {
        Some(c) => c.with_text(0xC7, TextForm::Format).expect("a second type"),
        None => panic!("a first type"),
    },
    None => panic!("the window"),
};

struct Fix {
    cfg: OsmoConfig,
    bench: Bench,
    osmo: Osmo,
    msgs: Vec<OsmoMsg>,
    rendered: Vec<String>,
}

impl Fix {
    fn new() -> Fix {
        Fix::on(WINDOW)
    }

    /// The fixture over the window `cfg`.
    fn on(cfg: OsmoConfig) -> Fix {
        Fix {
            cfg,
            // the formatted print's call site (04.08), at the context's tick in the window's
            bench: Bench::new("osmo-test")
                .ticks(cfg.master_per_tick())
                .origin(0x0144_7C1C, 0, 0)
                .masked(),
            osmo: Osmo::new(cfg, false),
            msgs: Vec::new(),
            rendered: Vec::new(),
        }
    }

    /// Through the device bracket, at `addr` less the window's base.
    fn bus_write(&mut self, addr: u32, v: u32, size: u8) {
        self.bench.wr(&mut self.osmo, addr - self.cfg.base(), size, v);
        if let Some(m) = self.osmo.take_closed() {
            self.rendered.push(osmo::line(m));
            self.msgs.push(m.clone());
        }
    }

    /// A read through the bracket at the window offset `off`, masked to its width.
    fn bus_read(&mut self, off: u32, size: u8) -> u32 {
        self.bench.rd(&mut self.osmo, off, size)
    }

    fn put_str(&mut self, port: u8, s: &str) {
        for b in s.bytes() {
            self.bus_write(self.cfg.port_addr(port), u32::from(b), 1);
        }
    }

    fn close_port(&mut self, port: u8) {
        self.bus_write(self.cfg.cmd_addr(), u32::from(port), 1);
    }
}

// --- 1. the window geometry, as the firmware computes it -------------------------------------------------------------

#[test]
fn test_window_geometry() {
    assert_eq!(WINDOW.base(), 1 << 26);
    assert_eq!(WINDOW.cmd_addr(), 0x04FD_0000);
    assert_eq!(WINDOW.port_addr(osmo::PORT_ASCII_EF), 0x04EF_0000);
    assert_eq!(
        u32::from(WINDOW.port_count()) * WINDOW.port_stride(),
        WINDOW.window_size()
    );
    assert_eq!(
        (WINDOW.window_size(), WINDOW.port_count(), WINDOW.port_stride()),
        (0x0100_0000, 256, 0x0001_0000)
    );
    // the port is address bits [23:16] there
    assert_eq!(WINDOW.port_of(0x00EF_0000), 0xEF);
    assert_eq!(WINDOW.port_of(0x00EF_FFFF), 0xEF);
    assert_eq!(WINDOW.port_of(0x00F0_0000), 0xF0);
    assert_eq!(Osmo::new(WINDOW, false).config(), WINDOW);
}

/// A second board's window (another base, ports of 1 KiB, another tick) takes the same messages at its addresses,
/// stamps them in its tick and gives the trace its port addresses; the first window's addresses are not its ports.
#[test]
fn a_second_window_is_its_own_geometry_and_tick() {
    assert_eq!(
        (
            OTHER.base(),
            OTHER.port_stride(),
            OTHER.port_count(),
            OTHER.window_size()
        ),
        (0x0C40_0000, 0x400, 256, 0x4_0000)
    );
    assert_eq!(OTHER.cmd_addr(), 0x0C40_0000 + 0xFD * 0x400);
    assert_eq!(OTHER.port_of(0xEF * 0x400 + 0x3FF), 0xEF);
    // the offset of its port 0xEF is port 3 in the first window's geometry: the sink reads the geometry it was given
    assert_eq!(WINDOW.port_of(OTHER.port_addr(0xEF) - OTHER.base()), 0x03);
    let (mut a, mut b) = (Fix::new(), Fix::on(OTHER));
    for f in [&mut a, &mut b] {
        f.bench.cx.now = 1000;
        f.bus_write(f.cfg.port_addr(0xEF), 0xC0, 1);
        f.put_str(0xEF, "HW init done, entering main().");
        f.bench.cx.now = 2000;
        f.bus_write(f.cfg.port_addr(0x12), 0xDEAD_BEEF, 4);
        f.close_port(0xEF);
        f.close_port(0x12);
    }
    assert_eq!(a.rendered, b.rendered, "the same messages");
    assert_eq!(
        b.rendered,
        [
            "OSMO ts=1000 port=0xEF ch=(unbound)(0) text \"HW init done, entering main().\"",
            "OSMO ts=2000 port=0x12 ch=(unbound)(0) bin len=4 DEADBEEF",
        ]
    );
    // the stamps are the node's ticks: the access's master time over the window's tick
    assert_eq!((b.msgs[0].ts, b.msgs[0].closed_ts), (1000, 2000));
    // the trace's address is the port's in its own window
    assert_eq!(a.msgs[0].trace_addr(&WINDOW), 0x04EF_0000);
    assert_eq!(b.msgs[0].trace_addr(&OTHER), 0x0C40_0000 + 0xEF * 0x400);
    assert_eq!(b.osmo.peek(0x12 * 0x400, Width::W8), Some(0));
    // a tick of another length: the same access time is another stamp
    let slow = OsmoConfig::new(OTHER.base(), OTHER.port_stride(), 256, 130).unwrap();
    assert_eq!(
        (
            OTHER.ticks(Time(130_000)),
            slow.ticks(Time(130_000)),
            slow.ticks(Time::NEVER)
        ),
        (2000, 1000, u64::MAX)
    );
}

/// A geometry no window has is refused where the configuration is made: a port's span that is no address field, a
/// window without OSMOCMD's port or with more ports than a byte names, a tick of nothing, a window past the 32-bit
/// space. The smallest window (254 ports, OSMOCMD's the last but one) has no port 254: a byte for it goes nowhere, a
/// close of it is counted, a binding to it is refused, and its section is 254 ports long.
#[test]
fn a_geometry_no_window_has_is_refused() {
    assert_eq!(
        OsmoConfig::new(0x0400_0000, 0x0001_0001, 256, 90),
        None,
        "a span that is no power of two"
    );
    assert_eq!(OsmoConfig::new(0x0400_0000, 0, 256, 90), None);
    assert_eq!(OsmoConfig::new(0x0400_0000, 0x400, 253, 90), None, "no OSMOCMD");
    assert_eq!(OsmoConfig::new(0x0400_0000, 0x400, 257, 90), None, "a port is a byte");
    assert_eq!(OsmoConfig::new(0x0400_0000, 0x400, 256, 0), None, "no tick");
    assert_eq!(
        OsmoConfig::new(0xFF00_0000, 0x0001_0000, 256, 90).map(|c| c.window_size()),
        Some(0x0100_0000)
    );
    assert_eq!(
        OsmoConfig::new(0xFF00_0001, 0x0001_0000, 256, 90),
        None,
        "past the 32-bit space"
    );
    assert_eq!(OsmoConfig::new(0, 0x0100_0000, 256, 90), None, "the whole space");
    let small = OsmoConfig::new(0x0C40_0000, 0x400, 254, 65).expect("254 ports hold OSMOCMD");
    let mut f = Fix::on(small);
    assert_eq!(f.osmo.bind(channel::IRQ, 254), Err(BadBinding));
    assert_eq!(f.osmo.bind(channel::IRQ, 253), Err(BadBinding), "the command port");
    f.osmo.bind(channel::IRQ, 252).unwrap();
    f.osmo.put(0, 0, 0, 255, b'x');
    assert_eq!(f.osmo.n_bytes, 0);
    f.close_port(254);
    assert_eq!((f.msgs.len(), f.osmo.n_close_empty), (0, 1));
    f.put_str(252, "irq");
    f.close_port(252);
    assert_eq!(
        f.rendered,
        ["OSMO ts=0 port=0xFC ch=HW_OSMO_IRQ_CHANNEL(2) text \"irq\""]
    );
    assert_eq!(
        save(osmo::SECTION.name, &mut f.osmo).unwrap().len(),
        254 * 20 + 254 + 4 + 7 * 8
    );
}

// --- 2. ten channels, ten independent streams ------------------------------------------------------------------------

#[test]
fn test_ten_channels_are_independent() {
    let mut f = Fix::new();
    let port_of: [u8; 11] = [0, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2A];
    let text: [&str; 11] = [
        "",
        "hwdrv-1",
        "irq-2",
        "fiq-3",
        "abort-4",
        "epoc1-5",
        "epoc0-6",
        "noshook-7",
        "nosid-8",
        "app-9",
        "task-10",
    ];
    for ch in 1..channel::COUNT {
        f.osmo.bind(ch, port_of[usize::from(ch)]).unwrap();
    }
    let longest = text.iter().map(|t| t.len()).max().unwrap();
    for i in 0..longest {
        for ch in 1..usize::from(channel::COUNT) {
            if let Some(&b) = text[ch].as_bytes().get(i) {
                f.bus_write(WINDOW.port_addr(port_of[ch]), u32::from(b), 1);
            }
        }
    }
    assert!(f.msgs.is_empty(), "nothing is emitted until a close");
    assert_eq!(f.osmo.n_messages, 0);
    for &p in &port_of[1..] {
        f.close_port(p);
    }
    assert_eq!(f.msgs.len(), 10);
    assert_eq!(f.osmo.n_messages, 10);
    assert_eq!(f.osmo.n_truncated, 0);
    assert_eq!(f.osmo.n_close_empty, 0);
    for ch in 1..usize::from(channel::COUNT) {
        let m = &f.msgs[ch - 1];
        assert_eq!(usize::from(m.channel), ch);
        assert_eq!(m.port, port_of[ch]);
        assert_eq!(m.cls, class::TEXT);
        assert_eq!(usize::from(m.len), text[ch].len());
        assert_eq!(m.body(), text[ch].as_bytes(), "this channel's bytes and no other's");
    }
    for a in 1..channel::COUNT {
        for b in a + 1..channel::COUNT {
            assert_ne!(osmo::channel_name(a), osmo::channel_name(b));
        }
    }
    assert_eq!(osmo::channel_name(channel::HWDRV), "HW_OSMO_HWDRV_CHANNEL");
    assert_eq!(osmo::channel_name(channel::TASK), "OSMO_TASK_CHANNEL");
    assert_eq!(osmo::channel_name(channel::NONE), "(unbound)");
    assert_eq!(osmo::channel_name(channel::COUNT), "(invalid)");
}

// --- 3. the ABORT channel is a named hardware-model bug --------------------------------------------------------------

#[test]
fn test_abort_is_a_model_bug() {
    let mut f = Fix::new();
    let (abort_port, ordinary_port) = (0x30, 0x31);
    f.osmo.bind(channel::ABORT, abort_port).unwrap();
    f.osmo.bind(channel::HWDRV, ordinary_port).unwrap();
    f.put_str(ordinary_port, "ordinary line");
    f.close_port(ordinary_port);
    f.put_str(abort_port, "CBUS not responding");
    f.close_port(abort_port);
    assert_eq!(f.msgs.len(), 2);
    assert!(!f.msgs[0].model_bug);
    assert!(!f.rendered[0].contains("OSMO-MODEL-BUG"));
    assert!(f.rendered[0].contains("ordinary line"));
    assert!(f.msgs[1].model_bug);
    assert_eq!(f.msgs[1].channel, channel::ABORT);
    assert_eq!(f.osmo.n_model_bugs, 1);
    assert!(f.rendered[1].contains("OSMO-MODEL-BUG"));
    assert!(f.rendered[1].contains("HW_OSMO_ABORT_CHANNEL"));
    assert!(f.rendered[1].contains("OUR hardware model"));
    assert!(f.rendered[1].contains("CBUS not responding"));
    f.put_str(0x32, "unbound");
    f.close_port(0x32);
    assert_eq!(f.msgs.len(), 3);
    assert!(!f.msgs[2].model_bug);
    assert_eq!(f.msgs[2].channel, channel::NONE);
    assert_eq!(f.osmo.n_model_bugs, 1);
    // the whole lines, as they are rendered
    assert_eq!(
        f.rendered[0],
        "OSMO ts=0 port=0x31 ch=HW_OSMO_HWDRV_CHANNEL(1) text \"ordinary line\""
    );
    assert_eq!(
        f.rendered[1],
        "OSMO-MODEL-BUG ts=0 port=0x30 ch=HW_OSMO_ABORT_CHANNEL(4) text \"CBUS not responding\"  ** the firmware is \
         reporting OUR hardware model wrong **"
    );
}

// --- 4. the close carries the port index -----------------------------------------------------------------------------

#[test]
fn test_close_uses_the_port_index() {
    let mut f = Fix::new();
    let p_ee = WINDOW.port_addr(0xEE);
    let p_ed = WINDOW.port_addr(0xED);
    f.bus_write(p_ee, 0x05, 1);
    f.bus_write(p_ee, 0x2A, 1);
    f.bus_write(p_ed, 0x04, 1);
    f.bus_write(p_ed, 0xDEAD_BEEF, 4);
    f.bus_write(WINDOW.cmd_addr(), 0xEE, 1);
    assert_eq!(f.msgs.len(), 1);
    assert_eq!(f.msgs[0].port, 0xEE);
    assert_eq!(f.msgs[0].len, 2);
    assert_eq!(f.msgs[0].body[0], 0x05);
    assert_eq!(f.msgs[0].ty, 0x05);
    assert_eq!(f.msgs[0].cls, class::BINARY);
    f.bus_write(WINDOW.cmd_addr(), 0xED, 1);
    assert_eq!(f.msgs.len(), 2);
    assert_eq!(f.msgs[1].port, 0xED);
    assert_eq!(f.msgs[1].len, 5);
    assert_eq!(f.msgs[1].body(), [0x04, 0xDE, 0xAD, 0xBE, 0xEF], "MSB first");
    assert!(f.rendered[1].contains("04DEADBEEF"));
    assert!(f.rendered[1].contains("bin len=5"));
    f.bus_write(WINDOW.port_addr(0xEF), 0xC0, 1);
    f.put_str(0xEF, "HW init done, entering main().");
    f.bus_write(WINDOW.cmd_addr(), 0xEF, 1);
    assert_eq!(f.msgs.len(), 3);
    assert_eq!(f.msgs[2].port, 0xEF);
    assert_eq!(f.msgs[2].cls, class::TEXT);
    assert_eq!(f.msgs[2].text_basis, text_basis::BY_TYPE);
    assert!(f.rendered[2].contains("text \"HW init done, entering main().\""));
    f.bus_write(WINDOW.cmd_addr(), 0x11, 1);
    assert_eq!(f.msgs.len(), 3);
    assert_eq!(f.osmo.n_close_empty, 1);
    assert_eq!(f.osmo.bind(channel::IRQ, osmo::CMD_PORT), Err(BadBinding));
    assert_eq!(f.osmo.bind(channel::NONE, 0x40), Err(BadBinding));
    assert_eq!(f.osmo.bind(99, 0x40), Err(BadBinding));
    assert_eq!(f.osmo.port_of(channel::IRQ), None);
}

// --- 5. overflow, reset and read are counted, never silent -----------------------------------------------------------

#[test]
fn test_loud_edges() {
    let mut f = Fix::new();
    for _ in 0..osmo::MSG_MAX + 7 {
        f.bus_write(WINDOW.port_addr(0x40), u32::from(b'x'), 1);
    }
    f.close_port(0x40);
    assert_eq!(f.msgs.len(), 1);
    assert!(f.msgs[0].truncated);
    assert_eq!(usize::from(f.msgs[0].len), osmo::MSG_MAX);
    assert_eq!(f.osmo.n_truncated, 1);
    assert_eq!(f.osmo.n_bytes, osmo::MSG_MAX as u64 + 7);
    assert!(f.rendered[0].contains("[TRUNCATED]"));
    f.put_str(0x41, "half a line");
    f.osmo.reset(ResetKind::PowerOn, &mut f.bench.cx);
    assert_eq!(f.osmo.n_dropped_on_reset, 1);
    f.close_port(0x41);
    assert_eq!(f.msgs.len(), 1, "nothing invented");
    assert_eq!(f.osmo.n_close_empty, 1);
    let v = f.bus_read(0x40 * WINDOW.port_stride(), 1);
    assert_eq!(v, 0);
    assert_eq!(f.osmo.n_reads, 1);
    f.put_str(0x42, "abc");
    let before = f.osmo.n_messages;
    assert_eq!(f.osmo.peek(0x42 * WINDOW.port_stride(), Width::W8), Some(3));
    assert_eq!(f.osmo.n_messages, before);
    assert_eq!(f.osmo.n_reads, 1);
}

// --- the state: messages half written on two ports close into the same messages --------------------------------------

#[test]
fn test_state_roundtrip() {
    let mut a = Fix::new();
    let mut b = Fix::new();
    a.bench.cx.now = 1000;
    a.put_str(0xEF, "hello, ");
    a.bench.cx.now = 2000;
    a.put_str(0xEC, "half");
    let bytes = save(osmo::SECTION.name, &mut a.osmo).unwrap();
    load(osmo::SECTION.name, &mut b.osmo, &bytes).unwrap();
    assert_eq!(save(osmo::SECTION.name, &mut b.osmo).unwrap(), bytes);
    b.bench.cx.now = a.bench.cx.now;
    for f in [&mut a, &mut b] {
        f.put_str(0xEF, "world");
        f.close_port(0xEF);
        f.close_port(0xEC);
    }
    assert_eq!(b.msgs.len(), 2);
    assert_eq!(a.msgs.len(), b.msgs.len());
    for k in 0..b.msgs.len() {
        assert_eq!(b.rendered[k], a.rendered[k]);
        assert_eq!(b.msgs[k].seq, a.msgs[k].seq);
        assert_eq!(b.msgs[k].ts, a.msgs[k].ts);
    }
    assert_eq!(
        a.rendered[0],
        "OSMO ts=1000 port=0xEF ch=(unbound)(0) text \"hello, world\""
    );
    assert_eq!(a.rendered[1], "OSMO ts=2000 port=0xEC ch=(unbound)(0) text \"half\"");
}

/// The section as it is saved: per port 20 bytes of stamps and flags plus the live body bytes, the 256-byte channel
/// table, the sequence number and seven counters.
#[test]
fn the_section_is_the_recorded_one() {
    let mut o = Osmo::new(WINDOW, false);
    let empty = save(osmo::SECTION.name, &mut o).unwrap();
    assert_eq!(empty.len(), 256 * 20 + 256 + 4 + 7 * 8);
    let mut f = Fix::new();
    f.put_str(0x10, "abc");
    let bytes = save(osmo::SECTION.name, &mut f.osmo).unwrap();
    assert_eq!(bytes.len(), empty.len() + 3);
}

// --- what the runner does with a message -----------------------------------------------------------------------------

/// The runner prints one line on stdout per message, inside the write and in close order, and nothing when quiet.
#[test]
fn the_runner_prints_each_message_on_stdout() {
    let mut f = Fix::new();
    f.osmo.print = true;
    f.bus_write(WINDOW.port_addr(0xEF), 0xC0, 1);
    f.put_str(0xEF, "HW init done, entering main().");
    f.close_port(0xEF);
    f.put_str(0xEC, "\x01\x02");
    f.close_port(0xEC);
    let mut lines = Vec::new();
    f.bench.cx.fx.drain_diags(|d| {
        if let Diag::Line { stream, text } = d {
            lines.push((stream, text));
        }
    });
    assert_eq!(
        lines,
        [
            (
                Stream::Stdout,
                "OSMO ts=0 port=0xEF ch=(unbound)(0) text \"HW init done, entering main().\"".to_owned()
            ),
            (
                Stream::Stdout,
                "OSMO ts=0 port=0xEC ch=(unbound)(0) bin len=2 0102".to_owned()
            ),
        ]
    );
    f.osmo.print = false;
    f.put_str(0xEF, "quiet");
    f.close_port(0xEF);
    assert!(!f.bench.cx.fx.has_diags(), "--quiet: counted, not printed");
    assert_eq!(f.osmo.n_messages, 3);
}

/// A 512-byte line buffer keeps 511 bytes: a 256-byte binary body renders to more than that and is cut.
#[test]
fn the_line_is_cut_where_the_line_buffer_ends() {
    let mut f = Fix::new();
    for i in 0..osmo::MSG_MAX {
        f.bus_write(WINDOW.port_addr(0x50), (0x80 + i as u32) & 0xFF, 1);
    }
    f.close_port(0x50);
    let full = {
        let mut s = String::new();
        osmo::format(&f.msgs[0], &mut s).unwrap();
        s
    };
    assert_eq!(
        full.len(),
        "OSMO ts=0 port=0x50 ch=(unbound)(0) bin len=256 ".len() + 512
    );
    assert_eq!(f.rendered[0].len(), 511);
    assert!(full.starts_with(&f.rendered[0]));
}

// --- a window's own text types -----------------------------------------------------------------------------------------

/// A window may declare text types beside `0xC0`: a C string's text ends at its NUL (anything past it prints as its
/// tail), a format string's text ends at its NUL and its arguments print as their bytes; a type not declared stays
/// binary, and `0xC0` and a printable body read as on every window.
#[test]
fn a_window_s_own_text_types_read_as_their_forms() {
    let mut f = Fix::on(DECLARING);
    let port = 0x45;
    f.bus_write(DECLARING.port_addr(port), 0xC3, 1);
    f.put_str(port, "a task's line\0");
    f.close_port(port);
    f.bus_write(DECLARING.port_addr(port), 0xC7, 1);
    f.put_str(port, "%d of %s\0");
    f.bus_write(DECLARING.port_addr(port), 0x2A, 1);
    f.bus_write(DECLARING.port_addr(port), 0x1020_3040, 4);
    f.close_port(port);
    f.bus_write(DECLARING.port_addr(port), 0xC3, 1);
    f.put_str(port, "cut\0");
    f.bus_write(DECLARING.port_addr(port), 0xEE, 1);
    f.close_port(port);
    f.bus_write(DECLARING.port_addr(port), 0xC3, 1);
    f.put_str(port, "no end");
    f.close_port(port);
    f.bus_write(DECLARING.port_addr(port), 0xC5, 1);
    f.put_str(port, "x\0");
    f.close_port(port);
    f.bus_write(DECLARING.port_addr(port), 0xC0, 1);
    f.put_str(port, "plain");
    f.close_port(port);
    assert_eq!(
        f.rendered,
        [
            "OSMO ts=0 port=0x45 ch=(unbound)(0) text \"a task's line\"",
            "OSMO ts=0 port=0x45 ch=(unbound)(0) text \"%d of %s\" args len=5 2A10203040",
            "OSMO ts=0 port=0x45 ch=(unbound)(0) text \"cut\" tail len=1 EE",
            "OSMO ts=0 port=0x45 ch=(unbound)(0) text \"no end\"",
            "OSMO ts=0 port=0x45 ch=(unbound)(0) bin len=3 C57800",
            "OSMO ts=0 port=0x45 ch=(unbound)(0) text \"plain\"",
        ]
    );
    let basis: Vec<(u8, u8)> = f.msgs.iter().map(|m| (m.cls, m.text_basis)).collect();
    assert_eq!(
        basis,
        [
            (class::TEXT, text_basis::BY_DECLARED),
            (class::TEXT, text_basis::BY_FORMAT),
            (class::TEXT, text_basis::BY_DECLARED),
            (class::TEXT, text_basis::BY_DECLARED),
            (class::BINARY, text_basis::NONE),
            (class::TEXT, text_basis::BY_TYPE),
        ]
    );
    assert_eq!(f.msgs[0].trace_flags(), class::TEXT, "the DR4T record's class: text");
}

/// A window that declares nothing, the UPP boards' and TIKU's, reads the same bytes as it always did: the C string and
/// the format string binary, their lines byte for byte the ones before any window declared a type.
#[test]
fn a_window_that_declares_nothing_reads_them_as_binary() {
    for cfg in [WINDOW, OTHER] {
        let mut f = Fix::on(cfg);
        f.bus_write(cfg.port_addr(0x45), 0xC3, 1);
        f.put_str(0x45, "a task's line\0");
        f.close_port(0x45);
        assert_eq!(
            f.rendered,
            ["OSMO ts=0 port=0x45 ch=(unbound)(0) bin len=15 C361207461736B2773206C696E6500"],
            "{cfg:?}"
        );
        assert_eq!((cfg.text_form(0xC3), cfg.text_form(0xC7)), (None, None));
    }
}

/// What a window may declare: not `0xC0`, which every window reads as text, nor a type twice, nor more than
/// [`TEXT_TYPES_MAX`]; the declarations are wiring, so the section is the same with them.
#[test]
fn a_window_declares_each_type_once_and_not_0xc0() {
    assert_eq!(WINDOW.with_text(0xC0, TextForm::CString), None);
    assert_eq!(DECLARING.with_text(0xC3, TextForm::Format), None, "declared already");
    assert_eq!(
        (
            DECLARING.text_form(0xC3),
            DECLARING.text_form(0xC7),
            DECLARING.text_form(0xC0)
        ),
        (Some(TextForm::CString), Some(TextForm::Format), None)
    );
    let mut c = WINDOW;
    for k in 0..TEXT_TYPES_MAX {
        c = c.with_text(0xD0 + k as u8, TextForm::CString).expect("room for it");
    }
    assert_eq!(c.with_text(0xE0, TextForm::CString), None, "no room past the last");
    assert_eq!((DECLARING.base(), DECLARING.window_size()), (0x0D00_0000, 0x0100_0000));
    let mut a = Osmo::new(WINDOW, false);
    let mut b = Osmo::new(c, false);
    assert_eq!(
        save(osmo::SECTION.name, &mut a).unwrap(),
        save(osmo::SECTION.name, &mut b).unwrap()
    );
}
