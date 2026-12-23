// SPDX-License-Identifier: MPL-2.0

//! A probe: a session run unpaced to a step count, asked for and answered.

use serde::{Deserialize, Serialize};

use super::choices::DspMode;

/// A speed switch of the phone's node (the session's `SessionInputs::speed`, the node's `PhoneIo::set_speed`): its name
/// as the node lists it (`mcu-xlat`, the MCU's translator) and whether it is on. It changes the run's speed, never the
/// machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SpeedSwitch {
    /// The switch's name.
    pub name: String,
    /// On or off.
    pub on: bool,
}

/// What to run: a probe's request (JSON; every field but `steps` optional). Its options are the few the test boots and
/// speed classes use, as `ngfxe run` reads them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(default)]
pub struct ProbeRequest {
    /// Steps to run (from power-on, or from the snapshot).
    pub steps: u64,
    /// Steps a slice (at most 1 M; 0: 1 M).
    pub slice: u64,
    /// The image's name (spelled as its path: the session's lines name it).
    pub image: String,
    /// The image is an MCU image (`--firmware`), not a whole die (`--flash`).
    pub firmware: bool,
    /// `--fold-at`, as spelled.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub fold_at: Option<String>,
    /// `--net off` (`off`) or a GPRS cell (`gprs=1`).
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub net: Option<String>,
    /// `--camera`, as spelled (a picture's path: its bytes travel beside the request).
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub camera: Option<String>,
    /// `--keys`, as spelled.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub keys: Option<String>,
    /// `--snapshot-in`'s name (its bytes travel beside the request).
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub snapshot: Option<String>,
    /// `--quiet`: the models' lines not formatted (speed classes run quiet, as the bench does).
    pub quiet: bool,
    /// Skip the end's snapshot and die hashes (a speed run measures the run alone).
    pub no_hashes: bool,
    /// No landmark set (`ngfxe run --no-landmarks`): the speed classes' held states were taken so, and a machine with
    /// landmarks refuses a snapshot taken without them.
    pub no_landmarks: bool,
    /// `--dsp`: the stand-in when null or left out; `lle` runs the phone's own DSP code (in the LLE module).
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub dsp: Option<DspMode>,
    /// LLE mode's DSP translator: `false` interprets the DSP's code alone; `true` translates where the core has a
    /// translator; null or left out: as the page's `hello` asked (on by default). One module's A/B in one page.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub xlat: Option<bool>,
    /// The node's speed switches set for the run, in order (`mcu-xlat`, the MCU's translator); left out or empty: as
    /// the page's `hello` asked, else as the node is built. A name the node lacks is the probe's error.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SpeedSwitch>>", optional))]
    pub speed: Vec<SpeedSwitch>,
    /// Steps between clock stamps (null, 0 or left out: none). At the end of each slice that crossed one more such
    /// stretch (26,000,000: one guest second), the run's wall time so far goes into [`ProbeResult::stamps`], so a
    /// call's cold and steady windows come from one run.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub stamp: Option<u64>,
    /// The die's other media (the 6230's NAND beside its NOR), each by the name of its file beside the image
    /// (`final.nand` beside `final.nor`); their bytes travel after the snapshot's and the scene's, in this order. Left out
    /// or empty: none, and a die whose board keeps other media is refused by their names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub media: Vec<String>,
    /// `--store-in`'s name: a translators' store an earlier probe kept ([`ProbeRequest::keep_store`]), taken by the
    /// session's translators as a phone's next start takes its store; its bytes travel after the die's other media.
    /// Left out: none, and the translators start cold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub store: Option<String>,
    /// `--store-out`: the translators keep records of their blocks from the session's start, and the store they come to
    /// travels beside the answer ([`ProbeResult::store_bytes`]).
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub keep_store: bool,
    /// The machine's built-in sounds are asked of the host and given to it, as the app gives them to a phone: those its
    /// state needs before the first step, one it asks for later at the top of the slice after, which waits for it (the
    /// machine hears silence till then). Left out: silence in their place.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub sounds: bool,
}

/// One second of the phone's sound as the machine hands it out: mono 16-bit samples at 16 kHz in guest time, before any
/// resampling or player.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SoundSecond {
    /// FNV-1a-64 of the second's samples, each as two bytes, the low one first, hex.
    pub fnv: String,
    /// The loudest sample's size (0: a silent second).
    pub peak: u16,
}

/// What a probe came to (JSON).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ProbeResult {
    /// The machine's step count at the end.
    pub steps: u64,
    /// Steps run by the probe.
    pub ran: u64,
    /// The boot guard's `FOLD` lines, in order.
    pub folds: Vec<String>,
    /// Lines the session printed.
    pub lines: u64,
    /// FNV-1a-64 of every line and a newline, hex.
    pub lines_fnv: String,
    /// The screen hash over the whole LCD at the end, hex (App. F).
    pub screen_fnv: String,
    /// SHA-256 of a snapshot of the whole machine at the end, hex.
    pub snapshot_sha256: String,
    /// SHA-256 of the die at the end, hex.
    pub die_sha256: String,
    /// The phone's sound, second by second from the probe's start, the last one as long as the run left it. Left out with
    /// [`ProbeRequest::no_hashes`], or when the machine handed out no sound.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SoundSecond>>", optional))]
    pub sound: Vec<SoundSecond>,
    /// Why the run stopped short, if it did.
    pub stop: Option<String>,
    /// Slices run.
    pub slices: u64,
    /// Wall time of the run, milliseconds (the caller's clock).
    pub ms: f64,
    /// Steps a second of wall time, millions.
    pub msteps_per_s: f64,
    /// Why the probe could not run, if it could not.
    pub error: Option<String>,
    /// LLE mode's DSP translator's report at the end (its lines: blocks entered, instructions run translated, blocks
    /// made, the warm start), when one ran.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub xlat: Option<String>,
    /// The node's speed switches the run was set with ([`ProbeRequest::speed`], or the page's), in order; left out when
    /// none was.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SpeedSwitch>>", optional))]
    pub speed: Vec<SpeedSwitch>,
    /// The MCU translator's report at the end (its `mcuxlat` lines: runs, steps, blocks made, the lockstep), when one
    /// ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub mcu_xlat: Option<String>,
    /// The clock stamps ([`ProbeRequest::stamp`]): each the machine's step count at a slice's end and the run's wall
    /// time then, milliseconds (the caller's clock); left out when none was asked for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stamps: Vec<(u64, f64)>,
    /// The DSP translator's first report line at each stamp (block entries, those at a resume point, blocks made),
    /// beside [`ProbeResult::stamps`]; left out when no translator ran.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stamp_xlat: Vec<String>,
    /// The browser's block makers' time spent so far at each stamp, milliseconds (their own clock, as last reported),
    /// beside [`ProbeResult::stamps`]; left out where the probe has no makers' report.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stamp_maker_ms: Vec<f64>,
    /// A fixed integer loop's time in the probe's worker before and after the run, milliseconds: the same work each
    /// time, so a slower or throttled core shows beside the run's rates. Left out where the probe does not time one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calibration_ms: Vec<f64>,
    /// The session's line on the store it was given ([`ProbeRequest::store`]): taken, or why not. Left out when none
    /// was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub store: Option<String>,
    /// The size of the store kept ([`ProbeRequest::keep_store`]), bytes; its bytes travel beside the answer. Left out
    /// when none was asked for, or the machine has no translators.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub store_bytes: Option<u64>,
}
