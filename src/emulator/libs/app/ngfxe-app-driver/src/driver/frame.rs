// SPDX-License-Identifier: MPL-2.0

//! The frames a running phone hands its host: each display's completed frame is held and handed on when due (at most
//! every [`FRAME_EVERY_US`] of wall time while the phone runs, at once before a sleep, at a pause and at the run's end),
//! and only when its picture changed: the newest picture is always the one shown.

use ngfxe_hostlink::Opens;

use super::host::Host;
use super::{FRAME_EVERY_US, FrameHeader, Phone};

/// Which frame [`Phone::publish_frame`] hands on.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum Show {
    /// The picture as it is, changed or not (a display attached, a restore, the open).
    Always,
    /// A frame made and not handed on yet, now (a sleep, a pause, the run's end).
    Held,
    /// A frame made and not handed on yet, once [`FRAME_EVERY_US`] has passed since the last.
    Due,
}

/// One display's frames handed on.
#[derive(Default)]
pub(super) struct FrameOut {
    /// The panel's generation of the last frame the session completed.
    generation: Option<u64>,
    /// A frame the session made is not handed on yet ([`FRAME_EVERY_US`]).
    held: bool,
    /// The wall time the last frame went at.
    at: u64,
    /// The picture last handed on: its size and its pixels.
    shown: (u16, u16),
    shown_rgb: Vec<u8>,
}

impl FrameOut {
    /// A frame the session completed, of the panel's `generation`: whether it is new, in which case it is held to be
    /// handed on.
    fn made(&mut self, generation: u64) -> bool {
        if self.generation == Some(generation) {
            return false;
        }
        self.generation = Some(generation);
        self.held = true;
        true
    }

    /// Whether the frame goes now, at the wall time `now` (`show`'s rule); a frame that goes is held no more.
    fn goes(&mut self, show: Show, now: u64) -> bool {
        let go = match show {
            Show::Always => true,
            Show::Held => self.held,
            Show::Due => self.held && now.saturating_sub(self.at) >= FRAME_EVERY_US,
        };
        if go {
            self.held = false;
        }
        go
    }

    /// Whether the picture `rgb` of `size` is handed on (for [`Show::Always`] in any case, else only when it differs
    /// from the last one handed on), and if so records it as the last from `now`.
    fn shows(&mut self, show: Show, now: u64, size: (u16, u16), rgb: &[u8]) -> bool {
        // the panel's generation moves with every write, the same pixels rewritten too: only a changed picture goes
        if show != Show::Always && self.shown == size && self.shown_rgb.as_slice() == rgb {
            return false;
        }
        self.at = now;
        self.shown = size;
        self.shown_rgb.clear();
        self.shown_rgb.extend_from_slice(rgb);
        true
    }
}

impl<E: Opens> Phone<E> {
    /// Each display's newest frame of the session to the host ([`Host::frame`]) when `show`'s rule says it goes.
    pub(super) fn publish_frame<H: Host>(&mut self, h: &mut H, show: Show) {
        // stopped: its screen stands ([`Phone::settle_begin`])
        if self.settling() {
            return;
        }
        for f in self.s.frames() {
            let at = usize::from(f.display.0);
            if self.frames.len() <= at {
                self.frames.resize_with(at + 1, FrameOut::default);
            }
            let out = &mut self.frames[at];
            // a completed frame: the panel's generation moved since the last slice (at most one a slice, the newest),
            // handed on below when due and changed
            if out.made(f.generation) {
                self.stats.driver.frames_made += 1;
            }
            let now = h.wall_us();
            if !out.goes(show, now) || !out.shows(show, now, (f.width, f.height), f.rgb) {
                continue;
            }
            let header = FrameHeader {
                display: f.display.0,
                width: f.width,
                height: f.height,
                generation: f.generation,
                guest_us: self.s.status().guest_us,
            };
            let t = h.wall_us();
            h.frame(&header, f.rgb);
            self.stats.parts.draw_us += h.wall_us().saturating_sub(t);
            self.stats.driver.frames_sent += 1;
            self.tl.frame(t, header.guest_us, self.pacer.lag_us(header.guest_us, t));
        }
    }
}
