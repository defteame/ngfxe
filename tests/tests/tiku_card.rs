// SPDX-License-Identifier: MPL-2.0

//! The 6230's memory card by the phone's own menus, on 05.50's die from the factory's cache (`final.nor` and `final.nand`),
//! skipped without one. Needs `--features tiku`. No firmware byte is kept.
//!
//! - a card nobody formatted: the Gallery lists it, *Format mem. card* formats it, and *Move* puts one of the phone's own pictures on
//!   it, which reads back here whole, every sector of it one the factory's content has; the machine saved before the move and
//!   loaded again makes the same card, sector for sector;
//! - a card made here with a picture and a tune on it: the Gallery opens the picture and plays the tune;
//! - a card made here with an MP3 whose first frame is an Info frame, as LAME writes it: the Music player plays it, its time
//!   running and its tone heard;
//! - the apps' driver keeping the same move, from the machine saved before it: the keep after the move hands the reader of the
//!   files the NAND's blocks that changed, the host the NAND's file whole and the card's changed pieces for its file's end, each
//!   once, and the next keep nothing;
//! - the menu's shortcut window, a blank card in: Menu, 6 and a 3 soon after open the Music player (its note that the card
//!   has no music), and a 3 once the Media list is open starts a number at the idle screen.

#![allow(
    clippy::large_stack_frames,
    reason = "a trial: a session's options and inputs on the test thread's stack"
)]

use std::path::Path;

use ngfxe_app_driver::driver::{FilesFeed, FrameHeader, Host, Job, Launch, Next, PageEvent, Persist, Phone, Ports};
use ngfxe_app_files::PhoneTime;
use ngfxe_app_files::card::{Given, Image, SECTORS_32_MB, new_card};
use ngfxe_app_model::command::PhoneCmd;
use ngfxe_app_model::keymap::KeyMap;
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{HostPath, MediaSlot};
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::SessionInputs;
use ngfxe_fw_media::Card;
use ngfxe_fw_media::card::Unread;
use ngfxe_media::Kind;
use ngfxe_tests::session::{Driven, sections_differing};

const BUILD: &str = "rh12-v0550";
/// A key's hold, `ngfxe run`'s default.
const HOLD: u64 = 3_000_000;
/// The idle screen's FNV-1a 64 over its RGB888 rows, as the phone shows it with a card in and the session's network: it comes
/// at step 400 M on behaviour 12 and stays \[C:run: 05.50 on its first-boot die, behaviour 12, to 1.5 G\].
const IDLE_FNV: u64 = 0xDA19_9047_C10E_D33E;
/// How far the phone runs looking for its idle screen: well past where the node's clock brings it (about 397 M on behaviour
/// 12, 281 M before it).
const IDLE_BY: u64 = 1_500_000_000;
/// How long the idle screen stands before a walk begins, so the phone takes its keys (the walks began 39 M past it on
/// behaviour 11) \[C:run\].
const IDLE_SETTLE: u64 = 40_000_000;

/// The phone with `card` in its slot, at its idle screen; `None` without a die.
fn phone(test: &str, card: &Image) -> Option<(Driven, Vec<u8>)> {
    let die = ngfxe_tests::die_or_skip(test, BUILD)?;
    let nand = std::fs::read(die.with_extension("nand")).expect("the NAND beside the die");
    let mut d = Driven::open(test, Path::new(&die), |o, i| {
        o.run.interactive = true;
        for (slot, bytes) in [("tiku.nand", nand.clone()), ("tiku.mmc", card.to_file())] {
            i.media.push((MediaSlot(slot.to_owned()), Ok(bytes)));
        }
    });
    to_idle(&mut d, test);
    Some((d, nand))
}

/// The main display's picture, its FNV-1a 64.
fn screen_fnv(d: &Driven) -> u64 {
    d.s.frames().first().map_or(0, |f| ngfxe_digest::fnv::fnv1a64_of(f.rgb))
}

/// Runs the phone until its idle screen ([`IDLE_FNV`]) and [`IDLE_SETTLE`] more, wherever its clock brings that: the step
/// the idle screen came at.
fn to_idle(d: &mut Driven, test: &str) -> u64 {
    let mut seen: Vec<(u64, u64)> = Vec::new();
    while d.s.steps() < IDLE_BY {
        let to = d.s.steps() + 2_000_000;
        d.run_to(to);
        let fnv = screen_fnv(d);
        if fnv == IDLE_FNV {
            let at = d.s.steps();
            d.run_to(at + IDLE_SETTLE);
            return at;
        }
        if seen.last().is_none_or(|(_, last)| *last != fnv) {
            seen.push((d.s.steps(), fnv));
        }
    }
    panic!("{test}: no idle screen by step {IDLE_BY}; the screens, each from the step it was first seen: {seen:x?}")
}

/// How long the screen stands still before a walk's next key: what the last one asked is drawn by then.
const STILL: u64 = 6_000_000;

/// Presses each key, then lets the phone work for at least as many million steps and on until its screen has stood still for
/// [`STILL`] (at most five times as long in all), so a slower clock makes the walk wait longer rather than press too soon.
fn walk(d: &mut Driven, keys: &[(&str, u64)]) {
    for (key, then) in keys {
        d.press(key, HOLD);
        let least = d.s.steps() + then * 1_000_000;
        let most = d.s.steps() + then * 5_000_000;
        let (mut last, mut since) = (screen_fnv(d), d.s.steps());
        while d.s.steps() < least || (d.s.steps() - since < STILL && d.s.steps() < most) {
            let to = d.s.steps() + 1_000_000;
            d.run_to(to);
            let now = screen_fnv(d);
            if now != last {
                (last, since) = (now, d.s.steps());
            }
        }
    }
}

fn card_of(d: &Driven) -> Image {
    d.s.memory_card().expect("a card in the slot")
}

/// From the idle screen into the Gallery, whose first row is the memory card.
const TO_GALLERY: [(&str, u64); 3] = [("select", 12), ("5", 8), ("select", 32)];

#[test]
fn the_phone_formats_a_card_and_moves_a_picture_onto_it() {
    let test = "tiku_card (format and move)";
    let blank = Image::blank(SECTORS_32_MB).unwrap();
    let Some((mut d, nand)) = phone(test, &blank) else {
        return;
    };
    walk(&mut d, &TO_GALLERY);
    assert_eq!(Card::open(&card_of(&d)).unwrap_err(), Unread::Blank);
    // Options, the fourth of them, and two questions answered with the left key
    walk(
        &mut d,
        &[
            ("lsk", 12),
            ("down", 7),
            ("down", 7),
            ("down", 7),
            ("select", 15),
            ("lsk", 15),
            ("lsk", 60),
        ],
    );
    let formatted = Card::open(&card_of(&d)).expect("a volume the phone made");
    assert!(formatted.entries().is_empty() && formatted.space().0 == 0);
    // Graphics, its first picture, Options, Move, and the card as the place
    walk(
        &mut d,
        &[
            ("down", 7),
            ("down", 7),
            ("down", 7),
            ("down", 7),
            ("select", 25),
            ("down", 12),
            ("lsk", 15),
            ("down", 10),
            ("down", 10),
            ("select", 30),
        ],
    );
    d.command(Command::SaveSnapshot);
    let before = d.saves.last().cloned().expect("a snapshot").1;
    let at = d.s.steps();
    the_driver_keeps_the_move(test, &blank, &nand, (&before, at));
    let mut ends = Vec::new();
    for _ in 0..2 {
        walk(&mut d, &[("select", 100)]);
        d.command(Command::SaveSnapshot);
        ends.push((card_of(&d), d.saves.last().cloned().expect("a snapshot").1));
        d.command(Command::LoadSnapshot(before.clone()));
        assert_eq!(d.s.steps(), at, "back before the move");
    }
    let [(card, first), (again, second)] = &ends[..] else {
        unreachable!()
    };
    assert!(card == again, "the same card, sector for sector");
    // a run after a load counts more key presses than the first did, with no card in too
    let differing = sections_differing(first, second);
    let others: Vec<&str> = differing
        .lines()
        .filter(|l| !l.trim_start().starts_with("tiku.uif"))
        .collect();
    assert!(others.is_empty(), "{others:#?}");
    let moved = Card::open(card).expect("the volume");
    let [picture] = moved.entries() else {
        panic!("one picture: {:?}", moved.entries())
    };
    assert_eq!((picture.name.as_str(), picture.kind.kind), ("Birthday.gif", Kind::Gif));
    assert!(picture.marks.iter().next().is_none(), "whole");
    let bytes = moved.read(picture.id).expect("its bytes");
    let cells: std::collections::BTreeSet<&[u8]> = nand.chunks_exact(528).map(|c| &c[..512]).collect();
    assert!(bytes.len() > 10_000 && bytes.chunks_exact(512).all(|s| cells.contains(s)));
}

/// A host that keeps what each keep of a phone hands over: the reader's hand-overs (whole or not, and their blocks), the files
/// `Persist::media` names and those `Persist::added` adds to.
#[derive(Default)]
struct Keeps {
    now: u64,
    flash: Vec<(bool, Vec<usize>)>,
    cards: usize,
    media: Vec<String>,
    added: Vec<String>,
}

impl Keeps {
    /// What was handed over since the last look, then forgotten; the clock goes on.
    fn take(&mut self) -> Keeps {
        let now = self.now;
        core::mem::replace(
            self,
            Keeps {
                now,
                ..Keeps::default()
            },
        )
    }
}

impl Host for Keeps {
    fn wall_us(&self) -> u64 {
        self.now
    }
    fn unix(&self) -> i64 {
        1_790_000_000
    }
    fn post(&mut self, _e: PageEvent) {}
    fn frame(&mut self, _header: &FrameHeader, _rgb: &[u8]) {}
    fn pcm(&mut self, _first: u64, _samples: &[i16], _side: &[i16]) {}
    fn audio_flush(&mut self) {}
    fn persist(&mut self, p: &Persist<'_>) -> Result<ngfxe_app_driver::driver::Given, String> {
        self.media.extend(p.media.iter().map(|(path, _)| path.clone()));
        self.added.extend(p.added.iter().map(|(path, _)| path.clone()));
        Ok(ngfxe_app_driver::driver::Given::Kept)
    }
    fn adds(&self) -> bool {
        true
    }
    fn files(&mut self, f: &FilesFeed<'_>) {
        match f {
            FilesFeed::Flash(f) => self.flash.push((f.whole, f.blocks.to_vec())),
            FilesFeed::Card(..) => self.cards += 1,
            FilesFeed::NoFiles => panic!("the 6230 has a file system"),
            FilesFeed::Images(_) => panic!("the 6230 has no DiskOnChip"),
            FilesFeed::Sim(_) | FilesFeed::Restored => {}
        }
    }
    fn job(&mut self, _job: Job) {}
    fn download(&mut self, _name: &str, _bytes: Vec<u8>) {}
    fn storage_waits(&self) -> bool {
        false
    }
}

/// Runs the driver's phone `p` for `steps` more of its steps, a slice at a time as a host's loop does; with `still`, on until
/// its screen and its memory card have stood still for [`STILL`] (at most five times as long in all).
fn run_for(p: &mut Phone<ngfxe_hostlink::TcpEndpoint>, h: &mut Keeps, steps: u64, still: bool) {
    let looks = |p: &Phone<ngfxe_hostlink::TcpEndpoint>| {
        let s = p.session();
        let screen = s.frames().first().map_or(0, |f| ngfxe_digest::fnv::fnv1a64_of(f.rgb));
        (screen, s.memory_card_changes())
    };
    let start = p.session().steps();
    let (least, most) = (start + steps, start + steps * 5);
    let (mut last, mut since) = (looks(p), start);
    while p.session().steps() < least || (still && p.session().steps() - since < STILL && p.session().steps() < most) {
        match p.step(h) {
            Next::Sleep(us) => h.now += us,
            Next::Yield => h.now += 1_000,
            Next::Wait => panic!("the phone stopped at {}", p.session().steps()),
        }
        let now = looks(p);
        if now != last {
            (last, since) = (now, p.session().steps());
        }
    }
}

/// The apps' driver keeps the move the walk above makes, from the machine saved before it (`before`, at step `at`: the phone
/// at its last question, the card `card` as laid, the die's `nand`): the phone's files open (one keep, everything whole),
/// *Move* confirmed and done, then a keep that hands the reader of the files the NAND's blocks that changed, the host the
/// NAND's file whole and the card's changed pieces for its file's end, each once, and a keep after it that hands over nothing.
fn the_driver_keeps_the_move(test: &str, card: &Image, nand: &[u8], (before, at): (&[u8], u64)) {
    let die = ngfxe_tests::die_or_skip(test, BUILD).expect("the die the walk ran");
    let bytes = std::fs::read(&die).expect("the die");
    let mut img = ngfxe_app_shell::image::PhoneImage::at(&die);
    ngfxe_app_shell::image::identify_file(&mut img, &bytes);
    let face = img.machine.expect("its machine").face;
    let select = face.names.iter().position(|n| n == "select").expect("its select key");
    let scratch = ngfxe_testkit::scratch::TempDir::new("tiku-card-keep").expect("a scratch directory");
    let dir = scratch.path().display().to_string();
    let kept = format!("{dir}/media/upp.nor");
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Flash(HostPath(die.display().to_string())));
    options.run.interactive = true;
    options.snapshots.restore = Some(HostPath(format!("{dir}/before.snap")));
    let ports = Ports::take(&mut options, Vec::new());
    let launch = Launch {
        options,
        inputs: SessionInputs {
            image: Some(Ok(bytes.clone())),
            builtin_signatures: true,
            media: vec![
                (MediaSlot("tiku.nand".to_owned()), Ok(nand.to_vec())),
                (MediaSlot("tiku.mmc".to_owned()), Ok(card.to_file())),
            ],
            restore: Some(Ok(before.to_vec())),
            ..SessionInputs::default()
        },
        face,
        map: KeyMap::builtin(),
        dir: dir.clone(),
        keep: Some((kept.clone(), format!("{dir}/rtc.txt"))),
        as_kept: false,
        replay: None,
        snapshots: Vec::new(),
        sound: false,
        buzzer: ngfxe_app_model::options::BuzzerChoice::default(),
        keep_live: false,
        xlat_profiles: Vec::new(),
        xlat_store: None,
        moment: None,
        plugs: Vec::new(),
        sensors: Vec::new(),
        left: None,
        takes: Vec::new(),
        sounds_kept: 0,
        ota: Vec::new(),
        mailbox: None,
        fast_start: None,
        ports,
    };
    let mut h = Keeps::default();
    let mut p = Box::new(Phone::<ngfxe_hostlink::TcpEndpoint>::open(launch, &mut h).expect("the driver's phone"));
    assert_eq!(p.session().steps(), at, "the phone as saved");
    let (nand_file, card_file) = (kept.replace("upp.nor", "upp.nand"), kept.replace("upp.nor", "upp.mmc"));
    // its files open: the first keep, everything whole
    assert!(p.read_files(&mut h));
    let first = h.take();
    assert!(matches!(&first.flash[..], [(true, _)]), "{:?}", first.flash);
    assert_eq!((first.cards, first.added.len()), (1, 0));
    assert!(
        first.media.contains(&nand_file) && first.media.contains(&card_file),
        "{:?}",
        first.media
    );
    // a slice or two, so a key's hold counts from the phone's own time, then *Move* confirmed (a press as long as the walk's)
    // and the phone left to do it
    run_for(&mut p, &mut h, 4_000_000, false);
    p.command(PhoneCmd::Hold { key: select, ms: 115 }, &mut h);
    run_for(&mut p, &mut h, 100_000_000, true);
    let meanwhile = h.take();
    assert!(
        meanwhile.media.is_empty() && meanwhile.added.is_empty(),
        "kept before the keep: {:?} {:?}",
        meanwhile.media,
        meanwhile.added
    );
    // the keep after the move
    p.command(PhoneCmd::Persist, &mut h);
    // the NAND's blocks go on from the die's, 64 KiB each, in what the reader is handed
    let of_die = bytes.len().div_ceil(64 << 10);
    let moved = h.take();
    let [(false, blocks)] = &moved.flash[..] else {
        panic!("one hand-over of what changed: {:?}", moved.flash)
    };
    let theirs: Vec<usize> = blocks.iter().copied().filter(|b| *b >= of_die).collect();
    let mut once = theirs.clone();
    once.dedup();
    assert!(
        !theirs.is_empty() && once == theirs,
        "the NAND's blocks, each once: {blocks:?}"
    );
    assert_eq!(moved.media, [nand_file], "the NAND's file whole, and no card whole");
    assert_eq!(moved.added, [card_file], "the card's pieces, once");
    assert_eq!(moved.cards, 1, "the card to the reader, once");
    // and the next keep hands over nothing
    p.command(PhoneCmd::Persist, &mut h);
    let after = h.take();
    assert!(
        after.flash.iter().all(|(whole, b)| !whole && b.is_empty()),
        "{:?}",
        after.flash
    );
    assert!(
        after.cards == 0 && after.media.is_empty() && after.added.is_empty(),
        "{} {:?} {:?}",
        after.cards,
        after.media,
        after.added
    );
}

/// A MIDI tune of seven quarter notes at 120 to the minute after a programme change.
fn tune() -> Vec<u8> {
    let mut track = vec![0, 0xFF, 0x51, 3, 0x07, 0xA1, 0x20, 0, 0xC0, 0];
    for n in [60, 64, 67, 72, 67, 64, 60] {
        track.extend_from_slice(&[0, 0x90, n, 100, 0x83, 0x60, 0x80, n, 0]);
    }
    track.extend_from_slice(&[0, 0xFF, 0x2F, 0]);
    let mut out = b"MThd\0\0\0\x06\0\0\0\x01\x01\xE0MTrk".to_vec();
    out.extend_from_slice(&(track.len() as u32).to_be_bytes());
    out.extend_from_slice(&track);
    out
}

/// A GIF of 16 x 16 pixels, every one of the colour `rgb`: codes of 9 bits with a clear before each pixel, so none is compressed.
fn gif(rgb: [u8; 3]) -> Vec<u8> {
    let mut out = b"GIF89a\x10\0\x10\0\xF7\0\0".to_vec();
    out.extend((0..256).flat_map(|_| rgb));
    out.extend_from_slice(b",\0\0\0\0\x10\0\x10\0\0\x08");
    let codes = (0..256).flat_map(|_| [256u32, 1]).chain([257]);
    let (mut bits, mut have, mut data) = (0u32, 0, Vec::new());
    for c in codes {
        bits |= c << have;
        have += 9;
        while have >= 8 {
            data.push(bits as u8);
            bits >>= 8;
            have -= 8;
        }
    }
    data.push(bits as u8);
    for block in data.chunks(255) {
        out.push(block.len() as u8);
        out.extend_from_slice(block);
    }
    out.extend_from_slice(b"\0;");
    out
}

#[test]
fn the_phone_opens_a_picture_and_plays_a_tune_from_a_card_made_here() {
    let test = "tiku_card (a card made here)";
    let colour = [248, 0, 248];
    let file = |path: &str, data: Vec<u8>| Given {
        path: path.to_owned(),
        data: Some(data),
        time: None,
    };
    let now = PhoneTime::new(2005, [1, 1, 12, 0, 0]).unwrap();
    let files = [
        file("1 Picture/Only one colour.gif", gif(colour)),
        file("2 Tune/Scale.mid", tune()),
    ];
    let laid = new_card(SECTORS_32_MB, now, &files).unwrap();
    let Some((mut d, _)) = phone(test, &laid) else { return };
    walk(&mut d, &TO_GALLERY);
    walk(&mut d, &[("select", 27), ("select", 30), ("select", 40)]);
    let drawn = |d: &Driven| {
        let frames = d.s.frames();
        let rgb = frames.first().expect("a display").rgb;
        // the panel has 5, 6 and 5 bits of a colour
        rgb.chunks_exact(3)
            .filter(|p| p[0] > 200 && p[1] < 60 && p[2] > 200)
            .count()
    };
    assert!(
        drawn(&d) >= 16 * 16,
        "the picture is on the screen: {} pixels",
        drawn(&d)
    );
    // back, back, the second folder, its tune, and Play as it opens or by the key
    walk(
        &mut d,
        &[("rsk", 12), ("rsk", 12), ("down", 12), ("select", 20), ("select", 20)],
    );
    let before = d.s.memory_card_changes();
    let mut pcm = Vec::new();
    d.s.drain_audio(&mut pcm);
    pcm.clear();
    walk(&mut d, &[("select", 60)]);
    d.s.drain_audio(&mut pcm);
    // blocks of 10 ms at 16 kHz that are not silence
    let loud = |b: &&[i16]| b.iter().any(|s| s.unsigned_abs() > 300);
    let sound = pcm.chunks_exact(160).filter(loud).count();
    assert!(
        sound >= 120,
        "the tune lasts 1.75 s and {sound} blocks of 10 ms were heard"
    );
    assert_eq!(d.s.memory_card_changes(), before, "nothing is written to play it");
}

/// A 4 s sine of 660 Hz, MPEG-2 Layer III at 22.05 kHz, mono, 24 kbit/s, its first frame an Info frame with the audio's
/// header flags (`tests/media/README.md`).
const TONE: &[u8] = include_bytes!("../media/tone660-info.mp3");
/// The tone's pitch.
const TONE_HZ: f64 = 660.0;
/// The Music player's time, its first column and row and its size \[C:run: 05.50, the player's row under the track\].
const PLAYER_TIME: [usize; 4] = [48, 72, 36, 14];
/// The tone's strength in a 10 ms block at 16 kHz (a Goertzel amplitude, full scale 32767) above which the block carries
/// it \[S\]: the tone plays at about 4,160, the player's quiet under 100 \[C:run: 05.50\].
const TONE_LEVEL: f64 = 1_000.0;

/// A part of the main display, its first column and row and its size: the FNV-1a 64 of its RGB888 rows.
fn part_fnv(d: &Driven, [x, y, cols, rows]: [usize; 4]) -> u64 {
    let frames = d.s.frames();
    let Some(f) = frames.first() else { return 0 };
    let line = usize::from(f.width) * 3;
    let part: Vec<u8> = f
        .rgb
        .chunks_exact(line)
        .skip(y)
        .take(rows)
        .flat_map(|row| row[x * 3..(x + cols) * 3].iter().copied())
        .collect();
    ngfxe_digest::fnv::fnv1a64_of(&part)
}

/// The amplitude of `hz` in `block` at 16 kHz.
#[allow(
    clippy::disallowed_methods,
    reason = "a Goertzel filter: a test's analysis in floating point, never the machine's"
)]
fn goertzel(block: &[i16], hz: f64) -> f64 {
    let k = 2.0 * (2.0 * std::f64::consts::PI * hz / 16_000.0).cos();
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for &x in block {
        let s0 = f64::from(x) + k * s1 - s2;
        (s2, s1) = (s1, s0);
    }
    let n = block.len().max(1) as f64;
    2.0 * (s1 * s1 + s2 * s2 - k * s1 * s2).max(0.0).sqrt() / n
}

#[test]
fn the_music_player_plays_an_mp3_with_an_info_frame_from_a_card_made_here() {
    let test = "tiku_card (an MP3 with an Info frame)";
    let now = PhoneTime::new(2005, [1, 1, 12, 0, 0]).unwrap();
    let files = [Given {
        path: "Music files/Tone.mp3".to_owned(),
        data: Some(TONE.to_vec()),
        time: None,
    }];
    let laid = new_card(SECTORS_32_MB, now, &files).unwrap();
    let Some((mut d, _)) = phone(test, &laid) else { return };
    // Menu, Media, Music player: the player lists the card's track, stopped at 00:00
    walk(&mut d, &[("select", 12), ("6", 8), ("3", 8), ("select", 40)]);
    let stopped = part_fnv(&d, PLAYER_TIME);
    let mut pcm = Vec::new();
    d.s.drain_audio(&mut pcm);
    pcm.clear();
    // Play, and some 2.3 s of the tone
    walk(&mut d, &[("select", 60)]);
    d.s.drain_audio(&mut pcm);
    assert_ne!(part_fnv(&d, PLAYER_TIME), stopped, "the player's time runs");
    let heard = pcm
        .chunks_exact(160)
        .filter(|b| goertzel(b, TONE_HZ) > TONE_LEVEL)
        .count();
    assert!(heard >= 100, "the 660 Hz tone in {heard} blocks of 10 ms, 100 wanted");
}

/// Steps in a millisecond of the phone's time: 26 M steps a second.
const MS: u64 = 26_000;
/// A press as the browser's walks make one: 300 ms of the phone's time.
const PRESS: u64 = 300 * MS;
/// The main menu with Media highlighted, its sixth item, waiting for a second digit after Menu and 6 \[C:run: 05.50, a
/// blank card in\].
const MENU_AT_MEDIA: u64 = 0xE60B_2C36_37E8_5315;
/// The Media list at its first item, Camera: the wait over \[C:run\].
const MEDIA_LIST: u64 = 0x3EC0_B20C_B594_5828;
/// The Music player's note on a card with no music, *No music files found*, in each frame of its blinking stop sign
/// \[C:run\].
const NO_MUSIC: [u64; 2] = [0x2D94_BD8B_F892_EBA9, 0x7EA4_F75B_AE29_CC32];
/// The idle screen's number entry with "3" \[C:run\].
const NUMBER_3: u64 = 0xA3F2_E040_D3F4_3749;

/// The menu's shortcut window: after Menu and 6 the main menu keeps Media highlighted and waits for a second digit. A 3
/// within the wait is the shortcut to Media's third item, the Music player (here its note that the card has no music);
/// a 3 after it, the Media list open, leaves the menus for the idle screen's number entry. Each key is held 300 ms, as
/// the browser's walks press them, Menu 2.2 s after End and 6 2.2 s after Menu; the 3 comes 1.0 s or 2.5 s after the
/// 6's release. The window is this machine's measured behaviour on 05.50 \[C:run: a 3 up to 1.6 s after the 6's release
/// opened the player and one from 1.8 s on started a number, with presses of 300 ms and of 115 ms alike\]; the real
/// phone's is unmeasured, and the 6230's guide gives 1.5 s.
#[test]
fn the_menu_takes_6_then_3_as_a_shortcut_within_its_window_and_a_later_3_as_a_number() {
    let test = "tiku_card (the menu's shortcut window)";
    let blank = Image::blank(SECTORS_32_MB).unwrap();
    // the 3's wait after the 6's release (ms), the screen it comes to, the screens allowed 2.2 s after its release
    let cases: [(u64, u64, &[u64]); 2] = [(1_000, MENU_AT_MEDIA, &NO_MUSIC), (2_500, MEDIA_LIST, &[NUMBER_3])];
    for (wait, before, after) in cases {
        let Some((mut d, _)) = phone(test, &blank) else { return };
        for key in ["end", "select"] {
            d.press(key, PRESS);
            let to = d.s.steps() + 2_200 * MS;
            d.run_to(to);
        }
        d.press("6", PRESS);
        let to = d.s.steps() + wait * MS;
        d.run_to(to);
        let fnv = screen_fnv(&d);
        assert_eq!(fnv, before, "{test}: the screen {wait} ms after the 6, {fnv:016X}");
        d.press("3", PRESS);
        let to = d.s.steps() + 2_200 * MS;
        d.run_to(to);
        let fnv = screen_fnv(&d);
        assert!(
            after.contains(&fnv),
            "{test}: the screen 2.2 s after a 3 pressed {wait} ms after the 6, {fnv:016X}: {after:016X?} wanted"
        );
    }
}
