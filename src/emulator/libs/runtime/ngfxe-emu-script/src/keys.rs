// SPDX-License-Identifier: MPL-2.0

//! The key driver (item 17's inputs): scripted key edges and their lines, the power-on press's line, and the
//! interactive semantics (a plug's key toggles) that scenarios and the apps press keys through.
//!
//! A key is named by its [`KeyId`], its index in the board's [`Keypad`]; the session judges `--keys` against the board
//! (`ngfxe_emu_spec::spec::keys`). [`inputs_of`] turns an edge into one [`InputEvent`] for each node the key is wired
//! to. The node resolves it (`PhoneIo::input`): which wire the key is, what moves, the line printed, and a plug
//! command's edge against its state when applied. The driver names no wire and no chip.
//!
//! # Where the runner calls it
//!
//! | When | Call |
//! |---|---|
//! | the build: the parsed `--keys` | [`inputs_of`] per edge, each event to `Machine::push_input` |
//! | the build: `--power-hold` | [`power_hold_line`] (the assembly queues the power-on press's release) |
//! | a session's `Key`, `Hold`, `Plug` command | [`inputs_of`], [`plug_inputs`] at the next step (item 17's inputs) |
//! | item 17's inputs (and the off branch, item 4): the events due | [`run_key_events`] with the machine's nodes ([`KeyPort`]) |
//! | a scenario's or an interactive frontend's key | [`window_key`] |
//! | a scenario's `plug` and `unplug` | [`plug_into`] and [`release_word`] when the script is read; [`plug_function`], [`window_plug`] when it runs |
//!
//! A plug (an accessory at a connector, both by id) reaches the machine as the board's plug key of the accessory's
//! function ([`plug_function`]), the key `--keys charger` presses.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_desc::{Connector, Key, KeyFunction, Keypad};
use ngfxe_emu_core::surface::{Applied, Input, PhoneIo, PlugHow};
use ngfxe_emu_core::{Diag, NodeId};
use ngfxe_emu_machine::{InputEvent, InputFrom};
use ngfxe_emu_proto::common::{KeyId, PlugAction, PlugAt};

use crate::say;

/// The power line's name for a press of `key` that can switch the phone on (the power key, the charger going in).
#[must_use]
pub const fn wake_of(key: &Key) -> Option<&'static str> {
    if key.has(KeyFunction::Power) {
        Some("a power-key press")
    } else if key.has(KeyFunction::Charger) {
        Some("the charger going in")
    } else {
        None
    }
}

/// The function of the plug key that carries a plug (an accessory at a connector, by their ids) on a board with
/// `connectors`: the accessory's, from its kind (`AccessoryKind::Pin`).
///
/// # Errors
/// In the session's words for an unsupported command: the board has no such connector; the connector does not take
/// the accessory; no plug key carries it.
pub fn plug_function(connectors: &[Connector], what: &PlugAt) -> Result<KeyFunction, &'static str> {
    let Some(c) = ngfxe_desc::connector::find(connectors, &what.connector.0) else {
        return Err("a connector the board does not have");
    };
    let Some(a) = c.option(&what.accessory.0) else {
        return Err("an accessory the connector does not take");
    };
    a.kind.function().ok_or("an accessory no key of the board carries")
}

/// `input` at step `at` on each of `nodes` that `key` is wired to, queued by the run's script.
fn events(key: &Key, nodes: &[&str], at: u64, input: Input, wake: Option<&'static str>) -> Vec<InputEvent> {
    key.nodes_among(nodes)
        .filter_map(|n| u8::try_from(n).ok())
        .map(|n| InputEvent {
            at,
            node: NodeId(n),
            input,
            wake,
            from: InputFrom::Script,
        })
        .collect()
}

/// The edge of key `key` (its index in `pad`) at step `at`, from `--keys` or a session's key command: one event for
/// each of `nodes` (the machine's nodes by their board ids, in its order) the key is wired to. A plug's key makes a
/// plug's edge. Empty for an index the board lacks, or a key wired to none of `nodes`.
#[must_use]
pub fn inputs_of(pad: &Keypad, nodes: &[&str], key: KeyId, at: u64, down: bool) -> Vec<InputEvent> {
    let Some(k) = pad.keys.get(usize::from(key.0)) else {
        return Vec::new();
    };
    let input = if k.is_plug() {
        Input::Plug {
            id: key.0,
            how: PlugHow::Edge(down),
        }
    } else {
        Input::Key { id: key.0, down }
    };
    events(k, nodes, at, input, if down { wake_of(k) } else { None })
}

/// A session's plug command at step `at`, on the board's key that holds `function` ([`plug_function`]). The node
/// decides the edge when it applies the event, against its state then (`PhoneIo::input`). A put-in or a toggle carries
/// the key's wake ([`wake_of`]). Empty for a board with no such plug.
#[must_use]
pub fn plug_inputs(
    pad: &Keypad,
    nodes: &[&str],
    function: KeyFunction,
    action: PlugAction,
    at: u64,
) -> Vec<InputEvent> {
    let Some((i, k)) = pad.with(function) else {
        return Vec::new();
    };
    let Ok(id) = u16::try_from(i) else {
        return Vec::new();
    };
    let how = plug_how(action);
    let goes_in = !matches!(action, PlugAction::Out);
    events(
        k,
        nodes,
        at,
        Input::Plug { id, how },
        if goes_in { wake_of(k) } else { None },
    )
}

/// A protocol plug action as the framework's [`PlugHow`].
#[must_use]
pub const fn plug_how(action: PlugAction) -> PlugHow {
    match action {
        PlugAction::Toggle => PlugHow::Toggle,
        PlugAction::In => PlugHow::In,
        PlugAction::Out => PlugHow::Out,
    }
}

/// The [`KeyId`] of the key named `name`: its index in the board's key set.
#[must_use]
pub fn id_of(pad: &Keypad, name: &str) -> Option<KeyId> {
    let i = pad.keys.iter().position(|k| k.name == name)?;
    u16::try_from(i).ok().map(KeyId)
}

/// The `power` line printed at the build (unless quiet); `power_hold` 0 means the key is not held.
#[must_use]
pub fn power_hold_line(power_hold: u64) -> String {
    if power_hold != 0 {
        alloc::format!("power     key held from power-on until step {power_hold} (--power-hold)")
    } else {
        String::from("power     key NOT held at power-on (--power-hold 0)")
    }
}

/// What the key driver applies inputs through: the machine's nodes, as the runner holds them.
pub trait KeyPort {
    /// Applies `input` on node `node` (`PhoneIo::input`): what the node did, with the line for it. A runner whose node
    /// files its own lines drains them here, so they print ahead of the input's line.
    fn input(&mut self, node: NodeId, input: &Input) -> Applied;
}

/// The machine's nodes: each input goes to the node it names; a node the machine does not hold gives
/// [`Applied::Unsupported`].
impl<N: PhoneIo> KeyPort for [N] {
    fn input(&mut self, node: NodeId, input: &Input) -> Applied {
        self.get_mut(usize::from(node.0))
            .map_or(Applied::Unsupported, |n| n.input(input))
    }
}

/// Applies the events due now ([`ngfxe_emu_machine::Cadence::Keys`]) in order, each on its node, and prints each
/// one's line unless `quiet`. A plug command's line prints even when quiet ([`Input::is_resolved`]), as an interactive
/// toggle's does. An input its node does not take, or one that moves nothing, prints nothing.
pub fn run_key_events<P: KeyPort + ?Sized>(port: &mut P, events: &[InputEvent], quiet: bool, out: &mut Vec<Diag>) {
    for e in events {
        if let Applied::Done { line: Some(line) } = port.input(e.node, &e.input)
            && (!quiet || e.input.is_resolved())
        {
            say(out, line);
        }
    }
}

/// A key, by board name, as an interactive frontend or a scenario presses it. A plug's key (the charger, the headset,
/// the SIM holder) toggles on each press, and its release does nothing; with no card fitted the holder moves nothing.
/// Any other key is an edge and prints nothing. Applied at once on each of `nodes` the key is wired to, never through
/// the machine's input queue. Returns whether the board has the key.
pub fn window_key<P: KeyPort + ?Sized>(
    port: &mut P,
    pad: &Keypad,
    nodes: &[&str],
    name: &str,
    down: bool,
    out: &mut Vec<Diag>,
) -> bool {
    let Some(id) = id_of(pad, name) else {
        return false;
    };
    let key = &pad.keys[usize::from(id.0)];
    for n in key.nodes_among(nodes).filter_map(|n| u8::try_from(n).ok()) {
        if !key.is_plug() {
            let _ = port.input(NodeId(n), &Input::Key { id: id.0, down });
        } else if down
            && let Applied::Done { line: Some(line) } = port.input(
                NodeId(n),
                &Input::Plug {
                    id: id.0,
                    how: PlugHow::Toggle,
                },
            )
        {
            say(out, line);
        }
    }
    true
}

/// A scenario's `plug` or `unplug`: the board's plug key of `function` ([`plug_function`]) put in or pulled out (`how`
/// [`PlugHow::In`] or [`PlugHow::Out`]; a no-op where it already is). Applied at once on each of `nodes` the key is
/// wired to, never through the machine's input queue; the node's line prints as for an interactive toggle. Returns
/// whether the board has the key.
pub fn window_plug<P: KeyPort + ?Sized>(
    port: &mut P,
    pad: &Keypad,
    nodes: &[&str],
    function: KeyFunction,
    how: PlugHow,
    out: &mut Vec<Diag>,
) -> bool {
    let Some((i, key)) = pad.with(function) else {
        return false;
    };
    let Ok(id) = u16::try_from(i) else {
        return false;
    };
    for n in key.nodes_among(nodes).filter_map(|n| u8::try_from(n).ok()) {
        if let Applied::Done { line: Some(line) } = port.input(NodeId(n), &Input::Plug { id, how }) {
            say(out, line);
        }
    }
    true
}

/// The connector a scenario's `plug ACCESSORY [into CONNECTOR]` uses: `connector` when given and it takes the
/// accessory, else the only connector that takes it. `Err` says why there is none; the scenario's refusal appends the
/// accessory's name.
///
/// # Errors
/// No connector of that name; it does not take the accessory; none of the board's, or more than one, takes it.
pub fn plug_into(connectors: &[Connector], accessory: &str, connector: Option<&str>) -> Result<String, String> {
    if let Some(c) = connector {
        let Some(found) = ngfxe_desc::connector::find(connectors, c) else {
            return Err(alloc::format!("the board has no connector {c} to plug into"));
        };
        if !found.takes(accessory) {
            return Err(alloc::format!("the {c} does not take"));
        }
        return Ok(String::from(c));
    }
    let taking: Vec<&str> = ngfxe_desc::connector::taking(connectors, accessory)
        .map(|c| c.id)
        .collect();
    match taking.as_slice() {
        [one] => Ok(String::from(*one)),
        [] => Err(String::from("no connector of the board takes")),
        more => Err(alloc::format!(
            "more than one connector takes it -- say which: into {}",
            more.join(" or into ")
        )),
    }
}

/// What a scenario writes instead of `release NAME` for the plug key `name`: `unplug CONNECTOR` for a plug a press puts
/// in (the charger, a headset), `plug ACCESSORY` for the card a press takes out of its holder. `None` for a key that is
/// not a plug, or a plug no connector's accessory names.
#[must_use]
pub fn release_word(pad: &Keypad, connectors: &[Connector], name: &str) -> Option<String> {
    let key = pad.key(name).filter(|k| k.is_plug())?;
    connectors.iter().find_map(|c| {
        c.options.iter().find_map(|a| {
            let f = a.kind.function().filter(|f| key.has(*f))?;
            Some(if f == KeyFunction::SimOut {
                alloc::format!("plug {}", a.id)
            } else {
                alloc::format!("unplug {}", c.id)
            })
        })
    })
}
