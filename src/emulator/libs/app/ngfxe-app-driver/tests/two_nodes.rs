// SPDX-License-Identifier: MPL-2.0

//! A phone of two nodes in the app (the `upp-omap1` feature): the 9500, whose modem starts from its NOR and whose
//! application engine from the DiskOnChip beside it. On the synthetic test program under the identity block its modem's
//! image has (no firmware byte in git) the shell names the phone, its keys, its card slot and its display, and the
//! driver opens it with its DiskOnChip erased; the 7710 likewise, whose main display takes a touch. On the 9500's own
//! die, both files of it, the driver runs it until its application engine draws; that one skips loudly without the die,
//! and fails instead under `NGFXE_REQUIRE_CORPUS`.

#![cfg(not(target_arch = "wasm32"))]
#![allow(
    clippy::print_stderr,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::large_stack_frames,
    reason = "a trial: its files, its words; a session's options and inputs on the test thread's stack"
)]

#[allow(dead_code, reason = "each test file uses its own part")]
mod support;

use std::collections::BTreeMap;
use std::path::Path;

use ngfxe_app_driver::driver::{FrameHeader, Given, Host, Job, Launch, Next, PageEvent, Persist, Phone, Ports};
use ngfxe_app_model::command::PhoneCmd;
use ngfxe_app_model::keycode::{Code, Mods};
use ngfxe_app_model::keymap::KeyMap;
use ngfxe_app_model::options::BuzzerChoice;
use ngfxe_app_model::pen::Touch;
use ngfxe_app_proto::face::{Face, PowerKey};
use ngfxe_app_proto::library::PhoneLeft;
use ngfxe_app_shell::image::{PhoneImage, identify_file};
use ngfxe_emu_proto::common::{HostPath, MediaSlot};
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_session::SessionInputs;
use ngfxe_emu_testkit::synthetic;
use ngfxe_hostlink::TcpEndpoint;
use ngfxe_testkit::scratch::TempDir;

/// The build whose die the phone runs from.
const BUILD: &str = "ra2-v4.55.01";

/// The identity block of the modem's image: its version, its date, its designator.
const IDENTITY: &[u8] = b"V 4.55.01\n06-10-2005\nRA-2\n(c) Nokia.\0";

/// The 7710's modem image's.
const IDENTITY_7710: &[u8] = b"V2.300\n08-06-05\nRM-12\n7710\n(c) Nokia.\0";

/// The bytes of either modem's NOR.
const NOR: usize = 4 << 20;

/// The slots of the application engine: its DiskOnChip's, and its memory card's.
const DISK: &str = "ape.nand";
const CARD: &str = "ape.mmc";

/// The driver's slice of a paced phone, microseconds of the wall.
const SLICE_US: u64 = 4_000;

/// The longest the application engine takes to its first picture, seconds of the phone's time.
const FIRST_PICTURE_S: u64 = 60;

/// From the first picture until the phone's software is up, seconds of the wall's.
const ON_S: u64 = 90;

/// The longest its software takes to switch the main display off or on after the lid moved, seconds of the wall's.
const LID_S: u64 = 5;

/// The synthetic program with the 9500's identity block after it, as long as the board's NOR: its modem's die.
fn synthetic_die() -> Vec<u8> {
    die_that_says(IDENTITY)
}

/// The synthetic program with `identity` after it, as long as either board's NOR.
fn die_that_says(identity: &[u8]) -> Vec<u8> {
    let mut die = synthetic::synthetic_image();
    die.resize(die.len().next_multiple_of(4), 0xFF);
    die.extend_from_slice(identity);
    die.resize(NOR, 0xFF);
    die
}

fn identified(die: &Path, bytes: &[u8]) -> PhoneImage {
    let mut img = PhoneImage::at(die);
    identify_file(&mut img, bytes);
    assert!(img.ok, "{}: {}", die.display(), img.why);
    img
}

/// The main display, the wide inner one, and the cover's, as the face numbers them.
const INNER: u8 = 0;
const COVER: u8 = 1;

/// The machine's steps in a millisecond: the modem's 26 MHz.
const STEPS_A_MS: u64 = 26_000;

/// A host that keeps each display's last frame handed on, with how many there were.
#[derive(Default)]
struct Watching {
    now: u64,
    /// The phone's position as the first status told it.
    first_pose: Option<Option<u32>>,
    /// The phone's position and the keys down, as the last status told them.
    pose: Option<u32>,
    keys: Vec<u16>,
    /// Whether its telephone is on, as the last status told it.
    telephone: Option<bool>,
    /// How far its start is, as the last status told it.
    starting: Option<u16>,
    /// Whether it is switched off, its processors running on, as the last status told it.
    switched_off: Option<bool>,
    frames: u64,
    /// Whether its outputs have power, the displays' and the keypad's light, percent, as the last status told them.
    light: (bool, u8, u8),
    last: BTreeMap<u8, (FrameHeader, Vec<u8>)>,
    log: Vec<String>,
    /// The last snapshot written: its path and its bytes.
    snapshot: Option<(String, Vec<u8>)>,
}

impl Watching {
    /// Each display's number and size, of its last frame.
    fn sizes(&self) -> Vec<(u8, u16, u16)> {
        self.last.iter().map(|(n, (h, _))| (*n, h.width, h.height)).collect()
    }

    /// The power key's presses on the machine, as its lines tell them: when it went down and came up, in the machine's
    /// tenths of a second. The hold every start begins with has no line as it goes down, and is none of them.
    fn power_key(&self) -> Vec<(u64, u64)> {
        let mut presses = Vec::new();
        let mut down = None;
        for l in &self.log {
            let Some((step, how)) = l.strip_prefix("KEY       step ").and_then(|l| l.split_once(" power ")) else {
                continue;
            };
            let at = step.parse::<u64>().expect("a step") / (100 * STEPS_A_MS);
            if how == "down" {
                down = Some(at);
            } else if let Some(from) = down.take() {
                presses.push((from, at));
            }
        }
        presses
    }

    /// Whether the last frame of `display` shows a picture: more than one colour.
    fn drawn(&self, display: u8) -> bool {
        self.last
            .get(&display)
            .is_some_and(|(_, rgb)| rgb.chunks_exact(3).any(|c| c != &rgb[..3]))
    }
}

impl Host for Watching {
    fn wall_us(&self) -> u64 {
        self.now
    }
    fn unix(&self) -> i64 {
        1_790_000_000
    }
    fn post(&mut self, e: PageEvent) {
        match e {
            PageEvent::Status(s) => {
                self.light = (s.powered, s.display_light, s.keypad_light);
                self.first_pose.get_or_insert(s.pose);
                self.pose = s.pose;
                self.telephone = s.telephone;
                self.starting = s.starting;
                self.switched_off = s.switched_off;
                self.keys = s.keys_down;
            }
            PageEvent::Log { lines } => self.log.extend(lines),
            _ => {}
        }
    }
    fn frame(&mut self, header: &FrameHeader, rgb: &[u8]) {
        self.frames += 1;
        self.last.insert(header.display, (*header, rgb.to_vec()));
    }
    fn pcm(&mut self, _first: u64, _samples: &[i16], _side: &[i16]) {}
    fn audio_flush(&mut self) {}
    fn persist(&mut self, _p: &Persist<'_>) -> Result<Given, String> {
        Ok(Given::Kept)
    }
    fn job(&mut self, job: Job) {
        if let Job::Snapshot { path, bytes, .. } = job {
            self.snapshot = Some((path, bytes));
        }
    }
    fn download(&mut self, _name: &str, _bytes: Vec<u8>) {}
    fn storage_waits(&self) -> bool {
        false
    }
}

/// The phone the app's launcher opens on the die `bytes` with its DiskOnChip's contents, or that chip erased.
fn launch(die: &Path, bytes: Vec<u8>, disk: Option<Vec<u8>>, dir: &TempDir) -> Launch {
    let face = identified(die, &bytes).machine.expect("its machine").face;
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Flash(HostPath(die.display().to_string())));
    options.machine.dsp = DspChoice::Lle;
    let ports = Ports::take(&mut options, Vec::new());
    let slot = || MediaSlot(DISK.to_owned());
    let erased = if disk.is_none() { vec![slot()] } else { Vec::new() };
    Launch {
        options,
        inputs: SessionInputs {
            image: Some(Ok(bytes)),
            builtin_signatures: true,
            media: disk.into_iter().map(|b| (slot(), Ok(b))).collect(),
            erased,
            ..SessionInputs::default()
        },
        face,
        map: KeyMap::builtin(),
        dir: dir.path().display().to_string(),
        keep: None,
        as_kept: true,
        replay: None,
        snapshots: Vec::new(),
        sound: true,
        keep_live: false,
        fast_start: None,
        xlat_profiles: Vec::new(),
        xlat_store: None,
        plugs: Vec::new(),
        sensors: Vec::new(),
        left: None,
        takes: Vec::new(),
        sounds_kept: 0,
        buzzer: BuzzerChoice::default(),
        ota: Vec::new(),
        mailbox: None,
        ports,
    }
}

/// A slice of the phone's, the wall as far on as the slice is long.
fn slice(p: &mut Phone<TcpEndpoint>, h: &mut Watching) {
    h.now += SLICE_US;
    if p.step(h) == Next::Yield && p.may_run_on(h) {
        p.run_on();
    }
}

/// The modem's image names the phone: its board, every key of the cover and the keyboard, the application engine's main
/// display and its card slot; and an import keeps it.
#[test]
fn the_modem_s_image_names_the_phone() {
    let img = identified(Path::new("final.nor"), &synthetic_die());
    assert_eq!((img.product.as_str(), img.whole_die), ("RA-2", true));
    assert_eq!(img.dsp, ["lle"]);
    let m = img.machine.as_ref().expect("its machine");
    assert_eq!(m.board_id, "ra2-r1");
    assert_eq!((m.face.lcd_w, m.face.lcd_h), (640, 200));
    assert_eq!((m.face.names.len(), m.face.key_count()), (103, 97), "{}", m.fitted);
    assert!(m.face.card_slot, "its card slot");
    assert!(ngfxe_app_shell::intake::Models::read().runs("RA-2"));
}

/// The driver opens the phone with an empty application engine: both nodes' media are the session's, the host has a
/// picture of each display, and it runs.
#[test]
fn the_driver_opens_it_with_an_empty_application_engine() {
    let dir = TempDir::new("two-nodes").expect("a scratch directory");
    let mut h = Watching::default();
    let launch = launch(Path::new("final.nor"), synthetic_die(), None, &dir);
    let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
    let media: Vec<String> = p.session().media().into_iter().map(|(s, _)| s.0).collect();
    assert_eq!(media, ["cmt.nor", DISK]);
    assert_eq!(h.sizes(), [(INNER, 640, 200), (COVER, 130, 130)]);
    let from = p.session().steps();
    for _ in 0..50 {
        slice(&mut p, &mut h);
    }
    assert!(p.session().steps() > from, "it stands still");
}

/// A memory card laid beside the image is in the application engine's slot as it was laid, and stays there as the phone
/// runs; with none laid the slot is empty.
#[test]
fn a_card_is_in_its_slot() {
    let card = ngfxe_card::Image::blank(ngfxe_card::SECTORS_32_MB).expect("a card");
    let dir = TempDir::new("two-nodes-card").expect("a scratch directory");
    for laid in [Some(card), None] {
        let mut h = Watching::default();
        let mut launch = launch(Path::new("final.nor"), synthetic_die(), None, &dir);
        let file = laid.as_ref().map(|c| (MediaSlot(CARD.to_owned()), Ok(c.to_file())));
        launch.inputs.media.extend(file);
        let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
        assert!(p.memory_card() == laid, "as it was laid");
        for _ in 0..50 {
            slice(&mut p, &mut h);
        }
        assert!(p.memory_card() == laid, "untouched by a phone that has not read it");
    }
}

/// The place of the position `id` in the list the phone's face has.
fn place(p: &Phone<TcpEndpoint>, id: &str) -> usize {
    p.session().poses().iter().position(|p| p.id == id).expect(id)
}

/// A start begins with the lid closed, which the first status tells already. Opened and closed again, its status tells
/// the position the machine has.
#[test]
fn a_start_begins_closed_and_the_driver_opens_and_closes_it() {
    let dir = TempDir::new("two-nodes-lid").expect("a scratch directory");
    let mut h = Watching::default();
    let launch = launch(Path::new("final.nor"), synthetic_die(), None, &dir);
    let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
    let [closed, open] = ["closed", "open"].map(|id| place(&p, id));
    assert_eq!((closed, h.first_pose, h.pose), (0, Some(Some(0)), Some(0)));
    slice(&mut p, &mut h);
    assert_eq!(
        (p.session().pose(), h.pose),
        (Some(closed), Some(0)),
        "from its first step"
    );
    for to in [open, closed] {
        p.command(PhoneCmd::Pose(to), &mut h);
        for _ in 0..50 {
            slice(&mut p, &mut h);
        }
        assert_eq!(h.pose, u32::try_from(to).ok());
    }
}

/// A phone started again with nobody touching it is in the position it was in, and its telephone stays off where it was
/// off: only a start from switched off switches it on.
#[test]
fn a_phone_started_again_is_as_it_was_left() {
    let dir = TempDir::new("two-nodes-left").expect("a scratch directory");
    for (pose, telephone, starting) in [(0, Some(false), None), (1, Some(true), Some(0)), (1, None, Some(0))] {
        let mut h = Watching::default();
        let mut launch = launch(Path::new("final.nor"), synthetic_die(), None, &dir);
        launch.left = Some(PhoneLeft {
            pose: Some(pose),
            telephone,
        });
        let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
        assert_eq!((h.first_pose, h.starting), (Some(Some(pose)), starting));
        slice(&mut p, &mut h);
        assert_eq!(p.session().pose(), usize::try_from(pose).ok());
    }
}

/// The start holds the power key from second 5 to 8, the machine's alone: the status names no key down, and a lid opened
/// before, during or after the press, or closed again in between, leaves it as it is.
#[test]
fn a_start_holds_the_power_key_whatever_the_lid_does() {
    const S: u64 = 1_000_000 / SLICE_US;
    let dir = TempDir::new("two-nodes-hold").expect("a scratch directory");
    let lids: [&[(u64, &str)]; 5] = [
        &[(0, "open")],
        &[(3, "open")],
        &[(6, "open")],
        &[(8, "open")],
        &[(3, "open"), (6, "closed"), (7, "open")],
    ];
    for moves in lids {
        let mut h = Watching::default();
        let launch = launch(Path::new("final.nor"), synthetic_die(), None, &dir);
        let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
        for n in 0..9 * S {
            for (_, id) in moves.iter().filter(|(at, _)| at * S == n) {
                let to = place(&p, id);
                p.command(PhoneCmd::Pose(to), &mut h);
            }
            slice(&mut p, &mut h);
            assert!(h.keys.is_empty(), "a key of the page's");
        }
        assert_eq!(h.power_key(), [(50, 80)], "{moves:?}");
        assert_eq!((h.telephone, h.starting.map(|n| n / 10)), (None, Some(13)), "it starts");
    }
}

/// A person's own press of the power key takes the place of the start's.
#[test]
fn a_person_s_press_of_the_power_key_ends_the_start_s() {
    let dir = TempDir::new("two-nodes-own-press").expect("a scratch directory");
    let mut h = Watching::default();
    let launch = launch(Path::new("final.nor"), synthetic_die(), None, &dir);
    let power = launch.face.names.iter().position(|n| n == "power");
    let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
    for down in [true, false] {
        p.command(PhoneCmd::Pointer { key: power, down }, &mut h);
        for _ in 0..50 {
            slice(&mut p, &mut h);
        }
    }
    assert_eq!(h.starting, None);
    for _ in 0..6_000_000 / SLICE_US {
        slice(&mut p, &mut h);
    }
    assert_eq!(h.power_key(), [(0, 2)], "the person's alone");
}

/// A phone of one shape gets no position at a start, and its telephone no press.
#[test]
fn a_phone_of_one_shape_starts_as_it_is() {
    let dir = TempDir::new("two-nodes-one-shape").expect("a scratch directory");
    let mut h = Watching::default();
    let launch = launch(Path::new("final.nor"), die_that_says(IDENTITY_7710), None, &dir);
    let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
    for _ in 0..6_000_000 / SLICE_US {
        slice(&mut p, &mut h);
    }
    assert_eq!((h.first_pose, h.starting), (Some(None), None));
    assert!(h.power_key().is_empty());
    let moved = h.log.iter().filter(|l| l.contains("position") || l.contains("pose"));
    assert_eq!(moved.collect::<Vec<_>>(), Vec::<&String>::new());
}

/// A snapshot comes back in the position it was taken in, not in the one a start begins in, and starts no telephone.
#[test]
fn a_snapshot_keeps_its_lid() {
    let dir = TempDir::new("two-nodes-lid-snapshot").expect("a scratch directory");
    let made = || launch(Path::new("final.nor"), synthetic_die(), None, &dir);
    let mut h = Watching::default();
    let mut p = Box::new(Phone::<TcpEndpoint>::open(made(), &mut h).unwrap());
    let open = place(&p, "open");
    p.command(PhoneCmd::Pose(open), &mut h);
    slice(&mut p, &mut h);
    p.command(PhoneCmd::SaveSnapshot, &mut h);
    slice(&mut p, &mut h);
    drop(p);
    let (name, taken) = h.snapshot.take().expect("a snapshot");
    let mut launch = made();
    launch.options.snapshots.restore = Some(HostPath(name));
    launch.inputs.restore = Some(Ok(taken));
    let mut h = Watching::default();
    let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
    assert_eq!(h.first_pose, Some(u32::try_from(open).ok()));
    slice(&mut p, &mut h);
    assert_eq!((p.session().pose(), h.starting), (Some(open), None));
}

/// Its face says that the power key switches the telephone alone, and not with the lid open; the status says nothing of
/// the telephone as long as the modem's software has told nothing, and never that the phone is switched off.
#[test]
fn its_telephone_is_switched_apart() {
    let dir = TempDir::new("two-nodes-telephone").expect("a scratch directory");
    let mut h = Watching::default();
    let launch = launch(Path::new("final.nor"), synthetic_die(), None, &dir);
    assert_eq!(launch.face.power_key, PowerKey::Telephone);
    let unanswered: Vec<(&str, Vec<&str>)> = launch
        .face
        .poses
        .iter()
        .map(|p| {
            let keys = p.unanswered.iter().map(|&k| launch.face.names[k].as_str());
            (p.id.as_str(), keys.collect())
        })
        .collect();
    assert_eq!(unanswered, [("closed", vec![]), ("open", vec!["power"])]);
    let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
    for _ in 0..50 {
        slice(&mut p, &mut h);
    }
    assert_eq!((p.session().telephone(), h.telephone), (None, None));
    assert_eq!((p.session().switched_off(), h.switched_off), (None, None));
}

/// The 7710 is switched off in the list its power key opens, which its status tells by its display: awake here, so
/// switched on. It tells nothing of the telephone alone.
#[test]
fn the_7710_tells_whether_it_is_switched_off() {
    let dir = TempDir::new("two-nodes-off").expect("a scratch directory");
    let mut h = Watching::default();
    let launch = launch(Path::new("final.nor"), die_that_says(IDENTITY_7710), None, &dir);
    assert_eq!(launch.face.power_key, PowerKey::List);
    let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
    for _ in 0..50 {
        slice(&mut p, &mut h);
    }
    assert_eq!((h.telephone, h.switched_off), (None, Some(false)));
}

/// A key goes down and up in the status, one past the 64th as well.
#[test]
fn the_status_tells_the_keys_down() {
    let dir = TempDir::new("two-nodes-keys").expect("a scratch directory");
    let mut h = Watching::default();
    let launch = launch(Path::new("final.nor"), synthetic_die(), None, &dir);
    let names = &launch.face.names;
    let button = names.iter().position(|n| n == "cba1").expect("a command button");
    let last = names.iter().rposition(|n| n.starts_with("kb-")).expect("a keyboard");
    assert!(last > 64, "{last}");
    let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
    for key in [button, last] {
        for down in [true, false] {
            p.command(PhoneCmd::Pointer { key: Some(key), down }, &mut h);
            for _ in 0..50 {
                slice(&mut p, &mut h);
            }
            let want: Vec<u16> = u16::try_from(key).into_iter().filter(|_| down).collect();
            assert_eq!(h.keys, want);
        }
    }
}

/// The computer's 5 presses the keyboard's while the phone is open, and the cover's once it is closed.
#[test]
fn the_computer_s_keys_press_the_keys_a_person_reaches() {
    let dir = TempDir::new("two-nodes-typed").expect("a scratch directory");
    let mut h = Watching::default();
    let launch = launch(Path::new("final.nor"), synthetic_die(), None, &dir);
    let key = |n: &str| launch.face.names.iter().position(|k| k == n).expect(n);
    let of = [("open", key("kb-5")), ("closed", key("5"))];
    let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
    let of = of.map(|(id, key)| (place(&p, id), key));
    let mut give = |c: PhoneCmd| {
        p.command(c, &mut h);
        for _ in 0..50 {
            slice(&mut p, &mut h);
        }
        h.keys.clone()
    };
    for (pose, key) in of {
        give(PhoneCmd::Pose(pose));
        for down in [true, false] {
            let keys = give(PhoneCmd::Key {
                code: Code::Digit5,
                mods: Mods::NONE,
                typed: None,
                down,
                repeat: false,
            });
            let want: Vec<u16> = u16::try_from(key).into_iter().filter(|_| down).collect();
            assert_eq!(keys, want, "position {pose}");
        }
    }
}

/// The 7710's main display takes a touch, none of the 9500's does. A finger that lands there, moves and lifts is one
/// touch of the phone's, where it landed.
#[test]
fn a_finger_reaches_the_touch_screen() {
    let face = |identity| {
        identified(Path::new("final.nor"), &die_that_says(identity))
            .machine
            .unwrap()
            .face
    };
    assert_eq!(face(IDENTITY).touch_screen(), None);
    let glass = face(IDENTITY_7710).touch_screen().expect("a touch screen");
    assert_eq!(glass, INNER);

    let dir = TempDir::new("two-nodes-touch").expect("a scratch directory");
    let mut h = Watching::default();
    let launch = launch(Path::new("final.nor"), die_that_says(IDENTITY_7710), None, &dir);
    let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
    assert_eq!(h.sizes(), [(glass, 640, 320)]);
    for (x, y, down) in [(320, 160, true), (330, 170, true), (330, 170, false)] {
        p.command(
            PhoneCmd::Touch(Touch {
                display: glass,
                x,
                y,
                down,
            }),
            &mut h,
        );
        for _ in 0..50 {
            slice(&mut p, &mut h);
        }
    }
    let told: Vec<&str> = h
        .log
        .iter()
        .filter_map(|l| l.find(" touch ").map(|at| &l[at..]))
        .collect();
    assert_eq!(told, [" touch at (320,160)", " touch ends"]);
}

/// The captures a phone keeps against a failure: one node four, two nodes with a large memory two, twice as far apart.
#[test]
fn a_phone_of_two_nodes_keeps_fewer_captures() {
    for (two, want) in [
        (true, " every 200000000 steps, 1/2 slot(s)"),
        (false, " every 100000000 steps, 1/4 slot(s)"),
    ] {
        let dir = TempDir::new("two-nodes-ring").expect("a scratch directory");
        let mut h = Watching::default();
        let mut launch = launch(Path::new("final.nor"), synthetic_die(), None, &dir);
        if !two {
            // the test program alone, on a board of one node
            launch.options.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
            launch.options.board.id = Some(String::from("rm37"));
            launch.inputs.image = Some(Ok(synthetic::synthetic_image()));
            launch.inputs.erased.clear();
            launch.face = Face::default();
        }
        let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
        p.close(&mut h);
        let line = h
            .log
            .iter()
            .find(|l| l.starts_with("rewind "))
            .expect("the ring's line");
        assert!(line.contains(want), "{line}");
    }
}

/// The driver runs the phone from its two files, its lid opened at once, until its application engine draws on the main
/// display, which its software switches off when the lid is closed and on again when it is opened.
#[test]
fn the_driver_runs_the_9500_from_its_two_files() {
    let Some(die) = support::die_of(BUILD, "the driver runs the 9500") else {
        return;
    };
    let read = |p: &Path| std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let (nor, disk) = (read(&die), read(&die.with_extension("nand")));
    let dir = TempDir::new("two-nodes-die").expect("a scratch directory");
    let mut h = Watching::default();
    let mut p = Box::new(Phone::<TcpEndpoint>::open(launch(&die, nor, Some(disk), &dir), &mut h).unwrap());
    let open = place(&p, "open");
    p.command(PhoneCmd::Pose(open), &mut h);
    while !h.drawn(INNER) && h.now < FIRST_PICTURE_S * 1_000_000 {
        slice(&mut p, &mut h);
    }
    eprintln!(
        "{} steps, {} frames handed on, the first picture at {} ms",
        p.session().steps(),
        h.frames,
        h.last[&INNER].0.guest_us / 1_000
    );
    assert_eq!(h.sizes()[0], (INNER, 640, 200));
    assert!(h.drawn(INNER), "one colour after {FIRST_PICTURE_S} s");

    // its software takes the lid once it is up
    for _ in 0..ON_S * 1_000_000 / SLICE_US {
        slice(&mut p, &mut h);
    }
    eprintln!("up: power, display light, keypad light {:?}", h.light);
    let rests = p.session().mcu_asleep_share();
    eprintln!("the busier processor slept {rests:?} per mille of the last second");
    for (to, drawn) in [(place(&p, "closed"), false), (place(&p, "open"), true)] {
        p.command(PhoneCmd::Pose(to), &mut h);
        let until = h.now + LID_S * 1_000_000;
        while h.drawn(INNER) != drawn && h.now < until {
            slice(&mut p, &mut h);
        }
        eprintln!("position {to}: power, display light, keypad light {:?}", h.light);
        assert_eq!(
            (h.pose, h.drawn(INNER)),
            (u32::try_from(to).ok(), drawn),
            "in {LID_S} s"
        );
    }
    p.close(&mut h);
    for line in h.log.iter().filter(|l| l.starts_with("rewind ")) {
        eprintln!("{line}");
    }
}
