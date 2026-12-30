// SPDX-License-Identifier: MPL-2.0

//! What a build takes as content, and how (`docs/architecture/apps.md#content-install`): its transports, the PC's
//! recipe per kind and transport, the firmware's limits and the person's steps on the phone, each fact with its
//! evidence. Also the form of operator settings over the air it takes ([`SettingsOta`]), the note it shows when they
//! arrive ([`SettingsNote`]) and the way its browser opens the operator's home page ([`ContentCaps::browser_home`]).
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
    /// Bluetooth: L2CAP, SDP, RFCOMM and OBEX Object Push (`--bluetooth`).
    Bluetooth,
    /// The USB cable: OBEX over the phone's own function for it.
    Usb,
}

impl FactValue for Transport {}

impl Transport {
    /// The transport, for a person.
    pub const fn words(self) -> &'static str {
        match self {
            Transport::Fbus => "the cable (FBUS)",
            Transport::Irda => "infrared",
            Transport::Bluetooth => "Bluetooth",
            Transport::Usb => "the USB cable",
        }
    }
}

/// A kind of content a person hands over.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum ContentKind {
    /// A Java app (MIDlet suite): a JAR with its MIDlet manifest, and its JAD when given.
    MidletSuite,
    /// A Symbian app: its installation file (`.sis`), which the phone's own installer takes.
    SymbianApp,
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
    /// An AMR recording: narrowband speech in its file form (`#!AMR`, RFC 4867 §5).
    Amr,
    /// An electronic business card (vCard 2.1 or 3.0).
    VCard,
    /// A calendar entry (vCalendar 1.0).
    VCalendar,
    /// An MP3 music file: MPEG-1, 2 or 2.5 audio, layer III.
    Mp3,
    /// An AAC music file in ADTS frames (`.aac`); not AAC in an MP4 file (`.m4a`), which is a [`ContentKind::File`].
    Aac,
    /// A 3GP video clip: an ISO base media file of a `3gp` brand.
    ThreeGp,
    /// Any other file, put into a folder a person chose as a PC's file browser puts one: the phone decides what it opens.
    File,
}

impl FactValue for ContentKind {}

impl ContentKind {
    /// Every kind, in a fixed order.
    pub const ALL: [ContentKind; 16] = [
        ContentKind::MidletSuite,
        ContentKind::SymbianApp,
        ContentKind::Jpeg,
        ContentKind::Gif,
        ContentKind::Png,
        ContentKind::Bmp,
        ContentKind::Wbmp,
        ContentKind::Midi,
        ContentKind::NokiaTone,
        ContentKind::Amr,
        ContentKind::VCard,
        ContentKind::VCalendar,
        ContentKind::Mp3,
        ContentKind::Aac,
        ContentKind::ThreeGp,
        ContentKind::File,
    ];

    /// Whether the phone installs it as a program, which its list of programs then has.
    #[must_use]
    pub const fn is_app(self) -> bool {
        matches!(self, ContentKind::MidletSuite | ContentKind::SymbianApp)
    }

    /// The kind, for a person.
    pub const fn words(self) -> &'static str {
        match self {
            ContentKind::MidletSuite => "a Java app (MIDlet suite)",
            ContentKind::SymbianApp => "a Symbian app (SIS)",
            ContentKind::Jpeg => "a JPEG picture",
            ContentKind::Gif => "a GIF picture",
            ContentKind::Png => "a PNG picture",
            ContentKind::Bmp => "a BMP picture",
            ContentKind::Wbmp => "a WBMP picture",
            ContentKind::Midi => "a MIDI tone",
            ContentKind::NokiaTone => "a Nokia ringing tone",
            ContentKind::Amr => "an AMR recording",
            ContentKind::VCard => "a business card (vCard)",
            ContentKind::VCalendar => "a calendar entry (vCalendar)",
            ContentKind::Mp3 => "an MP3 music file",
            ContentKind::Aac => "an AAC music file",
            ContentKind::ThreeGp => "a 3GP video clip",
            ContentKind::File => "a file",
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
    /// The Gallery's recordings (`predefgallery/predefrecordings`).
    Recordings,
    /// The Gallery's music (`predefgallery/predefmusic`; "Music files").
    Music,
    /// The Gallery's video clips (`predefgallery/predefvideos`; "Video clips").
    Videos,
}

impl FactValue for FsFolder {}

/// A folder of the memory card, and what a person finds it by.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct CardFolder {
    /// Its path, by the letter the phone has for the card's drive (`E:\\Images`; `E:`: the card's top).
    pub path: &'static str,
    /// Where the person finds a file in it, in the phone's words (`"Memory card › Images"`).
    pub lands: &'static str,
}

impl FactValue for CardFolder {}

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
    /// The same messages by path, into the folder a person chose and only there (a PC's file browser putting any file
    /// into a folder it shows): with none chosen the build does not take the file.
    FsPathInto,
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
    /// A file put on one of the phone's drives by PC Suite's service, which shows them: into `card` on the memory card
    /// where one is in and has room, else into `phone` in the phone's own memory; or into the folder a person chose.
    PcSuiteFile {
        /// The folder on the memory card; `None`: always the phone's own memory.
        card: Option<CardFolder>,
        /// The folder in the phone's own memory, from the top of its drive.
        phone: &'static str,
        /// The phone opens it there (a program: its installer comes up and asks its person). Not in a folder a person
        /// chose.
        open: bool,
        /// An opened file stays: the phone doesn't delete it once it is installed. While its installer has the file it
        /// refuses to have it deleted, so the PC deletes it as soon as it may, and knows no more than that the installer
        /// is done with it, its person's No included.
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "core::ops::Not::not"))]
        stays: bool,
    },
    /// A phonebook entry written over FBUS (resource `0x03`): a vCard's name and telephone numbers only.
    PhonebookWrite,
}

impl FactValue for InstallRecipe {}

impl InstallRecipe {
    /// Whether it writes onto the drives of a phone that shows them to a computer: folders are made and deleted there over
    /// the same link, on the phone's own drive and on its memory card. A route that knows no place on the card is none:
    /// it fills one folder of the phone's own.
    pub const fn onto_drives(self) -> bool {
        matches!(self, InstallRecipe::PcSuiteFile { card: Some(_), .. })
    }

    /// The folder on the memory card that a file goes into where a card is in and has room.
    pub const fn card_folder(self) -> Option<CardFolder> {
        match self {
            InstallRecipe::PcSuiteFile { card, .. } => card,
            _ => None,
        }
    }

    /// The letter the phone has for its memory card's drive (`E:`), of a route onto the card; `None` too where the route's
    /// folder begins with no drive.
    pub fn card_drive(self) -> Option<&'static str> {
        let drive = self.card_folder()?.path.split('\\').next()?;
        matches!(drive.as_bytes(), [b'A'..=b'Z', b':']).then_some(drive)
    }

    /// Whether it writes into the folders of a phone's Gallery, whose phone gives its personal data over the same link
    /// ([`Product::opens_folders`]). An inbox gets a message, and the phonebook an entry; a phone that shows its drives is
    /// told apart ([`InstallRecipe::onto_drives`]).
    ///
    /// [`Product::opens_folders`]: crate::product::Product::opens_folders
    pub const fn into_folders(self) -> bool {
        match self {
            InstallRecipe::FsSuite { .. }
            | InstallRecipe::FsFile { .. }
            | InstallRecipe::FsPathFile { .. }
            | InstallRecipe::FsPathInto
            | InstallRecipe::ObexFolderSuite { .. }
            | InstallRecipe::ObexFolderFile { .. } => true,
            InstallRecipe::ObexInbox { .. } | InstallRecipe::PcSuiteFile { .. } | InstallRecipe::PhonebookWrite => {
                false
            }
        }
    }
}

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

/// A transport the phone sends files by, to a PC that is there for it: its person picks the PC on the phone.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SendCaps {
    /// The transport.
    pub transport: Transport,
    /// The runs in which a file arrived.
    pub ev: Ev,
}

/// A transport a PC keeps the phone's contacts and calendar the same as its own by (SyncML over OBEX): the PC begins, and
/// the phone's software is the client. A build's first is the one used where the person chooses none.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SyncCaps {
    /// The transport.
    pub transport: Transport,
    /// Its notes too.
    pub notes: bool,
    /// The hardware version of its board, where a document at hand has it: for a phone that has none, which would not
    /// synchronise.
    pub version: Option<&'static str>,
    /// It synchronises without a hardware version too, so it isn't asked whether it has one.
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "core::ops::Not::not"))]
    pub unversioned: bool,
    /// What the PC has to call itself and its stores, where the phone goes by it; `None`: any names will do.
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub names: Option<SyncNames>,
    /// The phone shows nothing of it at its end: the next one can begin at once. The others show a result, and take none
    /// until OK is pressed there.
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "core::ops::Not::not"))]
    pub quiet: bool,
    /// The runs in which the two were made the same.
    pub ev: Ev,
}

/// The names in the message a PC begins with, of a phone whose software has the PC's service set up ready and compares
/// them with that.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SyncNames {
    /// The PC.
    pub pc: &'static str,
    /// Its stores: contacts, the calendar and notes.
    pub stores: [&'static str; 3],
    /// Where the phone's software has them.
    pub ev: Ev,
}

/// Why a build's own Sync program is not used with the operator's service, though its product has one
/// ([`crate::Abilities::sync`]).
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SyncOff {
    /// In whole sentences, for the phone's person: an app says them.
    pub why: &'static str,
    /// How it is known.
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
    /// Where the person finds it afterwards, in the phone's words (`"Games"`, `"Gallery › Graphics"`); one that went onto the
    /// memory card, by the words of its folder there ([`CardFolder::lands`]).
    pub lands: &'static str,
    /// What the phone asks of the person once it arrives (an inbox push: show, save).
    pub after: &'static [UserStep],
    /// How the route is known: measured on the build, or chosen.
    pub ev: Ev,
}

impl Route {
    /// Whether the phone is given a program that its person then installs there: the PC sees it taken, and only the
    /// phone's own list tells that it was installed. Not one whose opened file stays: that ends once it is deleted.
    #[must_use]
    pub const fn listed(&self) -> bool {
        let given = matches!(
            self.recipe,
            InstallRecipe::ObexInbox { .. }
                | InstallRecipe::PcSuiteFile {
                    open: true,
                    stays: false,
                    ..
                }
        );
        self.kind.is_app() && given
    }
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
    /// Its path for IrOBEX folder browsing on a build that starts that elsewhere than at the root (the 6230's 05.50: in the
    /// Gallery, `["predefgraphics"]`). Serialised only where there is one.
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub browse: Option<&'static [&'static str]>,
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
    /// Client provisioning in the same form, by a phone that makes an access point of each part of the document and
    /// lists them by name where a person chooses one: each part needs a name of its own.
    ClientProvisioningByName,
    /// The same with a name for each part, by a phone that lists the access point with no proxy before the proxy's,
    /// whatever their names and their order in the document: the document doesn't mark that one for the internet, so
    /// the phone lists the proxy's alone.
    ClientProvisioningThroughProxy,
    /// Client provisioning in the same form, by a phone whose e-mail program finds a server's address only in an
    /// `APPADDR` characteristic, not in the application itself.
    ClientProvisioningAppAddr,
}

impl FactValue for SettingsOta {}

impl SettingsOta {
    /// The form, for a person.
    pub const fn words(self) -> &'static str {
        match self {
            SettingsOta::OtaSettings => "the OTA settings format",
            SettingsOta::ClientProvisioning => "authenticated OMA client provisioning",
            SettingsOta::ClientProvisioningByName => "authenticated OMA client provisioning, each part named",
            SettingsOta::ClientProvisioningThroughProxy => {
                "authenticated OMA client provisioning, each part named, the internet through the proxy alone"
            }
            SettingsOta::ClientProvisioningAppAddr => "authenticated OMA client provisioning, a server's address apart",
        }
    }
}

/// The note a build's firmware shows when the operator's settings arrive, and the way its menus save them from there, in
/// its own words: the note's title (`Connection settings received`) and the presses to *Save* (`Options, then Save`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SettingsNote {
    /// The note's title, as the screen spells it.
    pub received: &'static str,
    /// The presses from the note to *Save*, by the soft keys' and the menu items' words.
    pub save: &'static str,
}

impl FactValue for SettingsNote {}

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

/// A form of file the build's own software keeps but does not open, as its Gallery says it ("File format not supported"):
/// put into a folder a person chose, it goes with a note; dropped on the phone, it is refused.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Unopened {
    /// The form, by the extension a file of it gets (`"wav"`, `"m4a"`, `"mp4"`, `"nth"`): the phone types a file by its
    /// name, and the check names each file by what its bytes are.
    pub ext: &'static str,
    /// What the phone does not do, after its name (`"doesn't play WAV files."`; a second sentence may say what it does).
    pub words: &'static str,
    /// How it is known.
    pub ev: Ev,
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
    /// The transports it sends files by (none where no file from the phone was seen to arrive): the PC is there for the
    /// phone on these.
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "<[_]>::is_empty"))]
    pub sends: &'static [SendCaps],
    /// The transports its contacts and calendar are synchronised with a PC's by, the preferred one first (none where it was
    /// not seen to).
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "<[_]>::is_empty"))]
    pub syncs: &'static [SyncCaps],
    /// Its own Sync program is not used over the network: the operator sends it no Sync settings, its Sync service turns
    /// it away, and an app says why. `None`: it is as its product's ([`crate::Abilities::sync`]).
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub sync_off: Option<SyncOff>,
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
    /// The note it shows when the operator's settings arrive, and how its menus save them, in its own words.
    pub settings_note: Fact<SettingsNote>,
    /// The way its menus take its browser to the operator's home page once the operator's settings are saved, in the
    /// menus' words (`Services › Home`): where an app offered over the air appears.
    pub browser_home: Fact<&'static str>,
    /// The forms of file its software keeps but does not open (none known for a build where nothing was measured).
    pub unopened: &'static [Unopened],
    /// Whether its music player checks each frame of an MP3 against its first and stops on a difference beyond the
    /// bitrate and padding (a tag frame written with other flags than the music's).
    pub mp3_first_frame: Fact<bool>,
}

impl FolderCaps {
    /// Its path for IrOBEX folder browsing, from where the phone starts it.
    pub const fn browsed(&self) -> &'static [&'static str] {
        match self.browse {
            Some(path) => path,
            None => self.aliases,
        }
    }
}

impl ContentCaps {
    /// The transport's caps, when the build takes content by it.
    pub fn transport(&self, t: Transport) -> Option<&'static TransportCaps> {
        self.transports.iter().find(|c| c.transport == t)
    }

    /// Whether its links are taken in the order of its routes, nobody asked for one: a build with USB or Bluetooth and
    /// no FBUS cable. That cable is always there, so every file would go by it, and a person may choose another.
    pub fn in_order(&self) -> bool {
        let any = |t| self.transport(t).is_some();
        !any(Transport::Fbus) && (any(Transport::Usb) || any(Transport::Bluetooth))
    }

    /// The letter the phone has for its memory card's drive (`E:`), where files go onto the card by a route.
    pub fn card_drive(&self) -> Option<&'static str> {
        self.routes.iter().find_map(|r| r.recipe.card_drive())
    }

    /// Whether the build sends files by the transport.
    pub fn sends_by(&self, t: Transport) -> bool {
        self.sends.iter().any(|c| c.transport == t)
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

    /// Whether the phone has a place of its own for `kind`: it installs it, plays it or files it. What only goes into a
    /// folder a person chose, as any file does, has none.
    pub fn has_a_place_for(&self, kind: ContentKind) -> bool {
        self.routes_of(kind)
            .any(|r| !matches!(r.recipe, InstallRecipe::FsPathInto))
    }

    /// The phone by its model's name, as a person calls it (`Nokia 6230`): the title before its type designator.
    pub fn model(&self) -> &'static str {
        match self.title.split_once(" (") {
            Some((model, _)) => model,
            None => self.title,
        }
    }

    /// What the build's software says of a form of file it keeps but does not open (`ext` in lower case).
    pub fn unopened(&self, ext: &str) -> Option<&'static Unopened> {
        self.unopened.iter().find(|u| u.ext == ext)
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
    fn an_inbox_and_the_phonebook_are_no_folders() {
        assert!(!InstallRecipe::ObexInbox { mime: "image/jpeg" }.into_folders());
        assert!(!InstallRecipe::PhonebookWrite.into_folders());
        let of_card = |path| CardFolder {
            path,
            lands: "Memory card",
        };
        let suite = InstallRecipe::PcSuiteFile {
            card: Some(of_card("E:")),
            phone: "Nokia",
            open: false,
            stays: false,
        };
        assert!(suite.onto_drives() && !suite.into_folders());
        assert_eq!(suite.card_drive(), Some("E:"));
        let own = InstallRecipe::PcSuiteFile {
            card: None,
            phone: "Nokia",
            open: false,
            stays: false,
        };
        assert!(!own.onto_drives() && !own.into_folders());
        assert_eq!((own.card_folder(), own.card_drive()), (None, None));
        let onto = |path| InstallRecipe::PcSuiteFile {
            card: Some(of_card(path)),
            phone: "Nokia",
            open: false,
            stays: false,
        };
        assert_eq!(onto("D:\\Images").card_drive(), Some("D:"));
        for none in ["Images", "", "\\Images", "e:\\Images"] {
            assert_eq!(onto(none).card_drive(), None, "{none:?}");
        }
        assert!(!InstallRecipe::FsPathInto.onto_drives());
        assert!(InstallRecipe::FsPathInto.into_folders());
        let folder = FsFolder::Photos;
        assert!(InstallRecipe::FsPathFile { folder }.into_folders());
        assert!(InstallRecipe::ObexFolderFile { folder }.into_folders());
    }

    #[test]
    fn the_settings_forms_are_said_apart() {
        let words = [
            SettingsOta::OtaSettings,
            SettingsOta::ClientProvisioning,
            SettingsOta::ClientProvisioningByName,
            SettingsOta::ClientProvisioningThroughProxy,
            SettingsOta::ClientProvisioningAppAddr,
        ]
        .map(SettingsOta::words);
        for (i, w) in words.iter().enumerate() {
            assert!(!words[..i].contains(w), "{w}");
        }
    }
}
