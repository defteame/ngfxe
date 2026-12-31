// SPDX-License-Identifier: MPL-2.0

//! The ports the scripted twins reach the nodes through (`KeyPort`, `ScenarioIo`, `FbusPc`, `NetworkHost`; a UART's
//! is in `links`), and the machine's first display's frame.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_assembly::AnyNode;
use ngfxe_assembly::config::HostEv;
use ngfxe_emu_core::surface::{Applied, FrameSource, HostEvent, HostKind, Input, PhoneIo, PlugHow};
use ngfxe_emu_core::{Diag, NodeId, StepNode};
use ngfxe_emu_proto::api::Event;
use ngfxe_emu_proto::common::{DisplayId, PlugAt};
use ngfxe_emu_proto::options::{NetHost, NetHostEvent, NetTime};
use ngfxe_emu_proto::payload::{Shot, ShotCause};
use ngfxe_emu_script::fbus::pc::{DEV_PC, Dialect, ScriptedPc};
use ngfxe_emu_script::fbus::{FbusPc, PcCounts, PcMsg};
use ngfxe_emu_script::keys::{self, KeyPort};
use ngfxe_emu_script::net::NetworkHost;
use ngfxe_emu_script::scenario::{Board, ScenarioIo};

use super::lines::drain_node;

/// The scripted PC on the FBUS cable, as the FBUS script's port.
pub(crate) struct ScriptPc(ScriptedPc);

impl ScriptPc {
    /// A fresh PC end: gnokii's dialect with the PC's device id, nothing queued, nothing counted.
    pub(crate) fn new() -> ScriptPc {
        ScriptPc(ScriptedPc::new(DEV_PC, Dialect::Gnokii))
    }
}

impl FbusPc for ScriptPc {
    fn send(&mut self, ty: u8, msg: &[u8], preamble: u32) -> bool {
        self.0.send(ty, msg, preamble)
    }
    fn receive(&mut self, bytes: &[u8], on_msg: &mut dyn FnMut(&PcMsg<'_>)) {
        self.0.from_phone(bytes, &mut |m| {
            on_msg(&PcMsg {
                ty: m.ty,
                src: m.src,
                data: m.data,
                broadcast: m.broadcast,
            });
        });
    }
    fn to_phone(&mut self, out: &mut [u8]) -> usize {
        self.0.to_phone(out) as usize
    }
    fn counts(&self) -> PcCounts {
        let h = &self.0;
        PcCounts {
            msgs_sent: h.n_msgs_sent,
            frames_sent: h.n_frames_sent,
            acks_sent: h.n_acks_sent,
            msgs_rx: h.n_msgs_rx,
            bcast_rx: h.n_bcast_rx,
            acks_rx: h.n_acks_rx,
            rx_errors: h.n_rx_errors,
        }
    }
}

/// The nodes as the key driver applies inputs to them (`PhoneIo::input`). What an applied input makes its node print
/// goes to `sink` at once, ahead of the runner's line for it.
pub(crate) struct NodeKeys<'a> {
    pub(crate) nodes: &'a mut [AnyNode],
    pub(crate) sink: Option<&'a mut Vec<Event>>,
}

impl KeyPort for NodeKeys<'_> {
    fn input(&mut self, node: NodeId, input: &Input) -> Applied {
        let Some(n) = self.nodes.get_mut(usize::from(node.0)) else {
            return Applied::Unsupported;
        };
        let applied = n.input(input);
        if let (Applied::Done { .. }, Some(s)) = (&applied, self.sink.as_deref_mut()) {
            drain_node(n, s);
        }
        applied
    }
}

/// An options host event as the framework's [`HostEvent`], given to `f`.
pub(crate) fn with_host<R>(e: &NetHostEvent, f: impl FnOnce(&HostEvent<'_>) -> R) -> R {
    let page;
    let (kind, from, text) = match &e.what {
        NetHost::Sms { from, text } => (HostKind::Sms, from.as_str(), text.as_str()),
        NetHost::Call { from } => (HostKind::Call, from.as_str(), ""),
        NetHost::Hangup => (HostKind::Hangup, "", ""),
        NetHost::HangupOf { peer } => (HostKind::Hangup, peer.as_str(), ""),
        NetHost::Settings { format } => (HostKind::Settings, "", format.name()),
        NetHost::Service { opens, url, text } => {
            page = alloc::format!("{url} {text}");
            (HostKind::Service { opens: *opens }, "", page.as_str())
        }
        NetHost::Broadcast { topic, language, text } => {
            (HostKind::Broadcast { topic: *topic }, language.as_str(), text.as_str())
        }
        NetHost::Port { from, port, text } => (HostKind::Port { port: *port }, from.as_str(), text.as_str()),
        NetHost::Smart { from, kind, content } => (HostKind::Smart(*kind), from.as_str(), content.as_str()),
        NetHost::Flash { from, text } => (HostKind::Flash, from.as_str(), text.as_str()),
        NetHost::Position { notice, from } => (HostKind::Position { notice: *notice }, from.as_str(), ""),
        NetHost::Time {
            clock,
            zone_q,
            dst,
            page,
        } => {
            let time = HostKind::Time {
                seconds: clock.saturating_sub(NetTime::CLOCK_MIN),
                zone_q: *zone_q,
                dst: *dst,
                page: *page,
            };
            (time, "", "")
        }
    };
    f(&HostEvent {
        at: e.at,
        kind,
        from,
        text,
    })
}

/// An options host event as the network model takes it, for the world options' `host_events`, which the assembly adds
/// to the network it builds.
pub(crate) fn net_event(e: &NetHostEvent) -> HostEv {
    with_host(e, |e| HostEv::from(e))
}

/// The network's host side, on the node whose radio it is.
pub(crate) struct Net<'a>(pub(crate) &'a mut AnyNode);

impl NetworkHost for Net<'_> {
    fn add(&mut self, event: &NetHostEvent) -> bool {
        with_host(event, |e| self.0.world().host_event(e))
    }
}

/// The machine's first display (`DisplayId` 0): the first display of the first node that has one, as
/// `Machine::display(0)` picks it, over the nodes a runner gets.
pub(crate) fn display0(nodes: &[AnyNode]) -> Option<&dyn FrameSource> {
    nodes.iter().find_map(|n| n.display(0))
}

/// The frame now of the machine's `display`, which `d` shows, as a [`Shot`] taken for `cause`.
pub(crate) fn frame_shot(display: DisplayId, d: &dyn FrameSource, step: u64, cause: ShotCause) -> Option<Shot> {
    let (w, h) = d.size();
    let mut rgb = alloc::vec![0u8; usize::from(w) * usize::from(h) * 3];
    d.rgb888(&mut rgb).then_some(Shot {
        display,
        step,
        width: w,
        height: h,
        rgb,
        cause,
    })
}

/// The scenario's view of the machine at one poll: the screen as screenshots see it, keys by name as an interactive
/// session presses them, the power state.
pub(crate) struct ScnIo<'a> {
    /// A key goes to the nodes it is wired to; the screen and the power state are the first (step) node's.
    pub(crate) nodes: &'a mut [AnyNode],
    /// The nodes' board ids, in the machine's order: what routes a key.
    pub(crate) ids: &'a [&'static str],
    /// The board's keys and connectors, which answer the parse-time questions as they did when the script was read.
    pub(crate) board: Board<'static>,
    /// The image's build, if described: its table of identified accessories.
    pub(crate) build: Option<&'static ngfxe_desc::Build>,
    pub(crate) steps: u64,
    /// The checkpoints' screenshots (`--scenario-shots`), each with the count of the engine's lines before it, so the
    /// frontend writes it in its place among them.
    pub(crate) shots: &'a mut Vec<(usize, Shot)>,
}

impl ScenarioIo for ScnIo<'_> {
    fn render(&mut self, rgb: &mut [u8]) {
        if let Some(d) = display0(self.nodes) {
            let _ = d.rgb888(rgb);
        }
    }
    fn shot(&mut self, path: &str, out: &mut Vec<Diag>) {
        let Some(d) = display0(self.nodes) else {
            return;
        };
        if let Some(shot) = frame_shot(DisplayId(0), d, self.steps, ShotCause::Scenario(String::from(path))) {
            self.shots.push((out.len(), shot));
        }
    }
    fn key(&mut self, name: &str, down: bool, out: &mut Vec<Diag>) -> bool {
        let mut port = NodeKeys {
            nodes: self.nodes,
            sink: None,
        };
        keys::window_key(&mut port, self.board.pad, self.ids, name, down, out)
    }
    fn key_known(&self, name: &str) -> bool {
        self.board.key_known(name)
    }
    fn release_word(&self, name: &str) -> Option<String> {
        self.board.release_word(name)
    }
    fn plug_into(&self, accessory: &str, connector: Option<&str>) -> Result<String, String> {
        self.board.plug_into(accessory, connector)
    }
    fn connector_known(&self, connector: &str) -> bool {
        self.board.connector_known(connector)
    }
    fn plug(&mut self, connector: &str, accessory: &str, out: &mut Vec<Diag>) -> bool {
        let connectors = self.board.connectors;
        let what = PlugAt::new(connector, accessory);
        let Ok(function) = keys::plug_function(connectors, &what) else {
            // an identified accessory: on the line, at once
            let Ok(word) = crate::accessory::identified(connectors, self.build, connector, accessory) else {
                return false;
            };
            return self.accessory(word, PlugHow::In, out);
        };
        let mut port = NodeKeys {
            nodes: self.nodes,
            sink: None,
        };
        keys::window_plug(&mut port, self.board.pad, self.ids, function, PlugHow::In, out)
    }
    fn unplug(&mut self, connector: &str, out: &mut Vec<Diag>) -> bool {
        let connectors = self.board.connectors;
        let Some(c) = ngfxe_desc::connector::find(connectors, connector) else {
            return false;
        };
        for f in c.options.iter().filter_map(|a| a.kind.function()) {
            let mut port = NodeKeys {
                nodes: self.nodes,
                sink: None,
            };
            let _ = keys::window_plug(&mut port, self.board.pad, self.ids, f, PlugHow::Out, out);
        }
        // whatever identified accessory is on the line
        if crate::accessory::takes_identified(connectors, connector) {
            let _ = self.accessory(0, PlugHow::Out, out);
        }
        true
    }
    fn sensor(&mut self, id: u16, value: i32, out: &mut Vec<Diag>) -> bool {
        let _ = out;
        let input = Input::Sensor {
            id,
            value: value as u32,
        };
        // the first node that takes it: a sensor is one node's (the 5140's compass)
        self.nodes
            .iter_mut()
            .any(|n| matches!(n.input(&input), Applied::Done { .. }))
    }
    fn powered(&self) -> Option<bool> {
        self.nodes.first().map(StepNode::powered)
    }
}

impl ScnIo<'_> {
    /// Puts an identified accessory on the line, or pulls it, at once on the first node whose Pop-Port takes it, and
    /// prints its line. Returns whether a node took it.
    fn accessory(&mut self, word: u16, how: PlugHow, out: &mut Vec<Diag>) -> bool {
        let input = crate::accessory::input(word, how);
        for n in self.nodes.iter_mut() {
            match n.input(&input) {
                Applied::Unsupported => {}
                Applied::Done { line } => {
                    if let Some(text) = line {
                        out.push(Diag::Line {
                            stream: ngfxe_emu_core::Stream::Stdout,
                            text,
                        });
                    }
                    return true;
                }
                _ => return true,
            }
        }
        false
    }
}
