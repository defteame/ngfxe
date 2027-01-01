// SPDX-License-Identifier: MPL-2.0

//! Levels L0, L8 and L9: the family, the product, the firmware pairing (which boards a build runs on and how its
//! packages are read) and the legality rules. Builds and variants are in [`crate::build`].
//!
//! A build's identity is parsed from its images (`ngfxe-fw-mcu` for DCT-4). A build of a pairing's designator that no
//! product lists still resolves, runs under the pairing's rules and is laid as an `Unverified` die.
//!
//! **A build may serve several products** (222 of the catalog's 785 distinct DCT-4 builds are listed under two or more
//! types): two products' pairings name its designator, or a twin shares its [`parent`](Product::parent)'s builds. The
//! catalogue's resolver picks the product an image runs as (the product the board belongs to, else a product-type
//! hint, else a refusal naming every board), never the first match.

use core::cmp::Ordering;

use crate::board::{Board, HwidRange};
use crate::build::{Build, DspDefaults, PackageRule, ProcedureId, SetKey, Variant};
use crate::digest::digest_keys;
use crate::fact::{Ev, Fact, FactValue};
use crate::part::{CompanionLineage, CompanionPart, ModelKey, PartRef};
use crate::radio::{Band, RadioSystem};
use crate::silicon::{CoreKind, DspInterface, DspKind, Endian, MegacellKind, SiliconRev, SocKind};

/// The image of a build set a fact is about.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImageRole {
    /// The MCU image (on DCT-4 it carries the identity block: type designator and MCU SW version).
    Mcu,
    /// The application engine's image set on a two-node board (the Communicators' `0x28` partition records: an EKA1
    /// core ROM, ROFS, FAT16 user disks, boot loaders), beside the modem's MCU image.
    Ape,
    /// The language pack (PPM) a variant lays in the MCU image's PPM window. On a WD2 phone, the variant's file
    /// (Phoenix's `PpmId`): an EKA1 extension ROM, laid at the addresses its records give, beside the core's ROM.
    Ppm,
    /// The content pack (UCP) a variant's first boot extracts into the file system.
    Ucp,
    /// A content image a variant lays at its own address with its content in place (the 3220's at `0x01A40000`); no
    /// first boot extracts it (procedure `dct4-image`).
    ContentImage,
    /// The NAI file a Series 30 package lays at its own address beside the main image and the language pack (the
    /// 1600's `NaiFile1`, at `0x01380000`): the main menu's look and its items are in it.
    Nai,
}

// Machine digest keys (`crate::digest`): the image a media slot is laid from.
digest_keys!(ImageRole {
    Mcu => "mcu",
    Ape => "ape",
    Ppm => "ppm",
    Ucp => "ucp",
    ContentImage => "content-image",
    Nai => "nai",
});

/// A software version in its identity form. A form is named by its shape, never by a generation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum SwVersion {
    /// `MAJOR.MINOR` (every DCT-3 build, most DCT-4 and Series 40 BB5 builds): leading letters dropped, each number of
    /// 1–4 digits compared as an integer, so `5.02 < 5.15 < 5.20` and `"a4.08"` is 4.08.
    MajorMinor {
        /// The major number.
        major: u16,
        /// The minor number.
        minor: u16,
    },
    /// `MAJOR.BUILD.PATCH`, with `ch` after a China build's: the version Symbian's `\System\Versions\sw.txt` spells
    /// after its `V ` on WD2 phones, every 7610 core's among them (`4.0421.4`, `7.0642.0ch`) \[C:fw\]. The build is
    /// four digits, a year's last two and a week (`0421`: 2004's 21st), on or before the core's `sw.txt` date \[D\];
    /// the major and patch numbers are written with no leading zero. Each number compares as an integer, in order, and
    /// a China build is a line of its own, ordered only against China builds ([`SwVersion::compare`]).
    Dotted {
        /// The major number (`4`).
        major: u16,
        /// The build, its four digits as a number (`0421` is 421).
        build: u16,
        /// The patch number (`4`).
        patch: u16,
        /// A China build (`ch`).
        china: bool,
    },
    /// `MAJOR.MINOR.PATCH`, with exactly two digits in the middle, as the 6600's `sw.txt` spells it (`4.09.1`,
    /// `5.53.0`) \[C:fw\], and the identity block of the RA-2's modem (`3.39.0`, `4.55.01`) \[C:fw\]. This keeps
    /// `4.09.1` distinct from a build numbered `4.0009.1`.
    ShortDotted {
        /// The major number.
        major: u16,
        /// The two-digit minor number.
        minor: u16,
        /// The patch number.
        patch: u16,
        /// Whether a patch number below ten is written with two digits (`4.55.01`; `3.39.0` and `3.39.01` are two
        /// builds).
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "core::ops::Not::not"))]
        padded: bool,
    },
}

impl FactValue for SwVersion {}

/// The number of `min` to `max` digits at `b[i..]` (at most four), and where it ends; with `plain`, a number of more
/// than one digit must not start with `0`. `None` where there is none of that length.
const fn digits(b: &[u8], i: usize, min: usize, max: usize, plain: bool) -> Option<(u16, usize)> {
    let mut j = i;
    let mut v: u16 = 0;
    while j < b.len() && b[j].is_ascii_digit() {
        if j - i == max {
            return None;
        }
        v = v * 10 + (b[j] - b'0') as u16;
        j += 1;
    }
    if j - i < min || (plain && j - i > 1 && b[i] == b'0') {
        return None;
    }
    Some((v, j))
}

/// `a` against `b`.
const fn order(a: u16, b: u16) -> Ordering {
    if a < b {
        Ordering::Less
    } else if a > b {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

impl SwVersion {
    /// Parses `MAJOR.MINOR` as the identity block and service bulletins spell it (`"a4.08"`, `"6.34"`, `"03.10"`,
    /// `"G4.63"`): ASCII letters, 1–4 digits, `.`, 1–4 digits, then nothing up to the first NUL. `None` otherwise.
    pub const fn parse_major_minor(s: &str) -> Option<SwVersion> {
        let all = s.as_bytes();
        let mut len = 0;
        while len < all.len() && all[len] != 0 {
            len += 1;
        }
        let mut i = 0;
        while i < len && all[i].is_ascii_alphabetic() {
            i += 1;
        }
        let mut v = [0u16; 2];
        let mut k = 0;
        while k < 2 {
            if i >= len || !all[i].is_ascii_digit() {
                return None;
            }
            let mut digits = 0;
            while i < len && all[i].is_ascii_digit() {
                digits += 1;
                if digits > 4 {
                    return None;
                }
                v[k] = v[k] * 10 + (all[i] - b'0') as u16;
                i += 1;
            }
            if k == 0 {
                if i >= len || all[i] != b'.' {
                    return None;
                }
                i += 1;
            }
            k += 1;
        }
        if i != len {
            return None;
        }
        Some(SwVersion::MajorMinor {
            major: v[0],
            minor: v[1],
        })
    }

    /// Parses the dotted forms as `sw.txt` spells them after its `V ` (`"4.09.1"`, `"4.0421.4"`, `"7.0642.0ch"`).
    /// The middle number has two or four digits. Only the four-digit form takes a trailing `ch` (either case), and only
    /// the two-digit one a patch number of two digits that starts with `0`. The major and patch numbers have 1–4 digits
    /// and else no leading zero, so each spells back as read ([`SwVersion::id_fragment`]). Returns `None` for other
    /// forms, including `MM.mm` and `3.0452.0prc`.
    pub const fn parse_dotted(s: &str) -> Option<SwVersion> {
        let b = s.as_bytes();
        let Some((major, i)) = digits(b, 0, 1, 4, true) else {
            return None;
        };
        if i >= b.len() || b[i] != b'.' {
            return None;
        }
        let middle = i + 1;
        let Some((build, i)) = digits(b, middle, 2, 4, false) else {
            return None;
        };
        let width = i - middle;
        if i >= b.len() || b[i] != b'.' {
            return None;
        }
        let last = i + 1;
        let padded = width == 2 && b.len() == last + 2 && b[last] == b'0';
        let Some((patch, i)) = digits(b, last, 1, 4, !padded) else {
            return None;
        };
        if width == 2 && i == b.len() {
            return Some(SwVersion::ShortDotted {
                major,
                minor: build,
                patch,
                padded,
            });
        }
        if width != 4 {
            return None;
        }
        let china = match b.len() - i {
            0 => false,
            2 if b[i].eq_ignore_ascii_case(&b'c') && b[i + 1].eq_ignore_ascii_case(&b'h') => true,
            _ => return None,
        };
        Some(SwVersion::Dotted {
            major,
            build,
            patch,
            china,
        })
    }

    /// The version's fragment in a new build id: each number with at least two digits (4.08 → `0408`, so
    /// `rh20-v0408`); the dotted form whole, as `sw.txt` spells it (`rh51-v4.0421.4`, `rh51-v7.0642.0ch`).
    pub const fn id_fragment(self) -> IdFragment {
        IdFragment(self)
    }

    /// Orders two versions of one form (`None` across forms) and, in the dotted form, of one line (`None` between a
    /// China build and another): each number as an integer, in order.
    pub const fn compare(&self, other: &SwVersion) -> Option<Ordering> {
        match (*self, *other) {
            (SwVersion::MajorMinor { major: am, minor: an }, SwVersion::MajorMinor { major: bm, minor: bn }) => {
                Some(order(am, bm).then(order(an, bn)))
            }
            (
                SwVersion::Dotted {
                    major: am,
                    build: ab,
                    patch: ap,
                    china: ac,
                },
                SwVersion::Dotted {
                    major: bm,
                    build: bb,
                    patch: bp,
                    china: bc,
                },
            ) => {
                if ac != bc {
                    return None;
                }
                Some(order(am, bm).then(order(ab, bb)).then(order(ap, bp)))
            }
            (
                SwVersion::ShortDotted {
                    major: am,
                    minor: an,
                    patch: ap,
                    padded: az,
                },
                SwVersion::ShortDotted {
                    major: bm,
                    minor: bn,
                    patch: bp,
                    padded: bz,
                },
            ) => Some(
                order(am, bm)
                    .then(order(an, bn))
                    .then(order(ap, bp))
                    .then(order(az as u16, bz as u16)),
            ),
            (SwVersion::MajorMinor { .. }, SwVersion::Dotted { .. } | SwVersion::ShortDotted { .. })
            | (SwVersion::Dotted { .. }, SwVersion::MajorMinor { .. } | SwVersion::ShortDotted { .. })
            | (SwVersion::ShortDotted { .. }, SwVersion::MajorMinor { .. } | SwVersion::Dotted { .. }) => None,
        }
    }
}

/// A version's fragment in a build id ([`SwVersion::id_fragment`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct IdFragment(pub SwVersion);

impl FactValue for IdFragment {}

impl core::fmt::Display for IdFragment {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            SwVersion::MajorMinor { major, minor } => write!(f, "{major:02}{minor:02}"),
            SwVersion::ShortDotted {
                major,
                minor,
                patch,
                padded,
            } => {
                let width = if padded { 2 } else { 1 };
                write!(f, "{major}.{minor:02}.{patch:0width$}")
            }
            SwVersion::Dotted {
                major,
                build,
                patch,
                china,
            } => write!(f, "{major}.{build:04}.{patch}{}", if china { "ch" } else { "" }),
        }
    }
}

/// A component a composition rule names.
#[derive(Clone, Copy, Debug)]
pub enum Component {
    /// A silicon revision.
    Silicon(&'static SiliconRev),
    /// A companion part.
    Companion(&'static CompanionPart),
    /// Another part.
    Part(PartRef),
}

/// A legality rule. The resolver judges firmware rules against the build's identity; the catalogue's tests check
/// composition rules on the board literals.
#[derive(Clone, Copy, Debug)]
pub enum Legality {
    /// Firmware rule (on a board): a build of `image` older than `version` must not run here (a bulletin's "MCU SW
    /// version 3.62 or later must be used with Combo Memory 4347029").
    MinSw {
        /// The image whose version is judged.
        image: ImageRole,
        /// The part the bulletin names, if it names one.
        part: Option<PartRef>,
        /// The minimum.
        version: SwVersion,
        /// The minimum as the bulletin spells it (refusals quote it).
        spelled: &'static str,
        /// The bulletin.
        ev: Ev,
    },
    /// Composition rule (on a board): `a` is fitted only together with `b` (UPP8M v6.11 only with UEMEK 3.0).
    Pairing {
        /// The component that needs the other.
        a: Component,
        /// The component it needs.
        b: Component,
        /// The bulletin.
        ev: Ev,
    },
    /// Composition rule (on a board): a strap that selects a die option is fitted only with that die.
    Strap {
        /// The strap part as fitted.
        strap: PartRef,
        /// The die it is fitted for.
        die: &'static SiliconRev,
        /// The bulletin.
        ev: Ev,
    },
    /// Firmware rule (on a product): builds of `image` run only on boards whose HWID lies in `range`.
    HwidRange {
        /// The image the rule is about.
        image: ImageRole,
        /// The HWIDs its builds support.
        range: HwidRange,
        /// The bulletin.
        ev: Ev,
    },
    /// Firmware rule (on a product): builds of `image` do not support boards fitting `die` (NHL-8 SB-027: "3650 SW
    /// does not support UPP_WD2 v3.2").
    SoftwareUnsupportedDie {
        /// The image the rule is about.
        image: ImageRole,
        /// The die.
        die: &'static SiliconRev,
        /// The bulletin.
        ev: Ev,
    },
}

impl Legality {
    /// A minimum software version as the bulletin spells it. In a `static`, a spelling that is not a version fails to
    /// compile.
    pub const fn min_sw(image: ImageRole, part: Option<PartRef>, spelled: &'static str, ev: Ev) -> Legality {
        match SwVersion::parse_major_minor(spelled) {
            Some(version) => Legality::MinSw {
                image,
                part,
                version,
                spelled,
                ev,
            },
            None => panic!("a minimum software version must read as MAJOR.MINOR"),
        }
    }
}

/// The identity one image of a build carries.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ImageIdentity {
    /// Which image.
    pub role: ImageRole,
    /// The type designator, verbatim (`"RH-20"`).
    pub designator: &'static str,
}

/// A firmware pairing: a build set whose images carry these identities runs on these boards, under these rules.
#[derive(Clone, Copy, Debug)]
pub struct FirmwarePairing {
    /// The identity each image of the set carries.
    pub images: &'static [ImageIdentity],
    /// The boards its builds may run on, by preference: without `--board`, a build runs on the first it is legal on.
    /// There is no default board beyond this list.
    pub boards: &'static [&'static Board],
    /// How a package of its builds is read; `None`: none is read.
    pub package: Option<&'static PackageRule>,
    /// Its builds' built-in landmark set (a key of `ngfxe_fw_mcu::sig::BUILTIN`), loaded at the caller's choice.
    pub landmarks: Option<SetKey>,
    /// The landmark set's path as the run prints it in its `landmarks` line, kept byte for byte for the reference
    /// boards' recorded output.
    pub landmarks_path: Option<&'static str>,
    /// The ids of its boards' nodes its builds run without, never the step node: each holds its place in the machine,
    /// sends nothing and drops what reaches it. The known-limitations row `node-absent` names each and what the phone
    /// loses (`cargo xtask check-debt`). None for a board of one node.
    pub absent: &'static [&'static str],
    /// The DSP implementation per slot of its builds ([`Build::dsp`] overrides it): `All(Lle)`, the DSP's own code,
    /// for every new pairing.
    pub dsp: DspDefaults,
    /// How the identities, the board list and the rules are known.
    pub ev: Ev,
}

impl FirmwarePairing {
    /// The designator the image of `role` carries.
    pub fn designator(&self, role: ImageRole) -> Option<&'static str> {
        self.images.iter().find(|i| i.role == role).map(|i| i.designator)
    }

    /// Whether the pairing lists the board `board_id`.
    pub fn runs_on(&self, board_id: &str) -> bool {
        self.boards.iter().any(|b| b.id == board_id)
    }
}

/// Another spelling of a product's designator that its images carry.
#[derive(Clone, Copy, Debug)]
pub struct Alias {
    /// The spelling, verbatim.
    pub designator: &'static str,
    /// Where it was read.
    pub ev: Ev,
}

/// A product (L8): one type designator.
#[derive(Clone, Copy, Debug)]
pub struct Product {
    /// The type designator (`"RH-20"`).
    pub designator: &'static str,
    /// The marketing names.
    pub names: &'static [&'static str],
    /// Nokia's generation label as its documents print it (`"DCT-4"`, `"DCT4.5"`, `"BB5.0"`): shown, never keyed on.
    /// Copied from the catalog's `identity.label` and held to it by `ngfxe-catalogue`'s `tests/product_catalog.rs`;
    /// `Unknown` where none was read.
    pub label: Fact<&'static str>,
    /// The product whose builds this one **shares** ([`Product::shared_builds`]), for a regional or suffix designator
    /// (RH-52 → RH-51, `NPM-6X` → `NPM-6`; MAME's parent/clone). **Nothing else is inherited**: the regional types
    /// differ in bands and parts. `None` for a standalone product.
    pub parent: Option<&'static Product>,
    /// Other spellings of the designator its images carry; an image spelling one is this product's
    /// ([`Product::answers_to`]).
    pub aliases: &'static [Alias],
    /// The boards, one per PCB revision.
    pub boards: &'static [&'static Board],
    /// The firmware pairings.
    pub pairings: &'static [FirmwarePairing],
    /// The registered builds.
    pub builds: &'static [&'static Build],
    /// Its known sales packages.
    pub variants: &'static [&'static Variant],
    /// The variant whose dies are verified and published (the English/Euro one); a build's id names its die.
    pub reference_variant: Option<&'static Variant>,
    /// The look a phone of it shows first: `package/look` (`modules/ngfxe-assets/skins/<package>/`), or a package's id
    /// for its first look; `None`: the built-in Generic skin.
    pub default_skin: Option<&'static str>,
    /// The radio systems it speaks, as a set: the catalogue runs it when the world serves one of them and names those
    /// served only in part.
    pub radio: Fact<&'static [RadioSystem]>,
    /// What its own software can do that not every phone's can ([`Abilities`]).
    pub abilities: Abilities,
    /// Product-level legality (rules that would otherwise repeat on every board).
    pub legality: &'static [Legality],
}

/// What a phone's own software can do that not every phone's can, the same in every version of it. An app leaves out
/// the actions a phone can never use, and offers those a fact is unknown for, but for e-mail, which it offers only
/// where the program is known. No machine reads them; the network reads the browser's (a phone without one is sent no
/// settings), the e-mail program's (whether its settings go in the same message) and the downloads' timeslots.
///
/// What else an app's offers go by is read where it is recorded: the board's parts (a camera), and the routes by which
/// its builds take content ([`Product::takes_content`]).
#[derive(Clone, Copy, Debug)]
pub struct Abilities {
    /// Multimedia messages: it receives, shows and sends them.
    pub multimedia: Fact<bool>,
    /// Java apps: it installs and runs MIDlet suites.
    pub java: Fact<bool>,
    /// A browser: it opens WAP pages, WML at least, and takes the operator's settings for them over the air. One
    /// without is sent none.
    pub browser: Fact<bool>,
    /// HTML pages: its browser reads them, XHTML's among them. One that reads WML alone opens hardly a site of
    /// today's web as served, so an app starts a new phone of it with pages converted.
    pub html: Fact<bool>,
    /// Some HTML pages, as their sites send them, end its browser by themselves: the phone goes back to where it was
    /// opened from, and everything else goes on. An app starts a new phone of it with pages converted. `Unknown`: none
    /// that anyone has seen.
    pub pages_end_browser: Fact<bool>,
    /// An article of today's web, as its site sends it, shows no text for a minute and longer. An app starts a new phone
    /// of it with pages converted. `Unknown`: not measured.
    pub pages_slow: Fact<bool>,
    /// Where its menus clear the pages its browser keeps, in the menus' words with ` › ` between them (`Services › Clear
    /// the cache`), for a phone whose browser shows a page it has opened before without asking the network again, also
    /// after the phone was off. `None`: its browser asks again. `Unknown`: not measured.
    pub cache_menu: Fact<Option<&'static str>>,
    /// From switched on until its idle screen stands, seconds of its own time, where that is a minute and longer. An app
    /// starts such a phone as fast as the computer can, that long, unless its person chose otherwise. `Unknown`: no start
    /// of a minute was seen.
    pub long_start_s: Fact<u8>,
    /// Files: it has a file system, which a computer lists and reads. One without keeps its contacts, texts and notes
    /// as records of its permanent memory.
    pub files: Fact<bool>,
    /// The lists it gives a computer over its cable.
    pub lists: Fact<CableLists>,
    /// Where its contacts lie in its flash, for a phone that a computer's question for them can restart: an app reads
    /// them there and never asks for them. None: it is asked over its cable.
    pub contacts_in: Fact<Option<StoreArea>>,
    /// The way its menus reach the files of its memory card, in the menus' words with ` › ` between them, and the key
    /// that turns to the card where one does, said whole (`Menu › Tools › File mngr., then press right to reach the
    /// memory card`): where a person opens a file an app put on the card, an app to install among them.
    pub card_menu: Fact<&'static str>,
    /// An app that it installs from its memory card can stand in its menu under a number instead of its name until the
    /// phone is restarted; one sent to it over Bluetooth stands there by its name. `Unknown`: none that anyone has seen.
    pub card_apps_numbered: Fact<bool>,
    /// Where its menus turn the reception of cell broadcasts on and choose their topics, in the menus' words with
    /// ` › ` between them (`Messages › Info messages`). Every phone has the reception off at first.
    pub broadcast_menu: Fact<&'static str>,
    /// It shows a broadcast only if that came on the air after its topic was turned on there: one on the air before, the
    /// phone has for an old one, however often the cell sends it.
    pub broadcast_topic_first: Fact<bool>,
    /// E-mail: a program of its own that fetches from a mailbox and sends over the phone's data connection. E-mail
    /// through a text message centre alone is none.
    pub mail: Fact<NetProgram>,
    /// A streaming player: a program that plays a clip from a server on the network as it comes (RTSP), from a link on a
    /// page or an address typed in.
    pub stream: Fact<NetProgram>,
    /// The special texts it takes for what they hold, by name (`ngfxe_net_vocab::smart`'s: a business card, a ringing
    /// tone); the ones it only shows as a text, or refuses, are not in it.
    pub special_texts: Fact<&'static [&'static str]>,
    /// Seconds after it registers in which it takes a message for one of its programs (a business card, the notice of a
    /// multimedia message, settings) and loses it, as the program is not up yet: after the phone was off the network
    /// holds one that long, by the phone's own time. 0: it loses none.
    pub port_wait_s: Fact<u8>,
    /// The same for the settings the network sends it by itself after it first registers, where a new phone's programs
    /// take longer to be up than on its later starts. `Unknown` or 0: they wait as everything for its programs does.
    pub first_settings_s: Fact<u8>,
    /// On how many timeslots the apps' network carries its long downloads, a short one staying on one: at most as many as
    /// its multislot class has, and only as many as were run on it, no page slower than on one. `Unknown`: one.
    pub download_slots: Fact<u8>,
    /// Synchronising: a program of its own that keeps its contacts and calendar the same as a service's on the network
    /// (SyncML over HTTP).
    pub sync: Fact<NetProgram>,
    /// It shows a flash text as it comes; false: it keeps one as any other text.
    pub flash_texts: Fact<bool>,
    /// Where its gallery uploads pictures to a server on the network whose address its person types in there, in the menus'
    /// words with ` › ` between them (`Gallery › Images › Options › Image uploader`).
    pub upload_menu: Fact<&'static str>,
}

/// A program of the phone's own that uses a service on the network, and how it gets its settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NetProgram {
    /// None.
    #[default]
    No,
    /// One whose settings a person types in.
    Typed,
    /// One a person gives its access point in its menus, by the way there in the menus' words with ` › ` between them:
    /// an app says it.
    Chosen(&'static str),
    /// One that also takes the operator's settings over the air: client provisioning's applications for its service
    /// (e-mail: `25`, and `110` or `143`; a streaming player: `554`; Sync: `w5`).
    Sent,
    /// As [`Self::Sent`], and what a person has to know at the program's first opening, in whole sentences: an app
    /// says them.
    SentWith(&'static str),
    /// As [`Self::Sent`], by a phone that has to have a hardware version before the program runs: without one the phone
    /// starts again or goes off in the middle. So where its image has none, these settings go by themselves alone, once
    /// an app has seen to that.
    SentAlone,
    /// As [`Self::SentAlone`], and what a person does on the phone once they are saved beside others, in whole
    /// sentences: an app says them.
    SentAloneWith(&'static str),
}

impl NetProgram {
    /// Whether it takes the operator's settings over the air.
    #[must_use]
    pub const fn sent(self) -> bool {
        matches!(self, NetProgram::Sent | NetProgram::SentWith(_)) || self.alone()
    }

    /// Whether they go by themselves alone to a phone without a hardware version.
    #[must_use]
    pub const fn alone(self) -> bool {
        matches!(self, NetProgram::SentAlone | NetProgram::SentAloneWith(_))
    }

    /// [`Self::SentAloneWith`] for a phone that keeps new Sync settings beside its first ones, which stay the active
    /// ones, and doesn't ask.
    pub const SENT_ALONE_BESIDE: NetProgram = NetProgram::SentAloneWith(
        "If its Sync then says \"Check sync settings\", choose the new ones there: Settings, Active Internet sync \
         settings, the last ngfxe.",
    );

    /// What a person does on the phone once they are saved beside others, where there is something.
    #[must_use]
    pub const fn once_saved(self) -> Option<&'static str> {
        match self {
            NetProgram::SentAloneWith(what) => Some(what),
            _ => None,
        }
    }

    /// What a person has to know at its first opening, where there is something.
    #[must_use]
    pub const fn first_opening(self) -> Option<&'static str> {
        match self {
            NetProgram::SentWith(what) => Some(what),
            _ => None,
        }
    }

    /// The way its menus reach the access point a person chooses, where it takes none from the operator.
    #[must_use]
    pub const fn menu(self) -> Option<&'static str> {
        match self {
            NetProgram::Chosen(way) => Some(way),
            _ => None,
        }
    }
}

impl FactValue for NetProgram {}

impl Abilities {
    /// Nothing read of them, for the reason `why` (a sketch's, a product's nobody has looked at).
    pub const fn unread(why: &'static str) -> Self {
        Abilities {
            multimedia: Fact::Unknown(why),
            java: Fact::Unknown(why),
            browser: Fact::Unknown(why),
            html: Fact::Unknown(why),
            pages_end_browser: Fact::Unknown(why),
            pages_slow: Fact::Unknown(why),
            cache_menu: Fact::Unknown(why),
            long_start_s: Fact::Unknown(why),
            files: Fact::Unknown(why),
            lists: Fact::Unknown(why),
            contacts_in: Fact::Unknown(why),
            card_menu: Fact::Unknown(why),
            card_apps_numbered: Fact::Unknown(why),
            broadcast_menu: Fact::Unknown(why),
            broadcast_topic_first: Fact::Unknown(why),
            mail: Fact::Unknown(why),
            stream: Fact::Unknown(why),
            special_texts: Fact::Unknown(why),
            port_wait_s: Fact::Unknown(why),
            first_settings_s: Fact::Unknown(why),
            download_slots: Fact::Unknown(why),
            sync: Fact::Unknown(why),
            flash_texts: Fact::Unknown(why),
            upload_menu: Fact::Unknown(why),
        }
    }
}

/// Which lists of a person's data a phone gives a computer that asks for them over its cable, their entries with them. A
/// phone that says only how many calls it holds does not give its calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct CableLists {
    /// Its contacts, its own at least.
    pub contacts: bool,
    /// Its text messages.
    pub messages: bool,
    /// Its calendar.
    pub calendar: bool,
    /// Its missed, received and dialled calls.
    pub calls: bool,
}

impl CableLists {
    /// All of them.
    pub const ALL: CableLists = CableLists {
        contacts: true,
        messages: true,
        calendar: true,
        calls: true,
    };
    /// The contacts alone.
    pub const CONTACTS: CableLists = CableLists {
        contacts: true,
        messages: false,
        calendar: false,
        calls: false,
    };
}

impl FactValue for CableLists {}

/// A part of a phone's flash that its software keeps records in, from the flash's first byte: whole pages of the store,
/// and nothing of what lies beside them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct StoreArea {
    /// Where it starts, bytes.
    pub at: u32,
    /// How long it is, bytes.
    pub len: u32,
}

impl FactValue for StoreArea {}

/// How many parents [`Product::shared_builds`] follows; the catalogue's tests refuse a longer chain (a twin's parent is
/// a standalone product).
pub const PARENT_DEPTH: usize = 4;

impl Product {
    /// Its name for people: its first marketing name (`Nokia 6220`), else its designator (`RH-20`).
    pub const fn model_name(&self) -> &'static str {
        match self.names {
            [name, ..] => name,
            [] => self.designator,
        }
    }

    /// The build of id `id`.
    pub fn build(&self, id: &str) -> Option<&'static Build> {
        self.builds.iter().copied().find(|b| b.id == id)
    }

    /// Its pairing for `build` (one of [`Product::shared_builds`]): the one whose MCU designator matches the build's (a
    /// twin's names its parent's designator).
    pub fn pairing_of(&self, build: &Build) -> Option<&'static FirmwarePairing> {
        let d = build.mcu_designator()?;
        self.pairings.iter().find(|f| f.designator(ImageRole::Mcu) == Some(d))
    }

    /// [`Product::pairing_of`] with its [`FirmwarePairing::package`]; `None` if either is missing.
    pub fn package_of(&self, build: &Build) -> Option<(&'static FirmwarePairing, &'static PackageRule)> {
        let f = self.pairing_of(build)?;
        Some((f, f.package?))
    }

    /// Whether `designator` names this product: its designator, or one of its [`aliases`](Product::aliases).
    pub fn answers_to(&self, designator: &str) -> bool {
        self.designator == designator || self.aliases.iter().any(|a| a.designator == designator)
    }

    /// Every build its images may be: its own [`builds`](Product::builds), then its [`parent`](Product::parent)'s and
    /// theirs, up to [`PARENT_DEPTH`] parents.
    pub fn shared_builds(&self) -> impl Iterator<Item = &'static Build> + '_ {
        let parents = core::iter::successors(self.parent, |p| p.parent).take(PARENT_DEPTH);
        self.builds
            .iter()
            .copied()
            .chain(parents.flat_map(|p| p.builds.iter().copied()))
    }

    /// Whether a person can put content on it from a computer: a build of its ([`Product::shared_builds`]) takes some
    /// kind by a route (`ContentCaps::routes`).
    pub fn takes_content(&self) -> bool {
        self.shared_builds()
            .filter_map(|b| b.content)
            .any(|c| !c.routes.is_empty())
    }

    /// Whether a computer reaches its folders while it runs: a route of a build of its writes into them
    /// ([`InstallRecipe::into_folders`](crate::content::InstallRecipe::into_folders)). One with an inbox alone takes
    /// content, but no file into a folder.
    pub fn opens_folders(&self) -> bool {
        self.shared_builds()
            .filter_map(|b| b.content)
            .any(|c| c.routes.iter().any(|r| r.recipe.into_folders()))
    }

    /// Whether a computer makes and deletes folders on its drives while it runs, its own and its memory card's: a route of
    /// a build of its writes onto both ([`InstallRecipe::onto_drives`](crate::content::InstallRecipe::onto_drives)).
    pub fn opens_drives(&self) -> bool {
        self.shared_builds()
            .filter_map(|b| b.content)
            .any(|c| c.routes.iter().any(|r| r.recipe.onto_drives()))
    }
}

/// How far a family is brought up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FamilyStatus {
    /// Descriptors only: no node crate models it.
    Sketch,
    /// Being brought up: its builds are `Bringup`.
    Bringup,
    /// Supported: its products' verified builds run.
    Supported,
}

/// A family (L0): a grouping for navigation, docs and build features. No behaviour keys on it (the family-feature
/// rule).
#[derive(Clone, Copy, Debug)]
pub struct Family {
    /// Its name, as the build feature spells it (`"upp"`).
    pub name: &'static str,
    /// Its products, sorted by module name (generated by `cargo xtask gen products`).
    pub products: &'static [&'static Product],
    /// How far it is brought up.
    pub status: FamilyStatus,
    /// What its crates model.
    pub capabilities: Capabilities,
    /// Its boards' machine digests, from each product folder's `machine-digests.tsv`. The catalogue reads a board's pin
    /// here (`ngfxe_catalogue::pinned_digest`), and its tests hold every registered board's digest to it; a family with
    /// no registered boards (a test's, the sketches) pins none.
    pub machine_digests: &'static [DigestPins],
}

/// One product folder's `machine-digests.tsv`: a fact record whose evidence says how the digests were taken.
#[derive(Clone, Copy, Debug)]
pub struct DigestPins {
    /// The table: `board<TAB>16 hex digits` lines, `#` comments.
    pub table: &'static str,
    /// How the pins are known.
    pub ev: Ev,
}

impl DigestPins {
    /// Pins as `cargo xtask new-product --pin` records them, with the computation as their evidence (what
    /// `gen products` writes for each folder).
    pub const fn recorded(table: &'static str) -> Self {
        DigestPins {
            table,
            ev: Ev::c(
                "design:architecture: ngfxe_catalogue::machine_digest over the boards' descriptors, recorded by \
                 cargo xtask new-product --pin and held by ngfxe-catalogue's tests/machine_digest.rs [C:run]",
            ),
        }
    }
}

/// **What a family's crates model** (L0): every kind a board may fit that a crate of the family handles, declared as
/// data beside the family's products.
///
/// The catalogue judges a board against **the union over the enabled families** (`ngfxe_catalogue::modelled`), so a
/// kind two families share (the ARM7TDMI of the UPP and MAD lines) is served by either, and no catalogue code names a
/// family's crates or feature. The test [`Capabilities::ev`] names holds each node crate's tables to its family's row.
#[derive(Clone, Copy, Debug)]
pub struct Capabilities {
    /// The SoC lines its node crates build.
    pub socs: &'static [SocKind],
    /// The dies its node crates have a revision row for, by [`SiliconRev`] id. A die of a line in
    /// [`Capabilities::socs`] that is missing here is refused, never built as another die of its line.
    pub silicon: &'static [&'static str],
    /// The cores its core crates run, each with a byte order a crate variant fetches by.
    pub cores: &'static [(CoreKind, Endian)],
    /// The DSP megacells its crates build around a core.
    pub megacells: &'static [MegacellKind],
    /// The DSP core types its core crates run.
    pub dsps: &'static [DspKind],
    /// The DSP slots a stand-in is compiled into, by SoC line and DSP interface: such a slot is offered the stand-in
    /// (`ngfxe_catalogue::dsp::offered`) where the node crate knows the build's program.
    pub stand_ins: &'static [(SocKind, DspInterface)],
    /// The companion lineages its PMIC models cover.
    pub companions: &'static [CompanionLineage],
    /// The SoC lines whose node crates run the board's battery pack as a cell that starts at a given charge and drains
    /// (`--battery`). On a line that is missing here the battery stays full.
    pub battery_charge: &'static [SocKind],
    /// The part models its node crates provide, by key (companion register models, panels, camera accelerators, RF
    /// dies).
    pub models: &'static [ModelKey],
    /// The bands its radio models tune.
    pub bands: &'static [Band],
    /// The lay procedures its factory steps run (a [`PackageRule`]'s).
    pub procedures: &'static [ProcedureId],
    /// The most nodes a machine of it holds.
    pub max_nodes: u8,
    /// The test that holds each node crate's tables to this row.
    pub ev: Ev,
}

impl Capabilities {
    /// A family no crate models (a sketch).
    pub const NONE: Capabilities = Capabilities {
        socs: &[],
        silicon: &[],
        cores: &[],
        megacells: &[],
        dsps: &[],
        stand_ins: &[],
        companions: &[],
        battery_charge: &[],
        models: &[],
        bands: &[],
        procedures: &[],
        max_nodes: 0,
        ev: Ev::c("design:architecture: a family no crate models answers for nothing"),
    };
}

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::string::ToString;
    use core::cmp::Ordering;

    use super::{Abilities, Product, SwVersion};
    use crate::fact::Fact;

    const fn product(names: &'static [&'static str]) -> Product {
        Product {
            designator: "TP-1",
            names,
            label: Fact::Unknown("a test product"),
            parent: None,
            aliases: &[],
            boards: &[],
            pairings: &[],
            builds: &[],
            variants: &[],
            reference_variant: None,
            default_skin: None,
            radio: Fact::Unknown("a test product"),
            abilities: Abilities::unread("a test product"),
            legality: &[],
        }
    }

    /// A product for people: its first marketing name, else its designator.
    #[test]
    fn a_product_is_named_by_its_first_name_else_its_designator() {
        assert_eq!(product(&["Test 1", "Test 1i"]).model_name(), "Test 1");
        assert_eq!(product(&[]).model_name(), "TP-1");
    }

    /// The dotted form reads a version as `sw.txt` spells it after its `V `, and spells it back whole; anything else,
    /// an `MM.mm` version among it, is no dotted version.
    #[test]
    fn a_dotted_version_reads_as_sw_txt_spells_it() {
        let v = |major, build, patch, china| SwVersion::Dotted {
            major,
            build,
            patch,
            china,
        };
        for (spelled, version, fragment) in [
            ("4.0421.4", v(4, 421, 4, false), "4.0421.4"),
            ("7.0642.0ch", v(7, 642, 0, true), "7.0642.0ch"),
            ("7.0642.0CH", v(7, 642, 0, true), "7.0642.0ch"),
            ("7.0642.2", v(7, 642, 2, false), "7.0642.2"),
            ("10.0101.12", v(10, 101, 12, false), "10.0101.12"),
            ("0.0000.0", v(0, 0, 0, false), "0.0000.0"),
        ] {
            assert_eq!(SwVersion::parse_dotted(spelled), Some(version), "{spelled}");
            assert_eq!(version.id_fragment().to_string(), fragment, "{spelled}");
        }
        for refused in [
            "V 4.0421.4", // the line's `V ` is its reader's
            "4.0421",
            "4.421.4",
            "5.3.0",
            "5.53.0ch",
            "5.53.0CH",
            "05.53.0",
            "5.53.000",
            "5.53.010",
            "5.53.01ch",
            "5.53.0\0",
            "3.0452.0prc",
            "4.04210.4",
            "04.0421.4", // a leading zero would not spell back
            "4.0421.04",
            "12345.0421.4",
            "4.0421.4c",
            "4.0421.4chx",
            "4.0421.4 ch",
            "4.0421.4.1",
            "4.0421.",
            ".0421.4",
            "a4.0421.4",
            "4.0421.4\0",
            "",
        ] {
            assert_eq!(SwVersion::parse_dotted(refused), None, "{refused:?}");
        }
        // the two forms read apart
        assert_eq!(SwVersion::parse_major_minor("4.0421.4"), None);
        assert_eq!(SwVersion::parse_dotted("4.08"), None);
        assert_eq!(SwVersion::parse_dotted("a4.08"), None);
    }

    /// All nine short versions in the 6600's firmware \[C:fw\] and the eight of the RA-2's modem \[C:fw\] keep their
    /// middle number's width, their last one's, and their order.
    #[test]
    fn short_versions_keep_their_own_order_and_spelling() {
        let read = |s: &str| SwVersion::parse_dotted(s).unwrap();
        for line in [
            &[
                "3.42.1", "3.44.1", "3.48.0", "3.49.1", "3.49.2", "4.09.1", "4.17.0", "5.27.0", "5.53.0",
            ][..],
            &[
                "2.35.0", "3.35.2", "3.39.0", "3.39.01", "4.49.00", "4.49.03", "4.55.01", "4.64.40",
            ],
        ] {
            let mut previous = None;
            for &s in line {
                let v = read(s);
                assert!(matches!(v, SwVersion::ShortDotted { .. }));
                assert_eq!(v.id_fragment().to_string(), s);
                assert_eq!(v.compare(&v), Some(Ordering::Equal));
                if let Some(p) = previous {
                    assert_eq!(v.compare(&p), Some(Ordering::Greater));
                    assert_eq!(p.compare(&v), Some(Ordering::Less));
                }
                previous = Some(v);
            }
        }
        let short = read("4.09.1");
        for other in [
            read("4.0009.1"),
            read("4.0009.1ch"),
            SwVersion::parse_major_minor("4.09").unwrap(),
        ] {
            assert_ne!(short, other);
            assert_eq!(short.compare(&other), None);
            assert_eq!(other.compare(&short), None);
        }
    }

    /// Dotted versions order by major number, build and patch within their line, the 7610's in the order of their
    /// dates; a China build is a line of its own, and no version orders against the other form's. `MM.mm` orders as
    /// it did.
    #[test]
    fn dotted_versions_order_within_their_line() {
        let read = |s: &str| SwVersion::parse_dotted(s).unwrap();
        let global = [
            "4.0421.4", "4.0424.4", "4.0427.0", "4.0437.4", "4.0440.2", "4.0441.0", "5.0509.0", "6.0522.0", "7.0642.0",
            "7.0642.2",
        ];
        let china = [
            "4.0421.4ch",
            "4.0424.4ch",
            "4.0437.4ch",
            "4.0441.0ch",
            "4.0445.0ch",
            "5.0509.0ch",
            "6.0525.0ch",
            "7.0642.0ch",
        ];
        for line in [&global[..], &china[..]] {
            for w in line.windows(2) {
                let (a, b) = (read(w[0]), read(w[1]));
                assert_eq!(a.compare(&b), Some(Ordering::Less), "{} < {}", w[0], w[1]);
                assert_eq!(b.compare(&a), Some(Ordering::Greater), "{} > {}", w[1], w[0]);
                assert_eq!(a.compare(&a), Some(Ordering::Equal));
            }
        }
        for g in global {
            for c in china {
                assert_eq!(read(g).compare(&read(c)), None, "{g} and {c}: two lines");
                assert_eq!(read(c).compare(&read(g)), None, "{c} and {g}: two lines");
            }
        }
        let mm = |major, minor| SwVersion::MajorMinor { major, minor };
        assert_eq!(mm(5, 15).compare(&read("4.0421.4")), None);
        assert_eq!(read("4.0421.4").compare(&mm(5, 15)), None);
        assert_eq!(mm(5, 2).compare(&mm(5, 15)), Some(Ordering::Less));
        assert_eq!(mm(5, 20).compare(&mm(5, 15)), Some(Ordering::Greater));
        assert_eq!(mm(6, 1).compare(&mm(5, 99)), Some(Ordering::Greater));
        assert_eq!(mm(4, 8).compare(&mm(4, 8)), Some(Ordering::Equal));
    }
}
