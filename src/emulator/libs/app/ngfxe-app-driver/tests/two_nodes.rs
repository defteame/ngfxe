// SPDX-License-Identifier: MPL-2.0

//! A phone of two nodes in the app (the `upp-omap1` feature): the 9500, whose modem starts from its NOR and whose
//! application engine from the DiskOnChip beside it. On the synthetic test program under the identity block its modem's
//! image has (no firmware byte in git) the shell names the phone, its keys, its card slot and its display, and the
//! driver opens it with its DiskOnChip erased; the 7710 likewise, whose main display takes a touch. On the 9500's own
//! die, both files of it, the driver runs it until its application engine draws, and either phone's files are read
//! while it starts; those skip loudly without the die, and fail instead under `NGFXE_REQUIRE_CORPUS`.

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

use ngfxe_app_driver::driver::{
    FilesFeed, FrameHeader, Given, Host, Job, Launch, Next, PageEvent, Persist, Phone, Ports,
};
use ngfxe_app_model::command::PhoneCmd;
use ngfxe_app_model::keycode::{Code, Mods};
use ngfxe_app_model::keymap::KeyMap;
use ngfxe_app_model::options::BuzzerChoice;
use ngfxe_app_model::pen::Touch;
use ngfxe_app_model::threads::{Computer, Lent, Parts, Threads, Why, parts_of};
use ngfxe_app_proto::face::{Face, PowerKey};
use ngfxe_app_proto::library::PhoneLeft;
use ngfxe_app_shell::image::{PhoneImage, identify_file};
use ngfxe_card::images;
use ngfxe_card::volumes::{self, UNIT};
use ngfxe_emu_proto::common::{HostPath, MediaSlot};
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_session::{SessionInputs, Spawner};
use ngfxe_emu_testkit::synthetic;
use ngfxe_fw_media::{Media, Rom};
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

/// How long a phone starts while its files are read, and how often they are, seconds of the wall's.
const READ_S: (u64, u64) = (40, 3);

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

/// The 9500's synthetic die whose modem tells the application engine of its telephone as Nokia's software does
/// (`ngfxe_node_upp::telephone`): off as it comes up, and on a few seconds later where `on`.
fn die_that_tells(on: bool) -> Vec<u8> {
    /// Where the program lies in the die, its table behind it.
    const AT: usize = 0x1000;
    // each entry of the table is written to the inter-processor port and waited after; one at no register is a wait of
    // its own, or with none the end
    let program: [u32; 15] = [
        0xE59F_4030, // ldr   r4, [pc, #0x30]   the port
        0xE28F_1030, // add   r1, pc, #0x30     the table
        0xE0D1_20B2, // next: ldrh r2, [r1], #2
        0xE0D1_30B2, // ldrh  r3, [r1], #2
        0xE352_0000, // cmp   r2, #0
        0x0A00_0004, // beq   wait
        0xE184_30B2, // strh  r3, [r4, r2]
        0xE3A0_5B01, // mov   r5, #0x400
        0xE255_5001, // spin: subs r5, r5, #1
        0x1AFF_FFFD, // bne   spin
        0xEAFF_FFF6, // b     next
        0xE1B0_5803, // wait: movs r5, r3, lsl #16
        0x1AFF_FFFA, // bne   spin
        0xEAFF_FC71, // b     0x200             the synthetic program
        0x0601_0500,
    ];
    // the port on at 1 Mbit/s, as the 9500's driver sets it up; its data register takes a byte in the high half
    let set_up: [(u16, u16); 6] = [
        (0x72, 0x0004),
        (0x72, 0x0002),
        (0x74, 0x0001),
        (0x8A, 0x0006),
        (0x76, 0xA001),
        (0x74, 0x0004),
    ];
    let told = |state: u8| {
        let message = [
            0x28, 0x00, 0x0C, 0x36, 0, 0, 0, 0x15, 6, 0, 0x4A, 0x2F, 0, 0xC0, state, 0x04,
        ];
        message.map(|b| (0x7A, u16::from(b) << 8))
    };
    let mut table = set_up.to_vec();
    table.extend(told(0x0A));
    if on {
        table.push((0, 0x80));
        table.extend(told(0x01));
    }
    table.push((0, 0));

    let mut die = synthetic_die();
    let mut put = |at: usize, bytes: &[u8]| die[at..at + bytes.len()].copy_from_slice(bytes);
    // its start: b AT
    put(0x100, &0xEA00_03BE_u32.to_be_bytes());
    let code: Vec<u8> = program.iter().flat_map(|w| w.to_be_bytes()).collect();
    put(AT, &code);
    let table: Vec<u8> = table
        .iter()
        .flat_map(|(at, v)| [at.to_be_bytes(), v.to_be_bytes()].concat())
        .collect();
    put(AT + code.len(), &table);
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
    /// The folder's log, which has each line at once (the page has it with the next status).
    log: Vec<String>,
    /// What the page was told in a notice.
    notices: Vec<String>,
    /// The last snapshot written: its path and its bytes.
    snapshot: Option<(String, Vec<u8>)>,
    /// The phone's drive as the reader of its files has it, and what was handed over of it each time: whether whole,
    /// and how many units.
    drive: Vec<u8>,
    handed: Vec<(bool, usize)>,
    /// What the phone starts from, each time it was handed over.
    images: Vec<Vec<u8>>,
    /// The computer it runs on, and how many of the threads that one lent have ended.
    computer: Option<Computer>,
    lost: u8,
}

impl Watching {
    /// Each display's number and size, of its last frame.
    fn sizes(&self) -> Vec<(u8, u16, u16)> {
        self.last.iter().map(|(n, (h, _))| (*n, h.width, h.height)).collect()
    }

    /// The log's lines on the phone's threads.
    fn threads(&self) -> Vec<&str> {
        let all = self.log.iter().map(String::as_str);
        all.filter(|l| l.starts_with("threads ")).collect()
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
            PageEvent::Notice(n) => self.notices.push(n.text),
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
    fn files(&mut self, f: &FilesFeed<'_>) {
        let f = match f {
            FilesFeed::Flash(f) => f,
            FilesFeed::Images(v) => {
                self.images.push(v.bytes());
                return;
            }
            _ => return,
        };
        self.handed.push((f.whole, f.blocks.len()));
        if f.whole {
            self.drive.clear();
            self.drive.extend(f.blocks.iter().flat_map(|b| f.memory.block(*b)));
        } else {
            for b in f.blocks.iter() {
                self.drive[b * UNIT..][..UNIT].copy_from_slice(f.memory.block(*b));
            }
        }
    }
    fn job(&mut self, job: Job) {
        match job {
            Job::Snapshot { path, bytes, .. } => self.snapshot = Some((path, bytes)),
            Job::Log { lines, .. } => self.log.extend(lines),
            _ => {}
        }
    }
    fn download(&mut self, _name: &str, _bytes: Vec<u8>) {}
    fn storage_waits(&self) -> bool {
        false
    }
    fn threads_most(&mut self, parts: Parts, _core: Option<&Spawner>) -> u8 {
        self.computer.map_or(parts.count, |c| c.most(parts))
    }
    fn threads_lent(&self, parts: Parts, lost: u8) -> Lent {
        self.computer
            .map_or(Lent::NONE, |c| c.lent(parts).less(lost.max(self.lost)))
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
        moment: None,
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

/// On computers of 1 to 8 processors as many of the parts its nodes offer have a thread of their own as the computer
/// lends, the others stay on the main one for the whole run, and the log says it once; again where a thread ends.
#[test]
fn it_runs_on_as_many_threads_as_the_computer_has_cores_for() {
    let dir = TempDir::new("two-nodes-threads").expect("a scratch directory");
    for cores in [1, 3, 4, 6, 8] {
        for fixed in [None, Some(1), Some(2), Some(3)] {
            let computer = Computer {
                cores,
                fixed,
                several: true,
            };
            let mut h = Watching {
                computer: Some(computer),
                ..Watching::default()
            };
            let launch = launch(Path::new("final.nor"), synthetic_die(), None, &dir);
            let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
            let parts = parts_of(&p.session().app_speed());
            assert!(p.session().joined());
            let n = u8::try_from(parts.len()).unwrap();
            let lent = computer.lent(Parts { count: n, joined: true });
            for (i, name) in parts.iter().enumerate() {
                let set: Vec<bool> = p
                    .session()
                    .speed()
                    .iter()
                    .filter(|(s, _)| s == name)
                    .map(|(_, on)| *on)
                    .collect();
                assert_eq!(set, [i < usize::from(lent.beside)], "{name} on {computer:?}");
            }
            let first = Threads::new(n, lent).line();
            assert_eq!(h.threads(), [first.as_str()], "{computer:?}");
            for _ in 0..100 {
                slice(&mut p, &mut h);
            }
            assert_eq!(h.threads(), [first.as_str()], "said once");
            h.lost = 1;
            for _ in 0..100 {
                slice(&mut p, &mut h);
            }
            let mut said = vec![first];
            if lent.beside != 0 {
                let beside = lent.beside - 1;
                said.push(Threads::new(n, Lent { beside, why: Why::Lost }).line());
            }
            assert_eq!(h.threads(), said, "{computer:?}");
            p.command(PhoneCmd::Close, &mut h);
            assert_eq!(h.threads(), said, "the end says nothing new");
        }
    }
}

/// With three threads fixed and its switch given by name the engine's DSP stays on the main one, as with two, and the log
/// says so.
#[test]
fn three_threads_are_two_for_the_engine_s_dsp_stays_on_the_main_one() {
    let dir = TempDir::new("two-nodes-three").expect("a scratch directory");
    for fixed in [2, 3] {
        let mut h = Watching {
            computer: Some(Computer {
                cores: 8,
                fixed: Some(fixed),
                several: true,
            }),
            ..Watching::default()
        };
        let mut launch = launch(Path::new("final.nor"), synthetic_die(), None, &dir);
        launch.inputs.speed = vec![(String::from("app-two-cores"), true)];
        let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
        slice(&mut p, &mut h);
        let set = |name| p.session().speed().iter().any(|(s, on)| s == name && *on);
        assert_eq!(["two-cores", "app-two-cores"].map(set), [true, false], "{fixed}");
        assert_eq!(
            h.threads(),
            ["threads   2 of 3: the engine's DSP runs on the main thread"],
            "{fixed}"
        );
    }
}

/// The files of a phone whose drive is still to be made: one erased unit, handed over once.
#[test]
fn a_drive_not_made_yet_is_an_erased_unit() {
    let dir = TempDir::new("two-nodes-unmade").expect("a scratch directory");
    let mut h = Watching::default();
    let launch = launch(Path::new("final.nor"), synthetic_die(), None, &dir);
    let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
    for _ in 0..2 {
        assert!(p.read_files(&mut h));
        // past the time between two reads
        for _ in 0..3_000_000 / SLICE_US {
            slice(&mut p, &mut h);
        }
    }
    assert!(h.drive == vec![0xFF; UNIT], "{} bytes", h.drive.len());
    assert_eq!(h.handed.iter().filter(|(whole, _)| *whole).count(), 1, "{:?}", h.handed);
    assert!(
        h.handed.len() > 1 && h.handed[1..].iter().all(|(_, n)| *n == 0),
        "{:?}",
        h.handed
    );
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

/// The 9500 on the die `bytes`, left open with its telephone off, run until its modem has told that; and the command
/// that switches the telephone on.
fn left_off(bytes: Vec<u8>, dir: &TempDir) -> (Box<Phone<TcpEndpoint>>, Watching, PhoneCmd) {
    let mut launch = launch(Path::new("final.nor"), bytes, None, dir);
    let key = launch
        .face
        .names
        .iter()
        .position(|n| n == "power")
        .expect("its power key");
    launch.left = Some(PhoneLeft {
        pose: Some(1),
        telephone: Some(false),
    });
    let mut h = Watching::default();
    let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
    runs(&mut p, &mut h, 1_000, |h| h.telephone.is_some());
    assert_eq!((h.telephone, h.pose, h.starting), (Some(false), Some(1), None));
    (p, h, PhoneCmd::TelephoneOn { key })
}

/// Runs the phone until `end`, at most `ms` of the wall's: how many of them.
fn runs(p: &mut Phone<TcpEndpoint>, h: &mut Watching, ms: u64, end: impl Fn(&Watching) -> bool) -> u64 {
    let from = h.now;
    while !end(h) && h.now < from + ms * 1_000 {
        slice(p, h);
    }
    (h.now - from) / 1_000
}

/// *Switch the telephone on* with the lid open, where the phone leaves its power key unanswered: the lid is closed, the
/// key held as long as the board says, and the lid open again once the modem says that the telephone is on. One that is
/// on stays on.
#[test]
fn a_telephone_switched_on_with_the_lid_open_leaves_it_open() {
    let dir = TempDir::new("two-nodes-telephone-on").expect("a scratch directory");
    let (mut p, mut h, on) = left_off(die_that_tells(true), &dir);
    p.command(on.clone(), &mut h);
    slice(&mut p, &mut h);
    assert_eq!(
        (h.telephone, h.pose, h.starting),
        (None, Some(0), None),
        "not off: it comes on"
    );
    // once more while it goes on: nothing more
    p.command(on.clone(), &mut h);
    let took = runs(&mut p, &mut h, 20_000, |h| h.pose == Some(1));
    assert!((3_900..20_000).contains(&took), "{took} ms");
    assert_eq!((h.telephone, h.power_key().len()), (Some(true), 1));
    let (down, up) = h.power_key()[0];
    assert!((29..=31).contains(&(up - down)), "{down} to {up}, tenths of a second");
    p.command(on, &mut h);
    runs(&mut p, &mut h, 2_000, |_| false);
    assert_eq!((h.telephone, h.pose, h.power_key().len()), (Some(true), Some(1), 1));
    assert!(h.keys.is_empty() && h.notices.is_empty(), "{:?}", h.notices);
}

/// A telephone that does not come on is given up within a minute: the lid is open again, the status says that the
/// telephone is off, and a notice that it did not come on.
#[test]
fn a_telephone_that_does_not_come_on_is_told_of_and_the_lid_is_open_again() {
    let dir = TempDir::new("two-nodes-telephone-stays-off").expect("a scratch directory");
    let (mut p, mut h, on) = left_off(die_that_tells(false), &dir);
    p.command(on, &mut h);
    slice(&mut p, &mut h);
    let took = runs(&mut p, &mut h, 70_000, |h| h.telephone.is_some());
    assert!((50_000..=60_000).contains(&took), "{took} ms");
    runs(&mut p, &mut h, 100, |_| false);
    assert_eq!((h.telephone, h.pose), (Some(false), Some(1)));
    assert!(
        h.power_key().iter().all(|(down, up)| (29..=31).contains(&(up - down))),
        "{:?}",
        h.power_key()
    );
    assert_eq!(h.notices, ["The telephone did not switch on. Try again in a minute."]);
}

/// A lid the person moves while the telephone is being switched on stays where they put it, and the key comes up: the
/// phone is in their hands.
#[test]
fn a_lid_moved_while_the_telephone_is_switched_on_stays() {
    let dir = TempDir::new("two-nodes-telephone-taken").expect("a scratch directory");
    let (mut p, mut h, on) = left_off(die_that_tells(false), &dir);
    p.command(on, &mut h);
    runs(&mut p, &mut h, 1_500, |_| false);
    p.command(PhoneCmd::Pose(1), &mut h);
    runs(&mut p, &mut h, 20_000, |_| false);
    assert_eq!((h.telephone, h.pose), (Some(false), Some(1)));
    let [(down, up)] = h.power_key()[..] else {
        panic!("{:?}", h.power_key());
    };
    assert!((9..=11).contains(&(up - down)), "{down} to {up}");
    assert!(h.notices.is_empty(), "{:?}", h.notices);
}

/// Nothing is pressed where the modem has not told of the telephone: the key would switch one that is on off. A phone
/// whose key switches it whole has its key held as *Switch on or off* does.
#[test]
fn a_telephone_nobody_knows_of_is_left_alone() {
    let dir = TempDir::new("two-nodes-telephone-untold").expect("a scratch directory");
    for (die, name, left, presses) in [
        (synthetic_die(), "final.nor", Some(Some(false)), 0),
        (die_that_says(IDENTITY_7710), "final.nor", None, 1),
    ] {
        let mut launch = launch(Path::new(name), die, None, &dir);
        let key = launch
            .face
            .names
            .iter()
            .position(|n| n == "power")
            .expect("its power key");
        launch.left = left.map(|telephone| PhoneLeft {
            pose: Some(1),
            telephone,
        });
        let mut h = Watching::default();
        let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
        runs(&mut p, &mut h, 2_000, |_| false);
        let (pose, before) = (h.pose, h.power_key().len());
        p.command(PhoneCmd::TelephoneOn { key }, &mut h);
        runs(&mut p, &mut h, 8_000, |_| false);
        assert_eq!(
            (h.pose, h.power_key().len() - before),
            (pose, presses),
            "{:?}",
            h.power_key()
        );
    }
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

/// One pressed before the phone's first step presses the key of the position the start begins in.
#[test]
fn a_key_before_the_first_step_is_one_of_the_position_the_start_begins_in() {
    let dir = TempDir::new("two-nodes-early").expect("a scratch directory");
    for (left, name) in [(None, "5"), (Some(0), "5"), (Some(1), "kb-5")] {
        let mut h = Watching::default();
        let mut launch = launch(Path::new("final.nor"), synthetic_die(), None, &dir);
        launch.left = left.map(|pose| PhoneLeft {
            pose: Some(pose),
            telephone: Some(false),
        });
        let key = launch.face.names.iter().position(|n| n == name).expect(name);
        let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
        for down in [true, false] {
            let pressed = PhoneCmd::Key {
                code: Code::Digit5,
                mods: Mods::NONE,
                typed: None,
                down,
                repeat: false,
            };
            p.command(pressed, &mut h);
            for _ in 0..50 {
                slice(&mut p, &mut h);
            }
            let want: Vec<u16> = u16::try_from(key).into_iter().filter(|_| down).collect();
            assert_eq!(h.keys, want, "left in {left:?}");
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

/// A fast start ends at the first touch of the pen and the first press of a command button, as at any key's. The lid opened
/// or closed meanwhile leaves it as it is.
#[test]
fn a_touch_or_a_command_button_ends_a_fast_start_and_the_lid_does_not() {
    let dir = TempDir::new("two-nodes-fast").expect("a scratch directory");
    for identity in [IDENTITY, IDENTITY_7710] {
        let mut h = Watching::default();
        let mut launch = launch(Path::new("final.nor"), die_that_says(identity), None, &dir);
        launch.fast_start = Some(0);
        let glass = launch.face.touch_screen();
        let button = launch.face.names.iter().position(|n| n == "cba1");
        let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
        let mut over_after = |c: PhoneCmd| {
            p.command(c, &mut h);
            for _ in 0..10 {
                slice(&mut p, &mut h);
            }
            h.log.iter().any(|l| l.starts_with("fast start  over at "))
        };
        let ends = if let Some(display) = glass {
            PhoneCmd::Touch(Touch {
                display,
                x: 320,
                y: 160,
                down: true,
            })
        } else {
            for pose in [1, 0, 1] {
                assert!(!over_after(PhoneCmd::Pose(pose)), "the lid in position {pose}");
            }
            PhoneCmd::Pointer {
                key: Some(button.expect("a command button")),
                down: true,
            }
        };
        assert!(over_after(ends.clone()), "{ends:?}");
    }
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
/// display, which its software switches off when the lid is closed and on again when it is opened. The start switches its
/// telephone on all the same; switched off by its key, it comes on where a person asks for it.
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
    // the start's press switched its telephone on, though the lid was open by then
    assert_eq!((p.session().telephone(), h.telephone), (Some(true), Some(true)));
    // a person switches it off, the lid closed and the key held as long
    let (power, t) = p.session().telephone_start().expect("its power key");
    let key = usize::from(power.0);
    let closed = place(&p, "closed");
    p.command(PhoneCmd::Pose(closed), &mut h);
    runs(&mut p, &mut h, 1_000, |_| false);
    for (down, ms) in [(true, u64::from(t.hold_ms)), (false, 1_000)] {
        p.command(PhoneCmd::Pointer { key: Some(key), down }, &mut h);
        runs(&mut p, &mut h, ms, |_| false);
    }
    runs(&mut p, &mut h, 10_000, |h| h.telephone == Some(false));
    assert_eq!(h.telephone, Some(false), "{:?}", h.power_key());
    p.command(PhoneCmd::Pose(open), &mut h);
    runs(&mut p, &mut h, LID_S * 1_000, |h| h.pose == Some(1) && h.drawn(INNER));
    assert_eq!((h.pose, h.drawn(INNER)), (Some(1), true));
    // it comes on where a person asks for it with the lid open, and the lid is open again
    p.command(PhoneCmd::TelephoneOn { key }, &mut h);
    slice(&mut p, &mut h);
    assert_eq!((h.telephone, h.pose), (None, u32::try_from(place(&p, "closed")).ok()));
    let took = runs(&mut p, &mut h, 70_000, |h| h.telephone.is_some());
    eprintln!("the telephone is on after {took} ms: {:?}", h.power_key());
    assert_eq!(h.telephone, Some(true));
    runs(&mut p, &mut h, LID_S * 1_000, |h| h.pose == Some(1) && h.drawn(INNER));
    assert_eq!((h.telephone, h.pose, h.drawn(INNER)), (Some(true), Some(1), true));
    p.close(&mut h);
    for line in h.log.iter().filter(|l| l.starts_with("rewind ")) {
        eprintln!("{line}");
    }
}

/// Each phone's drive is read while it starts: what was handed over of it is the drive on its DiskOnChip, its files
/// read, and the machine is, byte for byte, the one of a start in which nobody asked.
#[test]
fn a_starting_phone_s_files_are_read_and_nothing_of_it_changes() {
    for build in [BUILD, "rm12-v02300"] {
        let Some(die) = support::die_of(build, "a starting phone's files are read") else {
            continue;
        };
        let read = |p: &Path| std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        let (nor, disk) = (read(&die), read(&die.with_extension("nand")));
        let start = |asks: bool| {
            let dir = TempDir::new("two-nodes-files").expect("a scratch directory");
            let mut h = Watching::default();
            let launch = launch(&die, nor.clone(), Some(disk.clone()), &dir);
            let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
            for _ in 0..READ_S.0 / READ_S.1 {
                assert!(!asks || p.read_files(&mut h));
                for _ in 0..READ_S.1 * 1_000_000 / SLICE_US {
                    slice(&mut p, &mut h);
                }
            }
            p.command(PhoneCmd::SaveSnapshot, &mut h);
            assert!(!asks || p.read_files(&mut h));
            let now = p.session().disk().expect("its DiskOnChip");
            (h, now, p.session().steps())
        };
        let (asked, now, steps) = start(true);
        let (whole, units) = (
            asked.handed[0].1,
            asked.handed.iter().skip(1).map(|(_, n)| n).sum::<usize>(),
        );
        let m = Media::open(&asked.drive).expect("its files");
        eprintln!(
            "{build}: {whole} units, {units} more in {} hand-overs; {} files and folders, {:?} bytes; {} listed",
            asked.handed.len() - 1,
            m.nodes().len(),
            m.volume_space().expect("how full it is"),
            m.entries().len()
        );
        assert!(asked.drive == volumes::drive(&now), "the drive as it is now");
        // what it starts from, once: its ROM's drive
        let images = images::volume(&now).expect("its images").bytes();
        assert!(asked.images == [images], "handed over {} times", asked.images.len());
        let rom = Rom::of_images(asked.images[0].clone());
        let files = || rom.nodes().iter().filter(|n| !n.is_folder);
        let bytes: u64 = files().map(|n| u64::from(n.size)).sum();
        eprintln!(
            "{build}: Z: has {} files in {} folders, {bytes} bytes",
            files().count(),
            rom.nodes().len() - files().count()
        );
        assert!(rom.whole() && files().count() > 1000);
        for n in files() {
            let there = rom.bytes(n, &[]).map(|b| b.len());
            assert_eq!(there, Some(n.size as usize), "{}", n.path());
        }
        assert!(units > 0, "the phone wrote nothing");
        let (alone, there, to) = start(false);
        assert!(alone.handed.is_empty());
        assert_eq!((to, there == now), (steps, true), "the same steps, the same chip");
        let snapshot = asked.snapshot.as_ref().map(|(_, bytes)| bytes);
        assert!(snapshot.is_some(), "no snapshot");
        assert!(
            snapshot == alone.snapshot.as_ref().map(|(_, bytes)| bytes),
            "the same machine"
        );
    }
}
