// SPDX-License-Identifier: MPL-2.0

//! Descriptor types: facts with evidence, silicon, parts, nodes, links, boards, products, pairings, builds, variants,
//! legality. Every board, silicon, companion and product fact is a value of one of them.
//!
//! The levels, each with a test for what belongs to it: family (L0, [`Family`]), ISA/core (L1, [`CoreKind`]), IP
//! block (L2, code in `ngfxe-ip-*`), SoC line (L3, [`SocKind`] and a node crate), silicon revision (L4,
//! [`SiliconRev`]), companion part (L5, [`CompanionPart`]), other parts (L6, [`PartRef`]), board (L7, [`Board`] with
//! its [`Node`]s, [`Part`]s, [`Link`]s and [`Connector`]s), product (L8, [`Product`] and its [`RadioSystem`]s), build,
//! variant and die (L9: a [`FirmwarePairing`]'s rules and the measured [`Build`]s and [`Variant`]s), per-handset state
//! (L10, the phone folder).
//!
//! - Every hardware value is a [`Fact`] with its evidence; contested and unknown values are first-class.
//!   `cargo xtask check-facts` fails on a bare hardware value in a descriptor type (the rule: this crate's README).
//! - References between levels are typed (`&'static SiliconRev`, never a string), so a typo does not compile.
//! - The self-test wiring, the ADC scenario and the lights belong to a node (links, companion setups, [`light`]), never
//!   to the board. The key set is the board's ([`keys`]); a key lists its wires node by node, since one key can reach
//!   two nodes.
//! - [`digest`] encodes a board's machine-reaching values canonically: each under a key its type's impl spells, nothing
//!   for an absent value or for what documents one (a title, evidence). `ngfxe_catalogue::machine_digest` hashes these
//!   bytes, so a renamed type or an added absent field moves no board.
//! - No model crate depends on this crate (the descriptor rule): node crates turn descriptors into model
//!   configuration; a part names its model by a [`ModelKey`].
//! - Family-specific facts live in family modules ([`soc::upp`] under [`soc`], [`companion::uem`] under
//!   [`companion`]), reached only through enum variants, so no shared struct carries a family's field (the chip-names
//!   rule).
//!
//! The literals are in `ngfxe-parts` (parts, never products) and `ngfxe-products-*` (products and boards); the
//! resolver is `ngfxe-catalogue`.
//!
//! The other families' vocabulary is here unconditionally, since a feature may only add: the SoC lines [`soc::wd2`],
//! [`soc::tiku`], [`soc::omap1`], [`soc::mad`] and [`soc::rap`], their cores and DSPs, the companion lineages
//! [`companion::ccont`], [`companion::retu`] and [`companion::tahvo`], part kinds and [`media`] slots.
//! `ngfxe-node-tiku` models TIKU (the catalogue's feature `tiku`); the catalogue refuses a board no crate models
//! (`ngfxe_catalogue::modelled`, `docs/architecture/phones-as-data.md#the-sketches`).
//!
//! Skins are packages in `modules/ngfxe-assets/skins/` (`docs/architecture/apps.md#phone-skins`), not descriptors; a
//! product keeps only its default look (`package/look`). Each build's content rules are a [`content`] record
//! (`docs/architecture/apps.md#content-install`). No machine reads either.

#![no_std]

pub mod board;
pub mod build;
pub mod clock;
pub mod companion;
pub mod connector;
pub mod content;
pub mod digest;
pub mod fact;
pub mod keys;
pub mod light;
pub mod link;
pub mod media;
pub mod node;
pub mod part;
pub mod pose;
pub mod product;
pub mod radio;
pub mod silicon;
pub mod soc;

pub use board::{Board, HwidRange};
pub use build::{
    Build, BuildIdentity, BuildKind, BuildPins, BuildStatus, ChipArea, ClockLeft, CodeId, Digest, DspDefaults, DspImpl,
    DspPlace, DspProgram, Field, FilePin, FirstKey, FirstPress, FirstStartRule, FirstUse, ImageVersion, LoaderPin,
    MadePayload, MadeRecord, MailboxLayout, PackageForm, PackageRule, PmSource, PmSourceUse, ProcedureId, SetKey,
    Shown, SlotPath, SwTypeRule, UseOf, Variant, VariantBy,
};
pub use clock::{BusKind, Clock, ClockGraph, ClockRole, ClockSource};
pub use connector::{
    Accessory, AccessoryIdentity, AccessoryKind, AccessoryTable, CompanionPin, Connector, ConnectorKind,
    ConnectorPoint, PointAt,
};
pub use digest::{DigestRecord, MachineDigest};
pub use fact::{Cite, Ev, Fact, FactValue, Missing, Tag};
pub use keys::{
    EdgeSlot, Key, KeyEdge, KeyFunction, KeyHalf, KeyMark, KeyPlace, KeySeat, KeySide, KeySigns, KeyTitle, KeyWire,
    Keypad, Mark, NavKey, NavPart, PadColumn, PadRow, PmicInput, PowerKey, SecondKey, Stroke, TelephoneStart, Typing,
};
pub use light::{DrawnLight, Edge, Light, LightPin, LightPlace, LightSource, PmicLight};
pub use link::{Endpoint, Link, LinkKind, NetRole};
pub use media::{MediaKind, MediaSlot, MediaSource, NodeMedium};
/// A world setting a board's sensing parts imply (a compass's heading and field, a thermometer's temperature); the
/// framework's type, which a board's face lists.
pub use ngfxe_emu_core::surface::sensor::SensorSetting;
pub use node::{Companion, CompanionSetup, Node, ResolvedNode};
pub use part::{
    AmplifierPart, Attach, BatteryPack, BluetoothPart, BuzzerPart, BuzzerPoint, CameraHwaPart, CameraModulePart,
    CellSize, ChargerPart, CodecPart, CompanionFacts, CompanionLineage, CompanionPart, CompassPart, CurrentGaugePart,
    EepromPart, Fitment, FlashBase, FmPart, GlassColours, GlassDetail, GlassGrain, GlassLook, GlassShadow,
    HallSwitchPart, IrPart, JedecId, KeyControllerPart, LcdView, MemPackage, MmcInterfacePart, ModelKey, NorDie,
    NorGeometry, NorRegion, NorTiming, PanelPart, Part, PartRef, PenPace, RamDie, RamKind, ResistorPart, RfPart, Role,
    TouchControllerPart, TouchFilm, UsbControllerPart, UsbSupplyPart, UsbTransceiverPart, WlanPart,
};
pub use part::{NandKind, NandPart};
pub use pose::{Hold, Pose, PoseLight, SwitchAt};
pub use product::{
    Abilities, Alias, CableLists, Capabilities, Component, DigestPins, Family, FamilyStatus, FirmwarePairing,
    IdFragment, ImageIdentity, ImageRole, Legality, NetProgram, Product, StoreArea, SwVersion,
};
pub use radio::{Band, RadioSystem};
pub use silicon::{
    BankMove, CoreFacts, CoreIds, CoreKind, DmaLocalMap, DspBank, DspBody, DspFacts, DspFlash, DspFlashSelect,
    DspInterface, DspKind, DspProgramHome, DspRamGeometry, DspRole, DspRom, DspWindow, Endian, Hwa, Lead3MegacellFacts,
    MaskedU32, MegacellKind, OmapSubsystemFacts, PllFormula, RheaMap, SiliconRev, SocFacts, SocKind,
};

/// Whether `s` is kebab-case: runs of lower-case ASCII letters and digits joined by single hyphens, none first or last.
/// Connector and accessory ids use it ([`connector::is_id`], with a letter first), and so do light ids
/// ([`light::is_id`], such words joined by dots).
pub(crate) const fn is_kebab(s: &str) -> bool {
    let b = s.as_bytes();
    if b.is_empty() || b[0] == b'-' || b[b.len() - 1] == b'-' {
        return false;
    }
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        // a hyphen is never first, so the byte before it is there
        let ok = c.is_ascii_lowercase() || c.is_ascii_digit() || (c == b'-' && b[i - 1] != b'-');
        if !ok {
            return false;
        }
        i += 1;
    }
    true
}
