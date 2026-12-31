// SPDX-License-Identifier: MPL-2.0

//! What crosses between the machine's node and the DSP's own ([`crate::second`]) as bytes, for a pair that shares no
//! memory but a buffer (`ngfxe_subsys_lead3::line`): every block of this node's by its own visit, as a save has it, and
//! what the second node is made of. The DSP itself, the network and the host's sounds go as every node's do
//! (`ngfxe_subsys_lead3::beside::bytes`).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bts::{AirConfig, Network};
use ngfxe_desc::{MailboxLayout, ResolvedNode};
use ngfxe_emu_core::line::FarLine;
use ngfxe_emu_state::{Loader, Saver, Visit, Visitor};
use ngfxe_subsys_lead3::beside::bytes::{self, Means};
use ngfxe_subsys_lead3::beside::parts::Body;
use ngfxe_subsys_lead3::beside::{Ears, Making, Near};
use ngfxe_subsys_lead3::line::{self, MAKE_UPP, Wired, vec_bytes};

use crate::beside::{MadeOf, Ways};
use crate::config::{DspSetup, MemoryMap, UppOptions};
use crate::fabric::Fab;
use crate::lle::LleDevs;
use crate::lle::one_fabric::DspFabricConfig;
use crate::node::UppNode;
use crate::second::{Start, Truth, Twin, WINDOW_PIECE, Window};

/// The name in a refusal.
const NAME: &str = "two-cores";

/// The blocks only the DSP reaches, as the node's sections have them, with the network `net` its radio hears.
fn side(v: &mut dyn Visitor, l: &mut LleDevs, net: &mut dyn Network) {
    l.coder.visit(v);
    l.rxm.visit(v);
    l.scu.visit(v);
    l.mfi.visit(v);
    l.cdma.visit(v);
    l.rhea.visit(v);
    for p in &mut l.pages {
        p.visit(v);
    }
    l.dma.visit(v);
    if let Some(p) = l.voice.as_deref_mut() {
        p.visit(v);
    }
    #[cfg(feature = "dsp-lle")]
    l.coder.unit.visit(v);
    l.mfi.rx.visit(v);
    l.air.visit(v);
    l.mfi.fsm.visit(v);
    #[cfg(feature = "dsp-lle")]
    l.mfi.tx.visit(v);
    if let Some(c) = l.cell.as_deref_mut() {
        c.rx.visit(v);
        c.tx.visit(v);
        c.bts.visit_with(net, v);
    }
    if let Some(d) = l.rx_delay.as_deref_mut() {
        d.visit(v);
    }
    if let Some(d) = l.rf.die.as_deref_mut() {
        d.visit(v);
    }
    l.rf.dbus.visit(v);
    l.rf.net.visit(v);
    l.codec.visit(v);
    l.sm.visit(v);
    l.irq.visit(v);
}

/// One end's means.
pub(crate) type Wire = Means<Fab>;

/// ... new.
pub(crate) fn wire() -> Wire {
    Means::new(Fab::STEP_HZ)
}

impl Wired for Twin {
    type Side = Fab;
    type Wire = Wire;

    fn side(&self) -> &Fab {
        &self.0.fab
    }

    fn start_bytes(w: &mut Wire, v: &mut dyn Visitor, s: &mut Start) {
        Twin::body_bytes(w, v, &mut s.body);
        Twin::truth_bytes(w, v, &mut s.truth);
        v.u64(&mut s.steps);
    }

    #[inline(never)]
    fn blank_start(w: &Wire, side: &Fab) -> Box<Start> {
        Box::new(Start {
            body: Twin::blank_body(w, side),
            truth: Twin::blank_truth(w, side),
            steps: 0,
            flash: Window::Had,
        })
    }

    fn start_body(s: &mut Start) -> &mut Body {
        &mut s.body
    }

    fn fill(side: &Fab, s: &mut Start) {
        if matches!(s.flash, Window::Owed) {
            s.flash = Window::Here(side.flash_window().to_vec());
        }
    }

    fn pieces(side: &Fab, s: &mut Start, f: &mut dyn FnMut(u32, &[u8])) {
        if matches!(s.flash, Window::Owed) {
            for (k, b) in side.flash_window().chunks(WINDOW_PIECE).enumerate() {
                f((k * WINDOW_PIECE) as u32, b);
            }
            s.flash = Window::Had;
        }
    }

    fn piece(&mut self, at: u32, b: &[u8]) {
        self.0.second_window(at, b);
    }

    fn complete(side: &Fab, s: &mut Start) {
        // a command of the MCU's to the die brings the DSP home first: the window is as it was when it went out
        s.flash = Window::Owed;
        Twin::fill(side, s);
    }

    fn truth_bytes(w: &mut Wire, v: &mut dyn Visitor, t: &mut Truth) {
        v.u64(&mut t.step);
        t.ctsi.visit(v);
        // the DSP's halves of the blocks are sections of their own
        if let Some(h) = t.ctsi.dsp_half_mut() {
            h.visit(v);
        }
        side(v, &mut t.lle, &mut *t.net);
        t.mmi.visit(v);
        if let Some(l) = t.mmi.lle.as_deref_mut() {
            l.visit(v);
        }
        t.dspmif.visit(v);
        if let Some(l) = t.dspmif.lle.as_deref_mut() {
            l.visit(v);
        }
        for p in t.pll.iter_mut() {
            p.visit(v);
            if let Some(l) = p.lle.as_deref_mut() {
                l.visit(v);
            }
        }
        w.net(v, &mut *t.net);
        v.u16(&mut t.audio);
        vec_bytes(v, &mut t.api);
        w.heard(v, &mut t.mic, t.step);
    }

    #[inline(never)]
    fn blank_truth(_: &Wire, side: &Fab) -> Box<Truth> {
        side.truth(None).expect("blocks that can be copied")
    }

    fn body_bytes(w: &mut Wire, v: &mut dyn Visitor, b: &mut Body) {
        w.body(v, b);
    }

    fn light_bytes(w: &mut Wire, v: &mut dyn Visitor, b: &mut Body) {
        w.light(v, b);
    }

    fn ears_bytes(v: &mut dyn Visitor, e: &mut Ears) {
        bytes::ears(v, e);
    }

    fn blank_body(w: &Wire, side: &Fab) -> Body {
        w.blank_body(side.own_parts().len(), side.dsp_counts().expect("the DSP"))
    }
}

/// The second node to be made.
pub(crate) struct Make {
    /// The board, by its id.
    pub(crate) board: String,
    pub(crate) ways: Ways,
    /// How it is to run.
    pub(crate) making: Making,
    pub(crate) mailbox: Option<MailboxLayout>,
    /// The one fabric's boot alias and top bank ([`DspFabricConfig`]).
    pub(crate) fabric: (bool, bool),
    pub(crate) air: AirConfig,
    /// What its network is built of.
    pub(crate) net: Vec<u8>,
}

impl Make {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let mut b = core::mem::take(&mut self.board).into_bytes();
        vec_bytes(v, &mut b);
        self.board = String::from_utf8(b).unwrap_or_default();
        v.bool(&mut self.ways.xlat);
        v.bool(&mut self.ways.quiet_ports);
        v.bool(&mut self.ways.spin_skip);
        v.u32(&mut self.making.places);
        v.u64(&mut self.making.every);
        v.bool(&mut self.making.idle);
        let mut some = self.mailbox.is_some();
        v.bool(&mut some);
        if some {
            let m = self.mailbox.get_or_insert(MailboxLayout {
                m2d_slots: 0,
                d2m_slots: 0,
                cursors: 0,
                frame_counter: 0,
                window: 0,
            });
            v.u16(&mut m.m2d_slots);
            v.u16(&mut m.d2m_slots);
            v.u32(&mut m.cursors);
            v.u32(&mut m.frame_counter);
            v.u32(&mut m.window);
        }
        v.bool(&mut self.fabric.0);
        v.bool(&mut self.fabric.1);
        self.air.visit_facts(v);
        vec_bytes(v, &mut self.net);
    }

    /// The order's bytes.
    pub(crate) fn bytes(&mut self) -> Vec<u8> {
        let mut v = Saver::appending(NAME, alloc::vec![MAKE_UPP]);
        self.visit(&mut v);
        v.finish().expect("an order as bytes")
    }

    /// The order's, where `b` is one.
    fn of(b: &[u8]) -> Option<Make> {
        let mut m = Make {
            board: String::new(),
            ways: Ways {
                xlat: false,
                quiet_ports: false,
                spin_skip: false,
            },
            making: Making {
                places: 0,
                every: 0,
                idle: false,
            },
            mailbox: None,
            fabric: (false, false),
            air: AirConfig::default(),
            net: Vec::new(),
        };
        let mut v = Loader::new(NAME, b.strip_prefix(&[MAKE_UPP])?);
        m.visit(&mut v);
        (v.remaining() == 0 && v.into_error().is_none()).then_some(m)
    }
}

/// One service at the far end of `l`, whose first order was `order`: the second node made as it says, and run until the
/// machine's node ends it. `find` gives the board's UPP node by the board's id, `net` a network by what it is built of.
/// False where the node cannot be made: the DSP would wait for ever, so the host closes the line.
pub fn serve(
    l: &mut dyn FarLine,
    order: &[u8],
    find: impl Fn(&str) -> Option<ResolvedNode>,
    net: impl Fn(&[u8]) -> Option<Box<dyn Network>>,
) -> bool {
    let made = || {
        let m = Make::of(order)?;
        let facts = crate::builder::facts_of(&find(&m.board)?).ok()?;
        let (boot_alias, top_bank) = m.fabric;
        let knobs = UppOptions {
            memory: MemoryMap::OneFabric(DspFabricConfig { boot_alias, top_bank }),
            dsp: DspSetup::Lle,
            mailbox: m.mailbox,
            air: m.air,
            ..UppOptions::default()
        };
        // the MCU never runs there: it may start anywhere
        let of = MadeOf::of(&facts, &knobs, facts.flash_base, None);
        UppNode::twin(&of, net(&m.net)?, m.ways, m.making.pace())
    };
    let Some(s) = made() else { return false };
    line::serve(s, wire(), l);
    true
}
