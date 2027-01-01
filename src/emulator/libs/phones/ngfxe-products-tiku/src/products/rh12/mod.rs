// SPDX-License-Identifier: MPL-2.0

//! The Nokia 6230 (RH-12) as data: one node with three agents (TI's TI925T and two Lead3s, the C-DSP and the A-DSP,
//! each with its own RHEA window and API RAM, and a dual-port RAM between them), NOR, NAND behind its adapter, SDRAM,
//! and an MMC card on the PDA block MMC001.
//!
//! - **Three boards by HWID** from the service bulletins ([`RH12_0660`], [`RH12_0700`], [`RH12_0720`]). Only the
//!   Bluetooth chip differs for the firmware, so the first two share [`NODE`] and the third has [`NODE_0720`].
//! - **The pairing**: images spelling RH-12, read from a Data Package and laid by `dct4-tiku`; both DSPs run their own
//!   code.
//! - **Eleven builds**, 03.14 to 05.50, each `Bringup`, their identities and DSP programs from the catalog's rows. Only
//!   05.50 has pins (for the reference variant, [`EURO_A`]) and its die pinned, the factory's first boot's.
//! - **The keys** ([`keypad::KEYPAD_RH12`]), shared by the three boards. The default look is the built-in package
//!   `rh-12`'s picture look `graphite`, its front.
//!
//! The plugs are the UEME's inputs, at the connectors ([`connectors::CONNECTORS_RH12`]) and as keys. Both lights follow
//! the UEME's DLIGHT (`UEM_SETUP`). What 05.50 takes as content is [`content`]'s.
//!
//! Sources: its level 3/4 parts list (the hardware matrix's 6230 row), schematics, bulletins and images. RH-12 and
//! RH-28 (6230b) share one manual and one electrical parts list; only the UI board and the antenna differ. The family's
//! images decrypt (`ngfxe-fw-crypt`'s `tiku`). ngfxe's survey `survey:tiku-wd2` read two of them, 05.50 among them,
//! with Nokia's register database and its x86 build (the product catalog's data/dct4/6230-rh12/). The facts measured
//! there are written here and on the die: the SDRAM's base, the MMC host, the DSPs' windows, the core and the CBUS
//! devices. The ADC tables and the NOR's identity are unread and stay unknown.

pub mod accessories;
pub mod connectors;
pub mod content;
pub mod keypad;

use ngfxe_desc::companion::uem::{
    AdcReading, AdcScale, ChargerLevels, HeadsetLevels, LightOutput, LightRouting, MicGain, RadioRef, SoundOutput,
    StatusBits, UemSetup, VolumeRef,
};
use ngfxe_desc::media::{MediaKind, MediaSlot, MediaSource};
use ngfxe_desc::soc::tiku::{PinUse, TikuPin, TikuPoint};
use ngfxe_desc::{
    Abilities, Attach, Band, Board, Build, BuildIdentity, BuildKind, BuildPins, BuildStatus, CableLists, Clock,
    ClockGraph, ClockRole, ClockSource, CodeId, Companion, CompanionSetup, Digest, DspDefaults, DspImpl, DspPlace,
    DspProgram, Endpoint, Ev, Fact, FilePin, FirmwarePairing, Fitment, HwidRange, ImageIdentity, ImageRole,
    ImageVersion, LcdView, Link, LinkKind, MadePayload, MadeRecord, NetProgram, NetRole, Node, PackageForm,
    PackageRule, Part, PartRef, ProcedureId, Product, RadioSystem, SlotPath, Variant, VariantBy,
};
use ngfxe_parts::{audio, camera, fm, ir, nand, nor, panels, power, ram, rf, tiku, uem, usb, wireless};

/// The matrix row every board fact below was read from.
const ROW: &str = "survey:boards (the hardware matrix's 6230 RH-12 row: the parts list p.38 D-rows, \
                   p.40 N-rows; the troubleshooting chapter pp.176-199 for D200)";

/// A citation of this product's catalog folder at the cell `$cell`.
macro_rules! folder {
    ($cell:literal) => {
        concat!("the product catalog, its folder dct4/6230-rh12, ", $cell)
    };
}

// --- the parts every board fits ---------------------------------------------------------------------------------------

/// D450, the NOR, at 0: TIKU boots from a real vector table at the flash's base. It holds the build's MCU image at
/// flash 0 \[C: prior:work\]. The MCU span is TIKU-ciphered and the hardware deciphers it on fetch, so the factory lays
/// plaintext. The image carries both DSPs' programs above the MCU's code, in the deciphered window: on 05.50 the
/// A-DSP's at flash `0x800000`, the C-DSP's at `0x8A0000` \[C: survey:tiku-wd2\].
static D450: Part = Part {
    refdes: Fact::c("D450", ROW),
    fit: Fitment::One(PartRef::Mem(&nor::NOR_4347041)),
    attach: &[Attach::Tiku(TikuPoint::Nor {
        base: Fact::c(
            0,
            "prior:work: flash based at 0x00000000 with a real 8-entry vector table, reset entry 0x200",
        ),
    })],
    ev: Ev::c(ROW),
};

/// D451, the NAND, behind a combo adapter (one package on the flash bus's chip select 1). It holds user data \[D:
/// prior:work, a TIKU 1.21 product's 256 Mbit 'user data'\]; whether the 'MM disk' FAT16 PPM is here or in the NOR is
/// not read. The phone's first start on an erased array formats it (05.50 writes 1,001 of its 1,024 blocks) \[C:run\];
/// the factory's first boot is that start, with the content extracted into it \[D\].
static D451: Part = Part {
    refdes: Fact::c("D451", ROW),
    fit: Fitment::One(PartRef::Nand(&nand::NAND_4347157)),
    attach: &[Attach::Tiku(TikuPoint::Nand {
        cs: Fact::c(
            1,
            "survey:tiku-wd2 (the map the firmware links): the NAND's adapter on the flash interface's chip select 1",
        ),
        interrupt: Fact::c(
            TikuPin::genio(28),
            "doc:rh12/schematics, sheets A-17 and A-37: the adapter's interrupt net on GENIO28",
        ),
    })],
    ev: Ev::c(ROW),
};

/// D455, the SDRAM.
static D455: Part = Part {
    refdes: Fact::c("D455", ROW),
    fit: Fitment::One(PartRef::Mem(&ram::SDRAM_4347039)),
    attach: &[Attach::Tiku(TikuPoint::Sdram {
        base: Fact::c(
            0x0A00_0000,
            "survey:tiku-wd2 and the map the firmware links: SDRAM at 0x0A000000 in the 05.50 image's linker \
             region table, 8 MB, the MMU's section table at its base (the catalog's data/dct4/6230-rh12/, \
             memory.ram, for the part)",
        ),
    })],
    ev: Ev::c(ROW),
};

/// N120, ZOCUS: the current gauge on the UEME's CBUS lines, at device 4.
static N120: Part = Part {
    refdes: Fact::c("N120", "survey:tiku-wd2 (the parts list's N120)"),
    fit: Fitment::One(PartRef::CurrentGauge(&power::ZOCUS_C_4341705)),
    attach: &[Attach::Tiku(TikuPoint::Cbus {
        device: Fact::c(
            4,
            "survey:tiku-wd2: the firmware's gauge driver (zocus) addresses CBUS device 4; doc:rh12/schematics, sheet \
             A-30: the gauge on the UEME's CBUS lines, clocked by the sleep clock, its interrupt pin not connected",
        ),
    })],
    ev: Ev::c(folder!("silicon.companions (survey:tiku-wd2)")),
};

/// N500, HELGO73A (the 6220's radio die, same code; its row here names this board's receive delay), on the RF control
/// bus; reset on GENIO6, the power amplifier's mode on GENIO3.
static N500: Part = Part {
    refdes: Fact::c("N500", "doc:rh12/PL p.40 (N500 4370949)"),
    fit: Fitment::One(PartRef::Rf(&rf::HELGO73A_UEME_4370949)),
    attach: &[Attach::Tiku(TikuPoint::RfBus {
        reset: Fact::c(
            TikuPin::genio(6),
            "doc:rh12/schematics, sheet A-37: 'Helga Reset' on GENIO6, beside the radio's two TX controls (TXP on \
             GENIO2, TXA on GENIO5) and the power amplifier's mode line ('Edge Mode', GENIO3)",
        ),
        pa_mode: Fact::c(
            TikuPin::genio(3),
            "doc:rh12/schematics, sheets A-37 and A-4/A-5: 'Edge Mode' on GENIO3, to the power amplifier, not the \
             radio die",
        ),
    })],
    ev: Ev::c(folder!("silicon.rf: HELGO73A (N500) 4370949 (doc:rh12/PL p.40)")),
};

/// The display module 4850339 (either maker's panel) on the display port; reset on GENIO4, tearing line on GPIO21.
static DISPLAY: Part = Part {
    refdes: Fact::c("I012", folder!("parts.display (survey:tiku-wd2)")),
    fit: Fitment::Alternatives {
        parts: &[PartRef::Panel(&panels::LR38860), PartRef::Panel(&panels::SEIKO_4850339)],
        default: 0,
        ev: Ev::s(
            "census:dct4 flash, names and platform: the firmware names two display makers, Sharp and Seiko, and one \
             driver by Sharp's part (lcd_color_lr38860); which a unit carries is not read [U]; the panel a driver names \
             chosen [S]",
        ),
    },
    attach: &[Attach::Tiku(TikuPoint::Dif {
        view: Fact::c(
            LcdView {
                org_row: 2,
                org_col: 2,
                rows: 128,
                cols: 128,
            },
            "survey:firmware: the 6230's display drivers (05.50 0x095DE8, 04.44 0x4697B6): the frame's window, rows and \
             columns 2..129; the glass the cells 1..130 (survey:tiku-wd2: 128 x 128 of 130 x 130 shown)",
        ),
        reset: Fact::c(
            TikuPin::genio(4),
            "doc:rh12/schematics, sheets A-14 and A-37: 'LCD Reset' on GENIO4",
        ),
        tearing: Fact::c(
            TikuPin::gpio(21),
            "doc:rh12/schematics, sheets A-14 and A-37: 'LCDTear' on GPIO21",
        ),
    })],
    ev: Ev::c(folder!("parts.display (survey:tiku-wd2)")),
};

/// The VGA camera module, raw on the camera port; clock, I²C and enable on GENIO24 to 27.
static CAMERA: Part = Part {
    refdes: Fact::Unknown(
        "the parts list's item of the module is not read; its connector is X900 (doc:rh12/schematics, sheet A-8)",
    ),
    fit: Fitment::One(PartRef::CameraModule(&camera::TCM8100MD_4858009)),
    attach: &[Attach::Tiku(TikuPoint::Ccp {
        clock: Fact::c(
            TikuPin::genio(24),
            "doc:rh12/schematics, sheets A-8 and A-37: 'CamClk' on GENIO24",
        ),
        i2c: Fact::c(
            [TikuPin::genio(25), TikuPin::genio(26)],
            "doc:rh12/schematics, sheets A-8 and A-37: 'SCL (I2C) Cam' on GENIO25, 'SDA (I2C) Cam' on GENIO26 (the \
             firmware bit-bangs them: survey:tiku-wd2)",
        ),
        shutdown: Fact::c(
            TikuPin::genio(27),
            "doc:rh12/schematics, sheets A-8 and A-37: 'Cam Enable' on GENIO27",
        ),
    })],
    ev: Ev::c(folder!("parts.camera (survey:tiku-wd2)")),
};

/// N350, the IrDA transceiver: receive and transmit on GPIO0 and 1, shutdown on GENIO23.
static N350: Part = Part {
    refdes: Fact::c("N350", "survey:tiku-wd2 (the parts list's N350)"),
    fit: Fitment::One(PartRef::Ir(&ir::CIM_50M5A)),
    attach: &[Attach::Tiku(TikuPoint::Pins {
        carries: PinUse::Ir,
        pins: Fact::c(
            &[TikuPin::gpio(0), TikuPin::gpio(1), TikuPin::genio(23)],
            "doc:rh12/schematics, sheet A-37: 'IrDa Rx' on GPIO0, 'IrDa Tx' on GPIO1, 'IrDa SD' on GENIO23",
        ),
    })],
    ev: Ev::c(folder!("parts.irda (survey:tiku-wd2)")),
};

/// N356, the FM tuner (the 6220's part, same code), on pins: its three-wire bus, the bus enable and its 32.768 kHz
/// reference.
static N356: Part = Part {
    refdes: Fact::c("N356", "survey:tiku-wd2 (the parts list's N356)"),
    fit: Fitment::One(PartRef::Fm(&fm::TEA5767HN)),
    attach: &[Attach::Tiku(TikuPoint::Pins {
        carries: PinUse::Fm,
        pins: Fact::c(
            &[
                TikuPin::gpio(22),
                TikuPin::gpio(24),
                TikuPin::gpio(25),
                TikuPin::gpio(40),
                TikuPin::genio(8),
            ],
            "doc:rh12/schematics, sheets A-34 and A-37: 'FMWrEn' on GPIO22, 'FMCtrlClk' on GPIO24, 'FMCtrlDa' on \
             GPIO25, 'FM BUSCTRL' on GPIO40, 'FMClk' (the sleep clock's 32.768 kHz) on GENIO8",
        ),
    })],
    ev: Ev::c(folder!("parts.fm: TEA5767HN (N356) 4341427 (survey:tiku-wd2)")),
};

/// N100, the USB transceiver beside the die's USB device block: mode, pull-up enable and suspend on GENIO14, 18 and 19.
static N100: Part = Part {
    refdes: Fact::c("N100", "survey:tiku-wd2 (the parts list's N100)"),
    fit: Fitment::One(PartRef::UsbTransceiver(&usb::CP2137_4370961)),
    attach: &[Attach::Tiku(TikuPoint::Usb {
        control: Fact::c(
            &[TikuPin::genio(14), TikuPin::genio(18), TikuPin::genio(19)],
            "doc:rh12/schematics, sheets A-29 and A-37: 'NUT SEMode' on GENIO14, 'USBPuEn' on GENIO18, 'USB Suspend' \
             on GENIO19",
        ),
    })],
    ev: Ev::c(folder!("parts.usb (survey:tiku-wd2)")),
};

/// N150, the loudspeaker amplifier, fed by the UEME's amplifier output pair; shutdown on a pin.
static N150: Part = Part {
    refdes: Fact::c("N150", "doc:rh12/PL p.19 (N150 4341429)"),
    fit: Fitment::One(PartRef::Amplifier(&audio::LM4890)),
    attach: &[Attach::Tiku(TikuPoint::Pins {
        carries: PinUse::Amplifier,
        pins: Fact::d(
            &[TikuPin::genio(30)],
            "doc:rh12/schematics, sheets A-7 and A-20: the amplifier's shutdown net 'IHF SD' from the main chip, read \
             as GENIO30 [D]; sheet A-37's list names no 'IHF SD' (its GENIO30 line is the 48 MHz clock option, not \
             fitted), so the line is to be read once more before a model drives it",
        ),
    })],
    ev: Ev::c(folder!("parts.audio: IHF amp LM4890 (N150) (survey:tiku-wd2)")),
};

/// The Bluetooth chip's pins, the same for both chips (the bulletin changes passive parts only): wake lines, reset and
/// UART on GENIO, the PCM link on GPIO26 to 29.
const BLUETOOTH_PINS: Attach = Attach::Tiku(TikuPoint::Pins {
    carries: PinUse::Bluetooth,
    pins: Fact::c(
        &[
            TikuPin::genio(12),
            TikuPin::genio(13),
            TikuPin::genio(15),
            TikuPin::genio(16),
            TikuPin::genio(20),
            TikuPin::genio(21),
            TikuPin::genio(22),
            TikuPin::gpio(26),
            TikuPin::gpio(27),
            TikuPin::gpio(28),
            TikuPin::gpio(29),
        ],
        "doc:rh12/schematics, sheets A-36 and A-37: 'BT Host Wake-up' GENIO12, 'BT Wake-up' GENIO13, 'BT_ResetB' \
         GENIO15, 'BT UART CTS' GENIO16, 'BT UART RX' GENIO20, 'BT UART TX' GENIO21, 'BT UART RTS' GENIO22, 'BT PCM \
         Clk', 'out', 'in' and 'sync' GPIO26-29",
    ),
});

/// N130 below HWID 0720: CSR's BlueCore2.
static N130_CSR: Part = Part {
    refdes: Fact::c("N130", "doc:rh12/SB-025 (the Bluetooth module, N130)"),
    fit: Fitment::One(PartRef::Bluetooth(&wireless::BC213143A_4370975)),
    attach: &[BLUETOOTH_PINS],
    ev: Ev::c("doc:rh12/SB-025 (29.10.04): HWID below 0720, the Bluetooth module 4370975"),
};

/// N130 from HWID 0720: ST's TJA4, on the CSR module's lines.
static N130_ST: Part = Part {
    refdes: Fact::c("N130", "doc:rh12/SB-025 (the Bluetooth module, N130)"),
    fit: Fitment::One(PartRef::Bluetooth(&wireless::TJA4_4376355)),
    attach: &[BLUETOOTH_PINS],
    ev: Ev::d(
        "doc:rh12/SB-025 (29.10.04): from HWID 0720 the Bluetooth module 4376355, which replaces the old one with six \
         of its peripheral parts changed and two removed -- no line of the main chip's changed [D]",
    ),
};

// --- the nodes ----------------------------------------------------------------------------------------------------------

/// The ACP-12's readings, 5,692 mV and 800 mA, by 05.50's A/D scales \[C:fw\]: with no calibration record (none is laid)
/// the firmware takes its own defaults, 2.8283 mV a count and, by channel, an offset and a gain on that: VCHAR 5.8 x
/// (16.404 mV a count), ICHAR 0.47 mA a mV (1.3293 mA a count).
const CHARGER: &str = "doc:rh12/system module p. 9 (the ACP-12 among the board's chargers), its plate 5.7 V and 800 mA \
                       [W], which charges a BL-5C in an hour and a half by Nokia's user guides [W]; survey:firmware: \
                       05.50's default calibration (0x74A898: the converter, 28283 / 10000 mV a count; 0x74A8C8, \
                       0x74A8D0: VCHAR 58000 / 10000, ICHAR 4700 / 10000), taken where its calibration records are \
                       absent (0xBEED4), applied at 0xBE9AA";

/// The board's A/D inputs. BSI (channel 6) is the battery's identification resistor: 75 kOhm for a normal battery; the
/// service battery's 3.3 kOhm and the test battery's 6.8 kOhm read 0x0021 and 0x0041 \[C: doc:rh12/system module p.
/// 20\]. BTEMP (channel 1) is the board's 47 kOhm thermistor at 25 C \[C: doc:rh12/schematics, sheet A-21\]. Both read
/// through a 100 kOhm pull-up to full scale, `1023 R / (R + 100k)` \[D: 05.50's power-up reason tests the median of
/// five BSI samples against the windows 0x0D-0x2D and 0x2E-0x5D; only a pull-up of 72-144 kOhm puts the service and
/// test batteries in them, survey:tiku-6230; 100 kOhm is the round value inside\]. VBAT (channel 12) is a full cell at
/// rest, 4.18 V; the node raises it while the charger's current flows (`ngfxe-node-tiku`'s `battery`). The headset
/// detect line (channel 5) is pulled up with nothing plugged in. PATEMP keeps the model's default: its channel is not
/// read \[U\].
static UEM_ADC: [AdcReading; 4] = [
    AdcReading {
        channel: 6,
        value: 0x01B6,
        ev: Ev::d("survey:tiku-6230 (75 kOhm through the 100 kOhm pull-up: above the two windows, a normal battery)"),
    },
    AdcReading {
        channel: 1,
        value: 0x0147,
        ev: Ev::d("survey:tiku-6230 (47 kOhm at 25 C through the same pull-up)"),
    },
    AdcReading {
        channel: 12,
        value: 0x0248,
        ev: Ev::d(
            "a full Li-ion cell's 4.18 V (doc:rh12/SM p.20: the BL-5C charged to 4.2 V) by 05.50's default scale, \
             2500 mV and 2.8744 mV a count (survey:firmware: 0x74A898, 0x74A8C0)",
        ),
    },
    AdcReading {
        channel: 5,
        value: 0x03FF,
        ev: Ev::s("survey:boards (the UEM family's boards: the line pulled up with nothing plugged in)"),
    },
];

/// The board's UEME setup: its A/D inputs, the charger's and the accessory connector's levels, its backup-cell bits and
/// its lights.
static UEM_SETUP: UemSetup = UemSetup {
    adc: &UEM_ADC,
    // inside the windows 05.50's charger identification takes, 5250..9550 mV (0x9DE80) and 170..930 mA (0x9DEB4)
    charger: ChargerLevels {
        vchar_in: Fact::d(0x015B, CHARGER),
        vchar_out: Fact::d(
            0x0002,
            "survey:boards (the UEM family's boards: the input with no charger)",
        ),
        ichar_on: Fact::d(0x025A, CHARGER),
        ichar_off: Fact::d(
            0x0004,
            "survey:boards (the UEM family's boards: the charge switch open)",
        ),
    },
    // 05.50's accessory server compares the counts with the UPP builds' thresholds: channel 5 above 0x27F is nothing
    // plugged in (0xAF736), channel 13 at 0x200 or below the button pressed (0xB105C)
    headset: HeadsetLevels {
        detect_in: Fact::c(0x0000, "survey:boards (\"non-ACI accessory => ACI line ~0 V\")"),
        detect_out: Fact::d(0x03F0, "survey:boards (the UEM family's boards: the line at rest)"),
        hook_open: Fact::d(
            0x03F5,
            "survey:boards (the UEM family's boards: HookInt with nothing plugged in)",
        ),
        hook_up: Fact::d(0x0296, "survey:boards (the UEM family's boards: the microphone's bias)"),
        hook_down: Fact::d(
            0x0195,
            "survey:boards (the UEM family's boards: the button shorting it)",
        ),
    },
    backup: Fact::s(
        StatusBits {
            set: 0x0800,
            clear: 0x0020,
        },
        "survey:boards (the UEM family's boards: a charged backup cell's UEMStatusR bits, the UEMK's and the UEMEK's \
         alike); survey:tiku-6230 (05.50's ST_BACKUP_BATT_TEST reads UEMStatusR, slot 0x1F, as theirs does) [C]",
    ),
    lights: Fact::c(
        LightRouting {
            display: LightOutput::Dlight,
            keypad: LightOutput::Dlight,
        },
        "survey:tiku-6230 (the service manual's LED driver, pp. 34-35: the display's three LEDs and the keypad's two on \
         one boost converter that sleeps while DLIGHT is low, each group with a PWM level of its own; 05.50 switches \
         DLIGHT with the display's light and fades it through device 2's 0x09, and leaves KLIGHT on with no level \
         written, so the keypad lights while DLIGHT does; its level taken as the display's is [S]) [C:run]",
    ),
    thermometer: None,
    buzzer: None,
    fm_input: None,
    mic_gain: Some(MicGain {
        call: Fact::c(15, CALL_RUN),
        clip: Some(Fact::c(9, CLIP_RUN)),
    }),
    earpiece_below_db: Some(Fact::s(6, EARPIECE)),
    volume: &VOLUME,
    scale: Some(Fact::c(
        AdcScale {
            vbat_uv: 2_500_000,
            vbat_uv_per_count: 2_874,
            ichar_ua: 0,
            ichar_ua_per_count: 1_329,
        },
        "survey:firmware: 05.50's own values (0x74A898, 0x74A8C0, 0x74A8D0, applied at 0xBE9AA where the phone holds \
         no calibration: 2.8283 mV a count of a reading, then 2,500 mV + 1.0163 times that of VBAT and 0.47 mA a mV of \
         ICHAR) [C:fw]",
    )),
    radio: &RADIO,
};

/// Where [`VOLUME`] was read.
const VOLUME_RUN: &str = "ngfxe:src/emulator/apps/ngfxe-cli (`ngfxe run --uem-log` on 05.50's factory die from \
                          power-on at its defaults: a key tone, a ringing tone and a call answered, the UEME's audio \
                          registers logged) [C:run]";

/// Where the call's outputs and microphones were read.
const CALL_RUN: &str = "ngfxe:src/emulator/apps/ngfxe-cli (`ngfxe run --uem-log 0x15-0x18` on 05.50 from its idle \
                        screen: a call answered, given to the loudspeaker and back, a headset plugged in and pulled \
                        during it, the FM radio and an MP3 through the headset; device 2's audio registers logged). \
                        The microphone's gain code is 15 in the call on the phone's own microphone and on the \
                        headset's, 9 on the loudspeaker [C:run]";

/// Where the microphone's gain in a recording was read.
const CLIP_RUN: &str = "ngfxe:tests/tests/tiku_devices.rs (05.50 from its idle screen: a video clip and a voice memo \
                        of one sound at the microphone recorded and played, a call at the ear and on the loudspeaker; \
                        device 2's 0x15 to 0x17 read in each). The clip is recorded at gain code 9, less for a loud \
                        voice, with no output selected, the memo at 15 with the earpiece selected; played back they \
                        are about as loud as each other where the clip's 9 goes in as the call's 15 does. With a \
                        headset in, a clip is recorded at 15 [C:run]";

/// Why the earpiece is heard below the other outputs.
const EARPIECE: &str = "ngfxe:src/emulator/libs/hardware/ngfxe-pmic-uem/src/level.rs (chosen: a call on the \
                        loudspeaker is to stand out from one at the ear; the levels of the 6230's earpiece and \
                        loudspeaker are in no document read, and the codes set two different amplifiers) [S]";

/// The 6230's sounds at their defaults (`ngfxe_pmic_uem::level`), as 05.50 writes them: device 2's `0x16` output
/// select and left attenuator for the earpiece and a headset, its `0x17` for the loudspeaker's amplifier (the gain in
/// bits 5:1). Its start-up tune goes out on the amplifier at 19, below the ringing tone's 21 \[C:run\].
static VOLUME: [VolumeRef; 6] = [
    VolumeRef {
        name: "key tones",
        output: SoundOutput::Ear,
        mic: Fact::c(false, VOLUME_RUN),
        code: Fact::c(5, VOLUME_RUN),
    },
    VolumeRef {
        name: "ringing tone",
        output: SoundOutput::Pa,
        mic: Fact::c(false, VOLUME_RUN),
        code: Fact::c(21, VOLUME_RUN),
    },
    VolumeRef {
        name: "a call",
        output: SoundOutput::Ear,
        mic: Fact::c(true, VOLUME_RUN),
        code: Fact::c(6, VOLUME_RUN),
    },
    VolumeRef {
        name: "a call on the loudspeaker",
        output: SoundOutput::Pa,
        mic: Fact::c(true, CALL_RUN),
        code: Fact::c(17, CALL_RUN),
    },
    VolumeRef {
        name: "a call through a headset",
        output: SoundOutput::Hf,
        mic: Fact::c(true, CALL_RUN),
        code: Fact::c(6, CALL_RUN),
    },
    VolumeRef {
        name: "music and the radio through a headset",
        output: SoundOutput::Hf,
        mic: Fact::c(false, CALL_RUN),
        code: Fact::c(11, CALL_RUN),
    },
];

/// Where [`RADIO`] was read.
const RADIO_RUN: &str = "ngfxe:src/emulator/apps/ngfxe-cli (`ngfxe run --uem-log 0x15-0x18` on 05.50: the FM radio on \
                         the loudspeaker at its ten volumes, device 2's audio registers logged). It starts at device \
                         2's 0x15 0x00D5 and 0x17 0x0FEB; two presses up add 2 dB each by 0x17, and the four after \
                         them 1.5 dB each by 0x15's microphone gain, up to 0x10D5 [C:run]";

/// The FM radio on the loudspeaker as it starts. Through a headset it plays by [`VOLUME`]'s row.
static RADIO: [RadioRef; 1] = [RadioRef {
    name: "the radio on the loudspeaker",
    output: SoundOutput::Pa,
    input: Some(Fact::c(0, RADIO_RUN)),
    code: Fact::c(21, RADIO_RUN),
    below_db: Fact::s(
        0,
        "ngfxe:docs/architecture/sound.md (as its file, as every sound at its default; the loudest is 10 dB above it) \
         [S]",
    ),
}];

/// Evidence for [`SELFTEST_NETS`], the nets the power-up loop tests close between the die and its UEME. Their pins
/// carry the names of the UPP8M–UEM interface, which the TIKU EDGE die keeps: the pads the pin-function block's
/// connection-test lines switch to the GenIO bits, and the MBUS pad's two lines.
const NET_EV: Ev = Ev::d(
    "survey:tiku-6230 (the TIKU EDGE die and the UEME keep the UPP8M-UEM interface's pads by name; 05.50's loop tests \
     drive and sense the UPP8M's GenIO bits through FIFCTLR and close their loops in the UEME, every one of them \
     passing on these nets [C:run])",
);

/// A plain net from a pin of the die to a pin of the node's UEME.
const fn net(die: &'static str, uem: &'static str) -> Link {
    Link {
        kind: LinkKind::Net(NetRole::Signal),
        a: Endpoint::Soc(die),
        b: Endpoint::Companion(0, uem),
        ev: NET_EV,
    }
}

/// The fifteen self-test nets, the MBUS pad's last.
static SELFTEST_NETS: [Link; 15] = [
    net("EARDATA", "EARDATA"),
    net("MICDATA", "MICDATA"),
    net("TXID", "TXID"),
    net("RXID", "RXID"),
    net("TXQD", "TXQD"),
    net("RXQD", "RXQD"),
    net("AUXDA", "AUXD"),
    net("UEMINT", "UEMINT"),
    net("SLEEPX", "SLEEPX"),
    net("SLEEPCLK", "SLEEPCLK"),
    net("GENIO29", "SIMCLKI"),
    net("GENIO31", "SIMIODAI"),
    net("GENIO30", "SIMIOCTRL"),
    Link {
        kind: LinkKind::Net(NetRole::MbusTx),
        a: Endpoint::Soc("MBUSTX"),
        b: Endpoint::Companion(0, "MBUSTX"),
        ev: NET_EV,
    },
    Link {
        kind: LinkKind::Net(NetRole::MbusRx),
        a: Endpoint::Soc("MBUSRX"),
        b: Endpoint::Companion(0, "MBUSRX"),
        ev: NET_EV,
    },
];

/// The UEME with the board's setup.
const UEME: Companion = Companion {
    part: &uem::UEME,
    setup: CompanionSetup::Uem(&UEM_SETUP),
};

/// The node of HWID 0660 and 0700: TIKUEDGE v1.11 (three agents: the TI925T and two Lead3s), its UEME and CSR's
/// Bluetooth chip.
pub static NODE: Node = Node {
    id: "tiku",
    silicon: &tiku::TIKUEDGE_V1_11,
    companions: &[UEME],
    parts: &[
        &D450, &D451, &D455, &N120, &N500, &DISPLAY, &CAMERA, &N350, &N356, &N100, &N150, &N130_CSR,
    ],
    links: &SELFTEST_NETS,
    lights: &[],
};

/// The node from HWID 0720: [`NODE`] with ST's Bluetooth chip.
pub static NODE_0720: Node = Node {
    id: "tiku",
    silicon: &tiku::TIKUEDGE_V1_11,
    companions: &[UEME],
    parts: &[
        &D450, &D451, &D455, &N120, &N500, &DISPLAY, &CAMERA, &N350, &N356, &N100, &N150, &N130_ST,
    ],
    links: &SELFTEST_NETS,
    lights: &[],
};

/// The MMC card slot on the PDA block MMC001 (not a second SIM interface), with its socket's supply line. The node's
/// other media, the NOR and the NAND, are found by their parts' roles (`ngfxe_desc::media::of`). The card's socket is
/// not one of the node's parts.
pub static MMC: MediaSlot = MediaSlot {
    name: "mmc",
    node: &NODE,
    kind: MediaKind::Card {
        at: Attach::Tiku(TikuPoint::Mmc {
            supply: Fact::c(
                TikuPin::gpio(23),
                "doc:rh12/schematics, sheets A-19, A-20 and A-37: the card supply's regulator enabled by GPIO23",
            ),
        }),
    },
    source: MediaSource::Handset,
    ev: Ev::c(
        "survey:tiku-wd2: the MMC host is the PDA block MMC001 at 0x0C3C8000 (Nokia's register database, 30 \
         code sites in the 05.50 image), its 1-bit card bus on GPIO15-19 through the UEME's second SIM level shifters \
         -- which is what the manual's 'SIM interface plus a 2nd SIM interface used for MMC' means (prior:work, \
         a system module manual pp.16-17); no second SIMIF is in any table",
    ),
};

// --- the boards ---------------------------------------------------------------------------------------------------------

/// The reference oscillator.
static REFERENCE: Clock = Clock {
    id: "reference",
    role: ClockRole::Reference,
    hz: Fact::d(
        26_000_000,
        "a GSM DCT-4.5 board: the family's 26 MHz reference, the CTSI at 13 MHz on a TIKU 1.21 product (prior:work) \
         [D]; the parts list row read here names no oscillator",
    ),
    source: ClockSource::Crystal,
};

/// The clock graph: the MCU's 124.8 MHz and the DSPs' 148.0 MHz (a TIKU 1.21 product's DPLLs) are rational domains
/// of the UPP base.
static CLOCKS: ClockGraph = ClockGraph {
    master_hz: Fact::s(
        2_340_000_000,
        "design:architecture's UPP base kept; a TIKU 1.21 product's 124.8, 148.0 and 48 MHz (prior:work) are 18.75, \
         585/37 and 48.75 ticks -- rational domains [D]",
    ),
    clocks: &[&REFERENCE],
};

/// The bands every board tunes.
const BANDS: Fact<&[Band]> = Fact::c(
    &[Band::Egsm900, Band::Dcs1800, Band::Pcs1900],
    folder!("identity.radio: EGSM900/1800/1900 (doc:rh12/SM p.9)"),
);

/// The UPP boards' stand-in: an idle phone camped on a cell.
const DRAW_MA: Fact<u32> = Fact::s(
    15,
    "survey:boards (an idle phone camped on a cell; nothing measures it)",
);

/// HWID 0660, PWB EZ4A_10: the board the schematics v3.0 draw, with CSR's Bluetooth chip.
pub static RH12_0660: Board = Board {
    id: "rh12-0660",
    title: "Nokia 6230 (RH-12), HWID 0660",
    hwid: Fact::c(
        HwidRange::one("0660"),
        "doc:rh12/SB-026 (13.12.04): 'HWID has been changed from 0660 to 0700' -- the PWB EZ4A_10's, the board of \
         the schematics v3.0; no earlier HWID is named",
    ),
    nodes: &[&NODE],
    links: &[],
    clocks: &CLOCKS,
    bands: BANDS,
    step_node: &NODE,
    ui_node: &NODE,
    keys: &keypad::KEYPAD_RH12,
    battery: Some(&power::BL5C),
    draw_ma: DRAW_MA,
    legality: &[],
    bulletins: &[],
    connectors: &connectors::CONNECTORS_RH12,
    poses: &[],
};

/// HWID 0700, PWB ez4a_11: [`RH12_0660`] with other keyboard filters and four passive changes no firmware reads.
pub static RH12_0700: Board = Board {
    id: "rh12-0700",
    title: "Nokia 6230 (RH-12), HWID 0700",
    hwid: Fact::c(
        HwidRange::one("0700"),
        "doc:rh12/SB-026 (13.12.04): PWB ez4a_11, HWID 0700 -- two capacitors and a resistor moved or added, the \
         keyboard filters Z300 and Z301 of another code; doc:rh12/SB-025: the CSR module below HWID 0720",
    ),
    nodes: &[&NODE],
    links: &[],
    clocks: &CLOCKS,
    bands: BANDS,
    step_node: &NODE,
    ui_node: &NODE,
    keys: &keypad::KEYPAD_RH12,
    battery: Some(&power::BL5C),
    draw_ma: DRAW_MA,
    legality: &[],
    bulletins: &[],
    connectors: &connectors::CONNECTORS_RH12,
    poses: &[],
};

/// HWID 0720: ST's Bluetooth chip in place of CSR's.
pub static RH12_0720: Board = Board {
    id: "rh12-0720",
    title: "Nokia 6230 (RH-12), HWID 0720",
    hwid: Fact::c(
        HwidRange::one("0720"),
        "doc:rh12/SB-025 (29.10.04): 'New Bluetooth module (code 4376355) has been introduced for RH-12 since HWID \
         0720'",
    ),
    nodes: &[&NODE_0720],
    links: &[],
    clocks: &CLOCKS,
    bands: BANDS,
    step_node: &NODE_0720,
    ui_node: &NODE_0720,
    keys: &keypad::KEYPAD_RH12,
    battery: Some(&power::BL5C),
    draw_ma: DRAW_MA,
    legality: &[],
    bulletins: &[],
    connectors: &connectors::CONNECTORS_RH12,
    poses: &[],
};

// --- the pairing, its package and its variant ---------------------------------------------------------------------------

/// Evidence from extracting 05.50's two packages: the product folder in the solid archive.
const PACKAGE_READ: &str = "ngfxe:ngfxe-fw extract of 05.50's two Data Packages (DP 172.0 and 174.0): each \
                            installer's cabinets, its product folder rh-12 with RH_12.ini and a <code>.ini per product \
                            code, the solid archive.dpc with the flash files [C:run]";

/// How a package of an RH-12 build is read: a Data Package whose product folder's flash templates name the MCU file
/// and the language and content packs by the variant's letters, every flash file in the solid `archive.dpc`. The
/// variant is chosen by product code, and the die is made by `dct4-tiku`'s first boot, from the installer alone.
/// Whether a product file's records start a die is unknown.
static PACKAGE: PackageRule = PackageRule {
    form: PackageForm::DataPackage,
    variant: VariantBy::ProductFile,
    sw_type: None,
    pm_sources: Fact::Unknown(
        "05.50's die is made from its installer alone, with no product file, and started; whether a product file's \
         records start one is a trial's to say",
    ),
    made: Fact::Unknown("what a die laid without a product file lacks is a trial's to say"),
    settings: None,
    first_start: None,
    loader: None,
    procedure: ProcedureId("dct4-tiku"),
    content_id: None,
    ev: Ev::c(
        "ngfxe:ngfxe-fw extract of 05.50's packages: RH_12.ini's flash templates (Imagefile rh12_28_11005.500, \
         PPMFile rh12_28_11005.50?, ContentFile rh12_28_11005.50.ucp_?), a <code>.ini per product code naming its \
         PpmId and ContentPackageId, the files in archive.dpc [C:run]; the procedure by the image platform \
         (census:dct4: C2 'TIKU BT2', its flashing procedure 'TIKU ALGORITHM')",
    ),
};

/// Euro A Latin, Graphite: product code 0509077, language and content packs `a`. The reference variant \[S\]: the
/// lowest product code of the Euro A group.
pub static EURO_A: Variant = Variant {
    code: Fact::s(
        "0509077",
        "ngfxe:ngfxe-fw extract of 05.50's packages (0509077.ini: ProductType RH-12, 'Euro A Latin, Graphite'); \
         chosen: the lowest code of the Euro A group [C:run, S]",
    ),
    group: Fact::c("Euro A Latin, Graphite", PACKAGE_READ),
    operator: None,
    packs: &[
        (
            ImageRole::Ppm,
            Fact::c(
                "a",
                "ngfxe:ngfxe-fw extract of 05.50's packages (0509077.ini's PpmId) [C:run]",
            ),
        ),
        (
            ImageRole::Ucp,
            Fact::c(
                "a",
                "ngfxe:ngfxe-fw extract of 05.50's packages (0509077.ini's ContentPackageId) [C:run]",
            ),
        ),
    ],
    version: None,
    ev: Ev::s(
        "ngfxe:ngfxe-fw extract of 05.50's packages (the variant of the reference die: no product file names one)",
    ),
};

/// The home page of the tenth web connection set, `http://` and no more: what the package's own empty web settings
/// (`empty.ws2`, which the variant 0521739 gets) write there. The texts of a connection set are records of id 39, 19 a
/// set, the home page the first, 16-bit characters.
///
/// The phone keeps 161 connection sets. At each start it adds up the bytes of all their texts, and where there are none
/// it takes the sets for missing and writes every one of them anew: 71,300 words of flash, five seconds of the start.
/// The first variant's settings hold no web set, so its phone does that until a connection setting is saved; the factory
/// set leaves the texts empty. With one text in them the phone keeps the sets it has.
const WEB_SET_10: MadeRecord = MadeRecord {
    id: 39,
    sub: 9 * 19,
    payload: MadePayload::Words(&[0x68, 0x74, 0x74, 0x70, 0x3A, 0x2F, 0x2F]),
};

/// *Auto-update of date and time* On, so that a new phone takes the network's time as it registers, ngfxe's choice as
/// on the DCT-4 phones (`ngfxe-products-upp`'s settings); the factory set leaves it Off. It is item 8 of record 96/0,
/// the phone's time and date settings: Off 3, On 1, Confirm first 2.
const AUTO_UPDATE: MadeRecord = MadeRecord {
    id: 96,
    sub: 0,
    payload: MadePayload::Words(&[
        0x0000, 0x0001, 0x0001, 0x0001, 0x0001, 0x0001, 0x000A, 0x000A, 0x0001, 0x001E, 0x003F, 0x0064,
    ]),
};

/// ngfxe's own settings on a new 6230.
static SETTINGS_0550: [MadeRecord; 2] = [WEB_SET_10, AUTO_UPDATE];

/// Why the two are written: the evidence of [`PINS_0550`]'s `settings`.
const SETTINGS_0550_WHY: &str = "ngfxe:ngfxe-fw extract of 05.50's packages (empty.ws2, the web settings of 0521739: \
                                 each set's home page http://, the other texts empty); the start with and without a \
                                 text in the sets, the words written to the flash counted [C:run]. Auto-update of date \
                                 and time On: the record the phone writes when it is set to On in the menu, the same \
                                 twelve words, item 8 1; after the factory set they are the same with item 8 3, Off \
                                 [C:run] (ngfxe:tests/scenarios/tiku/scenarios.toml, network-time)";

/// What 05.50's die is made from: DP 174.0 (the later of its two packages: the earlier's product codes and four more),
/// its members for product code 0509077, and no product file.
static PINS_0550: BuildPins = BuildPins {
    package: FilePin {
        name: "RH-12_dp_v_174.0_mcusw05.50.exe",
        digest: Digest {
            size: 37_276_632,
            sha256: "60b33b2961156448ac355566814da0e337deb4bcefa2a867b02caa9c9a988fd6",
        },
    },
    variant_package: None,
    container: Some("archive.dpc"),
    members: &[
        (ImageRole::Mcu, "rh12_28_11005.500"),
        (ImageRole::Ucp, "rh12_28_11005.50.ucp_a"),
        (ImageRole::Ppm, "rh12_28_11005.50a"),
    ],
    pack_digests: &[
        Digest {
            size: 1_582_996,
            sha256: "0c6b03a988e34b87e7530341dcbd0217fd494ccdb57be917c0e72054c234f425",
        },
        Digest {
            size: 1_573_548,
            sha256: "e921ec85d8f016e92383614c2840712cab38ba37b7acfc6d7a24b11149d62bea",
        },
    ],
    product_file: None,
    mcu: Some(Digest {
        size: 9_681_992,
        sha256: "1c72832b24ed1261cffabe9c5ef426d2f3a6486a273ccd771296173c4f88ba08",
    }),
    board: &RH12_0660,
    settings: Fact::c(&SETTINGS_0550, SETTINGS_0550_WHY),
    ev: Ev::c(folder!(
        "builds.yaml (the build's two packages, their sizes and \
         SHA-256s; doc:rh12/SB-034: DP 174.0 adds a product code); ngfxe:ngfxe-fw extract of both packages (DP 172.0's \
         275 product codes all DP 174.0's 279) and decrypt of the MCU member (9,681,992 bytes, the build's key) [C:run]"
    )),
};

// --- the builds ---------------------------------------------------------------------------------------------------------

/// 05.50's places of its two programs, read in its boot code.
const PLACE_READ: &str = "survey:tiku-wd2: the boot code's own places of the two programs in this build -- the \
                          A-DSP's at flash 0x800000, the C-DSP's at 0x8A0000 [C]; each length the library census's, \
                          its end found by rule (census:dct4, rule `tiku-heads`) [D]";

/// Another build's places: the census's starts.
const PLACE_CENSUS: &str = "census:dct4 DSP programs: the program's start in this build's decrypted MCU image (the \
                            catalog's row of it: at, size), its end found by rule (rule `tiku-heads`) [D]";

/// One DSP program of a build in `slot`, from flash `flash`. Its identity `code` and length `bytes` are the library
/// census's, as the build's row in the product catalog's `dct4/6230-rh12/builds.yaml` states them (the product
/// catalog's test holds them equal); `place` says how its place is known.
const fn program(slot: &'static str, code: &'static str, bytes: u32, flash: u32, place: &'static str) -> DspProgram {
    DspProgram {
        slot: SlotPath(slot),
        place: Fact::d(
            DspPlace {
                flash,
                bytes: Some(bytes),
            },
            place,
        ),
        code: Fact::d(
            CodeId::of_hex(code),
            "census:dct4: the library census's row of this build's decrypted MCU image, the SHA-256 of the \
             program's bytes, its end found by rule [D]",
        ),
        ev: Ev::c(
            "survey:tiku-wd2: the boot hands each DSP the descriptor of its own program's page and sets \
             that DSP's nibble of SCR to its region; which program is whose is the boot code's",
        ),
        mailbox: Fact::Unknown(
            "how each TIKU program lays out the mailbox it shares with the MCU is not read (survey:tiku-wd2 reads \
             the programs' places, not their rings)",
        ),
    }
}

/// A build's two programs: the A-DSP's 640 KiB at the region's base `0x800000`, the C-DSP's at `0x8A0000`.
const fn programs(adsp: &'static str, cdsp: &'static str, cdsp_bytes: u32, place: &'static str) -> [DspProgram; 2] {
    [
        program("tiku.adsp", adsp, 655_360, 0x0080_0000, place),
        program("tiku.cdsp", cdsp, cdsp_bytes, 0x008A_0000, place),
    ]
}

/// A `Bringup` build: its identity and two programs from its catalog row.
macro_rules! bringup {
    ($id:literal, $title:literal, $major:literal, $minor:literal, $programs:expr, $ev:expr) => {
        Build {
            id: $id,
            kind: BuildKind::Retail,
            title: $title,
            identity: BuildIdentity::Images(&[ImageVersion::mcu("RH-12", $major, $minor)]),
            variants: &[],
            content: None,
            pins: None,
            landmarks: None,
            dsp: None,
            dsp_programs: &$programs,
            accessory_ids: None,
            status: BuildStatus::Bringup {
                die: None,
                bare_die: None,
                media: &[],
            },
            ev: Ev::c($ev),
        }
    };
}

/// MCU SW 05.50 (dated 07-07-05), the newest, and the image `survey:tiku-wd2` read. `Bringup`; its pins name the
/// package, members and key a die is laid from, on the first board, and the die the factory's first boot makes from
/// them is pinned (`tests/tests/tiku_first_boot.rs`). Both DSPs run their own code.
pub static V0550: Build = Build {
    id: "rh12-v0550",
    kind: BuildKind::Retail,
    title: "6230 RH-12, MCU 05.50",
    identity: BuildIdentity::Images(&[ImageVersion::mcu("RH-12", 5, 50)]),
    variants: &[&EURO_A],
    content: Some(&content::RH12_0550),
    pins: Some(&PINS_0550),
    landmarks: None,
    dsp: None,
    dsp_programs: &programs(
        "c9eb09e6b183fa683fa0429feaa4fc1f60367af2609dcd5f48a50034a2c2c94e",
        "941d9388db2cbb5580a94f22119c3223e36564d876e191e5ae2fd13a12694df3",
        393_216,
        PLACE_READ,
    ),
    accessory_ids: Some(&accessories::V0550),
    status: BuildStatus::Bringup {
        die: Some("09d5686c9dde52d69e416096fb6e3362c0524cc6489a47b6f48d51ab0d8819c4"),
        bare_die: None,
        media: &[(
            "tiku.nand",
            "19a39c3a48e644cf2a5d95d3f638b890d21de1c6b5e9bd90d68c4222735d2702",
        )],
    },
    ev: Ev::c(folder!(
        "builds.yaml: the build \
         1c72832b24ed1261cffabe9c5ef426d2f3a6486a273ccd771296173c4f88ba08 (MCU 5.50, 07-07-05); survey:tiku-wd2 (the \
         image the survey decrypted and read)"
    )),
};

/// MCU SW 05.40 (dated 18-04-05).
pub static V0540: Build = bringup!(
    "rh12-v0540",
    "6230 RH-12, MCU 05.40",
    5,
    40,
    programs(
        "386b36dd76ce419a4c3083a167a473f9e2a6219b9052d958078c610f6452f89d",
        "376b47dc3332924c1c2b88daf9df312996a9ac27f3f94c67ef673405154a5400",
        393_216,
        PLACE_CENSUS
    ),
    folder!(
        "builds.yaml: the build \
         4ae977d9ac4a7050d15e1c1715cd8917da0474b2d39e4555529c4a3c063a90a1 (MCU 5.40, 18-04-05)"
    )
);

/// MCU SW 05.35 (dated 03-02-05), in three packages (one of them RH-28's).
pub static V0535: Build = bringup!(
    "rh12-v0535",
    "6230 RH-12, MCU 05.35",
    5,
    35,
    programs(
        "f92249d5a753adea16e8fa37e4608b6c70532809b811bf736480da0b17f8076f",
        "b80a91c93554b546f2100ff30b7a55cf821b1ba223c487aafdd5be2d570daf49",
        393_216,
        PLACE_CENSUS
    ),
    folder!(
        "builds.yaml: the build \
         be46761626db4a487e4cf35a07af3d8458f5901bb051777af3ab41830d3cf83d (MCU 5.35, 03-02-05)"
    )
);

/// MCU SW 05.26 (dated 21-12-04).
pub static V0526: Build = bringup!(
    "rh12-v0526",
    "6230 RH-12, MCU 05.26",
    5,
    26,
    programs(
        "489078edeed656df370d9475b18dff9716f736de090edb061a5757d088f4d10a",
        "c4a238ec565a11ead00923e8060f29aa81156e9750ffac5fdf462d80c04e2ddb",
        393_216,
        PLACE_CENSUS
    ),
    folder!(
        "builds.yaml: the build \
         b0987ee6831283a888b68988e36acdb362363abba0c55aedbc1cb39c21c1ee72 (MCU 5.26, 21-12-04)"
    )
);

/// MCU SW 05.24 (dated 25-11-04).
pub static V0524: Build = bringup!(
    "rh12-v0524",
    "6230 RH-12, MCU 05.24",
    5,
    24,
    programs(
        "f50740eea092ab1a13faaf924cb73fc98556d1b94642507cf89e646aaee5c21e",
        "1b38bd2009409b1f089479e8815079f980e75f763065469d44d6ca899591bea0",
        393_216,
        PLACE_CENSUS
    ),
    folder!(
        "builds.yaml: the build \
         daaf57d5764c4196fa6a1d1945220cfff90bcffd0b1020137dce4a0b2f9272c6 (MCU 5.24, 25-11-04)"
    )
);

/// MCU SW 04.44 (dated 21-09-04).
pub static V0444: Build = bringup!(
    "rh12-v0444",
    "6230 RH-12, MCU 04.44",
    4,
    44,
    programs(
        "2bf250e917a2eb99a20de8fc425146567a3acd2ccefe553aff91f1332da3d2fe",
        "76d090106cecbf666be91e1ba1bab3e84be9a92ddda3220c982992e09a91ee7b",
        393_216,
        PLACE_CENSUS
    ),
    folder!(
        "builds.yaml: the build \
         95af68d5d76caf59f43dea2070125a95d85f5a7650ed4f605bb8624b8b38735d (MCU 4.44, 21-09-04)"
    )
);

/// MCU SW 04.43 (dated 24-08-04), the first that accepts only the ASIC id 1052.
pub static V0443: Build = bringup!(
    "rh12-v0443",
    "6230 RH-12, MCU 04.43",
    4,
    43,
    programs(
        "1645fc93db7b437d23b5c1cb46be2d755ad1787c1a9ee469719b283bb556a779",
        "9fce0ead29fb508eddf46c0b89de2913ca16142d6f673dadcb70ad621b309076",
        393_216,
        PLACE_CENSUS
    ),
    folder!(
        "builds.yaml: the build \
         1c2dd68af6310e892f5e15e385a3a4398fce67656379632eaf901e6504c79d29 (MCU 4.43, 24-08-04)"
    )
);

/// MCU SW 04.28 (dated 24-06-04).
pub static V0428: Build = bringup!(
    "rh12-v0428",
    "6230 RH-12, MCU 04.28",
    4,
    28,
    programs(
        "7567f21c7dd2fbcaa72332b247e399c6eff7783404a2af8290135365093552f9",
        "10206c84f3ea9c43b3f564b0b1705e8615602114e4cc414cdf427328b1c4e4d5",
        627_088,
        PLACE_CENSUS
    ),
    folder!(
        "builds.yaml: the build \
         76222c343b74976f94078a48570b5f131ec905c8d29cdb9f87cef30725f3bc36 (MCU 4.28, 24-06-04)"
    )
);

/// MCU SW 03.17 (dated 30-04-04).
pub static V0317: Build = bringup!(
    "rh12-v0317",
    "6230 RH-12, MCU 03.17",
    3,
    17,
    programs(
        "9b2c61a99fad23ed02ed436cf42f5636317bda5b0eb201436a7a0a1ddc3e0bab",
        "091972c5d49da1031a3f72d5384f5dee29cb54059574cd838a2def3358d89bb5",
        383_004,
        PLACE_CENSUS
    ),
    folder!(
        "builds.yaml: the build \
         2bad22c53aa6aa62c87da514d00dfe382aa1ad9dafc4e2aa01e2604f49e0d941 (MCU 3.17, 30-04-04)"
    )
);

/// MCU SW 03.15 (dated 17-03-04).
pub static V0315: Build = bringup!(
    "rh12-v0315",
    "6230 RH-12, MCU 03.15",
    3,
    15,
    programs(
        "94df15c5d7feb88c20fa65b4b48df8444340039c492a315cc798cbe16c4b1976",
        "fcd7105c341e882081b4e494e77a452cd24d6401d943aac72752ce3c4a154f37",
        383_004,
        PLACE_CENSUS
    ),
    folder!(
        "builds.yaml: the build \
         4fa090589d8e8052ae572c6da1034a35c960d7f6f851d576e2960c2fad16b370 (MCU 3.15, 17-03-04)"
    )
);

/// MCU SW 03.14 (dated 12-03-04), the oldest.
pub static V0314: Build = bringup!(
    "rh12-v0314",
    "6230 RH-12, MCU 03.14",
    3,
    14,
    programs(
        "4dea84a6df60f75989759dca64fb2da29367ed1c77f84eef789cb893f988c763",
        "d155a848cbc80d2857cfb9595d28fda4e73489b32f977a75691af135d4ab8430",
        383_004,
        PLACE_CENSUS
    ),
    folder!(
        "builds.yaml: the build \
         7c938dec713ff71e1c9e2df16d957db3444620f9b53859b69acc626f0a87d786 (MCU 3.14, 12-03-04)"
    )
);

// --- the product --------------------------------------------------------------------------------------------------------

/// RH-12, the Nokia 6230: three boards, registered under the catalogue's feature `tiku`.
pub static PRODUCT: Product = Product {
    designator: "RH-12",
    names: &["Nokia 6230"],
    label: Fact::c("DCT4.5", folder!("identity.label (its statements' label token)")),
    parent: None,
    aliases: &[],
    boards: &[&RH12_0660, &RH12_0700, &RH12_0720],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "RH-12",
        }],
        boards: &[&RH12_0660, &RH12_0700, &RH12_0720],
        package: Some(&PACKAGE),
        landmarks: None,
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::PerSlot(&[
            (SlotPath("tiku.cdsp"), DspImpl::Lle),
            (SlotPath("tiku.adsp"), DspImpl::Lle),
        ]),
        ev: Ev::c(folder!(
            "builds.yaml: its builds' images spell RH-12 (and RH-28, \
             whose builds they are too); its boards in HWID order, the first the schematics' (EZ4A_10); both DSPs run \
             their own code, slot by slot -- no stand-in answers a TIKU DSP (design:architecture); no landmark set of \
             a TIKU image exists yet"
        )),
    }],
    builds: &[
        &V0550, &V0540, &V0535, &V0526, &V0524, &V0444, &V0443, &V0428, &V0317, &V0315, &V0314,
    ],
    variants: &[&EURO_A],
    reference_variant: Some(&EURO_A),
    default_skin: Some("rh-12/graphite"),
    radio: Fact::c(
        &[RadioSystem::Gsm, RadioSystem::Gprs, RadioSystem::Egprs],
        folder!("identity.radio: EGSM900/1800/1900; E-GPRS 'MSC 5 (2+2)' (doc:rh12/SM p.9)"),
    ),
    abilities: Abilities {
        multimedia: Fact::c(
            true,
            folder!("spec.media: multimedia messages up to 100 kB with SMIL [W]"),
        ),
        java: Fact::c(true, folder!("firmware.java: MIDP 1.0 2.0, CLDC 1.1 [C:fw]")),
        browser: Fact::c(true, folder!("spec.media: a WAP 2.0 XHTML browser [W]")),
        html: Fact::c(true, folder!("spec.media: a WAP 2.0 XHTML browser [W]")),
        pages_end_browser: Fact::Unknown("nobody has looked for such a page; no page of its runs ended it"),
        pages_slow: Fact::Unknown("not measured"),
        cache_menu: Fact::c(
            None,
            "survey:runs: a small WML page opened, the phone switched off and on, the same address opened again: its \
             browser asks the network for it again [C:run]",
        ),
        long_start_s: Fact::Unknown("no start of a minute was seen"),
        files: Fact::c(true, folder!("memory.user_drive: NAND (file system) + the MMC [C:fw]")),
        lists: Fact::c(
            CableLists::ALL,
            "ngfxe:tests/tests/personal_data.rs (on 05.50: contacts, texts, calendar entries and calls made on the \
             phone, read back over its cable) [C:run]",
        ),
        contacts_in: Fact::c(
            None,
            "ngfxe:tests/tests/personal_data.rs (on 05.50: its contacts asked for over its cable) [C:run]",
        ),
        card_menu: Fact::Unknown("the way to the card's files in its Gallery is not measured"),
        card_apps_numbered: Fact::Unknown("no app was installed from its card"),
        broadcast_menu: Fact::c(
            "Messages › Info messages",
            "survey:runs: 05.50's factory die: Menu, Messages, Info messages (the sixth item) has Info service (off \
             at first), Topics (Add asks for the topic's number) and Language [C:run]",
        ),
        broadcast_topic_first: Fact::c(
            false,
            "survey:runs: 05.50's factory die shows one sent before its topic was on too [C:run]",
        ),
        mail: Fact::c(
            NetProgram::SentWith(
                "If E-mail says \"Invalid file\", set the phone's date to 2015, open it once, then set the date back. \
                 If it says \"incomplete\", switch the phone off and on.",
            ),
            "survey:firmware: 05.50's preinstalled Java suite E-mail 5.05, by POP3 and IMAP4, sending by SMTP [C:fw]; \
             the phone shows client provisioning's applications 25 and 143 as E-mail and saves them [C:run]; the \
             settings go to the suite's entry in the register of Java programs, and the first start of any Java \
             program enters the built-in suites anew, without them [C:fw]: E-mail then says its settings are \
             incomplete, and finds them once the phone has been switched off and on [C:run]; the suite is signed, its \
             maker's certificate ended on 2 January 2016 [C:fw], and the first opening alone looks at the date: from 3 \
             January 2016 on it says \"Invalid file\", and opened once with an earlier date it opens with a later one \
             too, also after a restart [C:run]",
        ),
        stream: Fact::c(
            NetProgram::Sent,
            "ngfxe:tests/tests/tiku_radio.rs (05.50's Media player plays the operator's stream from its address) \
             [C:run]; survey:firmware: 05.50's client provisioning knows the application 554, and its browser hands \
             links to rtsp on [C:fw]",
        ),
        special_texts: Fact::c(
            &["card", "entry", "tone", "logo", "picture", "bookmark"],
            "survey:runs: each sent and announced; the card, the logo and the bookmark saved, the logo then on the \
             idle screen in place of the name, the ringtone opened and played with its right notes, the picture \
             shown with its text, the entry asking for the clock first; a group's logo is refused (RP cause 111) \
             [C:run]",
        ),
        port_wait_s: Fact::Unknown("nobody has sent it one while it was off"),
        first_settings_s: Fact::Unknown("no first start of a new one was seen to need longer than its later starts"),
        download_slots: Fact::c(
            4,
            "survey:runs: 05.50's factory die, multislot class 10, in coding scheme CS-4: 122 KB come whole in 13.6 s on \
             four timeslots and in 59 s on one, the operator's home page as fast [C:run]",
        ),
        sync: Fact::c(
            NetProgram::SENT_ALONE_BESIDE,
            "survey:firmware: 05.50's Organiser has Synchronisation, SyncML 1.1 over HTTP; w5 is among the applications it \
             takes settings for [C:fw]; with a hardware version and the operator's settings saved, contacts and \
             calendar then the same as the service's, new ones in both directions, twice; without a hardware version the \
             phone switches itself off as a session begins; settings that come beside an earlier set are kept as a \
             second one, and the first stays the active one [C:run]",
        ),
        flash_texts: Fact::c(
            true,
            "survey:runs: a text of class 0 stands on the screen with its words as it comes, with no key pressed; \
             Read opens it [C:run]",
        ),
        upload_menu: Fact::Unknown("no program that uploads pictures"),
    },
    legality: &[],
};
