// SPDX-License-Identifier: MPL-2.0

//! What the window shows of a running machine (the status strip): the session's status, then the outputs and the
//! machine around them (charger and charge switch, headset and its button, SIM holder, VBAT by the default calibration
//! or the cell's charge, the network's registration, level and name, and the call). Read only, at the top of a step,
//! beside the session.
//!
//! The session's `Status` carries what every frontend needs; the finer details (light and vibra levels, the charge
//! switch, the call's party) are the user's surface as the session reads it from the node that answers each part
//! ([`Session::panel`], [`Session::lights`], [`Session::network`]: `PhoneIo`'s read side); the app reads no node. Each
//! part is read on its own: a part no node answers leaves its fields as they are and takes no other part with it.
//!
//! The compass (`PhoneStatus::compass`) is the first compass inspector's activity ([`names::COMPASS`]: off,
//! calibrating, measuring). The tone's pitch (`PhoneStatus::sound_hz`) is not part of the surface but a sound model's
//! own: read from the first sound model inspector that lists one ([`names::SOUND_PITCH`]: the UPP's mixer,
//! `upp.audio`); 0 when none is named, which the page shows as "playing".

use ngfxe_emu_proto::payload::{PowerState, RunEnd};
use ngfxe_emu_session::surface::{
    Call, Inspection, Light, LightKind, Network, Panel, PositionRequest, SimHolder, names,
};
use ngfxe_emu_session::{Session, Status};

use ngfxe_app_model::command::{Notice, PhoneState};
use ngfxe_app_proto::status::{CallView, CompassView, NetView, PhoneStatus, SimHolder as SimView};

/// What is said when the network gave a call up (`Network::calls_lost`, `before` and `now`): it counts from 0 again in
/// another machine, which says nothing.
pub(super) fn call_lost(before: u32, now: u32) -> Option<Notice> {
    (now > before).then(|| {
        Notice::error(
            "The call did not reach the phone, which may be busy with a message or a page. Call again in a few seconds.",
        )
    })
}

/// What a run's end leaves the phone in, in words. `sound`: the processor that makes its sounds stopped, which ended it
/// ([`Session::sound_stopped`]); the page has its own words for that, whatever the model reports.
pub(super) fn ended_state(why: RunEnd, sound: bool) -> PhoneState {
    PhoneState::Ended(match why {
        RunEnd::ModelStop(w) if sound => return PhoneState::SoundStopped(w),
        RunEnd::ModelStop(w) | RunEnd::Halted(w) => w,
        RunEnd::NothingWakes => "the phone is off and nothing can switch it on".to_owned(),
        RunEnd::Scenario { passed } => format!("the scenario ended ({})", if passed { "pass" } else { "fail" }),
        RunEnd::FbusScript => "the FBUS script is done".to_owned(),
    })
}

/// Whether the display in sight has shown a picture since the phone was switched on ([`PhoneStatus::drawn`]), looked at
/// with each status.
#[derive(Default)]
pub(super) struct Drawn {
    /// The replay epoch the answer is of: another machine (a snapshot loaded) is looked at anew.
    epoch: u32,
    /// The displays that have, a bit each by the display's number.
    drawn: u32,
    /// The display last looked at with no picture in it, and its panel's generation then.
    blank: Option<(u8, u64)>,
}

impl Drawn {
    /// The answer for the machine of `epoch` as it is now: whether its outputs have power, and the `frame` of the
    /// display in sight (its number, the panel's generation and the pixels, RGB).
    pub(super) fn look(&mut self, epoch: u32, powered: bool, frame: Option<(u8, u64, &[u8])>) -> bool {
        if !powered || self.epoch != epoch {
            *self = Drawn {
                epoch,
                ..Drawn::default()
            };
        }
        let Some((display, generation, rgb)) = frame else {
            return false;
        };
        let bit = 1u32.checked_shl(display.into()).unwrap_or_default();
        if powered && self.drawn & bit == 0 && self.blank != Some((display, generation)) {
            if pictured(rgb) {
                self.drawn |= bit;
            }
            self.blank = Some((display, generation));
        }
        self.drawn & bit != 0
    }
}

/// Whether the pixels `rgb` are of more than one colour: a display just switched on, or cleared, is of one.
fn pictured(rgb: &[u8]) -> bool {
    let mut pixels = rgb.chunks_exact(3);
    pixels.next().is_some_and(|first| pixels.any(|p| p != first))
}

/// A call as the status names it.
fn call_view(c: Call) -> CallView {
    match c {
        Call::None => CallView::None,
        Call::Ringing => CallView::Ringing,
        Call::Calling => CallView::Calling,
        Call::Active => CallView::Active,
        Call::Held => CallView::Held,
        Call::Clearing => CallView::Clearing,
    }
}

/// What the app says when a position request is over: `now` is what became of it, `before` what it was at the last look.
/// Only one that waited ends: a phone just opened, or restored, tells what it kept.
pub(super) fn position_said(before: PositionRequest, now: PositionRequest) -> Option<Notice> {
    if before != PositionRequest::Waits {
        return None;
    }
    let said = match now {
        PositionRequest::None | PositionRequest::Waits => return None,
        PositionRequest::Allowed => Notice::info("Position request: allowed on the phone"),
        PositionRequest::Refused => Notice::info("Position request: refused on the phone"),
        PositionRequest::Shown => Notice::info("Position request: shown on the phone"),
        PositionRequest::NobodyAllowed => Notice::info("Position request: nobody answered, so it was allowed"),
        PositionRequest::NobodyRefused => Notice::info("Position request: nobody answered, so it was refused"),
        PositionRequest::Unreached => Notice::error("The position request did not reach the phone"),
        PositionRequest::NotTaken => Notice::error("The phone's software takes no position requests"),
    };
    Some(said.as_late())
}

/// The status of the machine behind `s`; the pacing fields (`speed_pct`, `paused`, `fast`) and the keys down are the
/// driver's to fill.
#[must_use]
pub(super) fn phone_status(s: &Session) -> PhoneStatus {
    let mut out = status_of(&s.status(), &s.panel(), &s.lights(), s.network(), pitch(s));
    // what is in each connector, by the board's: the face lists them in the same order
    out.attached = s
        .attached()
        .into_iter()
        .map(|(_, inside)| inside.map(String::from))
        .collect();
    if let Some(level) = s.light_seen() {
        out.display_light = level;
    }
    out.pose = s.pose().and_then(|p| u32::try_from(p).ok());
    out.telephone = s.telephone();
    out.switched_off = s.switched_off();
    out.compass = compass_view(compass(s));
    out.second_core_ms = s
        .inspect_all(names::SECOND_CORE)
        .into_iter()
        .filter_map(|(_, i)| second_core_ms(i))
        .reduce(u64::saturating_add);
    out.dsp_left_out = s.left_out();
    out
}

/// How long a processor of the phone has run on a second core, from its inspector's counters ([`names::SECOND_CORE`]).
fn second_core_ms(i: Inspection) -> Option<u64> {
    match i {
        Inspection::Counters(c) => c.iter().find(|(k, _)| *k == names::SECOND_CORE_MS).map(|(_, v)| *v),
        _ => None,
    }
}

/// The compass part's activity: its inspector's counter ([`names::COMPASS`]), `None` where no node lists one.
fn compass(s: &Session) -> Option<u64> {
    s.inspect_first(names::COMPASS, |i| match i {
        Inspection::Counters(c) => c.iter().find(|(k, _)| *k == names::COMPASS_ACTIVITY).map(|(_, v)| *v),
        _ => None,
    })
}

/// The compass as the status shows it, from its part's activity (0 off, 1 calibrating, 2 measuring).
fn compass_view(activity: Option<u64>) -> CompassView {
    match activity {
        None => CompassView::None,
        Some(0) => CompassView::Off,
        Some(1) => CompassView::Calibrating,
        Some(_) => CompassView::Measuring,
    }
}

/// The tone's pitch, hertz: the first sound model inspector that names one ([`names::SOUND_PITCH`]); `None` where no
/// node lists one.
fn pitch(s: &Session) -> Option<u32> {
    s.inspect_first(names::SOUND_PITCH, |i| match i {
        Inspection::Counters(c) => c
            .iter()
            .find(|(k, _)| *k == names::PITCH_HZ)
            .and_then(|(_, hz)| u32::try_from(*hz).ok()),
        _ => None,
    })
}

/// The status from the session's own and the surface's parts, each read on its own, and the tone's pitch. The order
/// follows the fields' dependence: whether the outputs have power first, since the network's registration shows only
/// while they do.
fn status_of(
    st: &Status,
    panel: &Panel,
    lights: &[Light],
    network: Option<Network>,
    pitch: Option<u32>,
) -> PhoneStatus {
    let mut out = PhoneStatus {
        powered: st.power == PowerState::On,
        guest_ms: st.guest_us / 1000,
        steps: st.steps,
        charger: st.plugs.charger,
        headset: st.plugs.headset,
        usb_cable: st.plugs.usb,
        vibra: st.vibra,
        net: if !st.network.cell {
            NetView::Off
        } else if st.network.registered {
            NetView::Registered
        } else {
            NetView::Searching
        },
        ..PhoneStatus::default()
    };
    out.sim = match panel.sim {
        Some(SimHolder::In) => SimView::In,
        Some(SimHolder::Out) => SimView::Out,
        _ => SimView::None,
    };
    if let Some(powered) = panel.powered {
        out.powered = powered;
    }
    if let Some(level) = Light::level_of(lights, LightKind::Display) {
        out.display_light = level;
    }
    if let Some(level) = Light::level_of(lights, LightKind::Keypad) {
        out.keypad_light = level;
    }
    if let Some(v) = panel.vibra {
        out.vibra = v.on;
        out.vibra_level = v.level;
    }
    if let Some(t) = panel.tone {
        out.sound = t.on;
    }
    if let Some(hz) = pitch {
        out.sound_hz = hz;
    }
    if let Some(p) = panel.supply {
        out.charging = out.charger && p.charging;
        out.vbat_mv = p.battery_mv;
        if let Some(c) = p.cell_permille {
            out.battery_cell = true;
            out.battery_permille = c;
        }
    }
    if let Some(h) = panel.headset {
        out.hook = h.hook;
    }
    match network {
        Some(n) if n.cell => {
            out.net = if out.powered && n.registered {
                NetView::Registered
            } else {
                NetView::Searching
            };
            out.net_dbm = n.rx_dbm;
            out.net_name = n.name;
            out.call = call_view(n.call);
            out.call_peer = n.peer;
            out.other_call = call_view(n.other);
            out.other_call_peer = n.other_peer;
            out.takes_positions = n.takes_positions;
        }
        _ => {
            out.net = NetView::Off;
            out.takes_positions = Some(false);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_emu_proto::payload::Plugs;
    use ngfxe_emu_session::surface::{Headset, Supply, Tone, Vibra};

    #[test]
    fn a_run_a_stopped_sound_processor_ended_is_told_from_the_others() {
        let report = || String::from("the application processor's DSP: stop at 010000h");
        let stopped = ended_state(RunEnd::ModelStop(report()), true);
        assert_eq!(stopped, PhoneState::SoundStopped(report()));
        assert!(stopped.failed(), "the window with the log and the ways to go on");
        assert_eq!(
            ended_state(RunEnd::ModelStop(report()), false),
            PhoneState::Ended(report())
        );
        let off = ended_state(RunEnd::NothingWakes, false);
        assert_eq!(
            off,
            PhoneState::Ended("the phone is off and nothing can switch it on".into())
        );
    }

    /// A running phone as the session's status has it: on, a charger, a headset and a USB cable in.
    fn running() -> Status {
        Status {
            steps: 7,
            guest_us: 5_000,
            power: PowerState::On,
            plugs: Plugs {
                charger: true,
                headset: true,
                sim: true,
                usb: true,
            },
            ..Status::default()
        }
    }

    /// The supply, the headset and the SIM holder of a phone whose battery charges and whose headset's button is held.
    fn rest_of_the_panel() -> Panel {
        Panel {
            supply: Some(Supply {
                rails: true,
                charger: true,
                charging: true,
                battery_mv: 3_900,
                cell_permille: Some(640),
            }),
            headset: Some(Headset {
                present: true,
                hook: true,
            }),
            sim: Some(SimHolder::In),
            ..Panel::default()
        }
    }

    /// A cell the phone registered with, a call up.
    fn a_call() -> Network {
        Network {
            cell: true,
            registered: true,
            rx_dbm: -70,
            name: String::from("a net"),
            call: Call::Active,
            peer: String::from("+15551234"),
            other: Call::Held,
            other_peer: String::from("+15559999"),
            calls_lost: 0,
            takes_positions: Some(true),
            programs_wait: false,
            time_due: false,
            data: false,
            position: PositionRequest::Waits,
        }
    }

    /// The display's pixels: `n` black ones, the last of them `last`.
    fn pixels(n: usize, last: [u8; 3]) -> Vec<u8> {
        let mut rgb = vec![0; 3 * (n - 1)];
        rgb.extend(last);
        rgb
    }

    /// A phone has drawn from its first picture of more than one colour, until it is switched off.
    #[test]
    fn a_phone_has_drawn_from_its_first_picture_until_it_is_off() {
        let (blank, picture) = (pixels(4, [0; 3]), pixels(4, [0, 0, 8]));
        let white = [0xFF; 12];
        let mut d = Drawn::default();
        assert!(!d.look(1, false, Some((0, 1, &picture))), "off");
        assert!(!d.look(1, true, None), "no display's picture yet");
        assert!(!d.look(1, true, Some((0, 1, &blank))));
        assert!(!d.look(1, true, Some((0, 2, &white))), "cleared");
        assert!(d.look(1, true, Some((0, 3, &picture))));
        assert!(d.look(1, true, Some((0, 4, &blank))), "it drew before");
        assert!(!d.look(1, false, Some((0, 4, &blank))), "off again");
        assert!(!d.look(1, true, Some((0, 4, &blank))), "on, and dark");
        assert!(d.look(1, true, Some((0, 5, &picture))));
    }

    /// Of a phone with two displays, each has drawn by its own picture: the one in sight answers.
    #[test]
    fn a_phone_s_displays_have_drawn_each_by_its_own_picture() {
        let (blank, picture) = (pixels(4, [0; 3]), pixels(4, [0, 0, 8]));
        let mut d = Drawn::default();
        assert!(d.look(1, true, Some((0, 3, &picture))));
        assert!(!d.look(1, true, Some((1, 3, &blank))), "the other is dark still");
        assert!(d.look(1, true, Some((0, 4, &blank))), "the first drew before");
        assert!(d.look(1, true, Some((1, 4, &picture))));
        assert!(!d.look(1, false, Some((0, 4, &picture))), "off, both");
        assert!(!d.look(1, true, Some((1, 4, &blank))), "on, and dark");
    }

    /// Another machine (a snapshot loaded) is looked at anew, by the picture it holds.
    #[test]
    fn a_machine_restored_has_drawn_by_the_picture_it_holds() {
        let (blank, picture) = (pixels(4, [0; 3]), pixels(4, [9, 0, 0]));
        let mut d = Drawn::default();
        assert!(d.look(1, true, Some((0, 7, &picture))));
        assert!(!d.look(2, true, Some((0, 7, &blank))), "restored dark");
        assert!(d.look(3, true, Some((0, 7, &picture))), "restored with its picture");
    }

    /// A call the network gave up is said once; the count of a machine begun anew is no call.
    #[test]
    fn a_call_given_up_is_said_once() {
        let n = call_lost(1, 2).expect("said");
        assert!(n.error && n.text.starts_with("The call did not reach the phone"));
        assert_eq!((call_lost(2, 2), call_lost(2, 0)), (None, None));
    }

    /// A request that waited is said once when it is over, and nothing else is.
    #[test]
    fn a_position_request_is_said_when_it_ends() {
        use PositionRequest as P;
        let said = |a, b| position_said(a, b).map(|n| (n.text, n.error, n.late));
        for (now, words, error) in [
            (P::Allowed, "Position request: allowed on the phone", false),
            (P::Refused, "Position request: refused on the phone", false),
            (
                P::NobodyAllowed,
                "Position request: nobody answered, so it was allowed",
                false,
            ),
            (
                P::NobodyRefused,
                "Position request: nobody answered, so it was refused",
                false,
            ),
            (P::Unreached, "The position request did not reach the phone", true),
            (P::NotTaken, "The phone's software takes no position requests", true),
        ] {
            assert_eq!(said(P::Waits, now), Some((String::from(words), error, true)));
            assert_eq!(said(now, now), None);
            assert_eq!(said(P::None, now), None);
        }
        assert_eq!(said(P::None, P::Waits), None);
        assert_eq!(said(P::Waits, P::Waits), None);
    }

    /// Each surface part is read on its own: a phone whose nodes answer nothing of the outputs (power, a light, the
    /// vibra, the tone) still shows its supply, headset and network; what is not answered stays as the session's status
    /// has it.
    #[test]
    fn a_phone_with_no_outputs_still_shows_its_supply_its_headset_and_its_network() {
        let s = status_of(&running(), &rest_of_the_panel(), &[], Some(a_call()), None);
        assert!(
            s.powered,
            "the session's power state stands where no node answers the outputs' power"
        );
        assert_eq!(
            (s.display_light, s.keypad_light, s.vibra, s.vibra_level),
            (0, 0, false, 0)
        );
        assert_eq!((s.sound, s.sound_hz), (false, 0));
        // the supply, the headset, the SIM holder
        assert!(s.charger && s.charging && s.battery_cell);
        assert_eq!((s.vbat_mv, s.battery_permille), (3_900, 640));
        assert!(s.headset && s.hook);
        assert_eq!(s.sim, SimView::In);
        // the network and the call
        assert_eq!(
            (s.net, s.net_dbm, s.net_name.as_str()),
            (NetView::Registered, -70, "a net")
        );
        assert_eq!((s.call, s.call_peer.as_str()), (CallView::Active, "+15551234"));
        assert_eq!(
            (s.other_call, s.other_call_peer.as_str()),
            (CallView::Held, "+15559999")
        );
        assert_eq!(s.takes_positions, Some(true));
        assert_eq!((s.steps, s.guest_ms), (7, 5));
    }

    /// The parts each on its own: the outputs answered and nothing else; a light of one kind and not the other; the
    /// outputs' power going before the network (a phone whose outputs lost power shows no registration).
    #[test]
    fn each_part_fills_its_own_fields() {
        let light = |id, kind, level| Light {
            id,
            kind,
            level,
            rgb: None,
        };
        let outputs = Panel {
            powered: Some(false),
            tone: Some(Tone { on: true }),
            vibra: Some(Vibra { on: true, level: 9 }),
            ..Panel::default()
        };
        let s = status_of(
            &running(),
            &outputs,
            &[light("keypad", LightKind::Keypad, 60)],
            Some(a_call()),
            Some(440),
        );
        assert!(!s.powered, "the outputs' power is the node's answer");
        assert_eq!((s.display_light, s.keypad_light), (0, 60));
        assert_eq!((s.vibra, s.vibra_level, s.sound, s.sound_hz), (true, 9, true, 440));
        assert_eq!(s.net, NetView::Searching, "registered, the outputs without power");
        // nothing of the supply, the headset's button or the SIM holder: the session's plugs alone
        assert!(s.charger && s.headset && s.usb_cable && !s.charging && !s.hook && !s.battery_cell);
        assert_eq!((s.vbat_mv, s.sim), (0, SimView::None));
        // no radio: the network is off, whatever the session's status says of a cell
        let mut st = running();
        st.network.cell = true;
        let s = status_of(
            &st,
            &Panel::default(),
            &[light("display", LightKind::Display, 100)],
            None,
            None,
        );
        assert_eq!((s.net, s.display_light, s.keypad_light), (NetView::Off, 100, 0));
        // a pitch named with no tone answered: the pitch is the sound model's own, shown as named
        let s = status_of(&running(), &Panel::default(), &[], None, Some(1_000));
        assert_eq!((s.sound, s.sound_hz), (false, 1_000));
        assert_eq!(s.call, CallView::None);
    }

    #[test]
    fn calls_read_as_the_status_names_them() {
        assert_eq!(call_view(Call::Ringing), CallView::Ringing);
        assert_eq!(call_view(Call::Calling), CallView::Calling);
        assert_eq!(call_view(Call::Active), CallView::Active);
        assert_eq!(call_view(Call::Clearing), CallView::Clearing);
        assert_eq!(call_view(Call::None), CallView::None);
    }

    /// The time on a second core is its inspector's counter of that name, and no other's.
    #[test]
    fn the_time_on_a_second_core_is_its_counter() {
        let counters = vec![("other", 7), (names::SECOND_CORE_MS, 42_000)];
        assert_eq!(second_core_ms(Inspection::Counters(counters)), Some(42_000));
        assert_eq!(second_core_ms(Inspection::Counters(vec![("other", 7)])), None);
        assert_eq!(second_core_ms(Inspection::Text(String::from("42"))), None);
    }

    /// The compass as its part's activity says: none where no node has one, else off, calibrating or measuring.
    #[test]
    fn the_compass_is_its_part_s_activity() {
        assert_eq!(
            [None, Some(0), Some(1), Some(2)].map(compass_view),
            [
                CompassView::None,
                CompassView::Off,
                CompassView::Calibrating,
                CompassView::Measuring
            ]
        );
    }
}
