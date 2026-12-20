// SPDX-License-Identifier: MPL-2.0

//! OSMO, the firmware's trace transport: a sink over a window of message ports. The port is an address field; writing
//! a port's index to OSMOCMD (port `0xFD`) closes its message.
//!
//! The window is the board's ([`OsmoConfig`]): the node's wiring gives its base, the bytes a port spans, the number of
//! ports and the tick a message is stamped in. The UPP boards' window is 16 MiB at `0x04000000`, 256 ports of 64 KiB
//! with the port in address bits \[23:16\] \[C\]; TIKU's is at `0x0C400000`, 256 ports of 1 KiB \[C:fw\]; WD2's is
//! the UPP boards' at `0x0D000000` \[C:fw\].
//!
//! The runner maps it (unless `--no-osmo`), never resets it, and saves it as the optional section `osmo`; it is not one
//! of a SoC's blocks. The wire protocol is measured \[C\]: one byte per `strb`, wider stores MSB first \[D\]. A message
//! is `[type byte][payload…]`, closed by OSMOCMD ← port. Type `0xC0` is text \[C\]; a type the window declares beside
//! it ([`OsmoConfig::with_text`]) is text of its [`TextForm`], a C string or a format string with its arguments; a
//! wholly printable body is text \[D\]; and anything else is binary, printed as its length and hex and never decoded
//! (the record tables are Nokia's and not in the repository). The UPP boards' and TIKU's windows declare none. A port
//! bound to the ABORT channel is a hardware-model bug report with a distinct leader. The channel-to-port map is not
//! measured, so nothing is bound by default ([`Osmo::bind`]).
//!
//! Each closed message is printed on stdout as [`format`] renders it, cut to what a 512-byte buffer holds (at most 511
//! bytes, [`line`](fn@line)), inside the closing write ([`Effects::print`]) unless the run is quiet. These are the
//! lines the scenarios' report rules read (`HW init done, entering main().` is a boot). A body byte above `0x7E` in a
//! type-`0xC0` message is printed raw as one byte: the line carries it as the Unicode scalar of the same value
//! (Latin-1), and the printer that must reproduce the recorded bytes writes such a char as one byte.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use core::fmt;

use ngfxe_bytes::hex::HexUpper;
use ngfxe_emu_bus::{Device, Fidelity, Rung};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, ResultCode, Stream, Time, Width};
use ngfxe_emu_state::{Skip, Visit, Visitor};

/// The most ports a window has: a port is a byte, as OSMOCMD names it.
pub const PORT_MAX: u16 = 256;
/// OSMOCMD's port \[C\].
pub const CMD_PORT: u8 = 0xFD;

/// A board's trace window: its base, the bytes a port spans, the number of ports, and the tick its messages are stamped
/// in. The node's wiring holds the values, one row per instance.
///
/// [`OsmoConfig::new`] checks it: a port is an address field, so its span is a power of two; the window holds
/// OSMOCMD's port ([`CMD_PORT`]) and at most [`PORT_MAX`] ports; it ends inside the 32-bit space; a tick is at least
/// one master tick.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct OsmoConfig {
    base: u32,
    port_shift: u32,
    port_count: u16,
    master_per_tick: u64,
    /// The window's own text types beside `0xC0`, each with its form, in the order declared.
    text: [Option<(u8, TextForm)>; TEXT_TYPES_MAX],
}

/// How the body of a message of a type a window declares as text reads past its type byte ([`OsmoConfig::with_text`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum TextForm {
    /// A C string: text up to its NUL. Bytes past the NUL print as the message's tail, in hex.
    CString,
    /// A format string up to its NUL, then its arguments, printed as their bytes in hex (their layout is the writer's
    /// and not decoded).
    Format,
}

/// The most text types a window declares beside `0xC0`.
pub const TEXT_TYPES_MAX: usize = 4;

impl OsmoConfig {
    /// The window at `base` of `port_count` ports, `port_stride` bytes each, on a node whose tick is `master_per_tick`
    /// master ticks; `None` for a geometry no window has ([`OsmoConfig`]). In a `const`, `.expect(..)` makes that a
    /// build error.
    #[must_use]
    pub const fn new(base: u32, port_stride: u32, port_count: u16, master_per_tick: u64) -> Option<OsmoConfig> {
        let size = port_count as u64 * port_stride as u64;
        if !port_stride.is_power_of_two()
            || port_count <= CMD_PORT as u16
            || port_count > PORT_MAX
            || master_per_tick == 0
            || size > u32::MAX as u64
            || base as u64 + size > 1 << 32
        {
            return None;
        }
        Some(OsmoConfig {
            base,
            port_shift: port_stride.trailing_zeros(),
            port_count,
            master_per_tick,
            text: [None; TEXT_TYPES_MAX],
        })
    }

    /// This window, its messages of type `ty` text of form `form`; `None` for `0xC0` ([`TYPE_ASCII`], text on every
    /// window), a type it declares already, or past [`TEXT_TYPES_MAX`]. In a `const`, `.expect(..)` makes that a build
    /// error.
    #[must_use]
    pub const fn with_text(self, ty: u8, form: TextForm) -> Option<OsmoConfig> {
        if ty == TYPE_ASCII || self.text_form(ty).is_some() {
            return None;
        }
        let mut c = self;
        let mut i = 0;
        while i < TEXT_TYPES_MAX {
            if c.text[i].is_none() {
                c.text[i] = Some((ty, form));
                return Some(c);
            }
            i += 1;
        }
        None
    }

    /// The form of `ty`, a text type the window declares; `None` for any other type (`0xC0` included, which is text by
    /// itself).
    #[must_use]
    pub const fn text_form(&self, ty: u8) -> Option<TextForm> {
        let mut i = 0;
        while i < TEXT_TYPES_MAX {
            if let Some((t, form)) = self.text[i]
                && t == ty
            {
                return Some(form);
            }
            i += 1;
        }
        None
    }

    /// The window's base, in the master's view.
    #[must_use]
    pub const fn base(&self) -> u32 {
        self.base
    }

    /// Bytes per port.
    #[must_use]
    pub const fn port_stride(&self) -> u32 {
        1 << self.port_shift
    }

    /// Ports.
    #[must_use]
    pub const fn port_count(&self) -> u16 {
        self.port_count
    }

    /// The window's size, in bytes: the ports times their span (the window ends inside the 32-bit space).
    #[must_use]
    pub const fn window_size(&self) -> u32 {
        (self.port_count as u32) << self.port_shift
    }

    /// Master ticks per node tick: an access's time over this is the stamp a message carries.
    #[must_use]
    pub const fn master_per_tick(&self) -> u64 {
        self.master_per_tick
    }

    /// The address of `port`.
    #[must_use]
    pub const fn port_addr(&self, port: u8) -> u32 {
        self.base.wrapping_add((port as u32) << self.port_shift)
    }

    /// OSMOCMD's address.
    #[must_use]
    pub const fn cmd_addr(&self) -> u32 {
        self.port_addr(CMD_PORT)
    }

    /// The port an offset into the window falls in (an offset past the window, which no bus decode produces, wraps).
    #[must_use]
    pub const fn port_of(&self, off: u32) -> u8 {
        let p = off >> self.port_shift;
        let n = self.port_count as u32;
        (if p < n { p } else { p % n }) as u8
    }

    /// The node tick of master time `t`; [`Time::NEVER`] stays `u64::MAX`.
    #[must_use]
    pub const fn ticks(&self, t: Time) -> u64 {
        if t.is_never() {
            u64::MAX
        } else {
            t.0 / self.master_per_tick
        }
    }
}
/// The longest body kept; past it the message is truncated and counted.
pub const MSG_MAX: usize = 256;
/// The formatted-print entry's ASCII port \[C\].
pub const PORT_ASCII_EF: u8 = 0xEF;
/// The type byte the formatted-print entry writes \[C\].
pub const TYPE_ASCII: u8 = 0xC0;
/// The runner's line buffer: a line is at most this minus one bytes.
pub const LINE_BUFFER: usize = 512;

/// The logical channels, named and numbered as Nokia's SDK device emulators (3300, 5100, Series 40 DP 2.0) create
/// them: 1..8 each by its name and number \[C:fw\]; 9 and 10, which they create by name alone, an internal index \[D\].
pub mod channel {
    /// No declared binding.
    pub const NONE: u8 = 0;
    /// `HW_OSMO_HWDRV_CHANNEL`.
    pub const HWDRV: u8 = 1;
    /// `HW_OSMO_IRQ_CHANNEL`.
    pub const IRQ: u8 = 2;
    /// `HW_OSMO_FIQ_CHANNEL`.
    pub const FIQ: u8 = 3;
    /// `HW_OSMO_ABORT_CHANNEL`: a model bug report.
    pub const ABORT: u8 = 4;
    /// `HW_OSMO_EPOC_SYSTEM_CHANNEL_1`.
    pub const EPOC_SYSTEM_1: u8 = 5;
    /// `HW_OSMO_EPOC_SYSTEM_CHANNEL_0`.
    pub const EPOC_SYSTEM_0: u8 = 6;
    /// `HW_OSMO_NOS_HOOK_OUTPUT_CHANNEL`.
    pub const NOS_HOOK_OUTPUT: u8 = 7;
    /// `HW_OSMO_NOS_ID_OUTPUT_CHANNEL`.
    pub const NOS_ID_OUTPUT: u8 = 8;
    /// `OSMO_APPLICATION_CHANNEL` (id ours).
    pub const APPLICATION: u8 = 9;
    /// `OSMO_TASK_CHANNEL` (id ours).
    pub const TASK: u8 = 10;
    /// One past the last.
    pub const COUNT: u8 = 11;
}

/// Each channel's name by number, built from the channel constants; every channel is named once (checked at compile
/// time).
const CHANNEL_NAME: [&str; channel::COUNT as usize] = {
    let named = [
        (channel::NONE, "(unbound)"),
        (channel::HWDRV, "HW_OSMO_HWDRV_CHANNEL"),
        (channel::IRQ, "HW_OSMO_IRQ_CHANNEL"),
        (channel::FIQ, "HW_OSMO_FIQ_CHANNEL"),
        (channel::ABORT, "HW_OSMO_ABORT_CHANNEL"),
        (channel::EPOC_SYSTEM_1, "HW_OSMO_EPOC_SYSTEM_CHANNEL_1"),
        (channel::EPOC_SYSTEM_0, "HW_OSMO_EPOC_SYSTEM_CHANNEL_0"),
        (channel::NOS_HOOK_OUTPUT, "HW_OSMO_NOS_HOOK_OUTPUT_CHANNEL"),
        (channel::NOS_ID_OUTPUT, "HW_OSMO_NOS_ID_OUTPUT_CHANNEL"),
        (channel::APPLICATION, "OSMO_APPLICATION_CHANNEL"),
        (channel::TASK, "OSMO_TASK_CHANNEL"),
    ];
    let mut t = [""; channel::COUNT as usize];
    let mut i = 0;
    while i < named.len() {
        let (ch, name) = named[i];
        assert!(t[ch as usize].is_empty(), "an OSMO channel is named twice");
        t[ch as usize] = name;
        i += 1;
    }
    let mut ch = 0;
    while ch < t.len() {
        assert!(!t[ch].is_empty(), "an OSMO channel has no name");
        ch += 1;
    }
    t
};

/// A channel's name, `(unbound)` for none, `(invalid)` past the last.
#[must_use]
pub fn channel_name(ch: u8) -> &'static str {
    CHANNEL_NAME.get(usize::from(ch)).copied().unwrap_or("(invalid)")
}

/// A message's class.
pub mod class {
    /// Closed with nothing buffered.
    pub const EMPTY: u8 = 0;
    /// Text.
    pub const TEXT: u8 = 1;
    /// Binary.
    pub const BINARY: u8 = 2;
}

/// Why a message was classed text.
pub mod text_basis {
    /// Not text.
    pub const NONE: u8 = 0;
    /// The leading type byte 0xC0 \[C\].
    pub const BY_TYPE: u8 = 1;
    /// A wholly printable body \[D\].
    pub const BY_CONTENT: u8 = 2;
    /// A type the window declares a C string ([`super::TextForm::CString`]).
    pub const BY_DECLARED: u8 = 3;
    /// A type the window declares a format string with its arguments ([`super::TextForm::Format`]).
    pub const BY_FORMAT: u8 = 4;
}

/// One framed message.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct OsmoMsg {
    /// The tick of the first byte.
    pub ts: u64,
    /// The tick of the close.
    pub closed_ts: u64,
    /// The pc of the first byte.
    pub pc: u32,
    /// The lr at the first byte.
    pub lr: u32,
    /// Monotonic per device.
    pub seq: u32,
    /// Address bits \[23:16\].
    pub port: u8,
    /// The bound channel ([`channel::NONE`] when unbound).
    pub channel: u8,
    /// Its [`class`].
    pub cls: u8,
    /// Its [`text_basis`].
    pub text_basis: u8,
    /// The first body byte (0 when empty).
    pub ty: u8,
    /// The body overflowed [`MSG_MAX`].
    pub truncated: bool,
    /// The channel is ABORT: our model is wrong.
    pub model_bug: bool,
    /// Bytes in `body`.
    pub len: u16,
    /// The body.
    pub body: [u8; MSG_MAX],
}

impl Default for OsmoMsg {
    fn default() -> Self {
        OsmoMsg {
            ts: 0,
            closed_ts: 0,
            pc: 0,
            lr: 0,
            seq: 0,
            port: 0,
            channel: 0,
            cls: 0,
            text_basis: 0,
            ty: 0,
            truncated: false,
            model_bug: false,
            len: 0,
            body: [0; MSG_MAX],
        }
    }
}

fn body_is_printable(b: &[u8]) -> bool {
    !b.is_empty()
        && b.iter()
            .all(|&c| (0x20..=0x7E).contains(&c) || matches!(c, b'\n' | b'\r' | b'\t' | 0))
}

impl OsmoMsg {
    /// The live body.
    #[must_use]
    pub fn body(&self) -> &[u8] {
        &self.body[..usize::from(self.len).min(MSG_MAX)]
    }

    /// The class: type 0xC0 → text \[C\]; else a type `cfg` declares text → text of its form; else a wholly printable
    /// body → text \[D\]; else binary.
    fn classify(&mut self, cfg: &OsmoConfig) {
        if self.len == 0 {
            self.cls = class::EMPTY;
            self.text_basis = text_basis::NONE;
            return;
        }
        self.ty = self.body[0];
        if self.ty == TYPE_ASCII {
            self.cls = class::TEXT;
            self.text_basis = text_basis::BY_TYPE;
        } else if let Some(form) = cfg.text_form(self.ty) {
            self.cls = class::TEXT;
            self.text_basis = match form {
                TextForm::CString => text_basis::BY_DECLARED,
                TextForm::Format => text_basis::BY_FORMAT,
            };
        } else if body_is_printable(self.body()) {
            self.cls = class::TEXT;
            self.text_basis = text_basis::BY_CONTENT;
        } else {
            self.cls = class::BINARY;
            self.text_basis = text_basis::NONE;
        }
    }

    /// The DR4T OSMO record's flags: the class, `0x80` a model bug, `0x40` truncated.
    #[must_use]
    pub const fn trace_flags(&self) -> u8 {
        self.cls | if self.model_bug { 0x80 } else { 0 } | if self.truncated { 0x40 } else { 0 }
    }

    /// The DR4T OSMO record's address: the port's, in the window `cfg` describes.
    #[must_use]
    pub const fn trace_addr(&self, cfg: &OsmoConfig) -> u32 {
        cfg.port_addr(self.port)
    }
}

/// The message's whole rendering, unbounded; a body byte is its Latin-1 char. The runner's line is the first
/// [`LINE_BUFFER`]` - 1` chars of it ([`line`](fn@line)).
///
/// # Errors
///
/// The writer's.
pub fn format(m: &OsmoMsg, out: &mut dyn fmt::Write) -> fmt::Result {
    write!(
        out,
        "{} ts={} port=0x{:02X} ch={}({})",
        if m.model_bug { "OSMO-MODEL-BUG" } else { "OSMO" },
        m.ts,
        m.port,
        channel_name(m.channel),
        m.channel
    )?;
    match m.cls {
        class::EMPTY => out.write_str(" empty")?,
        class::TEXT => {
            let declared = matches!(m.text_basis, text_basis::BY_DECLARED | text_basis::BY_FORMAT);
            let off = usize::from(m.text_basis == text_basis::BY_TYPE || declared);
            let body = m.body().get(off..).unwrap_or(&[]);
            // a declared type's text ends at its NUL; what follows is its tail (a format's arguments)
            let (text, rest) = match body.iter().position(|&c| c == 0) {
                Some(n) if declared => (body.get(..n).unwrap_or(&[]), body.get(n + 1..).unwrap_or(&[])),
                _ => (body, &[][..]),
            };
            out.write_str(" text \"")?;
            for &c in text {
                match c {
                    0 => {} // a NUL terminator is framing
                    b'\n' => out.write_str("\\n")?,
                    b'\r' => out.write_str("\\r")?,
                    b'\t' => out.write_str("\\t")?,
                    b'"' => out.write_str("\\\"")?,
                    b'\\' => out.write_str("\\\\")?,
                    _ => out.write_char(char::from(c))?,
                }
            }
            out.write_str("\"")?;
            if !rest.is_empty() {
                let word = if m.text_basis == text_basis::BY_FORMAT {
                    "args"
                } else {
                    "tail"
                };
                write!(out, " {word} len={} {}", rest.len(), HexUpper(rest))?;
            }
        }
        _ => {
            write!(out, " bin len={} {}", m.len, HexUpper(m.body()))?;
        }
    }
    if m.truncated {
        out.write_str(" [TRUNCATED]")?;
    }
    if m.model_bug {
        out.write_str("  ** the firmware is reporting OUR hardware model wrong **")?;
    }
    Ok(())
}

/// The runner's line for `m`: [`format`] cut to [`LINE_BUFFER`]` - 1` chars, what a 512-byte buffer holds with its
/// terminator.
#[must_use]
pub fn line(m: &OsmoMsg) -> String {
    let mut s = String::new();
    let _ = format(m, &mut s);
    if let Some((cut, _)) = s.char_indices().nth(LINE_BUFFER - 1) {
        s.truncate(cut);
    }
    s
}

/// One port's partial message.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct OsmoStream {
    /// The tick of the first byte.
    pub first_ts: u64,
    /// The pc of the first byte.
    pub first_pc: u32,
    /// The lr at the first byte.
    pub first_lr: u32,
    /// Bytes buffered.
    pub len: u16,
    /// Overflowed.
    pub truncated: bool,
    /// A message is open.
    pub open: bool,
    /// The bytes (stale past `len`; not saved).
    pub body: [u8; MSG_MAX],
}

impl Default for OsmoStream {
    fn default() -> Self {
        OsmoStream {
            first_ts: 0,
            first_pc: 0,
            first_lr: 0,
            len: 0,
            truncated: false,
            open: false,
            body: [0; MSG_MAX],
        }
    }
}

/// [`Osmo::bind`] refused: channel 0 or past the last, the command port, or a port the window does not have.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct BadBinding;

impl fmt::Display for BadBinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an OSMO binding names no channel, an unknown one, the command port, or a port past the window")
    }
}

impl core::error::Error for BadBinding {}

/// The OSMO sink.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Osmo {
    /// Wiring: the window and the tick ([`Osmo::config`]).
    cfg: OsmoConfig,
    /// Every port's partial message.
    pub stream: Box<[OsmoStream]>,
    /// The channel bound to each port.
    pub port_channel: Box<[u8]>,
    /// The last message's sequence number.
    pub seq: u32,
    /// Payload bytes accepted.
    pub n_bytes: u64,
    /// Messages closed and emitted.
    pub n_messages: u64,
    /// ABORT-channel messages.
    pub n_model_bugs: u64,
    /// Messages truncated.
    pub n_truncated: u64,
    /// Closes of a port with nothing buffered.
    pub n_close_empty: u64,
    /// Reads of the (write-only) window.
    pub n_reads: u64,
    /// Partial messages lost to a reset.
    pub n_dropped_on_reset: u64,
    /// Wiring: the runner prints each message's line (on stdout; `--quiet` prints nothing).
    pub print: bool,
    /// Not state: the last message closed, for its holder's trace record.
    last: Box<OsmoMsg>,
    /// Not state: `last` is new since its holder took it.
    has_last: bool,
}

/// The `osmo` section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf, registered when OSMO is on (`osmo` on the UPP node, a flat name its format keeps).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("osmo", STATE_VERSION);

impl Osmo {
    /// A new sink over the window `cfg` describes: empty, nothing bound; `print` as the run asks.
    #[must_use]
    pub fn new(cfg: OsmoConfig, print: bool) -> Osmo {
        let ports = usize::from(cfg.port_count());
        Osmo {
            cfg,
            stream: vec![OsmoStream::default(); ports].into_boxed_slice(),
            port_channel: vec![0; ports].into_boxed_slice(),
            seq: 0,
            n_bytes: 0,
            n_messages: 0,
            n_model_bugs: 0,
            n_truncated: 0,
            n_close_empty: 0,
            n_reads: 0,
            n_dropped_on_reset: 0,
            print,
            last: Box::default(),
            has_last: false,
        }
    }

    /// The window and the tick the sink was built on.
    #[must_use]
    pub const fn config(&self) -> OsmoConfig {
        self.cfg
    }

    /// `port` carries channel `ch`.
    ///
    /// # Errors
    ///
    /// [`BadBinding`] for channel 0 or past the last, the command port, or a port the window does not have.
    pub fn bind(&mut self, ch: u8, port: u8) -> Result<(), BadBinding> {
        if ch == channel::NONE || ch >= channel::COUNT || port == CMD_PORT {
            return Err(BadBinding);
        }
        *self.port_channel.get_mut(usize::from(port)).ok_or(BadBinding)? = ch;
        Ok(())
    }

    /// The first port bound to `ch`.
    #[must_use]
    pub fn port_of(&self, ch: u8) -> Option<u8> {
        self.port_channel.iter().position(|&c| c == ch).map(|p| p as u8)
    }

    /// One payload byte for `port` at tick `now`, from `pc`/`lr` (a port the window does not have takes none).
    pub fn put(&mut self, now: u64, pc: u32, lr: u32, port: u8, byte: u8) {
        let Some(s) = self.stream.get_mut(usize::from(port)) else {
            return;
        };
        if !s.open {
            s.open = true;
            s.len = 0;
            s.truncated = false;
            s.first_ts = now;
            s.first_pc = pc;
            s.first_lr = lr;
        }
        if usize::from(s.len) < MSG_MAX {
            s.body[usize::from(s.len)] = byte;
            s.len += 1;
        } else if !s.truncated {
            s.truncated = true;
            self.n_truncated = self.n_truncated.wrapping_add(1);
        }
        self.n_bytes = self.n_bytes.wrapping_add(1);
    }

    /// `size` bytes of `v` (1 to 4), MSB first \[D\]; any other size is ignored.
    pub fn put_wide(&mut self, now: u64, pc: u32, lr: u32, port: u8, v: u32, size: u8) {
        if size == 0 || size > 4 {
            return;
        }
        for i in 0..size {
            let shift = 8 * u32::from(size - 1 - i);
            self.put(now, pc, lr, port, (v >> shift) as u8);
        }
    }

    /// OSMOCMD ← `cmd` closes port `cmd`'s message and emits it (the line through `fx` when printing); a port with
    /// nothing open, or one the window does not have, is counted.
    pub fn command(&mut self, now: u64, cmd: u8, fx: &mut Effects) {
        let Some(s) = self.stream.get_mut(usize::from(cmd)).filter(|s| s.open) else {
            self.n_close_empty = self.n_close_empty.wrapping_add(1);
            return;
        };
        self.seq = self.seq.wrapping_add(1);
        let m = &mut *self.last;
        m.ts = s.first_ts;
        m.closed_ts = now;
        m.pc = s.first_pc;
        m.lr = s.first_lr;
        m.seq = self.seq;
        m.port = cmd;
        m.channel = self
            .port_channel
            .get(usize::from(cmd))
            .copied()
            .unwrap_or(channel::NONE);
        m.truncated = s.truncated;
        m.model_bug = m.channel == channel::ABORT;
        m.len = s.len;
        m.body = [0; MSG_MAX];
        let n = usize::from(s.len).min(MSG_MAX);
        m.body[..n].copy_from_slice(&s.body[..n]);
        m.ty = 0;
        m.classify(&self.cfg);
        s.open = false;
        s.len = 0;
        s.truncated = false;
        self.n_messages = self.n_messages.wrapping_add(1);
        if m.model_bug {
            self.n_model_bugs = self.n_model_bugs.wrapping_add(1);
        }
        self.has_last = true;
        if self.print {
            let l = line(m);
            fx.print(Stream::Stdout, format_args!("{l}"));
        }
    }

    /// The message the last close emitted, once. Its holder writes it as the DR4T OSMO record (tag OSMO, size 0, the
    /// length as value, the channel as `aux`) before the line.
    pub fn take_closed(&mut self) -> Option<&OsmoMsg> {
        if core::mem::replace(&mut self.has_last, false) {
            Some(&self.last)
        } else {
            None
        }
    }

    /// Drops every partial message, counted. The runner never calls it: OSMO is outside the SoC's reset.
    pub fn reset_state(&mut self) {
        for s in self.stream.iter_mut() {
            if s.open {
                self.n_dropped_on_reset = self.n_dropped_on_reset.wrapping_add(1);
                s.open = false;
                s.len = 0;
                s.truncated = false;
            }
        }
    }
}

impl Device for Osmo {
    const FIDELITY: Fidelity = Fidelity {
        device: "osmo",
        rung: Rung::L1,
        target: Rung::L1,
    };

    /// The window is write-only in every measured path; a read is counted and answers 0.
    fn read(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.n_reads = self.n_reads.wrapping_add(1);
        0
    }

    /// OSMOCMD closes (its low byte is the port), any other port appends.
    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        let port = self.cfg.port_of(a.off);
        let now = self.cfg.ticks(a.time);
        if port == CMD_PORT {
            self.command(now, v as u8, fx);
        } else {
            self.put_wide(now, a.origin.pc, a.origin.lr, port, v, a.size());
        }
    }

    /// The addressed port's buffered length.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        self.stream
            .get(usize::from(self.cfg.port_of(off)))
            .map(|s| u32::from(s.len))
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reset_state();
    }
}

/// The `osmo` section: per port its first-byte stamps, length, flags and live bytes only; the port-to-channel table;
/// the sequence number and the counters. The window is wiring, not state: a section's shape follows its port count
/// (256 on every board described).
impl Visit for Osmo {
    fn visit(&mut self, v: &mut dyn Visitor) {
        for st in self.stream.iter_mut() {
            if !v.ok() {
                break;
            }
            v.field("st->first_ts");
            v.u64(&mut st.first_ts);
            v.field("st->first_pc");
            v.u32(&mut st.first_pc);
            v.field("st->first_lr");
            v.u32(&mut st.first_lr);
            v.field("st->len");
            v.u16(&mut st.len);
            v.field("st->truncated");
            v.bool(&mut st.truncated);
            v.field("st->open");
            v.bool(&mut st.open);
            if usize::from(st.len) > MSG_MAX {
                let why = alloc::format!("an OSMO message of {} bytes", st.len);
                v.fail(ResultCode::ErrFormat, why);
                return;
            }
            v.field("st->body");
            v.bytes(&mut st.body[..usize::from(st.len)]);
            v.skip(Skip::Unused);
        }
        v.field("o->port_channel");
        v.bytes(&mut self.port_channel);
        v.skip(Skip::Wiring); // the window and `print`
        v.field("o->seq");
        v.u32(&mut self.seq);
        v.field("o->n_bytes");
        v.u64(&mut self.n_bytes);
        v.field("o->n_messages");
        v.u64(&mut self.n_messages);
        v.field("o->n_model_bugs");
        v.u64(&mut self.n_model_bugs);
        v.field("o->n_truncated");
        v.u64(&mut self.n_truncated);
        v.field("o->n_close_empty");
        v.u64(&mut self.n_close_empty);
        v.field("o->n_reads");
        v.u64(&mut self.n_reads);
        v.field("o->n_dropped_on_reset");
        v.u64(&mut self.n_dropped_on_reset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_cut_at_511_chars() {
        let mut m = OsmoMsg {
            len: 256,
            ..OsmoMsg::default()
        };
        m.body = [0xAA; MSG_MAX];
        m.classify(&OsmoConfig::new(0x0400_0000, 0x0001_0000, 256, 90).expect("a window"));
        assert_eq!(m.cls, class::BINARY);
        let full = {
            let mut s = String::new();
            format(&m, &mut s).unwrap();
            s
        };
        assert!(full.len() > 511);
        assert_eq!(line(&m).chars().count(), 511);
        assert!(full.starts_with(&line(&m)));
    }
}
