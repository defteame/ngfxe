// SPDX-License-Identifier: MPL-2.0

//! The inter-processor UART (Nokia's XBUS) of a two-node board at this node: the accessory block's third port
//! (`ngfxe_ip_upp::accif::wired`) and four GenIO lines, as the machine's link ports ([`port`]).
//!
//! The lines, as the 9500's modem software uses them \[C:fw: V 4.55.01, `0x011B08E8`, `0x011B0900` to `0x011B0A20`,
//! `0x011B0A84`\]:
//!
//! - Request to send: a PUP pin, low while the node can receive. It goes high when a message's header or body is in,
//!   low when the DMA waits for the next.
//! - Clear to send: a PUP pin on GenIO interrupt line 3, either edge: the far end's request. The driver sends only
//!   while it is low.
//! - Wake out: a UIF port line, pulsed up before a message.
//! - Wake in: a UIF port line that latches its rise, the far end's pulse.
//! - The far end's reset: the power chip's own (PURX), low while the phone has no power \[C:doc\].
//!
//! The voice bus (Nokia's XABUS) is the DSP's own serial port (`ngfxe_ip_lead3::pcm`), which makes the frames: at each
//! one's end its word leaves, and the word the far end sent last is the one received.
//!
//! What the node sends is what differs from what it last told the links (`Xbus`): the lines' levels, the time a
//! received byte must take, the byte that started, a frame's word. A request to send the chip does not drive is high
//! \[S\]. Until the far end says otherwise its request is high too (not ready) and its wake line high \[S\], as with a
//! far end in reset or absent.
//!
//! A wake line the chip does not drive is high while its own pull-up is on (UIFP1PUCR), and low while the power chip
//! holds the reset. The pull-up is on from the reset until the software has set the pin up: the software's only write
//! to that register switches the pull-up off, right after it has driven the line high \[C:fw: `0x011B0940` to
//! `0x011B0966`; the 7710's does the same at `0x011B2984`\], and Nokia's simulator of the chip resets the register with
//! every bit set \[R\]. The 9500's application engine keeps its pull-down on at that line \[C:fw: `0x10600500`\], so
//! both pull. That the line is high then is derived \[D\] from the engine's driver (`XbusDma.pdd`, 05.22): it takes a
//! wake line that rises and stays high for 500 ms, with no character, for the modem's reset \[C:fw\].
//!
//! State: the `xbus` section, on such a board only, with what the modem told of its telephone. Version 2 is from before
//! the voice bus and lacks its words (`Voice`). A snapshot of that version has no section of the serial port either,
//! which was three latches of its page then: the port goes on from those (`Xbus::loaded`).

use alloc::vec::Vec;

use ngfxe_desc::LinkKind;
use ngfxe_emu_core::{LinkItem, PortId};

use crate::board::XbusPins;
use crate::devs::Devs;
use crate::line::LineOut;
use crate::lle::LleDevs;
use crate::lle::crates::megacell::pcm::PcmPort;
use crate::node::{TPS, UppNode};
use crate::telephone::Telephone;

/// The node's link ports.
pub mod port {
    use ngfxe_emu_core::PortId;

    /// The UART's characters, both ways, and the time a received one must take.
    pub const DATA: PortId = PortId(0);
    /// Its request to send.
    pub const RTS: PortId = PortId(1);
    /// Its clear to send.
    pub const CTS: PortId = PortId(2);
    /// The line that wakes the far end.
    pub const WAKE_OUT: PortId = PortId(3);
    /// The line the far end wakes the node by.
    pub const WAKE_IN: PortId = PortId(4);
    /// The far end's reset, low while it is held.
    pub const PURX: PortId = PortId(5);
    /// The voice bus, a word a frame each way.
    pub const VOICE: PortId = PortId(6);
}

/// The node's port at a board link of `kind`: the one it drives (`out`) or the one the far end drives. `None`: the
/// node joins no such link.
#[must_use]
pub const fn port_of(kind: LinkKind, out: bool) -> Option<PortId> {
    match (kind, out) {
        (LinkKind::Xbus { .. }, _) => Some(port::DATA),
        (LinkKind::Rts, true) => Some(port::RTS),
        (LinkKind::Rts, false) => Some(port::CTS),
        (LinkKind::Wake, true) => Some(port::WAKE_OUT),
        (LinkKind::Wake, false) => Some(port::WAKE_IN),
        (LinkKind::NetDelay { .. }, true) => Some(port::PURX),
        (LinkKind::Xabus, _) => Some(port::VOICE),
        _ => None,
    }
}

/// The section's version.
pub(crate) const STATE_VERSION: u32 = 3;
/// The section's leaf (`upp.xbus`).
pub(crate) const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("xbus", STATE_VERSION).reading_from(2);

/// The voice bus' words at this end.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
struct Voice {
    /// The word that came for the frame under way, 0 while none has.
    heard: u16,
    /// The last word that left ...
    said: u16,
    /// ... and has not gone to the links yet.
    says: bool,
}

impl ngfxe_emu_state::Visit for Voice {
    fn visit(&mut self, v: &mut dyn ngfxe_emu_state::Visitor) {
        // version 2 lacks them: none came and none is on its way
        if v.saved_version() == Some(2) {
            *self = Voice::default();
            return;
        }
        v.field("x->heard");
        v.u16(&mut self.heard);
        v.field("x->said");
        v.u16(&mut self.said);
        v.field("x->says");
        v.bool(&mut self.says);
    }
}

/// What the node last told the links.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "x->")]
pub(crate) struct Xbus {
    /// The lines' pins.
    #[skip(wiring)]
    pins: XbusPins,
    /// It has told them anything.
    #[state]
    told: bool,
    /// The request to send's level.
    #[state]
    rts: bool,
    /// The wake line's.
    #[state]
    wake: bool,
    /// The time a received character must take, in master ticks.
    #[state]
    char_time: u32,
    /// The far end's reset line.
    #[state]
    purx: bool,
    /// Characters that arrived damaged, dropped.
    #[state]
    n_damaged: u64,
    /// Whether the telephone is on, by what the node's software sends.
    #[state]
    pub(crate) telephone: Telephone,
    /// The voice bus' words.
    #[state]
    voice: Voice,
    /// A load visited the serial port's section ([`Xbus::loaded`]).
    #[skip(transient)]
    port_loaded: bool,
    /// What the FM receiver's outputs were last told to carry.
    #[skip(transient)]
    line: LineOut,
}

impl Xbus {
    /// Nothing told yet.
    pub(crate) const fn new(pins: XbusPins) -> Xbus {
        Xbus {
            pins,
            told: false,
            rts: false,
            wake: false,
            char_time: 0,
            purx: false,
            n_damaged: 0,
            telephone: Telephone::new(),
            voice: Voice {
                heard: 0,
                said: 0,
                says: false,
            },
            port_loaded: false,
            line: LineOut::new(),
        }
    }

    /// Whether the voice bus is on the DSP's serial port.
    pub(crate) const fn has_voice(&self) -> bool {
        self.pins.voice
    }

    /// The voice bus' frames of `port` that ended by `now`.
    pub(crate) fn voice_frames(&mut self, port: &mut PcmPort, now: u64) {
        while port.due() <= now {
            (self.voice.said, self.voice.says) = (port.word(), true);
            // the words are the far end's to play
            let _ = port.end_frame(core::mem::take(&mut self.voice.heard).cast_signed());
        }
    }

    /// A load begins (`visited` false), or it visited the serial port's section.
    pub(crate) fn loading(&mut self, visited: bool) {
        self.port_loaded = visited;
        self.line = LineOut::new();
    }

    /// A load ended at `now`. One without the serial port's section is from before the voice bus, and its port goes on
    /// from the latches it was: the modem's software sets the port up once, as it starts, and to start or stop it then
    /// changes bits of that alone. From a reset's control, without the sync that set-up asks for, no frame would come.
    pub(crate) fn loaded(&mut self, l: &mut LleDevs, now: u64) {
        let visited = core::mem::take(&mut self.port_loaded);
        if let (false, Some(port)) = (visited, l.voice.as_deref_mut()) {
            let w = &l.pages[2].word;
            port.take_over([w[0], w[1], w[2]], now);
        }
    }
}

/// `ticks` of the node's in master ticks.
fn master(ticks: u64) -> u32 {
    u32::try_from(ticks.saturating_mul(TPS)).unwrap_or(u32::MAX)
}

/// The request to send's and the wake line's levels, the time a received character must take, and the far end's reset
/// line, false where the node has none.
fn levels(d: &Devs, pins: &XbusPins) -> (bool, bool, u32, bool) {
    let (port, bit) = pins.wake_out;
    (
        d.pup.driven(u32::from(pins.rts)) != Some(false),
        d.uif
            .driven(u32::from(port), u32::from(bit))
            .unwrap_or_else(|| !d.uem.purx() && d.uif.pulled_up(u32::from(port), u32::from(bit))),
        master(d.accif.l_rx_ticks()),
        pins.purx && !d.uem.purx(),
    )
}

/// Whether the node has anything to tell its links, once it has told them its first levels: a batch of steps ends
/// there ([`StepNode::run_plain`](ngfxe_emu_core::StepNode::run_plain)). Links that never asked are not told.
#[inline]
pub(crate) fn pending(d: &Devs) -> bool {
    d.xbus.as_deref().is_some_and(|x| {
        x.told
            && (x.voice.says
                || d.accif.wired.as_deref().is_some_and(|p| p.out.waits())
                || levels(d, &x.pins) != (x.rts, x.wake, x.char_time, x.purx)
                || x.line.waits(d))
    })
}

/// What changed at the node's ports since the last call, into `out`.
pub(crate) fn sends(d: &mut Devs, out: &mut Vec<(PortId, LinkItem)>) {
    let Some(x) = d.xbus.as_deref() else { return };
    let (rts, wake, char_time, purx) = levels(d, &x.pins);
    let Some(x) = d.xbus.as_deref_mut() else { return };
    if !x.told || x.rts != rts {
        out.push((port::RTS, LinkItem::Level(rts)));
    }
    if !x.told || x.wake != wake {
        out.push((port::WAKE_OUT, LinkItem::Level(wake)));
    }
    if !x.told || x.char_time != char_time {
        out.push((port::DATA, LinkItem::CharTime(char_time)));
    }
    if x.pins.purx && (!x.told || x.purx != purx) {
        out.push((port::PURX, LinkItem::Level(purx)));
    }
    (x.told, x.rts, x.wake, x.char_time, x.purx) = (true, rts, wake, char_time, purx);
    if core::mem::take(&mut x.voice.says) {
        out.push((port::VOICE, LinkItem::Word(x.voice.said.into())));
    }
    if let Some(b) = d.accif.wired.as_deref_mut().and_then(|p| p.out.take()) {
        let ticks = master(d.accif.l_byte_ticks());
        out.push((port::DATA, LinkItem::char(u16::from(b), ticks)));
        x.telephone.sent(b);
    }
    let Some(mut line) = d.xbus.as_deref_mut().map(|x| core::mem::take(&mut x.line)) else {
        return;
    };
    line.sends(d, out);
    if let Some(x) = d.xbus.as_deref_mut() {
        x.line = line;
    }
}

impl UppNode {
    /// An item at one of the node's link ports ([`port`]); nothing on a board without them.
    pub(crate) fn link_in(&mut self, at: PortId, item: LinkItem) {
        let f = &mut self.fab;
        let d = &mut f.d;
        let Some(x) = d.xbus.as_deref_mut() else { return };
        match (at, item) {
            (port::DATA, LinkItem::Char { data, flags: 0, .. }) => {
                // switched off, the port hears nothing
                if f.power.on {
                    d.accif.l_receive(data as u8);
                }
            }
            (port::DATA, LinkItem::Char { .. }) => x.n_damaged += 1,
            (port::VOICE, LinkItem::Word(word)) => {
                // the frame's end takes it: nothing moves now
                x.voice.heard = word as u16;
                return;
            }
            (port::CTS, LinkItem::Level(level)) => d.pup.drive(u32::from(x.pins.cts), level, &mut f.cx.fx),
            (port::WAKE_IN, LinkItem::Level(level)) => {
                let (p, bit) = x.pins.wake_in;
                d.uif.ground(&mut f.cx.fx, u32::from(p), u32::from(bit), !level);
            }
            _ => return,
        }
        f.cx.fx.touch();
        f.drain();
    }
}
