// SPDX-License-Identifier: MPL-2.0

//! The host's live camera and microphone: attached and fed, with the inputs the machine took kept beside the replay log
//! when the options ask; the camera's card while the page asks the host for its camera (`super::card`); the phone's use
//! of each watched (`super::uses`); the camera's own scene chosen while the phone runs ([`OwnScene`]); and previews of
//! what the camera sees.

use ngfxe_app_model::command::Notice;
use ngfxe_app_proto::status::PhoneStatus;
use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64};
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::options::PATTERN;
use ngfxe_emu_proto::payload::{FrameFormat, InputSupply, Scene};
use ngfxe_emu_session::replay::{LIVE_DIR, LIVE_NOTE, LIVE_NOTE_TEXT, live_bytes, live_file_name, supply_sha256};
use ngfxe_hostlink::Opens;

use super::host::{Host, Job, supply_record};
use super::{PageEvent, Phone};

/// The camera's previews, at most one each this long of the host's time (twice a second).
const PREVIEW_EVERY_US: u64 = 500_000;
/// A preview's pixels across (its height the sensor's aspect's).
const PREVIEW_WIDTH: u16 = 112;

/// What the page does with a live source ([`Phone::live`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Live {
    /// A camera attached, by its name, or detached.
    Camera(Option<String>),
    /// A camera frame: the page's RGBA, the host's camera's RGB888, as the session takes either.
    Frame {
        /// Pixels across.
        width: u32,
        /// Pixels down.
        height: u32,
        /// How its pixels are laid out.
        format: FrameFormat,
        /// `width × height × format.bytes_per_pixel()` bytes.
        data: Vec<u8>,
    },
    /// A microphone attached, by its name, or detached.
    Mic(Option<String>),
    /// The words on the camera's card while no live camera is attached (none: the phone's own scene).
    Card(Vec<String>),
    /// What the camera sees of its own from now on, chosen while the phone runs.
    Own(OwnScene),
    /// The phone's use of its camera and microphone watched, or not ([`Phone::watch_uses`]).
    WatchUses(bool),
    /// Previews of what the camera sees wanted, or no more.
    Preview(bool),
}

/// The camera's own scene chosen while the phone runs, in front of the lens whenever no live camera is attached and no
/// card is shown (none chosen: the scene the session opened with).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnScene {
    /// The camera model's own moving test card.
    Pattern,
    /// A picture, decoded: `width × height` pixels, RGB888.
    Picture {
        /// Pixels across.
        width: u16,
        /// Pixels down.
        height: u16,
        /// The pixels.
        rgb: Vec<u8>,
    },
}

/// Which of the camera's own sources a page or the launcher chose while the phone runs (the protocol's
/// `camera_source`), by its word: the test card, or a picture file the host then reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnSceneChoice {
    /// The camera model's own moving test card: `pattern`.
    Pattern,
    /// A picture file: `file`.
    File,
}

impl OwnSceneChoice {
    /// The choice a word names.
    ///
    /// # Errors
    /// For any other word, the host's notice listing the sources.
    pub fn parse(word: &str) -> Result<OwnSceneChoice, Notice> {
        [OwnSceneChoice::Pattern, OwnSceneChoice::File]
            .into_iter()
            .find(|c| c.word() == word)
            .ok_or_else(|| Notice::error(format!("No camera source {word}: use the test card or a picture file")))
    }

    /// Its word: `pattern`, `file` (the worker's counters name the scene by it too, [`OwnScene::name`]).
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            OwnSceneChoice::Pattern => "pattern",
            OwnSceneChoice::File => "file",
        }
    }
}

/// What a host says when the picture file chosen for the camera does not read: the camera's scene stays as it was.
#[must_use]
pub fn picture_unread(path: &str) -> Notice {
    Notice::error(format!("Picture not read: {path}"))
}

impl OwnScene {
    /// Its name in the worker's counters: its choice's word, `pattern` or `file`.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            OwnScene::Pattern => OwnSceneChoice::Pattern.word(),
            OwnScene::Picture { .. } => OwnSceneChoice::File.word(),
        }
    }

    /// The decoded picture the session opened with or the person picked (`ngfxe_hostlink::frontend::inputs::scene`'s).
    #[must_use]
    pub fn picture(scene: Scene) -> OwnScene {
        OwnScene::Picture {
            width: scene.width,
            height: scene.height,
            rgb: scene.rgb,
        }
    }
}

/// A picture the app gives the phone's camera itself (a card, a scene chosen while the phone runs), as the session logs
/// it.
struct AppsPicture {
    /// What tells it from nearly every other picture at a glance ([`glance`]).
    glance: u64,
    /// Its hash in the log.
    sha256: [u8; 32],
    /// Its blob lies beside the log.
    kept: bool,
}

/// A sum of a picture's size and of one of its bytes in every few thousand: two pictures with other sums are two.
fn glance(p: &Scene) -> u64 {
    let size = [p.width.to_le_bytes(), p.height.to_le_bytes()].concat();
    let some: Vec<u8> = p.rgb.iter().step_by(4_099).copied().collect();
    fnv1a64(fnv1a64(fnv1a64(FNV1A64_OFFSET, p.name.as_bytes()), &size), &some)
}

/// A running phone's live sources: the host's camera and microphone, where the machine's live inputs are kept, the
/// camera's card and own scene, and the previews the page wants.
pub(super) struct LiveState {
    /// The live camera the phone sees (its name) and the sensor's size.
    camera: Option<(String, (u16, u16))>,
    /// The live microphone the phone hears (its name).
    mic: Option<String>,
    /// Where live inputs are kept (the replay log's folder), when the options ask; the folder's note written.
    dir: Option<String>,
    noted: bool,
    /// A replay log is kept, and its live folder whatever the options say: where the camera's cards go.
    logged: bool,
    replay: Option<String>,
    /// The words on the camera's card (`Live::Card`); empty: no card.
    card: Vec<String>,
    /// The cards given to the session, kept beside the replay log as the session hands them back (and the camera's own
    /// scenes chosen while the phone runs, `own`).
    cards: Vec<AppsPicture>,
    /// The camera's own scene chosen while the phone runs (`Live::Own`); none: the scene the session opened with.
    own: Option<OwnScene>,
    /// The page wants previews of what the camera sees (`Live::Preview`), and when the last went (host time, µs).
    preview: bool,
    preview_at: u64,
}

impl LiveState {
    /// No live source yet, for a phone whose replay log is `replay` (none: none kept); its live media kept beside it
    /// when `keep_live` (a log-taking tool's ask, never an app session's: personal data).
    pub(super) fn new(replay: Option<&str>, keep_live: bool) -> LiveState {
        LiveState {
            camera: None,
            mic: None,
            // live media are kept beside the replay log only where a log-taking tool asks (personal data)
            dir: replay
                .filter(|_| keep_live)
                .and_then(|r| r.rsplit_once('/'))
                .map(|(dir, _)| format!("{dir}/{LIVE_DIR}")),
            noted: false,
            logged: replay.is_some(),
            replay: replay
                .and_then(|r| r.rsplit_once('/'))
                .map(|(dir, _)| format!("{dir}/{LIVE_DIR}")),
            card: Vec::new(),
            cards: Vec::new(),
            own: None,
            preview: false,
            preview_at: 0,
        }
    }

    /// Whether the person's live media are kept beside the replay log (a log-taking tool asked).
    pub(super) fn media_kept(&self) -> bool {
        self.dir.is_some()
    }

    /// The live sources while the phone has them, in the status `st`: the page's indicator.
    pub(super) fn say(&self, st: &mut PhoneStatus) {
        st.live_camera = self.camera.as_ref().map(|(n, _)| n.clone());
        st.live_mic.clone_from(&self.mic);
    }

    /// A picture the session logs for the app (a card, a source chosen while the phone runs): its blob kept beside the
    /// replay log as the session hands it back.
    fn keep_sha(&mut self, scene: Scene) {
        let glance = glance(&scene);
        let sha256 = supply_sha256(&InputSupply::Camera(scene));
        if !self.cards.iter().any(|c| c.sha256 == sha256) {
            self.cards.push(AppsPicture {
                glance,
                sha256,
                kept: false,
            });
        }
    }

    /// The hash of a picture the app gave ([`LiveState::keep_sha`]); `None` for any other, which is told from them
    /// without its hash.
    fn sha_of_card(&self, input: &InputSupply) -> Option<[u8; 32]> {
        let InputSupply::Camera(p) = input else { return None };
        let glance = glance(p);
        if !self.cards.iter().any(|c| c.glance == glance) {
            return None;
        }
        let sha256 = supply_sha256(input);
        self.cards.iter().any(|c| c.sha256 == sha256).then_some(sha256)
    }

    /// The page asked for the live camera's next frame, covering the sensor.
    pub(super) fn need_frame<H: Host>(&self, h: &mut H) {
        if let Some((_, (width, height))) = &self.camera {
            h.post(PageEvent::NeedFrame {
                width: u32::from(*width),
                height: u32::from(*height),
            });
        }
    }

    /// A live input the machine took in, kept beside the replay log where a log-taking tool asked: its blob by SHA-256
    /// and, with the first, the folder's note that it holds personal data.
    pub(super) fn keep<H: Host>(&mut self, h: &mut H, sha256: &[u8; 32], input: &InputSupply) {
        // a card of the app's: no one's data, kept whatever the options say (the log replays), once
        if let Some(card) = self.cards.iter_mut().find(|c| c.sha256 == *sha256) {
            if let Some(dir) = self.replay.as_deref().filter(|_| !card.kept) {
                card.kept = true;
                h.job(Job::Write {
                    path: format!("{dir}/{}", live_file_name(sha256)),
                    bytes: live_bytes(input),
                });
            }
            return;
        }
        let Some(dir) = self.dir.as_deref() else {
            return;
        };
        if !self.noted {
            self.noted = true;
            h.job(Job::Write {
                path: format!("{dir}/{LIVE_NOTE}"),
                bytes: LIVE_NOTE_TEXT.as_bytes().to_vec(),
            });
        }
        h.job(Job::Write {
            path: format!("{dir}/{}", live_file_name(sha256)),
            bytes: live_bytes(input),
        });
    }
}

impl<E: Opens> Phone<E> {
    /// A live source attached or detached, or a camera frame.
    pub fn live<H: Host>(&mut self, op: Live, h: &mut H) {
        match op {
            Live::Camera(name) => self.set_live_camera(name, h),
            Live::Frame {
                width,
                height,
                format,
                data,
            } => {
                self.camera_frame((width, height, format), data, h);
                return;
            }
            Live::Mic(name) => self.set_live_mic(name, h),
            Live::Card(lines) => self.set_card(lines),
            Live::Own(own) => self.set_own(own),
            Live::WatchUses(on) => self.watch_uses(on),
            Live::Preview(on) => self.live.preview = on,
        }
        self.drain(h);
        self.publish_status(h, false);
    }

    /// The live camera the page attached (`Some(name)`) or detached. Attached, the phone's camera (open or not) sees
    /// its frames from the first, asked of the page at once; detached, it sees the options' scene again. A phone
    /// without a camera sees nothing and says so.
    fn set_live_camera<H: Host>(&mut self, name: Option<String>, h: &mut H) {
        let sensor = self.camera_sensor();
        let was = self.live.camera.take();
        match (name, sensor) {
            (Some(n), Some(size)) => {
                if was.as_ref().is_none_or(|(w, _)| *w != n) {
                    Self::notice(h, Notice::info(format!("Live camera: {n}")));
                }
                self.live.camera = Some((n, size));
                self.live.need_frame(h);
            }
            (Some(_), None) => Self::notice(h, Notice::error("This phone has no camera")),
            (None, _) => {
                if was.is_some() {
                    // the card the page asked for, or a frame without pixels: the scene the session opened with again
                    self.show_card();
                    Self::notice(h, Notice::info("Live camera off"));
                }
            }
        }
    }

    /// Watches the phone's use of its camera and microphone from now (`on`: the options ask for this computer's on
    /// demand), reported in the status, or stops. While watching, the camera's cards are kept beside the replay log (the
    /// person's own media only where the options ask).
    pub fn watch_uses(&mut self, on: bool) {
        if on == self.uses.is_some() {
            return;
        }
        self.uses = on.then(super::uses::Uses::new);
    }

    /// A picture the phone's camera has read, for the replay log: one of the app's own under the hash known since it was
    /// given, with its blob beside the log while a card or the camera's own source is the app's to give; any other by the
    /// host, away from the phone where it can ([`Host::hashes_apart`]). Without a log nothing is reckoned.
    pub(super) fn supplied<H: Host>(&mut self, h: &mut H, (epoch, step): (u32, u64), input: InputSupply) {
        if !self.live.logged {
            return;
        }
        let card = self.live.sha_of_card(&input);
        if card.is_none() && h.hashes_apart() {
            h.job(Job::Supplied { epoch, step, input });
            return;
        }
        let sha256 = card.unwrap_or_else(|| supply_sha256(&input));
        h.job(Job::Replay(supply_record((epoch, step), input.kind(), sha256)));
        if card.is_some() && (self.uses.is_some() || self.live.own.is_some()) {
            self.live.keep(h, &sha256, &input);
        }
    }

    /// The camera's own scene from now on (`Live::Own`): in front of the lens at once unless a live camera or a card
    /// is, else when they go.
    fn set_own(&mut self, own: OwnScene) {
        if self.camera_sensor().is_none() {
            return;
        }
        self.stats.camera_own = own.name().to_owned();
        self.live.own = Some(own);
        if self.live.camera.is_none() && self.live.card.is_empty() {
            self.show_own();
        }
    }

    /// Puts the camera's own scene in front of the lens: the source chosen while the phone runs (the test card by name,
    /// a picture as a frame), kept beside the replay log as the session hands it back; none chosen, the scene the
    /// session opened with (a frame without pixels).
    fn show_own(&mut self) {
        let Some((w, hh)) = self.camera_sensor() else {
            return;
        };
        match self.live.own.clone() {
            None => self.s.command(Command::CameraFrame {
                width: 0,
                height: 0,
                format: FrameFormat::Rgba8888,
                data: Vec::new(),
            }),
            Some(OwnScene::Pattern) => {
                let scene = Scene {
                    name: PATTERN.to_owned(),
                    width: 0,
                    height: 0,
                    rgb: Vec::new(),
                };
                self.live.keep_sha(scene.clone());
                self.s.command(Command::Supply(InputSupply::Camera(scene)));
            }
            Some(OwnScene::Picture { width, height, rgb }) => {
                if let Some(scene) = ngfxe_emu_session::live::sensor_picture(width, height, rgb.clone(), (w, hh)) {
                    self.live.keep_sha(scene);
                }
                self.s.command(Command::CameraFrame {
                    width,
                    height,
                    format: FrameFormat::Rgb888,
                    data: rgb,
                });
            }
        }
    }

    /// The text on the camera's card (none: no card): shown at once unless a live camera is attached, which the card
    /// replaces when it goes.
    fn set_card(&mut self, lines: Vec<String>) {
        if lines == self.live.card {
            return;
        }
        self.live.card = lines;
        self.stats.camera_card.clone_from(&self.live.card);
        if self.live.camera.is_none() {
            self.show_card();
        }
    }

    /// What the phone's camera sees with no live camera attached: the card drawn at the sensor's size, or with no card
    /// its own scene ([`Phone::show_own`]). A phone without a camera sees nothing.
    fn show_card(&mut self) {
        let Some((w, hh)) = self.camera_sensor() else {
            return;
        };
        if self.live.card.is_empty() {
            self.show_own();
            return;
        }
        let rgba = super::card::card(w, hh, &self.live.card);
        // the picture the session logs for it (the frame converted and rendered to the sensor): its blob kept beside
        // the replay log as the session hands it back
        if let Some(scene) = ngfxe_emu_session::live::frame_rgb(w, hh, FrameFormat::Rgba8888, &rgba)
            .and_then(|rgb| ngfxe_emu_session::live::sensor_picture(w, hh, rgb, (w, hh)))
        {
            self.live.keep_sha(scene);
        }
        self.stats.cards += 1;
        self.s.command(Command::CameraFrame {
            width: w,
            height: hh,
            format: FrameFormat::Rgba8888,
            data: rgba,
        });
    }

    /// A frame of the live camera, `width × height` pixels in `format`: the phone's camera sees it from the session's
    /// next stop (a frame with no live camera attached, or of the wrong size, is dropped). The session's answer goes
    /// out after the next slice.
    fn camera_frame<H: Host>(&mut self, (width, height, format): (u32, u32, FrameFormat), data: Vec<u8>, h: &mut H) {
        if self.live.camera.is_none() || self.closed || self.ended {
            return;
        }
        match (u16::try_from(width), u16::try_from(height)) {
            (Ok(w), Ok(hh))
                if w > 0 && hh > 0 && data.len() == usize::from(w) * usize::from(hh) * format.bytes_per_pixel() =>
            {
                self.stats.live_frames += 1;
                self.s.command(Command::CameraFrame {
                    width: w,
                    height: hh,
                    format,
                    data,
                });
            }
            _ => Self::notice(h, Notice::error("A live camera frame's pixels do not match its size")),
        }
    }

    /// The live microphone the page attached (`Some(name)`) or detached. Attached, its sound goes to the session at the
    /// top of every slice and is taken in while the phone listens; detached, the phone hears the options' sound again
    /// (a WAV file's, or silence).
    fn set_live_mic<H: Host>(&mut self, name: Option<String>, h: &mut H) {
        let was = self.live.mic.take();
        match name {
            Some(n) => {
                if was.as_ref() != Some(&n) {
                    Self::notice(h, Notice::info(format!("Live microphone: {n}")));
                }
                // what it heard before this phone had it is not the phone's
                h.mic_flush();
                self.live.mic = Some(n);
            }
            None => {
                if was.is_some() {
                    // no samples: the live sound ends
                    let rate = self.s.microphones().first().map_or(0, |m| m.rate);
                    self.s.command(Command::MicPcm {
                        rate,
                        channels: 1,
                        samples: Vec::new(),
                    });
                    Self::notice(h, Notice::info("Live microphone off"));
                }
            }
        }
    }

    /// What the camera sees, small, while the page wants it: at most twice a second.
    pub(super) fn publish_preview<H: Host>(&mut self, h: &mut H, now: u64) {
        if !self.live.preview || now.saturating_sub(self.live.preview_at) < PREVIEW_EVERY_US {
            return;
        }
        let Some((sw, sh)) = self.camera_sensor() else {
            return;
        };
        let height = u16::try_from(u32::from(PREVIEW_WIDTH) * u32::from(sh) / u32::from(sw.max(1)))
            .unwrap_or(1)
            .max(1);
        let Some(rgb) = self.s.camera_preview(PREVIEW_WIDTH, height) else {
            return;
        };
        self.live.preview_at = now;
        self.stats.previews += 1;
        h.post(PageEvent::CameraPreview {
            width: u32::from(PREVIEW_WIDTH),
            height: u32::from(height),
            rgb: ngfxe_digest::base64(&rgb),
        });
    }

    /// The live microphone's sound queued since the last slice, to the session (at the top of this one's first step).
    pub(super) fn feed_mic<H: Host>(&mut self, h: &mut H) {
        if self.live.mic.is_none() {
            return;
        }
        let mut samples = Vec::new();
        if let Some((rate, channels)) = h.mic(&mut samples)
            && !samples.is_empty()
        {
            self.stats.live_samples += samples.len() as u64;
            self.s.command(Command::MicPcm {
                rate,
                channels,
                samples,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture the app gave is known again by its hash, and any other is told from it, also one that differs in a point
    /// the glance skips.
    #[test]
    fn a_picture_of_the_apps_own_is_told_from_every_other() {
        let mut l = LiveState::new(Some("p/replays/1/session.ngrl"), false);
        let picture = |change: Option<usize>| {
            let mut rgb: Vec<u8> = (0..160 * 120 * 3).map(|n| (n * 7 % 251) as u8).collect();
            if let Some(at) = change {
                rgb[at] ^= 1;
            }
            Scene {
                name: "live".to_owned(),
                width: 160,
                height: 120,
                rgb,
            }
        };
        assert_eq!(
            l.sha_of_card(&InputSupply::Camera(picture(None))),
            None,
            "none given yet"
        );
        l.keep_sha(picture(None));
        l.keep_sha(picture(None));
        assert_eq!(l.cards.len(), 1);
        let own = InputSupply::Camera(picture(None));
        assert_eq!(l.sha_of_card(&own), Some(supply_sha256(&own)));
        assert_eq!(glance(&picture(Some(1))), glance(&picture(None)), "a point skipped");
        for at in [0, 1, 4_099] {
            assert_eq!(l.sha_of_card(&InputSupply::Camera(picture(Some(at)))), None, "{at}");
        }
        let turned = Scene {
            width: 120,
            height: 160,
            ..picture(None)
        };
        assert_eq!(l.sha_of_card(&InputSupply::Camera(turned)), None);
    }

    #[test]
    fn a_camera_source_is_chosen_by_its_word_and_named_by_it() {
        assert_eq!(OwnSceneChoice::parse("pattern"), Ok(OwnSceneChoice::Pattern));
        assert_eq!(OwnSceneChoice::parse("file"), Ok(OwnSceneChoice::File));
        assert_eq!(
            OwnSceneChoice::parse("webcam"),
            Err(Notice::error(
                "No camera source webcam: use the test card or a picture file"
            ))
        );
        // the worker's counters name the scene chosen by the same word
        assert_eq!(OwnScene::Pattern.name(), "pattern");
        let picture = OwnScene::Picture {
            width: 1,
            height: 1,
            rgb: vec![0; 3],
        };
        assert_eq!(picture.name(), "file");
        assert_eq!(picture_unread("a.png").text, "Picture not read: a.png");
    }
}
