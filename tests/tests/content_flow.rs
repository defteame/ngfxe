// SPDX-License-Identifier: MPL-2.0

//! The install flow (`ngfxe_app_model::content::flow`) against a fake virtual PC whose phone answers Phonet requests as
//! the six builds did in measured runs (layouts, CRC). Checks each item's stages in order, the lines, one item at a
//! time, the refusals (the check's, the phone's, the link's) and a retry, on `ngfxe-content`'s synthetic fixtures.

use ngfxe_content::fixture as synth;

use std::collections::BTreeMap;
use std::time::Duration;

use ngfxe_app_model::content::flow::{CANCELLED, Flow, FlowOptions, PcPort};
use ngfxe_app_model::content::{ContentFile, PhoneAsk, QueueCmd, RefusedBy, RefusedWhy, Stage, Via};
use ngfxe_app_model::files::FolderHeld;
use ngfxe_bytes::endian::be_u32;
use ngfxe_catalogue::caps;
use ngfxe_desc::Ev;
use ngfxe_desc::content::{
    CardFolder, ContentCaps, ContentKind, FsFolder, InstallRecipe, Route, Transport as Link, TransportCaps, UserStep,
};
use ngfxe_pc::fbus::files::{At, Deleted, FileDone, FileRef};
use ngfxe_pc::fbus::seq::{Exchange, GnokiiIdentity, Script, ScriptResult};
use ngfxe_pc::files::{Drive, Entry, FileAnswer, FileStep};
use ngfxe_pc::irda::session::{FolderPutResult, SendResult, Sent};
use ngfxe_pc::job::{Job, JobError, Outcome};
use ngfxe_pc::{JobId, Transport, Update, irda};
use ngfxe_phonet::fs as phonet;
use ngfxe_phonet::fs::fs_crc16;

/// The fake virtual PC: the jobs given, numbered per link from 1, and those stopped.
#[derive(Default)]
struct Port {
    jobs: Vec<(Transport, JobId, Job)>,
    stopped: Vec<(Transport, JobId)>,
    next: [u32; 4],
    /// Why a job cannot run (a phone without the link), when set.
    refuse: Option<String>,
    /// The USB cable is in the FBUS one's place.
    usb: bool,
}

impl PcPort for Port {
    fn run(&mut self, job: Job) -> Result<JobId, String> {
        if let Some(why) = &self.refuse {
            return Err(why.clone());
        }
        let t = job.transport();
        let n = &mut self.next[t as usize];
        *n += 1;
        let id = JobId(*n);
        self.jobs.push((t, id, job));
        Ok(id)
    }

    fn stop(&mut self, link: Transport, id: JobId) {
        self.stopped.push((link, id));
    }

    fn live(&self, link: Transport) -> bool {
        link != Transport::Fbus || !self.usb
    }
}

impl Port {
    /// The last job given.
    fn last(&self) -> Option<&(Transport, JobId, Job)> {
        self.jobs.last()
    }
}

/// The fake phone's file system: the build's folders by id, the files made and written.
struct Phone {
    caps: &'static ContentCaps,
    next: u32,
    files: BTreeMap<u32, Vec<u8>>,
}

impl Phone {
    fn new(caps: &'static ContentCaps) -> Phone {
        Phone {
            caps,
            next: 0x0001_0070,
            files: BTreeMap::new(),
        }
    }

    fn answer(&mut self, req: &[u8]) -> Vec<u8> {
        let head = |m: u8| vec![0x01, 0x40, 0x00, m, 1, 0x00];
        match req[3] {
            phonet::DETAILS => {
                let id = be_u32(req, 6).unwrap();
                if let Some(b) = self.files.get(&id) {
                    let mut v = head(0x15);
                    v.extend_from_slice(&[0; 4]);
                    v.extend_from_slice(&phonet::object("", b.len() as u32, 0, phonet::ROOT, None));
                    return v;
                }
                let name = self.caps.folders.iter().find(|f| f.id == Some(id)).unwrap().name;
                let mut v = head(0x15);
                v.extend_from_slice(&[0; 4]);
                v.extend_from_slice(&phonet::object(name, 0, phonet::FOLDER, phonet::ROOT, None));
                v
            }
            phonet::FREE => {
                let mut v = head(0x23);
                v.extend_from_slice(&3_000_000u32.to_be_bytes());
                v
            }
            m @ (phonet::MAKE_FOLDER | phonet::CREATE) => {
                let id = self.next;
                self.next += 1;
                self.files.insert(id, Vec::new());
                let mut v = head(m + 1);
                v.extend_from_slice(&id.to_be_bytes());
                v
            }
            phonet::WRITE => {
                let (id, n) = (be_u32(req, 6).unwrap(), be_u32(req, 18).unwrap() as usize);
                self.files.get_mut(&id).unwrap().extend_from_slice(&req[22..22 + n]);
                head(0x0D)[..5].to_vec()
            }
            phonet::CRC => {
                let mut v = head(0x43);
                v.extend_from_slice(&fs_crc16(&self.files[&be_u32(req, 6).unwrap()]).to_be_bytes());
                v
            }
            m => panic!("a request the phone was not asked in the runs: {m:#04x}"),
        }
    }

    /// A delete as the virtual PC's engine does it: each file only while it holds what `files` says.
    fn delete(&mut self, id: JobId, files: &[FileRef]) -> Vec<Update> {
        let done = files
            .iter()
            .map(|f| {
                let At::Id(n) = f.at else { panic!("{f:?}") };
                let holds = self.files.get(&n).is_some_and(|b| match f.crc {
                    Some(crc) => fs_crc16(b) == crc,
                    None => b.is_empty(),
                });
                if holds {
                    self.files.remove(&n);
                    FileDone::Deleted
                } else {
                    FileDone::Changed
                }
            })
            .collect();
        vec![
            Update::Started {
                id,
                what: String::from("delete"),
            },
            Update::Finished {
                id,
                result: Ok(Outcome::Deleted(Deleted { files: done })),
            },
        ]
    }

    /// gnokii's identify: the phone answers who it is (synthetic values).
    fn identify(&self, id: JobId) -> Vec<Update> {
        let g = GnokiiIdentity {
            imei: String::from("???????????????"),
            revision: String::from("V 9.99"),
            date: String::from("01-01-26"),
            product: String::from("XX-99"),
            model: String::from("Phone"),
            ppm: String::from("Z"),
            seconds: 0.002,
        };
        vec![
            Update::Started {
                id,
                what: String::from("identify"),
            },
            Update::Finished {
                id,
                result: Ok(Outcome::GnokiiIdentity(g)),
            },
        ]
    }

    /// A script's updates as the virtual PC sends them: started, progress after each answer (when the script carries
    /// content), finished.
    fn run(&mut self, id: JobId, s: &Script) -> Vec<Update> {
        let mut ups = vec![Update::Started {
            id,
            what: String::from("a script"),
        }];
        let mut answers = Vec::new();
        let mut done = 0;
        for st in &s.steps {
            answers.push(Exchange {
                typ: String::from("6D"),
                payload: self.answer(&st.payload),
                frames: 1,
            });
            done += st.carries;
            if s.total != 0 {
                ups.push(Update::Progress {
                    id,
                    done,
                    total: s.total,
                });
            }
        }
        ups.push(Update::Finished {
            id,
            result: Ok(Outcome::Script(ScriptResult { answers })),
        });
        ups
    }
}

/// Runs the flow until it is idle, each job answered by `phone` (a script) or `other`; returns every stage each item
/// passed through, in order.
fn drive(
    flow: &mut Flow,
    port: &mut Port,
    phone: &mut Phone,
    other: &mut dyn FnMut(JobId, &Job) -> Vec<Update>,
) -> BTreeMap<u32, Vec<Stage>> {
    let mut seen: BTreeMap<u32, Vec<Stage>> = BTreeMap::new();
    let record = |flow: &Flow, seen: &mut BTreeMap<u32, Vec<Stage>>| {
        for i in flow.view().items {
            let v = seen.entry(i.id).or_default();
            if v.last() != Some(&i.stage) {
                v.push(i.stage);
            }
        }
    };
    record(flow, &mut seen);
    let mut answered = 0;
    for _ in 0..200 {
        flow.pump(port, Duration::ZERO);
        record(flow, &mut seen);
        if port.jobs.len() == answered {
            break;
        }
        let (t, id, job) = port.last().cloned().unwrap();
        answered = port.jobs.len();
        let ups = match &job {
            Job::Script(s) => phone.run(id, s),
            Job::Identify { .. } => phone.identify(id),
            Job::FsDelete(files) => phone.delete(id, files),
            j => other(id, j),
        };
        for u in ups {
            flow.update(t, &u);
            record(flow, &mut seen);
        }
    }
    seen
}

fn file(name: &str, bytes: Vec<u8>) -> ContentFile {
    ContentFile::new(name, bytes)
}

#[test]
fn a_suite_is_checked_sent_and_installed_over_the_cable() {
    let c = caps::by_id("rh20-0408").unwrap();
    let jar = synth::jar("NgTest", 0xFF00FF, "Nokia-MIDlet-Category: Game\r\n");
    let mut flow = Flow::new(Some(c));
    let ids = flow.add(vec![file("NgTest.jar", jar.clone())]);
    assert_eq!(ids, [1]);
    let v = flow.view();
    assert_eq!(v.phone, "Nokia 6220 (RH-20), MCU 04.08");
    let item = &v.items[0];
    assert_eq!(
        (item.title.as_str(), item.kind.as_str(), item.files.as_slice()),
        ("NgTest", "a Java app (MIDlet suite)", &[String::from("NgTest.jar")][..])
    );
    assert_eq!(item.stage, Stage::Checked);
    let vias: Vec<Via> = item.routes.iter().map(|r| r.via).collect();
    assert_eq!(
        vias,
        [Via::Cable, Via::Infrared],
        "the cable first, then folder browsing"
    );
    assert_eq!(item.route, Some(0));
    assert!(item.routes[1].before[0].contains("Infrared"), "{:?}", item.routes[1]);
    let jad_len = item.bytes as usize - jar.len();
    assert!(jad_len > 100, "a JAD made for the lone JAR, sent with it");
    assert!(flow.busy());
    let (mut port, mut phone) = (Port::default(), Phone::new(c));
    let seen = drive(&mut flow, &mut port, &mut phone, &mut |_, j| {
        panic!("not a script: {j:?}")
    });
    let stages = &seen[&1];
    assert_eq!(stages[0], Stage::Checked);
    assert_eq!(
        stages[1..3],
        [
            // the virtual PC takes the cable, then asks the phone who it is (a phone still starting is waited for)
            Stage::WaitingLink {
                words: String::from("cable"),
                step: false
            },
            Stage::WaitingLink {
                words: String::from("identifying"),
                step: false
            }
        ]
    );
    assert!(
        stages
            .iter()
            .any(|s| matches!(s, Stage::Sending { done, .. } if *done > 0)),
        "{stages:?}"
    );
    assert!(stages.iter().any(|s| matches!(s, Stage::WaitingPhone { .. })));
    assert_eq!(
        stages.last(),
        Some(&Stage::Installed {
            words: String::from("NgTest: in Games or Applications")
        })
    );
    // every job over the cable: identify, the checks, the folder, the JAD and the JAR each made and written
    assert_eq!(port.jobs.len(), 7);
    assert!(matches!(
        port.jobs[0].2,
        Job::Identify {
            dialect: ngfxe_pc::fbus::Dialect::Gnokii,
            ..
        }
    ));
    assert!(port.jobs.iter().all(|(t, _, _)| *t == Transport::Fbus));
    assert_eq!(
        phone.files.values().filter(|b| **b == jar).count(),
        1,
        "the JAR on the phone"
    );
    assert!(!flow.busy());
    assert_eq!(flow.counts(), (1, 0));
    let lines = flow.take_lines();
    for want in [
        "1 NgTest: checked: a Java app (MIDlet suite)",
        "1 NgTest: installing Games or Applications (cable)",
        "1 NgTest: 100 %",
        "1 NgTest: installed: NgTest: in Games or Applications",
    ] {
        assert!(
            lines.iter().any(|l| l.starts_with(want)),
            "no line {want:?} in {lines:#?}"
        );
    }
    // a game goes to Games: the folder the checks asked about
    let Job::Script(s) = &port.jobs[1].2 else { panic!() };
    let games = c.folder(FsFolder::Games).unwrap().id.unwrap();
    assert_eq!(s.steps[0].payload, phonet::details(games));
}

#[test]
fn a_jad_and_its_jar_are_one_item_and_items_go_one_at_a_time() {
    let c = caps::by_id("rm37-0310").unwrap();
    let jar = synth::jar("NgApp", 0x00FF00, "");
    let jad = synth::jad("NgApp", &jar, "NgApp.jar");
    let mut flow = Flow::new(Some(c));
    let ids = flow.add(vec![
        file("NgApp.jad", jad.clone()),
        file("NgApp.jar", jar),
        file("t.mid", synth::midi(&[60, 64, 67])),
    ]);
    assert_eq!(ids, [1, 2]);
    let v = flow.view();
    assert_eq!(v.items[0].files, [String::from("NgApp.jad"), String::from("NgApp.jar")]);
    assert_eq!(v.items[1].title, "t.mid");
    let (mut port, mut phone) = (Port::default(), Phone::new(c));
    flow.pump(&mut port, Duration::ZERO);
    assert_eq!(port.jobs.len(), 1, "one job at a time");
    assert_eq!(flow.view().items[1].stage, Stage::Checked, "the tone waits its turn");
    let seen = drive(&mut flow, &mut port, &mut phone, &mut |_, j| {
        panic!("not a script: {j:?}")
    });
    assert!(matches!(seen[&1].last(), Some(Stage::Installed { .. })));
    assert_eq!(
        seen[&2].last(),
        Some(&Stage::Installed {
            words: String::from("t.mid: in Gallery › Tones")
        })
    );
    // the given JAD, beside its JAR
    assert!(phone.files.values().any(|b| *b == jad));
}

#[test]
fn infrared_waits_for_the_person_s_step_and_a_retry_goes_again() {
    let c = caps::by_id("rm37-0440").unwrap();
    let gif = synth::gif();
    let mut flow = Flow::with(
        Some(c),
        FlowOptions {
            prefer: Some(Link::Irda),
            ..FlowOptions::default()
        },
    );
    flow.add(vec![file("p.gif", gif.clone())]);
    assert_eq!(flow.view().items[0].route, Some(1), "the person's preference: infrared");
    let (mut port, mut phone) = (Port::default(), Phone::new(c));
    // first the phone's infrared is off: the discovery finds nobody
    let off = |id: JobId, _: &Job| {
        vec![
            Update::Started {
                id,
                what: String::new(),
            },
            Update::Finished {
                id,
                result: Err(JobError::Irda(irda::Error::NotFound(String::from(
                    "no device answered the discovery (is infrared on?)",
                )))),
            },
        ]
    };
    let seen = drive(&mut flow, &mut port, &mut phone, &mut { off });
    // the person's step alone (the PC looks for the phone meanwhile)
    let step = "Turn on infrared: Menu › Connectivity › Infrared";
    assert!(
        seen[&1].contains(&Stage::WaitingLink {
            words: String::from(step),
            step: true
        }),
        "{:?}",
        seen[&1]
    );
    assert_eq!(
        seen[&1].last(),
        Some(&Stage::Refused {
            words: String::from("putting 1 file(s) over infrared: no device answered the discovery (is infrared on?)"),
            by: RefusedBy::Link,
            why: RefusedWhy::NoAnswer,
            left: false
        })
    );
    let Job::FolderPut(put) = &port.jobs[0].2 else {
        panic!("{:?}", port.jobs)
    };
    assert_eq!(
        (put.folder(), put.objects[0].0.as_str()),
        (String::from("predefgallery/predefgraphics"), "p.gif")
    );
    // infrared on: the retry goes again, and the phone takes it
    flow.command(QueueCmd::Retry { item: 1 });
    assert_eq!(flow.view().items[0].stage, Stage::Checked);
    let total = gif.len() as u64;
    let on = |id: JobId, j: &Job| {
        let Job::FolderPut(p) = j else { panic!() };
        vec![
            Update::Started {
                id,
                what: String::new(),
            },
            Update::Progress { id, done: 0, total },
            Update::Progress { id, done: total, total },
            Update::Finished {
                id,
                result: Ok(Outcome::FolderPut(FolderPutResult {
                    put: p
                        .objects
                        .iter()
                        .map(|(n, b)| Sent {
                            name: n.clone(),
                            bytes: b.len(),
                            packets: 2,
                        })
                        .collect(),
                    ..FolderPutResult::default()
                })),
            },
        ]
    };
    let seen = drive(&mut flow, &mut port, &mut phone, &mut { on });
    let stages = &seen[&1];
    assert!(stages.contains(&Stage::Sending { done: 0, total }), "{stages:?}");
    assert!(stages.iter().any(|s| matches!(s, Stage::WaitingPhone { .. })));
    assert_eq!(
        stages.last(),
        Some(&Stage::Installed {
            words: String::from("p.gif: in Gallery › Graphics")
        })
    );
}

#[test]
fn refusals_are_said_in_words_and_send_nothing() {
    let c = caps::by_id("rm37-0410").unwrap();
    let mut flow = Flow::new(Some(c));
    let big = synth::jar_padded("NgBig", 70_000);
    let jar = synth::jar("NgOne", 1, "");
    let wrong = synth::jad("NgTwo", &jar, "NgOne.jar");
    flow.add(vec![
        file("voice.amr", b"#!AMR\n\x3c\x00\x00\x00".to_vec()),
        file("NgBig.jar", big),
        file("NgOne.jad", wrong),
        file("NgOne.jar", jar),
        file("notes.txt", b"hello".to_vec()),
    ]);
    let words: Vec<(String, RefusedBy)> = flow
        .view()
        .items
        .iter()
        .map(|i| match &i.stage {
            Stage::Refused { words, by, .. } => (format!("{}: {words}", i.title), *by),
            s => panic!("{} not refused: {s:?}", i.title),
        })
        .collect();
    assert_eq!(words.len(), 4, "{words:#?}");
    assert!(words.iter().all(|(_, by)| *by == RefusedBy::Check));
    let not_taken = |s: &Stage| {
        matches!(
            s,
            Stage::Refused {
                why: RefusedWhy::NotTaken,
                left: false,
                ..
            }
        )
    };
    assert!(flow.view().items.iter().all(|i| not_taken(&i.stage)));
    assert_eq!(
        words[0].0,
        format!("voice.amr: {} does not take an AMR recording", c.title)
    );
    assert!(
        words[1].0.starts_with("NgBig: the JAR is ")
            && words[1]
                .0
                .ends_with("runs suites of at most 65536 bytes (it would list this one as broken)"),
        "{}",
        words[1].0
    );
    assert!(
        words[2]
            .0
            .contains("the JAD says MIDlet-Name is \"NgTwo\" and the JAR's manifest says \"NgOne\"")
            && words[2].0.contains("broken"),
        "{}",
        words[2].0
    );
    assert!(words[3].0.starts_with("notes.txt: "), "{}", words[3].0);
    let mut port = Port::default();
    flow.pump(&mut port, Duration::ZERO);
    assert!(port.jobs.is_empty(), "nothing sent");
    assert!(!flow.busy());
    assert_eq!(flow.counts(), (0, 4));
    // a phone whose caps are not known refuses everything
    let mut flow = Flow::new(None);
    flow.add(vec![file("t.mid", synth::midi(&[60]))]);
    assert!(matches!(
        &flow.view().items[0].stage,
        Stage::Refused { words, by: RefusedBy::Check, .. } if words.contains("content caps are not known")
    ));
    assert_eq!(flow.view().phone, "");
}

#[test]
fn the_phone_s_refusal_the_link_s_and_a_snapshot_s_stop() {
    let c = caps::by_id("rh20-0634").unwrap();
    let midi = synth::midi(&[60]);
    let one = |by_irda: bool, result: Result<Outcome, JobError>| {
        let mut flow = Flow::with(
            Some(c),
            FlowOptions {
                prefer: by_irda.then_some(Link::Irda),
                ..FlowOptions::default()
            },
        );
        flow.add(vec![file("t.mid", midi.clone())]);
        let (mut port, mut phone) = (Port::default(), Phone::new(c));
        let r = result.clone();
        let mut answer = move |id: JobId, _: &Job| vec![Update::Finished { id, result: r.clone() }];
        let seen = drive(&mut flow, &mut port, &mut phone, &mut answer);
        seen[&1].last().cloned().unwrap()
    };
    assert_eq!(
        one(
            true,
            Err(JobError::Irda(irda::Error::Refused {
                what: String::from("SETPATH 'predeftones'"),
                code: 0xC4
            }))
        ),
        Stage::refused(
            String::from(
                "putting 1 file(s) over infrared: the phone has no such folder (Not Found) (the phone's answer to \
                 OBEX SETPATH 'predeftones': 0xc4)"
            ),
            RefusedBy::Phone
        )
    );
    assert_eq!(
        one(
            true,
            Err(JobError::Stopped(String::from("the phone went back to a snapshot")))
        ),
        Stage::Refused {
            words: String::from("putting 1 file(s) over infrared: the phone went back to a snapshot"),
            by: RefusedBy::Stopped,
            why: RefusedWhy::Stopped,
            left: false
        }
    );
    // a phone without the link: the port says so
    let mut flow = Flow::new(Some(c));
    flow.add(vec![file("t.mid", midi)]);
    let mut port = Port {
        refuse: Some(String::from("This phone has no FBUS link")),
        ..Port::default()
    };
    flow.pump(&mut port, Duration::ZERO);
    assert_eq!(
        flow.view().items[0].stage,
        Stage::refused(String::from("This phone has no FBUS link"), RefusedBy::Link)
    );
}

/// How long the cable takes is said of a large file until the phone has it, and not while the USB cable is in its place.
#[test]
fn the_cable_s_time_is_said_while_a_file_is_to_go_over_it() {
    let c = caps::by_id("rh20-0408").unwrap();
    // a phone that takes music over the cable
    let mut routes = c.routes.to_vec();
    let tones = *routes
        .iter()
        .find(|r| r.kind == ContentKind::Midi && r.transport == Link::Fbus)
        .unwrap();
    routes.push(Route {
        kind: ContentKind::Mp3,
        ..tones
    });
    let c: &'static ContentCaps = Box::leak(Box::new(ContentCaps {
        routes: routes.leak(),
        ..*c
    }));
    let mut song = include_bytes!("../media/tone660-info.mp3").to_vec();
    song.resize(420_000, 0);
    let mut flow = Flow::new(Some(c));
    flow.add(vec![file("Song.mp3", song)]);
    let told = |flow: &Flow| flow.view().items[0].warnings.clone();
    let slow = told(&flow);
    assert!(
        matches!(&slow[..], [w] if w.starts_with("About a minute over the cable")),
        "{slow:?}"
    );
    let note = |l: &String| l.starts_with("1 Song.mp3: note: About a minute");
    assert!(flow.take_lines().iter().any(note));

    let mut port = Port {
        usb: true,
        ..Port::default()
    };
    flow.pump(&mut port, Duration::ZERO);
    assert_eq!(told(&flow), Vec::<String>::new(), "over USB it is quick");
    let _ = flow.take_changed();
    port.usb = false;
    flow.pump(&mut port, Duration::ZERO);
    assert!(flow.take_changed(), "the page is told");
    assert_eq!(told(&flow), slow);

    drive(&mut flow, &mut port, &mut Phone::new(c), &mut |_, j| {
        panic!("not a script: {j:?}")
    });
    let stage = flow.view().items[0].stage.clone();
    assert!(matches!(stage, Stage::Installed { .. }), "{stage:?}");
    assert_eq!(told(&flow), Vec::<String>::new(), "it is on the phone");
}

#[test]
fn the_person_chooses_a_route_and_the_list_is_kept_tidy() {
    let c = caps::by_id("rh20-0408").unwrap();
    let mut flow = Flow::new(Some(c));
    flow.add(vec![file("j.jpg", synth::jpeg())]);
    let v = flow.view();
    let vias: Vec<Via> = v.items[0].routes.iter().map(|r| r.via).collect();
    assert_eq!(
        vias,
        [Via::Cable, Via::Infrared, Via::Infrared],
        "the cable, folder browsing, 04.08's inbox"
    );
    // the inbox's route by where the picture lands (the phone asks where to save it) and its link
    assert_eq!(
        v.items[0].routes[2].words,
        "a Gallery folder the person picks (infrared)"
    );
    assert!(!v.items[0].routes[2].after.is_empty(), "the phone asks the person");
    flow.command(QueueCmd::Route { item: 1, route: 2 });
    assert_eq!(flow.view().items[0].route, Some(2));
    let mut port = Port::default();
    flow.pump(&mut port, Duration::ZERO);
    assert!(
        matches!(&port.jobs[0].2, Job::ObexPush { mime: Some(m), .. } if m == "image/jpeg"),
        "{:?}",
        port.jobs
    );
    // a running item keeps its route and cannot be removed; Clear drops the ended
    flow.command(QueueCmd::Route { item: 1, route: 0 });
    assert_eq!(flow.view().items[0].route, Some(2));
    flow.command(QueueCmd::Remove { item: 1 });
    assert_eq!(flow.view().items.len(), 1, "not while it runs");
    flow.add(vec![file("x.amr", b"#!AMR\n".to_vec())]);
    flow.command(QueueCmd::Clear);
    assert_eq!(
        flow.view().items.len(),
        1,
        "the refused one cleared, the running one kept"
    );
    assert!(flow.take_changed());
    assert!(!flow.take_changed());
    // the caps index: every registered build's caps (counted from the catalogue, not pinned)
    assert_eq!(
        caps::all().count(),
        ngfxe_catalogue::CATALOGUE
            .builds()
            .filter(|(_, b)| b.content.is_some())
            .count()
    );
}

/// The infrared session that hands one file over: it began, and the phone took all of it.
fn pushed(id: JobId, j: &Job) -> Vec<Update> {
    let Job::ObexPush { name, data, .. } = j else {
        panic!("{j:?}")
    };
    let sent = SendResult {
        sent: Some(Sent {
            name: name.clone(),
            bytes: data.len(),
            packets: 2,
        }),
        phone_nickname: String::from("phone"),
    };
    vec![
        Update::Started {
            id,
            what: String::new(),
        },
        Update::Finished {
            id,
            result: Ok(Outcome::Pushed(sent)),
        },
    ]
}

/// What goes into a phone's Inbox is sent, not installed. A program is installed once the phone's own list has it, and that
/// is said of nothing else.
#[test]
fn a_program_in_the_inbox_is_installed_once_the_phone_lists_it() {
    const fn to_inbox(kind: ContentKind, mime: &'static str, lands: &'static str) -> Route {
        Route {
            kind,
            transport: Link::Irda,
            recipe: InstallRecipe::ObexInbox { mime },
            lands,
            after: &[],
            ev: Ev::d("made for this test"),
        }
    }
    static ROUTES: [Route; 2] = [
        to_inbox(ContentKind::MidletSuite, "application/java-archive", "Menu"),
        to_inbox(ContentKind::Gif, "image/gif", "Messaging › Inbox"),
    ];
    let caps: &'static ContentCaps = Box::leak(Box::new(ContentCaps {
        routes: &ROUTES,
        ..*caps::by_id("rh20-0408").unwrap()
    }));
    let mut flow = Flow::new(Some(caps));
    flow.add(vec![
        file("NgApp.jar", synth::jar("NgApp", 0x00FF00, "")),
        file("p.gif", synth::gif()),
    ]);
    // said before anything goes: the phone's list has to be read before the phone installs
    let listed: Vec<bool> = flow.view().items.iter().map(|i| i.routes[0].listed).collect();
    assert_eq!(listed, [true, false]);
    let (mut port, mut phone) = (Port::default(), Phone::new(caps));
    let seen = drive(&mut flow, &mut port, &mut phone, &mut pushed);
    let sent = |ask, late| Stage::Sent { ask, late };
    assert_eq!(seen[&1].last(), Some(&sent(Some(PhoneAsk::Inbox), false)));
    assert_eq!(seen[&2].last(), Some(&sent(None, false)));
    assert_eq!(flow.counts(), (2, 0));
    let say = |flow: &mut Flow, item, there| {
        flow.command(QueueCmd::Listed { item, there });
        flow.view().items[item as usize - 1].stage.clone()
    };
    assert_eq!(say(&mut flow, 2, true), sent(None, false), "no program");
    assert_eq!(say(&mut flow, 1, false), sent(Some(PhoneAsk::Inbox), true));
    // its person took their time
    let installed = Stage::Installed {
        words: String::from("NgApp: in Menu"),
    };
    assert_eq!(say(&mut flow, 1, true), installed);
    assert_eq!(say(&mut flow, 1, false), installed, "it stays");
}

/// A file the phone's person did not let in is told from one the phone has no room for; a phone that is gone after a part of
/// the file has stopped, and one that never answered did not answer.
#[test]
fn a_refusal_says_of_what_kind_it_is() {
    let c = caps::by_id("rh20-0408").unwrap();
    let card = synth::vcard("Iris", "Tester", "+15550099");
    let refused = |code| {
        Err(JobError::Irda(irda::Error::Refused {
            what: String::from("PUT 'iris.vcf'"),
            code,
        }))
    };
    let gone = || Err(JobError::Irda(irda::Error::Timeout(String::from("silence"))));
    let half = card.len() as u64 / 2;
    for (done, result, want) in [
        (0, refused(0xC3), RefusedWhy::Declined),
        (half, refused(0xCD), RefusedWhy::NoRoom),
        (0, gone(), RefusedWhy::NoAnswer),
        (half, gone(), RefusedWhy::Stopped),
    ] {
        let mut flow = Flow::with(
            Some(c),
            FlowOptions {
                prefer: Some(Link::Irda),
                ..FlowOptions::default()
            },
        );
        flow.add(vec![file("iris.vcf", card.clone())]);
        let (mut port, mut phone) = (Port::default(), Phone::new(c));
        let total = card.len() as u64;
        let mut answer = |id: JobId, _: &Job| {
            vec![
                Update::Started {
                    id,
                    what: String::new(),
                },
                Update::Progress { id, done, total },
                Update::Finished {
                    id,
                    result: result.clone(),
                },
            ]
        };
        let seen = drive(&mut flow, &mut port, &mut phone, &mut answer);
        let end = seen[&1].last();
        assert!(
            matches!(end, Some(Stage::Refused { why, left: false, .. }) if *why == want),
            "{want:?}: {end:?}"
        );
    }
}

/// A person cancels: an item waiting its turn at once; the one being sent has its job stopped, the part the phone took
/// deleted, and the queue goes on with the next. Cancel all stops the queue.
#[test]
fn a_cancel_stops_an_item_takes_back_its_part_and_the_queue_goes_on() {
    let c = caps::by_id("rh20-0408").unwrap();
    let bmp = synth::bmp(64, 64);
    let midi = synth::midi(&[60, 64, 67]);
    let mut flow = Flow::new(Some(c));
    let ids = flow.add(vec![
        file("b.bmp", bmp.clone()),
        file("t.mid", midi.clone()),
        file("p.gif", synth::gif()),
    ]);
    assert_eq!(ids, [1, 2, 3]);
    flow.command(QueueCmd::Cancel { item: 3 });
    let cancelled = Stage::Cancelled { words: String::new() };
    assert_eq!(flow.view().items[2].stage, cancelled, "a waiting item at once");
    let (mut port, mut phone) = (Port::default(), Phone::new(c));
    // the picture runs up to its writes; the phone takes two pieces of them
    let (t, id) = loop {
        flow.pump(&mut port, Duration::ZERO);
        let (t, id, job) = port.last().cloned().unwrap();
        let ups = match &job {
            Job::Script(s) if s.total > 0 => {
                for st in s.steps.iter().take(2) {
                    let _ = phone.answer(&st.payload);
                }
                flow.update(
                    t,
                    &Update::Progress {
                        id,
                        done: 8192,
                        total: s.total,
                    },
                );
                break (t, id);
            }
            Job::Script(s) => phone.run(id, s),
            Job::Identify { .. } => phone.identify(id),
            j => panic!("{j:?}"),
        };
        for u in ups {
            flow.update(t, &u);
        }
    };
    assert!(
        phone.files.values().any(|b| b[..] == bmp[..8192]),
        "two pieces on the phone"
    );
    flow.command(QueueCmd::Cancel { item: 1 });
    assert_eq!(flow.view().items[0].stage, Stage::Cancelling);
    let jobs = port.jobs.len();
    flow.pump(&mut port, Duration::ZERO);
    assert_eq!(port.stopped, [(t, id)], "the job stopped");
    assert_eq!(port.jobs.len(), jobs, "nothing else until it ends");
    // a progress the link sent before it stopped moves nothing
    flow.update(
        t,
        &Update::Progress {
            id,
            done: 12288,
            total: bmp.len() as u64,
        },
    );
    assert_eq!(flow.view().items[0].stage, Stage::Cancelling);
    let stopped = Err(JobError::Stopped(String::from(CANCELLED)));
    flow.update(t, &Update::Finished { id, result: stopped });
    let seen = drive(&mut flow, &mut port, &mut phone, &mut |_, j| panic!("{j:?}"));
    assert_eq!(seen[&1].last(), Some(&cancelled));
    assert_eq!(
        seen[&2].last(),
        Some(&Stage::Installed {
            words: String::from("t.mid: in Gallery › Tones")
        }),
        "the queue goes on"
    );
    assert_eq!(
        seen[&3],
        std::slice::from_ref(&cancelled),
        "the cancelled one never ran"
    );
    let kept: Vec<Vec<u8>> = phone.files.values().filter(|b| !b.is_empty()).cloned().collect();
    assert_eq!(kept, std::slice::from_ref(&midi), "the tone alone");
    let lines = flow.take_lines();
    for want in ["3 p.gif: cancelled", "1 b.bmp: cancelling", "1 b.bmp: cancelled"] {
        assert!(lines.iter().any(|l| l == want), "no line {want:?} in {lines:#?}");
    }
    assert_eq!(flow.counts(), (1, 0), "a cancel is no refusal");
    // Cancel all: the one running and the one waiting; the queue stops
    flow.command(QueueCmd::Clear);
    flow.add(vec![file("u.mid", midi.clone()), file("v.mid", midi)]);
    flow.pump(&mut port, Duration::ZERO);
    let (t, id, job) = port.last().cloned().unwrap();
    assert!(matches!(job, Job::Identify { .. }), "{job:?}");
    flow.command(QueueCmd::CancelAll);
    flow.pump(&mut port, Duration::ZERO);
    assert_eq!(port.stopped.last(), Some(&(t, id)));
    flow.update(
        t,
        &Update::Finished {
            id,
            result: Err(JobError::Stopped(String::from(CANCELLED))),
        },
    );
    flow.pump(&mut port, Duration::ZERO);
    let v = flow.view();
    assert!(v.items.iter().all(|i| i.stage == cancelled), "{:?}", v.items);
    assert_eq!(port.last().unwrap().1, id, "nothing more ran");
    assert!(!flow.busy());
}

/// The fake phone's drives as PC Suite's service shows them: the files by their paths, and its installer.
#[derive(Default)]
struct Drives {
    card: bool,
    /// The letter the phone has for the card's drive; Series 60's `E:` where none is given.
    letter: Option<&'static str>,
    files: BTreeMap<String, Vec<u8>>,
    /// What its installer asks its person about.
    asks: Option<String>,
    /// How often it still refuses to open a file after a program was installed: its installer closes.
    closing: u8,
    /// Its installer keeps the file it has: a delete is refused meanwhile.
    holds: bool,
    /// The step in the middle of which its cable comes out.
    leaves: Option<Step>,
}

/// Which of a job's steps is meant.
type Step = fn(&FileStep) -> bool;

impl Drives {
    fn step(&mut self, s: &FileStep) -> FileAnswer {
        let refused = |code| FileAnswer::Refused {
            what: String::new(),
            code,
        };
        match s {
            FileStep::Drives => {
                let letters = [("C:", true), (self.letter.unwrap_or("E:"), self.card)]
                    .into_iter()
                    .filter(|d| d.1);
                let drive = |(path, _): (&str, bool)| Drive {
                    path: path.to_owned(),
                    ..Drive::default()
                };
                FileAnswer::Drives(letters.map(drive).collect())
            }
            FileStep::List { path } => {
                let entry = |name: &str| Entry {
                    name: name.to_owned(),
                    ..Entry::default()
                };
                let here = |p: &String| p.rsplit_once('\\').filter(|(f, _)| f == path).map(|(_, n)| entry(n));
                FileAnswer::Entries(self.files.keys().filter_map(here).collect())
            }
            FileStep::Write {
                path, data, replace, ..
            } => {
                if self.files.contains_key(path) && !replace {
                    return FileAnswer::Exists;
                }
                self.files.insert(path.clone(), data.clone());
                FileAnswer::Done
            }
            FileStep::Open { .. } if self.asks.is_some() => refused(0xC9),
            FileStep::Open { .. } if self.closing > 0 => {
                self.closing -= 1;
                refused(0xC9)
            }
            FileStep::Open { path } => {
                self.asks = Some(path.clone());
                FileAnswer::Done
            }
            FileStep::Delete { path } if self.holds && self.asks.as_ref() == Some(path) => refused(0xC8),
            FileStep::Delete { path } => match self.files.remove(path) {
                Some(_) => FileAnswer::Done,
                None => refused(0xC4),
            },
            s => panic!("{s:?}"),
        }
    }

    /// A job over the cable: it began, the bytes of its file went, and it ended.
    fn job(&mut self, id: JobId, j: &Job) -> Vec<Update> {
        let Job::Files { steps, .. } = j else { panic!("{j:?}") };
        let mut ups = vec![Update::Started {
            id,
            what: String::new(),
        }];
        for s in steps {
            // a list's bytes, then a file's
            let (done, total) = match s {
                FileStep::Write { data, .. } if self.leaves.is_some() => (1, data.len() as u64),
                FileStep::Write { data, .. } => (data.len() as u64, data.len() as u64),
                _ => (91, 91),
            };
            ups.push(Update::Progress { id, done, total });
        }
        let result = if self.leaves.is_some_and(|at| steps.iter().any(at)) {
            let left = irda::Error::Timeout(String::from("the phone left the USB cable"));
            Err(JobError::Link(left))
        } else {
            Ok(Outcome::Files(steps.iter().map(|s| self.step(s)).collect()))
        };
        ups.push(Update::Finished { id, result });
        ups
    }

    /// Its person said Yes to every question: the phone deletes the file by itself.
    fn installs(&mut self) {
        let path = self.asks.take().expect("its installer asks");
        self.files.remove(&path).expect("the file is there until then");
    }
}

/// A phone whose PC Suite service shows its drives, over the USB cable.
fn with_drives() -> &'static ContentCaps {
    drives_of(false)
}

/// The same; `stays`: it leaves an opened file where it is.
fn drives_of(stays: bool) -> &'static ContentCaps {
    const fn route(
        kind: ContentKind,
        (card, phone): (Option<CardFolder>, &'static str),
        lands: &'static str,
        stays: bool,
    ) -> Route {
        const ASKS: &[UserStep] = &[UserStep {
            text: "Answer its questions",
            ev: Ev::d("made for this test"),
        }];
        let open = kind.is_app();
        Route {
            kind,
            transport: Link::Usb,
            recipe: InstallRecipe::PcSuiteFile {
                card,
                phone,
                open,
                stays: open && stays,
            },
            lands,
            after: if open { ASKS } else { &[] },
            ev: Ev::d("made for this test"),
        }
    }
    const PICTURES: CardFolder = CardFolder {
        path: "E:\\Images",
        lands: "Memory card › Images",
    };
    const fn routes(stays: bool) -> [Route; 2] {
        [
            route(ContentKind::MidletSuite, (None, "Nokia"), "Menu", stays),
            route(
                ContentKind::Gif,
                (Some(PICTURES), "Nokia\\Images"),
                "Gallery › Images",
                stays,
            ),
        ]
    }
    static ROUTES: [[Route; 2]; 2] = [routes(false), routes(true)];
    static CABLE: [TransportCaps; 1] = [TransportCaps {
        transport: Link::Usb,
        before: &[],
        ev: Ev::d("made for this test"),
    }];
    Box::leak(Box::new(ContentCaps {
        transports: &CABLE,
        routes: &ROUTES[usize::from(stays)],
        ..*caps::by_id("rh20-0408").unwrap()
    }))
}

fn over_usb(caps: &'static ContentCaps) -> Flow {
    Flow::with(
        Some(caps),
        FlowOptions {
            links: vec![Link::Usb],
            ..FlowOptions::default()
        },
    )
}

/// Time passes in the queue until no job is left to answer.
fn pass(flow: &mut Flow, port: &mut Port, drives: &mut Drives, now: Duration) {
    loop {
        let jobs = port.jobs.len();
        flow.pump(port, now);
        let Some((t, id, job)) = port.jobs.get(jobs).cloned() else {
            return;
        };
        for u in drives.job(id, &job) {
            flow.update(t, &u);
        }
    }
}

/// Pictures go to the card where one is in, else to the phone, and the queue says which: both before it is known, then the
/// one the file is in. A name that is taken is the person's to decide, and the phone's own file stays theirs until they say
/// so.
#[test]
fn a_picture_goes_to_the_card_and_a_taken_name_is_asked_about() {
    let caps = with_drives();
    for (card, path, place) in [
        (true, "E:\\Images\\p.gif", "Memory card › Images"),
        (false, "C:\\Nokia\\Images\\p.gif", "Gallery › Images"),
    ] {
        let mut flow = over_usb(caps);
        flow.add(vec![file("p.gif", synth::gif())]);
        assert_eq!(
            flow.view().items[0].routes[0].words,
            "Memory card › Images or Gallery › Images, over the USB cable"
        );
        let mut drives = Drives {
            card,
            ..Drives::default()
        };
        let (mut port, mut phone) = (Port::default(), Phone::new(caps));
        let seen = drive(&mut flow, &mut port, &mut phone, &mut |id, j| drives.job(id, j));
        let total = synth::gif().len() as u64;
        assert_eq!(
            seen[&1],
            [
                Stage::Checked,
                Stage::Connecting,
                Stage::WaitingPhone {
                    words: String::from("filing"),
                    ask: None
                },
                Stage::Installed {
                    words: format!("p.gif: in {place}")
                },
            ],
            "{total} bytes, and none of a list's"
        );
        assert_eq!(drives.files.keys().collect::<Vec<_>>(), [path]);

        // the same name again
        let mine = b"the person's own".to_vec();
        for (replace, kept) in [(true, 1), (false, 2)] {
            drives.files.insert(path.to_owned(), mine.clone());
            flow.command(QueueCmd::Clear);
            let item = flow.add(vec![file("p.gif", synth::gif())])[0];
            pass(&mut flow, &mut port, &mut drives, Duration::ZERO);
            let taken = Stage::NameTaken {
                name: String::from("p.gif"),
            };
            assert_eq!(flow.view().items[0].stage, taken);
            assert_eq!(drives.files[path], mine, "untouched until its person says so");
            flow.command(QueueCmd::Name { item, replace });
            pass(&mut flow, &mut port, &mut drives, Duration::ZERO);
            assert!(matches!(flow.view().items[0].stage, Stage::Installed { .. }));
            assert_eq!(drives.files.len(), kept);
            assert_eq!(drives.files[path] == mine, !replace);
        }
        assert!(drives.files.keys().any(|p| p.ends_with("\\p (2).gif")));
        assert!(!flow.busy());
    }
}

/// The 9500 and the 7710: a file of each kind is said to be where it went, on the card by the name its listing in *Phone
/// content* has for the folder, else in *My files*.
#[cfg(feature = "upp-omap1")]
#[test]
fn a_file_is_said_to_be_where_the_phone_shows_it() {
    use ngfxe_app_files::places::{CARD, on_my_files};
    let named = |path: &str| -> String {
        let folders = path.split('\\').skip(1).map(str::to_owned);
        on_my_files(&[CARD.to_owned()].into_iter().chain(folders).collect::<Vec<_>>()).join(" › ")
    };
    let clip = b"\0\0\0\x18ftyp3gp5\0\0\0\x003gp53gp4".to_vec();
    let files = [
        ("p.gif", synth::gif(), "D:\\Images", "My files › Images"),
        ("t.mid", synth::midi(&[60, 64]), "D:\\Sounds", "My files › Sound clips"),
        ("v.3gp", clip, "D:\\Videos", "My files › Video clips"),
        ("n.txt", b"a note".to_vec(), "D:", "My files › Downloaded"),
    ];
    for id in ["ra2-v4.55.01", "rm12-v2.300"] {
        let caps = caps::by_id(id).expect("its caps");
        for card in caps.routes.iter().filter_map(|r| r.recipe.card_folder()) {
            assert_eq!(card.lands, named(card.path), "{id}: {}", card.path);
        }
        for ((name, bytes, on_card, own), card) in files.iter().flat_map(|f| [(f, true), (f, false)]) {
            let mut flow = over_usb(caps);
            flow.add(vec![file(name, bytes.clone())]);
            let mut drives = Drives {
                card,
                letter: Some("D:"),
                ..Drives::default()
            };
            pass(&mut flow, &mut Port::default(), &mut drives, Duration::ZERO);
            let place = if card { named(on_card) } else { String::from(*own) };
            let words = format!("{name}: in {place}");
            assert_eq!(flow.view().items[0].stage, Stage::Installed { words }, "{id}");
            let path = drives.files.keys().next().expect("the file");
            assert_eq!(path.starts_with("D:"), card, "{id}: {path}");
        }
    }
}

/// A program goes into the phone's own memory and is opened there: the phone's installer asks its person, and it is
/// installed once the phone has deleted the file; nothing is left to answer then. The next one waits its turn, and for the
/// installer to close.
#[test]
fn a_program_is_given_to_the_phone_s_installer() {
    let caps = with_drives();
    let mut flow = over_usb(caps);
    let app = |n: &str| file(&format!("{n}.jar"), synth::jar(n, 0x00FF00, ""));
    flow.add(vec![app("One"), app("Two")]);
    assert!(flow.view().items.iter().all(|i| i.routes[0].listed));
    let mut drives = Drives {
        card: true,
        ..Drives::default()
    };
    let mut port = Port::default();
    let at = Duration::from_secs;
    let asks = Stage::WaitingPhone {
        words: String::from("its installer asks"),
        ask: Some(PhoneAsk::Install),
    };
    let stage = |flow: &Flow, k: usize| flow.view().items[k].stage.clone();
    pass(&mut flow, &mut port, &mut drives, at(1));
    assert_eq!(stage(&flow, 0), asks);
    assert_eq!(drives.asks.as_deref(), Some("C:\\Nokia\\One.jar"));
    // its person is not done: a look now and then changes nothing
    let jobs = port.jobs.len();
    pass(&mut flow, &mut port, &mut drives, at(2));
    assert_eq!(port.jobs.len(), jobs, "not at once");
    pass(&mut flow, &mut port, &mut drives, at(4));
    assert_eq!((port.jobs.len(), stage(&flow, 0)), (jobs + 1, asks.clone()));
    assert_eq!(stage(&flow, 1), Stage::Checked, "the phone runs one installer");
    drives.installs();
    drives.closing = 2;
    pass(&mut flow, &mut port, &mut drives, at(7));
    let installed = |n: &str| Stage::Installed {
        words: format!("{n}: in Menu"),
    };
    assert_eq!(stage(&flow, 0), installed("One"));
    let jobs = port.jobs.len();
    pass(&mut flow, &mut port, &mut drives, at(9));
    assert_eq!((port.jobs.len(), drives.closing), (jobs + 1, 0), "asked again");
    assert!(drives.asks.is_none() && !matches!(stage(&flow, 1), Stage::Refused { .. }));
    pass(&mut flow, &mut port, &mut drives, at(11));
    assert_eq!(stage(&flow, 1), asks);
    drives.installs();
    pass(&mut flow, &mut port, &mut drives, at(14));
    assert_eq!(stage(&flow, 1), installed("Two"));
    assert!(drives.files.is_empty() && !flow.busy());
}

/// A phone that leaves an opened file there refuses its delete while its installer has it, but not while the installer only
/// starts: it is left alone for half a minute. Once the file is gone the program was sent, installed or not: no list is waited
/// for, and the next one goes.
#[test]
fn a_program_whose_file_stays_is_sent_once_the_installer_lets_go() {
    let mut flow = over_usb(drives_of(true));
    let app = |n: &str| file(&format!("{n}.jar"), synth::jar(n, 0x00FF00, ""));
    flow.add(vec![app("One"), app("Two")]);
    assert!(flow.view().items.iter().all(|i| !i.routes[0].listed));
    let mut port = Port::default();
    let mut drives = Drives::default();
    let at = Duration::from_secs;
    let stage = |flow: &Flow, k: usize| flow.view().items[k].stage.clone();
    let asks = Stage::WaitingPhone {
        words: String::from("its installer asks"),
        ask: Some(PhoneAsk::Install),
    };
    for s in [1, 4, 7, 30, 32, 35, 38] {
        drives.holds = s > 7;
        pass(&mut flow, &mut port, &mut drives, at(s));
        assert_eq!((stage(&flow, 0), stage(&flow, 1)), (asks.clone(), Stage::Checked));
        assert_eq!(drives.files.len(), 1, "the installer has it, or is only starting");
    }
    // its person answered, Yes or No
    drives.asks = None;
    pass(&mut flow, &mut port, &mut drives, at(41));
    let sent = Stage::Sent { ask: None, late: false };
    assert_eq!((stage(&flow, 0), stage(&flow, 1)), (sent, asks));
    assert_eq!(drives.files.keys().collect::<Vec<_>>(), ["C:\\Nokia\\Two.jar"]);
}

/// The installer may be done with one program's file and still ask its person about it. The next program says that the phone
/// asks, and goes on by itself once they have answered.
#[test]
fn the_next_program_waits_for_an_installer_that_still_asks() {
    let mut flow = over_usb(drives_of(true));
    let app = |n: &str| file(&format!("{n}.jar"), synth::jar(n, 0x00FF00, ""));
    flow.add(vec![app("One"), app("Two")]);
    let (mut port, mut drives) = (Port::default(), Drives::default());
    let at = Duration::from_secs;
    let stage = |flow: &Flow, k: usize| flow.view().items[k].stage.clone();
    let asks = Stage::WaitingPhone {
        words: String::from("its installer asks"),
        ask: Some(PhoneAsk::Install),
    };
    pass(&mut flow, &mut port, &mut drives, at(1));
    // it is asked for the first file's delete after half a minute, and lets go of it
    for s in 32..80 {
        pass(&mut flow, &mut port, &mut drives, at(s));
    }
    let sent = Stage::Sent { ask: None, late: false };
    assert_eq!((stage(&flow, 0), stage(&flow, 1)), (sent.clone(), asks.clone()));
    assert_eq!(drives.asks.as_deref(), Some("C:\\Nokia\\One.jar"));
    drives.asks = None;
    for s in 80..83 {
        pass(&mut flow, &mut port, &mut drives, at(s));
    }
    assert_eq!(drives.asks.as_deref(), Some("C:\\Nokia\\Two.jar"));
    assert_eq!(stage(&flow, 1), asks);
    drives.asks = None;
    for s in 83..115 {
        pass(&mut flow, &mut port, &mut drives, at(s));
    }
    assert_eq!(stage(&flow, 1), sent);
    assert!(drives.files.is_empty() && !flow.busy());
}

/// A program put into a folder its person chose is a file there: the phone is asked to open nothing, its list isn't waited
/// for, and the view says that it is only kept.
#[test]
fn a_program_put_into_a_folder_is_kept_there_and_not_opened() {
    let mut flow = over_usb(with_drives());
    let one = || vec![file("One.jar", synth::jar("One", 0x00FF00, ""))];
    let card = FolderHeld {
        id: None,
        path: Vec::new(),
        words: String::from("Memory card"),
        card: true,
    };
    flow.add_into(one(), Some(&card));
    let mut drives = Drives {
        card: true,
        ..Drives::default()
    };
    pass(&mut flow, &mut Port::default(), &mut drives, Duration::ZERO);
    let item = &flow.view().items[0];
    let words = String::from("One: in Memory card");
    assert_eq!(item.stage, Stage::Installed { words });
    assert_eq!((item.routes[0].kept, item.routes[0].listed), (true, false));
    assert_eq!(drives.files.keys().collect::<Vec<_>>(), ["E:\\One.jar"]);
    assert!(drives.asks.is_none() && !flow.busy());

    // with no folder chosen it is the installer's
    flow.command(QueueCmd::Clear);
    flow.add(one());
    let route = &flow.view().items[0].routes[0];
    assert_eq!((route.kept, route.listed), (false, true));
}

/// A route that names no drive for the card is refused before anything is sent, for a file that goes by its kind and for
/// one put into a folder of the card: no path without a drive is made, and nothing lands in the phone's memory instead.
#[test]
fn a_card_whose_drive_has_no_letter_takes_nothing() {
    let named = with_drives();
    let mut route = *named.routes_of(ContentKind::Gif).next().expect("its route");
    let InstallRecipe::PcSuiteFile { card, .. } = &mut route.recipe else {
        panic!("{route:?}")
    };
    *card = Some(CardFolder {
        path: "Images",
        lands: "Memory card › Images",
    });
    let caps: &'static ContentCaps = Box::leak(Box::new(ContentCaps {
        routes: Box::leak(Box::new([route])),
        ..*named
    }));
    let holiday = FolderHeld {
        id: None,
        path: vec![String::from("Images"), String::from("Holiday")],
        words: String::from("Holiday"),
        card: true,
    };
    for into in [None, Some(&holiday)] {
        let mut flow = over_usb(caps);
        flow.add_into(vec![file("p.gif", synth::gif())], into);
        let mut drives = Drives {
            card: true,
            ..Drives::default()
        };
        let mut port = Port::default();
        pass(&mut flow, &mut port, &mut drives, Duration::ZERO);
        let stage = &flow.view().items[0].stage;
        assert!(
            matches!(
                stage,
                Stage::Refused { words, by: RefusedBy::Check, .. } if words.contains("memory card can't be reached")
            ),
            "{stage:?}"
        );
        assert!(port.jobs.is_empty() && drives.files.is_empty() && !flow.busy());
    }
}

/// The person said No on the phone, which tells nobody: the file stays there until they send it again or clear the list. A
/// cancel takes it back at once, and an installer that stays open with something else says so.
#[test]
fn a_program_its_person_did_not_install_leaves_no_file() {
    let caps = with_drives();
    let start = || {
        let mut flow = over_usb(caps);
        flow.add(vec![file("One.jar", synth::jar("One", 0x00FF00, ""))]);
        let (mut port, mut drives) = (Port::default(), Drives::default());
        pass(&mut flow, &mut port, &mut drives, Duration::ZERO);
        assert_eq!(drives.files.len(), 1);
        (flow, port, drives)
    };
    let end = [
        QueueCmd::Clear,
        QueueCmd::Remove { item: 1 },
        QueueCmd::Retry { item: 1 },
    ];
    for cmd in end {
        let (mut flow, mut port, mut drives) = start();
        drives.asks = None;
        flow.command(QueueCmd::Listed { item: 1, there: false });
        assert_eq!(
            flow.view().items[0].stage,
            Stage::Sent {
                ask: Some(PhoneAsk::Install),
                late: true
            }
        );
        assert_eq!(drives.files.len(), 1, "they may still install it");
        let again = matches!(cmd, QueueCmd::Retry { .. });
        flow.command(cmd);
        assert!(flow.busy());
        pass(&mut flow, &mut port, &mut drives, Duration::from_secs(1));
        assert_eq!(drives.files.len(), usize::from(again), "the old one is gone");
        if again {
            assert_eq!(drives.asks.as_deref(), Some("C:\\Nokia\\One.jar"), "and its name free");
        }
        assert_eq!(flow.busy(), again);
    }

    let (mut flow, mut port, mut drives) = start();
    flow.command(QueueCmd::Cancel { item: 1 });
    pass(&mut flow, &mut port, &mut drives, Duration::from_secs(1));
    assert_eq!(flow.view().items[0].stage, Stage::Cancelled { words: String::new() });
    assert!(drives.files.is_empty());

    let (mut flow, mut port, mut drives) = start();
    let other = String::from("C:\\Nokia\\Other.sis");
    flow.command(QueueCmd::Listed { item: 1, there: true });
    assert!(matches!(flow.view().items[0].stage, Stage::Installed { .. }));
    (drives.asks, drives.files) = (Some(other), BTreeMap::new());
    flow.add(vec![file("Two.jar", synth::jar("Two", 0x00FF00, ""))]);
    pass(&mut flow, &mut port, &mut drives, Duration::from_secs(1));
    assert_eq!(drives.files.len(), 1, "it may be closing");
    for s in 2..290 {
        pass(&mut flow, &mut port, &mut drives, Duration::from_secs(s));
    }
    assert_eq!(drives.files.len(), 1, "its person may be at it");
    for s in 290..310 {
        pass(&mut flow, &mut port, &mut drives, Duration::from_secs(s));
    }
    assert!(matches!(
        &flow.view().items[1].stage,
        Stage::Refused {
            why: RefusedWhy::InstallerOpen,
            left: false,
            ..
        }
    ));
    assert!(drives.files.is_empty(), "taken back");
}

/// The cable comes out on the way. This phone deletes by itself what it got of a file, so nothing is said to be there; a
/// program that it had whole is. The words have the file's name, not its path.
#[test]
fn a_broken_send_says_what_is_known_to_be_on_the_phone() {
    let writes = |s: &FileStep| matches!(s, FileStep::Write { .. });
    let deletes = |s: &FileStep| matches!(s, FileStep::Delete { .. });
    let one = || file("One.jar", synth::jar("One", 0x00FF00, ""));
    let refused = |words: &str, why, left| Stage::Refused {
        words: words.to_owned(),
        by: RefusedBy::Link,
        why,
        left,
    };
    let cut = refused(
        "writing p.gif: the phone left the USB cable",
        RefusedWhy::Stopped,
        false,
    );
    let unopened = refused(
        "the phone stopped answering before it opened One.jar",
        RefusedWhy::Other,
        true,
    );
    let ways: [(ContentFile, Step, Stage); 2] = [
        (file("p.gif", synth::gif()), writes, cut),
        (one(), |s| matches!(s, FileStep::Open { .. }), unopened),
    ];
    let start = |f: ContentFile, leaves| {
        let mut flow = over_usb(with_drives());
        flow.add(vec![f]);
        let drives = Drives {
            leaves,
            ..Drives::default()
        };
        (flow, Port::default(), drives)
    };
    let stage = |flow: &Flow| flow.view().items[0].stage.clone();
    for (f, at, end) in ways {
        let (mut flow, mut port, mut drives) = start(f, Some(at));
        pass(&mut flow, &mut port, &mut drives, Duration::ZERO);
        assert_eq!(stage(&flow), end);
    }

    // cancelled, and the delete doesn't reach the phone: at its installer the whole file is there
    let (mut flow, mut port, mut drives) = start(one(), None);
    pass(&mut flow, &mut port, &mut drives, Duration::ZERO);
    drives.leaves = Some(deletes);
    flow.command(QueueCmd::Cancel { item: 1 });
    pass(&mut flow, &mut port, &mut drives, Duration::from_secs(1));
    let words = String::from("One.jar is still on the phone: delete it in Phone content");
    assert_eq!(stage(&flow), Stage::Cancelled { words });

    // and on its way nothing is known to be
    let (mut flow, mut port, mut drives) = start(file("p.gif", synth::gif()), Some(deletes));
    let (t, id) = loop {
        flow.pump(&mut port, Duration::ZERO);
        let (t, id, job) = port.jobs.last().cloned().expect("a job");
        if matches!(&job, Job::Files { steps, .. } if steps.iter().any(writes)) {
            break (t, id);
        }
        for u in drives.job(id, &job) {
            flow.update(t, &u);
        }
    };
    flow.command(QueueCmd::Cancel { item: 1 });
    let result = Err(JobError::Stopped(String::from(CANCELLED)));
    flow.update(t, &Update::Finished { id, result });
    pass(&mut flow, &mut port, &mut drives, Duration::ZERO);
    assert_eq!(stage(&flow), Stage::Cancelled { words: String::new() });
}

/// The phone goes back to a snapshot while its installer asks: the item ends, and the queue goes on.
#[test]
fn a_snapshot_ends_a_program_whose_installer_asks() {
    let caps = with_drives();
    let mut flow = over_usb(caps);
    flow.add(vec![
        file("One.jar", synth::jar("One", 0x00FF00, "")),
        file("p.gif", synth::gif()),
    ]);
    let (mut port, mut drives) = (Port::default(), Drives::default());
    pass(&mut flow, &mut port, &mut drives, Duration::from_secs(9));
    drives = Drives::default();
    flow.restored("the phone went back to a snapshot");
    pass(&mut flow, &mut port, &mut drives, Duration::from_secs(3));
    let v = flow.view();
    assert!(
        matches!(&v.items[0].stage, Stage::Refused { left: false, .. }),
        "{:?}",
        v.items
    );
    assert!(matches!(v.items[1].stage, Stage::Installed { .. }), "{:?}", v.items);
    assert!(!flow.busy());
}
