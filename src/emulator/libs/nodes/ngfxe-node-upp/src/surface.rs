// SPDX-License-Identifier: MPL-2.0

//! The UPP node's part of the user's surface, and its inspectors: `PhoneIo` and `Inspect` answered from the node's
//! models, so the app core and the session never reach the node's insides.
//!
//! On every board the descriptors give this node, it is the only node and answers every part of the surface
//! ([`PhoneIo::answers`]). The network is the world's: the node lends its radio's network to the host side
//! ([`UppNode::network_lent`]). Its lights are the board's own list where it has one (the 3220's display, keypad and
//! grips, `ngfxe_desc::light`), else [`DISPLAY_LIGHT`] and [`KEYPAD_LIGHT`].
//!
//! [`PhoneIo::input`] takes a key or a plug by its index in the board's key set and moves the wires it has here
//! (`BoardFacts::keys`: the keypad matrix through the UIF; the power key, the charger, a headset, its hook and the SIM
//! holder as UEM inputs). A plug is resolved against the UEM's and the SIM's state at that moment. The `KEY`,
//! `CHARGER`, `HEADSET` and `SIM` lines are composed here alone.
//!
//! The node's report comes by part ([`ReportAsk`]), composed in `crate::report`. Its tracers (not listed as
//! inspectors) are the bus trace (DR4T, opened when the node is built), the ARM's instruction stream (LST1) and the
//! MDI's transcript.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bts::Network;
use ngfxe_emu_core::Effects;
use ngfxe_emu_core::inspect::{Inspect, Inspection, InspectorInfo, InspectorKind, TraceCounts, TraceStart, names};
use ngfxe_emu_core::surface::{
    Applied, BuzzerTone, Camera, CameraScene, FrameSource, Headset, HostPort, Input, Light, LightEdge, MediaView,
    Microphone, Panel, PhoneIo, PlugHow, PortKind, ReportAsk, ReportSection, ReportValue, RtcBackup, SimHolder,
    SoundStream, Supply, SurfaceParts, Switch, Tone, Vibra, sensor,
};
use ngfxe_emu_instruments::panic::Restarts;
use ngfxe_mdi::mdit;
use ngfxe_part_camera::{ImageScene, Scene};
use ngfxe_subsys_lead3::beside::{Near as _, NearNode as _};

use crate::UppNode;
use crate::board::KeyLine;

/// Where the mixer's inspector is: the node's audio block (`upp.audio` on the board).
pub const AUDIO_AT: &str = "audio";

/// Where the compass's inspector is: the node's MagIC (`upp.compass` on the board).
pub const COMPASS_AT: &str = "compass";

/// Where the MCU's translator's inspector is: the MCU agent (`upp.mcu`), as the sections name it.
pub const MCU_AT: &str = crate::sections::agents::MCU;

/// The NOR die's name on the node: with the node's id, the media slot `upp.nor`.
pub const NOR: &str = "nor";

/// The node's sound stream ([`PhoneIo::sound`]): the mixer's, with the earpiece's sound and the tones mixed.
pub const SOUND: &str = "mix";

/// The node's microphone ([`PhoneIo::microphone`]).
pub const MIC: &str = "mic";

/// The node's camera ([`PhoneIo::camera`]), on a board that fits one.
pub const CAMERA: &str = "camera";

/// The display light's name on a board without its own list of lights ([`Light::id`]).
pub const DISPLAY_LIGHT: &str = crate::outputs::DISPLAY_LIGHT;

/// The keypad light's name there.
pub const KEYPAD_LIGHT: &str = crate::outputs::KEYPAD_LIGHT;

/// The FBUS cable's host port: the accessory interface's UART (port 0).
pub const FBUS_PORT: &str = "fbus";

/// The IrDA transceiver's host port, on a board that fits one (port 1): the air in front of it.
pub const IR_PORT: &str = "ir";

/// The node's speed switches by name (`PhoneIo::set_speed`): run-time switches of LLE mode that leave the machine the
/// same either way, on as the node is built unless noted.
pub mod speed {
    /// The DSP-only batch ([`crate::UppNode::set_dsp_batch`]).
    pub const DSP_BATCH: &str = "dsp-batch";
    /// The interleaved batch ([`crate::UppNode::set_interleave`]).
    pub const INTERLEAVE: &str = "interleave";
    /// Run-ahead ([`crate::UppNode::set_run_ahead`]).
    pub const RUN_AHEAD: &str = "run-ahead";
    /// The wait-loop skip inside run-ahead's runs ([`crate::UppNode::set_spin_skip`]).
    pub const SPIN_SKIP: &str = "spin-skip";
    /// The quiet ports ([`crate::UppNode::set_quiet_ports`]).
    pub const QUIET_PORTS: &str = "quiet-ports";
    /// The MCU's further quiet accesses ([`crate::UppNode::set_mcu_quiet`]).
    pub const MCU_QUIET: &str = "mcu-quiet";
    /// The MCU's own banks as plain memory ([`crate::UppNode::set_held_banks`]).
    pub const HELD_BANKS: &str = "held-banks";
    /// The quiet device phases inside the run ([`crate::UppNode::set_quiet_phases`]).
    pub const QUIET_PHASES: &str = "quiet-phases";
    /// The MCU's waiting loops passed over ([`crate::UppNode::set_mcu_wait`]).
    pub const MCU_WAIT: &str = "mcu-wait";
    /// Counting loops taken in closed form ([`crate::UppNode::set_mcu_count`]).
    pub const MCU_COUNT: &str = "mcu-count";
    /// The MCU run ahead of the DSP over its pure stretches ([`crate::UppNode::set_mcu_lead`]).
    pub const MCU_LEAD: &str = "mcu-lead";
    /// ... beside the busy NOR die too ([`crate::UppNode::set_mcu_lead_busy_chip`]).
    pub const MCU_LEAD_BUSY_CHIP: &str = "mcu-lead.busy-chip";
    /// The MCU's decoded block cache ([`crate::UppNode::set_mcu_blocks`]; off as the node is built).
    pub const MCU_BLOCKS: &str = "mcu-blocks";
    /// The MCU's code translated ([`crate::UppNode::set_mcu_xlat`]): on as the node is built natively (measured ahead
    /// or level on every class) and in the web core's LLE module (the page's `?mcuxlat=off` turns it off). It runs in
    /// LLE mode only, and stays off in HLE mode and in a build without it (the web core's machine module).
    pub const MCU_XLAT: &str = "mcu-xlat";
    /// The translators' blocks made a few at a time, the places met most first ([`crate::UppNode::set_xlat_makings`]; on
    /// as the node is built).
    pub const XLAT_MAKINGS: &str = "xlat-makings";
    /// The DSP on a processor core of its own, run ahead there ([`crate::UppNode::two_cores_stats`]); off as the node is
    /// built. An app turns it on where the board has another node.
    pub const TWO_CORES: &str = "two-cores";
    /// Every one that is on as the node is built, or changes how one of those works, in this order.
    pub const ALL: [&str; 15] = [
        DSP_BATCH,
        INTERLEAVE,
        RUN_AHEAD,
        SPIN_SKIP,
        QUIET_PORTS,
        MCU_QUIET,
        HELD_BANKS,
        QUIET_PHASES,
        MCU_WAIT,
        MCU_COUNT,
        MCU_LEAD,
        MCU_LEAD_BUSY_CHIP,
        MCU_BLOCKS,
        MCU_XLAT,
        XLAT_MAKINGS,
    ];
}

/// A host port of the node's.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Port {
    /// The FBUS cable.
    Fbus,
    /// The air in front of the IrDA transceiver.
    Ir,
}

/// The sensing parts' setting a sensor id names (`ngfxe_emu_core::surface::sensor`'s ids); `None` below
/// [`sensor::PARTS_FROM`] (a converter channel) and past the settings the parts take.
const fn sensor_of(id: u16) -> Option<ngfxe_part_sensor::Sensor> {
    use ngfxe_part_sensor::Sensor;
    match id {
        sensor::HEADING => Some(Sensor::Heading),
        sensor::FIELD => Some(Sensor::Field),
        sensor::TURN => Some(Sensor::Turn),
        sensor::TEMPERATURE => Some(Sensor::Temperature),
        _ => None,
    }
}

/// The runner's line for an edge on `line` at step count `steps`.
fn edge_line(line: KeyLine, down: bool, steps: u64) -> String {
    match line {
        KeyLine::Power => format!("KEY       step {steps} power {}", if down { "down" } else { "up" }),
        KeyLine::Charger | KeyLine::Headset => format!(
            "{} step {steps} {}",
            if line == KeyLine::Charger {
                "CHARGER  "
            } else {
                "HEADSET  "
            },
            if down { "in" } else { "out" }
        ),
        KeyLine::SimOut => format!(
            "SIM       step {steps} card {} the holder",
            if down { "out of" } else { "back in" }
        ),
        KeyLine::Hook => format!("KEY       step {steps} hook {}", if down { "down" } else { "up" }),
        KeyLine::Matrix { col, row } => format!(
            "KEY       step {steps} ({col},{row}) {}",
            if down { "down" } else { "up" }
        ),
        KeyLine::Pin { pin } => format!(
            "KEY       step {steps} GenIO {pin} {}",
            if down { "down" } else { "up" }
        ),
        KeyLine::Line { port, bit } => format!(
            "KEY       step {steps} port {port} bit {bit} {}",
            if down { "down" } else { "up" }
        ),
    }
}

impl UppNode {
    /// Host port `port`: the FBUS cable's, then the IrDA transceiver's on a board that fits one.
    fn port(&self, port: usize) -> Option<Port> {
        match port {
            0 => Some(Port::Fbus),
            1 if self.facts.ir.is_some() => Some(Port::Ir),
            _ => None,
        }
    }

    /// The wires the board's key `id` has on this node, in the key's order.
    fn key_lines(&self, id: u16) -> impl Iterator<Item = KeyLine> + '_ {
        self.keys.iter().filter(move |(k, _)| *k == id).map(|(_, l)| *l)
    }

    /// The level `how` leaves a plug's wire at, resolved against the node now; `None` when nothing moves (a plug put
    /// in that is in, or pulled out that is out; a SIM holder with no card) or the wire is no plug's.
    fn plug_level(&self, line: KeyLine, how: PlugHow) -> Option<bool> {
        let d = &self.fab.d;
        // the plug's own level: in for the charger and a headset, out of the holder for the SIM
        let (now, movable) = match line {
            KeyLine::Charger => (d.uem.charger_present, true),
            KeyLine::Headset => (d.uem.headset_present, true),
            KeyLine::SimOut => match d.simif.card {
                ngfxe_ip_upp::simif::CardSlot::In => (false, true),
                ngfxe_ip_upp::simif::CardSlot::Out => (true, true),
                ngfxe_ip_upp::simif::CardSlot::Empty => (false, false),
            },
            KeyLine::Matrix { .. } | KeyLine::Power | KeyLine::Hook | KeyLine::Pin { .. } | KeyLine::Line { .. } => {
                return None;
            }
        };
        // In and Out name the plug: for the SIM card "in" is back in the holder, the wire's level low
        let held = |plugged: bool| if line == KeyLine::SimOut { !plugged } else { plugged };
        let to = match how {
            PlugHow::Edge(level) => return Some(level),
            PlugHow::Toggle => !now,
            PlugHow::In => held(true),
            PlugHow::Out => held(false),
        };
        (movable && to != now).then_some(to)
    }

    /// A key's edge: every wire the key has here, in order; the line names the first.
    fn key_input(&mut self, id: u16, down: bool) -> Applied {
        let mut line = None;
        let mut i = 0;
        loop {
            let Some(l) = self.key_lines(id).nth(i) else {
                break;
            };
            self.press(l, down);
            line.get_or_insert_with(|| edge_line(l, down, self.fab.cx.steps));
            i += 1;
        }
        if i == 0 {
            return Applied::Unsupported;
        }
        Applied::Done { line }
    }

    /// A plug moved: the key's plug wires here, each resolved against the node's state now.
    fn plug_input(&mut self, id: u16, how: PlugHow) -> Applied {
        let mut applied = Applied::Unsupported;
        let mut i = 0;
        loop {
            let Some(l) = self.key_lines(id).filter(|l| l.is_plug()).nth(i) else {
                break;
            };
            i += 1;
            match self.plug_level(l, how) {
                Some(level) => {
                    self.press(l, level);
                    let line = edge_line(l, level, self.fab.cx.steps);
                    match &mut applied {
                        Applied::Done { .. } => {}
                        a => *a = Applied::Done { line: Some(line) },
                    }
                }
                None if applied == Applied::Unsupported => applied = Applied::Nothing,
                None => {}
            }
        }
        applied
    }
}

impl UppNode {
    /// An identified accessory put in or pulled out at the Pop-Port ([`crate::accline::AccLineFit::plug`]); each edge
    /// of the line raises the power chip's HEAD event. Unsupported without the Pop-Port's engine.
    fn accessory_input(&mut self, word: u16, how: PlugHow) -> Applied {
        let f = &mut *self.fab;
        let Some(a) = f.d.accline.as_deref_mut() else {
            return Applied::Unsupported;
        };
        let Some(m) = a.plug(word, how, f.cx.now, f.cx.steps) else {
            return Applied::Nothing;
        };
        for _ in 0..m.edges {
            f.d.uem.accessory_line_event(&mut f.cx);
        }
        f.drain();
        Applied::Done { line: Some(m.line) }
    }
}

impl UppNode {
    /// Whether the phone listens to its microphone now, which is when a live microphone's sound is taken in: the
    /// companion's microphone path is powered ([`UppNode::mic_powered`]), or the stand-in's speech server hears it
    /// (E8/19 to E8/1E, E8/01 to E8/07).
    #[must_use]
    pub fn mic_listening(&self) -> bool {
        self.mic_powered() || self.fab.d.dsp.hle().is_some_and(|h| h.speech.hears())
    }

    /// Whether the companion's microphone path is on now, with a microphone's input selected
    /// ([`ngfxe_pmic_uem::Uem::microphone_on`]). The MCU sets it for a call, the voice recorder and a voice tag and
    /// clears it after, whichever DSP runs \[C: the MCU's CBUS writes\]; the radio is no microphone.
    #[must_use]
    pub fn mic_powered(&self) -> bool {
        self.fab.d.uem.microphone_on()
    }

    /// The network the node's radio camps on, lent to the host side (`ngfxe-assembly`'s `World`) with the node's
    /// effects and step count, so the network's pump prints its lines in place among the node's (the step's item 17g).
    pub fn network_lent(&mut self) -> (&mut dyn Network, &mut Effects, u64) {
        let f = &mut *self.fab;
        (&mut *f.d.net, &mut f.cx.fx, f.cx.steps)
    }

    /// The network the node's radio camps on. Whether the radio hears a cell is [`Network::on_air`]'s: `--net off`
    /// still builds the network, and the radio hears none of it.
    #[must_use]
    pub fn network(&self) -> &dyn Network {
        &*self.fab.d.net
    }
}

impl PhoneIo for UppNode {
    fn input(&mut self, input: &Input) -> Applied {
        match *input {
            Input::Key { id, down } => self.key_input(id, down),
            Input::Plug { id, how } => self.plug_input(id, how),
            Input::Accessory { word, how } => self.accessory_input(word, how),
            // a sensing part's setting where the board fits the part (the framework's ids, from
            // `sensor::PARTS_FROM`): its signed value, at this moment
            Input::Sensor { id, value } if sensor_of(id).is_some() => {
                let f = &mut *self.fab;
                match sensor_of(id) {
                    // the thermometer's temperature, tenths of a degree: the NTC's end's reading
                    Some(ngfxe_part_sensor::Sensor::Temperature) => {
                        let Some(t) = self.facts.thermometer else {
                            return Applied::Unsupported;
                        };
                        let b = ngfxe_part_sensor::ntc::sense_reading(&t.ntc, value as i32);
                        f.d.uem.set_adc(t.sense_channel, b);
                    }
                    Some(what) => {
                        let Some(m) = f.d.magic.as_deref_mut() else {
                            return Applied::Unsupported;
                        };
                        m.set(what, value as i32, f.cx.now);
                    }
                    None => return Applied::Unsupported,
                }
                Applied::Done { line: None }
            }
            // a UEM A/D channel: the next conversion reads it (a channel past the multiplexer is not this node's)
            Input::Sensor { id, value } => {
                let (Ok(channel), Ok(value)) = (u8::try_from(id), u16::try_from(value)) else {
                    return Applied::Unsupported;
                };
                // a UEMEK's two inputs past the UEM's fourteen (slot 14's and the auxiliary input, its AuxDet: the
                // 5140's thermometer reads them)
                let channels = ngfxe_pmic_uem::ADC_CHANNELS + if self.fab.d.uem.uemek().is_some() { 2 } else { 0 };
                if channel >= channels {
                    return Applied::Unsupported;
                }
                self.fab.d.uem.set_adc(channel, value);
                Applied::Done { line: None }
            }
            _ => Applied::Unsupported,
        }
    }

    /// Every part of the panel, and the radio the network binds.
    fn answers(&self) -> SurfaceParts {
        SurfaceParts::POWERED
            .with(SurfaceParts::TONE)
            .with(SurfaceParts::VIBRA)
            .with(SurfaceParts::SUPPLY)
            .with(SurfaceParts::HEADSET)
            .with(SurfaceParts::SIM)
            .with(SurfaceParts::NETWORK)
    }

    fn panel(&self) -> Panel {
        let f = &*self.fab;
        let d = &f.d;
        let o = d.outputs.status(&d.audio);
        let u = &d.uem;
        let charger = u.charger_present;
        Panel {
            powered: Some(o.powered),
            tone: Some(Tone { on: o.sound }),
            vibra: Some(Vibra {
                on: o.vibra,
                level: o.vibra_level,
            }),
            supply: Some(Supply {
                rails: f.power.on,
                charger,
                charging: charger && u.charge_switch(f.cx.now).closed,
                battery_mv: ngfxe_part_power::vbat_mv(u.adc_read(ngfxe_pmic_uem::ADC_CH_VBAT)),
                cell_permille: d.battery.as_ref().map(ngfxe_part_power::Battery::soc_permille),
            }),
            headset: Some(Headset {
                present: u.headset_present,
                hook: u.hook_pressed
                    || d.accline
                        .as_deref()
                        .is_some_and(crate::accline::AccLineFit::button_held),
            }),
            sim: Some(match d.simif.card {
                ngfxe_ip_upp::simif::CardSlot::In => SimHolder::In,
                ngfxe_ip_upp::simif::CardSlot::Out => SimHolder::Out,
                ngfxe_ip_upp::simif::CardSlot::Empty => SimHolder::Empty,
            }),
            accessory: d.accline.as_deref().and_then(crate::accline::AccLineFit::on_line),
            usb: None,
            telephone: d
                .xbus
                .as_deref()
                .and_then(|x| x.telephone.on())
                .map(|on| on && f.power.on),
            display_asleep: None,
        }
    }

    /// The board's lights in the list's order, each at the percent the outputs binding lights it.
    fn lights(&self, out: &mut Vec<Light>) {
        out.extend(self.fab.d.outputs.lights().map(|(r, level)| Light {
            id: r.id,
            kind: r.kind,
            level,
            rgb: r.rgb,
        }));
    }

    fn light_edges(&mut self, out: &mut Vec<LightEdge>) {
        self.fab.d.outputs.light_edges(out);
    }

    fn displays(&self) -> usize {
        usize::from(self.fab.d.lcd.is_some())
    }

    fn display(&self, i: usize) -> Option<&dyn FrameSource> {
        match i {
            0 => self.fab.d.lcd.as_ref().map(|l| l as &dyn FrameSource),
            _ => None,
        }
    }

    fn media(&self) -> usize {
        1
    }

    /// The NOR die: its store (which owns the MCU's arena), read as a byte source.
    fn medium(&self, i: usize) -> Option<MediaView<'_>> {
        if i != 0 {
            return None;
        }
        let f = &*self.fab;
        Some(MediaView::new(NOR, f.stores.source(f.ids.nor)?))
    }

    /// One: the mixer's, at `ngfxe-part-audio`'s rate: mono, or in stereo where the phone has a second mixer
    /// (`crate::headset`).
    fn sounds(&self) -> usize {
        1
    }

    fn sound(&self, i: usize) -> Option<SoundStream> {
        (i == 0).then_some(SoundStream {
            name: SOUND,
            rate: ngfxe_part_audio::AUDIO_RATE,
            channels: if self.fab.d.stereo.is_some() { 2 } else { 1 },
        })
    }

    /// One: the DSP's speech input, at the speech codec's rate, mono.
    fn microphones(&self) -> usize {
        1
    }

    fn microphone(&self, i: usize) -> Option<Microphone> {
        if i != 0 {
            return None;
        }
        let f = &*self.fab;
        let mic = &f.d.mic;
        Some(Microphone {
            name: MIC,
            rate: ngfxe_part_audio::MIC_RATE,
            channels: 1,
            live: mic.is_live(),
            listening: self.mic_listening(),
            ahead: mic.live_ahead(f.cx.now),
            stats: mic.live_stats(),
        })
    }

    /// One on a board that fits a camera, none on the rest.
    fn cameras(&self) -> usize {
        usize::from(self.fab.d.cam.is_some())
    }

    fn camera(&self, i: usize) -> Option<Camera> {
        let (width, height) = self.fab.d.cam.as_ref().filter(|_| i == 0)?.sensor();
        Some(Camera {
            name: CAMERA,
            width,
            height,
        })
    }

    // --- the control side -------------------------------------------------------------------

    fn tick_outputs(&mut self) {
        self.outputs_tick();
    }

    /// The board's buzzer, where it describes one.
    fn buzzer_tone(&self) -> Option<BuzzerTone> {
        self.facts.buzzer.map(|_| self.fab.d.outputs.buzzer_tone())
    }

    fn set_buzzer_tone(&mut self, tone: BuzzerTone) -> bool {
        let Some(b) = self.facts.buzzer else { return false };
        let d = &mut self.fab.d;
        d.outputs.set_buzzer_tone(&b, tone, &mut d.audio);
        true
    }

    fn render_sound(&mut self, stream: usize, sink: &mut dyn FnMut(&[i16])) {
        if stream == 0 {
            self.audio_render(|b| sink(b));
        }
    }

    fn sound_samples(&self, stream: usize) -> u64 {
        if stream == 0 { self.fab.d.audio.pos() } else { 0 }
    }

    /// The FBUS cable's UART, then, on a board with an IrDA transceiver, the air in front of it.
    fn host_ports(&self, out: &mut Vec<HostPort>) {
        out.push(HostPort {
            name: FBUS_PORT,
            kind: PortKind::Uart,
        });
        if self.facts.ir.is_some() {
            out.push(HostPort {
                name: IR_PORT,
                kind: PortKind::Uart,
            });
        }
    }

    fn port_send(&mut self, port: usize, bytes: &[u8]) -> usize {
        match self.port(port) {
            Some(Port::Fbus) => self.fab.d.accif.host_send(bytes),
            Some(Port::Ir) => {
                let f = &mut *self.fab;
                let now = f.cx.now;
                f.d.accif.ir_host_send(now, bytes)
            }
            None => 0,
        }
    }

    fn port_recv(&mut self, port: usize, out: &mut [u8]) -> usize {
        match self.port(port) {
            Some(Port::Fbus) => self.fab.d.accif.host_recv(out),
            Some(Port::Ir) => self.fab.d.accif.ir_host_recv(out),
            None => 0,
        }
    }

    fn port_pending(&self, port: usize) -> u32 {
        match self.port(port) {
            Some(Port::Fbus) => self.fab.d.accif.host_pending(),
            Some(Port::Ir) => self.fab.d.accif.ir_host_pending(),
            None => 0,
        }
    }

    fn port_live(&self, port: usize) -> bool {
        !matches!(self.port(port), Some(Port::Ir)) || self.fab.d.accif.ir_hears()
    }

    fn set_mic_live(&mut self, mic: usize, live: bool) -> bool {
        if mic != 0 {
            return false;
        }
        let f = &mut *self.fab;
        let hz = f.power.machine_hz;
        f.beside_hears(|m, _| m.set_live(live.then_some(hz)));
        true
    }

    fn sound_wants(&mut self, out: &mut Vec<[u8; 32]>) {
        self.fab.d.sounds.drain_wants(out);
    }

    fn sounds_waiting(&mut self, out: &mut Vec<[u8; 32]>) {
        self.sounds_called_for();
        self.fab.d.sounds.waiting(out);
    }

    fn sound_supply(&mut self, sha256: [u8; 32], content: &ngfxe_emu_core::surface::SoundContent) -> bool {
        let d = &mut self.fab.d;
        if !(d.sounds.awaits(&sha256) && d.sounds.give(sha256, content.clone())) {
            return false;
        }
        // heard from this step on (the far end, the microphone), not at the next outputs tick: a restored machine must
        // match the unbroken run, which had them already (`crate::sounds`)
        crate::sounds::given_now(d, sha256, content);
        true
    }

    fn mic_push(&mut self, mic: usize, samples: &[i16], target: u64) -> bool {
        if mic != 0 {
            return false;
        }
        self.fab
            .beside_hears(|m, now| m.live_push(now, samples, target).is_some())
    }

    fn mic_restart(&mut self, mic: usize) {
        if mic == 0 {
            self.fab.beside_hears(|m, _| m.live_reset());
        }
    }

    fn mic_level(&self, mic: usize) -> Option<u16> {
        (mic == 0).then(|| self.fab.d.mic.take_level())
    }

    /// The UEM's RTC: the counter and its alarm and calibration registers.
    fn rtc(&self) -> Option<RtcBackup> {
        Some(self.fab.d.uem.rtc_save(self.fab.cx.now).into())
    }

    fn sim_card(&self) -> Option<Vec<u8>> {
        self.fab.d.card.as_ref().map(|c| c.backend().kept())
    }

    fn lay_sim_card(&mut self, kept: &[u8]) -> Result<bool, &'static str> {
        match self.fab.d.card.as_mut() {
            Some(c) => c.backend_mut().lay(kept).map(|()| true),
            None => Ok(false),
        }
    }

    fn set_camera_scene(&mut self, camera: usize, scene: CameraScene) -> bool {
        if camera != 0 {
            return false;
        }
        let scene = match scene {
            CameraScene::Pattern => Scene::Pattern,
            CameraScene::Picture {
                name,
                width,
                height,
                rgb,
            } => match ImageScene::new(&name, width, height, rgb.into_boxed_slice()) {
                Some(im) => Scene::Image(im),
                None => return false,
            },
        };
        match self.fab.d.cam.as_mut() {
            Some(c) => {
                c.set_scene(scene);
                true
            }
            None => false,
        }
    }

    fn camera_reads(&self, camera: usize) -> u64 {
        self.fab
            .d
            .cam
            .as_ref()
            .filter(|_| camera == 0)
            .map_or(0, ngfxe_part_camera::CamHwa::scene_reads)
    }

    fn camera_preview(&self, camera: usize, width: u32, height: u32, rgb: &mut [u8]) -> bool {
        let fits = u64::from(width) * u64::from(height) * 3 == rgb.len() as u64 && width > 0 && height > 0;
        match self.fab.d.cam.as_ref().filter(|_| camera == 0 && fits) {
            Some(c) => {
                c.preview(width, height, rgb);
                true
            }
            None => false,
        }
    }

    fn speed_switches(&self) -> &'static [&'static str] {
        &speed::ALL
    }

    /// The DSP on a core of its own beside another node's work; a node alone has its machine's core nearly to itself.
    fn app_speed_switches(&self) -> &'static [&'static str] {
        if self.sole_node || self.fab.beside.is_none() {
            &[]
        } else {
            &[speed::TWO_CORES]
        }
    }

    fn set_speed(&mut self, name: &str, on: bool) -> bool {
        if let Some(part) = name.strip_prefix(speed::TWO_CORES) {
            return self.set_beside(part, on);
        }
        self.beside_anew();
        match name {
            speed::DSP_BATCH => self.set_dsp_batch(on),
            speed::INTERLEAVE => self.set_interleave(on),
            speed::RUN_AHEAD => self.set_run_ahead(on),
            speed::SPIN_SKIP => self.set_spin_skip(on),
            speed::QUIET_PORTS => self.set_quiet_ports(on),
            speed::MCU_QUIET => self.set_mcu_quiet(on),
            speed::HELD_BANKS => self.set_held_banks(on),
            speed::QUIET_PHASES => self.set_quiet_phases(on),
            speed::MCU_WAIT => self.set_mcu_wait(on),
            speed::MCU_COUNT => self.set_mcu_count(on),
            speed::MCU_LEAD => self.set_mcu_lead(on),
            speed::MCU_LEAD_BUSY_CHIP => self.set_mcu_lead_busy_chip(on),
            speed::MCU_BLOCKS => self.set_mcu_blocks(on),
            speed::MCU_XLAT => {
                let mode = if on {
                    crate::mcu_xlat::McuXlatMode::On
                } else {
                    crate::mcu_xlat::McuXlatMode::Off
                };
                // on where one can be made (`UppNode::set_mcu_xlat` refuses in HLE mode and in a build without one);
                // elsewhere the switch stays off, as `mcu-blocks` does without `MemoryMap::OneFabric`
                let _ = self.set_mcu_xlat(mode);
            }
            speed::XLAT_MAKINGS => self.set_xlat_makings(on),
            _ => return false,
        }
        true
    }

    fn take_xlat_caches(&mut self) -> Option<ngfxe_emu_core::XlatCaches> {
        UppNode::take_xlat_caches(self)
    }

    fn put_xlat_caches(&mut self, caches: ngfxe_emu_core::XlatCaches) -> Result<(), ngfxe_emu_core::XlatCaches> {
        UppNode::put_xlat_caches(self, caches)
    }

    fn xlat_queued(&self) -> usize {
        UppNode::xlat_queued(self)
    }

    fn xlat_settle(&mut self, budget_us: u64) -> usize {
        UppNode::xlat_settle(self, budget_us)
    }

    fn set_xlat_recording(&mut self, on: bool) {
        UppNode::set_xlat_recording(self, on);
    }

    fn xlat_records(&self) -> usize {
        UppNode::xlat_records(self)
    }

    fn xlat_store(&self, key: &ngfxe_emu_core::xlat::store::Key) -> Option<Vec<u8>> {
        UppNode::xlat_store(self, key)
    }

    fn put_xlat_store(&mut self, bytes: &[u8], key: &ngfxe_emu_core::xlat::store::Key) -> Result<(), &'static str> {
        UppNode::put_xlat_store(self, bytes, key)
    }

    fn set_switch(&mut self, switch: Switch) -> bool {
        match switch {
            Switch::RewindTriggers(on) => self.fab.sw.rewind = on,
            Switch::SwiNop => {
                let cpu = &mut self.cpu;
                cpu.binding_mut().swi_nop = true;
            }
            Switch::AbortAt { step, fetch } => {
                let cpu = &mut self.cpu;
                let b = cpu.binding_mut();
                if fetch {
                    b.inject_pabt_at = step;
                } else {
                    b.inject_dabt_at = step;
                }
            }
            Switch::DueLate(late) => self.audit_control_ctsi_due_late(late),
            Switch::Restarts(on) => {
                let hz = self.fab.power.machine_hz;
                self.fab.panic.restarts = if on { Restarts::at(hz) } else { Restarts::default() };
            }
            Switch::DspReadsOn(on) => {
                let Some(d) = self.fab.dsp.as_deref_mut() else {
                    return false;
                };
                d.reads_on = on;
            }
            Switch::DspLeavesOut(_) => return false,
        }
        true
    }

    /// The node's report by part (`crate::report`), as named sections.
    fn report(&mut self, ask: &ReportAsk<'_>, out: &mut Vec<ReportSection>) {
        let facts = self.facts.clone();
        match *ask {
            ReportAsk::Built {
                jedec,
                jedec_given,
                scene,
            } => {
                let jedec = (jedec[0], jedec[1], jedec[2]);
                let lines = self.board_lines(&facts, facts.memory_package.as_ref(), jedec, jedec_given, scene);
                out.push(ReportSection::of("board", lines));
            }
            ReportAsk::Supply => out.push(ReportSection::of("battery", alloc::vec![self.battery_line(&facts)])),
            ReportAsk::Sim => out.push(ReportSection::of("sim", alloc::vec![self.sim_line()])),
            ReportAsk::Microphone { file } => {
                let line = match file {
                    Some(f) => self.mic_line(f),
                    None => self.mic_live_line(),
                };
                out.push(ReportSection::of("mic", alloc::vec![line]));
            }
            ReportAsk::Chipset => out.push(ReportSection::of("chipset", self.chipset_lines())),
            ReportAsk::TraceWindow => out.push(ReportSection::of("osmo", alloc::vec![self.osmo_line()])),
            ReportAsk::Outputs => {
                out.push(self.outputs_report().section());
                out.push(ReportSection::of("audio", self.audio_report()));
            }
            ReportAsk::Power => {
                if let Some(l) = self.battery_end_line(&facts) {
                    out.push(ReportSection::of("battery", alloc::vec![l]));
                }
                if let Some(l) = self.power_summary() {
                    out.push(ReportSection::of("power", alloc::vec![l]));
                }
                if let Some(l) = self.aborts_line() {
                    out.push(ReportSection::of("aborts", alloc::vec![l]));
                }
            }
            ReportAsk::Run { top } => {
                let mut run = ReportSection::of("steps", self.run_report(&facts));
                run.values = alloc::vec![(String::from("steps"), ReportValue::U64(self.fab.cx.steps))];
                out.push(run);
                if let Some(w) = self.watch_pc_report() {
                    out.push(w.section());
                }
                out.push(ReportSection::of("upp8m", self.chipset_report()));
                out.push(ReportSection::of("camera", self.camera_report()));
                out.push(ReportSection::of("dsp", self.dsp_report()));
                out.push(ReportSection::of("vnet", self.network_report()));
                out.push(ReportSection::of("mdi", self.mdi_report()));
                out.push(ReportSection::of("bootrom", self.bootrom_report()));
                out.push(ReportSection::of("lcd", self.lcd_report()));
                if let Some(r) = self.probe_report(top) {
                    out.extend(r.sections());
                }
            }
            ReportAsk::Folds => out.push(ReportSection::of("fold", self.fold_lines())),
            ReportAsk::Coverage => {
                if let Some(c) = self.coverage_table() {
                    let mut rows = c.rows().join("\n");
                    rows.push('\n');
                    let mut s = ReportSection::of("coverage", c.lines());
                    s.values = alloc::vec![(String::from("rows"), ReportValue::Text(rows))];
                    out.push(s);
                }
            }
        }
    }
}

/// The mixer's pitch: the loudest voice's frequency, as the status strip shows it.
const PITCH: InspectorInfo = InspectorInfo {
    at: AUDIO_AT,
    name: names::SOUND_PITCH,
    kind: InspectorKind::Counters,
    about: "the loudest voice's frequency, Hz (0: silent)",
};

/// The MagIC's activity, which the status shows for the compass's calibration.
const COMPASS: InspectorInfo = InspectorInfo {
    at: COMPASS_AT,
    name: names::COMPASS,
    kind: InspectorKind::Counters,
    about: "the compass's activity (0 off, 1 calibrating, 2 measuring) and its measurements made",
};

/// The DSP translator's two inspectors. Listed at the node's DSP agent (the die's name for it, `ngfxe_desc::SlotPath`'s
/// `<node>.<agent>`, `upp.dsp`); `at` here is the UPP line's name.
const XLAT: [InspectorInfo; 2] = [
    InspectorInfo {
        at: crate::sections::agents::DSP,
        name: names::XLAT_REPORT,
        kind: InspectorKind::Report,
        about: "DSP translator (LLE): blocks entered and made, instructions translated, the warm start",
    },
    InspectorInfo {
        at: crate::sections::agents::DSP,
        name: names::XLAT_PROFILE,
        kind: InspectorKind::Profile,
        about: "LLE mode's DSP translator: what it translated, for a later session's warm start",
    },
];

/// The DSP on a core of its own, listed once it went out; `at` as [`XLAT`]'s.
const SECOND_CORE: InspectorInfo = InspectorInfo {
    at: crate::sections::agents::DSP,
    name: names::SECOND_CORE,
    kind: InspectorKind::Counters,
    about: "the DSP on a second core of the host's: how long it ran there",
};

/// The MCU's translator's inspector.
const MCU_XLAT: InspectorInfo = InspectorInfo {
    at: MCU_AT,
    name: names::MCU_XLAT_REPORT,
    kind: InspectorKind::Report,
    about: "MCU translator: runs, steps, blocks made, lockstep checks",
};

/// Why the host refused a translator.
const XLAT_REFUSED: InspectorInfo = InspectorInfo {
    at: MCU_AT,
    name: names::XLAT_REFUSED,
    kind: InspectorKind::Report,
    about: "why this system refused a translator: that code is interpreted",
};

impl Inspect for UppNode {
    fn inspectors(&self, out: &mut Vec<InspectorInfo>) {
        // the mixer's, always; the compass's where the board fits one
        out.push(PITCH);
        if self.fab.d.magic.is_some() {
            out.push(COMPASS);
        }
        // the translator's, while one is set (LLE mode's agent 1, its `xlat`)
        if self.lle.as_deref().is_some_and(|a| a.xlat.is_some()) {
            out.extend(XLAT.iter().map(|i| InspectorInfo {
                at: self.dsp_agent,
                ..*i
            }));
        }
        if self.two_cores_stats().outs != 0 {
            out.push(InspectorInfo {
                at: self.dsp_agent,
                ..SECOND_CORE
            });
        }
        // the MCU's translator's, while one is set
        if self.mcu_xlat.is_some() {
            out.push(MCU_XLAT);
        }
        if self.xlat_refused.is_some() {
            out.push(XLAT_REFUSED);
        }
    }

    fn inspect(&self, at: &str, name: &str) -> Option<Inspection> {
        match (at, name) {
            (AUDIO_AT, names::SOUND_PITCH) => {
                let d = &self.fab.d;
                let hz = d.outputs.status(&d.audio).sound_hz;
                Some(Inspection::Counters(alloc::vec![(names::PITCH_HZ, u64::from(hz))]))
            }
            (COMPASS_AT, names::COMPASS) => self.fab.d.magic.as_deref().map(|m| {
                let activity = match m.activity() {
                    ngfxe_part_sensor::Activity::Off => 0,
                    ngfxe_part_sensor::Activity::Calibrating => 1,
                    ngfxe_part_sensor::Activity::Measuring => 2,
                };
                Inspection::Counters(alloc::vec![
                    (names::COMPASS_ACTIVITY, activity),
                    (names::COMPASS_MEASUREMENTS, m.measurements()),
                ])
            }),
            (at, names::XLAT_REPORT) if at == self.dsp_agent => self
                .dsp_xlat_report()
                .map(|mut text| {
                    // its core of its own: what it did
                    for l in self.two_cores_lines() {
                        text.push('\n');
                        text.push_str(&l);
                    }
                    text
                })
                .map(Inspection::Text),
            (at, names::SECOND_CORE) if at == self.dsp_agent => {
                let s = self.two_cores_stats();
                (s.outs != 0).then(|| {
                    let ms = s.steps_out * 1000 / crate::TIME_BASE.step_hz();
                    Inspection::Counters(alloc::vec![(names::SECOND_CORE_MS, ms)])
                })
            }
            (at, names::XLAT_PROFILE) if at == self.dsp_agent => self.dsp_xlat_profile().map(Inspection::Bytes),
            (MCU_AT, names::MCU_XLAT_REPORT) => self.mcu_xlat_report().map(Inspection::Text),
            (MCU_AT, names::XLAT_REFUSED) => self.xlat_refused.clone().map(Inspection::Text),
            _ => None,
        }
    }

    /// The instruction stream's window (LST1) and the MDI's transcript; the bus trace (DR4T) is opened when the node is
    /// built.
    fn start_trace(&mut self, name: &str, how: TraceStart) -> bool {
        match (name, how) {
            (names::CORE_TRACE, TraceStart::Window { from, steps }) => self.trace_lst1(from, steps),
            (names::DSP_TRANSCRIPT, TraceStart::Header { firmware }) => {
                // the mode of what the slot holds: what the session's `--dsp` built it as
                let mode = ngfxe_dsp::mdi::transcript_mode(self.fab.d.dsp.kind());
                self.record_mdi_transcript(&mdit::Header { mode, firmware });
            }
            _ => return false,
        }
        true
    }

    fn drain_trace(&mut self, name: &str, out: &mut Vec<u8>) -> Option<TraceCounts> {
        match name {
            names::BUS_TRACE => {
                UppNode::drain_trace(self, |b| out.extend_from_slice(b));
                Some(TraceCounts {
                    records: self.trace_records(),
                    ..TraceCounts::default()
                })
            }
            names::CORE_TRACE => {
                let [steps, records, events] = self.drain_lst1(|b| out.extend_from_slice(b));
                Some(TraceCounts { records, steps, events })
            }
            names::DSP_TRANSCRIPT => Some(TraceCounts {
                records: self.drain_mdi_transcript(|b| out.extend_from_slice(b)),
                ..TraceCounts::default()
            }),
            _ => None,
        }
    }

    fn trace_counts(&self, name: &str) -> Option<TraceCounts> {
        (name == names::BUS_TRACE).then(|| TraceCounts {
            records: self.trace_records(),
            ..TraceCounts::default()
        })
    }
}
