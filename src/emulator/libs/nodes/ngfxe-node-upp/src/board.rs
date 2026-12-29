// SPDX-License-Identifier: MPL-2.0

//! The board as the node builds it (`docs/architecture/overview.md#descriptor-rule`): the descriptors the catalogue
//! resolved (`ngfxe_catalogue::Resolved`) turned into the plain facts the node configures its models from
//! ([`BoardFacts`]). A model never sees a descriptor; this is where a [`Fact`] becomes a number.
//!
//! Every fact the machine needs is required: an unknown one refuses the board with the descriptor's reason
//! ([`Missing`]); a contested one gives its chosen candidate. A part the node cannot model where it sits is refused
//! too: two parts at one attachment point, a package without the die its point decodes, an SDRAM die, a companion with
//! no register model.
//!
//! [`board_facts`] converts the self-test wiring once per call into an owned [`PinWiring`], which the machine's
//! [`StWire`](ngfxe_ip_upp::stwire::StWire) holds and drops with it.

mod dsp;
mod keys;
mod parts;
mod wiring;
mod xbus;

use dsp::dsp_map;
use keys::keys;
use parts::{camera, compass, fm, gauge, headset_amp, ir, lights, memory, outputs, pack, panels, rf, speaker_amp};
use wiring::wiring;
use xbus::{start_ms, xbus};

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use ngfxe_desc::companion::uem::{
    LightOutput, LightRouting, RadioRef, SoundOutput, StatusBits, UemSetup, UemThermometer, VolumeRef,
};
use ngfxe_desc::light::{LightSource, PmicLight};
use ngfxe_desc::soc::upp::{UppPoint, UppRevFacts};
use ngfxe_desc::{
    Attach, BatteryPack, Board, BusKind, BuzzerPart, BuzzerPoint, Companion, CompanionSetup, ConnectorKind,
    DmaLocalMap, Endpoint, Fact, FactValue, Fitment, KeyWire, LinkKind, MemPackage, NetRole, Node, NorDie, Part,
    PartRef, PmicInput, PointAt, RamKind, ResolvedNode, RheaMap, SiliconRev,
};
use ngfxe_emu_core::surface::BuzzerTone;
use ngfxe_ip_upp::stwire::{PinWiring, PwCond, PwLine, PwLoop, PwNet};
use ngfxe_part_display::LcdView;
use ngfxe_part_mem::nor::geometry::NOR_MAX_REGIONS;
use ngfxe_part_mem::nor::{NorGeometry, NorJedec, NorRegion, NorTiming};
use ngfxe_pmic_uem::Backend;
use ngfxe_pmic_uem::level::{self, Output, SoundOut};

use crate::outputs::LightRow;

/// The Lead3 subsystem's window and bank facts, which [`DspMapFacts`] is written in.
pub use ngfxe_subsys_lead3::fabric::{DspBankFacts, DspBankMove, DspWin};

/// A memory window: `bytes` from `base`.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct MemWin {
    /// The first address.
    pub base: u32,
    /// Its size in bytes.
    pub bytes: u32,
}

/// The UIF's LCD link to the display module.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct LcdLink {
    /// The GenIO line on the module's reset input.
    pub reset_genio: u8,
    /// The controller cells the glass shows.
    pub view: LcdView,
}

/// The camera on the UIF camera port.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct CameraFacts {
    /// The accelerator's model key (`"stv0900-3"`), not its part id.
    pub hwa: &'static str,
    /// The sensor's width in pixels.
    pub sensor_w: u16,
    /// Its height in pixels.
    pub sensor_h: u16,
    /// The GenIO line on the accelerator's CE and the sensor's XSHUTDOWN.
    pub ce_genio: u8,
}

/// The FM tuner's three-wire bus and status interface.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct FmFacts {
    /// The GenIO line on W/R.
    pub wr: u8,
    /// The GenIO line on CLOCK.
    pub clk: u8,
    /// The GenIO line on DATA.
    pub data: u8,
    /// The tuner and its status interface.
    pub model: FmModel,
}

/// The FM tuners fitted to UPP boards.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum FmModel {
    /// The TEA5757's separate MO/ST output.
    Tea5757 {
        /// GenIO pin on MO/ST.
        status_pin: u8,
        /// External reference clock rate in Hz.
        reference_hz: core::num::NonZeroU32,
    },
    /// The TEA5767 embeds the status in its serial read frame.
    Tea5767 {
        /// The W/R level that opens a write frame.
        write_level: bool,
        /// The read frame's status bytes 3 and 4 off the air.
        status: [u8; 2],
    },
}

/// The IrDA transceiver on the UPP's IR lines.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct IrFacts {
    /// Its parts-list name.
    pub part: &'static str,
    /// The GenIO line on its SD / PWDWN input.
    pub sd_genio: u8,
    /// Whether SD = 1 shuts it down.
    pub sd_active_high: bool,
}

/// The inter-processor UART's lines at the node.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct XbusPins {
    /// The request to send: the GenIO pin the node drives low while it can receive.
    pub rts: u8,
    /// The clear to send: the GenIO pin on the far end's request.
    pub cts: u8,
    /// The line that wakes the far end: a UIF port and its bit.
    pub wake_out: (u8, u8),
    /// The line the far end wakes the node by: a UIF port and its bit.
    pub wake_in: (u8, u8),
    /// The power chip's reset line holds the far end too.
    pub purx: bool,
    /// The voice bus is on the DSP's serial port.
    pub voice: bool,
}

/// A loudspeaker amplifier on a GenIO line, with the level the mix plays its path at.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct SpeakerAmp {
    /// The GenIO line on its shutdown input: on while it is high.
    pub shutdown_genio: u8,
    /// How much louder the mix plays the sound while it is on, Q16 ([`ngfxe_desc::AmplifierPart::level_q16`]).
    pub level_q16: u32,
}

/// A thermometer on the power chip's A/D.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct ThermometerFacts {
    /// The channel on the divider's supply end.
    pub supply_channel: u8,
    /// The channel on the NTC's end.
    pub sense_channel: u8,
    /// The divider, the NTC and the supply end's reading.
    pub ntc: ngfxe_part_sensor::NtcConfig,
}

/// A compass's converter on the CBUS master beside the power chip.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct CompassFacts {
    /// Its parts-list name.
    pub part: &'static str,
    /// Its model key (`magic`).
    pub model: &'static str,
    /// Its CBUS device number.
    pub device: u8,
    /// What its identity register reads.
    pub id: u16,
    /// Counts per milligauss of field on an axis.
    pub counts_per_mgauss: u16,
}

/// A current gauge on the CBUS master beside the power chip.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct GaugeFacts {
    /// Its parts-list name.
    pub part: &'static str,
    /// Its model key (`zocus`).
    pub model: &'static str,
    /// Its CBUS device number.
    pub device: u8,
    /// What its identity register reads.
    pub id: u16,
}

/// The RF die on the SCU's bus, which LLE mode builds.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct RfFacts {
    /// Its parts-list name.
    pub part: &'static str,
    /// Its model key (one of `ngfxe_part_rf::MODEL_KEYS`).
    pub model: &'static str,
    /// Its version register's version field.
    pub version: u8,
    /// The GenIO line on its reset input and whether that line held high resets it; `None` for a die with no reset
    /// line.
    pub reset: Option<(u8, bool)>,
    /// The transmit lead in quarter bits (`ngfxe_desc::RfPart::tx_lead`); `None` for
    /// `ngfxe_ip_upp::mfi::tx::FIRST_SAMPLE`.
    pub tx_lead: Option<u16>,
    /// The receive delay in quarter bits (`ngfxe_desc::RfPart::rx_delay`); `None`: none, and no delay line.
    pub rx_delay: Option<u16>,
}

/// A package holding both the NOR and the external RAM; the `memory` line names it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct MemoryPackage {
    /// The package's reference designator (`D450`).
    pub refdes: &'static str,
    /// Its Nokia part code.
    pub code: u32,
    /// Its description.
    pub desc: &'static str,
    /// The vendor die it is, when known.
    pub die: Option<&'static str>,
}

/// The battery pack the board is sold with.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct PackFacts {
    /// The pack's type name (`"BLD-3"`).
    pub name: &'static str,
    /// Its rated capacity, in mAh.
    pub capacity_mah: u32,
    /// The cell's internal resistance, in mΩ.
    pub r_int_mohm: u32,
}

/// The buzzer on the UEM's buzzer output (`ngfxe_desc::BuzzerPart`).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct BuzzerFacts {
    /// Its level in the mix, Q15.
    pub level: u16,
    /// Its response as [`BuzzerTone::Soft`] has it.
    pub soft: &'static [BuzzerPoint],
    /// Its response as [`BuzzerTone::Bright`] has it.
    pub bright: &'static [BuzzerPoint],
}

impl BuzzerFacts {
    /// The response for `tone`, as the mixer takes it (`ngfxe_part_audio::Audio::set_sounder`).
    pub fn response(&self, tone: BuzzerTone) -> impl Iterator<Item = (u16, u8)> + use<> {
        let points = match tone {
            BuzzerTone::Soft => self.soft,
            BuzzerTone::Bright => self.bright,
        };
        points.iter().map(|p| (p.hz, p.down_db))
    }
}

/// One wire of a board key on this node (`ngfxe_desc::KeyWire`): matrix and port lines through the UIF, a GenIO pin
/// through the PUP, the rest as UEM inputs.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum KeyLine {
    /// The keypad matrix at (column, row): UIF port 0 and port 1 bits.
    Matrix {
        /// The column.
        col: u8,
        /// The row.
        row: u8,
    },
    /// The UEM's power-key input.
    Power,
    /// The UEM's charger input: held = a charger in.
    Charger,
    /// A headset on the accessory connector: held = in.
    Headset,
    /// The headset's button.
    Hook,
    /// The SIM out of its holder: held = out, and the UEM's card-detect follows.
    SimOut,
    /// A GenIO pin the key grounds (bank × 16 + line): pressed, the board drives it low; released, high, standing in
    /// for the pull-up the firmware enables, which the PUP does not model \[S\].
    Pin {
        /// The GenIO pin, 0–47.
        pin: u8,
    },
    /// One line of a UIF keypad port the key grounds, whatever the other port drives. With its IER bit set the UIF
    /// latches the line's rise (the release), and the keyboard's acknowledge clears that latch with the matrix's
    /// (evidence in the build's `chip_b`).
    Line {
        /// The port: 0 the columns', 1 the rows'.
        port: u8,
        /// The port's bit, 0–7.
        bit: u8,
    },
}

impl KeyLine {
    /// Whether the wire is a plug's, resolved against the node's state when toggled, put in or pulled out.
    #[must_use]
    pub const fn is_plug(self) -> bool {
        matches!(self, KeyLine::Charger | KeyLine::Headset | KeyLine::SimOut)
    }
}

/// Everything the UPP node needs from the resolved board, silicon and companion.
#[derive(Clone, Debug)]
pub struct BoardFacts {
    /// The board's id (`--board`; in the configuration hash).
    pub board_id: &'static str,
    /// Whether this is the board's only node: then it keeps the flat section names (`crate::sections`); otherwise the
    /// machine's layout adds the node's id to them.
    pub sole_node: bool,
    /// The DSP's agent id on the die (`ngfxe_desc::DspFacts::id`; `dsp` on a UPP8M or where the die records none). It
    /// names the DSP's sections (`dsp.c55x`, `dsp.hle`); the slot's path is `<node id>.<this>`.
    pub dsp_agent: &'static str,
    /// Its title.
    pub board_title: &'static str,
    /// The silicon revision's id (in the configuration hash).
    pub silicon_id: &'static str,
    /// Its title.
    pub silicon_title: &'static str,
    /// The companion part's id (in the configuration hash).
    pub companion_id: &'static str,
    /// Its title.
    pub companion_title: &'static str,
    /// The board's reference clock: one machine tick per period.
    pub machine_hz: u64,
    /// The CBUS clock.
    pub cbus_hz: u32,
    /// The internal PDRAM.
    pub pdram: MemWin,
    /// The DSP window the MCU uses as RAM.
    pub dspwin: MemWin,
    /// Where chip select 0 decodes the NOR.
    pub flash_base: u32,
    /// The decrypt-bypass alias of the NOR.
    pub flash_raw_alias: u32,
    /// Where the boot ROM's reset branch lives.
    pub entry_branch_at: u32,
    /// The PC while that branch executes.
    pub entry_pc_at_branch: u32,
    /// Whether the boot ROM's Thumb services preserve Thumb on return.
    pub boot_rom_thumb_return: bool,
    /// The boot ROM's status word, where the die states one of its own.
    pub boot_rom_status: Option<u32>,
    /// Whether the MCU timer's counter starts on a prescaler reload write.
    pub timer_start_on_reload: bool,
    /// Whether the UIF codec is enabled from reset, pending a control-register write.
    pub codec_enabled_at_reset: bool,
    /// Minimum mapped API RAM bytes, independent of the program's mailbox layout.
    pub api_ram_bytes: Option<u32>,
    /// Whether the DSP keeps a call's return address in RETA and CFCT, not on its stacks.
    pub dsp_fast_return: bool,
    /// Whether the main processor can send a sound's words to the earpiece by DMA (`ngfxe_ip_upp::uif::wave`).
    pub mcu_sound: bool,
    /// What `DSPMIF+0x00` reads.
    pub asic_id: u16,
    /// The external RAM window the machine backs, which may exceed the part. A no-external-RAM board has a zero window.
    pub sram: MemWin,
    /// The RAM part's size, or zero when the board has no external RAM.
    pub sram_device_bytes: u32,
    /// The RAM die's kind: 0 SRAM, 1 UtRAM (both plain storage). Unused when `sram.bytes` is zero.
    pub sram_kind: u8,
    /// The NOR die's size, from its sector map.
    pub flash_bytes: u32,
    /// The shared memory package, when one part is fitted at both chip selects.
    pub memory_package: Option<MemoryPackage>,
    /// The NOR's sector map.
    pub nor_geometry: NorGeometry,
    /// The NOR's JEDEC id, unless `--flash-id` replaces it.
    pub nor_jedec: NorJedec,
    /// The NOR's program and erase times.
    pub nor_timing: NorTiming,
    /// The companion's register model, by its model key.
    pub uem_backend: Backend,
    /// The default scenario's ADC readings as (channel, value), in the board's order.
    pub adc: Vec<(u8, u16)>,
    /// A thermometer on the A/D; `None` when the board has none.
    pub thermometer: Option<ThermometerFacts>,
    /// VCHAR with a charger in.
    pub vchar_in: u16,
    /// VCHAR with none.
    pub vchar_out: u16,
    /// ICHAR while the charge switch passes the charger's current.
    pub ichar_on: u16,
    /// ICHAR while it does not.
    pub ichar_off: u16,
    /// The accessory detect line with a basic headset in.
    pub detect_in: u16,
    /// The detect line with nothing plugged in.
    pub detect_out: u16,
    /// The hook line with nothing plugged in.
    pub hook_open: u16,
    /// The hook line with a headset in, its button up.
    pub hook_up: u16,
    /// The hook line with the button down.
    pub hook_down: u16,
    /// The UEMStatusR bits a charged backup cell shows, as (set, clear); the UEM takes them only with the self-test
    /// wiring fitted.
    pub backup_status: (u16, u16),
    /// The battery pack the board is sold with, if it names one.
    pub battery: Option<PackFacts>,
    /// The phone's draw while on, in mA.
    pub draw_ma: u32,
    /// The display modules that may be fitted (display-model catalogue names), the default first; empty when none is.
    pub panels: Vec<&'static str>,
    /// The UIF's LCD link to the display module; `None` when no display is on this node (a two-node board's modem).
    pub lcd: Option<LcdLink>,
    /// The camera, if fitted.
    pub camera: Option<CameraFacts>,
    /// The IrDA transceiver, if fitted.
    pub ir: Option<IrFacts>,
    /// The loudspeaker amplifier on a GenIO line whose level the mix plays, if fitted and its level known.
    pub speaker_amp: Option<SpeakerAmp>,
    /// The lines of the amplifier that takes the FM receiver's left and right to a headset, if fitted.
    pub headset_amp: Option<crate::headset::HeadsetAmpFacts>,
    /// The compass on the CBUS, if fitted.
    pub compass: Option<CompassFacts>,
    /// The current gauge on the CBUS, if fitted.
    pub gauge: Option<GaugeFacts>,
    /// The functional cover's `SCL`, `SDA`, `INT` and `VOUT` lines on this node's GenIO pins, if the board has the
    /// connector.
    pub cover: Option<crate::ports::CoverPins>,
    /// Where this node's Pop-Port switches an identified accessory's supply; `None` without a Pop-Port `VOUT` line.
    pub pop_port: Option<crate::accline::PopPort>,
    /// The UEM output lighting the display's LEDs: 0 DLIGHT, 1 KLIGHT, 2 CALLED2 (a UEMEK's).
    pub lights_display: u8,
    /// The UEM output lighting the keypad's LEDs, numbered as `lights_display`.
    pub lights_keypad: u8,
    /// Whether the display's LEDs follow DLIGHT's level as it is ([`LightOutput::DlightLevel`]).
    pub light_by_level: bool,
    /// Whether the board's KLIGHT LEDs are lit at any level, with no switch ([`LightOutput::KlightLevel`]): the
    /// keypad's by the routing, or any light of the node's list.
    pub klight_by_level: bool,
    /// Whether the board wires its FM receiver's sound to the companion's MIC3 (`UemSetup::fm_input`).
    pub fm_by_mic3: bool,
    /// The node's lights, resolved to GenIO pins and output numbers; `None` leaves the display and keypad lights to the
    /// routing.
    pub lights: Option<Box<[LightRow]>>,
    /// The buzzer, if the board describes one; without it the buzzer's pulses are played as they are.
    pub buzzer: Option<BuzzerFacts>,
    /// The phone's sounds at their default settings (`ngfxe_desc::companion::uem::VolumeRef`), against which the mix
    /// plays the codec's sound (`crate::sounds::volume_q16`); empty: every sound as its words come.
    pub volume: Box<[SoundOut]>,
    /// The FM radio on the ways out through the companion's microphone input, at the volume it starts with
    /// (`ngfxe_desc::companion::uem::RadioRef`); on a way that is not here the radio is not heard.
    pub radio: Box<[level::RadioRef]>,
    /// The inter-processor UART on the accessory block's third port, on a two-node board that wires it here.
    pub xbus: Option<XbusPins>,
    /// How long the boot ROM takes from each reset to the firmware's first instruction, in ms; 0: no time.
    pub start_ms: u16,
    /// The power-up self-tests' wiring; `None` when the node has no self-test nets, and TESTIF stays scratch.
    pub wiring: Option<PinWiring>,
    /// The FM tuner, if fitted.
    pub fm: Option<FmFacts>,
    /// The RF die on the SCU's bus (`None` if not fitted), or why the descriptors cannot give it. Only LLE mode builds
    /// the die, so a board without it still builds the HLE machine.
    pub rf: Result<Option<RfFacts>, Box<Missing>>,
    /// The DSP's side of the die, or why the descriptors cannot give it. Only the one fabric
    /// ([`crate::config::MemoryMap::OneFabric`]) needs it, so a board without it still builds the HLE machine. Boxed
    /// both ways for the stack-size lint: the facts travel by value in the assembly's results.
    pub dsp: Result<Box<DspMapFacts>, Box<Missing>>,
    /// The board's keys wired to this node, in key-set order, each under its key's index in the key set (the session's
    /// key id; `ngfxe_desc::ResolvedNode::key_wires`). A key wired here twice has two entries; another node's key has
    /// none.
    pub keys: Vec<(u16, KeyLine)>,
}

/// The DSP's side of the die as plain numbers (the silicon's `DspFacts`), which the node builds the one fabric from.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DspMapFacts {
    /// Its internal RAM, in words from data word 0 (`DspRamGeometry::words`).
    pub iram_words: u32,
    /// Its DARAM part, when known (`DspRamGeometry::daram_words`).
    pub daram_words: Option<u32>,
    /// How the megacell DMA's local port reaches the data words (`Lead3MegacellFacts::local_map`).
    pub local_map: DmaLocalMap,
    /// The banks it shares with the MCU, in the table's order.
    pub banks: Vec<DspBankFacts>,
    /// The banks the MCU's windows show elsewhere while the DSP holds given banks.
    pub bank_moves: Vec<DspBankMove>,
    /// The API RAM as the MCU maps it, every window, with the DSP's address where known.
    pub api_ram: Vec<DspWin>,
    /// The RHEA bus: port `p` is MCU byte `mcu_base + scale × p`. `crate::UppNode::attach_rhea` builds the DSP's I/O
    /// view from it.
    pub rhea: RheaMap,
    /// The NOR window it executes in place.
    pub flash: DspWin,
    /// The reference in Hz of the DSP clock's formula `ref_hz × mult / (div + 1)` (`ngfxe_desc::PllFormula`).
    pub pll_ref_hz: u32,
}

impl DspMapFacts {
    /// The plain facts the Lead3 subsystem lays its fabric out from.
    #[must_use]
    pub fn lead3(&self) -> ngfxe_subsys_lead3::fabric::Lead3Map {
        ngfxe_subsys_lead3::fabric::Lead3Map {
            iram_words: self.iram_words,
            banks: self.banks.clone(),
            bank_moves: self.bank_moves.clone(),
            api_ram: self.api_ram.clone(),
            rhea: ngfxe_subsys_lead3::fabric::RheaFacts {
                mcu_base: self.rhea.mcu_base,
                scale: self.rhea.scale,
                ports: self.rhea.ports,
            },
            flash: self.flash,
        }
    }
}

/// Why a board cannot be built: a fact the machine needs is unknown or missing.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Missing {
    /// The fact's name (`"the ASIC id"`).
    pub what: &'static str,
    /// The descriptor's reason for an unknown fact, or what the descriptors lack.
    pub why: String,
}

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.what, self.why)
    }
}

impl core::error::Error for Missing {}

/// `BoardFacts::sram_kind`'s numbers.
const RAM_SRAM: u8 = 0;
const RAM_UTRAM: u8 = 1;
/// `BoardFacts::lights_display`'s numbers (CALLED2 is a UEMEK's third output).
const LIGHT_DLIGHT: u8 = 0;
const LIGHT_KLIGHT: u8 = 1;
const LIGHT_CALLED2: u8 = 2;

/// A refusal.
fn missing(what: &'static str, why: impl Into<String>) -> Missing {
    Missing { what, why: why.into() }
}

/// The known value or the chosen candidate; an unknown fact refuses with its reason ([`Fact::require`]).
fn need<T: FactValue>(fact: &Fact<T>, what: &'static str) -> Result<T, Missing> {
    fact.require(what).map_err(|m| missing(m.what, m.why))
}

/// A fact only some dies state (`UppRevFacts`' optional ones): what [`need`] takes of it, `None` where the die states
/// nothing.
fn stated<T: FactValue>(fact: Option<&Fact<T>>, what: &'static str) -> Result<Option<T>, Missing> {
    fact.map(|fact| need(fact, what)).transpose()
}

/// The part of `node` at a UPP point `pick` accepts, with what `pick` returned; `None` if there is none. Two parts
/// there are refused.
fn at<T>(
    node: &Node,
    what: &'static str,
    pick: impl Fn(&UppPoint) -> Option<T>,
) -> Result<Option<(&'static Part, T)>, Missing> {
    let mut found = None;
    for part in node.parts.iter().copied() {
        for point in part.attach {
            if let Attach::Upp(p) = point
                && let Some(t) = pick(p)
            {
                if found.is_some() {
                    return Err(missing(what, "two parts attach there, and the UPP node models one"));
                }
                found = Some((part, t));
            }
        }
    }
    Ok(found)
}

/// The default part fitted at a part's position; `None` if empty.
fn fitted(part: &Part, what: &'static str) -> Result<Option<PartRef>, Missing> {
    match part.fit {
        Fitment::NotFitted => Ok(None),
        fit => fit
            .default_part()
            .map(Some)
            .ok_or_else(|| missing(what, "the fitment's default names none of its alternatives")),
    }
}

/// The yes-or-no facts only some dies state, named as in [`BoardFacts`].
struct DieWays {
    boot_rom_thumb_return: bool,
    timer_start_on_reload: bool,
    codec_enabled_at_reset: bool,
    dsp_fast_return: bool,
    mcu_sound: bool,
}

/// [`DieWays`] of a die, no where it states nothing.
///
/// # Errors
///
/// [`Missing`] for a fact it states as unknown.
fn die_ways(u: &UppRevFacts) -> Result<DieWays, Missing> {
    let way = |fact: Option<&Fact<bool>>, what| stated(fact, what).map(Option::unwrap_or_default);
    Ok(DieWays {
        boot_rom_thumb_return: way(
            u.boot_rom_thumb_return.as_ref(),
            "the boot ROM's Thumb return convention",
        )?,
        timer_start_on_reload: way(u.timer_start_on_reload.as_ref(), "when the MCU timer starts")?,
        codec_enabled_at_reset: way(u.codec_enabled_at_reset.as_ref(), "the UIF codec's reset enable")?,
        dsp_fast_return: way(
            u.dsp_fast_return.as_ref(),
            "where the DSP keeps a call's return address",
        )?,
        mcu_sound: way(u.mcu_sound.as_ref(), "whether the main processor sends sound")?,
    })
}

/// The memory on the external bus: the NOR die on chip select 0 and, when fitted, the RAM die, its fields as in
/// [`BoardFacts`].
struct Memory {
    sram: MemWin,
    sram_device_bytes: u32,
    sram_kind: u8,
    flash_bytes: u32,
    nor_geometry: NorGeometry,
    nor_jedec: NorJedec,
    nor_timing: NorTiming,
    package: Option<MemoryPackage>,
}

/// The node's facts from the resolved board, node, silicon and companion (`ngfxe_catalogue::Resolved`).
///
/// # Errors
///
/// [`Missing`] for the first fact the descriptors do not give: an unknown fact, an empty attachment point where the
/// machine needs a part, a part the node cannot model where it sits, or a key past the die's pins or port lines.
pub fn board_facts(
    board: &'static Board,
    node: &'static Node,
    silicon: &'static SiliconRev,
    companion: &'static Companion,
) -> Result<BoardFacts, Missing> {
    let reference = board
        .clocks
        .reference()
        .ok_or_else(|| missing("the reference clock", "the board's clock graph has none"))?;
    let machine_hz = need(&reference.hz, "the reference clock's rate")?;
    let cbus = board
        .clocks
        .bus(BusKind::Cbus)
        .ok_or_else(|| missing("the CBUS clock", "the board's clock graph has none"))?;
    let cbus_hz = need(&cbus.hz, "the CBUS clock's rate")?;
    let cbus_hz = u32::try_from(cbus_hz).map_err(|_| {
        missing(
            "the CBUS clock's rate",
            format!("{cbus_hz} Hz does not fit the 32-bit field"),
        )
    })?;

    let u = silicon.upp().ok_or_else(|| {
        missing(
            "the silicon's UPP facts",
            format!("silicon {} is not a die of the UPP line", silicon.id),
        )
    })?;
    // a die with no revision row here is refused, never built as another die of the line
    if !crate::capabilities::has_revision(silicon.id) {
        return Err(missing(
            "the die's block revision",
            format!("silicon {} has no block revision in this node crate", silicon.id),
        ));
    }
    let pdram = need(&u.pdram, "the PDRAM window")?;
    let dspwin = need(&u.dsp_window, "the DSP window")?;
    let flash_base = need(&u.flash_cs0, "chip select 0's base")?;
    let flash_raw_alias = need(&u.flash_raw_alias, "the flash raw alias")?;
    let entry = need(&u.entry, "the boot ROM's reset branch")?;
    let asic_id = need(&u.asic_id, "the ASIC id")?;
    let ways = die_ways(u)?;

    if node
        .parts
        .iter()
        .any(|p| p.attach.iter().any(|a| !matches!(a, Attach::Upp(_))))
    {
        return Err(missing(
            "the node's parts",
            "a part attaches at a point of another SoC line, which the UPP node cannot wire",
        ));
    }
    let mem = memory(node)?;

    let model = need(&companion.part.model, "the companion's register model")?;
    let uem_backend = Backend::from_model_key(model.0).ok_or_else(|| {
        missing(
            "the companion's register model",
            format!(
                "no register model `{}` in this build (companion {})",
                model.0, companion.part.id
            ),
        )
    })?;
    let setup = match companion.setup {
        CompanionSetup::Uem(s) => s,
        CompanionSetup::Unrecorded(ev) => return Err(missing("the board's setup of its companion", ev.src())),
    };
    let adc = setup.adc.iter().map(|r| (r.channel, r.value)).collect();
    let thermometer = setup.thermometer.map(thermometer).transpose()?;
    let buzzer = setup.buzzer.map(buzzer).transpose()?;
    let volume = volume(setup.volume)?;
    let radio = radio(setup.radio)?;
    let [
        vchar_in,
        vchar_out,
        ichar_on,
        ichar_off,
        detect_in,
        detect_out,
        hook_open,
        hook_up,
        hook_down,
    ] = levels(setup)?;
    let backup = need(&setup.backup, "the backup cell's status bits")?;
    let (battery, draw_ma) = supply(board)?;

    let (panels, lcd) = panels(node)?;
    let camera = camera(node)?;
    let ir = ir(node)?;
    let cover = cover(board, node)?;
    let pop_port = pop_port(board, node)?;
    let routing = need(&setup.lights, "the light routing")?;
    let (lights_display, lights_keypad) = outputs(&routing)?;
    let fm_by_mic3 = fm_by_mic3(setup)?;
    let wiring = wiring(node, u, companion, backup)?;
    let fm = fm(node)?;
    let xbus = xbus(board, node)?;
    let start_ms = start_ms(board, node)?;
    let keys = keys(board, node)?;

    Ok(BoardFacts {
        board_id: board.id,
        sole_node: board.nodes.len() == 1,
        dsp_agent: silicon.dsps.first().map_or(crate::sections::agents::DSP, |d| d.id),
        board_title: board.title,
        silicon_id: silicon.id,
        silicon_title: silicon.title,
        companion_id: companion.part.id,
        companion_title: companion.part.title,
        machine_hz,
        cbus_hz,
        pdram: MemWin {
            base: pdram.base,
            bytes: pdram.bytes,
        },
        dspwin: MemWin {
            base: dspwin.base,
            bytes: dspwin.bytes,
        },
        flash_base,
        flash_raw_alias,
        entry_branch_at: entry.branch_at,
        entry_pc_at_branch: entry.pc_at_branch,
        boot_rom_thumb_return: ways.boot_rom_thumb_return,
        boot_rom_status: stated(u.boot_rom_status.as_ref(), "the boot ROM's status word")?,
        timer_start_on_reload: ways.timer_start_on_reload,
        codec_enabled_at_reset: ways.codec_enabled_at_reset,
        api_ram_bytes: stated(u.api_ram_bytes.as_ref(), "API RAM bytes")?,
        dsp_fast_return: ways.dsp_fast_return,
        mcu_sound: ways.mcu_sound,
        asic_id,
        sram: mem.sram,
        sram_device_bytes: mem.sram_device_bytes,
        sram_kind: mem.sram_kind,
        flash_bytes: mem.flash_bytes,
        memory_package: mem.package,
        nor_geometry: mem.nor_geometry,
        nor_jedec: mem.nor_jedec,
        nor_timing: mem.nor_timing,
        uem_backend,
        adc,
        thermometer,
        vchar_in,
        vchar_out,
        ichar_on,
        ichar_off,
        detect_in,
        detect_out,
        hook_open,
        hook_up,
        hook_down,
        backup_status: (backup.set, backup.clear),
        battery,
        draw_ma,
        panels,
        lcd,
        camera,
        ir,
        speaker_amp: speaker_amp(node)?,
        headset_amp: headset_amp(node)?,
        compass: compass(node)?,
        gauge: gauge(node)?,
        cover,
        pop_port,
        lights_display,
        lights_keypad,
        light_by_level: routing.display == LightOutput::DlightLevel,
        klight_by_level: routing.keypad == LightOutput::KlightLevel
            || node
                .lights
                .iter()
                .any(|l| l.source.output() == Some(PmicLight::Uem(LightOutput::KlightLevel))),
        fm_by_mic3,
        lights: lights(node, uem_backend)?,
        buzzer,
        volume,
        radio,
        xbus,
        start_ms,
        wiring,
        fm,
        rf: rf(node).map_err(Box::new),
        dsp: dsp_map(silicon).map(Box::new).map_err(Box::new),
        keys,
    })
}

/// The board's battery and what the phone draws from it, mA.
fn supply(board: &Board) -> Result<(Option<PackFacts>, u32), Missing> {
    let battery = board.battery.map(pack).transpose()?;
    Ok((battery, need(&board.draw_ma, "the phone's draw while on")?))
}

/// Whether the FM receiver's sound enters the companion by MIC3 (`UemSetup::fm_input`).
fn fm_by_mic3(setup: &UemSetup) -> Result<bool, Missing> {
    let input = stated(
        setup.fm_input.as_ref(),
        "where the FM receiver's sound enters the companion",
    )?;
    Ok(input == Some(ngfxe_desc::companion::uem::FmInput::Mic3))
}

/// The charger's and the headset's levels on the power chip's A/D: VCHAR in and out, ICHAR on and off, the detect
/// line in and out, the hook line open, up and down. Never inlined: the node's build is one deep frame already
/// (`clippy::large_stack_frames`).
///
/// # Errors
///
/// [`Missing`] for an unrecorded level.
#[inline(never)]
fn levels(setup: &UemSetup) -> Result<[u16; 9], Missing> {
    let charger = &setup.charger;
    let headset = &setup.headset;
    Ok([
        need(&charger.vchar_in, "VCHAR with a charger in")?,
        need(&charger.vchar_out, "VCHAR with no charger")?,
        need(&charger.ichar_on, "ICHAR with the charge switch closed")?,
        need(&charger.ichar_off, "ICHAR with the charge switch open")?,
        need(&headset.detect_in, "the detect line with a headset in")?,
        need(&headset.detect_out, "the detect line with nothing plugged in")?,
        need(&headset.hook_open, "the hook line with nothing plugged in")?,
        need(&headset.hook_up, "the hook line with the button up")?,
        need(&headset.hook_down, "the hook line with the button down")?,
    ])
}

/// The board's buzzer.
///
/// # Errors
///
/// [`Missing`] for an unrecorded fact.
fn buzzer(b: &BuzzerPart) -> Result<BuzzerFacts, Missing> {
    Ok(BuzzerFacts {
        level: need(&b.level, "the buzzer's level")?,
        soft: need(&b.soft, "the buzzer's response behind the case")?,
        bright: need(&b.bright, "the buzzer's response on its own")?,
    })
}

/// The board's volume references, as the companion's model reads their ways out. Never inlined: the node's build is
/// one deep frame already (`clippy::large_stack_frames`).
///
/// # Errors
///
/// [`Missing`] for an unrecorded code.
#[inline(never)]
fn volume(refs: &[VolumeRef]) -> Result<Box<[SoundOut]>, Missing> {
    refs.iter().map(volume_ref).collect()
}

/// One of the phone's sounds at its default, as the companion's model reads its way out.
///
/// # Errors
///
/// [`Missing`] for an unrecorded code.
fn volume_ref(r: &VolumeRef) -> Result<SoundOut, Missing> {
    Ok(SoundOut {
        output: output(r.output),
        mic: need(&r.mic, "whether a sound's microphone converter is on")?,
        code: need(&r.code, "a sound's amplifier code at its default")?,
    })
}

/// The board's radio references, as the companion's model reads their ways out.
///
/// # Errors
///
/// [`Missing`] for an unrecorded code.
#[inline(never)]
fn radio(refs: &[RadioRef]) -> Result<Box<[level::RadioRef]>, Missing> {
    refs.iter()
        .map(|r| {
            Ok(level::RadioRef {
                out: level::RadioOut {
                    output: output(r.output),
                    input: r
                        .input
                        .as_ref()
                        .map(|f| need(f, "the radio's input amplifier's code at its default"))
                        .transpose()?,
                    code: need(&r.code, "the radio's output amplifier's code at its default")?,
                },
                below_db: need(&r.below_db, "how loud the radio plays at its default")?,
            })
        })
        .collect()
}

/// A way out as the companion's model names it.
const fn output(o: SoundOutput) -> Output {
    match o {
        SoundOutput::Ear => Output::Ear,
        SoundOutput::Hf => Output::Hf,
        SoundOutput::Xear => Output::Xear,
        SoundOutput::Pa => Output::Pa,
        SoundOutput::Loudspeaker => Output::Loudspeaker,
    }
}

/// The board's thermometer.
///
/// # Errors
///
/// [`Missing`] for an unrecorded fact.
fn thermometer(t: &UemThermometer) -> Result<ThermometerFacts, Missing> {
    Ok(ThermometerFacts {
        supply_channel: need(&t.supply_channel, "the thermometer's supply channel")?,
        sense_channel: need(&t.sense_channel, "the thermometer's sense channel")?,
        ntc: ngfxe_part_sensor::NtcConfig {
            supply_reading: need(&t.supply_reading, "the thermometer's supply reading")?,
            r_top_ohm: need(&t.r_top_ohm, "the thermometer's divider resistor")?,
            r25_ohm: need(&t.r25_ohm, "the thermometer's NTC at 25 C")?,
            beta_k: need(&t.beta_k, "the thermometer's NTC's B")?,
        },
    })
}

/// The functional cover's four lines on GenIO pins of `node`; `None` where the board has no such connector.
///
/// # Errors
///
/// [`Missing`] when a line is missing or not on a GenIO pin of the die.
fn cover(board: &'static Board, node: &'static Node) -> Result<Option<crate::ports::CoverPins>, Missing> {
    let Some(c) = board
        .connectors
        .iter()
        .find(|c| c.kind == ConnectorKind::FunctionalCover && c.points.iter().any(|p| p.node == node.id))
    else {
        return Ok(None);
    };
    let pin = |line: &str| -> Result<u8, Missing> {
        let p = c
            .points
            .iter()
            .find(|p| p.line == line && p.node == node.id)
            .ok_or_else(|| {
                missing(
                    "the functional cover's contacts",
                    format!("connector {} has no line {line}", c.id),
                )
            })?;
        match p.at {
            PointAt::Pin { pin } if usize::from(pin) < ngfxe_ip_upp::pup::PINS => Ok(pin),
            _ => Err(missing(
                "the functional cover's contacts",
                format!("connector {}'s line {line} is on no GenIO pin of the die", c.id),
            )),
        }
    };
    Ok(Some(crate::ports::CoverPins {
        scl: pin("SCL")?,
        sda: pin("SDA")?,
        int: pin("INT")?,
        vout: pin("VOUT")?,
    }))
}

/// Where the Pop-Port's `VOUT` line on `node` switches the accessory supply: a GenIO pin of the die or the power chip's
/// output ([`ngfxe_desc::companion::uem::UemPin::Vout`]); `None` without a Pop-Port `VOUT` line.
///
/// # Errors
///
/// [`Missing`] when `VOUT` is on neither.
fn pop_port(board: &'static Board, node: &'static Node) -> Result<Option<crate::accline::PopPort>, Missing> {
    use crate::accline::{PopPort, Vout};
    use ngfxe_desc::CompanionPin;
    use ngfxe_desc::companion::uem::UemPin;
    let Some(c) = board
        .connectors
        .iter()
        .find(|c| c.kind == ConnectorKind::PopPort && c.points.iter().any(|p| p.node == node.id))
    else {
        return Ok(None);
    };
    let Some(p) = c.points.iter().find(|p| p.line == "VOUT" && p.node == node.id) else {
        return Ok(None);
    };
    let vout = match p.at {
        PointAt::Pin { pin } if usize::from(pin) < ngfxe_ip_upp::pup::PINS => Vout::Pin(pin),
        PointAt::Companion {
            pin: CompanionPin::Uem(UemPin::Vout),
            ..
        } => Vout::Uemek,
        _ => {
            return Err(missing(
                "the Pop-Port's accessory supply",
                format!(
                    "connector {}'s line VOUT is on neither a GenIO pin of the die nor the power chip's output",
                    c.id
                ),
            ));
        }
    };
    Ok(Some(PopPort { vout }))
}

#[cfg(test)]
mod tests;
