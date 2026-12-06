// SPDX-License-Identifier: MPL-2.0

//! `ngfxe run` on an image of a family being brought up: which of the run's options the family's node takes, and the
//! refusals of the rest before anything runs.
//!
//! The family's node runs the firmware to its idle screen: its panel, its keys and the SIM card, its DSPs on their own
//! code, its sound to the host; no radio, no cable, no card, no microphone, nothing a person adds. An option it cannot
//! honour is refused here by name with the reason, so none is dropped silently. The family's boot test walks every
//! option [`run_command`] has and holds each to one side, so a new option fails until it is sorted.
//!
//! It takes: the image, the board, `--nor-out`, `--expect-flash-sha256`, `--power-hold`, `--sim`, `--keys`, the
//! screenshots (`--screenshot`, `--shot-every`, `--shot-scale`), the sound (`--audio-out`), the run's length and
//! pacing, the snapshots, the replay log, the instruments (`--trace`, `--fold-at`, `--watch`, `--watch-pc`,
//! `--pc-hist`, `--mmio-*`, `--coverage`, `--uem-log`, `--swi-log`, `--poll-k`, `--report-top`), the watchdog's mode,
//! `--quiet`, `--mute`, `--json`, `--no-landmarks` and `--placement`.

use std::ffi::OsString;

use ngfxe_args::native::parse_run_edge;
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_session::SessionInputs;
use ngfxe_emu_session::dsp::DspRequest;
use ngfxe_host::console::{Console, To};

use super::front::Front;

/// No camera or microphone at this rung, nor a scripted user: they come with calls and the camera.
const NO_UI: &str = "this family's node has no camera or microphone yet, and no scripted user";
/// The DSPs are held: no radio, no network.
const NO_NET: &str = "this family's node holds both DSP cores, so there is no radio and no network yet";
/// Nothing is connected at the node's ports.
const NO_LINK: &str = "nothing is connected at this family's node's ports yet: no cable, infrared or accessory";
/// Content a person adds.
const NO_CONTENT: &str = "this family's node takes no content yet: it has no link to install over";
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
    no(!o.board.fitted.is_empty(), "--fit", NO_LINK);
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
    no(o.scripts.scenario.is_some(), "--scenario", NO_UI);
    no(o.scripts.scenario_shots.is_some(), "--scenario-shots", NO_UI);
    no(
        !o.net.host.is_empty(),
        "--sms-in, --call-in, --hangup, --settings-in",
        NO_NET,
    );
    no(o.net.cell != d.net.cell, "--net", NO_NET);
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
    no(o.camera != d.camera, "--camera", NO_UI);
    no(o.mic.is_some(), "--mic", NO_UI);
    no(
        o.rtc.file.is_some(),
        "--rtc",
        "this family's node keeps no RTC backup cell between runs yet",
    );
    no(o.keep.is_some(), "a phone's folder", NO_CONTENT);
    // cable and air
    no(
        o.links.fbus_script.is_some(),
        "--fbus-send, --fbus-until, --fbus-log, --fbus-walk",
        NO_LINK,
    );
    no(o.links.fbus_tcp.is_some(), "--fbus-tcp", NO_LINK);
    no(o.links.ir_tcp.is_some(), "--ir-tcp", NO_LINK);
    no(o.links.link_log, "--link-log", NO_LINK);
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
    no(!front.install.is_empty(), "--install", NO_CONTENT);
    no(front.install_at.is_some(), "--install-at", NO_CONTENT);
    no(front.install_over.is_some(), "--install-over", NO_CONTENT);
    no(front.cover_suite.is_some(), "--cover-suite", NO_CONTENT);
    no(front.internet_from.is_some(), "--internet-from", NO_NET);
    no(front.internet_late.is_some(), "--internet-late", NO_NET);
    no(!front.mms_in.is_empty(), "--mms-in", NO_NET);
    no(front.mms_echo, "--mms-echo", NO_NET);
    no(front.mms_out.is_some(), "--mms-out", NO_NET);
    no(!front.ota_offer.is_empty(), "--ota-offer", NO_NET);
    no(!front.plug.is_empty(), "--plug", NO_LINK);
    no(!front.unplug.is_empty(), "--unplug", NO_LINK);
    no(front.poc_link.is_some(), "--poc-link", NO_NET);
    no(front.sounds.is_some(), "--sounds", NO_UI);
    v
}
