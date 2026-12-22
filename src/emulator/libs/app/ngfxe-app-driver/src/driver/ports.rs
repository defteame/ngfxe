// SPDX-License-Identifier: MPL-2.0

//! The PC tools' links of a running phone, each opened where the person's options say, changed and closed while it runs.
//!
//! The phone never waits for a link. Its session opens with none; a link is opened beside the running phone (natively
//! at once, on the web by looking for `ngfxe bridge`, which may take as long as the person takes to answer the
//! browser), and joins the session by a logged command (`Command::OpenLink`) once it listens. So a link that cannot
//! open costs the phone nothing but the link, and a replay has the links the run had. What each link is doing is part
//! of the phone's status ([`LinksView`]).
//!
//! Nothing here reaches for the person's computer unless a link is turned on.

use ngfxe_app_proto::links::{LinkStatus, LinkView, LinksView};
use ngfxe_emu_proto::common::LinkId;
use ngfxe_hostlink::link::HostLink;
use ngfxe_hostlink::{Endpoint as _, LinkState, Opens, PcCable};

use super::host::Host;
use super::{Next, Phone};

/// How often a link still opening is looked at while the phone is paused, microseconds.
const LOOK_US: u64 = 50_000;

/// What the person asked for: each link's `PORT` or `ADDR:PORT` (empty: off), their log, and where a web page finds
/// `ngfxe bridge` (empty natively).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ports {
    /// FBUS's, then IrDA's.
    pub listen: [String; 2],
    /// *Log their traffic*.
    pub log: bool,
    /// The bridge's WebSocket origins, in the order they are tried; empty on a native host, or where a page has none.
    pub bridge: Vec<String>,
}

impl Ports {
    /// The links of session options `o`, taken out of them: the session opens without a link.
    #[must_use]
    pub fn take(o: &mut ngfxe_emu_proto::options::SessionOptions, bridge: Vec<String>) -> Ports {
        Ports {
            listen: [
                o.links.fbus_tcp.take().unwrap_or_default(),
                o.links.ir_tcp.take().unwrap_or_default(),
            ],
            log: o.links.link_log,
            bridge,
        }
    }
}

/// The links' openings, and what is shown of one that is not open.
pub(super) struct ToolPorts<E: Opens> {
    want: Ports,
    opening: [Option<E::Opening>; 2],
    /// What a link that is not listening last came to.
    state: [LinkState; 2],
}

impl<E: Opens> ToolPorts<E> {
    /// Nothing open and nothing asked for yet; the bridge is where `ports` says.
    pub(super) fn new(ports: &Ports) -> ToolPorts<E> {
        ToolPorts {
            want: Ports {
                bridge: ports.bridge.clone(),
                ..Ports::default()
            },
            opening: [None, None],
            state: [LinkState::Off, LinkState::Off],
        }
    }

    /// Whether a link is still opening.
    pub(super) fn busy(&self) -> bool {
        self.opening.iter().any(Option::is_some)
    }
}

/// The links as the session numbers them, with the bridge's names, the PC's and the opening's line.
const LINKS: [(LinkId, &str, &str, &str); 2] = [
    (LinkId::FBUS, "fbus", "FBUS", "fbus-tcp  listening on"),
    (LinkId::IR, "ir", "IrDA", "ir-tcp    listening on"),
];

impl<E: Opens> Phone<E> {
    /// The links as the person has set them now: one that changed is closed and opened where it now says; one that is
    /// off is closed; one that could not open, or lost its bridge, is tried again.
    pub fn set_links<H: Host>(&mut self, listen: [String; 2], log: bool, h: &mut H) {
        self.links.set_log(log);
        self.ports.want.log = log;
        for (k, want) in listen.into_iter().enumerate() {
            let (id, name, ..) = LINKS[k];
            let open = self.tool_state(k).is_some_and(|s| s != LinkState::BridgeGone);
            let opening = self.ports.opening[k].is_some() && self.ports.state[k] != LinkState::Unanswered;
            if want == self.ports.want.listen[k] && (open || opening || want.is_empty()) {
                continue;
            }
            self.ports.opening[k] = None;
            self.links.set_tool(id, None, || PcCable::new(LINKS[k].2));
            self.ports.state[k] = LinkState::Off;
            // a PC that is there for the phone has the link back
            self.pc_awake = true;
            if !want.is_empty() && self.s.link_available(id) {
                self.ports.state[k] = LinkState::Looking;
                self.ports.opening[k] = Some(E::begin(&self.ports.want.bridge, name, &want, h.wall_us()));
            }
            self.ports.want.listen[k] = want;
        }
        self.open_links(h);
        self.publish_status(h, true);
    }

    /// The state of link `k`'s tool endpoint, when it has one.
    fn tool_state(&self, k: usize) -> Option<LinkState> {
        let l = self.links.link_ref(LINKS[k].0)?;
        l.endpoint().tool().map(|_| l.state())
    }

    /// Looks at the links still opening: one that listens now joins the session.
    pub(super) fn open_links<H: Host>(&mut self, h: &mut H) {
        if !self.ports.busy() {
            return;
        }
        let now = h.wall_us();
        let mut lines = Vec::new();
        for (k, (id, _, cable, line)) in LINKS.into_iter().enumerate() {
            let Some(o) = self.ports.opening[k].as_mut() else {
                continue;
            };
            match E::step(o, now) {
                Ok(ep) => {
                    lines.push(format!("{line} {}", ep.addr()));
                    if let Some(c) = self.links.set_tool(id, Some(ep), || PcCable::new(cable)) {
                        self.s.command(c);
                    }
                    // a PC that is only there for the phone leaves the link to the tools
                    self.pc_awake = true;
                    self.ports.opening[k] = None;
                }
                Err(state) => {
                    let over = E::over(o);
                    self.ports.state[k] = state;
                    if over {
                        self.ports.opening[k] = None;
                    }
                }
            }
        }
        self.log(h, lines);
    }

    /// What the phone does instead of its next slice while a PC tool's acknowledgement is late: the links are polled, and
    /// the host's loop gets its turn, which in a browser is how the tool's bytes come. Never while a key is down or the
    /// screen is touched.
    ///
    /// The same while the PC is still being made ([`Phone::pc_awaited`]).
    pub(super) fn held<H: Host>(&mut self, h: &mut H) -> Option<Next> {
        if let Some(next) = self.pc_awaited(h) {
            return Some(next);
        }
        if !self.links.pacing() {
            return None;
        }
        let mut lines = Vec::new();
        let allowed = !self.input.any_down() && !self.pen.is_down();
        let wait = self
            .links
            .hold(self.s.steps(), self.s.tick(), h.wall_us(), allowed, &mut lines);
        if wait.is_some() {
            self.links.before_events(&self.s, &mut lines);
            self.links.after_events(&mut self.s, h.wall_us(), &mut lines);
        }
        self.log(h, lines);
        if wait.is_some() {
            // no slice now, so no status
            self.say_lines(h);
        }
        wait.map(|us| {
            self.step_end = None;
            Next::Sleep(us)
        })
    }

    /// What a paused phone does next: nothing, or look again at a link still opening.
    pub(super) fn paused_next<H: Host>(&mut self, h: &mut H) -> Next {
        if !self.ports.busy() || self.closed || self.ended {
            return Next::Wait;
        }
        self.open_links(h);
        self.publish_status(h, false);
        Next::Sleep(LOOK_US)
    }

    /// What each link is doing, for the status.
    pub(super) fn links_view(&self) -> LinksView {
        let view = |k: usize| {
            if !self.s.link_available(LINKS[k].0) {
                return LinkView {
                    state: LinkStatus::Missing,
                    ..LinkView::default()
                };
            }
            let link = self.links.link_ref(LINKS[k].0);
            let refused = link.map_or(0, |l| l.endpoint().counts().not_tools);
            LinkView {
                state: status(self.tool_state(k).unwrap_or_else(|| self.ports.state[k].clone())),
                web_requests: u32::try_from(refused).unwrap_or(u32::MAX),
                tool_stopped: link.is_some_and(HostLink::tool_stopped),
            }
        };
        LinksView {
            fbus: view(0),
            ir: view(1),
        }
    }
}

/// `s` as the page is told it. Bytes are told by the kilobyte: a status goes out when something it shows has changed.
fn status(s: LinkState) -> LinkStatus {
    match s {
        LinkState::Off => LinkStatus::Off,
        LinkState::Looking => LinkStatus::Looking,
        LinkState::Asking => LinkStatus::Asking,
        LinkState::Denied => LinkStatus::Denied,
        LinkState::Unanswered => LinkStatus::Unanswered,
        LinkState::NoBridge => LinkStatus::NoBridge,
        LinkState::BridgeGone => LinkStatus::BridgeGone,
        LinkState::Listening { addr } => LinkStatus::Listening { addr },
        LinkState::Connected {
            peer,
            bytes_in,
            bytes_out,
        } => LinkStatus::Connected {
            peer,
            kb_in: bytes_in.div_ceil(1_000),
            kb_out: bytes_out.div_ceil(1_000),
        },
        LinkState::PcUsing => LinkStatus::PcUsing,
        LinkState::PortTaken { port } => LinkStatus::PortTaken { port },
        LinkState::PortShared { port } => LinkStatus::PortShared { port },
        LinkState::Failed { why } => LinkStatus::Failed { why },
    }
}
