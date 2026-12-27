// SPDX-License-Identifier: MPL-2.0

//! `ngfxe run` on an image of a family being brought up: which of the run's options the family's node takes, and the
//! refusals of the rest before anything runs.
//!
//! The family's node runs the firmware to its idle screen and on the network: its panel, its keys and the SIM card, its
//! DSPs on their own code, its sound to the host, its radio on the virtual cell (calls, short messages and GPRS), the
//! FBUS cable and infrared with what is installed over them, the microphone, its camera, its FM radio, its plugs and the
//! identified accessories of its Pop-Port; no card. An option it cannot honour is refused here by name with the reason,
//! so none is dropped silently. The family's boot test walks every option [`run_command`] has and holds each to one
//! side, so a new option fails until it is sorted.
//!
//! It takes: the image, the board, `--nor-out`, `--expect-flash-sha256`, `--power-hold`, `--sim`, `--keys`, the
//! scripted user (`--scenario`, `--scenario-shots`), the network (`--net`, `--sms-in`, `--call-in`, `--hangup`,
//! `--settings-in`, `--mms-in`, `--mms-echo`, `--mms-out`, `--mail-in`, `--mail-out`, `--mailbox`, `--sync-in`,
//! `--sync-out`, `--pictures-out`, `--ota-offer`, `--internet-from`, `--internet-late`), the screenshots
//! (`--screenshot`, `--shot-every`, `--shot-scale`), the sound (`--audio-out`), the microphone (`--mic`), the camera's
//! scene (`--camera`), the accessories (`--fit pop-port=…`, `--plug`, `--unplug`), the run's length and pacing, the kept
//! clock (`--rtc`), the snapshots, the replay log, the FBUS cable and infrared (`--fbus-send`, `--fbus-until`,
//! `--fbus-log`, `--fbus-walk`, `--fbus-tcp`, `--ir-tcp`, `--link-log`), the PC with Bluetooth beside the phone
//! (`--bluetooth`, `--bluetooth-out`),
//! the installs (`--install`, `--install-at`, `--install-over`), the instruments (`--trace`, `--fold-at`, `--watch`,
//! `--watch-pc`, `--pc-hist`, `--mmio-*`, `--coverage`, `--uem-log`, `--swi-log`, `--poll-k`, `--report-top`), the
//! watchdog's mode, `--quiet`, `--mute`, `--json`, `--no-landmarks` and `--placement`.

use std::ffi::OsString;

use ngfxe_args::native::parse_run_edge;
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_session::SessionInputs;
use ngfxe_emu_session::dsp::DspRequest;
use ngfxe_host::console::{Console, To};

use super::front::Front;

/// The one connector fitted when a phone of the family is made.
const NO_FIT: &str = "of this family's connectors only the Pop-Port is fitted when the phone is made (pop-port=…)";
/// What lies beside the phone.
const NO_FOLDER: &str = "this family's runs keep no phone's folder yet";
/// A cover's own software: the family has none.
const NO_COVER: &str = "this family's phones have no cover with software of its own";
/// The DSP mailbox's dialogue: the cores are held.
const NO_MAILBOX: &str = "this family's node holds its DSP cores, so no mailbox dialogue runs";
/// The trace window the firmware writes to: the family's own, mapped always.
const OWN_WINDOW: &str = "this family's trace window is its own, and stays mapped";
/// Another node's debugging aids.
const OTHER_DEBUG: &str = "a debugging aid of another node's, which this family's node does not have";

/// `ngfxe run`'s options, every one, as its parser has them: the session's and `ngfxe`'s own.
#[must_use]
pub fn run_command() -> clap::Command {
    let cmd = clap::Command::new("ngfxe run");
    let cmd = <ngfxe_args::native::RunArgs as clap::Args>::augment_args(cmd);
    <Front as clap::Args>::augment_args(cmd)
}

/// The options of `args` (`ngfxe run`'s, the image first) that a run of a family being brought up refuses, each as its
/// line.
///
/// # Errors
///
/// The parser's refusal of `args`.
pub fn refusals(args: &[&str]) -> Result<Vec<String>, String> {
    let argv = core::iter::once("ngfxe run")
        .chain(args.iter().copied())
        .map(OsString::from);
    let (o, front, dsp) = parse_run_edge::<Front>(argv).map_err(|e| e.to_string())?;
    Ok(refused(&o, &front, &dsp))
}

/// The refusal before anything runs: for an image of the family being brought up (as the session reads `ins`'s image),
/// a line on stderr for each option of `o`, `front` and `dsp` its node does not take, and `ngfxe run`'s usage code;
/// `None` to run on. Never inlined, to stay out of the session's frame.
#[inline(never)]
pub(super) fn refuse(
    con: &mut Console,
    o: &SessionOptions,
    front: &Front,
    dsp: &DspRequest,
    ins: &SessionInputs,
) -> Option<u8> {
    if !matches!(&ins.image, Some(Ok(b)) if ngfxe_emu_session::open::tiku::reads_as(b)) {
        return None;
    }
    let no = refused(o, front, dsp);
    if no.is_empty() {
        return None;
    }
    for l in &no {
        con.line(To::Err, &format!("ngfxe run: a family being brought up: {l}"));
    }
    Some(crate::exit::USAGE)
}

/// Each option of the run that the family's node does not take, as `--flag: why`, measured against the options of a
/// run that names none.
#[inline(never)]
fn refused(o: &SessionOptions, front: &Front, dsp: &DspRequest) -> Vec<String> {
    let Ok((d, _, _)) = parse_run_edge::<Front>(["ngfxe run", "image"].map(OsString::from)) else {
        return vec![String::from("ngfxe run: the bare options do not parse")];
    };
    let mut v = Vec::new();
    let mut no = |asked: bool, flag: &str, why: &str| {
        if asked {
            v.push(format!("{flag}: {why}"));
        }
    };
    // the image and the machine
    no(
        o.media.ppm.is_some(),
        "--ppm",
        "this family's opener lays the MCU image alone",
    );
    no(
        o.media.pmm.is_some(),
        "--pmm",
        "this family's opener lays the MCU image alone",
    );
    no(
        o.media.pmm_base != d.media.pmm_base,
        "--pmm-base",
        "this family's opener lays the MCU image alone",
    );
    no(
        o.board.flash_id.is_some(),
        "--flash-id",
        "this family's NOR answers its board's identity",
    );
    no(
        o.board.lcd.is_some(),
        "--lcd",
        "this family's panel is its board's own, on its display port: no other panel is fitted",
    );
    no(
        o.board.fitted.iter().any(|f| f.connector.0 != "pop-port"),
        "--fit",
        NO_FIT,
    );
    no(o.machine.nor_instant, "--nor-instant", OTHER_DEBUG);
    no(
        o.instruments.signatures.is_some(),
        "--signatures",
        "the landmark sets are another family's; none binds on this one's images",
    );
    no(!o.machine.osmo, "--no-osmo", OWN_WINDOW);
    no(
        *dsp != DspRequest::default(),
        "--dsp",
        "this family's node holds both DSP cores",
    );
    // the user and the world
    no(
        o.battery.cell.is_some(),
        "--battery",
        "this family's node's power chip reads its board's levels at this rung",
    );
    no(
        o.battery.adc.is_some(),
        "--adc",
        "this family's node's power chip reads its board's levels at this rung",
    );
    no(o.keep.is_some(), "a phone's folder", NO_FOLDER);
    // state
    no(
        o.snapshots.rewind.is_some(),
        "--rewind",
        "this family's node hands the rewind ring no failure yet",
    );
    no(
        o.snapshots.rewind_out != d.snapshots.rewind_out,
        "--rewind-out",
        "this family's node hands the rewind ring no failure yet",
    );
    // instruments
    let lst1 = "the instruction stream's trace (LST1) is another core's record; this family's node has none";
    no(o.instruments.lstrace.is_some(), "--lstrace", lst1);
    no(
        o.instruments.lstrace_from != d.instruments.lstrace_from,
        "--lstrace-from",
        lst1,
    );
    no(
        o.instruments.lstrace_steps != d.instruments.lstrace_steps,
        "--lstrace-steps",
        lst1,
    );
    no(o.instruments.dsp_log, "--dsp-log", NO_MAILBOX);
    no(front.mdi_transcript.is_some(), "--mdi-transcript", NO_MAILBOX);
    // machine options
    no(!o.machine.irq_deliver, "--no-irq-deliver", OTHER_DEBUG);
    no(o.machine.abort_at.is_some(), "--abort-at", OTHER_DEBUG);
    no(o.machine.swi_nop, "--swi-nop", OTHER_DEBUG);
    no(
        o.machine.bootrom_legacy,
        "--bootrom-legacy",
        "this family's boot ROM is its own, with no legacy stubs",
    );
    // `ngfxe`'s own
    no(front.cover_suite.is_some(), "--cover-suite", NO_COVER);
    no(
        front.poc_link.is_some(),
        "--poc-link",
        "this family's phone has no push-to-talk client",
    );
    no(
        front.sounds.is_some(),
        "--sounds",
        "this family's runs take the built-in sounds from their default folder",
    );
    v
}
