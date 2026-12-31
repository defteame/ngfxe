// SPDX-License-Identifier: MPL-2.0

//! The app's feature flags: one typed registry ([`FLAGS`]) and the address's other parameters ([`PARAMS`]), as data.
//! `cargo xtask gen ts` writes both into `@ngfxe/core`'s protocol (`FLAGS`, `PARAMS`, the `FlagKey` type) and the
//! register ([`REGISTER`], [`register_markdown`]); the page resolves every flag once, before its core starts;
//! `cargo xtask check-flags` holds the registry, the environments' files and the code to it.
//!
//! - A flag decides what is offered, never what the machine does. The registry is in the `app-lib` layer, which no
//!   machine crate reaches; a flag reaches the core only as a host switch onto what the session documents as not state
//!   ([`Carrier`], [`switches`]: LLE mode's DSP translator, a node's speed switches), and a test opens a phone under
//!   every value of every such flag and requires the same canonical options (`ngfxe-app-driver`'s `tests/flags.rs`).
//!   Every Host flag names the test that shows the machine the same both ways ([`Flag::determinism`]).
//! - Not a security boundary: a site's access rule decides who reaches it; anyone with the page's tools can flip a
//!   flag.
//! - Kinds ([`Kind`]): Release (an unreleased feature, short-lived: a stage, an owner and an expiry at most 180 days
//!   after it was added), Ops (a kill switch or a host strategy kept on purpose, reviewed yearly), Diagnostic
//!   (permanent, never set by an environment).
//! - Resolution, highest first (the page's `core/flags.ts`): the address (`?flag.<key>=…`, or the flag's alias,
//!   `?xlat=off`), then this browser's kept overrides, each only where the flag may be overridden there
//!   ([`Overridable`] against the environment's [`Overrides`]); the environment's file (`env.json`'s `flags`); the
//!   default, which is the fail-safe. Fixed for a page's life.
//!
//! The Release flags: the skin editor's (`skins.editor`) and that of the models with web modules of their own
//! (`models.early`), both Released: on everywhere, kept as a kill switch until they expire; and that of the models of a
//! family with no phone in a release yet (`models.next`), a Preview: off, and on in local and dev. The phone's own DSP
//! code is the default without a flag.

use serde::{Deserialize, Serialize};

/// What a flag is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "FlagKind"))]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Gates an unreleased feature; short-lived.
    Release,
    /// A kill switch or a host strategy kept on purpose; reviewed yearly.
    Ops,
    /// A switch for diagnosis; permanent; never set by an environment.
    Diagnostic,
}

/// A Release flag's stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "FlagStage"))]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Not built into a release build; off.
    Experimental,
    /// Built, dormant: off by default, on in dev.
    Preview,
    /// On everywhere; the flag goes at the next release.
    Released,
    /// Off everywhere; the feature's code goes.
    Deprecated,
}

/// Who reads a flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "FlagReach"))]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    /// The page alone.
    Page,
    /// The core: as a host switch ([`Carrier`]).
    Host,
}

/// A host a flag means something on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "FlagHost"))]
#[serde(rename_all = "snake_case")]
pub enum Host {
    /// The browser's page and its worker.
    Web,
    /// The desktop app (its native core): today it reads every flag's default.
    Desktop,
}

/// How a flag reaches what it sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "FlagCarrier"))]
#[serde(rename_all = "snake_case")]
pub enum Carrier {
    /// The page itself (what it offers, which core it starts).
    Page,
    /// The core's worker as it is set up (its translator's makers, its message ring): never the session.
    Worker,
    /// Where the core keeps the phones (`hello`'s `store`): never the session.
    Store,
    /// Where the host links' WebSockets go (`hello`'s `links`): never the session.
    Links,
    /// LLE mode's DSP translator (`hello`'s `xlat`, the session's `dsp_interpret`: not state).
    Xlat,
    /// A node's speed switch, [`Flag::switch`] (`hello`'s `speed`, the session's `speed`: not state).
    Speed,
    /// The host's log, [`Flag::switch`]: `hello`'s `log` names it, never the session (the browser's log keeps the
    /// firmware trace transport's port lines only when asked: [`TRACE_PORTS`]).
    Log,
}

/// Who may override a flag from the address or this browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "FlagOverridable"))]
#[serde(rename_all = "snake_case")]
pub enum Overridable {
    /// Nobody: the environment's file and the default alone.
    No,
    /// Where the environment allows overrides ([`Overrides::Any`]: local and dev).
    Gated,
    /// Anyone, prod too (a diagnosis must work where the problem is).
    Anyone,
}

/// What overrides an environment allows (`env.json`'s `overrides`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "FlagOverrides"))]
#[serde(rename_all = "snake_case")]
pub enum Overrides {
    /// Every overridable flag (local, dev; a page without an environment).
    #[default]
    Any,
    /// Only the flags anyone may override (prod).
    Listed,
}

/// A flag's values and its default (the fail-safe).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "FlagValues"))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Value {
    /// On or off.
    Bool {
        /// The default.
        default: bool,
    },
    /// One of a few words.
    Choice {
        /// The words.
        #[cfg_attr(feature = "ts", ts(type = "string[]"))]
        choices: &'static [&'static str],
        /// The default, one of them.
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        default: &'static str,
    },
    /// A whole number.
    Int {
        /// The least.
        min: i64,
        /// The most.
        max: i64,
        /// The default.
        default: i64,
    },
    /// A text (a URL); empty: none.
    Text {
        /// The default.
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        default: &'static str,
    },
}

/// One flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Flag {
    /// `area.name`, unique.
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub key: &'static str,
    /// Its kind.
    pub kind: Kind,
    /// A Release flag's stage.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub stage: Option<Stage>,
    /// Its values and default.
    pub value: Value,
    /// Who reads it.
    pub reach: Reach,
    /// The hosts it means something on.
    #[cfg_attr(feature = "ts", ts(type = "FlagHost[]"))]
    pub hosts: &'static [Host],
    /// How it reaches what it sets.
    pub carrier: Carrier,
    /// [`Carrier::Speed`]'s switch as the node names it, or [`Carrier::Log`]'s as `hello`'s `log` does.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "string"))]
    pub switch: Option<&'static str>,
    /// Who may override it.
    pub overridable: Overridable,
    /// Its address alias of before the registry (`xlat` for `?xlat=off`), so no link, note or test breaks.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "string"))]
    pub alias: Option<&'static str>,
    /// For a Host flag: the trial that shows the machine the same both ways.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "string"))]
    pub determinism: Option<&'static str>,
    /// What it does, for people.
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub description: &'static str,
    /// Who answers for it.
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub owner: &'static str,
    /// When it was added, `YYYY-MM-DD`.
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub added: &'static str,
    /// A Release flag's end, `YYYY-MM-DD`: at most [`RELEASE_DAYS`] after `added`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "string"))]
    pub expires: Option<&'static str>,
    /// An Ops flag's next review, `YYYY-MM-DD`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "string"))]
    pub review: Option<&'static str>,
}

/// An address parameter that is not a flag: every name the page's address may carry is a flag's alias, a flag's
/// `flag.<key>`, or one of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "AddressParam"))]
pub struct Param {
    /// The name.
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub name: &'static str,
    /// What it does.
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub what: &'static str,
}

/// The longest a Release flag lives, in days.
pub const RELEASE_DAYS: i64 = 180;

/// The address's general form of a flag's override: `?flag.<key>=<value>`.
pub const ADDRESS_PREFIX: &str = "flag.";

/// Where this browser keeps its overrides (`localStorage`): a JSON object, key to value.
pub const STORED_KEY: &str = "ngfxe.flags";

/// Who answers for the flags of today.
const OWNER: &str = "the maintainers";
/// When today's flags joined the registry.
const ADDED: &str = "2026-10-25";
/// Their review.
const REVIEW: &str = "2027-10-25";

/// The canonical-options test's name: the trial every Host flag that never reaches the session names.
pub const CANONICAL_TRIAL: &str = "a_phone_opens_with_the_same_options_under_every_flag";

const WEB: &[Host] = &[Host::Web];
const BOTH: &[Host] = &[Host::Web, Host::Desktop];

const fn flag(key: &'static str, kind: Kind, value: Value, reach: Reach, carrier: Carrier) -> Flag {
    Flag {
        key,
        kind,
        stage: None,
        value,
        reach,
        hosts: WEB,
        carrier,
        switch: None,
        overridable: Overridable::Anyone,
        alias: None,
        determinism: None,
        description: "",
        owner: OWNER,
        added: ADDED,
        expires: None,
        review: None,
    }
}

/// The registry, in this order: the Ops flags, the Release ones, then the Diagnostic ones by area.
pub const FLAGS: &[Flag] = &[
    Flag {
        hosts: BOTH,
        overridable: Overridable::No,
        description: "The registry's flash images, listed and downloaded (a kill switch).",
        review: Some(REVIEW),
        ..flag(
            "images.premade",
            Kind::Ops,
            Value::Bool { default: true },
            Reach::Page,
            Carrier::Page,
        )
    },
    Flag {
        alias: Some("xlat"),
        determinism: Some("xlat_schedules"),
        description: "LLE mode's DSP translator; off, the DSP's code is interpreted alone (for diagnosis).",
        review: Some(REVIEW),
        ..flag(
            "dsp.xlat",
            Kind::Ops,
            Value::Bool { default: true },
            Reach::Host,
            Carrier::Xlat,
        )
    },
    Flag {
        stage: Some(Stage::Released),
        overridable: Overridable::Gated,
        description: "The skin editor: a skin's Edit button, a look's views and their outlines on a canvas, \
                      saved as the skin or a copy.",
        added: "2026-11-17",
        expires: Some("2027-05-16"),
        ..flag(
            "skins.editor",
            Kind::Release,
            Value::Bool { default: true },
            Reach::Page,
            Carrier::Page,
        )
    },
    Flag {
        stage: Some(Stage::Released),
        overridable: Overridable::Gated,
        description: "The models with web modules of their own: listed in All phones, built from your own firmware \
                      files and run on their family's modules, which only they download. The desktop app offers what \
                      its build has.",
        added: "2026-12-07",
        expires: Some("2027-06-05"),
        ..flag(
            "models.early",
            Kind::Release,
            Value::Bool { default: true },
            Reach::Page,
            Carrier::Page,
        )
    },
    Flag {
        stage: Some(Stage::Preview),
        overridable: Overridable::Gated,
        description: "The models of a family with no phone in a release yet, as models.early offers the others. The \
                      desktop app offers what its build has.",
        added: "2026-12-28",
        expires: Some("2027-06-26"),
        ..flag(
            "models.next",
            Kind::Release,
            Value::Bool { default: false },
            Reach::Page,
            Carrier::Page,
        )
    },
    Flag {
        alias: Some("xlatmaker"),
        determinism: Some("xlat_schedules"),
        description: "Who makes the translator's blocks: the second worker (on), the core's worker (off), more \
                      rounds (rounds), or a warm start's blocks at first meeting (warm0).",
        ..flag(
            "dsp.xlat_maker",
            Kind::Diagnostic,
            Value::Choice {
                choices: &["on", "off", "rounds", "warm0"],
                default: "on",
            },
            Reach::Host,
            Carrier::Worker,
        )
    },
    Flag {
        alias: Some("xlatmakers"),
        determinism: Some("xlat_schedules"),
        description: "How many translator makers the core starts (for measuring).",
        ..flag(
            "dsp.xlat_makers",
            Kind::Diagnostic,
            Value::Int {
                min: 1,
                max: 16,
                default: 1,
            },
            Reach::Host,
            Carrier::Worker,
        )
    },
    Flag {
        alias: Some("xlatring"),
        determinism: Some(CANONICAL_TRIAL),
        description: "The maker's answers through the shared ring on a cross-origin isolated page; off, as messages \
                      (for an A/B measurement).",
        ..flag(
            "dsp.xlat_ring",
            Kind::Diagnostic,
            Value::Bool { default: true },
            Reach::Host,
            Carrier::Worker,
        )
    },
    Flag {
        alias: Some("secondcore"),
        determinism: Some("words_that_move_under_the_a_dsp_set_it_back"),
        added: "2026-12-24",
        description: "A processor of the phone on a second worker (a DSP), where the page shares memory and the \
                      computer has four processor cores, or eight for a phone with an application engine beside its \
                      modem, in a computer's Chromium browser and Firefox, on Android and in Safari for some phones \
                      only, elsewhere and with fewer cores if given; off, every one in the core's worker. Of a phone \
                      with two such parts, each on a worker of its own where a core is free for it, the modem's DSP \
                      alone (modem) or the application engine's (engine). A number fixes how many threads the phone \
                      runs on, whatever the computer has free: 1 as off, 2 or 3.",
        ..flag(
            "core.second",
            Kind::Diagnostic,
            Value::Choice {
                choices: &["on", "off", "modem", "engine", "1", "2", "3"],
                default: "on",
            },
            Reach::Host,
            Carrier::Worker,
        )
    },
    Flag {
        alias: Some("mcuxlat"),
        switch: Some("mcu-xlat"),
        determinism: Some("a_parked_loop_then_the_mcu_translator_holds_the_machine_s_steps"),
        description: "The MCU's translator (the node's speed switch `mcu-xlat`): as built, on or off.",
        ..flag(
            "mcu.xlat",
            Kind::Diagnostic,
            Value::Choice {
                choices: &["built", "on", "off"],
                default: "built",
            },
            Reach::Host,
            Carrier::Speed,
        )
    },
    Flag {
        alias: Some(TRACE_PORTS),
        switch: Some(TRACE_PORTS),
        determinism: Some(CANONICAL_TRIAL),
        description: "The firmware trace's message-port traffic (ports 0xED and 0xEE) in the browser's log; the host's \
                      log alone, never the machine.",
        ..flag(
            "debug.trace_ports",
            Kind::Diagnostic,
            Value::Bool { default: false },
            Reach::Host,
            Carrier::Log,
        )
    },
    Flag {
        alias: Some("store"),
        determinism: Some(CANONICAL_TRIAL),
        description: "Where the core keeps the phones: as the browser allows (auto), OPFS, IndexedDB or memory.",
        ..flag(
            "debug.store",
            Kind::Diagnostic,
            Value::Choice {
                choices: &["auto", "opfs", "idb", "memory"],
                default: "auto",
            },
            Reach::Host,
            Carrier::Store,
        )
    },
    Flag {
        alias: Some("links"),
        overridable: Overridable::Gated,
        determinism: Some(CANONICAL_TRIAL),
        description: "Where the host links' WebSockets go (`ngfxe bridge`'s origin); ignored where overrides are not \
                      allowed.",
        ..flag(
            "debug.links",
            Kind::Diagnostic,
            Value::Text { default: "" },
            Reach::Host,
            Carrier::Links,
        )
    },
    Flag {
        alias: Some("images"),
        overridable: Overridable::Gated,
        description: "The registry's server instead of the page's own (`/images/`); ignored where overrides \
                      are not allowed.",
        ..flag(
            "debug.images",
            Kind::Diagnostic,
            Value::Text { default: "" },
            Reach::Page,
            Carrier::Page,
        )
    },
    Flag {
        alias: Some("core"),
        description: "The core the page runs: the machine's (wasm), @ngfxe/core's mock, or this app's demo.",
        ..flag(
            "debug.core",
            Kind::Diagnostic,
            Value::Choice {
                choices: &["wasm", "mock", "demo"],
                default: "wasm",
            },
            Reach::Page,
            Carrier::Page,
        )
    },
    Flag {
        alias: Some("measure"),
        description: "The measuring panel: a held state run interpreted and translated in this browser.",
        ..flag(
            "debug.measure",
            Kind::Diagnostic,
            Value::Bool { default: false },
            Reach::Page,
            Carrier::Page,
        )
    },
    Flag {
        alias: Some("touch"),
        hosts: BOTH,
        description: "The phone's touch areas drawn over it: which key a finger at each point presses.",
        added: "2026-11-03",
        ..flag(
            "debug.touch",
            Kind::Diagnostic,
            Value::Bool { default: false },
            Reach::Page,
            Carrier::Page,
        )
    },
];

/// The address's other parameters.
pub const PARAMS: &[Param] = &[
    Param {
        name: "power",
        what: "powers on that phone or flash image once the library lists it (how the desktop's command line opens one)",
    },
    Param {
        name: "scale",
        what: "with power: the screen's scale (0 as large as fits)",
    },
    Param {
        name: "look",
        what: "with power: the phone drawn or its photo",
    },
    Param {
        name: "skin",
        what: "with power: the skin",
    },
    Param {
        name: "views",
        what: "with power: the views shown",
    },
    Param {
        name: "notice",
        what: "a notice the page shows once (for an old configuration link)",
    },
    Param {
        name: "try",
        what: "Try it: the phone an id names, opened at once (made from a flash image of the registry, then reused)",
    },
    Param {
        name: "start",
        what: "the access link's page (pass/?start): on a gated site, the installed app's start — on to the app with \
               a code the site takes, else a form for one",
    },
    Param {
        name: "dsp",
        what: "the DSP the page starts with (hle, lle): the tests', kept by this browser",
    },
    Param {
        name: "audio.floor",
        what: "what a key leaves queued of a held sound cushion, milliseconds: a timing run's (left out, the queue's \
               target)",
    },
    Param {
        name: "audio.armed",
        what: "the cushion an adaptive sound queue arms, milliseconds: a timing run's (left out, 1.5 s)",
    },
    Param {
        name: "phones",
        what: "the demo core: none before any phone is made",
    },
    Param {
        name: "logs",
        what: "the demo core: lines printed a tick at full speed",
    },
    Param {
        name: "ready",
        what: "the demo core: what this browser holds of the made-up registry's flash images",
    },
    Param {
        name: "files",
        what: "the demo core: no flash image imported yet",
    },
    Param {
        name: "unrunnable",
        what: "the demo core: a die cache's die no phone it runs takes (`1`), which an import never brings but a cache \
               read where it lies can hold (Files no phone can run, in All phones)",
    },
    Param {
        name: "fail",
        what: "the demo core: what it fails at",
    },
    Param {
        name: "view",
        what: "the kit's gallery (`kit`, on the demo core): every token and component in both densities",
    },
    Param {
        name: "fetch",
        what: "the demo core: how a flash image of the registry downloads (slow, or failing part way)",
    },
    Param {
        name: "phonefiles",
        what: "the demo core: the phone's own files in another state (none, being read, not read, one being written, \
               the memory card's alone)",
    },
    Param {
        name: "card",
        what: "the demo core: the demo phones with a slot for a memory card, and what is in it at the start: an empty \
               slot (`none`), an empty card of 32 MB (`empty`), one with a song and a clip (`songs`), a full one of \
               128 MB (`full`), or one with a song and a clip and another taken out before (`out`)",
    },
    Param {
        name: "cardwait",
        what: "the demo core: how long a change of the memory card takes, in milliseconds (at most 120000), the wait \
               while a running phone is off for it",
    },
    Param {
        name: "cardonly",
        what: "the demo core: the demo phones take files on their memory card alone (`1`, with `card`), as a phone \
               whose links take none",
    },
    Param {
        name: "cardapps",
        what: "the demo core: an app such phones (`cardonly=1`) install from the card can stand under a number, and \
               Bluetooth takes content too (`1`)",
    },
    Param {
        name: "drives",
        what: "the demo core: such phones (`cardonly=1`) show their drives over a link while they run (`1`), and files \
               and folders on them are changed with the phone on",
    },
    Param {
        name: "battery",
        what: "the demo core: the demo phones' battery empty (`empty`), so that a phone stays dark when it is started",
    },
    Param {
        name: "kept",
        what: "the demo core: a phone made before was last run by an older ngfxe (`older`), which Start asks about",
    },
    Param {
        name: "personal",
        what: "the demo core: the phone's contacts, messages, calendar and calls read in another state (held half way, \
               waiting, failed, empty, cut short)",
    },
    Param {
        name: "save",
        what: "the demo core: a save of the phone's files that stops half way (`held`)",
    },
    Param {
        name: "host",
        what: "the demo core as the desktop app's host (`desktop`): a save asks where first",
    },
    Param {
        name: "queue",
        what: "the demo core: the install queue's corner",
    },
    Param {
        name: "came",
        what: "the demo core: what a phone sent to the PC beside the install queue (`empty`, `coming`, `picture`, `card`, \
               `broken`, `several`)",
    },
    Param {
        name: "headset",
        what: "the demo core: a headset near a phone with Bluetooth (`near`), taken up by the phone (`connected`), or \
               with a call on it (`call`)",
    },
    Param {
        name: "lights",
        what: "the demo core: its board's lights and the script they play",
    },
    Param {
        name: "vibra",
        what: "the demo core: its vibra's motor on from a phone's start and held (`on`)",
    },
    Param {
        name: "nav",
        what: "the demo core: the Demo phone's navigation key with a key in its middle (`middle`), or a small stick with \
               one (`stick`)",
    },
    Param {
        name: "checks",
        what: "the demo core: the hardware models' checks a phone's wake-ups raise, in its log",
    },
    Param {
        name: "relay",
        what: "the demo core: the way to the site's gateway down while the phone uses it (`down`)",
    },
    Param {
        name: "saved",
        what: "the demo core: a phone whose state isn't kept (`not`), its writes refused as on a full disk",
    },
    Param {
        name: "storage",
        what: "the demo core: the browser's count for the site wrong (`wrong`), which Storage… never shows",
    },
    Param {
        name: "skins",
        what: "the demo core: no skins, not even the built-in one (`none`), with one of the person's own skins and a \
               draft of it (`draft`), with two more built-in skins and one of the person's own, titled a sentence long \
               as the built-in ones are (`long`), with a second built-in skin outlined in curves (`curves`), with the \
               Demo Phone drawn as an SVG picture (`svg`) or lying on its side, its screen turned (`turned`), with \
               the two-pose phone, a clamshell closed and open (`poses`), or with a phone that has a keyboard inside, \
               which no skin fits (`communicator`)",
    },
    Param {
        name: "compass",
        what: "the demo core: the Demo phone with a compass and a thermometer, its compass measuring (`measuring`) or \
               calibrating (`calibrating`) from power-on",
    },
    Param {
        name: "uses",
        what: "the demo core: what a phone uses of this computer from its start, the camera (`camera`), the microphone \
               (`mic`) or both (`both`)",
    },
    Param {
        name: "sounds",
        what: "the demo core: sounds kept whole the Demo phone made before, offered as it starts in LLE mode (how \
               many, at most 100)",
    },
    Param {
        name: "still",
        what: "the demo core held still for screenshots (`1`): its clock, meters, lights and screen frozen once a phone \
               runs, no caret and no motion, and the page's fonts said loaded",
    },
    Param {
        name: "mock",
        what: "@ngfxe/core's demo page: its mock core",
    },
];

/// The flag `key`.
#[must_use]
pub fn find(key: &str) -> Option<&'static Flag> {
    FLAGS.iter().find(|f| f.key == key)
}

/// A flag's value, as `env.json` and this browser keep it: a boolean, a word or a text, a number.
pub type Given = serde_json::Value;

impl Flag {
    /// Its default (the fail-safe).
    #[must_use]
    pub fn default_value(&self) -> Given {
        match self.value {
            Value::Bool { default } => Given::Bool(default),
            Value::Choice { default, .. } | Value::Text { default } => Given::String(default.to_owned()),
            Value::Int { default, .. } => Given::from(default),
        }
    }

    /// Whether `v` is one of its values.
    #[must_use]
    pub fn accepts(&self, v: &Given) -> bool {
        match (self.value, v) {
            (Value::Bool { .. }, Given::Bool(_)) | (Value::Text { .. }, Given::String(_)) => true,
            (Value::Choice { choices, .. }, Given::String(s)) => choices.contains(&s.as_str()),
            (Value::Int { min, max, .. }, Given::Number(n)) => n.as_i64().is_some_and(|i| (min..=max).contains(&i)),
            _ => false,
        }
    }

    /// Its value as the address spells it (`off`, `rounds`, `4`, a URL; a bare `?measure` is `""`, on), or `None`.
    #[must_use]
    pub fn parse_text(&self, text: &str) -> Option<Given> {
        let v = match self.value {
            Value::Bool { .. } => Given::Bool(match text {
                "" | "on" | "true" | "1" => true,
                "off" | "false" | "0" => false,
                _ => return None,
            }),
            Value::Choice { .. } => Given::String(text.to_owned()),
            Value::Int { .. } => Given::from(text.parse::<i64>().ok()?),
            Value::Text { .. } => Given::String(text.to_owned()),
        };
        self.accepts(&v).then_some(v)
    }
}

/// The host log switch that keeps the firmware trace transport's message-port traffic (ports 0xED and 0xEE) in the
/// browser's log ([`Carrier::Log`]; `debug.trace_ports`, `?trace-ports=on`): its name in `hello`'s `log`, and its
/// address alias.
pub const TRACE_PORTS: &str = "trace-ports";

/// What the flags' values make of the core's host switches (`hello`'s `xlat`, `speed` and `log`): the only way a flag
/// reaches a session, onto its not-state inputs (the log's never reach it).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Switches {
    /// LLE mode's DSP translator: `Some(false)` turns it off; `None`, as the core has it.
    pub xlat: Option<bool>,
    /// The node's speed switches, in the registry's order.
    pub speed: Vec<(String, bool)>,
    /// The host's log switches turned on ([`Carrier::Log`]): never the session's.
    pub log: Vec<String>,
}

/// The host switches `value` (each flag's value, by key; a key it does not name has its default) makes.
#[must_use]
pub fn switches(value: &dyn Fn(&str) -> Option<Given>) -> Switches {
    let mut out = Switches::default();
    for f in FLAGS {
        let v = value(f.key)
            .filter(|v| f.accepts(v))
            .unwrap_or_else(|| f.default_value());
        match (f.carrier, f.switch, &v) {
            (Carrier::Xlat, _, Given::Bool(false)) => out.xlat = Some(false),
            (Carrier::Speed, Some(name), Given::Bool(true)) => out.speed.push((name.to_owned(), true)),
            (Carrier::Log, Some(name), Given::Bool(true)) => out.log.push(name.to_owned()),
            (Carrier::Speed, Some(name), Given::String(s)) if s == "on" || s == "off" => {
                out.speed.push((name.to_owned(), s == "on"));
            }
            _ => {}
        }
    }
    out
}

/// The register's path in the repository (F7: `cargo xtask gen ts` writes it, its check holds it).
pub const REGISTER: &str = "docs/reference/flags.md";

fn cell(s: &str) -> String {
    s.replace('|', "\\|")
}

fn value_words(v: Value) -> String {
    match v {
        Value::Bool { default } => format!("on or off · {}", if default { "on" } else { "off" }),
        Value::Choice { choices, default } => format!("{} · {default}", choices.join(", ")),
        Value::Int { min, max, default } => format!("{min} to {max} · {default}"),
        Value::Text { default } => format!("a text · {}", if default.is_empty() { "none" } else { default }),
    }
}

/// The register (F7): what the registry says, for people.
#[must_use]
pub fn register_markdown() -> String {
    let mut s = String::from(
        "<!-- SPDX-License-Identifier: MPL-2.0 -->\n<!-- @generated by cargo xtask gen ts from \
         ngfxe-app-model's src/flags.rs; do not edit. -->\n\n# The app's feature flags\n\nEvery flag \
         of the emulator's app (its registry: `src/emulator/libs/app/ngfxe-app-model/src/flags.rs`) and every other\n\
         name the app's address may carry, for whoever links to the app or hosts it. A flag changes what the app \
         offers,\nnever what an emulated phone does. The page resolves each flag once when it loads: the address \
         (`?flag.<key>=…`\nor the alias) and this browser's overrides where allowed, then the environment's \
         `env.json`, then the default.\n`cargo xtask check-flags` holds the registry, `deploy/env/*.json` and the code \
         to it.\n\nA flag's kind is Release (it gates an unreleased feature, and expires), Ops (a kill switch \
         or a host strategy,\nreviewed yearly) or Diagnostic (for diagnosis, never set by an environment). It \
         reaches the page alone or the\ncore, through the carrier named; Determinism names the trial that shows an \
         emulated phone runs the same\neither way.\n\n## Flags\n\n| Key | Kind · stage | Values · default | Reach \
         · carrier | Overridden by | Alias | Determinism | What |\n|---|---|---|---|---|---|---|---|\n",
    );
    for f in FLAGS {
        let kind = match (f.kind, f.stage) {
            (Kind::Release, Some(st)) => format!("Release · {st:?}, expires {}", f.expires.unwrap_or("?")),
            (Kind::Ops, _) => format!("Ops · review {}", f.review.unwrap_or("?")),
            _ => format!("{:?}", f.kind),
        };
        let carrier = match (f.carrier, f.switch) {
            (Carrier::Speed, Some(sw)) => format!("speed switch `{sw}`"),
            (c, _) => format!("{c:?}").to_lowercase(),
        };
        let by = match f.overridable {
            Overridable::No => "nobody",
            Overridable::Gated => "local and dev",
            Overridable::Anyone => "anyone",
        };
        s.push_str(&format!(
            "| `{}` | {kind} | {} | {} · {carrier} | {by} | {} | {} | {} |\n",
            f.key,
            cell(&value_words(f.value)),
            format!("{:?}", f.reach).to_lowercase(),
            f.alias.map_or_else(|| String::from("—"), |a| format!("`?{a}=`")),
            f.determinism.map_or_else(|| String::from("—"), |d| format!("`{d}`")),
            cell(f.description),
        ));
    }
    s.push_str("\n## The address's other parameters\n\n| Name | What |\n|---|---|\n");
    for p in PARAMS {
        s.push_str(&format!("| `{}` | {} |\n", p.name, cell(p.what)));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_typed_and_the_address_spells_them() {
        let xlat = find("dsp.xlat").unwrap();
        assert_eq!(xlat.parse_text("off"), Some(Given::Bool(false)));
        assert_eq!(xlat.parse_text(""), Some(Given::Bool(true)), "a bare name is on");
        assert_eq!(xlat.parse_text("maybe"), None);
        let mk = find("dsp.xlat_maker").unwrap();
        assert_eq!(mk.parse_text("rounds"), Some(Given::String("rounds".into())));
        assert_eq!(mk.parse_text("never"), None);
        let n = find("dsp.xlat_makers").unwrap();
        assert_eq!(n.parse_text("4"), Some(Given::from(4)));
        assert_eq!(n.parse_text("0"), None, "below its least");
        assert_eq!(find("images.premade").unwrap().overridable, Overridable::No);
        assert_eq!(find("debug.links").unwrap().overridable, Overridable::Gated);
        assert_eq!(
            xlat.overridable,
            Overridable::Anyone,
            "a diagnosis works where the problem is"
        );
    }

    #[test]
    fn the_switches_are_the_translator_and_the_speed_switches_alone() {
        assert_eq!(switches(&|_| None), Switches::default(), "the defaults switch nothing");
        let s = switches(&|k| match k {
            "dsp.xlat" => Some(Given::Bool(false)),
            "mcu.xlat" => Some(Given::String("off".into())),
            "debug.trace_ports" => Some(Given::Bool(true)),
            "debug.store" => Some(Given::String("memory".into())),
            _ => None,
        });
        assert_eq!(s.xlat, Some(false));
        assert_eq!(s.speed, vec![(String::from("mcu-xlat"), false)]);
        assert_eq!(
            s.log,
            vec![String::from("trace-ports")],
            "the host's log, never the node's"
        );
        let ignored = switches(&|k| (k == "dsp.xlat").then(|| Given::String("off".into())));
        assert_eq!(ignored.xlat, None, "a value of the wrong type is the default");
    }
}
