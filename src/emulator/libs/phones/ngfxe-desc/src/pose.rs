// SPDX-License-Identifier: MPL-2.0

//! The positions a person brings a phone in (L7): a lid open or closed, as a switch of a node tells the phone's
//! software, with how the phone is held in each and what a person sees and reaches.
//!
//! **The board lists them** ([`Board::poses`](crate::board::Board::poses)), the one a person starts the phone in
//! first: the order alone says it. A phone that opens and closes lists one for each position of its switch; the machine
//! keeps the position, and the phone's own software lights its displays and lets its keys through by it. A phone of one
//! shape lists none, or a single one without a switch if a person holds it sideways. So how it is held, the displays and
//! the keys here change nothing in the machine: they tell a frontend how to show the phone, what to draw and which keys
//! a finger finds. They are not in the board's digest (`crate::digest`), like its connectors.
//!
//! **What is kept names a position by its id** ([`Pose::id`]) or has the switch as it stood: a replay log, a skin's
//! view, a page's sizes; a snapshot. A place in the list is told by a running program to another and is not kept, so
//! the order may change.

use crate::fact::{Ev, Fact, FactValue};
use crate::light::LightKind;

/// A switch of a node at one of its positions (`ngfxe_emu_core::surface::Input::Switch`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SwitchAt {
    /// The id of the node that has the switch ([`Node::id`](crate::node::Node::id)).
    pub node: &'static str,
    /// The switch's number on that node.
    pub switch: u16,
    /// Its position: 0 at rest.
    pub position: u8,
}
impl FactValue for SwitchAt {}

/// How a person holds the phone, from the way its usual face stands: a clamshell's closed one, any other phone's front.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hold {
    /// As its usual face stands.
    Upright,
    /// Tipped a quarter to the right: the top of its usual face at the right hand.
    Right,
}

/// The light behind the displays a position shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PoseLight {
    /// Which of the board's lights it is, by what it is for: a cover's display may be lit with the cover's keys.
    pub of: LightKind,
    /// The level a new phone's software lights it at, percent of its full level (1..=100).
    pub usual: u8,
}
impl FactValue for PoseLight {}

impl PoseLight {
    /// How brightly a frontend shows the picture with the light at `level`, percent: in full at the usual level, which
    /// is a clear picture on the phone, and above it.
    pub fn seen(self, level: u8) -> u8 {
        let share = u32::from(level) * 100 / u32::from(self.usual.max(1));
        u8::try_from(share.min(100)).unwrap_or(100)
    }
}

/// A position of the phone.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    /// Its id, final once given (`open`, `closed`): a replay log and a skin's view name it.
    pub id: &'static str,
    /// Its name for people (`Open`).
    pub title: &'static str,
    /// The switch that tells the phone's software of it; `None` for the one position of a phone of one shape.
    pub at: Option<SwitchAt>,
    /// How a person holds the phone in it.
    pub hold: Hold,
    /// The displays seen in it, by their place among the UI node's ([`Role::Display`](crate::part::Role::Display) in
    /// part order, the main one 0).
    pub displays: &'static [u8],
    /// The columns at the right edge of the first of those displays where the phone's software writes what the keys
    /// beside it do ([`KeyPlace::Display`](crate::keys::KeyPlace::Display)); `None` where it writes no such words.
    pub commands: Option<Fact<u16>>,
    /// The light behind those displays; while it is unknown, a frontend goes by the board's display light, full at its
    /// full level.
    pub light: Fact<PoseLight>,
    /// The keys a finger reaches in it, by name ([`Key::name`](crate::keys::Key::name)), in the key set's order.
    pub keys: &'static [&'static str],
    /// The keys the phone's software leaves unanswered in it though the phone hears them, by name: a frontend that
    /// offers such a key elsewhere than on the picture says that the phone has to be moved first.
    pub unanswered: &'static [&'static str],
    /// How that is known.
    pub ev: Ev,
}

/// The pose `id` among `poses` (a board's), with its place.
pub fn find(poses: &'static [Pose], id: &str) -> Option<(usize, &'static Pose)> {
    poses.iter().enumerate().find(|(_, p)| p.id == id)
}

#[cfg(test)]
mod tests {
    use super::{Hold, Pose, PoseLight, SwitchAt, find};
    use crate::fact::{Ev, Fact};
    use crate::light::LightKind;

    const fn pose(id: &'static str, position: u8) -> Pose {
        Pose {
            id,
            title: "A test's",
            at: Some(SwitchAt {
                node: "ape",
                switch: 0,
                position,
            }),
            hold: Hold::Upright,
            displays: &[0],
            commands: None,
            light: Fact::Unknown("a test"),
            keys: &[],
            unanswered: &[],
            ev: Ev::c("a test"),
        }
    }

    /// The picture is full from the light's usual level on, and has its share of it below.
    #[test]
    fn a_picture_is_full_at_the_usual_light() {
        let seen = |usual, level| {
            let of = LightKind::Display;
            PoseLight { of, usual }.seen(level)
        };
        assert_eq!([0, 6, 26, 46, 66, 100].map(|l| seen(46, l)), [0, 13, 56, 100, 100, 100]);
        assert_eq!([0, 50, 100].map(|l| seen(100, l)), [0, 50, 100]);
    }

    /// A pose is found by its id, with its place in the board's order.
    #[test]
    fn a_pose_is_found_by_its_id() {
        static POSES: [Pose; 2] = [pose("open", 1), pose("closed", 0)];
        let (at, closed) = find(&POSES, "closed").expect("listed");
        assert_eq!((at, closed.at.map(|s| s.position)), (1, Some(0)));
        assert!(find(&POSES, "folded").is_none());
        assert!(find(&[], "open").is_none());
    }
}
