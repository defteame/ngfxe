// SPDX-License-Identifier: MPL-2.0

//! The DSP's sound after its synthesiser (a golden move): the audio server's set-up (`F3/01`, `F3/13`), family A's
//! three stages on each slice and both families' v4 music path — as the DSP's code computes them — then the machine's
//! conversion to the mixer's rate.
//!
//! **The set-up** (the audio server, `F3`) \[C: 04.08's code, 06.34's the same at other addresses; LLE mode's runs\]:
//!
//! - `F3/01` (`0x426273`): the audio mode is the payload's byte 9 (`0x78AD`); its index in the mode table (`0x42634C`,
//!   the last equal, else 0) selects three settings words (`0x426380`) — `0x78A8` and `0x78A9` masked by the payload's
//!   words 8 and 9 (`AND NOT`) — and the stage-1 table (`0x866F21`). The DSP answers it with `F3/02`, no payload, which
//!   the MCU drops unread (`0x0136C722`).
//! - `F3/13` (`0x426496`): the profile — the payload's first word — while the synthesiser is open (a flag the boot sets
//!   and the open clears, `0x4980`): when it changes, the compressor's tables are copied again for it (its curve set,
//!   [`layout::curve_set`]) and its smoothed energies cleared (`0x85DD8F`). 06.34's MCU sends it (4) before each tune,
//!   04.08's only at boot, while the flag holds: 06.34's music is louder by the curve.
//! - The synthesiser's open (`E9/00`, `0x846325`): the frequency-domain block and stage 2 set up — their tables copied
//!   from the image, their state cleared (`0x85DD8F`, `0x833BFB`, `0x859872`). Its load (`E9/04`, `0x846B69`):
//!   stage 1 set up for the mode — its table copied, its history cleared — and again at the first slice after an
//!   `F3/01` whose mode differs from the one it was set up for (`0x7897` bit 1, `0x425E74`, `0x846892`).
//!
//! **Each slice** (family A, the music path `0x84688A`, one cycle after the synthesiser rendered it — so the model
//! holds a slice back one and sounds it a slice later \[C\]): stage 1 while `0x78A9` bit 8, the frequency-domain block
//! and stage 2 while `0x78A8` bit 15; the music path's other stages (`0x78A9` bit 9, `0x865325`; `0x8652B7`) are set in
//! none of the twelve modes of either build and not modelled \[C, U\]. Then v4 ([`v4`]) — on family B straight from the
//! synthesiser.
//!
//! **Not modelled** \[S\]: the stages' state across a mode that turns them off and on (kept, as the DSP keeps its
//! RAM); `F3/01`'s overrides (`0x7883`–`0x7888`, their boot values assumed: no record in the flows measured writes
//! them); the compressor's other smoother (`0x82AC38`, taken when `0x7898` bit 15 is clear — set at every slice
//! measured); v4's sum with a tone (the music's half, the tone on its own voice).

pub mod fd;
pub mod fir;
pub mod layout;
pub mod v4;

use ngfxe_dsp::ports::McuPeek;
use ngfxe_emu_state::Visitor;

use fd::{BANDS, CURVE, Fd};
use fir::{Stage1, Stage2, TAPS1, TAPS2, WORDS1};
use layout::{Flash, LAYOUTS, Layout, MODES};
use v4::{COEFS, V4};

/// Samples a slice at 16 kHz: what the synthesiser renders at each slice's time ([`crate::synth`]), what the audio
/// server's stages and v4 take of it.
pub const SLICE: usize = 160;
/// v4's earpiece words of a slice: five a frame, two frames every four samples.
pub const WORDS: usize = SLICE * 5 / 2;

/// A trial's record of what the path gave, slice by slice (not state: never visited or compared, like the node's
/// transcript recorder); off unless a trial turns it on. Built only with the feature `trial`.
#[cfg(feature = "trial")]
#[derive(Clone, Debug, Default)]
pub struct Tap(pub Option<alloc::vec::Vec<Tapped>>);

#[cfg(feature = "trial")]
impl PartialEq for Tap {
    fn eq(&self, _: &Tap) -> bool {
        true
    }
}

#[cfg(feature = "trial")]
impl Eq for Tap {}

#[cfg(feature = "trial")]
impl core::hash::Hash for Tap {
    fn hash<H: core::hash::Hasher>(&self, _: &mut H) {}
}

/// One slice through the path (the feature `trial`).
#[cfg(feature = "trial")]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Tapped {
    /// The machine tick it sounds from.
    pub at: u64,
    /// The words v4 took: the audio server's stages' (family A) or the synthesiser's.
    pub slice: [i16; SLICE],
    /// v4's earpiece words.
    pub words: [i16; WORDS],
    /// The mixer's samples.
    pub pcm: [i16; SLICE],
}

/// The audio server's state (inside the `dsp` section).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct AudioServer {
    /// The layout: 0 not looked for yet, 1 none, `2 + k` [`LAYOUTS`]`[k]`.
    pub layout: u8,
    /// The audio mode (`0x78AD`) and its index (`0x78AE`).
    pub mode: u16,
    /// See [`AudioServer::mode`].
    pub sel: u16,
    /// The settings `0x78A8`, `0x78A9`.
    pub settings: [u16; 2],
    /// The mode stage 1 was set up for.
    pub s1_mode: u16,
    /// Stage 1 is to be set up at the next slice.
    pub s1_pending: bool,
    /// The profile (the FD descriptor's word `0x20`).
    pub profile: u16,
    /// The synthesiser is open (the profile heard).
    pub open: bool,
    /// Stage 1.
    pub s1: Stage1,
    /// The frequency-domain block.
    pub fd: Fd,
    /// Stage 2.
    pub s2: Stage2,
    /// A slice held back one (family A): its words, whether one is held.
    pub held: [i16; SLICE],
    /// See [`AudioServer::held`].
    pub holding: bool,
    /// v4.
    pub v4: V4,
    /// A trial's record (not state; the feature `trial`).
    #[cfg(feature = "trial")]
    pub tap: Tap,
}

impl Default for AudioServer {
    fn default() -> AudioServer {
        AudioServer {
            layout: 0,
            mode: 0,
            sel: 0,
            settings: [0; 2],
            s1_mode: 0,
            s1_pending: false,
            profile: 0,
            open: false,
            s1: Stage1::default(),
            fd: Fd::default(),
            s2: Stage2 {
                round: true,
                ..Stage2::default()
            },
            held: [0; SLICE],
            holding: false,
            v4: V4::default(),
            #[cfg(feature = "trial")]
            tap: Tap::default(),
        }
    }
}

/// What a slice through the audio path gives the mixer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Out {
    /// The mixer's samples, 16 kHz.
    pub pcm: [i16; SLICE],
    /// The slice is one held back (family A): it sounds a slice later.
    pub late: bool,
    /// The words v4 took (for the tap: the feature `trial`).
    #[cfg(feature = "trial")]
    pub slice: [i16; SLICE],
    /// v4's earpiece words (for the tap: the feature `trial`).
    #[cfg(feature = "trial")]
    pub words: [i16; WORDS],
}

impl AudioServer {
    /// The layout, looked for once (with the bank lent).
    fn layout<B: McuPeek + ?Sized>(&mut self, bank: Option<&B>) -> Option<&'static Layout> {
        if self.layout == 0
            && let Some(b) = bank
        {
            self.layout = match layout::find(b) {
                Some(k) => 2 + k as u8,
                None => 1,
            };
        }
        self.layout.checked_sub(2).and_then(|k| LAYOUTS.get(usize::from(k)))
    }

    /// Whether the image's layout is known (looked for now if not yet): the DSP's sound modelled.
    pub fn known<B: McuPeek + ?Sized>(&mut self, bank: Option<&B>) -> bool {
        self.layout(bank).is_some()
    }

    /// `F3/01`: the set-up's payload (from the byte after the message id).
    pub fn setup<B: McuPeek + ?Sized>(&mut self, bank: Option<&B>, payload: &[u8]) {
        let w = |k: usize| -> u16 {
            payload
                .get(2 * k..2 * k + 2)
                .map_or(0, |b| u16::from_be_bytes([b[0], b[1]]))
        };
        let mode = w(4) & 0xFF;
        self.mode = mode;
        let Some(l) = self.layout(bank) else { return };
        let (Some(c), Some(b)) = (l.chain, bank) else { return };
        let f = Flash(b);
        let mut ids = [0u16; MODES];
        let mut count = [0u16; 1];
        if f.ram(l.cinit, c.ids, &mut ids).is_none() || f.ram(l.cinit, c.count, &mut count).is_none() {
            return;
        }
        let n = usize::from(count[0]).min(MODES);
        self.sel = ids[..n].iter().rposition(|&i| i == mode).unwrap_or(0) as u16;
        let mut s = [0u16; 3];
        if f.ram(l.cinit, c.settings + 3 * u32::from(self.sel), &mut s).is_some() {
            self.settings = [s[0] & !w(8), s[1] & !w(9)];
        }
        if mode != self.s1_mode {
            self.s1_pending = true;
        }
    }

    /// `F3/13`: the profile, heard while the synthesiser is open.
    pub fn profile<B: McuPeek + ?Sized>(&mut self, bank: Option<&B>, v: u16) {
        if !self.open || v == self.profile {
            return;
        }
        self.profile = v;
        self.drc_tables(bank);
        self.fd.smooth = [0; BANDS];
    }

    /// The compressor's tables for the profile (`0x85DD8F`).
    fn drc_tables<B: McuPeek + ?Sized>(&mut self, bank: Option<&B>) {
        let Some(l) = self.layout(bank) else { return };
        let (Some(c), Some(b)) = (l.chain, bank) else { return };
        let f = Flash(b);
        let mut bands = [0u16; 2 * BANDS];
        let mut fade = [0u16; fd::FADE];
        let mut cv = [0u16; BANDS * CURVE];
        if f.words(c.bands, &mut bands).is_some()
            && f.words(c.fade, &mut fade).is_some()
            && f.words(c.curves[layout::curve_set(self.profile)], &mut cv).is_some()
        {
            self.fd.t.bands = bands.map(|x| x as i16);
            self.fd.t.fade = fade.map(|x| x as i16);
            for (b, cur) in self.fd.t.curves.iter_mut().enumerate() {
                *cur = core::array::from_fn(|i| cv[b * CURVE + i] as i16);
            }
        }
    }

    /// The synthesiser opened (`E9/00`): the frequency-domain block and stage 2 set up, v4's constants read.
    pub fn open<B: McuPeek + ?Sized>(&mut self, bank: Option<&B>) {
        self.open = true;
        self.holding = false;
        let Some(l) = self.layout(bank) else { return };
        let Some(b) = bank else { return };
        let f = Flash(b);
        let mut coefs = [0u16; COEFS];
        if f.ram(l.cinit, l.v4_coefs, &mut coefs).is_some() {
            self.v4.k = v4::V4Consts {
                coefs: coefs.map(|x| x as i16),
                dither: l.v4_dither,
                gain: l.v4_gain,
                halve: l.v4_halve,
            };
        }
        let Some(c) = l.chain else { return };
        self.fd.clear();
        let mut s2 = [0u16; TAPS2];
        let mut win = [0u16; fd::RAMP];
        let mut win2 = [0u16; fd::OVL];
        let mut sin = [0u16; fd::SIN];
        let mut cos = [0u16; fd::COS];
        if f.words(c.s2, &mut s2).is_some()
            && f.words(c.win, &mut win).is_some()
            && f.words(c.win2, &mut win2).is_some()
            && f.ram(l.cinit, c.sin, &mut sin).is_some()
            && f.ram(l.cinit, c.cos, &mut cos).is_some()
        {
            self.s2.c = s2.map(|x| x as i16);
            self.fd.t.win = win.map(|x| x as i16);
            self.fd.t.win2 = win2.map(|x| x as i16);
            self.fd.t.sin = sin.map(|x| x as i16);
            self.fd.t.cos = cos.map(|x| x as i16);
        }
        self.s2.hist = [0; TAPS2 - 1];
        self.drc_tables(bank);
    }

    /// The synthesiser closed (`E9/12`): the profile no longer heard \[S: the flag set again\].
    pub fn close(&mut self) {
        self.open = false;
    }

    /// Stage 1 set up for the mode (`0x866F21`): its table copied, its history cleared.
    fn stage1_setup<B: McuPeek + ?Sized>(&mut self, bank: Option<&B>) {
        self.s1_pending = false;
        self.s1_mode = self.mode;
        self.s1.hist = [0; TAPS1 - 1];
        let Some(l) = self.layout(bank) else { return };
        let (Some(c), Some(b)) = (l.chain, bank) else { return };
        let f = Flash(b);
        let mut p = [0u16; 2];
        let mut t = [0u16; WORDS1];
        if f.ram(l.cinit, c.s1_ptrs + 2 * u32::from(self.sel), &mut p).is_some()
            && f.words(u32::from(p[0]) << 16 | u32::from(p[1]), &mut t).is_some()
        {
            self.s1.c = core::array::from_fn(|i| t[i] as i16);
            self.s1.shift = 15u16.wrapping_sub(t[TAPS1]) as u8;
        }
    }

    /// The song loaded (`E9/04`): stage 1 set up, the held slice dropped. v4's path is not touched: the DSP sets its
    /// interpolator up once, with the audio interface (`0x862828`..`0x862842` on 04.08: the descriptor at `0xEF`, the
    /// music's flags cleared), and a song's load leaves it — its history, its index, its buffer and the dither's sign
    /// carry from one song to the next **\[C\]** (the index at 24, not 0, at 04.08's Gallery tone's first read; 03.10's
    /// start-up tune's last samples heard in the Gallery tone's first frames).
    pub fn load<B: McuPeek + ?Sized>(&mut self, bank: Option<&B>) {
        self.holding = false;
        if self.layout(bank).is_some_and(|l| l.chain.is_some()) {
            self.stage1_setup(bank);
        }
    }

    /// The audio server's stages on a slice (family A), in place.
    fn stages<B: McuPeek + ?Sized>(&mut self, bank: Option<&B>, x: &mut [i16; SLICE]) {
        if self.s1_pending {
            self.stage1_setup(bank);
        }
        if self.settings[1] & 0x0100 != 0 {
            self.s1.run(x);
        }
        if self.settings[0] & 0x8000 != 0 {
            self.fd.run(x);
            self.s2.run(x);
        }
    }

    /// A slice the synthesiser rendered: what the mixer hears of it — on family A the slice held back before it,
    /// through the audio server's stages; then v4 (`tone`: a tone sounds). `None` when nothing is ready (family A's
    /// first slice). Without a layout the slice as it is.
    pub fn slice<B: McuPeek + ?Sized>(&mut self, bank: Option<&B>, x: &[i16], tone: bool) -> Option<Out> {
        let Some(l) = self.layout(bank) else {
            let mut pcm = [0i16; SLICE];
            let n = x.len().min(SLICE);
            pcm[..n].copy_from_slice(&x[..n]);
            return Some(Out {
                pcm,
                late: false,
                #[cfg(feature = "trial")]
                slice: pcm,
                #[cfg(feature = "trial")]
                words: [0; WORDS],
            });
        };
        let mut cur = [0i16; SLICE];
        let n = x.len().min(SLICE);
        cur[..n].copy_from_slice(&x[..n]);
        let (mut w, late) = if l.chain.is_some() {
            let prev = self.holding.then_some(self.held);
            self.held = cur;
            self.holding = true;
            (prev?, true)
        } else {
            (cur, false)
        };
        if late {
            self.stages(bank, &mut w);
        }
        Some(self.v4_out(w, tone, late))
    }

    /// The slice held back at a song's end or stop (family A), through the stages and v4.
    pub fn flush<B: McuPeek + ?Sized>(&mut self, bank: Option<&B>, tone: bool) -> Option<Out> {
        if !self.holding {
            return None;
        }
        self.holding = false;
        let mut w = self.held;
        self.stages(bank, &mut w);
        Some(self.v4_out(w, tone, true))
    }

    /// The words `w` through v4 (`tone`: a tone sounds): what the mixer hears of them; v4's earpiece words kept for the
    /// tap in a build with the feature `trial`.
    fn v4_out(&mut self, w: [i16; SLICE], tone: bool, late: bool) -> Out {
        let mut pcm = [0i16; SLICE];
        #[cfg(feature = "trial")]
        {
            let mut words = [0i16; WORDS];
            self.v4.run(&w, tone, &mut pcm, Some(&mut words));
            Out {
                pcm,
                late,
                slice: w,
                words,
            }
        }
        #[cfg(not(feature = "trial"))]
        {
            self.v4.run(&w, tone, &mut pcm, None);
            Out { pcm, late }
        }
    }

    /// A trial's record of a slice that sounds from `at` (when the tap is on; the feature `trial`).
    #[cfg(feature = "trial")]
    pub fn record(&mut self, at: u64, o: &Out) {
        if let Some(v) = self.tap.0.as_mut() {
            v.push(Tapped {
                at,
                slice: o.slice,
                words: o.words,
                pcm: o.pcm,
            });
        }
    }

    /// The state, inside the DSP's section.
    pub fn visit_state(&mut self, v: &mut dyn Visitor) {
        v.field("au->layout");
        v.u8(&mut self.layout);
        v.field("au->mode");
        v.u16(&mut self.mode);
        v.field("au->sel");
        v.u16(&mut self.sel);
        v.field("au->settings");
        v.u16s(&mut self.settings);
        v.field("au->s1_mode");
        v.u16(&mut self.s1_mode);
        v.field("au->s1_pending");
        v.bool(&mut self.s1_pending);
        v.field("au->profile");
        v.u16(&mut self.profile);
        v.field("au->open");
        v.bool(&mut self.open);
        v.field("s1->c");
        v.i16s(&mut self.s1.c);
        v.field("s1->hist");
        v.i16s(&mut self.s1.hist);
        v.field("s1->shift");
        v.u8(&mut self.s1.shift);
        v.field("fd->hist");
        v.i16s(&mut self.fd.hist);
        v.field("fd->ovl");
        v.i16s(&mut self.fd.ovl);
        v.field("fd->smooth");
        for s in &mut self.fd.smooth {
            v.i32(s);
        }
        let t = &mut self.fd.t;
        v.field("fd->win");
        v.i16s(&mut t.win);
        v.field("fd->win2");
        v.i16s(&mut t.win2);
        v.field("fd->sin");
        v.i16s(&mut t.sin);
        v.field("fd->cos");
        v.i16s(&mut t.cos);
        v.field("fd->bands");
        v.i16s(&mut t.bands);
        v.field("fd->fade");
        v.i16s(&mut t.fade);
        v.field("fd->curves");
        for c in &mut t.curves {
            v.i16s(c);
        }
        v.field("s2->c");
        v.i16s(&mut self.s2.c);
        v.field("s2->hist");
        v.i16s(&mut self.s2.hist);
        v.field("au->held");
        v.i16s(&mut self.held);
        v.field("au->holding");
        v.bool(&mut self.holding);
        let a = &mut self.v4;
        v.field("v4->hist");
        v.i16s(&mut a.hist);
        v.field("v4->w");
        v.u8(&mut a.w);
        v.field("v4->buf");
        v.i16s(&mut a.buf);
        v.field("v4->plus");
        v.bool(&mut a.plus);
        v.field("v4->prev");
        v.i16s(&mut a.prev);
        v.field("v4->coefs");
        v.i16s(&mut a.k.coefs);
        v.field("v4->dither");
        v.i16(&mut a.k.dither);
        v.field("v4->gain");
        v.i16(&mut a.k.gain);
        v.field("v4->halve");
        v.bool(&mut a.k.halve);
    }
}
