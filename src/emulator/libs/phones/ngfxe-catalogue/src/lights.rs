// SPDX-License-Identifier: MPL-2.0

//! **A board's lights, held to their rules** (`ngfxe_desc::light`): its nodes' own lists, and the display and keypad
//! lights a node without one has from its power chip's routing ([`ngfxe_desc::light::board_lights`]).
//!
//! | Rule | Why |
//! |---|---|
//! | light and group ids are kebab-case words joined by dots; each id once per board | the face, a skin and the machine name lights and groups by them; final once given |
//! | a group's lights share kind and place, and all signal or none | a group is one glow on the picture |
//! | a place's span runs forward within the edge (`from <= to <= 100`) | where the glow is drawn |
//! | a pin is one of a bank's sixteen lines | the pin vocabulary `{ bank, line }` |
//! | a node's own list lights its display and keypad LEDs on the outputs its power chip's setup routes to them (`CompanionSetup::light_routing`) | the outputs' section saves the routing (`UemSetup::lights`); the list may gate it, never contradict it |
//! | a display or keypad light does not signal | the stage's Phone lights (stored `lights`) glow for the signalling lights; a lit phone would glow white all day |
//!
//! [`check`] lists a board's findings; the tests hold every registered board to none.
//!
//! **Lights an accessory shows that the machine never drives** ([`DrawnLight`], drawn by the app alone) follow
//! [`check_drawn`]: ids, groups and parts in the same words; no id or group that is one of the board's lights or groups
//! (a skin's light names one light or group by its id); none drawn twice; a group's lights all of one part (a group is
//! one place on the picture, worn or not as one).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_desc::light::{self, DrawnLight, Light, LightKind, PmicLight, is_id, node_lights};
use ngfxe_desc::{Board, Node};

/// Every finding against `board`'s lights (the rules above); empty when it keeps them all.
#[must_use]
pub fn check(board: &Board) -> Vec<String> {
    let mut out = Vec::new();
    let b = board.id;
    let all: Vec<(&Node, Light)> = board
        .nodes
        .iter()
        .flat_map(|n| node_lights(n).map(move |l| (*n, l)))
        .collect();
    for (i, (node, l)) in all.iter().enumerate() {
        let at = format!("board {b}: node {}: light {}", node.id, l.id);
        if !is_id(l.id) {
            out.push(format!("{at}: its id is not kebab-case words joined by dots"));
        }
        if !is_id(l.group) {
            out.push(format!(
                "{at}: its group, {:?}, is not kebab-case words joined by dots",
                l.group
            ));
        }
        if all[..i].iter().any(|(_, m)| m.id == l.id) {
            out.push(format!("{at}: listed twice on the board"));
        }
        if let Some((_, m)) = all[..i].iter().find(|(_, m)| m.group == l.group)
            && (m.kind != l.kind || m.place != l.place || m.signals != l.signals)
        {
            out.push(format!(
                "{at}: its group {} has {} of another kind, place or signalling",
                l.group, m.id
            ));
        }
        if l.place.from > l.place.to || l.place.to > 100 {
            out.push(format!(
                "{at}: its place runs from {} to {} % of its edge",
                l.place.from, l.place.to
            ));
        }
        if let Some(p) = l.source.pin()
            && p.line >= 16
        {
            out.push(format!(
                "{at}: its pin is line {} of bank {}: a bank has sixteen",
                p.line, p.bank
            ));
        }
        if matches!(l.kind, LightKind::Display | LightKind::Keypad) && l.signals {
            out.push(format!("{at}: a display's or a keypad's light marked as signalling"));
        }
    }
    for node in board.nodes {
        routed(board, node, &mut out);
    }
    out
}

/// Checks a node's own list against its power chip's light routing.
fn routed(board: &Board, node: &Node, out: &mut Vec<String>) {
    if node.lights.is_empty() {
        return;
    }
    let Some(r) = node.companion().and_then(|c| c.setup.light_routing()) else {
        return;
    };
    let at = format!("board {}: node {}", board.id, node.id);
    let want = |kind: LightKind, routed: PmicLight, name: &str, out: &mut Vec<String>| {
        let rows: Vec<&Light> = node.lights.iter().filter(|l| l.kind == kind).collect();
        if rows.is_empty() {
            out.push(format!(
                "{at}: its own list has no {name}'s light (its power chip's setup routes one to {routed})"
            ));
        }
        for l in rows {
            if l.source.output() != Some(routed) {
                out.push(format!(
                    "{at}: light {} is lit by {:?}, and its power chip's setup routes the {name}'s LEDs to {routed}",
                    l.id,
                    l.source.output()
                ));
            }
        }
    };
    want(LightKind::Display, r.display, light::DISPLAY, out);
    want(LightKind::Keypad, r.keypad, light::KEYPAD, out);
}

/// Every finding against the lights `drawn` that an accessory fitted to `board` shows; empty when none.
#[must_use]
pub fn check_drawn(board: &Board, drawn: &[DrawnLight]) -> Vec<String> {
    let mut out = Vec::new();
    let b = board.id;
    let own: Vec<Light> = light::board_lights(board).collect();
    for (i, l) in drawn.iter().enumerate() {
        let at = format!("board {b}: drawn light {}", l.id);
        if !is_id(l.id) || !is_id(l.group) || !is_id(l.part) {
            out.push(format!(
                "{at}: its id, its group or its part is not kebab-case words joined by dots"
            ));
        }
        if own
            .iter()
            .any(|o| o.id == l.id || o.group == l.id || o.id == l.group || o.group == l.group)
        {
            out.push(format!(
                "{at}: its name or its group's is a light's or a group's of the board's"
            ));
        }
        if drawn[..i].iter().any(|o| o.id == l.id) {
            out.push(format!("{at}: drawn twice"));
        }
        // against the group's first light: one finding for a light of another part
        if let Some(o) = drawn[..i]
            .iter()
            .find(|o| o.group == l.group)
            .filter(|o| o.part != l.part)
        {
            out.push(format!(
                "{at}: its group {} is the part {}'s and the part {}'s",
                l.group, o.part, l.part
            ));
        }
    }
    out
}
