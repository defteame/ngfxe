// SPDX-License-Identifier: MPL-2.0

//! Live sources: the host's camera and microphone, pushed between steps
//! ([`Command::CameraFrame`](ngfxe_emu_proto::api::Command::CameraFrame),
//! [`Command::MicPcm`](ngfxe_emu_proto::api::Command::MicPcm)), converted once, taken in by the machine in guest time,
//! and logged as what the machine took in. They are the machine's first camera and first microphone, each named by its
//! node and its index there.
//!
//! The camera: a pushed frame is cut to the sensor's aspect, a larger one also rendered to the sensor's size, once
//! ([`sensor_picture`]), and put in front of the lens as an image scene named `live`, like `--camera FILE`'s picture. It
//! is logged ([`ReplayEntry::Supply`] of that picture, keyed by the step it was applied at) once the camera has read
//! it; a frame replaced unread is not. The hash that names it there is over every point, so a frontend that runs a
//! phone in real time takes the picture itself and has the record made elsewhere ([`Event::Supplied`]). The camera asks
//! for each next frame by [`Event::Need`], so frames flow on demand. A supplied picture without pixels ends the live
//! picture: [`PATTERN`] puts the camera's test card in front of the lens, any other name the scene the session opened
//! with.
//!
//! The microphone: pushed sound is mixed to mono and resampled to the microphone's rate (8 kHz) by linear
//! interpolation in 32.32 fixed point, the ratio steered by at most ±0.5 % toward `MIC_TARGET` queued samples by the
//! speaker path's law (`ngfxe-app-driver`'s `native::audio`). It is taken in only while the phone listens (a call, the
//! recorder, a voice tag) and logged as taken ([`ReplayEntry::Supply`] of the samples at the microphone's rate).
//!
//! Determinism: integer arithmetic only, and every input that reaches the machine is logged with its step, so a replay
//! gives it back ([`Command::Supply`](ngfxe_emu_proto::api::Command::Supply)) and runs the same. Without a live source
//! nothing here runs, and the session emits no extra event or record.

use alloc::vec::Vec;

use ngfxe_assembly::AnyNode;
use ngfxe_assembly::config::{ImageScene, Scene as CamScene};
use ngfxe_emu_core::surface::{CameraScene, PhoneIo};
use ngfxe_emu_proto::api::Event;
#[cfg(doc)]
use ngfxe_emu_proto::api::ReplayEntry;
use ngfxe_emu_proto::payload::{FrameFormat, InputKind, InputSupply, Pcm, Scene};

use ngfxe_emu_proto::options::{LIVE, PATTERN};

use crate::replay::{supplied, supply_sha256};

/// The live microphone's queue target, in samples: 60 ms at 8 kHz, the latency the steering holds (the speaker path's
/// 50 ms plus a host capture period).
const MIC_TARGET: u64 = 480;
/// The largest correction of the microphone's resampling ratio, parts per million (±0.5 %).
const MIC_MAX_STEER_PPM: i64 = 5_000;
/// How many recently handed-out blobs are not handed out again (8 KiB of hashes, searched linearly).
const GIVEN_RECALL: usize = 256;

/// A frame's pixels as RGB888, or `None` when they do not match its size.
#[must_use]
pub fn frame_rgb(width: u16, height: u16, format: FrameFormat, data: &[u8]) -> Option<Vec<u8>> {
    let n = usize::from(width) * usize::from(height);
    if n == 0 || data.len() != n * format.bytes_per_pixel() {
        return None;
    }
    Some(match format {
        FrameFormat::Rgb888 => data.to_vec(),
        FrameFormat::Rgba8888 => without_fourth(n, data, |p| [p[0], p[1], p[2]]),
        FrameFormat::Bgra8888 => without_fourth(n, data, |p| [p[2], p[1], p[0]]),
    })
}

/// The `n` pixels of four bytes in `data` as three bytes each, by `rgb`.
fn without_fourth(n: usize, data: &[u8], rgb: impl Fn(&[u8]) -> [u8; 3]) -> Vec<u8> {
    let mut out = alloc::vec![0u8; n * 3];
    for (to, p) in out.chunks_exact_mut(3).zip(data.chunks_exact(4)) {
        to.copy_from_slice(&rgb(p));
    }
    out
}

/// A picture as the sensor sees it: `rgb` (`width × height`, RGB888) cut to the sensor's aspect and, where it is larger
/// than the sensor, area-averaged to its size by the camera model's render, once, and named `LIVE`. A smaller one keeps
/// its own pixels: the camera's render makes it larger as it needs it, and there is less to keep and to log.
#[must_use]
pub fn sensor_picture(width: u16, height: u16, rgb: Vec<u8>, sensor: (u16, u16)) -> Option<Scene> {
    // the part of the picture the sensor sees, at its own size, never larger than the sensor
    let (w, h) = (u32::from(width), u32::from(height));
    let (across, down) = (u32::from(sensor.0), u32::from(sensor.1));
    let cut = if w * down > h * across {
        (h * across / down.max(1), h)
    } else {
        (w, w * down / across.max(1))
    };
    let (sw, sh) = if cut.0 < across && cut.1 < down {
        (cut.0.max(1) as u16, cut.1.max(1) as u16)
    } else {
        sensor
    };
    if (sw, sh) == (width, height) && rgb.len() == usize::from(sw) * usize::from(sh) * 3 {
        return Some(Scene {
            name: String::from(LIVE),
            width,
            height,
            rgb,
        });
    }
    let im = ImageScene::new(LIVE, u32::from(width), u32::from(height), rgb.into())?;
    let mut out = alloc::vec![0u8; usize::from(sw) * usize::from(sh) * 3];
    CamScene::Image(im).render(0, u32::from(sw), u32::from(sh), &mut out);
    Some(Scene {
        name: String::from(LIVE),
        width: sw,
        height: sh,
        rgb: out,
    })
}

/// The first frame of the camera model's test card (`--camera pattern`'s scene) at `width × height` (RGB888), for a
/// frontend to draw on while it asks the host for its camera.
#[must_use]
pub fn test_card(width: u16, height: u16) -> Vec<u8> {
    let mut out = alloc::vec![0u8; usize::from(width) * usize::from(height) * 3];
    CamScene::Pattern.render(0, u32::from(width), u32::from(height), &mut out);
    out
}

/// The camera's scene for a supplied picture. A picture without pixels gives the camera's test card if named
/// [`PATTERN`], else `base`, the scene the session opened with. `None` when the pixels do not match the size.
fn camera_scene(p: &Scene, base: &CameraScene) -> Option<CameraScene> {
    if p.width == 0 || p.height == 0 {
        return p.rgb.is_empty().then(|| {
            if p.name == PATTERN {
                CameraScene::Pattern
            } else {
                base.clone()
            }
        });
    }
    CameraScene::picture(&p.name, u32::from(p.width), u32::from(p.height), p.rgb.clone())
}

/// A frame applied and not yet logged.
struct Pending {
    epoch: u32,
    step: u64,
    input: InputSupply,
}

/// What the live sources counted.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveStatus {
    /// The camera sees live frames (opened `--camera live`, or a frame pushed since).
    pub camera_live: bool,
    /// Frames applied (pushed or supplied).
    pub camera_frames: u64,
    /// Frames logged: the camera read them.
    pub camera_taken: u64,
    /// Frames pushed that the camera never read (the next came first).
    pub camera_skipped: u64,
    /// Pictures the phone's camera has taken since the machine was built (viewfinder frames and stills;
    /// `PhoneIo::camera_reads`): nonzero once the phone uses its camera, never from the power-up probe \[C: RH-20 04.08
    /// and 06.34, RM-37, NHL-4JX, RH-37, NPL-5: none at boot and idle, about 15 a second in the viewfinder\]. The 7610
    /// is the exception: in the first quarter of a minute of each start its own software takes 30 of a photo's size
    /// ([`LiveStatus::camera_large`]) \[C:run\].
    pub camera_reads: u64,
    /// The pictures the camera gives now have a photo's size, so they are no viewfinder's
    /// (`PhoneIo::camera_large`).
    pub camera_large: bool,
    /// The microphone is live.
    pub mic_live: bool,
    /// The phone listens now.
    pub mic_listening: bool,
    /// Samples taken in, at the microphone's rate.
    pub mic_taken: u64,
    /// Pushed samples dropped because the phone did not listen (at their own rate).
    pub mic_dropped: u64,
    /// Samples queued ahead of the machine, at the microphone's rate.
    pub mic_ahead: u64,
    /// The resampling's correction, ppm (positive: the queue is too full, fewer samples made).
    pub mic_steer_ppm: i32,
    /// Pushes that found the queue dry after it had started.
    pub mic_underruns: u64,
    /// Samples dropped because the queue ran past twice the target.
    pub mic_trimmed: u64,
    /// The loudest sample the phone read from its microphone, its own sound or the live one, since the last status (0
    /// to 32,768; 0 also when the phone did not listen), for a level meter. Each status reads it once.
    pub mic_level: u16,
}

/// The session's live sources.
pub(crate) struct Live {
    /// Emit [`Event::LiveInput`] for every logged input.
    pub(crate) keep: bool,
    /// Emit [`Event::Supplied`] in place of a camera picture's record, while nothing is kept.
    pub(crate) hand_over: bool,
    /// The SHA-256 of the last `GIVEN_RECALL` inputs handed out ([`Event::LiveInput`]), which are not handed out
    /// again. Host-side bookkeeping, never machine state.
    given: Vec<[u8; 32]>,
    given_at: usize,
    // --- the camera ---
    /// The scene the session opened with (black and named `live` under `--camera live`).
    base: Option<CameraScene>,
    /// Live frames are coming: the camera asks for them.
    cam_live: bool,
    /// The frame applied last and not yet logged.
    pending: Option<Pending>,
    /// The camera's reads when the last frame was applied.
    reads_at: u64,
    /// A need for the next frame is out.
    need_out: bool,
    cam_frames: u64,
    cam_taken: u64,
    cam_skipped: u64,
    // --- the microphone ---
    /// Opened `--mic live`, or sound pushed since: the phone's listening is announced.
    mic_wanted: bool,
    /// The phone listened at the last look.
    listening: bool,
    /// The resampler: the input rate its phase is for, the phase (32.32, from `prev`), the last input sample.
    rate: u32,
    phase: u64,
    prev: i32,
    /// The queue's fill, smoothed, in sixteenths of a sample; the correction, ppm.
    fill_avg16: i64,
    steer_ppm: i64,
    mic_taken: u64,
    mic_dropped: u64,
}

impl Live {
    /// The live sources of a session opened with `base` (the scene the camera was built with, `None` without a
    /// camera; live when `camera_live`) and a live microphone when `mic_live`.
    pub(crate) fn new(base: Option<CameraScene>, camera_live: bool, mic_live: bool) -> Live {
        Live {
            keep: false,
            hand_over: false,
            given: Vec::new(),
            given_at: 0,
            base,
            cam_live: camera_live,
            pending: None,
            reads_at: 0,
            need_out: false,
            cam_frames: 0,
            cam_taken: 0,
            cam_skipped: 0,
            mic_wanted: mic_live,
            listening: false,
            rate: 0,
            phase: 0,
            prev: 0,
            fill_avg16: 0,
            steer_ppm: 0,
            mic_taken: 0,
            mic_dropped: 0,
        }
    }

    /// The counters, with the machine's own from `camera` and `mic` (each a node and its index there).
    pub(crate) fn status(&self, camera: Option<(&AnyNode, usize)>, mic: Option<(&AnyNode, usize)>) -> LiveStatus {
        let m = mic.and_then(|(n, i)| n.microphone(i)).unwrap_or_default();
        LiveStatus {
            camera_live: self.cam_live,
            camera_frames: self.cam_frames,
            camera_taken: self.cam_taken,
            camera_skipped: self.cam_skipped,
            camera_reads: camera.map_or(0, |(n, i)| PhoneIo::camera_reads(n, i)),
            camera_large: camera.is_some_and(|(n, i)| PhoneIo::camera_large(n, i)),
            mic_live: m.live,
            mic_listening: m.listening,
            mic_taken: self.mic_taken,
            mic_dropped: self.mic_dropped,
            mic_ahead: m.ahead,
            mic_steer_ppm: i32::try_from(self.steer_ppm).unwrap_or(0),
            mic_underruns: m.stats.underruns,
            mic_trimmed: m.stats.trimmed,
            mic_level: mic.and_then(|(n, i)| n.mic_level(i)).unwrap_or(0),
        }
    }

    /// Logs `input` at `(epoch, step)`, or hands a camera picture over for that. When the session keeps blobs, it also
    /// hands out the input's blob unless that was among the last handed out.
    fn log(&mut self, events: &mut Vec<Event>, epoch: u32, step: u64, input: InputSupply) {
        if self.hand_over && !self.keep && matches!(input, InputSupply::Camera(_)) {
            events.push(Event::Supplied { epoch, step, input });
            return;
        }
        let sha256 = supply_sha256(&input);
        events.push(Event::Replay(supplied(epoch, step, input.kind(), sha256)));
        if self.keep && !self.given.contains(&sha256) {
            if self.given.len() < GIVEN_RECALL {
                self.given.push(sha256);
            } else {
                self.given[self.given_at] = sha256;
                self.given_at = (self.given_at + 1) % GIVEN_RECALL;
            }
            events.push(Event::LiveInput { sha256, input });
        }
    }

    // --- the camera -----------------------------------------------------------------------------------------------

    /// A pushed frame, applied at the stop at `step` on `camera` (its node and index; `None`: no camera); `Err` with
    /// the reason it was dropped.
    pub(crate) fn camera_frame(
        &mut self,
        camera: Option<(&mut AnyNode, usize)>,
        events: &mut Vec<Event>,
        (epoch, step): (u32, u64),
        (width, height, format): (u16, u16, FrameFormat),
        data: &[u8],
    ) -> Result<(), &'static str> {
        let Some((node, i, sensor)) =
            camera.and_then(|(n, i)| n.camera(i).map(|c| (c.width, c.height)).map(|s| (n, i, s)))
        else {
            return Err("a camera frame (no camera is fitted)");
        };
        let picture = if width == 0 || height == 0 || data.is_empty() {
            Scene {
                name: String::from(LIVE),
                width: 0,
                height: 0,
                rgb: Vec::new(),
            }
        } else {
            let rgb =
                frame_rgb(width, height, format, data).ok_or("a camera frame whose pixels do not match its size")?;
            sensor_picture(width, height, rgb, sensor).ok_or("a camera frame whose pixels do not match its size")?
        };
        self.cam_live = picture.width != 0 || self.cam_live_opened();
        self.camera_supply(Some((node, i)), events, (epoch, step), picture)
    }

    /// Whether the session opened `--camera live` (its base scene is the live one).
    fn cam_live_opened(&self) -> bool {
        matches!(&self.base, Some(s) if s.name() == LIVE)
    }

    /// A camera picture (a converted pushed frame, or a replay's supply) applied now on `camera`.
    pub(crate) fn camera_supply(
        &mut self,
        camera: Option<(&mut AnyNode, usize)>,
        events: &mut Vec<Event>,
        (epoch, step): (u32, u64),
        picture: Scene,
    ) -> Result<(), &'static str> {
        let base = self.base.as_ref().ok_or("a camera picture (no camera is fitted)")?;
        let scene = camera_scene(&picture, base).ok_or("a camera picture whose pixels do not match its size")?;
        let (node, i) = camera.ok_or("a camera picture (no camera is fitted)")?;
        // the frame before it: logged if the camera read it, forgotten if not (no ask: this is the next)
        let _ = self.log_if_read(node, i, events);
        if self.pending.take().is_some() {
            self.cam_skipped += 1;
        }
        if !node.set_camera_scene(i, scene) {
            return Err("a camera picture (no camera is fitted)");
        }
        self.cam_frames += 1;
        self.pending = Some(Pending {
            epoch,
            step,
            input: InputSupply::Camera(picture),
        });
        self.reads_at = PhoneIo::camera_reads(node, i);
        self.need_out = false;
        Ok(())
    }

    /// Logs the pending frame if camera `camera` of `node` has read it; returns whether it has read the latest frame.
    fn log_if_read(&mut self, node: &AnyNode, camera: usize, events: &mut Vec<Event>) -> bool {
        let read = PhoneIo::camera_reads(node, camera) > self.reads_at;
        if read && let Some(p) = self.pending.take() {
            self.cam_taken += 1;
            self.log(events, p.epoch, p.step, p.input);
        }
        read
    }

    /// After a stretch of the machine: logs the pending frame if camera `camera` of `node` has read it, and then asks
    /// for the next one.
    pub(crate) fn camera_look(&mut self, node: &AnyNode, camera: usize, events: &mut Vec<Event>) {
        let read = self.log_if_read(node, camera, events);
        if read && self.cam_live && !self.need_out {
            self.need_out = true;
            events.push(Event::Need(InputKind::CameraScene));
        }
    }

    // --- the microphone -------------------------------------------------------------------------------------------

    /// Pushed sound for microphone `i` of `node`, at the stop at `step`; `Err` with the reason it was dropped.
    pub(crate) fn mic_pcm(
        &mut self,
        (node, i): (&mut AnyNode, usize),
        events: &mut Vec<Event>,
        (epoch, step): (u32, u64),
        (rate, channels): (u32, u8),
        samples: &[i16],
    ) -> Result<(), &'static str> {
        let mic = node.microphone(i).unwrap_or_default();
        if samples.is_empty() {
            // the live sound ends: back to the `--mic` file or silence, logged since it changes what the DSP hears
            if mic.live {
                return self.mic_supply(
                    (node, i),
                    events,
                    (epoch, step),
                    Pcm {
                        rate: mic.rate,
                        samples: Vec::new(),
                    },
                );
            }
            return Ok(());
        }
        if rate == 0 || channels == 0 || !samples.len().is_multiple_of(usize::from(channels)) {
            return Err("microphone sound of no rate, no channel or a partial frame");
        }
        self.mic_wanted = true;
        if !mic.listening {
            self.mic_dropped += samples.len() as u64 / u64::from(channels);
            return Ok(());
        }
        // the queue's fill, smoothed; the correction toward the target
        let ahead = i64::try_from(mic.ahead).unwrap_or(i64::MAX / 32);
        self.fill_avg16 += (ahead * 16 - self.fill_avg16) / 16;
        let target = MIC_TARGET as i64;
        self.steer_ppm =
            ((self.fill_avg16 / 16 - target) * 10_000 / target).clamp(-MIC_MAX_STEER_PPM, MIC_MAX_STEER_PPM);
        let pcm = self.resample(rate, channels, samples, mic.rate);
        self.mic_supply(
            (node, i),
            events,
            (epoch, step),
            Pcm {
                rate: mic.rate,
                samples: pcm,
            },
        )
    }

    /// Mono samples at `to` Hz (the microphone's rate) from `samples` (interleaved, `channels`, at `rate`), the phase
    /// carried from push to push and the ratio corrected by `steer_ppm`.
    fn resample(&mut self, rate: u32, channels: u8, samples: &[i16], to: u32) -> Vec<i16> {
        if rate != self.rate {
            self.rate = rate;
            self.phase = 0;
        }
        let ch = usize::from(channels);
        let mono = samples
            .chunks_exact(ch)
            .map(|f| f.iter().map(|&s| i32::from(s)).sum::<i32>() / i32::from(channels));
        // the input from the previous push's last sample on: x[0] = prev
        let mut x = Vec::with_capacity(samples.len() / ch + 1);
        x.push(self.prev);
        x.extend(mono);
        let base = (u64::from(rate) << 32) / u64::from(to.max(1));
        let step = u64::try_from(i128::from(base) * i128::from(1_000_000 + self.steer_ppm) / 1_000_000)
            .unwrap_or(base)
            .max(1);
        let last = (x.len() - 1) as u64;
        let mut out = Vec::with_capacity(usize::try_from((last << 32) / step + 1).unwrap_or(0));
        while self.phase < last << 32 {
            let k = (self.phase >> 32) as usize;
            let frac = i64::from(((self.phase >> 16) & 0xFFFF) as u32);
            let (a, b) = (i64::from(x[k]), i64::from(x[k + 1]));
            out.push((a + (((b - a) * frac) >> 16)) as i16);
            self.phase += step;
        }
        self.phase -= last << 32;
        self.prev = x[x.len() - 1];
        out
    }

    /// Sound taken in now at `(epoch, step)` by microphone `i` of `node`: samples at its rate queued in its live
    /// stream (made live first), or, with no samples, the end of the live sound. Logged either way. A replay's supply
    /// comes here directly: it is what the machine took in, whether or not the phone listens now.
    pub(crate) fn mic_supply(
        &mut self,
        (node, i): (&mut AnyNode, usize),
        events: &mut Vec<Event>,
        (epoch, step): (u32, u64),
        pcm: Pcm,
    ) -> Result<(), &'static str> {
        if pcm.samples.is_empty() {
            node.mic_restart(i);
            let _ = node.set_mic_live(i, false);
        } else {
            // a logged supply is at the microphone's rate; another rate is one no session made (the message names
            // the phones' rate, 8 kHz)
            if node.microphone(i).is_none_or(|m| pcm.rate != m.rate) {
                return Err("a microphone supply not at 8 kHz");
            }
            if !node.microphone(i).is_some_and(|m| m.live) {
                let _ = node.set_mic_live(i, true);
            }
            let _ = PhoneIo::mic_push(node, i, &pcm.samples, MIC_TARGET);
            self.mic_taken += pcm.samples.len() as u64;
        }
        self.log(events, epoch, step, InputSupply::Mic(pcm));
        Ok(())
    }

    /// After a stretch of the machine: announces that the phone started listening to microphone `i` of `node`, to a
    /// frontend with a live microphone.
    pub(crate) fn mic_look(&mut self, (node, i): (&AnyNode, usize), events: &mut Vec<Event>) {
        let listening = node.microphone(i).is_some_and(|m| m.listening);
        if listening && !self.listening && self.mic_wanted {
            events.push(Event::Need(InputKind::Mic));
        }
        self.listening = listening;
    }

    /// After a snapshot load: microphone `i`'s live stream starts afresh (the machine's time moved), and so does the
    /// smoothed fill.
    pub(crate) fn restored(&mut self, (node, i): (&mut AnyNode, usize)) {
        node.mic_restart(i);
        self.fill_avg16 = 0;
        self.steer_ppm = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_without_pixels_is_the_test_card_by_its_name_else_the_scene_the_session_opened_with() {
        let empty = |name: &str| Scene {
            name: String::from(name),
            width: 0,
            height: 0,
            rgb: Vec::new(),
        };
        let opened = CameraScene::picture("hello.png", 1, 1, alloc::vec![1, 2, 3]).unwrap();
        assert_eq!(camera_scene(&empty(PATTERN), &opened), Some(CameraScene::Pattern));
        assert_eq!(camera_scene(&empty(LIVE), &opened), Some(opened.clone()));
        // pixels without a size are no picture
        let odd = Scene {
            rgb: alloc::vec![0; 3],
            ..empty(PATTERN)
        };
        assert_eq!(camera_scene(&odd, &opened), None);
    }

    #[test]
    fn frames_turn_into_rgb_and_are_refused_when_short() {
        assert_eq!(
            frame_rgb(1, 1, FrameFormat::Bgra8888, &[1, 2, 3, 4]),
            Some(alloc::vec![3, 2, 1])
        );
        assert_eq!(
            frame_rgb(1, 1, FrameFormat::Rgba8888, &[1, 2, 3, 4]),
            Some(alloc::vec![1, 2, 3])
        );
        assert_eq!(frame_rgb(2, 1, FrameFormat::Rgb888, &[0; 5]), None);
        assert_eq!(frame_rgb(0, 1, FrameFormat::Rgb888, &[]), None);
    }

    #[test]
    fn a_picture_is_rendered_once_to_the_sensor() {
        // a 4 x 2 picture, left half red, right half blue, onto a 2 x 1 sensor: each output pixel one half
        let mut rgb = Vec::new();
        for _ in 0..2 {
            rgb.extend_from_slice(&[255, 0, 0, 255, 0, 0, 0, 0, 255, 0, 0, 255]);
        }
        let s = sensor_picture(4, 2, rgb, (2, 1)).unwrap();
        assert_eq!((s.width, s.height, s.name.as_str()), (2, 1, LIVE));
        assert_eq!(s.rgb, alloc::vec![255, 0, 0, 0, 0, 255]);
    }

    /// A picture smaller than the sensor keeps its pixels, cut to the sensor's aspect, and the camera sees the same as
    /// of one made as large as the sensor first.
    #[test]
    fn a_picture_smaller_than_the_sensor_keeps_its_pixels() {
        let rgb: Vec<u8> = (0..64 * 48 * 3u32).map(|n| (n * 7 % 251) as u8).collect();
        let s = sensor_picture(64, 48, rgb.clone(), (128, 96)).unwrap();
        assert_eq!((s.width, s.height, &s.rgb), (64, 48, &rgb));
        let seen = |rgb: &[u8], (w, h): (u32, u32), size: (u32, u32)| {
            let scene = CamScene::Image(ImageScene::new(LIVE, w, h, rgb.into()).unwrap());
            let mut out = alloc::vec![0u8; (size.0 * size.1 * 3) as usize];
            scene.render(0, size.0, size.1, &mut out);
            out
        };
        let large = seen(&rgb, (64, 48), (128, 96));
        for size in [(16, 12), (32, 24), (64, 48), (128, 96)] {
            assert_eq!(seen(&rgb, (64, 48), size), seen(&large, (128, 96), size), "{size:?}");
        }
        // a wide one loses its sides, a high one its top and bottom
        assert_eq!(
            sensor_picture(64, 48, rgb.clone(), (96, 96)).map(|s| (s.width, s.height)),
            Some((48, 48))
        );
        assert_eq!(
            sensor_picture(48, 64, rgb, (96, 96)).map(|s| (s.width, s.height)),
            Some((48, 48))
        );
    }

    /// A picture handed over names all its record needs, and is the only input handed over; while live inputs are kept
    /// nothing is.
    #[test]
    fn a_picture_handed_over_makes_the_record_it_stands_for() {
        let picture = InputSupply::Camera(Scene {
            name: String::from(LIVE),
            width: 2,
            height: 1,
            rgb: alloc::vec![1, 2, 3, 4, 5, 6],
        });
        let sound = InputSupply::Mic(Pcm {
            rate: 8_000,
            samples: alloc::vec![1, 2],
        });
        let logged = |hand_over: bool, keep: bool, input: &InputSupply| {
            let mut l = Live::new(None, false, false);
            (l.hand_over, l.keep) = (hand_over, keep);
            let mut events = Vec::new();
            l.log(&mut events, 3, 77, input.clone());
            events
        };
        let handed = logged(true, false, &picture);
        let [Event::Supplied { epoch, step, input }] = &handed[..] else {
            panic!("{handed:?}");
        };
        let made = supplied(*epoch, *step, input.kind(), supply_sha256(input));
        assert_eq!(logged(false, false, &picture), [Event::Replay(made)]);
        assert_eq!(logged(true, false, &sound), logged(false, false, &sound));
        assert_eq!(logged(true, true, &picture), logged(false, true, &picture));
    }

    #[test]
    fn the_resampler_halves_16k_and_carries_its_phase() {
        let mut l = Live::new(None, false, false);
        // a ramp at 16 kHz in two pushes: the 8 kHz output is every other sample, continuous across the pushes
        let a: Vec<i16> = (0..8).map(|i| i * 100).collect();
        let b: Vec<i16> = (8..16).map(|i| i * 100).collect();
        let mut out = l.resample(16_000, 1, &a, 8_000);
        out.extend(l.resample(16_000, 1, &b, 8_000));
        // x[0] is the silence before the first push; then the ramp
        assert_eq!(out, alloc::vec![0, 100, 300, 500, 700, 900, 1100, 1300]);
        // stereo is mixed to mono
        let mut l = Live::new(None, false, false);
        let st = l.resample(8_000, 2, &[100, 300, 100, 300], 8_000);
        assert_eq!(st, alloc::vec![0, 200]);
    }

    #[test]
    fn a_steered_ratio_makes_fewer_samples_when_the_queue_is_full() {
        let input: Vec<i16> = alloc::vec![1_000; 48_000];
        let mut even = Live::new(None, false, false);
        let n0 = even.resample(48_000, 1, &input, 8_000).len();
        let mut steered = Live::new(None, false, false);
        steered.steer_ppm = MIC_MAX_STEER_PPM;
        let n1 = steered.resample(48_000, 1, &input, 8_000).len();
        assert_eq!(n0, 8_000);
        assert!(n1 < n0 && n1 >= 7_950, "0.5 % fewer: {n1}");
    }
}
