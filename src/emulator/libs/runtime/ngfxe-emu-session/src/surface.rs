// SPDX-License-Identifier: MPL-2.0

//! What a running phone shows (its panel, lights, network, media, sound streams, microphones and cameras) and the
//! inspectors its nodes register, for every frontend. Each part is read through `PhoneIo` from the node that has it,
//! found through the assembly's `BoardSurface`, so a frontend names no node, model or chip. The view types are the
//! framework's (`ngfxe_emu_core::surface`, `ngfxe_emu_core::inspect`), re-exported so that frontends reach only the
//! runtime.

use alloc::string::String;
use alloc::vec::Vec;

pub use ngfxe_emu_core::inspect::{Inspection, InspectorInfo, InspectorKind, Register, names};
pub use ngfxe_emu_core::surface::{
    BuzzerTone, Call, Camera, Headset, IoError, Light, LightKind, MediaHandle, MediaView, MicStats, Microphone,
    Network, Panel, PositionRequest, ReadAt, SimHolder, SoundStream, Supply, Tone, Vibra, read_whole,
};

use ngfxe_assembly::AnyNode;
use ngfxe_desc::{Connector, KeyFunction, PenPace, Pose};
use ngfxe_emu_core::surface::PhoneIo;
use ngfxe_emu_proto::common::{DisplayId, MediaSlot};

use crate::Session;

/// An inspector of the machine, by its place on the board.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Inspector {
    /// Where it is on the board: `<node id>.<local path>` (`upp.dsp`, the UPP node's DSP slot).
    pub path: String,
    /// What its node lists.
    pub info: InspectorInfo,
}

impl Session {
    /// The front panel (output power, the tone and the vibra, the supply, the headset, the SIM holder), each part from
    /// the node that has it.
    #[must_use]
    pub fn panel(&self) -> Panel {
        self.assembled.machine.panel()
    }

    /// The board's connectors (`Board::connectors`), in the order a frontend lists them.
    #[must_use]
    pub fn connectors(&self) -> &'static [Connector] {
        self.assembled.resolved.board.connectors
    }

    /// What is in each of the board's connectors, in order: the connector's id and the id of the accessory in it
    /// (`None`: empty). Read from the machine's state now, as [`Session::panel`] has it: an identified accessory on the
    /// Pop-Port's line by the identity it reports, else a pin accessory when its plug key's level says so (the charger
    /// by the supply, a headset by the headset's part, the SIM card by the holder). A restored snapshot thus brings
    /// back what was attached. A basic headset beside an identified accessory (one wire, the model's) is reported by
    /// the panel's `headset`.
    #[must_use]
    pub fn attached(&self) -> Vec<(&'static str, Option<&'static str>)> {
        attached_on(self.connectors(), &self.panel())
    }

    /// The positions a person brings the phone in (`Board::poses`), the one a person starts it in first.
    #[must_use]
    pub fn poses(&self) -> &'static [Pose] {
        self.assembled.resolved.board.poses
    }

    /// How the phone's software reads its touch screen (`Board::pen_pace`), which a touch given to it has to keep to;
    /// `None` where no display takes touch.
    #[must_use]
    pub fn pen_pace(&self) -> Option<PenPace> {
        self.assembled.resolved.board.pen_pace()
    }

    /// The position the phone is in now, by its place in [`Session::poses`]: read from the switch the machine has, so a
    /// restored snapshot brings back its own. `None` for a phone of one shape, which has no such switch.
    #[must_use]
    pub fn pose(&self) -> Option<usize> {
        let ids = self.assembled.surface.nodes();
        self.poses().iter().position(|p| {
            p.at.is_some_and(|at| {
                let node = ids.iter().position(|n| *n == at.node);
                let node = node.and_then(|n| self.assembled.machine.nodes().get(n));
                node.and_then(|n| n.switch(at.switch)) == Some(at.position)
            })
        })
    }

    /// The display a person looks at now, by its place among the machine's: the first of those seen in the phone's
    /// position, a clamshell's cover while it is closed; the main one on a phone of one shape.
    #[must_use]
    pub fn display_seen(&self) -> DisplayId {
        let seen = self.pose().and_then(|at| self.poses().get(at)?.displays.first());
        DisplayId(seen.copied().unwrap_or_default())
    }

    /// How brightly the display a person looks at now is lit, percent: the light behind it in the phone's position,
    /// against the level a new phone's software lights it at ([`PoseLight`](ngfxe_desc::PoseLight)). `None` where the
    /// board tells of no such level: the display's light is as [`Session::lights`] has it.
    #[must_use]
    pub fn light_seen(&self) -> Option<u8> {
        // a phone of one position has no switch to tell of it
        let only = || (self.poses().len() == 1).then_some(0);
        let light = self.poses().get(self.pose().or_else(only)?)?.light.value()?;
        Light::level_of(&self.lights(), light.of).map(|level| light.seen(level))
    }

    /// The phone's lights as lit now, in the board's order (such as the display's and the keypad's).
    #[must_use]
    pub fn lights(&self) -> Vec<Light> {
        self.assembled.machine.lights().into_iter().map(|(_, l)| l).collect()
    }

    /// The network as the phone's radio sees it; `None` for a phone without one.
    #[must_use]
    pub fn network(&self) -> Option<Network> {
        self.assembled.machine.nodes().iter().find_map(AnyNode::network)
    }

    /// Whether the phone has yet to get the operator's settings, so the network should send them by itself the next time
    /// it runs (`CellOptions::settings`). With no internet to set up it is what the session started with: nothing was
    /// sent.
    #[must_use]
    pub fn settings_due(&self) -> bool {
        self.assembled
            .machine
            .nodes()
            .iter()
            .find_map(AnyNode::settings_due)
            .unwrap_or(self.options.net.cell.settings)
    }

    /// How often the phone's DSPs have left out an instruction whose effect is not known ([`PhoneIo::left_out`]): a
    /// sound or a film may be wrong then. It counts since the machine's start, also in one opened from a snapshot: the
    /// count is part of it. `None` while they have left out none.
    #[must_use]
    pub fn left_out(&self) -> Option<u64> {
        sum_left_out(self.assembled.machine.nodes().iter().map(AnyNode::left_out))
    }

    /// Whether the run ended because the DSP that makes the phone's sounds stopped for good
    /// ([`PhoneIo::sound_stopped`]): `RunEnd::ModelStop` has its report.
    #[must_use]
    pub fn sound_stopped(&self) -> bool {
        self.assembled.machine.nodes().iter().any(AnyNode::sound_stopped)
    }

    /// The phone's own connections that the host carries (`Event::RelayAsk`), by id, as the machine has them now. After a
    /// load, or a start from a snapshot, the host has none of them: a frontend answers each with
    /// `RelayFailure::Gone`, or the phone waits for it until its idle limit.
    #[must_use]
    pub fn relay_links(&self) -> Vec<u32> {
        let nodes = self.assembled.machine.nodes().iter();
        nodes.flat_map(AnyNode::relay_links).collect()
    }

    /// The phone's sound streams, each with its name and format, in the order the session renders them.
    #[must_use]
    pub fn sounds(&self) -> Vec<SoundStream> {
        let m = &self.assembled.machine;
        (0..m.sounds()).filter_map(|i| m.sound(i)).map(|(_, _, s)| s).collect()
    }

    /// The phone's microphones now, each with its name and format, in the machine's order; live sources feed the
    /// first.
    #[must_use]
    pub fn microphones(&self) -> Vec<Microphone> {
        let m = &self.assembled.machine;
        (0..m.microphones())
            .filter_map(|i| m.microphone(i))
            .map(|(_, _, mic)| mic)
            .collect()
    }

    /// The phone's cameras, each with its name and sensor raster, in the machine's order; live sources feed the
    /// first.
    #[must_use]
    pub fn cameras(&self) -> Vec<Camera> {
        let m = &self.assembled.machine;
        (0..m.cameras())
            .filter_map(|i| m.camera(i))
            .map(|(_, _, c)| c)
            .collect()
    }

    /// The phone's media now, each under its slot (`upp.nor`), in the machine's order: what a frontend keeps of a phone
    /// between sessions. Each is a view read on demand ([`MediaView`]: its length, a range, its pages), never a slice
    /// of the whole.
    #[must_use]
    pub fn media(&self) -> Vec<(MediaSlot, MediaView<'_>)> {
        self.assembled
            .machine
            .media()
            .into_iter()
            .map(|(n, m)| (MediaSlot(self.assembled.surface.qualify(n, m.name)), m))
            .collect()
    }

    /// The inspectors the machine's nodes have now, in node order.
    #[must_use]
    pub fn inspectors(&self) -> Vec<Inspector> {
        self.assembled
            .machine
            .inspectors()
            .into_iter()
            .map(|(n, info)| Inspector {
                path: self.assembled.surface.qualify(n, info.at),
                info,
            })
            .collect()
    }

    /// Reads the inspector `name` at `path` (`upp.dsp`); `None` when there is none there now.
    #[must_use]
    pub fn inspect(&self, path: &str, name: &str) -> Option<Inspection> {
        let (node, at) = self.assembled.surface.resolve(path)?;
        self.assembled.machine.inspect(node, at, name)
    }

    /// Reads every inspector named `name` ([`names`]) the machine has now, each with its path, in node order.
    #[must_use]
    pub fn inspect_all(&self, name: &str) -> Vec<(String, Inspection)> {
        self.inspectors()
            .into_iter()
            .filter(|i| i.info.name == name)
            .filter_map(|i| {
                let found = self.inspect(&i.path, name)?;
                Some((i.path, found))
            })
            .collect()
    }

    /// What `pick` makes of the first reading it takes, in node order, from an inspector named `name` (a DSP slot's
    /// translator profile as bytes, a report as text, a mixer's pitch among its counters); `None` if it takes none.
    #[must_use]
    pub fn inspect_first<T>(&self, name: &str, pick: impl FnMut(Inspection) -> Option<T>) -> Option<T> {
        self.inspect_all(name).into_iter().map(|(_, i)| i).find_map(pick)
    }
}

/// The sum of the nodes' counts ([`Session::left_out`]); `None` for nothing left out, and where no node counts.
fn sum_left_out(nodes: impl Iterator<Item = Option<u64>>) -> Option<u64> {
    Some(nodes.flatten().fold(0, u64::saturating_add)).filter(|n| *n > 0)
}

/// Whether the plug key of `function` is in on `panel`, as the part its level shows (the supply's charger, the
/// headset's presence, the SIM holder's card, the USB connector's cable). `false` for a function no part shows.
fn plugged(function: KeyFunction, panel: &Panel) -> bool {
    match function {
        KeyFunction::Charger => panel.supply.is_some_and(|s| s.charger),
        KeyFunction::Headset => panel.headset.is_some_and(|h| h.present),
        KeyFunction::SimOut => panel.sim == Some(SimHolder::In),
        KeyFunction::UsbCable => panel.usb == Some(true),
        _ => false,
    }
}

/// What is in each of `connectors` on `panel` ([`Session::attached`]): the identified accessory on its line, by the
/// identity it reports, else the first accessory it takes whose plug is in.
fn attached_on(connectors: &'static [Connector], panel: &Panel) -> Vec<(&'static str, Option<&'static str>)> {
    connectors
        .iter()
        .map(|c| {
            let on_line = c
                .options
                .iter()
                .find(|a| a.kind.identity().is_some_and(|id| panel.accessory == Some(id.word())));
            let inside = on_line
                .or_else(|| {
                    c.options
                        .iter()
                        .find(|a| a.kind.function().is_some_and(|f| plugged(f, panel)))
                })
                .map(|a| a.id);
            (c.id, inside)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_emu_core::surface::{Headset, Supply};

    /// The nodes' counts are one; a node that counts none, and a count of 0, say nothing.
    #[test]
    fn what_is_left_out_is_told_once_there_is_something() {
        let sum = |nodes: &[Option<u64>]| sum_left_out(nodes.iter().copied());
        assert_eq!([sum(&[]), sum(&[None]), sum(&[None, Some(0)])], [None; 3]);
        assert_eq!(sum(&[None, Some(3)]), Some(3));
        assert_eq!(sum(&[Some(2), Some(3)]), Some(5));
    }

    /// What is attached is read from the panel (the charger by the supply, a headset by its part, the SIM card by its
    /// holder), on the reference boards' three connectors, in order.
    #[test]
    fn what_is_attached_is_the_panels() {
        let board = ngfxe_catalogue::CATALOGUE.boards().next().expect("a board");
        let none = Panel::default();
        assert_eq!(
            attached_on(board.connectors, &none),
            [("charger-jack", None), ("pop-port", None), ("sim", None)]
        );
        let all = Panel {
            supply: Some(Supply {
                charger: true,
                ..Supply::default()
            }),
            headset: Some(Headset {
                present: true,
                hook: false,
            }),
            sim: Some(SimHolder::In),
            ..Panel::default()
        };
        assert_eq!(
            attached_on(board.connectors, &all),
            [
                ("charger-jack", Some("charger")),
                ("pop-port", Some("headset")),
                ("sim", Some("sim-card"))
            ]
        );
        let out = Panel {
            sim: Some(SimHolder::Out),
            ..Panel::default()
        };
        assert_eq!(attached_on(board.connectors, &out)[2], ("sim", None));
        // a car kit on the Pop-Port's line beside a basic headset: the car kit; the panel reports the headset
        let both = Panel {
            accessory: Some((2 << 10) | (1 << 5) | 1),
            ..all
        };
        assert_eq!(attached_on(board.connectors, &both)[1], ("pop-port", Some("car-kit")));
    }
}
