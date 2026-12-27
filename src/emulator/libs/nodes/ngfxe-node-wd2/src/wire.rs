// SPDX-License-Identifier: MPL-2.0

//! What crosses between the machine's node and the DSP's own ([`crate::second`]) as bytes, for a pair that shares no
//! memory but a buffer (`ngfxe_subsys_lead3::line`): a browser's two workers have a module's instance each. Every block
//! goes by its own visit, as a save has it, and the network by its sections; the DSP's core through a spare one, whose
//! visit is the core's. The host's sounds, the far end's and the microphone's, go once each.
//!
//! Of the network goes what it is built of ([`ngfxe_bts::Network::facts`], when the second node is made), every section
//! and every sound it was given ([`ngfxe_bts::Network::given`]). Its host's script stays: an event of it reaches the
//! copy with the next set-back, which the frame it changes asks for (`ngfxe_subsys_lead3::ahead`'s `Heard`).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use ngfxe_bts::{AirConfig, Network};
use ngfxe_cpu_c55x::Config;
use ngfxe_desc::{MailboxLayout, ResolvedNode};
use ngfxe_emu_core::build::NodeBuildOptions;
use ngfxe_emu_core::line::FarLine;
use ngfxe_emu_core::surface::SoundContent;
use ngfxe_emu_core::{Processor, ResultCode};
use ngfxe_emu_state::{Loader, Saver, Visit, Visitor};
use ngfxe_part_audio::Mic;
use ngfxe_subsys_lead3::agent::{Agent, AgentSave};
use ngfxe_subsys_lead3::ahead::Pace;
use ngfxe_subsys_lead3::line::{self, MAKE, Wired, vec_bytes};

use crate::Wd2Options;
use crate::devs::DspSide;
use crate::fabric::Fab;
use crate::levers::Levers;
use crate::node::Wd2Node;
use crate::room::Taken;
use crate::second::{Body, Counts, Ears, Start, Truth, Twin};

/// The name in a refusal.
const NAME: &str = "two-cores";

/// One end's means.
pub(crate) struct Wire {
    /// The core whose visit is the DSP's.
    spare: Agent<Fab>,
    /// The far end's sounds told.
    told: Vec<[u8; 32]>,
    /// The microphone's sound told.
    mic: Mic,
}

impl Wire {
    pub(crate) fn new() -> Wire {
        Wire {
            spare: Agent::new(Config::lead3()),
            told: Vec::new(),
            mic: Mic::default(),
        }
    }

    fn agent(&mut self, v: &mut dyn Visitor, a: &mut AgentSave) {
        if !v.loading() {
            self.spare.restore(a);
        }
        Processor::visit(self.spare.core_mut(), v);
        Visit::visit(&mut self.spare, v);
        self.spare.visit_stats(v);
        if v.loading() {
            self.spare.loaded();
            *a = self.spare.save();
        }
    }

    /// The network's sections, each with its length, for one may take all that is left; then the sounds not told yet.
    fn net(&mut self, v: &mut dyn Visitor, net: &mut dyn Network) {
        let mut keys = Vec::new();
        net.sections(&mut keys);
        let mut b = Vec::new();
        for (key, leaf) in keys {
            if v.loading() {
                vec_bytes(v, &mut b);
                let mut s = Loader::new(leaf.name, &b);
                net.visit_section(key, &mut s);
                let left = s.remaining();
                if let Some(e) = s.into_error() {
                    v.fail(e.code, e.why);
                } else if left != 0 {
                    v.fail(
                        ResultCode::ErrInval,
                        alloc::format!("{left} bytes left of {}", leaf.name),
                    );
                }
            } else {
                b.clear();
                let mut s = Saver::appending(leaf.name, core::mem::take(&mut b));
                net.visit_section(key, &mut s);
                match s.finish() {
                    Ok(done) => b = done,
                    Err(e) => v.fail(e.code, e.why),
                }
                vec_bytes(v, &mut b);
            }
        }
        let mut new = Vec::new();
        if !v.loading() {
            net.given(&mut new);
            new.retain(|s| !self.told.contains(s));
        }
        let mut n = new.len() as u32;
        v.u32(&mut n);
        for k in 0..n as usize {
            if !v.ok() {
                return;
            }
            let mut sha = new.get(k).copied().unwrap_or_default();
            v.raw(&mut sha);
            let mut c = net
                .far_content(&sha)
                .cloned()
                .unwrap_or(SoundContent::Frames(Arc::from([])));
            sound(v, &mut c);
            if v.loading() {
                net.far_give(sha, &c);
            } else {
                self.told.push(sha);
            }
        }
    }

    /// The microphone at step `now`: its sound, where that is another than before, and what a live one has queued.
    fn heard(&mut self, v: &mut dyn Visitor, mic: &mut Mic, now: u64) {
        let mut queued = mic.live_queued(now);
        mic.set_live(None);
        let mut new = !v.loading() && *mic != self.mic;
        v.bool(&mut new);
        if new {
            if !v.loading() {
                self.mic = mic.clone();
            }
            let mut b = pcm_bytes(self.mic.samples());
            vec_bytes(v, &mut b);
            let mut pause = self.mic.pause().map_or(u64::MAX, |p| p as u64);
            v.u64(&mut pause);
            if v.loading() {
                self.mic = Mic::default();
                self.mic
                    .load_as(&samples(&b), usize::try_from(pause).ok().filter(|_| pause != u64::MAX));
            }
        }
        if v.loading() {
            *mic = self.mic.clone();
        }
        ears(v, &mut queued);
        mic.live_take(crate::TIME_BASE.step_hz(), queued);
    }
}

fn ears(v: &mut dyn Visitor, e: &mut Ears) {
    let mut some = e.is_some();
    v.bool(&mut some);
    if some {
        let (from, pcm) = e.get_or_insert_default();
        v.u64(from);
        let mut b = pcm_bytes(pcm);
        vec_bytes(v, &mut b);
        *pcm = samples(&b);
    }
}

fn pcm_bytes(pcm: &[i16]) -> Vec<u8> {
    pcm.iter().flat_map(|s| s.to_le_bytes()).collect()
}

fn samples(b: &[u8]) -> Vec<i16> {
    b.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]])).collect()
}

fn sound(v: &mut dyn Visitor, c: &mut SoundContent) {
    let mut pcm = matches!(c, SoundContent::Pcm(_));
    v.bool(&mut pcm);
    let mut b = match c {
        SoundContent::Pcm(p) => pcm_bytes(p),
        SoundContent::Frames(f) => f.to_vec(),
    };
    vec_bytes(v, &mut b);
    if v.loading() {
        *c = if pcm {
            SoundContent::Pcm(samples(&b).into())
        } else {
            SoundContent::Frames(b.into())
        };
    }
}

/// The blocks only the DSP reaches, as the node's sections have them, with the network `net` its radio hears.
fn side(v: &mut dyn Visitor, l: &mut DspSide, net: &mut dyn Network) {
    l.mfi.visit(v);
    l.mfi.rx.visit(v);
    l.mfi.fsm.visit(v);
    l.mfi.tx.visit(v);
    l.air.visit(v);
    if let Some(c) = l.cell.as_deref_mut() {
        c.rx.visit(v);
        c.tx.visit(v);
        c.bts.visit_with(net, v);
    }
    if let Some(d) = l.rx_delay.as_deref_mut() {
        d.visit(v);
    }
    l.scu.visit(v);
    l.coder.visit(v);
    l.coder.unit.visit(v);
    l.rhea.visit(v);
    l.pcm.visit(v);
    l.irq.visit(v);
    if let Some(m) = l.sm.as_mut() {
        m.visit(v);
    }
    if let Some(r) = l.rf.as_mut() {
        r.visit(v);
    }
    l.dbus.visit(v);
}

fn counts(v: &mut dyn Visitor, c: &mut Counts) {
    for s in [&mut c.mem, &mut c.io] {
        for n in [
            &mut s.n_reads,
            &mut s.n_writes,
            &mut s.n_unmapped,
            &mut s.n_width_violations,
        ] {
            v.u64(n);
        }
    }
    for f in &mut c.foreign {
        v.u64(&mut f.reads);
        v.u64(&mut f.writes);
    }
    v.u32(&mut c.announced);
    v.u64(&mut c.n_stalled);
    v.u64(&mut c.fetch_busy);
    v.u64(&mut c.read_busy);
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
        })
    }

    fn truth_bytes(w: &mut Wire, v: &mut dyn Visitor, t: &mut Truth) {
        v.u64(&mut t.step);
        t.ctsi.visit(v);
        // the DSP's halves of the two are sections of their own
        if let Some(h) = t.ctsi.dsp_half_mut() {
            h.visit(v);
        }
        side(v, &mut t.side, &mut *t.net);
        t.mmi.visit(v);
        t.dspmif.visit(v);
        if let Some(l) = t.dspmif.lle.as_deref_mut() {
            l.visit(v);
        }
        t.codec.visit(v);
        w.net(v, &mut *t.net);
        v.u16(&mut t.audio);
        v.bool(&mut t.voice);
        t.lport.visit(v);
        vec_bytes(v, &mut t.api);
        v.u32(&mut t.sdram.0);
        vec_bytes(v, &mut t.sdram.1);
        let mut some = t.mic.is_some();
        v.bool(&mut some);
        if some {
            w.heard(v, t.mic.get_or_insert_default(), t.step);
        }
    }

    #[inline(never)]
    fn blank_truth(_: &Wire, side: &Fab) -> Box<Truth> {
        side.truth(None).expect("blocks that can be copied")
    }

    fn body_bytes(w: &mut Wire, v: &mut dyn Visitor, b: &mut Body) {
        w.agent(v, &mut b.agent);
        for m in &mut b.memory {
            vec_bytes(v, m);
        }
        counts(v, &mut b.counts);
        v.u32(&mut b.taken.most);
        v.u32(&mut b.taken.anew);
        vec_bytes(v, &mut b.blocks);
    }

    fn ears_bytes(v: &mut dyn Visitor, e: &mut Ears) {
        ears(v, e);
    }

    fn blank_body(w: &Wire, side: &Fab) -> Body {
        Body {
            agent: w.spare.save(),
            memory: Default::default(),
            counts: side.dsp_counts().expect("the DSP"),
            taken: Taken::default(),
            blocks: Vec::new(),
        }
    }
}

/// The second node to be made.
pub(crate) struct Make {
    /// The board, by its id.
    pub(crate) board: String,
    /// Its DSP's code is translated.
    pub(crate) xlat: bool,
    pub(crate) levers: Levers,
    /// The places its translator may take before it begins anew.
    pub(crate) places: u32,
    /// Steps between its kept points; it stays out where the DSP has nothing to do too.
    pub(crate) every: u64,
    pub(crate) idle: bool,
    pub(crate) mailbox: Option<MailboxLayout>,
    pub(crate) air: AirConfig,
    /// What its network is built of.
    pub(crate) net: Vec<u8>,
}

impl Make {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let mut b = core::mem::take(&mut self.board).into_bytes();
        vec_bytes(v, &mut b);
        self.board = String::from_utf8(b).unwrap_or_default();
        v.bool(&mut self.xlat);
        self.levers.visit(v);
        v.u32(&mut self.places);
        v.u64(&mut self.every);
        v.bool(&mut self.idle);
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
        self.air.visit_facts(v);
        vec_bytes(v, &mut self.net);
    }

    /// The order's bytes.
    pub(crate) fn bytes(&mut self) -> Vec<u8> {
        let mut v = Saver::appending(NAME, alloc::vec![MAKE]);
        self.visit(&mut v);
        v.finish().expect("an order as bytes")
    }

    /// The order's, where `b` is one.
    fn of(b: &[u8]) -> Option<Make> {
        let mut m = Make {
            board: String::new(),
            xlat: false,
            levers: Levers::default(),
            places: 0,
            every: 0,
            idle: false,
            mailbox: None,
            air: AirConfig::default(),
            net: Vec::new(),
        };
        let mut v = Loader::new(NAME, b.strip_prefix(&[MAKE])?);
        m.visit(&mut v);
        (v.remaining() == 0 && v.into_error().is_none()).then_some(m)
    }
}

/// One service at the far end of `l`, whose first order was `order`: the second node made as it says, and run until the
/// machine's node ends it. `find` gives the board's node by the board's id, `net` a network by what it is built of. False
/// where the node cannot be made: the DSP would wait for ever, so the host closes the line.
pub fn serve(
    l: &mut dyn FarLine,
    order: &[u8],
    find: impl Fn(&str) -> Option<ResolvedNode>,
    net: impl Fn(&[u8]) -> Option<Box<dyn Network>>,
) -> bool {
    let made = || {
        let m = Make::of(order)?;
        let knobs = Wd2Options {
            mailbox: m.mailbox,
            air: m.air,
            ..Wd2Options::default()
        };
        let of = (
            find(&m.board)?,
            NodeBuildOptions::default(),
            crate::beside::quiet_knobs(&knobs),
        );
        let pace = Pace {
            every: m.every,
            idle: if m.idle { None } else { Some(crate::beside::IDLE) },
        };
        Wd2Node::twin(&of, net(&m.net)?, m.levers, (m.xlat, None, m.places), pace)
    };
    let Some(s) = made() else { return false };
    line::serve(s, Wire::new(), l);
    true
}
