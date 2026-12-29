// SPDX-License-Identifier: MPL-2.0

//! The positions a person brings a phone in (L7): a lid open or closed, as a switch of a node tells the phone's
//! software, with how the phone is held in each and what a person sees and reaches.
//!
//! **The board lists them** ([`Board::poses`](crate::board::Board::poses)), the one it is made in first. A phone that
//! opens and closes lists one for each position of its switch; the machine keeps the position, and the phone's own
//! software lights its displays and lets its keys through by it. A phone of one shape lists none, or a single one
//! without a switch if a person holds it sideways. So how it is held, the displays and the keys here change nothing in
//! the machine: they tell a frontend how to show the phone, what to draw and which keys a finger finds. They are not in
//! the board's digest (`crate::digest`), like its connectors.

use crate::fact::{Ev, FactValue};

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
    use super::{Hold, Pose, SwitchAt, find};
    use crate::fact::Ev;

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
            keys: &[],
            unanswered: &[],
            ev: Ev::c("a test"),
        }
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
