// SPDX-License-Identifier: MPL-2.0

//! What a build takes as content, and how (`docs/architecture/apps.md#content-install`): its transports, the PC's
//! recipe per kind and transport, the firmware's limits and the person's steps on the phone, each fact with its
//! evidence. Also the form of operator settings over the air it takes ([`SettingsOta`]) and the way its browser opens
//! the operator's home page ([`ContentCaps::browser_home`]).
//!
//! **The firmware installs; the PC only carries.** A [`Route`] is how a PC hands one kind of content to the phone's own
//! software over one [`Transport`] ([`InstallRecipe`]). A kind's routes are listed in the order a frontend should
//! prefer: the cable first where it files the content as the phone would, the phone's own reader first where only it
//! parses the content (a vCard).
//!
//! **Where the facts live.** One [`ContentCaps`] static per build, beside the products. It names its product's
//! designator and version but never points at the product: `ngfxe-content` (the virtual PC), which plans with the caps,
//! must not link the catalogue. A build reaches its caps by `Build::content`; [`for_build`] finds them in a family's
//! caps index (`ngfxe_products_upp::content::CAPS`). No machine reads them. Product names live only in those statics
//! (the model-names rule).
//!
//! With the `serde` feature every type here serialises, so a family's caps can ship as data instead of linked code.

use crate::fact::{Ev, Fact, FactValue};
use crate::product::SwVersion;

/// A way content reaches the phone.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum Transport {
    /// The Pop-Port cable: FBUS v2 frames carrying Phonet messages (`--fbus-tcp`).
    Fbus,
    /// Infrared: IrLAP, IrLMP, Tiny TP and IrOBEX (`--ir-tcp`).
    Irda,
}

impl FactValue for Transport {}

impl Transport {
    /// The transport, for a person.
    pub const fn words(self) -> &'static str {
        match self {
            Transport::Fbus => "the cable (FBUS)",
            Transport::Irda => "infrared",
        }
    }
}

/// A kind of content a person hands over.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum ContentKind {
    /// A Java app (MIDlet suite): a JAR with its MIDlet manifest, and its JAD when given.
    MidletSuite,
    /// A JPEG picture.
    Jpeg,
    /// A GIF picture.
    Gif,
    /// A PNG picture.
    Png,
    /// A Windows bitmap.
    Bmp,
    /// A wireless bitmap (WBMP type 0).
    Wbmp,
    /// A standard MIDI file.
    Midi,
    /// A Nokia ringing tone in the Smart Messaging binary form (`.nrt`, `.ott`).
    NokiaTone,
    /// An electronic business card (vCard 2.1 or 3.0).
    VCard,
    /// A calendar entry (vCalendar 1.0).
    VCalendar,
}

impl FactValue for ContentKind {}

impl ContentKind {
    /// Every kind, in a fixed order.
    pub const ALL: [ContentKind; 10] = [
        ContentKind::MidletSuite,
        ContentKind::Jpeg,
        ContentKind::Gif,
        ContentKind::Png,
        ContentKind::Bmp,
        ContentKind::Wbmp,
        ContentKind::Midi,
        ContentKind::NokiaTone,
        ContentKind::VCard,
        ContentKind::VCalendar,
    ];

    /// The kind, for a person.
    pub const fn words(self) -> &'static str {
        match self {
            ContentKind::MidletSuite => "a Java app (MIDlet suite)",
            ContentKind::Jpeg => "a JPEG picture",
            ContentKind::Gif => "a GIF picture",
            ContentKind::Png => "a PNG picture",
            ContentKind::Bmp => "a BMP picture",
            ContentKind::Wbmp => "a WBMP picture",
            ContentKind::Midi => "a MIDI tone",
            ContentKind::NokiaTone => "a Nokia ringing tone",
            ContentKind::VCard => "a business card (vCard)",
            ContentKind::VCalendar => "a calendar entry (vCalendar)",
        }
    }
}

/// A predefined folder of the phone's file system, by role. Its alias (`predefgames` …) is the same on every build,
/// though ids and display names differ.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum FsFolder {
    /// Java games (`predefjava/predefgames`).
    Games,
    /// Java apps (`predefjava/predefapplications`).
    Applications,
    /// The Gallery's graphics (`predefgallery/predefgraphics`).
    Graphics,
    /// The Gallery's camera pictures (`predefgallery/predefphotos`; "Images" or "Photos").
    Photos,
    /// The Gallery's tones (`predefgallery/predeftones`).
    Tones,
}

impl FactValue for FsFolder {}

/// How a PC hands one kind of content over (the operations `ngfxe-content` plans).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum InstallRecipe {
    /// The Phonet file system over FBUS (resource `0x6D`): a new folder for the suite under `game` (its
    /// `Nokia-MIDlet-Category` is `Game`) or `other`, with its JAD and JAR written there.
    FsSuite {
        /// The folder of a suite whose category is `Game`.
        game: FsFolder,
        /// The folder of every other suite.
        other: FsFolder,
        /// The JAD's file type.
        jad_type: u32,
        /// The JAR's file type.
        jar_type: u32,
    },
    /// The Phonet file system over FBUS: one file typed `fs_type` in `folder`.
    FsFile {
        /// Where it goes.
        folder: FsFolder,
        /// Its file type.
        fs_type: u32,
    },
    /// The Phonet file system's messages by path over FBUS (resource `0x6D`): one file created at the folder's alias
    /// path on drive `A:`, written and closed; the phone types it by its name. Only these messages reach the S40 second
    /// edition's Gallery, a FAT volume.
    FsPathFile {
        /// Where it goes.
        folder: FsFolder,
    },
    /// IrOBEX folder browsing (PC Suite's file-transfer service): a new folder for the suite under `game` or `other`,
    /// then PUT of the JAD and JAR; the phone types them by name.
    ObexFolderSuite {
        /// The folder of a suite whose category is `Game`.
        game: FsFolder,
        /// The folder of every other suite.
        other: FsFolder,
    },
    /// IrOBEX folder browsing: PUT of one file into `folder`; the phone types it by name.
    ObexFolderFile {
        /// Where it goes.
        folder: FsFolder,
    },
    /// An IrOBEX PUT to the phone's inbox with this MIME type: the phone shows what arrived and the person saves it.
    ObexInbox {
        /// The OBEX Type header.
        mime: &'static str,
    },
    /// A phonebook entry written over FBUS (resource `0x03`): a vCard's name and telephone numbers only.
    PhonebookWrite,
}

impl FactValue for InstallRecipe {}

/// Something the person does on the phone: before an install can start, or when the phone asks.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct UserStep {
    /// The step as the person reads it (`"Turn on infrared: Menu › Settings › Connectivity › Infrared"`).
    pub text: &'static str,
    /// How it is known.
    pub ev: Ev,
}

/// A transport the build takes content by, and what the person must do before it carries anything.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct TransportCaps {
    /// The transport.
    pub transport: Transport,
    /// The person's steps first (none for the cable).
    pub before: &'static [UserStep],
    /// How the transport and the steps are known.
    pub ev: Ev,
}

/// One kind of content over one transport.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Route {
    /// The kind.
    pub kind: ContentKind,
    /// The transport.
    pub transport: Transport,
    /// How the PC hands it over.
    pub recipe: InstallRecipe,
    /// Where the person finds it afterwards, in the phone's words (`"Games"`, `"Gallery › Graphics"`).
    pub lands: &'static str,
    /// What the phone asks of the person once it arrives (an inbox push: show, save).
    pub after: &'static [UserStep],
    /// How the route is known: measured on the build, or chosen.
    pub ev: Ev,
}

/// A predefined folder of the build.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct FolderCaps {
    /// Its role.
    pub folder: FsFolder,
    /// Its alias path from the root, for IrOBEX folder browsing and the messages by path
    /// (`["predefjava", "predefgames"]`; empty where neither reaches it).
    pub aliases: &'static [&'static str],
    /// Its object id on the Phonet file system's drive 1 (`0x0001xxxx`, for the messages by id); `None` where only the
    /// messages by path reach it (the S40 second edition's Gallery). Serialised as the id itself where there is one.
    pub id: Option<u32>,
    /// Its name, as a Phonet file-system query returns it (`"games"`).
    pub name: &'static str,
    /// How the alias, id and name are known.
    pub ev: Ev,
}

/// The limits the firmware enforces on content.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct ContentLimits {
    /// The largest file the file system creates, in bytes.
    pub file_max: Fact<u32>,
    /// The longest file or folder name, in characters.
    pub name_max: Fact<u16>,
    /// The characters no file or folder name may hold.
    pub name_forbidden: Fact<&'static str>,
    /// The largest `MIDlet-Jar-Size` the Java application manager lists as runnable, in bytes.
    pub jar_max: Fact<u32>,
    /// The largest JAD the Java application manager reads, in bytes.
    pub jad_max: Fact<u32>,
    /// The largest `MIDlet-Data-Size` it accepts, in bytes.
    pub data_size_max: Fact<u32>,
    /// The largest block of file data one Phonet file-system write carried (the recipes use smaller ones).
    pub fbus_write_max: Fact<u32>,
}

/// The form of operator settings over the air a build's firmware takes: a provisioning document in a WAP push, sent by
/// binary short message. A build takes one form and drops the other without notice.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum SettingsOta {
    /// The Ericsson/Nokia OTA settings format (version 7.0; `application/x-wap-prov.browser-settings`): a WAP 1.x
    /// browser's gateway, access point and home page. The phone announces, shows and saves them as its active service
    /// settings.
    OtaSettings,
    /// OMA client provisioning (version 1.1; `application/vnd.wap.connectivity-wbxml`), **authenticated**: its content
    /// type carries a security method and the document's MAC (network PIN: nothing asked; user PIN: the phone asks for
    /// it on saving). An unauthenticated document is refused.
    ClientProvisioning,
}

impl FactValue for SettingsOta {}

impl SettingsOta {
    /// The form, for a person.
    pub const fn words(self) -> &'static str {
        match self {
            SettingsOta::OtaSettings => "the OTA settings format",
            SettingsOta::ClientProvisioning => "authenticated OMA client provisioning",
        }
    }
}

/// The Java platform a build's firmware runs, as its User-Agent names it (`Profile/MIDP-2.0 Configuration/CLDC-1.1`). A
/// Java app asking for a later one is taken with a warning naming the build; the phone's Java application manager
/// judges it.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct JavaPlatform {
    /// The profile (`MicroEdition-Profile`'s form): `MIDP-1.0`, `MIDP-2.0`.
    pub profile: Fact<&'static str>,
    /// The configuration (`MicroEdition-Configuration`'s form): `CLDC-1.0`, `CLDC-1.1`.
    pub configuration: Fact<&'static str>,
}

/// What one build takes as content.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct ContentCaps {
    /// The build's id (`"rh20-0408"`).
    pub id: &'static str,
    /// The build for people.
    pub title: &'static str,
    /// Its product's type designator (`"RH-20"`), a name rather than a pointer to the product.
    pub designator: &'static str,
    /// The MCU software version the facts were measured on.
    pub sw: Fact<SwVersion>,
    /// The transports it takes content by.
    pub transports: &'static [TransportCaps],
    /// Every route, the preferred ones of each kind first.
    pub routes: &'static [Route],
    /// Its predefined folders.
    pub folders: &'static [FolderCaps],
    /// The firmware's limits.
    pub limits: ContentLimits,
    /// The Java platform its firmware runs.
    pub java: JavaPlatform,
    /// The form of operator settings over the air it takes: what the network must send for the phone to announce them,
    /// and what an app's command may promise.
    pub settings_ota: Fact<SettingsOta>,
    /// The way its menus take its browser to the operator's home page once the operator's settings are saved, in the
    /// menus' words (`Services › Home`): where an app offered over the air appears.
    pub browser_home: Fact<&'static str>,
}

impl ContentCaps {
    /// The transport's caps, when the build takes content by it.
    pub fn transport(&self, t: Transport) -> Option<&'static TransportCaps> {
        self.transports.iter().find(|c| c.transport == t)
    }

    /// The routes of `kind`, in the order of preference.
    pub fn routes_of(&self, kind: ContentKind) -> impl Iterator<Item = &'static Route> + 'static {
        self.routes.iter().filter(move |r| r.kind == kind)
    }

    /// The first route of `kind` over a transport `allowed` accepts: the one a frontend offers.
    pub fn route(&self, kind: ContentKind, allowed: impl Fn(Transport) -> bool) -> Option<&'static Route> {
        self.routes_of(kind).find(|r| allowed(r.transport))
    }

    /// The predefined folder of `role`.
    pub fn folder(&self, role: FsFolder) -> Option<&'static FolderCaps> {
        self.folders.iter().find(|f| f.folder == role)
    }

    /// Whether the build takes `kind` by any route.
    pub fn takes(&self, kind: ContentKind) -> bool {
        self.routes_of(kind).next().is_some()
    }
}

/// The caps of the build whose product carries `designator` and whose MCU software is `sw` (`"RH-20"`, 4.08).
pub fn for_build(caps: &[&'static ContentCaps], designator: &str, sw: SwVersion) -> Option<&'static ContentCaps> {
    caps.iter()
        .copied()
        .find(|c| c.designator == designator && c.sw.value() == Some(sw))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_listed_once_and_in_words() {
        for (i, k) in ContentKind::ALL.iter().enumerate() {
            assert!(!k.words().is_empty());
            assert!(!ContentKind::ALL[..i].contains(k));
        }
        assert_eq!(Transport::Fbus.words(), "the cable (FBUS)");
    }

    #[test]
    fn the_settings_forms_are_said_apart() {
        assert_ne!(
            SettingsOta::OtaSettings.words(),
            SettingsOta::ClientProvisioning.words()
        );
    }
}
