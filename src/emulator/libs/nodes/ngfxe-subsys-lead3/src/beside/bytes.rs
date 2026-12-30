// SPDX-License-Identifier: MPL-2.0

//! What crosses between the machine's node and the second one as bytes, for a pair that shares no memory but a buffer
//! ([`crate::line`]): a browser's two workers have a module's instance each. A node's blocks go by their own visits; what
//! every node has goes here: the DSP itself, its core through a spare one, whose visit is the core's, and the network by
//! its sections. The host's sounds, the far end's and the microphone's, go once each.
//!
//! Of the network goes what it is built of ([`ngfxe_bts::Network::facts`], when the second node is made), every section
//! and every sound it was given ([`ngfxe_bts::Network::given`]). Its host's script stays: an event of it reaches the
//! copy with the next set-back, which the frame it changes asks for ([`crate::ahead::Kind::Heard`]).

use alloc::sync::Arc;
use alloc::vec::Vec;

use ngfxe_bts::Network;
use ngfxe_cpu_c55x::{C55xBus, Config};
use ngfxe_emu_core::surface::SoundContent;
use ngfxe_emu_core::{Processor, ResultCode};
use ngfxe_emu_state::{Loader, Saver, Visit, Visitor};
use ngfxe_part_audio::Mic;

use super::Ears;
use super::parts::{Body, Counts, Taken};
use crate::agent::{Agent, AgentSave};
use crate::line::vec_bytes;

/// One end's means.
pub struct Means<B: C55xBus> {
    /// The core whose visit is the DSP's.
    spare: Agent<B>,
    /// The far end's sounds told.
    told: Vec<[u8; 32]>,
    /// The microphone's sound told.
    mic: Mic,
    /// The node's steps in a second of the phone's.
    step_hz: u64,
}

impl<B: C55xBus> Means<B> {
    /// Those of a node with `step_hz` steps in a second of the phone's.
    #[must_use]
    pub fn new(step_hz: u64) -> Means<B> {
        Means {
            spare: Agent::new(Config::lead3()),
            told: Vec::new(),
            mic: Mic::default(),
            step_hz,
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

    /// The DSP without its memory and its translator's blocks, as bytes or from them.
    pub fn light(&mut self, v: &mut dyn Visitor, b: &mut Body) {
        self.agent(v, &mut b.agent);
        counts(v, &mut b.counts);
    }

    /// The DSP, as bytes or from them.
    pub fn body(&mut self, v: &mut dyn Visitor, b: &mut Body) {
        self.light(v, b);
        for m in &mut b.memory {
            vec_bytes(v, m);
        }
        v.u32(&mut b.taken.most);
        v.u32(&mut b.taken.anew);
        vec_bytes(v, &mut b.blocks);
    }

    /// One to load into, with `stores` stores of its own and the counts `counts`.
    #[must_use]
    pub fn blank_body(&self, stores: usize, counts: Counts) -> Body {
        Body {
            agent: self.spare.save(),
            memory: alloc::vec![Vec::new(); stores],
            counts,
            taken: Taken::default(),
            blocks: Vec::new(),
        }
    }

    /// The network's sections, each with its length, for one may take all that is left; then the sounds not told yet.
    pub fn net(&mut self, v: &mut dyn Visitor, net: &mut dyn Network) {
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

    /// The microphone at step `now`, where it hears another sound than before: its sound, where that is another than was
    /// told, and what a live one has queued.
    pub fn heard(&mut self, v: &mut dyn Visitor, mic: &mut Option<Mic>, now: u64) {
        let mut some = mic.is_some();
        v.bool(&mut some);
        if some {
            self.heard_by(v, mic.get_or_insert_default(), now);
        }
    }

    fn heard_by(&mut self, v: &mut dyn Visitor, mic: &mut Mic, now: u64) {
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
        mic.live_take(self.step_hz, queued);
    }
}

/// What a live microphone has queued, as bytes or from them.
pub fn ears(v: &mut dyn Visitor, e: &mut Ears) {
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
