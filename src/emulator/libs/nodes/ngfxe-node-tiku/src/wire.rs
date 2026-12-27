// SPDX-License-Identifier: MPL-2.0

//! What crosses between the machine's node and the second one ([`crate::second`]) as bytes and words, for a pair that
//! shares no memory but a buffer ([`crate::line`]): a browser's two workers have a module's instance each. Every block
//! goes by its own visit, as a save has it; the A-DSP's core through a spare one, whose visit is the core's.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_cpu_c55x::Config;
use ngfxe_emu_core::Processor;
use ngfxe_emu_state::{Loader, Saver, Visit, Visitor};
use ngfxe_subsys_lead3::agent::{Agent, AgentSave};

use crate::beside::XlatAsk;
use crate::ears::Ears;
use crate::fabric::Fab;
use crate::second::{Body, Counts, How, Kind, Place, Rec, Start, Truth};

/// Words a record takes.
pub(crate) const WORDS: usize = 6;

/// What goes along the second node's way to the machine's, in its order.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    /// A record.
    Rec(Rec),
    /// Every step below it is done, whether the core halted there, the time the work since is worth
    /// ([`crate::gain::Meter`]), and the time it took.
    Front(u64, bool, u64, u64),
    /// What follows is after this many starts and set-backs.
    Epoch(u64),
}

/// `r` in three words.
pub(crate) fn pack(r: &Rec) -> [u64; 3] {
    let kind = match r.kind {
        Kind::Lines => 0,
        Kind::PortRead => 1,
        Kind::PortWrite => 2,
        Kind::Read => 3,
        Kind::Write => 4,
        Kind::Home => 5,
    };
    [
        r.step,
        r.value,
        u64::from(r.pc & 0xFF_FFFF) | u64::from(r.at & 0xFF_FFFF) << 24 | kind << 48 | u64::from(r.after) << 52,
    ]
}

/// The record of three words ([`pack`]).
pub(crate) fn unpack([step, value, w]: [u64; 3]) -> Rec {
    Rec {
        step,
        value,
        pc: (w & 0xFF_FFFF) as u32,
        at: (w >> 24 & 0xFF_FFFF) as u32,
        kind: match w >> 48 & 7 {
            0 => Kind::Lines,
            1 => Kind::PortRead,
            2 => Kind::PortWrite,
            3 => Kind::Read,
            4 => Kind::Write,
            _ => Kind::Home,
        },
        after: w >> 52 & 1 != 0,
    }
}

impl Item {
    /// Appends it to `out`.
    pub(crate) fn put(&self, out: &mut Vec<u32>) {
        let w = match self {
            Item::Rec(r) => pack(r),
            Item::Front(step, halted, worth, took) => [
                *step,
                u64::from(*halted) | worth << 1,
                6 << 48 | (*took).min((1 << 48) - 1),
            ],
            Item::Epoch(n) => [*n, 0, 7 << 48],
        };
        for w in w {
            out.extend([w as u32, (w >> 32) as u32]);
        }
    }

    /// The item of [`WORDS`] words.
    pub(crate) fn of(w: &[u32]) -> Item {
        let w = [0, 2, 4].map(|k: usize| u64::from(w[k]) | u64::from(w[k + 1]) << 32);
        match w[2] >> 48 & 7 {
            6 => Item::Front(w[0], w[1] & 1 != 0, w[1] >> 1, w[2] & ((1 << 48) - 1)),
            7 => Item::Epoch(w[0]),
            _ => Item::Rec(unpack(w)),
        }
    }
}

/// The second node to be made.
pub(crate) struct Make {
    pub(crate) board: String,
    /// The bytes of its flash.
    pub(crate) nor: u64,
    /// Its DSP's translator.
    pub(crate) xlat: XlatAsk,
    pub(crate) how: How,
}

impl Make {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let mut b = core::mem::take(&mut self.board).into_bytes();
        vec(v, &mut b);
        self.board = String::from_utf8(b).unwrap_or_default();
        v.u64(&mut self.nor);
        v.bool(&mut self.xlat.on);
        v.bool(&mut self.xlat.plain_fetch);
        v.bool(&mut self.xlat.close_trial);
        v.bool(&mut self.xlat.failing_pass);
        v.bool(&mut self.xlat.wide_checks);
        v.bool(&mut self.xlat.look);
        v.bool(&mut self.xlat.moves);
        v.u32(&mut self.xlat.stands);
        v.u32(&mut self.xlat.makings);
        v.u64(&mut self.how.every);
        v.bool(&mut self.how.idle);
        v.bool(&mut self.how.transfers);
        v.bool(&mut self.how.moves_in);
        v.bool(&mut self.how.heavy);
        v.u32(&mut self.how.places);
    }

    /// The order's, where `b` is one.
    pub(crate) fn of(b: &[u8]) -> Option<Make> {
        let mut m = Make {
            board: String::new(),
            nor: 0,
            xlat: XlatAsk {
                on: false,
                plain_fetch: false,
                close_trial: false,
                failing_pass: false,
                wide_checks: false,
                look: false,
                moves: false,
                stands: 0,
                makings: 0,
            },
            how: How {
                every: 0,
                idle: false,
                transfers: false,
                moves_in: false,
                heavy: false,
                places: 0,
            },
        };
        let mut v = Loader::new("two-cores", b.strip_prefix(&[MAKE])?);
        m.visit(&mut v);
        v.into_error().is_none().then_some(m)
    }
}

const START: u8 = 1;
const BACK: u8 = 2;
const HOME: u8 = 3;
const MAKE: u8 = 4;
const END: u8 = 5;
const HEAR: u8 = 6;

/// What the machine's node asks.
pub(crate) enum Order {
    /// A second node made: the first of a service.
    Make(Make),
    /// The A-DSP goes out, with how far ahead it may run.
    Start(Box<Start>, u64),
    /// Back to record `at`, `last` after it, on from `place` with `truth`.
    Back(u64, Option<Rec>, Place, Box<Truth>),
    /// Home at record `at` and step `step`.
    Home(u64, u64),
    /// What the microphone will be heard as from now.
    Hear(Ears),
    /// The service ends.
    End,
}

/// A vector's length and its bytes.
fn vec(v: &mut dyn Visitor, b: &mut Vec<u8>) {
    let mut n = b.len() as u32;
    v.u32(&mut n);
    if v.loading() {
        b.clear();
        b.resize(if v.ok() { n as usize } else { 0 }, 0);
    }
    v.raw(b);
}

fn truth(v: &mut dyn Visitor, t: &mut Truth) {
    v.u64(&mut t.step);
    t.ctsi.ctsi.visit(v);
    t.ctsi.part.visit(v);
    if let Some(h) = t.ctsi.ctsi.dsp_half_mut() {
        h.visit(v);
    }
    t.codec.visit(v);
    t.stereo.visit(v);
    t.pcm.visit(v);
    t.uif.visit(v);
    t.uif.cbus.visit(v);
    if let Some(l) = t.uif.lines_mut() {
        l.visit(v);
    }
    t.mmi.visit(v);
    t.api.visit(v);
    t.rhea.visit(v);
    t.xfer.visit(v);
    t.latch.visit(v);
    t.mail.visit(v);
    t.dsps_mail.visit(v);
    v.u16(&mut t.audio);
    vec(v, &mut t.api_ram);
    vec(v, &mut t.shared);
    v.u32(&mut t.sdram.0);
    vec(v, &mut t.sdram.1);
}

fn ears(v: &mut dyn Visitor, e: &mut Ears) {
    v.bool(&mut e.live);
    v.u64(&mut e.from);
    let mut b: Vec<u8> = e.pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
    vec(v, &mut b);
    if v.loading() {
        e.pcm = b.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]])).collect();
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

/// The machine's blocks to load into.
#[inline(never)]
fn blank_truth(f: &Fab) -> Box<Truth> {
    Box::new(f.truth(None))
}

/// One end's means.
pub(crate) struct Wire {
    /// The core whose visit is the A-DSP's.
    spare: Agent<Fab>,
}

impl Wire {
    pub(crate) fn new(cfg: Config) -> Wire {
        Wire { spare: Agent::new(cfg) }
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

    fn body(&mut self, v: &mut dyn Visitor, b: &mut Body) {
        self.agent(v, &mut b.agent);
        vec(v, &mut b.iram);
        vec(v, &mut b.block);
        counts(v, &mut b.counts);
        b.hwe.visit(v);
        vec(v, &mut b.blocks);
        v.u32(&mut b.places.0);
        v.u32(&mut b.places.1);
    }

    fn start(&mut self, v: &mut dyn Visitor, s: &mut Start) {
        self.body(v, &mut s.body);
        truth(v, &mut s.truth);
        v.u32(&mut s.scr[0]);
        v.u64(&mut s.steps);
        s.pll.visit(v);
        if let Some(l) = s.pll.lle.as_deref_mut() {
            l.visit(v);
        }
        s.dspmif.visit(v);
        ears(v, &mut s.ears);
        let mut some = s.flash.is_some();
        v.bool(&mut some);
        if some {
            let f = s.flash.get_or_insert_with(|| (0, Vec::new()));
            v.u32(&mut f.0);
            vec(v, &mut f.1);
        } else {
            s.flash = None;
        }
    }

    /// `o` as bytes in `out`.
    pub(crate) fn order(&mut self, o: &mut Order, out: &mut Vec<u8>) {
        out.clear();
        let mut v = Saver::appending("two-cores", core::mem::take(out));
        match o {
            Order::Start(s, lead) => {
                v.u8(&mut { START });
                v.u64(lead);
                self.start(&mut v, s);
            }
            Order::Back(at, last, place, t) => {
                v.u8(&mut { BACK });
                v.u64(at);
                let mut some = last.is_some();
                v.bool(&mut some);
                if let Some(r) = last {
                    for mut w in pack(r) {
                        v.u64(&mut w);
                    }
                }
                let (mut k, mut s) = match place {
                    Place::Access => (0, 0),
                    Place::Top(s) => (1, *s),
                    Place::Tail(s) => (2, *s),
                };
                v.u8(&mut k);
                v.u64(&mut s);
                truth(&mut v, t);
            }
            Order::Home(at, step) => {
                v.u8(&mut { HOME });
                v.u64(at);
                v.u64(step);
            }
            Order::Hear(e) => {
                v.u8(&mut { HEAR });
                ears(&mut v, e);
            }
            Order::Make(m) => {
                v.u8(&mut { MAKE });
                m.visit(&mut v);
            }
            Order::End => v.u8(&mut { END }),
        }
        *out = v.finish().expect("an order as bytes");
    }

    /// The order of `b`, its blocks made over `f`'s own.
    pub(crate) fn order_of(&mut self, f: &Fab, b: &[u8]) -> Order {
        let mut v = Loader::new("two-cores", b);
        let mut kind = 0u8;
        v.u8(&mut kind);
        let o = match kind {
            START => {
                let mut lead = 0;
                v.u64(&mut lead);
                let mut s = self.blank_start(f);
                self.start(&mut v, &mut s);
                Order::Start(s, lead)
            }
            BACK => {
                let mut at = 0;
                v.u64(&mut at);
                let mut some = false;
                v.bool(&mut some);
                let last = some.then(|| {
                    let mut w = [0; 3];
                    for w in &mut w {
                        v.u64(w);
                    }
                    unpack(w)
                });
                let (mut k, mut s) = (0u8, 0u64);
                v.u8(&mut k);
                v.u64(&mut s);
                let place = match k {
                    0 => Place::Access,
                    1 => Place::Top(s),
                    _ => Place::Tail(s),
                };
                let mut t = blank_truth(f);
                truth(&mut v, &mut t);
                Order::Back(at, last, place, t)
            }
            HOME => {
                let (mut at, mut step) = (0, 0);
                v.u64(&mut at);
                v.u64(&mut step);
                Order::Home(at, step)
            }
            HEAR => {
                let mut e = Ears::default();
                ears(&mut v, &mut e);
                Order::Hear(e)
            }
            // no other is asked for in a service
            _ => return Order::End,
        };
        assert_eq!(v.remaining(), 0, "an order's bytes");
        assert!(v.into_error().is_none(), "an order's bytes");
        o
    }

    /// A start to load into.
    #[inline(never)]
    fn blank_start(&self, f: &Fab) -> Box<Start> {
        Box::new(Start {
            body: self.blank(f),
            truth: f.truth(None),
            scr: [0],
            steps: 0,
            pll: f.d.pll[0].clone(),
            dspmif: f.d.dspmif[1].clone(),
            ears: Ears::default(),
            flash: None,
        })
    }

    /// A body to load into.
    fn blank(&self, f: &Fab) -> Body {
        Body {
            agent: self.spare.save(),
            iram: Vec::new(),
            block: Vec::new(),
            counts: f.a_counts(),
            hwe: f.d.hwe.clone(),
            blocks: Vec::new(),
            places: (0, 0),
        }
    }

    /// The A-DSP as bytes in `out`.
    pub(crate) fn put_body(&mut self, b: &mut Body, out: &mut Vec<u8>) {
        out.clear();
        let mut v = Saver::appending("two-cores", core::mem::take(out));
        self.body(&mut v, b);
        *out = v.finish().expect("the A-DSP as bytes");
    }

    /// The A-DSP of `b`.
    pub(crate) fn body_of(&mut self, f: &Fab, b: &[u8]) -> Body {
        let mut h = self.blank(f);
        let mut v = Loader::new("two-cores", b);
        self.body(&mut v, &mut h);
        assert_eq!(v.remaining(), 0, "the A-DSP's bytes");
        assert!(v.into_error().is_none(), "the A-DSP's bytes");
        h
    }
}
