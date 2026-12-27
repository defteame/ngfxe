// SPDX-License-Identifier: MPL-2.0

//! What a person plugs into the 6230, its FM radio and its camera: the die and the NAND the factory's first boot makes
//! from 05.50's package, made once for the run, in a session as the apps open one, worked by its keys and plugs.
//! Firmware trials, skipped without `NGFXE_FIRMWARES`. Needs `--features tiku`. No firmware byte is kept; a screen is
//! the FNV-1a 64 of the RGB888 rows of the part of the glass that holds the words, away from the network's and the
//! battery's bars.
//!
//! - the battery full at rest; the charger in: "Charging", and out again; a headset in: its icon, and out again; the
//!   SIM card out of its holder: "Insert SIM card", and back in;
//! - a SIM card kept from the time its phone book had ten names: its names are there, and the voice key and *Add voice
//!   tag* find the contacts ready;
//! - each accessory that names itself: its icon, and nothing else for as long as it is left in; the button of a headset,
//!   a loopset and a music stand answers a call; a call to the echo test, the phone's microphone heard in it; out again,
//!   the icon gone;
//! - the radio with a headset in: it opens on 87.5 MHz, heard, and a search up stops on 91.5 MHz, heard; on the phone's
//!   own loudspeaker, louder by the parts' steps with each press of its volume key;
//! - the camera: a picture the host gives is in the viewfinder; taken, the phone saves and shows it, and the Gallery
//!   opens it, its colours where the host's were;
//! - a video clip: recorded from a picture the host gives (the A-DSP's encoder takes its table from the flash through
//!   its transfer block and drives its hardware extensions for image and video), Stop saves it, and the player opens
//!   it with its first frame, the host's colours where they were, on the glass;
//! - the charging to its end, "Battery full" (about two guest minutes);
//! - a charge a person chose: the bars follow it, the charger raises it, little of it is "Battery low", and at its end
//!   the phone says "Battery empty", switches itself off, and charges again once the charger is in;
//! - switched off by its power key and on again: a save soon after, one after seconds off and two on the way up, the
//!   same with every speed switch off, and each goes on to the same end in a session of its own;
//! - a restart of its own, after the service code `*#7230#`: the phone starts again by itself, never off, and is at its
//!   idle screen; a save on the way up, the same with every speed switch off, goes on to the same end;
//! - an alarm set by its keys, and the phone switched off by its key: it switches itself on at the alarm's minute and
//!   rings; a save as it starts, the same with every speed switch off, goes on to the same end;
//! - its start is the same with the computer of the apps near it and without, byte for byte, while its infrared and
//!   Bluetooth are off;
//! - the Bluetooth chip at the idle screen: started, asleep, and the stack's holds on the phone's deepest sleep gone;
//!   with nobody around, Bluetooth on, a search finding no device, the phone hidden and shown, renamed, and off.
//!
//! - a call at a Bluetooth headset, the emulator's own: found, paired and used by the phone; the call rings there, the
//!   headset's button takes it and ends it. The far end gives back what it hears, so the headset's microphone is heard
//!   on it there and back, and the network finds no fault in the phone's speech.
//!
//! The two Bluetooth trials are ignored ones, some minutes of run each: `--ignored` runs them (`cargo xtask validate`'s
//! long tier); the others run by default.

use std::sync::OnceLock;

use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_emu_core::StepNode as _;
use ngfxe_emu_core::surface::{Call, SimHolder};
use ngfxe_emu_factory::procedure::dct4_tiku;
use ngfxe_emu_factory::{Host, NoLibrary, Options, die_path, ensure, medium_path};
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::{AccessoryId, ConnectorId, HostPath, LinkId, MediaSlot, PlugAction, PlugAt};
use ngfxe_emu_proto::options::{DspChoice, Fitted, ImageSource, SessionOptions};
use ngfxe_emu_proto::payload::FrameFormat;
use ngfxe_emu_session::open::media::SIM;
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_hostlink::frontend::guest_of;
use ngfxe_hostlink::links::pump_steps;
use ngfxe_pc::bluetooth::{Event as Air, Heard};
use ngfxe_pc::{Pc, Transport, Update};
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::analysis;
use ngfxe_tests::factory_host::MemHost;
use ngfxe_tests::fail;
use ngfxe_tests::near;
use ngfxe_tests::session::{Frontend, sections_differing};
use ngfxe_tests::tiku::{ZIP, installer};
use ngfxe_tests::voice::{STALE_MOST, held, stale};

/// The build.
const BUILD: &str = "rh12-v0550";
/// The board's slot of the NAND, the die's second medium.
const NAND_SLOT: &str = "tiku.nand";
/// The steps a guest second takes.
const SECOND: u64 = 26_000_000;
/// A millisecond.
const MS: u64 = SECOND / 1_000;
/// Steps a slice runs at most before the trial looks at the phone.
const SLICE: u64 = 2_000_000;
/// How long a key is held: `ngfxe run --keys`' default.
const HOLD: u64 = 3_000_000;
/// The idle screen is there, and the phone past its start.
const IDLE_AT: u64 = 450_000_000;
/// The stream's rate.
const RATE: u64 = ngfxe_part_audio::AUDIO_RATE as u64;
/// The stream counts as heard above this RMS (full scale 32767) \[S\].
const HEARD_RMS: f64 = 100.0;

/// Words on the glass: where they are (column, row, width, height) and their FNV-1a 64 \[C:run: `ngfxe run`'s pictures
/// of the same screens, read by eye\].
struct Words {
    what: &'static str,
    at: [usize; 4],
    fnv: u64,
}

const CHARGING: Words = Words {
    what: "Charging",
    at: [4, 26, 92, 18],
    fnv: 0x0C30_5C8B_ACF6_495B,
};
const BATTERY_FULL: Words = Words {
    what: "Battery full",
    at: [4, 26, 92, 18],
    fnv: 0xF896_7DF1_5E5D_1C79,
};
const BATTERY_LOW: Words = Words {
    what: "Battery low",
    at: [4, 26, 92, 18],
    fnv: 0x4948_F902_6AFA_F840,
};
const BATTERY_EMPTY: Words = Words {
    what: "Battery empty",
    at: [4, 26, 92, 34],
    fnv: 0xCDB1_3EE9_7C11_3EA5,
};
/// The battery's bars, at the glass's right edge.
const BARS: [usize; 4] = [118, 0, 10, 96];
const BARS_FULL: Words = Words {
    what: "all the bars",
    at: BARS,
    fnv: 0x1356_8223_90C4_AC8E,
};
const BARS_45: Words = Words {
    what: "the bars at 45 %",
    at: BARS,
    fnv: 0x5A8D_1E69_FABD_106B,
};
const BARS_5: Words = Words {
    what: "the bars at 5 %",
    at: BARS,
    fnv: 0xC5A4_F11C_19BA_9B4B,
};
const INSERT_SIM: Words = Words {
    what: "Insert SIM card",
    at: [4, 26, 116, 18],
    fnv: 0x47BB_769A_550B_64D4,
};
const HEADSET_ICON: Words = Words {
    what: "the headset's icon",
    at: [54, 72, 18, 18],
    fnv: 0x046E_7315_D15D_277F,
};
const NO_TAGS: Words = Words {
    what: "No voice tags saved",
    at: [4, 26, 92, 36],
    fnv: 0x90EE_7E05_73DE_AF99,
};
const KEPT_NAMES: Words = Words {
    what: "Ann, Bob, Zoe",
    at: [0, 16, 100, 54],
    fnv: 0x02F5_918E_7D52_A06D,
};
const ADD_TAG: Words = Words {
    what: "Add voice tag",
    at: [0, 14, 110, 16],
    fnv: 0x6635_95D4_DA4D_F60B,
};
/// The names of [`old_card`], each with its number's last digit after 1555012.
const OLD_NAMES: [(&str, u8); 3] = [("Ann", 3), ("Bob", 4), ("Zoe", 9)];

const LOOPSET_ICON: Words = Words {
    what: "the loopset's icon",
    at: [54, 72, 18, 18],
    fnv: 0x3832_F501_A972_9C7F,
};
const CAR_ICON: Words = Words {
    what: "the car's icon",
    at: [54, 72, 18, 18],
    fnv: 0x5077_D50E_5479_F2FD,
};
const LOUDSPEAKER_ICON: Words = Words {
    what: "the loudspeaker's icon",
    at: [54, 72, 18, 18],
    fnv: 0xD5B9_AE96_695B_133C,
};
/// The accessories that name themselves: each one's id, its icon at the idle screen, and whether it has a button.
const NAMED: [(&str, Words, bool); 5] = [
    ("identified-headset", HEADSET_ICON, true),
    ("loopset", LOOPSET_ICON, true),
    ("music-stand", LOUDSPEAKER_ICON, true),
    ("handsfree", CAR_ICON, false),
    ("car-kit", CAR_ICON, false),
];
/// The glass between the network's bars and the battery's: the operator's name, the icon and the soft keys' words.
const BETWEEN: [usize; 4] = [10, 20, 100, 104];
/// How long each accessory is left in: a phone that takes its button for held begins voice dialling within two seconds
/// \[C:run\].
const LEFT_IN: u64 = 8 * SECOND;
/// Who calls the phone.
const PEER: &str = "+15550123";
/// The echo test's number: a cue of a second, then what the phone's microphone hears, sent back.
const ECHO: &str = "5 5 5 0 1 0 0";
/// How long the echo is listened to, past the cue: the built-in phrase and the rest after it take 9.5 s.
const LISTENED: u64 = 5 * SECOND;

const MHZ_87_5: Words = Words {
    what: "87.50 MHz",
    at: [0, 34, 70, 18],
    fnv: 0x023B_877A_0F51_40EB,
};
const MHZ_91_5: Words = Words {
    what: "91.50 MHz",
    at: [0, 34, 70, 18],
    fnv: 0xB937_2184_0D80_E2C8,
};

const BLUETOOTH_OFF: Words = Words {
    what: "Bluetooth: Off",
    at: [100, 48, 22, 12],
    fnv: 0x1E17_DD17_2E69_4DA1,
};
const BLUETOOTH_ON: Words = Words {
    what: "Bluetooth: On",
    at: [100, 48, 22, 12],
    fnv: 0x9840_97CE_9156_46E1,
};
const NO_DEVICES: Words = Words {
    what: "No devices found",
    at: [4, 24, 92, 34],
    fnv: 0xBB71_57DB_2C79_0AD3,
};
const HIDDEN: Words = Words {
    what: "My phone's visibility: Hidden",
    at: [84, 48, 40, 12],
    fnv: 0xAA22_11C0_3214_A271,
};
const SHOWN: Words = Words {
    what: "My phone's visibility: Shown to all",
    at: [56, 48, 68, 12],
    fnv: 0xB804_E273_F1B2_ED79,
};
const RENAMED: Words = Words {
    what: "My phone's name: Nokia 6230a",
    at: [56, 96, 68, 12],
    fnv: 0xE742_9EBB_9991_AB95,
};

const CAPTURE: Words = Words {
    what: "Capture",
    at: [36, 112, 56, 16],
    fnv: 0x39C9_73B2_0303_6CD1,
};
const PHOTO: Words = Words {
    what: "Image000.jpg",
    at: [26, 1, 78, 12],
    fnv: 0xCEAB_9222_5DA0_4C1F,
};
const CLIP: Words = Words {
    what: "Video000.3gp",
    at: [26, 1, 78, 12],
    fnv: 0xA3DC_472D_63FA_8C4E,
};
const PLAY: Words = Words {
    what: "Play",
    at: [36, 112, 56, 16],
    fnv: 0x7D3C_784A_39FE_B10D,
};
const PAUSE: Words = Words {
    what: "Pause",
    at: [36, 112, 56, 16],
    fnv: 0x6A64_1E0D_01D6_8671,
};

/// The player's time, top right: its first column and row, and its size.
const TIME: [usize; 4] = [104, 0, 24, 12];
/// A clip's sound counts as heard above this RMS (full scale 32767): the part listened to measures some 2,100 at the
/// player's own volume, the codec's quiet under 100. Recorded softer by the phone's lower gain for a clip, it was 760
/// \[C:run: 05.50\].
const CLIP_RMS: f64 = 1_000.0;

/// The camera's picture on the glass: its first column and row, and its size.
const VIEW: [usize; 4] = [0, 14, 128, 96];
/// What the host puts before the lens: four colours, a quarter of the picture each, in reading order.
const QUARTERS: [[u8; 3]; 4] = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255]];
/// That picture's size.
const SCENE: (u16, u16) = (320, 240);

/// A recording's first transfer: the encoder's table, 866 words from the A-DSP's flash window (data word `0x74E780`)
/// into its internal RAM at word `0xB49C` \[C:run: 05.50, `ngfxe run` with every block port printed\].
const TABLE: (u32, u32, u32) = (0x0074_E780, 0xB49C, 866);
/// The A-DSP's flash window's first data word, and the NOR's byte there: the window at its `SCR` nibble, which the MCU
/// sets to 4 at each cold start, times 2 MiB \[C:run\].
const FLASH: (u32, usize) = (0x0070_0000, 4 << 21);
/// How long the trial records before Stop.
const RECORDING: u64 = 4 * SECOND;
/// The clips the mixer has already as the phone switches its output off are still heard, some ten ms.
const ON_ITS_WAY: u64 = 20 * MS;

/// Half a second.
const HALF: u64 = SECOND / 2;
/// What a phone at its idle screen is put through, by steps from there: switched off by its key, and on again while it
/// is off, with saves between, no key held at any. It is off 6.8 s after the key goes down, held 1.5 s, 3 s or until it
/// is off, and on 0.3 s after the second press \[C:run: 05.50\].
const OFF_AND_ON: [(u64, Act); 8] = [
    (0, Act::Power(true)),
    (3 * HALF, Act::Power(false)),
    (15 * HALF, Act::Save),
    (19 * HALF, Act::Save),
    (20 * HALF, Act::Power(true)),
    (24 * HALF, Act::Power(false)),
    (25 * HALF, Act::Save),
    (32 * HALF, Act::Save),
];

/// The service code whose end is a restart: "PCCCH support disabled", and the phone's software asks for a reset of the
/// chip (a store to `CTSIARR`) \[C:run: 05.50\].
const RESTART_CODE: [&str; 7] = ["*", "#", "7", "2", "3", "0", "#"];
/// The clock set by hand from the idle screen, each key by its name and `-` for a rest: Menu, Applications (the phone
/// asks for the time at its clock's first use, after a note), 10:00, the first time zone, 23-09-2026, and out.
const SET_CLOCK: &str =
    "select down down down down down down down select - 1 0 0 0 select select 2 3 0 9 2 0 2 6 select - end";
/// The alarm set from the idle screen: Menu, Organiser, Alarm clock, Alarm time, 10:02, and out.
const SET_ALARM: &str = "select down down down down down down select select select 1 0 0 2 select end";
/// Steps from the power key: the alarm switched the phone on two seconds ago; the phone rings \[C:run: 05.50\].
const STARTING: u64 = 98 * SECOND;
/// See [`STARTING`].
const RINGING: u64 = 104 * SECOND;
/// 10:02 in seconds of its day.
const ALARM: u64 = (10 * 60 + 2) * 60;
/// The note of a ringing alarm: "Alarm! 10:02", which comes and goes.
const ALARM_NOTE: Words = Words {
    what: "Alarm! 10:02",
    at: [18, 36, 56, 34],
    fnv: 0xBAF8_AA7E_1262_19FD,
};
/// What a person sees of the idle screen in every state of the network: the soft keys' words.
const SOFT_KEYS: [usize; 4] = [0, 112, 128, 16];
/// Steps from the code's first key: its reset has come, which it does 4.9 s after that key; the phone is on its way up;
/// its idle screen is there again \[C:run: 05.50\].
const RESTARTED: u64 = 6 * SECOND;
/// See [`RESTARTED`].
const ON_THE_WAY_UP: u64 = 8 * SECOND;
/// See [`RESTARTED`].
const UP_AGAIN: u64 = 30 * SECOND;

/// A step of [`OFF_AND_ON`].
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Act {
    /// The power key down, or up.
    Power(bool),
    /// The whole machine saved.
    Save,
}

/// Menu, Settings, Connectivity, Bluetooth, Bluetooth, On; the phone's name asked, OK.
const TO_BLUETOOTH_ON: [(u64, &str); 13] = [
    (450, "select"),
    (483, "4"),
    (550, "down"),
    (560, "down"),
    (570, "down"),
    (580, "down"),
    (590, "down"),
    (600, "select"),
    (640, "select"),
    (680, "select"),
    (720, "up"),
    (730, "select"),
    (770, "select"),
];
const FOUND: Words = Words {
    what: "Devices found: ngfxe Headset",
    at: [0, 14, 122, 18],
    fnv: 0xB076_1D37_7EBD_DA5E,
};
const CONNECTED: Words = Words {
    what: "Connected to ngfxe Headset",
    at: [4, 26, 92, 54],
    fnv: 0x6F24_8F0D_542A_7BB2,
};
/// Who calls: the network's echo test, which sounds for a second and then gives back what the phone sends.
const CALLER: &str = "+15550100";

/// A die and the NAND beside it.
type Media = (Vec<u8>, Vec<u8>);

/// The apps' computer beside the phone, with a headset beside both.
struct Near {
    pc: Pc,
    /// The phone's bytes since the last slice.
    air: Vec<u8>,
    /// What the headset told, in order.
    told: Vec<Air>,
    /// The network's lines.
    net: Vec<String>,
}

impl Near {
    /// Both, come near `s`'s phone now.
    fn with_headset(s: &Session) -> Box<Near> {
        let now = guest_of(s);
        let mut pc = Pc::new(Transport::Bluetooth, now, ngfxe_pc::virtual_pc::SEED);
        pc.set_headset(true, now);
        Box::new(Near {
            pc,
            air: Vec::new(),
            told: Vec::new(),
            net: Vec::new(),
        })
    }
}

/// The factory's die and its NAND, made once and shared by the trials.
static MADE: OnceLock<Result<Media, String>> = OnceLock::new();

fn media_of(fw: &Corpus) -> Result<Media, Failed> {
    MADE.get_or_init(|| made(fw).map_err(|e| e.message().unwrap_or("the die is not made").to_owned()))
        .clone()
        .map_err(fail)
}

/// 05.50's package's first boot, in memory.
fn made(fw: &Corpus) -> Result<Media, Failed> {
    let (product, build) = ngfxe_catalogue::CATALOGUE
        .build(BUILD)
        .ok_or_else(|| fail(format!("{BUILD} is not registered")))?;
    let pins = build.pins.ok_or_else(|| fail("05.50 has no pins"))?;
    let package = installer(fw, pins.package.name)?;
    let r = dct4_tiku::recipe(product, build, &NoLibrary).ok_or_else(|| fail("no recipe"))?;
    let mut host = MemHost::default();
    host.firmwares.insert(r.installer.clone(), package);
    let opts = Options {
        rebuild: false,
        keep_work: false,
    };
    let _ = ensure(&r, &host, &opts).map_err(fail)?;
    let die = host.read(&die_path(&r.build)).ok_or_else(|| fail("no die"))?;
    let nand = host
        .read(&medium_path(&r.build, NAND_SLOT))
        .ok_or_else(|| fail("no NAND beside the die"))?;
    Ok((die, nand))
}

/// The phone in a session, its sound kept.
struct Phone {
    f: Frontend,
    /// The built-in sounds' folder, which answers the machine's asks.
    sounds: ngfxe_host::sounds::Sounds,
    /// The phone's sound so far, at [`RATE`] from step 0.
    pcm: Vec<i16>,
    /// Who is near it.
    near: Option<Box<Near>>,
}

/// How a session begins: the phone switched on, its battery always full, unless said otherwise.
#[derive(Default)]
struct Start {
    /// The save it goes on from.
    from: Option<Vec<u8>>,
    /// With every speed switch off.
    plain: bool,
    /// The battery's charge in percent, as an app's Configuration gives it.
    battery: Option<&'static str>,
}

/// The options of an app's session: interactive, until stopped.
fn as_an_app() -> SessionOptions {
    let mut o = SessionOptions::default();
    o.run.interactive = true;
    o
}

impl Phone {
    /// The phone switched on and run to its idle screen.
    fn idle(test: &str, media: Media) -> Result<Phone, Failed> {
        Phone::idle_with(test, media, None)
    }

    /// The phone switched on with `battery` percent of its charge, or always full, and run to its idle screen.
    fn idle_with(test: &str, media: Media, battery: Option<&'static str>) -> Result<Phone, Failed> {
        let start = Start {
            battery,
            ..Start::default()
        };
        let mut p = Phone::open(test, media, start)?;
        p.run_to(IDLE_AT)?;
        Ok(p)
    }

    /// The phone in a session of its own, begun as `start` says.
    fn open(test: &str, media: Media, start: Start) -> Result<Phone, Failed> {
        let Start { from, plain, battery } = start;
        let mut o = as_an_app();
        o.battery.cell = battery.map(String::from);
        Phone::made(test, media, None, o, from, plain)
    }

    /// The phone switched on, or going on from the save `from`, with every speed switch off where `plain`, the run
    /// `steps` long (0: until stopped), on a network that sends no time: its clock is the one set by hand. A run stops
    /// at its end to the step; before it, a phone asleep is left where its sleep's jump lands, past the step asked for,
    /// and that is another one with the speed switches off.
    fn open_for(test: &str, media: Media, from: Option<Vec<u8>>, plain: bool, steps: u64) -> Result<Phone, Failed> {
        let mut o = as_an_app();
        o.run.steps = steps;
        o.net.cell.time.on = false;
        Phone::made(test, media, None, o, from, plain)
    }

    /// The phone going on from the save `from` in a session that is no app's, whose every run stops at the step asked
    /// for: a sleeping phone is left past the step asked for when the speed switches are on ([`Phone::open_for`]), so
    /// keys given one after the other would come at other steps than with the switches off.
    fn exact(test: &str, media: Media, from: Vec<u8>, plain: bool) -> Result<Phone, Failed> {
        Phone::made(test, media, None, SessionOptions::default(), Some(from), plain)
    }

    /// [`Phone::open_for`] with the file of a kept SIM card, `card`, laid on the one in the holder, and the options `o`.
    fn made(
        test: &str,
        (die, nand): Media,
        card: Option<Vec<u8>>,
        mut o: SessionOptions,
        from: Option<Vec<u8>>,
        plain: bool,
    ) -> Result<Phone, Failed> {
        o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
        o.snapshots.restore = from.is_some().then(|| HostPath(String::from("from.snap")));
        let off = if plain { &ngfxe_node_tiku::levers::ALL[..] } else { &[] };
        let inputs = SessionInputs {
            image: Some(Ok(die)),
            media: std::iter::once((NAND_SLOT, nand))
                .chain(card.map(|c| (SIM, c)))
                .map(|(slot, bytes)| (MediaSlot(String::from(slot)), Ok(bytes)))
                .collect(),
            sounds: true,
            restore: from.map(Ok),
            speed: off.iter().map(|&name| (String::from(name), false)).collect(),
            ..SessionInputs::default()
        };
        let s = Session::open(o, inputs).map_err(|e| fail(format!("the session does not open: {:?}", e.lines)))?;
        let sounds = ngfxe_host::sounds::Sounds::find(None)
            .ok_or_else(|| fail("no built-in sounds' folder (modules/ngfxe-assets/sounds)"))?;
        let mut p = Phone {
            f: Frontend::new(test, s),
            sounds,
            pcm: Vec::new(),
            near: None,
        };
        p.take();
        Ok(p)
    }

    /// Takes the session's events: the built-in sounds asked for answered, the sound kept, and for who is near what is
    /// on the air and the network's lines.
    fn take(&mut self) {
        let mut asked = Vec::new();
        let near = &mut self.near;
        self.f.drain_with(|e| match (e, near.as_mut()) {
            (Event::SoundRequest { sha256 }, _) => asked.push(*sha256),
            (
                Event::LinkBytes {
                    link: LinkId::BT,
                    to_phone: false,
                    bytes,
                    ..
                },
                Some(n),
            ) => n.air.extend(bytes),
            (Event::Net(l), Some(n)) => n.net.push(l.line.text.clone()),
            _ => {}
        });
        for w in asked {
            if let Ok(d) = self.sounds.answer(&w) {
                let a = ngfxe_hostlink::frontend::inputs::sound_answer(w, d);
                self.f.s.command(Command::SoundAnswer(Box::new(a)));
            }
        }
        self.f.drain();
        self.f.s.drain_audio(&mut self.pcm);
    }

    /// Runs to step `to`, on or off.
    fn run_to(&mut self, to: u64) -> Result<(), Failed> {
        while self.f.s.steps() < to {
            let slice = match self.near {
                Some(_) => pump_steps(self.f.s.machine_hz()),
                None => SLICE,
            };
            let n = (to - self.f.s.steps()).min(slice);
            let stop = self.f.s.run(GuestDuration::Steps(n));
            self.take();
            self.cross();
            if !matches!(stop, RunStop::Budget | RunStop::Off) {
                return Err(fail(format!("stopped at step {}: {stop:?}", self.f.s.steps())));
            }
        }
        Ok(())
    }

    /// The bytes between the phone and who is near it, whose link opens once the phone is on the air.
    fn cross(&mut self) {
        let Some(n) = self.near.as_mut() else { return };
        if !self.f.s.link_open(LinkId::BT) && self.f.s.link_live(LinkId::BT) {
            self.f.s.command(Command::OpenLink { link: LinkId::BT });
        }
        let now = guest_of(&self.f.s);
        if !n.air.is_empty() {
            n.pc.input(now, &std::mem::take(&mut n.air));
        }
        let bytes = n.pc.output(now);
        let mut ups = Vec::new();
        n.pc.drain(&mut ups);
        n.told.extend(ups.into_iter().filter_map(|u| match u {
            Update::Headset(e) => Some(e),
            _ => None,
        }));
        if !bytes.is_empty() {
            let link = LinkId::BT;
            self.f.s.command(Command::LinkBytes { link, bytes });
        }
        self.take();
    }

    /// Holds that the headset tells `what` within `within` steps.
    fn tells(&mut self, c: &mut Checks, what: &str, within: u64, is: impl Fn(&Air) -> bool) -> Result<(), Failed> {
        let at = self.until(within, |p| p.near.as_ref().is_some_and(|n| n.told.iter().any(&is)))?;
        trial::say(&format!("at the headset, {what}: {at:?}"));
        c.ok(&format!("at the headset: {what}"), at.is_some())
    }

    /// Whether a call's sound goes over the headset, by the last word of it: the phone may bring it there for its
    /// ringing and for a key's tone too.
    fn sounds(&self) -> bool {
        let told = self.near.iter().flat_map(|n| n.told.iter().rev());
        let last = told.filter_map(|e| match e {
            Air::Headset(Heard::Voice(on)) => Some(*on),
            _ => None,
        });
        last.take(1).any(|on| on)
    }

    /// Holds that a call's sound is at the headset, or no longer, within `within` steps.
    fn sound_is(&mut self, c: &mut Checks, on: bool, within: u64) -> Result<(), Failed> {
        let at = self.until(within, |p| p.sounds() == on)?;
        let what = if on { "is at the headset" } else { "is off the headset" };
        trial::say(&format!("the call's sound {what}: {at:?}"));
        c.ok(&format!("the call's sound {what}"), at.is_some())
    }

    /// Holds that the network says a line that begins with `line` within `within` steps.
    fn says(&mut self, c: &mut Checks, line: &str, within: u64) -> Result<(), Failed> {
        let at = self.until(within, |p| {
            p.near
                .as_ref()
                .is_some_and(|n| n.net.iter().any(|l| l.starts_with(line)))
        })?;
        trial::say(&format!("{line}: {at:?}"));
        c.ok(line, at.is_some())
    }

    /// Presses the headset's button: whether the phone has a line to it.
    fn button(&mut self) -> bool {
        let headset = self.near.as_mut().and_then(|n| n.pc.headset());
        headset.is_some_and(|h| h.press())
    }

    /// The whole machine now.
    fn save(&mut self) -> Result<Vec<u8>, Failed> {
        self.f.saves.clear();
        self.f.s.command(Command::SaveSnapshot);
        self.take();
        let saved = self.f.saves.pop().map(|(_, bytes)| bytes);
        saved.ok_or_else(|| fail(format!("no save at step {}", self.f.s.steps())))
    }

    /// Goes on through [`OFF_AND_ON`], begun at step `t0`: its saves after the step the phone is at, each with whether
    /// the phone was on.
    fn off_and_on(&mut self, t0: u64) -> Result<Vec<(Vec<u8>, bool)>, Failed> {
        let from = self.f.s.steps();
        let mut saves = Vec::new();
        for (after, act) in OFF_AND_ON {
            let at = t0 + after;
            if at < from || (at == from && act == Act::Save) {
                continue;
            }
            self.run_to(at)?;
            match act {
                Act::Power(down) => {
                    let key = self.f.key("power");
                    self.f.s.command(Command::Key { key, down });
                    self.take();
                }
                Act::Save => {
                    let on = self.f.s.assembled().machine.nodes()[0].powered();
                    trial::say(&format!(
                        "{:.1} s after the key, the phone on: {on}",
                        after as f64 / SECOND as f64
                    ));
                    saves.push((self.save()?, on));
                }
            }
        }
        Ok(saves)
    }

    /// How often the phone switched itself off, and how often its software reset the chip.
    fn offs_and_resets(&self) -> (u64, u64) {
        let st = self.f.s.assembled().machine.stats();
        (st.power_offs, st.resets)
    }

    /// Types [`RESTART_CODE`] and leaves the phone alone to [`UP_AGAIN`]: a save at [`ON_THE_WAY_UP`], and one at the end.
    fn restart(&mut self, c: &mut Checks) -> Result<[Vec<u8>; 2], Failed> {
        let (from, (offs, resets)) = (self.f.s.steps(), self.offs_and_resets());
        for key in RESTART_CODE {
            self.press(key, HOLD, HOLD)?;
        }
        self.run_to(from + RESTARTED)?;
        c.eq(
            "the software has reset the chip once, and the phone is not off",
            self.offs_and_resets(),
            (offs, resets + 1),
        )?;
        self.run_to(from + ON_THE_WAY_UP)?;
        let on_the_way = self.save()?;
        self.run_to(from + UP_AGAIN)?;
        Ok([on_the_way, self.save()?])
    }

    /// Presses the keys of `names`, a second apart; `-` is a rest of five.
    fn walk(&mut self, names: &str) -> Result<(), Failed> {
        for name in names.split(' ') {
            match name {
                "-" => self.run_to(self.f.s.steps() + 5 * SECOND)?,
                key => self.press(key, HOLD, SECOND)?,
            }
        }
        Ok(())
    }

    /// Switches the phone off by its key and leaves it alone past the alarm's minute: a save [`STARTING`] after the key,
    /// while the alarm has the phone start, and one at [`RINGING`].
    fn off_until_alarm(&mut self, c: &mut Checks) -> Result<[Vec<u8>; 2], Failed> {
        let on = |p: &Phone| p.f.s.assembled().machine.nodes()[0].powered();
        let from = self.f.s.steps();
        self.press("power", 2 * SECOND, 0)?;
        let off = self.until(10 * SECOND, |p| !on(p))?;
        c.ok("off by its key", off.is_some())?;
        let up = self.until(120 * SECOND, on)?;
        let time = self.f.s.rtc().seconds % 86_400;
        trial::say(&format!(
            "the key at step {from}, off at {off:?}, on at {up:?}, {time} s into the day"
        ));
        c.eq("on at the alarm's minute", (up.is_some(), time), (true, ALARM))?;
        self.run_to(from + STARTING)?;
        let starting = self.save()?;
        self.run_to(from + RINGING)?;
        Ok([starting, self.save()?])
    }

    /// Runs until `done`, `within` steps at most; the step it came at.
    fn until(&mut self, within: u64, done: impl Fn(&Phone) -> bool) -> Result<Option<u64>, Failed> {
        let end = self.f.s.steps() + within;
        loop {
            if done(self) {
                return Ok(Some(self.f.s.steps()));
            }
            if self.f.s.steps() >= end {
                return Ok(None);
            }
            self.run_to((self.f.s.steps() + SLICE).min(end))?;
        }
    }

    /// The FNV-1a 64 of a part of the glass: its first column and row, and its size.
    fn part(&self, [x, y, cols, rows]: [usize; 4]) -> Option<u64> {
        let frames = self.f.s.frames();
        let f = frames.first()?;
        let line = usize::from(f.width) * 3;
        let mut part = Vec::with_capacity(cols * rows * 3);
        for row in f.rgb.chunks_exact(line).skip(y).take(rows) {
            part.extend_from_slice(&row[x * 3..(x + cols) * 3]);
        }
        Some(fnv1a64_of(&part))
    }

    /// The call, as the network has it.
    fn call(&self) -> Call {
        self.f.s.network().map_or(Call::None, |n| n.call)
    }

    /// Whether `w` is on the glass.
    fn shows(&self, w: &Words) -> bool {
        self.part(w.at) == Some(w.fnv)
    }

    /// The stream from step `from` to step `to`.
    fn between(&self, from: u64, to: u64) -> &[i16] {
        let at = |step: u64| ((step * RATE / SECOND) as usize).min(self.pcm.len());
        &self.pcm[at(from)..at(to)]
    }

    /// Its RMS there.
    fn rms_between(&self, from: u64, to: u64) -> f64 {
        let part = self.between(from, to);
        let n = part.len().max(1) as f64;
        (part.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>() / n).sqrt()
    }

    /// Holds that `w` comes on the glass within `within` steps.
    fn expect(&mut self, c: &mut Checks, w: &Words, within: u64) -> Result<(), Failed> {
        let at = self.until(within, |p| p.shows(w))?;
        trial::say(&format!("{}: {at:?}", w.what));
        c.ok(w.what, at.is_some())
    }

    /// Puts [`QUARTERS`] before the lens, as a frame of the host's camera.
    fn show_quarters(&mut self) {
        let (w, h) = (usize::from(SCENE.0), usize::from(SCENE.1));
        let data = (0..w * h)
            .flat_map(|i| QUARTERS[2 * (i / w / (h / 2)) + (i % w) / (w / 2)])
            .collect();
        self.f.s.command(Command::CameraFrame {
            width: SCENE.0,
            height: SCENE.1,
            format: FrameFormat::Rgb888,
            data,
        });
        self.take();
    }

    /// What `look` reads of the TIKU node's fabric.
    fn fab<T>(&self, look: impl FnOnce(&ngfxe_node_tiku::fabric::Fab) -> T) -> Result<T, Failed> {
        let a = self.f.s.assembled();
        let ngfxe_assembly::any::AnyNode::Tiku(n) = &a.machine.nodes()[0] else {
            return Err(fail("not a TIKU node"));
        };
        Ok(look(n.fab()))
    }

    /// Whether the glass holds [`QUARTERS`]: at the middle of each, every channel on its side of the middle.
    fn shows_quarters(&self) -> bool {
        let frames = self.f.s.frames();
        let Some(f) = frames.first() else { return false };
        let [x, y, cols, rows] = VIEW;
        QUARTERS.iter().enumerate().all(|(i, want)| {
            let col = x + cols / 4 + (i % 2) * (cols / 2);
            let row = y + rows / 4 + (i / 2) * (rows / 2);
            let at = (row * usize::from(f.width) + col) * 3;
            f.rgb[at..at + 3]
                .iter()
                .zip(want)
                .all(|(got, want)| (*got > 127) == (*want > 127))
        })
    }

    /// Plugs or pulls `accessory` at `connector`.
    fn plug(&mut self, connector: &str, accessory: &str, action: PlugAction) -> Result<(), Failed> {
        self.f.s.command(Command::Plug {
            what: PlugAt {
                connector: ConnectorId(connector.into()),
                accessory: AccessoryId(accessory.into()),
            },
            action,
        });
        self.take();
        self.run_to(self.f.s.steps() + SLICE)
    }

    /// Presses each key at its step (in millions), held as `ngfxe run --keys` holds one; a step already passed presses
    /// at once.
    fn keys(&mut self, at: &[(u64, &str)]) -> Result<(), Failed> {
        for &(m, key) in at {
            self.run_to(m * 1_000_000)?;
            self.press(key, HOLD, 0)?;
        }
        Ok(())
    }

    /// Presses `name` for `hold` steps, then runs `after` steps more.
    fn press(&mut self, name: &str, hold: u64, after: u64) -> Result<(), Failed> {
        let key = self.f.key(name);
        self.f.s.command(Command::Key { key, down: true });
        self.take();
        self.run_to(self.f.s.steps() + hold)?;
        self.f.s.command(Command::Key { key, down: false });
        self.take();
        self.run_to(self.f.s.steps() + after)
    }

    /// Presses `name` for `hold` steps and runs `after` steps more, looking at the power chip every millisecond: each
    /// time it had no output on, from the first look without one to the last.
    fn press_watched(&mut self, name: &str, hold: u64, after: u64) -> Result<Vec<(u64, u64)>, Failed> {
        let key = self.f.key(name);
        let mut times: Vec<(u64, u64)> = Vec::new();
        let mut on = true;
        for (down, steps) in [(true, hold), (false, after)] {
            self.f.s.command(Command::Key { key, down });
            self.take();
            let end = self.f.s.steps() + steps;
            while self.f.s.steps() < end {
                self.run_to((self.f.s.steps() + MS).min(end))?;
                let now = self.f.s.steps();
                let was = std::mem::replace(&mut on, self.fab(|f| f.d.uem.sound_out().is_some())?);
                match times.last_mut() {
                    Some(t) if !on && !was => t.1 = now,
                    _ if !on => times.push((now, now)),
                    _ => {}
                }
            }
        }
        Ok(times)
    }

    /// Holds that a sound was cut off in one of `times`, in which the phone had no output on, and that nothing was
    /// heard in any of them.
    fn silent(&self, c: &mut Checks, times: &[(u64, u64)]) -> Result<(), Failed> {
        let mut cut = false;
        for &(from, to) in times {
            let before = self.peak(from.saturating_sub(40 * MS), from);
            if from + ON_ITS_WAY >= to || before == 0 {
                continue;
            }
            cut = true;
            let ms = |step: u64| step as f64 / MS as f64;
            c.eq(
                &format!(
                    "no output from {:.0} ms on, for {:.0} ms, {before} before",
                    ms(from),
                    ms(to - from)
                ),
                self.peak(from + ON_ITS_WAY, to),
                0,
            )?;
        }
        c.ok("a sound cut off by its output", cut)
    }

    /// The stream's loudest sample from step `from` to step `to`.
    fn peak(&self, from: u64, to: u64) -> u16 {
        let at = |step: u64| ((step * RATE / SECOND) as usize).min(self.pcm.len());
        let part = &self.pcm[at(from)..at(to)];
        part.iter().map(|x| x.unsigned_abs()).max().unwrap_or(0)
    }

    /// The stream's RMS over the last `steps` steps.
    fn rms(&self, steps: u64) -> f64 {
        let n = ((steps * RATE / SECOND) as usize).clamp(1, self.pcm.len().max(1));
        let last = &self.pcm[self.pcm.len().saturating_sub(n)..];
        (last.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>() / n as f64).sqrt()
    }

    /// The charger in, and the charge switch passing its current.
    fn charger(&self) -> (bool, bool) {
        self.f
            .s
            .panel()
            .supply
            .map_or((false, false), |s| (s.charger, s.charging))
    }
}

/// The battery at rest, then each plug in and out, by what the phone shows and what the panel says.
fn plugs(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let mut p = Phone::idle("plugs", media_of(fw)?)?;
    let supply = p.f.s.panel().supply.ok_or_else(|| fail("no supply"))?;
    c.eq("a full cell at rest, mV", supply.battery_mv, 4178)?;
    c.eq("nothing plugged in", p.charger(), (false, false))?;

    p.plug("charger-jack", "charger", PlugAction::In)?;
    p.expect(c, &CHARGING, 3 * SECOND)?;
    // the note is always there after half a second; the switch closes 1.4 s after the plug at nine moments of ten, up to
    // 7.5 s after it at the others [C:run: 05.50, plugged in at 50 moments 0.2 s apart]
    let closed = p.until(8 * SECOND, |p| p.charger() == (true, true))?;
    c.ok("the phone closes its charge switch", closed.is_some())?;
    p.plug("charger-jack", "charger", PlugAction::Out)?;
    c.eq("the charger out", p.charger(), (false, false))?;

    // the note over, the idle screen back
    p.run_to(p.f.s.steps() + 4 * SECOND)?;
    c.ok("no headset's icon yet", !p.shows(&HEADSET_ICON))?;
    p.plug("pop-port", "headset", PlugAction::In)?;
    p.expect(c, &HEADSET_ICON, 3 * SECOND)?;
    p.plug("pop-port", "headset", PlugAction::Out)?;
    let gone = p.until(3 * SECOND, |p| !p.shows(&HEADSET_ICON))?;
    c.ok("the icon goes with the headset", gone.is_some())?;

    c.eq("the SIM card in", p.f.s.panel().sim, Some(SimHolder::In))?;
    p.plug("sim", "sim-card", PlugAction::Out)?;
    c.eq("the SIM card out", p.f.s.panel().sim, Some(SimHolder::Out))?;
    p.expect(c, &INSERT_SIM, 15 * SECOND)?;
    p.plug("sim", "sim-card", PlugAction::In)?;
    let gone = p.until(15 * SECOND, |p| !p.shows(&INSERT_SIM))?;
    c.ok("the phone takes the card again", gone.is_some())?;
    Ok(())
}

/// A card's file as the apps kept it when the phone book had ten names: [`OLD_NAMES`], and seven free records. The file
/// is a head, then the phone book's parent, id and length, its record length and its records (`MiniSim::kept`).
fn old_card() -> Vec<u8> {
    let mut file = Vec::from(*b"NGSC\x01\x7F\x10\x6F\x3A\x01\x18\x1C");
    for (name, last) in OLD_NAMES {
        let mut record = [0xFF; 28];
        record[..name.len()].copy_from_slice(name.as_bytes());
        // GSM 11.11 §10.5.1: the number's length, its type (international) and its digits, two a byte, the first low
        record[14..20].copy_from_slice(&[5, 0x91, 0x51, 0x55, 0x10, last << 4 | 2]);
        file.extend_from_slice(&record);
    }
    file.resize(12 + 10 * 28, 0xFF);
    file
}

/// The phone with [`old_card`] in its holder: the voice key held, then Names, Search, the first name's number and its
/// Options. A tag is recorded for it with the built-in sample, up to the tone after it, which ends with its output.
fn voice_tags(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let mut p = Phone::made("voice tags", media_of(fw)?, Some(old_card()), as_an_app(), None, false)?;
    p.run_to(IDLE_AT)?;
    p.press("rsk", 60_000_000, 0)?;
    p.expect(c, &NO_TAGS, SECOND)?;
    let gone = p.until(4 * SECOND, |p| !p.shows(&NO_TAGS))?;
    c.ok("the note goes", gone.is_some())?;
    p.run_to(p.f.s.steps() + SECOND)?;
    p.press("rsk", HOLD, 2 * SECOND)?;
    p.press("select", HOLD, 0)?;
    p.expect(c, &KEPT_NAMES, 2 * SECOND)?;
    p.press("select", HOLD, 2 * SECOND)?;
    p.press("lsk", HOLD, 0)?;
    p.expect(c, &ADD_TAG, 2 * SECOND)?;
    p.press("select", HOLD, 2 * SECOND)?;
    let times = p.press_watched("select", HOLD, 6 * SECOND)?;
    p.silent(c, &times)
}

/// The phone made as the apps make it, with its Pop-Port's accessory line: each accessory that names itself plugged in at
/// the idle screen, left in, its button pressed when the phone rings, a call to the echo test, and pulled out.
fn accessories(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let mut o = as_an_app();
    o.board.fitted.push(Fitted::new("pop-port", "empty"));
    let mut p = Phone::made("accessories", media_of(fw)?, None, o, None, false)?;
    p.run_to(IDLE_AT)?;
    let idle = p.part(BETWEEN);
    for (id, icon, button) in &NAMED {
        trial::say(id);
        p.plug("pop-port", id, PlugAction::In)?;
        p.expect(c, icon, 4 * SECOND)?;
        p.run_to(p.f.s.steps() + HALF)?;
        let with_icon = p.part(BETWEEN);
        let other = p.until(LEFT_IN, |p| p.part(BETWEEN) != with_icon)?;
        c.eq(&format!("{id}: left in, the step of another screen"), other, None)?;
        if *button {
            p.f.s.command(Command::CallIn { from: PEER.into() });
            p.take();
            let rings = p.until(10 * SECOND, |p| p.call() == Call::Ringing)?;
            c.ok(&format!("{id}: the phone rings"), rings.is_some())?;
            p.run_to(p.f.s.steps() + 3 * SECOND)?;
            p.press("hook", HOLD, 0)?;
            let answered = p.until(5 * SECOND, |p| p.call() == Call::Active)?;
            c.ok(&format!("{id}: its button answers"), answered.is_some())?;
            p.run_to(p.f.s.steps() + 2 * SECOND)?;
            p.f.s.command(Command::Hangup);
            p.take();
            let back = p.until(15 * SECOND, |p| p.part(BETWEEN) == with_icon)?;
            c.ok(&format!("{id}: the idle screen after the call"), back.is_some())?;
        }
        for key in ECHO.split(' ').chain(["send"]) {
            p.press(key, HOLD, HALF)?;
        }
        let answered = p.until(10 * SECOND, |p| p.call() == Call::Active)?;
        c.ok(&format!("{id}: the echo test answers"), answered.is_some())?;
        p.run_to(p.f.s.steps() + 2 * SECOND + LISTENED)?;
        let heard = p.rms(LISTENED);
        c.ok(
            &format!("{id}: the microphone heard, RMS {heard:.0}"),
            heard > HEARD_RMS,
        )?;
        p.press("end", HOLD, 0)?;
        let back = p.until(15 * SECOND, |p| p.part(BETWEEN) == with_icon)?;
        c.ok(&format!("{id}: the idle screen after the echo test"), back.is_some())?;
        p.plug("pop-port", id, PlugAction::Out)?;
        let gone = p.until(4 * SECOND, |p| p.part(BETWEEN) == idle)?;
        c.ok(&format!("{id}: out, its icon gone"), gone.is_some())?;
    }
    Ok(())
}

/// Menu, Media, Radio with a headset in: the first station at once, and the next by a search up.
fn radio(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let mut p = Phone::idle("radio", media_of(fw)?)?;
    p.plug("pop-port", "headset", PlugAction::In)?;
    p.run_to(p.f.s.steps() + 2 * SECOND)?;
    for (key, after) in [("select", SECOND), ("6", SECOND), ("4", 0)] {
        p.press(key, HOLD, after)?;
    }
    p.expect(c, &MHZ_87_5, 8 * SECOND)?;
    p.run_to(p.f.s.steps() + 2 * SECOND)?;
    c.ok(
        &format!("87.5 MHz heard: RMS {:.0}", p.rms(SECOND)),
        p.rms(SECOND) > HEARD_RMS,
    )?;
    p.press("up", 40_000_000, 0)?;
    p.expect(c, &MHZ_91_5, 4 * SECOND)?;
    p.run_to(p.f.s.steps() + 2 * SECOND)?;
    c.ok(
        &format!("91.5 MHz heard: RMS {:.0}", p.rms(SECOND)),
        p.rms(SECOND) > HEARD_RMS,
    )?;
    Ok(())
}

/// The radio given to the phone's own loudspeaker by its Options: heard at the volume it starts with, and each press of
/// the volume key louder by the parts' steps, two of 2 dB and four of 1.5 dB. The same run twice, the volume key pressed
/// in the second only: what a station plays depends on the time alone, so the same seconds differ by the presses.
fn radio_volume(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    const PRESSES_DB: [f64; 6] = [2.0, 2.0, 1.5, 1.5, 1.5, 1.5];
    let media = media_of(fw)?;
    let mut runs = Vec::new();
    for louder in [false, true] {
        let mut p = Phone::idle("radio volume", media.clone())?;
        p.plug("pop-port", "headset", PlugAction::In)?;
        p.run_to(p.f.s.steps() + 2 * SECOND)?;
        for (key, after) in [("select", SECOND), ("6", SECOND), ("4", 8 * SECOND)] {
            p.press(key, HOLD, after)?;
        }
        c.ok(MHZ_87_5.what, p.shows(&MHZ_87_5))?;
        for (key, after) in [("lsk", SECOND), ("up", HALF), ("up", HALF), ("select", 5 * SECOND)] {
            p.press(key, HOLD, after)?;
        }
        let mut heard = vec![p.rms(SECOND)];
        for _ in PRESSES_DB {
            let at = p.f.s.steps();
            if louder {
                p.press("volup", HOLD, 0)?;
            }
            p.run_to(at + 2 * SECOND)?;
            heard.push(p.rms(SECOND));
        }
        runs.push(heard);
    }
    let [start, pressed] = [&runs[0], &runs[1]];
    c.eq(
        "the same up to the first press",
        start[0].to_bits(),
        pressed[0].to_bits(),
    )?;
    c.ok(&format!("heard: RMS {:.0}", start[0]), start[0] > HEARD_RMS)?;
    let db = |k: usize| analysis::db(pressed[k] * pressed[k] / (start[k] * start[k]));
    for (k, want) in PRESSES_DB.into_iter().enumerate() {
        let got = db(k + 1) - if k == 0 { 0.0 } else { db(k) };
        c.ok(
            &format!("press {}: {got:.2} dB for {want}", k + 1),
            (got - want).abs() < 0.3,
        )?;
    }
    Ok(())
}

/// Menu, Media, Camera, Standard photo: the host's picture in the viewfinder, taken, saved, and opened in the Gallery.
fn camera(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let mut p = Phone::idle("camera", media_of(fw)?)?;
    p.show_quarters();
    // the phone opens the item a number names a while after the last key; then Standard photo is the first item
    for (key, after) in [("select", SECOND), ("6", SECOND), ("1", 4 * SECOND), ("select", 0)] {
        p.press(key, HOLD, after)?;
    }
    p.expect(c, &CAPTURE, 6 * SECOND)?;
    let seen = p.until(3 * SECOND, Phone::shows_quarters)?;
    c.ok("the host's picture in the viewfinder", seen.is_some())?;

    p.press("select", HOLD, 0)?;
    p.expect(c, &PHOTO, 12 * SECOND)?;
    let shown = p.until(3 * SECOND, Phone::shows_quarters)?;
    c.ok("the photo, its colours the host's", shown.is_some())?;

    // out of the camera, and in by the Gallery: its first folder is Images
    p.press("end", HOLD, 2 * SECOND)?;
    for (key, after) in [("select", SECOND), ("5", 4 * SECOND)] {
        p.press(key, HOLD, after)?;
    }
    c.ok("the Gallery is open", !p.shows(&PHOTO))?;
    p.press("select", HOLD, 3 * SECOND)?;
    p.press("select", HOLD, 0)?;
    p.expect(c, &PHOTO, 6 * SECOND)?;
    let shown = p.until(3 * SECOND, Phone::shows_quarters)?;
    c.ok("the photo opened in the Gallery", shown.is_some())?;
    Ok(())
}

/// Menu, Media, Camera, Video, Record, with the host's picture before the lens and the built-in sample at the
/// microphone. The A-DSP's encoder takes its table from the flash through the transfer block first, as the flash holds
/// it, then the picture from the SDRAM, and drives its hardware extensions; Stop, four seconds on, saves the clip (its
/// name and Play on the glass). Play opens it in the player: its first frame on the glass with Pause, the host's
/// colours where they were. Then it plays: the player's time moves on, the clip's sound is heard, and at its end Play
/// is back.
fn video(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let media = media_of(fw)?;
    let die = media.0.clone();
    let mut p = Phone::idle("video", media)?;
    p.show_quarters();
    // `ngfxe run --keys`' recording, key by key: Media's 1 opens Camera a while after the key; the camera's 4 moves to
    // Video, which Select opens on its Record screen
    for (key, after) in [
        ("select", 27_000_000),
        ("6", 27_000_000),
        ("1", 47_000_000),
        ("4", 27_000_000),
        ("select", 87_000_000),
    ] {
        p.press(key, HOLD, after)?;
    }
    p.press("select", HOLD, 0)?;
    let start = p.f.s.steps();
    let moved = p.until(2 * SECOND, |p| p.fab(|f| f.d.xfer.n_starts).is_ok_and(|n| n > 0))?;
    trial::say(&format!("the first transfer: {moved:?}"));
    let be = |s: &[u8], w: u32| {
        s.get(2 * w as usize..2 * w as usize + 2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]))
    };
    let le = |s: &[u8], at: usize| s.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let table_in = p.fab(|f| {
        let iram = f.stores.bytes(f.ids.adsp_iram);
        (0..TABLE.2).map(|i| be(iram, TABLE.1 + i)).collect::<Vec<_>>()
    })?;
    let table_flash: Vec<_> = (0..TABLE.2)
        .map(|i| le(&die, FLASH.1 + 2 * (TABLE.0 + i - FLASH.0) as usize))
        .collect();
    c.ok(
        "the encoder's table, as the flash holds it",
        moved.is_some() && table_in == table_flash && table_in.iter().all(Option::is_some),
    )?;
    p.run_to(start + RECORDING)?;
    p.press("rsk", HOLD, 0)?;
    p.expect(c, &PLAY, 10 * SECOND)?;
    c.ok("the clip's name", p.shows(&CLIP))?;
    let (ops, nops, starts, ends) = p.fab(|f| {
        let (h, x) = (&f.d.hwe, &f.d.xfer);
        (h.n_ops, h.n_nops, x.n_starts, x.n_ends)
    })?;
    trial::say(&format!(
        "the extensions: {ops} operations, {nops} no-operations; the transfers: {starts}"
    ));
    c.ok("the extensions ran, every code one of theirs", ops > 0 && nops == 0)?;
    c.ok(
        "the picture came through the transfer block",
        starts > 1 && ends == starts,
    )?;
    p.press("select", HOLD, 0)?;
    p.expect(c, &PAUSE, 6 * SECOND)?;
    let shown = p.until(6 * SECOND, Phone::shows_quarters)?;
    c.ok(
        "the clip's first frame in the player, its colours the host's",
        shown.is_some(),
    )?;
    c.ok("the clip's name in the player", p.shows(&CLIP))?;
    // the clip plays on the media player's clock (Timer4's deadlines): its time, its sound, its end
    let (from, time) = (p.f.s.steps(), p.part(TIME));
    p.run_to(from + 2 * SECOND)?;
    c.ok("the player's time moves on", p.part(TIME) != time)?;
    let rms = p.rms_between(from + SECOND / 2, from + 2 * SECOND);
    trial::say(&format!("the clip's sound: RMS {rms:.0}"));
    c.ok("the clip's sound heard", rms > CLIP_RMS)?;
    p.expect(c, &PLAY, RECORDING + 4 * SECOND)?;
    Ok(())
}

/// 05.50's copy driver's word of busy requests, bit 0 the Bluetooth port's receive \[C:fw: set at `0x2098`, cleared at
/// `0x20B2`\].
const BUSY: u32 = 0x0A15_4CA8;
/// The Bluetooth stack's own hold on the phone's deep sleep \[C:fw: `0x549B82`'s flag\].
const BT_HOLD: u32 = 0x0A16_4AB0;
/// The idle task's keep-awake count, 0 for its deep path \[C:fw: `0x152A7E`'s test\].
const KEEP_AWAKE: u32 = 0x0A16_B730;

/// The Bluetooth chip at the idle screen: its start done, asleep, and nothing of the stack holding the phone from its
/// deepest sleep (the receive's busy bit clear, the stack's hold and the idle task's count at 0). Then, with nobody
/// around, the Bluetooth menus: On (the phone's name asked and kept); a search for audio enhancements, which finds none
/// once the inquiry's 10.24 s have passed; the phone hidden and shown again; its name changed; and Off. Each step by
/// the words on the glass, and what the chip was told (its scans, the name).
fn bluetooth(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let mut p = Phone::idle("bluetooth", media_of(fw)?)?;
    {
        let a = p.f.s.assembled();
        let ngfxe_assembly::any::AnyNode::Tiku(n) = &a.machine.nodes()[0] else {
            return Err(fail("not a TIKU node"));
        };
        let f = n.fab();
        let bt =
            f.d.bt
                .as_deref()
                .ok_or_else(|| fail("the board fits no Bluetooth chip"))?;
        c.ok("the chip's start done", bt.chip.started())?;
        c.ok("the chip asleep", !bt.chip.awake())?;
        c.ok("it has slept", bt.chip.n_sleeps >= 1)?;
        let base = f
            .view
            .regions()
            .iter()
            .find(|r| r.backing.is_some_and(|b| b.store == f.ids.sdram))
            .map(|r| r.base)
            .ok_or_else(|| fail("no SDRAM"))?;
        let ram = f.stores.bytes(f.ids.sdram);
        let byte = |a: u32| ram.get((a - base) as usize).copied();
        c.eq("the receive's busy bit", byte(BUSY).map(|b| b & 1), Some(0))?;
        c.eq("the stack's hold", byte(BT_HOLD), Some(0))?;
        c.eq("the keep-awake count", byte(KEEP_AWAKE), Some(0))?;
    }
    // what the chip was told: its scans, the name
    let told = |p: &Phone| -> Result<(u8, Vec<u8>), Failed> {
        let a = p.f.s.assembled();
        let ngfxe_assembly::any::AnyNode::Tiku(n) = &a.machine.nodes()[0] else {
            return Err(fail("not a TIKU node"));
        };
        let bt = n
            .fab()
            .d
            .bt
            .as_deref()
            .ok_or_else(|| fail("the board fits no Bluetooth chip"))?;
        let c = &bt.chip.controller;
        Ok((c.scan_enable(), c.local_name().to_vec()))
    };
    p.keys(&TO_BLUETOOTH_ON)?;
    p.expect(c, &BLUETOOTH_ON, 4 * SECOND)?;
    c.eq("the name the chip was given", told(&p)?.1, b"Nokia 6230".to_vec())?;
    // Search for audio enhancements: nobody, once the inquiry's length has passed
    p.keys(&[(880, "down"), (890, "select")])?;
    p.expect(c, &NO_DEVICES, 12 * SECOND)?;
    // Bluetooth settings, My phone's visibility: Hidden, then Shown to all
    p.keys(&[
        (1250, "down"),
        (1260, "down"),
        (1270, "down"),
        (1280, "select"),
        (1320, "select"),
        (1360, "down"),
        (1370, "select"),
    ])?;
    p.expect(c, &HIDDEN, 3 * SECOND)?;
    c.eq("hidden: page scan alone", told(&p)?.0, 0x02)?;
    p.keys(&[(1420, "select"), (1460, "up"), (1470, "select")])?;
    p.expect(c, &SHOWN, 3 * SECOND)?;
    c.eq("shown to all: inquiry and page scans", told(&p)?.0, 0x03)?;
    // My phone's name: an "a" added
    p.keys(&[(1520, "down"), (1530, "select"), (1570, "2"), (1610, "select")])?;
    p.expect(c, &RENAMED, 3 * SECOND)?;
    c.eq("the new name, the chip's", told(&p)?.1, b"Nokia 6230a".to_vec())?;
    // back to the Bluetooth menu, Bluetooth, Off
    p.keys(&[
        (1660, "rsk"),
        (1700, "up"),
        (1710, "up"),
        (1720, "up"),
        (1730, "up"),
        (1740, "select"),
        (1780, "down"),
        (1790, "select"),
    ])?;
    p.expect(c, &BLUETOOTH_OFF, 4 * SECOND)?;
    c.eq("off: no scans", told(&p)?.0, 0x00)?;
    Ok(())
}

/// The phone's speech frames the network took, and how many of them failed their check.
fn speech(p: &Phone) -> Result<(u32, u32), Failed> {
    p.fab(|f| {
        let s = f.d.radio.cell.as_deref()?.bts.stats();
        Some((s.ul_speech, s.ul_speech_bad))
    })?
    .ok_or_else(|| fail("no cell on the air"))
}

/// A call at a Bluetooth headset: found and paired by the menu, rung, taken, heard both ways and ended there.
fn headset(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let mut p = Phone::idle("headset", media_of(fw)?)?;
    p.near = Some(Near::with_headset(&p.f.s));
    p.keys(&TO_BLUETOOTH_ON)?;
    p.expect(c, &BLUETOOTH_ON, 4 * SECOND)?;
    // Search for audio enhancements: the headset; its code
    p.keys(&[(880, "down"), (890, "select")])?;
    p.expect(c, &FOUND, 15 * SECOND)?;
    p.press("select", HOLD, 5 * SECOND)?;
    for _ in 0..4 {
        p.press("0", HOLD, HALF)?;
    }
    p.press("select", HOLD, 0)?;
    p.tells(c, "paired", 20 * SECOND, |e| matches!(e, Air::Paired { .. }))?;
    p.tells(c, "the phone uses it", 20 * SECOND, |e| {
        *e == Air::Headset(Heard::Connected)
    })?;
    p.expect(c, &CONNECTED, 5 * SECOND)?;
    // the sound the phone gives at it goes to the headset as well: past it
    p.run_to(p.f.s.steps() + 8 * SECOND)?;

    p.f.s.command(Command::CallIn {
        from: String::from(CALLER),
    });
    p.take();
    p.tells(c, "it rings", 20 * SECOND, |e| *e == Air::Headset(Heard::Ring))?;
    c.ok("the button is pressed", p.button())?;
    p.says(c, "NET  the phone answers", 10 * SECOND)?;
    p.sound_is(c, true, 10 * SECOND)?;
    // past the echo test's own sound
    p.run_to(p.f.s.steps() + 3 * SECOND)?;
    let (from, (taken, bad)) = (p.f.s.steps(), speech(&p)?);
    // a round of the phrase, with its pauses, which are exact zeros
    let to = from + 10 * SECOND;
    p.run_to(to)?;
    let (rms, after) = (p.rms_between(from, to), speech(&p)?);
    c.ok(
        &format!("the headset hears its microphone come back: RMS {rms:.0}"),
        rms > HEARD_RMS,
    )?;
    let (old, level) = (stale(p.between(from, to)), held(p.between(from, to)));
    c.ok(
        &format!("what it hears is new sound: {old:.3} of it as a round before"),
        old < STALE_MOST,
    )?;
    c.eq("blocks of 10 ms at a level", level, 0)?;
    c.ok(
        &format!(
            "the phone's speech, frames taken and bad: {} {}",
            after.0 - taken,
            after.1 - bad
        ),
        after.0 - taken >= 499 && after.1 == bad,
    )?;
    c.ok("the call's sound is still at the headset", p.sounds())?;
    c.ok("the button is pressed again", p.button())?;
    p.says(c, "NET  call cleared by the phone", 10 * SECOND)?;
    p.sound_is(c, false, 10 * SECOND)
}

/// The charging to its end: the phone itself opens its charge switch and says the battery is full.
fn battery_full(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let mut p = Phone::idle("battery full", media_of(fw)?)?;
    p.plug("charger-jack", "charger", PlugAction::In)?;
    p.expect(c, &CHARGING, 3 * SECOND)?;
    p.expect(c, &BATTERY_FULL, 150 * SECOND)?;
    c.eq("the charger in, its current off", p.charger(), (true, false))?;
    Ok(())
}

/// The battery's charge in permille; an always full one has none.
fn charge(p: &Phone) -> Option<u32> {
    p.f.s.panel().supply.and_then(|s| s.cell_permille)
}

/// With a charge a person chose (the module's text): 45 % and the charger, 5 %, and what is left just above the
/// voltage at which the phone gives up, 3.2 V at rest \[C:fw: 05.50, `0xBF606` and on\].
fn battery(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let media = media_of(fw)?;
    battery_charged(&media, c)?;
    battery_low(&media, c)?;
    battery_empty(&media, c)
}

/// All the bars of an always full battery, those of one at 45 %, and a minute of the charger.
fn battery_charged(media: &Media, c: &mut Checks) -> Result<(), Failed> {
    let p = Phone::idle("battery, always full", media.clone())?;
    c.eq("always full: no charge", charge(&p), None)?;
    c.ok(BARS_FULL.what, p.shows(&BARS_FULL))?;
    drop(p);

    let mut p = Phone::idle_with("battery at 45 %", media.clone(), Some("45"))?;
    c.ok(BARS_45.what, p.shows(&BARS_45))?;
    p.plug("charger-jack", "charger", PlugAction::In)?;
    p.expect(c, &CHARGING, 3 * SECOND)?;
    let closed = p.until(4 * SECOND, |p| p.charger() == (true, true))?;
    c.ok("the phone closes its charge switch", closed.is_some())?;
    let from = charge(&p);
    p.run_to(p.f.s.steps() + 60 * SECOND)?;
    let gained = charge(&p).zip(from).map_or(0, |(now, from)| now.saturating_sub(from));
    // 60 s of the charger's 800 mA into 850 mAh: 15 permille, less what the phone draws
    c.ok(
        &format!("a minute's charge: {gained} permille"),
        (12..=16).contains(&gained),
    )
}

/// Started with 5 %.
fn battery_low(media: &Media, c: &mut Checks) -> Result<(), Failed> {
    let start = Start {
        battery: Some("5"),
        ..Start::default()
    };
    let mut p = Phone::open("battery at 5 %", media.clone(), start)?;
    p.expect(c, &BATTERY_LOW, 15 * SECOND)?;
    p.run_to(IDLE_AT)?;
    c.ok(BARS_5.what, p.shows(&BARS_5))
}

/// Used up, switched off by the phone itself, and charged again.
fn battery_empty(media: &Media, c: &mut Checks) -> Result<(), Failed> {
    let powered = |p: &Phone| p.f.s.assembled().machine.nodes()[0].powered();
    let mut p = Phone::idle_with("battery at 0.5 %", media.clone(), Some("0.5"))?;
    p.expect(c, &BATTERY_EMPTY, 600 * SECOND)?;
    trial::say(&format!("empty at {:?} permille", charge(&p)));
    let off = p.until(10 * SECOND, |p| !powered(p))?;
    c.ok("it switches itself off", off.is_some())?;
    p.run_to(p.f.s.steps() + 5 * SECOND)?;
    c.ok("it stays off", !powered(&p))?;
    p.plug("charger-jack", "charger", PlugAction::In)?;
    let on = p.until(60 * SECOND, |p| powered(p) && p.charger() == (true, true))?;
    c.ok("the charger in, it starts and charges", on.is_some())?;
    let charged = p.until(120 * SECOND, |p| charge(p) >= Some(15))?;
    c.ok("the charge rises", charged.is_some())
}

/// Switched off by its key and on again ([`OFF_AND_ON`]): every save comes, is the one with every speed switch off, and
/// goes on to the same end in a session of its own.
fn off_and_on(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let media = media_of(fw)?;
    let mut p = Phone::idle("off and on", media.clone())?;
    let (idle, t0) = (p.save()?, p.f.s.steps());
    let saves = p.off_and_on(t0)?;
    let on: Vec<bool> = saves.iter().map(|s| s.1).collect();
    c.eq("on at each save", on, vec![false, false, true, true])?;
    drop(p);
    let same = |c: &mut Checks, what: &str, got: &[u8], want: &[u8]| {
        let why = if got == want {
            String::new()
        } else {
            format!(": {}", sections_differing(want, got))
        };
        c.ok(&format!("{what}{why}"), got == want)
    };
    let start = Start {
        from: Some(idle),
        plain: true,
        ..Start::default()
    };
    let plain = Phone::open("off and on, every speed switch off", media.clone(), start)?.off_and_on(t0)?;
    c.eq("saves with every speed switch off", plain.len(), saves.len())?;
    for (i, (got, want)) in plain.iter().zip(&saves).enumerate() {
        same(c, &format!("every speed switch off, save {i}"), &got.0, &want.0)?;
    }
    for (i, (save, _)) in saves[..3].iter().enumerate() {
        let start = Start {
            from: Some(save.clone()),
            ..Start::default()
        };
        let mut p = Phone::open("off and on, from a save", media.clone(), start)?;
        let got = p.off_and_on(t0)?;
        c.eq("saves still to come", got.len(), 3 - i)?;
        same(c, &format!("from save {i} to the end"), &got[2 - i].0, &saves[3].0)?;
    }
    Ok(())
}

/// Holds a stretch to itself: `there` is the phone's save on the way in it, `p` the phone that goes on from it in a
/// session of its own for `rest` steps, and `plain` the saves there and at the stretch's end with every speed switch off.
fn same_every_way(c: &mut Checks, there: &[u8], mut p: Phone, rest: u64, plain: &[Vec<u8>; 2]) -> Result<(), Failed> {
    let mut same = |what: &str, got: &[u8], want: &[u8]| {
        let why = if got == want {
            String::new()
        } else {
            format!(": {}", sections_differing(want, got))
        };
        c.ok(&format!("{what}{why}"), got == want)
    };
    same("every speed switch off, on the way", &plain[0], there)?;
    p.run_to(p.f.s.steps() + rest)?;
    same("from the save, at the end", &p.save()?, &plain[1])
}

/// A restart the phone makes itself ([`RESTART_CODE`]): its software asks for a reset of the chip, and the phone starts
/// again by itself, as a real one does. It reads why it runs in the CTSI; a phone that finds no cause there switches
/// itself off. The save on the way up is the one with every speed switch off, and goes on to that run's end. The code's
/// keys come at the same steps in both ([`Phone::exact`]).
fn restarts(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let media = media_of(fw)?;
    let mut p = Phone::idle("restart", media.clone())?;
    c.eq("steady up to here: power-offs, resets", p.offs_and_resets(), (0, 0))?;
    let (idle, words) = (p.save()?, p.part(SOFT_KEYS));
    drop(p);
    let mut p = Phone::exact("restart", media.clone(), idle.clone(), false)?;
    let [on_the_way, _] = p.restart(c)?;
    c.eq("one reset, never off", p.offs_and_resets(), (0, 1))?;
    c.eq("on", p.f.s.assembled().machine.nodes()[0].powered(), true)?;
    c.eq("the idle screen again", p.part(SOFT_KEYS), words)?;
    drop(p);
    let plain = "restart, every speed switch off";
    let plain = Phone::exact(plain, media.clone(), idle, true)?.restart(c)?;
    let from = Phone::exact("from the save", media, on_the_way.clone(), false)?;
    same_every_way(c, &on_the_way, from, UP_AGAIN - ON_THE_WAY_UP, &plain)
}

/// An alarm on a phone that is switched off ([`SET_CLOCK`], [`SET_ALARM`]): the power chip's clock reaches it and starts
/// the phone, which rings. The save as it starts is the one with every speed switch off, and goes on to that run's end.
fn alarm(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let media = media_of(fw)?;
    let mut p = Phone::open_for("alarm", media.clone(), None, false, 0)?;
    p.run_to(IDLE_AT)?;
    p.walk(SET_CLOCK)?;
    p.walk(SET_ALARM)?;
    let set = p.save()?;
    let [starting, _] = p.off_until_alarm(c)?;
    p.expect(c, &ALARM_NOTE, 3 * SECOND)?;
    let rms = p.rms(5 * SECOND);
    c.ok(&format!("it rings: RMS {rms:.0}"), rms > HEARD_RMS)?;
    drop(p);
    let plain = "alarm, every speed switch off";
    let plain = Phone::open_for(plain, media.clone(), Some(set), true, RINGING)?.off_until_alarm(c)?;
    let rest = RINGING - STARTING;
    let from = Phone::open_for("from the save", media, Some(starting.clone()), false, rest)?;
    same_every_way(c, &starting, from, rest, &plain)
}

/// The PC near a phone whose infrared and Bluetooth are off.
fn nothing_moves(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let (die, nand) = media_of(fw)?;
    let media = near::Media {
        die,
        beside: vec![(MediaSlot(String::from(NAND_SLOT)), nand)],
        dsp: DspChoice::default(),
    };
    near::nothing_moves(c, &media, [false, true, true, false], IDLE_AT)
}

fn main() {
    trial::run(vec![
        trial::root_trial(
            "tiku: a 6230 whose infrared and Bluetooth are off starts the same with the PC near and without it",
            Root::Firmwares,
            &[ZIP],
            nothing_moves,
        ),
        trial::root_trial(
            "tiku: the 6230's plugs -- the battery full, Charging, the headset's icon, Insert SIM card",
            Root::Firmwares,
            &[ZIP],
            plugs,
        ),
        trial::root_trial(
            "tiku: the 6230's voice tags -- a kept card of ten names in, its names there and the contacts ready, \
             a tag's tone silent once its output is off",
            Root::Firmwares,
            &[ZIP],
            voice_tags,
        ),
        trial::root_trial(
            "tiku: the 6230's accessories -- each one's icon alone while it is in, a button that answers a call, the \
             microphone heard in one",
            Root::Firmwares,
            &[ZIP],
            accessories,
        ),
        trial::root_trial(
            "tiku: the 6230's FM radio -- 87.5 MHz heard, a search up to 91.5 MHz heard",
            Root::Firmwares,
            &[ZIP],
            radio,
        ),
        trial::root_trial(
            "tiku: the 6230's FM radio on its loudspeaker -- heard, and louder by the parts' steps with each press",
            Root::Firmwares,
            &[ZIP],
            radio_volume,
        ),
        trial::root_trial(
            "tiku: the 6230's camera -- the host's picture seen, taken, saved and opened in the Gallery",
            Root::Firmwares,
            &[ZIP],
            camera,
        ),
        trial::root_trial(
            "tiku: the 6230's video clip -- recorded from the host's picture, saved, played back with its sound to its end",
            Root::Firmwares,
            &[ZIP],
            video,
        ),
        trial::root_trial(
            "tiku: the 6230's Bluetooth chip -- started and asleep; on, a search finding nobody, hidden, renamed, off",
            Root::Firmwares,
            &[ZIP],
            bluetooth,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: a call at a Bluetooth headset -- found, paired, rung, taken by its button, heard both ways, ended there",
            Root::Firmwares,
            &[ZIP],
            headset,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "tiku: the 6230 switched off by its key and on again -- saved off and on the way up, the same with every \
             speed switch off and from each save",
            Root::Firmwares,
            &[ZIP],
            off_and_on,
        ),
        trial::root_trial(
            "tiku: the 6230 restarts by itself after *#7230# -- on all the time, saved on the way up, the same with \
             every speed switch off and from the save",
            Root::Firmwares,
            &[ZIP],
            restarts,
        ),
        trial::root_trial(
            "tiku: the 6230 switched on by an alarm -- off by its key, on at the alarm's minute, ringing, the same with \
             every speed switch off and from a save",
            Root::Firmwares,
            &[ZIP],
            alarm,
        ),
        trial::root_trial(
            "tiku: the 6230 charged to Battery full",
            Root::Firmwares,
            &[ZIP],
            battery_full,
        ),
        trial::root_trial(
            "tiku: the 6230's battery with a charge chosen -- its bars, charged, low, empty and off, and charged again",
            Root::Firmwares,
            &[ZIP],
            battery,
        ),
    ]);
}
