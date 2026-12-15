// SPDX-License-Identifier: MPL-2.0

//! The handset's outputs: the UEM's lights, vibra and buzzer as `LIGHTS`, `VIBRA` and `BUZZER` lines, the buzzer also
//! as a mixer voice. Guest-invisible but saved: the `outputs` section, and the buzzer's calls in the mixer's state.
//!
//! [`Outputs::on_uem`] runs after a CBUS write to an output register; `VIBRA` and `BUZZER` print every change.
//! [`Outputs::tick`] runs every 10 ms (item 17) and in the off branch (item 4): it follows the phone's power and prints
//! a light change once it has held 150 ms.
//!
//! The board's lights (`ngfxe_desc::light`) are rows, each with a name, kind, colour and source: a UEM output, a GenIO
//! pin, or a pin gated by an output. A board without its own list has two, display and keypad, on its routing's
//! outputs ([`LightWiring`]). A row's level is worked out again only when an input is written (a UEM output register
//! or a bound GenIO latch), never per step. The levels are not state, so the `outputs` section keeps its layout: they
//! follow from the UEM's registers and the GenIO latches and are worked out again after a load ([`Outputs::loaded`])
//! and the UPP's reset ([`Outputs::resample`]).
//!
//! The UEM drives the buzzer with a pulse at the frequency its pins decode, the inverse of the firmware's encoding
//! `f = cbus × F / (F + 2^21)` \[D\] (`ngfxe-pmic-uem`'s `out`), with duty `BPWMR[5:0] / 128`, so never more than half
//! the period. The NHM-7's five ringing volumes write 1, 2, 3, 5 and 63 for a tune's low notes and 1, 2, 4, 8 and 32 for
//! its high ones \[C:run on 06.20\]. As 128ths each volume is louder than the one before, and the two lists sound alike
//! at each, within 3 dB; as 64ths the loudest volume's low notes would be as quiet as the first's \[D\].
//!
//! A pulse that thin has overtones about as strong as its note up to the highest, which a buzzer doesn't give back. So a
//! board that describes its buzzer ([`BuzzerFacts`]) hears each overtone at the strength the part has there
//! ([`Wave::Sounder`]), in the sound of it the host chose ([`Outputs::set_buzzer_tone`]). On a board that doesn't, the
//! pulse itself is played, with a peak of `0x3000` of full scale at half the period \[S\].

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::surface::{BuzzerTone, LightEdge, LightKind, ReportSection, ReportValue};
use ngfxe_emu_core::{Effects, Stream};
use ngfxe_emu_instruments::probe::fixed;
use ngfxe_emu_state::{Skip, Visit, Visitor};
use ngfxe_ip_upp::pup::Pup;
use ngfxe_part_audio::{Audio, SourceId, Tone, Wave};
use ngfxe_pmic_uem::{Buzzer, Lights, Uem, Vibra, mode};

use crate::board::BuzzerFacts;

/// The `outputs` section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf, in the UPP node's flat format.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("outputs", STATE_VERSION);

/// A light is printed once it has held this long.
const LIGHT_SETTLE_MS: u64 = 150;
/// Light changes kept between drains of [`Outputs::light_edges`]; the oldest are dropped first.
pub const EDGES_KEPT: usize = 1024;
/// The display light's name on a board without its own list (`ngfxe_desc::light::DISPLAY`).
pub const DISPLAY_LIGHT: &str = "display";
/// The keypad light's name there (`ngfxe_desc::light::KEYPAD`).
pub const KEYPAD_LIGHT: &str = "keypad";
/// The loudness in the mix of a buzzer the board doesn't describe \[S\].
const BUZZER_LEVEL: u16 = 0x3000;

/// Which UEM output lights a board's LEDs.
pub mod light {
    /// The display light output.
    pub const DLIGHT: u8 = 0;
    /// The keypad light output.
    pub const KLIGHT: u8 = 1;
    /// A UEMEK's third output, CALLED2.
    pub const CALLED2: u8 = 2;
}

/// The board's LED wiring.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct LightWiring {
    /// The output behind the display LEDs.
    pub display: u8,
    /// The output behind the keypad LEDs.
    pub keypad: u8,
}

/// One light of the board's list, resolved from `ngfxe_desc::light::Light`.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct LightRow {
    /// Its name on the board.
    pub id: &'static str,
    /// What it is for.
    pub kind: LightKind,
    /// Its colour at full level, sRGB; `None`: white.
    pub rgb: Option<[u8; 3]>,
    /// The GenIO pin that switches it; dark while the latch is low.
    pub pin: Option<u8>,
    /// The output ([`light`]) whose level it takes; `None`: full while its pin is high.
    pub output: Option<u8>,
}

impl LightRow {
    /// A light on an output alone.
    #[must_use]
    pub const fn on_output(id: &'static str, kind: LightKind, output: u8) -> LightRow {
        LightRow {
            id,
            kind,
            rgb: None,
            pin: None,
            output: Some(output),
        }
    }
}

/// The binding.
#[derive(Clone, Debug)]
pub struct Outputs {
    buzzer_src: i32,
    cbus_hz: u32,
    machine_hz: u32,
    quiet: bool,
    powered: bool,
    wiring: LightWiring,
    lights: Lights,
    display: u8,
    keypad: u8,
    vibra: Vibra,
    buzzer: Buzzer,
    light_dirty: bool,
    light_step: u64,
    light_due: u64,
    n_light_changes: u64,
    n_vibra_runs: u64,
    n_buzzer_tones: u64,
    lit_since: u64,
    lit_ticks: u64,
    vibra_since: u64,
    vibra_ticks: u64,
    /// How the buzzer's pulse is heard: as it is, or through the board's part. Not state.
    buzzer_wave: Wave,
    /// Its level in the mix. Not state.
    buzzer_level: u16,
    /// The sound of the part that the host chose. Not state.
    buzzer_tone: BuzzerTone,
    /// Not state. Boxed: the node is built on the stack.
    t: Box<LightTable>,
}

/// The board's lights. Not state.
#[derive(Clone, Debug)]
struct LightTable {
    rows: Vec<LightRow>,
    /// Whether the rows are the board's own list (else its routing's two).
    own: bool,
    /// Each row's level, percent.
    levels: Vec<u8>,
    /// The GenIO pins a row is bound to, a bit a pin.
    bound: u64,
    /// Their latches, a bit a pin.
    pins: u64,
    /// Whether a row follows CALLED2 (the `LIGHTS` line names its level).
    shows_called2: bool,
    /// The rows' changes since the last drain, oldest first.
    edges: VecDeque<LightEdge>,
}

impl Outputs {
    /// A binding on the mixer's `"buzzer"` source. Never inlined: the node's build is already a deep frame
    /// (`clippy::large_stack_frames`).
    #[inline(never)]
    pub fn new(audio: Option<&mut Audio>, wiring: LightWiring, cbus_hz: u32, machine_hz: u32, quiet: bool) -> Outputs {
        let buzzer_src = audio
            .and_then(|a| a.source("buzzer"))
            .map_or(-1, |s| i32::try_from(s.0).unwrap_or(-1));
        Outputs {
            buzzer_src,
            cbus_hz,
            machine_hz: if machine_hz == 0 { 1 } else { machine_hz },
            quiet,
            powered: true,
            wiring,
            lights: Lights::default(),
            display: 0,
            keypad: 0,
            vibra: Vibra::default(),
            buzzer: Buzzer::default(),
            light_dirty: false,
            light_step: 0,
            light_due: 0,
            n_light_changes: 0,
            n_vibra_runs: 0,
            n_buzzer_tones: 0,
            lit_since: 0,
            lit_ticks: 0,
            vibra_since: 0,
            vibra_ticks: 0,
            buzzer_wave: Wave::Pulse,
            buzzer_level: BUZZER_LEVEL,
            buzzer_tone: BuzzerTone::default(),
            t: Box::new(LightTable {
                rows: Vec::from([
                    LightRow::on_output(DISPLAY_LIGHT, LightKind::Display, wiring.display),
                    LightRow::on_output(KEYPAD_LIGHT, LightKind::Keypad, wiring.keypad),
                ]),
                own: false,
                levels: Vec::from([0, 0]),
                bound: 0,
                pins: 0,
                shows_called2: false,
                edges: VecDeque::new(),
            }),
        }
    }

    /// [`Outputs::set_lights_list`] on a binding by value (unit tests).
    #[cfg(test)]
    fn with_lights(mut self, rows: Vec<LightRow>) -> Outputs {
        self.set_lights_list(rows);
        self
    }

    /// Puts the board's own list of lights in place of its routing's two. `o->display` and `o->keypad` then take the
    /// first row of each kind, or 0. In place and never inlined: the node's build holds one binding on its stack.
    #[inline(never)]
    pub fn set_lights_list(&mut self, rows: Vec<LightRow>) {
        self.t.bound = rows
            .iter()
            .filter_map(|r| r.pin)
            .filter(|p| *p < 64)
            .fold(0, |m, p| m | (1u64 << p));
        self.t.shows_called2 = rows.iter().any(|r| r.output == Some(light::CALLED2));
        self.t.levels = alloc::vec![0; rows.len()];
        self.t.rows = rows;
        self.t.own = true;
    }

    /// The buzzer is heard through the board's part `b` from here on, in its default sound.
    #[inline(never)]
    pub fn set_buzzer_part(&mut self, b: &BuzzerFacts, audio: &mut Audio) {
        self.buzzer_wave = Wave::Sounder;
        self.buzzer_level = b.level;
        self.set_buzzer_tone(b, BuzzerTone::default(), audio);
    }

    /// Plays the board's buzzer `b` as `tone` says, in the middle of a note too.
    pub fn set_buzzer_tone(&mut self, b: &BuzzerFacts, tone: BuzzerTone, audio: &mut Audio) {
        self.buzzer_tone = tone;
        audio.set_sounder(b.response(tone));
    }

    /// The sound of the board's buzzer that is playing.
    #[must_use]
    pub const fn buzzer_tone(&self) -> BuzzerTone {
        self.buzzer_tone
    }

    /// A row's level for the drivers `l`, the bound latches and the power `on`.
    fn level_of(&self, r: &LightRow, l: &Lights, on: bool) -> u8 {
        if !on {
            return 0;
        }
        if let Some(p) = r.pin
            && (self.t.pins >> p) & 1 == 0
        {
            return 0;
        }
        r.output.map_or(100, |o| Self::led_level(l, o))
    }

    fn led_level(l: &Lights, src: u8) -> u8 {
        match src {
            light::KLIGHT => l.klight,
            light::CALLED2 => l.called2,
            _ => l.dlight,
        }
    }

    /// A change is one of DLIGHT, KLIGHT or a row's level; CALLED2 counts only where a row follows it. CALLED2 is in no
    /// section: [`Outputs::loaded`] reads it from the UEM. `on`: the outputs have power.
    fn set_lights(&mut self, now: u64, steps: u64, nl: &Lights, on: bool) {
        let mut moved = nl.dlight != self.lights.dlight || nl.klight != self.lights.klight;
        for (i, r) in self.t.rows.iter().enumerate() {
            moved |= self.level_of(r, nl, on) != self.t.levels[i];
        }
        if !moved {
            self.lights.driver = nl.driver;
            self.lights.called2 = nl.called2;
            return;
        }
        for i in 0..self.t.rows.len() {
            let level = self.level_of(&self.t.rows[i], nl, on);
            if level != self.t.levels[i] {
                self.t.levels[i] = level;
                if self.t.edges.len() >= EDGES_KEPT {
                    self.t.edges.pop_front();
                }
                self.t.edges.push_back(LightEdge {
                    step: steps,
                    light: self.t.rows[i].id,
                    level,
                });
            }
        }
        let display = self.first_of(LightKind::Display);
        let (was, is) = (self.display != 0, display != 0);
        if was && !is {
            self.lit_ticks = self.lit_ticks.wrapping_add(now.wrapping_sub(self.lit_since));
        }
        if !was && is {
            self.lit_since = now;
        }
        self.lights = *nl;
        self.display = display;
        self.keypad = self.first_of(LightKind::Keypad);
        self.n_light_changes += 1;
        self.light_dirty = true;
        self.light_step = steps;
        self.light_due = now.wrapping_add(u64::from(self.machine_hz) / 1000 * LIGHT_SETTLE_MS);
    }

    /// The level of the first row of `kind`, 0 where there is none.
    fn first_of(&self, kind: LightKind) -> u8 {
        self.t
            .rows
            .iter()
            .position(|r| r.kind == kind)
            .map_or(0, |i| self.t.levels[i])
    }

    fn set_vibra(&mut self, now: u64, steps: u64, nv: &Vibra, fx: &mut Effects) {
        if nv.on == self.vibra.on && (!nv.on || nv.level == self.vibra.level) {
            self.vibra.raw = nv.raw;
            return;
        }
        if self.vibra.on && !nv.on {
            self.vibra_ticks = self.vibra_ticks.wrapping_add(now.wrapping_sub(self.vibra_since));
        }
        if !self.vibra.on && nv.on {
            self.vibra_since = now;
            self.n_vibra_runs += 1;
        }
        self.vibra = *nv;
        if self.quiet {
            return;
        }
        if nv.on {
            fx.print(
                Stream::Stdout,
                format_args!("VIBRA    step {steps}  on, level {}", nv.level),
            );
        } else {
            fx.print(Stream::Stdout, format_args!("VIBRA    step {steps}  off"));
        }
    }

    fn set_buzzer(&mut self, now: u64, steps: u64, nb: &Buzzer, audio: Option<&mut Audio>, fx: &mut Effects) {
        if nb.on == self.buzzer.on && (!nb.on || (nb.freq_mhz == self.buzzer.freq_mhz && nb.pwm == self.buzzer.pwm)) {
            self.buzzer.word = nb.word;
            return;
        }
        self.buzzer = *nb;
        if let (Some(a), Ok(src)) = (audio, u32::try_from(self.buzzer_src)) {
            if nb.on {
                let t = Tone {
                    freq_mhz: [nb.freq_mhz, 0],
                    level: self.buzzer_level,
                    wave: self.buzzer_wave as u8,
                    duty: nb.pwm.wrapping_mul(2), // 0..63 of 128 -> a duty in 1/256 steps
                };
                let _ = a.tone(SourceId(src), 0, now, &t);
            } else {
                let _ = a.off(SourceId(src), 0, now);
            }
        }
        if nb.on {
            self.n_buzzer_tones += 1;
        }
        if self.quiet {
            return;
        }
        if nb.on {
            fx.print(
                Stream::Stdout,
                format_args!(
                    "BUZZER   step {steps}  {}.{} Hz, pwm {}/63",
                    nb.freq_mhz / 1000,
                    nb.freq_mhz % 1000 / 100,
                    nb.pwm
                ),
            );
        } else {
            fx.print(Stream::Stdout, format_args!("BUZZER   step {steps}  off"));
        }
    }

    /// The `LIGHTS` line of the waiting change. With the board's own list it adds CALLED2's level where a row follows
    /// it, and each other lit light.
    fn lights_line(&self) -> String {
        let mut l = format!(
            "LIGHTS   step {}  display {}%  keypad {}%  (DLIGHT {}%, KLIGHT {}%",
            self.light_step, self.display, self.keypad, self.lights.dlight, self.lights.klight
        );
        if self.t.shows_called2 {
            l.push_str(&format!(", CALLED2 {}%", self.lights.called2));
        }
        l.push(')');
        if self.t.own {
            let mut first = true;
            for (r, level) in self.t.rows.iter().zip(&self.t.levels) {
                if *level == 0 || matches!(r.kind, LightKind::Display | LightKind::Keypad) {
                    continue;
                }
                l.push_str(if first { "  " } else { ", " });
                l.push_str(&format!("{} {level}%", r.id));
                first = false;
            }
        }
        l
    }

    /// Marks the change printed and returns its line (none under `--quiet`).
    fn print_lights(&mut self) -> Option<String> {
        self.light_dirty = false;
        (!self.quiet).then(|| self.lights_line())
    }

    /// The UEM's `on_output`: a register behind an output was written.
    pub fn on_uem(&mut self, uem: &Uem, now: u64, steps: u64, audio: Option<&mut Audio>, fx: &mut Effects) {
        if !self.powered {
            return;
        }
        let (l, v, b) = (uem.lights(), uem.vibra(), uem.buzzer(self.cbus_hz));
        self.set_lights(now, steps, &l, true);
        self.set_vibra(now, steps, &v, fx);
        self.set_buzzer(now, steps, &b, audio, fx);
    }

    /// The mixer source the FM receiver plays on (the buzzer's); `None` while the phone is off or with no source.
    #[must_use]
    pub fn fm_source(&self) -> Option<SourceId> {
        if !self.powered {
            return None;
        }
        u32::try_from(self.buzzer_src).ok().map(SourceId)
    }

    /// The runner's cadence: follow the phone's power, print a light that has settled.
    pub fn tick(&mut self, uem: &Uem, now: u64, steps: u64, mut audio: Option<&mut Audio>, fx: &mut Effects) {
        let on = uem.power_mode() == mode::PWR_ON;
        if on != self.powered {
            if !on {
                // no power: every output off
                self.set_lights(now, steps, &Lights::default(), false);
                self.set_vibra(now, steps, &Vibra::default(), fx);
                self.set_buzzer(now, steps, &Buzzer::default(), audio.as_deref_mut(), fx);
                if let Some(a) = audio {
                    a.stop_all(now);
                }
            }
            self.powered = on;
            if on && self.t.own {
                // power back: CALLED2 from the UEM (dropped at power-off) and the pins' latches light the rows again
                let nl = Lights {
                    called2: uem.lights().called2,
                    ..self.lights
                };
                self.set_lights(now, steps, &nl, true);
            }
        }
        if self.light_dirty
            && now >= self.light_due
            && let Some(l) = self.print_lights()
        {
            fx.print(Stream::Stdout, format_args!("{l}"));
        }
    }

    /// GenIO `pin`'s latch changed to `level` at `now` (`crate::ports::PupPeers`); rows bound to it are worked out
    /// again. On the UPP node a tick is a step (`ngfxe_ip_upp::clock`), so `now` is the change's step.
    pub fn on_pin(&mut self, pin: u32, level: bool, uem: &Uem, now: u64) {
        if pin >= 64 || (self.t.bound >> pin) & 1 == 0 {
            return;
        }
        let m = 1u64 << pin;
        self.t.pins = if level { self.t.pins | m } else { self.t.pins & !m };
        if self.powered {
            self.set_lights(now, now, &uem.lights(), true);
        }
    }

    /// After the UPP's reset, which fires no observer: reads the bound latches and works the rows out again at `now`.
    pub fn resample(&mut self, pup: &Pup, uem: &Uem, now: u64) {
        if self.t.bound == 0 {
            return;
        }
        self.t.pins = Self::latches(self.t.bound, pup);
        if self.powered {
            self.set_lights(now, now, &uem.lights(), true);
        }
    }

    /// After a load: works out the bound latches, CALLED2 (from the UEM while powered) and each row's level again;
    /// counts, prints and keeps nothing.
    pub fn loaded(&mut self, pup: &Pup, uem: &Uem) {
        self.t.pins = Self::latches(self.t.bound, pup);
        self.lights.called2 = if self.powered { uem.lights().called2 } else { 0 };
        let (l, on) = (self.lights, self.powered);
        let levels: Vec<u8> = self.t.rows.iter().map(|r| self.level_of(r, &l, on)).collect();
        self.t.levels = levels;
        self.t.edges.clear();
    }

    fn latches(bound: u64, pup: &Pup) -> u64 {
        (0..64u32)
            .filter(|p| (bound >> p) & 1 != 0 && pup.out(*p))
            .fold(0, |m, p| m | (1u64 << p))
    }

    /// Each of the board's lights with its level, in the list's order.
    pub fn lights(&self) -> impl Iterator<Item = (&LightRow, u8)> + '_ {
        self.t.rows.iter().zip(self.t.levels.iter().copied())
    }

    /// Drains the rows' changes since the last drain onto `out`, oldest first.
    pub fn light_edges(&mut self, out: &mut Vec<LightEdge>) {
        out.extend(self.t.edges.drain(..));
    }

    /// The end-of-run report at `now`, including a light change still settling. Called after the last tick and render,
    /// not under `--quiet`.
    pub fn report(&mut self, now: u64) -> OutputsReport {
        let pending_lights = if self.light_dirty { self.print_lights() } else { None };
        let mut lit = self.lit_ticks;
        let mut vib = self.vibra_ticks;
        if self.display != 0 {
            lit = lit.wrapping_add(now.wrapping_sub(self.lit_since));
        }
        if self.vibra.on {
            vib = vib.wrapping_add(now.wrapping_sub(self.vibra_since));
        }
        OutputsReport {
            pending_lights,
            lit_ticks: lit,
            now,
            machine_hz: self.machine_hz,
            light_changes: self.n_light_changes,
            vibra_runs: self.n_vibra_runs,
            vibra_ticks: vib,
            buzzer_tones: self.n_buzzer_tones,
        }
    }

    /// What a window's status strip shows; the sound's frequency is the loudest voice's first, rounded to hertz.
    #[must_use]
    pub fn status(&self, audio: &Audio) -> OutputsStatus {
        let (sound, mhz) = audio.sounding();
        OutputsStatus {
            powered: self.powered,
            display_light: self.display,
            keypad_light: self.keypad,
            vibra: self.vibra.on,
            vibra_level: self.vibra.level,
            sound,
            sound_hz: mhz.wrapping_add(500) / 1000,
        }
    }

    /// The outputs as last decoded (unit tests).
    #[cfg(test)]
    fn state(&self) -> (Lights, u8, u8, Vibra, Buzzer) {
        (self.lights, self.display, self.keypad, self.vibra, self.buzzer)
    }

    /// Light changes, vibra runs and buzzer tones so far (unit tests).
    #[cfg(test)]
    fn counts(&self) -> (u64, u64, u64) {
        (self.n_light_changes, self.n_vibra_runs, self.n_buzzer_tones)
    }
}

/// The status strip's outputs ([`Outputs::status`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct OutputsStatus {
    /// The UEM keeps the phone on.
    pub powered: bool,
    /// The display LEDs' level, percent.
    pub display_light: u8,
    /// The keypad LEDs' level, percent.
    pub keypad_light: u8,
    /// The vibra runs.
    pub vibra: bool,
    /// Its level, 0..15.
    pub vibra_level: u8,
    /// Anything is audible on the mixer.
    pub sound: bool,
    /// The loudest voice's frequency, hertz.
    pub sound_hz: u32,
}

/// The end-of-run report: a light change still settling, then the summary line.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct OutputsReport {
    /// The `LIGHTS` line of a change that had not settled, printed first.
    pub pending_lights: Option<String>,
    /// Machine ticks the display light was on, up to `now`.
    pub lit_ticks: u64,
    /// The machine's `now`.
    pub now: u64,
    /// Ticks per second.
    pub machine_hz: u32,
    /// Light changes.
    pub light_changes: u64,
    /// Vibra runs.
    pub vibra_runs: u64,
    /// Machine ticks the vibra ran, up to `now`.
    pub vibra_ticks: u64,
    /// Buzzer tones started.
    pub buzzer_tones: u64,
}

impl OutputsReport {
    /// `ticks` in seconds: `%.1f` of `ticks / hz` in double precision.
    fn secs(&self, ticks: u64) -> String {
        fixed(ticks as f64 / f64::from(self.machine_hz), 1)
    }

    /// The summary line.
    #[must_use]
    pub fn line(&self) -> String {
        format!(
            "outputs   display light on {} s of {} s ({} change(s)); vibra {} run(s), {} s; buzzer {} tone(s)",
            self.secs(self.lit_ticks),
            self.secs(self.now),
            self.light_changes,
            self.vibra_runs,
            self.secs(self.vibra_ticks),
            self.buzzer_tones
        )
    }

    /// The waiting `LIGHTS` line, if any, then the summary.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let mut v: Vec<String> = self.pending_lights.iter().cloned().collect();
        v.push(self.line());
        v
    }

    /// The report as the node's `outputs` section: [`OutputsReport::lines`] and the values a structured renderer shows.
    #[must_use]
    pub fn section(&self) -> ReportSection {
        ReportSection {
            name: "outputs",
            lines: self.lines(),
            values: [
                ("display_lit_ticks", self.lit_ticks),
                ("ticks", self.now),
                ("light_changes", self.light_changes),
                ("vibra_runs", self.vibra_runs),
                ("vibra_ticks", self.vibra_ticks),
                ("buzzer_tones", self.buzzer_tones),
            ]
            .into_iter()
            .map(|(k, v)| (String::from(k), ReportValue::U64(v)))
            .collect(),
        }
    }
}

/// The `outputs` section (130 bytes).
impl Visit for Outputs {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.skip(Skip::Wiring); // uem
        v.skip(Skip::Wiring); // audio
        v.field("o->buzzer_src");
        v.fact(u64::from(self.buzzer_src.cast_unsigned()), "the buzzer's sound source");
        v.field("o->cbus_hz");
        v.fact(u64::from(self.cbus_hz), "the CBUS clock");
        v.field("o->machine_hz");
        v.fact(u64::from(self.machine_hz), "the machine clock");
        v.skip(Skip::Wiring); // quiet
        v.field("o->powered");
        v.bool(&mut self.powered);
        v.field("o->wiring.display");
        v.fact(u64::from(self.wiring.display), "the display LEDs' output");
        v.field("o->wiring.keypad");
        v.fact(u64::from(self.wiring.keypad), "the keypad LEDs' output");
        v.field("o->lights.dlight");
        v.u8(&mut self.lights.dlight);
        v.field("o->lights.klight");
        v.u8(&mut self.lights.klight);
        v.field("o->lights.driver");
        v.bool(&mut self.lights.driver);
        v.field("o->display");
        v.u8(&mut self.display);
        v.field("o->keypad");
        v.u8(&mut self.keypad);
        v.field("o->vibra.on");
        v.bool(&mut self.vibra.on);
        v.field("o->vibra.level");
        v.u8(&mut self.vibra.level);
        v.field("o->vibra.raw");
        v.u8(&mut self.vibra.raw);
        v.field("o->buzzer.on");
        v.bool(&mut self.buzzer.on);
        v.field("o->buzzer.freq_mhz");
        v.u32(&mut self.buzzer.freq_mhz);
        v.field("o->buzzer.pwm");
        v.u8(&mut self.buzzer.pwm);
        v.field("o->buzzer.word");
        v.u16(&mut self.buzzer.word);
        v.field("o->light_dirty");
        v.bool(&mut self.light_dirty);
        v.field("o->light_step");
        v.u64(&mut self.light_step);
        v.field("o->light_due");
        v.u64(&mut self.light_due);
        v.field("o->n_light_changes");
        v.u64(&mut self.n_light_changes);
        v.field("o->n_vibra_runs");
        v.u64(&mut self.n_vibra_runs);
        v.field("o->n_buzzer_tones");
        v.u64(&mut self.n_buzzer_tones);
        v.field("o->lit_since");
        v.u64(&mut self.lit_since);
        v.field("o->lit_ticks");
        v.u64(&mut self.lit_ticks);
        v.field("o->vibra_since");
        v.u64(&mut self.vibra_since);
        v.field("o->vibra_ticks");
        v.u64(&mut self.vibra_ticks);
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::{String, ToString};
    use alloc::vec;
    use alloc::vec::Vec;

    use ngfxe_emu_core::{Ctx, ResultCode};
    use ngfxe_part_audio::Audio;
    use ngfxe_pmic_uem::{Backend, Uem, buzzfreq_word, mode};

    use ngfxe_emu_core::surface::{LightEdge, LightKind};
    use ngfxe_ip_upp::pup::Pup;
    use ngfxe_pmic_uem::uemek;

    use super::{BUZZER_LEVEL, LightRow, LightWiring, Outputs, OutputsReport, light};

    const HZ: u32 = 26_000_000;
    const CBUS_HZ: u32 = 1_000_000;

    fn wiring() -> LightWiring {
        LightWiring {
            display: light::DLIGHT,
            keypad: light::DLIGHT,
        }
    }

    fn lines(cx: &mut Ctx) -> Vec<String> {
        let mut v = Vec::new();
        cx.drain_diags(|d| v.push(d.to_string()));
        v
    }

    /// A UEM with the lights full on, vibra level 6 and the buzzer at 1 kHz, pwm 9, as the firmware's `hw_light_*`,
    /// `hw_vibra_write` and `hw_buzzer_write` write them (13 MHz machine, `UIFCBCCR` = 0x4B).
    fn busy_uem() -> Uem {
        let mut u = Uem::new(Backend::UemkEdge, u64::from(HZ)).unwrap();
        u.power_mode = mode::PWR_ON;
        u.reg[0x0F] = 0x00;
        u.reg[0x10] = 0x0083;
        u.reg[0x11] = (6 << 4) | 0x0A;
        u.reg[0x13] = 9;
        u.reg[0x18] = buzzfreq_word(1000, 13_000_000, 0x4B);
        u
    }

    /// Lines, report and section: 130 bytes, loaded and saved again byte for byte; another CBUS clock is refused.
    #[test]
    fn the_lines_the_report_and_the_section() {
        let mut audio = Audio::new(HZ).unwrap();
        let mut o = Outputs::new(Some(&mut audio), wiring(), CBUS_HZ, HZ, false);
        let mut cx = Ctx::new("test");
        let u = busy_uem();
        o.on_uem(&u, 1000, 1000, Some(&mut audio), &mut cx.fx);
        let l = lines(&mut cx);
        assert_eq!(l.len(), 2, "{l:?}");
        assert_eq!(l[0], "VIBRA    step 1000  on, level 6");
        assert!(
            l[1].starts_with("BUZZER   step 1000  ") && l[1].ends_with(" Hz, pwm 9/63"),
            "{}",
            l[1]
        );
        audio.render(100_000, |_| {});
        assert!(audio.sounding().0, "the buzzer sounds on the mixer");
        // the light change prints after 150 ms
        o.tick(&u, 1000 + 3_899_999, 2000, Some(&mut audio), &mut cx.fx);
        assert!(lines(&mut cx).is_empty());
        o.tick(&u, 1000 + 3_900_000, 3000, Some(&mut audio), &mut cx.fx);
        assert_eq!(
            lines(&mut cx),
            ["LIGHTS   step 1000  display 100%  keypad 100%  (DLIGHT 100%, KLIGHT 100%)"]
        );
        let s = o.status(&audio);
        assert!(s.powered && s.vibra && s.sound && s.display_light == 100 && s.vibra_level == 6);
        assert_eq!(s.sound_hz, 1000);

        let bytes = ngfxe_emu_state::save(super::SECTION.name, &mut o).unwrap();
        assert_eq!(bytes.len(), 130, "the recorded section's size");
        let mut a2 = Audio::new(HZ).unwrap();
        let mut q = Outputs::new(Some(&mut a2), wiring(), CBUS_HZ, HZ, false);
        ngfxe_emu_state::load(super::SECTION.name, &mut q, &bytes).unwrap();
        assert_eq!(
            ngfxe_emu_state::save(super::SECTION.name, &mut q).unwrap(),
            bytes,
            "saved again byte for byte"
        );
        assert_eq!(q.state(), o.state());
        assert_eq!(q.counts(), (1, 1, 1));
        let mut other = Outputs::new(Some(&mut a2), wiring(), 2 * CBUS_HZ, HZ, false);
        let e = ngfxe_emu_state::load(super::SECTION.name, &mut other, &bytes).unwrap_err();
        assert_eq!(e.code, ResultCode::ErrMismatch, "{}", e.why);

        // at 1 s: display and vibra on since tick 1000
        let r = o.report(u64::from(HZ));
        assert_eq!(r.pending_lights, None);
        assert_eq!(
            r.line(),
            "outputs   display light on 1.0 s of 1.0 s (1 change(s)); vibra 1 run(s), 1.0 s; buzzer 1 tone(s)"
        );
    }

    /// The ringing volumes as the NHM-7's 06.20 writes them, 1 to 5, for a tune's low notes and its high ones: each
    /// sounds at least 3 dB louder than the one before it, and the loudest is a square wave's.
    #[test]
    fn each_ringing_volume_sounds_louder_than_the_one_before() {
        for (hz, pwms) in [(740, [1, 2, 3, 5, 63]), (1319, [1, 2, 4, 8, 32])] {
            let mut before = 0.0;
            for pwm in pwms {
                let mut audio = Audio::new(HZ).unwrap();
                let mut o = Outputs::new(Some(&mut audio), wiring(), CBUS_HZ, HZ, false);
                let mut cx = Ctx::new("test");
                let mut u = busy_uem();
                u.reg[0x13] = pwm;
                u.reg[0x18] = buzzfreq_word(hz, 13_000_000, 0x4B);
                o.on_uem(&u, 0, 0, Some(&mut audio), &mut cx.fx);
                let mut pcm = Vec::new();
                audio.render(u64::from(HZ / 2), |p| pcm.extend(p.iter().map(|&v| f64::from(v))));
                let steady = &pcm[1000..];
                let n = steady.len() as f64;
                let mean = steady.iter().sum::<f64>() / n;
                let power = steady.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / n;
                assert!(mean.abs() < 100.0, "{hz} Hz, pwm {pwm}: no offset, {mean}");
                assert!(power > 1.99 * before, "{hz} Hz, pwm {pwm}: {power} after {before}");
                before = power;
            }
            let square = f64::from(BUZZER_LEVEL) * f64::from(BUZZER_LEVEL);
            assert!(before > 0.6 * square, "{hz} Hz, the loudest: {before} of {square}");
        }
    }

    /// Leaving PWR_ON turns every output off and stops the mixer; a change still settling is the report's first line,
    /// once.
    #[test]
    fn the_power_goes_and_the_outputs_with_it() {
        let mut audio = Audio::new(HZ).unwrap();
        let mut o = Outputs::new(Some(&mut audio), wiring(), CBUS_HZ, HZ, false);
        let mut cx = Ctx::new("test");
        let mut u = busy_uem();
        o.on_uem(&u, 100, 100, Some(&mut audio), &mut cx.fx);
        let _ = lines(&mut cx);
        u.power_mode = mode::PWR_OFF;
        o.tick(&u, 200, 200, Some(&mut audio), &mut cx.fx);
        assert_eq!(lines(&mut cx), ["VIBRA    step 200  off", "BUZZER   step 200  off"]);
        assert!(!audio.sounding().0, "the mixer stopped");
        assert!(!o.status(&audio).powered);
        // the change at step 200 has not settled: the report prints it first
        let r = o.report(300);
        assert_eq!(
            r.pending_lights.as_deref(),
            Some("LIGHTS   step 200  display 0%  keypad 0%  (DLIGHT 0%, KLIGHT 0%)")
        );
        assert_eq!(o.report(400).pending_lights, None, "printed once");
        // while off, a write to an output register changes nothing
        o.on_uem(&busy_uem(), 500, 500, Some(&mut audio), &mut cx.fx);
        assert!(lines(&mut cx).is_empty());
    }

    /// A powered UEMEK: display light `dl`/255 (written inverted at device 2's `0x09`) with DriverR's display bit,
    /// KLIGHT `kl`/255, CALLED2 `c2`/255 and switched on.
    fn uemek(dl: u16, kl: u16, c2: u16) -> Uem {
        let mut u = Uem::new(Backend::Uemek, u64::from(HZ)).unwrap();
        u.power_mode = mode::PWR_ON;
        u.reg[0x10] = 0x0003;
        u.reg[0x0F] = kl;
        let ek = u.uemek_mut().unwrap();
        ek.reg[uemek::DLIGHT_LEVEL] = 0xFF - dl;
        ek.reg[uemek::CALLED2_LEVEL] = c2;
        ek.reg[uemek::CALLED2_SWITCH] = uemek::CALLED2_ON;
        u
    }

    /// A list like the 3220's, cut down.
    fn rows() -> Vec<LightRow> {
        let gated = |id, kind, pin, output| LightRow {
            id,
            kind,
            rgb: None,
            pin: Some(pin),
            output: Some(output),
        };
        Vec::from([
            LightRow::on_output("display", LightKind::Display, light::DLIGHT),
            gated("keypad", LightKind::Keypad, 19, light::DLIGHT),
            gated("grip.upper-left.red", LightKind::Signal, 11, light::KLIGHT),
            gated("grip.lower-left.green", LightKind::Signal, 21, light::CALLED2),
        ])
    }

    fn levels(o: &Outputs) -> Vec<(&'static str, u8)> {
        o.lights().map(|(r, l)| (r.id, l)).collect()
    }

    /// A board's own list: pins gate their lights, each change is an edge at its step, and the `LIGHTS` line names the
    /// lit grips and CALLED2's level; an unbound pin changes nothing.
    #[test]
    fn a_list_of_its_own_gates_its_lights_on_their_pins() {
        let mut o = Outputs::new(None, wiring(), CBUS_HZ, HZ, false).with_lights(rows());
        let mut cx = Ctx::new("test");
        let u = uemek(255, 255, 128);
        o.on_uem(&u, 10, 10, None, &mut cx.fx);
        assert_eq!(
            levels(&o),
            [
                ("display", 100),
                ("keypad", 0),
                ("grip.upper-left.red", 0),
                ("grip.lower-left.green", 0)
            ],
            "the drivers on, every pin low: the display alone"
        );
        let s = o.status(&Audio::new(HZ).unwrap());
        assert_eq!(
            (s.display_light, s.keypad_light),
            (100, 0),
            "the keypad dark while the display is lit"
        );
        o.on_pin(19, true, &u, 20);
        o.on_pin(11, true, &u, 30);
        o.on_pin(21, true, &u, 40);
        o.on_pin(5, true, &u, 50);
        assert_eq!(
            levels(&o),
            [
                ("display", 100),
                ("keypad", 100),
                ("grip.upper-left.red", 100),
                ("grip.lower-left.green", 50)
            ]
        );
        let mut e = Vec::new();
        o.light_edges(&mut e);
        let edge = |step, light, level| LightEdge { step, light, level };
        assert_eq!(
            e,
            [
                edge(10, "display", 100),
                edge(20, "keypad", 100),
                edge(30, "grip.upper-left.red", 100),
                edge(40, "grip.lower-left.green", 50)
            ]
        );
        o.light_edges(&mut e);
        assert_eq!(e.len(), 4, "drained once");
        // the dimmer down: the grip under it follows
        o.on_uem(&uemek(255, 64, 128), 60, 60, None, &mut cx.fx);
        o.tick(&u, 60 + 3_900_000, 70, None, &mut cx.fx);
        assert_eq!(
            lines(&mut cx),
            [
                "LIGHTS   step 60  display 100%  keypad 100%  (DLIGHT 100%, KLIGHT 25%, CALLED2 50%)  \
              grip.upper-left.red 25%, grip.lower-left.green 50%"
            ]
        );
        let (_, display, keypad, _, _) = o.state();
        assert_eq!((display, keypad), (100, 100));
    }

    /// The rows are not state: a loaded binding works out the same levels from the GenIO latches and the UEM, and
    /// changes as the uninterrupted one does.
    #[test]
    fn a_list_s_rows_are_worked_out_again_after_a_load() {
        let mut o = Outputs::new(None, wiring(), CBUS_HZ, HZ, false).with_lights(rows());
        let mut cx = Ctx::new("test");
        let u = uemek(255, 200, 128);
        let mut pup = Pup::new();
        o.on_uem(&u, 10, 10, None, &mut cx.fx);
        for p in [19, 21] {
            o.on_pin(p, true, &u, 20);
        }
        // GenIO 19 and 21 high in the GenIO block, set by a register write
        let mut set = PupSet(&mut pup);
        set.high(&[19, 21]);
        let bytes = ngfxe_emu_state::save(super::SECTION.name, &mut o).unwrap();
        assert_eq!(bytes.len(), 130, "the section's size");
        let mut q = Outputs::new(None, wiring(), CBUS_HZ, HZ, false).with_lights(rows());
        ngfxe_emu_state::load(super::SECTION.name, &mut q, &bytes).unwrap();
        q.loaded(&pup, &u);
        assert_eq!(levels(&q), levels(&o));
        assert_eq!(q.state(), o.state());
        let mut e = Vec::new();
        q.light_edges(&mut e);
        assert!(e.is_empty(), "a load keeps no edge");
        o.on_pin(21, false, &u, 30);
        q.on_pin(21, false, &u, 30);
        assert_eq!(levels(&q), levels(&o));
        assert_eq!(
            ngfxe_emu_state::save(super::SECTION.name, &mut q).unwrap(),
            ngfxe_emu_state::save(super::SECTION.name, &mut o).unwrap()
        );
    }

    /// Sets GenIO latches through the block's set register, as the firmware does.
    struct PupSet<'a>(&'a mut Pup);

    impl PupSet<'_> {
        fn high(&mut self, pins: &[u32]) {
            use ngfxe_emu_core::{Access, AccessCtx, AccessKind, AddrSpace, Time, Width};
            let mut fx = ngfxe_emu_core::Effects::default();
            for &p in pins {
                let off = [
                    ngfxe_ip_upp::pup::PSR1,
                    ngfxe_ip_upp::pup::PSR2,
                    ngfxe_ip_upp::pup::PSR3,
                ][(p / 16) as usize];
                let a = Access::new(
                    &AccessCtx::harness(Time(0)),
                    AddrSpace::Data,
                    off,
                    Width::W16,
                    AccessKind::Write,
                );
                self.0
                    .write_with(&a, 1 << (p % 16), &mut fx, &mut ngfxe_ip_upp::pup::NoBoard);
            }
        }
    }

    /// A board without its own list binds no pin: a pin's change does nothing.
    #[test]
    fn the_routing_s_two_lights_bind_no_pin() {
        let mut o = Outputs::new(None, wiring(), CBUS_HZ, HZ, false);
        let mut cx = Ctx::new("test");
        let u = busy_uem();
        o.on_uem(&u, 10, 10, None, &mut cx.fx);
        let before = o.state();
        for p in 0..48 {
            o.on_pin(p, true, &u, 20);
        }
        assert_eq!(o.state(), before);
        assert_eq!(levels(&o), [("display", 100), ("keypad", 100)]);
        let mut e = Vec::new();
        o.light_edges(&mut e);
        assert_eq!(e.len(), 2, "the two lights coming on, nothing for the pins");
    }

    #[test]
    fn the_line_is_the_recorded_one_with_its_rounding() {
        let mut r = OutputsReport {
            pending_lights: None,
            lit_ticks: 0,
            now: 3_000_000,
            machine_hz: 26_000_000,
            light_changes: 0,
            vibra_runs: 0,
            vibra_ticks: 0,
            buzzer_tones: 0,
        };
        assert_eq!(
            r.line(),
            "outputs   display light on 0.0 s of 0.1 s (0 change(s)); vibra 0 run(s), 0.0 s; buzzer 0 tone(s)"
        );
        // 0.25 s exactly is a tie, rounded to even; 0.05 s is a hair above its tie as a double
        r.now = 6_500_000;
        r.lit_ticks = 1_300_000;
        r.pending_lights = Some(String::from("LIGHTS   step 1  display 100%"));
        assert_eq!(
            r.lines(),
            vec![
                "LIGHTS   step 1  display 100%",
                "outputs   display light on 0.1 s of 0.2 s (0 change(s)); vibra 0 run(s), 0.0 s; buzzer 0 tone(s)"
            ]
        );
    }
}
