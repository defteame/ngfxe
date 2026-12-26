// SPDX-License-Identifier: MPL-2.0

//! Content installed on the tested builds' dies (`docs/architecture/apps.md#content-install`) by the install flow
//! (`ngfxe_app_model::content::flow`), which drives the virtual PC in process:
//!
//! - over the cable: a Java game (a lone JAR, given a JAD and a folder in Games), opened until its canvas colour fills
//!   the LCD, and a GIF into Gallery › Graphics;
//! - by infrared folder browsing: a MIDI file into Gallery › Tones and a Java app into a folder SETPATH makes in
//!   Applications; without infrared (the 3220's 06.22), the tone over the cable;
//! - each read back over the cable (`0x14`: a folder's children; `0x68`: an entry by path);
//! - an AMR recording into Gallery › Recordings where the build keeps recordings (the 6230), else refused;
//! - refused, nothing sent: a JAR over the build's limit, a JAD that disagrees with its JAR;
//! - the session's log replayed by `ngfxe run --replay` to the same machine in every D4SN section;
//! - `ngfxe run --install` at power-on: its lines, its exit, its log replayed.
//!
//! The desktop's native install: `src/emulator/libs/app/ngfxe-app-driver/tests/native_content.rs` and the desktop
//! tier's `content` and `drag`.
//!
//! Firmware trials (`--ignored`, the default tier's `gate` profile); an absent die is a loud skip. `NGFXE_BUILDS`
//! narrows the builds; `NGFXE_CONTENT_KEEP=DIR` keeps each build's logs, snapshots and screens in `DIR/<build>`,
//! emptied first (outside any git tree: they hold the phone's state).

#![allow(clippy::print_stderr)]

use ngfxe_content::fixture as synth;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use ngfxe_app_model::content::flow::{CANCELLED, Flow, PcPort};
use ngfxe_app_model::content::{ContentFile, ItemView, QueueCmd, RefusedBy, Stage};
use ngfxe_desc::content::{ContentCaps, ContentKind, FsFolder};
use ngfxe_emu_proto::api::{Command, ReplayEntry};
use ngfxe_emu_proto::common::LinkId;
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_emu_session::Session;
use ngfxe_emu_state::d4sn;
use ngfxe_hostlink::frontend::guest_of;
use ngfxe_hostlink::virtual_pc::{Job, JobId, Outcome, Transport, Update, link_of};
use ngfxe_pc::fbus::seq::{Script, Step};
use ngfxe_phonet::fs::{self as phonet, Answer};
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::session::infrared_on;
use ngfxe_tests::session::{HostLinks, Linked, Logged, Pump, in_process, replay_and_hold, sections_differing};

/// The game canvas's colour (nothing else on these screens is magenta).
const GAME_RGB: i32 = 0x00FF_00FF;

/// The virtual PC the flow drives: the session and its host links.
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

/// The install flow, pumped as a frontend pumps it.
struct Install {
    flow: Flow,
    /// The flow's lines, in order.
    said: Vec<String>,
    /// Every stage each item passed through, in order.
    stages: BTreeMap<u32, Vec<Stage>>,
}

impl Install {
    fn record(&mut self) {
        if self.flow.take_changed() {
            for i in self.flow.view().items {
                let v = self.stages.entry(i.id).or_default();
                if v.last() != Some(&i.stage) {
                    v.push(i.stage);
                }
            }
        }
    }
}

impl Pump for Install {
    /// Feeds the virtual PC's updates to the flow and queues its next jobs.
    fn after(&mut self, s: &mut Session, links: &mut HostLinks, ups: &[(LinkId, Update)]) {
        for (link, u) in ups {
            let t = if *link == LinkId::FBUS {
                Transport::Fbus
            } else {
                Transport::Irda
            };
            self.flow.update(t, u);
        }
        let now = guest_of(s);
        self.flow.pump(&mut Port { s, links }, now);
        self.said.extend(self.flow.take_lines());
        self.record();
    }

    fn busy(&self, links: &HostLinks) -> bool {
        links.pc_busy() || self.flow.busy()
    }
}

/// A session, its links and the install flow, logged for replay.
struct Driven(Linked<Install>);

impl std::ops::Deref for Driven {
    type Target = Linked<Install>;

    fn deref(&self) -> &Linked<Install> {
        &self.0
    }
}

impl std::ops::DerefMut for Driven {
    fn deref_mut(&mut self) -> &mut Linked<Install> {
        &mut self.0
    }
}

impl Driven {
    fn open(test: &str, build: &str, die: &Path) -> Driven {
        Driven(Linked::open_with(
            test,
            die,
            |o, _| o.machine.dsp = dsp_of(build),
            |s| Install {
                flow: Flow::new(
                    s.image_identity()
                        .and_then(|id| ngfxe_catalogue::content_caps(&id.product, &id.version)),
                ),
                said: Vec::new(),
                stages: BTreeMap::new(),
            },
        ))
    }

    fn caps(&self) -> &'static ContentCaps {
        self.pump
            .flow
            .caps()
            .unwrap_or_else(|| panic!("{}: no content caps for the build", self.test))
    }

    /// The bottom 16 rows hashed: the soft keys, steady while infrared's indicator blinks.
    fn softkeys(&self) -> [u8; 32] {
        self.s.frames().first().map_or([0; 32], |f| {
            let row = usize::from(f.width) * 3;
            let from = usize::from(f.height).saturating_sub(16) * row;
            ngfxe_digest::sha256(f.rgb.get(from..).unwrap_or(&[]))
        })
    }

    /// The screen below the 16-row title bar hashed (infrared's indicator blinks there).
    fn below_title(&self) -> [u8; 32] {
        self.s.frames().first().map_or([0; 32], |f| {
            let from = 16 * usize::from(f.width) * 3;
            ngfxe_digest::sha256(f.rgb.get(from..).unwrap_or(&[]))
        })
    }

    /// [`Self::rest_by`] on the whole screen.
    fn rest(&mut self, settle: u64, limit: u64) {
        self.rest_by(|d| d.screen(), settle, limit);
    }

    /// Runs until `look` has not changed for `settle` steps, within `limit` steps.
    fn rest_by(&mut self, look: fn(&Driven) -> [u8; 32], settle: u64, limit: u64) {
        let end = self.s.steps() + limit;
        let (mut last, mut since) = (look(self), self.s.steps());
        loop {
            let to = self.s.steps() + (1 << 22);
            self.run_to(to);
            let now = look(self);
            if now != last {
                (last, since) = (now, self.s.steps());
            } else if self.s.steps() - since >= settle {
                return;
            }
            assert!(self.s.steps() < end, "{}: the screen never came to rest", self.test);
        }
    }

    /// Queues `files` (on the build's `route`th route, when given) and runs the queue empty within `limit` of guest
    /// time; returns the items.
    fn install(&mut self, files: Vec<ContentFile>, route: Option<u32>, limit: Duration) -> Vec<ItemView> {
        let ids = self.pump.flow.add(files);
        if let Some(r) = route {
            for id in &ids {
                self.pump.flow.command(QueueCmd::Route { item: *id, route: r });
            }
        }
        self.pump.record();
        let end = guest_of(&self.s) + limit;
        while self.pump.flow.busy() {
            assert!(
                guest_of(&self.s) < end,
                "{}: the install did not end in {limit:?} of guest time: {:#?}",
                self.test,
                self.pump.said
            );
            self.0.slice(self.0.link_step);
        }
        let view = self.pump.flow.view();
        view.items.into_iter().filter(|i| ids.contains(&i.id)).collect()
    }

    /// Each object's details, read over the cable (`0x14` of each id).
    fn details(&mut self, ids: &[u32]) -> Vec<Answer> {
        let steps = ids
            .iter()
            .map(|&id| Step {
                what: format!("the details of {id:#010x}"),
                typ: phonet::PN_FILE,
                payload: phonet::details(id),
                reply: None,
                msgids: Some(vec![phonet::DETAILS + 1, phonet::REFUSED]),
                timeout: Duration::from_secs(10),
                carries: 0,
            })
            .collect();
        let (_, r) = self.job(Job::Script(Script { steps, total: 0 }), Duration::from_secs(60));
        let Ok(Outcome::Script(s)) = r else {
            panic!("{}: the file system's details: {r:?}", self.test);
        };
        s.answers
            .iter()
            .map(|a| phonet::answer(&a.payload).expect("an answer"))
            .collect()
    }

    /// The phone's entry at `path`, read over the cable by path (`0x68`): its result, size and name.
    fn entry(&mut self, path: &str) -> Answer {
        let step = Step {
            what: format!("the entry {path}"),
            typ: phonet::PN_FILE,
            payload: phonet::list(path),
            reply: None,
            msgids: Some(vec![phonet::LIST + 1, phonet::REFUSED]),
            timeout: Duration::from_secs(10),
            carries: 0,
        };
        let (_, r) = self.job(
            Job::Script(Script {
                steps: vec![step],
                total: 0,
            }),
            Duration::from_secs(60),
        );
        let Ok(Outcome::Script(s)) = r else {
            panic!("{}: the entry {path}: {r:?}", self.test);
        };
        phonet::answer(&s.answers[0].payload).expect("an answer")
    }

    /// Whether the build's folder `role` holds `name`: by its id (`0x14`, its children) or by path (`0x68`).
    fn holds(&mut self, caps: &ContentCaps, role: FsFolder, name: &str) -> Option<(u32, u32)> {
        let f = caps.folder(role).expect("the folder");
        match f.id {
            Some(id) => self
                .listing(id)
                .into_iter()
                .find(|(n, _, _)| n == name)
                .map(|(_, size, fs_type)| (size, fs_type)),
            None => match self.entry(&phonet::path(f.aliases, name)) {
                Answer::Listed {
                    result: 0,
                    size,
                    name: got,
                    ..
                } if got == name => Some((size, 0)),
                _ => None,
            },
        }
    }

    /// [`Self::children`] without the ids.
    fn listing(&mut self, folder: u32) -> Vec<(String, u32, u32)> {
        self.children(folder)
            .into_iter()
            .map(|(_, name, size, fs_type)| (name, size, fs_type))
            .collect()
    }

    /// A folder's children as the phone lists them: each one's id, name, size and type.
    fn children(&mut self, folder: u32) -> Vec<(u32, String, u32, u32)> {
        let Answer::Details { children, .. } = self.details(&[folder]).remove(0) else {
            panic!("{}: no details of {folder:#010x}", self.test);
        };
        let answers = self.details(&children);
        children
            .into_iter()
            .zip(answers)
            .filter_map(|(id, a)| match a {
                Answer::Details {
                    result: 1,
                    name,
                    size,
                    fs_type,
                    ..
                } => Some((id, name, size, fs_type)),
                _ => None,
            })
            .collect()
    }
}

/// The keys that open the first game from the idle screen (`java-game` in `tests/scenarios/scenarios.toml`): Menu ›
/// Games › Select game › Options › Open; on the `rh37` and `rm30` menus Menu › Applications › Games › Select game, then
/// Open (the middle key). 06.34, `rh37`, `rm30` and the 5140 ask for the time and date first on an unset clock (a note,
/// the time, its zone GMT, the date).
fn open_first_game(build: &str) -> Vec<&'static str> {
    if build == ngfxe_tests::tiku::BUILD {
        // the 6230: Menu › Applications (item 8), the time, its zone and the date as they are, Games, Select game, Open
        let mut k = vec!["select"];
        k.extend(["down"; 7]);
        k.extend(["select", "rest-long", "select", "select", "select", "rest-long"]);
        k.extend(["select", "select", "rest-long", "select"]);
        return k;
    }
    if matches!(menus_of(build), "rh37" | "rm30") {
        let mut k = vec!["select"];
        // Applications: the eighth item, the ninth past the 6020's Push to talk
        k.extend(["down"; 7]);
        if menus_of(build) == "rm30" {
            k.push("down");
        }
        k.extend([
            "select",
            "select",
            "select",
            "rest-long",
            "select",
            "rest",
            "select",
            "rest",
        ]);
        k.extend(["2", "3", "0", "9", "2", "0", "2", "6", "select", "rest", "select"]);
        return k;
    }
    if menus_of(build) == "npl5" {
        // the 5140: Menu › Applications (item 9), the time and date, Games (the first), the first game, Open
        let mut k = vec!["select"];
        k.extend(["down"; 8]);
        k.extend(["select", "rest-long", "select", "rest", "select", "rest"]);
        k.extend([
            "2",
            "3",
            "0",
            "9",
            "2",
            "0",
            "2",
            "6",
            "select",
            "rest-long",
            "select",
            "rest",
            "select",
        ]);
        return k;
    }
    let mut k = vec!["lsk"];
    // where Games sits comes from the menu set, never from the product's prefix
    match menus_of(build) {
        "rm37" => k.extend(["down"; 9]),
        "rh20" => k.extend(["down"; 7]),
        "rh19" => k.extend(["down"; 8]),
        other => panic!("{build}: the menu set `{other}` has no path to Games here: add its arm"),
    }
    k.extend(["lsk", "lsk"]);
    if build == "rh20-0634" {
        // "Set time and date first": the note, 09:00 (OK), GMT (Select), the date
        k.extend(["lsk", "lsk", "lsk", "2", "3", "0", "9", "2", "0", "2", "6", "lsk"]);
    }
    k.extend(["rest", "lsk", "lsk"]);
    k
}

/// The DSP a build was recorded on: LLE where the stand-in does not admit the program (the 3220's 06.22).
fn dsp_of(build: &str) -> DspChoice {
    let b = ngfxe_tests::builds().get(build).expect("a tested build");
    if b.recorded_on_own_code() {
        DspChoice::Lle
    } else {
        DspChoice::default()
    }
}

/// A build's menu set (`menus` in `tests/scenarios/builds.toml`).
fn menus_of(build: &str) -> &'static str {
    ngfxe_tests::builds().get(build).map_or("", |b| b.menus)
}

/// Pixels near the game's colour (magenta as the display shows it), all pixels, and the commonest colour.
fn canvas_share(d: &Driven) -> (usize, usize, [u8; 3]) {
    let Some(f) = d.s.frames().into_iter().next() else {
        return (0, 0, [0; 3]);
    };
    let mut counts: BTreeMap<[u8; 3], usize> = BTreeMap::new();
    let mut hit = 0;
    for p in f.rgb.chunks_exact(3) {
        *counts.entry([p[0], p[1], p[2]]).or_default() += 1;
        if p[0] >= 0xC0 && p[1] <= 0x40 && p[2] >= 0xC0 {
            hit += 1;
        }
    }
    let top = counts.iter().max_by_key(|(_, n)| **n).map_or([0; 3], |(c, _)| *c);
    (hit, f.rgb.len() / 3, top)
}

/// Presses the keys of [`open_first_game`], keeping each screen when keeping: `rest` waits for the game list the
/// Java manager builds, `rest-long` for a note to pass. Out of line to keep its caller's frame small.
#[inline(never)]
fn launch(d: &mut Driven, keys: &[&str], keep: Option<&Path>) {
    for (i, k) in keys.iter().enumerate() {
        match *k {
            "rest" => d.rest_by(Driven::below_title, 30_000_000, 1_500_000_000),
            "rest-long" => d.rest_by(Driven::below_title, 150_000_000, 1_500_000_000),
            _ => d.press(k),
        }
        keep_screen(d, keep, &format!("launch-{i:02}-{k}"));
    }
}

fn keep_screen(d: &Driven, dir: Option<&Path>, what: &str) {
    let (Some(dir), Some(f)) = (dir, d.s.frames().into_iter().next()) else {
        return;
    };
    if let Some(png) = ngfxe_host::png::encode_rgb(f.rgb, u32::from(f.width), u32::from(f.height), 3) {
        let _ = std::fs::write(dir.join(format!("{what}.png")), png);
    }
}

fn stage_words(items: &[ItemView]) -> String {
    items
        .iter()
        .map(|i| format!("{} {}: {}", i.id, i.title, i.stage.words()))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Runs the install flow on the die; writes its log to `dir/session.ngrl`.
#[allow(
    clippy::large_stack_frames,
    reason = "a test thread's frame: the driven session (the session, its links and the install flow) by value beside \
              the trial's content, some 16 KiB; the test harness's threads have 2 MiB"
)]
fn drive(test: &str, build: &str, die: &Path, dir: &Path, keep: Option<&Path>) -> Logged {
    let mut d = Driven::open(test, build, die);
    let caps = d.caps();
    assert_eq!(
        caps.id, build,
        "{test}: the caps found for the image are another build's"
    );
    if build == ngfxe_tests::tiku::BUILD {
        d.run_to(ngfxe_tests::tiku::AT_REST);
    }
    d.rest(100_000_000, 3_000_000_000);
    assert!(
        !d.s.link_open(LinkId::FBUS) && !d.s.link_open(LinkId::IR),
        "{test}: opened with no link"
    );
    // over the cable: the game, a picture, an AMR recording (in or refused) and two refusals (the big JAR is 90,000 bytes,
    // or past the build's bound where that is higher)
    let game = synth::jar("NgGame", GAME_RGB, "Nokia-MIDlet-Category: Game\r\n");
    let one = synth::jar("NgOne", 1, "");
    let gif = synth::gif();
    let big = (caps.limits.jar_max.value().unwrap_or(0) as usize + 1_000).max(90_000);
    let suite_lands = caps
        .routes_of(ContentKind::MidletSuite)
        .next()
        .expect("a suite's route")
        .lands;
    let pic_lands = caps.routes_of(ContentKind::Gif).next().expect("a GIF's route").lands;
    let jobs_before = d.ups.len();
    let items = d.install(
        vec![
            ContentFile::new("NgGame.jar", game.clone()),
            ContentFile::new("NgPic.gif", gif.clone()),
            ContentFile::new("voice.amr", b"#!AMR\n\x3c\x00\x00\x00".to_vec()),
            ContentFile::new("NgBig.jar", synth::jar_padded("NgBig", big)),
            ContentFile::new("NgOne.jad", synth::jad("NgTwo", &one, "NgOne.jar")),
            ContentFile::new("NgOne.jar", one),
        ],
        None,
        Duration::from_secs(300),
    );
    assert!(d.ups.len() > jobs_before);
    assert!(d.s.link_open(LinkId::FBUS), "{test}: the install opened the FBUS link");
    let words: Vec<(String, &Stage)> = items.iter().map(|i| (i.title.clone(), &i.stage)).collect();
    assert_eq!(
        words[0],
        (
            String::from("NgGame"),
            &Stage::Installed {
                words: format!("NgGame: in {suite_lands}")
            }
        ),
        "{test}: {}",
        stage_words(&items)
    );
    assert_eq!(
        words[1].1,
        &Stage::Installed {
            words: format!("NgPic.gif: in {pic_lands}")
        },
        "{test}: {}",
        stage_words(&items)
    );
    // an AMR recording: in its folder where the build keeps recordings (the 6230), else not this build's content
    let recording = caps
        .routes_of(ContentKind::Amr)
        .find(|r| r.transport == ngfxe_desc::content::Transport::Fbus)
        .map(|r| r.lands);
    let recorded = match recording {
        Some(lands) => format!("voice.amr in {lands}"),
        None => String::from("voice.amr refused"),
    };
    match recording {
        Some(lands) => assert_eq!(
            words[2].1,
            &Stage::Installed {
                words: format!("voice.amr: in {lands}")
            },
            "{test}: {}",
            stage_words(&items)
        ),
        None => assert_eq!(
            words[2].1,
            &Stage::refused(
                format!("{} does not take an AMR recording", caps.title),
                RefusedBy::Check
            ),
            "{test}: {}",
            stage_words(&items)
        ),
    }
    let refused: Vec<(&str, &str)> = items[3..]
        .iter()
        .map(|i| match &i.stage {
            Stage::Refused {
                words,
                by: RefusedBy::Check,
                ..
            } => (i.title.as_str(), words.as_str()),
            s => panic!("{test}: {} not refused by the check: {s:?}", i.title),
        })
        .collect();
    assert_eq!(refused.len(), 2, "{test}: {refused:?}");
    assert!(
        refused[0].1.contains("runs suites of at most") && refused[0].1.contains("broken"),
        "{test}: {}",
        refused[0].1
    );
    assert!(
        refused[1]
            .1
            .contains("the JAD says MIDlet-Name is \"NgTwo\" and the JAR's manifest says \"NgOne\""),
        "{test}: {}",
        refused[1].1
    );
    let game_stages = &d.pump.stages[&items[0].id];
    // checked: queued as the bare "waiting" (later stages say what they wait for)
    assert!(
        game_stages.iter().any(|s| s.words() == "waiting"),
        "{test}: the game never was checked: {game_stages:?}"
    );
    for want in ["waiting for the link", "sending", "waiting for the phone", "installed"] {
        assert!(
            game_stages.iter().any(|s| s.words().starts_with(want)),
            "{test}: the game never was {want}: {game_stages:?}"
        );
    }
    // read back over the cable: the suite's folder in Games, the picture in Graphics
    let games = caps.folder(FsFolder::Games).expect("games").id.expect("games: its id");
    let folder = d
        .listing(games)
        .into_iter()
        .find(|(n, _, t)| n == "NgGame" && *t == phonet::FOLDER);
    assert!(folder.is_some(), "{test}: no NgGame folder in Games");
    let pic = d.holds(caps, FsFolder::Graphics, "NgPic.gif");
    assert!(pic.is_some(), "{test}: no NgPic.gif in Graphics");
    keep_screen(&d, keep, "1-installed");
    // no folder by infrared (no infrared, or an inbox alone, as the 6020's): the tone over the cable too
    let tone_by_ir = caps
        .routes_of(ContentKind::Midi)
        .any(|r| r.transport == ngfxe_desc::content::Transport::Irda);
    if !tone_by_ir {
        return over_the_cable_alone(test, build, &mut d, dir, keep, &game);
    }
    // infrared on by keys, then the tone by folder browsing
    for k in infrared_on(build) {
        d.press(&k);
    }
    keep_screen(&d, keep, "2-infrared-on");
    let tone = synth::midi(&[60, 64, 67, 72]);
    let items = d.install(
        vec![ContentFile::new("NgTone.mid", tone.clone())],
        Some(1),
        Duration::from_secs(300),
    );
    assert_eq!(
        items[0].stage,
        Stage::Installed {
            words: String::from("NgTone.mid: in Gallery › Tones")
        },
        "{test}: {} ({:#?})",
        stage_words(&items),
        d.pump.said
    );
    assert!(d.s.link_open(LinkId::IR), "{test}: the install opened the IrDA link");
    let got = d.holds(caps, FsFolder::Tones, "NgTone.mid");
    assert_eq!(
        got.map(|(size, _)| size as usize),
        Some(tone.len()),
        "{test}: NgTone.mid in Tones"
    );
    let (size, fs_type) = got.unwrap_or_default();
    let tone_stages = &d.pump.stages[&items[0].id];
    assert!(
        tone_stages
            .iter()
            .any(|s| matches!(s, Stage::WaitingLink { words, step: true } if words.contains("Infrared"))),
        "{test}: the person's step never said: {tone_stages:?}"
    );
    let over = ngfxe_desc::content::Transport::Irda;
    let app = if caps.routes_of(ContentKind::MidletSuite).any(|r| r.transport == over) {
        app_by_infrared(&mut d)
    } else {
        String::from("no Java app by infrared on this phone")
    };
    // back to the idle screen, then the game opened by keys
    keep_screen(&d, keep, "2-infrared");
    d.press("end");
    d.press("end");
    d.rest_by(Driven::softkeys, 60_000_000, 1_500_000_000);
    keep_screen(&d, keep, "3-idle");
    let keys = open_first_game(build);
    launch(&mut d, &keys, keep);
    // the canvas fills the screen with its colour: the MIDlet ran
    let end = d.s.steps() + 1_500_000_000;
    let (mut hit, mut all, mut top) = canvas_share(&d);
    while hit * 2 < all.max(1) {
        assert!(
            d.s.steps() < end,
            "{test}: the game's canvas never filled the screen (its colour on {hit} of {all} pixels, the commonest \
             {top:02X?}; the keys {keys:?})"
        );
        let to = d.s.steps() + (1 << 22);
        d.run_to(to);
        (hit, all, top) = canvas_share(&d);
    }
    keep_screen(&d, keep, "4-game");
    // a second of rest, the machine saved, the end of the run
    let to = d.s.steps() + d.link_step * 1_000;
    d.run_to(to);
    d.command(Command::SaveSnapshot);
    let (end_at, end) = d.saves.last().cloned().expect("the end snapshot");
    d.s.end();
    d.drain();
    let opened: Vec<u64> = d
        .records
        .iter()
        .filter(|r| matches!(r.entry, ReplayEntry::Command(Command::OpenLink { .. })))
        .map(|r| r.step)
        .collect();
    assert_eq!(opened.len(), 2, "{test}: each link opened once, logged: {opened:?}");
    std::fs::write(dir.join("session.ngrl"), &d.log).expect("the log written");
    if let Some(k) = keep {
        let _ = std::fs::write(k.join("flow.txt"), d.pump.said.join("\n"));
    }
    say(&format!(
        "{test}: over the cable NgGame ({} bytes, its JAD made) in Games and NgPic.gif in Graphics; by infrared \
         folder browsing NgTone.mid in Tones (listed: {size} bytes, type {fs_type:#010x}); {app}; {recorded}; 2 refusals in \
         words, nothing sent; the game opened by {} keys: its colour on {hit} of {all} pixels ({top:02X?}); links opened at \
         steps {opened:?}",
        game.len(),
        keys.len()
    ));
    Logged {
        records: std::mem::take(&mut d.records),
        end_at,
        end,
    }
}

/// A Java app (not a game: the launch opens the cable's game) by infrared, into a folder SETPATH makes in Applications:
/// what the phone lists.
fn app_by_infrared(d: &mut Driven) -> String {
    let (test, caps) = (d.test.clone(), d.caps());
    let suite_lands = caps
        .routes_of(ContentKind::MidletSuite)
        .next()
        .expect("a suite's route")
        .lands;
    let app = synth::jar("NgIrApp", 0x0000_00FF, "");
    let items = d.install(
        vec![ContentFile::new("NgIrApp.jar", app.clone())],
        Some(1),
        Duration::from_secs(300),
    );
    assert_eq!(
        items[0].stage,
        Stage::Installed {
            words: format!("NgIrApp: in {suite_lands}")
        },
        "{test}: {} ({:#?})",
        stage_words(&items),
        d.pump.said
    );
    let apps = caps
        .folder(FsFolder::Applications)
        .expect("applications")
        .id
        .expect("applications: its id");
    let folder = d
        .children(apps)
        .into_iter()
        .find(|(_, n, _, t)| n == "NgIrApp" && *t == phonet::FOLDER)
        .map(|(id, ..)| id);
    let Some(folder) = folder else {
        panic!("{test}: no NgIrApp folder in Applications");
    };
    let mut suite = d.listing(folder);
    suite.sort();
    let names: Vec<(&str, u32)> = suite.iter().map(|(n, _, t)| (n.as_str(), *t)).collect();
    assert_eq!(
        names,
        [("NgIrApp.jad", 0x0001_0005), ("NgIrApp.jar", 0x0010_0001)],
        "{test}: the suite's folder holds {suite:?}"
    );
    let setpath = d
        .ups
        .iter()
        .find_map(|(_, u)| match u {
            Update::Note { text, .. } if text.starts_with("OBEX SETPATH making 'NgIrApp'") => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_default();
    format!("the application NgIrApp in its own folder in Applications ({setpath}; its JAD and JAR listed {suite:?})")
}

/// A build that puts nothing in a folder by infrared (it has none, or an inbox alone): the tone over the cable, read
/// back where the caps say, then the game opened and the session ended.
fn over_the_cable_alone(
    test: &str,
    build: &str,
    d: &mut Driven,
    dir: &Path,
    keep: Option<&Path>,
    game: &[u8],
) -> Logged {
    let caps = d.caps();
    let tone = synth::midi(&[60, 64, 67, 72]);
    let items = d.install(
        vec![ContentFile::new("NgTone.mid", tone.clone())],
        None,
        Duration::from_secs(300),
    );
    assert_eq!(
        items[0].stage,
        Stage::Installed {
            words: String::from("NgTone.mid: in Gallery › Tones")
        },
        "{test}: {} ({:#?})",
        stage_words(&items),
        d.pump.said
    );
    let got = d.holds(caps, FsFolder::Tones, "NgTone.mid");
    assert_eq!(
        got.map(|(size, _)| size as usize),
        Some(tone.len()),
        "{test}: NgTone.mid in Tones"
    );
    keep_screen(d, keep, "2-tone");
    d.press("end");
    d.press("end");
    d.rest_by(Driven::softkeys, 60_000_000, 1_500_000_000);
    keep_screen(d, keep, "3-idle");
    let keys = open_first_game(build);
    launch(d, &keys, keep);
    let end = d.s.steps() + 1_500_000_000;
    let (mut hit, mut all, mut top) = canvas_share(d);
    while hit * 2 < all.max(1) {
        assert!(
            d.s.steps() < end,
            "{test}: the game's canvas never filled the screen (its colour on {hit} of {all} pixels, the commonest \
             {top:02X?}; the keys {keys:?})"
        );
        let to = d.s.steps() + (1 << 22);
        d.run_to(to);
        (hit, all, top) = canvas_share(d);
    }
    keep_screen(d, keep, "4-game");
    let to = d.s.steps() + d.link_step * 1_000;
    d.run_to(to);
    d.command(Command::SaveSnapshot);
    let (end_at, end) = d.saves.last().cloned().expect("the end snapshot");
    d.s.end();
    d.drain();
    let opened = d
        .records
        .iter()
        .filter(|r| matches!(r.entry, ReplayEntry::Command(Command::OpenLink { .. })))
        .count();
    assert_eq!(opened, 1, "{test}: the cable's link opened once, logged");
    std::fs::write(dir.join("session.ngrl"), &d.log).expect("the log written");
    if let Some(k) = keep {
        let _ = std::fs::write(k.join("flow.txt"), d.pump.said.join("\n"));
    }
    say(&format!(
        "{test}: over the cable NgGame ({} bytes, its JAD made) in {}, NgPic.gif in Graphics and NgTone.mid in Tones by \
         the build's routes; 3 refusals in words, nothing sent; the game opened by {} keys: its colour on {hit} of \
         {all} pixels ({top:02X?})",
        game.len(),
        caps.routes_of(ContentKind::MidletSuite).next().map_or("", |r| r.lands),
        keys.len()
    ));
    Logged {
        records: std::mem::take(&mut d.records),
        end_at,
        end,
    }
}

/// `ngfxe run --install` at power-on, a game and a tone: its lines, its exit, its log replayed to the same machine.
fn cli(test: &str, build: &str, die: &Path, dir: &Path) {
    let game = dir.join("NgCli.jar");
    let tone = dir.join("NgCli.mid");
    std::fs::write(
        &game,
        synth::jar("NgCli", 0x0000_FFFF, "Nokia-MIDlet-Category: Game\r\n"),
    )
    .expect("written");
    std::fs::write(&tone, synth::midi(&[72, 67])).expect("written");
    let log = dir.join("cli.ngrl");
    let end = dir.join("cli.snap");
    let mut run = vec![
        String::from("run"),
        String::from("--flash"),
        die.display().to_string(),
        String::from("--no-landmarks"),
        String::from("--quiet"),
        String::from("--install"),
        game.display().to_string(),
        tone.display().to_string(),
        String::from("--log"),
        log.display().to_string(),
        String::from("--snapshot-out"),
        end.display().to_string(),
    ];
    // the DSP the build was recorded on, as in `Driven::open`
    run.extend(ngfxe_tests::recorded_dsp(build));
    let (code, so, se) = in_process(&run);
    let lines: Vec<&str> = so.lines().filter(|l| l.starts_with("install ")).collect();
    assert_eq!(
        code,
        0,
        "{test}: ngfxe run --install exited {code}:\n{}\n{se}",
        lines.join("\n")
    );
    let caps = ngfxe_catalogue::caps::by_id(build).expect("the build's caps");
    let suite = caps.routes_of(ContentKind::MidletSuite).next().expect("a route").lands;
    for want in [
        format!("1 NgCli: installed: NgCli: in {suite}"),
        String::from("2 NgCli.mid: installed: NgCli.mid: in Gallery › Tones"),
    ] {
        assert!(
            lines.iter().any(|l| l.ends_with(&want)),
            "{test}: no line ending {want:?}:\n{}",
            lines.join("\n")
        );
    }
    assert_eq!(lines.last(), Some(&"install   2 installed, 0 refused"));
    let end_bytes = std::fs::read(&end).expect("the CLI's end snapshot");
    let steps = d4sn::File::parse(&end_bytes, "cli")
        .map(|f| f.info.steps)
        .expect("a snapshot");
    let again = dir.join("cli-replay.snap");
    let (code, so, se) = in_process(&[
        String::from("run"),
        String::from("--flash"),
        die.display().to_string(),
        String::from("--no-landmarks"),
        String::from("--replay"),
        log.display().to_string(),
        String::from("--steps"),
        steps.to_string(),
        String::from("--snapshot-out"),
        again.display().to_string(),
        String::from("--quiet"),
    ]);
    assert_eq!(code, 0, "{test}: the CLI's replay exited {code}:\n{so}\n{se}");
    let (a, b) = (
        std::fs::read(&end).expect("end"),
        std::fs::read(&again).expect("replay"),
    );
    assert!(
        a == b,
        "{test}: the CLI's replay is not its run at step {steps}:\n  {}",
        sections_differing(&a, &b)
    );
    say(&format!(
        "{test}: ngfxe run --install at power-on: {} lines, exit 0; its log replayed to step {steps}: the same \
         machine",
        lines.len()
    ));
}

fn trial(build: &str) {
    let test = format!("content_install::{build}");
    let Some(die) = ngfxe_tests::selected_die_or_skip(&test, build) else {
        return;
    };
    let scratch = TempDir::in_or_fresh("NGFXE_CONTENT_KEEP", build, &format!("content-{build}"))
        .unwrap_or_else(|e| panic!("{test}: a scratch directory: {e}"));
    let dir = scratch.path();
    let t0 = Instant::now();
    let logged = drive(&test, build, &die, dir, scratch.kept().then_some(dir));
    replay_and_hold(&test, &die, dir, &logged);
    cli(&test, build, &die, dir);
    say(&format!("{test}: PASS ({:.0} s)", t0.elapsed().as_secs_f64()));
}

macro_rules! trials {
    ($($t:ident => $build:literal;)*) => {
        $(
            #[doc = concat!("Content installed on the ", $build, " die.")]
            #[test]
            #[ignore = "a firmware trial: the default tier's content step (cargo xtask validate --tier default)"]
            fn $t() {
                trial($build);
            }
        )*
    };
}

trials! {
    content_on_rh20_0408 => "rh20-0408";
    content_on_rh20_0634 => "rh20-0634";
    content_on_rm37_0310 => "rm37-0310";
    content_on_rm37_0410 => "rm37-0410";
    content_on_rm37_0420 => "rm37-0420";
    content_on_rm37_0440 => "rm37-0440";
    content_on_rh37_v0622 => "rh37-v0622";
    content_on_npl5_v0317 => "npl5-v0317";
    content_on_rm30_v0522 => "rm30-v0522";
    content_on_rh19_v0631 => "rh19-v0631";
    content_on_rh19_v0310 => "rh19-v0310";
}

#[cfg(feature = "tiku")]
trials! {
    content_on_rh12_v0550 => "rh12-v0550";
}
