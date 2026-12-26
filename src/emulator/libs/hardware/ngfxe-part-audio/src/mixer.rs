// SPDX-License-Identifier: MPL-2.0

//! The mixer: one mono stream that every sound source of the machine feeds, sample for sample.
//!
//! A producer takes a source once, then posts what it plays: a tone on one of its [`AUDIO_VOICES`] voices from a tick
//! until an `off`, or a PCM clip at any rate, resampled by linear interpolation. A change is heard from the first
//! sample at or after its time, and every level change ramps over [`AUDIO_RAMP`] samples so nothing clicks. An event
//! earlier than what is already rendered is applied at once and counted as late. Pending changes are kept in
//! `(sample, seq)` order, `seq` being the call order, so the call order is state
//! (`docs/architecture/machine.md#ports`). A producer that posts ahead of the machine stops with [`Audio::silence`],
//! which withdraws what it posted for later.
//!
//! A pulse can also be heard through a small sounder, a phone's buzzer ([`Wave::Sounder`], [`Audio::set_sounder`]): the
//! sum of its overtones below half the rate, each at the strength the sounder gives it back. How strong each is follows
//! from the note alone, so a sounder has no memory, and its response is the host's, not state.
//!
//! Phases are `u32` turns (2³² = one period), the sine a quarter-wave table read with linear interpolation, pulses
//! box-filtered, amplitudes Q15 and sums `i32`. Divisions truncate toward zero, shifts are arithmetic, and `u64` time
//! products wrap at 2^64. Nothing on the per-sample path allocates or dispatches through `dyn`: the sink is a generic
//! closure, the events and clips live in vectors sized once, and the only allocation is a clip's samples, made when it
//! is queued.

use alloc::vec::Vec;
use core::fmt;

use ngfxe_emu_core::{Fidelity, ResultCode, Rung};
use ngfxe_emu_state::{Visit, Visitor};

/// Samples per second of the stream.
pub const AUDIO_RATE: u32 = 16_000;
/// Sources a mixer holds.
pub const AUDIO_SOURCES: usize = 8;
/// Voices per source.
pub const AUDIO_VOICES: usize = 16;
/// Pending tone changes per source.
pub const AUDIO_EVENTS: usize = 512;
/// Pending PCM clips per source.
pub const AUDIO_CLIPS: usize = 64;
/// Samples a level change takes, 2 ms.
pub const AUDIO_RAMP: u32 = 32;
/// Samples handed to the sink at once.
pub const AUDIO_BLOCK: usize = 512;
/// The `audio` section's version.
pub const STATE_VERSION: u32 = 1;
/// A source's gain that leaves its sound as it comes, Q16 ([`Audio::set_gain`]).
pub const GAIN_UNITY: u32 = 1 << 16;
/// The mixer's section leaf (`audio` on the UPP node, a flat name its format keeps).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("audio", STATE_VERSION);

/// Overtones of a note a sounder plays at most: every one below half the rate, from 125 Hz up.
const PARTIALS: u32 = 64;

/// `d` dB down as an amplitude in Q15, `2¹⁵ · 10^(−d/20)`, `d = 0..=60`.
#[rustfmt::skip]
const DOWN_DB: [u16; 61] = [
    32768, 29205, 26029, 23198, 20675, 18427, 16423, 14637, 13045, 11627, 10362,  9235,
     8231,  7336,  6538,  5827,  5193,  4629,  4125,  3677,  3277,  2920,  2603,  2320,
     2068,  1843,  1642,  1464,  1305,  1163,  1036,   924,   823,   734,   654,   583,
      519,   463,   413,   368,   328,   292,   260,   232,   207,   184,   164,   146,
      130,   116,   104,    92,    82,    73,    65,    58,    52,    46,    41,    37,
       33,
];

/// The longest clip a snapshot may carry (the load's bound).
const CLIP_MAX: u64 = 64 * 1024 * 1024;

/// `sin(π/2 · i / 256)` in Q15, `i = 0..=256`: a quarter wave, read with linear interpolation.
#[rustfmt::skip]
const QUARTER_SINE: [i16; 257] = [
        0,   201,   402,   603,   804,  1005,  1206,  1407,  1608,  1809,  2009,  2210,
     2410,  2611,  2811,  3012,  3212,  3412,  3612,  3811,  4011,  4210,  4410,  4609,
     4808,  5007,  5205,  5404,  5602,  5800,  5998,  6195,  6393,  6590,  6786,  6983,
     7179,  7375,  7571,  7767,  7962,  8157,  8351,  8545,  8739,  8933,  9126,  9319,
     9512,  9704,  9896, 10087, 10278, 10469, 10659, 10849, 11039, 11228, 11417, 11605,
    11793, 11980, 12167, 12353, 12539, 12725, 12910, 13094, 13279, 13462, 13645, 13828,
    14010, 14191, 14372, 14553, 14732, 14912, 15090, 15269, 15446, 15623, 15800, 15976,
    16151, 16325, 16499, 16673, 16846, 17018, 17189, 17360, 17530, 17700, 17869, 18037,
    18204, 18371, 18537, 18703, 18868, 19032, 19195, 19357, 19519, 19680, 19841, 20000,
    20159, 20317, 20475, 20631, 20787, 20942, 21096, 21250, 21403, 21554, 21705, 21856,
    22005, 22154, 22301, 22448, 22594, 22739, 22884, 23027, 23170, 23311, 23452, 23592,
    23731, 23870, 24007, 24143, 24279, 24413, 24547, 24680, 24811, 24942, 25072, 25201,
    25329, 25456, 25582, 25708, 25832, 25955, 26077, 26198, 26319, 26438, 26556, 26674,
    26790, 26905, 27019, 27133, 27245, 27356, 27466, 27575, 27683, 27790, 27896, 28001,
    28105, 28208, 28310, 28411, 28510, 28609, 28706, 28803, 28898, 28992, 29085, 29177,
    29268, 29358, 29447, 29534, 29621, 29706, 29791, 29874, 29956, 30037, 30117, 30195,
    30273, 30349, 30424, 30498, 30571, 30643, 30714, 30783, 30852, 30919, 30985, 31050,
    31113, 31176, 31237, 31297, 31356, 31414, 31470, 31526, 31580, 31633, 31685, 31736,
    31785, 31833, 31880, 31926, 31971, 32014, 32057, 32098, 32137, 32176, 32213, 32250,
    32285, 32318, 32351, 32382, 32412, 32441, 32469, 32495, 32521, 32545, 32567, 32589,
    32609, 32628, 32646, 32663, 32678, 32692, 32705, 32717, 32728, 32737, 32745, 32752,
    32757, 32761, 32765, 32766, 32767,
];

/// A tone component's shape; a [`Tone`] stores it as a `u8`, and any value past these plays the sine.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum Wave {
    /// A sine.
    Sine = 0,
    /// A pulse at half duty.
    Square = 1,
    /// High for `duty / 256` of the period, its mean taken out, as a coil passes it: peak to peak twice the level, and
    /// silence at a duty of 0.
    Pulse = 2,
    /// A triangle.
    Triangle = 3,
    /// A sawtooth.
    Saw = 4,
    /// A [`Wave::Pulse`] as the mixer's sounder gives it back ([`Audio::set_sounder`]); silence without a sounder.
    Sounder = 5,
}

/// A tone: one or two components summed (a DTMF digit is two), each a periodic wave at its frequency and at the
/// same peak level.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Tone {
    /// Milli-hertz; 0: no such component.
    pub freq_mhz: [u32; 2],
    /// The peak amplitude of each component, Q15 (32767 is full scale).
    pub level: u16,
    /// A [`Wave`], as a `u8`.
    pub wave: u8,
    /// For [`Wave::Pulse`] and [`Wave::Sounder`]: the high part, in units of 1/256.
    pub duty: u8,
}

impl Tone {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("t->freq_mhz");
        v.u32s(&mut self.freq_mhz);
        v.field("t->level");
        v.u16(&mut self.level);
        v.field("t->wave");
        v.u8(&mut self.wave);
        v.field("t->duty");
        v.u8(&mut self.duty);
    }
}

/// One voice mid-note.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
struct Voice {
    tone: Tone,
    phase: [u32; 2],
    inc: [u32; 2],
    /// The current amplitude, Q15, ramping to `target`.
    amp: i32,
    target: i32,
    /// Per sample, toward `target`.
    step: i32,
}

/// A pending tone change.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
struct Event {
    /// The first sample it applies to.
    sample: u64,
    /// Ties break by the order of the calls.
    seq: u32,
    voice: u8,
    off: bool,
    tone: Tone,
}

/// A queued PCM clip: the mixer's own copy of the samples.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct Clip {
    /// The stream sample its first sample falls on.
    start: u64,
    rate: u32,
    pcm: Vec<i16>,
}

/// A producer's source.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct Source {
    name: [u8; 16],
    voice: [Voice; AUDIO_VOICES],
    /// Sorted by `(sample, seq)`; at most [`AUDIO_EVENTS`] (the capacity is reserved once).
    ev: Vec<Event>,
    /// At most [`AUDIO_CLIPS`] (the capacity is reserved once).
    clip: Vec<Clip>,
    n_tones: u64,
    n_offs: u64,
    n_clips: u64,
    n_late: u64,
    n_dropped: u64,
    /// Samples in which this source was audible.
    sounding: u64,
}

/// A source's accounting (what the report prints).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct SourceCounters {
    /// Tones asked for.
    pub n_tones: u64,
    /// Offs asked for.
    pub n_offs: u64,
    /// Clips queued.
    pub n_clips: u64,
    /// Changes that came after their time and were applied at once.
    pub n_late: u64,
    /// Changes and clips a full queue refused.
    pub n_dropped: u64,
    /// Samples in which the source was audible.
    pub sounding: u64,
    /// Tone changes pending.
    pub pending: u32,
    /// Clips queued and not yet played out.
    pub clips: u32,
}

/// A source: its index.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct SourceId(pub u32);

/// A small sounder driven with pulses: its response, and the last note's overtones through it, worked out once a note.
/// Not state: the response is the host's, and the overtones follow from it and the note.
#[derive(Clone, Debug, Default)]
struct Sounder {
    /// `(Hz, amplitude in Q15)`, rising in Hz.
    response: Vec<(u32, i32)>,
    /// The note the overtones are of: its pitch, in mHz, and its pulse's high part.
    note: (u32, u8),
    /// The overtones' amplitudes in Q15, the note's own first (the capacity is reserved once).
    overtones: Vec<i32>,
}

impl Sounder {
    /// The response at `hz`: a straight line between two points, the first's below it, nothing past the last.
    fn at(&self, hz: u32) -> i64 {
        let i = self.response.partition_point(|p| p.0 < hz);
        let Some(&(h1, a1)) = self.response.get(i) else {
            return 0;
        };
        let Some(&(h0, a0)) = i.checked_sub(1).and_then(|i| self.response.get(i)) else {
            return i64::from(a1);
        };
        i64::from(a0) + i64::from(a1 - a0) * i64::from(hz - h0) / i64::from(h1 - h0)
    }

    /// Works out the overtones of a note. Overtone `k` of a pulse between -1 and 1, high for `d` of its period, is
    /// `4/(πk) · sin(πkd)`.
    fn tune(&mut self, freq_mhz: u32, duty: u8) {
        self.note = (freq_mhz, duty);
        self.overtones.clear();
        for k in 1..=PARTIALS {
            let mhz = u64::from(freq_mhz) * u64::from(k);
            if mhz >= u64::from(AUDIO_RATE / 2) * 1000 {
                break;
            }
            let pulse = i64::from(wave_sine((k * u32::from(duty)) << 23)) * 41_722 / 32_768;
            let a = pulse * self.at((mhz / 1000) as u32) / (32_768 * i64::from(k));
            self.overtones.push(a as i32);
        }
    }

    /// Component `c` of `t` at `phase`: the overtones as cosines from the middle of the pulse's high part.
    fn value(&mut self, t: &Tone, c: usize, phase: u32) -> i32 {
        let note = (t.freq_mhz[c], t.duty);
        if note != self.note {
            self.tune(note.0, note.1);
        }
        let from = phase.wrapping_sub(u32::from(t.duty) << 23);
        let (mut at, mut sum) = (0x4000_0000u32, 0i64);
        for &a in &self.overtones {
            at = at.wrapping_add(from);
            sum += i64::from(wave_sine(at)) * i64::from(a);
        }
        (sum >> 15) as i32
    }
}

/// The mixer. Two mixers are equal when their state is; the transient block buffer, the sounder and the sources' gains
/// are not compared.
#[derive(Clone, Debug)]
pub struct Audio {
    /// Guest ticks per second.
    machine_hz: u32,
    /// The next sample to render.
    pos: u64,
    seq: u32,
    src: Vec<Source>,
    /// Transient: the block handed to the sink.
    block: [i16; AUDIO_BLOCK],
    /// Not state: what [`Wave::Sounder`] plays through.
    sounder: Sounder,
    /// Not state: each source's gain, Q16 ([`Audio::set_gain`]).
    gain: [u32; AUDIO_SOURCES],
    /// Samples in which anything was audible.
    sounding: u64,
    /// Samples the sum drove past full scale.
    n_clipped: u64,
    /// The largest |sample| rendered.
    peak: i32,
}

impl PartialEq for Audio {
    fn eq(&self, o: &Audio) -> bool {
        (
            self.machine_hz,
            self.pos,
            self.seq,
            &self.src,
            self.sounding,
            self.n_clipped,
            self.peak,
        ) == (o.machine_hz, o.pos, o.seq, &o.src, o.sounding, o.n_clipped, o.peak)
    }
}

impl Eq for Audio {}

/// Renders a phone's sound to `now` in pairs, the left first: the mean's mixer more and less the half difference's
/// (left less right). With no difference both are the mean, sample for sample.
pub fn render_pairs(mean: &mut Audio, side: &mut Audio, now: u64, mut sink: impl FnMut(&[i16])) {
    let mut apart = Vec::new();
    side.render(now, |b| apart.extend_from_slice(b));
    let mut apart = apart.into_iter();
    let mut pairs = [0i16; 2 * AUDIO_BLOCK];
    mean.render(now, |b| {
        let out = &mut pairs[..2 * b.len()];
        for (lr, &m) in out.chunks_exact_mut(2).zip(b) {
            let s = apart.next().unwrap_or(0);
            lr.copy_from_slice(&[m.saturating_add(s), m.saturating_sub(s)]);
        }
        sink(out);
    });
}

fn wave_sine(phase: u32) -> i32 {
    // quadrant, then 8 bits of table index and 22 bits of interpolation
    let q = phase >> 30;
    let mut x = phase & 0x3FFF_FFFF; // within the quadrant
    if q & 1 != 0 {
        x = 0x4000_0000 - x; // falling quarters
    }
    let idx = (x >> 22) as usize; // 0..=256
    let frac = x & 0x3F_FFFF;
    let mut v = i32::from(QUARTER_SINE[idx]);
    if idx < 256 {
        let d = i64::from(i32::from(QUARTER_SINE[idx + 1]) - i32::from(QUARTER_SINE[idx]));
        v += ((d * i64::from(frac)) >> 22) as i32;
    }
    if q & 2 != 0 { -v } else { v }
}

/// The high time of a pulse of threshold `d` over `[0, x)`, `x < 2^33`: whole periods, then the last one's part.
fn pulse_high(x: u64, d: u32) -> u64 {
    let whole = x >> 32;
    let part = x & 0xFFFF_FFFF;
    whole.wrapping_mul(u64::from(d)) + part.min(u64::from(d))
}

/// A pulse box-filtered over the sample: the fraction of the sample the wave is high, mapped to -32767..=32767. Its
/// mean is [`pulse_mean`].
fn wave_pulse(phase: u32, inc: u32, d: u32) -> i32 {
    if inc == 0 {
        return 0;
    }
    let h = pulse_high(u64::from(phase) + u64::from(inc), d).wrapping_sub(pulse_high(u64::from(phase), d));
    ((h.wrapping_mul(2).cast_signed() - i64::from(inc)) * 32767 / i64::from(inc)) as i32
}

/// [`wave_pulse`]'s mean over a period: 0 at half duty, -32767 at none.
const fn pulse_mean(d: u32) -> i32 {
    ((d as u64 * 65534) >> 32) as i32 - 32767
}

fn wave_value(t: &Tone, phase: u32, inc: u32) -> i32 {
    const SQUARE: u8 = Wave::Square as u8;
    const PULSE: u8 = Wave::Pulse as u8;
    const TRIANGLE: u8 = Wave::Triangle as u8;
    const SAW: u8 = Wave::Saw as u8;
    match t.wave {
        SQUARE => wave_pulse(phase, inc, 0x8000_0000),
        PULSE => {
            let d = u32::from(t.duty) << 24;
            wave_pulse(phase, inc, d) - pulse_mean(d)
        }
        TRIANGLE => {
            let s = (phase >> 16) as i32; // 0..=65535
            if s < 32768 {
                s * 2 - 32767
            } else {
                32767 - (s - 32768) * 2
            }
        }
        SAW => (phase >> 16) as i32 - 32768,
        _ => wave_sine(phase),
    }
}

/// The phase increment per sample for `freq_mhz`: `freq / RATE` turns in 2⁻³², capped below Nyquist.
fn phase_inc(freq_mhz: u32) -> u32 {
    let inc = (u64::from(freq_mhz) << 32) / (u64::from(AUDIO_RATE) * 1000);
    if inc > 0x7FFF_FFFF { 0x7FFF_FFFF } else { inc as u32 }
}

fn apply(v: &mut Voice, e: &Event) {
    if e.off {
        v.target = 0;
    } else {
        v.tone = e.tone;
        v.inc = [phase_inc(e.tone.freq_mhz[0]), phase_inc(e.tone.freq_mhz[1])];
        v.target = if e.tone.level > 32767 {
            32767
        } else {
            i32::from(e.tone.level)
        };
    }
    let d = v.target.wrapping_sub(v.amp);
    v.step = d / AUDIO_RAMP as i32;
    if v.step == 0 && d != 0 {
        v.step = if d > 0 { 1 } else { -1 };
    }
}

impl Source {
    fn new(name: &str) -> Source {
        let mut n = [0u8; 16];
        // at most 15 bytes, the rest NUL; the name stops at its first NUL.
        for (d, &s) in n
            .iter_mut()
            .take(15)
            .zip(name.as_bytes().iter().take_while(|&&b| b != 0))
        {
            *d = s;
        }
        Source {
            name: n,
            voice: [Voice::default(); AUDIO_VOICES],
            ev: Vec::with_capacity(AUDIO_EVENTS),
            clip: Vec::with_capacity(AUDIO_CLIPS),
            n_tones: 0,
            n_offs: 0,
            n_clips: 0,
            n_late: 0,
            n_dropped: 0,
            sounding: 0,
        }
    }

    fn name(&self) -> &[u8] {
        let n = self.name.iter().position(|&b| b == 0).unwrap_or(self.name.len());
        &self.name[..n]
    }

    /// One source's contribution to sample `k`.
    fn sample(&mut self, k: u64, sounder: &mut Sounder, audible: &mut bool) -> i32 {
        const SOUNDER: u8 = Wave::Sounder as u8;
        let mut acc = 0i32;
        for v in &mut self.voice {
            if v.amp == 0 && v.target == 0 {
                continue;
            }
            if v.amp != v.target {
                v.amp = v.amp.wrapping_add(v.step);
                if (v.step > 0 && v.amp > v.target) || (v.step < 0 && v.amp < v.target) {
                    v.amp = v.target;
                }
            }
            let mut w = 0i32;
            for c in 0..2 {
                if v.inc[c] == 0 {
                    continue;
                }
                w = w.wrapping_add(if v.tone.wave == SOUNDER {
                    sounder.value(&v.tone, c, v.phase[c])
                } else {
                    wave_value(&v.tone, v.phase[c], v.inc[c])
                });
                v.phase[c] = v.phase[c].wrapping_add(v.inc[c]);
            }
            if v.amp != 0 {
                *audible = true;
            }
            acc = acc.wrapping_add(((i64::from(w) * i64::from(v.amp)) >> 15) as i32);
        }
        // clips: linear interpolation at (k - start) * rate / RATE; a clip played out is freed
        self.clip.retain(|c| {
            if k < c.start {
                return true;
            }
            let num = (k - c.start).wrapping_mul(u64::from(c.rate));
            let idx = num / u64::from(AUDIO_RATE);
            let frac = ((num % u64::from(AUDIO_RATE)) << 16) / u64::from(AUDIO_RATE);
            if idx >= c.pcm.len() as u64 {
                return false;
            }
            let i = idx as usize;
            let x0 = i32::from(c.pcm[i]);
            let x1 = c.pcm.get(i + 1).map_or(0, |&x| i32::from(x));
            acc = acc.wrapping_add(x0.wrapping_add(((i64::from(x1 - x0) * frac.cast_signed()) >> 16) as i32));
            *audible = true;
            true
        });
        acc
    }
}

impl Audio {
    /// The model's fidelity: L1, its target (an observer, no bus device; every sample exact).
    pub const FIDELITY: Fidelity = Fidelity {
        device: "audio",
        rung: Rung::L1,
        target: Rung::L1,
    };

    /// An empty mixer for a machine whose ticks run at `machine_hz`.
    ///
    /// # Errors
    ///
    /// `ERR_INVAL` for a clock of 0.
    pub fn new(machine_hz: u32) -> Result<Audio, ResultCode> {
        if machine_hz == 0 {
            return Err(ResultCode::ErrInval);
        }
        Ok(Audio {
            machine_hz,
            pos: 0,
            seq: 0,
            src: Vec::with_capacity(AUDIO_SOURCES),
            block: [0; AUDIO_BLOCK],
            sounder: Sounder::default(),
            gain: [GAIN_UNITY; AUDIO_SOURCES],
            sounding: 0,
            n_clipped: 0,
            peak: 0,
        })
    }

    /// An empty mixer beside this one, for half the difference of a phone's two channels ([`render_pairs`]): of the same
    /// clock and sources, and rendered as far.
    #[must_use]
    pub fn beside(&self) -> Audio {
        let mut src = Vec::with_capacity(AUDIO_SOURCES);
        src.extend(self.src.iter().map(|s| Source {
            name: s.name,
            ..Source::new("")
        }));
        Audio {
            machine_hz: self.machine_hz,
            pos: self.pos,
            seq: 0,
            src,
            block: [0; AUDIO_BLOCK],
            sounder: Sounder::default(),
            gain: [GAIN_UNITY; AUDIO_SOURCES],
            sounding: 0,
            n_clipped: 0,
            peak: 0,
        }
    }

    /// The sounder that [`Wave::Sounder`] tones play through, by its response: points of (Hz, dB below its loudest),
    /// rising in Hz, with a straight line of amplitude from each to the next, the first's strength below it and nothing
    /// past the last. Heard from the next sample rendered, in the middle of a note too. Not state: a snapshot neither
    /// holds nor changes it.
    pub fn set_sounder(&mut self, response: impl IntoIterator<Item = (u16, u8)>) {
        let s = &mut self.sounder;
        s.response.clear();
        s.response.extend(response.into_iter().map(|(hz, down)| {
            let a = DOWN_DB.get(usize::from(down)).copied().unwrap_or(0);
            (u32::from(hz), i32::from(a))
        }));
        // no note has a pitch of 0, so the next sample works the sounding note's overtones out again
        s.note = (0, 0);
        s.overtones.clear();
        s.overtones.reserve_exact(PARTIALS as usize);
    }

    /// A source for one producer, named for the report (`dsp`, `buzzer`; at most 15 bytes are kept); `None` when all
    /// [`AUDIO_SOURCES`] are taken.
    pub fn source(&mut self, name: &str) -> Option<SourceId> {
        if self.src.len() >= AUDIO_SOURCES {
            return None;
        }
        self.src.push(Source::new(name));
        Some(SourceId(self.src.len() as u32 - 1))
    }

    /// From the next sample rendered, source `src` is heard at `gain` (Q16, [`GAIN_UNITY`] as it comes), rounded to the
    /// nearest. Its tones and clips are kept as they were asked for, so a tone already sounding follows the gain. Not
    /// state: a snapshot neither holds nor changes it, and its owner sets it again before it renders. An unknown source
    /// is ignored.
    pub fn set_gain(&mut self, src: SourceId, gain: u32) {
        if let Some(g) = self.gain.get_mut(src.0 as usize) {
            *g = gain;
        }
    }

    /// The stream sample a tick falls on: the first whose time is at or after it.
    #[must_use]
    pub fn sample_of(&self, at: u64) -> u64 {
        at.wrapping_mul(u64::from(AUDIO_RATE))
            .wrapping_add(u64::from(self.machine_hz) - 1)
            / u64::from(self.machine_hz)
    }

    fn source_index(&self, src: SourceId) -> Option<usize> {
        let i = src.0 as usize;
        (i < self.src.len()).then_some(i)
    }

    /// Inserts keeping `(sample, seq)` order (producers post in time order, so the scan from the end usually stops at
    /// once).
    fn post(&mut self, si: usize, at: u64, voice: u32, off: bool, t: Option<&Tone>) -> Result<(), ResultCode> {
        let mut sample = self.sample_of(at);
        let pos = self.pos;
        let s = &mut self.src[si];
        if s.ev.len() >= AUDIO_EVENTS {
            s.n_dropped = s.n_dropped.wrapping_add(1);
            return Err(ResultCode::ErrNomem);
        }
        if sample < pos {
            sample = pos;
            s.n_late = s.n_late.wrapping_add(1);
        }
        let e = Event {
            sample,
            seq: self.seq,
            voice: voice as u8,
            off,
            tone: t.copied().unwrap_or_default(),
        };
        self.seq = self.seq.wrapping_add(1);
        let mut i = s.ev.len();
        while i > 0 && s.ev[i - 1].sample > sample {
            i -= 1;
        }
        s.ev.insert(i, e);
        Ok(())
    }

    /// From tick `at`, voice `voice` of source `src` plays `t`, replacing what it played; the phase carries on, so a
    /// change of pitch does not click.
    ///
    /// # Errors
    ///
    /// `ERR_INVAL` for a bad source or voice; `ERR_NOMEM` when the source's event queue is full (counted as
    /// dropped).
    pub fn tone(&mut self, src: SourceId, voice: u32, at: u64, t: &Tone) -> Result<(), ResultCode> {
        let si = self.source_index(src).filter(|_| (voice as usize) < AUDIO_VOICES);
        let Some(si) = si else { return Err(ResultCode::ErrInval) };
        self.src[si].n_tones = self.src[si].n_tones.wrapping_add(1);
        self.post(si, at, voice, false, Some(t))
    }

    /// From tick `at`, the voice falls silent.
    ///
    /// # Errors
    ///
    /// As [`Audio::tone`].
    pub fn off(&mut self, src: SourceId, voice: u32, at: u64) -> Result<(), ResultCode> {
        let si = self.source_index(src).filter(|_| (voice as usize) < AUDIO_VOICES);
        let Some(si) = si else { return Err(ResultCode::ErrInval) };
        self.src[si].n_offs = self.src[si].n_offs.wrapping_add(1);
        self.post(si, at, voice, true, None)
    }

    /// `pcm` (at `rate` Hz) mixed in from tick `at`: copied, resampled to [`AUDIO_RATE`] by linear interpolation;
    /// clips on one source may overlap and add. An empty clip queues nothing.
    ///
    /// # Errors
    ///
    /// `ERR_INVAL` for a bad source or a rate of 0; `ERR_NOMEM` when the source holds [`AUDIO_CLIPS`] (counted as
    /// dropped).
    pub fn pcm(&mut self, src: SourceId, at: u64, rate: u32, pcm: &[i16]) -> Result<(), ResultCode> {
        let Some(si) = self.source_index(src).filter(|_| rate != 0) else {
            return Err(ResultCode::ErrInval);
        };
        if pcm.is_empty() {
            return Ok(());
        }
        let mut start = self.sample_of(at);
        let pos = self.pos;
        let s = &mut self.src[si];
        if s.clip.len() >= AUDIO_CLIPS {
            s.n_dropped = s.n_dropped.wrapping_add(1);
            return Err(ResultCode::ErrNomem);
        }
        if start < pos {
            start = pos;
            s.n_late = s.n_late.wrapping_add(1);
        }
        s.clip.push(Clip {
            start,
            rate,
            pcm: pcm.to_vec(),
        });
        s.n_clips = s.n_clips.wrapping_add(1);
        Ok(())
    }

    /// The next stretch of a sound that comes in at half of [`AUDIO_RATE`], mixed in from tick `at`: `pcm` begins with
    /// the last sample of the stretch before, and each sample after it is heard behind the mean of itself and the one
    /// before. So the stretches join; by [`Audio::pcm`] each would end halfway to silence.
    ///
    /// # Errors
    ///
    /// As [`Audio::pcm`].
    pub fn stream(&mut self, src: SourceId, at: u64, pcm: &[i16]) -> Result<(), ResultCode> {
        let doubled: Vec<i16> = pcm.windows(2).flat_map(|w| [w[0].midpoint(w[1]), w[1]]).collect();
        self.pcm(src, at, AUDIO_RATE, &doubled)
    }

    /// From tick `at`, source `src` falls silent (its producer stopped). Its changes for samples after `at`'s are
    /// withdrawn, so are its clips not yet started by then, and each voice that would still sound at `at` is turned
    /// off there, counted as an off.
    ///
    /// This is for a producer that posts ahead of the machine (the DSP's MIDI synthesiser sends its notes 40 ms
    /// ahead): an [`Audio::off`] at the stop's tick sorts before a change posted earlier for a later tick, so a note
    /// that change starts sounds for good. A change for `at`'s own sample was asked for first and stays, applied
    /// before the voice's off. What was asked for earlier plays out, and so does a clip already started (as in
    /// [`Audio::stop_all`]). With nothing queued past `at`, the offs are exactly those of an `off` at `at` for each
    /// voice sounding then, in voice order.
    ///
    /// # Errors
    ///
    /// `ERR_INVAL` for a bad source; `ERR_NOMEM` when the queue refuses an off (counted as dropped; the other voices
    /// are still turned off).
    pub fn silence(&mut self, src: SourceId, at: u64) -> Result<(), ResultCode> {
        let Some(si) = self.source_index(src) else {
            return Err(ResultCode::ErrInval);
        };
        let sample = self.sample_of(at);
        let s = &mut self.src[si];
        s.ev.retain(|e| e.sample <= sample);
        s.clip.retain(|c| c.start < sample);
        // each voice's level once the changes it keeps are applied: what it would sound at `at`
        let mut sounds = [false; AUDIO_VOICES];
        for (v, vo) in s.voice.iter().enumerate() {
            sounds[v] = vo.target != 0;
        }
        for e in &s.ev {
            sounds[usize::from(e.voice)] = !e.off && e.tone.level != 0;
        }
        let mut r = Ok(());
        for (v, &on) in sounds.iter().enumerate() {
            if on && let Err(e) = self.off(src, v as u32, at) {
                r = r.and(Err(e));
            }
        }
        r
    }

    /// From tick `at`, every voice of every source falls silent and every change and clip not yet due is dropped (the
    /// phone lost its power). The offs are posted uncounted, source by source.
    pub fn stop_all(&mut self, at: u64) {
        let sample = self.sample_of(at);
        for si in 0..self.src.len() {
            let s = &mut self.src[si];
            s.ev.retain(|e| e.sample < sample);
            s.clip.retain(|c| c.start < sample);
            for v in 0..AUDIO_VOICES as u32 {
                let _ = self.post(si, at, v, true, None);
            }
        }
    }

    /// Renders every sample whose time is before `now` and hands them to `sink` in blocks of at most [`AUDIO_BLOCK`].
    pub fn render(&mut self, now: u64, mut sink: impl FnMut(&[i16])) {
        let end = now.wrapping_mul(u64::from(AUDIO_RATE)) / u64::from(self.machine_hz);
        let mut nb = 0usize;
        while self.pos < end {
            let k = self.pos;
            let mut acc = 0i32;
            let mut any = false;
            for (si, s) in self.src.iter_mut().enumerate() {
                let mut e = 0;
                while e < s.ev.len() && s.ev[e].sample <= k {
                    let ev = s.ev[e];
                    apply(&mut s.voice[usize::from(ev.voice)], &ev);
                    e += 1;
                }
                if e != 0 {
                    s.ev.drain(..e);
                }
                let mut audible = false;
                let mut x = s.sample(k, &mut self.sounder, &mut audible);
                let g = self.gain[si];
                if g != GAIN_UNITY {
                    x = ((i64::from(x) * i64::from(g) + 0x8000) >> 16) as i32;
                }
                acc = acc.wrapping_add(x);
                if audible {
                    s.sounding = s.sounding.wrapping_add(1);
                    any = true;
                }
            }
            if any {
                self.sounding = self.sounding.wrapping_add(1);
            }
            if acc > 32767 {
                acc = 32767;
                self.n_clipped = self.n_clipped.wrapping_add(1);
            } else if acc < -32768 {
                acc = -32768;
                self.n_clipped = self.n_clipped.wrapping_add(1);
            }
            let mag = acc.abs();
            if mag > self.peak {
                self.peak = mag;
            }
            self.block[nb] = acc as i16;
            nb += 1;
            self.pos += 1;
            if nb == AUDIO_BLOCK {
                sink(&self.block[..nb]);
                nb = 0;
            }
        }
        if nb != 0 {
            sink(&self.block[..nb]);
        }
    }

    /// Whether anything is audible at the render position, and the loudest sounding voice's first component in mHz
    /// (0 for a clip or silence).
    #[must_use]
    pub fn sounding(&self) -> (bool, u32) {
        let (mut best, mut freq, mut any) = (0i32, 0u32, false);
        for s in &self.src {
            for v in &s.voice {
                let lvl = if v.amp > v.target { v.amp } else { v.target };
                if lvl == 0 || (v.inc[0] == 0 && v.inc[1] == 0) {
                    continue;
                }
                any = true;
                if lvl > best {
                    best = lvl;
                    freq = v.tone.freq_mhz[0];
                }
            }
            if s.clip.iter().any(|c| c.start <= self.pos) {
                any = true;
            }
        }
        (any, freq)
    }

    /// The runner's report: the stream's totals, then one line per source.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut impl fmt::Write) -> fmt::Result {
        let secs = |n: u64| n as f64 / f64::from(AUDIO_RATE);
        writeln!(
            f,
            "audio     {} Hz mono: {:.2} s rendered, sound in {:.2} s, peak {}/32767, {} clipped sample(s)",
            AUDIO_RATE,
            secs(self.pos),
            secs(self.sounding),
            self.peak,
            self.n_clipped
        )?;
        for s in &self.src {
            f.write_str("audio     source ")?;
            let name = s.name();
            for &b in name {
                f.write_char(char::from(b))?;
            }
            for _ in name.len()..8 {
                f.write_char(' ')?;
            }
            writeln!(
                f,
                " tones={} offs={} clips={} sounding {:.2} s  late={} dropped={}",
                s.n_tones,
                s.n_offs,
                s.n_clips,
                secs(s.sounding),
                s.n_late,
                s.n_dropped
            )?;
        }
        Ok(())
    }

    // --- what the tests and the report read -----------------------------------------------------------------------

    /// Guest ticks per second.
    #[must_use]
    pub const fn machine_hz(&self) -> u32 {
        self.machine_hz
    }

    /// The next sample to render.
    #[must_use]
    pub const fn pos(&self) -> u64 {
        self.pos
    }

    /// Samples in which anything was audible.
    #[must_use]
    pub const fn sounding_samples(&self) -> u64 {
        self.sounding
    }

    /// Samples the sum drove past full scale.
    #[must_use]
    pub const fn n_clipped(&self) -> u64 {
        self.n_clipped
    }

    /// The largest |sample| rendered.
    #[must_use]
    pub const fn peak(&self) -> i32 {
        self.peak
    }

    /// A source's accounting.
    #[must_use]
    pub fn source_counters(&self, src: SourceId) -> Option<SourceCounters> {
        self.source_index(src).map(|i| {
            let s = &self.src[i];
            SourceCounters {
                n_tones: s.n_tones,
                n_offs: s.n_offs,
                n_clips: s.n_clips,
                n_late: s.n_late,
                n_dropped: s.n_dropped,
                sounding: s.sounding,
                pending: s.ev.len() as u32,
                clips: s.clip.len() as u32,
            }
        })
    }

    /// The stream sample just past the end of a source's last queued clip; `None` with none queued, or for a bad
    /// source. A producer that streams samples (the FM receiver's station, a call's far end with the stand-in) carries
    /// on from there and keeps no state; its clips join up sample for sample. A clip at `rate` lasts
    /// `ceil(len × AUDIO_RATE / rate)` stream samples.
    #[must_use]
    pub fn clips_end(&self, src: SourceId) -> Option<u64> {
        let s = &self.src[self.source_index(src)?];
        s.clip
            .iter()
            .map(|c| {
                let n = (c.pcm.len() as u64 * u64::from(AUDIO_RATE)).div_ceil(u64::from(c.rate.max(1)));
                c.start + n
            })
            .max()
    }

    /// The first tick whose stream sample is `sample` ([`Audio::sample_of`]'s inverse): where a clip that starts on
    /// that sample is posted.
    #[must_use]
    pub fn tick_of(&self, sample: u64) -> u64 {
        if sample == 0 {
            return 0;
        }
        u64::try_from(u128::from(sample - 1) * u128::from(self.machine_hz) / u128::from(AUDIO_RATE) + 1)
            .unwrap_or(u64::MAX)
    }

    /// A source's last pending change, `(first sample, off, tone)`: what a producer just posted.
    #[must_use]
    pub fn last_pending(&self, src: SourceId) -> Option<(u64, bool, Tone)> {
        let s = &self.src[self.source_index(src)?];
        s.ev.last().map(|e| (e.sample, e.off, e.tone))
    }
}

/// The `audio` section: the clock and the source count as build facts; the render position and `seq`; per source its
/// name as a fact, its sixteen voices mid-note, its pending changes, its queued clips with their samples, and its
/// counters; then the stream's totals. A pending change for a voice past the sixteen is refused (it would index past
/// the voices).
impl Visit for Audio {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("a->machine_hz");
        v.fact(u64::from(self.machine_hz), "the machine clock");
        v.field("a->pos");
        v.u64(&mut self.pos);
        v.field("a->seq");
        v.u32(&mut self.seq);
        v.field("a->nsrc");
        v.fact(self.src.len() as u64, "the number of sound sources");
        for s in &mut self.src {
            if !v.ok() {
                break;
            }
            v.field("src->name");
            v.fact_bytes(&s.name, "a sound source's name");
            for vo in &mut s.voice {
                vo.tone.visit(v);
                v.field("vo->phase");
                v.u32s(&mut vo.phase);
                v.field("vo->inc");
                v.u32s(&mut vo.inc);
                v.field("vo->amp");
                v.i32(&mut vo.amp);
                v.field("vo->target");
                v.i32(&mut vo.target);
                v.field("vo->step");
                v.i32(&mut vo.step);
            }
            let mut nev = s.ev.len() as u32;
            v.field("nev");
            v.u32(&mut nev);
            if v.ok() && nev as usize > AUDIO_EVENTS {
                v.fail(ResultCode::ErrFormat, alloc::format!("{nev} pending tone changes"));
                return;
            }
            if v.loading() && v.ok() {
                s.ev.clear();
                s.ev.resize(nev as usize, Event::default());
            }
            for e in &mut s.ev {
                v.field("e->sample");
                v.u64(&mut e.sample);
                v.field("e->seq");
                v.u32(&mut e.seq);
                v.field("e->voice");
                v.u8(&mut e.voice);
                v.field("e->off");
                v.bool(&mut e.off);
                e.tone.visit(v);
                if v.loading() && v.ok() && usize::from(e.voice) >= AUDIO_VOICES {
                    let why = alloc::format!(
                        "section {}: a pending tone change for voice {} of {AUDIO_VOICES}",
                        v.section(),
                        e.voice
                    );
                    v.fail(ResultCode::ErrFormat, why);
                    s.ev.clear();
                    return;
                }
            }
            let mut nclip = s.clip.len() as u32;
            v.field("nclip");
            v.u32(&mut nclip);
            if v.ok() && nclip as usize > AUDIO_CLIPS {
                v.fail(ResultCode::ErrFormat, alloc::format!("{nclip} queued clips"));
                return;
            }
            if v.loading() {
                // the live clips are freed and the saved ones copied in
                s.clip.clear();
                for _ in 0..nclip {
                    if !v.ok() {
                        break;
                    }
                    let (mut start, mut rate, mut n) = (0u64, 0u32, 0u64);
                    v.field("c->start");
                    v.u64(&mut start);
                    v.field("c->rate");
                    v.u32(&mut rate);
                    v.field("c->n");
                    v.size(&mut n);
                    if !v.ok() {
                        return;
                    }
                    if usize::try_from(n).is_err() {
                        let why = alloc::format!("section {}: a size of {n} does not fit this host", v.section());
                        v.fail(ResultCode::ErrUnsupported, why);
                        return;
                    }
                    if n > CLIP_MAX {
                        v.fail(ResultCode::ErrFormat, alloc::format!("a clip of {n} samples"));
                        return;
                    }
                    let mut pcm = alloc::vec![0i16; n as usize];
                    v.field("c->pcm");
                    v.i16s(&mut pcm);
                    s.clip.push(Clip { start, rate, pcm });
                }
            } else {
                for c in &mut s.clip {
                    v.field("c->start");
                    v.u64(&mut c.start);
                    v.field("c->rate");
                    v.u32(&mut c.rate);
                    let mut n = c.pcm.len() as u64;
                    v.field("c->n");
                    v.size(&mut n);
                    v.field("c->pcm");
                    v.i16s(&mut c.pcm);
                }
            }
            v.field("src->n_tones");
            v.u64(&mut s.n_tones);
            v.field("src->n_offs");
            v.u64(&mut s.n_offs);
            v.field("src->n_clips");
            v.u64(&mut s.n_clips);
            v.field("src->n_late");
            v.u64(&mut s.n_late);
            v.field("src->n_dropped");
            v.u64(&mut s.n_dropped);
            v.field("src->sounding");
            v.u64(&mut s.sounding);
        }
        v.field("a->sounding");
        v.u64(&mut self.sounding);
        v.field("a->n_clipped");
        v.u64(&mut self.n_clipped);
        v.field("a->peak");
        v.i32(&mut self.peak);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_waves_hold_their_values() {
        assert_eq!(wave_sine(0), 0);
        assert_eq!(wave_sine(0x4000_0000), 32767, "the quarter's top");
        assert_eq!(wave_sine(0xC000_0000), -32767);
        assert_eq!(wave_pulse(0, 0x1000_0000, 0x8000_0000), 32767, "wholly high");
        assert_eq!(wave_pulse(0x9000_0000, 0x1000_0000, 0x8000_0000), -32767, "wholly low");
        assert_eq!(wave_pulse(0x7800_0000, 0x1000_0000, 0x8000_0000), 0, "half high");
        // the pulse tone: its mean taken out, a square at half duty, silent at none
        let pulse = |duty| Tone {
            wave: Wave::Pulse as u8,
            duty,
            ..Tone::default()
        };
        assert_eq!(wave_value(&pulse(128), 0, 0x1000_0000), 32767);
        assert_eq!(wave_value(&pulse(128), 0x9000_0000, 0x1000_0000), -32767);
        assert_eq!(wave_value(&pulse(0), 0, 0x1000_0000), 0);
        assert_eq!(
            wave_value(&pulse(64), 0, 0x1000_0000),
            49151,
            "high: a quarter below twice the peak"
        );
        assert_eq!(
            wave_value(&pulse(64), 0x9000_0000, 0x1000_0000),
            -16383,
            "low: a quarter"
        );
        let t = Tone {
            wave: Wave::Triangle as u8,
            ..Tone::default()
        };
        assert_eq!(wave_value(&t, 0, 1), -32767);
        assert_eq!(wave_value(&t, 0x8000_0000, 1), 32767);
        assert_eq!(phase_inc(1_000_000), 268_435_456); // 1 kHz: 1/16 of a turn per sample
        assert_eq!(phase_inc(u32::MAX), 0x7FFF_FFFF, "capped below Nyquist");
    }
}
