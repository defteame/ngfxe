// SPDX-License-Identifier: MPL-2.0

//! The control side's types: what [`PhoneIo`](super::PhoneIo)'s `&mut self` methods take and give besides an
//! [`Input`](super::Input), and the network's host-script events, which the assembly gives the world (never a node).
//! Plain data that names no chip.

use alloc::string::String;
use alloc::vec::Vec;

/// What a host port is, as a host drives it ([`HostPort`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum PortKind {
    /// A serial line with no flow control: the host puts bytes on the phone's receive line, a few ahead of its
    /// receiver, and takes whatever left its transmit pin (the FBUS cable, the air in front of an IrDA transceiver).
    Uart,
    /// A USB connector with a PC's port at the far end of its cable: the bytes are frames, the PC's requests one way and
    /// the bus's reports the other (`ngfxe-usb`'s `cable`). The phone takes every byte at once.
    Usb,
}

/// One of a node's host ports, where a host link plugs in (each board `LinkId` names one).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct HostPort {
    /// Its name on its node (`"fbus"`, `"ir"`).
    pub name: &'static str,
    /// What it is.
    pub kind: PortKind,
}

/// What an event of the network's host script does ([`HostEvent`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum HostKind {
    /// A short message for the phone.
    Sms,
    /// A call for the phone.
    Call,
    /// The far end clears the call.
    Hangup,
    /// The operator sends the phone its internet settings.
    Settings,
    /// The operator's push server sends the phone a service message.
    Service {
        /// The phone opens the page by itself; else it shows the text, and the page when its user asks for it.
        opens: bool,
    },
    /// The cell broadcasts a text on a topic.
    Broadcast {
        /// The topic.
        topic: u16,
    },
    /// The network has a text for a program in the phone that waits at a port.
    Port {
        /// The port.
        port: u16,
    },
    /// The network sends the phone a special text: a card, a tone, a logo, a picture message, a bookmark.
    Smart(crate::smart::Smart),
    /// The network has a flash text, which the phone shows as it comes.
    Flash,
    /// Somebody asks the network where the phone is.
    Position {
        /// What the phone does with its user.
        notice: crate::position::Notice,
    },
    /// The network's clock is set anew, and a phone in the network is told.
    Time {
        /// The time, in seconds after 2000-01-01 00:00 UTC.
        seconds: u64,
        /// The local time zone in quarter hours east of UTC, daylight saving included.
        zone_q: i8,
        /// The hours of daylight saving in it.
        dst: u8,
        /// Whether the phone is paged for it. Otherwise it is told at the end of the connection it has next.
        page: bool,
    },
}

/// An event of the network's host script (`--sms-in`, `--call-in`, `--hangup`, a session's command), done by the
/// world's network at the network pump's next point from step `at` on.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct HostEvent<'a> {
    /// The step from which it is due.
    pub at: u64,
    /// What.
    pub kind: HostKind,
    /// The sender's or caller's number, or the language of a broadcast.
    pub from: &'a str,
    /// The message's text, the settings format's name, a service message's page and, after a space, its text,
    /// or a special text's content.
    pub text: &'a str,
}

/// The RTC's backup domain (the `--rtc` file): the counter and the three registers the power chip keeps beside it,
/// saved with a kept phone's media.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct RtcBackup {
    /// The counter: days × 86,400 + the time of day.
    pub seconds: u64,
    /// The alarm's minutes.
    pub mar: u8,
    /// The alarm's hours.
    pub har: u8,
    /// The calibration.
    pub cal: u8,
}

/// What a camera sees: its built-in test card, or a picture the host supplied.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum CameraScene {
    /// The built-in test card (`pattern`).
    Pattern,
    /// A picture the host supplied, its pixels RGB888 row by row.
    Picture {
        /// Its name.
        name: String,
        /// Its width, pixels.
        width: u32,
        /// Its height, pixels.
        height: u32,
        /// Its pixels.
        rgb: Vec<u8>,
    },
}

impl CameraScene {
    /// Its name as the camera's report prints it.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            CameraScene::Pattern => "pattern",
            CameraScene::Picture { name, .. } => name,
        }
    }

    /// A picture, or `None` when `rgb` does not hold `width × height` pixels.
    #[must_use]
    pub fn picture(name: &str, width: u32, height: u32, rgb: Vec<u8>) -> Option<CameraScene> {
        (rgb.len() as u64 == u64::from(width) * u64::from(height) * 3).then(|| CameraScene::Picture {
            name: String::from(name),
            width,
            height,
            rgb,
        })
    }
}

/// A switch a node's run takes between steps ([`PhoneIo::set_switch`](super::PhoneIo::set_switch)): an instrument's,
/// or a debugging aid's that changes what the processor does.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Switch {
    /// A rewind ring is armed (`--rewind`): the node reports each failure the ring rewinds before (an assertion, an
    /// unplanned reset, an abort) as `Diag::Rewind`, in order among its lines.
    RewindTriggers(bool),
    /// \[debug\] `--swi-nop`: a software interrupt completes with nothing entered.
    SwiNop,
    /// \[debug\] `--abort-at STEP[:fetch]`: the bus refuses the processor's first data access (or, `fetch`, its first
    /// instruction fetch) at or after `step`.
    AbortAt {
        /// The step.
        step: u64,
        /// The fetch, not a data access.
        fetch: bool,
    },
    /// \[debug\] The audit's negative control (`ngfxe-bench --audit-control N`): the node reports its next device
    /// phase `late` steps later than it falls, which a sampled audit must find.
    DueLate(u64),
    /// Where the application engine's DSP meets an instruction whose effect its core does not know: on, the DSP leaves
    /// it out and the log says so (the apps); off, as built, the run stops in words.
    DspLeavesOut(bool),
    /// Where the modem's DSP is about to run an instruction in whose reserved bits a later core's manual has another (the
    /// delta register's `R2-LATER-FORMS`): on, it goes on with the instruction its own manual has and the log says so
    /// (the apps); off, as built, the run stops in words.
    DspReadsOn(bool),
    /// Where the phone's software stops itself at a failed assertion the node intercepts: on, the phone goes on into the
    /// software's own reset and boots again, as a real one does, a few times in a row at most (the apps); off, as built,
    /// the run halts there.
    Restarts(bool),
}

/// Which part of its report a node is asked for ([`PhoneIo::report`](super::PhoneIo::report)); the session places each
/// among its own lines.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum ReportAsk<'a> {
    /// At the build: what the node is built of (board, memory, processor, companion, display, camera).
    Built {
        /// The memory chip's identity triple, as printed.
        jedec: [u32; 3],
        /// The user's triple replaced the board's.
        jedec_given: bool,
        /// The camera's scene, by name.
        scene: &'a str,
    },
    /// At the build: the supply the run starts on.
    Supply,
    /// At the build: the SIM holder.
    Sim,
    /// At the build: what the microphone hears: the sound `file` names, or (`None`) the host's, live.
    Microphone {
        /// The sound's file, as given.
        file: Option<&'a str>,
    },
    /// At the build: the processor's blocks, watchdog, interrupt delivery and sleep clock's event, as built.
    Chipset,
    /// At the build: the trace window the firmware writes to, or its absence.
    TraceWindow,
    /// At the end: the outputs' report, then the sound's (the session first ticks the outputs and renders the sound to
    /// the end).
    Outputs,
    /// At the end: the supply at the end, the power history, the processor's aborts.
    Power,
    /// At the end: the run's counters (`steps` …), the watched pc, then each model's report in its fixed order and the
    /// probes' tables. The watchdog's kind and the interrupt delivery are reported as built.
    Run {
        /// The most rows a probe table shows.
        top: u32,
    },
    /// At the end: the boot guard's folds.
    Folds,
    /// At the end, last, when asked for: the coverage table (what the run touched that nothing models) as section
    /// `coverage`, the report as its lines and every row as value `rows` (for `--coverage-out`).
    Coverage,
}

/// A value a report section shows a structured renderer, beside its lines.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum ReportValue {
    /// A count or unsigned quantity.
    U64(u64),
    /// A flag.
    Bool(bool),
    /// Text.
    Text(String),
}

/// One section of a node's report.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct ReportSection {
    /// Its name, the section's first word (`steps`, `outputs`, …).
    pub name: &'static str,
    /// Its lines in order, without newlines.
    pub lines: Vec<String>,
    /// Its named values, for a structured renderer.
    pub values: Vec<(String, ReportValue)>,
}

impl ReportSection {
    /// A section of `lines` with no values.
    #[must_use]
    pub fn of(name: &'static str, lines: Vec<String>) -> ReportSection {
        ReportSection {
            name,
            lines,
            values: Vec::new(),
        }
    }
}
