// SPDX-License-Identifier: MPL-2.0

//! **A board's connectors, held to its key set** (`ngfxe_desc::connector`): the rules every registered board's
//! connectors keep, and the plug key that carries a plug (an accessory at a connector) to the machine.
//!
//! | Rule | Why |
//! |---|---|
//! | ids kebab-case and once each on the board; an accessory's id once on its connector | the ids are final once given: scenarios, replay logs and the app name them |
//! | a connector takes at least one accessory; its default is one of them | the menu lists what it takes |
//! | a line reaches a node of the board, a companion pin a companion the node has | the points are where the lines land |
//! | a pin accessory's function is held by a plug key of the board, wired to a companion pin among its connector's lines | the plug reaches the machine as that key ([`plug_key`]) |
//! | a pin accessory is offered at one connector of the board | the machine keeps only its plug key's level, so two connectors could not be told apart |
//! | a modelled accessory is offered at functional-cover contacts with a line on a pin of the node | the node builds the cover's model from them |
//! | an identified accessory is offered at a Pop-Port with its accessory line (HEADINT) and its supply's switch (VOUT: a pin of the node, or the power chip's output) | the node builds the accessory line's engine and the accessory from them |
//! | every plug key of the board is reached by a connector's accessory | every plug a person could press is in a menu |
//!
//! [`check`] lists a board's findings; the tests hold every registered board to none.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_desc::{Accessory, Board, Connector, ConnectorKind, Key, KeyWire, PointAt};

/// The plug key that carries pin accessory `accessory` on `board` (the key holding its function, `Keypad::with`), with
/// its index in the board's key set. `None` for another kind of accessory, or a function no key holds.
#[must_use]
pub fn plug_key(board: &Board, accessory: &Accessory) -> Option<(usize, &'static Key)> {
    accessory.kind.function().and_then(|f| board.keys.with(f))
}

/// The connector `connector` of `board` and its accessory `accessory`, both by id, with the plug key that carries it
/// ([`plug_key`]).
///
/// # Errors
/// The board has no such connector, the connector does not take the accessory, or no key of the board carries it;
/// worded so a refusal can end with it.
pub fn plug_of(board: &Board, connector: &str, accessory: &str) -> Result<(&'static Accessory, usize), String> {
    let Some(c) = ngfxe_desc::connector::find(board.connectors, connector) else {
        return Err(format!("board {} has no connector {connector}", board.id));
    };
    let Some(a) = c.option(accessory) else {
        return Err(format!(
            "the {connector} of board {} does not take a {accessory}",
            board.id
        ));
    };
    plug_key(board, a)
        .map(|(i, _)| (a, i))
        .ok_or_else(|| format!("no key of board {} carries the {accessory}", board.id))
}

/// Every finding against `board`'s connectors (the rules above); empty when it keeps them all.
#[must_use]
pub fn check(board: &Board) -> Vec<String> {
    let mut out = Vec::new();
    let b = board.id;
    let cs = board.connectors;
    for (i, c) in cs.iter().enumerate() {
        let at = format!("board {b}: connector {}", c.id);
        if !ngfxe_desc::connector::is_id(c.id) {
            out.push(format!("{at}: its id is not kebab-case"));
        }
        if cs[..i].iter().any(|d| d.id == c.id) {
            out.push(format!("{at}: listed twice"));
        }
        if c.options.is_empty() {
            out.push(format!("{at}: takes no accessory"));
        }
        if let Some(d) = c.default
            && !c.options.iter().any(|o| core::ptr::eq(*o, d))
        {
            out.push(format!("{at}: its default, {}, is none of its options", d.id));
        }
        lines(board, c, &at, &mut out);
        for (j, a) in c.options.iter().enumerate() {
            if !ngfxe_desc::connector::is_id(a.id) {
                out.push(format!("{at}: accessory {}: its id is not kebab-case", a.id));
            }
            if c.options[..j].iter().any(|o| o.id == a.id) {
                out.push(format!("{at}: accessory {} listed twice", a.id));
            }
            pin_accessory(board, c, a, &at, &mut out);
            model_accessory(c, a, &at, &mut out);
            let others: Vec<&str> = cs[..i].iter().filter(|d| d.takes(a.id)).map(|d| d.id).collect();
            if let Some(first) = others.first() {
                out.push(format!(
                    "{at}: the {} is offered at {first} too -- a pin accessory is offered at one connector (its plug \
                     key's level cannot say which)",
                    a.id
                ));
            }
        }
    }
    for (i, k) in board.keys.keys.iter().enumerate() {
        let reached = cs
            .iter()
            .flat_map(|c| c.options.iter())
            .any(|a| plug_key(board, a).is_some_and(|(j, _)| j == i));
        if k.is_plug() && !reached {
            out.push(format!(
                "board {b}: the plug key {} is reached by no connector's accessory",
                k.name
            ));
        }
    }
    out
}

/// Checks each line of `c`: on a node of the board, at a companion the node has.
fn lines(board: &Board, c: &Connector, at: &str, out: &mut Vec<String>) {
    for p in c.points {
        let Some(node) = board.node(p.node) else {
            out.push(format!(
                "{at}: its line {} reaches node {}, which the board has not",
                p.line, p.node
            ));
            continue;
        };
        if let PointAt::Companion { index, .. } = p.at
            && usize::from(index) >= node.companions.len()
        {
            out.push(format!(
                "{at}: its line {} lands on companion {index} of node {}, which has {}",
                p.line,
                p.node,
                node.companions.len()
            ));
        }
    }
}

/// Checks pin accessory `a` at `c`: a plug key of the board holds its function, wired to a companion pin or the USB
/// controller among the connector's lines on the same node.
fn pin_accessory(board: &Board, c: &Connector, a: &Accessory, at: &str, out: &mut Vec<String>) {
    let Some(f) = a.kind.function() else {
        return; // not a pin accessory: no plug key carries it
    };
    let Some((_, key)) = plug_key(board, a) else {
        out.push(format!(
            "{at}: accessory {}: no key of the board holds its function ({f:?})",
            a.id
        ));
        return;
    };
    if !key.is_plug() {
        out.push(format!("{at}: accessory {}: its key {} is no plug", a.id, key.name));
    }
    let behind = key.wires.iter().any(|(node, w)| match w {
        KeyWire::Pmic(input) => c.points.iter().any(|p| match p.at {
            PointAt::Companion { pin, .. } => p.node == *node && pin.key_input() == Some(*input),
            PointAt::Port { .. } | PointAt::Pin { .. } | PointAt::Usb => false,
        }),
        KeyWire::UsbCable => c.points.iter().any(|p| p.at == PointAt::Usb && p.node == *node),
        _ => false,
    });
    if !behind {
        out.push(format!(
            "{at}: accessory {}: its key {} is wired to no power-chip pin or USB controller among the connector's lines",
            a.id, key.name
        ));
    }
}

/// Checks identified accessory `a` at `c`: a Pop-Port whose lines include the accessory line (the power chip's HEADINT)
/// and one supply switch (`VOUT`: a pin of the node, or the power chip's output), from which the node builds the
/// accessory line's engine and the accessory.
fn identified_accessory(c: &Connector, a: &Accessory, at: &str, out: &mut Vec<String>) {
    use ngfxe_desc::CompanionPin;
    if c.kind != ConnectorKind::PopPort {
        out.push(format!(
            "{at}: accessory {}: an identified accessory is fitted at a Pop-Port, not a {}",
            a.id,
            c.kind.word()
        ));
    }
    let on = |is: fn(CompanionPin) -> bool| {
        c.points
            .iter()
            .any(|p| matches!(p.at, PointAt::Companion { pin, .. } if is(pin)))
    };
    if !on(CompanionPin::is_accessory_line) {
        out.push(format!(
            "{at}: accessory {}: its connector has no accessory line (HEADINT)",
            a.id
        ));
    }
    let vout = c
        .points
        .iter()
        .filter(|p| p.line == "VOUT")
        .filter(|p| matches!(p.at, PointAt::Pin { .. }) || on(CompanionPin::is_accessory_supply))
        .count();
    if vout != 1 {
        out.push(format!(
            "{at}: accessory {}: its connector has {vout} accessory supply switches (VOUT), not one",
            a.id
        ));
    }
}

/// Checks modelled accessory `a` at `c`: functional-cover contacts with a line on a pin of the node, or, for an
/// identified accessory, `identified_accessory`'s rule.
fn model_accessory(c: &Connector, a: &Accessory, at: &str, out: &mut Vec<String>) {
    if !a.kind.is_model() {
        return;
    }
    if a.kind.identity().is_some() {
        identified_accessory(c, a, at, out);
        return;
    }
    if c.kind != ConnectorKind::FunctionalCover {
        out.push(format!(
            "{at}: accessory {}: a model of its own is fitted at a functional cover's contacts, not a {}",
            a.id,
            c.kind.word()
        ));
    }
    if !c.points.iter().any(|p| matches!(p.at, PointAt::Pin { .. })) {
        out.push(format!(
            "{at}: accessory {}: its connector has no line on a pin of the node",
            a.id
        ));
    }
}
