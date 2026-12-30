// SPDX-License-Identifier: MPL-2.0

//! The TypeScript side of [`crate::protocol`] (feature `ts`; written by `cargo xtask gen ts`):
//!
//! - [`PROTOCOL_TS`]: every type the protocol carries as ts-rs declares it (doc comments as JSDoc), sorted by name,
//!   with the protocol's constants (its version, the shortcuts' names, the web's built-in key bindings);
//! - [`TAP_CASES`]: key edges and the tap rule's verdict on each ([`crate::protocol::verdict`]), which `@ngfxe/core`'s
//!   `keyboard` must reproduce in its tests;
//! - [`OPTIONS_CASES`]: options and their check's verdict ([`PhoneOptions::check`]), which the web app's `checkOptions`
//!   must reproduce in its tests;
//! - [`GLASS_CASES`]: a monochrome display's height at each scale ([`FaceGlass::rows`]), which `@ngfxe/core`'s `glass.ts`
//!   must reproduce in its tests;
//! - [`SMS_CASES`]: texts and the short messages each takes ([`ngfxe_emu_proto::sms::parts`]), and senders and what
//!   each is ([`ngfxe_emu_proto::sms::sender`]), which `@ngfxe/core`'s `sms.ts` must reproduce in its tests.
//!
//! Whatever a page needs of the Rust before the core answers is a constant of [`PROTOCOL_TS`], never a second copy in
//! TypeScript: the options' defaults, the largest scale, the speech codecs' names, the feature flags and the address's
//! other parameters. The flags' register for people, [`FLAGS_REGISTER`], is written from the same registry
//! ([`ngfxe_app_model::flags::register_markdown`]).
//!
//! 64-bit counts are declared `number`: JSON carries them as numbers, exact below 2^53 (years of machine time in
//! steps).

use std::any::TypeId;
use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use ts_rs::{Config, TS, TypeVisitor};

use crate::glass::FaceGlass;
use crate::protocol::{Command, Edge, Event, KeyBindings, KeyVerdict, Keyboard, PhoneCommand, verdict_on};
use ngfxe_app_model::options::{
    BatteryChoice, CameraChoice, LCD_STRENGTH_MAX, LCD_STRENGTH_MIN, LCD_STRENGTH_STEP, MAX_SCALE, PhoneOptions,
    SOUNDS_KEPT_MAX, SOUNDS_KEPT_MIN, SimChoice,
};
use ngfxe_app_model::shortcuts::ShortcutCmd;
use ngfxe_app_model::typing::{ACCENT, KeySigns, Typing};
use ngfxe_emu_proto::options::SpeechCodec;

/// Where [`protocol_ts`] goes, from the repository's root.
pub const PROTOCOL_TS: &str = "src/emulator/libs/app/ngfxe-core/src/generated/protocol.ts";
/// Where [`tap_cases`] goes, from the repository's root.
pub const TAP_CASES: &str = "src/emulator/libs/app/ngfxe-core/src/generated/tap-cases.json";
/// Where [`options_cases`] goes, from the repository's root.
pub const OPTIONS_CASES: &str = "src/emulator/libs/app/ngfxe-core/src/generated/options-cases.json";
/// Where [`glass_cases`] goes, from the repository's root.
pub const GLASS_CASES: &str = "src/emulator/libs/app/ngfxe-core/src/generated/glass-cases.json";
/// Where [`sms_cases`] goes, from the repository's root.
pub const SMS_CASES: &str = "src/emulator/libs/app/ngfxe-core/src/generated/sms-cases.json";
/// Where the feature flags' register goes, from the repository's root (`ngfxe_app_model::flags::register_markdown`).
pub const FLAGS_REGISTER: &str = ngfxe_app_model::flags::REGISTER;

/// [`AudioGap`](crate::protocol::AudioGap)'s kinds by their names in `GAP_KINDS`.
const GAP_KINDS: [(&str, u8); 9] = {
    use crate::protocol::AudioGap;
    [
        ("ran_dry", AudioGap::RAN_DRY),
        ("trim", AudioGap::TRIM),
        ("stalled", AudioGap::STALLED),
        ("model_ran_dry", AudioGap::MODEL_RAN_DRY),
        ("model_trim", AudioGap::MODEL_TRIM),
        ("queue_wait", AudioGap::QUEUE_WAIT),
        ("key_at_once", AudioGap::KEY_AT_ONCE),
        ("model_queue_wait", AudioGap::MODEL_QUEUE_WAIT),
        ("model_key_at_once", AudioGap::MODEL_KEY_AT_ONCE),
    ]
};

/// A counters report's places ([`crate::protocol::sound_ring::report`]) by their names in `WORKLET_COUNTER`.
const WORKLET_COUNTERS: [(&str, usize); 11] = {
    use crate::protocol::sound_ring::report;
    [
        ("rate", report::RATE),
        ("underrun_events", report::UNDERRUN_EVENTS),
        ("underrun_samples", report::UNDERRUN_SAMPLES),
        ("fill", report::FILL),
        ("target", report::TARGET),
        ("steer_ppm", report::STEER_PPM),
        ("overflow", report::OVERFLOW),
        ("received", report::RECEIVED),
        ("flushed", report::FLUSHED),
        ("trims", report::TRIMS),
        ("trimmed", report::TRIMMED),
    ]
};

/// A TypeScript object of numbers, a line a key (`{ a: 1, … }`, the keys as given).
fn object(entries: &[(&str, u64)]) -> String {
    let mut o = String::from("{\n");
    for (k, v) in entries {
        o.push_str(&format!("  {k}: {v},\n"));
    }
    o.push('}');
    o
}

fn config() -> Config {
    Config::new().with_large_int("number")
}

/// Every declaration reachable from the roots, by name.
struct Collect<'a> {
    cfg: &'a Config,
    seen: BTreeSet<TypeId>,
    decls: BTreeMap<String, String>,
}

impl TypeVisitor for Collect<'_> {
    fn visit<T: TS + 'static + ?Sized>(&mut self) {
        if T::output_path().is_none() || !self.seen.insert(TypeId::of::<T>()) {
            return;
        }
        let mut d = T::docs().unwrap_or_default();
        d.push_str("export ");
        d.push_str(&T::decl(self.cfg));
        self.decls.insert(T::ident(self.cfg), d);
        T::visit_dependencies(self);
        T::visit_generics(self);
    }
}

/// The JSON of a value, pretty, as the generated files hold it.
fn pretty<T: Serialize>(v: &T) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}

/// The sound's part of the protocol's file: the ring's rules, the worklet's numbers and the memory it shares.
fn sound(out: &mut String) {
    use crate::protocol::sound_ring::{self, carry, report, share, talk};
    out.push_str(&format!(
        "\n/** The sound's ring before the speakers, every host's rules (`protocol::sound_ring`): its input's rate \
         (Hz), the fill it aims at (ms), a sample of `quiet` (of 32,768) and more is loud, one under it no silence \
         once `soft` of them were other than 0 (16 kHz samples), one above `faint` a sound's beginning after a \
         silence, the silence before a loud sample that makes it an onset (16 kHz samples), no onset this long after a key (ms), what a key leaves \
         queued of a held cushion (ms), the cushion an adaptive queue arms (ms), and the queue's \
         cushion let go once the machine kept up this long (ms), past this much of a silence (16 kHz samples), \
         the fill within these percents of a held cushion's goal while it keeps up; so many run drys in that long \
         and it fell behind; how fast what stays queued after a run dry goes once it isn't needed (parts per \
         million of the sound played); and the fill a sound waits for that ran dry twice within so long (ms). */\nexport const SOUND_RING = {} as const;\n",
        object(&[
            ("rate", u64::from(sound_ring::RATE)),
            ("target_ms", u64::from(sound_ring::TARGET_MS)),
            ("quiet", u64::from(sound_ring::QUIET)),
            ("soft", u64::from(sound_ring::SOFT)),
            ("faint", u64::from(sound_ring::FAINT)),
            ("onset_quiet", sound_ring::ONSET_QUIET),
            ("key_holdoff_ms", sound_ring::KEY_HOLDOFF_US / 1_000),
            ("key_floor_ms", u64::from(sound_ring::KEY_FLOOR_MS)),
            ("adaptive_armed_ms", u64::from(sound_ring::ADAPTIVE_ARMED_MS)),
            ("drain_calm_ms", sound_ring::DRAIN_CALM_US / 1_000),
            ("drain_silence", sound_ring::DRAIN_SILENCE),
            ("steady_low_pct", u64::from(sound_ring::STEADY_BAND_PCT.0)),
            ("steady_high_pct", u64::from(sound_ring::STEADY_BAND_PCT.1)),
            ("behind_dries", sound_ring::BEHIND_DRIES as u64),
            ("cover_ease_ppm", u64::from(sound_ring::COVER_EASE_PPM)),
            ("again_ms", u64::from(sound_ring::AGAIN_MS)),
            ("again_within_ms", sound_ring::AGAIN_WITHIN_US / 1_000),
        ])
    ));
    out.push_str(&format!(
        "\n/** A connected call's rules in the ring (`sound_ring::talk`): the least and the most queued of the talk, how \
         much of what the machine fell behind before the call counts, and how far past the queue chosen the talk is \
         dropped (ms); the quiet played before the ring waits or skips in it, the same after a key until its tone, how \
         long that is waited for, and how many samples but zeros without a loud one make the talk itself low (16 kHz \
         samples); how far the machine fell behind from one quiet to the next, or within a stretch this long (ms), \
         counts for turns this long (ms), the one that runs and this many before it. */\nexport const CALL_RING = {} as \
         const;\n",
        object(&[
            ("least_ms", u64::from(talk::LEAST_MS)),
            ("most_ms", u64::from(talk::MOST_MS)),
            ("before_ms", u64::from(talk::BEFORE_MS)),
            ("late_ms", u64::from(talk::LATE_MS)),
            ("still", talk::STILL),
            ("before_tone", talk::BEFORE_TONE),
            ("tone_within", talk::TONE_WITHIN),
            ("low", talk::LOW),
            ("stretch_ms", talk::STRETCH_US / 1_000),
            ("turn_ms", talk::TURN_US / 1_000),
            ("turns", talk::TURNS as u64),
        ])
    ));
    let queues: Vec<String> = sound_ring::QUEUES_MS.iter().map(u32::to_string).collect();
    out.push_str(&format!(
        "\n/** The sound's queues offered, milliseconds (`sound_ring::QUEUES_MS`): off, then the lengths. */\nexport \
         const AUDIO_QUEUES = [{}] as const;\n",
        queues.join(", ")
    ));
    out.push_str(&format!(
        "\n/** An `AudioGap`'s kinds (`AudioGap::RAN_DRY` …): the host's output's, the driver's model of the ring's, \
         and, no gap, the sound's queue at work. */\nexport const GAP_KINDS = {} as const;\n",
        object(&GAP_KINDS.map(|(name, kind)| (name, u64::from(kind))))
    ));
    out.push_str(&format!(
        "\n/** The audio worklet's reports on its port, by their first number (`sound_ring::report`), and a counters \
         report's length. */\nexport const WORKLET_REPORT = {} as const;\n\n/** A counters report's numbers, by \
         their places (`sound_ring::report`). */\nexport const WORKLET_COUNTER = {} as const;\n",
        object(&[
            ("counters", u64::from(report::COUNTERS)),
            ("gaps", u64::from(report::GAPS)),
            ("counters_len", report::LEN as u64),
        ]),
        object(&WORKLET_COUNTERS.map(|(name, place)| (name, place as u64)))
    ));
    out.push_str(&format!(
        "\n/** The numbers a worklet put in place of another is given first, by their places (`sound_ring::carry`): \
         where the ring it goes on from stands. */\nexport const WORKLET_CARRY = {} as const;\n",
        object(&[
            ("goal", carry::GOAL as u64),
            ("since_loud", carry::SINCE_LOUD as u64),
            ("calm", carry::CALM as u64),
            ("adaptive", carry::ADAPTIVE as u64),
            ("rested", carry::RESTED as u64),
        ])
    ));
    out.push_str(&format!(
        "\n/** The sound's shared memory (`sound_ring::share`): its size, its slots and its words' places. */\nexport \
         const WORKLET_SHARE = {} as const;\n",
        object(&[
            ("len", share::LEN as u64),
            ("head", share::HEAD as u64),
            ("slots", u64::from(share::SLOTS)),
            ("slot", share::SLOT as u64),
            ("slot_head", share::SLOT_HEAD as u64),
            ("written", u64::from(share::WRITTEN)),
            ("read", u64::from(share::READ)),
            ("ready", u64::from(share::READY)),
        ])
    ));
}

/// The file [`PROTOCOL_TS`] names.
#[must_use]
pub fn protocol_ts() -> String {
    let cfg = config();
    let mut c = Collect {
        cfg: &cfg,
        seen: BTreeSet::new(),
        decls: BTreeMap::new(),
    };
    c.visit::<Command>();
    c.visit::<Event>();
    c.visit::<PhoneCommand>();
    c.visit::<KeyVerdict>();
    // a drive's list, which comes as a file's bytes
    c.visit::<crate::protocol::DriveList>();
    // what the web core's handle and its worker script tell each other beside the protocol
    c.visit::<crate::protocol::PcPhone>();
    c.visit::<crate::protocol::SoundAsk>();
    c.visit::<ngfxe_app_model::config::Item>();
    // the app's environment file, which the page reads before its core starts
    c.visit::<ngfxe_app_model::env::EnvFile>();
    // the app's feature flags, which the page resolves before its core starts
    c.visit::<ngfxe_app_model::flags::Flag>();
    c.visit::<ngfxe_app_model::flags::Param>();
    c.visit::<ngfxe_app_model::flags::Host>();
    let mut out = String::from(
        "// SPDX-License-Identifier: MPL-2.0\n\
         // @generated by cargo xtask gen ts from ngfxe-app-proto (src/protocol.rs and the types it carries); do not edit.\n\
         // The web core's protocol.\n\n",
    );
    out.push_str(&format!(
        "/** The protocol's version: the page's client and the core must agree on it. */\nexport const PROTOCOL = {};\n\n",
        crate::protocol::PROTOCOL
    ));
    let names: Vec<String> = ShortcutCmd::ALL.iter().map(|c| format!("\"{}\"", c.name())).collect();
    out.push_str(&format!(
        "/** The window's shortcuts by name (`[shortcuts.web]`'s spelling), in the order of record. */\nexport const \
         SHORTCUT_NAMES = [{}] as const;\n\n/** A window shortcut's name. */\nexport type ShortcutName = (typeof \
         SHORTCUT_NAMES)[number];\n\n",
        names.join(", ")
    ));
    out.push_str(&format!(
        "/** The schema of the app's environment file (`env.json`) this build reads: `ngfxe_app_model::env::SCHEMA`. \
         */\nexport const ENV_SCHEMA = \"{}\";\n\n",
        ngfxe_app_model::env::SCHEMA
    ));
    out.push_str(
        "/** The modifier bits of a key: Shift 1, Ctrl 2, Alt 4, Meta 8; in a key map's line on a Mac also Option 16. */\n\
         export const \
         MODS = { shift: 1, ctrl: 2, alt: 4, meta: 8, option: 16 } as const;\n\n",
    );
    let codes: Vec<String> = ngfxe_app_model::keycode::W3C_NAMES
        .iter()
        .map(|c| format!("\"{c}\""))
        .collect();
    out.push_str(&format!(
        "/** The keys the key map's vocabulary names (`KeyboardEvent.code`'s W3C values; `ngfxe_app_model::keycode`): \
         any other is left to the browser. */\nexport const KEY_CODES: readonly string[] = [\n  {},\n];\n\n",
        codes.join(",\n  ")
    ));
    for decl in c.decls.values() {
        out.push_str(decl);
        out.push_str("\n\n");
    }
    out.push_str(&format!(
        "/** The web's built-in key bindings (keymap.ini with its web sections), not macOS: what the core sends before \
         a stored map is read, and the mock's. */\nexport const WEB_DEFAULT_KEYS: KeyBindings = {};\n\n",
        pretty(&KeyBindings::web_default(false))
    ));
    out.push_str(&format!(
        "/** What the web core's host can do (`Capability::WEB`): what its `ready` announces, and the mock's. */\nexport \
         const WEB_CAPABILITIES: readonly Capability[] = {};\n",
        pretty(&crate::protocol::Capability::WEB)
    ));
    out.push_str(&format!(
        "\n/** What the desktop's host can do (`Capability::DESKTOP`): what its native core's `ready` announces. */\nexport \
         const DESKTOP_CAPABILITIES: readonly Capability[] = {};\n",
        pretty(&crate::protocol::Capability::DESKTOP)
    ));
    {
        use crate::protocol::envelope::desktop::{BLOB_HEADER, BLOB_TAG, FRAME_HEADER, FRAME_TAG};
        out.push_str(&format!(
            "\n/** The desktop's binary messages beside its envelopes (`protocol::envelope::desktop`): a frame message's \
             first byte and its header's length, then a blob message's (the JSON's length is its header's last four \
             bytes). */\nexport const FRAME_TAG = 0x{FRAME_TAG:02x};\nexport const FRAME_HEADER = {FRAME_HEADER};\nexport \
             const BLOB_TAG = 0x{BLOB_TAG:02x};\nexport const BLOB_HEADER = {BLOB_HEADER};\n"
        ));
    }
    out.push_str(&format!(
        "\n/** The first request id of the worker's own layers (`protocol::envelope::LAYER_REQS`): a page's ids, the \
         envelope's `req`, are below it. */\nexport const LAYER_REQS = {};\n",
        crate::protocol::envelope::LAYER_REQS
    ));
    sound(&mut out);
    {
        use ngfxe_app_model::content::{FIRMWARE_EXTS, KINDS, offered};
        let all: Vec<&str> = KINDS.iter().map(|k| k.ext).collect();
        let picked: Vec<&str> = offered().collect();
        out.push_str(&format!(
            "\n/** The content kinds' names (`ngfxe_app_model::content::KINDS`: `ngfxe_content::sniff`'s kinds): what a \
             drop is routed by on both hosts. */\nexport const CONTENT_EXTS: readonly string[] = {};\n\n/** The content \
             kinds *Install content…*'s picker offers: all of them (a build that does not take one says so). */\nexport const \
             CONTENT_OFFERED: readonly string[] = {};\n\n/** The names the list of phones takes whatever their bytes \
             (`ngfxe_app_model::content::FIRMWARE_EXTS`). */\nexport const FIRMWARE_EXTS: readonly string[] = {};\n",
            pretty(&all),
            pretty(&picked),
            pretty(&FIRMWARE_EXTS)
        ));
    }
    {
        use crate::protocol::DspMode;
        let words: serde_json::Map<String, serde_json::Value> = [DspMode::Hle, DspMode::Lle]
            .into_iter()
            .map(|d| {
                let name = serde_json::to_value(d).ok().and_then(|v| v.as_str().map(str::to_owned));
                (name.unwrap_or_default(), d.running().into())
            })
            .collect();
        out.push_str(&format!(
            "\n/** How the page names the DSP that runs in each mode, the core's words (`DspMode::running`): null for the \
             stand-in. */\nexport const DSP_RUNNING: Record<DspMode, string | null> = {};\n",
            pretty(&words)
        ));
    }
    out.push_str(&format!(
        "\n/** A phone's configuration and its three kinds (`ngfxe_app_model::config::ITEMS`): every option \
         the app shows, Live, On restart or Fixed, as the session's API decides it. */\nexport const CONFIG_ITEMS: \
         readonly ConfigItem[] = {};\n",
        pretty(&ngfxe_app_model::config::ITEMS)
    ));
    let keys: Vec<String> = ngfxe_app_model::flags::FLAGS
        .iter()
        .map(|f| format!("\"{}\"", f.key))
        .collect();
    out.push_str(&format!(
        "\n/** The app's feature flags (`ngfxe_app_model::flags::FLAGS`): each decides what the app \
         offers, never what a phone does; the page resolves them once, before its core starts. */\nexport const FLAGS: \
         readonly Flag[] = {};\n\n/** A flag's key. */\nexport type FlagKey = {};\n\n/** The address's other \
         parameters (`ngfxe_app_model::flags::PARAMS`): every name the address may carry is a flag's alias, \
         `flag.<key>`, or one of these. */\nexport const PARAMS: readonly AddressParam[] = {};\n\n/** A flag's override \
         in the address: `?flag.<key>=<value>`. */\nexport const FLAG_PREFIX = \"{}\";\n\n/** Where this browser \
         keeps its flags' overrides (`localStorage`). */\nexport const FLAGS_STORED = \"{}\";\n",
        pretty(&ngfxe_app_model::flags::FLAGS),
        keys.join(" | "),
        pretty(&ngfxe_app_model::flags::PARAMS),
        ngfxe_app_model::flags::ADDRESS_PREFIX,
        ngfxe_app_model::flags::STORED_KEY,
    ));
    out.push_str(&format!(
        "\n/** A phone's options before anyone chose (`PhoneOptions::default`): what a page shows until the core's \
         library has come, and what the mocks start from. */\nexport const DEFAULT_OPTIONS: PhoneOptions = {};\n",
        pretty(&PhoneOptions::default())
    ));
    out.push_str(&format!(
        "\n/** The largest scale of the screen and of a screenshot, screen pixels per phone pixel \
         (`ngfxe_app_model::options::MAX_SCALE`). */\nexport const MAX_SCALE = {MAX_SCALE};\n"
    ));
    out.push_str(&format!(
        "\n/** The fewest and the most sounds kept whole a phone keeps, its options' `sounds_kept` \
         (`ngfxe_app_model::options::SOUNDS_KEPT_MIN`, `SOUNDS_KEPT_MAX`). */\nexport const SOUNDS_KEPT_MIN = \
         {SOUNDS_KEPT_MIN};\nexport const SOUNDS_KEPT_MAX = {SOUNDS_KEPT_MAX};\n"
    ));
    out.push_str(&format!(
        "\n/** *Realistic LCD*'s strength, its options' `lcd_strength`: the least, the most and the steps between, percent \
         of the display's own (`ngfxe_app_model::options::LCD_STRENGTH_MIN`, `LCD_STRENGTH_MAX`, `LCD_STRENGTH_STEP`). \
         */\nexport const LCD_STRENGTH_MIN = {LCD_STRENGTH_MIN};\nexport const LCD_STRENGTH_MAX = \
         {LCD_STRENGTH_MAX};\nexport const LCD_STRENGTH_STEP = {LCD_STRENGTH_STEP};\n"
    ));
    out.push_str(&format!(
        "\n/** Whether a phone keeps its captured sounds where its options do not say (`keep_sounds` unset): in a \
         browser, and in the desktop app (`ngfxe_app_model::options::KEEP_SOUNDS_WEB`, `KEEP_SOUNDS_DESKTOP`). \
         */\nexport const KEEP_SOUNDS_WEB = {};\nexport const KEEP_SOUNDS_DESKTOP = {};\n",
        ngfxe_app_model::options::KEEP_SOUNDS_WEB,
        ngfxe_app_model::options::KEEP_SOUNDS_DESKTOP
    ));
    out.push_str(&format!(
        "\n/** The Pop-Port's line with nothing on it, as a phone's options keep it \
         (`ngfxe_app_model::options::POP_PORT_LINE`). */\nexport const POP_PORT_LINE = {};\n",
        serde_json::Value::from(ngfxe_app_model::options::POP_PORT_LINE)
    ));
    {
        use ngfxe_app_model::{mail, mms, ota, sync};
        out.push_str(&format!(
            "\n/** A Java app over the air: a descriptor's and an archive's octets at most, the operator's server's \
             (`ngfxe_app_model::ota::JAD_MAX`, `JAR_MAX`). */\nexport const OTA_JAD_MAX = {};\nexport const \
             OTA_JAR_MAX = {};\n",
            ota::JAD_MAX,
            ota::JAR_MAX,
        ));
        out.push_str(&format!(
            "\n/** Where an offered app appears, said before it is offered: with the way the phone's menus name to the \
             operator's home page (the face's `browser_home`) put for `{{home}}` (`ota::APPEARS_AT`), or where that is \
             not known (`ota::APPEARS`). */\nexport const OTA_APPEARS_AT = {};\nexport const OTA_APPEARS = {};\n",
            serde_json::Value::from(ota::APPEARS_AT),
            serde_json::Value::from(ota::APPEARS)
        ));
        out.push_str(&format!(
            "\n/** A multimedia message to the phone: who it is from unless the person says \
             (`ngfxe_app_model::mms::DEFAULT_FROM`), and its files' octets at most, a picture's or all together \
             (`mms::PICTURE_MAX`). */\nexport \
             const MMS_DEFAULT_FROM = {};\nexport const MMS_PICTURE_MAX = {};\n",
            serde_json::Value::from(mms::DEFAULT_FROM),
            mms::PICTURE_MAX
        ));
        out.push_str(&format!(
            "\n/** A mail to the phone: who it is from unless the person says (`ngfxe_app_model::mail::DEFAULT_FROM`), and \
             its files' octets at most, together (`mail::FILES_MAX`). */\nexport const MAIL_DEFAULT_FROM = {};\nexport \
             const MAIL_FILES_MAX = {};\n",
            serde_json::Value::from(mail::DEFAULT_FROM),
            mail::FILES_MAX
        ));
        out.push_str(&format!(
            "\n/** The phone's mailbox at the operator, as a person types it into a phone that takes no settings for it: \
             the phone's address, the server it sends by and fetches from, the user name and a password \
             (`mail::ADDRESS`, `SERVER`, `USER`). */\nexport const MAIL_ACCOUNT = {{ address: {}, server: {}, user: {}, \
             password: {} }} as const;\n",
            serde_json::Value::from(mail::ADDRESS),
            serde_json::Value::from(mail::SERVER),
            serde_json::Value::from(mail::USER),
            serde_json::Value::from(mail::USER)
        ));
        out.push_str(&format!(
            "\n/** The octets of the contact and calendar files given to the Sync service at once, at most \
             (`ngfxe_app_model::sync::FILES_MAX`). */\nexport const SYNC_FILES_MAX = {};\n",
            sync::FILES_MAX
        ));
    }
    {
        use ngfxe_emu_proto::sms::{Alphabet, GSM7, GSM7_MORE, NAME_MAX, NUMBER_MAX, PARTS_MAX};
        let more: String = GSM7_MORE.iter().map(|&(_, c)| c).collect();
        let room = |a: Alphabet| format!("[{}, {}]", a.alone(), a.part());
        out.push_str(&format!(
            "\n/** A text to the phone (`ngfxe_net_vocab::sms`): the alphabet it goes in where it can, a place a \
             character (the escape, U+001B, is none); the characters that take two places of it; the places in a message \
             that is a text's only one and in one of several, in that alphabet and in UCS-2; the most messages a text \
             goes in; the most digits of the number and characters of the name it comes from. */\nexport const SMS_GSM7 = \
             {};\nexport const SMS_GSM7_MORE = {};\nexport const SMS_ROOM = {{ gsm7: {}, ucs2: {} }} as const;\nexport \
             const SMS_PARTS_MAX = {PARTS_MAX};\nexport const SMS_NUMBER_MAX = {NUMBER_MAX};\nexport const SMS_NAME_MAX = \
             {NAME_MAX};\n",
            serde_json::Value::from(GSM7),
            serde_json::Value::from(more),
            room(Alphabet::Gsm7),
            room(Alphabet::Ucs2),
        ));
    }
    out.push_str(&format!(
        "\n/** The most bytes of UTF-8 a service message's address and text take together (`ngfxe_net_vocab::push`). \
         */\nexport const SERVICE_MAX = {};\n",
        ngfxe_emu_proto::push::SERVICE_MAX
    ));
    out.push_str(&texts_ts());
    // the default first, then the rest in their order
    let codecs: Vec<String> = std::iter::once(SpeechCodec::default())
        .chain(SpeechCodec::ALL.into_iter().filter(|c| *c != SpeechCodec::default()))
        .map(|c| format!("\"{}\"", c.name()))
        .collect();
    out.push_str(&format!(
        "\n/** The speech codecs the network can assign a call, by their names in `PhoneOptions.codec` (`--net \
         codec=`'s; `SpeechCodec::ALL`): the first is the default, which an empty `codec` means too. */\nexport const \
         SPEECH_CODECS = [{}] as const;\n",
        codecs.join(", ")
    ));
    tidy(&out)
}

/// What the page knows of a cell broadcast and of the special texts.
fn texts_ts() -> String {
    use ngfxe_emu_proto::broadcast::{PAGES_MAX, TOPIC_MAX, page_room};
    use ngfxe_emu_proto::smart::{LOGO, PICTURE, PICTURE_TEXT_MAX, Smart};
    use ngfxe_emu_proto::sms::Alphabet;
    let kinds: Vec<String> = Smart::ALL.iter().map(|k| format!("\"{}\"", k.name())).collect();
    let broadcast = format!(
        "\n/** A cell broadcast (`ngfxe_net_vocab::broadcast`): the highest topic, the most pages a text goes in, and \
         the places in a page, in the network's alphabet and in UCS-2. */\nexport const BROADCAST_TOPIC_MAX = \
         {TOPIC_MAX};\nexport const BROADCAST_PAGES_MAX = {PAGES_MAX};\nexport const BROADCAST_ROOM = {{ gsm7: {}, \
         ucs2: {} }} as const;\n",
        page_room(Alphabet::Gsm7, ""),
        page_room(Alphabet::Ucs2, ""),
    );
    let special = format!(
        "\n/** What a special text is (`ngfxe_net_vocab::smart`). */\nexport type SmartKind = {};\n\n/** The dots of a \
         logo and of a picture message, across and down, and the most characters under the picture. */\nexport const \
         LOGO_DOTS = [{}, {}] as const;\nexport const PICTURE_DOTS = [{}, {}] as const;\nexport const \
         PICTURE_TEXT_MAX = {PICTURE_TEXT_MAX};\n",
        kinds.join(" | "),
        LOGO.0,
        LOGO.1,
        PICTURE.0,
        PICTURE.1,
    );
    broadcast + &special
}

/// `out` without the space ts-rs leaves at the end of a line before each field's docs.
fn tidy(out: &str) -> String {
    let mut tidy = String::with_capacity(out.len());
    for line in out.lines() {
        tidy.push_str(line.trim_end());
        tidy.push('\n');
    }
    tidy
}

#[derive(Serialize)]
struct Step {
    code: &'static str,
    down: bool,
    repeat: bool,
    text_focus: bool,
    /// The character it types, on the file's `keyboard`.
    #[serde(skip_serializing_if = "Option::is_none")]
    typed: Option<char>,
    expect: KeyVerdict,
}

#[derive(Serialize)]
struct Case {
    name: &'static str,
    macos: bool,
    phone: bool,
    /// The phone has a keyboard, and a person reaches it.
    keyboard: bool,
    steps: Vec<Step>,
}

/// The keyboard of the cases that type characters: a few keys, one of each kind that the rule tells apart.
#[derive(Serialize)]
struct SmallKeyboard {
    names: Vec<&'static str>,
    typing: Typing,
}

impl SmallKeyboard {
    fn new() -> SmallKeyboard {
        let keys = [
            ("kb-a", 'a', Some('A'), "áä", "ÁÄ"),
            ("kb-q", 'q', Some('Q'), "", ""),
            ("kb-y", 'y', Some('Y'), "", ""),
            ("kb-z", 'z', Some('Z'), "", ""),
            ("kb-2", '2', Some('@'), "", ""),
            ("kb-4", '4', Some('$'), "€", ""),
            ("kb-7", '7', Some('&'), "", ""),
            ("kb-slash", '/', Some('?'), "", ""),
            ("kb-quote", '\'', Some('"'), "", ""),
            ("kb-space", ' ', None, "", ""),
        ];
        type Row = (&'static str, char, Option<char>, &'static str, &'static str);
        let signs = |(key, &(_, alone, shift, third, both)): (usize, &Row)| KeySigns {
            key,
            alone,
            shift,
            third: third.to_owned(),
            both: both.to_owned(),
        };
        let others = ["kb-lshift", "kb-func", "kb-ctrl", "kb-esc"];
        SmallKeyboard {
            names: keys.iter().map(|k| k.0).chain(others).collect(),
            typing: Typing {
                shift: vec![keys.len()],
                third: keys.len() + 1,
                third_apart_ms: 0,
                ctrl: Some(keys.len() + 2),
                programs: Vec::new(),
                keys: keys.iter().enumerate().map(signs).collect(),
            },
        }
    }
}

#[derive(Serialize)]
struct Cases {
    note: &'static str,
    bindings: BTreeMap<&'static str, KeyBindings>,
    keyboard: SmallKeyboard,
    cases: Vec<Case>,
}

/// An edge: code, down, repeat, a text field has the keyboard.
type Plain = (&'static str, bool, bool, bool);
/// A case: its name, macOS, a phone shows, the edges.
type Plan = (&'static str, bool, bool, Vec<Plain>);
/// A case: its name, macOS, a text field has the keyboard, the edges: code, down, the character.
type Characters = (&'static str, bool, bool, Vec<(&'static str, bool, Option<char>)>);

/// Keys by their place alone.
fn by_place() -> Vec<Plan> {
    vec![
        (
            "a phone key: NumpadMultiply presses *, kept from the browser",
            false,
            true,
            vec![
                ("NumpadMultiply", true, false, false),
                ("NumpadMultiply", false, false, false),
            ],
        ),
        (
            "an OS repeat travels with its flag (the translator drops it)",
            false,
            true,
            vec![
                ("Digit5", true, false, false),
                ("Digit5", true, true, false),
                ("Digit5", false, false, false),
            ],
        ),
        (
            "a shortcut first (Ctrl+S saves); Control's key-up lets every key go",
            false,
            true,
            vec![
                ("ControlLeft", true, false, false),
                ("KeyS", true, false, false),
                ("KeyS", false, false, false),
                ("ControlLeft", false, false, false),
            ],
        ),
        (
            "the web's pause is Alt+Shift+P ([shortcuts.web]); its repeat is no second shortcut",
            false,
            true,
            vec![
                ("AltLeft", true, false, false),
                ("ShiftLeft", true, false, false),
                ("KeyP", true, false, false),
                ("KeyP", true, true, false),
                ("KeyP", false, false, false),
                ("ShiftLeft", false, false, false),
                ("AltLeft", false, false, false),
            ],
        ),
        (
            "a text field has the keyboard: a press is not the phone's, its release is",
            false,
            true,
            vec![("Digit5", true, false, true), ("Digit5", false, false, true)],
        ),
        (
            "a control has the keyboard: a bound key's press is the control's, and so is its release, which the phone \
             holds no press for (a page sends every key-up as the phone's; Space activates a focused button on its \
             key-up)",
            false,
            true,
            vec![("Digit5", true, false, true), ("Digit5", false, false, false)],
        ),
        (
            "Space presses select while the phone has the keyboard, its press and release kept from the browser",
            false,
            true,
            vec![("Space", true, false, false), ("Space", false, false, false)],
        ),
        (
            "a control has the keyboard: Space's press and release are the control's (a focused button acts on its \
             key-up)",
            false,
            true,
            vec![("Space", true, false, true), ("Space", false, false, false)],
        ),
        (
            "no phone shows: keys go nowhere, shortcuts still work",
            false,
            false,
            vec![
                ("Digit5", true, false, false),
                ("Digit5", false, false, false),
                ("ControlLeft", true, false, false),
                ("KeyS", true, false, false),
                ("KeyS", false, false, false),
                ("ControlLeft", false, false, false),
            ],
        ),
        (
            "Shift alone takes the key's own line",
            false,
            true,
            vec![
                ("ShiftRight", true, false, false),
                ("Digit5", true, false, false),
                ("Digit5", false, false, false),
                ("ShiftRight", false, false, false),
            ],
        ),
        (
            "keys the browser keeps and keys no one knows are left to the browser",
            false,
            true,
            vec![
                ("Escape", true, false, false),
                ("Escape", false, false, false),
                ("F12", true, false, false),
                ("F12", false, false, false),
                ("Fly", true, false, false),
                ("Unidentified", true, false, false),
            ],
        ),
        (
            "macOS: a shortcut's Ctrl is the Command key; Control+S is the key map's",
            true,
            true,
            vec![
                ("MetaLeft", true, false, false),
                ("KeyS", true, false, false),
                ("KeyS", false, false, false),
                ("MetaLeft", false, false, false),
                ("ControlLeft", true, false, false),
                ("KeyS", true, false, false),
                ("KeyS", false, false, false),
                ("ControlLeft", false, false, false),
            ],
        ),
    ]
}

/// The same on a phone with a keyboard, its lid open.
fn by_place_on_a_keyboard() -> Vec<Plan> {
    vec![
        (
            "a phone's own Shift, Ctrl and Chr keys are held as keys, and change no other key's line",
            false,
            true,
            vec![
                ("ShiftLeft", true, false, false),
                ("KeyA", true, false, false),
                ("KeyA", false, false, false),
                ("ShiftLeft", false, false, false),
                ("ControlLeft", true, false, false),
                ("KeyC", true, false, false),
                ("KeyC", false, false, false),
                ("ControlLeft", false, false, false),
                ("AltRight", true, false, false),
                ("Digit1", true, false, false),
                ("Digit1", false, false, false),
                ("AltRight", false, false, false),
            ],
        ),
        (
            "the left Alt is no key of the phone's: with it a digit opens a program",
            false,
            true,
            vec![
                ("AltLeft", true, false, false),
                ("Digit1", true, false, false),
                ("Digit1", false, false, false),
                ("AltLeft", false, false, false),
            ],
        ),
        (
            "Ctrl with a key the phone has is the phone's, not the window's; with one it lacks, the window's still",
            false,
            true,
            vec![
                ("ControlLeft", true, false, false),
                ("KeyS", true, false, false),
                ("KeyS", false, false, false),
                ("Minus", true, false, false),
                ("Minus", false, false, false),
                ("ControlLeft", false, false, false),
            ],
        ),
        (
            "the keys that only a computer has are what the phone does with several of its own: Home, Delete",
            false,
            true,
            vec![
                ("Home", true, false, false),
                ("Home", false, false, false),
                ("ShiftLeft", true, false, false),
                ("Home", true, false, false),
                ("Home", false, false, false),
                ("ShiftLeft", false, false, false),
                ("Delete", true, false, false),
                ("Delete", false, false, false),
            ],
        ),
        (
            "with a letter Chr and Shift are the phone's, and the other Alt and Shift nobody's",
            false,
            true,
            vec![
                ("AltRight", true, false, false),
                ("ShiftLeft", true, false, false),
                ("KeyP", true, false, false),
                ("KeyP", false, false, false),
                ("AltRight", false, false, false),
                ("AltLeft", true, false, false),
                ("KeyP", true, false, false),
                ("KeyP", false, false, false),
                ("AltLeft", false, false, false),
                ("ShiftLeft", false, false, false),
            ],
        ),
        (
            "a control has the keyboard: Ctrl with a key is the window's shortcut",
            false,
            true,
            vec![
                ("ControlLeft", true, false, true),
                ("KeyS", true, false, true),
                ("KeyS", false, false, false),
                ("ControlLeft", false, false, false),
            ],
        ),
        (
            "Alt and Shift change the computer's layout: a letter or a figure right after is no shortcut of the window's",
            false,
            true,
            vec![
                ("AltLeft", true, false, false),
                ("ShiftLeft", true, false, false),
                ("KeyP", true, false, false),
                ("KeyP", false, false, false),
                ("ShiftLeft", false, false, false),
                ("AltLeft", false, false, false),
            ],
        ),
        (
            "nor is it the phone's line for Alt with that key, in either order of the two; the joystick stays",
            false,
            true,
            vec![
                ("AltLeft", true, false, false),
                ("ShiftLeft", true, false, false),
                ("KeyC", true, false, false),
                ("KeyC", false, false, false),
                ("KeyM", true, false, false),
                ("KeyM", false, false, false),
                ("Digit2", true, false, false),
                ("Digit2", false, false, false),
                ("ShiftLeft", false, false, false),
                ("AltLeft", false, false, false),
                ("ShiftLeft", true, false, false),
                ("AltLeft", true, false, false),
                ("KeyC", true, false, false),
                ("KeyC", false, false, false),
                ("KeyM", true, false, false),
                ("KeyM", false, false, false),
                ("Digit2", true, false, false),
                ("Digit2", false, false, false),
                ("ArrowLeft", true, false, false),
                ("ArrowLeft", false, false, false),
                ("AltLeft", false, false, false),
                ("ShiftLeft", false, false, false),
                ("AltLeft", true, false, false),
                ("KeyC", true, false, false),
                ("KeyC", false, false, false),
                ("AltLeft", false, false, false),
            ],
        ),
        (
            "with the left Alt the arrows move the joystick, Enter presses it and M is the Menu key",
            false,
            true,
            vec![
                ("AltLeft", true, false, false),
                ("ArrowLeft", true, false, false),
                ("ArrowLeft", false, false, false),
                ("Enter", true, false, false),
                ("Enter", false, false, false),
                ("KeyM", true, false, false),
                ("KeyM", false, false, false),
                ("AltLeft", false, false, false),
            ],
        ),
        (
            "macOS: the Command key is the window's, and Control the phone's",
            true,
            true,
            vec![
                ("MetaLeft", true, false, false),
                ("KeyS", true, false, false),
                ("KeyS", false, false, false),
                ("MetaLeft", false, false, false),
                ("ControlLeft", true, false, false),
                ("KeyS", true, false, false),
                ("KeyS", false, false, false),
                ("ControlLeft", false, false, false),
            ],
        ),
    ]
}

/// The same on a Mac.
fn by_place_on_a_macs_keyboard() -> Vec<Plan> {
    vec![
        (
            "macOS: Control and Option held together are the map's Alt, in either order, and the phone's Ctrl is let \
             go of for them",
            true,
            true,
            vec![
                ("ControlLeft", true, false, false),
                ("AltLeft", true, false, false),
                ("Digit1", true, false, false),
                ("Digit1", false, false, false),
                ("AltLeft", false, false, false),
                ("ControlLeft", false, false, false),
                ("AltLeft", true, false, false),
                ("ControlLeft", true, false, false),
                ("ArrowLeft", true, false, false),
                ("ArrowLeft", false, false, false),
                ("ControlLeft", false, false, false),
                ("AltLeft", false, false, false),
            ],
        ),
        (
            "macOS: Command with an arrow goes to an end, let go of as it is pressed; Option with one to a word",
            true,
            true,
            vec![
                ("MetaLeft", true, false, false),
                ("ArrowLeft", true, false, false),
                ("ArrowLeft", true, true, false),
                ("ArrowLeft", false, false, false),
                ("MetaLeft", false, false, false),
                ("AltLeft", true, false, false),
                ("ArrowRight", true, false, false),
                ("ArrowRight", false, false, false),
                ("AltLeft", false, false, false),
            ],
        ),
    ]
}

/// On such a phone, by the characters that the computer's keys type.
fn by_character_on_a_keyboard() -> Vec<Characters> {
    vec![
        (
            "a character is the phone's wherever the computer's layout has it (German: z, /, the euro, ä and Ä)",
            false,
            false,
            vec![
                ("Quote", true, Some('ä')),
                ("Quote", false, None),
                ("ShiftLeft", true, None),
                ("Quote", true, Some('Ä')),
                ("Quote", false, None),
                ("ShiftLeft", false, None),
                ("KeyY", true, Some('z')),
                ("KeyY", false, None),
                ("ShiftLeft", true, None),
                ("Digit7", true, Some('/')),
                ("Digit7", false, None),
                ("ShiftLeft", false, None),
                ("AltRight", true, None),
                ("KeyE", true, Some('€')),
                ("KeyE", false, None),
                ("AltRight", false, None),
            ],
        ),
        (
            "a letter of another alphabet types what the phone's key at its place does, and what is said",
            false,
            false,
            vec![
                ("KeyQ", true, Some('й')),
                ("KeyQ", false, None),
                ("Quote", true, Some('є')),
                ("Quote", false, None),
                ("ShiftRight", true, None),
                ("KeyQ", true, Some('Й')),
                ("KeyQ", false, None),
                ("Quote", true, Some('Є')),
                ("Quote", false, None),
                ("ShiftRight", false, None),
            ],
        ),
        (
            "a sign that the phone lacks types nothing, and is said",
            false,
            false,
            vec![
                ("KeyA", true, Some('å')),
                ("KeyA", false, None),
                ("Digit4", true, Some('£')),
                ("Digit4", false, None),
                ("Slash", true, Some('ß')),
                ("Slash", false, None),
                ("Slash", true, Some('µ')),
                ("Slash", false, None),
                ("Backquote", true, Some('`')),
                ("Backquote", false, None),
            ],
        ),
        (
            "with the right Alt a sign that the phone lacks is the phone's own there: its third sign, with Shift too \
             the one over a figure; nothing, and said, where it has none",
            false,
            false,
            vec![
                ("AltRight", true, None),
                ("KeyA", true, Some('ф')),
                ("KeyA", false, None),
                ("Digit4", true, Some('¥')),
                ("Digit4", false, None),
                ("KeyQ", true, Some('ą')),
                ("KeyQ", false, None),
                ("Space", true, Some(' ')),
                ("Space", false, None),
                ("ShiftLeft", true, None),
                ("KeyA", true, Some('Ф')),
                ("KeyA", false, None),
                ("Digit2", true, Some('’')),
                ("Digit2", false, None),
                ("KeyQ", true, Some('Ą')),
                ("KeyQ", false, None),
                ("ShiftLeft", false, None),
                ("AltRight", false, None),
            ],
        ),
        (
            "an accent key types nothing, and is said, but for the apostrophe's",
            false,
            false,
            vec![
                ("Backquote", true, Some(ACCENT)),
                ("Backquote", false, None),
                ("KeyA", true, Some(ACCENT)),
                ("KeyA", false, None),
                ("Quote", true, Some(ACCENT)),
                ("Quote", false, None),
            ],
        ),
        (
            "with the phone's Ctrl a letter is the phone's by the letter, and another alphabet's by its place",
            false,
            false,
            vec![
                ("ControlLeft", true, None),
                ("KeyY", true, Some('z')),
                ("KeyY", false, None),
                ("KeyZ", true, Some('я')),
                ("KeyZ", false, None),
                ("ControlLeft", false, None),
            ],
        ),
        (
            "with the phone's Ctrl plus, equals and minus are its zoom, wherever the computer has them (US, German)",
            false,
            false,
            vec![
                ("ControlLeft", true, None),
                ("Equal", true, Some('=')),
                ("Equal", false, None),
                ("Minus", true, Some('-')),
                ("Minus", false, None),
                ("NumpadAdd", true, Some('+')),
                ("NumpadAdd", false, None),
                ("Slash", true, Some('-')),
                ("Slash", false, None),
                ("ControlLeft", false, None),
            ],
        ),
        (
            "Alt let go alone, and a letter or a figure without a line held with it, do nothing and are not the \
             browser's; the system's keys with Alt are left alone",
            false,
            false,
            vec![
                ("AltLeft", true, None),
                ("AltLeft", false, None),
                ("AltLeft", true, None),
                ("KeyF", true, None),
                ("KeyF", false, None),
                ("Digit9", true, None),
                ("Digit9", false, None),
                ("Tab", true, None),
                ("Tab", false, None),
                ("F4", true, None),
                ("F4", false, None),
                ("AltLeft", false, None),
            ],
        ),
        (
            "a control has the keyboard: Alt and a letter with it are the browser's",
            false,
            true,
            vec![
                ("AltLeft", true, None),
                ("KeyF", true, None),
                ("KeyF", false, None),
                ("AltLeft", false, None),
            ],
        ),
        (
            "with the left Alt a key counts by its place, whatever it types",
            false,
            false,
            vec![
                ("AltLeft", true, None),
                ("Digit2", true, Some('2')),
                ("Digit2", false, None),
                ("AltLeft", false, None),
            ],
        ),
        (
            "macOS: a sign that Option makes is typed, and a letter or a digit with it is not",
            true,
            false,
            vec![
                ("AltLeft", true, None),
                ("KeyL", true, Some('@')),
                ("KeyL", false, None),
                ("Digit2", true, Some('2')),
                ("Digit2", false, None),
                ("AltLeft", false, None),
            ],
        ),
        (
            "macOS: Command with A, C, V, X, Z and plus and minus is the phone's Ctrl, by the sign (French, Ukrainian); \
             any other letter with it is the window's or the browser's",
            true,
            false,
            vec![
                ("MetaLeft", true, None),
                ("KeyQ", true, Some('a')),
                ("KeyQ", false, None),
                ("KeyC", true, Some('с')),
                ("KeyC", false, None),
                ("Equal", true, Some('=')),
                ("Equal", false, None),
                ("KeyS", true, Some('s')),
                ("KeyS", false, None),
                ("KeyY", true, Some('y')),
                ("KeyY", false, None),
                ("MetaLeft", false, None),
            ],
        ),
        (
            "a text field has the keyboard: what is typed is the field's",
            false,
            true,
            vec![("KeyA", true, Some('a')), ("KeyA", false, None)],
        ),
    ]
}

/// On a phone with number keys, by the characters too.
fn by_character() -> Vec<Characters> {
    vec![
        (
            "number keys go by the sign that a key types, wherever the computer has it (US, German); with Shift no other \
             sign counts by its place",
            false,
            false,
            vec![
                ("Digit5", true, Some('5')),
                ("Digit5", false, None),
                ("ShiftLeft", true, None),
                ("Digit8", true, Some('*')),
                ("Digit8", false, None),
                ("Digit3", true, Some('#')),
                ("Digit3", false, None),
                ("Digit1", true, Some('!')),
                ("Digit1", false, None),
                ("ShiftLeft", false, None),
                ("Backslash", true, Some('#')),
                ("Backslash", false, None),
                ("BracketRight", true, Some('+')),
                ("BracketRight", false, None),
            ],
        ),
        (
            "a layout with the figures over its signs types them both ways (French)",
            false,
            false,
            vec![
                ("Digit1", true, Some('&')),
                ("Digit1", false, None),
                ("ShiftLeft", true, None),
                ("Digit1", true, Some('1')),
                ("Digit1", false, None),
                ("ShiftLeft", false, None),
            ],
        ),
        (
            "the numeric keypad: / is the phone's # by its place, + its plus, and - nothing",
            false,
            false,
            vec![
                ("Numpad5", true, Some('5')),
                ("Numpad5", false, None),
                ("NumpadDivide", true, Some('/')),
                ("NumpadDivide", false, None),
                ("NumpadMultiply", true, Some('*')),
                ("NumpadMultiply", false, None),
                ("NumpadAdd", true, Some('+')),
                ("NumpadAdd", false, None),
                ("NumpadSubtract", true, Some('-')),
                ("NumpadSubtract", false, None),
            ],
        ),
        (
            "letters and other signs press nothing, are said, and are not the browser's, which would search the page; \
             Space has one place",
            false,
            false,
            vec![
                ("KeyS", true, Some('s')),
                ("KeyS", false, None),
                ("Slash", true, Some('/')),
                ("Slash", false, None),
                ("Equal", true, Some(ACCENT)),
                ("Equal", false, None),
                ("ShiftLeft", true, None),
                ("Space", true, Some(' ')),
                ("Space", false, None),
                ("ShiftLeft", false, None),
            ],
        ),
        (
            "AltGr makes a sign of the phone's (Spanish), and leaves what makes none to the browser",
            false,
            false,
            vec![
                ("ControlLeft", true, None),
                ("AltRight", true, None),
                ("Digit3", true, Some('#')),
                ("Digit3", false, None),
                ("Digit2", true, Some('@')),
                ("Digit2", false, None),
                ("ControlLeft", false, None),
                ("AltRight", false, None),
            ],
        ),
        (
            "with Ctrl a figure is not the phone's; with Alt a letter presses a key that some phones have, or is the \
             browser's",
            false,
            false,
            vec![
                ("ControlLeft", true, None),
                ("Digit5", true, Some('5')),
                ("Digit5", false, None),
                ("ControlLeft", false, None),
                ("AltLeft", true, None),
                ("KeyM", true, None),
                ("KeyM", false, None),
                ("KeyF", true, None),
                ("KeyF", false, None),
                ("AltLeft", false, None),
            ],
        ),
        (
            "an arrow with Alt, still down from the key before, is the arrow; with Ctrl it is the browser's",
            false,
            false,
            vec![
                ("AltLeft", true, None),
                ("ArrowLeft", true, None),
                ("ArrowLeft", false, None),
                ("AltLeft", false, None),
                ("ControlLeft", true, None),
                ("ArrowLeft", true, None),
                ("ArrowLeft", false, None),
                ("ControlLeft", false, None),
            ],
        ),
        (
            "macOS: Control and Option with a letter press a key that some phones have; Command with one is the browser's",
            true,
            false,
            vec![
                ("ControlLeft", true, None),
                ("AltLeft", true, None),
                ("KeyM", true, None),
                ("KeyM", false, None),
                ("AltLeft", false, None),
                ("ControlLeft", false, None),
                ("MetaLeft", true, None),
                ("KeyC", true, Some('c')),
                ("KeyC", false, None),
                ("MetaLeft", false, None),
            ],
        ),
        (
            "F5 and F7 do nothing and are not the browser's",
            false,
            false,
            vec![
                ("F5", true, None),
                ("F5", false, None),
                ("F7", true, None),
                ("F7", false, None),
                ("ControlLeft", true, None),
                ("F5", true, None),
                ("F5", false, None),
                ("ControlLeft", false, None),
            ],
        ),
        (
            "a control has the keyboard: a character and F5 are not the phone's",
            false,
            true,
            vec![
                ("Slash", true, Some('/')),
                ("Slash", false, None),
                ("F5", true, None),
                ("F5", false, None),
            ],
        ),
    ]
}

/// The file [`TAP_CASES`] names.
#[must_use]
pub fn tap_cases() -> String {
    let default = KeyBindings::web_default(false);
    let macos = KeyBindings::web_default(true);
    let small = SmallKeyboard::new();
    let plain = |(name, mac, phone, edges): Plan, keyboard| {
        let edge = |(code, down, repeat, text_focus)| Edge {
            code,
            down,
            repeat,
            text_focus,
            typed: None,
        };
        (
            name,
            mac,
            phone,
            keyboard,
            edges.into_iter().map(edge).collect::<Vec<_>>(),
        )
    };
    let characters = |(name, mac, text_focus, edges): Characters, keyboard| {
        let edge = |(code, down, typed)| Edge {
            code,
            down,
            repeat: false,
            text_focus,
            typed,
        };
        (
            name,
            mac,
            true,
            keyboard,
            edges.into_iter().map(edge).collect::<Vec<_>>(),
        )
    };
    let cases = (by_place().into_iter().map(|p| plain(p, false)))
        .chain(
            by_place_on_a_keyboard()
                .into_iter()
                .chain(by_place_on_a_macs_keyboard())
                .map(|p| plain(p, true)),
        )
        .chain(by_character_on_a_keyboard().into_iter().map(|p| characters(p, true)))
        .chain(by_character().into_iter().map(|p| characters(p, false)))
        .map(|(name, mac, phone, keyboard, edges)| {
            let b = if mac { &macos } else { &default };
            // a phone with a keyboard, or with number keys
            let reached: &dyn Fn(&str) -> bool =
                &move |name| keyboard || name.len() == 1 || ["plus", "left"].contains(&name);
            let phone_now = phone.then_some(reached);
            let signs = keyboard.then_some(Keyboard {
                typing: &small.typing,
                names: &small.names,
            });
            let mut held = ngfxe_app_model::tap::Held::default();
            let steps = edges
                .into_iter()
                .map(|e| Step {
                    code: e.code,
                    down: e.down,
                    repeat: e.repeat,
                    text_focus: e.text_focus,
                    typed: e.typed,
                    expect: verdict_on(b, &mut held, e, phone_now, signs),
                })
                .collect();
            Case {
                name,
                macos: mac,
                phone,
                keyboard,
                steps,
            }
        })
        .collect();
    let mut s = pretty(&Cases {
        note: "@generated by cargo xtask gen ts from ngfxe-app-proto's tap rule (src/protocol.rs, `verdict`); \
               do not edit. Each edge and what the page does with it.",
        bindings: BTreeMap::from([("default", default), ("macos", macos)]),
        keyboard: small,
        cases,
    });
    s.push('\n');
    s
}

#[derive(Serialize)]
struct OptionsCase {
    name: &'static str,
    /// The options: the defaults with these fields over them.
    change: serde_json::Map<String, serde_json::Value>,
    /// What the check says is wrong with them, or nothing.
    expect: Option<String>,
}

#[derive(Serialize)]
struct OptionsCases {
    note: &'static str,
    cases: Vec<OptionsCase>,
}

/// One glass of [`glass_cases`]: its picture's height at each scale from 1, with the height of a cell where it is whole.
#[derive(Serialize)]
struct GlassCase {
    name: &'static str,
    pitch: [u16; 2],
    size: [u16; 2],
    high: Vec<(Option<u32>, u32)>,
}

#[derive(Serialize)]
struct GlassCases {
    note: &'static str,
    cases: Vec<GlassCase>,
}

/// The file [`GLASS_CASES`] names.
///
/// # Panics
/// Never: the cases are plain data.
#[must_use]
pub fn glass_cases() -> String {
    let case = |name, size: [u16; 2], pitch: [u16; 2]| {
        let glass = FaceGlass {
            pitch,
            ..FaceGlass::default()
        };
        GlassCase {
            name,
            pitch,
            size,
            high: (1..=MAX_SCALE)
                .map(|n| (glass.cell_rows(n), glass.rows(size[1], n)))
                .collect(),
        }
    };
    let cases = GlassCases {
        note: "cargo xtask gen ts: a monochrome display's height at each scale",
        cases: vec![
            case("cells taller than wide", [84, 48], [320, 420]),
            case("cells a little taller than wide", [96, 65], [300, 330]),
            case("square cells", [96, 65], [300, 300]),
            case("a glass without a shape", [96, 65], [0, 0]),
        ],
    };
    let mut json = serde_json::to_string_pretty(&cases).expect("plain data");
    json.push('\n');
    json
}

/// A text and the messages it takes.
#[derive(Serialize)]
struct SmsCase {
    name: &'static str,
    /// What the text repeats, and how often.
    of: &'static str,
    times: usize,
    /// What follows it.
    then: &'static str,
    /// The characters in each message.
    messages: Vec<usize>,
}

/// A sender and what it is: `number`, `name`, or nothing, and then why not: `blank`, `long`, or the character a name
/// can't hold.
#[derive(Serialize)]
struct SenderCase {
    from: &'static str,
    is: Option<&'static str>,
    why: Option<String>,
}

/// A service message's page and text (what it repeats, and how often), and why the network doesn't take it: `address`,
/// `long`, or nothing.
#[derive(Serialize)]
struct ServiceCase {
    url: &'static str,
    of: &'static str,
    times: usize,
    why: Option<&'static str>,
}

/// A broadcast's topic and text (what it repeats, and how often), the pages it goes in, and why the network doesn't take
/// it: `topic`, `blank`, `long`, or nothing.
#[derive(Serialize)]
struct BroadcastCase {
    topic: u16,
    of: &'static str,
    times: usize,
    pages: usize,
    why: Option<&'static str>,
}

#[derive(Serialize)]
struct SmsCases {
    note: &'static str,
    cases: Vec<SmsCase>,
    senders: Vec<SenderCase>,
    services: Vec<ServiceCase>,
    broadcasts: Vec<BroadcastCase>,
}

/// The file [`SMS_CASES`] names.
///
/// # Panics
/// Never: the cases are plain data.
#[must_use]
pub fn sms_cases() -> String {
    use ngfxe_emu_proto::broadcast::{NoBroadcast, broadcast, pages};
    use ngfxe_emu_proto::push::{NoService, SERVICE_MAX, service};
    let case = |name, of: &'static str, times, then: &'static str| {
        let text = format!("{}{then}", of.repeat(times));
        SmsCase {
            name,
            of,
            times,
            then,
            messages: ngfxe_emu_proto::sms::parts(&text).map(|p| p.chars().count()).collect(),
        }
    };
    let cases = SmsCases {
        note: "cargo xtask gen ts: texts and the short messages each takes; senders and what each is; service messages \
               and broadcasts, and why one is none",
        cases: vec![
            case("nothing", "", 0, ""),
            case("a full message", "a", 160, ""),
            case("one character more", "a", 161, ""),
            case("two full parts", "a", 306, ""),
            case("a third part", "a", 307, ""),
            case("accents and Greek capitals the alphabet has", "éÜΔ", 53, "ñ"),
            case("an emoji: UCS-2, two places", "a", 68, "😀"),
            case("one place more", "a", 69, "😀"),
            case("Cyrillic, a full message", "ї", 70, ""),
            case("Cyrillic, two parts", "ї", 71, ""),
            case("two places each: the euro sign and brackets", "€[", 40, ""),
            case("one such sign more", "€[", 40, "~"),
            case("a sign that starts the next part whole", "a", 152, "€bbbbbbbbbb"),
            case("an emoji that starts the next part whole", "ї", 66, "😀їїїїїїїїїї"),
            case("new lines, and a tab sent as a question mark", "a\tb\n", 40, ""),
            case("a curly apostrophe is outside the alphabet", "it’s ", 14, "b"),
        ],
        senders: [
            "+15551234",
            "5551234",
            "12345678901234567890",
            "123456789012345678901",
            "+",
            "",
            "MyBank",
            "My Bank 24",
            "12a",
            "Abcdefghijk",
            "Abcdefghijkl",
            "+MyBank",
            "My-Bank",
            "Zürich",
            "A&B £5 @ é",
            "My€Bank",
            "[Bank]",
            "Банк",
            "ç",
            "Abcdefghijk€",
            "A\tB",
            "😀",
            "   ",
        ]
        .into_iter()
        .map(|from| {
            use ngfxe_emu_proto::sms::{NoSender, Sender, sender_of};
            let of = sender_of(from);
            SenderCase {
                from,
                is: of.ok().map(|s| match s {
                    Sender::Number => "number",
                    Sender::Name => "name",
                }),
                why: of.err().map(|no| match no {
                    NoSender::Blank => String::from("blank"),
                    NoSender::Long => String::from("long"),
                    NoSender::Char(c) => String::from(c),
                }),
            }
        })
        .collect(),
        services: [
            ("http://wap.operator/", "News", 1),
            ("https://example.com/a?b=c#d", "", 0),
            ("", "News", 1),
            ("wap.operator", "News", 1),
            ("http://", "News", 1),
            ("https:///x", "News", 1),
            ("ftp://example.com/", "News", 1),
            ("http://a b/", "News", 1),
            ("http://пошта/", "News", 1),
            ("http://a/", "x", SERVICE_MAX - 9),
            ("http://a/", "x", SERVICE_MAX - 8),
            ("http://a/", "ї", (SERVICE_MAX - 9) / 2),
            ("http://a/", "ї", (SERVICE_MAX - 9) / 2 + 1),
        ]
        .into_iter()
        .map(|(url, of, times)| ServiceCase {
            url,
            of,
            times,
            why: service(url, &of.repeat(times)).err().map(|no| match no {
                NoService::Address => "address",
                NoService::Long => "long",
            }),
        })
        .collect(),
        broadcasts: [
            (50, "Area 1", 1),
            (0, "x", 1),
            (999, "x", 93),
            (1000, "x", 1),
            (40, "x", 94),
            (40, "", 0),
            (40, " ", 3),
            (40, "x", 1395),
            (40, "x", 1396),
            (40, "€", 47),
            (40, "ї", 41),
            (40, "ї", 42),
            (40, "ї", 616),
        ]
        .into_iter()
        .map(|(topic, of, times)| {
            let text = of.repeat(times);
            BroadcastCase {
                topic,
                of,
                times,
                pages: pages("", &text).count(),
                why: broadcast(topic, "", &text).err().map(|no| match no {
                    NoBroadcast::Topic => "topic",
                    NoBroadcast::Blank | NoBroadcast::Language => "blank",
                    NoBroadcast::Long => "long",
                }),
            }
        })
        .collect(),
    };
    let mut json = serde_json::to_string_pretty(&cases).expect("plain data");
    json.push('\n');
    json
}

/// A change made to the defaults (a case of [`options_cases`]), boxed so the table holds no option sets: each case's
/// options are made as it is read, keeping the table under clippy's stack threshold.
type Change = Box<dyn Fn(&mut PhoneOptions)>;

/// A change, boxed.
fn change(f: impl Fn(&mut PhoneOptions) + 'static) -> Change {
    Box::new(f)
}

/// The fields of `o` that are not the defaults', as its JSON names them.
fn changed(o: &PhoneOptions) -> serde_json::Map<String, serde_json::Value> {
    let fields = |o: &PhoneOptions| match serde_json::to_value(o) {
        Ok(serde_json::Value::Object(m)) => m,
        _ => serde_json::Map::new(),
    };
    let base = fields(&PhoneOptions::default());
    fields(o).into_iter().filter(|(k, v)| base.get(k) != Some(v)).collect()
}

/// The file [`OPTIONS_CASES`] names. Every case is checked as a page checks it, with any named file present: whether a
/// file exists is the core's alone to know.
#[must_use]
pub fn options_cases() -> String {
    let pin = |pin: &'static str| {
        change(move |o| {
            o.sim = SimChoice::Pin;
            o.pin = pin.into();
        })
    };
    let cell = |percent: u32| {
        change(move |o| {
            o.battery = BatteryChoice::Cell;
            o.battery_percent = percent;
        })
    };
    let links = |fbus: &'static str, ir: &'static str| {
        change(move |o| {
            o.fbus_tcp = fbus.into();
            o.ir_tcp = ir.into();
        })
    };
    let mut plans: Vec<(&'static str, Change)> = vec![
        ("the defaults", change(|_| {})),
        (
            "a comma in the network's name",
            change(move |o| o.network_name = "a,b".into()),
        ),
        (
            "a comma in the name of a network that is off",
            change(move |o| {
                o.network = false;
                o.network_name = "a,b".into();
            }),
        ),
        ("a PIN of two digits", pin("12")),
        ("a PIN of nine digits", pin("123456789")),
        ("a PIN with a letter", pin("12a4")),
        ("a PIN of eight digits", pin("12345678")),
        (
            "a bad PIN the test SIM does not ask for",
            change(move |o| o.pin = "12".into()),
        ),
        ("a cell at 101 %", cell(101)),
        ("a cell at 100 %", cell(100)),
        (
            "101 % of a battery that is pinned",
            change(move |o| o.battery_percent = 101),
        ),
        (
            "the camera's picture, none chosen",
            change(move |o| o.camera = CameraChoice::File),
        ),
        (
            "the camera's picture, one chosen",
            change(move |o| {
                o.camera = CameraChoice::File;
                o.camera_file = "media/camera/cat.png".into();
            }),
        ),
        (
            "this computer's camera and microphone",
            change(move |o| {
                o.camera = CameraChoice::Live;
                o.mic_file = ngfxe_emu_proto::options::LIVE.into();
            }),
        ),
        (
            "the microphone's sound, a file",
            change(move |o| o.mic_file = "media/mic/hello.wav".into()),
        ),
        (
            "a screen larger than the largest",
            change(move |o| o.scale = MAX_SCALE + 1),
        ),
        ("the largest screen", change(move |o| o.scale = MAX_SCALE)),
        ("the cable and the air at the same place", links("5555", "5555")),
        ("the cable and the air at two places", links("5555", "*:5556")),
        ("the air at a word, the cable well", links("5555", "x")),
        ("not a speech codec", change(move |o| o.codec = "gsm".into())),
        (
            "three things wrong: the first is said",
            change(move |o| {
                o.network_name = "a,b".into();
                o.sim = SimChoice::Pin;
                o.pin = "12".into();
                o.scale = MAX_SCALE + 1;
            }),
        ),
    ];
    for (name, place) in [
        ("a link at a word", "x"),
        ("a link at a port past the last", "70000"),
        ("a link at an address of three numbers", "1.2.3:80"),
        ("a link at a host's name", "host:5555"),
        ("a link at an address with no port", "5555:"),
        ("a link at an address past 255", "300.1.1.1:5"),
        ("a link at any free port", "0"),
        ("a link at a port", "5555"),
        ("a link at localhost", "localhost:5555"),
        ("a link at an address", "127.0.0.1:1"),
        ("a link at every address", "*:5556"),
    ] {
        plans.push((name, links(place, "")));
    }
    for c in SpeechCodec::ALL {
        plans.push(("a speech codec", change(move |o| o.codec = c.name().into())));
    }
    let cases = plans
        .into_iter()
        .map(|(name, f)| {
            let mut o = PhoneOptions::default();
            f(&mut o);
            OptionsCase {
                name,
                change: changed(&o),
                expect: o.check(|file| !file.is_empty()),
            }
        })
        .collect();
    let mut s = pretty(&OptionsCases {
        note: "@generated by cargo xtask gen ts from ngfxe-app-model's options check (src/options.rs, \
               `PhoneOptions::check`); do not edit. Options (`DEFAULT_OPTIONS` with `change` over them) and what the \
               check finds wrong with each, every named file taken as present.",
        cases,
    });
    s.push('\n');
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_declares_the_protocol() {
        let ts = protocol_ts();
        for want in [
            "export const PROTOCOL = 3;",
            "export type Command = ",
            "export type Event = ",
            "export type PhoneCommand = ",
            "export type Face = ",
            "export type PhoneOptions = ",
            "export type Model = ",
            "export type KeyBindings = ",
            "export type DriverStats = ",
            "export const WEB_DEFAULT_KEYS: KeyBindings = ",
            "export type PcPhone = ",
            "export type SoundAsk = ",
        ] {
            assert!(ts.contains(want), "{want} missing");
        }
        assert!(!ts.contains("bigint"), "64-bit counts are numbers");
        assert_eq!(ts, protocol_ts(), "the same every time");
    }

    /// What a page needs of a host before its core answers, written once in the Rust: each host's capabilities.
    #[test]
    fn the_page_has_each_hosts_capabilities() {
        let ts = protocol_ts();
        assert!(
            ts.contains("export const DESKTOP_CAPABILITIES: readonly Capability[] = [\n  \"host_audio\","),
            "DESKTOP_CAPABILITIES"
        );
        assert!(
            ts.contains("export const WEB_CAPABILITIES: readonly Capability[] = [\n  \"page_audio\","),
            "WEB_CAPABILITIES"
        );
    }

    /// The desktop's binary messages as the page's transport reads them: their tags and headers, written once.
    #[test]
    fn the_page_has_the_desktops_framing() {
        let ts = protocol_ts();
        for want in [
            "export const FRAME_TAG = 0x46;",
            "export const FRAME_HEADER = 8;",
            "export const BLOB_TAG = 0x42;",
            "export const BLOB_HEADER = 8;",
            "export const LAYER_REQS = 2147483648;",
        ] {
            assert!(ts.contains(want), "{want} missing");
        }
    }

    /// The sound's ring as the worklet keeps it, the gaps' kinds and the worklet's reports' places: written once.
    #[test]
    fn the_page_has_the_sound_rings_rules() {
        let ts = protocol_ts();
        for want in [
            "export const SOUND_RING = {",
            "  target_ms: 50,",
            "  quiet: 256,",
            "  soft: 320,",
            "  onset_quiet: 4800,",
            "  behind_dries: 3,",
            "  cover_ease_ppm: 4000,",
            "  again_ms: 200,",
            &format!(
                "  again_within_ms: {},",
                crate::protocol::sound_ring::AGAIN_WITHIN_US / 1_000
            ),
            "  key_holdoff_ms: 300,",
            "  key_floor_ms: 50,",
            "  adaptive_armed_ms: 1500,",
            "  drain_calm_ms: 10000,",
            "  drain_silence: 16000,",
            "  steady_low_pct: 75,",
            "  steady_high_pct: 125,",
            "export const CALL_RING = {",
            "  least_ms: 300,",
            "  turn_ms: 10000,",
            "export const GAP_KINDS = {",
            "  ran_dry: 1,",
            "  model_key_at_once: 16,",
            "export const WORKLET_REPORT = {",
            "export const WORKLET_COUNTER = {",
            "export const WORKLET_CARRY = {",
            "export const WORKLET_SHARE = {",
            "export const AUDIO_QUEUES = [0, 400, 800, 1500, 2000] as const;",
        ] {
            assert!(ts.contains(want), "{want} missing");
        }
    }

    /// Every kind and every place once, the places those of a counters report after its kind.
    #[test]
    fn the_rings_tables_are_whole() {
        let kinds: BTreeSet<u8> = GAP_KINDS.iter().map(|&(_, k)| k).collect();
        assert_eq!(kinds.len(), GAP_KINDS.len(), "a kind twice");
        let places: Vec<usize> = WORKLET_COUNTERS.iter().map(|&(_, p)| p).collect();
        assert_eq!(
            places,
            (1..crate::protocol::sound_ring::report::LEN).collect::<Vec<_>>(),
            "each place once, in order"
        );
    }

    /// The names a drop is routed by and the content picker offers: written once.
    #[test]
    fn the_page_has_the_extension_table() {
        let ts = protocol_ts();
        for want in [
            "export const CONTENT_EXTS: readonly string[] = [",
            "export const CONTENT_OFFERED: readonly string[] = [",
            "export const FIRMWARE_EXTS: readonly string[] = [",
        ] {
            assert!(ts.contains(want), "{want} missing");
        }
    }

    /// How the page names the DSP that runs: the core's words, written once.
    #[test]
    fn the_page_has_the_dsp_words() {
        let ts = protocol_ts();
        assert!(
            ts.contains("export const DSP_RUNNING: Record<DspMode, string | null> = {"),
            "DSP_RUNNING"
        );
    }

    #[test]
    fn the_cases_are_json() {
        let v: serde_json::Value = serde_json::from_str(&tap_cases()).unwrap();
        assert!(v["cases"].as_array().unwrap().len() >= 8);
        assert_eq!(v["cases"][0]["steps"][0]["expect"]["prevent"], true);
    }

    /// The page's constants are the Rust's values, and the options' cases meet every sentence of the check a page can
    /// meet (the one that names a missing file is the core's alone).
    #[test]
    fn the_page_s_constants_and_the_options_cases_are_the_rust_s() {
        let ts = protocol_ts();
        assert!(
            ts.contains(&format!("export const MAX_SCALE = {MAX_SCALE};")),
            "MAX_SCALE"
        );
        assert!(
            ts.contains(&format!("export const LCD_STRENGTH_MAX = {LCD_STRENGTH_MAX};")),
            "LCD_STRENGTH_MAX"
        );
        assert!(
            ts.contains("export const SPEECH_CODECS = [\"fr\", \"efr\", \"amr12.2\""),
            "SPEECH_CODECS"
        );
        assert!(
            ts.contains("export const SMS_ROOM = { gsm7: [160, 153], ucs2: [70, 67] } as const;"),
            "SMS_ROOM"
        );
        assert!(
            ts.contains("export const DEFAULT_OPTIONS: PhoneOptions = {\n  \"keep_state\": true,"),
            "DEFAULT_OPTIONS"
        );
        let v: serde_json::Value = serde_json::from_str(&options_cases()).unwrap();
        let cases = v["cases"].as_array().unwrap();
        assert_eq!(cases[0]["change"], serde_json::json!({}), "the defaults change nothing");
        assert_eq!(cases[0]["expect"], serde_json::Value::Null);
        let said: Vec<&str> = cases.iter().filter_map(|c| c["expect"].as_str()).collect();
        for words in [
            "No commas in the operator name",
            "PIN is 4 to 8 digits",
            "charge is 0 to 100 %",
            "Choose a picture file",
            "Size: 1× to",
            ": use PORT or ADDR:PORT",
            "need different ports",
            "is not a speech codec",
        ] {
            assert!(said.iter().any(|s| s.contains(words)), "no case says: {words}");
        }
        // the check's sentence about the screen names the largest scale as a literal, so the web core's modules stay
        // unchanged
        let largest = format!("Size: 1× to {MAX_SCALE}×.");
        assert!(said.contains(&largest.as_str()), "{largest}");
        // a case's options, read back from its change, are the options it was checked with
        for c in cases {
            let mut o = serde_json::to_value(PhoneOptions::default()).unwrap();
            for (k, x) in c["change"].as_object().unwrap() {
                o[k] = x.clone();
            }
            let o: PhoneOptions = serde_json::from_value(o).unwrap();
            assert_eq!(
                o.check(|f| !f.is_empty()).as_deref(),
                c["expect"].as_str(),
                "{}",
                c["name"]
            );
        }
    }
}
