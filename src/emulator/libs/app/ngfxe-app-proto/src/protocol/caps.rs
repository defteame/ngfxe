// SPDX-License-Identifier: MPL-2.0

//! What a host can do beyond the protocol every core speaks ([`Capability`]: the web core's and the desktop's sets),
//! and why it lacks what it lacks ([`Unavailable`]).

#[cfg(doc)]
use super::{Command, Event};
use serde::{Deserialize, Serialize};

/// What a core's host can do beyond the protocol every core speaks, announced in [`Event::Ready`]
/// (`docs/architecture/apps.md#one-ui-three-hosts`). The page shows what the host can do by these. It asks which host it
/// runs on (`host()`) only for the shell's look, its words and links, and whether its core is the host's own
/// (`nativeCore()`) for the core's wiring and two defaults.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    /// The page plays the sound: it gives the core its audio worklet's port ([`Command::Audio`]).
    PageAudio,
    /// The host plays the sound itself (natively, `cpal`): the page attaches none.
    HostAudio,
    /// The page's own camera and microphone (`getUserMedia`) reach the phone ([`Command::LiveCamera`],
    /// [`Command::LiveMic`]).
    PageCapture,
    /// Files for the person arrive as [`Event::Download`]s with their bytes beside (a screenshot, a snapshot, *Export
    /// phone instance*'s zip, a whole sound): the person cannot reach the browser's storage.
    Downloads,
    /// The phones' folders are the host's own files, where the person finds them (the desktop's data folder; on Android
    /// the system's Files app, which looks into them through the app): a snapshot or a screenshot is named by where it is,
    /// not downloaded. A whole sound is in the folder too, and still reaches the page as an [`Event::Download`] with its
    /// bytes beside, for the page's list of captured sounds.
    HostFiles,
    /// Files the page picked or dropped are taken into storage ([`Command::Import`]).
    Import,
    /// *Export phone instance* ([`Command::Export`]) and *Export flash image…* ([`Command::ExportImage`]).
    Export,
    /// The pre-built images ([`Command::ImageOffer`], [`Command::FetchImage`], [`Command::CancelImage`]).
    Premade,
    /// Installing content ([`Command::Install`], [`Command::Content`]).
    Content,
    /// The test drivers' measurements ([`Command::Probe`], [`Command::Hash`]).
    Probe,
    /// The browser keeps the origin's storage when asked (`navigator.storage.persist()`).
    PersistStorage,
    /// The host links a phone's options open (FBUS, IrDA): the web's through `ngfxe bridge`'s WebSockets.
    HostLinks,
    /// The host's own file dialogs and drops: the page asks for a dialog ([`Command::Pick`]), and what is picked or
    /// dropped onto the host's window ([`Command::Drop`]) is taken in by path, never copied through the page; *Export
    /// phone instance* asks where to write its zip ([`Event::Saved`]).
    HostDialogs,
    /// The host's own cameras and microphones (natively DirectShow and `cpal`), listed by the host
    /// ([`Command::Devices`]) and chosen by name ([`Command::LiveCamera`], [`Command::LiveMic`]) at start or while the
    /// phone runs; the page opens no stream.
    HostCapture,
    /// The host keeps the launcher's DSP choice (the desktop's `dsp.toml`): [`Event::Ready`]'s `dsp` reports it,
    /// [`Command::Dsp`] changes it.
    HostDsp,
    /// The host keeps the pre-built images' registries itself (the desktop's `registries.toml`, `NGFXE_IMAGE_SERVER`
    /// over it): an empty [`Command::ImageOffer`] server lists the host's; another is added to them.
    ImageServer,
    /// The host links listen on this computer's TCP ports themselves (no `ngfxe bridge`): a PC tool connects to the
    /// port the phone's options name.
    TcpLinks,
    /// The phone reaches the internet through its host ([`ngfxe_app_model::options::PhoneOptions::internet_host`]):
    /// natively the desktop's fetcher, in the browser the relay the page's environment names (`ngfxe-gateway`). A host
    /// without it says why ([`Event::Ready`]'s `unavailable`).
    Internet,
    /// The host carries a phone's own connections ([`ngfxe_app_model::options::PhoneOptions::relay`]): natively the
    /// desktop's sockets, in the browser the gateway's relay WebSocket (`GET /api/relay/v1`) the page's environment
    /// names. A host without it says why ([`Event::Ready`]'s `unavailable`).
    Relay,
    /// The host builds flash images from the person's own firmware files: [`Command::FirmwareFiles`],
    /// [`Command::BuildImage`], [`Command::CancelBuild`].
    BuildImages,
    /// The host reads a phone's own files from its flash and saves them ([`Command::OpenFiles`],
    /// [`Command::ExportFiles`]), for the phones whose files it can read ([`crate::face::Face::files`],
    /// [`crate::library::PhoneCard::files`]). In a browser the page adds it where it has its files worker.
    PhoneFiles,
    /// The system itself asks the person before the app first uses the host's camera or microphone
    /// ([`Capability::HostCapture`], [`Event::LiveRight`]): the page asks no question of its own before that.
    HostAsks,
}

/// A capability the host lacks, and why, for people (the page shows the option disabled with the reason).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Unavailable {
    /// The capability.
    pub capability: Capability,
    /// Why not.
    pub reason: String,
}

impl Capability {
    /// The web core's, in `@ngfxe/core`'s worker (its layers serve the pre-built images and content install), sorted.
    pub const WEB: &'static [Capability] = &[
        Capability::PageAudio,
        Capability::PageCapture,
        Capability::Downloads,
        Capability::Import,
        Capability::Export,
        Capability::Premade,
        Capability::Content,
        Capability::Probe,
        Capability::PersistStorage,
        Capability::HostLinks,
    ];

    /// The desktop's (`ngfxe-app-driver`'s `native` core in the `ngfxe-desktop` shell), sorted.
    pub const DESKTOP: &'static [Capability] = &[
        Capability::HostAudio,
        Capability::HostFiles,
        Capability::Export,
        Capability::Premade,
        Capability::Content,
        Capability::HostLinks,
        Capability::HostDialogs,
        Capability::HostCapture,
        Capability::HostDsp,
        Capability::ImageServer,
        Capability::TcpLinks,
        Capability::Internet,
        Capability::Relay,
        Capability::BuildImages,
        Capability::PhoneFiles,
    ];

    /// The Android app's (the same native core in the `ngfxe-android` library), sorted. No port for a PC's tools; its file
    /// dialogs are Android's own pickers, and Android asks the person before the app uses the camera or the microphone.
    pub const ANDROID: &'static [Capability] = &[
        Capability::HostAudio,
        Capability::HostFiles,
        Capability::Export,
        Capability::Premade,
        Capability::Content,
        Capability::HostDialogs,
        Capability::HostCapture,
        Capability::HostDsp,
        Capability::ImageServer,
        Capability::Internet,
        Capability::Relay,
        Capability::BuildImages,
        Capability::PhoneFiles,
        Capability::HostAsks,
    ];
}
