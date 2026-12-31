// SPDX-License-Identifier: MPL-2.0

//! `ngfxe run`'s spelling of the session options: a clap derive, the only source of its flags' names, values, groups
//! and help, which [`reference()`] and [`takes_value`] read ([`run_command`]). Values go through [`crate::values`]
//! with clap's conventions: `--flag=value`, a repeated list flag appends in order, a repeated single flag overrides,
//! and an error names the option and the reason (exit 2, `ngfxe_host::exit`). An unknown flag is clap's unexpected
//! argument.
//!
//! [`SessionArgs`] holds the session options alone, to be flattened into a command ([`RunArgs`] for `ngfxe run`).
//! `--board list` is refused with a pointer to `ngfxe board list`.
//!
//! Options the session judges after reading the image are checked here too where no board is needed (`--sim`,
//! `--battery`'s number, `--fold-at`, `--expect-flash-sha256`, the host links' addresses, the grammar of `--keys` and
//! `--adc`), so a mistake is named before anything is read; the session judges them again against the board.

use std::ffi::OsString;
use std::fmt;

use clap::{Args, CommandFactory, FromArgMatches, Parser};
use ngfxe_emu_proto::common::{HostPath, KeyId};
use ngfxe_emu_proto::options::{
    FbusScript, Fitted, ImageSource, JedecId, MicOptions, NET_HOST_MAX, NetOptions, ProbeOptions, REWIND_SLOTS_DEFAULT,
    SessionOptions, Watchdog,
};
use ngfxe_emu_spec::dsp::DspRequest;
use ngfxe_emu_spec::spec::{self, AdcLimits, KeyKind};

use crate::values::{self, HostKind};

/// Why `ngfxe run`'s arguments were refused.
#[derive(Debug)]
pub enum NativeError {
    /// clap's own refusal (an unknown flag, a missing value, `--help`, `--version`): print it as clap does.
    Clap(clap::Error),
    /// A value its option does not take.
    Value {
        /// The option.
        flag: &'static str,
        /// The value.
        value: String,
        /// Why.
        reason: String,
    },
    /// A value `ngfxe run` does not take, and what to use instead (`--board list`).
    Refused {
        /// The option.
        flag: &'static str,
        /// What instead.
        why: String,
    },
}

impl fmt::Display for NativeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NativeError::Clap(e) => write!(f, "{e}"),
            NativeError::Value { flag, value, reason } => {
                write!(f, "error: invalid value '{value}' for '{flag}': {reason}")
            }
            NativeError::Refused { flag, why } => write!(f, "error: {flag}: {why}"),
        }
    }
}

impl std::error::Error for NativeError {}

fn bad(flag: &'static str, value: &str, reason: impl Into<String>) -> NativeError {
    NativeError::Value {
        flag,
        value: String::from(value),
        reason: reason.into(),
    }
}

/// Refuses the relay unless the internet goes through this computer on a GPRS cell, and the streaming server and the
/// mail and Sync services unless the operator's internet is on a GPRS cell. Out of line, after the options are built:
/// their builder's frame is at the stack-size lint's limit.
#[inline(never)]
fn relay_needs(c: &ngfxe_emu_proto::options::CellOptions) -> Result<(), NativeError> {
    if c.relay && !c.relay_possible() {
        return Err(bad(
            "--net",
            "relay=on",
            "the relay needs the internet through this computer on a GPRS cell: --net gprs=1,internet=host,relay=on",
        ));
    }
    if c.stream && !c.stream_possible() {
        return Err(bad(
            "--net",
            "stream=on",
            "the streaming server needs the operator's internet on a GPRS cell: --net gprs=1,internet=operator,stream=on",
        ));
    }
    if c.mail && !c.mail_possible() {
        return Err(bad(
            "--net",
            "mail=on",
            "the mail service needs the operator's internet on a GPRS cell: --net gprs=1,internet=operator,mail=on",
        ));
    }
    if c.sync && !c.mail_possible() {
        return Err(bad(
            "--net",
            "sync=on",
            "the Sync service needs the operator's internet on a GPRS cell: --net gprs=1,internet=operator,sync=on",
        ));
    }
    Ok(())
}

// clap value parsers: the value grammars, with the reason a person needs

fn p_steps(s: &str) -> Result<u64, String> {
    values::step_count(s).ok_or_else(|| String::from("want a step count: 421080000, 250M, 1.5G, 40K"))
}

fn p_count(s: &str) -> Result<u64, String> {
    values::count(s).ok_or_else(|| String::from("want a count: 1000, 40K, 1.5M"))
}

fn p_nonzero(s: &str) -> Result<u64, String> {
    p_count(s).and_then(|n| {
        if n == 0 {
            Err(String::from("want a count above 0"))
        } else {
            Ok(n)
        }
    })
}

fn p_u32(s: &str) -> Result<u32, String> {
    p_count(s).and_then(|n| u32::try_from(n).map_err(|_| String::from("want a count up to 4,294,967,295")))
}

fn p_u16(s: &str) -> Result<u32, String> {
    p_count(s).and_then(|n| {
        if n <= 0xFFFF {
            Ok(n as u32)
        } else {
            Err(String::from("want a count up to 65,535"))
        }
    })
}

fn p_poll_k(s: &str) -> Result<u32, String> {
    p_u32(s).and_then(|n| {
        if n == 0 {
            Err(String::from("want a threshold above 0"))
        } else {
            Ok(n)
        }
    })
}

fn p_address(s: &str) -> Result<u32, String> {
    values::address(s).ok_or_else(|| String::from("want a 32-bit value (e.g. 0x01A00000)"))
}

fn p_flash_id(s: &str) -> Result<JedecId, String> {
    values::flash_id(s).ok_or_else(|| String::from("want mfr:dev:ext in hex, e.g. 0089:8876:0001"))
}

fn p_power_hold(s: &str) -> Result<u64, String> {
    ngfxe_emu_spec::count::parse_count_all(s).ok_or_else(|| String::from("want a step count (K/M/G)"))
}

fn p_dsp(s: &str) -> Result<DspRequest, String> {
    DspRequest::parse(s).ok_or_else(|| String::from(DspRequest::WANT))
}

/// The session options as `ngfxe run` spells them.
#[derive(Args, Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionArgs {
    // ---- image and machine
    /// A whole flash image, exactly the board's NOR size
    #[arg(long, value_name = "IMAGE", help_heading = "Image and machine")]
    pub flash: Option<String>,
    /// Erase the image's PPM window (its header's +0x8C on the flash image, else 0x01800000; 2 MiB) and lay this
    /// window image there ("PPM\0" or "PPMV")
    #[arg(long, value_name = "PATH", help_heading = "Image and machine")]
    pub ppm: Option<String>,
    /// A flat PMM image laid on the flash image at --pmm-base
    #[arg(long, value_name = "PATH", help_heading = "Image and machine")]
    pub pmm: Option<String>,
    /// Where --pmm is laid (default 0x01A00000; `ngfxe-fw pm import` prints a flat PMM's base)
    #[arg(long, value_name = "ADDR", value_parser = p_address, help_heading = "Image and machine")]
    pub pmm_base: Option<u32>,
    /// Save the whole flash image, with every program and erase, when the run ends
    #[arg(long, value_name = "PATH", help_heading = "Image and machine")]
    pub nor_out: Option<String>,
    /// The board revision (default: the image's pairing; `ngfxe board list` shows them)
    #[arg(long, value_name = "ID", help_heading = "Image and machine")]
    pub board: Option<String>,
    /// The JEDEC triple the NOR answers, e.g. 0089:8876:0001
    #[arg(long, value_name = "M:D:E", value_parser = p_flash_id, help_heading = "Image and machine")]
    pub flash_id: Option<JedecId>,
    /// The panel on the UIF 9-bit link (default: the board's first)
    #[arg(long, value_name = "PANEL|none", help_heading = "Image and machine")]
    pub lcd: Option<String>,
    /// An accessory fitted when the phone is made, e.g. cover=fun-shell (the 3220's Fun Shell) or pop-port=car-kit;
    /// pop-port=empty leaves the Pop-Port's accessory line free for --plug (repeatable)
    #[arg(long, value_name = "CONNECTOR=ACCESSORY", help_heading = "Image and machine")]
    pub fit: Vec<String>,
    /// (debug) Program and erase the NOR in zero time
    #[arg(long, help_heading = "Image and machine")]
    pub nor_instant: bool,
    /// The landmark set (TOML) for ASSERT/RESET reports
    #[arg(long, value_name = "FILE", help_heading = "Image and machine")]
    pub signatures: Option<String>,
    /// Leave the OSMO trace window unmapped
    #[arg(long, help_heading = "Image and machine")]
    pub no_osmo: bool,
    /// The flash check: require this SHA-256 of the guest's view of the MCU span at reset
    #[arg(long, value_name = "HEX", help_heading = "Image and machine")]
    pub expect_flash_sha256: Option<String>,
    /// Hold the power key from power-on for STEPS (0: not held; default: the phone's own time, one second on most)
    #[arg(long, value_name = "STEPS", value_parser = p_power_hold, help_heading = "Image and machine")]
    pub power_hold: Option<u64>,
    /// lle, hle, null, replay:FILE or shadow for every DSP slot, or SLOT=IMPL[,SLOT=IMPL...] per slot (NODE.AGENT,
    /// e.g. upp.dsp): lle runs the DSP's own code, hle the stand-in (on a program it admits), null nothing. Default:
    /// lle, unless the build's facts name another
    #[arg(long, value_name = "IMPL", value_parser = p_dsp, help_heading = "Image and machine")]
    pub dsp: Option<DspRequest>,

    // ---- run
    /// Steps to run (250M, 1.5G, 40K)
    #[arg(long, value_name = "N", value_parser = p_steps, help_heading = "Run")]
    pub steps: Option<u64>,
    /// (host) Report the host's speed every N steps and for the run
    #[arg(long, value_name = "N", value_parser = p_nonzero, help_heading = "Run")]
    pub speed_every: Option<u64>,
    /// Suppress the chatter and the reports
    #[arg(long, help_heading = "Run")]
    pub quiet: bool,
    /// No host sound
    #[arg(long, help_heading = "Run")]
    pub mute: bool,

    // ---- the user and the world
    /// Press keys at step counts (the board's key names; a hold of 3M unless one is given)
    #[arg(long, value_name = "STEP:KEY[:HOLD],...", help_heading = "The user and the world")]
    pub keys: Option<String>,
    /// A scripted user (a .scn file)
    #[arg(long, value_name = "FILE", help_heading = "The user and the world")]
    pub scenario: Option<String>,
    /// Save each checkpoint's screen there as NAME.png
    #[arg(long, value_name = "DIR", help_heading = "The user and the world")]
    pub scenario_shots: Option<String>,
    /// A text message for the phone at STEP (repeatable)
    #[arg(long, value_name = "STEP:FROM:TEXT", help_heading = "The user and the world")]
    pub sms_in: Vec<String>,
    /// A call for the phone at STEP (repeatable)
    #[arg(long, value_name = "STEP:FROM", help_heading = "The user and the world")]
    pub call_in: Vec<String>,
    /// The far end clears the call at STEP; of two calls the one with NUMBER, if given (repeatable)
    #[arg(long, value_name = "STEP[:NUMBER]", help_heading = "The user and the world")]
    pub hangup: Vec<String>,
    /// Somebody asks at STEP where the phone is: a number or a name, FROM. NOTICE says what the phone does: ask (it asks
    /// its user, no answer refuses), ask-else-yes (no answer allows) or tell (it only tells). Repeatable; needs --net
    /// services=on
    #[arg(long, value_name = "STEP:NOTICE:FROM", help_heading = "The user and the world")]
    pub position_in: Vec<String>,
    /// The network's clock is set at STEP to CLOCK, seconds since 1970, in ZONE (+HH:MM or -HH:MM) with DST hours of
    /// daylight saving (0, 1 or 2), UTC unless given. A phone in the network is paged and told, or, with wait, told at the
    /// end of the connection it has next. Repeatable
    #[arg(
        long,
        value_name = "STEP:CLOCK[,ZONE[,DST[,wait]]]",
        help_heading = "The user and the world"
    )]
    pub time_in: Vec<String>,
    /// The operator sends the phone its internet settings at STEP, in FORMAT if given (ota, oma, oma-netwpin,
    /// oma-userpin; cp-netwpin, cp-userpin: client provisioning; cp-mms, ota-mms: the multimedia message settings;
    /// internet, mms, ptt, all: those settings in the phone's form); repeatable; needs --net internet=
    #[arg(long, value_name = "STEP[:FORMAT]", help_heading = "The user and the world")]
    pub settings_in: Vec<String>,
    /// The operator sends the phone a service message at STEP: show, the phone shows TEXT and opens the page URL when
    /// its user asks for it, or open, it opens the page by itself; repeatable; needs --net internet= and switches
    /// push=on
    #[arg(
        long,
        value_name = "STEP:show|open:URL[ TEXT]",
        help_heading = "The user and the world"
    )]
    pub service_in: Vec<String>,
    /// The cell broadcasts TEXT on TOPIC (0 to 999) from STEP on, in LANGUAGE (two letters, as en) if given; a new text
    /// on a topic takes the old one's place; repeatable; switches broadcast=on
    #[arg(
        long,
        value_name = "STEP:TOPIC[/LANGUAGE]:TEXT",
        help_heading = "The user and the world"
    )]
    pub broadcast_in: Vec<String>,
    /// A text message at STEP for a program in the phone that waits at PORT (1 to 65535), as a Java program does at
    /// sms://:PORT; repeatable; switches push=on
    #[arg(long, value_name = "STEP:FROM:PORT:TEXT", help_heading = "The user and the world")]
    pub port_in: Vec<String>,
    /// A special text for the phone at STEP, on the port its KIND has: card, a vCard; entry, a vCalendar; tone, a melody
    /// in RTTTL; logo (the operator's) or group-logo, 72 x 14 dots as 252 hexadecimal digits; picture, 72 x 28 dots as
    /// 504 digits and, after a space, a text; bookmark, a page's address, a space and its name; repeatable; switches
    /// push=on
    #[arg(long, value_name = "STEP:FROM:KIND:CONTENT", help_heading = "The user and the world")]
    pub smart_in: Vec<String>,
    /// A flash text for the phone at STEP: it shows the text as it comes and does not keep it by itself; repeatable;
    /// switches push=on
    #[arg(long, value_name = "STEP:FROM:TEXT", help_heading = "The user and the world")]
    pub flash_in: Vec<String>,
    /// The virtual cell: off, or KEY=VAL,... (arfcn bsic plmn lac ci rxlev name short answer gprs rac; internet=off,
    /// operator or host: the phone's internet through the emulated operator, its own network alone or what this
    /// computer fetches; content=adapted or served: the operator's gateway adapts a page for the phone (HTML rebuilt,
    /// long pages split, pictures converted) or hands it over as served; poc=on or off: the operator's push-to-talk
    /// service, with its internet; relay=on or off: a phone's own connections (a Java app's socket:// and datagram://,
    /// an https:// site) to the internet through this computer, with gprs=1 and internet=host -- the public internet
    /// only, never mail; stream=on or off: the operator's streaming server (rtsp://operator), its own clip only, with
    /// gprs=1 and the internet; mail=on or off: the operator's mail service (mail.operator by SMTP, POP3 and IMAP4),
    /// one mailbox inside the emulated network, with gprs=1 and the internet; sync=on or off: the operator's Sync
    /// service (sync.operator, SyncML) for the phone's contacts, calendar and tasks, with the same; settings=on
    /// or off: with the internet, the operator sends its settings by itself after the phone first registers, or only
    /// when asked; services=on or off: call divert, call waiting with a second call, call barring, delivery reports and
    /// service codes such as *100#; push=on or off: with the internet, the operator's service messages (--service-in),
    /// texts for a program's port (--port-in), special texts (--smart-in) and flash texts (--flash-in); broadcast=on or
    /// off: cell broadcast (--broadcast-in), whose texts every phone in the cell receives; time=on or off: the network
    /// sends its time after each registration, from clock=SECONDS since 1970 (2026-01-01 00:00 UTC by default) in
    /// zone=+HH:MM or -HH:MM with dst=0, 1 or 2 hours of daylight saving; for --dsp lle's burst-level network ber seed
    /// speech codec cs slots); repeatable
    #[arg(long, value_name = "SPEC", help_heading = "The user and the world")]
    pub net: Vec<String>,
    /// The SIM: mini, none, pin:NNNN, full or full:NNNN (the card the apps give a phone: its PIN, PIN2 and fixed
    /// dialling work)
    #[arg(long, value_name = "SPEC", help_heading = "The user and the world")]
    pub sim: Option<String>,
    /// The board's pack as a Li-ion cell PCT % full
    #[arg(long, value_name = "PCT", help_heading = "The user and the world")]
    pub battery: Option<String>,
    /// UEM ADC readings over the board's defaults: CH=VAL,...
    #[arg(long, value_name = "CH=VAL,...", help_heading = "The user and the world")]
    pub adc: Option<String>,
    /// What the camera sees: pattern, none, live (the host's camera, frames pushed by a frontend), or a
    /// PNG/JPEG/BMP/PPM file
    #[arg(long, value_name = "SPEC", help_heading = "The user and the world")]
    pub camera: Option<String>,
    /// What the microphone hears: a mono 16-bit PCM WAV, live (the host's microphone, pushed by a frontend), or none
    /// (silence). Default: the built-in sample, the project's "Test phrase" (a phrase of plain tones), from the
    /// phone's first listening
    #[arg(long, value_name = "FILE.wav|live|none", help_heading = "The user and the world")]
    pub mic: Option<String>,
    /// The RTC's backup cell, kept between runs
    #[arg(long, value_name = "FILE", help_heading = "The user and the world")]
    pub rtc: Option<String>,

    // ---- cable and air
    /// STEP:TYPE:HEX: a scripted FBUS message to the phone (repeatable)
    #[arg(long, value_name = "STEP:TYPE:HEX", help_heading = "Cable and air")]
    pub fbus_send: Vec<String>,
    /// Stop GRACE steps after the phone sends TYPE with msg id MSG
    #[arg(long, value_name = "TYPE:MSG[:GRACE]", help_heading = "Cable and air")]
    pub fbus_until: Option<String>,
    /// Attach the scripted FBUS cable with nothing to send
    #[arg(long, help_heading = "Cable and air")]
    pub fbus_log: bool,
    /// List the FileManager tree from object ID by PN_FILE 0x14
    #[arg(long, value_name = "STEP[:ID]", help_heading = "Cable and air")]
    pub fbus_walk: Option<String>,
    /// The FBUS cable to a host tool over TCP
    #[arg(
        long,
        value_name = "[ADDR:]PORT",
        conflicts_with_all = ["fbus_send", "fbus_until", "fbus_log", "fbus_walk"],
        help_heading = "Cable and air"
    )]
    pub fbus_tcp: Option<String>,
    /// The IrDA air to a host peer over TCP
    #[arg(long, value_name = "[ADDR:]PORT", help_heading = "Cable and air")]
    pub ir_tcp: Option<String>,
    /// Decode the FBUS and IrLAP frames crossing the TCP links
    #[arg(long, help_heading = "Cable and air")]
    pub link_log: bool,

    // ---- outputs
    /// The visible screen as a PNG when the run ends
    #[arg(long, value_name = "PNG", help_heading = "Outputs")]
    pub screenshot: Option<String>,
    /// Also PNG-STEP.png every N steps when the screen changed
    #[arg(long, value_name = "N", value_parser = p_steps, help_heading = "Outputs")]
    pub shot_every: Option<u64>,
    /// The screenshots' pixel scale (default 3)
    #[arg(long, value_name = "N", value_parser = p_u16, help_heading = "Outputs")]
    pub shot_scale: Option<u32>,
    /// The phone's sound: mono 16-bit at 16 kHz, in guest time
    #[arg(long, value_name = "FILE.wav", help_heading = "Outputs")]
    pub audio_out: Option<String>,

    // ---- state
    /// Snapshots during the run: steps or events at or after a step, comma-separated (repeatable)
    #[arg(long, value_name = "WHEN,...", requires = "snapshot_out", help_heading = "State")]
    pub snapshot_at: Vec<String>,
    /// The whole machine when the run ends (and the --snapshot-at files' name)
    #[arg(long, value_name = "FILE", help_heading = "State")]
    pub snapshot_out: Option<String>,
    /// Restore the machine, then run --steps more
    #[arg(long, value_name = "FILE", help_heading = "State")]
    pub snapshot_in: Option<String>,
    /// Keep the machine every N steps, the last K (default 8)
    #[arg(long, value_name = "N[:K]", help_heading = "State")]
    pub rewind: Vec<String>,
    /// Where a failure writes the ring's oldest capture (default rewind.snap)
    #[arg(long, value_name = "FILE", help_heading = "State")]
    pub rewind_out: Option<String>,

    // ---- instruments
    /// The DR4T MMIO/memory trace
    #[arg(long, value_name = "FILE", help_heading = "Instruments")]
    pub trace: Option<String>,
    /// The LST1 lockstep trace
    #[arg(long, value_name = "FILE", help_heading = "Instruments")]
    pub lstrace: Option<String>,
    /// Open the lockstep trace at step N
    #[arg(long, value_name = "N", value_parser = p_count, help_heading = "Instruments")]
    pub lstrace_from: Option<u64>,
    /// Close the lockstep trace after N steps
    #[arg(long, value_name = "N", value_parser = p_count, help_heading = "Instruments")]
    pub lstrace_steps: Option<u64>,
    /// Boot-guard folds of {pc, r0..r15, cpsr} at these steps
    #[arg(long, value_name = "N[,N...]", help_heading = "Instruments")]
    pub fold_at: Option<String>,
    /// Registers at the first --watch-max hits of each pc (repeatable)
    #[arg(long, value_name = "PC[,PC...]", help_heading = "Instruments")]
    pub watch: Vec<String>,
    /// Hits printed per watched pc (default 8)
    #[arg(long, value_name = "N", value_parser = p_u32, help_heading = "Instruments")]
    pub watch_max: Option<u32>,
    /// The register file the first time PC executes
    #[arg(long, value_name = "PC", value_parser = p_address, help_heading = "Instruments")]
    pub watch_pc: Option<u32>,
    /// The executed-pc histogram in 16-byte buckets
    #[arg(long, help_heading = "Instruments")]
    pub pc_hist: bool,
    /// The histogram of MMIO accesses by (block, offset, direction)
    #[arg(long, help_heading = "Instruments")]
    pub mmio_hist: bool,
    /// Report what the run touched that nothing models, block by block (a report, not part of the run's identity)
    #[arg(long, help_heading = "Instruments")]
    pub coverage: bool,
    /// Write the --coverage table's rows to FILE, tab-separated (a report, not part of the run's identity)
    #[arg(long, value_name = "FILE", help_heading = "Instruments")]
    pub coverage_out: Option<String>,
    /// Print every MMIO access in these windows: A..B, A+LEN or A (repeatable)
    #[arg(long, value_name = "WINDOWS", help_heading = "Instruments")]
    pub mmio_log: Vec<String>,
    /// Stop printing after N lines (default 4000)
    #[arg(long, value_name = "N", value_parser = p_count, help_heading = "Instruments")]
    pub mmio_log_max: Option<u64>,
    /// Print UEM register accesses: all, or registers and ranges (repeatable)
    #[arg(long, value_name = "REGS", help_heading = "Instruments")]
    pub uem_log: Vec<String>,
    /// Rows per probe table (default 40)
    #[arg(long, value_name = "N", value_parser = p_u16, help_heading = "Instruments")]
    pub report_top: Option<u32>,
    /// Every SWI and what it returned
    #[arg(long, help_heading = "Instruments")]
    pub swi_log: bool,
    /// The MDI dialogue and the cell's protocol
    #[arg(long, help_heading = "Instruments")]
    pub dsp_log: bool,
    /// The poll detector's threshold (default 1000)
    #[arg(long, value_name = "K", value_parser = p_poll_k, help_heading = "Instruments")]
    pub poll_k: Option<u32>,

    // ---- machine
    /// A starved UEM watchdog powers the phone off (the default)
    #[arg(long, overrides_with = "wdt_permissive", help_heading = "Machine")]
    pub wdt_strict: bool,
    /// (debug) Count and re-arm a watchdog starvation instead
    #[arg(long, overrides_with = "wdt_strict", help_heading = "Machine")]
    pub wdt_permissive: bool,
    /// Do not deliver CTSI IRQ/FIQ to the CPU
    #[arg(long, overrides_with = "irq_deliver", help_heading = "Machine")]
    pub no_irq_deliver: bool,
    /// Deliver CTSI IRQ/FIQ to the CPU (the default)
    #[arg(long, overrides_with = "no_irq_deliver", help_heading = "Machine")]
    pub irq_deliver: bool,
    /// (debug) The bus refuses the first CPU data access (or fetch) at or after STEP
    #[arg(long, value_name = "STEP[:fetch]", help_heading = "Machine")]
    pub abort_at: Option<String>,
    /// (debug) An SWI completes with nothing entered
    #[arg(long, help_heading = "Machine")]
    pub swi_nop: bool,
    /// Only the documented boot-ROM stubs
    #[arg(long, help_heading = "Machine")]
    pub bootrom_legacy: bool,
}

/// `ngfxe run IMAGE [options]`: the session options and the image.
#[derive(Args, Clone, Debug, Default, PartialEq, Eq)]
pub struct RunArgs {
    /// The image: a decrypted MCU image or a whole flash image
    #[arg(value_name = "IMAGE", required_unless_present = "flash", conflicts_with = "flash")]
    pub image: Option<String>,
    /// The session options.
    #[command(flatten)]
    pub session: SessionArgs,
}

/// No flags of a frontend's own: [`parse_run`]'s [`parse_run_edge`].
#[derive(Args, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoFlags {}

/// Reads `ngfxe run`'s arguments (the program's name first, as clap takes them) into options.
///
/// # Errors
/// [`NativeError`]: clap's refusal (and `--help`, and a flag it does not know) or a value its option does not take.
pub fn parse_run(args: impl IntoIterator<Item = impl Into<OsString> + Clone>) -> Result<SessionOptions, NativeError> {
    parse_run_edge::<NoFlags>(args).map(|(o, _, _)| o)
}

/// `ngfxe run`'s clap command (the session's flags and the image), which its help, [`reference()`] and
/// [`takes_value`] read.
#[must_use]
pub fn run_command() -> clap::Command {
    RunWith::<NoFlags>::command()
}

/// Whether `ngfxe run`'s flag `long` (`--steps`) takes a value: `None` for a flag it does not know.
#[must_use]
pub fn takes_value(long: &str) -> Option<bool> {
    let name = long.strip_prefix("--")?;
    run_command()
        .get_arguments()
        .find(|a| a.get_long() == Some(name))
        .map(|a| a.get_action().takes_values())
}

/// `ngfxe run`'s option reference in Markdown, read from [`run_command`]: a table per help heading, in help order,
/// with each flag's spelling, its value's name and its help. Hidden flags are left out.
#[must_use]
pub fn reference() -> String {
    let cmd = run_command();
    let mut headings: Vec<Option<&str>> = Vec::new();
    for a in cmd.get_arguments() {
        if a.is_positional() || a.is_hide_set() || a.get_long().is_none() {
            continue;
        }
        if !headings.contains(&a.get_help_heading()) {
            headings.push(a.get_help_heading());
        }
    }
    let mut out = String::new();
    for h in headings {
        out.push_str(&format!(
            "## {}\n\n| Flag | What it does |\n|---|---|\n",
            h.unwrap_or("Options")
        ));
        for a in cmd.get_arguments() {
            let Some(long) = a.get_long() else {
                continue;
            };
            if a.is_positional() || a.is_hide_set() || a.get_help_heading() != h {
                continue;
            }
            let value = if a.get_action().takes_values() {
                let names: Vec<String> = a
                    .get_value_names()
                    .unwrap_or_default()
                    .iter()
                    .map(ToString::to_string)
                    .collect();
                let name = if names.is_empty() {
                    String::from("VALUE")
                } else {
                    names.join(" ")
                };
                // a cell's `|` escaped, in a code span too (`--lcd PANEL|none`)
                format!(" {}", name.replace('|', "\\|"))
            } else {
                String::new()
            };
            let help = a
                .get_help()
                .map(ToString::to_string)
                .unwrap_or_default()
                .replace('|', "\\|");
            out.push_str(&format!("| `--{long}{value}` | {help} |\n"));
        }
        out.push('\n');
    }
    out
}

/// `ngfxe run` with a frontend's own flags beside the session's (`ngfxe`'s `--json`, `--replay` …): one parser, one
/// help text, the flags of both.
#[derive(Parser, Debug)]
#[command(name = "ngfxe run", about = "Run a phone headless", args_override_self = true)]
struct RunWith<E: Args> {
    #[command(flatten)]
    run: RunArgs,
    #[command(flatten)]
    extra: E,
}

/// [`parse_run`] with a frontend's own flags `E` beside the session's: the options, `E` as given, and the `--dsp`
/// request (nothing, one implementation for every DSP slot, already in the options' `machine.dsp`, or one per slot).
/// A frontend that knows the image resolves nothing and a per-slot request against its board before it opens the
/// session (`ngfxe_emu_session::dsp::at_the_edge`); until then the options carry the stand-in.
///
/// # Errors
/// [`NativeError`], as [`parse_run`].
pub fn parse_run_edge<E: Args + FromArgMatches>(
    args: impl IntoIterator<Item = impl Into<OsString> + Clone>,
) -> Result<(SessionOptions, E, DspRequest), NativeError> {
    let cmd = RunWith::<E>::command();
    let m = cmd.try_get_matches_from(args).map_err(NativeError::Clap)?;
    let w = RunWith::<E>::from_arg_matches(&m).map_err(NativeError::Clap)?;
    let order = host_order(&m);
    let dsp = w.run.session.dsp.clone().unwrap_or_default();
    Ok((w.run.into_options_ordered(&order)?, w.extra, dsp))
}

/// Where each `--sms-in`, `--call-in`, `--hangup`, `--settings-in`, `--service-in`, `--broadcast-in`, `--port-in`,
/// `--smart-in`, `--flash-in`, `--position-in` and `--time-in` stood on the command line: the network fires equal steps
/// in the order given, across the eleven flags.
fn host_order(m: &clap::ArgMatches) -> Vec<(usize, HostKind, usize)> {
    let mut v = Vec::new();
    for (id, kind) in [
        ("sms_in", HostKind::Sms),
        ("call_in", HostKind::Call),
        ("hangup", HostKind::Hangup),
        ("settings_in", HostKind::Settings),
        ("service_in", HostKind::Service),
        ("broadcast_in", HostKind::Broadcast),
        ("port_in", HostKind::Port),
        ("smart_in", HostKind::Smart),
        ("flash_in", HostKind::Flash),
        ("position_in", HostKind::Position),
        ("time_in", HostKind::Time),
    ] {
        if let Some(ix) = m.indices_of(id) {
            v.extend(ix.enumerate().map(|(n, at)| (at, kind, n)));
        }
    }
    v.sort_by_key(|&(at, _, _)| at);
    v
}

impl RunArgs {
    fn into_options_ordered(self, order: &[(usize, HostKind, usize)]) -> Result<SessionOptions, NativeError> {
        let mut o = self.session.into_options_ordered(order)?;
        relay_needs(&o.net.cell)?;
        if let Some(i) = self.image {
            o.media.image = Some(ImageSource::Firmware(HostPath(i)));
        }
        Ok(o)
    }
}

impl SessionArgs {
    fn into_options_ordered(self, order: &[(usize, HostKind, usize)]) -> Result<SessionOptions, NativeError> {
        // the options on the heap, off the frame (the stack-size lint's 16 KiB)
        let mut o = Box::<SessionOptions>::default();
        let a = self;
        // image and machine
        o.media.image = a.flash.map(|f| ImageSource::Flash(HostPath(f)));
        o.media.ppm = a.ppm.map(HostPath);
        o.media.pmm = a.pmm.map(HostPath);
        if let Some(b) = a.pmm_base {
            o.media.pmm_base = b;
        }
        o.media.nor_out = a.nor_out.map(HostPath);
        if let Some(b) = a.board {
            if b == "list" {
                return Err(NativeError::Refused {
                    flag: "--board",
                    why: String::from("use `ngfxe board list` to list the boards"),
                });
            }
            o.board.id = Some(b);
        }
        o.board.flash_id = a.flash_id;
        o.board.lcd = a.lcd;
        o.board.fitted = fitted(&a.fit)?;
        o.machine.nor_instant = a.nor_instant;
        o.instruments.signatures = a.signatures.map(HostPath);
        o.machine.osmo = !a.no_osmo;
        if let Some(h) = &a.expect_flash_sha256 {
            spec::expect_sha256(h).map_err(|_| bad("--expect-flash-sha256", h, "want 64 hex digits"))?;
        }
        o.media.expect_sha256 = a.expect_flash_sha256;
        o.machine.power_hold = a.power_hold.filter(|&h| h != u64::MAX);
        // one implementation for every slot stands as given; nothing, or a choice per slot, is resolved against the
        // image's board at the edge (`parse_run_edge` returns the request)
        if let Some(DspRequest::All(c)) = a.dsp {
            o.machine.dsp = c;
        }
        // run
        o.run.steps = a.steps.unwrap_or(0);
        o.instruments.speed_every = a.speed_every.unwrap_or(0);
        o.outputs.quiet = a.quiet;
        o.outputs.mute = a.mute;
        // the user and the world
        if let Some(k) = &a.keys {
            // the names are the board's, judged when the session opens; the grammar is checked here
            let any = |_: &str| Some((KeyId(0), KeyKind::Key));
            if spec::parse_keys(k, any).is_none() {
                return Err(bad("--keys", k, "want STEP:KEY[:HOLD],...; steps may end in K/M/G"));
            }
        }
        o.scripts.keys = a.keys;
        o.scripts.scenario = a.scenario.map(HostPath);
        o.scripts.scenario_shots = a.scenario_shots.map(HostPath);
        let given = [
            &a.sms_in,
            &a.call_in,
            &a.hangup,
            &a.settings_in,
            &a.service_in,
            &a.broadcast_in,
            &a.port_in,
            &a.smart_in,
            &a.flash_in,
            &a.position_in,
            &a.time_in,
        ];
        network(&mut o.net, order, given, &a.net)?;
        if let Some(s) = &a.sim {
            spec::sim(s).map_err(|e| bad("--sim", s, e.to_string()))?;
            o.sim.spec.clone_from(s);
        }
        if let Some(b) = &a.battery
            && spec::battery_percent(b).is_none()
        {
            return Err(bad("--battery", b, "want a charge in percent, 0..100"));
        }
        o.battery.cell = a.battery;
        if let Some(adc) = &a.adc {
            // the channels and the mask are the board's companion's: only the grammar is checked here
            let loose = AdcLimits {
                channels: 256,
                mask: 0xFFFF,
            };
            spec::adc(adc, loose).map_err(|_| bad("--adc", adc, "want CH=VAL[,CH=VAL...]"))?;
        }
        o.battery.adc = a.adc;
        o.camera.scene = a.camera;
        o.mic = a.mic.map(|m| MicOptions { wav: HostPath(m) });
        o.rtc.file = a.rtc.map(HostPath);
        // cable and air
        if !a.fbus_send.is_empty() || a.fbus_until.is_some() || a.fbus_log || a.fbus_walk.is_some() {
            let mut fbs = FbusScript::default();
            for s in &a.fbus_send {
                if fbs.sends.len() >= ngfxe_emu_proto::options::FBUS_SEND_MAX {
                    return Err(bad("--fbus-send", s, "at most 16 sends"));
                }
                let e = values::fbus_send(s).ok_or_else(|| bad("--fbus-send", s, "want STEP:TYPE:HEX"))?;
                let at = fbs.sends.iter().rposition(|x| x.at <= e.at).map_or(0, |p| p + 1);
                fbs.sends.insert(at, e);
            }
            if let Some(u) = &a.fbus_until {
                fbs.until = Some(values::fbus_until(u).ok_or_else(|| bad("--fbus-until", u, "want TYPE:MSG[:GRACE]"))?);
            }
            if let Some(w) = &a.fbus_walk {
                fbs.walk = Some(values::fbus_walk(w).ok_or_else(|| bad("--fbus-walk", w, "want STEP[:ID]"))?);
            }
            o.links.fbus_script = Some(fbs);
        }
        for (flag, addr) in [("--fbus-tcp", &a.fbus_tcp), ("--ir-tcp", &a.ir_tcp)] {
            if let Some(t) = addr
                && spec::parse_listen(t).is_none()
            {
                return Err(bad(
                    flag,
                    t,
                    "want PORT or ADDR:PORT (ADDR an IPv4 address, localhost or *)",
                ));
            }
        }
        o.links.fbus_tcp = a.fbus_tcp;
        o.links.ir_tcp = a.ir_tcp;
        o.links.link_log = a.link_log;
        // outputs
        o.outputs.screenshot = a.screenshot.map(HostPath);
        o.outputs.shot_every = a.shot_every.unwrap_or(0);
        if let Some(s) = a.shot_scale {
            o.outputs.shot_scale = s;
        }
        o.outputs.audio_out = a.audio_out.map(HostPath);
        // state
        for s in &a.snapshot_at {
            if !values::snapshot_at(&mut o.snapshots.at, s) {
                return Err(bad(
                    "--snapshot-at",
                    s,
                    "want STEP or EVENT[@STEP], comma-separated, at most 16; EVENT: nor-erase nor-program dma off call",
                ));
            }
        }
        o.snapshots.out = a.snapshot_out.map(HostPath);
        o.snapshots.restore = a.snapshot_in.map(HostPath);
        let mut slots = REWIND_SLOTS_DEFAULT;
        for r in &a.rewind {
            let rw = values::rewind(r, slots).ok_or_else(|| {
                bad(
                    "--rewind",
                    r,
                    "want N[:K]: a capture every N steps, e.g. 5M, and K slots, 1..64",
                )
            })?;
            slots = rw.slots;
            o.snapshots.rewind = Some(rw);
        }
        if let Some(r) = a.rewind_out {
            o.snapshots.rewind_out = HostPath(r);
        }
        // instruments
        let i = &mut o.instruments;
        i.trace = a.trace.map(HostPath);
        i.lstrace = a.lstrace.map(HostPath);
        i.lstrace_from = a.lstrace_from.unwrap_or(0);
        i.lstrace_steps = a.lstrace_steps.unwrap_or(0);
        if let Some(f) = &a.fold_at {
            spec::fold_at(f).map_err(|_| bad("--fold-at", f, "want a comma-separated step list"))?;
        }
        i.fold_at = a.fold_at;
        probe_lists(&mut i.probes, &a.watch, &a.mmio_log, &a.uem_log)?;
        if let Some(n) = a.watch_max {
            i.probes.watch_max = n;
        }
        i.probes.watch_pc = a.watch_pc.unwrap_or(0);
        i.probes.pc_hist = a.pc_hist;
        i.probes.mmio_hist = a.mmio_hist;
        i.probes.coverage = a.coverage;
        i.probes.coverage_out = a.coverage_out.map(HostPath);
        if let Some(n) = a.mmio_log_max {
            i.probes.log_max = n;
        }
        if let Some(n) = a.report_top {
            i.probes.report_top = n;
        }
        i.swi_log = a.swi_log;
        i.dsp_log = a.dsp_log;
        if let Some(k) = a.poll_k {
            i.poll_k = k;
        }
        // machine
        if a.wdt_permissive {
            o.machine.watchdog = Watchdog::Permissive;
        } else if a.wdt_strict {
            o.machine.watchdog = Watchdog::Strict;
        }
        o.machine.irq_deliver = !a.no_irq_deliver;
        if let Some(ab) = &a.abort_at {
            o.machine.abort_at = Some(
                values::abort_at(ab)
                    .ok_or_else(|| bad("--abort-at", ab, "want STEP or STEP:fetch, a step count > 0"))?,
            );
        }
        o.machine.swi_nop = a.swi_nop;
        o.machine.bootrom_legacy = a.bootrom_legacy;
        Ok(*o)
    }
}

/// `--net`'s values and the network's events, `given` by flag in [`HostKind`]'s order and fired in `order`
/// ([`host_order`]). Its own frame, apart from the options' (the stack-size lint).
#[inline(never)]
fn network(
    net: &mut NetOptions,
    order: &[(usize, HostKind, usize)],
    given: [&Vec<String>; 11],
    cell: &[String],
) -> Result<(), NativeError> {
    let [
        sms_in,
        call_in,
        hangup,
        settings_in,
        service_in,
        broadcast_in,
        port_in,
        smart_in,
        flash_in,
        position_in,
        time_in,
    ] = given;
    if order.len() > NET_HOST_MAX {
        return Err(NativeError::Refused {
            flag: "--sms-in",
            why: format!(
                "at most {NET_HOST_MAX} --sms-in/--call-in/--hangup/--settings-in/--service-in/--broadcast-in/--port-in/\
                 --smart-in/--flash-in/--position-in/--time-in"
            ),
        });
    }
    for &(_, kind, n) in order {
        let (flag, list) = match kind {
            HostKind::Sms => ("--sms-in", sms_in),
            HostKind::Call => ("--call-in", call_in),
            HostKind::Hangup => ("--hangup", hangup),
            HostKind::Settings => ("--settings-in", settings_in),
            HostKind::Service => ("--service-in", service_in),
            HostKind::Broadcast => ("--broadcast-in", broadcast_in),
            HostKind::Port => ("--port-in", port_in),
            HostKind::Smart => ("--smart-in", smart_in),
            HostKind::Flash => ("--flash-in", flash_in),
            HostKind::Position => ("--position-in", position_in),
            HostKind::Time => ("--time-in", time_in),
        };
        let spec = &list[n];
        let ev = values::net_host(kind, spec).ok_or_else(|| bad(flag, spec, format!("want {}", kind.want())))?;
        net.host.push(ev);
    }
    for n in cell {
        if !values::net_cell(&mut net.cell, n) {
            return Err(bad(
                "--net",
                n,
                "want off, or KEY=VAL,...: arfcn bsic plmn lac ci rxlev name short answer gprs rac internet content poc \
                 relay stream mail sync push broadcast services settings ber seed speech codec cs slots",
            ));
        }
    }
    net.cell.push |= [service_in, port_in, smart_in, flash_in].iter().any(|l| !l.is_empty());
    net.cell.broadcast |= !broadcast_in.is_empty();
    net.cell.clock_again |= !time_in.is_empty();
    Ok(())
}

/// The probes' repeatable flags, in the flags' order (off the options' frame, as [`fitted`]).
fn probe_lists(
    p: &mut ProbeOptions,
    watch: &[String],
    mmio_log: &[String],
    regs: &[String],
) -> Result<(), NativeError> {
    for w in watch {
        if !values::watches(&mut p.watch, w) {
            return Err(bad("--watch", w, "want PC[,PC...], at most 64"));
        }
    }
    for w in mmio_log {
        if !values::mmio_windows(&mut p.mmio_windows, w) {
            return Err(bad(
                "--mmio-log",
                w,
                "want A..B, A+LEN or A, comma-separated, at most 8 windows",
            ));
        }
    }
    for r in regs {
        if !values::uem_regs(&mut p.uem_regs, r) {
            return Err(bad(
                "--uem-log",
                r,
                "want all, or registers and ranges 0..31: 1-4,0x11-0x13",
            ));
        }
    }
    Ok(())
}

/// `--fit`'s values, each `CONNECTOR=ACCESSORY`: judged against the board when the session opens. Its own frame, apart
/// from the options' (the stack-size lint).
#[inline(never)]
fn fitted(given: &[String]) -> Result<Vec<Fitted>, NativeError> {
    given
        .iter()
        .map(|f| match f.split_once('=') {
            Some((c, acc)) if !c.is_empty() && !acc.is_empty() => Ok(Fitted::new(c, acc)),
            _ => Err(bad("--fit", f, "want CONNECTOR=ACCESSORY, e.g. cover=fun-shell")),
        })
        .collect()
}
