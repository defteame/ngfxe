// SPDX-License-Identifier: MPL-2.0

//! The UEM companion family (UEM, UEMK, UEMK_EDGE …): a part's facts ([`UemFacts`], literals in `ngfxe-parts`) and a
//! board's setup of it ([`UemSetup`], in the products crates: the ADC's default scenario, the levels on its inputs, the
//! LEDs its light outputs drive). [`Companion`](crate::node::Companion) joins the two on the node. Generic structs
//! reach these only through enum variants (the chip-names rule).

use crate::digest::{DigestRecord, DigestWriter, digest_fields, digest_keys, digest_record};
use crate::fact::{Ev, Fact, FactValue};
use crate::part::BuzzerPart;

/// One condition of a UEM-internal loop: the loop conducts when `(write-port register reg) & mask == eq`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct UemCond {
    /// The CBUS register number.
    pub reg: u8,
    /// The bits compared.
    pub mask: u16,
    /// Their value when the loop conducts.
    pub eq: u16,
    /// The register's CBUS device when not the part's own ([`UemFacts::cbus_device`]): `Some(2)` for the UEMEK's second
    /// device; `None` for the UEM's own registers.
    pub device: Option<u8>,
}

impl FactValue for UemCond {}

/// A UEM-internal loop that the power-up self-tests close.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct UemLoop {
    /// The UEM pin driven.
    pub from: &'static str,
    /// The UEM pin that echoes it.
    pub to: &'static str,
    /// The pin that gates the loop; `None`: ungated.
    pub gate: Option<&'static str>,
    /// The gate's conducting level.
    pub gate_level: u8,
    /// The level of `to` while the loop is off.
    pub idle: u8,
    /// The register conditions, all of which must hold.
    pub conds: &'static [UemCond],
}

impl FactValue for UemLoop {}

/// A UEM part's facts (L5), the same on every board that fits it.
#[derive(Clone, Copy, Debug)]
pub struct UemFacts {
    /// Its CBUS device address.
    pub cbus_device: Fact<u8>,
    /// The ADC's multiplexer slots.
    pub adc_channels: Fact<u8>,
    /// The ADC's result width in bits.
    pub adc_bits: Fact<u8>,
    /// The internal loops the self-tests close, in the firmware's order.
    pub loops: Fact<&'static [UemLoop]>,
}

/// One default ADC reading: the scenario's value on one channel.
#[derive(Clone, Copy, Debug)]
pub struct AdcReading {
    /// The multiplexer channel.
    pub channel: u8,
    /// The reading.
    pub value: u16,
    /// Why this value.
    pub ev: Ev,
}

/// The ADC readings of the charger input (with and without a charger) and of the charge current (charge switch closed
/// and open).
#[derive(Clone, Copy, Debug)]
pub struct ChargerLevels {
    /// `VCHAR` with a charger in.
    pub vchar_in: Fact<u16>,
    /// `VCHAR` with none.
    pub vchar_out: Fact<u16>,
    /// `ICHAR` with the charge switch closed.
    pub ichar_on: Fact<u16>,
    /// `ICHAR` with it open.
    pub ichar_off: Fact<u16>,
}

/// How a phone's software turns a count on `VBAT` and one on `ICHAR` into volts and amps, where the phone holds no
/// calibration of its own: two straight lines.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AdcScale {
    /// `VBAT` at count 0, µV.
    pub vbat_uv: u32,
    /// `VBAT`'s step a count, µV.
    pub vbat_uv_per_count: u32,
    /// `ICHAR` at count 0, µA.
    pub ichar_ua: u32,
    /// `ICHAR`'s step a count, µA.
    pub ichar_ua_per_count: u32,
}

impl FactValue for AdcScale {}

/// The accessory connector's ADC levels: the detect line and the headset's hook line.
#[derive(Clone, Copy, Debug)]
pub struct HeadsetLevels {
    /// Detect line, a basic headset plugged in.
    pub detect_in: Fact<u16>,
    /// Detect line, nothing plugged in.
    pub detect_out: Fact<u16>,
    /// Hook line, nothing plugged in.
    pub hook_open: Fact<u16>,
    /// Hook line, a headset in, its button up.
    pub hook_up: Fact<u16>,
    /// Hook line, the button down.
    pub hook_down: Fact<u16>,
}

/// Bits a status register shows set and clear.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct StatusBits {
    /// Bits that read 1.
    pub set: u16,
    /// Bits that read 0.
    pub clear: u16,
}

impl FactValue for StatusBits {}

/// One of a UEM-family part's outputs that light LEDs: the UEM's two with a level, CALLED1, and the UEMEK's CALLED2.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LightOutput {
    /// The firmware's display light (`DriverR` bit 0, level `DriverPWMR` 3:0; on the UEMEK, level in the second
    /// device's `0x09`).
    Dlight,
    /// The same output on a board whose LED circuit follows its level as it is: `DriverPWMR` 3:0, 15 at full and 0
    /// dark, with no switch (`DriverR` bit 0 stays clear). The Series 30 boards.
    DlightLevel,
    /// The firmware's keypad light (`DriverR` bit 1, `DriverPWMR` 7:4; on the UEMEK all eight bits).
    Klight,
    /// KLIGHT on a board with no switch, whose firmware holds its LED's mean current by the level in `DriverPWMR` 7:4:
    /// lit at any level above 0, dark at 0. The 1100's torch: 08.11 never sets `DriverR` bit 1, and sets the level from
    /// the battery's voltage and temperature for a steady current \[C:fw, C:run\].
    KlightLevel,
    /// CALLED1 (`DriverR` bit 2): on or off, its level in no register \[D: on the 5140's board and the 7610's it
    /// enables an LED supply, and the software of both holds it on through that bit and `CBCRegR` bit 5\].
    Called1,
    /// The UEMEK's third output, CALLED2 (the second device's `0x1A` bits 0 and 2, its level `0x07`): the chip's driver
    /// output 5 on its sheet, which the 3220's board names KLIGHT2 \[C:fw\]; or `DriverR` bit 5 at full, the 5140's
    /// torch \[C:run\].
    Called2,
}

impl FactValue for LightOutput {}

/// Where a board wires its FM receiver's sound into a UEM-lineage power chip, where that is not the input the chip's
/// model routes the radio from ([`UemSetup::fm_input`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FmInput {
    /// The third microphone input, `MIC3P` and `MIC3N`. The software opens it for the radio with `AudioCtrlR` bit 14 set
    /// and `MicSel` (bits 11 and 10) clear, as on the early UEM, and sets the station's level with the route's two
    /// amplifiers (bits 7 to 0) \[C:run\].
    Mic3,
}

impl FactValue for FmInput {}

/// A UEM-lineage power chip's pin that a connector line lands on, named as in the service manuals' system module
/// chapters.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum UemPin {
    /// `VCHAR`: the charger input (the DC jack's pin 1, the Pop-Port's charging pads).
    Vchar,
    /// `HEADINT`: the accessory detect input (the Pop-Port's ACI line, pin 3).
    HeadInt,
    /// `HookInt`: the headset button's input, on the external microphone's lines (the Pop-Port's XMIC, pins 9–10).
    HookInt,
    /// `SIMCardDet`: the SIM card's detect input, derived from the battery's BSI line.
    SimCardDet,
    /// `VOUT`'s switch: the output that turns on the Pop-Port's accessory supply (pin 4). On the UEMEK boards (RH-37,
    /// NPL-5) it is the second device's register `0x19` bit 7, which the firmware sets after six reads of the accessory
    /// line with an identified accessory there \[C:run\]; the RH-51's software has the same bit for its UEME's
    /// \[C:fw\]. The UEM boards switch that supply from a SoC GenIO pin ([`crate::PointAt::Pin`]).
    Vout,
}

impl FactValue for UemPin {}

impl UemPin {
    /// The power-chip input of a key wired to this pin (`KeyWire::Pmic`); `None` at an output.
    pub const fn key_input(self) -> Option<crate::keys::PmicInput> {
        use crate::keys::PmicInput;
        match self {
            UemPin::Vchar => Some(PmicInput::Charger),
            UemPin::HeadInt => Some(PmicInput::Headset),
            UemPin::HookInt => Some(PmicInput::Hook),
            UemPin::SimCardDet => Some(PmicInput::SimOut),
            UemPin::Vout => None,
        }
    }
}

/// Which light output drives which of the board's LEDs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LightRouting {
    /// The output feeding the display's LEDs.
    pub display: LightOutput,
    /// The output feeding the keypad's LEDs.
    pub keypad: LightOutput,
}

impl FactValue for LightRouting {}

/// An output of the power chip that carries the phone's sound (`ngfxe_pmic_uem::level::Output`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SoundOutput {
    /// EARP/EARN, the earpiece's bridge.
    Ear,
    /// HF and HFCM, and a UEMEK's HFR.
    Hf,
    /// XEAR.
    Xear,
    /// A UEMEK's IHF power amplifier, PAOUTP/PAOUTN.
    Pa,
    /// HF into the loudspeaker, on a board that feeds its loudspeaker's amplifier from HF and shuts it down by a pin
    /// ([`PinUse::Amplifier`](crate::soc::tiku::PinUse::Amplifier)): HF while that amplifier is on. [`Hf`](Self::Hf)
    /// is then what is left to the headset alone.
    Loudspeaker,
}

/// One of the phone's sounds with its own setting at the phone's default: the output it leaves the power chip on, with
/// or without the microphone's converter, and the code the firmware writes to that output's amplifier then. The model
/// plays what leaves the same output in the same state by how far the code written now is from this one, in the part's
/// own dB a code (`ngfxe_pmic_uem::level`): so each sound at its default plays as its words come, as before any volume
/// was followed, and a setting moved plays as far from it as the phone's amplifier is set. A sound on an output and
/// state the board has no row for plays as its words come.
///
/// Read from the firmware's own writes at its defaults \[C:run\]. Sounds without a setting of their own (the start-up
/// tune, the call's end tone) leave on a row's output and play as far from that row's code as the phone sets them.
#[derive(Clone, Copy, Debug)]
pub struct VolumeRef {
    /// Which sound, for people (`"ringing tone"`).
    pub name: &'static str,
    /// The output.
    pub output: SoundOutput,
    /// Whether the microphone's converter is on as well: a call.
    pub mic: Fact<bool>,
    /// The amplifier's code at the default.
    pub code: Fact<u8>,
}

/// The gain a phone gives its own microphone, the code of the microphone path's second amplifier (`MicGainCtrl`,
/// 1.5 dB a step), read from the firmware's own writes \[C:run\]. The host's sound goes in as it comes at this gain,
/// and as much louder or softer at any other.
#[derive(Clone, Copy, Debug)]
pub struct MicGain {
    /// In a call at the ear.
    pub call: Fact<u8>,
    /// While it records a video clip (`ngfxe_pmic_uem::Uem::set_clip_gain`). `None`: not read, or as in a call. In the
    /// machine digest only where it is set.
    pub clip: Option<Fact<u8>>,
}

/// The FM radio at the volume a new phone starts with, on one way out: the codes the firmware writes to the amplifiers on
/// the way, and how loud a station plays then. The model plays it as far from that as the codes written now are from
/// these, in the parts' own dB a code (`ngfxe_pmic_uem::level::radio_q16`).
///
/// The codes are read from the firmware's own writes \[C:run\]. How far below its file a station starts is chosen
/// \[S\]: what is louder than the file is cut at full scale.
#[derive(Clone, Copy, Debug)]
pub struct RadioRef {
    /// Which way, for people (`"the radio on the loudspeaker"`).
    pub name: &'static str,
    /// The output.
    pub output: SoundOutput,
    /// The code of the microphone path's second amplifier (`MicGainCtrl`, 1.5 dB a step), where the way leads through
    /// it; `None` through the receiver's own input.
    pub input: Option<Fact<u8>>,
    /// The code of the output's amplifier.
    pub code: Fact<u8>,
    /// How far below its file a station plays then, dB, an even number.
    pub below_db: Fact<u8>,
}

/// A board's setup of its UEM; the default scenario is a charged battery with nothing plugged in. The battery and the
/// phone's draw are the board's ([`Board::battery`](crate::board::Board::battery),
/// [`Board::draw_ma`](crate::board::Board::draw_ma)).
#[derive(Clone, Copy, Debug)]
pub struct UemSetup {
    /// The default scenario's ADC readings (every other channel keeps the model's default).
    pub adc: &'static [AdcReading],
    /// The charger input's levels.
    pub charger: ChargerLevels,
    /// The accessory connector's levels.
    pub headset: HeadsetLevels,
    /// The status bits a charged backup cell presents (`UEMStatusR`).
    pub backup: Fact<StatusBits>,
    /// The light outputs' routing.
    pub lights: Fact<LightRouting>,
    /// A thermometer on the A/D, where the board has one.
    pub thermometer: Option<&'static UemThermometer>,
    /// The buzzer on the buzzer output. `None`: the board has none, or its part isn't described; the pulses are then
    /// played as they are. Not in the machine digest ([`BuzzerPart`]).
    pub buzzer: Option<&'static BuzzerPart>,
    /// Where the FM receiver's sound enters the chip, where the board wires it otherwise than the chip's model routes the
    /// radio. `None`: as the model routes it, from the UEMK_EDGE's and the UEMEK's own FM input, or through MIC3 on the
    /// early UEM; the 8310's board wires its receiver to MIC3 and gets there by its chip, so it says nothing (saying
    /// [`FmInput::Mic3`] would move its digest). In the machine digest only where it is set.
    pub fm_input: Option<Fact<FmInput>>,
    /// The gain the phone gives its own microphone. With it the machine hears the microphone the phone selects, a
    /// headset's too, at the gain it sets, its own at this one as the host's sound comes
    /// (`ngfxe_pmic_uem::Uem::set_mic_gain`). `None`: not recorded, and the companion's model hears its own microphone
    /// as the UEM's reference. In the machine digest only where it is set.
    pub mic_gain: Option<MicGain>,
    /// How far below the phone's other outputs its earpiece is heard, each at its default, in dB, an even number: a
    /// person hears the loudspeaker across a room and the earpiece at the ear alone, and the codes of two amplifiers
    /// don't tell how two transducers compare. `None`: as loud as the others. Not in the machine digest, as
    /// [`UemSetup::volume`] is not.
    pub earpiece_below_db: Option<Fact<u8>>,
    /// The phone's sounds at their default settings ([`VolumeRef`]); empty where not read, and every sound then plays
    /// as its words come, whatever its setting. Not in the machine digest: the machine never hears itself.
    pub volume: &'static [VolumeRef],
    /// The lines this phone's software reads the battery's voltage and the charge current by. `None` on the UPP boards:
    /// their node's battery keeps that family's. In the machine digest only where it is set.
    pub scale: Option<Fact<AdcScale>>,
    /// The FM radio at the volume it starts with ([`RadioRef`]), a row a way out; on a way without one a station plays
    /// as the companion's model has it (`ngfxe_pmic_uem::Uem::fm_gain`). Not in the machine digest, as `volume` is not.
    pub radio: &'static [RadioRef],
}

/// A thermometer on the power chip's A/D (the 5140's NTC): an NTC at the foot of a divider from a supply, both ends of
/// the divider on A/D channels. The phone computes the NTC's resistance, `R = r_top · sense / (supply − sense)`, and
/// the temperature by the B equation, `1/T = 1/T25 + ln(R/R25)/B`, with the constants its routine holds.
#[derive(Clone, Copy, Debug)]
pub struct UemThermometer {
    /// The channel on the divider's supply end.
    pub supply_channel: Fact<u8>,
    /// The channel on the NTC's end (a UEMEK's slot 14 counts: 14).
    pub sense_channel: Fact<u8>,
    /// What the supply end reads.
    pub supply_reading: Fact<u16>,
    /// The divider's resistor above the NTC, ohms.
    pub r_top_ohm: Fact<u32>,
    /// The NTC's resistance at 25 °C, ohms.
    pub r25_ohm: Fact<u32>,
    /// The NTC's B constant, kelvin.
    pub beta_k: Fact<u16>,
}

// The machine digest's entries (`crate::digest`).

digest_fields!(UemCond { reg => "reg", mask => "mask", eq => "eq", device => "device" });

digest_fields!(UemLoop {
    from => "from",
    to => "to",
    gate => "gate",
    gate_level => "gate-level",
    idle => "idle",
    conds => "conds",
});

digest_fields!(UemFacts {
    cbus_device => "cbus-device",
    adc_channels => "adc-channels",
    adc_bits => "adc-bits",
    loops => "loops",
});

digest_fields!(AdcReading { channel => "channel", value => "value" } skip { ev });

digest_fields!(ChargerLevels {
    vchar_in => "vchar-in",
    vchar_out => "vchar-out",
    ichar_on => "ichar-on",
    ichar_off => "ichar-off",
});

digest_fields!(AdcScale {
    vbat_uv => "vbat-uv",
    vbat_uv_per_count => "vbat-uv-per-count",
    ichar_ua => "ichar-ua",
    ichar_ua_per_count => "ichar-ua-per-count",
});

digest_fields!(HeadsetLevels {
    detect_in => "detect-in",
    detect_out => "detect-out",
    hook_open => "hook-open",
    hook_up => "hook-up",
    hook_down => "hook-down",
});

digest_fields!(StatusBits { set => "set", clear => "clear" });

digest_keys!(FmInput { Mic3 => "mic3" });

digest_keys!(LightOutput {
    Dlight => "dlight",
    DlightLevel => "dlight-level",
    Klight => "klight",
    KlightLevel => "klight-level",
    Called1 => "called1",
    Called2 => "called2",
});

digest_fields!(LightRouting { display => "display", keypad => "keypad" });

digest_fields!(UemThermometer {
    supply_channel => "supply-channel",
    sense_channel => "sense-channel",
    supply_reading => "supply-reading",
    r_top_ohm => "r-top-ohm",
    r25_ohm => "r25-ohm",
    beta_k => "beta-k",
});

/// A setup without its buzzer and its sounds' levels.
impl DigestRecord for UemSetup {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        let UemSetup {
            adc,
            charger,
            headset,
            backup,
            lights,
            thermometer,
            // how the phone's pulses sound: the machine never hears them, so snapshots and dies do not depend on it
            buzzer: _,
            fm_input,
            mic_gain,
            // how loud its sounds play, likewise
            earpiece_below_db: _,
            volume: _,
            scale,
            radio: _,
        } = self;
        w.field("adc", adc);
        w.field("charger", charger);
        w.field("headset", headset);
        w.field("backup", backup);
        w.field("lights", lights);
        w.field("thermometer", thermometer);
        // set on the boards that need it alone, so no other board's digest moves
        if let Some(input) = fm_input {
            w.field("fm-input", input);
        }
        if let Some(scale) = scale {
            w.field("scale", scale);
        }
        if let Some(MicGain { call, clip }) = mic_gain {
            w.field("mic-gain", call);
            if let Some(clip) = clip {
                w.field("mic-gain-clip", clip);
            }
        }
    }
}

digest_record!(UemSetup);
