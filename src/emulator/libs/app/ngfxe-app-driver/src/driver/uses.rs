// SPDX-License-Identifier: MPL-2.0

//! The phone's use of its camera and microphone, for a host that asks for this computer's own when the phone starts
//! using them (the options' `ask`, `ngfxe_app_model::options::CameraChoice::Ask`). Read off the machine after every
//! slice (the pictures its camera has taken and whether it listens to its microphone: the session's
//! [`LiveStatus`](ngfxe_emu_session::live::LiveStatus)) and held in guest time, so only sustained demand turns a source
//! on: the status reports it ([`PhoneStatus`]'s `camera_in_use`, `mic_in_use`) and the page then asks the host.
//!
//! What was measured \[C: each build's die run to its idle screen, its camera's viewfinder, a photo, the voice recorder
//! and a call to the echo test, sampled every 1 M steps, both DSP modes\]: no picture and no microphone at power-up and
//! idle on any phone but the 7610 (the camera's identity probe takes no picture; the start-up tune and key tones power
//! the companion's codec, never its microphone); the viewfinder takes a picture every frame, about 15 a second, from
//! its first screen; a still is one to thirteen pictures, after which the phone shows the photo and takes none; the
//! microphone is powered from the recorder's Record to its Stop, and from a call's connection to its end. The 7610's
//! own software takes 30 pictures in two seconds of each start, before its idle screen and for no program. They are
//! 640 × 480; its viewfinder's are 160 × 120, and so are the 6600's \[C:run\].
//!
//! The rule (guest-time constants here):
//! - the camera is in use once it has taken [`CAMERA_PICTURES`] pictures within [`CAMERA_WINDOW_US`], and no longer
//!   once it has taken none for [`CAMERA_IDLE_US`] (a still and its photo hold it a while; a viewfinder opened again
//!   soon after keeps it). Where the node tells a photo's size from a viewfinder's
//!   ([`LiveStatus::camera_large`](ngfxe_emu_session::live::LiveStatus::camera_large)), only the smaller count;
//! - the microphone is in use once the phone has listened for [`MIC_SETTLE_US`] unbroken, and no longer once it has not
//!   for [`MIC_IDLE_US`].
//!
//! This only reads the machine, as the status does. A loaded snapshot starts it afresh.
//!
//! [`PhoneStatus`]: ngfxe_app_proto::status::PhoneStatus

use std::collections::VecDeque;

use ngfxe_emu_session::live::LiveStatus;

/// The pictures within [`CAMERA_WINDOW_US`] that put the camera in use: a viewfinder's first fifth of a second, never
/// a lone read.
pub const CAMERA_PICTURES: u64 = 3;
/// The window [`CAMERA_PICTURES`] are counted in, guest microseconds.
pub const CAMERA_WINDOW_US: u64 = 1_000_000;
/// How long the camera takes no picture before it is no longer in use, guest microseconds.
pub const CAMERA_IDLE_US: u64 = 2_000_000;
/// How long the phone listens to its microphone, unbroken, before it is in use, guest microseconds.
pub const MIC_SETTLE_US: u64 = 500_000;
/// How long the phone does not listen before its microphone is no longer in use, guest microseconds.
pub const MIC_IDLE_US: u64 = 1_000_000;

/// The camera's use: its pictures counted in guest time.
#[derive(Clone, Debug, Default)]
struct Camera {
    on: bool,
    /// The pictures taken by the last look.
    reads: Option<u64>,
    /// The looks that found new pictures within the window: (guest µs, how many).
    recent: VecDeque<(u64, u64)>,
    /// The last look that found a new picture.
    last: u64,
}

impl Camera {
    fn look(&mut self, now: u64, reads: u64, large: bool) -> bool {
        let new = self.reads.map_or(0, |r| reads.saturating_sub(r));
        self.reads = Some(reads);
        if new != 0 && !large {
            self.last = now;
            self.recent.push_back((now, new));
        }
        while self
            .recent
            .front()
            .is_some_and(|&(t, _)| now.saturating_sub(t) >= CAMERA_WINDOW_US)
        {
            self.recent.pop_front();
        }
        if !self.on && self.recent.iter().map(|&(_, n)| n).sum::<u64>() >= CAMERA_PICTURES {
            self.on = true;
        } else if self.on && now.saturating_sub(self.last) >= CAMERA_IDLE_US {
            self.on = false;
            self.recent.clear();
        }
        self.on
    }
}

/// The pictures the camera takes, in guest time: whether a press was for a photo (`Phone::settle_begin`).
#[derive(Clone, Debug, Default)]
pub(super) struct Pictures {
    /// The guest time of the last look: a look before it (a snapshot loaded) starts afresh.
    at: u64,
    /// The pictures taken by then.
    taken: Option<u64>,
    /// The last look that found a new one.
    last: Option<u64>,
    /// The last look that found the camera set to a photo's size. A phone may set it back to its viewfinder's as soon
    /// as the photo is there, so the size says it, not a new picture of that size.
    photo: Option<u64>,
}

impl Pictures {
    /// A look after a slice at guest time `now_us`: the camera has taken `taken` pictures by then, and is set to a
    /// photo's size or not (`large`).
    pub(super) fn look(&mut self, now_us: u64, (taken, large): (u64, bool)) {
        if now_us < self.at {
            *self = Pictures::default();
        }
        self.at = now_us;
        if self.taken.replace(taken).is_some_and(|t| t != taken) {
            self.last = Some(now_us);
        }
        if large {
            self.photo = Some(now_us);
        }
    }

    /// Whether the camera ran at guest time `at_us`: it took a picture in the [`CAMERA_WINDOW_US`] before, or since.
    pub(super) fn ran_at(&self, at_us: u64) -> bool {
        self.last
            .is_some_and(|last| last.saturating_add(CAMERA_WINDOW_US) >= at_us)
    }

    /// Whether it was set to a photo's size since guest time `at_us`.
    pub(super) fn photo_since(&self, at_us: u64) -> bool {
        self.photo.is_some_and(|at| at >= at_us)
    }
}

/// The microphone's use: its listening held in guest time.
#[derive(Clone, Debug, Default)]
struct Mic {
    on: bool,
    /// Since when the phone has listened, unbroken; since when it has not.
    since: Option<u64>,
    quiet_since: Option<u64>,
}

impl Mic {
    fn look(&mut self, now: u64, listening: bool) -> bool {
        if listening {
            self.quiet_since = None;
            let since = *self.since.get_or_insert(now);
            if !self.on && now.saturating_sub(since) >= MIC_SETTLE_US {
                self.on = true;
            }
        } else {
            self.since = None;
            let quiet = *self.quiet_since.get_or_insert(now);
            if self.on && now.saturating_sub(quiet) >= MIC_IDLE_US {
                self.on = false;
            }
        }
        self.on
    }
}

/// The phone's use of its camera and microphone.
#[derive(Clone, Debug, Default)]
pub struct Uses {
    camera: Camera,
    mic: Mic,
    /// The guest time of the last look: a look before it (a snapshot loaded) starts afresh.
    at: u64,
}

impl Uses {
    /// Nothing in use, nothing seen yet.
    #[must_use]
    pub fn new() -> Uses {
        Uses::default()
    }

    /// A look at the session's `live` status after a slice at guest time `now_us`: whether each is in use now,
    /// `(camera, microphone)`.
    pub fn look(&mut self, now_us: u64, live: &LiveStatus) -> (bool, bool) {
        if now_us < self.at {
            self.restart();
        }
        self.at = now_us;
        (
            self.camera.look(now_us, live.camera_reads, live.camera_large),
            self.mic.look(now_us, live.mic_listening),
        )
    }

    /// Starts afresh (a snapshot loaded: the machine's time and counters moved): nothing in use until the phone uses it
    /// again.
    pub fn restart(&mut self) {
        *self = Uses::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A press while the viewfinder runs may be for a photo, one before the camera ran or a second after it may not;
    /// it was for one where the camera was set to a photo's size since. The pictures a snapshot brings say nothing.
    #[test]
    fn a_press_was_for_a_photo_where_the_camera_took_one_since() {
        let mut p = Pictures::default();
        p.look(10_000_000, (40, false));
        assert!(!p.ran_at(10_000_000) && !p.photo_since(0), "taken before the snapshot");
        p.look(12_000_000, (41, false));
        assert!(p.ran_at(12_050_000) && p.ran_at(13_000_000) && !p.ran_at(13_000_001));
        assert!(p.ran_at(11_990_000), "its first picture came after the press");
        p.look(12_100_000, (42, false));
        assert!(!p.photo_since(11_990_000), "a viewfinder's");
        p.look(12_300_000, (42, true));
        p.look(12_400_000, (43, false));
        assert!(p.photo_since(12_050_000) && !p.photo_since(12_300_001));
        p.look(9_000_000, (40, false));
        assert!(!p.ran_at(9_000_000) && !p.photo_since(9_000_000), "back in a snapshot");
    }

    /// A slice of the web's driver: 4 ms of guest time.
    const SLICE: u64 = 4_000;

    /// The session's status: `reads` pictures taken so far, of a viewfinder's size, and the microphone as `mic`.
    fn live(reads: u64, mic: bool) -> LiveStatus {
        LiveStatus {
            camera_reads: reads,
            mic_listening: mic,
            ..LiveStatus::default()
        }
    }

    /// The camera's pictures at 15 a second from `from` to `to` (guest µs), a look every slice: whether it was in use at
    /// each look.
    fn viewfinder(u: &mut Uses, reads: &mut u64, from: u64, to: u64, mic: bool) -> Vec<(u64, bool)> {
        let mut out = Vec::new();
        let mut t = from;
        let mut next = from;
        while t < to {
            if t >= next {
                *reads += 1;
                next += 1_000_000 / 15;
            }
            out.push((t, u.look(t, &live(*reads, mic)).0));
            t += SLICE;
        }
        out
    }

    /// Idle from `from` to `to`: no picture, the microphone as `mic`.
    fn idle(u: &mut Uses, reads: u64, from: u64, to: u64, mic: bool) -> Vec<(u64, bool, bool)> {
        (from..to)
            .step_by(SLICE as usize)
            .map(|t| {
                let (c, m) = u.look(t, &live(reads, mic));
                (t, c, m)
            })
            .collect()
    }

    #[test]
    fn a_viewfinder_is_the_camera_in_use_and_a_lone_picture_never() {
        let mut u = Uses::new();
        let mut reads = 0;
        // power-up and idle: nothing
        assert!(idle(&mut u, 0, 0, 20_000_000, false).iter().all(|&(_, c, m)| !c && !m));
        // one picture, then another 1.5 s later (a still, a probe): never in use
        reads += 1;
        assert!(!u.look(20_000_000, &live(reads, false)).0);
        assert!(
            idle(&mut u, reads, 20_004_000, 21_500_000, false)
                .iter()
                .all(|&(_, c, _)| !c)
        );
        reads += 1;
        assert!(!u.look(21_500_000, &live(reads, false)).0);
        assert!(
            idle(&mut u, reads, 21_504_000, 25_000_000, false)
                .iter()
                .all(|&(_, c, _)| !c)
        );
        // the viewfinder: in use from its third picture (two fifteenths of a second after its first)
        let seen = viewfinder(&mut u, &mut reads, 25_000_000, 33_000_000, false);
        let first = seen.iter().find(|&&(_, c)| c).map(|&(t, _)| t).unwrap();
        assert!((25_130_000..25_200_000).contains(&first), "in use at {first}");
        assert!(seen.iter().skip_while(|&&(_, c)| !c).all(|&(_, c)| c), "and held");
        // the photo shown: held for two seconds, then let go
        let after = idle(&mut u, reads, 33_000_000, 37_000_000, false);
        let off = after.iter().find(|&&(_, c, _)| !c).map(|&(t, _, _)| t).unwrap();
        assert!((34_900_000..35_000_000).contains(&off), "no longer at {off}");
        // a viewfinder again within the hold keeps it: no edge
        let mut u = Uses::new();
        let mut reads = 0;
        let _ = viewfinder(&mut u, &mut reads, 0, 2_000_000, false);
        let _ = idle(&mut u, reads, 2_000_000, 3_500_000, false);
        let again = viewfinder(&mut u, &mut reads, 3_500_000, 5_000_000, false);
        assert!(again.iter().all(|&(_, c)| c));
    }

    #[test]
    fn pictures_of_a_photo_s_size_are_no_use_of_the_camera() {
        let mut u = Uses::new();
        // two seconds of them, 15 a second, as the 7610 takes at each start
        for reads in 0..=30 {
            let large = LiveStatus {
                camera_large: true,
                ..live(reads, false)
            };
            assert!(!u.look(11_000_000 + reads * 66_667, &large).0, "picture {reads}");
        }
        // the camera off, then a viewfinder: in use from its third picture, those before it not counted
        let mut reads = 30;
        assert!(
            idle(&mut u, reads, 13_100_000, 13_200_000, false)
                .iter()
                .all(|&(_, c, _)| !c)
        );
        let seen = viewfinder(&mut u, &mut reads, 13_200_000, 14_200_000, false);
        let first = seen.iter().find(|&&(_, c)| c).map(|&(t, _)| t).unwrap();
        assert!((13_330_000..13_400_000).contains(&first), "in use at {first}");
        // a photo of three pictures at once keeps it in use, and lets go two seconds after the viewfinder's last
        let photo = LiveStatus {
            camera_large: true,
            ..live(reads + 3, false)
        };
        assert!(u.look(14_200_000, &photo).0);
        let after = idle(&mut u, reads + 3, 14_204_000, 17_000_000, false);
        let off = after.iter().find(|&&(_, c, _)| !c).map(|&(t, _, _)| t).unwrap();
        assert!((16_100_000..16_200_000).contains(&off), "no longer at {off}");
    }

    #[test]
    fn the_microphone_is_in_use_when_the_phone_listens_a_while() {
        let mut u = Uses::new();
        // a blip (shorter than the settle): never
        assert!(idle(&mut u, 0, 0, 400_000, true).iter().all(|&(_, _, m)| !m));
        assert!(idle(&mut u, 0, 400_000, 2_000_000, false).iter().all(|&(_, _, m)| !m));
        // a call: in use half a second after it connects, held through a gap shorter than the idle time
        let call = idle(&mut u, 0, 2_000_000, 10_000_000, true);
        let on = call.iter().find(|&&(_, _, m)| m).map(|&(t, _, _)| t).unwrap();
        assert!((2_500_000..2_504_000).contains(&on), "in use at {on}");
        assert!(
            idle(&mut u, 0, 10_000_000, 10_900_000, false)
                .iter()
                .all(|&(_, _, m)| m)
        );
        assert!(idle(&mut u, 0, 10_900_000, 11_000_000, true).iter().all(|&(_, _, m)| m));
        // hung up: no longer, a second after
        let end = idle(&mut u, 0, 11_000_000, 13_000_000, false);
        let off = end.iter().find(|&&(_, _, m)| !m).map(|&(t, _, _)| t).unwrap();
        assert_eq!(off, 12_000_000);
        // the camera untouched throughout
        assert!(end.iter().all(|&(_, c, _)| !c));
    }

    #[test]
    fn a_snapshot_loaded_starts_afresh() {
        let mut u = Uses::new();
        let mut reads = 0;
        let _ = viewfinder(&mut u, &mut reads, 0, 1_000_000, true);
        assert_eq!(u.look(1_000_000, &live(reads, true)), (true, true));
        // the machine's time went back, its counter with it: nothing in use, nothing counted from the old run
        assert_eq!(u.look(500_000, &live(3, false)), (false, false));
        assert_eq!(u.look(504_000, &live(4, false)), (false, false));
    }
}
