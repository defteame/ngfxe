// SPDX-License-Identifier: MPL-2.0

//! The UPP line ([`SocKind::Upp`](crate::silicon::SocKind::Upp)): a revision's facts and a UPP node's attachment
//! points. Shared structs reach them only through enum variants ([`SocFacts::Upp`](crate::silicon::SocFacts::Upp),
//! [`Attach::Upp`](crate::part::Attach::Upp)), so no other family carries a UPP field (the chip-names rule).

use crate::digest::{DigestRecord, DigestWriter, digest_fields, digest_record};
use crate::fact::{Fact, FactValue};
use crate::part::{FlashBase, LcdView, Role};

/// A window of the address space: `bytes` from `base`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MemWindow {
    /// The first address.
    pub base: u32,
    /// Its size in bytes.
    pub bytes: u32,
}

impl FactValue for MemWindow {}

/// Where the boot ROM enters the flash: the ARM `B` it branches through. The rule is the die's; the target is the
/// image's, decoded from the branch.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct EntryRule {
    /// Where the branch word lives.
    pub branch_at: u32,
    /// The PC while it executes (the ARM pipeline: `branch_at + 8`).
    pub pc_at_branch: u32,
}

impl FactValue for EntryRule {}

/// One TESTIF connection-test line of the die: the GenIO data bit the firmware drives or senses while the line's enable
/// bit is set, and its UPP pin.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TestifLine {
    /// `TIFCTLPC` bit 0..11, or 12 + the `TIFCTHPC` bit.
    pub line: u8,
    /// The GenIO data bit carrying it.
    pub genio: u8,
    /// `true`: the board drives it into the UPP (the firmware senses it).
    pub upp_in: bool,
    /// The UPP pin's function name.
    pub pin: &'static str,
}

impl FactValue for TestifLine {}

/// A UPP8M revision's facts, die-side self-test facts included. The memory windows, chip-select base, raw alias and
/// entry rule match on every known UPP8M die but are written per die: each is a measurement of that die with its own
/// evidence.
#[derive(Clone, Copy, Debug)]
pub struct UppRevFacts {
    /// The ASIC id at `DSPMIF+0x00`, which the firmware's `hw_mdi` gates read.
    pub asic_id: Fact<u16>,
    /// The internal PDRAM (shared with the DSP).
    pub pdram: Fact<MemWindow>,
    /// The DSP window the MCU sees as RAM.
    pub dsp_window: Fact<MemWindow>,
    /// Where the EMIF decodes chip select 0 (the NOR).
    pub flash_cs0: Fact<u32>,
    /// The decrypt-bypass window (`addr | 0x08000000`); `0` when the die has none.
    pub flash_raw_alias: Fact<u32>,
    /// The boot ROM's reset branch.
    pub entry: Fact<EntryRule>,
    /// How many GenIO pins the PUP addresses (`bank * 16 + bit`).
    pub genio_pins: Fact<u8>,
    /// The level an input pad reads with nothing driving it.
    pub genio_float_level: Fact<u8>,
    /// The TESTIF connection-test lines, in the firmware's table order.
    pub testif_lines: Fact<&'static [TestifLine]>,
    /// Whether the public ROM's Thumb services preserve Thumb on return even when LR is even.
    /// `None` keeps the interworking return used by the existing UPP profiles.
    pub boot_rom_thumb_return: Option<Fact<bool>>,
    /// The status word the public ROM gives on a phone as it was sold, where a firmware shows it. `None` keeps the
    /// constant of Nokia's x86 builds (`0x90`), on which the existing UPP profiles run.
    pub boot_rom_status: Option<Fact<u32>>,
    /// Whether the MCU timer's counter starts on the first prescaler reload write.
    pub timer_start_on_reload: Option<Fact<bool>>,
    /// Whether the UIF codec interface is enabled from reset, before a write to its control register.
    pub codec_enabled_at_reset: Option<Fact<bool>>,
    /// The minimum extent of the MCU's API RAM aperture, when it extends beyond the mailbox cells.
    pub api_ram_bytes: Option<Fact<u32>>,
    /// Whether the DSP keeps a call's return address in its registers RETA and CFCT (the fast return) for the stack
    /// bits `10` of its reset vector. `None` keeps it on the stacks, where the existing UPP profiles run.
    pub dsp_fast_return: Option<Fact<bool>>,
    /// Whether the main processor can send a sound's words to the earpiece: the UIF's codec interface takes them and
    /// asks for more by DMA, and BRAIN's channel 1 runs in a ring for it. `None`: the DSP makes every sound, as on the
    /// existing UPP profiles.
    pub mcu_sound: Option<Fact<bool>>,
}

/// An attachment point of a UPP node: where a board part meets the die, with its board-side wiring (which GenIO line,
/// which window).
#[derive(Clone, Copy, Debug)]
pub enum UppPoint {
    /// The external memory bus, chip select 0 (survey:boards): a NOR die, decoded at the silicon's
    /// [`flash_cs0`](UppRevFacts::flash_cs0).
    FlashCs0,
    /// The external memory bus's RAM chip select.
    ExtRam {
        /// The window's base.
        base: Fact<u32>,
        /// The bytes the machine backs: the part's size, or more where a build touches past it.
        window: Fact<u32>,
    },
    /// The UIF 9-bit LCD link to the panel.
    Lcd {
        /// The GenIO line on the panel's reset input.
        reset_genio: Fact<u8>,
        /// The controller cells the glass shows.
        view: Fact<LcdView>,
    },
    /// The UIF camera port: a camera accelerator.
    Camera {
        /// The GenIO line on the accelerator's CE and the sensor's XSHUTDOWN.
        ce_genio: Fact<u8>,
    },
    /// Behind the camera accelerator (its CCP/CCI sensor port): the camera module.
    CameraSensor,
    /// The ACCIF IrDA lines.
    Ir {
        /// The GenIO line on the transceiver's SD / PWDWN input.
        sd_genio: Fact<u8>,
        /// Whether SD = 1 shuts it down.
        sd_active_high: Fact<bool>,
    },
    /// The SCU's RF control bus (`RFBUSCLK`, `RFBUSDA`, `RFBUSEN1X`) to the RF die.
    RfBus {
        /// The GenIO line on the RF die's reset input.
        reset_genio: Fact<u8>,
        /// Whether the line held high holds the die in reset.
        reset_active_high: Fact<bool>,
    },
    /// The same bus to an RF die whose board draws no reset line (the 1600's Hugin+).
    RfBusNoReset,
    /// A target of the CBUS master beside the power chip (the 5140's MagIC at device 7).
    Cbus {
        /// Its CBUS device number.
        device: Fact<u8>,
    },
    /// A current gauge, a target of the CBUS master beside the power chip whose identity the phone's software tests.
    Gauge {
        /// Its CBUS device number.
        device: Fact<u8>,
        /// What its identity register reads.
        id: Fact<u16>,
    },
    /// Three GenIO lines driving a three-wire bus (the FM receiver's W/R, clock and data).
    Genio3Wire {
        /// W/R (write/read select).
        wr: Fact<u8>,
        /// Clock.
        clk: Fact<u8>,
        /// Data.
        data: Fact<u8>,
    },
    /// A loudspeaker amplifier whose shutdown input a GenIO line drives: on while the line is high.
    Amplifier {
        /// The GenIO line on its shutdown input.
        shutdown_genio: Fact<u8>,
    },
    /// An amplifier for the loudspeaker and a stereo headset, its paths and volume set over three GenIO lines. It
    /// answers nothing, so the machine can't tell it is there ([`Part::unseen`](crate::part::Part::unseen)).
    HeadsetAmp {
        /// Enable, high while a word is sent.
        enable: Fact<u8>,
        /// Clock.
        clk: Fact<u8>,
        /// Data.
        data: Fact<u8>,
        /// The volume's step at which a new phone starts its FM radio on a headset, as the firmware sends it.
        radio_step: Fact<u8>,
        /// How far below its file a station plays then, dB, an even number: the room the louder steps have.
        radio_below_db: Fact<u8>,
    },
    /// A three-wire FM receiver with a separate tune/stereo output and external reference.
    FmWithStatus {
        /// W/R (write/read select).
        wr: Fact<u8>,
        /// Serial clock.
        clk: Fact<u8>,
        /// Serial data.
        data: Fact<u8>,
        /// Tune/stereo output.
        status: Fact<u8>,
        /// Reference-clock output from CTSI.
        reference: Fact<u8>,
        /// Rate in Hz of the reference used for tuning.
        reference_hz: Fact<u32>,
    },
}

impl UppPoint {
    /// Where the point decodes a flash die ([`Attach::flash_base`](crate::part::Attach::flash_base)): chip select 0 at
    /// the UPP die's [`flash_cs0`](UppRevFacts::flash_cs0) in `facts`, else none.
    pub const fn flash_base(&self, facts: Option<&UppRevFacts>) -> FlashBase {
        match (self, facts) {
            (UppPoint::FlashCs0, Some(f)) => FlashBase::At {
                base: f.flash_cs0,
                name: "chip select 0",
            },
            (UppPoint::FlashCs0, None) => FlashBase::At {
                base: Fact::Unknown("chip select 0 decodes on a UPP die alone, and this is none"),
                name: "chip select 0",
            },
            _ => FlashBase::NotFlash,
        }
    }

    /// What the point does on the node ([`Attach::role`](crate::part::Attach::role)).
    pub const fn role(&self) -> Role {
        match self {
            UppPoint::FlashCs0 => Role::Flash,
            UppPoint::ExtRam { .. } => Role::Ram,
            // the UIF LCD link drives the node's only display
            UppPoint::Lcd { view, .. } => Role::Display { view: Some(*view) },
            UppPoint::Camera { .. } => Role::CameraHost,
            UppPoint::CameraSensor => Role::CameraSensor,
            UppPoint::Ir { .. } => Role::Ir,
            UppPoint::RfBus { .. } | UppPoint::RfBusNoReset => Role::RfBus,
            UppPoint::Genio3Wire { .. } | UppPoint::FmWithStatus { .. } => Role::Fm,
            UppPoint::Cbus { .. } => Role::Sensor,
            UppPoint::Gauge { .. } => Role::CbusSlave,
            UppPoint::Amplifier { .. } | UppPoint::HeadsetAmp { .. } => Role::Amplifier,
        }
    }
}

// The machine digest's entries (`crate::digest`).

digest_fields!(MemWindow { base => "base", bytes => "bytes" });

digest_fields!(EntryRule { branch_at => "branch-at", pc_at_branch => "pc-at-branch" });

digest_fields!(TestifLine { line => "line", genio => "genio", upp_in => "upp-in", pin => "pin" });

impl DigestRecord for UppRevFacts {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        w.field("asic-id", &self.asic_id);
        w.field("pdram", &self.pdram);
        w.field("dsp-window", &self.dsp_window);
        w.field("flash-cs0", &self.flash_cs0);
        w.field("flash-raw-alias", &self.flash_raw_alias);
        w.field("entry", &self.entry);
        w.field("genio-pins", &self.genio_pins);
        w.field("genio-float-level", &self.genio_float_level);
        w.field("testif-lines", &self.testif_lines);
        if self.boot_rom_thumb_return.as_ref().and_then(Fact::value) == Some(true) {
            w.field("boot-rom-thumb-return", &true);
        }
        if let Some(status) = &self.boot_rom_status {
            w.field("boot-rom-status", status);
        }
        if self.timer_start_on_reload.as_ref().and_then(Fact::value) == Some(true) {
            w.field("timer-start-on-reload", &true);
        }
        if self.codec_enabled_at_reset.as_ref().and_then(Fact::value) == Some(true) {
            w.field("codec-enabled-at-reset", &true);
        }
        if let Some(bytes) = &self.api_ram_bytes {
            w.field("api-ram-bytes", bytes);
        }
        if self.dsp_fast_return.as_ref().and_then(Fact::value) == Some(true) {
            w.field("dsp-fast-return", &true);
        }
        if self.mcu_sound.as_ref().and_then(Fact::value) == Some(true) {
            w.field("mcu-sound", &true);
        }
    }
}

impl DigestRecord for UppPoint {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            UppPoint::FlashCs0 => w.variant("flash-cs0"),
            UppPoint::ExtRam { base, window } => {
                w.variant("ext-ram");
                w.field("base", base);
                w.field("window", window);
            }
            UppPoint::Lcd { reset_genio, view } => {
                w.variant("lcd");
                w.field("reset-genio", reset_genio);
                w.field("view", view);
            }
            UppPoint::Camera { ce_genio } => {
                w.variant("camera");
                w.field("ce-genio", ce_genio);
            }
            UppPoint::CameraSensor => w.variant("camera-sensor"),
            UppPoint::Ir {
                sd_genio,
                sd_active_high,
            } => {
                w.variant("ir");
                w.field("sd-genio", sd_genio);
                w.field("sd-active-high", sd_active_high);
            }
            UppPoint::RfBus {
                reset_genio,
                reset_active_high,
            } => {
                w.variant("rf-bus");
                w.field("reset-genio", reset_genio);
                w.field("reset-active-high", reset_active_high);
            }
            UppPoint::RfBusNoReset => w.variant("rf-bus-no-reset"),
            UppPoint::Cbus { device } => {
                w.variant("cbus");
                w.field("device", device);
            }
            UppPoint::Gauge { device, id } => {
                w.variant("gauge");
                w.field("device", device);
                w.field("id", id);
            }
            UppPoint::Amplifier { shutdown_genio } => {
                w.variant("amplifier");
                w.field("shutdown-genio", shutdown_genio);
            }
            UppPoint::HeadsetAmp {
                enable,
                clk,
                data,
                radio_step,
                radio_below_db,
            } => {
                w.variant("headset-amp");
                w.field("enable", enable);
                w.field("clk", clk);
                w.field("data", data);
                w.field("radio-step", radio_step);
                w.field("radio-below-db", radio_below_db);
            }
            UppPoint::Genio3Wire { wr, clk, data } => {
                w.variant("genio-3wire");
                w.field("wr", wr);
                w.field("clk", clk);
                w.field("data", data);
            }
            UppPoint::FmWithStatus {
                wr,
                clk,
                data,
                status,
                reference,
                reference_hz,
            } => {
                w.variant("fm-with-status");
                w.field("wr", wr);
                w.field("clk", clk);
                w.field("data", data);
                w.field("status", status);
                w.field("reference", reference);
                w.field("reference_hz", reference_hz);
            }
        }
    }
}

digest_record!(UppPoint);
