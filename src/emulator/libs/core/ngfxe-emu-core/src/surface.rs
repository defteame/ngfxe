// SPDX-License-Identifier: MPL-2.0

//! The user's surface of a running phone (`docs/architecture/machine.md#the-host-side`): the [`PhoneIo`] seam, what a
//! person sees of the phone and does to it, in words that name no chip.
//!
//! One node answers each scalar part: it declares the parts it models ([`PhoneIo::answers`], a set of [`SurfaceParts`])
//! and answers nothing for the rest. The machine reads each part of the [`Panel`] from the node that answers it, and
//! concatenates the lists (lights, displays, media, sound streams, microphones, cameras) over its nodes in order. A
//! board where two nodes declare one part is refused when its machine is built (the assembly's `BoardSurface`), so a
//! two-node phone's battery is one node's, never a sum or a first answer of two.
//!
//! The node whose model has the part answers it, whichever side the person faces and whichever node's software
//! commands it. On two-node phones the modem's power chip has the lights, vibra, headset lines, supply and SIM; the
//! application node has the displays, keys and cameras.
//!
//! The control side is the trait's `&mut self` methods. An [`Input`] key or plug travels as the board's key index, and
//! the node resolves it to its wires (the board's key set says which nodes a key is wired to).
//!
//! The network is the world's, not a node's: the assembly builds it and is the host's way to it
//! (`docs/architecture/machine.md#the-world`). A node only declares the radio it binds ([`SurfaceParts::NETWORK`]).
//!
//! A medium is a [`MediaView`], never bytes: a name, a 64-bit length and pages read on demand through a [`ReadAt`], so
//! a card or an eMMC of gigabytes fits the same trait as the NOR's die. Debugging views are the separate
//! [`Inspect`](crate::inspect::Inspect) seam's.

use alloc::string::String;
use alloc::vec::Vec;

mod control;
mod media;
pub mod sensor;
mod sounds;
mod streams;

pub use media::{IoError, MediaHandle, MediaView, ReadAt, read_whole};
pub use sounds::{SoundContent, SoundStore};
pub use streams::{Camera, MicStats, Microphone, SoundStream, SoundSum};

pub use control::{
    CameraScene, HostEvent, HostKind, HostPort, PortKind, ReportAsk, ReportSection, ReportValue, RtcBackup, Switch,
};

/// How a plug is moved ([`Input::Plug`]). The level is the plug's key held: a charger or a headset in or, for the key
/// that takes the SIM out of its holder, the card out.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum PlugHow {
    /// To the level given, as a script's edge gives it.
    Edge(bool),
    /// The other way from where the node has it when the input is applied, so the person's view and the machine
    /// cannot disagree.
    Toggle,
    /// Put in (a charger, a headset, the SIM card back in its holder); nothing moves when it is in.
    In,
    /// Pulled out (a charger, a headset, the SIM card out of its holder); nothing moves when it is out.
    Out,
}

/// One thing done to a phone from outside, carried by the machine's input queue to a node and applied by
/// [`PhoneIo::input`]. Each kind names its target by a small number the board's descriptors define; a node answers
/// [`Applied::Unsupported`] for the kinds and targets it does not model.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Input {
    /// A key's edge.
    Key {
        /// Its index in the board's key set.
        id: u16,
        /// Pressed, or released.
        down: bool,
    },
    /// A plug moved (a charger, a headset, the SIM out of its holder) and left there.
    Plug {
        /// The plug's key: its index in the board's key set.
        id: u16,
        /// How it moves.
        how: PlugHow,
    },
    /// A switch set to a position: a lid, a slide, a keypad lock.
    Switch {
        /// The switch.
        id: u16,
        /// Its position (0: its rest — a lid closed).
        position: u8,
    },
    /// A stepped input turned: a wheel, a rocker.
    Step {
        /// The input.
        id: u16,
        /// The detents it turned, signed.
        detents: i16,
    },
    /// A pointer on a touch surface.
    Pointer {
        /// The surface.
        surface: u8,
        /// The contact, for a surface that follows several.
        contact: u8,
        /// Across, in the surface's own units.
        x: u16,
        /// Down, in the surface's own units.
        y: u16,
        /// Touching, or lifted.
        down: bool,
    },
    /// A sensor's reading set: below [`sensor::PARTS_FROM`] an A/D channel's, which the next conversion reads (a
    /// temperature, a battery's size line); from it a part's own setting ([`sensor`]'s ids: the compass's heading,
    /// field and turn, the thermometer's temperature), taken by the node that fits the part.
    Sensor {
        /// The converter's channel, or the setting's id.
        id: u16,
        /// The reading.
        value: u32,
    },
    /// An identified accessory put in or pulled out at the node's Pop-Port, by its identity word on the accessory line
    /// (class << 10, type << 5, version). Resolved against the line when applied: `In` replaces another, `Out` pulls
    /// only this one.
    Accessory {
        /// Its identity word.
        word: u16,
        /// How it moves.
        how: PlugHow,
    },
    /// A medium put in or taken out: a memory card.
    Medium {
        /// The node's medium ([`PhoneIo::medium`]'s index).
        slot: u16,
        /// In, or out.
        present: bool,
    },
}

impl Input {
    /// Whether what moves is known only when the input is applied (a plug's [`PlugHow::Toggle`], [`PlugHow::In`] or
    /// [`PlugHow::Out`], or an accessory), so a runner prints its line even where it silences a script's edges.
    #[must_use]
    pub const fn is_resolved(&self) -> bool {
        matches!(
            self,
            Input::Plug {
                how: PlugHow::Toggle | PlugHow::In | PlugHow::Out,
                ..
            } | Input::Accessory { .. }
        )
    }
}

/// What a node did with an [`Input`].
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Applied {
    /// Not this node's: it has no such key, plug or sensor, or does not model the kind.
    Unsupported,
    /// Its own, and nothing moved: a plug already where it was put, a holder with no card to take out.
    Nothing,
    /// Applied.
    Done {
        /// The runner's line for it (which wires moved, which way, at which step); `None`: no line.
        line: Option<String>,
    },
}

/// What a light is for, which decides what a frontend does with it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum LightKind {
    /// Behind a display: how bright its picture shows.
    Display,
    /// Behind the keys.
    Keypad,
    /// A light that signals: an indicator, a call or message light, side lights that flash to a ringing tone.
    Signal,
    /// A light to see by: a torch, a camera's flash.
    Torch,
    /// A light on a functional cover put on the phone.
    Cover,
}

/// One of a phone's lights as it is lit now ([`PhoneIo::lights`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Light {
    /// Its name on the board (`"display"`, `"keypad"`), used by a phone's face and skins; unique on the board,
    /// whichever node models it.
    pub id: &'static str,
    /// What it is for.
    pub kind: LightKind,
    /// How brightly it is lit: percent of its full level (0: dark).
    pub level: u8,
    /// Its sRGB colour at full level where the board gives one; `None`: white, or not given.
    pub rgb: Option<[u8; 3]>,
}

impl Light {
    /// The level of the first light of `kind` among `lights`; `None`: there is none.
    #[must_use]
    pub fn level_of(lights: &[Light], kind: LightKind) -> Option<u8> {
        lights.iter().find(|l| l.kind == kind).map(|l| l.level)
    }
}

/// One change of a light's level ([`PhoneIo::light_edges`]), so a reader that polls [`PhoneIo::lights`] does not miss a
/// flash shorter than its interval.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct LightEdge {
    /// The node's step count when the light changed.
    pub step: u64,
    /// The light ([`Light::id`]).
    pub light: &'static str,
    /// Its level from that step on, percent of its full level.
    pub level: u8,
}

/// The tone: whether any of the phone's sound is audible (the sound is in [`PhoneIo::sound`]'s streams). Every node
/// that sounds answers it for its own sound, and the phone's is on while any of theirs is ([`Panel::or`]). Its pitch is
/// a sound model's inspector view ([`names::SOUND_PITCH`](crate::inspect::names::SOUND_PITCH): the HLE mixer's loudest
/// voice), not part of the surface.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Tone {
    /// Something is audible.
    pub on: bool,
}

/// The vibra.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Vibra {
    /// It runs.
    pub on: bool,
    /// Its level, 0..15.
    pub level: u8,
}

/// The supply: the rails, the charger, the battery.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Supply {
    /// The rails are up: the processors have power.
    pub rails: bool,
    /// A charger is in.
    pub charger: bool,
    /// The charge switch passes the charger's current (a charger in, the switch closed).
    pub charging: bool,
    /// The battery voltage the phone measures by its default calibration, mV.
    pub battery_mv: u32,
    /// The cell's charge, ‰, when a cell is modelled; `None`: the voltage is pinned.
    pub cell_permille: Option<u32>,
}

/// The headset on the accessory connector.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Headset {
    /// A basic headset is in.
    pub present: bool,
    /// The button is held: the basic headset's, or that of an accessory that names itself.
    pub hook: bool,
}

/// The SIM holder.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub enum SimHolder {
    /// No card is in it.
    #[default]
    Empty,
    /// A card is in.
    In,
    /// A card is out of it (taken out while the phone runs).
    Out,
}

/// How a phone's buzzer sounds to the person: the host's choice between a buzzer part's two responses
/// ([`PhoneIo::set_buzzer_tone`]). The phone never hears it, so it isn't state: no snapshot and no replay holds it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub enum BuzzerTone {
    /// As it sounds behind the phone's case: the notes themselves clearly there.
    #[default]
    Soft,
    /// As such buzzers are measured on their own: thinner, loudest round the resonance.
    Bright,
}

/// The front panel: what a phone shows and holds besides its displays, lights and keys. A node gives the parts it
/// models ([`SurfaceParts`]) and `None` for the rest.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Panel {
    /// The outputs have power: the power manager keeps the phone on, as the outputs last followed it.
    pub powered: Option<bool>,
    /// The tone.
    pub tone: Option<Tone>,
    /// The vibra.
    pub vibra: Option<Vibra>,
    /// The rails, the charger and the battery.
    pub supply: Option<Supply>,
    /// The headset and its button.
    pub headset: Option<Headset>,
    /// The SIM holder.
    pub sim: Option<SimHolder>,
    /// The identified accessory on the Pop-Port's accessory line, by its identity word (class << 10, type << 5,
    /// version); `None`: nothing on it, or no such line (a phone made without its Pop-Port fitted).
    pub accessory: Option<u16>,
    /// Whether the USB cable is in; `None`: the phone has no USB connector.
    pub usb: Option<bool>,
    /// Whether the telephone is on, on a phone whose modem runs whether it is or not, by what the modem tells the other
    /// processor; `None`: it has told nothing since its reset, or the phone and its telephone are one.
    pub telephone: Option<bool>,
    /// Whether the phone's software has put its main display to sleep, by the last word on the display's port; `None`:
    /// the display does not tell that apart from its state after a reset.
    pub display_asleep: Option<bool>,
}

impl Panel {
    /// This panel, each part it lacks taken from `other`: how the machine combines its nodes' panels. The tone is on
    /// where either is. A board where two nodes answer another part is refused ([`SurfaceParts::twice`]), so nothing is
    /// chosen between answers or summed.
    #[must_use]
    pub fn or(self, other: Panel) -> Panel {
        Panel {
            powered: self.powered.or(other.powered),
            tone: match (self.tone, other.tone) {
                (Some(a), Some(b)) => Some(Tone { on: a.on || b.on }),
                (a, b) => a.or(b),
            },
            vibra: self.vibra.or(other.vibra),
            supply: self.supply.or(other.supply),
            headset: self.headset.or(other.headset),
            sim: self.sim.or(other.sim),
            accessory: self.accessory.or(other.accessory),
            usb: self.usb.or(other.usb),
            telephone: self.telephone.or(other.telephone),
            display_asleep: self.display_asleep.or(other.display_asleep),
        }
    }
}

/// The scalar parts of the surface a node answers ([`PhoneIo::answers`]), as bits: the [`Panel`]'s parts and the radio
/// the [`Network`] binds. A phone has one of each, so one node answers each; the tone alone is every node's that sounds
/// ([`Tone`]). The lists (lights, displays, media, streams) are not here: each node answers its own, and they
/// concatenate.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct SurfaceParts(u16);

impl SurfaceParts {
    /// No part.
    pub const NONE: SurfaceParts = SurfaceParts(0);
    /// Whether the outputs have power ([`Panel::powered`]).
    pub const POWERED: SurfaceParts = SurfaceParts(1 << 0);
    /// The tone ([`Panel::tone`]).
    pub const TONE: SurfaceParts = SurfaceParts(1 << 1);
    /// The vibra ([`Panel::vibra`]).
    pub const VIBRA: SurfaceParts = SurfaceParts(1 << 2);
    /// The supply ([`Panel::supply`]).
    pub const SUPPLY: SurfaceParts = SurfaceParts(1 << 3);
    /// The headset and its button ([`Panel::headset`]).
    pub const HEADSET: SurfaceParts = SurfaceParts(1 << 4);
    /// The SIM holder ([`Panel::sim`]).
    pub const SIM: SurfaceParts = SurfaceParts(1 << 5);
    /// The node whose radio camps on the world's network ([`Network`] is its view, read through the assembly).
    /// Declared, never read off the node.
    pub const NETWORK: SurfaceParts = SurfaceParts(1 << 6);

    /// Every part, with the name a refusal uses.
    pub const EACH: [(SurfaceParts, &'static str); 7] = [
        (SurfaceParts::POWERED, "the outputs' power"),
        (SurfaceParts::TONE, "the tone"),
        (SurfaceParts::VIBRA, "the vibra"),
        (SurfaceParts::SUPPLY, "the supply"),
        (SurfaceParts::HEADSET, "the headset"),
        (SurfaceParts::SIM, "the SIM holder"),
        (SurfaceParts::NETWORK, "the network"),
    ];

    /// Every part: a one-node phone's node, when it models them all.
    pub const ALL: SurfaceParts = SurfaceParts(0x7F);

    /// These parts and `other`'s.
    #[must_use]
    pub const fn with(self, other: SurfaceParts) -> SurfaceParts {
        SurfaceParts(self.0 | other.0)
    }

    /// Whether every part of `parts` is among these.
    #[must_use]
    pub const fn has(self, parts: SurfaceParts) -> bool {
        self.0 & parts.0 == parts.0
    }

    /// The parts `node` answers when read now, which its [`PhoneIo::answers`] must declare (a node's tests check they
    /// agree): the panel parts its read gives, plus [`SurfaceParts::NETWORK`] as declared (nothing to read off the
    /// node).
    #[must_use]
    pub fn of<N: PhoneIo + ?Sized>(node: &N) -> SurfaceParts {
        let p = node.panel();
        let answered = [
            p.powered.is_some(),
            p.tone.is_some(),
            p.vibra.is_some(),
            p.supply.is_some(),
            p.headset.is_some(),
            p.sim.is_some(),
            node.answers().has(SurfaceParts::NETWORK),
        ];
        SurfaceParts::EACH
            .iter()
            .zip(answered)
            .filter(|(_, is)| *is)
            .fold(SurfaceParts::NONE, |all, ((part, _), _)| all.with(*part))
    }

    /// The first of `answers` (the nodes' declarations, in node order) that declares `part`.
    #[must_use]
    pub fn answering(answers: &[SurfaceParts], part: SurfaceParts) -> Option<usize> {
        answers.iter().position(|a| a.has(part))
    }

    /// The first part (in [`SurfaceParts::EACH`] order) that two of `answers` declare, with its name and the two nodes;
    /// `None` when each part has at most one answer, as a board's surface must. The tone may have several ([`Tone`]).
    #[must_use]
    pub fn twice(answers: &[SurfaceParts]) -> Option<(SurfaceParts, &'static str, usize, usize)> {
        let one = SurfaceParts::EACH
            .iter()
            .filter(|(part, _)| *part != SurfaceParts::TONE);
        let mut twice = one.filter_map(|&(part, name)| {
            let mut who = answers.iter().enumerate().filter(|(_, a)| a.has(part)).map(|(i, _)| i);
            Some((part, name, who.next()?, who.next()?))
        });
        twice.next()
    }
}

/// A call, as a person sees it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub enum Call {
    /// No call.
    #[default]
    None,
    /// A call for the phone is ringing.
    Ringing,
    /// The phone is calling out.
    Calling,
    /// A call is up.
    Active,
    /// A call is up and the phone has it on hold.
    Held,
    /// The call is being cleared.
    Clearing,
}

/// What became of the last request for the phone's position.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub enum PositionRequest {
    /// There was none.
    #[default]
    None,
    /// It waits for the phone, or for its user.
    Waits,
    /// The user allowed it.
    Allowed,
    /// The user refused it.
    Refused,
    /// The phone told its user.
    Shown,
    /// Nobody answered, which allows it.
    NobodyAllowed,
    /// Nobody answered, which refuses it.
    NobodyRefused,
    /// The phone was not reached, or went away.
    Unreached,
    /// The phone's software takes none.
    NotTaken,
}

/// The network as the phone's radio has it.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Network {
    /// A cell is up for the phone to camp on.
    pub cell: bool,
    /// The phone registered with it (a location update accepted).
    pub registered: bool,
    /// What the phone receives, dBm.
    pub rx_dbm: i32,
    /// The cell's name.
    pub name: String,
    /// The call.
    pub call: Call,
    /// The other party's number.
    pub peer: String,
    /// The other call beside it: waiting, being made, or on hold.
    pub other: Call,
    /// Its other party's number.
    pub other_peer: String,
    /// Calls for the phone that the network gave up since it began, as the phone never answered its page.
    pub calls_lost: u32,
    /// Whether the network can ask the phone for its position: false where it sends no such request, or the phone told
    /// it that its software takes none; `None` until the phone told.
    pub takes_positions: Option<bool>,
    /// Whether what is sent for the phone's programs (a business card, settings) now waits on the network until they are
    /// up.
    pub programs_wait: bool,
    /// Whether the phone has yet to hear a time the network was given while it ran.
    pub time_due: bool,
    /// Whether the phone has a data connection.
    pub data: bool,
    /// What became of the last such request.
    pub position: PositionRequest,
}

/// The pixels a frame source holds.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum PixelFormat {
    /// 12 bits a pixel, 4-4-4, in the low bits of a 16-bit cell.
    Rgb444,
    /// 16 bits a pixel, 5-6-5.
    Rgb565,
}

/// A display as its node serves it between steps: a frame source, such as a display controller's RAM behind its glass.
pub trait FrameSource {
    /// The visible picture's size: (columns, rows).
    fn size(&self) -> (u16, u16);
    /// Changes whenever the visible picture may have changed (equal: nothing did).
    fn generation(&self) -> u64;
    /// The pixel format it holds.
    fn format(&self) -> PixelFormat;
    /// The visible picture as the glass shows it, RGB888 rows into `out`; false when `out` is short.
    fn rgb888(&self, out: &mut [u8]) -> bool;
    /// Where the firmware's frame lies in the visible picture: its first column and row there, its columns and rows.
    /// A scenario script's regions are read in the frame's coordinates, so a script reads alike on a view that shows a
    /// border round the frame. The whole picture by default.
    fn frame_rect(&self) -> [u16; 4] {
        let (cols, rows) = self.size();
        [0, 0, cols, rows]
    }
}

/// A node's part of the user's surface; the assembly's `AnyNode` forwards it. All of it runs between steps: the read
/// side changes nothing, the control side acts at once.
///
/// Each method defaults to what a node without that part gives: no parts, empty lists, nothing done, `None`, 0, or
/// `false` (refused). Lists are pushed onto `out` in the node's order, and the machine concatenates its nodes' lists.
/// An index (display, medium, stream, microphone, camera, port) past the node's last, or a switch it lacks, gets the
/// same answer as the default.
pub trait PhoneIo {
    /// The scalar parts this node answers, fixed when it is built: those [`PhoneIo::panel`] gives `Some` for, and
    /// [`SurfaceParts::NETWORK`] where its radio binds the world's network.
    fn answers(&self) -> SurfaceParts {
        SurfaceParts::NONE
    }

    /// The panel parts this node models.
    fn panel(&self) -> Panel {
        Panel::default()
    }

    /// The lights this node models, as lit now.
    fn lights(&self, out: &mut Vec<Light>) {
        let _ = out;
    }

    /// Drains this node's light changes since the last drain, oldest first, so a reader polling [`PhoneIo::lights`]
    /// every few milliseconds does not miss a flash. A change is recorded when a light's input is written, never by a
    /// look every step.
    ///
    /// The record is not state: nothing of it is saved or replayed, and [`PhoneIo::lights`] answers the same whether
    /// anything drains or not. A node keeps a bounded number and drops the oldest first, so a reader that never drains
    /// costs nothing more.
    fn light_edges(&mut self, out: &mut Vec<LightEdge>) {
        let _ = out;
    }

    /// How many displays this node serves.
    fn displays(&self) -> usize {
        0
    }

    /// Display `i`, as a frame source.
    fn display(&self, i: usize) -> Option<&dyn FrameSource> {
        let _ = i;
        None
    }

    /// How many media this node holds.
    fn media(&self) -> usize {
        0
    }

    /// Medium `i` as held now.
    fn medium(&self, i: usize) -> Option<MediaView<'_>> {
        let _ = i;
        None
    }

    // --- the streams, each a list with its format --------------------------------------------------------------------

    /// How many sound streams this node renders.
    fn sounds(&self) -> usize {
        0
    }

    /// Sound stream `i`: its name and format.
    fn sound(&self, i: usize) -> Option<SoundStream> {
        let _ = i;
        None
    }

    /// How many microphones this node has.
    fn microphones(&self) -> usize {
        0
    }

    /// Microphone `i` as it is now: its name, format and live stream.
    fn microphone(&self, i: usize) -> Option<Microphone> {
        let _ = i;
        None
    }

    /// How many cameras this node has.
    fn cameras(&self) -> usize {
        0
    }

    /// Camera `i`: its name and its sensor's raster.
    fn camera(&self, i: usize) -> Option<Camera> {
        let _ = i;
        None
    }

    /// Applies `input` now (item 17's inputs, or a scripted user's poll): the node resolves the key, plug or sensor it
    /// names to its wires and moves them, and its raises act at once. Its prints go to its diagnostics; the runner's
    /// line comes back in [`Applied::Done`]. [`Applied::Unsupported`] for what the node does not have.
    fn input(&mut self, input: &Input) -> Applied {
        let _ = input;
        Applied::Unsupported
    }

    /// The position of switch `id` now ([`Input::Switch`]): the machine's own state, so a snapshot brings it back. `None`
    /// for a switch the node does not have.
    fn switch(&self, id: u16) -> Option<u8> {
        let _ = id;
        None
    }

    /// How long this node's processor has stood waiting since the node was built, for an interrupt, with its clock
    /// stopped or in reset, microseconds of machine time: what a host judges by whether the phone rests. A count, not
    /// state: nothing of it is saved or replayed. `None` for a node that does not count it.
    fn waited_us(&self) -> Option<u64> {
        None
    }

    /// How often this node's DSP has left out an instruction whose effect is not known ([`Switch::DspLeavesOut`]) since
    /// the machine's start: what a host tells the user by that a sound or a film may be wrong. It is part of the node's
    /// saved state, so a phone opened from a snapshot still tells it. `None` for a node whose DSP leaves nothing out.
    fn left_out(&self) -> Option<u64> {
        None
    }

    /// Whether this node ended the run because the DSP that makes the phone's sounds stopped for good: what a host says
    /// in words, beside the report. No state: a run that has ended is not saved.
    fn sound_stopped(&self) -> bool {
        false
    }

    // --- the outputs' cadence and the sound (item 17) ----------------------------------------------------------------

    /// Brings the outputs (lights, vibra, tone) up to now: item 17's outputs, and every iteration while the phone is
    /// off. Their prints go to the node's diagnostics.
    fn tick_outputs(&mut self) {}

    /// Renders sound stream `stream` to now, handing each block to `sink` in the stream's format.
    fn render_sound(&mut self, stream: usize, sink: &mut dyn FnMut(&[i16])) {
        let _ = (stream, sink);
    }

    /// The samples stream `stream` has rendered since the node was built.
    fn sound_samples(&self, stream: usize) -> u64 {
        let _ = stream;
        0
    }

    // --- host links by port ------------------------------------------------------------------------------------------

    /// The host ports (where a host link plugs in); a port's index here is its `port` number below.
    fn host_ports(&self, out: &mut Vec<HostPort>) {
        let _ = out;
    }

    /// Puts `bytes` on port `port`'s line into the phone (a [`PortKind::Uart`]'s receive line); returns how many it
    /// took.
    fn port_send(&mut self, port: usize, bytes: &[u8]) -> usize {
        let _ = (port, bytes);
        0
    }

    /// Takes the bytes the phone sent out of port `port` into `out`, oldest first; returns how many.
    fn port_recv(&mut self, port: usize, out: &mut [u8]) -> usize {
        let _ = (port, out);
        0
    }

    /// The bytes given to port `port` that the phone has not taken in yet.
    fn port_pending(&self, port: usize) -> u32 {
        let _ = port;
        0
    }

    /// Whether anybody at port `port`'s far end can meet the phone now: a cable's port always, an infrared's while the
    /// phone has it on, a radio's once the phone itself is on the air.
    fn port_live(&self, port: usize) -> bool {
        let _ = port;
        true
    }

    // --- the built-in sounds -----------------------------------------------------------------------------------------

    /// The built-in sounds (by SHA-256) this node's consumers asked for that the host has not been asked for yet, each
    /// once. `ngfxe_sounds::find` says what each is.
    fn sound_wants(&mut self, out: &mut Vec<[u8; 32]>) {
        let _ = out;
    }

    /// Every built-in sound this node's state calls for now, or asked for and was not given. Called after a load, so
    /// the host answers before the restored machine's first step and it hears what the unbroken run heard.
    fn sounds_waiting(&mut self, out: &mut Vec<[u8; 32]>) {
        let _ = out;
    }

    /// The host's answer: `content` is the built-in sound `sha256` (the caller checked its digest), given to what asked
    /// for it and heard from now on; never state. False when nothing here waits for it.
    fn sound_supply(&mut self, sha256: [u8; 32], content: &SoundContent) -> bool {
        let _ = (sha256, content);
        false
    }

    // --- the microphones ---------------------------------------------------------------------------------------------

    /// Makes microphone `mic` live (it hears the host's sound, pushed in guest time by [`PhoneIo::mic_push`]) or, with
    /// `false`, returns it to its own sound.
    fn set_mic_live(&mut self, mic: usize, live: bool) -> bool {
        let _ = (mic, live);
        false
    }

    /// Queues the host's samples, in microphone `mic`'s format, in its live stream at the machine's time; `target` is
    /// the latency the queue keeps, in samples. False when the microphone is not live.
    fn mic_push(&mut self, mic: usize, samples: &[i16], target: u64) -> bool {
        let _ = (mic, samples, target);
        false
    }

    /// Restarts microphone `mic`'s live stream, keeping its counters (after a restore, what was queued belongs to
    /// another time).
    fn mic_restart(&mut self, mic: usize) {
        let _ = mic;
    }

    /// Microphone `mic`'s level for a host's meter: the loudest sample the phone read from it since the host last
    /// asked (0 to 32,768, whatever sound it hears). Asking resets it; never state.
    fn mic_level(&self, mic: usize) -> Option<u16> {
        let _ = mic;
        None
    }

    // --- the RTC -----------------------------------------------------------------------------------------------------

    /// The RTC's backup domain now, which a kept phone saves beside its media.
    fn rtc(&self) -> Option<RtcBackup> {
        None
    }

    // --- the SIM card ------------------------------------------------------------------------------------------------

    /// A number that is another after each change of the memory card in its slot; `None` for an empty slot, or a node without
    /// one. It counts nothing a machine does: a restored machine's starts again.
    fn memory_card_changes(&self) -> Option<u64> {
        None
    }

    /// The memory card in its slot now, whose file a kept phone has beside its media; `None` as for
    /// [`PhoneIo::memory_card_changes`]. It shares its sectors with the card in the machine until that writes them.
    fn memory_card(&self) -> Option<ngfxe_card::Image> {
        None
    }

    /// A number that is another after each change of the node's DiskOnChip; `None` for a node without one. It counts nothing a
    /// machine does: a restored machine's starts again.
    fn disk_changes(&self) -> Option<u64> {
        None
    }

    /// The node's DiskOnChip now, whose file a kept phone has beside its other media; `None` as for
    /// [`PhoneIo::disk_changes`]. It shares its blocks with the chip in the machine until that writes them.
    fn disk(&self) -> Option<ngfxe_card::disk::Disk> {
        None
    }

    /// What is on the card in the SIM holder now, in the card's own form, which a kept phone saves beside its media;
    /// `None` for an empty holder, or a node without one.
    fn sim_card(&self) -> Option<Vec<u8>> {
        None
    }

    /// Lays what [`PhoneIo::sim_card`] gave of an earlier session on the card in the holder, before the phone first
    /// reads it. False where there is no card to lay it on.
    ///
    /// # Errors
    ///
    /// Why the bytes are not a card's; the card is then as it was made.
    fn lay_sim_card(&mut self, kept: &[u8]) -> Result<bool, &'static str> {
        let _ = kept;
        Ok(false)
    }

    // --- the cameras' scenes -----------------------------------------------------------------------------------------

    /// Puts `scene` in front of camera `camera`'s lens (a live frame, or its built-in scene again).
    fn set_camera_scene(&mut self, camera: usize, scene: CameraScene) -> bool {
        let _ = (camera, scene);
        false
    }

    /// How many pictures camera `camera` has taken since the node was built (whether a live frame was read).
    fn camera_reads(&self, camera: usize) -> u64 {
        let _ = camera;
        0
    }

    /// Whether the pictures camera `camera` gives now have a photo's size. A viewfinder's and a film's are smaller, so
    /// a run of large ones is no program showing what the camera sees. `false` where a node doesn't tell them apart.
    fn camera_large(&self, camera: usize) -> bool {
        let _ = camera;
        false
    }

    /// Renders what is in front of camera `camera`'s lens as its next picture would show it, at `width × height` into
    /// `rgb` (RGB888): a host's preview, read only. False for a buffer of another size.
    fn camera_preview(&self, camera: usize, width: u32, height: u32, rgb: &mut [u8]) -> bool {
        let _ = (camera, width, height, rgb);
        false
    }

    // --- the buzzer --------------------------------------------------------------------------------------------------

    /// How the node's buzzer sounds; `None` for a node without one whose sound is described.
    fn buzzer_tone(&self) -> Option<BuzzerTone> {
        None
    }

    /// Makes the buzzer sound as `tone` says, at once, in the middle of a note too; `false` without one. The machine is
    /// the same either way.
    fn set_buzzer_tone(&mut self, tone: BuzzerTone) -> bool {
        let _ = tone;
        false
    }

    // --- the speed and debug switches --------------------------------------------------------------------------------

    /// The node's speed switches by name: each makes the run faster without changing it, and is on by default.
    fn speed_switches(&self) -> &'static [&'static str] {
        &[]
    }

    /// Additional speed switches the app should enable for this node when the host has no explicit setting.
    /// The node as built and a session opened outside the app keep their ordinary defaults.
    fn app_speed_switches(&self) -> &'static [&'static str] {
        &[]
    }

    /// Turns speed switch `name` on or off; the machine is the same either way.
    fn set_speed(&mut self, name: &str, on: bool) -> bool {
        let _ = (name, on);
        false
    }

    /// Sets `switch` (an instrument's or a debugging aid's).
    fn set_switch(&mut self, switch: Switch) -> bool {
        let _ = switch;
        false
    }

    // --- the translators' caches (not state) -------------------------------------------------------------------------

    /// Gives up its translators with what they made ([`XlatCaches`](crate::xlat::XlatCaches): their blocks, executors
    /// and code) for another machine of this process or worker; it interprets after. `None` without translators.
    fn take_xlat_caches(&mut self) -> Option<crate::xlat::XlatCaches> {
        None
    }

    /// Takes the translators another machine gave up in place of its own, each block checked by content at its next
    /// entry and run from there whatever the hot count, the start and the declines say; set as its own were. Given back
    /// where it takes none (another node's, or no translator here).
    ///
    /// # Errors
    ///
    /// The caches, given back.
    fn put_xlat_caches(&mut self, caches: crate::xlat::XlatCaches) -> Result<(), crate::xlat::XlatCaches> {
        Err(caches)
    }

    /// Its translators' makings and compiles in flight (none by default).
    fn xlat_queued(&self) -> usize {
        0
    }

    /// Waits up to `budget_us` microseconds for its translators' makings in flight, where they can be waited for
    /// (natively, each translator's compiler threads; in the browser it takes in what is done and waits for nothing),
    /// and takes in what is done. Returns the makings still in flight.
    fn xlat_settle(&mut self, budget_us: u64) -> usize {
        let _ = budget_us;
        0
    }

    /// Its translators keep a record of each block they make from now on, for a store kept between runs (`true`), or
    /// stop. Nothing by default.
    fn set_xlat_recording(&mut self, on: bool) {
        let _ = on;
    }

    /// How many records its translators hold for a store ([`PhoneIo::xlat_store`]), counted without making them: a host
    /// writes the store again only when it grew. None by default.
    fn xlat_records(&self) -> usize {
        0
    }

    /// The store of its translators' blocks ([`crate::xlat::store`]) under `key` (the build writing it, the firmware,
    /// the target): each translator's records of the blocks it holds and kept records of. `None` without translators
    /// (by default).
    fn xlat_store(&self, key: &crate::xlat::store::Key) -> Option<Vec<u8>> {
        let _ = key;
        None
    }

    /// Takes a store a node of its kind wrote under `key` ([`PhoneIo::xlat_store`]): each translator's records compiled
    /// as its processor meets code and checked by content at their first entry.
    ///
    /// # Errors
    ///
    /// Why it was not taken, in words (another build's, other firmware's, another target's, another kind of phone's,
    /// damaged or cut short, no translator here): the translators start cold. No translator by default.
    fn put_xlat_store(&mut self, bytes: &[u8], key: &crate::xlat::store::Key) -> Result<(), &'static str> {
        let _ = (bytes, key);
        Err(crate::xlat::store::NO_TRANSLATOR)
    }

    // --- the report --------------------------------------------------------------------------------------------------

    /// Pushes part `ask` of the node's report onto `out` as sections, in their fixed order.
    fn report(&mut self, ask: &ReportAsk<'_>, out: &mut Vec<ReportSection>) {
        let _ = (ask, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A node that answers the parts it is told to, each marked with its own number.
    struct Part(u32, SurfaceParts);

    impl PhoneIo for Part {
        fn answers(&self) -> SurfaceParts {
            self.1
        }
        fn panel(&self) -> Panel {
            let n = self.0;
            let has = |part| self.1.has(part);
            Panel {
                powered: has(SurfaceParts::POWERED).then_some(n == 0),
                tone: has(SurfaceParts::TONE).then_some(Tone { on: n == 1 }),
                vibra: has(SurfaceParts::VIBRA).then_some(Vibra { on: n == 1, level: 0 }),
                supply: has(SurfaceParts::SUPPLY).then_some(Supply {
                    battery_mv: n,
                    ..Supply::default()
                }),
                headset: has(SurfaceParts::HEADSET).then_some(Headset {
                    present: n == 1,
                    hook: false,
                }),
                sim: has(SurfaceParts::SIM).then_some(if n == 0 { SimHolder::In } else { SimHolder::Out }),
                accessory: None,
                usb: None,
                telephone: None,
                display_asleep: None,
            }
        }
    }

    /// Every part of the panel.
    const PANEL: SurfaceParts = SurfaceParts::POWERED
        .with(SurfaceParts::TONE)
        .with(SurfaceParts::VIBRA)
        .with(SurfaceParts::SUPPLY)
        .with(SurfaceParts::HEADSET)
        .with(SurfaceParts::SIM);

    /// A node has no light and records no change of one until it says so: the lists' defaults.
    #[test]
    fn a_node_has_no_lights_by_default() {
        let mut n = Part(0, SurfaceParts::NONE);
        let (mut lights, mut edges) = (Vec::new(), Vec::new());
        n.lights(&mut lights);
        n.light_edges(&mut edges);
        assert!(lights.is_empty() && edges.is_empty());
        // the first light of a kind is the one a frontend with one field for it shows
        let l = |id, kind, level| Light {
            id,
            kind,
            level,
            rgb: None,
        };
        let three = [
            l("keypad", LightKind::Keypad, 40),
            l("display", LightKind::Display, 100),
            l("sub", LightKind::Display, 7),
        ];
        assert_eq!(Light::level_of(&three, LightKind::Display), Some(100));
        assert_eq!(Light::level_of(&three, LightKind::Keypad), Some(40));
        assert_eq!(Light::level_of(&three, LightKind::Torch), None);
    }

    /// A node answers no input until it says which it has: the control side's default.
    #[test]
    fn a_node_answers_no_input_by_default() {
        let mut n = Part(0, PANEL);
        for input in [
            Input::Key { id: 0, down: true },
            Input::Plug {
                id: 0,
                how: PlugHow::Toggle,
            },
            Input::Switch { id: 0, position: 1 },
            Input::Step { id: 0, detents: 1 },
            Input::Pointer {
                surface: 0,
                contact: 0,
                x: 1,
                y: 2,
                down: true,
            },
            Input::Sensor { id: 0, value: 5 },
            Input::Medium { slot: 0, present: true },
        ] {
            assert_eq!(n.input(&input), Applied::Unsupported, "{input:?}");
        }
    }

    /// A node has no control side until it says so: every control method's default refuses, or does nothing.
    #[test]
    fn a_node_refuses_every_control_by_default() {
        struct Bare;
        impl PhoneIo for Bare {}
        let mut n = Bare;
        n.tick_outputs();
        n.mic_restart(0);
        let mut blocks = 0;
        n.render_sound(0, &mut |_| blocks += 1);
        let (mut ports, mut wants, mut sections) = (Vec::new(), Vec::new(), Vec::new());
        n.host_ports(&mut ports);
        n.sound_wants(&mut wants);
        n.report(&ReportAsk::Folds, &mut sections);
        assert_eq!(
            (blocks, n.sound_samples(0), ports.len(), wants.len(), sections.len()),
            (0, 0, 0, 0, 0)
        );
        // no stream of any kind: the lists' defaults
        assert_eq!((n.sounds(), n.microphones(), n.cameras()), (0, 0, 0));
        assert_eq!((n.sound(0), n.microphone(0), n.camera(0)), (None, None, None));
        assert_eq!(
            (n.port_send(0, b"x"), n.port_recv(0, &mut [0; 4]), n.port_pending(0)),
            (0, 0, 0)
        );
        assert!(n.port_live(0), "a cable's");
        assert_eq!((n.switch(0), n.waited_us(), n.left_out()), (None, None, None));
        assert!(!n.sound_supply([0; 32], &SoundContent::Frames(alloc::sync::Arc::from([0u8; 1]))));
        assert!(!n.set_mic_live(0, true) && !n.mic_push(0, &[0; 8], 480));
        assert_eq!((n.rtc(), n.camera_reads(0)), (None, 0));
        assert_eq!((n.sim_card(), n.lay_sim_card(b"")), (None, Ok(false)));
        assert!(!n.set_camera_scene(0, CameraScene::Pattern));
        assert!(n.buzzer_tone().is_none() && !n.set_buzzer_tone(BuzzerTone::Bright));
        assert!(n.speed_switches().is_empty() && !n.set_speed("anything", false));
        assert!(n.app_speed_switches().is_empty());
        assert!(!n.set_switch(Switch::RewindTriggers(true)) && !n.set_switch(Switch::SwiNop));
        // a picture holds its pixels, or is no picture
        assert_eq!(
            CameraScene::picture("p", 2, 1, alloc::vec![0; 6]).map(|s| s.name().len()),
            Some(1)
        );
        assert_eq!(CameraScene::picture("p", 2, 1, alloc::vec![0; 5]), None);
        assert_eq!(CameraScene::Pattern.name(), "pattern");
    }

    /// A node's declaration is what it answers when read; a part two nodes declare is found, by its name and the two.
    #[test]
    fn a_part_has_one_answer() {
        let n = Part(1, PANEL);
        assert_eq!(n.answers(), SurfaceParts::of(&n));
        assert!(!n.answers().has(SurfaceParts::NETWORK));
        assert!(
            SurfaceParts::ALL.has(n.answers()) && SurfaceParts::NONE.with(SurfaceParts::SIM).has(SurfaceParts::SIM)
        );
        assert_eq!(
            SurfaceParts::EACH
                .iter()
                .fold(SurfaceParts::NONE, |all, (p, _)| all.with(*p)),
            SurfaceParts::ALL
        );
        // a node that answers nothing declares nothing: the default
        struct Bare;
        impl PhoneIo for Bare {}
        assert_eq!(
            (Bare.answers(), SurfaceParts::of(&Bare)),
            (SurfaceParts::NONE, SurfaceParts::NONE)
        );
        // a modem node with the power chip, an application node with the tone: each part once
        let cmt = SurfaceParts::SUPPLY
            .with(SurfaceParts::SIM)
            .with(SurfaceParts::NETWORK)
            .with(SurfaceParts::VIBRA);
        let ape = SurfaceParts::TONE;
        assert_eq!(SurfaceParts::twice(&[cmt, ape]), None);
        assert_eq!(SurfaceParts::answering(&[cmt, ape], SurfaceParts::SUPPLY), Some(0));
        assert_eq!(SurfaceParts::answering(&[cmt, ape], SurfaceParts::TONE), Some(1));
        assert_eq!(SurfaceParts::answering(&[cmt, ape], SurfaceParts::HEADSET), None);
        // both declare the vibra: what a board is refused for, named
        let both = ape.with(SurfaceParts::VIBRA);
        assert_eq!(
            SurfaceParts::twice(&[cmt, both, SurfaceParts::NONE]),
            Some((SurfaceParts::VIBRA, "the vibra", 0, 1))
        );
        assert_eq!(
            SurfaceParts::twice(&[SurfaceParts::NONE, both, cmt]).map(|t| (t.2, t.3)),
            Some((1, 2))
        );
        // the tone is each node's that sounds
        assert_eq!(SurfaceParts::twice(&[cmt.with(SurfaceParts::TONE), ape]), None);
    }

    /// Any node that sounds has the phone's tone on, in either order; a node without one changes nothing.
    #[test]
    fn the_tone_is_on_while_any_node_sounds() {
        // the node numbered 1 sounds
        let node = |n| Part(n, SurfaceParts::TONE).panel();
        let on = |p: Panel| p.tone.map(|t| t.on);
        assert_eq!(on(node(0).or(node(2))), Some(false));
        assert_eq!(on(node(0).or(node(1))), Some(true));
        assert_eq!(on(node(1).or(node(0))), Some(true));
        let none = Part(3, SurfaceParts::NONE).panel();
        assert_eq!((on(none.or(node(1))), on(node(0).or(none))), (Some(true), Some(false)));
        assert_eq!(on(none.or(none)), None);
    }

    /// A two-node phone: a modem node (0) answers what hangs on its power chip (the outputs' power, the vibra, the
    /// headset, the supply, the SIM holder) and an application node (1) the sound. Each part of the combined panel
    /// comes from the node that answers it, in either order; a part no node answers is absent.
    #[test]
    fn each_part_is_read_from_the_node_that_answers_it() {
        let modem = SurfaceParts::POWERED
            .with(SurfaceParts::VIBRA)
            .with(SurfaceParts::HEADSET)
            .with(SurfaceParts::SUPPLY)
            .with(SurfaceParts::SIM);
        let (cmt, ape) = (Part(0, modem), Part(1, SurfaceParts::TONE));
        let p = cmt.panel().or(ape.panel());
        assert_eq!(p.tone, Some(Tone { on: true }));
        assert_eq!((p.powered, p.vibra.map(|v| v.on)), (Some(true), Some(false)));
        assert_eq!(p.headset.map(|h| h.present), Some(false));
        assert_eq!(p.supply.map(|s| s.battery_mv), Some(0));
        assert_eq!(p.sim, Some(SimHolder::In));
        // the nodes' order is nothing: no index says who answers
        assert_eq!(ape.panel().or(cmt.panel()), p);
        // what neither answers is not there; one node's panel is its own, whole
        let q = Part(0, SurfaceParts::SUPPLY)
            .panel()
            .or(Part(1, SurfaceParts::NONE).panel());
        assert!(q.supply.is_some() && q.tone.is_none() && q.sim.is_none() && q.powered.is_none());
        assert_eq!(Panel::default().or(cmt.panel()), cmt.panel());
        // were a board not refused for it, the first answer would stand: nothing is summed
        let two = Part(0, SurfaceParts::SUPPLY)
            .panel()
            .or(Part(9, SurfaceParts::SUPPLY).panel());
        assert_eq!(two.supply.map(|s| s.battery_mv), Some(0));
    }
}
