// SPDX-License-Identifier: MPL-2.0

//! The core's counters on either host: the driver's and its storage's ([`CoreStats`]), the driver's pacing and audio
//! path ([`DriverStats`], [`AudioStats`]), a tenth of a second of the driver's wall time ([`TraceRow`]), a gap in the
//! sound ([`AudioGap`]) and where the worker's time goes around its slices ([`SliceParts`]).

use serde::{Deserialize, Serialize};

/// The core's counters on either host, posted by the portable driver: the driver's (the session protocol's report) and
/// its storage's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CoreStats {
    /// The driver: slices, frames, sleeps, yields, their lateness, the audio worklet's counters.
    pub driver: DriverStats,
    /// Where the phones are kept: `OPFS (persistent)`, `IndexedDB`, ….
    pub storage: String,
    /// Kept-state writes.
    pub persists: u64,
    /// 64 KiB blocks of the die written by them.
    pub blocks: u64,
    /// The longest a kept-state write held the worker, microseconds.
    pub persist_max_us: u64,
    /// Key edges given the session.
    pub key_edges: u64,
    /// The time spent inside `run`, microseconds.
    pub run_us: u64,
    /// The machine's steps.
    pub steps: u64,
    /// The worklet's resynchronisations after a stall (its fill past twice the target trimmed), and the samples they
    /// dropped (counted apart from overflow).
    pub audio_trims: (u64, u64),
    /// The live camera's frames given to the session.
    pub live_frames: u64,
    /// The live microphone's samples given to the session, at their own rate (taken while the phone listens).
    pub live_samples: u64,
    /// The text on the camera's test card the phone's camera sees now (`Command::CameraCard`); empty: no card.
    #[serde(default)]
    pub camera_card: Vec<String>,
    /// The cards given to the session (each a live frame).
    #[serde(default)]
    pub cards: u64,
    /// The camera's own scene chosen while the phone runs (`Command::CameraSource`): `pattern`, `file`, or empty for
    /// the scene the session opened with.
    #[serde(default)]
    pub camera_own: String,
    /// The camera's previews sent (`Event::CameraPreview`).
    #[serde(default)]
    pub previews: u64,
    /// Where the worker's time goes around its slices.
    #[serde(default)]
    pub parts: SliceParts,
    /// Whether the running machine's MCU code is translated (on as the node is built, off by the speed switch
    /// `mcu-xlat`, `?mcuxlat=off`), so a measurement names the mode that ran; left out when no machine runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub mcu_xlat: Option<bool>,
    /// The driver's timeline: its latest rows, a tenth of a second of wall time each, oldest first. A reader takes each
    /// row once by its end (`t`), so a missed report loses none.
    #[serde(default)]
    pub rows: Vec<TraceRow>,
    /// The sound's gaps a listener hears, the latest, oldest first, each once by its start.
    #[serde(default)]
    pub gaps: Vec<AudioGap>,
    /// The block makers' time spent so far, microseconds, as they last reported it (the second worker's share, which
    /// the run's own time leaves out); left out where no maker works (natively, or a module without one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub maker_us: Option<u64>,
    /// The core module's linear memory, octets: its 64 KiB pages as the engine holds them now (a `grow` is never given
    /// back); left out natively.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub wasm_bytes: Option<u64>,
    /// The core module's function table's entries: its own functions and every block a run-time translator placed in it
    /// (one entry per block, kept while the core runs); left out natively.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub wasm_table: Option<u64>,
    /// The engine's compile time for the translators' generated modules on this worker so far, microseconds (the
    /// makers' hook's `compileMs`); left out where none ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub xlat_compile_us: Option<u64>,
}

/// A tenth of a second of the driver's wall time: what the slices ran in it, what was shown and how late, and what the
/// worker did beside the run. Times in microseconds; `t` the driver's wall clock (since the core started), `g` the
/// guest's.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct TraceRow {
    /// The row's end, wall.
    pub t: u64,
    /// The guest's time at the row's end.
    pub g: u64,
    /// The slices run in the row.
    pub slices: u32,
    /// Their run time.
    pub run: u32,
    /// The longest one's.
    pub run_max: u32,
    /// The steps' own work beside the run: the sound, the events, the frame, the status.
    pub work: u32,
    /// The kept state's writes.
    pub persist: u32,
    /// The time between steps after yields: the worker's loop and what ran on it.
    pub yields: u32,
    /// The longest of them.
    pub yield_max: u32,
    /// The time between steps after sleeps.
    pub sleep: u32,
    /// Frames handed to the display.
    pub frames: u32,
    /// The longest stall between two of them: the wall's interval less the guest's.
    pub hitch: i32,
    /// The latest frame's lateness against its due time (the pacer's lag when it went).
    pub late: i32,
    /// The most.
    pub late_max: i32,
    /// Behind real time at the row's end (the pacer's lag; negative: ahead).
    pub lag: i64,
    /// The pacer's re-anchors so far.
    pub reanchors: u32,
    /// The sound handed to the host in the row, 16 kHz samples.
    pub pcm: u32,
    /// The host ring's fill as last reported, 16 kHz samples.
    pub fill: u32,
    /// The loudest sample of the row's sound (its absolute value): a gap in silence is no gap a listener hears.
    pub level: u16,
    /// The translator's blocks that came back from the makers in the row (the browser's second worker).
    pub made: u32,
    /// The engine's compiles of generated modules on the running thread in the row, microseconds (the browser's).
    pub compile: u32,
}

/// A gap in the sound as a listener hears it: its start (the driver's wall clock), its length and what it was.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AudioGap {
    /// The start, the driver's wall clock, microseconds.
    pub t: u64,
    /// How long, microseconds of output.
    pub len: u32,
    /// Its kind, one of the constants below ([`AudioGap::RAN_DRY`] …): the host output's, the driver's model of the
    /// ring (for a host that plays none), or no gap, the queue at work.
    pub kind: u8,
}

impl AudioGap {
    /// The host's output ran dry: silence until it filled to its target again.
    pub const RAN_DRY: u8 = 1;
    /// A resync's trim after a burst: a skip of `len`.
    pub const TRIM: u8 = 2;
    /// The output's own callbacks stopped: the device or the worklet's thread starved.
    pub const STALLED: u8 = 3;
    /// The driver's model of the ring over the sound as made: a run dry.
    pub const MODEL_RAN_DRY: u8 = 11;
    /// The model's trim.
    pub const MODEL_TRIM: u8 = 12;
    /// No gap: a queued sound's wait before it played (`len`).
    pub const QUEUE_WAIT: u8 = 13;
    /// No gap: a key's own sound played at once (`len` 0).
    pub const KEY_AT_ONCE: u8 = 14;
    /// The model's queued sound's wait.
    pub const MODEL_QUEUE_WAIT: u8 = 15;
    /// The model's key's sound at once.
    pub const MODEL_KEY_AT_ONCE: u8 = 16;
}

/// Where the worker's time goes around its slices' run (which is [`CoreStats::run_us`]): each part's wall time since
/// the session opened, microseconds, and how often it ran. A reader takes differences between two reports; what the
/// parts leave of a step is its own small work (the key translator, the microphone's and internet's hand-ins, the
/// pacer, the reports).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SliceParts {
    /// Each step whole: its slice's run, the parts below but the time between steps, and the rest.
    pub step_us: u64,
    /// The sound: drained from the session, kept whole (LLE mode's takes), handed to the host.
    pub audio_us: u64,
    /// The sound's hand-ons to the host (the worklet's messages).
    pub audio_posts: u64,
    /// The session's events answered, the links' moments around them, the PC's exchange.
    pub events_us: u64,
    /// The frame: read, compared with the picture shown, copied, handed on — the host's drawing (`draw_us`) included.
    pub frame_us: u64,
    /// The host's drawing of the frames handed on: the canvas's pixels made and given the canvas.
    pub draw_us: u64,
    /// The status: read from the session, compared with the last, posted.
    pub status_us: u64,
    /// The statuses posted.
    pub status_posts: u64,
    /// The kept state written (every 10 s of wall time; within `step_us`).
    pub persist_us: u64,
    /// Between a step and the next after a yield: the turn through the worker's loop and whatever ran meanwhile (the
    /// page's messages, the keeper's writes, a request's work), and the moment between two steps in the same turn
    /// (`ran_on`).
    pub yield_us: u64,
    /// The yields.
    pub yields: u64,
    /// The steps run right after one that asked for a yield, in the same turn of the worker's loop (behind real time,
    /// slices run back to back for a few milliseconds before the loop is served).
    pub ran_on: u64,
    /// Between a step and the next after a sleep: the sleep asked, its lateness, and what ran meanwhile.
    pub sleep_us: u64,
    /// The longest one slice's run since the previous report, microseconds.
    pub run_max_us: u32,
}

/// The audio path's counters, from whichever side owns the ring (the `cpal` callback natively, the worklet on the
/// web).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AudioStats {
    /// Output rate of the device or the `AudioContext`, Hz.
    pub device_rate: u32,
    /// Samples the session produced, 16 kHz.
    pub produced: u64,
    /// Samples dropped because the ring was full.
    pub overflow: u64,
    /// Samples dropped on purpose to bound the latency: queued while output was not running (a suspended
    /// `AudioContext`, a gap in rendering), all but the newest target's worth.
    pub flushed: u64,
    /// Output callbacks (render quanta on the web) that found the ring empty after it had been primed.
    pub underrun_events: u32,
    /// Output samples those callbacks filled with silence, at the output rate.
    pub underrun_samples: u64,
    /// Ring fill at the last callback, in 16 kHz samples.
    pub fill: u32,
    /// The fill the resampler steers toward.
    pub target: u32,
    /// The resampler's steering, parts per million (positive: consuming faster than nominal).
    pub steer_ppm: i32,
}

/// A periodic report from the driver (the native session thread or the web worker): its pacing and the audio path. The
/// driver's, not the session's: the session is host-free and has no clock.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DriverStats {
    /// Guest time since the session opened, microseconds.
    pub guest_us: u64,
    /// Host time since the session opened, microseconds (`Instant` natively, `performance.now()` in the worker).
    pub host_us: u64,
    /// Calls of `run` so far.
    pub slices: u64,
    /// Frames the session completed.
    pub frames_made: u64,
    /// Frames handed to the UI (only the newest frame of a slice is sent).
    pub frames_sent: u64,
    /// Times the pacer fell more than 250 ms behind and re-anchored instead of racing.
    pub reanchors: u32,
    /// Sleeps (`setTimeout` in the worker) since the previous report.
    pub sleeps: u32,
    /// Yields (`MessageChannel` round trips in the worker) since the previous report.
    pub yields: u32,
    /// The latest a sleep woke, beyond what was asked, since the previous report, microseconds.
    pub sleep_late_max_us: u32,
    /// The longest gap between two slices since the previous report, microseconds.
    pub gap_max_us: u32,
    /// The audio path.
    pub audio: AudioStats,
}
