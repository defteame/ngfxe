// SPDX-License-Identifier: MPL-2.0

//! The lights' report to the page: the session's exact light changes
//! ([`Event::Lights`](ngfxe_emu_proto::api::Event::Lights), each with its step) folded per light over a window into its
//! level at the window's end (`now`), its highest (`peak`) and its mean over the window's guest time (`mean`), and
//! reported ([`LightsReport`], the protocol's `lights` event) at most every [`WINDOW_US`] of host time, and only while
//! something changed. A flash shorter than the window survives in the peak, a fade is one message (the mean), and an
//! idle phone's page hears nothing. The status keeps the display's and keypad's levels for the screen's dimming.
//!
//! The lights are the face's, in its order ([`Face::lights`](ngfxe_app_proto::face::Face::lights)). The windows are
//! host time and presentation only: nothing of them reaches the machine.

use ngfxe_app_proto::lights::{LightLevel, LightsReport};
use ngfxe_emu_proto::common::LightChange;
use ngfxe_emu_session::surface::Light;

/// The window: at most one report every 20 ms of the host's time.
pub(super) const WINDOW_US: u64 = 20_000;

/// The envelope of every light over the window since the last report.
#[derive(Clone, Debug, Default)]
pub(super) struct Envelope {
    /// The lights, by their names on the board, in the face's order.
    ids: Vec<&'static str>,
    /// Each light's level now.
    now: Vec<u8>,
    /// Its highest in the window.
    peak: Vec<u8>,
    /// The sum over the window of its level times the steps it held, up to [`Envelope::since`].
    area: Vec<u64>,
    /// The step since which its level has held.
    since: Vec<u64>,
    /// The window's first step.
    from: u64,
    /// Whether anything changed in the window.
    changed: bool,
    /// When the last report went, host microseconds.
    sent_at: Option<u64>,
}

impl Envelope {
    /// The envelope of `lights` as they are at `step` (the session's [`lights`](ngfxe_emu_session::Session::lights)),
    /// the window starting there with nothing changed.
    #[must_use]
    pub(super) fn new(lights: &[Light], step: u64) -> Envelope {
        let mut e = Envelope::default();
        e.restart(lights, step);
        e.changed = false;
        e
    }

    /// The lights as a restore left them at `step`: the window starts again there, and the next report says them.
    pub(super) fn restart(&mut self, lights: &[Light], step: u64) {
        self.ids = lights.iter().map(|l| l.id).collect();
        self.now = lights.iter().map(|l| l.level).collect();
        self.peak.clone_from(&self.now);
        self.area = vec![0; lights.len()];
        self.since = vec![step; lights.len()];
        self.from = step;
        self.changed = true;
    }

    /// One change of a light, at its step; a light not in the list is no light of the face's, and ignored.
    pub(super) fn change(&mut self, c: &LightChange) {
        let Some(i) = self.ids.iter().position(|id| *id == c.light) else {
            return;
        };
        let held = c.step.saturating_sub(self.since[i]);
        self.area[i] = self.area[i].saturating_add(u64::from(self.now[i]).saturating_mul(held));
        self.since[i] = self.since[i].max(c.step);
        self.now[i] = c.level;
        self.peak[i] = self.peak[i].max(c.level);
        self.changed = true;
    }

    /// The report due at `step` and the host's `wall_us`, if one is: something changed in the window, and the last
    /// report went [`WINDOW_US`] ago or more. The next window starts at `step`.
    pub(super) fn report(&mut self, step: u64, wall_us: u64) -> Option<LightsReport> {
        if !self.changed || self.sent_at.is_some_and(|t| wall_us.saturating_sub(t) < WINDOW_US) {
            return None;
        }
        let span = step.saturating_sub(self.from);
        let levels = (0..self.ids.len())
            .map(|i| {
                let area = self.area[i]
                    .saturating_add(u64::from(self.now[i]).saturating_mul(step.saturating_sub(self.since[i])));
                // a window of no guest time (paused, or a restore's): its mean is its level
                let mean = area
                    .checked_div(span)
                    .map_or(self.now[i], |m| u8::try_from(m).unwrap_or(u8::MAX));
                LightLevel {
                    now: self.now[i],
                    peak: self.peak[i],
                    mean,
                }
            })
            .collect();
        self.from = step;
        for i in 0..self.ids.len() {
            self.area[i] = 0;
            self.since[i] = step;
            self.peak[i] = self.now[i];
        }
        self.changed = false;
        self.sent_at = Some(wall_us);
        Some(LightsReport { levels })
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_emu_session::surface::{Light, LightKind};

    use super::*;

    fn lights() -> Vec<Light> {
        let l = |id, kind| Light {
            id,
            kind,
            level: 0,
            rgb: None,
        };
        Vec::from([
            l("display", LightKind::Display),
            l("grip.upper-left.red", LightKind::Signal),
        ])
    }

    fn change(step: u64, light: &str, level: u8) -> LightChange {
        LightChange {
            step,
            light: String::from(light),
            level,
        }
    }

    fn levels(r: &LightsReport) -> Vec<(u8, u8, u8)> {
        r.levels.iter().map(|l| (l.now, l.peak, l.mean)).collect()
    }

    /// A flash shorter than the window is its peak; a level held half the window is half its mean; a report goes at
    /// most every window of host time, and none while nothing changed.
    #[test]
    fn the_envelope_keeps_a_flash_and_a_fade_and_paces_the_reports() {
        let mut e = Envelope::new(&lights(), 1000);
        assert!(e.report(2000, 0).is_none(), "nothing changed");
        // a flash: on at 1100, off at 1110, within a window of 1000 steps
        e.change(&change(1100, "grip.upper-left.red", 100));
        e.change(&change(1110, "grip.upper-left.red", 0));
        // the display on for the window's second half
        e.change(&change(1500, "display", 80));
        let r = e.report(2000, 50_000).expect("a change, the first report");
        assert_eq!(levels(&r), [(80, 80, 40), (0, 100, 1)]);
        // the next window: a change, but less than 20 ms of host time since the last report
        e.change(&change(2100, "display", 40));
        assert!(e.report(2200, 60_000).is_none(), "10 ms after the last");
        let r = e.report(3000, 70_000).expect("20 ms after");
        assert_eq!(
            levels(&r),
            [(40, 80, 44), (0, 0, 0)],
            "the window from 2000: 80 for 100 steps, 40 for 900"
        );
        assert!(e.report(4000, 200_000).is_none(), "nothing since");
        // a restore: the next report says the lights as restored, whatever the time
        let mut restored = lights();
        restored[1].level = 30;
        e.restart(&restored, 900);
        let r = e.report(900, 200_001).expect("after a restore");
        assert_eq!(levels(&r), [(0, 0, 0), (30, 30, 30)]);
        // a light not the face's is none of its business
        e.change(&change(950, "torch", 100));
        assert!(e.report(1000, 300_000).is_none());
    }
}
