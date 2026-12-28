// SPDX-License-Identifier: MPL-2.0

//! Levels L1, L3 and L4: a die's cores, the SoC line that models it, and one silicon revision's facts.
//!
//! A SoC line is code (a node crate, [`SocKind`]); a silicon revision is data ([`SiliconRev`]): the same code with
//! another id, size, package, strap or errata bit.

use crate::digest::{DigestRecord, DigestWriter, Key, MachineDigest, digest_fields, digest_keys, digest_record};
use crate::fact::{Ev, Fact, FactValue};
use crate::soc::mad::MadRevFacts;
use crate::soc::omap1::Omap1RevFacts;
use crate::soc::rap::RapRevFacts;
use crate::soc::tiku::TikuRevFacts;
use crate::soc::upp::UppRevFacts;
use crate::soc::wd2::Wd2RevFacts;

/// The SoC line (L3): which node crate models the die, one variant per crate. `Wd2`, `Omap1`, `Mad` and `Rap` are the
/// sketches' vocabulary: no node crate models them, and the catalogue refuses a board that fits one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SocKind {
    /// Nokia UPP8M, the DCT-4 Series 40 line ([`soc::upp`](crate::soc::upp)), modelled by `ngfxe-node-upp`.
    Upp,
    /// Nokia UPP_WD2, the Symbian S60 single-processor line ([`soc::wd2`](crate::soc::wd2)).
    Wd2,
    /// TIKU, "Successor of the UPP" ([`soc::tiku`](crate::soc::tiku)), modelled by `ngfxe-node-tiku`.
    Tiku,
    /// TI's OMAP1 line, Nokia's HELEN ([`soc::omap1`](crate::soc::omap1)).
    Omap1,
    /// Nokia's MAD line, DCT-3's engine ([`soc::mad`](crate::soc::mad)).
    Mad,
    /// Nokia RAP, BB5's engine ([`soc::rap`](crate::soc::rap)).
    Rap,
}

impl SocKind {
    /// The line's name in refusals (`"UPP"`); a die's name is its revision's id (the WD2 line's die is UPP_WD2).
    pub const fn name(self) -> &'static str {
        match self {
            SocKind::Upp => "UPP",
            SocKind::Wd2 => "WD2",
            SocKind::Tiku => "TIKU",
            SocKind::Omap1 => "OMAP1",
            SocKind::Mad => "MAD",
            SocKind::Rap => "RAP",
        }
    }
}

/// An instruction-set core (L1), by its architecture manual's name; the byte order is separate ([`Endian`]). The family
/// says which core crate and variant runs a core in an order ([`Capabilities::cores`](crate::Capabilities::cores)).
///
/// `ngfxe-cpu-arm` runs the TI925T little-endian (`Ti925tLe`) for the `tiku` family, where `ngfxe-node-tiku` runs the
/// 6230's firmware to its idle screen, and the TI915T little-endian (`Ti915tLe`) for the `wd2` family, where
/// `ngfxe-node-wd2` runs the 7610's. No core crate runs the ARM926EJ-S. The catalogue refuses a board whose core no
/// enabled family runs: an ARM926EJ-S always, a TI925T without the `tiku` family, a TI915T without the `wd2` family.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CoreKind {
    /// ARM7TDMI (ARMv4T, ARM + Thumb), no MMU, no CP15.
    Arm7tdmi,
    /// TI's TI925T ("ARM925T"; the manuals' "ARM925 mega-module"): ARMv4T, an MMU and caches, TI's CP15 with its c15,
    /// measured on a decrypted TIKU image (the record gives the architecture level alone, \[U\]).
    Ti925t,
    /// TI's TI915T, named by its main id's part, `0x915`, as the TI925T is by its `0x925` \[D\]: ARMv4T, an MMU, the
    /// TI925T's caches and TI's CP15, its main id and cache type read with `MRC` on a retail RH-51 (the 7610,
    /// UPP_WD2 v3.2E) \[C:hw\].
    Ti915t,
    /// ARM926EJ-S (ARMv5TEJ), MMU and caches (CP15-926).
    Arm926ejs,
}

impl FactValue for CoreKind {}

impl CoreKind {
    /// The core's name, as its architecture manual writes it (`"ARM7TDMI"`).
    pub const fn name(self) -> &'static str {
        match self {
            CoreKind::Arm7tdmi => "ARM7TDMI",
            CoreKind::Ti925t => "TI925T",
            CoreKind::Ti915t => "TI915T",
            CoreKind::Arm926ejs => "ARM926EJ-S",
        }
    }

    /// The article before its name (`"an"` ARM7TDMI).
    pub const fn article(self) -> &'static str {
        match self {
            CoreKind::Arm7tdmi | CoreKind::Arm926ejs => "an",
            CoreKind::Ti925t | CoreKind::Ti915t => "a",
        }
    }
}

/// A core's byte order on its bus, separate from the core ([`CoreKind`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Endian {
    /// Big-endian, word-invariant (BE-32): the UPP line's ARM7TDMI.
    Be32,
    /// Little-endian: the ARM9 lines' cores.
    Le,
}

impl FactValue for Endian {}

impl Endian {
    /// The byte order's name (`"BE-32"`).
    pub const fn name(self) -> &'static str {
        match self {
            Endian::Be32 => "BE-32",
            Endian::Le => "LE",
        }
    }
}

/// One processor core of a die: its kind, byte order and identification registers.
#[derive(Clone, Copy, Debug)]
pub struct CoreFacts {
    /// The core.
    pub kind: Fact<CoreKind>,
    /// Its byte order.
    pub endian: Fact<Endian>,
    /// Its identification registers and their values.
    pub ids: CoreIds,
}

/// The identification registers a core has, which its firmware reads to tell cores apart. Another set (ARMv6's, an
/// FPU's id) is a new variant.
#[derive(Clone, Copy, Debug)]
pub enum CoreIds {
    /// No identification register (an ARM7TDMI has no CP15).
    None,
    /// CP15's identification registers (an ARMv4T or ARMv5 core with a system control coprocessor).
    Cp15 {
        /// The main ID register, or its known bits (the part field alone where a die's boot code tests only that).
        midr: Fact<MaskedU32>,
        /// The cache type register; `None` when the core has none.
        ctr: Fact<Option<u32>>,
    },
}

/// A 32-bit value with only some bits known: those `mask` sets. `value` is zero elsewhere.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MaskedU32 {
    /// The known bits' values.
    pub value: u32,
    /// Which bits are known.
    pub mask: u32,
}

impl MaskedU32 {
    /// A value whose every bit is known.
    pub const fn whole(value: u32) -> Self {
        MaskedU32 { value, mask: u32::MAX }
    }
}

impl FactValue for MaskedU32 {}

/// A DSP core type. No model runs `Lead3Ph3` or `C54x` (the sketches' vocabulary); the catalogue refuses a board that
/// fits one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DspKind {
    /// TI LEAD3 phase 2+ (an early C55x class core).
    Lead3,
    /// TI LEAD3 phase 3 ("LEAD3 ph3": a C55x rev 3.x class core \[S\]).
    Lead3Ph3,
    /// TI LEAD = TMS320C54x, DCT-3's DSP: a mask ROM plus uploaded overlays.
    C54x,
}

impl FactValue for DspKind {}

impl DspKind {
    /// The type's name (`"LEAD3 phase 2+"`).
    pub const fn name(self) -> &'static str {
        match self {
            DspKind::Lead3 => "LEAD3 phase 2+",
            DspKind::Lead3Ph3 => "LEAD3 phase 3",
            DspKind::C54x => "C54x",
        }
    }
}

/// One DSP of a die (TIKU has two): a head every DSP has, and a body per megacell ([`DspBody`]).
///
/// **DSP addresses are program-space bytes**: a C55x's data word `w` is program bytes `2w` and `2w + 1` (SPRU371F
/// §3.1), so one address names a window in both spaces (`w = dsp / 2`).
///
/// **Its DSP slot**: a board names the DSP `<node id>.<id>` (`upp.dsp`, `tiku.cdsp`, `tiku.adsp`, `cmt.dsp`, `ape.dsp`)
/// wherever a choice, default or report is about one DSP ([`SlotPath`](crate::SlotPath)). What the slot runs is the
/// build's and its pairing's ([`DspDefaults`](crate::DspDefaults)), never the die's.
#[derive(Clone, Copy, Debug)]
pub struct DspFacts {
    /// Nokia's agent id for it on the die, unique among its DSPs: `dsp`, or `cdsp` and `adsp` on TIKU.
    pub id: &'static str,
    /// The core type.
    pub kind: Fact<DspKind>,
    /// The core revision, by the vendor's name.
    pub revision: Fact<&'static str>,
    /// Cellular or application.
    pub role: Fact<DspRole>,
    /// Its MCU↔DSP interface.
    pub interface: Fact<DspInterface>,
    /// Its megacell's hardware accelerators (C55x video, a per-instance option); empty for none.
    pub accelerators: Fact<&'static [Hwa]>,
    /// Where its program lives.
    pub program: Fact<DspProgramHome>,
    /// The ROM beside the core.
    pub rom: Fact<DspRom>,
    /// How its clock follows its PLL.
    pub pll: Fact<PllFormula>,
    /// The megacell around the core.
    pub body: DspBody,
}

impl DspFacts {
    /// The Lead3 megacell's facts, when the body is one.
    pub const fn lead3_megacell(&self) -> Option<&Lead3MegacellFacts> {
        match &self.body {
            DspBody::Lead3Megacell(m) => Some(m),
            DspBody::OmapSubsystem(_) | DspBody::Unread(_) => None,
        }
    }
}

/// Where a DSP's program lives: what the factory lays or the person supplies to run its own code
/// (`ngfxe_catalogue::dsp::offered`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DspProgramHome {
    /// In the MCU's image on the flash, at a place each build records
    /// ([`Build::dsp_programs`](crate::Build::dsp_programs)): the UPP line's, executed in place through the DSP's flash
    /// window, and TIKU's, in a flash region a register selects.
    McuImage,
    /// In a flash window the die keeps for the DSP, outside the MCU's code: WD2's, at the start of the window the
    /// hardware deciphers.
    CoreWindow,
    /// In a partition of a medium, found by this name in the medium's table of contents (BB5's `DSP0`).
    Partition(&'static str),
    /// Uploaded by the MCU beside the mask ROM's program ([`DspRom::Program`]): DCT-3's, where each MCU image carries
    /// code that runs only with that ROM.
    UploadedBesideRom,
    /// Loaded at run time by another core's software (an application engine's DSP, whose codecs the OS loads).
    HostLoaded,
}

impl FactValue for DspProgramHome {}

/// The ROM on a die beside a DSP's core.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DspRom {
    /// None.
    None,
    /// A boot ROM the DSP's program boots through or calls (TI's OMAP5910 gives its C55x 32 KB); where no dump exists
    /// it is the small necessary HLE beside the core (`docs/architecture/processors-and-dsp.md#lle-and-hle`).
    Boot {
        /// Its size, in bytes.
        bytes: u32,
    },
    /// The program itself, in a mask ROM no firmware package carries (DCT-3's): the DSP runs its own code only where
    /// the person supplies the ROM, read from their own handset.
    Program {
        /// Its size, in 16-bit words; `None` where no dump or document gives it.
        words: Option<u32>,
        /// Its generation, as the die's name spells it (`"rom6"` of "MAD2WD1 v16 rom6").
        generation: &'static str,
    },
}

impl FactValue for DspRom {}

/// The megacell around a DSP's core, one variant per megacell. Another megacell (the MAD's C54x) is a new variant and
/// moves no board.
#[derive(Clone, Copy, Debug)]
#[allow(
    clippy::large_enum_variant,
    reason = "descriptors are statics, one literal per die: a variant's size is never copied on a hot path; boxing would \
              lose Copy and const"
)]
pub enum DspBody {
    /// TI's Lead3 megacell as Nokia's DCT-4 dies carry it (the UPP line's, TIKU's two, WD2's).
    Lead3Megacell(Lead3MegacellFacts),
    /// The DSP subsystem of TI's OMAP1 dies.
    OmapSubsystem(OmapSubsystemFacts),
    /// Not read: nothing of the megacell is known; the evidence says why, once for all its fields.
    Unread(Ev),
}

impl DspBody {
    /// The megacell's design; `None` when not read.
    pub const fn megacell(&self) -> Option<MegacellKind> {
        match self {
            DspBody::Lead3Megacell(_) => Some(MegacellKind::Lead3),
            DspBody::OmapSubsystem(_) => Some(MegacellKind::OmapSubsystem),
            DspBody::Unread(_) => None,
        }
    }
}

/// A DSP megacell's design by name, one variant per read [`DspBody`]: what a family's
/// [`Capabilities`](crate::product::Capabilities) say its crates build.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MegacellKind {
    /// TI's Lead3 megacell ([`DspBody::Lead3Megacell`]).
    Lead3,
    /// The DSP subsystem of TI's OMAP1 dies ([`DspBody::OmapSubsystem`]).
    OmapSubsystem,
}

/// The facts of an OMAP1 die's DSP subsystem: its two memories, one after the other from the DSP's address 0, as the
/// MPU reaches them through its port.
#[derive(Clone, Copy, Debug)]
pub struct OmapSubsystemFacts {
    /// The dual-access RAM's size, in bytes.
    pub daram_bytes: Fact<u32>,
    /// The single-access RAM's size, in bytes.
    pub saram_bytes: Fact<u32>,
    /// Where the port shows the DSP's address 0 on the MPU's map.
    pub port: Fact<u32>,
}

/// The Lead3 megacell's facts: how its core's memory, I/O and flash meet the MCU's.
#[derive(Clone, Copy, Debug)]
pub struct Lead3MegacellFacts {
    /// Its on-chip RAM.
    pub internal_ram: Fact<DspRamGeometry>,
    /// How its DMA's local port reaches its data words, read on its builds' drivers.
    pub local_map: Fact<DmaLocalMap>,
    /// The RAM banks it shares with the MCU, in bank order, each with its ownership bit.
    pub banks: Fact<&'static [DspBank]>,
    /// Banks the MCU sees at another bank's window while the DSP holds given banks; empty when none moves.
    pub bank_moves: Fact<&'static [BankMove]>,
    /// The API RAM (the mailbox's memory): every window the MCU maps, with the DSP's address where known.
    pub api_ram: Fact<&'static [DspWindow]>,
    /// Its I/O space on the MCU's bus: the RHEA base and scale.
    pub rhea: Fact<RheaMap>,
    /// How it reaches its program's flash.
    pub flash: Fact<DspFlash>,
}

/// A DSP's role, **by whose the radio's blocks are**: the DSP that drives the burst coder, receive modem, sequencer and
/// RF interface (the MCU's cellular layer 1 behind its interface) is the cellular one; any other is an application one,
/// whatever it carries. A die's only DSP beside a radio is the cellular one and carries the audio too.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DspRole {
    /// The radio's DSP: the cellular layer 1 (a UPP's Lead3; TIKU's C-DSP).
    Cellular,
    /// A DSP without the radio: speech, audio, media (TIKU's A-DSP; an application engine's DSP).
    Application,
}

impl FactValue for DspRole {}

/// A hardware accelerator of a C55x-class megacell, driven by coprocessor instruction qualifiers. It is an option per
/// DSP instance, so a fact of each DSP, not of the core type.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hwa {
    /// The discrete cosine transform and its inverse.
    Dct,
    /// Motion estimation.
    MotionEstimation,
    /// Pixel interpolation.
    PixelInterpolation,
}

impl FactValue for Hwa {}

/// How a DSP reaches the flash its program runs from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DspFlash {
    /// One constant window of the die: the NOR as the DSP executes it in place (a UPP8M's).
    Window(DspWindow),
    /// A flash region a register selects, not a die constant: the MCU's boot writes its place, which differs per build
    /// ([`Build::dsp_programs`](crate::Build::dsp_programs)).
    Selected(DspFlashSelect),
}

impl FactValue for DspFlash {}

/// A DSP flash region a register selects ([`DspFlash::Selected`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DspFlashSelect {
    /// The register holding the region's base, by its block's documents (the system controller's `SCR`).
    pub register: &'static str,
    /// Flash bytes per step of the register's field.
    pub unit_bytes: u32,
    /// The size of the region's page that the boot hands the DSP a descriptor of; `None` where it hands none or it is
    /// not read.
    pub page_bytes: Option<u32>,
    /// The region's first byte in the DSP's program space; `None` when not read.
    pub dsp: Option<u32>,
}

impl FactValue for DspFlashSelect {}

/// A DSP's on-chip RAM, in 16-bit words from data word 0 (its bottom words are the core's memory-mapped registers).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DspRamGeometry {
    /// Its size in words, from data word 0.
    pub words: u32,
    /// How many, from word 0, are dual-access (DARAM; the rest single-access); `None` when not known.
    pub daram_words: Option<u32>,
}

impl FactValue for DspRamGeometry {}

/// Which data word each address of a Lead3 megacell DMA's **local** port is: a fact of the die, by which each family's
/// driver forms its local addresses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DmaLocalMap {
    /// Local `0x0000`–`0x1FFF` the words `0x4000`–`0x5FFF`, `0x2000`–`0xAFFF` the words `0x7000`–`0xFFFF`: around
    /// the API RAM (the UPP8M v3's, by RH-20's driver).
    AroundApi,
    /// Local `0x0000`–`0x7FFF` the words `0x8000`–`0xFFFF` (the UPP8M v2.2's, by RM-37's driver; UPP_WD2's, by its
    /// programs').
    High,
}

impl FactValue for DmaLocalMap {}

/// A window of a DSP's address space onto memory another master sees too.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DspWindow {
    /// Its first byte in the DSP's program space (data word `dsp / 2`); `None` when not known.
    pub dsp: Option<u32>,
    /// Its first byte as the MCU sees it.
    pub mcu: u32,
    /// Its size in bytes.
    pub bytes: u32,
}

impl FactValue for DspWindow {}

/// One RAM bank the MCU and a DSP share. Its number is its ownership bit (on a UPP, `DSP_DMIfCtrlR2` bit `number`: set,
/// the DSP's; clear, the MCU's).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DspBank {
    /// Its number (its ownership bit).
    pub number: u8,
    /// Where it lies on each side.
    pub window: DspWindow,
}

impl FactValue for DspBank {}

/// A bank the MCU sees at another bank's MCU window while the DSP holds every bank of a set (the UPP8M's bank 8 at bank
/// 2's window while banks 2 and 7 are the DSP's).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BankMove {
    /// The bank whose bytes the window shows.
    pub bank: u8,
    /// The bank whose MCU window shows them.
    pub to: u8,
    /// The banks the DSP must all hold.
    pub while_dsp_holds: &'static [u8],
}

impl FactValue for BankMove {}

/// How a DSP's 16-bit I/O space meets the MCU's bytes: port `p` is MCU byte `mcu_base + scale × p` (`o = 2p` on a UPP),
/// one device on the RHEA bus reached by both.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RheaMap {
    /// The MCU byte of port 0.
    pub mcu_base: u32,
    /// MCU bytes per port.
    pub scale: u8,
    /// Ports the space holds.
    pub ports: u32,
}

impl FactValue for RheaMap {}

/// How a DSP's clock follows its PLL's multiplier and divider fields.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PllFormula {
    /// `f = ref_hz × mult / (div + 1)`.
    RefTimesMultOverDivPlusOne {
        /// The reference clock, Hz.
        ref_hz: u32,
    },
}

impl FactValue for PllFormula {}

/// The interface a DSP and the MCU talk through, which names an HLE crate (`ngfxe-dsp-hle-<interface>`). The MADI, the
/// UART link to an external audio DSP (the DA250), has no variant. TIKU's on-die A-DSP, whose driver Nokia also names
/// MADI, has the MDI's shape and is [`DspInterface::Mdi`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DspInterface {
    /// The MDI: two rings of 16-bit elements and their cursors in the API RAM, with the MCU's interrupts `0x405`
    /// (d2m posted) and `0x406` (m2d drained) through the CTSI.
    Mdi,
}

impl FactValue for DspInterface {}

/// A revision's facts that only its SoC line has, in the line's own shape (the chip-names rule keeps them out of the
/// shared structs).
#[derive(Clone, Copy, Debug)]
#[allow(
    clippy::large_enum_variant,
    reason = "descriptors are statics, one literal per die: a variant's size is never copied on a hot path; boxing would \
              lose Copy and const"
)]
pub enum SocFacts {
    /// A UPP8M revision.
    Upp(UppRevFacts),
    /// A UPP_WD2 revision.
    Wd2(Wd2RevFacts),
    /// A TIKU revision.
    Tiku(TikuRevFacts),
    /// An OMAP1 revision.
    Omap1(Omap1RevFacts),
    /// A MAD revision.
    Mad(MadRevFacts),
    /// A RAP revision.
    Rap(RapRevFacts),
}

/// A silicon revision (L4): one die, by marking and revision, with no product in it.
#[derive(Clone, Copy, Debug)]
pub struct SiliconRev {
    /// The id boards name (`"upp8m-v3.01b2"`). Never change it: the machine configuration hash covers it, and snapshots
    /// and traces carry the hash.
    pub id: &'static str,
    /// One line, for humans.
    pub title: &'static str,
    /// The SoC line, and so the node crate that models the die.
    pub soc: SocKind,
    /// The die marking: the identity to match on (codes name orderable spares, markings name dies).
    pub marking: Fact<&'static str>,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// The process node.
    pub process: Fact<&'static str>,
    /// The package.
    pub package: Fact<&'static str>,
    /// The processor cores.
    pub cores: &'static [CoreFacts],
    /// The DSPs.
    pub dsps: &'static [DspFacts],
    /// The line-specific facts.
    pub facts: SocFacts,
}

impl SiliconRev {
    /// The UPP8M facts, when this is a UPP8M die.
    pub const fn upp(&self) -> Option<&UppRevFacts> {
        match &self.facts {
            SocFacts::Upp(f) => Some(f),
            _ => None,
        }
    }
}

// The machine digest's entries (`crate::digest`). Keys are fixed strings, not type names, so renaming or splitting a
// type moves no board. A core's key joins its kind and byte order (`"ti925t-le"`).

digest_keys!(SocKind {
    Upp => "upp",
    Wd2 => "wd2",
    Tiku => "tiku",
    Omap1 => "omap1",
    Mad => "mad",
    Rap => "rap",
});

/// A core and its byte order as one digest key, under `kind`. `"arm7tdmi-be32"`, `"ti925t-le"`, `"ti915t-le"` and
/// `"arm926ejs-le"` are pinned.
#[derive(Clone, Copy)]
enum CorePair {
    Arm7tdmiBe32,
    Arm7tdmiLe,
    Ti925tBe32,
    Ti925tLe,
    Ti915tBe32,
    Ti915tLe,
    Arm926ejsBe32,
    Arm926ejsLe,
}

impl CorePair {
    /// The pair `kind` in `endian`.
    const fn of(kind: CoreKind, endian: Endian) -> CorePair {
        match (kind, endian) {
            (CoreKind::Arm7tdmi, Endian::Be32) => CorePair::Arm7tdmiBe32,
            (CoreKind::Arm7tdmi, Endian::Le) => CorePair::Arm7tdmiLe,
            (CoreKind::Ti925t, Endian::Be32) => CorePair::Ti925tBe32,
            (CoreKind::Ti925t, Endian::Le) => CorePair::Ti925tLe,
            (CoreKind::Ti915t, Endian::Be32) => CorePair::Ti915tBe32,
            (CoreKind::Ti915t, Endian::Le) => CorePair::Ti915tLe,
            (CoreKind::Arm926ejs, Endian::Be32) => CorePair::Arm926ejsBe32,
            (CoreKind::Arm926ejs, Endian::Le) => CorePair::Arm926ejsLe,
        }
    }
}

digest_keys!(CorePair {
    Arm7tdmiBe32 => "arm7tdmi-be32",
    Arm7tdmiLe => "arm7tdmi-le",
    Ti925tBe32 => "ti925t-be32",
    Ti925tLe => "ti925t-le",
    Ti915tBe32 => "ti915t-be32",
    Ti915tLe => "ti915t-le",
    Arm926ejsBe32 => "arm926ejs-be32",
    Arm926ejsLe => "arm926ejs-le",
});

digest_keys!(DspKind {
    Lead3 => "lead3",
    Lead3Ph3 => "lead3-ph3",
    C54x => "c54x",
});

digest_keys!(DspRole {
    Cellular => "cellular",
    Application => "application",
});

digest_keys!(Hwa {
    Dct => "dct",
    MotionEstimation => "motion-estimation",
    PixelInterpolation => "pixel-interpolation",
});

digest_keys!(DmaLocalMap {
    AroundApi => "around-api",
    High => "high",
});

digest_keys!(DspInterface {
    Mdi => "mdi",
});

/// Kind and byte order as one key under `kind` (nothing where either is unknown), then the identification registers
/// under the pinned keys `midr` and `ctr`.
impl DigestRecord for CoreFacts {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        let CoreFacts { kind, endian, ids } = self;
        let pair = match (kind.value(), endian.value()) {
            (Some(k), Some(e)) => Some(CorePair::of(k, e)),
            _ => None,
        };
        w.field("kind", &pair);
        ids.entries(w);
    }
}

/// No register writes nothing, the bytes of a known `None` MIDR and CTR; CP15's two write under their pinned keys.
/// Another set writes its own key first.
impl DigestRecord for CoreIds {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            CoreIds::None => {}
            CoreIds::Cp15 { midr, ctr } => {
                w.field("midr", midr);
                w.field("ctr", ctr);
            }
        }
    }
}

/// A whole value writes a plain integer (the pinned bytes); a partial one its value and mask.
impl MachineDigest for MaskedU32 {
    fn digest(&self, key: Key, w: &mut DigestWriter<'_>) {
        let MaskedU32 { value, mask } = self;
        if *mask == u32::MAX {
            value.digest(key, w);
        } else {
            w.record(key, |w| {
                w.field("value", value);
                w.field("mask", mask);
            });
        }
    }
}

/// Head and body under the pinned keys and order, the body's fields in the DSP's own record, then `program` and `rom`.
impl DigestRecord for DspFacts {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        let DspFacts {
            id,
            kind,
            revision,
            role,
            interface,
            accelerators,
            program,
            rom,
            pll,
            body,
        } = self;
        w.field("id", id);
        w.field("kind", kind);
        w.field("revision", revision);
        w.field("role", role);
        body.entries(w);
        w.field("pll", pll);
        w.field("interface", interface);
        w.field("accelerators", accelerators);
        w.field("program", program);
        w.field("rom", rom);
    }
}

impl DigestRecord for DspProgramHome {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            DspProgramHome::McuImage => w.variant("mcu-image"),
            DspProgramHome::CoreWindow => w.variant("core-window"),
            DspProgramHome::Partition(name) => {
                w.variant("partition");
                w.field("name", name);
            }
            DspProgramHome::UploadedBesideRom => w.variant("uploaded-beside-rom"),
            DspProgramHome::HostLoaded => w.variant("host-loaded"),
        }
    }
}

impl DigestRecord for DspRom {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            DspRom::None => w.variant("none"),
            DspRom::Boot { bytes } => {
                w.variant("boot");
                w.field("bytes", bytes);
            }
            DspRom::Program { words, generation } => {
                w.variant("program");
                w.field("words", words);
                w.field("generation", generation);
            }
        }
    }
}

/// The Lead3 megacell's facts in the DSP's record, under their pinned keys; an unread body writes nothing. Another
/// megacell writes its own key first.
impl DigestRecord for DspBody {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            DspBody::Lead3Megacell(m) => m.entries(w),
            DspBody::OmapSubsystem(m) => w.field("omap-subsystem", m),
            DspBody::Unread(_) => {}
        }
    }
}

digest_fields!(OmapSubsystemFacts { daram_bytes => "daram-bytes", saram_bytes => "saram-bytes", port => "port" });

digest_fields!(Lead3MegacellFacts {
    internal_ram => "internal-ram",
    local_map => "local-map",
    banks => "banks",
    bank_moves => "bank-moves",
    api_ram => "api-ram",
    rhea => "rhea",
    flash => "flash",
});

impl DigestRecord for DspFlash {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            DspFlash::Window(window) => {
                w.variant("window");
                window.entries(w);
            }
            DspFlash::Selected(select) => {
                w.variant("selected");
                select.entries(w);
            }
        }
    }
}

digest_fields!(DspFlashSelect {
    register => "register",
    unit_bytes => "unit-bytes",
    page_bytes => "page-bytes",
    dsp => "dsp",
});

digest_fields!(DspRamGeometry { words => "words", daram_words => "daram-words" });

digest_fields!(DspWindow { dsp => "dsp", mcu => "mcu", bytes => "bytes" });

digest_fields!(DspBank { number => "number", window => "window" });

digest_fields!(BankMove { bank => "bank", to => "to", while_dsp_holds => "while-dsp-holds" });

digest_fields!(RheaMap { mcu_base => "mcu-base", scale => "scale", ports => "ports" });

impl DigestRecord for PllFormula {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            PllFormula::RefTimesMultOverDivPlusOne { ref_hz } => {
                w.variant("ref-times-mult-over-div-plus-one");
                w.field("ref-hz", ref_hz);
            }
        }
    }
}

/// The line's key and its facts' entries.
impl DigestRecord for SocFacts {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            SocFacts::Upp(f) => {
                w.variant("upp");
                f.entries(w);
            }
            SocFacts::Wd2(f) => {
                w.variant("wd2");
                f.entries(w);
            }
            SocFacts::Tiku(f) => {
                w.variant("tiku");
                f.entries(w);
            }
            SocFacts::Omap1(f) => {
                w.variant("omap1");
                f.entries(w);
            }
            SocFacts::Mad(f) => {
                w.variant("mad");
                f.entries(w);
            }
            SocFacts::Rap(f) => {
                w.variant("rap");
                f.entries(w);
            }
        }
    }
}

digest_fields!(SiliconRev {
    id => "id",
    soc => "soc",
    marking => "marking",
    nokia_code => "nokia-code",
    process => "process",
    package => "package",
    cores => "cores",
    dsps => "dsps",
    facts => "facts",
} skip { title });

digest_record!(
    CoreFacts,
    DspFacts,
    DspProgramHome,
    DspRom,
    DspFlash,
    PllFormula,
    SocFacts
);

#[cfg(test)]
mod tests {
    //! The DSP's and the core's digest entries write their pinned bytes: head and body those of the pinned flat record,
    //! a core's ids those of plain `midr` and `ctr` fields, and `program` and `rom` only when known.

    extern crate alloc;
    use alloc::vec::Vec;

    use super::{
        CoreFacts, CoreIds, CoreKind, DmaLocalMap, DspBody, DspFacts, DspInterface, DspKind, DspProgramHome,
        DspRamGeometry, DspRole, DspRom, Endian, Lead3MegacellFacts, MaskedU32, PllFormula, RheaMap,
    };
    use crate::digest::{DigestRecord, DigestWriter, Sink, encode};
    use crate::fact::{Ev, Fact};

    struct Bytes(Vec<u8>);

    impl Sink for Bytes {
        fn write(&mut self, bytes: &[u8]) {
            self.0.extend_from_slice(bytes);
        }
    }

    fn bytes<T: DigestRecord>(v: &T) -> Vec<u8> {
        let mut out = Bytes(Vec::new());
        encode(v, &mut out);
        out.0
    }

    const MEGACELL: Lead3MegacellFacts = Lead3MegacellFacts {
        internal_ram: Fact::c(
            DspRamGeometry {
                words: 0x1_0000,
                daram_words: None,
            },
            "ngfxe:test",
        ),
        local_map: Fact::c(DmaLocalMap::AroundApi, "ngfxe:test"),
        banks: Fact::Unknown("not here"),
        bank_moves: Fact::c(&[], "ngfxe:test"),
        api_ram: Fact::Unknown("not here"),
        rhea: Fact::c(
            RheaMap {
                mcu_base: 0x0600_0000,
                scale: 2,
                ports: 0x1_0000,
            },
            "ngfxe:test",
        ),
        flash: Fact::Unknown("not here"),
    };

    const DSP: DspFacts = DspFacts {
        id: "dsp",
        kind: Fact::c(DspKind::Lead3, "ngfxe:test"),
        revision: Fact::Unknown("not here"),
        role: Fact::c(DspRole::Cellular, "ngfxe:test"),
        interface: Fact::c(DspInterface::Mdi, "ngfxe:test"),
        accelerators: Fact::Unknown("not here"),
        program: Fact::Unknown("not here"),
        rom: Fact::Unknown("not here"),
        pll: Fact::c(
            PllFormula::RefTimesMultOverDivPlusOne { ref_hz: 13_000_000 },
            "ngfxe:test",
        ),
        body: DspBody::Lead3Megacell(MEGACELL),
    };

    /// The pinned flat record: every field at the DSP's top level, in order, under its key.
    struct Flat(DspFacts);

    impl DigestRecord for Flat {
        fn entries(&self, w: &mut DigestWriter<'_>) {
            let d = &self.0;
            let m = d.lead3_megacell().expect("a Lead3 megacell");
            w.field("id", &d.id);
            w.field("kind", &d.kind);
            w.field("revision", &d.revision);
            w.field("role", &d.role);
            w.field("internal-ram", &m.internal_ram);
            w.field("local-map", &m.local_map);
            w.field("banks", &m.banks);
            w.field("bank-moves", &m.bank_moves);
            w.field("api-ram", &m.api_ram);
            w.field("rhea", &m.rhea);
            w.field("flash", &m.flash);
            w.field("pll", &d.pll);
            w.field("interface", &d.interface);
            w.field("accelerators", &d.accelerators);
        }
    }

    #[test]
    fn the_dsp_s_head_and_body_write_the_flat_record_s_bytes() {
        assert_eq!(bytes(&DSP), bytes(&Flat(DSP)));
        // an unread body writes what an all-unknown megacell writes: nothing
        let unread = DspFacts {
            body: DspBody::Unread(Ev::u("ngfxe:test: nothing read")),
            ..DSP
        };
        let unknown = DspFacts {
            body: DspBody::Lead3Megacell(Lead3MegacellFacts {
                internal_ram: Fact::Unknown("not read"),
                local_map: Fact::Unknown("not read"),
                banks: Fact::Unknown("not read"),
                bank_moves: Fact::Unknown("not read"),
                api_ram: Fact::Unknown("not read"),
                rhea: Fact::Unknown("not read"),
                flash: Fact::Unknown("not read"),
            }),
            ..DSP
        };
        assert_eq!(bytes(&unread), bytes(&unknown));
    }

    #[test]
    fn where_the_program_lives_and_the_rom_write_only_when_known() {
        let known = |program, rom| DspFacts {
            program: Fact::c(program, "ngfxe:test"),
            rom: Fact::c(rom, "ngfxe:test"),
            ..DSP
        };
        let homes = [
            DspProgramHome::McuImage,
            DspProgramHome::CoreWindow,
            DspProgramHome::Partition("DSP0"),
            DspProgramHome::UploadedBesideRom,
            DspProgramHome::HostLoaded,
        ];
        let roms = [
            DspRom::None,
            DspRom::Boot { bytes: 0x8000 },
            DspRom::Program {
                words: Some(0x1_4000),
                generation: "rom6",
            },
            DspRom::Program {
                words: None,
                generation: "rom6",
            },
        ];
        let mut seen = alloc::vec![bytes(&DSP)];
        for h in homes {
            for r in roms {
                let b = bytes(&known(h, r));
                assert!(!seen.contains(&b), "{h:?} {r:?}: a digest of its own");
                seen.push(b);
            }
        }
    }

    /// The pinned core kind: one enum of core and byte order, under the pinned keys.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum WasKind {
        Arm7tdmiBe32,
        Arm925Le,
        Ti915tLe,
        Arm926ejsLe,
    }

    impl crate::fact::FactValue for WasKind {}

    crate::digest::digest_keys!(WasKind {
        Arm7tdmiBe32 => "arm7tdmi-be32",
        Arm925Le => "ti925t-le",
        Ti915tLe => "ti915t-le",
        Arm926ejsLe => "arm926ejs-le",
    });

    /// A core as the pinned flat record writes it: its kind (core and byte order in one), `midr` and `ctr`.
    struct Was(Fact<WasKind>, Fact<Option<u32>>, Fact<Option<u32>>);

    impl DigestRecord for Was {
        fn entries(&self, w: &mut DigestWriter<'_>) {
            w.field("kind", &self.0);
            w.field("midr", &self.1);
            w.field("ctr", &self.2);
        }
    }

    /// A core of `kind` in `endian` with no identification register.
    fn bare(kind: Fact<CoreKind>, endian: Fact<Endian>) -> CoreFacts {
        CoreFacts {
            kind,
            endian,
            ids: CoreIds::None,
        }
    }

    /// Each pinned pair writes the pinned kind's bytes, and a core whose kind or byte order is unknown writes no kind.
    #[test]
    fn a_core_and_its_byte_order_write_the_key_of_record() {
        let no_cp15 = Fact::c(None, "ngfxe:test");
        for (kind, endian, was) in [
            (CoreKind::Arm7tdmi, Endian::Be32, WasKind::Arm7tdmiBe32),
            (CoreKind::Ti925t, Endian::Le, WasKind::Arm925Le),
            (CoreKind::Ti915t, Endian::Le, WasKind::Ti915tLe),
            (CoreKind::Arm926ejs, Endian::Le, WasKind::Arm926ejsLe),
        ] {
            let core = bare(Fact::c(kind, "ngfxe:test"), Fact::c(endian, "ngfxe:test"));
            assert_eq!(
                bytes(&core),
                bytes(&Was(Fact::c(was, "ngfxe:test"), no_cp15, no_cp15)),
                "{kind:?} {endian:?}"
            );
        }
        let nothing = bytes(&Was(Fact::Unknown("not read"), no_cp15, no_cp15));
        let known = Fact::c(CoreKind::Ti925t, "ngfxe:test");
        assert_eq!(bytes(&bare(known, Fact::Unknown("not read"))), nothing);
        assert_eq!(
            bytes(&bare(Fact::Unknown("not read"), Fact::c(Endian::Le, "ngfxe:test"))),
            nothing
        );
        // every pair writes a distinct key
        let mut seen = alloc::vec![nothing];
        for kind in [
            CoreKind::Arm7tdmi,
            CoreKind::Ti925t,
            CoreKind::Ti915t,
            CoreKind::Arm926ejs,
        ] {
            for endian in [Endian::Be32, Endian::Le] {
                let b = bytes(&bare(Fact::c(kind, "ngfxe:test"), Fact::c(endian, "ngfxe:test")));
                assert!(!seen.contains(&b), "{kind:?} {endian:?}: a key of its own");
                seen.push(b);
            }
        }
    }

    /// A core is named as its manual writes it, with its article.
    #[test]
    fn a_core_s_name_and_article() {
        let named = |k: CoreKind| alloc::format!("{} {}", k.article(), k.name());
        assert_eq!(named(CoreKind::Arm7tdmi), "an ARM7TDMI");
        assert_eq!(named(CoreKind::Ti925t), "a TI925T");
        assert_eq!(named(CoreKind::Ti915t), "a TI915T");
        assert_eq!(named(CoreKind::Arm926ejs), "an ARM926EJ-S");
    }

    #[test]
    fn a_core_s_ids_write_what_midr_and_ctr_wrote() {
        let endian = Fact::c(Endian::Be32, "ngfxe:test");
        let none = bare(Fact::c(CoreKind::Arm7tdmi, "ngfxe:test"), endian);
        let no_cp15 = Fact::c(None, "ngfxe:test");
        let was_kind = Fact::c(WasKind::Arm7tdmiBe32, "ngfxe:test");
        assert_eq!(bytes(&none), bytes(&Was(was_kind, no_cp15, no_cp15)));
        let kind = Fact::c(CoreKind::Ti925t, "ngfxe:test");
        let endian = Fact::c(Endian::Le, "ngfxe:test");
        let was_kind = Fact::c(WasKind::Arm925Le, "ngfxe:test");
        let cp15 = CoreFacts {
            kind,
            endian,
            ids: CoreIds::Cp15 {
                midr: Fact::s(MaskedU32::whole(0x5402_9252), "ngfxe:test"),
                ctr: Fact::s(Some(0x0510_9149), "ngfxe:test"),
            },
        };
        let was = Was(
            was_kind,
            Fact::s(Some(0x5402_9252), "ngfxe:test"),
            Fact::s(Some(0x0510_9149), "ngfxe:test"),
        );
        assert_eq!(bytes(&cp15), bytes(&was));
        // a MIDR known in part writes value and mask: neither the whole value nor nothing
        let part = CoreFacts {
            kind,
            endian,
            ids: CoreIds::Cp15 {
                midr: Fact::d(
                    MaskedU32 {
                        value: 0x0000_9260,
                        mask: 0x0000_FFF0,
                    },
                    "ngfxe:test",
                ),
                ctr: Fact::Unknown("not read"),
            },
        };
        let whole = Was(
            was_kind,
            Fact::d(Some(0x0000_9260), "ngfxe:test"),
            Fact::Unknown("not read"),
        );
        let unknown = Was(was_kind, Fact::Unknown("not read"), Fact::Unknown("not read"));
        assert_ne!(bytes(&part), bytes(&whole));
        assert_ne!(bytes(&part), bytes(&unknown));
    }
}
