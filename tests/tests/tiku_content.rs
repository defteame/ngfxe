// SPDX-License-Identifier: MPL-2.0

//! The 6230's music and video clips as a person adds them, on 05.50's die from the factory's cache (`final.nor` and
//! `final.nand`), skipped without one. Needs `--features tiku`. No firmware byte is kept.
//!
//! - over the cable into the phone's memory, by the install flow (`ngfxe_app_model::content::flow`): an MP3 and an AAC
//!   into Gallery › Music files, a 3GP clip into Gallery › Video clips; the Music player plays the MP3, its tone heard,
//!   and the Gallery plays the clip, its colour on the screen and its tone heard;
//! - put onto an empty 32 MB card as a card reader puts them, the phone switched off (`ngfxe_app_files::card::add_files`):
//!   the same from the card;
//! - a file on the card deleted over the cable as a running phone's *Delete…* asks it (`ngfxe_app_model::content::tasks`),
//!   by its path on `B:`, compared first with the file the card's listing named: the card no longer has it.
//! - a large MP3 sent over the cable and cancelled midway: nothing of it left (the same file sent again is taken), the
//!   next item installed, the phone on; and a large one on the card deleted over the cable, the phone on throughout.
//!
//! The media are the trials' own (`tests/media/README.md`).

#![allow(
    clippy::large_stack_frames,
    reason = "a trial: a session's options and inputs on the test thread's stack"
)]

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use ngfxe_app_files::card::{Given, Image, SECTORS_32_MB, add_files, new_card};
use ngfxe_app_files::{PhoneTime, Reader};
use ngfxe_app_model::content::ContentFile;
use ngfxe_app_model::content::Stage;
use ngfxe_app_model::content::flow::{CANCELLED, Flow, PcPort};
use ngfxe_app_model::content::tasks::Tasks;
use ngfxe_app_model::files::FileHeld;
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{LinkId, MediaSlot};
use ngfxe_emu_session::Session;
use ngfxe_fw_media::Card;
use ngfxe_hostlink::frontend::guest_of;
use ngfxe_hostlink::virtual_pc::{Job, JobId, Transport, Update, link_of};
use ngfxe_tests::session::{HostLinks, Linked, Pump};
use ngfxe_tests::tiku::{AT_REST, BUILD};

/// A 4 s tone of 660 Hz as MP3, its first frame LAME's Info frame.
const MP3: &[u8] = include_bytes!("../media/tone660-info.mp3");
/// A 3 s tone of 660 Hz as AAC in ADTS frames.
const AAC: &[u8] = include_bytes!("../media/tone660.aac");
/// A 3 s clip of magenta with the tone, H.263 and AMR in 3GP.
const CLIP: &[u8] = include_bytes!("../media/clip660.3gp");
/// The tone's pitch.
const TONE_HZ: f64 = 660.0;
/// The tone's strength in a 10 ms block at 16 kHz above which the block carries it (as `tiku_card`'s) \[S\].
const TONE_LEVEL: f64 = 1_000.0;
/// A key's hold, `ngfxe run`'s default.
const HOLD: u64 = 3_000_000;
/// How long the screen stands still before a walk's next key.
const STILL: u64 = 6_000_000;
/// The guest time the phone takes to file what came over the cable, at most.
const INSTALL: Duration = Duration::from_secs(120);

/// The virtual PC the flow and the tasks drive: the session and its host links.
struct Port<'a> {
    s: &'a mut Session,
    links: &'a mut HostLinks,
}

impl PcPort for Port<'_> {
    fn run(&mut self, job: Job) -> Result<JobId, String> {
        let t = job.transport();
        if !self.s.link_available(link_of(t)) {
            return Err(format!("this phone has no {} link", t.name()));
        }
        let (id, open) = self
            .links
            .job(job, guest_of(self.s))
            .map_err(|j| format!("no link for {}", j.what()))?;
        if let Some(c) = open {
            self.s.command(c);
        }
        Ok(id)
    }

    fn stop(&mut self, link: Transport, id: JobId) {
        self.links.stop_job(link, id, CANCELLED);
    }
}

/// The install flow and the cable's tasks (a delete), pumped as a frontend pumps them.
struct Cable {
    flow: Flow,
    tasks: Tasks,
}

impl Pump for Cable {
    fn after(&mut self, s: &mut Session, links: &mut HostLinks, ups: &[(LinkId, Update)]) {
        let now = guest_of(s);
        for (link, u) in ups {
            let t = if *link == LinkId::FBUS {
                Transport::Fbus
            } else {
                Transport::Irda
            };
            self.flow.update(t, u);
            self.tasks.update(t, u, now);
        }
        self.flow.pump(&mut Port { s, links }, now);
        let _ = self.flow.take_lines();
        // the flow has the cable first, as the apps give it
        let taken = self.flow.busy().then_some("the install queue");
        self.tasks.pump(&mut Port { s, links }, now, taken, true);
    }

    fn busy(&self, links: &HostLinks) -> bool {
        links.pc_busy() || self.flow.busy() || self.tasks.busy()
    }
}

type Phone = Linked<Cable>;

/// The phone with `card` in its slot (none: an empty slot), at rest after its start; `None` without a die.
fn phone(test: &str, card: Option<&Image>) -> Option<Phone> {
    let die = ngfxe_tests::die_or_skip(test, BUILD)?;
    let mut d = Linked::open_with(
        test,
        Path::new(&die),
        |_, i| {
            if let Some(c) = card {
                i.media.push((MediaSlot(String::from("tiku.mmc")), Ok(c.to_file())));
            }
        },
        |s| Cable {
            flow: Flow::new(
                s.image_identity()
                    .and_then(|id| ngfxe_catalogue::content_caps(&id.product, &id.version)),
            ),
            tasks: Tasks::default(),
        },
    );
    d.run_to(AT_REST);
    rest(&mut d, 100_000_000, 3_000_000_000);
    Some(d)
}

/// The main display's picture, its FNV-1a 64.
fn screen_fnv(d: &Phone) -> u64 {
    let frames = d.s.frames();
    frames.first().map_or(0, |f| ngfxe_digest::fnv::fnv1a64_of(f.rgb))
}

/// Runs until the screen has not changed for `settle` steps, within `limit` steps.
fn rest(d: &mut Phone, settle: u64, limit: u64) {
    let end = d.s.steps() + limit;
    let (mut last, mut since) = (screen_fnv(d), d.s.steps());
    loop {
        let to = d.s.steps() + 4_000_000;
        d.run_to(to);
        let now = screen_fnv(d);
        if now != last {
            (last, since) = (now, d.s.steps());
        } else if d.s.steps() - since >= settle {
            return;
        }
        assert!(d.s.steps() < end, "{}: the screen never came to rest", d.test);
    }
}

/// Presses each key, then lets the phone work for at least as many million steps and on until its screen has stood still for
/// [`STILL`] (at most five times as long in all), as `tiku_card`'s walks.
fn walk(d: &mut Phone, keys: &[(&str, u64)]) {
    for (name, then) in keys {
        let key = d.key(name);
        d.command(Command::Key { key, down: true });
        let up = d.s.steps() + HOLD;
        d.run_to(up);
        d.command(Command::Key { key, down: false });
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

/// The amplitude of `hz` in `block` at 16 kHz.
#[expect(
    clippy::disallowed_methods,
    reason = "the trial's measure of a tone it hears, never the machine's"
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

/// The blocks of 10 ms in which the tone is heard while `keys` are walked: the sound before them let go.
fn heard_while(d: &mut Phone, keys: &[(&str, u64)]) -> usize {
    let mut pcm = Vec::new();
    d.s.drain_audio(&mut pcm);
    pcm.clear();
    walk(d, keys);
    d.s.drain_audio(&mut pcm);
    pcm.chunks_exact(160)
        .filter(|b| goertzel(b, TONE_HZ) > TONE_LEVEL)
        .count()
}

/// The clip's magenta pixels on the screen at its most, while `keys` are walked and some 4 s after (the panel has 5, 6 and 5
/// bits of a colour).
fn magenta_while(d: &mut Phone, keys: &[(&str, u64)]) -> (usize, usize) {
    let count = |d: &Phone| {
        let frames = d.s.frames();
        let rgb = frames.first().expect("a display").rgb;
        rgb.chunks_exact(3)
            .filter(|p| p[0] > 200 && p[1] < 60 && p[2] > 200)
            .count()
    };
    let mut pcm = Vec::new();
    d.s.drain_audio(&mut pcm);
    pcm.clear();
    walk(d, keys);
    let mut most = count(d);
    let end = d.s.steps() + 104_000_000;
    while d.s.steps() < end {
        let to = d.s.steps() + 4_000_000;
        d.run_to(to);
        most = most.max(count(d));
    }
    d.s.drain_audio(&mut pcm);
    let heard = pcm
        .chunks_exact(160)
        .filter(|b| goertzel(b, TONE_HZ) > TONE_LEVEL)
        .count();
    (most, heard)
}

/// Menu › Media › Music player, which lists the music of the phone's memory and of its card, then Play.
const PLAYER: [(&str, u64); 4] = [("select", 12), ("6", 8), ("3", 8), ("select", 40)];
/// From the idle screen back to it.
const IDLE: [(&str, u64); 1] = [("end", 20)];

#[test]
fn music_and_a_clip_over_the_cable_play_from_the_phone_s_memory() {
    let test = "tiku_content (over the cable)";
    let Some(mut d) = phone(test, None) else { return };
    let ids = d.pump.flow.add(vec![
        ContentFile::new("tone660-info.mp3", MP3.to_vec()),
        ContentFile::new("tone660.aac", AAC.to_vec()),
        ContentFile::new("clip660.3gp", CLIP.to_vec()),
    ]);
    let end = guest_of(&d.s) + INSTALL;
    while d.pump.flow.busy() {
        assert!(guest_of(&d.s) < end, "{test}: the install did not end");
        d.slice(d.link_step);
    }
    let stages: BTreeMap<u32, Stage> = d.pump.flow.view().items.into_iter().map(|i| (i.id, i.stage)).collect();
    let landed: Vec<&Stage> = ids.iter().map(|i| &stages[i]).collect();
    assert_eq!(
        landed,
        [
            &Stage::Installed {
                words: String::from("tone660-info.mp3: in Gallery › Music files")
            },
            &Stage::Installed {
                words: String::from("tone660.aac: in Gallery › Music files")
            },
            &Stage::Installed {
                words: String::from("clip660.3gp: in Gallery › Video clips")
            },
        ],
        "{test}"
    );
    rest(&mut d, 100_000_000, 3_000_000_000);
    walk(&mut d, &PLAYER);
    let heard = heard_while(&mut d, &[("select", 150)]);
    assert!(
        heard >= 250,
        "{test}: the music player's first track, its tone in {heard} blocks of 10 ms, 250 wanted"
    );
    walk(&mut d, &IDLE);
    // Menu › Gallery, its second folder (Video clips), the clip, which plays as it opens
    walk(
        &mut d,
        &[("select", 12), ("5", 8), ("select", 32), ("down", 12), ("select", 30)],
    );
    let (magenta, heard) = magenta_while(&mut d, &[("select", 30)]);
    assert!(magenta >= 96 * 64, "{test}: the clip's colour in {magenta} pixels");
    assert!(
        heard >= 100,
        "{test}: the clip's tone in {heard} blocks of 10 ms, 100 wanted"
    );
}

/// An empty 32 MB card, as a new 6230 has, with the trial's three files put on it as a card reader puts them.
fn card_with_the_files() -> Image {
    let now = PhoneTime::new(2005, [1, 1, 12, 0, 0]).expect("a time");
    let mut card = new_card(SECTORS_32_MB, now, &[]).expect("an empty card");
    let given = |name: &str, data: &[u8]| Given {
        path: name.to_owned(),
        data: Some(data.to_vec()),
        time: None,
    };
    let music = [String::from("Music files")];
    let put = add_files(
        &mut card,
        Some(&music),
        &[given("tone660-info.mp3", MP3), given("tone660.aac", AAC)],
        now,
    )
    .expect("room for the music");
    assert_eq!(put, ["Music files/tone660-info.mp3", "Music files/tone660.aac"]);
    add_files(
        &mut card,
        Some(&[String::from("Video clips")]),
        &[given("clip660.3gp", CLIP)],
        now,
    )
    .expect("room for the clip");
    card
}

#[test]
fn music_and_a_clip_put_on_its_card_with_the_phone_off_play_from_the_card() {
    let test = "tiku_content (onto the card)";
    let card = card_with_the_files();
    let Some(mut d) = phone(test, Some(&card)) else { return };
    walk(&mut d, &PLAYER);
    let heard = heard_while(&mut d, &[("select", 150)]);
    assert!(
        heard >= 250,
        "{test}: the music player's first track, its tone in {heard} blocks of 10 ms, 250 wanted"
    );
    walk(&mut d, &IDLE);
    // Menu › Gallery, whose first row is the memory card, its folders (Music files, then Video clips), the clip
    walk(
        &mut d,
        &[
            ("select", 12),
            ("5", 8),
            ("select", 32),
            ("select", 30),
            ("down", 12),
            ("select", 30),
        ],
    );
    let (magenta, heard) = magenta_while(&mut d, &[("select", 30)]);
    assert!(magenta >= 96 * 64, "{test}: the clip's colour in {magenta} pixels");
    assert!(
        heard >= 100,
        "{test}: the clip's tone in {heard} blocks of 10 ms, 100 wanted"
    );
    // nothing the phone did wrote over them
    let now = Card::open(&d.s.memory_card().expect("the card")).expect("its files");
    let mut names: Vec<String> = now.entries().iter().map(ngfxe_fw_media::Entry::path).collect();
    names.sort();
    assert!(
        [
            "/Music files/tone660-info.mp3",
            "/Music files/tone660.aac",
            "/Video clips/clip660.3gp"
        ]
        .iter()
        .all(|p| names.iter().any(|n| n == p)),
        "{test}: {names:?}"
    );
}

#[test]
fn a_file_on_the_card_is_deleted_over_the_cable_by_its_path() {
    let test = "tiku_content (deleted from the card)";
    let card = card_with_the_files();
    // the file as the listing names it: the reader of the card's file, as both apps read it
    let mut reader = Reader::new("k");
    reader.card_alone(&card.to_file());
    let view = reader.view();
    let held: FileHeld = view
        .files
        .iter()
        .find(|f| f.view.name.as_deref() == Some("tone660.aac"))
        .and_then(|f| f.held.clone())
        .expect("the AAC, named for a delete");
    assert!(
        held.card && held.folder == ["Music files"],
        "{test}: by its path on the card"
    );
    let Some(mut d) = phone(test, Some(&card)) else { return };
    let at = d.s.steps();
    d.pump.tasks.delete(vec![held], Vec::new());
    let end = guest_of(&d.s) + Duration::from_secs(60);
    let done = loop {
        if let Some(done) = d.pump.tasks.take_deleted().pop() {
            break done;
        }
        assert!(guest_of(&d.s) < end, "{test}: the delete did not end");
        d.slice(d.link_step);
    };
    assert_eq!((done.files, done.left_out.len(), done.error), (1, 0, None), "{test}");
    let took = (d.s.steps() - at) as f64 / d.s.machine_hz() as f64;
    ngfxe_testkit::trial::say(&format!("{test}: deleted in {took:.2} s of the phone's time"));
    // the phone wrote its card: the file is gone, its neighbours stay
    rest(&mut d, 100_000_000, 3_000_000_000);
    let now = Card::open(&d.s.memory_card().expect("the card")).expect("its files");
    let names: Vec<String> = now.entries().iter().map(ngfxe_fw_media::Entry::path).collect();
    assert!(!names.iter().any(|n| n.ends_with("tone660.aac")), "{test}: {names:?}");
    assert!(
        names.iter().any(|n| n.ends_with("tone660-info.mp3")),
        "{test}: {names:?}"
    );
}

/// A card with an MP3 of 9 MB on it, as a person's music is: the trial's tone, its bytes over and over.
fn card_with_large_music() -> Image {
    let now = PhoneTime::new(2005, [1, 1, 12, 0, 0]).expect("a time");
    let mut card = new_card(SECTORS_32_MB, now, &[]).expect("an empty card");
    let large = Given {
        path: String::from("large.mp3"),
        data: Some(MP3.repeat(730)),
        time: None,
    };
    add_files(&mut card, Some(&[String::from("Music files")]), &[large], now).expect("room for the music");
    card
}

/// A file of 9 MB on the card deleted over the cable: done, and the phone stays on. Asked to sum such a file first, the
/// phone's own watchdog reset it after 12 s of its file system's task, and it switched itself off.
#[test]
fn a_large_file_on_the_card_is_deleted_over_the_cable_and_the_phone_stays_on() {
    use ngfxe_emu_proto::payload::PowerState;
    let test = "tiku_content (a large file deleted from the card)";
    let card = card_with_large_music();
    let mut reader = Reader::new("k");
    reader.card_alone(&card.to_file());
    let held: FileHeld = reader
        .view()
        .files
        .iter()
        .find(|f| f.view.name.as_deref() == Some("large.mp3"))
        .and_then(|f| f.held.clone())
        .expect("the MP3, named for a delete");
    let Some(mut d) = phone(test, Some(&card)) else { return };
    let at = guest_of(&d.s);
    d.pump.tasks.delete(vec![held], Vec::new());
    let done = loop {
        if let Some(done) = d.pump.tasks.take_deleted().pop() {
            break done;
        }
        assert_eq!(
            d.s.status().power,
            PowerState::On,
            "{test}: the phone switched itself off"
        );
        assert!(
            guest_of(&d.s) < at + Duration::from_secs(60),
            "{test}: the delete did not end"
        );
        d.slice(d.link_step);
    };
    ngfxe_testkit::trial::say(&format!(
        "{test}: deleted in {:?} of the phone's time",
        guest_of(&d.s) - at
    ));
    assert_eq!((done.files, done.left_out.len(), done.error), (1, 0, None), "{test}");
    // the phone runs on, and its card no longer has the file
    let end = guest_of(&d.s) + Duration::from_secs(20);
    while guest_of(&d.s) < end {
        assert_eq!(
            d.s.status().power,
            PowerState::On,
            "{test}: the phone switched itself off after"
        );
        d.slice(d.link_step);
    }
    let now = Card::open(&d.s.memory_card().expect("the card")).expect("its files");
    let names: Vec<String> = now.entries().iter().map(ngfxe_fw_media::Entry::path).collect();
    assert!(!names.iter().any(|n| n.ends_with("large.mp3")), "{test}: {names:?}");
}

/// Sent over the cable and cancelled midway, a large MP3 leaves nothing on the phone: the next item installs, and the same
/// file sent again is taken whole (a part left at its path would be refused as a name taken). The phone runs on.
#[test]
fn a_send_cancelled_midway_leaves_nothing_and_the_queue_goes_on() {
    use ngfxe_app_model::content::QueueCmd;
    use ngfxe_emu_proto::payload::PowerState;
    let test = "tiku_content (a send cancelled)";
    let Some(mut d) = phone(test, None) else { return };
    let large = MP3.repeat(24);
    let ids = d.pump.flow.add(vec![
        ContentFile::new("large.mp3", large.clone()),
        ContentFile::new("tone660-info.mp3", MP3.to_vec()),
    ]);
    let stage = |d: &Phone, id: u32| {
        d.pump
            .flow
            .view()
            .items
            .into_iter()
            .find(|i| i.id == id)
            .map(|i| i.stage)
    };
    let end = guest_of(&d.s) + INSTALL;
    while !matches!(stage(&d, ids[0]), Some(Stage::Sending { done, .. }) if done >= 32 * 1024) {
        assert!(guest_of(&d.s) < end, "{test}: not sent: {:?}", stage(&d, ids[0]));
        d.slice(d.link_step);
    }
    let at = guest_of(&d.s);
    d.pump.flow.command(QueueCmd::Cancel { item: ids[0] });
    assert_eq!(stage(&d, ids[0]), Some(Stage::Cancelling), "{test}");
    while !stage(&d, ids[0]).is_some_and(|s| s.ended()) {
        assert!(guest_of(&d.s) < at + INSTALL, "{test}: the cancel did not end");
        d.slice(d.link_step);
    }
    ngfxe_testkit::trial::say(&format!(
        "{test}: cancelled in {:?} of the phone's time: {:?}",
        guest_of(&d.s) - at,
        stage(&d, ids[0])
    ));
    assert_eq!(
        stage(&d, ids[0]),
        Some(Stage::Cancelled { words: String::new() }),
        "{test}: nothing kept"
    );
    // the queue goes on
    let end = guest_of(&d.s) + INSTALL;
    while d.pump.flow.busy() {
        assert!(guest_of(&d.s) < end, "{test}: the next did not end");
        d.slice(d.link_step);
    }
    assert_eq!(
        stage(&d, ids[1]),
        Some(Stage::Installed {
            words: String::from("tone660-info.mp3: in Gallery › Music files")
        }),
        "{test}"
    );
    // the same file again, its path free
    let again = d.pump.flow.add(vec![ContentFile::new("large.mp3", large)]);
    let end = guest_of(&d.s) + 3 * INSTALL;
    while d.pump.flow.busy() {
        assert!(guest_of(&d.s) < end, "{test}: sent again, it did not end");
        d.slice(d.link_step);
    }
    assert_eq!(
        stage(&d, again[0]),
        Some(Stage::Installed {
            words: String::from("large.mp3: in Gallery › Music files")
        }),
        "{test}: sent again"
    );
    assert_eq!(d.s.status().power, PowerState::On, "{test}: the phone runs on");
}
